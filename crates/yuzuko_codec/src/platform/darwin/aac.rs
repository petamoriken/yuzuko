//! AudioToolbox AAC decode.
//!
//! The converter is the operating system's decoder. This module does not
//! link an AAC implementation. AAC-LC and MPEG-2 AAC-LC use `aac `, HE-AAC
//! uses `aach`, and HE-AAC v2 uses `aacp`. The magic cookie is an
//! ES_Descriptor around the AudioSpecificConfig.

use std::ffi::c_void;
use std::ptr::null_mut;

use crate::audio::PlanarPcm;
use crate::error::DecodeError;

const PCM: u32 = fourcc(b"lpcm");
const FLOAT_PACKED: u32 = 1 | 8;
/// `kAudioFormatProperty_FormatInfo`.
const FORMAT_INFO: u32 = fourcc(b"fmti");
/// `kAudioConverterDecompressionMagicCookie`.
const COOKIE: u32 = fourcc(b"dmgc");
/// `kAudioConverterCurrentOutputStreamDescription`.
const OUTPUT_DESC: u32 = fourcc(b"acod");
/// Input callback status: this packet is consumed, and more input is not
/// an end of stream. `noErr` with zero packets would end it.
const NEED_MORE: i32 = -12345;

const fn fourcc(text: &[u8; 4]) -> u32 {
  u32::from_be_bytes(*text)
}

#[repr(C)]
struct Asbd {
  sample_rate: f64,
  format_id: u32,
  format_flags: u32,
  bytes_per_packet: u32,
  frames_per_packet: u32,
  bytes_per_frame: u32,
  channels: u32,
  bits: u32,
  reserved: u32,
}

#[repr(C)]
struct Buffer {
  channels: u32,
  size: u32,
  data: *mut c_void,
}

#[repr(C)]
struct BufferList {
  count: u32,
  buffers: [Buffer; 1],
}

#[repr(C)]
struct Packet {
  start: i64,
  frames: u32,
  size: u32,
}

struct Input {
  data: *const u8,
  size: u32,
  channels: u32,
  used: bool,
  packet: Packet,
}

pub(crate) struct AacSession {
  converter: *mut c_void,
  rate: f64,
  channels: usize,
  frames_per_packet: usize,
}

impl Drop for AacSession {
  fn drop(&mut self) {
    if !self.converter.is_null() {
      unsafe { AudioConverterDispose(self.converter) };
      self.converter = null_mut();
    }
  }
}

impl AacSession {
  pub(crate) fn open(
    description: &[u8],
    sample_rate: u32,
    channel_count: u32,
  ) -> Result<Self, DecodeError> {
    if description.is_empty()
      || sample_rate == 0
      || channel_count == 0
      || channel_count > 32
    {
      return Err(DecodeError::Rejected);
    }
    let format = format_id(description);
    let mut input = Asbd {
      sample_rate: f64::from(sample_rate),
      format_id: format,
      format_flags: 0,
      bytes_per_packet: 0,
      frames_per_packet: 0,
      bytes_per_frame: 0,
      channels: channel_count,
      bits: 0,
      reserved: 0,
    };
    fill_format(&mut input);
    if input.frames_per_packet == 0 {
      input.frames_per_packet = if format == fourcc(b"aac ") {
        1024
      } else {
        2048
      };
    }
    let bytes_per_frame = channel_count.saturating_mul(4);
    let output = Asbd {
      sample_rate: f64::from(sample_rate),
      format_id: PCM,
      format_flags: FLOAT_PACKED,
      bytes_per_packet: bytes_per_frame,
      frames_per_packet: 1,
      bytes_per_frame,
      channels: channel_count,
      bits: 32,
      reserved: 0,
    };
    let mut converter = null_mut();
    let status = unsafe { AudioConverterNew(&input, &output, &mut converter) };
    if status != 0 || converter.is_null() {
      if !converter.is_null() {
        unsafe { AudioConverterDispose(converter) };
      }
      return Err(DecodeError::Rejected);
    }
    let mut session = Self {
      converter,
      rate: f64::from(sample_rate),
      channels: channel_count as usize,
      frames_per_packet: input.frames_per_packet as usize,
    };
    let cookie_bytes = magic_cookie(description);
    let cookie_size =
      u32::try_from(cookie_bytes.len()).map_err(|_| DecodeError::Rejected)?;
    let cookie = unsafe {
      AudioConverterSetProperty(
        session.converter,
        COOKIE,
        cookie_size,
        cookie_bytes.as_ptr().cast(),
      )
    };
    if cookie != 0 {
      return Err(DecodeError::Rejected);
    }
    if let Some(output) = output_format(session.converter) {
      if output.sample_rate > 0.0 {
        session.rate = output.sample_rate;
      }
      if (1..=32).contains(&output.channels) {
        session.channels = output.channels as usize;
      }
    }
    Ok(session)
  }

  pub(crate) fn decode(
    &mut self,
    frame: &[u8],
  ) -> Result<Option<PlanarPcm>, DecodeError> {
    if frame.is_empty() || self.converter.is_null() || self.channels == 0 {
      return Err(DecodeError::Rejected);
    }
    let size = u32::try_from(frame.len()).map_err(|_| DecodeError::Rejected)?;
    let mut input = Input {
      data: frame.as_ptr(),
      size,
      channels: self.channels as u32,
      used: false,
      packet: Packet {
        start: 0,
        frames: 0,
        size: 0,
      },
    };
    // Ask for one access unit. A larger request makes the converter pull
    // another packet, and the callback then stops the fill.
    let limit = self.frames_per_packet.clamp(1, 4096);
    let capacity = limit
      .checked_mul(self.channels)
      .ok_or(DecodeError::Rejected)?;
    let mut samples = vec![0f32; capacity];
    let byte_size = u32::try_from(samples.len().saturating_mul(4))
      .map_err(|_| DecodeError::Rejected)?;
    let mut list = BufferList {
      count: 1,
      buffers: [Buffer {
        channels: self.channels as u32,
        size: byte_size,
        data: samples.as_mut_ptr().cast(),
      }],
    };
    let mut packets =
      u32::try_from(limit).map_err(|_| DecodeError::Rejected)?;
    let status = unsafe {
      AudioConverterFillComplexBuffer(
        self.converter,
        input_proc,
        (&mut input as *mut Input).cast(),
        &mut packets,
        &mut list,
        null_mut(),
      )
    };
    let produced = packets as usize;
    // `NEED_MORE` means this packet is consumed and the next one is not
    // here yet. Samples already written stay valid. Resetting here would
    // drop the MDCT overlap and click at every frame.
    if (status != 0 && status != NEED_MORE) || produced == 0 || produced > limit
    {
      return Err(DecodeError::Rejected);
    }
    let mut planar = vec![Vec::with_capacity(produced); self.channels];
    for frame_index in 0..produced {
      for channel in 0..self.channels {
        planar[channel].push(samples[frame_index * self.channels + channel]);
      }
    }
    Ok(Some((self.rate, planar)))
  }

  /// `decode` returned every frame, so nothing is held.
  pub(crate) fn flush(&mut self) -> Result<Option<PlanarPcm>, DecodeError> {
    Ok(None)
  }
}

fn fill_format(format: &mut Asbd) {
  let rate = format.sample_rate;
  let channels = format.channels;
  let format_id = format.format_id;
  let mut filled = Asbd {
    sample_rate: rate,
    format_id,
    format_flags: 0,
    bytes_per_packet: 0,
    frames_per_packet: 0,
    bytes_per_frame: 0,
    channels,
    bits: 0,
    reserved: 0,
  };
  let mut size = std::mem::size_of::<Asbd>() as u32;
  let status = unsafe {
    AudioFormatGetProperty(
      FORMAT_INFO,
      size,
      std::ptr::from_ref(format).cast(),
      &mut size,
      std::ptr::from_mut(&mut filled).cast(),
    )
  };
  if status == 0 && filled.format_id == format_id {
    *format = filled;
    if format.sample_rate == 0.0 {
      format.sample_rate = rate;
    }
    if format.channels == 0 {
      format.channels = channels;
    }
  }
}

fn output_format(converter: *mut c_void) -> Option<Asbd> {
  let mut format = Asbd {
    sample_rate: 0.0,
    format_id: 0,
    format_flags: 0,
    bytes_per_packet: 0,
    frames_per_packet: 0,
    bytes_per_frame: 0,
    channels: 0,
    bits: 0,
    reserved: 0,
  };
  let mut size = std::mem::size_of::<Asbd>() as u32;
  let status = unsafe {
    AudioConverterGetProperty(
      converter,
      OUTPUT_DESC,
      &mut size,
      std::ptr::from_mut(&mut format).cast(),
    )
  };
  if status == 0 { Some(format) } else { None }
}

/// AudioToolbox rejects a raw AudioSpecificConfig (`!dat`). The cookie is an
/// ES_Descriptor whose decoder-specific info is that config.
fn magic_cookie(description: &[u8]) -> Vec<u8> {
  let specific = descriptor(0x05, description);
  let mut config = vec![0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  config.extend(specific);
  let config = descriptor(0x04, &config);
  let sl = descriptor(0x06, &[0x02]);
  let mut body = vec![0, 1, 0];
  body.extend(config);
  body.extend(sl);
  descriptor(0x03, &body)
}

fn descriptor(tag: u8, body: &[u8]) -> Vec<u8> {
  let mut out = Vec::with_capacity(2 + body.len());
  out.push(tag);
  let mut rest = body.len();
  let mut bytes = Vec::new();
  loop {
    bytes.push((rest & 0x7f) as u8);
    rest >>= 7;
    if rest == 0 {
      break;
    }
  }
  bytes.reverse();
  for index in 0..bytes.len() - 1 {
    bytes[index] |= 0x80;
  }
  out.extend(bytes);
  out.extend_from_slice(body);
  out
}

/// Object type 5 is HE-AAC and 29 is HE-AAC v2. Anything else, including a
/// short or MPEG-2 config, stays AAC-LC.
fn format_id(description: &[u8]) -> u32 {
  match object_type(description) {
    Some(5) => fourcc(b"aach"),
    Some(29) => fourcc(b"aacp"),
    _ => fourcc(b"aac "),
  }
}

fn object_type(description: &[u8]) -> Option<u8> {
  let first = *description.first()?;
  let mut aot = first >> 3;
  if aot == 31 {
    let second = *description.get(1)?;
    aot = 32 + ((first & 0x07) << 3 | (second >> 5));
  }
  Some(aot)
}

unsafe extern "C" fn input_proc(
  _converter: *mut c_void,
  io_packets: *mut u32,
  io_data: *mut BufferList,
  out_packet: *mut *mut Packet,
  user: *mut c_void,
) -> i32 {
  if io_packets.is_null() || user.is_null() {
    return 1;
  }
  let input = unsafe { &mut *user.cast::<Input>() };
  if input.used || input.data.is_null() || input.size == 0 {
    // Zero packets and `noErr` ends the stream (QA1317). An error leaves
    // the converter open, so the next frame keeps the overlap.
    unsafe {
      *io_packets = 0;
      if !io_data.is_null() {
        let list = &mut *io_data;
        list.count = 1;
        list.buffers[0].size = 0;
        list.buffers[0].data = null_mut();
      }
    }
    return NEED_MORE;
  }
  input.used = true;
  input.packet = Packet {
    start: 0,
    frames: 0,
    size: input.size,
  };
  unsafe {
    *io_packets = 1;
    if !io_data.is_null() {
      let list = &mut *io_data;
      list.count = 1;
      list.buffers[0] = Buffer {
        channels: input.channels,
        size: input.size,
        data: input.data.cast_mut().cast(),
      };
    }
    if !out_packet.is_null() {
      *out_packet = &mut input.packet;
    }
  }
  0
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
  fn AudioConverterNew(
    source: *const Asbd,
    destination: *const Asbd,
    converter: *mut *mut c_void,
  ) -> i32;
  fn AudioConverterDispose(converter: *mut c_void) -> i32;
  fn AudioConverterSetProperty(
    converter: *mut c_void,
    property: u32,
    size: u32,
    data: *const c_void,
  ) -> i32;
  fn AudioConverterGetProperty(
    converter: *mut c_void,
    property: u32,
    size: *mut u32,
    data: *mut c_void,
  ) -> i32;
  fn AudioConverterFillComplexBuffer(
    converter: *mut c_void,
    input: unsafe extern "C" fn(
      *mut c_void,
      *mut u32,
      *mut BufferList,
      *mut *mut Packet,
      *mut c_void,
    ) -> i32,
    user: *mut c_void,
    packets: *mut u32,
    output: *mut BufferList,
    descriptions: *mut Packet,
  ) -> i32;
  fn AudioFormatGetProperty(
    property: u32,
    specifier_size: u32,
    specifier: *const c_void,
    size: *mut u32,
    data: *mut c_void,
  ) -> i32;
}

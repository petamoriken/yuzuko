//! Media Foundation AAC decode.
//!
//! `CLSID_CMSAACDecMFT` is the operating system's AAC transform. This module
//! does not link an AAC implementation. A missing transform fails the open.
//! The input is raw AAC. The media type is a `HEAACWAVEINFO`: payload type
//! 0, profile 0xFE, then the AudioSpecificConfig. Output is float when the
//! transform offers it, and otherwise 16-bit PCM.

use std::mem::ManuallyDrop;
use std::ptr::{from_mut, null_mut};

use windows::Win32::Media::Audio::WAVEFORMATEX;
use windows::Win32::Media::MediaFoundation::{
  IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform, MF_E_BUFFERTOOSMALL,
  MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
  MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
  MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
  MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
  MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_SUBTYPE, MFAudioFormat_Float,
  MFAudioFormat_PCM, MFCreateAlignedMemoryBuffer, MFCreateMediaType,
  MFCreateSample, MFInitMediaTypeFromWaveFormatEx, MFT_INPUT_STREAM_INFO,
  MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_COMMAND_FLUSH,
  MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
  MFT_MESSAGE_TYPE, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::GUID;

use crate::audio::PlanarPcm;
use crate::error::DecodeError;

use super::sample::{startup, take_sample};

/// `CLSID_CMSAACDecMFT`.
const AAC_DECODER: GUID =
  GUID::from_u128(0x32d186a7_218f_4c75_8876_dd77273a8999);

pub(crate) struct AacSession {
  transform: IMFTransform,
  rate: f64,
  channels: usize,
  float: bool,
  /// `MFT_INPUT_STREAM_INFO::cbAlignment`. Zero means the default alignment.
  input_align: u32,
  /// `MFT_INPUT_STREAM_INFO::cbSize`. The input buffer is at least this long.
  input_size: u32,
  /// Next input time, in 100-nanosecond units.
  next_time: i64,
  /// One AAC frame, in 100-nanosecond units.
  frame_hns: i64,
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
    startup();
    let transform: IMFTransform =
      unsafe { CoCreateInstance(&AAC_DECODER, None, CLSCTX_INPROC_SERVER) }
        .map_err(|_| DecodeError::Unsupported)?;
    // The transform may ignore this and hold one frame.
    if let Ok(attributes) = unsafe { transform.GetAttributes() } {
      let _ = unsafe { attributes.SetUINT32(&MF_LOW_LATENCY, 1) };
    }
    let (float, rate, channels, input_align, input_size) =
      bind(&transform, description, sample_rate, channel_count)?;
    unsafe {
      transform
        .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
        .map_err(|error| platform(STEP_MESSAGE, error))?;
      transform
        .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
        .map_err(|error| platform(STEP_MESSAGE, error))?;
    }
    Ok(Self {
      transform,
      rate: f64::from(rate),
      channels: channels as usize,
      float,
      input_align,
      input_size,
      next_time: 0,
      frame_hns: frame_hns(description, rate),
    })
  }

  /// The transform holds one frame: the PCM of a frame is returned with the
  /// next one, and `flush` returns the last. Draining after each frame would
  /// reset the overlap that joins two frames.
  pub(crate) fn decode(
    &mut self,
    frame: &[u8],
  ) -> Result<Option<PlanarPcm>, DecodeError> {
    if frame.is_empty() || self.channels == 0 {
      return Err(DecodeError::Rejected);
    }
    let sample = input_sample(frame, self.input_align, self.input_size)?;
    let duration = self.frame_hns;
    // A sample with no time or duration is rejected.
    unsafe {
      sample
        .SetSampleTime(self.next_time)
        .map_err(|error| platform(STEP_TIME, error))?;
      sample
        .SetSampleDuration(duration)
        .map_err(|error| platform(STEP_TIME, error))?;
    }
    let pending = self.submit(&sample)?;
    self.next_time = self.next_time.saturating_add(duration);
    let mut planar = vec![Vec::new(); self.channels];
    if let Some(chunk) = pending {
      self.store(&mut planar, chunk)?;
    }
    self.collect(&mut planar)?;
    Ok(self.produced(planar))
  }

  /// Returns the frame the transform still holds. The next frame starts a new
  /// stream.
  pub(crate) fn flush(&mut self) -> Result<Option<PlanarPcm>, DecodeError> {
    let mut planar = vec![Vec::new(); self.channels];
    self.message(MFT_MESSAGE_COMMAND_DRAIN, STEP_DRAIN)?;
    self.collect(&mut planar)?;
    self.message(MFT_MESSAGE_COMMAND_FLUSH, STEP_DRAIN)?;
    self.message(MFT_MESSAGE_NOTIFY_START_OF_STREAM, STEP_MESSAGE)?;
    self.next_time = 0;
    Ok(self.produced(planar))
  }

  fn message(
    &self,
    message: MFT_MESSAGE_TYPE,
    step: i32,
  ) -> Result<(), DecodeError> {
    unsafe { self.transform.ProcessMessage(message, 0) }
      .map_err(|error| platform(step, error))
  }

  fn produced(&self, planar: Vec<Vec<f32>>) -> Option<PlanarPcm> {
    let empty = planar.first().is_none_or(|channel| channel.is_empty());
    (!empty).then_some((self.rate, planar))
  }

  fn store(
    &mut self,
    planar: &mut Vec<Vec<f32>>,
    chunk: Vec<Vec<f32>>,
  ) -> Result<(), DecodeError> {
    if planar.len() != chunk.len() && planar.iter().all(|row| row.is_empty()) {
      *planar = vec![Vec::new(); chunk.len()];
    }
    append(planar, &chunk)
  }

  fn collect(&mut self, planar: &mut Vec<Vec<f32>>) -> Result<(), DecodeError> {
    for _ in 0..4 {
      match self.pull()? {
        Some(chunk) => self.store(planar, chunk)?,
        None => break,
      }
    }
    Ok(())
  }

  /// `MF_E_NOTACCEPTING` means an output is already waiting. Collect it,
  /// then submit this frame.
  fn submit(
    &mut self,
    sample: &IMFSample,
  ) -> Result<Option<Vec<Vec<f32>>>, DecodeError> {
    let first = unsafe { self.transform.ProcessInput(0, sample, 0) };
    if let Err(error) = first {
      if error.code() != MF_E_NOTACCEPTING {
        return Err(platform(STEP_INPUT, error));
      }
      let pending = self.pull()?;
      unsafe { self.transform.ProcessInput(0, sample, 0) }
        .map_err(|error| platform(STEP_INPUT, error))?;
      return Ok(pending);
    }
    Ok(None)
  }

  fn pull(&mut self) -> Result<Option<Vec<Vec<f32>>>, DecodeError> {
    // Use the size the transform names. A larger buffer produced no PCM
    // while its current length stayed 0, and `E_FAIL` when that length
    // was the capacity. Grow only after `MF_E_BUFFERTOOSMALL`.
    let mut size = 0u32;
    for _ in 0..4 {
      let info = unsafe { self.transform.GetOutputStreamInfo(0) }
        .map_err(|error| platform(STEP_OUTPUT, error))?;
      let mut buffer = MFT_OUTPUT_DATA_BUFFER::default();
      let provides =
        info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
      if !provides {
        if size == 0 {
          size = if info.cbSize > 0 {
            info.cbSize
          } else {
            self.output_bytes()
          };
        }
        let align = info.cbAlignment.saturating_sub(1);
        buffer.pSample = ManuallyDrop::new(Some(output_sample(size, align)?));
      }
      let mut output = [buffer];
      let mut status = 0u32;
      let result = unsafe {
        self
          .transform
          .ProcessOutput(0, &mut output, from_mut(&mut status))
      };
      let sample = take_sample(&mut output[0]);
      match result {
        Ok(()) => {
          let Some(sample) = sample else {
            return Err(DecodeError::Platform(0, STEP_EMPTY_NULL));
          };
          let chunk = read_sample(&sample, self.float, self.channels)?;
          if chunk.first().is_none_or(|row| row.is_empty()) {
            return Err(DecodeError::Platform(0, STEP_EMPTY_ZERO));
          }
          return Ok(Some(chunk));
        }
        Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
          return Ok(None);
        }
        Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
          self.rebind()?;
        }
        Err(error) if error.code() == MF_E_BUFFERTOOSMALL => {
          size = size.saturating_mul(2).max(size.saturating_add(4096));
        }
        Err(error) => return Err(platform(STEP_OUTPUT, error)),
      }
    }
    Err(DecodeError::Platform(0, STEP_EMPTY_LOOP))
  }

  fn output_bytes(&self) -> u32 {
    let width = if self.float { 4usize } else { 2 };
    u32::try_from(self.channels.saturating_mul(width).saturating_mul(2048))
      .unwrap_or(u32::MAX)
  }

  fn rebind(&mut self) -> Result<(), DecodeError> {
    let (kind, float) = choose_output(&self.transform)?;
    unsafe {
      self
        .transform
        .SetOutputType(0, &kind, 0)
        .map_err(|error| platform(STEP_OUTPUT_TYPE, error))?;
    }
    let current =
      unsafe { self.transform.GetOutputCurrentType(0) }.unwrap_or(kind);
    let (float, rate, channels) = describe(
      &current,
      float,
      self.rate as u32,
      u32::try_from(self.channels).unwrap_or(0),
    )?;
    self.float = float;
    self.rate = f64::from(rate);
    self.channels = channels as usize;
    Ok(())
  }
}

fn bind(
  transform: &IMFTransform,
  description: &[u8],
  sample_rate: u32,
  channel_count: u32,
) -> Result<(bool, u32, u32, u32, u32), DecodeError> {
  unsafe {
    let input =
      MFCreateMediaType().map_err(|error| platform(STEP_INPUT_TYPE, error))?;
    let format = heaac_wave_format(description, sample_rate, channel_count)?;
    let len = u32::try_from(format.len()).map_err(|_| DecodeError::Rejected)?;
    // A hand-built attribute set was accepted and then produced no PCM.
    // This is the wave format the transform parses a raw frame from.
    MFInitMediaTypeFromWaveFormatEx(
      &input,
      format.as_ptr().cast::<WAVEFORMATEX>(),
      len,
    )
    .map_err(|error| platform(STEP_INPUT_TYPE, error))?;
    // A missing transform fails at creation. A rejected type is the
    // HRESULT from the transform.
    transform
      .SetInputType(0, &input, 0)
      .map_err(|error| platform(STEP_INPUT_TYPE, error))?;
  }
  let (kind, float) = choose_output(transform)?;
  // Keep a rate or channel count the transform already chose. Filling a
  // zero is what lets the first SetOutputType succeed.
  let rate = positive(&kind, &MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate);
  let channels = positive(&kind, &MF_MT_AUDIO_NUM_CHANNELS, channel_count);
  if channels == 0 || channels > 32 || rate == 0 {
    return Err(DecodeError::Rejected);
  }
  let bits = if float { 32 } else { 16 };
  let block = channels.saturating_mul(bits / 8);
  unsafe {
    fill_if_absent(&kind, &MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
    fill_if_absent(&kind, &MF_MT_AUDIO_NUM_CHANNELS, channels)?;
    fill_if_absent(&kind, &MF_MT_AUDIO_BITS_PER_SAMPLE, bits)?;
    fill_if_absent(&kind, &MF_MT_AUDIO_BLOCK_ALIGNMENT, block)?;
    fill_if_absent(
      &kind,
      &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
      rate.saturating_mul(block),
    )?;
    transform
      .SetOutputType(0, &kind, 0)
      .map_err(|error| platform(STEP_OUTPUT_TYPE, error))?;
  }
  let current = unsafe { transform.GetOutputCurrentType(0) }.unwrap_or(kind);
  let (float, rate, channels) = describe(&current, float, rate, channels)?;
  let mut info = MFT_INPUT_STREAM_INFO::default();
  let (align, input_size) = unsafe {
    transform
      .GetInputStreamInfo(0, from_mut(&mut info))
      .map(|()| (info.cbAlignment, info.cbSize))
      .unwrap_or((0, 0))
  };
  Ok((float, rate, channels, align, input_size))
}

fn choose_output(
  transform: &IMFTransform,
) -> Result<(IMFMediaType, bool), DecodeError> {
  let mut chosen: Option<(IMFMediaType, bool)> = None;
  for index in 0..8 {
    let Ok(kind) = (unsafe { transform.GetOutputAvailableType(0, index) })
    else {
      break;
    };
    let Ok(subtype) = (unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }) else {
      continue;
    };
    let float = subtype == MFAudioFormat_Float;
    if !float && subtype != MFAudioFormat_PCM {
      continue;
    }
    if float || chosen.is_none() {
      chosen = Some((kind, float));
    }
    if float {
      break;
    }
  }
  chosen.ok_or(DecodeError::Rejected)
}

fn positive(kind: &IMFMediaType, key: &GUID, fallback: u32) -> u32 {
  match unsafe { kind.GetUINT32(key) } {
    Ok(value) if value > 0 => value,
    _ => fallback,
  }
}

fn fill_if_absent(
  kind: &IMFMediaType,
  key: &GUID,
  value: u32,
) -> Result<(), DecodeError> {
  if value > 0 && unsafe { kind.GetUINT32(key) }.unwrap_or(0) == 0 {
    unsafe { kind.SetUINT32(key, value) }
      .map_err(|error| platform(STEP_OUTPUT_TYPE, error))?;
  }
  Ok(())
}

fn describe(
  kind: &IMFMediaType,
  float_hint: bool,
  rate: u32,
  channels: u32,
) -> Result<(bool, u32, u32), DecodeError> {
  let subtype = unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }
    .map_err(|error| platform(STEP_OUTPUT_TYPE, error))?;
  let float = if subtype == MFAudioFormat_Float {
    true
  } else if subtype == MFAudioFormat_PCM {
    false
  } else {
    float_hint
  };
  let rate = positive(kind, &MF_MT_AUDIO_SAMPLES_PER_SECOND, rate);
  let channels = positive(kind, &MF_MT_AUDIO_NUM_CHANNELS, channels);
  if rate == 0 || channels == 0 || channels > 32 {
    return Err(DecodeError::Rejected);
  }
  Ok((float, rate, channels))
}

/// The second value is which Media Foundation call failed.
const STEP_MESSAGE: i32 = 1;
const STEP_TIME: i32 = 2;
const STEP_INPUT: i32 = 3;
const STEP_OUTPUT: i32 = 4;
const STEP_INPUT_TYPE: i32 = 5;
const STEP_OUTPUT_TYPE: i32 = 6;
const STEP_INPUT_SAMPLE: i32 = 7;
/// `ProcessOutput` succeeded and left the sample null.
const STEP_EMPTY_NULL: i32 = 8;
/// `ProcessOutput` succeeded and wrote no PCM.
const STEP_EMPTY_ZERO: i32 = 9;
/// `MFT_MESSAGE_COMMAND_DRAIN`.
const STEP_DRAIN: i32 = 13;
/// Four `ProcessOutput` attempts produced no PCM.
const STEP_EMPTY_LOOP: i32 = 11;

fn platform(step: i32, error: windows::core::Error) -> DecodeError {
  DecodeError::Platform(error.code().0, step)
}

/// One frame in 100-nanosecond units. HE-AAC and HE-AAC v2 use 2048 samples.
fn frame_hns(description: &[u8], sample_rate: u32) -> i64 {
  let aot = description.first().copied().unwrap_or(0) >> 3;
  let samples: i64 = if aot == 5 || aot == 29 { 2048 } else { 1024 };
  let rate = i64::from(sample_rate.max(1));
  samples.saturating_mul(10_000_000) / rate
}

/// Alignment is `cbAlignment - 1`, which is what
/// `MFCreateAlignedMemoryBuffer` takes. The current length stays 0.
/// Setting it to the allocated size made `ProcessOutput` return
/// `E_FAIL`.
fn output_sample(size: u32, align: u32) -> Result<IMFSample, DecodeError> {
  unsafe {
    let sample =
      MFCreateSample().map_err(|error| platform(STEP_OUTPUT, error))?;
    let buffer = MFCreateAlignedMemoryBuffer(size, align)
      .map_err(|error| platform(STEP_OUTPUT, error))?;
    sample
      .AddBuffer(&buffer)
      .map_err(|error| platform(STEP_OUTPUT, error))?;
    Ok(sample)
  }
}

fn input_sample(
  bytes: &[u8],
  align: u32,
  min_size: u32,
) -> Result<IMFSample, DecodeError> {
  let len = u32::try_from(bytes.len()).map_err(|_| DecodeError::Rejected)?;
  let align = align.saturating_sub(1);
  let capacity = len.max(min_size).max(1);
  unsafe {
    let sample =
      MFCreateSample().map_err(|error| platform(STEP_INPUT_SAMPLE, error))?;
    let buffer = MFCreateAlignedMemoryBuffer(capacity, align)
      .map_err(|error| platform(STEP_INPUT_SAMPLE, error))?;
    let mut data = null_mut();
    let mut max_length = 0u32;
    let mut current = 0u32;
    buffer
      .Lock(
        &mut data,
        Some(from_mut(&mut max_length)),
        Some(from_mut(&mut current)),
      )
      .map_err(|error| platform(STEP_INPUT_SAMPLE, error))?;
    if data.is_null() || max_length < len {
      let _ = buffer.Unlock();
      return Err(DecodeError::Rejected);
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
    buffer
      .Unlock()
      .map_err(|error| platform(STEP_INPUT_SAMPLE, error))?;
    buffer
      .SetCurrentLength(len)
      .map_err(|error| platform(STEP_INPUT_SAMPLE, error))?;
    sample
      .AddBuffer(&buffer)
      .map_err(|error| platform(STEP_INPUT_SAMPLE, error))?;
    Ok(sample)
  }
}

/// `WAVEFORMATEX` followed by the 12-byte `HEAACWAVEINFO` tail and the
/// AudioSpecificConfig. Tag `0x1610` is `WAVE_FORMAT_MPEG_HEAAC`. The
/// tail is payload type 0, profile 0xFE, and three zero fields.
fn heaac_wave_format(
  description: &[u8],
  sample_rate: u32,
  channel_count: u32,
) -> Result<Vec<u8>, DecodeError> {
  let channels =
    u16::try_from(channel_count).map_err(|_| DecodeError::Rejected)?;
  let extra = 12usize.saturating_add(description.len());
  let cb_size = u16::try_from(extra).map_err(|_| DecodeError::Rejected)?;
  let mut bytes = Vec::with_capacity(18usize.saturating_add(extra));
  bytes.extend_from_slice(&0x1610u16.to_le_bytes());
  bytes.extend_from_slice(&channels.to_le_bytes());
  bytes.extend_from_slice(&sample_rate.to_le_bytes());
  bytes.extend_from_slice(&0u32.to_le_bytes());
  bytes.extend_from_slice(&1u16.to_le_bytes());
  bytes.extend_from_slice(&0u16.to_le_bytes());
  bytes.extend_from_slice(&cb_size.to_le_bytes());
  bytes.extend_from_slice(&0u16.to_le_bytes());
  bytes.extend_from_slice(&0x00feu16.to_le_bytes());
  bytes.extend_from_slice(&0u16.to_le_bytes());
  bytes.extend_from_slice(&0u16.to_le_bytes());
  bytes.extend_from_slice(&0u32.to_le_bytes());
  bytes.extend_from_slice(description);
  Ok(bytes)
}

fn read_sample(
  sample: &IMFSample,
  float: bool,
  channels: usize,
) -> Result<Vec<Vec<f32>>, DecodeError> {
  let buffer = unsafe { sample.ConvertToContiguousBuffer() }
    .map_err(|_| DecodeError::Rejected)?;
  read_buffer(&buffer, float, channels)
}

fn read_buffer(
  buffer: &IMFMediaBuffer,
  float: bool,
  channels: usize,
) -> Result<Vec<Vec<f32>>, DecodeError> {
  unsafe {
    let mut data = null_mut();
    let mut max_length = 0u32;
    let mut current = 0u32;
    buffer
      .Lock(
        &mut data,
        Some(from_mut(&mut max_length)),
        Some(from_mut(&mut current)),
      )
      .map_err(|_| DecodeError::Rejected)?;
    if data.is_null() {
      let _ = buffer.Unlock();
      return Err(DecodeError::Rejected);
    }
    let bytes = std::slice::from_raw_parts(data, current as usize);
    let planar = planar_from(bytes, float, channels);
    buffer.Unlock().map_err(|_| DecodeError::Rejected)?;
    planar
  }
}

fn planar_from(
  bytes: &[u8],
  float: bool,
  channels: usize,
) -> Result<Vec<Vec<f32>>, DecodeError> {
  if channels == 0 {
    return Err(DecodeError::Rejected);
  }
  let width = if float { 4 } else { 2 };
  let frame = width * channels;
  if frame == 0 || !bytes.len().is_multiple_of(frame) {
    return Err(DecodeError::Rejected);
  }
  let frames = bytes.len() / frame;
  let mut planar = vec![Vec::with_capacity(frames); channels];
  for chunk in bytes.chunks_exact(frame) {
    for (channel, samples) in planar.iter_mut().enumerate() {
      let start = channel * width;
      if float {
        let bits = u32::from_le_bytes(
          chunk[start..start + 4]
            .try_into()
            .map_err(|_| DecodeError::Rejected)?,
        );
        samples.push(f32::from_bits(bits));
      } else {
        let sample = i16::from_le_bytes(
          chunk[start..start + 2]
            .try_into()
            .map_err(|_| DecodeError::Rejected)?,
        );
        samples.push(f32::from(sample) / 32768.0);
      }
    }
  }
  Ok(planar)
}

fn append(
  into: &mut [Vec<f32>],
  chunk: &[Vec<f32>],
) -> Result<(), DecodeError> {
  if into.len() != chunk.len() {
    return Err(DecodeError::Rejected);
  }
  for (channel, samples) in into.iter_mut().zip(chunk) {
    channel.extend_from_slice(samples);
  }
  Ok(())
}

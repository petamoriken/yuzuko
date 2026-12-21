//! Media Foundation AAC decode.
//!
//! `CLSID_CMSAACDecMFT` is the operating system's AAC transform. This module
//! does not link an AAC implementation. A missing transform fails the open.
//! The input is raw AAC. The user-data blob is the 12-byte header that
//! follows `WAVEFORMATEX` in `HEAACWAVEINFO`, then the AudioSpecificConfig.
//! Output is float when the transform offers it, and otherwise 16-bit PCM.

use std::mem::ManuallyDrop;
use std::ptr::{from_mut, null_mut};

use windows::Win32::Media::MediaFoundation::{
  IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform,
  MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
  MF_MT_AAC_PAYLOAD_TYPE, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
  MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
  MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE,
  MF_MT_SUBTYPE, MF_MT_USER_DATA, MFAudioFormat_AAC, MFAudioFormat_Float,
  MFAudioFormat_PCM, MFCreateMediaType, MFMediaType_Audio,
  MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
  MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::GUID;

use crate::error::DecodeError;

use super::sample::{output_sample, sample_with_bytes, startup, take_sample};

/// `CLSID_CMSAACDecMFT`.
const AAC_DECODER: GUID =
  GUID::from_u128(0x32d186a7_218f_4c75_8876_dd77273a8999);

pub(crate) struct AacSession {
  transform: IMFTransform,
  rate: f64,
  channels: usize,
  float: bool,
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
    let (float, rate, channels) =
      bind(&transform, description, sample_rate, channel_count)?;
    unsafe {
      transform
        .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
        .map_err(|_| DecodeError::Rejected)?;
      transform
        .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
        .map_err(|_| DecodeError::Rejected)?;
    }
    Ok(Self {
      transform,
      rate: f64::from(rate),
      channels: channels as usize,
      float,
      next_time: 0,
      frame_hns: frame_hns(description, rate),
    })
  }

  pub(crate) fn decode(
    &mut self,
    frame: &[u8],
  ) -> Result<(f64, Vec<Vec<f32>>), DecodeError> {
    if frame.is_empty() || self.channels == 0 {
      return Err(DecodeError::Rejected);
    }
    let sample = sample_with_bytes(frame)?;
    let duration = self.frame_hns;
    // A sample with no time or duration is rejected. Draining here would
    // drop the MDCT overlap and click on the next frame.
    unsafe {
      sample
        .SetSampleTime(self.next_time)
        .map_err(|_| DecodeError::Rejected)?;
      sample
        .SetSampleDuration(duration)
        .map_err(|_| DecodeError::Rejected)?;
      self
        .transform
        .ProcessInput(0, &sample, 0)
        .map_err(|_| DecodeError::Rejected)?;
    }
    self.next_time = self.next_time.saturating_add(duration);
    let mut planar = vec![Vec::new(); self.channels];
    for _ in 0..4 {
      match self.pull()? {
        Some(chunk) => append(&mut planar, &chunk)?,
        None => break,
      }
    }
    if planar.first().is_none_or(|channel| channel.is_empty()) {
      return Err(DecodeError::Rejected);
    }
    Ok((self.rate, planar))
  }

  fn pull(&mut self) -> Result<Option<Vec<Vec<f32>>>, DecodeError> {
    for _ in 0..3 {
      let info = unsafe { self.transform.GetOutputStreamInfo(0) }
        .map_err(|_| DecodeError::Rejected)?;
      let mut buffer = MFT_OUTPUT_DATA_BUFFER::default();
      let provides =
        info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
      if !provides {
        let size = if info.cbSize == 0 {
          u32::try_from(self.channels.saturating_mul(4 * 4096))
            .unwrap_or(u32::MAX)
        } else {
          info.cbSize
        };
        let sample = output_sample(size)?;
        if let Ok(media) = unsafe { sample.GetBufferByIndex(0) } {
          let _ = unsafe { media.SetCurrentLength(0) };
        }
        buffer.pSample = ManuallyDrop::new(Some(sample));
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
          let sample = sample.ok_or(DecodeError::Rejected)?;
          return read_sample(&sample, self.float, self.channels).map(Some);
        }
        Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
          return Ok(None);
        }
        Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
          self.rebind()?;
        }
        Err(_) => return Err(DecodeError::Rejected),
      }
    }
    Err(DecodeError::Rejected)
  }

  fn rebind(&mut self) -> Result<(), DecodeError> {
    let kind = unsafe { self.transform.GetOutputAvailableType(0, 0) }
      .map_err(|_| DecodeError::Rejected)?;
    let subtype = unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }
      .map_err(|_| DecodeError::Rejected)?;
    self.float = subtype == MFAudioFormat_Float;
    if let Ok(rate) = unsafe { kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
      && rate > 0
    {
      self.rate = f64::from(rate);
    }
    if let Ok(channels) = unsafe { kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }
      && (1..=32).contains(&channels)
    {
      self.channels = channels as usize;
    }
    unsafe {
      self
        .transform
        .SetOutputType(0, &kind, 0)
        .map_err(|_| DecodeError::Rejected)?;
    }
    Ok(())
  }
}

fn bind(
  transform: &IMFTransform,
  description: &[u8],
  sample_rate: u32,
  channel_count: u32,
) -> Result<(bool, u32, u32), DecodeError> {
  unsafe {
    if let Ok(attributes) = transform.GetAttributes() {
      let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
    }
    let input = MFCreateMediaType().map_err(|_| DecodeError::Rejected)?;
    input
      .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, sample_rate)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channel_count)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetBlob(&MF_MT_USER_DATA, &user_data(description))
      .map_err(|_| DecodeError::Rejected)?;
    transform
      .SetInputType(0, &input, 0)
      .map_err(|_| DecodeError::Unsupported)?;
  }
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
  let (kind, float) = chosen.ok_or(DecodeError::Rejected)?;
  let rate = unsafe { kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }
    .unwrap_or(sample_rate);
  let channels = unsafe { kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }
    .unwrap_or(channel_count);
  let rate = if rate == 0 { sample_rate } else { rate };
  let channels = if channels == 0 {
    channel_count
  } else {
    channels
  };
  if channels == 0 || channels > 32 {
    return Err(DecodeError::Rejected);
  }
  let bits = if float { 32 } else { 16 };
  let block = channels.saturating_mul(bits / 8);
  unsafe {
    kind
      .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)
      .map_err(|_| DecodeError::Rejected)?;
    kind
      .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)
      .map_err(|_| DecodeError::Rejected)?;
    kind
      .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, bits)
      .map_err(|_| DecodeError::Rejected)?;
    kind
      .SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block)
      .map_err(|_| DecodeError::Rejected)?;
    kind
      .SetUINT32(
        &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
        rate.saturating_mul(block),
      )
      .map_err(|_| DecodeError::Rejected)?;
    transform
      .SetOutputType(0, &kind, 0)
      .map_err(|_| DecodeError::Rejected)?;
  }
  Ok((float, rate, channels))
}

/// One frame in 100-nanosecond units. HE-AAC and HE-AAC v2 use 2048 samples.
fn frame_hns(description: &[u8], sample_rate: u32) -> i64 {
  let aot = description.first().copied().unwrap_or(0) >> 3;
  let samples: i64 = if aot == 5 || aot == 29 { 2048 } else { 1024 };
  let rate = i64::from(sample_rate.max(1));
  samples.saturating_mul(10_000_000) / rate
}

/// Twelve bytes, then the AudioSpecificConfig. Payload type 0 is raw AAC.
fn user_data(description: &[u8]) -> Vec<u8> {
  let mut blob = vec![0u8; 12 + description.len()];
  blob[2] = 0xfe;
  blob[12..].copy_from_slice(description);
  blob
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

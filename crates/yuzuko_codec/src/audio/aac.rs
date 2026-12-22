//! Platform AAC decode.
//!
//! A present description is an AudioSpecificConfig, and each chunk is one
//! raw frame. An empty description is ADTS: the first header builds that
//! config, and every header is removed before the frame. Darwin decodes
//! with AudioToolbox. Windows decodes with the Media Foundation AAC
//! transform. Linux has no platform AAC decoder, so opening fails. No AAC
//! implementation is linked into this crate.

#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::collections::VecDeque;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::PlanarPcm;
use crate::error::DecodeError;

use super::Pcm;

#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::platform::AacSession;

#[cfg(any(target_os = "macos", target_os = "windows", test))]
const RATES: [u32; 13] = [
  96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000,
  12_000, 11_025, 8_000, 7_350,
];

pub struct AacDecoder {
  #[cfg(any(target_os = "macos", target_os = "windows"))]
  session: Option<AacSession>,
  #[cfg(any(target_os = "macos", target_os = "windows"))]
  adts: bool,
  #[cfg(any(target_os = "macos", target_os = "windows"))]
  channels: u32,
  /// Timestamps of the frames the platform decoder has not returned.
  #[cfg(any(target_os = "macos", target_os = "windows"))]
  pending: VecDeque<f64>,
}

impl AacDecoder {
  pub fn open(
    description: &[u8],
    sample_rate: u32,
    channel_count: u32,
  ) -> Result<Self, DecodeError> {
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      let _ = (description, sample_rate, channel_count);
      Err(DecodeError::Unsupported)
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
      if sample_rate == 0 || channel_count == 0 {
        return Err(DecodeError::Rejected);
      }
      if description.is_empty() {
        return Ok(Self {
          session: None,
          adts: true,
          channels: channel_count,
          pending: VecDeque::new(),
        });
      }
      let session = AacSession::open(description, sample_rate, channel_count)?;
      Ok(Self {
        session: Some(session),
        adts: false,
        channels: channel_count,
        pending: VecDeque::new(),
      })
    }
  }

  /// `None` when the platform decoder holds the frame. The PCM of a held frame
  /// is returned later with that frame's own timestamp.
  pub fn decode(
    &mut self,
    bytes: &[u8],
    timestamp: f64,
  ) -> Result<Option<Pcm>, DecodeError> {
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      let _ = (bytes, timestamp);
      Err(DecodeError::Unsupported)
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
      let payload = if self.adts {
        let (asc, payload, rate, channels) = split_adts(bytes)?;
        if self.session.is_none() {
          let channels = if channels == 0 {
            self.channels
          } else {
            channels
          };
          self.session = Some(AacSession::open(&asc, rate, channels)?);
          self.channels = channels;
        }
        payload
      } else if bytes.is_empty() {
        return Err(DecodeError::Rejected);
      } else {
        bytes.to_vec()
      };
      let Some(session) = self.session.as_mut() else {
        return Err(DecodeError::Rejected);
      };
      self.pending.push_back(timestamp);
      let produced = session.decode(&payload)?;
      Ok(self.stamp(produced))
    }
  }

  /// Returns the frame the platform decoder still holds.
  pub fn flush(&mut self) -> Result<Option<Pcm>, DecodeError> {
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
      Ok(None)
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
      let Some(session) = self.session.as_mut() else {
        return Ok(None);
      };
      if self.pending.is_empty() {
        return Ok(None);
      }
      let produced = session.flush()?;
      let pcm = self.stamp(produced);
      self.pending.clear();
      Ok(pcm)
    }
  }

  #[cfg(any(target_os = "macos", target_os = "windows"))]
  fn stamp(&mut self, produced: Option<PlanarPcm>) -> Option<Pcm> {
    let (rate, channels) = produced?;
    let timestamp = self.pending.pop_front()?;
    Some(Pcm {
      rate,
      channels,
      timestamp,
    })
  }
}

/// One ADTS frame. `blocks` other than 0 is rejected: the WPT file stores
/// one raw frame per header.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn split_adts(
  bytes: &[u8],
) -> Result<(Vec<u8>, Vec<u8>, u32, u32), DecodeError> {
  if bytes.len() < 7 || bytes[0] != 0xff || bytes[1] & 0xf0 != 0xf0 {
    return Err(DecodeError::Rejected);
  }
  let protection_absent = bytes[1] & 0x01 == 1;
  let profile = bytes[2] >> 6;
  let freq = (bytes[2] >> 2) & 0x0f;
  let channel = u32::from(((bytes[2] & 0x01) << 2) | (bytes[3] >> 6));
  let frame_length = (usize::from(bytes[3] & 0x03) << 11)
    | (usize::from(bytes[4]) << 3)
    | (usize::from(bytes[5]) >> 5);
  let blocks = bytes[6] & 0x03;
  let header = if protection_absent { 7 } else { 9 };
  if blocks != 0
    || frame_length < header
    || frame_length > bytes.len()
    || usize::from(freq) >= RATES.len()
  {
    return Err(DecodeError::Rejected);
  }
  let payload = bytes[header..frame_length].to_vec();
  if payload.is_empty() {
    return Err(DecodeError::Rejected);
  }
  let aot = u16::from(profile) + 1;
  let bits = (aot << 11) | (u16::from(freq) << 7) | ((channel as u16) << 3);
  let asc = vec![(bits >> 8) as u8, (bits & 0xff) as u8];
  Ok((asc, payload, RATES[usize::from(freq)], channel))
}

#[cfg(test)]
mod tests {
  use super::split_adts;

  #[test]
  fn adts_header_builds_the_config() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/wpt/suite/webcodecs/sfx.adts");
    let file = std::fs::read(path).expect("sfx.adts");
    let (asc, payload, rate, channels) =
      split_adts(&file[..248]).expect("header");
    assert_eq!(rate, 48_000);
    assert_eq!(channels, 1);
    assert_eq!(asc, vec![0x11, 0x88]);
    assert!(!payload.is_empty());
    assert!(split_adts(&[0xff, 0xf0]).is_err());
  }
}

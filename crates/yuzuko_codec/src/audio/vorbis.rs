//! Vorbis packet decode for `AudioDecoder`.
//!
//! `description` holds the three Vorbis headers, in any of the layouts
//! `xiph_headers` reads. The identification header's
//! channel count and sample rate replace the configured values. One chunk is
//! one audio packet. The first packet after open or `reset_overlap` primes
//! the window and produces no audio. The next packet that produces samples
//! uses that priming timestamp, and a negative one increases by half of the
//! short block. Later packets copy their timestamp. Output is planar `f32`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use lewton::audio::PreviousWindowRight;
use lewton::header::IdentHeader;
use lewton::header::SetupHeader;

use crate::error::DecodeError;

use super::Pcm;

pub struct VorbisStream {
  ident: IdentHeader,
  setup: SetupHeader,
  window: PreviousWindowRight,
  rate: f64,
  /// Microseconds in half of the short block. Added to a negative priming
  /// timestamp only.
  discard_us: f64,
  primed: bool,
  prime_timestamp: f64,
  /// The next emitted packet uses `prime_timestamp`.
  use_prime_timestamp: bool,
}

impl VorbisStream {
  pub fn open(
    description: &[u8],
    _sample_rate: u32,
    _channels: u32,
  ) -> Result<Self, DecodeError> {
    let packets = xiph_headers(description)?;
    let opened = catch_unwind(AssertUnwindSafe(|| open_headers(&packets)));
    match opened {
      Ok(Ok((ident, setup))) => {
        let rate = f64::from(ident.audio_sample_rate);
        let discard_us = half_short_block_us(ident.blocksize_0, rate);
        Ok(Self {
          ident,
          setup,
          window: PreviousWindowRight::new(),
          rate,
          discard_us,
          primed: false,
          prime_timestamp: 0.0,
          use_prime_timestamp: false,
        })
      }
      Ok(Err(error)) => Err(error),
      Err(_) => Err(DecodeError::Unsupported),
    }
  }

  pub fn decode(
    &mut self,
    bytes: &[u8],
    timestamp: f64,
  ) -> Result<Option<Pcm>, DecodeError> {
    let decoded = catch_unwind(AssertUnwindSafe(|| {
      lewton::audio::read_audio_packet(
        &self.ident,
        &self.setup,
        bytes,
        &mut self.window,
      )
    }));
    let packet = match decoded {
      Ok(Ok(packet)) => packet,
      Ok(Err(_)) | Err(_) => return Err(DecodeError::Rejected),
    };
    if !self.primed {
      self.primed = true;
      self.prime_timestamp = timestamp;
      self.use_prime_timestamp = true;
      return Ok(None);
    }
    if packet.is_empty() || packet.iter().all(|channel| channel.is_empty()) {
      return Ok(None);
    }
    let frames = packet[0].len();
    if packet.iter().any(|channel| channel.len() != frames) {
      return Err(DecodeError::Rejected);
    }
    let channels = packet
      .into_iter()
      .map(|channel| {
        channel
          .into_iter()
          .map(|sample| f32::from(sample) / 32768.0)
          .collect()
      })
      .collect();
    let timestamp = if self.use_prime_timestamp {
      self.use_prime_timestamp = false;
      if self.prime_timestamp < 0.0 {
        self.prime_timestamp + self.discard_us
      } else {
        self.prime_timestamp
      }
    } else {
      timestamp
    };
    Ok(Some(Pcm {
      rate: self.rate,
      channels,
      timestamp,
    }))
  }

  /// Drop the overlap window. The next packet primes the decoder again.
  pub fn reset_overlap(&mut self) {
    self.window = PreviousWindowRight::new();
    self.primed = false;
    self.use_prime_timestamp = false;
  }
}

fn half_short_block_us(exponent: u8, rate: f64) -> f64 {
  if exponent == 0 || rate <= 0.0 {
    return 0.0;
  }
  let samples = f64::from(1u32 << (exponent - 1));
  (samples / rate * 1_000_000.0).round()
}

fn open_headers(
  packets: &[Vec<u8>; 3],
) -> Result<(IdentHeader, SetupHeader), DecodeError> {
  let ident = lewton::header::read_header_ident(&packets[0])
    .map_err(|_| DecodeError::Unsupported)?;
  lewton::header::read_header_comment(&packets[1])
    .map_err(|_| DecodeError::Unsupported)?;
  let setup = lewton::header::read_header_setup(
    &packets[2],
    ident.audio_channels,
    (ident.blocksize_0, ident.blocksize_1),
  )
  .map_err(|_| DecodeError::Unsupported)?;
  Ok((ident, setup))
}

/// Three Vorbis headers from one `description`.
///
/// Muxers disagree about this layout, so three are read, and the first that
/// yields an identification (`0x01`), comment (`0x03`), and setup (`0x05`)
/// header wins.
fn xiph_headers(description: &[u8]) -> Result<[Vec<u8>; 3], DecodeError> {
  [counted_packets, counted_laces, length_prefixed]
    .iter()
    .filter_map(|layout| layout(description))
    .find(|[ident, comment, setup]| {
      ident.first() == Some(&0x01)
        && comment.first() == Some(&0x03)
        && setup.first() == Some(&0x05)
    })
    .ok_or(DecodeError::Unsupported)
}

/// One Xiph-laced size. A lace of 255 continues it.
fn laced_size(bytes: &mut &[u8]) -> Option<usize> {
  let mut size = 0usize;
  loop {
    let (&lace, rest) = bytes.split_first()?;
    *bytes = rest;
    size = size.checked_add(usize::from(lace))?;
    if lace != 255 {
      return Some(size);
    }
  }
}

fn take(bytes: &mut &[u8], size: usize) -> Option<Vec<u8>> {
  let (packet, rest) = bytes.split_at_checked(size)?;
  *bytes = rest;
  Some(packet.to_vec())
}

/// Matroska `CodecPrivate`: the packet count minus one, the laced sizes of the
/// first two headers, then the three headers.
fn counted_packets(description: &[u8]) -> Option<[Vec<u8>; 3]> {
  let mut bytes = description.strip_prefix(&[2])?;
  let first = laced_size(&mut bytes)?;
  let second = laced_size(&mut bytes)?;
  let ident = take(&mut bytes, first)?;
  let comment = take(&mut bytes, second)?;
  Some([ident, comment, bytes.to_vec()])
}

/// The number of lace bytes, then that many laces. They size every header, or
/// every header except the last.
fn counted_laces(description: &[u8]) -> Option<[Vec<u8>; 3]> {
  let (&count, rest) = description.split_first()?;
  let (mut laces, mut payload) = rest.split_at_checked(usize::from(count))?;
  let mut packets = Vec::new();
  while !laces.is_empty() {
    let size = laced_size(&mut laces)?;
    packets.push(take(&mut payload, size)?);
  }
  if !payload.is_empty() {
    packets.push(payload.to_vec());
  }
  packets.try_into().ok()
}

/// Each header behind its big-endian 16-bit length, as FFmpeg also accepts.
fn length_prefixed(description: &[u8]) -> Option<[Vec<u8>; 3]> {
  let mut bytes = description;
  let mut packet = || {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    bytes = rest;
    take(&mut bytes, usize::from(u16::from_be_bytes(*length)))
  };
  let packets = [packet()?, packet()?, packet()?];
  bytes.is_empty().then_some(packets)
}

#[cfg(test)]
mod tests {
  use super::*;

  const PRIVATE: &[u8] =
    include_bytes!("../../../../tests/fixtures/webcodecs/vorbis.private");

  /// Standard Xiph extradata, as in Matroska `CodecPrivate`: the packet count
  /// minus one (2), the Xiph-laced sizes of the first two headers, then the
  /// three headers.
  fn extradata(headers: &[Vec<u8>; 3]) -> Vec<u8> {
    let mut out = vec![2];
    for header in &headers[..2] {
      out.extend(std::iter::repeat_n(255, header.len() / 255));
      out.push((header.len() % 255) as u8);
    }
    for header in headers {
      out.extend_from_slice(header);
    }
    out
  }

  /// A comment header with one user comment of `length` bytes.
  fn comment_header(length: usize) -> Vec<u8> {
    let mut out = b"\x03vorbis".to_vec();
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    let mut comment = b"TITLE=".to_vec();
    comment.resize(length, b'a');
    out.extend_from_slice(&(length as u32).to_le_bytes());
    out.extend_from_slice(&comment);
    out.push(1);
    out
  }

  #[test]
  fn xiph_extradata_with_a_header_of_255_bytes_or_more_opens() {
    let mut headers = xiph_headers(PRIVATE).expect("fixture");
    headers[1] = comment_header(16);
    VorbisStream::open(&extradata(&headers), 48_000, 2).expect("short comment");
    headers[1] = comment_header(300);
    let description = extradata(&headers);
    assert_eq!(description[0], 2);
    let opened = VorbisStream::open(&description, 48_000, 2);
    assert!(opened.is_ok(), "long comment: {:?}", opened.err());
  }

  #[test]
  fn length_prefixed_headers_open() {
    let headers = xiph_headers(PRIVATE).expect("fixture");
    let mut description = Vec::new();
    for header in &headers {
      let length = u16::try_from(header.len()).expect("length");
      description.extend(length.to_be_bytes());
      description.extend(header);
    }
    assert!(VorbisStream::open(&description, 48_000, 2).is_ok());
  }
}

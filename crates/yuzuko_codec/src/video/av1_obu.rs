//! AV1 sequence and frame headers for the Linux VA-API decoder.
//!
//! VA-API does not accept an OBU sequence. This parser reads the
//! uncompressed header and splits out each tile. The driver decodes the
//! tile bytes. A session opens for profile 0 at 8-bit or 10-bit 4:2:0.
//! Superres and a non-zero scalability layer are rejected.
//!
//! Windows reads only the color of a sequence header from it.

use crate::error::DecodeError;
#[cfg(any(test, target_os = "windows"))]
use yuzuko_image::Yuv;

#[cfg(any(test, target_os = "linux"))]
mod frame;
#[cfg(any(test, target_os = "linux"))]
pub(crate) use frame::{Frame, Grain, Picture, Stream};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Select {
  Off,
  On,
  Adaptive,
}

#[cfg_attr(
  all(target_os = "windows", not(test)),
  expect(dead_code, reason = "only the VA-API decoder reads these fields")
)]
#[derive(Clone, Copy)]
struct OperatingPoint {
  idc: u16,
  decoder_model: bool,
}

/// Sequence header fields the picture parameter buffer repeats.
#[cfg_attr(
  all(target_os = "windows", not(test)),
  expect(dead_code, reason = "only the VA-API decoder reads these fields")
)]
#[derive(Clone)]
pub(crate) struct Sequence {
  pub(crate) profile: u8,
  pub(crate) still_picture: bool,
  pub(crate) reduced_still: bool,
  pub(crate) max_width: u32,
  pub(crate) max_height: u32,
  pub(crate) bit_depth: u8,
  pub(crate) monochrome: bool,
  pub(crate) full_range: bool,
  pub(crate) subsampling_x: bool,
  pub(crate) subsampling_y: bool,
  pub(crate) chroma_sample_position: u8,
  pub(crate) matrix: u8,
  pub(crate) sb128: bool,
  pub(crate) filter_intra: bool,
  pub(crate) intra_edge_filter: bool,
  pub(crate) inter_intra: bool,
  pub(crate) masked_compound: bool,
  pub(crate) warped_motion: bool,
  pub(crate) dual_filter: bool,
  pub(crate) order_hint: bool,
  pub(crate) jnt_comp: bool,
  pub(crate) ref_frame_mvs: bool,
  pub(crate) screen_content_tools: Select,
  pub(crate) force_integer_mv: Select,
  pub(crate) order_hint_bits: u8,
  pub(crate) superres: bool,
  pub(crate) cdef: bool,
  pub(crate) restoration: bool,
  pub(crate) film_grain: bool,
  pub(crate) separate_uv_delta_q: bool,
  width_bits: u8,
  height_bits: u8,
  frame_id_present: bool,
  frame_id_bits: u8,
  delta_frame_id_bits: u8,
  decoder_model: bool,
  equal_picture_interval: bool,
  buffer_removal_bits: u8,
  presentation_delay_bits: u8,
  operating_points: Vec<OperatingPoint>,
}

impl Sequence {
  #[cfg(any(test, target_os = "linux"))]
  pub(crate) fn hardware_profile(&self) -> bool {
    self.profile == 0
      && matches!(self.bit_depth, 8 | 10)
      && !self.monochrome
      && self.subsampling_x
      && self.subsampling_y
      && self.max_width > 0
      && self.max_height > 0
  }
}

#[cfg(any(test, target_os = "windows"))]
/// The conversion the last sequence header in `bytes` signals. `bytes` is a
/// run of OBUs, such as the `av1C` config OBUs or one temporal unit. `None`
/// when no sequence header parses. The Windows decoder is the caller.
pub(crate) fn sequence_color(bytes: &[u8]) -> Option<Yuv> {
  let mut color = None;
  let mut pos = 0usize;
  while pos < bytes.len() {
    let header = bytes[pos];
    if header & 0x80 != 0 {
      return color;
    }
    let kind = (header >> 3) & 0x0f;
    let extension = header & 0x04 != 0;
    let has_size = header & 0x02 != 0;
    let payload_at = pos + 1 + usize::from(extension);
    let (start, end) = if has_size {
      let (len, after) = leb128(bytes, payload_at).ok()?;
      (after, after.checked_add(len)?)
    } else {
      (payload_at, bytes.len())
    };
    if start > bytes.len() || end > bytes.len() {
      return color;
    }
    if kind == 1
      && let Ok(sequence) = parse_sequence(&bytes[start..end])
    {
      color = Some(Yuv::from_cicp(sequence.matrix, sequence.full_range));
    }
    pos = end;
  }
  color
}

fn parse_sequence(payload: &[u8]) -> Result<Sequence, DecodeError> {
  let mut bits = Bits::new(payload);
  let profile = bits.bits(3)? as u8;
  if profile > 2 {
    return Err(DecodeError::Rejected);
  }
  let still_picture = bits.bit()?;
  let reduced_still = bits.bit()?;
  if reduced_still && !still_picture {
    return Err(DecodeError::Rejected);
  }
  let mut operating_points = Vec::new();
  let mut decoder_model = false;
  let mut equal_picture_interval = false;
  let mut buffer_removal_bits = 0u8;
  let mut presentation_delay_bits = 0u8;
  let mut encoder_delay_bits = 0u8;
  if reduced_still {
    let _level = bits.bits(3)?;
    let _minor = bits.bits(2)?;
    operating_points.push(OperatingPoint {
      idc: 0,
      decoder_model: false,
    });
  } else {
    if bits.bit()? {
      let _units = bits.bits(32)?;
      let _scale = bits.bits(32)?;
      equal_picture_interval = bits.bit()?;
      if equal_picture_interval && bits.uvlc()? == u32::MAX {
        return Err(DecodeError::Rejected);
      }
      decoder_model = bits.bit()?;
      if decoder_model {
        encoder_delay_bits = bits.bits(5)? as u8 + 1;
        let _tick = bits.bits(32)?;
        buffer_removal_bits = bits.bits(5)? as u8 + 1;
        presentation_delay_bits = bits.bits(5)? as u8 + 1;
      }
    }
    let display_model = bits.bit()?;
    let count = bits.bits(5)? as usize + 1;
    for _ in 0..count {
      let idc = bits.bits(12)? as u16;
      if idc != 0 && (idc & 0xff == 0 || idc & 0xf00 == 0) {
        return Err(DecodeError::Rejected);
      }
      let major = 2 + bits.bits(3)?;
      let _minor = bits.bits(2)?;
      if major > 3 {
        let _tier = bits.bit()?;
      }
      let mut point = OperatingPoint {
        idc,
        decoder_model: false,
      };
      if decoder_model {
        point.decoder_model = bits.bit()?;
        if point.decoder_model {
          let _decoder = bits.bits(u32::from(encoder_delay_bits))?;
          let _encoder = bits.bits(u32::from(encoder_delay_bits))?;
          let _low = bits.bit()?;
        }
      }
      if display_model && bits.bit()? {
        let _delay = bits.bits(4)?;
      }
      operating_points.push(point);
    }
  }
  let width_bits = bits.bits(4)? as u8 + 1;
  let height_bits = bits.bits(4)? as u8 + 1;
  let max_width = bits.bits(u32::from(width_bits))? + 1;
  let max_height = bits.bits(u32::from(height_bits))? + 1;
  let mut frame_id_present = false;
  let mut delta_frame_id_bits = 0u8;
  let mut frame_id_bits = 0u8;
  if !reduced_still {
    frame_id_present = bits.bit()?;
    if frame_id_present {
      delta_frame_id_bits = bits.bits(4)? as u8 + 2;
      frame_id_bits = bits.bits(3)? as u8 + delta_frame_id_bits + 1;
    }
  }
  let sb128 = bits.bit()?;
  let filter_intra = bits.bit()?;
  let intra_edge_filter = bits.bit()?;
  let inter_intra;
  let masked_compound;
  let warped_motion;
  let dual_filter;
  let order_hint;
  let jnt_comp;
  let ref_frame_mvs;
  let screen_content_tools;
  let force_integer_mv;
  let order_hint_bits;
  if reduced_still {
    inter_intra = false;
    masked_compound = false;
    warped_motion = false;
    dual_filter = false;
    order_hint = false;
    jnt_comp = false;
    ref_frame_mvs = false;
    screen_content_tools = Select::Adaptive;
    force_integer_mv = Select::Adaptive;
    order_hint_bits = 0;
  } else {
    inter_intra = bits.bit()?;
    masked_compound = bits.bit()?;
    warped_motion = bits.bit()?;
    dual_filter = bits.bit()?;
    order_hint = bits.bit()?;
    if order_hint {
      jnt_comp = bits.bit()?;
      ref_frame_mvs = bits.bit()?;
    } else {
      jnt_comp = false;
      ref_frame_mvs = false;
    }
    screen_content_tools = if bits.bit()? {
      Select::Adaptive
    } else if bits.bit()? {
      Select::On
    } else {
      Select::Off
    };
    // `Off` does not consume the following bits. The `||` keeps that order.
    force_integer_mv = if screen_content_tools == Select::Off || bits.bit()? {
      Select::Adaptive
    } else if bits.bit()? {
      Select::On
    } else {
      Select::Off
    };
    order_hint_bits = if order_hint {
      bits.bits(3)? as u8 + 1
    } else {
      0
    };
  }
  let superres = bits.bit()?;
  let cdef = bits.bit()?;
  let restoration = bits.bit()?;
  let mut bit_depth = 8u8;
  if bits.bit()? {
    bit_depth = 10;
    if profile == 2 && bits.bit()? {
      bit_depth = 12;
    }
  }
  let monochrome = if profile == 1 { false } else { bits.bit()? };
  let described = bits.bit()?;
  let (primaries, transfer, matrix) = if described {
    (bits.bits(8)?, bits.bits(8)?, bits.bits(8)? as u8)
  } else {
    (2, 2, 2)
  };
  let full_range;
  let subsampling_x;
  let subsampling_y;
  let mut chroma_sample_position = 0u8;
  if monochrome {
    full_range = bits.bit()?;
    subsampling_x = true;
    subsampling_y = true;
  } else if primaries == 1 && transfer == 13 && matrix == 0 {
    return Err(DecodeError::Rejected);
  } else {
    full_range = bits.bit()?;
    match profile {
      0 => {
        subsampling_x = true;
        subsampling_y = true;
      }
      1 => {
        subsampling_x = false;
        subsampling_y = false;
      }
      _ => {
        if bit_depth == 12 {
          subsampling_x = bits.bit()?;
          subsampling_y = if subsampling_x { bits.bit()? } else { false };
        } else {
          subsampling_x = true;
          subsampling_y = false;
        }
      }
    }
    if subsampling_x && subsampling_y {
      chroma_sample_position = bits.bits(2)? as u8;
    }
  }
  let separate_uv_delta_q = if monochrome { false } else { bits.bit()? };
  let film_grain = bits.bit()?;
  trailing_bits(&mut bits)?;
  if bits.pos != bits.data.len() * 8 {
    return Err(DecodeError::Rejected);
  }
  Ok(Sequence {
    profile,
    still_picture,
    reduced_still,
    max_width,
    max_height,
    bit_depth,
    monochrome,
    full_range,
    subsampling_x,
    subsampling_y,
    chroma_sample_position,
    matrix,
    sb128,
    filter_intra,
    intra_edge_filter,
    inter_intra,
    masked_compound,
    warped_motion,
    dual_filter,
    order_hint,
    jnt_comp,
    ref_frame_mvs,
    screen_content_tools,
    force_integer_mv,
    order_hint_bits,
    superres,
    cdef,
    restoration,
    film_grain,
    separate_uv_delta_q,
    width_bits,
    height_bits,
    frame_id_present,
    frame_id_bits,
    delta_frame_id_bits,
    decoder_model,
    equal_picture_interval,
    buffer_removal_bits,
    presentation_delay_bits,
    operating_points,
  })
}

struct Bits<'a> {
  data: &'a [u8],
  pos: usize,
}

impl<'a> Bits<'a> {
  fn new(data: &'a [u8]) -> Self {
    Self { data, pos: 0 }
  }

  fn bit(&mut self) -> Result<bool, DecodeError> {
    let byte = *self.data.get(self.pos / 8).ok_or(DecodeError::Rejected)?;
    let shift = 7 - (self.pos % 8);
    self.pos += 1;
    Ok((byte >> shift) & 1 == 1)
  }

  fn bits(&mut self, n: u32) -> Result<u32, DecodeError> {
    if n > 32 {
      return Err(DecodeError::Rejected);
    }
    let mut value = 0u64;
    for _ in 0..n {
      value = (value << 1) | u64::from(self.bit()?);
    }
    Ok(value as u32)
  }

  /// Unsigned variable-length code. A run of 32 zeros is rejected.
  fn uvlc(&mut self) -> Result<u32, DecodeError> {
    if self.bit()? {
      return Ok(0);
    }
    let mut zeros = 0u32;
    loop {
      zeros += 1;
      if zeros == 32 {
        return Err(DecodeError::Rejected);
      }
      if self.bit()? {
        break;
      }
    }
    Ok(((1u32 << zeros) - 1).wrapping_add(self.bits(zeros)?))
  }
}

fn leb128(bytes: &[u8], offset: usize) -> Result<(usize, usize), DecodeError> {
  let mut value = 0u64;
  let mut shift = 0;
  let mut pos = offset;
  loop {
    if shift > 28 {
      return Err(DecodeError::Rejected);
    }
    let byte = *bytes.get(pos).ok_or(DecodeError::Rejected)?;
    pos += 1;
    value |= u64::from(byte & 0x7f) << shift;
    if byte & 0x80 == 0 {
      let len = usize::try_from(value).map_err(|_| DecodeError::Rejected)?;
      return Ok((len, pos));
    }
    shift += 7;
  }
}

fn trailing_bits(bits: &mut Bits<'_>) -> Result<(), DecodeError> {
  if !bits.bit()? {
    return Err(DecodeError::Rejected);
  }
  byte_align(bits)
}

fn byte_align(bits: &mut Bits<'_>) -> Result<(), DecodeError> {
  while !bits.pos.is_multiple_of(8) {
    if bits.bit()? {
      return Err(DecodeError::Rejected);
    }
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::{Picture, Stream};
  use crate::mp4::parse;
  use crate::video::av1::config_obus;
  use yuzuko_image::Yuv;

  fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
      .step_by(2)
      .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
      .collect()
  }

  #[test]
  fn obu_temporal_units_are_shown_keyframes() {
    let bytes = hex(
      "12000a0b020000049dffffc0af9004321c10008f0012488202084400ad3b67001eb5db79529bb8b9afe3b87a5012000a0b020000049dffffc0af9004321c10048f0012488202084400ad3b67001eb5db79529bb8b9afe3b87a50",
    );
    let mut stream = Stream::new();
    let pictures = stream.push(&bytes).expect("obu");
    assert_eq!(pictures.len(), 2);
    for picture in pictures {
      let Picture::Frame(frame) = picture else {
        panic!("show existing");
      };
      assert!(frame.show);
      assert_eq!(frame.frame_type, 0);
      assert!(!frame.superres);
      assert_eq!((frame.upscaled_width, frame.height), (256, 256));
      assert_eq!(frame.tiles.len(), 1);
      assert!(!frame.tiles[0].bytes.is_empty());
    }
    let sequence = stream.sequence().expect("sequence");
    assert!(sequence.hardware_profile());
    assert!(!sequence.full_range);
    // The header describes no color, so the conversion is studio BT.709.
    assert_eq!(super::sequence_color(&bytes), Some(Yuv::BT709_LIMITED));
    assert_eq!(super::sequence_color(&bytes[..3]), None);

    // A frame header OBU that shows the frame in slot 0 again.
    let shown = stream.push(&[0x1A, 0x01, 0x88]).expect("show existing");
    assert!(matches!(shown[..], [Picture::ShowExisting { slot: 0 }]));
  }

  #[test]
  fn mp4_samples_match_the_coded_size() {
    for (name, width, height) in
      [("red-av1-256.mp4", 256, 256), ("red-av1.mp4", 16, 16)]
    {
      let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/media")
        .join(name);
      let bytes = std::fs::read(&path).unwrap();
      let movie = parse(&bytes).unwrap();
      let track = movie.video.into_iter().next().unwrap();
      assert_eq!((track.coded_width, track.coded_height), (width, height));
      let mut stream = Stream::new();
      let config = config_obus(&track.description).unwrap();
      assert!(stream.push(config).unwrap().is_empty());
      let sequence = stream.sequence().unwrap();
      assert!(sequence.hardware_profile());
      assert_eq!((sequence.max_width, sequence.max_height), (width, height));
      assert_eq!(track.samples.len(), 2);
      for sample in &track.samples {
        let pictures = stream.push(sample.bytes(&bytes)).unwrap();
        assert_eq!(pictures.len(), 1);
        let Picture::Frame(frame) = &pictures[0] else {
          panic!("show existing");
        };
        assert!(frame.show);
        assert_eq!(frame.frame_type, 0);
        assert!(!frame.superres);
        assert_eq!((frame.upscaled_width, frame.height), (width, height));
        assert_eq!(frame.tiles.len(), 1);
        assert!(!frame.tiles[0].bytes.is_empty());
      }
    }
  }

  #[test]
  fn ten_bit_profile0_sequence_matches_the_av1c() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/media/green-av1-10.mp4");
    let bytes = std::fs::read(&path).expect("fixture");
    let movie = parse(&bytes).expect("mp4");
    let track = movie.video.into_iter().next().expect("video");
    assert_eq!(
      crate::video::av1::hardware_bit_depth(&track.description),
      Some(10)
    );
    let obus = config_obus(&track.description).expect("av1C");
    assert!(!obus.is_empty());
    let mut stream = Stream::new();
    assert!(stream.push(obus).expect("config").is_empty());
    let sequence = stream.sequence().expect("sequence");
    assert!(sequence.hardware_profile());
    assert_eq!(sequence.bit_depth, 10);
    assert_eq!((sequence.max_width, sequence.max_height), (64, 64));
    let sample = track.samples[0].bytes(&bytes);
    stream.push(sample).expect("sample agrees on bit depth");
  }
}

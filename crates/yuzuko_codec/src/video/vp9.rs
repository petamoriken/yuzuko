//! VP9 codec strings, `vpcC` records, and the rusty_vp9 decoder.
//!
//! `configure` accepts profiles 0–3 when the bit depth and chroma
//! subsampling match the profile. Profile 0 at 8-bit 4:2:0 and profile 2
//! at 10-bit 4:2:0 can also open the platform hardware decoder. That
//! choice is made by the backend, which asks [`hardware_vpc`] for the
//! record.

use rusty_vp9::{
  BitReader, DecodedFrame, Vp9Decoder, parse_uncompressed_header,
};
use yuzuko_image::{ColorSpace, Raster, within_limits};

use crate::error::DecodeError;
use crate::video::color::{Yuv, yuv_to_rgb};

const CS_RGB: u32 = 7;

struct CodecString {
  profile: u8,
  level: u8,
  bit_depth: u8,
  chroma: Option<u8>,
}

struct Vpcc {
  profile: u8,
  bit_depth: u8,
  chroma: u8,
}

/// A parsed `vp09` string. Profile is 0–3. Bit depth and chroma, when the
/// string names chroma, match that profile. A malformed string is not.
pub(crate) fn string_supported(codec: &str) -> bool {
  parse_string(codec).is_some()
}

/// An omitted or empty description is a raw frame. A present `vpcC` must
/// match the string on profile and bit depth, and on chroma when the
/// string includes it. `00` and `01` are both 4:2:0.
pub(crate) fn description_supported(
  codec: &str,
  description: Option<&[u8]>,
) -> bool {
  let Some(parsed) = parse_string(codec) else {
    return false;
  };
  match description {
    None | Some([]) => true,
    Some(bytes) => {
      parse_vpcc(bytes).is_some_and(|record| agrees(&parsed, &record))
    }
  }
}

/// A well-formed `vpcC` whose profile, bit depth, and chroma agree.
pub(crate) fn record_supported(bytes: &[u8]) -> bool {
  parse_vpcc(bytes).is_some()
}

pub(crate) struct Vp9Picture {
  pub width: u32,
  pub height: u32,
  pub bit_depth: u8,
  pub subsampling_x: u32,
  pub subsampling_y: u32,
  pub primaries: Option<&'static str>,
  pub transfer: Option<&'static str>,
  pub matrix: Option<&'static str>,
  pub full_range: bool,
  pub planes: Vec<Vec<u8>>,
  pub raster: Raster,
}

pub(crate) struct Vp9Session {
  decoder: Vp9Decoder,
  /// VP9 `color_space` from the latest key or intra frame. 0 is unknown.
  color_space: u32,
  full_range: bool,
}

impl Vp9Session {
  pub(crate) fn open() -> Self {
    Self {
      decoder: Vp9Decoder::new(),
      color_space: 0,
      full_range: false,
    }
  }

  pub(crate) fn send(
    &mut self,
    bytes: &[u8],
  ) -> Result<Vec<Vp9Picture>, DecodeError> {
    // The first header of a superframe sets the colour of every picture
    // that packet displays. An inter frame keeps the previous key or
    // intra colour. `FrameHeader` does not carry `color_range`.
    self.note_color(bytes);
    self
      .decoder
      .push(bytes, None)
      .map_err(|_| DecodeError::Rejected)?;
    self.pull()
  }

  pub(crate) fn flush(&mut self) -> Result<Vec<Vp9Picture>, DecodeError> {
    self.decoder.flush();
    self.pull()
  }

  fn pull(&mut self) -> Result<Vec<Vp9Picture>, DecodeError> {
    let mut frames = Vec::new();
    loop {
      match self.decoder.next_frame() {
        Ok(frame) => {
          frames.push(picture(frame, self.color_space, self.full_range)?)
        }
        Err(rusty_vp9::Error::Again | rusty_vp9::Error::Eof) => {
          return Ok(frames);
        }
        Err(_) => return Err(DecodeError::Rejected),
      }
    }
  }

  fn note_color(&mut self, bytes: &[u8]) {
    if let Some((color_space, full_range)) = signaled_space(bytes) {
      self.color_space = color_space;
      self.full_range = full_range;
    }
  }
}

/// `color_space` and full range of a key or intra-only frame. An inter frame,
/// a shown existing frame, and bytes that do not parse are `None`, so the
/// caller keeps the previous colour.
fn signaled_space(bytes: &[u8]) -> Option<(u32, bool)> {
  let mut reader = BitReader::new(bytes);
  let header = parse_uncompressed_header(&mut reader, &[(0, 0); 8]).ok()?;
  if header.show_existing_frame || !(header.key_frame || header.intra_only) {
    return None;
  }
  if header.color_space == CS_RGB {
    return Some((CS_RGB, true));
  }
  // Profile 0 intra-only frames do not carry `color_config`. The
  // implied space is BT.601, limited range.
  if header.intra_only && header.profile == 0 {
    return Some((header.color_space, false));
  }
  Some((header.color_space, color_range(bytes).unwrap_or(false)))
}

/// The conversion a key or intra-only frame signals, the same one a
/// rusty_vp9 picture draws with. A hardware session keeps the previous
/// conversion on `None`.
#[cfg_attr(
  not(any(test, target_os = "linux", target_os = "windows")),
  allow(dead_code)
)]
pub(crate) fn signaled_color(bytes: &[u8]) -> Option<Yuv> {
  signaled_space(bytes).map(|(space, full)| Yuv::from_vp9(space, full))
}

fn agrees(string: &CodecString, record: &Vpcc) -> bool {
  if string.profile != record.profile || string.bit_depth != record.bit_depth {
    return false;
  }
  match string.chroma {
    Some(chroma) => same_subsampling(chroma, record.chroma),
    None => true,
  }
}

fn same_subsampling(left: u8, right: u8) -> bool {
  fn class(value: u8) -> u8 {
    if value <= 1 { 0 } else { value }
  }
  class(left) == class(right)
}

fn parse_string(codec: &str) -> Option<CodecString> {
  let rest = codec.strip_prefix("vp09.")?;
  let parts: Vec<&str> = rest.split('.').collect();
  // `vp09.PP.LL.BB`, optional chroma, or chroma plus the four colour
  // fields. A partial colour suffix is not a string.
  if parts.len() != 3 && parts.len() != 4 && parts.len() != 8 {
    return None;
  }
  let profile = two_digits(parts[0])?;
  let level = two_digits(parts[1])?;
  let bit_depth = two_digits(parts[2])?;
  if profile > 3 || !known_level(level) {
    return None;
  }
  if bit_depth != 8 && bit_depth != 10 && bit_depth != 12 {
    return None;
  }
  let chroma = if parts.len() == 3 {
    None
  } else {
    let chroma = two_digits(parts[3])?;
    if chroma > 3 {
      return None;
    }
    Some(chroma)
  };
  if parts.len() == 8 {
    if two_digits(parts[4]).is_none()
      || two_digits(parts[5]).is_none()
      || two_digits(parts[6]).is_none()
    {
      return None;
    }
    let range = two_digits(parts[7])?;
    if range > 1 {
      return None;
    }
  }
  if !profile_allows(profile, bit_depth, chroma) {
    return None;
  }
  Some(CodecString {
    profile,
    level,
    bit_depth,
    chroma,
  })
}

/// Profile 0 at 8-bit 4:2:0, or profile 2 at 10-bit 4:2:0.
///
/// An empty `description` becomes a `vpcC` built from the codec string:
/// its profile, level, bit depth, and chroma, with BT.709, limited range,
/// and no initialization data. Chroma omitted from the string is 4:2:0.
/// A present record is returned unchanged when it is that same subset.
/// 12-bit, 4:2:2, and 4:4:4 are `None`, and the caller stays on rusty_vp9.
pub(crate) fn hardware_vpc(codec: &str, description: &[u8]) -> Option<Vec<u8>> {
  let parsed = parse_string(codec)?;
  if !hardware_subset(parsed.profile, parsed.bit_depth, parsed.chroma) {
    return None;
  }
  if description.is_empty() {
    return Some(synthesized_vpc(&parsed));
  }
  let record = parse_vpcc(description)?;
  if !agrees(&parsed, &record)
    || !hardware_subset(record.profile, record.bit_depth, Some(record.chroma))
  {
    return None;
  }
  Some(description.to_vec())
}

/// Profile and bit depth of a `vpcC` the platform decoder can open.
/// `(0, 8)` is 4:2:0 profile 0. `(2, 10)` is 4:2:0 profile 2.
/// Darwin does not consult this: VideoToolbox takes the record as one atom.
#[cfg_attr(
  not(any(target_os = "linux", target_os = "windows")),
  allow(dead_code)
)]
pub(crate) fn hardware_record(bytes: &[u8]) -> Option<(u8, u8)> {
  let record = parse_vpcc(bytes)?;
  if !hardware_subset(record.profile, record.bit_depth, Some(record.chroma)) {
    return None;
  }
  Some((record.profile, record.bit_depth))
}

fn hardware_subset(profile: u8, bit_depth: u8, chroma: Option<u8>) -> bool {
  if chroma.is_some_and(|value| value > 1) {
    return false;
  }
  matches!((profile, bit_depth), (0, 8) | (2, 10))
}

fn synthesized_vpc(parsed: &CodecString) -> Vec<u8> {
  let chroma = parsed.chroma.unwrap_or(0);
  let packed = (parsed.bit_depth << 4) | ((chroma & 0x7) << 1);
  vec![parsed.profile, parsed.level, packed, 1, 1, 1, 0, 0]
}

/// `vp09.PP.LL.BB.CC` and the 8-byte `vpcC` a demuxed VP9 track reports.
/// Colour is BT.709, the range bit is limited, and there is no
/// initialization data. An illegal profile, level, bit depth, or chroma
/// combination is `None`.
pub(crate) fn vpc_config(
  profile: u8,
  level: u8,
  bit_depth: u8,
  chroma: u8,
) -> Option<(String, Vec<u8>)> {
  if profile > 3
    || chroma > 3
    || !known_level(level)
    || !profile_allows(profile, bit_depth, Some(chroma))
  {
    return None;
  }
  let codec =
    format!("vp09.{profile:02}.{level:02}.{bit_depth:02}.{chroma:02}");
  let parsed = CodecString {
    profile,
    level,
    bit_depth,
    chroma: Some(chroma),
  };
  Some((codec, synthesized_vpc(&parsed)))
}

/// Profile, bit depth, and chroma of a keyframe uncompressed header.
/// `00` is 4:2:0, `02` is 4:2:2, and `03` is 4:4:4. A header that does
/// not parse, or that this runtime would reject, is `None`.
pub(crate) fn keyframe_features(bytes: &[u8]) -> Option<(u8, u8, u8)> {
  let mut reader = BitReader::new(bytes);
  let header = parse_uncompressed_header(&mut reader, &[(0, 0); 8]).ok()?;
  if !header.key_frame || header.show_existing_frame || !header.sized {
    return None;
  }
  let profile = u8::try_from(header.profile).ok()?;
  let bit_depth = u8::try_from(header.bit_depth).ok()?;
  let chroma = match (header.subsampling_x, header.subsampling_y) {
    (1, 1) => 0,
    (1, 0) => 2,
    (0, 0) => 3,
    _ => return None,
  };
  if header.color_space == CS_RGB && chroma != 3 {
    return None;
  }
  if !profile_allows(profile, bit_depth, Some(chroma)) {
    return None;
  }
  Some((profile, bit_depth, chroma))
}

fn known_level(level: u8) -> bool {
  matches!(
    level,
    10 | 11 | 20 | 21 | 30 | 31 | 40 | 41 | 50 | 51 | 52 | 60 | 61 | 62
  )
}

/// Profile 0 is 8-bit 4:2:0. Profile 1 is 8-bit 4:2:2 or 4:4:4.
/// Profile 2 is 10- or 12-bit 4:2:0. Profile 3 is 10- or 12-bit 4:2:2
/// or 4:4:4. Omitted chroma does not constrain subsampling.
fn profile_allows(profile: u8, bit_depth: u8, chroma: Option<u8>) -> bool {
  let depth_ok = match profile {
    0 | 1 => bit_depth == 8,
    2 | 3 => bit_depth == 10 || bit_depth == 12,
    _ => false,
  };
  if !depth_ok {
    return false;
  }
  let Some(chroma) = chroma else {
    return true;
  };
  let is_420 = chroma <= 1;
  match profile {
    0 | 2 => is_420,
    1 | 3 => chroma == 2 || chroma == 3,
    _ => false,
  }
}

fn parse_vpcc(bytes: &[u8]) -> Option<Vpcc> {
  if bytes.len() < 8 {
    return None;
  }
  let profile = bytes[0];
  let bit_depth = bytes[2] >> 4;
  let chroma = (bytes[2] >> 1) & 0x7;
  let size = u16::from_be_bytes([bytes[6], bytes[7]]) as usize;
  if bytes.len() != 8 + size || profile > 3 || chroma > 3 {
    return None;
  }
  if bit_depth != 8 && bit_depth != 10 && bit_depth != 12 {
    return None;
  }
  if !profile_allows(profile, bit_depth, Some(chroma)) {
    return None;
  }
  Some(Vpcc {
    profile,
    bit_depth,
    chroma,
  })
}

fn two_digits(text: &str) -> Option<u8> {
  let bytes = text.as_bytes();
  if bytes.len() == 2 && bytes.iter().all(u8::is_ascii_digit) {
    text.parse().ok()
  } else {
    None
  }
}

/// `color_range` from a key or intra uncompressed header. RGB is full
/// range and does not carry the bit. Profile 0 intra-only is not passed
/// here: that header has no `color_config`.
fn color_range(bytes: &[u8]) -> Option<bool> {
  let mut reader = BitReader::new(bytes);
  if reader.f(2).ok()? != 2 {
    return None;
  }
  let profile_low = reader.f1().ok()?;
  let profile_high = reader.f1().ok()?;
  let profile = (profile_high << 1) | profile_low;
  if profile == 3 {
    reader.f1().ok()?;
  }
  if reader.f1().ok()? == 1 {
    return None;
  }
  let key = reader.f1().ok()? == 0;
  let show = reader.f1().ok()? == 1;
  let error_resilient = reader.f1().ok()? == 1;
  if key {
    if reader.f(24).ok()? != 0x498342 {
      return None;
    }
  } else {
    if show || reader.f1().ok()? != 1 {
      return None;
    }
    if !error_resilient {
      reader.f(2).ok()?;
    }
    if reader.f(24).ok()? != 0x498342 {
      return None;
    }
  }
  if profile >= 2 {
    reader.f1().ok()?;
  }
  let color_space = reader.f(3).ok()?;
  if color_space == CS_RGB {
    return Some(true);
  }
  Some(reader.f1().ok()? == 1)
}

fn picture(
  frame: DecodedFrame,
  color_space: u32,
  full_range: bool,
) -> Result<Vp9Picture, DecodeError> {
  if frame.bit_depth != 8 && frame.bit_depth != 10 && frame.bit_depth != 12 {
    return Err(DecodeError::Rejected);
  }
  if !matches!(
    (frame.subsampling_x, frame.subsampling_y),
    (1, 1) | (1, 0) | (0, 0)
  ) {
    return Err(DecodeError::Rejected);
  }
  let bit_depth = frame.bit_depth as u8;
  let sample_bytes = if bit_depth == 8 { 1 } else { 2 };
  let chroma_w = if frame.subsampling_x == 1 {
    frame.width.div_ceil(2)
  } else {
    frame.width
  };
  let chroma_h = if frame.subsampling_y == 1 {
    frame.height.div_ceil(2)
  } else {
    frame.height
  };
  if frame.planes.len() != 3 || frame.strides.len() != 3 {
    return Err(DecodeError::Rejected);
  }
  let y = tight_plane(
    &frame.planes[0],
    frame.strides[0],
    frame.width,
    frame.height,
    sample_bytes,
  )?;
  let u = tight_plane(
    &frame.planes[1],
    frame.strides[1],
    chroma_w,
    chroma_h,
    sample_bytes,
  )?;
  let v = tight_plane(
    &frame.planes[2],
    frame.strides[2],
    chroma_w,
    chroma_h,
    sample_bytes,
  )?;
  let (primaries, transfer, matrix, range) =
    color_meta(color_space, full_range);
  let raster = display_raster(&Displayed {
    width: frame.width,
    height: frame.height,
    bit_depth,
    sub_x: frame.subsampling_x == 1,
    sub_y: frame.subsampling_y == 1,
    y: &y,
    u: &u,
    v: &v,
    yuv: Yuv::from_vp9(color_space, range),
  })?;
  Ok(Vp9Picture {
    width: frame.width,
    height: frame.height,
    bit_depth,
    subsampling_x: frame.subsampling_x,
    subsampling_y: frame.subsampling_y,
    primaries,
    transfer,
    matrix,
    full_range: range,
    planes: vec![y, u, v],
    raster,
  })
}

fn color_meta(
  color_space: u32,
  full_range: bool,
) -> (
  Option<&'static str>,
  Option<&'static str>,
  Option<&'static str>,
  bool,
) {
  match color_space {
    1 => (
      Some("bt470bg"),
      Some("smpte170m"),
      Some("bt470bg"),
      full_range,
    ),
    2 => (Some("bt709"), Some("bt709"), Some("bt709"), full_range),
    3 => (
      Some("smpte170m"),
      Some("smpte170m"),
      Some("smpte170m"),
      full_range,
    ),
    // SMPTE 240 has no WebCodecs enum. The fields stay unspecified.
    4 => (None, None, None, full_range),
    // Stored as BT.2020. `drawImage` still converts it as BT.709.
    5 => (Some("bt2020"), None, Some("bt2020-ncl"), full_range),
    7 => (Some("bt709"), Some("iec61966-2-1"), Some("rgb"), true),
    _ => (None, None, None, full_range),
  }
}

fn tight_plane(
  samples: &[u8],
  stride: usize,
  width: u32,
  height: u32,
  sample_bytes: usize,
) -> Result<Vec<u8>, DecodeError> {
  let row = (width as usize)
    .checked_mul(sample_bytes)
    .ok_or(DecodeError::Rejected)?;
  let rows = height as usize;
  if stride < row {
    return Err(DecodeError::Rejected);
  }
  let need = stride.checked_mul(rows).ok_or(DecodeError::Rejected)?;
  if samples.len() < need {
    return Err(DecodeError::Rejected);
  }
  if stride == row {
    return Ok(samples[..row * rows].to_vec());
  }
  let mut tight = vec![0u8; row * rows];
  for y in 0..rows {
    let from = y * stride;
    let to = y * row;
    tight[to..to + row].copy_from_slice(&samples[from..from + row]);
  }
  Ok(tight)
}

#[derive(Clone, Copy)]
struct Displayed<'a> {
  width: u32,
  height: u32,
  bit_depth: u8,
  sub_x: bool,
  sub_y: bool,
  y: &'a [u8],
  u: &'a [u8],
  v: &'a [u8],
  yuv: Yuv,
}

fn display_raster(source: &Displayed<'_>) -> Result<Raster, DecodeError> {
  let Displayed {
    width,
    height,
    bit_depth,
    sub_x,
    sub_y,
    y: y_plane,
    u: u_plane,
    v: v_plane,
    yuv,
  } = *source;
  if !within_limits(width, height) {
    return Err(DecodeError::Rejected);
  }
  let chroma_w = if sub_x { width.div_ceil(2) } else { width };
  let pixels = (width as usize)
    .checked_mul(height as usize)
    .and_then(|count| count.checked_mul(4))
    .ok_or(DecodeError::Rejected)?;
  let mut rgba = vec![0u8; pixels];
  for y in 0..height {
    for x in 0..width {
      let luma = sample(y_plane, x, y, width, bit_depth);
      let cx = if sub_x { x / 2 } else { x };
      let cy = if sub_y { y / 2 } else { y };
      let u = sample(u_plane, cx, cy, chroma_w, bit_depth);
      let v = sample(v_plane, cx, cy, chroma_w, bit_depth);
      let (red, green, blue) =
        yuv_to_rgb(i32::from(luma), i32::from(u), i32::from(v), yuv);
      let index = ((y as usize) * (width as usize) + (x as usize)) * 4;
      rgba[index] = red;
      rgba[index + 1] = green;
      rgba[index + 2] = blue;
      rgba[index + 3] = 255;
    }
  }
  Raster::from_rgba8(width, height, ColorSpace::Srgb, &rgba)
    .map_err(|_| DecodeError::Rejected)
}

fn sample(plane: &[u8], x: u32, y: u32, row: u32, bit_depth: u8) -> u8 {
  let index = (y * row + x) as usize;
  if bit_depth == 8 {
    return plane[index];
  }
  let byte = index * 2;
  let value = u16::from_le_bytes([plane[byte], plane[byte + 1]]);
  (value >> (bit_depth - 8)) as u8
}

#[cfg(test)]
mod tests {
  use super::{
    Vp9Session, description_supported, hardware_record, hardware_vpc,
    string_supported,
  };

  #[test]
  fn accepts_profile_strings() {
    for codec in [
      "vp09.00.10.08",
      "vp09.02.10.10",
      "vp09.02.10.12",
      "vp09.01.10.08.03",
      "vp09.01.10.08.02",
      "vp09.03.10.10.03",
      "vp09.03.61.12.02",
      "vp09.00.10.08.00",
      "vp09.00.10.08.01",
      "vp09.00.10.08.00.09.16.09.00",
      "vp09.00.10.08.00.09.16.09.01",
    ] {
      assert!(string_supported(codec), "{codec}");
      assert!(description_supported(codec, None), "{codec}");
      assert!(description_supported(codec, Some(&[])), "{codec}");
    }
  }

  #[test]
  fn rejects_malformed_strings() {
    for codec in [
      "vp9",
      "vp09",
      "VP09.00.10.08",
      "Vp09.00.10.08",
      "vp09.00.10.08 ",
      " vp09.00.10.08",
      "vp09.00",
      "vp09.00.10",
      "vp09.00.10.09",
      "vp09.00.10.10",
      "vp09.00.10.12",
      "vp09.00.10.08.02",
      "vp09.00.10.08.03",
      "vp09.02.10.08",
      "vp09.02.10.10.02",
      "vp09.02.10.10.03",
      "vp09.99.99.08",
      "vp09.00.99.08",
      "vp09.00.10.8",
      "vp09.0.10.08",
      "vp08.00.10.08",
      "vp09.00.10.08.00.09.16.09",
      "vp09.00.10.08.00.09.16.09.02",
      "vp09.04.10.08",
      "vp09.00.10.08.04",
    ] {
      assert!(!string_supported(codec), "{codec}");
    }
  }

  #[test]
  fn vpc_c_matches_the_string() {
    let ok = [0, 10, 0x80, 1, 1, 1, 0, 0];
    assert!(description_supported("vp09.00.10.08", Some(&ok)));
    assert!(description_supported("vp09.00.10.08.01", Some(&ok)));
    let level = [0, 62, 0x80, 1, 1, 1, 0, 0];
    assert!(description_supported("vp09.00.10.08", Some(&level)));
    let ten = [2, 10, 0xA0, 1, 1, 1, 0, 0];
    assert!(description_supported("vp09.02.10.10", Some(&ten)));
    assert!(!description_supported("vp09.00.10.08", Some(&ten)));
    let yuv444 = [1, 10, 0x86, 1, 1, 1, 0, 0];
    assert!(description_supported("vp09.01.10.08.03", Some(&yuv444)));
    assert!(!description_supported("vp09.00.10.08", Some(&[1, 2, 3, 4])));
    let mut extra = ok.to_vec();
    extra.push(0);
    assert!(!description_supported("vp09.00.10.08", Some(&extra)));
    let mut short = ok;
    short[7] = 1;
    assert!(!description_supported("vp09.00.10.08", Some(&short)));
    let mut with_init = ok.to_vec();
    with_init[7] = 1;
    with_init.push(0xab);
    assert!(description_supported("vp09.00.10.08", Some(&with_init)));
    let bad_chroma = [0, 10, 0x90, 1, 1, 1, 0, 0];
    assert!(!description_supported("vp09.00.10.08", Some(&bad_chroma)));
    let profile = [1, 10, 0x80, 1, 1, 1, 0, 0];
    assert!(!description_supported("vp09.00.10.08", Some(&profile)));
  }

  #[test]
  fn hardware_vpc_is_the_420_subset() {
    let raw = hardware_vpc("vp09.00.10.08", &[]).expect("profile 0");
    assert_eq!(raw, vec![0, 10, 0x80, 1, 1, 1, 0, 0]);
    let colocated = hardware_vpc("vp09.00.10.08.01", &[]).expect("4:2:0");
    assert_eq!(colocated[2], 0x82);
    let given = [0, 10, 0x80, 1, 1, 1, 0, 0];
    assert_eq!(hardware_vpc("vp09.00.10.08", &given).unwrap(), given);
    let ten = hardware_vpc("vp09.02.10.10", &[]).expect("profile 2");
    assert_eq!(ten, vec![2, 10, 0xA0, 1, 1, 1, 0, 0]);
    let ten_chroma = hardware_vpc("vp09.02.10.10.01", &[]).expect("colocated");
    assert_eq!(ten_chroma[2], 0xA2);
    assert_eq!(hardware_record(&ten), Some((2, 10)));
    assert!(hardware_vpc("vp09.02.10.12", &[]).is_none());
    assert!(hardware_vpc("vp09.01.10.08.03", &[]).is_none());
    assert!(hardware_vpc("vp09.00.10.08.02", &[]).is_none());
    assert!(hardware_record(&[2, 10, 0xC0, 1, 1, 1, 0, 0]).is_none());
    assert!(hardware_record(&[1, 10, 0x86, 1, 1, 1, 0, 0]).is_none());
  }

  #[test]
  fn decodes_the_profile0_keyframe() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/webcodecs/vp9.frame");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    let mut session = Vp9Session::open();
    let mut frames = session.send(&bytes).expect("decode");
    frames.extend(session.flush().expect("flush"));
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!((frame.width, frame.height), (64, 64));
    assert_eq!(frame.bit_depth, 8);
    assert_eq!((frame.subsampling_x, frame.subsampling_y), (1, 1));
    assert_eq!(frame.primaries, None);
    assert_eq!(frame.transfer, None);
    assert_eq!(frame.matrix, None);
    assert!(!frame.full_range);
    assert!(frame.planes[0].iter().any(|sample| *sample != 0));
    assert_eq!(frame.raster.width, 64);
    assert_eq!(frame.raster.bytes.len(), 64 * 64 * 4);
  }

  #[test]
  fn decodes_the_wpt_clip() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/wpt/suite/webcodecs/vp9.mp4");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
      panic!("{}: {error}", path.display());
    });
    const CHUNKS: &[(usize, usize)] = &[
      (44, 3315),
      (3359, 203),
      (3562, 245),
      (3807, 172),
      (3979, 312),
      (4291, 170),
      (4461, 195),
      (4656, 181),
      (4837, 356),
      (5193, 159),
    ];
    let mut session = Vp9Session::open();
    let mut frames = Vec::new();
    for (offset, size) in CHUNKS {
      let sample = &bytes[*offset..*offset + *size];
      frames.extend(session.send(sample).expect("decode"));
    }
    frames.extend(session.flush().expect("flush"));
    assert_eq!(frames.len(), 10, "shown frames");
    for frame in &frames {
      assert_eq!((frame.width, frame.height), (320, 240));
      assert_eq!(frame.bit_depth, 8);
      assert_eq!((frame.subsampling_x, frame.subsampling_y), (1, 1));
    }
  }
}

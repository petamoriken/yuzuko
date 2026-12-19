//! WebGL 2 sized color formats and the texel conversion they share.
//!
//! [`sized_color`] is OpenGL ES 3.0 table 3.2 for color formats: the
//! transfer format and the types each internal format accepts, and how the
//! image is stored. [`convert`] reads tightly packed source texels of one
//! transfer format and type and writes the stored layout. A stored image has
//! four channels. A channel the transfer format lacks is 0, and a missing
//! alpha is 1.

use crate::texture::TexelKind;

pub(crate) const RED: u32 = 0x1903;
pub(crate) const RG: u32 = 0x8227;
pub(crate) const RGB: u32 = 0x1907;
pub(crate) const RGBA: u32 = 0x1908;
pub(crate) const RED_INTEGER: u32 = 0x8D94;
pub(crate) const RG_INTEGER: u32 = 0x8228;
pub(crate) const RGB_INTEGER: u32 = 0x8D98;
pub(crate) const RGBA_INTEGER: u32 = 0x8D99;

pub(crate) const BYTE: u32 = 0x1400;
pub(crate) const UNSIGNED_BYTE: u32 = 0x1401;
pub(crate) const SHORT: u32 = 0x1402;
pub(crate) const UNSIGNED_SHORT: u32 = 0x1403;
pub(crate) const INT: u32 = 0x1404;
pub(crate) const UNSIGNED_INT: u32 = 0x1405;
pub(crate) const FLOAT: u32 = 0x1406;
pub(crate) const HALF_FLOAT: u32 = 0x140B;
pub(crate) const HALF_FLOAT_OES: u32 = 0x8D61;
pub(crate) const UNSIGNED_SHORT_4_4_4_4: u32 = 0x8033;
pub(crate) const UNSIGNED_SHORT_5_5_5_1: u32 = 0x8034;
pub(crate) const UNSIGNED_SHORT_5_6_5: u32 = 0x8363;
pub(crate) const UNSIGNED_INT_2_10_10_10_REV: u32 = 0x8368;
pub(crate) const UNSIGNED_INT_10F_11F_11F_REV: u32 = 0x8C3B;
pub(crate) const UNSIGNED_INT_5_9_9_9_REV: u32 = 0x8C3E;

const R8: u32 = 0x8229;
const RG8: u32 = 0x822B;
const R16F: u32 = 0x822D;
const R32F: u32 = 0x822E;
const RG16F: u32 = 0x822F;
const RG32F: u32 = 0x8230;
const R8I: u32 = 0x8231;
const R8UI: u32 = 0x8232;
const R16I: u32 = 0x8233;
const R16UI: u32 = 0x8234;
const R32I: u32 = 0x8235;
const R32UI: u32 = 0x8236;
const RG8I: u32 = 0x8237;
const RG8UI: u32 = 0x8238;
const RG16I: u32 = 0x8239;
const RG16UI: u32 = 0x823A;
const RG32I: u32 = 0x823B;
const RG32UI: u32 = 0x823C;
const R8_SNORM: u32 = 0x8F94;
const RG8_SNORM: u32 = 0x8F95;
const RGB8_SNORM: u32 = 0x8F96;
const RGBA8_SNORM: u32 = 0x8F97;
const RGB8: u32 = 0x8051;
const RGBA4: u32 = 0x8056;
const RGB5_A1: u32 = 0x8057;
const RGBA8: u32 = 0x8058;
const RGB10_A2: u32 = 0x8059;
const RGB565: u32 = 0x8D62;
const SRGB8: u32 = 0x8C41;
const SRGB8_ALPHA8: u32 = 0x8C43;
const R11F_G11F_B10F: u32 = 0x8C3A;
const RGB9_E5: u32 = 0x8C3D;
const RGBA32F: u32 = 0x8814;
const RGB32F: u32 = 0x8815;
const RGBA16F: u32 = 0x881A;
const RGB16F: u32 = 0x881B;
const RGBA32UI: u32 = 0x8D70;
const RGB32UI: u32 = 0x8D71;
const RGBA16UI: u32 = 0x8D76;
const RGB16UI: u32 = 0x8D77;
const RGBA8UI: u32 = 0x8D7C;
const RGB8UI: u32 = 0x8D7D;
const RGBA32I: u32 = 0x8D82;
const RGB32I: u32 = 0x8D83;
const RGBA16I: u32 = 0x8D88;
const RGB16I: u32 = 0x8D89;
const RGBA8I: u32 = 0x8D8E;
const RGB8I: u32 = 0x8D8F;
const RGB10_A2UI: u32 = 0x906F;

/// One color row of OpenGL ES 3.0 table 3.2.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SizedColor {
  /// The only transfer format the internal format accepts.
  pub format: u32,
  /// The accepted types. The first is the one `texStorage` records.
  pub types: &'static [u32],
  pub kind: TexelKind,
}

const fn int(bits: u8, signed: bool) -> TexelKind {
  TexelKind::Int { bits, signed }
}

pub(crate) fn sized_color(internal: u32) -> Option<SizedColor> {
  use TexelKind::{
    Rgb9e5, Rgba8, Rgba8Snorm, Rgba8Srgb, Rgba16Float, Rgba32Float,
  };
  const UB: &[u32] = &[UNSIGNED_BYTE];
  const B: &[u32] = &[BYTE];
  const US: &[u32] = &[UNSIGNED_SHORT];
  const S: &[u32] = &[SHORT];
  const UI: &[u32] = &[UNSIGNED_INT];
  const I: &[u32] = &[INT];
  const HALF: &[u32] = &[HALF_FLOAT, FLOAT];
  const F: &[u32] = &[FLOAT];
  let (format, types, kind): (u32, &'static [u32], TexelKind) = match internal {
    R8 => (RED, UB, Rgba8),
    R8_SNORM => (RED, B, Rgba8Snorm),
    R16F => (RED, HALF, Rgba16Float),
    R32F => (RED, F, Rgba32Float),
    R8UI => (RED_INTEGER, UB, int(8, false)),
    R8I => (RED_INTEGER, B, int(8, true)),
    R16UI => (RED_INTEGER, US, int(16, false)),
    R16I => (RED_INTEGER, S, int(16, true)),
    R32UI => (RED_INTEGER, UI, int(32, false)),
    R32I => (RED_INTEGER, I, int(32, true)),
    RG8 => (RG, UB, Rgba8),
    RG8_SNORM => (RG, B, Rgba8Snorm),
    RG16F => (RG, HALF, Rgba16Float),
    RG32F => (RG, F, Rgba32Float),
    RG8UI => (RG_INTEGER, UB, int(8, false)),
    RG8I => (RG_INTEGER, B, int(8, true)),
    RG16UI => (RG_INTEGER, US, int(16, false)),
    RG16I => (RG_INTEGER, S, int(16, true)),
    RG32UI => (RG_INTEGER, UI, int(32, false)),
    RG32I => (RG_INTEGER, I, int(32, true)),
    RGB8 => (RGB, UB, Rgba8),
    SRGB8 => (RGB, UB, Rgba8Srgb),
    RGB565 => (RGB, &[UNSIGNED_BYTE, UNSIGNED_SHORT_5_6_5], Rgba8),
    RGB8_SNORM => (RGB, B, Rgba8Snorm),
    // Stored as binary16. Both packed floats fit its range.
    R11F_G11F_B10F => (
      RGB,
      &[UNSIGNED_INT_10F_11F_11F_REV, HALF_FLOAT, FLOAT],
      Rgba16Float,
    ),
    RGB9_E5 => (RGB, &[UNSIGNED_INT_5_9_9_9_REV, HALF_FLOAT, FLOAT], Rgb9e5),
    RGB16F => (RGB, HALF, Rgba16Float),
    RGB32F => (RGB, F, Rgba32Float),
    RGB8UI => (RGB_INTEGER, UB, int(8, false)),
    RGB8I => (RGB_INTEGER, B, int(8, true)),
    RGB16UI => (RGB_INTEGER, US, int(16, false)),
    RGB16I => (RGB_INTEGER, S, int(16, true)),
    RGB32UI => (RGB_INTEGER, UI, int(32, false)),
    RGB32I => (RGB_INTEGER, I, int(32, true)),
    RGBA8 => (RGBA, UB, Rgba8),
    SRGB8_ALPHA8 => (RGBA, UB, Rgba8Srgb),
    RGBA8_SNORM => (RGBA, B, Rgba8Snorm),
    RGB5_A1 => (
      RGBA,
      &[
        UNSIGNED_BYTE,
        UNSIGNED_SHORT_5_5_5_1,
        UNSIGNED_INT_2_10_10_10_REV,
      ],
      Rgba8,
    ),
    RGBA4 => (RGBA, &[UNSIGNED_BYTE, UNSIGNED_SHORT_4_4_4_4], Rgba8),
    // Ten bits per channel do not fit RGBA8. binary16 holds them exactly.
    RGB10_A2 => (RGBA, &[UNSIGNED_INT_2_10_10_10_REV], Rgba16Float),
    RGBA16F => (RGBA, HALF, Rgba16Float),
    RGBA32F => (RGBA, F, Rgba32Float),
    RGBA8UI => (RGBA_INTEGER, UB, int(8, false)),
    RGBA8I => (RGBA_INTEGER, B, int(8, true)),
    // Ten bits do not fit eight, so the image is 16-bit unsigned.
    RGB10_A2UI => {
      (RGBA_INTEGER, &[UNSIGNED_INT_2_10_10_10_REV], int(16, false))
    }
    RGBA16UI => (RGBA_INTEGER, US, int(16, false)),
    RGBA16I => (RGBA_INTEGER, S, int(16, true)),
    RGBA32UI => (RGBA_INTEGER, UI, int(32, false)),
    RGBA32I => (RGBA_INTEGER, I, int(32, true)),
    _ => return None,
  };
  Some(SizedColor {
    format,
    types,
    kind,
  })
}

/// The channels of a sized format's transfer format, or 4.
pub(crate) fn channel_count(format: u32) -> u8 {
  channels(format).map_or(4, |count| count as u8)
}

fn channels(format: u32) -> Option<usize> {
  Some(match format {
    RED | RED_INTEGER => 1,
    RG | RG_INTEGER => 2,
    RGB | RGB_INTEGER => 3,
    RGBA | RGBA_INTEGER => 4,
    _ => return None,
  })
}

fn packed(type_: u32) -> Option<usize> {
  Some(match type_ {
    UNSIGNED_SHORT_4_4_4_4 | UNSIGNED_SHORT_5_5_5_1 | UNSIGNED_SHORT_5_6_5 => 2,
    UNSIGNED_INT_2_10_10_10_REV
    | UNSIGNED_INT_10F_11F_11F_REV
    | UNSIGNED_INT_5_9_9_9_REV => 4,
    _ => return None,
  })
}

fn component_bytes(type_: u32) -> Option<usize> {
  Some(match type_ {
    BYTE | UNSIGNED_BYTE => 1,
    SHORT | UNSIGNED_SHORT | HALF_FLOAT | HALF_FLOAT_OES => 2,
    INT | UNSIGNED_INT | FLOAT => 4,
    _ => return None,
  })
}

/// Bytes of one source pixel, or `None` for a pair [`convert`] does not read.
pub(crate) fn source_pixel_bytes(format: u32, type_: u32) -> Option<u32> {
  let channels = channels(format)?;
  let bytes = match packed(type_) {
    Some(bytes) => bytes,
    None => channels * component_bytes(type_)?,
  };
  Some(bytes as u32)
}

/// Converts `count` tightly packed source pixels. An empty source is the
/// zero image. `premultiply` multiplies a normalized or float RGBA color by
/// its alpha.
pub(crate) fn convert(
  tight: &[u8],
  count: usize,
  format: u32,
  type_: u32,
  kind: TexelKind,
  premultiply: bool,
) -> Option<Vec<u8>> {
  let channels = channels(format)?;
  let stride = source_pixel_bytes(format, type_)? as usize;
  let stored = kind.bytes() as usize;
  let mut out = vec![0u8; count * stored];
  let opaque = channels < 4;
  for index in 0..count {
    let at = index * stride;
    let source = tight.get(at..at + stride);
    let target = &mut out[index * stored..(index + 1) * stored];
    if let TexelKind::Int { bits, signed } = kind {
      let mut texel = [0i64, 0, 0, i64::from(opaque)];
      if let Some(source) = source {
        read_integer(source, channels, type_, &mut texel);
      }
      write_integer(target, texel, bits, signed);
    } else {
      let mut texel = [0f32, 0.0, 0.0, if opaque { 1.0 } else { 0.0 }];
      if let Some(source) = source {
        read_float(source, channels, type_, &mut texel);
      }
      if premultiply && channels == 4 {
        for channel in 0..3 {
          texel[channel] *= texel[3];
        }
      }
      write_float(target, texel, kind);
    }
  }
  Some(out)
}

fn word(source: &[u8]) -> u32 {
  let mut bytes = [0u8; 4];
  bytes[..source.len().min(4)].copy_from_slice(&source[..source.len().min(4)]);
  u32::from_le_bytes(bytes)
}

fn read_integer(
  source: &[u8],
  channels: usize,
  type_: u32,
  texel: &mut [i64; 4],
) {
  if type_ == UNSIGNED_INT_2_10_10_10_REV {
    let value = word(source);
    *texel = [
      i64::from(value & 0x3ff),
      i64::from((value >> 10) & 0x3ff),
      i64::from((value >> 20) & 0x3ff),
      i64::from(value >> 30),
    ];
    return;
  }
  let Some(size) = component_bytes(type_) else {
    return;
  };
  for (channel, slot) in texel.iter_mut().enumerate().take(channels) {
    let bytes = &source[channel * size..(channel + 1) * size];
    *slot = match type_ {
      UNSIGNED_BYTE => i64::from(bytes[0]),
      BYTE => i64::from(bytes[0] as i8),
      UNSIGNED_SHORT => i64::from(u16::from_le_bytes([bytes[0], bytes[1]])),
      SHORT => i64::from(i16::from_le_bytes([bytes[0], bytes[1]])),
      UNSIGNED_INT => i64::from(word(bytes)),
      INT => i64::from(word(bytes) as i32),
      _ => 0,
    };
  }
}

fn write_integer(target: &mut [u8], texel: [i64; 4], bits: u8, signed: bool) {
  let size = usize::from(bits / 8);
  for (channel, value) in texel.into_iter().enumerate() {
    let (low, high) = match (bits, signed) {
      (8, false) => (0, i64::from(u8::MAX)),
      (8, true) => (i64::from(i8::MIN), i64::from(i8::MAX)),
      (16, false) => (0, i64::from(u16::MAX)),
      (16, true) => (i64::from(i16::MIN), i64::from(i16::MAX)),
      (_, false) => (0, i64::from(u32::MAX)),
      (_, true) => (i64::from(i32::MIN), i64::from(i32::MAX)),
    };
    let bytes = (value.clamp(low, high) as u64).to_le_bytes();
    target[channel * size..(channel + 1) * size]
      .copy_from_slice(&bytes[..size]);
  }
}

fn read_float(
  source: &[u8],
  channels: usize,
  type_: u32,
  texel: &mut [f32; 4],
) {
  match type_ {
    UNSIGNED_SHORT_5_6_5 => {
      let value = u32::from(u16::from_le_bytes([source[0], source[1]]));
      texel[0] = (value >> 11) as f32 / 31.0;
      texel[1] = ((value >> 5) & 0x3f) as f32 / 63.0;
      texel[2] = (value & 0x1f) as f32 / 31.0;
    }
    UNSIGNED_SHORT_4_4_4_4 => {
      let value = u32::from(u16::from_le_bytes([source[0], source[1]]));
      for (channel, slot) in texel.iter_mut().enumerate() {
        *slot = ((value >> (12 - 4 * channel)) & 0xf) as f32 / 15.0;
      }
    }
    UNSIGNED_SHORT_5_5_5_1 => {
      let value = u32::from(u16::from_le_bytes([source[0], source[1]]));
      texel[0] = (value >> 11) as f32 / 31.0;
      texel[1] = ((value >> 6) & 0x1f) as f32 / 31.0;
      texel[2] = ((value >> 1) & 0x1f) as f32 / 31.0;
      texel[3] = (value & 1) as f32;
    }
    UNSIGNED_INT_2_10_10_10_REV => {
      let value = word(source);
      texel[0] = (value & 0x3ff) as f32 / 1023.0;
      texel[1] = ((value >> 10) & 0x3ff) as f32 / 1023.0;
      texel[2] = ((value >> 20) & 0x3ff) as f32 / 1023.0;
      texel[3] = (value >> 30) as f32 / 3.0;
    }
    UNSIGNED_INT_10F_11F_11F_REV => {
      let value = word(source);
      texel[0] = small_float(value & 0x7ff, 6);
      texel[1] = small_float((value >> 11) & 0x7ff, 6);
      texel[2] = small_float(value >> 22, 5);
    }
    UNSIGNED_INT_5_9_9_9_REV => {
      let [red, green, blue] = rgb9e5_decode(word(source));
      texel[0] = red;
      texel[1] = green;
      texel[2] = blue;
    }
    _ => {
      let Some(size) = component_bytes(type_) else {
        return;
      };
      for (channel, slot) in texel.iter_mut().enumerate().take(channels) {
        let bytes = &source[channel * size..(channel + 1) * size];
        *slot = match type_ {
          UNSIGNED_BYTE => f32::from(bytes[0]) / 255.0,
          BYTE => (f32::from(bytes[0] as i8) / 127.0).max(-1.0),
          HALF_FLOAT | HALF_FLOAT_OES => {
            half::f16::from_le_bytes([bytes[0], bytes[1]]).to_f32()
          }
          FLOAT => f32::from_bits(word(bytes)),
          _ => 0.0,
        };
      }
    }
  }
}

/// An unsigned float with five exponent bits and `mantissa` mantissa bits.
fn small_float(bits: u32, mantissa: u32) -> f32 {
  let exponent = bits >> mantissa;
  let fraction = (bits & ((1 << mantissa) - 1)) as f32 / (1 << mantissa) as f32;
  match exponent {
    0 => fraction * 2f32.powi(-14),
    31 if fraction == 0.0 => f32::INFINITY,
    31 => f32::NAN,
    _ => (1.0 + fraction) * 2f32.powi(exponent as i32 - 15),
  }
}

fn rgb9e5_decode(value: u32) -> [f32; 3] {
  let scale = 2f32.powi((value >> 27) as i32 - 15 - 9);
  [
    (value & 0x1ff) as f32 * scale,
    ((value >> 9) & 0x1ff) as f32 * scale,
    ((value >> 18) & 0x1ff) as f32 * scale,
  ]
}

/// OpenGL ES 3.0 §3.8.3.2. A negative or NaN channel is 0.
pub(crate) fn rgb9e5_encode(color: [f32; 3]) -> u32 {
  const LIMIT: f32 = 65408.0;
  let [red, green, blue] = color.map(|value| {
    if value.is_nan() {
      0.0
    } else {
      value.clamp(0.0, LIMIT)
    }
  });
  let largest = red.max(green).max(blue);
  let floor = if largest > 0.0 {
    largest.log2().floor() as i32
  } else {
    -16
  };
  let mut exponent = floor.max(-16) + 1 + 15;
  let mut denominator = 2f32.powi(exponent - 15 - 9);
  if (largest / denominator + 0.5).floor() as u32 == 512 {
    exponent += 1;
    denominator *= 2.0;
  }
  let mantissa =
    |value: f32| ((value / denominator + 0.5).floor() as u32).min(511);
  mantissa(red)
    | (mantissa(green) << 9)
    | (mantissa(blue) << 18)
    | ((exponent.clamp(0, 31) as u32) << 27)
}

fn write_float(target: &mut [u8], texel: [f32; 4], kind: TexelKind) {
  match kind {
    TexelKind::Rgba8 | TexelKind::Rgba8Srgb => {
      for (slot, value) in target.iter_mut().zip(texel) {
        *slot = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
      }
    }
    TexelKind::Rgba8Snorm => {
      for (slot, value) in target.iter_mut().zip(texel) {
        *slot = (value.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
      }
    }
    TexelKind::Rgb9e5 => {
      let packed = rgb9e5_encode([texel[0], texel[1], texel[2]]);
      target.copy_from_slice(&packed.to_le_bytes());
    }
    TexelKind::Rgba16Float => {
      for (channel, value) in texel.iter().enumerate() {
        target[channel * 2..channel * 2 + 2]
          .copy_from_slice(&half::f16::from_f32(*value).to_le_bytes());
      }
    }
    TexelKind::Rgba32Float => {
      for (channel, value) in texel.iter().enumerate() {
        target[channel * 4..channel * 4 + 4]
          .copy_from_slice(&value.to_le_bytes());
      }
    }
    TexelKind::Int { .. }
    | TexelKind::Depth { .. }
    | TexelKind::Compressed(_) => {}
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn red_integer_keeps_the_value_and_an_opaque_alpha() {
    let out = convert(
      &[7, 0, 0, 0],
      1,
      RED_INTEGER,
      UNSIGNED_INT,
      int(32, false),
      false,
    )
    .unwrap();
    assert_eq!(&out[..4], &7u32.to_le_bytes());
    assert_eq!(&out[12..], &1u32.to_le_bytes());
  }

  #[test]
  fn signed_bytes_sign_extend() {
    let out =
      convert(&[0xff, 0x80], 1, RG_INTEGER, BYTE, int(8, true), false).unwrap();
    assert_eq!(out, vec![0xff, 0x80, 0, 1]);
  }

  #[test]
  fn rgb10_a2ui_unpacks_each_field() {
    let value: u32 = 1023 | (512 << 10) | (1 << 20) | (3 << 30);
    let out = convert(
      &value.to_le_bytes(),
      1,
      RGBA_INTEGER,
      UNSIGNED_INT_2_10_10_10_REV,
      int(16, false),
      false,
    )
    .unwrap();
    let channels: Vec<u16> = out
      .chunks(2)
      .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
      .collect();
    assert_eq!(channels, vec![1023, 512, 1, 3]);
  }

  #[test]
  fn float_into_half_float() {
    let mut source = Vec::new();
    source.extend_from_slice(&0.5f32.to_le_bytes());
    let out =
      convert(&source, 1, RED, FLOAT, TexelKind::Rgba16Float, false).unwrap();
    assert_eq!(u16::from_le_bytes([out[0], out[1]]), 0x3800);
    assert_eq!(u16::from_le_bytes([out[6], out[7]]), 0x3c00);
  }

  #[test]
  fn rgb565_expands_to_bytes() {
    let value: u16 = 0xf81f;
    let out = convert(
      &value.to_le_bytes(),
      1,
      RGB,
      UNSIGNED_SHORT_5_6_5,
      TexelKind::Rgba8,
      false,
    )
    .unwrap();
    assert_eq!(out, vec![255, 0, 255, 255]);
  }

  #[test]
  fn rgb9e5_round_trips_exact_values() {
    for color in [[1.0, 0.5, 0.25], [0.0, 0.0, 0.0], [65408.0, 128.0, 0.0]] {
      assert_eq!(rgb9e5_decode(rgb9e5_encode(color)), color);
    }
  }

  #[test]
  fn r11f_g11f_b10f_decodes_one() {
    let one11 = 15u32 << 6;
    let one10 = 15u32 << 5;
    let value = one11 | (one11 << 11) | (one10 << 22);
    let mut texel = [0f32; 4];
    read_float(
      &value.to_le_bytes(),
      3,
      UNSIGNED_INT_10F_11F_11F_REV,
      &mut texel,
    );
    assert_eq!(&texel[..3], &[1.0, 1.0, 1.0]);
  }
}

/// Bits of each component, the component type, and whether the encoding is
/// sRGB, of a sized internal format (ES 3.0 Tables 3.13 and 3.14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FormatBits {
  /// Red, green, blue, alpha, depth, and stencil.
  pub sizes: [i32; 6],
  /// `FLOAT`, `INT`, `UNSIGNED_INT`, `SIGNED_NORMALIZED`, or
  /// `UNSIGNED_NORMALIZED`. Zero without color or depth.
  pub component_type: u32,
  pub srgb: bool,
}

pub(crate) fn format_bits(internal: u32) -> Option<FormatBits> {
  const FLOAT: u32 = 0x1406;
  const INT: u32 = 0x1404;
  const UINT: u32 = 0x1405;
  const SNORM: u32 = 0x8F9C;
  const UNORM: u32 = 0x8C17;
  let color = |r, g, b, a, component_type| FormatBits {
    sizes: [r, g, b, a, 0, 0],
    component_type,
    srgb: false,
  };
  let depth = |d, s, component_type| FormatBits {
    sizes: [0, 0, 0, 0, d, s],
    component_type,
    srgb: false,
  };
  Some(match internal {
    // Unsized formats store eight bits per channel.
    0x1907 => color(8, 8, 8, 0, UNORM),
    0x1908 => color(8, 8, 8, 8, UNORM),
    0x1909 => color(0, 0, 0, 0, UNORM),
    0x190A => color(0, 0, 0, 8, UNORM),
    0x1906 => color(0, 0, 0, 8, UNORM),
    0x8C40 => FormatBits {
      srgb: true,
      ..color(8, 8, 8, 0, UNORM)
    },
    0x8C42 => FormatBits {
      srgb: true,
      ..color(8, 8, 8, 8, UNORM)
    },
    0x8229 => color(8, 0, 0, 0, UNORM),
    0x8F94 => color(8, 0, 0, 0, SNORM),
    0x822D => color(16, 0, 0, 0, FLOAT),
    0x822E => color(32, 0, 0, 0, FLOAT),
    0x8232 => color(8, 0, 0, 0, UINT),
    0x8231 => color(8, 0, 0, 0, INT),
    0x8234 => color(16, 0, 0, 0, UINT),
    0x8233 => color(16, 0, 0, 0, INT),
    0x8236 => color(32, 0, 0, 0, UINT),
    0x8235 => color(32, 0, 0, 0, INT),
    0x822B => color(8, 8, 0, 0, UNORM),
    0x8F95 => color(8, 8, 0, 0, SNORM),
    0x822F => color(16, 16, 0, 0, FLOAT),
    0x8230 => color(32, 32, 0, 0, FLOAT),
    0x8238 => color(8, 8, 0, 0, UINT),
    0x8237 => color(8, 8, 0, 0, INT),
    0x823A => color(16, 16, 0, 0, UINT),
    0x8239 => color(16, 16, 0, 0, INT),
    0x823C => color(32, 32, 0, 0, UINT),
    0x823B => color(32, 32, 0, 0, INT),
    0x8051 => color(8, 8, 8, 0, UNORM),
    0x8C41 => FormatBits {
      srgb: true,
      ..color(8, 8, 8, 0, UNORM)
    },
    0x8D62 => color(5, 6, 5, 0, UNORM),
    0x8F96 => color(8, 8, 8, 0, SNORM),
    0x8C3A => color(11, 11, 10, 0, FLOAT),
    0x8C3D => color(9, 9, 9, 0, FLOAT),
    0x881B => color(16, 16, 16, 0, FLOAT),
    0x8815 => color(32, 32, 32, 0, FLOAT),
    0x8D7D => color(8, 8, 8, 0, UINT),
    0x8D8F => color(8, 8, 8, 0, INT),
    0x8D77 => color(16, 16, 16, 0, UINT),
    0x8D89 => color(16, 16, 16, 0, INT),
    0x8D71 => color(32, 32, 32, 0, UINT),
    0x8D83 => color(32, 32, 32, 0, INT),
    0x8058 => color(8, 8, 8, 8, UNORM),
    0x8C43 => FormatBits {
      srgb: true,
      ..color(8, 8, 8, 8, UNORM)
    },
    0x8F97 => color(8, 8, 8, 8, SNORM),
    0x8057 => color(5, 5, 5, 1, UNORM),
    0x8056 => color(4, 4, 4, 4, UNORM),
    0x8059 => color(10, 10, 10, 2, UNORM),
    0x881A => color(16, 16, 16, 16, FLOAT),
    0x8814 => color(32, 32, 32, 32, FLOAT),
    0x8D7C => color(8, 8, 8, 8, UINT),
    0x8D8E => color(8, 8, 8, 8, INT),
    0x906F => color(10, 10, 10, 2, UINT),
    0x8D76 => color(16, 16, 16, 16, UINT),
    0x8D88 => color(16, 16, 16, 16, INT),
    0x8D70 => color(32, 32, 32, 32, UINT),
    0x8D82 => color(32, 32, 32, 32, INT),
    0x81A5 => depth(16, 0, UNORM),
    0x81A6 => depth(24, 0, UNORM),
    0x8CAC => depth(32, 0, FLOAT),
    0x88F0 => depth(24, 8, UNORM),
    0x8CAD => depth(32, 8, FLOAT),
    0x8D48 => depth(0, 8, 0),
    // `DEPTH_COMPONENT` and `DEPTH_STENCIL` as unsized texture formats.
    0x1902 => depth(16, 0, UNORM),
    0x84F9 => depth(24, 8, UNORM),
    _ => return None,
  })
}

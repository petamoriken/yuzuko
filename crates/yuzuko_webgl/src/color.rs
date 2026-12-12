//! sRGB and Display P3 conversion for unsigned-byte texels.
//!
//! The matrices match `yuzuko_image`'s `convert_encoded`. This crate does
//! not depend on `yuzuko_image`.

use yuzuko_core::op::OpError;

/// Published primary matrices. The extra digits are the `f64` forms.
#[allow(clippy::excessive_precision)]
const LIN_SRGB_TO_XYZ: [[f32; 3]; 3] = [
  [
    0.412_390_799_265_959_34_f32,
    0.357_584_339_383_878_f32,
    0.180_480_788_401_834_3_f32,
  ],
  [
    0.212_639_005_871_510_27_f32,
    0.715_168_678_767_756_f32,
    0.072_192_315_360_733_71_f32,
  ],
  [
    0.019_330_818_715_591_82_f32,
    0.119_194_779_794_625_98_f32,
    0.950_532_152_249_660_7_f32,
  ],
];

#[allow(clippy::excessive_precision)]
const XYZ_TO_LIN_SRGB: [[f32; 3]; 3] = [
  [
    3.240_969_941_904_522_6_f32,
    -1.537_383_177_570_094_f32,
    -0.498_610_760_293_003_4_f32,
  ],
  [
    -0.969_243_636_280_879_6_f32,
    1.875_967_501_507_720_2_f32,
    0.041_555_057_407_175_59_f32,
  ],
  [
    0.055_630_079_696_993_66_f32,
    -0.203_976_958_888_976_52_f32,
    1.056_971_514_242_878_6_f32,
  ],
];

#[allow(clippy::excessive_precision)]
const LIN_P3_TO_XYZ: [[f32; 3]; 3] = [
  [
    0.486_570_948_648_216_2_f32,
    0.265_667_693_169_093_06_f32,
    0.198_217_285_234_362_5_f32,
  ],
  [
    0.228_974_564_069_748_8_f32,
    0.691_738_521_836_506_4_f32,
    0.079_286_914_093_745_f32,
  ],
  [0.0, 0.045_113_381_858_902_64_f32, 1.043_944_368_900_976_f32],
];

#[allow(clippy::excessive_precision)]
const XYZ_TO_LIN_P3: [[f32; 3]; 3] = [
  [
    2.493_496_911_941_425_f32,
    -0.931_383_617_919_123_9_f32,
    -0.402_710_784_450_716_84_f32,
  ],
  [
    -0.829_488_969_561_574_7_f32,
    1.762_664_060_318_346_3_f32,
    0.023_624_685_841_943_577_f32,
  ],
  [
    0.035_845_830_243_784_47_f32,
    -0.076_172_389_268_041_82_f32,
    0.956_884_524_007_687_2_f32,
  ],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ColorSpace {
  #[default]
  Srgb,
  DisplayP3,
}

impl ColorSpace {
  pub(crate) fn as_str(self) -> &'static str {
    match self {
      Self::Srgb => "srgb",
      Self::DisplayP3 => "display-p3",
    }
  }

  pub(crate) fn parse(value: &str) -> Result<Self, OpError> {
    match value {
      "srgb" => Ok(Self::Srgb),
      "display-p3" => Ok(Self::DisplayP3),
      _ => Err(OpError::type_(
        "The color space is not \"srgb\" or \"display-p3\"",
      )),
    }
  }
}

/// Converts tight RGBA8 in place. Alpha is unchanged. Matching spaces and
/// an empty slice stay as they are.
pub(crate) fn convert_rgba8(
  pixels: &mut [u8],
  source: ColorSpace,
  destination: ColorSpace,
) {
  if source == destination || pixels.is_empty() {
    return;
  }
  for pixel in pixels.as_chunks_mut::<4>().0 {
    let encoded = [
      f32::from(pixel[0]) / 255.0,
      f32::from(pixel[1]) / 255.0,
      f32::from(pixel[2]) / 255.0,
    ];
    let converted = convert_encoded(source, destination, encoded);
    for (channel, value) in pixel[..3].iter_mut().zip(converted) {
      let rounded = (value * 255.0).round().clamp(0.0, 255.0);
      *channel = rounded as u8;
    }
  }
}

fn convert_encoded(
  source: ColorSpace,
  destination: ColorSpace,
  encoded: [f32; 3],
) -> [f32; 3] {
  if source == destination {
    return encoded;
  }
  let linear = encoded.map(srgb_to_linear);
  let xyz = match source {
    ColorSpace::Srgb => mat_vec(LIN_SRGB_TO_XYZ, linear),
    ColorSpace::DisplayP3 => mat_vec(LIN_P3_TO_XYZ, linear),
  };
  let linear = match destination {
    ColorSpace::Srgb => mat_vec(XYZ_TO_LIN_SRGB, xyz),
    ColorSpace::DisplayP3 => mat_vec(XYZ_TO_LIN_P3, xyz),
  };
  linear.map(linear_to_srgb)
}

fn srgb_to_linear(channel: f32) -> f32 {
  if channel <= 0.04045 {
    channel / 12.92
  } else {
    ((channel + 0.055) / 1.055).powf(2.4)
  }
}

fn linear_to_srgb(channel: f32) -> f32 {
  if channel <= 0.003_130_8 {
    12.92 * channel
  } else {
    1.055 * channel.powf(1.0 / 2.4) - 0.055
  }
}

fn mat_vec(matrix: [[f32; 3]; 3], value: [f32; 3]) -> [f32; 3] {
  [
    row_dot(matrix[0], value),
    row_dot(matrix[1], value),
    row_dot(matrix[2], value),
  ]
}

fn row_dot(row: [f32; 3], value: [f32; 3]) -> f32 {
  row[0] * value[0] + row[1] * value[1] + row[2] * value[2]
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn display_p3_mid_color_converts_and_keeps_alpha() {
    let mut to_srgb = [128, 64, 32, 200];
    convert_rgba8(&mut to_srgb, ColorSpace::DisplayP3, ColorSpace::Srgb);
    assert_eq!(to_srgb, [138, 59, 21, 200]);

    let mut to_p3 = [128, 64, 32, 200];
    convert_rgba8(&mut to_p3, ColorSpace::Srgb, ColorSpace::DisplayP3);
    assert_eq!(to_p3, [120, 67, 39, 200]);

    let mut same = [128, 64, 32, 200];
    convert_rgba8(&mut same, ColorSpace::Srgb, ColorSpace::Srgb);
    assert_eq!(same, [128, 64, 32, 200]);
  }
}

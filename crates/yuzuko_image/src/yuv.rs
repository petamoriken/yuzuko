//! 8-bit YUV to RGB, shared by AVIF, AV1, VP9, and the platform decoders.

/// The matrix that turns YUV samples into RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
  Bt601,
  Bt709,
  /// G in Y, B in U, and R in V.
  Identity,
}

/// A YUV to RGB conversion: the matrix and studio or full swing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Yuv {
  pub matrix: Matrix,
  pub limited: bool,
}

impl Yuv {
  /// Studio-swing BT.601, the conversion of an H.264 hardware picture.
  pub const BT601_LIMITED: Self = Self {
    matrix: Matrix::Bt601,
    limited: true,
  };

  /// Studio-swing BT.709, used before a stream signals its color.
  pub const BT709_LIMITED: Self = Self {
    matrix: Matrix::Bt709,
    limited: true,
  };

  /// ISO/IEC 23091-2 `matrix_coefficients`, as an AV1 sequence header
  /// stores them. 5 and 6 are BT.601, 0 is identity, and any other value,
  /// including unspecified, is BT.709.
  pub fn from_cicp(matrix: u8, full_range: bool) -> Self {
    let matrix = match matrix {
      0 => Matrix::Identity,
      5 | 6 => Matrix::Bt601,
      _ => Matrix::Bt709,
    };
    Self {
      matrix,
      limited: !full_range,
    }
  }

  /// A VP9 `color_space`. BT.601 and SMPTE 170 are BT.601, RGB is
  /// full-range identity, and any other value is BT.709.
  pub fn from_vp9(color_space: u32, full_range: bool) -> Self {
    match color_space {
      1 | 3 => Self {
        matrix: Matrix::Bt601,
        limited: !full_range,
      },
      7 => Self {
        matrix: Matrix::Identity,
        limited: false,
      },
      _ => Self {
        matrix: Matrix::Bt709,
        limited: !full_range,
      },
    }
  }

  /// A `VideoColorSpace` on a YUV frame. `bt470bg` and `smpte170m` are
  /// BT.601, `rgb` is identity, and any other value, including null, is
  /// BT.709. A missing `fullRange` is studio swing.
  pub fn from_frame(matrix: Option<&str>, full_range: bool) -> Self {
    let matrix = match matrix {
      Some("bt470bg" | "smpte170m") => Matrix::Bt601,
      Some("rgb") => Matrix::Identity,
      _ => Matrix::Bt709,
    };
    Self {
      matrix,
      limited: !full_range,
    }
  }
}

/// 8-bit YUV to 8-bit RGB. These are the unorm8 matrices an AV1 or VP9
/// picture uses at draw time.
#[inline]
pub fn yuv_to_rgb(y: i32, u: i32, v: i32, yuv: Yuv) -> (u8, u8, u8) {
  let d = u - 128;
  let e = v - 128;
  let (red, green, blue) = match (yuv.matrix, yuv.limited) {
    (Matrix::Bt709, true) => {
      let c = y - 16;
      (
        (298 * c + 459 * e + 128) >> 8,
        (298 * c - 55 * d - 136 * e + 128) >> 8,
        (298 * c + 541 * d + 128) >> 8,
      )
    }
    (Matrix::Bt709, false) => (
      y + ((403 * e) >> 8),
      y - ((48 * d + 120 * e) >> 8),
      y + ((475 * d) >> 8),
    ),
    (Matrix::Bt601, true) => {
      let c = y - 16;
      (
        (298 * c + 409 * e + 128) >> 8,
        (298 * c - 100 * d - 208 * e + 128) >> 8,
        (298 * c + 516 * d + 128) >> 8,
      )
    }
    (Matrix::Bt601, false) => (
      y + ((359 * e) >> 8),
      y - ((88 * d + 183 * e) >> 8),
      y + ((454 * d) >> 8),
    ),
    (Matrix::Identity, true) => (
      i32::from(expand_chroma(v)),
      i32::from(expand_luma(y)),
      i32::from(expand_chroma(u)),
    ),
    (Matrix::Identity, false) => (v, y, u),
  };
  (clamp_u8(red), clamp_u8(green), clamp_u8(blue))
}

pub(crate) fn expand_luma(sample: i32) -> u8 {
  let scaled = (sample - 16).clamp(0, 219) * 255 + 109;
  (scaled / 219) as u8
}

fn expand_chroma(sample: i32) -> u8 {
  let scaled = (sample - 16).clamp(0, 224) * 255 + 112;
  (scaled / 224) as u8
}

fn clamp_u8(value: i32) -> u8 {
  value.clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
  use super::{Matrix, Yuv, yuv_to_rgb};

  #[test]
  fn each_matrix_returns_the_red_it_encoded() {
    // Studio-swing red: BT.709 is Y 63, U 102, V 240. BT.601 is Y 81,
    // U 90, V 240.
    // The integer matrices round to within one step of the source.
    let near_red =
      |(red, green, blue): (u8, u8, u8)| red == 255 && green <= 1 && blue <= 1;
    assert!(near_red(yuv_to_rgb(63, 102, 240, Yuv::BT709_LIMITED)));
    assert!(near_red(yuv_to_rgb(81, 90, 240, Yuv::BT601_LIMITED)));
    // The other matrix leaves green in the picture.
    assert!(yuv_to_rgb(81, 90, 240, Yuv::BT709_LIMITED).1 > 20);
  }

  #[test]
  fn the_signaled_matrix_selects_the_conversion() {
    assert_eq!(Yuv::from_cicp(1, false), Yuv::BT709_LIMITED);
    assert_eq!(Yuv::from_cicp(2, false), Yuv::BT709_LIMITED);
    assert_eq!(Yuv::from_cicp(6, false), Yuv::BT601_LIMITED);
    assert_eq!(Yuv::from_cicp(5, true).matrix, Matrix::Bt601);
    assert_eq!(Yuv::from_vp9(0, false), Yuv::BT709_LIMITED);
    assert_eq!(Yuv::from_vp9(1, false), Yuv::BT601_LIMITED);
    assert_eq!(Yuv::from_vp9(7, false).matrix, Matrix::Identity);
    assert_eq!(Yuv::from_frame(None, false), Yuv::BT709_LIMITED);
    assert_eq!(
      Yuv::from_frame(Some("smpte170m"), false),
      Yuv::BT601_LIMITED
    );
    assert_eq!(Yuv::from_frame(Some("rgb"), true).matrix, Matrix::Identity);
  }
}

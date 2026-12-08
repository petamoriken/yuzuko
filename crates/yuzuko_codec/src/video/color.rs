//! YUV and BGRA conversion into tightly packed RGBA.

#[cfg(target_os = "linux")]
pub struct I420<'a> {
  pub y: &'a [u8],
  pub u: &'a [u8],
  pub v: &'a [u8],
  pub y_stride: usize,
  pub u_stride: usize,
  pub v_stride: usize,
}

/// BT.601 conversion. `limited` selects studio swing.
#[cfg(target_os = "linux")]
pub fn i420_to_rgba(
  planes: I420<'_>,
  width: usize,
  height: usize,
  limited: bool,
) -> Option<Vec<u8>> {
  let I420 {
    y,
    u,
    v,
    y_stride,
    u_stride,
    v_stride,
  } = planes;
  if width == 0 || height == 0 || y_stride < width {
    return None;
  }
  let chroma_w = width.div_ceil(2);
  let chroma_h = height.div_ceil(2);
  if u_stride < chroma_w || v_stride < chroma_w {
    return None;
  }
  if y.len() < height * y_stride
    || u.len() < chroma_h * u_stride
    || v.len() < chroma_h * v_stride
  {
    return None;
  }
  let mut rgba = vec![0u8; width * height * 4];
  for row in 0..height {
    let y_row = &y[row * y_stride..];
    let u_row = &u[(row / 2) * u_stride..];
    let v_row = &v[(row / 2) * v_stride..];
    for col in 0..width {
      let (red, green, blue) = yuv_to_rgb(
        i32::from(y_row[col]),
        i32::from(u_row[col / 2]),
        i32::from(v_row[col / 2]),
        limited,
      );
      let offset = (row * width + col) * 4;
      rgba[offset] = red;
      rgba[offset + 1] = green;
      rgba[offset + 2] = blue;
      rgba[offset + 3] = 255;
    }
  }
  Some(rgba)
}

/// BT.601 YUV to 8-bit RGB. `limited` selects studio swing.
pub(crate) fn yuv_to_rgb(
  y: i32,
  u: i32,
  v: i32,
  limited: bool,
) -> (u8, u8, u8) {
  let d = u - 128;
  let e = v - 128;
  let (red, green, blue) = if limited {
    let c = y - 16;
    (
      (298 * c + 409 * e + 128) >> 8,
      (298 * c - 100 * d - 208 * e + 128) >> 8,
      (298 * c + 516 * d + 128) >> 8,
    )
  } else {
    (
      y + ((359 * e) >> 8),
      y - ((88 * d + 183 * e) >> 8),
      y + ((454 * d) >> 8),
    )
  };
  (clamp_u8(red), clamp_u8(green), clamp_u8(blue))
}

fn clamp_u8(value: i32) -> u8 {
  value.clamp(0, 255) as u8
}

/// NV12 is a Y plane plus an interleaved UV plane. `limited` selects studio swing.
///
/// Each UV row holds one pair per two luma columns, so an odd width still
/// reads a whole pair for its last column.
#[cfg_attr(
  not(any(target_os = "linux", target_os = "windows")),
  allow(dead_code)
)]
pub fn nv12_to_rgba(
  y: &[u8],
  uv: &[u8],
  y_stride: usize,
  uv_stride: usize,
  width: usize,
  height: usize,
  limited: bool,
) -> Option<Vec<u8>> {
  let uv_width = width.div_ceil(2) * 2;
  if width == 0 || height == 0 || y_stride < width || uv_stride < uv_width {
    return None;
  }
  let chroma_h = height.div_ceil(2);
  if y.len() < height * y_stride || uv.len() < chroma_h * uv_stride {
    return None;
  }
  let mut rgba = vec![0u8; width * height * 4];
  for row in 0..height {
    let y_row = &y[row * y_stride..];
    let uv_row = &uv[(row / 2) * uv_stride..];
    for (col, sample) in y_row.iter().enumerate().take(width) {
      let uv_index = (col / 2) * 2;
      let (red, green, blue) = yuv_to_rgb(
        i32::from(*sample),
        i32::from(uv_row[uv_index]),
        i32::from(uv_row[uv_index + 1]),
        limited,
      );
      let offset = (row * width + col) * 4;
      rgba[offset] = red;
      rgba[offset + 1] = green;
      rgba[offset + 2] = blue;
      rgba[offset + 3] = 255;
    }
  }
  Some(rgba)
}

/// P010 is NV12 stored as little-endian `u16` samples. The 10-bit value
/// sits in the high bits, so shifting right by 8 yields the 8-bit sample
/// `yuv_to_rgb` already understands. `limited` selects studio swing.
#[cfg_attr(
  not(any(target_os = "linux", target_os = "windows")),
  allow(dead_code)
)]
pub fn p010_to_rgba(
  y: &[u8],
  uv: &[u8],
  y_stride: usize,
  uv_stride: usize,
  width: usize,
  height: usize,
  limited: bool,
) -> Option<Vec<u8>> {
  let uv_width = width.div_ceil(2) * 2;
  if width == 0
    || height == 0
    || y_stride < width * 2
    || uv_stride < uv_width * 2
  {
    return None;
  }
  let chroma_h = height.div_ceil(2);
  if y.len() < height * y_stride || uv.len() < chroma_h * uv_stride {
    return None;
  }
  let mut rgba = vec![0u8; width * height * 4];
  for row in 0..height {
    let y_row = &y[row * y_stride..];
    let uv_row = &uv[(row / 2) * uv_stride..];
    for col in 0..width {
      let y_at = col * 2;
      let uv_at = (col / 2) * 4;
      let luma = u16::from_le_bytes([y_row[y_at], y_row[y_at + 1]]);
      let chroma_u = u16::from_le_bytes([uv_row[uv_at], uv_row[uv_at + 1]]);
      let chroma_v = u16::from_le_bytes([uv_row[uv_at + 2], uv_row[uv_at + 3]]);
      let (red, green, blue) = yuv_to_rgb(
        i32::from(luma >> 8),
        i32::from(chroma_u >> 8),
        i32::from(chroma_v >> 8),
        limited,
      );
      let offset = (row * width + col) * 4;
      rgba[offset] = red;
      rgba[offset + 1] = green;
      rgba[offset + 2] = blue;
      rgba[offset + 3] = 255;
    }
  }
  Some(rgba)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn packed_to_rgba(
  src: &[u8],
  width: usize,
  height: usize,
  stride: usize,
  bgra: bool,
) -> Option<Vec<u8>> {
  if width == 0 || height == 0 || stride < width * 4 {
    return None;
  }
  if src.len() < height * stride {
    return None;
  }
  let mut rgba = vec![0u8; width * height * 4];
  for row in 0..height {
    let input = &src[row * stride..];
    let output = &mut rgba[row * width * 4..(row + 1) * width * 4];
    for col in 0..width {
      let pixel = &input[col * 4..col * 4 + 4];
      let dest = &mut output[col * 4..col * 4 + 4];
      if bgra {
        dest[0] = pixel[2];
        dest[1] = pixel[1];
        dest[2] = pixel[0];
      } else {
        dest[0] = pixel[0];
        dest[1] = pixel[1];
        dest[2] = pixel[2];
      }
      dest[3] = pixel[3];
    }
  }
  Some(rgba)
}

#[cfg(test)]
mod nv12_tests {
  use super::nv12_to_rgba;
  use super::p010_to_rgba;

  #[test]
  fn an_odd_width_needs_a_whole_last_chroma_pair() {
    // Three columns use two UV pairs, four bytes per chroma row.
    let y = [128u8; 3 * 2];
    assert!(nv12_to_rgba(&y, &[128u8; 3], 3, 3, 3, 2, false).is_none());
    let rgba = nv12_to_rgba(&y, &[128u8; 4], 3, 4, 3, 2, false).unwrap();
    assert_eq!(rgba.len(), 3 * 2 * 4);
    assert!(
      nv12_to_rgba(&[128u8; 4], &[128u8; 4], 4, 4, 4, 1, false).is_some()
    );
  }

  #[test]
  fn p010_matches_limited_nv12_black() {
    let y_sample = (64u16 << 6).to_le_bytes();
    let mut y = Vec::new();
    for _ in 0..4 {
      y.extend_from_slice(&y_sample);
    }
    let chroma = (512u16 << 6).to_le_bytes();
    let mut uv = Vec::new();
    uv.extend_from_slice(&chroma);
    uv.extend_from_slice(&chroma);
    let p010 = p010_to_rgba(&y, &uv, 4, 4, 2, 2, true).expect("p010");
    let nv12 = nv12_to_rgba(&[16, 16, 16, 16], &[128, 128], 2, 2, 2, 2, true)
      .expect("nv12");
    assert_eq!(p010, nv12);
  }
}

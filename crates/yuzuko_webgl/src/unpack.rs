//! Pixel unpack and row padding for texture uploads.
//!
//! `unpack_image` applies `UNPACK_*` to tightly packed texels. `pad_rows`
//! then rounds each row up to [`ROW_BYTES_ALIGNMENT`] for `write_texture`.

/// wgpu `COPY_BYTES_PER_ROW_ALIGNMENT`.
pub const ROW_BYTES_ALIGNMENT: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnpackRequest {
  pub width: u32,
  pub height: u32,
  pub depth: u32,
  pub bytes_per_pixel: u32,
  /// `UNPACK_ALIGNMENT`. Values other than 1, 2, 4, or 8 are rejected.
  pub alignment: u32,
  pub flip_y: bool,
  /// `UNPACK_ROW_LENGTH` in pixels. Zero means `width`.
  pub row_length: u32,
  /// `UNPACK_IMAGE_HEIGHT` in rows. Zero means `height`.
  pub image_height: u32,
  pub skip_pixels: u32,
  pub skip_rows: u32,
  pub skip_images: u32,
  /// Multiply RGB by alpha. Used for RGBA uploads.
  pub premultiply: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnpackError {
  Alignment,
  Size,
  ShortBuffer,
}

/// Tightly packed texels, source row 0 first when `flip_y` is false.
pub fn unpack_image(
  src: &[u8],
  request: UnpackRequest,
) -> Result<Vec<u8>, UnpackError> {
  let UnpackRequest {
    width,
    height,
    depth,
    bytes_per_pixel,
    alignment,
    flip_y,
    row_length,
    image_height,
    skip_pixels,
    skip_rows,
    skip_images,
    premultiply,
  } = request;
  if !matches!(alignment, 1 | 2 | 4 | 8) || bytes_per_pixel == 0 {
    return Err(UnpackError::Alignment);
  }
  if width == 0 || height == 0 || depth == 0 {
    return Err(UnpackError::Size);
  }
  let row_pixels = if row_length == 0 { width } else { row_length };
  let image_rows = if image_height == 0 {
    height
  } else {
    image_height
  };
  let row_stride =
    align_up(row_pixels.saturating_mul(bytes_per_pixel), alignment);
  let image_stride = row_stride.saturating_mul(image_rows);
  let origin = skip_images.saturating_mul(image_stride)
    + skip_rows.saturating_mul(row_stride)
    + skip_pixels.saturating_mul(bytes_per_pixel);
  let need = origin.saturating_add(
    depth.saturating_sub(1).saturating_mul(image_stride)
      + height.saturating_sub(1).saturating_mul(row_stride)
      + width.saturating_mul(bytes_per_pixel),
  );
  if src.len() < need as usize {
    return Err(UnpackError::ShortBuffer);
  }
  let tight_row = width as usize * bytes_per_pixel as usize;
  let mut out = vec![0u8; tight_row * height as usize * depth as usize];
  for slice in 0..depth {
    for row in 0..height {
      let src_row = if flip_y { height - 1 - row } else { row };
      let src_at = origin + slice * image_stride + src_row * row_stride;
      let dst_row = slice * height + row;
      let dst_at = dst_row as usize * tight_row;
      let from = src_at as usize;
      out[dst_at..dst_at + tight_row]
        .copy_from_slice(&src[from..from + tight_row]);
      if premultiply && bytes_per_pixel == 4 {
        premultiply_row(&mut out[dst_at..dst_at + tight_row]);
      }
    }
  }
  Ok(out)
}

/// Pads each row to [`ROW_BYTES_ALIGNMENT`]. The returned stride is the
/// padded row length.
pub fn pad_rows(
  tight: &[u8],
  width: u32,
  height: u32,
  depth: u32,
  bytes_per_pixel: u32,
) -> Option<(Vec<u8>, u32)> {
  if width == 0 || height == 0 || depth == 0 || bytes_per_pixel == 0 {
    return None;
  }
  let tight_row = width as usize * bytes_per_pixel as usize;
  let stride = align_up(tight_row as u32, ROW_BYTES_ALIGNMENT);
  let rows = height as usize * depth as usize;
  if tight.len() < tight_row * rows {
    return None;
  }
  let mut padded = vec![0u8; stride as usize * rows];
  for row in 0..rows {
    let from = row * tight_row;
    let to = row * stride as usize;
    padded[to..to + tight_row].copy_from_slice(&tight[from..from + tight_row]);
  }
  Some((padded, stride))
}

fn align_up(value: u32, alignment: u32) -> u32 {
  value.div_ceil(alignment) * alignment
}

fn premultiply_row(row: &mut [u8]) {
  for pixel in row.as_chunks_mut::<4>().0 {
    let alpha = u32::from(pixel[3]);
    for channel in &mut pixel[..3] {
      *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn request(
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    alignment: u32,
    flip_y: bool,
  ) -> UnpackRequest {
    UnpackRequest {
      width,
      height,
      depth: 1,
      bytes_per_pixel,
      alignment,
      flip_y,
      row_length: 0,
      image_height: 0,
      skip_pixels: 0,
      skip_rows: 0,
      skip_images: 0,
      premultiply: false,
    }
  }

  #[test]
  fn alignment_drops_padding_bytes() {
    let src = [1u8, 0, 0, 0, 2, 0, 0, 0];
    let out = unpack_image(&src, request(1, 2, 1, 4, false)).unwrap();
    assert_eq!(out, vec![1, 2]);
  }

  #[test]
  fn flip_y_reverses_source_rows() {
    let src = [1u8, 2];
    let out = unpack_image(&src, request(1, 2, 1, 1, true)).unwrap();
    assert_eq!(out, vec![2, 1]);
  }

  #[test]
  fn flip_y_false_keeps_source_order() {
    let src = [9u8, 8, 7, 6];
    let out = unpack_image(&src, request(2, 2, 1, 1, false)).unwrap();
    assert_eq!(out, src);
  }

  #[test]
  fn short_buffer_is_rejected() {
    let err = unpack_image(&[1, 2, 3], request(2, 2, 1, 1, false)).unwrap_err();
    assert_eq!(err, UnpackError::ShortBuffer);
  }

  #[test]
  fn bad_alignment_is_rejected() {
    let err = unpack_image(&[1], request(1, 1, 1, 3, false)).unwrap_err();
    assert_eq!(err, UnpackError::Alignment);
  }

  #[test]
  fn premultiply_scales_rgb() {
    let mut request = request(1, 1, 4, 4, false);
    request.premultiply = true;
    let out = unpack_image(&[200, 100, 50, 128], request).unwrap();
    assert_eq!(out[3], 128);
    assert!(out[0] < 200);
    assert!(out[1] < 100);
  }

  #[test]
  fn pad_rows_rounds_to_256() {
    let tight = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let (padded, stride) = pad_rows(&tight, 2, 1, 1, 4).unwrap();
    assert_eq!(stride, 256);
    assert_eq!(padded.len(), 256);
    assert_eq!(&padded[..8], &tight);
    assert!(padded[8..].iter().all(|byte| *byte == 0));
  }

  #[test]
  fn row_length_skips_packed_pixels() {
    let mut request = request(1, 1, 1, 1, false);
    request.row_length = 3;
    request.skip_pixels = 1;
    let out = unpack_image(&[9, 4, 8], request).unwrap();
    assert_eq!(out, vec![4]);
  }
}

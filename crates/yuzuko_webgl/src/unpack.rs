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
  let row_pixels = u64::from(if row_length == 0 { width } else { row_length });
  let image_rows = u64::from(if image_height == 0 {
    height
  } else {
    image_height
  });
  let bpp = u64::from(bytes_per_pixel);
  // A wrapping sum used to make `need` smaller than the source, and the
  // copy below then panicked on a slice past that source.
  let row_stride = align_up_u64(mul(row_pixels, bpp)?, u64::from(alignment))?;
  let image_stride = mul(row_stride, image_rows)?;
  let origin = add(
    add(
      mul(u64::from(skip_images), image_stride)?,
      mul(u64::from(skip_rows), row_stride)?,
    )?,
    mul(u64::from(skip_pixels), bpp)?,
  )?;
  let tail = add(
    add(
      mul(u64::from(depth - 1), image_stride)?,
      mul(u64::from(height - 1), row_stride)?,
    )?,
    mul(u64::from(width), bpp)?,
  )?;
  let need = add(origin, tail)?;
  if need > src.len() as u64 {
    return Err(UnpackError::ShortBuffer);
  }
  let tight_row_u = mul(u64::from(width), bpp)?;
  let out_len = mul(mul(tight_row_u, u64::from(height))?, u64::from(depth))?;
  let (out_len, tight_row) = fit_vec(out_len, tight_row_u)?;
  let tight_row_u = u64::try_from(tight_row).map_err(|_| UnpackError::Size)?;
  let mut out = vec![0u8; out_len];
  for slice in 0..depth {
    for row in 0..height {
      let src_row = if flip_y { height - 1 - row } else { row };
      let src_at = add(
        add(origin, mul(u64::from(slice), image_stride)?)?,
        mul(u64::from(src_row), row_stride)?,
      )?;
      let dst_at = mul(
        add(mul(u64::from(slice), u64::from(height))?, u64::from(row))?,
        tight_row_u,
      )?;
      let from = fit_index(src_at)?;
      let dst = fit_index(dst_at)?;
      let src_end = from.checked_add(tight_row).ok_or(UnpackError::Size)?;
      let dst_end = dst.checked_add(tight_row).ok_or(UnpackError::Size)?;
      if src_end > src.len() {
        return Err(UnpackError::ShortBuffer);
      }
      if dst_end > out.len() {
        return Err(UnpackError::Size);
      }
      out[dst..dst_end].copy_from_slice(&src[from..src_end]);
      if premultiply && bytes_per_pixel == 4 {
        premultiply_row(&mut out[dst..dst_end]);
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
  let tight_row = u64::from(width).checked_mul(u64::from(bytes_per_pixel))?;
  let stride = align_up_u64(tight_row, u64::from(ROW_BYTES_ALIGNMENT)).ok()?;
  let stride_u32 = u32::try_from(stride).ok()?;
  let rows = u64::from(height).checked_mul(u64::from(depth))?;
  let tight_bytes = tight_row.checked_mul(rows)?;
  if (tight.len() as u64) < tight_bytes {
    return None;
  }
  let padded_len = usize::try_from(stride.checked_mul(rows)?).ok()?;
  if isize::try_from(padded_len).is_err() {
    return None;
  }
  let tight_row = usize::try_from(tight_row).ok()?;
  let stride_usize = stride_u32 as usize;
  let rows = usize::try_from(rows).ok()?;
  let mut padded = vec![0u8; padded_len];
  for row in 0..rows {
    let from = row.checked_mul(tight_row)?;
    let to = row.checked_mul(stride_usize)?;
    let src_end = from.checked_add(tight_row)?;
    let dst_end = to.checked_add(tight_row)?;
    if src_end > tight.len() || dst_end > padded.len() {
      return None;
    }
    padded[to..dst_end].copy_from_slice(&tight[from..src_end]);
  }
  Some((padded, stride_u32))
}

fn mul(left: u64, right: u64) -> Result<u64, UnpackError> {
  left.checked_mul(right).ok_or(UnpackError::Size)
}

fn add(left: u64, right: u64) -> Result<u64, UnpackError> {
  left.checked_add(right).ok_or(UnpackError::Size)
}

fn align_up_u64(value: u64, alignment: u64) -> Result<u64, UnpackError> {
  if alignment == 0 {
    return Err(UnpackError::Alignment);
  }
  let remainder = value % alignment;
  if remainder == 0 {
    Ok(value)
  } else {
    value
      .checked_add(alignment - remainder)
      .ok_or(UnpackError::Size)
  }
}

fn fit_vec(
  out_len: u64,
  tight_row: u64,
) -> Result<(usize, usize), UnpackError> {
  let out_len = usize::try_from(out_len).map_err(|_| UnpackError::Size)?;
  let tight_row = usize::try_from(tight_row).map_err(|_| UnpackError::Size)?;
  if isize::try_from(out_len).is_err() {
    return Err(UnpackError::Size);
  }
  Ok((out_len, tight_row))
}

fn fit_index(value: u64) -> Result<usize, UnpackError> {
  usize::try_from(value).map_err(|_| UnpackError::Size)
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
  fn huge_row_length_is_rejected() {
    let mut request = request(1, 2, 1, 1, false);
    request.row_length = u32::MAX;
    let err = unpack_image(&[0, 0, 0, 0], request).unwrap_err();
    assert_eq!(err, UnpackError::ShortBuffer);
    request.row_length = 0x8000_0000;
    request.image_height = 0x8000_0000;
    request.depth = 2;
    request.alignment = 4;
    let err = unpack_image(&[0, 0, 0, 0], request).unwrap_err();
    assert!(matches!(err, UnpackError::Size | UnpackError::ShortBuffer));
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

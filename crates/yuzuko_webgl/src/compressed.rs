//! Compressed texture formats the device can sample.
//!
//! BC, ETC2, and ASTC are separate device features. A format whose feature or
//! extension is off is not a texture internal format. PVRTC has no wgpu format.

use crate::engine::Engine;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
  Bc,
  Etc2,
  Astc,
}

pub(crate) struct Compressed {
  pub format: wgpu::TextureFormat,
  pub family: Family,
}

pub(crate) fn lookup(internal: u32) -> Option<Compressed> {
  let format = match internal {
    0x83F0 | 0x83F1 => wgpu::TextureFormat::Bc1RgbaUnorm,
    0x83F2 => wgpu::TextureFormat::Bc2RgbaUnorm,
    0x83F3 => wgpu::TextureFormat::Bc3RgbaUnorm,
    0x8C4C | 0x8C4D => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
    0x8C4E => wgpu::TextureFormat::Bc2RgbaUnormSrgb,
    0x8C4F => wgpu::TextureFormat::Bc3RgbaUnormSrgb,
    0x8DBB => wgpu::TextureFormat::Bc4RUnorm,
    0x8DBC => wgpu::TextureFormat::Bc4RSnorm,
    0x8DBD => wgpu::TextureFormat::Bc5RgUnorm,
    0x8DBE => wgpu::TextureFormat::Bc5RgSnorm,
    0x8E8C => wgpu::TextureFormat::Bc7RgbaUnorm,
    0x8E8D => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
    0x8E8E => wgpu::TextureFormat::Bc6hRgbFloat,
    0x8E8F => wgpu::TextureFormat::Bc6hRgbUfloat,
    0x8D64 | 0x9274 => wgpu::TextureFormat::Etc2Rgb8Unorm,
    0x9270 => wgpu::TextureFormat::EacR11Unorm,
    0x9271 => wgpu::TextureFormat::EacR11Snorm,
    0x9272 => wgpu::TextureFormat::EacRg11Unorm,
    0x9273 => wgpu::TextureFormat::EacRg11Snorm,
    0x9275 => wgpu::TextureFormat::Etc2Rgb8UnormSrgb,
    0x9276 => wgpu::TextureFormat::Etc2Rgb8A1Unorm,
    0x9277 => wgpu::TextureFormat::Etc2Rgb8A1UnormSrgb,
    0x9278 => wgpu::TextureFormat::Etc2Rgba8Unorm,
    0x9279 => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
    0x93B0..=0x93BD => astc(internal - 0x93B0, false)?,
    0x93D0..=0x93DD => astc(internal - 0x93D0, true)?,
    _ => return None,
  };
  let family = match internal {
    0x83F0..=0x83F3 | 0x8C4C..=0x8C4F | 0x8DBB..=0x8DBE | 0x8E8C..=0x8E8F => {
      Family::Bc
    }
    0x8D64 | 0x9270..=0x9279 => Family::Etc2,
    _ => Family::Astc,
  };
  Some(Compressed { format, family })
}

fn astc(index: u32, srgb: bool) -> Option<wgpu::TextureFormat> {
  use wgpu::AstcBlock::{
    B4x4, B5x4, B5x5, B6x5, B6x6, B8x5, B8x6, B8x8, B10x5, B10x6, B10x8,
    B10x10, B12x10, B12x12,
  };
  use wgpu::AstcChannel::{Unorm, UnormSrgb};
  let block = match index {
    0 => B4x4,
    1 => B5x4,
    2 => B5x5,
    3 => B6x5,
    4 => B6x6,
    5 => B8x5,
    6 => B8x6,
    7 => B8x8,
    8 => B10x5,
    9 => B10x6,
    10 => B10x8,
    11 => B10x10,
    12 => B12x10,
    13 => B12x12,
    _ => return None,
  };
  Some(wgpu::TextureFormat::Astc {
    block,
    channel: if srgb { UnormSrgb } else { Unorm },
  })
}

impl Engine {
  /// The format is legal for the extensions enabled on this context.
  pub(crate) fn compressed_format(
    &self,
    internal: u32,
  ) -> Result<wgpu::TextureFormat, u32> {
    let Some(found) = lookup(internal) else {
      return Err(0x0500);
    };
    let enabled = match (found.family, internal) {
      (Family::Bc, 0x83F0..=0x83F3) => self.caps.s3tc,
      (Family::Bc, 0x8C4C..=0x8C4F) => self.caps.s3tc_srgb,
      (Family::Bc, 0x8DBB..=0x8DBE) => self.caps.rgtc,
      (Family::Bc, 0x8E8C..=0x8E8F) => self.caps.bptc,
      (Family::Etc2, 0x8D64) => self.caps.etc1,
      (Family::Etc2, _) => self.caps.etc,
      (Family::Astc, _) => self.caps.astc,
      _ => false,
    };
    if enabled {
      Ok(found.format)
    } else {
      Err(0x0500)
    }
  }

  /// Formats whose extension is enabled. A fresh context is empty.
  pub(crate) fn compressed_format_list(&self) -> Vec<u32> {
    let mut formats = Vec::new();
    if self.caps.s3tc {
      formats.extend_from_slice(&[0x83F0, 0x83F1, 0x83F2, 0x83F3]);
    }
    if self.caps.s3tc_srgb {
      formats.extend_from_slice(&[0x8C4C, 0x8C4D, 0x8C4E, 0x8C4F]);
    }
    if self.caps.rgtc {
      formats.extend_from_slice(&[0x8DBB, 0x8DBC, 0x8DBD, 0x8DBE]);
    }
    if self.caps.bptc {
      formats.extend_from_slice(&[0x8E8C, 0x8E8D, 0x8E8E, 0x8E8F]);
    }
    if self.caps.etc1 {
      formats.push(0x8D64);
    }
    if self.caps.etc {
      formats.extend_from_slice(&[
        0x9270, 0x9271, 0x9272, 0x9273, 0x9274, 0x9275, 0x9276, 0x9277, 0x9278,
        0x9279,
      ]);
    }
    if self.caps.astc {
      formats.extend(0x93B0..=0x93BD);
      formats.extend(0x93D0..=0x93DD);
    }
    formats
  }
}

pub(crate) fn image_bytes(
  format: wgpu::TextureFormat,
  width: u32,
  height: u32,
) -> Option<usize> {
  let (block_width, block_height) = format.block_dimensions();
  let block = format.block_copy_size(None)? as usize;
  if block_width == 0 || block_height == 0 || block == 0 {
    return None;
  }
  let blocks_x = (width as usize).div_ceil(block_width as usize);
  let blocks_y = (height as usize).div_ceil(block_height as usize);
  blocks_x.checked_mul(blocks_y)?.checked_mul(block)
}

/// A subimage origin is block-aligned. The far edge may stop at the image.
pub(crate) fn sub_image_aligned(
  format: wgpu::TextureFormat,
  origin: [u32; 2],
  size: [u32; 2],
  image: [u32; 2],
) -> bool {
  let (block_width, block_height) = format.block_dimensions();
  if block_width == 0 || block_height == 0 {
    return false;
  }
  let x_ok = origin[0].is_multiple_of(block_width)
    && (size[0].is_multiple_of(block_width)
      || origin[0].checked_add(size[0]) == Some(image[0]));
  let y_ok = origin[1].is_multiple_of(block_height)
    && (size[1].is_multiple_of(block_height)
      || origin[1].checked_add(size[1]) == Some(image[1]));
  x_ok && y_ok
}

pub(crate) fn block_grid(
  format: wgpu::TextureFormat,
  width: u32,
  height: u32,
) -> Option<(u32, u32, u32)> {
  let (block_width, block_height) = format.block_dimensions();
  let block = format.block_copy_size(None)?;
  if block_width == 0 || block_height == 0 || block == 0 {
    return None;
  }
  Some((
    width.div_ceil(block_width),
    height.div_ceil(block_height),
    block,
  ))
}

#[cfg(test)]
mod tests {
  use super::{image_bytes, sub_image_aligned};

  #[test]
  fn image_bytes_rejects_a_product_that_does_not_fit() {
    let format = wgpu::TextureFormat::Bc7RgbaUnorm;
    assert_eq!(image_bytes(format, 4, 4), Some(16));
    assert_eq!(image_bytes(format, u32::MAX, u32::MAX), None);
  }

  #[test]
  fn sub_image_aligned_rejects_a_wrapping_edge() {
    let format = wgpu::TextureFormat::Bc1RgbaUnorm;
    // 4294967292 is a multiple of the 4-texel block. Adding 5 wraps to 1.
    assert!(!sub_image_aligned(
      format,
      [4_294_967_292, 0],
      [5, 4],
      [1, 4],
    ));
    assert!(sub_image_aligned(format, [4, 0], [2, 4], [6, 4]));
    assert!(sub_image_aligned(format, [0, 0], [4, 4], [8, 8]));
    assert!(!sub_image_aligned(format, [1, 0], [4, 4], [8, 8]));
  }
}

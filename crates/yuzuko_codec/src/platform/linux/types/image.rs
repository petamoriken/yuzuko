//! VA image structs shared by the picture readback.

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaImageFormat {
  pub fourcc: u32,
  pub byte_order: u32,
  pub bits_per_pixel: u32,
  pub depth: u32,
  pub red_mask: u32,
  pub green_mask: u32,
  pub blue_mask: u32,
  pub alpha_mask: u32,
  pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaImage {
  pub image_id: u32,
  pub format: VaImageFormat,
  pub buf: u32,
  pub width: u16,
  pub height: u16,
  pub data_size: u32,
  pub num_planes: u32,
  pub pitches: [u32; 3],
  pub offsets: [u32; 3],
  pub num_palette_entries: i32,
  pub entry_bytes: i32,
  pub component_order: [i8; 4],
  pub reserved: [u32; 4],
}

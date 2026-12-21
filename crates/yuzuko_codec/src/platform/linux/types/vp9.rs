//! VP9 picture and slice parameters from libva 2.20.

/// `VADecPictureParameterBufferVP9`. Profile 0 at 8-bit 4:2:0 and profile 2
/// at 10-bit 4:2:0. `reference_frames` uses `VA_INVALID_SURFACE`
/// (`u32::MAX`) for an empty slot.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaDecPictureParameterBufferVP9 {
  pub frame_width: u16,
  pub frame_height: u16,
  pub reference_frames: [u32; 8],
  pub pic_fields: u32,
  pub filter_level: u8,
  pub sharpness_level: u8,
  pub log2_tile_rows: u8,
  pub log2_tile_columns: u8,
  pub frame_header_length_in_bytes: u8,
  pub first_partition_size: u16,
  pub mb_segment_tree_probs: [u8; 7],
  pub segment_pred_probs: [u8; 3],
  pub profile: u8,
  pub bit_depth: u8,
  pub va_reserved: [u32; 8],
}

/// `VASegmentParameterVP9`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaSegmentParameterVP9 {
  pub segment_flags: u16,
  pub filter_level: [[u8; 2]; 4],
  pub luma_ac_quant_scale: i16,
  pub luma_dc_quant_scale: i16,
  pub chroma_ac_quant_scale: i16,
  pub chroma_dc_quant_scale: i16,
  pub va_reserved: [u32; 4],
}

/// `VASliceParameterBufferVP9`. One buffer per frame. The payload is the
/// whole frame, including the uncompressed header.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaSliceParameterBufferVP9 {
  pub slice_data_size: u32,
  pub slice_data_offset: u32,
  pub slice_data_flag: u32,
  pub seg_param: [VaSegmentParameterVP9; 8],
  pub va_reserved: [u32; 4],
}

//! H.264 picture, IQ matrix, and slice parameters from libva 2.20.

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaPictureH264 {
  pub picture_id: u32,
  pub frame_idx: u32,
  pub flags: u32,
  pub top_field_order_cnt: i32,
  pub bottom_field_order_cnt: i32,
  pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaPictureParameterBufferH264 {
  pub curr_pic: VaPictureH264,
  pub reference_frames: [VaPictureH264; 16],
  pub picture_width_in_mbs_minus1: u16,
  pub picture_height_in_mbs_minus1: u16,
  pub bit_depth_luma_minus8: u8,
  pub bit_depth_chroma_minus8: u8,
  pub num_ref_frames: u8,
  pub seq_fields: u32,
  pub num_slice_groups_minus1: u8,
  pub slice_group_map_type: u8,
  pub slice_group_change_rate_minus1: u16,
  pub pic_init_qp_minus26: i8,
  pub pic_init_qs_minus26: i8,
  pub chroma_qp_index_offset: i8,
  pub second_chroma_qp_index_offset: i8,
  pub pic_fields: u32,
  pub frame_num: u16,
  pub reserved: [u32; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaIqMatrixBufferH264 {
  pub scaling_list_4x4: [[u8; 16]; 6],
  pub scaling_list_8x8: [[u8; 64]; 2],
  pub reserved: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct VaSliceParameterBufferH264 {
  pub slice_data_size: u32,
  pub slice_data_offset: u32,
  pub slice_data_flag: u32,
  pub slice_data_bit_offset: u16,
  pub first_mb_in_slice: u16,
  pub slice_type: u8,
  pub direct_spatial_mv_pred_flag: u8,
  pub num_ref_idx_l0_active_minus1: u8,
  pub num_ref_idx_l1_active_minus1: u8,
  pub cabac_init_idc: u8,
  pub slice_qp_delta: i8,
  pub disable_deblocking_filter_idc: u8,
  pub slice_alpha_c0_offset_div2: i8,
  pub slice_beta_offset_div2: i8,
  pub ref_pic_list0: [VaPictureH264; 32],
  pub ref_pic_list1: [VaPictureH264; 32],
  pub luma_log2_weight_denom: u8,
  pub chroma_log2_weight_denom: u8,
  pub luma_weight_l0_flag: u8,
  pub luma_weight_l0: [i16; 32],
  pub luma_offset_l0: [i16; 32],
  pub chroma_weight_l0_flag: u8,
  pub chroma_weight_l0: [[i16; 2]; 32],
  pub chroma_offset_l0: [[i16; 2]; 32],
  pub luma_weight_l1_flag: u8,
  pub luma_weight_l1: [i16; 32],
  pub luma_offset_l1: [i16; 32],
  pub chroma_weight_l1_flag: u8,
  pub chroma_weight_l1: [[i16; 2]; 32],
  pub chroma_offset_l1: [[i16; 2]; 32],
  pub reserved: [u32; 4],
}

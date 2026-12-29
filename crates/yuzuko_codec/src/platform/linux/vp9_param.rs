//! VP9 picture and slice parameters for VA-API.
//!
//! libva has no entry that accepts a raw VP9 frame. The driver wants
//! `VADecPictureParameterBufferVP9` and `VASliceParameterBufferVP9` filled
//! from the uncompressed header, then the whole frame as slice data.
//! Segmentation features and loop-filter deltas carry across frames the
//! same way the decoder does. A key frame refreshes every reference slot.

use rusty_vp9::{BitReader, FrameHeader, parse_uncompressed_header};

use super::types::{
  VaDecPictureParameterBufferVP9, VaSegmentParameterVP9,
  VaSliceParameterBufferVP9,
};
use crate::error::DecodeError;
use yuzuko_image::Yuv;

const INVALID_SURFACE: u32 = u32::MAX;
const SEG_ALT_Q: usize = 0;
const SEG_ALT_LF: usize = 1;
const SEG_REF: usize = 2;
const SEG_SKIP: usize = 3;

/// Reference surfaces and the coded size stored in each slot.
pub struct Refs {
  pub surfaces: [u32; 8],
  pub dims: [(u32, u32); 8],
}

/// Values that survive from one frame to the next.
#[derive(Clone, Copy)]
pub struct Sequence {
  pub carry: Carry,
  /// The conversion the latest key or intra-only frame signals.
  pub yuv: Yuv,
  pub profile: u32,
  pub bit_depth: u32,
  pub subsampling_x: u32,
  pub subsampling_y: u32,
}

impl Default for Sequence {
  fn default() -> Self {
    Self {
      carry: Carry::default(),
      yuv: Yuv::BT709_LIMITED,
      profile: 0,
      bit_depth: 8,
      subsampling_x: 1,
      subsampling_y: 1,
    }
  }
}

#[derive(Clone, Copy)]
pub struct Carry {
  seg_feature_enabled: [[bool; 4]; 8],
  seg_feature_data: [[i32; 4]; 8],
  seg_abs_delta: bool,
  lf_ref_deltas: [i32; 4],
  lf_mode_deltas: [i32; 2],
}

impl Default for Carry {
  fn default() -> Self {
    Self {
      seg_feature_enabled: [[false; 4]; 8],
      seg_feature_data: [[0; 4]; 8],
      seg_abs_delta: false,
      lf_ref_deltas: [1, 0, -1, -1],
      lf_mode_deltas: [0, 0],
    }
  }
}

pub struct Submitted {
  pub picture: VaDecPictureParameterBufferVP9,
  pub slice: VaSliceParameterBufferVP9,
  pub show: bool,
  pub refresh: u32,
  pub width: u32,
  pub height: u32,
  pub yuv: Yuv,
  pub next: Sequence,
}

pub enum Action {
  /// Redisplay reference slot `slot`. The reference map does not change.
  Show {
    slot: usize,
  },
  Submit(Box<Submitted>),
}

/// Split a superframe. A buffer that is not one is a single frame.
pub fn split(bytes: &[u8]) -> Result<Vec<&[u8]>, DecodeError> {
  if bytes.is_empty() {
    return Err(DecodeError::Rejected);
  }
  let Some(sizes) = superframe_sizes(bytes) else {
    return Ok(vec![bytes]);
  };
  let mut frames = Vec::with_capacity(sizes.len());
  let mut offset = 0usize;
  for size in sizes {
    let end = offset.checked_add(size).ok_or(DecodeError::Rejected)?;
    if end > bytes.len() {
      return Err(DecodeError::Rejected);
    }
    frames.push(&bytes[offset..end]);
    offset = end;
  }
  Ok(frames)
}

pub fn action(
  frame: &[u8],
  refs: &Refs,
  sequence: &Sequence,
) -> Result<Action, DecodeError> {
  let mut reader = BitReader::new(frame);
  let mut header = parse_uncompressed_header(&mut reader, &refs.dims)
    .map_err(|_| DecodeError::Rejected)?;
  if header.show_existing_frame {
    let slot = header.frame_to_show as usize;
    if slot >= 8 || refs.surfaces[slot] == INVALID_SURFACE {
      return Err(DecodeError::Rejected);
    }
    return Ok(Action::Show { slot });
  }
  if !header.sized || header.width == 0 || header.height == 0 {
    return Err(DecodeError::Rejected);
  }
  let mut next = *sequence;
  if header.key_frame || header.intra_only {
    next.bit_depth = header.bit_depth;
    next.subsampling_x = header.subsampling_x;
    next.subsampling_y = header.subsampling_y;
    if let Some(yuv) = crate::video::vp9::signaled_color(frame) {
      next.yuv = yuv;
    }
  } else {
    header.bit_depth = sequence.bit_depth;
    header.subsampling_x = sequence.subsampling_x;
    header.subsampling_y = sequence.subsampling_y;
  }
  // The surface was created for the opened profile. A different profile
  // or bit depth cannot be decoded into it.
  if header.profile != sequence.profile
    || header.bit_depth != sequence.bit_depth
    || header.subsampling_x != 1
    || header.subsampling_y != 1
  {
    return Err(DecodeError::Rejected);
  }
  next.carry = resolve(&mut header, &sequence.carry);
  let frame_width =
    u16::try_from(header.width).map_err(|_| DecodeError::Rejected)?;
  let frame_height =
    u16::try_from(header.height).map_err(|_| DecodeError::Rejected)?;
  let header_bytes = u8::try_from(header.uncompressed_bytes)
    .map_err(|_| DecodeError::Rejected)?;
  let partition =
    u16::try_from(header.header_size).map_err(|_| DecodeError::Rejected)?;
  let covered = header
    .uncompressed_bytes
    .saturating_add(header.header_size as usize);
  if covered > frame.len() {
    return Err(DecodeError::Rejected);
  }
  Ok(Action::Submit(Box::new(Submitted {
    picture: picture(
      &header,
      refs,
      frame_width,
      frame_height,
      header_bytes,
      partition,
    ),
    slice: slice(frame, &header),
    show: header.show_frame,
    refresh: if header.key_frame {
      0xFF
    } else {
      header.refresh_frame_flags
    },
    width: header.width,
    height: header.height,
    yuv: next.yuv,
    next,
  })))
}

fn resolve(header: &mut FrameHeader, carry: &Carry) -> Carry {
  let mut next = *carry;
  if header.key_frame || header.intra_only {
    next.seg_feature_enabled = [[false; 4]; 8];
    next.seg_feature_data = [[0; 4]; 8];
    next.seg_abs_delta = false;
  }
  if header.seg_update_data {
    next.seg_feature_enabled = header.seg_feature_enabled;
    next.seg_feature_data = header.seg_feature_data;
    next.seg_abs_delta = header.seg_abs_delta;
  }
  header.seg_feature_enabled = next.seg_feature_enabled;
  header.seg_feature_data = next.seg_feature_data;
  header.seg_abs_delta = next.seg_abs_delta;

  if header.key_frame || header.intra_only || header.error_resilient {
    next.lf_ref_deltas = [1, 0, -1, -1];
    next.lf_mode_deltas = [0, 0];
  }
  for index in 0..4 {
    if header.lf_ref_delta_updated[index] {
      next.lf_ref_deltas[index] = header.lf_ref_deltas[index];
    }
  }
  for index in 0..2 {
    if header.lf_mode_delta_updated[index] {
      next.lf_mode_deltas[index] = header.lf_mode_deltas[index];
    }
  }
  header.lf_ref_deltas = next.lf_ref_deltas;
  header.lf_mode_deltas = next.lf_mode_deltas;
  next
}

fn picture(
  header: &FrameHeader,
  refs: &Refs,
  frame_width: u16,
  frame_height: u16,
  header_bytes: u8,
  partition: u16,
) -> VaDecPictureParameterBufferVP9 {
  VaDecPictureParameterBufferVP9 {
    frame_width,
    frame_height,
    reference_frames: refs.surfaces,
    pic_fields: pic_fields(header),
    filter_level: header.loop_filter_level as u8,
    sharpness_level: header.loop_filter_sharpness as u8,
    log2_tile_rows: header.tile_rows_log2 as u8,
    log2_tile_columns: header.tile_cols_log2 as u8,
    frame_header_length_in_bytes: header_bytes,
    first_partition_size: partition,
    mb_segment_tree_probs: header.seg_tree_probs,
    segment_pred_probs: header.seg_pred_probs,
    profile: header.profile as u8,
    bit_depth: header.bit_depth as u8,
    va_reserved: [0; 8],
  }
}

fn pic_fields(header: &FrameHeader) -> u32 {
  let mut value = 0u32;
  value |= header.subsampling_x & 1;
  value |= (header.subsampling_y & 1) << 1;
  if !header.key_frame {
    value |= 1 << 2;
  }
  if header.show_frame {
    value |= 1 << 3;
  }
  if header.error_resilient {
    value |= 1 << 4;
  }
  if header.intra_only {
    value |= 1 << 5;
  }
  if header.allow_high_precision_mv {
    value |= 1 << 6;
  }
  value |= (header.interp_filter & 0x7) << 7;
  if header.frame_parallel_decoding_mode {
    value |= 1 << 10;
  }
  value |= (header.reset_frame_context & 0x3) << 11;
  if header.refresh_frame_context {
    value |= 1 << 13;
  }
  value |= (header.frame_context_idx & 0x3) << 14;
  if header.seg_enabled {
    value |= 1 << 16;
  }
  if header.seg_temporal_update {
    value |= 1 << 17;
  }
  if header.seg_update_map {
    value |= 1 << 18;
  }
  value |= ((header.ref_frame_idx[0] as u32) & 0x7) << 19;
  if header.ref_sign_bias[0] {
    value |= 1 << 22;
  }
  value |= ((header.ref_frame_idx[1] as u32) & 0x7) << 23;
  if header.ref_sign_bias[1] {
    value |= 1 << 26;
  }
  value |= ((header.ref_frame_idx[2] as u32) & 0x7) << 27;
  if header.ref_sign_bias[2] {
    value |= 1 << 30;
  }
  if header.lossless {
    value |= 1 << 31;
  }
  value
}

fn slice(frame: &[u8], header: &FrameHeader) -> VaSliceParameterBufferVP9 {
  let mut seg_param = [zero_segment(); 8];
  let count = if header.seg_enabled { 8 } else { 1 };
  for (index, param) in seg_param.iter_mut().enumerate().take(count) {
    *param = segment(header, index);
  }
  VaSliceParameterBufferVP9 {
    slice_data_size: frame.len() as u32,
    slice_data_offset: 0,
    slice_data_flag: 0,
    seg_param,
    va_reserved: [0; 4],
  }
}

fn segment(header: &FrameHeader, index: usize) -> VaSegmentParameterVP9 {
  let mut flags = 0u16;
  if header.seg_enabled && header.seg_feature_enabled[index][SEG_REF] {
    flags |= 1;
    flags |= ((header.seg_feature_data[index][SEG_REF] as u16) & 0x3) << 1;
  }
  if header.seg_enabled && header.seg_feature_enabled[index][SEG_SKIP] {
    flags |= 1 << 3;
  }
  let quant = quant_scales(header, index);
  VaSegmentParameterVP9 {
    segment_flags: flags,
    filter_level: filter_levels(header, index),
    luma_ac_quant_scale: quant[1],
    luma_dc_quant_scale: quant[0],
    chroma_ac_quant_scale: quant[3],
    chroma_dc_quant_scale: quant[2],
    va_reserved: [0; 4],
  }
}

fn filter_levels(header: &FrameHeader, index: usize) -> [[u8; 2]; 4] {
  let base = header.loop_filter_level as i32;
  let mut level = base;
  if header.seg_enabled && header.seg_feature_enabled[index][SEG_ALT_LF] {
    let data = header.seg_feature_data[index][SEG_ALT_LF];
    level = if header.seg_abs_delta {
      data
    } else {
      base + data
    };
    level = level.clamp(0, 63);
  }
  let mut rows = [[0u8; 2]; 4];
  if !header.lf_delta_enabled {
    let value = level as u8;
    for row in &mut rows {
      row[0] = value;
      row[1] = value;
    }
    return rows;
  }
  let scale = 1 << (base >> 5);
  rows[0][0] = (level + header.lf_ref_deltas[0] * scale).clamp(0, 63) as u8;
  for reference in 1..4 {
    for mode in 0..2 {
      let inter = level
        + header.lf_ref_deltas[reference] * scale
        + header.lf_mode_deltas[mode] * scale;
      rows[reference][mode] = inter.clamp(0, 63) as u8;
    }
  }
  rows
}

/// VP9 8-bit `dc_qlookup` and `ac_qlookup`. Hardware decode is 8-bit.
const DC_QLOOKUP: [i16; 256] = [
  4, 8, 8, 9, 10, 11, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 23,
  24, 25, 26, 26, 27, 28, 29, 30, 31, 32, 32, 33, 34, 35, 36, 37, 38, 38, 39,
  40, 41, 42, 43, 43, 44, 45, 46, 47, 48, 48, 49, 50, 51, 52, 53, 53, 54, 55,
  56, 57, 57, 58, 59, 60, 61, 62, 62, 63, 64, 65, 66, 66, 67, 68, 69, 70, 70,
  71, 72, 73, 74, 74, 75, 76, 77, 78, 78, 79, 80, 81, 81, 82, 83, 84, 85, 85,
  87, 88, 90, 92, 93, 95, 96, 98, 99, 101, 102, 104, 105, 107, 108, 110, 111,
  113, 114, 116, 117, 118, 120, 121, 123, 125, 127, 129, 131, 134, 136, 138,
  140, 142, 144, 146, 148, 150, 152, 154, 156, 158, 161, 164, 166, 169, 172,
  174, 177, 180, 182, 185, 187, 190, 192, 195, 199, 202, 205, 208, 211, 214,
  217, 220, 223, 226, 230, 233, 237, 240, 243, 247, 250, 253, 257, 261, 265,
  269, 272, 276, 280, 284, 288, 292, 296, 300, 304, 309, 313, 317, 322, 326,
  330, 335, 340, 344, 349, 354, 359, 364, 369, 374, 379, 384, 389, 395, 400,
  406, 411, 417, 423, 429, 435, 441, 447, 454, 461, 467, 475, 482, 489, 497,
  505, 513, 522, 530, 539, 549, 559, 569, 579, 590, 602, 614, 626, 640, 654,
  668, 684, 700, 717, 736, 755, 775, 796, 819, 843, 869, 896, 925, 955, 988,
  1022, 1058, 1098, 1139, 1184, 1232, 1282, 1336,
];

const AC_QLOOKUP: [i16; 256] = [
  4, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
  27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45,
  46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64,
  65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82, 83,
  84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101,
  102, 104, 106, 108, 110, 112, 114, 116, 118, 120, 122, 124, 126, 128, 130,
  132, 134, 136, 138, 140, 142, 144, 146, 148, 150, 152, 155, 158, 161, 164,
  167, 170, 173, 176, 179, 182, 185, 188, 191, 194, 197, 200, 203, 207, 211,
  215, 219, 223, 227, 231, 235, 239, 243, 247, 251, 255, 260, 265, 270, 275,
  280, 285, 290, 295, 300, 305, 311, 317, 323, 329, 335, 341, 347, 353, 359,
  366, 373, 380, 387, 394, 401, 408, 416, 424, 432, 440, 448, 456, 465, 474,
  483, 492, 501, 510, 520, 530, 540, 550, 560, 571, 582, 593, 604, 615, 627,
  639, 651, 663, 676, 689, 702, 715, 729, 743, 757, 771, 786, 801, 816, 832,
  848, 864, 881, 898, 915, 933, 951, 969, 988, 1007, 1026, 1046, 1066, 1087,
  1108, 1129, 1151, 1173, 1196, 1219, 1243, 1267, 1292, 1317, 1343, 1369, 1396,
  1423, 1451, 1479, 1508, 1537, 1567, 1597, 1628, 1660, 1692, 1725, 1759, 1793,
  1828,
];

/// 10-bit quantizer values from the VP9 specification.
const DC_QLOOKUP_10: [i16; 256] = [
  4, 9, 10, 13, 15, 17, 20, 22, 25, 28, 31, 34, 37, 40, 43, 47, 50, 53, 57, 60,
  64, 68, 71, 75, 78, 82, 86, 90, 93, 97, 101, 105, 109, 113, 116, 120, 124,
  128, 132, 136, 140, 143, 147, 151, 155, 159, 163, 166, 170, 174, 178, 182,
  185, 189, 193, 197, 200, 204, 208, 212, 215, 219, 223, 226, 230, 233, 237,
  241, 244, 248, 251, 255, 259, 262, 266, 269, 273, 276, 280, 283, 287, 290,
  293, 297, 300, 304, 307, 310, 314, 317, 321, 324, 327, 331, 334, 337, 343,
  350, 356, 362, 369, 375, 381, 387, 394, 400, 406, 412, 418, 424, 430, 436,
  442, 448, 454, 460, 466, 472, 478, 484, 490, 499, 507, 516, 525, 533, 542,
  550, 559, 567, 576, 584, 592, 601, 609, 617, 625, 634, 644, 655, 666, 676,
  687, 698, 708, 718, 729, 739, 749, 759, 770, 782, 795, 807, 819, 831, 844,
  856, 868, 880, 891, 906, 920, 933, 947, 961, 975, 988, 1001, 1015, 1030,
  1045, 1061, 1076, 1090, 1105, 1120, 1137, 1153, 1170, 1186, 1202, 1218, 1236,
  1253, 1271, 1288, 1306, 1323, 1342, 1361, 1379, 1398, 1416, 1436, 1456, 1476,
  1496, 1516, 1537, 1559, 1580, 1601, 1624, 1647, 1670, 1692, 1717, 1741, 1766,
  1791, 1817, 1844, 1871, 1900, 1929, 1958, 1990, 2021, 2054, 2088, 2123, 2159,
  2197, 2236, 2276, 2319, 2363, 2410, 2458, 2508, 2561, 2616, 2675, 2737, 2802,
  2871, 2944, 3020, 3102, 3188, 3280, 3375, 3478, 3586, 3702, 3823, 3953, 4089,
  4236, 4394, 4559, 4737, 4929, 5130, 5347,
];

const AC_QLOOKUP_10: [i16; 256] = [
  4, 9, 11, 13, 16, 18, 21, 24, 27, 30, 33, 37, 40, 44, 48, 51, 55, 59, 63, 67,
  71, 75, 79, 83, 88, 92, 96, 100, 105, 109, 114, 118, 122, 127, 131, 136, 140,
  145, 149, 154, 158, 163, 168, 172, 177, 181, 186, 190, 195, 199, 204, 208,
  213, 217, 222, 226, 231, 235, 240, 244, 249, 253, 258, 262, 267, 271, 275,
  280, 284, 289, 293, 297, 302, 306, 311, 315, 319, 324, 328, 332, 337, 341,
  345, 349, 354, 358, 362, 367, 371, 375, 379, 384, 388, 392, 396, 401, 409,
  417, 425, 433, 441, 449, 458, 466, 474, 482, 490, 498, 506, 514, 523, 531,
  539, 547, 555, 563, 571, 579, 588, 596, 604, 616, 628, 640, 652, 664, 676,
  688, 700, 713, 725, 737, 749, 761, 773, 785, 797, 809, 825, 841, 857, 873,
  889, 905, 922, 938, 954, 970, 986, 1002, 1018, 1038, 1058, 1078, 1098, 1118,
  1138, 1158, 1178, 1198, 1218, 1242, 1266, 1290, 1314, 1338, 1362, 1386, 1411,
  1435, 1463, 1491, 1519, 1547, 1575, 1603, 1631, 1663, 1695, 1727, 1759, 1791,
  1823, 1859, 1895, 1931, 1967, 2003, 2039, 2079, 2119, 2159, 2199, 2239, 2283,
  2327, 2371, 2415, 2459, 2507, 2555, 2603, 2651, 2703, 2755, 2807, 2859, 2915,
  2971, 3027, 3083, 3143, 3203, 3263, 3327, 3391, 3455, 3523, 3591, 3659, 3731,
  3803, 3876, 3952, 4028, 4104, 4184, 4264, 4348, 4432, 4516, 4604, 4692, 4784,
  4876, 4972, 5068, 5168, 5268, 5372, 5476, 5584, 5692, 5804, 5916, 6032, 6148,
  6268, 6388, 6512, 6640, 6768, 6900, 7036, 7172, 7312,
];

fn quant_scales(header: &FrameHeader, index: usize) -> [i16; 4] {
  let mut qindex = header.base_q_idx as i32;
  if header.seg_enabled && header.seg_feature_enabled[index][SEG_ALT_Q] {
    let data = header.seg_feature_data[index][SEG_ALT_Q];
    qindex = if header.seg_abs_delta {
      data
    } else {
      qindex + data
    };
  }
  let qindex = qindex.clamp(0, 255) as usize;
  let (dc, ac) = if header.bit_depth == 10 {
    (&DC_QLOOKUP_10, &AC_QLOOKUP_10)
  } else {
    (&DC_QLOOKUP, &AC_QLOOKUP)
  };
  [
    lookup(dc, qindex as i32 + header.delta_q_y_dc),
    ac[qindex],
    lookup(dc, qindex as i32 + header.delta_q_uv_dc),
    lookup(ac, qindex as i32 + header.delta_q_uv_ac),
  ]
}

fn lookup(table: &[i16; 256], qindex: i32) -> i16 {
  table[qindex.clamp(0, 255) as usize]
}

fn zero_segment() -> VaSegmentParameterVP9 {
  VaSegmentParameterVP9 {
    segment_flags: 0,
    filter_level: [[0; 2]; 4],
    luma_ac_quant_scale: 0,
    luma_dc_quant_scale: 0,
    chroma_ac_quant_scale: 0,
    chroma_dc_quant_scale: 0,
    va_reserved: [0; 4],
  }
}

fn superframe_sizes(bytes: &[u8]) -> Option<Vec<usize>> {
  let marker = *bytes.last()?;
  if marker & 0xe0 != 0xc0 {
    return None;
  }
  let frames = (marker & 0x7) as usize + 1;
  let magnitude = ((marker >> 3) & 0x3) as usize + 1;
  let index_size = 2 + magnitude * frames;
  if bytes.len() < index_size {
    return None;
  }
  let start = bytes.len() - index_size;
  if bytes[start] != marker {
    return None;
  }
  let mut sizes = Vec::with_capacity(frames);
  let mut total = 0usize;
  for index in 0..frames {
    let mut size = 0usize;
    for byte in 0..magnitude {
      size |=
        (bytes[start + 1 + index * magnitude + byte] as usize) << (8 * byte);
    }
    if size == 0 {
      return None;
    }
    total = total.checked_add(size)?;
    sizes.push(size);
  }
  if total != start { None } else { Some(sizes) }
}

#[cfg(test)]
mod tests {
  use super::{
    AC_QLOOKUP, AC_QLOOKUP_10, Action, DC_QLOOKUP_10, INVALID_SURFACE, Refs,
    Sequence, action, split,
  };
  use yuzuko_image::Yuv;

  #[test]
  fn a_shown_reference_names_its_slot() {
    let mut refs = Refs {
      surfaces: [INVALID_SURFACE; 8],
      dims: [(0, 0); 8],
    };
    // `show_existing_frame` of slot 5 in a profile 0 header.
    let header = [0x8D];
    assert!(action(&header, &refs, &Sequence::default()).is_err());
    refs.surfaces[5] = 1;
    let Action::Show { slot } =
      action(&header, &refs, &Sequence::default()).expect("header")
    else {
      panic!("not a shown reference");
    };
    assert_eq!(slot, 5);
  }

  #[test]
  fn profile0_keyframe_fills_the_picture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/webcodecs/vp9.frame");
    let bytes = std::fs::read(&path).expect("fixture");
    let refs = Refs {
      surfaces: [INVALID_SURFACE; 8],
      dims: [(0, 0); 8],
    };
    let Action::Submit(step) =
      action(&bytes, &refs, &Sequence::default()).expect("header")
    else {
      panic!("show existing");
    };
    assert_eq!((step.width, step.height), (64, 64));
    assert_eq!(step.picture.profile, 0);
    assert_eq!(step.picture.bit_depth, 8);
    assert!(step.picture.frame_header_length_in_bytes > 0);
    assert_eq!(step.slice.slice_data_size, bytes.len() as u32);
    assert_eq!(step.slice.slice_data_offset, 0);
    assert_eq!(step.slice.slice_data_flag, 0);
    assert!(step.show);
    assert_eq!(step.yuv, Yuv::BT709_LIMITED);
    assert_eq!(step.next.yuv, Yuv::BT709_LIMITED);
    assert_eq!(step.next.bit_depth, 8);
    assert_eq!((step.next.subsampling_x, step.next.subsampling_y), (1, 1));
    assert_eq!(step.refresh, 0xFF);
    assert_eq!(step.picture.pic_fields & 0b1011, 0b1011);
    assert_ne!(step.slice.seg_param[0].luma_ac_quant_scale, 0);
    assert_eq!(step.slice.seg_param[1].luma_ac_quant_scale, 0);
  }

  #[test]
  fn profile2_ten_bit_keyframe_uses_the_ten_bit_quantizer() {
    assert_eq!(DC_QLOOKUP_10.len(), 256);
    assert_eq!(AC_QLOOKUP_10.len(), 256);
    assert!(AC_QLOOKUP_10[255] > AC_QLOOKUP[255]);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/fixtures/webcodecs/vp9-profile2.frame");
    let bytes = std::fs::read(&path).expect("fixture");
    let refs = Refs {
      surfaces: [INVALID_SURFACE; 8],
      dims: [(0, 0); 8],
    };
    assert!(action(&bytes, &refs, &Sequence::default()).is_err());
    let sequence = Sequence {
      profile: 2,
      bit_depth: 10,
      ..Sequence::default()
    };
    let Action::Submit(step) =
      action(&bytes, &refs, &sequence).expect("header")
    else {
      panic!("show existing");
    };
    assert_eq!((step.width, step.height), (64, 64));
    assert_eq!(step.picture.profile, 2);
    assert_eq!(step.picture.bit_depth, 10);
    assert_eq!(step.next.profile, 2);
    assert_eq!(step.next.bit_depth, 10);
    assert_ne!(step.slice.seg_param[0].luma_ac_quant_scale, 0);
  }

  #[test]
  fn a_matching_index_is_a_superframe() {
    let marker = 0xc1u8;
    let bytes = [b'a', b'a', b'a', b'a', b'b', b'b', marker, 4, 2, marker];
    let frames = split(&bytes).expect("split");
    assert_eq!(frames, vec![&bytes[..4], &bytes[4..6]]);
    assert_eq!(split(b"abcd").unwrap(), vec![&b"abcd"[..]]);
  }
}

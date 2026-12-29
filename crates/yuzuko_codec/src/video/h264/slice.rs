//! Access units and slice headers, which only the VA-API decoder reads.

use super::*;

impl Sets {
  pub fn pps(&self, id: u32) -> Option<&Pps> {
    self.pps.iter().find(|pps| pps.id == id)
  }
}

pub struct Weights {
  pub luma_log2: u8,
  pub chroma_log2: u8,
  pub luma_flag: [bool; 2],
  pub chroma_flag: [bool; 2],
  pub luma_weight: [[i16; 32]; 2],
  pub luma_offset: [[i16; 32]; 2],
  pub chroma_weight: [[[i16; 2]; 32]; 2],
  pub chroma_offset: [[[i16; 2]; 32]; 2],
}

#[cfg_attr(
  not(target_os = "linux"),
  expect(dead_code, reason = "only the VA-API decoder reads these fields")
)]
pub struct Slice {
  /// Original NAL, including emulation-prevention bytes and the NAL header.
  pub bytes: Vec<u8>,
  /// Bits from the start of the NAL header through the slice header, counted
  /// after emulation-prevention bytes are removed.
  pub header_bits: u16,
  pub first_mb: u32,
  /// H.264 `slice_type` reduced to 0..=4.
  pub slice_type: u8,
  pub nal_ref_idc: u8,
  pub idr: bool,
  pub frame_num: u32,
  pub field_pic: bool,
  pub poc_lsb: u32,
  pub delta_bottom: i32,
  pub direct_spatial: u8,
  pub ref_l0: u32,
  pub ref_l1: u32,
  pub cabac_init_idc: u8,
  pub qp_delta: i32,
  pub disable_deblocking: u8,
  pub alpha: i32,
  pub beta: i32,
  pub long_term: bool,
  pub pps_id: u32,
  pub weights: Weights,
}

pub struct Picture {
  pub slices: Vec<Slice>,
}

/// Split one length-prefixed access unit. In-band SPS and PPS update `sets`.
pub fn parse_access_unit(
  bytes: &[u8],
  sets: &mut Sets,
) -> Result<Picture, DecodeError> {
  if bytes.is_empty() {
    return Err(DecodeError::Rejected);
  }
  let mut slices = Vec::new();
  let mut offset = 0;
  while offset < bytes.len() {
    if offset + 4 > bytes.len() {
      return Err(DecodeError::Rejected);
    }
    let length = u32::from_be_bytes([
      bytes[offset],
      bytes[offset + 1],
      bytes[offset + 2],
      bytes[offset + 3],
    ]) as usize;
    offset += 4;
    if length == 0 || offset + length > bytes.len() {
      return Err(DecodeError::Rejected);
    }
    let nal = &bytes[offset..offset + length];
    offset += length;
    let kind = nal_type(nal)?;
    match kind {
      1 | 5 => slices.push(parse_slice(nal, sets)?),
      6..=12 => sets.add_parameter_nal(nal)?,
      _ => return Err(DecodeError::Rejected),
    }
  }
  if slices.is_empty() {
    return Err(DecodeError::Rejected);
  }
  Ok(Picture { slices })
}

fn parse_slice(nal: &[u8], sets: &Sets) -> Result<Slice, DecodeError> {
  let rbsp = rbsp_bytes(nal);
  let mut bits = Bits::new(&rbsp);
  let header = bits.bits(8)?;
  let nal_ref_idc = ((header >> 5) & 0x03) as u8;
  let nal_type = (header & 0x1f) as u8;
  let idr = nal_type == 5;
  let first_mb = bits.ue()?;
  let slice_type_raw = bits.ue()?;
  if slice_type_raw > 9 {
    return Err(DecodeError::Rejected);
  }
  let slice_type = (slice_type_raw % 5) as u8;
  let pps_id = bits.ue()?;
  let Some(pps) = sets.pps(pps_id) else {
    return Err(DecodeError::Rejected);
  };
  let Some(sps) = sets.sps(pps.sps_id) else {
    return Err(DecodeError::Rejected);
  };
  let frame_num = bits.bits(sps.log2_max_frame_num)?;
  let mut field_pic = false;
  if !sps.frame_mbs_only {
    field_pic = bits.bit()?;
    if field_pic {
      let _bottom = bits.bit()?;
    }
  }
  if idr {
    let _idr_pic_id = bits.ue()?;
  }
  let mut poc_lsb = 0u32;
  let mut delta_bottom = 0i32;
  if sps.poc_type == 0 {
    poc_lsb = bits.bits(sps.log2_max_poc_lsb)?;
    if pps.pic_order_present && !field_pic {
      delta_bottom = bits.se()?;
    }
  } else if sps.poc_type == 1 && !sps.delta_pic_order_always_zero {
    let _delta0 = bits.se()?;
    if pps.pic_order_present && !field_pic {
      let _delta1 = bits.se()?;
    }
  }
  if pps.redundant_pic_cnt {
    let _redundant = bits.ue()?;
  }
  let mut direct_spatial = 0u8;
  if slice_type == 1 {
    direct_spatial = u8::from(bits.bit()?);
  }
  let mut ref_l0 = 0u32;
  let mut ref_l1 = 0u32;
  if matches!(slice_type, 0 | 1 | 3) {
    ref_l0 = pps.num_ref_idx_l0;
    ref_l1 = if slice_type == 1 {
      pps.num_ref_idx_l1
    } else {
      0
    };
    if bits.bit()? {
      ref_l0 = bits.ue()?.saturating_add(1);
      if slice_type == 1 {
        ref_l1 = bits.ue()?.saturating_add(1);
      }
    }
  }
  if ref_l0 > 32 || ref_l1 > 32 {
    return Err(DecodeError::Rejected);
  }
  if slice_type != 2 && slice_type != 4 && bits.bit()? {
    skip_list_modification(&mut bits)?;
  }
  if slice_type == 1 && bits.bit()? {
    skip_list_modification(&mut bits)?;
  }
  let mut weights = default_weights();
  let weighted = (pps.weighted_pred && matches!(slice_type, 0 | 3))
    || (pps.weighted_bipred_idc == 1 && slice_type == 1);
  if weighted {
    weights = parse_weights(&mut bits, sps.chroma_format_idc, ref_l0, ref_l1)?;
  }
  let mut long_term = false;
  if nal_ref_idc != 0 {
    if idr {
      let _no_output = bits.bit()?;
      long_term = bits.bit()?;
    } else if bits.bit()? {
      skip_marking(&mut bits)?;
    }
  }
  let mut cabac_init_idc = 0u8;
  if pps.cabac && slice_type != 2 && slice_type != 4 {
    let idc = bits.ue()?;
    if idc > 2 {
      return Err(DecodeError::Rejected);
    }
    cabac_init_idc = idc as u8;
  }
  let qp_delta = bits.se()?;
  if slice_type == 3 || slice_type == 4 {
    if slice_type == 3 {
      let _sp = bits.bit()?;
    }
    let _qs = bits.se()?;
  }
  let mut disable_deblocking = 0u8;
  let mut alpha = 0i32;
  let mut beta = 0i32;
  if pps.deblocking {
    let idc = bits.ue()?;
    if idc > 2 {
      return Err(DecodeError::Rejected);
    }
    disable_deblocking = idc as u8;
    if idc != 1 {
      alpha = bits.se()?;
      beta = bits.se()?;
    }
  }
  if bits.pos > u16::MAX as usize {
    return Err(DecodeError::Rejected);
  }
  Ok(Slice {
    bytes: nal.to_vec(),
    header_bits: bits.pos as u16,
    first_mb,
    slice_type,
    nal_ref_idc,
    idr,
    frame_num,
    field_pic,
    poc_lsb,
    delta_bottom,
    direct_spatial,
    ref_l0,
    ref_l1,
    cabac_init_idc,
    qp_delta,
    disable_deblocking,
    alpha,
    beta,
    long_term,
    pps_id,
    weights,
  })
}

fn skip_list_modification(bits: &mut Bits<'_>) -> Result<(), DecodeError> {
  for _ in 0..64 {
    let idc = bits.ue()?;
    if idc == 3 {
      return Ok(());
    }
    if idc > 5 {
      return Err(DecodeError::Rejected);
    }
    let _diff = bits.ue()?;
  }
  Err(DecodeError::Rejected)
}

fn skip_marking(bits: &mut Bits<'_>) -> Result<(), DecodeError> {
  for _ in 0..64 {
    let op = bits.ue()?;
    if op == 0 {
      return Ok(());
    }
    if op > 6 {
      return Err(DecodeError::Rejected);
    }
    if matches!(op, 1 | 2 | 3 | 4 | 6) {
      let _arg = bits.ue()?;
    }
    if op == 3 {
      let _arg = bits.ue()?;
    }
  }
  Err(DecodeError::Rejected)
}

fn default_weights() -> Weights {
  Weights {
    luma_log2: 0,
    chroma_log2: 0,
    luma_flag: [false; 2],
    chroma_flag: [false; 2],
    luma_weight: [[1; 32]; 2],
    luma_offset: [[0; 32]; 2],
    chroma_weight: [[[1; 2]; 32]; 2],
    chroma_offset: [[[0; 2]; 32]; 2],
  }
}

fn parse_weights(
  bits: &mut Bits<'_>,
  chroma: u32,
  ref_l0: u32,
  ref_l1: u32,
) -> Result<Weights, DecodeError> {
  let mut weights = default_weights();
  let luma_log2 = bits.ue()?;
  if luma_log2 > 7 {
    return Err(DecodeError::Rejected);
  }
  weights.luma_log2 = luma_log2 as u8;
  let luma_default = 1i16 << luma_log2;
  if chroma != 0 {
    let chroma_log2 = bits.ue()?;
    if chroma_log2 > 7 {
      return Err(DecodeError::Rejected);
    }
    weights.chroma_log2 = chroma_log2 as u8;
  }
  let chroma_default = 1i16 << weights.chroma_log2;
  for list in 0..2 {
    let count = if list == 0 { ref_l0 } else { ref_l1 };
    if count == 0 {
      continue;
    }
    weights.luma_weight[list] = [luma_default; 32];
    weights.chroma_weight[list] = [[chroma_default; 2]; 32];
    let mut luma_flag = false;
    let mut chroma_flag = false;
    for index in 0..count as usize {
      if bits.bit()? {
        luma_flag = true;
        weights.luma_weight[list][index] = i16_from(bits.se()?)?;
        weights.luma_offset[list][index] = i16_from(bits.se()?)?;
      }
      if chroma != 0 && bits.bit()? {
        chroma_flag = true;
        for plane in 0..2 {
          weights.chroma_weight[list][index][plane] = i16_from(bits.se()?)?;
          weights.chroma_offset[list][index][plane] = i16_from(bits.se()?)?;
        }
      }
    }
    weights.luma_flag[list] = luma_flag;
    weights.chroma_flag[list] = chroma_flag;
  }
  Ok(weights)
}

fn i16_from(value: i32) -> Result<i16, DecodeError> {
  i16::try_from(value).map_err(|_| DecodeError::Rejected)
}

//! VA-API H.264 decode.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use yuzuko_image::Raster;

use super::api::{
  Api, BufferList, ENTRY_VLD, INVALID_ID, IQ_MATRIX, PICTURE_PARAM, SLICE_DATA,
  SLICE_PARAM, Setup, SurfaceRead, YUV420, api, copy_surface, create_buffer,
  open_display, release_display, select_profile,
};
use super::session::{Kind, Session};
use crate::error::DecodeError;
use crate::video::color;

use super::types::{
  VaIqMatrixBufferH264, VaPictureH264, VaPictureParameterBufferH264,
  VaSliceParameterBufferH264,
};
use crate::video::h264::{self, Picture, Pps, Slice, Sps};

const H264_PROFILES: &[i32] = &[5, 6, 7, 13];
const SHORT_TERM: u32 = 0x08;
const LONG_TERM: u32 = 0x10;
const PICTURE_INVALID: u32 = 0x01;

pub fn supports_avc() -> bool {
  super::api::supports(H264_PROFILES)
}

#[derive(Clone)]
struct Reference {
  surface: u32,
  frame_num: u32,
  poc: i32,
  long_term: bool,
}

pub(super) struct AvcSession {
  display: *mut c_void,
  config: u32,
  context: u32,
  surfaces: Vec<u32>,
  fd: i32,
  sets: h264::Sets,
  coded_width: u32,
  coded_height: u32,
  origin_x: u32,
  origin_y: u32,
  visible_width: u32,
  visible_height: u32,
  refs: Vec<Reference>,
  prev_poc_msb: i32,
  prev_poc_lsb: u32,
  prev_poc_valid: bool,
}

unsafe impl Send for AvcSession {}

pub fn open_avc(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  let sets = h264::Sets::parse_avcc(description)?;
  let sps = sets.primary_sps()?;
  let (coded_width, coded_height) = sps.coded_size();
  let (origin_x, origin_y, visible_width, visible_height) = sps.visible_rect();
  if coded_width == 0
    || coded_height == 0
    || visible_width == 0
    || visible_height == 0
  {
    return Err(DecodeError::Rejected);
  }
  if width != 0
    && height != 0
    && (width, height) != (coded_width, coded_height)
    && (width, height) != (visible_width, visible_height)
  {
    return Err(DecodeError::Rejected);
  }
  let pool = (sps.num_ref_frames.max(1) + 1).min(17);
  let profile = sps.profile_idc;
  open_session(Opened {
    profile,
    coded_width,
    coded_height,
    origin_x,
    origin_y,
    visible_width,
    visible_height,
    pool,
    sets,
  })
  .map(|session| Session {
    kind: Kind::Avc(session),
  })
}

struct Opened {
  profile: u8,
  coded_width: u32,
  coded_height: u32,
  origin_x: u32,
  origin_y: u32,
  visible_width: u32,
  visible_height: u32,
  pool: u32,
  sets: h264::Sets,
}

impl AvcSession {
  pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Raster>, DecodeError> {
    let Some(api) = api() else {
      return Err(DecodeError::Unsupported);
    };
    let picture = h264::parse_access_unit(bytes, &mut self.sets)?;
    let leading = &picture.slices[0];
    if picture
      .slices
      .iter()
      .any(|slice| slice.field_pic || slice.frame_num != leading.frame_num)
    {
      return Err(DecodeError::Rejected);
    }
    let pps = self
      .sets
      .pps(leading.pps_id)
      .cloned()
      .ok_or(DecodeError::Rejected)?;
    let sps = self
      .sets
      .sps(pps.sps_id)
      .cloned()
      .ok_or(DecodeError::Rejected)?;
    if sps.coded_size() != (self.coded_width, self.coded_height) {
      return Err(DecodeError::Rejected);
    }
    let surface = self.free_surface()?;
    let counts = self.order_counts(leading, &sps);
    self.submit(api, surface, &sps, &pps, &picture, counts)?;
    let raster = self.read_surface(api, surface)?;
    self.note_reference(leading, &sps, surface, counts);
    Ok(vec![raster])
  }

  pub fn flush(&mut self) -> Result<Vec<Raster>, DecodeError> {
    Ok(Vec::new())
  }

  fn free_surface(&self) -> Result<u32, DecodeError> {
    self
      .surfaces
      .iter()
      .copied()
      .find(|surface| {
        self
          .refs
          .iter()
          .all(|reference| reference.surface != *surface)
      })
      .ok_or(DecodeError::Rejected)
  }

  fn order_counts(&self, slice: &Slice, sps: &Sps) -> (i32, i32, i32) {
    if sps.poc_type != 0 {
      let top = if slice.idr {
        0
      } else {
        i32::try_from(slice.frame_num)
          .unwrap_or(0)
          .saturating_mul(2)
      };
      return (top, top, 0);
    }
    let max_lsb = 1i32 << sps.log2_max_poc_lsb.min(30);
    let lsb = i32::try_from(slice.poc_lsb).unwrap_or(0);
    let msb = if slice.idr || !self.prev_poc_valid {
      0
    } else {
      let previous = i32::try_from(self.prev_poc_lsb).unwrap_or(0);
      if lsb < previous && previous - lsb >= max_lsb / 2 {
        self.prev_poc_msb.saturating_add(max_lsb)
      } else if lsb > previous && lsb - previous > max_lsb / 2 {
        self.prev_poc_msb.saturating_sub(max_lsb)
      } else {
        self.prev_poc_msb
      }
    };
    let top = msb.saturating_add(lsb);
    let bottom = top.saturating_add(slice.delta_bottom);
    (top, bottom, msb)
  }

  fn note_reference(
    &mut self,
    slice: &Slice,
    sps: &Sps,
    surface: u32,
    counts: (i32, i32, i32),
  ) {
    if slice.idr {
      self.refs.clear();
    }
    if slice.nal_ref_idc == 0 {
      return;
    }
    if sps.poc_type == 0 {
      self.prev_poc_msb = counts.2;
      self.prev_poc_lsb = slice.poc_lsb;
      self.prev_poc_valid = true;
    }
    if sps.num_ref_frames == 0 {
      return;
    }
    self.refs.push(Reference {
      surface,
      frame_num: slice.frame_num,
      poc: counts.0,
      long_term: slice.long_term,
    });
    while self.refs.len() > sps.num_ref_frames as usize {
      let index = self
        .refs
        .iter()
        .position(|reference| !reference.long_term)
        .unwrap_or(0);
      self.refs.remove(index);
    }
  }

  fn submit(
    &self,
    api: &Api,
    surface: u32,
    sps: &Sps,
    pps: &Pps,
    picture: &Picture,
    counts: (i32, i32, i32),
  ) -> Result<(), DecodeError> {
    let leading = &picture.slices[0];
    let mut param =
      picture_param(sps, pps, leading, surface, &self.refs, counts)?;
    let mut iq = iq_matrix(pps);
    let mut owned = BufferList::new(api, self.display);
    owned.push(create_buffer(
      api,
      self.display,
      self.context,
      PICTURE_PARAM,
      (&raw mut param).cast::<c_void>(),
      size_of::<VaPictureParameterBufferH264>(),
    )?);
    owned.push(create_buffer(
      api,
      self.display,
      self.context,
      IQ_MATRIX,
      (&raw mut iq).cast::<c_void>(),
      size_of::<VaIqMatrixBufferH264>(),
    )?);
    let mut params = Vec::with_capacity(picture.slices.len());
    for slice in &picture.slices {
      params.push(slice_param(slice, &self.refs, counts.0)?);
    }
    for (index, slice) in picture.slices.iter().enumerate() {
      owned.push(create_buffer(
        api,
        self.display,
        self.context,
        SLICE_PARAM,
        (&raw mut params[index]).cast::<c_void>(),
        size_of::<VaSliceParameterBufferH264>(),
      )?);
      owned.push(create_buffer(
        api,
        self.display,
        self.context,
        SLICE_DATA,
        slice.bytes.as_ptr().cast_mut().cast::<c_void>(),
        slice.bytes.len(),
      )?);
    }
    let status =
      unsafe { (api.begin_picture)(self.display, self.context, surface) };
    if status != 0 {
      return Err(DecodeError::Rejected);
    }
    let rendered = unsafe {
      (api.render_picture)(
        self.display,
        self.context,
        owned.ids.as_mut_ptr(),
        i32::try_from(owned.ids.len()).unwrap_or(i32::MAX),
      )
    };
    let ended = unsafe { (api.end_picture)(self.display, self.context) };
    if rendered != 0 || ended != 0 {
      Err(DecodeError::Rejected)
    } else {
      Ok(())
    }
  }

  fn read_surface(
    &self,
    api: &Api,
    surface: u32,
  ) -> Result<Raster, DecodeError> {
    copy_surface(
      api,
      self.display,
      surface,
      self.coded_width,
      self.coded_height,
      self.visible_rect(),
      SurfaceRead {
        yuv: yuzuko_image::Yuv::BT601_LIMITED,
        ten_bit: false,
      },
    )
  }

  fn visible_rect(&self) -> (u32, u32, u32, u32) {
    (
      self.origin_x,
      self.origin_y,
      self.visible_width,
      self.visible_height,
    )
  }
}

impl Drop for AvcSession {
  fn drop(&mut self) {
    let Some(api) = api() else {
      return;
    };
    release_display(
      api,
      self.display,
      self.fd,
      self.config,
      &mut self.surfaces,
      self.context,
    );
    self.display = null_mut();
    self.fd = -1;
  }
}

fn open_session(opened: Opened) -> Result<AvcSession, DecodeError> {
  let Opened {
    profile: profile_idc,
    coded_width,
    coded_height,
    origin_x,
    origin_y,
    visible_width,
    visible_height,
    pool,
    sets,
  } = opened;
  let Some(api) = api() else {
    return Err(DecodeError::Unsupported);
  };
  let Some((fd, display)) = open_display(api) else {
    return Err(DecodeError::Unsupported);
  };
  let mut setup = Setup {
    api,
    display,
    fd,
    config: INVALID_ID,
    surfaces: Vec::new(),
    context: INVALID_ID,
    release: true,
  };
  let Some(profile) = select_profile(api, display, profile_order(profile_idc))
  else {
    return Err(DecodeError::Unsupported);
  };
  let mut config = INVALID_ID;
  let status = unsafe {
    (api.create_config)(
      display,
      profile,
      ENTRY_VLD,
      std::ptr::null(),
      0,
      &mut config,
    )
  };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  setup.config = config;
  let mut surfaces = vec![0u32; pool as usize];
  let status = unsafe {
    (api.create_surfaces)(
      display,
      YUV420,
      coded_width,
      coded_height,
      surfaces.as_mut_ptr(),
      pool,
      null_mut(),
      0,
    )
  };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  setup.surfaces = surfaces;
  let mut context = INVALID_ID;
  let status = unsafe {
    (api.create_context)(
      display,
      config,
      i32::try_from(coded_width).unwrap_or(0),
      i32::try_from(coded_height).unwrap_or(0),
      0,
      setup.surfaces.as_mut_ptr(),
      i32::try_from(pool).unwrap_or(0),
      &mut context,
    )
  };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  setup.context = context;
  setup.release = false;
  Ok(AvcSession {
    display,
    config,
    context,
    surfaces: std::mem::take(&mut setup.surfaces),
    fd,
    sets,
    coded_width,
    coded_height,
    origin_x,
    origin_y,
    visible_width,
    visible_height,
    refs: Vec::new(),
    prev_poc_msb: 0,
    prev_poc_lsb: 0,
    prev_poc_valid: false,
  })
}

fn profile_order(profile_idc: u8) -> &'static [i32] {
  match profile_idc {
    66 | 44 => &[13, 5, 6, 7],
    77 => &[6, 7, 13, 5],
    _ => &[7, 6, 13, 5],
  }
}

fn picture_param(
  sps: &Sps,
  pps: &Pps,
  slice: &Slice,
  surface: u32,
  refs: &[Reference],
  counts: (i32, i32, i32),
) -> Result<VaPictureParameterBufferH264, DecodeError> {
  let mut param: VaPictureParameterBufferH264 = unsafe { std::mem::zeroed() };
  param.curr_pic = VaPictureH264 {
    picture_id: surface,
    frame_idx: slice.frame_num,
    flags: if slice.nal_ref_idc == 0 {
      0
    } else if slice.long_term {
      LONG_TERM
    } else {
      SHORT_TERM
    },
    top_field_order_cnt: counts.0,
    bottom_field_order_cnt: counts.1,
    reserved: [0; 4],
  };
  param.reference_frames = [invalid_picture(); 16];
  for (index, reference) in refs.iter().take(16).enumerate() {
    param.reference_frames[index] = referenced(reference);
  }
  param.picture_width_in_mbs_minus1 =
    u16::try_from(sps.mb_width - 1).map_err(|_| DecodeError::Rejected)?;
  param.picture_height_in_mbs_minus1 =
    u16::try_from(sps.mb_height - 1).map_err(|_| DecodeError::Rejected)?;
  param.num_ref_frames =
    u8::try_from(sps.num_ref_frames).map_err(|_| DecodeError::Rejected)?;
  param.seq_fields = seq_fields(sps);
  param.pic_init_qp_minus26 = narrow_i8(pps.init_qp_minus26)?;
  param.pic_init_qs_minus26 = narrow_i8(pps.init_qs_minus26)?;
  param.chroma_qp_index_offset = narrow_i8(pps.chroma_qp_index_offset)?;
  param.second_chroma_qp_index_offset =
    narrow_i8(pps.second_chroma_qp_index_offset)?;
  param.pic_fields = pic_fields(pps, slice.nal_ref_idc != 0);
  param.frame_num =
    u16::try_from(slice.frame_num).map_err(|_| DecodeError::Rejected)?;
  Ok(param)
}

fn narrow_i8(value: i32) -> Result<i8, DecodeError> {
  i8::try_from(value).map_err(|_| DecodeError::Rejected)
}

fn iq_matrix(pps: &Pps) -> VaIqMatrixBufferH264 {
  let mut matrix: VaIqMatrixBufferH264 = unsafe { std::mem::zeroed() };
  matrix.scaling_list_4x4 = pps.matrix4;
  matrix.scaling_list_8x8 = [pps.matrix8[0], pps.matrix8[3]];
  matrix
}

fn slice_param(
  slice: &Slice,
  refs: &[Reference],
  current_poc: i32,
) -> Result<VaSliceParameterBufferH264, DecodeError> {
  let mut param: VaSliceParameterBufferH264 = unsafe { std::mem::zeroed() };
  param.slice_data_size =
    u32::try_from(slice.bytes.len()).map_err(|_| DecodeError::Rejected)?;
  param.slice_data_flag = 0;
  param.slice_data_bit_offset = slice.header_bits;
  param.first_mb_in_slice =
    u16::try_from(slice.first_mb).map_err(|_| DecodeError::Rejected)?;
  param.slice_type = slice.slice_type;
  param.direct_spatial_mv_pred_flag = slice.direct_spatial;
  param.num_ref_idx_l0_active_minus1 = minus_one(slice.ref_l0)?;
  param.num_ref_idx_l1_active_minus1 = minus_one(slice.ref_l1)?;
  param.cabac_init_idc = slice.cabac_init_idc;
  param.slice_qp_delta =
    i8::try_from(slice.qp_delta).map_err(|_| DecodeError::Rejected)?;
  param.disable_deblocking_filter_idc = slice.disable_deblocking;
  param.slice_alpha_c0_offset_div2 =
    i8::try_from(slice.alpha).map_err(|_| DecodeError::Rejected)?;
  param.slice_beta_offset_div2 =
    i8::try_from(slice.beta).map_err(|_| DecodeError::Rejected)?;
  param.ref_pic_list0 = [invalid_picture(); 32];
  param.ref_pic_list1 = [invalid_picture(); 32];
  if slice.slice_type != 2 && slice.slice_type != 4 {
    for (index, reference) in
      ref_list(refs, current_poc).into_iter().enumerate()
    {
      if index >= 32 {
        break;
      }
      param.ref_pic_list0[index] = referenced(&reference);
    }
  }
  param.luma_log2_weight_denom = slice.weights.luma_log2;
  param.chroma_log2_weight_denom = slice.weights.chroma_log2;
  param.luma_weight_l0_flag = u8::from(slice.weights.luma_flag[0]);
  param.chroma_weight_l0_flag = u8::from(slice.weights.chroma_flag[0]);
  param.luma_weight_l1_flag = u8::from(slice.weights.luma_flag[1]);
  param.chroma_weight_l1_flag = u8::from(slice.weights.chroma_flag[1]);
  param.luma_weight_l0 = slice.weights.luma_weight[0];
  param.luma_offset_l0 = slice.weights.luma_offset[0];
  param.chroma_weight_l0 = slice.weights.chroma_weight[0];
  param.chroma_offset_l0 = slice.weights.chroma_offset[0];
  param.luma_weight_l1 = slice.weights.luma_weight[1];
  param.luma_offset_l1 = slice.weights.luma_offset[1];
  param.chroma_weight_l1 = slice.weights.chroma_weight[1];
  param.chroma_offset_l1 = slice.weights.chroma_offset[1];
  Ok(param)
}

fn minus_one(count: u32) -> Result<u8, DecodeError> {
  if count == 0 {
    Ok(0)
  } else {
    u8::try_from(count - 1).map_err(|_| DecodeError::Rejected)
  }
}

fn ref_list(refs: &[Reference], current_poc: i32) -> Vec<Reference> {
  let mut list: Vec<Reference> = refs
    .iter()
    .filter(|reference| !reference.long_term && reference.poc < current_poc)
    .cloned()
    .collect();
  list.sort_by_key(|reference| std::cmp::Reverse(reference.poc));
  let mut later: Vec<Reference> = refs
    .iter()
    .filter(|reference| !reference.long_term && reference.poc >= current_poc)
    .cloned()
    .collect();
  later.sort_by_key(|reference| reference.poc);
  list.extend(later);
  let mut long_term: Vec<Reference> = refs
    .iter()
    .filter(|reference| reference.long_term)
    .cloned()
    .collect();
  long_term.sort_by_key(|reference| reference.frame_num);
  list.extend(long_term);
  list
}

fn referenced(reference: &Reference) -> VaPictureH264 {
  VaPictureH264 {
    picture_id: reference.surface,
    frame_idx: reference.frame_num,
    flags: if reference.long_term {
      LONG_TERM
    } else {
      SHORT_TERM
    },
    top_field_order_cnt: reference.poc,
    bottom_field_order_cnt: reference.poc,
    reserved: [0; 4],
  }
}

fn invalid_picture() -> VaPictureH264 {
  VaPictureH264 {
    picture_id: INVALID_ID,
    frame_idx: 0,
    flags: PICTURE_INVALID,
    top_field_order_cnt: 0,
    bottom_field_order_cnt: 0,
    reserved: [0; 4],
  }
}

fn seq_fields(sps: &Sps) -> u32 {
  let mut value = sps.chroma_format_idc & 0x3;
  if sps.gaps_in_frame_num_allowed {
    value |= 1 << 3;
  }
  if sps.frame_mbs_only {
    value |= 1 << 4;
  }
  if sps.mb_aff {
    value |= 1 << 5;
  }
  if sps.direct_8x8 {
    value |= 1 << 6;
  }
  if sps.level_idc >= 31 {
    value |= 1 << 7;
  }
  value |= (sps.log2_max_frame_num - 4) << 8;
  value |= (sps.poc_type & 0x3) << 12;
  value |= sps.log2_max_poc_lsb.saturating_sub(4) << 14;
  if sps.delta_pic_order_always_zero {
    value |= 1 << 18;
  }
  value
}

fn pic_fields(pps: &Pps, reference: bool) -> u32 {
  let mut value = 0u32;
  if pps.cabac {
    value |= 1;
  }
  if pps.weighted_pred {
    value |= 1 << 1;
  }
  value |= (pps.weighted_bipred_idc & 0x3) << 2;
  if pps.transform_8x8 {
    value |= 1 << 4;
  }
  if pps.constrained_intra {
    value |= 1 << 6;
  }
  if pps.pic_order_present {
    value |= 1 << 7;
  }
  if pps.deblocking {
    value |= 1 << 8;
  }
  if pps.redundant_pic_cnt {
    value |= 1 << 9;
  }
  if reference {
    value |= 1 << 10;
  }
  value
}

//! VA-API VP9 decode. Profile 0 is 8-bit 4:2:0. Profile 2 is 10-bit.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;

use yuzuko_image::Raster;

use super::api::{
  Api, BufferList, ENTRY_VLD, INVALID_ID, PICTURE_PARAM, SLICE_DATA,
  SLICE_PARAM, Setup, SurfaceRead, YUV420, YUV420_10, api, copy_surface,
  create_buffer, open_display, release_display, select_profile,
};
use super::session::{Kind, Session};
use crate::error::DecodeError;

use crate::video::color;

/// `VAProfileVP9Profile0`.
const VP9_PROFILE0: i32 = 19;
/// `VAProfileVP9Profile2`. 10-bit 4:2:0.
const VP9_PROFILE2: i32 = 21;
const VP9_SURFACES: u32 = 9;

pub fn supports_vp9() -> bool {
  super::api::supports(&[VP9_PROFILE0, VP9_PROFILE2])
}

pub fn open_vp9(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if description.is_empty() || width == 0 || height == 0 {
    return Err(DecodeError::Unsupported);
  }
  let Some((vp9_profile, bit_depth)) =
    crate::video::vp9::hardware_record(description)
  else {
    return Err(DecodeError::Unsupported);
  };
  let (profile_id, ten_bit, rt_format) = match (vp9_profile, bit_depth) {
    (0, 8) => (VP9_PROFILE0, false, YUV420),
    (2, 10) => (VP9_PROFILE2, true, YUV420_10),
    _ => return Err(DecodeError::Unsupported),
  };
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
  let Some(profile) = select_profile(api, display, &[profile_id]) else {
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
  let mut surfaces = vec![0u32; VP9_SURFACES as usize];
  let status = unsafe {
    (api.create_surfaces)(
      display,
      rt_format,
      width,
      height,
      surfaces.as_mut_ptr(),
      VP9_SURFACES,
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
      i32::try_from(width).unwrap_or(0),
      i32::try_from(height).unwrap_or(0),
      0,
      setup.surfaces.as_mut_ptr(),
      i32::try_from(VP9_SURFACES).unwrap_or(0),
      &mut context,
    )
  };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  setup.context = context;
  setup.release = false;
  Ok(Session {
    kind: Kind::Vp9(Vp9Session {
      display,
      config,
      context,
      surfaces: std::mem::take(&mut setup.surfaces),
      fd,
      coded_width: width,
      coded_height: height,
      refs: std::array::from_fn(|_| None),
      sequence: super::vp9_param::Sequence {
        profile: u32::from(vp9_profile),
        bit_depth: u32::from(bit_depth),
        ..super::vp9_param::Sequence::default()
      },
      ten_bit,
    }),
  })
}

struct Vp9Ref {
  surface: u32,
  width: u32,
  height: u32,
}

pub(super) struct Vp9Session {
  display: *mut c_void,
  config: u32,
  context: u32,
  surfaces: Vec<u32>,
  fd: i32,
  coded_width: u32,
  coded_height: u32,
  refs: [Option<Vp9Ref>; 8],
  sequence: super::vp9_param::Sequence,
  ten_bit: bool,
}

unsafe impl Send for Vp9Session {}

impl Vp9Session {
  pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Raster>, DecodeError> {
    let Some(api) = api() else {
      return Err(DecodeError::Unsupported);
    };
    let mut rasters = Vec::new();
    for frame in super::vp9_param::split(bytes)? {
      rasters.extend(self.one(api, frame)?);
    }
    Ok(rasters)
  }

  pub fn flush(&mut self) -> Result<Vec<Raster>, DecodeError> {
    Ok(Vec::new())
  }

  fn one(
    &mut self,
    api: &Api,
    frame: &[u8],
  ) -> Result<Vec<Raster>, DecodeError> {
    let view = super::vp9_param::Refs {
      surfaces: std::array::from_fn(|index| {
        self.refs[index]
          .as_ref()
          .map(|reference| reference.surface)
          .unwrap_or(INVALID_ID)
      }),
      dims: std::array::from_fn(|index| {
        self.refs[index]
          .as_ref()
          .map(|reference| (reference.width, reference.height))
          .unwrap_or((0, 0))
      }),
    };
    match super::vp9_param::action(frame, &view, &self.sequence)? {
      super::vp9_param::Action::Show { slot } => {
        let reference =
          self.refs[slot].as_ref().ok_or(DecodeError::Rejected)?;
        Ok(vec![self.read(
          api,
          reference.surface,
          reference.width,
          reference.height,
          self.sequence.yuv,
        )?])
      }
      super::vp9_param::Action::Submit(mut step) => {
        if step.width > self.coded_width || step.height > self.coded_height {
          return Err(DecodeError::Rejected);
        }
        let surface = self.free_surface()?;
        self.render(api, surface, &mut step.picture, &mut step.slice, frame)?;
        let refresh = step.refresh;
        let width = step.width;
        let height = step.height;
        self.sequence = step.next;
        for (index, slot) in self.refs.iter_mut().enumerate() {
          if refresh & (1 << index) != 0 {
            *slot = Some(Vp9Ref {
              surface,
              width,
              height,
            });
          }
        }
        if !step.show {
          return Ok(Vec::new());
        }
        Ok(vec![self.read(api, surface, width, height, step.yuv)?])
      }
    }
  }

  fn free_surface(&self) -> Result<u32, DecodeError> {
    self
      .surfaces
      .iter()
      .copied()
      .find(|surface| {
        self.refs.iter().all(|slot| {
          slot
            .as_ref()
            .is_none_or(|reference| reference.surface != *surface)
        })
      })
      .ok_or(DecodeError::Rejected)
  }

  fn render(
    &self,
    api: &Api,
    surface: u32,
    picture: &mut super::types::VaDecPictureParameterBufferVP9,
    slice: &mut super::types::VaSliceParameterBufferVP9,
    frame: &[u8],
  ) -> Result<(), DecodeError> {
    let mut owned = BufferList::new(api, self.display);
    owned.push(create_buffer(
      api,
      self.display,
      self.context,
      PICTURE_PARAM,
      (&raw mut *picture).cast::<c_void>(),
      size_of::<super::types::VaDecPictureParameterBufferVP9>(),
    )?);
    owned.push(create_buffer(
      api,
      self.display,
      self.context,
      SLICE_PARAM,
      (&raw mut *slice).cast::<c_void>(),
      size_of::<super::types::VaSliceParameterBufferVP9>(),
    )?);
    owned.push(create_buffer(
      api,
      self.display,
      self.context,
      SLICE_DATA,
      frame.as_ptr().cast_mut().cast::<c_void>(),
      frame.len(),
    )?);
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

  fn read(
    &self,
    api: &Api,
    surface: u32,
    width: u32,
    height: u32,
    yuv: yuzuko_image::Yuv,
  ) -> Result<Raster, DecodeError> {
    copy_surface(
      api,
      self.display,
      surface,
      self.coded_width,
      self.coded_height,
      (0, 0, width, height),
      SurfaceRead {
        yuv,
        ten_bit: self.ten_bit,
      },
    )
  }
}

impl Drop for Vp9Session {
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

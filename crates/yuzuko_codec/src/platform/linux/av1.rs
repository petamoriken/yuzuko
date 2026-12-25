//! VA-API AV1 decode. Profile 0 at 8-bit or 10-bit 4:2:0.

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

use super::types::{VaDecPictureParameterBufferAV1, VaSliceParameterBufferAV1};

const AV1_PROFILE0: i32 = 32;
const AV1_SURFACES: u32 = 10;

pub fn supports_av1() -> bool {
  super::api::supports(&[AV1_PROFILE0])
}

pub fn open_av1(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if width == 0 || height == 0 {
    return Err(DecodeError::Unsupported);
  }
  let obus = crate::video::av1::config_obus(description)
    .ok_or(DecodeError::Unsupported)?;
  if obus.is_empty() {
    return Err(DecodeError::Unsupported);
  }
  let depth = crate::video::av1::hardware_bit_depth(description)
    .ok_or(DecodeError::Unsupported)?;
  let mut stream = crate::video::av1_obu::Stream::new();
  if !stream.push(obus)?.is_empty() {
    return Err(DecodeError::Unsupported);
  }
  let acceptable = stream.sequence().is_some_and(|sequence| {
    sequence.hardware_profile()
      && sequence.bit_depth == depth
      && sequence.max_width == width
      && sequence.max_height == height
  });
  if !acceptable {
    return Err(DecodeError::Unsupported);
  }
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
  let Some(profile) = select_profile(api, display, &[AV1_PROFILE0]) else {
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
  let mut surfaces = vec![0u32; AV1_SURFACES as usize];
  let rt_format = if depth == 10 { YUV420_10 } else { YUV420 };
  let status = unsafe {
    (api.create_surfaces)(
      display,
      rt_format,
      width,
      height,
      surfaces.as_mut_ptr(),
      AV1_SURFACES,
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
      i32::try_from(AV1_SURFACES).unwrap_or(0),
      &mut context,
    )
  };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  setup.context = context;
  setup.release = false;
  Ok(Session {
    kind: Kind::Av1(Av1Session {
      display,
      config,
      context,
      surfaces: std::mem::take(&mut setup.surfaces),
      fd,
      stream,
      coded_width: width,
      coded_height: height,
      refs: [None; 8],
      ten_bit: depth == 10,
    }),
  })
}

pub(super) struct Av1Session {
  display: *mut c_void,
  config: u32,
  context: u32,
  surfaces: Vec<u32>,
  fd: i32,
  stream: crate::video::av1_obu::Stream,
  coded_width: u32,
  coded_height: u32,
  refs: [Option<u32>; 8],
  ten_bit: bool,
}

unsafe impl Send for Av1Session {}

impl Av1Session {
  pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Raster>, DecodeError> {
    if bytes.is_empty() {
      return Err(DecodeError::Rejected);
    }
    let Some(api) = api() else {
      return Err(DecodeError::Unsupported);
    };
    let pictures = self.stream.push(bytes)?;
    let mut rasters = Vec::new();
    for picture in pictures {
      match picture {
        crate::video::av1_obu::Picture::ShowExisting { slot } => {
          let surface = self
            .refs
            .get(slot)
            .copied()
            .flatten()
            .ok_or(DecodeError::Rejected)?;
          rasters.push(self.read(api, surface)?);
        }
        crate::video::av1_obu::Picture::Frame(frame) => {
          let (recon, output) = self.submit(api, &frame)?;
          self.note(&frame, recon);
          if let Some(surface) = output {
            rasters.push(self.read(api, surface)?);
          }
        }
      }
    }
    Ok(rasters)
  }

  pub fn flush(&mut self) -> Result<Vec<Raster>, DecodeError> {
    Ok(Vec::new())
  }

  fn submit(
    &self,
    api: &Api,
    frame: &crate::video::av1_obu::Frame,
  ) -> Result<(u32, Option<u32>), DecodeError> {
    let (recon, display) = self.alloc(frame.apply_grain)?;
    let sequence = self
      .stream
      .sequence()
      .cloned()
      .ok_or(DecodeError::Rejected)?;
    let mut packed = super::av1_param::prepare(
      &sequence,
      frame,
      self.coded_width,
      self.coded_height,
      recon,
      display,
      &self.refs,
    )?;
    self.render(api, recon, &mut packed.picture, &mut packed.slices, frame)?;
    let output = if frame.show {
      Some(if frame.apply_grain { display } else { recon })
    } else {
      None
    };
    Ok((recon, output))
  }

  fn alloc(&self, grain: bool) -> Result<(u32, u32), DecodeError> {
    let recon = self.free_surface()?;
    if !grain {
      return Ok((recon, recon));
    }
    let display = self
      .surfaces
      .iter()
      .copied()
      .find(|surface| {
        *surface != recon
          && self.refs.iter().all(|slot| *slot != Some(*surface))
      })
      .ok_or(DecodeError::Rejected)?;
    Ok((recon, display))
  }

  fn free_surface(&self) -> Result<u32, DecodeError> {
    self
      .surfaces
      .iter()
      .copied()
      .find(|surface| self.refs.iter().all(|slot| *slot != Some(*surface)))
      .ok_or(DecodeError::Rejected)
  }

  fn note(&mut self, frame: &crate::video::av1_obu::Frame, recon: u32) {
    for (index, slot) in self.refs.iter_mut().enumerate() {
      if frame.refresh_flags & (1 << index) != 0 {
        *slot = Some(recon);
      }
    }
  }

  fn render(
    &self,
    api: &Api,
    recon: u32,
    picture: &mut VaDecPictureParameterBufferAV1,
    slices: &mut [VaSliceParameterBufferAV1],
    frame: &crate::video::av1_obu::Frame,
  ) -> Result<(), DecodeError> {
    if slices.len() != frame.tiles.len() {
      return Err(DecodeError::Rejected);
    }
    let mut owned = BufferList::new(api, self.display);
    owned.push(create_buffer(
      api,
      self.display,
      self.context,
      PICTURE_PARAM,
      (&raw mut *picture).cast::<c_void>(),
      size_of::<VaDecPictureParameterBufferAV1>(),
    )?);
    for (index, slice) in slices.iter_mut().enumerate() {
      owned.push(create_buffer(
        api,
        self.display,
        self.context,
        SLICE_PARAM,
        (&raw mut *slice).cast::<c_void>(),
        size_of::<VaSliceParameterBufferAV1>(),
      )?);
      let bytes = &frame.tiles[index].bytes;
      owned.push(create_buffer(
        api,
        self.display,
        self.context,
        SLICE_DATA,
        bytes.as_ptr().cast_mut().cast::<c_void>(),
        bytes.len(),
      )?);
    }
    let status =
      unsafe { (api.begin_picture)(self.display, self.context, recon) };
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

  fn read(&self, api: &Api, surface: u32) -> Result<Raster, DecodeError> {
    let yuv = self.stream.sequence().map_or(
      yuzuko_image::Yuv::BT709_LIMITED,
      |sequence| {
        yuzuko_image::Yuv::from_cicp(sequence.matrix, sequence.full_range)
      },
    );
    copy_surface(
      api,
      self.display,
      surface,
      self.coded_width,
      self.coded_height,
      (0, 0, self.coded_width, self.coded_height),
      SurfaceRead {
        yuv,
        ten_bit: self.ten_bit,
      },
    )
  }
}

impl Drop for Av1Session {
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

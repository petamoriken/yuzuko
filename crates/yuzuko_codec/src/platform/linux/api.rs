//! VA-API display, buffers, and picture readback.

use std::ffi::c_void;
use std::fs::OpenOptions;
use std::os::fd::IntoRawFd;
use std::ptr::null_mut;
use std::sync::OnceLock;

use libloading::Library;

use yuzuko_image::{ColorSpace, Raster};

use super::types::{VaImage, VaImageFormat};
use crate::error::DecodeError;
use crate::video::color::{self, I420};

pub(super) const ENTRY_VLD: i32 = 1;
pub(super) const YUV420: u32 = 1;
/// `VA_RT_FORMAT_YUV420_10BPP`.
pub(super) const YUV420_10: u32 = 0x100;
pub(super) const INVALID_ID: u32 = u32::MAX;
pub(super) const PICTURE_PARAM: i32 = 0;
pub(super) const IQ_MATRIX: i32 = 1;
pub(super) const SLICE_PARAM: i32 = 4;
pub(super) const SLICE_DATA: i32 = 5;
const NV12: u32 = 0x3231_564E;
/// `VA_FOURCC_P010`.
const P010: u32 = 0x3031_3050;
const NV21: u32 = 0x3132_564E;
const I420: u32 = 0x3032_3449;
const YV12: u32 = 0x3231_5659;

pub(super) struct Api {
  pub(super) _lib: Library,
  pub(super) _drm: Library,
  pub(super) get_display: unsafe extern "C" fn(i32) -> *mut c_void,
  pub(super) initialize:
    unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32,
  pub(super) terminate: unsafe extern "C" fn(*mut c_void) -> i32,
  pub(super) max_profiles: unsafe extern "C" fn(*mut c_void) -> i32,
  pub(super) query_profiles:
    unsafe extern "C" fn(*mut c_void, *mut i32, *mut i32) -> i32,
  pub(super) create_config: unsafe extern "C" fn(
    *mut c_void,
    i32,
    i32,
    *const c_void,
    i32,
    *mut u32,
  ) -> i32,
  pub(super) destroy_config: unsafe extern "C" fn(*mut c_void, u32) -> i32,
  pub(super) create_context: unsafe extern "C" fn(
    *mut c_void,
    u32,
    i32,
    i32,
    i32,
    *mut u32,
    i32,
    *mut u32,
  ) -> i32,
  pub(super) destroy_context: unsafe extern "C" fn(*mut c_void, u32) -> i32,
  pub(super) create_surfaces: unsafe extern "C" fn(
    *mut c_void,
    u32,
    u32,
    u32,
    *mut u32,
    u32,
    *mut c_void,
    u32,
  ) -> i32,
  pub(super) destroy_surfaces:
    unsafe extern "C" fn(*mut c_void, *mut u32, i32) -> i32,
  pub(super) create_buffer: unsafe extern "C" fn(
    *mut c_void,
    u32,
    i32,
    u32,
    u32,
    *mut c_void,
    *mut u32,
  ) -> i32,
  pub(super) destroy_buffer: unsafe extern "C" fn(*mut c_void, u32) -> i32,
  pub(super) begin_picture: unsafe extern "C" fn(*mut c_void, u32, u32) -> i32,
  pub(super) render_picture:
    unsafe extern "C" fn(*mut c_void, u32, *mut u32, i32) -> i32,
  pub(super) end_picture: unsafe extern "C" fn(*mut c_void, u32) -> i32,
  pub(super) sync_surface: unsafe extern "C" fn(*mut c_void, u32) -> i32,
  pub(super) derive_image:
    unsafe extern "C" fn(*mut c_void, u32, *mut VaImage) -> i32,
  pub(super) create_image: unsafe extern "C" fn(
    *mut c_void,
    *mut VaImageFormat,
    i32,
    i32,
    *mut VaImage,
  ) -> i32,
  pub(super) get_image:
    unsafe extern "C" fn(*mut c_void, u32, i32, i32, u32, u32, u32) -> i32,
  pub(super) destroy_image: unsafe extern "C" fn(*mut c_void, u32) -> i32,
  pub(super) map_buffer:
    unsafe extern "C" fn(*mut c_void, u32, *mut *mut c_void) -> i32,
  pub(super) unmap_buffer: unsafe extern "C" fn(*mut c_void, u32) -> i32,
}

unsafe impl Send for Api {}
unsafe impl Sync for Api {}

pub(super) struct BufferList<'a> {
  api: &'a Api,
  display: *mut c_void,
  pub(super) ids: Vec<u32>,
}

impl<'a> BufferList<'a> {
  pub(super) fn new(api: &'a Api, display: *mut c_void) -> Self {
    Self {
      api,
      display,
      ids: Vec::new(),
    }
  }

  pub(super) fn push(&mut self, id: u32) {
    self.ids.push(id);
  }
}

impl Drop for BufferList<'_> {
  fn drop(&mut self) {
    for id in self.ids.drain(..) {
      unsafe { (self.api.destroy_buffer)(self.display, id) };
    }
  }
}

pub(super) struct Setup<'a> {
  pub(super) api: &'a Api,
  pub(super) display: *mut c_void,
  pub(super) fd: i32,
  pub(super) config: u32,
  pub(super) surfaces: Vec<u32>,
  pub(super) context: u32,
  pub(super) release: bool,
}

impl Drop for Setup<'_> {
  fn drop(&mut self) {
    if !self.release {
      return;
    }
    release_display(
      self.api,
      self.display,
      self.fd,
      self.config,
      &mut self.surfaces,
      self.context,
    );
  }
}

pub(super) fn release_display(
  api: &Api,
  display: *mut c_void,
  fd: i32,
  config: u32,
  surfaces: &mut Vec<u32>,
  context: u32,
) {
  unsafe {
    if context != INVALID_ID {
      (api.destroy_context)(display, context);
    }
    if !surfaces.is_empty() {
      (api.destroy_surfaces)(
        display,
        surfaces.as_mut_ptr(),
        i32::try_from(surfaces.len()).unwrap_or(0),
      );
      surfaces.clear();
    }
    if config != INVALID_ID {
      (api.destroy_config)(display, config);
    }
    if !display.is_null() {
      (api.terminate)(display);
    }
    if fd >= 0 {
      close(fd);
    }
  }
}

pub(super) fn create_buffer(
  api: &Api,
  display: *mut c_void,
  context: u32,
  kind: i32,
  data: *mut c_void,
  len: usize,
) -> Result<u32, DecodeError> {
  let size = u32::try_from(len).map_err(|_| DecodeError::Rejected)?;
  let mut id = INVALID_ID;
  let status = unsafe {
    (api.create_buffer)(display, context, kind, size, 1, data, &mut id)
  };
  if status != 0 || id == INVALID_ID {
    Err(DecodeError::Rejected)
  } else {
    Ok(id)
  }
}

pub(super) struct SurfaceRead {
  pub(super) yuv: yuzuko_image::Yuv,
  pub(super) ten_bit: bool,
}

pub(super) fn copy_surface(
  api: &Api,
  display: *mut c_void,
  surface: u32,
  coded_width: u32,
  coded_height: u32,
  visible: (u32, u32, u32, u32),
  read: SurfaceRead,
) -> Result<Raster, DecodeError> {
  let status = unsafe { (api.sync_surface)(display, surface) };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  let mut image = zero_image();
  let derived = unsafe { (api.derive_image)(display, surface, &mut image) };
  if derived == 0 {
    let raster = map_image(api, display, &image, visible, read);
    unsafe { (api.destroy_image)(display, image.image_id) };
    return raster;
  }
  let mut format = if read.ten_bit {
    VaImageFormat {
      fourcc: P010,
      byte_order: 1,
      bits_per_pixel: 24,
      depth: 0,
      red_mask: 0,
      green_mask: 0,
      blue_mask: 0,
      alpha_mask: 0,
      reserved: [0; 4],
    }
  } else {
    VaImageFormat {
      fourcc: NV12,
      byte_order: 1,
      bits_per_pixel: 12,
      depth: 0,
      red_mask: 0,
      green_mask: 0,
      blue_mask: 0,
      alpha_mask: 0,
      reserved: [0; 4],
    }
  };
  let status = unsafe {
    (api.create_image)(
      display,
      &mut format,
      i32::try_from(coded_width).unwrap_or(0),
      i32::try_from(coded_height).unwrap_or(0),
      &mut image,
    )
  };
  if status != 0 {
    return Err(DecodeError::Rejected);
  }
  let copied = unsafe {
    (api.get_image)(
      display,
      surface,
      0,
      0,
      coded_width,
      coded_height,
      image.image_id,
    )
  };
  let raster = if copied == 0 {
    map_image(api, display, &image, visible, read)
  } else {
    Err(DecodeError::Rejected)
  };
  unsafe { (api.destroy_image)(display, image.image_id) };
  raster
}

pub(super) fn map_image(
  api: &Api,
  display: *mut c_void,
  image: &VaImage,
  visible: (u32, u32, u32, u32),
  read: SurfaceRead,
) -> Result<Raster, DecodeError> {
  if image.data_size == 0 {
    return Err(DecodeError::Rejected);
  }
  let mut pointer = null_mut();
  let status = unsafe { (api.map_buffer)(display, image.buf, &mut pointer) };
  if status != 0 || pointer.is_null() {
    return Err(DecodeError::Rejected);
  }
  let bytes = unsafe {
    std::slice::from_raw_parts(pointer.cast::<u8>(), image.data_size as usize)
  };
  let raster = image_rgba(image, bytes, visible, read);
  unsafe { (api.unmap_buffer)(display, image.buf) };
  let rgba = raster.ok_or(DecodeError::Rejected)?;
  Raster::from_rgba8(visible.2, visible.3, ColorSpace::Srgb, &rgba)
    .map_err(|_| DecodeError::Rejected)
}

pub(super) fn image_rgba(
  image: &VaImage,
  bytes: &[u8],
  visible: (u32, u32, u32, u32),
  read: SurfaceRead,
) -> Option<Vec<u8>> {
  let width = usize::from(image.width);
  let height = usize::from(image.height);
  if width == 0 || height == 0 {
    return None;
  }
  let full = match image.format.fourcc {
    NV12 => nv_plane(bytes, image, width, height, false, read.yuv),
    NV21 => nv_plane(bytes, image, width, height, true, read.yuv),
    I420 => yuv_planes(bytes, image, width, height, false, read.yuv),
    YV12 => yuv_planes(bytes, image, width, height, true, read.yuv),
    P010 if read.ten_bit => p010_plane(bytes, image, width, height, read.yuv),
    _ => None,
  }?;
  crop_rect(
    &full,
    width,
    height,
    visible.0 as usize,
    visible.1 as usize,
    visible.2 as usize,
    visible.3 as usize,
  )
}

pub(super) fn nv_plane(
  bytes: &[u8],
  image: &VaImage,
  width: usize,
  height: usize,
  swap: bool,
  yuv: yuzuko_image::Yuv,
) -> Option<Vec<u8>> {
  let y_stride = image.pitches[0] as usize;
  let y = bytes.get(image.offsets[0] as usize..)?;
  let (uv, uv_stride) = if image.num_planes >= 2 {
    (
      bytes.get(image.offsets[1] as usize..)?,
      image.pitches[1] as usize,
    )
  } else {
    let offset = y_stride.checked_mul(height)?;
    (bytes.get(offset..)?, y_stride)
  };
  if swap {
    let swapped = swap_chroma(uv);
    color::nv12_to_rgba(y, &swapped, y_stride, uv_stride, width, height, yuv)
  } else {
    color::nv12_to_rgba(y, uv, y_stride, uv_stride, width, height, yuv)
  }
}

pub(super) fn p010_plane(
  bytes: &[u8],
  image: &VaImage,
  width: usize,
  height: usize,
  yuv: yuzuko_image::Yuv,
) -> Option<Vec<u8>> {
  let y_stride = image.pitches[0] as usize;
  let y = bytes.get(image.offsets[0] as usize..)?;
  let (uv, uv_stride) = if image.num_planes >= 2 {
    (
      bytes.get(image.offsets[1] as usize..)?,
      image.pitches[1] as usize,
    )
  } else {
    let offset = y_stride.checked_mul(height)?;
    (bytes.get(offset..)?, y_stride)
  };
  color::p010_to_rgba(y, uv, y_stride, uv_stride, width, height, yuv)
}

pub(super) fn swap_chroma(uv: &[u8]) -> Vec<u8> {
  let mut swapped = uv.to_vec();
  for pair in swapped.as_chunks_mut::<2>().0 {
    pair.swap(0, 1);
  }
  swapped
}

pub(super) fn yuv_planes(
  bytes: &[u8],
  image: &VaImage,
  width: usize,
  height: usize,
  swap: bool,
  yuv: yuzuko_image::Yuv,
) -> Option<Vec<u8>> {
  let y = bytes.get(image.offsets[0] as usize..)?;
  let u = bytes.get(image.offsets[1] as usize..)?;
  let v = bytes.get(image.offsets[2] as usize..)?;
  let (u, v) = if swap { (v, u) } else { (u, v) };
  color::i420_to_rgba(
    I420 {
      y,
      u,
      v,
      y_stride: image.pitches[0] as usize,
      u_stride: image.pitches[1] as usize,
      v_stride: image.pitches[2] as usize,
    },
    width,
    height,
    yuv,
  )
}

pub(super) fn crop_rect(
  rgba: &[u8],
  width: usize,
  height: usize,
  origin_x: usize,
  origin_y: usize,
  visible_width: usize,
  visible_height: usize,
) -> Option<Vec<u8>> {
  let right = origin_x.checked_add(visible_width)?;
  let bottom = origin_y.checked_add(visible_height)?;
  if visible_width == 0
    || visible_height == 0
    || right > width
    || bottom > height
    || rgba.len() < width * height * 4
  {
    return None;
  }
  if origin_x == 0
    && origin_y == 0
    && visible_width == width
    && visible_height == height
  {
    return Some(rgba[..width * height * 4].to_vec());
  }
  let mut cropped = vec![0u8; visible_width * visible_height * 4];
  for row in 0..visible_height {
    let from = ((origin_y + row) * width + origin_x) * 4;
    let to = row * visible_width * 4;
    cropped[to..to + visible_width * 4]
      .copy_from_slice(&rgba[from..from + visible_width * 4]);
  }
  Some(cropped)
}

pub(super) fn zero_image() -> VaImage {
  unsafe { std::mem::zeroed() }
}

pub(super) fn supports(profiles: &[i32]) -> bool {
  let Some(api) = api() else {
    return false;
  };
  let Some((fd, display)) = open_display(api) else {
    return false;
  };
  let found = select_profile(api, display, profiles).is_some();
  unsafe {
    (api.terminate)(display);
    close(fd);
  }
  found
}

pub(super) fn select_profile(
  api: &Api,
  display: *mut c_void,
  preferred: &[i32],
) -> Option<i32> {
  let max = unsafe { (api.max_profiles)(display) };
  if max <= 0 {
    return None;
  }
  let mut profiles = vec![0i32; max as usize];
  let mut count = 0i32;
  let status =
    unsafe { (api.query_profiles)(display, profiles.as_mut_ptr(), &mut count) };
  if status != 0 || count <= 0 {
    return None;
  }
  profiles.truncate(count as usize);
  preferred
    .iter()
    .copied()
    .find(|profile| profiles.contains(profile))
}

pub(super) fn open_display(api: &Api) -> Option<(i32, *mut c_void)> {
  for index in 128..136 {
    let path = format!("/dev/dri/renderD{index}");
    let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) else {
      continue;
    };
    let fd = file.into_raw_fd();
    let display = unsafe { (api.get_display)(fd) };
    if display.is_null() {
      unsafe { close(fd) };
      continue;
    }
    let mut major = 0;
    let mut minor = 0;
    let status = unsafe { (api.initialize)(display, &mut major, &mut minor) };
    if status != 0 {
      unsafe { close(fd) };
      continue;
    }
    return Some((fd, display));
  }
  None
}

pub(super) fn api() -> Option<&'static Api> {
  static API: OnceLock<Option<Api>> = OnceLock::new();
  API.get_or_init(Api::load).as_ref()
}

impl Api {
  pub(super) fn load() -> Option<Self> {
    unsafe {
      let lib = Library::new("libva.so.2").ok()?;
      let drm = Library::new("libva-drm.so.2").ok()?;
      Some(Self {
        get_display: *drm.get(b"vaGetDisplayDRM\0").ok()?,
        initialize: *lib.get(b"vaInitialize\0").ok()?,
        terminate: *lib.get(b"vaTerminate\0").ok()?,
        max_profiles: *lib.get(b"vaMaxNumProfiles\0").ok()?,
        query_profiles: *lib.get(b"vaQueryConfigProfiles\0").ok()?,
        create_config: *lib.get(b"vaCreateConfig\0").ok()?,
        destroy_config: *lib.get(b"vaDestroyConfig\0").ok()?,
        create_context: *lib.get(b"vaCreateContext\0").ok()?,
        destroy_context: *lib.get(b"vaDestroyContext\0").ok()?,
        create_surfaces: *lib.get(b"vaCreateSurfaces\0").ok()?,
        destroy_surfaces: *lib.get(b"vaDestroySurfaces\0").ok()?,
        create_buffer: *lib.get(b"vaCreateBuffer\0").ok()?,
        destroy_buffer: *lib.get(b"vaDestroyBuffer\0").ok()?,
        begin_picture: *lib.get(b"vaBeginPicture\0").ok()?,
        render_picture: *lib.get(b"vaRenderPicture\0").ok()?,
        end_picture: *lib.get(b"vaEndPicture\0").ok()?,
        sync_surface: *lib.get(b"vaSyncSurface\0").ok()?,
        derive_image: *lib.get(b"vaDeriveImage\0").ok()?,
        create_image: *lib.get(b"vaCreateImage\0").ok()?,
        get_image: *lib.get(b"vaGetImage\0").ok()?,
        destroy_image: *lib.get(b"vaDestroyImage\0").ok()?,
        map_buffer: *lib.get(b"vaMapBuffer\0").ok()?,
        unmap_buffer: *lib.get(b"vaUnmapBuffer\0").ok()?,
        _lib: lib,
        _drm: drm,
      })
    }
  }
}

unsafe extern "C" {
  pub(super) fn close(fd: i32) -> i32;
}

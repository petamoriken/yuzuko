//! Windows Media Foundation hardware video.
//!
//! This module is compiled only for Windows. `backend` uses the same
//! `Session` shape as VideoToolbox and VA-API.
//!
//! Windows ships the H.264 decoder as one Media Foundation transform that
//! decodes on the GPU through DXVA when it is given a Direct3D 11 device
//! manager. The session hands it one and requires the GPU path: the device
//! must offer the `H264_VLD_NOFGT` decoder profile, and every output sample
//! must be a DXGI surface. A machine without that decoder fails `configure`,
//! and a stream the GPU declines fails its decode. There is no software
//! H.264 decoder.
//!
//! The transform reads an Annex B byte stream, so the `avcC` parameter sets
//! and each length-prefixed `avc1` sample are rewritten with start codes.
//!
//! AV1 uses the same Direct3D 11 rule when the device offers
//! `AV1_VLD_PROFILE0` and a synchronous D3D11-aware transform is registered.
//! That profile covers 8-bit and 10-bit 4:2:0. Samples stay OBU temporal
//! units. The sequence header is the `av1C` config OBUs. A 10-bit output may
//! be P010, and otherwise NV12. The picture stays unorm8 sRGB. A missing
//! profile or transform fails this open so the caller can use rav1d. A
//! sample that is not a DXGI surface fails the decode.
//!
//! VP9 uses the same rule when the device offers `VP9_VLD_PROFILE0` or
//! `VP9_VLD_10BIT_PROFILE2`. The sequence header is the `vpcC` record and
//! each sample is one raw frame. A 10-bit output may be P010. A missing
//! profile or transform fails this open so the caller can use rusty_vp9.

use std::mem::ManuallyDrop;
use std::ptr::{from_mut, from_ref, null_mut};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
  D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice,
  ID3D11Device, ID3D11Multithread, ID3D11VideoDevice,
};
use windows::Win32::Media::MediaFoundation::{
  IMF2DBuffer2, IMFActivate, IMFDXGIBuffer, IMFDXGIDeviceManager,
  IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform,
  MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE,
  MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_SUBTYPE, MF_SA_D3D11_AWARE,
  MF2DBuffer_LockFlags_Read, MFCreateDXGIDeviceManager, MFMediaType_Video,
  MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_DRAIN,
  MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
  MFT_REGISTER_TYPE_INFO, MFTEnumEx, MFVideoFormat_ARGB32, MFVideoFormat_NV12,
  MFVideoFormat_P010, MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, Interface};
use yuzuko_image::{ColorSpace, Raster};

use crate::error::DecodeError;
use crate::video::color;
use crate::video::h264;

use super::sample::{output_sample, sample_with_bytes, startup, take_sample};

mod av1;
mod avc;
mod vp9;

pub use av1::{open_av1, supports_av1};
pub use avc::{open_avc, supports_avc};
pub use vp9::{open_vp9, supports_vp9};

pub struct Session {
  pub(super) transform: IMFTransform,
  /// Kept alive for the transform, which decodes into this device.
  pub(super) _device: ID3D11Device,
  pub(super) _manager: IMFDXGIDeviceManager,
  pub(super) origin_x: u32,
  pub(super) origin_y: u32,
  pub(super) visible_width: u32,
  pub(super) visible_height: u32,
  pub(super) coded_width: u32,
  pub(super) coded_height: u32,
  pub(super) elementary: Elementary,
  /// Prefer P010 when the bitstream is 10-bit. The picture is still unorm8.
  pub(super) ten_bit: bool,
  /// The matrix and range the latest signaled color selects.
  pub(super) yuv: yuzuko_image::Yuv,
}

pub(super) enum Elementary {
  /// Annex B parameter sets, prepended to each IDR.
  Avc(Vec<u8>),
  /// One temporal unit of OBUs. Nothing is prepended.
  Av1,
  /// One VP9 frame. Nothing is prepended.
  Vp9,
}

/// A Direct3D 11 device whose video decoder offers `profile`.
pub(super) fn gpu_device(profile: GUID) -> Result<ID3D11Device, DecodeError> {
  let mut device = None;
  unsafe {
    D3D11CreateDevice(
      None,
      D3D_DRIVER_TYPE_HARDWARE,
      HMODULE::default(),
      D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
      None,
      D3D11_SDK_VERSION,
      Some(&mut device),
      None,
      None,
    )
  }
  .map_err(|_| DecodeError::Unsupported)?;
  let device = device.ok_or(DecodeError::Unsupported)?;
  let video = device
    .cast::<ID3D11VideoDevice>()
    .map_err(|_| DecodeError::Unsupported)?;
  let count = unsafe { video.GetVideoDecoderProfileCount() };
  let found = (0..count).any(|index| {
    unsafe { video.GetVideoDecoderProfile(index) }
      .is_ok_and(|candidate| candidate == profile)
  });
  if !found {
    return Err(DecodeError::Unsupported);
  }
  // The transform calls the device from its own threads.
  if let Ok(multithread) = device.cast::<ID3D11Multithread>() {
    unsafe {
      let _ = multithread.SetMultithreadProtected(true);
    }
  }
  Ok(device)
}

pub(super) fn device_manager(
  device: &ID3D11Device,
) -> Result<IMFDXGIDeviceManager, DecodeError> {
  let mut token = 0u32;
  let mut manager = None;
  unsafe { MFCreateDXGIDeviceManager(&mut token, &mut manager) }
    .map_err(|_| DecodeError::Unsupported)?;
  let manager = manager.ok_or(DecodeError::Unsupported)?;
  unsafe { manager.ResetDevice(device, token) }
    .map_err(|_| DecodeError::Unsupported)?;
  Ok(manager)
}

impl Session {
  pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Raster>, DecodeError> {
    if bytes.is_empty() {
      return Err(DecodeError::Rejected);
    }
    let stream = match &self.elementary {
      Elementary::Avc(header) => {
        let mut stream = Vec::new();
        // The transform takes its parameter sets in band. Each IDR access
        // unit carries them so a decoder that was reset can start there.
        if h264::has_idr(bytes) {
          stream.extend_from_slice(header);
        }
        stream.extend(h264::annex_b_sample(bytes)?);
        stream
      }
      Elementary::Av1 => {
        if let Some(yuv) = crate::video::av1_obu::sequence_color(bytes) {
          self.yuv = yuv;
        }
        bytes.to_vec()
      }
      Elementary::Vp9 => {
        if let Some(yuv) = crate::video::vp9::signaled_color(bytes) {
          self.yuv = yuv;
        }
        bytes.to_vec()
      }
    };
    unsafe {
      let sample = sample_with_bytes(&stream)?;
      self
        .transform
        .ProcessInput(0, &sample, 0)
        .map_err(|_| DecodeError::Rejected)?;
    }
    self.collect_output()
  }

  pub fn flush(&mut self) -> Result<Vec<Raster>, DecodeError> {
    unsafe {
      let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0);
    }
    self.collect_output()
  }

  fn collect_output(&mut self) -> Result<Vec<Raster>, DecodeError> {
    let mut frames = Vec::new();
    for _ in 0..8 {
      match self.pull_output()? {
        Some(raster) => frames.push(raster),
        None => break,
      }
    }
    Ok(frames)
  }

  fn pull_output(&mut self) -> Result<Option<Raster>, DecodeError> {
    for _ in 0..3 {
      let info = unsafe { self.transform.GetOutputStreamInfo(0) }
        .map_err(|_| DecodeError::Rejected)?;
      let mut buffer = MFT_OUTPUT_DATA_BUFFER::default();
      let provides =
        info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
      if !provides {
        if info.cbSize == 0 {
          return Err(DecodeError::Rejected);
        }
        let sample = output_sample(info.cbSize)?;
        buffer.pSample = ManuallyDrop::new(Some(sample));
      }
      let mut output = [buffer];
      let mut status = 0u32;
      let result = unsafe {
        self
          .transform
          .ProcessOutput(0, &mut output, from_mut(&mut status))
      };
      let sample = take_sample(&mut output[0]);
      match result {
        Ok(()) => {
          let sample = sample.ok_or(DecodeError::Rejected)?;
          return self.raster_of(&sample).map(Some);
        }
        Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
          return Ok(None);
        }
        Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
          self.bind_output()?;
        }
        Err(_) => return Err(DecodeError::Rejected),
      }
    }
    Err(DecodeError::Rejected)
  }

  pub(super) fn bind_output(&mut self) -> Result<(), DecodeError> {
    let chosen = choose_output(&self.transform, self.ten_bit)?;
    unsafe {
      chosen
        .SetUINT64(
          &MF_MT_FRAME_SIZE,
          pack_size(self.coded_width, self.coded_height),
        )
        .map_err(|_| DecodeError::Rejected)?;
      self
        .transform
        .SetOutputType(0, &chosen, 0)
        .map_err(|_| DecodeError::Rejected)?;
    }
    Ok(())
  }

  fn raster_of(&self, sample: &IMFSample) -> Result<Raster, DecodeError> {
    // A picture the GPU decoded is a DXGI surface. Anything else means the
    // transform fell back to software for this stream.
    let first = unsafe { sample.GetBufferByIndex(0) }
      .map_err(|_| DecodeError::Rejected)?;
    if first.cast::<IMFDXGIBuffer>().is_err() {
      return Err(DecodeError::Unsupported);
    }
    let kind = unsafe { self.transform.GetOutputCurrentType(0) }
      .map_err(|_| DecodeError::Rejected)?;
    let subtype = unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }
      .map_err(|_| DecodeError::Rejected)?;
    let (width, height) =
      output_size(&kind, self.coded_width, self.coded_height)?;
    let stride = unsafe { kind.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
      .ok()
      .map(|value| value as i32)
      .unwrap_or(0);
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }
      .map_err(|_| DecodeError::Rejected)?;
    let rgba = if let Ok(image) = buffer.cast::<IMF2DBuffer2>() {
      rgba_2d(&image, &subtype, width, height, self.yuv)?
    } else {
      rgba_linear(&buffer, &subtype, width, height, stride, self.yuv)?
    };
    let (origin_x, origin_y, visible_width, visible_height) =
      window_in_buffer(width, height, self);
    let cropped = crop_rgba(
      &rgba,
      width as usize,
      height as usize,
      origin_x as usize,
      origin_y as usize,
      visible_width as usize,
      visible_height as usize,
    )
    .ok_or(DecodeError::Rejected)?;
    Raster::from_rgba8(
      visible_width,
      visible_height,
      ColorSpace::Srgb,
      &cropped,
    )
    .map_err(|_| DecodeError::Rejected)
  }
}

struct Activates {
  list: *mut Option<IMFActivate>,
  count: u32,
}

impl Drop for Activates {
  fn drop(&mut self) {
    if self.list.is_null() {
      return;
    }
    unsafe {
      if self.count > 0 {
        for slot in
          std::slice::from_raw_parts_mut(self.list, self.count as usize)
        {
          drop(slot.take());
        }
      }
      CoTaskMemFree(Some(self.list.cast()));
    }
    self.list = null_mut();
    self.count = 0;
  }
}

pub(super) fn hardware_count(subtype_id: &GUID) -> bool {
  enumerate(subtype_id).is_ok()
}

pub(super) fn activate_hardware(
  subtype_id: &GUID,
) -> Result<IMFTransform, DecodeError> {
  let found = enumerate(subtype_id)?;
  let activate =
    unsafe { (*found.list).clone() }.ok_or(DecodeError::Unsupported)?;
  unsafe { activate.ActivateObject::<IMFTransform>() }
    .map_err(|_| DecodeError::Rejected)
}

/// The first synchronous transform that advertises a Direct3D 11 device
/// manager. A software transform that is not D3D11-aware is skipped.
pub(super) fn activate_aware(
  subtype_id: &GUID,
) -> Result<IMFTransform, DecodeError> {
  let found = enumerate(subtype_id)?;
  let slots =
    unsafe { std::slice::from_raw_parts(found.list, found.count as usize) };
  for slot in slots {
    let Some(activate) = slot.clone() else {
      continue;
    };
    let Ok(transform) = (unsafe { activate.ActivateObject::<IMFTransform>() })
    else {
      continue;
    };
    let aware = unsafe { transform.GetAttributes() }
      .ok()
      .and_then(|attributes| {
        unsafe { attributes.GetUINT32(&MF_SA_D3D11_AWARE) }.ok()
      })
      .unwrap_or(0);
    if aware != 0 {
      return Ok(transform);
    }
  }
  Err(DecodeError::Unsupported)
}

fn enumerate(subtype_id: &GUID) -> Result<Activates, DecodeError> {
  startup();
  unsafe {
    let input = MFT_REGISTER_TYPE_INFO {
      guidMajorType: MFMediaType_Video,
      guidSubtype: *subtype_id,
    };
    // `MFTEnumEx` writes the list. It is uninitialized until the call succeeds.
    let mut list = std::mem::MaybeUninit::uninit();
    let mut count = 0u32;
    let status = MFTEnumEx(
      MFT_CATEGORY_VIDEO_DECODER,
      MFT_ENUM_FLAG_SYNCMFT,
      Some(from_ref(&input)),
      None,
      list.as_mut_ptr(),
      from_mut(&mut count),
    );
    if !status.is_ok() {
      return Err(DecodeError::Unsupported);
    }
    let list = list.assume_init();
    if count == 0 || list.is_null() {
      release_activates(list, count);
      return Err(DecodeError::Unsupported);
    }
    Ok(Activates { list, count })
  }
}

unsafe fn release_activates(list: *mut Option<IMFActivate>, count: u32) {
  if list.is_null() {
    return;
  }
  unsafe {
    if count > 0 {
      for slot in std::slice::from_raw_parts_mut(list, count as usize) {
        drop(slot.take());
      }
    }
    CoTaskMemFree(Some(list.cast()));
  }
}

fn choose_output(
  transform: &IMFTransform,
  ten_bit: bool,
) -> Result<IMFMediaType, DecodeError> {
  let mut nv12 = None;
  let mut p010 = None;
  let mut fallback = None;
  for index in 0..16 {
    let Ok(kind) = (unsafe { transform.GetOutputAvailableType(0, index) })
    else {
      break;
    };
    let Ok(subtype) = (unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }) else {
      continue;
    };
    if subtype == MFVideoFormat_P010 {
      p010 = Some(kind);
    } else if subtype == MFVideoFormat_NV12 {
      nv12 = Some(kind);
    } else if fallback.is_none()
      && (subtype == MFVideoFormat_RGB32 || subtype == MFVideoFormat_ARGB32)
    {
      fallback = Some(kind);
    }
  }
  if ten_bit && let Some(kind) = p010 {
    return Ok(kind);
  }
  if let Some(kind) = nv12 {
    return Ok(kind);
  }
  fallback.ok_or(DecodeError::Rejected)
}

fn rgba_2d(
  image: &IMF2DBuffer2,
  subtype: &GUID,
  width: u32,
  height: u32,
  yuv: yuzuko_image::Yuv,
) -> Result<Vec<u8>, DecodeError> {
  unsafe {
    let mut scan = null_mut();
    let mut pitch = 0i32;
    let mut buffer_start = null_mut();
    let mut buffer_length = 0u32;
    image
      .Lock2DSize(
        MF2DBuffer_LockFlags_Read,
        &mut scan,
        &mut pitch,
        &mut buffer_start,
        &mut buffer_length,
      )
      .map_err(|_| DecodeError::Rejected)?;
    let locked = Locked {
      buffer_start,
      buffer_length: buffer_length as usize,
    };
    let rgba =
      pixels_from_pointer(scan, pitch, subtype, width, height, locked, yuv);
    let _ = image.Unlock2D();
    rgba
  }
}

fn rgba_linear(
  buffer: &IMFMediaBuffer,
  subtype: &GUID,
  width: u32,
  height: u32,
  stride: i32,
  yuv: yuzuko_image::Yuv,
) -> Result<Vec<u8>, DecodeError> {
  unsafe {
    let mut data = null_mut();
    let mut max_length = 0u32;
    let mut current = 0u32;
    buffer
      .Lock(
        &mut data,
        Some(from_mut(&mut max_length)),
        Some(from_mut(&mut current)),
      )
      .map_err(|_| DecodeError::Rejected)?;
    let pitch = if stride != 0 {
      stride
    } else if *subtype == MFVideoFormat_NV12 {
      i32::try_from(width).unwrap_or(0)
    } else if *subtype == MFVideoFormat_P010 {
      i32::try_from(width.saturating_mul(2)).unwrap_or(0)
    } else {
      i32::try_from(width.saturating_mul(4)).unwrap_or(0)
    };
    // A linear buffer starts at its lowest address. A negative default
    // stride stores the bottom row first, which is the layout the strided
    // path reads from its lowest scan line.
    let locked = Locked {
      buffer_start: data,
      buffer_length: current as usize,
    };
    let scan = if pitch < 0 {
      let rows = plane_rows(subtype, height) as isize;
      data.wrapping_offset(-(pitch as isize) * (rows - 1))
    } else {
      data
    };
    let rgba =
      pixels_from_pointer(scan, pitch, subtype, width, height, locked, yuv);
    let _ = buffer.Unlock();
    rgba
  }
}

/// The locked memory a decoder output may be read from.
struct Locked {
  buffer_start: *mut u8,
  buffer_length: usize,
}

fn plane_rows(subtype: &GUID, height: u32) -> usize {
  let rows = height as usize;
  if *subtype == MFVideoFormat_NV12 || *subtype == MFVideoFormat_P010 {
    rows + rows.div_ceil(2)
  } else {
    rows
  }
}

/// Copies the planes that start at scan line `data`, after checking that
/// every row lies inside `locked`.
fn pixels_from_pointer(
  data: *mut u8,
  pitch: i32,
  subtype: &GUID,
  width: u32,
  height: u32,
  locked: Locked,
  yuv: yuzuko_image::Yuv,
) -> Result<Vec<u8>, DecodeError> {
  if data.is_null()
    || locked.buffer_start.is_null()
    || width == 0
    || height == 0
    || pitch == 0
  {
    return Err(DecodeError::Rejected);
  }
  let abs_pitch = pitch.unsigned_abs() as usize;
  let rows = height as usize;
  let nv12 = *subtype == MFVideoFormat_NV12;
  let p010 = *subtype == MFVideoFormat_P010;
  let plane_rows = plane_rows(subtype, height);
  let bytes = abs_pitch
    .checked_mul(plane_rows)
    .ok_or(DecodeError::Rejected)?;
  let offset = crate::video::layout::plane_offset(
    data as usize,
    pitch,
    plane_rows,
    locked.buffer_start as usize,
    locked.buffer_length,
  )
  .ok_or(DecodeError::Rejected)?;
  let start = locked.buffer_start.wrapping_add(offset);
  let copied = unsafe { std::slice::from_raw_parts(start, bytes) }.to_vec();
  if nv12 || p010 {
    let y = &copied[..abs_pitch * rows];
    let uv = copied
      .get(abs_pitch * rows..)
      .ok_or(DecodeError::Rejected)?;
    let rgba = if p010 {
      color::p010_to_rgba(
        y,
        uv,
        abs_pitch,
        abs_pitch,
        width as usize,
        height as usize,
        yuv,
      )
    } else {
      color::nv12_to_rgba(
        y,
        uv,
        abs_pitch,
        abs_pitch,
        width as usize,
        height as usize,
        yuv,
      )
    };
    return rgba.ok_or(DecodeError::Rejected);
  }
  if *subtype == MFVideoFormat_RGB32 || *subtype == MFVideoFormat_ARGB32 {
    return color::packed_to_rgba(
      &copied,
      width as usize,
      height as usize,
      abs_pitch,
      true,
    )
    .ok_or(DecodeError::Rejected);
  }
  Err(DecodeError::Rejected)
}

fn crop_rgba(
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
    return Some(rgba.to_vec());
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

fn window_in_buffer(
  width: u32,
  height: u32,
  session: &Session,
) -> (u32, u32, u32, u32) {
  let fits = session.origin_x.saturating_add(session.visible_width) <= width
    && session.origin_y.saturating_add(session.visible_height) <= height;
  if fits {
    (
      session.origin_x,
      session.origin_y,
      session.visible_width,
      session.visible_height,
    )
  } else {
    (0, 0, width, height)
  }
}

fn output_size(
  kind: &IMFMediaType,
  fallback_width: u32,
  fallback_height: u32,
) -> Result<(u32, u32), DecodeError> {
  match unsafe { kind.GetUINT64(&MF_MT_FRAME_SIZE) } {
    Ok(packed) => Ok(unpack_size(packed)),
    Err(_) => Ok((fallback_width, fallback_height)),
  }
}

pub(super) fn pack_size(width: u32, height: u32) -> u64 {
  (u64::from(width) << 32) | u64::from(height)
}

fn unpack_size(packed: u64) -> (u32, u32) {
  ((packed >> 32) as u32, packed as u32)
}

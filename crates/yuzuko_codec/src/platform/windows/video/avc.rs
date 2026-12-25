//! Media Foundation hardware H.264.

use super::{
  Elementary, Session, activate_hardware, device_manager, gpu_device,
  hardware_count, pack_size,
};
use crate::error::DecodeError;
use crate::video::color;
use windows::core::Interface;

use windows::Win32::Graphics::Direct3D11::D3D11_DECODER_PROFILE_H264_VLD_NOFGT;
use windows::Win32::Media::MediaFoundation::{
  IMFMediaType, MF_LOW_LATENCY, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
  MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_SUBTYPE, MF_SA_D3D11_AWARE,
  MFCreateMediaType, MFMediaType_Video, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
  MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER,
  MFVideoFormat_H264,
};

use crate::video::h264;

pub fn supports_avc() -> bool {
  hardware_count(&MFVideoFormat_H264)
    && gpu_device(D3D11_DECODER_PROFILE_H264_VLD_NOFGT).is_ok()
}

pub fn open_avc(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if !hardware_count(&MFVideoFormat_H264) {
    return Err(DecodeError::Unsupported);
  }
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
  let header = h264::annex_b_header(description)?;
  let device = gpu_device(D3D11_DECODER_PROFILE_H264_VLD_NOFGT)?;
  let manager = device_manager(&device)?;
  let transform = activate_hardware(&MFVideoFormat_H264)?;
  unsafe {
    let attributes = transform
      .GetAttributes()
      .map_err(|_| DecodeError::Unsupported)?;
    if attributes.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
      return Err(DecodeError::Unsupported);
    }
    // One access unit in, one picture out, without waiting for a drain.
    let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
    transform
      .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)
      .map_err(|_| DecodeError::Unsupported)?;
    let input: IMFMediaType =
      MFCreateMediaType().map_err(|_| DecodeError::Rejected)?;
    input
      .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetUINT64(&MF_MT_FRAME_SIZE, pack_size(coded_width, coded_height))
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &header)
      .map_err(|_| DecodeError::Rejected)?;
    transform
      .SetInputType(0, &input, 0)
      .map_err(|_| DecodeError::Unsupported)?;
  }
  let mut session = Session {
    transform,
    _device: device,
    _manager: manager,
    origin_x,
    origin_y,
    visible_width,
    visible_height,
    coded_width,
    coded_height,
    elementary: Elementary::Avc(header),
    ten_bit: false,
    yuv: yuzuko_image::Yuv::BT601_LIMITED,
  };
  session.bind_output()?;
  unsafe {
    session
      .transform
      .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
      .map_err(|_| DecodeError::Rejected)?;
    let _ = session
      .transform
      .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);
  }
  Ok(session)
}

//! Media Foundation hardware AV1. Profile 0 at 8-bit or 10-bit 4:2:0.

use super::{
  Elementary, Session, activate_aware, device_manager, gpu_device,
  hardware_count, pack_size,
};
use crate::error::DecodeError;
use crate::video::color;
use windows::core::Interface;

use windows::Win32::Graphics::Direct3D11::D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0;
use windows::Win32::Media::MediaFoundation::{
  IMFMediaType, MF_LOW_LATENCY, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
  MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_SUBTYPE, MFCreateMediaType,
  MFMediaType_Video, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
  MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER,
  MFVideoFormat_AV1,
};

pub fn supports_av1() -> bool {
  hardware_count(&MFVideoFormat_AV1)
    && gpu_device(D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0).is_ok()
}

pub fn open_av1(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if width == 0 || height == 0 {
    return Err(DecodeError::Rejected);
  }
  let Some(obus) = crate::video::av1::config_obus(description) else {
    return Err(DecodeError::Rejected);
  };
  if obus.is_empty() || !hardware_count(&MFVideoFormat_AV1) {
    return Err(DecodeError::Unsupported);
  }
  let ten_bit = match crate::video::av1::hardware_bit_depth(description) {
    Some(10) => true,
    Some(8) => false,
    _ => return Err(DecodeError::Unsupported),
  };
  let device = gpu_device(D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0)?;
  let manager = device_manager(&device)?;
  let transform = activate_aware(&MFVideoFormat_AV1)?;
  unsafe {
    let attributes = transform
      .GetAttributes()
      .map_err(|_| DecodeError::Unsupported)?;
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
      .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_AV1)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetUINT64(&MF_MT_FRAME_SIZE, pack_size(width, height))
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, obus)
      .map_err(|_| DecodeError::Rejected)?;
    transform
      .SetInputType(0, &input, 0)
      .map_err(|_| DecodeError::Unsupported)?;
  }
  let mut session = Session {
    transform,
    _device: device,
    _manager: manager,
    origin_x: 0,
    origin_y: 0,
    visible_width: width,
    visible_height: height,
    coded_width: width,
    coded_height: height,
    elementary: Elementary::Av1,
    ten_bit,
    yuv: crate::video::av1_obu::sequence_color(obus)
      .unwrap_or(yuzuko_image::Yuv::BT709_LIMITED),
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

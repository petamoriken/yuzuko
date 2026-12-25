//! Media Foundation hardware VP9.

use super::{
  Elementary, Session, activate_aware, device_manager, gpu_device,
  hardware_count, pack_size,
};
use crate::error::DecodeError;
use crate::video::color;
use windows::core::Interface;

use windows::Win32::Graphics::Direct3D11::{
  D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
  D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
};
use windows::Win32::Media::MediaFoundation::{
  IMFMediaType, MF_LOW_LATENCY, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
  MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_SUBTYPE, MFCreateMediaType,
  MFMediaType_Video, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
  MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_MESSAGE_SET_D3D_MANAGER,
  MFVideoFormat_VP90,
};
use windows::core::GUID;

pub fn supports_vp9() -> bool {
  hardware_count(&MFVideoFormat_VP90)
    && (gpu_device(D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0).is_ok()
      || gpu_device(D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2).is_ok())
}

/// `VP9_VLD_PROFILE0` for 8-bit 4:2:0, or `VP9_VLD_10BIT_PROFILE2` for
/// 10-bit 4:2:0. The bool is true when the output should prefer P010.
fn vp9_decoder(description: &[u8]) -> Result<(GUID, bool), DecodeError> {
  let (profile, bit_depth) = crate::video::vp9::hardware_record(description)
    .ok_or(DecodeError::Unsupported)?;
  let guid = match (profile, bit_depth) {
    (0, 8) => D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0,
    (2, 10) => D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2,
    _ => return Err(DecodeError::Unsupported),
  };
  Ok((guid, bit_depth == 10))
}

pub fn open_vp9(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if width == 0 || height == 0 || description.is_empty() {
    return Err(DecodeError::Rejected);
  }
  if !hardware_count(&MFVideoFormat_VP90) {
    return Err(DecodeError::Unsupported);
  }
  let (profile, ten_bit) = vp9_decoder(description)?;
  let device = gpu_device(profile)?;
  let manager = device_manager(&device)?;
  let transform = activate_aware(&MFVideoFormat_VP90)?;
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
      .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_VP90)
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetUINT64(&MF_MT_FRAME_SIZE, pack_size(width, height))
      .map_err(|_| DecodeError::Rejected)?;
    input
      .SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, description)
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
    elementary: Elementary::Vp9,
    ten_bit,
    // A key frame signals the colour. Until then it is studio BT.709.
    yuv: yuzuko_image::Yuv::BT709_LIMITED,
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

//! Media Foundation sample and startup helpers shared by AAC and video.

use std::mem::ManuallyDrop;
use std::ptr::{from_mut, null_mut};

use windows::Win32::Media::MediaFoundation::{
  IMFSample, MF_VERSION, MFCreateMemoryBuffer, MFCreateSample,
  MFSTARTUP_NOSOCKET, MFStartup, MFT_OUTPUT_DATA_BUFFER,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

use crate::error::DecodeError;

pub(super) fn startup() {
  // Media Foundation is process-wide. COM is per thread, and the AAC
  // transform is called from whichever test thread opened it.
  static STARTED: std::sync::Once = std::sync::Once::new();
  STARTED.call_once(|| unsafe {
    let _ = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
  });
  thread_local! {
    static COM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
  }
  COM.with(|ready| {
    if ready.get() {
      return;
    }
    unsafe {
      let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    ready.set(true);
  });
}

pub(super) fn sample_with_bytes(
  bytes: &[u8],
) -> Result<IMFSample, DecodeError> {
  let len = u32::try_from(bytes.len()).map_err(|_| DecodeError::Rejected)?;
  unsafe {
    let sample = MFCreateSample().map_err(|_| DecodeError::Rejected)?;
    let buffer =
      MFCreateMemoryBuffer(len).map_err(|_| DecodeError::Rejected)?;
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
    if data.is_null() || max_length < len {
      let _ = buffer.Unlock();
      return Err(DecodeError::Rejected);
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, bytes.len());
    buffer.Unlock().map_err(|_| DecodeError::Rejected)?;
    buffer
      .SetCurrentLength(len)
      .map_err(|_| DecodeError::Rejected)?;
    sample
      .AddBuffer(&buffer)
      .map_err(|_| DecodeError::Rejected)?;
    Ok(sample)
  }
}

pub(super) fn output_sample(size: u32) -> Result<IMFSample, DecodeError> {
  unsafe {
    let sample = MFCreateSample().map_err(|_| DecodeError::Rejected)?;
    let buffer =
      MFCreateMemoryBuffer(size).map_err(|_| DecodeError::Rejected)?;
    buffer
      .SetCurrentLength(size)
      .map_err(|_| DecodeError::Rejected)?;
    sample
      .AddBuffer(&buffer)
      .map_err(|_| DecodeError::Rejected)?;
    Ok(sample)
  }
}

pub(super) fn take_sample(
  buffer: &mut MFT_OUTPUT_DATA_BUFFER,
) -> Option<IMFSample> {
  let sample = unsafe { ManuallyDrop::take(&mut buffer.pSample) };
  let _events = unsafe { ManuallyDrop::take(&mut buffer.pEvents) };
  sample
}

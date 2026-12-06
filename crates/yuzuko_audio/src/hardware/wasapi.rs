//! WASAPI shared-mode default render period, in frames.
//!
//! The client is not initialized and the stream is not started.

use std::ptr::{from_mut, read_unaligned};

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Media::Audio::{
  IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
  eConsole, eRender,
};
use windows::Win32::System::Com::{
  CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
  CoTaskMemFree,
};

pub fn output_buffer_frames() -> Option<u32> {
  std::panic::catch_unwind(query_device).ok().flatten()
}

fn query_device() -> Option<u32> {
  let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
  if hr.is_err() && hr != RPC_E_CHANGED_MODE {
    return None;
  }
  let enumerator: IMMDeviceEnumerator =
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()? };
  let device =
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()? };
  let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None).ok()? };
  let mut period = 0i64;
  unsafe {
    client
      .GetDevicePeriod(Some(from_mut(&mut period)), None)
      .ok()?;
  }
  let format = unsafe { client.GetMixFormat().ok()? };
  if format.is_null() {
    return None;
  }
  let wave = unsafe { read_unaligned(format) };
  unsafe { CoTaskMemFree(Some(format.cast())) };
  frames(period, wave)
}

fn frames(period: i64, wave: WAVEFORMATEX) -> Option<u32> {
  let period = u64::try_from(period).ok()?;
  let rate = u64::from(wave.nSamplesPerSec);
  if rate == 0 {
    return None;
  }
  // `GetDevicePeriod` is in 100-nanosecond units.
  let frames = period.checked_mul(rate)? / 10_000_000;
  u32::try_from(frames).ok().filter(|frames| *frames >= 1)
}

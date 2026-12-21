//! Platform decoders. Each operating system has its own module.
//! Video is hardware H.264, AV1, and VP9. AAC is the operating-system
//! decoder on Darwin and Windows.

#[cfg(target_os = "macos")]
mod darwin;
#[cfg(any(test, target_os = "linux"))]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub(crate) use darwin::AacSession;
#[cfg(target_os = "windows")]
pub(crate) use windows::AacSession;

#[cfg(target_os = "macos")]
pub(crate) use darwin::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};
#[cfg(target_os = "linux")]
pub(crate) use linux::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};
#[cfg(target_os = "windows")]
pub(crate) use windows::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};

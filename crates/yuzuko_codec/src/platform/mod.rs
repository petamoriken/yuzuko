//! Hardware H.264, AV1, and VP9 decoders. Each target has its own module.

#[cfg(target_os = "windows")]
mod mf;
#[cfg(target_os = "linux")]
mod va;
#[cfg(any(test, target_os = "linux"))]
mod va_av1_param;
#[cfg(any(test, target_os = "linux"))]
mod va_types;
#[cfg(any(test, target_os = "linux"))]
mod va_vp9;
#[cfg(target_os = "macos")]
mod vt;

#[cfg(target_os = "windows")]
pub(crate) use mf::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};
#[cfg(target_os = "linux")]
pub(crate) use va::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};
#[cfg(target_os = "macos")]
pub(crate) use vt::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};

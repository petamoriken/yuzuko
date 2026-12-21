//! Linux VA-API H.264, AV1, and VP9 decode.
//!
//! The entrypoints are loaded from libva at runtime. A missing library or a
//! missing profile makes `supports_*` false. H.264 has no software path. AV1
//! falls back to rav1d when this session cannot be opened. Profile 0 covers
//! 8-bit and 10-bit 4:2:0. A 10-bit stream uses `VA_RT_FORMAT_YUV420_10` and
//! is read back as P010. VP9 falls back to rusty_vp9. Profile 0 is 8-bit
//! 4:2:0 and profile 2 is 10-bit 4:2:0. A picture the driver or the header
//! parser rejects fails that decode.

#[cfg(any(test, target_os = "linux"))]
mod av1_param;
#[cfg(any(test, target_os = "linux"))]
mod types;
#[cfg(any(test, target_os = "linux"))]
mod vp9_param;

#[cfg(target_os = "linux")]
mod api;
#[cfg(target_os = "linux")]
mod av1;
#[cfg(target_os = "linux")]
mod avc;
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod vp9;

#[cfg(target_os = "linux")]
pub(crate) use av1::{open_av1, supports_av1};
#[cfg(target_os = "linux")]
pub(crate) use avc::{open_avc, supports_avc};
#[cfg(target_os = "linux")]
pub(crate) use session::Session;
#[cfg(target_os = "linux")]
pub(crate) use vp9::{open_vp9, supports_vp9};

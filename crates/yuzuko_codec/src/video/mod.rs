//! H.264, AV1, and VP9 bitstreams, the decoder backend, `VideoFrame`
//! storage, and pixel conversion.

pub(crate) mod av1;
// The OBU parser is only referenced by the Linux VA-API decoder and its tests.
#[cfg(any(test, target_os = "linux"))]
pub(crate) mod av1_obu;
pub(crate) mod backend;
pub(crate) mod color;
pub(crate) mod frame;
pub(crate) mod h264;
pub(crate) mod layout;
pub(crate) mod vp9;

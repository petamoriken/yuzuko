//! Windows decoders. AAC is the Media Foundation AAC transform. Video is
//! a hardware Media Foundation transform on a Direct3D 11 device.

mod aac;
mod sample;
mod video;

pub(crate) use aac::AacSession;
pub(crate) use video::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};

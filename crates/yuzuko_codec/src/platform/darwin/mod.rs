//! Darwin decoders. AAC is AudioToolbox. Video is VideoToolbox.

mod aac;
mod video;

pub(crate) use aac::AacSession;
pub(crate) use video::{
  Session, open_av1, open_avc, open_vp9, supports_av1, supports_avc,
  supports_vp9,
};

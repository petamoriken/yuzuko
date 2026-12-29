//! One VA-API session. Each codec module owns its picture state.

use yuzuko_image::Raster;

use super::av1::Av1Session;
use super::avc::AvcSession;
use super::vp9::Vp9Session;
use crate::error::DecodeError;

pub struct Session {
  pub(super) kind: Kind,
}

pub(super) enum Kind {
  Avc(Box<AvcSession>),
  Av1(Box<Av1Session>),
  Vp9(Box<Vp9Session>),
}

impl Session {
  pub fn decode(&mut self, bytes: &[u8]) -> Result<Vec<Raster>, DecodeError> {
    match &mut self.kind {
      Kind::Avc(session) => session.decode(bytes),
      Kind::Av1(session) => session.decode(bytes),
      Kind::Vp9(session) => session.decode(bytes),
    }
  }

  pub fn flush(&mut self) -> Result<Vec<Raster>, DecodeError> {
    match &mut self.kind {
      Kind::Avc(session) => session.flush(),
      Kind::Av1(session) => session.flush(),
      Kind::Vp9(session) => session.flush(),
    }
  }
}

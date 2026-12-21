//! VideoToolbox AV1. Profile 0 at 8-bit or 10-bit 4:2:0.

use std::ptr::null_mut;

use super::{Session, extension_format, open_format, supports};
use crate::error::DecodeError;

const AV01: u32 = super::fourcc(b"av01");

pub fn supports_av1() -> bool {
  supports(AV01)
}

pub fn open_av1(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if !supports_av1() {
    return Err(DecodeError::Unsupported);
  }
  let format = extension_format(AV01, c"av1C", description, width, height)?;
  open_format(format, null_mut(), true)
}

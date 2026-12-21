//! VideoToolbox H.264.

use std::ptr::{null, null_mut};

use super::{
  CMVideoFormatDescriptionCreateFromH264ParameterSets, Session,
  hardware_status, open_format, release, supports,
};
use crate::error::DecodeError;

const AVC1: u32 = super::fourcc(b"avc1");

pub fn supports_avc() -> bool {
  supports(AVC1)
}

pub fn open_avc(description: &[u8]) -> Result<Session, DecodeError> {
  if !supports_avc() {
    return Err(DecodeError::Unsupported);
  }
  let sets = crate::video::h264::avcc_nals(description)?;
  let pointers: Vec<*const u8> = sets.iter().map(|set| set.as_ptr()).collect();
  let sizes: Vec<usize> = sets.iter().map(Vec::len).collect();
  let mut format = null_mut();
  let status = unsafe {
    CMVideoFormatDescriptionCreateFromH264ParameterSets(
      null(),
      sets.len(),
      pointers.as_ptr(),
      sizes.as_ptr(),
      4,
      &mut format,
    )
  };
  if status != 0 || format.is_null() {
    release(format);
    return Err(hardware_status(status));
  }
  open_format(format, null_mut(), false)
}

#[cfg(test)]
mod tests {
  use super::open_avc;
  use crate::error::DecodeError;

  #[test]
  fn interlaced_mbaff_session_is_rejected() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
      .join("../../tests/wpt/suite/webcodecs/h264_interlaced.mp4");
    let file = std::fs::read(&path).expect("interlaced");
    let Err(error) = open_avc(&file[7501..7548]) else {
      panic!("session opened");
    };
    eprintln!("interlaced configure {error:?}");
    assert!(matches!(error, DecodeError::Hardware(-12911)), "{error:?}");
  }
}

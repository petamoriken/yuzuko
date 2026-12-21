//! VideoToolbox VP9. Profile 0 at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0.

use std::ptr::null_mut;

use super::{Session, dlsym, extension_format, open_format, supports};
use crate::error::DecodeError;

const VP09: u32 = super::fourcc(b"vp09");

pub fn supports_vp9() -> bool {
  register_vp9();
  supports(VP09)
}

/// Opt in to the VP9 decoder. VideoToolbox leaves it unregistered until
/// this call, so `VTIsHardwareDecodeSupported` is false before it.
fn register_vp9() {
  static REGISTER: std::sync::Once = std::sync::Once::new();
  REGISTER.call_once(|| unsafe {
    // `RTLD_DEFAULT`. The symbol exists from macOS 11 and is absent before.
    let symbol = c"VTRegisterSupplementalVideoDecoderIfAvailable";
    let function = dlsym((-2isize) as *mut std::ffi::c_void, symbol.as_ptr());
    if function.is_null() {
      return;
    }
    type Register = unsafe extern "C" fn(u32);
    // `dlsym` returns an untyped code pointer.
    let register =
      std::mem::transmute::<*mut std::ffi::c_void, Register>(function);
    register(VP09);
  });
}

pub fn open_vp9(
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<Session, DecodeError> {
  if !supports_vp9() {
    return Err(DecodeError::Unsupported);
  }
  // VideoToolbox wants the `vpcC` FullBox, version 1 and flags 0, not the
  // bare VPCodecConfigurationRecord that WebCodecs passes as `description`.
  let mut boxed = Vec::with_capacity(description.len().saturating_add(4));
  boxed.extend_from_slice(&[1, 0, 0, 0]);
  boxed.extend_from_slice(description);
  let format = extension_format(VP09, c"vpcC", &boxed, width, height)?;
  open_format(format, null_mut(), true)
}

//! VideoToolbox hardware decode.
//!
//! H.264 has no software fallback in this module. AV1 is opened only when
//! VideoToolbox reports a hardware `av01` decoder and accepts the `av1C`.
//! The session is profile 0 at 8-bit or 10-bit 4:2:0. A rejected session is
//! returned to the caller, which uses rav1d. VP9 is registered with
//! `VTRegisterSupplementalVideoDecoderIfAvailable` and then opened the same
//! way for a `vpcC` record and codec type `vp09`. The record is profile 0
//! at 8-bit 4:2:0 or profile 2 at 10-bit 4:2:0. The picture is 8-bit BGRA.
//! That symbol is absent before macOS 11. A rejected session uses rusty_vp9.

use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, PoisonError, mpsc};

use yuzuko_image::{ColorSpace, Raster};

use crate::error::DecodeError;
use crate::video::color::packed_to_rgba;

mod av1;
mod avc;
mod vp9;

pub use av1::{open_av1, supports_av1};
pub use avc::{open_avc, supports_avc};
pub use vp9::{open_vp9, supports_vp9};

const BGRA: u32 = fourcc(b"BGRA");
const RGBA: u32 = fourcc(b"RGBA");
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

/// `kVTDecodeFrame_EnableAsynchronousDecompression`. A hint: the decoder may
/// still decode in the call.
const ASYNCHRONOUS: u32 = 1;

pub(super) const fn fourcc(text: &[u8; 4]) -> u32 {
  u32::from_be_bytes(*text)
}

pub(super) fn supports(codec: u32) -> bool {
  unsafe { VTIsHardwareDecodeSupported(codec) != 0 }
}

#[repr(C)]
struct KeyCallbacks {
  version: isize,
  retain: *const c_void,
  release: *const c_void,
  copy_description: *const c_void,
  equal: *const c_void,
  hash: *const c_void,
}

#[repr(C)]
struct ValueCallbacks {
  version: isize,
  retain: *const c_void,
  release: *const c_void,
  copy_description: *const c_void,
  equal: *const c_void,
}

#[repr(C)]
struct CmTime {
  value: i64,
  timescale: i32,
  flags: u32,
  epoch: i64,
}

#[repr(C)]
struct Timing {
  duration: CmTime,
  presentation: CmTime,
  decode: CmTime,
}

/// What a decode reports to, once.
pub type Done = Box<dyn FnOnce(Result<Vec<Raster>, DecodeError>) + Send>;

/// What the output callback reads. VideoToolbox calls it on its own threads,
/// or on the caller's when it decodes synchronously.
struct Slot {
  /// Decodes in flight, keyed by the frame's source reference.
  pending: Mutex<HashMap<usize, Done>>,
  allow_empty: bool,
}

impl Slot {
  fn take(&self, id: usize) -> Option<Done> {
    self
      .pending
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .remove(&id)
  }
}

#[repr(C)]
struct CallbackRecord {
  callback: Option<
    unsafe extern "C" fn(
      *mut c_void,
      *mut c_void,
      i32,
      u32,
      *mut c_void,
      CmTime,
      CmTime,
    ),
  >,
  refcon: *mut c_void,
}

pub struct Session {
  format: *mut c_void,
  session: *mut c_void,
  spec: *mut c_void,
  destination: *mut c_void,
  pixel_format: *mut c_void,
  extensions: *mut c_void,
  slot: Box<Slot>,
  next: usize,
}

impl Session {
  /// Decodes `sample` and waits for its picture.
  pub fn decode(&mut self, sample: &[u8]) -> Result<Vec<Raster>, DecodeError> {
    let (sender, receiver) = mpsc::channel();
    self.submit(
      sample,
      Box::new(move |result| {
        let _ = sender.send(result);
      }),
    );
    receiver.recv().unwrap_or(Err(DecodeError::Rejected))
  }

  /// Starts decoding `sample` and calls `done` with its picture, which may
  /// happen before this returns.
  pub fn submit(&mut self, sample: &[u8], done: Done) {
    if let Err((error, done)) = self.try_submit(sample, done)
      && let Some(done) = done
    {
      done(Err(error));
    }
  }

  fn try_submit(
    &mut self,
    sample: &[u8],
    done: Done,
  ) -> Result<(), (DecodeError, Option<Done>)> {
    if sample.is_empty() || self.session.is_null() {
      return Err((DecodeError::Rejected, Some(done)));
    }
    let block = match block_buffer(sample) {
      Ok(block) => Owned(block),
      Err(error) => return Err((error, Some(done))),
    };
    let timing = Timing {
      duration: cm_time(1, 30),
      presentation: cm_time(0, 30),
      decode: CmTime {
        value: 0,
        timescale: 0,
        flags: 0,
        epoch: 0,
      },
    };
    let size = sample.len();
    let mut sample_buffer = null_mut();
    let status = unsafe {
      CMSampleBufferCreate(
        null(),
        block.0,
        1,
        null(),
        null(),
        self.format,
        1,
        1,
        &timing,
        1,
        &size,
        &mut sample_buffer,
      )
    };
    let sample_buffer = Owned(sample_buffer);
    if status != 0 || sample_buffer.0.is_null() {
      return Err((hardware_status(status), Some(done)));
    }
    self.next = self.next.wrapping_add(1);
    let id = self.next;
    self
      .slot
      .pending
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(id, done);
    crate::diag(format_args!("vt {:p} submit {id}", self.session));
    let status = unsafe {
      VTDecompressionSessionDecodeFrame(
        self.session,
        sample_buffer.0,
        ASYNCHRONOUS,
        std::ptr::without_provenance_mut(id),
        null_mut(),
      )
    };
    crate::diag(format_args!(
      "vt {:p} submit {id} returned {status}",
      self.session
    ));
    if status != 0 {
      // The callback may already have reported this frame.
      return Err((hardware_status(status), self.slot.take(id)));
    }
    Ok(())
  }

  /// Every submitted sample has reported by the time the next call is made, so
  /// this has nothing to wait for and no picture to add.
  pub fn flush(&mut self) -> Result<Vec<Raster>, DecodeError> {
    if !self.slot.allow_empty || self.session.is_null() {
      return Ok(Vec::new());
    }
    crate::diag(format_args!("vt {:p} flush wait", self.session));
    let status =
      unsafe { VTDecompressionSessionWaitForAsynchronousFrames(self.session) };
    crate::diag(format_args!("vt {:p} flush waited {status}", self.session));
    if status != 0 {
      return Err(hardware_status(status));
    }
    Ok(Vec::new())
  }
}

/// A session with no decode left in flight, to be invalidated.
struct Invalidated(*mut c_void);

// SAFETY: VideoToolbox sessions may be used from any thread, and this is the
// only owner.
unsafe impl Send for Invalidated {}

impl Invalidated {
  fn close(self) {
    crate::diag(format_args!("vt {:p} close invalidate", self.0));
    unsafe { VTDecompressionSessionInvalidate(self.0) };
    crate::diag(format_args!("vt {:p} close release", self.0));
    release(self.0);
    crate::diag(format_args!("vt {:p} closed", self.0));
  }
}

impl Drop for Session {
  fn drop(&mut self) {
    if !self.session.is_null() {
      // No callback runs after this, so the slot can be freed.
      crate::diag(format_args!("vt {:p} drop wait", self.session));
      unsafe { VTDecompressionSessionWaitForAsynchronousFrames(self.session) };
      // `Invalidate` can block for two seconds after an asynchronous decode on
      // the macOS runner, so it does not run here.
      let session = Invalidated(self.session);
      let spawned = std::thread::Builder::new()
        .name("yuzuko-codec-close".to_string())
        .spawn(move || session.close());
      // A thread that does not start drops the closure, which leaks.
      drop(spawned);
      self.session = null_mut();
    }
    release(self.format);
    release(self.spec);
    release(self.destination);
    release(self.pixel_format);
    release(self.extensions);
  }
}

struct Owned(*mut c_void);

impl Drop for Owned {
  fn drop(&mut self) {
    release(self.0);
  }
}

pub(super) fn extension_format(
  codec: u32,
  atom: &std::ffi::CStr,
  description: &[u8],
  width: u32,
  height: u32,
) -> Result<*mut c_void, DecodeError> {
  let Ok(width) = i32::try_from(width) else {
    return Err(DecodeError::Rejected);
  };
  let Ok(height) = i32::try_from(height) else {
    return Err(DecodeError::Rejected);
  };
  if width == 0 || height == 0 || description.is_empty() {
    return Err(DecodeError::Rejected);
  }
  let name = cf_string(atom)?;
  let Ok(length) = isize::try_from(description.len()) else {
    release(name);
    return Err(DecodeError::Rejected);
  };
  let data = unsafe { CFDataCreate(null(), description.as_ptr(), length) };
  if data.is_null() {
    release(name);
    return Err(DecodeError::Rejected);
  }
  let atom_keys = [name.cast_const()];
  let atom_values = [data.cast_const()];
  let atoms = unsafe {
    CFDictionaryCreate(
      null(),
      atom_keys.as_ptr(),
      atom_values.as_ptr(),
      1,
      &kCFTypeDictionaryKeyCallBacks,
      &kCFTypeDictionaryValueCallBacks,
    )
  };
  release(name);
  release(data);
  if atoms.is_null() {
    return Err(DecodeError::Rejected);
  }
  let extension_key =
    unsafe { kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms };
  let extension_keys = [extension_key];
  let extension_values = [atoms.cast_const()];
  let extensions = unsafe {
    CFDictionaryCreate(
      null(),
      extension_keys.as_ptr(),
      extension_values.as_ptr(),
      1,
      &kCFTypeDictionaryKeyCallBacks,
      &kCFTypeDictionaryValueCallBacks,
    )
  };
  release(atoms);
  if extensions.is_null() {
    return Err(DecodeError::Rejected);
  }
  let mut format = null_mut();
  let status = unsafe {
    CMVideoFormatDescriptionCreate(
      null(),
      codec,
      width,
      height,
      extensions,
      &mut format,
    )
  };
  release(extensions);
  if status != 0 || format.is_null() {
    release(format);
    return Err(hardware_status(status));
  }
  Ok(format)
}

fn cf_string(text: &std::ffi::CStr) -> Result<*mut c_void, DecodeError> {
  let string =
    unsafe { CFStringCreateWithCString(null(), text.as_ptr(), UTF8) };
  if string.is_null() {
    Err(DecodeError::Rejected)
  } else {
    Ok(string)
  }
}

pub(super) fn open_format(
  format: *mut c_void,
  extensions: *mut c_void,
  allow_empty: bool,
) -> Result<Session, DecodeError> {
  let spec = decoder_spec()?;
  let (destination, pixel_format) = match destination_buffer() {
    Ok(pair) => pair,
    Err(error) => {
      release(format);
      release(extensions);
      release(spec);
      return Err(error);
    }
  };
  let slot = Box::new(Slot {
    pending: Mutex::new(HashMap::new()),
    allow_empty,
  });
  let record = CallbackRecord {
    callback: Some(output_cb),
    refcon: std::ptr::from_ref::<Slot>(slot.as_ref())
      .cast_mut()
      .cast::<c_void>(),
  };
  let mut session = null_mut();
  crate::diag(format_args!("vt create start"));
  let status = unsafe {
    VTDecompressionSessionCreate(
      null(),
      format,
      spec,
      destination,
      &record,
      &mut session,
    )
  };
  crate::diag(format_args!("vt create end"));
  if status != 0 || session.is_null() {
    release(format);
    release(extensions);
    release(spec);
    release(destination);
    release(pixel_format);
    release(session);
    return Err(hardware_status(status));
  }
  Ok(Session {
    format,
    session,
    spec,
    destination,
    pixel_format,
    extensions,
    slot,
    next: 0,
  })
}

fn decoder_spec() -> Result<*mut c_void, DecodeError> {
  let key = unsafe {
    kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder
  };
  let value = unsafe { kCFBooleanTrue };
  let keys = [key];
  let values = [value];
  let spec = unsafe {
    CFDictionaryCreate(
      null(),
      keys.as_ptr(),
      values.as_ptr(),
      1,
      &kCFTypeDictionaryKeyCallBacks,
      &kCFTypeDictionaryValueCallBacks,
    )
  };
  if spec.is_null() {
    Err(DecodeError::Rejected)
  } else {
    Ok(spec)
  }
}

fn destination_buffer() -> Result<(*mut c_void, *mut c_void), DecodeError> {
  let pixel = BGRA;
  let number = unsafe { CFNumberCreate(null(), 3, (&raw const pixel).cast()) };
  if number.is_null() {
    return Err(DecodeError::Rejected);
  }
  let key = unsafe { kCVPixelBufferPixelFormatTypeKey };
  let keys = [key];
  let values = [number.cast_const()];
  let destination = unsafe {
    CFDictionaryCreate(
      null(),
      keys.as_ptr(),
      values.as_ptr(),
      1,
      &kCFTypeDictionaryKeyCallBacks,
      &kCFTypeDictionaryValueCallBacks,
    )
  };
  if destination.is_null() {
    release(number);
    return Err(DecodeError::Rejected);
  }
  Ok((destination, number))
}

pub(super) fn hardware_status(status: i32) -> DecodeError {
  if status == 0 {
    DecodeError::Rejected
  } else {
    DecodeError::Hardware(status)
  }
}

fn block_buffer(sample: &[u8]) -> Result<*mut c_void, DecodeError> {
  let mut block = null_mut();
  let status = unsafe {
    CMBlockBufferCreateWithMemoryBlock(
      null(),
      null_mut(),
      sample.len(),
      null(),
      null(),
      0,
      sample.len(),
      0,
      &mut block,
    )
  };
  if status != 0 || block.is_null() {
    release(block);
    return Err(DecodeError::Rejected);
  }
  let status = unsafe {
    CMBlockBufferReplaceDataBytes(
      sample.as_ptr().cast(),
      block,
      0,
      sample.len(),
    )
  };
  if status != 0 {
    release(block);
    return Err(DecodeError::Rejected);
  }
  Ok(block)
}

fn copy_image(image: *mut c_void) -> Result<Raster, DecodeError> {
  let locked = unsafe { CVPixelBufferLockBaseAddress(image, 1) };
  if locked != 0 {
    return Err(DecodeError::Rejected);
  }
  let width = unsafe { CVPixelBufferGetWidth(image) };
  let height = unsafe { CVPixelBufferGetHeight(image) };
  let stride = unsafe { CVPixelBufferGetBytesPerRow(image) };
  let format = unsafe { CVPixelBufferGetPixelFormatType(image) };
  let base = unsafe { CVPixelBufferGetBaseAddress(image) };
  let raster = if base.is_null() || (format != BGRA && format != RGBA) {
    None
  } else {
    let bytes =
      unsafe { std::slice::from_raw_parts(base.cast::<u8>(), height * stride) };
    packed_to_rgba(bytes, width, height, stride, format == BGRA)
  };
  unsafe { CVPixelBufferUnlockBaseAddress(image, 1) };
  let rgba = raster.ok_or(DecodeError::Rejected)?;
  let width = u32::try_from(width).map_err(|_| DecodeError::Rejected)?;
  let height = u32::try_from(height).map_err(|_| DecodeError::Rejected)?;
  Raster::from_rgba8(width, height, ColorSpace::Srgb, &rgba)
    .map_err(|_| DecodeError::Rejected)
}

fn cm_time(value: i64, timescale: i32) -> CmTime {
  CmTime {
    value,
    timescale,
    flags: 1,
    epoch: 0,
  }
}

pub(super) fn release(value: *mut c_void) {
  if !value.is_null() {
    unsafe { CFRelease(value) }
  }
}

unsafe extern "C" fn output_cb(
  refcon: *mut c_void,
  source: *mut c_void,
  status: i32,
  _flags: u32,
  image: *mut c_void,
  _pts: CmTime,
  _duration: CmTime,
) {
  crate::diag(format_args!(
    "callback {} status={status} flags={_flags} image={}",
    source.addr(),
    !image.is_null()
  ));
  if refcon.is_null() {
    return;
  }
  let slot = unsafe { &*refcon.cast::<Slot>() };
  let Some(done) = slot.take(source.addr()) else {
    return;
  };
  // A panic must not unwind into VideoToolbox.
  let _ = catch_unwind(AssertUnwindSafe(|| {
    done(if status != 0 {
      Err(hardware_status(status))
    } else if !image.is_null() {
      copy_image(image).map(|frame| vec![frame])
    } else if slot.allow_empty {
      Ok(Vec::new())
    } else {
      Err(DecodeError::Rejected)
    });
  }));
}

#[allow(clippy::duplicated_attributes)]
#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "CoreMedia", kind = "framework")]
#[link(name = "CoreVideo", kind = "framework")]
#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
  static kCFBooleanTrue: *const c_void;
  static kCFTypeDictionaryKeyCallBacks: KeyCallbacks;
  static kCFTypeDictionaryValueCallBacks: ValueCallbacks;
  static kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder:
    *const c_void;
  static kCVPixelBufferPixelFormatTypeKey: *const c_void;
  static kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms:
    *const c_void;

  fn CFRelease(value: *const c_void);
  fn CFDictionaryCreate(
    allocator: *const c_void,
    keys: *const *const c_void,
    values: *const *const c_void,
    count: isize,
    key_callbacks: *const KeyCallbacks,
    value_callbacks: *const ValueCallbacks,
  ) -> *mut c_void;
  fn CFNumberCreate(
    allocator: *const c_void,
    kind: i32,
    value: *const c_void,
  ) -> *mut c_void;
  fn CFStringCreateWithCString(
    allocator: *const c_void,
    text: *const i8,
    encoding: u32,
  ) -> *mut c_void;
  fn CFDataCreate(
    allocator: *const c_void,
    bytes: *const u8,
    length: isize,
  ) -> *mut c_void;

  fn CMVideoFormatDescriptionCreate(
    allocator: *const c_void,
    codec: u32,
    width: i32,
    height: i32,
    extensions: *const c_void,
    format: *mut *mut c_void,
  ) -> i32;

  pub(super) fn CMVideoFormatDescriptionCreateFromH264ParameterSets(
    allocator: *const c_void,
    count: usize,
    pointers: *const *const u8,
    sizes: *const usize,
    nal_length: i32,
    format: *mut *mut c_void,
  ) -> i32;
  fn CMBlockBufferCreateWithMemoryBlock(
    allocator: *const c_void,
    memory: *mut c_void,
    block_length: usize,
    block_allocator: *const c_void,
    custom: *const c_void,
    offset: usize,
    data_length: usize,
    flags: u32,
    block: *mut *mut c_void,
  ) -> i32;
  fn CMBlockBufferReplaceDataBytes(
    source: *const c_void,
    block: *mut c_void,
    offset: usize,
    length: usize,
  ) -> i32;
  fn CMSampleBufferCreate(
    allocator: *const c_void,
    data: *mut c_void,
    data_ready: u8,
    ready: *const c_void,
    refcon: *const c_void,
    format: *mut c_void,
    sample_count: isize,
    timing_count: isize,
    timing: *const Timing,
    size_count: isize,
    sizes: *const usize,
    sample: *mut *mut c_void,
  ) -> i32;

  fn VTDecompressionSessionCreate(
    allocator: *const c_void,
    format: *mut c_void,
    specification: *const c_void,
    destination: *const c_void,
    callback: *const CallbackRecord,
    session: *mut *mut c_void,
  ) -> i32;
  fn VTDecompressionSessionInvalidate(session: *mut c_void);
  fn VTDecompressionSessionDecodeFrame(
    session: *mut c_void,
    sample: *mut c_void,
    flags: u32,
    source: *mut c_void,
    info: *mut u32,
  ) -> i32;
  fn VTDecompressionSessionWaitForAsynchronousFrames(
    session: *mut c_void,
  ) -> i32;
  fn VTIsHardwareDecodeSupported(codec: u32) -> u8;
  pub(super) fn dlsym(
    handle: *mut c_void,
    symbol: *const std::ffi::c_char,
  ) -> *mut c_void;

  fn CVPixelBufferLockBaseAddress(buffer: *mut c_void, flags: u32) -> i32;
  fn CVPixelBufferUnlockBaseAddress(buffer: *mut c_void, flags: u32) -> i32;
  fn CVPixelBufferGetWidth(buffer: *mut c_void) -> usize;
  fn CVPixelBufferGetHeight(buffer: *mut c_void) -> usize;
  fn CVPixelBufferGetBytesPerRow(buffer: *mut c_void) -> usize;
  fn CVPixelBufferGetPixelFormatType(buffer: *mut c_void) -> u32;
  fn CVPixelBufferGetBaseAddress(buffer: *mut c_void) -> *mut c_void;
}

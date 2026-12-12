//! Per-canvas WebGL engines and the JavaScript wrappers for their names.
//!
//! Slots live on the thread that created the context. A realm drop drops those
//! slots. A hot reload does not: the canvas object stays, and so does its
//! context.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use yuzuko_core::op::OpError;
use yuzuko_window::{WebGlHooks, install_webgl_hooks};

use crate::engine::Engine;
use crate::objects::GlName;

const CONTEXT_LOST_WEBGL: u32 = 0x9242;
const MAX_BUFFER: usize = 256 * 1024 * 1024;

struct Slot {
  engine: Engine,
  wrappers: HashMap<(u8, u64), v8::Global<v8::Object>>,
}

thread_local! {
  static SLOTS: RefCell<HashMap<u64, Slot>> = RefCell::new(HashMap::new());
}

pub(crate) fn ensure_hooks() {
  install_webgl_hooks(WebGlHooks {
    get_context: crate::api::get_context,
    resized,
    dispose,
  });
}

pub(crate) fn clear() {
  SLOTS.with(|slots| slots.borrow_mut().clear());
}

pub(crate) fn insert(id: u64, engine: Engine) {
  SLOTS.with(|slots| {
    slots.borrow_mut().insert(
      id,
      Slot {
        engine,
        wrappers: HashMap::new(),
      },
    );
  });
}

pub(crate) fn alive(id: u64) -> bool {
  SLOTS.with(|slots| slots.borrow().contains_key(&id))
}

pub(crate) fn with_engine<R>(
  id: u64,
  body: impl FnOnce(&mut Engine) -> R,
) -> Option<R> {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let slot = slots.get_mut(&id)?;
    Some(body(&mut slot.engine))
  })
}

pub(crate) fn take_error(id: u64, reported: &Cell<bool>) -> u32 {
  if let Some(error) = with_engine(id, |engine| engine.error()) {
    return error;
  }
  if reported.replace(true) {
    0
  } else {
    CONTEXT_LOST_WEBGL
  }
}

pub(crate) fn stored_dimension(value: f64) -> u32 {
  if value.is_finite() && value >= 0.0 && value <= f64::from(u32::MAX) {
    value as u32
  } else {
    0
  }
}

pub(crate) fn remember(
  scope: &mut v8::PinScope,
  id: u64,
  kind: u8,
  key: u64,
  object: v8::Local<v8::Object>,
) {
  if key == 0 {
    return;
  }
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    slot
      .wrappers
      .insert((kind, key), v8::Global::new(scope, object));
  });
}

pub(crate) fn forget(id: u64, kind: u8, key: u64) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    slot.wrappers.remove(&(kind, key));
  });
}

pub(crate) fn cached<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
  kind: u8,
  key: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  if key == 0 {
    return None;
  }
  SLOTS.with(|slots| {
    let slots = slots.borrow();
    let global = slots.get(&id)?.wrappers.get(&(kind, key))?;
    Some(v8::Local::new(scope, global))
  })
}

pub(crate) enum ObjectRef {
  Null,
  Key(u64),
  Foreign,
}

pub(crate) fn object_ref<T>(
  scope: &mut v8::PinScope,
  canvas: u64,
  value: v8::Local<v8::Value>,
  expected: &'static str,
) -> Result<ObjectRef, OpError>
where
  T: GlName + 'static,
{
  if value.is_null_or_undefined() {
    return Ok(ObjectRef::Null);
  }
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(expected))?;
  let Some(host) = (unsafe { yuzuko_core::op::host_ref::<T>(scope, object) })
  else {
    return Err(OpError::type_(expected));
  };
  let (owner, key) = host.get().parts();
  if owner != canvas {
    return Ok(ObjectRef::Foreign);
  }
  Ok(ObjectRef::Key(key))
}

/// `None` when `value` is not this context's live name. Does not throw.
pub(crate) fn owned_key<T>(
  scope: &mut v8::PinScope,
  canvas: u64,
  value: v8::Local<v8::Value>,
) -> Option<u64>
where
  T: GlName + 'static,
{
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let host = unsafe { yuzuko_core::op::host_ref::<T>(scope, object) }?;
  let (owner, key) = host.get().parts();
  (owner == canvas).then_some(key)
}

pub(crate) fn copy_source(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  if value.is_null_or_undefined() {
    return Ok(Vec::new());
  }
  if v8::Local::<v8::SharedArrayBuffer>::try_from(value).is_ok() {
    return Err(OpError::type_(
      "A SharedArrayBuffer is not a WebGL buffer source",
    ));
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    return copy_view(scope, view);
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    return copy_array(buffer);
  }
  Err(OpError::type_("Expected a BufferSource"))
}

fn copy_view(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::ArrayBufferView>,
) -> Result<Vec<u8>, OpError> {
  let Some(buffer) = view.buffer(scope) else {
    return Err(OpError::type_("The buffer is detached"));
  };
  if buffer.was_detached() {
    return Err(OpError::type_("The buffer is detached"));
  }
  let length = view.byte_length();
  if length > MAX_BUFFER {
    return Err(OpError::type_("The buffer is too large"));
  }
  let mut bytes = vec![0u8; length];
  if length > 0 && view.copy_contents(&mut bytes) != length {
    return Err(OpError::type_("The buffer is detached"));
  }
  Ok(bytes)
}

fn copy_array(buffer: v8::Local<v8::ArrayBuffer>) -> Result<Vec<u8>, OpError> {
  if buffer.was_detached() {
    return Err(OpError::type_("The buffer is detached"));
  }
  let length = buffer.byte_length();
  if length > MAX_BUFFER {
    return Err(OpError::type_("The buffer is too large"));
  }
  if length == 0 {
    return Ok(Vec::new());
  }
  let store = buffer.get_backing_store();
  let Some(data) = store.data() else {
    return Err(OpError::type_("The buffer is detached"));
  };
  if store.byte_length() < length {
    return Err(OpError::type_("The buffer is detached"));
  }
  let mut bytes = vec![0u8; length];
  // Safety: `length` fits the destination and the backing store. `buffer`
  // keeps the store alive for this copy.
  unsafe {
    std::ptr::copy_nonoverlapping(
      data.as_ptr().cast::<u8>(),
      bytes.as_mut_ptr(),
      length,
    );
  }
  Ok(bytes)
}

pub(crate) fn write_bytes(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::ArrayBufferView>,
  bytes: &[u8],
) -> Result<(), OpError> {
  if view
    .buffer(scope)
    .is_none_or(|buffer| buffer.was_detached())
  {
    return Err(OpError::type_("The buffer is detached"));
  }
  if bytes.len() > view.byte_length() {
    return Err(OpError::type_("The buffer is too small"));
  }
  if bytes.is_empty() {
    return Ok(());
  }
  let data = view.data();
  if data.is_null() {
    return Err(OpError::type_("The buffer is detached"));
  }
  // Safety: `bytes.len()` is within the view. `data()` includes the view's
  // byte offset, and `view` keeps the store alive.
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      data.cast::<u8>(),
      bytes.len(),
    );
  }
  Ok(())
}

fn resized(id: u64, width: f64, height: f64) {
  let _ = with_engine(id, |engine| {
    engine.resize(stored_dimension(width), stored_dimension(height));
  });
}

fn dispose(id: u64) {
  SLOTS.with(|slots| {
    slots.borrow_mut().remove(&id);
  });
}

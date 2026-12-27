//! Per-canvas WebGL engines and the JavaScript wrappers for their names.
//!
//! Slots live on the thread that created the context. A realm drop drops those
//! slots. A hot reload does not: the canvas object stays, and so does its
//! context.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use yuzuko_core::op::OpError;
use yuzuko_window::{WebGlHooks, install_webgl_hooks};

use crate::engine::{Attrs, Engine};
use crate::objects::GlName;

const CONTEXT_LOST_WEBGL: u32 = 0x9242;
const INVALID_OPERATION: u32 = 0x0502;
const MAX_BUFFER: usize = 256 * 1024 * 1024;
/// The fewest object wrappers worth sweeping.
const MIN_SWEEP: usize = 64;

/// The wrapper of one object name.
///
/// Every binding and attachment goes through [`object_ref`], which holds the
/// wrapper. So a name the context refers to has a held wrapper, and a sweep
/// lets go of the ones it no longer refers to.
struct Wrapper {
  held: Option<v8::Global<v8::Object>>,
  weak: v8::Weak<v8::Object>,
}

struct Slot {
  engine: Option<Engine>,
  version: u8,
  width: u32,
  height: u32,
  attrs: Attrs,
  lost: bool,
  /// `CONTEXT_LOST_WEBGL` is reported once per loss. Restore clears it.
  lost_reported: bool,
  extensions: HashMap<&'static str, v8::Global<v8::Object>>,
  enabled: Vec<&'static str>,
  wrappers: HashMap<(u8, u64), Wrapper>,
  /// The wrapper count that starts the next sweep.
  sweep_at: usize,
}

thread_local! {
  static SLOTS: RefCell<HashMap<u64, Slot>> = RefCell::new(HashMap::new());
}

pub(crate) fn ensure_hooks() {
  install_webgl_hooks(WebGlHooks {
    get_context: crate::api::get_context,
    resized,
    dispose,
    present_request: crate::present::present_request,
    stage: crate::present::stage,
    present: crate::present::present,
    discard_staged: crate::present::discard_staged,
    presented: crate::present::presented,
    image: crate::binding::canvas_image,
    image_later: crate::binding::canvas_later,
  });
  yuzuko_window::set_remote_gl_prepare(crate::present::apply_present_acks);
  yuzuko_window::set_remote_gl_copy(crate::present::copy_worker_frame);
  yuzuko_window::set_remote_gl_deliver(crate::present::deliver_remote);
}

pub(crate) fn clear() {
  SLOTS.with(|slots| slots.borrow_mut().clear());
  crate::epoch::clear();
}

pub(crate) fn insert(id: u64, engine: Engine) {
  let version = engine.version;
  let width = engine.width;
  let height = engine.height;
  let attrs = engine.attrs;
  SLOTS.with(|slots| {
    slots.borrow_mut().insert(
      id,
      Slot {
        engine: Some(engine),
        version,
        width,
        height,
        attrs,
        lost: false,
        lost_reported: false,
        extensions: HashMap::new(),
        enabled: Vec::new(),
        wrappers: HashMap::new(),
        sweep_at: MIN_SWEEP,
      },
    );
  });
  crate::epoch::insert(id);
}

pub(crate) fn alive(id: u64) -> bool {
  SLOTS.with(|slots| {
    slots
      .borrow()
      .get(&id)
      .is_some_and(|slot| !slot.lost && slot.engine.is_some())
  })
}

pub(crate) fn context_attrs(id: u64) -> Option<Attrs> {
  SLOTS.with(|slots| slots.borrow().get(&id).map(|slot| slot.attrs))
}

pub(crate) fn with_engine<R>(
  id: u64,
  body: impl FnOnce(&mut Engine) -> R,
) -> Option<R> {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let slot = slots.get_mut(&id)?;
    if slot.lost {
      return None;
    }
    // The wrapper stays while an unbound framebuffer still attaches the
    // name. Drop it only after that record is gone.
    let (result, forgotten) = {
      let engine = slot.engine.as_mut()?;
      let result = body(engine);
      (result, engine.take_forgotten())
    };
    for (kind, key) in forgotten {
      slot.wrappers.remove(&(kind, key));
    }
    Some(result)
  })
}

pub(crate) fn take_error(id: u64, reported: &Cell<bool>) -> u32 {
  let found = SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let slot = slots.get_mut(&id)?;
    if slot.lost || slot.engine.is_none() {
      if slot.lost_reported {
        return Some(0);
      }
      slot.lost_reported = true;
      return Some(CONTEXT_LOST_WEBGL);
    }
    slot.engine.as_mut().map(|engine| engine.error())
  });
  match found {
    Some(error) => error,
    None => {
      if reported.replace(true) {
        0
      } else {
        CONTEXT_LOST_WEBGL
      }
    }
  }
}

pub(crate) fn cached_extension<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
  name: &'static str,
) -> Option<v8::Local<'s, v8::Object>> {
  SLOTS.with(|slots| {
    let slots = slots.borrow();
    let global = slots.get(&id)?.extensions.get(name)?;
    Some(v8::Local::new(scope, global))
  })
}

pub(crate) fn remember_extension(
  scope: &mut v8::PinScope,
  id: u64,
  name: &'static str,
  object: v8::Local<v8::Object>,
) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    slot.extensions.insert(name, v8::Global::new(scope, object));
  });
}

pub(crate) fn note_enabled(id: u64, name: &'static str) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    if !slot.enabled.contains(&name) {
      slot.enabled.push(name);
    }
  });
}

/// Drops the GPU resources and fires `webglcontextlost` on the calling stack.
///
/// A listener that does not cancel the event is followed by
/// `webglcontextrestored` on that same stack. A second loss while the context
/// is already lost does nothing.
pub(crate) fn is_lost(id: u64) -> bool {
  SLOTS.with(|slots| slots.borrow().get(&id).is_some_and(|slot| slot.lost))
}

pub(crate) fn lose_context(
  scope: &mut v8::PinScope,
  id: u64,
  canvas: &v8::Weak<v8::Object>,
) {
  let newly = SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return false;
    };
    if slot.lost {
      return false;
    }
    slot.engine = None;
    slot.lost = true;
    slot.lost_reported = false;
    true
  });
  if !newly {
    return;
  }
  let Some(target) = canvas_local(scope, canvas) else {
    return;
  };
  let kept = !dispatch_canvas(scope, target, "webglcontextlost", true);
  if !kept {
    restore_now(scope, id, canvas);
  }
}

/// Restores a lost context. A live context records `INVALID_OPERATION`.
pub(crate) fn restore_context(
  scope: &mut v8::PinScope,
  id: u64,
  canvas: &v8::Weak<v8::Object>,
) {
  let lost = SLOTS.with(|slots| slots.borrow().get(&id).map(|slot| slot.lost));
  match lost {
    Some(true) => restore_now(scope, id, canvas),
    Some(false) => {
      let _ = with_engine(id, |engine| engine.set_error(INVALID_OPERATION));
    }
    None => {}
  }
}

fn restore_now(
  scope: &mut v8::PinScope,
  id: u64,
  canvas: &v8::Weak<v8::Object>,
) {
  let prep = SLOTS.with(|slots| {
    let slots = slots.borrow();
    let slot = slots.get(&id)?;
    if !slot.lost {
      return None;
    }
    Some((
      slot.version,
      slot.width,
      slot.height,
      slot.attrs,
      slot.enabled.clone(),
    ))
  });
  let Some((version, width, height, attrs, enabled)) = prep else {
    return;
  };
  let Ok(mut engine) = Engine::create(version, width, height, attrs) else {
    return;
  };
  engine.set_canvas_id(id);
  for name in &enabled {
    engine.enable_extension(name);
  }
  let stored = SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return false;
    };
    if !slot.lost {
      return false;
    }
    slot.engine = Some(engine);
    slot.lost = false;
    slot.lost_reported = false;
    true
  });
  if !stored {
    return;
  }
  // Names created before the loss are not names of this context.
  crate::epoch::bump(id);
  let Some(target) = canvas_local(scope, canvas) else {
    return;
  };
  let _ = dispatch_canvas(scope, target, "webglcontextrestored", false);
}

fn canvas_local<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  canvas: &v8::Weak<v8::Object>,
) -> Option<v8::Local<'s, v8::Object>> {
  let view: &v8::PinScope<'s, '_, ()> = scope;
  canvas.clone().to_local(view)
}

/// Returns whether the event was not canceled.
fn dispatch_canvas(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  type_name: &str,
  cancelable: bool,
) -> bool {
  let event = crate::objects::WebGLContextEvent::trusted(type_name, cancelable);
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
  yuzuko_dom::define_is_trusted(scope, object);
  yuzuko_dom::dispatch(scope, target, object).unwrap_or(false)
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
    sweep(scope, slot);
    let weak = v8::Weak::new(scope, object);
    slot
      .wrappers
      .insert((kind, key), Wrapper { held: None, weak });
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
    let wrapper = slots.get(&id)?.wrappers.get(&(kind, key))?;
    match wrapper.held.as_ref() {
      Some(held) => Some(v8::Local::new(scope, held)),
      None => wrapper.weak.to_local(scope),
    }
  })
}

/// Holds the wrapper of `key`, which the caller is about to use.
fn hold(
  scope: &mut v8::PinScope,
  id: u64,
  key: u64,
  object: v8::Local<v8::Object>,
) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    for kind in
      crate::objects::KIND_BUFFER..=crate::objects::KIND_TRANSFORM_FEEDBACK
    {
      if let Some(wrapper) = slot.wrappers.get_mut(&(kind, key))
        && wrapper.held.is_none()
        && wrapper.weak.to_local(scope) == Some(object)
      {
        wrapper.held = Some(v8::Global::new(scope, object));
      }
    }
  });
}

/// Lets go of the wrappers of names the context no longer refers to, and
/// deletes the names whose wrapper was collected.
fn sweep(scope: &mut v8::PinScope, slot: &mut Slot) {
  if slot.wrappers.len() < slot.sweep_at || slot.lost {
    return;
  }
  let Some(engine) = slot.engine.as_mut() else {
    return;
  };
  let mut collected = Vec::new();
  for ((kind, key), wrapper) in &mut slot.wrappers {
    if engine.references(*kind, *key) {
      continue;
    }
    wrapper.held = None;
    if wrapper.weak.to_local(scope).is_none() {
      collected.push((*kind, *key));
    }
  }
  for (kind, key) in collected {
    slot.wrappers.remove(&(kind, key));
    for buffer in engine.delete_unreferenced(kind, key) {
      slot.wrappers.remove(&(crate::objects::KIND_BUFFER, buffer));
    }
  }
  for name in engine.take_forgotten() {
    slot.wrappers.remove(&name);
  }
  slot.sweep_at = (slot.wrappers.len() * 2).max(MIN_SWEEP);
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
  let name = host.get();
  let (owner, key) = name.parts();
  if owner != canvas || name.epoch() != crate::epoch::current(canvas) {
    return Ok(ObjectRef::Foreign);
  }
  hold(scope, canvas, key, object);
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
  let name = host.get();
  let (owner, key) = name.parts();
  (owner == canvas && name.epoch() == crate::epoch::current(canvas))
    .then_some(key)
}

pub(crate) fn is_buffer_source(
  _scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  v8::Local::<v8::ArrayBufferView>::try_from(value).is_ok()
    || v8::Local::<v8::ArrayBuffer>::try_from(value).is_ok()
    || v8::Local::<v8::SharedArrayBuffer>::try_from(value).is_ok()
}

pub(crate) fn copy_source(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  if value.is_null_or_undefined() {
    return Ok(Vec::new());
  }
  if let Ok(shared) = v8::Local::<v8::SharedArrayBuffer>::try_from(value) {
    return copy_shared(shared);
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
  // A view of a SharedArrayBuffer has no ArrayBuffer. `copy_contents` still
  // reads those bytes. A detached ArrayBuffer view reports that here.
  if view
    .buffer(scope)
    .is_some_and(|buffer| buffer.was_detached())
  {
    return Err(OpError::type_("The buffer is detached"));
  }
  let length = view.byte_length();
  if length > MAX_BUFFER {
    return Err(OpError::type_("The buffer is too large"));
  }
  let bytes = yuzuko_core::view_bytes(view);
  if bytes.len() != length {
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

fn copy_shared(
  buffer: v8::Local<v8::SharedArrayBuffer>,
) -> Result<Vec<u8>, OpError> {
  let length = buffer.byte_length();
  if length > MAX_BUFFER {
    return Err(OpError::type_("The buffer is too large"));
  }
  if length == 0 {
    return Ok(Vec::new());
  }
  let Some(data) = buffer.data() else {
    return Err(OpError::type_("The buffer is detached"));
  };
  let mut bytes = vec![0u8; length];
  // Safety: `length` is the buffer's byte length, and `buffer` keeps the
  // store alive for this copy.
  unsafe {
    std::ptr::copy_nonoverlapping(
      data.as_ptr().cast::<u8>(),
      bytes.as_mut_ptr(),
      length,
    );
  }
  Ok(bytes)
}

pub(crate) fn write_bytes_at(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::ArrayBufferView>,
  byte_offset: usize,
  bytes: &[u8],
) -> Result<(), OpError> {
  if view
    .buffer(scope)
    .is_none_or(|buffer| buffer.was_detached())
  {
    return Err(OpError::type_("The buffer is detached"));
  }
  if byte_offset.saturating_add(bytes.len()) > view.byte_length() {
    return Err(OpError::type_("The buffer is too small"));
  }
  if bytes.is_empty() {
    return Ok(());
  }
  let data = view.data();
  if data.is_null() {
    return Err(OpError::type_("The buffer is detached"));
  }
  // Safety: the range fits the view. `data()` is the view's first byte, and
  // `view` keeps the store alive.
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      data.cast::<u8>().add(byte_offset),
      bytes.len(),
    );
  }
  Ok(())
}

fn resized(id: u64, width: f64, height: f64) {
  let width = yuzuko_window::stored_dimension(width);
  let height = yuzuko_window::stored_dimension(height);
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    slot.width = width;
    slot.height = height;
    if slot.lost {
      return;
    }
    if let Some(engine) = slot.engine.as_mut() {
      engine.resize(width, height);
    }
  });
}

fn dispose(id: u64) {
  SLOTS.with(|slots| {
    slots.borrow_mut().remove(&id);
  });
  crate::epoch::remove(id);
  crate::present::forget(id);
}

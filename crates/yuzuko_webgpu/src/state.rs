//! WebGPU devices on one thread. They share that thread's leaked wgpu device.
//! The main realm uses the process device. A dedicated worker uses its own.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::ThreadId;

use yuzuko_core::op::OpError;

pub struct Handle {
  pub device: wgpu::Device,
  pub queue: wgpu::Queue,
  pub lost: Arc<AtomicBool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
  Validation,
  OutOfMemory,
  Internal,
}

impl ScopeKind {
  pub fn error_filter(self) -> wgpu::ErrorFilter {
    match self {
      Self::Validation => wgpu::ErrorFilter::Validation,
      Self::OutOfMemory => wgpu::ErrorFilter::OutOfMemory,
      Self::Internal => wgpu::ErrorFilter::Internal,
    }
  }
}

pub struct ScopeCapture {
  pub kind: ScopeKind,
  pub message: String,
}

pub struct ErrorScope {
  pub kind: ScopeKind,
  pub synthetic: Option<String>,
  /// A wgpu error taken while this scope was moved out from under another
  /// device. The re-pushed guard is empty.
  pub captured: Option<ScopeCapture>,
  /// The wgpu guard was popped when the device was destroyed. `popErrorScope`
  /// still resolves `null`, and the scope no longer captures later errors.
  pub released: bool,
}

/// Guards for every JavaScript device, in the order they were pushed.
///
/// The process has one wgpu device, so a scope has to be popped newest
/// first even when several JavaScript devices still hold scopes. Dropping a
/// device's guard vector oldest-first panics inside wgpu.
struct ScopeStack {
  guards: Vec<(u64, wgpu::ErrorScopeGuard)>,
}

impl Drop for ScopeStack {
  fn drop(&mut self) {
    while let Some((_, guard)) = self.guards.pop() {
      drop(guard.pop());
    }
  }
}

pub struct DisplacedScope {
  pub id: u64,
  pub guard: wgpu::ErrorScopeGuard,
  pub kind: ScopeKind,
}

/// Newer scopes from other devices, newest first.
///
/// Drop pops these guards before the caller's own guard. wgpu panics if an
/// older scope is popped first.
pub struct DisplacedScopes {
  items: Vec<DisplacedScope>,
}

impl DisplacedScopes {
  fn push(&mut self, item: DisplacedScope) {
    self.items.push(item);
  }

  fn taken(&self, id: u64) -> usize {
    self.items.iter().filter(|item| item.id == id).count()
  }

  pub fn take(&mut self) -> Vec<DisplacedScope> {
    std::mem::take(&mut self.items)
  }
}

impl Drop for DisplacedScopes {
  fn drop(&mut self) {
    for item in self.items.drain(..) {
      drop(item.guard.pop());
    }
  }
}

pub struct PoppedScope {
  /// Dropped before `guard`.
  pub displaced: DisplacedScopes,
  /// `None` when `destroy` already popped the wgpu scope.
  pub guard: Option<wgpu::ErrorScopeGuard>,
  pub kind: ScopeKind,
  pub synthetic: Option<String>,
  pub captured: Option<ScopeCapture>,
}

pub struct LiveDevice {
  pub device: wgpu::Device,
  pub queue: wgpu::Queue,
  pub lost: Arc<AtomicBool>,
  pub lost_promise: v8::Global<v8::Promise>,
  pub lost_resolver: v8::Global<v8::PromiseResolver>,
  pub scopes: Vec<ErrorScope>,
  pub queue_object: Option<v8::Global<v8::Object>>,
  pub features_object: Option<v8::Global<v8::Object>>,
  pub limits_object: Option<v8::Global<v8::Object>>,
  pub adapter_info: Option<v8::Global<v8::Object>>,
  pub owner: Option<String>,
  /// Feature-level defaults, raised by own `requiredLimits` properties.
  pub reported_limits: Vec<f64>,
  /// `maxBufferSize` from `reported_limits`.
  pub max_buffer_size: f64,
  /// `maxImmediateSize` from `reported_limits`. The core default is 0.
  pub max_immediate_size: u32,
  /// The device lists `core-features-and-limits`.
  pub has_core_features: bool,
  /// Compatibility-defaulting device without `core-features-and-limits`.
  /// A core-defaulting device that merely lacks the feature does not.
  pub enforce_compat: bool,
  /// `None` lists the shared device's WebGPU features.
  /// `Some` lists exactly these names.
  pub feature_names: Option<Vec<String>>,
  /// Limits used for texture and encoder checks. Core devices keep the
  /// shared wgpu limits. A compatibility device uses its reported limits.
  pub validation_limits: wgpu::Limits,
}

#[derive(Clone, Copy)]
pub enum CachedObject {
  Features,
  Limits,
  AdapterInfo,
}

thread_local! {
  static DEVICES: RefCell<HashMap<u64, LiveDevice>> =
    RefCell::new(HashMap::new());
  static SCOPES: RefCell<ScopeStack> =
    const { RefCell::new(ScopeStack { guards: Vec::new() }) };
}

static NEXT_DEVICE: AtomicU64 = AtomicU64::new(1);

pub fn next_device_id() -> u64 {
  NEXT_DEVICE.fetch_add(1, Ordering::Relaxed)
}

pub fn insert(id: u64, live: LiveDevice) {
  DEVICES.with(|devices| {
    devices.borrow_mut().insert(id, live);
  });
}

pub fn reported_limit(id: u64, index: usize) -> Result<f64, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    live
      .reported_limits
      .get(index)
      .copied()
      .ok_or_else(|| OpError::type_("The limit is unknown"))
  })
}

pub fn max_immediate_size(id: u64) -> Result<u32, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    Ok(live.max_immediate_size)
  })
}

/// The JavaScript device lists `immediates`. A core device lists it when the
/// shared device was created with the feature. A compatibility device lists
/// it only when the script requested that name.
pub fn has_immediates(id: u64) -> Result<bool, OpError> {
  match feature_names(id)? {
    Some(names) => Ok(names.iter().any(|name| name == "immediates")),
    None => {
      let device = wgpu_device(id)?;
      Ok(device.features().contains(wgpu::Features::IMMEDIATES))
    }
  }
}

pub fn max_buffer_size(id: u64) -> Result<f64, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    Ok(live.max_buffer_size)
  })
}

pub fn has_core_features(id: u64) -> bool {
  DEVICES.with(|devices| {
    devices
      .borrow()
      .get(&id)
      .is_some_and(|live| live.has_core_features)
  })
}

/// Host compatibility checks. False for every core-defaulting device.
pub fn enforce_compat(id: u64) -> bool {
  DEVICES.with(|devices| {
    devices
      .borrow()
      .get(&id)
      .is_some_and(|live| live.enforce_compat)
  })
}

pub fn feature_names(id: u64) -> Result<Option<Vec<String>>, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    Ok(live.feature_names.clone())
  })
}

pub fn validation_limits(id: u64) -> Result<wgpu::Limits, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    Ok(live.validation_limits.clone())
  })
}

pub fn handle(id: u64) -> Result<Handle, OpError> {
  let handle = backing(id)?;
  if handle.lost.load(Ordering::SeqCst) {
    return Err(device_lost_error());
  }
  Ok(handle)
}

/// The wgpu device for this JavaScript device, including after `destroy`.
/// A factory uses it so a lost device still returns an object.
pub fn backing(id: u64) -> Result<Handle, OpError> {
  let handle = DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    Ok(Handle {
      device: live.device.clone(),
      queue: live.queue.clone(),
      lost: Arc::clone(&live.lost),
    })
  })?;
  note_gpu_entry();
  Ok(handle)
}

pub fn lost_promise(id: u64) -> Option<v8::Global<v8::Promise>> {
  DEVICES.with(|devices| {
    devices
      .borrow()
      .get(&id)
      .map(|live| v8::Global::clone(&live.lost_promise))
  })
}

pub fn destroy(scope: &mut v8::PinScope, id: u64) {
  let resolver = DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let live = devices.get_mut(&id)?;
    if live.lost.swap(true, Ordering::SeqCst) {
      return None;
    }
    Some(live.lost_resolver.clone())
  });
  let Some(resolver) = resolver else {
    return;
  };
  let resolver = v8::Local::new(scope, &resolver);
  let info = lost_info(scope, "destroyed");
  resolver.resolve(scope, info);
}

pub fn push_scope(
  id: u64,
  guard: wgpu::ErrorScopeGuard,
  kind: ScopeKind,
) -> Result<(), OpError> {
  // A lost device can still push. `popErrorScope` resolves `null`, and an
  // async pipeline creation has to resolve instead of rejecting.
  DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let live = devices.get_mut(&id).ok_or_else(device_lost_error)?;
    live.scopes.push(ErrorScope {
      kind,
      synthetic: None,
      captured: None,
      released: false,
    });
    Ok(())
  })?;
  SCOPES.with(|scopes| {
    scopes.borrow_mut().guards.push((id, guard));
  });
  Ok(())
}

/// Pushes a wgpu scope for a JavaScript scope that is already on the stack.
pub fn repush_scope(id: u64, kind: ScopeKind) -> Result<(), OpError> {
  let device = wgpu_device(id)?;
  let guard = device.push_error_scope(kind.error_filter());
  SCOPES.with(|scopes| {
    scopes.borrow_mut().guards.push((id, guard));
  });
  Ok(())
}

/// Records `capture` on the scope `depth_from_top` below the newest.
/// The first error wins.
pub fn store_captured(id: u64, depth_from_top: usize, capture: ScopeCapture) {
  DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let Some(live) = devices.get_mut(&id) else {
      return;
    };
    let Some(index) = live.scopes.len().checked_sub(depth_from_top + 1) else {
      return;
    };
    if let Some(scope) = live.scopes.get_mut(index)
      && scope.captured.is_none()
    {
      scope.captured = Some(capture);
    }
  });
}

/// The wgpu device, including after `destroy`. Error scopes still have to be
/// popped, because every JavaScript device shares one wgpu device.
pub fn wgpu_device(id: u64) -> Result<wgpu::Device, OpError> {
  DEVICES.with(|devices| {
    devices
      .borrow()
      .get(&id)
      .map(|live| live.device.clone())
      .ok_or_else(device_lost_error)
  })
}

pub fn device_is_lost(id: u64) -> bool {
  DEVICES.with(|devices| {
    devices
      .borrow()
      .get(&id)
      .is_none_or(|live| live.lost.load(Ordering::SeqCst))
  })
}

pub fn has_device_guard(id: u64) -> bool {
  SCOPES
    .with(|scopes| scopes.borrow().guards.iter().any(|(owner, _)| *owner == id))
}

/// Pop the newest JavaScript scope. `destroy` already popped its wgpu guard,
/// so the caller resolves `null` and must not pop again.
fn pop_released_scope(id: u64) -> Result<PoppedScope, OpError> {
  let none =
    || OpError::dom("OperationError", "There is no error scope on the stack");
  let scope = DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let live = devices.get_mut(&id).ok_or_else(device_lost_error)?;
    if !live.scopes.last().is_some_and(|scope| scope.released) {
      return Err(none());
    }
    live.scopes.pop().ok_or_else(none)
  })?;
  Ok(PoppedScope {
    displaced: DisplacedScopes { items: Vec::new() },
    guard: None,
    kind: scope.kind,
    synthetic: scope.synthetic,
    captured: scope.captured,
  })
}

fn mark_newest_unreleased(id: u64) {
  DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let Some(live) = devices.get_mut(&id) else {
      return;
    };
    if let Some(scope) =
      live.scopes.iter_mut().rev().find(|scope| !scope.released)
    {
      scope.released = true;
    }
  });
}

fn unreleased_kind(id: u64, depth_from_top: usize) -> Option<ScopeKind> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id)?;
    let count = live.scopes.iter().filter(|scope| !scope.released).count();
    let index = count.checked_sub(depth_from_top + 1)?;
    live
      .scopes
      .iter()
      .filter(|scope| !scope.released)
      .nth(index)
      .map(|scope| scope.kind)
  })
}

/// Take this device's newest wgpu guard without removing the JavaScript
/// scope. Newer guards from other devices come back in `displaced`.
fn take_top_guard(
  id: u64,
) -> Result<(wgpu::ErrorScopeGuard, DisplacedScopes), OpError> {
  let none =
    || OpError::dom("OperationError", "There is no error scope on the stack");
  let mut displaced = DisplacedScopes { items: Vec::new() };
  let guard = loop {
    let Some((owner, guard)) =
      SCOPES.with(|scopes| scopes.borrow_mut().guards.pop())
    else {
      return Err(none());
    };
    if owner == id {
      break guard;
    }
    let taken = displaced.taken(owner);
    let Some(kind) = unreleased_kind(owner, taken) else {
      // The device is gone. This guard is the newest one, so pop it now.
      drop(guard.pop());
      continue;
    };
    displaced.push(DisplacedScope {
      id: owner,
      guard,
      kind,
    });
  };
  Ok((guard, displaced))
}

pub fn pop_scope(id: u64) -> Result<PoppedScope, OpError> {
  let none =
    || OpError::dom("OperationError", "There is no error scope on the stack");
  let released = DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    Ok(live.scopes.last().map(|scope| scope.released))
  })?;
  let Some(released) = released else {
    return Err(none());
  };
  if released {
    return pop_released_scope(id);
  }
  // One wgpu device, so every JavaScript scope shares one stack. Pop newer
  // scopes from other devices first. The caller saves their errors and
  // pushes those scopes again.
  let (guard, displaced) = take_top_guard(id)?;
  let (kind, synthetic, captured) = DEVICES
    .with(|devices| {
      devices.borrow_mut().get_mut(&id).and_then(|live| {
        let index = live.scopes.iter().rposition(|scope| !scope.released)?;
        let scope = live.scopes.remove(index);
        Some((scope.kind, scope.synthetic, scope.captured))
      })
    })
    .ok_or_else(none)?;
  Ok(PoppedScope {
    displaced,
    guard: Some(guard),
    kind,
    synthetic,
    captured,
  })
}

/// Pop this device's wgpu guards and keep the JavaScript scopes. A later
/// `popErrorScope` resolves `null`. The guards no longer capture errors for
/// every other device that shares this wgpu device.
pub fn release_top_guard(id: u64) -> Result<PoppedScope, OpError> {
  let (guard, displaced) = take_top_guard(id)?;
  mark_newest_unreleased(id);
  Ok(PoppedScope {
    displaced,
    guard: Some(guard),
    kind: ScopeKind::Validation,
    synthetic: None,
    captured: None,
  })
}

/// Record one validation error on the device timeline.
///
/// The innermost validation scope keeps the first synthetic message. A later
/// error for that scope is dropped. With no matching scope, the error is
/// uncaptured.
pub fn report_validation(id: u64, message: &str) {
  report_synthetic(id, ScopeKind::Validation, message);
}

pub fn report_out_of_memory(id: u64, message: &str) {
  report_synthetic(id, ScopeKind::OutOfMemory, message);
}

fn report_synthetic(id: u64, kind: ScopeKind, message: &str) {
  let captured = DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let Some(live) = devices.get_mut(&id) else {
      return false;
    };
    if live.lost.load(Ordering::SeqCst) {
      return false;
    }
    for scope in live.scopes.iter_mut().rev() {
      if scope.kind != kind {
        continue;
      }
      if scope.synthetic.is_none() {
        scope.synthetic = Some(message.to_string());
      }
      return true;
    }
    false
  });
  if !captured {
    let kind = match kind {
      ScopeKind::Validation => UncapturedKind::Validation,
      ScopeKind::OutOfMemory => UncapturedKind::OutOfMemory,
      ScopeKind::Internal => UncapturedKind::Internal,
    };
    queue_uncaptured(kind, message.to_string());
  }
}

pub fn queue_object(id: u64) -> Result<v8::Global<v8::Object>, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    live
      .queue_object
      .clone()
      .ok_or_else(|| OpError::dom("InvalidStateError", "The GPU queue is gone"))
  })
}

pub fn cached_object(
  id: u64,
  kind: CachedObject,
) -> Result<Option<v8::Global<v8::Object>>, OpError> {
  DEVICES.with(|devices| {
    let devices = devices.borrow();
    let live = devices.get(&id).ok_or_else(device_lost_error)?;
    if live.lost.load(Ordering::SeqCst) {
      return Err(device_lost_error());
    }
    let slot = match kind {
      CachedObject::Features => &live.features_object,
      CachedObject::Limits => &live.limits_object,
      CachedObject::AdapterInfo => &live.adapter_info,
    };
    Ok(slot.clone())
  })
}

/// Stores `object` the first time. A later call returns the stored object.
pub fn store_cached(
  id: u64,
  kind: CachedObject,
  object: v8::Global<v8::Object>,
) -> Result<v8::Global<v8::Object>, OpError> {
  DEVICES.with(|devices| {
    let mut devices = devices.borrow_mut();
    let live = devices.get_mut(&id).ok_or_else(device_lost_error)?;
    if live.lost.load(Ordering::SeqCst) {
      return Err(device_lost_error());
    }
    let slot = match kind {
      CachedObject::Features => &mut live.features_object,
      CachedObject::Limits => &mut live.limits_object,
      CachedObject::AdapterInfo => &mut live.adapter_info,
    };
    if slot.is_none() {
      *slot = Some(object);
    }
    slot.clone().ok_or_else(device_lost_error)
  })
}

pub fn clear() {
  SCOPES.with(|scopes| {
    let mut scopes = scopes.borrow_mut();
    while let Some((_, guard)) = scopes.guards.pop() {
      drop(guard.pop());
    }
  });
  DEVICES.with(|devices| devices.borrow_mut().clear());
  WRAPPERS.with(|wrappers| wrappers.borrow_mut().clear());
  pending_errors().clear();
}

/// Drops devices created by a module this reload evaluates again.
///
/// The lost promise is not resolved. Later use reports the device as lost,
/// the same way [`clear`] drops the map.
pub fn drop_reloaded() {
  DEVICES.with(|devices| {
    devices.borrow_mut().retain(|_, live| {
      live
        .owner
        .as_deref()
        .is_none_or(|owner| !yuzuko_core::module_reloaded(owner))
    });
  });
}

fn lost_info<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  reason: &str,
) -> v8::Local<'s, v8::Value> {
  let object = v8::Object::new(scope);
  let reason_key = v8::String::new(scope, "reason").unwrap();
  let reason_value = v8::String::new(scope, reason).unwrap();
  let _ =
    object.create_data_property(scope, reason_key.into(), reason_value.into());
  let message_key = v8::String::new(scope, "message").unwrap();
  let message = v8::String::new(scope, "The device was destroyed").unwrap();
  let _ =
    object.create_data_property(scope, message_key.into(), message.into());
  object.into()
}

pub(crate) fn device_lost_error() -> OpError {
  OpError::dom("InvalidStateError", "The GPU device is lost")
}

pub fn skip_gpu() -> bool {
  std::env::var("YUZUKO_SKIP_GPU").ok().as_deref() == Some("1")
}

pub fn ensure_adapter() -> bool {
  if skip_gpu() {
    return false;
  }
  if yuzuko_core::try_is_dedicated_worker() {
    return crate::worker_device::ensure();
  }
  if !yuzuko_window::ensure_gpu() {
    return false;
  }
  let _ = yuzuko_window::with_gpu(|_adapter, _device, _queue| {
    install_uncaptured();
  });
  note_gpu_entry();
  true
}

#[derive(Clone, Copy)]
pub enum UncapturedKind {
  Validation,
  OutOfMemory,
  Internal,
}

struct PendingError {
  kind: UncapturedKind,
  message: String,
}

static ISOLATE: Mutex<Option<ThreadId>> = Mutex::new(None);
static PENDING: Mutex<Vec<PendingError>> = Mutex::new(Vec::new());

thread_local! {
  static WRAPPERS: RefCell<HashMap<u64, v8::Weak<v8::Object>>> =
    RefCell::new(HashMap::new());
  static DRAINING: Cell<bool> = const { Cell::new(false) };
  static DRAIN_QUEUED: Cell<bool> = const { Cell::new(false) };
}

pub fn register_wrapper(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  let unit: &mut v8::PinScope<'_, '_, ()> = &mut *scope;
  let isolate: &mut v8::Isolate = &mut *unit;
  let weak = v8::Weak::with_guaranteed_finalizer(
    isolate,
    object,
    Box::new(move || {
      WRAPPERS.with(|wrappers| {
        wrappers.borrow_mut().remove(&id);
      });
    }),
  );
  WRAPPERS.with(|wrappers| {
    wrappers.borrow_mut().insert(id, weak);
  });
}

pub fn wrapper_ids() -> Vec<u64> {
  WRAPPERS.with(|wrappers| wrappers.borrow().keys().copied().collect())
}

pub fn wrapper_local<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  let weak = WRAPPERS.with(|wrappers| wrappers.borrow().get(&id).cloned())?;
  let view: &v8::PinScope<'s, '_, ()> = scope;
  weak.to_local(view)
}

fn install_uncaptured() {
  use std::sync::Once;
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    *isolate_thread() = Some(std::thread::current().id());
    // The process device already forwards uncaptured errors. Replacing the
    // handler would drop that forwarder, and a WebGL context on the same
    // device would abort on the default handler.
    yuzuko_window::set_uncaptured_hook(Arc::new(record_uncaptured));
  });
}

fn record_uncaptured(error: wgpu::Error) {
  let message = error.to_string();
  let kind = match error {
    wgpu::Error::OutOfMemory { .. } => UncapturedKind::OutOfMemory,
    wgpu::Error::Internal { .. } => UncapturedKind::Internal,
    wgpu::Error::Validation { .. } => UncapturedKind::Validation,
  };
  queue_uncaptured(kind, message);
}

fn queue_uncaptured(kind: UncapturedKind, message: String) {
  pending_errors().push(PendingError { kind, message });
  if on_isolate_thread() {
    schedule_drain();
  }
}

fn note_gpu_entry() {
  if on_isolate_thread() && !pending_errors().is_empty() {
    schedule_drain();
  }
}

fn schedule_drain() {
  if DRAINING.with(Cell::get) {
    return;
  }
  if DRAIN_QUEUED.with(|queued| queued.replace(true)) {
    return;
  }
  yuzuko_core::enqueue(|scope| {
    DRAIN_QUEUED.with(|queued| queued.set(false));
    drain_uncaptured(scope);
  });
}

fn drain_uncaptured(scope: &mut v8::PinScope) {
  if DRAINING.with(|draining| draining.replace(true)) {
    return;
  }
  loop {
    let batch: Vec<PendingError> = pending_errors().drain(..).collect();
    if batch.is_empty() {
      break;
    }
    for error in batch {
      crate::device::dispatch_uncaptured(scope, error.kind, error.message);
    }
  }
  DRAINING.with(|draining| draining.set(false));
  if !pending_errors().is_empty() {
    schedule_drain();
  }
}

fn pending_errors() -> std::sync::MutexGuard<'static, Vec<PendingError>> {
  PENDING.lock().unwrap_or_else(|error| error.into_inner())
}

fn isolate_thread() -> std::sync::MutexGuard<'static, Option<ThreadId>> {
  ISOLATE.lock().unwrap_or_else(|error| error.into_inner())
}

fn on_isolate_thread() -> bool {
  *isolate_thread() == Some(std::thread::current().id())
}

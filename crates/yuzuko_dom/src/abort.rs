//! `AbortSignal` and `AbortController`. The public constructor is illegal;
//! host code wraps instances directly.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use v8::cppgc::GetRustObj;
use yuzuko_core::op::{
  HostObject, Js, OpError, host_gc, host_ref, traced, traced_local,
};
use yuzuko_macros::op;

use crate::event::target::{self, EventTarget};
use crate::event::{Event, define_is_trusted};
use crate::util::key;

/// The fewest abort algorithms worth pruning.
const MIN_PRUNE: usize = 8;

thread_local! {
  /// The `AbortSignal.timeout` signals that something observes, by timer.
  /// The others live only as long as script keeps them.
  static TIMEOUTS: RefCell<HashMap<i32, v8::Global<v8::Object>>> =
    RefCell::new(HashMap::new());
  /// `WeakRef` and `WeakRef.prototype.deref`, captured before user code.
  static WEAK_REF: RefCell<Option<[v8::Global<v8::Function>; 2]>> =
    const { RefCell::new(None) };
}

/// One of the signal's abort algorithms. It holds its subject weakly, so that
/// a long-lived signal keeps neither a target nor a host operation alive.
struct Algorithm {
  /// A `WeakRef` to the listener's target, or to a function to call.
  subject: v8::TracedReference<v8::Object>,
  /// The listener to remove from the target. `None` calls the subject.
  listener: Option<u64>,
}

pub struct AbortSignal {
  pub(crate) base: EventTarget,
  aborted: Cell<bool>,
  /// Created by `AbortSignal.any`. Only non-dependent signals abort it.
  dependent: Cell<bool>,
  reason: RefCell<Option<v8::TracedReference<v8::Value>>>,
  /// Wrapper for this signal. The wrapper also points back here, and that
  /// cycle is traced, so it does not root the signal by itself.
  wrapper: RefCell<Option<v8::TracedReference<v8::Object>>>,
  /// Signals this one follows. Weak, so a composite signal does not keep
  /// its sources alive. Cleared entries are dropped on the next link.
  source_signals: RefCell<Vec<v8::cppgc::WeakMember<HostObject<AbortSignal>>>>,
  /// Signals that follow this one. Weak, so a source does not keep an
  /// unused composite signal alive. Cleared entries are dropped on the
  /// next link.
  dependent_signals:
    RefCell<Vec<v8::cppgc::WeakMember<HostObject<AbortSignal>>>>,
  /// Composite signals that still have abort listeners. Strong only while
  /// those listeners exist and the composite can still abort. An aborted
  /// composite is removed, including from sources that did not abort.
  observed: RefCell<Vec<v8::cppgc::Member<HostObject<AbortSignal>>>>,
  /// Run in order when the signal aborts, before the `abort` event.
  algorithms: RefCell<Vec<Algorithm>>,
  /// Entries that are no longer needed are dropped at this length.
  prune_at: Cell<usize>,
  /// The host timer of `AbortSignal.timeout`, and 0 for any other signal.
  timer: Cell<i32>,
}

unsafe impl v8::cppgc::GarbageCollected for AbortSignal {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    // Drop the `Ref` before tracing. A GC callback can abort this signal.
    let reason = self
      .reason
      .try_borrow_mut()
      .ok()
      .and_then(|mut slot| slot.take());
    visitor.trace(&reason);
    if let Some(reason) = reason
      && let Ok(mut slot) = self.reason.try_borrow_mut()
      && slot.is_none()
    {
      *slot = Some(reason);
    }
    if let Ok(wrapper) = self.wrapper.try_borrow() {
      visitor.trace(&*wrapper);
    }
    if let Ok(sources) = self.source_signals.try_borrow() {
      for source in sources.iter() {
        visitor.trace(source);
      }
    }
    if let Ok(dependents) = self.dependent_signals.try_borrow() {
      for dependent in dependents.iter() {
        visitor.trace(dependent);
      }
    }
    if let Ok(algorithms) = self.algorithms.try_borrow() {
      for algorithm in algorithms.iter() {
        visitor.trace(&algorithm.subject);
      }
    }
    if let Ok(observed) = self.observed.try_borrow() {
      for dependent in observed.iter() {
        visitor.trace(dependent);
      }
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AbortSignal"
  }
}

impl AbortSignal {
  fn fresh() -> Self {
    Self {
      base: EventTarget::new(),
      aborted: Cell::new(false),
      dependent: Cell::new(false),
      reason: RefCell::new(None),
      wrapper: RefCell::new(None),
      source_signals: RefCell::new(Vec::new()),
      dependent_signals: RefCell::new(Vec::new()),
      observed: RefCell::new(Vec::new()),
      algorithms: RefCell::new(Vec::new()),
      prune_at: Cell::new(MIN_PRUNE),
      timer: Cell::new(0),
    }
  }

  fn aborted_with(
    scope: &mut v8::PinScope,
    reason: Option<v8::Local<v8::Value>>,
  ) -> Self {
    let reason = abort_reason(scope, reason);
    let signal = Self::fresh();
    signal.aborted.set(true);
    *signal.reason.borrow_mut() = Some(traced(scope, reason));
    signal
  }
}

#[op(
  inherit = EventTarget,
  inspect = ["aborted", "reason", "onabort"]
)]
impl AbortSignal {
  #[constructor]
  fn new() -> Result<AbortSignal, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn aborted(&self) -> bool {
    self.aborted.get()
  }

  #[getter]
  fn reason(&self, scope: &mut v8::PinScope) -> Js {
    match self
      .reason
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
    {
      Some(value) => Js(v8::Global::new(scope, value)),
      None => undefined(scope),
    }
  }

  #[rename("throwIfAborted")]
  fn throw_if_aborted(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if !self.aborted.get() {
      return Ok(());
    }
    let stored = self.reason.borrow_mut().take();
    let reason = stored
      .as_ref()
      .and_then(|reference| traced_local(scope, reference));
    if let Some(stored) = stored {
      let mut slot = self.reason.borrow_mut();
      if slot.is_none() {
        *slot = Some(stored);
      }
    }
    match reason {
      Some(reason) => Err(OpError::thrown(scope, reason)),
      None => Err(OpError::dom("AbortError", "The operation was aborted.")),
    }
  }

  #[static_method]
  fn abort(
    scope: &mut v8::PinScope,
    reason: Option<v8::Local<v8::Value>>,
  ) -> Js {
    let created = AbortSignal::aborted_with(scope, reason);
    let signal = adopt(scope, created);
    Js::new(scope, signal)
  }

  #[static_method]
  fn timeout(scope: &mut v8::PinScope, milliseconds: f64) -> Js {
    let signal = adopt(scope, Self::fresh());
    start_timeout(scope, signal, milliseconds);
    Js::new(scope, signal)
  }

  #[static_method]
  fn any(
    scope: &mut v8::PinScope,
    signals: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let signal = adopt(scope, Self::fresh());
    follow_signals(scope, signal, signals)?;
    Ok(Js::new(scope, signal))
  }
}

pub struct AbortController {
  signal: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

unsafe impl v8::cppgc::GarbageCollected for AbortController {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    if let Ok(signal) = self.signal.try_borrow() {
      visitor.trace(&*signal);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AbortController"
  }
}

#[op(inspect = ["signal"])]
impl AbortController {
  #[constructor]
  fn new(scope: &mut v8::PinScope) -> AbortController {
    let signal = adopt(scope, AbortSignal::fresh());
    AbortController {
      signal: RefCell::new(Some(traced(scope, signal))),
    }
  }

  #[getter]
  fn signal(&self, scope: &mut v8::PinScope) -> Js {
    match self
      .signal
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
    {
      Some(signal) => Js::new(scope, signal),
      None => undefined(scope),
    }
  }

  fn abort(
    &self,
    scope: &mut v8::PinScope,
    reason: Option<v8::Local<v8::Value>>,
  ) {
    let Some(signal) = self
      .signal
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
    else {
      return;
    };
    abort_signal(scope, signal, reason);
  }
}

/// Adds an abort algorithm to `signal`. With `listener`, it removes that
/// listener from `subject`. Without it, it calls `subject` with the signal as
/// the receiver, for as long as something else keeps the function alive.
pub(crate) fn add_algorithm(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  subject: v8::Local<v8::Object>,
  listener: Option<u64>,
) {
  if unsafe { host_ref::<AbortSignal>(scope, signal) }.is_none() {
    return;
  }
  prune_algorithms(scope, signal);
  let Some(constructor) = weak_ref(scope, 0) else {
    return;
  };
  let Some(subject) = constructor.new_instance(scope, &[subject.into()]) else {
    return;
  };
  let subject = traced(scope, subject);
  if let Some(host) = unsafe { host_ref::<AbortSignal>(scope, signal) } {
    host
      .get()
      .algorithms
      .borrow_mut()
      .push(Algorithm { subject, listener });
  }
  sync_observers(scope, signal);
}

fn weak_ref<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  index: usize,
) -> Option<v8::Local<'s, v8::Function>> {
  WEAK_REF.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .map(|functions| v8::Local::new(scope, &functions[index]))
  })
}

fn deref<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  weak: v8::Local<v8::Object>,
) -> Option<v8::Local<'s, v8::Object>> {
  let function = weak_ref(scope, 1)?;
  let value = function.call(scope, weak.into(), &[])?;
  v8::Local::<v8::Object>::try_from(value).ok()
}

/// Drops algorithms whose subject was collected or whose listener is gone.
/// Running it when the list doubles keeps the list within twice what it needs.
fn prune_algorithms(scope: &mut v8::PinScope, signal: v8::Local<v8::Object>) {
  let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
    return;
  };
  let signal = host.get();
  let len = signal.algorithms.borrow().len();
  if len < signal.prune_at.get() {
    return;
  }
  // The list stays in the signal while V8 is entered, so that it is traced.
  let mut keep = Vec::with_capacity(len);
  for index in 0..len {
    let (subject, listener) = {
      let algorithms = signal.algorithms.borrow();
      let algorithm = &algorithms[index];
      (traced_local(scope, &algorithm.subject), algorithm.listener)
    };
    let subject = subject.and_then(|weak| deref(scope, weak));
    keep.push(match (subject, listener) {
      (Some(target), Some(id)) => target::has_listener(scope, target, id),
      (Some(_), None) => true,
      (None, _) => false,
    });
  }
  let mut keep = keep.into_iter();
  let mut algorithms = signal.algorithms.borrow_mut();
  algorithms.retain(|_| keep.next().unwrap_or(true));
  signal.prune_at.set((algorithms.len() * 2).max(MIN_PRUNE));
}

fn run_algorithms(scope: &mut v8::PinScope, signal: v8::Local<v8::Object>) {
  let algorithms = {
    let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
      return;
    };
    let list = &host.get().algorithms;
    let locals = list
      .borrow()
      .iter()
      .filter_map(|algorithm| {
        Some((traced_local(scope, &algorithm.subject)?, algorithm.listener))
      })
      .collect::<Vec<_>>();
    // Each local keeps its `WeakRef` alive from here.
    list.borrow_mut().clear();
    locals
  };
  for (weak, listener) in algorithms {
    let Some(subject) = deref(scope, weak) else {
      continue;
    };
    match listener {
      Some(id) => target::remove_listener_id(scope, subject, id),
      None => {
        if let Ok(function) = v8::Local::<v8::Function>::try_from(subject) {
          v8::tc_scope!(let tc, scope);
          let _ = function.call(tc, signal.into(), &[]);
        }
      }
    }
  }
}

/// The host hook behind [`yuzuko_core::brand::add_abort_algorithm`].
fn add_host_algorithm(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if let Ok(signal) = v8::Local::<v8::Object>::try_from(args.get(0))
    && let Ok(function) = v8::Local::<v8::Object>::try_from(args.get(1))
  {
    add_algorithm(scope, signal, function, None);
  }
}

fn capture_weak_ref(scope: &mut v8::PinScope) {
  let global = scope.get_current_context().global(scope);
  let constructor = global
    .get(scope, key(scope, "WeakRef").into())
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok());
  let deref = constructor
    .and_then(|constructor| {
      constructor.get(scope, key(scope, "prototype").into())
    })
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    .and_then(|prototype| prototype.get(scope, key(scope, "deref").into()))
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok());
  if let (Some(constructor), Some(deref)) = (constructor, deref) {
    let functions = [
      v8::Global::new(scope, constructor),
      v8::Global::new(scope, deref),
    ];
    WEAK_REF.with(|slot| *slot.borrow_mut() = Some(functions));
  }
}

pub(crate) fn clear() {
  WEAK_REF.with(|slot| *slot.borrow_mut() = None);
  TIMEOUTS.with(|slot| slot.borrow_mut().clear());
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  capture_weak_ref(scope);
  if let Some(function) = v8::Function::new(scope, add_host_algorithm) {
    yuzuko_core::brand::set_abort_algorithm_hook(scope, function);
  }
  AbortSignal::install(scope);
  yuzuko_core::brand::register::<AbortSignal>("AbortSignal");
  AbortController::install(scope);
  let constructor = AbortSignal::template(scope)
    .get_function(scope)
    .expect("AbortSignal");
  crate::event::target::define_prototype_event_handlers(
    scope,
    constructor,
    &["abort"],
  );
}

pub(crate) fn is_aborted(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
) -> Result<bool, OpError> {
  let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
    return Err(OpError::type_("AbortSignal required"));
  };
  Ok(host.get().aborted.get())
}

pub(crate) fn abort_signal(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  reason: Option<v8::Local<v8::Value>>,
) {
  if is_aborted(scope, signal).unwrap_or(true) {
    return;
  }
  let reason = abort_reason(scope, reason);
  let reason = traced(scope, reason);
  // Composite signals link directly to non-dependent sources, so these
  // dependents are the whole graph. Every `.aborted` flag is set before
  // any abort callback runs.
  mark_aborted(scope, signal, &reason);
  let dependents = live_dependents(scope, signal);
  for dependent in &dependents {
    let dependent = v8::Local::new(scope, dependent);
    mark_aborted(scope, dependent, &reason);
  }
  for dependent in &dependents {
    let dependent = v8::Local::new(scope, dependent);
    unlink(scope, dependent);
  }
  unlink(scope, signal);
  run_algorithms(scope, signal);
  dispatch_abort(scope, signal);
  for dependent in &dependents {
    let dependent = v8::Local::new(scope, dependent);
    run_algorithms(scope, dependent);
    dispatch_abort(scope, dependent);
  }
}

pub(crate) fn sync_observers(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
) {
  update_timeout(scope, signal);
  let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
    return;
  };
  if !host.get().dependent.get() || host.get().aborted.get() {
    return;
  }
  let (wanted, dependent, sources) = {
    let wanted = host.get().base.listens_for("abort")
      || !host.get().algorithms.borrow().is_empty();
    let Some(dependent) = (unsafe { host_gc::<AbortSignal>(scope, signal) })
    else {
      return;
    };
    let sources = live_sources(host.get());
    (wanted, dependent, sources)
  };
  for source in sources {
    let source = &unsafe { source.as_ref() }.value;
    if wanted {
      remember_observed(source, &dependent);
    } else {
      forget_observed(source, &dependent);
    }
    let wrapper = source
      .wrapper
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference));
    if let Some(wrapper) = wrapper {
      update_timeout(scope, wrapper);
    }
  }
}

fn abort_reason<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  reason: Option<v8::Local<'_, v8::Value>>,
) -> v8::Local<'s, v8::Value> {
  if let Some(reason) = reason
    && !reason.is_undefined()
  {
    return yuzuko_core::op::root(scope, reason);
  }
  yuzuko_core::op::new_dom_exception(
    scope,
    "AbortError",
    "The operation was aborted.",
  )
  .map(Into::into)
  .unwrap_or_else(|| v8::undefined(scope).into())
}

/// Arms the timer of a timeout signal. It keeps neither the signal nor the
/// process until something observes the signal.
fn start_timeout(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  milliseconds: f64,
) {
  // `NaN` and a negative value run at once, as a timer does.
  let milliseconds = milliseconds.clamp(0.0, f64::from(i32::MAX));
  let delay = Duration::from_secs_f64(if milliseconds.is_nan() {
    0.0
  } else {
    milliseconds / 1000.0
  });
  let weak = v8::Weak::new(scope, signal);
  let captured = scope.get_continuation_preserved_embedder_data();
  let captured = v8::Global::new(scope, captured);
  let timer = yuzuko_core::schedule_host(delay, move |scope| {
    let Some(signal) = weak.to_local(scope) else {
      return;
    };
    let previous = scope.get_continuation_preserved_embedder_data();
    let captured = v8::Local::new(scope, &captured);
    scope.set_continuation_preserved_embedder_data(captured);
    timeout_fired(scope, signal);
    scope.set_continuation_preserved_embedder_data(previous);
  });
  yuzuko_core::unref_host_timer(timer);
  if let Some(host) = unsafe { host_ref::<AbortSignal>(scope, signal) } {
    host.get().timer.set(timer);
  }
}

fn timeout_fired(scope: &mut v8::PinScope, signal: v8::Local<v8::Object>) {
  let reason = yuzuko_core::op::new_dom_exception(
    scope,
    "TimeoutError",
    "The operation was aborted due to timeout.",
  )
  .map(Into::into);
  abort_signal(scope, signal, reason);
  update_timeout(scope, signal);
}

/// Keeps a timeout signal while something observes it. Only an `abort`
/// listener keeps the process waiting: a host operation that follows the
/// signal does so itself for as long as it runs.
fn update_timeout(scope: &mut v8::PinScope, signal: v8::Local<v8::Object>) {
  let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
    return;
  };
  let host = host.get();
  let timer = host.timer.get();
  if timer == 0 {
    return;
  }
  let pending = !host.aborted.get();
  let listened = pending
    && (host.base.listens_for("abort")
      || host.observed.borrow().iter().any(|dependent| {
        unsafe { v8::cppgc::UnsafePtr::new(dependent) }.is_some_and(|pointer| {
          unsafe { pointer.as_ref() }.value.base.listens_for("abort")
        })
      }));
  let observed = listened
    || (pending
      && (!host.algorithms.borrow().is_empty()
        || !host.observed.borrow().is_empty()));
  if listened {
    yuzuko_core::ref_host_timer(timer);
  } else if pending {
    yuzuko_core::unref_host_timer(timer);
  }
  let kept = observed.then(|| v8::Global::new(scope, signal));
  TIMEOUTS.with(|slot| {
    let mut timeouts = slot.borrow_mut();
    match kept {
      Some(signal) => timeouts.insert(timer, signal),
      None => timeouts.remove(&timer),
    }
  });
}

fn adopt<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  signal: AbortSignal,
) -> v8::Local<'s, v8::Object> {
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, signal) };
  if let Some(host) = unsafe { host_ref::<AbortSignal>(scope, object) } {
    *host.get().wrapper.borrow_mut() = Some(traced(scope, object));
  }
  object
}

fn follow_signals(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  signals: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let sources = read_signals(scope, signals)?;
  for source in &sources {
    let source = v8::Local::new(scope, source);
    if is_aborted(scope, source)? {
      // Already aborted: copy the reason and return. Abort steps do not
      // run, so the new signal has no abort event.
      let reason = signal_reason(scope, source);
      let reason = abort_reason(scope, reason);
      let reason = traced(scope, reason);
      mark_aborted(scope, signal, &reason);
      return Ok(());
    }
  }
  if let Some(host) = unsafe { host_ref::<AbortSignal>(scope, signal) } {
    host.get().dependent.set(true);
  }
  for source in &sources {
    let source = v8::Local::new(scope, source);
    link_signal(scope, signal, source);
  }
  Ok(())
}

fn read_signals(
  scope: &mut v8::PinScope,
  signals: v8::Local<v8::Value>,
) -> Result<Vec<v8::Global<v8::Object>>, OpError> {
  let Ok(iterable) = v8::Local::<v8::Object>::try_from(signals) else {
    return Err(OpError::type_("AbortSignal.any requires an iterable"));
  };
  let symbol = v8::Symbol::get_iterator(scope);
  let Some(next) = iterable
    .get(scope, symbol.into())
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
  else {
    return Err(OpError::type_("AbortSignal.any requires an iterable"));
  };
  let Some(iterator) = next
    .call(scope, iterable.into(), &[])
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
  else {
    return Err(OpError::type_("AbortSignal.any requires an iterable"));
  };
  let mut sources = Vec::new();
  loop {
    let Some(step) = iterator
      .get(scope, key(scope, "next").into())
      .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
      .and_then(|step| step.call(scope, iterator.into(), &[]))
      .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    else {
      return Err(OpError::type_("AbortSignal.any requires an iterable"));
    };
    let done = step
      .get(scope, key(scope, "done").into())
      .is_some_and(|value| value.boolean_value(scope));
    if done {
      return Ok(sources);
    }
    let Some(item) = step.get(scope, key(scope, "value").into()) else {
      return Err(OpError::type_("AbortSignal.any requires an iterable"));
    };
    let Ok(source) = v8::Local::<v8::Object>::try_from(item) else {
      return Err(OpError::type_("AbortSignal.any requires signals"));
    };
    if unsafe { host_ref::<AbortSignal>(scope, source) }.is_none() {
      return Err(OpError::type_("AbortSignal.any requires signals"));
    }
    sources.push(v8::Global::new(scope, source));
  }
}

fn link_signal(
  scope: &mut v8::PinScope,
  dependent: v8::Local<v8::Object>,
  source: v8::Local<v8::Object>,
) {
  let follows = unsafe { host_ref::<AbortSignal>(scope, source) }
    .is_some_and(|host| host.get().dependent.get());
  if follows {
    let roots = unsafe { host_ref::<AbortSignal>(scope, source) }
      .map(|host| live_sources(host.get()))
      .unwrap_or_default();
    for root in roots {
      link_root(scope, dependent, &root);
    }
    return;
  }
  let Some(root) = (unsafe { host_gc::<AbortSignal>(scope, source) }) else {
    return;
  };
  link_root(scope, dependent, &root);
}

fn link_root(
  scope: &mut v8::PinScope,
  dependent: v8::Local<v8::Object>,
  source: &v8::cppgc::UnsafePtr<HostObject<AbortSignal>>,
) {
  let Some(dependent_ptr) =
    (unsafe { host_gc::<AbortSignal>(scope, dependent) })
  else {
    return;
  };
  {
    let signal = &unsafe { dependent_ptr.as_ref() }.value;
    let mut sources = signal.source_signals.borrow_mut();
    compact_weak(&mut sources);
    if !weak_contains(&sources, source) {
      sources.push(v8::cppgc::WeakMember::new(source));
    }
  }
  {
    let signal = &unsafe { source.as_ref() }.value;
    let mut dependents = signal.dependent_signals.borrow_mut();
    compact_weak(&mut dependents);
    if !weak_contains(&dependents, &dependent_ptr) {
      dependents.push(v8::cppgc::WeakMember::new(&dependent_ptr));
    }
  }
  hold_timeout_source(scope, dependent, &unsafe { source.as_ref() }.value);
  sync_observers(scope, dependent);
}

fn hold_timeout_source(
  scope: &mut v8::PinScope,
  dependent: v8::Local<v8::Object>,
  source: &AbortSignal,
) {
  let timer = source.timer.get();
  if timer == 0 {
    return;
  }
  let wrapper = source
    .wrapper
    .borrow()
    .as_ref()
    .and_then(|reference| traced_local(scope, reference));
  if let Some(wrapper) = wrapper
    && let Some(name) =
      v8::String::new(scope, &format!("yuzuko.abortSource.{timer}"))
  {
    let name = v8::Private::for_api(scope, Some(name));
    dependent.set_private(scope, name, wrapper.into());
  }
}

fn weak_contains(
  list: &[v8::cppgc::WeakMember<HostObject<AbortSignal>>],
  signal: &v8::cppgc::UnsafePtr<HostObject<AbortSignal>>,
) -> bool {
  list
    .iter()
    .any(|member| member.get_rust_obj() == signal.get_rust_obj())
}

fn live_sources(
  signal: &AbortSignal,
) -> Vec<v8::cppgc::UnsafePtr<HostObject<AbortSignal>>> {
  weak_pointers(&signal.source_signals)
}

fn live_dependents(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
) -> Vec<v8::Global<v8::Object>> {
  // Copy the pointers before touching V8. Tracing the weak list must not
  // run while this `RefCell` is borrowed.
  let pointers = {
    let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
      return Vec::new();
    };
    weak_pointers(&host.get().dependent_signals)
  };
  let mut dependents = Vec::new();
  for dependent in pointers {
    let object = unsafe { dependent.as_ref() };
    if object.value.aborted.get() {
      continue;
    }
    let Some(wrapper) = object
      .value
      .wrapper
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
    else {
      continue;
    };
    dependents.push(v8::Global::new(scope, wrapper));
  }
  dependents
}

fn remember_observed(
  source: &AbortSignal,
  dependent: &v8::cppgc::UnsafePtr<HostObject<AbortSignal>>,
) {
  let mut observed = source.observed.borrow_mut();
  if observed
    .iter()
    .any(|member| member.get_rust_obj() == dependent.get_rust_obj())
  {
    return;
  }
  observed.push(v8::cppgc::Member::new(dependent));
}

fn forget_observed(
  source: &AbortSignal,
  dependent: &v8::cppgc::UnsafePtr<HostObject<AbortSignal>>,
) {
  source
    .observed
    .borrow_mut()
    .retain(|member| member.get_rust_obj() != dependent.get_rust_obj());
}

fn mark_aborted(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  reason: &v8::TracedReference<v8::Value>,
) {
  let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
    return;
  };
  if host.get().aborted.get() {
    return;
  }
  host.get().aborted.set(true);
  let Some(reason) = traced_local(scope, reason) else {
    return;
  };
  // A reason getter can re-enter abort while it still holds this slot.
  let Ok(mut slot) = host.get().reason.try_borrow_mut() else {
    return;
  };
  *slot = Some(traced(scope, reason));
}

/// Drops this signal from the abort graph.
///
/// A composite that followed several sources is removed from each of them.
/// Otherwise a source that did not abort would keep the aborted composite
/// alive through `observed`.
fn unlink(scope: &mut v8::PinScope, signal: v8::Local<v8::Object>) {
  let Some(self_ptr) = (unsafe { host_gc::<AbortSignal>(scope, signal) })
  else {
    return;
  };
  let sources = {
    let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
      return;
    };
    live_sources(host.get())
  };
  for source in &sources {
    let source = &unsafe { source.as_ref() }.value;
    forget_observed(source, &self_ptr);
    forget_weak(&mut source.dependent_signals.borrow_mut(), &self_ptr);
  }
  let dependents = {
    let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
      return;
    };
    weak_pointers(&host.get().dependent_signals)
  };
  for dependent in &dependents {
    let dependent = &unsafe { dependent.as_ref() }.value;
    forget_weak(&mut dependent.source_signals.borrow_mut(), &self_ptr);
  }
  let Some(host) = (unsafe { host_ref::<AbortSignal>(scope, signal) }) else {
    return;
  };
  host.get().source_signals.borrow_mut().clear();
  host.get().dependent_signals.borrow_mut().clear();
  host.get().observed.borrow_mut().clear();
}

fn weak_pointers(
  list: &RefCell<Vec<v8::cppgc::WeakMember<HostObject<AbortSignal>>>>,
) -> Vec<v8::cppgc::UnsafePtr<HostObject<AbortSignal>>> {
  let mut list = list.borrow_mut();
  compact_weak(&mut list);
  let mut pointers = Vec::new();
  for member in list.iter() {
    if let Some(pointer) = unsafe { v8::cppgc::UnsafePtr::new(member) } {
      pointers.push(pointer);
    }
  }
  pointers
}

fn compact_weak(
  list: &mut Vec<v8::cppgc::WeakMember<HostObject<AbortSignal>>>,
) {
  list.retain(|member| !member.get_rust_obj().is_null());
}

fn forget_weak(
  list: &mut Vec<v8::cppgc::WeakMember<HostObject<AbortSignal>>>,
  signal: &v8::cppgc::UnsafePtr<HostObject<AbortSignal>>,
) {
  let target = signal.get_rust_obj();
  list.retain(|member| member.get_rust_obj() != target);
}

fn dispatch_abort(scope: &mut v8::PinScope, signal: v8::Local<v8::Object>) {
  let event = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      Event::new("abort", false, false, false, true),
    )
  };
  // Host-created events skip the constructor, so install `isTrusted` here.
  define_is_trusted(scope, event);
  let _ = target::dispatch(scope, signal, event);
}

fn signal_reason<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  source: v8::Local<v8::Object>,
) -> Option<v8::Local<'s, v8::Value>> {
  unsafe { host_ref::<AbortSignal>(scope, source) }.and_then(|host| {
    host
      .get()
      .reason
      .borrow()
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
  })
}

fn undefined(scope: &mut v8::PinScope) -> Js {
  let value: v8::Local<v8::Value> = v8::undefined(scope).into();
  Js(v8::Global::new(scope, value))
}

//! The WebCodecs decoder state machine that `VideoDecoder` and `AudioDecoder`
//! share.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use yuzuko_core::op::{
  Js, OpError, host_ref, new_dom_exception, reject_traced, trace_slot, traced,
  traced_local,
};

use crate::error::DecodeError;
use crate::worker::Worker;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
  Unconfigured,
  Configured,
  Closed,
}

impl State {
  pub(crate) fn name(self) -> &'static str {
    match self {
      Self::Unconfigured => "unconfigured",
      Self::Configured => "configured",
      Self::Closed => "closed",
    }
  }
}

/// A queued control message.
pub(crate) enum Control<D: Decoder> {
  Decode(D::Chunk),
  Flush(u64),
  Change(D::Change),
}

struct FlushWait {
  id: u64,
  resolver: v8::TracedReference<v8::PromiseResolver>,
}

/// Kept when an unsupported `configure` closes the decoder. A later `flush`
/// rejects with this error. `close` and `reset` take it. A decode error does
/// not store one, so a flush after that close rejects `InvalidStateError`.
#[derive(Clone)]
struct StoredError {
  name: &'static str,
  message: String,
}

/// The state of one decoder object.
pub(crate) struct DecoderCore<D: Decoder> {
  state: Cell<State>,
  output: RefCell<Option<v8::TracedReference<v8::Function>>>,
  error: RefCell<Option<v8::TracedReference<v8::Function>>>,
  /// The thread that holds the codec session of this configuration.
  worker: RefCell<Option<Worker<D::Backend>>>,
  queue: RefCell<VecDeque<Control<D>>>,
  queue_size: Cell<u32>,
  flushes: RefCell<VecDeque<FlushWait>>,
  flush_ids: Cell<u64>,
  /// Bumps when `reset`, `close`, `configure`, or a decode error drops work
  /// that a running pump must not finish.
  generation: Cell<u64>,
  /// A microtask or a job is already going to drain the queue.
  scheduled: Cell<bool>,
  /// A call is running on the worker. The next message waits for it.
  busy: Cell<bool>,
  close_error: RefCell<Option<StoredError>>,
}

impl<D: Decoder> yuzuko_core::trace::Trace for DecoderCore<D> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_slot(&self.output, visitor);
    trace_slot(&self.error, visitor);
    if let Ok(flushes) = self.flushes.try_borrow() {
      for flush in flushes.iter() {
        visitor.trace(&flush.resolver);
      }
    }
  }
}

impl<D: Decoder> DecoderCore<D> {
  /// `output` and `error` come from the constructor's dictionary.
  pub(crate) fn new(
    scope: &mut v8::PinScope,
    output: v8::Local<v8::Function>,
    error: v8::Local<v8::Function>,
  ) -> Self {
    Self {
      state: Cell::new(State::Unconfigured),
      output: RefCell::new(Some(traced(scope, output))),
      error: RefCell::new(Some(traced(scope, error))),
      worker: RefCell::new(None),
      queue: RefCell::new(VecDeque::new()),
      queue_size: Cell::new(0),
      flushes: RefCell::new(VecDeque::new()),
      flush_ids: Cell::new(0),
      generation: Cell::new(0),
      scheduled: Cell::new(false),
      busy: Cell::new(false),
      close_error: RefCell::new(None),
    }
  }

  pub(crate) fn state(&self) -> State {
    self.state.get()
  }

  pub(crate) fn queue_size(&self) -> u32 {
    self.queue_size.get()
  }

  pub(crate) fn ensure_open(&self) -> Result<(), OpError> {
    if self.state.get() == State::Closed {
      Err(decoder_closed())
    } else {
      Ok(())
    }
  }

  pub(crate) fn ensure_configured(&self) -> Result<(), OpError> {
    match self.state.get() {
      State::Configured => Ok(()),
      State::Closed => Err(decoder_closed()),
      State::Unconfigured => Err(OpError::dom(
        "InvalidStateError",
        "The decoder is not configured",
      )),
    }
  }

  fn advance_generation(&self) {
    self.generation.set(self.generation.get().wrapping_add(1));
  }

  /// Forgets the call that is running. Its result belongs to an older
  /// generation and is ignored.
  fn stop_pump(&self) {
    self.busy.set(false);
    self.scheduled.set(false);
  }

  /// Empties the queue. The result is how many chunks were waiting.
  fn clear_queue(&self) -> u32 {
    self.queue.borrow_mut().clear();
    self.queue_size.replace(0)
  }

  fn flush_live(&self, id: u64) -> bool {
    self.flushes.borrow().iter().any(|wait| wait.id == id)
  }

  fn resolve_flush(&self, scope: &mut v8::PinScope, id: u64) {
    let wait = {
      let mut flushes = self.flushes.borrow_mut();
      let Some(position) = flushes.iter().position(|wait| wait.id == id) else {
        return;
      };
      let Some(wait) = flushes.remove(position) else {
        return;
      };
      wait
    };
    let Some(resolver) = traced_local(scope, &wait.resolver) else {
      return;
    };
    let value: v8::Local<v8::Value> = v8::undefined(scope).into();
    resolver.resolve(scope, value);
  }

  fn still_configured(&self, generation: u64) -> bool {
    self.generation.get() == generation && self.state.get() == State::Configured
  }

  fn rejected_flush(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if let Some(stored) = self.close_error.borrow().clone() {
      let error = dom_value(scope, stored.name, &stored.message)?;
      return rejected_promise(scope, error);
    }
    let message = if self.state.get() == State::Closed {
      "The decoder is closed"
    } else {
      "The decoder is not configured"
    };
    let error = dom_value(scope, "InvalidStateError", message)?;
    rejected_promise(scope, error)
  }
}

/// What differs between the two decoders, and the steps they share.
///
/// `this` is always the JavaScript object that wraps `self`.
pub(crate) trait Decoder: Sized + 'static {
  /// The codec session. It lives on the worker.
  type Backend: 'static;
  type Chunk;
  /// A control message that is neither a chunk nor a flush.
  type Change;
  /// What the output of one chunk needs from that chunk.
  type Timing: 'static;
  type Output: Send + 'static;

  fn core(&self) -> &DecoderCore<Self>;

  /// Sends `chunk` to the worker with [`Decoder::call`].
  fn decode_chunk(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    chunk: Self::Chunk,
  );

  fn change(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    change: Self::Change,
  );

  fn flush_backend(
    backend: &mut Self::Backend,
  ) -> Result<Self::Output, DecodeError>;

  /// Hands `output` to [`Decoder::deliver`]. `false` stops the queue.
  fn emit(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    timing: Option<Self::Timing>,
    output: Self::Output,
  ) -> bool;

  /// The `EncodingError` message of a failed decode.
  fn decode_failure(error: &DecodeError) -> String;

  /// Forgets what [`Decoder::emit`] kept for chunks that have no output yet.
  fn clear_timings(&self) {}

  /// Drops the session and everything queued for it. The state is unchanged.
  fn restart(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.core().advance_generation();
    self.abort_work(scope, this);
    // A `dequeue` listener may have closed the decoder.
    self.core().ensure_open()?;
    self.core().close_error.borrow_mut().take();
    *self.core().worker.borrow_mut() = None;
    Ok(())
  }

  fn reset_decoder(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.core().ensure_open()?;
    self.core().close_error.borrow_mut().take();
    self.restart(scope, this)?;
    self.clear_timings();
    self.core().state.set(State::Unconfigured);
    Ok(())
  }

  fn close_decoder(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.core().ensure_open()?;
    self.core().close_error.borrow_mut().take();
    self.core().advance_generation();
    self.abort_work(scope, this);
    self.shutdown();
    Ok(())
  }

  fn shutdown(&self) {
    self.clear_timings();
    *self.core().worker.borrow_mut() = None;
    self.core().state.set(State::Closed);
  }

  /// Close now and report `NotSupportedError` on a microtask. `flush` in this
  /// turn rejects with the same error.
  fn reject_config(&self, scope: &mut v8::PinScope) {
    let name = "NotSupportedError";
    *self.core().close_error.borrow_mut() = Some(StoredError {
      name,
      message: UNSUPPORTED_CONFIG.to_string(),
    });
    self.shutdown();
    queue_config_error(scope, &self.core().error, name, UNSUPPORTED_CONFIG);
  }

  /// Opens the session with `open` on `worker`. Later messages wait behind it.
  fn open_session(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    worker: Worker<Self::Backend>,
    open: impl FnOnce(&mut Option<Self::Backend>) -> Result<(), DecodeError>
    + Send
    + 'static,
  ) {
    let core = self.core();
    core.state.set(State::Configured);
    core.busy.set(true);
    core.scheduled.set(true);
    let generation = core.generation.get();
    let object = v8::Global::new(scope, this);
    worker.call(open, move |scope, result| {
      let object = v8::Local::new(scope, &object);
      if let Some(host) = unsafe { host_ref::<Self>(scope, object) } {
        host.get().opened(scope, object, generation, result);
      }
    });
    *core.worker.borrow_mut() = Some(worker);
  }

  fn opened(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    generation: u64,
    result: Option<Result<(), DecodeError>>,
  ) {
    if self.core().generation.get() != generation {
      return;
    }
    self.core().busy.set(false);
    match result.unwrap_or(Err(DecodeError::Panic)) {
      Ok(()) => self.process(scope, this),
      Err(error) => {
        let (name, message) = config_exception(error);
        self.fail(scope, this, name, &message);
      }
    }
  }

  fn enqueue_chunk(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    chunk: Self::Chunk,
  ) {
    let size = &self.core().queue_size;
    size.set(size.get().saturating_add(1));
    self.enqueue(scope, this, [Control::Decode(chunk)]);
  }

  fn enqueue_flush(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) -> Result<Js, OpError> {
    let core = self.core();
    if core.state.get() != State::Configured {
      return core.rejected_flush(scope);
    }
    let Ok(resolver) = yuzuko_core::op::try_resolver(scope) else {
      return Err(OpError::type_("Promise is unavailable"));
    };
    let promise = resolver.get_promise(scope);
    let id = core.flush_ids.get().wrapping_add(1);
    core.flush_ids.set(id);
    core.flushes.borrow_mut().push_back(FlushWait {
      id,
      resolver: traced(scope, resolver),
    });
    self.enqueue(scope, this, [Control::Flush(id)]);
    Ok(Js::new(scope, promise))
  }

  /// Queues `messages` and schedules a microtask that drains the queue.
  fn enqueue(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    messages: impl IntoIterator<Item = Control<Self>>,
  ) {
    let core = self.core();
    core.queue.borrow_mut().extend(messages);
    if core.scheduled.get() {
      return;
    }
    let Ok(function) = yuzuko_core::op::try_function(scope, run_pump) else {
      return;
    };
    core.scheduled.set(true);
    let pump = ScheduledPump {
      object: v8::Global::new(scope, this),
      generation: core.generation.get(),
      run: resume::<Self>,
    };
    PUMPS.with(|pumps| pumps.borrow_mut().push_back(pump));
    scope.enqueue_microtask(function);
  }

  /// Drop queued chunks and reject every in-flight `flush` with `AbortError`.
  fn abort_work(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    let core = self.core();
    core.stop_pump();
    let waits = std::mem::take(&mut *core.flushes.borrow_mut());
    let queued = core.clear_queue();
    self.clear_timings();
    if let Ok(error) = dom_value(scope, "AbortError", "The flush was aborted") {
      for wait in waits {
        reject_traced(scope, wait.resolver, error);
      }
    }
    if queued > 0 {
      fire_ondequeue(scope, this);
    }
  }

  /// Sends the next queued message to the worker. Its result continues the
  /// queue, so outputs keep the order of the chunks.
  fn process(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    let core = self.core();
    let generation = core.generation.get();
    while !core.busy.get() {
      if core.generation.get() != generation {
        return;
      }
      if core.state.get() == State::Closed {
        core.stop_pump();
        return;
      }
      let message = core.queue.borrow_mut().pop_front();
      let Some(message) = message else {
        core.scheduled.set(false);
        return;
      };
      match message {
        Control::Decode(chunk) => {
          let queued = core.queue_size.get();
          if queued > 0 {
            core.queue_size.set(queued - 1);
            fire_ondequeue(scope, this);
          }
          if !core.still_configured(generation) {
            return;
          }
          self.decode_chunk(scope, this, chunk);
        }
        Control::Flush(id) => {
          if core.flush_live(id) {
            self.call(scope, this, None, Some(id), Self::flush_backend);
          }
        }
        Control::Change(change) => self.change(scope, this, change),
      }
    }
  }

  /// Runs `work` on the session. `flush` names the promise its result settles.
  fn call(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    timing: Option<Self::Timing>,
    flush: Option<u64>,
    work: impl FnOnce(&mut Self::Backend) -> Result<Self::Output, DecodeError>
    + Send
    + 'static,
  ) {
    let core = self.core();
    let worker = core.worker.borrow();
    let Some(worker) = worker.as_ref() else {
      return;
    };
    core.busy.set(true);
    let generation = core.generation.get();
    let object = v8::Global::new(scope, this);
    worker.call(
      move |backend| match backend.as_mut() {
        Some(backend) => work(backend),
        None => Err(DecodeError::Rejected),
      },
      move |scope, result| {
        let object = v8::Local::new(scope, &object);
        if let Some(host) = unsafe { host_ref::<Self>(scope, object) } {
          let result = result.unwrap_or(Err(DecodeError::Panic));
          host
            .get()
            .finished(scope, object, generation, timing, flush, result);
        }
      },
    );
  }

  /// A decode or a flush came back from the worker.
  fn finished(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    generation: u64,
    timing: Option<Self::Timing>,
    flush: Option<u64>,
    result: Result<Self::Output, DecodeError>,
  ) {
    let core = self.core();
    if core.generation.get() != generation {
      return;
    }
    core.busy.set(false);
    let output = match result {
      Ok(output) => output,
      Err(DecodeError::Panic) => {
        self.fail(scope, this, "InvalidStateError", PANICKED);
        return;
      }
      Err(error) => {
        let message = Self::decode_failure(&error);
        self.fail(scope, this, "EncodingError", &message);
        return;
      }
    };
    if !self.emit(scope, this, timing, output) {
      // `reset` in `output` leaves a queue that its own pump drains.
      return;
    }
    if let Some(id) = flush {
      if !core.flush_live(id) {
        return;
      }
      self.clear_timings();
      core.resolve_flush(scope, id);
    }
    self.process(scope, this);
  }

  /// Calls `output` now, so `reset` inside it can drop the rest of the queue.
  /// `false` means the decoder was reset, closed, or the callback threw.
  fn deliver(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    wrap: impl FnOnce(&mut v8::PinScope) -> v8::Global<v8::Value>,
  ) -> bool {
    let core = self.core();
    let generation = core.generation.get();
    let Some(function) = callback(scope, &core.output) else {
      return core.still_configured(generation);
    };
    let value = wrap(scope);
    let function = v8::Global::new(scope, function);
    if let Some(thrown) = call_decoder(scope, function, value) {
      self.fail_closed(scope, this, thrown);
      return false;
    }
    core.still_configured(generation)
  }

  /// Closes the decoder and reports a `DOMException`.
  fn fail(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    name: &str,
    message: &str,
  ) {
    let Ok(value) = dom_value(scope, name, message) else {
      self.core().stop_pump();
      self.shutdown();
      return;
    };
    let value = v8::Global::new(scope, value);
    self.fail_closed(scope, this, value);
  }

  fn fail_closed(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    error: v8::Global<v8::Value>,
  ) {
    let core = self.core();
    core.advance_generation();
    core.stop_pump();
    let waits = std::mem::take(&mut *core.flushes.borrow_mut());
    let queued = core.clear_queue();
    core.close_error.borrow_mut().take();
    self.shutdown();
    let function = callback(scope, &core.error)
      .map(|function| v8::Global::new(scope, function));
    report(scope, function, &error);
    let error = v8::Local::new(scope, &error);
    for wait in waits {
      reject_traced(scope, wait.resolver, error);
    }
    if queued > 0 {
      fire_ondequeue(scope, this);
    }
  }
}

struct ScheduledPump {
  object: v8::Global<v8::Object>,
  generation: u64,
  run: fn(&mut v8::PinScope, v8::Local<v8::Object>, u64),
}

struct Delivery {
  callback: Option<v8::Global<v8::Function>>,
  error: v8::Global<v8::Value>,
}

thread_local! {
  /// One entry for each microtask that runs `run_pump`, in the same order.
  static PUMPS: RefCell<VecDeque<ScheduledPump>> =
    const { RefCell::new(VecDeque::new()) };
  static DELIVERIES: RefCell<VecDeque<Delivery>> =
    const { RefCell::new(VecDeque::new()) };
}

fn run_pump(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Some(pump) = PUMPS.with(|pumps| pumps.borrow_mut().pop_front()) else {
    return;
  };
  let object = v8::Local::new(scope, &pump.object);
  (pump.run)(scope, object, pump.generation);
}

fn resume<D: Decoder>(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  generation: u64,
) {
  let Some(host) = (unsafe { host_ref::<D>(scope, object) }) else {
    return;
  };
  let decoder = host.get();
  if decoder.core().generation.get() == generation {
    decoder.process(scope, object);
  }
}

fn fire_ondequeue(scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
  yuzuko_dom::dispatch_trusted_event(scope, this, "dequeue");
}

fn callback<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  slot: &RefCell<Option<v8::TracedReference<v8::Function>>>,
) -> Option<v8::Local<'s, v8::Function>> {
  let slot = slot.borrow();
  let reference = slot.as_ref()?;
  traced_local(scope, reference)
}

/// Queues the error for the next microtask, ahead of a `flush` reaction that
/// the caller attaches after `configure` returns.
fn queue_config_error(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Function>>>,
  name: &str,
  message: &str,
) {
  let Ok(error) = dom_value(scope, name, message) else {
    return;
  };
  let callback =
    callback(scope, slot).map(|function| v8::Global::new(scope, function));
  let Ok(function) = yuzuko_core::op::try_function(scope, deliver_error) else {
    return;
  };
  let error = v8::Global::new(scope, error);
  DELIVERIES
    .with(|jobs| jobs.borrow_mut().push_back(Delivery { callback, error }));
  scope.enqueue_microtask(function);
}

fn deliver_error(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(job) = DELIVERIES.with(|jobs| jobs.borrow_mut().pop_front()) else {
    return;
  };
  report(scope, job.callback, &job.error);
}

/// Calls the `error` callback. What it throws, or `error` when there is no
/// callback, is reported on the global.
fn report(
  scope: &mut v8::PinScope,
  callback: Option<v8::Global<v8::Function>>,
  error: &v8::Global<v8::Value>,
) {
  let unhandled = match callback {
    Some(callback) => call_decoder(scope, callback, error.clone()),
    None => Some(error.clone()),
  };
  if let Some(unhandled) = unhandled {
    let unhandled = v8::Local::new(scope, unhandled);
    yuzuko_dom::report_error(scope, unhandled);
  }
}

fn call_decoder(
  scope: &mut v8::PinScope,
  function: v8::Global<v8::Function>,
  argument: v8::Global<v8::Value>,
) -> Option<v8::Global<v8::Value>> {
  let receiver = yuzuko_core::global(scope);
  v8::tc_scope!(let scope, scope);
  let function = v8::Local::new(scope, &function);
  let argument = v8::Local::new(scope, &argument);
  let receiver = v8::Local::new(scope, receiver);
  if function.call(scope, receiver.into(), &[argument]).is_some() {
    None
  } else {
    scope.exception().map(|value| v8::Global::new(scope, value))
  }
}

fn dom_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  message: &str,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  new_dom_exception(scope, name, message)
    .map(v8::Local::<v8::Value>::from)
    .ok_or_else(|| OpError::type_("DOMException is unavailable"))
}

fn rejected_promise(
  scope: &mut v8::PinScope,
  error: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let Ok(resolver) = yuzuko_core::op::try_resolver(scope) else {
    return Err(OpError::type_("Promise is unavailable"));
  };
  let promise = resolver.get_promise(scope);
  resolver.reject(scope, error);
  Ok(Js::new(scope, promise))
}

pub(crate) const PANICKED: &str = "The decoder panicked";
pub(crate) const UNSUPPORTED_CONFIG: &str =
  "The codec configuration is not supported";

fn config_exception(error: DecodeError) -> (&'static str, String) {
  match error {
    DecodeError::Panic => ("InvalidStateError", PANICKED.to_string()),
    #[cfg(target_os = "macos")]
    DecodeError::Hardware(status) => (
      "NotSupportedError",
      format!("{UNSUPPORTED_CONFIG} (VideoToolbox status {status})"),
    ),
    #[cfg(target_os = "windows")]
    DecodeError::Platform(_code, _step) => {
      ("NotSupportedError", UNSUPPORTED_CONFIG.to_string())
    }
    DecodeError::Unsupported | DecodeError::Rejected => {
      ("NotSupportedError", UNSUPPORTED_CONFIG.to_string())
    }
  }
}

pub(crate) fn panicked() -> OpError {
  OpError::dom("InvalidStateError", PANICKED)
}

fn decoder_closed() -> OpError {
  OpError::dom("InvalidStateError", "The decoder is closed")
}

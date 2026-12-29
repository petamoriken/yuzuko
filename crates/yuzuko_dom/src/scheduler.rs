//! Prioritized Task Scheduling: `scheduler`, `TaskController`, `TaskSignal`,
//! and `TaskPriorityChangeEvent`. The queue is in `yuzuko_core`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use v8::cppgc::GetRustObj;
use yuzuko_core::continuation;
use yuzuko_core::op::{
  HostObject, Js, OpError, OpException, host_gc, host_ref,
};
use yuzuko_core::scheduler::{self as queue, TaskPriority};
use yuzuko_macros::op;

use crate::abort::{self, AbortController, AbortSignal};
use crate::event::target;
use crate::event::{Event, define_is_trusted};
use crate::util::{self, key};

/// The largest delay the queue waits for, about 30 years.
const MAX_DELAY_MS: f64 = 1e12;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// A task from `postTask`, or a continuation from `yield`.
struct Posted {
  resolver: v8::Global<v8::PromiseResolver>,
  /// `None` resolves a `yield` promise.
  callback: Option<v8::Global<v8::Function>>,
  /// The tracing context at the time of the call.
  context: v8::Global<v8::Value>,
  /// What a `yield` inside the callback inherits.
  state: v8::Global<v8::Value>,
  priority: Priority,
  /// The entry in the queue, or 0 while a delay runs and once it is taken.
  queued: u64,
  /// The host timer of `delay`, or 0.
  timer: i32,
  /// The abort algorithm. The signal holds it weakly.
  _abort: Option<v8::Global<v8::Function>>,
}

enum Priority {
  Fixed(TaskPriority),
  Signal(v8::Global<v8::Object>),
}

thread_local! {
  static TASKS: RefCell<HashMap<u32, Posted>> = RefCell::new(HashMap::new());
  static NEXT_TASK: Cell<u32> = const { Cell::new(0) };
  static NEXT_SOURCE: Cell<u64> = const { Cell::new(0) };
}

pub(crate) fn clear() {
  let _tasks = TASKS.with_borrow_mut(std::mem::take);
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  Scheduler::install(scope);
  TaskPriorityChangeEvent::install(scope);
  TaskSignal::install(scope);
  yuzuko_core::brand::register::<TaskSignal>("TaskSignal");
  TaskController::install(scope);
  let constructor = TaskSignal::template(scope)
    .get_function(scope)
    .expect("TaskSignal");
  target::define_prototype_event_handlers(
    scope,
    constructor,
    &["prioritychange"],
  );
  let scheduler =
    unsafe { yuzuko_core::op::wrap_instance(scope, Scheduler {}) };
  let global = yuzuko_core::global(scope);
  let name = key(scope, "scheduler");
  global.set(scope, name.into(), scheduler.into());
}

#[derive(yuzuko_macros::Collected)]
pub struct Scheduler {}

#[op]
impl Scheduler {
  #[constructor]
  fn new() -> Result<Scheduler, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[length(1)]
  fn post_task(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    let resolver = yuzuko_core::op::resolver(scope);
    if let Err(error) = post(scope, args, resolver) {
      reject_with(scope, resolver, error);
    }
    let promise = resolver.get_promise(scope);
    Js::new(scope, promise)
  }

  #[rename("yield")]
  fn yield_(&self, scope: &mut v8::PinScope) -> Js {
    let resolver = yuzuko_core::op::resolver(scope);
    resume_later(scope, resolver);
    let promise = resolver.get_promise(scope);
    Js::new(scope, promise)
  }
}

fn reject_with(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: OpError,
) {
  v8::tc_scope!(let tc, scope);
  error.throw(tc);
  if tc.has_terminated() {
    return;
  }
  if let Some(exception) = tc.exception() {
    tc.reset();
    let _ = resolver.reject(tc, exception);
  }
}

/// Reads a dictionary member. A getter's exception is the error.
fn member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: Option<v8::Local<v8::Object>>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  let Some(object) = object else {
    return Ok(None);
  };
  v8::tc_scope!(let tc, scope);
  let name = key(tc, name);
  let Some(value) = object.get(tc, name.into()) else {
    let exception = yuzuko_core::op::caught_exception(tc);
    return Err(yuzuko_core::op::rethrow_exception(tc, exception));
  };
  Ok((!value.is_undefined()).then_some(value))
}

fn dictionary<'s>(
  value: v8::Local<'s, v8::Value>,
) -> Result<Option<v8::Local<'s, v8::Object>>, OpError> {
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  v8::Local::<v8::Object>::try_from(value)
    .map(Some)
    .map_err(|_| OpError::type_("The options must be an object"))
}

fn priority_value(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<TaskPriority, OpError> {
  let text = yuzuko_core::to_string(scope, value)?;
  TaskPriority::from_name(&text).ok_or_else(|| {
    OpError::type_(format!("'{text}' is not a valid TaskPriority"))
  })
}

/// `[EnforceRange] unsigned long long`.
fn delay_value(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Duration, OpError> {
  v8::tc_scope!(let tc, scope);
  let Some(number) = value.number_value(tc) else {
    let exception = yuzuko_core::op::caught_exception(tc);
    return Err(yuzuko_core::op::rethrow_exception(tc, exception));
  };
  let number = number.trunc();
  if !(0.0..=MAX_SAFE_INTEGER).contains(&number) {
    return Err(OpError::type_("delay is out of range"));
  }
  Ok(Duration::from_secs_f64(number.min(MAX_DELAY_MS) / 1000.0))
}

fn post(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  resolver: v8::Local<v8::PromiseResolver>,
) -> Result<(), OpError> {
  let Ok(callback) = v8::Local::<v8::Function>::try_from(args.get(0)) else {
    return Err(OpError::type_("postTask requires a function"));
  };
  let options = dictionary(args.get(1))?;
  let delay = match member(scope, options, "delay")? {
    Some(value) => delay_value(scope, value)?,
    None => Duration::ZERO,
  };
  let priority = match member(scope, options, "priority")? {
    Some(value) => Some(priority_value(scope, value)?),
    None => None,
  };
  let signal = match member(scope, options, "signal")? {
    Some(value) => {
      let signal =
        v8::Local::<v8::Object>::try_from(value)
          .ok()
          .filter(|object| {
            unsafe { host_ref::<AbortSignal>(scope, *object) }.is_some()
          });
      let Some(signal) = signal else {
        return Err(OpError::type_("signal must be an AbortSignal"));
      };
      Some(signal)
    }
    None => None,
  };
  if let Some(signal) = signal
    && abort::is_aborted(scope, signal)?
  {
    reject_with_reason(scope, resolver, signal);
    return Ok(());
  }

  // What the task follows: the option, else the signal's priority.
  let follows = signal.filter(|signal| {
    priority.is_none()
      && unsafe { host_ref::<TaskSignal>(scope, *signal) }.is_some()
  });
  let (priority, inherited): (Priority, v8::Local<v8::Value>) = match follows {
    Some(signal) => (
      Priority::Signal(v8::Global::new(scope, signal)),
      signal.into(),
    ),
    None => {
      let priority = priority.unwrap_or(TaskPriority::UserVisible);
      (
        Priority::Fixed(priority),
        v8::String::new(scope, priority.name())
          .ok_or_else(|| OpError::type_("out of memory"))?
          .into(),
      )
    }
  };
  let abort_source: v8::Local<v8::Value> = match signal {
    Some(signal) => signal.into(),
    None => v8::undefined(scope).into(),
  };
  let state = v8::Array::new_with_elements(scope, &[abort_source, inherited]);
  let id = keep(
    scope,
    resolver,
    Some(callback),
    state.into(),
    priority,
    signal,
  )?;
  if delay.is_zero() {
    enqueue(scope, id);
  } else {
    let timer = yuzuko_core::schedule_host(delay, move |scope| {
      TASKS.with_borrow_mut(|tasks| {
        if let Some(task) = tasks.get_mut(&id) {
          task.timer = 0;
        }
      });
      enqueue(scope, id);
    });
    TASKS.with_borrow_mut(|tasks| {
      if let Some(task) = tasks.get_mut(&id) {
        task.timer = timer;
      }
    });
  }
  Ok(())
}

/// `scheduler.yield()`: the continuation of the current task, or a
/// `user-visible` one outside a task.
fn resume_later(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
) {
  let state = continuation::scheduling_state(scope);
  let (signal, inherited) = match v8::Local::<v8::Array>::try_from(state) {
    Ok(state) => (state.get_index(scope, 0), state.get_index(scope, 1)),
    Err(_) => (None, None),
  };
  let signal =
    signal.and_then(|value| v8::Local::<v8::Object>::try_from(value).ok());
  if let Some(signal) = signal
    && abort::is_aborted(scope, signal).unwrap_or(false)
  {
    reject_with_reason(scope, resolver, signal);
    return;
  }
  let priority = match inherited {
    Some(value) if value.is_string() => Priority::Fixed(
      TaskPriority::from_name(&util::string_or_empty(scope, value))
        .unwrap_or(TaskPriority::UserVisible),
    ),
    Some(value) => match v8::Local::<v8::Object>::try_from(value) {
      Ok(object) => Priority::Signal(v8::Global::new(scope, object)),
      Err(_) => Priority::Fixed(TaskPriority::UserVisible),
    },
    None => Priority::Fixed(TaskPriority::UserVisible),
  };
  match keep(scope, resolver, None, state, priority, signal) {
    Ok(id) => enqueue(scope, id),
    Err(error) => reject_with(scope, resolver, error),
  }
}

/// Stores a task and follows its abort signal.
fn keep(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  callback: Option<v8::Local<v8::Function>>,
  state: v8::Local<v8::Value>,
  priority: Priority,
  signal: Option<v8::Local<v8::Object>>,
) -> Result<u32, OpError> {
  let id = NEXT_TASK.get().wrapping_add(1);
  NEXT_TASK.set(id);
  let algorithm = match signal {
    Some(signal) => {
      let data = v8::Integer::new_from_unsigned(scope, id);
      let function = yuzuko_core::op::build(scope, |_| {
        v8::Function::builder(aborted).data(data.into())
      });
      abort::add_algorithm(scope, signal, function.into(), None);
      Some(v8::Global::new(scope, function))
    }
    None => None,
  };
  let context = continuation::context(scope);
  let task = Posted {
    resolver: v8::Global::new(scope, resolver),
    callback: callback.map(|callback| v8::Global::new(scope, callback)),
    context: v8::Global::new(scope, context),
    state: v8::Global::new(scope, state),
    priority,
    queued: 0,
    timer: 0,
    _abort: algorithm,
  };
  TASKS.with_borrow_mut(|tasks| tasks.insert(id, task));
  Ok(id)
}

fn enqueue(scope: &mut v8::PinScope, id: u32) {
  let found = TASKS.with_borrow(|tasks| {
    let task = tasks.get(&id)?;
    let signal = match &task.priority {
      Priority::Fixed(priority) => Err(*priority),
      Priority::Signal(signal) => Ok(signal.clone()),
    };
    Some((signal, task.callback.is_none()))
  });
  let Some((signal, is_continuation)) = found else {
    return;
  };
  let (priority, source) = match signal {
    Err(priority) => (priority, None),
    Ok(signal) => {
      let signal = v8::Local::new(scope, signal);
      match unsafe { host_ref::<TaskSignal>(scope, signal) } {
        Some(host) => (host.get().priority.get(), Some(host.get().source_id)),
        None => (TaskPriority::UserVisible, None),
      }
    }
  };
  let queued = queue::push(priority, is_continuation, source, move |scope| {
    run(scope, id);
  });
  TASKS.with_borrow_mut(|tasks| {
    if let Some(task) = tasks.get_mut(&id) {
      task.queued = queued;
    }
  });
}

fn run(scope: &mut v8::PinScope, id: u32) {
  let found = TASKS.with_borrow_mut(|tasks| {
    let task = tasks.get_mut(&id)?;
    task.queued = 0;
    Some((
      task.resolver.clone(),
      task.callback.clone(),
      task.context.clone(),
      task.state.clone(),
    ))
  });
  let Some((resolver, callback, context, state)) = found else {
    return;
  };
  let resolver = v8::Local::new(scope, resolver);
  match callback {
    None => {
      let undefined = v8::undefined(scope);
      let _ = resolver.resolve(scope, undefined.into());
    }
    Some(callback) => {
      let callback = v8::Local::new(scope, callback);
      let context = v8::Local::new(scope, context);
      let state = v8::Local::new(scope, state);
      let previous = continuation::set_context(scope, context);
      continuation::set_scheduling_state(scope, state);
      {
        v8::tc_scope!(let tc, scope);
        let receiver = v8::undefined(tc);
        // An abort from inside the callback has already rejected the promise.
        match callback.call(tc, receiver.into(), &[]) {
          Some(value) => {
            let _ = resolver.resolve(tc, value);
          }
          None => {
            if !tc.has_terminated()
              && let Some(exception) = tc.exception()
            {
              tc.reset();
              let _ = resolver.reject(tc, exception);
            }
          }
        }
      }
      continuation::restore(scope, previous);
    }
  }
  let _task = TASKS.with_borrow_mut(|tasks| tasks.remove(&id));
}

/// The abort algorithm of a task. The receiver is the signal.
fn aborted(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(id) = args.data().uint32_value(scope) else {
    return;
  };
  let Some(task) = TASKS.with_borrow_mut(|tasks| tasks.remove(&id)) else {
    return;
  };
  if task.queued != 0 {
    queue::cancel(task.queued);
  }
  if task.timer != 0 {
    yuzuko_core::cancel_host(task.timer);
  }
  let resolver = v8::Local::new(scope, task.resolver);
  reject_with_reason(scope, resolver, args.this());
}

fn reject_with_reason(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  signal: v8::Local<v8::Object>,
) {
  let reason = abort::signal_reason(scope, signal)
    .unwrap_or_else(|| v8::undefined(scope).into());
  let _ = resolver.reject(scope, reason);
}

type WeakSignal = v8::cppgc::WeakMember<HostObject<TaskSignal>>;

#[repr(C)]
#[derive(yuzuko_macros::Collected)]
pub struct TaskSignal {
  base: AbortSignal,
  /// Names this signal to the queue.
  source_id: u64,
  #[trace(skip)]
  priority: Cell<TaskPriority>,
  /// A `prioritychange` event is being dispatched.
  changing: Cell<bool>,
  /// Made by `TaskSignal.any`.
  dependent: Cell<bool>,
  /// The signal whose priority this one follows. Weak, as for abort.
  follows: RefCell<Option<WeakSignal>>,
  /// The signals that follow this one's priority.
  followers: RefCell<Vec<WeakSignal>>,
  /// Followers that have `prioritychange` listeners.
  observed_followers: RefCell<Vec<v8::cppgc::Member<HostObject<TaskSignal>>>>,
}

impl TaskSignal {
  fn fresh(priority: TaskPriority) -> Self {
    let source_id = NEXT_SOURCE.get() + 1;
    NEXT_SOURCE.set(source_id);
    Self {
      base: AbortSignal::fresh(),
      source_id,
      priority: Cell::new(priority),
      changing: Cell::new(false),
      dependent: Cell::new(false),
      follows: RefCell::new(None),
      followers: RefCell::new(Vec::new()),
      observed_followers: RefCell::new(Vec::new()),
    }
  }
}

fn adopt<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  priority: TaskPriority,
) -> v8::Local<'s, v8::Object> {
  let object = unsafe {
    yuzuko_core::op::wrap_instance(scope, TaskSignal::fresh(priority))
  };
  if let Some(host) = unsafe { host_ref::<TaskSignal>(scope, object) } {
    host.get().base.set_wrapper(scope, object);
  }
  object
}

#[op(inherit = AbortSignal, inspect_after = ["priority", "onprioritychange"])]
impl TaskSignal {
  #[constructor]
  fn new() -> Result<TaskSignal, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn priority(&self) -> String {
    self.priority.get().name().to_string()
  }

  #[static_method]
  #[length(1)]
  fn any(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let signal = adopt(scope, TaskPriority::UserVisible);
    abort::follow_signals(scope, signal, args.get(0))?;
    let options = dictionary(args.get(1))?;
    follow_priority(scope, signal, options)?;
    Ok(Js::new(scope, signal))
  }
}

/// The priority half of `TaskSignal.any`.
fn follow_priority(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  options: Option<v8::Local<v8::Object>>,
) -> Result<(), OpError> {
  let value = member(scope, options, "priority")?;
  let source = value
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    .filter(|object| {
      unsafe { host_ref::<TaskSignal>(scope, *object) }.is_some()
    });
  let Some(follower) = (unsafe { host_gc::<TaskSignal>(scope, signal) }) else {
    return Ok(());
  };
  let follower_value = &unsafe { follower.as_ref() }.value;
  follower_value.dependent.set(true);
  let Some(source) = source else {
    if let Some(value) = value {
      follower_value.priority.set(priority_value(scope, value)?);
    }
    return Ok(());
  };
  let Some(source) = (unsafe { host_gc::<TaskSignal>(scope, source) }) else {
    return Ok(());
  };
  let source_value = &unsafe { source.as_ref() }.value;
  follower_value.priority.set(source_value.priority.get());
  // Follow the controller's signal, not another follower. A follower of a
  // fixed priority has nothing to follow.
  let root = if source_value.dependent.get() {
    source_value
      .follows
      .borrow()
      .as_ref()
      .and_then(|member| unsafe { v8::cppgc::UnsafePtr::new(member) })
  } else {
    Some(source)
  };
  if let Some(root) = root {
    *follower_value.follows.borrow_mut() =
      Some(v8::cppgc::WeakMember::new(&root));
    let root = &unsafe { root.as_ref() }.value;
    let mut followers = root.followers.borrow_mut();
    followers.retain(|member| !member.get_rust_obj().is_null());
    followers.push(v8::cppgc::WeakMember::new(&follower));
  }
  Ok(())
}

/// Keeps a follower alive while it has `prioritychange` listeners.
pub(crate) fn sync_observers(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
) {
  let Some(follower) = (unsafe { host_gc::<TaskSignal>(scope, signal) }) else {
    return;
  };
  let value = &unsafe { follower.as_ref() }.value;
  let source = value
    .follows
    .borrow()
    .as_ref()
    .and_then(|member| unsafe { v8::cppgc::UnsafePtr::new(member) });
  let Some(source) = source else {
    return;
  };
  let wanted = value.base.listens_for("prioritychange");
  let mut observed = unsafe { source.as_ref() }
    .value
    .observed_followers
    .borrow_mut();
  observed.retain(|member| member.get_rust_obj() != follower.get_rust_obj());
  if wanted {
    observed.push(v8::cppgc::Member::new(&follower));
  }
}

fn change_priority(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  priority: TaskPriority,
) -> Result<(), OpError> {
  let Some(host) = (unsafe { host_ref::<TaskSignal>(scope, signal) }) else {
    return Ok(());
  };
  let value = host.get();
  if value.changing.get() {
    return Err(OpError::dom(
      "NotAllowedError",
      "setPriority() cannot be called while the priority is changing",
    ));
  }
  let previous = value.priority.get();
  if previous == priority {
    return Ok(());
  }
  value.changing.set(true);
  value.priority.set(priority);
  queue::reprioritize(value.source_id, priority);
  let event = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      TaskPriorityChangeEvent {
        base: Event::new("prioritychange", false, false, false, true),
        previous,
      },
    )
  };
  define_is_trusted(scope, event);
  let _ = target::dispatch(scope, signal, event);
  let followers = value
    .followers
    .borrow()
    .iter()
    .filter_map(|member| unsafe { v8::cppgc::UnsafePtr::new(member) })
    .collect::<Vec<_>>();
  let followers = followers
    .iter()
    .filter_map(|follower| {
      unsafe { follower.as_ref() }.value.base.wrapper(scope)
    })
    .collect::<Vec<_>>();
  for follower in followers {
    change_priority(scope, follower, priority)?;
  }
  if let Some(host) = unsafe { host_ref::<TaskSignal>(scope, signal) } {
    host.get().changing.set(false);
  }
  Ok(())
}

#[repr(C)]
#[derive(yuzuko_macros::Collected)]
pub struct TaskController {
  base: AbortController,
}

#[op(inherit = AbortController)]
impl TaskController {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<TaskController, OpError> {
    let options = dictionary(args.get(0))?;
    let priority = match member(scope, options, "priority")? {
      Some(value) => priority_value(scope, value)?,
      None => TaskPriority::UserVisible,
    };
    let signal = adopt(scope, priority);
    Ok(TaskController {
      base: AbortController::with_signal(scope, signal),
    })
  }

  #[length(1)]
  fn set_priority(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    if args.length() < 1 {
      return Err(OpError::type_("setPriority requires a priority"));
    }
    let priority = priority_value(scope, args.get(0))?;
    match self.base.signal_object(scope) {
      Some(signal) => change_priority(scope, signal, priority),
      None => Ok(()),
    }
  }
}

#[repr(C)]
#[derive(yuzuko_macros::Collected)]
pub struct TaskPriorityChangeEvent {
  base: Event,
  #[trace(skip)]
  previous: TaskPriority,
}

#[op(inherit = Event, inspect_after = ["previousPriority"])]
impl TaskPriorityChangeEvent {
  #[constructor]
  #[length(2)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<TaskPriorityChangeEvent, OpError> {
    if args.length() < 2 {
      return Err(OpError::type_(
        "TaskPriorityChangeEvent requires a type and previousPriority",
      ));
    }
    let base = Event::from_args(scope, args, false)?;
    let options = dictionary(args.get(1))?;
    let Some(previous) = member(scope, options, "previousPriority")? else {
      return Err(OpError::type_("previousPriority is required"));
    };
    let previous = priority_value(scope, previous)?;
    Ok(TaskPriorityChangeEvent { base, previous })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    let _ = self;
    define_is_trusted(scope, object);
  }

  #[getter]
  fn previous_priority(&self) -> String {
    self.previous.name().to_string()
  }
}

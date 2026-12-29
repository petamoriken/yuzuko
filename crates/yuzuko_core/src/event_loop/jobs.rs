//! Background work whose result runs on the main thread.
//!
//! Decoding and fetch must not call V8. The event loop drains each result
//! as a task and keeps running while a job is in flight. [`spawn`] shares
//! one process-wide pool, which grows while its threads are busy.

use std::any::Any;
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(any(feature = "tcp", feature = "udp"))]
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::host;

/// Most pool threads at once. `docs/spec.md` states this number.
const MAX_THREADS: usize = 512;

/// A pool thread with nothing to do for this long exits.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10);

type Work = Box<dyn FnOnce() + Send>;

struct PoolState {
  queue: VecDeque<Work>,
  idle: usize,
  threads: usize,
}

static POOL: Mutex<PoolState> = Mutex::new(PoolState {
  queue: VecDeque::new(),
  idle: 0,
  threads: 0,
});

static QUEUED: Condvar = Condvar::new();

type JobCallback = Box<dyn FnOnce(Box<dyn Any + Send>)>;

thread_local! {
  static CALLBACKS: RefCell<HashMap<u64, JobCallback>> =
    RefCell::new(HashMap::new());
  /// The scope `poll` is running. Callbacks borrow it and must not store it.
  static ACTIVE: Cell<*mut ()> = const { Cell::new(std::ptr::null_mut()) };
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Runs `work` on the host pool. `finish` runs later on the realm thread.
///
/// The pool has up to [`MAX_THREADS`] threads for the process. A job waits
/// only while that many are busy. A panic in `work` becomes `Err(())`. So does a job
/// the pool cannot accept; `work` then does not run.
pub fn spawn<T: Send + 'static>(
  work: impl FnOnce() -> T + Send + 'static,
  finish: impl FnOnce(&mut v8::PinScope, Result<T, ()>) + 'static,
) {
  spawn_job(work, finish);
}

/// [`spawn`], returning the id that `set_job_referenced` takes.
pub(crate) fn spawn_job<T: Send + 'static>(
  work: impl FnOnce() -> T + Send + 'static,
  finish: impl FnOnce(&mut v8::PinScope, Result<T, ()>) + 'static,
) -> u64 {
  let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
  CALLBACKS.with(|callbacks| {
    callbacks.borrow_mut().insert(
      id,
      Box::new(move |value| {
        let Ok(value) = value.downcast::<Result<T, ()>>() else {
          return;
        };
        with_active(|scope| finish(scope, *value));
      }),
    );
  });
  let queue = host::queue();
  queue.job_started(id);
  let worker = queue.clone();
  let queued = dispatch(move || {
    let value = catch_unwind(AssertUnwindSafe(work)).map_err(|_| ());
    worker.job_finished(id, Box::new(value));
  });
  if !queued {
    queue.job_finished(id, Box::new(Err::<T, ()>(())));
  }
  id
}

/// Runs `work` on the host pool and returns a promise that `finish` settles.
///
/// An op that computes uses this so the event loop keeps running. It reads its
/// JavaScript arguments first, and `finish` makes the JavaScript result.
pub fn offload<T: Send + 'static>(
  scope: &mut v8::PinScope,
  work: impl FnOnce() -> T + Send + 'static,
  finish: impl FnOnce(
    &mut v8::PinScope,
    v8::Local<v8::PromiseResolver>,
    Result<T, ()>,
  ) + 'static,
) -> Result<crate::op::Js, crate::op::OpError> {
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(crate::op::OpError::type_("Promise failed"));
  };
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  let promise = v8::Global::new(scope, promise);
  let resolver = v8::Global::new(scope, resolver);
  spawn(work, move |scope, result| {
    let resolver = v8::Local::new(scope, &resolver);
    finish(scope, resolver, result);
  });
  Ok(crate::op::Js(promise))
}

/// Runs `work` like [`spawn`] and returns a promise for its result.
///
/// On the main thread `apply` turns `data` and a success into the
/// fulfillment value. A failure from `work` or `apply` rejects with
/// `reject`. A panic in `work` fails with `panicked`. A promise that cannot
/// be created is a `TypeError` with `no_promise`.
#[cfg(any(feature = "tcp", feature = "udp"))]
pub(crate) fn settle<T: Send + 'static, F: Send + 'static, D: 'static>(
  scope: &mut v8::PinScope,
  no_promise: &'static str,
  panicked: F,
  work: impl FnOnce() -> Result<T, F> + Send + 'static,
  data: D,
  apply: for<'s> fn(
    &mut v8::PinScope<'s, '_>,
    D,
    T,
  ) -> Result<v8::Local<'s, v8::Value>, F>,
  reject: for<'s> fn(&mut v8::PinScope<'s, '_>, &F) -> v8::Local<'s, v8::Value>,
) -> Result<crate::op::Js, crate::op::OpError> {
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(crate::op::OpError::type_(no_promise));
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  let promise_global = v8::Global::new(scope, promise_value);
  let resolver_global = v8::Global::new(scope, resolver);
  spawn(work, move |scope, result| {
    let resolver = v8::Local::new(scope, &resolver_global);
    let outcome = match result {
      Ok(value) => value,
      Err(()) => Err(panicked),
    };
    let mapped = match outcome {
      Ok(value) => apply(scope, data, value),
      Err(fail) => Err(fail),
    };
    match mapped {
      Ok(value) => {
        let _ = resolver.resolve(scope, value);
      }
      Err(fail) => {
        let error = reject(scope, &fail);
        let _ = resolver.reject(scope, error);
      }
    }
  });
  Ok(crate::op::Js(promise_global))
}

/// One non-blocking attempt. [`Pace::Later`] means the pool thread is free
/// while the caller waits.
#[cfg(any(feature = "tcp", feature = "udp"))]
pub(crate) enum Pace<T> {
  Ready(T),
  Later,
}

#[cfg(any(feature = "tcp", feature = "udp"))]
pub(crate) type Step<T> = Arc<dyn Fn() -> Pace<T> + Send + Sync>;

/// The jobs and timers that the operations of one handle wait on, so that
/// `ref` and `unref` reach them.
#[cfg(any(feature = "tcp", feature = "udp"))]
#[derive(Default)]
pub(crate) struct Waits {
  state: std::sync::Mutex<WaitState>,
}

#[cfg(any(feature = "tcp", feature = "udp"))]
#[derive(Default)]
struct WaitState {
  unreferenced: bool,
  jobs: std::collections::HashSet<u64>,
  timers: std::collections::HashSet<i32>,
}

#[cfg(any(feature = "tcp", feature = "udp"))]
impl Waits {
  fn state(&self) -> std::sync::MutexGuard<'_, WaitState> {
    self.state.lock().unwrap_or_else(|error| error.into_inner())
  }

  #[cfg(feature = "tcp")]
  pub(crate) fn set_referenced(&self, referenced: bool) {
    let mut state = self.state();
    state.unreferenced = !referenced;
    for id in &state.jobs {
      host::queue().set_job_referenced(*id, referenced);
    }
    for id in &state.timers {
      if referenced {
        super::timers::ref_host_timer(*id);
      } else {
        super::timers::unref_host_timer(*id);
      }
    }
  }

  fn job(&self, id: u64) {
    let mut state = self.state();
    state.jobs.insert(id);
    if state.unreferenced {
      host::queue().set_job_referenced(id, false);
    }
  }

  fn timer(&self, id: i32) {
    let mut state = self.state();
    state.timers.insert(id);
    if state.unreferenced {
      super::timers::unref_host_timer(id);
    }
  }
}

#[cfg(any(feature = "tcp", feature = "udp"))]
fn drive_step<T, Finish>(
  delay: std::time::Duration,
  step: Step<T>,
  waits: Option<Arc<Waits>>,
  finish: Finish,
) where
  T: Send + 'static,
  Finish: FnOnce(&mut v8::PinScope, Result<T, ()>) + 'static,
{
  let worker = Arc::clone(&step);
  let job = std::rc::Rc::new(std::cell::Cell::new(0));
  let finished = std::rc::Rc::clone(&job);
  let held = waits.clone();
  let id = spawn_job(
    move || worker(),
    move |scope, result| match result {
      _ if {
        if let Some(waits) = &waits {
          waits.state().jobs.remove(&finished.get());
        }
        false
      } => {}
      Ok(Pace::Ready(value)) => {
        drop(step);
        finish(scope, Ok(value));
      }
      Err(()) => {
        drop(step);
        finish(scope, Err(()));
      }
      Ok(Pace::Later) => {
        let timer = std::rc::Rc::new(std::cell::Cell::new(0));
        let fired = std::rc::Rc::clone(&timer);
        let held = waits.clone();
        let id = super::timers::schedule_host(delay, move |_scope| {
          if let Some(waits) = &waits {
            waits.state().timers.remove(&fired.get());
          }
          drive_step(delay, step, waits, finish);
        });
        timer.set(id);
        if let Some(waits) = held {
          waits.timer(id);
        }
      }
    },
  );
  job.set(id);
  if let Some(waits) = held {
    waits.job(id);
  }
}

/// Like [`settle`], but [`Pace::Later`] from `step` polls again after `delay`
/// without holding a pool thread. The promise settles once.
#[cfg(feature = "udp")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn settle_paced<T: Send + 'static, F: Send + 'static, D: 'static>(
  scope: &mut v8::PinScope,
  no_promise: &'static str,
  panicked: F,
  delay: std::time::Duration,
  step: Step<Result<T, F>>,
  data: D,
  apply: for<'s> fn(
    &mut v8::PinScope<'s, '_>,
    D,
    T,
  ) -> Result<v8::Local<'s, v8::Value>, F>,
  reject: for<'s> fn(&mut v8::PinScope<'s, '_>, &F) -> v8::Local<'s, v8::Value>,
) -> Result<crate::op::Js, crate::op::OpError> {
  settle_paced_held(
    scope, no_promise, panicked, delay, step, data, apply, reject, None,
  )
}

/// [`settle_paced`], keeping the event loop alive only while `waits` is
/// referenced.
#[cfg(any(feature = "tcp", feature = "udp"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn settle_paced_held<
  T: Send + 'static,
  F: Send + 'static,
  D: 'static,
>(
  scope: &mut v8::PinScope,
  no_promise: &'static str,
  panicked: F,
  delay: std::time::Duration,
  step: Step<Result<T, F>>,
  data: D,
  apply: for<'s> fn(
    &mut v8::PinScope<'s, '_>,
    D,
    T,
  ) -> Result<v8::Local<'s, v8::Value>, F>,
  reject: for<'s> fn(&mut v8::PinScope<'s, '_>, &F) -> v8::Local<'s, v8::Value>,
  waits: Option<Arc<Waits>>,
) -> Result<crate::op::Js, crate::op::OpError> {
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(crate::op::OpError::type_(no_promise));
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  let promise_global = v8::Global::new(scope, promise_value);
  let resolver_global = v8::Global::new(scope, resolver);
  drive_step(delay, step, waits, move |scope, result| {
    let resolver = v8::Local::new(scope, &resolver_global);
    let outcome = match result {
      Ok(value) => value,
      Err(()) => Err(panicked),
    };
    let mapped = match outcome {
      Ok(value) => apply(scope, data, value),
      Err(fail) => Err(fail),
    };
    match mapped {
      Ok(value) => {
        let _ = resolver.resolve(scope, value);
      }
      Err(fail) => {
        let error = reject(scope, &fail);
        let _ = resolver.reject(scope, error);
      }
    }
  });
  Ok(crate::op::Js(promise_global))
}

/// Registers `finish` and keeps the event loop awake until `notify`.
///
/// The worker that produces the result calls `notify` from any thread.
/// Dropping the handle without `notify` still delivers `finish`, so a body
/// pump cannot leave the event loop waiting.
pub fn listen(finish: impl FnOnce(&mut v8::PinScope) + 'static) -> Listen {
  let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
  CALLBACKS.with(|callbacks| {
    callbacks.borrow_mut().insert(
      id,
      Box::new(move |_value| {
        with_active(finish);
      }),
    );
  });
  let queue = host::queue();
  queue.job_started(id);
  Listen {
    id,
    queue,
    live: true,
  }
}

pub struct Listen {
  id: u64,
  queue: std::sync::Arc<crate::event_loop::platform::TaskQueue>,
  live: bool,
}

impl Listen {
  pub fn id(&self) -> u64 {
    self.id
  }

  pub fn notify(mut self) {
    self.complete();
  }

  fn complete(&mut self) {
    if self.live {
      self.live = false;
      self.queue.job_finished(self.id, Box::new(()));
    }
  }
}

impl Drop for Listen {
  fn drop(&mut self) {
    self.complete();
  }
}

/// Whether the pending [`listen`] of `id` keeps the process alive.
pub fn set_listen_referenced(id: u64, referenced: bool) {
  host::queue().set_job_referenced(id, referenced);
}

#[cfg(feature = "ffi")]
type PortHandler = std::rc::Rc<dyn Fn(&mut v8::PinScope, Box<dyn Any + Send>)>;

#[cfg(feature = "ffi")]
thread_local! {
  static PORTS: RefCell<HashMap<u64, PortHandler>> =
    RefCell::new(HashMap::new());
}

/// Messages from any thread to a handler on the realm thread.
#[cfg(feature = "ffi")]
pub(crate) struct Port {
  id: u64,
  queue: std::sync::Arc<crate::event_loop::platform::TaskQueue>,
  referenced: std::sync::atomic::AtomicBool,
}

#[cfg(feature = "ffi")]
impl Port {
  /// An unreferenced port does not keep the event loop alive.
  pub(crate) fn open(
    handler: impl Fn(&mut v8::PinScope, Box<dyn Any + Send>) + 'static,
  ) -> Self {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    PORTS.with_borrow_mut(|ports| {
      ports.insert(id, std::rc::Rc::new(handler));
    });
    Self {
      id,
      queue: host::queue(),
      referenced: std::sync::atomic::AtomicBool::new(false),
    }
  }

  pub(crate) fn send(&self, message: Box<dyn Any + Send>) {
    self.queue.job_finished(self.id, message);
    // Delivery ends a job, so a referenced port starts it again.
    if self.referenced.load(Ordering::SeqCst) {
      self.queue.job_started(self.id);
    }
  }

  pub(crate) fn set_referenced(&self, referenced: bool) {
    self.referenced.store(referenced, Ordering::SeqCst);
    if referenced {
      self.queue.job_started(self.id);
    } else {
      self.queue.job_stopped(self.id);
    }
  }

  /// Drops the handler. A message still queued is dropped with it.
  pub(crate) fn close(&self) {
    self.set_referenced(false);
    let id = self.id;
    PORTS.with_borrow_mut(|ports| {
      ports.remove(&id);
    });
  }
}

/// Queues `finish` as a task. No background thread runs.
#[inline]
pub fn enqueue(finish: impl FnOnce(&mut v8::PinScope) + 'static) {
  queue_job(finish, false);
}

/// Queues `finish` ahead of jobs queued with [`enqueue`].
///
/// A due timer and a due animation frame still run first. The audio refill
/// uses this while the output ring is below its low watermark, so a decoder
/// continuation cannot keep the device in silence.
#[inline]
pub fn enqueue_preferred(finish: impl FnOnce(&mut v8::PinScope) + 'static) {
  queue_job(finish, true);
}

fn queue_job(finish: impl FnOnce(&mut v8::PinScope) + 'static, urgent: bool) {
  let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
  CALLBACKS.with(|callbacks| {
    callbacks.borrow_mut().insert(
      id,
      Box::new(move |_value| {
        with_active(finish);
      }),
    );
  });
  let queue = host::queue();
  queue.job_started(id);
  if urgent {
    queue.job_finished_urgent(id, Box::new(()));
  } else {
    queue.job_finished(id, Box::new(()));
  }
}

/// Drops callbacks for a realm that is going away. Late results are ignored.
pub fn clear() {
  CALLBACKS.with(|callbacks| callbacks.borrow_mut().clear());
  #[cfg(feature = "ffi")]
  PORTS.with_borrow_mut(HashMap::clear);
}

/// Runs one completed job. Returns whether one was waiting.
#[inline]
pub fn poll(scope: &mut v8::PinScope) -> bool {
  let Some((id, value)) = host::queue().pop_job() else {
    return false;
  };
  host::with_mut(|state| state.timer_ran_last = false);
  #[cfg(feature = "ffi")]
  if let Some(handler) = PORTS.with_borrow(|ports| ports.get(&id).cloned()) {
    let ptr = scope as *mut v8::PinScope as *mut ();
    let previous = ACTIVE.with(|slot| slot.replace(ptr));
    with_active(|scope| handler(scope, value));
    ACTIVE.with(|slot| slot.set(previous));
    return true;
  }
  let callback = CALLBACKS.with(|callbacks| callbacks.borrow_mut().remove(&id));
  if let Some(callback) = callback {
    let ptr = scope as *mut v8::PinScope as *mut ();
    let previous = ACTIVE.with(|slot| slot.replace(ptr));
    callback(value);
    ACTIVE.with(|slot| slot.set(previous));
  }
  true
}

fn with_active(finish: impl FnOnce(&mut v8::PinScope)) {
  ACTIVE.with(|slot| {
    let ptr = slot.get();
    assert!(!ptr.is_null(), "job callback outside the event loop");
    // Safety: `poll` set this to the scope it is currently borrowing, and
    // restores the previous pointer before it returns. The callback must not
    // keep a reference to the scope.
    let scope = unsafe { &mut *ptr.cast::<v8::PinScope>() };
    finish(scope);
  });
}

pub fn pending() -> bool {
  host::queue().jobs_pending()
}

/// Queues `work`, and starts a thread when no idle one will take it.
///
/// A job may block for as long as another job needs to run, such as a file
/// lock or a request to this process, so a busy pool grows.
fn dispatch(work: impl FnOnce() + Send + 'static) -> bool {
  let mut state = lock_pool();
  state.queue.push_back(Box::new(work));
  if state.queue.len() > state.idle && state.threads < MAX_THREADS {
    let started = std::thread::Builder::new()
      .name("yuzuko-job".to_string())
      .spawn(run_worker);
    if started.is_ok() {
      // Detach. The worker exits after it has been idle.
      state.threads += 1;
    } else if state.threads == 0 {
      state.queue.pop_back();
      return false;
    }
  }
  drop(state);
  QUEUED.notify_one();
  true
}

fn lock_pool() -> MutexGuard<'static, PoolState> {
  POOL.lock().unwrap_or_else(|error| error.into_inner())
}

fn run_worker() {
  let mut state = lock_pool();
  loop {
    if let Some(work) = state.queue.pop_front() {
      drop(state);
      // `spawn` catches a panic inside the host call and still finishes the
      // job. This catch keeps the worker alive when that finish panics.
      let _ = catch_unwind(AssertUnwindSafe(work));
      state = lock_pool();
      continue;
    }
    state.idle += 1;
    let (next, waited) = QUEUED
      .wait_timeout(state, IDLE_TIMEOUT)
      .unwrap_or_else(|error| error.into_inner());
    state = next;
    state.idle -= 1;
    if waited.timed_out() && state.queue.is_empty() {
      state.threads -= 1;
      return;
    }
  }
}

#[cfg(test)]
mod tests {
  use std::sync::mpsc;
  use std::time::Duration;

  use super::dispatch;

  #[test]
  fn blocked_jobs_do_not_stop_a_later_job() {
    let mut releases = Vec::new();
    for _ in 0..32 {
      let (release, blocked) = mpsc::channel::<()>();
      releases.push(release);
      assert!(dispatch(move || {
        let _ = blocked.recv();
      }));
    }
    let (ran, done) = mpsc::channel();
    assert!(dispatch(move || {
      let _ = ran.send(());
    }));
    done
      .recv_timeout(Duration::from_secs(10))
      .expect("the later job did not run");
    drop(releases);
  }
}

//! The thread of one decoder.
//!
//! A platform session stays on the thread that opened it, so each configured
//! decoder owns a thread, and the session is opened, used, and dropped there.
//! Dropping the [`Worker`] ends the thread after the call it is running.
//!
//! A video decoder on macOS has no thread of its own: VideoToolbox runs its
//! own threads. Its session is created on a short-lived thread and used from
//! the realm thread. Other work runs in the call, a hardware decode reports
//! from VideoToolbox's thread, and `finish` runs in a later task.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

/// Room for the software decoders, which recurse deeper than a job does.
const STACK: usize = 8 * 1024 * 1024;

/// Takes the result of one call.
pub(crate) type Done<R> = Box<dyn FnOnce(R) + Send>;

type Job<B> = Box<dyn FnOnce(&mut Option<B>) + Send>;

pub(crate) enum Worker<B> {
  Thread(mpsc::Sender<Job<B>>),
  Inline(Rc<RefCell<Option<B>>>),
}

impl<B: 'static> Worker<B> {
  /// The worker of a video decoder.
  pub(crate) fn video() -> Option<Self> {
    if cfg!(target_os = "macos") {
      Some(Self::Inline(Rc::new(RefCell::new(None))))
    } else {
      Self::start()
    }
  }

  pub(crate) fn start() -> Option<Self> {
    let (jobs, queued) = mpsc::channel::<Job<B>>();
    std::thread::Builder::new()
      .name("yuzuko-codec".to_string())
      .stack_size(STACK)
      .spawn(move || {
        let mut backend = None;
        for job in queued {
          job(&mut backend);
        }
      })
      .ok()?;
    Some(Self::Thread(jobs))
  }

  /// Runs `work` where the session lives, then `finish` on the realm thread.
  /// `finish` gets `None` when `work` panicked or could not run. The event
  /// loop stays alive until then.
  pub(crate) fn call<R: Send + 'static>(
    &self,
    work: impl FnOnce(&mut Option<B>) -> R + Send + 'static,
    finish: impl FnOnce(&mut v8::PinScope, Option<R>) + 'static,
  ) {
    self.call_later(|backend, done: Done<R>| done(work(backend)), finish);
  }

  /// Like [`Worker::call`], where `work` hands its result to `done`, now or
  /// later from any thread. `finish` gets `None` when `done` is dropped.
  pub(crate) fn call_later<R: Send + 'static>(
    &self,
    work: impl FnOnce(&mut Option<B>, Done<R>) + Send + 'static,
    finish: impl FnOnce(&mut v8::PinScope, Option<R>) + 'static,
  ) {
    let result = Arc::new(Mutex::new(None));
    let output = Arc::clone(&result);
    let listen = yuzuko_core::listen(move |scope| {
      let value = result.lock().unwrap_or_else(PoisonError::into_inner).take();
      finish(scope, value);
    });
    let job = move |backend: &mut Option<B>| {
      let done: Done<R> = Box::new(move |value| {
        *output.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        listen.notify();
      });
      // A panic drops `done`.
      let _ = catch_unwind(AssertUnwindSafe(|| work(backend, done)));
    };
    match self {
      // A job that is never run drops `listen`, which still calls `finish`.
      Self::Thread(jobs) => drop(jobs.send(Box::new(job))),
      Self::Inline(backend) => job(&mut backend.borrow_mut()),
    }
  }
}

#[cfg(target_os = "macos")]
impl<B: Send + 'static> Worker<B> {
  /// Opens the session with `open`, then runs `finish`. Creating a
  /// VideoToolbox session takes long enough that a worker without a thread
  /// opens it on one of its own and takes the result back.
  pub(crate) fn open<E: Send + 'static>(
    &self,
    open: impl FnOnce() -> Result<B, E> + Send + 'static,
    finish: impl FnOnce(&mut v8::PinScope, Option<Result<(), E>>) + 'static,
  ) {
    let backend = match self {
      Self::Thread(_) => {
        return self.call(
          move |backend| open().map(|open| *backend = Some(open)),
          finish,
        );
      }
      Self::Inline(backend) => Rc::clone(backend),
    };
    let result: Arc<Mutex<Option<Result<B, E>>>> = Arc::new(Mutex::new(None));
    let output = Arc::clone(&result);
    let listen = yuzuko_core::listen(move |scope| {
      let value = result.lock().unwrap_or_else(PoisonError::into_inner).take();
      let value =
        value.map(|value| value.map(|open| *backend.borrow_mut() = Some(open)));
      finish(scope, value);
    });
    // A thread that does not start drops `listen`, which still calls `finish`.
    let _ = std::thread::Builder::new()
      .name("yuzuko-codec-open".to_string())
      .stack_size(STACK)
      .spawn(move || {
        let value = catch_unwind(AssertUnwindSafe(open)).ok();
        *output.lock().unwrap_or_else(PoisonError::into_inner) = value;
        listen.notify();
      });
  }
}

/// Elsewhere every worker has a thread, which opens the session it keeps.
#[cfg(not(target_os = "macos"))]
impl<B: 'static> Worker<B> {
  pub(crate) fn open<E: Send + 'static>(
    &self,
    open: impl FnOnce() -> Result<B, E> + Send + 'static,
    finish: impl FnOnce(&mut v8::PinScope, Option<Result<(), E>>) + 'static,
  ) {
    self.call(
      move |backend| open().map(|open| *backend = Some(open)),
      finish,
    );
  }
}

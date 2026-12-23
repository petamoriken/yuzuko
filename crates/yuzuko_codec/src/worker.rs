//! The thread of one decoder.
//!
//! A platform session stays on the thread that opened it, so each configured
//! decoder owns a thread, and the session is opened, used, and dropped there.
//! Dropping the [`Worker`] ends the thread after the call it is running.
//!
//! A video decoder on macOS has no thread of its own: VideoToolbox runs its
//! own threads, and its sessions are used from the realm thread. The work runs
//! in the call, a hardware decode reports from VideoToolbox's thread, and
//! `finish` runs in a later task. A software video decoder
//! on macOS has a thread like any other.

#[cfg(target_os = "macos")]
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

/// Room for the software decoders, which recurse deeper than a job does.
const STACK: usize = 8 * 1024 * 1024;

/// Takes the result of one call.
pub(crate) type Done<R> = Box<dyn FnOnce(R) + Send>;

type Job<B> = Box<dyn FnOnce(&mut Option<B>) + Send>;

pub(crate) enum Worker<B> {
  Thread(mpsc::Sender<Job<B>>),
  #[cfg(target_os = "macos")]
  Inline(RefCell<Option<B>>),
}

impl<B: 'static> Worker<B> {
  /// A worker that runs on the calling thread, holding `backend`.
  #[cfg(target_os = "macos")]
  pub(crate) fn inline(backend: Option<B>) -> Self {
    Self::Inline(RefCell::new(backend))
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
    static CALLS: std::sync::atomic::AtomicUsize =
      std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    crate::diag(format_args!("call {call} start"));
    let result = Arc::new(Mutex::new(None));
    let output = Arc::clone(&result);
    let listen = yuzuko_core::listen(move |scope| {
      let value = result.lock().unwrap_or_else(PoisonError::into_inner).take();
      crate::diag(format_args!(
        "call {call} finish has_value={}",
        value.is_some()
      ));
      finish(scope, value);
      crate::diag(format_args!("call {call} finished"));
    });
    let job = move |backend: &mut Option<B>| {
      let done: Done<R> = Box::new(move |value| {
        *output.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        crate::diag(format_args!("call {call} notify"));
        listen.notify();
      });
      // A panic drops `done`.
      let _ = catch_unwind(AssertUnwindSafe(|| work(backend, done)));
      crate::diag(format_args!("call {call} work returned"));
    };
    match self {
      // A job that is never run drops `listen`, which still calls `finish`.
      Self::Thread(jobs) => drop(jobs.send(Box::new(job))),
      #[cfg(target_os = "macos")]
      Self::Inline(backend) => job(&mut backend.borrow_mut()),
    }
  }
}

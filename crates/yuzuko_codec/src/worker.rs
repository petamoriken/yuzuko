//! The thread of one decoder.
//!
//! A platform session stays on the thread that opened it, so each configured
//! decoder owns a thread, and the session is opened, used, and dropped there.
//! Dropping the [`Worker`] ends the thread after the call it is running.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

/// Room for the software decoders, which recurse deeper than a job does.
pub(crate) fn diag(text: std::fmt::Arguments) {
  let ms = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis() % 1_000_000)
    .unwrap_or(0);
  eprintln!("DIAG t={ms} {:?} {text}", std::thread::current().id());
}

const STACK: usize = 8 * 1024 * 1024;

type Job<B> = Box<dyn FnOnce(&mut Option<B>) + Send>;

pub(crate) struct Worker<B> {
  jobs: mpsc::Sender<Job<B>>,
}

impl<B: 'static> Worker<B> {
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
    Some(Self { jobs })
  }

  /// Runs `work` on the decoder thread, then `finish` on the realm thread.
  /// `finish` gets `None` when `work` panicked or could not run. The event
  /// loop stays alive until then.
  #[track_caller]
  pub(crate) fn call<R: Send + 'static>(
    &self,
    work: impl FnOnce(&mut Option<B>) -> R + Send + 'static,
    finish: impl FnOnce(&mut v8::PinScope, Option<R>) + 'static,
  ) {
    let result = Arc::new(Mutex::new(None));
    let output = Arc::clone(&result);
    let listen = yuzuko_core::listen(move |scope| {
      let value = result.lock().unwrap_or_else(PoisonError::into_inner).take();
      finish(scope, value);
    });
    let at = std::panic::Location::caller();
    // A job that is never run drops `listen`, which still calls `finish`.
    let _ = self.jobs.send(Box::new(move |backend| {
      let id = std::thread::current().id();
      diag(format_args!("job start {id:?} {}", at.line()));
      let value = catch_unwind(AssertUnwindSafe(|| work(backend))).ok();
      diag(format_args!("job end {id:?} {}", at.line()));
      *output.lock().unwrap_or_else(PoisonError::into_inner) = value;
      listen.notify();
    }));
  }
}

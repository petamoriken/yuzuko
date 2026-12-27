//! Runs the computation of a crypto operation on the job pool.
//!
//! The operation reads its arguments and copies their bytes first, so a
//! computation holds no V8 value.

use yuzuko_core::op::{Js, OpError};

/// Input past this many bytes is computed on the pool.
const LARGE: usize = 64 * 1024;

pub(crate) fn large(bytes: &[u8]) -> bool {
  bytes.len() > LARGE
}

/// Makes the result on the realm thread. It can cross threads, unlike its
/// value and its error.
type Then<T> = Box<dyn FnOnce() -> Result<T, OpError> + Send>;

pub(crate) enum Task<T> {
  Done(T),
  Pool(Box<dyn FnOnce() -> Then<T> + Send>),
}

/// [`OpError`] without the variant that holds a V8 value.
enum Failure {
  Type(String),
  Range(String),
  Dom(String, String),
}

impl Failure {
  fn new(error: OpError) -> Self {
    match error {
      OpError::Type(message) => Self::Type(message),
      OpError::Range(message) => Self::Range(message),
      OpError::Dom { name, message } => Self::Dom(name, message),
      // A computation has no scope to build an exception with.
      OpError::Thrown(_) => Self::Dom(
        "OperationError".to_string(),
        "The operation failed".to_string(),
      ),
    }
  }

  fn into_error(self) -> OpError {
    match self {
      Self::Type(message) => OpError::Type(message),
      Self::Range(message) => OpError::Range(message),
      Self::Dom(name, message) => OpError::Dom { name, message },
    }
  }
}

/// Runs `compute` in the call, or on the pool when `pool` is true.
pub(crate) fn run<T: Send + 'static>(
  pool: bool,
  compute: impl FnOnce() -> Result<T, OpError> + Send + 'static,
) -> Result<Task<T>, OpError> {
  if !pool {
    return compute().map(Task::Done);
  }
  Ok(Task::Pool(Box::new(move || {
    let result = compute().map_err(Failure::new);
    Box::new(move || result.map_err(Failure::into_error))
  })))
}

impl<T: 'static> Task<T> {
  /// Applies `next` on the realm thread.
  pub(crate) fn and_then<U: 'static>(
    self,
    next: impl FnOnce(T) -> Result<U, OpError> + Send + 'static,
  ) -> Result<Task<U>, OpError> {
    match self {
      Self::Done(value) => next(value).map(Task::Done),
      Self::Pool(compute) => Ok(Task::Pool(Box::new(move || {
        let then = compute();
        Box::new(move || then().and_then(next))
      }))),
    }
  }

  /// The promise of the operation. `resolve` and `reject` each make a
  /// settled promise.
  pub(crate) fn settle(
    task: Result<Self, OpError>,
    scope: &mut v8::PinScope,
    resolve: impl FnOnce(&mut v8::PinScope, T) -> Js + 'static,
    reject: fn(&mut v8::PinScope, OpError) -> Js,
  ) -> Js {
    // Reading the arguments may have ended the script.
    yuzuko_core::op::keep_terminating(scope);
    let compute = match task {
      Ok(Self::Done(value)) => return resolve(scope, value),
      Ok(Self::Pool(compute)) => compute,
      Err(error) => return reject(scope, error),
    };
    let promise =
      yuzuko_core::offload(scope, compute, move |scope, resolver, result| {
        let settled = match result.map(|then| then()) {
          Ok(Ok(value)) => resolve(scope, value),
          Ok(Err(error)) => reject(scope, error),
          Err(()) => reject(
            scope,
            OpError::dom("OperationError", "The operation failed"),
          ),
        };
        let settled = v8::Local::new(scope, &settled.0);
        resolver.resolve(scope, settled);
      });
    match promise {
      Ok(promise) => promise,
      Err(error) => reject(scope, error),
    }
  }
}

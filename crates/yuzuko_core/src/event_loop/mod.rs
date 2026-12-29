//! Task sources the runtime event loop drains: V8 foreground tasks,
//! background jobs, timers, and idle hooks.

pub(crate) mod idle;
pub(crate) mod jobs;
pub(crate) mod platform;
pub mod scheduler;
pub(crate) mod timers;

/// The shorter of two waits. `None` waits without a limit.
pub fn earliest(
  left: Option<std::time::Duration>,
  right: Option<std::time::Duration>,
) -> Option<std::time::Duration> {
  match (left, right) {
    (Some(left), Some(right)) => Some(left.min(right)),
    (left, right) => left.or(right),
  }
}

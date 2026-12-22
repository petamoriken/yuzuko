//! Waits for the GPU without blocking the event loop.
//!
//! wgpu stays on the thread that created the device, so that thread polls it
//! from a host timer until the work it is waiting for has run.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::Duration;

/// How long the thread does other work between two polls.
const INTERVAL: Duration = Duration::from_millis(1);

type Finish = Box<dyn FnOnce(&mut v8::PinScope)>;

struct Wait {
  device: wgpu::Device,
  ready: Box<dyn Fn() -> bool>,
  finish: Finish,
}

thread_local! {
  static WAITS: RefCell<VecDeque<Wait>> = const { RefCell::new(VecDeque::new()) };
  static SCHEDULED: Cell<bool> = const { Cell::new(false) };
}

/// Runs `finish` in a later task, once `ready` is true after a poll.
///
/// Waits finish in the order they were added, so a promise for earlier work
/// settles before a promise for later work.
pub(crate) fn after_gpu(
  device: wgpu::Device,
  ready: impl Fn() -> bool + 'static,
  finish: impl FnOnce(&mut v8::PinScope) + 'static,
) {
  WAITS.with_borrow_mut(|waits| {
    waits.push_back(Wait {
      device,
      ready: Box::new(ready),
      finish: Box::new(finish),
    });
  });
  schedule(Duration::ZERO);
}

fn schedule(delay: Duration) {
  if !SCHEDULED.replace(true) {
    yuzuko_core::schedule_host(delay, pump);
  }
}

fn pump(scope: &mut v8::PinScope) {
  SCHEDULED.set(false);
  let device =
    WAITS.with_borrow(|waits| waits.front().map(|wait| wait.device.clone()));
  let Some(device) = device else {
    return;
  };
  // A failed poll means the device is lost, which `ready` reports.
  let _ = device.poll(wgpu::PollType::Poll);
  // The borrow ends before `finish`, which may add a wait.
  while let Some(wait) = WAITS.with_borrow_mut(|waits| {
    if waits.front().is_some_and(|wait| (wait.ready)()) {
      waits.pop_front()
    } else {
      None
    }
  }) {
    (wait.finish)(scope);
  }
  if WAITS.with_borrow(|waits| !waits.is_empty()) {
    schedule(INTERVAL);
  }
}

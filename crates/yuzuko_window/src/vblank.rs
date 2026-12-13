//! Vertical blanks on Windows.
//!
//! Each window with an animation frame armed has a thread that waits on the
//! DXGI output showing that window. A vertical blank is recorded with the
//! instant it ended and wakes the event loop, which starts the window's
//! cycle there. This is the Windows counterpart of the macOS display link.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::{
  CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput,
};

/// The latest refresh per surface that the event loop has not read yet.
static REFRESHES: Mutex<Option<HashMap<u64, Instant>>> = Mutex::new(None);

/// Wakes the event loop from the vertical-blank thread.
pub(crate) type Waker = Arc<dyn Fn() + Send + Sync>;

/// A wait that returns this soon did not wait for a refresh.
const SHORT_WAIT: Duration = Duration::from_micros(500);

/// This many short waits in a row mean the output does not report vertical
/// blanks, as on some remote sessions. The window then uses the timer.
const SHORT_WAIT_LIMIT: u32 = 8;

struct State {
  armed: bool,
  stop: bool,
  failed: bool,
  monitor: isize,
}

struct Shared {
  state: Mutex<State>,
  changed: Condvar,
}

/// The vertical-blank thread of one window. Dropping it ends the thread
/// after its current wait.
pub(crate) struct Source {
  shared: Arc<Shared>,
}

impl Source {
  pub(crate) fn start(id: u64, monitor: isize, wake: Waker) -> Option<Self> {
    let shared = Arc::new(Shared {
      state: Mutex::new(State {
        armed: false,
        stop: false,
        failed: false,
        monitor,
      }),
      changed: Condvar::new(),
    });
    let thread_shared = Arc::clone(&shared);
    std::thread::Builder::new()
      .name("yuzuko-vblank".to_string())
      .spawn(move || run(id, &thread_shared, &wake))
      .ok()?;
    Some(Self { shared })
  }

  /// Waits for refreshes of `monitor`. `false` when this output has no
  /// vertical blank to wait on.
  pub(crate) fn arm(&self, monitor: isize) -> bool {
    let mut state = lock(&self.shared.state);
    if state.failed {
      return false;
    }
    state.armed = true;
    state.monitor = monitor;
    self.shared.changed.notify_all();
    true
  }

  pub(crate) fn disarm(&self) {
    lock(&self.shared.state).armed = false;
  }
}

impl Drop for Source {
  fn drop(&mut self) {
    let mut state = lock(&self.shared.state);
    state.stop = true;
    self.shared.changed.notify_all();
  }
}

/// Refreshes recorded since the last call, one per surface.
pub(crate) fn take() -> Vec<(u64, Instant)> {
  lock(&REFRESHES)
    .as_mut()
    .map(|map| map.drain().collect())
    .unwrap_or_default()
}

/// The monitor that shows most of `hwnd`.
pub(crate) fn monitor_of(hwnd: isize) -> isize {
  use windows_sys::Win32::Graphics::Gdi::{
    MONITOR_DEFAULTTONEAREST, MonitorFromWindow,
  };
  unsafe { MonitorFromWindow(hwnd as _, MONITOR_DEFAULTTONEAREST) as isize }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn run(id: u64, shared: &Shared, wake: &Waker) {
  let mut factory: Option<IDXGIFactory1> = unsafe { CreateDXGIFactory1() }.ok();
  let mut current: Option<(isize, IDXGIOutput)> = None;
  let mut short = 0;
  loop {
    let monitor = {
      let mut state = lock(&shared.state);
      while !state.armed && !state.stop {
        state = shared
          .changed
          .wait(state)
          .unwrap_or_else(std::sync::PoisonError::into_inner);
      }
      if state.stop {
        return;
      }
      state.monitor
    };
    if current.as_ref().is_none_or(|(shown, _)| *shown != monitor) {
      current = output_for(&mut factory, monitor).map(|out| (monitor, out));
    }
    let Some((_, output)) = current.as_ref() else {
      fail(shared, wake);
      return;
    };
    let started = Instant::now();
    let waited = unsafe { output.WaitForVBlank() }.is_ok();
    let at = Instant::now();
    if !waited || at.duration_since(started) < SHORT_WAIT {
      short += 1;
      if short >= SHORT_WAIT_LIMIT {
        fail(shared, wake);
        return;
      }
      if !waited {
        // The output may have been removed. Look it up again.
        current = None;
        continue;
      }
    } else {
      short = 0;
    }
    lock(&REFRESHES)
      .get_or_insert_with(HashMap::new)
      .insert(id, at);
    wake();
  }
}

/// The DXGI output for `monitor`. A factory made before a display change
/// lists the old outputs, so a miss makes a new factory once.
fn output_for(
  factory: &mut Option<IDXGIFactory1>,
  monitor: isize,
) -> Option<IDXGIOutput> {
  if let Some(found) = factory.as_ref().and_then(|f| find(f, monitor)) {
    return Some(found);
  }
  *factory = unsafe { CreateDXGIFactory1() }.ok();
  factory.as_ref().and_then(|f| find(f, monitor))
}

fn find(factory: &IDXGIFactory1, monitor: isize) -> Option<IDXGIOutput> {
  let mut adapter_index = 0;
  while let Ok(adapter) = unsafe { factory.EnumAdapters1(adapter_index) } {
    let mut output_index = 0;
    while let Ok(output) = unsafe { adapter.EnumOutputs(output_index) } {
      if let Ok(desc) = unsafe { output.GetDesc() }
        && desc.Monitor.0 as isize == monitor
      {
        return Some(output);
      }
      output_index += 1;
    }
    adapter_index += 1;
  }
  None
}

/// The window waits for a refresh that will not come. Its fallback deadline
/// starts the cycle, and the next sync arms the timer.
fn fail(shared: &Shared, wake: &Waker) {
  lock(&shared.state).failed = true;
  wake();
}

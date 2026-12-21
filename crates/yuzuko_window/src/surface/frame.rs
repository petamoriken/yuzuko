//! Per-surface animation frames on the runtime event loop.

use std::time::{Duration, Instant};

use yuzuko_core::LoopInterest;

use crate::input;
use crate::input::gamepad;
use crate::native;
use crate::surface;
use crate::surface::inbox;

/// A pump that waited this long was held until a display refresh.
///
/// The same amount is how early that refresh may land before the deadline.
/// A full frame of slack would run a slower window on a faster display's wake.
const REFRESH_WAIT: Duration = Duration::from_millis(2);

struct Turn {
  did: bool,
  frame: bool,
}

pub fn drive(scope: &mut v8::PinScope) -> bool {
  surface::apply_remote_presentation();
  // A refresh that already fired is the start of this cycle. Pumping first
  // would spend the interval the callback has until the next refresh.
  let pending = run_ready(scope, Instant::now(), false);
  if pending.frame {
    return true;
  }
  let started = Instant::now();
  native::pump(Some(Duration::ZERO));
  let now = Instant::now();
  // The refresh often lands a fraction of a millisecond before a timer
  // deadline. Treat that wake as the frame, or the next pump waits again.
  let deadline = if started.elapsed() > REFRESH_WAIT {
    now + REFRESH_WAIT
  } else {
    now
  };
  let refreshed = run_ready(scope, deadline, false);
  if refreshed.frame {
    return true;
  }
  // The display link did not fire. A hidden window still animates.
  let fallback = run_ready(scope, now, true);
  pending.did || refreshed.did || fallback.did
}

pub fn interest() -> LoopInterest {
  LoopInterest {
    keep_alive: inbox::any_open() || crate::shell::tray::any_open(),
    next_wait: inbox::next_frame_wait(),
  }
}

pub fn wait(timeout: Option<Duration>) {
  // A macOS pump drains a queued wake and then still blocks until `timeout`.
  // Honor a poke that already arrived before entering that wait.
  if yuzuko_core::poll_task_poke() {
    return;
  }
  // The same refresh wait applies to a short frame timeout: a few hundred
  // microseconds still blocks until the next display refresh. Sleep outside
  // NSApplication when the next animation frame is what we are waiting for.
  if defer_os_pump(timeout) {
    yuzuko_core::wait_for_tasks(timeout);
    return;
  }
  let live = yuzuko_core::keeps_alive(yuzuko_core::agent_id());
  let long = timeout.is_none_or(|timeout| timeout > Duration::from_millis(5));
  if live && long {
    // Cap the OS wait while a worker is alive. A poke during `pump` does not
    // make that pump return, so the caller polls and reads the inbox.
    if !native::pump(Some(Duration::from_millis(5))) {
      yuzuko_core::wait_for_tasks(timeout);
    }
    return;
  }
  if !native::pump(timeout) {
    yuzuko_core::wait_for_tasks(timeout);
  }
}

/// Work done on this turn.
///
/// `frame` means a cycle ran. The caller must not wait for another refresh
/// before the event loop turns, or that wait would consume the interval the
/// callbacks just started.
fn run_ready(
  scope: &mut v8::PinScope,
  deadline: Instant,
  allow_fallback: bool,
) -> Turn {
  native::collect_refreshes();
  crate::shell::menu::poll(scope);
  crate::shell::clipboard::poll(scope);
  crate::shell::tray::poll(scope);
  crate::shell::dock::poll(scope);
  native::begin_present_turn();
  let mut did = false;
  let mut ran_frame = Vec::new();
  #[cfg(feature = "accessibility")]
  if crate::a11y::drain(scope) {
    did = true;
  }
  if gamepad::poll(scope) {
    did = true;
  }
  input::keyboard::poll(scope);
  for id in inbox::ids() {
    if inbox::has_input(id) {
      input::flush(scope, id);
      did = true;
    }
    if inbox::frame_due(id, deadline)
      || (allow_fallback && inbox::fallback_due(id, deadline))
    {
      surface::Window::run_frame(scope, id, deadline, allow_fallback);
      ran_frame.push(id);
      did = true;
    }
  }
  // A canvas dirtied by the task, or by a frame that did not present it,
  // is shown once. A present that already ran this turn is left alone.
  if surface::present_pending() {
    did = true;
  }
  // A present that outlasts the successor's deadline would make the next
  // turn due immediately, so this function would return before the OS pump.
  // That successor runs one period after the work above finishes.
  for id in &ran_frame {
    inbox::defer_elapsed_frame(*id);
  }
  Turn {
    did,
    frame: !ran_frame.is_empty(),
  }
}

fn defer_os_pump(timeout: Option<Duration>) -> bool {
  let Some(timeout) = timeout else {
    return false;
  };
  if !cfg!(target_os = "macos") {
    return false;
  }
  // The display link fires on the main run loop. Sleeping outside
  // NSApplication would miss the refresh that starts the cycle.
  if inbox::awaiting_display_refresh() {
    return false;
  }
  // A short timeout is the next timer, not a frame. `pump_app_events`
  // waits for the next refresh instead, so a 1 ms timer lands about 8 ms
  // later and fails the nesting test that expects a delay under 4 ms.
  if timeout <= Duration::from_millis(5) {
    return true;
  }
  // macOS also turns the rest of a frame into the next refresh after a
  // drawable has been presented. That wait sleeps outside NSApplication.
  inbox::next_frame_wait()
    .is_some_and(|frame| timeout <= frame.saturating_add(REFRESH_WAIT))
}

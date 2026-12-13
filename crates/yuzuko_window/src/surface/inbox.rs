//! Per-surface queue and drawing size. OS callbacks only touch this module.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// 60 Hz. Headless windows and an unknown monitor rate use this period.
pub const FRAME: Duration = Duration::from_nanos(16_666_667);

const MIN_REFRESH_MILLIHERTZ: u32 = 10_000;
const MAX_REFRESH_MILLIHERTZ: u32 = 1_000_000;

/// One frame at `rate` millihertz. Unknown and out-of-range rates are 60 Hz.
pub(crate) fn interval_from_millihertz(rate: Option<u32>) -> Duration {
  let Some(rate) = rate else {
    return FRAME;
  };
  // Keep the documented 60 Hz period identical to [`FRAME`].
  if rate == 60_000 {
    return FRAME;
  }
  if !(MIN_REFRESH_MILLIHERTZ..=MAX_REFRESH_MILLIHERTZ).contains(&rate) {
    return FRAME;
  }
  Duration::from_nanos(1_000_000_000_000 / u64::from(rate))
}

#[derive(Clone, Copy)]
pub struct Size {
  pub css_width: f64,
  pub css_height: f64,
  pub scale: f64,
  pub bitmap_width: f64,
  pub bitmap_height: f64,
}

impl Size {
  pub fn from_css(css_width: f64, css_height: f64, scale: f64) -> Self {
    let scale = if scale.is_finite() && scale > 0.0 {
      scale
    } else {
      1.0
    };
    Self {
      css_width,
      css_height,
      scale,
      bitmap_width: bitmap_px(css_width, scale),
      bitmap_height: bitmap_px(css_height, scale),
    }
  }
}

pub fn bitmap_px(css: f64, scale: f64) -> f64 {
  let value = (css * scale).round();
  if value.is_finite() && value > 0.0 {
    value
  } else {
    0.0
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
  Move,
  Down,
  Up,
  Cancel,
}

#[derive(Clone)]
pub struct RawPointer {
  pub kind: PointerKind,
  pub pointer_id: i32,
  pub pointer_type: String,
  pub is_primary: bool,
  pub x: f64,
  pub y: f64,
  pub screen_x: f64,
  pub screen_y: f64,
  pub button: i32,
  pub pressure: Option<f64>,
  pub movement_x: Option<f64>,
  pub movement_y: Option<f64>,
  pub ctrl: bool,
  pub shift: bool,
  pub alt: bool,
  pub meta: bool,
  pub tilt_x: i32,
  pub tilt_y: i32,
  pub twist: i32,
  pub width: f64,
  pub height: f64,
  pub tangential: f64,
}

#[derive(Clone)]
pub struct RawKey {
  pub down: bool,
  pub key: String,
  pub code: String,
  pub location: u32,
  pub repeat: bool,
  pub text: Option<String>,
  pub ctrl: bool,
  pub shift: bool,
  pub alt: bool,
  pub meta: bool,
}

#[derive(Clone)]
pub enum RawIme {
  Enabled,
  Preedit(String),
  Commit(String),
  Disabled,
}

#[derive(Clone)]
pub struct RawWheel {
  pub x: f64,
  pub y: f64,
  pub screen_x: f64,
  pub screen_y: f64,
  pub delta_x: f64,
  pub delta_y: f64,
  pub delta_z: f64,
  pub delta_mode: u32,
  pub ctrl: bool,
  pub shift: bool,
  pub alt: bool,
  pub meta: bool,
}

#[derive(Clone)]
pub enum Raw {
  Pointer(RawPointer),
  Key(RawKey),
  Ime(RawIme),
  Wheel(RawWheel),
  Focus,
  Blur,
  Resize,
  Media,
  /// `true` when the window is at least partly on screen.
  Visibility(bool),
  Close,
  Menu(String),
  /// One path from a file hover or a file drop.
  ///
  /// Consecutive paths of the same phase become one event.
  File {
    phase: FilePhase,
    path: String,
  },
  /// The hovered files left the window without a drop.
  FileCancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilePhase {
  Hover,
  Drop,
}

struct Pending {
  size: Size,
}

/// A display link that does not fire still starts a cycle this long after
/// one monitor period. The slack lets the link win when it lands on that
/// refresh. A hidden window has no link and uses this deadline.
const FALLBACK_SLACK: Duration = Duration::from_millis(2);

struct Slot {
  object: v8::Global<v8::Object>,
  size: Size,
  queue: VecDeque<Raw>,
  frame_at: Option<Instant>,
  /// Set while a cycle is inside `run_frame`. Cleared when that cycle
  /// returns. On the timer path this is also the deadline the running
  /// cycle started from, so the next callback stays one period later.
  frame_origin: Option<Instant>,
  /// Waiting for the next refresh to start a cycle. The instant is when
  /// the callback was queued.
  awaiting_since: Option<Instant>,
  /// A refresh fired while a cycle was still running. That refresh does
  /// not start another cycle. The wait for the following one restarts
  /// when this cycle returns.
  refresh_during_cycle: bool,
  frame_interval: Duration,
  ime: bool,
  /// Module-map generation that constructed this window.
  generation: u64,
  /// `file:` URL of the script that constructed this window.
  owner: Option<String>,
}

thread_local! {
  static PENDING: RefCell<HashMap<u64, Pending>> =
    RefCell::new(HashMap::new());
  static SLOTS: RefCell<HashMap<u64, Slot>> = RefCell::new(HashMap::new());
}

/// Monitor period of each open window, readable from a worker thread.
///
/// `SLOTS` stays on the main thread. `bind` publishes 60 Hz,
/// `set_frame_interval` replaces it, and `forget` removes the window.
static INTERVALS: LazyLock<Mutex<HashMap<u64, Duration>>> =
  LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn publish_frame_interval(id: u64, interval: Duration) {
  INTERVALS
    .lock()
    .expect("frame intervals")
    .insert(id, interval);
}

pub(crate) fn retract_frame_interval(id: u64) {
  INTERVALS.lock().expect("frame intervals").remove(&id);
}

pub(crate) fn published_frame_interval(id: u64) -> Option<Duration> {
  INTERVALS.lock().expect("frame intervals").get(&id).copied()
}

pub fn prepare(id: u64, size: Size) {
  PENDING.with(|pending| {
    pending.borrow_mut().insert(id, Pending { size });
  });
}

pub fn bind(scope: &mut v8::PinScope, id: u64, object: v8::Local<v8::Object>) {
  let pending = PENDING.with(|pending| pending.borrow_mut().remove(&id));
  let Some(pending) = pending else {
    return;
  };
  let object = v8::Global::new(scope, object);
  let generation = yuzuko_core::module_generation();
  let owner = yuzuko_core::caller_module_url(scope);
  SLOTS.with(|slots| {
    slots.borrow_mut().insert(
      id,
      Slot {
        object,
        size: pending.size,
        queue: VecDeque::new(),
        frame_at: None,
        frame_origin: None,
        awaiting_since: None,
        refresh_during_cycle: false,
        frame_interval: FRAME,
        ime: false,
        generation,
        owner,
      },
    );
  });
  publish_frame_interval(id, FRAME);
}

pub fn forget(id: u64) -> Option<Size> {
  retract_frame_interval(id);
  PENDING.with(|pending| pending.borrow_mut().remove(&id));
  SLOTS.with(|slots| slots.borrow_mut().remove(&id).map(|slot| slot.size))
}

pub fn clear() {
  INTERVALS.lock().expect("frame intervals").clear();
  PENDING.with(|pending| pending.borrow_mut().clear());
  SLOTS.with(|slots| slots.borrow_mut().clear());
}

pub fn contains(id: u64) -> bool {
  SLOTS.with(|slots| slots.borrow().contains_key(&id))
}

pub(crate) fn generation(id: u64) -> Option<u64> {
  SLOTS.with(|slots| slots.borrow().get(&id).map(|slot| slot.generation))
}

pub(crate) fn owner(id: u64) -> Option<String> {
  SLOTS
    .with(|slots| slots.borrow().get(&id).and_then(|slot| slot.owner.clone()))
}

pub(crate) fn clear_queue(id: u64) {
  SLOTS.with(|slots| {
    if let Some(slot) = slots.borrow_mut().get_mut(&id) {
      slot.queue.clear();
    }
  });
}

pub fn ids() -> Vec<u64> {
  SLOTS.with(|slots| slots.borrow().keys().copied().collect())
}

pub fn object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  let global = SLOTS
    .with(|slots| slots.borrow().get(&id).map(|slot| slot.object.clone()))?;
  Some(v8::Local::new(scope, global))
}

pub fn size(id: u64) -> Option<Size> {
  SLOTS.with(|slots| slots.borrow().get(&id).map(|slot| slot.size))
}

pub fn set_size(id: u64, size: Size) -> bool {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return false;
    };
    let changed = slot.size.css_width != size.css_width
      || slot.size.css_height != size.css_height
      || slot.size.scale != size.scale
      || slot.size.bitmap_width != size.bitmap_width
      || slot.size.bitmap_height != size.bitmap_height;
    slot.size = size;
    changed
  })
}

pub fn set_ime(id: u64, allowed: bool) {
  SLOTS.with(|slots| {
    if let Some(slot) = slots.borrow_mut().get_mut(&id) {
      slot.ime = allowed;
    }
  });
}

pub fn ime_allowed(id: u64) -> bool {
  SLOTS.with(|slots| slots.borrow().get(&id).is_some_and(|slot| slot.ime))
}

pub fn push(id: u64, event: Raw) {
  SLOTS.with(|slots| {
    if let Some(slot) = slots.borrow_mut().get_mut(&id) {
      slot.queue.push_back(event);
    }
  });
}

pub fn pop(id: u64) -> Option<Raw> {
  SLOTS.with(|slots| {
    slots
      .borrow_mut()
      .get_mut(&id)
      .and_then(|slot| slot.queue.pop_front())
  })
}

/// Removes queued moves for `pointer_id` that follow the event just popped.
pub fn pop_coalesced_moves(id: u64, pointer_id: i32) -> Vec<RawPointer> {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return Vec::new();
    };
    let mut moves = Vec::new();
    while matches!(
      slot.queue.front(),
      Some(Raw::Pointer(pointer))
        if pointer.kind == PointerKind::Move
          && pointer.pointer_id == pointer_id
    ) {
      if let Some(Raw::Pointer(pointer)) = slot.queue.pop_front() {
        moves.push(pointer);
      }
    }
    moves
  })
}

/// Removes queued file paths of `phase` that follow the event just popped.
pub fn pop_coalesced_files(id: u64, phase: FilePhase) -> Vec<String> {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return Vec::new();
    };
    let mut paths = Vec::new();
    while matches!(
      slot.queue.front(),
      Some(Raw::File {
        phase: queued, ..
      }) if *queued == phase
    ) {
      if let Some(Raw::File { path, .. }) = slot.queue.pop_front() {
        paths.push(path);
      }
    }
    paths
  })
}

pub fn has_input(id: u64) -> bool {
  SLOTS.with(|slots| {
    slots
      .borrow()
      .get(&id)
      .is_some_and(|slot| !slot.queue.is_empty())
  })
}

pub fn arm_frame(id: u64) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    if slot.frame_at.is_some() || slot.awaiting_since.is_some() {
      return;
    }
    if refresh_paced() {
      // The next refresh starts this cycle. A timestamp here would run the
      // callback in the middle of the interval that refresh opened.
      slot.awaiting_since = Some(Instant::now());
      return;
    }
    let interval = slot.frame_interval;
    // During a frame, the successor is one period after that frame's
    // deadline. `now + interval` would add the callback that already ran
    // and the picture would update slower than the monitor.
    slot.frame_at = Some(successor_deadline(
      slot.frame_origin,
      Instant::now(),
      interval,
    ));
  });
}

/// A visible window waits for its display refresh: the macOS display link,
/// the Windows vertical blank, or a Wayland frame callback. A window without
/// that signal falls back to the timer above when the frame is synced.
/// Headless mode has no display and always uses the timer.
fn refresh_paced() -> bool {
  !crate::session::headless()
}

/// `true` when a waiting cycle should start because the refresh fired.
///
/// A refresh from before the callback was queued does not start it. The
/// Windows vertical-blank thread can report a refresh that the event loop
/// reads after a later `requestAnimationFrame`.
fn refresh_starts_cycle(
  cycle_running: bool,
  waiting_since: Option<Instant>,
  refreshed_at: Instant,
) -> bool {
  !cycle_running && waiting_since.is_some_and(|since| refreshed_at >= since)
}

/// The display refreshed for `id` at `at`. `true` when that refresh starts a
/// cycle. `at` is the frame's start time and its callbacks' timestamp.
pub fn note_display_refresh(id: u64, at: Instant) -> bool {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return false;
    };
    if !refresh_starts_cycle(
      slot.frame_origin.is_some(),
      slot.awaiting_since,
      at,
    ) {
      if slot.frame_origin.is_some() {
        slot.refresh_during_cycle = true;
      }
      return false;
    }
    slot.awaiting_since = None;
    slot.refresh_during_cycle = false;
    slot.frame_at = Some(at);
    true
  })
}

/// No refresh signal is available. Arm the timer deadline instead.
pub fn fall_back_to_timer(id: u64) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    if slot.awaiting_since.is_none() || slot.frame_at.is_some() {
      return;
    }
    slot.awaiting_since = None;
    let interval = slot.frame_interval;
    slot.frame_at = Some(successor_deadline(
      slot.frame_origin,
      Instant::now(),
      interval,
    ));
  });
}

pub fn awaiting_display_refresh() -> bool {
  SLOTS.with(|slots| {
    slots
      .borrow()
      .values()
      .any(|slot| slot.awaiting_since.is_some())
  })
}

fn fallback_deadline(since: Instant, interval: Duration) -> Instant {
  since + interval + FALLBACK_SLACK
}

fn fallback_ready(slot: &Slot, now: Instant) -> bool {
  slot.frame_origin.is_none()
    && slot
      .awaiting_since
      .is_some_and(|since| now >= fallback_deadline(since, slot.frame_interval))
}

/// The link did not fire before [`fallback_deadline`].
pub fn fallback_due(id: u64, now: Instant) -> bool {
  SLOTS.with(|slots| {
    slots
      .borrow()
      .get(&id)
      .is_some_and(|slot| fallback_ready(slot, now))
  })
}

/// The next frame after `origin`, or one period from `now` outside a frame.
fn successor_deadline(
  origin: Option<Instant>,
  now: Instant,
  interval: Duration,
) -> Instant {
  match origin {
    Some(origin) => origin + interval,
    None => now + interval,
  }
}

fn frame_after_overrun(
  armed: Option<Instant>,
  now: Instant,
  interval: Duration,
) -> Option<Instant> {
  match armed {
    Some(at) if at <= now => Some(now + interval),
    other => other,
  }
}

/// If this surface's next frame is already due, schedule it one period from now.
///
/// The callback arms that frame from the deadline of the frame that is
/// running. A present that runs longer than the period would leave the
/// deadline in the past, and the event loop would run another frame without
/// pumping the operating system.
pub(crate) fn defer_elapsed_frame(id: u64) {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return;
    };
    let now = Instant::now();
    slot.frame_at =
      frame_after_overrun(slot.frame_at, now, slot.frame_interval);
    slot.frame_origin = None;
    // The refresh that arrived during this cycle was missed. Wait for the
    // next one instead of starting another cycle immediately.
    if slot.refresh_during_cycle {
      slot.refresh_during_cycle = false;
      if slot.awaiting_since.is_some() {
        slot.awaiting_since = Some(now);
      }
    }
  });
}

/// Stores the monitor period used the next time a frame is armed.
///
/// An already armed deadline is left in place.
pub fn set_frame_interval(id: u64, interval: Duration) -> bool {
  let changed = SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(slot) = slots.get_mut(&id) else {
      return false;
    };
    if slot.frame_interval == interval {
      return false;
    }
    slot.frame_interval = interval;
    true
  });
  if changed {
    publish_frame_interval(id, interval);
  }
  changed
}

pub fn clear_frame(id: u64) {
  SLOTS.with(|slots| {
    if let Some(slot) = slots.borrow_mut().get_mut(&id) {
      slot.frame_at = None;
      slot.awaiting_since = None;
      slot.refresh_during_cycle = false;
    }
  });
}

/// Whether a refresh signal should run for `id`.
pub fn frame_armed(id: u64) -> bool {
  SLOTS.with(|slots| {
    slots.borrow().get(&id).is_some_and(|slot| {
      slot.frame_at.is_some() || slot.awaiting_since.is_some()
    })
  })
}

pub fn frame_due(id: u64, now: Instant) -> bool {
  SLOTS.with(|slots| {
    slots
      .borrow()
      .get(&id)
      .is_some_and(|slot| slot.frame_at.is_some_and(|at| at <= now))
  })
}

/// Starts the due cycle and returns its start time.
///
/// That is the refresh that started it, the timer deadline, or `now` when
/// the fallback started it. A deadline that `now` reached early is clamped
/// to the present, so a timestamp is never ahead of `performance.now()`.
pub fn take_due_frame(
  id: u64,
  now: Instant,
  allow_fallback: bool,
) -> Option<Instant> {
  SLOTS.with(|slots| {
    let mut slots = slots.borrow_mut();
    let slot = slots.get_mut(&id)?;
    let signaled = slot.frame_at.is_some_and(|at| at <= now);
    let fallback = allow_fallback && fallback_ready(slot, now);
    if !signaled && !fallback {
      return None;
    }
    slot.frame_origin = slot.frame_at.or(Some(now));
    slot.frame_at = None;
    slot.awaiting_since = None;
    slot.refresh_during_cycle = false;
    slot
      .frame_origin
      .map(|origin| frame_time(origin, Instant::now()))
  })
}

/// The timestamp of a cycle that started at `origin`.
fn frame_time(origin: Instant, now: Instant) -> Instant {
  origin.min(now)
}

pub fn next_frame_wait() -> Option<Duration> {
  SLOTS.with(|slots| {
    let slots = slots.borrow();
    let mut wait: Option<Duration> = None;
    let now = Instant::now();
    for slot in slots.values() {
      if !slot.queue.is_empty() {
        return Some(Duration::ZERO);
      }
      if let Some(at) = slot.frame_at {
        let remaining = at.saturating_duration_since(now);
        wait = Some(match wait {
          Some(current) => current.min(remaining),
          None => remaining,
        });
      }
      if let Some(since) = slot.awaiting_since {
        let remaining = fallback_deadline(since, slot.frame_interval)
          .saturating_duration_since(now);
        wait = Some(match wait {
          Some(current) => current.min(remaining),
          None => remaining,
        });
      }
    }
    wait
  })
}

pub fn any_open() -> bool {
  SLOTS.with(|slots| !slots.borrow().is_empty())
}

#[cfg(test)]
mod tests {
  use super::{
    FRAME, fallback_deadline, frame_after_overrun, frame_time,
    interval_from_millihertz, refresh_starts_cycle, successor_deadline,
  };
  use std::time::{Duration, Instant};

  #[test]
  fn an_overrun_frame_waits_one_period() {
    let start = Instant::now();
    let interval = Duration::from_millis(16);
    let armed = Some(start + interval);
    assert_eq!(
      frame_after_overrun(armed, start + Duration::from_millis(10), interval),
      armed
    );
    let finished = start + Duration::from_millis(30);
    assert_eq!(
      frame_after_overrun(armed, finished, interval),
      Some(finished + interval)
    );
    assert_eq!(
      frame_after_overrun(Some(finished), finished, interval),
      Some(finished + interval)
    );
    assert_eq!(frame_after_overrun(None, finished, interval), None);
  }

  #[test]
  fn a_running_frame_keeps_the_monitor_period() {
    let origin = Instant::now();
    let interval = Duration::from_millis(16);
    let during = origin + Duration::from_millis(4);
    assert_eq!(
      successor_deadline(Some(origin), during, interval),
      origin + interval
    );
    assert_eq!(
      successor_deadline(None, during, interval),
      during + interval
    );
    let finished = origin + Duration::from_millis(40);
    let armed = successor_deadline(
      Some(origin),
      origin + Duration::from_millis(1),
      interval,
    );
    assert_eq!(
      frame_after_overrun(Some(armed), finished, interval),
      Some(finished + interval)
    );
  }

  #[test]
  fn a_refresh_starts_only_a_waiting_cycle() {
    let since = Instant::now();
    let later = since + Duration::from_millis(5);
    assert!(refresh_starts_cycle(false, Some(since), later));
    assert!(refresh_starts_cycle(false, Some(since), since));
    assert!(!refresh_starts_cycle(true, Some(since), later));
    assert!(!refresh_starts_cycle(false, None, later));
  }

  #[test]
  fn a_refresh_before_the_request_does_not_start_it() {
    let refreshed = Instant::now();
    let since = refreshed + Duration::from_millis(3);
    assert!(!refresh_starts_cycle(false, Some(since), refreshed));
  }

  #[test]
  fn a_frame_time_is_never_ahead_of_now() {
    let now = Instant::now();
    let early = now + Duration::from_millis(2);
    assert_eq!(frame_time(early, now), now);
    let refresh = now - Duration::from_millis(1);
    assert_eq!(frame_time(refresh, now), refresh);
  }

  #[test]
  fn a_missed_link_waits_past_one_period() {
    let since = Instant::now();
    let interval = Duration::from_millis(16);
    let due = fallback_deadline(since, interval);
    assert!(due > since + interval);
    assert_eq!(due, since + interval + Duration::from_millis(2));
  }

  #[test]
  fn unknown_refresh_is_60_hz() {
    assert_eq!(interval_from_millihertz(None), FRAME);
    assert_eq!(interval_from_millihertz(Some(0)), FRAME);
    assert_eq!(interval_from_millihertz(Some(9_999)), FRAME);
    assert_eq!(interval_from_millihertz(Some(1_000_001)), FRAME);
  }

  #[test]
  fn refresh_period_matches_millihertz() {
    assert_eq!(interval_from_millihertz(Some(60_000)), FRAME);
    assert_eq!(
      interval_from_millihertz(Some(120_000)),
      Duration::from_nanos(8_333_333)
    );
    assert_eq!(
      interval_from_millihertz(Some(144_000)),
      Duration::from_nanos(6_944_444)
    );
    assert_eq!(
      interval_from_millihertz(Some(165_000)),
      Duration::from_nanos(6_060_606)
    );
    assert_eq!(
      interval_from_millihertz(Some(240_000)),
      Duration::from_nanos(4_166_666)
    );
    assert_eq!(
      interval_from_millihertz(Some(10_000)),
      Duration::from_millis(100)
    );
    assert_eq!(
      interval_from_millihertz(Some(1_000_000)),
      Duration::from_millis(1)
    );
  }
}

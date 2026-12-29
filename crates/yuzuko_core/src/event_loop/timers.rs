//! `setTimeout` and `setInterval` on the host task queue.

use std::time::{Duration, Instant};

use crate::host::{self, Timer, TimerCallback};
use crate::js;
use crate::loader::modules;

const MAX_DELAY_MS: f64 = 2_147_483_647.0;
const NESTED_CLAMP_MS: f64 = 4.0;
const NESTED_CLAMP_AFTER: u32 = 5;

pub fn install(scope: &mut v8::PinScope) {
  let global = js::global(scope);
  js::set_function(scope, global, "setTimeout", set_timeout);
  js::set_function(scope, global, "clearTimeout", clear_timer);
  js::set_function(scope, global, "setInterval", set_interval);
  js::set_function(scope, global, "clearInterval", clear_timer);
  js::set_function(scope, global, "setImmediate", set_immediate);
  js::set_function(scope, global, "clearImmediate", clear_timer);
}

/// Referenced `setTimeout` and `setInterval` timers. Host timers use a
/// negative id and do not count, and neither does a timer passed to
/// `unrefTimer`.
pub fn referenced_timeouts() -> usize {
  host::with(|state| {
    state
      .timers
      .iter()
      .filter(|timer| timer.id > 0 && !state.timer_unref.contains(&timer.id))
      .count()
  })
}

/// The timers the running test started with `setTimeout` or `setInterval`
/// that have not ended. The runtime's own timers are not among them.
pub(crate) fn left_by_test() -> Vec<i32> {
  host::with_mut(|state| {
    let started = std::mem::take(&mut state.test_timers);
    state
      .timers
      .iter()
      .map(|timer| timer.id)
      .filter(|id| started.contains(id))
      .collect()
  })
}

/// Clears these timers, as `clearTimeout` does.
pub(crate) fn clear_ids(ids: &[i32]) {
  host::with_mut(|state| {
    state.timers.retain(|timer| !ids.contains(&timer.id));
    for id in ids {
      state.timer_unref.remove(id);
      if state.firing_timers.contains(id) {
        state.cleared_timers.insert(*id);
      }
    }
  });
}

pub fn has_pending() -> bool {
  host::with(|state| {
    state
      .timers
      .iter()
      .any(|timer| !state.timer_unref.contains(&timer.id))
  })
}

/// Marks a user timer referenced or unreferenced.
///
/// A non-positive id, a missing id, and a value that does not convert with
/// ToInt32 do nothing. Host timers use negative ids and stay referenced
/// unless [`unref_host_timer`] marks one.
pub fn set_referenced(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  referenced: bool,
) {
  // ToInt32 runs user hooks. A throw, including from a symbol, is discarded:
  // the call does nothing.
  let id = {
    v8::tc_scope!(let tc, scope);
    let Some(id) = value.int32_value(tc) else {
      return;
    };
    id
  };
  if id <= 0 {
    return;
  }
  host::with_mut(|state| {
    let live = state.timers.iter().any(|timer| timer.id == id)
      || state.firing_timers.contains(&id);
    if !live {
      return;
    }
    if referenced {
      state.timer_unref.remove(&id);
    } else {
      state.timer_unref.insert(id);
    }
  });
}

pub fn next_wait() -> Option<Duration> {
  host::with(|state| {
    state
      .timers
      .iter()
      .map(|timer| timer.when.saturating_duration_since(Instant::now()))
      .min()
  })
}

pub fn poll_due() -> Option<Timer> {
  // Timers do not starve completed jobs. A chain of zero-delay timers that
  // waits on a job's result would otherwise never let the job run.
  if host::with(|state| state.timer_ran_last) && host::queue().jobs_ready() {
    return None;
  }
  take_due(|_| true)
}

/// Ids of timers whose deadline has already passed.
pub fn due_ids() -> Vec<i32> {
  host::with(|state| {
    let now = Instant::now();
    state
      .timers
      .iter()
      .filter(|timer| timer.when <= now)
      .map(|timer| timer.id)
      .collect()
  })
}

/// When the longest-waiting due timer became due.
pub(crate) fn oldest_due() -> Option<Instant> {
  let now = Instant::now();
  host::with(|state| {
    state
      .timers
      .iter()
      .map(|timer| timer.when)
      .filter(|when| *when <= now)
      .min()
  })
}

/// Removes one due timer whose id is in `allow`.
pub fn poll_due_in(allow: &[i32]) -> Option<Timer> {
  take_due(|id| allow.contains(&id))
}

fn take_due(allow: impl Fn(i32) -> bool) -> Option<Timer> {
  host::with_mut(|state| {
    let now = Instant::now();
    let index = state
      .timers
      .iter()
      .enumerate()
      .filter(|(_, timer)| timer.when <= now && allow(timer.id))
      .min_by_key(|(_, timer)| timer.when)
      .map(|(index, _)| index)?;
    Some(state.timers.remove(index))
  })
}

pub fn fire(scope: &mut v8::PinScope, mut timer: Timer) {
  let restore = timer.continuation.as_ref().map(|captured| {
    let previous =
      v8::Global::new(scope, scope.get_continuation_preserved_embedder_data());
    let value = v8::Local::new(scope, captured);
    scope.set_continuation_preserved_embedder_data(value);
    previous
  });
  // HTML §8.6: the callback runs at the timer's nesting level. A timer
  // scheduled from the microtask checkpoint after it does not inherit it.
  let outer = host::with_mut(|state| {
    state.firing_timers.insert(timer.id);
    state.timer_ran_last = true;
    std::mem::replace(&mut state.timer_nesting, timer.nesting)
  });
  {
    v8::tc_scope!(let tc, scope);
    let host = match &timer.callback {
      TimerCallback::Host(_) => {
        let TimerCallback::Host(finish) = std::mem::replace(
          &mut timer.callback,
          TimerCallback::FlushRejections,
        ) else {
          unreachable!("host timer");
        };
        Some(finish)
      }
      _ => None,
    };
    let failed = if let Some(finish) = host {
      finish(tc);
      false
    } else {
      match &timer.callback {
        TimerCallback::FlushRejections => {
          crate::runtime::flush_rejection_notifications(tc);
          false
        }
        TimerCallback::Function(function) => {
          let function = v8::Local::new(tc, function);
          let receiver = js::global(tc);
          let args: Vec<v8::Local<v8::Value>> = timer
            .args
            .iter()
            .map(|arg| v8::Local::new(tc, arg))
            .collect();
          function.call(tc, receiver.into(), &args).is_none()
        }
        TimerCallback::Code(code) => match v8::String::new(tc, code) {
          Some(source) => v8::Script::compile(tc, source, None)
            .and_then(|script| script.run(tc))
            .is_none(),
          None => true,
        },
        TimerCallback::Host(_) => false,
      }
    };
    if failed {
      let thrown = tc.exception().map(|value| v8::Global::new(tc, value));
      tc.reset();
      if host::with(|state| state.in_test) {
        let text = thrown.as_ref().map(|value| {
          let value = v8::Local::new(tc, value);
          modules::exception_stack(tc, value)
            .unwrap_or_else(|| "timer callback threw".to_string())
        });
        host::with_mut(|state| {
          state.test_error =
            Some(text.unwrap_or_else(|| "timer callback threw".to_string()));
        });
      } else if let Some(thrown) = thrown {
        let thrown = v8::Local::new(tc, thrown);
        crate::globals::report_uncaught(tc, thrown);
      }
    }
  }
  if let Some(previous) = restore {
    let value = v8::Local::new(scope, previous);
    scope.set_continuation_preserved_embedder_data(value);
  }
  host::with_mut(|state| {
    state.firing_timers.remove(&timer.id);
    state.timer_nesting = outer;
    let cleared = state.cleared_timers.remove(&timer.id);
    if let Some(repeat_ms) = timer.repeat_ms
      && !cleared
    {
      // Each repeat is scheduled from the previous one's task.
      let delay = clamp_delay(repeat_ms, timer.nesting);
      timer.nesting = timer.nesting.saturating_add(1);
      timer.when = Instant::now() + duration_from_ms(delay);
      state.timers.push(timer);
    } else {
      state.timer_unref.remove(&timer.id);
    }
  });
}

fn set_timeout(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  schedule(scope, &args, false, &mut ret);
}

fn set_interval(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  schedule(scope, &args, true, &mut ret);
}

/// Node's `setImmediate`: a timer without a delay or the nested-timer clamp.
fn set_immediate(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Ok(function) = v8::Local::<v8::Function>::try_from(args.get(0)) else {
    js::throw_type(scope, "setImmediate requires a function");
    return;
  };
  let extra: Vec<_> = (1..args.length()).map(|index| args.get(index)).collect();
  let id = enqueue_function(scope, function, 0.0, &extra, 0);
  host::with_mut(|state| {
    if state.in_test {
      state.test_timers.insert(id);
    }
  });
  ret.set(v8::Integer::new(scope, id).into());
}

fn clear_timer(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(id) = args.get(0).int32_value(scope) else {
    return;
  };
  // Host playback timers use negative ids.
  if id <= 0 {
    return;
  }
  host::with_mut(|state| {
    state.timers.retain(|timer| timer.id != id);
    state.timer_unref.remove(&id);
    if state.firing_timers.contains(&id) {
      state.cleared_timers.insert(id);
    }
  });
}

/// Takes the next timer number. `sign` is 1 for an id that script sees and
/// -1 for a host id. After the counter passes `i32::MAX` it starts again at 1
/// and skips a number whose timer is still live, so an id stays positive and
/// unique among live timers as HTML requires.
fn allocate_id(state: &mut host::HostState, sign: i32) -> i32 {
  let timers = &state.timers;
  let firing = &state.firing_timers;
  let (next, number) = next_number(state.next_timer_id, |number| {
    let id = sign * number;
    timers.iter().any(|timer| timer.id == id) || firing.contains(&id)
  });
  state.next_timer_id = next;
  number
}

/// Returns the new counter and the number to use. `live` reports whether a
/// number is taken. It is only asked after the counter has wrapped, because
/// numbers below the counter were all handed out in order before that.
fn next_number(current: i32, live: impl Fn(i32) -> bool) -> (i32, i32) {
  // A negative counter records that the numbers have wrapped once.
  let mut wrapped = current < 0;
  let mut counter = current.abs();
  // At most i32::MAX numbers exist, and fewer timers than that can be live.
  loop {
    if counter == i32::MAX {
      counter = 1;
      wrapped = true;
    } else {
      counter += 1;
    }
    if !wrapped || !live(counter) {
      let stored = if wrapped { -counter } else { counter };
      return (stored, counter);
    }
  }
}

/// Runs `finish` on the isolate thread after `delay`.
///
/// The returned id is negative. `clearTimeout` only cancels ids JavaScript
/// received, which are positive. [`cancel_host`] drops this callback.
/// [`unref_host_timer`] lets the timer leave [`has_pending`].
pub fn schedule_host(
  delay: Duration,
  finish: impl FnOnce(&mut v8::PinScope) + 'static,
) -> i32 {
  host::with_mut(|state| {
    let id = -allocate_id(state, -1);
    state.timers.push(Timer {
      id,
      when: Instant::now() + delay,
      repeat_ms: None,
      callback: TimerCallback::Host(Box::new(finish)),
      args: Vec::new(),
      owner: None,
      continuation: None,
      nesting: state.timer_nesting.saturating_add(1),
    });
    id
  })
}

/// Lets a host timer drop out of [`has_pending`].
///
/// The timer still runs while another timer, a worker, or a window keeps the
/// process alive. [`set_referenced`] ignores a negative id.
pub fn unref_host_timer(id: i32) {
  host::with_mut(|state| {
    state.timer_unref.insert(id);
  });
}

/// Undoes [`unref_host_timer`].
pub fn ref_host_timer(id: i32) {
  host::with_mut(|state| {
    state.timer_unref.remove(&id);
  });
}

/// Drops a callback scheduled with [`schedule_host`].
pub fn cancel_host(id: i32) {
  host::with_mut(|state| {
    state.timers.retain(|timer| timer.id != id);
    state.timer_unref.remove(&id);
  });
}

/// Drops every timer, including host playback timers.
///
/// `clearTimeout` ignores a negative id. The first evaluation's failure still
/// drops those callbacks. A module reload uses [`clear_reloaded`] so a
/// surviving audio context keeps its pump.
pub(crate) fn clear_all() {
  host::with_mut(|state| {
    state.timers.clear();
    state.timer_unref.clear();
    state.firing_timers.clear();
    state.timer_nesting = 0;
    state.rejection_notify_queued = false;
  });
}

/// Drops timers scheduled by a module this reload evaluates again.
///
/// Host timers stay.
pub(crate) fn clear_reloaded() {
  host::with_mut(|state| {
    let urls = state
      .reload_fresh
      .as_ref()
      .map(|fresh| {
        fresh
          .iter()
          .map(|(url, _kind)| url.clone())
          .collect::<std::collections::HashSet<_>>()
      })
      .unwrap_or_default();
    let unref = &mut state.timer_unref;
    state.timers.retain(|timer| {
      let drop_timer = timer
        .owner
        .as_ref()
        .is_some_and(|owner| urls.contains(owner));
      if drop_timer {
        unref.remove(&timer.id);
      }
      !drop_timer
    });
  });
}

/// Queue the HTML unhandled-rejection notification ahead of user timers.
pub fn schedule_rejection_flush() {
  host::with_mut(|state| {
    if state.rejection_notify_queued {
      return;
    }
    state.rejection_notify_queued = true;
    let id = allocate_id(state, 1);
    state.timers.push(Timer {
      id,
      when: Instant::now(),
      repeat_ms: None,
      callback: TimerCallback::FlushRejections,
      args: Vec::new(),
      owner: None,
      continuation: None,
      nesting: state.timer_nesting.saturating_add(1),
    });
  });
}

pub fn schedule_callback(
  scope: &mut v8::PinScope,
  function: v8::Local<v8::Function>,
  delay_ms: f64,
  extra: &[v8::Local<v8::Value>],
) {
  let requested = if !delay_ms.is_finite() || delay_ms < 0.0 {
    0.0
  } else {
    delay_ms.min(MAX_DELAY_MS)
  };
  let nesting = host::with(|state| state.timer_nesting);
  let delay = clamp_delay(requested, nesting);
  let nesting = nesting.saturating_add(1);
  enqueue_function(scope, function, delay, extra, nesting);
}

/// Schedules `function` without the nested-timer clamp.
///
/// A worker animation frame is not a timer. The 4 ms clamp would hold a
/// display faster than 250 Hz at that floor.
pub fn schedule_animation_callback(
  scope: &mut v8::PinScope,
  function: v8::Local<v8::Function>,
  delay: Duration,
) {
  let delay_ms = delay.as_secs_f64() * 1000.0;
  let delay_ms = if delay_ms.is_finite() {
    delay_ms.clamp(0.0, MAX_DELAY_MS)
  } else {
    0.0
  };
  let nesting = host::with(|state| state.timer_nesting).saturating_add(1);
  enqueue_function(scope, function, delay_ms, &[], nesting);
}

fn capture_continuation(
  scope: &mut v8::PinScope,
) -> Option<v8::Global<v8::Value>> {
  let value = crate::continuation::without_scheduling(scope);
  Some(v8::Global::new(scope, value))
}

fn enqueue_function(
  scope: &mut v8::PinScope,
  function: v8::Local<v8::Function>,
  delay_ms: f64,
  extra: &[v8::Local<v8::Value>],
  nesting: u32,
) -> i32 {
  let args = extra
    .iter()
    .copied()
    .map(|value| v8::Global::new(scope, value))
    .collect();
  let owner = crate::js::caller_module_url(scope);
  let continuation = capture_continuation(scope);
  host::with_mut(|state| {
    let id = allocate_id(state, 1);
    state.timers.push(Timer {
      id,
      when: Instant::now() + duration_from_ms(delay_ms),
      repeat_ms: None,
      callback: TimerCallback::Function(v8::Global::new(scope, function)),
      args,
      owner,
      continuation,
      nesting,
    });
    id
  })
}

fn schedule(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  repeat: bool,
  ret: &mut v8::ReturnValue,
) {
  if args.length() < 1 {
    js::throw_type(scope, "setTimeout requires a callback");
    return;
  }
  let callback = match timer_callback(scope, args.get(0)) {
    Some(callback) => callback,
    None => return,
  };
  let requested = delay_ms(scope, args.get(1));
  let nesting = host::with(|state| state.timer_nesting);
  let delay = clamp_delay(requested, nesting);
  let extra = (2..args.length())
    .map(|index| v8::Global::new(scope, args.get(index)))
    .collect();
  let owner = crate::js::caller_module_url(scope);
  let continuation = capture_continuation(scope);
  let id = host::with_mut(|state| {
    let id = allocate_id(state, 1);
    state.timers.push(Timer {
      id,
      when: Instant::now() + duration_from_ms(delay),
      repeat_ms: repeat.then_some(requested),
      callback,
      args: extra,
      owner,
      continuation,
      nesting: state.timer_nesting.saturating_add(1),
    });
    if state.in_test {
      state.test_timers.insert(id);
    }
    id
  });
  ret.set(v8::Integer::new(scope, id).into());
}

fn timer_callback(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<TimerCallback> {
  if let Ok(function) = v8::Local::<v8::Function>::try_from(value) {
    return Some(TimerCallback::Function(v8::Global::new(scope, function)));
  }
  // The string overload runs ToString, including a handler object's toString.
  let text = value.to_string(scope)?;
  Some(TimerCallback::Code(text.to_rust_string_lossy(scope)))
}

fn delay_ms(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> f64 {
  if value.is_undefined() {
    return 0.0;
  }
  let Some(number) = value.number_value(scope) else {
    return 0.0;
  };
  // Web IDL `long`, then HTML clamps a negative timeout to 0.
  let timeout = to_int32(number);
  if timeout < 0 { 0.0 } else { f64::from(timeout) }
}

fn to_int32(number: f64) -> i32 {
  if !number.is_finite() || number == 0.0 {
    return 0;
  }
  let int = number.trunc();
  let mut bits = int % 4_294_967_296.0;
  if bits < 0.0 {
    bits += 4_294_967_296.0;
  }
  if bits >= 2_147_483_648.0 {
    (bits - 4_294_967_296.0) as i32
  } else {
    bits as i32
  }
}

fn clamp_delay(delay: f64, nesting: u32) -> f64 {
  if nesting >= NESTED_CLAMP_AFTER && delay < NESTED_CLAMP_MS {
    NESTED_CLAMP_MS
  } else {
    delay
  }
}

fn duration_from_ms(delay: f64) -> Duration {
  Duration::from_secs_f64((delay / 1000.0).max(0.0))
}

#[cfg(test)]
mod tests {
  use super::next_number;

  #[test]
  fn timer_numbers_wrap_and_skip_live_ones() {
    assert_eq!(next_number(0, |_| unreachable!()), (1, 1));
    assert_eq!(next_number(41, |_| unreachable!()), (42, 42));
    let (stored, number) = next_number(i32::MAX - 1, |_| unreachable!());
    assert_eq!((stored, number), (i32::MAX, i32::MAX));
    let (stored, number) = next_number(i32::MAX, |n| n == 1 || n == 2);
    assert_eq!((stored, number), (-3, 3));
    let (stored, number) = next_number(stored, |n| n == 4);
    assert_eq!((stored, number), (-5, 5));
  }
}

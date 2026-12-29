//! The queue behind `scheduler.postTask` and `scheduler.yield`.
//!
//! The classes live in `yuzuko_dom`. The queue is here so that the event loop
//! can order it against timers, jobs, and idle periods.
//!
//! - A `user-blocking` task and a `user-visible` continuation run ahead of
//!   timers and other tasks.
//! - A `user-visible` task runs in the order it and the due timers became
//!   ready, and takes turns with completed jobs.
//! - A `background` task runs when nothing else is ready.
//!
//! After [`MAX_URGENT`] urgent tasks in a row, one turn goes to everything
//! else, so that a task that keeps yielding does not stop timers.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use crate::host;

const MAX_URGENT: u32 = 32;

/// `user-visible` as a continuation, and everything above it.
const URGENT: u8 = 3;
const USER_VISIBLE: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskPriority {
  Background,
  UserVisible,
  UserBlocking,
}

impl TaskPriority {
  pub fn name(self) -> &'static str {
    match self {
      Self::Background => "background",
      Self::UserVisible => "user-visible",
      Self::UserBlocking => "user-blocking",
    }
  }

  pub fn from_name(name: &str) -> Option<Self> {
    match name {
      "background" => Some(Self::Background),
      "user-visible" => Some(Self::UserVisible),
      "user-blocking" => Some(Self::UserBlocking),
      _ => None,
    }
  }

  /// A continuation is ahead of a task of the same priority.
  fn rank(self, continuation: bool) -> u8 {
    self as u8 * 2 + u8::from(continuation)
  }
}

/// Higher ranks first, then the order in which tasks were queued.
type Key = (Reverse<u8>, u64);

type Run = Box<dyn FnOnce(&mut v8::PinScope)>;

struct Task {
  /// The signal whose priority this task follows.
  source: Option<u64>,
  continuation: bool,
  ready: Instant,
  run: Run,
}

#[derive(Default)]
struct Queue {
  tasks: BTreeMap<Key, Task>,
  keys: HashMap<u64, Key>,
  next: u64,
}

thread_local! {
  static QUEUE: RefCell<Queue> = RefCell::new(Queue::default());
  static URGENT_RUN: Cell<u32> = const { Cell::new(0) };
  static VISIBLE_RAN_LAST: Cell<bool> = const { Cell::new(false) };
}

/// Queues `run` and returns the number [`cancel`] takes.
pub fn push(
  priority: TaskPriority,
  continuation: bool,
  source: Option<u64>,
  run: impl FnOnce(&mut v8::PinScope) + 'static,
) -> u64 {
  QUEUE.with_borrow_mut(|queue| {
    queue.next += 1;
    let id = queue.next;
    let key = (Reverse(priority.rank(continuation)), id);
    queue.keys.insert(id, key);
    queue.tasks.insert(
      key,
      Task {
        source,
        continuation,
        ready: Instant::now(),
        run: Box::new(run),
      },
    );
    id
  })
}

pub fn cancel(id: u64) {
  // The task is dropped after the queue is released.
  let _task = QUEUE.with_borrow_mut(|queue| {
    let key = queue.keys.remove(&id)?;
    queue.tasks.remove(&key)
  });
}

/// Moves the queued tasks of `source` to `priority`, keeping their order.
pub fn reprioritize(source: u64, priority: TaskPriority) {
  QUEUE.with_borrow_mut(|queue| {
    let moved = queue
      .tasks
      .iter()
      .filter(|(_, task)| task.source == Some(source))
      .map(|(key, _)| *key)
      .collect::<Vec<_>>();
    for old in moved {
      let Some(task) = queue.tasks.remove(&old) else {
        continue;
      };
      let key = (Reverse(priority.rank(task.continuation)), old.1);
      queue.keys.insert(old.1, key);
      queue.tasks.insert(key, task);
    }
  });
}

pub fn clear() {
  let _tasks = QUEUE.with_borrow_mut(|queue| {
    queue.keys.clear();
    std::mem::take(&mut queue.tasks)
  });
  URGENT_RUN.set(0);
  VISIBLE_RAN_LAST.set(false);
}

pub fn has_pending() -> bool {
  QUEUE.with_borrow(|queue| !queue.tasks.is_empty())
}

/// The rank and the ready time of the next task.
fn peek() -> Option<(u8, Instant)> {
  QUEUE.with_borrow(|queue| {
    let ((Reverse(rank), _), task) = queue.tasks.first_key_value()?;
    Some((*rank, task.ready))
  })
}

/// Runs the next task whatever its priority. Returns whether there was one.
pub(crate) fn run_next(scope: &mut v8::PinScope) -> bool {
  let task = QUEUE.with_borrow_mut(|queue| {
    let ((_, id), task) = queue.tasks.pop_first()?;
    queue.keys.remove(&id);
    Some(task)
  });
  let Some(task) = task else {
    return false;
  };
  (task.run)(scope);
  true
}

/// Runs the next task when it goes ahead of the timers.
pub(crate) fn run_before_timers(scope: &mut v8::PinScope) -> bool {
  let Some((rank, ready)) = peek() else {
    return false;
  };
  if rank >= URGENT {
    let run = URGENT_RUN.get();
    if run >= MAX_URGENT {
      URGENT_RUN.set(0);
      return false;
    }
    URGENT_RUN.set(run + 1);
    return run_next(scope);
  }
  URGENT_RUN.set(0);
  if rank != USER_VISIBLE {
    return false;
  }
  if VISIBLE_RAN_LAST.replace(false) && host::queue().jobs_ready() {
    return false;
  }
  if crate::event_loop::timers::oldest_due().is_some_and(|when| when <= ready) {
    return false;
  }
  VISIBLE_RAN_LAST.set(true);
  run_next(scope)
}

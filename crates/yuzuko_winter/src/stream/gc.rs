//! Frees stream state that nothing can reach.
//!
//! The state lives in id-keyed tables that refer to each other by id. Code
//! outside the tables, such as a JavaScript object or a host job, holds a
//! [`Pin`] instead. An entry is removed once no pinned or pending id leads to
//! it. Following the ids, rather than counting them, also frees a stream and
//! its reader, or both sides of a transform, which refer to each other.

use std::cell::Cell;
use std::ops::Deref;

use super::*;

/// Sweeps are not worth running for fewer released pins than this.
const MIN_RELEASED: usize = 64;

thread_local! {
  /// Pin counts. An id stays at zero until a sweep, which tells a released id
  /// apart from one that was never pinned.
  static PINS: RefCell<IdMap<u32>> = RefCell::new(IdMap::default());
  /// Pins released since the last sweep.
  static RELEASED: Cell<usize> = const { Cell::new(0) };
  /// Entries that survived the last sweep, so that sweeping stays amortized.
  static LIVE: Cell<usize> = const { Cell::new(0) };
  static SCHEDULED: Cell<bool> = const { Cell::new(false) };
}

/// Keeps the stream, reader, or writer `id` while it is held.
pub(crate) struct Pin(u64);

impl Pin {
  pub(crate) fn new(id: u64) -> Self {
    PINS.with(|slot| *slot.borrow_mut().entry(id).or_insert(0) += 1);
    Self(id)
  }
}

impl Clone for Pin {
  fn clone(&self) -> Self {
    Self::new(self.0)
  }
}

impl Deref for Pin {
  type Target = u64;

  fn deref(&self) -> &u64 {
    &self.0
  }
}

impl Drop for Pin {
  /// This runs while cppgc sweeps, so it only counts.
  fn drop(&mut self) {
    let released = PINS.try_with(|slot| {
      let mut pins = slot.borrow_mut();
      let Some(count) = pins.get_mut(&self.0) else {
        return false;
      };
      *count = count.saturating_sub(1);
      *count == 0
    });
    if released == Ok(true) {
      let _ = RELEASED.try_with(|count| count.set(count.get() + 1));
    }
  }
}

pub(super) fn clear() {
  PINS.with(|slot| slot.borrow_mut().clear());
  RELEASED.set(0);
  LIVE.set(0);
  SCHEDULED.set(false);
}

/// Queues a sweep when enough pins were released. A microtask runs it, so no
/// stream operation is on the stack and holding a bare id.
pub(super) fn schedule(scope: &mut v8::PinScope) {
  if SCHEDULED.get() || RELEASED.get() < LIVE.get().max(MIN_RELEASED) {
    return;
  }
  let Some(function) = v8::Function::new(scope, run) else {
    return;
  };
  SCHEDULED.set(true);
  scope.enqueue_microtask(function);
}

fn run(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  SCHEDULED.set(false);
  sweep();
}

#[derive(Default)]
pub(super) struct Graph {
  links: IdMap<Vec<u64>>,
  pub(super) roots: Vec<u64>,
}

impl Graph {
  pub(super) fn link(&mut self, a: u64, b: u64) {
    self.links.entry(a).or_default().push(b);
    self.links.entry(b).or_default().push(a);
  }

  fn reachable(mut self) -> IdSet {
    let mut seen = IdSet::default();
    while let Some(id) = self.roots.pop() {
      if seen.insert(id)
        && let Some(next) = self.links.remove(&id)
      {
        self.roots.extend(next);
      }
    }
    seen
  }
}

/// Removes and returns the entries of `map` that are not reachable. The caller
/// drops them after the borrow ends, because dropping one can release a pin or
/// stop a producer.
pub(super) fn take_unreached<V>(
  map: &'static std::thread::LocalKey<RefCell<IdMap<V>>>,
  reached: &IdSet,
) -> Vec<V> {
  map.with(|slot| {
    slot
      .borrow_mut()
      .extract_if(|id, _| !reached.contains(id))
      .map(|(_, value)| value)
      .collect()
  })
}

fn graph() -> Graph {
  let mut graph = Graph::default();
  PINS.with(|pins| {
    let pins = pins.borrow();
    graph
      .roots
      .extend(pins.iter().filter(|(_, n)| **n > 0).map(|(id, _)| *id));
    // A stream that was never pinned has no owner that could release it.
    READS.with(|slot| {
      for (id, state) in slot.borrow().iter() {
        if !pins.contains_key(id) {
          graph.roots.push(*id);
        }
        // Only the stream leads to its reader. A released reader does not
        // keep the stream it came from.
        for other in [state.reader, state.paired].into_iter().flatten() {
          graph.link(*id, other);
        }
      }
    });
    WRITES.with(|slot| {
      for (id, state) in slot.borrow().iter() {
        if !pins.contains_key(id) {
          graph.roots.push(*id);
        }
        if let Some(writer) = state.writer {
          graph.link(*id, writer);
        }
        match state.sink {
          Sink::Js { .. } => {}
          Sink::Transform { readable }
          | Sink::Utf8Encode { readable, .. }
          | Sink::Utf8Decode { readable, .. }
          | Sink::Codec { readable, .. } => graph.link(*id, readable),
        }
      }
    });
  });
  // A pending reaction or host job will come back to its id. A finished
  // stream ignores its `pull`, whose promise may never settle, as that of a
  // transform does not.
  REACTIONS.with(|slot| {
    READS.with(|reads| {
      let reads = reads.borrow();
      let finished = |id| {
        reads
          .get(id)
          .is_some_and(|state| state.phase != Phase::Readable)
      };
      graph.roots.extend(
        slot
          .borrow()
          .values()
          .filter(|token| !matches!(token, Token::Pull(id) if finished(id)))
          .map(Token::target),
      );
    });
  });
  BODY_WAITS.with(|slot| graph.roots.extend(slot.borrow().keys()));
  BODY_READS.with(|slot| {
    for (job, read) in slot.borrow().iter() {
      graph.roots.push(*job);
      graph.link(*job, read.reader);
    }
  });
  PIPES.with(|slot| {
    for (id, pipe) in slot.borrow().iter() {
      if pipe.settled {
        continue;
      }
      graph.roots.push(*id);
      for other in [pipe.readable, pipe.writable, pipe.reader, pipe.writer] {
        graph.link(*id, other);
      }
    }
  });
  INFLIGHT.with(|slot| {
    for (id, item) in slot.borrow().iter() {
      graph.link(*id, item.stream);
    }
  });
  ABORTS.with(|slot| {
    for (id, item) in slot.borrow().iter() {
      graph.link(*id, item.stream);
    }
  });
  TRANSFORMS.with(|slot| {
    for (writable, link) in slot.borrow().iter() {
      graph.link(*writable, link.readable);
    }
  });
  TRANSFORM_WAITS.with(|slot| {
    for (id, wait) in slot.borrow().iter() {
      graph.link(*id, wait.writable);
    }
  });
  TRANSFORM_FORWARDS.with(|slot| {
    for (id, forward) in slot.borrow().iter() {
      graph.link(*id, forward.writable);
    }
  });
  TEXT_GATES.with(|slot| {
    for (writable, gate) in slot.borrow().iter() {
      graph.link(*writable, gate.readable);
    }
  });
  TEES.with(|slot| {
    for (id, tee) in slot.borrow().iter() {
      for other in [tee.reader, tee.branches[0], tee.branches[1]] {
        graph.link(*id, other);
      }
    }
  });
  byte_stream::link_tees(&mut graph);
  graph
}

fn sweep() {
  RELEASED.set(0);
  let reached = graph().reachable();
  drop(take_unreached(&READS, &reached));
  drop(take_unreached(&READERS, &reached));
  drop(take_unreached(&WRITES, &reached));
  drop(take_unreached(&WRITERS, &reached));
  drop(take_unreached(&CONTROLLERS, &reached));
  drop(take_unreached(&TRANSFORMS, &reached));
  drop(take_unreached(&TEXT_GATES, &reached));
  drop(take_unreached(&TEXT_READABLE, &reached));
  drop(take_unreached(&TEES, &reached));
  drop(take_unreached(&ITERS, &reached));
  drop(take_unreached(&PIPES, &reached));
  drop(take_unreached(&TRANSFORM_STARTS, &reached));
  REACTIONS.with(|slot| {
    slot
      .borrow_mut()
      .retain(|_, token| reached.contains(&token.target()));
  });
  OWNING.with(|slot| slot.borrow_mut().retain(|id| reached.contains(id)));
  byte_stream::sweep(&reached);
  file::sweep(&reached);
  PINS.with(|slot| slot.borrow_mut().retain(|id, _| reached.contains(id)));
  LIVE.set(
    READS.with(|slot| slot.borrow().len())
      + WRITES.with(|slot| slot.borrow().len()),
  );
}

/// Drops what only a live stream needs. A finished stream never calls its
/// source again, and its controller and callbacks often refer back to it,
/// which would pin it.
pub(super) fn finished_readable(id: u64) {
  let taken = READS.with(|slot| {
    let mut states = slot.borrow_mut();
    let state = states.get_mut(&id)?;
    Some((
      state.pull_fn.take(),
      state.cancel_fn.take(),
      state.size_fn.take(),
    ))
  });
  drop(taken);
  forget_controller(id);
  byte_stream::finished(id);
}

/// A stream closed with chunks still queued pulls no more. A cancel can still
/// reach its source.
pub(super) fn closing_readable(id: u64) {
  let taken = READS.with(|slot| {
    let mut states = slot.borrow_mut();
    let state = states.get_mut(&id)?;
    Some((state.pull_fn.take(), state.size_fn.take()))
  });
  drop(taken);
  forget_controller(id);
}

/// The writable counterpart of [`finished_readable`]. `abort` stays when the
/// sink still has to run it.
pub(super) fn finished_writable(id: u64, keep_abort: bool) {
  let taken = WRITES.with(|slot| {
    let mut states = slot.borrow_mut();
    let state = states.get_mut(&id)?;
    let size = state.size_fn.take();
    let Sink::Js {
      write,
      close,
      abort,
    } = &mut state.sink
    else {
      return Some((size, None, None, None));
    };
    let abort = if keep_abort { None } else { abort.take() };
    Some((size, write.take(), close.take(), abort))
  });
  drop(taken);
  forget_controller(id);
}

fn forget_controller(id: u64) {
  let controller = CONTROLLERS.with(|slot| slot.borrow_mut().remove(&id));
  drop(controller);
}

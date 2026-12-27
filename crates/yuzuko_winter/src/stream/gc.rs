//! Frees stream state that nothing can reach.
//!
//! The state lives in id-keyed tables that refer to each other by id. Code
//! outside the tables, such as a JavaScript object or a host job, holds a
//! [`Pin`] instead. An entry is removed once no pinned or pending id leads to
//! it. Following the ids, rather than counting them, also frees a stream and
//! its reader, or both sides of a transform, which refer to each other.
//!
//! The source and sink callbacks often refer back to their stream. While only
//! JavaScript objects hold a group of linked ids, its callbacks move off the
//! `Global`s into an array that those objects hold, so that V8 can collect the
//! whole cycle. [`Pin::get`] moves them back before a method uses the stream,
//! and everything else that can keep a stream alive starts in such a method.

use std::cell::Cell;
use std::rc::Rc;

use super::*;

/// Sweeps are not worth running for fewer released pins than this.
const MIN_RELEASED: usize = 64;

thread_local! {
  /// Pin counts. An id stays at zero until a sweep, which tells a released id
  /// apart from one that was never pinned.
  static PINS: RefCell<IdMap<u32>> = RefCell::new(IdMap::default());
  /// Pins released since the last sweep.
  static RELEASED: Cell<usize> = const { Cell::new(0) };
  /// Pins of new ids since the last sweep. A stream whose callbacks refer to
  /// it releases no pin until a sweep has moved them.
  static CREATED: Cell<usize> = const { Cell::new(0) };
  /// The JavaScript objects holding a pin, by id.
  static WRAPPERS: RefCell<IdMap<Vec<v8::Weak<v8::Object>>>> =
    RefCell::new(IdMap::default());
  /// The object that the reaction functions of an id refer to. It holds the
  /// values of the id as a wrapper does, but owns no pin.
  static REACTORS: RefCell<IdMap<v8::Weak<v8::Object>>> =
    RefCell::new(IdMap::default());
  /// The size of `REACTORS` at which its dead entries are next dropped.
  static PRUNE_REACTORS: Cell<usize> = const { Cell::new(MIN_RELEASED) };
  /// The array holding the callbacks of each parked id.
  static PARKED: RefCell<IdMap<Rc<Parked>>> = RefCell::new(IdMap::default());
  static PARKED_COUNT: Cell<usize> = const { Cell::new(0) };
  /// Entries that survived the last sweep, so that sweeping stays amortized.
  static LIVE: Cell<usize> = const { Cell::new(0) };
  static SCHEDULED: Cell<bool> = const { Cell::new(false) };
}

/// Keeps the stream, reader, or writer `id` while it is held.
pub(crate) struct Pin(u64);

impl Pin {
  pub(crate) fn new(id: u64) -> Self {
    PINS.with(|slot| {
      let mut pins = slot.borrow_mut();
      let count = pins.entry(id).or_insert_with(|| {
        CREATED.set(CREATED.get() + 1);
        0
      });
      *count += 1;
    });
    Self(id)
  }

  /// The id of a stream the host has just created, or that stays pinned by
  /// the host, so that it is never parked.
  pub(crate) fn raw(&self) -> u64 {
    self.0
  }

  /// The id, ready to be used: its callbacks are back in place.
  pub(crate) fn get(&self, scope: &mut v8::PinScope) -> u64 {
    revive(scope, self.0);
    self.0
  }
}

impl Clone for Pin {
  fn clone(&self) -> Self {
    Self::new(self.0)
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
  CREATED.set(0);
  WRAPPERS.with(|slot| slot.borrow_mut().clear());
  REACTORS.with(|slot| slot.borrow_mut().clear());
  PARKED.with(|slot| slot.borrow_mut().clear());
  PARKED_COUNT.set(0);
  SCHEDULED.set(false);
}

/// Queues a sweep when enough pins were released. A microtask runs it, so no
/// stream operation is on the stack and holding a bare id.
pub(super) fn schedule(scope: &mut v8::PinScope) {
  let changed = RELEASED.get().max(CREATED.get());
  if SCHEDULED.get() || changed < LIVE.get().max(MIN_RELEASED) {
    return;
  }
  let Some(function) = v8::Function::new(scope, run) else {
    return;
  };
  SCHEDULED.set(true);
  scope.enqueue_microtask(function);
}

/// Records `object` as a JavaScript holder of a pin on `id`.
pub(super) fn register(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  let weak = v8::Weak::new(scope, object);
  WRAPPERS.with(|slot| slot.borrow_mut().entry(id).or_default().push(weak));
}

/// The object that the reaction functions resuming `id` refer to. Each binds
/// it as `this`, so it lasts while a promise can still settle one of them.
pub(super) fn reactor<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> v8::Local<'s, v8::Object> {
  let known = REACTORS
    .with(|slot| slot.borrow().get(&id).and_then(|weak| weak.to_local(scope)));
  known.unwrap_or_else(|| {
    let holder = v8::Object::new(scope);
    let weak = v8::Weak::new(scope, holder);
    REACTORS.with(|slot| {
      let mut reactors = slot.borrow_mut();
      // An operation has an id of its own, and a long pipe runs many without
      // a sweep.
      if reactors.len() >= PRUNE_REACTORS.get() {
        reactors.retain(|_, weak| !weak.is_empty());
        PRUNE_REACTORS.set((reactors.len() * 2).max(MIN_RELEASED));
      }
      reactors.insert(id, weak);
    });
    holder
  })
}

/// The callbacks of one group of linked ids.
struct Parked {
  ids: Vec<u64>,
  /// `[id, Slot, value]` triples. The objects holding the ids hold the array.
  array: v8::Weak<v8::Array>,
}

#[derive(Clone, Copy)]
enum Slot {
  Pull,
  Cancel,
  ReadSize,
  WriteSize,
  Write,
  Close,
  Abort,
  AbortController,
  Transform,
  Flush,
  TransformCancel,
  Controller,
  ByobRequest,
  /// One of the [`handles`], which restoring finds again.
  Stored,
}

const SLOTS: [Slot; 14] = [
  Slot::Pull,
  Slot::Cancel,
  Slot::ReadSize,
  Slot::WriteSize,
  Slot::Write,
  Slot::Close,
  Slot::Abort,
  Slot::AbortController,
  Slot::Transform,
  Slot::Flush,
  Slot::TransformCancel,
  Slot::Controller,
  Slot::ByobRequest,
  Slot::Stored,
];

type Values<'s> = Vec<v8::Local<'s, v8::Value>>;

fn take_value<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  values: &mut Values<'s>,
  id: u64,
  slot: Slot,
  global: &mut Option<v8::Global<T>>,
) where
  v8::Local<'s, T>: Into<v8::Local<'s, v8::Value>>,
{
  if let Some(global) = global.take() {
    let value = v8::Local::new(scope, &global).into();
    push_value(scope, values, id, slot, value);
  }
}

fn push_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  values: &mut Values<'s>,
  id: u64,
  slot: Slot,
  value: v8::Local<'s, v8::Value>,
) {
  values.push(v8::Number::new(scope, id as f64).into());
  values.push(v8::Integer::new(scope, slot as i32).into());
  values.push(value);
}

fn parked_key<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Private>> {
  let name = v8::String::new(scope, "yuzuko.streamCallbacks")?;
  Some(v8::Private::for_api(scope, Some(name)))
}

/// Moves the callbacks of the linked ids `ids` to the objects holding them.
fn park(scope: &mut v8::PinScope, ids: Vec<u64>) {
  if PARKED.with(|slot| {
    let parked = slot.borrow();
    ids.iter().any(|id| parked.contains_key(id))
  }) {
    return;
  }
  let mut holders: Vec<v8::Local<v8::Object>> = WRAPPERS.with(|slot| {
    let wrappers = slot.borrow();
    ids
      .iter()
      .filter_map(|id| wrappers.get(id))
      .flatten()
      .filter_map(|weak| weak.to_local(scope))
      .collect()
  });
  REACTORS.with(|slot| {
    let reactors = slot.borrow();
    let weak = ids.iter().filter_map(|id| reactors.get(id));
    holders.extend(weak.filter_map(|weak| weak.to_local(scope)));
  });
  let Some(key) = parked_key(scope) else {
    return;
  };
  if holders.is_empty() {
    return;
  }
  let mut values = Values::new();
  for &id in &ids {
    READS.with(|slot| {
      if let Some(state) = slot.borrow_mut().get_mut(&id) {
        take_value(scope, &mut values, id, Slot::Pull, &mut state.pull_fn);
        take_value(scope, &mut values, id, Slot::Cancel, &mut state.cancel_fn);
        take_value(scope, &mut values, id, Slot::ReadSize, &mut state.size_fn);
      }
    });
    WRITES.with(|slot| {
      if let Some(state) = slot.borrow_mut().get_mut(&id) {
        let size = &mut state.size_fn;
        take_value(scope, &mut values, id, Slot::WriteSize, size);
        let abort_controller = &mut state.abort_controller;
        let slot = Slot::AbortController;
        take_value(scope, &mut values, id, slot, abort_controller);
        if let Sink::Js {
          write,
          close,
          abort,
        } = &mut state.sink
        {
          take_value(scope, &mut values, id, Slot::Write, write);
          take_value(scope, &mut values, id, Slot::Close, close);
          take_value(scope, &mut values, id, Slot::Abort, abort);
        }
      }
    });
    TRANSFORMS.with(|slot| {
      if let Some(link) = slot.borrow_mut().get_mut(&id) {
        let transform = &mut link.transform;
        take_value(scope, &mut values, id, Slot::Transform, transform);
        take_value(scope, &mut values, id, Slot::Flush, &mut link.flush);
        let cancel = &mut link.cancel;
        take_value(scope, &mut values, id, Slot::TransformCancel, cancel);
      }
    });
    CONTROLLERS.with(|slot| {
      if let Some(controller) = slot.borrow_mut().get_mut(&id)
        && let Some(local) = controller.local(scope)
      {
        push_value(scope, &mut values, id, Slot::Controller, local);
        controller.set_strong(scope, false);
      }
    });
    handles(id, &mut |handle| handle.park(scope, &mut values, id));
    let mut request = byte_stream::take_byob_request(id);
    take_value(scope, &mut values, id, Slot::ByobRequest, &mut request);
  }
  let array = v8::Array::new_with_elements(scope, &values);
  for holder in holders {
    holder.set_private(scope, key, array.into());
  }
  let parked = Rc::new(Parked {
    array: v8::Weak::new(scope, array),
    ids,
  });
  PARKED.with(|slot| {
    let mut map = slot.borrow_mut();
    for &id in &parked.ids {
      map.insert(id, Rc::clone(&parked));
    }
    PARKED_COUNT.set(map.len());
  });
}

fn local_of<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'s, v8::Value>,
) -> Option<v8::Global<T>>
where
  v8::Local<'s, T>: TryFrom<v8::Local<'s, v8::Value>>,
{
  let local = v8::Local::<T>::try_from(value).ok()?;
  Some(v8::Global::new(scope, local))
}

/// Moves the callbacks of `id`, and of the ids parked with it, back.
pub(super) fn revive(scope: &mut v8::PinScope, id: u64) {
  if PARKED_COUNT.get() == 0 {
    return;
  }
  let Some(parked) = PARKED.with(|slot| {
    let mut map = slot.borrow_mut();
    let parked = map.get(&id).cloned()?;
    for id in &parked.ids {
      map.remove(id);
    }
    PARKED_COUNT.set(map.len());
    Some(parked)
  }) else {
    return;
  };
  // Without the array nothing holds these ids, and a sweep frees them.
  let Some(array) = parked.array.to_local(scope) else {
    return;
  };
  for start in (0..array.length()).step_by(3) {
    let (Some(id), Some(slot), Some(value)) = (
      array.get_index(scope, start),
      array.get_index(scope, start + 1),
      array.get_index(scope, start + 2),
    ) else {
      continue;
    };
    let id = id.number_value(scope).unwrap_or(0.0) as u64;
    let slot = slot.int32_value(scope).unwrap_or(0) as usize;
    let Some(&slot) = SLOTS.get(slot) else {
      continue;
    };
    restore(scope, id, slot, value);
  }
  for &id in &parked.ids {
    handles(id, &mut |handle| handle.unpark(scope));
  }
}

fn restore<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
  slot: Slot,
  value: v8::Local<'s, v8::Value>,
) {
  match slot {
    Slot::Pull | Slot::Cancel | Slot::ReadSize => {
      let function = local_of(scope, value);
      READS.with(|states| {
        if let Some(state) = states.borrow_mut().get_mut(&id) {
          match slot {
            Slot::Pull => state.pull_fn = function,
            Slot::Cancel => state.cancel_fn = function,
            _ => state.size_fn = function,
          }
        }
      });
    }
    Slot::WriteSize | Slot::Write | Slot::Close | Slot::Abort => {
      let function = local_of(scope, value);
      WRITES.with(|states| {
        let mut states = states.borrow_mut();
        let Some(state) = states.get_mut(&id) else {
          return;
        };
        if let Slot::WriteSize = slot {
          state.size_fn = function;
        } else if let Sink::Js {
          write,
          close,
          abort,
        } = &mut state.sink
        {
          match slot {
            Slot::Write => *write = function,
            Slot::Close => *close = function,
            _ => *abort = function,
          }
        }
      });
    }
    Slot::AbortController => {
      let object = local_of(scope, value);
      WRITES.with(|states| {
        if let Some(state) = states.borrow_mut().get_mut(&id) {
          state.abort_controller = object;
        }
      });
    }
    Slot::Transform | Slot::Flush | Slot::TransformCancel => {
      let function = local_of(scope, value);
      TRANSFORMS.with(|links| {
        if let Some(link) = links.borrow_mut().get_mut(&id) {
          match slot {
            Slot::Transform => link.transform = function,
            Slot::Flush => link.flush = function,
            _ => link.cancel = function,
          }
        }
      });
    }
    Slot::ByobRequest => {
      if let Some(request) = local_of(scope, value) {
        byte_stream::restore_byob_request(id, request);
      }
    }
    Slot::Stored => {}
    Slot::Controller => {
      CONTROLLERS.with(|controllers| {
        if let Some(controller) = controllers.borrow_mut().get_mut(&id) {
          controller.set_strong(scope, true);
        }
      });
    }
  }
}

/// A handle that is weak while its id is parked, so that the objects holding
/// the id keep the value instead.
pub(super) struct Cached<T> {
  handle: Handle<T>,
}

enum Handle<T> {
  Strong(v8::Global<T>),
  Weak(v8::Weak<T>),
}

pub(super) type CachedController = Cached<v8::Value>;

/// A queued chunk or a stored error, which often refers back to its stream.
pub(super) type CachedValue = Cached<v8::Value>;

/// The `closed` or `ready` promise of a reader or writer, which is its own
/// resolver. A reaction on it often refers back to the reader or writer.
pub(super) type CachedPromise = Cached<v8::PromiseResolver>;

impl<T> Cached<T> {
  /// A handle the caller owns, to use after the state is released.
  pub(super) fn global(
    &self,
    scope: &mut v8::PinScope,
  ) -> Option<v8::Global<T>> {
    let value = self.local(scope)?;
    Some(v8::Global::new(scope, value))
  }

  pub(super) fn new(scope: &mut v8::PinScope, value: v8::Local<T>) -> Self {
    Self {
      handle: Handle::Strong(v8::Global::new(scope, value)),
    }
  }

  /// The value, unless it was collected.
  pub(super) fn local<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
  ) -> Option<v8::Local<'s, T>> {
    match &self.handle {
      Handle::Strong(value) => Some(v8::Local::new(scope, value)),
      Handle::Weak(value) => value.to_local(scope),
    }
  }

  fn set_strong(&mut self, scope: &mut v8::PinScope, strong: bool) {
    if strong == matches!(self.handle, Handle::Strong(_)) {
      return;
    }
    let Some(value) = self.local(scope) else {
      return;
    };
    self.handle = if strong {
      Handle::Strong(v8::Global::new(scope, value))
    } else {
      Handle::Weak(v8::Weak::new(scope, value))
    };
  }
}

/// The stored error of a stream, to use after the state is released.
pub(super) fn stored(
  scope: &mut v8::PinScope,
  error: &Option<CachedValue>,
) -> Option<v8::Global<v8::Value>> {
  error.as_ref()?.global(scope)
}

impl CachedValue {
  pub(super) fn keep(
    scope: &mut v8::PinScope,
    value: &v8::Global<v8::Value>,
  ) -> Self {
    let value = v8::Local::new(scope, value);
    Self::new(scope, value)
  }

  /// The value, which only a collected stream has lost.
  pub(super) fn value<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
  ) -> v8::Local<'s, v8::Value> {
    match self.local(scope) {
      Some(value) => value,
      None => v8::undefined(scope).into(),
    }
  }
}

impl CachedPromise {
  pub(super) fn promise<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
  ) -> Option<v8::Local<'s, v8::Promise>> {
    let resolver = self.local(scope)?;
    Some(resolver.get_promise(scope))
  }
}

/// A handle that moves to the objects holding its id while the id is parked.
trait Parkable {
  fn park<'s>(
    &mut self,
    scope: &mut v8::PinScope<'s, '_>,
    values: &mut Values<'s>,
    id: u64,
  );

  fn unpark(&mut self, scope: &mut v8::PinScope);
}

impl<T> Parkable for Cached<T>
where
  for<'s> v8::Local<'s, T>: Into<v8::Local<'s, v8::Value>>,
{
  fn park<'s>(
    &mut self,
    scope: &mut v8::PinScope<'s, '_>,
    values: &mut Values<'s>,
    id: u64,
  ) {
    // A primitive cannot refer back, and stays.
    if let Some(value) = self.local(scope) {
      let value: v8::Local<v8::Value> = value.into();
      if value.is_object() {
        push_value(scope, values, id, Slot::Stored, value);
        self.set_strong(scope, false);
      }
    }
  }

  fn unpark(&mut self, scope: &mut v8::PinScope) {
    self.set_strong(scope, true);
  }
}

/// Calls `visit` with each value and promise that the state of `id` holds for
/// JavaScript. Any of them can refer back to the stream.
fn handles(id: u64, visit: &mut dyn FnMut(&mut dyn Parkable)) {
  fn each<T: Parkable>(
    value: &mut Option<T>,
    visit: &mut dyn FnMut(&mut dyn Parkable),
  ) {
    if let Some(value) = value {
      visit(value);
    }
  }
  READS.with(|slot| {
    if let Some(state) = slot.borrow_mut().get_mut(&id) {
      for chunk in &mut state.queue {
        visit(&mut chunk.value);
      }
      each(&mut state.error, visit);
    }
  });
  WRITES.with(|slot| {
    if let Some(state) = slot.borrow_mut().get_mut(&id) {
      for write in &mut state.queue {
        visit(&mut write.chunk);
        visit(&mut write.resolver);
      }
      each(&mut state.error, visit);
      each(&mut state.close_resolver, visit);
    }
  });
  READERS.with(|slot| {
    if let Some(state) = slot.borrow_mut().get_mut(&id) {
      for request in state.requests.iter_mut().chain(&mut state.into_requests) {
        visit(request);
      }
      visit(&mut state.closed);
    }
  });
  WRITERS.with(|slot| {
    if let Some(state) = slot.borrow_mut().get_mut(&id) {
      visit(&mut state.closed);
      visit(&mut state.ready);
    }
  });
  INFLIGHT.with(|slot| {
    if let Some(item) = slot.borrow_mut().get_mut(&id) {
      visit(&mut item.resolver);
    }
  });
  TRANSFORMS.with(|slot| {
    if let Some(link) = slot.borrow_mut().get_mut(&id) {
      each(&mut link.change, visit);
    }
  });
  TEXT_GATES.with(|slot| {
    if let Some(gate) = slot.borrow_mut().get_mut(&id) {
      each(&mut gate.change, visit);
    }
  });
  TRANSFORM_FORWARDS.with(|slot| {
    if let Some(forward) = slot.borrow_mut().get_mut(&id) {
      visit(&mut forward.resolver);
    }
  });
  TRANSFORM_WAITS.with(|slot| {
    if let Some(wait) = slot.borrow_mut().get_mut(&id) {
      visit(&mut wait.chunk);
      visit(&mut wait.resolver);
    }
  });
  PIPES.with(|slot| {
    if let Some(pipe) = slot.borrow_mut().get_mut(&id) {
      visit(&mut pipe.resolver);
      each(&mut pipe.latest_write, visit);
      each(&mut pipe.signal, visit);
      each(&mut pipe.abort_listener, visit);
    }
  });
}

fn run(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  SCHEDULED.set(false);
  sweep(scope);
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

  /// Adds to `seen` what `id` leads to, and returns what was added.
  fn reach_from(&mut self, id: u64, seen: &mut IdSet) -> Vec<u64> {
    let mut added = Vec::new();
    self.roots.push(id);
    while let Some(id) = self.roots.pop() {
      if seen.insert(id) {
        added.push(id);
        if let Some(next) = self.links.remove(&id) {
          self.roots.extend(next);
        }
      }
    }
    added
  }

  /// Adds to `seen` what the roots lead to.
  fn reach(&mut self, seen: &mut IdSet) {
    while let Some(id) = self.roots.pop() {
      if seen.insert(id)
        && let Some(next) = self.links.remove(&id)
      {
        self.roots.extend(next);
      }
    }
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

/// The links between ids, and the roots other than JavaScript objects. The ids
/// those hold are returned apart.
fn graph(scope: &mut v8::PinScope) -> (Graph, Vec<u64>) {
  let mut graph = Graph::default();
  let held: IdMap<u32> = WRAPPERS.with(|slot| {
    let mut wrappers = slot.borrow_mut();
    let mut held = IdMap::default();
    wrappers.retain(|id, list| {
      list.retain(|weak| weak.to_local(scope).is_some());
      if !list.is_empty() {
        held.insert(*id, list.len() as u32);
      }
      !list.is_empty()
    });
    held
  });
  let mut holding: IdSet = held.keys().copied().collect();
  REACTORS.with(|slot| {
    slot.borrow_mut().retain(|id, weak| {
      let live = weak.to_local(scope).is_some();
      if live {
        holding.insert(*id);
      }
      live
    });
  });
  PINS.with(|pins| {
    let pins = pins.borrow();
    graph.roots.extend(
      pins
        .iter()
        .filter(|(id, n)| **n > held.get(*id).copied().unwrap_or(0))
        .map(|(id, _)| *id),
    );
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
  (graph, holding.into_iter().collect())
}

fn sweep(scope: &mut v8::PinScope) {
  RELEASED.set(0);
  CREATED.set(0);
  let (mut graph, held) = graph(scope);
  let mut reached = IdSet::default();
  graph.reach(&mut reached);
  // What is rooted gets its callbacks back.
  let rooted: Vec<u64> = PARKED.with(|slot| {
    let parked = slot.borrow();
    parked
      .keys()
      .filter(|id| reached.contains(id))
      .copied()
      .collect()
  });
  for id in rooted {
    revive(scope, id);
  }
  // A JavaScript object still keeps the state it can act on.
  for id in held {
    let group = graph.reach_from(id, &mut reached);
    if !group.is_empty() {
      park(scope, group);
    }
  }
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
  PARKED.with(|slot| {
    let mut parked = slot.borrow_mut();
    parked.retain(|id, _| reached.contains(id));
    PARKED_COUNT.set(parked.len());
  });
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

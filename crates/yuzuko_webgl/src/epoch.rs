//! Generation of one WebGL context.
//!
//! `restoreContext` starts a new generation. A name created before that is
//! not a name of the restored context, even when a fresh slot map reuses
//! the same key.

use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
  static EPOCHS: RefCell<HashMap<u64, u64>> = RefCell::new(HashMap::new());
}

pub(crate) fn insert(id: u64) {
  EPOCHS.with(|epochs| {
    epochs.borrow_mut().insert(id, 1);
  });
}

pub(crate) fn remove(id: u64) {
  EPOCHS.with(|epochs| {
    epochs.borrow_mut().remove(&id);
  });
}

pub(crate) fn clear() {
  EPOCHS.with(|epochs| epochs.borrow_mut().clear());
}

pub(crate) fn current(id: u64) -> u64 {
  EPOCHS.with(|epochs| epochs.borrow().get(&id).copied().unwrap_or(0))
}

pub(crate) fn bump(id: u64) {
  EPOCHS.with(|epochs| {
    let mut epochs = epochs.borrow_mut();
    let next = epochs.get(&id).copied().unwrap_or(0).wrapping_add(1);
    epochs.insert(id, next);
  });
}

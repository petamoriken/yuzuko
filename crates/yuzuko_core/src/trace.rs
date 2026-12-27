//! What a host object reports to the garbage collector.
//!
//! `#[derive(Collected)]` implements [`v8::cppgc::GarbageCollected`] by tracing
//! every field, so a new field cannot be forgotten. A field whose type does not
//! implement [`Trace`] is a compile error until it says `#[trace(skip)]`.
//! `#[derive(Trace)]` is for a struct that such a field holds.
//!
//! [`v8::Global`] deliberately does not implement [`Trace`]. It is a root, so a
//! value that refers back to its owner would never be collected. Hold a
//! `v8::TracedReference` instead.
//!
//! ```compile_fail
//! #[derive(yuzuko_macros::Trace)]
//! struct Holder {
//!   callback: Option<v8::Global<v8::Function>>,
//! }
//! ```

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};

pub trait Trace {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor);
}

impl<T> Trace for v8::TracedReference<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(self);
  }
}

impl<T: v8::cppgc::GarbageCollected> Trace for v8::cppgc::Member<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(self);
  }
}

impl<T: v8::cppgc::GarbageCollected> Trace for v8::cppgc::WeakMember<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(self);
  }
}

impl<T: Trace> Trace for Option<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    if let Some(value) = self {
      value.trace(visitor);
    }
  }
}

/// A value being changed while the collector marks is not visited.
impl<T: Trace> Trace for RefCell<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    if let Ok(value) = self.try_borrow() {
      value.trace(visitor);
    }
  }
}

impl<T: Trace> Trace for std::rc::Rc<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    (**self).trace(visitor);
  }
}

impl<T: Trace> Trace for Vec<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    for value in self {
      value.trace(visitor);
    }
  }
}

impl<T: Trace> Trace for VecDeque<T> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    for value in self {
      value.trace(visitor);
    }
  }
}

impl<K, V: Trace, S> Trace for HashMap<K, V, S> {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    for value in self.values() {
      value.trace(visitor);
    }
  }
}

/// A `Copy` value is not a handle.
impl<T: Copy> Trace for Cell<T> {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}
}

macro_rules! untraced {
  ($($type:ty),* $(,)?) => {
    $(
      impl Trace for $type {
        fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}
      }
    )*
  };
}

untraced!(
  bool, char, u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32, f64,
  String,
);

impl<A: Trace, B: Trace> Trace for (A, B) {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    self.0.trace(visitor);
    self.1.trace(visitor);
  }
}

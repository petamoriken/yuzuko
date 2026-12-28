//! `PermissionStatus`, the result of `Yuzuko.permissions`.

use std::cell::{Cell, RefCell};

use yuzuko_core::op::{self, OpError};
use yuzuko_core::{PermissionQuery, PermissionStatusHooks};
use yuzuko_macros::op;

use crate::event::target::EventTarget;

#[repr(C)]
#[derive(yuzuko_macros::Collected)]
pub struct PermissionStatus {
  base: EventTarget,
  #[trace(skip)]
  query: PermissionQuery,
  /// What the call that made this object answered.
  #[trace(skip)]
  answered: Cell<&'static str>,
  /// What the query read when `answered` was stored.
  #[trace(skip)]
  seen: Cell<(&'static str, bool)>,
}

#[op(
  inherit = EventTarget,
  inspect = ["name", "state", "partial", "onchange"]
)]
impl PermissionStatus {
  #[constructor]
  fn new() -> Result<PermissionStatus, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn name(&self) -> String {
    self.query.name().to_string()
  }

  #[getter]
  fn state(&self) -> String {
    let now = self.query.read();
    if now == self.seen.get() {
      self.answered.get().to_string()
    } else {
      now.0.to_string()
    }
  }

  #[getter]
  fn partial(&self) -> bool {
    self.query.read().1
  }
}

thread_local! {
  /// The objects of this thread that `change` can still reach.
  static LIVE: RefCell<Vec<v8::Weak<v8::Object>>> =
    const { RefCell::new(Vec::new()) };
  static PRUNE_AT: Cell<usize> = const { Cell::new(64) };
}

fn create<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  query: PermissionQuery,
  answered: &'static str,
) -> v8::Local<'s, v8::Object> {
  let seen = query.read();
  let status = PermissionStatus {
    base: EventTarget::new(),
    query,
    answered: Cell::new(answered),
    seen: Cell::new(seen),
  };
  let object = unsafe { op::wrap_instance(scope, status) };
  let weak = v8::Weak::new(scope, object);
  LIVE.with_borrow_mut(|live| {
    live.push(weak);
    if live.len() >= PRUNE_AT.get() {
      live.retain(|status| !status.is_empty());
      PRUNE_AT.set((live.len() * 2).max(64));
    }
  });
  object
}

fn changed(scope: &mut v8::PinScope) {
  // A listener may query again, so the list is not held while dispatching.
  let live: Vec<v8::Local<v8::Object>> = LIVE.with_borrow(|live| {
    live
      .iter()
      .filter_map(|status| status.to_local(scope))
      .collect()
  });
  for object in live {
    let Some(status) =
      (unsafe { op::host_ref::<PermissionStatus>(scope, object) })
    else {
      continue;
    };
    let status = status.get();
    let now = status.query.read();
    if now == status.seen.get() {
      continue;
    }
    status.seen.set(now);
    status.answered.set(now.0);
    crate::dispatch_trusted_event(scope, object, "change");
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  PermissionStatus::install(scope);
  let constructor = PermissionStatus::template(scope)
    .get_function(scope)
    .expect("PermissionStatus");
  crate::event::target::define_prototype_event_handlers(
    scope,
    constructor,
    &["change"],
  );
  yuzuko_core::set_permission_status_hooks(PermissionStatusHooks {
    create,
    changed,
  });
}

pub(crate) fn clear() {
  LIVE.with_borrow_mut(Vec::clear);
}

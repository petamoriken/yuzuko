//! Host brands and captured accessors.
//!
//! A host object carries a `v8::Private` stamped when it is wrapped.
//! `Symbol.hasInstance` and the prototype are not consulted. An unregistered
//! name does not match, which is what a disabled feature leaves behind. The
//! first registration of a name wins. A later realm registers the same type
//! and returns.
//!
//! An accessor the host reads later is captured here, before user code runs.

use std::sync::Mutex;

struct Named {
  name: &'static str,
  key: &'static str,
}

static NAMED: Mutex<Vec<Named>> = Mutex::new(Vec::new());
static ERRORS: Mutex<Vec<Named>> = Mutex::new(Vec::new());

/// Registers the cppgc type `T` under `name`.
///
/// A Rust subclass registered with [`crate::op::register_subclass`] matches
/// `T` because wrapping stamps the base private. A JavaScript subclass that
/// called the host constructor is that same object.
pub fn register<T: 'static>(name: &'static str) {
  remember(&NAMED, name, std::any::type_name::<T>());
}

/// A host exception that is not a V8 native error.
///
/// `name` only deduplicates registrations. [`is_error`] does not look it up.
pub fn register_error<T: 'static>(name: &'static str) {
  remember(&ERRORS, name, std::any::type_name::<T>());
}

fn remember(list: &Mutex<Vec<Named>>, name: &'static str, key: &'static str) {
  let mut entries = list.lock().expect("brands");
  if entries.iter().any(|entry| entry.name == name) {
    return;
  }
  entries.push(Named { name, key });
}

pub fn has(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  name: &str,
) -> bool {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return false;
  };
  let key = {
    let named = NAMED.lock().expect("brands");
    named
      .iter()
      .find(|entry| entry.name == name)
      .map(|entry| entry.key)
  };
  key.is_some_and(|key| crate::op::has_brand(scope, object, key))
}

/// Whether `value` is a live wrapper of `T` or of a registered subclass.
pub fn of<T: 'static>(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return false;
  };
  crate::op::has_brand(scope, object, std::any::type_name::<T>())
}

/// A native error, or a host exception registered with [`register_error`].
pub fn is_error(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> bool {
  if value.is_native_error() {
    return true;
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return false;
  };
  let keys: Vec<&'static str> = {
    let errors = ERRORS.lock().expect("brands");
    errors.iter().map(|entry| entry.key).collect()
  };
  keys
    .iter()
    .any(|key| crate::op::has_brand(scope, object, key))
}

/// The getter installed on `constructor`'s prototype.
///
/// The descriptor is read without calling the accessor. `None` means the
/// prototype has no function getter of that name.
pub fn prototype_getter<'s>(
  scope: &v8::PinScope<'s, '_>,
  constructor: v8::Local<v8::Object>,
  name: &str,
) -> Option<v8::Local<'s, v8::Function>> {
  let proto_key = v8::String::new(scope, "prototype")?;
  let prototype =
    constructor.get_real_named_property(scope, proto_key.into())?;
  let prototype = v8::Local::<v8::Object>::try_from(prototype).ok()?;
  let key = v8::String::new(scope, name)?;
  let descriptor = prototype.get_own_property_descriptor(scope, key.into())?;
  if !descriptor.is_object() {
    return None;
  }
  let descriptor = v8::Local::<v8::Object>::try_from(descriptor).ok()?;
  let get_key = v8::String::new(scope, "get")?;
  let getter = descriptor.get_real_named_property(scope, get_key.into())?;
  v8::Local::<v8::Function>::try_from(getter).ok()
}

pub(crate) fn capture_accessors(scope: &mut v8::PinScope) {
  let url_href = global_getter(scope, "URL", "href");
  let abort_aborted = global_getter(scope, "AbortSignal", "aborted");
  let abort_reason = global_getter(scope, "AbortSignal", "reason");
  crate::host::with_mut(|state| {
    state.url_href = url_href;
    state.abort_aborted = abort_aborted;
    state.abort_reason = abort_reason;
  });
}

fn global_getter(
  scope: &mut v8::PinScope,
  class_name: &str,
  name: &str,
) -> Option<v8::Global<v8::Function>> {
  let global = crate::js::global(scope);
  let key = v8::String::new(scope, class_name)?;
  let constructor = global.get_real_named_property(scope, key.into())?;
  let constructor = v8::Local::<v8::Object>::try_from(constructor).ok()?;
  let getter = prototype_getter(scope, constructor, name)?;
  Some(v8::Global::new(scope, getter))
}

/// The captured `URL.prototype.href` getter. An own `href` is not read.
pub fn url_href(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Option<String> {
  let getter = crate::host::with(|state| state.url_href.clone())?;
  let function = v8::Local::new(scope, getter);
  v8::tc_scope!(let tc, scope);
  let result = function.call(tc, object.into(), &[])?;
  if tc.exception().is_some() || !result.is_string() {
    return None;
  }
  Some(result.to_rust_string_lossy(tc))
}

/// The captured `AbortSignal.prototype.aborted` getter.
///
/// A missing getter or a throw is not aborted. The boolean is the only
/// `true` result, so `ToBoolean` is not used.
pub fn signal_aborted(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> bool {
  let Some(getter) = crate::host::with(|state| state.abort_aborted.clone())
  else {
    return false;
  };
  let function = v8::Local::new(scope, getter);
  v8::tc_scope!(let tc, scope);
  let Some(result) = function.call(tc, object.into(), &[]) else {
    return false;
  };
  if tc.exception().is_some() {
    return false;
  }
  result.is_boolean() && result.is_true()
}

pub fn set_abort_algorithm_hook(
  scope: &mut v8::PinScope,
  function: v8::Local<v8::Function>,
) {
  let function = v8::Global::new(scope, function);
  crate::host::with_mut(|state| state.abort_algorithm = Some(function));
}

/// Calls `algorithm` when `signal` aborts, with the signal as the receiver.
/// The signal holds it weakly: it runs only while the caller keeps it alive,
/// and there is nothing to remove afterwards.
pub fn add_abort_algorithm(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Object>,
  algorithm: v8::Local<v8::Function>,
) -> bool {
  let Some(hook) = crate::host::with(|state| state.abort_algorithm.clone())
  else {
    return false;
  };
  let hook = v8::Local::new(scope, hook);
  let receiver = v8::undefined(scope).into();
  hook
    .call(scope, receiver, &[signal.into(), algorithm.into()])
    .is_some()
}

/// The captured `AbortSignal.prototype.reason` getter.
pub fn signal_reason<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
) -> Option<v8::Local<'s, v8::Value>> {
  let getter = crate::host::with(|state| state.abort_reason.clone())?;
  let function = v8::Local::new(scope, getter);
  let result = {
    v8::tc_scope!(let tc, scope);
    let result = function.call(tc, object.into(), &[])?;
    if tc.exception().is_some() {
      return None;
    }
    v8::Global::new(tc, result)
  };
  Some(v8::Local::new(scope, result))
}

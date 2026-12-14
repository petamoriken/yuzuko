//! Readonly WebIDL setlike and maplike objects, and the indexed `@@iterator`.
//!
//! One cppgc type is shared by every interface of a kind. The brand that
//! methods check is a separate `Private::for_api` named for the interface, so
//! `GPUSupportedFeatures.prototype.has` rejects a `WGSLLanguageFeatures`
//! receiver. Iterator methods call `Set.prototype` or `Map.prototype` functions
//! captured while the realm is pristine, on a hidden collection filled from
//! Rust. `forEach` does not use those prototypes: its callback's third argument
//! is the interface object. An indexed interface installs the captured
//! `Array.prototype.values` itself, which walks `length` and indexed `[[Get]]`
//! and does not brand-check.

use std::collections::HashMap;

use crate::host::{self, HostState};
use crate::op;

/// Per-realm setlike and maplike interfaces, plus the captured iterators.
pub(crate) struct RealmCollections {
  by_name: HashMap<&'static str, usize>,
  interfaces: Vec<InterfaceSlot>,
  iterators: Option<CapturedIterators>,
}

struct InterfaceSlot {
  name: &'static str,
  template: v8::Global<v8::FunctionTemplate>,
  kind: CollectionKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CollectionKind {
  Set,
  Map,
}

struct CapturedIterators {
  set_values: v8::Global<v8::Function>,
  set_entries: v8::Global<v8::Function>,
  map_entries: v8::Global<v8::Function>,
  map_keys: v8::Global<v8::Function>,
  map_values: v8::Global<v8::Function>,
  array_values: v8::Global<v8::Function>,
}

enum Iterate {
  Entries,
  Keys,
  Values,
}

/// DOMString entries. The first occurrence of a string wins.
struct StringSet {
  entries: Vec<String>,
}

unsafe impl v8::cppgc::GarbageCollected for StringSet {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WebIdlSet"
  }
}

/// DOMString keys and JavaScript values. The first key stays; a later value
/// for that key replaces the earlier one.
struct ValueMap {
  entries: Vec<(String, v8::TracedReference<v8::Value>)>,
}

unsafe impl v8::cppgc::GarbageCollected for ValueMap {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    for (_, reference) in &self.entries {
      visitor.trace(reference);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WebIdlMap"
  }
}

impl RealmCollections {
  pub(crate) fn empty() -> Self {
    Self {
      by_name: HashMap::new(),
      interfaces: Vec::new(),
      iterators: None,
    }
  }

  fn index_of(&self, name: &str) -> Option<usize> {
    self
      .by_name
      .iter()
      .find(|(key, _)| **key == name)
      .map(|(_, index)| *index)
  }
}

impl HostState {
  fn webidl_name(&self, index: u32) -> Option<&'static str> {
    self.interfaces_slot(index).map(|slot| slot.name)
  }

  fn interfaces_slot(&self, index: u32) -> Option<&InterfaceSlot> {
    self.webidl.interfaces.get(index as usize)
  }
}

/// Installs a readonly `setlike<DOMString>` interface object.
///
/// A second call for the same name does nothing. `new` and a call both throw
/// `TypeError` with `Illegal constructor`.
pub fn install_readonly_string_set(
  scope: &mut v8::PinScope,
  name: &'static str,
) {
  install_collection(scope, name, CollectionKind::Set);
}

/// Installs a readonly `maplike<DOMString, value>` interface object.
///
/// A second call for the same name does nothing. `new` and a call both throw
/// `TypeError` with `Illegal constructor`.
pub fn install_readonly_value_map(
  scope: &mut v8::PinScope,
  name: &'static str,
) {
  install_collection(scope, name, CollectionKind::Map);
}

/// A readonly setlike whose values are `entries`, in first-seen order.
///
/// `None` means `name` was not installed as a setlike. That is a host bug.
pub fn readonly_string_set<'s, S: AsRef<str>>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  entries: &[S],
) -> Option<v8::Local<'s, v8::Object>> {
  let template = slot_template(scope, name, CollectionKind::Set)?;
  let value = StringSet {
    entries: dedup_strings(entries),
  };
  let object = unsafe { op::wrap_with_template(scope, template, value) };
  stamp_interface(scope, object, name);
  Some(object)
}

/// A readonly maplike. A repeated key keeps its first position and its last
/// value.
///
/// `None` means `name` was not installed as a maplike. That is a host bug.
pub fn readonly_value_map<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  entries: Vec<(String, v8::Local<'_, v8::Value>)>,
) -> Option<v8::Local<'s, v8::Object>> {
  let template = slot_template(scope, name, CollectionKind::Map)?;
  let mut stored: Vec<(String, v8::TracedReference<v8::Value>)> = Vec::new();
  for (key, value) in entries {
    let reference = op::traced(scope, value);
    if let Some(found) = stored.iter_mut().find(|entry| entry.0 == key) {
      found.1 = reference;
    } else {
      stored.push((key, reference));
    }
  }
  let object = unsafe {
    op::wrap_with_template(scope, template, ValueMap { entries: stored })
  };
  stamp_interface(scope, object, name);
  Some(object)
}

/// Defines `@@iterator` as the captured `Array.prototype.values`.
///
/// The property is writable, non-enumerable, and configurable. The function
/// does not brand-check. A later replacement of `Array.prototype.values` or
/// `Array.prototype[Symbol.iterator]` is not observed.
pub fn install_indexed_iterator(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
) {
  ensure_iterators(scope);
  let Some(values) = host::with(|state| {
    state
      .webidl
      .iterators
      .as_ref()
      .map(|iterators| iterators.array_values.clone())
  }) else {
    return;
  };
  let values = v8::Local::new(scope, values);
  let symbol = v8::Symbol::get_iterator(scope);
  let _ = prototype.define_own_property(
    scope,
    symbol.into(),
    values.into(),
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn install_collection(
  scope: &mut v8::PinScope,
  name: &'static str,
  kind: CollectionKind,
) {
  ensure_iterators(scope);
  if host::with(|state| state.webidl.index_of(name).is_some()) {
    return;
  }
  let templ = v8::FunctionTemplate::builder(op::illegal_constructor)
    .length(0)
    .build(scope);
  let class_name = v8::String::new(scope, name).expect(name);
  templ.set_class_name(class_name);
  templ.read_only_prototype();
  let stored = v8::Global::new(scope, templ);
  let index = host::with_mut(|state| {
    let index = state.webidl.interfaces.len();
    state.webidl.by_name.insert(name, index);
    state.webidl.interfaces.push(InterfaceSlot {
      name,
      template: stored,
      kind,
    });
    index as u32
  });
  let ctor = templ.get_function(scope).expect(name);
  let proto_key = v8::String::new(scope, "prototype").expect("prototype");
  let prototype = ctor.get(scope, proto_key.into()).expect("prototype");
  let prototype =
    v8::Local::<v8::Object>::try_from(prototype).expect("prototype");
  install_tag(scope, prototype, name);
  match kind {
    CollectionKind::Set => install_set_methods(scope, prototype, index),
    CollectionKind::Map => install_map_methods(scope, prototype, index),
  }
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, name).expect(name);
  let _ = global.define_own_property(
    scope,
    key.into(),
    ctor.into(),
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn install_tag(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
  name: &str,
) {
  let tag = v8::Symbol::get_to_string_tag(scope);
  let value = v8::String::new(scope, name).expect(name);
  let _ = prototype.define_own_property(
    scope,
    tag.into(),
    value.into(),
    v8::PropertyAttribute::READ_ONLY | v8::PropertyAttribute::DONT_ENUM,
  );
}

fn install_set_methods(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
  index: u32,
) {
  install_size(scope, prototype, index, set_size);
  define_method(scope, prototype, "entries", set_entries, 0, index);
  define_method(scope, prototype, "forEach", set_for_each, 1, index);
  define_method(scope, prototype, "has", set_has, 1, index);
  // `keys` is the `values` function. Its name stays `"values"`.
  let values = method(scope, "values", set_values, 0, index);
  define_value(scope, prototype, "values", values.into());
  define_value(scope, prototype, "keys", values.into());
  let symbol = v8::Symbol::get_iterator(scope);
  let _ = prototype.define_own_property(
    scope,
    symbol.into(),
    values.into(),
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn install_map_methods(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
  index: u32,
) {
  install_size(scope, prototype, index, map_size);
  let entries = method(scope, "entries", map_entries, 0, index);
  define_value(scope, prototype, "entries", entries.into());
  define_method(scope, prototype, "keys", map_keys, 0, index);
  define_method(scope, prototype, "values", map_values, 0, index);
  define_method(scope, prototype, "forEach", map_for_each, 1, index);
  define_method(scope, prototype, "get", map_get, 1, index);
  define_method(scope, prototype, "has", map_has, 1, index);
  let symbol = v8::Symbol::get_iterator(scope);
  let _ = prototype.define_own_property(
    scope,
    symbol.into(),
    entries.into(),
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn install_size(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
  index: u32,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
) {
  let getter = method(scope, "get size", callback, 0, index);
  let get: v8::Local<v8::Value> = getter.into();
  let set: v8::Local<v8::Value> = v8::undefined(scope).into();
  let mut descriptor = v8::PropertyDescriptor::new_from_get_set(get, set);
  descriptor.set_enumerable(true);
  descriptor.set_configurable(true);
  let key = v8::String::new(scope, "size").expect("size");
  let _ = prototype.define_property(scope, key.into(), &descriptor);
}

fn define_method(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
  name: &'static str,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
  length: i32,
  index: u32,
) {
  let function = method(scope, name, callback, length, index);
  define_value(scope, prototype, name, function.into());
}

fn method<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &'static str,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
  length: i32,
  index: u32,
) -> v8::Local<'s, v8::Function> {
  let data = v8::Integer::new_from_unsigned(scope, index);
  let function = v8::Function::builder(callback)
    .length(length)
    .constructor_behavior(v8::ConstructorBehavior::Throw)
    .data(data.into())
    .build(scope)
    .expect(name);
  let label = v8::String::new(scope, name).expect(name);
  function.set_name(label);
  function
}

fn define_value(
  scope: &mut v8::PinScope,
  prototype: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let key = v8::String::new(scope, name).expect(name);
  let _ = prototype.define_own_property(
    scope,
    key.into(),
    value,
    v8::PropertyAttribute::NONE,
  );
}

fn slot_template<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  kind: CollectionKind,
) -> Option<v8::Local<'s, v8::FunctionTemplate>> {
  let stored = host::with(|state| {
    let index = state.webidl.index_of(name)?;
    let slot = state.webidl.interfaces.get(index)?;
    if slot.kind != kind {
      return None;
    }
    Some(slot.template.clone())
  })?;
  Some(v8::Local::new(scope, stored))
}

fn ensure_iterators(scope: &mut v8::PinScope) {
  if host::with(|state| state.webidl.iterators.is_some()) {
    return;
  }
  let captured = capture_iterators(scope);
  host::with_mut(|state| {
    if state.webidl.iterators.is_none() {
      state.webidl.iterators = Some(captured);
    }
  });
}

fn capture_iterators(scope: &mut v8::PinScope) -> CapturedIterators {
  CapturedIterators {
    set_values: intrinsic_method(scope, "Set", "values"),
    set_entries: intrinsic_method(scope, "Set", "entries"),
    map_entries: intrinsic_method(scope, "Map", "entries"),
    map_keys: intrinsic_method(scope, "Map", "keys"),
    map_values: intrinsic_method(scope, "Map", "values"),
    array_values: intrinsic_method(scope, "Array", "values"),
  }
}

fn intrinsic_method(
  scope: &mut v8::PinScope,
  class_name: &str,
  method: &str,
) -> v8::Global<v8::Function> {
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, class_name).expect(class_name);
  let constructor = global
    .get_real_named_property(scope, key.into())
    .unwrap_or_else(|| panic!("{class_name} is missing"));
  let constructor =
    v8::Local::<v8::Object>::try_from(constructor).expect(class_name);
  let proto_key = v8::String::new(scope, "prototype").expect("prototype");
  let prototype = constructor
    .get_real_named_property(scope, proto_key.into())
    .unwrap_or_else(|| panic!("{class_name}.prototype is missing"));
  let prototype =
    v8::Local::<v8::Object>::try_from(prototype).expect(class_name);
  let method_key = v8::String::new(scope, method).expect(method);
  let value = prototype
    .get_real_named_property(scope, method_key.into())
    .unwrap_or_else(|| panic!("{class_name}.prototype.{method} is missing"));
  let function = v8::Local::<v8::Function>::try_from(value)
    .unwrap_or_else(|_| panic!("{class_name}.prototype.{method} is missing"));
  v8::Global::new(scope, function)
}

fn dedup_strings<S: AsRef<str>>(entries: &[S]) -> Vec<String> {
  let mut unique = Vec::new();
  for entry in entries {
    let text = entry.as_ref();
    if unique.iter().any(|found: &String| found == text) {
      continue;
    }
    unique.push(text.to_string());
  }
  unique
}

fn stamp_interface(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let unit: &v8::PinScope<'_, '_, ()> = scope;
  let private = v8::Private::for_api(unit, Some(key));
  let value: v8::Local<v8::Value> = v8::undefined(scope).into();
  let _ = object.set_private(scope, private, value);
}

fn has_interface(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> bool {
  let Some(key) = v8::String::new(scope, name) else {
    return false;
  };
  let unit: &v8::PinScope<'_, '_, ()> = scope;
  let private = v8::Private::for_api(unit, Some(key));
  object.has_private(scope, private) == Some(true)
}

fn callback_index(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Option<u32> {
  args.data().uint32_value(scope)
}

fn interface_name(index: u32) -> Option<&'static str> {
  host::with(|state| state.webidl_name(index))
}

fn illegal(scope: &mut v8::PinScope) {
  throw_type(scope, "illegal invocation");
}

fn throw_type(scope: &mut v8::PinScope, message: &str) {
  let Some(text) = v8::String::new(scope, message) else {
    return;
  };
  scope.throw_exception(v8::Exception::type_error(scope, text));
}

fn to_dom_string(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, ()> {
  let captured = {
    v8::tc_scope!(let tc, scope);
    match value.to_string(tc) {
      Some(text) => Ok(text.to_rust_string_lossy(tc)),
      None => Err(tc.exception().map(|thrown| v8::Global::new(tc, thrown))),
    }
  };
  match captured {
    Ok(text) => Ok(text),
    Err(Some(thrown)) => {
      let thrown = v8::Local::new(scope, thrown);
      scope.throw_exception(thrown);
      Err(())
    }
    Err(None) => Err(()),
  }
}

fn is_string_set(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  index: u32,
) -> bool {
  let Some(name) = interface_name(index) else {
    return false;
  };
  if !has_interface(scope, object, name) {
    return false;
  }
  unsafe { op::host_ref::<StringSet>(scope, object) }.is_some()
}

fn is_value_map(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  index: u32,
) -> bool {
  let Some(name) = interface_name(index) else {
    return false;
  };
  if !has_interface(scope, object, name) {
    return false;
  }
  unsafe { op::host_ref::<ValueMap>(scope, object) }.is_some()
}

fn string_entries(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  index: u32,
) -> Option<Vec<String>> {
  if !is_string_set(scope, object, index) {
    return None;
  }
  let host = unsafe { op::host_ref::<StringSet>(scope, object) }?;
  Some(host.get().entries.clone())
}

fn value_entries(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  index: u32,
) -> Option<Vec<(String, v8::Global<v8::Value>)>> {
  if !is_value_map(scope, object, index) {
    return None;
  }
  // `HostRef` does not survive a garbage collection. Read the slots first.
  let pending = {
    let host = unsafe { op::host_ref::<ValueMap>(scope, object) }?;
    let mut pending = Vec::new();
    for (key, reference) in &host.get().entries {
      pending.push((key.clone(), op::traced_local(scope, reference)));
    }
    pending
  };
  let mut copied = Vec::new();
  for (key, value) in pending {
    let value = value.unwrap_or_else(|| v8::undefined(scope).into());
    copied.push((key, v8::Global::new(scope, value)));
  }
  Some(copied)
}

fn set_size(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(count) = string_count(scope, &args) else {
    illegal(scope);
    return;
  };
  ret.set_uint32(count);
}

fn string_count(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Option<u32> {
  let index = callback_index(scope, args)?;
  let entries = string_entries(scope, args.this(), index)?;
  u32::try_from(entries.len()).ok()
}

fn map_size(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(count) = map_count(scope, &args) else {
    illegal(scope);
    return;
  };
  ret.set_uint32(count);
}

fn map_count(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Option<u32> {
  let index = callback_index(scope, args)?;
  let entries = value_entries(scope, args.this(), index)?;
  u32::try_from(entries.len()).ok()
}

fn set_has(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(index) = callback_index(scope, &args) else {
    illegal(scope);
    return;
  };
  let object = args.this();
  if !is_string_set(scope, object, index) {
    illegal(scope);
    return;
  }
  let Ok(key) = to_dom_string(scope, args.get(0)) else {
    return;
  };
  let Some(entries) = string_entries(scope, object, index) else {
    illegal(scope);
    return;
  };
  ret.set_bool(entries.iter().any(|entry| entry == &key));
}

fn map_has(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(index) = callback_index(scope, &args) else {
    illegal(scope);
    return;
  };
  let object = args.this();
  if !is_value_map(scope, object, index) {
    illegal(scope);
    return;
  }
  let Ok(key) = to_dom_string(scope, args.get(0)) else {
    return;
  };
  let Some(entries) = value_entries(scope, object, index) else {
    illegal(scope);
    return;
  };
  ret.set_bool(entries.iter().any(|(name, _)| name == &key));
}

fn map_get(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(index) = callback_index(scope, &args) else {
    illegal(scope);
    return;
  };
  let object = args.this();
  if !is_value_map(scope, object, index) {
    illegal(scope);
    return;
  }
  let Ok(key) = to_dom_string(scope, args.get(0)) else {
    return;
  };
  let Some(entries) = value_entries(scope, object, index) else {
    illegal(scope);
    return;
  };
  let Some((_, value)) = entries.into_iter().find(|(name, _)| name == &key)
  else {
    return;
  };
  ret.set(v8::Local::new(scope, value));
}

fn set_for_each(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Some(index) = callback_index(scope, &args) else {
    illegal(scope);
    return;
  };
  let object = args.this();
  let Some(entries) = string_entries(scope, object, index) else {
    illegal(scope);
    return;
  };
  let Some(callback) = require_callback(scope, args.get(0), index) else {
    return;
  };
  let this_arg = args.get(1);
  let parent: v8::Local<v8::Value> = object.into();
  for entry in entries {
    let Some(text) = v8::String::new(scope, &entry) else {
      return;
    };
    let text: v8::Local<v8::Value> = text.into();
    if !call_callback(scope, callback, this_arg, &[text, text, parent]) {
      return;
    }
  }
}

fn map_for_each(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Some(index) = callback_index(scope, &args) else {
    illegal(scope);
    return;
  };
  let object = args.this();
  let Some(entries) = value_entries(scope, object, index) else {
    illegal(scope);
    return;
  };
  let Some(callback) = require_callback(scope, args.get(0), index) else {
    return;
  };
  let this_arg = args.get(1);
  let parent: v8::Local<v8::Value> = object.into();
  for (key, value) in entries {
    let Some(text) = v8::String::new(scope, &key) else {
      return;
    };
    let value = v8::Local::new(scope, value);
    if !call_callback(scope, callback, this_arg, &[value, text.into(), parent])
    {
      return;
    }
  }
}

fn require_callback<'a>(
  scope: &mut v8::PinScope,
  value: v8::Local<'a, v8::Value>,
  index: u32,
) -> Option<v8::Local<'a, v8::Function>> {
  if value.is_function()
    && let Ok(function) = v8::Local::<v8::Function>::try_from(value)
  {
    return Some(function);
  }
  let name = interface_name(index).unwrap_or("Object");
  throw_type(scope, &format!("{name}.forEach requires a function"));
  None
}

fn call_callback(
  scope: &mut v8::PinScope,
  callback: v8::Local<v8::Function>,
  this_arg: v8::Local<v8::Value>,
  arguments: &[v8::Local<v8::Value>],
) -> bool {
  let thrown = {
    v8::tc_scope!(let tc, scope);
    match callback.call(tc, this_arg, arguments) {
      Some(_) => None,
      None => Some(
        tc.exception()
          .map(|value| v8::Global::new(tc, value))
          .unwrap_or_else(|| {
            let missing: v8::Local<v8::Value> = v8::undefined(tc).into();
            v8::Global::new(tc, missing)
          }),
      ),
    }
  };
  let Some(thrown) = thrown else {
    return true;
  };
  let thrown = v8::Local::new(scope, thrown);
  scope.throw_exception(thrown);
  false
}

fn set_values(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  iterate_set(scope, &args, &mut ret, Iterate::Values);
}

fn set_entries(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  iterate_set(scope, &args, &mut ret, Iterate::Entries);
}

fn map_entries(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  iterate_map(scope, &args, &mut ret, Iterate::Entries);
}

fn map_keys(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  iterate_map(scope, &args, &mut ret, Iterate::Keys);
}

fn map_values(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  iterate_map(scope, &args, &mut ret, Iterate::Values);
}

fn iterate_set(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  ret: &mut v8::ReturnValue,
  kind: Iterate,
) {
  let Some(index) = callback_index(scope, args) else {
    illegal(scope);
    return;
  };
  let Some(entries) = string_entries(scope, args.this(), index) else {
    illegal(scope);
    return;
  };
  let Some(hidden) = hidden_set(scope, &entries) else {
    return;
  };
  let Some(method) = set_iterator(kind) else {
    return;
  };
  call_iterator(scope, method, hidden, ret);
}

fn iterate_map(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  ret: &mut v8::ReturnValue,
  kind: Iterate,
) {
  let Some(index) = callback_index(scope, args) else {
    illegal(scope);
    return;
  };
  let Some(entries) = value_entries(scope, args.this(), index) else {
    illegal(scope);
    return;
  };
  let Some(hidden) = hidden_map(scope, &entries) else {
    return;
  };
  let Some(method) = map_iterator(kind) else {
    return;
  };
  call_iterator(scope, method, hidden, ret);
}

fn hidden_set<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  entries: &[String],
) -> Option<v8::Local<'s, v8::Object>> {
  let set = v8::Set::new(scope);
  for entry in entries {
    let text = v8::String::new(scope, entry)?;
    set.add(scope, text.into())?;
  }
  Some(set.into())
}

fn hidden_map<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  entries: &[(String, v8::Global<v8::Value>)],
) -> Option<v8::Local<'s, v8::Object>> {
  let map = v8::Map::new(scope);
  for (key, value) in entries {
    let text = v8::String::new(scope, key)?;
    let value = v8::Local::new(scope, value);
    map.set(scope, text.into(), value)?;
  }
  Some(map.into())
}

fn set_iterator(kind: Iterate) -> Option<v8::Global<v8::Function>> {
  host::with(|state| {
    let iterators = state.webidl.iterators.as_ref()?;
    Some(match kind {
      Iterate::Entries => iterators.set_entries.clone(),
      Iterate::Keys | Iterate::Values => iterators.set_values.clone(),
    })
  })
}

fn map_iterator(kind: Iterate) -> Option<v8::Global<v8::Function>> {
  host::with(|state| {
    let iterators = state.webidl.iterators.as_ref()?;
    Some(match kind {
      Iterate::Entries => iterators.map_entries.clone(),
      Iterate::Keys => iterators.map_keys.clone(),
      Iterate::Values => iterators.map_values.clone(),
    })
  })
}

fn call_iterator(
  scope: &mut v8::PinScope,
  method: v8::Global<v8::Function>,
  receiver: v8::Local<v8::Object>,
  ret: &mut v8::ReturnValue,
) {
  let method = v8::Local::new(scope, method);
  if let Some(iterator) = method.call(scope, receiver.into(), &[]) {
    ret.set(iterator);
  }
}

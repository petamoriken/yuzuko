//! Small conversions shared by the DOM classes.

pub(crate) fn key<'s>(
  scope: &v8::PinScope<'s, '_>,
  text: &str,
) -> v8::Local<'s, v8::String> {
  v8::String::new(scope, text).unwrap()
}

pub(crate) fn string_or_empty(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> String {
  yuzuko_core::rust_string_or(scope, value, "")
}

pub(crate) fn is_global(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> bool {
  let global = scope.get_current_context().global(scope);
  object.strict_equals(global.into())
}

pub(crate) fn dict_get<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  init: Option<v8::Local<'_, v8::Value>>,
  name: &str,
) -> Option<v8::Local<'s, v8::Value>> {
  let init = init.filter(|value| value.is_object())?;
  let init = yuzuko_core::op::root(scope, init);
  let object = v8::Local::<v8::Object>::try_from(init).ok()?;
  object.get(scope, key(scope, name).into())
}

pub(crate) fn dict_bool(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
  name: &str,
) -> bool {
  dict_get(scope, init, name).is_some_and(|value| value.boolean_value(scope))
}

pub(crate) fn dict_number(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
  name: &str,
) -> f64 {
  let Some(value) = dict_get(scope, init, name) else {
    return 0.0;
  };
  if value.is_null() || value.is_undefined() {
    return 0.0;
  }
  value.number_value(scope).unwrap_or(f64::NAN)
}

pub(crate) fn dict_string(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
  name: &str,
) -> String {
  let Some(value) = dict_get(scope, init, name) else {
    return String::new();
  };
  if value.is_null() || value.is_undefined() {
    return String::new();
  }
  string_or_empty(scope, value)
}

pub(crate) fn has_own(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
  name: &str,
) -> bool {
  let Some(init) = init.filter(|value| value.is_object()) else {
    return false;
  };
  let Ok(object) = v8::Local::<v8::Object>::try_from(init) else {
    return false;
  };
  object
    .has_own_property(scope, key(scope, name).into())
    .unwrap_or(false)
}

pub(crate) fn init_arg<'s>(
  args: &v8::FunctionCallbackArguments<'s>,
) -> Option<v8::Local<'s, v8::Value>> {
  if args.length() < 2 {
    return None;
  }
  let value = args.get(1);
  if value.is_null() || value.is_undefined() {
    None
  } else {
    Some(value)
  }
}

/// Argument `index`. An omitted argument and `undefined` are absent.
pub(crate) fn present_arg<'s>(
  args: &v8::FunctionCallbackArguments<'s>,
  index: i32,
) -> Option<v8::Local<'s, v8::Value>> {
  if index < 0 || index >= args.length() {
    return None;
  }
  let value = args.get(index);
  (!value.is_undefined()).then_some(value)
}

/// `ToBoolean` of argument `index`. An omitted argument is `false`.
pub(crate) fn flag_arg(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> bool {
  present_arg(args, index).is_some_and(|value| value.boolean_value(scope))
}

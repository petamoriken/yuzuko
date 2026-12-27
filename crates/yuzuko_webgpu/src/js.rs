//! Dictionary and promise helpers for the WebGPU binding.

use yuzuko_core::op::{Js, OpError};

pub fn resolved_promise(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Js {
  let resolver = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::PromiseResolver::new(scope)
  });
  resolver.resolve(scope, value);
  let promise = resolver.get_promise(scope);
  Js::new(scope, promise)
}

pub fn resolved_null(scope: &mut v8::PinScope) -> Js {
  let value: v8::Local<v8::Value> = v8::null(scope).into();
  resolved_promise(scope, value)
}

pub fn object<'a>(
  _scope: &mut v8::PinScope,
  value: v8::Local<'a, v8::Value>,
) -> Option<v8::Local<'a, v8::Object>> {
  v8::Local::<v8::Object>::try_from(value).ok()
}

pub fn get<'a>(
  scope: &mut v8::PinScope,
  object: v8::Local<'a, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'a, v8::Value>>, OpError> {
  // Detach the handle from this mutable borrow so callers can use `scope`.
  yuzuko_core::dictionary_member(scope, object, name).map(|value| {
    value.map(|value| unsafe {
      std::mem::transmute::<v8::Local<'_, v8::Value>, v8::Local<'a, v8::Value>>(
        value,
      )
    })
  })
}

/// Own property get. `undefined` is absent. A throwing getter is returned.
pub fn try_get(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<v8::Global<v8::Value>>, OpError> {
  v8::tc_scope!(let tc, scope);
  let Some(key) = v8::String::new(tc, name) else {
    return Err(OpError::type_("The provided value is not readable"));
  };
  match object.get(tc, key.into()) {
    Some(value) if value.is_undefined() => Ok(None),
    Some(value) => Ok(Some(v8::Global::new(tc, value))),
    None => Err(match tc.exception() {
      Some(thrown) => OpError::thrown(tc, thrown),
      None => OpError::type_("The provided value is not readable"),
    }),
  }
}

/// `HasOwnProperty(object, name)`. A throwing proxy trap is returned.
pub fn has_own(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<bool, OpError> {
  v8::tc_scope!(let tc, scope);
  let key = v8::String::new(tc, name).unwrap();
  match object.has_own_property(tc, key.into()) {
    Some(owns) => Ok(owns),
    None => Err(match tc.exception() {
      Some(thrown) => OpError::thrown(tc, thrown),
      None => OpError::type_("The provided value is not readable"),
    }),
  }
}

pub fn finite_number(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<f64, OpError> {
  yuzuko_core::finite_number(scope, value, "The provided value is not finite")
}

/// `[EnforceRange] unsigned long`, after `ToNumber`.
pub fn u32_value(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u32, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_u32(number)
    .ok_or_else(|| OpError::type_("The provided value is out of range"))
}

/// `[EnforceRange] unsigned long long` (`GPUSize64`). The upper bound is `2^53 − 1`.
pub fn u64_value(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u64, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_u64(number)
    .ok_or_else(|| OpError::type_("The provided value is out of range"))
}

/// WebIDL `float`. Non-finite values and magnitudes outside `f32` throw `TypeError`.
pub fn f32_value(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<f32, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  let limit = f64::from(f32::MAX);
  if !number.is_finite() || number < -limit || number > limit {
    return Err(OpError::type_("The provided value is out of range"));
  }
  Ok(number as f32)
}

pub fn field_f32(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<f32>, OpError> {
  let Some(value) = get(scope, object, name)? else {
    return Ok(None);
  };
  f32_value(scope, value).map(Some)
}

/// WebIDL `[Clamp] unsigned short`. Non-finite values throw `TypeError`.
pub fn clamp_u16(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u16, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  if !number.is_finite() {
    return Err(OpError::type_("The provided value is out of range"));
  }
  let number = number.clamp(0.0, f64::from(u16::MAX));
  Ok(number.round_ties_even() as u16)
}

pub fn field_u32(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<u32>, OpError> {
  let Some(value) = get(scope, object, name)? else {
    return Ok(None);
  };
  u32_value(scope, value).map(Some)
}

pub fn required_u32(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<u32, OpError> {
  field_u32(scope, object, name)?
    .ok_or_else(|| OpError::type_(format!("{name} is required")))
}

pub fn field_u64(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<u64>, OpError> {
  let Some(value) = get(scope, object, name)? else {
    return Ok(None);
  };
  u64_value(scope, value).map(Some)
}

pub fn required_u64(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<u64, OpError> {
  field_u64(scope, object, name)?
    .ok_or_else(|| OpError::type_(format!("{name} is required")))
}

/// An optional `sequence<T>` member. An absent member is empty.
pub fn field_sequence<'s, 'i, T>(
  scope: &mut v8::PinScope<'s, 'i>,
  object: v8::Local<v8::Object>,
  name: &str,
  not_sequence: &'static str,
  convert: impl FnMut(
    &mut v8::PinScope<'s, 'i>,
    v8::Local<'s, v8::Value>,
  ) -> Result<T, OpError>,
) -> Result<Vec<T>, OpError> {
  match yuzuko_core::dictionary_member(scope, object, name)? {
    Some(value) => {
      yuzuko_core::convert_sequence(scope, value, not_sequence, convert)
    }
    None => Ok(Vec::new()),
  }
}

/// The sequence form of a `(sequence<T> or dictionary)` union. `None` is the
/// dictionary form, which has no `@@iterator` method.
pub fn union_sequence<'s, 'i, T>(
  scope: &mut v8::PinScope<'s, 'i>,
  object: v8::Local<v8::Object>,
  not_sequence: &'static str,
  mut convert: impl FnMut(
    &mut v8::PinScope<'s, 'i>,
    v8::Local<'s, v8::Value>,
  ) -> Result<T, OpError>,
) -> Result<Option<Vec<T>>, OpError> {
  let Some(method) = yuzuko_core::iterator_method(scope, object)? else {
    return Ok(None);
  };
  let iterator = yuzuko_core::SequenceIterator::from_method(
    scope,
    object,
    method,
    not_sequence,
  )?;
  let mut items = Vec::new();
  while let Some(item) = iterator.next(scope)? {
    items.push(convert(scope, item)?);
  }
  Ok(Some(items))
}

pub trait GetIndex {
  fn get_at<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
    index: u32,
  ) -> Option<v8::Local<'s, v8::Value>>;
}

impl GetIndex for v8::Local<'_, v8::Object> {
  fn get_at<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
    index: u32,
  ) -> Option<v8::Local<'s, v8::Value>> {
    self.get_index(scope, index)
  }
}

impl GetIndex for v8::Local<'_, v8::Array> {
  fn get_at<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
    index: u32,
  ) -> Option<v8::Local<'s, v8::Value>> {
    self.get_index(scope, index)
  }
}

/// Array element. A throwing getter is returned. A hole is `undefined`.
pub fn read_index<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: impl GetIndex,
  index: u32,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let captured = {
    v8::tc_scope!(let tc, scope);
    match object.get_at(tc, index) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => Err(match tc.exception() {
        Some(thrown) => OpError::thrown(tc, thrown),
        None => OpError::type_("The provided value is not readable"),
      }),
    }
  };
  captured.map(|value| v8::Local::new(scope, value))
}

/// `[EnforceRange] unsigned long long` for an `#[op]` argument.
pub struct GpuSize64(pub u64);

impl yuzuko_core::op::FromV8 for GpuSize64 {
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    u64_value(scope, value).map(GpuSize64)
  }
}

/// `[EnforceRange] unsigned long` (`GPUSize32`).
pub struct GpuSize32(pub u32);

impl yuzuko_core::op::FromV8 for GpuSize32 {
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    u32_value(scope, value).map(GpuSize32)
  }
}

/// `[EnforceRange] unsigned long` (`GPUIndex32`).
pub struct GpuIndex32(pub u32);

impl yuzuko_core::op::FromV8 for GpuIndex32 {
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    u32_value(scope, value).map(GpuIndex32)
  }
}

/// `[EnforceRange] unsigned long` (`GPUIntegerCoordinate`).
pub struct GpuIntegerCoordinate(pub u32);

impl yuzuko_core::op::FromV8 for GpuIntegerCoordinate {
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    u32_value(scope, value).map(GpuIntegerCoordinate)
  }
}

/// `[EnforceRange] long` (`GPUSignedOffset32`).
pub struct GpuSignedOffset32(pub i32);

impl yuzuko_core::op::FromV8 for GpuSignedOffset32 {
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    let number = yuzuko_core::to_number(scope, value)?;
    yuzuko_core::enforce_range_i32(number)
      .map(GpuSignedOffset32)
      .ok_or_else(|| OpError::type_("The provided value is out of range"))
  }
}

/// Defines `name` with `[[Set]]` on a flag object built during installation.
pub fn set_u32(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: u32,
) {
  let key = v8::String::new(scope, name).unwrap();
  let number = v8::Integer::new_from_unsigned(scope, value);
  object.set(scope, key.into(), number.into());
}

pub fn flag_object(
  scope: &mut v8::PinScope,
  pairs: &[(&str, u32)],
) -> v8::Global<v8::Object> {
  let object = v8::Object::new(scope);
  for (name, value) in pairs {
    set_u32(scope, object, name, *value);
  }
  v8::Global::new(scope, object)
}

pub fn unsupported(what: &str) -> OpError {
  OpError::dom("NotSupportedError", format!("{what} is not implemented"))
}

pub fn promise_rejected(scope: &mut v8::PinScope, error: OpError) -> Js {
  let exception = exception_value(scope, error);
  promise_rejected_value(scope, exception)
}

pub fn reject(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: OpError,
) {
  let exception = exception_value(scope, error);
  resolver.reject(scope, exception);
}

pub fn promise_rejected_value(
  scope: &mut v8::PinScope,
  error: v8::Local<v8::Value>,
) -> Js {
  let resolver = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::PromiseResolver::new(scope)
  });
  resolver.reject(scope, error);
  let promise = resolver.get_promise(scope);
  Js::new(scope, promise)
}

fn exception_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  error: OpError,
) -> v8::Local<'s, v8::Value> {
  yuzuko_core::exception_value(
    scope,
    error,
    yuzuko_core::DomFallback::Type,
    yuzuko_core::StringFailure::Unwrap,
  )
}

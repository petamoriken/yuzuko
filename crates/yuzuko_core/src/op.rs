//! Conversions used by `#[op]`. Web APIs use V8's `ToString` and `ToNumber`.
//! `DOMException` is constructed from the realm's captured constructor.

use crate::host;

pub struct This(pub i32);

pub trait FromV8: Sized {
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError>;
}

pub trait ToV8 {
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue);
}

pub trait OpException {
  fn throw(self, scope: &mut v8::PinScope);
}

#[derive(Debug)]
pub enum OpError {
  Type(String),
  Range(String),
  Dom {
    name: String,
    message: String,
  },
  /// An already-built exception, such as `AbortSignal.reason`.
  Thrown(Box<v8::Global<v8::Value>>),
}

impl OpError {
  #[inline]
  pub fn type_(message: impl Into<String>) -> Self {
    Self::Type(message.into())
  }

  #[inline]
  pub fn range(message: impl Into<String>) -> Self {
    Self::Range(message.into())
  }

  #[inline]
  pub fn dom(name: impl Into<String>, message: impl Into<String>) -> Self {
    Self::Dom {
      name: name.into(),
      message: message.into(),
    }
  }

  #[inline]
  pub fn thrown(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> Self {
    Self::Thrown(Box::new(v8::Global::new(scope, value)))
  }
}

impl OpException for OpError {
  #[inline]
  fn throw(self, scope: &mut v8::PinScope) {
    if keep_terminating(scope) {
      return;
    }
    match self {
      Self::Type(message) => throw_builtin(scope, message, false),
      Self::Range(message) => throw_builtin(scope, message, true),
      Self::Dom { name, message } => throw_dom(scope, &name, &message),
      Self::Thrown(value) => {
        let value = v8::Local::new(scope, *value);
        scope.throw_exception(value);
      }
    }
  }
}

#[inline]
pub fn this_id(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<i32, OpError> {
  let Some(field) = object.get_internal_field(scope, 0) else {
    return Err(OpError::type_("illegal invocation"));
  };
  let Ok(external) = v8::Local::<v8::External>::try_from(field) else {
    return Err(OpError::type_("illegal invocation"));
  };
  Ok(external.value() as isize as i32)
}

/// The exception a `TryCatch` holds, or `undefined` when there is none.
#[inline]
pub fn caught_exception(
  scope: &mut v8::PinnedRef<v8::TryCatch<v8::HandleScope>>,
) -> v8::Global<v8::Value> {
  let exception = scope
    .exception()
    .unwrap_or_else(|| v8::undefined(scope).into());
  v8::Global::new(scope, exception)
}

/// `caught_exception`'s value as the error of an `#[op]`.
#[inline]
pub fn rethrow_exception(
  scope: &mut v8::PinScope,
  exception: v8::Global<v8::Value>,
) -> OpError {
  let exception = v8::Local::new(scope, exception);
  OpError::thrown(scope, exception)
}

/// `object[index]` with `[[Get]]`. An exception from a getter or a proxy
/// trap becomes `OpError::Thrown` instead of an empty handle.
pub fn get_index<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  index: u32,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let captured = {
    v8::tc_scope!(let tc, scope);
    match object.get_index(tc, index) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => Err(caught_exception(tc)),
    }
  };
  match captured {
    Ok(value) => Ok(v8::Local::new(scope, value)),
    Err(exception) => Err(rethrow_exception(scope, exception)),
  }
}

impl FromV8 for String {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    let captured = {
      v8::tc_scope!(let tc, scope);
      match value.to_string(tc) {
        Some(text) => Ok(text.to_rust_string_lossy(tc)),
        None => Err(caught_exception(tc)),
      }
    };
    match captured {
      Ok(text) => Ok(text),
      Err(exception) => Err(rethrow_exception(scope, exception)),
    }
  }
}

/// A JavaScript string as WTF-16 code units. Unpaired surrogates stay.
///
/// `FromV8` applies `ToString`, the same conversion as `String`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Wtf16 {
  units: Vec<u16>,
}

impl From<&str> for Wtf16 {
  /// A Rust string has no unpaired surrogates.
  fn from(text: &str) -> Self {
    Self {
      units: text.encode_utf16().collect(),
    }
  }
}

impl Wtf16 {
  #[inline]
  pub fn as_units(&self) -> &[u16] {
    &self.units
  }

  /// One scalar at `index`, or U+FFFD for an unpaired surrogate. The width is
  /// the number of code units consumed.
  pub fn decode_at(units: &[u16], index: usize) -> (char, usize) {
    let unit = units[index];
    if (0xD800..=0xDBFF).contains(&unit)
      && let Some(&low) = units.get(index + 1)
      && (0xDC00..=0xDFFF).contains(&low)
    {
      let value = 0x10000
        + (((u32::from(unit) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
      return (char::from_u32(value).unwrap(), 2);
    }
    if (0xDC00..=0xDFFF).contains(&unit) || (0xD800..=0xDBFF).contains(&unit) {
      return ('\u{FFFD}', 1);
    }
    (char::from_u32(u32::from(unit)).unwrap(), 1)
  }

  /// UTF-8. An unpaired surrogate becomes U+FFFD.
  pub fn to_utf8_lossy(&self) -> String {
    let mut utf8 = String::with_capacity(self.units.len());
    let mut index = 0;
    while index < self.units.len() {
      let (ch, width) = Self::decode_at(&self.units, index);
      utf8.push(ch);
      index += width;
    }
    utf8
  }

  /// Copy `text` without transcoding. The view borrows V8 heap data, so the
  /// units are copied before this returns and before another V8 call.
  pub fn from_v8_string(
    scope: &mut v8::Isolate,
    text: v8::Local<'_, v8::String>,
  ) -> Self {
    let view = v8::ValueView::new(scope, text);
    let units = match view.data() {
      v8::ValueViewData::OneByte(bytes) => {
        bytes.iter().copied().map(u16::from).collect()
      }
      v8::ValueViewData::TwoByte(units) => units.to_vec(),
    };
    Self { units }
  }
}

impl FromV8 for Wtf16 {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    let captured = {
      v8::tc_scope!(let tc, scope);
      match value.to_string(tc) {
        Some(text) => Ok(Wtf16::from_v8_string(tc, text)),
        None => Err(caught_exception(tc)),
      }
    };
    match captured {
      Ok(text) => Ok(text),
      Err(exception) => Err(rethrow_exception(scope, exception)),
    }
  }
}

impl FromV8 for f64 {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    let captured = {
      v8::tc_scope!(let tc, scope);
      match value.number_value(tc) {
        Some(number) => Ok(number),
        None => Err(caught_exception(tc)),
      }
    };
    match captured {
      Ok(number) => Ok(number),
      Err(exception) => Err(rethrow_exception(scope, exception)),
    }
  }
}

impl FromV8 for i32 {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    value
      .int32_value(scope)
      .ok_or_else(|| OpError::type_("failed to convert to an integer"))
  }
}

impl FromV8 for u32 {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    Ok(crate::js::modulo_u32(f64::from_v8(scope, value)?))
  }
}

impl FromV8 for i64 {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    // WebIDL `long long`. `ToInt32` would turn `0xffffffff` into `-1`.
    Ok(crate::js::modulo_i64(f64::from_v8(scope, value)?))
  }
}

impl FromV8 for bool {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    Ok(value.boolean_value(scope))
  }
}

impl<T: FromV8> FromV8 for Option<T> {
  #[inline]
  fn from_v8(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<Self, OpError> {
    if value.is_undefined() {
      Ok(None)
    } else {
      T::from_v8(scope, value).map(Some)
    }
  }
}

impl ToV8 for () {
  #[inline]
  fn to_v8(self, _scope: &mut v8::PinScope, _ret: &mut v8::ReturnValue) {}
}

impl ToV8 for String {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    match string_or_range_error(scope, &self) {
      Ok(value) => ret.set(value.into()),
      Err(error) => {
        scope.throw_exception(error);
      }
    }
  }
}

/// `text` as a V8 string. An `#[op]` throws `RangeError` when the string is
/// longer than V8 allows. Percent-encoding, for one, can make it that long.
pub fn v8_string<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  text: &str,
) -> Result<v8::Local<'s, v8::String>, OpError> {
  v8::String::new(scope, text)
    .ok_or_else(|| OpError::range("Invalid string length"))
}

/// `text` as a V8 string, or the `RangeError` V8 throws for a string longer
/// than its limit. A body or URL can decode past that limit.
pub fn string_or_range_error<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  text: &str,
) -> Result<v8::Local<'s, v8::String>, v8::Local<'s, v8::Value>> {
  if let Some(value) = v8::String::new(scope, text) {
    return Ok(value);
  }
  let message = v8::String::new(scope, "Invalid string length")
    .unwrap_or_else(|| v8::String::empty(scope));
  Err(v8::Exception::range_error(scope, message))
}

impl ToV8 for &'static str {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    if let Some(value) = v8::String::new(scope, self) {
      ret.set(value.into());
    }
  }
}

impl ToV8 for f64 {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    ret.set(v8::Number::new(scope, self).into());
  }
}

impl ToV8 for i32 {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    ret.set(v8::Integer::new(scope, self).into());
  }
}

impl ToV8 for u32 {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    ret.set(v8::Number::new(scope, f64::from(self)).into());
  }
}

impl ToV8 for bool {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    ret.set(v8::Boolean::new(scope, self).into());
  }
}

/// Owned bytes returned to JavaScript as a `Uint8Array`.
pub struct Bytes(pub Vec<u8>);

impl ToV8 for Bytes {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    if let Some(view) = crate::js::uint8_array(scope, self.0) {
      ret.set(view.into());
    }
  }
}

impl<T: ToV8> ToV8 for Option<T> {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    match self {
      Some(value) => value.to_v8(scope, ret),
      None => ret.set(v8::null(scope).into()),
    }
  }
}

impl ToV8 for Vec<String> {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    let array = v8::Array::new(scope, self.len() as i32);
    for (index, item) in self.iter().enumerate() {
      if let Some(text) = v8::String::new(scope, item) {
        crate::js::define_element(
          scope,
          array.into(),
          index as u32,
          text.into(),
        );
      }
    }
    ret.set(array.into());
  }
}

/// A cppgc instance created with the class's cached template.
///
/// Wrapping runs the class `#[construct_hook]`, the same hook `new` runs.
/// Factory methods return `New<T>`, so they store the JavaScript object too.
pub struct New<T>(pub T);

/// Post-wrap initialization for an `#[op]` class.
///
/// The class macro implements this. A class with no `#[construct_hook]`
/// returns `true`. A hook that throws returns `false` and leaves the
/// exception pending.
pub trait AfterWrap: v8::cppgc::GarbageCollected + 'static {
  fn after_wrap(
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
  ) -> bool;
}

impl<T> ToV8 for New<T>
where
  T: AfterWrap,
{
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    let object = unsafe { wrap_instance(scope, self.0) };
    if T::after_wrap(scope, object) {
      ret.set(object.into());
    }
  }
}

/// An existing JavaScript value returned from an `#[op]`.
pub struct Js(pub v8::Global<v8::Value>);

impl Js {
  #[inline]
  pub fn null(scope: &mut v8::PinScope) -> Self {
    let null: v8::Local<v8::Value> = v8::null(scope).into();
    Self(v8::Global::new(scope, null))
  }

  /// Holds `value` as the return value of an `#[op]`.
  #[inline]
  pub fn new<'v>(
    scope: &mut v8::PinScope,
    value: impl Into<v8::Local<'v, v8::Value>>,
  ) -> Self {
    Self(v8::Global::new(scope, value.into()))
  }
}

impl ToV8 for Js {
  #[inline]
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    ret.set(v8::Local::new(scope, self.0));
  }
}

/// Constructor used when an `#[op]` class has no `#[constructor]`.
pub fn illegal_constructor(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  OpException::throw(OpError::type_("Illegal constructor"), scope);
}

/// Every cppgc class shares one wrapper tag. The Rust type is stored beside
/// the value so a method can reject the wrong receiver without a unique tag.
const HOST_TAG: u16 = 1;

/// `value` starts at the same offset for every `T`, so a subclass can be
/// read through its `base` field. `#[op(inherit = Parent)]` requires
/// `#[repr(C)]` and a first field named `base`.
const HOST_VALUE_OFFSET: usize = 16;
const HOST_PAD: usize =
  HOST_VALUE_OFFSET - std::mem::size_of::<std::any::TypeId>();

#[repr(C, align(16))]
pub struct HostObject<T: v8::cppgc::GarbageCollected> {
  type_id: std::any::TypeId,
  _pad: [u8; HOST_PAD],
  pub value: T,
}

unsafe impl<T: v8::cppgc::GarbageCollected> v8::cppgc::GarbageCollected
  for HostObject<T>
{
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    self.value.trace(visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    self.value.get_name()
  }
}

#[inline]
pub fn cached_template<'s, T: 'static>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::FunctionTemplate>> {
  let id = std::any::TypeId::of::<T>();
  let global = host::with(|state| state.templates.get(&id).cloned())?;
  Some(v8::Local::new(scope, global))
}

pub fn cache_template<T: 'static>(
  scope: &mut v8::PinScope,
  template: v8::Local<v8::FunctionTemplate>,
) {
  let id = std::any::TypeId::of::<T>();
  let global = v8::Global::new(scope, template);
  host::with_mut(|state| {
    state.templates.insert(id, global);
  });
}

/// Creates an instance of the cached class template and wraps `value` in it.
///
/// # Safety
///
/// `T` must be the class whose `template` was cached for this realm.
#[inline]
pub unsafe fn wrap_instance<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  value: T,
) -> v8::Local<'s, v8::Object>
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  unsafe { wrap_receiver(scope, None, value) }
}

/// Wraps `value` in a new instance of `template`.
///
/// The template is not the `#[op]` cache. Callers that share one cppgc type
/// across several interfaces stamp their own brand afterwards.
///
/// # Safety
///
/// `template` must create objects V8 can wrap, and `T` must be the cppgc type
/// stored in the wrapper.
#[inline]
pub unsafe fn wrap_with_template<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  template: v8::Local<v8::FunctionTemplate>,
  value: T,
) -> v8::Local<'s, v8::Object>
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  let object = template
    .instance_template(scope)
    .new_instance(scope)
    .expect("class instance");
  unsafe { finish_wrap(scope, object, value) }
}

/// Wraps `value` in `receiver` when that object already has internal fields.
///
/// A `class extends` call arrives with `new.target`'s object. Reusing it keeps
/// the subclass prototype. Other callers pass `None` and get a fresh instance.
///
/// # Safety
///
/// `T` must be the class whose `template` was cached for this realm.
pub unsafe fn wrap_receiver<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  receiver: Option<v8::Local<'s, v8::Object>>,
  value: T,
) -> v8::Local<'s, v8::Object>
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  let template = cached_template::<T>(scope).expect("class template");
  let object = match receiver {
    Some(object) => object,
    None => template
      .instance_template(scope)
      .new_instance(scope)
      .expect("class instance"),
  };
  unsafe { finish_wrap(scope, object, value) }
}

/// # Safety
///
/// `object` must be an instance V8 can wrap, and `T` must be the cppgc type
/// stored in the wrapper.
unsafe fn finish_wrap<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'s, v8::Object>,
  value: T,
) -> v8::Local<'s, v8::Object>
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  let heap = scope.get_cpp_heap().expect("cppgc heap");
  let member = unsafe {
    v8::cppgc::make_garbage_collected(
      heap,
      HostObject {
        type_id: std::any::TypeId::of::<T>(),
        _pad: [0; HOST_PAD],
        value,
      },
    )
  };
  unsafe {
    v8::Object::wrap::<HOST_TAG, HostObject<T>>(scope, object, &member);
  }
  // The private is the brand. JavaScript cannot read or copy it. A subclass
  // receiver is this same object, and each base is stamped so a base check
  // matches.
  stamp_brand::<T>(scope, object);
  object
}

/// Records that `Derived`'s `base` field is a `Base` at `offset` bytes.
/// Parent templates register first, so a grandchild also reaches `Base`.
pub fn register_subclass<Derived: 'static, Base: 'static>(offset: usize) {
  let derived = std::any::TypeId::of::<Derived>();
  let base = std::any::TypeId::of::<Base>();
  let mut bases = subclass_bases();
  if bases.iter().any(|(found_derived, found_base, _)| {
    *found_derived == derived && *found_base == base
  }) {
    return;
  }
  let inherited: Vec<_> = bases
    .iter()
    .filter(|(found_derived, _, _)| *found_derived == base)
    .map(|(_, grand, grand_offset)| (derived, *grand, offset + grand_offset))
    .collect();
  bases.push((derived, base, offset));
  for entry in inherited {
    let seen = bases.iter().any(|(found_derived, found_base, _)| {
      *found_derived == entry.0 && *found_base == entry.1
    });
    if !seen {
      bases.push(entry);
    }
  }
  drop(bases);
  let base_key = std::any::type_name::<Base>();
  let grand: Vec<&'static str> = {
    let brands = brand_bases();
    brands
      .iter()
      .filter(|(found, _)| *found == base)
      .map(|(_, key)| *key)
      .collect()
  };
  remember_brand_base(derived, base_key);
  for key in grand {
    remember_brand_base(derived, key);
  }
}

/// Borrows the wrapped value, or the `base` field when `object` is a subclass.
///
/// The reference stays valid while `object` is on the stack and no garbage
/// collection moves the allocation.
pub struct HostRef<T> {
  _member: v8::cppgc::UnsafePtr<HostObject<Marker>>,
  ptr: *const T,
}

impl<T> HostRef<T> {
  pub fn get(&self) -> &T {
    unsafe { &*self.ptr }
  }
}

/// Same alignment as every `HostObject`, so unwrapping with this type still
/// points at the real wrapper. Only the shared `type_id` prefix is read.
#[repr(C, align(16))]
#[derive(yuzuko_macros::Collected)]
#[collected(name = "Host")]
struct Marker;

const _: () = {
  assert!(std::mem::offset_of!(HostObject<Marker>, value) == HOST_VALUE_OFFSET);
};

/// The cppgc allocation that wraps `T`, or `None` when `object` is not that
/// class.
///
/// # Safety
///
/// Keep the pointer on the stack, or move it into a `Member` or
/// `WeakMember`, before the next garbage collection.
pub unsafe fn host_gc<T>(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Option<v8::cppgc::UnsafePtr<HostObject<T>>>
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  if !object.is_api_wrapper() {
    return None;
  }
  let marker = unsafe {
    v8::Object::unwrap::<HOST_TAG, HostObject<Marker>>(scope, object)
  }?;
  let raw =
    unsafe { marker.as_ref() } as *const HostObject<Marker> as *const u8;
  let id = unsafe { raw.cast::<std::any::TypeId>().read() };
  // A subclass whose `base` field is `T` has the layout of a `T` up to the
  // end of that field, and cppgc traces the object by its own type.
  if id != std::any::TypeId::of::<T>()
    && base_offset(id, std::any::TypeId::of::<T>()) != Some(0)
  {
    return None;
  }
  unsafe { v8::Object::unwrap::<HOST_TAG, HostObject<T>>(scope, object) }
}

/// Whether `object` carries the private symbol named `key`.
///
/// `key` is `std::any::type_name` of the Rust type. The symbol comes from
/// `Private::for_api`, so JavaScript cannot forge it.
pub(crate) fn has_brand(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  key: &'static str,
) -> bool {
  let Some(name) = v8::String::new(scope, key) else {
    return false;
  };
  let unit: &v8::PinScope<'_, '_, ()> = scope;
  let private = v8::Private::for_api(unit, Some(name));
  object.has_private(scope, private) == Some(true)
}

fn stamp_brand<T: 'static>(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) {
  let id = std::any::TypeId::of::<T>();
  let mut keys = vec![std::any::type_name::<T>()];
  {
    let bases = brand_bases();
    for (derived, key) in bases.iter() {
      if *derived == id {
        keys.push(*key);
      }
    }
  }
  for key in keys {
    let Some(name) = v8::String::new(scope, key) else {
      continue;
    };
    let unit: &v8::PinScope<'_, '_, ()> = scope;
    let private = v8::Private::for_api(unit, Some(name));
    let value: v8::Local<v8::Value> = v8::undefined(scope).into();
    let _ = object.set_private(scope, private, value);
  }
}

fn remember_brand_base(derived: std::any::TypeId, base_key: &'static str) {
  let mut bases = brand_bases();
  if bases
    .iter()
    .any(|(found, key)| *found == derived && *key == base_key)
  {
    return;
  }
  bases.push((derived, base_key));
}

fn brand_bases()
-> std::sync::MutexGuard<'static, Vec<(std::any::TypeId, &'static str)>> {
  use std::sync::Mutex;
  static BRANDS: Mutex<Vec<(std::any::TypeId, &'static str)>> =
    Mutex::new(Vec::new());
  BRANDS.lock().expect("brand bases")
}

/// # Safety
///
/// `object` must be a live handle. The returned borrow lasts until `object`
/// is collected or moved.
#[inline]
pub unsafe fn host_ref<T: 'static>(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Option<HostRef<T>> {
  if !object.is_api_wrapper() {
    return None;
  }
  let member = unsafe {
    v8::Object::unwrap::<HOST_TAG, HostObject<Marker>>(scope, object)
  }?;
  let raw =
    unsafe { member.as_ref() } as *const HostObject<Marker> as *const u8;
  let id = unsafe { raw.cast::<std::any::TypeId>().read() };
  let value = unsafe { raw.add(HOST_VALUE_OFFSET) };
  let ptr = if id == std::any::TypeId::of::<T>() {
    value.cast::<T>()
  } else {
    let offset = base_offset(id, std::any::TypeId::of::<T>())?;
    unsafe { value.add(offset) }.cast::<T>()
  };
  Some(HostRef {
    _member: member,
    ptr,
  })
}

#[inline]
fn base_offset(
  derived: std::any::TypeId,
  base: std::any::TypeId,
) -> Option<usize> {
  subclass_bases()
    .iter()
    .find_map(|(found_derived, found_base, offset)| {
      (*found_derived == derived && *found_base == base).then_some(*offset)
    })
}

fn subclass_bases() -> std::sync::MutexGuard<
  'static,
  Vec<(std::any::TypeId, std::any::TypeId, usize)>,
> {
  use std::sync::Mutex;
  static BASES: Mutex<Vec<(std::any::TypeId, std::any::TypeId, usize)>> =
    Mutex::new(Vec::new());
  BASES.lock().expect("cppgc subclasses")
}

/// `TracedReference::new` wants a scope whose context parameter is `()`.
/// `PinScope` derefs to that view because the context is only a `PhantomData`.
/// The lifetime on a `Local` is the handle scope that allocated it. Callback
/// signatures erase that connection, so reattach the handle to `scope`.
#[inline]
pub fn root<'s, T>(
  scope: &v8::PinScope<'s, '_>,
  value: v8::Local<'_, T>,
) -> v8::Local<'s, T> {
  let _ = scope;
  unsafe { std::mem::transmute(value) }
}

/// Creates a handle that the host cannot do without.
///
/// `make` runs a V8 call that returns nothing while `terminate()` or
/// `Yuzuko.exit` is ending the script. A callback cannot unwind, so this
/// withdraws the termination for the call and asks for it again.
#[track_caller]
pub fn even_terminating<'s, 'i, T>(
  scope: &mut v8::PinScope<'s, 'i>,
  mut make: impl FnMut(&mut v8::PinScope<'s, 'i>) -> Option<v8::Local<'s, T>>,
) -> v8::Local<'s, T> {
  if let Some(value) = make(scope) {
    return value;
  }
  scope.cancel_terminate_execution();
  let value = make(scope);
  scope.terminate_execution();
  value.expect("V8 handle")
}

/// Why V8 returned no handle: the script is being ended.
///
/// It has no `Debug`, so a `Result` that holds it cannot be unwrapped.
pub struct Terminating;

/// A promise resolver, or `Terminating` when the caller can simply return.
#[allow(clippy::disallowed_methods)]
pub fn try_resolver<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Result<v8::Local<'s, v8::PromiseResolver>, Terminating> {
  v8::PromiseResolver::new(scope).ok_or(Terminating)
}

/// A promise resolver that the host cannot do without.
#[track_caller]
pub fn resolver<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::PromiseResolver> {
  even_terminating(scope, |scope| try_resolver(scope).ok())
}

/// A host function, or `Terminating` when the caller can simply return.
#[allow(clippy::disallowed_methods)]
pub fn try_function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
) -> Result<v8::Local<'s, v8::Function>, Terminating> {
  v8::Function::new(scope, callback).ok_or(Terminating)
}

/// A host function that the host cannot do without.
#[track_caller]
pub fn function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  callback: impl v8::MapFnTo<v8::FunctionCallback> + Copy,
) -> v8::Local<'s, v8::Function> {
  even_terminating(scope, |scope| try_function(scope, callback).ok())
}

/// The function of `builder`, or `Terminating` when the caller can simply
/// return.
#[allow(clippy::disallowed_methods)]
pub fn try_build<'s>(
  scope: &v8::PinScope<'s, '_>,
  builder: v8::FunctionBuilder<'s, v8::Function>,
) -> Result<v8::Local<'s, v8::Function>, Terminating> {
  builder.build(scope).ok_or(Terminating)
}

/// The function of a builder that the host cannot do without. `builder` runs
/// again when the first attempt is interrupted.
#[track_caller]
pub fn build<'s, 'i>(
  scope: &mut v8::PinScope<'s, 'i>,
  mut builder: impl FnMut(
    &mut v8::PinScope<'s, 'i>,
  ) -> v8::FunctionBuilder<'s, v8::Function>,
) -> v8::Local<'s, v8::Function> {
  even_terminating(scope, |scope| {
    let builder = builder(scope);
    try_build(scope, builder).ok()
  })
}

#[inline]
pub fn traced<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'_, T>,
) -> v8::TracedReference<T> {
  let value = root(scope, value);
  let unit: &v8::PinScope<'s, '_, ()> = scope;
  v8::TracedReference::new(unit, value)
}

#[inline]
pub fn traced_local<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  reference: &v8::TracedReference<T>,
) -> Option<v8::Local<'s, T>> {
  let unit: &v8::PinScope<'s, '_, ()> = scope;
  reference.get(unit)
}

/// Traces a slot that an `#[op]` method may be borrowing.
#[inline]
pub fn trace_slot<T>(
  slot: &std::cell::RefCell<Option<v8::TracedReference<T>>>,
  visitor: &mut v8::cppgc::Visitor,
) {
  if let Ok(slot) = slot.try_borrow() {
    visitor.trace(&*slot);
  }
}

/// Rejects the traced resolver when it is still alive.
pub fn reject_traced(
  scope: &mut v8::PinScope,
  reference: v8::TracedReference<v8::PromiseResolver>,
  value: v8::Local<v8::Value>,
) {
  let Some(resolver) = traced_local(scope, &reference) else {
    return;
  };
  let resolver = root(scope, resolver);
  let value = root(scope, value);
  v8::tc_scope!(let scope, scope);
  resolver.reject(scope, value);
}

/// Rejects `resolver` with a `DOMException` named `name`.
pub fn reject_dom(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  name: &str,
  message: &str,
) {
  if let Some(error) = new_dom_exception(scope, name, message) {
    let _ = resolver.reject(scope, error.into());
  }
}

/// The `prototype` object of the constructor `template` makes in this realm.
pub fn template_prototype<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  template: v8::Local<v8::FunctionTemplate>,
) -> Option<v8::Local<'s, v8::Object>> {
  let constructor = template.get_function(scope)?;
  let key = v8::String::new(scope, "prototype")?;
  let prototype = constructor.get(scope, key.into())?;
  v8::Local::<v8::Object>::try_from(prototype).ok()
}

pub fn new_dom_exception<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  message: &str,
) -> Option<v8::Local<'s, v8::Object>> {
  // A host grant denial is an Error subclass, not a DOMException. Every
  // other name still uses the captured DOMException constructor.
  if name == "NotCapable" {
    return crate::errors::new_not_capable(scope, message);
  }
  let constructor = host::with(|state| state.dom_exception.clone())?;
  let constructor = v8::Local::new(scope, constructor);
  let message = v8::String::new(scope, message)?;
  let name = v8::String::new(scope, name)?;
  constructor.new_instance(scope, &[message.into(), name.into()])
}

/// Whether the script is being ended. The failure at hand is then `terminate()`
/// or `Yuzuko.exit` itself, which a host `TryCatch` saw as an ordinary `null`.
/// Throwing it would let the script catch it and go on.
pub fn keep_terminating(scope: &mut v8::PinScope) -> bool {
  let stopping = crate::is_stopping();
  if stopping {
    scope.terminate_execution();
  }
  stopping
}

fn throw_builtin(scope: &mut v8::PinScope, message: String, range: bool) {
  let Some(message) = v8::String::new(scope, &message) else {
    return;
  };
  let error = if range {
    v8::Exception::range_error(scope, message)
  } else {
    v8::Exception::type_error(scope, message)
  };
  scope.throw_exception(error);
}

pub(crate) fn throw_dom(scope: &mut v8::PinScope, name: &str, message: &str) {
  if let Some(error) = new_dom_exception(scope, name, message) {
    scope.throw_exception(error.into());
    return;
  }
  throw_builtin(scope, format!("{name}: {message}"), false);
}

#[cfg(test)]
mod tests {
  use super::FromV8;
  use super::Wtf16;

  fn eval<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    source: &str,
  ) -> v8::Local<'s, v8::Value> {
    let source = v8::String::new(scope, source).unwrap();
    let script = v8::Script::compile(scope, source, None).unwrap();
    script.run(scope).unwrap()
  }

  #[test]
  fn wtf16_keeps_v8_code_units() {
    crate::runtime::with_runtime(
      false,
      false,
      |_| {},
      |scope| {
        let source = eval(scope, r#""\u00E9""#);
        let latin = Wtf16::from_v8(scope, source).unwrap();
        assert_eq!(latin.as_units(), &[0x00E9]);
        let source = eval(scope, r#""\u3042""#);
        let kana = Wtf16::from_v8(scope, source).unwrap();
        assert_eq!(kana.as_units(), &[0x3042]);
        let source = eval(scope, r#""\uD83D\uDE00""#);
        let pair = Wtf16::from_v8(scope, source).unwrap();
        assert_eq!(pair.as_units(), &[0xD83D, 0xDE00]);
        let source = eval(scope, r#""\uD800""#);
        let lone = Wtf16::from_v8(scope, source).unwrap();
        assert_eq!(lone.as_units(), &[0xD800]);
        let source = eval(scope, r#""A\uD800\uD83D\uDE00""#);
        let mixed = Wtf16::from_v8(scope, source).unwrap();
        assert_eq!(mixed.as_units(), &[0x41, 0xD800, 0xD83D, 0xDE00]);
        let source = eval(scope, "1");
        let number = Wtf16::from_v8(scope, source).unwrap();
        assert_eq!(number.as_units(), &[u16::from(b'1')]);
        let throwing =
          eval(scope, "({ toString() { throw new TypeError('nope'); } })");
        assert!(matches!(
          Wtf16::from_v8(scope, throwing),
          Err(super::OpError::Thrown(_))
        ));
        Ok(())
      },
    )
    .unwrap();
  }

  #[test]
  fn lossy_utf8_keeps_pairs_and_replaces_lone_surrogates() {
    let pair = Wtf16 {
      units: vec![0xD83D, 0xDE00],
    };
    assert_eq!(pair.to_utf8_lossy(), "😀");
    let lone = Wtf16 {
      units: vec![0xD800],
    };
    assert_eq!(lone.to_utf8_lossy(), "\u{FFFD}");
    assert_eq!(Wtf16::decode_at(&[0x41], 0), ('A', 1));
    assert_eq!(Wtf16::from("あ").as_units(), &[0x3042]);
  }
}

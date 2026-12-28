//! `UnsafePointer`, `UnsafePointerView`, `UnsafeFnPointer`, and
//! `UnsafeCallback`.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;

use yuzuko_macros::op;

use super::types::{
  Type, buffer_memory, pointer_address, pointer_value, read_cstring,
};
use super::{Symbol, callback, forget_function, make_function, read_signature};
use crate::op::{Js, OpError, OpException, wrap_instance};

const POINTER: &str = "The value is not a pointer.";
const NULL: &str = "The pointer must not be null.";
const OFFSET: &str = "The offset must be an integer.";
const DEFINITION: &str = "The definition must be an object.";
const CALLBACK: &str = "The callback must be a function.";
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

fn allowed() -> Result<(), OpError> {
  crate::permissions::check_ffi_any()
}

fn address_of(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<usize, OpError> {
  pointer_address(scope, value).ok_or_else(|| OpError::type_(POINTER))
}

fn non_null(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<usize, OpError> {
  match address_of(scope, value)? {
    0 => Err(OpError::type_(NULL)),
    address => Ok(address),
  }
}

/// `address` moved by an integer number of bytes. An absent offset is 0.
fn shifted(
  address: usize,
  offset: Option<v8::Local<v8::Value>>,
) -> Result<usize, OpError> {
  let Some(offset) = offset.filter(|value| !value.is_undefined()) else {
    return Ok(address);
  };
  let number = v8::Local::<v8::Number>::try_from(offset)
    .map(|number| number.value())
    .ok()
    .filter(|number| number.fract() == 0.0 && number.abs() <= MAX_SAFE_INTEGER)
    .ok_or_else(|| OpError::type_(OFFSET))?;
  Ok(address.wrapping_add_signed(number as isize))
}

fn js<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'s, v8::Value>,
) -> Js {
  Js::new(scope, value)
}

fn pointer_js(scope: &mut v8::PinScope, address: usize) -> Result<Js, OpError> {
  let value = pointer_value(scope, address)?;
  Ok(js(scope, value))
}

macro_rules! host_function {
  ($name:ident, $body:ident) => {
    fn $name(
      scope: &mut v8::PinScope,
      args: v8::FunctionCallbackArguments,
      mut ret: v8::ReturnValue,
    ) {
      match $body(scope, &args) {
        Ok(value) => ret.set(value),
        Err(error) => OpException::throw(error, scope),
      }
    }
  };
}

host_function!(create, create_op);
host_function!(equals, equals_op);
host_function!(of, of_op);
host_function!(offset, offset_op);
host_function!(value, value_op);

fn create_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  allowed()?;
  let address = v8::Local::<v8::BigInt>::try_from(args.get(0))
    .ok()
    .and_then(|bigint| {
      let (bits, lossless) = bigint.u64_value();
      lossless.then_some(bits)
    })
    .and_then(|bits| usize::try_from(bits).ok())
    .ok_or_else(|| {
      OpError::type_("The value must be a non-negative bigint address.")
    })?;
  pointer_value(scope, address)
}

fn equals_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let left = address_of(scope, args.get(0))?;
  let right = address_of(scope, args.get(1))?;
  Ok(v8::Boolean::new(scope, left == right).into())
}

fn of_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  allowed()?;
  let value = args.get(0);
  if let Ok(object) = v8::Local::<v8::Object>::try_from(value) {
    // Safety: the borrow ends with this block.
    let found = unsafe { crate::op::host_ref::<UnsafeCallback>(scope, object) };
    if let Some(found) = found {
      let pointer = found.get().pointer.get(scope);
      return pointer.ok_or_else(|| OpError::type_(POINTER));
    }
  }
  let (address, _, _store) = buffer_memory(scope, value)?;
  pointer_value(scope, address)
}

fn offset_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  allowed()?;
  let address = non_null(scope, args.get(0))?;
  let address = shifted(address, Some(args.get(1)))?;
  pointer_value(scope, address)
}

fn value_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  allowed()?;
  let address = address_of(scope, args.get(0))?;
  Ok(v8::BigInt::new_from_u64(scope, address as u64).into())
}

#[derive(yuzuko_macros::Collected)]
pub struct UnsafePointerView {
  #[trace(skip)]
  address: usize,
  pointer: v8::TracedReference<v8::Value>,
}

/// Reads a `T` at `address`, which need not be aligned.
fn read<T: Copy>(address: usize) -> T {
  // Safety: an invalid address may fault; that is the FFI contract.
  unsafe { std::ptr::read_unaligned(address as *const T) }
}

impl UnsafePointerView {
  fn at<T: Copy>(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<T, OpError> {
    Ok(read::<T>(shifted(self.address, offset)?))
  }
}

fn cstring(address: usize) -> Result<String, OpError> {
  match read_cstring(address) {
    Ok(text) => Ok(text.unwrap_or_default()),
    Err(()) => Err(OpError::range(super::types::CSTRING)),
  }
}

/// An `ArrayBuffer` over foreign memory. Nothing is copied or freed.
fn alias(
  scope: &mut v8::PinScope,
  address: usize,
  length: Option<v8::Local<v8::Value>>,
) -> Result<Js, OpError> {
  unsafe extern "C" fn keep(_: *mut c_void, _: usize, _: *mut c_void) {}
  let length = length
    .and_then(|value| v8::Local::<v8::Number>::try_from(value).ok())
    .map(|number| number.value())
    .filter(|number| {
      number.fract() == 0.0 && (0.0..=f64::from(i32::MAX)).contains(number)
    })
    .ok_or_else(|| {
      OpError::type_("The length must be a non-negative integer.")
    })? as usize;
  let buffer = if length == 0 {
    v8::ArrayBuffer::new(scope, 0)
  } else {
    // Safety: the caller states that `length` bytes are at `address`.
    let store = unsafe {
      v8::ArrayBuffer::new_backing_store_from_ptr(
        address as *mut c_void,
        length,
        keep,
        std::ptr::null_mut(),
      )
    };
    v8::ArrayBuffer::with_backing_store(scope, &store.make_shared())
  };
  Ok(js(scope, buffer.into()))
}

fn copy_to(
  scope: &mut v8::PinScope,
  address: usize,
  destination: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let (target, length, _store) = buffer_memory(scope, destination)?;
  // Safety: the destination holds `length` bytes. The two may overlap.
  unsafe {
    std::ptr::copy(address as *const u8, target as *mut u8, length);
  }
  Ok(())
}

#[op(name = "UnsafePointerView", inspect = ["pointer"])]
impl UnsafePointerView {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    pointer: v8::Local<v8::Value>,
  ) -> Result<UnsafePointerView, OpError> {
    allowed()?;
    let address = non_null(scope, pointer)?;
    Ok(UnsafePointerView {
      address,
      pointer: v8::TracedReference::new(scope, pointer),
    })
  }

  #[getter]
  fn pointer(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let pointer = crate::op::traced_local(scope, &self.pointer)
      .ok_or_else(|| OpError::type_(POINTER))?;
    Ok(js(scope, pointer))
  }

  #[rename("getBool")]
  fn get_bool(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<bool, OpError> {
    Ok(self.at::<u8>(offset)? != 0)
  }

  #[rename("getUint8")]
  fn get_uint8(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<u32, OpError> {
    Ok(u32::from(self.at::<u8>(offset)?))
  }

  #[rename("getInt8")]
  fn get_int8(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<i32, OpError> {
    Ok(i32::from(self.at::<i8>(offset)?))
  }

  #[rename("getUint16")]
  fn get_uint16(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<u32, OpError> {
    Ok(u32::from(self.at::<u16>(offset)?))
  }

  #[rename("getInt16")]
  fn get_int16(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<i32, OpError> {
    Ok(i32::from(self.at::<i16>(offset)?))
  }

  #[rename("getUint32")]
  fn get_uint32(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<u32, OpError> {
    self.at::<u32>(offset)
  }

  #[rename("getInt32")]
  fn get_int32(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<i32, OpError> {
    self.at::<i32>(offset)
  }

  #[rename("getBigUint64")]
  fn get_big_uint64(
    &self,
    scope: &mut v8::PinScope,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    let value = v8::BigInt::new_from_u64(scope, self.at::<u64>(offset)?);
    Ok(js(scope, value.into()))
  }

  #[rename("getBigInt64")]
  fn get_big_int64(
    &self,
    scope: &mut v8::PinScope,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    let value = v8::BigInt::new_from_i64(scope, self.at::<i64>(offset)?);
    Ok(js(scope, value.into()))
  }

  #[rename("getFloat32")]
  fn get_float32(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<f64, OpError> {
    Ok(f64::from(self.at::<f32>(offset)?))
  }

  #[rename("getFloat64")]
  fn get_float64(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<f64, OpError> {
    self.at::<f64>(offset)
  }

  #[rename("getPointer")]
  fn get_pointer(
    &self,
    scope: &mut v8::PinScope,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    pointer_js(scope, self.at::<usize>(offset)?)
  }

  #[rename("getCString")]
  fn get_cstring(
    &self,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<String, OpError> {
    cstring(shifted(self.address, offset)?)
  }

  #[rename("getArrayBuffer")]
  fn get_array_buffer(
    &self,
    scope: &mut v8::PinScope,
    byte_length: Option<v8::Local<v8::Value>>,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    alias(scope, shifted(self.address, offset)?, byte_length)
  }

  #[rename("copyInto")]
  fn copy_into(
    &self,
    scope: &mut v8::PinScope,
    destination: v8::Local<v8::Value>,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    copy_to(scope, shifted(self.address, offset)?, destination)
  }

  #[static_method]
  #[rename("getCString")]
  fn cstring_of(
    scope: &mut v8::PinScope,
    pointer: v8::Local<v8::Value>,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<String, OpError> {
    allowed()?;
    let address = non_null(scope, pointer)?;
    cstring(shifted(address, offset)?)
  }

  #[static_method]
  #[rename("getArrayBuffer")]
  fn array_buffer_of(
    scope: &mut v8::PinScope,
    pointer: v8::Local<v8::Value>,
    byte_length: Option<v8::Local<v8::Value>>,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    allowed()?;
    let address = non_null(scope, pointer)?;
    alias(scope, shifted(address, offset)?, byte_length)
  }

  #[static_method]
  #[rename("copyInto")]
  fn copy_from(
    scope: &mut v8::PinScope,
    pointer: v8::Local<v8::Value>,
    destination: v8::Local<v8::Value>,
    offset: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    allowed()?;
    let address = non_null(scope, pointer)?;
    copy_to(scope, shifted(address, offset)?, destination)
  }
}

#[derive(yuzuko_macros::Collected)]
pub struct UnsafeFnPointer {
  pointer: v8::TracedReference<v8::Value>,
  definition: v8::TracedReference<v8::Value>,
  call: RefCell<Option<v8::TracedReference<v8::Function>>>,
  /// The number `call` carries, 0 until it is made.
  #[trace(skip)]
  id: Cell<u64>,
}

impl Drop for UnsafeFnPointer {
  fn drop(&mut self) {
    forget_function(self.id.get());
  }
}

fn definition_of<'s>(
  value: v8::Local<'s, v8::Value>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(DEFINITION))
}

#[op(name = "UnsafeFnPointer", inspect = ["pointer", "definition"])]
impl UnsafeFnPointer {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    pointer: v8::Local<v8::Value>,
    definition: v8::Local<v8::Value>,
  ) -> Result<UnsafeFnPointer, OpError> {
    allowed()?;
    non_null(scope, pointer)?;
    read_signature(scope, definition_of(definition)?)?;
    Ok(UnsafeFnPointer {
      pointer: v8::TracedReference::new(scope, pointer),
      definition: v8::TracedReference::new(scope, definition),
      call: RefCell::new(None),
      id: Cell::new(0),
    })
  }

  #[getter]
  fn pointer(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let pointer = crate::op::traced_local(scope, &self.pointer)
      .ok_or_else(|| OpError::type_(POINTER))?;
    Ok(js(scope, pointer))
  }

  #[getter]
  fn definition(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let definition = crate::op::traced_local(scope, &self.definition)
      .ok_or_else(|| OpError::type_(DEFINITION))?;
    Ok(js(scope, definition))
  }

  /// The function. It keeps this object alive.
  #[getter]
  fn call(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
  ) -> Result<Js, OpError> {
    let made = self
      .call
      .borrow()
      .as_ref()
      .and_then(|call| crate::op::traced_local(scope, call));
    if let Some(call) = made {
      return Ok(js(scope, call.into()));
    }
    let pointer = crate::op::traced_local(scope, &self.pointer)
      .ok_or_else(|| OpError::type_(POINTER))?;
    let address = non_null(scope, pointer)?;
    let definition = crate::op::traced_local(scope, &self.definition)
      .ok_or_else(|| OpError::type_(DEFINITION))?;
    let definition = definition_of(definition)?;
    let signature = read_signature(scope, definition)?;
    let nonblocking = super::member(scope, definition, "nonblocking")?
      .is_some_and(|value| value.is_true());
    let (id, function) = make_function(
      scope,
      "call",
      Symbol {
        address,
        signature,
        nonblocking,
        library: None,
      },
    )?;
    self.id.set(id);
    let owner = v8::String::new(scope, "yuzuko.ffi.owner")
      .map(|name| v8::Private::for_api(scope, Some(name)))
      .ok_or_else(|| OpError::type_(DEFINITION))?;
    function.set_private(scope, owner, this.into());
    *self.call.borrow_mut() = Some(v8::TracedReference::new(scope, function));
    Ok(js(scope, function.into()))
  }
}

#[derive(yuzuko_macros::Collected)]
pub struct UnsafeCallback {
  #[trace(skip)]
  id: u64,
  pointer: v8::TracedReference<v8::Value>,
  definition: v8::TracedReference<v8::Value>,
  /// Calls of `ref` not yet matched by `unref`.
  #[trace(skip)]
  references: Cell<u32>,
}

impl UnsafeCallback {
  fn create(
    scope: &mut v8::PinScope,
    definition: v8::Local<v8::Value>,
    function: v8::Local<v8::Value>,
  ) -> Result<UnsafeCallback, OpError> {
    allowed()?;
    let signature = read_signature(scope, definition_of(definition)?)?;
    // A string would be freed before C could read it.
    if signature.result == Type::CString {
      return Err(OpError::type_(super::types::UNSUPPORTED));
    }
    let function = v8::Local::<v8::Function>::try_from(function)
      .map_err(|_| OpError::type_(CALLBACK))?;
    let function = v8::Global::new(scope, function);
    let (id, address) = callback::open(signature, function)
      .ok_or_else(|| OpError::type_("The callback could not be made."))?;
    let pointer = pointer_value(scope, address)?;
    Ok(UnsafeCallback {
      id,
      pointer: v8::TracedReference::new(scope, pointer),
      definition: v8::TracedReference::new(scope, definition),
      references: Cell::new(0),
    })
  }

  fn count(&self, references: u32) -> u32 {
    self.references.set(references);
    callback::set_referenced(self.id, references > 0);
    references
  }
}

#[op(name = "UnsafeCallback", inspect = ["pointer", "definition"])]
impl UnsafeCallback {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    definition: v8::Local<v8::Value>,
    function: v8::Local<v8::Value>,
  ) -> Result<UnsafeCallback, OpError> {
    UnsafeCallback::create(scope, definition, function)
  }

  /// A callback that keeps the event loop alive until it is closed, for C
  /// code that calls it from another thread.
  #[static_method]
  #[rename("threadSafe")]
  fn thread_safe(
    scope: &mut v8::PinScope,
    definition: v8::Local<v8::Value>,
    function: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let made = UnsafeCallback::create(scope, definition, function)?;
    made.count(1);
    // Safety: `install` cached this realm's template.
    let object = unsafe { wrap_instance(scope, made) };
    Ok(js(scope, object.into()))
  }

  #[getter]
  fn pointer(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let pointer = crate::op::traced_local(scope, &self.pointer)
      .ok_or_else(|| OpError::type_(POINTER))?;
    Ok(js(scope, pointer))
  }

  #[getter]
  fn definition(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let definition = crate::op::traced_local(scope, &self.definition)
      .ok_or_else(|| OpError::type_(DEFINITION))?;
    Ok(js(scope, definition))
  }

  /// The function, or `undefined` once closed.
  #[getter]
  fn callback(&self, scope: &mut v8::PinScope) -> Js {
    let value = match callback::function(self.id) {
      Some(function) => v8::Local::new(scope, &function).into(),
      None => v8::undefined(scope).into(),
    };
    js(scope, value)
  }

  #[rename("ref")]
  fn add_ref(&self) -> u32 {
    self.count(self.references.get().saturating_add(1))
  }

  fn unref(&self) -> u32 {
    self.count(self.references.get().saturating_sub(1))
  }

  fn close(&self) {
    self.references.set(0);
    callback::close(self.id);
  }
}

pub(super) fn install(scope: &mut v8::PinScope, yuzuko: v8::Local<v8::Object>) {
  UnsafePointerView::install(scope);
  UnsafeFnPointer::install(scope);
  UnsafeCallback::install(scope);
  for name in ["UnsafePointerView", "UnsafeFnPointer", "UnsafeCallback"] {
    crate::js::relocate_constructor(scope, name);
  }
  let pointer = v8::Object::new(scope);
  crate::js::define_function(scope, pointer, "create", 1, create);
  crate::js::define_function(scope, pointer, "equals", 2, equals);
  crate::js::define_function(scope, pointer, "of", 1, of);
  crate::js::define_function(scope, pointer, "offset", 2, offset);
  crate::js::define_function(scope, pointer, "value", 1, value);
  crate::js::set_value(scope, yuzuko, "UnsafePointer", pointer.into());
}

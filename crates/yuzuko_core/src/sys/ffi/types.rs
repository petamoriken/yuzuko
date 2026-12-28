//! The types of a foreign function, how values cross, and pointer objects.

use std::ffi::{CString, c_void};
use std::sync::Arc;

use libffi::middle::{Cif, Type as FfiType};

use crate::op::OpError;

pub(super) const UNSUPPORTED: &str = "The function type is not supported.";
const DATA: &str = "The data must be a BufferSource.";
const DETACHED: &str = "The buffer is detached.";
const TOO_LARGE: &str = "The buffer is too large.";
const STRING_TYPE: &str = "The string must be a string.";
const STRING_NUL: &str = "The string must not contain a null character.";
pub(super) const CSTRING: &str = "The result is not a C string.";
const POINTER: &str = "The value is not a pointer.";
const MAX_BUFFER: usize = 2_147_483_647;
pub(super) const MAX_CSTRING: usize = 1_048_576;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
const MAX_FIELDS: u32 = 256;
const MAX_STRUCT_DEPTH: u32 = 16;
const POINTER_BRAND: &str = "yuzuko.ffi.pointer";

/// What a parameter, a result, a static, or a struct field holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Type {
  Void,
  Bool,
  U8,
  I8,
  U16,
  I16,
  U32,
  I32,
  U64,
  I64,
  Usize,
  Isize,
  F32,
  F64,
  Pointer,
  Buffer,
  Function,
  CString,
  Struct(Arc<[Type]>),
}

impl Type {
  fn named(name: &str) -> Option<Self> {
    Some(match name {
      "void" => Self::Void,
      "bool" => Self::Bool,
      "u8" => Self::U8,
      "i8" => Self::I8,
      "u16" => Self::U16,
      "i16" => Self::I16,
      "u32" => Self::U32,
      "i32" => Self::I32,
      "u64" => Self::U64,
      "i64" => Self::I64,
      "usize" => Self::Usize,
      "isize" => Self::Isize,
      "f32" => Self::F32,
      "f64" => Self::F64,
      "pointer" => Self::Pointer,
      "buffer" => Self::Buffer,
      "function" => Self::Function,
      "cstring" => Self::CString,
      _ => return None,
    })
  }

  /// The size and alignment in C.
  pub(super) fn layout(&self) -> (usize, usize) {
    let scalar = |size| (size, size);
    match self {
      Self::Void => (0, 1),
      Self::Bool | Self::U8 | Self::I8 => scalar(1),
      Self::U16 | Self::I16 => scalar(2),
      Self::U32 | Self::I32 | Self::F32 => scalar(4),
      Self::U64 | Self::I64 | Self::F64 => scalar(8),
      Self::Usize
      | Self::Isize
      | Self::Pointer
      | Self::Buffer
      | Self::Function
      | Self::CString => scalar(size_of::<usize>()),
      Self::Struct(fields) => {
        let mut size = 0usize;
        let mut align = 1;
        for field in fields.iter() {
          let (field_size, field_align) = field.layout();
          size = size.next_multiple_of(field_align) + field_size;
          align = align.max(field_align);
        }
        (size.next_multiple_of(align), align)
      }
    }
  }

  /// Words that hold one value, at least one.
  pub(super) fn words(&self) -> usize {
    self.layout().0.div_ceil(8).max(1)
  }

  fn to_ffi(&self) -> FfiType {
    match self {
      Self::Void => FfiType::void(),
      Self::Bool | Self::U8 => FfiType::u8(),
      Self::I8 => FfiType::i8(),
      Self::U16 => FfiType::u16(),
      Self::I16 => FfiType::i16(),
      Self::U32 => FfiType::u32(),
      Self::I32 => FfiType::i32(),
      Self::U64 => FfiType::u64(),
      Self::I64 => FfiType::i64(),
      Self::Usize => FfiType::usize(),
      Self::Isize => FfiType::isize(),
      Self::F32 => FfiType::f32(),
      Self::F64 => FfiType::f64(),
      Self::Pointer | Self::Buffer | Self::Function | Self::CString => {
        FfiType::pointer()
      }
      Self::Struct(fields) => {
        FfiType::structure(fields.iter().map(Self::to_ffi))
      }
    }
  }
}

#[derive(Clone)]
pub(super) struct Signature {
  pub params: Vec<Type>,
  pub result: Type,
}

impl Signature {
  pub(super) fn cif(&self) -> Cif {
    Cif::new(self.params.iter().map(Type::to_ffi), self.result.to_ffi())
  }
}

/// Calls the function at `address`. Each of `args` holds one value of the
/// matching parameter type, and the returned words hold the result.
///
/// # Safety
///
/// `address` must be a function of `signature`.
pub(super) unsafe fn invoke(
  address: usize,
  signature: &Signature,
  args: &mut [Vec<u64>],
) -> Vec<u64> {
  let cif = signature.cif();
  let mut pointers: Vec<*mut c_void> =
    args.iter_mut().map(|arg| arg.as_mut_ptr().cast()).collect();
  // libffi widens a small integer result to a register, and may write a
  // small struct by whole registers.
  let mut result = vec![0u64; signature.result.words() + 4];
  unsafe {
    libffi::raw::ffi_call(
      cif.as_raw_ptr(),
      Some(std::mem::transmute::<usize, unsafe extern "C" fn()>(
        address,
      )),
      result.as_mut_ptr().cast(),
      pointers.as_mut_ptr(),
    );
  }
  result
}

/// Reads a type: a name, or `{ struct: [...] }`.
pub(super) fn read_type(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Type, OpError> {
  read_nested(scope, value, 0)
}

fn read_nested(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  depth: u32,
) -> Result<Type, OpError> {
  let unsupported = || OpError::type_(UNSUPPORTED);
  if value.is_string() {
    let text = crate::js::require_string_primitive(scope, value, UNSUPPORTED)?;
    return Type::named(&text).ok_or_else(unsupported);
  }
  let object =
    v8::Local::<v8::Object>::try_from(value).map_err(|_| unsupported())?;
  if depth >= MAX_STRUCT_DEPTH {
    return Err(unsupported());
  }
  let fields = crate::js::read_field(scope, object, "struct", UNSUPPORTED)?
    .and_then(|fields| v8::Local::<v8::Array>::try_from(fields).ok())
    .ok_or_else(unsupported)?;
  let length = fields.length();
  if length == 0 || length > MAX_FIELDS {
    return Err(unsupported());
  }
  let mut types = Vec::with_capacity(length as usize);
  for index in 0..length {
    let field = crate::js::array_element(scope, fields, index, UNSUPPORTED)?;
    let field = read_nested(scope, field, depth + 1)?;
    if matches!(field, Type::Void | Type::CString) {
      return Err(unsupported());
    }
    types.push(field);
  }
  Ok(Type::Struct(types.into()))
}

/// What keeps the memory of the arguments of one call alive.
#[derive(Default)]
pub(super) struct Held {
  strings: Vec<CString>,
  stores: Vec<v8::SharedRef<v8::BackingStore>>,
}

/// The words that pass `value` as `kind`. An address they hold stays valid
/// while `held` does.
pub(super) fn encode(
  scope: &mut v8::PinScope,
  kind: &Type,
  value: v8::Local<v8::Value>,
  held: &mut Held,
) -> Result<Vec<u64>, OpError> {
  let word = match kind {
    Type::Void => 0,
    Type::Bool => {
      if !value.is_boolean() {
        return Err(invalid("bool"));
      }
      u64::from(value.is_true())
    }
    Type::U8 => integer(value, 0.0, f64::from(u8::MAX), "u8")?,
    Type::I8 => integer(value, f64::from(i8::MIN), f64::from(i8::MAX), "i8")?,
    Type::U16 => integer(value, 0.0, f64::from(u16::MAX), "u16")?,
    Type::I16 => {
      integer(value, f64::from(i16::MIN), f64::from(i16::MAX), "i16")?
    }
    Type::U32 => integer(value, 0.0, f64::from(u32::MAX), "u32")?,
    Type::I32 => {
      integer(value, f64::from(i32::MIN), f64::from(i32::MAX), "i32")?
    }
    Type::U64 | Type::Usize => unsigned(value, "u64")?,
    Type::I64 | Type::Isize => signed(value, "i64")?,
    Type::F32 => u64::from((number(value, "f32")? as f32).to_bits()),
    Type::F64 => number(value, "f64")?.to_bits(),
    Type::Pointer | Type::Function => pointer_address(scope, value)
      .ok_or_else(|| OpError::type_(POINTER))?
      as u64,
    Type::Buffer => {
      if value.is_null() {
        0
      } else {
        let (address, _, store) = buffer_memory(scope, value)?;
        held.stores.extend(store);
        address as u64
      }
    }
    Type::CString => {
      if !value.is_string() {
        return Err(OpError::type_(STRING_TYPE));
      }
      let text =
        crate::js::require_string_primitive(scope, value, STRING_TYPE)?;
      let text = CString::new(text).map_err(|_| OpError::type_(STRING_NUL))?;
      let address = text.as_ptr() as usize as u64;
      held.strings.push(text);
      address
    }
    Type::Struct(_) => {
      let size = kind.layout().0;
      let (address, length, _store) = buffer_memory(scope, value)?;
      if length < size {
        return Err(OpError::type_("The buffer is smaller than the struct."));
      }
      let mut words = vec![0u64; kind.words()];
      // Safety: the buffer holds `length` bytes, and nothing has run since
      // it was measured.
      unsafe {
        std::ptr::copy_nonoverlapping(
          address as *const u8,
          words.as_mut_ptr().cast::<u8>(),
          size,
        );
      }
      return Ok(words);
    }
  };
  Ok(vec![word])
}

/// The value in `words`, which hold a `kind`.
pub(super) fn decode<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  kind: &Type,
  words: &[u64],
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let word = words.first().copied().unwrap_or(0);
  let number = |scope: &mut v8::PinScope<'s, '_>, value: f64| {
    v8::Number::new(scope, value).into()
  };
  Ok(match kind {
    Type::Void => v8::undefined(scope).into(),
    Type::Bool => v8::Boolean::new(scope, word as u8 != 0).into(),
    Type::U8 => number(scope, f64::from(word as u8)),
    Type::I8 => number(scope, f64::from(word as u8 as i8)),
    Type::U16 => number(scope, f64::from(word as u16)),
    Type::I16 => number(scope, f64::from(word as u16 as i16)),
    Type::U32 => number(scope, f64::from(word as u32)),
    Type::I32 => number(scope, f64::from(word as u32 as i32)),
    Type::F32 => number(scope, f64::from(f32::from_bits(word as u32))),
    Type::F64 => number(scope, f64::from_bits(word)),
    Type::U64 | Type::Usize => v8::BigInt::new_from_u64(scope, word).into(),
    Type::I64 | Type::Isize => {
      v8::BigInt::new_from_i64(scope, word as i64).into()
    }
    Type::Pointer | Type::Buffer | Type::Function => {
      pointer_value(scope, word as usize)?
    }
    Type::CString => match read_cstring(word as usize) {
      Ok(None) => v8::null(scope).into(),
      Ok(Some(text)) => v8::String::new(scope, &text)
        .ok_or_else(|| crate::js::thrown_error(scope, CSTRING))?
        .into(),
      Err(()) => return Err(crate::js::thrown_error(scope, CSTRING)),
    },
    Type::Struct(_) => {
      let size = kind.layout().0;
      let bytes = words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .take(size)
        .collect::<Vec<_>>();
      let store = v8::ArrayBuffer::new_backing_store_from_vec(bytes);
      let buffer =
        v8::ArrayBuffer::with_backing_store(scope, &store.make_shared());
      v8::Uint8Array::new(scope, buffer, 0, size)
        .ok_or_else(|| OpError::type_("The struct could not be copied."))?
        .into()
    }
  })
}

fn invalid(kind: &str) -> OpError {
  OpError::type_(format!("The argument is not a valid {kind} value."))
}

fn number(value: v8::Local<v8::Value>, kind: &str) -> Result<f64, OpError> {
  v8::Local::<v8::Number>::try_from(value)
    .map(|number| number.value())
    .map_err(|_| invalid(kind))
}

/// An integer number from `min` through `max`, as the bits of a register.
fn integer(
  value: v8::Local<v8::Value>,
  min: f64,
  max: f64,
  kind: &str,
) -> Result<u64, OpError> {
  let number = number(value, kind)?;
  if number.fract() != 0.0 || !(min..=max).contains(&number) {
    return Err(invalid(kind));
  }
  Ok(number as i64 as u64)
}

fn unsigned(value: v8::Local<v8::Value>, kind: &str) -> Result<u64, OpError> {
  if let Ok(bigint) = v8::Local::<v8::BigInt>::try_from(value) {
    let (bits, lossless) = bigint.u64_value();
    return if lossless {
      Ok(bits)
    } else {
      Err(invalid(kind))
    };
  }
  integer(value, 0.0, MAX_SAFE_INTEGER, kind)
}

fn signed(value: v8::Local<v8::Value>, kind: &str) -> Result<u64, OpError> {
  if let Ok(bigint) = v8::Local::<v8::BigInt>::try_from(value) {
    let (bits, lossless) = bigint.i64_value();
    return if lossless {
      Ok(bits as u64)
    } else {
      Err(invalid(kind))
    };
  }
  integer(value, -MAX_SAFE_INTEGER, MAX_SAFE_INTEGER, kind)
}

/// A non-null pointer is an object with no members, and null is `null`.
pub(super) fn pointer_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  address: usize,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  if address == 0 {
    return Ok(v8::null(scope).into());
  }
  let failed = || OpError::type_("The pointer could not be made.");
  let null = v8::null(scope).into();
  let object = v8::Object::with_prototype_and_properties(scope, null, &[], &[]);
  let key = pointer_key(scope).ok_or_else(failed)?;
  let bits = v8::BigInt::new_from_u64(scope, address as u64);
  object
    .set_private(scope, key, bits.into())
    .ok_or_else(failed)?;
  crate::js::freeze(scope, object);
  Ok(object.into())
}

/// The address of a pointer object or of `null`. `None` for anything else.
pub(super) fn pointer_address(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<usize> {
  if value.is_null() {
    return Some(0);
  }
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let key = pointer_key(scope)?;
  if !object.has_private(scope, key)? {
    return None;
  }
  let bits = object.get_private(scope, key)?;
  let bits = v8::Local::<v8::BigInt>::try_from(bits).ok()?;
  usize::try_from(bits.u64_value().0).ok()
}

fn pointer_key<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Private>> {
  let name = v8::String::new(scope, POINTER_BRAND)?;
  Some(v8::Private::for_api(scope, Some(name)))
}

type Memory = (usize, usize, Option<v8::SharedRef<v8::BackingStore>>);

/// The address and length of a `BufferSource`, and what keeps it alive.
pub(super) fn buffer_memory(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Memory, OpError> {
  let (address, length, store) = if let Ok(view) =
    v8::Local::<v8::ArrayBufferView>::try_from(value)
  {
    // Asking for the buffer moves a small typed array off the V8 heap.
    if view
      .buffer(scope)
      .is_none_or(|buffer| buffer.was_detached())
    {
      return Err(OpError::type_(DETACHED));
    }
    (
      view.data() as usize,
      view.byte_length(),
      view.get_backing_store(),
    )
  } else if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    if buffer.was_detached() {
      return Err(OpError::type_(DETACHED));
    }
    let data = buffer.data().map_or(0, |data| data.as_ptr() as usize);
    (data, buffer.byte_length(), Some(buffer.get_backing_store()))
  } else if let Ok(buffer) = v8::Local::<v8::SharedArrayBuffer>::try_from(value)
  {
    let store = buffer.get_backing_store();
    let data = store.data().map_or(0, |data| data.as_ptr() as usize);
    (data, buffer.byte_length(), Some(store))
  } else {
    return Err(OpError::type_(DATA));
  };
  if length > MAX_BUFFER {
    return Err(OpError::type_(TOO_LARGE));
  }
  if length > 0 && address == 0 {
    return Err(OpError::type_(DETACHED));
  }
  Ok((address, length, store))
}

/// Reads UTF-8 bytes at `pointer` until NUL, at most `MAX_CSTRING` bytes.
///
/// `Ok(None)` is the null pointer. `Err(())` means no NUL appeared inside
/// the cap. An invalid address may fault; that is the FFI contract. The
/// scan does not use `CStr::from_ptr`, which would read without a cap.
pub(super) fn read_cstring(pointer: usize) -> Result<Option<String>, ()> {
  if pointer == 0 {
    return Ok(None);
  }
  unsafe {
    let start = pointer as *const u8;
    let mut len = 0usize;
    while len < MAX_CSTRING {
      if *start.add(len) == 0 {
        let bytes = std::slice::from_raw_parts(start, len);
        return Ok(Some(String::from_utf8_lossy(bytes).into_owned()));
      }
      len += 1;
    }
  }
  Err(())
}

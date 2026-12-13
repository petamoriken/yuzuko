//! JavaScript buffer values: `ArrayBuffer` and `Uint8Array` construction and
//! `BufferSource` reads.

#[inline]
pub fn array_buffer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  bytes: Vec<u8>,
) -> v8::Local<'s, v8::ArrayBuffer> {
  yuzuko_core::array_buffer(scope, bytes)
}

#[inline]
pub fn uint8_array<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  bytes: Vec<u8>,
) -> v8::Local<'s, v8::Uint8Array> {
  yuzuko_core::uint8_array(scope, bytes).unwrap()
}

#[inline]
pub fn buffer_source(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<Vec<u8>>, yuzuko_core::op::OpError> {
  // Snapshot shared memory before later writes can change it.
  // A SharedArrayBuffer cannot be detached.
  if let Ok(buffer) = v8::Local::<v8::SharedArrayBuffer>::try_from(value) {
    return Ok(Some(shared_bytes(&buffer)));
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    // A detached view copies as the empty byte sequence.
    if view
      .buffer(scope)
      .is_none_or(|buffer| buffer.was_detached())
    {
      return Ok(Some(Vec::new()));
    }
    let length = view.byte_length();
    let mut bytes = Vec::with_capacity(length);
    // `copy_contents_uninit` initializes the prefix it reports.
    let written = view
      .copy_contents_uninit(bytes.spare_capacity_mut())
      .min(length);
    unsafe { bytes.set_len(written) };
    return Ok(Some(bytes));
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    if buffer.was_detached() {
      return Ok(Some(Vec::new()));
    }
    let bytes = match buffer.data() {
      Some(data) => {
        copied_bytes(data.as_ptr().cast::<u8>(), buffer.byte_length())
      }
      None => Vec::new(),
    };
    return Ok(Some(bytes));
  }
  Ok(None)
}

#[inline]
fn shared_bytes(buffer: &v8::SharedArrayBuffer) -> Vec<u8> {
  let length = buffer.byte_length();
  if length == 0 {
    return Vec::new();
  }
  let store = buffer.get_backing_store();
  let Some(data) = store.data() else {
    return Vec::new();
  };
  // The store stays alive for this copy, and `length` is its current size.
  copied_bytes(data.as_ptr().cast::<u8>(), length)
}

/// Copies `len` bytes from `src`. A null pointer or a zero length yields an
/// empty buffer. A missing store must not become an all-zero key, nonce, IV,
/// or salt.
#[inline]
fn copied_bytes(src: *const u8, len: usize) -> Vec<u8> {
  if len == 0 || src.is_null() {
    return Vec::new();
  }
  let mut bytes = Vec::with_capacity(len);
  unsafe {
    let dest = bytes.spare_capacity_mut().as_mut_ptr().cast::<u8>();
    std::ptr::copy_nonoverlapping(src, dest, len);
    bytes.set_len(len);
  }
  bytes
}

#[inline]
pub fn string_or_empty(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> String {
  yuzuko_core::rust_string_or(scope, value, "")
}

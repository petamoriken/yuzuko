//! Dictionary member, string, number, exception, and PCM view helpers.

use yuzuko_core::op::OpError;

pub fn member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  yuzuko_core::dictionary_member(scope, object, name)
}

pub fn finite_number(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<f64, OpError> {
  yuzuko_core::finite_number(scope, value, "The value is not finite")
}

pub fn dom_exception<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  message: &str,
) -> v8::Local<'s, v8::Value> {
  yuzuko_core::exception_value(
    scope,
    OpError::dom(name, message),
    yuzuko_core::DomFallback::Error,
    yuzuko_core::StringFailure::Unwrap,
  )
}

pub fn f32_array<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  samples: &[f32],
) -> v8::Local<'s, v8::Float32Array> {
  yuzuko_core::float32_array(scope, f32_to_bytes(samples)).unwrap()
}

pub fn read_f32_view(
  _scope: &mut v8::PinScope,
  view: v8::Local<v8::Float32Array>,
) -> Vec<f32> {
  bytes_to_f32(&yuzuko_core::view_bytes(view.into()))
}

pub fn f32_to_bytes(samples: &[f32]) -> Vec<u8> {
  let mut bytes = vec![0u8; samples.len() * 4];
  if samples.is_empty() {
    return bytes;
  }
  unsafe {
    std::ptr::copy_nonoverlapping(
      samples.as_ptr().cast::<u8>(),
      bytes.as_mut_ptr(),
      bytes.len(),
    );
  }
  bytes
}

pub fn write_f32_view(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::Float32Array>,
  samples: &[f32],
) {
  let count = samples.len().min(view.length());
  write_bytes(
    scope,
    view.into(),
    view.byte_offset(),
    &f32_to_bytes(&samples[..count]),
  );
}

pub fn write_u8_view(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::Uint8Array>,
  samples: &[u8],
) {
  let count = samples.len().min(view.length());
  write_bytes(scope, view.into(), view.byte_offset(), &samples[..count]);
}

fn write_bytes(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::ArrayBufferView>,
  offset: usize,
  bytes: &[u8],
) {
  if bytes.is_empty() {
    return;
  }
  let Some(buffer) = view.buffer(scope) else {
    return;
  };
  let Some(data) = buffer.data() else {
    return;
  };
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      data.as_ptr().cast::<u8>().add(offset),
      bytes.len(),
    );
  }
}

pub fn bytes_to_f32(bytes: &[u8]) -> Vec<f32> {
  let count = bytes.len() / 4;
  let mut samples = vec![0f32; count];
  if count == 0 {
    return samples;
  }
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      samples.as_mut_ptr().cast::<u8>(),
      count * 4,
    );
  }
  samples
}

const NOT_SEQUENCE: &str = "The value is not a sequence";

/// A Web IDL `sequence<float>`.
pub fn read_f32_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<f32>, OpError> {
  read_f64_sequence(scope, value)?
    .into_iter()
    .map(|number| {
      let sample = number as f32;
      // A double above the `float` range rounds to infinity.
      sample
        .is_finite()
        .then_some(sample)
        .ok_or_else(|| OpError::type_("The value is not finite"))
    })
    .collect()
}

/// A Web IDL `sequence<double>`. A `Float32Array` promotes each sample.
pub fn read_f64_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<f64>, OpError> {
  if let Ok(view) = v8::Local::<v8::Float32Array>::try_from(value) {
    let samples = read_f32_view(scope, view);
    if samples.iter().any(|sample| !sample.is_finite()) {
      return Err(OpError::type_("The value is not finite"));
    }
    return Ok(samples.into_iter().map(f64::from).collect());
  }
  read_sequence(scope, value, NOT_SEQUENCE, finite_number)
}

/// Web IDL sequence conversion. `convert` runs on each item before the next
/// one is read. `not_sequence` is the `TypeError` message.
pub fn read_sequence<'s, 'i, T>(
  scope: &mut v8::PinScope<'s, 'i>,
  value: v8::Local<v8::Value>,
  not_sequence: &'static str,
  mut convert: impl FnMut(
    &mut v8::PinScope<'s, 'i>,
    v8::Local<'s, v8::Value>,
  ) -> Result<T, OpError>,
) -> Result<Vec<T>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(not_sequence))?;
  let iterator =
    yuzuko_core::SequenceIterator::open(scope, object, not_sequence)?;
  let mut items = Vec::new();
  while let Some(item) = iterator.next(scope)? {
    items.push(convert(scope, item)?);
  }
  Ok(items)
}

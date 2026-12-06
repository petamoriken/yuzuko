//! `Yuzuko.demuxMp4`.
//!
//! Sample bytes stay in one copy of the file. An index read creates that
//! chunk and copies the sample.

use yuzuko_core::op::{OpError, OpException};

pub(crate) fn install(scope: &mut v8::PinScope) {
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "demuxMp4", 1, demux_mp4);
}

use yuzuko_core::define_function as define_fn;

fn demux_mp4(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match demux_bytes(scope, args.get(0)) {
    Ok(value) => ret.set(value.into()),
    Err(error) => OpException::throw(error, scope),
  }
}

fn demux_bytes<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'_, v8::Value>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if crate::classes::detached_buffer(scope, value) {
    return Err(OpError::type_("The MP4 data is detached"));
  }
  let Some(bytes) = yuzuko_winter::buffer_source(scope, value)? else {
    return Err(OpError::type_("The MP4 data is not a BufferSource"));
  };
  // AGENTS.md: a panic on file bytes becomes InvalidStateError.
  let parsed =
    std::panic::catch_unwind(|| crate::mp4::parse(&bytes)).map_err(|_| {
      OpError::dom("InvalidStateError", "The MP4 parser panicked")
    })?;
  let movie =
    parsed.map_err(|error| OpError::dom("EncodingError", error.message()))?;
  movie_object(scope, bytes, movie).map_err(|_| {
    OpError::dom("EncodingError", "The MP4 samples could not be returned")
  })
}

fn movie_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  file: Vec<u8>,
  movie: crate::mp4::Movie,
) -> Result<v8::Local<'s, v8::Object>, ()> {
  let Some(file) = yuzuko_core::uint8_array(scope, file) else {
    return Err(());
  };
  let object = v8::Object::new(scope);
  let video = array_of(scope, movie.video, |scope, track| {
    let chunks = chunk_list(scope, file, &track.samples, false)?;
    let value = v8::Object::new(scope);
    set_text(scope, value, "codec", &track.codec)?;
    set_bytes(scope, value, "description", track.description)?;
    set_number(scope, value, "codedWidth", track.coded_width as f64);
    set_number(scope, value, "codedHeight", track.coded_height as f64);
    define_data(scope, value, "chunks", chunks);
    Ok(value)
  })?;
  let audio = array_of(scope, movie.audio, |scope, track| {
    let chunks = chunk_list(scope, file, &track.samples, true)?;
    let value = v8::Object::new(scope);
    set_text(scope, value, "codec", &track.codec)?;
    set_bytes(scope, value, "description", track.description)?;
    set_number(scope, value, "sampleRate", track.sample_rate as f64);
    set_number(scope, value, "numberOfChannels", track.channels as f64);
    define_data(scope, value, "chunks", chunks);
    Ok(value)
  })?;
  define_data(scope, object, "video", video.into());
  define_data(scope, object, "audio", audio.into());
  Ok(object)
}

fn array_of<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  items: Vec<T>,
  mut make_item: impl FnMut(
    &mut v8::PinScope<'s, '_>,
    T,
  ) -> Result<v8::Local<'s, v8::Object>, ()>,
) -> Result<v8::Local<'s, v8::Array>, ()> {
  let length = i32::try_from(items.len()).map_err(|_| ())?;
  let array = v8::Array::new(scope, length);
  for (index, item) in items.into_iter().enumerate() {
    let value = make_item(scope, item)?;
    let index = u32::try_from(index).map_err(|_| ())?;
    if yuzuko_core::define_element(scope, array.into(), index, value.into())
      != Some(true)
    {
      return Err(());
    }
  }
  Ok(array)
}

const RECORD: usize = 32;

fn chunk_list<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  file: v8::Local<'_, v8::Uint8Array>,
  samples: &[crate::mp4::Sample],
  audio: bool,
) -> Result<v8::Local<'s, v8::Value>, ()> {
  let length = i32::try_from(samples.len()).map_err(|_| ())?;
  let target = v8::Array::new(scope, length);
  let records =
    yuzuko_core::uint8_array(scope, pack_records(samples)?).ok_or(())?;
  let cache = v8::Array::new(scope, length);
  let pack = v8::Array::new(scope, 4);
  if yuzuko_core::define_element(scope, pack.into(), 0, file.into())
    != Some(true)
    || yuzuko_core::define_element(scope, pack.into(), 1, records.into())
      != Some(true)
    || yuzuko_core::define_element(scope, pack.into(), 2, cache.into())
      != Some(true)
  {
    return Err(());
  }
  let flag = v8::Boolean::new(scope, audio);
  if yuzuko_core::define_element(scope, pack.into(), 3, flag.into())
    != Some(true)
  {
    return Err(());
  }
  let data: v8::Local<v8::Value> = pack.into();
  let Some(get) = v8::Function::builder(chunk_get)
    .length(3)
    .constructor_behavior(v8::ConstructorBehavior::Throw)
    .data(data)
    .build(scope)
  else {
    return Err(());
  };
  let Some(has) = v8::Function::builder(chunk_has)
    .length(2)
    .constructor_behavior(v8::ConstructorBehavior::Throw)
    .data(data)
    .build(scope)
  else {
    return Err(());
  };
  let Some(set) = v8::Function::builder(chunk_set)
    .length(3)
    .constructor_behavior(v8::ConstructorBehavior::Throw)
    .data(data)
    .build(scope)
  else {
    return Err(());
  };
  let handler = v8::Object::new(scope);
  define_data(scope, handler, "get", get.into());
  define_data(scope, handler, "has", has.into());
  define_data(scope, handler, "set", set.into());
  let Some(proxy) = v8::Proxy::new(scope, target.into(), handler) else {
    return Err(());
  };
  Ok(proxy.into())
}

fn pack_records(samples: &[crate::mp4::Sample]) -> Result<Vec<u8>, ()> {
  let mut out = Vec::new();
  let bytes = samples.len().checked_mul(RECORD).ok_or(())?;
  out.try_reserve_exact(bytes).map_err(|_| ())?;
  for sample in samples {
    let offset = u64::try_from(sample.offset).map_err(|_| ())?;
    let size = u32::try_from(sample.size).map_err(|_| ())?;
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&u32::from(sample.key).to_le_bytes());
    out.extend_from_slice(&sample.timestamp.to_le_bytes());
    out.extend_from_slice(&sample.duration.to_le_bytes());
  }
  Ok(out)
}

struct ChunkPack<'s> {
  file: v8::Local<'s, v8::Uint8Array>,
  records: v8::Local<'s, v8::Uint8Array>,
  cache: v8::Local<'s, v8::Array>,
  audio: bool,
}

fn chunk_pack<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  data: v8::Local<'_, v8::Value>,
) -> Option<ChunkPack<'s>> {
  let pack = v8::Local::<v8::Array>::try_from(data).ok()?;
  let file =
    v8::Local::<v8::Uint8Array>::try_from(pack.get_index(scope, 0)?).ok()?;
  let records =
    v8::Local::<v8::Uint8Array>::try_from(pack.get_index(scope, 1)?).ok()?;
  let cache =
    v8::Local::<v8::Array>::try_from(pack.get_index(scope, 2)?).ok()?;
  let audio = pack.get_index(scope, 3)?.boolean_value(scope);
  Some(ChunkPack {
    file,
    records,
    cache,
    audio,
  })
}

fn chunk_get(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let key = args.get(1);
  if let Some(index) = canonical_index(scope, key)
    && let Some(pack) = chunk_pack(scope, args.data())
    && index < sample_count(&pack)
  {
    match chunk_at(scope, &pack, index) {
      Ok(value) => ret.set(value),
      Err(()) => OpException::throw(
        OpError::dom("EncodingError", "The MP4 samples could not be returned"),
        scope,
      ),
    }
    return;
  }
  let Ok(target) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return;
  };
  if let Some(value) = target.get(scope, key) {
    ret.set(value);
  }
}

fn chunk_has(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let key = args.get(1);
  if let Some(index) = canonical_index(scope, key)
    && let Some(pack) = chunk_pack(scope, args.data())
    && index < sample_count(&pack)
  {
    ret.set(v8::Boolean::new(scope, true).into());
    return;
  }
  let Ok(target) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return;
  };
  let present = target.has(scope, key).unwrap_or(false);
  ret.set(v8::Boolean::new(scope, present).into());
}

fn chunk_set(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let key = args.get(1);
  let value = args.get(2);
  if let Some(index) = canonical_index(scope, key)
    && let Some(pack) = chunk_pack(scope, args.data())
    && index < sample_count(&pack)
  {
    if yuzuko_core::define_element(scope, pack.cache.into(), index, value)
      == Some(true)
    {
      ret.set(v8::Boolean::new(scope, true).into());
    } else {
      OpException::throw(
        OpError::dom("EncodingError", "The MP4 samples could not be returned"),
        scope,
      );
    }
    return;
  }
  let Ok(target) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return;
  };
  let stored = target.set(scope, key, value).unwrap_or(false);
  ret.set(v8::Boolean::new(scope, stored).into());
}

fn sample_count(pack: &ChunkPack<'_>) -> u32 {
  (pack.records.byte_length() / RECORD) as u32
}

fn chunk_at<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  pack: &ChunkPack<'_>,
  index: u32,
) -> Result<v8::Local<'s, v8::Value>, ()> {
  let cached = pack.cache.get_index(scope, index).ok_or(())?;
  if !cached.is_undefined() {
    return Ok(cached);
  }
  let (offset, size, key, timestamp, duration) =
    record_at(scope, pack.records, index)?;
  let bytes = copy_span(scope, pack.file, offset, size)?;
  let object = if pack.audio {
    let chunk = crate::classes::EncodedAudioChunk::from_parts(
      key,
      timestamp,
      Some(duration as f64),
      bytes,
    );
    // Installed earlier in this realm, before `demuxMp4`.
    unsafe { yuzuko_core::op::wrap_instance(scope, chunk) }
  } else {
    let chunk = crate::classes::EncodedVideoChunk::from_parts(
      key,
      timestamp,
      Some(duration as f64),
      bytes,
    );
    unsafe { yuzuko_core::op::wrap_instance(scope, chunk) }
  };
  if yuzuko_core::define_element(scope, pack.cache.into(), index, object.into())
    != Some(true)
  {
    return Err(());
  }
  Ok(object.into())
}

fn record_at(
  scope: &mut v8::PinScope,
  records: v8::Local<v8::Uint8Array>,
  index: u32,
) -> Result<(usize, usize, bool, i64, i64), ()> {
  let start = (index as usize).checked_mul(RECORD).ok_or(())?;
  let bytes = copy_span(scope, records, start, RECORD)?;
  let offset = u64::from_le_bytes(bytes[0..8].try_into().map_err(|_| ())?);
  let size = u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| ())?);
  let key = u32::from_le_bytes(bytes[12..16].try_into().map_err(|_| ())?) != 0;
  let timestamp = i64::from_le_bytes(bytes[16..24].try_into().map_err(|_| ())?);
  let duration = i64::from_le_bytes(bytes[24..32].try_into().map_err(|_| ())?);
  Ok((
    usize::try_from(offset).map_err(|_| ())?,
    usize::try_from(size).map_err(|_| ())?,
    key,
    timestamp,
    duration,
  ))
}

fn copy_span(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::Uint8Array>,
  offset: usize,
  size: usize,
) -> Result<Vec<u8>, ()> {
  let view: v8::Local<v8::ArrayBufferView> = view.into();
  let Some(buffer) = view.buffer(scope) else {
    return Err(());
  };
  if buffer.was_detached() {
    return Err(());
  }
  let start = view.byte_offset().checked_add(offset).ok_or(())?;
  let end = start.checked_add(size).ok_or(())?;
  if offset.checked_add(size).ok_or(())? > view.byte_length()
    || end > buffer.byte_length()
  {
    return Err(());
  }
  if size == 0 {
    return Ok(Vec::new());
  }
  let store = buffer.get_backing_store();
  let Some(data) = store.data() else {
    return Err(());
  };
  let slice = unsafe {
    std::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(start), size)
  };
  Ok(slice.to_vec())
}

/// A canonical array index: decimal digits, no leading zero, below `2^32 - 1`.
fn canonical_index(
  scope: &mut v8::PinScope,
  key: v8::Local<v8::Value>,
) -> Option<u32> {
  if !key.is_string() {
    return None;
  }
  let text = key.to_rust_string_lossy(scope);
  let bytes = text.as_bytes();
  if bytes.is_empty() || !bytes.iter().all(|byte| byte.is_ascii_digit()) {
    return None;
  }
  if bytes.len() > 1 && bytes[0] == b'0' {
    return None;
  }
  let value: u64 = text.parse().ok()?;
  if value >= u32::MAX as u64 {
    return None;
  }
  Some(value as u32)
}

fn set_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: f64,
) {
  let number = v8::Number::new(scope, value);
  define_data(scope, object, name, number.into());
}

fn set_text(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) -> Result<(), ()> {
  let Some(text) = v8::String::new(scope, value) else {
    return Err(());
  };
  define_data(scope, object, name, text.into());
  Ok(())
}

fn set_bytes(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  bytes: Vec<u8>,
) -> Result<(), ()> {
  let Some(view) = yuzuko_core::uint8_array(scope, bytes) else {
    return Err(());
  };
  define_data(scope, object, name, view.into());
  Ok(())
}

fn define_data(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let key = v8::String::new(scope, name).unwrap();
  let _ = object.create_data_property(scope, key.into(), value);
}

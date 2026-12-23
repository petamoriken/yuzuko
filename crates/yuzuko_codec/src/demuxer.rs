//! `Yuzuko.demux` and `Yuzuko.Demuxer`.
//!
//! A buffer is copied once. A seekable Fast Start MP4, or a WebM or
//! Matroska file, stays on disk: the index is built from ranged reads, and
//! one sample is copied when `seek` or a `read` pull asks for it. Any other
//! file is copied once and then read the same way as a buffer.
//! The index is built on the job pool.
//! `getDecoderConfig` does not copy a sample. `read` returns a stream whose
//! high water mark is 0, so that copy waits for the pull.

use std::cell::Cell;
use std::io::Read;
use std::panic::AssertUnwindSafe;

use yuzuko_core::op::{
  FromV8, Js, OpError, OpException, host_ref, traced, traced_local,
};
use yuzuko_macros::op;

use crate::media::{Media, Track};
use crate::mp4::Sample;

const RECORD: usize = 32;
const COPY_FAILED: &str = "The media samples could not be returned";

pub(crate) fn install(scope: &mut v8::PinScope) {
  ensure_cursor(scope);
  Demuxer::install(scope);
  publish(scope, "Demuxer");
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  yuzuko_core::define_function(scope, yuzuko, "demux", 1, demux);
}

fn demux(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let promise = match input(scope, args.get(0)) {
    Ok(input) => demux_later(scope, input),
    Err(error) => Err(error),
  };
  let promise = match promise {
    Ok(promise) => v8::Local::new(scope, &promise.0),
    Err(error) => {
      let Some(resolver) = v8::PromiseResolver::new(scope) else {
        return OpException::throw(error, scope);
      };
      reject(scope, resolver, error);
      resolver.get_promise(scope).into()
    }
  };
  ret.set(promise);
}

/// The media of one call, taken from the argument before it returns.
enum Input {
  Bytes(Vec<u8>),
  File(yuzuko_core::DemuxSource),
}

fn input(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Input, OpError> {
  if let Some(source) = yuzuko_core::open_demux_file(scope, value)? {
    return Ok(Input::File(source));
  }
  if crate::classes::detached_buffer(scope, value) {
    return Err(OpError::type_("The media data is detached"));
  }
  let Some(bytes) = yuzuko_winter::buffer_source(scope, value)? else {
    return Err(OpError::type_("The media data is not a BufferSource"));
  };
  Ok(Input::Bytes(bytes))
}

/// The container index, made on the job pool.
struct Opened {
  media: Media,
  data: Data,
}

enum Data {
  Memory(Vec<u8>),
  File(yuzuko_core::MediaFile),
}

/// [`OpError`] without the variant that holds a V8 value, so it can cross
/// threads.
enum Fault {
  Type(String),
  Dom(String, String),
}

impl Fault {
  fn new(error: OpError) -> Self {
    match error {
      OpError::Type(message) | OpError::Range(message) => Self::Type(message),
      OpError::Dom { name, message } => Self::Dom(name, message),
      OpError::Thrown(_) => Self::Type(COPY_FAILED.to_string()),
    }
  }

  fn into_error(self) -> OpError {
    match self {
      Self::Type(message) => OpError::Type(message),
      Self::Dom(name, message) => OpError::Dom { name, message },
    }
  }
}

fn demux_later(scope: &mut v8::PinScope, input: Input) -> Result<Js, OpError> {
  yuzuko_core::offload(
    scope,
    move || open_media(input).map_err(Fault::new),
    |scope, resolver, result| {
      let built = match result {
        Ok(Ok(opened)) => build(scope, opened),
        Ok(Err(fault)) => Err(fault.into_error()),
        Err(()) => Err(copy_failed()),
      };
      match built {
        Ok(demuxer) => {
          resolver.resolve(scope, demuxer.into());
        }
        Err(error) => reject(scope, resolver, error),
      }
    },
  )
}

fn reject(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: OpError,
) {
  v8::tc_scope!(let caught, scope);
  OpException::throw(error, caught);
  if let Some(exception) = caught.exception() {
    caught.reset();
    resolver.reject(caught, exception);
  }
}

/// Reads and indexes `input`. Any thread can run it.
fn open_media(input: Input) -> Result<Opened, OpError> {
  match input {
    Input::Bytes(bytes) => open_memory(bytes),
    Input::File(yuzuko_core::DemuxSource::Sequential(mut file)) => {
      let mut bytes = Vec::new();
      file.read_to_end(&mut bytes).map_err(|_| copy_failed())?;
      open_memory(bytes)
    }
    Input::File(yuzuko_core::DemuxSource::Random(file)) => open_random(file),
  }
}

fn open_memory(bytes: Vec<u8>) -> Result<Opened, OpError> {
  if bytes.is_empty() {
    return Err(OpError::dom("EncodingError", "The media data is empty"));
  }
  let media = parse_container(&bytes)?;
  Ok(Opened {
    media,
    data: Data::Memory(bytes),
  })
}

fn open_random(file: yuzuko_core::MediaFile) -> Result<Opened, OpError> {
  if file.is_empty() {
    return Err(OpError::dom("EncodingError", "The media data is empty"));
  }
  let len = usize::try_from(file.len()).map_err(|_| copy_failed())?;
  let input = FileInput {
    file: file.clone(),
    len,
  };
  match index_random(&input)? {
    Indexed::Fallback => {
      let bytes = file.read_all().map_err(|_| copy_failed())?;
      open_memory(bytes)
    }
    Indexed::Media(media) => Ok(Opened {
      media,
      data: Data::File(file),
    }),
  }
}

fn build<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  opened: Opened,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let store = match opened.data {
    Data::Memory(bytes) => {
      let Some(bytes) = yuzuko_core::uint8_array(scope, bytes) else {
        return Err(copy_failed());
      };
      Store::Memory(traced(scope, bytes))
    }
    Data::File(file) => Store::File(file),
  };
  build_demuxer(scope, store, opened.media)
}

enum Indexed {
  Media(Media),
  Fallback,
}

fn index_random(
  input: &dyn crate::source::RangeRead,
) -> Result<Indexed, OpError> {
  let ebml = match crate::webm::looks_like_ebml(input) {
    Ok(ebml) => ebml,
    Err(crate::webm::ReadFault::Io) => return Err(copy_failed()),
    Err(crate::webm::ReadFault::Media(_)) => false,
  };
  if ebml {
    return match std::panic::catch_unwind(AssertUnwindSafe(|| {
      crate::webm::parse_input(input)
    })) {
      Ok(Ok(media)) => Ok(Indexed::Media(media)),
      Ok(Err(crate::webm::ReadFault::Io)) => Err(copy_failed()),
      Ok(Err(crate::webm::ReadFault::Media(error))) => {
        Err(OpError::dom("EncodingError", error.message()))
      }
      Err(_) => Err(OpError::dom(
        "InvalidStateError",
        "The WebM parser panicked",
      )),
    };
  }
  match std::panic::catch_unwind(AssertUnwindSafe(|| {
    crate::mp4::parse_fast_start(input)
  })) {
    Ok(Ok(crate::mp4::FastStart::Indexed(movie))) => {
      Ok(Indexed::Media(crate::media::from_movie(movie)))
    }
    Ok(Ok(crate::mp4::FastStart::Fallback)) => Ok(Indexed::Fallback),
    Ok(Err(crate::mp4::FastFault::Io)) => Err(copy_failed()),
    Ok(Err(crate::mp4::FastFault::Media(error))) => {
      Err(OpError::dom("EncodingError", error.message()))
    }
    Err(_) => Err(OpError::dom("InvalidStateError", "The MP4 parser panicked")),
  }
}

struct FileInput {
  file: yuzuko_core::MediaFile,
  len: usize,
}

impl crate::source::RangeRead for FileInput {
  fn len(&self) -> usize {
    self.len
  }

  fn copy_at(
    &self,
    at: usize,
    dst: &mut [u8],
  ) -> Result<(), crate::source::RangeError> {
    let end = at
      .checked_add(dst.len())
      .ok_or(crate::source::RangeError::Bounds)?;
    if end > self.len {
      return Err(crate::source::RangeError::Bounds);
    }
    let offset =
      u64::try_from(at).map_err(|_| crate::source::RangeError::Bounds)?;
    self
      .file
      .read_exact_at(offset, dst)
      .map_err(|_| crate::source::RangeError::Io)
  }
}

enum Failure {
  Encoding(&'static str),
  Panic(&'static str),
}

fn parse_container(bytes: &[u8]) -> Result<Media, OpError> {
  let parsed = if crate::webm::is_ebml(bytes) {
    match std::panic::catch_unwind(AssertUnwindSafe(|| {
      crate::webm::parse(bytes)
    })) {
      Ok(Ok(media)) => Ok(media),
      Ok(Err(error)) => Err(Failure::Encoding(error.message())),
      Err(_) => Err(Failure::Panic("The WebM parser panicked")),
    }
  } else {
    match std::panic::catch_unwind(AssertUnwindSafe(|| {
      crate::mp4::parse(bytes)
    })) {
      Ok(Ok(movie)) => Ok(crate::media::from_movie(movie)),
      Ok(Err(error)) => Err(Failure::Encoding(error.message())),
      Err(_) => Err(Failure::Panic("The MP4 parser panicked")),
    }
  };
  parsed.map_err(|failure| match failure {
    Failure::Encoding(message) => OpError::dom("EncodingError", message),
    Failure::Panic(message) => OpError::dom("InvalidStateError", message),
  })
}

fn build_demuxer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  file: Store,
  media: Media,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let video = track_slot(scope, media.video)?;
  let audio = track_slot(scope, media.audio)?;
  let demuxer = Demuxer { file, video, audio };
  Ok(unsafe { yuzuko_core::op::wrap_instance(scope, demuxer) })
}

fn track_slot(
  scope: &mut v8::PinScope,
  track: Option<Track>,
) -> Result<TrackSlot, OpError> {
  let Some(track) = track else {
    let Some(records) = yuzuko_core::uint8_array(scope, Vec::new()) else {
      return Err(OpError::dom("EncodingError", COPY_FAILED));
    };
    return Ok(TrackSlot::absent(scope, records));
  };
  let packed = pack_records(&track.samples).map_err(|_| copy_failed())?;
  let Some(records) = yuzuko_core::uint8_array(scope, packed) else {
    return Err(copy_failed());
  };
  Ok(TrackSlot {
    present: true,
    codec: track.codec,
    description: track.description,
    coded_width: track.coded_width,
    coded_height: track.coded_height,
    sample_rate: track.sample_rate,
    channels: track.channels,
    records: traced(scope, records),
  })
}

struct TrackSlot {
  present: bool,
  codec: String,
  description: Vec<u8>,
  coded_width: u32,
  coded_height: u32,
  sample_rate: u32,
  channels: u32,
  records: v8::TracedReference<v8::Uint8Array>,
}

impl TrackSlot {
  fn absent(
    scope: &mut v8::PinScope,
    records: v8::Local<v8::Uint8Array>,
  ) -> Self {
    Self {
      present: false,
      codec: String::new(),
      description: Vec::new(),
      coded_width: 0,
      coded_height: 0,
      sample_rate: 0,
      channels: 0,
      records: traced(scope, records),
    }
  }

  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(&self.records);
  }
}

enum Store {
  Memory(v8::TracedReference<v8::Uint8Array>),
  File(yuzuko_core::MediaFile),
}

impl Store {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    if let Self::Memory(file) = self {
      visitor.trace(file);
    }
  }
}

pub struct Demuxer {
  file: Store,
  video: TrackSlot,
  audio: TrackSlot,
}

unsafe impl v8::cppgc::GarbageCollected for Demuxer {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    self.file.trace(visitor);
    self.video.trace(visitor);
    self.audio.trace(visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"Demuxer"
  }
}

#[op]
impl Demuxer {
  #[length(1)]
  fn get_decoder_config(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let audio = media_audio(scope, args.get(0))?;
    let track = slot(self, audio);
    if !track.present {
      return Err(OpError::dom("EncodingError", missing_track(audio)));
    }
    let codec = track.codec.clone();
    let description = track.description.clone();
    let coded_width = track.coded_width;
    let coded_height = track.coded_height;
    let sample_rate = track.sample_rate;
    let channels = track.channels;
    let object = v8::Object::new(scope);
    data_text(scope, object, "codec", &codec)?;
    data_bytes(scope, object, "description", description)?;
    if audio {
      data_number(scope, object, "sampleRate", f64::from(sample_rate))?;
      data_number(scope, object, "numberOfChannels", f64::from(channels))?;
    } else {
      data_number(scope, object, "codedWidth", f64::from(coded_width))?;
      data_number(scope, object, "codedHeight", f64::from(coded_height))?;
    }
    let object: v8::Local<v8::Value> = object.into();
    Ok(Js(v8::Global::new(scope, object)))
  }

  #[length(2)]
  fn seek(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let audio = media_audio(scope, args.get(0))?;
    let time = microseconds(finite_time(scope, args.get(1))?)?;
    let track = slot(self, audio);
    if !track.present {
      return Err(OpError::dom("EncodingError", missing_track(audio)));
    }
    let Some(records) = traced_local(scope, &track.records) else {
      return Err(OpError::dom("EncodingError", COPY_FAILED));
    };
    let count = sample_count(records)?;
    if count == 0 {
      return Err(OpError::dom("EncodingError", "The track has no samples"));
    }
    let index = seek_index(scope, records, count, time, !audio)?;
    let sample = copy_sample(scope, &self.file, records, index)?;
    let chunk = wrap_chunk(scope, sample, audio)?;
    let chunk: v8::Local<v8::Value> = chunk.into();
    Ok(Js(v8::Global::new(scope, chunk)))
  }

  #[length(1)]
  fn read(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let audio = media_audio(scope, args.get(0))?;
    let start = optional_time(scope, args, 1)?;
    let end = optional_time(scope, args, 2)?;
    let track = slot(self, audio);
    if !track.present {
      return Err(OpError::dom("EncodingError", missing_track(audio)));
    }
    let Some(records) = traced_local(scope, &track.records) else {
      return Err(OpError::dom("EncodingError", COPY_FAILED));
    };
    let count = sample_count(records)?;
    let (index, end_index) =
      read_range(scope, records, count, start, end, !audio)?;
    // The cursor keeps the file alive after this demuxer is collected.
    // `highWaterMark: 0` keeps `pull` from running during construction.
    let cursor = ReadCursor {
      file: clone_store(scope, &self.file)?,
      records: traced(scope, records),
      audio,
      index: Cell::new(index),
      end: end_index,
    };
    let cursor = unsafe { yuzuko_core::op::wrap_instance(scope, cursor) };
    open_stream(scope, cursor)
  }
}

fn slot(demuxer: &Demuxer, audio: bool) -> &TrackSlot {
  if audio {
    &demuxer.audio
  } else {
    &demuxer.video
  }
}

fn clone_store(
  scope: &mut v8::PinScope,
  store: &Store,
) -> Result<Store, OpError> {
  match store {
    Store::Memory(file) => {
      let Some(file) = traced_local(scope, file) else {
        return Err(copy_failed());
      };
      Ok(Store::Memory(traced(scope, file)))
    }
    Store::File(file) => Ok(Store::File(file.clone())),
  }
}

struct ReadCursor {
  file: Store,
  records: v8::TracedReference<v8::Uint8Array>,
  audio: bool,
  index: Cell<u32>,
  end: u32,
}

unsafe impl v8::cppgc::GarbageCollected for ReadCursor {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    self.file.trace(visitor);
    visitor.trace(&self.records);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"ReadCursor"
  }
}

fn ensure_cursor(scope: &mut v8::PinScope) {
  if yuzuko_core::op::cached_template::<ReadCursor>(scope).is_some() {
    return;
  }
  let templ =
    v8::FunctionTemplate::builder(yuzuko_core::op::illegal_constructor)
      .build(scope);
  let Some(name) = v8::String::new(scope, "ReadCursor") else {
    return;
  };
  templ.set_class_name(name);
  yuzuko_core::op::cache_template::<ReadCursor>(scope, templ);
}

fn open_stream(
  scope: &mut v8::PinScope,
  cursor: v8::Local<v8::Object>,
) -> Result<Js, OpError> {
  ensure_cursor(scope);
  let Some(pull) = v8::Function::builder(on_pull)
    .data(cursor.into())
    .length(1)
    .constructor_behavior(v8::ConstructorBehavior::Throw)
    .build(scope)
  else {
    return Err(OpError::dom("EncodingError", COPY_FAILED));
  };
  let source = v8::Object::new(scope);
  data_value(scope, source, "pull", pull.into())?;
  let strategy = v8::Object::new(scope);
  let zero = v8::Number::new(scope, 0.0);
  data_value(scope, strategy, "highWaterMark", zero.into())?;
  let Some(constructor) =
    yuzuko_core::intrinsics::intrinsic_function(scope, "ReadableStream")
  else {
    return Err(OpError::dom("EncodingError", COPY_FAILED));
  };
  let source = v8::Global::new(scope, source);
  let strategy = v8::Global::new(scope, strategy);
  let constructor = v8::Global::new(scope, constructor);
  let opened = {
    v8::tc_scope!(let tc, scope);
    let constructor = v8::Local::new(tc, &constructor);
    let source = v8::Local::new(tc, &source);
    let strategy = v8::Local::new(tc, &strategy);
    match constructor.new_instance(tc, &[source.into(), strategy.into()]) {
      Some(stream) => {
        let stream: v8::Local<v8::Value> = stream.into();
        Ok(v8::Global::new(tc, stream))
      }
      None => Err(tc.exception().map(|thrown| v8::Global::new(tc, thrown))),
    }
  };
  match opened {
    Ok(stream) => Ok(Js(stream)),
    Err(Some(thrown)) => {
      Err(OpError::thrown(scope, v8::Local::new(scope, thrown)))
    }
    Err(None) => Err(OpError::dom("EncodingError", COPY_FAILED)),
  }
}

fn on_pull(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if let Err(error) = pull_sample(scope, &args) {
    OpException::throw(error, scope);
  }
}

fn pull_sample(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let Ok(cursor_object) = v8::Local::<v8::Object>::try_from(args.data()) else {
    return Err(OpError::dom("EncodingError", COPY_FAILED));
  };
  let Ok(controller) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return Err(OpError::dom("EncodingError", COPY_FAILED));
  };
  let step = {
    let Some(cursor) =
      (unsafe { host_ref::<ReadCursor>(scope, cursor_object) })
    else {
      return Err(OpError::dom("EncodingError", COPY_FAILED));
    };
    let cursor = cursor.get();
    let index = cursor.index.get();
    if index >= cursor.end {
      return call_controller(
        scope,
        "ReadableStreamDefaultController.prototype.close",
        controller,
        &[],
      );
    }
    let Some(records) = traced_local(scope, &cursor.records) else {
      return Err(OpError::dom("EncodingError", COPY_FAILED));
    };
    let sample = copy_sample(scope, &cursor.file, records, index)?;
    Prepared {
      sample,
      audio: cursor.audio,
      index,
    }
  };
  let chunk = wrap_chunk(scope, step.sample, step.audio)?;
  call_controller(
    scope,
    "ReadableStreamDefaultController.prototype.enqueue",
    controller,
    &[chunk.into()],
  )?;
  if let Some(cursor) = unsafe { host_ref::<ReadCursor>(scope, cursor_object) }
    && cursor.get().index.get() == step.index
  {
    cursor.get().index.set(step.index + 1);
  }
  Ok(())
}

struct Prepared {
  sample: SampleBytes,
  audio: bool,
  index: u32,
}

fn call_controller(
  scope: &mut v8::PinScope,
  name: &str,
  controller: v8::Local<v8::Object>,
  args: &[v8::Local<v8::Value>],
) -> Result<(), OpError> {
  let Some(function) = yuzuko_core::intrinsics::intrinsic_function(scope, name)
  else {
    return Err(OpError::dom("EncodingError", COPY_FAILED));
  };
  let function = v8::Global::new(scope, function);
  let controller = v8::Global::new(scope, controller);
  let args: Vec<v8::Global<v8::Value>> = args
    .iter()
    .map(|value| v8::Global::new(scope, *value))
    .collect();
  let called = {
    v8::tc_scope!(let tc, scope);
    let function = v8::Local::new(tc, &function);
    let this = v8::Local::new(tc, &controller);
    let args: Vec<v8::Local<v8::Value>> =
      args.iter().map(|value| v8::Local::new(tc, value)).collect();
    match function.call(tc, this.into(), &args) {
      Some(_) => Ok(()),
      None => Err(tc.exception().map(|thrown| v8::Global::new(tc, thrown))),
    }
  };
  match called {
    Ok(()) => Ok(()),
    Err(Some(thrown)) => {
      Err(OpError::thrown(scope, v8::Local::new(scope, thrown)))
    }
    Err(None) => Err(OpError::dom("EncodingError", COPY_FAILED)),
  }
}

fn read_range(
  scope: &mut v8::PinScope,
  records: v8::Local<v8::Uint8Array>,
  count: u32,
  start: Option<f64>,
  end: Option<f64>,
  video: bool,
) -> Result<(u32, u32), OpError> {
  if count == 0 {
    return Ok((0, 0));
  }
  let start = match start {
    Some(seconds) => microseconds(seconds)?,
    None => 0,
  };
  let index = seek_index(scope, records, count, start, video)?;
  let end = match end {
    Some(seconds) => {
      let end = microseconds(seconds)?;
      if end == 0 {
        count
      } else {
        lower_bound(scope, records, count, end)?.max(index)
      }
    }
    None => count,
  };
  Ok((index, end.min(count)))
}

fn seek_index(
  scope: &mut v8::PinScope,
  records: v8::Local<v8::Uint8Array>,
  count: u32,
  time: i64,
  video: bool,
) -> Result<u32, OpError> {
  let at = lower_bound(scope, records, count, time)?;
  let mut index =
    if at < count && record_at(scope, records, at)?.timestamp == time {
      at
    } else {
      at.saturating_sub(1)
    };
  if video {
    while index > 0 && !record_at(scope, records, index)?.key {
      index -= 1;
    }
  }
  Ok(index)
}

/// First sample whose timestamp is greater than or equal to `time`.
fn lower_bound(
  scope: &mut v8::PinScope,
  records: v8::Local<v8::Uint8Array>,
  count: u32,
  time: i64,
) -> Result<u32, OpError> {
  let mut lo = 0u32;
  let mut hi = count;
  while lo < hi {
    let mid = lo + (hi - lo) / 2;
    if record_at(scope, records, mid)?.timestamp < time {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  Ok(lo)
}

struct Record {
  offset: usize,
  size: usize,
  key: bool,
  timestamp: i64,
  duration: i64,
}

fn record_at(
  scope: &mut v8::PinScope,
  records: v8::Local<v8::Uint8Array>,
  index: u32,
) -> Result<Record, OpError> {
  let start = (index as usize)
    .checked_mul(RECORD)
    .ok_or_else(copy_failed)?;
  let bytes = copy_span(scope, records.into(), start, RECORD)?;
  let offset =
    u64::from_le_bytes(bytes[0..8].try_into().map_err(|_| copy_failed())?);
  let size =
    u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| copy_failed())?);
  let key =
    u32::from_le_bytes(bytes[12..16].try_into().map_err(|_| copy_failed())?)
      != 0;
  let timestamp =
    i64::from_le_bytes(bytes[16..24].try_into().map_err(|_| copy_failed())?);
  let duration =
    i64::from_le_bytes(bytes[24..32].try_into().map_err(|_| copy_failed())?);
  Ok(Record {
    offset: usize::try_from(offset).map_err(|_| copy_failed())?,
    size: usize::try_from(size).map_err(|_| copy_failed())?,
    key,
    timestamp,
    duration,
  })
}

struct SampleBytes {
  key: bool,
  timestamp: i64,
  duration: i64,
  data: Vec<u8>,
}

fn copy_sample(
  scope: &mut v8::PinScope,
  store: &Store,
  records: v8::Local<v8::Uint8Array>,
  index: u32,
) -> Result<SampleBytes, OpError> {
  let record = record_at(scope, records, index)?;
  let data = match store {
    Store::Memory(file) => {
      let Some(file) = traced_local(scope, file) else {
        return Err(copy_failed());
      };
      copy_span(scope, file.into(), record.offset, record.size)?
    }
    Store::File(file) => {
      let mut data = vec![0u8; record.size];
      if record.size > 0 {
        let offset = u64::try_from(record.offset).map_err(|_| copy_failed())?;
        file
          .read_exact_at(offset, &mut data)
          .map_err(|_| copy_failed())?;
      }
      data
    }
  };
  Ok(SampleBytes {
    key: record.key,
    timestamp: record.timestamp,
    duration: record.duration,
    data,
  })
}

fn wrap_chunk<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  sample: SampleBytes,
  audio: bool,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let duration = Some(sample.duration as f64);
  let object = if audio {
    let chunk = crate::classes::EncodedAudioChunk::from_parts(
      sample.key,
      sample.timestamp,
      duration,
      sample.data,
    );
    unsafe { yuzuko_core::op::wrap_instance(scope, chunk) }
  } else {
    let chunk = crate::classes::EncodedVideoChunk::from_parts(
      sample.key,
      sample.timestamp,
      duration,
      sample.data,
    );
    unsafe { yuzuko_core::op::wrap_instance(scope, chunk) }
  };
  Ok(object)
}

fn copy_span(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::ArrayBufferView>,
  offset: usize,
  size: usize,
) -> Result<Vec<u8>, OpError> {
  let Some(buffer) = view.buffer(scope) else {
    return Err(copy_failed());
  };
  if buffer.was_detached() {
    return Err(copy_failed());
  }
  let start = view
    .byte_offset()
    .checked_add(offset)
    .ok_or_else(copy_failed)?;
  let end = start.checked_add(size).ok_or_else(copy_failed)?;
  if offset.checked_add(size).ok_or_else(copy_failed)? > view.byte_length()
    || end > buffer.byte_length()
  {
    return Err(copy_failed());
  }
  if size == 0 {
    return Ok(Vec::new());
  }
  // The view belongs to this demuxer. The isolate is single-threaded, so the
  // store cannot be detached or resized before this copy returns.
  let store = buffer.get_backing_store();
  let Some(data) = store.data() else {
    return Err(copy_failed());
  };
  let slice = unsafe {
    std::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(start), size)
  };
  Ok(slice.to_vec())
}

fn pack_records(samples: &[Sample]) -> Result<Vec<u8>, ()> {
  let bytes = samples.len().checked_mul(RECORD).ok_or(())?;
  let mut out = Vec::new();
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

fn sample_count(records: v8::Local<v8::Uint8Array>) -> Result<u32, OpError> {
  let length = records.byte_length();
  if !length.is_multiple_of(RECORD) {
    return Err(copy_failed());
  }
  u32::try_from(length / RECORD).map_err(|_| copy_failed())
}

fn copy_failed() -> OpError {
  OpError::dom("EncodingError", COPY_FAILED)
}

fn missing_track(audio: bool) -> &'static str {
  if audio {
    "The file has no audio track"
  } else {
    "The file has no video track"
  }
}

fn media_audio(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<bool, OpError> {
  match String::from_v8(scope, value)?.as_str() {
    "video" => Ok(false),
    "audio" => Ok(true),
    _ => Err(OpError::type_("The media type is not video or audio")),
  }
}

fn optional_time(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> Result<Option<f64>, OpError> {
  if args.length() <= index {
    return Ok(None);
  }
  let value = args.get(index);
  if value.is_undefined() {
    return Ok(None);
  }
  Ok(Some(finite_time(scope, value)?))
}

fn finite_time(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<f64, OpError> {
  yuzuko_core::finite_number(scope, value, "The time is not a finite number")
}

fn microseconds(seconds: f64) -> Result<i64, OpError> {
  if seconds < 0.0 {
    return Err(OpError::range("The time is negative"));
  }
  let micros = (seconds * 1_000_000.0).round();
  if !micros.is_finite() || micros >= 9_223_372_036_854_775_808.0 {
    return Err(OpError::range("The time is out of range"));
  }
  Ok(micros as i64)
}

fn data_text(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) -> Result<(), OpError> {
  let Some(text) = v8::String::new(scope, value) else {
    return Err(copy_failed());
  };
  data_value(scope, object, name, text.into())
}

fn data_bytes(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  bytes: Vec<u8>,
) -> Result<(), OpError> {
  let Some(view) = yuzuko_core::uint8_array(scope, bytes) else {
    return Err(copy_failed());
  };
  data_value(scope, object, name, view.into())
}

fn data_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: f64,
) -> Result<(), OpError> {
  let number = v8::Number::new(scope, value);
  data_value(scope, object, name, number.into())
}

fn data_value(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(key) = v8::String::new(scope, name) else {
    return Err(copy_failed());
  };
  if object.create_data_property(scope, key.into(), value) != Some(true) {
    return Err(copy_failed());
  }
  Ok(())
}

fn publish(scope: &mut v8::PinScope, name: &str) {
  let global = scope.get_current_context().global(scope);
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let Some(constructor) = global.get(scope, key.into()) else {
    return;
  };
  let _ = global.delete(scope, key.into());
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  yuzuko.set(scope, key.into(), constructor);
}

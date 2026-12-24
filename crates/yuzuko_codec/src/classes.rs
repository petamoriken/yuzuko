//! WebCodecs classes on `globalThis`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Arc;

use yuzuko_core::op::{
  Js, New, OpError, host_ref, new_dom_exception, traced, traced_local,
  wrap_instance,
};
use yuzuko_dom::EventTarget;
use yuzuko_image::{FramePixels, Raster};
use yuzuko_macros::op;
use yuzuko_winter::{array_buffer, buffer_source};

use crate::audio::{AudioBackend, AudioCodec};
use crate::error::DecodeError;
use crate::store::ByteStore;
use crate::video::backend::{
  Acceleration, Codec, Picture, VideoBackend, VideoConfig,
};
use crate::video::layout::{
  FrameColor, FrameData, frame_from_av1, frame_from_raster, frame_from_vp9,
};
use crate::worker::Worker;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
  Unconfigured,
  Configured,
  Closed,
}

impl State {
  fn name(self) -> &'static str {
    match self {
      Self::Unconfigured => "unconfigured",
      Self::Configured => "configured",
      Self::Closed => "closed",
    }
  }
}

struct ChunkParts {
  key: bool,
  timestamp: i64,
  duration: Option<f64>,
  data: ByteStore,
}

pub struct VideoFrame {
  body: RefCell<Option<Arc<FrameData>>>,
  timestamp: Cell<f64>,
  duration: Cell<Option<f64>>,
}

unsafe impl v8::cppgc::GarbageCollected for VideoFrame {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"VideoFrame"
  }
}

impl VideoFrame {
  pub(crate) fn from_timed(
    raster: Raster,
    timestamp: f64,
    duration: Option<f64>,
  ) -> Self {
    Self::from_data(frame_from_raster(&raster), timestamp, duration)
  }

  pub(crate) fn from_data(
    data: FrameData,
    timestamp: f64,
    duration: Option<f64>,
  ) -> Self {
    Self::from_shared(Arc::new(data), timestamp, duration)
  }

  pub(crate) fn from_shared(
    data: Arc<FrameData>,
    timestamp: f64,
    duration: Option<f64>,
  ) -> Self {
    Self {
      body: RefCell::new(Some(data)),
      timestamp: Cell::new(timestamp),
      duration: Cell::new(duration),
    }
  }

  pub(crate) fn snapshot(&self) -> Option<FrameData> {
    self
      .body
      .borrow()
      .as_ref()
      .map(|data| FrameData::clone(data.as_ref()))
  }

  /// Another handle to the planes and the display raster. A transfer parks this.
  pub(crate) fn share(&self) -> Option<Arc<FrameData>> {
    self.body.borrow().clone()
  }

  pub(crate) fn timestamp_us(&self) -> f64 {
    self.timestamp.get()
  }

  pub(crate) fn duration_us(&self) -> Option<f64> {
    self.duration.get()
  }

  fn pixels(&self) -> Option<Raster> {
    let borrowed = self.body.borrow();
    let data = borrowed.as_ref()?;
    if data.rotation == 0 && !data.flip {
      return Some(data.raster.clone());
    }
    Some(
      yuzuko_image::orient_display(&data.raster, data.rotation, data.flip)
        .unwrap_or_else(|_| data.raster.clone()),
    )
  }

  fn metric(&self, read: impl FnOnce(&FrameData) -> u32) -> u32 {
    self
      .body
      .borrow()
      .as_ref()
      .map(|data| read(data))
      .unwrap_or(0)
  }

  pub(crate) fn is_closed(&self) -> bool {
    self.body.borrow().is_none()
  }

  pub(crate) fn neuter(&self) {
    *self.body.borrow_mut() = None;
  }
}

pub fn lookup_frame(
  scope: &mut v8::PinScope,
  value: v8::Global<v8::Value>,
) -> FramePixels {
  let value = v8::Local::new(scope, value);
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return FramePixels::NotFrame;
  };
  let Some(host) = (unsafe { host_ref::<VideoFrame>(scope, object) }) else {
    return FramePixels::NotFrame;
  };
  match host.get().pixels() {
    Some(raster) => FramePixels::Ready(raster),
    None => FramePixels::Closed,
  }
}

#[op]
impl VideoFrame {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    crate::video::frame::construct(scope, args)
  }

  #[getter]
  fn format(&self) -> Option<String> {
    self
      .body
      .borrow()
      .as_ref()
      .map(|data| data.format.name().to_string())
  }

  #[getter]
  fn color_space(&self, _scope: &mut v8::PinScope) -> New<VideoColorSpace> {
    let color = self.body.borrow().as_ref().map(|data| data.color.clone());
    let space = match color {
      Some(color) => VideoColorSpace::from_frame(&color),
      None => VideoColorSpace::empty(),
    };
    New(space)
  }

  #[getter]
  fn coded_width(&self) -> u32 {
    self.metric(|data| data.coded_width)
  }

  #[getter]
  fn coded_height(&self) -> u32 {
    self.metric(|data| data.coded_height)
  }

  #[getter]
  fn display_width(&self) -> u32 {
    self.metric(|data| data.display_width)
  }

  #[getter]
  fn display_height(&self) -> u32 {
    self.metric(|data| data.display_height)
  }

  #[getter]
  fn rotation(&self) -> u32 {
    self.metric(|data| u32::from(data.rotation))
  }

  #[getter]
  fn flip(&self) -> bool {
    self.body.borrow().as_ref().is_some_and(|data| data.flip)
  }

  #[getter]
  fn timestamp(&self) -> f64 {
    self.timestamp_us()
  }

  #[getter]
  fn duration(&self) -> Option<f64> {
    self.duration_us()
  }

  #[getter]
  fn visible_rect(&self, scope: &mut v8::PinScope) -> Js {
    crate::video::frame::visible_rect(scope, self)
  }

  #[getter]
  fn coded_rect(&self, scope: &mut v8::PinScope) -> Js {
    crate::video::frame::coded_rect(scope, self)
  }

  fn close(&self) {
    self.neuter();
  }

  #[rename("clone")]
  fn clone_frame(&self) -> Result<New<Self>, OpError> {
    let data = self.snapshot().ok_or_else(closed_frame)?;
    Ok(New(Self::from_data(
      data,
      self.timestamp_us(),
      self.duration_us(),
    )))
  }

  fn allocation_size(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<f64, OpError> {
    crate::video::frame::allocation_size(scope, self, args)
  }

  /// The VideoFrame Metadata Registry has no members this runtime records.
  fn metadata(&self, scope: &mut v8::PinScope) -> Js {
    let object: v8::Local<v8::Value> = v8::Object::new(scope).into();
    Js(v8::Global::new(scope, object))
  }

  #[promise]
  #[length(1)]
  fn copy_to(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    crate::video::frame::copy_to(scope, self, args)
  }
}

pub(crate) const COLOR_PRIMARIES: &[&str] =
  &["bt709", "bt470bg", "smpte170m", "bt2020", "smpte432"];
pub(crate) const COLOR_TRANSFER: &[&str] =
  &["bt709", "smpte170m", "iec61966-2-1", "linear", "pq", "hlg"];
pub(crate) const COLOR_MATRIX: &[&str] =
  &["rgb", "bt709", "bt470bg", "smpte170m", "bt2020-ncl"];

pub(crate) struct VideoColorSpace {
  primaries: Option<String>,
  transfer: Option<String>,
  matrix: Option<String>,
  full_range: Option<bool>,
}

unsafe impl v8::cppgc::GarbageCollected for VideoColorSpace {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"VideoColorSpace"
  }
}

impl VideoColorSpace {
  fn empty() -> Self {
    Self {
      primaries: None,
      transfer: None,
      matrix: None,
      full_range: None,
    }
  }

  fn from_frame(color: &FrameColor) -> Self {
    Self {
      primaries: color.primaries.clone(),
      transfer: color.transfer.clone(),
      matrix: color.matrix.clone(),
      full_range: color.full_range,
    }
  }
}

#[op]
impl VideoColorSpace {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    if args.length() == 0 || args.get(0).is_null_or_undefined() {
      return Ok(Self::empty());
    }
    let object = v8::Local::<v8::Object>::try_from(args.get(0))
      .map_err(|_| OpError::type_("VideoColorSpace init must be an object"))?;
    Ok(Self {
      primaries: color_enum(scope, object, "primaries", COLOR_PRIMARIES)?,
      transfer: color_enum(scope, object, "transfer", COLOR_TRANSFER)?,
      matrix: color_enum(scope, object, "matrix", COLOR_MATRIX)?,
      full_range: color_bool(scope, object, "fullRange")?,
    })
  }

  #[getter]
  fn primaries(&self) -> Option<String> {
    self.primaries.clone()
  }

  #[getter]
  fn transfer(&self) -> Option<String> {
    self.transfer.clone()
  }

  #[getter]
  fn matrix(&self) -> Option<String> {
    self.matrix.clone()
  }

  #[getter]
  fn full_range(&self) -> Option<bool> {
    self.full_range
  }

  #[rename("toJSON")]
  fn to_json(&self, scope: &mut v8::PinScope) -> Js {
    let object = v8::Object::new(scope);
    put_color_string(scope, object, "primaries", &self.primaries);
    put_color_string(scope, object, "transfer", &self.transfer);
    put_color_string(scope, object, "matrix", &self.matrix);
    let full_range = match self.full_range {
      Some(value) => v8::Boolean::new(scope, value).into(),
      None => v8::null(scope).into(),
    };
    let _ = object.create_data_property(
      scope,
      v8::String::new(scope, "fullRange").unwrap().into(),
      full_range,
    );
    let value: v8::Local<v8::Value> = object.into();
    Js(v8::Global::new(scope, value))
  }
}

pub(crate) fn color_enum(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  allowed: &[&str],
) -> Result<Option<String>, OpError> {
  let Some(value) = color_member(scope, object, name)? else {
    return Ok(None);
  };
  let captured = {
    v8::tc_scope!(let tc, scope);
    match value.to_string(tc) {
      Some(text) => Ok(text.to_rust_string_lossy(tc)),
      None => {
        let exception =
          tc.exception().unwrap_or_else(|| v8::undefined(tc).into());
        Err(v8::Global::new(tc, exception))
      }
    }
  };
  let text = match captured {
    Ok(text) => text,
    Err(exception) => {
      let exception = v8::Local::new(scope, exception);
      return Err(OpError::thrown(scope, exception));
    }
  };
  if allowed.iter().any(|item| *item == text) {
    Ok(Some(text))
  } else {
    Err(OpError::type_(format!("The {name} is invalid")))
  }
}

pub(crate) fn color_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<bool>, OpError> {
  let Some(value) = color_member(scope, object, name)? else {
    return Ok(None);
  };
  Ok(Some(value.boolean_value(scope)))
}

fn color_member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  let captured = {
    v8::tc_scope!(let tc, scope);
    match object.get(tc, v8::String::new(tc, name).unwrap().into()) {
      Some(value) if value.is_null() || value.is_undefined() => Ok(None),
      Some(value) => Ok(Some(v8::Global::new(tc, value))),
      None => {
        let exception =
          tc.exception().unwrap_or_else(|| v8::undefined(tc).into());
        Err(v8::Global::new(tc, exception))
      }
    }
  };
  match captured {
    Ok(Some(value)) => Ok(Some(v8::Local::new(scope, value))),
    Ok(None) => Ok(None),
    Err(exception) => {
      let exception = v8::Local::new(scope, exception);
      Err(OpError::thrown(scope, exception))
    }
  }
}

fn put_color_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &Option<String>,
) {
  let js = match value {
    Some(text) => v8::String::new(scope, text)
      .unwrap_or_else(|| v8::String::empty(scope))
      .into(),
    None => v8::null(scope).into(),
  };
  let _ = object.create_data_property(
    scope,
    v8::String::new(scope, name).unwrap().into(),
    js,
  );
}

pub struct EncodedVideoChunk {
  key: bool,
  timestamp: i64,
  duration: Option<f64>,
  data: ByteStore,
}

unsafe impl v8::cppgc::GarbageCollected for EncodedVideoChunk {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"EncodedVideoChunk"
  }
}

#[op]
impl EncodedVideoChunk {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let parts = chunk_parts(scope, args.get(0))?;
    Ok(Self {
      key: parts.key,
      timestamp: parts.timestamp,
      duration: parts.duration,
      data: parts.data,
    })
  }

  #[getter]
  #[rename("type")]
  fn chunk_type(&self) -> String {
    if self.key {
      "key".to_string()
    } else {
      "delta".to_string()
    }
  }

  #[getter]
  fn timestamp(&self) -> f64 {
    self.timestamp as f64
  }

  #[getter]
  fn duration(&self) -> Option<f64> {
    self.duration
  }

  #[getter]
  fn byte_length(&self) -> u32 {
    u32::try_from(self.data.len()).unwrap_or(u32::MAX)
  }

  #[length(1)]
  fn copy_to(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    crate::video::frame::write_bytes(scope, args.get(0), &self.data)
  }
}

impl EncodedVideoChunk {
  pub(crate) fn copy_parts(&self) -> (bool, i64, Option<f64>, Vec<u8>) {
    (
      self.key,
      self.timestamp,
      self.duration,
      self.data.as_slice().to_vec(),
    )
  }

  pub(crate) fn from_parts(
    key: bool,
    timestamp: i64,
    duration: Option<f64>,
    data: Vec<u8>,
  ) -> Self {
    Self {
      key,
      timestamp,
      duration,
      data: ByteStore::owned(data),
    }
  }
}

struct QueuedVideoChunk {
  bytes: ByteStore,
  timestamp: f64,
  duration: Option<f64>,
}

enum VideoControl {
  Decode(QueuedVideoChunk),
  Flush(u64),
}

struct FlushWait {
  id: u64,
  resolver: v8::TracedReference<v8::PromiseResolver>,
}

/// Kept when an unsupported `configure` closes the decoder. A later `flush`
/// rejects with this error. `close` and `reset` take it. A decode error does
/// not store one, so a flush after that close rejects `InvalidStateError`.
#[derive(Clone)]
struct StoredError {
  name: &'static str,
  message: String,
}

struct ScheduledPump {
  object: v8::Global<v8::Object>,
  generation: u64,
}

#[repr(C)]
pub struct VideoDecoder {
  base: EventTarget,
  state: Cell<State>,
  output: RefCell<Option<v8::TracedReference<v8::Function>>>,
  error: RefCell<Option<v8::TracedReference<v8::Function>>>,
  /// The thread that holds the codec session of this configuration.
  worker: RefCell<Option<Worker<VideoBackend>>>,
  /// Timestamp and duration of each decoded chunk whose frame has not come
  /// out yet. A hardware decoder may hold a frame until `flush`, and it
  /// outputs frames in presentation order, so each frame takes the earliest.
  pending: RefCell<Vec<(f64, Option<f64>)>>,
  queue: RefCell<VecDeque<VideoControl>>,
  queue_size: Cell<u32>,
  /// True until a key chunk has been queued for this configuration.
  key_required: Cell<bool>,
  flushes: RefCell<VecDeque<FlushWait>>,
  flush_ids: Cell<u64>,
  /// Bumps when `reset`, `close`, `configure`, or a decode error drops work
  /// that a running pump must not finish.
  generation: Cell<u64>,
  /// A microtask or a job is already going to drain the queue.
  scheduled: Cell<bool>,
  /// A call is running on the worker. The next message waits for it.
  busy: Cell<bool>,
  close_error: RefCell<Option<StoredError>>,
  /// `VideoDecoderConfig.rotation`, applied to each output frame.
  rotation: Cell<u16>,
  /// `VideoDecoderConfig.flip`, applied after `rotation`.
  flip: Cell<bool>,
}

unsafe impl v8::cppgc::GarbageCollected for VideoDecoder {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    trace_fn(&self.output, visitor);
    trace_fn(&self.error, visitor);
    if let Ok(flushes) = self.flushes.try_borrow() {
      for flush in flushes.iter() {
        visitor.trace(&flush.resolver);
      }
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"VideoDecoder"
  }
}

/// The job that finishes opening a video decoder on its worker.
type OpenVideo =
  Box<dyn FnOnce(&mut Option<VideoBackend>) -> Result<(), DecodeError> + Send>;

/// Opens the backend of `config` on the worker.
fn open_on_worker(
  open: impl FnOnce() -> Result<VideoBackend, DecodeError> + Send + 'static,
) -> OpenVideo {
  Box::new(move |backend| {
    open().map(|open| {
      *backend = Some(open);
    })
  })
}

#[cfg(not(target_os = "macos"))]
fn open_video(
  config: VideoConfig,
) -> Option<(Worker<VideoBackend>, OpenVideo)> {
  let open = open_on_worker(move || VideoBackend::open(config));
  Some((Worker::start()?, open))
}

/// A VideoToolbox session opens in the call and stays on this thread. A
/// software decoder gets a thread.
#[cfg(target_os = "macos")]
fn open_video(
  config: VideoConfig,
) -> Option<(Worker<VideoBackend>, OpenVideo)> {
  Some(match VideoBackend::open_platform(&config) {
    Ok(Some(backend)) => (Worker::inline(Some(backend)), Box::new(|_| Ok(()))),
    Ok(None) => (
      Worker::start()?,
      open_on_worker(move || VideoBackend::open_software(&config)),
    ),
    Err(error) => (Worker::inline(None), Box::new(move |_| Err(error))),
  })
}

thread_local! {
  static VIDEO_PUMPS: RefCell<VecDeque<ScheduledPump>> =
    const { RefCell::new(VecDeque::new()) };
}

#[op(inherit = EventTarget)]
impl VideoDecoder {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let (output, error) = decoder_init(scope, args.get(0))?;
    Ok(Self {
      base: EventTarget::new(),
      state: Cell::new(State::Unconfigured),
      output: RefCell::new(Some(traced(scope, output))),
      error: RefCell::new(Some(traced(scope, error))),
      worker: RefCell::new(None),
      pending: RefCell::new(Vec::new()),
      queue: RefCell::new(VecDeque::new()),
      queue_size: Cell::new(0),
      key_required: Cell::new(true),
      flushes: RefCell::new(VecDeque::new()),
      flush_ids: Cell::new(0),
      generation: Cell::new(0),
      scheduled: Cell::new(false),
      busy: Cell::new(false),
      close_error: RefCell::new(None),
      rotation: Cell::new(0),
      flip: Cell::new(false),
    })
  }

  #[getter]
  fn state(&self) -> String {
    self.state.get().name().to_string()
  }

  #[getter]
  fn decode_queue_size(&self) -> u32 {
    self.queue_size.get()
  }

  #[static_method]
  #[promise]
  #[length(1)]
  fn is_config_supported(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    match check_video(scope, args.get(0)) {
      Ok(checked) => {
        let config = video_support_object(scope, &checked);
        resolve_support(scope, checked.supported, config)
      }
      Err(error) => reject_support(scope, error),
    }
  }

  fn configure(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    config: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.ensure_open()?;
    let checked = check_video(scope, config)?;
    self.generation.set(self.generation.get().wrapping_add(1));
    self.abort_work(scope, this);
    if self.state.get() == State::Closed {
      return Err(decoder_closed());
    }
    self.close_error.borrow_mut().take();
    self.key_required.set(true);
    *self.worker.borrow_mut() = None;
    let Some(config) = video_open_config(&checked) else {
      self.reject_config(
        scope,
        "NotSupportedError",
        "The codec configuration is not supported".to_string(),
      );
      return Ok(());
    };
    let Some((worker, open)) = open_video(config) else {
      return Err(panicked());
    };
    self.rotation.set(checked.rotation);
    self.flip.set(checked.flip);
    self.state.set(State::Configured);
    // The session opens on the worker. Later calls wait behind it.
    self.busy.set(true);
    self.scheduled.set(true);
    let generation = self.generation.get();
    let object = v8::Global::new(scope, this);
    worker.call(open, move |scope, result| {
      let object = v8::Local::new(scope, &object);
      if let Some(host) = unsafe { host_ref::<VideoDecoder>(scope, object) } {
        host.get().opened(scope, object, generation, result);
      }
    });
    *self.worker.borrow_mut() = Some(worker);
    Ok(())
  }

  fn decode(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    chunk: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.ensure_configured()?;
    let (key, bytes, timestamp, duration) = video_chunk(scope, chunk)?;
    if self.key_required.get() && !key {
      return Err(OpError::dom("DataError", "A key frame is required"));
    }
    if key {
      self.key_required.set(false);
    }
    self
      .queue
      .borrow_mut()
      .push_back(VideoControl::Decode(QueuedVideoChunk {
        bytes,
        timestamp,
        duration,
      }));
    self.queue_size.set(self.queue_size.get().saturating_add(1));
    self.schedule(scope, this);
    Ok(())
  }

  #[promise]
  fn flush(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<Js, OpError> {
    if self.state.get() != State::Configured {
      return rejected_state(scope, self.state.get(), &self.close_error);
    }
    // WebCodecs sets [[key chunk required]] before the promise is returned.
    // Chunks already queued were accepted and stay queued.
    self.key_required.set(true);
    let Some(resolver) = v8::PromiseResolver::new(scope) else {
      return Err(OpError::type_("Promise is unavailable"));
    };
    let promise = resolver.get_promise(scope);
    let id = self.flush_ids.get().wrapping_add(1);
    self.flush_ids.set(id);
    self.flushes.borrow_mut().push_back(FlushWait {
      id,
      resolver: traced(scope, resolver),
    });
    self.queue.borrow_mut().push_back(VideoControl::Flush(id));
    self.schedule(scope, this);
    let promise: v8::Local<v8::Value> = promise.into();
    Ok(Js(v8::Global::new(scope, promise)))
  }

  fn reset(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.ensure_open()?;
    self.close_error.borrow_mut().take();
    self.generation.set(self.generation.get().wrapping_add(1));
    self.abort_work(scope, this);
    if self.state.get() == State::Closed {
      return Err(decoder_closed());
    }
    self.reset_backend();
    self.key_required.set(true);
    Ok(())
  }

  fn close(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.ensure_open()?;
    self.close_error.borrow_mut().take();
    self.generation.set(self.generation.get().wrapping_add(1));
    self.abort_work(scope, this);
    self.shutdown();
    Ok(())
  }
}

impl VideoDecoder {
  fn ensure_open(&self) -> Result<(), OpError> {
    if self.state.get() == State::Closed {
      Err(decoder_closed())
    } else {
      Ok(())
    }
  }

  fn ensure_configured(&self) -> Result<(), OpError> {
    match self.state.get() {
      State::Configured => Ok(()),
      State::Closed => Err(decoder_closed()),
      State::Unconfigured => Err(not_configured()),
    }
  }

  /// The earliest pending chunk timing, for the next frame out.
  fn next_timing(&self) -> (f64, Option<f64>) {
    let mut pending = self.pending.borrow_mut();
    let earliest = pending
      .iter()
      .enumerate()
      .min_by(|(_, left), (_, right)| left.0.total_cmp(&right.0))
      .map(|(index, _)| index);
    earliest.map_or((0.0, None), |index| pending.remove(index))
  }

  fn reset_backend(&self) {
    self.pending.borrow_mut().clear();
    *self.worker.borrow_mut() = None;
    if self.state.get() != State::Closed {
      self.state.set(State::Unconfigured);
    }
  }

  fn shutdown(&self) {
    self.pending.borrow_mut().clear();
    *self.worker.borrow_mut() = None;
    self.state.set(State::Closed);
  }

  /// Close now and report `error` on a microtask. `flush` in this turn
  /// rejects with the same error.
  fn reject_config(
    &self,
    scope: &mut v8::PinScope,
    name: &'static str,
    message: String,
  ) {
    *self.close_error.borrow_mut() = Some(StoredError {
      name,
      message: message.clone(),
    });
    self.shutdown();
    queue_config_error(scope, &self.error, name, &message);
  }

  fn schedule(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    if self.scheduled.get() {
      return;
    }
    let Some(function) = v8::Function::new(scope, pump_video) else {
      return;
    };
    self.scheduled.set(true);
    VIDEO_PUMPS.with(|pumps| {
      pumps.borrow_mut().push_back(ScheduledPump {
        object: v8::Global::new(scope, this),
        generation: self.generation.get(),
      });
    });
    scope.enqueue_microtask(function);
  }

  /// Forgets the call that is running. Its result belongs to an older
  /// generation and is ignored.
  fn stop_pump(&self) {
    self.busy.set(false);
    self.scheduled.set(false);
  }

  /// Drop queued chunks and reject every in-flight `flush` with `AbortError`.
  fn abort_work(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    self.stop_pump();
    let waits = std::mem::take(&mut *self.flushes.borrow_mut());
    self.queue.borrow_mut().clear();
    let queued = self.queue_size.get();
    self.queue_size.set(0);
    self.pending.borrow_mut().clear();
    if let Ok(error) = dom_value(scope, "AbortError", "The flush was aborted") {
      for wait in waits {
        reject_resolver(scope, wait.resolver, error);
      }
    }
    if queued > 0 {
      self.fire_ondequeue(scope, this);
    }
  }

  fn shrink_queue(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) {
    let queued = self.queue_size.get();
    if queued == 0 {
      return;
    }
    self.queue_size.set(queued - 1);
    self.fire_ondequeue(scope, this);
  }

  fn fire_ondequeue(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) {
    yuzuko_dom::dispatch_trusted_event(scope, this, "dequeue");
  }

  /// Sends the next queued message to the worker. Its result continues the
  /// queue, so outputs keep the order of the chunks.
  fn process(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    let generation = self.generation.get();
    while !self.busy.get() {
      if self.generation.get() != generation {
        return;
      }
      if self.state.get() == State::Closed {
        self.stop_pump();
        return;
      }
      let message = self.queue.borrow_mut().pop_front();
      let Some(message) = message else {
        self.scheduled.set(false);
        return;
      };
      match message {
        VideoControl::Decode(chunk) => {
          self.shrink_queue(scope, this);
          if self.generation.get() != generation
            || self.state.get() != State::Configured
          {
            return;
          }
          let bytes = chunk.bytes.to_vec();
          let timing = Some((chunk.timestamp, chunk.duration));
          self.call(scope, this, timing, None, move |backend| {
            backend.decode(&bytes)
          });
        }
        VideoControl::Flush(id) => {
          if self.flush_live(id) {
            self.call(scope, this, None, Some(id), VideoBackend::flush);
          }
        }
      }
    }
  }

  fn call(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    timing: Option<(f64, Option<f64>)>,
    flush: Option<u64>,
    work: impl FnOnce(&mut VideoBackend) -> Result<Vec<Picture>, DecodeError>
    + Send
    + 'static,
  ) {
    let worker = self.worker.borrow();
    let Some(worker) = worker.as_ref() else {
      return;
    };
    self.busy.set(true);
    let generation = self.generation.get();
    let object = v8::Global::new(scope, this);
    worker.call(
      move |backend| match backend.as_mut() {
        Some(backend) => work(backend),
        None => Err(DecodeError::Rejected),
      },
      move |scope, result| {
        let object = v8::Local::new(scope, &object);
        if let Some(host) = unsafe { host_ref::<VideoDecoder>(scope, object) } {
          let result = result.unwrap_or(Err(DecodeError::Panic));
          host
            .get()
            .finished(scope, object, generation, timing, flush, result);
        }
      },
    );
  }

  fn opened(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    generation: u64,
    result: Option<Result<(), DecodeError>>,
  ) {
    if self.generation.get() != generation {
      return;
    }
    self.busy.set(false);
    match result.unwrap_or(Err(DecodeError::Panic)) {
      Ok(()) => self.process(scope, this),
      Err(DecodeError::Panic) => {
        self.fail_decode(scope, this, &DecodeError::Panic);
      }
      Err(error) => {
        let (name, message) = config_exception(error);
        match dom_value(scope, name, &message) {
          Ok(value) => {
            let value = v8::Global::new(scope, value);
            self.fail_closed(scope, value, Some(this));
          }
          Err(_) => {
            self.stop_pump();
            self.shutdown();
          }
        }
      }
    }
  }

  /// A decode or a flush came back from the worker.
  fn finished(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    generation: u64,
    timing: Option<(f64, Option<f64>)>,
    flush: Option<u64>,
    result: Result<Vec<Picture>, DecodeError>,
  ) {
    if self.generation.get() != generation {
      return;
    }
    self.busy.set(false);
    let frames = match result {
      Ok(frames) => frames,
      Err(error) => {
        self.fail_decode(scope, this, &error);
        return;
      }
    };
    if let Some(timing) = timing {
      self.pending.borrow_mut().push(timing);
    }
    for picture in frames {
      let (timestamp, duration) = self.next_timing();
      if !self.emit_now(scope, this, picture, timestamp, duration) {
        // `reset` in `output` leaves a queue that its own pump drains.
        return;
      }
    }
    if let Some(id) = flush {
      if !self.flush_live(id) {
        return;
      }
      self.pending.borrow_mut().clear();
      self.resolve_flush(scope, id);
    }
    self.process(scope, this);
  }

  fn flush_live(&self, id: u64) -> bool {
    self.flushes.borrow().iter().any(|wait| wait.id == id)
  }

  fn resolve_flush(&self, scope: &mut v8::PinScope, id: u64) {
    let wait = {
      let mut flushes = self.flushes.borrow_mut();
      let Some(position) = flushes.iter().position(|wait| wait.id == id) else {
        return;
      };
      let Some(wait) = flushes.remove(position) else {
        return;
      };
      wait
    };
    let Some(resolver) = traced_local(scope, &wait.resolver) else {
      return;
    };
    let value: v8::Local<v8::Value> = v8::undefined(scope).into();
    resolver.resolve(scope, value);
  }

  /// Calls `output` now, so `reset` inside it can drop the rest of the queue.
  /// `false` means the decoder was reset, closed, or the callback threw.
  fn emit_now(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    picture: Picture,
    timestamp: f64,
    duration: Option<f64>,
  ) -> bool {
    let generation = self.generation.get();
    let Some(function) = callback(scope, &self.output) else {
      return self.still_configured(generation);
    };
    let _ = VideoFrame::template(scope);
    let mut data = match picture {
      Picture::Raster(raster) => frame_from_raster(&raster),
      Picture::Rav1d(picture) => frame_from_av1(picture),
      Picture::Vp9(picture) => frame_from_vp9(picture),
    };
    apply_orientation(&mut data, self.rotation.get(), self.flip.get());
    let frame = unsafe {
      wrap_instance(scope, VideoFrame::from_data(data, timestamp, duration))
    };
    let frame: v8::Local<v8::Value> = frame.into();
    let thrown = call_decoder(
      scope,
      v8::Global::new(scope, function),
      v8::Global::new(scope, frame),
    );
    if let Some(thrown) = thrown {
      self.fail_closed(scope, thrown, Some(this));
      return false;
    }
    self.still_configured(generation)
  }

  fn still_configured(&self, generation: u64) -> bool {
    self.generation.get() == generation && self.state.get() == State::Configured
  }

  fn fail_decode(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    error: &DecodeError,
  ) {
    let (name, message) = match error {
      DecodeError::Panic => {
        ("InvalidStateError", "The decoder panicked".to_string())
      }
      DecodeError::Unsupported | DecodeError::Rejected => (
        "EncodingError",
        "The frame could not be decoded".to_string(),
      ),
      #[cfg(target_os = "macos")]
      DecodeError::Hardware(status) => (
        "EncodingError",
        format!(
          "The frame could not be decoded (VideoToolbox status {status})"
        ),
      ),
      #[cfg(target_os = "windows")]
      DecodeError::Platform(_code, _step) => (
        "EncodingError",
        "The frame could not be decoded".to_string(),
      ),
    };
    let Ok(value) = dom_value(scope, name, &message) else {
      self.stop_pump();
      self.shutdown();
      return;
    };
    self.fail_closed(scope, v8::Global::new(scope, value), Some(this));
  }

  fn fail_closed(
    &self,
    scope: &mut v8::PinScope,
    error: v8::Global<v8::Value>,
    this: Option<v8::Local<v8::Object>>,
  ) {
    self.generation.set(self.generation.get().wrapping_add(1));
    self.stop_pump();
    let waits = std::mem::take(&mut *self.flushes.borrow_mut());
    self.queue.borrow_mut().clear();
    let queued = self.queue_size.get();
    self.queue_size.set(0);
    self.close_error.borrow_mut().take();
    self.shutdown();
    let error_local = v8::Local::new(scope, &error);
    if let Some(function) = callback(scope, &self.error) {
      if let Some(thrown) = call_decoder(
        scope,
        v8::Global::new(scope, function),
        v8::Global::new(scope, error_local),
      ) {
        let thrown = v8::Local::new(scope, thrown);
        yuzuko_dom::report_error(scope, thrown);
      }
    } else {
      yuzuko_dom::report_error(scope, error_local);
    }
    let error_local = v8::Local::new(scope, &error);
    for wait in waits {
      reject_resolver(scope, wait.resolver, error_local);
    }
    if queued > 0
      && let Some(this) = this
    {
      self.fire_ondequeue(scope, this);
    }
  }
}

fn pump_video(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Some(pump) = VIDEO_PUMPS.with(|pumps| {
    let mut pumps = pumps.borrow_mut();
    if pumps.is_empty() {
      None
    } else {
      Some(pumps.pop_front().expect("pump"))
    }
  }) else {
    return;
  };
  let object = v8::Local::new(scope, &pump.object);
  let Some(host) = (unsafe { host_ref::<VideoDecoder>(scope, object) }) else {
    return;
  };
  let decoder = host.get();
  if decoder.generation.get() != pump.generation {
    return;
  }
  decoder.process(scope, object);
}

pub struct AudioData {
  body: RefCell<Option<crate::audio::samples::AudioSamples>>,
  timestamp: Cell<f64>,
}

unsafe impl v8::cppgc::GarbageCollected for AudioData {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioData"
  }
}

impl AudioData {
  pub(crate) fn from_stored(
    channels: Vec<Vec<f32>>,
    rate: f64,
    timestamp: f64,
  ) -> Self {
    Self::from_samples(
      crate::audio::samples::AudioSamples::from_planar_f32(channels, rate),
      timestamp,
    )
  }

  pub(crate) fn from_samples(
    samples: crate::audio::samples::AudioSamples,
    timestamp: f64,
  ) -> Self {
    Self {
      body: RefCell::new(Some(samples)),
      timestamp: Cell::new(timestamp),
    }
  }

  pub(crate) fn samples(&self) -> Option<crate::audio::samples::AudioSamples> {
    self
      .body
      .borrow()
      .as_ref()
      .map(crate::audio::samples::AudioSamples::independent_copy)
  }

  /// Metadata and a shared handle to the sample bytes.
  pub(crate) fn share_payload(
    &self,
  ) -> Option<crate::audio::samples::SharedAudio> {
    let body = self.body.borrow();
    let samples = body.as_ref()?;
    Some(crate::audio::samples::SharedAudio {
      kind: samples.kind,
      planar: samples.planar,
      channels: samples.channels,
      frames: samples.frames,
      rate: samples.rate,
      timestamp: self.timestamp.get(),
      bytes: samples.bytes.share(),
    })
  }

  pub(crate) fn timestamp_us(&self) -> f64 {
    self.timestamp.get()
  }

  pub(crate) fn is_closed(&self) -> bool {
    self.body.borrow().is_none()
  }

  pub(crate) fn neuter(&self) {
    *self.body.borrow_mut() = None;
  }

  fn metric(
    &self,
    read: impl FnOnce(&crate::audio::samples::AudioSamples) -> u32,
  ) -> u32 {
    self.body.borrow().as_ref().map(read).unwrap_or(0)
  }
}

#[op]
impl AudioData {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let built = crate::audio::pcm::construct(scope, args)?;
    Ok(Self::from_samples(built.samples, built.timestamp))
  }

  #[getter]
  fn format(&self) -> Option<String> {
    self
      .body
      .borrow()
      .as_ref()
      .map(|samples| samples.format_name())
  }

  #[getter]
  fn sample_rate(&self) -> f64 {
    self
      .body
      .borrow()
      .as_ref()
      .map(|samples| samples.rate)
      .unwrap_or(0.0)
  }

  #[getter]
  fn number_of_frames(&self) -> u32 {
    self.metric(|samples| samples.frames)
  }

  #[getter]
  fn number_of_channels(&self) -> u32 {
    self.metric(|samples| samples.channels)
  }

  #[getter]
  fn timestamp(&self) -> f64 {
    self.timestamp_us()
  }

  #[getter]
  fn duration(&self) -> f64 {
    self
      .body
      .borrow()
      .as_ref()
      .map(|samples| samples.duration_us())
      .unwrap_or(0.0)
  }

  fn close(&self) {
    self.neuter();
  }

  #[rename("clone")]
  fn clone_data(&self) -> Result<New<Self>, OpError> {
    let samples = self.samples().ok_or_else(closed_data)?;
    Ok(New(Self::from_samples(samples, self.timestamp_us())))
  }

  #[length(1)]
  fn allocation_size(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<u32, OpError> {
    if self.is_closed() {
      return Err(closed_data());
    }
    let request = crate::audio::pcm::copy_request(scope, args, 0)?;
    let body = self.body.borrow();
    let samples = body.as_ref().ok_or_else(closed_data)?;
    samples
      .allocation_size(&request)
      .map_err(crate::audio::pcm::copy_error)
  }

  #[length(2)]
  fn copy_to(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    if self.is_closed() {
      return Err(closed_data());
    }
    let request = crate::audio::pcm::copy_request(scope, args, 1)?;
    let bytes = {
      let body = self.body.borrow();
      let samples = body.as_ref().ok_or_else(closed_data)?;
      samples
        .copy_to(&request)
        .map_err(crate::audio::pcm::copy_error)?
    };
    crate::audio::pcm::write_destination(scope, args.get(0), &bytes)
  }
}

pub struct EncodedAudioChunk {
  key: bool,
  timestamp: i64,
  duration: Option<f64>,
  data: ByteStore,
}

unsafe impl v8::cppgc::GarbageCollected for EncodedAudioChunk {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"EncodedAudioChunk"
  }
}

#[op]
impl EncodedAudioChunk {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let parts = chunk_parts(scope, args.get(0))?;
    Ok(Self {
      key: parts.key,
      timestamp: parts.timestamp,
      duration: parts.duration,
      data: parts.data,
    })
  }

  #[getter]
  #[rename("type")]
  fn chunk_type(&self) -> String {
    if self.key {
      "key".to_string()
    } else {
      "delta".to_string()
    }
  }

  #[getter]
  fn timestamp(&self) -> f64 {
    self.timestamp as f64
  }

  #[getter]
  fn duration(&self) -> Option<f64> {
    self.duration
  }

  #[getter]
  fn byte_length(&self) -> u32 {
    u32::try_from(self.data.len()).unwrap_or(u32::MAX)
  }

  #[length(1)]
  fn copy_to(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    crate::video::frame::write_bytes(scope, args.get(0), &self.data)
  }
}

impl EncodedAudioChunk {
  pub(crate) fn copy_parts(&self) -> (bool, i64, Option<f64>, Vec<u8>) {
    (
      self.key,
      self.timestamp,
      self.duration,
      self.data.as_slice().to_vec(),
    )
  }

  pub(crate) fn from_parts(
    key: bool,
    timestamp: i64,
    duration: Option<f64>,
    data: Vec<u8>,
  ) -> Self {
    Self {
      key,
      timestamp,
      duration,
      data: ByteStore::owned(data),
    }
  }
}

struct QueuedAudioChunk {
  bytes: ByteStore,
  timestamp: f64,
}

/// A configuration that `configure` checked.
struct AudioSetup {
  codec: Option<AudioCodec>,
  description: Vec<u8>,
  rate: u32,
  channels: u32,
}

enum AudioControl {
  Decode(QueuedAudioChunk),
  Flush(u64),
  /// Outputs what the codec still holds before another one replaces it.
  Drain,
  Configure(AudioSetup),
}

#[repr(C)]
pub struct AudioDecoder {
  base: EventTarget,
  state: Cell<State>,
  output: RefCell<Option<v8::TracedReference<v8::Function>>>,
  error: RefCell<Option<v8::TracedReference<v8::Function>>>,
  /// The thread that holds the codec of this configuration.
  worker: RefCell<Option<Worker<AudioBackend>>>,
  queue: RefCell<VecDeque<AudioControl>>,
  queue_size: Cell<u32>,
  flushes: RefCell<VecDeque<FlushWait>>,
  flush_ids: Cell<u64>,
  generation: Cell<u64>,
  /// A microtask or a job is already going to drain the queue.
  scheduled: Cell<bool>,
  /// A call is running on the worker. The next message waits for it.
  busy: Cell<bool>,
  close_error: RefCell<Option<StoredError>>,
}

unsafe impl v8::cppgc::GarbageCollected for AudioDecoder {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    trace_fn(&self.output, visitor);
    trace_fn(&self.error, visitor);
    if let Ok(flushes) = self.flushes.try_borrow() {
      for flush in flushes.iter() {
        visitor.trace(&flush.resolver);
      }
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioDecoder"
  }
}

thread_local! {
  static AUDIO_PUMPS: RefCell<VecDeque<ScheduledPump>> =
    const { RefCell::new(VecDeque::new()) };
}

#[op(inherit = EventTarget)]
impl AudioDecoder {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let (output, error) = decoder_init(scope, args.get(0))?;
    Ok(Self {
      base: EventTarget::new(),
      state: Cell::new(State::Unconfigured),
      output: RefCell::new(Some(traced(scope, output))),
      error: RefCell::new(Some(traced(scope, error))),
      worker: RefCell::new(None),
      queue: RefCell::new(VecDeque::new()),
      queue_size: Cell::new(0),
      flushes: RefCell::new(VecDeque::new()),
      flush_ids: Cell::new(0),
      generation: Cell::new(0),
      scheduled: Cell::new(false),
      busy: Cell::new(false),
      close_error: RefCell::new(None),
    })
  }

  #[getter]
  fn state(&self) -> String {
    self.state.get().name().to_string()
  }

  #[getter]
  fn decode_queue_size(&self) -> u32 {
    self.queue_size.get()
  }

  #[static_method]
  #[promise]
  #[length(1)]
  fn is_config_supported(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    match check_audio(scope, args.get(0)) {
      Ok(checked) => {
        let config = audio_support_object(scope, &checked);
        resolve_support(scope, checked.supported, config)
      }
      Err(error) => reject_support(scope, error),
    }
  }

  fn configure(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    config: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.ensure_open()?;
    let checked = check_audio(scope, config)?;
    // A getter of the config may have closed the decoder.
    self.ensure_open()?;
    let setup = AudioSetup {
      codec: audio_codec(&checked.codec),
      description: checked.description.clone().unwrap_or_default(),
      rate: checked.rate,
      channels: checked.channels,
    };
    // A configured decoder finishes the queued work first. `reset` drops it.
    if self.state.get() == State::Configured {
      let mut queue = self.queue.borrow_mut();
      queue.push_back(AudioControl::Drain);
      queue.push_back(AudioControl::Configure(setup));
      drop(queue);
      self.schedule(scope, this);
      return Ok(());
    }
    self.generation.set(self.generation.get().wrapping_add(1));
    self.abort_work(scope, this);
    if self.state.get() == State::Closed {
      return Err(decoder_closed());
    }
    self.close_error.borrow_mut().take();
    *self.worker.borrow_mut() = None;
    let Some(codec) = setup.codec else {
      self.reject_config(
        scope,
        "NotSupportedError",
        "The codec configuration is not supported".to_string(),
      );
      return Ok(());
    };
    if !self.open(scope, this, codec, setup) {
      return Err(panicked());
    }
    self.state.set(State::Configured);
    Ok(())
  }

  fn decode(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    chunk: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.ensure_configured()?;
    let (bytes, timestamp) = audio_chunk(scope, chunk)?;
    self
      .queue
      .borrow_mut()
      .push_back(AudioControl::Decode(QueuedAudioChunk { bytes, timestamp }));
    self.queue_size.set(self.queue_size.get().saturating_add(1));
    self.schedule(scope, this);
    Ok(())
  }

  #[promise]
  fn flush(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<Js, OpError> {
    if self.state.get() != State::Configured {
      return rejected_state(scope, self.state.get(), &self.close_error);
    }
    let Some(resolver) = v8::PromiseResolver::new(scope) else {
      return Err(OpError::type_("Promise is unavailable"));
    };
    let promise = resolver.get_promise(scope);
    let id = self.flush_ids.get().wrapping_add(1);
    self.flush_ids.set(id);
    self.flushes.borrow_mut().push_back(FlushWait {
      id,
      resolver: traced(scope, resolver),
    });
    self.queue.borrow_mut().push_back(AudioControl::Flush(id));
    self.schedule(scope, this);
    let promise: v8::Local<v8::Value> = promise.into();
    Ok(Js(v8::Global::new(scope, promise)))
  }

  fn reset(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.ensure_open()?;
    self.close_error.borrow_mut().take();
    self.generation.set(self.generation.get().wrapping_add(1));
    self.abort_work(scope, this);
    if self.state.get() == State::Closed {
      return Err(decoder_closed());
    }
    self.reset_backend();
    Ok(())
  }

  fn close(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.ensure_open()?;
    self.close_error.borrow_mut().take();
    self.generation.set(self.generation.get().wrapping_add(1));
    self.abort_work(scope, this);
    self.shutdown();
    Ok(())
  }
}

impl AudioDecoder {
  fn ensure_open(&self) -> Result<(), OpError> {
    if self.state.get() == State::Closed {
      Err(decoder_closed())
    } else {
      Ok(())
    }
  }

  fn ensure_configured(&self) -> Result<(), OpError> {
    match self.state.get() {
      State::Configured => Ok(()),
      State::Closed => Err(decoder_closed()),
      State::Unconfigured => Err(not_configured()),
    }
  }

  fn reset_backend(&self) {
    *self.worker.borrow_mut() = None;
    if self.state.get() != State::Closed {
      self.state.set(State::Unconfigured);
    }
  }

  fn shutdown(&self) {
    *self.worker.borrow_mut() = None;
    self.state.set(State::Closed);
  }

  fn reject_config(
    &self,
    scope: &mut v8::PinScope,
    name: &'static str,
    message: String,
  ) {
    *self.close_error.borrow_mut() = Some(StoredError {
      name,
      message: message.clone(),
    });
    self.shutdown();
    queue_config_error(scope, &self.error, name, &message);
  }

  /// Opens `codec` on a new worker, and later messages wait behind it.
  /// `false` when the thread could not start.
  fn open(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    codec: AudioCodec,
    setup: AudioSetup,
  ) -> bool {
    let Some(worker) = Worker::<AudioBackend>::start() else {
      return false;
    };
    self.busy.set(true);
    self.scheduled.set(true);
    let generation = self.generation.get();
    let object = v8::Global::new(scope, this);
    worker.call(
      move |backend| {
        AudioBackend::open(
          codec,
          &setup.description,
          setup.rate,
          setup.channels,
        )
        .map(|open| {
          *backend = Some(open);
        })
      },
      move |scope, result| {
        let object = v8::Local::new(scope, &object);
        if let Some(host) = unsafe { host_ref::<AudioDecoder>(scope, object) } {
          host.get().opened(scope, object, generation, result);
        }
      },
    );
    *self.worker.borrow_mut() = Some(worker);
    true
  }

  fn schedule(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    if self.scheduled.get() {
      return;
    }
    let Some(function) = v8::Function::new(scope, pump_audio) else {
      return;
    };
    self.scheduled.set(true);
    AUDIO_PUMPS.with(|pumps| {
      pumps.borrow_mut().push_back(ScheduledPump {
        object: v8::Global::new(scope, this),
        generation: self.generation.get(),
      });
    });
    scope.enqueue_microtask(function);
  }

  /// Forgets the call that is running. Its result belongs to an older
  /// generation and is ignored.
  fn stop_pump(&self) {
    self.busy.set(false);
    self.scheduled.set(false);
  }

  fn abort_work(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    self.stop_pump();
    let waits = std::mem::take(&mut *self.flushes.borrow_mut());
    self.queue.borrow_mut().clear();
    let queued = self.queue_size.get();
    self.queue_size.set(0);
    if let Ok(error) = dom_value(scope, "AbortError", "The flush was aborted") {
      for wait in waits {
        reject_resolver(scope, wait.resolver, error);
      }
    }
    if queued > 0 {
      self.fire_ondequeue(scope, this);
    }
  }

  fn shrink_queue(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) {
    let queued = self.queue_size.get();
    if queued == 0 {
      return;
    }
    self.queue_size.set(queued - 1);
    self.fire_ondequeue(scope, this);
  }

  fn fire_ondequeue(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
  ) {
    yuzuko_dom::dispatch_trusted_event(scope, this, "dequeue");
  }

  /// Sends the next queued message to the worker. Its result continues the
  /// queue, so outputs keep the order of the chunks.
  fn process(&self, scope: &mut v8::PinScope, this: v8::Local<v8::Object>) {
    let generation = self.generation.get();
    while !self.busy.get() {
      if self.generation.get() != generation {
        return;
      }
      if self.state.get() == State::Closed {
        self.stop_pump();
        return;
      }
      let message = self.queue.borrow_mut().pop_front();
      let Some(message) = message else {
        self.scheduled.set(false);
        return;
      };
      match message {
        AudioControl::Decode(chunk) => {
          self.shrink_queue(scope, this);
          if self.generation.get() != generation
            || self.state.get() != State::Configured
          {
            return;
          }
          let bytes = chunk.bytes.to_vec();
          let timestamp = chunk.timestamp;
          self.call(scope, this, None, move |backend| {
            backend.decode(&bytes, timestamp)
          });
        }
        AudioControl::Flush(id) => {
          if self.flush_live(id) {
            self.call(scope, this, Some(id), AudioBackend::flush);
          }
        }
        AudioControl::Drain => {
          self.call(scope, this, None, AudioBackend::flush);
        }
        AudioControl::Configure(setup) => {
          let codec = setup.codec;
          let failure = match codec {
            Some(codec) => (!self.open(scope, this, codec, setup))
              .then_some(("InvalidStateError", "The decoder panicked")),
            None => Some((
              "NotSupportedError",
              "The codec configuration is not supported",
            )),
          };
          if let Some((name, message)) = failure {
            match dom_value(scope, name, message) {
              Ok(value) => {
                let value = v8::Global::new(scope, value);
                self.fail_closed(scope, value, Some(this));
              }
              Err(_) => {
                self.stop_pump();
                self.shutdown();
              }
            }
          }
        }
      }
    }
  }

  fn call(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    flush: Option<u64>,
    work: impl FnOnce(
      &mut AudioBackend,
    ) -> Result<Option<crate::audio::Pcm>, DecodeError>
    + Send
    + 'static,
  ) {
    let worker = self.worker.borrow();
    let Some(worker) = worker.as_ref() else {
      return;
    };
    self.busy.set(true);
    let generation = self.generation.get();
    let object = v8::Global::new(scope, this);
    worker.call(
      move |backend| match backend.as_mut() {
        Some(backend) => work(backend),
        None => Err(DecodeError::Rejected),
      },
      move |scope, result| {
        let object = v8::Local::new(scope, &object);
        if let Some(host) = unsafe { host_ref::<AudioDecoder>(scope, object) } {
          let result = result.unwrap_or(Err(DecodeError::Panic));
          host
            .get()
            .finished(scope, object, generation, flush, result);
        }
      },
    );
  }

  fn opened(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    generation: u64,
    result: Option<Result<(), DecodeError>>,
  ) {
    if self.generation.get() != generation {
      return;
    }
    self.busy.set(false);
    match result.unwrap_or(Err(DecodeError::Panic)) {
      Ok(()) => self.process(scope, this),
      Err(DecodeError::Panic) => {
        self.fail_decode(scope, this, &DecodeError::Panic);
      }
      Err(error) => {
        let (name, message) = config_exception(error);
        match dom_value(scope, name, &message) {
          Ok(value) => {
            let value = v8::Global::new(scope, value);
            self.fail_closed(scope, value, Some(this));
          }
          Err(_) => {
            self.stop_pump();
            self.shutdown();
          }
        }
      }
    }
  }

  /// A decode or a flush came back from the worker.
  fn finished(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    generation: u64,
    flush: Option<u64>,
    result: Result<Option<crate::audio::Pcm>, DecodeError>,
  ) {
    if self.generation.get() != generation {
      return;
    }
    self.busy.set(false);
    match result {
      Ok(Some(pcm)) => {
        if !self.emit_now(scope, this, pcm) {
          return;
        }
      }
      Ok(None) => {}
      Err(error) => {
        self.fail_decode(scope, this, &error);
        return;
      }
    }
    if let Some(id) = flush {
      self.resolve_flush(scope, id);
    }
    self.process(scope, this);
  }

  fn flush_live(&self, id: u64) -> bool {
    self.flushes.borrow().iter().any(|wait| wait.id == id)
  }

  fn resolve_flush(&self, scope: &mut v8::PinScope, id: u64) {
    let wait = {
      let mut flushes = self.flushes.borrow_mut();
      let Some(position) = flushes.iter().position(|wait| wait.id == id) else {
        return;
      };
      let Some(wait) = flushes.remove(position) else {
        return;
      };
      wait
    };
    let Some(resolver) = traced_local(scope, &wait.resolver) else {
      return;
    };
    let value: v8::Local<v8::Value> = v8::undefined(scope).into();
    resolver.resolve(scope, value);
  }

  /// Calls `output` now, so `reset` inside it can reject an in-flight flush.
  /// `false` means the decoder was reset, closed, or the callback threw.
  fn emit_now(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    pcm: crate::audio::Pcm,
  ) -> bool {
    let generation = self.generation.get();
    let Some(function) = callback(scope, &self.output) else {
      return self.still_configured(generation);
    };
    let _ = AudioData::template(scope);
    let data = unsafe {
      wrap_instance(
        scope,
        AudioData::from_stored(pcm.channels, pcm.rate, pcm.timestamp),
      )
    };
    let data: v8::Local<v8::Value> = data.into();
    let thrown = call_decoder(
      scope,
      v8::Global::new(scope, function),
      v8::Global::new(scope, data),
    );
    if let Some(thrown) = thrown {
      self.fail_closed(scope, thrown, Some(this));
      return false;
    }
    self.still_configured(generation)
  }

  fn still_configured(&self, generation: u64) -> bool {
    self.generation.get() == generation && self.state.get() == State::Configured
  }

  fn fail_decode(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    error: &DecodeError,
  ) {
    let (name, message) = match error {
      DecodeError::Panic => {
        ("InvalidStateError", "The decoder panicked".to_string())
      }
      _ => (
        "EncodingError",
        "The audio could not be decoded".to_string(),
      ),
    };
    let Ok(value) = dom_value(scope, name, &message) else {
      self.stop_pump();
      self.shutdown();
      return;
    };
    self.fail_closed(scope, v8::Global::new(scope, value), Some(this));
  }

  fn fail_closed(
    &self,
    scope: &mut v8::PinScope,
    error: v8::Global<v8::Value>,
    this: Option<v8::Local<v8::Object>>,
  ) {
    self.generation.set(self.generation.get().wrapping_add(1));
    self.stop_pump();
    let waits = std::mem::take(&mut *self.flushes.borrow_mut());
    self.queue.borrow_mut().clear();
    let queued = self.queue_size.get();
    self.queue_size.set(0);
    self.close_error.borrow_mut().take();
    self.shutdown();
    let error_local = v8::Local::new(scope, &error);
    if let Some(function) = callback(scope, &self.error) {
      if let Some(thrown) = call_decoder(
        scope,
        v8::Global::new(scope, function),
        v8::Global::new(scope, error_local),
      ) {
        let thrown = v8::Local::new(scope, thrown);
        yuzuko_dom::report_error(scope, thrown);
      }
    } else {
      yuzuko_dom::report_error(scope, error_local);
    }
    let error_local = v8::Local::new(scope, &error);
    for wait in waits {
      reject_resolver(scope, wait.resolver, error_local);
    }
    if queued > 0
      && let Some(this) = this
    {
      self.fire_ondequeue(scope, this);
    }
  }
}

fn pump_audio(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Some(pump) = AUDIO_PUMPS.with(|pumps| {
    let mut pumps = pumps.borrow_mut();
    if pumps.is_empty() {
      None
    } else {
      Some(pumps.pop_front().expect("pump"))
    }
  }) else {
    return;
  };
  let object = v8::Local::new(scope, &pump.object);
  let Some(host) = (unsafe { host_ref::<AudioDecoder>(scope, object) }) else {
    return;
  };
  let decoder = host.get();
  if decoder.generation.get() != pump.generation {
    return;
  }
  decoder.process(scope, object);
}

struct VideoColorInit {
  primaries: Option<String>,
  transfer: Option<String>,
  matrix: Option<String>,
  full_range: Option<bool>,
}

struct VideoChecked {
  supported: bool,
  kind: Option<Codec>,
  codec: String,
  description: Option<Vec<u8>>,
  width: Option<u32>,
  height: Option<u32>,
  display_width: Option<u32>,
  display_height: Option<u32>,
  acceleration: Option<String>,
  color_space: Option<VideoColorInit>,
  rotation: u16,
  flip: bool,
}

struct AudioChecked {
  supported: bool,
  codec: String,
  description: Option<Vec<u8>>,
  rate: u32,
  channels: u32,
}

fn video_open_config(checked: &VideoChecked) -> Option<VideoConfig> {
  let codec = checked.kind.filter(|_| checked.supported)?;
  Some(VideoConfig {
    codec,
    description: checked.description.clone().unwrap_or_default(),
    width: checked.width.unwrap_or(0),
    height: checked.height.unwrap_or(0),
    codec_string: checked.codec.clone(),
    acceleration: match checked.acceleration.as_deref() {
      Some("prefer-hardware") => Acceleration::PreferHardware,
      Some("prefer-software") => Acceleration::PreferSoftware,
      _ => Acceleration::NoPreference,
    },
  })
}

fn check_video(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<VideoChecked, OpError> {
  let object = dictionary(scope, value, "VideoDecoder configuration")?;
  let codec = required_codec(scope, object)?;
  let description = optional_buffer(scope, object, "description")?;
  let width = optional_positive(scope, object, "codedWidth")?;
  let height = optional_positive(scope, object, "codedHeight")?;
  let display_width = optional_positive(scope, object, "displayAspectWidth")?;
  let display_height = optional_positive(scope, object, "displayAspectHeight")?;
  let acceleration = match member(scope, object, "hardwareAcceleration")? {
    Some(hint) => Some(acceleration_hint(scope, hint)?),
    None => None,
  };
  let color_space = optional_color_space(scope, object)?;
  let rotation = config_rotation(scope, object)?;
  let flip = member(scope, object, "flip")?
    .is_some_and(|value| value.boolean_value(scope));
  let kind = video_codec(&codec);
  let supported = match kind {
    Some(Codec::Avc) => crate::video::h264::codec_string_supported(&codec),
    Some(Codec::Av1) => {
      crate::video::av1::description_supported(description.as_deref())
    }
    Some(Codec::Vp9) => {
      crate::video::vp9::description_supported(&codec, description.as_deref())
    }
    None => false,
  };
  Ok(VideoChecked {
    supported,
    kind,
    codec,
    description,
    width,
    height,
    display_width,
    display_height,
    acceleration,
    color_space,
    rotation,
    flip,
  })
}

/// `[EnforceRange] unsigned short`, then a quarter turn.
fn config_rotation(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<u16, OpError> {
  let Some(value) = member(scope, object, "rotation")? else {
    return Ok(0);
  };
  let number = value
    .number_value(scope)
    .ok_or_else(|| OpError::type_("rotation is out of range"))?;
  if !number.is_finite() {
    return Err(OpError::type_("rotation is out of range"));
  }
  let truncated = number.trunc();
  if !(0.0..=65535.0).contains(&truncated) {
    return Err(OpError::type_("rotation is out of range"));
  }
  match truncated as u16 {
    quarter @ (0 | 90 | 180 | 270) => Ok(quarter),
    _ => Err(OpError::type_("rotation must be 0, 90, 180, or 270")),
  }
}

fn apply_orientation(data: &mut FrameData, rotation: u16, flip: bool) {
  if rotation == 90 || rotation == 270 {
    std::mem::swap(&mut data.display_width, &mut data.display_height);
  }
  data.rotation = rotation;
  data.flip = flip;
}

/// `colorSpace` on a `VideoDecoderConfig`. Omitted members stay null.
fn optional_color_space(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<VideoColorInit>, OpError> {
  let Some(value) = member(scope, object, "colorSpace")? else {
    return Ok(None);
  };
  if value.is_null() {
    return Ok(None);
  }
  let color = dictionary(scope, value, "colorSpace")?;
  Ok(Some(VideoColorInit {
    primaries: color_enum(scope, color, "primaries", COLOR_PRIMARIES)?,
    transfer: color_enum(scope, color, "transfer", COLOR_TRANSFER)?,
    matrix: color_enum(scope, color, "matrix", COLOR_MATRIX)?,
    full_range: color_bool(scope, color, "fullRange")?,
  }))
}

fn check_audio(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<AudioChecked, OpError> {
  let object = dictionary(scope, value, "AudioDecoder configuration")?;
  let codec = required_codec(scope, object)?;
  let rate = required_positive(scope, object, "sampleRate")?;
  let channels = required_positive(scope, object, "numberOfChannels")?;
  let description = optional_buffer(scope, object, "description")?;
  Ok(AudioChecked {
    supported: audio_codec(&codec).is_some(),
    codec,
    description,
    rate,
    channels,
  })
}

fn video_codec(codec: &str) -> Option<Codec> {
  if codec.starts_with("avc1") || codec.starts_with("avc3") {
    Some(Codec::Avc)
  } else if crate::video::av1::string_supported(codec) {
    Some(Codec::Av1)
  } else if crate::video::vp9::string_supported(codec) {
    Some(Codec::Vp9)
  } else {
    None
  }
}

fn audio_codec(codec: &str) -> Option<AudioCodec> {
  if crate::audio::aac_supported(codec) {
    Some(AudioCodec::Aac)
  } else if codec == "opus" {
    Some(AudioCodec::Opus)
  } else if codec == "vorbis" {
    Some(AudioCodec::Vorbis)
  } else {
    None
  }
}

fn video_chunk(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(bool, ByteStore, f64, Option<f64>), OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The chunk is not an EncodedVideoChunk"))?;
  let Some(host) = (unsafe { host_ref::<EncodedVideoChunk>(scope, object) })
  else {
    return Err(OpError::type_("The chunk is not an EncodedVideoChunk"));
  };
  let chunk = host.get();
  Ok((
    chunk.key,
    chunk.data.clone(),
    chunk.timestamp as f64,
    chunk.duration,
  ))
}

fn audio_chunk(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(ByteStore, f64), OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The chunk is not an EncodedAudioChunk"))?;
  let Some(host) = (unsafe { host_ref::<EncodedAudioChunk>(scope, object) })
  else {
    return Err(OpError::type_("The chunk is not an EncodedAudioChunk"));
  };
  let chunk = host.get();
  Ok((chunk.data.clone(), chunk.timestamp as f64))
}

fn chunk_parts(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<ChunkParts, OpError> {
  let object = dictionary(scope, value, "Encoded chunk")?;
  let kind = required_string(scope, object, "type")?;
  let key = match kind.as_str() {
    "key" => true,
    "delta" => false,
    _ => return Err(OpError::type_("The chunk type is invalid")),
  };
  let Some(timestamp) = member(scope, object, "timestamp")? else {
    return Err(OpError::type_("timestamp is required"));
  };
  let Some(data) = member(scope, object, "data")? else {
    return Err(OpError::type_("data is required"));
  };
  if source_byte_len(scope, data).is_none() {
    return Err(OpError::type_("data is not a BufferSource"));
  }
  let timestamp = long_long(scope, timestamp)?;
  let duration = chunk_duration(scope, object)?;
  let buffers = transfer_buffers(scope, object)?;
  let data = bytes_from_source(scope, data, &buffers)?;
  detach_buffers(scope, buffers);
  Ok(ChunkParts {
    key,
    timestamp,
    duration,
    data,
  })
}

fn chunk_duration(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<f64>, OpError> {
  let Some(value) = member(scope, object, "duration")? else {
    return Ok(None);
  };
  // A present `null` converts to `0`. An omitted member stays absent.
  Ok(Some(enforce_u64(scope, value, "duration")? as f64))
}

fn decoder_init<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'_, v8::Value>,
) -> Result<(v8::Local<'s, v8::Function>, v8::Local<'s, v8::Function>), OpError>
{
  let object = dictionary(scope, value, "Decoder initialization")?;
  let output = required_function(scope, object, "output")?;
  let error = required_function(scope, object, "error")?;
  Ok((output, error))
}

pub(crate) fn dictionary<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'_, v8::Value>,
  name: &str,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let value = yuzuko_core::op::root(scope, value);
  if value.is_null() || !value.is_object() {
    return Err(OpError::type_(format!("{name} is not an object")));
  }
  v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(format!("{name} is not an object")))
}

pub(crate) fn member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  yuzuko_core::dictionary_member(scope, object, name)
}

/// Detach each `ArrayBuffer` in `init.transfer`.
///
/// Validation finishes before any detach, so a thrown constructor leaves
/// every listed buffer attached. An omitted member detaches nothing.
pub(crate) fn detach_transfer_list(
  scope: &mut v8::PinScope,
  init: v8::Local<v8::Object>,
) -> Result<(), OpError> {
  let buffers = transfer_buffers(scope, init)?;
  detach_buffers(scope, buffers);
  Ok(())
}

/// Validate `init.transfer` without detaching it.
pub(crate) fn transfer_buffers(
  scope: &mut v8::PinScope,
  init: v8::Local<v8::Object>,
) -> Result<Vec<v8::Global<v8::ArrayBuffer>>, OpError> {
  let Some(value) = member(scope, init, "transfer")? else {
    return Ok(Vec::new());
  };
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_("transfer is not a sequence"))?;
  let mut buffers = Vec::new();
  for index in 0..array.length() {
    let item = {
      v8::tc_scope!(let tc, scope);
      match array.get_index(tc, index) {
        Some(value) => Ok(v8::Global::new(tc, value)),
        None => Err(match tc.exception() {
          Some(thrown) => OpError::thrown(tc, thrown),
          None => OpError::type_("transfer is not a sequence"),
        }),
      }
    }?;
    let item = v8::Local::new(scope, item);
    let buffer =
      v8::Local::<v8::ArrayBuffer>::try_from(item).map_err(|_| {
        OpError::type_("A transfer list entry is not an ArrayBuffer")
      })?;
    if buffers.iter().any(|existing| {
      let existing: v8::Local<v8::ArrayBuffer> =
        v8::Local::new(scope, existing);
      existing.strict_equals(buffer.into())
    }) {
      return Err(OpError::dom(
        "DataCloneError",
        "The ArrayBuffer is already in the transfer list",
      ));
    }
    buffers.push(v8::Global::new(scope, buffer));
  }
  for buffer in &buffers {
    let buffer = v8::Local::new(scope, buffer);
    if buffer.was_detached() {
      return Err(OpError::dom(
        "DataCloneError",
        "The ArrayBuffer is detached",
      ));
    }
    if !buffer.is_detachable() {
      return Err(OpError::dom(
        "DataCloneError",
        "The ArrayBuffer cannot be detached",
      ));
    }
  }
  Ok(buffers)
}

pub(crate) fn detach_buffers(
  scope: &mut v8::PinScope,
  buffers: Vec<v8::Global<v8::ArrayBuffer>>,
) {
  for buffer in buffers {
    let buffer = v8::Local::new(scope, buffer);
    let _ = buffer.detach(None);
  }
}

/// Byte length of a `BufferSource`, or `None` when `value` is not one.
/// A detached view or buffer reports `0`.
pub(crate) fn source_byte_len(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<usize> {
  if let Ok(buffer) = v8::Local::<v8::SharedArrayBuffer>::try_from(value) {
    return Some(buffer.byte_length());
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    if view
      .buffer(scope)
      .is_some_and(|buffer| buffer.was_detached())
    {
      return Some(0);
    }
    return Some(view.byte_length());
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    if buffer.was_detached() {
      return Some(0);
    }
    return Some(buffer.byte_length());
  }
  None
}

/// Keep `value`'s backing store when `buffers` contains its `ArrayBuffer`.
/// Otherwise copy the bytes. The caller detaches `buffers` after this returns.
pub(crate) fn bytes_from_source<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'s, v8::Value>,
  buffers: &[v8::Global<v8::ArrayBuffer>],
) -> Result<ByteStore, OpError> {
  if let Some(store) = adopted_store(scope, value, buffers) {
    return Ok(store);
  }
  let Some(bytes) = buffer_source(scope, value)? else {
    return Err(OpError::type_("data is not a BufferSource"));
  };
  Ok(ByteStore::owned(bytes))
}

fn adopted_store<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'s, v8::Value>,
  buffers: &[v8::Global<v8::ArrayBuffer>],
) -> Option<ByteStore> {
  let (buffer, offset, len) = array_buffer_range(scope, value)?;
  if !transfer_contains(scope, buffers, buffer) {
    return None;
  }
  let store = buffer.get_backing_store();
  ByteStore::shared(store, offset, len)
}

fn array_buffer_range<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'s, v8::Value>,
) -> Option<(v8::Local<'s, v8::ArrayBuffer>, usize, usize)> {
  if v8::Local::<v8::SharedArrayBuffer>::try_from(value).is_ok() {
    return None;
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    let buffer = view.buffer(scope)?;
    if buffer.was_detached() {
      return None;
    }
    return Some((buffer, view.byte_offset(), view.byte_length()));
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    if buffer.was_detached() {
      return None;
    }
    return Some((buffer, 0, buffer.byte_length()));
  }
  None
}

fn transfer_contains(
  scope: &mut v8::PinScope,
  buffers: &[v8::Global<v8::ArrayBuffer>],
  buffer: v8::Local<v8::ArrayBuffer>,
) -> bool {
  buffers.iter().any(|existing| {
    let existing: v8::Local<v8::ArrayBuffer> = v8::Local::new(scope, existing);
    existing.strict_equals(buffer.into())
  })
}

fn required_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<String, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Err(OpError::type_(format!("{name} is required")));
  };
  idl_string(scope, value)
}

fn required_function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<v8::Local<'s, v8::Function>, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Err(OpError::type_(format!("{name} is required")));
  };
  v8::Local::<v8::Function>::try_from(value)
    .map_err(|_| OpError::type_(format!("{name} is not a function")))
}

fn required_u32(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<u32, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Err(OpError::type_(format!("{name} is required")));
  };
  unsigned(scope, value, name)
}

fn optional_buffer(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<Vec<u8>>, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Ok(None);
  };
  if detached_buffer(scope, value) {
    return Err(OpError::type_(format!("{name} is detached")));
  }
  buffer_source(scope, value)?
    .map(Some)
    .ok_or_else(|| OpError::type_(format!("{name} is not a BufferSource")))
}

pub(crate) fn detached_buffer(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  if v8::Local::<v8::SharedArrayBuffer>::try_from(value).is_ok() {
    return false;
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    return view
      .buffer(scope)
      .is_some_and(|buffer| buffer.was_detached());
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    return buffer.was_detached();
  }
  false
}

fn required_codec(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<String, OpError> {
  let codec = required_string(scope, object, "codec")?;
  if codec.is_empty() {
    return Err(OpError::type_("codec is empty"));
  }
  Ok(codec)
}

fn optional_positive(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<u32>, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Ok(None);
  };
  let number = unsigned(scope, value, name)?;
  if number == 0 {
    return Err(OpError::type_(format!("{name} must be greater than 0")));
  }
  Ok(Some(number))
}

fn required_positive(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<u32, OpError> {
  let number = required_u32(scope, object, name)?;
  if number == 0 {
    return Err(OpError::type_(format!("{name} must be greater than 0")));
  }
  Ok(number)
}

pub(crate) fn unsigned(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  name: &str,
) -> Result<u32, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_u32(number)
    .ok_or_else(|| OpError::type_(format!("{name} is out of range")))
}

/// `[EnforceRange] unsigned long long`. The upper bound is `2^53 − 1`.
pub(crate) fn enforce_u64(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  name: &str,
) -> Result<u64, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_u64(number)
    .ok_or_else(|| OpError::type_(format!("{name} is out of range")))
}

/// `[EnforceRange] long long`. The range is `±(2^53 − 1)`.
pub(crate) fn long_long(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<i64, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_i64(number)
    .ok_or_else(|| OpError::type_("The timestamp is out of range"))
}

pub(crate) fn idl_string(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  yuzuko_core::op::FromV8::from_v8(scope, value)
}

fn acceleration_hint(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  let text = idl_string(scope, value)?;
  match text.as_str() {
    "no-preference" | "prefer-hardware" | "prefer-software" => Ok(text),
    _ => Err(OpError::type_("hardwareAcceleration is not supported")),
  }
}

fn callback<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  slot: &RefCell<Option<v8::TracedReference<v8::Function>>>,
) -> Option<v8::Local<'s, v8::Function>> {
  let slot = slot.borrow();
  let reference = slot.as_ref()?;
  traced_local(scope, reference)
}

fn trace_fn(
  slot: &RefCell<Option<v8::TracedReference<v8::Function>>>,
  visitor: &mut v8::cppgc::Visitor,
) {
  if let Ok(slot) = slot.try_borrow() {
    visitor.trace(&*slot);
  }
}

fn video_support_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  checked: &VideoChecked,
) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  set_string(scope, object, "codec", &checked.codec);
  if let Some(bytes) = &checked.description {
    set_bytes(scope, object, "description", bytes);
  }
  if let Some(width) = checked.width {
    set_number(scope, object, "codedWidth", f64::from(width));
  }
  if let Some(height) = checked.height {
    set_number(scope, object, "codedHeight", f64::from(height));
  }
  if let Some(width) = checked.display_width {
    set_number(scope, object, "displayAspectWidth", f64::from(width));
  }
  if let Some(height) = checked.display_height {
    set_number(scope, object, "displayAspectHeight", f64::from(height));
  }
  if let Some(hint) = &checked.acceleration {
    set_string(scope, object, "hardwareAcceleration", hint);
  }
  set_number(scope, object, "rotation", f64::from(checked.rotation));
  set_value(
    scope,
    object,
    "flip",
    v8::Boolean::new(scope, checked.flip).into(),
  );
  if let Some(color) = &checked.color_space {
    let space = v8::Object::new(scope);
    put_color_string(scope, space, "primaries", &color.primaries);
    put_color_string(scope, space, "transfer", &color.transfer);
    put_color_string(scope, space, "matrix", &color.matrix);
    put_color_bool(scope, space, "fullRange", color.full_range);
    set_value(scope, object, "colorSpace", space.into());
  }
  object
}

fn put_color_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: Option<bool>,
) {
  let js = match value {
    Some(flag) => v8::Boolean::new(scope, flag).into(),
    None => v8::null(scope).into(),
  };
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let _ = object.create_data_property(scope, key.into(), js);
}

fn audio_support_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  checked: &AudioChecked,
) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  set_string(scope, object, "codec", &checked.codec);
  set_number(scope, object, "sampleRate", f64::from(checked.rate));
  set_number(
    scope,
    object,
    "numberOfChannels",
    f64::from(checked.channels),
  );
  if let Some(bytes) = &checked.description {
    set_bytes(scope, object, "description", bytes);
  }
  object
}

fn resolve_support(
  scope: &mut v8::PinScope,
  supported: bool,
  config: v8::Local<v8::Object>,
) -> Js {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Js::null(scope);
  };
  let object = v8::Object::new(scope);
  let flag: v8::Local<v8::Value> = v8::Boolean::new(scope, supported).into();
  set_value(scope, object, "supported", flag);
  set_value(scope, object, "config", config.into());
  resolver.resolve(scope, object.into());
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Js(v8::Global::new(scope, promise))
}

fn reject_support(scope: &mut v8::PinScope, error: OpError) -> Js {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Js::null(scope);
  };
  let rejected = support_error(scope, error);
  resolver.reject(scope, rejected);
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Js(v8::Global::new(scope, promise))
}

fn support_error<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  error: OpError,
) -> v8::Local<'s, v8::Value> {
  yuzuko_core::exception_value(
    scope,
    error,
    yuzuko_core::DomFallback::Undefined,
    yuzuko_core::StringFailure::Undefined,
  )
}

fn set_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let Some(text) = v8::String::new(scope, value) else {
    return;
  };
  set_value(scope, object, name, text.into());
}

fn set_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: f64,
) {
  let number: v8::Local<v8::Value> = v8::Number::new(scope, value).into();
  set_value(scope, object, name, number);
}

fn set_bytes(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  bytes: &[u8],
) {
  let buffer = array_buffer(scope, bytes.to_vec());
  set_value(scope, object, name, buffer.into());
}

fn set_value(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let _ = object.create_data_property(scope, key.into(), value);
}

struct Delivery {
  callback: Option<v8::Global<v8::Function>>,
  error: v8::Global<v8::Value>,
}

thread_local! {
  static DELIVERIES: RefCell<Vec<Delivery>> = const { RefCell::new(Vec::new()) };
}

/// Queues `error` for the next microtask, ahead of a `flush` reaction that
/// the caller attaches after `configure` returns.
fn enqueue_delivery(scope: &mut v8::PinScope, job: Delivery) {
  let Some(function) = v8::Function::new(scope, deliver_decoder) else {
    return;
  };
  DELIVERIES.with(|jobs| jobs.borrow_mut().push(job));
  scope.enqueue_microtask(function);
}

fn queue_config_error(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Function>>>,
  name: &str,
  message: &str,
) {
  let Ok(error) = dom_value(scope, name, message) else {
    return;
  };
  let callback =
    callback(scope, slot).map(|function| v8::Global::new(scope, function));
  enqueue_delivery(
    scope,
    Delivery {
      callback,
      error: v8::Global::new(scope, error),
    },
  );
}

fn deliver_decoder(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(job) = DELIVERIES.with(|jobs| {
    let mut jobs = jobs.borrow_mut();
    if jobs.is_empty() {
      None
    } else {
      Some(jobs.remove(0))
    }
  }) else {
    return;
  };
  match job.callback {
    Some(callback) => {
      if let Some(thrown) = call_decoder(scope, callback, job.error) {
        let thrown = v8::Local::new(scope, &thrown);
        yuzuko_dom::report_error(scope, thrown);
      }
    }
    None => {
      let error = v8::Local::new(scope, &job.error);
      yuzuko_dom::report_error(scope, error);
    }
  }
}

fn call_decoder(
  scope: &mut v8::PinScope,
  function: v8::Global<v8::Function>,
  argument: v8::Global<v8::Value>,
) -> Option<v8::Global<v8::Value>> {
  let receiver = yuzuko_core::global(scope);
  v8::tc_scope!(let scope, scope);
  let function = v8::Local::new(scope, &function);
  let argument = v8::Local::new(scope, &argument);
  let receiver = v8::Local::new(scope, receiver);
  if function.call(scope, receiver.into(), &[argument]).is_some() {
    None
  } else {
    scope.exception().map(|value| v8::Global::new(scope, value))
  }
}

fn dom_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
  message: &str,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  new_dom_exception(scope, name, message)
    .map(v8::Local::<v8::Value>::from)
    .ok_or_else(|| OpError::type_("DOMException is unavailable"))
}

fn rejected_promise(
  scope: &mut v8::PinScope,
  error: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Err(OpError::type_("Promise is unavailable"));
  };
  let promise = resolver.get_promise(scope);
  resolver.reject(scope, error);
  let promise: v8::Local<v8::Value> = promise.into();
  Ok(Js(v8::Global::new(scope, promise)))
}

fn reject_resolver(
  scope: &mut v8::PinScope,
  reference: v8::TracedReference<v8::PromiseResolver>,
  value: v8::Local<v8::Value>,
) {
  let Some(resolver) = traced_local(scope, &reference) else {
    return;
  };
  let resolver = yuzuko_core::op::root(scope, resolver);
  let value = yuzuko_core::op::root(scope, value);
  v8::tc_scope!(let scope, scope);
  resolver.reject(scope, value);
}

fn rejected_state(
  scope: &mut v8::PinScope,
  state: State,
  close_error: &RefCell<Option<StoredError>>,
) -> Result<Js, OpError> {
  if let Some(stored) = close_error.borrow().clone() {
    let error = dom_value(scope, stored.name, &stored.message)?;
    return rejected_promise(scope, error);
  }
  let message = if state == State::Closed {
    "The decoder is closed"
  } else {
    "The decoder is not configured"
  };
  let error = dom_value(scope, "InvalidStateError", message)?;
  rejected_promise(scope, error)
}

fn config_exception(error: DecodeError) -> (&'static str, String) {
  match error {
    DecodeError::Panic => {
      ("InvalidStateError", "The decoder panicked".to_string())
    }
    #[cfg(target_os = "macos")]
    DecodeError::Hardware(status) => (
      "NotSupportedError",
      format!(
        "The codec configuration is not supported (VideoToolbox status {status})"
      ),
    ),
    #[cfg(target_os = "windows")]
    DecodeError::Platform(_code, _step) => (
      "NotSupportedError",
      "The codec configuration is not supported".to_string(),
    ),
    DecodeError::Unsupported | DecodeError::Rejected => (
      "NotSupportedError",
      "The codec configuration is not supported".to_string(),
    ),
  }
}

fn panicked() -> OpError {
  OpError::dom("InvalidStateError", "The decoder panicked")
}

fn decoder_closed() -> OpError {
  OpError::dom("InvalidStateError", "The decoder is closed")
}

fn not_configured() -> OpError {
  OpError::dom("InvalidStateError", "The decoder is not configured")
}

pub(crate) fn closed_frame() -> OpError {
  OpError::dom("InvalidStateError", "The frame is closed")
}

fn closed_data() -> OpError {
  OpError::dom("InvalidStateError", "The audio data is closed")
}

#[cfg(all(test, target_os = "macos"))]
mod open_video_tests {
  use super::open_video;
  use crate::video::backend::{Acceleration, Codec, VideoConfig};
  use crate::worker::Worker;

  #[test]
  fn a_software_decoder_gets_a_thread() {
    for (codec, codec_string) in
      [(Codec::Av1, ""), (Codec::Vp9, "vp09.00.10.08")]
    {
      let (worker, _) = open_video(VideoConfig {
        codec,
        description: Vec::new(),
        width: 64,
        height: 64,
        acceleration: Acceleration::PreferSoftware,
        codec_string: codec_string.to_string(),
      })
      .expect("worker");
      assert!(matches!(worker, Worker::Thread(_)), "{codec:?}");
    }
  }
}

//! WebCodecs classes on `globalThis`.

use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::sync::Arc;

use yuzuko_core::op::{Js, New, OpError, host_ref, wrap_instance};
use yuzuko_core::{define_data, define_data_number, define_data_string};
use yuzuko_dom::EventTarget;
use yuzuko_image::{FramePixels, Raster};
use yuzuko_macros::op;
use yuzuko_winter::{array_buffer, buffer_source};

use crate::audio::{AudioBackend, AudioCodec};
use crate::decoder::{
  Control, Decoder, DecoderCore, PANICKED, State, UNSUPPORTED_CONFIG, panicked,
};
use crate::error::DecodeError;
use crate::store::ByteStore;
use crate::video::backend::{
  Acceleration, Codec, Picture, VideoBackend, VideoConfig,
};
use crate::video::layout::{
  FrameColor, FrameData, frame_from_av1, frame_from_raster, frame_from_vp9,
};
use crate::worker::Worker;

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
    Js::new(scope, object)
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
  let text = yuzuko_core::to_string(scope, value)?;
  if allowed.iter().any(|item| *item == text) {
    Ok(Some(text))
  } else {
    Err(OpError::type_(format!("The {name} is invalid")))
  }
}

fn color_member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  let value = yuzuko_core::dictionary_member(scope, object, name)?;
  Ok(value.filter(|value| !value.is_null()))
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
  define_data(scope, object, name, js);
}

/// `EncodedVideoChunk` and `EncodedAudioChunk` have the same members.
macro_rules! encoded_chunk {
  ($name:ident, $class:literal) => {
    pub struct $name {
      key: bool,
      timestamp: i64,
      duration: Option<f64>,
      data: ByteStore,
    }

    unsafe impl v8::cppgc::GarbageCollected for $name {
      fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

      fn get_name(&self) -> &'static std::ffi::CStr {
        $class
      }
    }

    #[op]
    impl $name {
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
        if self.key { "key" } else { "delta" }.to_string()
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

    impl $name {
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
  };
}

encoded_chunk!(EncodedVideoChunk, c"EncodedVideoChunk");
encoded_chunk!(EncodedAudioChunk, c"EncodedAudioChunk");

pub(crate) struct QueuedVideoChunk {
  bytes: ByteStore,
  timestamp: f64,
  duration: Option<f64>,
}

#[repr(C)]
pub struct VideoDecoder {
  base: EventTarget,
  core: DecoderCore<Self>,
  /// Timestamp and duration of each decoded chunk whose frame has not come
  /// out yet. A hardware decoder may hold a frame until `flush`, and it
  /// outputs frames in presentation order, so each frame takes the earliest.
  pending: RefCell<Vec<(f64, Option<f64>)>>,
  /// True until a key chunk has been queued for this configuration.
  key_required: Cell<bool>,
  /// `VideoDecoderConfig.rotation`, applied to each output frame.
  rotation: Cell<u16>,
  /// `VideoDecoderConfig.flip`, applied after `rotation`.
  flip: Cell<bool>,
}

unsafe impl v8::cppgc::GarbageCollected for VideoDecoder {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    self.core.trace(visitor);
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
      core: DecoderCore::new(scope, output, error),
      pending: RefCell::new(Vec::new()),
      key_required: Cell::new(true),
      rotation: Cell::new(0),
      flip: Cell::new(false),
    })
  }

  #[getter]
  fn state(&self) -> String {
    self.core.state().name().to_string()
  }

  #[getter]
  fn decode_queue_size(&self) -> u32 {
    self.core.queue_size()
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
    self.core.ensure_open()?;
    let checked = check_video(scope, config)?;
    self.restart(scope, this)?;
    self.key_required.set(true);
    let Some(config) = video_open_config(&checked) else {
      self.reject_config(scope);
      return Ok(());
    };
    let Some((worker, open)) = open_video(config) else {
      return Err(panicked());
    };
    self.rotation.set(checked.rotation);
    self.flip.set(checked.flip);
    self.open_session(scope, this, worker, open);
    Ok(())
  }

  fn decode(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    chunk: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.core.ensure_configured()?;
    let (key, bytes, timestamp, duration) = video_chunk(scope, chunk)?;
    if self.key_required.get() && !key {
      return Err(OpError::dom("DataError", "A key frame is required"));
    }
    if key {
      self.key_required.set(false);
    }
    let chunk = QueuedVideoChunk {
      bytes,
      timestamp,
      duration,
    };
    self.enqueue_chunk(scope, this, chunk);
    Ok(())
  }

  #[promise]
  fn flush(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<Js, OpError> {
    if self.core.state() == State::Configured {
      // WebCodecs sets [[key chunk required]] before the promise is returned.
      // Chunks already queued were accepted and stay queued.
      self.key_required.set(true);
    }
    self.enqueue_flush(scope, this)
  }

  fn reset(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.reset_decoder(scope, this)?;
    self.key_required.set(true);
    Ok(())
  }

  fn close(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.close_decoder(scope, this)
  }
}

impl VideoDecoder {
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
}

impl Decoder for VideoDecoder {
  type Backend = VideoBackend;
  type Chunk = QueuedVideoChunk;
  type Change = Infallible;
  type Timing = (f64, Option<f64>);
  type Output = Vec<Picture>;

  fn core(&self) -> &DecoderCore<Self> {
    &self.core
  }

  fn decode_chunk(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    chunk: QueuedVideoChunk,
  ) {
    let bytes = chunk.bytes.to_vec();
    let timing = Some((chunk.timestamp, chunk.duration));
    self.call(scope, this, timing, None, move |backend| {
      backend.decode(&bytes)
    });
  }

  fn change(
    &self,
    _scope: &mut v8::PinScope,
    _this: v8::Local<v8::Object>,
    change: Infallible,
  ) {
    match change {}
  }

  fn flush_backend(
    backend: &mut VideoBackend,
  ) -> Result<Vec<Picture>, DecodeError> {
    backend.flush()
  }

  fn emit(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    timing: Option<(f64, Option<f64>)>,
    frames: Vec<Picture>,
  ) -> bool {
    self.pending.borrow_mut().extend(timing);
    frames.into_iter().all(|picture| {
      let (timestamp, duration) = self.next_timing();
      self.deliver(scope, this, |scope| {
        let _ = VideoFrame::template(scope);
        let mut data = match picture {
          Picture::Raster(raster) => frame_from_raster(&raster),
          Picture::Rav1d(picture) => frame_from_av1(picture),
          Picture::Vp9(picture) => frame_from_vp9(picture),
        };
        apply_orientation(&mut data, self.rotation.get(), self.flip.get());
        let frame = VideoFrame::from_data(data, timestamp, duration);
        let frame: v8::Local<v8::Value> =
          unsafe { wrap_instance(scope, frame) }.into();
        v8::Global::new(scope, frame)
      })
    })
  }

  fn decode_failure(error: &DecodeError) -> String {
    match error {
      #[cfg(target_os = "macos")]
      DecodeError::Hardware(status) => {
        format!("The frame could not be decoded (VideoToolbox status {status})")
      }
      _ => "The frame could not be decoded".to_string(),
    }
  }

  fn clear_timings(&self) {
    self.pending.borrow_mut().clear();
  }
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

pub(crate) struct QueuedAudioChunk {
  bytes: ByteStore,
  timestamp: f64,
}

/// A configuration that `configure` checked.
pub(crate) struct AudioSetup {
  codec: Option<AudioCodec>,
  description: Vec<u8>,
  rate: u32,
  channels: u32,
}

/// A `configure` on a decoder that is already configured.
pub(crate) enum AudioChange {
  /// Outputs what the codec still holds before another one replaces it.
  Drain,
  Configure(AudioSetup),
}

#[repr(C)]
pub struct AudioDecoder {
  base: EventTarget,
  core: DecoderCore<Self>,
}

unsafe impl v8::cppgc::GarbageCollected for AudioDecoder {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    self.core.trace(visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioDecoder"
  }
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
      core: DecoderCore::new(scope, output, error),
    })
  }

  #[getter]
  fn state(&self) -> String {
    self.core.state().name().to_string()
  }

  #[getter]
  fn decode_queue_size(&self) -> u32 {
    self.core.queue_size()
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
    self.core.ensure_open()?;
    let checked = check_audio(scope, config)?;
    // A getter of the config may have closed the decoder.
    self.core.ensure_open()?;
    let setup = AudioSetup {
      codec: audio_codec(&checked.codec),
      description: checked.description.clone().unwrap_or_default(),
      rate: checked.rate,
      channels: checked.channels,
    };
    // A configured decoder finishes the queued work first. `reset` drops it.
    if self.core.state() == State::Configured {
      let messages = [AudioChange::Drain, AudioChange::Configure(setup)];
      self.enqueue(scope, this, messages.map(Control::Change));
      return Ok(());
    }
    self.restart(scope, this)?;
    let Some(codec) = setup.codec else {
      self.reject_config(scope);
      return Ok(());
    };
    if !self.open(scope, this, codec, setup) {
      return Err(panicked());
    }
    Ok(())
  }

  fn decode(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    chunk: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    self.core.ensure_configured()?;
    let (bytes, timestamp) = audio_chunk(scope, chunk)?;
    self.enqueue_chunk(scope, this, QueuedAudioChunk { bytes, timestamp });
    Ok(())
  }

  #[promise]
  fn flush(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<Js, OpError> {
    self.enqueue_flush(scope, this)
  }

  fn reset(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.reset_decoder(scope, this)
  }

  fn close(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    self.close_decoder(scope, this)
  }
}

impl AudioDecoder {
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
    self.open_session(scope, this, worker, move |backend| {
      AudioBackend::open(codec, &setup.description, setup.rate, setup.channels)
        .map(|open| *backend = Some(open))
    });
    true
  }
}

impl Decoder for AudioDecoder {
  type Backend = AudioBackend;
  type Chunk = QueuedAudioChunk;
  type Change = AudioChange;
  type Timing = ();
  type Output = Option<crate::audio::Pcm>;

  fn core(&self) -> &DecoderCore<Self> {
    &self.core
  }

  fn decode_chunk(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    chunk: QueuedAudioChunk,
  ) {
    let bytes = chunk.bytes.to_vec();
    let timestamp = chunk.timestamp;
    self.call(scope, this, None, None, move |backend| {
      backend.decode(&bytes, timestamp)
    });
  }

  fn change(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    change: AudioChange,
  ) {
    let setup = match change {
      AudioChange::Drain => {
        self.call(scope, this, None, None, AudioBackend::flush);
        return;
      }
      AudioChange::Configure(setup) => setup,
    };
    let Some(codec) = setup.codec else {
      self.fail(scope, this, "NotSupportedError", UNSUPPORTED_CONFIG);
      return;
    };
    if !self.open(scope, this, codec, setup) {
      self.fail(scope, this, "InvalidStateError", PANICKED);
    }
  }

  fn flush_backend(
    backend: &mut AudioBackend,
  ) -> Result<Self::Output, DecodeError> {
    backend.flush()
  }

  fn emit(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    _timing: Option<()>,
    output: Self::Output,
  ) -> bool {
    let Some(pcm) = output else {
      return true;
    };
    self.deliver(scope, this, |scope| {
      let _ = AudioData::template(scope);
      let data = AudioData::from_stored(pcm.channels, pcm.rate, pcm.timestamp);
      let data: v8::Local<v8::Value> =
        unsafe { wrap_instance(scope, data) }.into();
      v8::Global::new(scope, data)
    })
  }

  fn decode_failure(_error: &DecodeError) -> String {
    "The audio could not be decoded".to_string()
  }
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

pub(crate) fn chunk_duration(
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
    let item = yuzuko_core::op::get_index(scope, array.into(), index)?;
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

pub(crate) fn required_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<String, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Err(OpError::type_(format!("{name} is required")));
  };
  yuzuko_core::to_string(scope, value)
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

pub(crate) fn required_u32(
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

fn acceleration_hint(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  let text = yuzuko_core::to_string(scope, value)?;
  match text.as_str() {
    "no-preference" | "prefer-hardware" | "prefer-software" => Ok(text),
    _ => Err(OpError::type_("hardwareAcceleration is not supported")),
  }
}

fn video_support_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  checked: &VideoChecked,
) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  define_data_string(scope, object, "codec", &checked.codec);
  if let Some(bytes) = &checked.description {
    set_bytes(scope, object, "description", bytes);
  }
  if let Some(width) = checked.width {
    define_data_number(scope, object, "codedWidth", f64::from(width));
  }
  if let Some(height) = checked.height {
    define_data_number(scope, object, "codedHeight", f64::from(height));
  }
  if let Some(width) = checked.display_width {
    define_data_number(scope, object, "displayAspectWidth", f64::from(width));
  }
  if let Some(height) = checked.display_height {
    define_data_number(scope, object, "displayAspectHeight", f64::from(height));
  }
  if let Some(hint) = &checked.acceleration {
    define_data_string(scope, object, "hardwareAcceleration", hint);
  }
  define_data_number(scope, object, "rotation", f64::from(checked.rotation));
  define_data(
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
    define_data(scope, object, "colorSpace", space.into());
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
  define_data(scope, object, name, js);
}

fn audio_support_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  checked: &AudioChecked,
) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  define_data_string(scope, object, "codec", &checked.codec);
  define_data_number(scope, object, "sampleRate", f64::from(checked.rate));
  define_data_number(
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
  define_data(scope, object, "supported", flag);
  define_data(scope, object, "config", config.into());
  resolver.resolve(scope, object.into());
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Js::new(scope, promise)
}

fn reject_support(scope: &mut v8::PinScope, error: OpError) -> Js {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Js::null(scope);
  };
  let rejected = support_error(scope, error);
  resolver.reject(scope, rejected);
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Js::new(scope, promise)
}

pub(crate) fn support_error<'s>(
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

fn set_bytes(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  bytes: &[u8],
) {
  let buffer = array_buffer(scope, bytes.to_vec());
  define_data(scope, object, name, buffer.into());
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

//! `ImageDecoder`, `ImageTrackList`, and `ImageTrack`.
//!
//! Still images use the same pure-Rust decoders as `createImageBitmap`.
//! An animated PNG, WebP, JPEG XL, or GIF keeps every frame. An animated
//! AVIF may expose a still track and a sequence. `createImageBitmap` still
//! uses the still primary, or the first sequence sample when that item is
//! absent.

use std::cell::{Cell, RefCell};

use yuzuko_core::op::{Js, OpError, OpException, host_ref, traced};
use yuzuko_core::rust_string;
use yuzuko_image::rav1d::Av1Picture;
use yuzuko_image::{
  ImageDecodeError, PixelError, Raster, decode_frames, orient,
};
use yuzuko_macros::op;
use yuzuko_winter::buffer_source;

use crate::classes::{VideoFrame, detach_transfer_list, idl_string};

pub struct ImageDecoder {
  mime: String,
  to_srgb: bool,
  desired_width: Option<u32>,
  desired_height: Option<u32>,
  prefer_animation: Option<bool>,
  closed: Cell<bool>,
  selected: Cell<bool>,
  /// Every encoded byte has arrived. This is not "the decode finished".
  data_complete: Cell<bool>,
  ready: Cell<bool>,
  settled: Cell<bool>,
  generation: Cell<u64>,
  bytes: RefCell<Vec<u8>>,
  album: RefCell<Option<Album>>,
  /// `-1` when no track is selected.
  selected_index: Cell<i32>,
  error_name: RefCell<Option<&'static str>>,
  error_message: RefCell<Option<String>>,
  completed: RefCell<Option<v8::TracedReference<v8::Promise>>>,
  tracks_ready: RefCell<Option<v8::TracedReference<v8::Promise>>>,
  tracks: RefCell<Option<v8::TracedReference<v8::Object>>>,
  track_objects: RefCell<Vec<v8::TracedReference<v8::Object>>>,
  completed_resolver: RefCell<Option<v8::Global<v8::PromiseResolver>>>,
  tracks_resolver: RefCell<Option<v8::Global<v8::PromiseResolver>>>,
  waiters: RefCell<Vec<Waiter>>,
  stream: RefCell<Option<v8::Global<v8::Object>>>,
  self_object: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

struct Waiter {
  index: u32,
  resolver: v8::Global<v8::PromiseResolver>,
}

struct SequenceFrame {
  raster: Raster,
  yuv: Option<Av1Picture>,
  duration_us: Option<f64>,
}

struct Sequence {
  frames: Vec<SequenceFrame>,
  animated: bool,
  repetition: f64,
}

unsafe impl v8::cppgc::GarbageCollected for ImageDecoder {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_promise(&self.completed, visitor);
    trace_promise(&self.tracks_ready, visitor);
    trace_object(&self.tracks, visitor);
    if let Ok(tracks) = self.track_objects.try_borrow() {
      for track in tracks.iter() {
        visitor.trace(track);
      }
    }
    trace_object(&self.self_object, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"ImageDecoder"
  }
}

pub struct ImageTrackList {
  decoder: v8::TracedReference<v8::Object>,
}

unsafe impl v8::cppgc::GarbageCollected for ImageTrackList {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(&self.decoder);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"ImageTrackList"
  }
}

pub struct ImageTrack {
  decoder: v8::TracedReference<v8::Object>,
  index: u32,
}

unsafe impl v8::cppgc::GarbageCollected for ImageTrack {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(&self.decoder);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"ImageTrack"
  }
}

#[op]
impl ImageDecoder {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let init = dictionary(scope, args.get(0))?;
    let mime = required_string(scope, init, "type")?;
    let Some(data) = member(scope, init, "data")? else {
      return Err(OpError::type_("data is required"));
    };
    let data = yuzuko_core::op::root(scope, data);
    let to_srgb = color_space_conversion(scope, init)?;
    let prefer_animation = optional_bool(scope, init, "preferAnimation")?;
    let desired_width = optional_ulong(scope, init, "desiredWidth")?;
    let desired_height = optional_ulong(scope, init, "desiredHeight")?;
    if desired_width == Some(0) {
      return Err(OpError::type_("desiredWidth is out of range"));
    }
    if desired_height == Some(0) {
      return Err(OpError::type_("desiredHeight is out of range"));
    }
    if detached_source(scope, data) {
      return Err(OpError::type_("data is detached"));
    }
    let bytes = buffer_source(scope, data)?;
    let stream = if bytes.is_none() && is_readable_stream(scope, data) {
      let object = v8::Local::<v8::Object>::try_from(data)
        .map_err(|_| OpError::type_("data is not a ReadableStream"))?;
      Some(v8::Global::new(scope, object))
    } else if bytes.is_none() {
      return Err(OpError::type_(
        "data is not a BufferSource or ReadableStream",
      ));
    } else {
      None
    };
    if bytes.as_ref().is_some_and(|bytes| bytes.is_empty()) {
      return Err(OpError::type_("data is empty"));
    }
    detach_transfer_list(scope, init)?;
    let supported = supported_type(&mime);
    Ok(Self {
      mime,
      to_srgb,
      desired_width,
      desired_height,
      prefer_animation,
      closed: Cell::new(false),
      selected: Cell::new(true),
      data_complete: Cell::new(bytes.is_some()),
      ready: Cell::new(false),
      settled: Cell::new(false),
      generation: Cell::new(0),
      bytes: RefCell::new(bytes.unwrap_or_default()),
      album: RefCell::new(None),
      selected_index: Cell::new(0),
      error_name: RefCell::new(if supported {
        None
      } else {
        Some("NotSupportedError")
      }),
      error_message: RefCell::new(if supported {
        None
      } else {
        Some("The image type is not supported".to_string())
      }),
      completed: RefCell::new(None),
      tracks_ready: RefCell::new(None),
      tracks: RefCell::new(None),
      track_objects: RefCell::new(Vec::new()),
      completed_resolver: RefCell::new(None),
      tracks_resolver: RefCell::new(None),
      waiters: RefCell::new(Vec::new()),
      stream: RefCell::new(stream),
      self_object: RefCell::new(None),
    })
  }

  #[construct_hook]
  fn finish(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
  ) -> Result<(), OpError> {
    let completed = promise_pair(scope)?;
    let tracks_ready = promise_pair(scope)?;
    *self.completed.borrow_mut() = Some(traced(scope, completed.0));
    *self.completed_resolver.borrow_mut() =
      Some(v8::Global::new(scope, completed.1));
    *self.tracks_ready.borrow_mut() = Some(traced(scope, tracks_ready.0));
    *self.tracks_resolver.borrow_mut() =
      Some(v8::Global::new(scope, tracks_ready.1));

    let list_host = ImageTrackList::new(scope, object);
    let list = unsafe { yuzuko_core::op::wrap_instance(scope, list_host) };
    *self.tracks.borrow_mut() = Some(traced(scope, list));
    *self.self_object.borrow_mut() = Some(traced(scope, object));

    if self.error_name.borrow().is_some() {
      self.stream.borrow_mut().take();
      // Reject after this turn so the caller can attach to `completed`.
      defer(scope, object, on_deferred_settle);
      return Ok(());
    }
    if let Some(stream) = self.stream.borrow_mut().take() {
      let stream = v8::Local::new(scope, stream);
      pull_stream(scope, object, stream.into());
    } else {
      self.spawn_decode(scope, object);
    }
    Ok(())
  }

  #[getter]
  #[rename("type")]
  fn image_type(&self) -> String {
    self.mime.clone()
  }

  #[getter]
  fn complete(&self) -> bool {
    self.data_complete.get()
  }

  #[getter]
  #[promise]
  fn completed(&self, scope: &mut v8::PinScope) -> Js {
    stored_promise(scope, &self.completed)
  }

  #[getter]
  fn tracks(&self, scope: &mut v8::PinScope) -> Js {
    stored_object(scope, &self.tracks)
  }

  #[promise]
  fn decode(
    &self,
    scope: &mut v8::PinScope,
    options: Option<v8::Local<v8::Value>>,
  ) -> Js {
    let index = match frame_index(scope, options) {
      Ok(index) => index,
      Err(error) => return rejected_error(scope, error),
    };
    if self.closed.get() {
      return rejected_error(scope, closed_error());
    }
    if let Some(name) = *self.error_name.borrow() {
      let message = self.error_message.borrow().clone().unwrap_or_default();
      return rejected_error(scope, OpError::dom(name, message));
    }
    if self.ready.get() {
      return self.finish_decode(scope, index);
    }
    let Some(resolver) = v8::PromiseResolver::new(scope) else {
      return Js::null(scope);
    };
    let promise = resolver.get_promise(scope);
    self.waiters.borrow_mut().push(Waiter {
      index,
      resolver: v8::Global::new(scope, resolver),
    });
    let promise: v8::Local<v8::Value> = promise.into();
    Js(v8::Global::new(scope, promise))
  }

  #[static_method]
  #[promise]
  #[length(1)]
  fn is_type_supported(scope: &mut v8::PinScope, mime: String) -> Js {
    let Some(resolver) = v8::PromiseResolver::new(scope) else {
      return Js::null(scope);
    };
    let value: v8::Local<v8::Value> =
      v8::Boolean::new(scope, supported_type(&mime)).into();
    resolver.resolve(scope, value);
    let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
    Js(v8::Global::new(scope, promise))
  }

  fn reset(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if self.closed.get() {
      return Err(closed_error());
    }
    self.generation.set(self.generation.get().wrapping_add(1));
    self.reject_waiters(scope, abort_error());
    if self.data_complete.get()
      && self.album.borrow().is_none()
      && self.error_name.borrow().is_none()
      && let Some(object) = self
        .self_object
        .borrow()
        .as_ref()
        .and_then(|reference| yuzuko_core::op::traced_local(scope, reference))
    {
      self.spawn_decode(scope, object);
    }
    Ok(())
  }

  fn close(&self, scope: &mut v8::PinScope) {
    if self.closed.get() {
      return;
    }
    self.closed.set(true);
    self.generation.set(self.generation.get().wrapping_add(1));
    self.bytes.borrow_mut().clear();
    *self.album.borrow_mut() = None;
    self.reject_waiters(scope, closed_error());
    if !self.settled.get() {
      self.fail("InvalidStateError", "The decoder is closed");
      self.settle_metadata(scope);
    }
  }
}

impl ImageDecoder {
  fn spawn_decode(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
  ) {
    let bytes = self.bytes.borrow().clone();
    let to_srgb = self.to_srgb;
    let generation = self.generation.get();
    let handle = v8::Global::new(scope, object);
    yuzuko_core::spawn(
      move || decode_album(bytes, to_srgb),
      move |scope, result| {
        let object = v8::Local::new(scope, handle);
        let Some(host) = (unsafe { host_ref::<ImageDecoder>(scope, object) })
        else {
          return;
        };
        host.get().on_decoded(scope, object, generation, result);
      },
    );
  }

  fn on_decoded(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
    generation: u64,
    result: Result<Result<Album, String>, ()>,
  ) {
    if self.closed.get() || generation != self.generation.get() {
      return;
    }
    match result {
      Ok(Ok(mut album)) => {
        for track in &mut album.tracks {
          if let Err(message) =
            scale_sequence(track, self.desired_width, self.desired_height)
          {
            self.fail("EncodingError", &message);
            self.settle_metadata(scope);
            return;
          }
        }
        let preferred = preferred_track(self.prefer_animation, &album.tracks);
        if self.selected.get() {
          self.selected_index.set(preferred);
        } else {
          self.selected_index.set(-1);
        }
        let count = u32::try_from(album.tracks.len()).unwrap_or(u32::MAX);
        *self.album.borrow_mut() = Some(album);
        self.ready.set(true);
        if let Some(list) =
          self.tracks.borrow().as_ref().and_then(|reference| {
            yuzuko_core::op::traced_local(scope, reference)
          })
        {
          let mut objects = Vec::new();
          for index in 0..count {
            let host = ImageTrack::new(scope, object, index);
            // The track class was installed with this realm.
            let track = unsafe { yuzuko_core::op::wrap_instance(scope, host) };
            let _ =
              yuzuko_core::define_element(scope, list, index, track.into());
            objects.push(traced(scope, track));
          }
          *self.track_objects.borrow_mut() = objects;
        }
        self.settle_metadata(scope);
        self.flush_waiters(scope);
      }
      Ok(Err(message)) => {
        self.fail("EncodingError", &message);
        self.settle_metadata(scope);
        self.reject_waiters(scope, OpError::dom("EncodingError", message));
      }
      Err(()) => {
        let message = "The source image could not be decoded".to_string();
        self.fail("EncodingError", &message);
        self.settle_metadata(scope);
        self.reject_waiters(scope, OpError::dom("EncodingError", message));
      }
    }
    let _ = object;
  }

  fn finish_decode(&self, scope: &mut v8::PinScope, index: u32) -> Js {
    if !self.selected.get() {
      return rejected_error(
        scope,
        OpError::dom("InvalidStateError", "No track is selected"),
      );
    }
    let (raster, yuv, timestamp, duration) = match self.frame_at(index) {
      Ok(frame) => frame,
      Err(error) => return rejected_error(scope, error),
    };
    resolve_frame(scope, raster, yuv, timestamp, duration)
  }

  fn frame_at(
    &self,
    index: u32,
  ) -> Result<(Raster, Option<Av1Picture>, f64, Option<f64>), OpError> {
    let borrowed = self.album.borrow();
    let Some(album) = borrowed.as_ref() else {
      return Err(OpError::dom(
        "EncodingError",
        "The source image could not be decoded",
      ));
    };
    let track_index = self.selected_index.get();
    if track_index < 0 {
      return Err(OpError::dom("InvalidStateError", "No track is selected"));
    }
    let Some(sequence) = album.tracks.get(track_index as usize) else {
      return Err(OpError::dom(
        "EncodingError",
        "The source image could not be decoded",
      ));
    };
    let Some(frame) = sequence.frames.get(index as usize) else {
      return Err(OpError::range("The frame index is out of range"));
    };
    let mut timestamp = 0.0;
    for earlier in &sequence.frames[..index as usize] {
      timestamp += earlier.duration_us.unwrap_or(0.0);
    }
    Ok((
      frame.raster.clone(),
      frame.yuv.clone(),
      timestamp,
      frame.duration_us,
    ))
  }

  fn flush_waiters(&self, scope: &mut v8::PinScope) {
    let waiters = std::mem::take(&mut *self.waiters.borrow_mut());
    for waiter in waiters {
      let resolver = v8::Local::new(scope, waiter.resolver);
      if self.closed.get() {
        reject_with(scope, resolver, closed_error());
        continue;
      }
      if !self.selected.get() {
        reject_with(
          scope,
          resolver,
          OpError::dom("InvalidStateError", "No track is selected"),
        );
        continue;
      }
      let (raster, yuv, timestamp, duration) = match self.frame_at(waiter.index)
      {
        Ok(frame) => frame,
        Err(error) => {
          reject_with(scope, resolver, error);
          continue;
        }
      };
      let frame = unsafe {
        yuzuko_core::op::wrap_instance(
          scope,
          host_frame(raster, yuv, timestamp, duration),
        )
      };
      let result = decode_result(scope, frame);
      resolver.resolve(scope, result.into());
    }
  }

  fn reject_waiters(&self, scope: &mut v8::PinScope, error: OpError) {
    let waiters = std::mem::take(&mut *self.waiters.borrow_mut());
    for waiter in waiters {
      let resolver = v8::Local::new(scope, waiter.resolver);
      reject_with(scope, resolver, error.clone_error());
    }
  }

  fn settle_metadata(&self, scope: &mut v8::PinScope) {
    if self.settled.get() {
      return;
    }
    self.settled.set(true);
    let undefined: v8::Local<v8::Value> = v8::undefined(scope).into();
    if let Some(name) = *self.error_name.borrow() {
      let message = self.error_message.borrow().clone().unwrap_or_default();
      let error = if name == "TypeError" {
        OpError::type_(message)
      } else {
        OpError::dom(name, message)
      };
      if let Some(resolver) = self.completed_resolver.borrow_mut().take() {
        reject_with(
          scope,
          v8::Local::new(scope, resolver),
          error.clone_error(),
        );
      }
      if let Some(resolver) = self.tracks_resolver.borrow_mut().take() {
        reject_with(scope, v8::Local::new(scope, resolver), error);
      }
      return;
    }
    if let Some(resolver) = self.completed_resolver.borrow_mut().take() {
      v8::Local::new(scope, resolver).resolve(scope, undefined);
    }
    if let Some(resolver) = self.tracks_resolver.borrow_mut().take() {
      v8::Local::new(scope, resolver).resolve(scope, undefined);
    }
  }

  fn fail(&self, name: &'static str, message: &str) {
    *self.error_name.borrow_mut() = Some(name);
    *self.error_message.borrow_mut() = Some(message.to_string());
  }

  fn append_chunk(&self, bytes: &[u8]) {
    if !self.closed.get() {
      self.bytes.borrow_mut().extend_from_slice(bytes);
    }
  }

  fn note_complete(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
  ) {
    if self.closed.get() || self.data_complete.get() {
      return;
    }
    self.data_complete.set(true);
    if self.error_name.borrow().is_none() {
      self.spawn_decode(scope, object);
    }
  }
}

#[op]
impl ImageTrackList {
  #[getter]
  #[promise]
  fn ready(&self, scope: &mut v8::PinScope) -> Js {
    let Some(decoder) = open_decoder(scope, &self.decoder) else {
      return Js::null(scope);
    };
    decoder.get().tracks_promise(scope)
  }

  #[getter]
  fn length(&self, scope: &mut v8::PinScope) -> u32 {
    track_count(scope, &self.decoder)
  }

  #[getter]
  fn selected_index(&self, scope: &mut v8::PinScope) -> i32 {
    let Some(decoder) = open_decoder(scope, &self.decoder) else {
      return -1;
    };
    let decoder = decoder.get();
    if decoder.ready.get()
      && decoder.selected.get()
      && decoder.error_name.borrow().is_none()
    {
      decoder.selected_index.get()
    } else {
      -1
    }
  }

  #[getter]
  fn selected_track(&self, scope: &mut v8::PinScope) -> Js {
    let Some(decoder) = open_decoder(scope, &self.decoder) else {
      return Js::null(scope);
    };
    let decoder = decoder.get();
    if !decoder.ready.get()
      || !decoder.selected.get()
      || decoder.error_name.borrow().is_some()
    {
      return Js::null(scope);
    }
    let index = decoder.selected_index.get();
    if index < 0 {
      return Js::null(scope);
    }
    match track_at(scope, &self.decoder, index as u32) {
      Some(track) => {
        let value: v8::Local<v8::Value> = track.into();
        Js(v8::Global::new(scope, value))
      }
      None => Js::null(scope),
    }
  }

  /// The track at `index` when decoding succeeded, including a deselected one.
  fn item(&self, scope: &mut v8::PinScope, index: u32) -> Js {
    match track_at(scope, &self.decoder, index) {
      Some(track) => {
        let value: v8::Local<v8::Value> = track.into();
        Js(v8::Global::new(scope, value))
      }
      None => Js::null(scope),
    }
  }
}

impl ImageTrackList {
  fn new(scope: &mut v8::PinScope, decoder: v8::Local<v8::Object>) -> Self {
    Self {
      decoder: traced(scope, decoder),
    }
  }
}

pub(crate) fn install_image_track_list(scope: &mut v8::PinScope) {
  install_image_track_list_indices(scope);
  ImageTrackList::install(scope);
  install_image_track_list_iterator(scope);
}

fn install_image_track_list_indices(scope: &mut v8::PinScope) {
  // `GetFunction` instantiates the template. `SetHandler` after that is a V8
  // fatal, and later realms reuse the isolate-cached template.
  if yuzuko_core::op::cached_template::<ImageTrackList>(scope).is_some() {
    return;
  }
  let templ = ImageTrackList::template(scope);
  templ.instance_template(scope).set_indexed_property_handler(
    v8::IndexedPropertyHandlerConfiguration::new()
      .getter(image_track_list_get_index)
      .query(image_track_list_query_index)
      .setter(image_track_list_set_index)
      .deleter(image_track_list_delete_index)
      .enumerator(image_track_list_enumerate)
      .flags(v8::PropertyHandlerFlags::HAS_NO_SIDE_EFFECT),
  );
}

fn install_image_track_list_iterator(scope: &mut v8::PinScope) {
  let templ = ImageTrackList::template(scope);
  let Some(ctor) = templ.get_function(scope) else {
    return;
  };
  let Some(key) = v8::String::new(scope, "prototype") else {
    return;
  };
  let Some(prototype) = ctor.get(scope, key.into()) else {
    return;
  };
  let Ok(prototype) = v8::Local::<v8::Object>::try_from(prototype) else {
    return;
  };
  let Some(function) = v8::Function::new(scope, image_track_list_iterator)
  else {
    return;
  };
  let symbol = v8::Symbol::get_iterator(scope);
  let _ = prototype.define_own_property(
    scope,
    symbol.into(),
    function.into(),
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn image_track_list_iterator(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(host) = (unsafe { host_ref::<ImageTrackList>(scope, args.this()) })
  else {
    OpException::throw(OpError::type_("illegal invocation"), scope);
    return;
  };
  let count = track_count(scope, &host.get().decoder);
  let array = v8::Array::new(scope, i32::try_from(count).unwrap_or(i32::MAX));
  for index in 0..count {
    if let Some(track) = track_at(scope, &host.get().decoder, index) {
      yuzuko_core::define_element(scope, array.into(), index, track.into());
    }
  }
  let symbol = v8::Symbol::get_iterator(scope);
  if let Some(next) = array.get(scope, symbol.into())
    && let Ok(next) = v8::Local::<v8::Function>::try_from(next)
    && let Some(iterator) = next.call(scope, array.into(), &[])
  {
    ret.set(iterator);
  }
}

fn track_count(
  scope: &mut v8::PinScope,
  decoder: &v8::TracedReference<v8::Object>,
) -> u32 {
  let Some(decoder) = open_decoder(scope, decoder) else {
    return 0;
  };
  let decoder = decoder.get();
  if !decoder.ready.get() || decoder.error_name.borrow().is_some() {
    return 0;
  }
  u32::try_from(decoder.track_objects.borrow().len()).unwrap_or(u32::MAX)
}

fn track_at<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  decoder: &v8::TracedReference<v8::Object>,
  index: u32,
) -> Option<v8::Local<'s, v8::Object>> {
  let decoder = open_decoder(scope, decoder)?;
  let decoder = decoder.get();
  if !decoder.ready.get() || decoder.error_name.borrow().is_some() {
    return None;
  }
  let objects = decoder.track_objects.borrow();
  let reference = objects.get(index as usize)?;
  yuzuko_core::op::traced_local(scope, reference)
}

fn image_track_list_count(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> u32 {
  unsafe { host_ref::<ImageTrackList>(scope, object) }
    .map(|host| track_count(scope, &host.get().decoder))
    .unwrap_or(0)
}

fn image_track_list_get_index(
  scope: &mut v8::PinScope,
  index: u32,
  args: v8::PropertyCallbackArguments,
  mut ret: v8::ReturnValue<v8::Value>,
) -> v8::Intercepted {
  let Some(host) =
    (unsafe { host_ref::<ImageTrackList>(scope, args.holder()) })
  else {
    return v8::Intercepted::kNo;
  };
  let Some(track) = track_at(scope, &host.get().decoder, index) else {
    return v8::Intercepted::kNo;
  };
  ret.set(track.into());
  v8::Intercepted::kYes
}

fn image_track_list_query_index(
  scope: &mut v8::PinScope,
  index: u32,
  args: v8::PropertyCallbackArguments,
  mut ret: v8::ReturnValue<v8::Integer>,
) -> v8::Intercepted {
  if index >= image_track_list_count(scope, args.holder()) {
    return v8::Intercepted::kNo;
  }
  // `PropertyAttribute::READ_ONLY`: enumerable and configurable, not writable.
  ret.set_int32(1);
  v8::Intercepted::kYes
}

fn image_track_list_reject_index(
  scope: &mut v8::PinScope,
  index: u32,
  args: v8::PropertyCallbackArguments,
  mut ret: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
  if index >= image_track_list_count(scope, args.holder()) {
    return v8::Intercepted::kNo;
  }
  ret.set_bool(false);
  v8::Intercepted::kYes
}

fn image_track_list_set_index(
  scope: &mut v8::PinScope,
  index: u32,
  _value: v8::Local<v8::Value>,
  args: v8::PropertyCallbackArguments,
  ret: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
  image_track_list_reject_index(scope, index, args, ret)
}

fn image_track_list_delete_index(
  scope: &mut v8::PinScope,
  index: u32,
  args: v8::PropertyCallbackArguments,
  ret: v8::ReturnValue<v8::Boolean>,
) -> v8::Intercepted {
  image_track_list_reject_index(scope, index, args, ret)
}

fn image_track_list_enumerate(
  scope: &mut v8::PinScope,
  args: v8::PropertyCallbackArguments,
  mut ret: v8::ReturnValue<v8::Array>,
) {
  let count = image_track_list_count(scope, args.holder());
  let indices: Vec<v8::Local<v8::Value>> = (0..count)
    .map(|index| v8::Integer::new_from_unsigned(scope, index).into())
    .collect();
  ret.set(v8::Array::new_with_elements(scope, &indices));
}

#[op]
impl ImageTrack {
  #[getter]
  fn animated(&self, scope: &mut v8::PinScope) -> bool {
    track_info(scope, &self.decoder, self.index)
      .is_some_and(|info| info.animated)
  }

  #[getter]
  fn frame_count(&self, scope: &mut v8::PinScope) -> u32 {
    track_info(scope, &self.decoder, self.index)
      .map(|info| info.frame_count)
      .unwrap_or(1)
  }

  #[getter]
  fn repetition_count(&self, scope: &mut v8::PinScope) -> f64 {
    track_info(scope, &self.decoder, self.index)
      .map(|info| info.repetition)
      .unwrap_or(0.0)
  }

  #[getter]
  fn selected(&self, scope: &mut v8::PinScope) -> bool {
    open_decoder(scope, &self.decoder).is_some_and(|decoder| {
      let decoder = decoder.get();
      decoder.selected.get()
        && decoder.selected_index.get() == self.index as i32
    })
  }

  #[setter]
  fn selected(
    &self,
    scope: &mut v8::PinScope,
    value: bool,
  ) -> Result<(), OpError> {
    let Some(object) = yuzuko_core::op::traced_local(scope, &self.decoder)
    else {
      return Err(closed_error());
    };
    let Some(decoder) = (unsafe { host_ref::<ImageDecoder>(scope, object) })
    else {
      return Err(closed_error());
    };
    let decoder = decoder.get();
    if decoder.closed.get() {
      return Err(closed_error());
    }
    let index = i32::try_from(self.index).unwrap_or(i32::MAX);
    let current = decoder.selected_index.get();
    let active = decoder.selected.get() && current == index;
    if value {
      if active {
        return Ok(());
      }
      let switched = decoder.selected.get() && current >= 0;
      decoder.selected.set(true);
      decoder.selected_index.set(index);
      if switched {
        decoder.reject_waiters(
          scope,
          OpError::dom("InvalidStateError", "The selected track changed"),
        );
      }
      return Ok(());
    }
    if active {
      decoder.selected.set(false);
      decoder.selected_index.set(-1);
      decoder.reject_waiters(
        scope,
        OpError::dom("InvalidStateError", "No track is selected"),
      );
    }
    Ok(())
  }
}

impl ImageTrack {
  fn new(
    scope: &mut v8::PinScope,
    decoder: v8::Local<v8::Object>,
    index: u32,
  ) -> Self {
    Self {
      decoder: traced(scope, decoder),
      index,
    }
  }
}

impl ImageDecoder {
  fn tracks_promise(&self, scope: &mut v8::PinScope) -> Js {
    stored_promise(scope, &self.tracks_ready)
  }
}

struct Album {
  tracks: Vec<Sequence>,
}

fn decode_album(bytes: Vec<u8>, to_srgb: bool) -> Result<Album, String> {
  let mut decoded = decode_frames(&bytes, to_srgb).map_err(decode_message)?;
  let sequence = decoded.sequence.take();
  let mut tracks = Vec::new();
  tracks.push(track_from_frames(decoded)?);
  if let Some(sequence) = sequence {
    tracks.push(track_from_frames(*sequence)?);
  }
  Ok(Album { tracks })
}

fn track_from_frames(
  decoded: yuzuko_image::ImageFrames,
) -> Result<Sequence, String> {
  if decoded.frames.is_empty() {
    return Err("The source image could not be decoded".to_string());
  }
  let mut frames = Vec::with_capacity(decoded.frames.len());
  for frame in decoded.frames {
    let yuv = if frame.orientation == 1 {
      frame.yuv
    } else {
      None
    };
    let raster =
      orient(frame.raster, frame.orientation).map_err(pixel_message)?;
    frames.push(SequenceFrame {
      raster,
      yuv,
      duration_us: frame.duration_us,
    });
  }
  Ok(Sequence {
    frames,
    animated: decoded.animated,
    repetition: decoded.repetition_count,
  })
}

fn preferred_track(prefer: Option<bool>, tracks: &[Sequence]) -> i32 {
  let animated = prefer == Some(true);
  tracks
    .iter()
    .position(|track| track.animated == animated)
    .unwrap_or(0) as i32
}

struct TrackInfo {
  animated: bool,
  frame_count: u32,
  repetition: f64,
}

fn track_info(
  scope: &mut v8::PinScope,
  reference: &v8::TracedReference<v8::Object>,
  index: u32,
) -> Option<TrackInfo> {
  let decoder = open_decoder(scope, reference)?;
  let album = decoder.get().album.borrow();
  let sequence = album.as_ref()?.tracks.get(index as usize)?;
  Some(TrackInfo {
    animated: sequence.animated,
    frame_count: u32::try_from(sequence.frames.len()).unwrap_or(u32::MAX),
    repetition: sequence.repetition,
  })
}

fn decode_message(error: ImageDecodeError) -> String {
  match error {
    ImageDecodeError::TooLarge => "The image is too large",
    ImageDecodeError::Unsupported | ImageDecodeError::Corrupt => {
      "The source image could not be decoded"
    }
  }
  .to_string()
}

fn pixel_message(error: PixelError) -> String {
  match error {
    PixelError::TooLarge => "The image is too large",
    PixelError::Empty => "The source image could not be decoded",
  }
  .to_string()
}

fn scale_sequence(
  sequence: &mut Sequence,
  width: Option<u32>,
  height: Option<u32>,
) -> Result<(), String> {
  if width.is_none() && height.is_none() {
    return Ok(());
  }
  for frame in &mut sequence.frames {
    frame.raster = yuzuko_image::crop_resize(
      &frame.raster,
      None,
      width,
      height,
      yuzuko_image::ResizeQuality::Triangle,
    )
    .map_err(pixel_message)?;
  }
  Ok(())
}

fn supported_type(mime: &str) -> bool {
  let essence = yuzuko_winter::mime_essence(mime).unwrap_or_default();
  matches!(
    essence.as_str(),
    "image/png"
      | "image/jpeg"
      | "image/webp"
      | "image/jxl"
      | "image/avif"
      | "image/gif"
      | "image/bmp"
  )
}

fn defer(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
) {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return;
  };
  let undefined: v8::Local<v8::Value> = v8::undefined(scope).into();
  resolver.resolve(scope, undefined);
  let promise = resolver.get_promise(scope);
  let data: v8::Local<v8::Value> = object.into();
  let Some(function) = v8::Function::builder(callback).data(data).build(scope)
  else {
    return;
  };
  let _ = promise.then(scope, function);
}

fn on_deferred_settle(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.data()) else {
    return;
  };
  let Some(host) = (unsafe { host_ref::<ImageDecoder>(scope, object) }) else {
    return;
  };
  host.get().settle_metadata(scope);
}

fn pull_stream(
  scope: &mut v8::PinScope,
  decoder: v8::Local<v8::Object>,
  stream: v8::Local<v8::Value>,
) {
  let Ok(stream) = v8::Local::<v8::Object>::try_from(stream) else {
    fail_object(scope, decoder, "TypeError", "data is not a ReadableStream");
    return;
  };
  let reader = match call_method(scope, stream, "getReader", &[]) {
    Ok(value) => value,
    Err(error) => {
      fail_thrown(scope, decoder, error);
      return;
    }
  };
  let Ok(reader) = v8::Local::<v8::Object>::try_from(reader) else {
    fail_object(
      scope,
      decoder,
      "TypeError",
      "getReader did not return an object",
    );
    return;
  };
  read_chunk(scope, decoder, reader);
}

fn read_chunk(
  scope: &mut v8::PinScope,
  decoder: v8::Local<v8::Object>,
  reader: v8::Local<v8::Object>,
) {
  let result = match call_method(scope, reader, "read", &[]) {
    Ok(value) => value,
    Err(error) => {
      fail_thrown(scope, decoder, error);
      return;
    }
  };
  let Ok(promise) = v8::Local::<v8::Promise>::try_from(result) else {
    fail_object(scope, decoder, "TypeError", "read did not return a promise");
    return;
  };
  let pack = v8::Array::new(scope, 2);
  let _ = yuzuko_core::define_element(scope, pack.into(), 0, decoder.into());
  let _ = yuzuko_core::define_element(scope, pack.into(), 1, reader.into());
  let pack: v8::Local<v8::Value> = pack.into();
  let Some(ok) = v8::Function::builder(on_chunk).data(pack).build(scope) else {
    return;
  };
  let Some(err) = v8::Function::builder(on_stream_error)
    .data(pack)
    .build(scope)
  else {
    return;
  };
  let _ = promise.then2(scope, ok, err);
}

fn on_chunk(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some((decoder, reader)) = pack_of(scope, args.data()) else {
    return;
  };
  let Some(host) = (unsafe { host_ref::<ImageDecoder>(scope, decoder) }) else {
    return;
  };
  if host.get().closed.get() {
    return;
  }
  let Ok(result) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    host
      .get()
      .fail("EncodingError", "The image data could not be read");
    host.get().settle_metadata(scope);
    return;
  };
  let done = match member(scope, result, "done") {
    Ok(value) => value.is_some_and(|item| item.is_true()),
    Err(error) => {
      abort_read(scope, host.get(), error);
      return;
    }
  };
  if done {
    host.get().note_complete(scope, decoder);
    return;
  }
  let Some(value) = (match member(scope, result, "value") {
    Ok(value) => value,
    Err(error) => {
      abort_read(scope, host.get(), error);
      return;
    }
  }) else {
    host
      .get()
      .fail("TypeError", "A stream chunk is not a BufferSource");
    host.get().settle_metadata(scope);
    host.get().reject_waiters(
      scope,
      OpError::type_("A stream chunk is not a BufferSource"),
    );
    return;
  };
  let Some(bytes) = (match buffer_source(scope, value) {
    Ok(bytes) => bytes,
    Err(error) => {
      abort_read(scope, host.get(), error);
      return;
    }
  }) else {
    host
      .get()
      .fail("TypeError", "A stream chunk is not a BufferSource");
    host.get().settle_metadata(scope);
    host.get().reject_waiters(
      scope,
      OpError::type_("A stream chunk is not a BufferSource"),
    );
    return;
  };
  host.get().append_chunk(&bytes);
  read_chunk(scope, decoder, reader);
}

fn on_stream_error(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some((decoder, _)) = pack_of(scope, args.data()) else {
    return;
  };
  fail_thrown(scope, decoder, args.get(0));
}

fn pack_of<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  data: v8::Local<'_, v8::Value>,
) -> Option<(v8::Local<'s, v8::Object>, v8::Local<'s, v8::Object>)> {
  let pack = v8::Local::<v8::Array>::try_from(data).ok()?;
  let decoder = pack.get_index(scope, 0)?;
  let reader = pack.get_index(scope, 1)?;
  Some((
    v8::Local::<v8::Object>::try_from(decoder).ok()?,
    v8::Local::<v8::Object>::try_from(reader).ok()?,
  ))
}

fn fail_object(
  scope: &mut v8::PinScope,
  decoder: v8::Local<v8::Object>,
  name: &'static str,
  message: &str,
) {
  let Some(host) = (unsafe { host_ref::<ImageDecoder>(scope, decoder) }) else {
    return;
  };
  if name == "TypeError" {
    host.get().fail("TypeError", message);
  } else {
    host.get().fail(name, message);
  }
  host.get().settle_metadata(scope);
}

fn fail_thrown(
  scope: &mut v8::PinScope,
  decoder: v8::Local<v8::Object>,
  value: v8::Local<v8::Value>,
) {
  let Some(host) = (unsafe { host_ref::<ImageDecoder>(scope, decoder) }) else {
    return;
  };
  let message = rust_string(scope, value);
  host.get().fail("EncodingError", &message);
  host.get().settle_metadata(scope);
  host
    .get()
    .reject_waiters(scope, OpError::dom("EncodingError", message));
}

fn host_frame(
  raster: Raster,
  yuv: Option<Av1Picture>,
  timestamp: f64,
  duration: Option<f64>,
) -> VideoFrame {
  if let Some(mut picture) = yuv
    && picture.width == raster.width
    && picture.height == raster.height
  {
    picture.display = raster;
    return VideoFrame::from_data(
      crate::video::layout::frame_from_av1(picture),
      timestamp,
      duration,
    );
  }
  VideoFrame::from_timed(raster, timestamp, duration)
}

fn resolve_frame(
  scope: &mut v8::PinScope,
  raster: Raster,
  yuv: Option<Av1Picture>,
  timestamp: f64,
  duration: Option<f64>,
) -> Js {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Js::null(scope);
  };
  let frame = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      host_frame(raster, yuv, timestamp, duration),
    )
  };
  let result = decode_result(scope, frame);
  resolver.resolve(scope, result.into());
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Js(v8::Global::new(scope, promise))
}

fn decode_result<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  frame: v8::Local<'_, v8::Object>,
) -> v8::Local<'s, v8::Object> {
  let result = v8::Object::new(scope);
  let image = v8::String::new(scope, "image").unwrap();
  let complete = v8::String::new(scope, "complete").unwrap();
  let frame: v8::Local<v8::Value> = frame.into();
  let _ = result.create_data_property(scope, image.into(), frame);
  let _ = result.create_data_property(
    scope,
    complete.into(),
    v8::Boolean::new(scope, true).into(),
  );
  result
}

fn open_decoder(
  scope: &mut v8::PinScope<'_, '_>,
  reference: &v8::TracedReference<v8::Object>,
) -> Option<yuzuko_core::op::HostRef<ImageDecoder>> {
  let object = yuzuko_core::op::traced_local(scope, reference)?;
  unsafe { host_ref::<ImageDecoder>(scope, object) }
}

fn stored_promise(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Promise>>>,
) -> Js {
  let promise = slot
    .borrow()
    .as_ref()
    .and_then(|reference| yuzuko_core::op::traced_local(scope, reference));
  match promise {
    Some(promise) => {
      let value: v8::Local<v8::Value> = promise.into();
      Js(v8::Global::new(scope, value))
    }
    None => Js::null(scope),
  }
}

fn stored_object(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Object>>>,
) -> Js {
  let object = slot
    .borrow()
    .as_ref()
    .and_then(|reference| yuzuko_core::op::traced_local(scope, reference));
  match object {
    Some(object) => {
      let value: v8::Local<v8::Value> = object.into();
      Js(v8::Global::new(scope, value))
    }
    None => Js::null(scope),
  }
}

fn promise_pair<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Result<
  (
    v8::Local<'s, v8::Promise>,
    v8::Local<'s, v8::PromiseResolver>,
  ),
  OpError,
> {
  let resolver = v8::PromiseResolver::new(scope)
    .ok_or_else(|| OpError::type_("Promise is unavailable"))?;
  Ok((resolver.get_promise(scope), resolver))
}

fn rejected_error(scope: &mut v8::PinScope, error: OpError) -> Js {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Js::null(scope);
  };
  reject_with(scope, resolver, error);
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Js(v8::Global::new(scope, promise))
}

fn abort_read(
  scope: &mut v8::PinScope,
  decoder: &ImageDecoder,
  error: OpError,
) {
  let (name, message) = match &error {
    OpError::Type(message) => ("TypeError", message.clone()),
    OpError::Range(message) => ("RangeError", message.clone()),
    OpError::Dom { message, .. } => ("TypeError", message.clone()),
    OpError::Thrown(_) => {
      ("TypeError", "The image data could not be read".to_string())
    }
  };
  decoder.fail(name, &message);
  decoder.settle_metadata(scope);
  decoder.reject_waiters(scope, error);
}

fn reject_with(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: OpError,
) {
  let value = yuzuko_core::exception_value(
    scope,
    error,
    yuzuko_core::DomFallback::Type,
    yuzuko_core::StringFailure::Unwrap,
  );
  resolver.reject(scope, value);
}

trait CloneError {
  fn clone_error(&self) -> OpError;
}

impl CloneError for OpError {
  fn clone_error(&self) -> OpError {
    match self {
      Self::Type(message) => Self::Type(message.clone()),
      Self::Range(message) => Self::Range(message.clone()),
      Self::Dom { name, message } => Self::Dom {
        name: name.clone(),
        message: message.clone(),
      },
      Self::Thrown(value) => Self::Thrown(Box::new(value.as_ref().clone())),
    }
  }
}

fn closed_error() -> OpError {
  OpError::dom("InvalidStateError", "The decoder is closed")
}

fn abort_error() -> OpError {
  OpError::dom("AbortError", "The decode was reset")
}

fn is_readable_stream(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  yuzuko_core::brand::has(scope, value, "ReadableStream")
}

fn detached_source(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    return buffer.was_detached();
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    return view
      .buffer(scope)
      .is_some_and(|buffer| buffer.was_detached());
  }
  false
}

fn color_space_conversion(
  scope: &mut v8::PinScope,
  init: v8::Local<v8::Object>,
) -> Result<bool, OpError> {
  let Some(value) = member(scope, init, "colorSpaceConversion")? else {
    return Ok(true);
  };
  match idl_string(scope, value)?.as_str() {
    "default" => Ok(true),
    "none" => Ok(false),
    _ => Err(OpError::type_("colorSpaceConversion is not supported")),
  }
}

fn frame_index(
  scope: &mut v8::PinScope,
  options: Option<v8::Local<v8::Value>>,
) -> Result<u32, OpError> {
  let Some(options) = options else {
    return Ok(0);
  };
  if options.is_undefined() {
    return Ok(0);
  }
  let object = dictionary(scope, options)?;
  Ok(optional_ulong(scope, object, "frameIndex")?.unwrap_or(0))
}

fn optional_ulong(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<u32>, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Ok(None);
  };
  let number = value
    .number_value(scope)
    .ok_or_else(|| OpError::type_(format!("{name} is not a number")))?;
  if !number.is_finite() || number < 0.0 || number > f64::from(u32::MAX) {
    return Err(OpError::type_(format!("{name} is out of range")));
  }
  Ok(Some(number as u32))
}

fn optional_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<bool>, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Ok(None);
  };
  if !value.is_boolean() {
    return Err(OpError::type_(format!("{name} is not a boolean")));
  }
  Ok(Some(value.boolean_value(scope)))
}

fn call_method<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
  args: &[v8::Local<'_, v8::Value>],
) -> Result<v8::Local<'s, v8::Value>, v8::Local<'s, v8::Value>> {
  let key = v8::String::new(scope, name).unwrap();
  let method = {
    v8::tc_scope!(let tc, scope);
    match object.get(tc, key.into()) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => Err(v8::Global::new(
        tc,
        tc.exception().unwrap_or_else(|| v8::undefined(tc).into()),
      )),
    }
  };
  let method = match method {
    Ok(value) => v8::Local::new(scope, value),
    Err(exception) => return Err(v8::Local::new(scope, exception)),
  };
  let function = v8::Local::<v8::Function>::try_from(method).map_err(|_| {
    let message =
      v8::String::new(scope, "The stream method is missing").unwrap();
    v8::Exception::type_error(scope, message)
  })?;
  v8::tc_scope!(let tc, scope);
  match function.call(tc, object.into(), args) {
    Some(value) => Ok(yuzuko_core::op::root(tc, value)),
    None => Err(yuzuko_core::op::root(
      tc,
      tc.exception().unwrap_or_else(|| v8::undefined(tc).into()),
    )),
  }
}

fn dictionary<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'_, v8::Value>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let value = yuzuko_core::op::root(scope, value);
  v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("ImageDecoderInit is not an object"))
}

fn member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  yuzuko_core::dictionary_member(scope, object, name)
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

fn trace_promise(
  slot: &RefCell<Option<v8::TracedReference<v8::Promise>>>,
  visitor: &mut v8::cppgc::Visitor,
) {
  if let Ok(slot) = slot.try_borrow() {
    visitor.trace(&*slot);
  }
}

fn trace_object(
  slot: &RefCell<Option<v8::TracedReference<v8::Object>>>,
  visitor: &mut v8::cppgc::Visitor,
) {
  if let Ok(slot) = slot.try_borrow() {
    visitor.trace(&*slot);
  }
}

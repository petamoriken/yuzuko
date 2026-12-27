//! `MediaStream` and `MediaStreamTrack` for the media-stream audio nodes.
//!
//! A destination writes one quantum into a pipe. A source reads that pipe at
//! its own context rate. `removeTrack` drops the track from the stream and
//! leaves the source's pipe in place. `stop` and `enabled` false make later
//! quanta silent.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use yuzuko_core::op::{Js, OpError, host_ref};
use yuzuko_dom::EventTarget;
use yuzuko_macros::op;

const PIPE_CAP: usize = 48_000;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
  /// The published object of each stream and track. A stream's object holds
  /// its tracks', and an audio node holds its stream's.
  static OBJECTS: std::cell::RefCell<
    std::collections::HashMap<String, v8::Weak<v8::Object>>,
  > = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn clear() {
  OBJECTS.with(|objects| objects.borrow_mut().clear());
}

fn next_id() -> String {
  let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
  format!("00000000-0000-4000-8000-{id:012x}")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

struct PipeState {
  /// `0` until the first write. A later write at another rate drops the queue.
  rate: f64,
  written: f64,
  channels: Vec<VecDeque<f32>>,
}

struct Pipe {
  state: Mutex<PipeState>,
}

impl Pipe {
  fn new() -> Arc<Self> {
    Arc::new(Self {
      state: Mutex::new(PipeState {
        rate: 0.0,
        written: 0.0,
        channels: Vec::new(),
      }),
    })
  }

  fn write(&self, rate: f64, block: &[Vec<f32>]) {
    if !rate.is_finite() || rate <= 0.0 || block.is_empty() {
      return;
    }
    let frames = block.iter().map(Vec::len).min().unwrap_or(0);
    if frames == 0 {
      return;
    }
    let mut state = lock(&self.state);
    let reset = state.rate != 0.0
      && ((state.rate - rate).abs() > 0.5
        || state.channels.len() != block.len());
    if reset {
      state.channels.clear();
      state.written = 0.0;
    }
    if state.channels.len() != block.len() {
      state.channels = vec![VecDeque::new(); block.len()];
    }
    state.rate = rate;
    for (queue, channel) in state.channels.iter_mut().zip(block) {
      queue.extend(channel.iter().take(frames).copied());
    }
    state.written += frames as f64;
    let stored = state.channels.iter().map(VecDeque::len).max().unwrap_or(0);
    let overflow = stored.saturating_sub(PIPE_CAP);
    if overflow > 0 {
      for queue in &mut state.channels {
        for _ in 0..overflow.min(queue.len()) {
          queue.pop_front();
        }
      }
    }
  }

  fn read(
    &self,
    cursor: &Mutex<f64>,
    out_rate: f64,
    frames: usize,
  ) -> Vec<Vec<f32>> {
    if frames == 0 {
      return Vec::new();
    }
    let state = lock(&self.state);
    if state.rate <= 0.0
      || !out_rate.is_finite()
      || out_rate <= 0.0
      || state.channels.is_empty()
    {
      return vec![vec![0.0; frames]];
    }
    let stored = state.channels[0].len();
    let available = state.written - stored as f64;
    let mut position = lock(cursor);
    if *position < available {
      *position = available;
    }
    let step = state.rate / out_rate;
    let mut output = vec![vec![0.0; frames]; state.channels.len()];
    for index in 0..frames {
      let at = *position + index as f64 * step;
      if at >= state.written {
        *position = state.written;
        return output;
      }
      let relative = at - available;
      if relative < 0.0 {
        continue;
      }
      let left = relative.floor() as usize;
      let fraction = (relative - left as f64) as f32;
      if left >= stored {
        *position = state.written;
        return output;
      }
      for (channel, queue) in output.iter_mut().zip(state.channels.iter()) {
        let sample = queue.get(left).copied().unwrap_or(0.0);
        let next = queue.get(left + 1).copied().unwrap_or(sample);
        channel[index] = sample + (next - sample) * fraction;
      }
    }
    *position = (*position + frames as f64 * step).min(state.written);
    output
  }
}

pub(crate) struct Track {
  id: String,
  pipe: Arc<Pipe>,
  enabled: AtomicBool,
  ended: AtomicBool,
  hint: Mutex<String>,
}

impl Track {
  pub(crate) fn audio() -> Arc<Self> {
    Arc::new(Self {
      id: next_id(),
      pipe: Pipe::new(),
      enabled: AtomicBool::new(true),
      ended: AtomicBool::new(false),
      hint: Mutex::new(String::new()),
    })
  }

  fn clone_track(self: &Arc<Self>) -> Arc<Self> {
    Arc::new(Self {
      id: next_id(),
      pipe: Arc::clone(&self.pipe),
      enabled: AtomicBool::new(self.enabled.load(Ordering::Relaxed)),
      ended: AtomicBool::new(self.ended.load(Ordering::Relaxed)),
      hint: Mutex::new(lock(&self.hint).clone()),
    })
  }

  pub(crate) fn write(&self, rate: f64, block: &[Vec<f32>]) {
    self.pipe.write(rate, block);
  }

  fn audible(&self) -> bool {
    self.enabled.load(Ordering::Relaxed) && !self.ended.load(Ordering::Relaxed)
  }

  fn stop(&self) {
    self.ended.store(true, Ordering::Relaxed);
  }
}

pub(crate) struct Reader {
  track: Arc<Track>,
  cursor: Mutex<f64>,
}

impl Reader {
  fn new(track: Arc<Track>) -> Arc<Self> {
    Arc::new(Self {
      track,
      cursor: Mutex::new(0.0),
    })
  }

  pub(crate) fn read(&self, rate: f64, frames: usize) -> Vec<Vec<f32>> {
    if frames == 0 {
      return Vec::new();
    }
    if !self.track.audible() {
      return vec![vec![0.0; frames]];
    }
    self.track.pipe.read(&self.cursor, rate, frames)
  }
}

pub(crate) struct StreamInner {
  id: String,
  tracks: Mutex<Vec<Arc<Track>>>,
}

impl StreamInner {
  fn empty() -> Arc<Self> {
    Arc::new(Self {
      id: next_id(),
      tracks: Mutex::new(Vec::new()),
    })
  }

  fn with_tracks(tracks: Vec<Arc<Track>>) -> Arc<Self> {
    Arc::new(Self {
      id: next_id(),
      tracks: Mutex::new(tracks),
    })
  }

  fn list(&self) -> Vec<Arc<Track>> {
    lock(&self.tracks).clone()
  }

  fn clone_tracks(&self) -> Arc<Self> {
    let tracks = self.list().iter().map(Track::clone_track).collect();
    Self::with_tracks(tracks)
  }

  /// Audio track with the lexicographically smallest id, ended or not.
  fn smallest_audio(&self) -> Option<Arc<Track>> {
    self
      .list()
      .into_iter()
      .min_by(|left, right| left.id.cmp(&right.id))
  }

  fn active(&self) -> bool {
    self
      .list()
      .iter()
      .any(|track| !track.ended.load(Ordering::Relaxed))
  }

  fn add(&self, track: Arc<Track>) {
    let mut tracks = lock(&self.tracks);
    if tracks.iter().any(|found| Arc::ptr_eq(found, &track)) {
      return;
    }
    tracks.push(track);
  }

  fn remove(&self, track: &Arc<Track>) {
    lock(&self.tracks).retain(|found| !Arc::ptr_eq(found, track));
  }
}

fn lookup<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: &str,
) -> Option<v8::Local<'s, v8::Object>> {
  OBJECTS.with(|objects| objects.borrow().get(id)?.to_local(scope))
}

fn remember(id: &str, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
  let weak = v8::Weak::new(scope, object);
  OBJECTS.with(|objects| {
    let mut objects = objects.borrow_mut();
    // Pruning whenever the map is about to grow keeps it amortized.
    if objects.len() == objects.capacity() {
      objects.retain(|_, object| !object.is_empty());
    }
    objects.insert(id.to_string(), weak);
  });
}

/// Makes `holder` keep `held` alive, or releases it.
pub(crate) fn hold(
  scope: &mut v8::PinScope,
  holder: v8::Local<v8::Object>,
  id: &str,
  held: Option<v8::Local<v8::Object>>,
) {
  let Some(name) = v8::String::new(scope, &format!("yuzuko.media.{id}")) else {
    return;
  };
  let key = v8::Private::for_api(scope, Some(name));
  match held {
    Some(held) => {
      holder.set_private(scope, key, held.into());
    }
    None => {
      holder.delete_private(scope, key);
    }
  }
}

/// Publishes the tracks of `inner` and keeps them for `object`.
fn hold_tracks(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  inner: &StreamInner,
) {
  for track in inner.list() {
    let held = publish_track(scope, &track);
    hold(scope, object, &track.id, Some(held));
  }
}

fn publish_track<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  track: &Arc<Track>,
) -> v8::Local<'s, v8::Object> {
  if let Some(found) = lookup(scope, &track.id) {
    return found;
  }
  let object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      MediaStreamTrack {
        base: EventTarget::new(),
        track: Arc::clone(track),
      },
    )
  };
  remember(&track.id, scope, object);
  object
}

pub(crate) fn publish_stream<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  inner: &Arc<StreamInner>,
) -> v8::Local<'s, v8::Object> {
  if let Some(found) = lookup(scope, &inner.id) {
    return found;
  }
  let object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      MediaStream {
        base: EventTarget::new(),
        inner: Arc::clone(inner),
      },
    )
  };
  hold_tracks(scope, object, inner);
  remember(&inner.id, scope, object);
  object
}

fn track_arc(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Arc<Track>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The track is not a MediaStreamTrack"))?;
  let Some(host) = (unsafe { host_ref::<MediaStreamTrack>(scope, object) })
  else {
    return Err(OpError::type_("The track is not a MediaStreamTrack"));
  };
  Ok(Arc::clone(&host.get().track))
}

fn stream_inner(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<Arc<StreamInner>> {
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let host = unsafe { host_ref::<MediaStream>(scope, object) }?;
  Some(Arc::clone(&host.get().inner))
}

pub(crate) fn require_stream(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Arc<StreamInner>, OpError> {
  stream_inner(scope, value)
    .ok_or_else(|| OpError::type_("The media stream is not a MediaStream"))
}

pub(crate) fn audio_reader(
  inner: &StreamInner,
) -> Result<Arc<Reader>, OpError> {
  let Some(track) = inner.smallest_audio() else {
    return Err(OpError::dom(
      "InvalidStateError",
      "The media stream has no audio track.",
    ));
  };
  Ok(Reader::new(track))
}

pub(crate) fn destination_pair() -> (Arc<Track>, Arc<StreamInner>) {
  let track = Track::audio();
  let inner = StreamInner::with_tracks(vec![Arc::clone(&track)]);
  (track, inner)
}

fn track_list_value(
  scope: &mut v8::PinScope,
  tracks: &[Arc<Track>],
) -> Result<Js, OpError> {
  let length = i32::try_from(tracks.len())
    .map_err(|_| OpError::type_("The track list is too long"))?;
  let array = v8::Array::new(scope, length);
  for (index, track) in tracks.iter().enumerate() {
    let object = publish_track(scope, track);
    let index = u32::try_from(index)
      .map_err(|_| OpError::type_("The track list is too long"))?;
    if yuzuko_core::define_element(scope, array.into(), index, object.into())
      != Some(true)
    {
      return Err(OpError::type_("The track list could not be created"));
    }
  }
  Ok(Js::new(scope, array))
}

fn sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<Arc<Track>>, OpError> {
  yuzuko_core::convert_sequence(
    scope,
    value,
    "The tracks are not a sequence",
    |scope, item| track_arc(scope, item),
  )
}

#[repr(C)]
#[derive(yuzuko_macros::Collected)]
struct MediaStreamTrack {
  base: EventTarget,
  #[trace(skip)]
  track: Arc<Track>,
}

#[op(inherit = EventTarget)]
impl MediaStreamTrack {
  #[getter]
  fn content_hint(&self) -> String {
    lock(&self.track.hint).clone()
  }

  #[setter]
  fn content_hint(&self, value: String) {
    *lock(&self.track.hint) = value;
  }

  #[getter]
  fn enabled(&self) -> bool {
    self.track.enabled.load(Ordering::Relaxed)
  }

  #[setter]
  fn enabled(&self, value: bool) {
    self.track.enabled.store(value, Ordering::Relaxed);
  }

  #[getter]
  fn id(&self) -> String {
    self.track.id.clone()
  }

  #[getter]
  fn kind(&self) -> &'static str {
    "audio"
  }

  #[getter]
  fn label(&self) -> &'static str {
    ""
  }

  #[getter]
  fn muted(&self) -> bool {
    false
  }

  #[getter]
  fn ready_state(&self) -> &'static str {
    if self.track.ended.load(Ordering::Relaxed) {
      "ended"
    } else {
      "live"
    }
  }

  #[rename("clone")]
  fn clone_track(&self, scope: &mut v8::PinScope) -> Js {
    let track = self.track.clone_track();
    let object = publish_track(scope, &track);
    Js::new(scope, object)
  }

  fn stop(&self) {
    self.track.stop();
  }
}

#[repr(C)]
#[derive(yuzuko_macros::Collected)]
struct MediaStream {
  base: EventTarget,
  #[trace(skip)]
  inner: Arc<StreamInner>,
}

#[op(inherit = EventTarget)]
impl MediaStream {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<MediaStream, OpError> {
    let inner = if args.length() == 0 || args.get(0).is_undefined() {
      StreamInner::empty()
    } else if let Some(existing) = stream_inner(scope, args.get(0)) {
      existing.clone_tracks()
    } else {
      StreamInner::with_tracks(sequence(scope, args.get(0))?)
    };
    Ok(MediaStream {
      base: EventTarget::new(),
      inner,
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    hold_tracks(scope, object, &self.inner);
    remember(&self.inner.id, scope, object);
  }

  #[getter]
  fn active(&self) -> bool {
    self.inner.active()
  }

  #[getter]
  fn id(&self) -> String {
    self.inner.id.clone()
  }

  fn add_track(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let track = track_arc(scope, args.get(0))?;
    let object = v8::Local::<v8::Object>::try_from(args.get(0)).ok();
    hold(scope, this, &track.id, object);
    self.inner.add(track);
    Ok(())
  }

  #[rename("clone")]
  fn clone_stream(&self, scope: &mut v8::PinScope) -> Js {
    let object = publish_stream(scope, &self.inner.clone_tracks());
    Js::new(scope, object)
  }

  fn get_audio_tracks(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    track_list_value(scope, &self.inner.list())
  }

  fn get_track_by_id(&self, scope: &mut v8::PinScope, id: String) -> Js {
    for track in self.inner.list() {
      if track.id == id {
        let object = publish_track(scope, &track);
        return Js::new(scope, object);
      }
    }
    Js::null(scope)
  }

  fn get_tracks(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    track_list_value(scope, &self.inner.list())
  }

  fn get_video_tracks(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    track_list_value(scope, &[])
  }

  fn remove_track(
    &self,
    #[this] this: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let track = track_arc(scope, args.get(0))?;
    self.inner.remove(&track);
    hold(scope, this, &track.id, None);
    Ok(())
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  MediaStreamTrack::install(scope);
  MediaStream::install(scope);
}

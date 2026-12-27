//! Audio graph. One quantum in, one block out.
//! Realtime output copies rendered quanta into a playback ring. The pump
//! repeats quanta until that ring is full.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use yuzuko_core::op::{Js, OpError, OpException};

use crate::playback::{self, Pace};
use crate::process::{self, BiquadKind, DistanceModel, PanningModel};
use crate::stream::{Reader, Track};
use crate::util::{self, f32_array, f32_to_bytes};

const MAX_CHANNELS: u32 = 32;
const MAX_FRAMES: u32 = 20_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RunState {
  Suspended,
  Running,
  Closed,
}

/// Realtime `currentTime`. It follows elapsed time while the context is
/// running, so a playback buffer does not make the clock step. `suspend`
/// and `close` park it on the rendered sample position.
struct MediaClock {
  elapsed: f64,
  since: Option<Instant>,
}

impl MediaClock {
  fn new() -> Self {
    Self {
      elapsed: 0.0,
      since: None,
    }
  }

  fn seconds(&self) -> f64 {
    let extra = self
      .since
      .map(|since| since.elapsed().as_secs_f64())
      .unwrap_or(0.0);
    self.elapsed + extra
  }

  fn start(&mut self) {
    if self.since.is_none() {
      self.since = Some(Instant::now());
    }
  }

  fn park(&mut self, rendered: f64) {
    self.since = None;
    self.elapsed = rendered;
  }
}

/// A snapshot is published at most once a second. The first second stays
/// at zero, which is the value at construction.
const PUBLISH_AFTER: Duration = Duration::from_secs(1);

/// How long an offline render runs before it lets other tasks run.
const OFFLINE_SLICE: Duration = Duration::from_millis(8);

/// Numbers `AudioPlaybackStats` exposes. One task shares one snapshot.
struct PlaybackStats {
  parked: f64,
  since: Option<Instant>,
  published_at: Instant,
  total: f64,
  underrun: f64,
  events: u32,
  minimum: f64,
  maximum: f64,
  average: f64,
  lat_min: f64,
  lat_max: f64,
  lat_sum: f64,
  lat_count: u64,
  held_underrun: f64,
  held_events: u32,
  /// Set after a read in this task. A microtask clears it, so the next
  /// turn can publish again. A busy loop in the same task does not.
  fresh: bool,
}

#[derive(Clone, Copy)]
pub struct PlaybackNumbers {
  pub total_duration: f64,
  pub underrun_duration: f64,
  pub underrun_events: u32,
  pub minimum_latency: f64,
  pub maximum_latency: f64,
  pub average_latency: f64,
}

impl PlaybackStats {
  fn new(now: Instant, running: bool) -> Self {
    Self {
      parked: 0.0,
      since: running.then_some(now),
      published_at: now,
      total: 0.0,
      underrun: 0.0,
      events: 0,
      minimum: 0.0,
      maximum: 0.0,
      average: 0.0,
      lat_min: 0.0,
      lat_max: 0.0,
      lat_sum: 0.0,
      lat_count: 0,
      held_underrun: 0.0,
      held_events: 0,
      fresh: false,
    }
  }

  fn start(&mut self, now: Instant) {
    if self.since.is_none() {
      self.since = Some(now);
    }
  }

  fn park(&mut self, now: Instant) {
    if let Some(since) = self.since.take() {
      self.parked += now.saturating_duration_since(since).as_secs_f64();
    }
  }

  fn running(&self, now: Instant) -> f64 {
    let extra = self
      .since
      .map(|since| now.saturating_duration_since(since).as_secs_f64())
      .unwrap_or(0.0);
    self.parked + extra
  }

  fn hold_underrun(&mut self, measured: Option<(f64, u32)>) {
    if let Some((duration, events)) = measured {
      self.held_underrun = duration.max(0.0);
      self.held_events = events;
    }
  }

  /// Returns whether this read should arm the microtask that clears `fresh`.
  fn consider(
    &mut self,
    now: Instant,
    latency: f64,
    measured: Option<(f64, u32)>,
  ) -> bool {
    if self.fresh {
      return false;
    }
    self.fresh = true;
    self.hold_underrun(measured);
    if now.saturating_duration_since(self.published_at) < PUBLISH_AFTER {
      return true;
    }
    let total = self.running(now);
    self.observe_latency(latency);
    self.total = total;
    self.underrun = self.held_underrun.min(total).max(0.0);
    self.events = self.held_events;
    self.published_at = now;
    true
  }

  fn observe_latency(&mut self, latency: f64) {
    let latency = if latency.is_finite() {
      latency.max(0.0)
    } else {
      0.0
    };
    if self.lat_count == 0 {
      self.lat_min = latency;
      self.lat_max = latency;
      self.lat_sum = latency;
      self.lat_count = 1;
    } else {
      self.lat_min = self.lat_min.min(latency);
      self.lat_max = self.lat_max.max(latency);
      self.lat_sum += latency;
      self.lat_count += 1;
    }
    self.minimum = self.lat_min;
    self.maximum = self.lat_max;
    self.average = self.lat_sum / self.lat_count as f64;
  }

  fn reset_latency(&mut self, latency: f64) {
    let latency = if latency.is_finite() {
      latency.max(0.0)
    } else {
      0.0
    };
    self.lat_min = latency;
    self.lat_max = latency;
    self.lat_sum = latency;
    self.lat_count = 1;
    self.minimum = latency;
    self.maximum = latency;
    self.average = latency;
  }

  fn numbers(&self) -> PlaybackNumbers {
    PlaybackNumbers {
      total_duration: self.total,
      underrun_duration: self.underrun,
      underrun_events: self.events,
      minimum_latency: self.minimum,
      maximum_latency: self.maximum,
      average_latency: self.average,
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChannelMode {
  Max,
  ClampedMax,
  Explicit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Interpretation {
  Speakers,
  Discrete,
}

#[derive(Clone, Copy)]
enum OverMax {
  NotSupported,
  IndexSize,
}

pub enum Fault {
  Type(String),
  Range(String),
  Dom(String, String),
  Thrown(Box<v8::Global<v8::Value>>),
}

impl std::fmt::Debug for Fault {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Type(message) => write!(formatter, "Type({message})"),
      Self::Range(message) => write!(formatter, "Range({message})"),
      Self::Dom(name, message) => write!(formatter, "Dom({name}, {message})"),
      Self::Thrown(_) => write!(formatter, "Thrown(..)"),
    }
  }
}

impl From<OpError> for Fault {
  fn from(error: OpError) -> Self {
    match error {
      OpError::Type(message) => Self::Type(message),
      OpError::Range(message) => Self::Range(message),
      OpError::Dom { name, message } => Self::Dom(name, message),
      OpError::Thrown(value) => Self::Thrown(value),
    }
  }
}

impl Fault {
  pub(crate) fn type_(message: &str) -> Self {
    Self::Type(message.to_string())
  }

  pub(crate) fn range(message: &str) -> Self {
    Self::Range(message.to_string())
  }

  pub(crate) fn dom(
    name: impl Into<String>,
    message: impl Into<String>,
  ) -> Self {
    Self::Dom(name.into(), message.into())
  }

  pub fn op(self) -> OpError {
    match self {
      Self::Type(message) => OpError::type_(message),
      Self::Range(message) => OpError::range(message),
      Self::Dom(name, message) => OpError::dom(name, message),
      Self::Thrown(value) => OpError::Thrown(value),
    }
  }

  pub fn reject(
    self,
    scope: &mut v8::PinScope,
    resolver: v8::Local<v8::PromiseResolver>,
  ) {
    let error = yuzuko_core::exception_value(
      scope,
      self.op(),
      yuzuko_core::DomFallback::Error,
      yuzuko_core::StringFailure::Unwrap,
    );
    resolver.reject(scope, error);
  }
}

#[derive(Clone)]
pub struct Play {
  started: bool,
  start_frame: u64,
  stop_frame: Option<u64>,
  position: f64,
  played: f64,
  duration: Option<f64>,
  /// The offset clamps have been applied to the first audible frame.
  cued: bool,
  /// The playhead has entered the loop and wrapping is active.
  entered_loop: bool,
  /// Playhead, in buffer frames, after the offset clamps.
  loop_origin: f64,
  /// Context frames from the requested start to the first rendered sample.
  /// Applied once to a buffer playhead. Zero when the start is already a sample,
  /// or when a late start was pulled forward to the sample being rendered.
  start_lead: f64,
}

impl Play {
  pub fn idle() -> Self {
    Self {
      started: false,
      start_frame: 0,
      stop_frame: None,
      position: 0.0,
      played: 0.0,
      duration: None,
      cued: false,
      entered_loop: false,
      loop_origin: 0.0,
      start_lead: 0.0,
    }
  }
}

#[derive(Clone)]
pub enum Wave {
  Sine,
  Square,
  Sawtooth,
  Triangle,
  Periodic { real: Vec<f32>, imag: Vec<f32> },
}

#[derive(Clone)]
pub struct WorkletParam {
  pub name: String,
  pub id: u64,
  pub a_rate: bool,
}

#[derive(Clone)]
pub enum Kind {
  Destination,
  Gain {
    param: u64,
  },
  Constant {
    offset: u64,
    play: Play,
  },
  Oscillator {
    frequency: u64,
    detune: u64,
    wave: Wave,
    play: Play,
  },
  Buffer {
    buffer: Option<u64>,
    /// True after the first non-null assignment, including the constructor.
    /// `null` does not clear it. A later non-null value is `InvalidStateError`.
    buffer_assigned: bool,
    /// Shared across render quanta. Cloning the node must not copy the samples.
    acquired: Option<Arc<Vec<Vec<f32>>>>,
    rate: u64,
    detune: u64,
    play: Play,
    looped: bool,
    loop_start: f64,
    loop_end: f64,
  },
  Worklet {
    instance: Option<v8::Global<v8::Object>>,
    params: Vec<WorkletParam>,
    output_channels: Vec<u32>,
    output_explicit: bool,
    /// Cleared when `process` returns false. Inputs can still pull the node.
    source_active: bool,
    failed: bool,
    script: String,
  },
  Delay {
    delay: u64,
    frames: usize,
  },
  Biquad {
    filter: BiquadKind,
    frequency: u64,
    detune: u64,
    q: u64,
    gain: u64,
  },
  Iir {
    feedforward: Vec<f64>,
    feedback: Vec<f64>,
  },
  WaveShaper {
    oversample: u8,
  },
  Panner {
    position: [u64; 3],
    orientation: [u64; 3],
    distance: DistanceModel,
    ref_distance: f64,
    max_distance: f64,
    rolloff: f64,
    cone_inner: f64,
    cone_outer: f64,
    cone_gain: f64,
    model: PanningModel,
  },
  StereoPanner {
    pan: u64,
  },
  Convolver {
    normalize: bool,
  },
  Dynamics {
    threshold: u64,
    knee: u64,
    ratio: u64,
    attack: u64,
    release: u64,
    makeup: u64,
    automatic: bool,
  },
  Analyser {
    fft_size: u32,
    min_decibels: f64,
    max_decibels: f64,
    smoothing: f64,
  },
  Merger,
  Splitter,
  /// One input, no outputs. The mixed block is written to the track pipe.
  StreamOut {
    track: Arc<Track>,
  },
  /// No inputs, one output. Samples come from the track captured at construction.
  StreamIn {
    reader: Arc<Reader>,
  },
}

enum Tail {
  Delay(process::DelayState),
  Biquad(Vec<process::BiquadMemory>),
  Iir(Vec<process::IirMemory>),
  Shape(process::ShapeState),
  Analyser(process::AnalyserState),
  Convolver {
    kernels: Vec<Vec<f32>>,
    history: Vec<Vec<f32>>,
    mono: process::MonoConvolve,
    scale: f32,
    /// Frames of impulse response left after the input stops.
    remain: u64,
  },
  Compressor(process::CompressorState),
  Hrtf(process::HrtfState),
}

struct ListenerRecord {
  position: [u64; 3],
  forward: [u64; 3],
  up: [u64; 3],
  object: Child,
}

enum ConnTarget {
  Node { id: u64, input: u32 },
  Param(u64),
}

struct Connection {
  output: u32,
  target: ConnTarget,
}

#[derive(Clone)]
enum EventKind {
  SetValue {
    value: f64,
  },
  LinearRamp {
    value: f64,
  },
  ExponentialRamp {
    value: f64,
  },
  SetTarget {
    target: f64,
    time_constant: f64,
    start_value: f64,
  },
  SetValueCurve {
    duration: f64,
    values: Vec<f32>,
  },
}

#[derive(Clone)]
struct AutomationEvent {
  time: f64,
  kind: EventKind,
}

struct NodeRecord {
  context: u64,
  inputs: u32,
  outputs: u32,
  channel_count: u32,
  max_channels: u32,
  over_max: OverMax,
  mode: ChannelMode,
  interpretation: Interpretation,
  kind: Kind,
  connections: Vec<Connection>,
  /// Held while the host dispatches events to the node: the destination, a
  /// worklet node, and a source between `start` and `ended`.
  object: Option<v8::Global<v8::Object>>,
  /// The wrapper, whether or not the host holds it.
  wrapper: Option<v8::Weak<v8::Object>>,
  /// The frame at which a sweep first found this node without an input.
  quiet_since: Option<u64>,
  port: Option<v8::Global<v8::Object>>,
  parameters: Option<v8::Global<v8::Object>>,
  ended: bool,
  pending_ended: bool,
}

pub struct ParamRecord {
  value: f64,
  default: f64,
  min: f64,
  max: f64,
  a_rate: bool,
  locked: bool,
  k_only: bool,
  context: u64,
  events: Vec<AutomationEvent>,
  /// Held until a node wrapper or nothing else takes it over.
  object: Option<v8::Global<v8::Object>>,
  wrapper: Option<v8::Weak<v8::Object>>,
}

struct ChannelData {
  samples: Vec<f32>,
  view: Option<v8::Global<v8::Float32Array>>,
}

struct BufferRecord {
  rate: f64,
  channels: Vec<ChannelData>,
}

struct SuspendPoint {
  frame: u64,
  resolver: v8::Global<v8::PromiseResolver>,
}

#[derive(Clone)]
pub struct ParamTemplate {
  pub name: String,
  pub default: f64,
  pub min: f64,
  pub max: f64,
  pub a_rate: bool,
}

struct ProcessorRecord {
  ctor: v8::Global<v8::Function>,
  params: Vec<ParamTemplate>,
  url: String,
}

struct WorkletRecord {
  context: v8::Global<v8::Context>,
  processors: HashMap<String, ProcessorRecord>,
  pending_port: Option<v8::Global<v8::Object>>,
  /// The main thread's end, which the context wrapper holds.
  port: Child,
  /// URLs `addModule` has already evaluated. A second load resolves without
  /// running the module again.
  loaded: HashSet<String>,
  /// Modules compiled in this worklet, keyed by absolute URL.
  modules: HashMap<String, v8::Global<v8::Module>>,
  /// Graphs whose static imports are still being fetched.
  loads: HashMap<String, ModuleLoad>,
}

#[derive(Default)]
struct ModuleLoad {
  queue: VecDeque<String>,
  /// URLs this load compiled. A failed load drops the ones not evaluated.
  fresh: HashSet<String>,
}

/// One `startRendering` slice. `channels` is the buffer that promise resolves
/// with. `filled` is how many frames of it have been rendered.
struct OfflineChunk {
  frames: u64,
  filled: u64,
  channels: Vec<Vec<f32>>,
  resolver: v8::Global<v8::PromiseResolver>,
}

/// A JavaScript object the context wrapper holds, which also holds the
/// context. It is kept here until that wrapper exists.
enum Child {
  Pending(v8::Global<v8::Object>),
  Held(v8::Weak<v8::Object>),
}

impl Child {
  fn local<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
  ) -> Option<v8::Local<'s, v8::Object>> {
    match self {
      Self::Pending(object) => Some(v8::Local::new(scope, object)),
      Self::Held(object) => object.to_local(scope),
    }
  }
}

struct ContextRecord {
  sample_rate: f64,
  quantum: u32,
  realtime: bool,
  state: RunState,
  channels: u32,
  length: Option<u32>,
  frame: u64,
  rendered: u64,
  /// Frames accepted by `startRendering`. A finite context rejects once this
  /// reaches `length`, before those frames have been rendered.
  committed: u64,
  /// Slices in call order. The pump fills the front slice.
  chunks: VecDeque<OfflineChunk>,
  /// A `suspend` has paused the pump. Another `startRendering` queues a slice
  /// and waits for `resume`.
  suspended_render: bool,
  /// A pump task is queued or on the stack.
  offline_pump: bool,
  destination: u64,
  destination_object: Child,
  suspends: Vec<SuspendPoint>,
  render_called: bool,
  /// The context wrapper. Its nodes, params and pending promises hold it, so
  /// it is collected only when nothing can use the context any more.
  object: Option<v8::Weak<v8::Object>>,
  worklet: Option<WorkletRecord>,
  // Realtime `currentTime` stays 0 until a source starts or a worklet node
  // is created, and then until the output is open. While running it
  // increases with elapsed time. `suspend` and `close` park it on
  // `frame / sample_rate`.
  clock_started: bool,
  clock: MediaClock,
  /// Wall time spent `"running"`, published at most once a second.
  stats: PlaybackStats,
  stats_object: Option<v8::Weak<v8::Object>>,
  // Bumped on suspend and close so a listen dropped with the device cannot
  // schedule another quantum.
  generation: u64,
  pump_queued: bool,
  sink: AudioSink,
  /// Numbers `setSinkId` calls, and the call `sink` came from. A lookup that
  /// finishes after a later call's does not replace that call's sink.
  sink_requested: u64,
  sink_applied: u64,
  /// Module-map generation that constructed this context.
  graph_generation: u64,
  /// `file:` URL of the script that constructed this context.
  owner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioSink {
  Device(String),
  None,
}

impl AudioSink {
  fn device_name(&self) -> Option<&str> {
    match self {
      Self::Device(name) => Some(name.as_str()),
      Self::None => None,
    }
  }
}

struct WaveRecord {
  context: u64,
  real: Vec<f32>,
  imag: Vec<f32>,
}

thread_local! {
  static NEXT: Cell<u64> = const { Cell::new(1) };
  static DRIVING: Cell<u64> = const { Cell::new(0) };
  /// Set while `yuzuko test` empties the event loop.
  static QUIET: Cell<bool> = const { Cell::new(false) };
  /// Contexts whose playback-stats task flag a queued microtask will clear.
  static STATS_RELEASE: RefCell<VecDeque<u64>> =
    const { RefCell::new(VecDeque::new()) };
  static CONTEXTS: RefCell<HashMap<u64, ContextRecord>> =
    RefCell::new(HashMap::new());
  static NODES: RefCell<HashMap<u64, NodeRecord>> = RefCell::new(HashMap::new());
  static PARAMS: RefCell<HashMap<u64, ParamRecord>> = RefCell::new(HashMap::new());
  static BUFFERS: RefCell<HashMap<u64, BufferRecord>> =
    RefCell::new(HashMap::new());
  static WAVES: RefCell<HashMap<u64, WaveRecord>> = RefCell::new(HashMap::new());
  static TAILS: RefCell<HashMap<u64, Tail>> = RefCell::new(HashMap::new());
  static CURVES: RefCell<HashMap<u64, Vec<f32>>> = RefCell::new(HashMap::new());
  static LISTENERS: RefCell<HashMap<u64, ListenerRecord>> =
    RefCell::new(HashMap::new());
  static CONVOLVER_BUFFERS: RefCell<HashMap<u64, v8::Global<v8::Object>>> =
    RefCell::new(HashMap::new());
  /// The `AudioBuffer` object assigned to an `AudioBufferSourceNode`.
  /// The getter returns this object.
  static SOURCE_BUFFERS: RefCell<HashMap<u64, v8::Global<v8::Object>>> =
    RefCell::new(HashMap::new());
  /// Nodes on a cycle that has no `DelayNode`. Their output for this quantum
  /// is silence, including the forward path, not only the back edge.
  static MUTED: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
  /// `addModule` URL of the worklet module currently evaluating.
  ///
  /// `registerProcessor` prefers the calling frame's script name. This is the
  /// fallback when that frame has no name.
  static MODULE_URL: RefCell<String> = const { RefCell::new(String::new()) };
  /// Audio context whose module graph `resolve_worklet` is linking.
  static LINKING: Cell<u64> = const { Cell::new(0) };
}

pub fn clear() {
  playback::clear();
  SWEEP_AT.set(MIN_SWEEP);
  RELEASED_BUFFERS.with(|slot| slot.borrow_mut().clear());
  CONTEXTS.with(|slot| slot.borrow_mut().clear());
  NODES.with(|slot| slot.borrow_mut().clear());
  PARAMS.with(|slot| slot.borrow_mut().clear());
  BUFFERS.with(|slot| slot.borrow_mut().clear());
  WAVES.with(|slot| slot.borrow_mut().clear());
  TAILS.with(|slot| slot.borrow_mut().clear());
  CURVES.with(|slot| slot.borrow_mut().clear());
  LISTENERS.with(|slot| slot.borrow_mut().clear());
  CONVOLVER_BUFFERS.with(|slot| slot.borrow_mut().clear());
  SOURCE_BUFFERS.with(|slot| slot.borrow_mut().clear());
  MUTED.with(|slot| slot.borrow_mut().clear());
  MODULE_URL.with(|slot| slot.borrow_mut().clear());
  LINKING.with(|slot| slot.set(0));
  DRIVING.with(|slot| slot.set(0));
  QUIET.set(false);
  STATS_RELEASE.with(|slot| slot.borrow_mut().clear());
}

pub fn alloc() -> u64 {
  NEXT.with(|next| {
    let id = next.get();
    next.set(id + 1);
    id
  })
}

pub enum RenderHint {
  Default,
  Hardware,
  Frames(u32),
}

pub fn quantum_for(
  rate: f64,
  hint: RenderHint,
  realtime: bool,
) -> Result<u32, Fault> {
  let max = (6.0 * rate).floor();
  let max = if max < 1.0 { 1 } else { max as u32 };
  match hint {
    RenderHint::Default => Ok(128),
    RenderHint::Hardware if !realtime => Ok(128),
    RenderHint::Hardware => Ok(hardware_quantum(max)),
    RenderHint::Frames(size) => {
      if size < 1 || size > max {
        Err(Fault::dom(
          "NotSupportedError",
          "The render quantum size is not supported",
        ))
      } else {
        Ok(size)
      }
    }
  }
}

fn hardware_quantum(max: u32) -> u32 {
  match crate::hardware::output_buffer_frames() {
    Some(frames) if (1..=max).contains(&frames) => frames,
    _ => 128,
  }
}

pub fn check_rate(rate: f64) -> Result<f64, Fault> {
  if !rate.is_finite() {
    return Err(Fault::type_("The sample rate is not finite"));
  }
  if !(3000.0..=768000.0).contains(&rate) {
    return Err(Fault::dom(
      "NotSupportedError",
      "The sample rate is not supported",
    ));
  }
  Ok(rate)
}

pub fn check_channels(channels: u32) -> Result<u32, Fault> {
  if !(1..=MAX_CHANNELS).contains(&channels) {
    return Err(Fault::dom(
      "NotSupportedError",
      "The channel count is not supported",
    ));
  }
  Ok(channels)
}

pub fn check_length(length: u32) -> Result<u32, Fault> {
  if !(1..=MAX_FRAMES).contains(&length) {
    return Err(Fault::dom(
      "NotSupportedError",
      "The buffer length is not supported",
    ));
  }
  Ok(length)
}

pub fn float_limits() -> (f64, f64) {
  (f32::MIN as f64, f32::MAX as f64)
}

fn nyquist(rate: f64) -> f64 {
  rate / 2.0
}

pub struct NodeShell {
  pub context: u64,
  pub inputs: u32,
  pub outputs: u32,
  pub channel_count: u32,
  pub max_channels: u32,
  pub index_over_max: bool,
  pub mode: &'static str,
  pub interpretation: &'static str,
}

/// The params a node owns.
fn param_ids(kind: &Kind) -> Vec<u64> {
  match kind {
    Kind::Gain { param } => vec![*param],
    Kind::Constant { offset, .. } => vec![*offset],
    Kind::Oscillator {
      frequency, detune, ..
    } => vec![*frequency, *detune],
    Kind::Buffer { rate, detune, .. } => vec![*rate, *detune],
    Kind::Delay { delay, .. } => vec![*delay],
    Kind::Biquad {
      frequency,
      detune,
      q,
      gain,
      ..
    } => vec![*frequency, *detune, *q, *gain],
    Kind::Panner {
      position,
      orientation,
      ..
    } => position.iter().chain(orientation).copied().collect(),
    Kind::StereoPanner { pan } => vec![*pan],
    Kind::Dynamics {
      threshold,
      knee,
      ratio,
      attack,
      release,
      makeup,
      ..
    } => vec![*threshold, *knee, *ratio, *attack, *release, *makeup],
    _ => Vec::new(),
  }
}

/// The fewest nodes worth sweeping.
const MIN_SWEEP: usize = 64;
/// How long a filter may ring after its last input is gone.
const RING_SECONDS: f64 = 30.0;

thread_local! {
  static SWEEP_AT: Cell<usize> = const { Cell::new(MIN_SWEEP) };
  /// Buffers whose wrapper was collected.
  static RELEASED_BUFFERS: RefCell<Vec<u64>> =
    const { RefCell::new(Vec::new()) };
}

/// Runs while the garbage collector does, so the record is dropped later.
pub fn release_buffer(id: u64) {
  let _ = RELEASED_BUFFERS.try_with(|ids| ids.borrow_mut().push(id));
}

fn drop_released_buffers() {
  let ids = RELEASED_BUFFERS.with(|ids| std::mem::take(&mut *ids.borrow_mut()));
  for id in ids {
    let record = BUFFERS.with(|buffers| buffers.borrow_mut().remove(&id));
    drop(record);
  }
}

/// Removes the contexts whose wrapper was collected, and releases the nodes a
/// closed context no longer plays.
pub fn sweep_contexts(scope: &mut v8::PinScope) {
  let mut dead = Vec::new();
  let mut closed = HashSet::new();
  CONTEXTS.with(|contexts| {
    for (id, context) in contexts.borrow().iter() {
      let collected = context
        .object
        .as_ref()
        .is_some_and(|object| object.to_local(scope).is_none());
      if collected {
        dead.push(*id);
      } else if context.state == RunState::Closed {
        closed.insert(*id);
      }
    }
  });
  NODES.with(|nodes| {
    for node in nodes.borrow_mut().values_mut() {
      if closed.contains(&node.context) && !node.pending_ended {
        node.object = None;
      }
    }
  });
  for id in dead {
    playback::stop(id);
    let nodes: HashSet<u64> = NODES.with(|nodes| {
      nodes
        .borrow()
        .iter()
        .filter(|(_, node)| node.context == id)
        .map(|(node, _)| *node)
        .collect()
    });
    remove_nodes(&nodes);
    PARAMS.with(|params| {
      params.borrow_mut().retain(|_, param| param.context != id);
    });
    WAVES.with(|waves| {
      waves.borrow_mut().retain(|_, wave| wave.context != id);
    });
    let listener =
      LISTENERS.with(|listeners| listeners.borrow_mut().remove(&id));
    drop(listener);
    let record = CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&id));
    drop(record);
  }
}

/// Removes nodes that script cannot reach and that can never change what is
/// heard again. Runs when the node count has doubled since the last sweep.
pub fn sweep_nodes(scope: &mut v8::PinScope) {
  if NODES.with(|nodes| nodes.borrow().len()) < SWEEP_AT.get() {
    return;
  }
  loop {
    let removable = removable_nodes(scope);
    if removable.is_empty() {
      break;
    }
    remove_nodes(&removable);
  }
  let len = NODES.with(|nodes| nodes.borrow().len());
  SWEEP_AT.set((len * 2).max(MIN_SWEEP));
}

fn removable_nodes(scope: &mut v8::PinScope) -> HashSet<u64> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let fed: HashSet<u64> = nodes
      .values()
      .flat_map(|node| &node.connections)
      .filter_map(|connection| match connection.target {
        ConnTarget::Node { id, .. } => Some(id),
        ConnTarget::Param(_) => None,
      })
      .collect();
    let mut removable = HashSet::new();
    for (id, node) in nodes.iter_mut() {
      if matches!(
        node.kind,
        Kind::Destination | Kind::Worklet { .. } | Kind::StreamOut { .. }
      ) || node.object.is_some()
        || node
          .wrapper
          .as_ref()
          .is_none_or(|wrapper| wrapper.to_local(scope).is_some())
        || PARAMS.with(|params| {
          let params = params.borrow();
          param_ids(&node.kind).iter().any(|param| {
            params.get(param).is_some_and(|param| {
              param
                .wrapper
                .as_ref()
                .is_some_and(|wrapper| wrapper.to_local(scope).is_some())
            })
          })
        })
      {
        continue;
      }
      // An unheld source was never started, or has ended. An unheard node
      // cannot be connected again, as script cannot reach it.
      let silent = node.connections.is_empty()
        || match node.kind {
          Kind::Constant { .. }
          | Kind::Oscillator { .. }
          | Kind::Buffer { .. } => true,
          Kind::Gain { .. }
          | Kind::StereoPanner { .. }
          | Kind::Merger
          | Kind::Splitter
          | Kind::Analyser { .. } => !fed.contains(id),
          Kind::Delay { .. }
          | Kind::Biquad { .. }
          | Kind::Iir { .. }
          | Kind::Panner { .. }
          | Kind::Convolver { .. }
          | Kind::Dynamics { .. } => !fed.contains(id) && rung_out(*id, node),
          // A curve can turn silence into a signal.
          _ => false,
        };
      if silent {
        removable.insert(*id);
      }
    }
    removable
  })
}

/// Whether a node without an input has had time to fall silent.
fn rung_out(id: u64, node: &mut NodeRecord) -> bool {
  let Some((frame, rate)) = CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&node.context)
      .map(|context| (context.frame, context.sample_rate))
  }) else {
    return false;
  };
  let since = *node.quiet_since.get_or_insert(frame);
  let delayed = match node.kind {
    Kind::Delay { frames, .. } => frames as u64,
    _ => 0,
  };
  let impulse = TAILS.with(|tails| match tails.borrow().get(&id) {
    Some(Tail::Convolver { kernels, .. }) => {
      kernels.iter().map(Vec::len).max().unwrap_or(0) as u64
    }
    _ => 0,
  });
  let grace = delayed.max(impulse) + (RING_SECONDS * rate) as u64;
  frame.saturating_sub(since) > grace
}

fn remove_nodes(ids: &HashSet<u64>) {
  let removed: Vec<NodeRecord> = NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    ids.iter().filter_map(|id| nodes.remove(id)).collect()
  });
  let params: HashSet<u64> = removed
    .iter()
    .flat_map(|node| param_ids(&node.kind))
    .collect();
  PARAMS.with(|slot| {
    slot.borrow_mut().retain(|id, _| !params.contains(id));
  });
  NODES.with(|nodes| {
    for node in nodes.borrow_mut().values_mut() {
      node
        .connections
        .retain(|connection| match connection.target {
          ConnTarget::Node { id, .. } => !ids.contains(&id),
          ConnTarget::Param(param) => !params.contains(&param),
        });
    }
  });
  for id in ids {
    TAILS.with(|slot| slot.borrow_mut().remove(id));
    CURVES.with(|slot| slot.borrow_mut().remove(id));
    CONVOLVER_BUFFERS.with(|slot| slot.borrow_mut().remove(id));
    SOURCE_BUFFERS.with(|slot| slot.borrow_mut().remove(id));
    MUTED.with(|slot| slot.borrow_mut().remove(id));
  }
}

pub fn insert_node(id: u64, shell: NodeShell, kind: Kind) {
  let mode = match shell.mode {
    "clamped-max" => ChannelMode::ClampedMax,
    "explicit" => ChannelMode::Explicit,
    _ => ChannelMode::Max,
  };
  let interpretation = if shell.interpretation == "discrete" {
    Interpretation::Discrete
  } else {
    Interpretation::Speakers
  };
  NODES.with(|nodes| {
    nodes.borrow_mut().insert(
      id,
      NodeRecord {
        context: shell.context,
        inputs: shell.inputs,
        outputs: shell.outputs,
        channel_count: shell.channel_count,
        max_channels: shell.max_channels,
        over_max: if shell.index_over_max {
          OverMax::IndexSize
        } else {
          OverMax::NotSupported
        },
        mode,
        interpretation,
        kind,
        connections: Vec::new(),
        object: None,
        wrapper: None,
        quiet_since: None,
        port: None,
        parameters: None,
        ended: false,
        pending_ended: false,
      },
    );
  });
}

pub fn set_node_object(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  let wrapper = v8::Weak::new(scope, object);
  let params = NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let node = nodes.get_mut(&id)?;
    node.wrapper = Some(wrapper);
    if matches!(node.kind, Kind::Worklet { .. }) {
      node.object = Some(v8::Global::new(scope, object));
    }
    Some((node.context, param_ids(&node.kind)))
  });
  let Some((context, params)) = params else {
    return;
  };
  keep_context(scope, context, object);
  for param in params {
    hand_over_param(scope, context, object, param);
  }
}

/// Keeps the wrapper of a source until its `ended` event. Returns whether this
/// call started holding it.
pub fn hold_node(scope: &mut v8::PinScope, id: u64) -> bool {
  NODES.with(|nodes| {
    if let Some(node) = nodes.borrow_mut().get_mut(&id)
      && !node.ended
      && node.object.is_none()
      && let Some(wrapper) = node.wrapper.as_ref()
      && let Some(object) = wrapper.to_local(scope)
    {
      node.object = Some(v8::Global::new(scope, object));
      return true;
    }
    false
  })
}

pub fn unhold_node(id: u64) {
  NODES.with(|nodes| {
    if let Some(node) = nodes.borrow_mut().get_mut(&id) {
      node.object = None;
    }
  });
}

pub fn node_object(id: u64) -> Option<v8::Global<v8::Object>> {
  NODES
    .with(|nodes| nodes.borrow().get(&id).and_then(|node| node.object.clone()))
}

pub fn set_node_port(id: u64, port: v8::Global<v8::Object>) {
  NODES.with(|nodes| {
    if let Some(node) = nodes.borrow_mut().get_mut(&id) {
      node.port = Some(port);
    }
  });
}

pub fn node_port(id: u64) -> Option<v8::Global<v8::Object>> {
  NODES.with(|nodes| nodes.borrow().get(&id).and_then(|node| node.port.clone()))
}

pub fn set_parameters(id: u64, map: v8::Global<v8::Object>) {
  NODES.with(|nodes| {
    if let Some(node) = nodes.borrow_mut().get_mut(&id) {
      node.parameters = Some(map);
    }
  });
}

pub fn parameters(id: u64) -> Option<v8::Global<v8::Object>> {
  NODES.with(|nodes| {
    nodes
      .borrow()
      .get(&id)
      .and_then(|node| node.parameters.clone())
  })
}

pub fn insert_param(
  id: u64,
  context: u64,
  value: f64,
  default: f64,
  min: f64,
  max: f64,
  a_rate: bool,
) {
  let value = clamp_param(value, min, max);
  PARAMS.with(|params| {
    params.borrow_mut().insert(
      id,
      ParamRecord {
        value,
        default,
        min,
        max,
        a_rate,
        locked: false,
        k_only: false,
        context,
        events: Vec::new(),
        object: None,
        wrapper: None,
      },
    );
  });
}

pub fn set_param_object(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  PARAMS.with(|params| {
    if let Some(param) = params.borrow_mut().get_mut(&id) {
      param.wrapper = Some(v8::Weak::new(scope, object));
      param.object = Some(v8::Global::new(scope, object));
    }
  });
}

pub fn param_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  PARAMS.with(|params| {
    let params = params.borrow();
    let param = params.get(&id)?;
    match param.object.as_ref() {
      Some(object) => Some(v8::Local::new(scope, object)),
      None => param.wrapper.as_ref()?.to_local(scope),
    }
  })
}

pub struct ParamView {
  pub value: f64,
  pub default: f64,
  pub min: f64,
  pub max: f64,
  pub a_rate: bool,
}

pub fn param_view(id: u64) -> Option<ParamView> {
  let context = PARAMS
    .with(|params| params.borrow().get(&id).map(|param| param.context))?;
  let time = context_time(context).unwrap_or(0.0);
  PARAMS.with(|params| {
    params.borrow().get(&id).map(|param| {
      let value = clamp_param(
        value_at(param.value, &param.events, time),
        param.min,
        param.max,
      );
      ParamView {
        value,
        default: param.default,
        min: param.min,
        max: param.max,
        a_rate: param.a_rate,
      }
    })
  })
}

pub fn lock_param(id: u64) {
  PARAMS.with(|params| {
    if let Some(param) = params.borrow_mut().get_mut(&id) {
      param.locked = true;
    }
  });
}

pub fn set_k_rate_only(id: u64) {
  PARAMS.with(|params| {
    if let Some(param) = params.borrow_mut().get_mut(&id) {
      param.k_only = true;
      param.a_rate = false;
    }
  });
}

pub fn set_intrinsic(id: u64, value: f64) {
  PARAMS.with(|params| {
    if let Some(param) = params.borrow_mut().get_mut(&id) {
      param.value = clamp_param(value, param.min, param.max);
    }
  });
}

fn ensure_unlocked(id: u64) -> Result<(), Fault> {
  PARAMS.with(|params| match params.borrow().get(&id) {
    None => Err(Fault::type_("Invalid AudioParam")),
    Some(param) if param.locked => Err(Fault::dom(
      "InvalidStateError",
      "The AudioParam cannot be modified",
    )),
    Some(_) => Ok(()),
  })
}

pub fn set_param_value(id: u64, value: f64) -> Result<(), Fault> {
  ensure_unlocked(id)?;
  if value.is_nan() {
    return Ok(());
  }
  let context = param_context(id)?;
  let time = context_time(context).unwrap_or(0.0);
  with_param(id, |param| {
    // Assigning `value` is `setValueAtTime` at `currentTime`. A finite value
    // outside the nominal range stays on the timeline so an audio-rate input
    // is offset before the sum is clamped. A curve that starts at that
    // instant is already running.
    let value = if value.is_finite() {
      value
    } else {
      clamp_param(value, param.min, param.max)
    };
    reject_inside_curve(&param.events, time, true)?;
    param.value = value;
    insert_event(
      &mut param.events,
      AutomationEvent {
        time,
        kind: EventKind::SetValue { value },
      },
    );
    Ok(())
  })
}

fn automation_time(id: u64, time: f64) -> Result<f64, Fault> {
  ensure_unlocked(id)?;
  clamp_past(id, check_time(time)?)
}

pub fn set_value_at_time(id: u64, value: f64, time: f64) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  let value = check_finite(value)?;
  with_param(id, |param| {
    reject_inside_curve(&param.events, time, false)?;
    insert_event(
      &mut param.events,
      AutomationEvent {
        time,
        kind: EventKind::SetValue { value },
      },
    );
    Ok(())
  })
}

pub fn linear_ramp_to_value_at_time(
  id: u64,
  value: f64,
  time: f64,
) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  let value = check_finite(value)?;
  with_param(id, |param| {
    reject_inside_curve(&param.events, time, false)?;
    insert_ramp_anchor(param, time);
    insert_event(
      &mut param.events,
      AutomationEvent {
        time,
        kind: EventKind::LinearRamp { value },
      },
    );
    Ok(())
  })
}

pub fn exponential_ramp_to_value_at_time(
  id: u64,
  value: f64,
  time: f64,
) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  let value = check_finite(value)?;
  with_param(id, |param| {
    reject_inside_curve(&param.events, time, false)?;
    // Web IDL `float` rounds before the zero check, so 1e-100 is 0.
    // A negative target stays; the ramp holds until `time` and then jumps.
    if value as f32 == 0.0 {
      return Err(Fault::range("The exponential ramp value must not be 0"));
    }
    insert_ramp_anchor(param, time);
    insert_event(
      &mut param.events,
      AutomationEvent {
        time,
        kind: EventKind::ExponentialRamp { value },
      },
    );
    Ok(())
  })
}

pub fn set_target_at_time(
  id: u64,
  target: f64,
  time: f64,
  time_constant: f64,
) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  let target = check_finite(target)?;
  if !time_constant.is_finite() {
    return Err(Fault::type_("The value is not finite"));
  }
  if time_constant < 0.0 {
    return Err(Fault::range("The time constant must be positive"));
  }
  with_param(id, |param| {
    reject_inside_curve(&param.events, time, false)?;
    let start_value = value_at(param.value, &param.events, time);
    insert_event(
      &mut param.events,
      AutomationEvent {
        time,
        kind: EventKind::SetTarget {
          target,
          time_constant,
          start_value,
        },
      },
    );
    Ok(())
  })
}

pub fn set_value_curve_at_time(
  id: u64,
  values: Vec<f32>,
  time: f64,
  duration: f64,
) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  if values.len() < 2 {
    return Err(Fault::dom(
      "InvalidStateError",
      "The curve needs at least two values",
    ));
  }
  if values.iter().any(|sample| !sample.is_finite()) {
    return Err(Fault::type_("The value is not finite"));
  }
  if !duration.is_finite() {
    return Err(Fault::type_("The duration is not finite"));
  }
  if duration <= 0.0 {
    return Err(Fault::range("The duration must be positive"));
  }
  with_param(id, |param| {
    reject_curve_overlap(&param.events, time, duration)?;
    insert_event(
      &mut param.events,
      AutomationEvent {
        time,
        kind: EventKind::SetValueCurve { duration, values },
      },
    );
    Ok(())
  })
}

pub fn cancel_scheduled_values(id: u64, time: f64) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  with_param(id, |param| {
    // A curve that started earlier and is still running is removed too.
    if let Some(index) = param.events.iter().position(|event| {
      event.time >= time
        || matches!(
          &event.kind,
          EventKind::SetValueCurve { duration, .. }
            if event.time + *duration > time
        )
    }) {
      param.events.truncate(index);
    }
    Ok(())
  })
}

pub fn cancel_and_hold_at_time(id: u64, time: f64) -> Result<(), Fault> {
  let time = automation_time(id, time)?;
  with_param(id, |param| {
    hold_at(&mut param.events, param.value, time);
    Ok(())
  })
}

pub fn set_param_rate(id: u64, a_rate: bool) -> Result<(), Fault> {
  ensure_unlocked(id)?;
  PARAMS.with(|params| {
    let mut params = params.borrow_mut();
    let Some(param) = params.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioParam"));
    };
    if param.k_only && a_rate {
      return Err(Fault::dom(
        "InvalidStateError",
        "The automation rate cannot be changed",
      ));
    }
    param.a_rate = a_rate;
    Ok(())
  })
}

fn clamp_param(value: f64, min: f64, max: f64) -> f64 {
  if !value.is_finite() {
    if value.is_infinite() && value.is_sign_negative() {
      min
    } else if value.is_infinite() {
      max
    } else {
      0.0
    }
  } else {
    value.clamp(min, max)
  }
}

fn param_context(id: u64) -> Result<u64, Fault> {
  PARAMS.with(|params| {
    params
      .borrow()
      .get(&id)
      .map(|param| param.context)
      .ok_or_else(|| Fault::type_("Invalid AudioParam"))
  })
}

fn with_param(
  id: u64,
  body: impl FnOnce(&mut ParamRecord) -> Result<(), Fault>,
) -> Result<(), Fault> {
  PARAMS.with(|params| {
    let mut params = params.borrow_mut();
    let Some(param) = params.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioParam"));
    };
    body(param)
  })
}

fn check_time(time: f64) -> Result<f64, Fault> {
  if !time.is_finite() {
    Err(Fault::type_("The time is not finite"))
  } else if time.is_sign_negative() {
    Err(Fault::range("The time is negative"))
  } else {
    Ok(time)
  }
}

fn check_finite(value: f64) -> Result<f64, Fault> {
  if value.is_finite() {
    Ok(value)
  } else {
    Err(Fault::type_("The value is not finite"))
  }
}

fn clamp_past(id: u64, time: f64) -> Result<f64, Fault> {
  let context = param_context(id)?;
  let now = context_time(context).unwrap_or(0.0);
  Ok(if time < now { now } else { time })
}

/// A ramp with no strictly earlier event is preceded by `setValueAtTime` of
/// the intrinsic value at `currentTime`.
fn insert_ramp_anchor(param: &mut ParamRecord, end: f64) {
  if param.events.iter().any(|event| event.time < end) {
    return;
  }
  let now = context_time(param.context).unwrap_or(0.0).min(end);
  insert_event(
    &mut param.events,
    AutomationEvent {
      time: now,
      kind: EventKind::SetValue { value: param.value },
    },
  );
}

fn reject_inside_curve(
  events: &[AutomationEvent],
  time: f64,
  include_start: bool,
) -> Result<(), Fault> {
  for event in events {
    let EventKind::SetValueCurve { duration, .. } = &event.kind else {
      continue;
    };
    let started = if include_start {
      time >= event.time
    } else {
      time > event.time
    };
    if started && time < event.time + duration {
      return Err(Fault::dom(
        "NotSupportedError",
        "The time is inside a value curve",
      ));
    }
  }
  Ok(())
}

fn reject_curve_overlap(
  events: &[AutomationEvent],
  time: f64,
  duration: f64,
) -> Result<(), Fault> {
  let end = time + duration;
  for event in events {
    let overlaps = match &event.kind {
      EventKind::SetValueCurve {
        duration: existing, ..
      } => time < event.time + existing && event.time < end,
      _ => event.time > time && event.time < end,
    };
    if overlaps {
      return Err(Fault::dom(
        "NotSupportedError",
        "The curve overlaps an event",
      ));
    }
  }
  Ok(())
}

fn insert_event(events: &mut Vec<AutomationEvent>, event: AutomationEvent) {
  // Same-time events stay in call order. A ramp approaches the first event
  // at its end time, and the value at that time is the last event.
  let end = events.partition_point(|found| found.time <= event.time);
  events.insert(end, event);
}

fn event_anchor(event: &AutomationEvent) -> f64 {
  match &event.kind {
    EventKind::SetValue { value }
    | EventKind::LinearRamp { value }
    | EventKind::ExponentialRamp { value } => *value,
    EventKind::SetTarget { start_value, .. } => *start_value,
    EventKind::SetValueCurve { values, .. } => {
      values.first().copied().unwrap_or(0.0) as f64
    }
  }
}

fn hold_at(events: &mut Vec<AutomationEvent>, intrinsic: f64, time: f64) {
  // A curve or setTarget that starts at the hold time has not run.
  events.retain(|event| {
    event.time != time
      || !matches!(
        event.kind,
        EventKind::SetTarget { .. } | EventKind::SetValueCurve { .. }
      )
  });
  let next = events.iter().position(|event| event.time > time);
  let next_is_ramp = next.is_some_and(|index| {
    matches!(
      events[index].kind,
      EventKind::LinearRamp { .. } | EventKind::ExponentialRamp { .. }
    )
  });
  if let Some(index) = next
    && next_is_ramp
  {
    let value = value_at(intrinsic, events, time);
    events[index].time = time;
    match &mut events[index].kind {
      EventKind::LinearRamp { value: slot }
      | EventKind::ExponentialRamp { value: slot } => *slot = value,
      _ => {}
    }
    events.retain(|event| event.time <= time);
    sort_events(events);
    // The held sample is the single-precision value. A later ramp starts
    // from that, matching `setValueAtTime` of the rounded automation.
    insert_event(
      events,
      AutomationEvent {
        time,
        kind: EventKind::SetValue {
          value: f64::from(value as f32),
        },
      },
    );
    return;
  }
  let value = value_at(intrinsic, events, time);
  events.retain(|event| event.time <= time);
  insert_event(
    events,
    AutomationEvent {
      time,
      kind: EventKind::SetValue { value },
    },
  );
}

fn sort_events(events: &mut [AutomationEvent]) {
  events.sort_by(|left, right| {
    left
      .time
      .partial_cmp(&right.time)
      .unwrap_or(std::cmp::Ordering::Equal)
  });
}

/// A linear ramp rendered into audio is `v1 + (v2 - v1) * x` in single
/// precision. The multiply happens before the add, which is the same order
/// as a `ConstantSource` offset added to the parameter's intrinsic value.
fn linear_rendered(events: &[AutomationEvent], time: f64) -> Option<f64> {
  if events.is_empty() || time < events[0].time {
    return None;
  }
  let mut index = 0;
  for (cursor, event) in events.iter().enumerate() {
    if event.time <= time {
      index = cursor;
    } else {
      break;
    }
  }
  let event = &events[index];
  let next = events.get(index + 1)?;
  if next.time <= event.time {
    return None;
  }
  let EventKind::LinearRamp { value } = next.kind else {
    return None;
  };
  let start = event_anchor(event);
  let portion =
    ((time - event.time) / (next.time - event.time)).clamp(0.0, 1.0);
  let v1 = start as f32;
  let delta = value as f32 - v1;
  let x = portion as f32;
  Some(f64::from(v1 + delta * x))
}

fn rendered_value(
  intrinsic: f64,
  events: &[AutomationEvent],
  time: f64,
) -> f64 {
  linear_rendered(events, time)
    .unwrap_or_else(|| value_at(intrinsic, events, time))
}

fn value_at(intrinsic: f64, events: &[AutomationEvent], time: f64) -> f64 {
  if events.is_empty() || time < events[0].time {
    return intrinsic;
  }
  let mut index = 0;
  for (cursor, event) in events.iter().enumerate() {
    if event.time <= time {
      index = cursor;
    } else {
      break;
    }
  }
  let event = &events[index];
  if let Some(next) = events.get(index + 1)
    && next.time > event.time
    && matches!(
      next.kind,
      EventKind::LinearRamp { .. } | EventKind::ExponentialRamp { .. }
    )
  {
    let start = event_anchor(event);
    let portion =
      ((time - event.time) / (next.time - event.time)).clamp(0.0, 1.0);
    return match next.kind {
      EventKind::LinearRamp { value } => start + (value - start) * portion,
      EventKind::ExponentialRamp { value } => {
        // Opposite signs, or a zero start, hold the start value until the
        // end time. The event's own value applies at that time.
        if start == 0.0 || start.signum() != value.signum() {
          start
        } else {
          start * (value / start).powf(portion)
        }
      }
      _ => start,
    };
  }
  match &event.kind {
    EventKind::SetValue { value }
    | EventKind::LinearRamp { value }
    | EventKind::ExponentialRamp { value } => *value,
    EventKind::SetTarget {
      target,
      time_constant,
      start_value,
    } => {
      if *time_constant <= 0.0 {
        *target
      } else {
        let elapsed = time - event.time;
        *target + (*start_value - *target) * (-elapsed / *time_constant).exp()
      }
    }
    EventKind::SetValueCurve { duration, values } => {
      curve_at(event.time, *duration, values, time)
    }
  }
}

fn curve_at(start: f64, duration: f64, values: &[f32], time: f64) -> f64 {
  let last = values.last().copied().unwrap_or(0.0) as f64;
  if values.len() < 2 || duration <= 0.0 || time >= start + duration {
    return last;
  }
  if time <= start {
    return values[0] as f64;
  }
  let span = (values.len() - 1) as f64;
  let position = span * (time - start) / duration;
  let index = (position.floor() as usize).min(values.len() - 2);
  let fraction = position - index as f64;
  let left = f64::from(values[index]);
  let right = f64::from(values[index + 1]);
  left + (right - left) * fraction
}

fn apply_param(
  intrinsic: f64,
  audio: f64,
  default: f64,
  min: f64,
  max: f64,
) -> f64 {
  let mut sum = intrinsic + audio;
  if sum.is_nan() {
    sum = default;
  }
  // A connected input is a float sample. Round the rendered value the same
  // way so a direct automation matches that input.
  f64::from(clamp_param(sum, min, max) as f32)
}

pub fn insert_buffer(id: u64, rate: f64, channels: Vec<Vec<f32>>) {
  drop_released_buffers();
  BUFFERS.with(|buffers| {
    buffers.borrow_mut().insert(
      id,
      BufferRecord {
        rate,
        channels: channels
          .into_iter()
          .map(|samples| ChannelData {
            samples,
            view: None,
          })
          .collect(),
      },
    );
  });
}

pub struct BufferView {
  pub rate: f64,
  pub length: u32,
  pub channels: u32,
}

pub fn buffer_view(id: u64) -> Option<BufferView> {
  BUFFERS.with(|buffers| {
    buffers.borrow().get(&id).map(|buffer| BufferView {
      rate: buffer.rate,
      length: buffer
        .channels
        .first()
        .map(|channel| channel.samples.len() as u32)
        .unwrap_or(0),
      channels: buffer.channels.len() as u32,
    })
  })
}

pub fn channel_view(
  scope: &mut v8::PinScope,
  id: u64,
  channel: u32,
) -> Result<Js, Fault> {
  let samples = read_channel(scope, id, channel)?;
  let existing = BUFFERS.with(|buffers| {
    buffers.borrow().get(&id).and_then(|buffer| {
      buffer
        .channels
        .get(channel as usize)
        .and_then(|channel| channel.view.clone())
    })
  });
  if let Some(view) = existing {
    let local: v8::Local<v8::Value> = v8::Local::new(scope, view).into();
    return Ok(Js(v8::Global::new(scope, local)));
  }
  let view = f32_array(scope, &samples);
  BUFFERS.with(|buffers| {
    if let Some(buffer) = buffers.borrow_mut().get_mut(&id)
      && let Some(channel) = buffer.channels.get_mut(channel as usize)
    {
      channel.view = Some(v8::Global::new(scope, view));
    }
  });
  Ok(Js::new(scope, view))
}

pub fn copy_from_channel(
  scope: &mut v8::PinScope,
  id: u64,
  channel: u32,
  start: u32,
  destination: v8::Local<v8::Float32Array>,
) -> Result<(), Fault> {
  reject_shared(destination)?;
  let samples = read_channel(scope, id, channel)?;
  if start as usize >= samples.len() {
    return Ok(());
  }
  let count = (samples.len() - start as usize).min(destination.length());
  let start = start as usize;
  write_view_range(scope, destination, &samples[start..start + count]);
  Ok(())
}

pub fn copy_to_channel(
  scope: &mut v8::PinScope,
  id: u64,
  channel: u32,
  start: u32,
  source: v8::Local<v8::Float32Array>,
) -> Result<(), Fault> {
  reject_shared(source)?;
  let incoming = util::read_f32_view(scope, source);
  let mut samples = read_channel(scope, id, channel)?;
  if start as usize >= samples.len() {
    return Ok(());
  }
  let start_index = start as usize;
  let count = (samples.len() - start_index).min(incoming.len());
  samples[start_index..start_index + count].copy_from_slice(&incoming[..count]);
  write_channel(scope, id, channel, &samples)
}

fn reject_shared(view: v8::Local<v8::Float32Array>) -> Result<(), Fault> {
  if view
    .get_backing_store()
    .is_some_and(|store| store.is_shared())
  {
    return Err(Fault::type_("The Float32Array must not be shared"));
  }
  Ok(())
}

fn write_channel(
  scope: &mut v8::PinScope,
  id: u64,
  channel: u32,
  samples: &[f32],
) -> Result<(), Fault> {
  let view = BUFFERS.with(|buffers| {
    let mut buffers = buffers.borrow_mut();
    let Some(buffer) = buffers.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioBuffer"));
    };
    let Some(stored) = buffer.channels.get_mut(channel as usize) else {
      return Err(Fault::dom(
        "IndexSizeError",
        "The channel index is out of range",
      ));
    };
    stored.samples.clear();
    stored.samples.extend_from_slice(samples);
    Ok(stored.view.clone())
  })?;
  if let Some(view) = view {
    let view = v8::Local::new(scope, view);
    if view
      .buffer(scope)
      .is_some_and(|buffer| !buffer.was_detached())
    {
      write_view_range(scope, view, samples);
    }
  }
  Ok(())
}

fn write_view_range(
  scope: &mut v8::PinScope,
  view: v8::Local<v8::Float32Array>,
  samples: &[f32],
) {
  let count = samples.len().min(view.length());
  if count == 0 {
    return;
  }
  let bytes = f32_to_bytes(&samples[..count]);
  let Some(buffer) = view.buffer(scope) else {
    return;
  };
  let Some(data) = buffer.data() else {
    return;
  };
  let offset = view.byte_offset();
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      data.as_ptr().cast::<u8>().add(offset),
      bytes.len(),
    );
  }
}

fn read_channel(
  scope: &mut v8::PinScope,
  id: u64,
  channel: u32,
) -> Result<Vec<f32>, Fault> {
  let (view, samples) = BUFFERS.with(|buffers| {
    let buffers = buffers.borrow();
    let Some(buffer) = buffers.get(&id) else {
      return Err(Fault::type_("Invalid AudioBuffer"));
    };
    let Some(stored) = buffer.channels.get(channel as usize) else {
      return Err(Fault::dom(
        "IndexSizeError",
        "The channel index is out of range",
      ));
    };
    Ok((stored.view.clone(), stored.samples.clone()))
  })?;
  if let Some(view) = view {
    let view = v8::Local::new(scope, view);
    return Ok(util::read_f32_view(scope, view));
  }
  Ok(samples)
}

pub fn copy_wave(id: u64) -> Option<(u64, Wave)> {
  WAVES.with(|waves| {
    let waves = waves.borrow();
    let wave = waves.get(&id)?;
    Some((
      wave.context,
      Wave::Periodic {
        real: wave.real.clone(),
        imag: wave.imag.clone(),
      },
    ))
  })
}

pub fn register_wave(id: u64, context: u64, real: Vec<f32>, imag: Vec<f32>) {
  WAVES.with(|waves| {
    waves.borrow_mut().insert(
      id,
      WaveRecord {
        context,
        real,
        imag,
      },
    );
  });
}

#[allow(clippy::too_many_arguments)]
pub fn register_context(
  id: u64,
  sample_rate: f64,
  quantum: u32,
  realtime: bool,
  channels: u32,
  length: Option<u32>,
  destination: u64,
  destination_object: v8::Global<v8::Object>,
  sink: AudioSink,
  owner: Option<String>,
) {
  CONTEXTS.with(|contexts| {
    contexts.borrow_mut().insert(
      id,
      ContextRecord {
        sample_rate,
        quantum,
        realtime,
        state: if realtime {
          RunState::Running
        } else {
          RunState::Suspended
        },
        channels,
        length,
        frame: 0,
        rendered: 0,
        committed: 0,
        chunks: VecDeque::new(),
        suspended_render: false,
        offline_pump: false,
        destination,
        destination_object: Child::Pending(destination_object),
        suspends: Vec::new(),
        render_called: false,
        object: None,
        worklet: None,
        clock_started: false,
        clock: MediaClock::new(),
        stats: PlaybackStats::new(Instant::now(), realtime),
        stats_object: None,
        generation: 0,
        pump_queued: false,
        sink,
        sink_requested: 0,
        sink_applied: 0,
        graph_generation: yuzuko_core::module_generation(),
        owner,
      },
    );
  });
}

pub fn context_sink(id: u64) -> Option<AudioSink> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .map(|context| context.sink.clone())
  })
}

pub fn set_context_object(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  let weak = v8::Weak::new(scope, object);
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id) {
      context.object = Some(weak);
    }
  });
  let destination = CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    contexts.get(&id)?.destination_object.local(scope)
  });
  if let Some(destination) = destination {
    adopt(scope, id, "yuzuko.audioDestination", destination);
    let weak = v8::Weak::new(scope, destination);
    CONTEXTS.with(|contexts| {
      if let Some(context) = contexts.borrow_mut().get_mut(&id) {
        context.destination_object = Child::Held(weak);
      }
    });
  }
  adopt_listener(scope, id);
}

pub fn context_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id)?.object.as_ref()?.to_local(scope)
  })
}

pub fn context_rate(id: u64) -> Option<f64> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .map(|context| context.sample_rate)
  })
}

pub fn context_quantum(id: u64) -> Option<u32> {
  CONTEXTS
    .with(|contexts| contexts.borrow().get(&id).map(|context| context.quantum))
}

pub fn context_state(id: u64) -> Option<&'static str> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .map(|context| match context.state {
        RunState::Suspended => "suspended",
        RunState::Running => "running",
        RunState::Closed => "closed",
      })
  })
}

pub fn context_time(id: u64) -> Option<f64> {
  CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let context = contexts.get(&id)?;
    if context.realtime {
      Some(context.clock.seconds())
    } else {
      Some(rendered_seconds(context))
    }
  })
}

pub fn context_length(id: u64) -> Option<Option<u32>> {
  CONTEXTS
    .with(|contexts| contexts.borrow().get(&id).map(|context| context.length))
}

pub fn base_latency(id: u64) -> Option<f64> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .map(|context| f64::from(context.quantum) / context.sample_rate)
  })
}

pub fn output_latency(id: u64) -> f64 {
  playback::output_latency(id)
}

pub fn playback_stats_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)?
      .stats_object
      .as_ref()?
      .to_local(scope)
  })
}

pub fn store_playback_stats(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  adopt(scope, id, "yuzuko.audioPlaybackStats", object);
  let weak = v8::Weak::new(scope, object);
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id) {
      context.stats_object = Some(weak);
    }
  });
}

pub fn playback_numbers(scope: &mut v8::PinScope, id: u64) -> PlaybackNumbers {
  touch_playback_stats(scope, id);
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .map(|context| context.stats.numbers())
      .unwrap_or(PlaybackNumbers {
        total_duration: 0.0,
        underrun_duration: 0.0,
        underrun_events: 0,
        minimum_latency: 0.0,
        maximum_latency: 0.0,
        average_latency: 0.0,
      })
  })
}

pub fn reset_playback_latency(id: u64) {
  let latency = playback::output_latency(id);
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id) {
      context.stats.reset_latency(latency);
    }
  });
}

fn touch_playback_stats(scope: &mut v8::PinScope, id: u64) {
  let fresh = CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .is_some_and(|context| context.realtime && context.stats.fresh)
  });
  if fresh {
    return;
  }
  let Some(function) = v8::Function::new(scope, release_playback_task) else {
    return;
  };
  let arm = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return false;
    };
    if !context.realtime {
      return false;
    }
    let now = Instant::now();
    context.stats.consider(
      now,
      playback::output_latency(id),
      playback::underrun_stats(id),
    )
  });
  if !arm {
    return;
  }
  STATS_RELEASE.with(|queue| queue.borrow_mut().push_back(id));
  scope.enqueue_microtask(function);
}

fn release_playback_task(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let id = STATS_RELEASE.with(|queue| queue.borrow_mut().pop_front());
  let Some(id) = id else {
    return;
  };
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id) {
      context.stats.fresh = false;
    }
  });
}

pub fn destination_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id)?.destination_object.local(scope)
  })
}

/// Makes `object` keep the context `id` alive.
pub fn keep_context(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  let Some(context) = context_object(scope, id) else {
    return;
  };
  if let Some(name) = v8::String::new(scope, "yuzuko.audioContext") {
    let key = v8::Private::for_api(scope, Some(name));
    object.set_private(scope, key, context.into());
  }
}

/// Makes the context `id` and `child` keep each other alive.
fn adopt(
  scope: &mut v8::PinScope,
  id: u64,
  name: &str,
  child: v8::Local<v8::Object>,
) {
  keep_context(scope, id, child);
  if let Some(context) = context_object(scope, id)
    && let Some(name) = v8::String::new(scope, name)
  {
    let key = v8::Private::for_api(scope, Some(name));
    context.set_private(scope, key, child.into());
  }
}

/// Moves the wrapper of `param` to `holder`, so that `gain` keeps returning
/// the same object for as long as the holder lives.
fn hand_over_param(
  scope: &mut v8::PinScope,
  context: u64,
  holder: v8::Local<v8::Object>,
  param: u64,
) {
  let held =
    PARAMS.with(|params| params.borrow_mut().get_mut(&param)?.object.take());
  if let Some(held) = held
    && let Some(name) =
      v8::String::new(scope, &format!("yuzuko.audioParam.{param}"))
  {
    let key = v8::Private::for_api(scope, Some(name));
    let held = v8::Local::new(scope, held);
    holder.set_private(scope, key, held.into());
    keep_context(scope, context, held);
  }
}

pub struct NodeInfo {
  pub inputs: u32,
  pub outputs: u32,
  pub channel_count: u32,
  pub max_channels: u32,
  pub mode: &'static str,
  pub interpretation: &'static str,
  pub context: u64,
}

pub fn node_info(id: u64) -> Option<NodeInfo> {
  NODES.with(|nodes| {
    nodes.borrow().get(&id).map(|node| NodeInfo {
      inputs: node.inputs,
      outputs: node.outputs,
      channel_count: node.channel_count,
      max_channels: node.max_channels,
      mode: match node.mode {
        ChannelMode::Max => "max",
        ChannelMode::ClampedMax => "clamped-max",
        ChannelMode::Explicit => "explicit",
      },
      interpretation: match node.interpretation {
        Interpretation::Speakers => "speakers",
        Interpretation::Discrete => "discrete",
      },
      context: node.context,
    })
  })
}

pub fn set_channel_count(id: u64, count: u32) -> Result<(), Fault> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if matches!(node.kind, Kind::Merger | Kind::Splitter)
      && count != node.channel_count
    {
      return Err(Fault::dom(
        "InvalidStateError",
        "The channel count cannot be changed",
      ));
    }
    if stereo_limited(&node.kind) && count > 2 {
      return Err(Fault::dom(
        "NotSupportedError",
        "The channel count is not supported",
      ));
    }
    if count == 0 || count > MAX_CHANNELS {
      return Err(Fault::dom(
        "NotSupportedError",
        "The channel count is not supported",
      ));
    }
    if count > node.max_channels {
      return Err(match node.over_max {
        OverMax::IndexSize => {
          Fault::dom("IndexSizeError", "The channel count exceeds the maximum")
        }
        OverMax::NotSupported => {
          Fault::dom("NotSupportedError", "The channel count is not supported")
        }
      });
    }
    node.channel_count = count;
    Ok(())
  })
}

pub fn set_channel_mode(id: u64, mode: &str) -> Result<(), Fault> {
  // An unrecognized attribute value keeps the previous mode. A constructor
  // dictionary still rejects that string with TypeError.
  let mode = match mode {
    "max" => ChannelMode::Max,
    "clamped-max" => ChannelMode::ClampedMax,
    "explicit" => ChannelMode::Explicit,
    _ => return Ok(()),
  };
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if node.mode != mode {
      if matches!(node.kind, Kind::Merger | Kind::Splitter) {
        return Err(Fault::dom(
          "InvalidStateError",
          "The channel count mode cannot be changed",
        ));
      }
      if (stereo_limited(&node.kind)
        || matches!(node.kind, Kind::StreamOut { .. }))
        && mode == ChannelMode::Max
      {
        return Err(Fault::dom(
          "NotSupportedError",
          "The channel count mode is not supported",
        ));
      }
    }
    node.mode = mode;
    Ok(())
  })
}

pub fn set_interpretation(id: u64, value: &str) -> Result<(), Fault> {
  let interpretation = match value {
    "speakers" => Interpretation::Speakers,
    "discrete" => Interpretation::Discrete,
    _ => {
      return Err(Fault::type_("The channel interpretation is invalid"));
    }
  };
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if node.interpretation != interpretation
      && matches!(node.kind, Kind::Splitter)
    {
      return Err(Fault::dom(
        "InvalidStateError",
        "The channel interpretation cannot be changed",
      ));
    }
    node.interpretation = interpretation;
    Ok(())
  })
}

pub fn connect_node(
  source: u64,
  dest: u64,
  output: u32,
  input: u32,
) -> Result<(), Fault> {
  let (source_ctx, outputs) = NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let Some(node) = nodes.get(&source) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    Ok((node.context, node.outputs))
  })?;
  let (dest_ctx, inputs) = NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let Some(node) = nodes.get(&dest) else {
      return Err(Fault::type_("The destination is not an AudioNode"));
    };
    Ok((node.context, node.inputs))
  })?;
  if source_ctx != dest_ctx {
    return Err(Fault::dom(
      "InvalidAccessError",
      "The nodes belong to different contexts",
    ));
  }
  if output >= outputs {
    return Err(Fault::dom(
      "IndexSizeError",
      "The output index is out of range",
    ));
  }
  if input >= inputs {
    return Err(Fault::dom(
      "IndexSizeError",
      "The input index is out of range",
    ));
  }
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&source) else {
      return;
    };
    let duplicate = node.connections.iter().any(|connection| {
      connection.output == output
        && matches!(
          connection.target,
          ConnTarget::Node { id, input: slot } if id == dest && slot == input
        )
    });
    if !duplicate {
      node.connections.push(Connection {
        output,
        target: ConnTarget::Node { id: dest, input },
      });
    }
  });
  Ok(())
}

pub fn connect_param(
  source: u64,
  param: u64,
  output: u32,
) -> Result<(), Fault> {
  ensure_unlocked(param)?;
  let (source_ctx, outputs) = NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let Some(node) = nodes.get(&source) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    Ok((node.context, node.outputs))
  })?;
  let param_ctx = param_context(param)?;
  if source_ctx != param_ctx {
    return Err(Fault::dom(
      "InvalidAccessError",
      "The AudioParam belongs to a different context",
    ));
  }
  if output >= outputs {
    return Err(Fault::dom(
      "IndexSizeError",
      "The output index is out of range",
    ));
  }
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&source) else {
      return;
    };
    let duplicate = node.connections.iter().any(|connection| {
      connection.output == output
        && matches!(connection.target, ConnTarget::Param(id) if id == param)
    });
    if !duplicate {
      node.connections.push(Connection {
        output,
        target: ConnTarget::Param(param),
      });
    }
  });
  Ok(())
}

pub fn disconnect_all(id: u64) -> Result<(), Fault> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    node.connections.clear();
    Ok(())
  })
}

pub fn disconnect_output(id: u64, output: u32) -> Result<(), Fault> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if output >= node.outputs {
      return Err(Fault::dom(
        "IndexSizeError",
        "The output index is out of range",
      ));
    }
    node
      .connections
      .retain(|connection| connection.output != output);
    Ok(())
  })
}

pub fn disconnect_dest(
  id: u64,
  dest: u64,
  output: Option<u32>,
  input: Option<u32>,
) -> Result<(), Fault> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let outputs = {
      let Some(node) = nodes.get(&id) else {
        return Err(Fault::type_("Invalid AudioNode"));
      };
      node.outputs
    };
    // Reject an out-of-range index even when that output is not connected.
    if let Some(output) = output
      && output >= outputs
    {
      return Err(Fault::dom(
        "IndexSizeError",
        "The output index is out of range",
      ));
    }
    if let Some(input) = input {
      let Some(destination) = nodes.get(&dest) else {
        return Err(Fault::type_("The destination is not an AudioNode"));
      };
      if input >= destination.inputs {
        return Err(Fault::dom(
          "IndexSizeError",
          "The input index is out of range",
        ));
      }
    }
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    let before = node.connections.len();
    node.connections.retain(|connection| {
      let ConnTarget::Node {
        id: target,
        input: slot,
      } = connection.target
      else {
        return true;
      };
      if target != dest {
        return true;
      }
      if output.is_some_and(|output| connection.output != output) {
        return true;
      }
      if input.is_some_and(|input| slot != input) {
        return true;
      }
      false
    });
    if node.connections.len() == before {
      return Err(Fault::dom(
        "InvalidAccessError",
        "The node is not connected to that destination",
      ));
    }
    Ok(())
  })
}

pub fn disconnect_param(
  id: u64,
  param: u64,
  output: Option<u32>,
) -> Result<(), Fault> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if let Some(output) = output
      && output >= node.outputs
    {
      return Err(Fault::dom(
        "IndexSizeError",
        "The output index is out of range",
      ));
    }
    let before = node.connections.len();
    node.connections.retain(|connection| {
      let ConnTarget::Param(found) = connection.target else {
        return true;
      };
      if found != param {
        return true;
      }
      if output.is_some_and(|output| connection.output != output) {
        return true;
      }
      false
    });
    if node.connections.len() == before {
      return Err(Fault::dom(
        "InvalidAccessError",
        "The node is not connected to that AudioParam",
      ));
    }
    Ok(())
  })
}

fn context_of(node: u64) -> Option<u64> {
  NODES.with(|nodes| nodes.borrow().get(&node).map(|node| node.context))
}

pub fn source_start(
  scope: &mut v8::PinScope,
  id: u64,
  when: f64,
  offset: f64,
  duration: Option<f64>,
) -> Result<(), Fault> {
  if when.is_sign_negative() || offset.is_sign_negative() {
    return Err(Fault::range("The time is negative"));
  }
  if let Some(duration) = duration
    && duration.is_sign_negative()
  {
    return Err(Fault::range("The duration is negative"));
  }
  let context_id =
    context_of(id).ok_or_else(|| Fault::type_("Invalid AudioNode"))?;
  let (rate, start_frame, start_lead, realtime, running) =
    CONTEXTS.with(|contexts| {
      let contexts = contexts.borrow();
      let Some(context) = contexts.get(&context_id) else {
        return Err(Fault::type_("Invalid AudioContext"));
      };
      let (start_frame, start_lead) = scheduled_start(context, when);
      Ok((
        context.sample_rate,
        start_frame,
        start_lead,
        context.realtime,
        context.state == RunState::Running,
      ))
    })?;
  let (buffer_id, buffer_rate) = NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let Some(node) = nodes.get(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    let Some(play) = play_ref(&node.kind) else {
      return Err(Fault::type_("The node is not an AudioScheduledSourceNode"));
    };
    if play.started {
      return Err(Fault::dom(
        "InvalidStateError",
        "The source has already been started",
      ));
    }
    let buffer_id = match &node.kind {
      Kind::Buffer { buffer, .. } => *buffer,
      _ => None,
    };
    let buffer_rate = buffer_id.and_then(|buffer| {
      BUFFERS
        .with(|buffers| buffers.borrow().get(&buffer).map(|buffer| buffer.rate))
    });
    Ok((buffer_id, buffer_rate))
  })?;
  let acquired =
    buffer_id.map(|buffer| acquire_contents(scope, buffer).unwrap_or_default());
  let fire_ended_now = NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    match &mut node.kind {
      Kind::Buffer {
        play,
        acquired: slot,
        ..
      } => {
        if play.started {
          return Err(Fault::dom(
            "InvalidStateError",
            "The source has already been started",
          ));
        }
        arm_play(play, start_frame, start_lead, duration, rate);
        if buffer_id.is_none() {
          *slot = Some(Arc::new(Vec::new()));
          node.pending_ended = true;
          node.ended = false;
          return Ok(true);
        }
        if let Some(buffer_rate) = buffer_rate {
          play.position = offset * buffer_rate;
        }
        if let Some(acquired) = acquired {
          *slot = Some(Arc::new(acquired));
        }
      }
      Kind::Constant { play, .. } | Kind::Oscillator { play, .. } => {
        if play.started {
          return Err(Fault::dom(
            "InvalidStateError",
            "The source has already been started",
          ));
        }
        arm_play(play, start_frame, start_lead, duration, rate);
      }
      _ => {
        return Err(Fault::type_(
          "The node is not an AudioScheduledSourceNode",
        ));
      }
    }
    node.ended = false;
    Ok(false)
  })?;
  if fire_ended_now {
    // `currentTime` is still the time of the `start()` call. A null buffer
    // finishes before its scheduled start.
    fire_ended(scope);
  }
  if realtime {
    CONTEXTS.with(|contexts| {
      if let Some(context) = contexts.borrow_mut().get_mut(&context_id) {
        context.clock_started = true;
      }
    });
    if running {
      schedule_pump(scope, context_id);
    }
  }
  Ok(())
}

fn arm_play(
  play: &mut Play,
  start_frame: u64,
  start_lead: f64,
  duration: Option<f64>,
  rate: f64,
) {
  play.started = true;
  play.start_frame = start_frame;
  play.start_lead = start_lead;
  play.duration = duration.map(|duration| duration * rate);
  play.played = 0.0;
}

pub fn source_stop(id: u64, when: f64) -> Result<(), Fault> {
  if when.is_sign_negative() {
    return Err(Fault::range("The time is negative"));
  }
  let context_id =
    context_of(id).ok_or_else(|| Fault::type_("Invalid AudioNode"))?;
  let stop_frame = CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let context = contexts
      .get(&context_id)
      .ok_or_else(|| Fault::type_("Invalid AudioContext"))?;
    Ok::<u64, Fault>(scheduled_frame(context, when))
  })?;
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    let play = play_mut(&mut node.kind).ok_or_else(|| {
      Fault::type_("The node is not an AudioScheduledSourceNode")
    })?;
    if !play.started || play.stop_frame.is_some() {
      return Err(Fault::dom(
        "InvalidStateError",
        "The source has not been started",
      ));
    }
    play.stop_frame = Some(stop_frame);
    Ok(())
  })
}

fn play_ref(kind: &Kind) -> Option<&Play> {
  match kind {
    Kind::Constant { play, .. }
    | Kind::Oscillator { play, .. }
    | Kind::Buffer { play, .. } => Some(play),
    _ => None,
  }
}

fn play_mut(kind: &mut Kind) -> Option<&mut Play> {
  match kind {
    Kind::Constant { play, .. }
    | Kind::Oscillator { play, .. }
    | Kind::Buffer { play, .. } => Some(play),
    _ => None,
  }
}

/// Context-frame position of `time`, snapping a near-integer.
///
/// `time` is often `frame / rate`. That round trip can miss an integer by a
/// few ulps, and those times are sample boundaries. A real fraction stays.
fn sample_frame(time: f64, rate: f64) -> f64 {
  let frame = time * rate;
  if !frame.is_finite() || frame <= 0.0 {
    return 0.0;
  }
  let rounded = frame.round();
  let tolerance = rounded.max(1.0) * (10.0 * f64::EPSILON);
  if (frame - rounded).abs() <= tolerance {
    rounded
  } else {
    frame
  }
}

fn ceil_frame(exact: f64) -> u64 {
  let frame = exact.ceil();
  if !frame.is_finite() || frame <= 0.0 {
    0
  } else if frame >= u64::MAX as f64 {
    u64::MAX
  } else {
    frame as u64
  }
}

/// A `currentTime` on the sample clock.
///
/// Realtime `currentTime` is elapsed wall time. The render head pauses while
/// the output ring is full, and that clock keeps moving. A `when` later than
/// `currentTime` stays on that clock, so slices scheduled across the pause
/// still meet. While the head is behind and `when` is at or before
/// `currentTime`, the time is measured from the rendered sample, so
/// `start(currentTime)` plays on the sample being rendered. Offline time is
/// already that position.
fn scheduled_frame(context: &ContextRecord, when: f64) -> u64 {
  scheduled_start(context, when).0
}

/// The first rendered sample at or after `when`, and the fractional wait
/// before it. A start that has already passed begins on the sample being
/// rendered, with no wait.
fn scheduled_start(context: &ContextRecord, when: f64) -> (u64, f64) {
  let rendered = if context.sample_rate == 0.0 {
    0.0
  } else {
    context.frame as f64 / context.sample_rate
  };
  let mapped = map_scheduled_when(
    context.realtime,
    when,
    context.clock.seconds(),
    rendered,
  );
  let exact = sample_frame(mapped, context.sample_rate);
  let natural = ceil_frame(exact);
  let frame = natural.max(context.frame);
  let lead = if frame == natural {
    (exact.ceil() - exact).max(0.0)
  } else {
    0.0
  };
  (frame, lead)
}

/// Maps `when` onto the render clock.
///
/// A later time keeps its `currentTime` value, so slices scheduled while the
/// head is paused keep the gap between them. A time at or before
/// `currentTime`, while the head is behind that clock, shifts by the same
/// lag so `start(currentTime)` lands on the sample being rendered.
fn map_scheduled_when(
  realtime: bool,
  when: f64,
  now: f64,
  rendered: f64,
) -> f64 {
  if realtime && rendered < now && when <= now {
    when - now + rendered
  } else {
    when
  }
}

pub fn set_source_buffer(
  scope: &mut v8::PinScope,
  id: u64,
  buffer: Option<u64>,
) -> Result<(), Fault> {
  let (started, assigned) = NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let Some(node) = nodes.get(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    match &node.kind {
      Kind::Buffer {
        play,
        buffer_assigned,
        ..
      } => Ok((play.started, *buffer_assigned)),
      _ => Err(Fault::type_("The node is not an AudioBufferSourceNode")),
    }
  })?;
  if buffer.is_some() && assigned {
    return Err(Fault::dom(
      "InvalidStateError",
      "The buffer has already been set",
    ));
  }
  // Playback acquires at `start()`. The first non-null assignment after
  // that, which is how a grain can be armed, replaces those samples.
  let acquired = if started {
    Some(Arc::new(match buffer {
      Some(buffer) => acquire_contents(scope, buffer).unwrap_or_default(),
      None => Vec::new(),
    }))
  } else {
    None
  };
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    // `start()` on a null buffer fires `ended` immediately and sets
    // `pending_ended`, which skips rendering. The buffer assigned after that
    // is the one that plays, so clear the skip. Leave `ended` set: the event
    // already ran at `start()`, and dispatching it again is after the
    // scheduled time.
    if buffer.is_some() && started {
      node.pending_ended = false;
    }
    if let Kind::Buffer {
      buffer: slot,
      buffer_assigned,
      play,
      acquired: stored,
      ..
    } = &mut node.kind
    {
      *slot = buffer;
      if buffer.is_some() {
        *buffer_assigned = true;
      }
      if let Some(acquired) = acquired {
        *stored = Some(acquired);
      } else {
        *stored = None;
        play.position = 0.0;
      }
      return Ok(());
    }
    Err(Fault::type_("The node is not an AudioBufferSourceNode"))
  })
}

pub fn remember_source_buffer(id: u64, object: Option<v8::Global<v8::Object>>) {
  SOURCE_BUFFERS.with(|buffers| {
    let mut buffers = buffers.borrow_mut();
    match object {
      Some(object) => {
        buffers.insert(id, object);
      }
      None => {
        buffers.remove(&id);
      }
    }
  });
}

pub fn source_buffer_object(id: u64) -> Option<v8::Global<v8::Object>> {
  SOURCE_BUFFERS.with(|buffers| buffers.borrow().get(&id).cloned())
}

pub fn set_loop(id: u64, looped: bool, start: Option<f64>, end: Option<f64>) {
  NODES.with(|nodes| {
    if let Some(node) = nodes.borrow_mut().get_mut(&id)
      && let Kind::Buffer {
        looped: slot,
        loop_start,
        loop_end,
        ..
      } = &mut node.kind
    {
      *slot = looped;
      if let Some(start) = start {
        *loop_start = start;
      }
      if let Some(end) = end {
        *loop_end = end;
      }
    }
  });
}

pub fn loop_state(id: u64) -> Option<(bool, f64, f64)> {
  NODES.with(|nodes| {
    nodes.borrow().get(&id).and_then(|node| match &node.kind {
      Kind::Buffer {
        looped,
        loop_start,
        loop_end,
        ..
      } => Some((*looped, *loop_start, *loop_end)),
      _ => None,
    })
  })
}

pub fn set_oscillator_type(id: u64, name: &str) -> Result<(), Fault> {
  let wave = match name {
    "sine" => Wave::Sine,
    "square" => Wave::Square,
    "sawtooth" => Wave::Sawtooth,
    "triangle" => Wave::Triangle,
    "custom" => {
      return Err(Fault::dom(
        "InvalidStateError",
        "A custom oscillator requires a PeriodicWave",
      ));
    }
    _ => return Err(Fault::type_("The oscillator type is invalid")),
  };
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if let Kind::Oscillator { wave: slot, .. } = &mut node.kind {
      *slot = wave;
      return Ok(());
    }
    Err(Fault::type_("The node is not an OscillatorNode"))
  })
}

pub fn oscillator_type(id: u64) -> Option<String> {
  NODES.with(|nodes| {
    nodes.borrow().get(&id).and_then(|node| match &node.kind {
      Kind::Oscillator { wave, .. } => Some(
        match wave {
          Wave::Sine => "sine",
          Wave::Square => "square",
          Wave::Sawtooth => "sawtooth",
          Wave::Triangle => "triangle",
          Wave::Periodic { .. } => "custom",
        }
        .to_string(),
      ),
      _ => None,
    })
  })
}

pub fn set_periodic_wave(node: u64, wave: u64) -> Result<(), Fault> {
  let (context, real, imag) = WAVES.with(|waves| {
    let waves = waves.borrow();
    let Some(wave) = waves.get(&wave) else {
      return Err(Fault::type_("The periodic wave is invalid"));
    };
    Ok((wave.context, wave.real.clone(), wave.imag.clone()))
  })?;
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(record) = nodes.get_mut(&node) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if record.context != context {
      return Err(Fault::dom(
        "InvalidAccessError",
        "The periodic wave belongs to a different context",
      ));
    }
    if let Kind::Oscillator { wave: slot, .. } = &mut record.kind {
      *slot = Wave::Periodic { real, imag };
      return Ok(());
    }
    Err(Fault::type_("The node is not an OscillatorNode"))
  })
}

fn rendered_seconds(context: &ContextRecord) -> f64 {
  frame_seconds(context.frame, context.sample_rate)
}

/// The time of `frame`. A script that multiplies it by the sample rate and
/// rounds down gets `frame` back, which the plain quotient does not always
/// give: it can multiply back to just under the frame.
fn frame_seconds(frame: u64, sample_rate: f64) -> f64 {
  let seconds = frame as f64 / sample_rate;
  if seconds * sample_rate < frame as f64 {
    seconds.next_up()
  } else {
    seconds
  }
}

pub fn suspend_realtime(
  scope: &mut v8::PinScope,
  id: u64,
) -> Result<(), Fault> {
  transition(scope, id, |context| {
    if !context.realtime {
      return Err(Fault::dom(
        "InvalidStateError",
        "OfflineAudioContext.suspend requires a time",
      ));
    }
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    context.state = RunState::Suspended;
    let rendered = rendered_seconds(context);
    context.clock.park(rendered);
    context.stats.park(Instant::now());
    context.generation = context.generation.wrapping_add(1);
    context.pump_queued = false;
    playback::pause(id);
    Ok(true)
  })
}

pub fn resume_realtime(scope: &mut v8::PinScope, id: u64) -> Result<(), Fault> {
  transition(scope, id, |context| {
    if !context.realtime {
      return Err(Fault::dom(
        "InvalidStateError",
        "The offline context is not rendering",
      ));
    }
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    context.state = RunState::Running;
    if context.clock_started && playback::is_open(id) {
      context.clock.start();
    }
    context.stats.start(Instant::now());
    playback::resume(id);
    Ok(true)
  })?;
  schedule_pump(scope, id);
  Ok(())
}

pub fn close_context(scope: &mut v8::PinScope, id: u64) -> Result<(), Fault> {
  let realtime = CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).map(|context| context.realtime)
  });
  let Some(realtime) = realtime else {
    return Err(Fault::type_("Invalid AudioContext"));
  };
  if !realtime {
    return close_offline(scope, id);
  }
  transition(scope, id, |context| {
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    context.state = RunState::Closed;
    let rendered = rendered_seconds(context);
    context.clock.park(rendered);
    let now = Instant::now();
    context.stats.park(now);
    context.stats.hold_underrun(playback::underrun_stats(id));
    context.generation = context.generation.wrapping_add(1);
    context.pump_queued = false;
    playback::stop(id);
    Ok(true)
  })
}

fn transition(
  scope: &mut v8::PinScope,
  id: u64,
  apply: impl FnOnce(&mut ContextRecord) -> Result<bool, Fault>,
) -> Result<(), Fault> {
  let changed = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    apply(context)
  })?;
  if changed {
    fire_state(scope, id);
  }
  Ok(())
}

fn fire_state(scope: &mut v8::PinScope, id: u64) {
  if let Some(object) = context_object(scope, id) {
    yuzuko_dom::dispatch_trusted_event(scope, object, "statechange");
  }
}

/// Frames one `startRendering` call commits.
///
/// A requested count rounds up to the render quantum, then trims to the
/// frames still inside a finite `length`. Omitting the count commits the
/// remaining length, or one quantum when `length` is null.
fn chunk_frames(
  requested: Option<u64>,
  quantum: u64,
  length: Option<u32>,
  committed: u64,
) -> Result<u64, Fault> {
  let quantum = quantum.max(1);
  if let Some(length) = length {
    let length = u64::from(length);
    if committed >= length {
      return Err(Fault::dom(
        "InvalidStateError",
        "The render length is already committed",
      ));
    }
    let remaining = length - committed;
    let frames = match requested {
      None => remaining,
      Some(count) => count
        .div_ceil(quantum)
        .saturating_mul(quantum)
        .min(remaining),
    };
    return Ok(frames);
  }
  Ok(match requested {
    None => quantum,
    Some(count) => count.div_ceil(quantum).saturating_mul(quantum),
  })
}

pub fn accept_offline_slice(
  scope: &mut v8::PinScope,
  id: u64,
  requested: Option<u64>,
  resolver: v8::Global<v8::PromiseResolver>,
) -> Result<(), Fault> {
  let mut slot = Some(resolver);
  let became_running = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    if context.realtime {
      return Err(Fault::type_("AudioContext has no startRendering"));
    }
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    let frames = chunk_frames(
      requested,
      u64::from(context.quantum),
      context.length,
      context.committed,
    )?;
    let Some(resolver) = slot.take() else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    let width = context.channels.max(1) as usize;
    context.committed = context.committed.saturating_add(frames);
    context.render_called = true;
    context.chunks.push_back(OfflineChunk {
      frames,
      filled: 0,
      channels: vec![vec![0.0; frames as usize]; width],
      resolver,
    });
    if context.state == RunState::Suspended && !context.suspended_render {
      context.state = RunState::Running;
      return Ok(true);
    }
    Ok(false)
  })?;
  if became_running {
    fire_state(scope, id);
  }
  schedule_offline_pump(id);
  Ok(())
}

pub fn resume_offline(scope: &mut v8::PinScope, id: u64) -> Result<(), Fault> {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    if context.realtime || !context.render_called {
      return Err(Fault::dom(
        "InvalidStateError",
        "The offline context is not suspended",
      ));
    }
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    if context.state != RunState::Suspended {
      return Err(Fault::dom(
        "InvalidStateError",
        "The offline context is not suspended",
      ));
    }
    context.state = RunState::Running;
    context.suspended_render = false;
    Ok(())
  })?;
  fire_state(scope, id);
  schedule_offline_pump(id);
  Ok(())
}

fn close_offline(scope: &mut v8::PinScope, id: u64) -> Result<(), Fault> {
  let (chunks, suspends) = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    context.state = RunState::Closed;
    context.generation = context.generation.wrapping_add(1);
    context.offline_pump = false;
    context.suspended_render = false;
    Ok((
      context.chunks.drain(..).collect::<Vec<_>>(),
      std::mem::take(&mut context.suspends),
    ))
  })?;
  fire_state(scope, id);
  for chunk in chunks {
    let resolver = v8::Local::new(scope, chunk.resolver);
    Fault::dom("AbortError", "The offline context was closed")
      .reject(scope, resolver);
  }
  for point in suspends {
    let resolver = v8::Local::new(scope, point.resolver);
    Fault::dom("InvalidStateError", "The context is closed")
      .reject(scope, resolver);
  }
  Ok(())
}

pub fn suspend_frame(id: u64, time: f64) -> Result<u64, Fault> {
  if !time.is_finite() || time.is_sign_negative() {
    return Err(Fault::dom(
      "InvalidStateError",
      "The suspend time is invalid",
    ));
  }
  CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let Some(context) = contexts.get(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    if context.realtime {
      return Err(Fault::dom(
        "InvalidStateError",
        "AudioContext.suspend does not take a time",
      ));
    }
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    let quantum = u64::from(context.quantum.max(1));
    let raw = (time * context.sample_rate).round();
    let raw = if raw <= 0.0 { 0 } else { raw as u64 };
    let frame = raw.div_ceil(quantum) * quantum;
    if frame < context.frame {
      return Err(Fault::dom(
        "InvalidStateError",
        "The suspend time is in the past",
      ));
    }
    if let Some(length) = context.length {
      let completion =
        quantum * u64::from(length.div_ceil(context.quantum.max(1)));
      if frame > completion {
        return Err(Fault::dom(
          "InvalidStateError",
          "The suspend time is past the render length",
        ));
      }
    }
    Ok(frame)
  })
}

pub fn push_suspend(
  id: u64,
  frame: u64,
  resolver: v8::Global<v8::PromiseResolver>,
) {
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id) {
      context.suspends.push(SuspendPoint { frame, resolver });
      context.suspends.sort_by_key(|point| point.frame);
    }
  });
}

enum OfflineStep {
  Idle,
  Finish,
  Suspend,
  Render { quantum: u32, frame: u64, need: u64 },
}

fn schedule_offline_pump(id: u64) {
  let generation = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let context = contexts.get_mut(&id)?;
    if context.state != RunState::Running
      || context.chunks.is_empty()
      || context.offline_pump
      || DRIVING.with(|driving| driving.get()) == id
    {
      return None;
    }
    context.offline_pump = true;
    Some(context.generation)
  });
  let Some(generation) = generation else {
    return;
  };
  yuzuko_core::enqueue(move |scope| pump_offline(scope, id, generation));
}

fn offline_current(id: u64, generation: u64) -> bool {
  CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).is_some_and(|context| {
      context.generation == generation && context.state == RunState::Running
    })
  })
}

fn next_offline_step(id: u64) -> OfflineStep {
  CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let Some(context) = contexts.get(&id) else {
      return OfflineStep::Idle;
    };
    let Some(chunk) = context.chunks.front() else {
      return OfflineStep::Idle;
    };
    if chunk.filled >= chunk.frames {
      return OfflineStep::Finish;
    }
    let due = context
      .suspends
      .first()
      .is_some_and(|point| point.frame <= context.frame);
    if due {
      return OfflineStep::Suspend;
    }
    let quantum = context.quantum.max(1);
    let need = (chunk.frames - chunk.filled).min(u64::from(quantum));
    OfflineStep::Render {
      quantum,
      frame: context.frame,
      need,
    }
  })
}

fn pump_offline(scope: &mut v8::PinScope, id: u64, generation: u64) {
  if !offline_current(id, generation) {
    return;
  }
  if DRIVING.with(|driving| driving.get()) == id {
    return;
  }
  DRIVING.with(|driving| driving.set(id));
  let started = Instant::now();
  // A long render takes several tasks, so the event loop keeps running.
  loop {
    if !offline_current(id, generation) {
      break;
    }
    match next_offline_step(id) {
      OfflineStep::Idle => break,
      OfflineStep::Suspend => {
        suspend_now(scope, id);
        break;
      }
      OfflineStep::Finish => finish_offline_chunk(scope, id),
      OfflineStep::Render {
        quantum,
        frame,
        need,
      } => {
        let block = render_destination(scope, id, frame, quantum as usize);
        if !offline_current(id, generation) {
          break;
        }
        store_offline_quantum(id, quantum, need, block);
        publish_worklet_time(scope, id);
        // `onended` stays a task. Audit calls `test()` from that handler,
        // and that throws while a test step is active.
        queue_ended();
        if started.elapsed() >= OFFLINE_SLICE {
          break;
        }
      }
    }
  }
  DRIVING.with(|driving| driving.set(0));
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id)
      && context.generation == generation
    {
      context.offline_pump = false;
    }
  });
  schedule_offline_pump(id);
}

fn store_offline_quantum(
  id: u64,
  quantum: u32,
  need: u64,
  block: Vec<Vec<f32>>,
) {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return;
    };
    if context.state != RunState::Running {
      return;
    }
    let Some(chunk) = context.chunks.front_mut() else {
      return;
    };
    let filled = chunk.filled as usize;
    let count = need as usize;
    for (index, channel) in block.iter().enumerate() {
      let Some(stored) = chunk.channels.get_mut(index) else {
        continue;
      };
      let end = (filled + count).min(stored.len());
      let copy = end - filled;
      if copy > 0 && channel.len() >= copy {
        stored[filled..end].copy_from_slice(&channel[..copy]);
      }
    }
    chunk.filled = chunk.filled.saturating_add(need);
    context.rendered = context.rendered.saturating_add(need);
    context.frame = context.frame.saturating_add(u64::from(quantum));
  });
}

fn finish_offline_chunk(scope: &mut v8::PinScope, id: u64) {
  let Some((rate, channels, resolver, complete)) = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let context = contexts.get_mut(&id)?;
    let chunk = context.chunks.pop_front()?;
    Some((
      context.sample_rate,
      chunk.channels,
      chunk.resolver,
      context.length.is_some(),
    ))
  }) else {
    return;
  };
  let buffer = alloc();
  insert_buffer(buffer, rate, channels);
  crate::classes::settle_offline_chunk(scope, id, buffer, resolver, complete);
  let close = CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).is_some_and(|context| {
      context.state != RunState::Closed
        && context.chunks.is_empty()
        && context
          .length
          .is_some_and(|length| context.rendered >= u64::from(length))
    })
  });
  if close {
    CONTEXTS.with(|contexts| {
      if let Some(context) = contexts.borrow_mut().get_mut(&id)
        && context.state != RunState::Closed
      {
        context.state = RunState::Closed;
      }
    });
    fire_state(scope, id);
  }
}

fn suspend_now(scope: &mut v8::PinScope, id: u64) {
  let resolver = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let context = contexts.get_mut(&id)?;
    context.state = RunState::Suspended;
    context.suspended_render = true;
    if context.suspends.is_empty() {
      None
    } else {
      Some(context.suspends.remove(0).resolver)
    }
  });
  publish_worklet_time(scope, id);
  fire_state(scope, id);
  if let Some(resolver) = resolver {
    let resolver = v8::Local::new(scope, resolver);
    let value: v8::Local<v8::Value> = v8::undefined(scope).into();
    resolver.resolve(scope, value);
  }
}

/// Realtime contexts that are still running.
///
/// Each entry is the id, the module-map generation that constructed it, and
/// the script URL that constructed it.
pub fn open_realtime() -> Vec<(u64, u64, Option<String>)> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .iter()
      .filter(|(_, context)| {
        context.realtime && context.state != RunState::Closed
      })
      .map(|(id, context)| {
        (*id, context.graph_generation, context.owner.clone())
      })
      .collect()
  })
}

pub fn context_ids() -> Vec<u64> {
  CONTEXTS.with(|contexts| contexts.borrow().keys().copied().collect())
}

/// Refills a playing context after a hot reload cleared host timers and jobs.
///
/// The output stream stays open. `pump_queued` is stale because those jobs
/// were dropped, so this renders on the current stack and arms the next
/// quantum before the new graph runs.
pub fn resume_after_reload(scope: &mut v8::PinScope) {
  let ids: Vec<u64> = CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .iter()
      .filter(|(_, context)| {
        context.realtime
          && context.state == RunState::Running
          && context.clock_started
      })
      .map(|(id, _)| *id)
      .collect()
  });
  for id in ids {
    playback::disarm(id);
    let generation = CONTEXTS.with(|contexts| {
      let mut contexts = contexts.borrow_mut();
      let context = contexts.get_mut(&id)?;
      if context.state != RunState::Running || !context.clock_started {
        return None;
      }
      context.pump_queued = true;
      Some(context.generation)
    });
    if let Some(generation) = generation {
      pump(scope, id, generation);
    }
  }
}

/// Stops realtime rendering while `quiet`, and continues it afterwards.
/// `yuzuko test` uses this so that a running context does not keep a finished
/// test waiting.
pub fn set_quiet(scope: &mut v8::PinScope, quiet: bool) {
  if QUIET.replace(quiet) == quiet {
    return;
  }
  let ids: Vec<u64> = CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .iter()
      .filter(|(_, context)| context.realtime)
      .map(|(id, _)| *id)
      .collect()
  });
  for id in ids {
    // Drops the timer and the device listen.
    playback::disarm(id);
    CONTEXTS.with(|contexts| {
      if let Some(context) = contexts.borrow_mut().get_mut(&id) {
        context.pump_queued = false;
      }
    });
    if !quiet {
      schedule_pump(scope, id);
    }
  }
}

fn schedule_pump(scope: &mut v8::PinScope, id: u64) {
  let generation = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let context = contexts.get_mut(&id)?;
    if !context.realtime
      || context.state != RunState::Running
      || !context.clock_started
      || context.pump_queued
      || QUIET.get()
    {
      return None;
    }
    context.pump_queued = true;
    Some(context.generation)
  });
  let Some(generation) = generation else {
    return;
  };
  // The current stack may still be assigning `onmessage`. Render on a task.
  let _ = scope;
  yuzuko_core::enqueue(move |scope| pump(scope, id, generation));
}

fn playback_active(id: u64, generation: u64) -> bool {
  CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).is_some_and(|context| {
      context.generation == generation
        && context.clock_started
        && context.realtime
        && context.state == RunState::Running
    })
  })
}

fn release_pump(id: u64, generation: u64) {
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id)
      && context.generation == generation
    {
      context.pump_queued = false;
    }
  });
}

fn pump(scope: &mut v8::PinScope, id: u64, generation: u64) {
  if QUIET.get() {
    release_pump(id, generation);
    return;
  }
  playback::report_underruns();
  // A single quantum is about 3 ms of audio. Filling the ring one job at a
  // time, with the REPL asleep between jobs, plays that slice and then
  // silence. Stay in this turn until the ring is full, and yield after a
  // short budget so a heavy graph does not freeze the editor.
  let started = std::time::Instant::now();
  loop {
    if !pump_quantum(scope, id, generation, started) {
      return;
    }
  }
}

/// Renders one quantum. `true` when another quantum should follow immediately.
fn pump_quantum(
  scope: &mut v8::PinScope,
  id: u64,
  generation: u64,
  started: std::time::Instant,
) -> bool {
  let Some((quantum, frame, rate, sink)) = CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let context = contexts.get(&id)?;
    if !playback_matches(context, generation) {
      return None;
    }
    Some((
      context.quantum,
      context.frame,
      context.sample_rate,
      context.sink.device_name().map(str::to_string),
    ))
  }) else {
    release_pump(id, generation);
    return false;
  };
  if !playback::ensure(id, rate, quantum, sink.as_deref()) {
    playback::await_open(id, generation, || {
      yuzuko_core::listen(move |scope| pump(scope, id, generation))
    });
    return false;
  }
  // `currentTime` starts here, once the output is open. A clock that ran
  // while the device was opening would stay ahead of the audio.
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id) {
      context.clock.start();
    }
  });
  let block = render_destination(scope, id, frame, quantum as usize);
  if !playback_active(id, generation) {
    release_pump(id, generation);
    return false;
  }
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id)
      && context.generation == generation
    {
      context.frame = frame.saturating_add(u64::from(quantum));
    }
  });
  publish_worklet_time(scope, id);
  queue_ended();
  if !playback_active(id, generation) {
    release_pump(id, generation);
    return false;
  }
  // A stop in a callback removed the device. The next turn opens it again.
  playback::ensure(id, rate, quantum, sink.as_deref());
  let pace = playback::submit(id, &block, quantum as usize, rate);
  if !playback_active(id, generation) {
    release_pump(id, generation);
    return false;
  }
  match pace {
    Pace::Starved => {
      if started.elapsed() < Duration::from_millis(8) {
        return true;
      }
      // The device is about to play silence. Run the next slice before a
      // decoder job. A due frame still runs first, in the event loop.
      yuzuko_core::enqueue_preferred(move |scope| pump(scope, id, generation));
      false
    }
    Pace::Immediate => {
      if started.elapsed() < Duration::from_millis(8) {
        return true;
      }
      yuzuko_core::enqueue(move |scope| pump(scope, id, generation));
      false
    }
    Pace::Wait => {
      let listen =
        yuzuko_core::listen(move |scope| pump(scope, id, generation));
      playback::arm_listen(id, listen);
      false
    }
    Pace::Timer => {
      let seconds = f64::from(quantum) / rate;
      let timer = yuzuko_core::schedule_host(
        Duration::from_secs_f64(seconds),
        move |scope| pump(scope, id, generation),
      );
      playback::arm_timer(id, timer);
      false
    }
  }
}

fn playback_matches(context: &ContextRecord, generation: u64) -> bool {
  context.generation == generation
    && context.clock_started
    && context.realtime
    && context.state == RunState::Running
    && context.quantum > 0
    && context.sample_rate.is_finite()
    && context.sample_rate > 0.0
}

type Block = Vec<Vec<f32>>;
type RenderCache = HashMap<u64, Vec<Block>>;

fn render_destination(
  scope: &mut v8::PinScope,
  context_id: u64,
  origin: u64,
  quantum: usize,
) -> Vec<Vec<f32>> {
  let destination = CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&context_id)
      .map(|context| context.destination)
  });
  let Some(destination) = destination else {
    return Vec::new();
  };
  MUTED.with(|muted| muted.borrow_mut().clear());
  let mut cache = RenderCache::new();
  let mut stack = Vec::new();
  let mut ended = Vec::new();
  let output = pull(
    scope,
    destination,
    origin,
    quantum,
    &mut cache,
    &mut stack,
    &mut ended,
  );
  let extra = NODES.with(|nodes| {
    nodes
      .borrow()
      .iter()
      .filter_map(|(id, node)| {
        // A source that has finished stays in the graph until script drops
        // it. Pulling it again samples its params and walks every connection.
        // `ended` alone is not that: a null-buffer `start()` has already
        // dispatched the event, and the buffer assigned afterwards still plays.
        if node.context == context_id
          && !node.pending_ended
          && !cache.contains_key(id)
        {
          Some(*id)
        } else {
          None
        }
      })
      .collect::<Vec<_>>()
  });
  for id in extra {
    if cache.contains_key(&id) {
      continue;
    }
    let _ = pull(
      scope, id, origin, quantum, &mut cache, &mut stack, &mut ended,
    );
  }
  output
}

fn pull(
  scope: &mut v8::PinScope,
  id: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  pull_output(scope, id, 0, origin, quantum, cache, stack, ended)
}

#[allow(clippy::too_many_arguments)]
fn pull_output(
  scope: &mut v8::PinScope,
  id: u64,
  output: u32,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  if let Some(hit) = cache.get(&id) {
    return cached_output(hit, output, quantum);
  }
  if stack.contains(&id) {
    let repeats = stack.iter().filter(|found| **found == id).count();
    if !cycle_has_delay(stack, id) {
      mute_cycle(stack, id);
      return silent_block(quantum);
    }
    // One re-entry lets a DelayNode pull the upstream node. That pull sees
    // the delay's cached past output. A second re-entry is silence.
    if repeats > 1 {
      return silent_block(quantum);
    }
  }
  stack.push(id);
  let kind =
    NODES.with(|nodes| nodes.borrow().get(&id).map(|node| node.kind.clone()));
  let Some(kind) = kind else {
    stack.pop();
    return silent_block(quantum);
  };
  let outputs = match kind {
    Kind::Destination => one(mix_inputs(
      scope, id, 0, origin, quantum, cache, stack, ended,
    )),
    Kind::Gain { param } => {
      let mut mixed =
        mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
      let gain =
        param_block(scope, param, origin, quantum, cache, stack, ended);
      for channel in &mut mixed {
        for (sample, value) in channel.iter_mut().zip(&gain) {
          *sample *= *value as f32;
        }
      }
      one(mixed)
    }
    Kind::Constant { offset, play } => {
      let curve =
        param_block(scope, offset, origin, quantum, cache, stack, ended);
      let (block, play, stop) = render_constant(play, &curve, origin, quantum);
      write_play(id, play);
      if stop {
        mark_pending(id);
        ended.push(id);
      }
      one(block)
    }
    Kind::Oscillator {
      frequency,
      detune,
      wave,
      play,
    } => {
      let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
      let frequency =
        param_block(scope, frequency, origin, quantum, cache, stack, ended);
      let detune =
        param_block(scope, detune, origin, quantum, cache, stack, ended);
      let (block, play, stop) = render_oscillator(
        play, &wave, &frequency, &detune, rate, origin, quantum,
      );
      write_play(id, play);
      if stop {
        mark_pending(id);
        ended.push(id);
      }
      one(block)
    }
    Kind::Buffer {
      buffer,
      acquired,
      rate,
      detune,
      play,
      looped,
      loop_start,
      loop_end,
      ..
    } => {
      // `playbackRate` and `detune` are sampled per frame, and finding the
      // nodes connected to those params walks the whole graph. A source that
      // is waiting or has already ended still sits in the graph. Paying that
      // cost for every slice that ever started makes the graph slower than
      // the device, so later slices never end.
      let starts_later = !play.started
        || origin.saturating_add(quantum as u64) <= play.start_frame;
      let stop_now = duration_done(&play)
        || play.stop_frame.is_some_and(|stop| origin >= stop);
      // `pending_ended` skips the source. `ended` means the event was already
      // dispatched: a null-buffer `start()` sets both, and assigning the
      // buffer clears only the skip so that buffer still plays once.
      let finished = NODES.with(|nodes| {
        nodes
          .borrow()
          .get(&id)
          .is_some_and(|node| node.pending_ended)
      });
      if finished || starts_later || stop_now {
        if stop_now && !finished {
          mark_pending(id);
          ended.push(id);
        }
        one(inactive_block())
      } else {
        let context_rate =
          context_of(id).and_then(context_rate).unwrap_or(48000.0);
        let rate =
          param_block(scope, rate, origin, quantum, cache, stack, ended);
        let detune =
          param_block(scope, detune, origin, quantum, cache, stack, ended);
        let owned = match &acquired {
          None => buffer.and_then(|buffer| read_buffer(scope, buffer)),
          Some(_) => None,
        };
        let pcm = match &acquired {
          Some(channels) if !channels.is_empty() => {
            let buffer_rate = buffer
              .and_then(|buffer| buffer_view(buffer).map(|view| view.rate))
              .unwrap_or(0.0);
            Some((buffer_rate, channels.as_slice()))
          }
          _ => owned
            .as_ref()
            .map(|(rate, channels)| (*rate, channels.as_slice())),
        };
        let (block, play, stop) = render_buffer_source(
          play,
          pcm,
          &rate,
          &detune,
          context_rate,
          looped,
          loop_start,
          loop_end,
          origin,
          quantum,
        );
        write_play(id, play);
        if stop {
          mark_pending(id);
          ended.push(id);
        }
        one(block)
      }
    }
    Kind::Worklet {
      instance,
      params,
      output_channels,
      output_explicit,
      source_active,
      failed,
      script,
    } => {
      let run = instance.is_some()
        && !failed
        && (source_active || inputs_active(id, origin, quantum));
      if let (true, Some(instance)) = (run, instance.as_ref()) {
        render_worklet(
          scope,
          id,
          instance,
          &params,
          &output_channels,
          output_explicit,
          &script,
          origin,
          quantum,
          cache,
          stack,
          ended,
        )
      } else {
        silent_buses(&output_channels, quantum)
      }
    }
    Kind::Delay { delay, frames } => one(render_delay(
      scope, id, delay, frames, origin, quantum, cache, stack, ended,
    )),
    Kind::Biquad {
      filter,
      frequency,
      detune,
      q,
      gain,
    } => one(render_biquad(
      scope, id, filter, frequency, detune, q, gain, origin, quantum, cache,
      stack, ended,
    )),
    Kind::Iir {
      feedforward,
      feedback,
    } => one(render_iir(
      scope,
      id,
      &feedforward,
      &feedback,
      origin,
      quantum,
      cache,
      stack,
      ended,
    )),
    Kind::WaveShaper { oversample } => one(render_waveshaper(
      scope, id, oversample, origin, quantum, cache, stack, ended,
    )),
    Kind::Panner {
      position,
      orientation,
      distance,
      ref_distance,
      max_distance,
      rolloff,
      cone_inner,
      cone_outer,
      cone_gain,
      model,
    } => one(render_panner(
      scope,
      id,
      position,
      orientation,
      distance,
      ref_distance,
      max_distance,
      rolloff,
      cone_inner,
      cone_outer,
      cone_gain,
      model,
      origin,
      quantum,
      cache,
      stack,
      ended,
    )),
    Kind::StereoPanner { pan } => one(render_stereo_panner(
      scope, id, pan, origin, quantum, cache, stack, ended,
    )),
    Kind::Convolver { .. } => one(render_convolver(
      scope, id, origin, quantum, cache, stack, ended,
    )),
    Kind::Dynamics {
      threshold,
      knee,
      ratio,
      attack,
      release,
      makeup,
      automatic,
    } => one(render_dynamics(
      scope, id, threshold, knee, ratio, attack, release, makeup, automatic,
      origin, quantum, cache, stack, ended,
    )),
    Kind::Analyser {
      fft_size,
      smoothing,
      ..
    } => one(render_analyser(
      scope, id, fft_size, smoothing, origin, quantum, cache, stack, ended,
    )),
    Kind::Merger => one(render_merger(
      scope, id, origin, quantum, cache, stack, ended,
    )),
    Kind::Splitter => {
      render_splitter(scope, id, origin, quantum, cache, stack, ended)
    }
    Kind::StreamOut { track } => {
      let mixed =
        mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
      let rate = context_of(id).and_then(context_rate).unwrap_or(48_000.0);
      let block = if node_muted(id) {
        vec![vec![0.0; quantum]; mixed.len().max(1)]
      } else {
        mixed
      };
      track.write(rate, &block);
      Vec::new()
    }
    Kind::StreamIn { reader } => {
      let rate = context_of(id).and_then(context_rate).unwrap_or(48_000.0);
      one(reader.read(rate, quantum))
    }
  };
  stack.pop();
  let outputs = if node_muted(id) {
    one(silent_block(quantum))
  } else {
    outputs
  };
  let block = cached_output(&outputs, output, quantum);
  cache.insert(id, outputs);
  block
}

fn one(block: Block) -> Vec<Block> {
  vec![block]
}

fn silent_block(quantum: usize) -> Block {
  vec![vec![0.0; quantum]]
}

/// No channel is published when the node is not actively processing.
/// `mix_inputs` turns that into one silent channel. An `AudioWorklet`
/// input keeps the empty array.
fn inactive_block() -> Block {
  Vec::new()
}

fn cached_output(outputs: &[Block], output: u32, quantum: usize) -> Block {
  outputs
    .get(output as usize)
    .cloned()
    .unwrap_or_else(|| silent_block(quantum))
}

fn write_play(id: u64, play: Play) {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return;
    };
    let Some(slot) = play_mut(&mut node.kind) else {
      return;
    };
    *slot = play;
  });
}

fn param_block(
  scope: &mut v8::PinScope,
  id: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Vec<f64> {
  if quantum == 0 {
    return Vec::new();
  }
  let (a_rate, min, max, default, intrinsic) =
    timeline_samples(id, origin, quantum);
  let sources = param_sources(id);
  let mut audio = vec![0.0; quantum];
  for (source, output) in sources {
    let block =
      pull_output(scope, source, output, origin, quantum, cache, stack, ended);
    for channel in block {
      for (slot, sample) in audio.iter_mut().zip(channel) {
        *slot += f64::from(sample);
      }
    }
  }
  if !a_rate {
    let value = apply_param(intrinsic[0], audio[0], default, min, max);
    return vec![value; quantum];
  }
  for index in 0..quantum {
    audio[index] =
      apply_param(intrinsic[index], audio[index], default, min, max);
  }
  audio
}

fn timeline_samples(
  id: u64,
  origin: u64,
  quantum: usize,
) -> (bool, f64, f64, f64, Vec<f64>) {
  PARAMS.with(|params| {
    let params = params.borrow();
    let Some(param) = params.get(&id) else {
      return (
        true,
        f32::MIN as f64,
        f32::MAX as f64,
        0.0,
        vec![0.0; quantum],
      );
    };
    let rate = context_rate(param.context).unwrap_or(48000.0);
    let mut curve = Vec::with_capacity(quantum);
    for index in 0..quantum {
      let time = if rate == 0.0 {
        0.0
      } else {
        (origin + index as u64) as f64 / rate
      };
      curve.push(rendered_value(param.value, &param.events, time));
    }
    (param.a_rate, param.min, param.max, param.default, curve)
  })
}

fn param_sources(param: u64) -> Vec<(u64, u32)> {
  NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let mut sources = Vec::new();
    for (id, node) in nodes.iter() {
      for connection in &node.connections {
        if matches!(connection.target, ConnTarget::Param(found) if found == param)
        {
          sources.push((*id, connection.output));
        }
      }
    }
    sources
  })
}

#[allow(clippy::too_many_arguments)]
fn mix_inputs(
  scope: &mut v8::PinScope,
  id: u64,
  input: u32,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Vec<Vec<f32>> {
  let (mode, count, interpretation) = NODES
    .with(|nodes| {
      nodes
        .borrow()
        .get(&id)
        .map(|node| (node.mode, node.channel_count, node.interpretation))
    })
    .unwrap_or((ChannelMode::Max, 1, Interpretation::Speakers));
  let sources = incoming(id, input);
  if sources.is_empty() {
    let channels = match mode {
      ChannelMode::Explicit => count as usize,
      _ => 1,
    };
    return vec![vec![0.0; quantum]; channels.max(1)];
  }
  let mut blocks = Vec::new();
  for (source, output) in sources {
    blocks.push(pull_output(
      scope, source, output, origin, quantum, cache, stack, ended,
    ));
  }
  let computed = computed_channels(mode, count, &blocks);
  let mut mixed = vec![vec![0.0; quantum]; computed];
  for block in blocks {
    let fitted =
      mix_to_channel_count(&block, computed, interpretation, quantum);
    for (dest, source) in mixed.iter_mut().zip(fitted) {
      for (sample, value) in dest.iter_mut().zip(source) {
        *sample += value;
      }
    }
  }
  mixed
}

fn computed_channels(
  mode: ChannelMode,
  count: u32,
  blocks: &[Vec<Vec<f32>>],
) -> usize {
  let max_in = blocks
    .iter()
    .map(|block| block.len())
    .max()
    .unwrap_or(1)
    .max(1);
  match mode {
    ChannelMode::Explicit => count.max(1) as usize,
    ChannelMode::Max => max_in,
    ChannelMode::ClampedMax => max_in.min(count.max(1) as usize).max(1),
  }
}

fn mix_to_channel_count(
  input: &[Vec<f32>],
  count: usize,
  interpretation: Interpretation,
  quantum: usize,
) -> Vec<Vec<f32>> {
  let mut output = vec![vec![0.0; quantum]; count];
  if input.is_empty() || count == 0 {
    return output;
  }
  if input.len() == count {
    for (dest, source) in output.iter_mut().zip(input) {
      let n = quantum.min(source.len());
      dest[..n].copy_from_slice(&source[..n]);
    }
    return output;
  }
  if interpretation == Interpretation::Speakers
    && process::mix_speakers(input, &mut output, quantum)
  {
    return output;
  }
  for (dest, source) in output.iter_mut().zip(input) {
    let n = quantum.min(source.len());
    dest[..n].copy_from_slice(&source[..n]);
  }
  output
}

fn incoming(dest: u64, input: u32) -> Vec<(u64, u32)> {
  NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let mut sources = Vec::new();
    for (id, node) in nodes.iter() {
      for connection in &node.connections {
        if let ConnTarget::Node {
          id: target,
          input: slot,
        } = connection.target
          && target == dest
          && slot == input
        {
          sources.push((*id, connection.output));
        }
      }
    }
    sources
  })
}

fn render_constant(
  mut play: Play,
  offset: &[f64],
  origin: u64,
  quantum: usize,
) -> (Vec<Vec<f32>>, Play, bool) {
  let mut channel = vec![0.0; quantum];
  let mut stop = false;
  let mut active = false;
  for (index, sample) in channel.iter_mut().enumerate() {
    let frame = origin + index as u64;
    if playing(&play, frame) {
      *sample = offset.get(index).copied().unwrap_or(0.0) as f32;
      play.played += 1.0;
      active = true;
    } else if stopped(&play, frame) {
      stop = true;
    }
  }
  if !active {
    return (inactive_block(), play, stop);
  }
  (vec![channel], play, stop)
}

fn render_oscillator(
  mut play: Play,
  wave: &Wave,
  frequency: &[f64],
  detune: &[f64],
  rate: f64,
  origin: u64,
  quantum: usize,
) -> (Vec<Vec<f32>>, Play, bool) {
  let mut channel = vec![0.0; quantum];
  let mut stop = false;
  let mut active = false;
  let limit = nyquist(rate);
  for (index, sample) in channel.iter_mut().enumerate() {
    let frame = origin + index as u64;
    if !playing(&play, frame) {
      if stopped(&play, frame) {
        stop = true;
      }
      continue;
    }
    active = true;
    let freq = frequency.get(index).copied().unwrap_or(0.0);
    let cents = detune.get(index).copied().unwrap_or(0.0);
    let computed = freq * 2f64.powf(cents / 1200.0);
    *sample = if !computed.is_finite() || computed.abs() >= limit {
      0.0
    } else {
      wave_sample(wave, computed, rate, frame)
    };
    play.played += 1.0;
  }
  if !active {
    return (inactive_block(), play, stop);
  }
  (vec![channel], play, stop)
}

fn wave_sample(wave: &Wave, frequency: f64, rate: f64, frame: u64) -> f32 {
  let theta = std::f64::consts::TAU * frequency / rate * frame as f64;
  match wave {
    Wave::Sine => theta.sin() as f32,
    Wave::Square => {
      let cycle = theta.rem_euclid(std::f64::consts::TAU);
      if cycle < std::f64::consts::PI {
        1.0
      } else {
        -1.0
      }
    }
    Wave::Sawtooth => {
      let phase = (frequency * frame as f64 / rate).rem_euclid(1.0);
      (2.0 * phase - 1.0) as f32
    }
    Wave::Triangle => {
      let phase = (frequency * frame as f64 / rate).rem_euclid(1.0);
      if phase < 0.5 {
        (-1.0 + 4.0 * phase) as f32
      } else {
        (3.0 - 4.0 * phase) as f32
      }
    }
    Wave::Periodic { real, imag } => {
      let mut sample = 0.0f64;
      let harmonics = real.len().max(imag.len());
      for harmonic in 1..harmonics {
        let angle = theta * harmonic as f64;
        let real = real.get(harmonic).copied().unwrap_or(0.0) as f64;
        let imag = imag.get(harmonic).copied().unwrap_or(0.0) as f64;
        sample += real * angle.cos() + imag * angle.sin();
      }
      sample as f32
    }
  }
}

#[allow(clippy::too_many_arguments)]
fn render_buffer_source(
  mut play: Play,
  pcm: Option<(f64, &[Vec<f32>])>,
  rate_curve: &[f64],
  detune_curve: &[f64],
  context_rate: f64,
  looped: bool,
  loop_start: f64,
  loop_end: f64,
  origin: u64,
  quantum: usize,
) -> (Vec<Vec<f32>>, Play, bool) {
  // A source that is waiting or already finished still sits in the graph.
  // The sample loop is a pow per frame, so skip a quantum that cannot play.
  let starts_later =
    !play.started || origin.saturating_add(quantum as u64) <= play.start_frame;
  if starts_later {
    return (inactive_block(), play, false);
  }
  if duration_done(&play) || play.stop_frame.is_some_and(|stop| origin >= stop)
  {
    return (inactive_block(), play, true);
  }
  let Some((buffer_rate, channels)) = pcm else {
    return (inactive_block(), play, false);
  };
  if channels.is_empty() {
    return (inactive_block(), play, false);
  }
  let mut output = vec![vec![0.0; quantum]; channels.len()];
  let length = channels[0].len() as f64;
  let mut stop = false;
  let mut active = false;
  for index in 0..quantum {
    let playback = rate_curve.get(index).copied().unwrap_or(1.0);
    let cents = detune_curve.get(index).copied().unwrap_or(0.0);
    let speed = playback * 2f64.powf(cents / 1200.0);
    let step = if context_rate == 0.0 {
      0.0
    } else {
      speed * buffer_rate / context_rate
    };
    let frame = origin + index as u64;
    if !playing(&play, frame) {
      if stopped(&play, frame) || duration_done(&play) {
        stop = true;
      }
      continue;
    }
    if !play.cued {
      cue_playhead(
        &mut play,
        speed,
        looped,
        loop_start,
        loop_end,
        buffer_rate,
        length,
      );
      apply_start_lead(&mut play, speed, buffer_rate, context_rate);
    }
    // The fractional wait counts toward `duration` before this sample.
    if duration_done(&play) {
      stop = true;
      continue;
    }
    let (region_start, region_end) = if looped {
      loop_bounds(loop_start, loop_end, buffer_rate, length)
    } else {
      play.entered_loop = false;
      (0.0, length)
    };
    if looped {
      enter_loop(&mut play, region_start, region_end);
    }
    let outside = play.position < 0.0 || play.position >= length;
    if !looped && outside && (speed >= 0.0 || play.position < 0.0) {
      stop = true;
      continue;
    }
    active = true;
    if !outside {
      for (channel, data) in output.iter_mut().zip(channels.iter()) {
        channel[index] = interpolate(
          data,
          play.position,
          play.entered_loop.then_some((region_start, region_end)),
        );
      }
    }
    play.position += step;
    // `duration` is context frames of buffer content. The computed playback
    // rate, including detune, advances that budget.
    if speed.is_finite() {
      play.played += speed;
    }
    if duration_done(&play) {
      stop = true;
    }
  }
  if !active {
    return (inactive_block(), play, stop);
  }
  (output, play, stop)
}

fn cue_playhead(
  play: &mut Play,
  speed: f64,
  looped: bool,
  loop_start: f64,
  loop_end: f64,
  buffer_rate: f64,
  frames: f64,
) {
  play.position = play.position.clamp(0.0, frames);
  if looped {
    let (start, end) = loop_bounds(loop_start, loop_end, buffer_rate, frames);
    if speed >= 0.0 && play.position >= end {
      play.position = end;
    } else if speed < 0.0 && play.position < start {
      play.position = start;
    }
  }
  play.loop_origin = play.position;
  play.cued = true;
}

/// Move the playhead across the unrendered fraction after the requested start.
fn apply_start_lead(
  play: &mut Play,
  speed: f64,
  buffer_rate: f64,
  context_rate: f64,
) {
  let lead = play.start_lead;
  play.start_lead = 0.0;
  if lead <= 0.0 || !speed.is_finite() || context_rate <= 0.0 {
    return;
  }
  let advance = lead * speed;
  play.played += advance;
  play.position += advance * buffer_rate / context_rate;
}

/// Loop points are seconds. A negative `loopEnd`, or a positive `loopStart`
/// at or after a positive `loopEnd`, uses the whole buffer. `loopEnd` of 0
/// plays through the end. A negative `loopStart` is 0.
fn loop_bounds(
  loop_start: f64,
  loop_end: f64,
  buffer_rate: f64,
  frames: f64,
) -> (f64, f64) {
  let seconds = if buffer_rate == 0.0 {
    0.0
  } else {
    frames / buffer_rate
  };
  if loop_end < 0.0
    || (loop_start >= 0.0 && loop_end > 0.0 && loop_start >= loop_end)
  {
    return (0.0, frames);
  }
  let start = if loop_start < 0.0 {
    0.0
  } else {
    (loop_start * buffer_rate).clamp(0.0, frames)
  };
  let end = if loop_end <= 0.0 || loop_end > seconds {
    frames
  } else {
    loop_end * buffer_rate
  };
  if start >= end {
    (0.0, frames)
  } else {
    (start, end)
  }
}

fn enter_loop(play: &mut Play, start: f64, end: f64) {
  if !play.entered_loop {
    let origin = play.loop_origin;
    let reached_from_before = origin < end && play.position >= start;
    let reached_from_after = origin >= end && play.position < end;
    if reached_from_before || reached_from_after {
      play.entered_loop = true;
    }
  }
  if !play.entered_loop {
    return;
  }
  let span = end - start;
  if span <= 0.0 {
    return;
  }
  play.position = start + (play.position - start).rem_euclid(span);
}

fn interpolate(data: &[f32], position: f64, wrap: Option<(f64, f64)>) -> f32 {
  if data.is_empty() || !position.is_finite() || position < 0.0 {
    return 0.0;
  }
  let index = position.floor() as usize;
  if index >= data.len() {
    return 0.0;
  }
  let fraction = position - index as f64;
  if fraction == 0.0 {
    return data[index];
  }
  if let Some((start, end)) = wrap
    && index as f64 + 1.0 >= end
  {
    let next = data.get(start.floor() as usize).copied().unwrap_or(0.0);
    return lerp(data[index], next, fraction);
  }
  if index + 1 < data.len() {
    return lerp(data[index], data[index + 1], fraction);
  }
  // The sample after the last one continues the slope of the last two.
  if index >= 1 {
    let previous = f64::from(data[index - 1]);
    let last = f64::from(data[index]);
    return (last + (last - previous) * fraction) as f32;
  }
  data[index]
}

fn lerp(left: f32, right: f32, fraction: f64) -> f32 {
  let left = f64::from(left);
  let right = f64::from(right);
  (left + (right - left) * fraction) as f32
}

fn playing(play: &Play, frame: u64) -> bool {
  play.started
    && frame >= play.start_frame
    && play.stop_frame.is_none_or(|stop| frame < stop)
    && !duration_done(play)
}

fn stopped(play: &Play, frame: u64) -> bool {
  play.started && play.stop_frame.is_some_and(|stop| frame >= stop)
}

fn duration_done(play: &Play) -> bool {
  play
    .duration
    .is_some_and(|duration| play.played >= duration)
}

fn acquire_contents(
  scope: &mut v8::PinScope,
  id: u64,
) -> Result<Vec<Vec<f32>>, ()> {
  let count = BUFFERS
    .with(|buffers| {
      buffers
        .borrow()
        .get(&id)
        .map(|buffer| buffer.channels.len())
    })
    .ok_or(())?;
  for index in 0..count {
    if view_is_detached(scope, id, index as u32) {
      return Err(());
    }
  }
  let mut channels = Vec::with_capacity(count);
  for index in 0..count {
    channels.push(read_channel(scope, id, index as u32).map_err(|_| ())?);
  }
  let views = BUFFERS
    .with(|buffers| {
      let mut buffers = buffers.borrow_mut();
      let buffer = buffers.get_mut(&id)?;
      let mut views = Vec::new();
      for (channel, samples) in buffer.channels.iter_mut().zip(channels.iter())
      {
        channel.samples.clone_from(samples);
        views.push(channel.view.take());
      }
      Some(views)
    })
    .ok_or(())?;
  for view in views.into_iter().flatten() {
    let view = v8::Local::new(scope, view);
    if let Some(buffer) = view.buffer(scope) {
      let _ = buffer.detach(None);
    }
  }
  Ok(channels)
}

fn view_is_detached(scope: &mut v8::PinScope, id: u64, channel: u32) -> bool {
  let view = BUFFERS.with(|buffers| {
    buffers.borrow().get(&id).and_then(|buffer| {
      buffer
        .channels
        .get(channel as usize)
        .and_then(|channel| channel.view.clone())
    })
  });
  let Some(view) = view else {
    return false;
  };
  let view = v8::Local::new(scope, view);
  view
    .buffer(scope)
    .is_none_or(|buffer| buffer.was_detached())
}

fn read_buffer(
  scope: &mut v8::PinScope,
  id: u64,
) -> Option<(f64, Vec<Vec<f32>>)> {
  let view = buffer_view(id)?;
  let mut channels = Vec::new();
  for index in 0..view.channels {
    channels.push(read_channel(scope, id, index).ok()?);
  }
  Some((view.rate, channels))
}

fn silent_buses(channels: &[u32], quantum: usize) -> Vec<Block> {
  channels
    .iter()
    .map(|count| vec![vec![0.0; quantum]; *count as usize])
    .collect()
}

fn mark_pending(id: u64) {
  NODES.with(|nodes| {
    if let Some(node) = nodes.borrow_mut().get_mut(&id) {
      node.pending_ended = true;
    }
  });
}

fn take_ended_objects() -> Vec<v8::Global<v8::Object>> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let mut objects = Vec::new();
    for node in nodes.values_mut() {
      if node.pending_ended && !node.ended {
        node.ended = true;
        // A worklet node is never marked ended, so this releases a source.
        if let Some(object) = node.object.take() {
          objects.push(object);
        }
      }
    }
    objects
  })
}

fn fire_ended(scope: &mut v8::PinScope) {
  for object in take_ended_objects() {
    let object = v8::Local::new(scope, object);
    yuzuko_dom::dispatch_trusted_event(scope, object, "ended");
  }
}

fn queue_ended() {
  let objects = take_ended_objects();
  if objects.is_empty() {
    return;
  }
  yuzuko_core::schedule_host(Duration::ZERO, move |scope| {
    for object in objects {
      let object = v8::Local::new(scope, object);
      yuzuko_dom::dispatch_trusted_event(scope, object, "ended");
    }
  });
}

// The rest of this module is the worklet scope, ports, and process().

// No default `process`. A missing or non-callable `process` is reported as
// `processorerror` by the rendering loop. The constructor and
// `registerProcessor` close over the intrinsics they use, so a processor
// script can replace those globals before either runs.
const WORKLET_BOOTSTRAP: &str = r#"
const reflectApply = Reflect.apply;
const defineProperty = Object.defineProperty;
const ObjectCtor = Object;
const objectCreate = Object.create;
const TypeErrorCtor = TypeError;
const takePort = globalThis.__yuzukoTakePort;
const registerHost = globalThis.__yuzukoRegister;

function define(target, key, descriptor) {
  return reflectApply(defineProperty, ObjectCtor, [target, key, descriptor]);
}

class AudioWorkletProcessor {
  constructor() {
    const port = reflectApply(takePort, globalThis, []);
    if (port === null || port === undefined) {
      throw new TypeErrorCtor("Illegal constructor");
    }
    const descriptor = objectCreate(null);
    descriptor.value = port;
    descriptor.writable = true;
    descriptor.configurable = true;
    descriptor.enumerable = true;
    define(this, "port", descriptor);
  }
}
globalThis.AudioWorkletProcessor = AudioWorkletProcessor;
globalThis.registerProcessor = function registerProcessor(name, processorCtor) {
  let descriptors;
  if (processorCtor != null && "parameterDescriptors" in processorCtor) {
    descriptors = processorCtor.parameterDescriptors;
  }
  reflectApply(registerHost, globalThis, [name, processorCtor, descriptors]);
};
"#;

pub fn ensure_worklet(scope: &mut v8::PinScope, id: u64) -> Result<(), Fault> {
  let exists = CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .is_some_and(|context| context.worklet.is_some())
  });
  if exists {
    publish_worklet_time(scope, id);
    return Ok(());
  }
  let token = scope.get_current_context().get_security_token(scope);
  let context = v8::Context::new(scope, Default::default());
  context.set_security_token(token);
  let (main_port, worker_port) = yuzuko_dom::entangled_ports(scope);
  let main_port = if context_object(scope, id).is_some() {
    adopt(scope, id, "yuzuko.audioWorkletPort", main_port);
    Child::Held(v8::Weak::new(scope, main_port))
  } else {
    Child::Pending(v8::Global::new(scope, main_port))
  };
  {
    let scope = &mut v8::ContextScope::new(scope, context);
    yuzuko_core::mark_worklet_realm(scope);
    yuzuko_core::delete_object_prototype_proto(scope);
    yuzuko_core::delete_intl_v8_break_iterator(scope);
    install_worklet_host(scope, id);
    yuzuko_dom::Event::install(scope);
    install_worklet_performance(scope)
      .map_err(|message| Fault::type_(&message))?;
    let global = scope.get_current_context().global(scope);
    let key = v8::String::new(scope, "port").unwrap();
    global.set(scope, key.into(), worker_port.into());
    eval_classic(scope, WORKLET_BOOTSTRAP)
      .map_err(|message| Fault::type_(&message))?;
  }
  CONTEXTS.with(|contexts| {
    if let Some(record) = contexts.borrow_mut().get_mut(&id) {
      record.worklet = Some(WorkletRecord {
        context: v8::Global::new(scope, context),
        processors: HashMap::new(),
        pending_port: None,
        port: main_port,
        loaded: HashSet::new(),
        modules: HashMap::new(),
        loads: HashMap::new(),
      });
    }
  });
  publish_worklet_time(scope, id);
  Ok(())
}

/// `[Replaceable]` `performance` on this worklet global.
///
/// A JavaScript accessor, not a V8 native one: assigning to a native
/// accessor reenters its setter. The getter closes over one object. `now`
/// uses the same clock as the main realm. The constructor stays off the
/// main realm and a dedicated worker.
fn install_worklet_performance(scope: &mut v8::PinScope) -> Result<(), String> {
  let Some(now) = v8::Function::new(scope, worklet_now) else {
    return Err("performance.now could not be installed".to_string());
  };
  let name = v8::String::new(scope, "now").unwrap();
  now.set_name(name);
  let source = v8::String::new(
    scope,
    r#"(now) => {
      const reflectApply = Reflect.apply;
      const defineProperty = Object.defineProperty;
      const ObjectCtor = Object;
      const create = Object.create;
      const TypeErrorCtor = TypeError;
      function define(target, key, descriptor) {
        return reflectApply(defineProperty, ObjectCtor, [target, key, descriptor]);
      }
      function WorkletPerformance() {
        throw new TypeErrorCtor("Illegal constructor");
      }
      define(WorkletPerformance.prototype, "now", {
        value: now,
        writable: true,
        enumerable: true,
        configurable: true
      });
      const performanceObject = create(WorkletPerformance.prototype);
      define(globalThis, "WorkletPerformance", {
        value: WorkletPerformance,
        writable: true,
        enumerable: false,
        configurable: true
      });
      define(globalThis, "performance", {
        configurable: true,
        enumerable: true,
        get() {
          return performanceObject;
        },
        set(value) {
          define(this, "performance", {
            value,
            writable: true,
            enumerable: true,
            configurable: true
          });
        }
      });
    }"#,
  )
  .expect("worklet performance");
  let Some(script) = v8::Script::compile(scope, source, None) else {
    return Err("performance.now could not be installed".to_string());
  };
  let Some(installer) = script.run(scope) else {
    return Err("performance.now could not be installed".to_string());
  };
  let Ok(installer) = v8::Local::<v8::Function>::try_from(installer) else {
    return Err("performance.now could not be installed".to_string());
  };
  let global = scope.get_current_context().global(scope);
  if installer
    .call(scope, global.into(), &[now.into()])
    .is_none()
  {
    return Err("performance.now could not be installed".to_string());
  }
  Ok(())
}

fn worklet_now(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let millis = yuzuko_core::performance_now_ms();
  ret.set(v8::Number::new(scope, millis).into());
}

fn install_worklet_host(scope: &mut v8::PinScope, id: u64) {
  let global = scope.get_current_context().global(scope);
  let data = v8::Number::new(scope, id as f64);
  define_fn(scope, global, "__yuzukoRegister", host_register, data);
  define_fn(scope, global, "__yuzukoTakePort", host_take_port, data);
}

fn define_fn(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
  data: v8::Local<v8::Number>,
) {
  let Some(function) = v8::Function::builder(callback)
    .data(data.into())
    .build(scope)
  else {
    return;
  };
  let key = v8::String::new(scope, name).unwrap();
  function.set_name(key);
  object.set(scope, key.into(), function.into());
}

fn host_register(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if let Err(fault) = register_from_js(scope, &args) {
    OpException::throw(fault.op(), scope);
  }
}

fn register_from_js(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), Fault> {
  let context_id = args.data().number_value(scope).unwrap_or(0.0) as u64;
  if args.length() < 2 {
    return Err(Fault::type_(
      "registerProcessor requires a name and a constructor",
    ));
  }
  let name = yuzuko_core::to_string(scope, args.get(0))?;
  if name.is_empty() {
    return Err(Fault::dom(
      "NotSupportedError",
      "The processor name is empty",
    ));
  }
  let ctor = v8::Local::<v8::Function>::try_from(args.get(1))
    .map_err(|_| Fault::type_("The processor is not a constructor"))?;
  if !ctor.cast::<v8::Object>().is_constructor() {
    return Err(Fault::type_("The processor is not a constructor"));
  }
  let templates = parse_descriptors(scope, args.get(2))?;
  let url = calling_script_url(scope)
    .unwrap_or_else(|| MODULE_URL.with(|slot| slot.borrow().clone()));
  let duplicate = CONTEXTS.with(|contexts| {
    contexts.borrow().get(&context_id).is_some_and(|context| {
      context
        .worklet
        .as_ref()
        .is_some_and(|worklet| worklet.processors.contains_key(&name))
    })
  });
  if duplicate {
    return Err(Fault::dom(
      "NotSupportedError",
      "The processor name is already registered",
    ));
  }
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&context_id) else {
      return;
    };
    if let Some(worklet) = context.worklet.as_mut() {
      worklet.processors.insert(
        name,
        ProcessorRecord {
          ctor: v8::Global::new(scope, ctor),
          params: templates,
          url,
        },
      );
    }
  });
  Ok(())
}

fn parse_descriptors(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<ParamTemplate>, Fault> {
  if value.is_null_or_undefined() {
    return Ok(Vec::new());
  }
  let items = yuzuko_core::convert_sequence(
    scope,
    value,
    "parameterDescriptors is not iterable",
    |_, item| Ok(item),
  )?;
  let mut templates: Vec<ParamTemplate> = Vec::new();
  let (min_default, max_default) = float_limits();
  for item in items {
    let object = v8::Local::<v8::Object>::try_from(item)
      .map_err(|_| Fault::type_("A parameter descriptor is not an object"))?;
    let name = match util::member(scope, object, "name")? {
      Some(value) => yuzuko_core::to_string(scope, value)?,
      None => String::new(),
    };
    if name.is_empty() {
      return Err(Fault::dom(
        "NotSupportedError",
        "A parameter descriptor needs a name",
      ));
    }
    if templates.iter().any(|template| template.name == name) {
      return Err(Fault::dom(
        "NotSupportedError",
        "A parameter name is duplicated",
      ));
    }
    let default = match util::member(scope, object, "defaultValue")? {
      Some(value) => util::finite_number(scope, value)?,
      None => 0.0,
    };
    let min = match util::member(scope, object, "minValue")? {
      Some(value) => util::finite_number(scope, value)?,
      None => min_default,
    };
    let max = match util::member(scope, object, "maxValue")? {
      Some(value) => util::finite_number(scope, value)?,
      None => max_default,
    };
    if default < min || default > max {
      return Err(Fault::dom(
        "NotSupportedError",
        "The default value is outside minValue and maxValue",
      ));
    }
    let rate = match util::member(scope, object, "automationRate")? {
      Some(value) => yuzuko_core::to_string(scope, value)?,
      None => "a-rate".to_string(),
    };
    let a_rate = match rate.as_str() {
      "a-rate" => true,
      "k-rate" => false,
      _ => {
        return Err(Fault::type_("The automation rate is invalid"));
      }
    };
    templates.push(ParamTemplate {
      name,
      default,
      min,
      max,
      a_rate,
    });
  }
  Ok(templates)
}

fn host_take_port(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let context_id = args.data().number_value(scope).unwrap_or(0.0) as u64;
  let port = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    contexts
      .get_mut(&context_id)
      .and_then(|context| context.worklet.as_mut())
      .and_then(|worklet| worklet.pending_port.take())
  });
  if let Some(port) = port {
    ret.set(v8::Local::new(scope, port).into());
  } else {
    ret.set(v8::null(scope).into());
  }
}

pub enum EvalError {
  Fault(Fault),
  Thrown(v8::Global<v8::Value>),
}

pub enum ModuleStep {
  /// The module graph has been evaluated.
  Ready,
  /// `url` must be fetched before the graph can be linked.
  Fetch(String),
}

/// Compiles `source` as an ES module and continues the graph rooted at `root`.
///
/// `url` is `root` on the first call and an imported URL after that. The
/// module runs in the worklet context. A static import is returned as
/// [`ModuleStep::Fetch`] until every request has been compiled.
pub fn advance_module(
  scope: &mut v8::PinScope,
  id: u64,
  root: &str,
  url: &str,
  source: &str,
) -> Result<ModuleStep, EvalError> {
  ensure_worklet(scope, id).map_err(EvalError::Fault)?;
  if url == root && module_loaded(id, url) {
    return Ok(ModuleStep::Ready);
  }
  let context = worklet_context(id).ok_or_else(|| {
    EvalError::Fault(Fault::type_("The worklet is unavailable"))
  })?;
  publish_worklet_time(scope, id);
  let context = v8::Local::new(scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  ensure_load(id, root);
  if let Err(error) = compile_into_graph(scope, id, root, url, source) {
    abandon_load(scope, id, root);
    return Err(error);
  }
  if let Err(error) = enqueue_imports(scope, id, root, url) {
    abandon_load(scope, id, root);
    return Err(error);
  }
  if let Some(next) = pop_import(id, root) {
    return Ok(ModuleStep::Fetch(next));
  }
  link_and_eval(scope, id, root)
}

/// `true` when `url` has already been evaluated in this worklet.
pub fn module_settled(scope: &mut v8::PinScope, id: u64, url: &str) -> bool {
  let found = CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let Some(worklet) = contexts
      .get(&id)
      .and_then(|context| context.worklet.as_ref())
    else {
      return SettledLookup::Missing;
    };
    if worklet.loaded.contains(url) {
      return SettledLookup::Loaded;
    }
    match worklet.modules.get(url) {
      Some(module) => SettledLookup::Module(module.clone()),
      None => SettledLookup::Missing,
    }
  });
  match found {
    SettledLookup::Missing => false,
    SettledLookup::Loaded => true,
    SettledLookup::Module(module) => {
      v8::Local::new(scope, module).get_status() == v8::ModuleStatus::Evaluated
    }
  }
}

/// Marks `root` evaluated and drops its fetch queue.
pub fn note_module_evaluated(id: u64, root: &str) {
  mark_module_loaded(id, root);
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id)
      && let Some(worklet) = context.worklet.as_mut()
    {
      worklet.loads.remove(root);
    }
  });
}

/// Drops modules this load compiled that did not finish evaluating.
pub fn abandon_load(scope: &mut v8::PinScope, id: u64, root: &str) {
  let fresh = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(worklet) = contexts
      .get_mut(&id)
      .and_then(|context| context.worklet.as_mut())
    else {
      return Vec::new();
    };
    worklet
      .loads
      .remove(root)
      .map(|load| load.fresh.into_iter().collect())
      .unwrap_or_default()
  });
  let mut drop_urls = Vec::new();
  for url in fresh {
    let Some(global) = compiled_module(id, &url) else {
      continue;
    };
    let module = v8::Local::new(scope, global);
    if module.get_status() != v8::ModuleStatus::Evaluated {
      drop_urls.push(url);
    }
  }
  if drop_urls.is_empty() {
    return;
  }
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(worklet) = contexts
      .get_mut(&id)
      .and_then(|context| context.worklet.as_mut())
    else {
      return;
    };
    for url in drop_urls {
      worklet.modules.remove(&url);
    }
  });
}

enum SettledLookup {
  Missing,
  Loaded,
  Module(v8::Global<v8::Module>),
}

fn worklet_context(id: u64) -> Option<v8::Global<v8::Context>> {
  CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).and_then(|context| {
      context
        .worklet
        .as_ref()
        .map(|worklet| worklet.context.clone())
    })
  })
}

fn ensure_load(id: u64, root: &str) {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(worklet) = contexts
      .get_mut(&id)
      .and_then(|context| context.worklet.as_mut())
    else {
      return;
    };
    worklet.loads.entry(root.to_string()).or_default();
  });
}

fn compiled_module(id: u64, url: &str) -> Option<v8::Global<v8::Module>> {
  CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).and_then(|context| {
      context
        .worklet
        .as_ref()
        .and_then(|worklet| worklet.modules.get(url).cloned())
    })
  })
}

fn compile_into_graph(
  scope: &mut v8::PinScope,
  id: u64,
  root: &str,
  url: &str,
  source: &str,
) -> Result<(), EvalError> {
  if let Some(existing) = compiled_module(id, url) {
    let module = v8::Local::new(scope, existing);
    if module.get_status() != v8::ModuleStatus::Errored {
      return Ok(());
    }
    CONTEXTS.with(|contexts| {
      if let Some(context) = contexts.borrow_mut().get_mut(&id)
        && let Some(worklet) = context.worklet.as_mut()
      {
        worklet.modules.remove(url);
      }
    });
  }
  let module = compile_worklet_module(scope, url, source)?;
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(worklet) = contexts
      .get_mut(&id)
      .and_then(|context| context.worklet.as_mut())
    else {
      return;
    };
    worklet.modules.insert(url.to_string(), module);
    if let Some(load) = worklet.loads.get_mut(root) {
      load.fresh.insert(url.to_string());
    }
  });
  Ok(())
}

fn compile_worklet_module(
  scope: &mut v8::PinScope,
  url: &str,
  source: &str,
) -> Result<v8::Global<v8::Module>, EvalError> {
  v8::tc_scope!(let scope, scope);
  let Some(code) = v8::String::new(scope, source) else {
    return Err(EvalError::Fault(Fault::type_("The script is too large")));
  };
  let Some(name) = v8::String::new(scope, url) else {
    return Err(EvalError::Fault(Fault::type_("The script is too large")));
  };
  let origin = v8::ScriptOrigin::new(
    scope,
    name.into(),
    0,
    0,
    false,
    -1,
    None,
    false,
    false,
    true,
    None,
  );
  let mut script = v8::script_compiler::Source::new(code, Some(&origin));
  match v8::script_compiler::compile_module(scope, &mut script) {
    Some(module) => {
      // HTML evaluates top-level await and resolves `addModule` without
      // waiting. This runtime rejects the module before it runs.
      if module.has_top_level_await() {
        let exception = syntax_error(scope, TLA_MESSAGE);
        return Err(EvalError::Thrown(v8::Global::new(scope, exception)));
      }
      let hash = module.get_identity_hash().get();
      yuzuko_core::note_script_url(hash, url);
      Ok(v8::Global::new(scope, module))
    }
    None => {
      let exception = scope
        .exception()
        .unwrap_or_else(|| v8::undefined(scope).into());
      Err(EvalError::Thrown(v8::Global::new(scope, exception)))
    }
  }
}

fn enqueue_imports(
  scope: &mut v8::PinScope,
  id: u64,
  root: &str,
  url: &str,
) -> Result<(), EvalError> {
  let Some(global) = compiled_module(id, url) else {
    return Err(EvalError::Fault(Fault::type_(
      "The worklet module is unavailable",
    )));
  };
  let module = v8::Local::new(scope, global);
  let requests = module.get_module_requests();
  for index in 0..requests.length() {
    let Some(data) = requests.get(scope, index) else {
      continue;
    };
    if !data.is_module_request() {
      continue;
    }
    let Ok(request) = v8::Local::<v8::ModuleRequest>::try_from(data) else {
      continue;
    };
    let specifier = request.get_specifier().to_rust_string_lossy(scope);
    let imported = resolve_specifier(url, &specifier)
      .map_err(|message| EvalError::Fault(Fault::type_(&message)))?;
    enqueue_import(id, root, &imported);
  }
  Ok(())
}

fn enqueue_import(id: u64, root: &str, url: &str) {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(worklet) = contexts
      .get_mut(&id)
      .and_then(|context| context.worklet.as_mut())
    else {
      return;
    };
    if worklet.modules.contains_key(url) {
      return;
    }
    let Some(load) = worklet.loads.get_mut(root) else {
      return;
    };
    if load.queue.iter().any(|queued| queued == url) {
      return;
    }
    load.queue.push_back(url.to_string());
  });
}

fn pop_import(id: u64, root: &str) -> Option<String> {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    contexts
      .get_mut(&id)
      .and_then(|context| context.worklet.as_mut())
      .and_then(|worklet| worklet.loads.get_mut(root))
      .and_then(|load| load.queue.pop_front())
  })
}

fn link_and_eval(
  scope: &mut v8::PinScope,
  id: u64,
  root: &str,
) -> Result<ModuleStep, EvalError> {
  let global = compiled_module(id, root).ok_or_else(|| {
    EvalError::Fault(Fault::type_("The worklet module is unavailable"))
  })?;
  let module = v8::Local::new(scope, global);
  LINKING.with(|cell| cell.set(id));
  let _linking = ClearLinking;
  let instantiated = {
    v8::tc_scope!(let scope, scope);
    if module
      .instantiate_module2(scope, resolve_worklet, reject_source)
      .is_none()
    {
      let exception = scope
        .exception()
        .unwrap_or_else(|| v8::undefined(scope).into());
      Err(EvalError::Thrown(v8::Global::new(scope, exception)))
    } else {
      Ok(())
    }
  };
  if let Err(error) = instantiated {
    abandon_load(scope, id, root);
    return Err(error);
  }
  MODULE_URL.with(|slot| slot.borrow_mut().clone_from(&root.to_string()));
  let _url = ClearModuleUrl;
  let evaluated = {
    v8::tc_scope!(let scope, scope);
    match module.evaluate(scope) {
      Some(value) => Ok(v8::Global::new(scope, value)),
      None => {
        let exception = scope
          .exception()
          .unwrap_or_else(|| v8::undefined(scope).into());
        Err(EvalError::Thrown(v8::Global::new(scope, exception)))
      }
    }
  };
  let value = match evaluated {
    Ok(value) => value,
    Err(error) => {
      abandon_load(scope, id, root);
      return Err(error);
    }
  };
  let value = v8::Local::new(scope, value);
  settle_evaluation(scope, id, root, value)
}

fn settle_evaluation(
  scope: &mut v8::PinScope,
  id: u64,
  root: &str,
  value: v8::Local<v8::Value>,
) -> Result<ModuleStep, EvalError> {
  let Ok(promise) = v8::Local::<v8::Promise>::try_from(value) else {
    note_module_evaluated(id, root);
    return Ok(ModuleStep::Ready);
  };
  match promise.state() {
    v8::PromiseState::Fulfilled => {
      note_module_evaluated(id, root);
      Ok(ModuleStep::Ready)
    }
    v8::PromiseState::Rejected => {
      promise.mark_as_handled();
      let reason = promise.result(scope);
      abandon_load(scope, id, root);
      Err(EvalError::Thrown(v8::Global::new(scope, reason)))
    }
    v8::PromiseState::Pending => {
      promise.mark_as_handled();
      abandon_load(scope, id, root);
      let exception = syntax_error(scope, TLA_MESSAGE);
      Err(EvalError::Thrown(v8::Global::new(scope, exception)))
    }
  }
}

const TLA_MESSAGE: &str =
  "Top-level await is not allowed in an AudioWorklet module";

fn syntax_error<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  message: &str,
) -> v8::Local<'s, v8::Value> {
  let message = v8::String::new(scope, message).unwrap();
  v8::Exception::syntax_error(scope, message)
}

struct ClearLinking;

impl Drop for ClearLinking {
  fn drop(&mut self) {
    LINKING.with(|cell| cell.set(0));
  }
}

struct ClearModuleUrl;

impl Drop for ClearModuleUrl {
  fn drop(&mut self) {
    MODULE_URL.with(|slot| slot.borrow_mut().clear());
  }
}

fn resolve_worklet<'s>(
  context: v8::Local<'s, v8::Context>,
  specifier: v8::Local<'s, v8::String>,
  _attributes: v8::Local<'s, v8::FixedArray>,
  referrer: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
  v8::callback_scope!(unsafe scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  let specifier = specifier.to_rust_string_lossy(scope);
  let hash = referrer.get_identity_hash().get();
  let Some(parent) = yuzuko_core::module_url(hash) else {
    throw_type(scope, "The importing module has no URL");
    return None;
  };
  let url = match resolve_specifier(&parent, &specifier) {
    Ok(url) => url,
    Err(message) => {
      throw_type(scope, &message);
      return None;
    }
  };
  let id = LINKING.with(|cell| cell.get());
  let Some(global) = compiled_module(id, &url) else {
    throw_type(scope, "The imported module was not loaded");
    return None;
  };
  let module = v8::Local::new(scope, global);
  // The module handle is allocated in this callback's scope, which stays on
  // the stack until V8 copies the returned local.
  Some(unsafe {
    std::mem::transmute::<v8::Local<v8::Module>, v8::Local<'s, v8::Module>>(
      module,
    )
  })
}

fn reject_source<'s>(
  context: v8::Local<'s, v8::Context>,
  _specifier: v8::Local<'s, v8::String>,
  _attributes: v8::Local<'s, v8::FixedArray>,
  _referrer: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Object>> {
  v8::callback_scope!(unsafe scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  throw_type(
    scope,
    "import source is not supported in an AudioWorklet module",
  );
  None
}

fn resolve_specifier(base: &str, specifier: &str) -> Result<String, String> {
  if specifier.is_empty() {
    return Err("The module specifier is empty".to_string());
  }
  if let Ok(url) = url::Url::parse(specifier) {
    return Ok(url.to_string());
  }
  if !specifier.starts_with("./")
    && !specifier.starts_with("../")
    && !specifier.starts_with('/')
  {
    return Err("A bare module specifier does not resolve".to_string());
  }
  let base = url::Url::parse(base)
    .map_err(|_| "The importing module URL is invalid".to_string())?;
  base
    .join(specifier)
    .map(|url| url.to_string())
    .map_err(|_| "The module specifier is invalid".to_string())
}

fn throw_type(scope: &mut v8::PinScope, message: &str) {
  let Some(message) = v8::String::new(scope, message) else {
    return;
  };
  let error = v8::Exception::type_error(scope, message);
  scope.throw_exception(error);
}

fn calling_script_url(scope: &mut v8::PinScope) -> Option<String> {
  let trace = v8::StackTrace::current_stack_trace(scope, 8)?;
  for index in 0..trace.get_frame_count() {
    let Some(frame) = trace.get_frame(scope, index) else {
      continue;
    };
    let Some(name) = frame.get_script_name(scope) else {
      continue;
    };
    let text = name.to_rust_string_lossy(scope);
    if !text.is_empty() {
      return Some(text);
    }
  }
  None
}

fn module_loaded(id: u64, url: &str) -> bool {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)
      .and_then(|context| context.worklet.as_ref())
      .is_some_and(|worklet| worklet.loaded.contains(url))
  })
}

fn mark_module_loaded(id: u64, url: &str) {
  CONTEXTS.with(|contexts| {
    if let Some(context) = contexts.borrow_mut().get_mut(&id)
      && let Some(worklet) = context.worklet.as_mut()
    {
      worklet.loaded.insert(url.to_string());
    }
  });
}

fn eval_classic(scope: &mut v8::PinScope, source: &str) -> Result<(), String> {
  v8::tc_scope!(let scope, scope);
  let Some(code) = v8::String::new(scope, source) else {
    return Err("The script is too large".to_string());
  };
  let Some(script) = v8::Script::compile(scope, code, None) else {
    return Err(exception_message(scope, "The script failed to compile"));
  };
  if script.run(scope).is_none() {
    return Err(exception_message(scope, "The script failed"));
  }
  Ok(())
}

fn exception_message(
  scope: &mut v8::PinnedRef<v8::TryCatch<v8::HandleScope>>,
  fallback: &str,
) -> String {
  match scope.exception() {
    Some(exception) => yuzuko_core::rust_string_or(scope, exception, fallback),
    None => fallback.to_string(),
  }
}

pub fn processor_templates(
  id: u64,
  name: &str,
) -> Result<Vec<ParamTemplate>, Fault> {
  CONTEXTS.with(|contexts| {
    let contexts = contexts.borrow();
    let Some(context) = contexts.get(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    let Some(worklet) = context.worklet.as_ref() else {
      return Err(Fault::dom(
        "InvalidStateError",
        "The processor is not registered",
      ));
    };
    worklet
      .processors
      .get(name)
      .map(|processor| processor.params.clone())
      .ok_or_else(|| {
        Fault::dom("InvalidStateError", "The processor is not registered")
      })
  })
}

pub struct ProcessorConfig {
  pub inputs: u32,
  pub outputs: u32,
  pub output_channels: Option<Vec<u32>>,
  pub parameter_data: Option<v8::Global<v8::Value>>,
  pub processor_options: Option<v8::Global<v8::Value>>,
}

pub struct ProcessorFault {
  pub message: String,
  pub filename: String,
  pub line: u32,
  pub column: u32,
}

pub enum Constructed {
  Ready(v8::Global<v8::Object>),
  Failed(ProcessorFault),
}

pub enum ConstructError {
  Fault(Fault),
  Thrown(v8::Global<v8::Value>),
}

pub fn processor_script(context_id: u64, name: &str) -> String {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&context_id)
      .and_then(|context| context.worklet.as_ref())
      .and_then(|worklet| worklet.processors.get(name))
      .map(|processor| processor.url.clone())
      .unwrap_or_default()
  })
}

pub fn construct_processor(
  scope: &mut v8::PinScope,
  context_id: u64,
  name: &str,
  port: v8::Global<v8::Object>,
  config: ProcessorConfig,
) -> Result<Constructed, ConstructError> {
  let (context, ctor, script) = CONTEXTS
    .with(|contexts| {
      let contexts = contexts.borrow();
      let record = contexts.get(&context_id)?;
      let worklet = record.worklet.as_ref()?;
      let processor = worklet.processors.get(name)?;
      Some((
        worklet.context.clone(),
        processor.ctor.clone(),
        processor.url.clone(),
      ))
    })
    .ok_or_else(|| {
      ConstructError::Fault(Fault::dom(
        "InvalidStateError",
        "The processor is not registered",
      ))
    })?;
  let destination = v8::Local::new(scope, &context);
  let parameter_data = match clone_supplied(
    scope,
    config.parameter_data.as_ref(),
    destination,
    &script,
  )? {
    Supplied::Absent => None,
    Supplied::Value(value) => Some(value),
    Supplied::Failed(fault) => return Ok(Constructed::Failed(fault)),
  };
  let processor_options = match clone_supplied(
    scope,
    config.processor_options.as_ref(),
    destination,
    &script,
  )? {
    Supplied::Absent => None,
    Supplied::Value(value) => Some(value),
    Supplied::Failed(fault) => return Ok(Constructed::Failed(fault)),
  };
  publish_worklet_time(scope, context_id);
  let context = v8::Local::new(scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  let options = processor_options_object(
    scope,
    config.inputs,
    config.outputs,
    config.output_channels.as_deref(),
    parameter_data.as_ref(),
    processor_options.as_ref(),
  );
  set_pending_port(context_id, port);
  v8::tc_scope!(let scope, scope);
  let ctor = v8::Local::new(scope, ctor);
  match ctor.new_instance(scope, &[options.into()]) {
    Some(instance) => {
      // A constructor that returns another object can leave the port
      // untaken. Drop it so the next node does not receive it.
      clear_pending_port(context_id);
      Ok(Constructed::Ready(v8::Global::new(scope, instance)))
    }
    None => {
      clear_pending_port(context_id);
      Ok(Constructed::Failed(fault_from_trycatch(scope, &script)))
    }
  }
}

#[allow(clippy::too_many_arguments)]
pub fn register_worklet_node(
  id: u64,
  shell: NodeShell,
  instance: Option<v8::Global<v8::Object>>,
  params: Vec<WorkletParam>,
  output_channels: Vec<u32>,
  output_explicit: bool,
  failed: bool,
  script: String,
) {
  insert_node(
    id,
    shell,
    Kind::Worklet {
      instance,
      params,
      output_channels,
      output_explicit,
      source_active: true,
      failed,
      script,
    },
  );
}

pub fn queue_processor_error(
  id: u64,
  message: String,
  filename: String,
  line: u32,
  column: u32,
) {
  let message = if message.is_empty() {
    "The processor failed".to_string()
  } else {
    message
  };
  yuzuko_core::enqueue(move |scope| {
    let Some(object) = node_object(id) else {
      return;
    };
    let object = v8::Local::new(scope, object);
    yuzuko_dom::dispatch_error_event(
      scope,
      object,
      "processorerror",
      &message,
      &filename,
      line,
      column,
    );
  });
}

pub fn arm_worklet_clock(scope: &mut v8::PinScope, id: u64) {
  let realtime = CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return false;
    };
    if !context.realtime {
      return false;
    }
    context.clock_started = true;
    true
  });
  if realtime {
    schedule_pump(scope, id);
  }
}

#[allow(clippy::too_many_arguments)]
fn render_worklet(
  scope: &mut v8::PinScope,
  id: u64,
  instance: &v8::Global<v8::Object>,
  params: &[WorkletParam],
  output_channels: &[u32],
  output_explicit: bool,
  script: &str,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Vec<Block> {
  let context_id = context_of(id).unwrap_or(0);
  let context = CONTEXTS.with(|contexts| {
    contexts.borrow().get(&context_id).and_then(|context| {
      context
        .worklet
        .as_ref()
        .map(|worklet| worklet.context.clone())
    })
  });
  let Some(context) = context else {
    return silent_buses(output_channels, quantum);
  };
  let input_count = node_info(id).map(|info| info.inputs).unwrap_or(1);
  let mut inputs = Vec::new();
  for input in 0..input_count {
    let sources = incoming(id, input);
    if sources.is_empty() {
      inputs.push(Vec::new());
      continue;
    }
    let mut blocks = Vec::new();
    for (source, output) in sources {
      blocks.push(pull_output(
        scope, source, output, origin, quantum, cache, stack, ended,
      ));
    }
    let width = blocks.iter().map(|block| block.len()).max().unwrap_or(0);
    if width == 0 {
      inputs.push(Vec::new());
      continue;
    }
    let mut mixed = vec![vec![0.0; quantum]; width];
    for block in blocks {
      for (dest, source) in mixed.iter_mut().zip(block) {
        for (sample, value) in dest.iter_mut().zip(source) {
          *sample += value;
        }
      }
    }
    inputs.push(mixed);
  }
  let counts = output_counts(output_explicit, output_channels, &inputs);
  let mut curves = Vec::with_capacity(params.len());
  for param in params {
    curves.push(param_block(
      scope, param.id, origin, quantum, cache, stack, ended,
    ));
  }
  publish_worklet_time(scope, context_id);
  let rendered = {
    let context = v8::Local::new(scope, context);
    let scope = &mut v8::ContextScope::new(scope, context);
    v8::tc_scope!(let scope, scope);
    match call_process(
      scope, instance, &inputs, &counts, params, &curves, quantum,
    ) {
      Ok(value) => Ok(value),
      Err(CallFail::NotAFunction) => Err(ProcessorFault {
        message: "process is not a function".to_string(),
        filename: script.to_string(),
        line: 1,
        column: 1,
      }),
      Err(CallFail::Exception) => Err(fault_from_trycatch(scope, script)),
    }
  };
  match rendered {
    Ok((outputs, keep)) => {
      if !keep {
        NODES.with(|nodes| {
          if let Some(node) = nodes.borrow_mut().get_mut(&id)
            && let Kind::Worklet { source_active, .. } = &mut node.kind
          {
            *source_active = false;
          }
        });
      }
      outputs
    }
    Err(fault) => {
      NODES.with(|nodes| {
        if let Some(node) = nodes.borrow_mut().get_mut(&id)
          && let Kind::Worklet {
            failed,
            source_active,
            ..
          } = &mut node.kind
        {
          *failed = true;
          *source_active = false;
        }
      });
      queue_processor_error(
        id,
        fault.message,
        fault.filename,
        fault.line,
        fault.column,
      );
      silent_buses(&counts, quantum)
    }
  }
}

enum CallFail {
  Exception,
  NotAFunction,
}

fn call_process(
  scope: &mut v8::PinScope,
  instance: &v8::Global<v8::Object>,
  inputs: &[Vec<Vec<f32>>],
  output_channels: &[u32],
  params: &[WorkletParam],
  curves: &[Vec<f64>],
  quantum: usize,
) -> Result<(Vec<Block>, bool), CallFail> {
  let instance = v8::Local::new(scope, instance);
  let input_value = nested_arrays(scope, inputs);
  let mut output_locals = Vec::new();
  let outputs = v8::Array::new(scope, output_channels.len() as i32);
  for (index, count) in output_channels.iter().enumerate() {
    let channels = v8::Array::new(scope, *count as i32);
    let mut locals = Vec::new();
    for channel in 0..*count {
      let view = f32_array(scope, &vec![0.0; quantum]);
      yuzuko_core::define_element(scope, channels.into(), channel, view.into());
      locals.push(view);
    }
    freeze_object(scope, channels.into());
    yuzuko_core::define_element(
      scope,
      outputs.into(),
      index as u32,
      channels.into(),
    );
    output_locals.push(locals);
  }
  freeze_object(scope, outputs.into());
  let parameters = v8::Object::new(scope);
  for (param, curve) in params.iter().zip(curves) {
    let length = param_view_len(param.a_rate, curve);
    let samples = curve
      .iter()
      .take(length)
      .map(|value| *value as f32)
      .collect::<Vec<_>>();
    let view = f32_array(scope, &samples);
    let key = v8::String::new(scope, &param.name).ok_or(CallFail::Exception)?;
    let _ = parameters.create_data_property(scope, key.into(), view.into());
  }
  let key = v8::String::new(scope, "process").ok_or(CallFail::Exception)?;
  let Some(method) = instance.get(scope, key.into()) else {
    return Err(CallFail::Exception);
  };
  let Ok(function) = v8::Local::<v8::Function>::try_from(method) else {
    return Err(CallFail::NotAFunction);
  };
  let Some(result) = function.call(
    scope,
    instance.into(),
    &[input_value.into(), outputs.into(), parameters.into()],
  ) else {
    return Err(CallFail::Exception);
  };
  let keep = !result.is_false();
  let mut rendered = Vec::new();
  for locals in output_locals {
    let mut bus = Vec::new();
    for view in locals {
      bus.push(util::read_f32_view(scope, view));
    }
    rendered.push(bus);
  }
  Ok((rendered, keep))
}

fn nested_arrays<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  inputs: &[Vec<Vec<f32>>],
) -> v8::Local<'s, v8::Array> {
  let outer = v8::Array::new(scope, inputs.len() as i32);
  for (index, channels) in inputs.iter().enumerate() {
    let inner = v8::Array::new(scope, channels.len() as i32);
    for (channel, samples) in channels.iter().enumerate() {
      let view = f32_array(scope, samples);
      yuzuko_core::define_element(
        scope,
        inner.into(),
        channel as u32,
        view.into(),
      );
    }
    freeze_object(scope, inner.into());
    yuzuko_core::define_element(
      scope,
      outer.into(),
      index as u32,
      inner.into(),
    );
  }
  freeze_object(scope, outer.into());
  outer
}

fn freeze_object(scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
  let _ = object.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
}

fn param_view_len(a_rate: bool, curve: &[f64]) -> usize {
  if !a_rate || curve.len() <= 1 {
    return 1;
  }
  if curve.windows(2).all(|pair| pair[0] == pair[1]) {
    1
  } else {
    curve.len()
  }
}

fn output_counts(
  explicit: bool,
  stored: &[u32],
  inputs: &[Vec<Vec<f32>>],
) -> Vec<u32> {
  if stored.is_empty() {
    return Vec::new();
  }
  if explicit {
    return stored.to_vec();
  }
  let width = inputs.first().map(|bus| bus.len()).unwrap_or(0);
  let count = if width == 0 { 1 } else { width as u32 };
  vec![count; stored.len()]
}

enum Upstream {
  Scheduled(Play),
  Worklet { source_active: bool, failed: bool },
  Graph,
  Missing,
}

fn upstream_kind(id: u64) -> Upstream {
  NODES.with(|nodes| {
    let nodes = nodes.borrow();
    let Some(node) = nodes.get(&id) else {
      return Upstream::Missing;
    };
    match &node.kind {
      Kind::Constant { play, .. }
      | Kind::Oscillator { play, .. }
      | Kind::Buffer { play, .. } => Upstream::Scheduled(play.clone()),
      Kind::Worklet {
        source_active,
        failed,
        ..
      } => Upstream::Worklet {
        source_active: *source_active,
        failed: *failed,
      },
      _ => Upstream::Graph,
    }
  })
}

fn inputs_active(id: u64, origin: u64, quantum: usize) -> bool {
  let mut seen = HashSet::new();
  seen.insert(id);
  input_sources_active(id, origin, quantum, &mut seen)
}

fn input_sources_active(
  id: u64,
  origin: u64,
  quantum: usize,
  seen: &mut HashSet<u64>,
) -> bool {
  let inputs = node_info(id).map(|info| info.inputs).unwrap_or(0);
  for input in 0..inputs {
    for (source, _) in incoming(id, input) {
      if upstream_active(source, origin, quantum, seen) {
        return true;
      }
    }
  }
  false
}

fn upstream_active(
  id: u64,
  origin: u64,
  quantum: usize,
  seen: &mut HashSet<u64>,
) -> bool {
  if !seen.insert(id) {
    return false;
  }
  let active = match upstream_kind(id) {
    Upstream::Missing => false,
    Upstream::Scheduled(play) => {
      (0..quantum).any(|offset| playing(&play, origin + offset as u64))
    }
    Upstream::Worklet { failed: true, .. } => false,
    Upstream::Worklet {
      source_active: true,
      ..
    } => true,
    Upstream::Worklet { .. } | Upstream::Graph => {
      input_sources_active(id, origin, quantum, seen)
    }
  };
  seen.remove(&id);
  active
}

enum Supplied {
  Absent,
  Value(v8::Global<v8::Value>),
  Failed(ProcessorFault),
}

fn clone_supplied(
  scope: &mut v8::PinScope,
  value: Option<&v8::Global<v8::Value>>,
  destination: v8::Local<v8::Context>,
  script: &str,
) -> Result<Supplied, ConstructError> {
  let Some(value) = value else {
    return Ok(Supplied::Absent);
  };
  let local = v8::Local::new(scope, value);
  match yuzuko_core::clone_into_context(scope, local, destination) {
    Ok(cloned) => Ok(Supplied::Value(v8::Global::new(scope, cloned))),
    Err(yuzuko_core::ClonePhase::Serialize(thrown)) => {
      Err(clone_serialize_error(scope, thrown))
    }
    Err(yuzuko_core::ClonePhase::Deserialize(thrown)) => {
      Ok(Supplied::Failed(fault_from_thrown(scope, thrown, script)))
    }
  }
}

fn clone_serialize_error(
  scope: &mut v8::PinScope,
  thrown: Option<v8::Global<v8::Value>>,
) -> ConstructError {
  let Some(thrown) = thrown else {
    return ConstructError::Fault(Fault::dom(
      "DataCloneError",
      "The object could not be cloned.",
    ));
  };
  let local = v8::Local::new(scope, &thrown);
  if exception_name(scope, local) == "DataCloneError" {
    return ConstructError::Thrown(thrown);
  }
  let text = yuzuko_core::rust_string_or(scope, local, "");
  if text.contains("SharedArrayBuffer") {
    return ConstructError::Fault(Fault::dom(
      "DataCloneError",
      "The SharedArrayBuffer could not be cloned.",
    ));
  }
  ConstructError::Thrown(thrown)
}

fn fault_from_thrown(
  scope: &mut v8::PinScope,
  thrown: Option<v8::Global<v8::Value>>,
  script: &str,
) -> ProcessorFault {
  let message = thrown
    .as_ref()
    .map(|value| {
      let local = v8::Local::new(scope, value);
      yuzuko_core::rust_string_or(scope, local, "")
    })
    .filter(|text| !text.is_empty())
    .unwrap_or_else(|| "The processor failed".to_string());
  ProcessorFault {
    message,
    filename: script.to_string(),
    line: 1,
    column: 1,
  }
}

fn exception_name(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> String {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return String::new();
  };
  let Ok(Some(value)) = util::member(scope, object, "name") else {
    return String::new();
  };
  yuzuko_core::to_string(scope, value).unwrap_or_default()
}

fn fault_from_trycatch(
  scope: &mut v8::PinnedRef<v8::TryCatch<v8::HandleScope>>,
  script: &str,
) -> ProcessorFault {
  let mut message = exception_message(scope, "The processor failed");
  if message.is_empty() {
    message = "The processor failed".to_string();
  }
  let mut filename = String::new();
  let mut line = 1u32;
  let mut column = 1u32;
  if let Some(site) = scope.message() {
    if let Some(resource) = site.get_script_resource_name(scope)
      && let Some(text) = resource.to_string(scope)
    {
      filename = text.to_rust_string_lossy(scope);
    }
    if let Some(number) = site.get_line_number(scope) {
      line = u32::try_from(number).unwrap_or(u32::MAX).max(1);
    }
    let start = site.get_start_column().saturating_add(1);
    column = u32::try_from(start).unwrap_or(u32::MAX).max(1);
  }
  if filename.is_empty() || filename == "undefined" {
    filename = script.to_string();
  }
  ProcessorFault {
    message,
    filename,
    line,
    column,
  }
}

fn processor_options_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  inputs: u32,
  outputs: u32,
  output_channels: Option<&[u32]>,
  parameter_data: Option<&v8::Global<v8::Value>>,
  processor_options: Option<&v8::Global<v8::Value>>,
) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  yuzuko_core::define_data_number(
    scope,
    object,
    "numberOfInputs",
    f64::from(inputs),
  );
  yuzuko_core::define_data_number(
    scope,
    object,
    "numberOfOutputs",
    f64::from(outputs),
  );
  if let Some(channels) = output_channels {
    let list = v8::Array::new(scope, channels.len() as i32);
    for (index, count) in channels.iter().enumerate() {
      let number = v8::Integer::new_from_unsigned(scope, *count);
      yuzuko_core::define_element(
        scope,
        list.into(),
        index as u32,
        number.into(),
      );
    }
    let key = v8::String::new(scope, "outputChannelCount").unwrap();
    let _ = object.create_data_property(scope, key.into(), list.into());
  }
  if let Some(value) = parameter_data {
    let value = v8::Local::new(scope, value);
    let key = v8::String::new(scope, "parameterData").unwrap();
    let _ = object.create_data_property(scope, key.into(), value);
  }
  if let Some(value) = processor_options {
    let value = v8::Local::new(scope, value);
    let key = v8::String::new(scope, "processorOptions").unwrap();
    let _ = object.create_data_property(scope, key.into(), value);
  }
  object
}

fn set_pending_port(context_id: u64, port: v8::Global<v8::Object>) {
  CONTEXTS.with(|contexts| {
    if let Some(record) = contexts.borrow_mut().get_mut(&context_id)
      && let Some(worklet) = record.worklet.as_mut()
    {
      worklet.pending_port = Some(port);
    }
  });
}

fn clear_pending_port(context_id: u64) {
  CONTEXTS.with(|contexts| {
    if let Some(record) = contexts.borrow_mut().get_mut(&context_id)
      && let Some(worklet) = record.worklet.as_mut()
    {
      worklet.pending_port = None;
    }
  });
}

fn publish_worklet_time(scope: &mut v8::PinScope, id: u64) {
  let snapshot = CONTEXTS.with(|contexts| {
    contexts.borrow().get(&id).and_then(|context| {
      context.worklet.as_ref().map(|worklet| {
        (
          worklet.context.clone(),
          context.frame,
          rendered_seconds(context),
          context.sample_rate,
          context.quantum,
        )
      })
    })
  });
  let Some((context, frame, time, rate, quantum)) = snapshot else {
    return;
  };
  let context = v8::Local::new(scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  set_number(scope, "currentFrame", frame as f64);
  set_number(scope, "currentTime", time);
  set_number(scope, "sampleRate", rate);
  set_number(scope, "renderQuantumSize", f64::from(quantum));
}

fn set_number(scope: &mut v8::PinScope, name: &str, value: f64) {
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, name).unwrap();
  let number = v8::Number::new(scope, value);
  let _ = global.create_data_property(scope, key.into(), number.into());
}

pub fn worklet_port<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  CONTEXTS.with(|contexts| {
    contexts
      .borrow()
      .get(&id)?
      .worklet
      .as_ref()?
      .port
      .local(scope)
  })
}

pub fn create_port_pair(
  scope: &mut v8::PinScope,
) -> (v8::Global<v8::Object>, v8::Global<v8::Object>) {
  let (main, processor) = yuzuko_dom::entangled_ports(scope);
  (
    v8::Global::new(scope, main),
    v8::Global::new(scope, processor),
  )
}

fn stereo_limited(kind: &Kind) -> bool {
  matches!(
    kind,
    Kind::Convolver { .. }
      | Kind::Dynamics { .. }
      | Kind::Panner { .. }
      | Kind::StereoPanner { .. }
  )
}

fn with_kind<T>(
  id: u64,
  body: impl FnOnce(&mut Kind) -> Result<T, Fault>,
) -> Result<T, Fault> {
  NODES.with(|nodes| {
    let mut nodes = nodes.borrow_mut();
    let Some(node) = nodes.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    body(&mut node.kind)
  })
}

fn cloned_kind(id: u64) -> Option<Kind> {
  NODES.with(|nodes| nodes.borrow().get(&id).map(|node| node.kind.clone()))
}

pub fn is_destination(id: u64) -> bool {
  matches!(cloned_kind(id), Some(Kind::Destination))
}

fn take_tail(id: u64) -> Option<Tail> {
  TAILS.with(|tails| tails.borrow_mut().remove(&id))
}

fn put_tail(id: u64, tail: Tail) {
  TAILS.with(|tails| {
    tails.borrow_mut().insert(id, tail);
  });
}

fn take_curve(id: u64) -> Option<Vec<f32>> {
  CURVES.with(|curves| curves.borrow_mut().remove(&id))
}

fn put_curve(id: u64, curve: Vec<f32>) {
  CURVES.with(|curves| {
    curves.borrow_mut().insert(id, curve);
  });
}

fn in_cycle(start: u64) -> bool {
  let mut pending = successors(start);
  let mut seen = HashSet::from([start]);
  while let Some(current) = pending.pop() {
    if current == start {
      return true;
    }
    if !seen.insert(current) {
      continue;
    }
    pending.extend(successors(current));
  }
  false
}

fn successors(id: u64) -> Vec<u64> {
  NODES.with(|nodes| {
    nodes
      .borrow()
      .get(&id)
      .map(|node| {
        node
          .connections
          .iter()
          .filter_map(|connection| match connection.target {
            ConnTarget::Node { id, .. } => Some(id),
            ConnTarget::Param(_) => None,
          })
          .collect()
      })
      .unwrap_or_default()
  })
}

fn head(values: &[f64], fallback: f64) -> f64 {
  values.first().copied().unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
fn render_delay(
  scope: &mut v8::PinScope,
  id: u64,
  delay: u64,
  frames: usize,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  if in_cycle(id) {
    return render_delay_in_cycle(
      scope, id, delay, frames, origin, quantum, cache, stack, ended,
    );
  }
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
  let curve = param_block(scope, delay, origin, quantum, cache, stack, ended)
    .into_iter()
    .map(|seconds| seconds * rate)
    .collect::<Vec<_>>();
  let mut state = match take_tail(id) {
    Some(Tail::Delay(state)) => state,
    _ => process::DelayState {
      lines: Vec::new(),
      counts: Vec::new(),
      write: 0,
    },
  };
  let block = process::delay_block(&mixed, &curve, frames, 0.0, &mut state);
  put_tail(id, Tail::Delay(state));
  block
}

/// A delay on a cycle publishes the samples already in the line, then pulls
/// its input. The minimum delay is one quantum, so the input written this
/// quantum cannot be read until the next one.
#[allow(clippy::too_many_arguments)]
fn render_delay_in_cycle(
  scope: &mut v8::PinScope,
  id: u64,
  delay: u64,
  frames: usize,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
  let curve = param_block(scope, delay, origin, quantum, cache, stack, ended)
    .into_iter()
    .map(|seconds| seconds * rate)
    .collect::<Vec<_>>();
  let state = match take_tail(id) {
    Some(Tail::Delay(state)) => state,
    _ => process::DelayState {
      lines: Vec::new(),
      counts: Vec::new(),
      write: 0,
    },
  };
  let output =
    process::delay_read_past(&state, &curve, quantum as f64, quantum);
  put_tail(id, Tail::Delay(state));
  cache.insert(id, vec![output.clone()]);
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let mut state = match take_tail(id) {
    Some(Tail::Delay(state)) => state,
    _ => process::DelayState {
      lines: Vec::new(),
      counts: Vec::new(),
      write: 0,
    },
  };
  process::delay_commit(&mut state, &mixed, frames);
  put_tail(id, Tail::Delay(state));
  output
}

fn cycle_has_delay(stack: &[u64], id: u64) -> bool {
  let Some(pos) = stack.iter().rposition(|found| *found == id) else {
    return false;
  };
  stack[pos..].iter().any(|node| is_delay(*node))
}

fn is_delay(id: u64) -> bool {
  matches!(cloned_kind(id), Some(Kind::Delay { .. }))
}

fn mute_cycle(stack: &[u64], id: u64) {
  let Some(pos) = stack.iter().rposition(|found| *found == id) else {
    return;
  };
  MUTED.with(|muted| {
    let mut muted = muted.borrow_mut();
    for node in &stack[pos..] {
      muted.insert(*node);
    }
  });
}

fn node_muted(id: u64) -> bool {
  MUTED.with(|muted| muted.borrow().contains(&id))
}

#[allow(clippy::too_many_arguments)]
fn render_biquad(
  scope: &mut v8::PinScope,
  id: u64,
  filter: BiquadKind,
  frequency: u64,
  detune: u64,
  q: u64,
  gain: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let frequency =
    param_block(scope, frequency, origin, quantum, cache, stack, ended);
  let detune = param_block(scope, detune, origin, quantum, cache, stack, ended);
  let q = param_block(scope, q, origin, quantum, cache, stack, ended);
  let gain = param_block(scope, gain, origin, quantum, cache, stack, ended);
  let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
  let mut memory = match take_tail(id) {
    Some(Tail::Biquad(memory)) => memory,
    _ => Vec::new(),
  };
  let block = process::biquad_block(
    &mixed,
    filter,
    &frequency,
    &detune,
    &q,
    &gain,
    rate,
    &mut memory,
  );
  put_tail(id, Tail::Biquad(memory));
  block
}

#[allow(clippy::too_many_arguments)]
fn render_iir(
  scope: &mut v8::PinScope,
  id: u64,
  feedforward: &[f64],
  feedback: &[f64],
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let mut memory = match take_tail(id) {
    Some(Tail::Iir(memory)) => memory,
    _ => Vec::new(),
  };
  let block = process::iir_block(&mixed, feedforward, feedback, &mut memory);
  put_tail(id, Tail::Iir(memory));
  block
}

#[allow(clippy::too_many_arguments)]
fn render_waveshaper(
  scope: &mut v8::PinScope,
  id: u64,
  oversample: u8,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let curve = take_curve(id);
  let mut state = match take_tail(id) {
    Some(Tail::Shape(state)) => state,
    _ => process::ShapeState::default(),
  };
  let block =
    process::shape_block(&mixed, curve.as_deref(), oversample, &mut state);
  if let Some(curve) = curve {
    put_curve(id, curve);
  }
  put_tail(id, Tail::Shape(state));
  block
}

#[allow(clippy::too_many_arguments)]
fn render_panner(
  scope: &mut v8::PinScope,
  id: u64,
  position: [u64; 3],
  orientation: [u64; 3],
  distance: DistanceModel,
  ref_distance: f64,
  max_distance: f64,
  rolloff: f64,
  cone_inner: f64,
  cone_outer: f64,
  cone_gain: f64,
  model: PanningModel,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let mut source = Vec::with_capacity(6);
  for param in position.into_iter().chain(orientation) {
    source.push(param_block(
      scope, param, origin, quantum, cache, stack, ended,
    ));
  }
  let listener = listener_curves(
    scope,
    context_of(id).unwrap_or(0),
    origin,
    quantum,
    cache,
    stack,
    ended,
  );
  let source_position: [&[f64]; 3] = [&source[0], &source[1], &source[2]];
  let source_orientation: [&[f64]; 3] = [&source[3], &source[4], &source[5]];
  let listener_position: [&[f64]; 3] =
    [&listener[0], &listener[1], &listener[2]];
  let listener_forward: [&[f64]; 3] =
    [&listener[3], &listener[4], &listener[5]];
  let listener_up: [&[f64]; 3] = [&listener[6], &listener[7], &listener[8]];
  match model {
    PanningModel::EqualPower => process::panner_block(
      &mixed,
      source_position,
      source_orientation,
      listener_position,
      listener_forward,
      listener_up,
      distance,
      ref_distance,
      max_distance,
      rolloff,
      cone_inner,
      cone_outer,
      cone_gain,
    ),
    PanningModel::Hrtf => {
      let mut state = match take_tail(id) {
        Some(Tail::Hrtf(state)) => state,
        _ => process::HrtfState::default(),
      };
      let block = process::hrtf_block(
        &mixed,
        source_position,
        source_orientation,
        listener_position,
        listener_forward,
        listener_up,
        distance,
        ref_distance,
        max_distance,
        rolloff,
        cone_inner,
        cone_outer,
        cone_gain,
        &mut state,
      );
      put_tail(id, Tail::Hrtf(state));
      block
    }
  }
}

fn listener_curves(
  scope: &mut v8::PinScope,
  context: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Vec<Vec<f64>> {
  let Some((position, forward, up)) = listener_params(context) else {
    return vec![
      vec![0.0; quantum],
      vec![0.0; quantum],
      vec![0.0; quantum],
      vec![0.0; quantum],
      vec![0.0; quantum],
      vec![-1.0; quantum],
      vec![0.0; quantum],
      vec![1.0; quantum],
      vec![0.0; quantum],
    ];
  };
  let mut curves = Vec::with_capacity(9);
  for param in position.into_iter().chain(forward).chain(up) {
    curves.push(param_block(
      scope, param, origin, quantum, cache, stack, ended,
    ));
  }
  curves
}

#[allow(clippy::too_many_arguments)]
fn render_stereo_panner(
  scope: &mut v8::PinScope,
  id: u64,
  pan: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let pan = param_block(scope, pan, origin, quantum, cache, stack, ended);
  process::stereo_pan_block(&mixed, &pan)
}

fn render_convolver(
  scope: &mut v8::PinScope,
  id: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let input_active = inputs_active(id, origin, quantum);
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let Some(Tail::Convolver {
    kernels,
    mut history,
    mut mono,
    scale,
    remain,
  }) = take_tail(id)
  else {
    return if input_active {
      vec![vec![0.0; quantum]; mixed.len().max(1)]
    } else {
      inactive_block()
    };
  };
  let kernel = kernels.iter().map(Vec::len).max().unwrap_or(0) as u64;
  let (active, remain) =
    process::convolver_activity(input_active, remain, kernel, quantum as u64);
  let speakers = NODES.with(|nodes| {
    nodes.borrow().get(&id).is_some_and(|node| {
      matches!(node.interpretation, Interpretation::Speakers)
    })
  });
  let block = if active {
    let mut block = process::convolve_block(
      &mixed,
      &kernels,
      &mut history,
      &mut mono,
      speakers,
      input_active,
      quantum,
    );
    for channel in &mut block {
      for sample in channel.iter_mut() {
        *sample *= scale;
      }
    }
    block
  } else {
    inactive_block()
  };
  put_tail(
    id,
    Tail::Convolver {
      kernels,
      history,
      mono,
      scale,
      remain,
    },
  );
  block
}

#[allow(clippy::too_many_arguments)]
fn render_dynamics(
  scope: &mut v8::PinScope,
  id: u64,
  threshold: u64,
  knee: u64,
  ratio: u64,
  attack: u64,
  release: u64,
  makeup: u64,
  automatic: bool,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let threshold =
    param_block(scope, threshold, origin, quantum, cache, stack, ended);
  let knee = param_block(scope, knee, origin, quantum, cache, stack, ended);
  let ratio = param_block(scope, ratio, origin, quantum, cache, stack, ended);
  let attack = param_block(scope, attack, origin, quantum, cache, stack, ended);
  let release =
    param_block(scope, release, origin, quantum, cache, stack, ended);
  let makeup_db =
    param_block(scope, makeup, origin, quantum, cache, stack, ended);
  let threshold = head(&threshold, -24.0);
  let knee = head(&knee, 30.0);
  let ratio = head(&ratio, 12.0);
  let attack = head(&attack, 0.003);
  let release = head(&release, 0.25);
  let makeup = if automatic {
    let db = process::automatic_makeup_db(threshold, knee, ratio);
    set_intrinsic(makeup, db);
    process::automatic_makeup_linear(threshold, knee, ratio)
  } else {
    process::db_to_lin(head(&makeup_db, 0.0))
  };
  let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
  let mut state = match take_tail(id) {
    Some(Tail::Compressor(state)) => state,
    _ => process::CompressorState::default(),
  };
  let block = process::compress_block(
    &mixed, threshold, knee, ratio, attack, release, makeup, rate, &mut state,
  );
  put_tail(id, Tail::Compressor(state));
  block
}

#[allow(clippy::too_many_arguments)]
fn render_analyser(
  scope: &mut v8::PinScope,
  id: u64,
  fft_size: u32,
  smoothing: f64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let mono = process::downmix_mono(&mixed, quantum);
  let mut state = match take_tail(id) {
    Some(Tail::Analyser(state)) => state,
    _ => process::analyser_reset(fft_size as usize),
  };
  process::analyser_process(&mut state, &mono, smoothing);
  put_tail(id, Tail::Analyser(state));
  mixed
}

fn render_merger(
  scope: &mut v8::PinScope,
  id: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Block {
  let inputs = node_info(id).map(|info| info.inputs).unwrap_or(1);
  // Pull every input even when none is playing, so a source still reaches
  // `ended`. The channel count is the input count only while one is active.
  let active = inputs_active(id, origin, quantum);
  let mut output = Vec::with_capacity(inputs as usize);
  for input in 0..inputs {
    let mixed =
      mix_inputs(scope, id, input, origin, quantum, cache, stack, ended);
    if !active {
      continue;
    }
    output.push(
      mixed
        .into_iter()
        .next()
        .unwrap_or_else(|| vec![0.0; quantum]),
    );
  }
  if !active || output.is_empty() {
    return inactive_block();
  }
  output
}

fn render_splitter(
  scope: &mut v8::PinScope,
  id: u64,
  origin: u64,
  quantum: usize,
  cache: &mut RenderCache,
  stack: &mut Vec<u64>,
  ended: &mut Vec<u64>,
) -> Vec<Block> {
  let count = node_info(id).map(|info| info.outputs).unwrap_or(1);
  let mixed = mix_inputs(scope, id, 0, origin, quantum, cache, stack, ended);
  let mut outputs = Vec::with_capacity(count as usize);
  for index in 0..count {
    let channel = mixed
      .get(index as usize)
      .cloned()
      .unwrap_or_else(|| vec![0.0; quantum]);
    outputs.push(vec![channel]);
  }
  if outputs.is_empty() {
    outputs.push(silent_block(quantum));
  }
  outputs
}

pub fn buffer_channels(
  scope: &mut v8::PinScope,
  id: u64,
) -> Result<(f64, Vec<Vec<f32>>), Fault> {
  let view = buffer_view(id)
    .ok_or_else(|| Fault::type_("The buffer is not an AudioBuffer"))?;
  let mut channels = Vec::with_capacity(view.channels as usize);
  for index in 0..view.channels {
    channels.push(read_channel(scope, id, index)?);
  }
  Ok((view.rate, channels))
}

pub fn store_listener(
  context: u64,
  position: [u64; 3],
  forward: [u64; 3],
  up: [u64; 3],
  object: v8::Global<v8::Object>,
) {
  LISTENERS.with(|listeners| {
    listeners.borrow_mut().insert(
      context,
      ListenerRecord {
        position,
        forward,
        up,
        object: Child::Pending(object),
      },
    );
  });
}

pub fn listener_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  context: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  LISTENERS
    .with(|listeners| listeners.borrow().get(&context)?.object.local(scope))
}

/// Hands the listener and its params to the context wrapper.
fn adopt_listener(scope: &mut v8::PinScope, context: u64) {
  let Some(listener) = listener_object(scope, context) else {
    return;
  };
  adopt(scope, context, "yuzuko.audioListener", listener);
  if let Some((position, forward, up)) = listener_params(context) {
    for param in position.into_iter().chain(forward).chain(up) {
      hand_over_param(scope, context, listener, param);
    }
  }
  let weak = v8::Weak::new(scope, listener);
  LISTENERS.with(|listeners| {
    if let Some(record) = listeners.borrow_mut().get_mut(&context) {
      record.object = Child::Held(weak);
    }
  });
}

fn listener_params(context: u64) -> Option<([u64; 3], [u64; 3], [u64; 3])> {
  LISTENERS.with(|listeners| {
    listeners
      .borrow()
      .get(&context)
      .map(|listener| (listener.position, listener.forward, listener.up))
  })
}

fn finite_attr(value: f64) -> Result<f64, Fault> {
  if value.is_finite() {
    Ok(value)
  } else {
    Err(Fault::type_("The value is not finite"))
  }
}

pub fn biquad_type_name(id: u64) -> &'static str {
  match cloned_kind(id) {
    Some(Kind::Biquad { filter, .. }) => match filter {
      BiquadKind::Lowpass => "lowpass",
      BiquadKind::Highpass => "highpass",
      BiquadKind::Bandpass => "bandpass",
      BiquadKind::Lowshelf => "lowshelf",
      BiquadKind::Highshelf => "highshelf",
      BiquadKind::Peaking => "peaking",
      BiquadKind::Notch => "notch",
      BiquadKind::Allpass => "allpass",
    },
    _ => "lowpass",
  }
}

pub fn set_biquad_type(id: u64, value: &str) -> Result<(), Fault> {
  // An unrecognized attribute value keeps the previous type. A constructor
  // dictionary still rejects that string with TypeError.
  let filter = match value {
    "lowpass" => BiquadKind::Lowpass,
    "highpass" => BiquadKind::Highpass,
    "bandpass" => BiquadKind::Bandpass,
    "lowshelf" => BiquadKind::Lowshelf,
    "highshelf" => BiquadKind::Highshelf,
    "peaking" => BiquadKind::Peaking,
    "notch" => BiquadKind::Notch,
    "allpass" => BiquadKind::Allpass,
    _ => return Ok(()),
  };
  with_kind(id, |kind| {
    let Kind::Biquad { filter: slot, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *slot = filter;
    Ok(())
  })
}

pub fn biquad_response(
  id: u64,
  probes: &[f32],
) -> Result<(Vec<f32>, Vec<f32>), Fault> {
  let Some(Kind::Biquad {
    filter,
    frequency,
    detune,
    q,
    gain,
  }) = cloned_kind(id)
  else {
    return Err(Fault::type_("Invalid AudioNode"));
  };
  let frequency = param_view(frequency)
    .map(|param| param.value)
    .unwrap_or(350.0);
  let detune = param_view(detune).map(|param| param.value).unwrap_or(0.0);
  let q = param_view(q).map(|param| param.value).unwrap_or(1.0);
  let gain = param_view(gain).map(|param| param.value).unwrap_or(0.0);
  let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
  let mut magnitude = Vec::with_capacity(probes.len());
  let mut phase = Vec::with_capacity(probes.len());
  for probe in probes {
    let (mag, angle) = process::biquad_response_at(
      filter,
      frequency,
      detune,
      q,
      gain,
      rate,
      f64::from(*probe),
    );
    magnitude.push(mag);
    phase.push(angle);
  }
  Ok((magnitude, phase))
}

pub fn iir_response(
  id: u64,
  probes: &[f32],
) -> Result<(Vec<f32>, Vec<f32>), Fault> {
  let Some(Kind::Iir {
    feedforward,
    feedback,
  }) = cloned_kind(id)
  else {
    return Err(Fault::type_("Invalid AudioNode"));
  };
  let rate = context_of(id).and_then(context_rate).unwrap_or(48000.0);
  let mut magnitude = Vec::with_capacity(probes.len());
  let mut phase = Vec::with_capacity(probes.len());
  for probe in probes {
    let (mag, angle) = process::iir_response_at(
      &feedforward,
      &feedback,
      rate,
      f64::from(*probe),
    );
    magnitude.push(mag);
    phase.push(angle);
  }
  Ok((magnitude, phase))
}

pub fn wave_curve(id: u64) -> Option<Vec<f32>> {
  CURVES.with(|curves| curves.borrow().get(&id).cloned())
}

pub fn set_wave_curve(id: u64, curve: Option<Vec<f32>>) -> Result<(), Fault> {
  if let Some(values) = &curve
    && values.len() < 2
  {
    return Err(Fault::dom(
      "InvalidStateError",
      "The curve needs at least two values",
    ));
  }
  with_kind(id, |kind| {
    if !matches!(kind, Kind::WaveShaper { .. }) {
      return Err(Fault::type_("Invalid AudioNode"));
    }
    Ok(())
  })?;
  CURVES.with(|curves| {
    let mut curves = curves.borrow_mut();
    match curve {
      Some(values) => {
        curves.insert(id, values);
      }
      None => {
        curves.remove(&id);
      }
    }
  });
  Ok(())
}

pub fn oversample_name(id: u64) -> &'static str {
  match cloned_kind(id) {
    Some(Kind::WaveShaper { oversample: 2, .. }) => "2x",
    Some(Kind::WaveShaper { oversample: 4, .. }) => "4x",
    _ => "none",
  }
}

pub fn set_oversample(id: u64, mode: &str) -> Result<(), Fault> {
  // An unrecognized attribute value keeps the previous mode. A constructor
  // dictionary still rejects that string with TypeError.
  let factor = match mode {
    "none" => 1,
    "2x" => 2,
    "4x" => 4,
    _ => return Ok(()),
  };
  with_kind(id, |kind| {
    let Kind::WaveShaper { oversample } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *oversample = factor;
    Ok(())
  })
}

pub fn remember_convolver_buffer(
  id: u64,
  object: Option<v8::Global<v8::Object>>,
) {
  CONVOLVER_BUFFERS.with(|buffers| {
    let mut buffers = buffers.borrow_mut();
    match object {
      Some(object) => {
        buffers.insert(id, object);
      }
      None => {
        buffers.remove(&id);
      }
    }
  });
}

pub fn convolver_buffer_object(id: u64) -> Option<v8::Global<v8::Object>> {
  CONVOLVER_BUFFERS.with(|buffers| buffers.borrow().get(&id).cloned())
}

pub fn convolver_normalize(id: u64) -> bool {
  matches!(cloned_kind(id), Some(Kind::Convolver { normalize: true }))
}

pub fn set_convolver_normalize(id: u64, value: bool) -> Result<(), Fault> {
  with_kind(id, |kind| {
    let Kind::Convolver { normalize } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *normalize = value;
    Ok(())
  })
}

pub fn set_convolver_buffer(
  scope: &mut v8::PinScope,
  id: u64,
  buffer: Option<u64>,
) -> Result<(), Fault> {
  let normalize = match cloned_kind(id) {
    Some(Kind::Convolver { normalize }) => normalize,
    _ => return Err(Fault::type_("Invalid AudioNode")),
  };
  let Some(buffer) = buffer else {
    TAILS.with(|tails| {
      let mut tails = tails.borrow_mut();
      if matches!(tails.get(&id), Some(Tail::Convolver { .. })) {
        tails.remove(&id);
      }
    });
    return Ok(());
  };
  let (rate, channels) = buffer_channels(scope, buffer)?;
  // One detached channel acquires as silence for every channel.
  if (0..channels.len() as u32)
    .any(|index| view_is_detached(scope, buffer, index))
  {
    TAILS.with(|tails| {
      let mut tails = tails.borrow_mut();
      if matches!(tails.get(&id), Some(Tail::Convolver { .. })) {
        tails.remove(&id);
      }
    });
    return Ok(());
  }
  if !matches!(channels.len(), 1 | 2 | 4) {
    return Err(Fault::dom(
      "NotSupportedError",
      "The impulse response channel count is not supported",
    ));
  }
  let scale = process::convolver_scale(&channels, rate, normalize);
  let target = context_of(id).and_then(context_rate).unwrap_or(rate);
  // The resampled kernel is held for the life of the node, so it has the
  // length limit of an `AudioBuffer`.
  let longest = channels.iter().map(Vec::len).max().unwrap_or(0);
  if (longest as f64) * target / rate > f64::from(MAX_FRAMES) {
    return Err(Fault::dom(
      "NotSupportedError",
      "The resampled impulse response is too long",
    ));
  }
  let kernels = channels
    .iter()
    .map(|channel| process::resample_linear(channel, rate, target))
    .collect();
  put_tail(
    id,
    Tail::Convolver {
      kernels,
      history: Vec::new(),
      mono: process::MonoConvolve::default(),
      scale,
      remain: 0,
    },
  );
  Ok(())
}

pub fn set_panning_model(id: u64, model: &str) -> Result<(), Fault> {
  let parsed = match model {
    "equalpower" => PanningModel::EqualPower,
    "HRTF" => PanningModel::Hrtf,
    _ => return Ok(()),
  };
  let changed = with_kind(id, |kind| {
    let Kind::Panner { model, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    let changed = *model != parsed;
    *model = parsed;
    Ok(changed)
  })?;
  if changed && parsed != PanningModel::Hrtf {
    TAILS.with(|tails| {
      let mut tails = tails.borrow_mut();
      if matches!(tails.get(&id), Some(Tail::Hrtf(_))) {
        tails.remove(&id);
      }
    });
  }
  Ok(())
}

pub fn panning_model_name(id: u64) -> &'static str {
  match cloned_kind(id) {
    Some(Kind::Panner {
      model: PanningModel::Hrtf,
      ..
    }) => "HRTF",
    _ => "equalpower",
  }
}

pub fn known_sink(sink: &AudioSink) -> Result<(), Fault> {
  match sink {
    AudioSink::None => Ok(()),
    AudioSink::Device(name) if playback::sink_available(name) => Ok(()),
    AudioSink::Device(_) => {
      Err(Fault::dom("NotFoundError", "The audio sink was not found"))
    }
  }
}

/// Accepts a `setSinkId` call on an open realtime context and numbers it for
/// [`apply_sink`].
pub fn request_sink(id: u64) -> Result<u64, Fault> {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    if !context.realtime {
      return Err(Fault::type_("Invalid AudioContext"));
    }
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    context.sink_requested += 1;
    Ok(context.sink_requested)
  })
}

/// Selects the sink of the call numbered `request`, unless a later call has
/// already selected one.
pub fn apply_sink(id: u64, request: u64, sink: AudioSink) -> Result<(), Fault> {
  CONTEXTS.with(|contexts| {
    let mut contexts = contexts.borrow_mut();
    let Some(context) = contexts.get_mut(&id) else {
      return Err(Fault::type_("Invalid AudioContext"));
    };
    if context.state == RunState::Closed {
      return Err(Fault::dom("InvalidStateError", "The context is closed"));
    }
    if request > context.sink_applied {
      context.sink = sink;
      context.sink_applied = request;
    }
    Ok(())
  })
}

pub fn distance_model_name(id: u64) -> &'static str {
  match cloned_kind(id) {
    Some(Kind::Panner {
      distance: DistanceModel::Linear,
      ..
    }) => "linear",
    Some(Kind::Panner {
      distance: DistanceModel::Exponential,
      ..
    }) => "exponential",
    _ => "inverse",
  }
}

pub fn set_distance_model(id: u64, model: &str) -> Result<(), Fault> {
  let distance = match model {
    "linear" => DistanceModel::Linear,
    "inverse" => DistanceModel::Inverse,
    "exponential" => DistanceModel::Exponential,
    _ => return Ok(()),
  };
  with_kind(id, |kind| {
    let Kind::Panner { distance: slot, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *slot = distance;
    Ok(())
  })
}

fn panner_value(
  id: u64,
  read: impl FnOnce(&Kind) -> Option<f64>,
  fallback: f64,
) -> f64 {
  cloned_kind(id).as_ref().and_then(read).unwrap_or(fallback)
}

pub fn ref_distance(id: u64) -> f64 {
  panner_value(
    id,
    |kind| match kind {
      Kind::Panner { ref_distance, .. } => Some(*ref_distance),
      _ => None,
    },
    1.0,
  )
}

pub fn set_ref_distance(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  if value < 0.0 {
    return Err(Fault::range("The reference distance is negative"));
  }
  with_kind(id, |kind| {
    let Kind::Panner { ref_distance, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *ref_distance = value;
    Ok(())
  })
}

pub fn max_distance(id: u64) -> f64 {
  panner_value(
    id,
    |kind| match kind {
      Kind::Panner { max_distance, .. } => Some(*max_distance),
      _ => None,
    },
    10000.0,
  )
}

pub fn set_max_distance(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  if value <= 0.0 {
    return Err(Fault::range("The maximum distance is not positive"));
  }
  with_kind(id, |kind| {
    let Kind::Panner { max_distance, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *max_distance = value;
    Ok(())
  })
}

pub fn rolloff(id: u64) -> f64 {
  panner_value(
    id,
    |kind| match kind {
      Kind::Panner { rolloff, .. } => Some(*rolloff),
      _ => None,
    },
    1.0,
  )
}

pub fn set_rolloff(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  if value < 0.0 {
    return Err(Fault::range("The rolloff factor is negative"));
  }
  with_kind(id, |kind| {
    let Kind::Panner { rolloff, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *rolloff = value;
    Ok(())
  })
}

pub fn cone_inner(id: u64) -> f64 {
  panner_value(
    id,
    |kind| match kind {
      Kind::Panner { cone_inner, .. } => Some(*cone_inner),
      _ => None,
    },
    360.0,
  )
}

pub fn set_cone_inner(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  with_kind(id, |kind| {
    let Kind::Panner { cone_inner, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *cone_inner = value;
    Ok(())
  })
}

pub fn cone_outer(id: u64) -> f64 {
  panner_value(
    id,
    |kind| match kind {
      Kind::Panner { cone_outer, .. } => Some(*cone_outer),
      _ => None,
    },
    360.0,
  )
}

pub fn set_cone_outer(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  with_kind(id, |kind| {
    let Kind::Panner { cone_outer, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *cone_outer = value;
    Ok(())
  })
}

pub fn cone_gain(id: u64) -> f64 {
  panner_value(
    id,
    |kind| match kind {
      Kind::Panner { cone_gain, .. } => Some(*cone_gain),
      _ => None,
    },
    0.0,
  )
}

pub fn set_cone_gain(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  if !(0.0..=1.0).contains(&value) {
    return Err(Fault::dom(
      "InvalidStateError",
      "The cone outer gain is out of range",
    ));
  }
  with_kind(id, |kind| {
    let Kind::Panner { cone_gain, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *cone_gain = value;
    Ok(())
  })
}

pub fn reset_analyser(id: u64, fft_size: u32) {
  put_tail(
    id,
    Tail::Analyser(process::analyser_reset(fft_size as usize)),
  );
}

pub fn fft_size(id: u64) -> u32 {
  match cloned_kind(id) {
    Some(Kind::Analyser { fft_size, .. }) => fft_size,
    _ => 2048,
  }
}

pub fn set_fft_size(id: u64, size: u32) -> Result<(), Fault> {
  if !size.is_power_of_two() || !(32..=32768).contains(&size) {
    return Err(Fault::dom(
      "IndexSizeError",
      "The FFT size is not supported",
    ));
  }
  with_kind(id, |kind| {
    let Kind::Analyser { fft_size, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *fft_size = size;
    Ok(())
  })?;
  reset_analyser(id, size);
  Ok(())
}

pub fn min_decibels(id: u64) -> f64 {
  match cloned_kind(id) {
    Some(Kind::Analyser { min_decibels, .. }) => min_decibels,
    _ => -100.0,
  }
}

pub fn set_min_decibels(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  with_kind(id, |kind| {
    let Kind::Analyser {
      min_decibels,
      max_decibels,
      ..
    } = kind
    else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if value >= *max_decibels {
      return Err(Fault::dom("IndexSizeError", "The decibel range is invalid"));
    }
    *min_decibels = value;
    Ok(())
  })
}

pub fn max_decibels(id: u64) -> f64 {
  match cloned_kind(id) {
    Some(Kind::Analyser { max_decibels, .. }) => max_decibels,
    _ => -30.0,
  }
}

pub fn set_max_decibels(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  with_kind(id, |kind| {
    let Kind::Analyser {
      min_decibels,
      max_decibels,
      ..
    } = kind
    else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    if value <= *min_decibels {
      return Err(Fault::dom("IndexSizeError", "The decibel range is invalid"));
    }
    *max_decibels = value;
    Ok(())
  })
}

pub fn smoothing(id: u64) -> f64 {
  match cloned_kind(id) {
    Some(Kind::Analyser { smoothing, .. }) => smoothing,
    _ => 0.8,
  }
}

pub fn set_smoothing(id: u64, value: f64) -> Result<(), Fault> {
  let value = finite_attr(value)?;
  if !(0.0..=1.0).contains(&value) {
    return Err(Fault::dom(
      "IndexSizeError",
      "The smoothing constant is out of range",
    ));
  }
  with_kind(id, |kind| {
    let Kind::Analyser { smoothing, .. } = kind else {
      return Err(Fault::type_("Invalid AudioNode"));
    };
    *smoothing = value;
    Ok(())
  })
}

pub fn analyser_time(id: u64) -> Vec<f32> {
  let fft = fft_size(id) as usize;
  TAILS.with(|tails| match tails.borrow().get(&id) {
    Some(Tail::Analyser(state)) => {
      process::time_domain(&state.ring, state.write, state.count)
    }
    _ => vec![0.0; fft],
  })
}

pub fn analyser_magnitudes(id: u64) -> Vec<f32> {
  let bins = fft_size(id) as usize / 2;
  TAILS.with(|tails| match tails.borrow().get(&id) {
    Some(Tail::Analyser(state)) => state.mag.clone(),
    _ => vec![0.0; bins],
  })
}

pub fn compressor_reduction(id: u64) -> f32 {
  TAILS.with(|tails| match tails.borrow().get(&id) {
    Some(Tail::Compressor(state)) => state.reduction,
    _ => 0.0,
  })
}

#[cfg(test)]
mod tests {
  #[test]
  fn a_frame_time_multiplies_back_to_its_frame() {
    for rate in [8000.0, 44100.0, 48000.0, 96000.0] {
      for quanta in 0..100_000_u64 {
        let frame = quanta * 128;
        let seconds = super::frame_seconds(frame, rate);
        assert_eq!((seconds * rate).floor(), frame as f64, "{frame} {rate}");
      }
    }
  }

  use super::{
    Fault, cancel_and_hold_at_time, cancel_scheduled_values,
    exponential_ramp_to_value_at_time, insert_param,
    linear_ramp_to_value_at_time, set_param_value, set_target_at_time,
    set_value_at_time, set_value_curve_at_time, value_at,
  };

  fn sample(id: u64, time: f64) -> f64 {
    let (intrinsic, events) = super::PARAMS.with(|params| {
      let params = params.borrow();
      let param = params.get(&id).expect("param");
      (param.value, param.events.clone())
    });
    value_at(intrinsic, &events, time)
  }

  fn fault_name(result: Result<(), Fault>) -> String {
    match result {
      Ok(()) => "ok".to_string(),
      Err(Fault::Type(_)) => "TypeError".to_string(),
      Err(Fault::Range(_)) => "RangeError".to_string(),
      Err(Fault::Dom(name, _)) => name,
      Err(Fault::Thrown(_)) => "thrown".to_string(),
    }
  }

  fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
  }

  fn param(id: u64) {
    insert_param(id, 1, 1.0, 1.0, f32::MIN as f64, f32::MAX as f64, true);
  }

  #[test]
  fn linear_and_exponential_ramps_sample_the_midpoint() {
    super::clear();
    param(1);
    set_value_at_time(1, 0.0, 0.0).unwrap();
    linear_ramp_to_value_at_time(1, 1.0, 1.0).unwrap();
    near(sample(1, 0.5), 0.5);

    param(2);
    set_value_at_time(2, 1.0, 0.0).unwrap();
    exponential_ramp_to_value_at_time(2, 2.0, 1.0).unwrap();
    near(sample(2, 0.5), 2f64.sqrt());
  }

  #[test]
  fn set_target_uses_the_value_captured_at_its_start() {
    super::clear();
    param(3);
    set_value_at_time(3, 0.0, 0.0).unwrap();
    set_target_at_time(3, 1.0, 1.0, 0.5).unwrap();
    near(sample(3, 1.0), 0.0);
    near(sample(3, 1.5), 1.0 - (-1.0f64).exp());
  }

  #[test]
  fn curve_interpolates_and_then_holds_the_last_sample() {
    super::clear();
    param(4);
    set_value_curve_at_time(4, vec![0.0, 1.0], 0.0, 1.0).unwrap();
    near(sample(4, 0.0), 0.0);
    near(sample(4, 0.5), 0.5);
    near(sample(4, 1.0), 1.0);
  }

  #[test]
  fn cancel_removes_future_events_and_hold_keeps_the_partial_ramp() {
    super::clear();
    param(5);
    set_value_at_time(5, 1.0, 0.0).unwrap();
    set_value_at_time(5, 5.0, 1.0).unwrap();
    cancel_scheduled_values(5, 0.5).unwrap();
    near(sample(5, 0.0), 1.0);
    near(sample(5, 2.0), 1.0);

    param(6);
    set_value_at_time(6, 0.0, 0.0).unwrap();
    linear_ramp_to_value_at_time(6, 1.0, 1.0).unwrap();
    cancel_and_hold_at_time(6, 0.5).unwrap();
    near(sample(6, 0.25), 0.25);
    near(sample(6, 0.5), 0.5);
    near(sample(6, 0.75), 0.5);
  }

  #[test]
  fn a_ramp_without_an_earlier_event_inserts_the_current_value() {
    super::clear();
    param(7);
    linear_ramp_to_value_at_time(7, 3.0, 1.0).unwrap();
    near(sample(7, 0.0), 1.0);
    near(sample(7, 1.0), 3.0);
    assert_eq!(
      fault_name(exponential_ramp_to_value_at_time(7, 0.0, 2.0)),
      "RangeError"
    );
    assert_eq!(
      fault_name(exponential_ramp_to_value_at_time(7, 1e-100, 2.0)),
      "RangeError"
    );
    set_value_at_time(7, 2.0, 1.0).unwrap();
    exponential_ramp_to_value_at_time(7, -3.0, 2.0).unwrap();
    near(sample(7, 1.5), 2.0);
    near(sample(7, 2.0), -3.0);
    set_target_at_time(7, 1.0, 2.5, 0.0).unwrap();
    near(sample(7, 2.5), 1.0);
    assert_eq!(fault_name(set_value_at_time(7, 1.0, f64::NAN)), "TypeError");
    assert_eq!(
      fault_name(set_value_curve_at_time(7, vec![1.0], 3.0, 1.0)),
      "InvalidStateError"
    );
    set_value_curve_at_time(7, vec![0.0, 1.0], 4.0, 1.0).unwrap();
    assert_eq!(
      fault_name(set_value_curve_at_time(7, vec![0.0, 1.0], 4.0, 1.0)),
      "NotSupportedError"
    );
    assert_eq!(
      fault_name(set_value_at_time(7, 1.0, 4.5)),
      "NotSupportedError"
    );
  }

  #[test]
  fn assigning_value_changes_the_intrinsic_and_nan_does_not() {
    super::clear();
    param(8);
    set_param_value(8, f64::NAN).unwrap();
    near(sample(8, 0.0), 1.0);
    set_param_value(8, 0.25).unwrap();
    cancel_scheduled_values(8, 0.0).unwrap();
    near(sample(8, 0.0), 0.25);
  }

  #[test]
  fn a_value_outside_the_nominal_range_stays_on_the_timeline() {
    super::clear();
    insert_param(9, 1, 350.0, 350.0, 0.0, 1000.0, true);
    set_param_value(9, -10.0).unwrap();
    // The event keeps -10. The getter clamps to minValue.
    near(sample(9, 0.0), -10.0);
    near(super::param_view(9).expect("param").value, 0.0);
    set_value_at_time(9, -10.0, 1.0).unwrap();
    near(sample(9, 1.0), -10.0);
  }

  #[test]
  fn future_starts_stay_on_the_wall_clock_while_the_head_is_paused() {
    // The head has rendered 0.10s and then paused. The wall clock is at
    // 0.18s. Two slices 32ms apart must keep that gap.
    let first = super::map_scheduled_when(true, 0.256, 0.180, 0.100);
    let second = super::map_scheduled_when(true, 0.288, 0.213, 0.100);
    near(first, 0.256);
    near(second, 0.288);
    near(second - first, 0.032);

    // `start(currentTime)` while the head is behind plays on that head.
    near(super::map_scheduled_when(true, 0.200, 0.200, 0.050), 0.050);
    // The same call while the head is ahead keeps the wall time. The
    // caller clamps it onto the sample being rendered.
    near(super::map_scheduled_when(true, 0.200, 0.200, 0.300), 0.200);
    // Offline time is already the render clock.
    near(super::map_scheduled_when(false, 0.256, 0.180, 0.100), 0.256);
  }

  #[test]
  fn a_rendered_param_matches_a_float_sample() {
    let value = super::apply_param(0.0, 0.1, 0.0, -1.0e9, 1.0e9);
    assert_eq!(value, f64::from(0.1f32));
    let audio = f64::from(0.1f32);
    let summed = super::apply_param(1.0, audio, 0.0, -1.0e9, 1.0e9);
    assert_eq!(summed, f64::from((1.0 + audio) as f32));
  }

  #[test]
  fn a_linear_ramp_matches_a_connected_float() {
    // At 0.32 of the ramp, `f64(1 + t)` and `f64(1 + f32(t))` diverge.
    let time = 0.08;
    let end = 0.25;
    let reference = super::rendered_value(
      1.0,
      &[
        super::AutomationEvent {
          time: 0.0,
          kind: super::EventKind::SetValue { value: 1.0 },
        },
        super::AutomationEvent {
          time: end,
          kind: super::EventKind::LinearRamp { value: 2.0 },
        },
      ],
      time,
    );
    let offset = super::rendered_value(
      0.0,
      &[
        super::AutomationEvent {
          time: 0.0,
          kind: super::EventKind::SetValue { value: 0.0 },
        },
        super::AutomationEvent {
          time: end,
          kind: super::EventKind::LinearRamp { value: 1.0 },
        },
      ],
      time,
    );
    let connected =
      super::apply_param(1.0, offset, 1.0, f32::MIN as f64, f32::MAX as f64);
    assert_eq!(reference, connected);
    let wide = super::value_at(
      1.0,
      &[
        super::AutomationEvent {
          time: 0.0,
          kind: super::EventKind::SetValue { value: 1.0 },
        },
        super::AutomationEvent {
          time: end,
          kind: super::EventKind::LinearRamp { value: 2.0 },
        },
      ],
      time,
    );
    assert_ne!(f64::from(wide as f32), reference);
  }

  #[test]
  fn a_fractional_start_waits_for_the_next_sample() {
    let rate = 32768.0;
    let exact = super::sample_frame(33.1 / rate, rate);
    near(exact, 33.1);
    assert_eq!(super::ceil_frame(exact), 34);
    assert!((exact.ceil() - exact - 0.9).abs() < 1e-9);

    // `frame / rate * rate` can miss an integer. That time stays on the sample.
    let boundary = super::sample_frame(180.0 / 48000.0, 48000.0);
    assert_eq!(boundary, 180.0);
    assert_eq!(super::ceil_frame(boundary), 180);
  }

  #[test]
  fn the_sample_after_the_buffer_continues_the_last_slope() {
    let data = [0.0f32, 1.0, 3.0];
    let mid = super::interpolate(&data, 1.5, None);
    assert!((mid - 2.0).abs() < 1e-6);
    let extended = super::interpolate(&data, 2.5, None);
    assert!((extended - 4.0).abs() < 1e-6);
    assert_eq!(super::interpolate(&data, 2.0, None), 3.0);
  }

  fn started(stop: Option<u64>) -> super::Play {
    super::Play {
      started: true,
      start_frame: 0,
      stop_frame: stop,
      position: 0.0,
      played: 0.0,
      duration: None,
      cued: false,
      entered_loop: false,
      loop_origin: 0.0,
      start_lead: 0.0,
    }
  }

  #[test]
  fn a_source_that_is_not_playing_outputs_no_channels() {
    let stopped = super::render_oscillator(
      started(Some(0)),
      &super::Wave::Sine,
      &[440.0; 128],
      &[0.0; 128],
      48000.0,
      0,
      128,
    );
    assert!(stopped.0.is_empty());
    let playing = super::render_oscillator(
      started(None),
      &super::Wave::Sine,
      &[440.0; 128],
      &[0.0; 128],
      48000.0,
      0,
      128,
    );
    assert_eq!(playing.0.len(), 1);

    let idle = super::render_constant(super::Play::idle(), &[1.0; 128], 0, 128);
    assert!(idle.0.is_empty());
    let held = super::render_constant(started(None), &[1.0; 128], 0, 128);
    assert_eq!(held.0.len(), 1);
    assert_eq!(held.0[0][0], 1.0);

    let pcm = vec![vec![0.25; 131]; 7];
    let rate = &[1.0; 128];
    let detune = &[0.0; 128];
    let (block, _, stop) = super::render_buffer_source(
      started(Some(0)),
      Some((8000.0, pcm.as_slice())),
      rate,
      detune,
      8000.0,
      false,
      0.0,
      0.0,
      0,
      128,
    );
    assert!(block.is_empty());
    assert!(stop);
    let (block, _, _) = super::render_buffer_source(
      started(None),
      Some((8000.0, pcm.as_slice())),
      rate,
      detune,
      8000.0,
      false,
      0.0,
      0.0,
      0,
      128,
    );
    assert_eq!(block.len(), 7);
    assert_eq!(block[0][0], 0.25);
  }

  #[test]
  fn offline_chunks_round_up_and_then_trim() {
    let quantum = 256;
    assert_eq!(
      super::chunk_frames(None, quantum, Some(1000), 0).unwrap(),
      1000
    );
    assert_eq!(
      super::chunk_frames(None, quantum, None, 0).unwrap(),
      quantum
    );
    assert_eq!(
      super::chunk_frames(Some(300), quantum, None, 0).unwrap(),
      512
    );
    assert_eq!(
      super::chunk_frames(Some(300), quantum, Some(1000), 0).unwrap(),
      512
    );
    assert_eq!(
      super::chunk_frames(Some(300), quantum, Some(1000), 512).unwrap(),
      488
    );
    assert_eq!(
      super::chunk_frames(Some(256), quantum, Some(1000), 768).unwrap(),
      232
    );
    assert!(super::chunk_frames(Some(300), quantum, Some(1000), 1000).is_err());
  }

  #[test]
  fn playback_stats_publish_once_a_second_and_once_a_task() {
    use std::time::Duration;

    let start = super::Instant::now();
    let mut stats = super::PlaybackStats::new(start, true);
    assert!(stats.consider(start, 0.0, None));
    assert_eq!(stats.total, 0.0);
    assert!(!stats.consider(start + Duration::from_millis(1500), 0.1, None));
    assert_eq!(stats.total, 0.0);
    stats.fresh = false;
    assert!(stats.consider(start + Duration::from_millis(500), 0.1, None));
    assert_eq!(stats.total, 0.0);
    stats.fresh = false;
    assert!(stats.consider(
      start + Duration::from_millis(1500),
      0.1,
      Some((5.0, 3)),
    ));
    assert!((stats.total - 1.5).abs() < 1e-6);
    assert!((stats.underrun - 1.5).abs() < 1e-6);
    assert_eq!(stats.events, 3);
    assert_eq!(stats.minimum, 0.1);
    assert_eq!(stats.maximum, 0.1);
    assert!((stats.average - 0.1).abs() < 1e-9);
    let published = stats.total;
    assert!(!stats.consider(
      start + Duration::from_millis(3000),
      0.2,
      Some((0.2, 1)),
    ));
    assert_eq!(stats.total, published);
    stats.fresh = false;
    assert!(stats.consider(
      start + Duration::from_millis(3000),
      0.2,
      Some((0.2, 1)),
    ));
    assert!((stats.total - 3.0).abs() < 1e-6);
    assert!(stats.total > published);
    assert_eq!(stats.minimum, 0.1);
    assert_eq!(stats.maximum, 0.2);
    assert!((stats.average - 0.15).abs() < 1e-9);
    assert!((stats.underrun - 0.2).abs() < 1e-9);
    assert_eq!(stats.events, 1);
    stats.reset_latency(0.05);
    assert!((stats.total - 3.0).abs() < 1e-6);
    assert_eq!(stats.underrun, 0.2);
    assert_eq!(stats.minimum, 0.05);
    assert_eq!(stats.maximum, 0.05);
    assert!((stats.average - 0.05).abs() < 1e-9);
    assert!(stats.fresh);
  }

  #[test]
  fn playback_stats_park_while_suspended() {
    use std::time::Duration;

    let start = super::Instant::now();
    let mut stats = super::PlaybackStats::new(start, true);
    stats.park(start + Duration::from_millis(400));
    assert!(stats.consider(start + Duration::from_secs(2), 0.0, None));
    assert!((stats.total - 0.4).abs() < 1e-6);
    stats.fresh = false;
    let resume = start + Duration::from_secs(2);
    stats.start(resume);
    assert!(stats.consider(resume + Duration::from_millis(1500), 0.0, None));
    assert!((stats.total - 1.9).abs() < 1e-6);
  }
}

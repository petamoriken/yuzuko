//! Realtime playback for `AudioContext`.
//!
//! The graph renders on the isolate thread. The device callback only copies
//! the ring and must not call V8, and it must not notify while holding the
//! ring mutex. `YUZUKO_AUDIO_TIMER` skips the device so the timer fallback
//! can run on a machine that has a speaker. `YUZUKO_AUDIO_UNDERRUN` prints
//! `audio-underrun` with the count of device frames that were silence
//! because the ring was empty.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const HIGH_SECONDS: f64 = 0.1;
/// The device asks for a refill below this level. The graph renders on the
/// isolate thread, which a video keyframe and the next frame can hold for
/// about 60 ms, so most of the ring is still full when the request is made.
const REFILL_SECONDS: f64 = 0.08;
const LOW_SECONDS: f64 = 0.02;
const OUTPUT_LATENCY: f64 = HIGH_SECONDS;

pub(crate) enum Pace {
  /// The ring has less than the low watermark. The device will underrun
  /// unless the next refill runs ahead of other jobs.
  Starved,
  /// The ring is at or above the low watermark and below the high one.
  Immediate,
  Wait,
  Timer,
}

struct Ring {
  data: Vec<f32>,
  channels: usize,
  capacity: usize,
  read: usize,
  filled: usize,
}

impl Ring {
  fn new(capacity: usize, channels: usize) -> Self {
    let capacity = capacity.max(1);
    Self {
      data: vec![0.0; capacity * channels],
      channels,
      capacity,
      read: 0,
      filled: 0,
    }
  }

  fn push(&mut self, interleaved: &[f32]) {
    let channels = self.channels;
    if channels == 0 {
      return;
    }
    let mut frames = interleaved.len() / channels;
    let free = self.capacity.saturating_sub(self.filled);
    if frames > free {
      frames = free;
    }
    for frame in 0..frames {
      let dest = (self.read + self.filled) % self.capacity;
      let src = frame * channels;
      let base = dest * channels;
      self.data[base..base + channels]
        .copy_from_slice(&interleaved[src..src + channels]);
      self.filled += 1;
    }
  }

  fn pop_frame(&mut self, out: &mut [f32]) -> bool {
    let channels = self.channels;
    if self.filled == 0 || out.len() < channels || channels == 0 {
      return false;
    }
    let base = self.read * channels;
    out[..channels].copy_from_slice(&self.data[base..base + channels]);
    self.read = (self.read + 1) % self.capacity;
    self.filled -= 1;
    true
  }
}

struct Resampler {
  tail: Vec<f32>,
  cursor: f64,
}

impl Resampler {
  fn new() -> Self {
    Self {
      tail: Vec::new(),
      cursor: 0.0,
    }
  }
}

struct Device {
  stream: cpal::Stream,
  ring: Arc<Mutex<Ring>>,
  wake: Arc<Mutex<Option<yuzuko_core::Listen>>>,
  failed: Arc<AtomicBool>,
  playing: bool,
  primed: bool,
  channels: usize,
  rate: u32,
  high: usize,
  refill: usize,
  low: usize,
}

/// Silence the device callback played. The callback only updates these
/// atomics. `playbackStats` reads them on the isolate thread.
struct UnderrunMeter {
  frames: AtomicU64,
  events: AtomicU64,
  rate: AtomicU32,
  /// The previous callback ended inside an underrun. A continuous run is
  /// one event.
  in_run: AtomicBool,
}

impl UnderrunMeter {
  fn new() -> Self {
    Self {
      frames: AtomicU64::new(0),
      events: AtomicU64::new(0),
      rate: AtomicU32::new(0),
      in_run: AtomicBool::new(false),
    }
  }
}

/// A device that its own thread is opening.
#[derive(Default)]
struct Opening {
  /// What the thread opened. `None` until it is done.
  device: Option<Option<Device>>,
  /// The pump that waits for it, and the generation it renders.
  waiting: Option<(u64, yuzuko_core::Listen)>,
}

struct Play {
  device: Option<Device>,
  opening: Option<Arc<Mutex<Opening>>>,
  latency: f64,
  resampler: Resampler,
  timer: Option<i32>,
  meter: Arc<UnderrunMeter>,
}

std::thread_local! {
  static PLAY: std::cell::RefCell<std::collections::HashMap<u64, Play>> =
    std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn clear() {
  PLAY.with(|slot| slot.borrow_mut().clear());
}

pub(crate) fn output_latency(id: u64) -> f64 {
  PLAY.with(|slot| {
    slot
      .borrow()
      .get(&id)
      .map(|play| play.latency)
      .unwrap_or(0.0)
  })
}

/// Device silence since `ensure`, in seconds, and the number of continuous
/// runs. `None` before playback starts and after `stop`.
pub(crate) fn underrun_stats(id: u64) -> Option<(f64, u32)> {
  PLAY.with(|slot| {
    let plays = slot.borrow();
    let play = plays.get(&id)?;
    let frames = play.meter.frames.load(Ordering::Relaxed);
    let events = play.meter.events.load(Ordering::Relaxed);
    let rate = play.meter.rate.load(Ordering::Relaxed);
    let duration = if rate == 0 {
      0.0
    } else {
      frames as f64 / f64::from(rate)
    };
    let events = u32::try_from(events).unwrap_or(u32::MAX);
    Some((duration, events))
  })
}

/// Starts playback of the context. `false` while the device is being opened:
/// the graph does not render until [`await_open`] wakes the pump.
pub(crate) fn ensure(
  id: u64,
  rate: f64,
  quantum: u32,
  sink: Option<&str>,
) -> bool {
  PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    if let Some(play) = plays.get_mut(&id) {
      return finish_open(play);
    }
    let meter = Arc::new(UnderrunMeter::new());
    let opening = match sink {
      Some(name) if !timer_only() => {
        open_later(rate, quantum, name.to_string(), Arc::clone(&meter))
      }
      _ => None,
    };
    let ready = opening.is_none();
    plays.insert(
      id,
      Play {
        device: None,
        opening,
        latency: 0.0,
        resampler: Resampler::new(),
        timer: None,
        meter,
      },
    );
    ready
  })
}

/// Whether playback of the context has started, on a device or on the timer.
pub(crate) fn is_open(id: u64) -> bool {
  PLAY.with(|slot| {
    slot
      .borrow()
      .get(&id)
      .is_some_and(|play| play.opening.is_none())
  })
}

/// Takes the device when its thread is done with it.
fn finish_open(play: &mut Play) -> bool {
  let Some(opening) = &play.opening else {
    return true;
  };
  let Some(device) = lock_opening(opening).device.take() else {
    return false;
  };
  play.latency = if device.is_some() {
    OUTPUT_LATENCY
  } else {
    0.0
  };
  play.device = device;
  play.opening = None;
  true
}

/// Opening a device takes tens of milliseconds, and more over Bluetooth.
fn open_later(
  rate: f64,
  quantum: u32,
  sink: String,
  meter: Arc<UnderrunMeter>,
) -> Option<Arc<Mutex<Opening>>> {
  let opening = Arc::new(Mutex::new(Opening::default()));
  let output = Arc::clone(&opening);
  std::thread::Builder::new()
    .name("yuzuko-audio-open".to_string())
    .spawn(move || {
      let device = open_device(rate, quantum, &sink, &meter);
      let waiting = {
        let mut opening = lock_opening(&output);
        opening.device = Some(device);
        opening.waiting.take()
      };
      if let Some((_, listen)) = waiting {
        listen.notify();
      }
    })
    .ok()?;
  Some(opening)
}

/// Runs the listen that `make` returns once the device is open. A pump of
/// `generation` that already waits stays. One of an older generation is
/// replaced, and finds that it is stale.
pub(crate) fn await_open(
  id: u64,
  generation: u64,
  make: impl FnOnce() -> yuzuko_core::Listen,
) {
  let opening = PLAY
    .with(|slot| slot.borrow().get(&id).and_then(|play| play.opening.clone()));
  let Some(opening) = opening else {
    return;
  };
  if lock_opening(&opening)
    .waiting
    .as_ref()
    .is_some_and(|(waiting, _)| *waiting == generation)
  {
    return;
  }
  let listen = make();
  let previous = {
    let mut opening = lock_opening(&opening);
    if opening.device.is_some() {
      drop(opening);
      listen.notify();
      return;
    }
    opening.waiting.replace((generation, listen))
  };
  // Dropping a listen runs it, so this is outside the lock.
  drop(previous);
}

fn lock_opening(
  opening: &Mutex<Opening>,
) -> std::sync::MutexGuard<'_, Opening> {
  opening.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn submit(
  id: u64,
  block: &[Vec<f32>],
  quantum: usize,
  rate: f64,
) -> Pace {
  let failed = PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    let Some(play) = plays.get_mut(&id) else {
      return false;
    };
    let Some(device) = play.device.as_ref() else {
      return false;
    };
    device.failed.load(Ordering::SeqCst)
  });
  if failed {
    retire_device(id);
    return Pace::Timer;
  }
  let pace = PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    let Some(play) = plays.get_mut(&id) else {
      return Pace::Timer;
    };
    let Some(device) = play.device.as_mut() else {
      return Pace::Timer;
    };
    let interleaved = convert(
      &mut play.resampler,
      block,
      quantum,
      rate,
      device.rate,
      device.channels,
    );
    let filled = {
      let mut ring = lock_ring(&device.ring);
      ring.push(&interleaved);
      ring.filled
    };
    if filled >= device.high && !device.playing {
      match device.stream.play() {
        Ok(()) => {
          device.playing = true;
          device.primed = true;
        }
        Err(_) => return Pace::Timer,
      }
    }
    if device.failed.load(Ordering::SeqCst) {
      return Pace::Timer;
    }
    if filled < device.low {
      Pace::Starved
    } else if filled < device.high {
      Pace::Immediate
    } else {
      Pace::Wait
    }
  });
  if matches!(pace, Pace::Timer) {
    retire_device(id);
  }
  pace
}

pub(crate) fn pause(id: u64) {
  cancel_timer(id);
  PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    let Some(play) = plays.get_mut(&id) else {
      return;
    };
    let Some(device) = play.device.as_mut() else {
      return;
    };
    take_listen(&device.wake);
    if device.playing {
      let _ = device.stream.pause();
      device.playing = false;
    }
  });
}

pub(crate) fn resume(id: u64) {
  let failed = PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    let Some(play) = plays.get_mut(&id) else {
      return false;
    };
    let Some(device) = play.device.as_mut() else {
      return false;
    };
    if !device.primed {
      return false;
    }
    match device.stream.play() {
      Ok(()) => {
        device.playing = true;
        false
      }
      Err(_) => true,
    }
  });
  if failed {
    retire_device(id);
  }
}

pub(crate) fn stop(id: u64) {
  cancel_timer(id);
  PLAY.with(|slot| {
    slot.borrow_mut().remove(&id);
  });
}

pub(crate) fn arm_timer(id: u64, timer: i32) {
  let previous = PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    let Some(play) = plays.get_mut(&id) else {
      return Some(timer);
    };
    play.timer.replace(timer)
  });
  if let Some(previous) = previous {
    yuzuko_core::cancel_host(previous);
  }
}

pub(crate) fn arm_listen(id: u64, listen: yuzuko_core::Listen) {
  let slot = PLAY.with(|plays| {
    let plays = plays.borrow();
    let device = plays.get(&id).and_then(|play| play.device.as_ref())?;
    Some((
      Arc::clone(&device.wake),
      Arc::clone(&device.ring),
      Arc::clone(&device.failed),
      device.refill,
    ))
  });
  let Some((wake, ring, failed, refill)) = slot else {
    drop(listen);
    return;
  };
  {
    let mut slot = lock_wake(&wake);
    *slot = Some(listen);
  }
  let below = lock_ring(&ring).filled < refill;
  if below || failed.load(Ordering::SeqCst) {
    notify(&wake);
  }
}

/// Drops the host timer and the device listen. The stream stays open.
pub(crate) fn disarm(id: u64) {
  cancel_timer(id);
  let wake = PLAY.with(|slot| {
    slot.borrow().get(&id).and_then(|play| {
      play
        .device
        .as_ref()
        .map(|device| std::sync::Arc::clone(&device.wake))
    })
  });
  if let Some(wake) = wake {
    take_listen(&wake);
  }
}

fn cancel_timer(id: u64) {
  let timer = PLAY.with(|slot| {
    slot
      .borrow_mut()
      .get_mut(&id)
      .and_then(|play| play.timer.take())
  });
  if let Some(timer) = timer {
    yuzuko_core::cancel_host(timer);
  }
}

fn retire_device(id: u64) {
  PLAY.with(|slot| {
    let mut plays = slot.borrow_mut();
    let Some(play) = plays.get_mut(&id) else {
      return;
    };
    play.device = None;
    play.latency = 0.0;
    play.resampler = Resampler::new();
  });
}

fn timer_only() -> bool {
  std::env::var_os("YUZUKO_AUDIO_TIMER").is_some()
}

static UNDERRUN_FRAMES: AtomicU64 = AtomicU64::new(0);

fn note_underrun(frames: usize) {
  if frames == 0 {
    return;
  }
  UNDERRUN_FRAMES.fetch_add(frames as u64, Ordering::Relaxed);
}

fn record_underrun(meter: &UnderrunMeter, frames: usize) {
  if frames == 0 {
    return;
  }
  note_underrun(frames);
  meter.frames.fetch_add(frames as u64, Ordering::Relaxed);
  if !meter.in_run.swap(true, Ordering::Relaxed) {
    meter.events.fetch_add(1, Ordering::Relaxed);
  }
}

fn end_underrun(meter: &UnderrunMeter) {
  meter.in_run.store(false, Ordering::Relaxed);
}

/// Prints silence frames when `YUZUKO_AUDIO_UNDERRUN` is set.
///
/// The device callback must not print. The isolate calls this from the pump.
pub(crate) fn report_underruns() {
  static ARMED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
  let armed =
    *ARMED.get_or_init(|| std::env::var_os("YUZUKO_AUDIO_UNDERRUN").is_some());
  if !armed {
    return;
  }
  static REPORTED: AtomicU64 = AtomicU64::new(0);
  let total = UNDERRUN_FRAMES.load(Ordering::Relaxed);
  let previous = REPORTED.swap(total, Ordering::Relaxed);
  if total > previous {
    eprintln!("audio-underrun {total}");
  }
}

pub(crate) fn sink_available(name: &str) -> bool {
  if name.is_empty() {
    return true;
  }
  let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    let host = cpal::default_host();
    select_output(&host, name).is_some()
  }));
  matches!(found, Ok(true))
}

/// Host output names that `sinkId` accepts. `""` means the default device
/// and is not included. An empty host name is omitted. Later duplicates of
/// the same name are omitted.
pub(crate) fn output_device_names() -> Result<Vec<String>, ()> {
  let listed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    let host = cpal::default_host();
    let devices = host.output_devices().map_err(|_| ())?;
    let mut names = Vec::new();
    for device in devices {
      let Ok(description) = device.description() else {
        continue;
      };
      let name = description.name();
      if name.is_empty() || names.iter().any(|existing| existing == name) {
        continue;
      }
      names.push(name.to_string());
    }
    // The default output can be missing from the enumeration, as the ALSA
    // `default` PCM is. `select_output` accepts its name, so list it too.
    if let Some(name) = host
      .default_output_device()
      .and_then(|device| device.description().ok())
      .map(|description| description.name().to_string())
      && !name.is_empty()
      && !names.contains(&name)
    {
      names.push(name);
    }
    Ok(names)
  }));
  match listed {
    Ok(names) => names,
    Err(_) => Err(()),
  }
}

fn select_output(host: &cpal::Host, sink: &str) -> Option<cpal::Device> {
  if sink.is_empty() {
    return host.default_output_device();
  }
  let named = |device: &cpal::Device| {
    device
      .description()
      .ok()
      .is_some_and(|description| description.name() == sink)
  };
  if let Some(device) = host.output_devices().ok()?.find(named) {
    return Some(device);
  }
  // ALSA without a sound server does not enumerate its `default` PCM, yet
  // that is the default output and has a name of its own.
  host.default_output_device().filter(named)
}

fn open_device(
  rate: f64,
  quantum: u32,
  sink: &str,
  meter: &Arc<UnderrunMeter>,
) -> Option<Device> {
  let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    try_open(rate, quantum, sink, meter)
  }));
  opened.unwrap_or_default()
}

fn try_open(
  rate: f64,
  quantum: u32,
  sink: &str,
  meter: &Arc<UnderrunMeter>,
) -> Option<Device> {
  let host = cpal::default_host();
  let device = select_output(&host, sink)?;
  let hz = rate.round().clamp(1.0, 1_000_000.0) as u32;
  let preferred = cpal::StreamConfig {
    channels: 2,
    sample_rate: hz,
    buffer_size: cpal::BufferSize::Default,
  };
  if let Some(opened) = build(
    &device,
    preferred,
    cpal::SampleFormat::F32,
    rate,
    quantum,
    meter,
  ) {
    return Some(opened);
  }
  let supported = device.default_output_config().ok()?;
  if !convertible(supported.sample_format()) {
    return None;
  }
  let format = supported.sample_format();
  let config: cpal::StreamConfig = supported.into();
  build(&device, config, format, rate, quantum, meter)
}

fn build(
  device: &cpal::Device,
  config: cpal::StreamConfig,
  format: cpal::SampleFormat,
  context_rate: f64,
  quantum: u32,
  meter: &Arc<UnderrunMeter>,
) -> Option<Device> {
  if !convertible(format) || config.channels == 0 {
    return None;
  }
  let channels = config.channels as usize;
  let rate = config.sample_rate;
  let high = frames_for(rate, HIGH_SECONDS).max(1);
  let low = frames_for(rate, LOW_SECONDS).clamp(1, high);
  let refill = frames_for(rate, REFILL_SECONDS).clamp(low, high);
  let quantum_out = ((f64::from(quantum) * f64::from(rate) / context_rate)
    .ceil() as usize)
    .saturating_add(8);
  let capacity = high.saturating_add(quantum_out * 2).max(quantum_out + 8);
  let ring = Arc::new(Mutex::new(Ring::new(capacity, channels)));
  let wake = Arc::new(Mutex::new(None));
  let failed = Arc::new(AtomicBool::new(false));
  let ring_cb = Arc::clone(&ring);
  let wake_cb = Arc::clone(&wake);
  let wake_err = Arc::clone(&wake);
  let failed_cb = Arc::clone(&failed);
  let meter_cb = Arc::clone(meter);
  meter.rate.store(rate, Ordering::Relaxed);
  let mut frame = vec![0.0f32; channels];
  let stream = device
    .build_output_stream_raw(
      config,
      format,
      move |data, _| {
        let below = {
          let mut ring = lock_ring(&ring_cb);
          write_output(data, &mut ring, &mut frame, refill, &meter_cb)
        };
        if below {
          notify(&wake_cb);
        }
      },
      move |_error| {
        failed_cb.store(true, Ordering::SeqCst);
        notify(&wake_err);
      },
      Some(Duration::from_secs(2)),
    )
    .ok()?;
  Some(Device {
    stream,
    ring,
    wake,
    failed,
    playing: false,
    primed: false,
    channels,
    rate,
    high,
    refill,
    low,
  })
}

fn frames_for(rate: u32, seconds: f64) -> usize {
  (f64::from(rate) * seconds).round() as usize
}

fn convertible(format: cpal::SampleFormat) -> bool {
  matches!(
    format,
    cpal::SampleFormat::F32
      | cpal::SampleFormat::F64
      | cpal::SampleFormat::I16
      | cpal::SampleFormat::I32
      | cpal::SampleFormat::U16
      | cpal::SampleFormat::U8
  )
}

fn write_output(
  data: &mut cpal::Data,
  ring: &mut Ring,
  frame: &mut [f32],
  refill: usize,
  meter: &UnderrunMeter,
) -> bool {
  let channels = ring.channels;
  if channels == 0 || frame.len() < channels {
    data.bytes_mut().fill(0);
    return ring.filled < refill;
  }
  let frames = data.len() / channels;
  if frames == 0 {
    data.bytes_mut().fill(0);
    return ring.filled < refill;
  }
  let wrote = match data.sample_format() {
    cpal::SampleFormat::F32 => {
      write_typed(data, ring, frame, meter, |sample| sample)
    }
    cpal::SampleFormat::F64 => {
      write_typed(data, ring, frame, meter, |sample| {
        f64::from(clamp_unit(sample))
      })
    }
    cpal::SampleFormat::I16 => {
      write_typed(data, ring, frame, meter, |sample| {
        (clamp_unit(sample) * f32::from(i16::MAX)) as i16
      })
    }
    cpal::SampleFormat::I32 => {
      write_typed(data, ring, frame, meter, |sample| {
        (f64::from(clamp_unit(sample)) * f64::from(i32::MAX)) as i32
      })
    }
    cpal::SampleFormat::U16 => {
      write_typed(data, ring, frame, meter, |sample| {
        ((clamp_unit(sample) * 0.5 + 0.5) * f32::from(u16::MAX)) as u16
      })
    }
    cpal::SampleFormat::U8 => write_typed(data, ring, frame, meter, |sample| {
      ((clamp_unit(sample) * 0.5 + 0.5) * f32::from(u8::MAX)) as u8
    }),
    _ => false,
  };
  if !wrote {
    data.bytes_mut().fill(0);
  }
  ring.filled < refill
}

fn write_typed<T, F>(
  data: &mut cpal::Data,
  ring: &mut Ring,
  frame: &mut [f32],
  meter: &UnderrunMeter,
  convert: F,
) -> bool
where
  T: cpal::SizedSample,
  F: Fn(f32) -> T,
{
  let Some(out) = data.as_slice_mut::<T>() else {
    return false;
  };
  let channels = ring.channels;
  let mut index = 0;
  let mut missed = false;
  while index + channels <= out.len() {
    if ring.pop_frame(frame) {
      for channel in 0..channels {
        out[index + channel] = convert(frame[channel]);
      }
    } else {
      let rest = out.len() - index;
      record_underrun(meter, rest / channels);
      missed = true;
      for sample in &mut out[index..] {
        *sample = T::EQUILIBRIUM;
      }
      break;
    }
    index += channels;
  }
  if !missed {
    end_underrun(meter);
  }
  true
}

fn clamp_unit(sample: f32) -> f32 {
  sample.clamp(-1.0, 1.0)
}

fn notify(wake: &Mutex<Option<yuzuko_core::Listen>>) {
  let listen = lock_wake(wake).take();
  if let Some(listen) = listen {
    listen.notify();
  }
}

fn take_listen(wake: &Mutex<Option<yuzuko_core::Listen>>) {
  drop(lock_wake(wake).take());
}

fn lock_ring(ring: &Mutex<Ring>) -> std::sync::MutexGuard<'_, Ring> {
  ring.lock().unwrap_or_else(|error| error.into_inner())
}

fn lock_wake(
  wake: &Mutex<Option<yuzuko_core::Listen>>,
) -> std::sync::MutexGuard<'_, Option<yuzuko_core::Listen>> {
  wake.lock().unwrap_or_else(|error| error.into_inner())
}

fn convert(
  resampler: &mut Resampler,
  block: &[Vec<f32>],
  quantum: usize,
  in_rate: f64,
  out_rate: u32,
  out_channels: usize,
) -> Vec<f32> {
  let mixed = mix(block, quantum, out_channels);
  resample(
    resampler,
    &mixed,
    out_channels,
    in_rate,
    f64::from(out_rate),
  )
}

#[allow(clippy::needless_range_loop)]
fn mix(block: &[Vec<f32>], quantum: usize, out_channels: usize) -> Vec<f32> {
  let mut out = vec![0.0; quantum * out_channels];
  if quantum == 0 || out_channels == 0 {
    return out;
  }
  let src = block.len();
  if src == 0 {
    return out;
  }
  if src == 1 {
    for frame in 0..quantum {
      let sample = block[0].get(frame).copied().unwrap_or(0.0);
      for channel in 0..out_channels {
        out[frame * out_channels + channel] = sample;
      }
    }
    return out;
  }
  if out_channels == 1 {
    for frame in 0..quantum {
      let mut sum = 0.0;
      for channel in block {
        sum += channel.get(frame).copied().unwrap_or(0.0);
      }
      out[frame] = sum / src as f32;
    }
    return out;
  }
  let shared = src.min(out_channels);
  for frame in 0..quantum {
    for channel in 0..shared {
      out[frame * out_channels + channel] =
        block[channel].get(frame).copied().unwrap_or(0.0);
    }
  }
  out
}

fn resample(
  state: &mut Resampler,
  input: &[f32],
  channels: usize,
  in_rate: f64,
  out_rate: f64,
) -> Vec<f32> {
  if channels == 0 || !in_rate.is_finite() || !out_rate.is_finite() {
    return Vec::new();
  }
  if (in_rate - out_rate).abs() < 0.5
    && state.tail.is_empty()
    && state.cursor == 0.0
  {
    return input.to_vec();
  }
  let mut source = Vec::with_capacity(state.tail.len() + input.len());
  source.extend_from_slice(&state.tail);
  source.extend_from_slice(input);
  let src_frames = source.len() / channels;
  if src_frames == 0 {
    return Vec::new();
  }
  let step = in_rate / out_rate;
  if !step.is_finite() || step <= 0.0 {
    state.tail.clear();
    state.cursor = 0.0;
    return Vec::new();
  }
  let mut out = Vec::new();
  let mut cursor = state.cursor;
  while cursor + 1.0 < src_frames as f64 {
    let index = cursor.floor() as usize;
    let frac = (cursor - index as f64) as f32;
    for channel in 0..channels {
      let left = source[index * channels + channel];
      let right = source[(index + 1) * channels + channel];
      out.push(left + (right - left) * frac);
    }
    cursor += step;
  }
  let keep = cursor.floor() as usize;
  state.cursor = cursor - keep as f64;
  let start = keep * channels;
  if start < source.len() {
    state.tail = source[start..].to_vec();
  } else {
    state.tail.clear();
    state.cursor = 0.0;
  }
  out
}

#[cfg(test)]
mod tests {
  use super::{Resampler, Ring, mix, resample};

  #[test]
  fn the_device_asks_for_a_refill_with_80_ms_left() {
    let rate = 48_000;
    let refill = super::frames_for(rate, super::REFILL_SECONDS);
    let mut ring = Ring::new(super::frames_for(rate, super::HIGH_SECONDS), 1);
    ring.push(&vec![0.5; ring.capacity]);
    let meter = super::UnderrunMeter::new();
    let mut samples = vec![0.0f32; 480];
    let mut callbacks = 0;
    loop {
      callbacks += 1;
      let mut data = unsafe {
        cpal::Data::from_parts(
          samples.as_mut_ptr().cast(),
          samples.len(),
          cpal::SampleFormat::F32,
        )
      };
      let mut frame = [0.0];
      if super::write_output(&mut data, &mut ring, &mut frame, refill, &meter) {
        break;
      }
    }
    // Each callback takes 10 ms of the 100 ms ring.
    assert_eq!(callbacks, 3);
    assert_eq!(ring.filled, super::frames_for(rate, 0.07));
    assert_eq!(meter.events.load(super::Ordering::Relaxed), 0);
  }

  #[test]
  fn ring_keeps_frames_in_order() {
    let mut ring = Ring::new(2, 1);
    ring.push(&[1.0, 2.0, 3.0]);
    assert_eq!(ring.filled, 2);
    let mut frame = [0.0];
    assert!(ring.pop_frame(&mut frame));
    assert_eq!(frame[0], 1.0);
    assert!(ring.pop_frame(&mut frame));
    assert_eq!(frame[0], 2.0);
    assert!(!ring.pop_frame(&mut frame));
  }

  #[test]
  fn mix_duplicates_mono_and_averages_stereo() {
    let stereo = mix(&[vec![1.0, 2.0]], 2, 2);
    assert_eq!(stereo, vec![1.0, 1.0, 2.0, 2.0]);
    let mono = mix(&[vec![1.0, 3.0], vec![2.0, 4.0]], 2, 1);
    assert_eq!(mono, vec![1.5, 3.5]);
  }

  #[test]
  fn equal_rates_copy_samples() {
    let mut state = Resampler::new();
    let out =
      resample(&mut state, &[0.0, 1.0, 2.0, 3.0], 1, 48_000.0, 48_000.0);
    assert_eq!(out, vec![0.0, 1.0, 2.0, 3.0]);
  }

  #[test]
  fn double_rate_interpolates() {
    let mut state = Resampler::new();
    let out = resample(&mut state, &[0.0, 10.0, 20.0, 30.0], 1, 10.0, 20.0);
    assert_eq!(out, vec![0.0, 5.0, 10.0, 15.0, 20.0, 25.0]);
  }

  #[test]
  fn empty_sink_is_available_without_a_device() {
    assert!(super::sink_available(""));
  }

  #[test]
  fn unknown_sink_is_unavailable() {
    assert!(!super::sink_available("yuzuko-missing-audio-sink"));
  }

  #[test]
  fn default_output_name_is_available_when_present() {
    use cpal::traits::{DeviceTrait, HostTrait};

    let found = std::panic::catch_unwind(|| {
      let host = cpal::default_host();
      host.default_output_device().and_then(|device| {
        device
          .description()
          .ok()
          .map(|description| description.name().to_string())
      })
    });
    let Ok(Some(name)) = found else {
      return;
    };
    if name.is_empty() {
      return;
    }
    assert!(super::sink_available(&name));
  }

  #[test]
  fn output_device_names_are_usable_sinks() {
    let names = super::output_device_names().expect("list outputs");
    let mut seen = std::collections::BTreeSet::new();
    for name in &names {
      assert!(!name.is_empty(), "empty name");
      assert!(seen.insert(name.clone()), "duplicate {name}");
      assert!(super::sink_available(name), "unavailable {name}");
    }
  }

  #[test]
  fn a_continuous_underrun_is_one_event() {
    let meter = super::UnderrunMeter::new();
    super::record_underrun(&meter, 10);
    super::record_underrun(&meter, 5);
    assert_eq!(meter.events.load(super::Ordering::Relaxed), 1);
    assert_eq!(meter.frames.load(super::Ordering::Relaxed), 15);
    super::end_underrun(&meter);
    super::record_underrun(&meter, 0);
    assert_eq!(meter.events.load(super::Ordering::Relaxed), 1);
    super::record_underrun(&meter, 3);
    assert_eq!(meter.events.load(super::Ordering::Relaxed), 2);
    assert_eq!(meter.frames.load(super::Ordering::Relaxed), 18);
  }
}

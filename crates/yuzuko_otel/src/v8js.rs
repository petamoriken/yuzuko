//! V8 JS runtime metrics. Garbage-collection callbacks only record a start
//! time and push a sample. They do not allocate and they do not touch the
//! export pipeline.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use serde_json::json;

use crate::config::VERSION;
use crate::pipeline::DURATION_BOUNDS;

const SAMPLE_LIMIT: usize = 256;
const GC_BITS: [u32; 5] = [1, 2, 4, 8, 16];

/// Bindgen stores `GCType` as `c_int` on Windows and `c_uint` elsewhere.
fn gc_bits(kind: v8::GCType) -> u32 {
  #[cfg(windows)]
  {
    kind.0 as u32
  }
  #[cfg(not(windows))]
  {
    kind.0
  }
}
const GC_NAMES: [&str; 5] = [
  "minor",
  "minor_mark_sweep",
  "major",
  "incremental",
  "weakcb",
];

struct GcHooks;

thread_local! {
  static GC_STARTS: Cell<[Option<Instant>; 5]> = const { Cell::new([None; 5]) };
  static GC_SAMPLES: RefCell<Vec<(u8, u64)>> = const { RefCell::new(Vec::new()) };
}

pub fn install_gc(scope: &mut v8::PinScope) {
  GC_STARTS.with(|slot| slot.set([None; 5]));
  GC_SAMPLES.with(|slot| {
    let mut samples = slot.borrow_mut();
    samples.clear();
    if samples.capacity() < SAMPLE_LIMIT {
      samples.reserve(SAMPLE_LIMIT);
    }
  });
  if scope.get_slot::<GcHooks>().is_some() {
    return;
  }
  scope.set_slot(GcHooks);
  let filter = v8::GCType::kGCTypeAll;
  scope.as_mut().add_gc_prologue_callback(
    gc_prologue,
    std::ptr::null_mut(),
    filter,
  );
  scope.as_mut().add_gc_epilogue_callback(
    gc_epilogue,
    std::ptr::null_mut(),
    filter,
  );
}

pub fn sample(scope: &mut v8::PinScope) {
  if !crate::pipeline::metrics_active() {
    return;
  }
  for (index, nanos) in drain_samples() {
    let seconds = nanos as f64 / 1_000_000_000.0;
    let name = GC_NAMES.get(index as usize).copied().unwrap_or("major");
    record(
      "v8js.gc.duration",
      "Garbage collection duration.",
      "s",
      "histogram",
      seconds,
      false,
      &DURATION_BOUNDS,
      &[("v8js.gc.type", name)],
    );
  }
  record_heap(scope);
  let timeouts = yuzuko_core::referenced_timeouts() as f64;
  record(
    "v8js.resource.active",
    "Number of active resources.",
    "{resource}",
    "gauge",
    timeouts,
    false,
    &[],
    &[("v8js.resource.type", "Timeout")],
  );
}

fn drain_samples() -> Vec<(u8, u64)> {
  // Swap without allocating. Reserving the replacement can run a GC, and the
  // epilogue must not find this `RefCell` borrowed.
  let drained = GC_SAMPLES.with(|slot| {
    let mut samples = slot.borrow_mut();
    let mut drained = Vec::new();
    std::mem::swap(&mut *samples, &mut drained);
    drained
  });
  let mut fresh = Vec::with_capacity(SAMPLE_LIMIT);
  GC_SAMPLES.with(|slot| {
    let mut samples = slot.borrow_mut();
    if samples.is_empty() && samples.capacity() < SAMPLE_LIMIT {
      std::mem::swap(&mut *samples, &mut fresh);
    }
  });
  drained
}

fn record_heap(scope: &mut v8::PinScope) {
  let isolate = scope.as_mut();
  let count = isolate.number_of_heap_spaces();
  let mut spaces = Vec::with_capacity(count);
  for index in 0..count {
    let Some(stats) = isolate.get_heap_space_statistics(index) else {
      continue;
    };
    spaces.push((
      stats.space_name().to_string_lossy().into_owned(),
      stats.space_available_size(),
      stats.physical_space_size(),
      stats.space_size(),
      stats.space_used_size(),
    ));
  }
  for (name, available, physical, size, used) in &spaces {
    let attribute = [("v8js.heap.space.name", name.as_str())];
    record(
      "v8js.memory.heap.space.available_size",
      "Heap space available size.",
      "By",
      "observable_updown",
      *available as f64,
      true,
      &[],
      &attribute,
    );
    record(
      "v8js.memory.heap.space.physical_size",
      "Heap space physical size.",
      "By",
      "observable_updown",
      *physical as f64,
      true,
      &[],
      &attribute,
    );
    record(
      "v8js.memory.heap.space.size",
      "Heap space size.",
      "By",
      "observable_updown",
      *size as f64,
      true,
      &[],
      &attribute,
    );
    record(
      "v8js.memory.heap.used",
      "Heap used.",
      "By",
      "observable_updown",
      *used as f64,
      true,
      &[],
      &attribute,
    );
  }
}

#[allow(clippy::too_many_arguments)]
fn record(
  name: &str,
  description: &str,
  unit: &str,
  kind: &str,
  value: f64,
  absolute: bool,
  bounds: &[f64],
  attributes: &[(&str, &str)],
) {
  let attributes: Vec<_> = attributes
    .iter()
    .map(|(key, value)| json!({ "k": key, "t": "s", "v": value }))
    .collect();
  let payload = json!({
    "name": name,
    "scope": "yuzuko",
    "version": VERSION,
    "description": description,
    "unit": unit,
    "kind": kind,
    "value": value,
    "absolute": absolute,
    "attributes": attributes,
    "bounds": bounds,
  });
  crate::pipeline::metric_json(&payload.to_string());
}

unsafe extern "C" fn gc_prologue(
  _isolate: v8::UnsafeRawIsolatePtr,
  kind: v8::GCType,
  _flags: v8::GCCallbackFlags,
  _data: *mut std::ffi::c_void,
) {
  let bits = gc_bits(kind);
  GC_STARTS.with(|slot| {
    let mut starts = slot.get();
    let now = Instant::now();
    for (index, bit) in GC_BITS.iter().enumerate() {
      if (bits & bit) != 0 {
        starts[index] = Some(now);
      }
    }
    slot.set(starts);
  });
}

unsafe extern "C" fn gc_epilogue(
  _isolate: v8::UnsafeRawIsolatePtr,
  kind: v8::GCType,
  _flags: v8::GCCallbackFlags,
  _data: *mut std::ffi::c_void,
) {
  let bits = gc_bits(kind);
  let now = Instant::now();
  GC_STARTS.with(|slot| {
    let mut starts = slot.get();
    GC_SAMPLES.with(|samples| {
      let mut samples = samples.borrow_mut();
      for (index, bit) in GC_BITS.iter().enumerate() {
        if (bits & bit) == 0 {
          continue;
        }
        let Some(started) = starts[index].take() else {
          continue;
        };
        if samples.len() >= samples.capacity() {
          continue;
        }
        let nanos =
          u64::try_from(now.saturating_duration_since(started).as_nanos())
            .unwrap_or(u64::MAX);
        samples.push((index as u8, nanos));
      }
    });
    slot.set(starts);
  });
}

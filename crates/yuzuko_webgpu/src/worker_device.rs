//! The wgpu device a dedicated worker creates for `navigator.gpu`.
//!
//! The process device stays on the thread that owns window presentation.
//! A worker does not call `ensure_gpu`, so it does not become that owner.
//! JavaScript devices on the worker clone this device. An uncaptured error
//! is delivered on the worker's thread, not on the process device.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

struct WorkerGpu {
  adapter: wgpu::Adapter,
  device: wgpu::Device,
  queue: wgpu::Queue,
}

struct Stashed {
  owner: ThreadId,
  kind: crate::state::UncapturedKind,
  message: String,
}

thread_local! {
  static GPU: RefCell<Option<&'static WorkerGpu>> = const { RefCell::new(None) };
  static FAILED: Cell<bool> = const { Cell::new(false) };
  static DRAIN_QUEUED: Cell<bool> = const { Cell::new(false) };
}

static INBOX: Mutex<Vec<Stashed>> = Mutex::new(Vec::new());

pub fn ensure() -> bool {
  worker_gpu().is_some()
}

/// The device this thread's WebGPU calls use.
///
/// A dedicated worker gets the device created here. Every other thread gets
/// the process device, or `None` when that slot is empty.
pub fn parts() -> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
  if yuzuko_core::try_is_dedicated_worker() {
    let gpu = worker_gpu()?;
    note_inbox();
    return Some((gpu.adapter.clone(), gpu.device.clone(), gpu.queue.clone()));
  }
  yuzuko_window::with_gpu(|adapter, device, queue| {
    (adapter.clone(), device.clone(), queue.clone())
  })
}

fn worker_gpu() -> Option<&'static WorkerGpu> {
  if let Some(gpu) = GPU.with(|slot| *slot.borrow()) {
    return Some(gpu);
  }
  if FAILED.with(Cell::get) {
    return None;
  }
  let created = match yuzuko_window::create_detached_device() {
    Ok(gpu) => gpu,
    Err(_) => {
      FAILED.with(|flag| flag.set(true));
      return None;
    }
  };
  install_uncaptured(&created.device);
  let gpu = Box::leak(Box::new(WorkerGpu {
    adapter: created.adapter,
    device: created.device,
    queue: created.queue,
  }));
  GPU.with(|slot| *slot.borrow_mut() = Some(gpu));
  Some(gpu)
}

fn install_uncaptured(device: &wgpu::Device) {
  let owner = std::thread::current().id();
  device.on_uncaptured_error(Arc::new(move |error| {
    stash(owner, error);
  }));
}

fn stash(owner: ThreadId, error: wgpu::Error) {
  let kind = match &error {
    wgpu::Error::OutOfMemory { .. } => {
      crate::state::UncapturedKind::OutOfMemory
    }
    wgpu::Error::Internal { .. } => crate::state::UncapturedKind::Internal,
    wgpu::Error::Validation { .. } => crate::state::UncapturedKind::Validation,
  };
  inbox().push(Stashed {
    owner,
    kind,
    message: error.to_string(),
  });
  // The callback can run on a wgpu thread. `enqueue` belongs to this realm.
  if std::thread::current().id() == owner {
    schedule_drain();
  }
}

fn note_inbox() {
  let owner = std::thread::current().id();
  if inbox().iter().any(|item| item.owner == owner) {
    schedule_drain();
  }
}

fn schedule_drain() {
  if DRAIN_QUEUED.with(|queued| queued.replace(true)) {
    return;
  }
  yuzuko_core::enqueue(|scope| {
    DRAIN_QUEUED.with(|queued| queued.set(false));
    let owner = std::thread::current().id();
    let mut kept = Vec::new();
    let mut mine = Vec::new();
    for item in inbox().drain(..) {
      if item.owner == owner {
        mine.push(item);
      } else {
        kept.push(item);
      }
    }
    inbox().extend(kept);
    for item in mine {
      crate::device::dispatch_uncaptured(scope, item.kind, item.message);
    }
    if inbox().iter().any(|item| item.owner == owner) {
      schedule_drain();
    }
  });
}

fn inbox() -> std::sync::MutexGuard<'static, Vec<Stashed>> {
  INBOX.lock().unwrap_or_else(|error| error.into_inner())
}

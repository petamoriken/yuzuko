//! Allocations parked while a transfer moves between two objects.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

/// Drops one parked transfer allocation.
pub type ResourceRelease = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Frame {
  releases: Vec<ResourceRelease>,
  /// Source object address to parked id. It does not outlive the serialize.
  seen: HashMap<usize, u64>,
}

thread_local! {
  /// Releases for allocations parked during the current serialize.
  ///
  /// A same-isolate clone reads those allocations before the session ends, so
  /// ending the frame drops only handles the reader did not keep. A
  /// cross-agent serialize moves the frame onto the parcel. The parcel drops
  /// it after the other agent reads, or as soon as that parcel is discarded.
  static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// Opens a frame for parked transfer allocations.
pub fn begin_resource_frame() {
  FRAMES.with(|slot| slot.borrow_mut().push(Frame::default()));
}

/// Closes the current frame.
///
/// `release` runs each closure. Otherwise the caller keeps them, which is
/// how a parcel outlives serialize. An empty stack is left alone.
pub fn end_resource_frame(release: bool) -> Vec<ResourceRelease> {
  let Some(frame) = FRAMES.with(|slot| slot.borrow_mut().pop()) else {
    return Vec::new();
  };
  if !release {
    return frame.releases;
  }
  for release in frame.releases {
    release();
  }
  Vec::new()
}

/// One kind of allocation parked for a transfer.
///
/// The source keeps its handle until detach, so a failed clone still shows
/// the object. The reader clones the parked handle. The id stays until the
/// clone frame or the cross-agent parcel drops it.
pub struct Parked<T: 'static>(Mutex<BTreeMap<u64, T>>);

impl<T: Clone + Send> Parked<T> {
  #[expect(clippy::new_without_default, reason = "used only in statics")]
  pub const fn new() -> Self {
    Self(Mutex::new(BTreeMap::new()))
  }

  /// Parks `value` for the object at `source`. The same object parks once per
  /// frame. A frame must be open; a transfer writer runs inside one.
  pub fn park<S>(&'static self, source: &S, value: T) -> u64 {
    let key = std::ptr::from_ref(source) as usize;
    FRAMES.with(|slot| {
      let mut frames = slot.borrow_mut();
      let frame = frames.last_mut().expect("a clone frame is open");
      if let Some(id) = frame.seen.get(&key) {
        return *id;
      }
      let id = NEXT.fetch_add(1, Ordering::Relaxed);
      self.0.lock().expect("parked transfer").insert(id, value);
      frame.releases.push(Box::new(move || {
        self.0.lock().expect("parked transfer").remove(&id);
      }));
      frame.seen.insert(key, id);
      id
    })
  }

  pub fn recall(&self, id: u64) -> Option<T> {
    self.0.lock().expect("parked transfer").get(&id).cloned()
  }
}

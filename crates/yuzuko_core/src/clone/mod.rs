//! Host-object records inside `structuredClone`.
//!
//! Feature crates register a writer and a reader. Tags `1` and `2` are
//! `Blob` and `File`. Tag `3` is `DOMException`. Tags `4` through `10` are
//! the geometry interfaces. Tag `11` is `CryptoKey`. Tag `12` is
//! `MessagePort` and tag `13` is `OffscreenCanvas`; both are transfer-only.
//! Tag `14` is `ImageBitmap`. Tag `15` is `ImageData`. Tag `16` is
//! `AudioData`. Tag `17` is `VideoFrame`. Tags `18` and `19` are
//! `EncodedAudioChunk` and `EncodedVideoChunk`. Tag `20` is
//! `ReadableStream`, tag `21` is `WritableStream`, and tag `22` is
//! `TransformStream`. All three are transfer-only. Tag `23` is
//! `ModuleSource`. A transferable also
//! registers a probe. `ImageBitmap`, `AudioData`, and `VideoFrame` register
//! a detacher that runs after a successful serialize. Finishers run when a
//! clone leaves V8. A nested read can still be inside `ReadHostObject`, so
//! JavaScript runs only from the outermost finisher.

pub(crate) mod parcel;

use std::sync::Mutex;

pub enum WriteResult {
  Skip,
  Wrote,
  Failed,
}

pub enum ReadResult {
  Skip,
  Failed,
  Done(v8::Global<v8::Object>),
}

pub type CloneWriteFn = fn(
  &mut v8::PinScope,
  v8::Local<v8::Object>,
  &dyn v8::ValueSerializerHelper,
) -> WriteResult;

pub type CloneReadFn =
  fn(&mut v8::PinScope, u32, &dyn v8::ValueDeserializerHelper) -> ReadResult;

static WRITERS: Mutex<Vec<CloneWriteFn>> = Mutex::new(Vec::new());
static READERS: Mutex<Vec<CloneReadFn>> = Mutex::new(Vec::new());

/// Whether a host object may appear in a transfer list.
pub enum TransferStatus {
  Skip,
  Ready,
  Detached,
}

/// Which API is collecting the transfer list.
///
/// Every kind rejects an `ArrayBuffer` view. The kind selects the
/// `DataCloneError` message for a `SharedArrayBuffer` and for a duplicate.
#[derive(Clone, Copy)]
pub enum TransferKind {
  /// `postMessage`, including a worker and a `MessagePort`.
  Message,
  /// `structuredClone`.
  StructuredClone,
  /// An owning stream `enqueue`.
  Owning,
}

pub enum TransferReject {
  /// The runtime already has a pending exception.
  Pending,
  DataClone(&'static str),
  Type(&'static str),
}

pub struct TransferList {
  pub objects: Vec<v8::Global<v8::Object>>,
  pub buffers: Vec<v8::Global<v8::ArrayBuffer>>,
}

pub type TransferProbeFn =
  fn(&mut v8::PinScope, v8::Local<v8::Object>) -> TransferStatus;

/// `true` when this `ArrayBuffer` must not be transferred. The caller throws
/// `TypeError` and leaves the buffer attached.
pub type ArrayBufferTransferBlock =
  fn(&mut v8::PinScope, v8::Local<v8::ArrayBuffer>) -> bool;

static BUFFER_TRANSFER_BLOCK: Mutex<Option<ArrayBufferTransferBlock>> =
  Mutex::new(None);

pub fn add_array_buffer_transfer_block(probe: ArrayBufferTransferBlock) {
  *BUFFER_TRANSFER_BLOCK
    .lock()
    .expect("array buffer transfer block") = Some(probe);
}

fn array_buffer_transfer_blocked(
  scope: &mut v8::PinScope,
  buffer: v8::Local<v8::ArrayBuffer>,
) -> bool {
  BUFFER_TRANSFER_BLOCK
    .lock()
    .expect("array buffer transfer block")
    .is_some_and(|probe| probe(scope, buffer))
}

pub type HostDetachFn = fn(&mut v8::PinScope, v8::Local<v8::Object>);

static PROBES: Mutex<Vec<TransferProbeFn>> = Mutex::new(Vec::new());
static DETACHERS: Mutex<Vec<HostDetachFn>> = Mutex::new(Vec::new());

/// Restores the previous transfer list when dropped.
#[must_use]
pub struct StructuredTransferGuard {
  previous: Vec<v8::Global<v8::Object>>,
}

impl StructuredTransferGuard {
  pub fn install(next: Vec<v8::Global<v8::Object>>) -> Self {
    let previous = take_structured_transfer();
    set_structured_transfer(next);
    Self { previous }
  }
}

impl Drop for StructuredTransferGuard {
  fn drop(&mut self) {
    set_structured_transfer(std::mem::take(&mut self.previous));
  }
}

thread_local! {
  static STRUCTURED_TRANSFER: std::cell::RefCell<Vec<v8::Global<v8::Object>>> =
    const { std::cell::RefCell::new(Vec::new()) };
  static CROSS_AGENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
  static CROSS_TARGET: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
  static CLONE_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
  /// Wire bytes for `WebAssembly.Module` values cloned in the current session.
  /// Serializer and deserializer are different host objects, so the bytes live
  /// here. Each session pushes a frame. Ids are 1-based indexes into that frame.
  static WASM_TRANSFER: std::cell::RefCell<Vec<Vec<Vec<u8>>>> =
    const { std::cell::RefCell::new(Vec::new()) };
  /// Backing stores for `SharedArrayBuffer` values in the current session.
  /// Ids are 0-based. Recording happens only while [`AllowSharedArrayBufferClone`]
  /// is entered, so `structuredClone` still rejects a shared buffer.
  static SAB_TRANSFER: std::cell::RefCell<
    Vec<Vec<v8::SharedRef<v8::BackingStore>>>,
  > = const { std::cell::RefCell::new(Vec::new()) };
  static SHARE_SAB: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
  /// Depth of `ValueDeserializer::read_value`. `ReadObject` forbids JavaScript.
  static HOST_READ: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
  /// `DataCloneError` message recorded while `HOST_READ` is non-zero.
  /// The outermost read throws it after V8 allows JavaScript again.
  static DEFERRED_CLONE_ERROR: std::cell::RefCell<Option<String>> =
    const { std::cell::RefCell::new(None) };
}

/// Aligned embedder slot for "this context installed `Blob` and `File`".
///
/// The public index sits past V8's internal slots. Slot 1 marks an
/// AudioWorklet realm. `delete globalThis.Blob` leaves this mark in place.
/// A worklet context never sets it, so a `Blob` there fails the read.
const BLOB_REALM_SLOT: i32 = 0;
static BLOB_REALM_MARK: usize = 0;

/// Records that the current context can deserialize `Blob` and `File`.
pub fn mark_blob_realm(scope: &mut v8::PinScope) {
  let context = scope.get_current_context();
  unsafe {
    context.set_aligned_pointer_in_embedder_data(
      BLOB_REALM_SLOT,
      std::ptr::from_ref(&BLOB_REALM_MARK)
        .cast::<std::ffi::c_void>()
        .cast_mut(),
    );
  }
}

pub fn blob_realm(scope: &mut v8::PinScope) -> bool {
  let context = scope.get_current_context();
  let mark = context.get_aligned_pointer_from_embedder_data(BLOB_REALM_SLOT);
  mark
    == std::ptr::from_ref(&BLOB_REALM_MARK)
      .cast::<std::ffi::c_void>()
      .cast_mut()
}

struct HostReadGuard;

impl HostReadGuard {
  fn enter() -> Self {
    HOST_READ.with(|cell| {
      let depth = cell.get();
      if depth == 0 {
        DEFERRED_CLONE_ERROR.with(|slot| *slot.borrow_mut() = None);
      }
      cell.set(depth.saturating_add(1));
    });
    Self
  }
}

impl Drop for HostReadGuard {
  fn drop(&mut self) {
    HOST_READ.with(|cell| cell.set(cell.get().saturating_sub(1)));
  }
}

fn host_read_depth() -> u32 {
  HOST_READ.with(|cell| cell.get())
}

fn note_deferred_clone_error(message: &str) {
  DEFERRED_CLONE_ERROR.with(|slot| {
    let mut deferred = slot.borrow_mut();
    if deferred.is_none() {
      *deferred = Some(message.to_string());
    }
  });
}

fn take_deferred_clone_error() -> Option<String> {
  if host_read_depth() > 0 {
    return None;
  }
  DEFERRED_CLONE_ERROR.with(|slot| slot.borrow_mut().take())
}

pub(crate) enum HostRead<'s> {
  Done(v8::Local<'s, v8::Value>),
  /// The outermost read should throw `DataCloneError` with this message.
  Rejected(String),
  Failed,
}

/// Runs `read` while host callbacks must not construct `DOMException`.
pub(crate) fn read_host_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  read: impl FnOnce(&mut v8::PinScope<'s, '_>) -> Option<v8::Local<'s, v8::Value>>,
) -> HostRead<'s> {
  let value = {
    let _guard = HostReadGuard::enter();
    read(scope)
  };
  if let Some(message) = take_deferred_clone_error() {
    HostRead::Rejected(message)
  } else if let Some(value) = value {
    HostRead::Done(value)
  } else {
    HostRead::Failed
  }
}

pub(crate) fn begin_wasm_transfer() {
  WASM_TRANSFER.with(|slot| slot.borrow_mut().push(Vec::new()));
}

pub(crate) fn end_wasm_transfer() {
  WASM_TRANSFER.with(|slot| {
    slot.borrow_mut().pop();
  });
}

/// Stores module wire bytes for this session. `0` means there is no frame.
pub(crate) fn note_wasm_module(bytes: Vec<u8>) -> u32 {
  WASM_TRANSFER.with(|slot| {
    let mut frames = slot.borrow_mut();
    let Some(frame) = frames.last_mut() else {
      return 0;
    };
    frame.push(bytes);
    frame.len() as u32
  })
}

pub(crate) fn wasm_module_bytes(id: u32) -> Option<Vec<u8>> {
  if id == 0 {
    return None;
  }
  WASM_TRANSFER.with(|slot| {
    let frames = slot.borrow();
    let frame = frames.last()?;
    frame.get(id as usize - 1).cloned()
  })
}

pub(crate) fn begin_sab_transfer() {
  SAB_TRANSFER.with(|slot| slot.borrow_mut().push(Vec::new()));
}

pub(crate) fn end_sab_transfer() {
  SAB_TRANSFER.with(|slot| {
    slot.borrow_mut().pop();
  });
}

/// Lets `MessagePort.postMessage` share a `SharedArrayBuffer` with its peer.
///
/// `structuredClone` and `processorOptions` leave this unset, so those paths
/// still fail the clone. The depth restores on drop, including a nested post.
pub struct AllowSharedArrayBufferClone {
  previous: u32,
}

impl AllowSharedArrayBufferClone {
  pub fn enter() -> Self {
    let previous = SHARE_SAB.with(|cell| {
      let depth = cell.get();
      cell.set(depth.saturating_add(1));
      depth
    });
    Self { previous }
  }
}

impl Drop for AllowSharedArrayBufferClone {
  fn drop(&mut self) {
    SHARE_SAB.with(|cell| cell.set(self.previous));
  }
}

/// V8's plain `Error` for a `SharedArrayBuffer` the serializer refused to share.
///
/// rusty_v8 forwards a missing id to the default delegate, which throws
/// `#<SharedArrayBuffer> could not be cloned.` instead of calling
/// [`throw_data_clone`].
pub(crate) fn unshared_array_buffer_error(
  scope: &mut v8::PinScope,
  thrown: v8::Local<v8::Value>,
) -> bool {
  let Ok(object) = v8::Local::<v8::Object>::try_from(thrown) else {
    return false;
  };
  let Some(key) = v8::String::new(scope, "message") else {
    return false;
  };
  let Some(message) = object.get_real_named_property(scope, key.into()) else {
    return false;
  };
  message.is_string()
    && message
      .to_rust_string_lossy(scope)
      .contains("#<SharedArrayBuffer> could not be cloned")
}

pub(crate) fn note_shared_array_buffer(
  buffer: &v8::SharedArrayBuffer,
) -> Option<u32> {
  if SHARE_SAB.with(|cell| cell.get()) == 0 {
    return None;
  }
  let store = v8::SharedArrayBuffer::get_backing_store(buffer);
  let ptr = store.data().map(|data| data.as_ptr() as usize);
  SAB_TRANSFER.with(|slot| {
    let mut frames = slot.borrow_mut();
    let frame = frames.last_mut()?;
    if let Some(ptr) = ptr
      && let Some(index) = frame.iter().position(|item| {
        item.data().map(|data| data.as_ptr() as usize) == Some(ptr)
      })
    {
      return Some(index as u32);
    }
    frame.push(store);
    Some((frame.len() - 1) as u32)
  })
}

pub(crate) fn shared_array_buffer_from_id<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u32,
) -> Option<v8::Local<'s, v8::SharedArrayBuffer>> {
  SAB_TRANSFER.with(|slot| {
    let frames = slot.borrow();
    let store = frames.last()?.get(id as usize)?;
    Some(v8::SharedArrayBuffer::with_backing_store(scope, store))
  })
}

/// Called when `clone_value` or `deserialize_parcel` begins, including a
/// nested call.
pub type CloneEnterFn = fn();

/// Drops bookkeeping when a clone session unwinds before `exit`.
pub type CloneDiscardFn = fn();

/// Called when a structured clone leaves V8.
///
/// `success` is false when that clone failed. `outermost` is false while a
/// nested `deserialize_parcel` can still be inside `ReadHostObject`; run
/// JavaScript only when `outermost` is true.
pub type CloneFinisher = fn(
  &mut v8::PinScope,
  bool,
  bool,
) -> Result<(), Option<v8::Global<v8::Value>>>;

static ENTERS: Mutex<Vec<CloneEnterFn>> = Mutex::new(Vec::new());
static DISCARDS: Mutex<Vec<CloneDiscardFn>> = Mutex::new(Vec::new());
static FINISHERS: Mutex<Vec<CloneFinisher>> = Mutex::new(Vec::new());

thread_local! {
  /// Releases for allocations parked during the current serialize.
  ///
  /// A same-isolate clone reads those allocations before the session ends, so
  /// ending the frame drops only handles the reader did not keep. A
  /// cross-agent serialize moves the frame onto the parcel. The parcel drops
  /// it after the other agent reads, or as soon as that parcel is discarded.
  static RESOURCE_FRAMES: std::cell::RefCell<Vec<Vec<ResourceRelease>>> =
    const { std::cell::RefCell::new(Vec::new()) };
}

/// Drops one parked transfer allocation.
pub type ResourceRelease = Box<dyn FnOnce() + Send>;

static RESOURCE_BEGINS: Mutex<Vec<fn()>> = Mutex::new(Vec::new());
static RESOURCE_ENDS: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

/// Runs at the start and end of a resource frame. The end hook runs before
/// the frame's releases, so identity maps do not outlive the serialize.
pub fn add_resource_frame_hooks(begin: fn(), end: fn()) {
  RESOURCE_BEGINS.lock().expect("resource begins").push(begin);
  RESOURCE_ENDS.lock().expect("resource ends").push(end);
}

fn resource_begins() -> Vec<fn()> {
  RESOURCE_BEGINS.lock().expect("resource begins").clone()
}

fn resource_ends() -> Vec<fn()> {
  RESOURCE_ENDS.lock().expect("resource ends").clone()
}

/// Opens a frame for parked transfer allocations.
pub fn begin_resource_frame() {
  RESOURCE_FRAMES.with(|slot| slot.borrow_mut().push(Vec::new()));
  for begin in resource_begins() {
    begin();
  }
}

/// Records a release for the current frame.
///
/// The frame must be open. A transfer writer runs inside one.
pub fn note_resource_release(release: ResourceRelease) {
  RESOURCE_FRAMES.with(|slot| {
    slot
      .borrow_mut()
      .last_mut()
      .expect("a clone frame is open")
      .push(release);
  });
}

/// Closes the current frame.
///
/// `release` runs each closure. Otherwise the caller keeps them, which is
/// how a parcel outlives serialize. An empty stack is left alone.
pub fn end_resource_frame(release: bool) -> Vec<ResourceRelease> {
  let Some(frame) = RESOURCE_FRAMES.with(|slot| slot.borrow_mut().pop()) else {
    return Vec::new();
  };
  for end in resource_ends() {
    end();
  }
  if release {
    for release in frame {
      release();
    }
    Vec::new()
  } else {
    frame
  }
}

pub fn add_clone_enter(enter: CloneEnterFn) {
  ENTERS.lock().expect("clone enters").push(enter);
}

pub fn add_clone_discard(discard: CloneDiscardFn) {
  DISCARDS.lock().expect("clone discards").push(discard);
}

pub fn add_clone_finisher(finisher: CloneFinisher) {
  FINISHERS.lock().expect("clone finishers").push(finisher);
}

/// Opens one frame of stream pipes for `serialize_parcel`.
///
/// A same-realm clone uses the session frame instead. The parcel frame is
/// only the pipes started by that serialize.
pub type PipeCommit =
  fn(&mut v8::PinScope) -> Result<(), Option<v8::Global<v8::Value>>>;

static PIPE_BEGINS: Mutex<Vec<fn()>> = Mutex::new(Vec::new());
static PIPE_COMMITS: Mutex<Vec<PipeCommit>> = Mutex::new(Vec::new());
static PIPE_ABORTS: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

/// `begin` runs when a cross-agent serialize starts. `commit` starts the
/// pipes after that serialize succeeds. `abort` drops them when it fails,
/// without calling into JavaScript.
pub fn add_pipe_frame_hooks(begin: fn(), commit: PipeCommit, abort: fn()) {
  PIPE_BEGINS.lock().expect("pipe begins").push(begin);
  PIPE_COMMITS.lock().expect("pipe commits").push(commit);
  PIPE_ABORTS.lock().expect("pipe aborts").push(abort);
}

pub(crate) fn begin_pipe_frame() {
  for begin in PIPE_BEGINS.lock().expect("pipe begins").clone() {
    begin();
  }
}

pub(crate) fn commit_pipe_frame(
  scope: &mut v8::PinScope,
) -> Result<(), Option<v8::Global<v8::Value>>> {
  for commit in PIPE_COMMITS.lock().expect("pipe commits").clone() {
    commit(scope)?;
  }
  Ok(())
}

pub(crate) fn abort_pipe_frame() {
  for abort in PIPE_ABORTS.lock().expect("pipe aborts").clone() {
    abort();
  }
}

fn enter_hooks() -> Vec<CloneEnterFn> {
  ENTERS.lock().expect("clone enters").clone()
}

fn discard_hooks() -> Vec<CloneDiscardFn> {
  DISCARDS.lock().expect("clone discards").clone()
}

fn finisher_hooks() -> Vec<CloneFinisher> {
  FINISHERS.lock().expect("clone finishers").clone()
}

/// Pairs clone depth with finishers. Dropped sessions discard without
/// running JavaScript.
#[must_use]
pub(crate) struct CloneSession {
  live: bool,
}

impl CloneSession {
  pub(crate) fn enter() -> Self {
    CLONE_DEPTH.with(|cell| cell.set(cell.get().saturating_add(1)));
    begin_wasm_transfer();
    begin_sab_transfer();
    begin_resource_frame();
    for enter in enter_hooks() {
      enter();
    }
    Self { live: true }
  }

  pub(crate) fn exit(
    mut self,
    scope: &mut v8::PinScope,
    success: bool,
  ) -> Result<(), Option<v8::Global<v8::Value>>> {
    self.live = false;
    end_wasm_transfer();
    end_sab_transfer();
    // The reader already kept every allocation it needed. This drops the
    // rest, including a clone that failed before detach.
    end_resource_frame(true);
    let depth = CLONE_DEPTH.with(|cell| {
      let next = cell.get().saturating_sub(1);
      cell.set(next);
      next
    });
    let outermost = depth == 0;
    for finisher in finisher_hooks() {
      finisher(scope, success, outermost)?;
    }
    Ok(())
  }
}

impl Drop for CloneSession {
  fn drop(&mut self) {
    if !self.live {
      return;
    }
    self.live = false;
    end_wasm_transfer();
    end_sab_transfer();
    end_resource_frame(true);
    CLONE_DEPTH.with(|cell| cell.set(cell.get().saturating_sub(1)));
    for discard in discard_hooks() {
      discard();
    }
  }
}

/// Marks structured clone as a cross-isolate copy aimed at `target`.
pub fn set_cross_agent(enabled: bool, target: u64) {
  CROSS_AGENT.with(|cell| cell.set(enabled));
  CROSS_TARGET.with(|cell| cell.set(target));
}

pub fn cross_agent() -> bool {
  CROSS_AGENT.with(|cell| cell.get())
}

pub fn cross_target() -> u64 {
  CROSS_TARGET.with(|cell| cell.get())
}

pub(crate) fn take_structured_transfer() -> Vec<v8::Global<v8::Object>> {
  STRUCTURED_TRANSFER.with(|slot| std::mem::take(&mut *slot.borrow_mut()))
}

/// Objects the in-flight structured clone should transfer rather than copy.
pub fn set_structured_transfer(list: Vec<v8::Global<v8::Object>>) {
  STRUCTURED_TRANSFER.with(|slot| *slot.borrow_mut() = list);
}

pub fn clear_structured_transfer() {
  STRUCTURED_TRANSFER.with(|slot| slot.borrow_mut().clear());
}

pub fn is_structured_transfer(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> bool {
  STRUCTURED_TRANSFER.with(|slot| {
    slot.borrow().iter().any(|item| {
      let item = v8::Local::new(scope, item);
      item.strict_equals(object.into())
    })
  })
}

pub fn add_host_clone(write: CloneWriteFn, read: CloneReadFn) {
  WRITERS.lock().expect("clone writers").push(write);
  READERS.lock().expect("clone readers").push(read);
}

pub fn add_host_transfer(probe: TransferProbeFn) {
  PROBES.lock().expect("clone probes").push(probe);
}

pub fn add_host_detach(detach: HostDetachFn) {
  DETACHERS.lock().expect("clone detachers").push(detach);
}

/// One transferable kind that moves only after `write_value` succeeds.
///
/// `apply` and `abandon` each remove exactly the frame `begin` opened.
#[derive(Clone, Copy)]
struct TransferFrames {
  begin: fn(),
  precheck: fn(&mut v8::PinScope) -> bool,
  apply: fn(&mut v8::PinScope) -> bool,
  abandon: fn(),
}

static TRANSFER_FRAMES: Mutex<Vec<TransferFrames>> = Mutex::new(Vec::new());

/// Registers the begin, check, apply, and abandon steps for one transferable.
///
/// `begin` opens a frame. `precheck` sees that frame and does not remove it.
/// `apply` removes it, moves the objects, and returns false when a move
/// fails. `abandon` removes it and leaves the objects where they were.
pub fn add_transfer_frames(
  begin: fn(),
  precheck: fn(&mut v8::PinScope) -> bool,
  apply: fn(&mut v8::PinScope) -> bool,
  abandon: fn(),
) {
  TRANSFER_FRAMES
    .lock()
    .expect("transfer frames")
    .push(TransferFrames {
      begin,
      precheck,
      apply,
      abandon,
    });
}

fn transfer_frames() -> Vec<TransferFrames> {
  TRANSFER_FRAMES.lock().expect("transfer frames").clone()
}

/// Holds transfer frames for one serialize.
///
/// [`Self::commit`] moves every recorded object. Dropping the guard before
/// that leaves those objects where they were.
#[must_use]
pub struct HostTransferGuard {
  active: bool,
}

impl HostTransferGuard {
  pub fn enter() -> Self {
    for frame in transfer_frames() {
      (frame.begin)();
    }
    Self { active: true }
  }

  /// Moves every object recorded in this serialize.
  ///
  /// Returns false when one of them can no longer move. A failed check
  /// moves nothing. A move that fails after that check has already moved
  /// the earlier objects of that kind; the remaining kinds stay put.
  /// Dropping the guard before this runs discards every frame.
  pub fn commit(&mut self, scope: &mut v8::PinScope) -> bool {
    let frames = transfer_frames();
    for frame in &frames {
      if !(frame.precheck)(scope) {
        return false;
      }
    }
    let mut ok = true;
    for frame in &frames {
      if ok {
        ok = (frame.apply)(scope);
      } else {
        (frame.abandon)();
      }
    }
    self.active = false;
    ok
  }
}

impl Drop for HostTransferGuard {
  fn drop(&mut self) {
    if !self.active {
      return;
    }
    for frame in transfer_frames() {
      (frame.abandon)();
    }
  }
}

fn probes() -> Vec<TransferProbeFn> {
  PROBES.lock().expect("clone probes").clone()
}

fn detachers() -> Vec<HostDetachFn> {
  DETACHERS.lock().expect("clone detachers").clone()
}

/// First registered probe that recognizes `object` wins.
pub fn host_transfer_status(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> TransferStatus {
  for probe in probes() {
    match probe(scope, object) {
      TransferStatus::Skip => {}
      status => return status,
    }
  }
  TransferStatus::Skip
}

/// Closes transferred `ImageBitmap`, `AudioData`, and `VideoFrame` values.
///
/// Call this after serialization succeeds and before the transfer list is
/// restored. `MessagePort` and `OffscreenCanvas` move in
/// [`HostTransferGuard::commit`], after `write_value` has succeeded.
pub fn detach_structured_transfers(scope: &mut v8::PinScope) {
  let objects = STRUCTURED_TRANSFER.with(|slot| slot.borrow().clone());
  let detachers = detachers();
  for object in objects {
    let object = v8::Local::new(scope, object);
    for detach in &detachers {
      detach(scope, object);
    }
  }
}

/// Splits a transfer list into host objects and `ArrayBuffer`s.
pub fn collect_transfers(
  scope: &mut v8::PinScope,
  list: v8::Local<v8::Array>,
  kind: TransferKind,
) -> Result<TransferList, TransferReject> {
  let mut objects = Vec::new();
  let mut buffers = Vec::new();
  for index in 0..list.length() {
    let Some(item) = list.get_index(scope, index) else {
      return Err(TransferReject::Pending);
    };
    if item.is_null_or_undefined() {
      return Err(TransferReject::Type(
        "The transfer list cannot contain null or undefined",
      ));
    }
    if item.is_shared_array_buffer() {
      let message = match kind {
        TransferKind::Message => "A SharedArrayBuffer cannot be transferred",
        TransferKind::StructuredClone | TransferKind::Owning => {
          "The value cannot be transferred"
        }
      };
      return Err(TransferReject::DataClone(message));
    }
    if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(item) {
      push_buffer(scope, &mut buffers, buffer, kind)?;
      continue;
    }
    // HTML transferable objects include an ArrayBuffer, not a view of one.
    if v8::Local::<v8::ArrayBufferView>::try_from(item).is_ok() {
      return Err(TransferReject::DataClone("The value cannot be transferred"));
    }
    let Ok(object) = v8::Local::<v8::Object>::try_from(item) else {
      return Err(TransferReject::DataClone("The value cannot be transferred"));
    };
    if !object.is_api_wrapper() {
      return Err(TransferReject::DataClone("The value cannot be transferred"));
    }
    match host_transfer_status(scope, object) {
      TransferStatus::Skip => {
        return Err(TransferReject::DataClone(
          "The value cannot be transferred",
        ));
      }
      TransferStatus::Detached => {
        return Err(TransferReject::DataClone(
          "The object could not be cloned.",
        ));
      }
      TransferStatus::Ready => {}
    }
    if objects.iter().any(|existing| {
      let existing: v8::Local<v8::Object> = v8::Local::new(scope, existing);
      existing.strict_equals(object.into())
    }) {
      let message = match kind {
        TransferKind::Owning => "The value is already in the transfer list",
        TransferKind::Message | TransferKind::StructuredClone => {
          "The object is already in the transfer list"
        }
      };
      return Err(TransferReject::DataClone(message));
    }
    objects.push(v8::Global::new(scope, object));
  }
  Ok(TransferList { objects, buffers })
}

fn push_buffer(
  scope: &mut v8::PinScope,
  buffers: &mut Vec<v8::Global<v8::ArrayBuffer>>,
  buffer: v8::Local<v8::ArrayBuffer>,
  kind: TransferKind,
) -> Result<(), TransferReject> {
  if array_buffer_transfer_blocked(scope, buffer) {
    return Err(TransferReject::Type(
      "The ArrayBuffer is mapped and cannot be detached",
    ));
  }
  if buffer.was_detached() || !buffer.is_detachable() {
    return Err(TransferReject::DataClone(
      "The ArrayBuffer cannot be transferred",
    ));
  }
  if buffers.iter().any(|existing| {
    let existing: v8::Local<v8::ArrayBuffer> = v8::Local::new(scope, existing);
    existing.strict_equals(buffer.into())
  }) {
    let message = match kind {
      TransferKind::Owning => "The value is already in the transfer list",
      TransferKind::Message | TransferKind::StructuredClone => {
        "The ArrayBuffer is already in the transfer list"
      }
    };
    return Err(TransferReject::DataClone(message));
  }
  buffers.push(v8::Global::new(scope, buffer));
  Ok(())
}

pub(crate) fn writers() -> Vec<CloneWriteFn> {
  WRITERS.lock().expect("clone writers").clone()
}

pub(crate) fn readers() -> Vec<CloneReadFn> {
  READERS.lock().expect("clone readers").clone()
}

pub(crate) fn write_host_object(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  value_serializer: &dyn v8::ValueSerializerHelper,
) -> Option<bool> {
  for write in writers() {
    match write(scope, object, value_serializer) {
      WriteResult::Skip => {}
      WriteResult::Wrote => return Some(true),
      WriteResult::Failed => return None,
    }
  }
  reject_clone(scope);
  None
}

pub(crate) fn read_host_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value_deserializer: &dyn v8::ValueDeserializerHelper,
) -> Option<v8::Local<'s, v8::Object>> {
  let mut tag = 0u32;
  if !value_deserializer.read_uint32(&mut tag) {
    reject_clone(scope);
    return None;
  }
  for read in readers() {
    match read(scope, tag, value_deserializer) {
      ReadResult::Skip => {}
      ReadResult::Failed => return None,
      ReadResult::Done(object) => {
        return Some(v8::Local::new(scope, object));
      }
    }
  }
  reject_clone(scope);
  None
}

pub fn reject_clone(scope: &mut v8::PinScope) {
  throw_data_clone(scope, "The object could not be cloned.");
}

pub(crate) fn throw_data_clone(scope: &mut v8::PinScope, message: &str) {
  if host_read_depth() > 0 {
    // `ValueDeserializer::ReadObject` opens `DisallowJavascriptExecution`.
    // `DOMException`'s constructor captures a stack through `Function::Call`
    // and that aborts the isolate. The caller returns failure; V8 then raises
    // its own deserialization error without running JavaScript. The outermost
    // `read_host_value` replaces that error with `DataCloneError`.
    note_deferred_clone_error(message);
    return;
  }
  crate::op::throw_dom(scope, "DataCloneError", message);
}

pub fn write_bytes(helper: &dyn v8::ValueSerializerHelper, bytes: &[u8]) {
  helper.write_uint64(bytes.len() as u64);
  if !bytes.is_empty() {
    helper.write_raw_bytes(bytes);
  }
}

pub fn read_bytes(helper: &dyn v8::ValueDeserializerHelper) -> Option<Vec<u8>> {
  let mut len = 0u64;
  if !helper.read_uint64(&mut len) {
    return None;
  }
  let len = usize::try_from(len).ok()?;
  if len == 0 {
    return Some(Vec::new());
  }
  Some(helper.read_raw_bytes(len)?.to_vec())
}

pub fn write_text(helper: &dyn v8::ValueSerializerHelper, text: &str) -> bool {
  let bytes = text.as_bytes();
  let Ok(len) = u32::try_from(bytes.len()) else {
    return false;
  };
  helper.write_uint32(len);
  if len > 0 {
    helper.write_raw_bytes(bytes);
  }
  true
}

pub fn read_text(helper: &dyn v8::ValueDeserializerHelper) -> Option<String> {
  let mut len = 0u32;
  if !helper.read_uint32(&mut len) {
    return None;
  }
  if len == 0 {
    return Some(String::new());
  }
  let bytes = helper.read_raw_bytes(len as usize)?;
  String::from_utf8(bytes.to_vec()).ok()
}

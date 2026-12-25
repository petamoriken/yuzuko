//! GPU buffers, textures, shaders, and pipeline objects.

#![allow(clippy::too_many_arguments)]

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use yuzuko_core::op::{Js, New, OpError};
use yuzuko_macros::op;

use crate::js;
use crate::label::ObjectLabel;
use crate::state::Handle;

struct MappedView {
  /// Offset from the start of the buffer.
  offset: u64,
  size: u64,
  buffer: v8::Global<v8::ArrayBuffer>,
  /// Matches `[[ArrayBufferDetachKey]]`. `unmap` detaches with this key.
  key: v8::Global<v8::Value>,
}

struct Mapped {
  offset: u64,
  size: u64,
  /// `GPUMapMode` bits. Read is 1 and write is 2.
  mode: u32,
  bytes: Vec<u8>,
  views: Vec<MappedView>,
  /// The wgpu buffer is mapped, so `unmap` must call `Buffer::unmap`.
  gpu_mapped: bool,
}

enum PendingAction {
  Map {
    offset: u64,
    size: u64,
    mode: u32,
    /// Set by wgpu when it was asked to map, to whether the mapping worked.
    done: Option<Arc<OnceLock<bool>>>,
  },
  Reject {
    name: &'static str,
    message: String,
  },
}

struct PendingMap {
  generation: u64,
  resolver: v8::Global<v8::PromiseResolver>,
  action: PendingAction,
}

pub struct GpuBuffer {
  buffer: RefCell<Option<wgpu::Buffer>>,
  lost: Arc<AtomicBool>,
  device_id: u64,
  size: u64,
  /// Usage bits passed to `createBuffer`, kept after `destroy`.
  usage: u32,
  valid: bool,
  destroyed: Cell<bool>,
  mapped: RefCell<Option<Mapped>>,
  pending: RefCell<Option<PendingMap>>,
  /// Bumped when a pending map is aborted so the later task does nothing.
  map_generation: Cell<u64>,
  /// True while `mapState` is `"pending"` or `"mapped"`. `writeBuffer` and
  /// `submit` read it at the call. Recording a copy does not.
  map_in_use: Arc<AtomicBool>,
  /// Identifies this buffer's entries in `LIVE_MAPPINGS`.
  mapping_owner: u64,
  label: ObjectLabel,
}

/// Next `GpuBuffer::mapping_owner`.
static NEXT_MAPPING_OWNER: AtomicU64 = AtomicU64::new(1);
/// Next `GpuTexture` id. The wgpu texture is not an id: invalid textures
/// share one stand-in, so two JavaScript textures would look identical.
static NEXT_TEXTURE: AtomicU64 = AtomicU64::new(1);

fn next_texture_id() -> u64 {
  NEXT_TEXTURE.fetch_add(1, Ordering::Relaxed)
}

unsafe impl v8::cppgc::GarbageCollected for GpuBuffer {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUBuffer"
  }
}

impl GpuBuffer {
  fn new(
    buffer: wgpu::Buffer,
    lost: Arc<AtomicBool>,
    device_id: u64,
    size: u64,
    label: Option<String>,
    usage: u32,
    valid: bool,
  ) -> Self {
    Self {
      buffer: RefCell::new(Some(buffer)),
      lost,
      device_id,
      size,
      usage,
      valid,
      destroyed: Cell::new(false),
      mapped: RefCell::new(None),
      pending: RefCell::new(None),
      map_generation: Cell::new(0),
      map_in_use: Arc::new(AtomicBool::new(false)),
      mapping_owner: NEXT_MAPPING_OWNER
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
      label: ObjectLabel::new(label),
    }
  }

  fn release_mapping(&self, scope: &mut v8::PinScope, writeback: bool) {
    let Some(mut mapped) = self.mapped.borrow_mut().take() else {
      return;
    };
    self.map_in_use.store(false, Ordering::SeqCst);
    if writeback {
      absorb_views(scope, &mut mapped);
    }
    let Some(buffer) = self.buffer.borrow().clone() else {
      detach_views(scope, &mapped);
      return;
    };
    let read = (mapped.mode & MAP_READ_BIT) != 0;
    let write = (mapped.mode & MAP_WRITE_BIT) != 0;
    if writeback && write && !read && mapped.size > 0 {
      let end = mapped.offset + mapped.size;
      if let Ok(mut view) =
        buffer.slice(mapped.offset..end).get_mapped_range_mut()
      {
        view.copy_from_slice(&mapped.bytes);
      }
    }
    if mapped.gpu_mapped {
      buffer.unmap();
    }
    if writeback
      && read
      && write
      && mapped.size > 0
      && buffer.usage().contains(wgpu::BufferUsages::COPY_DST)
      && let Ok(handle) = device_of(&self.lost)
    {
      handle
        .queue
        .write_buffer(&buffer, mapped.offset, &mapped.bytes);
    }
    detach_views(scope, &mapped);
  }

  pub(crate) fn map_blocks_use(&self) -> bool {
    self.map_in_use.load(Ordering::SeqCst)
  }

  pub(crate) fn map_use_flag(&self) -> Arc<AtomicBool> {
    Arc::clone(&self.map_in_use)
  }

  pub(crate) fn alive(&self) -> Result<wgpu::Buffer, OpError> {
    if self.lost.load(Ordering::SeqCst) {
      return Err(crate::state::device_lost_error());
    }
    self.buffer.borrow().clone().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The buffer is destroyed")
    })
  }

  pub(crate) fn is_destroyed(&self) -> bool {
    self.destroyed.get()
  }

  pub(crate) fn is_lost(&self) -> bool {
    self.lost.load(Ordering::SeqCst)
  }

  /// The allocation, including after the device is lost. `None` after
  /// `GPUBuffer.destroy`.
  pub(crate) fn recorded(&self) -> Option<wgpu::Buffer> {
    self.buffer.borrow().clone()
  }

  pub(crate) fn is_valid(&self) -> bool {
    self.valid
  }

  pub(crate) fn byte_size(&self) -> u64 {
    self.size
  }

  pub(crate) fn usage_bits(&self) -> u32 {
    self.usage
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  /// Validation for a buffer that is not already mapped or pending.
  /// A failure is reported before the returned message rejects the promise.
  fn map_request(
    &self,
    mode: u32,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(u64, u64), &'static str> {
    let message = if self.destroyed.get() {
      Some("The buffer is destroyed")
    } else if !self.valid {
      Some("The buffer is invalid")
    } else if mode != MAP_READ_BIT && mode != MAP_WRITE_BIT {
      Some("The map mode is invalid")
    } else if (mode & MAP_READ_BIT) != 0 && (self.usage & MAP_READ_BIT) == 0 {
      Some("The buffer is not mappable for reading")
    } else if (mode & MAP_WRITE_BIT) != 0 && (self.usage & MAP_WRITE_BIT) == 0 {
      Some("The buffer is not mappable for writing")
    } else {
      None
    };
    if let Some(message) = message {
      crate::state::report_validation(self.device_id, message);
      return Err(message);
    }
    let offset = offset.map(|value| value.0).unwrap_or(0);
    match checked_map_size(self.size, offset, size.map(|value| value.0)) {
      Ok(size) => Ok((offset, size)),
      Err(message) => {
        crate::state::report_validation(
          self.device_id,
          "The map range is outside the buffer",
        );
        Err(message)
      }
    }
  }

  fn fail_map(&self, message: &str) -> OpError {
    crate::state::report_validation(self.device_id, message);
    OpError::dom("OperationError", message.to_string())
  }

  fn abort_pending(&self, scope: &mut v8::PinScope, message: &str) {
    let pending = self.pending.borrow_mut().take();
    if pending.is_none() {
      return;
    }
    self.map_in_use.store(false, Ordering::SeqCst);
    self
      .map_generation
      .set(self.map_generation.get().wrapping_add(1));
    if let Some(pending) = pending {
      self.cancel_map(&pending.action);
      let resolver = v8::Local::new(scope, &pending.resolver);
      js::reject(
        scope,
        resolver,
        OpError::dom("AbortError", message.to_string()),
      );
    }
  }

  fn begin_pending(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
    action: PendingAction,
  ) -> Js {
    let resolver = v8::PromiseResolver::new(scope).unwrap();
    let promise = resolver.get_promise(scope);
    let generation = self.map_generation.get().wrapping_add(1);
    self.map_generation.set(generation);
    *self.pending.borrow_mut() = Some(PendingMap {
      generation,
      resolver: v8::Global::new(scope, resolver),
      action,
    });
    self.map_in_use.store(true, Ordering::SeqCst);
    let object = v8::Global::new(scope, object);
    let finish = move |scope: &mut v8::PinScope| {
      let local = v8::Local::new(scope, &object);
      if let Some(buffer) = host_buffer(scope, local.into()) {
        buffer.finish_pending(scope, generation);
      }
    };
    // A macrotask, not a microtask. `mapState` stays `"pending"` until the
    // caller's `queueMicrotask` has run.
    match self.start_map() {
      Some((device, done)) => {
        let lost = Arc::clone(&self.lost);
        yuzuko_window::after_gpu(
          device,
          move || done.get().is_some() || lost.load(Ordering::SeqCst),
          finish,
        );
      }
      None => yuzuko_core::enqueue(finish),
    }
    Js::new(scope, promise)
  }

  fn finish_pending(&self, scope: &mut v8::PinScope, generation: u64) {
    let pending = {
      let mut slot = self.pending.borrow_mut();
      match slot.as_ref() {
        Some(pending) if pending.generation == generation => slot.take(),
        _ => None,
      }
    };
    let Some(pending) = pending else {
      return;
    };
    let error = match pending.action {
      PendingAction::Reject { name, message } => {
        Some(OpError::dom(name, message))
      }
      PendingAction::Map {
        offset,
        size,
        mode,
        done,
      } => self.perform_map(offset, size, mode, done.as_deref()).err(),
    };
    let resolver = v8::Local::new(scope, &pending.resolver);
    match error {
      Some(error) => {
        self.map_in_use.store(false, Ordering::SeqCst);
        js::reject(scope, resolver, error);
      }
      None => {
        let value: v8::Local<v8::Value> = v8::undefined(scope).into();
        resolver.resolve(scope, value);
      }
    }
  }

  /// Asks wgpu to map the pending range. `None` when there is nothing to wait
  /// for, and [`Self::perform_map`] then reports why.
  fn start_map(&self) -> Option<(wgpu::Device, Arc<OnceLock<bool>>)> {
    let mut pending = self.pending.borrow_mut();
    let PendingAction::Map {
      offset,
      size,
      mode,
      done,
    } = &mut pending.as_mut()?.action
    else {
      return None;
    };
    if *size == 0 || self.destroyed.get() {
      return None;
    }
    let buffer = self.buffer.borrow().clone()?;
    let handle = device_of(&self.lost).ok()?;
    let host_mode = if (*mode & MAP_READ_BIT) != 0 {
      wgpu::MapMode::Read
    } else {
      wgpu::MapMode::Write
    };
    // `writeBuffer` stays in the queue until a submit. Mapping has to see it.
    handle.queue.submit([]);
    let mapped = Arc::new(OnceLock::new());
    *done = Some(Arc::clone(&mapped));
    let called = Arc::clone(&mapped);
    buffer.slice(*offset..*offset + *size).map_async(
      host_mode,
      move |result| {
        let _ = called.set(result.is_ok());
      },
    );
    Some((handle.device.clone(), mapped))
  }

  /// Cancels a mapping wgpu was asked for and has not handed out.
  fn cancel_map(&self, action: &PendingAction) {
    if matches!(action, PendingAction::Map { done: Some(_), .. })
      && let Some(buffer) = self.buffer.borrow().as_ref()
    {
      buffer.unmap();
    }
  }

  fn perform_map(
    &self,
    offset: u64,
    size: u64,
    mode: u32,
    done: Option<&OnceLock<bool>>,
  ) -> Result<(), OpError> {
    if self.lost.load(Ordering::SeqCst) {
      return Err(OpError::dom("AbortError", "The GPU device is lost"));
    }
    if self.destroyed.get() {
      return Err(OpError::dom("AbortError", "The buffer was destroyed"));
    }
    if size == 0 {
      *self.mapped.borrow_mut() = Some(Mapped {
        offset,
        size,
        mode,
        bytes: Vec::new(),
        views: Vec::new(),
        gpu_mapped: false,
      });
      return Ok(());
    }
    let Some(buffer) = self.buffer.borrow().clone() else {
      return Err(OpError::dom("AbortError", "The buffer was destroyed"));
    };
    let end = offset + size;
    if done.and_then(OnceLock::get) != Some(&true) {
      return Err(self.fail_map("mapAsync failed"));
    }
    let bytes = match buffer.slice(offset..end).get_mapped_range() {
      Ok(view) => view.to_vec(),
      Err(_) => {
        buffer.unmap();
        return Err(self.fail_map("mapAsync failed"));
      }
    };
    *self.mapped.borrow_mut() = Some(Mapped {
      offset,
      size,
      mode,
      bytes,
      views: Vec::new(),
      gpu_mapped: true,
    });
    Ok(())
  }
}

#[op(name = "GPUBuffer")]
impl GpuBuffer {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  #[getter]
  fn size(&self) -> f64 {
    self.size as f64
  }

  #[getter]
  fn map_state(&self) -> String {
    if self.mapped.borrow().is_some() {
      "mapped".to_string()
    } else if self.pending.borrow().is_some() {
      "pending".to_string()
    } else {
      "unmapped".to_string()
    }
  }

  #[getter]
  fn usage(&self) -> u32 {
    self.usage
  }

  fn destroy(&self, scope: &mut v8::PinScope) {
    self.abort_pending(scope, "The buffer was destroyed");
    self.release_mapping(scope, false);
    if !self.destroyed.replace(true)
      && let Some(buffer) = self.buffer.borrow().as_ref()
    {
      buffer.destroy();
    }
  }

  fn map_async(
    &self,
    #[this] object: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
    mode: u32,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Js {
    let busy =
      self.mapped.borrow().is_some() || self.pending.borrow().is_some();
    if busy {
      return js::promise_rejected(
        scope,
        self.fail_map("The buffer is already mapped"),
      );
    }
    let action = if self.lost.load(Ordering::SeqCst) {
      PendingAction::Reject {
        name: "AbortError",
        message: "The GPU device is lost".to_string(),
      }
    } else {
      match self.map_request(mode, offset, size) {
        Ok((offset, size)) => PendingAction::Map {
          offset,
          size,
          mode,
          done: None,
        },
        Err(message) => PendingAction::Reject {
          name: "OperationError",
          message: message.to_string(),
        },
      }
    };
    self.begin_pending(scope, object, action)
  }

  fn get_mapped_range(
    &self,
    scope: &mut v8::PinScope,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<Js, OpError> {
    let mut slot = self.mapped.borrow_mut();
    let Some(mapped) = slot.as_mut() else {
      return Err(OpError::dom("OperationError", "The buffer is not mapped"));
    };
    let offset = offset.map(|value| value.0).unwrap_or(0);
    let size = match mapped_subrange(
      self.size,
      mapped.offset,
      mapped.size,
      offset,
      size.map(|value| value.0),
    ) {
      Ok(size) => size,
      Err(message) => {
        return Err(OpError::dom("OperationError", message));
      }
    };
    let end = offset + size;
    for view in &mapped.views {
      let view_end = view.offset + view.size;
      if offset < view_end && view.offset < end {
        return Err(OpError::dom(
          "OperationError",
          "The mapped ranges overlap",
        ));
      }
    }
    let bytes = if size == 0 {
      Vec::new()
    } else {
      let start = (offset - mapped.offset) as usize;
      mapped.bytes[start..start + size as usize].to_vec()
    };
    let buffer = yuzuko_winter::array_buffer(scope, bytes);
    let key_object = v8::Object::new(scope);
    let key: v8::Local<v8::Value> = key_object.into();
    buffer.set_detach_key(key);
    track_mapping(scope, self.device_id, self.mapping_owner, buffer, key);
    mapped.views.push(MappedView {
      offset,
      size,
      buffer: v8::Global::new(scope, buffer),
      key: v8::Global::new(scope, key),
    });
    Ok(Js::new(scope, buffer))
  }

  fn unmap(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    self.abort_pending(scope, "The map was aborted");
    self.release_mapping(scope, true);
    Ok(())
  }
}

impl Drop for GpuBuffer {
  fn drop(&mut self) {
    self.pending.borrow_mut().take();
    self
      .map_generation
      .set(self.map_generation.get().wrapping_add(1));
    // A buffer collected while mapped cannot unmap later, so its views
    // stop blocking a transfer and their handles are released.
    forget_owner_mappings(self.mapping_owner);
    let mapped = self.mapped.borrow_mut().take();
    if mapped.is_some_and(|mapped| mapped.gpu_mapped)
      && let Some(buffer) = self.buffer.borrow().as_ref()
    {
      buffer.unmap();
    }
  }
}

pub struct GpuTexture {
  texture: Rc<RefCell<Option<wgpu::Texture>>>,
  destroyed: Arc<AtomicBool>,
  lost: Arc<AtomicBool>,
  device_id: u64,
  /// Stable id for usage-scope checks. See `NEXT_TEXTURE`.
  id: u64,
  width: u32,
  height: u32,
  format: wgpu::TextureFormat,
  sample_count: u32,
  /// Usage bits of the texture that was created, kept after `destroy`.
  usage: u32,
  /// Shape from the descriptor. Getters report this even when `allocated`
  /// is false and the wgpu texture is the 1×1 stand-in.
  requested_dimension: wgpu::TextureDimension,
  requested_depth: u32,
  requested_mips: u32,
  /// The wgpu texture matches the requested dimension, mip count, and depth.
  /// False for a validation error, out of memory, or a `create_texture` panic.
  allocated: bool,
  /// `None` when the device has `core-features-and-limits`.
  /// Otherwise the content-timeline binding dimension.
  binding_view: Option<wgpu::TextureViewDimension>,
  /// False when `createTexture` recorded a validation error.
  valid: bool,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuTexture {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUTexture"
  }
}

impl GpuTexture {
  pub fn from_parts(
    texture: wgpu::Texture,
    destroyed: Arc<AtomicBool>,
    lost: Arc<AtomicBool>,
    device_id: u64,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    label: Option<String>,
    sample_count: u32,
    usage: u32,
    valid: bool,
    allocated: bool,
    requested_dimension: wgpu::TextureDimension,
    requested_depth: u32,
    requested_mips: u32,
    binding_view: Option<wgpu::TextureViewDimension>,
  ) -> Self {
    Self {
      texture: Rc::new(RefCell::new(Some(texture))),
      destroyed,
      lost,
      device_id,
      id: next_texture_id(),
      width,
      height,
      format,
      sample_count,
      usage,
      requested_dimension,
      requested_depth,
      requested_mips,
      allocated,
      binding_view,
      valid,
      label: ObjectLabel::new(label),
    }
  }

  pub fn texture_slot(&self) -> Rc<RefCell<Option<wgpu::Texture>>> {
    Rc::clone(&self.texture)
  }

  pub fn destroyed_flag(&self) -> Arc<AtomicBool> {
    Arc::clone(&self.destroyed)
  }

  pub fn texture(&self) -> Result<wgpu::Texture, OpError> {
    if self.lost.load(Ordering::SeqCst) || self.destroyed.load(Ordering::SeqCst)
    {
      return Err(OpError::dom(
        "InvalidStateError",
        "The texture is destroyed",
      ));
    }
    self.texture.borrow().clone().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The texture is destroyed")
    })
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub(crate) fn is_destroyed(&self) -> bool {
    self.destroyed.load(Ordering::SeqCst)
  }

  pub(crate) fn is_lost(&self) -> bool {
    self.lost.load(Ordering::SeqCst)
  }

  pub(crate) fn is_valid(&self) -> bool {
    self.valid
  }

  pub(crate) fn wgpu_texture(&self) -> Option<wgpu::Texture> {
    self.texture.borrow().clone()
  }

  /// The format from `createTexture`, including when the allocation is the
  /// 1×1 stand-in.
  pub(crate) fn wgpu_format(&self) -> wgpu::TextureFormat {
    self.format
  }

  pub(crate) fn wgpu_dimension(&self) -> wgpu::TextureDimension {
    self.requested_dimension
  }

  /// Descriptor size, including when the allocation is the 1×1 stand-in.
  pub(crate) fn requested_width(&self) -> u32 {
    self.width
  }

  pub(crate) fn requested_height(&self) -> u32 {
    self.height
  }

  pub(crate) fn requested_depth(&self) -> u32 {
    self.requested_depth
  }

  pub(crate) fn requested_mips(&self) -> u32 {
    self.requested_mips
  }

  pub(crate) fn sample_count(&self) -> u32 {
    self.sample_count
  }

  pub(crate) fn usage_bits(&self) -> u32 {
    self.usage
  }

  /// A view after the device is lost. The call returns. It does not throw.
  fn lost_view(&self) -> Result<GpuTextureView, OpError> {
    let device = crate::state::wgpu_device(self.device_id)?;
    let texture = match self.texture.borrow().clone() {
      Some(texture) => texture,
      None => device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
          width: 1,
          height: 1,
          depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
      }),
    };
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Ok(GpuTextureView {
      view: RefCell::new(Some(view)),
      device_id: self.device_id,
      texture_id: self.id,
      base_mip: 0,
      mip_count: 1,
      base_layer: 0,
      layer_count: 1,
      aspect: wgpu::TextureAspect::All,
      format: self.format,
      binding_mismatch: false,
      invalid: true,
      destroyed: Arc::clone(&self.destroyed),
      usage: self.usage,
      label: ObjectLabel::new(None),
    })
  }

  /// The view `createView(descriptor)` returns. A `GPUTexture` bind group
  /// resource uses this with no descriptor, which is its default view, and
  /// does not `report` an invalid texture: `createBindGroup` records that
  /// error once.
  pub(crate) fn build_view(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
    report: bool,
  ) -> Result<GpuTextureView, OpError> {
    if self.lost.load(Ordering::SeqCst) {
      return self.lost_view();
    }
    let parts = match descriptor {
      Some(value) if !value.is_null_or_undefined() => {
        texture_view_parts(scope, value)?
      }
      _ => TextureViewParts::default(),
    };
    let features = device_of(&self.lost)?.device.features();
    let format = match parts.format {
      Some(view_format) => require_texture_format(features, view_format)?,
      None => self.format,
    };
    let resolved = resolve_view(
      self.requested_dimension,
      self.width,
      self.height,
      self.requested_depth,
      self.requested_mips,
      &parts,
    );
    let destroyed = self.destroyed.load(Ordering::SeqCst);
    let usage_invalid = view_usage_invalid(
      self.usage,
      parts.usage,
      format,
      features,
      tier1_enabled(self.device_id, features),
    );
    // `cube-array` is rejected only on a compatibility device that does not
    // have `core-features-and-limits`. A mismatched binding dimension is
    // reported by `createBindGroup`, not here.
    let cube_array = crate::state::enforce_compat(self.device_id)
      && resolved.dimension == wgpu::TextureViewDimension::CubeArray;
    let binding_mismatch = crate::state::enforce_compat(self.device_id)
      && self
        .binding_view
        .is_some_and(|binding| binding != resolved.dimension);
    // A destroyed texture still returns a view. An invalid texture records
    // one validation error and returns a view of the stand-in.
    let mut invalid = !destroyed
      && (!self.valid || usage_invalid || resolved.invalid || cube_array);
    if invalid && report {
      crate::state::report_validation(
        self.device_id,
        "The texture view descriptor is invalid",
      );
    }
    let held = self.texture.borrow().clone();
    let texture = match held {
      Some(texture) => texture,
      None if destroyed && self.valid && self.allocated => {
        self.destroyed_stand_in()?
      }
      None => placeholder_texture(&self.lost)?,
    };
    // The stand-in is 2D with one mip and one layer. A descriptor it would
    // reject must not reach wgpu: that would be a second error, or an error
    // for a request that is valid against the descriptor the caller passed.
    // An allocated texture uses the resolved view, including dimension, mips,
    // and layers. A tier-1 usage can be legal on the JavaScript texture and
    // absent from the wgpu texture. Omit it so the view does not fail.
    let fits = if self.allocated {
      !destroyed && !usage_invalid && !resolved.invalid
    } else {
      !destroyed
        && !usage_invalid
        && !resolved.invalid
        && view_fits_stand_in(&resolved)
    };
    let descriptor = if fits {
      let usage = parts.usage.map(wgpu::TextureUsages::from_bits_truncate);
      let usage = usage.filter(|bits| {
        format
          .guaranteed_format_features(features)
          .allowed_usages
          .contains(*bits)
      });
      wgpu::TextureViewDescriptor {
        label: parts.label.as_deref(),
        format: parts.format.map(|_| format),
        dimension: Some(resolved.dimension),
        usage,
        aspect: parts.aspect,
        base_mip_level: resolved.base_mip,
        mip_level_count: Some(resolved.mip_count),
        base_array_layer: resolved.base_layer,
        array_layer_count: Some(resolved.layer_count),
      }
    } else {
      wgpu::TextureViewDescriptor {
        label: parts.label.as_deref(),
        ..Default::default()
      }
    };
    let view = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
      texture.create_view(&descriptor)
    }));
    let view = match view {
      Ok(view) => view,
      Err(_) => {
        if !invalid && report {
          crate::state::report_validation(
            self.device_id,
            "The texture view descriptor is invalid",
          );
        }
        invalid = true;
        texture.create_view(&wgpu::TextureViewDescriptor {
          label: parts.label.as_deref(),
          ..Default::default()
        })
      }
    };
    Ok(GpuTextureView {
      view: RefCell::new(Some(view)),
      device_id: self.device_id,
      texture_id: self.id,
      base_mip: resolved.base_mip,
      mip_count: resolved.mip_count,
      base_layer: resolved.base_layer,
      layer_count: resolved.layer_count,
      aspect: parts.aspect,
      format,
      binding_mismatch,
      invalid,
      destroyed: Arc::clone(&self.destroyed),
      usage: self.usage,
      label: ObjectLabel::new(parts.label),
    })
  }

  /// The wgpu texture behind a view of a texture that was destroyed before
  /// the view was created. It keeps the format, sample count, and usage, so a
  /// bind group that would accept the texture accepts it. That bind group is
  /// still valid: WebGPU reports a destroyed texture when it is submitted.
  fn destroyed_stand_in(&self) -> Result<wgpu::Texture, OpError> {
    let handle = device_of(&self.lost)?;
    let features = handle.device.features();
    let usage = wgpu::TextureUsages::from_bits_truncate(self.usage)
      & self
        .format
        .guaranteed_format_features(features)
        .allowed_usages;
    let (width, height) = self.format.block_dimensions();
    let _validation = handle
      .device
      .push_error_scope(wgpu::ErrorFilter::Validation);
    let created =
      std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle.device.create_texture(&wgpu::TextureDescriptor {
          label: None,
          size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
          },
          mip_level_count: 1,
          sample_count: self.sample_count,
          dimension: wgpu::TextureDimension::D2,
          format: self.format,
          usage,
          view_formats: &[],
        })
      }));
    match created {
      Ok(texture) => Ok(texture),
      Err(_) => placeholder_texture(&self.lost),
    }
  }
}

#[op(name = "GPUTexture")]
impl GpuTexture {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  #[getter]
  fn format(&self) -> String {
    format_name(self.format).to_string()
  }

  #[getter]
  fn width(&self) -> u32 {
    self.width
  }

  #[getter]
  fn height(&self) -> u32 {
    self.height
  }

  #[getter]
  fn depth_or_array_layers(&self) -> u32 {
    self.requested_depth
  }

  #[getter]
  fn dimension(&self) -> String {
    texture_dimension_name(self.requested_dimension).to_string()
  }

  #[getter]
  fn mip_level_count(&self) -> u32 {
    self.requested_mips
  }

  #[getter]
  fn sample_count(&self) -> u32 {
    self.sample_count
  }

  #[getter]
  fn usage(&self) -> u32 {
    self.usage
  }

  #[getter]
  fn texture_binding_view_dimension(&self, scope: &mut v8::PinScope) -> Js {
    let Some(dimension) = self.binding_view else {
      let value: v8::Local<v8::Value> = v8::undefined(scope).into();
      return Js(v8::Global::new(scope, value));
    };
    let Some(text) = v8::String::new(scope, view_dimension_name(dimension))
    else {
      let value: v8::Local<v8::Value> = v8::undefined(scope).into();
      return Js(v8::Global::new(scope, value));
    };
    Js::new(scope, text)
  }

  fn create_view(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Result<New<GpuTextureView>, OpError> {
    self.build_view(scope, descriptor, true).map(New)
  }

  fn destroy(&self) {
    self.destroyed.store(true, Ordering::SeqCst);
    *self.texture.borrow_mut() = None;
  }
}

pub struct GpuTextureView {
  view: RefCell<Option<wgpu::TextureView>>,
  device_id: u64,
  texture_id: u64,
  base_mip: u32,
  mip_count: u32,
  base_layer: u32,
  layer_count: u32,
  aspect: wgpu::TextureAspect,
  format: wgpu::TextureFormat,
  /// The view dimension differs from `textureBindingViewDimension`.
  binding_mismatch: bool,
  /// `createView` recorded a validation error for this view.
  invalid: bool,
  /// Shared with the texture. A render pass that used this view fails at
  /// `submit` when the texture is destroyed, including after `finish`.
  destroyed: Arc<AtomicBool>,
  /// `GPUTexture.usage` of the texture this view was created from.
  usage: u32,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuTextureView {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUTextureView"
  }
}

impl GpuTextureView {
  pub fn view(&self) -> Result<wgpu::TextureView, OpError> {
    self.view.borrow().clone().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The texture view is destroyed")
    })
  }

  pub fn format(&self) -> wgpu::TextureFormat {
    self.format
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub(crate) fn binding_mismatch(&self) -> bool {
    self.binding_mismatch
  }

  pub(crate) fn is_invalid(&self) -> bool {
    self.invalid
  }

  pub(crate) fn destroyed_flag(&self) -> Arc<AtomicBool> {
    Arc::clone(&self.destroyed)
  }

  pub(crate) fn usage_bits(&self) -> u32 {
    self.usage
  }

  fn span(&self) -> TextureSpan {
    TextureSpan {
      texture_id: self.texture_id,
      base_mip: self.base_mip,
      mip_count: self.mip_count,
      base_layer: self.base_layer,
      layer_count: self.layer_count,
      aspect: self.aspect,
    }
  }
}

#[op(name = "GPUTextureView")]
impl GpuTextureView {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

pub struct GpuSampler {
  sampler: wgpu::Sampler,
  device_id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuSampler {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUSampler"
  }
}

impl GpuSampler {
  pub fn sampler(&self) -> &wgpu::Sampler {
    &self.sampler
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }
}

#[op(name = "GPUSampler")]
impl GpuSampler {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

pub struct GpuShaderModule {
  module: wgpu::ShaderModule,
  device_id: u64,
  /// WGSL source. Compilation spans from wgpu are UTF-8 bytes.
  source: Arc<str>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuShaderModule {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUShaderModule"
  }
}

impl GpuShaderModule {
  pub fn module(&self) -> &wgpu::ShaderModule {
    &self.module
  }
}

#[op(name = "GPUShaderModule")]
impl GpuShaderModule {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn get_compilation_info(&self, scope: &mut v8::PinScope) -> Js {
    let info = shader_compilation_info(&self.module);
    let object = compilation_info_object(scope, &self.source, &info);
    js::resolved_promise(scope, object.into())
  }
}

fn shader_compilation_info(
  module: &wgpu::ShaderModule,
) -> wgpu::CompilationInfo {
  use std::future::Future;
  let future = module.get_compilation_info();
  let mut future = std::pin::pin!(future);
  let waker = std::task::Waker::noop();
  let mut context = std::task::Context::from_waker(waker);
  match future.as_mut().poll(&mut context) {
    std::task::Poll::Ready(info) => info,
    std::task::Poll::Pending => wgpu::CompilationInfo {
      messages: Vec::new(),
    },
  }
}

/// Installed template, not `globalThis.GPUCompilationMessage`. A later
/// assignment to that global does not change instances from
/// `getCompilationInfo`.
pub struct GpuCompilationMessage {
  message: String,
  kind: &'static str,
  offset: u32,
  length: u32,
  line_num: u32,
  line_pos: u32,
}

unsafe impl v8::cppgc::GarbageCollected for GpuCompilationMessage {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUCompilationMessage"
  }
}

#[op(name = "GPUCompilationMessage")]
impl GpuCompilationMessage {
  #[getter]
  fn message(&self) -> String {
    self.message.clone()
  }

  #[getter]
  #[rename("type")]
  fn message_type(&self) -> &'static str {
    self.kind
  }

  #[getter]
  fn offset(&self) -> u32 {
    self.offset
  }

  #[getter]
  fn length(&self) -> u32 {
    self.length
  }

  #[getter]
  fn line_num(&self) -> u32 {
    self.line_num
  }

  #[getter]
  fn line_pos(&self) -> u32 {
    self.line_pos
  }
}

/// Installed template, not `globalThis.GPUCompilationInfo`. `messages` is one
/// frozen array for the life of the object.
pub struct GpuCompilationInfo {
  messages: v8::TracedReference<v8::Array>,
}

unsafe impl v8::cppgc::GarbageCollected for GpuCompilationInfo {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    visitor.trace(&self.messages);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUCompilationInfo"
  }
}

#[op(name = "GPUCompilationInfo")]
impl GpuCompilationInfo {
  #[getter]
  fn messages(&self, scope: &mut v8::PinScope) -> Js {
    match yuzuko_core::op::traced_local(scope, &self.messages) {
      Some(array) => Js::new(scope, array),
      None => Js::null(scope),
    }
  }
}

fn compilation_info_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  source: &str,
  info: &wgpu::CompilationInfo,
) -> v8::Local<'s, v8::Object> {
  let messages = v8::Array::new(scope, info.messages.len() as i32);
  for (index, message) in info.messages.iter().enumerate() {
    let (offset, length, line_num, line_pos) = match message.location {
      Some(location) => utf16_compilation_span(
        source,
        location.offset,
        location.length,
        location.line_number,
        location.line_position,
      ),
      None => (0, 0, 0, 0),
    };
    let item = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        GpuCompilationMessage {
          message: message.message.clone(),
          kind: compilation_message_type(message.message_type),
          offset,
          length,
          line_num,
          line_pos,
        },
      )
    };
    yuzuko_core::define_element(
      scope,
      messages.into(),
      index as u32,
      item.into(),
    );
  }
  let _ = messages.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  let messages = yuzuko_core::op::traced(scope, messages);
  unsafe {
    yuzuko_core::op::wrap_instance(scope, GpuCompilationInfo { messages })
  }
}

fn compilation_message_type(
  kind: wgpu::CompilationMessageType,
) -> &'static str {
  match kind {
    wgpu::CompilationMessageType::Error => "error",
    wgpu::CompilationMessageType::Warning => "warning",
    wgpu::CompilationMessageType::Info => "info",
  }
}

/// wgpu locations are UTF-8 bytes. `GPUCompilationMessage` counts UTF-16 code units.
fn utf16_compilation_span(
  source: &str,
  byte_offset: u32,
  byte_length: u32,
  line_number: u32,
  line_position: u32,
) -> (u32, u32, u32, u32) {
  let offset = utf16_prefix(source, byte_offset as usize);
  let end = utf16_prefix(
    source,
    (byte_offset as usize).saturating_add(byte_length as usize),
  );
  (
    offset,
    end.saturating_sub(offset),
    line_number,
    line_pos_utf16(source, line_number, line_position),
  )
}

fn utf16_prefix(source: &str, byte_end: usize) -> u32 {
  let end = source.floor_char_boundary(byte_end.min(source.len()));
  u32::try_from(source[..end].encode_utf16().count()).unwrap_or(u32::MAX)
}

fn line_pos_utf16(source: &str, line_number: u32, line_position: u32) -> u32 {
  if line_number == 0 || line_position == 0 {
    return 0;
  }
  let mut line = 1u32;
  let mut start = 0usize;
  if line_number > 1 {
    for (index, byte) in source.bytes().enumerate() {
      if byte == b'\n' {
        line += 1;
        if line == line_number {
          start = index + 1;
          break;
        }
      }
    }
    if line != line_number {
      return 0;
    }
  }
  let bytes = (line_position - 1) as usize;
  let end = source.floor_char_boundary((start + bytes).min(source.len()));
  let end = end.max(start);
  utf16_prefix(&source[start..end], end - start).saturating_add(1)
}

/// Depth textures and filtering samplers in one bind group layout.
/// `getBindGroupLayout` has neither: that layout was not created here.
#[derive(Clone, Default)]
struct GroupSampleFacts {
  depth: Vec<u32>,
  filtering: Vec<u32>,
}

pub struct GpuBindGroupLayout {
  layout: wgpu::BindGroupLayout,
  device_id: u64,
  /// Texture bindings from `createBindGroupLayout`. Empty for a layout from
  /// `getBindGroupLayout`: that layout has no recorded access, so a group
  /// that uses it is not part of the usage scope.
  texture_bindings: Vec<TextureBinding>,
  sample_facts: GroupSampleFacts,
  /// Sampled textures visible to vertex, fragment, and compute.
  sampled_stages: [u32; 3],
  /// Uniform buffers visible to vertex, fragment, and compute.
  uniform_stages: [u32; 3],
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuBindGroupLayout {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUBindGroupLayout"
  }
}

impl GpuBindGroupLayout {
  pub fn layout(&self) -> &wgpu::BindGroupLayout {
    &self.layout
  }
}

#[op(name = "GPUBindGroupLayout")]
impl GpuBindGroupLayout {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

pub struct GpuBindGroup {
  group: wgpu::BindGroup,
  device_id: u64,
  texture_uses: Vec<TextureUse>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuBindGroup {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUBindGroup"
  }
}

impl GpuBindGroup {
  pub fn group(&self) -> &wgpu::BindGroup {
    &self.group
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub(crate) fn texture_uses(&self) -> &[TextureUse] {
    &self.texture_uses
  }
}

#[op(name = "GPUBindGroup")]
impl GpuBindGroup {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

pub struct GpuPipelineLayout {
  layout: wgpu::PipelineLayout,
  device_id: u64,
  /// Bytes this layout accepts. WebGPU `setImmediates` may store more, up to
  /// `maxImmediateSize`. wgpu rejects that tail while this layout is current.
  immediate_size: u32,
  /// One entry per bind group, including an empty slot.
  groups: Vec<GroupSampleFacts>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuPipelineLayout {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUPipelineLayout"
  }
}

impl GpuPipelineLayout {
  pub fn layout(&self) -> &wgpu::PipelineLayout {
    &self.layout
  }

  pub fn immediate_size(&self) -> u32 {
    self.immediate_size
  }
}

#[op(name = "GPUPipelineLayout")]
impl GpuPipelineLayout {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

/// One used vertex slot. `last` is the end of the last attribute, in bytes.
#[derive(Clone)]
pub struct VertexStep {
  pub stride: u64,
  pub last: u64,
  pub instance: bool,
}

pub struct GpuRenderPipeline {
  pipeline: wgpu::RenderPipeline,
  steps: Arc<[Option<VertexStep>]>,
  /// `Some` for an explicit layout. `None` is an automatic layout, whose
  /// immediate size is the one wgpu derived from the shader.
  immediate_size: Option<u32>,
  device_id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuRenderPipeline {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPURenderPipeline"
  }
}

impl GpuRenderPipeline {
  pub fn pipeline(&self) -> &wgpu::RenderPipeline {
    &self.pipeline
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub fn steps(&self) -> Arc<[Option<VertexStep>]> {
    Arc::clone(&self.steps)
  }

  pub fn immediate_size(&self) -> Option<u32> {
    self.immediate_size
  }
}

#[op(name = "GPURenderPipeline")]
impl GpuRenderPipeline {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn get_bind_group_layout(&self, index: u32) -> New<GpuBindGroupLayout> {
    let layout = self.pipeline.get_bind_group_layout(index);
    New(GpuBindGroupLayout {
      layout,
      device_id: self.device_id,
      texture_bindings: Vec::new(),
      sample_facts: GroupSampleFacts::default(),
      sampled_stages: [0, 0, 0],
      uniform_stages: [0, 0, 0],
      label: ObjectLabel::new(None),
    })
  }
}

pub struct GpuComputePipeline {
  pipeline: wgpu::ComputePipeline,
  /// `Some` for an explicit layout. `None` is an automatic layout, whose
  /// immediate size is the one wgpu derived from the shader.
  immediate_size: Option<u32>,
  device_id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuComputePipeline {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUComputePipeline"
  }
}

impl GpuComputePipeline {
  pub fn pipeline(&self) -> &wgpu::ComputePipeline {
    &self.pipeline
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub fn immediate_size(&self) -> Option<u32> {
    self.immediate_size
  }
}

#[op(name = "GPUComputePipeline")]
impl GpuComputePipeline {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn get_bind_group_layout(&self, index: u32) -> New<GpuBindGroupLayout> {
    let layout = self.pipeline.get_bind_group_layout(index);
    New(GpuBindGroupLayout {
      layout,
      device_id: self.device_id,
      texture_bindings: Vec::new(),
      sample_facts: GroupSampleFacts::default(),
      sampled_stages: [0, 0, 0],
      uniform_stages: [0, 0, 0],
      label: ObjectLabel::new(None),
    })
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QueryKind {
  Occlusion,
  Timestamp,
}

pub struct GpuQuerySet {
  set: wgpu::QuerySet,
  device_id: u64,
  kind: QueryKind,
  count: u32,
  label: ObjectLabel,
  /// False when `createQuerySet` recorded a validation error. The object is
  /// still returned.
  valid: bool,
  /// `resolveQuerySet` of a destroyed set is not recorded. wgpu's deferred
  /// resolve unwraps the set, so submit fails without calling it.
  destroyed: Cell<bool>,
}

unsafe impl v8::cppgc::GarbageCollected for GpuQuerySet {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUQuerySet"
  }
}

impl GpuQuerySet {
  pub fn query_set(&self) -> wgpu::QuerySet {
    self.set.clone()
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub fn kind(&self) -> QueryKind {
    self.kind
  }

  pub(crate) fn is_valid(&self) -> bool {
    self.valid
  }

  pub fn is_destroyed(&self) -> bool {
    self.destroyed.get()
  }

  pub fn query_count(&self) -> u32 {
    self.count
  }
}

#[op(name = "GPUQuerySet")]
impl GpuQuerySet {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  #[getter]
  fn count(&self) -> u32 {
    self.count
  }

  #[getter]
  #[rename("type")]
  fn query_type(&self) -> String {
    match self.kind {
      QueryKind::Occlusion => "occlusion".to_string(),
      QueryKind::Timestamp => "timestamp".to_string(),
    }
  }

  fn destroy(&self) {
    self.destroyed.set(true);
    self.set.destroy();
  }
}

pub struct GpuExternalTexture {
  external: wgpu::ExternalTexture,
  device_id: u64,
  /// The external texture stores this view's id. Dropping the view removes
  /// that id, so the plane and the view stay alive with the JavaScript object.
  _plane: wgpu::Texture,
  _view: wgpu::TextureView,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuExternalTexture {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUExternalTexture"
  }
}

impl GpuExternalTexture {
  pub(crate) fn new(
    external: wgpu::ExternalTexture,
    device_id: u64,
    plane: wgpu::Texture,
    view: wgpu::TextureView,
    label: Option<String>,
  ) -> Self {
    Self {
      external,
      device_id,
      _plane: plane,
      _view: view,
      label: ObjectLabel::new(label),
    }
  }

  pub(crate) fn device_id(&self) -> u64 {
    self.device_id
  }

  pub fn external(&self) -> &wgpu::ExternalTexture {
    &self.external
  }
}

#[op(name = "GPUExternalTexture")]
impl GpuExternalTexture {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

pub fn create_buffer(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuBuffer>, OpError> {
  let object = js::object(scope, descriptor)
    .ok_or_else(|| OpError::type_("createBuffer requires a descriptor"))?;
  let size = js::required_u64(scope, object, "size")?;
  let raw_usage = js::required_u32(scope, object, "usage")?;
  let mapped_at_creation = match js::get(scope, object, "mappedAtCreation")? {
    Some(value) => value.boolean_value(scope),
    None => false,
  };
  if mapped_at_creation && !size.is_multiple_of(4) {
    return Err(OpError::range(
      "GPUBuffer size must be a multiple of 4 when mappedAtCreation is true",
    ));
  }
  // The mapping is exposed as an ArrayBuffer. A size V8 cannot allocate
  // throws RangeError from createBuffer instead of returning the buffer.
  if mapped_at_creation && size > MAX_MAPPED_CREATION_BYTES {
    return Err(OpError::range("The mapped buffer is too large to create"));
  }
  let unknown = raw_usage & !BUFFER_USAGE_MASK != 0;
  let usage = if raw_usage == 0 || unknown {
    wgpu::BufferUsages::empty()
  } else {
    wgpu::BufferUsages::from_bits_truncate(raw_usage)
  };
  let reported_max = crate::state::max_buffer_size(device_id)?;
  let device_max = handle.device.limits().max_buffer_size;
  // The JavaScript limit can be below the shared device. wgpu reports the
  // device limit itself, so record the published limit only when wgpu accepts
  // the allocation.
  let over_reported = size as f64 > reported_max;
  let over_device = size > device_max;
  if over_reported && !over_device {
    crate::state::report_validation(
      device_id,
      "The buffer size exceeds maxBufferSize",
    );
  }
  let over_max = over_reported || over_device;
  let device_lost = crate::state::device_is_lost(device_id);
  let valid = !device_lost
    && raw_usage != 0
    && !unknown
    && !buffer_usage_mismatch(raw_usage)
    && !over_max;
  let label = optional_label(scope, object)?;
  // A buffer above `maxBufferSize` is invalid. Do not ask wgpu to map it.
  let host_map = mapped_at_creation && !over_max;
  let buffer = handle.device.create_buffer(&wgpu::BufferDescriptor {
    label: label.as_deref(),
    size,
    usage,
    mapped_at_creation: host_map,
  });
  let gpu = GpuBuffer::new(
    buffer,
    Arc::clone(&handle.lost),
    device_id,
    size,
    label,
    raw_usage,
    valid,
  );
  if host_map && let Some(buffer) = gpu.buffer.borrow().clone() {
    let (bytes, gpu_mapped) = mapped_creation_bytes(&buffer, size);
    *gpu.mapped.borrow_mut() = Some(Mapped {
      offset: 0,
      size,
      mode: MAP_WRITE_BIT,
      bytes,
      views: Vec::new(),
      gpu_mapped,
    });
    gpu.map_in_use.store(true, Ordering::SeqCst);
  }
  Ok(New(gpu))
}

pub fn create_texture(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuTexture>, OpError> {
  let object = js::object(scope, descriptor)
    .ok_or_else(|| OpError::type_("createTexture requires a descriptor"))?;
  let extent = texture_extent(scope, object)?;
  let dimension = texture_dimension(scope, object)?;
  let features = handle.device.features();
  let limits = crate::state::validation_limits(device_id)
    .unwrap_or_else(|_| handle.device.limits());
  let format = texture_format(&required_string(scope, object, "format")?)?;
  let format = require_texture_format(features, format)?;
  let view_formats = view_format_list(scope, object, features)?;
  let usage_bits = js::required_u32(scope, object, "usage")?;
  let specified_binding = texture_binding_view_dimension(scope, object)?;
  let sample_count = js::field_u32(scope, object, "sampleCount")?.unwrap_or(1);
  let mip_level_count =
    js::field_u32(scope, object, "mipLevelCount")?.unwrap_or(1);
  let label = optional_label(scope, object)?;
  let tier1 = tier1_enabled(device_id, features);
  let mut invalid = texture_invalid(
    &extent,
    dimension,
    format,
    usage_bits,
    sample_count,
    mip_level_count,
    features,
    tier1,
    &limits,
  );
  if invalid.is_none()
    && crate::state::enforce_compat(device_id)
    && compat_texture_rejected(
      format,
      dimension,
      extent.depth_or_array_layers,
      usage_bits,
      &view_formats,
      specified_binding,
    )
  {
    invalid = Some("The texture descriptor is invalid");
  }
  let device_lost = crate::state::device_is_lost(device_id);
  if device_lost {
    invalid = Some("The device is lost");
  }
  if !device_lost && let Some(message) = invalid {
    crate::state::report_validation(device_id, message);
  }
  // A request inside the device limits can still be too large to allocate.
  // Record out-of-memory and keep the 1×1 stand-in.
  let oom = invalid.is_none()
    && estimated_texture_bytes(
      dimension,
      &extent,
      format,
      mip_level_count,
      sample_count,
    ) > MAX_TEXTURE_BYTES;
  if oom {
    crate::state::report_out_of_memory(
      device_id,
      "The texture allocation is too large",
    );
  }
  // An invalid descriptor or an allocation above 2 GiB records an error and
  // returns a 1×1 stand-in. A valid allocation uses the requested dimension,
  // mip count, and depth. `texture-formats-tier1` accepts render, transient,
  // and storage usages that wgpu's WebGPU table omits. Those bits stay on
  // the JavaScript texture. The allocation keeps only usages that table
  // allows, and drops a sample count the table cannot sample, so wgpu does
  // not record a second validation error.
  let stand_in = wgpu::TextureUsages::COPY_SRC
    | wgpu::TextureUsages::COPY_DST
    | wgpu::TextureUsages::TEXTURE_BINDING
    | wgpu::TextureUsages::RENDER_ATTACHMENT;
  let native = format.guaranteed_format_features(features);
  let requested = wgpu::TextureUsages::from_bits_truncate(usage_bits);
  let mut kept = requested & native.allowed_usages;
  if kept.is_empty() {
    kept = native.allowed_usages
      & (wgpu::TextureUsages::COPY_SRC
        | wgpu::TextureUsages::COPY_DST
        | wgpu::TextureUsages::TEXTURE_BINDING
        | wgpu::TextureUsages::STORAGE_BINDING);
  }
  let mut kept_samples = sample_count;
  if kept.is_empty()
    || !native.flags.sample_count_supported(kept_samples)
    || (kept_samples > 1
      && !kept.contains(wgpu::TextureUsages::RENDER_ATTACHMENT))
  {
    kept_samples = 1;
  }
  let allocate = invalid.is_none() && !oom && !kept.is_empty();
  let (
    create_width,
    create_height,
    create_depth,
    create_mips,
    create_dimension,
    create_format,
    create_usage,
    create_samples,
  ) = if allocate {
    (
      extent.width.max(1),
      extent.height.max(1),
      extent.depth_or_array_layers.max(1),
      mip_level_count.max(1),
      dimension,
      format,
      kept,
      kept_samples,
    )
  } else {
    (
      1,
      1,
      1,
      1,
      wgpu::TextureDimension::D2,
      wgpu::TextureFormat::Rgba8Unorm,
      stand_in,
      1,
    )
  };
  let empty_views = Vec::new();
  let create_views = if allocate {
    view_formats.as_slice()
  } else {
    empty_views.as_slice()
  };
  let descriptor = wgpu::TextureDescriptor {
    label: label.as_deref(),
    size: wgpu::Extent3d {
      width: create_width,
      height: create_height,
      depth_or_array_layers: create_depth,
    },
    mip_level_count: create_mips,
    sample_count: create_samples,
    dimension: create_dimension,
    format: create_format,
    usage: create_usage,
    view_formats: create_views,
  };
  let texture = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    handle.device.create_texture(&descriptor)
  }));
  let mut allocated = allocate;
  let texture = match texture {
    Ok(texture) => texture,
    Err(_) => {
      allocated = false;
      crate::state::report_validation(
        device_id,
        "The texture descriptor is invalid",
      );
      handle.device.create_texture(&wgpu::TextureDescriptor {
        label: label.as_deref(),
        size: wgpu::Extent3d {
          width: 1,
          height: 1,
          depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: stand_in,
        view_formats: &[],
      })
    }
  };
  if allocated {
    zero_new_texture(
      &handle.device,
      &handle.queue,
      &texture,
      create_format,
      create_dimension,
      create_width,
      create_height,
      create_depth,
      create_mips,
      create_samples,
      create_usage,
    );
  }
  let binding_view = if crate::state::has_core_features(device_id) {
    None
  } else {
    Some(specified_binding.unwrap_or_else(|| {
      default_view_dimension(dimension, extent.depth_or_array_layers)
    }))
  };
  Ok(New(GpuTexture::from_parts(
    texture,
    Arc::new(AtomicBool::new(false)),
    Arc::clone(&handle.lost),
    device_id,
    extent.width,
    extent.height,
    format,
    label,
    sample_count,
    usage_bits,
    invalid.is_none() && !oom,
    allocated,
    dimension,
    extent.depth_or_array_layers,
    mip_level_count,
    binding_view,
  )))
}

/// WebGPU reads an untouched texture as zero. `COPY_DST` is not added:
/// a texture that did not request it must still fail a copy. A
/// multisampled color target cannot be copied into, so it is cleared.
fn zero_new_texture(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  texture: &wgpu::Texture,
  format: wgpu::TextureFormat,
  dimension: wgpu::TextureDimension,
  width: u32,
  height: u32,
  depth: u32,
  mips: u32,
  samples: u32,
  usage: wgpu::TextureUsages,
) {
  let _validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
  let _internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
  let color = !format.is_depth_stencil_format();
  if samples == 1 && color && usage.contains(wgpu::TextureUsages::COPY_DST) {
    write_zero_mips(
      queue, texture, format, dimension, width, height, depth, mips,
    );
  } else if color
    && dimension == wgpu::TextureDimension::D2
    && usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
  {
    clear_color_layers(device, queue, texture, depth, mips);
  }
}

fn write_zero_mips(
  queue: &wgpu::Queue,
  texture: &wgpu::Texture,
  format: wgpu::TextureFormat,
  dimension: wgpu::TextureDimension,
  mut width: u32,
  mut height: u32,
  mut depth: u32,
  mips: u32,
) {
  // Depth and stencil copies are rejected, and a failed write would be
  // recorded on the device. Those formats are left to the allocation.
  if format.is_depth_stencil_format() {
    return;
  }
  let Some(block_bytes) = format.block_copy_size(None) else {
    return;
  };
  if block_bytes == 0 {
    return;
  }
  let (block_width, block_height) = format.block_dimensions();
  if block_width == 0 || block_height == 0 {
    return;
  }
  width = width.max(1);
  height = height.max(1);
  depth = depth.max(1);
  // One scratch, at most 1 MiB or a single aligned row. The copy extent
  // uses the physical block size, and bytes_per_row stays a multiple of 256.
  let mut scratch = Vec::new();
  for level in 0..mips.max(1) {
    let blocks_x = u64::from(width.div_ceil(block_width));
    let blocks_y = u64::from(height.div_ceil(block_height));
    let physical_width = blocks_x.saturating_mul(u64::from(block_width));
    let row_bytes = blocks_x.saturating_mul(u64::from(block_bytes));
    let aligned = row_bytes.div_ceil(256) * 256;
    let fits = aligned > 0
      && aligned <= u64::from(u32::MAX)
      && blocks_y > 0
      && blocks_y <= u64::from(u32::MAX)
      && physical_width <= u64::from(u32::MAX);
    if fits {
      let chunk_rows = ((1u64 << 20) / aligned).max(1).min(blocks_y);
      let Ok(scratch_bytes) = usize::try_from(aligned * chunk_rows) else {
        width = (width / 2).max(1);
        height = (height / 2).max(1);
        if dimension == wgpu::TextureDimension::D3 {
          depth = (depth / 2).max(1);
        }
        continue;
      };
      if scratch.len() < scratch_bytes {
        scratch.resize(scratch_bytes, 0);
      }
      let mut start = 0u64;
      while start < blocks_y {
        let rows = chunk_rows.min(blocks_y - start);
        let origin_y = start.saturating_mul(u64::from(block_height));
        let copy_height = rows.saturating_mul(u64::from(block_height));
        let Ok(origin_y) = u32::try_from(origin_y) else {
          break;
        };
        let Ok(copy_height) = u32::try_from(copy_height) else {
          break;
        };
        let Ok(rows_u32) = u32::try_from(rows) else {
          break;
        };
        let Ok(used) = usize::try_from(aligned.saturating_mul(rows)) else {
          break;
        };
        for layer in 0..depth {
          queue.write_texture(
            wgpu::TexelCopyTextureInfo {
              texture,
              mip_level: level,
              origin: wgpu::Origin3d {
                x: 0,
                y: origin_y,
                z: layer,
              },
              aspect: wgpu::TextureAspect::All,
            },
            &scratch[..used],
            wgpu::TexelCopyBufferLayout {
              offset: 0,
              bytes_per_row: Some(aligned as u32),
              rows_per_image: Some(rows_u32),
            },
            wgpu::Extent3d {
              width: physical_width as u32,
              height: copy_height,
              depth_or_array_layers: 1,
            },
          );
        }
        start += rows;
      }
    }
    width = (width / 2).max(1);
    height = (height / 2).max(1);
    if dimension == wgpu::TextureDimension::D3 {
      depth = (depth / 2).max(1);
    }
  }
}

fn clear_color_layers(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  texture: &wgpu::Texture,
  layers: u32,
  mips: u32,
) {
  let mut views = Vec::new();
  for level in 0..mips.max(1) {
    for layer in 0..layers.max(1) {
      views.push(texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        base_mip_level: level,
        mip_level_count: Some(1),
        base_array_layer: layer,
        array_layer_count: Some(1),
        ..Default::default()
      }));
    }
  }
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgpu-texture-zero"),
    });
  for view in &views {
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
      label: Some("yuzuko-webgpu-texture-zero"),
      color_attachments: &[Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
          load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
          store: wgpu::StoreOp::Store,
        },
      })],
      depth_stencil_attachment: None,
      timestamp_writes: None,
      occlusion_query_set: None,
      multiview_mask: None,
    });
  }
  queue.submit([encoder.finish()]);
}

pub fn create_sampler(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuSampler>, OpError> {
  if !descriptor.is_null_or_undefined()
    && js::object(scope, descriptor).is_none()
  {
    return Err(OpError::type_("GPUSamplerDescriptor must be an object"));
  }
  let object = js::object(scope, descriptor);
  let mag = filter_of(scope, object, "magFilter")?;
  let min = filter_of(scope, object, "minFilter")?;
  let mipmap = mipmap_filter_of(scope, object)?;
  let address_u = address_mode_of(scope, object, "addressModeU")?;
  let address_v = address_mode_of(scope, object, "addressModeV")?;
  let address_w = address_mode_of(scope, object, "addressModeW")?;
  let lod_min = lod_clamp_of(scope, object, "lodMinClamp", 0.0)?;
  let lod_max = lod_clamp_of(scope, object, "lodMaxClamp", 32.0)?;
  let anisotropy = anisotropy_of(scope, object)?;
  let compare = match object {
    Some(object) => sampler_compare(scope, object)?,
    None => None,
  };
  // wgpu accepts a comparison sampler with anisotropy above 1. WebGPU does not.
  if compare.is_some() && anisotropy > 1 {
    crate::state::report_validation(
      device_id,
      "Anisotropic filtering cannot be used with a comparison sampler",
    );
  }
  let label = match object {
    Some(object) => optional_label(scope, object)?,
    None => None,
  };
  let sampler = handle.device.create_sampler(&wgpu::SamplerDescriptor {
    label: label.as_deref(),
    address_mode_u: address_u,
    address_mode_v: address_v,
    address_mode_w: address_w,
    mag_filter: mag,
    min_filter: min,
    mipmap_filter: mipmap,
    lod_min_clamp: lod_min,
    lod_max_clamp: lod_max,
    compare,
    anisotropy_clamp: anisotropy,
    border_color: None,
  });
  Ok(New(GpuSampler {
    sampler,
    device_id,
    label: ObjectLabel::new(label),
  }))
}

pub fn create_shader(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuShaderModule>, OpError> {
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("createShaderModule requires a descriptor")
  })?;
  let code = required_string(scope, object, "code")?;
  check_compilation_hints(scope, object)?;
  let label = optional_label(scope, object)?;
  let source: Arc<str> = Arc::from(code);
  let compiled = if device_lists_subgroups(device_id, handle.device.features())
  {
    admit_subgroup_enable(&source)
  } else {
    Cow::Borrowed(source.as_ref())
  };
  // wgpu rejects a group index at shader-module creation. WebGPU records
  // that failure later, when an entry point uses the binding.
  let compiled = shader_module_source(device_id, compiled);
  let module = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    handle
      .device
      .create_shader_module(wgpu::ShaderModuleDescriptor {
        label: label.as_deref(),
        source: wgpu::ShaderSource::Wgsl(Cow::Owned(compiled.into_owned())),
      })
  }));
  let module = module.map_err(|_| {
    OpError::dom("SyntaxError", "The shader module failed to compile")
  })?;
  Ok(New(GpuShaderModule {
    module,
    device_id,
    source,
    label: ObjectLabel::new(label),
  }))
}

pub fn create_bind_group_layout(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuBindGroupLayout>, OpError> {
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("createBindGroupLayout requires a descriptor")
  })?;
  let features = handle.device.features();
  let (mut entries, invalid) = binding_layout_entries(scope, object, features)?;
  // An invalid entry is not passed to wgpu. The returned layout is empty.
  if invalid {
    entries.clear();
  }
  let sampled_stages = sampled_stage_counts(&entries);
  if stage_counts_exceed(device_id, SAMPLED_LIMIT, sampled_stages) {
    crate::state::report_validation(
      device_id,
      "The number of sampled textures exceeds maxSampledTexturesPerShaderStage",
    );
  }
  let uniform_stages = uniform_stage_counts(&entries);
  if stage_counts_exceed(device_id, UNIFORM_LIMIT, uniform_stages) {
    crate::state::report_validation(
      device_id,
      "The number of uniform buffers exceeds maxUniformBuffersPerShaderStage",
    );
  }
  let label = optional_label(scope, object)?;
  let layout =
    handle
      .device
      .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: label.as_deref(),
        entries: &entries,
      });
  if invalid {
    crate::state::report_validation(
      device_id,
      "The bind group layout entry is invalid",
    );
  }
  Ok(New(GpuBindGroupLayout {
    layout,
    device_id,
    texture_bindings: texture_bindings_of(&entries),
    sample_facts: sample_facts_of(&entries),
    sampled_stages,
    uniform_stages,
    label: ObjectLabel::new(label),
  }))
}

pub fn create_pipeline_layout(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuPipelineLayout>, OpError> {
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("createPipelineLayout requires a descriptor")
  })?;
  let layouts = layout_list(scope, object)?;
  if layouts
    .iter()
    .flatten()
    .any(|layout| layout.device_id != device_id)
  {
    crate::state::report_validation(
      device_id,
      "A bind group layout belongs to another device",
    );
  }
  let label = optional_label(scope, object)?;
  let immediate = js::field_u32(scope, object, "immediateSize")?.unwrap_or(0);
  let max = crate::state::max_immediate_size(device_id).unwrap_or(0);
  let enabled = crate::state::has_immediates(device_id).unwrap_or(false);
  let immediate_ok = immediate.is_multiple_of(4)
    && immediate <= max
    && (immediate == 0 || enabled);
  if !immediate_ok {
    crate::state::report_validation(device_id, "The immediate size is invalid");
  }
  // wgpu asserts when the list is longer than its compile-time cap of 8.
  // A longer list is still a validation error, and the layout is returned.
  let over_cap = layouts.len() > 8;
  let refs: Vec<Option<&wgpu::BindGroupLayout>> = if over_cap {
    Vec::new()
  } else {
    layouts
      .iter()
      .map(|layout| layout.as_ref().map(GpuBindGroupLayout::layout))
      .collect()
  };
  let immediate_size = if immediate_ok { immediate } else { 0 };
  let layout =
    handle
      .device
      .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: label.as_deref(),
        bind_group_layouts: &refs,
        immediate_size,
      });
  if over_cap {
    crate::state::report_validation(
      device_id,
      "The number of bind group layouts exceeds maxBindGroups",
    );
  }
  let mut sampled_stages = [0u32; 3];
  let mut uniform_stages = [0u32; 3];
  for layout in layouts.iter().flatten() {
    for index in 0..3 {
      sampled_stages[index] =
        sampled_stages[index].saturating_add(layout.sampled_stages[index]);
      uniform_stages[index] =
        uniform_stages[index].saturating_add(layout.uniform_stages[index]);
    }
  }
  if stage_counts_exceed(device_id, SAMPLED_LIMIT, sampled_stages) {
    crate::state::report_validation(
      device_id,
      "The number of sampled textures exceeds maxSampledTexturesPerShaderStage",
    );
  }
  if stage_counts_exceed(device_id, UNIFORM_LIMIT, uniform_stages) {
    crate::state::report_validation(
      device_id,
      "The number of uniform buffers exceeds maxUniformBuffersPerShaderStage",
    );
  }
  let groups = layouts
    .iter()
    .map(|layout| {
      layout
        .as_ref()
        .map(|layout| layout.sample_facts.clone())
        .unwrap_or_default()
    })
    .collect();
  Ok(New(GpuPipelineLayout {
    layout,
    device_id,
    immediate_size,
    groups,
    label: ObjectLabel::new(label),
  }))
}

pub fn create_bind_group(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuBindGroup>, OpError> {
  let object = js::object(scope, descriptor)
    .ok_or_else(|| OpError::type_("createBindGroup requires a descriptor"))?;
  let layout_value = js::get(scope, object, "layout")?.ok_or_else(|| {
    OpError::type_("GPUBindGroupDescriptor.layout is required")
  })?;
  let layout = host_layout(scope, layout_value)?;
  let built = bind_entries(scope, object)?;
  let checks = built.iter().filter_map(|entry| match entry.owned {
    OwnedBinding::View(_, check, _) => Some(check),
    _ => None,
  });
  let (mut invalid, mut mismatch) = (false, false);
  for check in checks {
    invalid |= check.invalid;
    mismatch |= check.mismatch;
  }
  let foreign = layout.device_id != device_id
    || built.iter().any(|entry| entry.device_id != device_id);
  if foreign {
    crate::state::report_validation(
      device_id,
      "The bind group resource belongs to another device",
    );
  } else if invalid {
    crate::state::report_validation(
      device_id,
      "The bind group resource is an invalid texture view",
    );
  } else if mismatch {
    crate::state::report_validation(
      device_id,
      "The texture view dimension does not match the texture",
    );
  }
  let entries = built
    .iter()
    .map(|entry| wgpu::BindGroupEntry {
      binding: entry.binding,
      resource: entry.resource(),
    })
    .collect::<Vec<_>>();
  let label = optional_label(scope, object)?;
  // An invalid view is a view of the stand-in. The error above is the one
  // this call records, so a second one from wgpu is dropped.
  let silenced = invalid.then(|| {
    handle
      .device
      .push_error_scope(wgpu::ErrorFilter::Validation)
  });
  let group = handle.device.create_bind_group(&wgpu::BindGroupDescriptor {
    label: label.as_deref(),
    layout: layout.layout(),
    entries: &entries,
  });
  drop(silenced);
  Ok(New(GpuBindGroup {
    group,
    device_id,
    texture_uses: texture_uses_for(&layout.texture_bindings, &built),
    label: ObjectLabel::new(label),
  }))
}

const STAND_IN_RENDER_WGSL: &str = "
@vertex fn vs() -> @builtin(position) vec4f {
  return vec4f(0.0, 0.0, 0.0, 1.0);
}
@fragment fn fs() -> @location(0) vec4f {
  return vec4f(0.0, 0.0, 0.0, 1.0);
}
";

const STAND_IN_COMPUTE_WGSL: &str = "
@compute @workgroup_size(1) fn main() {}
";

thread_local! {
  static STAND_IN_RENDER: RefCell<Option<wgpu::RenderPipeline>> =
    const { RefCell::new(None) };
  static STAND_IN_COMPUTE: RefCell<Option<wgpu::ComputePipeline>> =
    const { RefCell::new(None) };
}

/// A pipeline wgpu rejected is still a JavaScript object. Later use of this
/// stand-in is not the rejected pipeline. Creation records the validation error.
fn stand_in_render_pipeline(
  device: &wgpu::Device,
) -> Option<wgpu::RenderPipeline> {
  if let Some(pipeline) = STAND_IN_RENDER.with(|slot| slot.borrow().clone()) {
    return Some(pipeline);
  }
  let created = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
      label: Some("yuzuko-invalid-render-pipeline"),
      source: wgpu::ShaderSource::Wgsl(STAND_IN_RENDER_WGSL.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
      label: Some("yuzuko-invalid-render-pipeline"),
      layout: None,
      vertex: wgpu::VertexState {
        module: &module,
        entry_point: Some("vs"),
        compilation_options: Default::default(),
        buffers: &[],
      },
      primitive: Default::default(),
      depth_stencil: None,
      multisample: Default::default(),
      fragment: Some(wgpu::FragmentState {
        module: &module,
        entry_point: Some("fs"),
        compilation_options: Default::default(),
        targets: &[Some(wgpu::ColorTargetState {
          format: wgpu::TextureFormat::Rgba8Unorm,
          blend: None,
          write_mask: wgpu::ColorWrites::ALL,
        })],
      }),
      multiview_mask: None,
      cache: None,
    })
  }));
  let Ok(pipeline) = created else {
    return None;
  };
  STAND_IN_RENDER.with(|slot| *slot.borrow_mut() = Some(pipeline.clone()));
  Some(pipeline)
}

fn alpha_to_coverage_target(
  targets: &[Option<ColorTargetOwned>],
  features: wgpu::Features,
) -> bool {
  let Some(Some(target)) = targets.first() else {
    return false;
  };
  let flags = target.format.guaranteed_format_features(features).flags;
  flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE)
    && target.format.components() == 4
}

fn stand_in_compute_pipeline(
  device: &wgpu::Device,
) -> Option<wgpu::ComputePipeline> {
  if let Some(pipeline) = STAND_IN_COMPUTE.with(|slot| slot.borrow().clone()) {
    return Some(pipeline);
  }
  let created = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
      label: Some("yuzuko-invalid-compute-pipeline"),
      source: wgpu::ShaderSource::Wgsl(STAND_IN_COMPUTE_WGSL.into()),
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
      label: Some("yuzuko-invalid-compute-pipeline"),
      layout: None,
      module: &module,
      entry_point: Some("main"),
      compilation_options: Default::default(),
      cache: None,
    })
  }));
  let Ok(pipeline) = created else {
    return None;
  };
  STAND_IN_COMPUTE.with(|slot| *slot.borrow_mut() = Some(pipeline.clone()));
  Some(pipeline)
}

/// A pipeline whose arguments have been read and checked. `compile` holds only
/// wgpu values, so it may run on the job pool. It is `None` when a check
/// already failed. `finish` runs on the device's thread.
pub(crate) struct Prepared<W, G> {
  pub(crate) compile: Option<Box<dyn FnOnce() -> W + Send>>,
  pub(crate) finish: Finish<W, G>,
}

/// Takes `None` when `compile` did not run, and `Err` when it panicked.
pub(crate) type Finish<W, G> =
  Box<dyn FnOnce(Option<std::thread::Result<W>>) -> Result<New<G>, OpError>>;

impl<W, G> Prepared<W, G> {
  /// Compiles on the calling thread.
  pub(crate) fn run(self) -> Result<New<G>, OpError> {
    let compiled = self.compile.map(|compile| {
      std::panic::catch_unwind(std::panic::AssertUnwindSafe(compile))
    });
    (self.finish)(compiled)
  }
}

pub(crate) fn prepare_render_pipeline(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<Prepared<wgpu::RenderPipeline, GpuRenderPipeline>, OpError> {
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("createRenderPipeline requires a descriptor")
  })?;
  let vertex = js::get(scope, object, "vertex")?
    .and_then(|value| js::object(scope, value))
    .ok_or_else(|| {
      OpError::type_("GPURenderPipelineDescriptor.vertex is required")
    })?;
  let module = shader_of(scope, vertex)?;
  let entry = js::get(scope, vertex, "entryPoint")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?;
  let vertex_constants = pipeline_constants(scope, vertex)?;
  let attribute_sets = vertex_attributes(scope, vertex)?;
  let features = handle.device.features();
  let fragment = fragment_state(scope, object, features)?;
  let targets = fragment
    .as_ref()
    .map(|stage| stage.targets.clone())
    .unwrap_or_default();
  let primitive = primitive_state(scope, object, features)?;
  let depth_stencil = depth_stencil_state(scope, object, features)?;
  let (mut multisample, count_invalid) = multisample_state(scope, object)?;
  // A pipeline count other than 1 or 4 is a validation error. The encoder
  // still throws. wgpu is given a count of 1, and coverage is not checked.
  if count_invalid {
    crate::state::report_validation(device_id, "The sample count is invalid");
    multisample.alpha_to_coverage_enabled = false;
  }
  // Metal aborts when alpha to coverage is enabled on a format that is not
  // blendable. WebGPU records a validation error and still returns a pipeline.
  // Each failed condition is reported on its own. A later condition is not
  // checked after this one disables coverage, so one call records one error.
  if multisample.alpha_to_coverage_enabled && multisample.count != 4 {
    crate::state::report_validation(
      device_id,
      "Alpha to coverage requires a sample count of 4",
    );
    multisample.alpha_to_coverage_enabled = false;
  }
  if multisample.alpha_to_coverage_enabled
    && fragment.as_ref().is_some_and(|stage| {
      fragment_outputs_sample_mask(&stage.source, stage.entry.as_deref())
    })
  {
    crate::state::report_validation(
      device_id,
      "Alpha to coverage cannot use a fragment sample mask",
    );
    multisample.alpha_to_coverage_enabled = false;
  }
  if multisample.alpha_to_coverage_enabled
    && !alpha_to_coverage_target(&targets, features)
  {
    crate::state::report_validation(
      device_id,
      "Alpha to coverage requires a blendable target with alpha",
    );
    multisample.alpha_to_coverage_enabled = false;
  }
  let label = optional_label(scope, object)?;
  let explicit = explicit_layout(scope, object)?;
  if module.device_id != device_id
    || fragment
      .as_ref()
      .is_some_and(|stage| stage.device_id != device_id)
    || explicit
      .as_ref()
      .is_some_and(|layout| layout.device_id != device_id)
  {
    crate::state::report_validation(
      device_id,
      "The pipeline object belongs to another device",
    );
  }
  if crate::state::enforce_compat(device_id)
    && (depth_stencil
      .as_ref()
      .is_some_and(|state| state.bias.clamp != 0.0)
      || fragment
        .as_ref()
        .is_some_and(|stage| color_targets_differ(&stage.targets)))
  {
    crate::state::report_validation(
      device_id,
      "The render pipeline descriptor is invalid",
    );
  }
  // A lost device records nothing. The pipeline is still returned.
  let mask_invalid = fragment.as_ref().is_some_and(|stage| {
    stage
      .targets
      .iter()
      .flatten()
      .any(|target| target.write_mask_invalid)
  });
  if mask_invalid {
    crate::state::report_validation(
      device_id,
      "The color write mask is invalid",
    );
  }
  // A wider output is valid. A parse failure leaves the comparison to wgpu.
  let output_invalid = fragment.as_ref().is_some_and(|stage| {
    fragment_color_output_invalid(
      &stage.source,
      stage.entry.as_deref(),
      &stage.targets,
    )
  });
  if output_invalid {
    crate::state::report_validation(
      device_id,
      "The fragment output does not match the color target",
    );
  }
  // A parse failure leaves the pair to wgpu. The stand-in avoids a second
  // error when this check already recorded one.
  let groups = explicit.as_ref().map(|layout| layout.groups.as_slice());
  let sample_invalid = depth_filtering_sample_invalid(
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Vertex,
    groups,
  ) || fragment.as_ref().is_some_and(|stage| {
    depth_filtering_sample_invalid(
      &stage.source,
      stage.entry.as_deref(),
      naga::ShaderStage::Fragment,
      groups,
    )
  });
  if sample_invalid {
    crate::state::report_validation(
      device_id,
      "A depth texture cannot use a filtering sampler",
    );
  }
  // A missing location stays with wgpu. A parse failure does too.
  let stage_invalid = fragment.as_ref().is_some_and(|stage| {
    inter_stage_type_invalid(
      &module.source,
      entry.as_deref(),
      &stage.source,
      stage.entry.as_deref(),
    )
  });
  if stage_invalid {
    crate::state::report_validation(
      device_id,
      "The vertex output type does not match the fragment input",
    );
  }
  // The shared device may allow more sampled textures than this device
  // reports. Count the textures the entry point uses.
  let sampled_invalid = shader_sampled_textures_exceed(
    device_id,
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Vertex,
  ) || fragment.as_ref().is_some_and(|stage| {
    shader_sampled_textures_exceed(
      device_id,
      &stage.source,
      stage.entry.as_deref(),
      naga::ShaderStage::Fragment,
    )
  });
  if sampled_invalid {
    crate::state::report_validation(
      device_id,
      "The number of sampled textures exceeds maxSampledTexturesPerShaderStage",
    );
  }
  let uniform_invalid = shader_uniform_buffers_exceed(
    device_id,
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Vertex,
  ) || fragment.as_ref().is_some_and(|stage| {
    shader_uniform_buffers_exceed(
      device_id,
      &stage.source,
      stage.entry.as_deref(),
      naga::ShaderStage::Fragment,
    )
  });
  if uniform_invalid {
    crate::state::report_validation(
      device_id,
      "The number of uniform buffers exceeds maxUniformBuffersPerShaderStage",
    );
  }
  let group_invalid = bind_group_index_exceeds(
    device_id,
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Vertex,
  ) || fragment.as_ref().is_some_and(|stage| {
    bind_group_index_exceeds(
      device_id,
      &stage.source,
      stage.entry.as_deref(),
      naga::ShaderStage::Fragment,
    )
  });
  if group_invalid {
    crate::state::report_validation(
      device_id,
      "The bind group index exceeds maxBindGroups",
    );
  }
  // wgpu checks the shared-device byte limit. This device may report less.
  let bytes_invalid = color_target_bytes_exceed(device_id, &targets);
  if bytes_invalid {
    crate::state::report_validation(
      device_id,
      "The color attachment bytes exceed maxColorAttachmentBytesPerSample",
    );
  }
  let invalid = mask_invalid
    || output_invalid
    || sample_invalid
    || stage_invalid
    || sampled_invalid
    || uniform_invalid
    || group_invalid
    || bytes_invalid;
  let steps = vertex_steps(&attribute_sets);
  let immediate_size = explicit.as_ref().map(GpuPipelineLayout::immediate_size);
  let compile = (!invalid).then(|| {
    let device = handle.device.clone();
    let vertex_module = module.module().clone();
    let layout = explicit.as_ref().map(|layout| layout.layout().clone());
    let label = label.clone();
    Box::new(move || {
      let layouts = attribute_sets
        .iter()
        .map(|set| {
          set.as_ref().map(|set| wgpu::VertexBufferLayout {
            array_stride: set.stride,
            step_mode: set.step,
            attributes: &set.attributes,
          })
        })
        .collect::<Vec<_>>();
      let vertex_pairs = constant_pairs(&vertex_constants);
      let fragment_pairs = match &fragment {
        Some(stage) => constant_pairs(&stage.constants),
        None => Vec::new(),
      };
      let target_refs = targets
        .iter()
        .map(|target| {
          target.as_ref().map(|target| wgpu::ColorTargetState {
            format: target.format,
            blend: target.blend,
            write_mask: target.write_mask,
          })
        })
        .collect::<Vec<_>>();
      let fragment_state = fragment.as_ref().map(|stage| wgpu::FragmentState {
        module: &stage.module,
        entry_point: stage.entry.as_deref(),
        compilation_options: wgpu::PipelineCompilationOptions {
          constants: &fragment_pairs,
          ..Default::default()
        },
        targets: &target_refs,
      });
      device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: label.as_deref(),
        layout: layout.as_ref(),
        vertex: wgpu::VertexState {
          module: &vertex_module,
          entry_point: entry.as_deref(),
          compilation_options: wgpu::PipelineCompilationOptions {
            constants: &vertex_pairs,
            ..Default::default()
          },
          buffers: &layouts,
        },
        primitive,
        depth_stencil,
        multisample,
        fragment: fragment_state,
        multiview_mask: None,
        cache: None,
      })
    }) as Box<dyn FnOnce() -> wgpu::RenderPipeline + Send>
  });
  let device = handle.device.clone();
  let finish = Box::new(move |pipeline| {
    let (pipeline, steps, immediate_size) = match pipeline {
      Some(Ok(pipeline)) => (pipeline, steps, immediate_size),
      other => {
        // The device rejected the descriptor, the write mask had a bit
        // outside the four color channels, the fragment output does not
        // match a color target, a depth texture uses a filtering sampler, a
        // vertex output type does not match the fragment input at the same
        // location, or a used binding group is past maxBindGroups. WebGPU
        // still returns a pipeline. Those host checks already recorded their
        // own error.
        if other.is_some() {
          crate::state::report_validation(
            device_id,
            "The render pipeline is invalid",
          );
        }
        let pipeline = stand_in_render_pipeline(&device).ok_or_else(|| {
          OpError::dom("OperationError", "The render pipeline is invalid")
        })?;
        (pipeline, Arc::from([]), Some(0))
      }
    };
    Ok(New(GpuRenderPipeline {
      pipeline,
      steps,
      immediate_size,
      device_id,
      label: ObjectLabel::new(label),
    }))
  });
  Ok(Prepared { compile, finish })
}

pub fn create_render_pipeline(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuRenderPipeline>, OpError> {
  prepare_render_pipeline(scope, device_id, handle, descriptor)?.run()
}

pub(crate) fn prepare_compute_pipeline(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<Prepared<wgpu::ComputePipeline, GpuComputePipeline>, OpError> {
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("createComputePipeline requires a descriptor")
  })?;
  let compute = js::get(scope, object, "compute")?
    .and_then(|value| js::object(scope, value))
    .ok_or_else(|| {
      OpError::type_("GPUComputePipelineDescriptor.compute is required")
    })?;
  let module = shader_of(scope, compute)?;
  let entry = js::get(scope, compute, "entryPoint")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?;
  let constants = pipeline_constants(scope, compute)?;
  let label = optional_label(scope, object)?;
  let explicit = explicit_layout(scope, object)?;
  if module.device_id != device_id
    || explicit
      .as_ref()
      .is_some_and(|layout| layout.device_id != device_id)
  {
    crate::state::report_validation(
      device_id,
      "The pipeline object belongs to another device",
    );
  }
  let sample_invalid = depth_filtering_sample_invalid(
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Compute,
    explicit.as_ref().map(|layout| layout.groups.as_slice()),
  );
  if sample_invalid {
    crate::state::report_validation(
      device_id,
      "A depth texture cannot use a filtering sampler",
    );
  }
  // The shared wgpu device may allow more workgroup storage than this
  // JavaScript device reports. Compare the entry point's used variables
  // with the reported limit before wgpu accepts the shader.
  let storage_invalid = workgroup_storage_exceeds(
    device_id,
    &module.source,
    entry.as_deref(),
    &constants,
  );
  if storage_invalid {
    crate::state::report_validation(
      device_id,
      "The workgroup storage exceeds maxComputeWorkgroupStorageSize",
    );
  }
  let sampled_invalid = shader_sampled_textures_exceed(
    device_id,
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Compute,
  );
  if sampled_invalid {
    crate::state::report_validation(
      device_id,
      "The number of sampled textures exceeds maxSampledTexturesPerShaderStage",
    );
  }
  let uniform_invalid = shader_uniform_buffers_exceed(
    device_id,
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Compute,
  );
  if uniform_invalid {
    crate::state::report_validation(
      device_id,
      "The number of uniform buffers exceeds maxUniformBuffersPerShaderStage",
    );
  }
  let group_invalid = bind_group_index_exceeds(
    device_id,
    &module.source,
    entry.as_deref(),
    naga::ShaderStage::Compute,
  );
  if group_invalid {
    crate::state::report_validation(
      device_id,
      "The bind group index exceeds maxBindGroups",
    );
  }
  let invalid = sample_invalid
    || storage_invalid
    || sampled_invalid
    || uniform_invalid
    || group_invalid;
  let immediate_size = explicit.as_ref().map(GpuPipelineLayout::immediate_size);
  let compile = (!invalid).then(|| {
    let device = handle.device.clone();
    let module = module.module().clone();
    let layout = explicit.as_ref().map(|layout| layout.layout().clone());
    let label = label.clone();
    Box::new(move || {
      let pairs = constant_pairs(&constants);
      device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: label.as_deref(),
        layout: layout.as_ref(),
        module: &module,
        entry_point: entry.as_deref(),
        compilation_options: wgpu::PipelineCompilationOptions {
          constants: &pairs,
          ..Default::default()
        },
        cache: None,
      })
    }) as Box<dyn FnOnce() -> wgpu::ComputePipeline + Send>
  });
  let device = handle.device.clone();
  let finish = Box::new(move |pipeline| {
    let (pipeline, immediate_size) = match pipeline {
      Some(Ok(pipeline)) => (pipeline, immediate_size),
      other => {
        // A depth texture paired with a filtering sampler, workgroup storage
        // past the reported limit, too many sampled textures, or a used
        // binding group past maxBindGroups, already recorded its own error.
        // WebGPU still returns a pipeline.
        if other.is_some() {
          crate::state::report_validation(
            device_id,
            "The compute pipeline is invalid",
          );
        }
        let pipeline = stand_in_compute_pipeline(&device).ok_or_else(|| {
          OpError::dom("OperationError", "The compute pipeline is invalid")
        })?;
        (pipeline, Some(0))
      }
    };
    Ok(New(GpuComputePipeline {
      pipeline,
      immediate_size,
      device_id,
      label: ObjectLabel::new(label),
    }))
  });
  Ok(Prepared { compile, finish })
}

pub fn create_compute_pipeline(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuComputePipeline>, OpError> {
  prepare_compute_pipeline(scope, device_id, handle, descriptor)?.run()
}

pub fn create_query_set(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuQuerySet>, OpError> {
  let object = js::object(scope, descriptor)
    .ok_or_else(|| OpError::type_("createQuerySet requires a descriptor"))?;
  let kind = match required_string(scope, object, "type")?.as_str() {
    "occlusion" => QueryKind::Occlusion,
    "timestamp" => QueryKind::Timestamp,
    _ => return Err(OpError::type_("The query type is invalid")),
  };
  if kind == QueryKind::Timestamp
    && !handle
      .device
      .features()
      .contains(wgpu::Features::TIMESTAMP_QUERY)
  {
    return Err(OpError::dom(
      "NotSupportedError",
      "timestamp-query is not enabled",
    ));
  }
  let count = js::required_u32(scope, object, "count")?;
  let label = optional_label(scope, object)?;
  let ty = match kind {
    QueryKind::Occlusion => wgpu::QueryType::Occlusion,
    QueryKind::Timestamp => wgpu::QueryType::Timestamp,
  };
  // wgpu rejects a count of 0. The JavaScript set still reports 0.
  let over_max = count > 4096;
  if over_max {
    crate::state::report_validation(device_id, "The query count is invalid");
  }
  let host_count = if count == 0 || over_max { 1 } else { count };
  let set = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    handle.device.create_query_set(&wgpu::QuerySetDescriptor {
      label: label.as_deref(),
      ty,
      count: host_count,
    })
  }));
  let set = set
    .map_err(|_| OpError::dom("OperationError", "The query set is invalid"))?;
  Ok(New(GpuQuerySet {
    set,
    device_id,
    kind,
    count,
    label: ObjectLabel::new(label),
    valid: !over_max,
    destroyed: Cell::new(false),
  }))
}

struct VertexSet {
  stride: u64,
  step: wgpu::VertexStepMode,
  attributes: Vec<wgpu::VertexAttribute>,
}

#[derive(Clone)]
struct ColorTargetOwned {
  format: wgpu::TextureFormat,
  blend: Option<wgpu::BlendState>,
  write_mask: wgpu::ColorWrites,
  /// A bit outside red, green, blue, and alpha. `write_mask` is then empty.
  write_mask_invalid: bool,
}

/// Spec color-attachment bytes per sample. A format with no render cost is
/// skipped; that format is already invalid as a color attachment.
pub(crate) fn color_attachment_bytes(
  formats: &[Option<wgpu::TextureFormat>],
) -> u32 {
  let mut total = 0u32;
  for format in formats.iter().flatten() {
    let Some(cost) = format.target_pixel_byte_cost() else {
      continue;
    };
    let Some(align) = format.target_component_alignment() else {
      return u32::MAX;
    };
    let Some(aligned) = align_up(total, align) else {
      return u32::MAX;
    };
    let Some(next) = aligned.checked_add(cost) else {
      return u32::MAX;
    };
    total = next;
  }
  total
}

fn align_up(value: u32, align: u32) -> Option<u32> {
  if align == 0 {
    return None;
  }
  let remainder = value % align;
  if remainder == 0 {
    return Some(value);
  }
  value.checked_add(align - remainder)
}

/// The shared device may allow more color-attachment bytes than this
/// JavaScript device reports.
fn color_target_bytes_exceed(
  device_id: u64,
  targets: &[Option<ColorTargetOwned>],
) -> bool {
  let Ok(max_bytes) = crate::device::reported_limit_named(
    device_id,
    "maxColorAttachmentBytesPerSample",
  ) else {
    return false;
  };
  let formats = targets
    .iter()
    .map(|target| target.as_ref().map(|target| target.format))
    .collect::<Vec<_>>();
  color_attachment_bytes(&formats) > max_bytes
}

/// Compatibility mode requires every non-null color target to share a blend
/// state and a write mask.
fn color_targets_differ(targets: &[Option<ColorTargetOwned>]) -> bool {
  let mut seen: Option<&ColorTargetOwned> = None;
  for target in targets.iter().flatten() {
    if let Some(previous) = seen {
      if previous.blend != target.blend
        || previous.write_mask != target.write_mask
      {
        return true;
      }
    } else {
      seen = Some(target);
    }
  }
  false
}

#[derive(Clone)]
struct FragmentOwned {
  module: wgpu::ShaderModule,
  device_id: u64,
  entry: Option<String>,
  source: Arc<str>,
  targets: Vec<Option<ColorTargetOwned>>,
  constants: Vec<(String, f64)>,
}

/// Mip and layer range of one texture view. `aspect` `all` overlaps depth and
/// stencil; those two aspects do not overlap each other.
#[derive(Clone, Copy)]
struct TextureSpan {
  texture_id: u64,
  base_mip: u32,
  mip_count: u32,
  base_layer: u32,
  layer_count: u32,
  aspect: wgpu::TextureAspect,
}

/// How a bind-group layout entry uses a texture. In a render pass, sampled
/// and read-only storage may share a subresource, and any other pair may
/// share it only when the two accesses are equal, including two write-only
/// bindings. A compute dispatch allows only read-only accesses to share one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextureAccess {
  Sampled,
  Storage(wgpu::StorageTextureAccess),
}

impl TextureAccess {
  fn read_only(self) -> bool {
    match self {
      Self::Sampled => true,
      Self::Storage(access) => access == wgpu::StorageTextureAccess::ReadOnly,
    }
  }

  fn compatible(self, other: Self) -> bool {
    self == other || (self.read_only() && other.read_only())
  }

  fn dispatch_compatible(self, other: Self) -> bool {
    self.read_only() && other.read_only()
  }
}

#[derive(Clone, Copy)]
struct TextureBinding {
  binding: u32,
  access: TextureAccess,
}

#[derive(Clone, Copy)]
pub(crate) struct TextureUse {
  pub texture_id: u64,
  pub base_mip: u32,
  pub mip_count: u32,
  pub base_layer: u32,
  pub layer_count: u32,
  pub aspect: wgpu::TextureAspect,
  pub access: TextureAccess,
}

/// One render pass is one usage scope. Every `setBindGroup` contributes,
/// including a group that a later call at the same index replaces. Returns
/// whether `added` conflicts with `current` or with itself.
pub(crate) fn extend_texture_uses(
  current: &mut Vec<TextureUse>,
  added: &[TextureUse],
) -> bool {
  let mut conflict = false;
  for next in added {
    if current.iter().any(|old| texture_use_conflicts(*old, *next)) {
      conflict = true;
    }
    current.push(*next);
  }
  conflict
}

fn subresources_overlap(left: TextureUse, right: TextureUse) -> bool {
  left.texture_id == right.texture_id
    && range_overlaps(
      left.base_mip,
      left.mip_count,
      right.base_mip,
      right.mip_count,
    )
    && range_overlaps(
      left.base_layer,
      left.layer_count,
      right.base_layer,
      right.layer_count,
    )
    && aspects_overlap(left.aspect, right.aspect)
}

fn texture_use_conflicts(left: TextureUse, right: TextureUse) -> bool {
  subresources_overlap(left, right) && !left.access.compatible(right.access)
}

/// One compute dispatch is one usage scope. Writable storage aliases even
/// when both bindings use the same access. Returns whether `added` conflicts
/// with `current` or with itself.
pub(crate) fn extend_dispatch_uses(
  current: &mut Vec<TextureUse>,
  added: &[TextureUse],
) -> bool {
  let mut conflict = false;
  for next in added {
    if current.iter().any(|old| {
      subresources_overlap(*old, *next)
        && !old.access.dispatch_compatible(next.access)
    }) {
      conflict = true;
    }
    current.push(*next);
  }
  conflict
}

fn range_overlaps(
  start: u32,
  count: u32,
  other: u32,
  other_count: u32,
) -> bool {
  let end = start.saturating_add(count);
  let other_end = other.saturating_add(other_count);
  start < other_end && other < end
}

fn aspects_overlap(
  left: wgpu::TextureAspect,
  right: wgpu::TextureAspect,
) -> bool {
  left == wgpu::TextureAspect::All
    || right == wgpu::TextureAspect::All
    || left == right
}

fn texture_bindings_of(
  entries: &[wgpu::BindGroupLayoutEntry],
) -> Vec<TextureBinding> {
  entries
    .iter()
    .filter_map(|entry| {
      let access = match entry.ty {
        wgpu::BindingType::Texture { .. } => TextureAccess::Sampled,
        wgpu::BindingType::StorageTexture { access, .. } => {
          TextureAccess::Storage(access)
        }
        _ => return None,
      };
      Some(TextureBinding {
        binding: entry.binding,
        access,
      })
    })
    .collect()
}

fn sample_facts_of(entries: &[wgpu::BindGroupLayoutEntry]) -> GroupSampleFacts {
  let mut facts = GroupSampleFacts::default();
  for entry in entries {
    match entry.ty {
      wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Depth,
        ..
      } => facts.depth.push(entry.binding),
      wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering) => {
        facts.filtering.push(entry.binding);
      }
      _ => {}
    }
  }
  facts
}

fn texture_uses_for(
  bindings: &[TextureBinding],
  built: &[BuiltEntry],
) -> Vec<TextureUse> {
  let mut uses = Vec::new();
  for entry in built {
    let OwnedBinding::View(_, _, span) = &entry.owned else {
      continue;
    };
    let Some(binding) =
      bindings.iter().find(|item| item.binding == entry.binding)
    else {
      continue;
    };
    uses.push(TextureUse {
      texture_id: span.texture_id,
      base_mip: span.base_mip,
      mip_count: span.mip_count,
      base_layer: span.base_layer,
      layer_count: span.layer_count,
      aspect: span.aspect,
      access: binding.access,
    });
  }
  uses
}

enum OwnedBinding {
  Buffer(wgpu::Buffer, u64, Option<u64>),
  View(wgpu::TextureView, ViewCheck, TextureSpan),
  Sampler(wgpu::Sampler),
  External(wgpu::ExternalTexture),
}

/// What `createBindGroup` checks for a texture view resource itself.
#[derive(Clone, Copy)]
struct ViewCheck {
  /// A compatibility binding-dimension mismatch.
  mismatch: bool,
  /// The view, or the texture a `GPUTexture` resource stands for, is invalid.
  invalid: bool,
}

impl ViewCheck {
  fn of(view: &GpuTextureView) -> Self {
    Self {
      mismatch: view.binding_mismatch(),
      invalid: view.is_invalid(),
    }
  }
}

struct BuiltEntry {
  binding: u32,
  owned: OwnedBinding,
  device_id: u64,
}

impl BuiltEntry {
  fn resource(&self) -> wgpu::BindingResource<'_> {
    match &self.owned {
      OwnedBinding::Buffer(buffer, offset, size) => {
        wgpu::BindingResource::Buffer(wgpu::BufferBinding {
          buffer,
          offset: *offset,
          size: size.and_then(std::num::NonZeroU64::new),
        })
      }
      OwnedBinding::View(view, _, _) => {
        wgpu::BindingResource::TextureView(view)
      }
      OwnedBinding::Sampler(sampler) => wgpu::BindingResource::Sampler(sampler),
      OwnedBinding::External(external) => {
        wgpu::BindingResource::ExternalTexture(external)
      }
    }
  }
}

fn binding_layout_entries(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<(Vec<wgpu::BindGroupLayoutEntry>, bool), OpError> {
  let list = array_of(scope, object, "entries")?;
  let mut entries = Vec::new();
  let mut invalid = false;
  for value in list {
    let entry = js::object(scope, value).ok_or_else(|| {
      OpError::type_("A bind group layout entry must be an object")
    })?;
    let binding = js::required_u32(scope, entry, "binding")?;
    let visibility = js::required_u32(scope, entry, "visibility")?;
    let Some(ty) = layout_binding_type(scope, entry, features)? else {
      invalid = true;
      continue;
    };
    entries.push(wgpu::BindGroupLayoutEntry {
      binding,
      visibility: wgpu::ShaderStages::from_bits_truncate(visibility),
      ty,
      count: None,
    });
  }
  Ok((entries, invalid))
}

fn layout_binding_type(
  scope: &mut v8::PinScope,
  entry: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Option<wgpu::BindingType>, OpError> {
  let buffer = present_object(scope, entry, "buffer")?;
  let sampler = present_object(scope, entry, "sampler")?;
  let texture = present_object(scope, entry, "texture")?;
  let storage = present_object(scope, entry, "storageTexture")?;
  let external = js::get(scope, entry, "externalTexture")?
    .is_some_and(|value| !value.is_null_or_undefined());
  let chosen = [
    buffer.is_some(),
    sampler.is_some(),
    texture.is_some(),
    storage.is_some(),
    external,
  ]
  .into_iter()
  .filter(|present| *present)
  .count();
  // Zero types, or more than one, invalidates the layout. The call still
  // returns the layout.
  if chosen != 1 {
    return Ok(None);
  }
  if external {
    if !features.contains(wgpu::Features::EXTERNAL_TEXTURE) {
      return Err(js::unsupported("externalTexture"));
    }
    return Ok(Some(wgpu::BindingType::ExternalTexture));
  }
  if let Some(buffer) = buffer {
    return Ok(Some(buffer_binding(scope, buffer)?));
  }
  if let Some(sampler) = sampler {
    return Ok(Some(wgpu::BindingType::Sampler(sampler_binding(
      scope, sampler,
    )?)));
  }
  if let Some(texture) = texture {
    return Ok(Some(texture_binding(scope, texture)?));
  }
  Ok(Some(storage_binding(scope, storage.unwrap(), features)?))
}

fn bind_entries(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<BuiltEntry>, OpError> {
  let list = array_of(scope, object, "entries")?;
  let mut entries = Vec::new();
  for value in list {
    let entry = js::object(scope, value)
      .ok_or_else(|| OpError::type_("A bind group entry must be an object"))?;
    let binding = js::required_u32(scope, entry, "binding")?;
    let resource = js::get(scope, entry, "resource")?
      .ok_or_else(|| OpError::type_("Bind group resource is required"))?;
    let (owned, device_id) = owned_binding(scope, resource)?;
    entries.push(BuiltEntry {
      binding,
      owned,
      device_id,
    });
  }
  Ok(entries)
}

fn owned_binding(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(OwnedBinding, u64), OpError> {
  if let Some(view) = host_view(scope, value) {
    return Ok((
      OwnedBinding::View(view.view()?, ViewCheck::of(view), view.span()),
      view.device_id(),
    ));
  }
  // A texture binds its default view, the one `createView()` returns.
  if let Some(texture) = host_texture(scope, value) {
    let device_id = texture.device_id();
    let view = texture.build_view(scope, None, false)?;
    return Ok((
      OwnedBinding::View(view.view()?, ViewCheck::of(&view), view.span()),
      device_id,
    ));
  }
  if let Some(sampler) = host_sampler(scope, value) {
    return Ok((
      OwnedBinding::Sampler(sampler.sampler().clone()),
      sampler.device_id(),
    ));
  }
  if let Some(buffer) = host_buffer(scope, value) {
    let device_id = buffer.device_id();
    return Ok((
      OwnedBinding::Buffer(binding_buffer(buffer)?, 0, None),
      device_id,
    ));
  }
  if let Some(external) = host_external(scope, value) {
    return Ok((
      OwnedBinding::External(external.external().clone()),
      external.device_id(),
    ));
  }
  let Some(object) = js::object(scope, value) else {
    return Err(OpError::type_("The bind group resource is invalid"));
  };
  let buffer_value = js::get(scope, object, "buffer")?
    .ok_or_else(|| OpError::type_("The bind group resource is invalid"))?;
  let buffer = host_buffer(scope, buffer_value)
    .ok_or_else(|| OpError::type_("The bind group resource is not a buffer"))?;
  let offset = js::field_u64(scope, object, "offset")?.unwrap_or(0);
  let size = js::field_u64(scope, object, "size")?;
  let device_id = buffer.device_id();
  Ok((
    OwnedBinding::Buffer(binding_buffer(buffer)?, offset, size),
    device_id,
  ))
}

fn binding_buffer(buffer: &GpuBuffer) -> Result<wgpu::Buffer, OpError> {
  if buffer.is_lost() {
    return buffer.recorded().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The buffer is destroyed")
    });
  }
  buffer.alive()
}

fn vertex_attributes(
  scope: &mut v8::PinScope,
  vertex: v8::Local<v8::Object>,
) -> Result<Vec<Option<VertexSet>>, OpError> {
  let Some(buffers) = js::get(scope, vertex, "buffers")? else {
    return Ok(Vec::new());
  };
  let Ok(array) = v8::Local::<v8::Array>::try_from(buffers) else {
    return Err(OpError::type_("GPUVertexState.buffers must be an array"));
  };
  let mut sets = Vec::new();
  for index in 0..array.length() {
    let value = js::read_index(scope, array, index)?;
    if value.is_null_or_undefined() {
      sets.push(None);
      continue;
    }
    let layout = js::object(scope, value).ok_or_else(|| {
      OpError::type_("A vertex buffer layout must be an object")
    })?;
    let stride = js::required_u64(scope, layout, "arrayStride")?;
    let step = match js::get(scope, layout, "stepMode")?
      .map(|value| yuzuko_core::to_string(scope, value))
      .transpose()?
      .as_deref()
    {
      None | Some("vertex") => wgpu::VertexStepMode::Vertex,
      Some("instance") => wgpu::VertexStepMode::Instance,
      _ => {
        return Err(OpError::type_("The vertex step mode is invalid"));
      }
    };
    let mut attributes = Vec::new();
    if let Some(list) = js::get(scope, layout, "attributes")? {
      let array = v8::Local::<v8::Array>::try_from(list)
        .map_err(|_| OpError::type_("Vertex attributes must be an array"))?;
      for index in 0..array.length() {
        let value = js::read_index(scope, array, index)?;
        let attribute = js::object(scope, value).ok_or_else(|| {
          OpError::type_("A vertex attribute must be an object")
        })?;
        let format =
          vertex_format(&required_string(scope, attribute, "format")?)?;
        let offset = js::required_u64(scope, attribute, "offset")?;
        let shader_location =
          js::required_u32(scope, attribute, "shaderLocation")?;
        attributes.push(wgpu::VertexAttribute {
          format,
          offset,
          shader_location,
        });
      }
    }
    sets.push(Some(VertexSet {
      stride,
      step,
      attributes,
    }));
  }
  Ok(sets)
}

fn vertex_steps(sets: &[Option<VertexSet>]) -> Arc<[Option<VertexStep>]> {
  sets
    .iter()
    .map(|set| {
      set.as_ref().map(|set| {
        let last = set
          .attributes
          .iter()
          .map(|attribute| {
            attribute
              .offset
              .saturating_add(vertex_format_bytes(attribute.format))
          })
          .max()
          .unwrap_or(0);
        VertexStep {
          stride: set.stride,
          last,
          instance: set.step == wgpu::VertexStepMode::Instance,
        }
      })
    })
    .collect()
}

fn vertex_format_bytes(format: wgpu::VertexFormat) -> u64 {
  match format {
    wgpu::VertexFormat::Uint8
    | wgpu::VertexFormat::Sint8
    | wgpu::VertexFormat::Unorm8
    | wgpu::VertexFormat::Snorm8 => 1,
    wgpu::VertexFormat::Uint8x2
    | wgpu::VertexFormat::Sint8x2
    | wgpu::VertexFormat::Unorm8x2
    | wgpu::VertexFormat::Snorm8x2
    | wgpu::VertexFormat::Uint16
    | wgpu::VertexFormat::Sint16
    | wgpu::VertexFormat::Unorm16
    | wgpu::VertexFormat::Snorm16
    | wgpu::VertexFormat::Float16 => 2,
    wgpu::VertexFormat::Uint8x4
    | wgpu::VertexFormat::Sint8x4
    | wgpu::VertexFormat::Unorm8x4
    | wgpu::VertexFormat::Snorm8x4
    | wgpu::VertexFormat::Uint16x2
    | wgpu::VertexFormat::Sint16x2
    | wgpu::VertexFormat::Unorm16x2
    | wgpu::VertexFormat::Snorm16x2
    | wgpu::VertexFormat::Float16x2
    | wgpu::VertexFormat::Float32
    | wgpu::VertexFormat::Uint32
    | wgpu::VertexFormat::Sint32
    | wgpu::VertexFormat::Unorm10_10_10_2
    | wgpu::VertexFormat::Unorm8x4Bgra => 4,
    wgpu::VertexFormat::Uint16x4
    | wgpu::VertexFormat::Sint16x4
    | wgpu::VertexFormat::Unorm16x4
    | wgpu::VertexFormat::Snorm16x4
    | wgpu::VertexFormat::Float16x4
    | wgpu::VertexFormat::Float32x2
    | wgpu::VertexFormat::Uint32x2
    | wgpu::VertexFormat::Sint32x2
    | wgpu::VertexFormat::Float64 => 8,
    wgpu::VertexFormat::Float32x3
    | wgpu::VertexFormat::Uint32x3
    | wgpu::VertexFormat::Sint32x3 => 12,
    wgpu::VertexFormat::Float32x4
    | wgpu::VertexFormat::Uint32x4
    | wgpu::VertexFormat::Sint32x4
    | wgpu::VertexFormat::Float64x2 => 16,
    wgpu::VertexFormat::Float64x3 => 24,
    wgpu::VertexFormat::Float64x4 => 32,
  }
}

fn blend_state(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Option<wgpu::BlendState>, OpError> {
  let Some(value) = js::get(scope, target, "blend")? else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  let object = js::object(scope, value)
    .ok_or_else(|| OpError::type_("GPUBlendState must be an object"))?;
  Ok(Some(wgpu::BlendState {
    color: blend_component(scope, object, "color", features)?,
    alpha: blend_component(scope, object, "alpha", features)?,
  }))
}

fn blend_component(
  scope: &mut v8::PinScope,
  blend: v8::Local<v8::Object>,
  name: &str,
  features: wgpu::Features,
) -> Result<wgpu::BlendComponent, OpError> {
  let value =
    js::get(scope, blend, name)?.filter(|value| !value.is_null_or_undefined());
  let Some(value) = value else {
    return Err(OpError::type_(format!("GPUBlendState.{name} is required")));
  };
  let object = js::object(scope, value).ok_or_else(|| {
    OpError::type_(format!("GPUBlendState.{name} must be an object"))
  })?;
  let operation = match js::get(scope, object, "operation")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None | Some("add") => wgpu::BlendOperation::Add,
    Some("subtract") => wgpu::BlendOperation::Subtract,
    Some("reverse-subtract") => wgpu::BlendOperation::ReverseSubtract,
    Some("min") => wgpu::BlendOperation::Min,
    Some("max") => wgpu::BlendOperation::Max,
    _ => return Err(OpError::type_("The blend operation is invalid")),
  };
  Ok(wgpu::BlendComponent {
    src_factor: blend_factor(scope, object, "srcFactor", features, true)?,
    dst_factor: blend_factor(scope, object, "dstFactor", features, false)?,
    operation,
  })
}

fn blend_factor(
  scope: &mut v8::PinScope,
  component: v8::Local<v8::Object>,
  name: &str,
  features: wgpu::Features,
  source: bool,
) -> Result<wgpu::BlendFactor, OpError> {
  let text = js::get(scope, component, name)?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?;
  let factor = match text.as_deref() {
    None if source => wgpu::BlendFactor::One,
    None => wgpu::BlendFactor::Zero,
    Some("zero") => wgpu::BlendFactor::Zero,
    Some("one") => wgpu::BlendFactor::One,
    Some("src") => wgpu::BlendFactor::Src,
    Some("one-minus-src") => wgpu::BlendFactor::OneMinusSrc,
    Some("src-alpha") => wgpu::BlendFactor::SrcAlpha,
    Some("one-minus-src-alpha") => wgpu::BlendFactor::OneMinusSrcAlpha,
    Some("dst") => wgpu::BlendFactor::Dst,
    Some("one-minus-dst") => wgpu::BlendFactor::OneMinusDst,
    Some("dst-alpha") => wgpu::BlendFactor::DstAlpha,
    Some("one-minus-dst-alpha") => wgpu::BlendFactor::OneMinusDstAlpha,
    Some("src-alpha-saturated") => wgpu::BlendFactor::SrcAlphaSaturated,
    Some("constant") => wgpu::BlendFactor::Constant,
    Some("one-minus-constant") => wgpu::BlendFactor::OneMinusConstant,
    Some("src1") => wgpu::BlendFactor::Src1,
    Some("one-minus-src1") => wgpu::BlendFactor::OneMinusSrc1,
    Some("src1-alpha") => wgpu::BlendFactor::Src1Alpha,
    Some("one-minus-src1-alpha") => wgpu::BlendFactor::OneMinusSrc1Alpha,
    _ => return Err(OpError::type_("The blend factor is invalid")),
  };
  if factor.ref_second_blend_source()
    && !features.contains(wgpu::Features::DUAL_SOURCE_BLENDING)
  {
    return Err(js::unsupported("Dual source blending"));
  }
  Ok(factor)
}

fn fragment_state(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Option<FragmentOwned>, OpError> {
  let Some(value) = js::get(scope, descriptor, "fragment")? else {
    return Ok(None);
  };
  if value.is_null() {
    return Ok(None);
  }
  let fragment = js::object(scope, value)
    .ok_or_else(|| OpError::type_("GPUFragmentState must be an object"))?;
  let module = shader_of(scope, fragment)?;
  let entry = js::get(scope, fragment, "entryPoint")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?;
  let constants = pipeline_constants(scope, fragment)?;
  let list = array_of(scope, fragment, "targets")?;
  let mut targets = Vec::new();
  for value in list {
    // A hole in the array is `undefined`. That is an empty slot, same as null.
    if value.is_null_or_undefined() {
      targets.push(None);
      continue;
    }
    let target = js::object(scope, value)
      .ok_or_else(|| OpError::type_("A color target must be an object"))?;
    let format = texture_format(&required_string(scope, target, "format")?)?;
    let format = require_texture_format(features, format)?;
    let blend = blend_state(scope, target, features)?;
    // Truncating would drop the extra bits and wgpu would accept the mask.
    let (write_mask, write_mask_invalid) =
      match js::field_u32(scope, target, "writeMask")? {
        Some(bits) => match wgpu::ColorWrites::from_bits(bits) {
          Some(mask) => (mask, false),
          None => (wgpu::ColorWrites::empty(), true),
        },
        None => (wgpu::ColorWrites::ALL, false),
      };
    targets.push(Some(ColorTargetOwned {
      format,
      blend,
      write_mask,
      write_mask_invalid,
    }));
  }
  Ok(Some(FragmentOwned {
    module: module.module().clone(),
    device_id: module.device_id,
    entry,
    source: Arc::clone(&module.source),
    targets,
    constants,
  }))
}

/// The fragment entry point returns `@builtin(sample_mask)`. A parse failure
/// leaves the check to wgpu, which rejects the shader on its own.
fn fragment_outputs_sample_mask(source: &str, entry: Option<&str>) -> bool {
  let Ok(module) = naga::front::wgsl::parse_str(source) else {
    return false;
  };
  module.entry_points.iter().any(|point| {
    point.stage == naga::ShaderStage::Fragment
      && entry.is_none_or(|name| point.name == name)
      && function_outputs_sample_mask(&module, &point.function)
  })
}

fn function_outputs_sample_mask(
  module: &naga::Module,
  function: &naga::Function,
) -> bool {
  let Some(result) = &function.result else {
    return false;
  };
  sample_mask_binding(result.binding.as_ref())
    || sample_mask_type(module, result.ty)
}

fn sample_mask_binding(binding: Option<&naga::Binding>) -> bool {
  matches!(
    binding,
    Some(naga::Binding::BuiltIn(naga::BuiltIn::SampleMask))
  )
}

fn sample_mask_type(
  module: &naga::Module,
  ty: naga::Handle<naga::Type>,
) -> bool {
  let naga::TypeInner::Struct { ref members, .. } = module.types[ty].inner
  else {
    return false;
  };
  members
    .iter()
    .any(|member| sample_mask_binding(member.binding.as_ref()))
}

struct LocationOutput {
  location: u32,
  /// `None` is blend source 0. Dual source uses `Some(1)` for the second.
  blend_src: Option<u32>,
  components: u8,
  kind: naga::ScalarKind,
}

enum FragmentEntry<'a> {
  One(&'a naga::Function),
  Missing,
  /// `entryPoint` was omitted and the module has several fragment entries.
  Ambiguous,
}

fn fragment_entry<'a>(
  module: &'a naga::Module,
  entry: Option<&str>,
) -> FragmentEntry<'a> {
  stage_entry(module, naga::ShaderStage::Fragment, entry)
}

fn stage_entry<'a>(
  module: &'a naga::Module,
  stage: naga::ShaderStage,
  entry: Option<&str>,
) -> FragmentEntry<'a> {
  let mut found = None;
  let mut count = 0;
  for point in &module.entry_points {
    if point.stage != stage {
      continue;
    }
    if entry.is_some_and(|name| point.name != name) {
      continue;
    }
    count += 1;
    if found.is_none() {
      found = Some(&point.function);
    }
  }
  match (entry.is_some(), count, found) {
    (_, 0, _) => FragmentEntry::Missing,
    (false, 1, Some(function)) | (true, _, Some(function)) => {
      FragmentEntry::One(function)
    }
    _ => FragmentEntry::Ambiguous,
  }
}

/// The `@location` outputs of one fragment entry. A struct result contributes
/// each member. A builtin is not a color output.
fn location_outputs(
  module: &naga::Module,
  function: &naga::Function,
) -> Vec<LocationOutput> {
  let Some(result) = &function.result else {
    return Vec::new();
  };
  let mut outputs = Vec::new();
  match &module.types[result.ty].inner {
    naga::TypeInner::Struct { members, .. } => {
      for member in members {
        push_location_output(
          module,
          member.ty,
          member.binding.as_ref(),
          &mut outputs,
        );
      }
    }
    _ => push_location_output(
      module,
      result.ty,
      result.binding.as_ref(),
      &mut outputs,
    ),
  }
  outputs
}

fn push_location_output(
  module: &naga::Module,
  ty: naga::Handle<naga::Type>,
  binding: Option<&naga::Binding>,
  outputs: &mut Vec<LocationOutput>,
) {
  let Some(naga::Binding::Location {
    location,
    blend_src,
    ..
  }) = binding
  else {
    return;
  };
  let Some((components, kind)) = scalar_components(module, ty) else {
    return;
  };
  outputs.push(LocationOutput {
    location: *location,
    blend_src: *blend_src,
    components,
    kind,
  });
}

fn scalar_components(
  module: &naga::Module,
  ty: naga::Handle<naga::Type>,
) -> Option<(u8, naga::ScalarKind)> {
  match module.types[ty].inner {
    naga::TypeInner::Scalar(scalar) => Some((1, scalar.kind)),
    naga::TypeInner::Vector { size, scalar } => {
      Some((u8::from(size), scalar.kind))
    }
    _ => None,
  }
}

fn blend_factor_reads_src_alpha(factor: wgpu::BlendFactor) -> bool {
  matches!(
    factor,
    wgpu::BlendFactor::SrcAlpha
      | wgpu::BlendFactor::OneMinusSrcAlpha
      | wgpu::BlendFactor::SrcAlphaSaturated
      | wgpu::BlendFactor::Src1Alpha
      | wgpu::BlendFactor::OneMinusSrc1Alpha
  )
}

fn fragment_sample_matches(
  format: wgpu::TextureFormat,
  kind: naga::ScalarKind,
) -> bool {
  match format.sample_type(None, None) {
    Some(wgpu::TextureSampleType::Float { .. }) => {
      kind == naga::ScalarKind::Float
    }
    Some(wgpu::TextureSampleType::Uint) => kind == naga::ScalarKind::Uint,
    Some(wgpu::TextureSampleType::Sint) => kind == naga::ScalarKind::Sint,
    Some(wgpu::TextureSampleType::Depth) | None => false,
  }
}

/// WebGPU allows an output wider than the color target. It rejects a narrower
/// one, a scalar type that is not the format's sample type, and a color blend
/// factor that reads source alpha unless the output has four components. A
/// target with no output is valid only when `writeMask` is 0. Alpha blend
/// factors do not add that rule. An omitted entry point with several fragment
/// entries, or a parse failure, leaves the check to wgpu.
fn fragment_color_output_invalid(
  source: &str,
  entry: Option<&str>,
  targets: &[Option<ColorTargetOwned>],
) -> bool {
  if targets.iter().all(Option::is_none) {
    return false;
  }
  let Ok(module) = naga::front::wgsl::parse_str(source) else {
    return false;
  };
  let outputs = match fragment_entry(&module, entry) {
    FragmentEntry::Ambiguous => return false,
    FragmentEntry::Missing => Vec::new(),
    FragmentEntry::One(function) => location_outputs(&module, function),
  };
  targets.iter().enumerate().any(|(index, target)| {
    target.as_ref().is_some_and(|target| {
      color_target_output_invalid(target, &outputs, index as u32)
    })
  })
}

fn color_target_output_invalid(
  target: &ColorTargetOwned,
  outputs: &[LocationOutput],
  location: u32,
) -> bool {
  let Some(output) = outputs.iter().find(|output| {
    output.location == location && output.blend_src.unwrap_or(0) == 0
  }) else {
    return !target.write_mask.is_empty();
  };
  if !fragment_sample_matches(target.format, output.kind) {
    return true;
  }
  if output.components < target.format.components() {
    return true;
  }
  let reads_src_alpha = target.blend.is_some_and(|blend| {
    blend_factor_reads_src_alpha(blend.color.src_factor)
      || blend_factor_reads_src_alpha(blend.color.dst_factor)
  });
  reads_src_alpha && output.components != 4
}

/// `@location` inputs of one fragment entry. A struct argument contributes
/// each member. A builtin is not a user location.
fn location_inputs(
  module: &naga::Module,
  function: &naga::Function,
) -> Vec<LocationOutput> {
  let mut inputs = Vec::new();
  for argument in &function.arguments {
    match &module.types[argument.ty].inner {
      naga::TypeInner::Struct { members, .. } => {
        for member in members {
          push_location_output(
            module,
            member.ty,
            member.binding.as_ref(),
            &mut inputs,
          );
        }
      }
      _ => push_location_output(
        module,
        argument.ty,
        argument.binding.as_ref(),
        &mut inputs,
      ),
    }
  }
  inputs
}

/// WebGPU requires a fragment input to have the same scalar type and the same
/// component count as the vertex output at that location. A location the
/// vertex does not write is a different error and stays with wgpu. An omitted
/// entry point with several entries, or a parse failure, leaves the check to
/// wgpu.
fn inter_stage_type_invalid(
  vertex_source: &str,
  vertex_entry: Option<&str>,
  fragment_source: &str,
  fragment_entry_name: Option<&str>,
) -> bool {
  // `enable subgroups` makes naga 30 stop parsing. Blank it the same way
  // shader compilation does, then compare the locations.
  let vertex_source = admit_subgroup_enable(vertex_source);
  let fragment_source = admit_subgroup_enable(fragment_source);
  let Ok(vertex) = naga::front::wgsl::parse_str(vertex_source.as_ref()) else {
    return false;
  };
  let Ok(fragment) = naga::front::wgsl::parse_str(fragment_source.as_ref())
  else {
    return false;
  };
  let FragmentEntry::One(vertex_function) =
    stage_entry(&vertex, naga::ShaderStage::Vertex, vertex_entry)
  else {
    return false;
  };
  let FragmentEntry::One(fragment_function) =
    stage_entry(&fragment, naga::ShaderStage::Fragment, fragment_entry_name)
  else {
    return false;
  };
  let outputs = location_outputs(&vertex, vertex_function);
  let inputs = location_inputs(&fragment, fragment_function);
  inputs.iter().any(|input| {
    outputs.iter().any(|output| {
      output.location == input.location
        && output.blend_src.unwrap_or(0) == input.blend_src.unwrap_or(0)
        && (output.components != input.components || output.kind != input.kind)
    })
  })
}

/// A binding group at or past `maxBindGroups` is still valid WGSL. wgpu
/// rejects it while creating the shader module, so that source is not passed
/// through. An unused declaration is removed. A declaration the module uses
/// is replaced with a stand-in module; pipeline creation reports the error.
fn shader_module_source<'a>(
  device_id: u64,
  source: Cow<'a, str>,
) -> Cow<'a, str> {
  let Ok(limit) =
    crate::device::reported_limit_named(device_id, "maxBindGroups")
  else {
    return source;
  };
  if naga::front::wgsl::parse_str(source.as_ref()).is_err() {
    return source;
  }
  let Some(blanked) = blank_high_group_declarations(source.as_ref(), limit)
  else {
    return source;
  };
  if naga::front::wgsl::parse_str(&blanked).is_ok() {
    return Cow::Owned(blanked);
  }
  Cow::Owned(
    "@vertex fn yuzuko_bind_group_stand_in() -> @builtin(position) vec4f {\n  return vec4f(0);\n}\n"
      .to_string(),
  )
}

fn blank_high_group_declarations(source: &str, limit: u32) -> Option<String> {
  let bytes = source.as_bytes();
  let mut ranges = Vec::new();
  let mut index = 0;
  let mut depth = 0i32;
  while index < bytes.len() {
    if depth == 0 {
      index = skip_wgsl_trivia(bytes, index);
      if index >= bytes.len() {
        break;
      }
      if bytes[index] == b'@'
        && let Some((start, end)) = high_group_statement(bytes, index, limit)
      {
        ranges.push((start, end));
        index = end;
        continue;
      }
    }
    match bytes.get(index) {
      Some(b'{') => depth += 1,
      Some(b'}') => depth -= 1,
      _ => {}
    }
    index += 1;
  }
  if ranges.is_empty() {
    return None;
  }
  let mut blanked = source.to_string();
  for (start, end) in ranges {
    if start > end || end > blanked.len() {
      return None;
    }
    blanked.replace_range(start..end, &" ".repeat(end - start));
  }
  Some(blanked)
}

/// `@group` at or past `limit` on a top-level `var` or `override`, from the
/// first attribute through the semicolon.
fn high_group_statement(
  bytes: &[u8],
  at: usize,
  limit: u32,
) -> Option<(usize, usize)> {
  let mut index = at;
  let mut high = false;
  loop {
    index = skip_wgsl_trivia(bytes, index);
    if bytes.get(index) != Some(&b'@') {
      break;
    }
    let name = ascii_ident(bytes, index + 1)?;
    let mut cursor = index + 1 + name.len();
    cursor = skip_wgsl_trivia(bytes, cursor);
    if bytes.get(cursor) == Some(&b'(') {
      cursor += 1;
      cursor = skip_wgsl_trivia(bytes, cursor);
      if name == "group"
        && let Some((value, next)) = decimal_u32(bytes, cursor)
      {
        if value >= limit {
          high = true;
        }
        cursor = skip_wgsl_trivia(bytes, next);
      }
      let mut paren = 1i32;
      while cursor < bytes.len() && paren > 0 {
        match bytes[cursor] {
          b'(' => paren += 1,
          b')' => paren -= 1,
          _ => {}
        }
        cursor += 1;
      }
      index = cursor;
    } else {
      index = cursor;
    }
  }
  index = skip_wgsl_trivia(bytes, index);
  let word = ascii_ident(bytes, index)?;
  if !high || (word != "var" && word != "override") {
    return None;
  }
  let end = skip_until_semicolon(bytes, index)?;
  Some((at, end))
}

fn decimal_u32(bytes: &[u8], index: usize) -> Option<(u32, usize)> {
  let mut end = index;
  while end < bytes.len() && bytes[end].is_ascii_digit() {
    end += 1;
  }
  if end == index {
    return None;
  }
  let text = std::str::from_utf8(&bytes[index..end]).ok()?;
  let value = text.parse::<u32>().ok()?;
  let mut after = end;
  if bytes.get(after) == Some(&b'u') {
    after += 1;
  }
  Some((value, after))
}

/// A resource the entry point statically uses must sit in a group below
/// `maxBindGroups`. A parse failure leaves the check to wgpu.
fn bind_group_index_exceeds(
  device_id: u64,
  source: &str,
  entry: Option<&str>,
  stage: naga::ShaderStage,
) -> bool {
  let Ok(limit) =
    crate::device::reported_limit_named(device_id, "maxBindGroups")
  else {
    return false;
  };
  let source = admit_subgroup_enable(source);
  let Ok(module) = naga::front::wgsl::parse_str(source.as_ref()) else {
    return false;
  };
  let FragmentEntry::One(function) = stage_entry(&module, stage, entry) else {
    return false;
  };
  let mut seen = Vec::new();
  let mut used = Vec::new();
  workgroup_globals_used(&module, function, &mut seen, &mut used);
  used.iter().any(|handle| {
    module.global_variables[*handle]
      .binding
      .is_some_and(|binding| binding.group >= limit)
  })
}

const SAMPLED_LIMIT: &str = "maxSampledTexturesPerShaderStage";
const UNIFORM_LIMIT: &str = "maxUniformBuffersPerShaderStage";

/// Sampled textures visible to vertex, fragment, and compute.
fn sampled_stage_counts(entries: &[wgpu::BindGroupLayoutEntry]) -> [u32; 3] {
  stage_counts(entries, |ty| {
    matches!(ty, wgpu::BindingType::Texture { .. })
  })
}

/// Uniform buffers visible to vertex, fragment, and compute.
fn uniform_stage_counts(entries: &[wgpu::BindGroupLayoutEntry]) -> [u32; 3] {
  stage_counts(entries, |ty| {
    matches!(
      ty,
      wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        ..
      }
    )
  })
}

fn stage_counts(
  entries: &[wgpu::BindGroupLayoutEntry],
  counted: impl Fn(&wgpu::BindingType) -> bool,
) -> [u32; 3] {
  let mut counts = [0u32; 3];
  for entry in entries {
    if !counted(&entry.ty) {
      continue;
    }
    if entry.visibility.contains(wgpu::ShaderStages::VERTEX) {
      counts[0] = counts[0].saturating_add(1);
    }
    if entry.visibility.contains(wgpu::ShaderStages::FRAGMENT) {
      counts[1] = counts[1].saturating_add(1);
    }
    if entry.visibility.contains(wgpu::ShaderStages::COMPUTE) {
      counts[2] = counts[2].saturating_add(1);
    }
  }
  counts
}

fn stage_counts_exceed(device_id: u64, name: &str, counts: [u32; 3]) -> bool {
  let Ok(limit) = crate::device::reported_limit_named(device_id, name) else {
    return false;
  };
  counts.iter().any(|count| *count > limit)
}

/// Sampled textures statically used by the entry point must fit in
/// `maxSampledTexturesPerShaderStage`. Storage textures do not count. A
/// binding array whose size is not fixed, or a parse failure, leaves the
/// check to wgpu.
fn shader_sampled_textures_exceed(
  device_id: u64,
  source: &str,
  entry: Option<&str>,
  stage: naga::ShaderStage,
) -> bool {
  let Ok(limit) = crate::device::reported_limit_named(device_id, SAMPLED_LIMIT)
  else {
    return false;
  };
  let Some((module, used)) = stage_globals(source, entry, stage) else {
    return false;
  };
  let Some(total) = sampled_texture_total(&module, &used) else {
    return false;
  };
  total > limit
}

/// Uniform buffers statically used by the entry point must fit in
/// `maxUniformBuffersPerShaderStage`. A parse failure leaves the check to
/// wgpu.
fn shader_uniform_buffers_exceed(
  device_id: u64,
  source: &str,
  entry: Option<&str>,
  stage: naga::ShaderStage,
) -> bool {
  let Ok(limit) = crate::device::reported_limit_named(device_id, UNIFORM_LIMIT)
  else {
    return false;
  };
  let Some((module, used)) = stage_globals(source, entry, stage) else {
    return false;
  };
  let total = used
    .iter()
    .filter(|handle| {
      module.global_variables[**handle].space == naga::AddressSpace::Uniform
    })
    .count();
  total > limit as usize
}

/// The module and the globals one entry point statically uses.
fn stage_globals(
  source: &str,
  entry: Option<&str>,
  stage: naga::ShaderStage,
) -> Option<(naga::Module, Vec<naga::Handle<naga::GlobalVariable>>)> {
  let source = admit_subgroup_enable(source);
  let module = naga::front::wgsl::parse_str(source.as_ref()).ok()?;
  let FragmentEntry::One(function) = stage_entry(&module, stage, entry) else {
    return None;
  };
  let mut seen = Vec::new();
  let mut used = Vec::new();
  workgroup_globals_used(&module, function, &mut seen, &mut used);
  Some((module, used))
}

fn sampled_texture_total(
  module: &naga::Module,
  used: &[naga::Handle<naga::GlobalVariable>],
) -> Option<u32> {
  let mut total = 0u32;
  for handle in used {
    let count =
      sampled_binding_count(module, module.global_variables[*handle].ty)?;
    total = total.saturating_add(count);
  }
  Some(total)
}

fn sampled_binding_count(
  module: &naga::Module,
  ty: naga::Handle<naga::Type>,
) -> Option<u32> {
  match &module.types[ty].inner {
    naga::TypeInner::Image { class, .. } => match class {
      naga::ImageClass::Storage { .. } => Some(0),
      _ => Some(1),
    },
    naga::TypeInner::BindingArray { base, size } => {
      if sampled_binding_count(module, *base)? == 0 {
        return Some(0);
      }
      match size {
        naga::ArraySize::Constant(count) => Some(count.get()),
        _ => None,
      }
    }
    _ => Some(0),
  }
}

/// Workgroup variables statically used by the compute entry point, each
/// rounded up to 16 bytes, must fit in `maxComputeWorkgroupStorageSize`.
/// An omitted entry point with several entries, a parse failure, or a size
/// that is not fixed until pipeline creation leaves the check to wgpu.
fn workgroup_storage_exceeds(
  device_id: u64,
  source: &str,
  entry: Option<&str>,
  constants: &[(String, f64)],
) -> bool {
  let Ok(limit) = crate::device::reported_limit_named(
    device_id,
    "maxComputeWorkgroupStorageSize",
  ) else {
    return false;
  };
  let source = admit_subgroup_enable(source);
  let Ok(module) = naga::front::wgsl::parse_str(source.as_ref()) else {
    return false;
  };
  let FragmentEntry::One(function) =
    stage_entry(&module, naga::ShaderStage::Compute, entry)
  else {
    return false;
  };
  let mut seen = Vec::new();
  let mut used = Vec::new();
  workgroup_globals_used(&module, function, &mut seen, &mut used);
  let Some(total) = workgroup_storage_bytes(&module, &used, constants) else {
    return false;
  };
  total > limit
}

fn workgroup_globals_used(
  module: &naga::Module,
  function: &naga::Function,
  seen: &mut Vec<usize>,
  used: &mut Vec<naga::Handle<naga::GlobalVariable>>,
) {
  for (_, expression) in function.expressions.iter() {
    let naga::Expression::GlobalVariable(handle) = expression else {
      continue;
    };
    if !used.contains(handle) {
      used.push(*handle);
    }
  }
  let mut calls = Vec::new();
  collect_function_calls(&function.body, &mut calls);
  for handle in calls {
    let index = handle.index();
    if seen.contains(&index) {
      continue;
    }
    seen.push(index);
    workgroup_globals_used(module, &module.functions[handle], seen, used);
  }
}

/// `None` when a used variable's size stays unknown. An override-expression
/// array length uses the pipeline constant of that name or numeric id.
fn workgroup_storage_bytes(
  module: &naga::Module,
  used: &[naga::Handle<naga::GlobalVariable>],
  constants: &[(String, f64)],
) -> Option<u32> {
  let context = naga::proc::GlobalCtx {
    types: &module.types,
    constants: &module.constants,
    overrides: &module.overrides,
    global_expressions: &module.global_expressions,
  };
  let mut total = 0u32;
  for handle in used {
    let variable = &module.global_variables[*handle];
    if variable.space != naga::AddressSpace::WorkGroup {
      continue;
    }
    let size = concrete_type_size(
      &module.types[variable.ty].inner,
      module,
      constants,
      context,
    )?;
    // WebGPU rounds each workgroup variable up to 16 bytes.
    let padded = size.saturating_add(15) & !15;
    total = total.saturating_add(padded);
  }
  Some(total)
}

fn concrete_type_size(
  inner: &naga::TypeInner,
  module: &naga::Module,
  constants: &[(String, f64)],
  context: naga::proc::GlobalCtx<'_>,
) -> Option<u32> {
  match inner {
    naga::TypeInner::Array { base, size, stride } => {
      if type_size_is_pending(&module.types[*base].inner, module) {
        return None;
      }
      let count = match size {
        naga::ArraySize::Constant(count) => count.get(),
        naga::ArraySize::Pending(handle) => {
          override_count(module, *handle, constants)?
        }
        naga::ArraySize::Dynamic => return None,
      };
      count.checked_mul(*stride)
    }
    naga::TypeInner::Struct { members, span } => {
      if members.iter().any(|member| {
        type_size_is_pending(&module.types[member.ty].inner, module)
      }) {
        return None;
      }
      Some(*span)
    }
    other => other.try_size(context),
  }
}

fn override_count(
  module: &naga::Module,
  handle: naga::Handle<naga::Override>,
  constants: &[(String, f64)],
) -> Option<u32> {
  let over = &module.overrides[handle];
  let value = constants.iter().find_map(|(key, value)| {
    let named = over.name.as_ref().is_some_and(|name| name == key);
    let numbered = over.id.is_some_and(|id| key == &id.to_string());
    (named || numbered).then_some(*value)
  })?;
  if !value.is_finite() || value < 0.0 || value > f64::from(u32::MAX) {
    return None;
  }
  if value.fract() != 0.0 {
    return None;
  }
  Some(value as u32)
}

fn type_size_is_pending(
  inner: &naga::TypeInner,
  module: &naga::Module,
) -> bool {
  match inner {
    naga::TypeInner::Array { base, size, .. } => {
      !matches!(size, naga::ArraySize::Constant(_))
        || type_size_is_pending(&module.types[*base].inner, module)
    }
    naga::TypeInner::Struct { members, .. } => members.iter().any(|member| {
      type_size_is_pending(&module.types[member.ty].inner, module)
    }),
    _ => false,
  }
}

/// WebGPU rejects a depth texture sampled with a filtering sampler.
/// `textureSampleCompare` uses a comparison sampler and stays valid.
/// An automatic layout treats `textureGather` as filtering and leaves a
/// plain `textureSample` of a depth texture alone. An omitted entry point
/// with several entries of that stage, or a parse failure, leaves the
/// check to wgpu. Only functions the entry calls are inspected.
fn depth_filtering_sample_invalid(
  source: &str,
  entry: Option<&str>,
  stage: naga::ShaderStage,
  groups: Option<&[GroupSampleFacts]>,
) -> bool {
  let Ok(module) = naga::front::wgsl::parse_str(source) else {
    return false;
  };
  let FragmentEntry::One(function) = stage_entry(&module, stage, entry) else {
    return false;
  };
  let mut seen = Vec::new();
  depth_filtering_in_function(&module, function, groups, &mut seen)
}

fn depth_filtering_in_function(
  module: &naga::Module,
  function: &naga::Function,
  groups: Option<&[GroupSampleFacts]>,
  seen: &mut Vec<usize>,
) -> bool {
  if function_samples_depth_with_filter(module, function, groups) {
    return true;
  }
  let mut calls = Vec::new();
  collect_function_calls(&function.body, &mut calls);
  for handle in calls {
    let index = handle.index();
    if seen.contains(&index) {
      continue;
    }
    seen.push(index);
    if depth_filtering_in_function(
      module,
      &module.functions[handle],
      groups,
      seen,
    ) {
      return true;
    }
  }
  false
}

fn collect_function_calls(
  block: &naga::Block,
  calls: &mut Vec<naga::Handle<naga::Function>>,
) {
  for statement in block.iter() {
    match statement {
      naga::Statement::Call { function, .. } => calls.push(*function),
      naga::Statement::Block(inner) => collect_function_calls(inner, calls),
      naga::Statement::If { accept, reject, .. } => {
        collect_function_calls(accept, calls);
        collect_function_calls(reject, calls);
      }
      naga::Statement::Switch { cases, .. } => {
        for case in cases {
          collect_function_calls(&case.body, calls);
        }
      }
      naga::Statement::Loop {
        body, continuing, ..
      } => {
        collect_function_calls(body, calls);
        collect_function_calls(continuing, calls);
      }
      _ => {}
    }
  }
}

fn function_samples_depth_with_filter(
  module: &naga::Module,
  function: &naga::Function,
  groups: Option<&[GroupSampleFacts]>,
) -> bool {
  function.expressions.iter().any(|(_, expression)| {
    let naga::Expression::ImageSample {
      image,
      sampler,
      gather,
      depth_ref,
      ..
    } = expression
    else {
      return false;
    };
    // A comparison sample pairs a depth texture with a comparison sampler.
    if depth_ref.is_some() {
      return false;
    }
    let Some(image) = depth_image_binding(module, function, *image) else {
      return false;
    };
    let Some(sampler) = non_comparison_sampler(module, function, *sampler)
    else {
      return false;
    };
    match groups {
      // `textureGather` requires a filtering sampler. `textureSample` does not.
      None => gather.is_some(),
      Some(groups) => {
        groups
          .get(image.group as usize)
          .is_some_and(|group| group.depth.contains(&image.binding))
          && groups
            .get(sampler.group as usize)
            .is_some_and(|group| group.filtering.contains(&sampler.binding))
      }
    }
  })
}

fn depth_image_binding(
  module: &naga::Module,
  function: &naga::Function,
  expr: naga::Handle<naga::Expression>,
) -> Option<naga::ResourceBinding> {
  let global = resource_global(module, function, expr)?;
  let naga::TypeInner::Image {
    class: naga::ImageClass::Depth { .. },
    ..
  } = module.types[global.ty].inner
  else {
    return None;
  };
  global.binding
}

fn non_comparison_sampler(
  module: &naga::Module,
  function: &naga::Function,
  expr: naga::Handle<naga::Expression>,
) -> Option<naga::ResourceBinding> {
  let global = resource_global(module, function, expr)?;
  let naga::TypeInner::Sampler { comparison: false } =
    module.types[global.ty].inner
  else {
    return None;
  };
  global.binding
}

fn resource_global<'a>(
  module: &'a naga::Module,
  function: &naga::Function,
  expr: naga::Handle<naga::Expression>,
) -> Option<&'a naga::GlobalVariable> {
  let handle = match &function.expressions[expr] {
    naga::Expression::GlobalVariable(handle) => *handle,
    naga::Expression::Load { pointer } => {
      let naga::Expression::GlobalVariable(handle) =
        &function.expressions[*pointer]
      else {
        return None;
      };
      *handle
    }
    _ => return None,
  };
  Some(&module.global_variables[handle])
}

fn optional_enum(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
  name: &str,
) -> Result<Option<String>, OpError> {
  let Some(object) = object else {
    return Ok(None);
  };
  match js::get(scope, object, name)? {
    Some(value) => Ok(Some(yuzuko_core::to_string(scope, value)?)),
    None => Ok(None),
  }
}

fn primitive_state(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<wgpu::PrimitiveState, OpError> {
  let object = js::get(scope, descriptor, "primitive")?
    .filter(|value| !value.is_null_or_undefined())
    .and_then(|value| js::object(scope, value));
  let topology = match optional_enum(scope, object, "topology")?.as_deref() {
    None | Some("triangle-list") => wgpu::PrimitiveTopology::TriangleList,
    Some("triangle-strip") => wgpu::PrimitiveTopology::TriangleStrip,
    Some("line-list") => wgpu::PrimitiveTopology::LineList,
    Some("line-strip") => wgpu::PrimitiveTopology::LineStrip,
    Some("point-list") => wgpu::PrimitiveTopology::PointList,
    _ => return Err(OpError::type_("The primitive topology is invalid")),
  };
  let cull_mode = match optional_enum(scope, object, "cullMode")?.as_deref() {
    None | Some("none") => None,
    Some("front") => Some(wgpu::Face::Front),
    Some("back") => Some(wgpu::Face::Back),
    _ => return Err(OpError::type_("The cull mode is invalid")),
  };
  let front_face = match optional_enum(scope, object, "frontFace")?.as_deref() {
    None | Some("ccw") => wgpu::FrontFace::Ccw,
    Some("cw") => wgpu::FrontFace::Cw,
    _ => return Err(OpError::type_("The front face is invalid")),
  };
  let strip_index_format =
    match optional_enum(scope, object, "stripIndexFormat")?.as_deref() {
      None => None,
      Some("uint16") => Some(wgpu::IndexFormat::Uint16),
      Some("uint32") => Some(wgpu::IndexFormat::Uint32),
      _ => return Err(OpError::type_("The strip index format is invalid")),
    };
  let unclipped_depth = match object {
    Some(object) => js::get(scope, object, "unclippedDepth")?
      .is_some_and(|value| value.boolean_value(scope)),
    None => false,
  };
  if unclipped_depth && !features.contains(wgpu::Features::DEPTH_CLIP_CONTROL) {
    return Err(js::unsupported("unclippedDepth"));
  }
  Ok(wgpu::PrimitiveState {
    topology,
    strip_index_format,
    front_face,
    cull_mode,
    unclipped_depth,
    polygon_mode: wgpu::PolygonMode::Fill,
    conservative: false,
  })
}

fn depth_stencil_state(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Option<wgpu::DepthStencilState>, OpError> {
  let Some(value) = js::get(scope, descriptor, "depthStencil")? else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  let object = js::object(scope, value)
    .ok_or_else(|| OpError::type_("depthStencil must be an object"))?;
  let format = texture_format(&required_string(scope, object, "format")?)?;
  let format = require_texture_format(features, format)?;
  // A format without a depth aspect may still say `depthWriteEnabled: false`
  // and `depthCompare: "always"`. Only a write, or a compare other than
  // "always", requires the aspect.
  let depth_write_enabled = if format.has_depth_aspect() {
    Some(
      js::get(scope, object, "depthWriteEnabled")?
        .ok_or_else(|| OpError::type_("depthWriteEnabled is required"))?
        .boolean_value(scope),
    )
  } else if js::get(scope, object, "depthWriteEnabled")?
    .is_some_and(|value| value.boolean_value(scope))
  {
    return Err(OpError::type_("The texture format has no depth aspect"));
  } else {
    None
  };
  let depth_compare = if format.has_depth_aspect() {
    Some(compare_function(
      scope,
      object,
      "depthCompare",
      wgpu::CompareFunction::Always,
    )?)
  } else {
    match js::get(scope, object, "depthCompare")? {
      Some(value) if !value.is_null_or_undefined() => {
        let name = yuzuko_core::to_string(scope, value)?;
        if name != "always" {
          return Err(OpError::type_("The texture format has no depth aspect"));
        }
        None
      }
      _ => None,
    }
  };
  let front = stencil_face(scope, object, "stencilFront")?;
  let back = stencil_face(scope, object, "stencilBack")?;
  let read_mask =
    js::field_u32(scope, object, "stencilReadMask")?.unwrap_or(0xFFFF_FFFF);
  let write_mask =
    js::field_u32(scope, object, "stencilWriteMask")?.unwrap_or(0xFFFF_FFFF);
  Ok(Some(wgpu::DepthStencilState {
    format,
    depth_write_enabled,
    depth_compare,
    stencil: wgpu::StencilState {
      front,
      back,
      read_mask,
      write_mask,
    },
    bias: wgpu::DepthBiasState {
      constant: field_i32(scope, object, "depthBias")?,
      slope_scale: field_f32_or_zero(scope, object, "depthBiasSlopeScale")?,
      clamp: field_f32_or_zero(scope, object, "depthBiasClamp")?,
    },
  }))
}

fn multisample_state(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<(wgpu::MultisampleState, bool), OpError> {
  let Some(value) = js::get(scope, descriptor, "multisample")? else {
    return Ok((wgpu::MultisampleState::default(), false));
  };
  if value.is_null_or_undefined() {
    return Ok((wgpu::MultisampleState::default(), false));
  }
  let object = js::object(scope, value)
    .ok_or_else(|| OpError::type_("multisample must be an object"))?;
  let requested = js::field_u32(scope, object, "count")?.unwrap_or(1);
  let count_invalid = requested != 1 && requested != 4;
  let count = if count_invalid { 1 } else { requested };
  let alpha_to_coverage_enabled =
    js::get(scope, object, "alphaToCoverageEnabled")?
      .is_some_and(|value| value.boolean_value(scope));
  let mask = js::field_u32(scope, object, "mask")?
    .map(u64::from)
    .unwrap_or(!0);
  Ok((
    wgpu::MultisampleState {
      count,
      mask,
      alpha_to_coverage_enabled,
    },
    count_invalid,
  ))
}

fn sampler_compare(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<wgpu::CompareFunction>, OpError> {
  match js::get(scope, object, "compare")? {
    Some(value) if !value.is_null() => Ok(Some(named_compare(scope, value)?)),
    _ => Ok(None),
  }
}

fn named_compare(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<wgpu::CompareFunction, OpError> {
  match yuzuko_core::to_string(scope, value)?.as_str() {
    "never" => Ok(wgpu::CompareFunction::Never),
    "less" => Ok(wgpu::CompareFunction::Less),
    "equal" => Ok(wgpu::CompareFunction::Equal),
    "less-equal" => Ok(wgpu::CompareFunction::LessEqual),
    "greater" => Ok(wgpu::CompareFunction::Greater),
    "not-equal" => Ok(wgpu::CompareFunction::NotEqual),
    "greater-equal" => Ok(wgpu::CompareFunction::GreaterEqual),
    "always" => Ok(wgpu::CompareFunction::Always),
    _ => Err(OpError::type_("The compare function is invalid")),
  }
}

fn compare_function(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  default: wgpu::CompareFunction,
) -> Result<wgpu::CompareFunction, OpError> {
  match js::get(scope, object, name)?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => Ok(default),
    Some("never") => Ok(wgpu::CompareFunction::Never),
    Some("less") => Ok(wgpu::CompareFunction::Less),
    Some("equal") => Ok(wgpu::CompareFunction::Equal),
    Some("less-equal") => Ok(wgpu::CompareFunction::LessEqual),
    Some("greater") => Ok(wgpu::CompareFunction::Greater),
    Some("not-equal") => Ok(wgpu::CompareFunction::NotEqual),
    Some("greater-equal") => Ok(wgpu::CompareFunction::GreaterEqual),
    Some("always") => Ok(wgpu::CompareFunction::Always),
    _ => Err(OpError::type_("The compare function is invalid")),
  }
}

fn stencil_face(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<wgpu::StencilFaceState, OpError> {
  let Some(value) = js::get(scope, object, name)? else {
    return Ok(wgpu::StencilFaceState::IGNORE);
  };
  if value.is_null_or_undefined() {
    return Ok(wgpu::StencilFaceState::IGNORE);
  }
  let face = js::object(scope, value)
    .ok_or_else(|| OpError::type_("A stencil face must be an object"))?;
  Ok(wgpu::StencilFaceState {
    compare: compare_function(
      scope,
      face,
      "compare",
      wgpu::CompareFunction::Always,
    )?,
    fail_op: stencil_op(scope, face, "failOp")?,
    depth_fail_op: stencil_op(scope, face, "depthFailOp")?,
    pass_op: stencil_op(scope, face, "passOp")?,
  })
}

fn stencil_op(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<wgpu::StencilOperation, OpError> {
  match js::get(scope, object, name)?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None | Some("keep") => Ok(wgpu::StencilOperation::Keep),
    Some("zero") => Ok(wgpu::StencilOperation::Zero),
    Some("replace") => Ok(wgpu::StencilOperation::Replace),
    Some("invert") => Ok(wgpu::StencilOperation::Invert),
    Some("increment-clamp") => Ok(wgpu::StencilOperation::IncrementClamp),
    Some("decrement-clamp") => Ok(wgpu::StencilOperation::DecrementClamp),
    Some("increment-wrap") => Ok(wgpu::StencilOperation::IncrementWrap),
    Some("decrement-wrap") => Ok(wgpu::StencilOperation::DecrementWrap),
    _ => Err(OpError::type_("The stencil operation is invalid")),
  }
}

/// `[EnforceRange] long` (`GPUDepthBias`).
fn field_i32(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<i32, OpError> {
  let Some(value) = js::get(scope, object, name)? else {
    return Ok(0);
  };
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_i32(number)
    .ok_or_else(|| OpError::type_("The provided value is out of range"))
}

/// WebIDL `float`. Absent is `0`.
fn field_f32_or_zero(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<f32, OpError> {
  let Some(value) = js::get(scope, object, name)? else {
    return Ok(0.0);
  };
  js::f32_value(scope, value)
}

fn present_object<'a>(
  scope: &mut v8::PinScope,
  entry: v8::Local<'a, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'a, v8::Object>>, OpError> {
  let Some(value) = js::get(scope, entry, name)? else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  js::object(scope, value)
    .map(Some)
    .ok_or_else(|| OpError::type_(format!("{name} must be an object")))
}

fn buffer_binding(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<wgpu::BindingType, OpError> {
  let ty = match js::get(scope, object, "type")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None | Some("uniform") => wgpu::BufferBindingType::Uniform,
    Some("storage") => wgpu::BufferBindingType::Storage { read_only: false },
    Some("read-only-storage") => {
      wgpu::BufferBindingType::Storage { read_only: true }
    }
    _ => return Err(OpError::type_("The buffer binding type is invalid")),
  };
  let has_dynamic_offset = js::get(scope, object, "hasDynamicOffset")?
    .is_some_and(|value| value.boolean_value(scope));
  // `0`, including `null` converted through `ToNumber`, means no minimum.
  let min_binding_size = js::field_u64(scope, object, "minBindingSize")?
    .and_then(std::num::NonZeroU64::new);
  Ok(wgpu::BindingType::Buffer {
    ty,
    has_dynamic_offset,
    min_binding_size,
  })
}

fn sampler_binding(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<wgpu::SamplerBindingType, OpError> {
  match js::get(scope, object, "type")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None | Some("filtering") => Ok(wgpu::SamplerBindingType::Filtering),
    Some("non-filtering") => Ok(wgpu::SamplerBindingType::NonFiltering),
    Some("comparison") => Ok(wgpu::SamplerBindingType::Comparison),
    _ => Err(OpError::type_("The sampler binding type is invalid")),
  }
}

fn texture_binding(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<wgpu::BindingType, OpError> {
  let sample_type = match js::get(scope, object, "sampleType")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None | Some("float") => wgpu::TextureSampleType::Float { filterable: true },
    Some("unfilterable-float") => {
      wgpu::TextureSampleType::Float { filterable: false }
    }
    Some("depth") => wgpu::TextureSampleType::Depth,
    Some("sint") => wgpu::TextureSampleType::Sint,
    Some("uint") => wgpu::TextureSampleType::Uint,
    _ => return Err(OpError::type_("The texture sample type is invalid")),
  };
  Ok(wgpu::BindingType::Texture {
    sample_type,
    view_dimension: view_dimension(scope, object)?,
    multisampled: js::get(scope, object, "multisampled")?
      .is_some_and(|value| value.boolean_value(scope)),
  })
}

fn storage_binding(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<wgpu::BindingType, OpError> {
  let access = js::get(scope, object, "access")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?;
  let access = match access.as_deref() {
    None | Some("write-only") => wgpu::StorageTextureAccess::WriteOnly,
    Some("read-only") => wgpu::StorageTextureAccess::ReadOnly,
    Some("read-write") => wgpu::StorageTextureAccess::ReadWrite,
    Some("atomic") => wgpu::StorageTextureAccess::Atomic,
    _ => {
      return Err(OpError::type_("The storage texture access is invalid"));
    }
  };
  let format = texture_format(&required_string(scope, object, "format")?)?;
  let format = require_texture_format(features, format)?;
  Ok(wgpu::BindingType::StorageTexture {
    access,
    format,
    view_dimension: view_dimension(scope, object)?,
  })
}

/// WebGPU sample counts are 1 and 4.
pub fn allowed_sample_count(count: u32) -> Result<u32, OpError> {
  if count == 1 || count == 4 {
    Ok(count)
  } else {
    Err(OpError::type_("The sample count is invalid"))
  }
}

fn view_dimension(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<wgpu::TextureViewDimension, OpError> {
  match js::get(scope, object, "viewDimension")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => Ok(wgpu::TextureViewDimension::D2),
    Some(name) => texture_view_dimension(name),
  }
}

fn texture_view_dimension(
  name: &str,
) -> Result<wgpu::TextureViewDimension, OpError> {
  match name {
    "1d" => Ok(wgpu::TextureViewDimension::D1),
    "2d" => Ok(wgpu::TextureViewDimension::D2),
    "2d-array" => Ok(wgpu::TextureViewDimension::D2Array),
    "cube" => Ok(wgpu::TextureViewDimension::Cube),
    "cube-array" => Ok(wgpu::TextureViewDimension::CubeArray),
    "3d" => Ok(wgpu::TextureViewDimension::D3),
    _ => Err(OpError::type_("The texture view dimension is invalid")),
  }
}

fn view_dimension_name(dimension: wgpu::TextureViewDimension) -> &'static str {
  match dimension {
    wgpu::TextureViewDimension::D1 => "1d",
    wgpu::TextureViewDimension::D2 => "2d",
    wgpu::TextureViewDimension::D2Array => "2d-array",
    wgpu::TextureViewDimension::Cube => "cube",
    wgpu::TextureViewDimension::CubeArray => "cube-array",
    wgpu::TextureViewDimension::D3 => "3d",
  }
}

fn texture_binding_view_dimension(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<wgpu::TextureViewDimension>, OpError> {
  match js::get(scope, object, "textureBindingViewDimension")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => Ok(None),
    Some(name) => Ok(Some(texture_view_dimension(name)?)),
  }
}

/// Host checks for a compatibility device without `core-features-and-limits`.
fn compat_texture_rejected(
  format: wgpu::TextureFormat,
  dimension: wgpu::TextureDimension,
  depth: u32,
  usage_bits: u32,
  view_formats: &[wgpu::TextureFormat],
  binding: Option<wgpu::TextureViewDimension>,
) -> bool {
  if format == wgpu::TextureFormat::Bgra8UnormSrgb {
    return true;
  }
  if view_formats.iter().any(|view| *view != format) {
    return true;
  }
  let storage = wgpu::TextureUsages::STORAGE_BINDING.bits();
  if usage_bits & storage != 0
    && matches!(
      format,
      wgpu::TextureFormat::Rg32Float
        | wgpu::TextureFormat::Rg32Sint
        | wgpu::TextureFormat::Rg32Uint
    )
  {
    return true;
  }
  let Some(binding) = binding else {
    return false;
  };
  binding == wgpu::TextureViewDimension::CubeArray
    || !view_dimension_compatible(dimension, binding)
    || (binding == wgpu::TextureViewDimension::D2 && depth != 1)
    || (binding == wgpu::TextureViewDimension::Cube && depth != 6)
}

pub(crate) fn texture_aspect(
  name: &str,
) -> Result<wgpu::TextureAspect, OpError> {
  match name {
    "all" => Ok(wgpu::TextureAspect::All),
    "depth-only" => Ok(wgpu::TextureAspect::DepthOnly),
    "stencil-only" => Ok(wgpu::TextureAspect::StencilOnly),
    _ => Err(OpError::type_("The texture aspect is invalid")),
  }
}

#[derive(Default)]
struct TextureViewParts {
  label: Option<String>,
  format: Option<wgpu::TextureFormat>,
  dimension: Option<wgpu::TextureViewDimension>,
  aspect: wgpu::TextureAspect,
  base_mip_level: u32,
  mip_level_count: Option<u32>,
  base_array_layer: u32,
  array_layer_count: Option<u32>,
  usage: Option<u32>,
}

/// WebIDL members of `GPUTextureViewDescriptor`, before the texture is used.
fn texture_view_parts(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<TextureViewParts, OpError> {
  let object = js::object(scope, value).ok_or_else(|| {
    OpError::type_("GPUTextureViewDescriptor must be an object")
  })?;
  if let Some(swizzle) = js::get(scope, object, "swizzle")?
    && !swizzle.is_null()
  {
    let text = yuzuko_core::to_string(scope, swizzle)?;
    if text != "rgba" {
      return Err(js::unsupported("GPUTextureViewDescriptor.swizzle"));
    }
  }
  let usage = js::field_u32(scope, object, "usage")?;
  let format = match js::get(scope, object, "format")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => None,
    Some(name) => Some(texture_format(name)?),
  };
  let dimension = match js::get(scope, object, "dimension")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => None,
    Some(name) => Some(texture_view_dimension(name)?),
  };
  let aspect = match js::get(scope, object, "aspect")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => wgpu::TextureAspect::All,
    Some(name) => texture_aspect(name)?,
  };
  Ok(TextureViewParts {
    label: optional_label(scope, object)?,
    format,
    dimension,
    aspect,
    base_mip_level: js::field_u32(scope, object, "baseMipLevel")?.unwrap_or(0),
    mip_level_count: js::field_u32(scope, object, "mipLevelCount")?,
    base_array_layer: js::field_u32(scope, object, "baseArrayLayer")?
      .unwrap_or(0),
    array_layer_count: js::field_u32(scope, object, "arrayLayerCount")?,
    usage,
  })
}

/// `usage` 0 and an omitted `usage` both inherit the texture usage.
/// A non-zero usage must be a subset. A transient texture allows only that
/// full usage. Render and storage bits must be legal for the view format.
fn view_usage_invalid(
  texture_usage: u32,
  view_usage: Option<u32>,
  format: wgpu::TextureFormat,
  features: wgpu::Features,
  tier1: bool,
) -> bool {
  let resolved = match view_usage {
    None | Some(0) => texture_usage,
    Some(bits) => bits,
  };
  let Some(usage) = wgpu::TextureUsages::from_bits(resolved) else {
    return true;
  };
  if resolved & !texture_usage != 0 {
    return true;
  }
  let transient = wgpu::TextureUsages::TRANSIENT_ATTACHMENT.bits();
  if texture_usage & transient != 0 && resolved != texture_usage {
    return true;
  }
  let allowed = webgpu_format_features(format, features, tier1).allowed_usages;
  if usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
    && !allowed.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
  {
    return true;
  }
  usage.contains(wgpu::TextureUsages::STORAGE_BINDING)
    && !allowed.contains(wgpu::TextureUsages::STORAGE_BINDING)
}

struct ResolvedView {
  dimension: wgpu::TextureViewDimension,
  base_mip: u32,
  mip_count: u32,
  base_layer: u32,
  layer_count: u32,
  invalid: bool,
}

/// Ranges follow the requested descriptor, including dimension, mips, and layers.
fn resolve_view(
  texture_dimension: wgpu::TextureDimension,
  width: u32,
  height: u32,
  depth: u32,
  mip_level_count: u32,
  parts: &TextureViewParts,
) -> ResolvedView {
  let dimension = parts
    .dimension
    .unwrap_or_else(|| default_view_dimension(texture_dimension, depth));
  let texture_layers = if texture_dimension == wgpu::TextureDimension::D2 {
    depth
  } else {
    1
  };
  let base_mip = parts.base_mip_level;
  let mip_count = parts
    .mip_level_count
    .unwrap_or(mip_level_count.saturating_sub(base_mip));
  let base_layer = parts.base_array_layer;
  let layer_count = parts.array_layer_count.unwrap_or(match dimension {
    wgpu::TextureViewDimension::D2Array
    | wgpu::TextureViewDimension::CubeArray => {
      texture_layers.saturating_sub(base_layer)
    }
    wgpu::TextureViewDimension::Cube => 6,
    _ => 1,
  });
  let compatible = view_dimension_compatible(texture_dimension, dimension);
  let mip_end = base_mip.checked_add(mip_count);
  let layer_end = base_layer.checked_add(layer_count);
  let range_ok = mip_count > 0
    && layer_count > 0
    && base_mip < mip_level_count
    && mip_end.is_some_and(|end| end <= mip_level_count)
    && base_layer < texture_layers
    && layer_end.is_some_and(|end| end <= texture_layers);
  let shape_ok = match dimension {
    wgpu::TextureViewDimension::D1
    | wgpu::TextureViewDimension::D2
    | wgpu::TextureViewDimension::D3 => layer_count == 1,
    wgpu::TextureViewDimension::D2Array => true,
    wgpu::TextureViewDimension::Cube => layer_count == 6 && width == height,
    wgpu::TextureViewDimension::CubeArray => {
      layer_count.is_multiple_of(6) && width == height
    }
  };
  ResolvedView {
    dimension,
    base_mip,
    mip_count,
    base_layer,
    layer_count,
    invalid: !compatible || !range_ok || !shape_ok,
  }
}

fn default_view_dimension(
  dimension: wgpu::TextureDimension,
  depth: u32,
) -> wgpu::TextureViewDimension {
  match dimension {
    wgpu::TextureDimension::D1 => wgpu::TextureViewDimension::D1,
    wgpu::TextureDimension::D2 => {
      if depth > 1 {
        wgpu::TextureViewDimension::D2Array
      } else {
        wgpu::TextureViewDimension::D2
      }
    }
    wgpu::TextureDimension::D3 => wgpu::TextureViewDimension::D3,
  }
}

fn view_dimension_compatible(
  texture: wgpu::TextureDimension,
  view: wgpu::TextureViewDimension,
) -> bool {
  match texture {
    wgpu::TextureDimension::D1 => view == wgpu::TextureViewDimension::D1,
    wgpu::TextureDimension::D2 => {
      matches!(
        view,
        wgpu::TextureViewDimension::D2
          | wgpu::TextureViewDimension::D2Array
          | wgpu::TextureViewDimension::Cube
          | wgpu::TextureViewDimension::CubeArray
      )
    }
    wgpu::TextureDimension::D3 => view == wgpu::TextureViewDimension::D3,
  }
}

/// The stand-in is 2D, one mip, and one layer.
fn view_fits_stand_in(view: &ResolvedView) -> bool {
  !view.invalid
    && matches!(
      view.dimension,
      wgpu::TextureViewDimension::D2 | wgpu::TextureViewDimension::D2Array
    )
    && view.base_mip == 0
    && view.mip_count == 1
    && view.base_layer == 0
    && view.layer_count == 1
}

fn view_format_list(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Vec<wgpu::TextureFormat>, OpError> {
  let Some(list) = js::get(scope, object, "viewFormats")? else {
    return Ok(Vec::new());
  };
  let array = v8::Local::<v8::Array>::try_from(list)
    .map_err(|_| OpError::type_("viewFormats must be an array"))?;
  let mut formats = Vec::with_capacity(array.length() as usize);
  for index in 0..array.length() {
    let item = js::read_index(scope, array, index)?;
    let name = yuzuko_core::to_string(scope, item)?;
    formats.push(require_texture_format(features, texture_format(&name)?)?);
  }
  Ok(formats)
}

fn explicit_layout(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<Option<GpuPipelineLayout>, OpError> {
  let Some(layout) = js::get(scope, descriptor, "layout")? else {
    return Ok(None);
  };
  if layout.is_null() || yuzuko_core::to_string(scope, layout)? == "auto" {
    return Ok(None);
  }
  host_pipeline_layout(scope, layout).map(Some)
}

struct TextureExtent {
  width: u32,
  height: u32,
  depth_or_array_layers: u32,
}

fn texture_extent(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<TextureExtent, OpError> {
  let size = js::get(scope, object, "size")?
    .ok_or_else(|| OpError::type_("GPUTextureDescriptor.size is required"))?;
  if let Ok(array) = v8::Local::<v8::Array>::try_from(size) {
    let width = js::index_u32(scope, array, 0)?;
    let height = if array.length() > 1 {
      js::index_u32(scope, array, 1)?
    } else {
      1
    };
    let depth = if array.length() > 2 {
      js::index_u32(scope, array, 2)?
    } else {
      1
    };
    return Ok(TextureExtent {
      width,
      height,
      depth_or_array_layers: depth,
    });
  }
  let object = js::object(scope, size)
    .ok_or_else(|| OpError::type_("GPUTextureDescriptor.size is invalid"))?;
  Ok(TextureExtent {
    width: js::required_u32(scope, object, "width")?,
    height: js::field_u32(scope, object, "height")?.unwrap_or(1),
    depth_or_array_layers: js::field_u32(scope, object, "depthOrArrayLayers")?
      .unwrap_or(1),
  })
}

fn texture_dimension_name(dimension: wgpu::TextureDimension) -> &'static str {
  match dimension {
    wgpu::TextureDimension::D1 => "1d",
    wgpu::TextureDimension::D2 => "2d",
    wgpu::TextureDimension::D3 => "3d",
  }
}

fn texture_dimension(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<wgpu::TextureDimension, OpError> {
  match js::get(scope, object, "dimension")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .as_deref()
  {
    None | Some("2d") => Ok(wgpu::TextureDimension::D2),
    Some("1d") => Ok(wgpu::TextureDimension::D1),
    Some("3d") => Ok(wgpu::TextureDimension::D3),
    _ => Err(OpError::type_("The texture dimension is invalid")),
  }
}

/// One message covers every spec-invalid descriptor. `TypeError` and
/// `depth32float-stencil8` are rejected before this runs.
/// Textures above this estimated size record an out-of-memory error.
const MAX_TEXTURE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

fn tier1_normalized(format: wgpu::TextureFormat) -> bool {
  matches!(
    format,
    wgpu::TextureFormat::R16Unorm
      | wgpu::TextureFormat::R16Snorm
      | wgpu::TextureFormat::Rg16Unorm
      | wgpu::TextureFormat::Rg16Snorm
      | wgpu::TextureFormat::Rgba16Unorm
      | wgpu::TextureFormat::Rgba16Snorm
  )
}

/// Render, multisample, and blend added by `texture-formats-tier1`.
fn tier1_render_format(format: wgpu::TextureFormat) -> bool {
  tier1_normalized(format)
    || matches!(
      format,
      wgpu::TextureFormat::R8Snorm
        | wgpu::TextureFormat::Rg8Snorm
        | wgpu::TextureFormat::Rgba8Snorm
        | wgpu::TextureFormat::Rg11b10Ufloat
    )
}

/// Resolve added by `texture-formats-tier1`.
fn tier1_resolve_format(format: wgpu::TextureFormat) -> bool {
  matches!(
    format,
    wgpu::TextureFormat::R8Snorm
      | wgpu::TextureFormat::Rg8Snorm
      | wgpu::TextureFormat::Rgba8Snorm
      | wgpu::TextureFormat::Rg11b10Ufloat
  )
}

/// Read-only and write-only storage added by `texture-formats-tier1`.
fn tier1_storage_format(format: wgpu::TextureFormat) -> bool {
  matches!(
    format,
    wgpu::TextureFormat::R8Unorm
      | wgpu::TextureFormat::R8Snorm
      | wgpu::TextureFormat::R8Uint
      | wgpu::TextureFormat::R8Sint
      | wgpu::TextureFormat::Rg8Unorm
      | wgpu::TextureFormat::Rg8Snorm
      | wgpu::TextureFormat::Rg8Uint
      | wgpu::TextureFormat::Rg8Sint
      | wgpu::TextureFormat::R16Uint
      | wgpu::TextureFormat::R16Sint
      | wgpu::TextureFormat::R16Float
      | wgpu::TextureFormat::Rg16Uint
      | wgpu::TextureFormat::Rg16Sint
      | wgpu::TextureFormat::Rg16Float
      | wgpu::TextureFormat::Rgb10a2Uint
      | wgpu::TextureFormat::Rgb10a2Unorm
      | wgpu::TextureFormat::Rg11b10Ufloat
  )
}

/// Color-renderable unorm and float formats `copyExternalImageToTexture`
/// accepts. Integer, snorm, compressed, and depth formats are rejected.
/// Tier-1 unorm and `rg11b10ufloat` follow the features the device lists.
pub(crate) fn external_image_copy_format(
  device_id: u64,
  features: wgpu::Features,
  format: wgpu::TextureFormat,
) -> bool {
  match format {
    wgpu::TextureFormat::R8Unorm
    | wgpu::TextureFormat::Rg8Unorm
    | wgpu::TextureFormat::Rgba8Unorm
    | wgpu::TextureFormat::Rgba8UnormSrgb
    | wgpu::TextureFormat::Bgra8Unorm
    | wgpu::TextureFormat::Bgra8UnormSrgb
    | wgpu::TextureFormat::R16Float
    | wgpu::TextureFormat::Rg16Float
    | wgpu::TextureFormat::Rgba16Float
    | wgpu::TextureFormat::R32Float
    | wgpu::TextureFormat::Rg32Float
    | wgpu::TextureFormat::Rgba32Float
    | wgpu::TextureFormat::Rgb10a2Unorm => true,
    wgpu::TextureFormat::R16Unorm
    | wgpu::TextureFormat::Rg16Unorm
    | wgpu::TextureFormat::Rgba16Unorm => tier1_enabled(device_id, features),
    wgpu::TextureFormat::Rg11b10Ufloat => feature_enabled(
      device_id,
      features,
      wgpu::Features::RG11B10UFLOAT_RENDERABLE,
      "rg11b10ufloat-renderable",
    ),
    _ => false,
  }
}

fn feature_enabled(
  device_id: u64,
  features: wgpu::Features,
  bit: wgpu::Features,
  name: &str,
) -> bool {
  if !features.contains(bit) {
    return false;
  }
  match crate::state::feature_names(device_id) {
    Ok(None) => true,
    Ok(Some(names)) => names.iter().any(|existing| existing == name),
    Err(_) => false,
  }
}

/// The JavaScript device lists `texture-formats-tier1`. A core device lists
/// every shared feature. A compatibility device lists only requested names.
fn tier1_enabled(device_id: u64, features: wgpu::Features) -> bool {
  if !features.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    || !features.contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
  {
    return false;
  }
  match crate::state::feature_names(device_id) {
    Ok(None) => true,
    Ok(Some(names)) => names.iter().any(|name| name == "texture-formats-tier1"),
    Err(_) => false,
  }
}

/// A color attachment format. Depth, stencil, and compressed formats are not.
pub(crate) fn is_color_render_attachment(
  device_id: u64,
  features: wgpu::Features,
  format: wgpu::TextureFormat,
) -> bool {
  if format.target_pixel_byte_cost().is_none() {
    return false;
  }
  let tier1 = tier1_enabled(device_id, features);
  webgpu_format_features(format, features, tier1)
    .allowed_usages
    .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
}

/// Usages WebGPU allows. wgpu's guaranteed table omits tier-1 render and
/// storage for several formats. `tier1` is the JavaScript device's feature.
fn webgpu_format_features(
  format: wgpu::TextureFormat,
  features: wgpu::Features,
  tier1: bool,
) -> wgpu::TextureFormatFeatures {
  let mut caps = format.guaranteed_format_features(features);
  if tier1 && tier1_render_format(format) {
    caps.allowed_usages |= wgpu::TextureUsages::RENDER_ATTACHMENT
      | wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
    caps.flags |= wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
      | wgpu::TextureFormatFeatureFlags::BLENDABLE;
  }
  if tier1 && tier1_resolve_format(format) {
    caps.flags |= wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE;
  }
  if tier1 && tier1_storage_format(format) {
    caps.allowed_usages |= wgpu::TextureUsages::STORAGE_BINDING;
    caps.flags |= wgpu::TextureFormatFeatureFlags::STORAGE_READ_ONLY
      | wgpu::TextureFormatFeatureFlags::STORAGE_WRITE_ONLY;
  }
  caps
}

fn estimated_texture_bytes(
  dimension: wgpu::TextureDimension,
  extent: &TextureExtent,
  format: wgpu::TextureFormat,
  mip_level_count: u32,
  sample_count: u32,
) -> u64 {
  let Some(block_bytes) = format.block_copy_size(None) else {
    return 0;
  };
  let (block_width, block_height) = format.block_dimensions();
  let mut width = extent.width.max(1);
  let mut height = extent.height.max(1);
  let mut depth = extent.depth_or_array_layers.max(1);
  let mut total = 0u64;
  for _ in 0..mip_level_count.max(1) {
    let blocks_wide = u64::from(width.div_ceil(block_width));
    let blocks_high = u64::from(height.div_ceil(block_height));
    total = total.saturating_add(
      blocks_wide
        .saturating_mul(blocks_high)
        .saturating_mul(u64::from(depth))
        .saturating_mul(u64::from(block_bytes))
        .saturating_mul(u64::from(sample_count.max(1))),
    );
    width = (width / 2).max(1);
    height = (height / 2).max(1);
    if dimension == wgpu::TextureDimension::D3 {
      depth = (depth / 2).max(1);
    }
  }
  total
}

fn texture_invalid(
  extent: &TextureExtent,
  dimension: wgpu::TextureDimension,
  format: wgpu::TextureFormat,
  usage_bits: u32,
  sample_count: u32,
  mip_level_count: u32,
  features: wgpu::Features,
  tier1: bool,
  limits: &wgpu::Limits,
) -> Option<&'static str> {
  let invalid = "The texture descriptor is invalid";
  let Some(usage) = wgpu::TextureUsages::from_bits(usage_bits) else {
    return Some(invalid);
  };
  if usage.is_empty()
    || extent.width == 0
    || extent.height == 0
    || extent.depth_or_array_layers == 0
    || mip_level_count == 0
    || !features.contains(format.required_features())
  {
    return Some(invalid);
  }
  if sample_count != 1 && sample_count != 4 {
    return Some(invalid);
  }
  if usage.contains(wgpu::TextureUsages::TRANSIENT_ATTACHMENT)
    && (dimension != wgpu::TextureDimension::D2
      || extent.depth_or_array_layers != 1
      || mip_level_count != 1)
  {
    return Some(invalid);
  }
  if dimension == wgpu::TextureDimension::D1
    && usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
  {
    return Some(invalid);
  }
  let caps = webgpu_format_features(format, features, tier1);
  if !caps.allowed_usages.contains(usage)
    || !caps.flags.sample_count_supported(sample_count)
    || (sample_count > 1
      && !usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT))
    || (sample_count > 1
      && usage.contains(wgpu::TextureUsages::STORAGE_BINDING))
  {
    return Some(invalid);
  }
  let width = extent.width;
  let height = extent.height;
  let depth = extent.depth_or_array_layers;
  match dimension {
    wgpu::TextureDimension::D1 => {
      if height != 1
        || depth != 1
        || sample_count != 1
        || mip_level_count != 1
        || format.is_compressed()
        || format.is_depth_stencil_format()
        || width > limits.max_texture_dimension_1d
      {
        return Some(invalid);
      }
    }
    wgpu::TextureDimension::D2 => {
      if width > limits.max_texture_dimension_2d
        || height > limits.max_texture_dimension_2d
        || depth > limits.max_texture_array_layers
        || (sample_count > 1 && (mip_level_count != 1 || depth != 1))
      {
        return Some(invalid);
      }
    }
    wgpu::TextureDimension::D3 => {
      if sample_count != 1
        || format.is_depth_stencil_format()
        || width > limits.max_texture_dimension_3d
        || height > limits.max_texture_dimension_3d
        || depth > limits.max_texture_dimension_3d
        || (format.is_compressed() && !sliced_3d(format, features))
      {
        return Some(invalid);
      }
    }
  }
  if format.is_compressed() {
    let (block_width, block_height) = format.block_dimensions();
    if !width.is_multiple_of(block_width)
      || !height.is_multiple_of(block_height)
    {
      return Some(invalid);
    }
  }
  let edge = match dimension {
    wgpu::TextureDimension::D1 => width,
    wgpu::TextureDimension::D2 => width.max(height),
    wgpu::TextureDimension::D3 => width.max(height).max(depth),
  };
  let max_mips = u32::BITS - edge.leading_zeros();
  if mip_level_count > max_mips {
    return Some(invalid);
  }
  None
}

fn sliced_3d(format: wgpu::TextureFormat, features: wgpu::Features) -> bool {
  if format.is_astc() {
    features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D)
  } else if format.is_bcn() {
    features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC_SLICED_3D)
  } else {
    false
  }
}

fn extended_format(name: &str) -> Option<wgpu::TextureFormat> {
  if let Some(format) = astc_format(name) {
    return Some(format);
  }
  Some(match name {
    "r8snorm" => wgpu::TextureFormat::R8Snorm,
    "rg8snorm" => wgpu::TextureFormat::Rg8Snorm,
    "rgba8snorm" => wgpu::TextureFormat::Rgba8Snorm,
    "rgb10a2uint" => wgpu::TextureFormat::Rgb10a2Uint,
    "rgb10a2unorm" => wgpu::TextureFormat::Rgb10a2Unorm,
    "rg11b10ufloat" => wgpu::TextureFormat::Rg11b10Ufloat,
    "rgb9e5ufloat" => wgpu::TextureFormat::Rgb9e5Ufloat,
    "r16unorm" => wgpu::TextureFormat::R16Unorm,
    "r16snorm" => wgpu::TextureFormat::R16Snorm,
    "rg16unorm" => wgpu::TextureFormat::Rg16Unorm,
    "rg16snorm" => wgpu::TextureFormat::Rg16Snorm,
    "rgba16unorm" => wgpu::TextureFormat::Rgba16Unorm,
    "rgba16snorm" => wgpu::TextureFormat::Rgba16Snorm,
    "bc1-rgba-unorm" => wgpu::TextureFormat::Bc1RgbaUnorm,
    "bc1-rgba-unorm-srgb" => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
    "bc2-rgba-unorm" => wgpu::TextureFormat::Bc2RgbaUnorm,
    "bc2-rgba-unorm-srgb" => wgpu::TextureFormat::Bc2RgbaUnormSrgb,
    "bc3-rgba-unorm" => wgpu::TextureFormat::Bc3RgbaUnorm,
    "bc3-rgba-unorm-srgb" => wgpu::TextureFormat::Bc3RgbaUnormSrgb,
    "bc4-r-unorm" => wgpu::TextureFormat::Bc4RUnorm,
    "bc4-r-snorm" => wgpu::TextureFormat::Bc4RSnorm,
    "bc5-rg-unorm" => wgpu::TextureFormat::Bc5RgUnorm,
    "bc5-rg-snorm" => wgpu::TextureFormat::Bc5RgSnorm,
    "bc6h-rgb-ufloat" => wgpu::TextureFormat::Bc6hRgbUfloat,
    "bc6h-rgb-float" => wgpu::TextureFormat::Bc6hRgbFloat,
    "bc7-rgba-unorm" => wgpu::TextureFormat::Bc7RgbaUnorm,
    "bc7-rgba-unorm-srgb" => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
    "etc2-rgb8unorm" => wgpu::TextureFormat::Etc2Rgb8Unorm,
    "etc2-rgb8unorm-srgb" => wgpu::TextureFormat::Etc2Rgb8UnormSrgb,
    "etc2-rgb8a1unorm" => wgpu::TextureFormat::Etc2Rgb8A1Unorm,
    "etc2-rgb8a1unorm-srgb" => wgpu::TextureFormat::Etc2Rgb8A1UnormSrgb,
    "etc2-rgba8unorm" => wgpu::TextureFormat::Etc2Rgba8Unorm,
    "etc2-rgba8unorm-srgb" => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
    "eac-r11unorm" => wgpu::TextureFormat::EacR11Unorm,
    "eac-r11snorm" => wgpu::TextureFormat::EacR11Snorm,
    "eac-rg11unorm" => wgpu::TextureFormat::EacRg11Unorm,
    "eac-rg11snorm" => wgpu::TextureFormat::EacRg11Snorm,
    _ => return None,
  })
}

fn astc_format(name: &str) -> Option<wgpu::TextureFormat> {
  let rest = name.strip_prefix("astc-")?;
  let (block, channel) = if let Some(block) = rest.strip_suffix("-unorm-srgb") {
    (block, wgpu::AstcChannel::UnormSrgb)
  } else {
    let block = rest.strip_suffix("-unorm")?;
    (block, wgpu::AstcChannel::Unorm)
  };
  let block = match block {
    "4x4" => wgpu::AstcBlock::B4x4,
    "5x4" => wgpu::AstcBlock::B5x4,
    "5x5" => wgpu::AstcBlock::B5x5,
    "6x5" => wgpu::AstcBlock::B6x5,
    "6x6" => wgpu::AstcBlock::B6x6,
    "8x5" => wgpu::AstcBlock::B8x5,
    "8x6" => wgpu::AstcBlock::B8x6,
    "8x8" => wgpu::AstcBlock::B8x8,
    "10x5" => wgpu::AstcBlock::B10x5,
    "10x6" => wgpu::AstcBlock::B10x6,
    "10x8" => wgpu::AstcBlock::B10x8,
    "10x10" => wgpu::AstcBlock::B10x10,
    "12x10" => wgpu::AstcBlock::B12x10,
    "12x12" => wgpu::AstcBlock::B12x12,
    _ => return None,
  };
  Some(wgpu::TextureFormat::Astc { block, channel })
}

fn extended_format_name(format: wgpu::TextureFormat) -> Option<&'static str> {
  if let wgpu::TextureFormat::Astc { block, channel } = format {
    return astc_format_name(block, channel);
  }
  Some(match format {
    wgpu::TextureFormat::R8Snorm => "r8snorm",
    wgpu::TextureFormat::Rg8Snorm => "rg8snorm",
    wgpu::TextureFormat::Rgba8Snorm => "rgba8snorm",
    wgpu::TextureFormat::Rgb10a2Uint => "rgb10a2uint",
    wgpu::TextureFormat::Rgb10a2Unorm => "rgb10a2unorm",
    wgpu::TextureFormat::Rg11b10Ufloat => "rg11b10ufloat",
    wgpu::TextureFormat::Rgb9e5Ufloat => "rgb9e5ufloat",
    wgpu::TextureFormat::R16Unorm => "r16unorm",
    wgpu::TextureFormat::R16Snorm => "r16snorm",
    wgpu::TextureFormat::Rg16Unorm => "rg16unorm",
    wgpu::TextureFormat::Rg16Snorm => "rg16snorm",
    wgpu::TextureFormat::Rgba16Unorm => "rgba16unorm",
    wgpu::TextureFormat::Rgba16Snorm => "rgba16snorm",
    wgpu::TextureFormat::Bc1RgbaUnorm => "bc1-rgba-unorm",
    wgpu::TextureFormat::Bc1RgbaUnormSrgb => "bc1-rgba-unorm-srgb",
    wgpu::TextureFormat::Bc2RgbaUnorm => "bc2-rgba-unorm",
    wgpu::TextureFormat::Bc2RgbaUnormSrgb => "bc2-rgba-unorm-srgb",
    wgpu::TextureFormat::Bc3RgbaUnorm => "bc3-rgba-unorm",
    wgpu::TextureFormat::Bc3RgbaUnormSrgb => "bc3-rgba-unorm-srgb",
    wgpu::TextureFormat::Bc4RUnorm => "bc4-r-unorm",
    wgpu::TextureFormat::Bc4RSnorm => "bc4-r-snorm",
    wgpu::TextureFormat::Bc5RgUnorm => "bc5-rg-unorm",
    wgpu::TextureFormat::Bc5RgSnorm => "bc5-rg-snorm",
    wgpu::TextureFormat::Bc6hRgbUfloat => "bc6h-rgb-ufloat",
    wgpu::TextureFormat::Bc6hRgbFloat => "bc6h-rgb-float",
    wgpu::TextureFormat::Bc7RgbaUnorm => "bc7-rgba-unorm",
    wgpu::TextureFormat::Bc7RgbaUnormSrgb => "bc7-rgba-unorm-srgb",
    wgpu::TextureFormat::Etc2Rgb8Unorm => "etc2-rgb8unorm",
    wgpu::TextureFormat::Etc2Rgb8UnormSrgb => "etc2-rgb8unorm-srgb",
    wgpu::TextureFormat::Etc2Rgb8A1Unorm => "etc2-rgb8a1unorm",
    wgpu::TextureFormat::Etc2Rgb8A1UnormSrgb => "etc2-rgb8a1unorm-srgb",
    wgpu::TextureFormat::Etc2Rgba8Unorm => "etc2-rgba8unorm",
    wgpu::TextureFormat::Etc2Rgba8UnormSrgb => "etc2-rgba8unorm-srgb",
    wgpu::TextureFormat::EacR11Unorm => "eac-r11unorm",
    wgpu::TextureFormat::EacR11Snorm => "eac-r11snorm",
    wgpu::TextureFormat::EacRg11Unorm => "eac-rg11unorm",
    wgpu::TextureFormat::EacRg11Snorm => "eac-rg11snorm",
    _ => return None,
  })
}

fn astc_format_name(
  block: wgpu::AstcBlock,
  channel: wgpu::AstcChannel,
) -> Option<&'static str> {
  use wgpu::AstcBlock::*;
  use wgpu::AstcChannel::*;
  Some(match (block, channel) {
    (B4x4, Unorm) => "astc-4x4-unorm",
    (B4x4, UnormSrgb) => "astc-4x4-unorm-srgb",
    (B5x4, Unorm) => "astc-5x4-unorm",
    (B5x4, UnormSrgb) => "astc-5x4-unorm-srgb",
    (B5x5, Unorm) => "astc-5x5-unorm",
    (B5x5, UnormSrgb) => "astc-5x5-unorm-srgb",
    (B6x5, Unorm) => "astc-6x5-unorm",
    (B6x5, UnormSrgb) => "astc-6x5-unorm-srgb",
    (B6x6, Unorm) => "astc-6x6-unorm",
    (B6x6, UnormSrgb) => "astc-6x6-unorm-srgb",
    (B8x5, Unorm) => "astc-8x5-unorm",
    (B8x5, UnormSrgb) => "astc-8x5-unorm-srgb",
    (B8x6, Unorm) => "astc-8x6-unorm",
    (B8x6, UnormSrgb) => "astc-8x6-unorm-srgb",
    (B8x8, Unorm) => "astc-8x8-unorm",
    (B8x8, UnormSrgb) => "astc-8x8-unorm-srgb",
    (B10x5, Unorm) => "astc-10x5-unorm",
    (B10x5, UnormSrgb) => "astc-10x5-unorm-srgb",
    (B10x6, Unorm) => "astc-10x6-unorm",
    (B10x6, UnormSrgb) => "astc-10x6-unorm-srgb",
    (B10x8, Unorm) => "astc-10x8-unorm",
    (B10x8, UnormSrgb) => "astc-10x8-unorm-srgb",
    (B10x10, Unorm) => "astc-10x10-unorm",
    (B10x10, UnormSrgb) => "astc-10x10-unorm-srgb",
    (B12x10, Unorm) => "astc-12x10-unorm",
    (B12x10, UnormSrgb) => "astc-12x10-unorm-srgb",
    (B12x12, Unorm) => "astc-12x12-unorm",
    (B12x12, UnormSrgb) => "astc-12x12-unorm-srgb",
    (_, Hdr) => return None,
  })
}

pub fn texture_format(name: &str) -> Result<wgpu::TextureFormat, OpError> {
  if let Some(format) = extended_format(name) {
    return Ok(format);
  }
  match name {
    "bgra8unorm" => Ok(wgpu::TextureFormat::Bgra8Unorm),
    "rgba8unorm" => Ok(wgpu::TextureFormat::Rgba8Unorm),
    "bgra8unorm-srgb" => Ok(wgpu::TextureFormat::Bgra8UnormSrgb),
    "rgba8unorm-srgb" => Ok(wgpu::TextureFormat::Rgba8UnormSrgb),
    "r8unorm" => Ok(wgpu::TextureFormat::R8Unorm),
    "rg8unorm" => Ok(wgpu::TextureFormat::Rg8Unorm),
    "rgba16float" => Ok(wgpu::TextureFormat::Rgba16Float),
    "r16float" => Ok(wgpu::TextureFormat::R16Float),
    "rg16float" => Ok(wgpu::TextureFormat::Rg16Float),
    "r32float" => Ok(wgpu::TextureFormat::R32Float),
    "rg32float" => Ok(wgpu::TextureFormat::Rg32Float),
    "rgba32float" => Ok(wgpu::TextureFormat::Rgba32Float),
    "r8uint" => Ok(wgpu::TextureFormat::R8Uint),
    "r8sint" => Ok(wgpu::TextureFormat::R8Sint),
    "r16uint" => Ok(wgpu::TextureFormat::R16Uint),
    "r16sint" => Ok(wgpu::TextureFormat::R16Sint),
    "r32uint" => Ok(wgpu::TextureFormat::R32Uint),
    "r32sint" => Ok(wgpu::TextureFormat::R32Sint),
    "rg8uint" => Ok(wgpu::TextureFormat::Rg8Uint),
    "rg8sint" => Ok(wgpu::TextureFormat::Rg8Sint),
    "rg16uint" => Ok(wgpu::TextureFormat::Rg16Uint),
    "rg16sint" => Ok(wgpu::TextureFormat::Rg16Sint),
    "rg32uint" => Ok(wgpu::TextureFormat::Rg32Uint),
    "rg32sint" => Ok(wgpu::TextureFormat::Rg32Sint),
    "rgba8uint" => Ok(wgpu::TextureFormat::Rgba8Uint),
    "rgba8sint" => Ok(wgpu::TextureFormat::Rgba8Sint),
    "rgba16uint" => Ok(wgpu::TextureFormat::Rgba16Uint),
    "rgba16sint" => Ok(wgpu::TextureFormat::Rgba16Sint),
    "rgba32uint" => Ok(wgpu::TextureFormat::Rgba32Uint),
    "rgba32sint" => Ok(wgpu::TextureFormat::Rgba32Sint),
    "depth16unorm" => Ok(wgpu::TextureFormat::Depth16Unorm),
    "depth24plus" => Ok(wgpu::TextureFormat::Depth24Plus),
    "depth24plus-stencil8" => Ok(wgpu::TextureFormat::Depth24PlusStencil8),
    "depth32float" => Ok(wgpu::TextureFormat::Depth32Float),
    "depth32float-stencil8" => Ok(wgpu::TextureFormat::Depth32FloatStencil8),
    "stencil8" => Ok(wgpu::TextureFormat::Stencil8),
    _ => Err(OpError::type_("The texture format is invalid")),
  }
}

/// `depth32float-stencil8` is a real format only when the device enabled it.
pub fn require_texture_format(
  features: wgpu::Features,
  format: wgpu::TextureFormat,
) -> Result<wgpu::TextureFormat, OpError> {
  if format == wgpu::TextureFormat::Depth32FloatStencil8
    && !features.contains(wgpu::Features::DEPTH32FLOAT_STENCIL8)
  {
    return Err(js::unsupported("depth32float-stencil8"));
  }
  Ok(format)
}

pub(crate) fn format_name(format: wgpu::TextureFormat) -> &'static str {
  if let Some(name) = extended_format_name(format) {
    return name;
  }
  match format {
    wgpu::TextureFormat::Bgra8Unorm => "bgra8unorm",
    wgpu::TextureFormat::Rgba8Unorm => "rgba8unorm",
    wgpu::TextureFormat::Bgra8UnormSrgb => "bgra8unorm-srgb",
    wgpu::TextureFormat::Rgba8UnormSrgb => "rgba8unorm-srgb",
    wgpu::TextureFormat::R8Unorm => "r8unorm",
    wgpu::TextureFormat::Rg8Unorm => "rg8unorm",
    wgpu::TextureFormat::Rgba16Float => "rgba16float",
    wgpu::TextureFormat::R16Float => "r16float",
    wgpu::TextureFormat::Rg16Float => "rg16float",
    wgpu::TextureFormat::R32Float => "r32float",
    wgpu::TextureFormat::Rg32Float => "rg32float",
    wgpu::TextureFormat::Rgba32Float => "rgba32float",
    wgpu::TextureFormat::R8Uint => "r8uint",
    wgpu::TextureFormat::R8Sint => "r8sint",
    wgpu::TextureFormat::R16Uint => "r16uint",
    wgpu::TextureFormat::R16Sint => "r16sint",
    wgpu::TextureFormat::R32Uint => "r32uint",
    wgpu::TextureFormat::R32Sint => "r32sint",
    wgpu::TextureFormat::Rg8Uint => "rg8uint",
    wgpu::TextureFormat::Rg8Sint => "rg8sint",
    wgpu::TextureFormat::Rg16Uint => "rg16uint",
    wgpu::TextureFormat::Rg16Sint => "rg16sint",
    wgpu::TextureFormat::Rg32Uint => "rg32uint",
    wgpu::TextureFormat::Rg32Sint => "rg32sint",
    wgpu::TextureFormat::Rgba8Uint => "rgba8uint",
    wgpu::TextureFormat::Rgba8Sint => "rgba8sint",
    wgpu::TextureFormat::Rgba16Uint => "rgba16uint",
    wgpu::TextureFormat::Rgba16Sint => "rgba16sint",
    wgpu::TextureFormat::Rgba32Uint => "rgba32uint",
    wgpu::TextureFormat::Rgba32Sint => "rgba32sint",
    wgpu::TextureFormat::Depth16Unorm => "depth16unorm",
    wgpu::TextureFormat::Depth24Plus => "depth24plus",
    wgpu::TextureFormat::Depth24PlusStencil8 => "depth24plus-stencil8",
    wgpu::TextureFormat::Depth32Float => "depth32float",
    wgpu::TextureFormat::Depth32FloatStencil8 => "depth32float-stencil8",
    wgpu::TextureFormat::Stencil8 => "stencil8",
    _ => "rgba8unorm",
  }
}

fn vertex_format(name: &str) -> Result<wgpu::VertexFormat, OpError> {
  match name {
    "uint8" => Ok(wgpu::VertexFormat::Uint8),
    "uint8x2" => Ok(wgpu::VertexFormat::Uint8x2),
    "uint8x4" => Ok(wgpu::VertexFormat::Uint8x4),
    "sint8" => Ok(wgpu::VertexFormat::Sint8),
    "sint8x2" => Ok(wgpu::VertexFormat::Sint8x2),
    "sint8x4" => Ok(wgpu::VertexFormat::Sint8x4),
    "unorm8" => Ok(wgpu::VertexFormat::Unorm8),
    "unorm8x2" => Ok(wgpu::VertexFormat::Unorm8x2),
    "unorm8x4" => Ok(wgpu::VertexFormat::Unorm8x4),
    "snorm8" => Ok(wgpu::VertexFormat::Snorm8),
    "snorm8x2" => Ok(wgpu::VertexFormat::Snorm8x2),
    "snorm8x4" => Ok(wgpu::VertexFormat::Snorm8x4),
    "uint16" => Ok(wgpu::VertexFormat::Uint16),
    "uint16x2" => Ok(wgpu::VertexFormat::Uint16x2),
    "uint16x4" => Ok(wgpu::VertexFormat::Uint16x4),
    "sint16" => Ok(wgpu::VertexFormat::Sint16),
    "sint16x2" => Ok(wgpu::VertexFormat::Sint16x2),
    "sint16x4" => Ok(wgpu::VertexFormat::Sint16x4),
    "unorm16" => Ok(wgpu::VertexFormat::Unorm16),
    "unorm16x2" => Ok(wgpu::VertexFormat::Unorm16x2),
    "unorm16x4" => Ok(wgpu::VertexFormat::Unorm16x4),
    "snorm16" => Ok(wgpu::VertexFormat::Snorm16),
    "snorm16x2" => Ok(wgpu::VertexFormat::Snorm16x2),
    "snorm16x4" => Ok(wgpu::VertexFormat::Snorm16x4),
    "float16" => Ok(wgpu::VertexFormat::Float16),
    "float16x2" => Ok(wgpu::VertexFormat::Float16x2),
    "float16x4" => Ok(wgpu::VertexFormat::Float16x4),
    "float32" => Ok(wgpu::VertexFormat::Float32),
    "float32x2" => Ok(wgpu::VertexFormat::Float32x2),
    "float32x3" => Ok(wgpu::VertexFormat::Float32x3),
    "float32x4" => Ok(wgpu::VertexFormat::Float32x4),
    "uint32" => Ok(wgpu::VertexFormat::Uint32),
    "uint32x2" => Ok(wgpu::VertexFormat::Uint32x2),
    "uint32x3" => Ok(wgpu::VertexFormat::Uint32x3),
    "uint32x4" => Ok(wgpu::VertexFormat::Uint32x4),
    "sint32" => Ok(wgpu::VertexFormat::Sint32),
    "sint32x2" => Ok(wgpu::VertexFormat::Sint32x2),
    "sint32x3" => Ok(wgpu::VertexFormat::Sint32x3),
    "sint32x4" => Ok(wgpu::VertexFormat::Sint32x4),
    "unorm10-10-10-2" => Ok(wgpu::VertexFormat::Unorm10_10_10_2),
    "unorm8x4-bgra" => Ok(wgpu::VertexFormat::Unorm8x4Bgra),
    // wgpu 30 has no packed signed 10-10-10-2 vertex format.
    "snorm10-10-10-2" => Err(js::unsupported("snorm10-10-10-2")),
    _ => Err(OpError::type_("The vertex format is invalid")),
  }
}

fn filter_of(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
  name: &str,
) -> Result<wgpu::FilterMode, OpError> {
  match sampler_string(scope, object, name)?.as_deref() {
    None | Some("nearest") => Ok(wgpu::FilterMode::Nearest),
    Some("linear") => Ok(wgpu::FilterMode::Linear),
    _ => Err(OpError::type_("The sampler filter is invalid")),
  }
}

fn mipmap_filter_of(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
) -> Result<wgpu::MipmapFilterMode, OpError> {
  match sampler_string(scope, object, "mipmapFilter")?.as_deref() {
    None | Some("nearest") => Ok(wgpu::MipmapFilterMode::Nearest),
    Some("linear") => Ok(wgpu::MipmapFilterMode::Linear),
    _ => Err(OpError::type_("The sampler filter is invalid")),
  }
}

fn address_mode_of(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
  name: &str,
) -> Result<wgpu::AddressMode, OpError> {
  match sampler_string(scope, object, name)?.as_deref() {
    None | Some("clamp-to-edge") => Ok(wgpu::AddressMode::ClampToEdge),
    Some("repeat") => Ok(wgpu::AddressMode::Repeat),
    Some("mirror-repeat") => Ok(wgpu::AddressMode::MirrorRepeat),
    _ => Err(OpError::type_("The address mode is invalid")),
  }
}

fn lod_clamp_of(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
  name: &str,
  default: f32,
) -> Result<f32, OpError> {
  let Some(object) = object else {
    return Ok(default);
  };
  Ok(js::field_f32(scope, object, name)?.unwrap_or(default))
}

fn anisotropy_of(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
) -> Result<u16, OpError> {
  let Some(object) = object else {
    return Ok(1);
  };
  let Some(value) = js::get(scope, object, "maxAnisotropy")? else {
    return Ok(1);
  };
  js::clamp_u16(scope, value)
}

fn sampler_string(
  scope: &mut v8::PinScope,
  object: Option<v8::Local<v8::Object>>,
  name: &str,
) -> Result<Option<String>, OpError> {
  let Some(object) = object else {
    return Ok(None);
  };
  js::get(scope, object, name)?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()
}

/// `mappedAtCreation` builds an `ArrayBuffer` for the mapping. Above 4 GiB
/// that allocation cannot be created.
const MAX_MAPPED_CREATION_BYTES: u64 = 4 * 1024 * 1024 * 1024;

const MAP_READ_BIT: u32 = 0x0001;
const MAP_WRITE_BIT: u32 = 0x0002;
const COPY_SRC_BIT: u32 = 0x0004;
const COPY_DST_BIT: u32 = 0x0008;
const BUFFER_USAGE_MASK: u32 = 0x03FF;

fn buffer_usage_mismatch(usage: u32) -> bool {
  let read = (usage & MAP_READ_BIT) != 0
    && (usage & !(MAP_READ_BIT | COPY_DST_BIT)) != 0;
  let write = (usage & MAP_WRITE_BIT) != 0
    && (usage & !(MAP_WRITE_BIT | COPY_SRC_BIT)) != 0;
  read || write
}

/// Bytes of a `mappedAtCreation` buffer. Size 0 is mapped and is not sliced.
/// An error buffer that wgpu did not map still exposes a zeroed range.
fn mapped_creation_bytes(buffer: &wgpu::Buffer, size: u64) -> (Vec<u8>, bool) {
  if size == 0 {
    return (Vec::new(), true);
  }
  match buffer.slice(0..size).get_mapped_range() {
    Ok(view) => (view.to_vec(), true),
    Err(_) => {
      buffer.unmap();
      let len = usize::try_from(size).unwrap_or(0);
      (vec![0; len], false)
    }
  }
}

fn checked_map_size(
  buffer_size: u64,
  offset: u64,
  size: Option<u64>,
) -> Result<u64, &'static str> {
  if !offset.is_multiple_of(8) || offset > buffer_size {
    return Err("The map offset must be a multiple of 8 inside the buffer");
  }
  let size = size.unwrap_or(buffer_size - offset);
  let Some(end) = offset.checked_add(size) else {
    return Err("The map size must be a multiple of 4 inside the buffer");
  };
  if !size.is_multiple_of(4) || end > buffer_size {
    return Err("The map size must be a multiple of 4 inside the buffer");
  }
  Ok(size)
}

/// `offset` is from the start of the buffer. An omitted size is the rest of
/// the buffer, and the range must lie inside the mapping.
fn mapped_subrange(
  buffer_size: u64,
  map_offset: u64,
  map_size: u64,
  offset: u64,
  size: Option<u64>,
) -> Result<u64, &'static str> {
  if !offset.is_multiple_of(8) {
    return Err("The mapped range offset must be a multiple of 8");
  }
  if offset > buffer_size {
    return Err("The mapped range is outside the mapping");
  }
  let size = size.unwrap_or(buffer_size - offset);
  if !size.is_multiple_of(4) {
    return Err("The mapped range is outside the mapping");
  }
  let Some(end) = offset.checked_add(size) else {
    return Err("The mapped range is outside the mapping");
  };
  let map_end = map_offset + map_size;
  if offset < map_offset || end > map_end {
    return Err("The mapped range is outside the mapping");
  }
  Ok(size)
}

fn absorb_views(scope: &mut v8::PinScope, mapped: &mut Mapped) {
  for view in &mapped.views {
    let local = v8::Local::new(scope, &view.buffer);
    if local.was_detached() {
      continue;
    }
    let length = local.byte_length();
    let Some(start) = view.offset.checked_sub(mapped.offset) else {
      continue;
    };
    let start = start as usize;
    let end = start.saturating_add(length);
    if length != view.size as usize || end > mapped.bytes.len() {
      continue;
    }
    let Some(data) = local.data() else {
      continue;
    };
    unsafe {
      std::ptr::copy_nonoverlapping(
        data.as_ptr().cast::<u8>(),
        mapped.bytes[start..end].as_mut_ptr(),
        length,
      );
    }
  }
}

fn detach_views(scope: &mut v8::PinScope, mapped: &Mapped) {
  for view in &mapped.views {
    let local = v8::Local::new(scope, &view.buffer);
    if !local.was_detached() {
      let key = v8::Local::new(scope, &view.key);
      let _ = local.detach(Some(key));
    }
  }
  forget_mappings(scope, mapped);
}

struct LiveMapping {
  device_id: u64,
  owner: u64,
  buffer: v8::Global<v8::ArrayBuffer>,
  key: v8::Global<v8::Value>,
}

thread_local! {
  static LIVE_MAPPINGS: RefCell<Vec<LiveMapping>> =
    const { RefCell::new(Vec::new()) };
}

fn track_mapping(
  scope: &mut v8::PinScope,
  device_id: u64,
  owner: u64,
  buffer: v8::Local<v8::ArrayBuffer>,
  key: v8::Local<v8::Value>,
) {
  LIVE_MAPPINGS.with(|list| {
    list.borrow_mut().push(LiveMapping {
      device_id,
      owner,
      buffer: v8::Global::new(scope, buffer),
      key: v8::Global::new(scope, key),
    });
  });
}

fn forget_mappings(scope: &mut v8::PinScope, mapped: &Mapped) {
  LIVE_MAPPINGS.with(|list| {
    list.borrow_mut().retain(|entry| {
      let local = v8::Local::new(scope, &entry.buffer);
      !mapped.views.iter().any(|view| {
        let view_buffer = v8::Local::new(scope, &view.buffer);
        local.strict_equals(view_buffer.into())
      })
    });
  });
}

fn forget_owner_mappings(owner: u64) {
  let removed = LIVE_MAPPINGS.with(|list| {
    let Ok(mut list) = list.try_borrow_mut() else {
      return Vec::new();
    };
    let (removed, kept) =
      list.drain(..).partition(|entry| entry.owner == owner);
    *list = kept;
    removed
  });
  drop(removed);
}

pub(crate) fn mapping_blocks_transfer(
  scope: &mut v8::PinScope,
  buffer: v8::Local<v8::ArrayBuffer>,
) -> bool {
  LIVE_MAPPINGS.with(|list| {
    list.borrow().iter().any(|entry| {
      let local = v8::Local::new(scope, &entry.buffer);
      local.strict_equals(buffer.into()) && !local.was_detached()
    })
  })
}

pub(crate) fn detach_device_mappings(scope: &mut v8::PinScope, device_id: u64) {
  let entries = LIVE_MAPPINGS.with(|list| {
    let mut list = list.borrow_mut();
    let mut kept = Vec::new();
    let mut taken = Vec::new();
    for entry in list.drain(..) {
      if entry.device_id == device_id {
        taken.push(entry);
      } else {
        kept.push(entry);
      }
    }
    *list = kept;
    taken
  });
  for entry in entries {
    let buffer = v8::Local::new(scope, &entry.buffer);
    if !buffer.was_detached() {
      let key = v8::Local::new(scope, &entry.key);
      let _ = buffer.detach(Some(key));
    }
  }
}

pub(crate) fn optional_label(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<String>, OpError> {
  js::get(scope, object, "label")?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()
}

fn required_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<String, OpError> {
  js::get(scope, object, name)?
    .map(|value| yuzuko_core::to_string(scope, value))
    .transpose()?
    .ok_or_else(|| OpError::type_(format!("{name} is required")))
}

fn check_compilation_hints(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<(), OpError> {
  let Some(value) = js::try_get(scope, object, "compilationHints")? else {
    return Ok(());
  };
  let value = v8::Local::new(scope, value);
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_("compilationHints must be an array"))?;
  for index in 0..array.length() {
    let item = js::read_index(scope, array, index)?;
    let hint = js::object(scope, item)
      .ok_or_else(|| OpError::type_("A compilation hint must be an object"))?;
    let entry = js::try_get(scope, hint, "entryPoint")?.ok_or_else(|| {
      OpError::type_("A compilation hint entryPoint is required")
    })?;
    let entry = v8::Local::new(scope, entry);
    let _entry = yuzuko_core::to_string(scope, entry)?;
    let Some(layout) = js::try_get(scope, hint, "layout")? else {
      continue;
    };
    let layout = v8::Local::new(scope, layout);
    if layout.is_null() {
      return Err(OpError::type_("A compilation hint layout is invalid"));
    }
    if layout.is_string() {
      if yuzuko_core::to_string(scope, layout)? != "auto" {
        return Err(OpError::type_("A compilation hint layout is invalid"));
      }
    } else if host_pipeline_layout(scope, layout).is_err() {
      return Err(OpError::type_("A compilation hint layout is invalid"));
    }
  }
  Ok(())
}

/// Enumerable own string keys. A value is a finite WebIDL double.
fn pipeline_constants(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<(String, f64)>, OpError> {
  let Some(value) = js::try_get(scope, object, "constants")? else {
    return Ok(Vec::new());
  };
  let value = v8::Local::new(scope, value);
  if value.is_null() || !value.is_object() {
    return Err(OpError::type_("Pipeline constants must be an object"));
  }
  let record = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("Pipeline constants must be an object"))?;
  let args = v8::GetPropertyNamesArgsBuilder::new()
    .property_filter(
      v8::PropertyFilter::ONLY_ENUMERABLE | v8::PropertyFilter::SKIP_SYMBOLS,
    )
    .key_conversion(v8::KeyConversionMode::ConvertToString)
    .build();
  let names = {
    v8::tc_scope!(let tc, scope);
    match record.get_own_property_names(tc, args) {
      Some(names) => Ok(v8::Global::new(tc, names)),
      None => Err(match tc.exception() {
        Some(thrown) => OpError::thrown(tc, thrown),
        None => OpError::type_("Pipeline constants must be an object"),
      }),
    }
  }?;
  let names = v8::Local::new(scope, names);
  let mut constants = Vec::new();
  for index in 0..names.length() {
    let key = js::read_index(scope, names, index)?;
    let name = yuzuko_core::to_string(scope, key)?;
    let number = {
      v8::tc_scope!(let tc, scope);
      let value = match record.get(tc, key) {
        Some(value) => value,
        None => {
          return Err(match tc.exception() {
            Some(thrown) => OpError::thrown(tc, thrown),
            None => OpError::type_("Pipeline constants must be an object"),
          });
        }
      };
      match value.number_value(tc) {
        Some(number) if number.is_finite() => number,
        Some(_) => {
          return Err(OpError::type_("The provided value is not finite"));
        }
        None => {
          return Err(match tc.exception() {
            Some(thrown) => OpError::thrown(tc, thrown),
            None => OpError::type_("The provided value is not a number"),
          });
        }
      }
    };
    constants.push((name, number));
  }
  Ok(constants)
}

fn constant_pairs(constants: &[(String, f64)]) -> Vec<(&str, f64)> {
  constants
    .iter()
    .map(|(name, value)| (name.as_str(), *value))
    .collect()
}

fn array_of<'a>(
  scope: &mut v8::PinScope,
  object: v8::Local<'a, v8::Object>,
  name: &str,
) -> Result<Vec<v8::Local<'a, v8::Value>>, OpError> {
  let Some(value) = js::get(scope, object, name)? else {
    return Ok(Vec::new());
  };
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_(format!("{name} must be an array")))?;
  let mut values = Vec::new();
  for index in 0..array.length() {
    let item = js::read_index(scope, array, index)?;
    let item: v8::Local<'a, v8::Value> = unsafe {
      std::mem::transmute::<v8::Local<'_, v8::Value>, v8::Local<'a, v8::Value>>(
        item,
      )
    };
    values.push(item);
  }
  Ok(values)
}

fn layout_list(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<Option<GpuBindGroupLayout>>, OpError> {
  let mut layouts = Vec::new();
  for value in array_of(scope, object, "bindGroupLayouts")? {
    if value.is_null_or_undefined() {
      layouts.push(None);
    } else {
      layouts.push(Some(host_layout(scope, value)?));
    }
  }
  Ok(layouts)
}

fn placeholder_texture(lost: &AtomicBool) -> Result<wgpu::Texture, OpError> {
  let handle = device_of(lost)?;
  Ok(handle.device.create_texture(&wgpu::TextureDescriptor {
    label: None,
    size: wgpu::Extent3d {
      width: 1,
      height: 1,
      depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format: wgpu::TextureFormat::Rgba8Unorm,
    usage: wgpu::TextureUsages::TEXTURE_BINDING,
    view_formats: &[],
  }))
}

fn shader_of(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<GpuShaderModule, OpError> {
  let value = js::get(scope, object, "module")?
    .ok_or_else(|| OpError::type_("A shader module is required"))?;
  host_shader(scope, value)
}

pub fn host_buffer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuBuffer> {
  host_of(scope, value)
}

pub fn host_texture<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuTexture> {
  host_of(scope, value)
}

fn host_view<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuTextureView> {
  host_of(scope, value)
}

fn host_sampler<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuSampler> {
  host_of(scope, value)
}

fn host_external<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuExternalTexture> {
  host_of(scope, value)
}

fn host_of<'s, T: 'static>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s T> {
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let host = unsafe { yuzuko_core::op::host_ref::<T>(scope, object) }?;
  let ptr = host.get() as *const T;
  // `value` stays in this handle scope, so the wrapper outlives `HostRef`.
  let _host = host;
  Some(unsafe { &*ptr })
}

fn host_shader(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<GpuShaderModule, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
    OpError::type_("The provided value is not a GPUShaderModule")
  })?;
  let host =
    unsafe { yuzuko_core::op::host_ref::<GpuShaderModule>(scope, object) }
      .ok_or_else(|| {
        OpError::type_("The provided value is not a GPUShaderModule")
      })?;
  Ok(GpuShaderModule {
    module: host.get().module().clone(),
    device_id: host.get().device_id,
    source: Arc::clone(&host.get().source),
    label: ObjectLabel::new(None),
  })
}

fn host_layout(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<GpuBindGroupLayout, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
    OpError::type_("The provided value is not a GPUBindGroupLayout")
  })?;
  let host =
    unsafe { yuzuko_core::op::host_ref::<GpuBindGroupLayout>(scope, object) }
      .ok_or_else(|| {
      OpError::type_("The provided value is not a GPUBindGroupLayout")
    })?;
  Ok(GpuBindGroupLayout {
    layout: host.get().layout().clone(),
    device_id: host.get().device_id,
    texture_bindings: host.get().texture_bindings.clone(),
    sample_facts: host.get().sample_facts.clone(),
    sampled_stages: host.get().sampled_stages,
    uniform_stages: host.get().uniform_stages,
    label: ObjectLabel::new(None),
  })
}

fn host_pipeline_layout(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<GpuPipelineLayout, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
    OpError::type_("The provided value is not a GPUPipelineLayout")
  })?;
  let host =
    unsafe { yuzuko_core::op::host_ref::<GpuPipelineLayout>(scope, object) }
      .ok_or_else(|| {
        OpError::type_("The provided value is not a GPUPipelineLayout")
      })?;
  Ok(GpuPipelineLayout {
    layout: host.get().layout().clone(),
    device_id: host.get().device_id,
    immediate_size: host.get().immediate_size,
    groups: host.get().groups.clone(),
    label: ObjectLabel::new(None),
  })
}

pub fn host_bind_group<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuBindGroup> {
  host_of(scope, value)
}

pub fn host_pipeline<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuRenderPipeline> {
  host_of(scope, value)
}

pub fn host_compute_pipeline<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuComputePipeline> {
  host_of(scope, value)
}

pub fn host_query_set<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuQuerySet> {
  host_of(scope, value)
}

pub struct AttachmentView {
  pub view: wgpu::TextureView,
  pub format: wgpu::TextureFormat,
  pub destroyed: Arc<AtomicBool>,
  pub device_id: u64,
  pub usage: u32,
  /// `createView` recorded a validation error, or the texture is invalid.
  pub invalid: bool,
}

pub fn attachment_view(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<AttachmentView, OpError> {
  if let Some(view) = host_view(scope, value) {
    return Ok(AttachmentView {
      view: view.view()?,
      format: view.format(),
      destroyed: view.destroyed_flag(),
      device_id: view.device_id(),
      usage: view.usage_bits(),
      invalid: view.is_invalid(),
    });
  }
  if let Some(texture) = host_texture(scope, value) {
    let destroyed = texture.destroyed_flag();
    let format = texture.format;
    let device_id = texture.device_id();
    let usage = texture.usage_bits();
    let invalid = !texture.is_valid();
    let texture = texture.texture()?;
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    return Ok(AttachmentView {
      view,
      format,
      destroyed,
      device_id,
      usage,
      invalid,
    });
  }
  Err(OpError::type_("A texture view is required"))
}

pub fn index_format(name: &str) -> Result<wgpu::IndexFormat, OpError> {
  match name {
    "uint16" => Ok(wgpu::IndexFormat::Uint16),
    "uint32" => Ok(wgpu::IndexFormat::Uint32),
    _ => Err(OpError::type_("The index format is invalid")),
  }
}

fn device_of(lost: &AtomicBool) -> Result<Handle, OpError> {
  if lost.load(Ordering::SeqCst) {
    return Err(crate::state::device_lost_error());
  }
  let (_adapter, device, queue) = crate::worker_device::parts()
    .ok_or_else(crate::state::device_lost_error)?;
  Ok(Handle {
    device,
    queue,
    lost: Arc::new(AtomicBool::new(false)),
  })
}

/// A core device lists `subgroups` when the process device can run subgroup
/// operations. A compatibility device lists the name only when it was
/// requested.
fn device_lists_subgroups(device_id: u64, features: wgpu::Features) -> bool {
  if !features.contains(wgpu::Features::SUBGROUP) {
    return false;
  }
  match crate::state::feature_names(device_id) {
    Ok(None) => true,
    Ok(Some(names)) => names.iter().any(|entry| entry == "subgroups"),
    Err(_) => false,
  }
}

struct EnableName {
  start: usize,
  end: usize,
  subgroups: bool,
}

struct EnableDirective {
  idents: Vec<EnableName>,
  commas: Vec<(usize, usize)>,
  /// Byte index just after the terminating semicolon.
  end: usize,
}

/// Blank `enable subgroups` in the directive prologue.
///
/// naga 30 rejects that enable as unimplemented and stops before subgroup
/// built-ins are lowered. Spaces keep every later byte at the same offset, so
/// a compilation message still addresses the stored source.
fn admit_subgroup_enable(source: &str) -> Cow<'_, str> {
  if !source.contains("subgroups") {
    return Cow::Borrowed(source);
  }
  let bytes = source.as_bytes();
  let mut index = 0;
  let mut blanks = Vec::new();
  while index < bytes.len() {
    index = skip_wgsl_trivia(bytes, index);
    if index >= bytes.len() {
      break;
    }
    let Some(word) = ascii_ident(bytes, index) else {
      break;
    };
    let word_end = index + word.len();
    match word {
      "enable" => {
        let Some(directive) = parse_enable_directive(bytes, word_end) else {
          break;
        };
        blanks.extend(subgroup_blank_ranges(index, &directive));
        index = directive.end;
      }
      "requires" | "diagnostic" => {
        let Some(end) = skip_until_semicolon(bytes, word_end) else {
          break;
        };
        index = end;
      }
      _ => break,
    }
  }
  if blanks.is_empty() {
    return Cow::Borrowed(source);
  }
  match blank_ranges(source, &blanks) {
    Some(rewritten) if rewritten != source => Cow::Owned(rewritten),
    _ => Cow::Borrowed(source),
  }
}

fn subgroup_blank_ranges(
  enable_start: usize,
  directive: &EnableDirective,
) -> Vec<(usize, usize)> {
  let subgroup_count = directive
    .idents
    .iter()
    .filter(|name| name.subgroups)
    .count();
  if subgroup_count == 0 {
    return Vec::new();
  }
  if subgroup_count == directive.idents.len() {
    return vec![(enable_start, directive.end)];
  }
  let mut ranges = Vec::new();
  let mut used = vec![false; directive.commas.len()];
  for (ordinal, name) in directive.idents.iter().enumerate() {
    if !name.subgroups {
      continue;
    }
    ranges.push((name.start, name.end));
    let kept_before = directive.idents[..ordinal]
      .iter()
      .any(|entry| !entry.subgroups);
    let kept_after = directive.idents[ordinal + 1..]
      .iter()
      .any(|entry| !entry.subgroups);
    let comma_index = if kept_before {
      ordinal.checked_sub(1)
    } else if kept_after {
      Some(ordinal)
    } else {
      None
    };
    if let Some(index) = comma_index
      && index < directive.commas.len()
      && !used[index]
    {
      ranges.push(directive.commas[index]);
      used[index] = true;
    }
  }
  ranges
}

fn parse_enable_directive(
  bytes: &[u8],
  mut index: usize,
) -> Option<EnableDirective> {
  let mut idents = Vec::new();
  let mut commas = Vec::new();
  loop {
    index = skip_wgsl_trivia(bytes, index);
    let word = ascii_ident(bytes, index)?;
    let start = index;
    let end = index + word.len();
    idents.push(EnableName {
      start,
      end,
      subgroups: word == "subgroups",
    });
    index = skip_wgsl_trivia(bytes, end);
    if index >= bytes.len() {
      return None;
    }
    if bytes[index] == b',' {
      commas.push((index, index + 1));
      index += 1;
      continue;
    }
    if bytes[index] == b';' {
      return Some(EnableDirective {
        idents,
        commas,
        end: index + 1,
      });
    }
    return None;
  }
}

fn ascii_ident(bytes: &[u8], index: usize) -> Option<&str> {
  let first = *bytes.get(index)?;
  if !first.is_ascii_alphabetic() && first != b'_' {
    return None;
  }
  let mut end = index + 1;
  while end < bytes.len()
    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
  {
    end += 1;
  }
  std::str::from_utf8(&bytes[index..end]).ok()
}

fn skip_wgsl_trivia(bytes: &[u8], mut index: usize) -> usize {
  loop {
    if index >= bytes.len() {
      return index;
    }
    match bytes[index] {
      b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => index += 1,
      b'/' if bytes.get(index + 1) == Some(&b'/') => {
        index += 2;
        while index < bytes.len() && bytes[index] != b'\n' {
          index += 1;
        }
      }
      b'/' if bytes.get(index + 1) == Some(&b'*') => {
        index += 2;
        loop {
          if index + 1 >= bytes.len() {
            return bytes.len();
          }
          if bytes[index] == b'*' && bytes[index + 1] == b'/' {
            index += 2;
            break;
          }
          index += 1;
        }
      }
      _ => return index,
    }
  }
}

fn skip_until_semicolon(bytes: &[u8], mut index: usize) -> Option<usize> {
  while index < bytes.len() {
    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
      index += 2;
      while index < bytes.len() && bytes[index] != b'\n' {
        index += 1;
      }
      continue;
    }
    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
      index += 2;
      let mut closed = false;
      while index + 1 < bytes.len() {
        if bytes[index] == b'*' && bytes[index + 1] == b'/' {
          index += 2;
          closed = true;
          break;
        }
        index += 1;
      }
      if !closed {
        return None;
      }
      continue;
    }
    if bytes[index] == b';' {
      return Some(index + 1);
    }
    index += 1;
  }
  None
}

fn blank_ranges(source: &str, ranges: &[(usize, usize)]) -> Option<String> {
  let mut bytes = source.as_bytes().to_vec();
  for &(start, end) in ranges {
    if start > end || end > bytes.len() {
      return None;
    }
    bytes[start..end].fill(b' ');
  }
  String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod compilation_span {
  use super::utf16_compilation_span;

  #[test]
  fn ascii_offsets_match_bytes() {
    let (offset, length, line_num, line_pos) =
      utf16_compilation_span("abc\ndef", 4, 2, 2, 1);
    assert_eq!((offset, length, line_num, line_pos), (4, 2, 2, 1));
  }

  #[test]
  fn multibyte_spans_count_utf16_units() {
    // "aéb": é is two UTF-8 bytes and one UTF-16 unit.
    let (offset, length, line_num, line_pos) =
      utf16_compilation_span("aéb", 1, 2, 1, 2);
    assert_eq!((offset, length, line_num, line_pos), (1, 1, 1, 2));
    // U+1F600 is four UTF-8 bytes and a surrogate pair.
    let (offset, length, _, line_pos) =
      utf16_compilation_span("a😀b", 1, 4, 1, 2);
    assert_eq!((offset, length, line_pos), (1, 2, 2));
  }
}

#[cfg(test)]
mod admit_subgroup {
  use super::admit_subgroup_enable;

  fn rewritten(source: &str) -> String {
    admit_subgroup_enable(source).into_owned()
  }

  #[test]
  fn sole_enable_becomes_spaces() {
    let source = "enable subgroups;\nfn main() {}\n";
    let output = rewritten(source);
    assert_eq!(output.len(), source.len());
    assert!(
      output[.."enable subgroups;".len()]
        .chars()
        .all(|ch| ch == ' ')
    );
    assert_eq!(&output["enable subgroups;".len()..], "\nfn main() {}\n");
  }

  #[test]
  fn drops_a_leading_name() {
    let source = "enable subgroups, f16;\n@compute\n";
    let output = rewritten(source);
    let marker = source.find("@compute").unwrap();
    assert_eq!(output.len(), source.len());
    assert_eq!(&output[marker..], &source[marker..]);
    assert!(output.contains("f16"));
    assert!(!output.contains("subgroups"));
  }

  #[test]
  fn drops_a_trailing_name() {
    let source = "enable f16, subgroups;\n@compute\n";
    let output = rewritten(source);
    let marker = source.find("@compute").unwrap();
    assert_eq!(output.len(), source.len());
    assert_eq!(&output[marker..], &source[marker..]);
    assert!(output.contains("f16"));
    assert!(!output.contains("subgroups"));
  }

  #[test]
  fn drops_a_middle_name() {
    let source = "enable f16, subgroups, clip_distances;\n@compute\n";
    let output = rewritten(source);
    let marker = source.find("@compute").unwrap();
    assert_eq!(output.len(), source.len());
    assert_eq!(&output[marker..], &source[marker..]);
    assert!(output.contains("f16"));
    assert!(output.contains("clip_distances"));
    assert!(output.contains(','));
    assert!(!output.contains("subgroups"));
  }

  #[test]
  fn drops_repeated_names() {
    let source = "enable subgroups, subgroups, f16;\n";
    let output = rewritten(source);
    assert_eq!(output.len(), source.len());
    assert!(output.contains("f16"));
    assert!(output.contains(';'));
    assert!(!output.contains("subgroups"));
  }

  #[test]
  fn comments_and_later_words_stay() {
    let commented = "enable /* subgroups */ f16;\n";
    assert_eq!(rewritten(commented), commented);
    let line = "// enable subgroups;\nfn main() {}\n";
    assert_eq!(rewritten(line), line);
    let body = "fn main() {\n  let subgroups = 1;\n}\n";
    assert_eq!(rewritten(body), body);
    let broken = "enable subgroups\nfn main() {}\n";
    assert_eq!(rewritten(broken), broken);
    let trailing = "enable subgroups, ;\n";
    assert_eq!(rewritten(trailing), trailing);
  }

  #[test]
  fn keeps_a_comment_between_names() {
    let source = "enable subgroups /* subgroups */, f16;\n@compute\n";
    let output = rewritten(source);
    let marker = source.find("@compute").unwrap();
    assert_eq!(output.len(), source.len());
    assert_eq!(&output[marker..], &source[marker..]);
    assert!(output.contains("/* subgroups */"));
    assert!(output.contains("f16"));
    assert!(!output.contains("enable subgroups"));
  }

  #[test]
  fn skips_other_directives() {
    let source = "diagnostic(off, derivative_uniformity);\nenable subgroups;\nfn main() {}\n";
    let output = rewritten(source);
    assert_eq!(output.len(), source.len());
    assert!(output.starts_with("diagnostic(off, derivative_uniformity);\n"));
    assert!(output.ends_with("fn main() {}\n"));
    assert!(!output.contains("subgroups"));
  }
}

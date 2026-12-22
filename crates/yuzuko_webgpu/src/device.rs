//! `navigator.gpu`, adapters, devices, and queues.
//!
//! Every JavaScript device on a thread clones that thread's wgpu device.
//! The main realm uses the process device. A dedicated worker uses the
//! device created on its own thread. `destroy` loses that JavaScript device
//! and leaves the wgpu device in place.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use yuzuko_core::op::{Js, New, OpError, OpException};
use yuzuko_dom::{Event, EventTarget, define_is_trusted, dispatch};
use yuzuko_macros::op;

use crate::encoder::{self, GpuCommandEncoder};
use crate::js;
use crate::label::ObjectLabel;
use crate::resource::{self, GpuBuffer, GpuTexture};
use crate::state::{self, Handle};
use crate::wait;

pub struct Gpu {
  language_features: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

unsafe impl v8::cppgc::GarbageCollected for Gpu {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_slot(&self.language_features, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPU"
  }
}

impl Gpu {
  fn new() -> Self {
    Self {
      language_features: RefCell::new(None),
    }
  }
}

#[op(name = "GPU")]
impl Gpu {
  fn request_adapter(
    &self,
    scope: &mut v8::PinScope,
    options: Option<v8::Local<v8::Value>>,
  ) -> Js {
    if foreign_process_device() {
      return js::promise_rejected(
        scope,
        OpError::dom(
          "InvalidStateError",
          "The GPU device belongs to another thread",
        ),
      );
    }
    match adapter_choice(scope, options) {
      Ok(Some(level)) => {
        let adapter = unsafe {
          yuzuko_core::op::wrap_instance(scope, GpuAdapter::new(level))
        };
        let value: v8::Local<v8::Value> = adapter.into();
        js::resolved_promise(scope, value)
      }
      Ok(None) => js::resolved_null(scope),
      Err(error) => js::promise_rejected(scope, error),
    }
  }

  fn get_preferred_canvas_format(&self) -> Result<String, OpError> {
    preferred_format().map(str::to_string)
  }

  #[getter]
  fn wgsl_language_features(&self, scope: &mut v8::PinScope) -> Js {
    if let Some(cached) = recalled_js(scope, &self.language_features) {
      return cached;
    }
    let object = language_features(scope);
    remember_js(scope, &self.language_features, object)
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FeatureLevel {
  Core,
  Compatibility,
}

pub struct GpuAdapter {
  feature_level: FeatureLevel,
  features: RefCell<Option<v8::TracedReference<v8::Object>>>,
  limits: RefCell<Option<v8::TracedReference<v8::Object>>>,
  info: RefCell<Option<v8::TracedReference<v8::Object>>>,
  /// Set after `requestDevice` resolves. A rejection leaves it clear.
  consumed: Cell<bool>,
}

unsafe impl v8::cppgc::GarbageCollected for GpuAdapter {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_slot(&self.features, visitor);
    trace_slot(&self.limits, visitor);
    trace_slot(&self.info, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUAdapter"
  }
}

impl GpuAdapter {
  fn new(feature_level: FeatureLevel) -> Self {
    Self {
      feature_level,
      features: RefCell::new(None),
      limits: RefCell::new(None),
      info: RefCell::new(None),
      consumed: Cell::new(false),
    }
  }
}

#[op(name = "GPUAdapter")]
impl GpuAdapter {
  #[getter]
  fn features(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if let Some(cached) = recalled_js(scope, &self.features) {
      return Ok(cached);
    }
    // The process has one device. `requestDevice` can enable only the
    // features that device already has, so the adapter lists that set.
    let device = gpu_parts()?.1;
    let features = device.features();
    let object =
      features_object(scope, features, meets_core_limits(&device.limits()));
    Ok(remember_js(scope, &self.features, object))
  }

  #[getter]
  fn limits(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if let Some(cached) = recalled_js(scope, &self.limits) {
      return Ok(cached);
    }
    let _ = gpu_parts()?;
    // Id 0 is the adapter. JavaScript device ids start at 1.
    let object = limits_object(scope, 0)?;
    Ok(remember_js(scope, &self.limits, object))
  }

  #[getter]
  fn is_fallback_adapter(&self) -> bool {
    false
  }

  #[getter]
  fn info(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if let Some(cached) = recalled_js(scope, &self.info) {
      return Ok(cached);
    }
    let object = adapter_info_object(scope)?;
    Ok(remember_js(scope, &self.info, object))
  }

  fn request_device(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Js {
    // The check is before descriptor validation. A consumed adapter rejects
    // even when the new descriptor would also have failed. Only `Ok` consumes.
    if self.consumed.get() {
      return js::promise_rejected(
        scope,
        OpError::dom(
          "OperationError",
          "The adapter has already requested a device",
        ),
      );
    }
    match open_device(scope, descriptor, self.feature_level) {
      Ok(device) => {
        self.consumed.set(true);
        let id = device.id;
        let object = unsafe { yuzuko_core::op::wrap_instance(scope, device) };
        state::register_wrapper(scope, id, object);
        let value: v8::Local<v8::Value> = object.into();
        js::resolved_promise(scope, value)
      }
      Err(error) => js::promise_rejected(scope, error),
    }
  }
}

#[repr(C)]
pub struct GpuDevice {
  base: EventTarget,
  id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuDevice {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUDevice"
  }
}

impl GpuDevice {
  fn require(&self) -> Result<Handle, OpError> {
    if foreign_process_device() {
      return Err(OpError::dom(
        "InvalidStateError",
        "The GPU device belongs to another thread",
      ));
    }
    state::handle(self.id)
  }

  /// A lost device still returns the shared wgpu device. Factories use that
  /// to return an object instead of throwing.
  fn resources(&self) -> Result<Handle, OpError> {
    if foreign_process_device() {
      return Err(OpError::dom(
        "InvalidStateError",
        "The GPU device belongs to another thread",
      ));
    }
    if state::device_is_lost(self.id) {
      return state::backing(self.id);
    }
    state::handle(self.id)
  }
}

pub fn device_id(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<u64> {
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let host = unsafe { yuzuko_core::op::host_ref::<GpuDevice>(scope, object) }?;
  Some(host.get().id)
}

#[op(name = "GPUDevice", inherit = EventTarget)]
impl GpuDevice {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  #[getter]
  fn lost(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let promise = state::lost_promise(self.id).ok_or_else(|| {
      OpError::dom("InvalidStateError", "The GPU device is lost")
    })?;
    let local = v8::Local::new(scope, &promise);
    let value: v8::Local<v8::Value> = local.into();
    Ok(Js(v8::Global::new(scope, value)))
  }

  #[getter]
  fn features(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    device_member(scope, self.id, state::CachedObject::Features, |scope| {
      let _ = self.require()?;
      device_features_object(scope, self.id)
    })
  }

  #[getter]
  fn limits(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    device_member(scope, self.id, state::CachedObject::Limits, |scope| {
      let _ = self.require()?;
      limits_object(scope, self.id)
    })
  }

  #[getter]
  fn adapter_info(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    device_member(scope, self.id, state::CachedObject::AdapterInfo, |scope| {
      adapter_info_object(scope)
    })
  }

  #[getter]
  fn queue(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let object = state::queue_object(self.id)?;
    let local = v8::Local::new(scope, &object);
    let value: v8::Local<v8::Value> = local.into();
    Ok(Js(v8::Global::new(scope, value)))
  }

  fn destroy(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if foreign_process_device() {
      return Err(OpError::dom(
        "InvalidStateError",
        "The GPU device belongs to another thread",
      ));
    }
    resource::detach_device_mappings(scope, self.id);
    release_shared_scopes(self.id);
    state::destroy(scope, self.id);
    Ok(())
  }

  fn create_buffer(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<GpuBuffer>, OpError> {
    resource::create_buffer(scope, self.id, &self.resources()?, descriptor)
  }

  fn create_texture(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<GpuTexture>, OpError> {
    resource::create_texture(scope, self.id, &self.resources()?, descriptor)
  }

  fn create_sampler(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Result<New<resource::GpuSampler>, OpError> {
    let value = descriptor.unwrap_or_else(|| v8::undefined(scope).into());
    resource::create_sampler(scope, self.id, &self.resources()?, value)
  }

  fn create_shader_module(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuShaderModule>, OpError> {
    resource::create_shader(scope, self.id, &self.resources()?, descriptor)
  }

  fn create_bind_group_layout(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuBindGroupLayout>, OpError> {
    resource::create_bind_group_layout(
      scope,
      self.id,
      &self.resources()?,
      descriptor,
    )
  }

  fn create_pipeline_layout(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuPipelineLayout>, OpError> {
    resource::create_pipeline_layout(
      scope,
      self.id,
      &self.resources()?,
      descriptor,
    )
  }

  fn create_bind_group(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuBindGroup>, OpError> {
    resource::create_bind_group(scope, self.id, &self.resources()?, descriptor)
  }

  fn create_render_pipeline(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuRenderPipeline>, OpError> {
    resource::create_render_pipeline(
      scope,
      self.id,
      &self.resources()?,
      descriptor,
    )
  }

  fn create_command_encoder(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Result<New<GpuCommandEncoder>, OpError> {
    let handle = self.resources()?;
    let label = match descriptor {
      Some(value) if !value.is_null_or_undefined() => {
        match js::object(scope, value) {
          Some(object) => resource::optional_label(scope, object)?,
          None => None,
        }
      }
      _ => None,
    };
    Ok(New(GpuCommandEncoder::create(self.id, &handle, label)))
  }

  fn create_render_bundle_encoder(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<encoder::GpuRenderBundleEncoder>, OpError> {
    encoder::create_bundle_encoder(
      scope,
      self.id,
      &self.resources()?,
      descriptor,
    )
  }

  fn create_compute_pipeline(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuComputePipeline>, OpError> {
    resource::create_compute_pipeline(
      scope,
      self.id,
      &self.resources()?,
      descriptor,
    )
  }

  fn create_compute_pipeline_async(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Js {
    async_pipeline(scope, self.id, descriptor, AsyncPipeline::Compute)
  }

  fn create_render_pipeline_async(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Js {
    async_pipeline(scope, self.id, descriptor, AsyncPipeline::Render)
  }

  fn create_query_set(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuQuerySet>, OpError> {
    resource::create_query_set(scope, self.id, &self.resources()?, descriptor)
  }

  fn import_external_texture(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<resource::GpuExternalTexture>, OpError> {
    Ok(New(crate::canvas::import_external_texture(
      scope,
      self.id,
      &self.resources()?,
      descriptor,
    )?))
  }

  fn push_error_scope(&self, filter: String) -> Result<(), OpError> {
    let kind = match filter.as_str() {
      "validation" => state::ScopeKind::Validation,
      "out-of-memory" => state::ScopeKind::OutOfMemory,
      "internal" => state::ScopeKind::Internal,
      _ => return Err(OpError::type_("The error filter is invalid")),
    };
    let handle = self.require()?;
    let guard = handle.device.push_error_scope(kind.error_filter());
    state::push_scope(self.id, guard, kind)
  }

  fn pop_error_scope(&self, scope: &mut v8::PinScope) -> Js {
    match pop_scope(scope, self.id) {
      Ok(value) => js::resolved_promise(scope, value),
      Err(error) => js::promise_rejected(scope, error),
    }
  }
}

pub struct GpuQueue {
  device_id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuQueue {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUQueue"
  }
}

#[op(name = "GPUQueue")]
impl GpuQueue {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn write_buffer(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: js::GpuSize64,
    data: v8::Local<v8::Value>,
    data_offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    let buffer = resource::host_buffer(scope, buffer)
      .ok_or_else(|| OpError::type_("writeBuffer requires a GPUBuffer"))?;
    let bytes = write_contents(
      scope,
      data,
      data_offset.map(|value| value.0),
      size.map(|value| value.0),
    )?;
    if state::device_is_lost(self.device_id) {
      return Ok(());
    }
    if buffer.device_id() != self.device_id {
      state::report_validation(
        self.device_id,
        "The buffer belongs to another device",
      );
      return Ok(());
    }
    let gpu = buffer.alive()?;
    if buffer.is_destroyed() {
      state::report_validation(buffer.device_id(), "The buffer is destroyed");
      return Ok(());
    }
    if buffer.map_blocks_use() {
      state::report_validation(self.device_id, "The buffer is mapped");
      return Ok(());
    }
    let handle = state::handle(self.device_id)?;
    handle.queue.write_buffer(&gpu, offset.0, &bytes);
    Ok(())
  }

  fn submit(
    &self,
    scope: &mut v8::PinScope,
    buffers: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let commands = encoder::command_buffers(scope, buffers)?;
    if state::device_is_lost(self.device_id) {
      return Ok(());
    }
    let handle = state::handle(self.device_id)?;
    let mut rejected = false;
    let mut buffers = Vec::new();
    for command in commands {
      if command.device_id != self.device_id || command.rejected {
        rejected = true;
      }
      if let Some(buffer) = command.buffer {
        buffers.push(buffer);
      }
    }
    if rejected {
      state::report_validation(
        self.device_id,
        "The command buffer submission is invalid",
      );
      return Ok(());
    }
    handle.queue.submit(buffers);
    Ok(())
  }

  fn copy_external_image_to_texture(
    &self,
    scope: &mut v8::PinScope,
    source: v8::Local<v8::Value>,
    destination: v8::Local<v8::Value>,
    size: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let handle = if state::device_is_lost(self.device_id) {
      state::backing(self.device_id)?
    } else {
      state::handle(self.device_id)?
    };
    crate::canvas::copy_external_image(
      scope,
      self.device_id,
      &handle,
      source,
      destination,
      size,
    )
  }

  fn write_texture(
    &self,
    scope: &mut v8::PinScope,
    destination: v8::Local<v8::Value>,
    data: v8::Local<v8::Value>,
    data_layout: v8::Local<v8::Value>,
    size: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let destination = js::object(scope, destination).ok_or_else(|| {
      OpError::type_("writeTexture destination must be an object")
    })?;
    let texture = js::get(scope, destination, "texture")?
      .and_then(|value| resource::host_texture(scope, value))
      .ok_or_else(|| OpError::type_("The copy destination is not a texture"))?;
    let bytes = yuzuko_winter::buffer_source(scope, data)?
      .ok_or_else(|| OpError::type_("writeTexture requires a BufferSource"))?;
    let layout = js::object(scope, data_layout).ok_or_else(|| {
      OpError::type_("writeTexture dataLayout must be an object")
    })?;
    let offset = js::field_u64(scope, layout, "offset")?.unwrap_or(0);
    let bytes_per_row = js::field_u32(scope, layout, "bytesPerRow")?;
    let rows_per_image = js::field_u32(scope, layout, "rowsPerImage")?;
    let mip_level = js::field_u32(scope, destination, "mipLevel")?.unwrap_or(0);
    let origin = encoder::copy_origin(scope, destination)?;
    let aspect = match js::get(scope, destination, "aspect")?
      .map(|value| js::string(scope, value))
      .transpose()?
      .as_deref()
    {
      None => wgpu::TextureAspect::All,
      Some(name) => resource::texture_aspect(name)?,
    };
    let extent = encoder::copy_extent(scope, size)?;
    if texture.is_lost() || state::device_is_lost(self.device_id) {
      return Ok(());
    }
    if texture.device_id() != self.device_id
      || !texture.is_valid()
      || texture.is_destroyed()
    {
      state::report_validation(self.device_id, "The texture write is invalid");
      return Ok(());
    }
    let Some(gpu) = texture.wgpu_texture() else {
      state::report_validation(self.device_id, "The texture write is invalid");
      return Ok(());
    };
    let handle = state::handle(self.device_id)?;
    handle.queue.write_texture(
      wgpu::TexelCopyTextureInfo {
        texture: &gpu,
        mip_level,
        origin,
        aspect,
      },
      &bytes,
      wgpu::TexelCopyBufferLayout {
        offset,
        bytes_per_row,
        rows_per_image,
      },
      extent,
    );
    Ok(())
  }

  fn on_submitted_work_done(&self, scope: &mut v8::PinScope) -> Js {
    // After the device is lost, queue operations that report back appear to
    // succeed. Rejecting here skips the caller's `popErrorScope`.
    if state::device_is_lost(self.device_id) {
      return js::resolved_promise(scope, v8::undefined(scope).into());
    }
    let handle = match state::handle(self.device_id) {
      Ok(handle) => handle,
      Err(error) => return js::promise_rejected(scope, error),
    };
    let Some(resolver) = v8::PromiseResolver::new(scope) else {
      return js::promise_rejected(scope, OpError::type_("Promise failed"));
    };
    let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
    let resolver = v8::Global::new(scope, resolver);
    let done = Arc::new(AtomicBool::new(false));
    let called = Arc::clone(&done);
    handle
      .queue
      .on_submitted_work_done(move || called.store(true, Ordering::SeqCst));
    let id = self.device_id;
    wait::after_gpu(
      handle.device.clone(),
      move || done.load(Ordering::SeqCst) || state::device_is_lost(id),
      move |scope| {
        let resolver = v8::Local::new(scope, &resolver);
        let value: v8::Local<v8::Value> = v8::undefined(scope).into();
        resolver.resolve(scope, value);
      },
    );
    Js(v8::Global::new(scope, promise))
  }
}

pub struct GpuValidationError {
  message: String,
}

unsafe impl v8::cppgc::GarbageCollected for GpuValidationError {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUValidationError"
  }
}

#[op(name = "GPUValidationError")]
impl GpuValidationError {
  #[constructor]
  fn new(message: String) -> Self {
    Self { message }
  }

  #[getter]
  fn message(&self) -> String {
    self.message.clone()
  }
}

pub struct GpuOutOfMemoryError {
  message: String,
}

unsafe impl v8::cppgc::GarbageCollected for GpuOutOfMemoryError {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUOutOfMemoryError"
  }
}

#[op(name = "GPUOutOfMemoryError")]
impl GpuOutOfMemoryError {
  #[constructor]
  fn new(message: String) -> Self {
    Self { message }
  }

  #[getter]
  fn message(&self) -> String {
    self.message.clone()
  }
}

pub struct GpuInternalError {
  message: String,
}

unsafe impl v8::cppgc::GarbageCollected for GpuInternalError {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUInternalError"
  }
}

#[op(name = "GPUInternalError")]
impl GpuInternalError {
  #[constructor]
  fn new(message: String) -> Self {
    Self { message }
  }

  #[getter]
  fn message(&self) -> String {
    self.message.clone()
  }
}

#[repr(C)]
pub struct GpuUncapturedErrorEvent {
  base: Event,
  error: v8::TracedReference<v8::Object>,
}

unsafe impl v8::cppgc::GarbageCollected for GpuUncapturedErrorEvent {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    visitor.trace(&self.error);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUUncapturedErrorEvent"
  }
}

#[op(name = "GPUUncapturedErrorEvent", inherit = Event)]
impl GpuUncapturedErrorEvent {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let base = Event::from_args(scope, args, false)?;
    let error = gpu_error_argument(scope, args)?;
    Ok(Self {
      base,
      error: yuzuko_core::op::traced(scope, error),
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    let _ = self;
    define_is_trusted(scope, object);
  }

  #[getter]
  fn error(&self, scope: &mut v8::PinScope) -> Js {
    match yuzuko_core::op::traced_local(scope, &self.error) {
      Some(value) => {
        let value: v8::Local<v8::Value> = value.into();
        Js(v8::Global::new(scope, value))
      }
      None => Js::null(scope),
    }
  }
}

pub fn install(scope: &mut v8::PinScope) {
  yuzuko_core::install_readonly_string_set(scope, "GPUSupportedFeatures");
  yuzuko_core::install_readonly_string_set(scope, "WGSLLanguageFeatures");
  yuzuko_core::add_array_buffer_transfer_block(
    resource::mapping_blocks_transfer,
  );
  Gpu::install(scope);
  GpuAdapter::install(scope);
  GpuDevice::install(scope);
  let constructor = GpuDevice::template(scope)
    .get_function(scope)
    .expect("GPUDevice");
  yuzuko_dom::define_prototype_event_handlers(
    scope,
    constructor,
    &["uncapturederror"],
  );
  GpuQueue::install(scope);
  GpuValidationError::install(scope);
  GpuOutOfMemoryError::install(scope);
  GpuInternalError::install(scope);
  GpuUncapturedErrorEvent::install(scope);
  GpuBuffer::install(scope);
  GpuTexture::install(scope);
  resource::GpuTextureView::install(scope);
  resource::GpuSampler::install(scope);
  resource::GpuShaderModule::install(scope);
  resource::GpuCompilationMessage::install(scope);
  resource::GpuCompilationInfo::install(scope);
  resource::GpuBindGroupLayout::install(scope);
  resource::GpuBindGroup::install(scope);
  resource::GpuPipelineLayout::install(scope);
  resource::GpuRenderPipeline::install(scope);
  resource::GpuComputePipeline::install(scope);
  resource::GpuQuerySet::install(scope);
  resource::GpuExternalTexture::install(scope);
  GpuCommandEncoder::install(scope);
  encoder::GpuCommandBuffer::install(scope);
  encoder::GpuRenderPass::install(scope);
  encoder::GpuComputePass::install(scope);
  encoder::GpuRenderBundleEncoder::install(scope);
  encoder::GpuRenderBundle::install(scope);
  crate::canvas::GpuCanvasContext::install(scope);
  install_flags(scope);
  install_navigator(scope);
  install_webgpu_globals(scope);
}

/// `GPUPipelineError` is a `DOMException`, so it is installed as a script
/// after that constructor exists. `GPUSupportedLimits` is an interface object
/// with an illegal constructor. `GPUError` is an
/// illegal constructor. The three error interfaces inherit from it.
/// Constructors close over `TypeError`, `String`, and `Object.defineProperty`
/// while the realm is still pristine.
const WEBGPU_GLOBALS: &str = r#"
(() => {
  const TypeErrorCtor = TypeError;
  const StringCtor = String;
  const defineProperty = Object.defineProperty;
  const setPrototypeOf = Object.setPrototypeOf;
  function GPUError() {
    throw new TypeErrorCtor("Illegal constructor");
  }
  defineProperty(globalThis, "GPUError", {
    value: GPUError,
    writable: true,
    enumerable: false,
    configurable: true,
  });
  setPrototypeOf(GPUValidationError.prototype, GPUError.prototype);
  setPrototypeOf(GPUOutOfMemoryError.prototype, GPUError.prototype);
  setPrototypeOf(GPUInternalError.prototype, GPUError.prototype);
  class GPUPipelineError extends DOMException {
    constructor(message = "", options) {
      if (typeof options !== "object" || options === null) {
        throw new TypeErrorCtor("GPUPipelineError options are required");
      }
      const reason = options.reason;
      if (reason !== "validation" && reason !== "internal") {
        throw new TypeErrorCtor("The pipeline error reason is invalid");
      }
      const text = message === undefined ? "" : StringCtor(message);
      super(text, "GPUPipelineError");
      defineProperty(this, "reason", {
        value: reason,
        enumerable: true,
        configurable: true,
        writable: false,
      });
    }
  }
  function GPUSupportedLimits() {
    throw new TypeErrorCtor("Illegal constructor");
  }
  function GPUAdapterInfo() {
    throw new TypeErrorCtor("Illegal constructor");
  }
  defineProperty(globalThis, "GPUPipelineError", {
    value: GPUPipelineError,
    writable: true,
    enumerable: false,
    configurable: true,
  });
  defineProperty(globalThis, "GPUSupportedLimits", {
    value: GPUSupportedLimits,
    writable: true,
    enumerable: false,
    configurable: true,
  });
  defineProperty(globalThis, "GPUAdapterInfo", {
    value: GPUAdapterInfo,
    writable: true,
    enumerable: false,
    configurable: true,
  });
})();
"#;

fn install_webgpu_globals(scope: &mut v8::PinScope) {
  let source = v8::String::new(scope, WEBGPU_GLOBALS).expect("webgpu globals");
  let script =
    v8::Script::compile(scope, source, None).expect("webgpu globals");
  script.run(scope).expect("webgpu globals");
  capture_pipeline_error(scope);
  install_limit_getters(scope);
  install_adapter_info_getters(scope);
}

thread_local! {
  static PIPELINE_ERROR: std::cell::RefCell<Option<v8::Global<v8::Function>>> =
    const { std::cell::RefCell::new(None) };
}

/// The constructor installed for this realm. A later assignment to
/// `globalThis.GPUPipelineError` does not change pipeline rejections.
fn capture_pipeline_error(scope: &mut v8::PinScope) {
  let global = scope.get_current_context().global(scope);
  let Some(key) = v8::String::new(scope, "GPUPipelineError") else {
    return;
  };
  let Some(value) = global.get(scope, key.into()) else {
    return;
  };
  let Ok(constructor) = v8::Local::<v8::Function>::try_from(value) else {
    return;
  };
  let constructor = v8::Global::new(scope, constructor);
  PIPELINE_ERROR.with(|slot| *slot.borrow_mut() = Some(constructor));
}

pub(crate) fn clear_pipeline_error() {
  PIPELINE_ERROR.with(|slot| *slot.borrow_mut() = None);
}

fn install_navigator(scope: &mut v8::PinScope) {
  let gpu = unsafe { yuzuko_core::op::wrap_instance(scope, Gpu::new()) };
  let global = scope.get_current_context().global(scope);
  let nav_key = v8::String::new(scope, "navigator").unwrap();
  let Some(navigator) = global.get(scope, nav_key.into()) else {
    return;
  };
  let Ok(navigator) = v8::Local::<v8::Object>::try_from(navigator) else {
    return;
  };
  let key = v8::String::new(scope, "gpu").unwrap();
  let mut descriptor =
    v8::PropertyDescriptor::new_from_value_writable(gpu.into(), false);
  descriptor.set_enumerable(true);
  descriptor.set_configurable(true);
  let _ = navigator.define_property(scope, key.into(), &descriptor);
}

fn install_flags(scope: &mut v8::PinScope) {
  let global = scope.get_current_context().global(scope);
  define_flags(
    scope,
    global,
    "GPUBufferUsage",
    &[
      ("MAP_READ", wgpu::BufferUsages::MAP_READ.bits()),
      ("MAP_WRITE", wgpu::BufferUsages::MAP_WRITE.bits()),
      ("COPY_SRC", wgpu::BufferUsages::COPY_SRC.bits()),
      ("COPY_DST", wgpu::BufferUsages::COPY_DST.bits()),
      ("INDEX", wgpu::BufferUsages::INDEX.bits()),
      ("VERTEX", wgpu::BufferUsages::VERTEX.bits()),
      ("UNIFORM", wgpu::BufferUsages::UNIFORM.bits()),
      ("STORAGE", wgpu::BufferUsages::STORAGE.bits()),
      ("INDIRECT", wgpu::BufferUsages::INDIRECT.bits()),
      ("QUERY_RESOLVE", wgpu::BufferUsages::QUERY_RESOLVE.bits()),
    ],
  );
  define_flags(
    scope,
    global,
    "GPUTextureUsage",
    &[
      ("COPY_SRC", wgpu::TextureUsages::COPY_SRC.bits()),
      ("COPY_DST", wgpu::TextureUsages::COPY_DST.bits()),
      (
        "TEXTURE_BINDING",
        wgpu::TextureUsages::TEXTURE_BINDING.bits(),
      ),
      (
        "STORAGE_BINDING",
        wgpu::TextureUsages::STORAGE_BINDING.bits(),
      ),
      (
        "RENDER_ATTACHMENT",
        wgpu::TextureUsages::RENDER_ATTACHMENT.bits(),
      ),
      (
        "TRANSIENT_ATTACHMENT",
        wgpu::TextureUsages::TRANSIENT_ATTACHMENT.bits(),
      ),
    ],
  );
  define_flags(
    scope,
    global,
    "GPUShaderStage",
    &[
      ("VERTEX", wgpu::ShaderStages::VERTEX.bits()),
      ("FRAGMENT", wgpu::ShaderStages::FRAGMENT.bits()),
      ("COMPUTE", wgpu::ShaderStages::COMPUTE.bits()),
    ],
  );
  define_flags(
    scope,
    global,
    "GPUColorWrite",
    &[
      ("RED", wgpu::ColorWrites::RED.bits()),
      ("GREEN", wgpu::ColorWrites::GREEN.bits()),
      ("BLUE", wgpu::ColorWrites::BLUE.bits()),
      ("ALPHA", wgpu::ColorWrites::ALPHA.bits()),
      ("ALL", wgpu::ColorWrites::ALL.bits()),
    ],
  );
  define_flags(
    scope,
    global,
    "GPUMapMode",
    &[("READ", 0x0001), ("WRITE", 0x0002)],
  );
}

fn define_flags(
  scope: &mut v8::PinScope,
  global: v8::Local<v8::Object>,
  name: &str,
  pairs: &[(&str, u32)],
) {
  let flags = js::flag_object(scope, pairs);
  let object = v8::Local::new(scope, &flags);
  let key = v8::String::new(scope, name).unwrap();
  global.set(scope, key.into(), object.into());
}

fn open_device(
  scope: &mut v8::PinScope,
  descriptor: Option<v8::Local<v8::Value>>,
  level: FeatureLevel,
) -> Result<GpuDevice, OpError> {
  if foreign_process_device() {
    return Err(OpError::dom(
      "InvalidStateError",
      "The GPU device belongs to another thread",
    ));
  }
  if !state::ensure_adapter() {
    return Err(OpError::dom(
      "OperationError",
      "The GPU adapter is unavailable",
    ));
  }
  let (device, queue, limits, features) =
    gpu_parts().map(|(_adapter, device, queue)| {
      let limits = device.limits();
      let features = device.features();
      (device, queue, limits, features)
    })?;
  let core_ok = meets_core_limits(&limits);
  let mut device_label = None;
  let mut queue_label = None;
  let object = dictionary(scope, descriptor);
  let accepted = match object {
    Some(object) => accepted_features(scope, object, features, core_ok)?,
    None => Vec::new(),
  };
  if let Some(object) = object {
    device_label = js::get(scope, object, "label")?
      .map(|value| js::string(scope, value))
      .transpose()?;
    queue_label = queue_label_of(scope, object)?;
  }
  // A core-defaulting device lists the feature whenever the shared device
  // meets the defaults. A compatibility device lists it only when requested.
  let has_core = match level {
    FeatureLevel::Core => core_ok,
    FeatureLevel::Compatibility => accepted
      .iter()
      .any(|name| name == "core-features-and-limits"),
  };
  let reported_limits =
    resolve_device_limits(scope, object, &limits, level, has_core)?;
  let max_buffer_size = reported_max_buffer_size(&reported_limits, &limits);
  let max_immediate_size =
    reported_limit_u32(&reported_limits, &limits, "maxImmediateSize");
  let enforce_compat = level == FeatureLevel::Compatibility && !has_core;
  let feature_names = match level {
    FeatureLevel::Core => None,
    FeatureLevel::Compatibility => Some(accepted),
  };
  // Core devices keep the shared wgpu limits, including a downlevel device.
  // A compatibility device checks sizes against the limits it reports.
  let validation_limits = if level == FeatureLevel::Compatibility {
    overlay_reported(&limits, &reported_limits)
  } else {
    limits.clone()
  };
  let id = state::next_device_id();
  let lost = Arc::new(AtomicBool::new(false));
  let resolver = v8::PromiseResolver::new(scope).unwrap();
  let promise = resolver.get_promise(scope);
  let queue_object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      GpuQueue {
        device_id: id,
        label: ObjectLabel::new(queue_label),
      },
    )
  };
  state::insert(
    id,
    state::LiveDevice {
      device,
      queue,
      lost,
      lost_promise: v8::Global::new(scope, promise),
      lost_resolver: v8::Global::new(scope, resolver),
      scopes: Vec::new(),
      queue_object: Some(v8::Global::new(scope, queue_object)),
      features_object: None,
      limits_object: None,
      adapter_info: None,
      owner: yuzuko_core::caller_module_url(scope),
      reported_limits,
      max_buffer_size,
      max_immediate_size,
      has_core_features: has_core,
      enforce_compat,
      feature_names,
      validation_limits,
    },
  );
  Ok(GpuDevice {
    base: EventTarget::new(),
    id,
    label: ObjectLabel::new(device_label),
  })
}

enum ScopeFailure {
  Validation(String),
  OutOfMemory(String),
  Internal(String),
}

impl ScopeFailure {
  fn reason(&self) -> &'static str {
    match self {
      Self::Validation(_) => "validation",
      Self::OutOfMemory(_) | Self::Internal(_) => "internal",
    }
  }

  fn message(&self) -> &str {
    match self {
      Self::Validation(message)
      | Self::OutOfMemory(message)
      | Self::Internal(message) => message,
    }
  }
}

/// Pop newer scopes from other devices, keep their errors, and return the
/// kinds to push again after this device's guard is popped.
fn capture_displaced(
  displaced: &mut state::DisplacedScopes,
) -> Vec<(u64, state::ScopeKind)> {
  let mut restore = Vec::new();
  for item in displaced.take() {
    let depth = restore
      .iter()
      .filter(|(other, _)| *other == item.id)
      .count();
    let error = pollster::block_on(item.guard.pop());
    if let Some(error) = error {
      state::store_captured(item.id, depth, capture_from_wgpu(&error));
    }
    restore.push((item.id, item.kind));
  }
  restore
}

fn repush_displaced(
  restore: Vec<(u64, state::ScopeKind)>,
) -> Result<(), OpError> {
  let mut repush_error = None;
  for (other, kind) in restore.into_iter().rev() {
    if let Err(error) = state::repush_scope(other, kind) {
      repush_error.get_or_insert(error);
    }
  }
  match repush_error {
    Some(error) => Err(error),
    None => Ok(()),
  }
}

/// `destroy` drops this device's wgpu scopes. JavaScript scopes stay so a
/// later pop resolves `null`, and they stop capturing errors for the shared
/// device.
fn release_shared_scopes(id: u64) {
  while state::has_device_guard(id) {
    let Ok(mut popped) = state::release_top_guard(id) else {
      break;
    };
    let Some(guard) = popped.guard.take() else {
      break;
    };
    let restore = capture_displaced(&mut popped.displaced);
    // A panic while popping still has to drop the rest of this device.
    // Stopping here leaves a guard that captures the next device's error.
    let popped_guard =
      std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pollster::block_on(guard.pop())
      }));
    if repush_displaced(restore).is_err() || popped_guard.is_err() {
      continue;
    }
  }
}

fn finish_scope(id: u64) -> Result<Option<ScopeFailure>, OpError> {
  let state::PoppedScope {
    guard,
    kind,
    synthetic,
    captured,
    mut displaced,
  } = state::pop_scope(id)?;
  let lost = state::device_is_lost(id);
  // `destroy` already popped the wgpu guard. The promise resolves `null`.
  let Some(guard) = guard else {
    return Ok(None);
  };
  // wgpu reports an error from the call that made it, so the scope holds every
  // error without a wait for the GPU.
  // Newer scopes from other devices sit above this one on the single wgpu
  // stack. Pop them first, keep the error on that device, and push the scope
  // again after this one is gone.
  let restore = capture_displaced(&mut displaced);
  let error = pollster::block_on(guard.pop());
  repush_displaced(restore)?;
  // The scope stack is already popped. A lost device resolves `null`.
  if lost {
    return Ok(None);
  }
  if let Some(captured) = captured {
    return Ok(Some(failure_from_capture(captured)));
  }
  if let Some(error) = error {
    return Ok(Some(failure_from_wgpu(error)));
  }
  Ok(synthetic.map(|message| failure_from_kind(kind, message)))
}

fn failure_from_wgpu(error: wgpu::Error) -> ScopeFailure {
  let message = error.to_string();
  match error {
    wgpu::Error::OutOfMemory { .. } => ScopeFailure::OutOfMemory(message),
    wgpu::Error::Internal { .. } => ScopeFailure::Internal(message),
    wgpu::Error::Validation { .. } => ScopeFailure::Validation(message),
  }
}

fn capture_from_wgpu(error: &wgpu::Error) -> state::ScopeCapture {
  let message = error.to_string();
  let kind = match error {
    wgpu::Error::OutOfMemory { .. } => state::ScopeKind::OutOfMemory,
    wgpu::Error::Internal { .. } => state::ScopeKind::Internal,
    wgpu::Error::Validation { .. } => state::ScopeKind::Validation,
  };
  state::ScopeCapture { kind, message }
}

fn failure_from_capture(capture: state::ScopeCapture) -> ScopeFailure {
  failure_from_kind(capture.kind, capture.message)
}

fn failure_from_kind(kind: state::ScopeKind, message: String) -> ScopeFailure {
  match kind {
    state::ScopeKind::Validation => ScopeFailure::Validation(message),
    state::ScopeKind::OutOfMemory => ScopeFailure::OutOfMemory(message),
    state::ScopeKind::Internal => ScopeFailure::Internal(message),
  }
}

fn pop_scope<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let Some(failure) = finish_scope(id)? else {
    return Ok(v8::null(scope).into());
  };
  let message = failure.message().to_string();
  let object = match failure {
    ScopeFailure::OutOfMemory(_) => unsafe {
      yuzuko_core::op::wrap_instance(scope, GpuOutOfMemoryError { message })
    },
    ScopeFailure::Internal(_) => unsafe {
      yuzuko_core::op::wrap_instance(scope, GpuInternalError { message })
    },
    ScopeFailure::Validation(_) => unsafe {
      yuzuko_core::op::wrap_instance(scope, GpuValidationError { message })
    },
  };
  Ok(object.into())
}

enum AsyncPipeline {
  Compute,
  Render,
}

/// Creates a pipeline and resolves with it. The arguments are read and checked
/// in the call, and wgpu compiles on the job pool. A validation or internal
/// error rejects `GPUPipelineError`. `TypeError` rejects the original error.
fn async_pipeline(
  scope: &mut v8::PinScope,
  id: u64,
  descriptor: v8::Local<v8::Value>,
  kind: AsyncPipeline,
) -> Js {
  let handle = if state::device_is_lost(id) {
    match state::backing(id) {
      Ok(handle) => handle,
      Err(error) => return js::promise_rejected(scope, error),
    }
  } else {
    match state::handle(id) {
      Ok(handle) => handle,
      Err(error) => return js::promise_rejected(scope, error),
    }
  };
  match kind {
    AsyncPipeline::Compute => compile_async(scope, id, &handle, |scope| {
      resource::prepare_compute_pipeline(scope, id, &handle, descriptor)
    }),
    AsyncPipeline::Render => compile_async(scope, id, &handle, |scope| {
      resource::prepare_render_pipeline(scope, id, &handle, descriptor)
    }),
  }
}

/// Runs `body` in a validation scope of this device, for the host checks that
/// report to it.
fn scoped<T>(
  id: u64,
  device: &wgpu::Device,
  body: impl FnOnce() -> T,
) -> Result<(T, Option<ScopeFailure>), OpError> {
  let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
  state::push_scope(id, guard, state::ScopeKind::Validation)?;
  let value = body();
  Ok((value, finish_scope(id)?))
}

fn compile_async<W, G>(
  scope: &mut v8::PinScope,
  id: u64,
  handle: &Handle,
  prepare: impl FnOnce(
    &mut v8::PinScope,
  ) -> Result<resource::Prepared<W, G>, OpError>,
) -> Js
where
  W: Send + 'static,
  G: v8::cppgc::GarbageCollected + 'static,
  New<G>: 'static,
{
  let (prepared, checked) = match scoped(id, &handle.device, || prepare(scope))
  {
    Ok(outcome) => outcome,
    Err(error) => return js::promise_rejected(scope, error),
  };
  let prepared = match prepared {
    Ok(prepared) => prepared,
    Err(error) => return js::promise_rejected(scope, error),
  };
  let resource::Prepared { compile, finish } = prepared;
  let device = handle.device.clone();
  let finishing = device.clone();
  let promise = yuzuko_core::offload(
    scope,
    move || compile.map(|compile| compile_scoped(&device, compile)),
    move |scope, resolver, result| {
      let (compiled, failed) = match result {
        Ok(Some((compiled, error))) => {
          (Some(compiled), error.map(failure_from_wgpu))
        }
        Ok(None) => (None, None),
        Err(()) => (Some(Err(Box::new(()) as _)), None),
      };
      let outcome = scoped(id, &finishing, || finish(compiled));
      let outcome = outcome.map(|(created, late)| {
        let failed = checked.or(failed).or(late);
        // A lost device resolves with the pipeline.
        (created, failed.filter(|_| !state::device_is_lost(id)))
      });
      settle_pipeline(scope, resolver, outcome);
    },
  );
  match promise {
    Ok(promise) => promise,
    Err(error) => js::promise_rejected(scope, error),
  }
}

/// Compiles with error scopes of the calling pool thread.
fn compile_scoped<W>(
  device: &wgpu::Device,
  compile: Box<dyn FnOnce() -> W + Send>,
) -> (std::thread::Result<W>, Option<wgpu::Error>) {
  let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
  let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
  let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
  let compiled =
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(compile));
  let validation = pollster::block_on(validation.pop());
  let internal = pollster::block_on(internal.pop());
  let memory = pollster::block_on(memory.pop());
  (compiled, validation.or(internal).or(memory))
}

/// The created pipeline and the error its scopes caught.
type PipelineOutcome<G> =
  Result<(Result<New<G>, OpError>, Option<ScopeFailure>), OpError>;

fn settle_pipeline<G>(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  outcome: PipelineOutcome<G>,
) where
  G: v8::cppgc::GarbageCollected + 'static,
{
  let settled = match outcome {
    Err(error) => js::promise_rejected(scope, error),
    Ok((Err(error), _)) if !is_operation_error(&error) => {
      js::promise_rejected(scope, error)
    }
    Ok((Err(error), failure)) => {
      let (message, reason) = pipeline_rejection(&error, failure.as_ref());
      reject_pipeline(scope, &message, reason)
    }
    Ok((Ok(_), Some(failure))) => {
      reject_pipeline(scope, failure.message(), failure.reason())
    }
    Ok((Ok(New(pipeline)), None)) => {
      let object = unsafe { yuzuko_core::op::wrap_instance(scope, pipeline) };
      let _ = resolver.resolve(scope, object.into());
      return;
    }
  };
  // Adopts the rejected promise.
  let settled = v8::Local::new(scope, &settled.0);
  let _ = resolver.resolve(scope, settled);
}

fn is_operation_error(error: &OpError) -> bool {
  matches!(error, OpError::Dom { name, .. } if name == "OperationError")
}

fn pipeline_rejection(
  error: &OpError,
  failure: Option<&ScopeFailure>,
) -> (String, &'static str) {
  if let Some(failure) = failure {
    return (failure.message().to_string(), failure.reason());
  }
  let message = match error {
    OpError::Dom { message, .. } => message.clone(),
    OpError::Type(message) | OpError::Range(message) => message.clone(),
    OpError::Thrown(_) => "The pipeline is invalid".to_string(),
  };
  (message, "validation")
}

fn reject_pipeline(
  scope: &mut v8::PinScope,
  message: &str,
  reason: &str,
) -> Js {
  match pipeline_error_value(scope, message, reason) {
    Some(error) => js::promise_rejected_value(scope, error),
    None => js::promise_rejected(
      scope,
      OpError::dom("OperationError", message.to_string()),
    ),
  }
}

fn pipeline_error_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  message: &str,
  reason: &str,
) -> Option<v8::Local<'s, v8::Value>> {
  let constructor = PIPELINE_ERROR
    .with(|slot| slot.borrow().as_ref().map(v8::Global::clone))?;
  let constructor = v8::Local::new(scope, &constructor);
  let message = v8::String::new(scope, message)?;
  let options = v8::Object::new(scope);
  let reason_key = v8::String::new(scope, "reason")?;
  let reason_value = v8::String::new(scope, reason)?;
  // Own data property. A setter on `Object.prototype` must not run.
  options.create_data_property(
    scope,
    reason_key.into(),
    reason_value.into(),
  )?;
  let arguments = [v8::Local::<v8::Value>::from(message), options.into()];
  constructor
    .new_instance(scope, &arguments)
    .map(v8::Local::from)
}

fn write_contents(
  scope: &mut v8::PinScope,
  data: v8::Local<v8::Value>,
  data_offset: Option<u64>,
  size: Option<u64>,
) -> Result<Vec<u8>, OpError> {
  copy_source(scope, data, data_offset, size, "writeBuffer")
}

/// Copies `data` the way `writeBuffer` does. `label` is the method name in
/// the type error. A range that does not fit, and a byte length that is not
/// a multiple of 4, are `OperationError`.
pub(crate) fn copy_source(
  scope: &mut v8::PinScope,
  data: v8::Local<v8::Value>,
  data_offset: Option<u64>,
  size: Option<u64>,
  label: &str,
) -> Result<Vec<u8>, OpError> {
  let bytes = yuzuko_winter::buffer_source(scope, data)?.ok_or_else(|| {
    OpError::type_(format!("{label} data must be an AllowSharedBufferSource"))
  })?;
  let element = source_element_size(data);
  let elements = (bytes.len() / element) as u64;
  let data_offset = data_offset.unwrap_or(0);
  if data_offset > elements {
    return Err(OpError::dom(
      "OperationError",
      "The write is outside the data",
    ));
  }
  let count = size.unwrap_or(elements - data_offset);
  let end = data_offset.checked_add(count).ok_or_else(|| {
    OpError::dom("OperationError", "The write is outside the data")
  })?;
  if end > elements {
    return Err(OpError::dom(
      "OperationError",
      "The write is outside the data",
    ));
  }
  let byte_len = (count as usize).saturating_mul(element);
  if !byte_len.is_multiple_of(4) {
    return Err(OpError::dom(
      "OperationError",
      "The write is outside the data",
    ));
  }
  let start = (data_offset as usize).saturating_mul(element);
  Ok(bytes[start..start + byte_len].to_vec())
}

fn source_element_size(value: v8::Local<v8::Value>) -> usize {
  if value.is_float64_array()
    || value.is_big_int64_array()
    || value.is_big_uint64_array()
  {
    8
  } else if value.is_float32_array()
    || value.is_uint32_array()
    || value.is_int32_array()
  {
    4
  } else if value.is_float16_array()
    || value.is_uint16_array()
    || value.is_int16_array()
  {
    2
  } else {
    1
  }
}

fn adapter_info_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let _ = gpu_parts()?;
  let object = v8::Object::new(scope);
  if let Some(prototype) = adapter_info_prototype(scope) {
    let _ = object.set_prototype(scope, prototype.into());
  }
  Ok(object)
}

fn adapter_info_prototype<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Object>> {
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, "GPUAdapterInfo")?;
  let constructor = global.get(scope, key.into())?;
  let constructor = v8::Local::<v8::Object>::try_from(constructor).ok()?;
  let prototype_key = v8::String::new(scope, "prototype")?;
  constructor
    .get(scope, prototype_key.into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
}

/// Attributes live on `GPUAdapterInfo.prototype`. A size of 0 is `undefined`,
/// which is how the CTS treats a subgroup size the adapter did not report.
fn install_adapter_info_getters(scope: &mut v8::PinScope) {
  let Some(proto) = adapter_info_prototype(scope) else {
    return;
  };
  for (index, name) in [
    "architecture",
    "description",
    "device",
    "isFallbackAdapter",
    "subgroupMaxSize",
    "subgroupMinSize",
    "vendor",
  ]
  .into_iter()
  .enumerate()
  {
    let Some(key) = v8::String::new(scope, name) else {
      continue;
    };
    let index = v8::Integer::new_from_unsigned(scope, index as u32);
    let Some(getter) = v8::Function::builder(adapter_info_getter)
      .length(0)
      .constructor_behavior(v8::ConstructorBehavior::Throw)
      .data(index.into())
      .build(scope)
    else {
      continue;
    };
    let Some(label) = v8::String::new(scope, &format!("get {name}")) else {
      continue;
    };
    getter.set_name(label);
    let get: v8::Local<v8::Value> = getter.into();
    let set: v8::Local<v8::Value> = v8::undefined(scope).into();
    let mut descriptor = v8::PropertyDescriptor::new_from_get_set(get, set);
    descriptor.set_enumerable(true);
    descriptor.set_configurable(true);
    let _ = proto.define_property(scope, key.into(), &descriptor);
  }
}

fn adapter_info_getter(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(index) = args.data().uint32_value(scope) else {
    OpException::throw(OpError::type_("The adapter info is unknown"), scope);
    return;
  };
  let info = match gpu_parts() {
    Ok((adapter, _, _)) => adapter.get_info(),
    Err(error) => {
      OpException::throw(error, scope);
      return;
    }
  };
  let hex = |id: u32| {
    if id == 0 {
      String::new()
    } else {
      format!("{id:04x}")
    }
  };
  let description = if info.name.is_empty() {
    info.driver_info
  } else {
    info.name
  };
  let value: v8::Local<v8::Value> = match index {
    0 => v8::String::new(scope, "").unwrap().into(),
    1 => v8::String::new(scope, &description).unwrap().into(),
    2 => v8::String::new(scope, &hex(info.device)).unwrap().into(),
    3 => v8::Boolean::new(scope, false).into(),
    4 => subgroup_size(scope, info.subgroup_max_size),
    5 => subgroup_size(scope, info.subgroup_min_size),
    _ => v8::String::new(scope, &hex(info.vendor)).unwrap().into(),
  };
  ret.set(value);
}

fn subgroup_size<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  size: u32,
) -> v8::Local<'s, v8::Value> {
  if size == 0 {
    v8::undefined(scope).into()
  } else {
    v8::Number::new(scope, f64::from(size)).into()
  }
}

/// A dedicated worker has its own device. Any other foreign thread must not
/// touch the process device.
fn foreign_process_device() -> bool {
  yuzuko_window::gpu_foreign() && !yuzuko_core::try_is_dedicated_worker()
}

fn gpu_parts() -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), OpError> {
  crate::worker_device::parts().ok_or_else(|| {
    OpError::dom("InvalidStateError", "The GPU adapter is unavailable")
  })
}

fn preferred_format() -> Result<&'static str, OpError> {
  if !state::ensure_adapter() {
    return Err(OpError::dom(
      "InvalidStateError",
      "No GPU adapter is available",
    ));
  }
  let backend = gpu_parts()?.0.get_info().backend;
  Ok(match backend {
    wgpu::Backend::Metal | wgpu::Backend::Dx12 | wgpu::Backend::Gl => {
      "bgra8unorm"
    }
    _ => "rgba8unorm",
  })
}

/// `Ok(Some)` is the process adapter at that feature level.
/// `Ok(None)` resolves `null`.
fn adapter_choice(
  scope: &mut v8::PinScope,
  options: Option<v8::Local<v8::Value>>,
) -> Result<Option<FeatureLevel>, OpError> {
  let Some(object) = dictionary(scope, options) else {
    return Ok(state::ensure_adapter().then_some(FeatureLevel::Core));
  };
  let mut level = FeatureLevel::Core;
  if let Some(value) = js::try_get(scope, object, "featureLevel")? {
    let value = v8::Local::new(scope, value);
    match js::string(scope, value)?.as_str() {
      "core" => {}
      "compatibility" => level = FeatureLevel::Compatibility,
      _ => return Err(OpError::type_("The feature level is invalid")),
    }
  }
  if let Some(value) = js::try_get(scope, object, "xrCompatible")? {
    let value = v8::Local::new(scope, value);
    if value.boolean_value(scope) {
      return Ok(None);
    }
  }
  if let Some(value) = js::try_get(scope, object, "forceFallbackAdapter")? {
    let value = v8::Local::new(scope, value);
    if value.boolean_value(scope) {
      return Ok(None);
    }
  }
  if !state::ensure_adapter() {
    return Ok(None);
  }
  if level == FeatureLevel::Compatibility {
    let limits = gpu_parts()?.1.limits();
    if !meets_compat_limits(&limits) {
      return Ok(None);
    }
  }
  Ok(Some(level))
}

fn queue_label_of(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<Option<String>, OpError> {
  let Some(value) = js::try_get(scope, descriptor, "defaultQueue")? else {
    return Ok(None);
  };
  let value = v8::Local::new(scope, value);
  if value.is_null() || !value.is_object() {
    return Err(OpError::type_("defaultQueue must be an object"));
  }
  let queue = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("defaultQueue must be an object"))?;
  let Some(label) = js::try_get(scope, queue, "label")? else {
    return Ok(None);
  };
  let label = v8::Local::new(scope, label);
  Ok(Some(js::string(scope, label)?))
}

fn dictionary<'a>(
  scope: &mut v8::PinScope,
  value: Option<v8::Local<'a, v8::Value>>,
) -> Option<v8::Local<'a, v8::Object>> {
  let value = value?;
  if value.is_null_or_undefined() {
    return None;
  }
  js::object(scope, value)
}

/// Names from `requiredFeatures` that the shared device supports.
fn accepted_features(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
  enabled: wgpu::Features,
  core_limits: bool,
) -> Result<Vec<String>, OpError> {
  let Some(value) = js::get(scope, descriptor, "requiredFeatures")? else {
    return Ok(Vec::new());
  };
  if value.is_null() {
    return Ok(Vec::new());
  }
  let mut names = Vec::new();
  for name in feature_sequence(scope, value)? {
    if names.iter().any(|existing| existing == &name) {
      continue;
    }
    // wgpu has no bit for this name. It is present when the shared device
    // meets the WebGPU core defaults.
    if name == "core-features-and-limits" {
      if !core_limits {
        return Err(OpError::type_(
          "Required features are not enabled on the shared device",
        ));
      }
      names.push(name);
      continue;
    }
    // wgpu names the formats `texture-format-16-bit-norm`. The WebGPU name
    // also enables `rg11b10ufloat-renderable`.
    if name == "texture-formats-tier1" {
      if !enabled.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
        || !enabled.contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
      {
        return Err(OpError::type_(
          "Required features are not enabled on the shared device",
        ));
      }
      names.push(name);
      if !names
        .iter()
        .any(|existing| existing == "rg11b10ufloat-renderable")
      {
        names.push("rg11b10ufloat-renderable".to_string());
      }
      continue;
    }
    // `subgroups` parses as a native wgpu feature. The WebGPU name is
    // accepted when the shared device supports subgroup operations.
    if name == "subgroups" {
      if !enabled.contains(wgpu::Features::SUBGROUP) {
        return Err(OpError::type_(
          "Required features are not enabled on the shared device",
        ));
      }
      names.push(name);
      continue;
    }
    let feature = name
      .parse::<wgpu::Features>()
      .map_err(|_| OpError::type_("The feature name is invalid"))?;
    // `external-texture` parses as a native wgpu feature. It is not a
    // WebGPU feature name, so a script cannot require it.
    if !wgpu::Features::all_webgpu_mask().contains(feature) {
      return Err(OpError::type_("The feature name is invalid"));
    }
    if !enabled.contains(feature) {
      return Err(OpError::type_(
        "Required features are not enabled on the shared device",
      ));
    }
    names.push(name);
  }
  Ok(names)
}

/// Feature-level defaults, then each own `requiredLimits` property that the
/// shared device can satisfy. A property inherited from `GPUSupportedLimits`
/// is not a request. `undefined` is not a request. A value that does not
/// improve on the default is ignored. An unknown name, a value better than
/// the adapter, or an alignment that is not a power of two below 2^32 rejects
/// `OperationError`. A value outside `GPUSize64` rejects `TypeError`.
/// Per-stage storage limits are then normalized for the device's features.
fn resolve_device_limits(
  scope: &mut v8::PinScope,
  descriptor: Option<v8::Local<v8::Object>>,
  limits: &wgpu::Limits,
  level: FeatureLevel,
  has_core: bool,
) -> Result<Vec<f64>, OpError> {
  let table = limit_table(limits);
  let mut values = Vec::with_capacity(table.len());
  for (name, advertised, lower_is_better) in &table {
    let ceiling = *advertised;
    let default = default_limit(name, level).unwrap_or(ceiling);
    let start = if *lower_is_better {
      default.max(ceiling)
    } else {
      default.min(ceiling)
    };
    values.push(start);
  }
  if let Some(descriptor) = descriptor
    && let Some(value) = js::get(scope, descriptor, "requiredLimits")?
  {
    let Some(requested) = js::object(scope, value) else {
      return Err(OpError::type_("requiredLimits must be an object"));
    };
    reject_unknown_limits(scope, requested, &table)?;
    for (index, (name, advertised, lower_is_better)) in table.iter().enumerate()
    {
      let Some(key) = v8::String::new(scope, name) else {
        continue;
      };
      match requested.has_own_property(scope, key.into()) {
        Some(true) => {}
        Some(false) => continue,
        None => return Err(OpError::type_("requiredLimits is not readable")),
      }
      let Some(value) = js::get(scope, requested, name)? else {
        continue;
      };
      // `GPUSize64` is `[EnforceRange] unsigned long long`, capped at
      // `2^53 − 1`. That conversion rejects before the limit check.
      let requested_limit = js::u64_value(scope, value)?;
      if *lower_is_better && !alignment_limit(requested_limit) {
        return Err(limit_rejected(name));
      }
      let number = requested_limit as f64;
      let ceiling = *advertised;
      let exceeds = if *lower_is_better {
        number < ceiling
      } else {
        number > ceiling
      };
      if exceeds {
        return Err(limit_rejected(name));
      }
      let improves = if *lower_is_better {
        number < values[index]
      } else {
        number > values[index]
      };
      if improves {
        values[index] = number;
      }
    }
  }
  normalize_stage_limits(&mut values, &table, has_core);
  Ok(values)
}

/// `max*PerShaderStage` is at least each stage limit. With
/// `core-features-and-limits`, the stage limits are raised to that value.
fn normalize_stage_limits(
  values: &mut [f64],
  table: &[(&str, f64, bool)],
  has_core: bool,
) {
  let raise = |values: &mut [f64], per: &str, vertex: &str, fragment: &str| {
    let Some(per) = limit_index(table, per) else {
      return;
    };
    let Some(vertex) = limit_index(table, vertex) else {
      return;
    };
    let Some(fragment) = limit_index(table, fragment) else {
      return;
    };
    let raised = values[per].max(values[vertex]).max(values[fragment]);
    values[per] = raised;
    if has_core {
      values[vertex] = raised;
      values[fragment] = raised;
    }
  };
  raise(
    values,
    "maxStorageBuffersPerShaderStage",
    "maxStorageBuffersInVertexStage",
    "maxStorageBuffersInFragmentStage",
  );
  raise(
    values,
    "maxStorageTexturesPerShaderStage",
    "maxStorageTexturesInVertexStage",
    "maxStorageTexturesInFragmentStage",
  );
}

fn limit_rejected(name: &str) -> OpError {
  OpError::dom(
    "OperationError",
    format!("The required limit {name} is not supported"),
  )
}

/// Alignment-class limits are powers of two below 2^32.
fn alignment_limit(value: u64) -> bool {
  value < (1_u64 << 32) && value.is_power_of_two()
}

/// An own name that is not a supported limit rejects `OperationError`.
/// `undefined` is not a request, including for an unknown name.
fn reject_unknown_limits(
  scope: &mut v8::PinScope,
  requested: v8::Local<v8::Object>,
  table: &[(&str, f64, bool)],
) -> Result<(), OpError> {
  let args = v8::GetPropertyNamesArgsBuilder::new()
    .property_filter(v8::PropertyFilter::SKIP_SYMBOLS)
    .key_conversion(v8::KeyConversionMode::ConvertToString)
    .build();
  let names = {
    v8::tc_scope!(let tc, scope);
    match requested.get_own_property_names(tc, args) {
      Some(names) => Ok(v8::Global::new(tc, names)),
      None => Err(match tc.exception() {
        Some(thrown) => OpError::thrown(tc, thrown),
        None => OpError::type_("requiredLimits is not readable"),
      }),
    }
  }?;
  let names = v8::Local::new(scope, names);
  for index in 0..names.length() {
    let key = js::read_index(scope, names, index)?;
    let name = js::string(scope, key)?;
    if table.iter().any(|(known, _, _)| *known == name) {
      continue;
    }
    if js::get(scope, requested, &name)?.is_none() {
      continue;
    }
    return Err(limit_rejected(&name));
  }
  Ok(())
}

fn limit_index(table: &[(&str, f64, bool)], name: &str) -> Option<usize> {
  table.iter().position(|(entry, _, _)| *entry == name)
}

/// Copy the reported texture and vertex-buffer limits onto the shared limits.
fn overlay_reported(base: &wgpu::Limits, reported: &[f64]) -> wgpu::Limits {
  let mut limits = base.clone();
  let table = limit_table(base);
  let value = |name: &str| -> Option<u32> {
    let index = limit_index(&table, name)?;
    let number = *reported.get(index)?;
    if number.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&number) {
      Some(number as u32)
    } else {
      None
    }
  };
  if let Some(value) = value("maxTextureDimension1D") {
    limits.max_texture_dimension_1d = value;
  }
  if let Some(value) = value("maxTextureDimension2D") {
    limits.max_texture_dimension_2d = value;
  }
  if let Some(value) = value("maxTextureDimension3D") {
    limits.max_texture_dimension_3d = value;
  }
  if let Some(value) = value("maxTextureArrayLayers") {
    limits.max_texture_array_layers = value;
  }
  if let Some(value) = value("maxVertexBuffers") {
    limits.max_vertex_buffers = value;
  }
  limits
}

fn reported_max_buffer_size(values: &[f64], limits: &wgpu::Limits) -> f64 {
  limit_table(limits)
    .iter()
    .position(|(name, _, _)| *name == "maxBufferSize")
    .and_then(|index| values.get(index).copied())
    .unwrap_or(268_435_456.0)
}

/// The limit `device.limits` reports. A core device may store a higher wgpu
/// limit than this value.
pub(crate) fn reported_limit_named(
  id: u64,
  name: &str,
) -> Result<u32, OpError> {
  let table = limit_table(&wgpu::Limits::default());
  let index = limit_index(&table, name)
    .ok_or_else(|| OpError::type_("The limit is unknown"))?;
  let number = state::reported_limit(id, index)?;
  if number.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&number) {
    Ok(number as u32)
  } else {
    Ok(0)
  }
}

fn reported_limit_u32(
  values: &[f64],
  limits: &wgpu::Limits,
  name: &str,
) -> u32 {
  limit_table(limits)
    .iter()
    .position(|(entry, _, _)| *entry == name)
    .and_then(|index| values.get(index).copied())
    .and_then(|number| {
      if number.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&number) {
        Some(number as u32)
      } else {
        None
      }
    })
    .unwrap_or(0)
}

fn meets_core_limits(limits: &wgpu::Limits) -> bool {
  meets_level_limits(limits, FeatureLevel::Core)
}

fn meets_compat_limits(limits: &wgpu::Limits) -> bool {
  meets_level_limits(limits, FeatureLevel::Compatibility)
}

fn meets_level_limits(limits: &wgpu::Limits, level: FeatureLevel) -> bool {
  limit_table(limits)
    .iter()
    .all(|(name, advertised, lower_is_better)| {
      let Some(default) = default_limit(name, level) else {
        return true;
      };
      if *lower_is_better {
        *advertised <= default
      } else {
        *advertised >= default
      }
    })
}

fn default_limit(name: &str, level: FeatureLevel) -> Option<f64> {
  if level == FeatureLevel::Compatibility
    && let Some(value) = compat_default(name)
  {
    return Some(value);
  }
  core_default(name)
}

/// Compatibility Mode defaults that differ from the core defaults.
fn compat_default(name: &str) -> Option<f64> {
  Some(match name {
    "maxTextureDimension1D" | "maxTextureDimension2D" => 4096.0,
    "maxStorageBuffersInFragmentStage" => 4.0,
    "maxStorageBuffersInVertexStage" | "maxStorageTexturesInVertexStage" => 0.0,
    "maxUniformBufferBindingSize" => 16384.0,
    "maxInterStageShaderVariables" => 15.0,
    "maxColorAttachments" => 4.0,
    "maxComputeInvocationsPerWorkgroup"
    | "maxComputeWorkgroupSizeX"
    | "maxComputeWorkgroupSizeY" => 128.0,
    _ => return None,
  })
}

fn core_default(name: &str) -> Option<f64> {
  Some(match name {
    "maxTextureDimension1D" | "maxTextureDimension2D" => 8192.0,
    "maxTextureDimension3D" => 2048.0,
    "maxTextureArrayLayers" => 256.0,
    "maxBindGroups" => 4.0,
    "maxBindGroupsPlusVertexBuffers" => 24.0,
    "maxBindingsPerBindGroup" => 1000.0,
    "maxDynamicUniformBuffersPerPipelineLayout" => 8.0,
    "maxDynamicStorageBuffersPerPipelineLayout" => 4.0,
    "maxSampledTexturesPerShaderStage" | "maxSamplersPerShaderStage" => 16.0,
    "maxStorageBuffersPerShaderStage"
    | "maxStorageBuffersInVertexStage"
    | "maxStorageBuffersInFragmentStage" => 8.0,
    "maxStorageTexturesPerShaderStage"
    | "maxStorageTexturesInVertexStage"
    | "maxStorageTexturesInFragmentStage" => 4.0,
    "maxUniformBuffersPerShaderStage" => 12.0,
    "maxUniformBufferBindingSize" => 65536.0,
    "maxStorageBufferBindingSize" => 134_217_728.0,
    "minUniformBufferOffsetAlignment" | "minStorageBufferOffsetAlignment" => {
      256.0
    }
    "maxVertexBuffers" => 8.0,
    "maxBufferSize" => 268_435_456.0,
    "maxVertexAttributes" | "maxInterStageShaderVariables" => 16.0,
    "maxVertexBufferArrayStride" => 2048.0,
    "maxColorAttachments" => 8.0,
    "maxColorAttachmentBytesPerSample" => 32.0,
    "maxComputeWorkgroupStorageSize" => 16384.0,
    "maxComputeInvocationsPerWorkgroup"
    | "maxComputeWorkgroupSizeX"
    | "maxComputeWorkgroupSizeY" => 256.0,
    "maxComputeWorkgroupSizeZ" => 64.0,
    "maxComputeWorkgroupsPerDimension" => 65535.0,
    "maxImmediateSize" => 0.0,
    _ => return None,
  })
}

fn limit_table(limits: &wgpu::Limits) -> Vec<(&'static str, f64, bool)> {
  vec![
    (
      "maxTextureDimension1D",
      f64::from(limits.max_texture_dimension_1d),
      false,
    ),
    (
      "maxTextureDimension2D",
      f64::from(limits.max_texture_dimension_2d),
      false,
    ),
    (
      "maxTextureDimension3D",
      f64::from(limits.max_texture_dimension_3d),
      false,
    ),
    (
      "maxTextureArrayLayers",
      f64::from(limits.max_texture_array_layers),
      false,
    ),
    ("maxBindGroups", f64::from(limits.max_bind_groups), false),
    (
      "maxBindGroupsPlusVertexBuffers",
      f64::from(limits.max_bind_groups_plus_vertex_buffers),
      false,
    ),
    (
      "maxBindingsPerBindGroup",
      f64::from(limits.max_bindings_per_bind_group),
      false,
    ),
    (
      "maxDynamicUniformBuffersPerPipelineLayout",
      f64::from(limits.max_dynamic_uniform_buffers_per_pipeline_layout),
      false,
    ),
    (
      "maxDynamicStorageBuffersPerPipelineLayout",
      f64::from(limits.max_dynamic_storage_buffers_per_pipeline_layout),
      false,
    ),
    (
      "maxSampledTexturesPerShaderStage",
      f64::from(limits.max_sampled_textures_per_shader_stage),
      false,
    ),
    (
      "maxSamplersPerShaderStage",
      f64::from(limits.max_samplers_per_shader_stage),
      false,
    ),
    (
      "maxStorageBuffersPerShaderStage",
      f64::from(limits.max_storage_buffers_per_shader_stage),
      false,
    ),
    (
      "maxStorageBuffersInVertexStage",
      f64::from(limits.max_storage_buffers_per_shader_stage),
      false,
    ),
    (
      "maxStorageBuffersInFragmentStage",
      f64::from(limits.max_storage_buffers_per_shader_stage),
      false,
    ),
    (
      "maxStorageTexturesPerShaderStage",
      f64::from(limits.max_storage_textures_per_shader_stage),
      false,
    ),
    (
      "maxStorageTexturesInVertexStage",
      f64::from(limits.max_storage_textures_per_shader_stage),
      false,
    ),
    (
      "maxStorageTexturesInFragmentStage",
      f64::from(limits.max_storage_textures_per_shader_stage),
      false,
    ),
    (
      "maxUniformBuffersPerShaderStage",
      f64::from(limits.max_uniform_buffers_per_shader_stage),
      false,
    ),
    (
      "maxUniformBufferBindingSize",
      limits.max_uniform_buffer_binding_size as f64,
      false,
    ),
    (
      "maxStorageBufferBindingSize",
      limits.max_storage_buffer_binding_size as f64,
      false,
    ),
    (
      "maxVertexBuffers",
      f64::from(limits.max_vertex_buffers),
      false,
    ),
    ("maxBufferSize", limits.max_buffer_size as f64, false),
    (
      "maxVertexAttributes",
      f64::from(limits.max_vertex_attributes),
      false,
    ),
    (
      "maxVertexBufferArrayStride",
      f64::from(limits.max_vertex_buffer_array_stride),
      false,
    ),
    (
      "maxInterStageShaderVariables",
      f64::from(limits.max_inter_stage_shader_variables),
      false,
    ),
    (
      "maxColorAttachments",
      f64::from(limits.max_color_attachments),
      false,
    ),
    (
      "maxColorAttachmentBytesPerSample",
      f64::from(limits.max_color_attachment_bytes_per_sample),
      false,
    ),
    (
      "maxComputeWorkgroupStorageSize",
      f64::from(limits.max_compute_workgroup_storage_size),
      false,
    ),
    (
      "maxComputeInvocationsPerWorkgroup",
      f64::from(limits.max_compute_invocations_per_workgroup),
      false,
    ),
    (
      "maxComputeWorkgroupSizeX",
      f64::from(limits.max_compute_workgroup_size_x),
      false,
    ),
    (
      "maxComputeWorkgroupSizeY",
      f64::from(limits.max_compute_workgroup_size_y),
      false,
    ),
    (
      "maxComputeWorkgroupSizeZ",
      f64::from(limits.max_compute_workgroup_size_z),
      false,
    ),
    (
      "maxComputeWorkgroupsPerDimension",
      f64::from(limits.max_compute_workgroups_per_dimension),
      false,
    ),
    (
      "maxImmediateSize",
      f64::from(limits.max_immediate_size),
      false,
    ),
    (
      "minUniformBufferOffsetAlignment",
      f64::from(limits.min_uniform_buffer_offset_alignment),
      true,
    ),
    (
      "minStorageBufferOffsetAlignment",
      f64::from(limits.min_storage_buffer_offset_alignment),
      true,
    ),
  ]
}

fn limits_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  device_id: u64,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let template = isolate_object_template(scope);
  if !template.set_internal_field_count(1) {
    return Err(OpError::type_("The GPU limits are unavailable"));
  }
  let Some(object) = template.new_instance(scope) else {
    return Err(OpError::type_("The GPU limits are unavailable"));
  };
  let bits = usize::try_from(device_id)
    .map_err(|_| OpError::type_("The GPU limits are unavailable"))?;
  let external = isolate_external(scope, bits as *mut std::ffi::c_void);
  if !object.set_internal_field(0, external.into()) {
    return Err(OpError::type_("The GPU limits are unavailable"));
  }
  if let Some(prototype) = limits_prototype(scope) {
    let _ = object.set_prototype(scope, prototype.into());
  }
  Ok(object)
}

/// `ObjectTemplate::new` and `External::new` take a scope whose context
/// parameter is `()`. That parameter is `PhantomData`. A context scope has
/// the same layout, and both constructors only read the isolate pointer.
fn isolate_object_template<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::ObjectTemplate> {
  let scope: &v8::PinScope<'_, '_, ()> = unsafe { std::mem::transmute(scope) };
  v8::ObjectTemplate::new(scope)
}

fn isolate_external<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: *mut std::ffi::c_void,
) -> v8::Local<'s, v8::External> {
  let scope: &v8::PinScope<'_, '_, ()> = unsafe { std::mem::transmute(scope) };
  v8::External::new(scope, value)
}

fn limits_prototype<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Object>> {
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, "GPUSupportedLimits")?;
  let constructor = global.get(scope, key.into())?;
  let constructor = v8::Local::<v8::Object>::try_from(constructor).ok()?;
  let prototype_key = v8::String::new(scope, "prototype")?;
  constructor
    .get(scope, prototype_key.into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
}

fn features_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  features: wgpu::Features,
  core_limits: bool,
) -> v8::Local<'s, v8::Object> {
  let mut names = Vec::new();
  let web = features & wgpu::Features::all_webgpu_mask();
  for feature in web.iter() {
    let Some(name) = feature.as_str() else {
      continue;
    };
    names.push(name.to_string());
  }
  if features.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    && features.contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
  {
    names.push("texture-formats-tier1".to_string());
  }
  if features.contains(wgpu::Features::SUBGROUP) {
    names.push("subgroups".to_string());
  }
  if core_limits {
    names.push("core-features-and-limits".to_string());
  }
  yuzuko_core::readonly_string_set(scope, "GPUSupportedFeatures", &names)
    .expect("GPUSupportedFeatures")
}

fn device_features_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if let Some(names) = state::feature_names(id)? {
    return Ok(feature_name_set(scope, &names));
  }
  let device = state::wgpu_device(id)?;
  Ok(features_object(
    scope,
    device.features(),
    state::has_core_features(id),
  ))
}

fn feature_name_set<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  names: &[String],
) -> v8::Local<'s, v8::Object> {
  yuzuko_core::readonly_string_set(scope, "GPUSupportedFeatures", names)
    .expect("GPUSupportedFeatures")
}

/// Limit attributes are enumerable getters on the prototype. Each limits
/// object stores a device id in an internal field. Id 0 reads the shared
/// device. Any other id reads the limits stored for that device.
fn install_limit_getters(scope: &mut v8::PinScope) {
  let Some(proto) = limits_prototype(scope) else {
    return;
  };
  for (index, (name, _, _)) in limit_table(&wgpu::Limits::default())
    .into_iter()
    .enumerate()
  {
    let Some(key) = v8::String::new(scope, name) else {
      continue;
    };
    let index = v8::Integer::new_from_unsigned(scope, index as u32);
    let Some(getter) = v8::Function::builder(limit_getter)
      .length(0)
      .constructor_behavior(v8::ConstructorBehavior::Throw)
      .data(index.into())
      .build(scope)
    else {
      continue;
    };
    let Some(label) = v8::String::new(scope, &format!("get {name}")) else {
      continue;
    };
    getter.set_name(label);
    let get: v8::Local<v8::Value> = getter.into();
    let set: v8::Local<v8::Value> = v8::undefined(scope).into();
    let mut descriptor = v8::PropertyDescriptor::new_from_get_set(get, set);
    descriptor.set_enumerable(true);
    descriptor.set_configurable(true);
    let _ = proto.define_property(scope, key.into(), &descriptor);
  }
}

fn limit_getter(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(index) = args.data().uint32_value(scope) else {
    OpException::throw(OpError::type_("The limit is unknown"), scope);
    return;
  };
  let object = args.this();
  let Some(field) = object.get_internal_field(scope, 0) else {
    OpException::throw(OpError::type_("Illegal invocation"), scope);
    return;
  };
  let Ok(external) = v8::Local::<v8::External>::try_from(field) else {
    OpException::throw(OpError::type_("Illegal invocation"), scope);
    return;
  };
  let id = external.value() as usize as u64;
  let value = if id == 0 {
    adapter_limit(index as usize)
  } else {
    state::reported_limit(id, index as usize)
  };
  match value {
    Ok(value) => ret.set(v8::Number::new(scope, value).into()),
    Err(error) => OpException::throw(error, scope),
  }
}

fn adapter_limit(index: usize) -> Result<f64, OpError> {
  let (_, device, _) = gpu_parts()?;
  limit_table(&device.limits())
    .get(index)
    .map(|(_, value, _)| *value)
    .ok_or_else(|| OpError::type_("The limit is unknown"))
}

fn language_features<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Object> {
  yuzuko_core::readonly_string_set(
    scope,
    "WGSLLanguageFeatures",
    &[
      "readonly_and_readwrite_storage_textures",
      "packed_4x8_integer_dot_product",
      "pointer_composite_access",
    ],
  )
  .expect("WGSLLanguageFeatures")
}

fn device_member<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  id: u64,
  kind: state::CachedObject,
  create: impl FnOnce(
    &mut v8::PinScope<'s, '_>,
  ) -> Result<v8::Local<'s, v8::Object>, OpError>,
) -> Result<Js, OpError> {
  if let Some(cached) = state::cached_object(id, kind)? {
    return Ok(object_js(scope, &cached));
  }
  let object = create(scope)?;
  let stored = state::store_cached(id, kind, v8::Global::new(scope, object))?;
  Ok(object_js(scope, &stored))
}

fn object_js(scope: &mut v8::PinScope, object: &v8::Global<v8::Object>) -> Js {
  let local = v8::Local::new(scope, object);
  let value: v8::Local<v8::Value> = local.into();
  Js(v8::Global::new(scope, value))
}

fn recalled_js(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Object>>>,
) -> Option<Js> {
  let local = {
    let borrowed = slot.borrow();
    let reference = borrowed.as_ref()?;
    yuzuko_core::op::traced_local(scope, reference)?
  };
  let value: v8::Local<v8::Value> = local.into();
  Some(Js(v8::Global::new(scope, value)))
}

fn remember_js(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Object>>>,
  object: v8::Local<v8::Object>,
) -> Js {
  *slot.borrow_mut() = Some(yuzuko_core::op::traced(scope, object));
  let value: v8::Local<v8::Value> = object.into();
  Js(v8::Global::new(scope, value))
}

fn trace_slot(
  slot: &RefCell<Option<v8::TracedReference<v8::Object>>>,
  visitor: &mut v8::cppgc::Visitor,
) {
  if let Ok(slot) = slot.try_borrow()
    && let Some(reference) = slot.as_ref()
  {
    visitor.trace(reference);
  }
}

fn feature_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<String>, OpError> {
  let Some(object) = value.to_object(scope) else {
    return Err(OpError::type_("requiredFeatures must be a sequence"));
  };
  let symbol = v8::Symbol::get_iterator(scope);
  let Some(method) = object.get(scope, symbol.into()) else {
    return Err(OpError::type_("requiredFeatures must be a sequence"));
  };
  let Ok(method) = v8::Local::<v8::Function>::try_from(method) else {
    return Err(OpError::type_("requiredFeatures must be a sequence"));
  };
  let Some(iterator) = method.call(scope, object.into(), &[]) else {
    return Err(OpError::type_("requiredFeatures must be a sequence"));
  };
  let Ok(iterator) = v8::Local::<v8::Object>::try_from(iterator) else {
    return Err(OpError::type_("requiredFeatures must be a sequence"));
  };
  let next_key = v8::String::new(scope, "next").unwrap();
  let done_key = v8::String::new(scope, "done").unwrap();
  let value_key = v8::String::new(scope, "value").unwrap();
  let mut names = Vec::new();
  loop {
    let Some(next) = iterator.get(scope, next_key.into()) else {
      return Err(OpError::type_("requiredFeatures must be a sequence"));
    };
    let Ok(next) = v8::Local::<v8::Function>::try_from(next) else {
      return Err(OpError::type_("requiredFeatures must be a sequence"));
    };
    let Some(step) = next.call(scope, iterator.into(), &[]) else {
      return Err(OpError::type_("requiredFeatures must be a sequence"));
    };
    let Ok(step) = v8::Local::<v8::Object>::try_from(step) else {
      return Err(OpError::type_("requiredFeatures must be a sequence"));
    };
    let done = step
      .get(scope, done_key.into())
      .is_some_and(|done| done.boolean_value(scope));
    if done {
      return Ok(names);
    }
    if names.len() == 1024 {
      return Err(OpError::type_("requiredFeatures must be a sequence"));
    }
    let Some(item) = step.get(scope, value_key.into()) else {
      return Err(OpError::type_("requiredFeatures must be a sequence"));
    };
    names.push(js::string(scope, item)?);
  }
}

pub(crate) fn dispatch_uncaptured(
  scope: &mut v8::PinScope,
  kind: state::UncapturedKind,
  message: String,
) {
  let ids = state::wrapper_ids();
  if ids.is_empty() {
    eprintln!("yuzuko: uncaptured WebGPU error: {message}");
    return;
  }
  let mut delivered = false;
  for id in ids {
    let Some(target) = state::wrapper_local(scope, id) else {
      continue;
    };
    let error = gpu_error_object(scope, kind, message.clone());
    let event = GpuUncapturedErrorEvent {
      base: Event::new("uncapturederror", false, false, false, true),
      error: yuzuko_core::op::traced(scope, error),
    };
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
    define_is_trusted(scope, object);
    let _ = dispatch(scope, target, object);
    delivered = true;
  }
  if !delivered {
    eprintln!("yuzuko: uncaptured WebGPU error: {message}");
  }
}

fn gpu_error_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  kind: state::UncapturedKind,
  message: String,
) -> v8::Local<'s, v8::Object> {
  unsafe {
    match kind {
      state::UncapturedKind::OutOfMemory => {
        yuzuko_core::op::wrap_instance(scope, GpuOutOfMemoryError { message })
      }
      state::UncapturedKind::Internal => {
        yuzuko_core::op::wrap_instance(scope, GpuInternalError { message })
      }
      state::UncapturedKind::Validation => {
        yuzuko_core::op::wrap_instance(scope, GpuValidationError { message })
      }
    }
  }
}

fn gpu_error_argument<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if args.length() < 2 {
    return Err(OpError::type_("GPUUncapturedErrorEvent requires an error"));
  }
  let init = args.get(1);
  let Ok(init) = v8::Local::<v8::Object>::try_from(init) else {
    return Err(OpError::type_("GPUUncapturedErrorEvent requires an error"));
  };
  let Some(error) = js::get(scope, init, "error")? else {
    return Err(OpError::type_("GPUUncapturedErrorEvent requires an error"));
  };
  if error.is_null_or_undefined() {
    return Err(OpError::type_("GPUUncapturedErrorEvent requires an error"));
  }
  let Ok(error) = v8::Local::<v8::Object>::try_from(error) else {
    return Err(OpError::type_(
      "GPUUncapturedErrorEvent requires a GPUError",
    ));
  };
  if !is_gpu_error(scope, error) {
    return Err(OpError::type_(
      "GPUUncapturedErrorEvent requires a GPUError",
    ));
  }
  Ok(yuzuko_core::op::root(scope, error))
}

fn is_gpu_error(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> bool {
  unsafe {
    if yuzuko_core::op::host_ref::<GpuValidationError>(scope, object).is_some()
    {
      return true;
    }
    if yuzuko_core::op::host_ref::<GpuOutOfMemoryError>(scope, object).is_some()
    {
      return true;
    }
    yuzuko_core::op::host_ref::<GpuInternalError>(scope, object).is_some()
  }
}

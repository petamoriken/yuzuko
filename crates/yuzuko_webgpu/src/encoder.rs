//! Command encoders. Passes record commands and replay them on end.
//! A render bundle records the same way and builds the wgpu encoder in
//! `finish`, because `RenderBundleEncoder` cannot be stored across calls.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use yuzuko_core::op::{New, OpError};
use yuzuko_macros::op;

use crate::js;
use crate::label::ObjectLabel;
use crate::resource::{self, QueryKind};
use crate::state::Handle;

static NEXT_ENCODER: AtomicU64 = AtomicU64::new(1);
static NEXT_BUNDLE: AtomicU64 = AtomicU64::new(1);
/// Finished command buffers that still hold a wgpu command buffer.
/// Metal stops creating command buffers after 4096 are unsubmitted, and
/// validation errors then disappear. Collection runs before that.
static LIVE_COMMAND_BUFFERS: AtomicUsize = AtomicUsize::new(0);
static LAST_COMMAND_BUFFER_COLLECT: AtomicUsize = AtomicUsize::new(0);
const COMMAND_BUFFER_COLLECT_AT: usize = 3072;

struct EncoderSlot {
  encoder: Option<wgpu::CommandEncoder>,
  pass: Option<OpenPass>,
  features: wgpu::Features,
  device_id: u64,
  invalid: bool,
  submit_destroyed: bool,
  /// Textures attached to a render pass. `submit` rejects the buffer when
  /// any of them is destroyed, including a destroy that happens after `finish`.
  destroyed: Vec<Arc<AtomicBool>>,
  /// Buffers copied by this encoder. `submit` rejects the command buffer
  /// when one of them is pending or mapped, including a map that starts
  /// after `finish`.
  map_in_use: Vec<Arc<AtomicBool>>,
  /// Replay panicked because the shared device was already lost. `finish`
  /// must not turn that into a validation error.
  device_lost: bool,
  /// `pushDebugGroup` depth. An empty `popDebugGroup` invalidates the encoder.
  debug_depth: u32,
  max_texture_dimension_2d: u32,
  max_vertex_buffers: u32,
}

enum OpenPass {
  // `PassRecord` holds every command of the pass. Boxing it keeps this enum
  // from carrying that record in the compute variant.
  Render(Box<PassRecord>),
  Compute(ComputeRecord),
}

/// Whether each `first..first + count` range fits in `u32`. wgpu takes
/// `Range<u32>`, so a range past `u32::MAX` cannot be recorded.
fn ranges_fit(ranges: &[(u32, u32)]) -> bool {
  ranges
    .iter()
    .all(|(first, count)| first.checked_add(*count).is_some())
}

impl PassCommand {
  fn ranges_fit(&self) -> bool {
    match self {
      Self::Draw {
        vertices,
        instances,
        first_vertex,
        first_instance,
      } => {
        ranges_fit(&[(*first_vertex, *vertices), (*first_instance, *instances)])
      }
      Self::DrawIndexed {
        indices,
        instances,
        first_index,
        first_instance,
        ..
      } => {
        ranges_fit(&[(*first_index, *indices), (*first_instance, *instances)])
      }
      _ => true,
    }
  }
}

struct PassRecord {
  colors: Vec<Option<ColorTarget>>,
  depth: Option<DepthTarget>,
  occlusion: Option<wgpu::QuerySet>,
  occlusion_open: bool,
  timestamps: Option<TimestampWrite>,
  commands: Vec<PassCommand>,
  /// Texture bindings from every `setBindGroup` in this pass, including a
  /// group replaced at the same index. `executeBundles` appends the bundle's
  /// bindings. The scope ends when the pass ends.
  texture_uses: Vec<resource::TextureUse>,
  max_draws: u64,
  draws: u64,
  draws_exceeded: bool,
  invalid: bool,
  /// Indices available from the last `setIndexBuffer`. `None` is unset.
  /// `Some(0)` is an empty binding, which wgpu cannot store.
  index_elements: Option<u64>,
}

struct ColorTarget {
  view: wgpu::TextureView,
  resolve: Option<wgpu::TextureView>,
  clear: Option<wgpu::Color>,
  store: bool,
  depth_slice: Option<u32>,
  view_destroyed: Arc<AtomicBool>,
  resolve_destroyed: Option<Arc<AtomicBool>>,
  view_device: u64,
  resolve_device: Option<u64>,
  /// The color view or its resolve target failed `createView`.
  invalid: bool,
}

struct DepthTarget {
  view: wgpu::TextureView,
  depth_ops: Option<wgpu::Operations<f32>>,
  stencil_ops: Option<wgpu::Operations<u32>>,
  destroyed: Arc<AtomicBool>,
  device_id: u64,
  /// The attachment's `depthReadOnly` and `stencilReadOnly`, including an
  /// aspect the format does not have. `executeBundles` compares these with
  /// the bundle descriptor, not with the value wgpu stores.
  depth_read_only: bool,
  stencil_read_only: bool,
  /// Load and store do not match the read-only flag for an aspect the
  /// format has, the view is invalid, or `depthClearValue` is unusable.
  /// `beginRenderPass` still returns; `finish` reports it.
  ops_invalid: bool,
}

struct TimestampWrite {
  query_set: wgpu::QuerySet,
  device_id: u64,
  beginning: Option<u32>,
  end: Option<u32>,
}

enum PassCommand {
  Pipeline(
    wgpu::RenderPipeline,
    Arc<[Option<resource::VertexStep>]>,
    Option<u32>,
  ),
  Vertex {
    slot: u32,
    buffer: Option<wgpu::Buffer>,
    offset: u64,
    size: Option<u64>,
  },
  Index {
    buffer: wgpu::Buffer,
    format: wgpu::IndexFormat,
    offset: u64,
    size: Option<u64>,
  },
  Bind {
    index: u32,
    group: Option<wgpu::BindGroup>,
    offsets: Vec<u32>,
  },
  Draw {
    vertices: u32,
    instances: u32,
    first_vertex: u32,
    first_instance: u32,
  },
  DrawIndexed {
    indices: u32,
    instances: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
  },
  DrawIndirect {
    buffer: wgpu::Buffer,
    offset: u64,
  },
  DrawIndexedIndirect {
    buffer: wgpu::Buffer,
    offset: u64,
  },
  BeginOcclusion(u32),
  EndOcclusion,
  Bundles {
    bundles: Vec<wgpu::RenderBundle>,
    /// Pipelines the bundles bind. Replayed before `execute_bundles` so a
    /// stencil reference recorded on the pass reaches the backend. wgpu sends
    /// that reference only when the pass's current pipeline reads it, and a
    /// bundle sets its pipeline on the encoder directly.
    pipelines: Vec<wgpu::RenderPipeline>,
  },
  Viewport {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
  },
  Scissor {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
  },
  PushDebug(String),
  PopDebug,
  Marker(String),
  WriteTimestamp {
    query_set: wgpu::QuerySet,
    index: u32,
  },
  BlendConstant(wgpu::Color),
  StencilReference(u32),
  Immediates {
    offset: u32,
    data: Vec<u8>,
  },
}

struct ComputeRecord {
  timestamps: Option<TimestampWrite>,
  commands: Vec<ComputeCommand>,
  invalid: bool,
  /// Texture bindings of the group currently set at each index. One
  /// dispatch is one usage scope, so a later group at that index replaces
  /// the earlier one. An index past [`TRACKED_BIND_GROUPS`] is not stored.
  bind_textures: Vec<Vec<resource::TextureUse>>,
}

/// Bind-group indices a dispatch can use. A caller-supplied index past this
/// is not allocated into the usage list.
const TRACKED_BIND_GROUPS: usize = 32;

enum ComputeCommand {
  Pipeline(wgpu::ComputePipeline, Option<u32>),
  Bind {
    index: u32,
    group: Option<wgpu::BindGroup>,
    offsets: Vec<u32>,
  },
  Dispatch {
    x: u32,
    y: u32,
    z: u32,
  },
  DispatchIndirect {
    buffer: wgpu::Buffer,
    offset: u64,
  },
  PushDebug(String),
  PopDebug,
  Marker(String),
  WriteTimestamp {
    query_set: wgpu::QuerySet,
    index: u32,
  },
  Immediates {
    offset: u32,
    data: Vec<u8>,
  },
}

struct BundleSlot {
  device: wgpu::Device,
  device_id: u64,
  colors: Vec<Option<wgpu::TextureFormat>>,
  depth: Option<wgpu::RenderBundleDepthStencil>,
  sample_count: u32,
  commands: Vec<BundleCommand>,
  /// Bindings join the render pass that executes the bundle. Encoding them
  /// does not open a usage scope.
  texture_uses: Vec<resource::TextureUse>,
  invalid: bool,
  /// Descriptor flags when the bundle has a depth-stencil format. `None`
  /// when it does not. A missing aspect stays at the descriptor value;
  /// wgpu still records that aspect as read-only so the encoder can be built.
  depth_read_only: Option<bool>,
  stencil_read_only: Option<bool>,
  max_vertex_buffers: u32,
  /// `pushDebugGroup` depth. An empty pop, or a group left open at `finish`,
  /// invalidates the bundle. wgpu 30's bundle encoder has no debug commands.
  debug_depth: u32,
}

enum BundleCommand {
  Pipeline(
    wgpu::RenderPipeline,
    Arc<[Option<resource::VertexStep>]>,
    Option<u32>,
  ),
  Vertex {
    slot: u32,
    buffer: Option<wgpu::Buffer>,
    offset: u64,
    size: Option<u64>,
  },
  Index {
    buffer: wgpu::Buffer,
    format: wgpu::IndexFormat,
    offset: u64,
    size: Option<u64>,
  },
  Bind {
    index: u32,
    group: Option<wgpu::BindGroup>,
    offsets: Vec<u32>,
  },
  Draw {
    vertices: u32,
    instances: u32,
    first_vertex: u32,
    first_instance: u32,
  },
  DrawIndexed {
    indices: u32,
    instances: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
  },
  DrawIndirect {
    buffer: wgpu::Buffer,
    offset: u64,
  },
  DrawIndexedIndirect {
    buffer: wgpu::Buffer,
    offset: u64,
  },
  Immediates {
    offset: u32,
    data: Vec<u8>,
  },
  PushDebug(String),
  PopDebug,
  Marker(String),
}

std::thread_local! {
  static ENCODERS: RefCell<std::collections::HashMap<u64, EncoderSlot>> =
    RefCell::new(std::collections::HashMap::new());
  static BUNDLES: RefCell<std::collections::HashMap<u64, BundleSlot>> =
    RefCell::new(std::collections::HashMap::new());
  /// Zero vertex bytes for a binding WebGPU accepts and the backend rejects.
  static VERTEX_PAD: RefCell<Option<wgpu::Buffer>> = const {
    RefCell::new(None)
  };
}

/// Metal fetches an array stride of 0 as a constant step and rejects a
/// binding shorter than the attribute. An empty binding panics in wgpu.
/// Indexed and indirect draws leave those bindings valid, so replay reads
/// this zero buffer instead of the caller's range.
fn ensure_vertex_pad(device: &wgpu::Device) {
  VERTEX_PAD.with(|slot| {
    if slot.borrow().is_some() {
      return;
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-vertex-pad"),
      size: 4096,
      usage: wgpu::BufferUsages::VERTEX,
      mapped_at_creation: true,
    });
    buffer.unmap();
    *slot.borrow_mut() = Some(buffer);
  });
}

fn vertex_pad() -> Option<wgpu::Buffer> {
  VERTEX_PAD.with(|slot| slot.borrow().clone())
}

pub struct GpuCommandEncoder {
  id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuCommandEncoder {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUCommandEncoder"
  }
}

impl Drop for GpuCommandEncoder {
  fn drop(&mut self) {
    ENCODERS.with(|encoders| {
      encoders.borrow_mut().remove(&self.id);
    });
  }
}

impl GpuCommandEncoder {
  pub fn create(
    device_id: u64,
    handle: &Handle,
    label: Option<String>,
  ) -> Self {
    let encoder =
      handle
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: label.as_deref(),
        });
    ensure_vertex_pad(&handle.device);
    let limits = crate::state::validation_limits(device_id)
      .unwrap_or_else(|_| handle.device.limits());
    let id = NEXT_ENCODER.fetch_add(1, Ordering::Relaxed);
    ENCODERS.with(|encoders| {
      encoders.borrow_mut().insert(
        id,
        EncoderSlot {
          encoder: Some(encoder),
          pass: None,
          features: handle.device.features(),
          device_id,
          invalid: false,
          submit_destroyed: false,
          destroyed: Vec::new(),
          map_in_use: Vec::new(),
          device_lost: false,
          debug_depth: 0,
          max_texture_dimension_2d: limits.max_texture_dimension_2d,
          max_vertex_buffers: limits.max_vertex_buffers,
        },
      );
    });
    Self {
      id,
      label: ObjectLabel::new(label),
    }
  }
}

#[op(name = "GPUCommandEncoder")]
impl GpuCommandEncoder {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn begin_render_pass(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<New<GpuRenderPass>, OpError> {
    let object = js::object(scope, descriptor)
      .ok_or_else(|| OpError::type_("beginRenderPass requires a descriptor"))?;
    let colors = color_targets(scope, object)?;
    let depth = depth_target(scope, object)?;
    let occlusion = occlusion_query_set(scope, object)?;
    let timestamps = timestamp_writes(scope, object)?;
    let max_draws = max_draw_count(scope, object)?;
    let device_id = encoder_device(self.id)?;
    let empty = colors.iter().all(Option::is_none) && depth.is_none();
    let query_invalid = matches!(occlusion, AttachedQuery::Invalid)
      || matches!(timestamps, AttachedTimestamps::Invalid);
    let (occlusion, occlusion_device) = match occlusion {
      AttachedQuery::Set(set, id) => (Some(set), Some(id)),
      AttachedQuery::None | AttachedQuery::Invalid => (None, None),
    };
    let (timestamps, timestamp_device) = match timestamps {
      AttachedTimestamps::Write(write) => {
        let device_id = write.device_id;
        (Some(write), Some(device_id))
      }
      AttachedTimestamps::None | AttachedTimestamps::Invalid => (None, None),
    };
    let foreign_query = occlusion_device.is_some_and(|id| id != device_id)
      || timestamp_device.is_some_and(|id| id != device_id);
    let foreign_attachment = colors.iter().flatten().any(|color| {
      color.view_device != device_id
        || color.resolve_device.is_some_and(|id| id != device_id)
    }) || depth
      .as_ref()
      .is_some_and(|target| target.device_id != device_id);
    let depth_invalid = depth.as_ref().is_some_and(|target| target.ops_invalid);
    let view_invalid = colors.iter().flatten().any(|color| color.invalid);
    let closed = ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let slot = encoders.get_mut(&self.id).ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })?;
      // The open pass stays installed. Ending the returned pass records a
      // validation error and does not close that pass. `finish` reports the
      // invalid encoder.
      if slot.pass.is_some() {
        slot.invalid = true;
        return Ok(true);
      }
      // `finish` already took the wgpu encoder. The pass is still returned.
      if slot.encoder.is_none() {
        report_finished_encoder(slot.device_id, slot.device_lost);
        return Ok(true);
      }
      slot.pass = Some(OpenPass::Render(Box::new(PassRecord {
        colors,
        depth,
        occlusion,
        occlusion_open: false,
        timestamps,
        commands: Vec::new(),
        texture_uses: Vec::new(),
        max_draws,
        draws: 0,
        draws_exceeded: false,
        index_elements: None,
        invalid: empty
          || query_invalid
          || foreign_query
          || foreign_attachment
          || depth_invalid
          || view_invalid,
      })));
      Ok(false)
    })?;
    Ok(New(GpuRenderPass {
      encoder: self.id,
      ended: Cell::new(closed),
      label: ObjectLabel::new(resource::optional_label(scope, object)?),
    }))
  }

  fn begin_compute_pass(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Result<New<GpuComputePass>, OpError> {
    let (timestamps, timestamp_invalid, label) = match descriptor {
      Some(value) if !value.is_null_or_undefined() => {
        let object = js::object(scope, value).ok_or_else(|| {
          OpError::type_("beginComputePass descriptor must be an object")
        })?;
        let timestamps = timestamp_writes(scope, object)?;
        let invalid = matches!(timestamps, AttachedTimestamps::Invalid);
        let timestamps = match timestamps {
          AttachedTimestamps::Write(write) => Some(write),
          AttachedTimestamps::None | AttachedTimestamps::Invalid => None,
        };
        (
          timestamps,
          invalid,
          resource::optional_label(scope, object)?,
        )
      }
      _ => (None, false, None),
    };
    let device_id = encoder_device(self.id)?;
    let foreign_query = timestamps
      .as_ref()
      .is_some_and(|writes| writes.device_id != device_id)
      || timestamp_invalid;
    let closed = ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let slot = encoders.get_mut(&self.id).ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })?;
      if slot.pass.is_some() {
        slot.invalid = true;
        return Ok(true);
      }
      if slot.encoder.is_none() {
        report_finished_encoder(slot.device_id, slot.device_lost);
        return Ok(true);
      }
      slot.pass = Some(OpenPass::Compute(ComputeRecord {
        timestamps,
        commands: Vec::new(),
        invalid: foreign_query,
        bind_textures: Vec::new(),
      }));
      Ok(false)
    })?;
    Ok(New(GpuComputePass {
      encoder: self.id,
      ended: Cell::new(closed),
      label: ObjectLabel::new(label),
    }))
  }

  #[length(2)]
  fn copy_buffer_to_buffer(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let argc = args.length();
    if argc < 2 {
      return Err(OpError::type_("Not enough arguments"));
    }
    let source =
      host_gpu_buffer(scope, args.get(0), "The copy source is not a buffer")?;
    let second = args.get(1);
    let (source_offset, destination, destination_offset, size) =
      if resource::host_buffer(scope, second).is_some() {
        let size = if argc >= 3 && !args.get(2).is_undefined() {
          Some(js::u64_value(scope, args.get(2))?)
        } else {
          None
        };
        (0, second, 0, size)
      } else {
        if argc < 4 {
          return Err(OpError::type_("Not enough arguments"));
        }
        let source_offset = js::u64_value(scope, second)?;
        let destination_offset = js::u64_value(scope, args.get(3))?;
        let size = if argc >= 5 && !args.get(4).is_undefined() {
          Some(js::u64_value(scope, args.get(4))?)
        } else {
          None
        };
        (source_offset, args.get(2), destination_offset, size)
      };
    let destination = host_gpu_buffer(
      scope,
      destination,
      "The copy destination is not a buffer",
    )?;
    source.alive()?;
    destination.alive()?;
    let encoder_device = encoder_device(self.id)?;
    let mismatch = source.device_id() != encoder_device
      || destination.device_id() != encoder_device;
    // An invalid buffer fails at finish, including when the other buffer is
    // destroyed. A destroyed buffer alone fails at submit.
    if mismatch || !source.is_valid() || !destination.is_valid() {
      return invalidate_encoder(self.id);
    }
    if source.is_destroyed() || destination.is_destroyed() {
      return note_submit_destroyed(self.id);
    }
    let destination_buffer = destination.alive()?;
    let source_buffer = source.alive()?;
    note_buffer_map(self.id, source)?;
    note_buffer_map(self.id, destination)?;
    with_idle_encoder(self.id, |encoder| {
      encoder.copy_buffer_to_buffer(
        &source_buffer,
        source_offset,
        &destination_buffer,
        destination_offset,
        size,
      );
      Ok(())
    })
  }

  fn copy_texture_to_buffer(
    &self,
    scope: &mut v8::PinScope,
    source: v8::Local<v8::Value>,
    destination: v8::Local<v8::Value>,
    size: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let source = js::object(scope, source).ok_or_else(|| {
      OpError::type_("copyTextureToBuffer source must be an object")
    })?;
    let texture = js::get(scope, source, "texture")?
      .and_then(|value| resource::host_texture(scope, value))
      .ok_or_else(|| OpError::type_("The copy source is not a texture"))?;
    let destination = js::object(scope, destination).ok_or_else(|| {
      OpError::type_("copyTextureToBuffer destination must be an object")
    })?;
    let buffer = js::get(scope, destination, "buffer")?
      .and_then(|value| resource::host_buffer(scope, value))
      .ok_or_else(|| OpError::type_("The copy destination is not a buffer"))?;
    let offset = js::field_u64(scope, destination, "offset")?.unwrap_or(0);
    let bytes_per_row = js::field_u32(scope, destination, "bytesPerRow")?;
    let rows_per_image = js::field_u32(scope, destination, "rowsPerImage")?;
    let mip_level = js::field_u32(scope, source, "mipLevel")?.unwrap_or(0);
    let origin = copy_origin(scope, source)?;
    let aspect = copy_aspect(scope, source)?;
    let extent = copy_extent(scope, size)?;
    if texture.is_lost() {
      return Err(crate::state::device_lost_error());
    }
    // An invalid texture or buffer fails at finish. A destroyed one fails
    // at submit. The stand-in for an invalid texture would otherwise accept
    // the copy, including a zero-size copy.
    if reject_image_copy(self.id, &[texture_end(texture), buffer_end(buffer)])?
    {
      return Ok(());
    }
    note_buffer_map(self.id, buffer)?;
    let texture = texture.wgpu_texture().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The texture is destroyed")
    })?;
    let buffer = buffer.alive()?;
    with_idle_encoder(self.id, |encoder| {
      encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
          texture: &texture,
          mip_level,
          origin,
          aspect,
        },
        wgpu::TexelCopyBufferInfo {
          buffer: &buffer,
          layout: wgpu::TexelCopyBufferLayout {
            offset,
            bytes_per_row,
            rows_per_image,
          },
        },
        extent,
      );
      Ok(())
    })
  }

  fn clear_buffer(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    let buffer =
      host_gpu_buffer(scope, buffer, "clearBuffer requires a GPUBuffer")?;
    buffer.alive()?;
    let encoder_device = encoder_device(self.id)?;
    if buffer.device_id() != encoder_device || !buffer.is_valid() {
      return invalidate_encoder(self.id);
    }
    if buffer.is_destroyed() {
      return note_submit_destroyed(self.id);
    }
    let gpu = buffer.alive()?;
    let offset = offset.map(|value| value.0).unwrap_or(0);
    let size = size.map(|value| value.0);
    with_idle_encoder(self.id, |encoder| {
      encoder.clear_buffer(&gpu, offset, size);
      Ok(())
    })
  }

  fn copy_buffer_to_texture(
    &self,
    scope: &mut v8::PinScope,
    source: v8::Local<v8::Value>,
    destination: v8::Local<v8::Value>,
    size: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let source = js::object(scope, source).ok_or_else(|| {
      OpError::type_("copyBufferToTexture source must be an object")
    })?;
    let buffer = js::get(scope, source, "buffer")?
      .and_then(|value| resource::host_buffer(scope, value))
      .ok_or_else(|| OpError::type_("The copy source is not a buffer"))?;
    let offset = js::field_u64(scope, source, "offset")?.unwrap_or(0);
    let bytes_per_row = js::field_u32(scope, source, "bytesPerRow")?;
    let rows_per_image = js::field_u32(scope, source, "rowsPerImage")?;
    let destination = js::object(scope, destination).ok_or_else(|| {
      OpError::type_("copyBufferToTexture destination must be an object")
    })?;
    let texture = js::get(scope, destination, "texture")?
      .and_then(|value| resource::host_texture(scope, value))
      .ok_or_else(|| OpError::type_("The copy destination is not a texture"))?;
    let mip_level = js::field_u32(scope, destination, "mipLevel")?.unwrap_or(0);
    let origin = copy_origin(scope, destination)?;
    let aspect = copy_aspect(scope, destination)?;
    let extent = copy_extent(scope, size)?;
    if texture.is_lost() {
      return Err(crate::state::device_lost_error());
    }
    if reject_image_copy(self.id, &[buffer_end(buffer), texture_end(texture)])?
    {
      return Ok(());
    }
    note_buffer_map(self.id, buffer)?;
    let buffer = buffer.alive()?;
    let texture = texture.wgpu_texture().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The texture is destroyed")
    })?;
    with_idle_encoder(self.id, |encoder| {
      encoder.copy_buffer_to_texture(
        wgpu::TexelCopyBufferInfo {
          buffer: &buffer,
          layout: wgpu::TexelCopyBufferLayout {
            offset,
            bytes_per_row,
            rows_per_image,
          },
        },
        wgpu::TexelCopyTextureInfo {
          texture: &texture,
          mip_level,
          origin,
          aspect,
        },
        extent,
      );
      Ok(())
    })
  }

  fn copy_texture_to_texture(
    &self,
    scope: &mut v8::PinScope,
    source: v8::Local<v8::Value>,
    destination: v8::Local<v8::Value>,
    copy_size: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let source = copy_texture(scope, source, "source")?;
    let destination = copy_texture(scope, destination, "destination")?;
    let extent = copy_extent(scope, copy_size)?;
    if source.lost || destination.lost {
      return Err(crate::state::device_lost_error());
    }
    if reject_image_copy(self.id, &[source.end, destination.end])? {
      return Ok(());
    }
    let source_texture = source.texture.ok_or_else(|| {
      OpError::dom("InvalidStateError", "The texture is destroyed")
    })?;
    let destination_texture = destination.texture.ok_or_else(|| {
      OpError::dom("InvalidStateError", "The texture is destroyed")
    })?;
    with_idle_encoder(self.id, |encoder| {
      encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
          texture: &source_texture,
          mip_level: source.mip_level,
          origin: source.origin,
          aspect: source.aspect,
        },
        wgpu::TexelCopyTextureInfo {
          texture: &destination_texture,
          mip_level: destination.mip_level,
          origin: destination.origin,
          aspect: destination.aspect,
        },
        extent,
      );
      Ok(())
    })
  }

  fn resolve_query_set(
    &self,
    scope: &mut v8::PinScope,
    query_set: v8::Local<v8::Value>,
    first_query: js::GpuSize32,
    query_count: js::GpuSize32,
    destination: v8::Local<v8::Value>,
    destination_offset: js::GpuSize64,
  ) -> Result<(), OpError> {
    let query_set =
      resource::host_query_set(scope, query_set).ok_or_else(|| {
        OpError::type_("resolveQuerySet requires a GPUQuerySet")
      })?;
    let destination = host_gpu_buffer(
      scope,
      destination,
      "The query destination is not a buffer",
    )?;
    destination.alive()?;
    let encoder_id = encoder_device(self.id)?;
    if query_set.device_id() != encoder_id
      || destination.device_id() != encoder_id
    {
      return invalidate_encoder(self.id);
    }
    let first = first_query.0;
    let count = query_count.0;
    if query_set.is_destroyed() {
      let stored = query_set.query_count();
      let query_set = query_set.query_set();
      let destination = destination.alive()?;
      // wgpu's deferred resolve unwraps a destroyed set. An empty range does
      // not overrun, so a destroyed set resolves one index past the end.
      // `u32::MAX` cannot.
      let (start, end, offset) = if stored < u32::MAX {
        (stored, stored + 1, destination_offset.0)
      } else {
        (first, first.saturating_add(count), 1)
      };
      return with_idle_encoder(self.id, |encoder| {
        encoder.resolve_query_set(&query_set, start..end, &destination, offset);
        Ok(())
      });
    }
    let stored = query_set.query_count();
    let end = first.checked_add(count);
    let range_ok = end.is_some_and(|end| first < stored && end <= stored);
    let bytes = u64::from(count).saturating_mul(8);
    let offset = destination_offset.0;
    let fits = offset.is_multiple_of(256)
      && offset.saturating_add(bytes) <= destination.byte_size();
    let usage_ok = destination.is_valid()
      && destination.usage_bits() & wgpu::BufferUsages::QUERY_RESOLVE.bits()
        != 0;
    if range_ok && fits && usage_ok && destination.is_destroyed() {
      return note_submit_destroyed(self.id);
    }
    if !range_ok || !fits || !usage_ok {
      return invalidate_encoder(self.id);
    }
    let query_set = query_set.query_set();
    let destination = destination.alive()?;
    let end = first + count;
    with_idle_encoder(self.id, |encoder| {
      encoder.resolve_query_set(&query_set, first..end, &destination, offset);
      Ok(())
    })
  }

  fn push_debug_group(&self, label: String) -> Result<(), OpError> {
    let record = ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let slot = encoders.get_mut(&self.id).ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })?;
      // Depth changes only when the group is actually pushed. A locked or
      // ended encoder does not record the command.
      Ok(!command_stopped(slot))
    })?;
    if !record {
      return Ok(());
    }
    with_idle_encoder(self.id, |encoder| {
      encoder.push_debug_group(&label);
      Ok(())
    })?;
    ENCODERS.with(|encoders| {
      if let Some(slot) = encoders.borrow_mut().get_mut(&self.id) {
        slot.debug_depth = slot.debug_depth.saturating_add(1);
      }
    });
    Ok(())
  }

  fn pop_debug_group(&self) -> Result<(), OpError> {
    let skip_wgpu = ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let slot = encoders.get_mut(&self.id).ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })?;
      if command_stopped(slot) {
        return Ok(true);
      }
      if slot.debug_depth == 0 {
        slot.invalid = true;
        Ok(true)
      } else {
        slot.debug_depth -= 1;
        Ok(false)
      }
    })?;
    if skip_wgpu {
      return Ok(());
    }
    with_idle_encoder(self.id, |encoder| {
      encoder.pop_debug_group();
      Ok(())
    })
  }

  fn insert_debug_marker(&self, label: String) -> Result<(), OpError> {
    with_idle_encoder(self.id, |encoder| {
      encoder.insert_debug_marker(&label);
      Ok(())
    })
  }

  fn write_timestamp(
    &self,
    scope: &mut v8::PinScope,
    query_set: v8::Local<v8::Value>,
    query_index: js::GpuSize32,
  ) -> Result<(), OpError> {
    require_timestamp_write(
      encoder_features(self.id)?,
      wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
    )?;
    let (set, index, query_device) =
      timestamp_query(scope, query_set, query_index.0)?;
    if query_device != encoder_device(self.id)? {
      return invalidate_encoder(self.id);
    }
    with_idle_encoder(self.id, |encoder| {
      encoder.write_timestamp(&set, index);
      Ok(())
    })
  }

  fn finish(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Result<New<GpuCommandBuffer>, OpError> {
    // `finish` opens the Metal command buffer. Drop unreferenced buffers
    // first, or the 4096 limit makes this finish report no validation error.
    retire_unsubmitted_command_buffers(scope);
    if let Some(device_id) = lost_command_device(self.id) {
      ENCODERS.with(|encoders| {
        if let Some(slot) = encoders.borrow_mut().get_mut(&self.id) {
          slot.encoder.take();
          slot.pass.take();
          slot.invalid = true;
        }
      });
      return Ok(New(GpuCommandBuffer {
        buffer: RefCell::new(None),
        submit_destroyed: Cell::new(false),
        invalid: Cell::new(true),
        destroyed: Vec::new(),
        map_in_use: Vec::new(),
        device_id,
        label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
      }));
    }
    let encoded = ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let slot = encoders.get_mut(&self.id).ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })?;
      // Locked (a pass is open) or ended (`finish` already ran). One
      // validation error, then an invalid command buffer. No throw.
      if slot.pass.is_some() || slot.encoder.is_none() {
        let message = if slot.encoder.is_none() {
          "The command encoder is finished"
        } else {
          "The command encoder is invalid"
        };
        let device_id = slot.device_id;
        let device_lost = slot.device_lost;
        slot.pass.take();
        drop(slot.encoder.take());
        slot.invalid = true;
        if !device_lost {
          crate::state::report_validation(device_id, message);
        }
        return Ok(None);
      }
      let Some(encoder) = slot.encoder.take() else {
        if !slot.device_lost {
          crate::state::report_validation(
            slot.device_id,
            "The command encoder is finished",
          );
        }
        return Ok(None);
      };
      Ok(Some((
        encoder,
        slot.invalid,
        slot.device_lost,
        slot.device_id,
        slot.submit_destroyed,
        std::mem::take(&mut slot.destroyed),
        std::mem::take(&mut slot.map_in_use),
      )))
    })?;
    let Some((
      encoder,
      invalid,
      device_lost,
      device_id,
      submit_destroyed,
      destroyed,
      map_in_use,
    )) = encoded
    else {
      return Ok(New(GpuCommandBuffer {
        buffer: RefCell::new(None),
        submit_destroyed: Cell::new(false),
        invalid: Cell::new(true),
        destroyed: Vec::new(),
        map_in_use: Vec::new(),
        device_id: encoder_device(self.id)?,
        label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
      }));
    };
    if invalid {
      if !device_lost {
        crate::state::report_validation(
          device_id,
          "The command encoder is invalid",
        );
      }
      // An invalid recording is not encoded. Finishing it would keep a Metal
      // command buffer until the JavaScript object is collected. Metal loses
      // the device after 4096 of those are still unsubmitted.
      drop(encoder);
      return Ok(New(GpuCommandBuffer {
        buffer: RefCell::new(None),
        submit_destroyed: Cell::new(submit_destroyed),
        invalid: Cell::new(true),
        destroyed,
        map_in_use,
        device_id,
        label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
      }));
    }
    let finished =
      std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        encoder.finish()
      }));
    let (buffer, invalid) = match finished {
      Ok(buffer) => (Some(buffer), invalid),
      Err(payload) => {
        if !device_lost_panic(payload.as_ref()) {
          crate::state::report_validation(
            device_id,
            "The command encoder is invalid",
          );
        }
        (None, true)
      }
    };
    if buffer.is_some() {
      LIVE_COMMAND_BUFFERS.fetch_add(1, Ordering::Relaxed);
    }
    Ok(New(GpuCommandBuffer {
      buffer: RefCell::new(buffer),
      submit_destroyed: Cell::new(submit_destroyed),
      invalid: Cell::new(invalid),
      destroyed,
      map_in_use,
      device_id,
      label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
    }))
  }
}

pub struct GpuCommandBuffer {
  buffer: RefCell<Option<wgpu::CommandBuffer>>,
  submit_destroyed: Cell<bool>,
  invalid: Cell<bool>,
  /// Attachments from the recording. Checked at `submit`, so a texture
  /// destroyed after `finish` still rejects the buffer.
  destroyed: Vec<Arc<AtomicBool>>,
  /// Copied buffers. Checked at `submit`, so a map that starts after
  /// `finish` still rejects the buffer.
  map_in_use: Vec<Arc<AtomicBool>>,
  device_id: u64,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuCommandBuffer {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUCommandBuffer"
  }
}

impl Drop for GpuCommandBuffer {
  fn drop(&mut self) {
    if self.buffer.borrow_mut().take().is_some() {
      release_live_command_buffer();
    }
  }
}

impl GpuCommandBuffer {
  pub fn take(&self) -> Option<(wgpu::CommandBuffer, bool, bool)> {
    let buffer = self.buffer.borrow_mut().take()?;
    release_live_command_buffer();
    let destroyed =
      self.submit_destroyed.get() || any_destroyed(&self.destroyed);
    let mapped = self
      .map_in_use
      .iter()
      .any(|flag| flag.load(Ordering::Acquire));
    Some((buffer, destroyed, self.invalid.get() || mapped))
  }

  pub fn device_id(&self) -> u64 {
    self.device_id
  }
}

#[op(name = "GPUCommandBuffer")]
impl GpuCommandBuffer {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

pub struct GpuRenderPass {
  encoder: u64,
  ended: Cell<bool>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuRenderPass {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPURenderPassEncoder"
  }
}

#[op(name = "GPURenderPassEncoder")]
impl GpuRenderPass {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn set_viewport(
    &self,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    min_depth: f64,
    max_depth: f64,
  ) -> Result<(), OpError> {
    let values = viewport_finite(x, y, width, height, min_depth, max_depth)?;
    let max_dimension = encoder_limits(self.encoder)?.0;
    self.with_render(|record| {
      match viewport_cast(values, max_dimension) {
        Some((x, y, width, height, min_depth, max_depth)) => {
          record.commands.push(PassCommand::Viewport {
            x,
            y,
            width,
            height,
            min_depth,
            max_depth,
          });
        }
        None => record.invalid = true,
      }
      Ok(())
    })
  }

  fn set_scissor_rect(
    &self,
    x: js::GpuIntegerCoordinate,
    y: js::GpuIntegerCoordinate,
    width: js::GpuIntegerCoordinate,
    height: js::GpuIntegerCoordinate,
  ) -> Result<(), OpError> {
    self.push(PassCommand::Scissor {
      x: x.0,
      y: y.0,
      width: width.0,
      height: height.0,
    })
  }

  fn set_pipeline(
    &self,
    scope: &mut v8::PinScope,
    pipeline: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let pipeline =
      resource::host_pipeline(scope, pipeline).ok_or_else(|| {
        OpError::type_("setPipeline requires a GPURenderPipeline")
      })?;
    let device_id = encoder_device(self.encoder)?;
    if pipeline.device_id() != device_id {
      return self.with_render(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.push(PassCommand::Pipeline(
      pipeline.pipeline().clone(),
      pipeline.steps(),
      pipeline.immediate_size(),
    ))
  }

  fn set_vertex_buffer(
    &self,
    scope: &mut v8::PinScope,
    slot: js::GpuIndex32,
    buffer: v8::Local<v8::Value>,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    let max_vertex_buffers = encoder_limits(self.encoder)?.1;
    let device_id = encoder_device(self.encoder)?;
    let bind = vertex_bind(
      scope,
      slot.0,
      buffer,
      offset,
      size,
      max_vertex_buffers,
      device_id,
    )?;
    self.with_render(|record| {
      push_vertex(record, bind);
      Ok(())
    })
  }

  fn set_index_buffer(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    format: String,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    let device_id = encoder_device(self.encoder)?;
    let bind = index_bind(scope, buffer, &format, offset, size, device_id)?;
    self.with_render(|record| {
      push_index(record, bind);
      Ok(())
    })
  }

  fn set_bind_group(
    &self,
    scope: &mut v8::PinScope,
    index: js::GpuIndex32,
    group: v8::Local<v8::Value>,
    offsets: Option<v8::Local<v8::Value>>,
    start: Option<js::GpuSize64>,
    length: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    let bound = bind_group(
      scope,
      group,
      offsets,
      start.map(|value| value.0),
      length.map(|value| value.0),
    )?;
    let device_id = encoder_device(self.encoder)?;
    if bound.device_id.is_some_and(|id| id != device_id) {
      return self.with_render(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.with_render(|record| {
      if resource::extend_texture_uses(
        &mut record.texture_uses,
        &bound.texture_uses,
      ) {
        record.invalid = true;
      }
      record.commands.push(PassCommand::Bind {
        index: index.0,
        group: bound.group,
        offsets: bound.offsets,
      });
      Ok(())
    })
  }

  fn set_immediates(
    &self,
    scope: &mut v8::PinScope,
    offset: js::GpuSize32,
    data: v8::Local<v8::Value>,
    data_offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    if self.ended.get() {
      return self.with_render(|_| Ok(()));
    }
    let device_id = encoder_device(self.encoder)?;
    let plan =
      plan_immediates(scope, device_id, offset.0, data, data_offset, size)?;
    self.with_render(|record| {
      apply_immediate(plan, &mut record.invalid, |offset, data| {
        record
          .commands
          .push(PassCommand::Immediates { offset, data });
      });
      Ok(())
    })
  }

  fn draw(
    &self,
    vertices: js::GpuSize32,
    instances: Option<js::GpuSize32>,
    first_vertex: Option<js::GpuSize32>,
    first_instance: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    let command = PassCommand::Draw {
      vertices: vertices.0,
      instances: instances.map(|value| value.0).unwrap_or(1),
      first_vertex: first_vertex.map(|value| value.0).unwrap_or(0),
      first_instance: first_instance.map(|value| value.0).unwrap_or(0),
    };
    if !command.ranges_fit() {
      return self.with_render(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.push_draw(command)
  }

  fn draw_indexed(
    &self,
    indices: js::GpuSize32,
    instances: Option<js::GpuSize32>,
    first_index: Option<js::GpuSize32>,
    base_vertex: Option<js::GpuSignedOffset32>,
    first_instance: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    let indices = indices.0;
    let first_index = first_index.map(|value| value.0).unwrap_or(0);
    let command = PassCommand::DrawIndexed {
      indices,
      instances: instances.map(|value| value.0).unwrap_or(1),
      first_index,
      base_vertex: base_vertex.map(|value| value.0).unwrap_or(0),
      first_instance: first_instance.map(|value| value.0).unwrap_or(0),
    };
    if !command.ranges_fit() {
      return self.with_render(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.with_render(|record| {
      note_draws(record, 1);
      let end = u64::from(first_index) + u64::from(indices);
      match record.index_elements {
        Some(elements) if end > elements => record.invalid = true,
        // An empty binding cannot be given to wgpu. A draw of no indices
        // does not read it.
        Some(0) if indices == 0 => {}
        _ => record.commands.push(command),
      }
      Ok(())
    })
  }

  fn draw_indirect(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: js::GpuSize64,
  ) -> Result<(), OpError> {
    let device_id = encoder_device(self.encoder)?;
    let bind = indirect_bind(
      scope,
      buffer,
      offset.0,
      16,
      device_id,
      "drawIndirect requires a GPUBuffer",
    )?;
    self.with_render(|record| {
      match bind {
        Some((buffer, offset)) => {
          note_draws(record, 1);
          record
            .commands
            .push(PassCommand::DrawIndirect { buffer, offset });
        }
        None => record.invalid = true,
      }
      Ok(())
    })
  }

  fn draw_indexed_indirect(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: js::GpuSize64,
  ) -> Result<(), OpError> {
    let device_id = encoder_device(self.encoder)?;
    let bind = indirect_bind(
      scope,
      buffer,
      offset.0,
      20,
      device_id,
      "drawIndexedIndirect requires a GPUBuffer",
    )?;
    self.with_render(|record| {
      match bind {
        Some((buffer, offset)) => {
          note_draws(record, 1);
          record
            .commands
            .push(PassCommand::DrawIndexedIndirect { buffer, offset });
        }
        None => record.invalid = true,
      }
      Ok(())
    })
  }

  fn begin_occlusion_query(
    &self,
    query_index: js::GpuSize32,
  ) -> Result<(), OpError> {
    self.with_render(|record| {
      if record.occlusion.is_none() {
        // A missing set, a non-occlusion set, or an invalid set invalidates
        // the pass. `finish` reports that error.
        record.invalid = true;
        return Ok(());
      }
      if record.occlusion_open {
        // A nested begin is a validation error at `finish`, not a throw.
        // The query stays open, so `end` does not replay it.
        record.invalid = true;
        return Ok(());
      }
      record.occlusion_open = true;
      record
        .commands
        .push(PassCommand::BeginOcclusion(query_index.0));
      Ok(())
    })
  }

  fn end_occlusion_query(&self) -> Result<(), OpError> {
    self.with_render(|record| {
      if !record.occlusion_open {
        record.invalid = true;
        return Ok(());
      }
      record.occlusion_open = false;
      record.commands.push(PassCommand::EndOcclusion);
      Ok(())
    })
  }

  fn execute_bundles(
    &self,
    scope: &mut v8::PinScope,
    bundles: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let array = v8::Local::<v8::Array>::try_from(bundles)
      .map_err(|_| OpError::type_("executeBundles requires a sequence"))?;
    let pass_device = encoder_device(self.encoder)?;
    let mut recorded = Vec::new();
    let mut pipelines = Vec::new();
    let mut draws = 0u64;
    let mut rejected = false;
    let mut texture_uses = Vec::new();
    let mut depth_flags = Vec::new();
    let mut stencil_flags = Vec::new();
    for index in 0..array.length() {
      let value = js::read_index(scope, array, index)?;
      let bundle = host_bundle(scope, value).ok_or_else(|| {
        OpError::type_("executeBundles requires GPURenderBundle objects")
      })?;
      draws = draws.saturating_add(bundle.draws);
      if bundle.device_id != pass_device {
        rejected = true;
        continue;
      }
      texture_uses.extend_from_slice(&bundle.texture_uses);
      depth_flags.push(bundle.depth_read_only);
      stencil_flags.push(bundle.stencil_read_only);
      match &bundle.bundle {
        Some(inner) => {
          recorded.push(inner.clone());
          pipelines.extend(bundle.pipelines.iter().cloned());
        }
        None => rejected = true,
      }
    }
    self.with_render(|record| {
      let readonly_mismatch = record.depth.as_ref().is_some_and(|pass| {
        depth_flags
          .iter()
          .zip(&stencil_flags)
          .any(|(depth, stencil)| {
            depth.is_some_and(|flag| pass.depth_read_only && !flag)
              || stencil.is_some_and(|flag| pass.stencil_read_only && !flag)
          })
      });
      if rejected
        || readonly_mismatch
        || resource::extend_texture_uses(
          &mut record.texture_uses,
          &texture_uses,
        )
      {
        record.invalid = true;
      }
      note_draws(record, draws);
      record.commands.push(PassCommand::Bundles {
        bundles: recorded,
        pipelines,
      });
      Ok(())
    })
  }

  fn push_debug_group(&self, label: String) -> Result<(), OpError> {
    self.push(PassCommand::PushDebug(label))
  }

  fn pop_debug_group(&self) -> Result<(), OpError> {
    self.push(PassCommand::PopDebug)
  }

  fn insert_debug_marker(&self, label: String) -> Result<(), OpError> {
    self.push(PassCommand::Marker(label))
  }

  fn write_timestamp(
    &self,
    scope: &mut v8::PinScope,
    query_set: v8::Local<v8::Value>,
    query_index: js::GpuSize32,
  ) -> Result<(), OpError> {
    require_timestamp_write(
      encoder_features(self.encoder)?,
      wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES,
    )?;
    let (set, index, query_device) =
      timestamp_query(scope, query_set, query_index.0)?;
    let device_id = encoder_device(self.encoder)?;
    if query_device != device_id {
      return self.with_render(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.push(PassCommand::WriteTimestamp {
      query_set: set,
      index,
    })
  }

  fn set_blend_constant(
    &self,
    scope: &mut v8::PinScope,
    color: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let color = blend_color(scope, color)?;
    self.push(PassCommand::BlendConstant(color))
  }

  fn set_stencil_reference(&self, reference: u32) -> Result<(), OpError> {
    self.push(PassCommand::StencilReference(reference))
  }

  fn end(&self) -> Result<(), OpError> {
    if self.ended.get() {
      return note_ended_pass(self.encoder, "The render pass has ended");
    }
    self.ended.set(true);
    ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let Some(slot) = encoders.get_mut(&self.encoder) else {
        return Ok(());
      };
      if slot.device_lost || crate::state::device_is_lost(slot.device_id) {
        slot.pass.take();
        return Ok(());
      }
      let record = match slot.pass.as_ref() {
        Some(OpenPass::Render(_)) => match slot.pass.take() {
          Some(OpenPass::Render(record)) => record,
          _ => return Ok(()),
        },
        _ => {
          // An orphan pass, or a pass whose encoder already finished. Do not
          // take a compute pass that is still open.
          crate::state::report_validation(
            slot.device_id,
            "The render pass has ended",
          );
          return Ok(());
        }
      };
      let destroyed = attachment_destroyed(&record);
      let already = any_destroyed(&destroyed);
      slot.destroyed.extend(destroyed);
      // An unclosed occlusion query is not replayed. `finish` reports the
      // invalid encoder.
      if record.occlusion_open
        || record.invalid
        || pass_draws_exceed(&record.commands)
      {
        slot.invalid = true;
        return Ok(());
      }
      // A destroyed attachment is reported at submit. Replaying the stand-in
      // would make `finish` record the error, or draw into that stand-in.
      if already {
        slot.submit_destroyed = true;
        return Ok(());
      }
      let Some(encoder) = slot.encoder.as_mut() else {
        report_finished_encoder(slot.device_id, slot.device_lost);
        return Ok(());
      };
      let replayed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
          replay_render(encoder, &record)
        }));
      if let Err(payload) = replayed {
        slot.invalid = true;
        slot.device_lost = device_lost_panic(payload.as_ref());
      }
      Ok(())
    })
  }
}

impl GpuRenderPass {
  fn push(&self, command: PassCommand) -> Result<(), OpError> {
    self.with_render(|record| {
      record.commands.push(command);
      Ok(())
    })
  }

  fn push_draw(&self, command: PassCommand) -> Result<(), OpError> {
    self.with_render(|record| {
      note_draws(record, 1);
      record.commands.push(command);
      Ok(())
    })
  }

  fn with_render(
    &self,
    body: impl FnOnce(&mut PassRecord) -> Result<(), OpError>,
  ) -> Result<(), OpError> {
    if self.ended.get() {
      return note_ended_pass(self.encoder, "The render pass has ended");
    }
    ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let Some(slot) = encoders.get_mut(&self.encoder) else {
        return Ok(());
      };
      match slot.pass.as_mut() {
        Some(OpenPass::Render(record)) => body(record.as_mut()),
        _ => {
          if !slot.device_lost && !crate::state::device_is_lost(slot.device_id)
          {
            crate::state::report_validation(
              slot.device_id,
              "The render pass has ended",
            );
          }
          Ok(())
        }
      }
    })
  }
}

pub struct GpuComputePass {
  encoder: u64,
  ended: Cell<bool>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuComputePass {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUComputePassEncoder"
  }
}

#[op(name = "GPUComputePassEncoder")]
impl GpuComputePass {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn set_pipeline(
    &self,
    scope: &mut v8::PinScope,
    pipeline: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let pipeline = resource::host_compute_pipeline(scope, pipeline)
      .ok_or_else(|| {
        OpError::type_("setPipeline requires a GPUComputePipeline")
      })?;
    let device_id = encoder_device(self.encoder)?;
    if pipeline.device_id() != device_id {
      return self.with_compute(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.push(ComputeCommand::Pipeline(
      pipeline.pipeline().clone(),
      pipeline.immediate_size(),
    ))
  }

  fn set_bind_group(
    &self,
    scope: &mut v8::PinScope,
    index: js::GpuIndex32,
    group: v8::Local<v8::Value>,
    offsets: Option<v8::Local<v8::Value>>,
    start: Option<js::GpuSize64>,
    length: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    let bound = bind_group(
      scope,
      group,
      offsets,
      start.map(|value| value.0),
      length.map(|value| value.0),
    )?;
    let device_id = encoder_device(self.encoder)?;
    if bound.device_id.is_some_and(|id| id != device_id) {
      return self.with_compute(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.with_compute(|record| {
      store_compute_bindings(record, index.0, bound.texture_uses);
      record.commands.push(ComputeCommand::Bind {
        index: index.0,
        group: bound.group,
        offsets: bound.offsets,
      });
      Ok(())
    })
  }

  fn set_immediates(
    &self,
    scope: &mut v8::PinScope,
    offset: js::GpuSize32,
    data: v8::Local<v8::Value>,
    data_offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    if self.ended.get() {
      return self.with_compute(|_| Ok(()));
    }
    let device_id = encoder_device(self.encoder)?;
    let plan =
      plan_immediates(scope, device_id, offset.0, data, data_offset, size)?;
    self.with_compute(|record| {
      apply_immediate(plan, &mut record.invalid, |offset, data| {
        record
          .commands
          .push(ComputeCommand::Immediates { offset, data });
      });
      Ok(())
    })
  }

  fn dispatch_workgroups(
    &self,
    x: js::GpuSize32,
    y: Option<js::GpuSize32>,
    z: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    self.with_compute(|record| {
      note_compute_dispatch(record);
      record.commands.push(ComputeCommand::Dispatch {
        x: x.0,
        y: y.map(|value| value.0).unwrap_or(1),
        z: z.map(|value| value.0).unwrap_or(1),
      });
      Ok(())
    })
  }

  fn dispatch_workgroups_indirect(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: js::GpuSize64,
  ) -> Result<(), OpError> {
    let device_id = encoder_device(self.encoder)?;
    let bind = indirect_bind(
      scope,
      buffer,
      offset.0,
      12,
      device_id,
      "dispatchWorkgroupsIndirect requires a GPUBuffer",
    )?;
    self.with_compute(|record| {
      note_compute_dispatch(record);
      match bind {
        Some((buffer, offset)) => {
          record
            .commands
            .push(ComputeCommand::DispatchIndirect { buffer, offset });
        }
        None => record.invalid = true,
      }
      Ok(())
    })
  }

  fn push_debug_group(&self, label: String) -> Result<(), OpError> {
    self.push(ComputeCommand::PushDebug(label))
  }

  fn pop_debug_group(&self) -> Result<(), OpError> {
    self.push(ComputeCommand::PopDebug)
  }

  fn insert_debug_marker(&self, label: String) -> Result<(), OpError> {
    self.push(ComputeCommand::Marker(label))
  }

  fn write_timestamp(
    &self,
    scope: &mut v8::PinScope,
    query_set: v8::Local<v8::Value>,
    query_index: js::GpuSize32,
  ) -> Result<(), OpError> {
    require_timestamp_write(
      encoder_features(self.encoder)?,
      wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES,
    )?;
    let (set, index, query_device) =
      timestamp_query(scope, query_set, query_index.0)?;
    let device_id = encoder_device(self.encoder)?;
    if query_device != device_id {
      return self.with_compute(|record| {
        record.invalid = true;
        Ok(())
      });
    }
    self.push(ComputeCommand::WriteTimestamp {
      query_set: set,
      index,
    })
  }

  fn end(&self) -> Result<(), OpError> {
    if self.ended.get() {
      return note_ended_pass(self.encoder, "The compute pass has ended");
    }
    self.ended.set(true);
    ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let Some(slot) = encoders.get_mut(&self.encoder) else {
        return Ok(());
      };
      if slot.device_lost || crate::state::device_is_lost(slot.device_id) {
        slot.pass.take();
        return Ok(());
      }
      let record = match slot.pass.as_ref() {
        Some(OpenPass::Compute(_)) => match slot.pass.take() {
          Some(OpenPass::Compute(record)) => record,
          _ => return Ok(()),
        },
        _ => {
          crate::state::report_validation(
            slot.device_id,
            "The compute pass has ended",
          );
          return Ok(());
        }
      };
      if record.invalid {
        slot.invalid = true;
      }
      let Some(encoder) = slot.encoder.as_mut() else {
        report_finished_encoder(slot.device_id, slot.device_lost);
        return Ok(());
      };
      let replayed =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
          replay_compute(encoder, &record)
        }));
      if let Err(payload) = replayed {
        slot.invalid = true;
        slot.device_lost = device_lost_panic(payload.as_ref());
      }
      Ok(())
    })
  }
}

impl GpuComputePass {
  fn push(&self, command: ComputeCommand) -> Result<(), OpError> {
    self.with_compute(|record| {
      record.commands.push(command);
      Ok(())
    })
  }

  fn with_compute(
    &self,
    body: impl FnOnce(&mut ComputeRecord) -> Result<(), OpError>,
  ) -> Result<(), OpError> {
    if self.ended.get() {
      return note_ended_pass(self.encoder, "The compute pass has ended");
    }
    ENCODERS.with(|encoders| {
      let mut encoders = encoders.borrow_mut();
      let Some(slot) = encoders.get_mut(&self.encoder) else {
        return Ok(());
      };
      match slot.pass.as_mut() {
        Some(OpenPass::Compute(record)) => body(record),
        _ => {
          if !slot.device_lost && !crate::state::device_is_lost(slot.device_id)
          {
            crate::state::report_validation(
              slot.device_id,
              "The compute pass has ended",
            );
          }
          Ok(())
        }
      }
    })
  }
}

pub struct GpuRenderBundleEncoder {
  id: u64,
  device_id: u64,
  ended: Cell<bool>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuRenderBundleEncoder {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPURenderBundleEncoder"
  }
}

impl Drop for GpuRenderBundleEncoder {
  fn drop(&mut self) {
    BUNDLES.with(|bundles| {
      bundles.borrow_mut().remove(&self.id);
    });
  }
}

pub fn create_bundle_encoder(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<New<GpuRenderBundleEncoder>, OpError> {
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("createRenderBundleEncoder requires a descriptor")
  })?;
  let features = handle.device.features();
  let colors = bundle_color_formats(scope, object, features)?;
  let depth = bundle_depth(scope, object, features)?;
  let sample_count = resource::allowed_sample_count(
    js::field_u32(scope, object, "sampleCount")?.unwrap_or(1),
  )?;
  let depth_read_only = if depth.is_some() {
    Some(
      js::get(scope, object, "depthReadOnly")?
        .is_some_and(|value| value.boolean_value(scope)),
    )
  } else {
    None
  };
  let stencil_read_only = if depth.is_some() {
    Some(
      js::get(scope, object, "stencilReadOnly")?
        .is_some_and(|value| value.boolean_value(scope)),
    )
  } else {
    None
  };
  ensure_vertex_pad(&handle.device);
  // `device.limits` can be lower than the shared wgpu device. The encoder is
  // still returned, and `finish` does not build an invalid one.
  let invalid =
    bundle_attachment_invalid(device_id, features, &colors, depth.as_ref())?;
  if invalid && !crate::state::device_is_lost(device_id) {
    crate::state::report_validation(
      device_id,
      "The render bundle attachment state is invalid",
    );
  }
  let id = NEXT_BUNDLE.fetch_add(1, Ordering::Relaxed);
  BUNDLES.with(|bundles| {
    bundles.borrow_mut().insert(
      id,
      BundleSlot {
        device: handle.device.clone(),
        device_id,
        colors,
        depth,
        sample_count,
        commands: Vec::new(),
        texture_uses: Vec::new(),
        invalid,
        depth_read_only,
        stencil_read_only,
        max_vertex_buffers: crate::state::validation_limits(device_id)
          .map(|limits| limits.max_vertex_buffers)
          .unwrap_or_else(|_| handle.device.limits().max_vertex_buffers),
        debug_depth: 0,
      },
    );
  });
  Ok(New(GpuRenderBundleEncoder {
    id,
    device_id,
    ended: Cell::new(false),
    label: ObjectLabel::new(resource::optional_label(scope, object)?),
  }))
}

#[op(name = "GPURenderBundleEncoder")]
impl GpuRenderBundleEncoder {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }

  fn set_pipeline(
    &self,
    scope: &mut v8::PinScope,
    pipeline: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let pipeline =
      resource::host_pipeline(scope, pipeline).ok_or_else(|| {
        OpError::type_("setPipeline requires a GPURenderPipeline")
      })?;
    let device_id = self.device_id()?;
    if pipeline.device_id() != device_id {
      return self.with_slot(|slot| {
        slot.invalid = true;
        Ok(())
      });
    }
    self.push(BundleCommand::Pipeline(
      pipeline.pipeline().clone(),
      pipeline.steps(),
      pipeline.immediate_size(),
    ))
  }

  fn set_vertex_buffer(
    &self,
    scope: &mut v8::PinScope,
    slot: js::GpuIndex32,
    buffer: v8::Local<v8::Value>,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let max_vertex_buffers = self.limits()?;
    let device_id = self.device_id()?;
    let bind = vertex_bind(
      scope,
      slot.0,
      buffer,
      offset,
      size,
      max_vertex_buffers,
      device_id,
    )?;
    self.with_slot(|slot| {
      match bind {
        VertexBind::Invalid => slot.invalid = true,
        VertexBind::Unset { slot: index } => {
          slot.commands.push(BundleCommand::Vertex {
            slot: index,
            buffer: None,
            offset: 0,
            size: None,
          });
        }
        VertexBind::Bind {
          slot: index,
          buffer,
          offset,
          size,
        } => slot.commands.push(BundleCommand::Vertex {
          slot: index,
          buffer: Some(buffer),
          offset,
          size,
        }),
      }
      Ok(())
    })
  }

  fn set_index_buffer(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    format: String,
    offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let device_id = self.device_id()?;
    let bind = index_bind(scope, buffer, &format, offset, size, device_id)?;
    self.with_slot(|slot| {
      match bind {
        IndexBind::Invalid => slot.invalid = true,
        IndexBind::Skip => {}
        IndexBind::Bind {
          buffer,
          format,
          offset,
          size,
          elements: _,
        } => slot.commands.push(BundleCommand::Index {
          buffer,
          format,
          offset,
          size,
        }),
      }
      Ok(())
    })
  }

  fn set_bind_group(
    &self,
    scope: &mut v8::PinScope,
    index: js::GpuIndex32,
    group: v8::Local<v8::Value>,
    offsets: Option<v8::Local<v8::Value>>,
    start: Option<js::GpuSize64>,
    length: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let bound = bind_group(
      scope,
      group,
      offsets,
      start.map(|value| value.0),
      length.map(|value| value.0),
    )?;
    let device_id = self.device_id()?;
    if bound.device_id.is_some_and(|id| id != device_id) {
      return self.with_slot(|slot| {
        slot.invalid = true;
        Ok(())
      });
    }
    self.with_slot(|slot| {
      slot.texture_uses.extend(bound.texture_uses);
      slot.commands.push(BundleCommand::Bind {
        index: index.0,
        group: bound.group,
        offsets: bound.offsets,
      });
      Ok(())
    })
  }

  fn set_immediates(
    &self,
    scope: &mut v8::PinScope,
    offset: js::GpuSize32,
    data: v8::Local<v8::Value>,
    data_offset: Option<js::GpuSize64>,
    size: Option<js::GpuSize64>,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let device_id = self.device_id()?;
    let plan =
      plan_immediates(scope, device_id, offset.0, data, data_offset, size)?;
    self.with_slot(|slot| {
      apply_immediate(plan, &mut slot.invalid, |offset, data| {
        slot
          .commands
          .push(BundleCommand::Immediates { offset, data });
      });
      Ok(())
    })
  }

  fn draw(
    &self,
    vertices: js::GpuSize32,
    instances: Option<js::GpuSize32>,
    first_vertex: Option<js::GpuSize32>,
    first_instance: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    let vertices = vertices.0;
    let instances = instances.map(|value| value.0).unwrap_or(1);
    let first_vertex = first_vertex.map(|value| value.0).unwrap_or(0);
    let first_instance = first_instance.map(|value| value.0).unwrap_or(0);
    if !ranges_fit(&[(first_vertex, vertices), (first_instance, instances)]) {
      return self.with_slot(|slot| {
        slot.invalid = true;
        Ok(())
      });
    }
    self.push(BundleCommand::Draw {
      vertices,
      instances,
      first_vertex,
      first_instance,
    })
  }

  fn draw_indexed(
    &self,
    indices: js::GpuSize32,
    instances: Option<js::GpuSize32>,
    first_index: Option<js::GpuSize32>,
    base_vertex: Option<js::GpuSignedOffset32>,
    first_instance: Option<js::GpuSize32>,
  ) -> Result<(), OpError> {
    let indices = indices.0;
    let instances = instances.map(|value| value.0).unwrap_or(1);
    let first_index = first_index.map(|value| value.0).unwrap_or(0);
    let first_instance = first_instance.map(|value| value.0).unwrap_or(0);
    if !ranges_fit(&[(first_index, indices), (first_instance, instances)]) {
      return self.with_slot(|slot| {
        slot.invalid = true;
        Ok(())
      });
    }
    self.push(BundleCommand::DrawIndexed {
      indices,
      instances,
      first_index,
      base_vertex: base_vertex.map(|value| value.0).unwrap_or(0),
      first_instance,
    })
  }

  fn draw_indirect(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: js::GpuSize64,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let device_id = self.device_id()?;
    let bind = indirect_bind(
      scope,
      buffer,
      offset.0,
      16,
      device_id,
      "drawIndirect requires a GPUBuffer",
    )?;
    self.with_slot(|slot| {
      match bind {
        Some((buffer, offset)) => {
          slot
            .commands
            .push(BundleCommand::DrawIndirect { buffer, offset });
        }
        None => slot.invalid = true,
      }
      Ok(())
    })
  }

  fn draw_indexed_indirect(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
    offset: js::GpuSize64,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    let device_id = self.device_id()?;
    let bind = indirect_bind(
      scope,
      buffer,
      offset.0,
      20,
      device_id,
      "drawIndexedIndirect requires a GPUBuffer",
    )?;
    self.with_slot(|slot| {
      match bind {
        Some((buffer, offset)) => {
          slot
            .commands
            .push(BundleCommand::DrawIndexedIndirect { buffer, offset });
        }
        None => slot.invalid = true,
      }
      Ok(())
    })
  }

  fn push_debug_group(&self, label: String) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    self.with_slot(|slot| {
      slot.debug_depth = slot.debug_depth.saturating_add(1);
      slot.commands.push(BundleCommand::PushDebug(label));
      Ok(())
    })
  }

  fn pop_debug_group(&self) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    self.with_slot(|slot| {
      if slot.debug_depth == 0 {
        slot.invalid = true;
      } else {
        slot.debug_depth -= 1;
        slot.commands.push(BundleCommand::PopDebug);
      }
      Ok(())
    })
  }

  fn insert_debug_marker(&self, label: String) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    self.with_slot(|slot| {
      slot.commands.push(BundleCommand::Marker(label));
      Ok(())
    })
  }

  fn set_viewport(
    &self,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    min_depth: f64,
    max_depth: f64,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    viewport_finite(x, y, width, height, min_depth, max_depth)?;
    Err(js::unsupported("GPURenderBundleEncoder.setViewport"))
  }

  fn set_scissor_rect(
    &self,
    x: js::GpuIntegerCoordinate,
    y: js::GpuIntegerCoordinate,
    width: js::GpuIntegerCoordinate,
    height: js::GpuIntegerCoordinate,
  ) -> Result<(), OpError> {
    let _ = (x, y, width, height);
    if self.stop_if_finished()? {
      return Ok(());
    }
    Err(js::unsupported("GPURenderBundleEncoder.setScissorRect"))
  }

  fn finish(
    &self,
    scope: &mut v8::PinScope,
    descriptor: Option<v8::Local<v8::Value>>,
  ) -> Result<New<GpuRenderBundle>, OpError> {
    if self.ended.get() {
      if crate::state::device_is_lost(self.device_id) {
        return Ok(New(GpuRenderBundle {
          bundle: None,
          pipelines: Vec::new(),
          draws: 0,
          device_id: self.device_id,
          texture_uses: Vec::new(),
          depth_read_only: None,
          stencil_read_only: None,
          label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
        }));
      }
      return Err(OpError::dom(
        "InvalidStateError",
        "The render bundle encoder has finished",
      ));
    }
    self.ended.set(true);
    let slot = BUNDLES.with(|bundles| {
      bundles.borrow_mut().remove(&self.id).ok_or_else(|| {
        OpError::dom(
          "InvalidStateError",
          "The render bundle encoder has finished",
        )
      })
    })?;
    let draws = bundle_draw_count(&slot);
    let draws_bad = bundle_draws_exceed(&slot.commands);
    let unbalanced = slot.debug_depth != 0;
    let device_id = slot.device_id;
    let texture_uses = slot.texture_uses.clone();
    let depth_read_only = slot.depth_read_only;
    let stencil_read_only = slot.stencil_read_only;
    // An invalid bundle is not built. An empty stand-in would still be
    // executed by the parent pass, and that pass keeps a Metal command
    // buffer when the test does not submit it.
    if slot.invalid || draws_bad || unbalanced {
      crate::state::report_validation(
        device_id,
        "The render bundle encoder is invalid",
      );
      return Ok(New(GpuRenderBundle {
        bundle: None,
        pipelines: Vec::new(),
        draws,
        device_id,
        texture_uses,
        depth_read_only,
        stencil_read_only,
        label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
      }));
    }
    let pipelines = bundle_pipelines(&slot);
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
      finish_bundle(slot)
    }));
    let (bundle, pipelines) = match built {
      Ok(bundle) => (Some(bundle), pipelines),
      Err(payload) => {
        // wgpu panics when the recorded pipeline targets do not match the
        // bundle formats. A lost device is not a validation error.
        if !device_lost_panic(payload.as_ref()) {
          crate::state::report_validation(
            device_id,
            "The render bundle is invalid",
          );
        }
        (None, Vec::new())
      }
    };
    Ok(New(GpuRenderBundle {
      bundle,
      pipelines,
      draws,
      device_id,
      texture_uses,
      depth_read_only,
      stencil_read_only,
      label: ObjectLabel::new(descriptor_label(scope, descriptor)?),
    }))
  }
}

impl GpuRenderBundleEncoder {
  fn stop_if_finished(&self) -> Result<bool, OpError> {
    if !self.ended.get() {
      return Ok(false);
    }
    if !crate::state::device_is_lost(self.device_id) {
      crate::state::report_validation(
        self.device_id,
        "The render bundle encoder has finished",
      );
    }
    Ok(true)
  }

  fn limits(&self) -> Result<u32, OpError> {
    BUNDLES.with(|bundles| {
      bundles
        .borrow()
        .get(&self.id)
        .map(|slot| slot.max_vertex_buffers)
        .ok_or_else(|| {
          OpError::dom(
            "InvalidStateError",
            "The render bundle encoder has finished",
          )
        })
    })
  }

  fn device_id(&self) -> Result<u64, OpError> {
    BUNDLES.with(|bundles| {
      bundles
        .borrow()
        .get(&self.id)
        .map(|slot| slot.device_id)
        .ok_or_else(|| {
          OpError::dom(
            "InvalidStateError",
            "The render bundle encoder has finished",
          )
        })
    })
  }

  fn push(&self, command: BundleCommand) -> Result<(), OpError> {
    self.with_slot(|slot| {
      slot.commands.push(command);
      Ok(())
    })
  }

  fn with_slot(
    &self,
    body: impl FnOnce(&mut BundleSlot) -> Result<(), OpError>,
  ) -> Result<(), OpError> {
    if self.stop_if_finished()? {
      return Ok(());
    }
    BUNDLES.with(|bundles| {
      let mut bundles = bundles.borrow_mut();
      let slot = bundles.get_mut(&self.id).ok_or_else(|| {
        OpError::dom(
          "InvalidStateError",
          "The render bundle encoder has finished",
        )
      })?;
      body(slot)
    })
  }
}

pub struct GpuRenderBundle {
  bundle: Option<wgpu::RenderBundle>,
  /// Pipelines recorded in the bundle, in order. `executeBundles` binds them
  /// on the pass before the bundle runs so a stencil reference is applied.
  pipelines: Vec<wgpu::RenderPipeline>,
  draws: u64,
  device_id: u64,
  texture_uses: Vec<resource::TextureUse>,
  /// See `BundleSlot`. Compared with the pass at `executeBundles`.
  depth_read_only: Option<bool>,
  stencil_read_only: Option<bool>,
  label: ObjectLabel,
}

unsafe impl v8::cppgc::GarbageCollected for GpuRenderBundle {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPURenderBundle"
  }
}

#[op(name = "GPURenderBundle")]
impl GpuRenderBundle {
  #[getter]
  fn label(&self) -> String {
    self.label.get()
  }

  #[setter]
  fn label(&self, value: String) {
    self.label.set(value);
  }
}

fn descriptor_label(
  scope: &mut v8::PinScope,
  descriptor: Option<v8::Local<v8::Value>>,
) -> Result<Option<String>, OpError> {
  let Some(value) = descriptor else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  let Some(object) = js::object(scope, value) else {
    return Ok(None);
  };
  resource::optional_label(scope, object)
}

fn host_bundle<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> Option<&'s GpuRenderBundle> {
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let host =
    unsafe { yuzuko_core::op::host_ref::<GpuRenderBundle>(scope, object) }?;
  let ptr = host.get() as *const GpuRenderBundle;
  let _host = host;
  Some(unsafe { &*ptr })
}

/// wgpu `set_immediates` requires a current pipeline and rejects bytes past
/// that pipeline layout's immediate size. WebGPU stores the bytes either way
/// and checks the range against `maxImmediateSize` only. Hold writes until a
/// pipeline is set, keep them for a later pipeline, and hand wgpu only the
/// prefix that the current layout accepts.
struct ImmediateReplay {
  ready: bool,
  /// `Some` clamps to an explicit layout. `None` is an automatic layout.
  limit: Option<u32>,
  history: Vec<(u32, Vec<u8>)>,
}

impl ImmediateReplay {
  fn new() -> Self {
    Self {
      ready: false,
      limit: None,
      history: Vec::new(),
    }
  }

  fn pipeline_set(
    &mut self,
    limit: Option<u32>,
    mut write: impl FnMut(u32, &[u8]),
  ) {
    self.ready = true;
    self.limit = limit;
    for (offset, data) in &self.history {
      if let Some(bytes) = clamp_immediate(limit, *offset, data) {
        write(*offset, bytes);
      }
    }
  }

  fn write(&mut self, offset: u32, data: &[u8], emit: impl FnOnce(u32, &[u8])) {
    if self.ready
      && let Some(bytes) = clamp_immediate(self.limit, offset, data)
    {
      emit(offset, bytes);
    }
    self.history.push((offset, data.to_vec()));
  }

  /// `executeBundles` drops the pass's immediate state. Earlier writes must
  /// not come back on the next `setPipeline`.
  fn invalidate(&mut self) {
    self.history.clear();
  }
}

/// `None` keeps the whole write. An explicit layout drops a write that starts
/// past it and shortens one that crosses the end. Both ends are multiples of
/// 4, so the shortened slice stays aligned.
fn clamp_immediate(
  limit: Option<u32>,
  offset: u32,
  data: &[u8],
) -> Option<&[u8]> {
  let Some(limit) = limit else {
    return Some(data);
  };
  if offset >= limit || data.is_empty() {
    return None;
  }
  let room = (limit - offset) as usize;
  Some(&data[..room.min(data.len())])
}

fn replay_render(encoder: &mut wgpu::CommandEncoder, record: &PassRecord) {
  let colors = record
    .colors
    .iter()
    .map(|color| {
      color.as_ref().map(|color| wgpu::RenderPassColorAttachment {
        view: &color.view,
        depth_slice: color.depth_slice,
        resolve_target: color.resolve.as_ref(),
        ops: wgpu::Operations {
          load: match color.clear {
            Some(color) => wgpu::LoadOp::Clear(color),
            None => wgpu::LoadOp::Load,
          },
          store: if color.store {
            wgpu::StoreOp::Store
          } else {
            wgpu::StoreOp::Discard
          },
        },
      })
    })
    .collect::<Vec<_>>();
  let depth =
    record
      .depth
      .as_ref()
      .map(|depth| wgpu::RenderPassDepthStencilAttachment {
        view: &depth.view,
        depth_ops: depth.depth_ops,
        stencil_ops: depth.stencil_ops,
      });
  let timestamps =
    record
      .timestamps
      .as_ref()
      .map(|write| wgpu::RenderPassTimestampWrites {
        query_set: &write.query_set,
        beginning_of_pass_write_index: write.beginning,
        end_of_pass_write_index: write.end,
      });
  let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
    label: Some("yuzuko-webgpu"),
    color_attachments: &colors,
    depth_stencil_attachment: depth,
    timestamp_writes: timestamps,
    occlusion_query_set: record.occlusion.as_ref(),
    multiview_mask: None,
  });
  let mut vertices = ReplayVertices::new();
  let mut immediates = ImmediateReplay::new();
  let mut stencil_reference = None;
  for command in &record.commands {
    match command {
      PassCommand::Pipeline(pipeline, steps, limit) => {
        pass.set_pipeline(pipeline);
        immediates.pipeline_set(*limit, |offset, data| {
          pass.set_immediates(offset, data);
        });
        vertices.pipeline(steps);
        vertices.apply_pass(&mut pass);
      }
      PassCommand::Vertex {
        slot,
        buffer,
        offset,
        size,
      } => {
        vertices.vertex(*slot, buffer, *offset, *size);
        vertices.apply_pass(&mut pass);
      }
      PassCommand::Index {
        buffer,
        format,
        offset,
        size,
      } => pass.set_index_buffer(buffer_slice(buffer, *offset, *size), *format),
      PassCommand::Bind {
        index,
        group,
        offsets,
      } => pass.set_bind_group(*index, group.as_ref(), offsets),
      PassCommand::Draw {
        vertices,
        instances,
        first_vertex,
        first_instance,
      } => pass.draw(
        *first_vertex..first_vertex.saturating_add(*vertices),
        *first_instance..first_instance.saturating_add(*instances),
      ),
      PassCommand::DrawIndexed {
        indices,
        instances,
        first_index,
        base_vertex,
        first_instance,
      } => pass.draw_indexed(
        *first_index..first_index.saturating_add(*indices),
        *base_vertex,
        *first_instance..first_instance.saturating_add(*instances),
      ),
      PassCommand::DrawIndirect { buffer, offset } => {
        pass.draw_indirect(buffer, *offset);
      }
      PassCommand::DrawIndexedIndirect { buffer, offset } => {
        pass.draw_indexed_indirect(buffer, *offset);
      }
      PassCommand::BeginOcclusion(index) => pass.begin_occlusion_query(*index),
      PassCommand::EndOcclusion => pass.end_occlusion_query(),
      PassCommand::Bundles { bundles, pipelines } => {
        if let Some(reference) = stencil_reference {
          for pipeline in pipelines {
            pass.set_pipeline(pipeline);
            pass.set_stencil_reference(reference);
          }
        }
        immediates.invalidate();
        pass.execute_bundles(bundles.iter());
      }
      PassCommand::Viewport {
        x,
        y,
        width,
        height,
        min_depth,
        max_depth,
      } => pass.set_viewport(*x, *y, *width, *height, *min_depth, *max_depth),
      PassCommand::Scissor {
        x,
        y,
        width,
        height,
      } => pass.set_scissor_rect(*x, *y, *width, *height),
      PassCommand::PushDebug(label) => pass.push_debug_group(label),
      PassCommand::PopDebug => pass.pop_debug_group(),
      PassCommand::Marker(label) => pass.insert_debug_marker(label),
      PassCommand::WriteTimestamp { query_set, index } => {
        pass.write_timestamp(query_set, *index);
      }
      PassCommand::BlendConstant(color) => pass.set_blend_constant(*color),
      PassCommand::StencilReference(reference) => {
        stencil_reference = Some(*reference);
        pass.set_stencil_reference(*reference);
      }
      PassCommand::Immediates { offset, data } => {
        immediates.write(*offset, data, |offset, data| {
          pass.set_immediates(offset, data);
        });
      }
    }
  }
  if record.draws_exceeded {
    // wgpu does not count draws. An out-of-range scissor is the validation
    // error an error scope observes. The message names the scissor.
    pass.set_scissor_rect(0, 0, u32::MAX, u32::MAX);
  }
}

fn replay_compute(encoder: &mut wgpu::CommandEncoder, record: &ComputeRecord) {
  let timestamps =
    record
      .timestamps
      .as_ref()
      .map(|write| wgpu::ComputePassTimestampWrites {
        query_set: &write.query_set,
        beginning_of_pass_write_index: write.beginning,
        end_of_pass_write_index: write.end,
      });
  let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
    label: Some("yuzuko-webgpu"),
    timestamp_writes: timestamps,
  });
  let mut immediates = ImmediateReplay::new();
  for command in &record.commands {
    match command {
      ComputeCommand::Pipeline(pipeline, limit) => {
        pass.set_pipeline(pipeline);
        immediates.pipeline_set(*limit, |offset, data| {
          pass.set_immediates(offset, data);
        });
      }
      ComputeCommand::Bind {
        index,
        group,
        offsets,
      } => pass.set_bind_group(*index, group.as_ref(), offsets),
      ComputeCommand::Dispatch { x, y, z } => {
        pass.dispatch_workgroups(*x, *y, *z)
      }
      ComputeCommand::DispatchIndirect { buffer, offset } => {
        pass.dispatch_workgroups_indirect(buffer, *offset);
      }
      ComputeCommand::PushDebug(label) => pass.push_debug_group(label),
      ComputeCommand::PopDebug => pass.pop_debug_group(),
      ComputeCommand::Marker(label) => pass.insert_debug_marker(label),
      ComputeCommand::WriteTimestamp { query_set, index } => {
        pass.write_timestamp(query_set, *index);
      }
      ComputeCommand::Immediates { offset, data } => {
        immediates.write(*offset, data, |offset, data| {
          pass.set_immediates(offset, data);
        });
      }
    }
  }
}

fn device_lost_panic(payload: &(dyn std::any::Any + Send)) -> bool {
  let message = payload
    .downcast_ref::<&str>()
    .copied()
    .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
  message.is_some_and(|message| message.contains("device is lost"))
}

fn bundle_pipelines(slot: &BundleSlot) -> Vec<wgpu::RenderPipeline> {
  slot
    .commands
    .iter()
    .filter_map(|command| match command {
      BundleCommand::Pipeline(pipeline, _, _) => Some(pipeline.clone()),
      _ => None,
    })
    .collect()
}

fn finish_bundle(slot: BundleSlot) -> wgpu::RenderBundle {
  let mut encoder = slot.device.create_render_bundle_encoder(
    &wgpu::RenderBundleEncoderDescriptor {
      label: None,
      color_formats: &slot.colors,
      depth_stencil: slot.depth,
      sample_count: slot.sample_count,
      multiview: None,
    },
  );
  let mut vertices = ReplayVertices::new();
  let mut immediates = ImmediateReplay::new();
  for command in &slot.commands {
    match command {
      BundleCommand::Pipeline(pipeline, steps, limit) => {
        encoder.set_pipeline(pipeline);
        immediates.pipeline_set(*limit, |offset, data| {
          encoder.set_immediates(offset, data);
        });
        vertices.pipeline(steps);
        vertices.apply_bundle(&mut encoder);
      }
      BundleCommand::Vertex {
        slot,
        buffer,
        offset,
        size,
      } => {
        vertices.vertex(*slot, buffer, *offset, *size);
        vertices.apply_bundle(&mut encoder);
      }
      BundleCommand::Index {
        buffer,
        format,
        offset,
        size,
      } => {
        encoder.set_index_buffer(buffer_slice(buffer, *offset, *size), *format)
      }
      BundleCommand::Bind {
        index,
        group,
        offsets,
      } => encoder.set_bind_group(*index, group.as_ref(), offsets),
      BundleCommand::Draw {
        vertices,
        instances,
        first_vertex,
        first_instance,
      } => encoder.draw(
        *first_vertex..first_vertex.saturating_add(*vertices),
        *first_instance..first_instance.saturating_add(*instances),
      ),
      BundleCommand::DrawIndexed {
        indices,
        instances,
        first_index,
        base_vertex,
        first_instance,
      } => encoder.draw_indexed(
        *first_index..first_index.saturating_add(*indices),
        *base_vertex,
        *first_instance..first_instance.saturating_add(*instances),
      ),
      BundleCommand::DrawIndirect { buffer, offset } => {
        encoder.draw_indirect(buffer, *offset);
      }
      BundleCommand::DrawIndexedIndirect { buffer, offset } => {
        encoder.draw_indexed_indirect(buffer, *offset);
      }
      BundleCommand::Immediates { offset, data } => {
        immediates.write(*offset, data, |offset, data| {
          encoder.set_immediates(offset, data);
        });
      }
      // wgpu 30's `RenderBundleEncoder` has no debug commands. Balance is
      // checked before this replay. The label is still part of the recorded
      // command; the page cannot observe whether the group reached Metal.
      BundleCommand::PushDebug(label) => {
        let _ = label;
      }
      BundleCommand::PopDebug => {}
      BundleCommand::Marker(label) => {
        let _ = label;
      }
    }
  }
  encoder.finish(&wgpu::RenderBundleDescriptor { label: None })
}

fn buffer_slice(
  buffer: &wgpu::Buffer,
  offset: u64,
  size: Option<u64>,
) -> wgpu::BufferSlice<'_> {
  match size {
    Some(size) => buffer.slice(offset..offset + size),
    None => buffer.slice(offset..),
  }
}

struct ReplayVertices {
  steps: Arc<[Option<resource::VertexStep>]>,
  bound: Vec<Option<(wgpu::Buffer, u64, Option<u64>)>>,
}

impl ReplayVertices {
  fn new() -> Self {
    Self {
      steps: Arc::from([]),
      bound: Vec::new(),
    }
  }

  fn pipeline(&mut self, steps: &Arc<[Option<resource::VertexStep>]>) {
    self.steps = Arc::clone(steps);
  }

  fn vertex(
    &mut self,
    slot: u32,
    buffer: &Option<wgpu::Buffer>,
    offset: u64,
    size: Option<u64>,
  ) {
    let slot = slot as usize;
    if self.bound.len() <= slot {
      self.bound.resize_with(slot + 1, || None);
    }
    self.bound[slot] = buffer.clone().map(|buffer| (buffer, offset, size));
  }

  fn apply_pass(&self, pass: &mut wgpu::RenderPass<'_>) {
    self.apply(|slot, slice| pass.set_vertex_buffer(slot, slice));
  }

  fn apply_bundle(&self, encoder: &mut wgpu::RenderBundleEncoder<'_>) {
    self.apply(|slot, slice| encoder.set_vertex_buffer(slot, slice));
  }

  fn apply(&self, mut set: impl FnMut(u32, Option<wgpu::BufferSlice<'_>>)) {
    let pad = vertex_pad();
    for (index, binding) in self.bound.iter().enumerate() {
      let slot = index as u32;
      match binding {
        None => set(slot, None),
        Some((buffer, offset, size)) => {
          let step = self.steps.get(index).and_then(|step| step.as_ref());
          set(
            slot,
            replay_slice(buffer, *offset, *size, step, pad.as_ref()),
          );
        }
      }
    }
  }
}

/// A zero-length slice panics. A stride of 0 that is shorter than the
/// attribute is valid for an indexed or indirect draw, and Metal rejects it
/// on a later submit. Replay a zero pad large enough for that attribute.
fn replay_slice<'a>(
  buffer: &'a wgpu::Buffer,
  offset: u64,
  size: Option<u64>,
  step: Option<&resource::VertexStep>,
  pad: Option<&'a wgpu::Buffer>,
) -> Option<wgpu::BufferSlice<'a>> {
  let bound = size.unwrap_or_else(|| buffer.size().saturating_sub(offset));
  let short = step.is_some_and(|step| step.stride == 0 && bound < step.last);
  if short || size == Some(0) {
    let needed = step
      .filter(|step| short && step.last > 0)
      .map(|step| step.last.next_multiple_of(4).max(4))
      .unwrap_or(4);
    if let Some(pad) = pad.filter(|pad| pad.size() >= needed) {
      return Some(pad.slice(0..needed));
    }
    if buffer.size() >= needed {
      return Some(buffer.slice(0..needed));
    }
    if buffer.size() >= 4 {
      return Some(buffer.slice(0..4));
    }
    return None;
  }
  Some(buffer_slice(buffer, offset, size))
}

enum StepDraw {
  Arrays {
    vertices: u32,
    instances: u32,
    first_vertex: u32,
    first_instance: u32,
  },
  Indexed {
    instances: u32,
    first_instance: u32,
  },
  Indirect,
}

struct VertexBinding {
  steps: Arc<[Option<resource::VertexStep>]>,
  bound: Vec<Option<u64>>,
}

impl VertexBinding {
  fn new() -> Self {
    Self {
      steps: Arc::from([]),
      bound: Vec::new(),
    }
  }

  fn pipeline(&mut self, steps: &Arc<[Option<resource::VertexStep>]>) {
    self.steps = Arc::clone(steps);
  }

  fn vertex(&mut self, slot: u32, bytes: Option<u64>) {
    let slot = slot as usize;
    if self.bound.len() <= slot {
      self.bound.resize(slot + 1, None);
    }
    self.bound[slot] = bytes;
  }

  fn exceeds(&self, draw: StepDraw) -> bool {
    for (slot, step) in self.steps.iter().enumerate() {
      let Some(step) = step else {
        continue;
      };
      let Some(size) = self.bound.get(slot).copied().flatten() else {
        return true;
      };
      let Some(count) = stride_count(step, &draw) else {
        continue;
      };
      if count == 0 {
        continue;
      }
      let needed = step
        .stride
        .saturating_mul(count - 1)
        .saturating_add(step.last);
      if size < needed {
        return true;
      }
    }
    false
  }
}

fn stride_count(step: &resource::VertexStep, draw: &StepDraw) -> Option<u64> {
  match draw {
    StepDraw::Indirect => None,
    StepDraw::Indexed {
      instances,
      first_instance,
    } => step
      .instance
      .then_some(u64::from(*first_instance) + u64::from(*instances)),
    StepDraw::Arrays {
      vertices,
      instances,
      first_vertex,
      first_instance,
    } => Some(if step.instance {
      u64::from(*first_instance) + u64::from(*instances)
    } else {
      u64::from(*first_vertex) + u64::from(*vertices)
    }),
  }
}

fn bound_bytes(buffer: &wgpu::Buffer, offset: u64, size: Option<u64>) -> u64 {
  size.unwrap_or_else(|| buffer.size().saturating_sub(offset))
}

fn pass_draws_exceed(commands: &[PassCommand]) -> bool {
  let mut binding = VertexBinding::new();
  for command in commands {
    match command {
      PassCommand::Pipeline(_, steps, _) => binding.pipeline(steps),
      PassCommand::Vertex {
        slot,
        buffer,
        offset,
        size,
      } => {
        let bytes = buffer
          .as_ref()
          .map(|buffer| bound_bytes(buffer, *offset, *size));
        binding.vertex(*slot, bytes);
      }
      PassCommand::Draw {
        vertices,
        instances,
        first_vertex,
        first_instance,
      } if binding.exceeds(StepDraw::Arrays {
        vertices: *vertices,
        instances: *instances,
        first_vertex: *first_vertex,
        first_instance: *first_instance,
      }) =>
      {
        return true;
      }
      PassCommand::DrawIndexed {
        instances,
        first_instance,
        ..
      } if binding.exceeds(StepDraw::Indexed {
        instances: *instances,
        first_instance: *first_instance,
      }) =>
      {
        return true;
      }
      PassCommand::DrawIndirect { .. }
      | PassCommand::DrawIndexedIndirect { .. }
        if binding.exceeds(StepDraw::Indirect) =>
      {
        return true;
      }
      _ => {}
    }
  }
  false
}

fn bundle_draws_exceed(commands: &[BundleCommand]) -> bool {
  let mut binding = VertexBinding::new();
  for command in commands {
    match command {
      BundleCommand::Pipeline(_, steps, _) => binding.pipeline(steps),
      BundleCommand::Vertex {
        slot,
        buffer,
        offset,
        size,
      } => {
        let bytes = buffer
          .as_ref()
          .map(|buffer| bound_bytes(buffer, *offset, *size));
        binding.vertex(*slot, bytes);
      }
      BundleCommand::Draw {
        vertices,
        instances,
        first_vertex,
        first_instance,
      } if binding.exceeds(StepDraw::Arrays {
        vertices: *vertices,
        instances: *instances,
        first_vertex: *first_vertex,
        first_instance: *first_instance,
      }) =>
      {
        return true;
      }
      BundleCommand::DrawIndexed {
        instances,
        first_instance,
        ..
      } if binding.exceeds(StepDraw::Indexed {
        instances: *instances,
        first_instance: *first_instance,
      }) =>
      {
        return true;
      }
      BundleCommand::DrawIndirect { .. }
      | BundleCommand::DrawIndexedIndirect { .. }
        if binding.exceeds(StepDraw::Indirect) =>
      {
        return true;
      }
      _ => {}
    }
  }
  false
}

enum ImmediatePlan {
  Keep,
  Invalid,
  Write { offset: u32, data: Vec<u8> },
}

fn plan_immediates(
  scope: &mut v8::PinScope,
  device_id: u64,
  offset: u32,
  data: v8::Local<v8::Value>,
  data_offset: Option<js::GpuSize64>,
  size: Option<js::GpuSize64>,
) -> Result<ImmediatePlan, OpError> {
  let bytes = crate::device::copy_source(
    scope,
    data,
    data_offset.map(|value| value.0),
    size.map(|value| value.0),
    "setImmediates",
  )?;
  let len = bytes.len() as u64;
  let end = u64::from(offset).saturating_add(len);
  let max = crate::state::max_immediate_size(device_id).unwrap_or(0) as u64;
  let enabled = crate::state::has_immediates(device_id).unwrap_or(false);
  // A zero-length write is in range when the offset is. Bytes require the
  // feature. An unaligned offset or a range past the device limit invalidates
  // the encoder. That error is reported when the encoder finishes, which is
  // when `validateFinish` looks. An unaligned byte length already threw
  // `OperationError` from the copy.
  let ok =
    offset.is_multiple_of(4) && end <= max && (bytes.is_empty() || enabled);
  if !ok {
    return Ok(ImmediatePlan::Invalid);
  }
  if bytes.is_empty() {
    return Ok(ImmediatePlan::Keep);
  }
  Ok(ImmediatePlan::Write {
    offset,
    data: bytes,
  })
}

fn apply_immediate(
  plan: ImmediatePlan,
  invalid: &mut bool,
  write: impl FnOnce(u32, Vec<u8>),
) {
  match plan {
    ImmediatePlan::Keep => {}
    ImmediatePlan::Invalid => *invalid = true,
    ImmediatePlan::Write { offset, data } => write(offset, data),
  }
}

fn encoder_features(id: u64) -> Result<wgpu::Features, OpError> {
  ENCODERS.with(|encoders| {
    encoders
      .borrow()
      .get(&id)
      .map(|slot| slot.features)
      .ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })
  })
}

fn require_timestamp_write(
  features: wgpu::Features,
  inside: wgpu::Features,
) -> Result<(), OpError> {
  if features.contains(wgpu::Features::TIMESTAMP_QUERY | inside) {
    Ok(())
  } else {
    Err(OpError::dom(
      "NotSupportedError",
      "timestamp-query is not enabled",
    ))
  }
}

/// A destroyed set's deferred resolve unwraps the snatched set. Recording one
/// past the last query makes the later submit a validation error. `u32::MAX`
/// is still in range.
fn timestamp_query(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  query_index: u32,
) -> Result<(wgpu::QuerySet, u32, u64), OpError> {
  let query = resource::host_query_set(scope, value)
    .ok_or_else(|| OpError::type_("writeTimestamp requires a GPUQuerySet"))?;
  if query.kind() != QueryKind::Timestamp {
    return Err(OpError::type_(
      "writeTimestamp requires a timestamp query set",
    ));
  }
  let index = if query.is_destroyed() {
    query.query_count()
  } else {
    query_index
  };
  Ok((query.query_set(), index, query.device_id()))
}

fn report_finished_encoder(device_id: u64, device_lost: bool) {
  if device_lost || crate::state::device_is_lost(device_id) {
    return;
  }
  crate::state::report_validation(device_id, "The command encoder is finished");
}

fn note_ended_pass(encoder: u64, message: &str) -> Result<(), OpError> {
  if device_lost_for_encoder(encoder) {
    return Ok(());
  }
  let Some(device_id) = ENCODERS.with(|encoders| {
    encoders.borrow().get(&encoder).map(|slot| slot.device_id)
  }) else {
    return Ok(());
  };
  if crate::state::device_is_lost(device_id) {
    return Ok(());
  }
  crate::state::report_validation(device_id, message);
  Ok(())
}

/// A locked encoder (a pass is open) becomes invalid and records nothing.
/// The validation error waits until `finish`. An ended encoder records a
/// validation error now. `true` means the caller must not touch wgpu.
fn command_stopped(slot: &mut EncoderSlot) -> bool {
  if slot.pass.is_some() {
    slot.invalid = true;
    return true;
  }
  if slot.encoder.is_none() {
    report_finished_encoder(slot.device_id, slot.device_lost);
    return true;
  }
  false
}

fn with_idle_encoder(
  id: u64,
  body: impl FnOnce(&mut wgpu::CommandEncoder) -> Result<(), OpError>,
) -> Result<(), OpError> {
  ENCODERS.with(|encoders| {
    let mut encoders = encoders.borrow_mut();
    let slot = encoders.get_mut(&id).ok_or_else(|| {
      OpError::dom("InvalidStateError", "The command encoder is finished")
    })?;
    if command_stopped(slot) {
      return Ok(());
    }
    let Some(encoder) = slot.encoder.as_mut() else {
      return Ok(());
    };
    body(encoder)
  })
}

fn note_draws(record: &mut PassRecord, count: u64) {
  if count == 0 {
    return;
  }
  let next = record.draws.saturating_add(count);
  if next > record.max_draws {
    record.draws_exceeded = true;
  }
  record.draws = next;
}

fn bundle_draw_count(slot: &BundleSlot) -> u64 {
  slot
    .commands
    .iter()
    .filter(|command| {
      matches!(
        command,
        BundleCommand::Draw { .. }
          | BundleCommand::DrawIndexed { .. }
          | BundleCommand::DrawIndirect { .. }
          | BundleCommand::DrawIndexedIndirect { .. }
      )
    })
    .count() as u64
}

const DEFAULT_MAX_DRAWS: u64 = 50_000_000;

fn max_draw_count(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<u64, OpError> {
  let Some(value) = js::get(scope, descriptor, "maxDrawCount")? else {
    return Ok(DEFAULT_MAX_DRAWS);
  };
  js::u64_value(scope, value)
}

fn viewport_finite(
  x: f64,
  y: f64,
  width: f64,
  height: f64,
  min_depth: f64,
  max_depth: f64,
) -> Result<[f64; 6], OpError> {
  let values = [x, y, width, height, min_depth, max_depth];
  if values.iter().any(|value| !value.is_finite()) {
    return Err(OpError::type_("setViewport arguments must be finite"));
  }
  Ok(values)
}

fn viewport_cast(
  values: [f64; 6],
  max_texture_dimension_2d: u32,
) -> Option<(f32, f32, f32, f32, f32, f32)> {
  let max_dimension = f64::from(max_texture_dimension_2d);
  let max_range = max_dimension * 2.0;
  let [x, y, width, height, min_depth, max_depth] = values;
  let inside = x >= -max_range
    && y >= -max_range
    && (0.0..=max_dimension).contains(&width)
    && (0.0..=max_dimension).contains(&height)
    && x + width <= max_range - 1.0
    && y + height <= max_range - 1.0
    && (0.0..=1.0).contains(&min_depth)
    && (0.0..=1.0).contains(&max_depth)
    && min_depth <= max_depth;
  if !inside {
    return None;
  }
  let cast = [
    x as f32,
    y as f32,
    width as f32,
    height as f32,
    min_depth as f32,
    max_depth as f32,
  ];
  if cast.iter().any(|value| !value.is_finite()) {
    return None;
  }
  Some((cast[0], cast[1], cast[2], cast[3], cast[4], cast[5]))
}

fn color_targets(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<Vec<Option<ColorTarget>>, OpError> {
  let value = js::get(scope, descriptor, "colorAttachments")?
    .ok_or_else(|| OpError::type_("colorAttachments is required"))?;
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_("colorAttachments must be an array"))?;
  let mut colors = Vec::new();
  for index in 0..array.length() {
    let value = js::read_index(scope, array, index)?;
    // A hole and an explicit `undefined` are an empty slot. `null` is too.
    if value.is_null() || value.is_undefined() {
      colors.push(None);
      continue;
    }
    let attachment = js::object(scope, value)
      .ok_or_else(|| OpError::type_("A color attachment must be an object"))?;
    let depth_slice = js::field_u32(scope, attachment, "depthSlice")?;
    let resolve = match js::get(scope, attachment, "resolveTarget")? {
      Some(value) if !value.is_null_or_undefined() => {
        Some(resource::attachment_view(scope, value)?)
      }
      _ => None,
    };
    let view = js::get(scope, attachment, "view")?
      .ok_or_else(|| OpError::type_("A color attachment view is required"))?;
    let view = resource::attachment_view(scope, view)?;
    let invalid =
      view.invalid || resolve.as_ref().is_some_and(|target| target.invalid);
    let load = js::get(scope, attachment, "loadOp")?
      .map(|value| js::string(scope, value))
      .transpose()?
      .unwrap_or_else(|| "load".to_string());
    let clear = if load == "clear" {
      let clear_value = js::get(scope, attachment, "clearValue")?;
      Some(clear_color(scope, clear_value)?)
    } else {
      None
    };
    let store = js::get(scope, attachment, "storeOp")?
      .map(|value| js::string(scope, value))
      .transpose()?
      .as_deref()
      != Some("discard");
    colors.push(Some(ColorTarget {
      view_destroyed: Arc::clone(&view.destroyed),
      resolve_destroyed: resolve
        .as_ref()
        .map(|attachment| Arc::clone(&attachment.destroyed)),
      view_device: view.device_id,
      resolve_device: resolve.as_ref().map(|attachment| attachment.device_id),
      view: view.view,
      resolve: resolve.map(|attachment| attachment.view),
      clear,
      store,
      depth_slice,
      invalid,
    }));
  }
  Ok(colors)
}

fn depth_target(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<Option<DepthTarget>, OpError> {
  let Some(value) = js::get(scope, descriptor, "depthStencilAttachment")?
  else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  let attachment = js::object(scope, value)
    .ok_or_else(|| OpError::type_("A depth attachment must be an object"))?;
  let view = js::get(scope, attachment, "view")?
    .filter(|value| !value.is_null_or_undefined())
    .ok_or_else(|| OpError::type_("A depth attachment view is required"))?;
  let view = resource::attachment_view(scope, view)?;
  let format = view.format;
  let transient =
    view.usage & wgpu::TextureUsages::TRANSIENT_ATTACHMENT.bits() != 0;
  let depth_ops = aspect_ops(
    scope,
    attachment,
    format.has_depth_aspect(),
    transient,
    "depth",
    depth_clear_value,
  )?;
  let stencil_ops = aspect_ops(
    scope,
    attachment,
    format.has_stencil_aspect(),
    transient,
    "stencil",
    |scope, attachment| {
      Ok(Some(
        js::field_u32(scope, attachment, "stencilClearValue")?.unwrap_or(0),
      ))
    },
  )?;
  let ops_invalid = view.invalid
    || matches!(depth_ops, AspectOps::Invalid)
    || matches!(stencil_ops, AspectOps::Invalid);
  let depth_read_only = js::get(scope, attachment, "depthReadOnly")?
    .is_some_and(|value| value.boolean_value(scope));
  let stencil_read_only = js::get(scope, attachment, "stencilReadOnly")?
    .is_some_and(|value| value.boolean_value(scope));
  Ok(Some(DepthTarget {
    destroyed: view.destroyed,
    view: view.view,
    depth_ops: match depth_ops {
      AspectOps::Write(ops) => Some(ops),
      AspectOps::None | AspectOps::Invalid => None,
    },
    stencil_ops: match stencil_ops {
      AspectOps::Write(ops) => Some(ops),
      AspectOps::None | AspectOps::Invalid => None,
    },
    device_id: view.device_id,
    depth_read_only,
    stencil_read_only,
    ops_invalid,
  }))
}

fn attachment_destroyed(record: &PassRecord) -> Vec<Arc<AtomicBool>> {
  let mut flags = Vec::new();
  for color in &record.colors {
    let Some(color) = color else {
      continue;
    };
    flags.push(Arc::clone(&color.view_destroyed));
    if let Some(flag) = &color.resolve_destroyed {
      flags.push(Arc::clone(flag));
    }
  }
  if let Some(depth) = &record.depth {
    flags.push(Arc::clone(&depth.destroyed));
  }
  flags
}

fn any_destroyed(flags: &[Arc<AtomicBool>]) -> bool {
  flags.iter().any(|flag| flag.load(Ordering::SeqCst))
}

enum AspectOps<T> {
  None,
  Write(wgpu::Operations<T>),
  /// The format has this aspect, and the load or store member does not match
  /// the read-only flag. The pass is returned and marked invalid.
  Invalid,
}

fn aspect_ops<T: Copy>(
  scope: &mut v8::PinScope,
  attachment: v8::Local<v8::Object>,
  has_aspect: bool,
  transient: bool,
  prefix: &str,
  clear_value: impl FnOnce(
    &mut v8::PinScope,
    v8::Local<v8::Object>,
  ) -> Result<Option<T>, OpError>,
) -> Result<AspectOps<T>, OpError> {
  let read_only_name = format!("{prefix}ReadOnly");
  let load_name = format!("{prefix}LoadOp");
  let store_name = format!("{prefix}StoreOp");
  let read_only = js::get(scope, attachment, &read_only_name)?
    .is_some_and(|value| value.boolean_value(scope));
  let load = js::get(scope, attachment, &load_name)?
    .map(|value| js::string(scope, value))
    .transpose()?;
  let store = js::get(scope, attachment, &store_name)?
    .map(|value| js::string(scope, value))
    .transpose()?;
  let load = match load.as_deref() {
    None => None,
    Some("load") => Some(false),
    Some("clear") => Some(true),
    Some(_) => {
      return Err(OpError::type_(format!("{load_name} is invalid")));
    }
  };
  let store = match store.as_deref() {
    None => None,
    Some("store") => Some(wgpu::StoreOp::Store),
    Some("discard") => Some(wgpu::StoreOp::Discard),
    Some(_) => {
      return Err(OpError::type_(format!("{store_name} is invalid")));
    }
  };
  // Load and store belong to an aspect the format has. `*ReadOnly` does not:
  // a depth-only pass may set `stencilReadOnly`, and a stencil-only pass may
  // set `depthReadOnly`. A mismatch invalidates the pass instead of throwing,
  // including an operation for an aspect the format does not have.
  if !has_aspect {
    if load.is_some() || store.is_some() {
      return Ok(AspectOps::Invalid);
    }
    return Ok(AspectOps::None);
  }
  // A transient attachment stores nothing. The only accepted pair is clear
  // plus discard, and the aspect is not read-only.
  if transient {
    let clear_discard =
      load == Some(true) && matches!(store, Some(wgpu::StoreOp::Discard));
    if read_only || !clear_discard {
      return Ok(AspectOps::Invalid);
    }
  }
  let mismatch = if read_only {
    load.is_some() || store.is_some()
  } else {
    load.is_none() || store.is_none()
  };
  if mismatch {
    return Ok(AspectOps::Invalid);
  }
  if read_only {
    return Ok(AspectOps::None);
  }
  let Some(store) = store else {
    return Ok(AspectOps::Invalid);
  };
  let load = if load == Some(true) {
    match clear_value(scope, attachment)? {
      Some(value) => wgpu::LoadOp::Clear(value),
      None => return Ok(AspectOps::Invalid),
    }
  } else {
    wgpu::LoadOp::Load
  };
  Ok(AspectOps::Write(wgpu::Operations { load, store }))
}

enum AttachedQuery {
  None,
  /// The value is a query set of the wrong type. The pass is still returned.
  Invalid,
  Set(wgpu::QuerySet, u64),
}

enum AttachedTimestamps {
  None,
  /// The query set is not a valid timestamp query, or the index range is not
  /// a timestamp write.
  Invalid,
  Write(TimestampWrite),
}

fn occlusion_query_set(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<AttachedQuery, OpError> {
  let Some(value) = js::get(scope, descriptor, "occlusionQuerySet")? else {
    return Ok(AttachedQuery::None);
  };
  if value.is_null_or_undefined() {
    return Ok(AttachedQuery::None);
  }
  let query = resource::host_query_set(scope, value)
    .ok_or_else(|| OpError::type_("occlusionQuerySet must be a GPUQuerySet"))?;
  if query.kind() != QueryKind::Occlusion || !query.is_valid() {
    return Ok(AttachedQuery::Invalid);
  }
  Ok(AttachedQuery::Set(query.query_set(), query.device_id()))
}

fn timestamp_writes(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
) -> Result<AttachedTimestamps, OpError> {
  let Some(value) = js::get(scope, descriptor, "timestampWrites")? else {
    return Ok(AttachedTimestamps::None);
  };
  if value.is_null_or_undefined() {
    return Ok(AttachedTimestamps::None);
  }
  let writes = js::object(scope, value)
    .ok_or_else(|| OpError::type_("timestampWrites must be an object"))?;
  let query_value = js::get(scope, writes, "querySet")?
    .ok_or_else(|| OpError::type_("timestampWrites.querySet is required"))?;
  let query =
    resource::host_query_set(scope, query_value).ok_or_else(|| {
      OpError::type_("timestampWrites.querySet must be a GPUQuerySet")
    })?;
  if query.kind() != QueryKind::Timestamp || !query.is_valid() {
    return Ok(AttachedTimestamps::Invalid);
  }
  let beginning = js::field_u32(scope, writes, "beginningOfPassWriteIndex")?;
  let end = js::field_u32(scope, writes, "endOfPassWriteIndex")?;
  let count = query.query_count();
  let in_range = |index: Option<u32>| index.is_none_or(|index| index < count);
  if (beginning.is_none() && end.is_none())
    || (beginning.is_some() && beginning == end)
    || !in_range(beginning)
    || !in_range(end)
  {
    return Ok(AttachedTimestamps::Invalid);
  }
  Ok(AttachedTimestamps::Write(TimestampWrite {
    query_set: query.query_set(),
    device_id: query.device_id(),
    beginning,
    end,
  }))
}

/// `Some` is the clear value. `None` invalidates the pass.
///
/// An omitted member uses the WebIDL default `0`. An own property whose
/// value is `undefined` does not: `depthLoadOp: "clear"` then fails at
/// `finish`. A value outside `0.0` to `1.0` fails the same way.
fn depth_clear_value(
  scope: &mut v8::PinScope,
  attachment: v8::Local<v8::Object>,
) -> Result<Option<f32>, OpError> {
  if own_undefined(scope, attachment, "depthClearValue")? {
    return Ok(None);
  }
  let Some(value) = js::get(scope, attachment, "depthClearValue")? else {
    return Ok(Some(0.0));
  };
  let Some(number) = value.number_value(scope) else {
    return Ok(None);
  };
  if !number.is_finite() || !(0.0..=1.0).contains(&number) {
    return Ok(None);
  }
  Ok(Some(number as f32))
}

fn own_undefined(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<bool, OpError> {
  v8::tc_scope!(let tc, scope);
  let Some(key) = v8::String::new(tc, name) else {
    return Err(OpError::type_("The provided value is not readable"));
  };
  let owns = object
    .has_own_property(tc, key.into())
    .ok_or_else(|| OpError::type_("The provided value is not readable"))?;
  if !owns {
    return Ok(false);
  }
  match object.get(tc, key.into()) {
    Some(value) => Ok(value.is_undefined()),
    None => Err(OpError::type_("The provided value is not readable")),
  }
}

fn bundle_attachment_invalid(
  device_id: u64,
  features: wgpu::Features,
  colors: &[Option<wgpu::TextureFormat>],
  depth: Option<&wgpu::RenderBundleDepthStencil>,
) -> Result<bool, OpError> {
  let max_colors =
    crate::device::reported_limit_named(device_id, "maxColorAttachments")?;
  let max_bytes = crate::device::reported_limit_named(
    device_id,
    "maxColorAttachmentBytesPerSample",
  )?;
  let empty = colors.iter().all(Option::is_none) && depth.is_none();
  let count_bad = u32::try_from(colors.len()).unwrap_or(u32::MAX) > max_colors;
  let color_bad = colors.iter().flatten().any(|format| {
    !resource::is_color_render_attachment(device_id, features, *format)
  });
  let depth_bad =
    depth.is_some_and(|target| !target.format.is_depth_stencil_format());
  let bytes_bad = color_attachment_bytes(colors) > max_bytes;
  Ok(empty || count_bad || color_bad || depth_bad || bytes_bad)
}

/// Spec color-attachment bytes per sample. A format with no render cost is
/// skipped; that format is already invalid as a color attachment.
fn color_attachment_bytes(formats: &[Option<wgpu::TextureFormat>]) -> u32 {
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

fn bundle_color_formats(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Vec<Option<wgpu::TextureFormat>>, OpError> {
  let value = js::get(scope, descriptor, "colorFormats")?
    .ok_or_else(|| OpError::type_("colorFormats is required"))?;
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_("colorFormats must be an array"))?;
  let mut formats = Vec::new();
  for index in 0..array.length() {
    let value = js::read_index(scope, array, index)?;
    if value.is_null() {
      formats.push(None);
      continue;
    }
    let name = js::string(scope, value)?;
    let format = resource::texture_format(&name)?;
    formats.push(Some(resource::require_texture_format(features, format)?));
  }
  Ok(formats)
}

fn bundle_depth(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Object>,
  features: wgpu::Features,
) -> Result<Option<wgpu::RenderBundleDepthStencil>, OpError> {
  let Some(value) = js::get(scope, descriptor, "depthStencilFormat")? else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  let name = js::string(scope, value)?;
  let format = resource::require_texture_format(
    features,
    resource::texture_format(&name)?,
  )?;
  let depth_read_only = js::get(scope, descriptor, "depthReadOnly")?
    .is_some_and(|value| value.boolean_value(scope));
  let stencil_read_only = js::get(scope, descriptor, "stencilReadOnly")?
    .is_some_and(|value| value.boolean_value(scope));
  Ok(Some(wgpu::RenderBundleDepthStencil {
    format,
    depth_read_only: depth_read_only || !format.has_depth_aspect(),
    stencil_read_only: stencil_read_only || !format.has_stencil_aspect(),
  }))
}

fn blend_color(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<wgpu::Color, OpError> {
  // An array is an object in V8. The sequence form is checked first.
  let Some(object) = js::object(scope, value) else {
    return Err(OpError::type_("The blend constant is invalid"));
  };
  if let Ok(array) = v8::Local::<v8::Array>::try_from(value) {
    return sequence_color(
      scope,
      object,
      array.length(),
      "The blend constant is invalid",
    );
  }
  if value.is_typed_array()
    && let Ok(typed) = v8::Local::<v8::TypedArray>::try_from(value)
  {
    let length = u32::try_from(typed.length()).unwrap_or(u32::MAX);
    return sequence_color(
      scope,
      object,
      length,
      "The blend constant is invalid",
    );
  }
  Ok(wgpu::Color {
    r: required_channel(scope, object, "r")?,
    g: required_channel(scope, object, "g")?,
    b: required_channel(scope, object, "b")?,
    a: optional_channel(scope, object, "a", 1.0)?,
  })
}

fn sequence_color(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  length: u32,
  invalid: &'static str,
) -> Result<wgpu::Color, OpError> {
  if length != 3 && length != 4 {
    return Err(OpError::type_(invalid));
  }
  Ok(wgpu::Color {
    r: indexed_channel(scope, object, 0, invalid)?,
    g: indexed_channel(scope, object, 1, invalid)?,
    b: indexed_channel(scope, object, 2, invalid)?,
    a: if length == 4 {
      indexed_channel(scope, object, 3, invalid)?
    } else {
      1.0
    },
  })
}

fn indexed_channel(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  index: u32,
  invalid: &str,
) -> Result<f64, OpError> {
  let value = object
    .get_index(scope, index)
    .ok_or_else(|| OpError::type_(invalid))?;
  js::finite_number(scope, value)
}

fn required_channel(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<f64, OpError> {
  let value = js::get(scope, object, name)?
    .ok_or_else(|| OpError::type_("The blend constant is invalid"))?;
  js::finite_number(scope, value)
}

fn optional_channel(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  default: f64,
) -> Result<f64, OpError> {
  match js::get(scope, object, name)? {
    Some(value) => js::finite_number(scope, value),
    None => Ok(default),
  }
}

fn clear_color(
  scope: &mut v8::PinScope,
  value: Option<v8::Local<v8::Value>>,
) -> Result<wgpu::Color, OpError> {
  let Some(value) = value else {
    return Ok(wgpu::Color::TRANSPARENT);
  };
  // An array is an object in V8. The sequence form is checked first.
  if let Ok(array) = v8::Local::<v8::Array>::try_from(value) {
    let Some(object) = js::object(scope, value) else {
      return Err(OpError::type_("The clear value is invalid"));
    };
    return sequence_color(
      scope,
      object,
      array.length(),
      "The clear value is invalid",
    );
  }
  if value.is_typed_array()
    && let Ok(typed) = v8::Local::<v8::TypedArray>::try_from(value)
  {
    let Some(object) = js::object(scope, value) else {
      return Err(OpError::type_("The clear value is invalid"));
    };
    let length = u32::try_from(typed.length()).unwrap_or(u32::MAX);
    return sequence_color(scope, object, length, "The clear value is invalid");
  }
  if let Some(object) = js::object(scope, value) {
    return Ok(wgpu::Color {
      r: color_channel(scope, object, "r", 0.0)?,
      g: color_channel(scope, object, "g", 0.0)?,
      b: color_channel(scope, object, "b", 0.0)?,
      a: color_channel(scope, object, "a", 1.0)?,
    });
  }
  Ok(wgpu::Color::TRANSPARENT)
}

fn color_channel(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  default: f64,
) -> Result<f64, OpError> {
  let Some(value) = js::get(scope, object, name)? else {
    return Ok(default);
  };
  js::finite_number(scope, value)
}

struct CopyTexture {
  texture: Option<wgpu::Texture>,
  mip_level: u32,
  origin: wgpu::Origin3d,
  aspect: wgpu::TextureAspect,
  end: CopyEnd,
  lost: bool,
}

fn copy_texture(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  role: &str,
) -> Result<CopyTexture, OpError> {
  let copy = js::object(scope, value).ok_or_else(|| {
    OpError::type_(format!("copyTextureToTexture {role} must be an object"))
  })?;
  let texture = js::get(scope, copy, "texture")?
    .and_then(|value| resource::host_texture(scope, value))
    .ok_or_else(|| {
      OpError::type_(format!("The copy {role} is not a texture"))
    })?;
  let mip_level = js::field_u32(scope, copy, "mipLevel")?.unwrap_or(0);
  let origin = copy_origin(scope, copy)?;
  let aspect = copy_aspect(scope, copy)?;
  Ok(CopyTexture {
    texture: texture.wgpu_texture(),
    mip_level,
    origin,
    aspect,
    end: texture_end(texture),
    lost: texture.is_lost(),
  })
}

fn copy_aspect(
  scope: &mut v8::PinScope,
  copy: v8::Local<v8::Object>,
) -> Result<wgpu::TextureAspect, OpError> {
  match js::get(scope, copy, "aspect")?
    .map(|value| js::string(scope, value))
    .transpose()?
    .as_deref()
  {
    None => Ok(wgpu::TextureAspect::All),
    Some(name) => resource::texture_aspect(name),
  }
}

struct CopyEnd {
  device_id: u64,
  valid: bool,
  destroyed: bool,
}

fn texture_end(texture: &resource::GpuTexture) -> CopyEnd {
  CopyEnd {
    device_id: texture.device_id(),
    valid: texture.is_valid(),
    destroyed: texture.is_destroyed(),
  }
}

fn buffer_end(buffer: &resource::GpuBuffer) -> CopyEnd {
  CopyEnd {
    device_id: buffer.device_id(),
    valid: buffer.is_valid(),
    destroyed: buffer.is_destroyed(),
  }
}

fn release_live_command_buffer() {
  let _previous = LIVE_COMMAND_BUFFERS.fetch_sub(1, Ordering::Relaxed);
}

/// Metal loses validation after 4096 unsubmitted command buffers. A buffer
/// the caller dropped is still alive until cppgc runs, so collect first.
fn retire_unsubmitted_command_buffers(scope: &mut v8::PinScope) {
  let live = LIVE_COMMAND_BUFFERS.load(Ordering::Relaxed);
  if live < COMMAND_BUFFER_COLLECT_AT {
    return;
  }
  let last = LAST_COMMAND_BUFFER_COLLECT.load(Ordering::Relaxed);
  if live.saturating_sub(last) < 32 {
    return;
  }
  scope.low_memory_notification();
  LAST_COMMAND_BUFFER_COLLECT.store(
    LIVE_COMMAND_BUFFERS.load(Ordering::Relaxed),
    Ordering::Relaxed,
  );
}

/// An invalid resource, or a resource from another device, fails at finish.
/// A destroyed resource alone fails at submit. Returns whether the copy was
/// rejected.
fn reject_image_copy(
  encoder_id: u64,
  ends: &[CopyEnd],
) -> Result<bool, OpError> {
  let encoder_device = encoder_device(encoder_id)?;
  let mut destroyed = false;
  for end in ends {
    if end.device_id != encoder_device || !end.valid {
      invalidate_encoder(encoder_id)?;
      return Ok(true);
    }
    if end.destroyed {
      destroyed = true;
    }
  }
  if destroyed {
    note_submit_destroyed(encoder_id)?;
    return Ok(true);
  }
  Ok(false)
}

pub(crate) fn copy_origin(
  scope: &mut v8::PinScope,
  copy: v8::Local<v8::Object>,
) -> Result<wgpu::Origin3d, OpError> {
  let Some(origin) = js::get(scope, copy, "origin")? else {
    return Ok(wgpu::Origin3d::ZERO);
  };
  if origin.is_null_or_undefined() {
    return Ok(wgpu::Origin3d::ZERO);
  }
  if let Ok(array) = v8::Local::<v8::Array>::try_from(origin) {
    let x = js::index_u32(scope, array, 0)?;
    let y = if array.length() > 1 {
      js::index_u32(scope, array, 1)?
    } else {
      0
    };
    let z = if array.length() > 2 {
      js::index_u32(scope, array, 2)?
    } else {
      0
    };
    return Ok(wgpu::Origin3d { x, y, z });
  }
  let object = js::object(scope, origin)
    .ok_or_else(|| OpError::type_("The copy origin is invalid"))?;
  Ok(wgpu::Origin3d {
    x: js::field_u32(scope, object, "x")?.unwrap_or(0),
    y: js::field_u32(scope, object, "y")?.unwrap_or(0),
    z: js::field_u32(scope, object, "z")?.unwrap_or(0),
  })
}

pub(crate) fn copy_extent(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<wgpu::Extent3d, OpError> {
  if let Ok(array) = v8::Local::<v8::Array>::try_from(value) {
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
    return Ok(wgpu::Extent3d {
      width,
      height,
      depth_or_array_layers: depth,
    });
  }
  let object = js::object(scope, value)
    .ok_or_else(|| OpError::type_("The copy size is invalid"))?;
  Ok(wgpu::Extent3d {
    width: js::required_u32(scope, object, "width")?,
    height: js::field_u32(scope, object, "height")?.unwrap_or(1),
    depth_or_array_layers: js::field_u32(scope, object, "depthOrArrayLayers")?
      .unwrap_or(1),
  })
}

fn host_gpu_buffer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
  message: &str,
) -> Result<&'s resource::GpuBuffer, OpError> {
  resource::host_buffer(scope, value).ok_or_else(|| OpError::type_(message))
}

fn device_lost_for_encoder(id: u64) -> bool {
  ENCODERS.with(|encoders| {
    encoders
      .borrow()
      .get(&id)
      .is_some_and(|slot| crate::state::device_is_lost(slot.device_id))
  })
}

fn lost_command_device(id: u64) -> Option<u64> {
  ENCODERS.with(|encoders| {
    encoders.borrow().get(&id).and_then(|slot| {
      crate::state::device_is_lost(slot.device_id).then_some(slot.device_id)
    })
  })
}

fn encoder_device(id: u64) -> Result<u64, OpError> {
  ENCODERS.with(|encoders| {
    encoders
      .borrow()
      .get(&id)
      .map(|slot| slot.device_id)
      .ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })
  })
}

fn encoder_limits(id: u64) -> Result<(u32, u32), OpError> {
  ENCODERS.with(|encoders| {
    encoders
      .borrow()
      .get(&id)
      .map(|slot| (slot.max_texture_dimension_2d, slot.max_vertex_buffers))
      .ok_or_else(|| {
        OpError::dom("InvalidStateError", "The command encoder is finished")
      })
  })
}

fn invalidate_encoder(id: u64) -> Result<(), OpError> {
  ENCODERS.with(|encoders| {
    let mut encoders = encoders.borrow_mut();
    let slot = encoders.get_mut(&id).ok_or_else(|| {
      OpError::dom("InvalidStateError", "The command encoder is finished")
    })?;
    if command_stopped(slot) {
      return Ok(());
    }
    slot.invalid = true;
    Ok(())
  })
}

fn note_buffer_map(
  id: u64,
  buffer: &resource::GpuBuffer,
) -> Result<(), OpError> {
  ENCODERS.with(|encoders| {
    let mut encoders = encoders.borrow_mut();
    let slot = encoders.get_mut(&id).ok_or_else(|| {
      OpError::dom("InvalidStateError", "The command encoder is finished")
    })?;
    if command_stopped(slot) {
      return Ok(());
    }
    slot.map_in_use.push(buffer.map_use_flag());
    Ok(())
  })
}

fn note_submit_destroyed(id: u64) -> Result<(), OpError> {
  ENCODERS.with(|encoders| {
    let mut encoders = encoders.borrow_mut();
    let slot = encoders.get_mut(&id).ok_or_else(|| {
      OpError::dom("InvalidStateError", "The command encoder is finished")
    })?;
    if command_stopped(slot) {
      return Ok(());
    }
    slot.submit_destroyed = true;
    Ok(())
  })
}

enum VertexBind {
  Invalid,
  Unset {
    slot: u32,
  },
  Bind {
    slot: u32,
    buffer: wgpu::Buffer,
    offset: u64,
    size: Option<u64>,
  },
}

enum IndexBind {
  Invalid,
  Skip,
  Bind {
    buffer: wgpu::Buffer,
    format: wgpu::IndexFormat,
    offset: u64,
    size: Option<u64>,
    elements: u64,
  },
}

#[allow(clippy::too_many_arguments)]
fn vertex_bind(
  scope: &mut v8::PinScope,
  slot: u32,
  value: v8::Local<v8::Value>,
  offset: Option<js::GpuSize64>,
  size: Option<js::GpuSize64>,
  max_vertex_buffers: u32,
  device_id: u64,
) -> Result<VertexBind, OpError> {
  let offset = offset.map(|value| value.0).unwrap_or(0);
  if value.is_null() {
    let size = size.map(|value| value.0).unwrap_or(0);
    if !offset.is_multiple_of(4)
      || offset.saturating_add(size) > 0
      || slot >= max_vertex_buffers
    {
      return Ok(VertexBind::Invalid);
    }
    return Ok(VertexBind::Unset { slot });
  }
  let host = host_gpu_buffer(scope, value, "A GPUBuffer is required")?;
  if host.device_id() != device_id {
    return Ok(VertexBind::Invalid);
  }
  let buffer = host.alive()?;
  let buffer_size = host.byte_size();
  let requested = size.as_ref().map(|value| value.0);
  let size_value =
    requested.unwrap_or_else(|| buffer_size.saturating_sub(offset));
  let in_range = offset.is_multiple_of(4)
    && offset.saturating_add(size_value) <= buffer_size
    && slot < max_vertex_buffers;
  let usable = host.is_valid()
    && host.usage_bits() & wgpu::BufferUsages::VERTEX.bits() != 0;
  if !in_range || !usable {
    return Ok(VertexBind::Invalid);
  }
  // A non-null size of 0 is an empty binding. `None` would replay the tail.
  let size = if size_value == 0 { Some(0) } else { requested };
  Ok(VertexBind::Bind {
    slot,
    buffer,
    offset,
    size,
  })
}

fn push_vertex(record: &mut PassRecord, bind: VertexBind) {
  match bind {
    VertexBind::Invalid => record.invalid = true,
    VertexBind::Unset { slot } => record.commands.push(PassCommand::Vertex {
      slot,
      buffer: None,
      offset: 0,
      size: None,
    }),
    VertexBind::Bind {
      slot,
      buffer,
      offset,
      size,
    } => record.commands.push(PassCommand::Vertex {
      slot,
      buffer: Some(buffer),
      offset,
      size,
    }),
  }
}

fn index_bind(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  format: &str,
  offset: Option<js::GpuSize64>,
  size: Option<js::GpuSize64>,
  device_id: u64,
) -> Result<IndexBind, OpError> {
  let format = resource::index_format(format)?;
  let host = host_gpu_buffer(scope, value, "A GPUBuffer is required")?;
  if host.device_id() != device_id {
    return Ok(IndexBind::Invalid);
  }
  let buffer = host.alive()?;
  let offset = offset.map(|value| value.0).unwrap_or(0);
  let buffer_size = host.byte_size();
  let requested = size.as_ref().map(|value| value.0);
  let size_value =
    requested.unwrap_or_else(|| buffer_size.saturating_sub(offset));
  let align = match format {
    wgpu::IndexFormat::Uint16 => 2,
    wgpu::IndexFormat::Uint32 => 4,
  };
  let in_range = offset.is_multiple_of(align)
    && offset.saturating_add(size_value) <= buffer_size;
  let usable = host.is_valid()
    && host.usage_bits() & wgpu::BufferUsages::INDEX.bits() != 0;
  if !in_range || !usable {
    return Ok(IndexBind::Invalid);
  }
  if size_value == 0 {
    return Ok(IndexBind::Skip);
  }
  Ok(IndexBind::Bind {
    buffer,
    format,
    offset,
    size: requested,
    elements: size_value / align,
  })
}

fn push_index(record: &mut PassRecord, bind: IndexBind) {
  match bind {
    IndexBind::Invalid => record.invalid = true,
    IndexBind::Skip => record.index_elements = Some(0),
    IndexBind::Bind {
      buffer,
      format,
      offset,
      size,
      elements,
    } => {
      record.index_elements = Some(elements);
      record.commands.push(PassCommand::Index {
        buffer,
        format,
        offset,
        size,
      });
    }
  }
}

fn indirect_bind(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  offset: u64,
  bytes: u64,
  device_id: u64,
  message: &str,
) -> Result<Option<(wgpu::Buffer, u64)>, OpError> {
  let host = host_gpu_buffer(scope, value, message)?;
  if host.device_id() != device_id {
    return Ok(None);
  }
  let buffer = host.alive()?;
  let in_range = offset.is_multiple_of(4)
    && offset.saturating_add(bytes) <= host.byte_size();
  let usable = host.is_valid()
    && host.usage_bits() & wgpu::BufferUsages::INDIRECT.bits() != 0;
  if !in_range || !usable {
    return Ok(None);
  }
  Ok(Some((buffer, offset)))
}

fn store_compute_bindings(
  record: &mut ComputeRecord,
  index: u32,
  uses: Vec<resource::TextureUse>,
) {
  let index = usize::try_from(index).unwrap_or(usize::MAX);
  if index >= TRACKED_BIND_GROUPS {
    return;
  }
  if record.bind_textures.len() <= index {
    record.bind_textures.resize_with(index + 1, Vec::new);
  }
  record.bind_textures[index] = uses;
}

fn note_compute_dispatch(record: &mut ComputeRecord) {
  let mut uses = Vec::new();
  for bound in &record.bind_textures {
    if resource::extend_dispatch_uses(&mut uses, bound) {
      record.invalid = true;
      return;
    }
  }
}

struct BoundGroup {
  group: Option<wgpu::BindGroup>,
  device_id: Option<u64>,
  offsets: Vec<u32>,
  texture_uses: Vec<resource::TextureUse>,
}

fn bind_group(
  scope: &mut v8::PinScope,
  group: v8::Local<v8::Value>,
  offsets: Option<v8::Local<v8::Value>>,
  start: Option<u64>,
  length: Option<u32>,
) -> Result<BoundGroup, OpError> {
  let offsets = match offsets {
    Some(value) if !value.is_null_or_undefined() => {
      offset_list(scope, value, start, length)?
    }
    _ => Vec::new(),
  };
  if group.is_null_or_undefined() {
    if !offsets.is_empty() {
      return Err(OpError::type_(
        "A null bind group cannot have dynamic offsets",
      ));
    }
    return Ok(BoundGroup {
      group: None,
      device_id: None,
      offsets,
      texture_uses: Vec::new(),
    });
  }
  let group = resource::host_bind_group(scope, group)
    .ok_or_else(|| OpError::type_("setBindGroup requires a GPUBindGroup"))?;
  Ok(BoundGroup {
    device_id: Some(group.device_id()),
    group: Some(group.group().clone()),
    offsets,
    texture_uses: group.texture_uses().to_vec(),
  })
}

fn offset_list(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  start: Option<u64>,
  length: Option<u32>,
) -> Result<Vec<u32>, OpError> {
  let object = js::object(scope, value)
    .ok_or_else(|| OpError::type_("Dynamic offsets must be a sequence"))?;
  let total_value = js::get(scope, object, "length")?
    .ok_or_else(|| OpError::type_("Dynamic offsets must be a sequence"))?;
  let total =
    yuzuko_core::modulo_u32(yuzuko_core::to_number(scope, total_value)?);
  let start = start.unwrap_or(0);
  if start > u64::from(total) {
    return Err(OpError::range("The dynamic offset range is out of range"));
  }
  let start = u32::try_from(start)
    .map_err(|_| OpError::range("The dynamic offset range is out of range"))?;
  let length = length.unwrap_or(total.saturating_sub(start));
  if start.saturating_add(length) > total {
    return Err(OpError::range("The dynamic offset range is out of range"));
  }
  let mut offsets = Vec::with_capacity(length as usize);
  for index in start..start + length {
    let item = js::read_index(scope, object, index)?;
    offsets.push(js::u32_value(scope, item)?);
  }
  Ok(offsets)
}

pub struct SubmittedCommand {
  pub buffer: Option<wgpu::CommandBuffer>,
  pub device_id: u64,
  /// Already submitted, listed twice, finished invalid, or uses a destroyed
  /// resource. The JavaScript command buffer is still consumed.
  pub rejected: bool,
}

pub fn command_buffers(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<SubmittedCommand>, OpError> {
  let array = v8::Local::<v8::Array>::try_from(value).map_err(|_| {
    OpError::type_("submit requires a sequence of command buffers")
  })?;
  let mut seen = Vec::<*const GpuCommandBuffer>::new();
  let mut commands = Vec::new();
  for index in 0..array.length() {
    let value = js::read_index(scope, array, index)?;
    let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
      OpError::type_("submit requires GPUCommandBuffer objects")
    })?;
    let host =
      unsafe { yuzuko_core::op::host_ref::<GpuCommandBuffer>(scope, object) }
        .ok_or_else(|| {
        OpError::type_("submit requires GPUCommandBuffer objects")
      })?;
    let ptr = host.get() as *const GpuCommandBuffer;
    let device_id = host.get().device_id();
    if seen.contains(&ptr) {
      commands.push(SubmittedCommand {
        buffer: None,
        device_id,
        rejected: true,
      });
      continue;
    }
    seen.push(ptr);
    match host.get().take() {
      Some((buffer, submit_destroyed, invalid)) => {
        commands.push(SubmittedCommand {
          buffer: Some(buffer),
          device_id,
          rejected: submit_destroyed || invalid,
        });
      }
      None => commands.push(SubmittedCommand {
        buffer: None,
        device_id,
        rejected: true,
      }),
    }
  }
  Ok(commands)
}

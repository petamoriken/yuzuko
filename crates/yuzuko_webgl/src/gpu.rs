//! One wgpu device per thread for WebGL contexts.
//!
//! The device is created on the first successful `getContext`, not when the
//! runtime registers the feature. The thread that owns the process device
//! uses that device, so the drawing buffer can be copied onto the window.
//! A dedicated worker keeps a separate device.

use std::cell::RefCell;
use std::time::Duration;

pub struct Gpu {
  pub device: wgpu::Device,
  pub queue: wgpu::Queue,
  // The sampled view is `placeholder_view`. This texture keeps that view's
  // resource alive for the process.
  #[allow(dead_code)]
  pub placeholder: wgpu::Texture,
  pub placeholder_view: wgpu::TextureView,
  pub zero_buffer: wgpu::Buffer,
  pub max_vertex_attribs: u32,
  /// Fragment samplers. `MAX_TEXTURE_IMAGE_UNITS`.
  pub max_fragment_textures: u32,
  /// Vertex samplers. `MAX_VERTEX_TEXTURE_IMAGE_UNITS`.
  pub max_vertex_textures: u32,
  /// `TEXTURE0` through this many units. `MAX_COMBINED_TEXTURE_IMAGE_UNITS`.
  pub max_combined_textures: u32,
  pub max_color_attachments: u32,
  pub uniform_offset_alignment: u32,
  pub vendor: String,
  pub renderer: String,
  /// `rgba32float` can be sampled. Metal, DX12, and desktop Vulkan usually have this.
  pub float32_filterable: bool,
  /// Blending a 32-bit float target. Metal enables this; some Vulkan devices do not.
  pub float32_blendable: bool,
  pub bc: bool,
  pub bc_sliced_3d: bool,
  pub etc2: bool,
  pub astc: bool,
  pub astc_sliced_3d: bool,
  pub astc_hdr: bool,
  /// Downlevel anisotropic filtering. An enable has no effect without it.
  pub anisotropic: bool,
  pub depth_stencil: bool,
  /// HLSL rejects `gl_PointSize` and `gl_PointCoord`. Direct3D 12 draws a
  /// one-pixel point instead.
  pub point_sprites: bool,
}

thread_local! {
  // Leaked for the process. Dropping wgpu during thread-local teardown
  // panics because other locals are already gone.
  static GPU: RefCell<Option<&'static Gpu>> = const { RefCell::new(None) };
}

pub fn with_gpu<R>(f: impl FnOnce(&Gpu) -> R) -> Option<R> {
  GPU.with(|slot| {
    let guard = slot.borrow();
    guard.as_ref().copied().map(f)
  })
}

pub fn ensure() -> Result<(), String> {
  if GPU.with(|slot| slot.borrow().is_some()) {
    return Ok(());
  }
  let gpu = shared_or_create()?;
  GPU.with(|slot| *slot.borrow_mut() = Some(gpu));
  Ok(())
}

/// Engine tests call `request_device` from many threads. Each thread-local
/// device is leaked, and Direct3D 12 rejects the later ones with out of
/// memory. Tests share one device. A context in the runtime still gets the
/// device of the thread that created it.
#[cfg(test)]
fn shared_or_create() -> Result<&'static Gpu, String> {
  use std::sync::Mutex;
  static SHARED: Mutex<Option<&'static Gpu>> = Mutex::new(None);
  let mut slot = SHARED.lock().unwrap_or_else(|poison| poison.into_inner());
  if let Some(gpu) = *slot {
    return Ok(gpu);
  }
  let gpu = Box::leak(Box::new(create()?));
  *slot = Some(gpu);
  Ok(gpu)
}

#[cfg(not(test))]
fn shared_or_create() -> Result<&'static Gpu, String> {
  // Tests keep the private device. The runtime adopts the process device
  // on its owner thread and does not install a handler on it.
  if !yuzuko_window::gpu_foreign() && yuzuko_window::ensure_gpu() {
    let shared = yuzuko_window::with_gpu(|adapter, device, queue| {
      finish(adapter, device.clone(), queue.clone(), false)
    });
    if let Some(gpu) = shared {
      return Ok(Box::leak(Box::new(gpu)));
    }
  }
  Ok(Box::leak(Box::new(create()?)))
}

fn create() -> Result<Gpu, String> {
  let instance = wgpu::Instance::new(instance_descriptor());
  let adapter = pollster::block_on(instance.request_adapter(
    &wgpu::RequestAdapterOptions {
      power_preference: wgpu::PowerPreference::default(),
      force_fallback_adapter: false,
      compatible_surface: None,
      apply_limit_buckets: false,
    },
  ))
  .map_err(|error| error.to_string())?;
  let limits = device_limits(&adapter);
  let available = adapter.features();
  let mut required = wgpu::Features::empty();
  for feature in [
    wgpu::Features::FLOAT32_FILTERABLE,
    wgpu::Features::FLOAT32_BLENDABLE,
    wgpu::Features::TEXTURE_COMPRESSION_BC,
    wgpu::Features::TEXTURE_COMPRESSION_ETC2,
    wgpu::Features::TEXTURE_COMPRESSION_ASTC,
    wgpu::Features::DEPTH32FLOAT_STENCIL8,
  ] {
    if available.contains(feature) {
      required |= feature;
    }
  }
  if available.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
    && available.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC_HDR)
  {
    required |= wgpu::Features::TEXTURE_COMPRESSION_ASTC_HDR;
  }
  // Sliced 3D is valid only together with the matching 2D feature.
  if available.contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    && available.contains(wgpu::Features::TEXTURE_COMPRESSION_BC_SLICED_3D)
  {
    required |= wgpu::Features::TEXTURE_COMPRESSION_BC_SLICED_3D;
  }
  if available.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
    && available.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D)
  {
    required |= wgpu::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D;
  }
  let (device, queue) =
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
      label: Some("yuzuko-webgl"),
      required_features: required,
      required_limits: limits,
      experimental_features: wgpu::ExperimentalFeatures::disabled(),
      memory_hints: wgpu::MemoryHints::default(),
      trace: wgpu::Trace::Off,
    }))
    .map_err(|error| error.to_string())?;
  Ok(finish(&adapter, device, queue, true))
}

/// `swallow` installs the handler that logs an uncaptured error. The process
/// device already has a forwarder, and a second handler would replace it.
fn finish(
  adapter: &wgpu::Adapter,
  device: wgpu::Device,
  queue: wgpu::Queue,
  swallow: bool,
) -> Gpu {
  if swallow {
    // `create_render_pipeline` reports an HLSL builtin as an internal error.
    // The default handler aborts the process. A scope records the GL error.
    // This handler covers a call that pushed no scope: it keeps the process
    // alive and leaves a trace for a validation, out-of-memory, or internal
    // error that no scope captured.
    device.on_uncaptured_error(std::sync::Arc::new(|error: wgpu::Error| {
      let kind = match &error {
        wgpu::Error::OutOfMemory { .. } => "out of memory",
        wgpu::Error::Validation { .. } => "validation",
        wgpu::Error::Internal { .. } => "internal",
      };
      eprintln!("yuzuko: uncaptured WebGL error ({kind}): {error}");
    }));
  }
  let info = adapter.get_info();
  let point_sprites = info.backend != wgpu::Backend::Dx12;
  let (vendor, renderer) = adapter_strings(&info);
  // Reported counts stay on this computation. The process device may grant
  // more, and a private device grants exactly this request.
  let limits = device_limits(adapter);
  let features = device.features();
  let anisotropic = adapter
    .get_downlevel_capabilities()
    .flags
    .contains(wgpu::DownlevelFlags::ANISOTROPIC_FILTERING);
  let placeholder = device.create_texture(&wgpu::TextureDescriptor {
    label: Some("yuzuko-webgl-placeholder"),
    size: wgpu::Extent3d {
      width: 1,
      height: 1,
      depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format: wgpu::TextureFormat::Rgba8Unorm,
    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    view_formats: &[],
  });
  let mut pixel = [0u8; 256];
  pixel[3] = 255;
  queue.write_texture(
    placeholder.as_image_copy(),
    &pixel,
    wgpu::TexelCopyBufferLayout {
      offset: 0,
      bytes_per_row: Some(256),
      rows_per_image: Some(1),
    },
    placeholder.size(),
  );
  let placeholder_view =
    placeholder.create_view(&wgpu::TextureViewDescriptor::default());
  let zero_buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgl-zero"),
    size: 256,
    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    mapped_at_creation: false,
  });
  let stage = limits
    .max_sampled_textures_per_shader_stage
    .min(limits.max_samplers_per_shader_stage);
  let (max_fragment_textures, max_vertex_textures, max_combined_textures) =
    crate::texture::unit_limits(stage);
  Gpu {
    max_vertex_attribs: limits.max_vertex_buffers.min(8),
    max_fragment_textures,
    max_vertex_textures,
    max_combined_textures,
    max_color_attachments: limits.max_color_attachments.min(4),
    uniform_offset_alignment: limits
      .min_uniform_buffer_offset_alignment
      .max(256),
    vendor,
    renderer,
    device,
    queue,
    placeholder,
    placeholder_view,
    zero_buffer,
    float32_filterable: features.contains(wgpu::Features::FLOAT32_FILTERABLE),
    float32_blendable: features.contains(wgpu::Features::FLOAT32_BLENDABLE),
    bc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
    bc_sliced_3d: features
      .contains(wgpu::Features::TEXTURE_COMPRESSION_BC_SLICED_3D),
    etc2: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2),
    astc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC),
    astc_sliced_3d: features
      .contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D),
    astc_hdr: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC_HDR),
    anisotropic,
    depth_stencil: features.contains(wgpu::Features::DEPTH32FLOAT_STENCIL8),
    point_sprites,
  }
}

fn adapter_strings(info: &wgpu::AdapterInfo) -> (String, String) {
  let vendor = match info.backend {
    wgpu::Backend::Metal => "Apple",
    wgpu::Backend::Dx12 => "Microsoft",
    wgpu::Backend::Vulkan => "Khronos",
    wgpu::Backend::Gl => "OpenGL",
    wgpu::Backend::BrowserWebGpu => "WebGPU",
    _ => "wgpu",
  };
  let renderer = if !info.name.is_empty() {
    info.name.clone()
  } else if !info.driver_info.is_empty() {
    info.driver_info.clone()
  } else {
    "wgpu".to_string()
  };
  (vendor.to_string(), renderer)
}

/// Debug labels stay off unless `WGPU_DEBUG` asks for them. Mesa 21 lavapipe
/// advertises `VK_EXT_debug_utils` without command-buffer label functions,
/// and wgpu aborts when it records a label there.
fn instance_descriptor() -> wgpu::InstanceDescriptor {
  let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
  descriptor.flags = (wgpu::InstanceFlags::from_build_config()
    - wgpu::InstanceFlags::DEBUG)
    .with_env();
  descriptor
}

fn device_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
  let supported = adapter.limits();
  let mut wanted = wgpu::Limits::downlevel_webgl2_defaults();
  if !wanted.check_limits(&supported) {
    return supported;
  }
  // WebGL 2's 16 + 16 combined units match the default of 16 per stage.
  // A fragment shader that samples more than 16 needs the adapter's limit.
  wanted.max_sampled_textures_per_shader_stage =
    supported.max_sampled_textures_per_shader_stage;
  wanted.max_samplers_per_shader_stage =
    supported.max_samplers_per_shader_stage;
  // `downlevel_webgl2_defaults` stops a 2D texture at 2048. This runtime
  // accepts textures and drawing buffers through 4096, so a larger canvas
  // would abort inside `create_texture` on a device that can hold it.
  wanted.max_texture_dimension_1d =
    supported.max_texture_dimension_1d.min(4096);
  wanted.max_texture_dimension_2d =
    supported.max_texture_dimension_2d.min(4096);
  // Varyings past these locations are packed into fewer of them.
  wanted.max_inter_stage_shader_variables =
    supported.max_inter_stage_shader_variables;
  // WebGL 2 reads 12 uniform blocks per stage, and the default uniforms
  // and the integer sampler state take two more.
  wanted.max_uniform_buffers_per_shader_stage =
    supported.max_uniform_buffers_per_shader_stage;
  // Transform feedback reruns the vertex shader as a compute shader that
  // writes storage buffers. The WebGL 2 defaults leave those limits at 0,
  // so the capture pipeline cannot be created.
  wanted.max_storage_buffers_per_shader_stage =
    supported.max_storage_buffers_per_shader_stage;
  wanted.max_storage_buffer_binding_size =
    supported.max_storage_buffer_binding_size;
  wanted.max_compute_workgroup_storage_size =
    supported.max_compute_workgroup_storage_size;
  wanted.max_compute_invocations_per_workgroup =
    supported.max_compute_invocations_per_workgroup;
  wanted.max_compute_workgroup_size_x = supported.max_compute_workgroup_size_x;
  wanted.max_compute_workgroup_size_y = supported.max_compute_workgroup_size_y;
  wanted.max_compute_workgroup_size_z = supported.max_compute_workgroup_size_z;
  wanted.max_compute_workgroups_per_dimension =
    supported.max_compute_workgroups_per_dimension;
  if wanted.check_limits(&supported) {
    wanted
  } else {
    supported
  }
}

/// How long a WebGL thread waits for a device submission or a buffer map.
pub const DEVICE_WAIT: Duration = Duration::from_secs(5);

/// `true` when queued work finished. A timeout or a poll error is `false`.
pub fn poll(device: &wgpu::Device) -> bool {
  matches!(
    device.poll(wgpu::PollType::Wait {
      submission_index: None,
      timeout: Some(DEVICE_WAIT),
    }),
    Ok(status) if status.wait_finished(),
  )
}

/// `true` when `map_async` completed. The thread does not wait past
/// [`DEVICE_WAIT`] for the device, then again for the callback.
pub fn wait_mapped(
  device: &wgpu::Device,
  receiver: &std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
) -> bool {
  if !poll(device) {
    return false;
  }
  receiver
    .recv_timeout(DEVICE_WAIT)
    .ok()
    .and_then(|result| result.ok())
    .is_some()
}

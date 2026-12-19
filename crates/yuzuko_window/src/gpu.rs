//! The process wgpu device shared by Canvas 2D and window presentation.
//!
//! Present names an explicit [`wgpu::SurfaceColorSpace`] and never `Auto`.
//! `Auto` on `Rgba16Float` resolves to linear scRGB, which is a different
//! encoding from the canvas store.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

type UncapturedHook = Arc<dyn Fn(wgpu::Error) + Send + Sync>;

static UNCAPTURED: Mutex<Option<UncapturedHook>> = Mutex::new(None);

/// Replaces the process device's uncaptured-error hook.
///
/// The device handler is installed once, when the device is created, and
/// forwards here. A later `on_uncaptured_error` would replace that handler.
/// Until a hook is set, an uncaptured error is dropped and does not abort.
pub fn set_uncaptured_hook(hook: UncapturedHook) {
  *UNCAPTURED.lock().expect("uncaptured hook") = Some(hook);
}

fn forward_uncaptured(error: wgpu::Error) {
  let hook = UNCAPTURED.lock().expect("uncaptured hook").clone();
  if let Some(hook) = hook {
    hook(error);
  }
}

struct SharedGpu {
  instance: wgpu::Instance,
  adapter: wgpu::Adapter,
  device: wgpu::Device,
  queue: wgpu::Queue,
}

thread_local! {
  // Leaked for the process. Dropping wgpu during thread-local teardown
  // panics because other locals are already gone.
  static GPU: RefCell<Option<&'static SharedGpu>> = const { RefCell::new(None) };
  static FAILED: Cell<bool> = const { Cell::new(false) };
}

static OWNER: Mutex<Option<ThreadId>> = Mutex::new(None);

/// The wgpu device already belongs to another thread.
pub fn foreign() -> bool {
  OWNER
    .lock()
    .expect("gpu owner")
    .is_some_and(|owner| owner != std::thread::current().id())
}

pub fn failed() -> bool {
  FAILED.with(Cell::get)
}

pub fn ensure() -> bool {
  if foreign() || failed() {
    return false;
  }
  if GPU.with(|slot| slot.borrow().is_some()) {
    return true;
  }
  let mut owner_slot = OWNER.lock().expect("gpu owner");
  if owner_slot.is_some() && *owner_slot != Some(std::thread::current().id()) {
    return false;
  }
  match create() {
    Ok(gpu) => {
      let gpu = Box::leak(Box::new(gpu));
      GPU.with(|slot| *slot.borrow_mut() = Some(gpu));
      *owner_slot = Some(std::thread::current().id());
      true
    }
    Err(message) => {
      FAILED.with(|flag| flag.set(true));
      if std::env::var("YUZUKO_CANVAS").ok().as_deref() == Some("gpu") {
        eprintln!("yuzuko: canvas renderer is cpu: {message}");
      }
      false
    }
  }
}

pub fn with_device<T>(
  body: impl FnOnce(&wgpu::Device, &wgpu::Queue) -> T,
) -> Option<T> {
  GPU.with(|slot| {
    let guard = slot.borrow();
    let gpu = guard.as_ref()?;
    Some(body(&gpu.device, &gpu.queue))
  })
}

pub fn with_gpu<T>(
  body: impl FnOnce(&wgpu::Adapter, &wgpu::Device, &wgpu::Queue) -> T,
) -> Option<T> {
  GPU.with(|slot| {
    let guard = slot.borrow();
    let gpu = guard.as_ref()?;
    Some(body(&gpu.adapter, &gpu.device, &gpu.queue))
  })
}

pub(crate) fn cloned_instance() -> Option<wgpu::Instance> {
  GPU.with(|slot| slot.borrow().as_ref().map(|gpu| gpu.instance.clone()))
}

pub(crate) fn cloned_parts()
-> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
  GPU.with(|slot| {
    let guard = slot.borrow();
    let gpu = guard.as_ref()?;
    Some((gpu.adapter.clone(), gpu.device.clone(), gpu.queue.clone()))
  })
}

/// Instance options for the process device and window surfaces.
///
/// A debug build leaves out debug labels unless `WGPU_DEBUG` asks for them.
/// lavapipe in Mesa 21 advertises `VK_EXT_debug_utils` without the command
/// buffer label functions, and wgpu aborts when it records a label there.
pub(crate) fn instance_descriptor() -> wgpu::InstanceDescriptor {
  let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
  descriptor.flags = (wgpu::InstanceFlags::from_build_config()
    - wgpu::InstanceFlags::DEBUG)
    .with_env();
  descriptor
}

/// `TEXTURE0` through `TEXTURE31`. WebGL does not advertise a higher count.
const WEBGL_TEXTURE_UNITS: u32 = 32;

/// WebGL 2's 12 uniform blocks per stage, plus the default uniforms and the
/// integer sampler state a WebGL context binds beside them.
const WEBGL_UNIFORM_BUFFERS: u32 = 14;

/// The limits requested for the process device: wgpu's defaults when the
/// adapter supports them, otherwise everything the adapter offers. A
/// downlevel adapter, such as a GL driver with two color attachments, would
/// reject the defaults. Sampled-texture and sampler counts still stop at 32.
/// That fallback would otherwise keep the adapter's bindless counts, which
/// WebGPU then advertises.
pub(crate) fn device_limits(adapter: &wgpu::Adapter) -> wgpu::Limits {
  let supported = adapter.limits();
  let defaults = wgpu::Limits::default();
  let mut limits = if defaults.check_limits(&supported) {
    defaults
  } else {
    supported
  };
  cap_stage_bindings(&mut limits);
  limits
}

fn cap_stage_bindings(limits: &mut wgpu::Limits) {
  limits.max_sampled_textures_per_shader_stage = limits
    .max_sampled_textures_per_shader_stage
    .min(WEBGL_TEXTURE_UNITS);
  limits.max_samplers_per_shader_stage = limits
    .max_samplers_per_shader_stage
    .min(WEBGL_TEXTURE_UNITS);
}

/// `timestamp-query`, plus writes inside encoders and passes, when the
/// adapter has each capability. The inside-encoder and inside-pass bits are
/// wgpu features. They are not WebGPU feature names. A failed device request
/// keeps this set and adds the other optional features one at a time, so a
/// rejected feature cannot drop timestamps.
fn timestamp_feature(adapter: &wgpu::Adapter) -> wgpu::Features {
  const WANTED: [wgpu::Features; 3] = [
    wgpu::Features::TIMESTAMP_QUERY,
    wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
    wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES,
  ];
  let available = adapter.features();
  let mut features = wgpu::Features::empty();
  for feature in WANTED {
    if available.contains(feature) {
      features |= feature;
    }
  }
  features
}

/// Optional features the process device requests when the adapter has them.
///
/// Every WebGPU feature bit the adapter exposes is included, including
/// `immediates`. `texture-formats-tier1` is wgpu's 16-bit normalized formats.
/// That WebGPU feature also enables `rg11b10ufloat-renderable`, so the 16-bit
/// formats are requested only when both are available. `subgroups` is wgpu's
/// `SUBGROUP` bit and is outside the WebGPU mask, so it is added on its own.
/// Subgroup barriers and vertex subgroup operations are included when the
/// adapter has them. They are not separate WebGPU feature names.
fn optional_features(adapter: &wgpu::Adapter) -> wgpu::Features {
  let available = adapter.features();
  let mut features = timestamp_feature(adapter);
  features |= available & wgpu::Features::all_webgpu_mask();
  if available.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
    && features.contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
  {
    features |= wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
  }
  if available.contains(wgpu::Features::SUBGROUP) {
    features |= wgpu::Features::SUBGROUP;
    if available.contains(wgpu::Features::SUBGROUP_BARRIER) {
      features |= wgpu::Features::SUBGROUP_BARRIER;
    }
    if available.contains(wgpu::Features::SUBGROUP_VERTEX) {
      features |= wgpu::Features::SUBGROUP_VERTEX;
    }
  }
  features
}

/// Sliced 3D compression depends on the matching base feature. 16-bit
/// normalized formats are requested after `rg11b10ufloat-renderable`.
/// Subgroup barriers and vertex subgroup operations are requested after
/// `subgroups`.
fn feature_rank(feature: wgpu::Features) -> u8 {
  if feature == wgpu::Features::TEXTURE_COMPRESSION_BC_SLICED_3D
    || feature == wgpu::Features::TEXTURE_COMPRESSION_ASTC_SLICED_3D
  {
    2
  } else if feature == wgpu::Features::TEXTURE_FORMAT_16BIT_NORM
    || feature == wgpu::Features::SUBGROUP_BARRIER
    || feature == wgpu::Features::SUBGROUP_VERTEX
  {
    1
  } else {
    0
  }
}

fn request_with(
  adapter: &wgpu::Adapter,
  features: wgpu::Features,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
  let mut limits = device_limits(adapter);
  // A non-zero immediate limit requires the feature. A request that drops
  // the feature keeps the limit at 0 so the fallback device can be created.
  if features.contains(wgpu::Features::IMMEDIATES) {
    let offered = adapter.limits().max_immediate_size & !3;
    if offered > limits.max_immediate_size {
      limits.max_immediate_size = offered;
    } else {
      limits.max_immediate_size &= !3;
    }
  } else {
    limits.max_immediate_size = 0;
  }
  let mut raised = raise_texture_units(adapter, limits.clone());
  // WebGPU's core default is 32 bytes. Apple4 and later report 64. The
  // adapter publishes this shared-device value. A JavaScript device still
  // reports 32 until `requiredLimits` raises it, and the host checks that
  // reported limit because wgpu validates against the shared device.
  let offered = adapter.limits().max_color_attachment_bytes_per_sample;
  if offered > raised.max_color_attachment_bytes_per_sample {
    let mut with_bytes = raised.clone();
    with_bytes.max_color_attachment_bytes_per_sample = offered;
    if with_bytes.check_limits(&adapter.limits()) {
      raised = with_bytes;
    }
  }
  let textures_same = raised.max_sampled_textures_per_shader_stage
    == limits.max_sampled_textures_per_shader_stage
    && raised.max_samplers_per_shader_stage
      == limits.max_samplers_per_shader_stage
    && raised.max_uniform_buffers_per_shader_stage
      == limits.max_uniform_buffers_per_shader_stage;
  let bytes_same = raised.max_color_attachment_bytes_per_sample
    == limits.max_color_attachment_bytes_per_sample;
  match request_device_raw(adapter, features, raised.clone()) {
    Ok(parts) => Ok(parts),
    Err(error) if textures_same && bytes_same => Err(error),
    Err(_) => request_device_raw(adapter, features, limits),
  }
}

/// Raises sampled-texture and sampler counts so a WebGL context on this
/// device can bind every named unit, and uniform buffers to 14 for WebGL 2's
/// uniform blocks. The process device is also the WebGPU
/// adapter, so the request stops at 32. A D3D12 or lavapipe adapter can
/// report far more, and the CTS then builds one binding for every advertised
/// sampler or sampled texture. A count already above 32 is lowered. A device
/// that rejects the higher counts keeps the base limits, still capped at 32.
fn raise_texture_units(
  adapter: &wgpu::Adapter,
  limits: wgpu::Limits,
) -> wgpu::Limits {
  raise_stage_bindings(limits, &adapter.limits())
}

fn raise_stage_bindings(
  limits: wgpu::Limits,
  supported: &wgpu::Limits,
) -> wgpu::Limits {
  let mut raised = limits.clone();
  raised.max_sampled_textures_per_shader_stage = raised
    .max_sampled_textures_per_shader_stage
    .max(supported.max_sampled_textures_per_shader_stage);
  raised.max_samplers_per_shader_stage = raised
    .max_samplers_per_shader_stage
    .max(supported.max_samplers_per_shader_stage);
  raised.max_uniform_buffers_per_shader_stage =
    raised.max_uniform_buffers_per_shader_stage.max(
      WEBGL_UNIFORM_BUFFERS.min(supported.max_uniform_buffers_per_shader_stage),
    );
  cap_stage_bindings(&mut raised);
  if raised.check_limits(supported) {
    raised
  } else {
    let mut capped = limits;
    cap_stage_bindings(&mut capped);
    capped
  }
}

fn request_device_raw(
  adapter: &wgpu::Adapter,
  features: wgpu::Features,
  limits: wgpu::Limits,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
  pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
    label: Some("yuzuko"),
    required_features: features,
    required_limits: limits,
    experimental_features: wgpu::ExperimentalFeatures::disabled(),
    memory_hints: wgpu::MemoryHints::default(),
    trace: wgpu::Trace::Off,
  }))
  .map_err(|error| error.to_string())
}

pub(crate) fn request_device(
  adapter: &wgpu::Adapter,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
  let wanted = optional_features(adapter);
  if let Ok(parts) = request_with(adapter, wanted) {
    return Ok(parts);
  }
  let timestamp = timestamp_feature(adapter);
  let mut last = String::from("The GPU device could not be created");
  let mut enabled = None;
  let mut previous = None;
  for seed in [timestamp, wgpu::Features::empty()] {
    if previous == Some(seed) {
      continue;
    }
    previous = Some(seed);
    match request_with(adapter, seed) {
      Ok(parts) => {
        drop(parts);
        enabled = Some(seed);
        break;
      }
      Err(error) => last = error,
    }
  }
  let Some(mut enabled) = enabled else {
    return Err(last);
  };
  let mut extras: Vec<wgpu::Features> = (wanted - enabled).iter().collect();
  extras.sort_by_key(|feature| feature_rank(*feature));
  for feature in extras {
    let trial = enabled | feature;
    if let Ok(parts) = request_with(adapter, trial) {
      drop(parts);
      enabled = trial;
    }
  }
  request_with(adapter, enabled)
}

/// What the canvas stores, before the surface capabilities are consulted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentRequest {
  SrgbUnorm8,
  DisplayP3Unorm8,
  /// Encoded components, including values outside 0..1. `display_p3` selects
  /// extended Display P3 over extended sRGB.
  Float16 {
    display_p3: bool,
  },
}

/// The swapchain encoding chosen for one present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentTarget {
  SrgbUnorm8,
  DisplayP3Unorm8,
  ExtendedSrgb,
  ExtendedDisplayP3,
}

/// Format and color space to configure, plus the encoding the canvas must upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentChoice {
  pub format: wgpu::TextureFormat,
  pub color_space: wgpu::SurfaceColorSpace,
  pub target: PresentTarget,
}

/// Picks a `(format, SurfaceColorSpace)` pair the surface advertises.
///
/// Display P3 uses a non-`*Srgb` unorm8 format. An `*Srgb` format applies the
/// sRGB transfer on write, and the canvas samples are already encoded. A
/// float16 store uses `Rgba16Float` with the encoded extended space. Any pair
/// the surface does not list falls back to sRGB unorm8. The color space is
/// never `Auto`.
pub(crate) fn choose_present(
  caps: &wgpu::SurfaceCapabilities,
  request: PresentRequest,
) -> Option<PresentChoice> {
  match request {
    PresentRequest::SrgbUnorm8 => srgb_choice(caps),
    PresentRequest::DisplayP3Unorm8 => {
      unorm_choice(caps, wgpu::SurfaceColorSpace::DisplayP3)
        .or_else(|| srgb_choice(caps))
    }
    PresentRequest::Float16 { display_p3 } => {
      let (space, target) = if display_p3 {
        (
          wgpu::SurfaceColorSpace::ExtendedDisplayP3,
          PresentTarget::ExtendedDisplayP3,
        )
      } else {
        (
          wgpu::SurfaceColorSpace::ExtendedSrgb,
          PresentTarget::ExtendedSrgb,
        )
      };
      if supports(caps, wgpu::TextureFormat::Rgba16Float, space) {
        Some(PresentChoice {
          format: wgpu::TextureFormat::Rgba16Float,
          color_space: space,
          target,
        })
      } else {
        srgb_choice(caps)
      }
    }
  }
}

fn srgb_choice(caps: &wgpu::SurfaceCapabilities) -> Option<PresentChoice> {
  let format = srgb_format(caps)?;
  Some(PresentChoice {
    format,
    color_space: wgpu::SurfaceColorSpace::Srgb,
    target: PresentTarget::SrgbUnorm8,
  })
}

/// `Bgra8Unorm` or `Rgba8Unorm` paired with `space`. `*Srgb` formats are skipped.
fn unorm_choice(
  caps: &wgpu::SurfaceCapabilities,
  space: wgpu::SurfaceColorSpace,
) -> Option<PresentChoice> {
  const FORMATS: [wgpu::TextureFormat; 2] = [
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Rgba8Unorm,
  ];
  let format = FORMATS
    .into_iter()
    .find(|format| supports(caps, *format, space))?;
  let target = if space == wgpu::SurfaceColorSpace::DisplayP3 {
    PresentTarget::DisplayP3Unorm8
  } else {
    PresentTarget::SrgbUnorm8
  };
  Some(PresentChoice {
    format,
    color_space: space,
    target,
  })
}

fn srgb_format(
  caps: &wgpu::SurfaceCapabilities,
) -> Option<wgpu::TextureFormat> {
  const PREFERRED: [wgpu::TextureFormat; 4] = [
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Rgba8Unorm,
    wgpu::TextureFormat::Bgra8UnormSrgb,
    wgpu::TextureFormat::Rgba8UnormSrgb,
  ];
  if let Some(format) = PREFERRED
    .into_iter()
    .find(|format| supports(caps, *format, wgpu::SurfaceColorSpace::Srgb))
  {
    return Some(format);
  }
  if caps.format_capabilities.is_empty() {
    return PREFERRED
      .into_iter()
      .find(|format| caps.formats.contains(format))
      .or_else(|| caps.formats.first().copied());
  }
  caps
    .format_capabilities
    .iter()
    .find(|entry| entry.color_spaces.contains(wgpu::SurfaceColorSpaces::SRGB))
    .map(|entry| entry.format)
}

fn supports(
  caps: &wgpu::SurfaceCapabilities,
  format: wgpu::TextureFormat,
  space: wgpu::SurfaceColorSpace,
) -> bool {
  let Some(flag) = space.to_color_spaces() else {
    return false;
  };
  caps.color_spaces(format).contains(flag)
}

fn create() -> Result<SharedGpu, String> {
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
  let (device, queue) = request_device(&adapter)?;
  // The default handler aborts. WebGL validation on this device must not.
  // WebGPU registers a hook instead of replacing this handler.
  device.on_uncaptured_error(Arc::new(forward_uncaptured));
  Ok(SharedGpu {
    instance,
    adapter,
    device,
    queue,
  })
}

/// Adapter and device for a thread that must not own the process device.
///
/// wgpu objects stay on the thread that created them. This does not set
/// [`foreign`]'s owner and does not fill the process slot. The caller
/// installs an uncaptured-error handler before using the device: the default
/// handler aborts the process.
pub struct DetachedGpu {
  pub adapter: wgpu::Adapter,
  pub device: wgpu::Device,
  pub queue: wgpu::Queue,
}

pub fn create_detached_device() -> Result<DetachedGpu, String> {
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
  let (device, queue) = request_device(&adapter)?;
  device.on_uncaptured_error(Arc::new(|_error: wgpu::Error| {}));
  Ok(DetachedGpu {
    adapter,
    device,
    queue,
  })
}

#[cfg(test)]
mod tests {
  use super::PresentRequest;
  use super::PresentTarget;
  use super::WEBGL_TEXTURE_UNITS;
  use super::WEBGL_UNIFORM_BUFFERS;
  use super::choose_present;
  use super::raise_stage_bindings;

  fn entry(
    format: wgpu::TextureFormat,
    spaces: wgpu::SurfaceColorSpaces,
  ) -> wgpu::SurfaceFormatCapabilities {
    wgpu::SurfaceFormatCapabilities {
      format,
      color_spaces: spaces,
    }
  }

  fn caps(
    entries: Vec<wgpu::SurfaceFormatCapabilities>,
  ) -> wgpu::SurfaceCapabilities {
    let formats = entries
      .iter()
      .filter(|entry| {
        entry.color_spaces.contains(wgpu::SurfaceColorSpaces::SRGB)
          || entry
            .color_spaces
            .contains(wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR)
      })
      .map(|entry| entry.format)
      .collect();
    wgpu::SurfaceCapabilities {
      formats,
      format_capabilities: entries,
      present_modes: vec![wgpu::PresentMode::Fifo],
      alpha_modes: vec![wgpu::CompositeAlphaMode::Opaque],
      usages: wgpu::TextureUsages::RENDER_ATTACHMENT,
    }
  }

  #[test]
  fn present_names_an_explicit_color_space() {
    let spaces =
      wgpu::SurfaceColorSpaces::SRGB | wgpu::SurfaceColorSpaces::DISPLAY_P3;
    let wide = wgpu::SurfaceColorSpaces::EXTENDED_SRGB
      | wgpu::SurfaceColorSpaces::EXTENDED_DISPLAY_P3
      | wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR;
    let caps = caps(vec![
      entry(
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::SurfaceColorSpaces::SRGB | wgpu::SurfaceColorSpaces::DISPLAY_P3,
      ),
      entry(wgpu::TextureFormat::Bgra8Unorm, spaces),
      entry(wgpu::TextureFormat::Rgba16Float, wide),
    ]);

    let srgb = choose_present(&caps, PresentRequest::SrgbUnorm8).unwrap();
    assert_eq!(srgb.format, wgpu::TextureFormat::Bgra8Unorm);
    assert_eq!(srgb.color_space, wgpu::SurfaceColorSpace::Srgb);
    assert_eq!(srgb.target, PresentTarget::SrgbUnorm8);

    let p3 = choose_present(&caps, PresentRequest::DisplayP3Unorm8).unwrap();
    assert_eq!(p3.format, wgpu::TextureFormat::Bgra8Unorm);
    assert_eq!(p3.color_space, wgpu::SurfaceColorSpace::DisplayP3);
    assert_eq!(p3.target, PresentTarget::DisplayP3Unorm8);

    let extended =
      choose_present(&caps, PresentRequest::Float16 { display_p3: false })
        .unwrap();
    assert_eq!(extended.format, wgpu::TextureFormat::Rgba16Float);
    assert_eq!(extended.color_space, wgpu::SurfaceColorSpace::ExtendedSrgb);
    assert_eq!(extended.target, PresentTarget::ExtendedSrgb);

    let p3_float =
      choose_present(&caps, PresentRequest::Float16 { display_p3: true })
        .unwrap();
    assert_eq!(
      p3_float.color_space,
      wgpu::SurfaceColorSpace::ExtendedDisplayP3
    );
    assert_eq!(p3_float.target, PresentTarget::ExtendedDisplayP3);
    assert_ne!(p3_float.color_space, wgpu::SurfaceColorSpace::Auto);
    assert_ne!(
      p3_float.color_space,
      wgpu::SurfaceColorSpace::ExtendedSrgbLinear
    );
  }

  #[test]
  fn a_missing_pair_falls_back_to_srgb_unorm8() {
    let caps = caps(vec![
      entry(
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::SurfaceColorSpaces::SRGB,
      ),
      entry(
        wgpu::TextureFormat::Rgba16Float,
        wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR,
      ),
      entry(
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::SurfaceColorSpaces::DISPLAY_P3 | wgpu::SurfaceColorSpaces::SRGB,
      ),
    ]);
    let p3 = choose_present(&caps, PresentRequest::DisplayP3Unorm8).unwrap();
    assert_eq!(p3.target, PresentTarget::SrgbUnorm8);
    assert_eq!(p3.color_space, wgpu::SurfaceColorSpace::Srgb);
    assert_eq!(p3.format, wgpu::TextureFormat::Rgba8Unorm);

    let float16 =
      choose_present(&caps, PresentRequest::Float16 { display_p3: true })
        .unwrap();
    assert_eq!(float16.target, PresentTarget::SrgbUnorm8);
    assert_ne!(
      float16.color_space,
      wgpu::SurfaceColorSpace::ExtendedSrgbLinear
    );
  }

  #[test]
  fn stage_bindings_stop_at_webgl_units() {
    let supported = wgpu::Limits {
      max_sampled_textures_per_shader_stage: 1_000_000,
      max_samplers_per_shader_stage: 2048,
      max_uniform_buffers_per_shader_stage: 31,
      ..wgpu::Limits::default()
    };
    let raised = raise_stage_bindings(wgpu::Limits::default(), &supported);
    assert_eq!(
      raised.max_uniform_buffers_per_shader_stage,
      WEBGL_UNIFORM_BUFFERS
    );
    assert_eq!(
      raised.max_sampled_textures_per_shader_stage,
      WEBGL_TEXTURE_UNITS
    );
    assert_eq!(raised.max_samplers_per_shader_stage, WEBGL_TEXTURE_UNITS);

    let downlevel = raise_stage_bindings(supported.clone(), &supported);
    assert_eq!(
      downlevel.max_sampled_textures_per_shader_stage,
      WEBGL_TEXTURE_UNITS
    );
    assert_eq!(downlevel.max_samplers_per_shader_stage, WEBGL_TEXTURE_UNITS);

    let narrow = wgpu::Limits {
      max_sampled_textures_per_shader_stage: 8,
      max_samplers_per_shader_stage: 8,
      ..wgpu::Limits::default()
    };
    let kept = raise_stage_bindings(narrow.clone(), &narrow);
    assert_eq!(kept.max_uniform_buffers_per_shader_stage, 12);
    assert_eq!(kept.max_sampled_textures_per_shader_stage, 8);
    assert_eq!(kept.max_samplers_per_shader_stage, 8);
  }
}

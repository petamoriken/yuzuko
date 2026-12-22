//! `GPUCanvasContext` for `OffscreenCanvas` and `Window`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use yuzuko_core::op::{Js, OpError};
use yuzuko_image::ColorSpace;
use yuzuko_image::Raster;
use yuzuko_image::SampleFormat;
use yuzuko_image::convert_color_space;
use yuzuko_image::premultiply;
use yuzuko_image::unpremultiply;
use yuzuko_image::{FramePixels, frame_pixels};
use yuzuko_macros::op;
use yuzuko_window::CanvasSnapshot;
use yuzuko_window::ContextKind;
use yuzuko_window::OffscreenCanvas;
use yuzuko_window::PresentRequest;
use yuzuko_window::PresentTarget;
use yuzuko_window::{GpuCanvasImage, GpuCanvasLater, Later};

use crate::js;
use crate::resource::{self, GpuTexture};
use crate::state::{self, Handle};

struct Config {
  device_id: u64,
  device: v8::Global<v8::Object>,
  format: wgpu::TextureFormat,
  usage: u32,
  alpha_opaque: bool,
  color_space: ColorSpace,
  view_formats: Vec<wgpu::TextureFormat>,
}

struct Current {
  texture: Rc<RefCell<Option<wgpu::Texture>>>,
  destroyed: Arc<AtomicBool>,
  object: v8::Global<v8::Object>,
  width: u32,
  height: u32,
}

struct Slot {
  config: Option<Config>,
  current: Option<Current>,
  width: u32,
  height: u32,
}

std::thread_local! {
  static CANVASES: RefCell<HashMap<u64, Slot>> = RefCell::new(HashMap::new());
}

pub struct GpuCanvasContext {
  id: u64,
  canvas: RefCell<v8::TracedReference<v8::Object>>,
}

unsafe impl v8::cppgc::GarbageCollected for GpuCanvasContext {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    if let Ok(canvas) = self.canvas.try_borrow() {
      visitor.trace(&*canvas);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GPUCanvasContext"
  }
}

impl GpuCanvasContext {
  pub fn create(
    scope: &mut v8::PinScope,
    id: u64,
    canvas: v8::Local<v8::Object>,
    width: f64,
    height: f64,
  ) -> Self {
    CANVASES.with(|canvases| {
      let mut canvases = canvases.borrow_mut();
      let slot = canvases.entry(id).or_insert_with(|| Slot {
        config: None,
        current: None,
        width: 0,
        height: 0,
      });
      slot.width = stored_dimension(width);
      slot.height = stored_dimension(height);
    });
    Self {
      id,
      canvas: RefCell::new(yuzuko_core::op::traced(scope, canvas)),
    }
  }
}

#[op(name = "GPUCanvasContext")]
impl GpuCanvasContext {
  /// Not a `GPUObjectBase`. The attribute stays `""`.
  #[getter]
  fn label(&self) -> String {
    String::new()
  }

  #[getter]
  fn canvas(&self, scope: &mut v8::PinScope) -> Js {
    let value = yuzuko_core::op::traced_local(scope, &self.canvas.borrow())
      .map(v8::Local::<v8::Value>::from)
      .unwrap_or_else(|| v8::null(scope).into());
    Js(v8::Global::new(scope, value))
  }

  fn configure(
    &self,
    scope: &mut v8::PinScope,
    descriptor: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let object = js::object(scope, descriptor)
      .ok_or_else(|| OpError::type_("configure requires a descriptor"))?;
    let device = js::get(scope, object, "device")?.ok_or_else(|| {
      OpError::type_("GPUCanvasConfiguration.device is required")
    })?;
    let device_id = crate::device_id(scope, device).ok_or_else(|| {
      OpError::type_("GPUCanvasConfiguration.device is not a GPUDevice")
    })?;
    let device_object =
      v8::Local::<v8::Object>::try_from(device).map_err(|_| {
        OpError::type_("GPUCanvasConfiguration.device is not a GPUDevice")
      })?;
    let device_global = v8::Global::new(scope, device_object);
    let features = state::handle(device_id)?.device.features();
    let format_name = js::get(scope, object, "format")?
      .map(|value| js::string(scope, value))
      .transpose()?
      .ok_or_else(|| {
        OpError::type_("GPUCanvasConfiguration.format is required")
      })?;
    let format = resource::require_texture_format(
      features,
      resource::texture_format(&format_name)?,
    )?;
    let usage = js::field_u32(scope, object, "usage")?
      .unwrap_or(wgpu::TextureUsages::RENDER_ATTACHMENT.bits());
    let alpha = js::get(scope, object, "alphaMode")?
      .map(|value| js::string(scope, value))
      .transpose()?
      .unwrap_or_else(|| "opaque".to_string());
    let alpha_opaque = match alpha.as_str() {
      "opaque" => true,
      "premultiplied" => false,
      _ => {
        return Err(OpError::type_("The canvas alpha mode is invalid"));
      }
    };
    let color_space = js::get(scope, object, "colorSpace")?
      .map(|value| js::string(scope, value))
      .transpose()?
      .unwrap_or_else(|| "srgb".to_string());
    let color_space = match color_space.as_str() {
      "srgb" => ColorSpace::Srgb,
      "display-p3" => ColorSpace::DisplayP3,
      _ => {
        return Err(OpError::type_("The canvas color space is invalid"));
      }
    };
    require_tone_mapping(scope, object)?;
    let (width, height) = self.canvas_extent(scope)?;
    if width == 0 || height == 0 {
      state::report_validation(device_id, "The canvas width or height is zero");
      remember_size(self.id, width, height);
      return Ok(());
    }
    // The shared device can be asked for a larger texture than this device
    // reports. configure does not allocate, so wgpu never sees the size.
    if let Ok(limit) =
      crate::device::reported_limit_named(device_id, "maxTextureDimension2D")
      && (width > limit || height > limit)
    {
      state::report_validation(
        device_id,
        "The canvas width or height exceeds maxTextureDimension2D",
      );
      remember_size(self.id, width, height);
      return Ok(());
    }
    let mut view_formats = Vec::new();
    if let Some(list) = js::get(scope, object, "viewFormats")? {
      let array = v8::Local::<v8::Array>::try_from(list)
        .map_err(|_| OpError::type_("viewFormats must be an array"))?;
      for index in 0..array.length() {
        let item = js::read_index(scope, array, index)?;
        let name = js::string(scope, item)?;
        let format = resource::texture_format(&name)?;
        view_formats.push(resource::require_texture_format(features, format)?);
      }
    }
    expire_current(self.id);
    CANVASES.with(|canvases| {
      let mut canvases = canvases.borrow_mut();
      let slot = canvases.entry(self.id).or_insert_with(|| Slot {
        config: None,
        current: None,
        width: 0,
        height: 0,
      });
      slot.width = width;
      slot.height = height;
      slot.config = Some(Config {
        device_id,
        device: device_global,
        format,
        usage,
        alpha_opaque,
        color_space,
        view_formats,
      });
    });
    Ok(())
  }

  fn get_configuration(&self, scope: &mut v8::PinScope) -> Js {
    let configured = CANVASES.with(|canvases| {
      canvases.borrow().get(&self.id).and_then(|slot| {
        slot.config.as_ref().map(|config| {
          (
            config.device.clone(),
            config.format,
            config.usage,
            config.alpha_opaque,
            config.color_space,
            config.view_formats.clone(),
          )
        })
      })
    });
    let Some((device, format, usage, alpha_opaque, color_space, view_formats)) =
      configured
    else {
      return Js::null(scope);
    };
    let formats = v8::Array::new(scope, view_formats.len() as i32);
    for (index, format) in view_formats.iter().enumerate() {
      let name =
        v8::String::new(scope, resource::format_name(*format)).unwrap();
      yuzuko_core::define_element(
        scope,
        formats.into(),
        index as u32,
        name.into(),
      );
    }
    let object = v8::Object::new(scope);
    let set = |name: &str, value: v8::Local<v8::Value>| {
      let key = v8::String::new(scope, name).unwrap();
      let _ = object.create_data_property(scope, key.into(), value);
    };
    set("device", v8::Local::new(scope, &device).into());
    let format_name =
      v8::String::new(scope, resource::format_name(format)).unwrap();
    set("format", format_name.into());
    set("usage", v8::Integer::new_from_unsigned(scope, usage).into());
    let alpha = if alpha_opaque {
      "opaque"
    } else {
      "premultiplied"
    };
    set("alphaMode", v8::String::new(scope, alpha).unwrap().into());
    let space = match color_space {
      ColorSpace::Srgb => "srgb",
      ColorSpace::DisplayP3 => "display-p3",
    };
    set("colorSpace", v8::String::new(scope, space).unwrap().into());
    set("viewFormats", formats.into());
    let tone = v8::Object::new(scope);
    let mode_key = v8::String::new(scope, "mode").unwrap();
    let mode = v8::String::new(scope, "standard").unwrap();
    let _ = tone.create_data_property(scope, mode_key.into(), mode.into());
    set("toneMapping", tone.into());
    let value: v8::Local<v8::Value> = object.into();
    Js(v8::Global::new(scope, value))
  }

  fn unconfigure(&self) {
    expire_current(self.id);
    CANVASES.with(|canvases| {
      if let Some(slot) = canvases.borrow_mut().get_mut(&self.id) {
        slot.config = None;
      }
    });
  }

  fn get_current_texture(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<Js, OpError> {
    let (device_id, format, usage, view_formats) =
      CANVASES.with(|canvases| {
        let canvases = canvases.borrow();
        let slot = canvases.get(&self.id);
        let config = slot.and_then(|slot| slot.config.as_ref());
        let Some(config) = config else {
          return Err(OpError::dom(
            "InvalidStateError",
            "The canvas context is not configured",
          ));
        };
        Ok((
          config.device_id,
          config.format,
          config.usage,
          config.view_formats.clone(),
        ))
      })?;
    let handle = state::handle(device_id)?;
    let (width, height) = self.bitmap_size(scope)?;
    let cached = CANVASES.with(|canvases| {
      let canvases = canvases.borrow();
      let current = canvases.get(&self.id)?.current.as_ref()?;
      if current.destroyed.load(Ordering::SeqCst)
        || current.width != width
        || current.height != height
      {
        return None;
      }
      Some(current.object.clone())
    });
    if let Some(object) = cached {
      let local = v8::Local::new(scope, &object);
      let value: v8::Local<v8::Value> = local.into();
      return Ok(Js(v8::Global::new(scope, value)));
    }
    expire_current(self.id);
    let usage = wgpu::TextureUsages::from_bits_truncate(usage)
      | wgpu::TextureUsages::TEXTURE_BINDING
      | wgpu::TextureUsages::COPY_SRC
      | wgpu::TextureUsages::RENDER_ATTACHMENT;
    let texture = handle.device.create_texture(&wgpu::TextureDescriptor {
      label: Some("yuzuko-webgpu-canvas"),
      size: wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format,
      usage,
      view_formats: &view_formats,
    });
    let binding_view = if state::has_core_features(device_id) {
      None
    } else {
      Some(wgpu::TextureViewDimension::D2)
    };
    let gpu_texture = GpuTexture::from_parts(
      texture,
      Arc::new(AtomicBool::new(false)),
      Arc::clone(&handle.lost),
      device_id,
      width,
      height,
      format,
      None,
      1,
      usage.bits(),
      true,
      true,
      wgpu::TextureDimension::D2,
      1,
      1,
      binding_view,
    );
    let texture_slot = gpu_texture.texture_slot();
    let destroyed = gpu_texture.destroyed_flag();
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, gpu_texture) };
    CANVASES.with(|canvases| {
      if let Some(slot) = canvases.borrow_mut().get_mut(&self.id) {
        slot.current = Some(Current {
          texture: texture_slot,
          destroyed,
          object: v8::Global::new(scope, object),
          width,
          height,
        });
      }
    });
    let value: v8::Local<v8::Value> = object.into();
    Ok(Js(v8::Global::new(scope, value)))
  }
}

fn require_tone_mapping(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<(), OpError> {
  let Some(value) = js::get(scope, object, "toneMapping")? else {
    return Ok(());
  };
  let mapping = js::object(scope, value).ok_or_else(|| {
    OpError::type_("GPUCanvasConfiguration.toneMapping must be an object")
  })?;
  let Some(mode) = js::get(scope, mapping, "mode")? else {
    return Ok(());
  };
  let mode = js::string(scope, mode)?;
  match mode.as_str() {
    "standard" => Ok(()),
    "extended" => {
      Err(js::unsupported("GPUCanvasToneMapping mode \"extended\""))
    }
    _ => Err(OpError::type_("The canvas tone mapping mode is invalid")),
  }
}

impl GpuCanvasContext {
  fn canvas_bitmap(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<(u64, f64, f64), OpError> {
    let object = {
      let canvas = self.canvas.borrow();
      yuzuko_core::op::traced_local(scope, &canvas)
    };
    let object = object.ok_or_else(|| {
      OpError::dom("InvalidStateError", "The canvas has no pixels")
    })?;
    let value: v8::Local<v8::Value> = object.into();
    yuzuko_window::offscreen_canvas(scope, value).ok_or_else(|| {
      OpError::dom("InvalidStateError", "The canvas has no pixels")
    })
  }

  /// Canvas size in pixels, including a zero edge. `configure` of a zero
  /// edge records a validation error and leaves the configuration in place.
  fn canvas_extent(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<(u32, u32), OpError> {
    let (_id, width, height) = self.canvas_bitmap(scope)?;
    Ok((stored_dimension(width), stored_dimension(height)))
  }

  fn bitmap_size(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<(u32, u32), OpError> {
    let (_id, width, height) = self.canvas_bitmap(scope)?;
    let width = bitmap_dimension(width)?;
    let height = bitmap_dimension(height)?;
    if width == 0 || height == 0 {
      return Err(OpError::dom(
        "InvalidStateError",
        "The canvas has no pixels",
      ));
    }
    Ok((width, height))
  }
}

pub fn get_context(
  scope: &mut v8::PinScope,
  canvas: &OffscreenCanvas,
  this: v8::Global<v8::Object>,
  type_name: String,
  _options: Option<v8::Global<v8::Value>>,
) -> Result<Js, OpError> {
  // WebGPU context creation does not convert an options dictionary.
  if canvas.is_detached() {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has been transferred",
    ));
  }
  if type_name != "webgpu" {
    return Ok(Js::null(scope));
  }
  if canvas.context_kind() == ContextKind::WebGpu
    && let Some(object) = canvas.context_object(scope)
  {
    let value: v8::Local<v8::Value> = object.into();
    return Ok(Js(v8::Global::new(scope, value)));
  }
  if canvas.context_kind() != ContextKind::None {
    return Ok(Js::null(scope));
  }
  let this = v8::Local::new(scope, &this);
  let (width, height) = canvas.bitmap();
  let context =
    GpuCanvasContext::create(scope, canvas.id(), this, width, height);
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, context) };
  canvas.store_context(scope, ContextKind::WebGpu, object);
  let value: v8::Local<v8::Value> = object.into();
  Ok(Js(v8::Global::new(scope, value)))
}

enum StagedGpu {
  Blit {
    texture: wgpu::Texture,
    /// `alphaMode: "opaque"` writes alpha 1. The stored color stays straight.
    opaque: bool,
  },
  Fitted {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
  },
}

/// Fitting and a Display P3 to sRGB conversion read texels back.
///
/// A same-size sRGB canvas, including `alphaMode: "opaque"`, is blitted.
/// Reading an opaque canvas back on every frame stalls the next refresh.
fn present_reads_back(fitted: bool, needs_srgb: bool) -> bool {
  fitted || needs_srgb
}

/// Converts a Display P3 readback when the swapchain fell back to sRGB, and
/// forces alpha to 1 for `alphaMode: "opaque"`.
///
/// `"premultiplied"` texels are unpremultiplied for the color conversion and
/// premultiplied again. `"opaque"` stores straight color and ignores alpha.
pub(crate) fn prepare_presented_rgba(
  pixels: &mut Vec<u8>,
  width: u32,
  height: u32,
  color_space: ColorSpace,
  target: PresentTarget,
  alpha_opaque: bool,
) {
  if target == PresentTarget::SrgbUnorm8
    && color_space == ColorSpace::DisplayP3
    && let Ok(mut raster) =
      Raster::from_rgba8(width, height, ColorSpace::DisplayP3, pixels)
  {
    if !alpha_opaque {
      raster.premultiplied = true;
      unpremultiply(&mut raster);
    }
    convert_color_space(&mut raster, ColorSpace::Srgb);
    if !alpha_opaque {
      premultiply(&mut raster);
    }
    *pixels = raster.bytes;
  }
  if alpha_opaque {
    for pixel in pixels.as_chunks_mut::<4>().0 {
      pixel[3] = 255;
    }
  }
}

thread_local! {
  static STAGED: RefCell<Option<(u64, StagedGpu)>> =
    const { RefCell::new(None) };
}

pub fn present_request(id: u64) -> Option<PresentRequest> {
  CANVASES.with(|canvases| {
    let canvases = canvases.borrow();
    let color_space = canvases.get(&id)?.config.as_ref()?.color_space;
    Some(match color_space {
      ColorSpace::DisplayP3 => PresentRequest::DisplayP3Unorm8,
      ColorSpace::Srgb => PresentRequest::SrgbUnorm8,
    })
  })
}

pub fn stage(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  id: u64,
  target_width: u32,
  target_height: u32,
  target: PresentTarget,
) -> bool {
  let taken = CANVASES.with(|canvases| {
    let mut canvases = canvases.borrow_mut();
    let slot = canvases.get_mut(&id)?;
    let config = slot.config.as_ref()?;
    let alpha_opaque = config.alpha_opaque;
    let color_space = config.color_space;
    let current = slot.current.take()?;
    Some((current, alpha_opaque, color_space))
  });
  let Some((current, alpha_opaque, color_space)) = taken else {
    return false;
  };
  if current.destroyed.load(Ordering::SeqCst) {
    return false;
  }
  let texture = current.texture.borrow_mut().take();
  current.destroyed.store(true, Ordering::SeqCst);
  let Some(texture) = texture else {
    return false;
  };
  let style = yuzuko_window::canvas_style(id);
  let source_width = texture.size().width;
  let source_height = texture.size().height;
  let fitted = target_width != 0
    && target_height != 0
    && (source_width != target_width || source_height != target_height)
    && !(style.fit == yuzuko_window::ObjectFit::Fill
      && yuzuko_window::rendering_is_smooth(style.rendering));
  let needs_srgb =
    color_space == ColorSpace::DisplayP3 && target == PresentTarget::SrgbUnorm8;
  let staged = if present_reads_back(fitted, needs_srgb) {
    read_rgba(device, queue, &texture).map(|mut pixels| {
      prepare_presented_rgba(
        &mut pixels,
        source_width,
        source_height,
        color_space,
        target,
        alpha_opaque,
      );
      if !fitted {
        return StagedGpu::Fitted {
          pixels,
          width: source_width,
          height: source_height,
        };
      }
      let pad = if yuzuko_window::canvas_is_transparent(id) {
        0
      } else {
        255
      };
      let pixels = yuzuko_window::composite_pad(
        &pixels,
        source_width,
        source_height,
        target_width,
        target_height,
        style.fit,
        style.rendering,
        pad,
      );
      StagedGpu::Fitted {
        pixels,
        width: target_width,
        height: target_height,
      }
    })
  } else {
    None
  };
  let staged = staged.unwrap_or(StagedGpu::Blit {
    texture,
    opaque: alpha_opaque,
  });
  STAGED.with(|slot| *slot.borrow_mut() = Some((id, staged)));
  true
}

pub fn discard_staged() {
  STAGED.with(|slot| *slot.borrow_mut() = None);
}

pub fn present(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  target: &wgpu::TextureView,
  id: u64,
  _width: u32,
  _height: u32,
  format: wgpu::TextureFormat,
) -> bool {
  let Some((staged_id, staged)) = STAGED.with(|slot| slot.borrow_mut().take())
  else {
    return false;
  };
  if staged_id != id {
    return false;
  }
  match staged {
    StagedGpu::Blit { texture, opaque } => {
      let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
      if opaque {
        blit_opaque(device, queue, &view, target, format);
      } else {
        blit_canvas(device, queue, &view, target, format);
      }
    }
    StagedGpu::Fitted {
      pixels,
      width,
      height,
    } => {
      blit_rgba(device, queue, target, format, &pixels, width, height);
    }
  }
  true
}

fn read_rgba(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  texture: &wgpu::Texture,
) -> Option<Vec<u8>> {
  let width = texture.size().width;
  let height = texture.size().height;
  if width == 0 || height == 0 {
    return None;
  }
  let swap = match texture.format() {
    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
      false
    }
    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
      true
    }
    _ => return None,
  };
  let tight = width as usize * 4;
  let stride = tight.div_ceil(256) * 256;
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-surface-read"),
    size: (stride * height as usize) as u64,
    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    mapped_at_creation: false,
  });
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-surface-read"),
    });
  encoder.copy_texture_to_buffer(
    texture.as_image_copy(),
    wgpu::TexelCopyBufferInfo {
      buffer: &buffer,
      layout: wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride as u32),
        rows_per_image: Some(height),
      },
    },
    texture.size(),
  );
  queue.submit([encoder.finish()]);
  let slice = buffer.slice(..);
  let (sender, receiver) = std::sync::mpsc::channel();
  slice.map_async(wgpu::MapMode::Read, move |result| {
    let _ = sender.send(result);
  });
  let _ = device.poll(wgpu::PollType::Wait {
    submission_index: None,
    timeout: None,
  });
  receiver.recv().ok()?.ok()?;
  let view = slice.get_mapped_range().ok()?;
  let mut pixels = vec![0u8; tight * height as usize];
  for row in 0..height as usize {
    let from = row * stride;
    let to = row * tight;
    pixels[to..to + tight].copy_from_slice(&view[from..from + tight]);
  }
  drop(view);
  buffer.unmap();
  if swap {
    for pixel in pixels.as_chunks_mut::<4>().0 {
      pixel.swap(0, 2);
    }
  }
  Some(pixels)
}

fn blit_rgba(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  target: &wgpu::TextureView,
  format: wgpu::TextureFormat,
  pixels: &[u8],
  width: u32,
  height: u32,
) {
  if width == 0
    || height == 0
    || pixels.len() < width as usize * height as usize * 4
  {
    return;
  }
  let texture = device.create_texture(&wgpu::TextureDescriptor {
    label: Some("yuzuko-surface-fit"),
    size: wgpu::Extent3d {
      width,
      height,
      depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format: wgpu::TextureFormat::Rgba8Unorm,
    usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
    view_formats: &[],
  });
  queue.write_texture(
    texture.as_image_copy(),
    pixels,
    wgpu::TexelCopyBufferLayout {
      offset: 0,
      bytes_per_row: Some(width * 4),
      rows_per_image: Some(height),
    },
    texture.size(),
  );
  let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
  let blitter = wgpu::util::TextureBlitter::new(device, format);
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-surface-fit"),
    });
  blitter.copy(device, &mut encoder, &view, target);
  queue.submit([encoder.finish()]);
}

fn blit_canvas(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  source: &wgpu::TextureView,
  target: &wgpu::TextureView,
  format: wgpu::TextureFormat,
) {
  // Premultiplied texels, including alpha. Opaque canvases use `blit_opaque`.
  let blitter = wgpu::util::TextureBlitter::new(device, format);
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgpu-present"),
    });
  blitter.copy(device, &mut encoder, source, target);
  queue.submit([encoder.finish()]);
}

/// Straight color with alpha forced to 1. The blend keeps a cleared alpha.
const OPAQUE_BLEND: wgpu::BlendState = wgpu::BlendState {
  color: wgpu::BlendComponent::REPLACE,
  alpha: wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Zero,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
  },
};

struct OpaqueBlit {
  device: wgpu::Device,
  format: wgpu::TextureFormat,
  blitter: wgpu::util::TextureBlitter,
}

thread_local! {
  static OPAQUE_BLIT: RefCell<Option<OpaqueBlit>> = const { RefCell::new(None) };
}

fn blit_opaque(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  source: &wgpu::TextureView,
  target: &wgpu::TextureView,
  format: wgpu::TextureFormat,
) {
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgpu-opaque"),
    });
  {
    let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
      label: Some("yuzuko-webgpu-opaque-alpha"),
      color_attachments: &[Some(wgpu::RenderPassColorAttachment {
        view: target,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
          load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
          store: wgpu::StoreOp::Store,
        },
      })],
      depth_stencil_attachment: None,
      timestamp_writes: None,
      occlusion_query_set: None,
      multiview_mask: None,
    });
  }
  OPAQUE_BLIT.with(|slot| {
    let mut slot = slot.borrow_mut();
    let stale = slot
      .as_ref()
      .is_none_or(|cached| cached.format != format || &cached.device != device);
    if stale {
      let blitter = wgpu::util::TextureBlitterBuilder::new(device, format)
        .blend_state(OPAQUE_BLEND)
        .build();
      *slot = Some(OpaqueBlit {
        device: device.clone(),
        format,
        blitter,
      });
    }
    let Some(cached) = slot.as_ref() else {
      return;
    };
    cached.blitter.copy(device, &mut encoder, source, target);
  });
  queue.submit([encoder.finish()]);
}

pub fn expire(id: u64) {
  expire_current(id);
}

pub fn resized(id: u64, width: f64, height: f64) {
  remember_size(id, stored_dimension(width), stored_dimension(height));
  expire_current(id);
}

pub fn dispose(id: u64) {
  CANVASES.with(|canvases| {
    canvases.borrow_mut().remove(&id);
  });
}

pub fn clear() {
  CANVASES.with(|canvases| canvases.borrow_mut().clear());
}

fn expire_current(id: u64) {
  CANVASES.with(|canvases| {
    if let Some(slot) = canvases.borrow_mut().get_mut(&id)
      && let Some(current) = slot.current.take()
    {
      current.destroyed.store(true, Ordering::SeqCst);
      *current.texture.borrow_mut() = None;
    }
  });
}

fn remember_size(id: u64, width: u32, height: u32) {
  CANVASES.with(|canvases| {
    if let Some(slot) = canvases.borrow_mut().get_mut(&id) {
      slot.width = width;
      slot.height = height;
    }
  });
}

/// `OffscreenCanvas` already truncated the value. A non-finite or out-of-range
/// number has no pixels.
fn stored_dimension(value: f64) -> u32 {
  if value.is_finite() && value >= 0.0 && value <= f64::from(u32::MAX) {
    value as u32
  } else {
    0
  }
}

enum ImagePlan {
  Absent,
  Unavailable,
  Blank {
    width: u32,
    height: u32,
    display_p3: bool,
  },
  Copy {
    device_id: u64,
    alpha_opaque: bool,
    display_p3: bool,
    texture: wgpu::Texture,
  },
}

/// Straight unorm8 pixels in the canvas color space. `Absent` is not a WebGPU
/// context. `Unavailable` is a bitmap this runtime will not allocate.
pub fn image(id: u64) -> GpuCanvasImage {
  match image_plan(id) {
    ImagePlan::Absent => GpuCanvasImage::Absent,
    ImagePlan::Unavailable => GpuCanvasImage::Unavailable,
    ImagePlan::Blank {
      width,
      height,
      display_p3,
    } => blank_image(width, height, display_p3),
    ImagePlan::Copy {
      device_id,
      alpha_opaque,
      display_p3,
      texture,
    } => copy_image(device_id, &texture, alpha_opaque, display_p3),
  }
}

/// [`image`] with the texture read back after the call returns.
pub fn image_later(id: u64) -> GpuCanvasLater {
  match image_plan(id) {
    ImagePlan::Absent => GpuCanvasLater::Absent,
    ImagePlan::Unavailable => GpuCanvasLater::Unavailable,
    ImagePlan::Blank {
      width,
      height,
      display_p3,
    } => match blank_image(width, height, display_p3) {
      GpuCanvasImage::Ready(snapshot) => {
        GpuCanvasLater::Later(Later::new(move || Some(snapshot)))
      }
      _ => GpuCanvasLater::Unavailable,
    },
    ImagePlan::Copy {
      device_id,
      alpha_opaque,
      display_p3,
      texture,
    } => {
      let Ok(handle) = state::handle(device_id) else {
        return GpuCanvasLater::Unavailable;
      };
      let (width, height) = (texture.size().width, texture.size().height);
      let format = texture.format();
      let Some(pixel) = texel_size(format) else {
        return GpuCanvasLater::Unavailable;
      };
      if !yuzuko_image::within_limits(width, height) {
        return GpuCanvasLater::Unavailable;
      }
      GpuCanvasLater::Later(Later::read_texture(
        &handle.device,
        &handle.queue,
        &texture,
        pixel,
        move |texels| {
          let bytes =
            straight_unorm8(&texels?, format, width, height, alpha_opaque)?;
          Some(CanvasSnapshot {
            width,
            height,
            display_p3,
            float16: false,
            bytes,
          })
        },
      ))
    }
  }
}

fn image_plan(id: u64) -> ImagePlan {
  CANVASES.with(|canvases| {
    let canvases = canvases.borrow();
    let Some(slot) = canvases.get(&id) else {
      return ImagePlan::Absent;
    };
    let width = slot.width;
    let height = slot.height;
    if !yuzuko_image::within_limits(width, height) {
      return ImagePlan::Unavailable;
    }
    let Some(config) = slot.config.as_ref() else {
      return ImagePlan::Blank {
        width,
        height,
        display_p3: false,
      };
    };
    let display_p3 = config.color_space == ColorSpace::DisplayP3;
    let texture = slot.current.as_ref().and_then(|current| {
      if current.destroyed.load(Ordering::SeqCst) {
        return None;
      }
      current.texture.borrow().clone()
    });
    match texture {
      Some(texture) => ImagePlan::Copy {
        device_id: config.device_id,
        alpha_opaque: config.alpha_opaque,
        display_p3,
        texture,
      },
      None => ImagePlan::Blank {
        width,
        height,
        display_p3,
      },
    }
  })
}

fn blank_image(width: u32, height: u32, display_p3: bool) -> GpuCanvasImage {
  let space = if display_p3 {
    ColorSpace::DisplayP3
  } else {
    ColorSpace::Srgb
  };
  let Ok(raster) = Raster::new(width, height, space, SampleFormat::Unorm8)
  else {
    return GpuCanvasImage::Unavailable;
  };
  GpuCanvasImage::Ready(CanvasSnapshot {
    width,
    height,
    display_p3,
    float16: false,
    bytes: raster.bytes,
  })
}

fn copy_image(
  device_id: u64,
  texture: &wgpu::Texture,
  alpha_opaque: bool,
  display_p3: bool,
) -> GpuCanvasImage {
  let Ok(handle) = state::handle(device_id) else {
    return GpuCanvasImage::Unavailable;
  };
  let width = texture.size().width;
  let height = texture.size().height;
  if !yuzuko_image::within_limits(width, height) {
    return GpuCanvasImage::Unavailable;
  }
  let Some(texels) = read_texels(&handle.device, &handle.queue, texture) else {
    return GpuCanvasImage::Unavailable;
  };
  let Some(bytes) =
    straight_unorm8(&texels, texture.format(), width, height, alpha_opaque)
  else {
    return GpuCanvasImage::Unavailable;
  };
  GpuCanvasImage::Ready(CanvasSnapshot {
    width,
    height,
    display_p3,
    float16: false,
    bytes,
  })
}

fn read_texels(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  texture: &wgpu::Texture,
) -> Option<Vec<u8>> {
  let width = texture.size().width;
  let height = texture.size().height;
  let pixel = texel_size(texture.format())?;
  let tight = width as usize * pixel;
  let stride = tight.div_ceil(256) * 256;
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-canvas-read"),
    size: (stride * height as usize) as u64,
    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    mapped_at_creation: false,
  });
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-canvas-read"),
    });
  encoder.copy_texture_to_buffer(
    texture.as_image_copy(),
    wgpu::TexelCopyBufferInfo {
      buffer: &buffer,
      layout: wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride as u32),
        rows_per_image: Some(height),
      },
    },
    texture.size(),
  );
  queue.submit([encoder.finish()]);
  let slice = buffer.slice(..);
  let (sender, receiver) = std::sync::mpsc::channel();
  slice.map_async(wgpu::MapMode::Read, move |result| {
    let _ = sender.send(result);
  });
  let _ = device.poll(wgpu::PollType::Wait {
    submission_index: None,
    timeout: None,
  });
  receiver.recv().ok()?.ok()?;
  let view = slice.get_mapped_range().ok()?;
  let mut pixels = vec![0u8; tight * height as usize];
  for row in 0..height as usize {
    let from = row * stride;
    let to = row * tight;
    pixels[to..to + tight].copy_from_slice(&view[from..from + tight]);
  }
  drop(view);
  buffer.unmap();
  Some(pixels)
}

fn texel_size(format: wgpu::TextureFormat) -> Option<usize> {
  match format {
    wgpu::TextureFormat::Rgba8Unorm
    | wgpu::TextureFormat::Rgba8UnormSrgb
    | wgpu::TextureFormat::Bgra8Unorm
    | wgpu::TextureFormat::Bgra8UnormSrgb => Some(4),
    wgpu::TextureFormat::Rgba16Float => Some(8),
    _ => None,
  }
}

/// Unorm8 RGBA, straight alpha. `"opaque"` forces alpha to 255 and keeps the
/// stored color. `"premultiplied"` unpremultiplies. `rgba16float` is quantized
/// after that.
fn straight_unorm8(
  texels: &[u8],
  format: wgpu::TextureFormat,
  width: u32,
  height: u32,
  alpha_opaque: bool,
) -> Option<Vec<u8>> {
  let count = width as usize * height as usize;
  match format {
    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
      unorm8_alpha(texels, count, width, height, alpha_opaque, false)
    }
    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
      unorm8_alpha(texels, count, width, height, alpha_opaque, true)
    }
    wgpu::TextureFormat::Rgba16Float => {
      straight_unorm8_f16(texels, count, alpha_opaque)
    }
    _ => None,
  }
}

fn unorm8_alpha(
  texels: &[u8],
  count: usize,
  width: u32,
  height: u32,
  alpha_opaque: bool,
  swap: bool,
) -> Option<Vec<u8>> {
  if texels.len() < count * 4 {
    return None;
  }
  let mut bytes = texels[..count * 4].to_vec();
  if swap {
    for pixel in bytes.as_chunks_mut::<4>().0 {
      pixel.swap(0, 2);
    }
  }
  if alpha_opaque {
    for pixel in bytes.as_chunks_mut::<4>().0 {
      pixel[3] = 255;
    }
    return Some(bytes);
  }
  let mut raster =
    Raster::from_rgba8(width, height, ColorSpace::Srgb, &bytes).ok()?;
  raster.premultiplied = true;
  unpremultiply(&mut raster);
  Some(raster.bytes)
}

fn straight_unorm8_f16(
  texels: &[u8],
  count: usize,
  alpha_opaque: bool,
) -> Option<Vec<u8>> {
  if texels.len() < count * 8 {
    return None;
  }
  let mut bytes = vec![0u8; count * 4];
  for index in 0..count {
    let sample = &texels[index * 8..index * 8 + 8];
    let mut rgba = [0.0f32; 4];
    for channel in 0..4 {
      let bits =
        u16::from_le_bytes([sample[channel * 2], sample[channel * 2 + 1]]);
      rgba[channel] = half::f16::from_bits(bits).to_f32();
    }
    if !alpha_opaque {
      if rgba[3] == 0.0 {
        rgba[0] = 0.0;
        rgba[1] = 0.0;
        rgba[2] = 0.0;
      } else {
        rgba[0] /= rgba[3];
        rgba[1] /= rgba[3];
        rgba[2] /= rgba[3];
      }
    } else {
      rgba[3] = 1.0;
    }
    for channel in 0..4 {
      bytes[index * 4 + channel] = quantize_unorm8(rgba[channel]);
    }
  }
  Some(bytes)
}

fn quantize_unorm8(value: f32) -> u8 {
  (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn bitmap_dimension(value: f64) -> Result<u32, OpError> {
  if !value.is_finite() || value < 0.0 || value > f64::from(u32::MAX) {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has no pixels",
    ));
  }
  Ok(value.round() as u32)
}

pub fn copy_external_image(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  source: v8::Local<v8::Value>,
  destination: v8::Local<v8::Value>,
  size: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let source = js::object(scope, source).ok_or_else(|| {
    OpError::type_("copyExternalImageToTexture source must be an object")
  })?;
  let image = js::get(scope, source, "source")?
    .ok_or_else(|| OpError::type_("The external image source is required"))?;
  let mut raster = raster_of(scope, image)?;
  let destination = js::object(scope, destination).ok_or_else(|| {
    OpError::type_("copyExternalImageToTexture destination must be an object")
  })?;
  let texture = js::get(scope, destination, "texture")?
    .and_then(|value| resource::host_texture(scope, value))
    .ok_or_else(|| OpError::type_("The destination is not a GPUTexture"))?;
  let color_space = js::get(scope, destination, "colorSpace")?
    .map(|value| js::string(scope, value))
    .transpose()?
    .unwrap_or_else(|| "srgb".to_string());
  let color_space = match color_space.as_str() {
    "srgb" => ColorSpace::Srgb,
    "display-p3" => ColorSpace::DisplayP3,
    _ => return Err(OpError::type_("The destination color space is invalid")),
  };
  let extent = crate::encoder::copy_extent(scope, size)?;
  let source_origin = crate::encoder::copy_origin(scope, source)?;
  let flip_y = js::get(scope, source, "flipY")?
    .is_some_and(|value| value.boolean_value(scope));
  // The source rectangle is checked on the content timeline, before any
  // pixel is read. A depth above 1 does not fit a 2D image. `flipY` mirrors
  // rows inside that rectangle and does not change this check.
  if u64::from(source_origin.x) + u64::from(extent.width)
    > u64::from(raster.width)
    || u64::from(source_origin.y) + u64::from(extent.height)
      > u64::from(raster.height)
    || extent.depth_or_array_layers > 1
  {
    return Err(OpError::dom(
      "OperationError",
      "The copy extends past the source image",
    ));
  }
  if texture.is_lost() || state::device_is_lost(device_id) {
    return Ok(());
  }
  convert_color_space(&mut raster, color_space);
  let premultiplied = js::get(scope, destination, "premultipliedAlpha")?
    .is_some_and(|value| value.boolean_value(scope));
  if premultiplied {
    yuzuko_image::premultiply(&mut raster);
  } else {
    yuzuko_image::unpremultiply(&mut raster);
  }
  let format = texture.wgpu_format();
  let mip_level = js::field_u32(scope, destination, "mipLevel")?.unwrap_or(0);
  let origin = crate::encoder::copy_origin(scope, destination)?;
  let copy_usage = wgpu::TextureUsages::COPY_DST.bits()
    | wgpu::TextureUsages::RENDER_ATTACHMENT.bits();
  let depth_limit = if texture.wgpu_dimension() == wgpu::TextureDimension::D3 {
    mip_edge(texture.requested_depth(), mip_level)
  } else {
    texture.requested_depth().max(1)
  };
  let in_bounds = mip_level < texture.requested_mips()
    && fits(
      origin.x,
      extent.width,
      mip_edge(texture.requested_width(), mip_level),
    )
    && fits(
      origin.y,
      extent.height,
      mip_edge(texture.requested_height(), mip_level),
    )
    && fits(origin.z, extent.depth_or_array_layers, depth_limit);
  if texture.device_id() != device_id
    || !texture.is_valid()
    || texture.is_destroyed()
    || texture.usage_bits() & copy_usage != copy_usage
    || texture.sample_count() != 1
    || !resource::external_image_copy_format(
      device_id,
      handle.device.features(),
      format,
    )
    || !in_bounds
  {
    state::report_validation(device_id, "The external image copy is invalid");
    return Ok(());
  }
  if extent.width == 0
    || extent.height == 0
    || extent.depth_or_array_layers == 0
  {
    return Ok(());
  }
  let Some(gpu) = texture.wgpu_texture() else {
    state::report_validation(device_id, "The external image copy is invalid");
    return Ok(());
  };
  let tight = encode_texels(
    &raster,
    format,
    source_origin.x,
    source_origin.y,
    extent.width,
    extent.height,
    flip_y,
  )?;
  let block = format.block_copy_size(None).ok_or_else(|| {
    OpError::type_(
      "The destination format is not supported for an external image copy",
    )
  })?;
  let row = u64::from(block)
    .checked_mul(u64::from(extent.width))
    .and_then(|bytes| usize::try_from(bytes).ok())
    .ok_or_else(|| OpError::range("The copy is too large"))?;
  let (bytes, stride) = pad_rows(&tight, row, extent.height);
  handle.queue.write_texture(
    wgpu::TexelCopyTextureInfo {
      texture: &gpu,
      mip_level,
      origin,
      aspect: wgpu::TextureAspect::All,
    },
    &bytes,
    wgpu::TexelCopyBufferLayout {
      offset: 0,
      bytes_per_row: Some(stride),
      rows_per_image: Some(extent.height),
    },
    extent,
  );
  Ok(())
}

fn mip_edge(size: u32, mip: u32) -> u32 {
  // A shift of 32 or more panics. A mip that far is one texel.
  if mip >= u32::BITS {
    return 1;
  }
  (size >> mip).max(1)
}

fn fits(origin: u32, size: u32, limit: u32) -> bool {
  u64::from(origin) + u64::from(size) <= u64::from(limit)
}

pub fn import_external_texture(
  scope: &mut v8::PinScope,
  device_id: u64,
  handle: &Handle,
  descriptor: v8::Local<v8::Value>,
) -> Result<resource::GpuExternalTexture, OpError> {
  if !handle
    .device
    .features()
    .contains(wgpu::Features::EXTERNAL_TEXTURE)
  {
    return Err(js::unsupported("externalTexture"));
  }
  let object = js::object(scope, descriptor).ok_or_else(|| {
    OpError::type_("importExternalTexture requires a descriptor")
  })?;
  let source = js::get(scope, object, "source")?
    .ok_or_else(|| OpError::type_("The external texture source is required"))?;
  let color_space = js::get(scope, object, "colorSpace")?
    .map(|value| js::string(scope, value))
    .transpose()?
    .unwrap_or_else(|| "srgb".to_string());
  let color_space = match color_space.as_str() {
    "srgb" => ColorSpace::Srgb,
    "display-p3" => ColorSpace::DisplayP3,
    _ => {
      return Err(OpError::type_(
        "The external texture color space is invalid",
      ));
    }
  };
  let mut raster = match frame_pixels(scope, source) {
    FramePixels::Ready(raster) => raster,
    FramePixels::Closed => {
      return Err(OpError::dom("InvalidStateError", "The frame is closed"));
    }
    FramePixels::NotFrame => {
      return Err(OpError::type_(
        "importExternalTexture requires a VideoFrame",
      ));
    }
  };
  convert_color_space(&mut raster, color_space);
  if raster.width == 0 || raster.height == 0 {
    return Err(OpError::dom("InvalidStateError", "The frame has no pixels"));
  }
  let tight = if raster.format == SampleFormat::Unorm8 {
    raster.bytes.clone()
  } else {
    encode_texels(
      &raster,
      wgpu::TextureFormat::Rgba8Unorm,
      0,
      0,
      raster.width,
      raster.height,
      false,
    )?
  };
  let row = (raster.width as usize)
    .checked_mul(4)
    .ok_or_else(|| OpError::range("The frame is too wide"))?;
  let (bytes, stride) = pad_rows(&tight, row, raster.height);
  let label = resource::optional_label(scope, object)?;
  let texture = handle.device.create_texture(&wgpu::TextureDescriptor {
    label: label.as_deref(),
    size: wgpu::Extent3d {
      width: raster.width,
      height: raster.height,
      depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format: wgpu::TextureFormat::Rgba8Unorm,
    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    view_formats: &[],
  });
  handle.queue.write_texture(
    wgpu::TexelCopyTextureInfo {
      texture: &texture,
      mip_level: 0,
      origin: wgpu::Origin3d::ZERO,
      aspect: wgpu::TextureAspect::All,
    },
    &bytes,
    wgpu::TexelCopyBufferLayout {
      offset: 0,
      bytes_per_row: Some(stride),
      rows_per_image: Some(raster.height),
    },
    wgpu::Extent3d {
      width: raster.width,
      height: raster.height,
      depth_or_array_layers: 1,
    },
  );
  let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
  let external = handle.device.create_external_texture(
    &wgpu::ExternalTextureDescriptor {
      label: label.as_deref(),
      width: raster.width,
      height: raster.height,
      format: wgpu::ExternalTextureFormat::Rgba,
      yuv_conversion_matrix: [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0,
        0.0, 1.0,
      ],
      gamut_conversion_matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
      src_transfer_function: Default::default(),
      dst_transfer_function: Default::default(),
      sample_transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
      load_transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    },
    &[&view],
  );
  Ok(resource::GpuExternalTexture::new(
    external, device_id, texture, view, label,
  ))
}

fn raster_of(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Raster, OpError> {
  if let Ok(object) = v8::Local::<v8::Object>::try_from(value)
    && let Some(host) = unsafe {
      yuzuko_core::op::host_ref::<yuzuko_image::ImageBitmap>(scope, object)
    }
  {
    if host.get().is_detached() {
      return Err(OpError::dom("InvalidStateError", "The image is detached"));
    }
    return host.get().copy_raster().ok_or_else(|| {
      OpError::dom("InvalidStateError", "The image is detached")
    });
  }
  if let Some((id, width, height)) =
    yuzuko_window::offscreen_canvas(scope, value)
  {
    if let Ok(object) = v8::Local::<v8::Object>::try_from(value)
      && let Some(host) =
        unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) }
    {
      if host.get().is_detached() {
        return Err(OpError::dom(
          "InvalidStateError",
          "The canvas has been transferred",
        ));
      }
      if host.get().context_kind() == ContextKind::None {
        return Err(OpError::dom(
          "OperationError",
          "The canvas has no context",
        ));
      }
    }
    if let Some(snapshot) = yuzuko_window::snapshot_canvas(id) {
      let space = if snapshot.display_p3 {
        ColorSpace::DisplayP3
      } else {
        ColorSpace::Srgb
      };
      let format = if snapshot.float16 {
        SampleFormat::Float16
      } else {
        SampleFormat::Unorm8
      };
      let mut raster =
        Raster::new(snapshot.width, snapshot.height, space, format).map_err(
          |_| OpError::dom("InvalidStateError", "The canvas has no pixels"),
        )?;
      raster.bytes = snapshot.bytes;
      return Ok(raster);
    }
    return Raster::new(
      width as u32,
      height as u32,
      ColorSpace::Srgb,
      SampleFormat::Unorm8,
    )
    .map_err(|_| {
      OpError::dom("InvalidStateError", "The canvas has no pixels")
    });
  }
  match frame_pixels(scope, value) {
    FramePixels::Ready(raster) => return Ok(raster),
    FramePixels::Closed => {
      return Err(OpError::dom("InvalidStateError", "The frame is closed"));
    }
    FramePixels::NotFrame => {}
  }
  if let Ok(object) = v8::Local::<v8::Object>::try_from(value)
    && let Some(host) = unsafe {
      yuzuko_core::op::host_ref::<yuzuko_image::ImageData>(scope, object)
    }
  {
    return host.get().snapshot(scope);
  }
  Err(OpError::type_(
    "The external image is not an ImageBitmap, an ImageData, a VideoFrame, or an OffscreenCanvas",
  ))
}

fn encode_texels(
  raster: &Raster,
  format: wgpu::TextureFormat,
  origin_x: u32,
  origin_y: u32,
  width: u32,
  height: u32,
  flip_y: bool,
) -> Result<Vec<u8>, OpError> {
  let full = !flip_y
    && origin_x == 0
    && origin_y == 0
    && raster.width == width
    && raster.height == height;
  if full && raster.format == SampleFormat::Unorm8 {
    match format {
      wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
        return Ok(raster.bytes.clone());
      }
      wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
        let mut bytes = raster.bytes.clone();
        swap_red_blue(&mut bytes);
        return Ok(bytes);
      }
      _ => {}
    }
  }
  if full
    && raster.format == SampleFormat::Float16
    && format == wgpu::TextureFormat::Rgba16Float
  {
    return Ok(raster.bytes.clone());
  }
  let texel = format.block_copy_size(None).ok_or_else(|| {
    OpError::type_(
      "The destination format is not supported for an external image copy",
    )
  })? as usize;
  let row = (width as usize)
    .checked_mul(texel)
    .ok_or_else(|| OpError::range("The copy is too large"))?;
  let count = row
    .checked_mul(height as usize)
    .ok_or_else(|| OpError::range("The copy is too large"))?;
  let mut bytes = Vec::new();
  bytes
    .try_reserve_exact(count)
    .map_err(|_| OpError::range("The copy is too large"))?;
  for y in 0..height {
    for x in 0..width {
      let pixel_x = origin_x + x;
      // `flipY` copies the bottom row of the source rectangle first.
      let pixel_y = if flip_y {
        origin_y + (height - 1 - y)
      } else {
        origin_y + y
      };
      if raster.format == SampleFormat::Unorm8
        && (push_stored_unorm8(&mut bytes, raster, format, pixel_x, pixel_y)
          || push_unorm16_from_unorm8(
            &mut bytes, raster, format, pixel_x, pixel_y,
          ))
      {
        continue;
      }
      pack_texel(&mut bytes, format, encoded_pixel(raster, pixel_x, pixel_y))?;
    }
  }
  Ok(bytes)
}

/// Copies stored unorm8 channels. Wider and float destinations return false
/// and are quantized from the 0..1 value instead.
fn push_stored_unorm8(
  bytes: &mut Vec<u8>,
  raster: &Raster,
  format: wgpu::TextureFormat,
  x: u32,
  y: u32,
) -> bool {
  let index = (y * raster.width + x) as usize * 4;
  let pixel = match raster.bytes.get(index..index + 4) {
    Some(pixel) => pixel,
    None => return false,
  };
  match format {
    wgpu::TextureFormat::R8Unorm => bytes.push(pixel[0]),
    wgpu::TextureFormat::Rg8Unorm => bytes.extend_from_slice(&pixel[..2]),
    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
      bytes.extend_from_slice(pixel);
    }
    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
      bytes.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    _ => return false,
  }
  true
}

fn push_unorm16_from_unorm8(
  bytes: &mut Vec<u8>,
  raster: &Raster,
  format: wgpu::TextureFormat,
  x: u32,
  y: u32,
) -> bool {
  let count = match format {
    wgpu::TextureFormat::R16Unorm => 1,
    wgpu::TextureFormat::Rg16Unorm => 2,
    wgpu::TextureFormat::Rgba16Unorm => 4,
    _ => return false,
  };
  let index = (y * raster.width + x) as usize * 4;
  let Some(pixel) = raster.bytes.get(index..index + 4) else {
    return false;
  };
  for channel in pixel.iter().take(count) {
    let bits = byte_to_unorm(*channel, 65535) as u16;
    bytes.extend_from_slice(&bits.to_le_bytes());
  }
  true
}

fn byte_to_unorm(byte: u8, max: u32) -> u32 {
  (f64::from(byte) / 255.0 * f64::from(max)).round() as u32
}

fn encoded_pixel(raster: &Raster, x: u32, y: u32) -> [f32; 4] {
  let sample = raster.sample(i64::from(x), i64::from(y));
  match raster.format {
    // Unorm8 samples are stored as 0..255. Float16 samples are the value.
    SampleFormat::Unorm8 => sample.map(|channel| channel / 255.0),
    SampleFormat::Float16 => sample,
  }
}

fn pack_texel(
  bytes: &mut Vec<u8>,
  format: wgpu::TextureFormat,
  pixel: [f32; 4],
) -> Result<(), OpError> {
  match format {
    wgpu::TextureFormat::R8Unorm => push_unorm8(bytes, pixel, 1, false),
    wgpu::TextureFormat::Rg8Unorm => push_unorm8(bytes, pixel, 2, false),
    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
      push_unorm8(bytes, pixel, 4, false);
    }
    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
      push_unorm8(bytes, pixel, 4, true);
    }
    wgpu::TextureFormat::R16Unorm => push_unorm16(bytes, pixel, 1),
    wgpu::TextureFormat::Rg16Unorm => push_unorm16(bytes, pixel, 2),
    wgpu::TextureFormat::Rgba16Unorm => push_unorm16(bytes, pixel, 4),
    wgpu::TextureFormat::R16Float => push_f16(bytes, pixel, 1),
    wgpu::TextureFormat::Rg16Float => push_f16(bytes, pixel, 2),
    wgpu::TextureFormat::Rgba16Float => push_f16(bytes, pixel, 4),
    wgpu::TextureFormat::R32Float => push_f32(bytes, pixel, 1),
    wgpu::TextureFormat::Rg32Float => push_f32(bytes, pixel, 2),
    wgpu::TextureFormat::Rgba32Float => push_f32(bytes, pixel, 4),
    wgpu::TextureFormat::Rgb10a2Unorm => {
      let packed = unorm_bits(pixel[0], 1023.0)
        | (unorm_bits(pixel[1], 1023.0) << 10)
        | (unorm_bits(pixel[2], 1023.0) << 20)
        | (unorm_bits(pixel[3], 3.0) << 30);
      bytes.extend_from_slice(&packed.to_le_bytes());
    }
    wgpu::TextureFormat::Rg11b10Ufloat => {
      let packed = unsigned_float_bits(pixel[0], 6)
        | (unsigned_float_bits(pixel[1], 6) << 11)
        | (unsigned_float_bits(pixel[2], 5) << 22);
      bytes.extend_from_slice(&packed.to_le_bytes());
    }
    _ => {
      return Err(OpError::type_(
        "The destination format is not supported for an external image copy",
      ));
    }
  }
  Ok(())
}

fn push_unorm8(bytes: &mut Vec<u8>, pixel: [f32; 4], count: usize, bgra: bool) {
  let mut channels = pixel;
  if bgra {
    channels.swap(0, 2);
  }
  for channel in channels.into_iter().take(count) {
    bytes.push(unorm_bits(channel, 255.0) as u8);
  }
}

fn push_unorm16(bytes: &mut Vec<u8>, pixel: [f32; 4], count: usize) {
  for channel in pixel.into_iter().take(count) {
    bytes
      .extend_from_slice(&(unorm_bits(channel, 65535.0) as u16).to_le_bytes());
  }
}

fn push_f16(bytes: &mut Vec<u8>, pixel: [f32; 4], count: usize) {
  for channel in pixel.into_iter().take(count) {
    let bits = half::f16::from_f32(channel).to_bits();
    bytes.extend_from_slice(&bits.to_le_bytes());
  }
}

fn push_f32(bytes: &mut Vec<u8>, pixel: [f32; 4], count: usize) {
  for channel in pixel.into_iter().take(count) {
    bytes.extend_from_slice(&channel.to_le_bytes());
  }
}

fn unorm_bits(value: f32, max: f32) -> u32 {
  (value.clamp(0.0, 1.0) * max).round() as u32
}

/// Unsigned float with a 5-bit exponent, bias 15, and no sign bit.
/// `mantissa_bits` is 6 for the red and green of `rg11b10ufloat` and 5 for blue.
fn unsigned_float_bits(value: f32, mantissa_bits: u32) -> u32 {
  let exponent_max = (1u32 << 5) - 1;
  if value.is_nan() {
    return (exponent_max << mantissa_bits) | 1;
  }
  if value <= 0.0 {
    return 0;
  }
  let bits = value.to_bits();
  let mut exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
  let mut mantissa = bits & 0x007f_ffff;
  if exponent >= exponent_max as i32 {
    return exponent_max << mantissa_bits;
  }
  if exponent <= 0 {
    mantissa |= 0x0080_0000;
    let shift = (1 - exponent) as u32 + (23 - mantissa_bits);
    let rounded = round_right(mantissa, shift);
    let normal = 1u32 << mantissa_bits;
    return if rounded >= normal { normal } else { rounded };
  }
  let mut kept = round_right(mantissa, 23 - mantissa_bits);
  let mantissa_max = (1u32 << mantissa_bits) - 1;
  if kept > mantissa_max {
    kept = 0;
    exponent += 1;
    if exponent >= exponent_max as i32 {
      return exponent_max << mantissa_bits;
    }
  }
  ((exponent as u32) << mantissa_bits) | kept
}

fn round_right(value: u32, shift: u32) -> u32 {
  if shift == 0 || shift >= 32 {
    return if shift == 0 { value } else { 0 };
  }
  let half = 1u32 << (shift - 1);
  let kept = value >> shift;
  let remainder = value & (half.wrapping_mul(2) - 1);
  if remainder > half || (remainder == half && kept & 1 == 1) {
    kept + 1
  } else {
    kept
  }
}

fn pad_rows(tight: &[u8], row_bytes: usize, height: u32) -> (Vec<u8>, u32) {
  let stride = row_bytes.div_ceil(256) * 256;
  if stride == row_bytes {
    return (tight.to_vec(), stride as u32);
  }
  let mut padded = vec![0u8; stride * height as usize];
  for y in 0..height as usize {
    let src = y * row_bytes;
    let dst = y * stride;
    let end = src + row_bytes;
    if end > tight.len() {
      break;
    }
    padded[dst..dst + row_bytes].copy_from_slice(&tight[src..end]);
  }
  (padded, stride as u32)
}

fn swap_red_blue(bytes: &mut [u8]) {
  let (pixels, _) = bytes.as_chunks_mut::<4>();
  for pixel in pixels {
    pixel.swap(0, 2);
  }
}

#[cfg(test)]
mod tests {
  use super::blit_opaque;
  use super::byte_to_unorm;
  use super::encode_texels;
  use super::prepare_presented_rgba;
  use super::present_reads_back;
  use super::read_rgba;
  use super::straight_unorm8;
  use super::unsigned_float_bits;
  use yuzuko_image::ColorSpace;
  use yuzuko_image::Raster;
  use yuzuko_image::convert_color_space;
  use yuzuko_window::PresentTarget;

  #[test]
  fn external_image_texels_keep_unorm8_channels() {
    let raster = Raster::from_rgba8(
      2,
      1,
      ColorSpace::Srgb,
      &[10, 20, 30, 255, 40, 50, 60, 128],
    )
    .unwrap();
    let red =
      encode_texels(&raster, wgpu::TextureFormat::R8Unorm, 1, 0, 1, 1, false)
        .unwrap();
    assert_eq!(red, vec![40]);
    let pair =
      encode_texels(&raster, wgpu::TextureFormat::Rg8Unorm, 0, 0, 1, 1, false)
        .unwrap();
    assert_eq!(pair, vec![10, 20]);
    let half =
      encode_texels(&raster, wgpu::TextureFormat::R16Float, 0, 0, 1, 1, false)
        .unwrap();
    assert_eq!(half, 0x2905u16.to_le_bytes());
    let packed = encode_texels(
      &raster,
      wgpu::TextureFormat::Rgb10a2Unorm,
      0,
      0,
      1,
      1,
      false,
    )
    .unwrap();
    assert_eq!(packed, 0xc781_4028u32.to_le_bytes());
    let column = Raster::from_rgba8(
      1,
      2,
      ColorSpace::Srgb,
      &[10, 0, 0, 255, 40, 0, 0, 255],
    )
    .unwrap();
    let flipped =
      encode_texels(&column, wgpu::TextureFormat::R8Unorm, 0, 0, 1, 2, true)
        .unwrap();
    assert_eq!(flipped, vec![40, 10]);
    let wide = byte_to_unorm(255, 65535);
    assert_eq!(wide, 65535);
    assert_eq!(byte_to_unorm(1, 65535), 257);
    assert_eq!(unsigned_float_bits(0.0, 6), 0);
    assert_eq!(unsigned_float_bits(1.0, 6), 0x3c0);
    assert_eq!(unsigned_float_bits(1.0, 5), 0x1e0);
    let packed = unsigned_float_bits(1.0, 6)
      | (unsigned_float_bits(1.0, 6) << 11)
      | (unsigned_float_bits(1.0, 5) << 22);
    assert_eq!(packed, 0x3c0 | (0x3c0 << 11) | (0x1e0 << 22));
  }

  #[test]
  fn canvas_copy_unpremultiplies_and_quantizes() {
    let premul = straight_unorm8(
      &[0x66, 0, 0, 0x66],
      wgpu::TextureFormat::Rgba8Unorm,
      1,
      1,
      false,
    )
    .unwrap();
    assert_eq!(premul, vec![0xff, 0, 0, 0x66]);

    let opaque = straight_unorm8(
      &[0, 0, 0x66, 0x66],
      wgpu::TextureFormat::Bgra8Unorm,
      1,
      1,
      true,
    )
    .unwrap();
    assert_eq!(opaque, vec![0x66, 0, 0, 0xff]);

    let sample = half::f16::from_f32(0.4);
    let le = sample.to_le_bytes();
    let mut texels = [0u8; 8];
    texels[0..2].copy_from_slice(&le);
    texels[6..8].copy_from_slice(&le);
    let wide =
      straight_unorm8(&texels, wgpu::TextureFormat::Rgba16Float, 1, 1, false)
        .unwrap();
    assert_eq!(wide, vec![0xff, 0, 0, 0x66]);
  }

  #[test]
  fn opaque_present_forces_alpha_and_srgb_fallback_converts() {
    let mut stored = vec![1, 2, 3, 4];
    prepare_presented_rgba(
      &mut stored,
      1,
      1,
      ColorSpace::Srgb,
      PresentTarget::SrgbUnorm8,
      false,
    );
    assert_eq!(stored, vec![1, 2, 3, 4]);

    let mut opaque = vec![1, 2, 3, 4];
    prepare_presented_rgba(
      &mut opaque,
      1,
      1,
      ColorSpace::Srgb,
      PresentTarget::SrgbUnorm8,
      true,
    );
    assert_eq!(opaque, vec![1, 2, 3, 255]);

    let mut wide = vec![128, 40, 20, 128];
    prepare_presented_rgba(
      &mut wide,
      1,
      1,
      ColorSpace::DisplayP3,
      PresentTarget::SrgbUnorm8,
      true,
    );
    assert_eq!(wide[3], 255);
    assert_ne!(&wide[..3], &[128, 40, 20]);

    let mut kept = vec![128, 40, 20, 64];
    prepare_presented_rgba(
      &mut kept,
      1,
      1,
      ColorSpace::DisplayP3,
      PresentTarget::DisplayP3Unorm8,
      false,
    );
    assert_eq!(kept, vec![128, 40, 20, 64]);

    let mut premul = vec![100, 0, 0, 200];
    prepare_presented_rgba(
      &mut premul,
      1,
      1,
      ColorSpace::DisplayP3,
      PresentTarget::SrgbUnorm8,
      false,
    );
    assert_eq!(premul[3], 200);
    let mut straight =
      Raster::from_rgba8(1, 1, ColorSpace::DisplayP3, &[100, 0, 0, 200])
        .unwrap();
    convert_color_space(&mut straight, ColorSpace::Srgb);
    assert_ne!(&premul[..3], &straight.bytes[..3]);
  }

  #[test]
  fn same_size_srgb_does_not_read_back() {
    assert!(!present_reads_back(false, false));
    assert!(present_reads_back(true, false));
    assert!(present_reads_back(false, true));
  }

  #[test]
  fn opaque_blit_keeps_straight_color_and_writes_alpha() {
    let Some((device, queue)) = present_device() else {
      return;
    };
    let source = device.create_texture(&wgpu::TextureDescriptor {
      label: Some("opaque-source"),
      size: wgpu::Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: wgpu::TextureFormat::Rgba8Unorm,
      usage: wgpu::TextureUsages::COPY_DST
        | wgpu::TextureUsages::TEXTURE_BINDING,
      view_formats: &[],
    });
    queue.write_texture(
      source.as_image_copy(),
      &[10, 20, 30, 0],
      wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(4),
        rows_per_image: Some(1),
      },
      source.size(),
    );
    let target = device.create_texture(&wgpu::TextureDescriptor {
      label: Some("opaque-target"),
      size: source.size(),
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: wgpu::TextureFormat::Rgba8Unorm,
      usage: wgpu::TextureUsages::RENDER_ATTACHMENT
        | wgpu::TextureUsages::COPY_SRC,
      view_formats: &[],
    });
    let source_view =
      source.create_view(&wgpu::TextureViewDescriptor::default());
    let target_view =
      target.create_view(&wgpu::TextureViewDescriptor::default());
    blit_opaque(
      &device,
      &queue,
      &source_view,
      &target_view,
      wgpu::TextureFormat::Rgba8Unorm,
    );
    let pixels = read_rgba(&device, &queue, &target).expect("readback");
    assert_eq!(pixels, vec![10, 20, 30, 255]);
  }

  fn present_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    // Mesa lavapipe advertises debug utils without label functions.
    descriptor.flags = (wgpu::InstanceFlags::from_build_config()
      - wgpu::InstanceFlags::DEBUG)
      .with_env();
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(
      instance.request_adapter(&wgpu::RequestAdapterOptions::default()),
    )
    .ok()?;
    pollster::block_on(
      adapter.request_device(&wgpu::DeviceDescriptor::default()),
    )
    .ok()
  }
}

//! Present the default framebuffer on the window that shows the canvas.
//!
//! The owner thread's color texture is on the process device, so the present
//! samples it. A worker, a color-space conversion, an alpha fix, or a fit
//! that is not a smooth fill copies the texels first.
//!
//! Row 0 of the color texture is the WebGL bottom and row 0 of the window is
//! its top, so every path turns the rows over once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Mutex;

use yuzuko_window::{
  ImageRendering, ObjectFit, PresentRequest, PresentStyle, PresentTarget,
  RemoteGlFrame, canvas_is_transparent, canvas_style, composite_pad,
  rendering_is_smooth,
};

use crate::binding::flip_rows;
use crate::engine::Engine;
use crate::host;
use yuzuko_image::{
  ColorSpace, convert_rgba8, premultiply_rgba8, unpremultiply_rgba8,
};

#[derive(Clone)]
struct PresentAck {
  source_id: u64,
  generation: u64,
}

struct RemotePixels {
  width: u32,
  height: u32,
  display_p3: bool,
  premultiplied: bool,
  opaque_alpha: bool,
  bytes: Vec<u8>,
  ack: PresentAck,
}

enum Staged {
  Blit {
    texture: wgpu::Texture,
  },
  Pixels {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    ack: Option<PresentAck>,
  },
}

thread_local! {
  static STAGED: RefCell<Option<(u64, Staged)>> = const { RefCell::new(None) };
  static PENDING_ACK: RefCell<Option<(u64, PresentAck)>> =
    const { RefCell::new(None) };
  static REMOTE: RefCell<HashMap<u64, RemotePixels>> =
    RefCell::new(HashMap::new());
  static BLITTER: RefCell<Option<CachedBlit>> = const { RefCell::new(None) };
}

static ACKS: Mutex<Vec<PresentAck>> = Mutex::new(Vec::new());

fn lock_acks() -> std::sync::MutexGuard<'static, Vec<PresentAck>> {
  ACKS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct CachedBlit {
  device: wgpu::Device,
  format: wgpu::TextureFormat,
  pipeline: wgpu::RenderPipeline,
}

pub(crate) fn present_request(id: u64) -> Option<PresentRequest> {
  if let Some(space) =
    host::with_engine(id, |engine| engine.drawing_buffer_color_space)
  {
    return Some(request_for(space == ColorSpace::DisplayP3));
  }
  REMOTE.with(|remote| {
    remote
      .borrow()
      .get(&id)
      .map(|frame| request_for(frame.display_p3))
  })
}

fn request_for(display_p3: bool) -> PresentRequest {
  if display_p3 {
    PresentRequest::DisplayP3Unorm8
  } else {
    PresentRequest::SrgbUnorm8
  }
}

pub(crate) fn stage(
  device: &wgpu::Device,
  _queue: &wgpu::Queue,
  id: u64,
  target_width: u32,
  target_height: u32,
  target: PresentTarget,
) -> bool {
  if target_width == 0 || target_height == 0 {
    return false;
  }
  let staged = if host::alive(id) {
    stage_local(device, id, target_width, target_height, target)
  } else {
    stage_remote(id, target_width, target_height, target)
  };
  let Some(staged) = staged else {
    return false;
  };
  STAGED.with(|slot| *slot.borrow_mut() = Some((id, staged)));
  true
}

fn stage_local(
  device: &wgpu::Device,
  id: u64,
  target_width: u32,
  target_height: u32,
  target: PresentTarget,
) -> Option<Staged> {
  host::with_engine(id, |engine| {
    // The window blits or copies the drawing buffer after the recorded draws.
    engine.flush_draws();
    let style = canvas_style(id);
    let source_width = engine.width;
    let source_height = engine.height;
    if source_width == 0 || source_height == 0 {
      return None;
    }
    if direct_blit(
      engine,
      device,
      target,
      target_width,
      target_height,
      style.fit,
      style.rendering,
    ) {
      let texture = engine.present_color()?;
      return Some(Staged::Blit { texture });
    }
    let mut pixels = engine.copy_present_color()?;
    let (pixels, width, height) = prepare_presented_rgba(
      &mut pixels,
      PresentedSource {
        width: source_width,
        height: source_height,
        display_p3: engine.drawing_buffer_color_space == ColorSpace::DisplayP3,
        premultiplied: engine.attrs.premultiplied_alpha,
        opaque_alpha: !engine.attrs.alpha,
      },
      target,
      (target_width, target_height),
      style,
      pad_alpha(id),
    );
    Some(Staged::Pixels {
      pixels,
      width,
      height,
      ack: None,
    })
  })
  .flatten()
}

fn direct_blit(
  engine: &Engine,
  device: &wgpu::Device,
  target: PresentTarget,
  target_width: u32,
  target_height: u32,
  fit: ObjectFit,
  rendering: ImageRendering,
) -> bool {
  if engine.color.is_none()
    || &engine.device != device
    || !engine.attrs.alpha
    || !engine.attrs.premultiplied_alpha
  {
    return false;
  }
  let space_matches = matches!(
    (engine.drawing_buffer_color_space, target),
    (ColorSpace::Srgb, PresentTarget::SrgbUnorm8)
      | (ColorSpace::DisplayP3, PresentTarget::DisplayP3Unorm8)
  );
  if !space_matches {
    return false;
  }
  let same_size =
    engine.width == target_width && engine.height == target_height;
  same_size || (fit == ObjectFit::Fill && rendering_is_smooth(rendering))
}

fn stage_remote(
  id: u64,
  target_width: u32,
  target_height: u32,
  target: PresentTarget,
) -> Option<Staged> {
  let frame = REMOTE.with(|remote| remote.borrow_mut().remove(&id))?;
  let style = canvas_style(id);
  let mut pixels = frame.bytes;
  let (pixels, width, height) = prepare_presented_rgba(
    &mut pixels,
    PresentedSource {
      width: frame.width,
      height: frame.height,
      display_p3: frame.display_p3,
      premultiplied: frame.premultiplied,
      opaque_alpha: frame.opaque_alpha,
    },
    target,
    (target_width, target_height),
    style,
    pad_alpha(id),
  );
  Some(Staged::Pixels {
    pixels,
    width,
    height,
    ack: Some(frame.ack),
  })
}

fn pad_alpha(id: u64) -> u8 {
  if canvas_is_transparent(id) { 0 } else { 255 }
}

pub(crate) fn discard_staged() {
  STAGED.with(|slot| *slot.borrow_mut() = None);
  PENDING_ACK.with(|slot| *slot.borrow_mut() = None);
}

pub(crate) fn present(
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
  let ack = match &staged {
    Staged::Blit { .. } => None,
    Staged::Pixels { ack, .. } => ack.clone(),
  };
  match staged {
    Staged::Blit { texture } => {
      let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
      blit_view(device, queue, &view, target, format);
    }
    Staged::Pixels {
      pixels,
      width,
      height,
      ..
    } => {
      blit_rgba(device, queue, target, format, &pixels, width, height);
    }
  }
  if let Some(ack) = ack {
    PENDING_ACK.with(|slot| *slot.borrow_mut() = Some((id, ack)));
  }
  true
}

/// After `queue.present`. Clears a local drawing buffer and tells a worker
/// that its copied frame was shown.
pub(crate) fn presented(id: u64) {
  let ack = PENDING_ACK.with(|slot| {
    let pending = slot.borrow_mut().take()?;
    (pending.0 == id).then_some(pending.1)
  });
  host::with_engine(id, |engine| {
    if !engine.attrs.preserve_drawing_buffer {
      engine.discard_presented();
    }
  });
  if let Some(ack) = ack {
    lock_acks().push(ack);
  }
}

pub(crate) fn forget(id: u64) {
  REMOTE.with(|remote| {
    remote.borrow_mut().remove(&id);
  });
  STAGED.with(|slot| {
    if slot
      .borrow()
      .as_ref()
      .is_some_and(|(staged, _)| *staged == id)
    {
      *slot.borrow_mut() = None;
    }
  });
}

pub(crate) fn apply_present_acks() {
  let acks = std::mem::take(&mut *lock_acks());
  for ack in acks {
    host::with_engine(ack.source_id, |engine| {
      engine.discard_if_presented(ack.generation);
    });
  }
}

pub(crate) fn copy_worker_frame(id: u64) -> Option<RemoteGlFrame> {
  host::with_engine(id, |engine| {
    let (generation, bytes) = engine.take_worker_copy()?;
    let width = engine.width;
    let height = engine.height;
    Some(RemoteGlFrame {
      source_id: engine.canvas_id(),
      generation,
      width,
      height,
      display_p3: engine.drawing_buffer_color_space == ColorSpace::DisplayP3,
      premultiplied: engine.attrs.premultiplied_alpha,
      opaque_alpha: !engine.attrs.alpha,
      bytes,
    })
  })
  .flatten()
}

pub(crate) fn deliver_remote(id: u64, frame: RemoteGlFrame) {
  REMOTE.with(|remote| {
    remote.borrow_mut().insert(
      id,
      RemotePixels {
        width: frame.width,
        height: frame.height,
        display_p3: frame.display_p3,
        premultiplied: frame.premultiplied,
        opaque_alpha: frame.opaque_alpha,
        bytes: frame.bytes,
        ack: PresentAck {
          source_id: frame.source_id,
          generation: frame.generation,
        },
      },
    );
  });
}

struct PresentedSource {
  width: u32,
  height: u32,
  display_p3: bool,
  premultiplied: bool,
  opaque_alpha: bool,
}

/// Forces opaque alpha, converts color, premultiplies, and letterboxes.
/// The rows stay bottom first. `blit_view` turns them over.
fn prepare_presented_rgba(
  pixels: &mut Vec<u8>,
  source: PresentedSource,
  target: PresentTarget,
  target_size: (u32, u32),
  style: PresentStyle,
  pad: u8,
) -> (Vec<u8>, u32, u32) {
  let PresentedSource {
    width,
    height,
    display_p3,
    premultiplied,
    opaque_alpha,
  } = source;
  let (target_width, target_height) = target_size;
  let PresentStyle { fit, rendering } = style;
  if opaque_alpha {
    for pixel in pixels.as_chunks_mut::<4>().0 {
      pixel[3] = 255;
    }
  }
  let source = if display_p3 {
    ColorSpace::DisplayP3
  } else {
    ColorSpace::Srgb
  };
  let destination = match target {
    PresentTarget::DisplayP3Unorm8 | PresentTarget::ExtendedDisplayP3 => {
      ColorSpace::DisplayP3
    }
    PresentTarget::SrgbUnorm8 | PresentTarget::ExtendedSrgb => ColorSpace::Srgb,
  };
  if source != destination {
    if premultiplied {
      unpremultiply_rgba8(pixels);
    }
    convert_rgba8(pixels, source, destination);
    if premultiplied {
      premultiply_rgba8(pixels);
    }
  } else if !premultiplied {
    premultiply_rgba8(pixels);
  }
  let size_differs = width != target_width || height != target_height;
  let fill_smooth = fit == ObjectFit::Fill && rendering_is_smooth(rendering);
  if !size_differs || fill_smooth || target_width == 0 || target_height == 0 {
    let pixels = std::mem::take(pixels);
    return (pixels, width, height);
  }
  // An odd letterbox margin rounds toward the window's top, so the fit reads
  // and writes the top row first.
  flip_rows(pixels, width);
  let mut pixels = composite_pad(
    pixels,
    width,
    height,
    target_width,
    target_height,
    fit,
    rendering,
    pad,
  );
  flip_rows(&mut pixels, target_width);
  (pixels, target_width, target_height)
}

const BLIT_SHADER: &str = "
@group(0) @binding(0) var source: texture_2d<f32>;

struct Varyings {
  @builtin(position) position: vec4f,
  @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Varyings {
  let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
  var out: Varyings;
  out.position = vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
  // Clip y -1 is the bottom of the window and v 0 is the WebGL bottom.
  out.uv = corner;
  return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4f {
  let size = textureDimensions(source);
  let texel = min(vec2u(in.uv * vec2f(size)), size - 1u);
  return textureLoad(source, texel, 0);
}
";

fn blit_pipeline(
  device: &wgpu::Device,
  format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
  let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
    label: Some("yuzuko-webgl-present"),
    source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
  });
  device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
    label: Some("yuzuko-webgl-present"),
    layout: None,
    vertex: wgpu::VertexState {
      module: &module,
      entry_point: Some("vs_main"),
      compilation_options: wgpu::PipelineCompilationOptions::default(),
      buffers: &[],
    },
    primitive: wgpu::PrimitiveState::default(),
    depth_stencil: None,
    multisample: wgpu::MultisampleState::default(),
    fragment: Some(wgpu::FragmentState {
      module: &module,
      entry_point: Some("fs_main"),
      compilation_options: wgpu::PipelineCompilationOptions::default(),
      targets: &[Some(format.into())],
    }),
    multiview_mask: None,
    cache: None,
  })
}

/// Draws the nearest texel of `source` over `target`, bottom row first.
fn blit_view(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  source: &wgpu::TextureView,
  target: &wgpu::TextureView,
  format: wgpu::TextureFormat,
) {
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgl-present"),
    });
  BLITTER.with(|slot| {
    let mut slot = slot.borrow_mut();
    let stale = slot
      .as_ref()
      .is_none_or(|cached| cached.format != format || &cached.device != device);
    if stale {
      *slot = Some(CachedBlit {
        device: device.clone(),
        format,
        pipeline: blit_pipeline(device, format),
      });
    }
    let Some(cached) = slot.as_ref() else {
      return;
    };
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("yuzuko-webgl-present"),
      layout: &cached.pipeline.get_bind_group_layout(0),
      entries: &[wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::TextureView(source),
      }],
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
      label: Some("yuzuko-webgl-present"),
      color_attachments: &[Some(wgpu::RenderPassColorAttachment {
        view: target,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
          load: wgpu::LoadOp::Load,
          store: wgpu::StoreOp::Store,
        },
      })],
      depth_stencil_attachment: None,
      timestamp_writes: None,
      occlusion_query_set: None,
      multiview_mask: None,
    });
    pass.set_pipeline(&cached.pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..3, 0..1);
  });
  queue.submit([encoder.finish()]);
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
    label: Some("yuzuko-webgl-present"),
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
  blit_view(device, queue, &view, target, format);
}

#[cfg(test)]
mod tests {
  use super::{PresentedSource, blit_view, prepare_presented_rgba};
  use crate::engine::{Attrs, Engine};
  use yuzuko_window::{ImageRendering, ObjectFit, PresentStyle, PresentTarget};

  fn prepare(
    pixels: &mut Vec<u8>,
    source: PresentedSource,
  ) -> (Vec<u8>, u32, u32) {
    prepare_presented_rgba(
      pixels,
      source,
      PresentTarget::SrgbUnorm8,
      (1, 1),
      PresentStyle {
        fit: ObjectFit::Fill,
        rendering: ImageRendering::Auto,
      },
      255,
    )
  }

  #[test]
  fn display_p3_straight_color_converts_and_keeps_alpha() {
    let mut pixels = vec![128, 64, 32, 200];
    let (out, width, height) = prepare(
      &mut pixels,
      PresentedSource {
        width: 1,
        height: 1,
        display_p3: true,
        premultiplied: false,
        opaque_alpha: false,
      },
    );
    assert_eq!(out, vec![138, 59, 21, 200]);
    assert_eq!((width, height), (1, 1));
  }

  #[test]
  fn the_webgl_bottom_is_the_bottom_of_the_window() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(0x4000);
    engine.scissor(0, 0, 4, 1);
    engine.enable(0x0C11);
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(0x4000);
    engine.flush_draws();
    let source = engine.present_color().expect("color");
    // The window's texture, whose row 0 is the top.
    engine.discard_presented();
    let window = engine.color.clone().expect("window");
    let (device, queue, _) = engine.default_color().expect("device");
    blit_view(
      &device,
      &queue,
      &source.create_view(&wgpu::TextureViewDescriptor::default()),
      &window.create_view(&wgpu::TextureViewDescriptor::default()),
      window.format(),
    );
    let pixels = engine.copy_default_color().expect("read");
    assert_eq!(pixels[..48], [255, 0, 0, 255].repeat(12));
    assert_eq!(pixels[48..], [0, 0, 255, 255].repeat(4));
  }

  #[test]
  fn an_odd_letterbox_margin_rounds_from_the_top() {
    // Bottom first: blue is the WebGL bottom.
    let mut pixels = [[0, 0, 255, 255], [255, 0, 0, 255]].concat();
    let source = PresentedSource {
      width: 1,
      height: 2,
      display_p3: false,
      premultiplied: true,
      opaque_alpha: false,
    };
    let style = PresentStyle {
      fit: ObjectFit::None,
      rendering: ImageRendering::Pixelated,
    };
    let top_first = [[255, 0, 0, 255], [0, 0, 255, 255]].concat();
    let expected = yuzuko_window::composite_pad(
      &top_first,
      1,
      2,
      1,
      5,
      style.fit,
      style.rendering,
      255,
    );
    let (mut out, _, _) = prepare_presented_rgba(
      &mut pixels,
      source,
      PresentTarget::SrgbUnorm8,
      (1, 5),
      style,
      255,
    );
    crate::binding::flip_rows(&mut out, 1);
    assert_eq!(out, expected);
  }

  #[test]
  fn straight_alpha_is_premultiplied() {
    let mut pixels = vec![255, 0, 0, 128];
    let (out, _, _) = prepare(
      &mut pixels,
      PresentedSource {
        width: 1,
        height: 1,
        display_p3: false,
        premultiplied: false,
        opaque_alpha: false,
      },
    );
    assert_eq!(out, vec![128, 0, 0, 128]);
  }

  #[test]
  fn opaque_alpha_is_forced_before_premultiply() {
    let mut pixels = vec![255, 0, 0, 10];
    let (out, _, _) = prepare(
      &mut pixels,
      PresentedSource {
        width: 1,
        height: 1,
        display_p3: false,
        premultiplied: false,
        opaque_alpha: true,
      },
    );
    assert_eq!(out, vec![255, 0, 0, 255]);
  }
}

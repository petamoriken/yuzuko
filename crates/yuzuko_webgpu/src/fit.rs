//! Draws a canvas texture into a surface of another size, or in another color
//! space, without reading it back.
//!
//! The sampling matches `yuzuko_window::composite_pad`, which the other
//! contexts use on the CPU.

use std::cell::RefCell;

use yuzuko_window::ImageRendering;
use yuzuko_window::ObjectFit;

const SHADER: &str = r"
struct Params {
  origin: vec2<i32>,
  dest: vec2<u32>,
  // The bitmap scaled by `factor` with nearest sampling.
  virtual_size: vec2<u32>,
  factor: vec2<u32>,
  smooth_sampling: u32,
  to_srgb: u32,
  opaque: u32,
  pad_alpha: f32,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
  let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
  return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn to_linear(value: vec3<f32>) -> vec3<f32> {
  let high = pow((value + 0.055) / 1.055, vec3<f32>(2.4));
  return select(high, value / 12.92, value <= vec3<f32>(0.04045));
}

fn to_encoded(value: vec3<f32>) -> vec3<f32> {
  let high = 1.055 * pow(max(value, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4))
    - 0.055;
  return select(high, value * 12.92, value <= vec3<f32>(0.0031308));
}

fn display_p3_to_srgb(value: vec3<f32>) -> vec3<f32> {
  let p3 = to_linear(value);
  let srgb = vec3<f32>(
    dot(p3, vec3<f32>(1.2249402, -0.2249402, 0.0)),
    dot(p3, vec3<f32>(-0.042057, 1.042057, 0.0)),
    dot(p3, vec3<f32>(-0.0196376, -0.078636, 1.0982736)),
  );
  return clamp(to_encoded(srgb), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn texel(at: vec2<u32>) -> vec4<f32> {
  var color = textureLoad(source, vec2<i32>(at / params.factor), 0);
  if params.to_srgb != 0u {
    if params.opaque != 0u {
      color = vec4<f32>(display_p3_to_srgb(color.rgb), color.a);
    } else if color.a > 0.0 {
      // Premultiplied color converts as straight color.
      let straight = min(color.rgb / color.a, vec3<f32>(1.0));
      color = vec4<f32>(display_p3_to_srgb(straight) * color.a, color.a);
    }
  }
  if params.opaque != 0u {
    color.a = 1.0;
  }
  return color;
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
  let local = vec2<i32>(position.xy) - params.origin;
  if any(local < vec2<i32>(0)) || any(local >= vec2<i32>(params.dest)) {
    return vec4<f32>(0.0, 0.0, 0.0, params.pad_alpha);
  }
  let size = params.virtual_size;
  if params.smooth_sampling == 0u {
    let at = vec2<u32>(local) * size / params.dest;
    return texel(min(at, size - 1u));
  }
  let scale = vec2<f32>(size) / vec2<f32>(params.dest);
  let at = clamp(
    (vec2<f32>(local) + 0.5) * scale - 0.5,
    vec2<f32>(0.0),
    vec2<f32>(size - 1u),
  );
  let low = vec2<u32>(floor(at));
  let high = min(low + 1u, size - 1u);
  let t = at - vec2<f32>(low);
  let top = mix(texel(low), texel(vec2<u32>(high.x, low.y)), t.x);
  let bottom = mix(texel(vec2<u32>(low.x, high.y)), texel(high), t.x);
  return mix(top, bottom, t.y);
}
";

/// How the bitmap lands on the surface.
pub(crate) struct Fit {
  pub(crate) source: (u32, u32),
  pub(crate) target: (u32, u32),
  pub(crate) fit: ObjectFit,
  pub(crate) rendering: ImageRendering,
  /// Converts Display P3 texels for an sRGB surface.
  pub(crate) to_srgb: bool,
  /// Writes alpha 1 and keeps the stored color.
  pub(crate) opaque: bool,
  /// Alpha of the black around the bitmap.
  pub(crate) pad_alpha: u8,
}

impl Fit {
  /// The bytes of the shader's `Params`.
  fn params(&self) -> [u8; 48] {
    let (source_width, source_height) = self.source;
    let (x, y, width, height) = yuzuko_window::dest_rect(
      self.fit,
      source_width,
      source_height,
      self.target.0,
      self.target.1,
    );
    let (factor_x, factor_y) = if self.rendering == ImageRendering::Pixelated {
      (
        yuzuko_window::integer_factor(source_width, width),
        yuzuko_window::integer_factor(source_height, height),
      )
    } else {
      (1, 1)
    };
    let virtual_width = source_width.saturating_mul(factor_x);
    let virtual_height = source_height.saturating_mul(factor_y);
    let smooth = match self.rendering {
      ImageRendering::Auto | ImageRendering::Smooth => true,
      ImageRendering::CrispEdges => false,
      ImageRendering::Pixelated => {
        (virtual_width, virtual_height) != (width, height)
      }
    };
    let words = [
      x as u32,
      y as u32,
      width,
      height,
      virtual_width,
      virtual_height,
      factor_x,
      factor_y,
      u32::from(smooth),
      u32::from(self.to_srgb),
      u32::from(self.opaque),
      (f32::from(self.pad_alpha) / 255.0).to_bits(),
    ];
    let mut bytes = [0u8; 48];
    for (slot, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
      *slot = word.to_le_bytes();
    }
    bytes
  }
}

struct Cached {
  device: wgpu::Device,
  format: wgpu::TextureFormat,
  pipeline: wgpu::RenderPipeline,
}

thread_local! {
  static PIPELINE: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

fn pipeline(
  device: &wgpu::Device,
  format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
  PIPELINE.with(|slot| {
    let mut slot = slot.borrow_mut();
    if let Some(cached) = slot.as_ref()
      && cached.format == format
      && &cached.device == device
    {
      return cached.pipeline.clone();
    }
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
      label: Some("yuzuko-webgpu-fit"),
      source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline =
      device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("yuzuko-webgpu-fit"),
        layout: None,
        vertex: wgpu::VertexState {
          module: &module,
          entry_point: Some("vertex"),
          compilation_options: wgpu::PipelineCompilationOptions::default(),
          buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
          module: &module,
          entry_point: Some("fragment"),
          compilation_options: wgpu::PipelineCompilationOptions::default(),
          targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
      });
    *slot = Some(Cached {
      device: device.clone(),
      format,
      pipeline: pipeline.clone(),
    });
    pipeline
  })
}

pub(crate) fn draw(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  source: &wgpu::TextureView,
  target: &wgpu::TextureView,
  format: wgpu::TextureFormat,
  fit: &Fit,
) {
  let pipeline = pipeline(device, format);
  let params = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgpu-fit"),
    size: 48,
    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    mapped_at_creation: false,
  });
  queue.write_buffer(&params, 0, &fit.params());
  let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
    label: Some("yuzuko-webgpu-fit"),
    layout: &pipeline.get_bind_group_layout(0),
    entries: &[
      wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::TextureView(source),
      },
      wgpu::BindGroupEntry {
        binding: 1,
        resource: params.as_entire_binding(),
      },
    ],
  });
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgpu-fit"),
    });
  {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
      label: Some("yuzuko-webgpu-fit"),
      color_attachments: &[Some(wgpu::RenderPassColorAttachment {
        view: target,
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
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
  }
  queue.submit([encoder.finish()]);
}

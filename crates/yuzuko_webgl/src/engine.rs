//! WebGL state machine. GPU work is recorded from `clear` and draws.

use std::collections::HashMap;

use crate::gpu::{self, Gpu};
use yuzuko_image::ColorSpace;

pub const COLOR_BUFFER_BIT: u32 = 0x00004000;
pub const DEPTH_BUFFER_BIT: u32 = 0x00000100;
pub const STENCIL_BUFFER_BIT: u32 = 0x00000400;
/// Draws recorded into one command buffer before it is submitted.
const DRAW_BATCH: u32 = 256;
const NO_ERROR: u32 = 0;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const INVALID_FRAMEBUFFER_OPERATION: u32 = 0x0506;
const RGBA: u32 = 0x1908;
const UNSIGNED_BYTE: u32 = 0x1401;

/// Window y 0 and texture coordinate v 0 are wgpu row 0. The vertex shader
/// negates clip Y so that row is the bottom of the WebGL window. The
/// rasterizer's front face is swapped to keep a counterclockwise triangle
/// front. `readPixels`, the viewport, the scissor, and `blitFramebuffer`
/// address that row directly.
pub(crate) const ROW0_IS_TOP: bool = false;

#[derive(Clone, Copy, Debug)]
pub struct Attrs {
  pub alpha: bool,
  pub depth: bool,
  pub stencil: bool,
  /// Observed from the request and always reported false.
  #[allow(dead_code)]
  pub antialias: bool,
  pub premultiplied_alpha: bool,
  pub preserve_drawing_buffer: bool,
}

impl Default for Attrs {
  fn default() -> Self {
    Self {
      alpha: true,
      depth: true,
      stencil: false,
      antialias: true,
      premultiplied_alpha: true,
      preserve_drawing_buffer: false,
    }
  }
}

/// Features that WebGL 2 has from the start and WebGL 1 gains from an extension.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Caps {
  pub element_index_uint: bool,
  pub blend_minmax: bool,
  pub vertex_array: bool,
  pub instanced: bool,
  pub draw_buffers: bool,
  pub debug_renderer: bool,
  pub fbo_render_mipmap: bool,
  pub standard_derivatives: bool,
  pub shader_texture_lod: bool,
  pub frag_depth: bool,
  pub srgb: bool,
  pub texture_float: bool,
  pub texture_half_float: bool,
  pub texture_float_linear: bool,
  pub texture_half_float_linear: bool,
  pub color_buffer_half_float: bool,
  pub color_buffer_float: bool,
  pub float_blend: bool,
  pub s3tc: bool,
  pub s3tc_srgb: bool,
  pub rgtc: bool,
  pub bptc: bool,
  pub etc: bool,
  pub etc1: bool,
  pub astc: bool,
  pub anisotropic: bool,
  pub parallel_compile: bool,
  pub depth_texture: bool,
}

impl Caps {
  fn initial(version: u8, float_filterable: bool) -> Self {
    let promoted = version >= 2;
    Self {
      element_index_uint: promoted,
      blend_minmax: promoted,
      vertex_array: promoted,
      instanced: promoted,
      draw_buffers: promoted,
      debug_renderer: false,
      fbo_render_mipmap: promoted,
      standard_derivatives: promoted,
      shader_texture_lod: promoted,
      frag_depth: promoted,
      srgb: promoted,
      texture_half_float: promoted,
      texture_half_float_linear: promoted,
      color_buffer_half_float: promoted,
      // 32-bit float sampling needs the device feature. WebGL 2 makes the
      // format core only when that sampling actually works.
      texture_float: promoted && float_filterable,
      texture_float_linear: false,
      color_buffer_float: false,
      float_blend: false,
      s3tc: false,
      s3tc_srgb: false,
      rgtc: false,
      bptc: false,
      etc: false,
      etc1: false,
      astc: false,
      anisotropic: false,
      parallel_compile: false,
      depth_texture: promoted,
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ClearKey {
  colors: u8,
  mask: u8,
  depth_write: bool,
  /// Front stencil write mask. `0` keeps the previous stencil. `glClear`
  /// passes `0xff` whenever the stencil bit is set.
  stencil_mask: u8,
  has_depth: bool,
  has_stencil: bool,
  format: u8,
  depth_format: u8,
  /// wgpu sample count of the attachment, 1 or 4.
  samples: u32,
}

enum ColorPick {
  First,
  Slot(usize),
}

struct ClearPaint {
  color: [f32; 4],
  depth: f32,
  stencil: u32,
  color_bit: bool,
  depth_write: bool,
  stencil_mask: u8,
  pick: ColorPick,
  /// The raw channels of an integer clear. `color` is unused then.
  bits: Option<[u32; 4]>,
}

pub struct Engine {
  pub version: u8,
  pub width: u32,
  pub height: u32,
  pub(crate) attrs: Attrs,
  /// Canvas this drawing buffer presents. `0` is an engine with no canvas.
  pub(crate) canvas_id: u64,
  /// Texture and renderbuffer ids whose records the current call removed.
  forgotten: Vec<(u8, u64)>,
  /// The default framebuffer color changed and has not been copied for a worker.
  color_dirty: bool,
  /// Generations copied to the owning window. A present ack names one of them.
  present_serial: u64,
  /// The drawing buffer was cleared after a present and nothing has drawn into
  /// it since. A present then shows `shown`, the frame already on screen.
  frame_shown: bool,
  /// The color texture the window last presented. The drawing buffer draws
  /// into `color`, a second texture, so the presented frame stays intact.
  shown: Option<wgpu::Texture>,
  pub(crate) device: wgpu::Device,
  /// Reach it through `queue()`, which submits the recorded draws first.
  gpu_queue: wgpu::Queue,
  /// Draws recorded since the last submit. Every other submit, queue write,
  /// and device wait submits these first, so the GPU still runs commands
  /// in call order.
  pending: Option<wgpu::CommandEncoder>,
  pending_draws: u32,
  /// Draws `flush` submitted since the last wait for the GPU.
  unwaited_draws: u32,
  /// The last submit of recorded draws. The next one waits for it.
  last_batch: Option<wgpu::SubmissionIndex>,
  pub(crate) color: Option<wgpu::Texture>,
  pub(crate) color_view: Option<wgpu::TextureView>,
  pub(crate) depth: Option<wgpu::Texture>,
  pub(crate) depth_view: Option<wgpu::TextureView>,
  pub(crate) clear_color: [f32; 4],
  pub(crate) clear_depth: f32,
  pub(crate) clear_stencil: u32,
  pub(crate) color_mask: [bool; 4],
  pub(crate) depth_mask: bool,
  pub(crate) viewport: [i32; 4],
  pub(crate) scissor_box: [i32; 4],
  pub(crate) scissor_test: bool,
  pub(crate) pack_alignment: u32,
  pub(crate) pack_row_length: u32,
  pub(crate) pack_skip_pixels: u32,
  pub(crate) pack_skip_rows: u32,
  /// `UNPACK_COLORSPACE_CONVERSION_WEBGL`. `0` is `NONE`.
  pub(crate) unpack_colorspace: u32,
  /// The `ArrayBufferView` of the upload in progress. `None` for null pixels
  /// and for a `TexImageSource`.
  pub(crate) pixel_view: Option<crate::texture::PixelView>,
  pub(crate) unpack_color_space: ColorSpace,
  pub(crate) drawing_buffer_color_space: ColorSpace,
  /// `drawingBufferToneMapping({mode})`. `"extended"` does not change pixels.
  pub(crate) tone_mapping_extended: bool,
  pub(crate) error: u32,
  pub(crate) draw: crate::draw::State,
  clear_layout: wgpu::BindGroupLayout,
  clear_buffer: wgpu::Buffer,
  clear_shaders: HashMap<u8, wgpu::ShaderModule>,
  clear_pipes: HashMap<ClearKey, wgpu::RenderPipeline>,
  pub(crate) max_color_attachments: u32,
  pub(crate) max_vertex_attribs: u32,
  pub(crate) max_fragment_textures: u32,
  pub(crate) max_vertex_textures: u32,
  pub(crate) max_combined_textures: u32,
  pub(crate) uniform_offset_alignment: u32,
  pub(crate) caps: Caps,
  pub(crate) depth_range: [f32; 2],
  pub(crate) mipmap_hint: u32,
  pub(crate) derivative_hint: u32,
  pub(crate) polygon_factor: f32,
  pub(crate) polygon_units: f32,
  pub(crate) coverage_value: f32,
  pub(crate) coverage_invert: bool,
  pub(crate) vendor: String,
  pub(crate) renderer: String,
  pub(crate) float32_filterable: bool,
  pub(crate) float32_blendable: bool,
  pub(crate) bc: bool,
  pub(crate) bc_sliced_3d: bool,
  pub(crate) etc2: bool,
  pub(crate) astc: bool,
  pub(crate) astc_sliced_3d: bool,
  pub(crate) astc_hdr: bool,
  pub(crate) anisotropic: bool,
  pub(crate) depth_stencil: bool,
  /// False on Direct3D 12, where the point builtins cannot be emitted.
  pub(crate) point_sprites: bool,
  pub(crate) depth_upload_layout: Option<wgpu::BindGroupLayout>,
  pub(crate) depth_upload_pipes: HashMap<u8, wgpu::RenderPipeline>,
  pub(crate) depth_readback_layout: Option<wgpu::BindGroupLayout>,
  pub(crate) depth_readback_pipe: Option<wgpu::RenderPipeline>,
  /// Staging buffer for `readPixels`, reused while it is large enough.
  readback: Option<wgpu::Buffer>,
}

/// Where `readPixels` puts its rows, from the `PACK_*` store parameters.
#[derive(Clone, Copy)]
pub(crate) struct PackLayout {
  /// Bytes before the first texel.
  skip: usize,
  /// Bytes from one row to the next.
  stride: usize,
  /// Bytes of one row of the request.
  row: usize,
}

impl PackLayout {
  /// `None` when [`Self::span`] would not fit in a `Vec`.
  fn new(
    width: u32,
    height: u32,
    pixel_bytes: u32,
    row_length: u32,
    skip_pixels: u32,
    skip_rows: u32,
    alignment: u32,
  ) -> Option<Self> {
    let pixel = u64::from(pixel_bytes);
    let row = u64::from(width).checked_mul(pixel)?;
    let pixels_per_row = if row_length > 0 { row_length } else { width };
    let stride = align_up_u64(
      u64::from(pixels_per_row).checked_mul(pixel)?,
      u64::from(alignment.max(1)),
    )?;
    // An empty rectangle writes nothing, whatever it skips.
    let (skip, span) = if row == 0 || height == 0 {
      (0, 0)
    } else {
      let skip = u64::from(skip_rows)
        .checked_mul(stride)?
        .checked_add(u64::from(skip_pixels).checked_mul(pixel)?)?;
      // The last row is not padded. `readPixels` sizes the buffer that way.
      let span = stride
        .checked_mul(u64::from(height - 1))?
        .checked_add(row)?
        .checked_add(skip)?;
      (skip, span)
    };
    fits_alloc(span)?;
    Some(Self {
      skip: usize::try_from(skip).ok()?,
      stride: fits_alloc(stride)?,
      row: fits_alloc(row)?,
    })
  }

  /// Bytes from the destination offset to the end of the last row.
  pub(crate) fn span(&self, height: u32) -> usize {
    if height == 0 || self.row == 0 {
      return 0;
    }
    self.skip + self.stride * (height as usize - 1) + self.row
  }

  /// Destination offset and source range of each row of `inside`, a rectangle
  /// of the request in pixels.
  pub(crate) fn rows(
    self,
    inside: [u32; 4],
    pixel_bytes: usize,
  ) -> impl Iterator<Item = (usize, std::ops::Range<usize>)> {
    let [x, y, width, height] = inside.map(|value| value as usize);
    let at = x * pixel_bytes;
    let len = width * pixel_bytes;
    let rows = if len == 0 { 0 } else { height };
    (y..y + rows).map(move |row| {
      let from = row * self.row + at;
      (self.skip + row * self.stride + at, from..from + len)
    })
  }
}

/// RGBA8 from `readPixels`. `inside_*` is the source rectangle that lies on
/// the framebuffer, in pixels of the request. A zero size means every
/// requested texel was outside.
pub(crate) struct ReadWindow {
  /// The whole request, tightly packed.
  pub pixels: Vec<u8>,
  pub layout: PackLayout,
  /// 4 for `UNSIGNED_BYTE`, and 16 for four 32-bit integer channels.
  pub pixel_bytes: u32,
  pub inside_x: u32,
  pub inside_y: u32,
  pub inside_width: u32,
  pub inside_height: u32,
}

pub(crate) struct TightRead {
  pub(crate) pixels: Vec<u8>,
  pub(crate) inside_x: u32,
  pub(crate) inside_y: u32,
  pub(crate) inside_width: u32,
  pub(crate) inside_height: u32,
}

/// A color copy the GPU was asked for and the CPU has not read yet.
struct PendingCopy {
  buffer: wgpu::Buffer,
  mapped: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
  /// Bytes of one row without padding, and with it.
  tight: usize,
  stride: usize,
  height: usize,
  /// The canvas has no alpha, so its alpha reads as 1.
  opaque: bool,
}

/// Places the bytes of a [`PendingCopy`] in the requested rectangle.
type Place = Box<dyn FnOnce(Vec<u8>) -> TightRead>;

struct ReadPlan {
  /// `None` when no texel of the rectangle is inside the framebuffer.
  copy: Option<PendingCopy>,
  place: Place,
}

/// A `readPixels` into a pixel pack buffer that has not been written yet.
pub(crate) struct PackRead {
  buffer: crate::draw::BufferKey,
  offset: usize,
  plan: ReadPlan,
  layout: PackLayout,
  pixel_bytes: usize,
}

pub(crate) struct ColorCopy {
  pub(crate) texture: wgpu::Texture,
  pub(crate) mip_level: u32,
  pub(crate) layer: u32,
  pub(crate) fb_height: u32,
}

impl Engine {
  pub fn create(
    version: u8,
    width: u32,
    height: u32,
    attrs: Attrs,
  ) -> Result<Self, String> {
    gpu::ensure()?;
    let gpu = gpu::with_gpu(clone_gpu).ok_or("WebGL device is unavailable")?;
    let (width, height) = fit_drawing_size(&gpu.device, width, height);
    let clear_layout =
      gpu
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
          label: Some("yuzuko-webgl-clear"),
          entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
              ty: wgpu::BufferBindingType::Uniform,
              has_dynamic_offset: false,
              min_binding_size: None,
            },
            count: None,
          }],
        });
    let clear_buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-webgl-clear-uniform"),
      size: 32,
      usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
      mapped_at_creation: false,
    });
    let mut engine = Self {
      version,
      width,
      height,
      attrs,
      canvas_id: 0,
      forgotten: Vec::new(),
      color_dirty: false,
      present_serial: 0,
      frame_shown: false,
      shown: None,
      device: gpu.device,
      gpu_queue: gpu.queue,
      pending: None,
      pending_draws: 0,
      unwaited_draws: 0,
      last_batch: None,
      color: None,
      color_view: None,
      depth: None,
      depth_view: None,
      clear_color: [0.0, 0.0, 0.0, 0.0],
      clear_depth: 1.0,
      clear_stencil: 0,
      color_mask: [true, true, true, true],
      depth_mask: true,
      viewport: [0, 0, width as i32, height as i32],
      scissor_box: [0, 0, width as i32, height as i32],
      scissor_test: false,
      pack_alignment: 4,
      pack_row_length: 0,
      pack_skip_pixels: 0,
      pack_skip_rows: 0,
      unpack_colorspace: 0x9244,
      pixel_view: None,
      unpack_color_space: ColorSpace::Srgb,
      drawing_buffer_color_space: ColorSpace::Srgb,
      tone_mapping_extended: false,
      error: NO_ERROR,
      clear_layout,
      clear_buffer,
      clear_shaders: HashMap::new(),
      clear_pipes: HashMap::new(),
      max_color_attachments: gpu.max_color_attachments,
      max_vertex_attribs: gpu.max_vertex_attribs,
      max_fragment_textures: gpu.max_fragment_textures,
      max_vertex_textures: gpu.max_vertex_textures,
      max_combined_textures: gpu.max_combined_textures,
      uniform_offset_alignment: gpu.uniform_offset_alignment,
      caps: Caps::initial(version, gpu.float32_filterable),
      depth_range: [0.0, 1.0],
      mipmap_hint: 0x1100,
      derivative_hint: 0x1100,
      polygon_factor: 0.0,
      polygon_units: 0.0,
      coverage_value: 1.0,
      coverage_invert: false,
      vendor: gpu.vendor,
      renderer: gpu.renderer,
      float32_filterable: gpu.float32_filterable,
      float32_blendable: gpu.float32_blendable,
      bc: gpu.bc,
      bc_sliced_3d: gpu.bc_sliced_3d,
      etc2: gpu.etc2,
      astc: gpu.astc,
      astc_sliced_3d: gpu.astc_sliced_3d,
      astc_hdr: gpu.astc_hdr,
      anisotropic: gpu.anisotropic,
      depth_stencil: gpu.depth_stencil,
      point_sprites: gpu.point_sprites,
      depth_upload_layout: None,
      depth_upload_pipes: HashMap::new(),
      depth_readback_layout: None,
      depth_readback_pipe: None,
      readback: None,
      draw: crate::draw::State::new(),
    };
    engine.allocate_targets(true);
    Ok(engine)
  }

  pub fn resize(&mut self, width: u32, height: u32) {
    let (width, height) = fit_drawing_size(&self.device, width, height);
    if self.width == width && self.height == height {
      return;
    }
    self.width = width;
    self.height = height;
    self.frame_shown = false;
    // A canvas resize reallocates the drawing buffer. The viewport and the
    // scissor box are context state and stay as the caller set them.
    self.allocate_targets(true);
    self.mark_default_color();
  }

  pub(crate) fn set_canvas_id(&mut self, id: u64) {
    self.canvas_id = id;
  }

  pub(crate) fn canvas_id(&self) -> u64 {
    self.canvas_id
  }

  pub(crate) fn take_forgotten(&mut self) -> Vec<(u8, u64)> {
    std::mem::take(&mut self.forgotten)
  }

  pub(crate) fn note_forgotten(&mut self, kind: u8, id: u64) {
    self.forgotten.push((kind, id));
  }

  /// The queue, after the recorded draws are submitted, so a write or a submit
  /// through it runs after them.
  pub(crate) fn queue(&mut self) -> wgpu::Queue {
    self.flush_draws();
    self.gpu_queue.clone()
  }

  /// The encoder that records draws until the next submit.
  pub(crate) fn pending_encoder(&mut self) -> &mut wgpu::CommandEncoder {
    let device = &self.device;
    self.pending.get_or_insert_with(|| {
      device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yuzuko-webgl-draws"),
      })
    })
  }

  /// The encoder for the next draw. Give it back with `record_draw`.
  pub(crate) fn take_encoder(&mut self) -> wgpu::CommandEncoder {
    match self.pending.take() {
      Some(encoder) => encoder,
      None => {
        self
          .device
          .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yuzuko-webgl-draws"),
          })
      }
    }
  }

  /// Keeps an encoder that recorded one more draw, and submits once a batch
  /// is full.
  pub(crate) fn record_draw(&mut self, encoder: wgpu::CommandEncoder) {
    self.pending = Some(encoder);
    self.pending_draws += 1;
    if self.pending_draws >= DRAW_BATCH {
      self.flush_draws();
    }
  }

  /// `flush`: submits the recorded draws without waiting for them. A loop
  /// that flushes every few draws still waits once per batch of them.
  pub(crate) fn submit_draws(&mut self) {
    let draws = self.unwaited_draws + self.pending_draws;
    if draws >= DRAW_BATCH {
      self.flush_draws();
      return;
    }
    let Some(encoder) = self.pending.take() else {
      return;
    };
    self.pending_draws = 0;
    self.unwaited_draws = draws;
    self.gpu_queue.submit([encoder.finish()]);
  }

  /// Submits the recorded draws. The CPU then waits for the batch before, so
  /// it records at most one batch ahead of the GPU. The wait stops after
  /// `DEVICE_WAIT`, the same cap as every other device poll.
  pub(crate) fn flush_draws(&mut self) {
    let Some(encoder) = self.pending.take() else {
      return;
    };
    self.pending_draws = 0;
    self.unwaited_draws = 0;
    let index = self.gpu_queue.submit([encoder.finish()]);
    if let Some(previous) = self.last_batch.replace(index) {
      let _ = self.device.poll(wgpu::PollType::Wait {
        submission_index: Some(previous),
        timeout: Some(crate::gpu::DEVICE_WAIT),
      });
    }
  }

  /// Clears the drawing buffer after the window presented it. The presented
  /// texture is kept as `shown` and the drawing buffer moves to the other one,
  /// so a later present before the next draw still shows that frame.
  pub(crate) fn discard_presented(&mut self) {
    // A present of the frame already shown leaves both textures alone.
    if self.frame_shown {
      return;
    }
    let Some(color) = self.color.take() else {
      return;
    };
    let next = match self.shown.take() {
      Some(spare) if spare.size() == color.size() => spare,
      _ => self.create_color_texture(),
    };
    self.color_view =
      Some(next.create_view(&wgpu::TextureViewDescriptor::default()));
    self.color = Some(next);
    self.shown = Some(color);
    self.frame_shown = true;
    self.clear_load(self.depth.is_some());
  }

  /// Clears color, and depth and stencil when the drawing buffer has them.
  ///
  /// This is the `preserveDrawingBuffer: false` discard of a canvas whose
  /// frame a worker copied. It does not mark the canvas dirty: the window
  /// already showed those texels.
  pub(crate) fn discard_drawing_buffer(&mut self) {
    if self.color.is_none() {
      return;
    }
    self.clear_load(self.depth.is_some());
  }

  /// Copies the default color texture. Does not record a GL error and does
  /// not read the bound read framebuffer.
  pub(crate) fn copy_default_color(&mut self) -> Option<Vec<u8>> {
    let texture = self.color.clone()?;
    self.read_whole_color(texture)
  }

  /// The device, queue, and texture [`Self::copy_default_color`] copies.
  pub(crate) fn default_color(
    &mut self,
  ) -> Option<(wgpu::Device, wgpu::Queue, wgpu::Texture)> {
    let texture = self.color.clone()?;
    Some((self.device.clone(), self.queue().clone(), texture))
  }

  /// The texture a present shows: the drawing buffer, or the frame already on
  /// screen when the drawing buffer was cleared after it.
  pub(crate) fn present_color(&self) -> Option<wgpu::Texture> {
    if self.frame_shown {
      self.shown.clone()
    } else {
      self.color.clone()
    }
  }

  /// Copies `present_color`, straight from the texture. Row 0 is the WebGL
  /// bottom.
  pub(crate) fn copy_present_color(&mut self) -> Option<Vec<u8>> {
    let texture = self.present_color()?;
    self.read_whole_color(texture)
  }

  fn read_whole_color(&mut self, texture: wgpu::Texture) -> Option<Vec<u8>> {
    let width = self.width;
    let height = self.height;
    if width == 0 || height == 0 {
      return None;
    }
    let tight = width as usize * 4;
    let stride = (tight as u32).div_ceil(256) * 256;
    let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-webgl-present-read"),
      size: stride as u64 * height as u64,
      usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
      mapped_at_creation: false,
    });
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-present-read"),
        });
    encoder.copy_texture_to_buffer(
      texture.as_image_copy(),
      wgpu::TexelCopyBufferInfo {
        buffer: &buffer,
        layout: wgpu::TexelCopyBufferLayout {
          offset: 0,
          bytes_per_row: Some(stride),
          rows_per_image: Some(height),
        },
      },
      texture.size(),
    );
    self.queue().submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
      let _ = sender.send(result);
    });
    if !gpu::wait_mapped(&self.device, &receiver) {
      return None;
    }
    let view = slice.get_mapped_range().ok()?;
    let mut pixels = vec![0u8; tight * height as usize];
    for row in 0..height as usize {
      let from = row * stride as usize;
      let to = row * tight;
      pixels[to..to + tight].copy_from_slice(&view[from..from + tight]);
    }
    drop(view);
    buffer.unmap();
    Some(pixels)
  }

  /// A worker frame, once, after the default color buffer changes.
  pub(crate) fn take_worker_copy(&mut self) -> Option<(u64, Vec<u8>)> {
    if !self.color_dirty {
      return None;
    }
    let bytes = self.copy_default_color()?;
    self.color_dirty = false;
    self.present_serial = self.present_serial.wrapping_add(1);
    Some((self.present_serial, bytes))
  }

  /// Discards after the owning window presented `generation`.
  pub(crate) fn discard_if_presented(&mut self, generation: u64) {
    if self.attrs.preserve_drawing_buffer
      || generation != self.present_serial
      || self.color_dirty
    {
      return;
    }
    self.discard_drawing_buffer();
  }

  fn mark_default_color(&mut self) {
    self.color_dirty = true;
    self.frame_shown = false;
    if self.canvas_id != 0 {
      yuzuko_window::note_canvas_draw(self.canvas_id);
    }
  }

  /// The default framebuffer's color was written.
  pub(crate) fn note_default_framebuffer(&mut self) {
    if self.canvas_id == 0 || self.draw.draw_fbo.is_some() {
      return;
    }
    self.mark_default_color();
  }

  pub fn drawing_size(&self) -> (u32, u32) {
    (self.width, self.height)
  }

  pub fn attrs(&self) -> Attrs {
    Attrs {
      antialias: false,
      ..self.attrs
    }
  }

  /// Enables one extension this engine can honor. Unknown names stay off.
  pub(crate) fn enable_extension(&mut self, name: &str) -> bool {
    match name {
      "ANGLE_instanced_arrays" => self.caps.instanced = true,
      "EXT_blend_minmax" => self.caps.blend_minmax = true,
      "EXT_frag_depth" => self.caps.frag_depth = true,
      "EXT_shader_texture_lod" => self.caps.shader_texture_lod = true,
      "OES_element_index_uint" => self.caps.element_index_uint = true,
      "OES_fbo_render_mipmap" => self.caps.fbo_render_mipmap = true,
      "OES_standard_derivatives" => self.caps.standard_derivatives = true,
      "OES_vertex_array_object" => self.caps.vertex_array = true,
      "WEBGL_debug_renderer_info" => self.caps.debug_renderer = true,
      "WEBGL_draw_buffers" => self.caps.draw_buffers = true,
      "WEBGL_lose_context" => {}
      "EXT_sRGB" => self.caps.srgb = true,
      "OES_texture_half_float" => self.caps.texture_half_float = true,
      "OES_texture_half_float_linear" => {
        self.caps.texture_half_float_linear = true
      }
      "EXT_color_buffer_half_float" => self.caps.color_buffer_half_float = true,
      "OES_texture_float" => {
        if !self.float32_filterable {
          return false;
        }
        self.caps.texture_float = true;
      }
      "OES_texture_float_linear" => {
        if !self.float32_filterable {
          return false;
        }
        self.caps.texture_float_linear = true;
      }
      "WEBGL_color_buffer_float" | "EXT_color_buffer_float" => {
        self.caps.color_buffer_float = true
      }
      "EXT_float_blend" => {
        if !self.float32_blendable {
          return false;
        }
        self.caps.float_blend = true;
      }
      "EXT_texture_compression_bptc" => {
        if !self.bc {
          return false;
        }
        self.caps.bptc = true;
      }
      "EXT_texture_compression_rgtc" => {
        if !self.bc {
          return false;
        }
        self.caps.rgtc = true;
      }
      "EXT_texture_filter_anisotropic" => {
        if !self.anisotropic {
          return false;
        }
        self.caps.anisotropic = true;
      }
      "KHR_parallel_shader_compile" => self.caps.parallel_compile = true,
      "WEBGL_compressed_texture_astc" => {
        if !self.astc {
          return false;
        }
        self.caps.astc = true;
      }
      "WEBGL_compressed_texture_etc" => {
        if !self.etc2 {
          return false;
        }
        self.caps.etc = true;
      }
      "WEBGL_compressed_texture_etc1" => {
        if !self.etc2 {
          return false;
        }
        self.caps.etc1 = true;
      }
      "WEBGL_compressed_texture_s3tc" => {
        if !self.bc {
          return false;
        }
        self.caps.s3tc = true;
      }
      "WEBGL_compressed_texture_s3tc_srgb" => {
        if !self.bc {
          return false;
        }
        self.caps.s3tc_srgb = true;
      }
      "WEBGL_debug_shaders" | "WEBGL_multi_draw" => {}
      "WEBGL_depth_texture" => self.caps.depth_texture = true,
      _ => return false,
    }
    true
  }

  pub fn depth_range(&mut self, near: f32, far: f32) {
    if near > far {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.depth_range = [near, far];
  }

  pub fn hint(&mut self, target: u32, mode: u32) {
    if !matches!(mode, 0x1100..=0x1102) {
      self.set_error(INVALID_ENUM);
      return;
    }
    if target == 0x8192 {
      self.mipmap_hint = mode;
      return;
    }
    if target == 0x8B8B && (self.version >= 2 || self.caps.standard_derivatives)
    {
      self.derivative_hint = mode;
      return;
    }
    self.set_error(INVALID_ENUM);
  }

  pub fn polygon_offset(&mut self, factor: f32, units: f32) {
    if !factor.is_finite() || !units.is_finite() {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.polygon_factor = factor;
    self.polygon_units = units;
  }

  pub fn sample_coverage(&mut self, value: f32, invert: bool) {
    self.coverage_value = if value.is_finite() {
      value.clamp(0.0, 1.0)
    } else {
      0.0
    };
    self.coverage_invert = invert;
  }

  /// `highp` is real because shaders compile as GLSL 450.
  pub fn precision_format(
    &mut self,
    shader_type: u32,
    precision_type: u32,
  ) -> Option<(i32, i32, i32)> {
    if !matches!(shader_type, 0x8B31 | 0x8B30)
      || !matches!(precision_type, 0x8DF0..=0x8DF5)
    {
      self.set_error(INVALID_ENUM);
      return None;
    }
    if matches!(precision_type, 0x8DF3..=0x8DF5) {
      Some((31, 30, 0))
    } else {
      Some((127, 127, 23))
    }
  }

  pub fn clear_color(&mut self, red: f32, green: f32, blue: f32, alpha: f32) {
    self.clear_color = [red, green, blue, alpha];
  }

  pub fn clear_depth(&mut self, depth: f32) {
    self.clear_depth = depth.clamp(0.0, 1.0);
  }

  pub fn clear_stencil(&mut self, stencil: i32) {
    self.clear_stencil = stencil as u32;
  }

  pub fn set_unpack_color_space(&mut self, space: ColorSpace) {
    self.unpack_color_space = space;
  }

  /// A change clears the default color buffer to transparent black. Depth
  /// and stencil stay. The same space is a no-op.
  pub fn set_drawing_buffer_color_space(&mut self, space: ColorSpace) {
    if self.drawing_buffer_color_space == space {
      return;
    }
    self.drawing_buffer_color_space = space;
    self.reset_drawing_color();
  }

  fn reset_drawing_color(&mut self) {
    let clear_color = self.clear_color;
    let color_mask = self.color_mask;
    let scissor_test = self.scissor_test;
    let draw_fbo = self.draw.draw_fbo.take();
    self.clear_color = [0.0, 0.0, 0.0, 0.0];
    self.color_mask = [true, true, true, true];
    self.scissor_test = false;
    self.clear(COLOR_BUFFER_BIT);
    self.clear_color = clear_color;
    self.color_mask = color_mask;
    self.scissor_test = scissor_test;
    self.draw.draw_fbo = draw_fbo;
  }

  pub fn color_mask(
    &mut self,
    red: bool,
    green: bool,
    blue: bool,
    alpha: bool,
  ) {
    self.color_mask = [red, green, blue, alpha];
  }

  pub fn scissor(&mut self, x: i32, y: i32, width: i32, height: i32) {
    if width < 0 || height < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.scissor_box = [x, y, width, height];
  }

  /// A negative edge is `INVALID_VALUE`. A larger edge is clamped to
  /// `MAX_VIEWPORT_DIMS` when it is specified.
  pub fn viewport(&mut self, x: i32, y: i32, width: i32, height: i32) {
    if width < 0 || height < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let max = self.limits_max_viewport() as i32;
    self.viewport = [x, y, width.min(max), height.min(max)];
  }

  pub fn enable(&mut self, cap: u32) {
    if cap == RASTERIZER_DISCARD {
      self.set_rasterizer_discard(true);
      return;
    }
    self.set_cap(cap, true);
  }

  pub fn disable(&mut self, cap: u32) {
    if cap == RASTERIZER_DISCARD {
      self.set_rasterizer_discard(false);
      return;
    }
    self.set_cap(cap, false);
  }

  /// WebGL 1 has no `RASTERIZER_DISCARD`. Other unknown caps stay ignored by
  /// `enable` and `disable`, and `isEnabled` still reports `INVALID_ENUM`.
  fn set_rasterizer_discard(&mut self, enabled: bool) {
    if self.version < 2 {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.draw.rasterizer_discard = enabled;
  }

  pub fn is_enabled(&mut self, cap: u32) -> bool {
    if cap == SCISSOR_TEST {
      return self.scissor_test;
    }
    if cap == RASTERIZER_DISCARD {
      if self.version < 2 {
        self.set_error(INVALID_ENUM);
        return false;
      }
      return self.draw.rasterizer_discard;
    }
    match self.draw.cap_enabled(cap) {
      Some(enabled) => enabled,
      None => {
        self.set_error(INVALID_ENUM);
        false
      }
    }
  }

  pub fn error(&mut self) -> u32 {
    let error = self.error;
    self.error = NO_ERROR;
    error
  }

  pub fn clear(&mut self, mask: u32) {
    const KNOWN: u32 = COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT | STENCIL_BUFFER_BIT;
    if mask & !KNOWN != 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let (fb_width, fb_height) = self.draw_target_size();
    if fb_width == 0 || fb_height == 0 {
      if self.draw.draw_fbo.is_some() {
        self.set_error(INVALID_FRAMEBUFFER_OPERATION);
      }
      return;
    }
    let Some((x, y, width, height)) = self.clip_rect(if self.scissor_test {
      self.scissor_box
    } else {
      [0, 0, fb_width as i32, fb_height as i32]
    }) else {
      return;
    };
    // A user framebuffer can clear every draw buffer. The default
    // framebuffer has one.
    let outputs = if self.draw.draw_fbo.is_some() { 4 } else { 1 };
    let Some(images) = self.pass_images(outputs) else {
      return;
    };
    let color_bit = mask & COLOR_BUFFER_BIT != 0;
    let depth_bit = mask & DEPTH_BUFFER_BIT != 0 && images.depth.is_some();
    let stencil_bit = mask & STENCIL_BUFFER_BIT != 0 && images.stencil;
    if !color_bit && !depth_bit && !stencil_bit {
      return;
    }
    // A missing color image ignores `COLOR_BUFFER_BIT`. Depth and stencil
    // still clear, and the fragment shader is not given a color target.
    let has_color = images.colors.iter().any(|color| color.is_some());
    if !has_color && !depth_bit && !stencil_bit {
      return;
    }
    // WebGL 2 §5.13.4: `clear` of an integer color buffer is
    // `INVALID_OPERATION`, and nothing is cleared.
    if color_bit
      && images
        .colors
        .iter()
        .flatten()
        .any(|color| integer_sample(color.format))
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let color = self.clear_color;
    let depth = self.clear_depth;
    let stencil = self.clear_stencil;
    let mut painted = false;
    if color_bit {
      for index in 0..images.colors.len() {
        if images.colors[index].is_none() {
          continue;
        }
        let first = !painted;
        self.paint_clear(
          &images,
          fb_width,
          fb_height,
          (x, y, width, height),
          ClearPaint {
            color,
            depth,
            stencil,
            color_bit: true,
            depth_write: first && depth_bit && self.depth_mask,
            stencil_mask: if first && stencil_bit { 0xff } else { 0 },
            pick: ColorPick::Slot(index),
            bits: None,
          },
        );
        painted = true;
      }
    }
    if !painted && (depth_bit || stencil_bit) {
      self.paint_clear(
        &images,
        fb_width,
        fb_height,
        (x, y, width, height),
        ClearPaint {
          color,
          depth,
          stencil,
          color_bit: false,
          depth_write: depth_bit && self.depth_mask,
          stencil_mask: if stencil_bit { 0xff } else { 0 },
          pick: ColorPick::First,
          bits: None,
        },
      );
    }
  }

  pub fn clear_buffer_fv(
    &mut self,
    buffer: u32,
    drawbuffer: i32,
    values: &[f32],
  ) {
    const COLOR: u32 = 0x1800;
    const DEPTH: u32 = 0x1801;
    let count = match buffer {
      COLOR => 4,
      DEPTH => 1,
      _ => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    if !self.clear_drawbuffer(buffer, drawbuffer) {
      return;
    }
    if values.len() < count
      || values[..count].iter().any(|value| !value.is_finite())
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    if buffer == COLOR {
      let color = [values[0], values[1], values[2], values[3]];
      self.run_clear_buffer(drawbuffer, BufferClear::Color(color));
    } else {
      self.run_clear_buffer(
        drawbuffer,
        BufferClear::Depth(values[0].clamp(0.0, 1.0)),
      );
    }
  }

  pub fn clear_buffer_iv(
    &mut self,
    buffer: u32,
    drawbuffer: i32,
    values: &[i32],
  ) {
    self.clear_buffer_integer(
      buffer,
      drawbuffer,
      (values.len(), true),
      |values| values[0] as u32,
      values,
      |value| *value as u32,
    );
  }

  pub fn clear_buffer_uiv(
    &mut self,
    buffer: u32,
    drawbuffer: i32,
    values: &[u32],
  ) {
    self.clear_buffer_integer(
      buffer,
      drawbuffer,
      (values.len(), false),
      |values| values[0],
      values,
      |value| *value,
    );
  }

  pub fn clear_buffer_fi(
    &mut self,
    buffer: u32,
    drawbuffer: i32,
    depth: f64,
    stencil: i32,
  ) {
    const DEPTH_STENCIL: u32 = 0x84F9;
    if buffer != DEPTH_STENCIL {
      self.set_error(INVALID_ENUM);
      return;
    }
    if !self.clear_drawbuffer(buffer, drawbuffer) {
      return;
    }
    if !depth.is_finite() {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.run_clear_buffer(
      drawbuffer,
      BufferClear::DepthStencil {
        depth: (depth as f32).clamp(0.0, 1.0),
        stencil: stencil as u32,
      },
    );
  }

  fn clear_buffer_integer<T>(
    &mut self,
    buffer: u32,
    drawbuffer: i32,
    (len, signed): (usize, bool),
    stencil: impl FnOnce(&[T]) -> u32,
    values: &[T],
    bits: impl Fn(&T) -> u32,
  ) {
    const COLOR: u32 = 0x1800;
    const STENCIL: u32 = 0x1802;
    if !matches!(buffer, COLOR | STENCIL) {
      self.set_error(INVALID_ENUM);
      return;
    }
    if !self.clear_drawbuffer(buffer, drawbuffer) {
      return;
    }
    if len < 1 {
      self.set_error(INVALID_VALUE);
      return;
    }
    if buffer == COLOR {
      if len < 4 {
        self.set_error(INVALID_VALUE);
        return;
      }
      let channels = [
        bits(&values[0]),
        bits(&values[1]),
        bits(&values[2]),
        bits(&values[3]),
      ];
      self.run_clear_buffer(
        drawbuffer,
        BufferClear::Integer {
          bits: channels,
          signed,
        },
      );
    } else {
      self.run_clear_buffer(drawbuffer, BufferClear::Stencil(stencil(values)));
    }
  }

  fn clear_drawbuffer(&mut self, buffer: u32, drawbuffer: i32) -> bool {
    const COLOR: u32 = 0x1800;
    let limit = if buffer == COLOR {
      self.max_color_attachments as i32
    } else {
      1
    };
    if drawbuffer < 0 || drawbuffer >= limit {
      self.set_error(INVALID_VALUE);
      false
    } else {
      true
    }
  }

  fn run_clear_buffer(&mut self, drawbuffer: i32, clear: BufferClear) {
    let color_buffer =
      matches!(clear, BufferClear::Color(_) | BufferClear::Integer { .. });
    if color_buffer && self.color_draw_buffer(drawbuffer as usize) == 0 {
      return;
    }
    let (fb_width, fb_height) = self.draw_target_size();
    if fb_width == 0 || fb_height == 0 {
      if self.draw.draw_fbo.is_some() {
        self.set_error(INVALID_FRAMEBUFFER_OPERATION);
      }
      return;
    }
    let Some(scissor) = self.clip_rect(if self.scissor_test {
      self.scissor_box
    } else {
      [0, 0, fb_width as i32, fb_height as i32]
    }) else {
      return;
    };
    let outputs = if color_buffer {
      drawbuffer as usize + 1
    } else {
      1
    };
    let Some(images) = self.pass_images(outputs) else {
      return;
    };
    let index = drawbuffer as usize;
    match clear {
      BufferClear::Color(color) => {
        let format = images
          .colors
          .get(index)
          .and_then(|item| item.as_ref())
          .map(|item| item.format);
        let Some(format) = format else {
          return;
        };
        if integer_sample(format) {
          self.set_error(INVALID_OPERATION);
          return;
        }
        self.paint_clear(
          &images,
          fb_width,
          fb_height,
          scissor,
          ClearPaint {
            color,
            depth: self.clear_depth,
            stencil: self.clear_stencil,
            color_bit: true,
            depth_write: false,
            stencil_mask: 0,
            pick: ColorPick::Slot(index),
            bits: None,
          },
        );
      }
      BufferClear::Integer { bits, signed } => {
        let format = images
          .colors
          .get(index)
          .and_then(|item| item.as_ref())
          .map(|item| item.format);
        let Some(format) = format else {
          return;
        };
        let matches = match format.sample_type(None, None) {
          Some(wgpu::TextureSampleType::Sint) => signed,
          Some(wgpu::TextureSampleType::Uint) => !signed,
          _ => false,
        };
        if !matches {
          self.set_error(INVALID_OPERATION);
          return;
        }
        self.paint_clear(
          &images,
          fb_width,
          fb_height,
          scissor,
          ClearPaint {
            color: [0.0; 4],
            depth: self.clear_depth,
            stencil: self.clear_stencil,
            color_bit: true,
            depth_write: false,
            stencil_mask: 0,
            pick: ColorPick::Slot(index),
            bits: Some(bits),
          },
        );
      }
      BufferClear::Depth(depth) => {
        if images.depth.is_none() {
          return;
        }
        self.paint_clear(
          &images,
          fb_width,
          fb_height,
          scissor,
          ClearPaint {
            color: self.clear_color,
            depth,
            stencil: self.clear_stencil,
            color_bit: false,
            depth_write: self.depth_mask,
            stencil_mask: 0,
            pick: ColorPick::First,
            bits: None,
          },
        );
      }
      BufferClear::Stencil(stencil) => {
        if !images.stencil {
          return;
        }
        self.paint_clear(
          &images,
          fb_width,
          fb_height,
          scissor,
          ClearPaint {
            color: self.clear_color,
            depth: self.clear_depth,
            stencil,
            color_bit: false,
            depth_write: false,
            stencil_mask: self.front_stencil_mask(),
            pick: ColorPick::First,
            bits: None,
          },
        );
      }
      BufferClear::DepthStencil { depth, stencil } => {
        if images.depth.is_none() && !images.stencil {
          return;
        }
        let depth_write = images.depth.is_some() && self.depth_mask;
        let stencil_mask = if images.stencil {
          self.front_stencil_mask()
        } else {
          0
        };
        self.paint_clear(
          &images,
          fb_width,
          fb_height,
          scissor,
          ClearPaint {
            color: self.clear_color,
            depth,
            stencil,
            color_bit: false,
            depth_write,
            stencil_mask,
            pick: ColorPick::First,
            bits: None,
          },
        );
      }
    }
  }

  fn front_stencil_mask(&self) -> u8 {
    (self.draw.stencil_front.write_mask & 0xff) as u8
  }

  fn paint_clear(
    &mut self,
    images: &crate::fbo::PassImages,
    fb_width: u32,
    fb_height: u32,
    scissor: (u32, u32, u32, u32),
    paint: ClearPaint,
  ) {
    let ClearPaint {
      color,
      depth,
      stencil,
      color_bit,
      depth_write,
      stencil_mask,
      pick,
      bits,
    } = paint;
    let (x, y, width, height) = scissor;
    let drawing_buffer = self.draw.draw_fbo.is_none();
    let selected = match pick {
      ColorPick::First => {
        images.colors.first().and_then(|color| color.as_ref())
      }
      ColorPick::Slot(index) => {
        images.colors.get(index).and_then(|color| color.as_ref())
      }
    };
    let has_color = match pick {
      ColorPick::First => images.colors.iter().any(|color| color.is_some()),
      ColorPick::Slot(_) => selected.is_some(),
    };
    let format = match pick {
      ColorPick::First => pass_color_format(images),
      ColorPick::Slot(_) => selected
        .map(|color| color.format)
        .unwrap_or(wgpu::TextureFormat::Rgba8Unorm),
    };
    // A drawing buffer with `alpha: false`, and an RGB attachment, have no
    // alpha plane. The clear stores 1 and writes that channel even when the
    // color mask turns alpha off.
    let attachment_alpha = selected.map(|color| color.alpha).unwrap_or(true);
    let color = if color_bit && !attachment_alpha {
      let mut color = color;
      color[3] = 1.0;
      color
    } else {
      color
    };
    let channels = selected.map_or(4, |color| color.channels);
    let mut mask = if color_bit {
      mask_bits(self.color_mask, attachment_alpha)
    } else {
      0
    };
    // A channel the format lacks is written as 0, or 1 for alpha.
    let color = if color_bit && channels < 4 {
      let mut color = color;
      for (channel, value) in
        color.iter_mut().enumerate().skip(usize::from(channels))
      {
        *value = if channel == 3 { 1.0 } else { 0.0 };
        mask |= 1 << channel;
      }
      color
    } else {
      color
    };
    let bits = bits.map(|mut bits| {
      for (channel, value) in
        bits.iter_mut().enumerate().skip(usize::from(channels))
      {
        *value = u32::from(channel == 3);
      }
      bits
    });
    let mut bytes = [0u8; 32];
    for (index, channel) in color.iter().enumerate() {
      bytes[index * 4..index * 4 + 4].copy_from_slice(&channel.to_le_bytes());
    }
    if let Some(mut bits) = bits {
      if !attachment_alpha {
        bits[3] = 1;
      }
      for (index, channel) in bits.iter().enumerate() {
        bytes[index * 4..index * 4 + 4].copy_from_slice(&channel.to_le_bytes());
      }
    }
    // The shader writes float, unsigned, or signed channels.
    let shader = match format.sample_type(None, None) {
      _ if !has_color => 0,
      Some(wgpu::TextureSampleType::Uint) => 2,
      Some(wgpu::TextureSampleType::Sint) => 3,
      _ => 1,
    };
    bytes[16..20].copy_from_slice(&depth.to_le_bytes());
    self.queue().write_buffer(&self.clear_buffer, 0, &bytes);
    let key = ClearKey {
      colors: shader,
      mask,
      depth_write,
      stencil_mask,
      has_depth: images.depth.is_some(),
      has_stencil: images.stencil,
      format: color_format_tag(format),
      depth_format: images.depth_format,
      samples: images.samples,
    };
    let depth_texture = images.depth_texture;
    let pipeline = self.clear_pipeline(key);
    let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("yuzuko-webgl-clear"),
      layout: &self.clear_layout,
      entries: &[wgpu::BindGroupEntry {
        binding: 0,
        resource: self.clear_buffer.as_entire_binding(),
      }],
    });
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-clear"),
        });
    {
      let attachment = selected.map(|color| wgpu::RenderPassColorAttachment {
        view: &color.view,
        depth_slice: color.depth_slice,
        resolve_target: None,
        ops: wgpu::Operations {
          load: wgpu::LoadOp::Load,
          store: wgpu::StoreOp::Store,
        },
      });
      let depth = depth_attachment(images.depth.as_ref(), true, images.stencil);
      let colored = [attachment];
      let color_attachments: &[Option<wgpu::RenderPassColorAttachment>] =
        if key.colors == 0 { &[] } else { &colored };
      let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-clear"),
        color_attachments,
        depth_stencil_attachment: depth,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
      pass.set_pipeline(&pipeline);
      pass.set_bind_group(0, &bind, &[]);
      pass.set_viewport(0.0, 0.0, fb_width as f32, fb_height as f32, 0.0, 1.0);
      pass.set_scissor_rect(x, y, width, height);
      if stencil_mask != 0 {
        pass.set_stencil_reference(stencil & 0xff);
      }
      pass.draw(0..3, 0..1);
    }
    self.queue().submit([encoder.finish()]);
    gpu::poll(&self.device);
    if color_bit && drawing_buffer {
      self.note_default_framebuffer();
    }
    if key.depth_write {
      self.note_depth_sampled_stale(depth_texture);
    }
  }

  #[cfg(test)]
  pub fn read_rgba(
    &mut self,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    format: u32,
    type_: u32,
  ) -> Result<Vec<u8>, ()> {
    let window = self.read_window(x, y, width, height, format, type_, None)?;
    let mut packed = vec![0; window.layout.span(height as u32)];
    let whole = [0, 0, width as u32, height as u32];
    for (to, from) in window.layout.rows(whole, window.pixel_bytes as usize) {
      packed[to..to + from.len()].copy_from_slice(&window.pixels[from]);
    }
    Ok(packed)
  }

  /// `false` recorded `INVALID_ENUM` for a value that is never a `readPixels`
  /// format or type. An unreadable combination of the others is a later
  /// `INVALID_OPERATION`.
  pub(crate) fn read_enums(&mut self, format: u32, type_: u32) -> bool {
    // ALPHA, RGB, RGBA, RED, RG, and the integer formats.
    let format_ok = matches!(
      format,
      0x1906
        | 0x1907
        | 0x1908
        | 0x1903
        | 0x8227
        | 0x8228
        | 0x8D94
        | 0x8D98
        | 0x8D99
    );
    // Every color type. The depth and stencil types are not among them.
    let type_ok = matches!(
      type_,
      0x1400
        ..=0x1406
          | 0x140B
          | 0x8D61
          | 0x8033
          | 0x8034
          | 0x8363
          | 0x8368
          | 0x8C3B
          | 0x8C3E
    );
    if !(format_ok && type_ok) {
      self.set_error(INVALID_ENUM);
    }
    format_ok && type_ok
  }

  /// The checks every `readPixels` makes. `Some(Some(signed))` reads an
  /// integer buffer, and `None` recorded an error.
  fn read_kind(
    &mut self,
    format: u32,
    type_: u32,
    width: i32,
    height: i32,
  ) -> Option<Option<bool>> {
    const RGBA_INTEGER: u32 = 0x8D99;
    const INT: u32 = 0x1404;
    const UNSIGNED_INT: u32 = 0x1405;
    if !self.read_enums(format, type_) {
      return None;
    }
    // `RGBA` with `UNSIGNED_BYTE` reads a normalized buffer, and
    // `RGBA_INTEGER` with `INT` or `UNSIGNED_INT` an integer buffer of that
    // signedness. OpenGL ES 3.0 §4.3.1.
    let integer = match (format, type_) {
      (RGBA, UNSIGNED_BYTE) => None,
      (RGBA_INTEGER, INT) if self.version >= 2 => Some(true),
      (RGBA_INTEGER, UNSIGNED_INT) if self.version >= 2 => Some(false),
      _ => {
        self.set_error(INVALID_OPERATION);
        return None;
      }
    };
    if self.version >= 2 && self.read_source() == 0 {
      self.set_error(INVALID_OPERATION);
      return None;
    }
    if width < 0 || height < 0 {
      self.set_error(INVALID_VALUE);
      return None;
    }
    // WebGL 2 §5.36: the skipped pixels and the rectangle fit in one row.
    let per_row = match self.pack_row_length {
      0 => width as u32,
      length => length,
    };
    if u64::from(self.pack_skip_pixels) + u64::from(width as u32)
      > u64::from(per_row)
    {
      self.set_error(INVALID_OPERATION);
      return None;
    }
    Some(integer)
  }

  /// The `PACK_*` layout of a request. `None` when it is past any buffer.
  fn pack_layout(
    &self,
    width: u32,
    height: u32,
    pixel_bytes: u32,
  ) -> Option<PackLayout> {
    PackLayout::new(
      width,
      height,
      pixel_bytes,
      self.pack_row_length,
      self.pack_skip_pixels,
      self.pack_skip_rows,
      self.pack_alignment,
    )
  }

  /// RGBA8 for `readPixels`, plus the texels that lie inside the
  /// framebuffer. Outside texels in `pixels` are 0. A copy still rejects a
  /// rectangle that is not entirely inside.
  #[allow(clippy::too_many_arguments)]
  pub(crate) fn read_window(
    &mut self,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    format: u32,
    type_: u32,
    byte_limit: Option<usize>,
  ) -> Result<ReadWindow, ()> {
    let Some(integer) = self.read_kind(format, type_, width, height) else {
      return Err(());
    };
    let pixel_bytes = if integer.is_some() { 16 } else { 4 };
    if width == 0 || height == 0 {
      // An empty rectangle still reads from an incomplete framebuffer.
      if !self.read_framebuffer_complete() {
        return Err(());
      }
      return Ok(ReadWindow {
        pixels: Vec::new(),
        layout: PackLayout {
          skip: 0,
          stride: 0,
          row: 0,
        },
        pixel_bytes,
        inside_x: 0,
        inside_y: 0,
        inside_width: 0,
        inside_height: 0,
      });
    }
    let read =
      self.read_color(x, y, width, height, true, integer, byte_limit)?;
    // `width` and `height` are non-negative here, and the read checked that
    // the layout fits.
    let Some(layout) =
      self.pack_layout(width as u32, height as u32, pixel_bytes)
    else {
      self.set_error(INVALID_OPERATION);
      return Err(());
    };
    Ok(ReadWindow {
      pixels: read.pixels,
      layout,
      pixel_bytes,
      inside_x: read.inside_x,
      inside_y: read.inside_y,
      inside_width: read.inside_width,
      inside_height: read.inside_height,
    })
  }

  /// Tight RGBA8 from the read framebuffer. Row 0 is the WebGL origin.
  /// Zero width or height is not handled here: `readPixels` returns before
  /// this, and a copy checks the framebuffer itself. A rectangle that is not
  /// entirely inside is `INVALID_OPERATION`.
  pub(crate) fn read_color_tight(
    &mut self,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
  ) -> Result<Vec<u8>, ()> {
    if self.version >= 2 && self.read_source() == 0 {
      self.set_error(INVALID_OPERATION);
      return Err(());
    }
    self
      .read_color(x, y, width, height, false, None, None)
      .map(|read| read.pixels)
  }

  /// `Some(signed)` when the read buffer is an integer image.
  pub(crate) fn read_integer(&mut self) -> Option<bool> {
    let images = self.read_images_quiet()?;
    let color = images.colors.first()?.as_ref()?;
    match color.format.sample_type(None, None)? {
      wgpu::TextureSampleType::Sint => Some(true),
      wgpu::TextureSampleType::Uint => Some(false),
      _ => None,
    }
  }

  /// `zero_outside` stores 0 for a texel past the framebuffer and does not
  /// record an error. Otherwise that rectangle is `INVALID_OPERATION`.
  #[allow(clippy::too_many_arguments)]
  fn read_color(
    &mut self,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    zero_outside: bool,
    integer: Option<bool>,
    byte_limit: Option<usize>,
  ) -> Result<TightRead, ()> {
    let ReadPlan { copy, place } = self.plan_color_read(
      x,
      y,
      width,
      height,
      zero_outside,
      integer,
      byte_limit,
    )?;
    let stored = match copy {
      Some(copy) => self.finish_copy(copy)?,
      None => Vec::new(),
    };
    Ok(place(stored))
  }

  /// Checks a read and submits its copy.
  #[allow(clippy::too_many_arguments)]
  fn plan_color_read(
    &mut self,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    zero_outside: bool,
    integer: Option<bool>,
    byte_limit: Option<usize>,
  ) -> Result<ReadPlan, ()> {
    let Some(images) = self.read_images() else {
      return Err(());
    };
    let Some(color) = images.colors.first().and_then(|color| color.as_ref())
    else {
      // WebGL 1 `#READING_FROM_MISSING_ATTACHMENT`: a complete framebuffer
      // with no color image is `INVALID_OPERATION`, not incomplete.
      self.set_error(INVALID_OPERATION);
      return Err(());
    };
    let readable = match (integer, color.format.sample_type(None, None)) {
      (None, _) => {
        matches!(
          color.format,
          wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
        ) || color.normalized_half
      }
      (Some(signed), Some(wgpu::TextureSampleType::Sint)) => signed,
      (Some(signed), Some(wgpu::TextureSampleType::Uint)) => !signed,
      _ => false,
    };
    if !readable {
      self.set_error(INVALID_OPERATION);
      return Err(());
    }
    // An integer read returns four 32-bit channels per pixel.
    let out_bytes = if integer.is_some() { 16 } else { 4 };
    let channels = usize::from(color.channels);
    let format = color.format;
    let normalized_half = color.normalized_half;
    let widen = move |stored: Vec<u8>| {
      let mut pixels = match integer {
        Some(signed) => widen_integer(&stored, format, signed),
        // A normalized image stored as binary16 reads as unsigned bytes.
        None if normalized_half => stored
          .as_chunks::<2>()
          .0
          .iter()
          .map(|half| {
            let value = half::f16::from_le_bytes(*half).to_f32();
            (value.clamp(0.0, 1.0) * 255.0).round() as u8
          })
          .collect(),
        None => stored,
      };
      // A channel the format lacks reads as 0, and a missing alpha as 1.
      if channels < 4 {
        let size = out_bytes / 4;
        let one: &[u8] = if size == 4 { &[1, 0, 0, 0] } else { &[255] };
        for pixel in pixels.chunks_exact_mut(out_bytes) {
          for channel in channels..4 {
            let at = channel * size;
            if channel == 3 {
              pixel[at..at + size].copy_from_slice(one);
            } else {
              pixel[at..at + size].fill(0);
            }
          }
        }
      }
      pixels
    };
    // A multisampled color buffer is resolved by `blitFramebuffer`.
    if color.texture.sample_count() > 1 {
      self.set_error(INVALID_OPERATION);
      return Err(());
    }
    let texture = color.texture.clone();
    let mip_level = color.mip_level;
    let layer = color.layer;
    let fb_w_u = images.width;
    let fb_h_u = images.height;
    let fb_w = i32::try_from(fb_w_u).unwrap_or(i32::MAX);
    let fb_h = i32::try_from(fb_h_u).unwrap_or(i32::MAX);
    let (Some(x1), Some(y1)) = (x.checked_add(width), y.checked_add(height))
    else {
      self.set_error(INVALID_VALUE);
      return Err(());
    };
    // Packed size is known before a pixel buffer exists. A product that does
    // not fit in a `Vec`, or that is larger than the caller's view, is
    // `INVALID_OPERATION`. Allocating that rectangle first aborts the process.
    if width > 0 && height > 0 {
      let row_bytes = u64::from(width as u32) * u64::from(out_bytes as u32);
      let needed = if zero_outside {
        self
          .pack_layout(width as u32, height as u32, out_bytes as u32)
          .map(|layout| layout.span(height as u32))
      } else {
        row_bytes
          .checked_mul(u64::from(height as u32))
          .and_then(fits_alloc)
      };
      let Some(needed) = needed else {
        self.set_error(INVALID_OPERATION);
        return Err(());
      };
      if byte_limit.is_some_and(|limit| needed > limit) {
        self.set_error(INVALID_OPERATION);
        return Err(());
      }
    }
    let source = ColorCopy {
      texture,
      mip_level,
      layer,
      fb_height: fb_h_u,
    };
    let covers = x >= 0 && y >= 0 && x1 <= fb_w && y1 <= fb_h;
    if covers {
      let copy = self.submit_color_copy(
        source,
        x as u32,
        y as u32,
        width as u32,
        height as u32,
      );
      return Ok(ReadPlan {
        copy: Some(copy),
        place: Box::new(move |stored| TightRead {
          pixels: widen(stored),
          inside_x: 0,
          inside_y: 0,
          inside_width: width as u32,
          inside_height: height as u32,
        }),
      });
    }
    if !zero_outside {
      self.set_error(INVALID_OPERATION);
      return Err(());
    }
    let ix0 = x.clamp(0, fb_w);
    let iy0 = y.clamp(0, fb_h);
    let ix1 = x1.clamp(0, fb_w);
    let iy1 = y1.clamp(0, fb_h);
    let Some(len) = tight_len(width, height, out_bytes) else {
      self.set_error(INVALID_OPERATION);
      return Err(());
    };
    if ix0 >= ix1 || iy0 >= iy1 {
      return Ok(ReadPlan {
        copy: None,
        place: Box::new(move |_| TightRead {
          pixels: vec![0u8; len],
          inside_x: 0,
          inside_y: 0,
          inside_width: 0,
          inside_height: 0,
        }),
      });
    }
    let copy = self.submit_color_copy(
      source,
      ix0 as u32,
      iy0 as u32,
      (ix1 - ix0) as u32,
      (iy1 - iy0) as u32,
    );
    let dst_x = (ix0 - x) as usize;
    let dst_y = (iy0 - y) as usize;
    let src_w = (ix1 - ix0) as usize;
    let src_h = (iy1 - iy0) as usize;
    let row = width as usize * out_bytes;
    let span = src_w * out_bytes;
    Ok(ReadPlan {
      copy: Some(copy),
      place: Box::new(move |stored| {
        let src = widen(stored);
        let mut pixels = vec![0u8; len];
        for row_i in 0..src_h {
          let from = row_i * span;
          let to = (dst_y + row_i) * row + dst_x * out_bytes;
          pixels[to..to + span].copy_from_slice(&src[from..from + span]);
        }
        TightRead {
          pixels,
          inside_x: dst_x as u32,
          inside_y: dst_y as u32,
          inside_width: src_w as u32,
          inside_height: src_h as u32,
        }
      }),
    })
  }

  /// `readPixels` into the pixel pack buffer at `offset`. The copy is
  /// submitted here, and the buffer is written by [`Self::settle_pack_reads`].
  #[allow(clippy::too_many_arguments)]
  pub(crate) fn read_pixels_to_buffer(
    &mut self,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    format: u32,
    type_: u32,
    offset: i64,
  ) {
    let Some(integer) = self.read_kind(format, type_, width, height) else {
      return;
    };
    let type_size = if integer.is_some() { 4 } else { 1 };
    if offset < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some((buffer, len)) = self.pack_target() else {
      return;
    };
    let offset = offset as u64;
    if !offset.is_multiple_of(type_size) || offset > len as u64 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let offset = offset as usize;
    if width == 0 || height == 0 {
      if !self.read_framebuffer_complete() {
        self.set_error(INVALID_FRAMEBUFFER_OPERATION);
      }
      return;
    }
    let pixel_bytes: u32 = if integer.is_some() { 16 } else { 4 };
    let limit = Some(len - offset);
    let Ok(plan) =
      self.plan_color_read(x, y, width, height, true, integer, limit)
    else {
      return;
    };
    let Some(layout) =
      self.pack_layout(width as u32, height as u32, pixel_bytes)
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    self.draw.pack_reads.push(PackRead {
      buffer,
      offset,
      plan,
      layout,
      pixel_bytes: pixel_bytes as usize,
    });
  }

  /// Writes every pending `readPixels` into its buffer. A caller that reads
  /// or changes buffer bytes does this first, and waits here for a copy the
  /// GPU has not finished.
  pub(crate) fn settle_pack_reads(&mut self) {
    for read in std::mem::take(&mut self.draw.pack_reads) {
      let stored = match read.plan.copy {
        Some(copy) => match self.finish_copy(copy) {
          Ok(stored) => stored,
          Err(()) => continue,
        },
        None => Vec::new(),
      };
      let tight = (read.plan.place)(stored);
      self.write_pack_read(
        read.buffer,
        read.offset,
        &tight,
        read.layout,
        read.pixel_bytes,
      );
    }
  }

  /// Tight RGBA8 of a rectangle that lies inside the color image.
  /// Row 0 of the result is the WebGL origin of that rectangle.
  fn copy_color_rect(
    &mut self,
    source: ColorCopy,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
  ) -> Result<Vec<u8>, ()> {
    let copy = self.submit_color_copy(source, x, y, width, height);
    self.finish_copy(copy)
  }

  /// Submits the copy of a rectangle that lies inside the color image.
  fn submit_color_copy(
    &mut self,
    source: ColorCopy,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
  ) -> PendingCopy {
    let texel =
      source.texture.format().block_copy_size(None).unwrap_or(4) as usize;
    let tight = width as usize * texel;
    let stride = (tight as u32).div_ceil(256) * 256;
    let needed = stride as u64 * height as u64;
    // A pending copy owns its buffer, and `finish_copy` keeps it for reuse.
    let buffer = match self.readback.take() {
      Some(buffer) if buffer.size() >= needed => buffer,
      _ => self.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("yuzuko-webgl-read"),
        size: needed,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
      }),
    };
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-read"),
        });
    let wgpu_y = if ROW0_IS_TOP {
      source.fb_height - (y + height)
    } else {
      y
    };
    encoder.copy_texture_to_buffer(
      wgpu::TexelCopyTextureInfo {
        texture: &source.texture,
        mip_level: source.mip_level,
        origin: wgpu::Origin3d {
          x,
          y: wgpu_y,
          z: source.layer,
        },
        aspect: wgpu::TextureAspect::All,
      },
      wgpu::TexelCopyBufferInfo {
        buffer: &buffer,
        layout: wgpu::TexelCopyBufferLayout {
          offset: 0,
          bytes_per_row: Some(stride),
          rows_per_image: Some(height),
        },
      },
      wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
      },
    );
    self.queue().submit([encoder.finish()]);
    let (sender, mapped) = std::sync::mpsc::channel();
    buffer
      .slice(..)
      .map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
      });
    PendingCopy {
      buffer,
      mapped,
      tight,
      stride: stride as usize,
      height: height as usize,
      opaque: !self.attrs.alpha && self.draw.read_fbo.is_none() && texel == 4,
    }
  }

  fn finish_copy(&mut self, copy: PendingCopy) -> Result<Vec<u8>, ()> {
    let PendingCopy {
      buffer,
      mapped,
      tight,
      stride,
      height,
      opaque,
    } = copy;
    // A copy the GPU already finished is read without a wait.
    let _ = self.device.poll(wgpu::PollType::Poll);
    let ready = match mapped.try_recv() {
      Ok(result) => result.is_ok(),
      Err(_) => gpu::wait_mapped(&self.device, &mapped),
    };
    if !ready {
      self.set_error(INVALID_OPERATION);
      return Err(());
    }
    let slice = buffer.slice(..);
    let mut pixels = {
      let view = match slice.get_mapped_range() {
        Ok(view) => view,
        Err(_) => {
          buffer.unmap();
          self.set_error(INVALID_OPERATION);
          return Err(());
        }
      };
      let mut pixels = vec![0u8; tight * height];
      for row in 0..height {
        let src_row = if ROW0_IS_TOP { height - 1 - row } else { row };
        let from = src_row * stride;
        let to = row * tight;
        pixels[to..to + tight].copy_from_slice(&view[from..from + tight]);
      }
      pixels
    };
    buffer.unmap();
    self.readback = Some(buffer);
    if opaque {
      for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
      }
    }
    Ok(pixels)
  }

  /// Tight RGBA8 of a texture rectangle. Row 0 is the WebGL origin.
  pub(crate) fn read_texture_rgba(
    &mut self,
    source: ColorCopy,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
  ) -> Result<Vec<u8>, ()> {
    self.copy_color_rect(source, x, y, width, height)
  }

  fn create_color_texture(&self) -> wgpu::Texture {
    self.device.create_texture(&wgpu::TextureDescriptor {
      label: Some("yuzuko-webgl-color"),
      size: wgpu::Extent3d {
        width: self.width,
        height: self.height,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: wgpu::TextureFormat::Rgba8Unorm,
      usage: wgpu::TextureUsages::RENDER_ATTACHMENT
        | wgpu::TextureUsages::COPY_SRC
        | wgpu::TextureUsages::COPY_DST
        | wgpu::TextureUsages::TEXTURE_BINDING,
      view_formats: &[],
    })
  }

  fn allocate_targets(&mut self, reset: bool) {
    self.color = None;
    self.color_view = None;
    self.shown = None;
    self.frame_shown = false;
    self.depth = None;
    self.depth_view = None;
    if self.width == 0 || self.height == 0 {
      return;
    }
    let color = self.create_color_texture();
    let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_format = if self.attrs.stencil {
      wgpu::TextureFormat::Depth24PlusStencil8
    } else if self.attrs.depth {
      wgpu::TextureFormat::Depth24Plus
    } else {
      self.color = Some(color);
      self.color_view = Some(color_view);
      if reset {
        self.clear_load(false);
      }
      return;
    };
    let depth = self.device.create_texture(&wgpu::TextureDescriptor {
      label: Some("yuzuko-webgl-depth"),
      size: color.size(),
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: depth_format,
      usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
      view_formats: &[],
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    self.color = Some(color);
    self.color_view = Some(color_view);
    self.depth = Some(depth);
    self.depth_view = Some(depth_view);
    if reset {
      self.clear_load(true);
    }
  }

  fn clear_load(&mut self, depth: bool) {
    let alpha = if self.attrs.alpha { 0.0 } else { 1.0 };
    let stencil = self.has_stencil();
    let Some(color_view) = self.color_view.as_ref() else {
      return;
    };
    let depth_att = if depth {
      depth_attachment(self.depth_view.as_ref(), false, stencil)
    } else {
      None
    };
    if depth && depth_att.is_none() {
      return;
    }
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-init"),
        });
    {
      let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-init"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
          view: color_view,
          depth_slice: None,
          resolve_target: None,
          ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color {
              r: 0.0,
              g: 0.0,
              b: 0.0,
              a: alpha,
            }),
            store: wgpu::StoreOp::Store,
          },
        })],
        depth_stencil_attachment: depth_att,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
    }
    self.queue().submit([encoder.finish()]);
    gpu::poll(&self.device);
  }

  fn clear_pipeline(&mut self, key: ClearKey) -> wgpu::RenderPipeline {
    if let Some(pipeline) = self.clear_pipes.get(&key) {
      return pipeline.clone();
    }
    let shader = self.clear_shader(key.colors);
    let layout =
      self
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
          label: Some("yuzuko-webgl-clear"),
          bind_group_layouts: &[Some(&self.clear_layout)],
          immediate_size: 0,
        });
    let targets = if key.colors == 0 {
      Vec::new()
    } else {
      vec![Some(wgpu::ColorTargetState {
        format: color_format_from_tag(key.format),
        blend: None,
        write_mask: color_writes(key.mask),
      })]
    };
    let depth_stencil = key.has_depth.then(|| wgpu::DepthStencilState {
      format: depth_format_from_tag(key.depth_format),
      depth_write_enabled: Some(key.depth_write),
      depth_compare: Some(wgpu::CompareFunction::Always),
      // A depth-only format rejects an enabled stencil state.
      stencil: if key.has_stencil {
        stencil_state(key.stencil_mask)
      } else {
        wgpu::StencilState::default()
      },
      bias: wgpu::DepthBiasState::default(),
    });
    let pipeline =
      self
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
          label: Some("yuzuko-webgl-clear"),
          layout: Some(&layout),
          vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
          },
          primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
          },
          depth_stencil,
          multisample: wgpu::MultisampleState {
            count: key.samples.max(1),
            mask: !0,
            alpha_to_coverage_enabled: false,
          },
          fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
          }),
          multiview_mask: None,
          cache: None,
        });
    self.clear_pipes.insert(key, pipeline.clone());
    pipeline
  }

  fn clear_shader(&mut self, colors: u8) -> wgpu::ShaderModule {
    if let Some(shader) = self.clear_shaders.get(&colors) {
      return shader.clone();
    }
    let source = match colors {
      0 => CLEAR_DEPTH_WGSL.to_string(),
      2 => CLEAR_WGSL
        .replace("color: vec4<f32>", "color: vec4<u32>")
        .replace("-> @location(0) vec4<f32>", "-> @location(0) vec4<u32>"),
      3 => CLEAR_WGSL
        .replace("color: vec4<f32>", "color: vec4<u32>")
        .replace("-> @location(0) vec4<f32>", "-> @location(0) vec4<i32>")
        .replace(
          "return clear.color;",
          "return bitcast<vec4<i32>>(clear.color);",
        ),
      _ => CLEAR_WGSL.to_string(),
    };
    let shader =
      self
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
          label: Some("yuzuko-webgl-clear"),
          source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    self.clear_shaders.insert(colors, shader.clone());
    shader
  }

  fn has_stencil(&self) -> bool {
    self.attrs.stencil && self.depth_view.is_some()
  }

  pub(crate) fn clip_rect(
    &self,
    rect: [i32; 4],
  ) -> Option<(u32, u32, u32, u32)> {
    let [x, y, width, height] = rect;
    let (fb_width, fb_height) = self.draw_target_size();
    if width <= 0 || height <= 0 || fb_width == 0 || fb_height == 0 {
      return None;
    }
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x.saturating_add(width)).min(fb_width as i32);
    let y1 = (y.saturating_add(height)).min(fb_height as i32);
    if x1 <= x0 || y1 <= y0 {
      return None;
    }
    let wgpu_y = if ROW0_IS_TOP {
      fb_height as i32 - y1
    } else {
      y0
    };
    Some((x0 as u32, wgpu_y as u32, (x1 - x0) as u32, (y1 - y0) as u32))
  }

  fn set_cap(&mut self, cap: u32, enabled: bool) {
    if cap == SCISSOR_TEST {
      self.scissor_test = enabled;
      return;
    }
    if !self.draw.set_cap(cap, enabled) {
      self.set_error(INVALID_ENUM);
    }
  }

  pub(crate) fn set_error(&mut self, error: u32) {
    if self.error == NO_ERROR {
      self.error = error;
    }
  }

  fn limits_max_viewport(&self) -> u32 {
    4096
  }
}

/// The drawing buffer stays inside the device limit and inside the 4096 this
/// runtime advertises. A larger canvas keeps its context and reports the
/// allocated size from `drawingBufferWidth` and `drawingBufferHeight`.
/// A canvas edge of 0 is allocated as 1.
fn fit_drawing_size(
  device: &wgpu::Device,
  width: u32,
  height: u32,
) -> (u32, u32) {
  let limit = device.limits().max_texture_dimension_2d.clamp(1, 4096);
  (width.max(1).min(limit), height.max(1).min(limit))
}

fn clone_gpu(gpu: &Gpu) -> ClonedGpu {
  ClonedGpu {
    device: gpu.device.clone(),
    queue: gpu.queue.clone(),
    max_color_attachments: gpu.max_color_attachments,
    max_vertex_attribs: gpu.max_vertex_attribs,
    max_fragment_textures: gpu.max_fragment_textures,
    max_vertex_textures: gpu.max_vertex_textures,
    max_combined_textures: gpu.max_combined_textures,
    uniform_offset_alignment: gpu.uniform_offset_alignment,
    vendor: gpu.vendor.clone(),
    renderer: gpu.renderer.clone(),
    float32_filterable: gpu.float32_filterable,
    float32_blendable: gpu.float32_blendable,
    bc: gpu.bc,
    bc_sliced_3d: gpu.bc_sliced_3d,
    etc2: gpu.etc2,
    astc: gpu.astc,
    astc_sliced_3d: gpu.astc_sliced_3d,
    astc_hdr: gpu.astc_hdr,
    anisotropic: gpu.anisotropic,
    depth_stencil: gpu.depth_stencil,
    point_sprites: gpu.point_sprites,
  }
}

struct ClonedGpu {
  device: wgpu::Device,
  queue: wgpu::Queue,
  max_color_attachments: u32,
  max_vertex_attribs: u32,
  max_fragment_textures: u32,
  max_vertex_textures: u32,
  max_combined_textures: u32,
  uniform_offset_alignment: u32,
  vendor: String,
  renderer: String,
  float32_filterable: bool,
  float32_blendable: bool,
  bc: bool,
  bc_sliced_3d: bool,
  etc2: bool,
  astc: bool,
  astc_sliced_3d: bool,
  astc_hdr: bool,
  anisotropic: bool,
  depth_stencil: bool,
  point_sprites: bool,
}

pub(crate) fn pass_color_format(
  images: &crate::fbo::PassImages,
) -> wgpu::TextureFormat {
  images
    .colors
    .iter()
    .flatten()
    .map(|color| color.format)
    .next()
    .unwrap_or(wgpu::TextureFormat::Rgba8Unorm)
}

pub(crate) fn color_format_tag(format: wgpu::TextureFormat) -> u8 {
  match format {
    wgpu::TextureFormat::Rgba8UnormSrgb => 1,
    wgpu::TextureFormat::Rgba16Float => 2,
    wgpu::TextureFormat::Rgba32Float => 3,
    wgpu::TextureFormat::Rgba8Uint => 4,
    wgpu::TextureFormat::Rgba8Sint => 5,
    wgpu::TextureFormat::Rgba16Uint => 6,
    wgpu::TextureFormat::Rgba16Sint => 7,
    wgpu::TextureFormat::Rgba32Uint => 8,
    wgpu::TextureFormat::Rgba32Sint => 9,
    _ => 0,
  }
}

pub(crate) fn color_format_from_tag(tag: u8) -> wgpu::TextureFormat {
  match tag {
    1 => wgpu::TextureFormat::Rgba8UnormSrgb,
    2 => wgpu::TextureFormat::Rgba16Float,
    3 => wgpu::TextureFormat::Rgba32Float,
    4 => wgpu::TextureFormat::Rgba8Uint,
    5 => wgpu::TextureFormat::Rgba8Sint,
    6 => wgpu::TextureFormat::Rgba16Uint,
    7 => wgpu::TextureFormat::Rgba16Sint,
    8 => wgpu::TextureFormat::Rgba32Uint,
    9 => wgpu::TextureFormat::Rgba32Sint,
    _ => wgpu::TextureFormat::Rgba8Unorm,
  }
}

pub(crate) fn depth_format_tag(format: wgpu::TextureFormat) -> u8 {
  match format {
    wgpu::TextureFormat::Depth24PlusStencil8 => 1,
    wgpu::TextureFormat::Depth32Float => 2,
    wgpu::TextureFormat::Depth32FloatStencil8 => 3,
    _ => 0,
  }
}

pub(crate) fn depth_format_from_tag(tag: u8) -> wgpu::TextureFormat {
  match tag {
    1 => wgpu::TextureFormat::Depth24PlusStencil8,
    2 => wgpu::TextureFormat::Depth32Float,
    3 => wgpu::TextureFormat::Depth32FloatStencil8,
    _ => wgpu::TextureFormat::Depth24Plus,
  }
}

fn depth_attachment(
  view: Option<&wgpu::TextureView>,
  load: bool,
  stencil: bool,
) -> Option<wgpu::RenderPassDepthStencilAttachment<'_>> {
  view.map(|view| wgpu::RenderPassDepthStencilAttachment {
    view,
    depth_ops: Some(wgpu::Operations {
      load: if load {
        wgpu::LoadOp::Load
      } else {
        wgpu::LoadOp::Clear(1.0)
      },
      store: wgpu::StoreOp::Store,
    }),
    stencil_ops: stencil.then_some(wgpu::Operations {
      load: if load {
        wgpu::LoadOp::Load
      } else {
        wgpu::LoadOp::Clear(0)
      },
      store: wgpu::StoreOp::Store,
    }),
  })
}

pub(crate) fn mask_bits(mask: [bool; 4], alpha: bool) -> u8 {
  let mut bits = 0u8;
  if mask[0] {
    bits |= 1;
  }
  if mask[1] {
    bits |= 2;
  }
  if mask[2] {
    bits |= 4;
  }
  if mask[3] || !alpha {
    bits |= 8;
  }
  bits
}

pub(crate) fn color_writes(mask: u8) -> wgpu::ColorWrites {
  let mut writes = wgpu::ColorWrites::empty();
  if mask & 1 != 0 {
    writes |= wgpu::ColorWrites::RED;
  }
  if mask & 2 != 0 {
    writes |= wgpu::ColorWrites::GREEN;
  }
  if mask & 4 != 0 {
    writes |= wgpu::ColorWrites::BLUE;
  }
  if mask & 8 != 0 {
    writes |= wgpu::ColorWrites::ALPHA;
  }
  writes
}

fn stencil_state(mask: u8) -> wgpu::StencilState {
  let face = if mask == 0 {
    wgpu::StencilFaceState {
      compare: wgpu::CompareFunction::Always,
      fail_op: wgpu::StencilOperation::Keep,
      depth_fail_op: wgpu::StencilOperation::Keep,
      pass_op: wgpu::StencilOperation::Keep,
    }
  } else {
    wgpu::StencilFaceState {
      compare: wgpu::CompareFunction::Always,
      fail_op: wgpu::StencilOperation::Replace,
      depth_fail_op: wgpu::StencilOperation::Replace,
      pass_op: wgpu::StencilOperation::Replace,
    }
  };
  wgpu::StencilState {
    front: face,
    back: face,
    read_mask: 0xff,
    write_mask: u32::from(mask),
  }
}

pub(crate) fn integer_sample(format: wgpu::TextureFormat) -> bool {
  matches!(
    format.sample_type(None, None),
    Some(wgpu::TextureSampleType::Uint | wgpu::TextureSampleType::Sint)
  )
}

enum BufferClear {
  Color([f32; 4]),
  Integer { bits: [u32; 4], signed: bool },
  Depth(f32),
  Stencil(u32),
  DepthStencil { depth: f32, stencil: u32 },
}

/// Four-channel integer texels of `format`, sign- or zero-extended to four
/// 32-bit channels each.
fn widen_integer(
  stored: &[u8],
  format: wgpu::TextureFormat,
  signed: bool,
) -> Vec<u8> {
  let size = format.block_copy_size(None).unwrap_or(4) as usize / 4;
  let mut out = Vec::with_capacity(stored.len() / size.max(1) * 4);
  for channel in stored.chunks_exact(size.max(1)) {
    let value: u32 = match (size, signed) {
      (1, false) => u32::from(channel[0]),
      (1, true) => i32::from(channel[0] as i8) as u32,
      (2, false) => u32::from(u16::from_le_bytes([channel[0], channel[1]])),
      (2, true) => {
        i32::from(i16::from_le_bytes([channel[0], channel[1]])) as u32
      }
      _ => u32::from_le_bytes([channel[0], channel[1], channel[2], channel[3]]),
    };
    out.extend_from_slice(&value.to_le_bytes());
  }
  out
}

fn align_up_u64(value: u64, alignment: u64) -> Option<u64> {
  if alignment <= 1 {
    return Some(value);
  }
  let remainder = value % alignment;
  if remainder == 0 {
    Some(value)
  } else {
    value.checked_add(alignment - remainder)
  }
}

fn fits_alloc(bytes: u64) -> Option<usize> {
  let len = usize::try_from(bytes).ok()?;
  isize::try_from(len).ok()?;
  Some(len)
}

fn tight_len(width: i32, height: i32, out_bytes: usize) -> Option<usize> {
  if width <= 0 || height <= 0 {
    return Some(0);
  }
  u64::from(width as u32)
    .checked_mul(u64::from(height as u32))?
    .checked_mul(u64::try_from(out_bytes).ok()?)
    .and_then(fits_alloc)
}

const SCISSOR_TEST: u32 = 0x0C11;
const RASTERIZER_DISCARD: u32 = 0x8C89;

/// No color target. The vertex `z` is the clear depth, so scissor still applies.
const CLEAR_DEPTH_WGSL: &str = r#"
struct Clear {
  color: vec4<f32>,
  depth: f32,
}
@group(0) @binding(0) var<uniform> clear: Clear;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  return vec4<f32>(positions[index], clear.depth, 1.0);
}

@fragment
fn fs() {}
"#;

const CLEAR_WGSL: &str = r#"
struct Clear {
  color: vec4<f32>,
  depth: f32,
}
@group(0) @binding(0) var<uniform> clear: Clear;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  return vec4<f32>(positions[index], clear.depth, 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
  return clear.color;
}
"#;

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn clear_color_is_exact() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixels = engine
      .read_rgba(0, 0, 4, 4, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(pixels.len(), 64);
    assert!(
      pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [255, 0, 0, 255])
    );
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let again = engine
      .read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(again, vec![0, 0, 255, 255]);
  }

  #[test]
  fn none_draw_buffer_still_reads_the_canvas() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.caps.draw_buffers = true;
    engine.clear_color(1.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), 0);
    let yellow = engine
      .read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(yellow, vec![255, 255, 0, 255]);
    engine.draw_buffers(&[0]);
    assert_eq!(engine.error(), 0);
    engine.clear_color(1.0, 0.0, 1.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), 0);
    let kept = engine
      .read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(kept, vec![255, 255, 0, 255]);
    assert_eq!(engine.error(), 0);
  }

  #[test]
  fn a_wide_drawing_buffer_allocates() {
    let mut engine = Engine::create(2, 2560, 4, Attrs::default()).expect("gpu");
    let limit = engine.device.limits().max_texture_dimension_2d.min(4096);
    let (width, height) = engine.drawing_size();
    assert_eq!(width, 2560.min(limit), "allocated {width}");
    assert_eq!(height, 4.min(limit));
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixel = engine
      .read_rgba(width as i32 - 1, 0, 1, 1, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(pixel, vec![0, 255, 0, 255]);
    engine.resize(8192, 4);
    assert_eq!(engine.drawing_size().0, limit);
    assert_eq!(engine.error(), NO_ERROR);
  }

  #[test]
  fn resize_keeps_the_viewport() {
    let mut engine = Engine::create(1, 16, 32, Attrs::default()).expect("gpu");
    assert_eq!(engine.viewport, [0, 0, 16, 32]);
    engine.viewport(1, 2, 3, 4);
    engine.scissor(5, 6, 7, 8);
    engine.resize(32, 16);
    assert_eq!(engine.drawing_size(), (32, 16));
    assert_eq!(engine.viewport, [1, 2, 3, 4]);
    assert_eq!(engine.scissor_box, [5, 6, 7, 8]);
    assert_eq!(engine.error(), NO_ERROR);
  }

  #[test]
  fn viewport_clamps_to_the_advertised_maximum() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    engine.viewport(0, 0, 32767, 32767);
    assert_eq!(engine.error(), NO_ERROR);
    assert_eq!(engine.viewport, [0, 0, 4096, 4096]);
    engine.viewport(1, -2, -1, 4);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert_eq!(engine.viewport, [0, 0, 4096, 4096]);
    engine.viewport(3, 4, 0, 0);
    assert_eq!(engine.error(), NO_ERROR);
    assert_eq!(engine.viewport, [3, 4, 0, 0]);
  }

  #[test]
  fn scissor_clears_the_gl_bottom_rows() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.scissor(0, 0, 4, 2);
    engine.enable(0x0C11);
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixels = engine
      .read_rgba(0, 0, 4, 4, RGBA, UNSIGNED_BYTE)
      .expect("read");
    let bottom = &pixels[..32];
    let top = &pixels[32..];
    assert!(
      bottom
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [0, 0, 255, 255])
    );
    assert!(
      top
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [255, 0, 0, 255])
    );
  }

  fn f32_bytes(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in values {
      bytes.extend(value.to_le_bytes());
    }
    bytes
  }

  #[test]
  fn draw_arrays_red_is_exact() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let vertex = engine.create_shader(0x8B31);
    engine.shader_source(
      vertex,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    );
    engine.compile_shader(vertex);
    assert!(
      engine.shader_compiled(vertex),
      "{}",
      engine.shader_log(vertex)
    );
    let fragment = engine.create_shader(0x8B30);
    engine.shader_source(
      fragment,
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
    );
    engine.compile_shader(fragment);
    assert!(
      engine.shader_compiled(fragment),
      "{}",
      engine.shader_log(fragment)
    );
    let program = engine.create_program();
    engine.attach_shader(program, vertex);
    engine.attach_shader(program, fragment);
    engine.link_program(program);
    assert!(
      engine.program_linked(program),
      "{}",
      engine.program_log(program)
    );
    engine.use_program(program);
    let location = engine.attrib_location(program, "a_pos");
    assert_eq!(location, 0);
    engine.vertex_attrib_pointer(location as u32, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(location as u32);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), 0, "draw error");
    let pixels = engine
      .read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert!(
      pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [255, 0, 0, 255]),
      "{pixels:?}"
    );
  }

  #[test]
  fn draw_arrays_rejects_a_huge_count_before_allocating() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    engine.draw_arrays(0xFFFF, 0, 0x7fffffff);
    assert_eq!(engine.error(), INVALID_ENUM);
    engine.draw_arrays(4, 0, 0x7fffffff);
    assert_eq!(engine.error(), INVALID_OPERATION);
    engine.draw_arrays(4, -1, 3);
    assert_eq!(engine.error(), INVALID_VALUE);

    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let vertex = engine.create_shader(0x8B31);
    engine.shader_source(
      vertex,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
    );
    engine.compile_shader(vertex);
    let fragment = engine.create_shader(0x8B30);
    engine.shader_source(
      fragment,
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
    );
    engine.compile_shader(fragment);
    let program = engine.create_program();
    engine.attach_shader(program, vertex);
    engine.attach_shader(program, fragment);
    engine.link_program(program);
    assert!(
      engine.program_linked(program),
      "{}",
      engine.program_log(program)
    );
    engine.use_program(program);
    engine.vertex_attrib_pointer(0, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(0);
    engine.draw_arrays(4, 0, 0x7fffffff);
    assert_eq!(engine.error(), 0x0505);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), 0, "a small draw still runs");
  }

  #[test]
  fn zero_drawing_buffer_draws_without_a_framebuffer_error() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), NO_ERROR);
    let created = Engine::create(1, 0, 0, Attrs::default()).expect("gpu");
    assert_eq!(created.drawing_size(), (1, 1));
    assert_eq!(created.viewport, [0, 0, 1, 1]);
    engine.resize(0, 4);
    assert_eq!(engine.drawing_size(), (1, 4));
    engine.resize(0, 0);
    assert_eq!(engine.drawing_size(), (1, 1));
    engine.viewport(0, 0, 1, 1);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), NO_ERROR);
    let pixel = engine
      .read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(pixel, vec![255, 0, 0, 255]);
    engine.viewport(0, 0, 0, 0);
    engine.clear(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), NO_ERROR);

    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, renderbuffer);
    engine.renderbuffer_storage(0x8D41, 0x8056, 0, 0);
    assert_eq!(engine.error(), NO_ERROR);
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, renderbuffer);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD6);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), INVALID_FRAMEBUFFER_OPERATION);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), INVALID_FRAMEBUFFER_OPERATION);

    engine.bind_framebuffer(0x8D40, 0);
    engine.resize(2, 2);
    engine.viewport(0, 0, 2, 2);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), NO_ERROR);
    let pixels = engine
      .read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert!(
      pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [255, 0, 0, 255]),
      "{pixels:?}"
    );
  }

  fn link_pair(engine: &mut Engine, vertex: &str, fragment: &str) -> u64 {
    let vs = engine.create_shader(0x8B31);
    engine.shader_source(vs, vertex);
    engine.compile_shader(vs);
    assert!(engine.shader_compiled(vs), "{}", engine.shader_log(vs));
    let fs = engine.create_shader(0x8B30);
    engine.shader_source(fs, fragment);
    engine.compile_shader(fs);
    assert!(engine.shader_compiled(fs), "{}", engine.shader_log(fs));
    let program = engine.create_program();
    engine.attach_shader(program, vs);
    engine.attach_shader(program, fs);
    engine.link_program(program);
    assert!(
      engine.program_linked(program),
      "{}",
      engine.program_log(program)
    );
    engine.use_program(program);
    program
  }

  #[test]
  fn uniform_changes_the_next_draw() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nuniform vec4 u_color;\nvoid main(){ gl_FragColor = u_color; }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    let color = engine.uniform_location(program, "u_color");
    assert_ne!(color, 0);
    engine.uniform_f(color, 4, &[1.0, 0.0, 0.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    let red = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(red, vec![255, 0, 0, 255], "err {}", engine.error());
    engine.uniform_f(color, 4, &[0.0, 0.0, 1.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    let blue = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(blue, vec![0, 0, 255, 255]);
  }

  #[test]
  fn mat2_uniform_colors_the_fragment() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nuniform mat2 uRotation;\nvoid main(){ vec2 column = uRotation * vec2(0.0, 1.0); gl_FragColor = vec4(column.x, column.y, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    let count = engine.program_parameter(program, 0x8B86).unwrap();
    let mut found = None;
    for index in 0..count as u32 {
      let info = engine.active_info(program, index, true).unwrap();
      if info.name == "uRotation" {
        found = Some(info);
      }
    }
    let info = found.expect("active mat2");
    assert_eq!(info.type_, 0x8B5A, "FLOAT_MAT2");
    assert_eq!(info.size, 1);
    let location = engine.uniform_location(program, "uRotation");
    assert_ne!(location, 0);
    engine.uniform_matrix(location, 2, 2, false, &[0.0, 0.0, 1.0, 0.0]);
    engine.draw_arrays(4, 0, 3);
    let red = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(red, vec![255, 0, 0, 255], "err {}", engine.error());
    engine.uniform_matrix(location, 2, 2, false, &[0.0, 0.0]);
    assert_eq!(engine.error(), 0x0501, "short matrix");
    engine.uniform_matrix(location, 2, 2, false, &[0.0, 0.0, 1.0, 0.0, 1.0]);
    assert_eq!(engine.error(), 0x0501, "extra component");
    engine.uniform_matrix(
      location,
      2,
      2,
      false,
      &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
    );
    assert_eq!(engine.error(), 0x0502, "two matrices for one mat2");
  }

  #[test]
  fn mat2_array_element_uniform_colors_the_fragment() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nuniform mat2 uRotation[2];\nvoid main(){ vec2 column = uRotation[1] * vec2(0.0, 1.0); gl_FragColor = vec4(column.x, column.y, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    let first = engine.uniform_location(program, "uRotation[0]");
    let second = engine.uniform_location(program, "uRotation[1]");
    assert_ne!(first, 0);
    assert_ne!(second, 0);
    engine.uniform_matrix(first, 2, 2, false, &[0.0, 1.0, 0.0, 0.0]);
    engine.draw_arrays(4, 0, 3);
    let untouched = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(untouched, vec![0, 0, 0, 255], "err {}", engine.error());
    engine.uniform_matrix(second, 2, 2, false, &[0.0, 0.0, 1.0, 0.0]);
    engine.draw_arrays(4, 0, 3);
    let red = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(red, vec![255, 0, 0, 255], "err {}", engine.error());
  }

  #[test]
  fn texture_mip_limits_are_invalid_value() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x8C1A, texture);
    engine.tex_image_3d(0x8C1A, 1, [2049, 1, 1], 0x1908, &[]);
    assert_eq!(engine.error(), 0x0501, "array width at level 1");
    engine.tex_image_3d(0x8C1A, 1, [1, 1, 256], 0x1908, &[]);
    assert_eq!(engine.error(), 0, "array layers at level 1");
    engine.tex_image_3d(0x8C1A, 0, [1, 1, 256], 0x1908, &[]);
    assert_eq!(engine.error(), 0, "array base");
    engine.tex_image_3d(0x8C1A, 1, [1, 1, 256], 0x1908, &[]);
    assert_eq!(engine.error(), 0, "array level 1 on a 1x1 base");
    engine.tex_image_3d(0x8C1A, 0, [1, 1, 257], 0x1908, &[]);
    assert_eq!(engine.error(), 0x0501, "array layers + 1");
    let volume = engine.create_texture();
    engine.bind_texture(0x806F, volume);
    engine.tex_image_3d(0x806F, 1, [1, 1, 129], 0x1908, &[]);
    assert_eq!(engine.error(), 0x0501, "3D depth at level 1");
    engine.tex_image_3d(0x806F, 32, [1, 1, 1], 0x1908, &[]);
    assert_eq!(engine.error(), 0x0501, "3D level 32");
    engine.tex_image_3d(0x806F, 0, [1, 1, 256], 0x1908, &[]);
    assert_eq!(engine.error(), 0, "3D depth at the maximum");
  }

  #[test]
  fn float_array_uniform_keeps_std140_elements() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nuniform float uColorMatrix[20];\nuniform float uAlpha;\nout vec4 o;\nvoid main(){ o = vec4(uColorMatrix[0], uColorMatrix[6], uColorMatrix[18], uAlpha); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    let count = engine.program_parameter(program, 0x8B86).unwrap();
    let mut found = None;
    for index in 0..count as u32 {
      let info = engine.active_info(program, index, true).unwrap();
      if info.name == "uColorMatrix[0]" {
        found = Some(info);
      }
    }
    let info = found.expect("active float array");
    assert_eq!(info.type_, 0x1406, "FLOAT");
    assert_eq!(info.size, 19);
    assert_ne!(engine.uniform_location(program, "uColorMatrix[18]"), 0);
    assert_eq!(engine.uniform_location(program, "uColorMatrix[19]"), 0);
    let matrix = engine.uniform_location(program, "uColorMatrix");
    let alpha = engine.uniform_location(program, "uAlpha");
    assert_ne!(matrix, 0);
    assert_ne!(alpha, 0);
    let mut values = [0.0; 20];
    values[0] = 1.0;
    values[6] = 1.0;
    values[18] = 1.0;
    engine.uniform_f(matrix, 1, &values);
    engine.uniform_f(alpha, 1, &[0.2]);
    engine.draw_arrays(4, 0, 3);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixel, vec![255, 255, 255, 51], "err {}", engine.error());
  }

  #[test]
  fn varying_vec2_array_reaches_the_fragment() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nout vec2 v_uv[5];\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); v_uv[0] = vec2(0.2, 0.0); v_uv[1] = vec2(0.0); v_uv[2] = vec2(1.0, 0.0); v_uv[3] = vec2(0.0); v_uv[4] = vec2(0.4, 0.0); }\n",
      "#version 300 es\nprecision mediump float;\nin vec2 v_uv[5];\nout vec4 o;\nvoid main(){ o = vec4(v_uv[2].x, v_uv[0].x, v_uv[4].x, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixel, vec![255, 51, 102, 255], "err {}", engine.error());
  }

  #[test]
  fn varying_vec2_array_interpolates_across_the_triangle() {
    let mut engine = Engine::create(2, 4, 4, Attrs::default()).expect("gpu");
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(0x4000);
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nout vec2 v_uv[5];\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); v_uv[0] = a_pos; v_uv[1] = a_pos; v_uv[2] = a_pos; v_uv[3] = a_pos; v_uv[4] = a_pos; }\n",
      "#version 300 es\nprecision mediump float;\nin vec2 v_uv[5];\nout vec4 o;\nvoid main(){ o = vec4(v_uv[2].x * 0.5 + 0.5, v_uv[0].y * 0.5 + 0.5, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    let pixels = engine.read_rgba(0, 0, 4, 4, RGBA, UNSIGNED_BYTE).unwrap();
    let covered = pixels
      .chunks(4)
      .filter(|px| px[3] == 255 && px[2] == 0)
      .count();
    let left = pixels[0];
    let right = pixels[3 * 4];
    assert_eq!(covered, 16, "pixels {pixels:?} err {}", engine.error());
    assert!(
      (left as i32 - right as i32).abs() > 40,
      "left {left} right {right} pixels {pixels:?}"
    );
  }

  #[test]
  fn varying_array_offsets_do_not_move_the_center_tap() {
    let mut engine = Engine::create(2, 4, 4, Attrs::default()).expect("gpu");
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(0x4000);
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nout vec2 v_uv[5];\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); vec2 coord = a_pos; v_uv[0] = coord + vec2(-8.0, 0.0); v_uv[1] = coord + vec2(-4.0, 0.0); v_uv[2] = coord; v_uv[3] = coord + vec2(4.0, 0.0); v_uv[4] = coord + vec2(8.0, 0.0); }\n",
      "#version 300 es\nprecision mediump float;\nin vec2 v_uv[5];\nout vec4 o;\nvoid main(){ o = vec4(v_uv[2].x * 0.5 + 0.5, 0.0, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    let pixels = engine.read_rgba(0, 0, 4, 4, RGBA, UNSIGNED_BYTE).unwrap();
    let covered = pixels.chunks(4).filter(|px| px[3] == 255).count();
    assert_eq!(covered, 16, "pixels {pixels:?} err {}", engine.error());
  }

  #[test]
  fn struct_uniform_leaf_changes_the_draw() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nstruct Light { vec3 color; };\nuniform Light lights[2];\nvoid main(){ gl_FragColor = vec4(lights[1].color, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    let count = engine.program_parameter(program, 0x8B86).unwrap();
    let mut names = Vec::new();
    for index in 0..count as u32 {
      let info = engine.active_info(program, index, true).unwrap();
      names.push(info.name);
    }
    assert!(
      names.iter().any(|name| name == "lights[0].color"),
      "{names:?}"
    );
    assert!(
      names.iter().any(|name| name == "lights[1].color"),
      "{names:?}"
    );
    let red = engine.uniform_location(program, "lights[0].color");
    let green = engine.uniform_location(program, "lights[1].color");
    assert_ne!(red, 0);
    assert_ne!(green, 0);
    engine.uniform_f(red, 3, &[1.0, 0.0, 0.0]);
    engine.uniform_f(green, 3, &[0.0, 1.0, 0.0]);
    engine.draw_arrays(4, 0, 3);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 255, 0, 255], "err {}", engine.error());
  }

  #[test]
  fn length_one_sampler_array_accepts_index_zero() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nuniform sampler2D shadowMap[1];\nuniform sampler2D map;\nvoid main(){\n  vec4 lit = texture2D(shadowMap[0], vec2(0.5));\n  vec4 extra = texture2D(map, vec2(0.5));\n  gl_FragColor = vec4(lit.rgb, extra.a);\n}\n",
    );
    let indexed = engine.uniform_location(program, "shadowMap[0]");
    let bare = engine.uniform_location(program, "shadowMap");
    let map = engine.uniform_location(program, "map");
    assert_ne!(indexed, 0);
    assert_ne!(bare, 0);
    assert_eq!(engine.uniform_location(program, "shadowMap[1]"), 0);
    assert_ne!(map, 0);
    assert_eq!(engine.uniform_location(program, "map[0]"), 0);
    let count = engine.program_parameter(program, 0x8B86).unwrap();
    let mut names = Vec::new();
    for index in 0..count as u32 {
      let info = engine.active_info(program, index, true).unwrap();
      names.push(info.name);
    }
    assert!(names.iter().any(|name| name == "shadowMap[0]"), "{names:?}");
    assert!(names.iter().any(|name| name == "map"), "{names:?}");
    engine.active_texture(0x84C1);
    let shadow = engine.create_texture();
    engine.bind_texture(0x0DE1, shadow);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[255, 255, 255, 255]);
    engine.active_texture(0x84C2);
    let other = engine.create_texture();
    engine.bind_texture(0x0DE1, other);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[0, 0, 0, 128]);
    engine.uniform_i(indexed, 1, &[1]);
    engine.uniform_i(map, 1, &[2]);
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixel, vec![255, 255, 255, 128], "err {}", engine.error());
  }

  #[test]
  fn rgb_attachment_clear_stores_opaque_black() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1907, &[]);
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.clear_color(0.0, 0.0, 0.0, 0.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixel, vec![0, 0, 0, 255], "err {}", engine.error());
  }

  #[test]
  fn same_image_on_two_color_attachments_is_unsupported() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.caps.draw_buffers = true;
    let first = engine.create_texture();
    engine.bind_texture(0x0DE1, first);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[255, 0, 0, 255]);
    let second = engine.create_texture();
    engine.bind_texture(0x0DE1, second);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[0, 255, 0, 255]);
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, first, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE1, 0x0DE1, second, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE2, 0x0DE1, first, 0);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CDD);

    let cube = engine.create_texture();
    engine.bind_texture(0x8513, cube);
    for face in 0x8515..0x8515 + 6 {
      engine.tex_image_2d(face, 0, [1, 1], 0x1908, &[0, 0, 255, 255]);
    }
    assert_eq!(engine.error(), 0);
    let other = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, other);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x8515, cube, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE1, 0x8517, cube, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE2, 0x8515, cube, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CDD);
  }

  #[test]
  fn alpha_false_keeps_framebuffer_alpha() {
    let mut engine = Engine::create(
      1,
      2,
      2,
      Attrs {
        alpha: false,
        ..Attrs::default()
      },
    )
    .expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &[7; 16]);
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.viewport(0, 0, 2, 2);
    engine.clear_color(0.0, 1.0, 0.0, 0.0);
    engine.clear(COLOR_BUFFER_BIT);
    let attachment = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      attachment.chunks(4).all(|pixel| pixel == [0, 255, 0, 0]),
      "fbo {attachment:?} err {}",
      engine.error()
    );
    engine.bind_framebuffer(0x8D40, 0);
    engine.clear(COLOR_BUFFER_BIT);
    let drawing = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      drawing.chunks(4).all(|pixel| pixel == [0, 255, 0, 255]),
      "drawing buffer {drawing:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn multisample_clear_resolves_onto_a_texture() {
    let mut engine = Engine::create(2, 2, 2, Attrs::default()).expect("gpu");
    assert_eq!(engine.draw_sample_state(), (0, 0));
    let color = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, color);
    engine.renderbuffer_storage_multisample(0x0DE1, 4, 0x8058, 2, 2);
    assert_eq!(engine.error(), 0x0500, "target");
    engine.renderbuffer_storage_multisample(0x8D41, 5, 0x8058, 2, 2);
    assert_eq!(engine.error(), 0x0501, "samples");
    engine.bind_renderbuffer(0x8D41, 0);
    engine.renderbuffer_storage_multisample(0x8D41, 4, 0x8058, 2, 2);
    assert_eq!(engine.error(), 0x0502, "unbound");
    engine.bind_renderbuffer(0x8D41, color);
    engine.renderbuffer_storage_multisample(0x8D41, 4, 0x84F9, 2, 2);
    assert_eq!(engine.error(), 0x0502, "depth stencil");
    engine.renderbuffer_storage_multisample(0x8D41, 4, 0x8058, 2, 2);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.renderbuffer_parameter(0x8D41, 0x8CAB), Some(4));
    let depth = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, depth);
    engine.renderbuffer_storage_multisample(0x8D41, 4, 0x81A5, 2, 2);
    assert_eq!(engine.renderbuffer_parameter(0x8D41, 0x8CAB), Some(4));
    let source = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, source);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, color);
    engine.framebuffer_renderbuffer(0x8D40, 0x8D00, 0x8D41, depth);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    assert_eq!(engine.draw_sample_state(), (1, 4));
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), 0, "clear");
    assert!(engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).is_err());
    assert_eq!(engine.error(), 0x0502, "read");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &[0; 16]);
    let dest = engine.create_framebuffer();
    engine.bind_framebuffer(0x8CA9, dest);
    engine.framebuffer_texture_2d(0x8CA9, 0x8CE0, 0x0DE1, texture, 0);
    assert_eq!(engine.check_framebuffer_status(0x8CA9), 0x8CD5);
    engine.blit_framebuffer(0, 0, 2, 2, 0, 0, 2, 2, COLOR_BUFFER_BIT, 0x2600);
    assert_eq!(engine.error(), 0, "blit");
    engine.blit_framebuffer(0, 0, 2, 2, 0, 0, 1, 1, COLOR_BUFFER_BIT, 0x2600);
    assert_eq!(engine.error(), 0x0502, "scaled");
    engine.blit_framebuffer(0, 0, 2, 2, 0, 0, 2, 2, DEPTH_BUFFER_BIT, 0x2600);
    assert_eq!(engine.error(), 0x0502, "depth");
    engine.bind_framebuffer(0x8CA8, dest);
    let pixels = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      pixels.chunks(4).all(|pixel| pixel == [255, 0, 0, 255]),
      "{pixels:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn vertex_id_is_the_element_index() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let vertices = engine.create_buffer();
    engine.bind_buffer(0x8892, vertices);
    let mut positions = vec![0.0f32; 12];
    positions[2] = 3.0;
    positions[3] = -1.0;
    positions[4] = -1.0;
    positions[5] = 3.0;
    positions[10] = -1.0;
    positions[11] = -1.0;
    engine.buffer_data(0x8892, &f32_bytes(&positions));
    let indices = engine.create_buffer();
    engine.bind_buffer(0x8893, indices);
    engine.buffer_data(0x8893, &[5, 1, 2]);
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nout float v_id;\nvoid main(){ v_id = float(gl_VertexID); gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nin float v_id;\nout vec4 o;\nvoid main(){ o = vec4(v_id / 5.0, 0.0, 0.0, 1.0); }\n",
    );
    assert_eq!(engine.attrib_location(program, "_yzk_vertex_id"), -1);
    assert_eq!(engine.program_parameter(program, 0x8B89), Some(2));
    let builtin = engine.active_info(program, 1, false).expect("gl_VertexID");
    assert_eq!(builtin.name, "gl_VertexID");
    assert_eq!(builtin.size, 1);
    assert_eq!(builtin.type_, 0x1404);
    assert_eq!(engine.attrib_location(program, "gl_VertexID"), -1);
    assert_eq!(engine.error(), 0);
    let both = link_pair(
      &mut engine,
      "#version 300 es\nvoid main(){ gl_Position = vec4(float(gl_VertexID), float(gl_InstanceID), 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0); }\n",
    );
    assert_eq!(engine.program_parameter(both, 0x8B89), Some(2));
    let mut names = Vec::new();
    for index in 0..2 {
      names.push(
        engine
          .active_info(both, index, false)
          .expect("builtin")
          .name,
      );
    }
    names.sort();
    assert_eq!(names, ["gl_InstanceID", "gl_VertexID"]);
    assert_eq!(engine.attrib_location(both, "gl_InstanceID"), -1);
    assert_eq!(engine.error(), 0);
    engine.use_program(program);
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_elements(4, 3, 0x1401, 0);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    // The 1×1 pixel center interpolates ids 5, 1, and 2 to about 166.
    // Slot indices 0, 1, and 2 would land near 38.
    assert!(
      (140..190).contains(&pixel[0]),
      "element {pixel:?} err {}",
      engine.error()
    );
    let mut ranged = vec![0.0f32; 14];
    ranged[8] = -1.0;
    ranged[9] = -1.0;
    ranged[10] = 3.0;
    ranged[11] = -1.0;
    ranged[12] = -1.0;
    ranged[13] = 3.0;
    engine.bind_buffer(0x8892, vertices);
    engine.buffer_data(0x8892, &f32_bytes(&ranged));
    engine.draw_arrays(4, 4, 3);
    let ranged_pixel =
      engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    // `first` is 4, so the same center interpolates ids 4, 5, and 6.
    assert!(
      ranged_pixel[0] > 220,
      "arrays {ranged_pixel:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn active_uniform_keeps_the_sampler_kind() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let program = link_pair(
      &mut engine,
      "#version 300 es\nuniform mediump sampler2DArray u_morph;\nvoid main(){ gl_Position = texelFetch(u_morph, ivec3(0), 0); }\n",
      "#version 300 es\nprecision highp float;\nuniform sampler2D u_tex;\nuniform mediump sampler3D u_vol;\nuniform samplerCube u_cube;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec2(0.5)) + texture(u_vol, vec3(0.5)) + texture(u_cube, vec3(0.5)); }\n",
    );
    let mut types = std::collections::HashMap::new();
    for index in 0..16 {
      let Some(info) = engine.active_uniform(program, index) else {
        break;
      };
      types.insert(info.name, info.type_);
    }
    assert_eq!(types.get("u_morph").copied(), Some(0x8DC1), "{types:?}");
    assert_eq!(types.get("u_tex").copied(), Some(0x8B5E), "{types:?}");
    assert_eq!(types.get("u_vol").copied(), Some(0x8B5F), "{types:?}");
    assert_eq!(types.get("u_cube").copied(), Some(0x8B60), "{types:?}");
  }

  #[test]
  fn desktop_uniform_name_lengths_are_invalid_enums() {
    use crate::draw::UniformQuery;
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let program = link_pair(
      &mut engine,
      "#version 300 es\nvoid main(){ gl_Position = vec4(0.0); }\n",
      "#version 300 es\nprecision mediump float;\nlayout(std140) uniform Block { vec4 u_color; };\nout vec4 o;\nvoid main(){ o = u_color; }\n",
    );
    assert_eq!(engine.error(), 0);
    assert!(matches!(
      engine.active_uniform_block_parameter(program, 0, 0x8A3F),
      UniformQuery::Number(0)
    ));
    assert!(matches!(
      engine.active_uniform_block_parameter(program, 0, 0x8A41),
      UniformQuery::Missing
    ));
    assert_eq!(engine.error(), 0x0500);
    let UniformQuery::Uints(indices) =
      engine.uniform_indices(program, &["u_color".to_string()])
    else {
      panic!("uniform index");
    };
    let index = indices[0];
    assert_ne!(index, 0xFFFF_FFFF);
    assert!(matches!(
      engine.active_uniforms(program, &[index], 0x8A38),
      UniformQuery::Uints(values) if values == [1]
    ));
    assert!(matches!(
      engine.active_uniforms(program, &[index], 0x8A39),
      UniformQuery::Missing
    ));
    assert_eq!(engine.error(), 0x0500);
    assert!(matches!(
      engine.active_uniforms(program, &[index], 0x8A37),
      UniformQuery::Uints(values) if values == [0x8B52]
    ));
  }

  #[test]
  fn compressed_mip_level_cannot_exceed_the_shifted_edge() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    if !engine.enable_extension("WEBGL_compressed_texture_s3tc") {
      return;
    }
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    let block = crate::texture::CompressedGeom {
      offset: [0, 0],
      size: [4, 4],
      depth: 1,
      z: 0,
      border: 0,
      sub: false,
    };
    engine.compressed_tex_image_2d(0x0DE1, 0, 0x83F0, block, &[0; 8]);
    assert_eq!(engine.error(), 0, "level 0");
    let wide = crate::texture::CompressedGeom {
      size: [256, 256],
      ..block
    };
    engine.compressed_tex_image_2d(0x0DE1, 13, 0x83F0, wide, &[0; 8]);
    assert_eq!(engine.error(), 0x0501, "level 13");
    engine.compressed_tex_image_2d(0x0DE1, 12, 0x83F0, wide, &[0; 8]);
    assert_eq!(engine.error(), 0x0501, "level 12");
    let one = crate::texture::CompressedGeom {
      size: [1, 1],
      ..block
    };
    engine.compressed_tex_image_2d(0x0DE1, 12, 0x83F0, one, &[0; 8]);
    assert_eq!(engine.error(), 0, "level 12 one texel");
  }

  #[test]
  fn s3tc_texture_3d_is_invalid_operation() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    if !engine.enable_extension("WEBGL_compressed_texture_s3tc") {
      return;
    }
    for internal in [0x83F0, 0x83F1, 0x83F2, 0x83F3] {
      let texture = engine.create_texture();
      engine.bind_texture(0x806F, texture);
      engine.tex_storage_3d(0x806F, 1, internal, [4, 4, 1]);
      assert_eq!(engine.error(), INVALID_OPERATION, "{internal:#x}");
    }
    let array = engine.create_texture();
    engine.bind_texture(0x8C1A, array);
    engine.tex_storage_3d(0x8C1A, 1, 0x83F0, [4, 4, 1]);
    assert_eq!(engine.error(), 0, "array");
  }

  #[test]
  fn draw_elements_offset_is_a_glintptr() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.draw_elements(4, 0, 0x1401, 0);
    assert_eq!(engine.error(), INVALID_OPERATION, "unbound zero count");
    let indices = engine.create_buffer();
    engine.bind_buffer(0x8893, indices);
    engine.buffer_data(0x8893, &[0, 1]);
    engine.draw_elements(4, 0, 0x1401, 0);
    assert_eq!(engine.error(), 0, "bound zero count");
    engine.draw_elements(4, 0, 0x1401, 4);
    assert_eq!(engine.error(), 0, "bound zero count past the buffer");
    engine.draw_elements(4, 1, 0x1403, -1);
    assert_eq!(engine.error(), INVALID_VALUE, "negative offset");
    engine.draw_elements(4, 1, 0x1403, 0xffff_ffff);
    assert_eq!(engine.error(), INVALID_OPERATION, "offset 2^32-1");
    engine.draw_elements(4, 1, 0x1403, 0x1_0000_0000);
    assert_eq!(
      engine.error(),
      INVALID_OPERATION,
      "aligned offset past 2^31-1"
    );
  }

  #[test]
  fn compressed_texture_formats_follow_enabled_extensions() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    assert!(engine.compressed_format_list().is_empty());
    if !engine.enable_extension("WEBGL_compressed_texture_etc1") {
      return;
    }
    assert_eq!(engine.compressed_format_list(), vec![0x8D64]);
  }

  #[test]
  fn line_width_nan_is_invalid_value() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    assert_eq!(engine.fixed_state().line_width, 1.0);
    engine.line_width(f32::NAN);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert_eq!(engine.fixed_state().line_width, 1.0);
    engine.line_width(f32::INFINITY);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert_eq!(engine.fixed_state().line_width, 1.0);
    engine.line_width(2.0);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.fixed_state().line_width, 2.0);
  }

  #[test]
  fn draw_elements_and_clip_z_are_kept() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let vertices = engine.create_buffer();
    engine.bind_buffer(0x8892, vertices);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let indices = engine.create_buffer();
    engine.bind_buffer(0x8893, indices);
    engine.buffer_data(0x8893, &[0, 1, 2]);
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, -1.0, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_elements(4, 3, 0x1401, 0);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 255, 0, 255], "near err {}", engine.error());
    let far = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 1.0, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 0.0, 1.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(far, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_elements(4, 3, 0x1401, 0);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 0, 255, 255], "far err {}", engine.error());
  }

  #[test]
  fn depth_scissor_and_cull_change_later_pixels() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nuniform float u_z;\nvoid main(){ gl_Position = vec4(a_pos, u_z, 1.0); }\n",
      "precision mediump float;\nuniform vec4 u_color;\nvoid main(){ gl_FragColor = u_color; }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    let depth = engine.uniform_location(program, "u_z");
    let color = engine.uniform_location(program, "u_color");
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
    engine.enable(0x0B71);
    engine.depth_func(0x0201);
    engine.uniform_f(depth, 1, &[0.0]);
    engine.uniform_f(color, 4, &[1.0, 0.0, 0.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    engine.uniform_f(depth, 1, &[0.9]);
    engine.uniform_f(color, 4, &[0.0, 0.0, 1.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    let kept = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(kept, vec![255, 0, 0, 255], "depth err {}", engine.error());
    engine.uniform_f(depth, 1, &[-0.5]);
    engine.uniform_f(color, 4, &[0.0, 1.0, 0.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    let closer = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      closer,
      vec![0, 255, 0, 255],
      "closer err {}",
      engine.error()
    );

    engine.disable(0x0B71);
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.scissor(0, 0, 1, 2);
    engine.enable(0x0C11);
    engine.uniform_f(color, 4, &[0.0, 0.0, 1.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    let pixels = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(&pixels[0..4], &[0, 0, 255, 255], "scissor left {pixels:?}");
    assert_eq!(&pixels[4..8], &[255, 0, 0, 255], "scissor right {pixels:?}");

    engine.disable(0x0C11);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.enable(0x0B44);
    engine.cull_face(0x0405);
    engine.front_face(0x0901);
    engine.uniform_f(color, 4, &[1.0, 1.0, 1.0, 1.0]);
    engine.draw_arrays(4, 0, 3);
    let front = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      front,
      vec![255, 255, 255, 255],
      "cull ccw {front:?} err {}",
      engine.error()
    );
    engine.clear(COLOR_BUFFER_BIT);
    engine.front_face(0x0900);
    engine.draw_arrays(4, 0, 3);
    let culled = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(culled, vec![0, 0, 0, 255], "cull cw {culled:?}");
  }

  fn textured_quad(engine: &mut Engine) -> u64 {
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    let mut bytes = Vec::new();
    for (x, y, u, v) in [
      (-1.0, -1.0, 0.0, 0.0),
      (1.0, -1.0, 1.0, 0.0),
      (-1.0, 1.0, 0.0, 1.0),
      (1.0, 1.0, 1.0, 1.0),
    ] {
      bytes.extend(f32_bytes(&[x, y, u, v]));
    }
    engine.buffer_data(0x8892, &bytes);
    let indices = engine.create_buffer();
    engine.bind_buffer(0x8893, indices);
    engine.buffer_data(0x8893, &[0, 1, 2, 2, 1, 3]);
    let program = link_pair(
      engine,
      "attribute vec2 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\nvoid main(){ v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
    );
    let pos = engine.attrib_location(program, "a_pos") as u32;
    let uv = engine.attrib_location(program, "a_uv") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 16, 0);
    engine.vertex_attrib_pointer(uv, 2, 0x1406, false, 16, 8);
    engine.enable_vertex_attrib(pos);
    engine.enable_vertex_attrib(uv);
    program
  }

  fn upload_corners(engine: &mut Engine, pixels: &[u8]) {
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, pixels);
  }

  #[test]
  fn texture_orientation_flip_and_subimage() {
    let source = [
      255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let _program = textured_quad(&mut engine);
    upload_corners(&mut engine, &source);
    engine.draw_elements(4, 6, 0x1401, 0);
    let pixels = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      pixels,
      vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255
      ],
      "orientation err {}",
      engine.error()
    );
    engine.pixel_storei(0x9240, 1);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &source);
    engine.draw_elements(4, 6, 0x1401, 0);
    let flipped = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      flipped,
      vec![
        0, 0, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255, 0, 255, 0, 255
      ],
      "flip err {}",
      engine.error()
    );
    engine.pixel_storei(0x9240, 0);
    engine.tex_sub_image_2d(
      0x0DE1,
      0,
      [0, 0],
      [1, 1],
      0x1908,
      &[0, 255, 0, 255],
    );
    engine.draw_elements(4, 6, 0x1401, 0);
    let sub = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(sub, vec![0, 255, 0, 255], "subimage err {}", engine.error());
  }

  #[test]
  fn pack_layout_rejects_a_product_past_isize() {
    let max = 0x7fffffff;
    assert!(PackLayout::new(max, max, 4, 0, 0, 0, 4).is_none());
    assert!(PackLayout::new(1, 1, 16, max, 0, max, 4).is_none());
    let span = |width, height, alignment| {
      PackLayout::new(width, height, 4, 0, 0, 0, alignment)
        .map(|layout| layout.span(height))
    };
    assert_eq!(span(1, 2, 8), Some(12));
    assert_eq!(span(1, 0, 4), Some(0));
    assert_eq!(span(0, 4, 4), Some(0));
    let skipped = PackLayout::new(2, 2, 4, 5, 1, 1, 8).expect("layout");
    assert_eq!(skipped.span(2), 24 + 4 + 24 + 8);
  }

  #[test]
  fn flush_submits_and_keeps_a_batch_bound() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let record = |engine: &mut Engine| {
      let encoder = engine.take_encoder();
      engine.record_draw(encoder);
      engine.submit_draws();
      assert!(engine.pending.is_none());
    };
    for draws in 1..DRAW_BATCH {
      record(&mut engine);
      assert_eq!(engine.unwaited_draws, draws);
      assert!(engine.last_batch.is_none());
    }
    record(&mut engine);
    assert_eq!(engine.unwaited_draws, 0);
    assert!(engine.last_batch.is_some());
  }

  #[test]
  fn read_outside_the_framebuffer_is_not_an_error() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    let _texture = attach_color(&mut engine, 2, 2);
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let outside = engine
      .read_rgba(2, 2, 2, 2, RGBA, UNSIGNED_BYTE)
      .expect("outside");
    assert_eq!(outside, vec![0; 16], "outside {outside:?}");
    assert_eq!(engine.error(), 0);
    let partial = engine
      .read_rgba(1, 1, 2, 2, RGBA, UNSIGNED_BYTE)
      .expect("partial");
    assert_eq!(&partial[0..4], &[0, 0, 255, 255], "corner {partial:?}");
    assert_eq!(&partial[4..], &[0; 12]);
    assert_eq!(engine.error(), 0);
    let inside = engine
      .read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE)
      .expect("inside");
    assert!(
      inside.chunks(4).all(|pixel| pixel == [0, 0, 255, 255]),
      "inside {inside:?}"
    );
    assert_eq!(engine.error(), 0);
  }

  #[test]
  fn read_of_an_unbounded_rectangle_is_invalid_operation() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    assert!(
      engine
        .read_rgba(-1, -1, 0x7fffffff, 0x7fffffff, RGBA, UNSIGNED_BYTE)
        .is_err()
    );
    assert_eq!(engine.error(), INVALID_OPERATION);
    assert!(
      engine
        .read_window(0, 0, 2, 2, RGBA, UNSIGNED_BYTE, Some(4))
        .is_err()
    );
    assert_eq!(engine.error(), INVALID_OPERATION);
    let pixels = engine
      .read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE)
      .expect("small read");
    assert_eq!(pixels.len(), 4);
    assert_eq!(engine.error(), 0);
  }

  #[test]
  fn pack_alignment_eight_keeps_the_last_row() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    engine.pack_alignment = 8;
    engine.clear_color(1.0, 0.4, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixels = engine
      .read_rgba(0, 0, 1, 2, RGBA, UNSIGNED_BYTE)
      .expect("read");
    assert_eq!(pixels.len(), 12);
    assert_eq!(&pixels[0..4], &[255, 102, 0, 255]);
    assert_eq!(&pixels[4..8], &[0, 0, 0, 0]);
    assert_eq!(&pixels[8..12], &[255, 102, 0, 255]);
    assert_eq!(engine.error(), 0);
  }

  #[test]
  fn src_alpha_saturate_is_not_a_destination_factor() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.blend_func(0x0308, 1);
    assert_eq!(engine.error(), 0);
    let state = engine.fixed_state();
    assert_eq!(state.src_rgb, 0x0308);
    assert_eq!(state.dst_rgb, 1);
    assert_eq!(state.src_alpha, 0x0308);
    assert_eq!(state.dst_alpha, 1);

    engine.blend_func(1, 0x0308);
    assert_eq!(engine.error(), INVALID_ENUM);
    let state = engine.fixed_state();
    assert_eq!(state.src_rgb, 0x0308);
    assert_eq!(state.dst_rgb, 1);
    assert_eq!(state.dst_alpha, 1);

    engine.blend_func_separate(1, 0x0308, 1, 0);
    assert_eq!(engine.error(), INVALID_ENUM);
    engine.blend_func_separate(1, 0, 1, 0x0308);
    assert_eq!(engine.error(), INVALID_ENUM);
    let state = engine.fixed_state();
    assert_eq!(state.dst_rgb, 1);
    assert_eq!(state.dst_alpha, 1);
    assert_eq!(state.src_rgb, 0x0308);
  }

  #[test]
  fn texture_max_anisotropy_keeps_the_set_float() {
    use crate::texture::TexParameter;

    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[255, 0, 0, 255]);
    assert!(engine.tex_parameter(0x0DE1, 0x84FE).is_none());
    assert_eq!(engine.error(), INVALID_ENUM);

    engine.caps.anisotropic = true;
    let read = |engine: &mut Engine| match engine.tex_parameter(0x0DE1, 0x84FE)
    {
      Some(TexParameter::Float(value)) => value,
      _ => panic!("anisotropy query failed, err {}", engine.error()),
    };
    assert!((read(&mut engine) - 1.0).abs() < f32::EPSILON);
    assert_eq!(engine.error(), 0);

    engine.tex_parameter_anisotropy(0x0DE1, 1.5);
    assert_eq!(engine.error(), 0);
    assert!((read(&mut engine) - 1.5).abs() < 1e-6);

    engine.tex_parameteri(0x0DE1, 0x84FE, 4);
    assert_eq!(engine.error(), 0);
    assert!((read(&mut engine) - 4.0).abs() < 1e-6);

    engine.tex_parameter_anisotropy(0x0DE1, 32.0);
    assert_eq!(engine.error(), 0);
    assert!((read(&mut engine) - 16.0).abs() < 1e-6);

    engine.tex_parameter_anisotropy(0x0DE1, 0.5);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert!((read(&mut engine) - 16.0).abs() < 1e-6);
    engine.tex_parameter_anisotropy(0x0DE1, f64::NAN);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert!((read(&mut engine) - 16.0).abs() < 1e-6);
  }

  #[test]
  fn sampler_anisotropy_keeps_the_set_float_before_bind() {
    use crate::gl2::SamplerValue;

    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let sampler = engine.create_sampler();
    assert!(engine.has_sampler(sampler));
    engine.set_sampler_parameter(sampler, 0x84FE, 1.5);
    assert_eq!(engine.error(), INVALID_ENUM);

    engine.caps.anisotropic = true;
    engine.set_sampler_parameter(sampler, 0x84FE, 1.5);
    assert_eq!(engine.error(), 0);
    let read =
      |engine: &mut Engine| match engine.sampler_parameter(sampler, 0x84FE) {
        Some(SamplerValue::Float(value)) => value,
        _ => panic!("anisotropy query failed, err {}", engine.error()),
      };
    assert!((read(&mut engine) - 1.5).abs() < 1e-6);
    engine.bind_sampler(0, sampler);
    assert!(engine.has_sampler(sampler));
    assert!((read(&mut engine) - 1.5).abs() < 1e-6);
    engine.set_sampler_parameter(sampler, 0x84FE, 32.0);
    assert_eq!(engine.error(), 0);
    assert!((read(&mut engine) - 16.0).abs() < 1e-6);
  }

  fn attach_color(engine: &mut Engine, width: i32, height: i32) -> u64 {
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(
      0x0DE1,
      0,
      [width, height],
      0x1908,
      &vec![0u8; (width * height * 4) as usize],
    );
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
    texture
  }

  fn nearest_clamp(engine: &mut Engine) {
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2802, 0x812F);
    engine.tex_parameteri(0x0DE1, 0x2803, 0x812F);
  }

  /// A fragment at window y 0 writes the texel that texture coordinate v 0
  /// reads, including when the viewport covers only the bottom of a taller
  /// attachment.
  #[test]
  fn rendered_window_origin_matches_texture_v() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let _texture = attach_color(&mut engine, 2, 2);
    engine.viewport(0, 0, 2, 2);
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvarying float v_y;\nvoid main(){ v_y = a_pos.y; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nvarying float v_y;\nvoid main(){ gl_FragColor = v_y < 0.0 ? vec4(1.0, 0.0, 0.0, 1.0) : vec4(0.0, 0.0, 1.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    let direct = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      &direct[0..4],
      &[255, 0, 0, 255],
      "fbo bottom {direct:?} err {}",
      engine.error()
    );
    assert_eq!(&direct[8..12], &[0, 0, 255, 255], "fbo top {direct:?}");

    engine.bind_framebuffer(0x8D40, 0);
    engine.viewport(0, 0, 2, 2);
    nearest_clamp(&mut engine);
    let _sample = textured_quad(&mut engine);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_elements(4, 6, 0x1401, 0);
    let sampled = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      &sampled[0..4],
      &[255, 0, 0, 255],
      "sample bottom {sampled:?} err {}",
      engine.error()
    );
    assert_eq!(&sampled[8..12], &[0, 0, 255, 255], "sample top {sampled:?}");
  }

  #[test]
  fn partial_viewport_samples_from_window_y() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let _texture = attach_color(&mut engine, 2, 4);
    engine.viewport(0, 0, 2, 4);
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.viewport(0, 0, 2, 2);
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.draw_arrays(4, 0, 3);
    let direct = engine.read_rgba(0, 0, 2, 4, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      direct[..16]
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [255, 0, 0, 255]),
      "viewport rows {direct:?} err {}",
      engine.error()
    );
    assert!(
      direct[16..]
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [0, 0, 255, 255]),
      "above viewport {direct:?}"
    );

    engine.bind_framebuffer(0x8D40, 0);
    engine.viewport(0, 0, 2, 2);
    nearest_clamp(&mut engine);
    let sample = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvarying vec2 v_uv;\nvoid main(){ v_uv = vec2(a_pos.x * 0.5 + 0.5, (a_pos.y * 0.5 + 0.5) * 0.5); gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
    );
    let pos = engine.attrib_location(sample, "a_pos") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_arrays(4, 0, 3);
    let sampled = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      sampled
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [255, 0, 0, 255]),
      "sampled viewport {sampled:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn mipmap_makes_a_texture_complete() {
    let source = [
      255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ];
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let _program = textured_quad(&mut engine);
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &source);
    engine.draw_elements(4, 6, 0x1401, 0);
    let missing = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      missing,
      vec![0, 0, 0, 255],
      "incomplete {missing:?} err {}",
      engine.error()
    );
    engine.generate_mipmap(0x0DE1);
    engine.draw_elements(4, 6, 0x1401, 0);
    let ready = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      ready[0] > 200 && ready[1] < 40,
      "mipmap {ready:?} err {}",
      engine.error()
    );
  }

  /// `generateMipmap` reads the rendered base level. The CPU copy is still
  /// the allocation until that read.
  #[test]
  fn generate_mipmap_keeps_rendered_pixels() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [4, 4], 0x1908, &[0; 64]);
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.viewport(0, 0, 4, 4);
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let rendered = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      rendered,
      vec![255, 0, 0, 255],
      "clear err {}",
      engine.error()
    );
    engine.bind_framebuffer(0x8D40, 0);
    engine.viewport(0, 0, 1, 1);
    engine.generate_mipmap(0x0DE1);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    let _program = textured_quad(&mut engine);
    engine.draw_elements(4, 6, 0x1401, 0);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40,
      "rendered mipmap {pixel:?} err {}",
      engine.error()
    );
  }

  /// A mip past the generated 1×1 level stays. `LINEAR` samples level 0.
  #[test]
  fn generate_mipmap_keeps_levels_past_the_chain() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    let blue = [0, 0, 255, 255];
    engine.tex_image_2d(0x0DE1, 0, [8, 8], 0x1908, &blue.repeat(64));
    engine.generate_mipmap(0x0DE1);
    let green = [0, 255, 0, 255];
    engine.tex_image_2d(0x0DE1, 2, [2, 2], 0x1908, &green.repeat(4));
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &blue.repeat(4));
    engine.generate_mipmap(0x0DE1);
    engine.tex_image_2d(0x0DE1, 0, [8, 8], 0x1908, &blue.repeat(64));
    engine.tex_image_2d(0x0DE1, 1, [4, 4], 0x1908, &blue.repeat(16));
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2701);
    let _program = textured_quad(&mut engine);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_elements(4, 6, 0x1401, 0);
    let smallest = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      smallest,
      vec![0, 255, 0, 255],
      "kept mip {smallest:?} err {}",
      engine.error()
    );
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2601);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_elements(4, 6, 0x1401, 0);
    let base = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      base,
      vec![0, 0, 255, 255],
      "linear base {base:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn blend_changes_later_pixels() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 0.5); }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.enable(0x0BE2);
    engine.blend_func(0x0302, 0x0303);
    engine.draw_arrays(4, 0, 3);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      (100..=200).contains(&pixel[0]) && pixel[1] < 20 && pixel[2] < 20,
      "blend {pixel:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn rejected_shader_has_a_log() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let shader = engine.create_shader(0x8B31);
    engine.shader_source(shader, "this is not a shader");
    engine.compile_shader(shader);
    assert!(!engine.shader_compiled(shader));
    assert!(!engine.shader_log(shader).is_empty());
  }

  #[test]
  fn framebuffer_and_renderbuffer_read_back() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &[0; 16]);
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD7);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
    assert_eq!(
      engine.check_framebuffer_status(0x8D40),
      0x8CD5,
      "err {}",
      engine.error()
    );
    engine.viewport(0, 0, 2, 2);
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.bind_framebuffer(0x8D40, 0);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    let _program = textured_quad(&mut engine);
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_elements(4, 6, 0x1401, 0);
    let pixels = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [0, 255, 0, 255]),
      "fbo {pixels:?} err {}",
      engine.error()
    );

    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, renderbuffer);
    engine.renderbuffer_storage(0x8D41, 0x8056, 2, 2);
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, 0, 0);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, renderbuffer);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.clear_color(0.0, 0.0, 1.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let direct = engine.read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE).unwrap();
    assert!(
      direct
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| *pixel == [0, 0, 255, 255]),
      "rbo {direct:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn webgl2_targets_instances_and_blocks() {
    let mut engine = Engine::create(2, 2, 1, Attrs::default()).expect("gpu");
    let positions = engine.create_buffer();
    engine.bind_buffer(0x8892, positions);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 0.2, -1.0, -1.0, 1.0]));
    let offsets = engine.create_buffer();
    engine.bind_buffer(0x8892, offsets);
    engine.buffer_data(0x8892, &f32_bytes(&[0.0, 1.0]));
    let vao = engine.create_vertex_array();
    assert_ne!(vao, 0);
    engine.bind_vertex_array(vao);
    engine.bind_buffer(0x8892, positions);
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nin float a_off;\nout float v_off;\nvoid main(){ v_off = a_off; gl_Position = vec4(a_pos + vec2(a_off, 0.0), 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nin float v_off;\nout vec4 o;\nvoid main(){ o = vec4(v_off, 0.0, 1.0 - v_off, 1.0); }\n",
    );
    let pos = engine.attrib_location(program, "a_pos") as u32;
    let off = engine.attrib_location(program, "a_off") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    engine.bind_buffer(0x8892, offsets);
    engine.vertex_attrib_pointer(off, 1, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(off);
    engine.vertex_attrib_divisor(off, 1);
    engine.bind_vertex_array(0);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_arrays_instanced(4, 0, 3, 2);
    let untouched = engine.read_rgba(0, 0, 2, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      untouched,
      vec![0, 0, 0, 255, 0, 0, 0, 255],
      "vao unbound {untouched:?}"
    );
    engine.bind_vertex_array(vao);
    engine.draw_arrays_instanced(4, 0, 3, 2);
    let instanced = engine.read_rgba(0, 0, 2, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      &instanced[0..4],
      &[0, 0, 255, 255],
      "instance0 {instanced:?} err {}",
      engine.error()
    );
    assert_eq!(
      &instanced[4..8],
      &[255, 0, 0, 255],
      "instance1 {instanced:?}"
    );
    engine.vertex_attrib_divisor(off, 2);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_arrays_instanced(4, 0, 3, 2);
    let doubled = engine.read_rgba(0, 0, 2, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      &doubled[0..4],
      &[0, 0, 255, 255],
      "divisor2 {doubled:?} err {}",
      engine.error()
    );
    assert_eq!(
      &doubled[4..8],
      &[0, 0, 0, 255],
      "divisor2 other {doubled:?}"
    );
    engine.vertex_attrib_divisor(off, 0);
    engine.disable_vertex_attrib(off);

    let block = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nlayout(std140) uniform Block { vec4 u_color; };\nout vec4 o;\nvoid main(){ o = u_color; }\n",
    );
    let pos = engine.attrib_location(block, "a_pos") as u32;
    engine.bind_buffer(0x8892, positions);
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    assert_eq!(engine.uniform_block_index(block, "Block"), 0);
    let mut bytes = vec![0u8; 512];
    bytes[0..16].copy_from_slice(&f32_bytes(&[1.0, 0.0, 0.0, 1.0]));
    bytes[256..272].copy_from_slice(&f32_bytes(&[0.0, 0.0, 1.0, 1.0]));
    let uniform = engine.create_buffer();
    engine.bind_buffer(0x8A11, uniform);
    engine.buffer_data(0x8A11, &bytes);
    engine.bind_buffer_range(0x8A11, 0, uniform, 256, 256);
    engine.viewport(0, 0, 2, 2);
    engine.draw_arrays(4, 0, 3);
    let from_range = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      from_range,
      vec![0, 0, 255, 255],
      "ubo {from_range:?} err {}",
      engine.error()
    );

    let volume = engine.create_texture();
    engine.bind_texture(0x806F, volume);
    engine.tex_parameteri(0x806F, 0x2801, 0x2600);
    engine.tex_parameteri(0x806F, 0x2800, 0x2600);
    let mut voxels = vec![255, 0, 0, 255];
    voxels.extend_from_slice(&[0, 0, 255, 255]);
    engine.tex_image_3d(0x806F, 0, [1, 1, 2], 0x1908, &voxels);
    engine.tex_sub_image_3d(
      0x806F,
      0,
      [0, 0, 0],
      [1, 1, 1],
      0x1908,
      &[255, 0, 0, 255],
    );
    let solid = engine.create_buffer();
    engine.bind_buffer(0x8892, solid);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let sampled = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nuniform mediump sampler3D u_tex;\nuniform float u_z;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec3(0.5, 0.5, u_z)); }\n",
    );
    let pos = engine.attrib_location(sampled, "a_pos") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    let z = engine.uniform_location(sampled, "u_z");
    engine.uniform_f(z, 1, &[0.25]);
    engine.draw_arrays(4, 0, 3);
    let near = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      near,
      vec![255, 0, 0, 255],
      "slice0 {near:?} err {}",
      engine.error()
    );
    engine.uniform_f(z, 1, &[0.75]);
    engine.draw_arrays(4, 0, 3);
    let far = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      far,
      vec![0, 0, 255, 255],
      "slice1 {far:?} err {}",
      engine.error()
    );

    let left = engine.create_texture();
    let right = engine.create_texture();
    engine.bind_texture(0x0DE1, left);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[0; 4]);
    engine.bind_texture(0x0DE1, right);
    engine.tex_image_2d(0x0DE1, 0, [1, 1], 0x1908, &[0; 4]);
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, fbo);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, left, 0);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE1, 0x0DE1, right, 0);
    engine.draw_buffers(&[0x8CE0, 0x8CE1]);
    assert_eq!(
      engine.check_framebuffer_status(0x8D40),
      0x8CD5,
      "mrt status {}",
      engine.error()
    );
    engine.viewport(0, 0, 1, 1);
    let _split = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\nvoid main(){ o0 = vec4(1.0, 0.0, 0.0, 1.0); o1 = vec4(0.0, 1.0, 0.0, 1.0); }\n",
    );
    let pos = engine.attrib_location(_split, "a_pos") as u32;
    engine.bind_buffer(0x8892, solid);
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    engine.draw_arrays(4, 0, 3);
    assert_eq!(engine.error(), 0, "mrt draw");
    engine.bind_framebuffer(0x8D40, 0);
    engine.viewport(0, 0, 2, 1);
    engine.bind_texture(0x0DE1, left);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    let _sample = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nout vec4 o;\nvoid main(){ o = texture(u_tex, vec2(0.5)); }\n",
    );
    let pos = engine.attrib_location(_sample, "a_pos") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    engine.draw_arrays(4, 0, 3);
    let mrt0 = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      mrt0,
      vec![255, 0, 0, 255],
      "mrt0 {mrt0:?} err {}",
      engine.error()
    );
    engine.bind_texture(0x0DE1, right);
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
    engine.draw_arrays(4, 0, 3);
    let mrt1 = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      mrt1,
      vec![0, 255, 0, 255],
      "mrt1 {mrt1:?} err {}",
      engine.error()
    );

    let mut webgl1 = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    assert_eq!(webgl1.create_vertex_array(), 0);
    assert_ne!(webgl1.error(), 0);
    webgl1.tex_storage_2d(0x0DE1, 1, 0x8058, [1, 1]);
    assert_ne!(webgl1.error(), 0);
    webgl1.tex_image_3d(0x806F, 0, [1, 1, 1], 0x1908, &[0; 4]);
    assert_ne!(webgl1.error(), 0);
    webgl1.bind_buffer_base(0x8A11, 0, 0);
    assert_ne!(webgl1.error(), 0);
  }

  #[test]
  fn buffer_keeps_its_first_target() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    assert_eq!(engine.error(), 0);
    engine.bind_buffer(0x8892, 0);
    assert_eq!(engine.error(), 0);
    engine.bind_buffer(0x8893, buffer);
    assert_ne!(engine.error(), 0);
    let other = engine.create_buffer();
    engine.bind_buffer(0x8893, other);
    assert_eq!(engine.error(), 0);
    engine.bind_buffer(0x8892, other);
    assert_ne!(engine.error(), 0);
  }

  #[test]
  fn bind_buffer_base_keeps_the_indexed_uniform() {
    let mut engine = Engine::create(2, 2, 1, Attrs::default()).expect("gpu");
    let positions = engine.create_buffer();
    engine.bind_buffer(0x8892, positions);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#version 300 es\nprecision mediump float;\nlayout(std140) uniform Block { vec4 u_color; };\nout vec4 o;\nvoid main(){ o = u_color; }\n",
    );
    let pos = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(pos);
    engine.uniform_block_binding(program, 0, 0);
    let green = engine.create_buffer();
    let red = engine.create_buffer();
    engine.bind_buffer_base(0x8A11, 0, green);
    engine.buffer_data(0x8A11, &f32_bytes(&[0.0, 1.0, 0.0, 1.0]));
    assert_eq!(engine.error(), 0, "green store");
    engine.bind_buffer(0x8A11, red);
    engine.buffer_data(0x8A11, &f32_bytes(&[1.0, 0.0, 0.0, 1.0]));
    assert_eq!(engine.error(), 0, "red store");
    assert!(
      matches!(
        engine.indexed_parameter(0x8A28, 0),
        crate::draw::IndexedParameter::Buffer(id) if id == green
      ),
      "indexed slot"
    );
    engine.viewport(0, 0, 2, 2);
    engine.draw_arrays(4, 0, 3);
    let pixel = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      pixel,
      vec![0, 255, 0, 255],
      "indexed green {pixel:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn get_buffer_sub_data_past_the_buffer_is_invalid_value() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &[0; 36]);
    assert_eq!(engine.error(), 0);
    let bytes = engine.read_buffer_bytes(0x8892, 0, 36).expect("fit");
    assert_eq!(bytes.len(), 36);
    assert!(engine.read_buffer_bytes(0x8892, 0, 40).is_none());
    assert_eq!(engine.error(), INVALID_VALUE, "longer view");
    assert!(engine.read_buffer_bytes(0x8892, 8, 32).is_none());
    assert_eq!(engine.error(), INVALID_VALUE, "offset plus length");
    assert!(engine.read_buffer_bytes(0x8892, 37, 36).is_none());
    assert_eq!(engine.error(), INVALID_VALUE, "offset past the end");
    assert!(engine.read_buffer_bytes(0x8892, 1, 36).is_none());
    assert_eq!(engine.error(), INVALID_VALUE, "offset one");
    engine.bind_buffer(0x8892, 0);
    assert!(engine.read_buffer_bytes(0x8892, 0, 4).is_none());
    assert_eq!(engine.error(), INVALID_OPERATION, "unbound");
  }

  #[test]
  fn vertex_attrib_pointer_keeps_a_zero_offset_without_a_buffer() {
    use crate::draw::AttribValue;

    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.vertex_attrib_pointer(0, 1, 0x1406, false, 0, 0);
    assert_eq!(engine.error(), 0);
    assert!(matches!(
      engine.vertex_attrib(0, 0x8623),
      Ok(AttribValue::Number(1))
    ));
    engine.vertex_attrib_pointer(0, 1, 0x1406, false, 0, 4);
    assert_ne!(engine.error(), 0);
    engine.vertex_attrib_pointer(0, 1, 0x1404, false, 0, 0);
    assert_ne!(engine.error(), 0);
    engine.vertex_attrib_pointer(0, 1, 0x1406, false, 256, 0);
    assert_ne!(engine.error(), 0);
    engine.vertex_attrib_pointer(0, 1, 0x1406, false, 0, -8_000_000_000);
    assert_eq!(engine.error(), 0x0501);
    assert_eq!(engine.vertex_attrib_offset(0, 0x8645), 0);
    engine.vertex_attrib_pointer(
      0,
      1,
      0x1406,
      false,
      0,
      i64::from(i32::MAX) + 1,
    );
    assert_eq!(engine.error(), 0x0501);
    engine.vertex_attrib_i_pointer(0, 1, 0x1404, 0, -8_000_000_000);
    assert_eq!(engine.error(), 0x0501);

    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    engine.vertex_attrib_4f(0, [0.0, 1.0, 2.0, 3.0]);
    let array = engine.create_vertex_array();
    engine.bind_vertex_array(array);
    assert_eq!(engine.error(), 0);
    assert!(matches!(
      engine.vertex_attrib(0, 0x8626),
      Ok(AttribValue::Current(current))
        if current.bits == [0.0f32, 1.0, 2.0, 3.0].map(f32::to_bits)
          && current.class == crate::draw::AttribClass::Float
    ));
  }

  #[test]
  fn read_buffer_does_not_change_completeness() {
    let mut engine = Engine::create(2, 2, 2, Attrs::default()).expect("gpu");
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, renderbuffer);
    engine.renderbuffer_storage(0x8D41, 0x8058, 2, 2);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, renderbuffer);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.draw_buffers(&[0, 0x8CE1]);
    engine.read_buffer(0x8CE1);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    assert_eq!(engine.read_source(), 0x8CE1);
  }

  #[test]
  fn read_buffer_reads_its_attachment() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    let first = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, first);
    engine.renderbuffer_storage(0x8D41, 0x8058, 1, 1);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, first);
    let second = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, second);
    engine.renderbuffer_storage(0x8D41, 0x8058, 1, 1);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE1, 0x8D41, second);
    engine.draw_buffers(&[0, 0x8CE1]);
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.read_buffer(0x8CE1);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 255, 0, 255], "err {}", engine.error());
    let past = 0x8CE0 + engine.max_color_attachments;
    engine.read_buffer(past);
    assert_eq!(engine.error(), INVALID_OPERATION);
    assert_eq!(engine.read_source(), 0x8CE1);
  }

  #[test]
  fn default_framebuffer_accepts_back() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    engine.draw_buffers(&[0x0405]);
    assert_eq!(engine.error(), 0);
    engine.draw_buffers(&[0x8CE0]);
    assert_ne!(engine.error(), 0);
  }

  #[test]
  fn draw_buffer_state_is_stored() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.caps.draw_buffers = true;
    assert_eq!(engine.color_draw_buffer(0), 0x0405);
    engine.draw_buffers(&[0]);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.color_draw_buffer(0), 0);
    engine.draw_buffers(&[0x0405]);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.color_draw_buffer(0), 0x0405);
    engine.draw_buffers(&[]);
    assert_eq!(engine.error(), 0x0502);
    assert_eq!(engine.color_draw_buffer(0), 0x0405);
    engine.draw_buffers(&[0, 0]);
    assert_eq!(engine.error(), 0x0502);
    assert_eq!(engine.color_draw_buffer(0), 0x0405);
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    assert_eq!(engine.color_draw_buffer(0), 0x8CE0);
    assert_eq!(engine.color_draw_buffer(1), 0);
    engine.draw_buffers(&[0, 0x8CE1]);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.color_draw_buffer(0), 0);
    assert_eq!(engine.color_draw_buffer(1), 0x8CE1);
    engine.bind_framebuffer(0x8D40, 0);
    assert_eq!(engine.color_draw_buffer(0), 0x0405);
    engine.bind_framebuffer(0x8D40, framebuffer);
    engine.delete_framebuffer(framebuffer);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.color_draw_buffer(0), 0x0405);
  }

  #[test]
  fn depth24_renderbuffer_completes_a_framebuffer() {
    let mut engine = Engine::create(2, 2, 2, Attrs::default()).expect("gpu");
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    let color = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, color);
    engine.renderbuffer_storage(0x8D41, 0x8058, 2, 2);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, color);
    let depth = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, depth);
    engine.renderbuffer_storage(0x8D41, 0x81A6, 2, 2);
    assert_eq!(engine.error(), 0, "DEPTH_COMPONENT24");
    engine.framebuffer_renderbuffer(0x8D40, 0x8D00, 0x8D41, depth);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    assert_eq!(engine.error(), 0);
  }

  #[test]
  fn mat4_instance_attribute_draws() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let program = link_pair(
      &mut engine,
      "#version 300 es\nin vec2 position;\nin mat4 instanceMatrix;\nvoid main() {\n  gl_Position = instanceMatrix * vec4(position, 0.0, 1.0);\n}\n",
      "#version 300 es\nprecision mediump float;\nout vec4 color;\nvoid main() { color = vec4(1.0, 0.0, 0.0, 1.0); }\n",
    );
    assert_eq!(engine.attrib_location(program, "position"), 0);
    assert_eq!(engine.attrib_location(program, "instanceMatrix"), 1);
    let positions = engine.create_buffer();
    engine.bind_buffer(0x8892, positions);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let matrices = engine.create_buffer();
    engine.bind_buffer(0x8892, matrices);
    engine.buffer_data(
      0x8892,
      &f32_bytes(&[
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0,
        0.0, 1.0,
      ]),
    );
    let position = engine.attrib_location(program, "position") as u32;
    engine.bind_buffer(0x8892, positions);
    engine.vertex_attrib_pointer(position, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(position);
    let matrix = engine.attrib_location(program, "instanceMatrix") as u32;
    engine.bind_buffer(0x8892, matrices);
    for column in 0..4 {
      let location = matrix + column;
      engine.vertex_attrib_pointer(
        location,
        4,
        0x1406,
        false,
        64,
        column as i64 * 16,
      );
      engine.enable_vertex_attrib(location);
      engine.vertex_attrib_divisor(location, 1);
    }
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    engine.draw_arrays_instanced(4, 0, 3, 1);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      pixels,
      vec![255, 0, 0, 255],
      "instanced mat4 {pixels:?} err {}",
      engine.error()
    );
  }

  #[test]
  fn deleted_buffer_stays_on_an_unbound_vertex_array() {
    use crate::draw::AttribValue;

    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let kept = engine.create_vertex_array();
    assert!(!engine.has_vertex_array(kept));
    engine.bind_vertex_array(kept);
    assert!(engine.has_vertex_array(kept));
    let buffer = engine.create_buffer();
    assert!(!engine.has_buffer(buffer));
    engine.bind_buffer(0x8892, buffer);
    assert!(engine.has_buffer(buffer));
    engine.buffer_data(0x8892, &[1, 2, 3, 4, 5, 6, 7, 8]);
    engine.enable_vertex_attrib(0);
    engine.vertex_attrib_pointer(0, 2, 0x1406, false, 0, 0);

    let bound = engine.create_vertex_array();
    engine.bind_vertex_array(bound);
    assert!(engine.has_vertex_array(bound));
    engine.bind_buffer(0x8892, buffer);
    engine.enable_vertex_attrib(0);
    engine.vertex_attrib_pointer(0, 2, 0x1406, false, 0, 0);
    engine.delete_buffer(buffer);
    assert!(!engine.has_buffer(buffer));
    assert!(matches!(
      engine.vertex_attrib(0, 0x889F),
      Ok(AttribValue::Buffer(0))
    ));
    engine.delete_buffer(buffer);
    engine.bind_vertex_array(kept);
    assert!(matches!(
      engine.vertex_attrib(0, 0x889F),
      Ok(AttribValue::Buffer(id)) if id == buffer
    ));
    engine.delete_vertex_array(kept);
    engine.bind_buffer(0x8892, buffer);
    assert_ne!(engine.error(), 0);
  }

  #[test]
  fn deleted_attachment_stays_on_an_unbound_framebuffer() {
    let mut engine = Engine::create(1, 2, 2, Attrs::default()).expect("gpu");
    let bound = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, bound);
    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, renderbuffer);
    engine.renderbuffer_storage(0x8D41, 0x8056, 2, 2);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, renderbuffer);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.delete_renderbuffer(renderbuffer);
    assert_eq!(engine.renderbuffer_binding(), 0);
    assert!(!engine.has_renderbuffer(renderbuffer));
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD0),
      crate::fbo::AttachmentQuery::Int(0)
    ));
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Error
    ));
    assert_eq!(engine.error(), INVALID_ENUM);
    assert_ne!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), INVALID_FRAMEBUFFER_OPERATION);
    engine.bind_renderbuffer(0x8D41, renderbuffer);
    assert_eq!(engine.error(), INVALID_OPERATION);

    let kept = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, kept);
    let color = engine.create_renderbuffer();
    engine.bind_renderbuffer(0x8D41, color);
    engine.renderbuffer_storage(0x8D41, 0x8056, 2, 2);
    engine.framebuffer_renderbuffer(0x8D40, 0x8CE0, 0x8D41, color);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5, "rgba4");
    engine.bind_framebuffer(0x8D40, 0);
    engine.delete_renderbuffer(color);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.renderbuffer_binding(), 0);
    assert!(!engine.has_renderbuffer(color));
    engine.bind_framebuffer(0x8D40, kept);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Renderbuffer(id) if id == color
    ));
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 255, 0, 255], "err {}", engine.error());
    engine.delete_renderbuffer(color);
    assert_eq!(engine.error(), 0);
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Renderbuffer(id) if id == color
    ));
    engine.bind_renderbuffer(0x8D41, color);
    assert_eq!(engine.error(), INVALID_OPERATION);

    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], RGBA, &[0; 16]);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.bind_framebuffer(0x8D40, 0);
    engine.delete_texture(texture);
    assert_eq!(engine.texture_binding(0x0DE1), 0);
    assert!(!engine.has_texture(texture));
    engine.bind_framebuffer(0x8D40, framebuffer);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Texture(id) if id == texture
    ));
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixels = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 255, 0, 255], "err {}", engine.error());
    engine.delete_texture(texture);
    assert_eq!(engine.error(), 0);
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Texture(id) if id == texture
    ));
    engine.bind_texture(0x0DE1, texture);
    assert_eq!(engine.error(), INVALID_OPERATION);

    let attached = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, attached);
    let live = engine.create_texture();
    engine.bind_texture(0x0DE1, live);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], RGBA, &[0; 16]);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, live, 0);
    engine.delete_texture(live);
    assert_eq!(engine.texture_binding(0x0DE1), 0);
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD0),
      crate::fbo::AttachmentQuery::Int(0)
    ));
    assert!(matches!(
      engine.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Error
    ));
    assert_eq!(engine.error(), INVALID_ENUM);
    assert_ne!(engine.check_framebuffer_status(0x8D40), 0x8CD5);

    let mut webgl2 = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let empty = webgl2.create_framebuffer();
    webgl2.bind_framebuffer(0x8D40, empty);
    assert!(matches!(
      webgl2.framebuffer_attachment_parameter(0x8D40, 0x8CE0, 0x8CD1),
      crate::fbo::AttachmentQuery::Null
    ));
    assert_eq!(webgl2.error(), 0);
  }

  #[test]
  fn delete_status_reports_an_object_that_is_still_used() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let shader = engine.create_shader(0x8B31);
    let holder = engine.create_program();
    engine.attach_shader(holder, shader);
    assert_eq!(engine.shader_parameter(shader, 0x8B80), Some(0));
    engine.delete_shader(shader);
    assert_eq!(engine.error(), 0);
    assert!(engine.has_shader(shader));
    assert_eq!(engine.shader_parameter(shader, 0x8B80), Some(1));
    engine.detach_shader(holder, shader);
    assert!(!engine.has_shader(shader));

    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n",
    );
    assert_eq!(engine.program_parameter(program, 0x8B80), Some(0));
    engine.delete_program(program);
    assert_eq!(engine.error(), 0);
    assert!(engine.has_program(program));
    assert_eq!(engine.program_parameter(program, 0x8B80), Some(1));
    engine.use_program(0);
    assert_eq!(engine.error(), 0);
    assert!(!engine.has_program(program));
  }

  #[test]
  fn default_transform_feedback_binding_is_empty() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    assert_eq!(engine.bound_feedback_key(), 0);
    engine.delete_transform_feedback(0);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.bound_feedback_key(), 0);

    let feedback = engine.create_transform_feedback();
    assert!(!engine.has_transform_feedback(feedback));
    engine.bind_transform_feedback(0x8E22, feedback);
    assert_eq!(engine.error(), 0);
    assert!(engine.has_transform_feedback(feedback));
    assert_eq!(engine.bound_feedback_key(), feedback);
    engine.bind_transform_feedback(0x8E22, 0);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.bound_feedback_key(), 0);
    assert!(engine.has_transform_feedback(feedback));

    engine.bind_transform_feedback(0x8E22, feedback);
    engine.delete_transform_feedback(feedback);
    assert_eq!(engine.error(), 0);
    assert!(!engine.has_transform_feedback(feedback));
    assert_eq!(engine.bound_feedback_key(), 0);
    engine.bind_transform_feedback(0x8E22, feedback);
    assert_eq!(engine.error(), INVALID_OPERATION);
    assert_eq!(engine.bound_feedback_key(), 0);
  }

  #[test]
  fn uniform_buffer_range_size_need_not_match_the_alignment() {
    let mut engine = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let buffer = engine.create_buffer();
    // 0x8A34 is the UNIFORM_BUFFER_OFFSET_ALIGNMENT enum, not a multiple of 256.
    engine.bind_buffer_range(0x8A11, 0, buffer, 0, 0x8A34);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.fixed_state().uniform_buffer, buffer);
    engine.delete_buffer(buffer);
    assert_eq!(engine.error(), 0);
    assert!(!engine.has_buffer(buffer));
    assert_eq!(engine.fixed_state().uniform_buffer, 0);
    engine.bind_buffer_range(0x8A11, 0, buffer, 0, 0x8A34);
    assert_eq!(engine.error(), INVALID_OPERATION);
    assert_eq!(engine.fixed_state().uniform_buffer, 0);

    let live = engine.create_buffer();
    engine.bind_buffer_range(0x8A11, 0, live, 4, 256);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert_eq!(engine.fixed_state().uniform_buffer, 0);
    engine.bind_buffer_range(0x8A11, 0, live, 256, 4);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.fixed_state().uniform_buffer, live);
  }

  #[test]
  fn webgl1_extensions_stay_off_until_enabled() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    engine.draw_elements(4, 1, 0x1405, 0);
    assert_eq!(engine.error(), INVALID_ENUM);
    assert!(engine.enable_extension("OES_element_index_uint"));
    engine.draw_elements(4, 1, 0x1405, 0);
    assert_eq!(engine.error(), INVALID_OPERATION);

    engine.blend_equation(0x8007);
    assert_eq!(engine.error(), INVALID_ENUM);
    assert!(engine.enable_extension("EXT_blend_minmax"));
    engine.blend_equation(0x8007);
    assert_eq!(engine.error(), 0);

    assert_eq!(engine.create_vertex_array(), 0);
    assert_ne!(engine.error(), 0);
    assert!(engine.enable_extension("OES_vertex_array_object"));
    assert_ne!(engine.create_vertex_array(), 0);
    assert_eq!(engine.error(), 0);

    engine.draw_arrays_instanced(4, 0, 3, 2);
    assert_eq!(engine.error(), INVALID_OPERATION);
    assert!(engine.enable_extension("ANGLE_instanced_arrays"));
    engine.vertex_attrib_divisor(0, 1);
    assert_eq!(engine.error(), 0);
    engine.vertex_attrib_divisor(0, 2);
    assert_eq!(engine.error(), 0);
  }

  #[test]
  fn mip_level_stays_invalid_until_the_extension() {
    let mut engine = Engine::create(1, 4, 4, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [4, 4], RGBA, &[0u8; 64]);
    engine.tex_image_2d(0x0DE1, 1, [2, 2], RGBA, &[0u8; 16]);
    assert_eq!(engine.error(), 0);
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 1);
    assert_eq!(engine.error(), INVALID_VALUE);
    assert!(engine.enable_extension("OES_fbo_render_mipmap"));
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 1);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.clear_color(1.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    let pixels = engine
      .read_rgba(0, 0, 2, 2, RGBA, UNSIGNED_BYTE)
      .expect("mip read");
    assert_eq!(
      pixels,
      [255, 0, 0, 255].repeat(4),
      "mip err {}",
      engine.error()
    );

    let mut webgl2 = Engine::create(2, 2, 2, Attrs::default()).expect("gpu");
    let texture = webgl2.create_texture();
    webgl2.bind_texture(0x0DE1, texture);
    webgl2.tex_image_2d(0x0DE1, 0, [4, 4], RGBA, &[0u8; 64]);
    webgl2.tex_image_2d(0x0DE1, 1, [2, 2], RGBA, &[0u8; 16]);
    let framebuffer = webgl2.create_framebuffer();
    webgl2.bind_framebuffer(0x8D40, framebuffer);
    webgl2.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, texture, 1);
    assert_eq!(webgl2.error(), 0);
    // ES 3.0 §4.4.4.2: a level other than the base needs a mipmap-complete
    // texture.
    assert_eq!(webgl2.check_framebuffer_status(0x8D40), 0x8CD6);
    webgl2.tex_image_2d(0x0DE1, 2, [1, 1], RGBA, &[0u8; 4]);
    assert_eq!(webgl2.check_framebuffer_status(0x8D40), 0x8CD5);
    webgl2.hint(0x8B8B, 0x1101);
    assert_eq!(webgl2.error(), 0);
    assert_eq!(webgl2.derivative_hint, 0x1101);
    let shader = webgl2.create_shader(0x8B30);
    webgl2.shader_source(
      shader,
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(dFdx(1.0), 0.0, 0.0, 1.0); }\n",
    );
    webgl2.compile_shader(shader);
    assert!(
      webgl2.shader_compiled(shader),
      "{}",
      webgl2.shader_log(shader)
    );
  }

  #[test]
  fn frag_depth_blocks_a_later_fragment() {
    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let blocked = "precision mediump float;\nvoid main(){ gl_FragColor = vec4(dFdx(1.0), 0.0, 0.0, 1.0); }\n";
    let shader = engine.create_shader(0x8B30);
    engine.shader_source(shader, blocked);
    engine.compile_shader(shader);
    assert!(!engine.shader_compiled(shader));
    engine.hint(0x8B8B, 0x1102);
    assert_eq!(engine.error(), INVALID_ENUM);
    assert!(engine.enable_extension("OES_standard_derivatives"));
    assert!(!engine.shader_compiled(shader), "compile stays failed");
    engine.compile_shader(shader);
    assert!(!engine.shader_compiled(shader), "directive still required");
    engine.shader_source(
      shader,
      "#extension GL_OES_standard_derivatives : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(dFdx(1.0), 0.0, 0.0, 1.0); }\n",
    );
    engine.compile_shader(shader);
    assert!(
      engine.shader_compiled(shader),
      "{}",
      engine.shader_log(shader)
    );
    engine.hint(0x8B8B, 0x1102);
    assert_eq!(engine.error(), 0);
    assert_eq!(engine.derivative_hint, 0x1102);

    let early = engine.create_shader(0x8B30);
    engine.shader_source(
      early,
      "#extension GL_EXT_frag_depth : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); gl_FragDepthEXT = 0.2; }\n",
    );
    engine.compile_shader(early);
    assert!(!engine.shader_compiled(early));
    assert!(engine.enable_extension("EXT_frag_depth"));
    engine.compile_shader(early);
    assert!(
      engine.shader_compiled(early),
      "{}",
      engine.shader_log(early)
    );

    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    engine.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#extension GL_EXT_frag_depth : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); gl_FragDepthEXT = 0.2; }\n",
    );
    let attrib = engine.attrib_location(program, "a_pos") as u32;
    engine.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    engine.enable_vertex_attrib(attrib);
    engine.clear_color(0.0, 0.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT | DEPTH_BUFFER_BIT);
    engine.enable(0x0B71);
    engine.depth_func(0x0201);
    engine.draw_arrays(4, 0, 3);
    let farther = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nuniform float u_z;\nvoid main(){ gl_Position = vec4(a_pos, u_z, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 0.0, 1.0, 1.0); }\n",
    );
    let depth = engine.uniform_location(farther, "u_z");
    engine.uniform_f(depth, 1, &[-0.2]);
    engine.draw_arrays(4, 0, 3);
    let kept = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(kept, vec![255, 0, 0, 255], "depth err {}", engine.error());
    let closer = link_pair(
      &mut engine,
      "attribute vec2 a_pos;\nuniform float u_z;\nvoid main(){ gl_Position = vec4(a_pos, u_z, 1.0); }\n",
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
    );
    let closer_depth = engine.uniform_location(closer, "u_z");
    engine.uniform_f(closer_depth, 1, &[-0.7]);
    engine.draw_arrays(4, 0, 3);
    let passed = engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(
      passed,
      vec![0, 255, 0, 255],
      "closer err {}",
      engine.error()
    );

    let mut flat = Engine::create(
      1,
      1,
      1,
      Attrs {
        depth: false,
        ..Attrs::default()
      },
    )
    .expect("gpu");
    assert!(flat.enable_extension("EXT_frag_depth"));
    let buffer = flat.create_buffer();
    flat.bind_buffer(0x8892, buffer);
    flat.buffer_data(0x8892, &f32_bytes(&[-1.0, -1.0, 3.0, -1.0, -1.0, 3.0]));
    let program = link_pair(
      &mut flat,
      "attribute vec2 a_pos;\nvoid main(){ gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      "#extension GL_EXT_frag_depth : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); gl_FragDepthEXT = 0.2; }\n",
    );
    let attrib = flat.attrib_location(program, "a_pos") as u32;
    flat.vertex_attrib_pointer(attrib, 2, 0x1406, false, 0, 0);
    flat.enable_vertex_attrib(attrib);
    flat.draw_arrays(4, 0, 3);
    let pixels = flat.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap();
    assert_eq!(pixels, vec![0, 255, 0, 255], "no depth {}", flat.error());
  }

  fn nearest(engine: &mut Engine) {
    engine.tex_parameteri(0x0DE1, 0x2801, 0x2600);
    engine.tex_parameteri(0x0DE1, 0x2800, 0x2600);
  }

  fn sample_bound(engine: &mut Engine, fragment: &str) -> Vec<u8> {
    let buffer = engine.create_buffer();
    engine.bind_buffer(0x8892, buffer);
    let mut bytes = Vec::new();
    for (x, y, u, v) in [
      (-1.0, -1.0, 0.0, 0.0),
      (1.0, -1.0, 1.0, 0.0),
      (-1.0, 1.0, 0.0, 1.0),
      (1.0, 1.0, 1.0, 1.0),
    ] {
      bytes.extend(f32_bytes(&[x, y, u, v]));
    }
    engine.buffer_data(0x8892, &bytes);
    let indices = engine.create_buffer();
    engine.bind_buffer(0x8893, indices);
    engine.buffer_data(0x8893, &[0, 1, 2, 2, 1, 3]);
    let program = link_pair(
      engine,
      "attribute vec2 a_pos;\nattribute vec2 a_uv;\nvarying vec2 v_uv;\nvoid main(){ v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }\n",
      fragment,
    );
    let pos = engine.attrib_location(program, "a_pos") as u32;
    let uv = engine.attrib_location(program, "a_uv") as u32;
    engine.vertex_attrib_pointer(pos, 2, 0x1406, false, 16, 0);
    engine.vertex_attrib_pointer(uv, 2, 0x1406, false, 16, 8);
    engine.enable_vertex_attrib(pos);
    engine.enable_vertex_attrib(uv);
    engine.draw_elements(4, 6, 0x1401, 0);
    engine.read_rgba(0, 0, 1, 1, RGBA, UNSIGNED_BYTE).unwrap()
  }

  #[test]
  fn half_float_srgb_and_float_textures() {
    use crate::texture::TexEncoding;

    let mut engine = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    nearest(&mut engine);
    let half_red = [0x00, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3c];
    engine.tex_image_2d_encoded(
      0x0DE1,
      0,
      [1, 1],
      TexEncoding {
        internal: RGBA,
        format: RGBA,
        type_: 0x8D61,
      },
      &half_red,
    );
    assert_eq!(engine.error(), INVALID_OPERATION, "half before");
    assert!(engine.enable_extension("OES_texture_half_float"));
    engine.tex_image_2d_encoded(
      0x0DE1,
      0,
      [1, 1],
      TexEncoding {
        internal: RGBA,
        format: RGBA,
        type_: 0x8D61,
      },
      &half_red,
    );
    assert_eq!(engine.error(), 0, "half upload");
    let sampled = sample_bound(
      &mut engine,
      "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
    );
    assert_eq!(sampled, vec![255, 0, 0, 255], "half {sampled:?}");

    let srgb = engine.create_texture();
    engine.bind_texture(0x0DE1, srgb);
    nearest(&mut engine);
    engine.tex_image_2d_encoded(
      0x0DE1,
      0,
      [1, 1],
      TexEncoding {
        internal: 0x8C42,
        format: RGBA,
        type_: UNSIGNED_BYTE,
      },
      &[188, 0, 0, 255],
    );
    assert_eq!(engine.error(), INVALID_ENUM, "srgb before");
    assert!(engine.enable_extension("EXT_sRGB"));
    engine.tex_image_2d_encoded(
      0x0DE1,
      0,
      [1, 1],
      TexEncoding {
        internal: 0x8C42,
        format: RGBA,
        type_: UNSIGNED_BYTE,
      },
      &[188, 0, 0, 255],
    );
    assert_eq!(engine.error(), 0, "srgb upload");
    let encoded = sample_bound(
      &mut engine,
      "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
    );
    assert!(
      (110..=150).contains(&encoded[0]) && encoded[0] != 188,
      "srgb {encoded:?}"
    );
    assert_eq!(&encoded[1..], &[0, 0, 255]);

    let wide = engine.create_texture();
    engine.bind_texture(0x0DE1, wide);
    nearest(&mut engine);
    let mut red_two = [0u8; 16];
    red_two[0..4].copy_from_slice(&2.0f32.to_le_bytes());
    red_two[12..16].copy_from_slice(&1.0f32.to_le_bytes());
    if engine.float32_filterable {
      assert!(engine.enable_extension("OES_texture_float"));
      engine.tex_image_2d_encoded(
        0x0DE1,
        0,
        [1, 1],
        TexEncoding {
          internal: RGBA,
          format: RGBA,
          type_: 0x1406,
        },
        &red_two,
      );
      assert_eq!(engine.error(), 0, "float upload");
      let scaled = sample_bound(
        &mut engine,
        "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv) * 0.25; }\n",
      );
      assert!(
        (120..=135).contains(&scaled[0]),
        "float stayed above 1: {scaled:?}"
      );
    } else {
      assert!(!engine.enable_extension("OES_texture_float"));
    }

    let target = engine.create_texture();
    engine.bind_texture(0x0DE1, target);
    nearest(&mut engine);
    engine.tex_image_2d_encoded(
      0x0DE1,
      0,
      [1, 1],
      TexEncoding {
        internal: RGBA,
        format: RGBA,
        type_: 0x8D61,
      },
      &half_red,
    );
    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(0x8D40, framebuffer);
    engine.framebuffer_texture_2d(0x8D40, 0x8CE0, 0x0DE1, target, 0);
    assert_eq!(engine.error(), 0, "attach");
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD6);
    assert!(engine.enable_extension("EXT_color_buffer_half_float"));
    assert_eq!(engine.check_framebuffer_status(0x8D40), 0x8CD5);
    engine.clear_color(0.0, 1.0, 0.0, 1.0);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), 0, "clear half");
    engine.bind_framebuffer(0x8D40, 0);
    let green = sample_bound(
      &mut engine,
      "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
    );
    assert_eq!(green, vec![0, 255, 0, 255], "fbo half {green:?}");

    let mut webgl2 = Engine::create(2, 1, 1, Attrs::default()).expect("gpu");
    let texture = webgl2.create_texture();
    webgl2.bind_texture(0x0DE1, texture);
    nearest(&mut webgl2);
    webgl2.tex_image_2d_encoded(
      0x0DE1,
      0,
      [1, 1],
      TexEncoding {
        internal: 0x881A,
        format: RGBA,
        type_: 0x140B,
      },
      &half_red,
    );
    assert_eq!(webgl2.error(), 0, "webgl2 half");
    let core = sample_bound(
      &mut webgl2,
      "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_uv;\nvoid main(){ gl_FragColor = texture2D(u_tex, v_uv); }\n",
    );
    assert_eq!(core, vec![255, 0, 0, 255], "webgl2 sample {core:?}");
  }
}

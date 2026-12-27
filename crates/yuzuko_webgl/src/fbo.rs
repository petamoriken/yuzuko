//! Framebuffer and renderbuffer objects.
//!
//! A bound draw framebuffer replaces the canvas color and depth targets
//! until it is unbound. Readback uses the read framebuffer.

use slotmap::{Key, KeyData};

use crate::engine::Engine;
use crate::objects::{KIND_RENDERBUFFER, KIND_TEXTURE};
use crate::texture::TexKey;

const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const INVALID_FRAMEBUFFER_OPERATION: u32 = 0x0506;

pub const FRAMEBUFFER: u32 = 0x8D40;
const RENDERBUFFER: u32 = 0x8D41;
const DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const READ_FRAMEBUFFER: u32 = 0x8CA8;
const COLOR_ATTACHMENT0: u32 = 0x8CE0;
const DEPTH_ATTACHMENT: u32 = 0x8D00;
const STENCIL_ATTACHMENT: u32 = 0x8D20;
const DEPTH_STENCIL_ATTACHMENT: u32 = 0x821A;
const NONE: u32 = 0;
pub const FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
const FRAMEBUFFER_INCOMPLETE_ATTACHMENT: u32 = 0x8CD6;
const FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT: u32 = 0x8CD7;
const FRAMEBUFFER_INCOMPLETE_DIMENSIONS: u32 = 0x8CD9;
const FRAMEBUFFER_INCOMPLETE_MULTISAMPLE: u32 = 0x8D56;
const FRAMEBUFFER_UNSUPPORTED: u32 = 0x8CDD;
/// WebGL 2 minimum. Requested counts from 1 through this value allocate it.
const MAX_SAMPLES: i32 = 4;

const RGBA4: u32 = 0x8056;
const RGB5_A1: u32 = 0x8057;
const RGB565: u32 = 0x8D62;
const DEPTH_COMPONENT16: u32 = 0x81A5;
const DEPTH_COMPONENT24: u32 = 0x81A6;
const STENCIL_INDEX8: u32 = 0x8D48;
const DEPTH_STENCIL: u32 = 0x84F9;
const RGB8: u32 = 0x8051;
const RGBA8: u32 = 0x8058;
const DEPTH24_STENCIL8: u32 = 0x88F0;
const SRGB8_ALPHA8: u32 = 0x8C43;
const RGBA16F: u32 = 0x881A;
const RGB16F: u32 = 0x881B;
const RGBA32F: u32 = 0x8814;
const RGB32F: u32 = 0x8815;

pub enum AttachmentQuery {
  Error,
  Null,
  Int(i32),
  Texture(u64),
  Renderbuffer(u64),
}

impl Framebuffer {
  /// Whether this framebuffer has the texture or renderbuffer attached.
  pub(crate) fn attaches(&self, texture: bool, id: u64) -> bool {
    attachment_list(self)
      .into_iter()
      .chain(self.points)
      .flatten()
      .any(|attachment| match attachment {
        Attachment::Texture { texture: key, .. } => {
          texture && key == crate::draw::key::<TexKey>(id)
        }
        Attachment::Renderbuffer(key) => {
          !texture && key == crate::draw::key::<RboKey>(id)
        }
      })
  }
}

fn attachment_list(framebuffer: &Framebuffer) -> [Option<Attachment>; 6] {
  [
    framebuffer.colors[0],
    framebuffer.colors[1],
    framebuffer.colors[2],
    framebuffer.colors[3],
    framebuffer.depth,
    framebuffer.stencil,
  ]
}

/// Both points hold the same renderbuffer or texture image.
fn same_object(left: Option<Attachment>, right: Option<Attachment>) -> bool {
  match (left, right) {
    (Some(left), Some(right)) => {
      attachment_image(left) == attachment_image(right)
    }
    _ => false,
  }
}

fn renderbuffer_color_sized(format: u32) -> u32 {
  match format {
    RGBA4 | RGB5_A1 | RGB565 | RGB8 | RGBA8 | SRGB8_ALPHA8 | RGBA16F
    | RGB16F | RGBA32F | RGB32F => format,
    _ => RGBA8,
  }
}

/// Component sizes of the texture the renderbuffer actually stores.
fn stored_sizes(format: u32) -> (i32, i32, i32, i32, i32, i32) {
  match format {
    RGB8 => (8, 8, 8, 0, 0, 0),
    RGBA4 | RGB5_A1 | RGB565 | RGBA8 | SRGB8_ALPHA8 => (8, 8, 8, 8, 0, 0),
    RGBA16F | RGB16F => (16, 16, 16, 16, 0, 0),
    RGBA32F | RGB32F => (32, 32, 32, 32, 0, 0),
    DEPTH_COMPONENT16 | DEPTH_COMPONENT24 => (0, 0, 0, 0, 24, 0),
    STENCIL_INDEX8 | DEPTH_STENCIL | DEPTH24_STENCIL8 => (0, 0, 0, 0, 24, 8),
    _ => (0, 0, 0, 0, 0, 0),
  }
}

slotmap::new_key_type! {
  pub struct FbKey;
  pub struct RboKey;
}

#[derive(Clone, Copy)]
enum Attachment {
  Texture {
    texture: TexKey,
    level: u32,
    /// Depth slice or array layer. A 2D attachment is 0.
    layer: u32,
  },
  Renderbuffer(RboKey),
}

pub struct Framebuffer {
  colors: [Option<Attachment>; 4],
  depth: Option<Attachment>,
  stencil: Option<Attachment>,
  /// WebGL 1 §6.6: `DEPTH_ATTACHMENT`, `STENCIL_ATTACHMENT`, and
  /// `DEPTH_STENCIL_ATTACHMENT` are three points. `depth` and `stencil` are
  /// the images they give. WebGL 2 leaves these empty.
  points: [Option<Attachment>; 3],
  draw_buffers: [u32; 4],
  read_buffer: u32,
  /// `isFramebuffer` stays false until the first successful bind.
  bound: bool,
}

impl Framebuffer {
  /// `depth` and `stencil` from the WebGL 1 points.
  fn sync_points(&mut self) {
    let [depth, stencil, both] = self.points;
    self.depth = both.or(depth);
    self.stencil = both.or(stencil);
  }
}

impl Default for Framebuffer {
  fn default() -> Self {
    Self {
      colors: [None, None, None, None],
      depth: None,
      stencil: None,
      points: [None; 3],
      draw_buffers: [COLOR_ATTACHMENT0, NONE, NONE, NONE],
      read_buffer: COLOR_ATTACHMENT0,
      bound: false,
    }
  }
}

pub struct Renderbuffer {
  width: u32,
  height: u32,
  format: u32,
  depth: bool,
  stencil: bool,
  /// OpenGL sample count. `0` is one wgpu sample. A positive count is the
  /// allocated count, which is `MAX_SAMPLES` for every request in `1..=4`.
  samples: u32,
  texture: Option<wgpu::Texture>,
  view: Option<wgpu::TextureView>,
  /// `isRenderbuffer` stays false until the first successful bind.
  bound: bool,
  /// Set by `deleteRenderbuffer`. `isRenderbuffer` is false. The image
  /// stays while an unbound framebuffer still attaches it.
  deleted: bool,
}

impl Renderbuffer {
  fn new() -> Self {
    Self {
      width: 0,
      height: 0,
      format: 0,
      depth: false,
      stencil: false,
      samples: 0,
      texture: None,
      view: None,
      bound: false,
      deleted: false,
    }
  }
}

pub(crate) struct ColorTarget {
  pub view: wgpu::TextureView,
  pub texture: wgpu::Texture,
  pub mip_level: u32,
  /// 3D depth slice or array layer. The canvas and a 2D image are 0.
  pub layer: u32,
  /// The slice a render pass writes when `view` is a 3D view.
  pub depth_slice: Option<u32>,
  /// A normalized format stored as binary16, such as `RGB10_A2`.
  pub normalized_half: bool,
  pub format: wgpu::TextureFormat,
  /// `false` for a drawing buffer created with `alpha: false` and for an
  /// attachment whose format has no alpha channel. The stored alpha stays 1.
  pub alpha: bool,
  /// The channels the format has, from 1 to 4. A missing channel stays 0,
  /// and a missing alpha stays 1.
  pub channels: u8,
}

pub(crate) struct PassImages {
  pub colors: Vec<Option<ColorTarget>>,
  pub depth: Option<wgpu::TextureView>,
  pub stencil: bool,
  /// `0` is `Depth24Plus`, `1` adds stencil, `2` is `Depth32Float`, `3` adds stencil.
  pub depth_format: u8,
  /// Set when the depth attachment is a texture whose sample image must be refreshed.
  pub depth_texture: Option<crate::texture::TexKey>,
  pub width: u32,
  pub height: u32,
  /// wgpu sample count, 1 or 4. The default framebuffer is 1.
  pub samples: u32,
}

impl Engine {
  pub fn create_framebuffer(&mut self) -> u64 {
    self
      .draw
      .framebuffers
      .insert(Framebuffer::default())
      .data()
      .as_ffi()
  }

  pub fn bind_framebuffer(&mut self, target: u32, framebuffer: u64) {
    let which = match target {
      FRAMEBUFFER => 0,
      DRAW_FRAMEBUFFER if self.version >= 2 => 1,
      READ_FRAMEBUFFER if self.version >= 2 => 2,
      _ => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    let key = if framebuffer == 0 {
      None
    } else {
      let key = key::<FbKey>(framebuffer);
      let Some(stored) = self.draw.framebuffers.get_mut(key) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      stored.bound = true;
      Some(key)
    };
    match which {
      1 => self.draw.draw_fbo = key,
      2 => self.draw.read_fbo = key,
      _ => {
        self.draw.draw_fbo = key;
        self.draw.read_fbo = key;
      }
    }
  }

  pub fn check_framebuffer_status(&mut self, target: u32) -> u32 {
    let key = match target {
      FRAMEBUFFER | DRAW_FRAMEBUFFER => self.draw.draw_fbo,
      READ_FRAMEBUFFER if self.version >= 2 => self.draw.read_fbo,
      _ => {
        self.set_error(INVALID_ENUM);
        return 0;
      }
    };
    if self.version < 2 && target != FRAMEBUFFER {
      self.set_error(INVALID_ENUM);
      return 0;
    }
    self.status_of(key)
  }

  /// `FRAMEBUFFER` is the draw framebuffer. WebGL 2 also accepts
  /// `READ_FRAMEBUFFER` and attaches to the read framebuffer.
  fn framebuffer_binding(&self, target: u32) -> Result<Option<FbKey>, ()> {
    if target == FRAMEBUFFER
      || (self.version >= 2 && target == DRAW_FRAMEBUFFER)
    {
      Ok(self.draw.draw_fbo)
    } else if self.version >= 2 && target == READ_FRAMEBUFFER {
      Ok(self.draw.read_fbo)
    } else {
      Err(())
    }
  }

  pub fn framebuffer_texture_2d(
    &mut self,
    target: u32,
    attachment: u32,
    textarget: u32,
    texture: u64,
    level: i32,
  ) {
    let binding = match self.framebuffer_binding(target) {
      Ok(binding) => binding,
      Err(()) => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    if level < 0 || (level > 0 && !self.caps.fbo_render_mipmap) {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(fbo) = binding else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let stored = if texture == 0 {
      None
    } else {
      let key = key::<TexKey>(texture);
      // A generated name is not a texture until `bindTexture`. A deleted
      // name is not a texture either. Attaching either must not assign a
      // target.
      let bound_target = self
        .draw
        .textures
        .get(key)
        .and_then(|image| (!image.deleted).then_some(image.target));
      let Some(bound_target) = bound_target else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if bound_target == 0 {
        self.set_error(INVALID_OPERATION);
        return;
      }
      // `TEXTURE_2D`, or one cube face. The texture's target must match.
      let face = if textarget == 0x0DE1 {
        None
      } else if (0x8515..0x8515 + 6).contains(&textarget) {
        Some(textarget - 0x8515)
      } else {
        self.set_error(INVALID_ENUM);
        return;
      };
      let expected = if face.is_some() { 0x8513 } else { 0x0DE1 };
      if bound_target != expected {
        self.set_error(INVALID_OPERATION);
        return;
      }
      // ES 3.0 §4.4.2.4: a level past log2 of `MAX_TEXTURE_SIZE` or
      // `MAX_CUBE_MAP_TEXTURE_SIZE`, both 4096.
      if level > 12 {
        self.set_error(INVALID_VALUE);
        return;
      }
      Some(Attachment::Texture {
        texture: key,
        level: level as u32,
        layer: face.unwrap_or(0),
      })
    };
    self.attach(fbo, attachment, stored);
  }

  /// One color layer of a 2D-array texture. A 3D texture is
  /// `INVALID_OPERATION` because wgpu cannot view it as a 2D attachment.
  ///
  /// Texture 0 detaches and ignores `level` and `layer`. A depth image is
  /// `INVALID_OPERATION`. The contents of other layers stay in place.
  pub fn framebuffer_texture_layer(
    &mut self,
    target: u32,
    attachment: u32,
    texture: u64,
    level: i32,
    layer: i32,
  ) {
    let binding = match self.framebuffer_binding(target) {
      Ok(binding) => binding,
      Err(()) => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    let Some(fbo) = binding else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let stored = if texture == 0 {
      None
    } else {
      if level < 0 || layer < 0 || level > 8 {
        self.set_error(INVALID_VALUE);
        return;
      }
      let key = key::<TexKey>(texture);
      let decision = self.draw.textures.get(key).map(|image| {
        if image.deleted {
          Err(INVALID_OPERATION)
        } else {
          image.layer_attachment(level as u32, layer as u32)
        }
      });
      match decision {
        None => {
          self.set_error(INVALID_OPERATION);
          return;
        }
        Some(Err(error)) => {
          self.set_error(error);
          return;
        }
        Some(Ok(())) => {}
      }
      Some(Attachment::Texture {
        texture: key,
        level: level as u32,
        layer: layer as u32,
      })
    };
    self.attach(fbo, attachment, stored);
  }

  pub fn invalidate_framebuffer(&mut self, target: u32, attachments: &[u32]) {
    let (width, height) = self.draw_target_size();
    self.invalidate_sub_framebuffer(
      target,
      attachments,
      0,
      0,
      width as i32,
      height as i32,
    );
  }

  /// Validated no-op. WebGL 2 allows an invalidation that leaves contents
  /// unchanged, which is what a CPU copy of the attachment already does.
  pub fn invalidate_sub_framebuffer(
    &mut self,
    target: u32,
    attachments: &[u32],
    _x: i32,
    _y: i32,
    width: i32,
    height: i32,
  ) {
    if !matches!(target, FRAMEBUFFER | DRAW_FRAMEBUFFER | READ_FRAMEBUFFER) {
      self.set_error(INVALID_ENUM);
      return;
    }
    if width < 0 || height < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let user = match target {
      READ_FRAMEBUFFER => self.draw.read_fbo.is_some(),
      _ => self.draw.draw_fbo.is_some(),
    };
    for attachment in attachments {
      if !invalidate_attachment(*attachment, user) {
        self.set_error(INVALID_OPERATION);
        return;
      }
    }
  }

  /// `SAMPLES` for a renderbuffer format. `Ok(empty)` is a legal format
  /// that cannot be multisampled. `Err` records `INVALID_ENUM`.
  pub fn internalformat_samples(
    &mut self,
    target: u32,
    format: u32,
    pname: u32,
  ) -> Result<Vec<i32>, ()> {
    const SAMPLES: u32 = 0x80A9;
    if target != RENDERBUFFER || pname != SAMPLES {
      self.set_error(INVALID_ENUM);
      return Err(());
    }
    // A positive sample count on `DEPTH_STENCIL` is `INVALID_OPERATION`,
    // so the supported list is empty. The format itself is legal.
    if format == DEPTH_STENCIL || integer_renderbuffer(self, format).is_some() {
      return Ok(Vec::new());
    }
    let Some(gpu) = renderbuffer_gpu_format(self, format) else {
      self.set_error(INVALID_ENUM);
      return Err(());
    };
    let features = gpu.guaranteed_format_features(self.device.features());
    let mut counts = Vec::new();
    for count in [4u32, 3, 2, 1] {
      if features.flags.sample_count_supported(count) {
        counts.push(count as i32);
      }
    }
    Ok(counts)
  }

  pub fn framebuffer_renderbuffer(
    &mut self,
    target: u32,
    attachment: u32,
    renderbuffertarget: u32,
    renderbuffer: u64,
  ) {
    let binding = match self.framebuffer_binding(target) {
      Ok(binding) => binding,
      Err(()) => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    if renderbuffer != 0 && renderbuffertarget != RENDERBUFFER {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some(fbo) = binding else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let stored = if renderbuffer == 0 {
      None
    } else {
      let key = key::<RboKey>(renderbuffer);
      if !self
        .draw
        .renderbuffers
        .get(key)
        .is_some_and(|stored| stored.bound && !stored.deleted)
      {
        self.set_error(INVALID_OPERATION);
        return;
      }
      Some(Attachment::Renderbuffer(key))
    };
    self.attach(fbo, attachment, stored);
  }

  pub fn create_renderbuffer(&mut self) -> u64 {
    self
      .draw
      .renderbuffers
      .insert(Renderbuffer::new())
      .data()
      .as_ffi()
  }

  pub fn bind_renderbuffer(&mut self, target: u32, renderbuffer: u64) {
    if target != RENDERBUFFER {
      self.set_error(INVALID_ENUM);
      return;
    }
    if renderbuffer == 0 {
      self.draw.renderbuffer = None;
      return;
    }
    let key = key::<RboKey>(renderbuffer);
    let Some(stored) = self.draw.renderbuffers.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if stored.deleted {
      self.set_error(INVALID_OPERATION);
      return;
    }
    stored.bound = true;
    self.draw.renderbuffer = Some(key);
  }

  pub fn renderbuffer_storage(
    &mut self,
    target: u32,
    format: u32,
    width: i32,
    height: i32,
  ) {
    self.renderbuffer_storage_multisample(target, 0, format, width, height);
  }

  pub fn renderbuffer_storage_multisample(
    &mut self,
    target: u32,
    samples: i32,
    format: u32,
    width: i32,
    height: i32,
  ) {
    if target != RENDERBUFFER {
      self.set_error(INVALID_ENUM);
      return;
    }
    if !(0..=MAX_SAMPLES).contains(&samples) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if width < 0 || height < 0 || width > 4096 || height > 4096 {
      self.set_error(INVALID_VALUE);
      return;
    }
    // WebGL 2: `DEPTH_STENCIL` with a positive sample count is rejected.
    // `DEPTH24_STENCIL8` stays legal.
    if samples > 0 && format == DEPTH_STENCIL {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let integer = integer_renderbuffer(self, format);
    // OpenGL ES 3.0 §4.4.2.1: `MAX_INTEGER_SAMPLES` is 0 here.
    if integer.is_some() && samples > 0 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let (depth, stencil, gpu_format) = if let Some(gpu) = integer {
      (false, false, gpu)
    } else if matches!(format, RGBA4 | RGB5_A1 | RGB565 | RGB8 | RGBA8) {
      (false, false, wgpu::TextureFormat::Rgba8Unorm)
    } else if format == SRGB8_ALPHA8 && self.caps.srgb {
      (false, false, wgpu::TextureFormat::Rgba8UnormSrgb)
    } else if matches!(format, RGBA16F | RGB16F)
      && self.caps.color_buffer_half_float
    {
      (false, false, wgpu::TextureFormat::Rgba16Float)
    } else if matches!(format, RGBA32F | RGB32F) && self.caps.color_buffer_float
    {
      (false, false, wgpu::TextureFormat::Rgba32Float)
    } else if matches!(format, DEPTH_COMPONENT16 | DEPTH_COMPONENT24) {
      (true, false, wgpu::TextureFormat::Depth24Plus)
    } else if matches!(
      format,
      DEPTH_STENCIL | DEPTH24_STENCIL8 | STENCIL_INDEX8
    ) {
      (true, true, wgpu::TextureFormat::Depth24PlusStencil8)
    } else {
      self.set_error(INVALID_ENUM);
      return;
    };
    if self.version < 2
      && matches!(format, RGB8 | RGBA8 | DEPTH24_STENCIL8 | DEPTH_COMPONENT24)
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    let gl_samples = if samples == 0 { 0 } else { MAX_SAMPLES as u32 };
    if gl_samples > 0
      && !gpu_format
        .guaranteed_format_features(self.device.features())
        .flags
        .sample_count_supported(gl_samples)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(key) = self.draw.renderbuffer else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let device = self.device.clone();
    let Some(renderbuffer) = self.draw.renderbuffers.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    renderbuffer.width = width as u32;
    renderbuffer.height = height as u32;
    renderbuffer.format = format;
    renderbuffer.depth = depth;
    renderbuffer.stencil = stencil;
    renderbuffer.samples = gl_samples;
    if width == 0 || height == 0 {
      renderbuffer.texture = None;
      renderbuffer.view = None;
      return;
    }
    // A multisampled color buffer is resolved by a render pass. It cannot
    // be copied. A single-sample color buffer can be a blit source or dest.
    let usage = if depth || gl_samples > 0 {
      wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
      wgpu::TextureUsages::RENDER_ATTACHMENT
        | wgpu::TextureUsages::COPY_SRC
        | wgpu::TextureUsages::COPY_DST
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
      label: Some("yuzuko-webgl-renderbuffer"),
      size: wgpu::Extent3d {
        width: width as u32,
        height: height as u32,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: if gl_samples == 0 { 1 } else { gl_samples },
      dimension: wgpu::TextureDimension::D2,
      format: gpu_format,
      usage,
      view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    // WebGL 1 §4.1: a new depth buffer holds 1.0 and a stencil buffer 0.
    // wgpu zeroes the depth.
    if depth {
      let mut encoder = device.create_command_encoder(&Default::default());
      encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-renderbuffer-init"),
        color_attachments: &[],
        depth_stencil_attachment: Some(
          wgpu::RenderPassDepthStencilAttachment {
            view: &view,
            depth_ops: gpu_format.has_depth_aspect().then_some(
              wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Store,
              },
            ),
            stencil_ops: gpu_format.has_stencil_aspect().then_some(
              wgpu::Operations {
                load: wgpu::LoadOp::Clear(0),
                store: wgpu::StoreOp::Store,
              },
            ),
          },
        ),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
      self.queue().submit([encoder.finish()]);
    }
    let Some(renderbuffer) = self.draw.renderbuffers.get_mut(key) else {
      return;
    };
    renderbuffer.view = Some(view);
    renderbuffer.texture = Some(texture);
  }

  pub fn draw_buffers(&mut self, buffers: &[u32]) {
    const BACK: u32 = 0x0405;
    if !self.caps.draw_buffers {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(fbo) = self.draw.draw_fbo else {
      // The default framebuffer takes one value, `BACK` or `NONE`. Any
      // other list is `INVALID_OPERATION` and leaves the stored buffer.
      if buffers.len() == 1 && (buffers[0] == BACK || buffers[0] == NONE) {
        self.draw.default_draw_buffer = buffers[0];
        return;
      }
      self.set_error(INVALID_OPERATION);
      return;
    };
    if buffers.len() > 4 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let mut next = [NONE; 4];
    for (index, buffer) in buffers.iter().copied().enumerate() {
      let expected = COLOR_ATTACHMENT0 + index as u32;
      if buffer != NONE && buffer != expected {
        self.set_error(INVALID_OPERATION);
        return;
      }
      next[index] = buffer;
    }
    if let Some(framebuffer) = self.draw.framebuffers.get_mut(fbo) {
      framebuffer.draw_buffers = next;
    }
  }

  /// Draw buffer `index` of the draw framebuffer. Buffer 0 of the default
  /// framebuffer starts as `BACK`. Every other unset buffer is `NONE`.
  pub(crate) fn color_draw_buffer(&self, index: usize) -> u32 {
    if index >= 4 {
      return NONE;
    }
    let Some(key) = self.draw.draw_fbo else {
      return if index == 0 {
        self.draw.default_draw_buffer
      } else {
        NONE
      };
    };
    self
      .draw
      .framebuffers
      .get(key)
      .map(|framebuffer| framebuffer.draw_buffers[index])
      .unwrap_or(NONE)
  }

  /// Bits of draw buffers that are not `NONE`. Bit 0 is draw buffer 0.
  pub(crate) fn active_draw_mask(&self) -> u8 {
    let Some(key) = self.draw.draw_fbo else {
      return u8::from(self.draw.default_draw_buffer != NONE);
    };
    let Some(framebuffer) = self.draw.framebuffers.get(key) else {
      return 0;
    };
    let mut mask = 0u8;
    for (index, buffer) in framebuffer.draw_buffers.iter().copied().enumerate()
    {
      if buffer != NONE
        && let Ok(bit) = u32::try_from(index)
      {
        mask |= 1u8 << bit;
      }
    }
    mask
  }

  /// `readBuffer` does not change framebuffer completeness.
  pub fn read_buffer(&mut self, src: u32) {
    const BACK: u32 = 0x0405;
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // `COLOR_ATTACHMENTi` is `0x8CE0` through `0x8CFF`. An index at or above
    // `MAX_COLOR_ATTACHMENTS` is `INVALID_OPERATION`, not `INVALID_ENUM`.
    let attachment = src.wrapping_sub(COLOR_ATTACHMENT0);
    let color_enum = attachment <= 31;
    let Some(key) = self.draw.read_fbo else {
      if src == NONE || src == BACK {
        self.draw.default_read_buffer = src;
        return;
      }
      self.set_error(if color_enum {
        INVALID_OPERATION
      } else {
        INVALID_ENUM
      });
      return;
    };
    if src == BACK || (color_enum && attachment >= self.max_color_attachments) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if src != NONE && !color_enum {
      self.set_error(INVALID_ENUM);
      return;
    }
    if let Some(framebuffer) = self.draw.framebuffers.get_mut(key) {
      framebuffer.read_buffer = src;
    }
  }

  pub fn framebuffer_attachment_parameter(
    &mut self,
    target: u32,
    attachment: u32,
    pname: u32,
  ) -> AttachmentQuery {
    let fbo = match target {
      FRAMEBUFFER => self.draw.draw_fbo,
      DRAW_FRAMEBUFFER if self.version >= 2 => self.draw.draw_fbo,
      READ_FRAMEBUFFER if self.version >= 2 => self.draw.read_fbo,
      _ => {
        self.set_error(INVALID_ENUM);
        return AttachmentQuery::Error;
      }
    };
    if self.version < 2 && target != FRAMEBUFFER {
      self.set_error(INVALID_ENUM);
      return AttachmentQuery::Error;
    }
    let Some(fbo) = fbo else {
      return self.default_attachment(attachment, pname);
    };
    self.user_attachment(fbo, attachment, pname)
  }

  pub fn renderbuffer_parameter(
    &mut self,
    target: u32,
    pname: u32,
  ) -> Option<i32> {
    if target != RENDERBUFFER {
      self.set_error(INVALID_ENUM);
      return None;
    }
    let Some(key) = self.draw.renderbuffer else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    let Some(stored) = self.draw.renderbuffers.get(key) else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    let (width, height, format) = (stored.width, stored.height, stored.format);
    let (red, green, blue, alpha, depth, stencil) = stored_sizes(format);
    match pname {
      0x8D42 => Some(width as i32),
      0x8D43 => Some(height as i32),
      0x8D44 => Some(format as i32),
      0x8D50 => Some(red),
      0x8D51 => Some(green),
      0x8D52 => Some(blue),
      0x8D53 => Some(alpha),
      0x8D54 => Some(depth),
      0x8D55 => Some(stencil),
      // `RENDERBUFFER_SAMPLES` is WebGL 2. WebGL 1 keeps `INVALID_ENUM`.
      0x8CAB if self.version >= 2 => Some(stored.samples as i32),
      _ => {
        self.set_error(INVALID_ENUM);
        None
      }
    }
  }

  fn default_attachment(
    &mut self,
    attachment: u32,
    pname: u32,
  ) -> AttachmentQuery {
    const BACK: u32 = 0x0405;
    let present = match attachment {
      BACK => self.color.is_some(),
      DEPTH_ATTACHMENT => self.attrs.depth,
      STENCIL_ATTACHMENT => self.attrs.stencil,
      // ES 3.0 §6.1.13: the default framebuffer names only these.
      _ if self.version >= 2 => {
        return self.attachment_error(INVALID_ENUM);
      }
      _ => {
        self.set_error(INVALID_OPERATION);
        return AttachmentQuery::Error;
      }
    };
    match pname {
      0x8CD0 => AttachmentQuery::Int(if present { 0x8218 } else { 0 }),
      0x8CD1 => AttachmentQuery::Null,
      0x8CD2..=0x8CD4 => {
        self.set_error(INVALID_OPERATION);
        AttachmentQuery::Error
      }
      _ if self.format_pname(pname) => {
        if !present {
          return self.attachment_error(INVALID_OPERATION);
        }
        // The drawing buffer is RGBA8, or RGB8 without `alpha`, and its
        // depth and stencil are 24 and 8 bits.
        let bits = crate::texformat::FormatBits {
          sizes: match attachment {
            BACK => [8, 8, 8, if self.attrs.alpha { 8 } else { 0 }, 0, 0],
            DEPTH_ATTACHMENT => [0, 0, 0, 0, 24, 0],
            _ => [0, 0, 0, 0, 0, 8],
          },
          component_type: if attachment == STENCIL_ATTACHMENT {
            0x1405
          } else {
            0x8C17
          },
          srgb: false,
        };
        self.format_value(bits, attachment, pname)
      }
      _ => {
        self.set_error(INVALID_ENUM);
        AttachmentQuery::Error
      }
    }
  }

  fn user_attachment(
    &mut self,
    fbo: FbKey,
    attachment: u32,
    pname: u32,
  ) -> AttachmentQuery {
    let looked = {
      let Some(framebuffer) = self.draw.framebuffers.get(fbo) else {
        return self.attachment_error(INVALID_OPERATION);
      };
      if (COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&attachment) {
        let index = (attachment - COLOR_ATTACHMENT0) as usize;
        if index > 0 && !self.caps.draw_buffers {
          None
        } else {
          Some(Ok(framebuffer.colors[index]))
        }
      } else if attachment == DEPTH_STENCIL_ATTACHMENT {
        // ES 3.0 §6.1.13: only different objects are an error. Two layers
        // of one texture report that texture.
        let object = |attachment: Option<Attachment>| {
          attachment.map(|attachment| {
            let (kind, id, _, _) = attachment_image(attachment);
            (kind, id)
          })
        };
        // Neither point with an image is `NONE`.
        if object(framebuffer.depth) == object(framebuffer.stencil) {
          Some(Ok(framebuffer.depth))
        } else {
          None
        }
      } else if attachment == DEPTH_ATTACHMENT {
        Some(Ok(framebuffer.depth))
      } else if attachment == STENCIL_ATTACHMENT {
        Some(Ok(framebuffer.stencil))
      } else {
        Some(Err(()))
      }
    };
    match looked {
      Some(Ok(stored)) => self.attachment_value(stored, attachment, pname),
      Some(Err(())) => self.attachment_error(INVALID_ENUM),
      None => self.attachment_error(INVALID_OPERATION),
    }
  }

  fn attachment_error(&mut self, error: u32) -> AttachmentQuery {
    self.set_error(error);
    AttachmentQuery::Error
  }

  /// `RED_BITS`, `GREEN_BITS`, `BLUE_BITS`, `ALPHA_BITS`, `DEPTH_BITS`, and
  /// `STENCIL_BITS` of the draw framebuffer. A user framebuffer reports its
  /// first color attachment and its depth and stencil attachments.
  pub(crate) fn draw_bits(&self) -> [i32; 6] {
    let Some(fbo) = self.draw.draw_fbo else {
      return [
        8,
        8,
        8,
        if self.attrs.alpha { 8 } else { 0 },
        if self.attrs.depth { 24 } else { 0 },
        if self.attrs.stencil { 8 } else { 0 },
      ];
    };
    let Some(framebuffer) = self.draw.framebuffers.get(fbo) else {
      return [0; 6];
    };
    let sizes = |attachment: Option<Attachment>| {
      attachment
        .and_then(|attachment| self.attachment_bits(attachment))
        .map(|bits| bits.sizes)
        .unwrap_or([0; 6])
    };
    let color = sizes(framebuffer.colors[0]);
    let depth = sizes(framebuffer.depth);
    let stencil = sizes(framebuffer.stencil);
    [color[0], color[1], color[2], color[3], depth[4], stencil[5]]
  }

  /// `FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING` through
  /// `FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE`, where this context accepts it.
  fn format_pname(&self, pname: u32) -> bool {
    match pname {
      0x8210..=0x8217 if self.version >= 2 => true,
      0x8210 => self.caps.srgb,
      0x8211 => {
        self.caps.color_buffer_half_float || self.caps.color_buffer_float
      }
      _ => false,
    }
  }

  fn format_value(
    &mut self,
    bits: crate::texformat::FormatBits,
    attachment: u32,
    pname: u32,
  ) -> AttachmentQuery {
    match pname {
      0x8210 => AttachmentQuery::Int(if bits.srgb { 0x8C40 } else { 0x2601 }),
      // ES 3.0 §6.1.13: the two images may differ in type.
      0x8211 if attachment == DEPTH_STENCIL_ATTACHMENT => {
        self.attachment_error(INVALID_OPERATION)
      }
      0x8211 if attachment == STENCIL_ATTACHMENT => {
        AttachmentQuery::Int(0x1405)
      }
      0x8211 => AttachmentQuery::Int(bits.component_type as i32),
      _ => {
        let index = (pname - 0x8212) as usize;
        AttachmentQuery::Int(bits.sizes.get(index).copied().unwrap_or(0))
      }
    }
  }

  fn attachment_bits(
    &self,
    stored: Attachment,
  ) -> Option<crate::texformat::FormatBits> {
    let internal = match stored {
      Attachment::Texture { texture, .. } => {
        self.draw.textures.get(texture)?.internal_format()
      }
      Attachment::Renderbuffer(key) => self.draw.renderbuffers.get(key)?.format,
    };
    crate::texformat::format_bits(internal)
  }

  fn attachment_value(
    &mut self,
    stored: Option<Attachment>,
    attachment: u32,
    pname: u32,
  ) -> AttachmentQuery {
    let Some(stored) = stored else {
      // WebGL 2 reports every name but the object's type and name as
      // `INVALID_OPERATION` while the point has no image, before it checks
      // the name.
      if self.format_pname(pname)
        || (self.version >= 2 && !matches!(pname, 0x8CD0 | 0x8CD1))
      {
        return self.attachment_error(INVALID_OPERATION);
      }
      return match pname {
        0x8CD0 => AttachmentQuery::Int(0),
        // WebGL 1 rejects the name query. WebGL 2 returns null.
        0x8CD1 => {
          if self.version < 2 {
            self.set_error(INVALID_ENUM);
            AttachmentQuery::Error
          } else {
            AttachmentQuery::Null
          }
        }
        0x8CD2..=0x8CD4 => {
          self.set_error(INVALID_OPERATION);
          AttachmentQuery::Error
        }
        _ => {
          self.set_error(INVALID_ENUM);
          AttachmentQuery::Error
        }
      };
    };
    match pname {
      0x8CD0 => AttachmentQuery::Int(match stored {
        Attachment::Texture { .. } => 0x1702,
        Attachment::Renderbuffer(_) => RENDERBUFFER as i32,
      }),
      0x8CD1 => match stored {
        Attachment::Texture { texture, .. } => {
          AttachmentQuery::Texture(texture.data().as_ffi())
        }
        Attachment::Renderbuffer(key) => {
          AttachmentQuery::Renderbuffer(key.data().as_ffi())
        }
      },
      0x8CD2 => match stored {
        Attachment::Texture { level, .. } => AttachmentQuery::Int(level as i32),
        Attachment::Renderbuffer(_) => {
          self.set_error(INVALID_OPERATION);
          AttachmentQuery::Error
        }
      },
      0x8CD3 => match stored {
        Attachment::Texture { .. } => AttachmentQuery::Int(0),
        Attachment::Renderbuffer(_) => {
          self.set_error(INVALID_OPERATION);
          AttachmentQuery::Error
        }
      },
      0x8CD4 => match stored {
        Attachment::Texture { layer, .. } => AttachmentQuery::Int(layer as i32),
        Attachment::Renderbuffer(_) => {
          self.set_error(INVALID_OPERATION);
          AttachmentQuery::Error
        }
      },
      _ if self.format_pname(pname) => {
        let bits = self.attachment_bits(stored).unwrap_or(
          crate::texformat::FormatBits {
            sizes: [0; 6],
            component_type: 0,
            srgb: false,
          },
        );
        self.format_value(bits, attachment, pname)
      }
      _ => {
        self.set_error(INVALID_ENUM);
        AttachmentQuery::Error
      }
    }
  }

  /// Texture image bound as the read color buffer. The default framebuffer
  /// and a renderbuffer attachment are not texture images.
  pub(crate) fn read_color_image(&self) -> Option<(TexKey, u32, u32)> {
    if self.version >= 2 && self.read_source() == 0 {
      return None;
    }
    let fbo = self.draw.read_fbo?;
    let framebuffer = self.draw.framebuffers.get(fbo)?;
    let buffer = framebuffer.read_buffer;
    if !(COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&buffer) {
      return None;
    }
    let index = (buffer - COLOR_ATTACHMENT0) as usize;
    match framebuffer.colors.get(index).copied().flatten()? {
      Attachment::Texture {
        texture,
        level,
        layer,
      } => Some((texture, level, layer)),
      Attachment::Renderbuffer(_) => None,
    }
  }

  /// Sized color format of the read buffer. `None` means `NONE` or a missing
  /// color image. An incomplete framebuffer still reports its attachment so
  /// the later read can return `INVALID_FRAMEBUFFER_OPERATION`.
  pub(crate) fn read_color_sized(&self) -> Option<u32> {
    if self.version >= 2 && self.read_source() == 0 {
      return None;
    }
    let Some(fbo) = self.draw.read_fbo else {
      return Some(RGBA8);
    };
    let framebuffer = self.draw.framebuffers.get(fbo)?;
    let buffer = framebuffer.read_buffer;
    if buffer == NONE
      || !(COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&buffer)
    {
      return None;
    }
    let index = (buffer - COLOR_ATTACHMENT0) as usize;
    let attachment = framebuffer.colors.get(index).copied().flatten()?;
    match attachment {
      Attachment::Texture { texture, .. } => self
        .draw
        .textures
        .get(texture)
        .map(|texture| texture.sized_color()),
      Attachment::Renderbuffer(key) => self
        .draw
        .renderbuffers
        .get(key)
        .map(|renderbuffer| renderbuffer_color_sized(renderbuffer.format)),
    }
  }

  pub fn read_source(&self) -> u32 {
    match self.draw.read_fbo {
      Some(key) => self
        .draw
        .framebuffers
        .get(key)
        .map(|framebuffer| framebuffer.read_buffer)
        .unwrap_or(NONE),
      None => self.draw.default_read_buffer,
    }
  }

  pub(crate) fn pass_images(&mut self, outputs: usize) -> Option<PassImages> {
    let fbo = self.draw.draw_fbo;
    self.images_or_error(fbo, outputs, true)
  }

  pub(crate) fn read_images(&mut self) -> Option<PassImages> {
    let fbo = self.draw.read_fbo;
    self.images_or_error(fbo, 1, false)
  }

  /// The read images, or `None` without recording an error.
  pub(crate) fn read_images_quiet(&mut self) -> Option<PassImages> {
    let fbo = self.draw.read_fbo;
    if fbo.is_some() && self.status_of(fbo) != FRAMEBUFFER_COMPLETE {
      return None;
    }
    self.images_for(fbo, 1, false)
  }

  fn images_or_error(
    &mut self,
    fbo: Option<FbKey>,
    outputs: usize,
    draw: bool,
  ) -> Option<PassImages> {
    if fbo.is_some() && self.status_of(fbo) != FRAMEBUFFER_COMPLETE {
      self.set_error(INVALID_FRAMEBUFFER_OPERATION);
      return None;
    }
    let Some(images) = self.images_for(fbo, outputs, draw) else {
      self.set_error(INVALID_FRAMEBUFFER_OPERATION);
      return None;
    };
    Some(images)
  }

  pub(crate) fn draw_target_size(&self) -> (u32, u32) {
    if self.draw.draw_fbo.is_some() {
      self.attachment_size(self.draw.draw_fbo).unwrap_or((0, 0))
    } else {
      (self.width, self.height)
    }
  }

  fn attach(
    &mut self,
    fbo: FbKey,
    attachment: u32,
    stored: Option<Attachment>,
  ) {
    if (COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&attachment) {
      let index = (attachment - COLOR_ATTACHMENT0) as usize;
      if index > 0 && !self.caps.draw_buffers {
        self.set_error(INVALID_ENUM);
        return;
      }
      {
        let Some(framebuffer) = self.draw.framebuffers.get_mut(fbo) else {
          self.set_error(INVALID_OPERATION);
          return;
        };
        framebuffer.colors[index] = stored;
      }
      self.reap_deleted_attachments();
      return;
    }
    if !matches!(
      attachment,
      DEPTH_ATTACHMENT | STENCIL_ATTACHMENT | DEPTH_STENCIL_ATTACHMENT
    ) {
      self.set_error(INVALID_ENUM);
      return;
    }
    {
      let Some(framebuffer) = self.draw.framebuffers.get_mut(fbo) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if self.version < 2 {
        let index = match attachment {
          DEPTH_ATTACHMENT => 0,
          STENCIL_ATTACHMENT => 1,
          _ => 2,
        };
        framebuffer.points[index] = stored;
        framebuffer.sync_points();
      } else {
        match attachment {
          DEPTH_ATTACHMENT => framebuffer.depth = stored,
          STENCIL_ATTACHMENT => framebuffer.stencil = stored,
          _ => {
            framebuffer.depth = stored;
            framebuffer.stencil = stored;
          }
        }
      }
    }
    self.reap_deleted_attachments();
  }

  /// Records `INVALID_FRAMEBUFFER_OPERATION` and returns false when the
  /// read framebuffer is incomplete.
  pub(crate) fn read_framebuffer_complete(&mut self) -> bool {
    if self.status_of(self.draw.read_fbo) == FRAMEBUFFER_COMPLETE {
      return true;
    }
    self.set_error(INVALID_FRAMEBUFFER_OPERATION);
    false
  }

  fn status_of(&self, fbo: Option<FbKey>) -> u32 {
    let Some(fbo) = fbo else {
      return FRAMEBUFFER_COMPLETE;
    };
    let (colors, depth, stencil) = {
      let Some(framebuffer) = self.draw.framebuffers.get(fbo) else {
        return FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT;
      };
      (framebuffer.colors, framebuffer.depth, framebuffer.stencil)
    };
    let mut resolved = Vec::new();
    let mut color_format = None;
    let mut images = Vec::new();
    for attachment in colors.into_iter().flatten() {
      // The same image on two color points is `FRAMEBUFFER_UNSUPPORTED`.
      // Cube faces are different images.
      let id = attachment_image(attachment);
      if images.contains(&id) {
        return FRAMEBUFFER_UNSUPPORTED;
      }
      images.push(id);
      let Some(image) = self.resolve(&attachment) else {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      };
      if image.depth || !self.color_renderable(image.format) {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      }
      // `WEBGL_draw_buffers` attachments share one format. WebGL 2 mixes
      // formats.
      if self.version < 2
        && color_format.is_some_and(|format| format != image.format)
      {
        return FRAMEBUFFER_UNSUPPORTED;
      }
      color_format = Some(image.format);
      resolved.push((image.width, image.height, image.samples));
    }
    // WebGL 2 §5.14.3: depth and stencil attachments, when both are
    // present, are the same image.
    if self.version >= 2
      && let (Some(depth), Some(stencil)) = (depth, stencil)
      && attachment_image(depth) != attachment_image(stencil)
    {
      return FRAMEBUFFER_UNSUPPORTED;
    }
    // WebGL 1 §6.6: more than one of the three points is unsupported.
    if self.version < 2
      && let Some(points) = self
        .draw
        .framebuffers
        .get(fbo)
        .map(|framebuffer| framebuffer.points)
      && points.iter().flatten().count() > 1
    {
      return FRAMEBUFFER_UNSUPPORTED;
    }
    // WebGL 1 §6.6: a `DEPTH_STENCIL` renderbuffer is complete only at
    // `DEPTH_STENCIL_ATTACHMENT`, which holds it at both points.
    if self.version < 2 {
      let packed = |attachment: &Option<Attachment>| match attachment {
        Some(Attachment::Renderbuffer(key)) => self
          .draw
          .renderbuffers
          .get(*key)
          .is_some_and(|stored| stored.format == DEPTH_STENCIL),
        _ => false,
      };
      if (packed(&depth) || packed(&stencil)) && !same_object(depth, stencil) {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      }
    }
    // The depth point needs depth bits and the stencil point stencil bits:
    // `STENCIL_INDEX8` at the depth point is incomplete.
    let points = depth
      .iter()
      .map(|item| (item, 4))
      .chain(stencil.iter().map(|item| (item, 5)));
    for (attachment, component) in points {
      let Some(image) = self.resolve(attachment) else {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      };
      if !image.depth {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      }
      if self
        .attachment_bits(*attachment)
        .is_some_and(|bits| bits.sizes[component] == 0)
      {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      }
      resolved.push((image.width, image.height, image.samples));
    }
    if resolved.is_empty() {
      return FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT;
    }
    let (width, height, samples) = resolved[0];
    if width == 0 || height == 0 {
      return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
    }
    if resolved
      .iter()
      .any(|size| size.0 != width || size.1 != height)
    {
      return FRAMEBUFFER_INCOMPLETE_DIMENSIONS;
    }
    if resolved.iter().any(|size| size.2 != samples) {
      return FRAMEBUFFER_INCOMPLETE_MULTISAMPLE;
    }
    FRAMEBUFFER_COMPLETE
  }

  fn images_for(
    &self,
    fbo: Option<FbKey>,
    outputs: usize,
    draw: bool,
  ) -> Option<PassImages> {
    if fbo.is_none() {
      // A draw buffer of `NONE` skips the clear and the draw. `readPixels`
      // still reads the canvas unless the read buffer is `NONE`. Extra
      // outputs are discarded so a shader that writes draw buffers 1..3
      // can still write buffer 0.
      let selected = if draw {
        self.draw.default_draw_buffer
      } else {
        self.draw.default_read_buffer
      };
      let color = if selected == NONE {
        None
      } else {
        let view = self.color_view.clone()?;
        let texture = self.color.clone()?;
        Some(ColorTarget {
          view,
          texture,
          mip_level: 0,
          layer: 0,
          depth_slice: None,
          normalized_half: false,
          format: wgpu::TextureFormat::Rgba8Unorm,
          alpha: self.attrs.alpha,
          channels: 4,
        })
      };
      let mut colors = vec![color];
      let count = outputs.max(1);
      if colors.len() < count {
        colors.resize_with(count, || None);
      }
      return Some(PassImages {
        colors,
        depth: self.depth_view.clone(),
        stencil: self.attrs.stencil && self.depth_view.is_some(),
        depth_format: u8::from(self.attrs.stencil && self.depth_view.is_some()),
        depth_texture: None,
        width: self.width,
        height: self.height,
        samples: 1,
      });
    }
    let (draw_buffers, read_buffer, color_slots, depth_attachment) = {
      let framebuffer = self.draw.framebuffers.get(fbo?)?;
      (
        framebuffer.draw_buffers,
        framebuffer.read_buffer,
        framebuffer.colors,
        framebuffer.depth.or(framebuffer.stencil),
      )
    };
    let mut colors = Vec::new();
    let mut gl_samples = None;
    // A read uses `readBuffer`, which can be a later attachment while draw
    // buffer 0 is `NONE`.
    let sources: Vec<u32> = if draw {
      let slots = outputs.max(1);
      if slots > draw_buffers.len() {
        return None;
      }
      draw_buffers.iter().take(slots).copied().collect()
    } else {
      vec![read_buffer]
    };
    for buffer in sources {
      if buffer == NONE {
        colors.push(None);
        continue;
      }
      let attachment_index = (buffer - COLOR_ATTACHMENT0) as usize;
      // A complete framebuffer may have no color image. Drawing and clearing
      // still run; `readPixels` reports `INVALID_OPERATION` later.
      let Some(attachment) =
        color_slots.get(attachment_index).copied().flatten()
      else {
        colors.push(None);
        continue;
      };
      let image = self.resolve(&attachment)?;
      if image.depth || !self.color_renderable(image.format) {
        return None;
      }
      let _ = gl_samples.get_or_insert(image.samples);
      colors.push(Some(ColorTarget {
        view: image.view,
        texture: image.texture?,
        mip_level: image.mip_level,
        layer: image.layer,
        depth_slice: image.depth_slice,
        normalized_half: image.normalized_half,
        format: image.format,
        alpha: image.alpha,
        channels: image.channels,
      }));
    }
    let depth_image =
      depth_attachment.and_then(|attachment| self.resolve(&attachment));
    if gl_samples.is_none() {
      gl_samples = depth_image.as_ref().map(|image| image.samples);
    }
    let gl_samples = gl_samples.unwrap_or(0);
    let (width, height) = self.attachment_size(fbo)?;
    let depth_format = depth_image
      .as_ref()
      .map(|image| crate::engine::depth_format_tag(image.format))
      .unwrap_or(0);
    let depth_texture = match depth_attachment {
      Some(Attachment::Texture { texture, .. }) if depth_image.is_some() => {
        Some(texture)
      }
      _ => None,
    };
    Some(PassImages {
      colors,
      depth: depth_image.as_ref().map(|image| image.view.clone()),
      stencil: depth_image.as_ref().is_some_and(|image| image.stencil),
      depth_format,
      depth_texture,
      width,
      height,
      samples: if gl_samples == 0 { 1 } else { gl_samples },
    })
  }

  /// `(SAMPLE_BUFFERS, SAMPLES)` for the draw framebuffer.
  ///
  /// The default framebuffer is single-sample because `antialias` is false.
  /// An incomplete framebuffer reports zeros.
  pub fn draw_sample_state(&self) -> (u32, u32) {
    let Some(fbo) = self.draw.draw_fbo else {
      return (0, 0);
    };
    if self.status_of(Some(fbo)) != FRAMEBUFFER_COMPLETE {
      return (0, 0);
    }
    let samples = self.framebuffer_samples(fbo);
    if samples == 0 { (0, 0) } else { (1, samples) }
  }

  fn framebuffer_samples(&self, fbo: FbKey) -> u32 {
    let attachments = {
      let Some(framebuffer) = self.draw.framebuffers.get(fbo) else {
        return 0;
      };
      framebuffer
        .colors
        .into_iter()
        .flatten()
        .chain(framebuffer.depth)
        .collect::<Vec<_>>()
    };
    for attachment in attachments {
      if let Some(image) = self.resolve(&attachment) {
        return image.samples;
      }
    }
    0
  }

  /// Copies or resolves a rectangle from the read framebuffer to the draw
  /// framebuffer. OpenGL ES 3.0.6 §4.3.3 and the WebGL 2 extra rules.
  ///
  /// A single-sample color rectangle is clipped to both buffers. Different
  /// sizes scale, and a reversed edge flips. Depth and stencil are not
  /// copied. A scaled, reversed, or partial multisampled rectangle records
  /// `INVALID_OPERATION`.
  #[allow(clippy::too_many_arguments)]
  pub fn blit_framebuffer(
    &mut self,
    src_x0: i32,
    src_y0: i32,
    src_x1: i32,
    src_y1: i32,
    dst_x0: i32,
    dst_y0: i32,
    dst_x1: i32,
    dst_y1: i32,
    mask: u32,
    filter: u32,
  ) {
    const COLOR: u32 = 0x0000_4000;
    const DEPTH: u32 = 0x0000_0100;
    const STENCIL: u32 = 0x0000_0400;
    const NEAREST: u32 = 0x2600;
    const LINEAR: u32 = 0x2601;
    const KNOWN: u32 = COLOR | DEPTH | STENCIL;
    if mask & !KNOWN != 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let (Some(src_w), Some(src_h), Some(dst_w), Some(dst_h)) = (
      blit_delta(src_x0, src_x1),
      blit_delta(src_y0, src_y1),
      blit_delta(dst_x0, dst_x1),
      blit_delta(dst_y0, dst_y1),
    ) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    if filter != NEAREST && filter != LINEAR {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if mask & (DEPTH | STENCIL) != 0 && filter != NEAREST {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if self.draw.read_fbo == self.draw.draw_fbo {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if self.status_of(self.draw.read_fbo) != FRAMEBUFFER_COMPLETE
      || self.status_of(self.draw.draw_fbo) != FRAMEBUFFER_COMPLETE
    {
      self.set_error(INVALID_FRAMEBUFFER_OPERATION);
      return;
    }
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
      return;
    }
    let depth_bits = mask & (DEPTH | STENCIL) != 0;
    if mask & COLOR == 0 {
      if depth_bits {
        self.set_error(INVALID_OPERATION);
      }
      return;
    }
    let Some(source) = self.read_blit_image() else {
      if self.draw_has_color_image() {
        self.set_error(INVALID_OPERATION);
      }
      return;
    };
    let destinations = self.draw_blit_images();
    if destinations.is_empty() {
      if depth_bits {
        self.set_error(INVALID_OPERATION);
      }
      return;
    }
    let positive = src_w > 0 && src_h > 0 && dst_w > 0 && dst_h > 0;
    let same_size = positive && src_w == dst_w && src_h == dst_h;
    let inside = same_size
      && destinations.iter().all(|dest| {
        source.format == dest.format
          && rect_inside(
            src_x0,
            src_y0,
            src_x1,
            src_y1,
            source.width,
            source.height,
          )
          && rect_inside(
            dst_x0,
            dst_y0,
            dst_x1,
            dst_y1,
            dest.width,
            dest.height,
          )
      });
    let multisampled =
      source.samples > 0 || destinations.iter().any(|dest| dest.samples != 0);
    if multisampled {
      if !inside {
        self.set_error(INVALID_OPERATION);
        return;
      }
      let full = src_x0 == 0
        && src_y0 == 0
        && src_x1 == source.width as i32
        && src_y1 == source.height as i32;
      if !full
        || destinations.iter().any(|dest| {
          dest.samples != 0
            || dest.width != source.width
            || dest.height != source.height
            || dst_x0 != 0
            || dst_y0 != 0
            || dst_x1 != dest.width as i32
            || dst_y1 != dest.height as i32
        })
      {
        self.set_error(INVALID_OPERATION);
        return;
      }
      self.resolve_color(&source, &destinations);
    } else if inside {
      self.copy_color(
        &source,
        &destinations,
        src_x0,
        src_y0,
        dst_x0,
        dst_y0,
        src_w as u32,
        src_h as u32,
      );
    } else if self
      .scale_blit(
        &source,
        &destinations,
        [src_x0, src_y0, src_x1, src_y1],
        [dst_x0, dst_y0, dst_x1, dst_y1],
      )
      .is_err()
    {
      if self.error == 0 {
        self.set_error(INVALID_OPERATION);
      }
      return;
    }
    if depth_bits {
      self.set_error(INVALID_OPERATION);
    }
    if self.draw.draw_fbo.is_none() {
      self.note_default_framebuffer();
    }
  }

  /// Single-sample color blit. A destination pixel is written when its center
  /// lies in the destination rectangle and the mapped source point lies in
  /// the read buffer. `Err` without an error means the formats cannot scale.
  fn scale_blit(
    &mut self,
    source: &BlitImage,
    destinations: &[BlitImage],
    src: [i32; 4],
    dst: [i32; 4],
  ) -> Result<(), ()> {
    let rgba8 = |format: wgpu::TextureFormat| {
      matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
      )
    };
    if !rgba8(source.format)
      || destinations.iter().any(|dest| !rgba8(dest.format))
    {
      return Err(());
    }
    let [src_x0, src_y0, src_x1, src_y1] = src;
    let [dst_x0, dst_y0, dst_x1, dst_y1] = dst;
    let mut source_pixels = None;
    for dest in destinations {
      let mut hits = Vec::new();
      for y in 0..dest.height {
        for x in 0..dest.width {
          let cx = f64::from(x) + 0.5;
          let cy = f64::from(y) + 0.5;
          if !center_inside(cx, dst_x0, dst_x1)
            || !center_inside(cy, dst_y0, dst_y1)
          {
            continue;
          }
          let sx = map_edge(cx, dst_x0, dst_x1, src_x0, src_x1);
          let sy = map_edge(cy, dst_y0, dst_y1, src_y0, src_y1);
          if sx < 0.0
            || sy < 0.0
            || sx >= f64::from(source.width)
            || sy >= f64::from(source.height)
          {
            continue;
          }
          hits.push((x, y, sx.floor() as u32, sy.floor() as u32));
        }
      }
      if hits.is_empty() {
        continue;
      }
      if source_pixels.is_none() {
        source_pixels = Some(self.read_texture_rgba(
          crate::engine::ColorCopy {
            texture: source.texture.clone(),
            mip_level: source.mip_level,
            layer: source.layer,
            fb_height: source.height,
          },
          0,
          0,
          source.width,
          source.height,
        )?);
      }
      let Some(pixels) = source_pixels.as_ref() else {
        return Err(());
      };
      let Some(x0) = hits.iter().map(|hit| hit.0).min() else {
        continue;
      };
      let Some(y0) = hits.iter().map(|hit| hit.1).min() else {
        continue;
      };
      let Some(x_max) = hits.iter().map(|hit| hit.0).max() else {
        continue;
      };
      let Some(y_max) = hits.iter().map(|hit| hit.1).max() else {
        continue;
      };
      let (Some(x1), Some(y1)) = (x_max.checked_add(1), y_max.checked_add(1))
      else {
        continue;
      };
      let width = x1 - x0;
      let height = y1 - y0;
      let mut rect = self.read_texture_rgba(
        crate::engine::ColorCopy {
          texture: dest.texture.clone(),
          mip_level: dest.mip_level,
          layer: dest.layer,
          fb_height: dest.height,
        },
        x0,
        y0,
        width,
        height,
      )?;
      // OpenGL ES 3.0 §4.3.3: an sRGB source is decoded and an sRGB
      // destination is encoded. Alpha is linear in both.
      let decode = source.format.is_srgb();
      let encode = dest.format.is_srgb();
      for (x, y, sx, sy) in hits {
        let from = ((sy * source.width + sx) * 4) as usize;
        let to = (((y - y0) * width + (x - x0)) * 4) as usize;
        rect[to..to + 4].copy_from_slice(&pixels[from..from + 4]);
        if decode != encode {
          for channel in &mut rect[to..to + 3] {
            *channel = if decode {
              srgb_to_linear(*channel)
            } else {
              linear_to_srgb(*channel)
            };
          }
        }
      }
      self.write_texture_rgba(dest, x0, y0, width, height, &rect);
    }
    Ok(())
  }

  fn write_texture_rgba(
    &mut self,
    dest: &BlitImage,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    pixels: &[u8],
  ) {
    let tight = width as usize * 4;
    let stride = (tight as u32).div_ceil(256) * 256;
    let mut padded = vec![0u8; stride as usize * height as usize];
    let gpu_y = if crate::engine::ROW0_IS_TOP {
      dest.height - (y + height)
    } else {
      y
    };
    for row in 0..height as usize {
      let src_row = if crate::engine::ROW0_IS_TOP {
        height as usize - 1 - row
      } else {
        row
      };
      let from = src_row * tight;
      let to = row * stride as usize;
      padded[to..to + tight].copy_from_slice(&pixels[from..from + tight]);
    }
    self.queue().write_texture(
      wgpu::TexelCopyTextureInfo {
        texture: &dest.texture,
        mip_level: dest.mip_level,
        origin: wgpu::Origin3d {
          x,
          y: gpu_y,
          z: dest.layer,
        },
        aspect: wgpu::TextureAspect::All,
      },
      &padded,
      wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride),
        rows_per_image: Some(height),
      },
      wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
      },
    );
  }

  fn read_blit_image(&self) -> Option<BlitImage> {
    match self.draw.read_fbo {
      None => self.canvas_blit_image(),
      Some(key) => {
        let buffer = self.draw.framebuffers.get(key)?.read_buffer;
        if buffer == NONE {
          None
        } else {
          self.framebuffer_blit_image(key, buffer)
        }
      }
    }
  }

  fn draw_has_color_image(&self) -> bool {
    !self.draw_blit_images().is_empty()
  }

  fn draw_blit_images(&self) -> Vec<BlitImage> {
    match self.draw.draw_fbo {
      None => self.canvas_blit_image().into_iter().collect(),
      Some(key) => {
        let buffers = self
          .draw
          .framebuffers
          .get(key)
          .map(|framebuffer| framebuffer.draw_buffers)
          .unwrap_or([NONE; 4]);
        buffers
          .into_iter()
          .filter_map(|buffer| {
            if buffer == NONE {
              None
            } else {
              self.framebuffer_blit_image(key, buffer)
            }
          })
          .collect()
      }
    }
  }

  fn canvas_blit_image(&self) -> Option<BlitImage> {
    Some(BlitImage {
      texture: self.color.clone()?,
      view: self.color_view.clone()?,
      mip_level: 0,
      layer: 0,
      format: wgpu::TextureFormat::Rgba8Unorm,
      width: self.width,
      height: self.height,
      samples: 0,
    })
  }

  fn framebuffer_blit_image(
    &self,
    key: FbKey,
    attachment: u32,
  ) -> Option<BlitImage> {
    if !(COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&attachment) {
      return None;
    }
    let index = (attachment - COLOR_ATTACHMENT0) as usize;
    let stored = self.draw.framebuffers.get(key)?.colors[index]?;
    let image = self.resolve(&stored)?;
    Some(BlitImage {
      texture: image.texture?,
      view: image.view,
      mip_level: image.mip_level,
      layer: image.layer,
      format: image.format,
      width: image.width,
      height: image.height,
      samples: image.samples,
    })
  }

  fn resolve_color(&mut self, source: &BlitImage, destinations: &[BlitImage]) {
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-blit"),
        });
    for dest in destinations {
      let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-blit"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
          view: &source.view,
          depth_slice: None,
          resolve_target: Some(&dest.view),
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
    }
    self.queue().submit([encoder.finish()]);
    crate::gpu::poll(&self.device);
  }

  #[allow(clippy::too_many_arguments)]
  fn copy_color(
    &mut self,
    source: &BlitImage,
    destinations: &[BlitImage],
    src_x0: i32,
    src_y0: i32,
    dst_x0: i32,
    dst_y0: i32,
    width: u32,
    height: u32,
  ) {
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-blit"),
        });
    for dest in destinations {
      let src_y = if crate::engine::ROW0_IS_TOP {
        source.height - (src_y0 as u32 + height)
      } else {
        src_y0 as u32
      };
      let dst_y = if crate::engine::ROW0_IS_TOP {
        dest.height - (dst_y0 as u32 + height)
      } else {
        dst_y0 as u32
      };
      encoder.copy_texture_to_texture(
        wgpu::TexelCopyTextureInfo {
          texture: &source.texture,
          mip_level: source.mip_level,
          origin: wgpu::Origin3d {
            x: src_x0 as u32,
            y: src_y,
            z: source.layer,
          },
          aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyTextureInfo {
          texture: &dest.texture,
          mip_level: dest.mip_level,
          origin: wgpu::Origin3d {
            x: dst_x0 as u32,
            y: dst_y,
            z: dest.layer,
          },
          aspect: wgpu::TextureAspect::All,
        },
        wgpu::Extent3d {
          width,
          height,
          depth_or_array_layers: 1,
        },
      );
    }
    self.queue().submit([encoder.finish()]);
    crate::gpu::poll(&self.device);
  }

  pub fn draw_framebuffer(&self) -> u64 {
    self
      .draw
      .draw_fbo
      .map(|key| key.data().as_ffi())
      .unwrap_or(0)
  }

  pub fn read_framebuffer(&self) -> u64 {
    self
      .draw
      .read_fbo
      .map(|key| key.data().as_ffi())
      .unwrap_or(0)
  }

  pub fn renderbuffer_binding(&self) -> u64 {
    self
      .draw
      .renderbuffer
      .map(|key| key.data().as_ffi())
      .unwrap_or(0)
  }

  pub fn has_framebuffer(&self, framebuffer: u64) -> bool {
    self
      .draw
      .framebuffers
      .get(key(framebuffer))
      .is_some_and(|stored| stored.bound)
  }

  pub fn has_renderbuffer(&self, renderbuffer: u64) -> bool {
    self
      .draw
      .renderbuffers
      .get(key(renderbuffer))
      .is_some_and(|stored| stored.bound && !stored.deleted)
  }

  pub fn delete_framebuffer(&mut self, framebuffer: u64) {
    if framebuffer == 0 {
      return;
    }
    let key = key::<FbKey>(framebuffer);
    if self.draw.framebuffers.remove(key).is_none() {
      return;
    }
    if self.draw.draw_fbo == Some(key) {
      self.draw.draw_fbo = None;
    }
    if self.draw.read_fbo == Some(key) {
      self.draw.read_fbo = None;
    }
    self.reap_deleted_attachments();
  }

  /// Unbind the renderbuffer and detach it from the framebuffers that are
  /// bound. An attachment on any other framebuffer stays. A second delete
  /// does not detach that attachment.
  pub fn delete_renderbuffer(&mut self, renderbuffer: u64) {
    if renderbuffer == 0 {
      return;
    }
    let key = key::<RboKey>(renderbuffer);
    let present = self
      .draw
      .renderbuffers
      .get(key)
      .map(|stored| stored.deleted);
    let Some(already) = present else {
      return;
    };
    if already {
      return;
    }
    if let Some(stored) = self.draw.renderbuffers.get_mut(key) {
      stored.deleted = true;
    }
    if self.draw.renderbuffer == Some(key) {
      self.draw.renderbuffer = None;
    }
    self.detach_bound(|attachment| {
      matches!(attachment, Attachment::Renderbuffer(stored) if stored == key)
    });
    self.reap_deleted_attachments();
  }

  pub(crate) fn detach_bound_texture(&mut self, key: TexKey) {
    self.detach_bound(|attachment| {
      matches!(
        attachment,
        Attachment::Texture { texture, .. } if texture == key
      )
    });
  }

  fn detach_bound(&mut self, remove: impl Fn(Attachment) -> bool) {
    let mut targets = [self.draw.draw_fbo, self.draw.read_fbo];
    if targets[0] == targets[1] {
      targets[1] = None;
    }
    for fbo in targets.into_iter().flatten() {
      let Some(framebuffer) = self.draw.framebuffers.get_mut(fbo) else {
        continue;
      };
      for slot in &mut framebuffer.colors {
        if slot.is_some_and(&remove) {
          *slot = None;
        }
      }
      if framebuffer.depth.is_some_and(&remove) {
        framebuffer.depth = None;
      }
      if framebuffer.stencil.is_some_and(&remove) {
        framebuffer.stencil = None;
      }
      if framebuffer
        .points
        .iter()
        .any(|point| point.is_some_and(&remove))
      {
        for point in &mut framebuffer.points {
          if point.is_some_and(&remove) {
            *point = None;
          }
        }
        framebuffer.sync_points();
      }
    }
  }

  pub(crate) fn reap_deleted_attachments(&mut self) {
    let textures: Vec<TexKey> = self
      .draw
      .textures
      .iter()
      .filter(|(_, image)| image.deleted)
      .map(|(key, _)| key)
      .collect();
    for key in textures {
      if self.texture_attached(key) {
        continue;
      }
      self.draw.textures.remove(key);
      self.note_forgotten(KIND_TEXTURE, key.data().as_ffi());
    }
    let renderbuffers: Vec<RboKey> = self
      .draw
      .renderbuffers
      .iter()
      .filter(|(_, stored)| stored.deleted)
      .map(|(key, _)| key)
      .collect();
    for key in renderbuffers {
      if self.renderbuffer_attached(key) {
        continue;
      }
      self.draw.renderbuffers.remove(key);
      self.note_forgotten(KIND_RENDERBUFFER, key.data().as_ffi());
    }
  }

  fn texture_attached(&self, key: TexKey) -> bool {
    self.draw.framebuffers.values().any(|framebuffer| {
      attachment_list(framebuffer)
        .into_iter()
        .flatten()
        .any(|attachment| {
          matches!(
            attachment,
            Attachment::Texture { texture, .. } if texture == key
          )
        })
    })
  }

  fn renderbuffer_attached(&self, key: RboKey) -> bool {
    self.draw.framebuffers.values().any(|framebuffer| {
      attachment_list(framebuffer).into_iter().flatten().any(
        |attachment| {
          matches!(attachment, Attachment::Renderbuffer(stored) if stored == key)
        },
      )
    })
  }

  /// Textures attached to the draw framebuffer. The default framebuffer has none.
  /// The textures and levels the draw framebuffer attaches.
  pub(crate) fn draw_attachment_textures(&self) -> [Option<(TexKey, u32)>; 6] {
    let mut found = [None; 6];
    let Some(framebuffer) = self
      .draw
      .draw_fbo
      .and_then(|key| self.draw.framebuffers.get(key))
    else {
      return found;
    };
    let mut count = 0;
    for attachment in framebuffer
      .colors
      .into_iter()
      .chain([framebuffer.depth, framebuffer.stencil])
    {
      let Some(Attachment::Texture { texture, level, .. }) = attachment else {
        continue;
      };
      if found[..count].contains(&Some((texture, level))) {
        continue;
      }
      found[count] = Some((texture, level));
      count += 1;
    }
    found
  }

  fn attachment_size(&self, fbo: Option<FbKey>) -> Option<(u32, u32)> {
    let attachment = {
      let framebuffer = self.draw.framebuffers.get(fbo?)?;
      framebuffer
        .colors
        .into_iter()
        .flatten()
        .chain(framebuffer.depth)
        .next()?
    };
    let image = self.resolve(&attachment)?;
    Some((image.width, image.height))
  }

  fn resolve(&self, attachment: &Attachment) -> Option<Resolved> {
    match attachment {
      Attachment::Texture {
        texture,
        level,
        layer,
      } => {
        let stored = self.draw.textures.get(*texture)?;
        if !stored.level_attachable(self.version, *level) {
          return None;
        }
        let image = if stored.target_cube() {
          stored.attachment_cube(*level, *layer)?
        } else if stored.layered() {
          stored.attachment_layer(*level, *layer)?
        } else {
          stored.attachment(*level)?
        };
        Some(Resolved {
          format: image.format,
          texture: Some(image.texture),
          view: image.view,
          width: image.width,
          height: image.height,
          depth: image.depth,
          stencil: image.stencil,
          mip_level: image.mip_level,
          layer: *layer,
          depth_slice: image.depth_slice,
          normalized_half: stored.normalized_half(),
          samples: 0,
          alpha: stored.color_alpha(),
          channels: stored.color_channels(),
        })
      }
      Attachment::Renderbuffer(key) => {
        let renderbuffer = self.draw.renderbuffers.get(*key)?;
        let format = renderbuffer
          .texture
          .as_ref()
          .map(wgpu::Texture::format)
          .unwrap_or(wgpu::TextureFormat::Rgba8Unorm);
        Some(Resolved {
          format,
          texture: renderbuffer.texture.clone(),
          view: renderbuffer.view.clone()?,
          width: renderbuffer.width,
          height: renderbuffer.height,
          depth: renderbuffer.depth,
          stencil: renderbuffer.stencil,
          mip_level: 0,
          layer: 0,
          depth_slice: None,
          normalized_half: false,
          samples: renderbuffer.samples,
          alpha: renderbuffer_has_alpha(renderbuffer.format),
          channels: match crate::texformat::sized_color(renderbuffer.format) {
            Some(sized) => crate::texformat::channel_count(sized.format),
            None if !renderbuffer_has_alpha(renderbuffer.format) => 3,
            None => 4,
          },
        })
      }
    }
  }
}

struct BlitImage {
  texture: wgpu::Texture,
  view: wgpu::TextureView,
  mip_level: u32,
  layer: u32,
  format: wgpu::TextureFormat,
  width: u32,
  height: u32,
  /// OpenGL sample count. Zero is a single wgpu sample.
  samples: u32,
}

/// Color-attachment identity. Two points with the same value attach one image.
fn attachment_image(attachment: Attachment) -> (u8, u64, u32, u32) {
  match attachment {
    Attachment::Texture {
      texture,
      level,
      layer,
    } => (0, texture.data().as_ffi(), level, layer),
    Attachment::Renderbuffer(key) => (1, key.data().as_ffi(), 0, 0),
  }
}

/// `end - start` as a blit width. `i32::MIN` is one past the negative range.
fn blit_delta(start: i32, end: i32) -> Option<i32> {
  let delta = end.checked_sub(start)?;
  if delta == i32::MIN { None } else { Some(delta) }
}

fn center_inside(center: f64, edge0: i32, edge1: i32) -> bool {
  let (lo, hi) = if edge0 < edge1 {
    (f64::from(edge0), f64::from(edge1))
  } else {
    (f64::from(edge1), f64::from(edge0))
  };
  center >= lo && center < hi
}

fn map_edge(center: f64, dst0: i32, dst1: i32, src0: i32, src1: i32) -> f64 {
  let span = f64::from(dst1) - f64::from(dst0);
  let t = (center - f64::from(dst0)) / span;
  f64::from(src0) + t * (f64::from(src1) - f64::from(src0))
}

fn rect_inside(
  x0: i32,
  y0: i32,
  x1: i32,
  y1: i32,
  width: u32,
  height: u32,
) -> bool {
  x0 >= 0 && y0 >= 0 && x1 <= width as i32 && y1 <= height as i32
}

struct Resolved {
  format: wgpu::TextureFormat,
  texture: Option<wgpu::Texture>,
  view: wgpu::TextureView,
  width: u32,
  height: u32,
  depth: bool,
  stencil: bool,
  mip_level: u32,
  layer: u32,
  depth_slice: Option<u32>,
  normalized_half: bool,
  /// OpenGL sample count. Textures and single-sample renderbuffers are 0.
  samples: u32,
  alpha: bool,
  channels: u8,
}

/// `RGB8`, `RGB565`, `RGB16F`, and `RGB32F` are stored as RGBA and have no alpha plane.
fn renderbuffer_has_alpha(format: u32) -> bool {
  !matches!(format, RGB8 | RGB565 | RGB16F | RGB32F)
}

fn invalidate_attachment(attachment: u32, user: bool) -> bool {
  const COLOR: u32 = 0x1800;
  const DEPTH: u32 = 0x1801;
  const STENCIL: u32 = 0x1802;
  const BACK: u32 = 0x0405;
  if user {
    (COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&attachment)
      || matches!(
        attachment,
        DEPTH_ATTACHMENT | STENCIL_ATTACHMENT | DEPTH_STENCIL_ATTACHMENT
      )
  } else {
    matches!(attachment, COLOR | DEPTH | STENCIL | BACK)
  }
}

/// A color-renderable integer format of OpenGL ES 3.0 table 3.13. The
/// `RGB` integer formats are not color-renderable.
fn integer_renderbuffer(
  engine: &Engine,
  format: u32,
) -> Option<wgpu::TextureFormat> {
  if engine.version < 2 {
    return None;
  }
  let sized = crate::texformat::sized_color(format)?;
  if !sized.kind.is_integer() || sized.format == crate::texformat::RGB_INTEGER {
    return None;
  }
  Some(sized.kind.gpu())
}

fn renderbuffer_gpu_format(
  engine: &Engine,
  format: u32,
) -> Option<wgpu::TextureFormat> {
  if let Some(gpu) = integer_renderbuffer(engine, format) {
    return Some(gpu);
  }
  if format == RGB8 && engine.version < 2 {
    return None;
  }
  if matches!(format, RGBA4 | RGB5_A1 | RGB565 | RGB8 | RGBA8) {
    Some(wgpu::TextureFormat::Rgba8Unorm)
  } else if format == SRGB8_ALPHA8 && engine.caps.srgb {
    Some(wgpu::TextureFormat::Rgba8UnormSrgb)
  } else if matches!(format, RGBA16F | RGB16F)
    && engine.caps.color_buffer_half_float
  {
    Some(wgpu::TextureFormat::Rgba16Float)
  } else if matches!(format, RGBA32F | RGB32F) && engine.caps.color_buffer_float
  {
    Some(wgpu::TextureFormat::Rgba32Float)
  } else if matches!(format, DEPTH_COMPONENT16 | DEPTH_COMPONENT24) {
    Some(wgpu::TextureFormat::Depth24Plus)
  } else if matches!(format, STENCIL_INDEX8 | DEPTH24_STENCIL8) {
    Some(wgpu::TextureFormat::Depth24PlusStencil8)
  } else {
    None
  }
}

impl Engine {
  fn color_renderable(&self, format: wgpu::TextureFormat) -> bool {
    match format {
      wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
        true
      }
      wgpu::TextureFormat::Rgba16Float => self.caps.color_buffer_half_float,
      wgpu::TextureFormat::Rgba32Float => self.caps.color_buffer_float,
      wgpu::TextureFormat::Rgba8Uint
      | wgpu::TextureFormat::Rgba8Sint
      | wgpu::TextureFormat::Rgba16Uint
      | wgpu::TextureFormat::Rgba16Sint
      | wgpu::TextureFormat::Rgba32Uint
      | wgpu::TextureFormat::Rgba32Sint => self.version >= 2,
      _ => false,
    }
  }
}

fn srgb_to_linear(value: u8) -> u8 {
  let value = f32::from(value) / 255.0;
  let linear = if value <= 0.04045 {
    value / 12.92
  } else {
    ((value + 0.055) / 1.055).powf(2.4)
  };
  (linear * 255.0).round() as u8
}

fn linear_to_srgb(value: u8) -> u8 {
  let value = f32::from(value) / 255.0;
  let encoded = if value <= 0.003_130_8 {
    value * 12.92
  } else {
    1.055 * value.powf(1.0 / 2.4) - 0.055
  };
  (encoded * 255.0).round() as u8
}

fn key<K: Key>(raw: u64) -> K {
  K::from(KeyData::from_ffi(raw))
}

#[cfg(test)]
mod tests {
  use super::{
    COLOR_ATTACHMENT0, DRAW_FRAMEBUFFER, FRAMEBUFFER, FRAMEBUFFER_COMPLETE,
    FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT, INVALID_ENUM, INVALID_VALUE,
    READ_FRAMEBUFFER, RENDERBUFFER, RGB8,
  };
  use crate::engine::{Attrs, COLOR_BUFFER_BIT, Engine};

  const SAMPLES: u32 = 0x80A9;
  const RENDERBUFFER_INTERNAL_FORMAT: u32 = 0x8D44;
  const RENDERBUFFER_RED_SIZE: u32 = 0x8D50;
  const RENDERBUFFER_ALPHA_SIZE: u32 = 0x8D53;
  const RENDERBUFFER_SAMPLES: u32 = 0x8CAB;

  #[test]
  fn webgl2_rgb8_renderbuffer_returns_samples_and_completes() {
    let mut engine = Engine::create(2, 2, 2, Attrs::default()).expect("gpu");
    let samples = engine
      .internalformat_samples(RENDERBUFFER, RGB8, SAMPLES)
      .expect("samples");
    assert_eq!(engine.error(), 0);
    assert!(!samples.is_empty());
    assert!(samples.iter().all(|count| (1..=4).contains(count)));

    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(RENDERBUFFER, renderbuffer);
    engine.renderbuffer_storage(RENDERBUFFER, RGB8, 2, 2);
    assert_eq!(engine.error(), 0);
    assert_eq!(
      engine.renderbuffer_parameter(RENDERBUFFER, RENDERBUFFER_INTERNAL_FORMAT),
      Some(RGB8 as i32)
    );
    assert_eq!(
      engine.renderbuffer_parameter(RENDERBUFFER, RENDERBUFFER_RED_SIZE),
      Some(8)
    );
    assert_eq!(
      engine.renderbuffer_parameter(RENDERBUFFER, RENDERBUFFER_ALPHA_SIZE),
      Some(0)
    );
    assert_eq!(
      engine.renderbuffer_parameter(RENDERBUFFER, RENDERBUFFER_SAMPLES),
      Some(0)
    );

    let framebuffer = engine.create_framebuffer();
    engine.bind_framebuffer(FRAMEBUFFER, framebuffer);
    engine.framebuffer_renderbuffer(
      FRAMEBUFFER,
      COLOR_ATTACHMENT0,
      RENDERBUFFER,
      renderbuffer,
    );
    assert_eq!(
      engine.check_framebuffer_status(FRAMEBUFFER),
      FRAMEBUFFER_COMPLETE
    );
    engine.clear_color(1.0, 0.0, 1.0, 0.0);
    engine.clear(COLOR_BUFFER_BIT);
    assert_eq!(engine.error(), 0);
    let pixels = engine.read_rgba(0, 0, 1, 1, 0x1908, 0x1401);
    assert_eq!(pixels, Ok(vec![255, 0, 255, 255]), "err {}", engine.error());

    for count in samples {
      engine.renderbuffer_storage_multisample(RENDERBUFFER, count, RGB8, 2, 2);
      assert_eq!(engine.error(), 0, "samples {count}");
      assert_eq!(
        engine.renderbuffer_parameter(RENDERBUFFER, RENDERBUFFER_SAMPLES),
        Some(4),
        "samples {count}"
      );
      assert_eq!(
        engine.check_framebuffer_status(FRAMEBUFFER),
        FRAMEBUFFER_COMPLETE,
        "samples {count}"
      );
      engine.clear(COLOR_BUFFER_BIT);
      assert_eq!(engine.error(), 0, "clear {count}");
    }
    engine.renderbuffer_storage_multisample(RENDERBUFFER, 0, RGB8, 2, 2);
    assert_eq!(engine.error(), 0);
    assert_eq!(
      engine.check_framebuffer_status(FRAMEBUFFER),
      FRAMEBUFFER_COMPLETE
    );

    let mut webgl1 = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    assert!(
      webgl1
        .internalformat_samples(RENDERBUFFER, RGB8, SAMPLES)
        .is_err()
    );
    assert_eq!(webgl1.error(), INVALID_ENUM);
    let renderbuffer = webgl1.create_renderbuffer();
    webgl1.bind_renderbuffer(RENDERBUFFER, renderbuffer);
    webgl1.renderbuffer_storage(RENDERBUFFER, RGB8, 1, 1);
    assert_eq!(webgl1.error(), INVALID_ENUM);
  }

  #[test]
  fn read_framebuffer_takes_its_own_attachment() {
    let mut engine = Engine::create(2, 2, 2, Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(0x0DE1, texture);
    engine.tex_image_2d(0x0DE1, 0, [2, 2], 0x1908, &[0; 16]);
    let read = engine.create_framebuffer();
    let draw = engine.create_framebuffer();
    engine.bind_framebuffer(READ_FRAMEBUFFER, read);
    engine.bind_framebuffer(DRAW_FRAMEBUFFER, draw);
    engine.framebuffer_texture_2d(
      READ_FRAMEBUFFER,
      COLOR_ATTACHMENT0,
      0x0DE1,
      texture,
      0,
    );
    assert_eq!(engine.error(), 0);
    assert_eq!(
      engine.check_framebuffer_status(READ_FRAMEBUFFER),
      FRAMEBUFFER_COMPLETE
    );
    assert_eq!(
      engine.check_framebuffer_status(DRAW_FRAMEBUFFER),
      FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT
    );
    engine.framebuffer_renderbuffer(READ_FRAMEBUFFER, COLOR_ATTACHMENT0, 0, 0);
    assert_eq!(engine.error(), 0);
    assert_eq!(
      engine.check_framebuffer_status(READ_FRAMEBUFFER),
      FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT
    );

    let mut webgl1 = Engine::create(1, 1, 1, Attrs::default()).expect("gpu");
    webgl1.framebuffer_texture_2d(
      READ_FRAMEBUFFER,
      COLOR_ATTACHMENT0,
      0x0DE1,
      0,
      0,
    );
    assert_eq!(webgl1.error(), INVALID_ENUM);
  }

  #[test]
  fn blit_clips_scaled_and_reversed_rectangles() {
    const NEAREST: u32 = 0x2600;
    let mut engine = Engine::create(2, 8, 8, Attrs::default()).expect("gpu");
    let mut source = vec![0u8; 8 * 8 * 4];
    for pixel in source.chunks_mut(4) {
      pixel.copy_from_slice(&[0x20, 0x20, 0x20, 0xff]);
    }
    let src = engine.create_texture();
    engine.bind_texture(0x0DE1, src);
    engine.tex_image_2d(0x0DE1, 0, [8, 8], 0x1908, &source);
    let dst = engine.create_texture();
    engine.bind_texture(0x0DE1, dst);
    engine.tex_image_2d(0x0DE1, 0, [8, 8], 0x1908, &[0; 8 * 8 * 4]);
    let read = engine.create_framebuffer();
    let draw = engine.create_framebuffer();
    engine.bind_framebuffer(READ_FRAMEBUFFER, read);
    engine.bind_framebuffer(DRAW_FRAMEBUFFER, draw);
    engine.framebuffer_texture_2d(
      READ_FRAMEBUFFER,
      COLOR_ATTACHMENT0,
      0x0DE1,
      src,
      0,
    );
    engine.framebuffer_texture_2d(
      DRAW_FRAMEBUFFER,
      COLOR_ATTACHMENT0,
      0x0DE1,
      dst,
      0,
    );
    assert_eq!(
      engine.check_framebuffer_status(READ_FRAMEBUFFER),
      FRAMEBUFFER_COMPLETE
    );
    assert_eq!(
      engine.check_framebuffer_status(DRAW_FRAMEBUFFER),
      FRAMEBUFFER_COMPLETE
    );

    let reset = |engine: &mut Engine| {
      engine.bind_texture(0x0DE1, dst);
      engine.tex_image_2d(0x0DE1, 0, [8, 8], 0x1908, &[0; 8 * 8 * 4]);
      engine.framebuffer_texture_2d(
        DRAW_FRAMEBUFFER,
        COLOR_ATTACHMENT0,
        0x0DE1,
        dst,
        0,
      );
    };
    let paint = |pixels: &[u8], x0: i32, y0: i32, x1: i32, y1: i32| {
      for y in 0..8 {
        for x in 0..8 {
          let index = ((y * 8 + x) * 4) as usize;
          let inside = x >= x0 && x < x1 && y >= y0 && y < y1;
          let expected = if inside {
            [0x20, 0x20, 0x20, 0xff]
          } else {
            [0, 0, 0, 0]
          };
          assert_eq!(pixels[index..index + 4], expected, "pixel {x},{y}");
        }
      }
    };

    engine.blit_framebuffer(
      -2,
      -2,
      4,
      4,
      1,
      1,
      4,
      4,
      COLOR_BUFFER_BIT,
      NEAREST,
    );
    assert_eq!(engine.error(), 0);
    engine.bind_framebuffer(READ_FRAMEBUFFER, draw);
    let pixels = engine.read_rgba(0, 0, 8, 8, 0x1908, 0x1401).unwrap();
    paint(&pixels, 2, 2, 4, 4);

    engine.bind_framebuffer(READ_FRAMEBUFFER, read);
    reset(&mut engine);
    engine.blit_framebuffer(
      -2,
      -2,
      4,
      4,
      10,
      10,
      2,
      2,
      COLOR_BUFFER_BIT,
      NEAREST,
    );
    assert_eq!(engine.error(), 0);
    engine.bind_framebuffer(READ_FRAMEBUFFER, draw);
    let pixels = engine.read_rgba(0, 0, 8, 8, 0x1908, 0x1401).unwrap();
    paint(&pixels, 2, 2, 7, 7);

    engine.bind_framebuffer(READ_FRAMEBUFFER, read);
    reset(&mut engine);
    engine.blit_framebuffer(
      0,
      0,
      i32::MAX,
      i32::MAX,
      0,
      0,
      8,
      8,
      COLOR_BUFFER_BIT,
      NEAREST,
    );
    assert_eq!(engine.error(), 0);
    engine.bind_framebuffer(READ_FRAMEBUFFER, draw);
    let pixels = engine.read_rgba(0, 0, 8, 8, 0x1908, 0x1401).unwrap();
    paint(&pixels, 0, 0, 0, 0);

    engine.bind_framebuffer(READ_FRAMEBUFFER, read);
    engine.blit_framebuffer(
      -1,
      -1,
      i32::MAX,
      i32::MAX,
      0,
      0,
      8,
      8,
      COLOR_BUFFER_BIT,
      NEAREST,
    );
    assert_eq!(engine.error(), INVALID_VALUE);
    engine.blit_framebuffer(
      i32::MAX,
      i32::MAX,
      -1,
      -1,
      0,
      0,
      8,
      8,
      COLOR_BUFFER_BIT,
      NEAREST,
    );
    assert_eq!(engine.error(), INVALID_VALUE);
    engine.blit_framebuffer(
      0,
      0,
      8,
      8,
      i32::MAX,
      i32::MAX,
      -1,
      -1,
      COLOR_BUFFER_BIT,
      NEAREST,
    );
    assert_eq!(engine.error(), INVALID_VALUE);
  }
}

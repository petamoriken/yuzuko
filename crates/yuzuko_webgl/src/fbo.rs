//! Framebuffer and renderbuffer objects.
//!
//! A bound draw framebuffer replaces the canvas color and depth targets
//! until it is unbound. Readback uses the read framebuffer.

use slotmap::{Key, KeyData};

use crate::engine::Engine;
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

const RGBA4: u32 = 0x8056;
const RGB5_A1: u32 = 0x8057;
const RGB565: u32 = 0x8D62;
const DEPTH_COMPONENT16: u32 = 0x81A5;
const STENCIL_INDEX8: u32 = 0x8D48;
const DEPTH_STENCIL: u32 = 0x84F9;
const RGBA8: u32 = 0x8058;
const DEPTH24_STENCIL8: u32 = 0x88F0;

slotmap::new_key_type! {
  pub struct FbKey;
  pub struct RboKey;
}

#[derive(Clone, Copy)]
enum Attachment {
  Texture { texture: TexKey, level: u32 },
  Renderbuffer(RboKey),
}

pub struct Framebuffer {
  colors: [Option<Attachment>; 4],
  depth: Option<Attachment>,
  stencil: Option<Attachment>,
  draw_buffers: [u32; 4],
  read_buffer: u32,
}

impl Default for Framebuffer {
  fn default() -> Self {
    Self {
      colors: [None, None, None, None],
      depth: None,
      stencil: None,
      draw_buffers: [COLOR_ATTACHMENT0, NONE, NONE, NONE],
      read_buffer: COLOR_ATTACHMENT0,
    }
  }
}

pub struct Renderbuffer {
  width: u32,
  height: u32,
  format: u32,
  depth: bool,
  stencil: bool,
  texture: Option<wgpu::Texture>,
  view: Option<wgpu::TextureView>,
}

impl Renderbuffer {
  fn new() -> Self {
    Self {
      width: 0,
      height: 0,
      format: 0,
      depth: false,
      stencil: false,
      texture: None,
      view: None,
    }
  }
}

pub(crate) struct ColorTarget {
  pub view: wgpu::TextureView,
  pub texture: wgpu::Texture,
}

pub(crate) struct PassImages {
  pub colors: Vec<Option<ColorTarget>>,
  pub depth: Option<wgpu::TextureView>,
  pub stencil: bool,
  pub width: u32,
  pub height: u32,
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
      if self.draw.framebuffers.get(key).is_none() {
        self.set_error(INVALID_OPERATION);
        return;
      }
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

  pub fn framebuffer_texture_2d(
    &mut self,
    target: u32,
    attachment: u32,
    textarget: u32,
    texture: u64,
    level: i32,
  ) {
    if target != FRAMEBUFFER
      && !(self.version >= 2 && target == DRAW_FRAMEBUFFER)
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    if level < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(fbo) = self.draw.draw_fbo else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let stored = if texture == 0 {
      None
    } else {
      let key = key::<TexKey>(texture);
      if self.draw.textures.get(key).is_none() {
        self.set_error(INVALID_OPERATION);
        return;
      }
      if textarget != 0x0DE1 {
        self.set_error(INVALID_ENUM);
        return;
      }
      Some(Attachment::Texture {
        texture: key,
        level: level as u32,
      })
    };
    self.attach(fbo, attachment, stored);
  }

  pub fn framebuffer_renderbuffer(
    &mut self,
    target: u32,
    attachment: u32,
    renderbuffertarget: u32,
    renderbuffer: u64,
  ) {
    if target != FRAMEBUFFER
      && !(self.version >= 2 && target == DRAW_FRAMEBUFFER)
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    if renderbuffer != 0 && renderbuffertarget != RENDERBUFFER {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some(fbo) = self.draw.draw_fbo else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let stored = if renderbuffer == 0 {
      None
    } else {
      let key = key::<RboKey>(renderbuffer);
      if self.draw.renderbuffers.get(key).is_none() {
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
    if self.draw.renderbuffers.get(key).is_none() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.draw.renderbuffer = Some(key);
  }

  pub fn renderbuffer_storage(
    &mut self,
    target: u32,
    format: u32,
    width: i32,
    height: i32,
  ) {
    if target != RENDERBUFFER {
      self.set_error(INVALID_ENUM);
      return;
    }
    if width < 0 || height < 0 || width > 4096 || height > 4096 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let (depth, stencil, gpu_format) = match format {
      RGBA4 | RGB5_A1 | RGB565 | RGBA8 => {
        (false, false, wgpu::TextureFormat::Rgba8Unorm)
      }
      DEPTH_COMPONENT16 => (true, false, wgpu::TextureFormat::Depth24Plus),
      DEPTH_STENCIL | DEPTH24_STENCIL8 | STENCIL_INDEX8 => {
        (true, true, wgpu::TextureFormat::Depth24PlusStencil8)
      }
      _ => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    if self.version < 2 && matches!(format, RGBA8 | DEPTH24_STENCIL8) {
      self.set_error(INVALID_ENUM);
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
    if width == 0 || height == 0 {
      renderbuffer.texture = None;
      renderbuffer.view = None;
      return;
    }
    let usage = if depth {
      wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
      wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
      label: Some("yuzuko-webgl-renderbuffer"),
      size: wgpu::Extent3d {
        width: width as u32,
        height: height as u32,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: gpu_format,
      usage,
      view_formats: &[],
    });
    renderbuffer.view = Some(texture.create_view(&Default::default()));
    renderbuffer.texture = Some(texture);
  }

  pub fn draw_buffers(&mut self, buffers: &[u32]) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(fbo) = self.draw.draw_fbo else {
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

  /// `readBuffer` does not change framebuffer completeness.
  pub fn read_buffer(&mut self, src: u32) {
    const BACK: u32 = 0x0405;
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let color = (COLOR_ATTACHMENT0..COLOR_ATTACHMENT0 + 4).contains(&src);
    let Some(key) = self.draw.read_fbo else {
      if src == NONE || src == BACK {
        self.draw.default_read_buffer = src;
        return;
      }
      self.set_error(if color {
        INVALID_OPERATION
      } else {
        INVALID_ENUM
      });
      return;
    };
    if src == BACK {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if src != NONE && !color {
      self.set_error(INVALID_ENUM);
      return;
    }
    if let Some(framebuffer) = self.draw.framebuffers.get_mut(key) {
      framebuffer.read_buffer = src;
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
      if index > 0 && self.version < 2 {
        self.set_error(INVALID_ENUM);
        return;
      }
      let Some(framebuffer) = self.draw.framebuffers.get_mut(fbo) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      framebuffer.colors[index] = stored;
      return;
    }
    if !matches!(
      attachment,
      DEPTH_ATTACHMENT | STENCIL_ATTACHMENT | DEPTH_STENCIL_ATTACHMENT
    ) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some(framebuffer) = self.draw.framebuffers.get_mut(fbo) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    match attachment {
      DEPTH_ATTACHMENT => framebuffer.depth = stored,
      STENCIL_ATTACHMENT => framebuffer.stencil = stored,
      _ => {
        framebuffer.depth = stored;
        framebuffer.stencil = stored;
      }
    }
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
    for attachment in colors.into_iter().flatten() {
      let Some(image) = self.resolve(&attachment) else {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      };
      if image.depth {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      }
      resolved.push((image.width, image.height));
    }
    for attachment in depth.iter().chain(stencil.iter()) {
      let Some(image) = self.resolve(attachment) else {
        return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
      };
      resolved.push((image.width, image.height));
    }
    if resolved.is_empty() {
      return FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT;
    }
    let (width, height) = resolved[0];
    if width == 0 || height == 0 {
      return FRAMEBUFFER_INCOMPLETE_ATTACHMENT;
    }
    if resolved.iter().any(|size| *size != (width, height)) {
      return FRAMEBUFFER_INCOMPLETE_DIMENSIONS;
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
      if outputs > 1 {
        return None;
      }
      let view = self.color_view.clone()?;
      let texture = self.color.clone()?;
      return Some(PassImages {
        colors: vec![Some(ColorTarget { view, texture })],
        depth: self.depth_view.clone(),
        stencil: self.attrs.stencil && self.depth_view.is_some(),
        width: self.width,
        height: self.height,
      });
    }
    let (draw_buffers, color_slots, depth_attachment) = {
      let framebuffer = self.draw.framebuffers.get(fbo?)?;
      (
        framebuffer.draw_buffers,
        framebuffer.colors,
        framebuffer.depth.or(framebuffer.stencil),
      )
    };
    let mut colors = Vec::new();
    let slots = if draw { outputs.max(1) } else { 1 };
    if slots > draw_buffers.len() {
      return None;
    }
    for buffer in draw_buffers.iter().take(slots).copied() {
      if buffer == NONE {
        colors.push(None);
        continue;
      }
      let attachment_index = (buffer - COLOR_ATTACHMENT0) as usize;
      let attachment = color_slots.get(attachment_index).copied().flatten()?;
      let image = self.resolve(&attachment)?;
      if image.depth {
        return None;
      }
      colors.push(Some(ColorTarget {
        view: image.view,
        texture: image.texture?,
      }));
    }
    let depth_image =
      depth_attachment.and_then(|attachment| self.resolve(&attachment));
    let (width, height) = self.attachment_size(fbo)?;
    Some(PassImages {
      colors,
      depth: depth_image.as_ref().map(|image| image.view.clone()),
      stencil: depth_image.as_ref().is_some_and(|image| image.stencil),
      width,
      height,
    })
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
    framebuffer != 0 && self.draw.framebuffers.contains_key(key(framebuffer))
  }

  pub fn has_renderbuffer(&self, renderbuffer: u64) -> bool {
    renderbuffer != 0 && self.draw.renderbuffers.contains_key(key(renderbuffer))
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
  }

  pub fn delete_renderbuffer(&mut self, renderbuffer: u64) {
    if renderbuffer == 0 {
      return;
    }
    let key = key::<RboKey>(renderbuffer);
    if self.draw.renderbuffers.remove(key).is_none() {
      return;
    }
    if self.draw.renderbuffer == Some(key) {
      self.draw.renderbuffer = None;
    }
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
      Attachment::Texture { texture, level } => {
        let (texture, view, width, height) =
          self.draw.textures.get(*texture)?.attachment(*level)?;
        Some(Resolved {
          texture: Some(texture),
          view,
          width,
          height,
          depth: false,
          stencil: false,
        })
      }
      Attachment::Renderbuffer(key) => {
        let renderbuffer = self.draw.renderbuffers.get(*key)?;
        Some(Resolved {
          texture: renderbuffer.texture.clone(),
          view: renderbuffer.view.clone()?,
          width: renderbuffer.width,
          height: renderbuffer.height,
          depth: renderbuffer.depth,
          stencil: renderbuffer.stencil,
        })
      }
    }
  }
}

struct Resolved {
  texture: Option<wgpu::Texture>,
  view: wgpu::TextureView,
  width: u32,
  height: u32,
  depth: bool,
  stencil: bool,
}

fn key<K: Key>(raw: u64) -> K {
  K::from(KeyData::from_ffi(raw))
}

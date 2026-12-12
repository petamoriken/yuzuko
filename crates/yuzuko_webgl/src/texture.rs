//! Texture objects, unpack, and sampling completeness.
//!
//! Uploaded row 0 stays texel row 0. A fragment at the bottom of the
//! framebuffer has texture `v = 0` and therefore reads that row, which is
//! the WebGL bottom. `UNPACK_FLIP_Y_WEBGL` is the only extra row swap.

use slotmap::{Key, KeyData};

use crate::engine::Engine;
use crate::glsl::SamplerKind;
use crate::unpack::{UnpackRequest, unpack_image};

const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;

const TEXTURE_2D: u32 = 0x0DE1;
const TEXTURE_3D: u32 = 0x806F;
const TEXTURE_2D_ARRAY: u32 = 0x8C1A;
const TEXTURE_CUBE_MAP: u32 = 0x8513;
const CUBE_FACE_0: u32 = 0x8515;
const TEXTURE0: u32 = 0x84C0;

const TEXTURE_MAG_FILTER: u32 = 0x2800;
const TEXTURE_MIN_FILTER: u32 = 0x2801;
const TEXTURE_WRAP_S: u32 = 0x2802;
const TEXTURE_WRAP_T: u32 = 0x2803;
const TEXTURE_WRAP_R: u32 = 0x8072;

const NEAREST: u32 = 0x2600;
const LINEAR: u32 = 0x2601;
const NEAREST_MIPMAP_NEAREST: u32 = 0x2700;
const LINEAR_MIPMAP_NEAREST: u32 = 0x2701;
const NEAREST_MIPMAP_LINEAR: u32 = 0x2702;
const LINEAR_MIPMAP_LINEAR: u32 = 0x2703;

const REPEAT: u32 = 0x2901;
const CLAMP_TO_EDGE: u32 = 0x812F;
const MIRRORED_REPEAT: u32 = 0x8370;

const ALPHA: u32 = 0x1906;
const RGB: u32 = 0x1907;
const RGBA: u32 = 0x1908;
const LUMINANCE: u32 = 0x1909;
const LUMINANCE_ALPHA: u32 = 0x190A;

const PACK_ALIGNMENT: u32 = 0x0D05;
const UNPACK_ALIGNMENT: u32 = 0x0CF5;
const UNPACK_ROW_LENGTH: u32 = 0x0CF1;
const UNPACK_SKIP_ROWS: u32 = 0x0CF3;
const UNPACK_SKIP_PIXELS: u32 = 0x0CF4;
const UNPACK_IMAGE_HEIGHT: u32 = 0x806E;
const UNPACK_SKIP_IMAGES: u32 = 0x806D;
const UNPACK_FLIP_Y_WEBGL: u32 = 0x9240;
const UNPACK_PREMULTIPLY_ALPHA_WEBGL: u32 = 0x9241;
const UNPACK_COLORSPACE_CONVERSION_WEBGL: u32 = 0x9243;
const BROWSER_DEFAULT_WEBGL: u32 = 0x9244;
const PACK_ROW_LENGTH: u32 = 0x0D02;
const PACK_SKIP_PIXELS: u32 = 0x0D04;
const PACK_SKIP_ROWS: u32 = 0x0D03;

const MAX_UNITS: usize = 8;

slotmap::new_key_type! {
  pub struct TexKey;
}

#[derive(Clone, Copy, Default)]
pub struct Unit {
  pub bound: [Option<TexKey>; 4],
}

#[derive(Clone)]
struct Level {
  width: u32,
  height: u32,
  depth: u32,
  rgba: Vec<u8>,
  /// Bit `i` is set when cube face `i` has been defined. Non-cube images use 1.
  faces: u8,
}

pub struct Texture {
  target: u32,
  levels: Vec<Option<Level>>,
  format: u32,
  min_filter: u32,
  mag_filter: u32,
  wrap_s: u32,
  wrap_t: u32,
  wrap_r: u32,
  immutable: bool,
  pub(crate) view: Option<wgpu::TextureView>,
  pub(crate) sampler: Option<wgpu::Sampler>,
  gpu: Option<wgpu::Texture>,
}

impl Texture {
  fn new() -> Self {
    Self {
      target: 0,
      levels: Vec::new(),
      format: 0,
      min_filter: NEAREST_MIPMAP_LINEAR,
      mag_filter: LINEAR,
      wrap_s: REPEAT,
      wrap_t: REPEAT,
      wrap_r: REPEAT,
      immutable: false,
      view: None,
      sampler: None,
      gpu: None,
    }
  }

  /// A single mip of this texture as a color render target.
  pub(crate) fn attachment(
    &self,
    level: u32,
  ) -> Option<(wgpu::Texture, wgpu::TextureView, u32, u32)> {
    if self.target == TEXTURE_3D || self.target == TEXTURE_2D_ARRAY {
      return None;
    }
    let image = self.levels.get(level as usize)?.as_ref()?;
    let gpu = self.gpu.as_ref()?;
    if image.width == 0 || image.height == 0 {
      return None;
    }
    let view = gpu.create_view(&wgpu::TextureViewDescriptor {
      base_mip_level: level,
      mip_level_count: Some(1),
      dimension: Some(if self.target == TEXTURE_CUBE_MAP {
        wgpu::TextureViewDimension::D2Array
      } else {
        wgpu::TextureViewDimension::D2
      }),
      ..Default::default()
    });
    Some((gpu.clone(), view, image.width, image.height))
  }

  pub(crate) fn is_complete(&self, version: u8) -> bool {
    let Some(base) = self.levels.first().and_then(|level| level.as_ref())
    else {
      return false;
    };
    if base.width == 0 || base.height == 0 || self.view.is_none() {
      return false;
    }
    let mipmapped = uses_mipmap(self.min_filter);
    if version < 2 && self.target == TEXTURE_2D {
      let npot = !is_pot(base.width) || !is_pot(base.height);
      let clamped =
        self.wrap_s == CLAMP_TO_EDGE && self.wrap_t == CLAMP_TO_EDGE;
      if npot && (mipmapped || !clamped) {
        return false;
      }
    }
    if self.target == TEXTURE_CUBE_MAP
      && (base.width != base.height
        || base.depth != 6
        || base.faces != 0b11_1111)
    {
      return false;
    }
    if !mipmapped {
      return true;
    }
    let mut width = base.width;
    let mut height = base.height;
    let mut depth = if self.target == TEXTURE_3D {
      base.depth
    } else {
      1
    };
    let mut level = 0u32;
    loop {
      if self
        .levels
        .get(level as usize)
        .and_then(|item| item.as_ref())
        .is_none()
      {
        return false;
      }
      if width == 1 && height == 1 && depth == 1 {
        return true;
      }
      width = (width / 2).max(1);
      height = (height / 2).max(1);
      if self.target == TEXTURE_3D {
        depth = (depth / 2).max(1);
      }
      level += 1;
      if level > 16 {
        return false;
      }
    }
  }
}

impl Engine {
  pub fn create_texture(&mut self) -> u64 {
    self.draw.textures.insert(Texture::new()).data().as_ffi()
  }

  pub fn bind_texture(&mut self, target: u32, texture: u64) {
    let Some((slot, canonical)) = bind_slot(target) else {
      self.set_error(INVALID_ENUM);
      return;
    };
    if self.version < 2 && matches!(canonical, TEXTURE_3D | TEXTURE_2D_ARRAY) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let unit = self.draw.active_texture;
    if unit >= MAX_UNITS {
      self.set_error(INVALID_VALUE);
      return;
    }
    if texture == 0 {
      self.draw.units[unit].bound[slot] = None;
      return;
    }
    let key = key::<TexKey>(texture);
    let Some(stored) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if stored.target == 0 {
      stored.target = canonical;
    } else if stored.target != canonical {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.draw.units[unit].bound[slot] = Some(key);
  }

  pub fn active_texture(&mut self, texture: u32) {
    if texture < TEXTURE0 || texture - TEXTURE0 >= MAX_UNITS as u32 {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.draw.active_texture = (texture - TEXTURE0) as usize;
  }

  pub fn pixel_storei(&mut self, pname: u32, param: i32) {
    if self.version < 2 && is_webgl2_store(pname) {
      self.set_error(INVALID_ENUM);
      return;
    }
    match pname {
      PACK_ALIGNMENT | UNPACK_ALIGNMENT => {
        if !matches!(param, 1 | 2 | 4 | 8) {
          self.set_error(INVALID_VALUE);
          return;
        }
        if pname == PACK_ALIGNMENT {
          self.pack_alignment = param as u32;
        } else {
          self.draw.unpack_alignment = param as u32;
        }
      }
      UNPACK_FLIP_Y_WEBGL | UNPACK_PREMULTIPLY_ALPHA_WEBGL => {
        if param != 0 && param != 1 {
          self.set_error(INVALID_VALUE);
          return;
        }
        if pname == UNPACK_FLIP_Y_WEBGL {
          self.draw.flip_y = param == 1;
        } else {
          self.draw.premultiply = param == 1;
        }
      }
      UNPACK_COLORSPACE_CONVERSION_WEBGL => {
        if param != 0 && param != BROWSER_DEFAULT_WEBGL as i32 {
          self.set_error(INVALID_VALUE);
          return;
        }
        self.unpack_colorspace = param as u32;
      }
      UNPACK_ROW_LENGTH => {
        self.set_unpack_u32(param, |draw| &mut draw.unpack_row_length)
      }
      UNPACK_IMAGE_HEIGHT => {
        self.set_unpack_u32(param, |draw| &mut draw.unpack_image_height)
      }
      UNPACK_SKIP_PIXELS => {
        self.set_unpack_u32(param, |draw| &mut draw.unpack_skip_pixels)
      }
      UNPACK_SKIP_ROWS => {
        self.set_unpack_u32(param, |draw| &mut draw.unpack_skip_rows)
      }
      UNPACK_SKIP_IMAGES => {
        self.set_unpack_u32(param, |draw| &mut draw.unpack_skip_images)
      }
      PACK_ROW_LENGTH | PACK_SKIP_PIXELS | PACK_SKIP_ROWS => {
        if param < 0 {
          self.set_error(INVALID_VALUE);
        }
      }
      _ => self.set_error(INVALID_ENUM),
    }
  }

  pub fn tex_parameteri(&mut self, target: u32, pname: u32, param: i32) {
    let Some(key) = self.bound_key(target) else {
      return;
    };
    let value = param as u32;
    let valid = match pname {
      TEXTURE_MIN_FILTER => uses_known_min(value),
      TEXTURE_MAG_FILTER => matches!(value, NEAREST | LINEAR),
      TEXTURE_WRAP_S | TEXTURE_WRAP_T | TEXTURE_WRAP_R => is_wrap(value),
      _ => false,
    };
    if !valid {
      self.set_error(INVALID_ENUM);
      return;
    }
    let device = self.device.clone();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    match pname {
      TEXTURE_MIN_FILTER => texture.min_filter = value,
      TEXTURE_MAG_FILTER => texture.mag_filter = value,
      TEXTURE_WRAP_S => texture.wrap_s = value,
      TEXTURE_WRAP_T => texture.wrap_t = value,
      TEXTURE_WRAP_R => texture.wrap_r = value,
      _ => {}
    }
    if texture.view.is_some() {
      texture.sampler = Some(make_sampler(&device, texture));
    }
  }

  pub fn tex_parameter(&mut self, target: u32, pname: u32) -> Option<u32> {
    let key = self.bound_key(target)?;
    let stored = {
      let Some(texture) = self.draw.textures.get(key) else {
        self.set_error(INVALID_OPERATION);
        return None;
      };
      (
        texture.min_filter,
        texture.mag_filter,
        texture.wrap_s,
        texture.wrap_t,
        texture.wrap_r,
      )
    };
    match pname {
      TEXTURE_MIN_FILTER => Some(stored.0),
      TEXTURE_MAG_FILTER => Some(stored.1),
      TEXTURE_WRAP_S => Some(stored.2),
      TEXTURE_WRAP_T => Some(stored.3),
      TEXTURE_WRAP_R => Some(stored.4),
      _ => {
        self.set_error(INVALID_ENUM);
        None
      }
    }
  }

  pub fn tex_image_2d(
    &mut self,
    target: u32,
    level: i32,
    size: [i32; 2],
    format: u32,
    pixels: &[u8],
  ) {
    self.define_image(
      target,
      level,
      [0, 0, 0],
      [size[0], size[1], 1],
      format,
      (pixels, false),
    );
  }

  pub fn tex_sub_image_2d(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 2],
    size: [i32; 2],
    format: u32,
    pixels: &[u8],
  ) {
    self.define_image(
      target,
      level,
      [offset[0], offset[1], 0],
      [size[0], size[1], 1],
      format,
      (pixels, true),
    );
  }

  pub fn tex_image_3d(
    &mut self,
    target: u32,
    level: i32,
    size: [i32; 3],
    format: u32,
    pixels: &[u8],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.define_image(target, level, [0, 0, 0], size, format, (pixels, false));
  }

  pub fn tex_sub_image_3d(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    size: [i32; 3],
    format: u32,
    pixels: &[u8],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.define_image(target, level, offset, size, format, (pixels, true));
  }

  pub fn tex_storage_2d(&mut self, target: u32, levels: i32, size: [i32; 2]) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.allocate_storage(target, levels, [size[0], size[1], 1]);
  }

  pub fn tex_storage_3d(&mut self, target: u32, levels: i32, size: [i32; 3]) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.allocate_storage(target, levels, size);
  }

  pub fn generate_mipmap(&mut self, target: u32) {
    let Some(key) = self.bound_key(target) else {
      return;
    };
    let version = self.version;
    let device = self.device.clone();
    let queue = self.queue.clone();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(base) = texture
      .levels
      .first()
      .and_then(|level| level.as_ref())
      .cloned()
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if version < 2
      && texture.target == TEXTURE_2D
      && (!is_pot(base.width) || !is_pot(base.height))
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if texture.target == TEXTURE_CUBE_MAP
      && (base.faces != 0b11_1111 || base.width != base.height)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let mut chain = vec![base];
    while chain.len() < 17 {
      let prev = chain.last().unwrap();
      let done = prev.width == 1
        && prev.height == 1
        && (texture.target != TEXTURE_3D || prev.depth == 1);
      if done {
        break;
      }
      chain.push(downsample(prev, texture.target));
    }
    texture.levels = chain.into_iter().map(Some).collect();
    rebuild(&device, &queue, texture);
  }

  fn define_image(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    size: [i32; 3],
    format: u32,
    upload: (&[u8], bool),
  ) {
    let (pixels, sub) = upload;
    if level < 0
      || size.iter().any(|value| *value < 0)
      || offset.iter().any(|value| *value < 0)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some((key, face)) = self.image_target(target) else {
      return;
    };
    let width = size[0] as u32;
    let height = size[1] as u32;
    let depth = size[2] as u32;
    if width > 4096 || height > 4096 || depth > 256 || level > 16 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let rgba = if width == 0 || height == 0 || depth == 0 {
      Vec::new()
    } else {
      match unpack_rgba(self, width, height, depth, format, pixels) {
        Ok(rgba) => rgba,
        Err(error) => {
          self.set_error(error);
          return;
        }
      }
    };
    let device = self.device.clone();
    let queue = self.queue.clone();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if texture.immutable && !sub {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if texture.format == 0 {
      texture.format = format;
    } else if texture.format != format {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let index = level as usize;
    if sub {
      let Some(existing) = texture
        .levels
        .get_mut(index)
        .and_then(|level| level.as_mut())
      else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      let z = face.map(|face| face as u32).unwrap_or(offset[2] as u32);
      let layers = if face.is_some() { 1 } else { depth };
      if offset[0] as u32 + width > existing.width
        || offset[1] as u32 + height > existing.height
        || z + layers > existing.depth
      {
        self.set_error(INVALID_VALUE);
        return;
      }
      blit(
        existing,
        [offset[0] as u32, offset[1] as u32, z],
        &rgba,
        [width, height, layers],
      );
    } else if let Some(face) = face {
      ensure_cube(texture, index, width, height);
      let existing = texture.levels[index].as_mut().unwrap();
      blit(existing, [0, 0, face as u32], &rgba, [width, height, 1]);
      existing.faces |= 1 << face;
    } else {
      grow_levels(&mut texture.levels, index);
      texture.levels[index] = Some(Level {
        width,
        height,
        depth: depth.max(1),
        rgba,
        faces: 1,
      });
    }
    rebuild(&device, &queue, texture);
  }

  fn allocate_storage(&mut self, target: u32, levels: i32, size: [i32; 3]) {
    if levels < 1 || size.iter().any(|value| *value < 1) {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some((key, face)) = self.image_target(target) else {
      return;
    };
    if face.is_some() {
      self.set_error(INVALID_ENUM);
      return;
    }
    let device = self.device.clone();
    let queue = self.queue.clone();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if texture.immutable || texture.levels.iter().any(|level| level.is_some()) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let mut width = size[0] as u32;
    let mut height = size[1] as u32;
    let mut depth = size[2] as u32;
    let mut chain = Vec::new();
    for _ in 0..levels {
      let pixels = (width * height * depth) as usize * 4;
      chain.push(Some(Level {
        width,
        height,
        depth,
        rgba: vec![0u8; pixels],
        faces: if texture.target == TEXTURE_CUBE_MAP {
          0b11_1111
        } else {
          1
        },
      }));
      width = (width / 2).max(1);
      height = (height / 2).max(1);
      if texture.target == TEXTURE_3D {
        depth = (depth / 2).max(1);
      }
    }
    texture.levels = chain;
    texture.format = RGBA;
    texture.immutable = true;
    rebuild(&device, &queue, texture);
  }

  fn image_target(&mut self, target: u32) -> Option<(TexKey, Option<usize>)> {
    let (slot, _canonical, face) = image_slot(target).or_else(|| {
      self.set_error(INVALID_ENUM);
      None
    })?;
    if self.version < 2 && matches!(slot, 2 | 3) {
      self.set_error(INVALID_ENUM);
      return None;
    }
    let unit = self.draw.active_texture;
    let key = self.draw.units.get(unit).and_then(|unit| unit.bound[slot]);
    let Some(key) = key else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    Some((key, face))
  }

  fn bound_key(&mut self, target: u32) -> Option<TexKey> {
    let (slot, _) = bind_slot(target).or_else(|| {
      self.set_error(INVALID_ENUM);
      None
    })?;
    let unit = self.draw.active_texture;
    let key = self.draw.units.get(unit).and_then(|unit| unit.bound[slot]);
    if key.is_none() {
      self.set_error(INVALID_OPERATION);
    }
    key
  }

  fn set_unpack_u32(
    &mut self,
    param: i32,
    slot: impl FnOnce(&mut crate::draw::State) -> &mut u32,
  ) {
    if param < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    *slot(&mut self.draw) = param as u32;
  }

  pub fn texture_binding(&self, target: u32) -> u64 {
    let Some((slot, _)) = bind_slot(target) else {
      return 0;
    };
    self
      .draw
      .units
      .get(self.draw.active_texture)
      .and_then(|unit| unit.bound[slot])
      .map(|key| key.data().as_ffi())
      .unwrap_or(0)
  }

  pub fn has_texture(&self, texture: u64) -> bool {
    texture != 0 && self.draw.textures.contains_key(key(texture))
  }

  pub fn delete_texture(&mut self, texture: u64) {
    if texture == 0 {
      return;
    }
    let key = key::<TexKey>(texture);
    if self.draw.textures.remove(key).is_none() {
      return;
    }
    for unit in &mut self.draw.units {
      for slot in &mut unit.bound {
        if *slot == Some(key) {
          *slot = None;
        }
      }
    }
  }
}

fn unpack_rgba(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  format: u32,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let bpp = bytes_per_pixel(format).ok_or(INVALID_ENUM)?;
  let count = (width as usize) * (height as usize) * (depth as usize);
  if pixels.is_empty() {
    return Ok(vec![0u8; count * 4]);
  }
  let tight = unpack_image(
    pixels,
    UnpackRequest {
      width,
      height,
      depth,
      bytes_per_pixel: bpp,
      alignment: engine.draw.unpack_alignment,
      flip_y: engine.draw.flip_y,
      row_length: engine.draw.unpack_row_length,
      image_height: engine.draw.unpack_image_height,
      skip_pixels: engine.draw.unpack_skip_pixels,
      skip_rows: engine.draw.unpack_skip_rows,
      skip_images: engine.draw.unpack_skip_images,
      premultiply: false,
    },
  )
  .map_err(|_| INVALID_OPERATION)?;
  expand_rgba(&tight, format, count, engine.draw.premultiply)
    .ok_or(INVALID_ENUM)
}

fn expand_rgba(
  tight: &[u8],
  format: u32,
  count: usize,
  premultiply: bool,
) -> Option<Vec<u8>> {
  let mut out = vec![0u8; count * 4];
  match format {
    RGBA => {
      if tight.len() < count * 4 {
        return None;
      }
      for index in 0..count {
        let src = &tight[index * 4..index * 4 + 4];
        let alpha = src[3];
        let (r, g, b) = if premultiply {
          (
            scale(src[0], alpha),
            scale(src[1], alpha),
            scale(src[2], alpha),
          )
        } else {
          (src[0], src[1], src[2])
        };
        out[index * 4..index * 4 + 4].copy_from_slice(&[r, g, b, alpha]);
      }
    }
    RGB => {
      if tight.len() < count * 3 {
        return None;
      }
      for index in 0..count {
        let src = &tight[index * 3..index * 3 + 3];
        out[index * 4..index * 4 + 4]
          .copy_from_slice(&[src[0], src[1], src[2], 255]);
      }
    }
    ALPHA => {
      if tight.len() < count {
        return None;
      }
      for index in 0..count {
        out[index * 4..index * 4 + 4].copy_from_slice(&[0, 0, 0, tight[index]]);
      }
    }
    LUMINANCE => {
      if tight.len() < count {
        return None;
      }
      for index in 0..count {
        let luminance = tight[index];
        out[index * 4..index * 4 + 4]
          .copy_from_slice(&[luminance, luminance, luminance, 255]);
      }
    }
    LUMINANCE_ALPHA => {
      if tight.len() < count * 2 {
        return None;
      }
      for index in 0..count {
        let alpha = tight[index * 2 + 1];
        let luminance = if premultiply {
          scale(tight[index * 2], alpha)
        } else {
          tight[index * 2]
        };
        out[index * 4..index * 4 + 4]
          .copy_from_slice(&[luminance, luminance, luminance, alpha]);
      }
    }
    _ => return None,
  }
  Some(out)
}

fn blit(level: &mut Level, at: [u32; 3], src: &[u8], size: [u32; 3]) {
  let [x, y, z] = at;
  let [width, height, depth] = size;
  let slice_texels = (level.width * level.height) as usize;
  for layer in 0..depth {
    for row in 0..height {
      let src_at = ((layer * height + row) * width) as usize * 4;
      let dst_layer = (z + layer) as usize;
      let dst_at =
        (dst_layer * slice_texels + ((y + row) * level.width + x) as usize) * 4;
      let bytes = width as usize * 4;
      if src_at + bytes > src.len() || dst_at + bytes > level.rgba.len() {
        return;
      }
      level.rgba[dst_at..dst_at + bytes]
        .copy_from_slice(&src[src_at..src_at + bytes]);
    }
  }
}

fn ensure_cube(texture: &mut Texture, index: usize, width: u32, height: u32) {
  grow_levels(&mut texture.levels, index);
  let matches = texture.levels[index].as_ref().is_some_and(|level| {
    level.width == width && level.height == height && level.depth == 6
  });
  if matches {
    return;
  }
  let texels = (width * height * 6) as usize;
  texture.levels[index] = Some(Level {
    width,
    height,
    depth: 6,
    rgba: vec![0u8; texels * 4],
    faces: 0,
  });
}

fn grow_levels(levels: &mut Vec<Option<Level>>, index: usize) {
  if levels.len() <= index {
    levels.resize_with(index + 1, || None);
  }
}

fn rebuild(device: &wgpu::Device, queue: &wgpu::Queue, texture: &mut Texture) {
  let count = texture
    .levels
    .iter()
    .take_while(|level| level.is_some())
    .count();
  let Some(base) = texture.levels.first().and_then(|level| level.as_ref())
  else {
    texture.gpu = None;
    texture.view = None;
    texture.sampler = None;
    return;
  };
  if count == 0 || base.width == 0 || base.height == 0 || base.depth == 0 {
    texture.gpu = None;
    texture.view = None;
    texture.sampler = None;
    return;
  }
  let layers = match texture.target {
    TEXTURE_CUBE_MAP => 6,
    TEXTURE_3D | TEXTURE_2D_ARRAY => base.depth,
    _ => 1,
  };
  let dimension = if texture.target == TEXTURE_3D {
    wgpu::TextureDimension::D3
  } else {
    wgpu::TextureDimension::D2
  };
  let gpu = device.create_texture(&wgpu::TextureDescriptor {
    label: Some("yuzuko-webgl-texture"),
    size: wgpu::Extent3d {
      width: base.width,
      height: base.height,
      depth_or_array_layers: layers,
    },
    mip_level_count: count as u32,
    sample_count: 1,
    dimension,
    format: wgpu::TextureFormat::Rgba8Unorm,
    usage: wgpu::TextureUsages::TEXTURE_BINDING
      | wgpu::TextureUsages::COPY_SRC
      | wgpu::TextureUsages::COPY_DST
      | wgpu::TextureUsages::RENDER_ATTACHMENT,
    view_formats: &[],
  });
  for level in 0..count {
    let image = texture.levels[level].as_ref().unwrap();
    let images = match texture.target {
      TEXTURE_CUBE_MAP | TEXTURE_3D | TEXTURE_2D_ARRAY => image.depth,
      _ => 1,
    };
    let Some((padded, stride)) = crate::unpack::pad_rows(
      &image.rgba,
      image.width,
      image.height,
      images,
      4,
    ) else {
      continue;
    };
    queue.write_texture(
      wgpu::TexelCopyTextureInfo {
        texture: &gpu,
        mip_level: level as u32,
        origin: wgpu::Origin3d::ZERO,
        aspect: wgpu::TextureAspect::All,
      },
      &padded,
      wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride),
        rows_per_image: Some(image.height),
      },
      wgpu::Extent3d {
        width: image.width,
        height: image.height,
        depth_or_array_layers: images,
      },
    );
  }
  let dimension = match texture.target {
    TEXTURE_CUBE_MAP => wgpu::TextureViewDimension::Cube,
    TEXTURE_3D => wgpu::TextureViewDimension::D3,
    TEXTURE_2D_ARRAY => wgpu::TextureViewDimension::D2Array,
    _ => wgpu::TextureViewDimension::D2,
  };
  texture.view = Some(gpu.create_view(&wgpu::TextureViewDescriptor {
    dimension: Some(dimension),
    mip_level_count: Some(count as u32),
    ..Default::default()
  }));
  texture.sampler = Some(make_sampler(device, texture));
  texture.gpu = Some(gpu);
}

fn make_sampler(device: &wgpu::Device, texture: &Texture) -> wgpu::Sampler {
  device.create_sampler(&wgpu::SamplerDescriptor {
    label: Some("yuzuko-webgl-sampler"),
    address_mode_u: address(texture.wrap_s),
    address_mode_v: address(texture.wrap_t),
    address_mode_w: address(texture.wrap_r),
    mag_filter: if texture.mag_filter == NEAREST {
      wgpu::FilterMode::Nearest
    } else {
      wgpu::FilterMode::Linear
    },
    min_filter: if matches!(
      texture.min_filter,
      LINEAR | LINEAR_MIPMAP_NEAREST | LINEAR_MIPMAP_LINEAR
    ) {
      wgpu::FilterMode::Linear
    } else {
      wgpu::FilterMode::Nearest
    },
    mipmap_filter: if matches!(
      texture.min_filter,
      NEAREST_MIPMAP_LINEAR | LINEAR_MIPMAP_LINEAR
    ) {
      wgpu::MipmapFilterMode::Linear
    } else {
      wgpu::MipmapFilterMode::Nearest
    },
    ..Default::default()
  })
}

fn downsample(src: &Level, target: u32) -> Level {
  let width = (src.width / 2).max(1);
  let height = (src.height / 2).max(1);
  let depth = if target == TEXTURE_3D {
    (src.depth / 2).max(1)
  } else {
    src.depth
  };
  let mut rgba = vec![0u8; (width * height * depth * 4) as usize];
  for z in 0..depth {
    for y in 0..height {
      for x in 0..width {
        let mut acc = [0u32; 4];
        let mut count = 0u32;
        let x0 = if src.width == 1 { 0 } else { x * 2 };
        let y0 = if src.height == 1 { 0 } else { y * 2 };
        let z0 = if target == TEXTURE_3D && src.depth > 1 {
          z * 2
        } else {
          z
        };
        let x_count = if src.width == 1 {
          1
        } else {
          2.min(src.width - x0)
        };
        let y_count = if src.height == 1 {
          1
        } else {
          2.min(src.height - y0)
        };
        let z_count = if target == TEXTURE_3D && src.depth > 1 {
          2.min(src.depth - z0)
        } else {
          1
        };
        for dz in 0..z_count {
          for dy in 0..y_count {
            for dx in 0..x_count {
              let at = (((z0 + dz) * src.height + (y0 + dy)) * src.width
                + (x0 + dx)) as usize
                * 4;
              for channel in 0..4 {
                acc[channel] += u32::from(src.rgba[at + channel]);
              }
              count += 1;
            }
          }
        }
        let dst = ((z * height + y) * width + x) as usize * 4;
        for channel in 0..4 {
          rgba[dst + channel] = (acc[channel] / count.max(1)) as u8;
        }
      }
    }
  }
  Level {
    width,
    height,
    depth,
    rgba,
    faces: src.faces,
  }
}

fn image_slot(target: u32) -> Option<(usize, u32, Option<usize>)> {
  if (CUBE_FACE_0..CUBE_FACE_0 + 6).contains(&target) {
    return Some((1, TEXTURE_CUBE_MAP, Some((target - CUBE_FACE_0) as usize)));
  }
  let (slot, canonical) = bind_slot(target)?;
  Some((slot, canonical, None))
}

fn bind_slot(target: u32) -> Option<(usize, u32)> {
  Some(match target {
    TEXTURE_2D => (0, TEXTURE_2D),
    TEXTURE_CUBE_MAP => (1, TEXTURE_CUBE_MAP),
    TEXTURE_3D => (2, TEXTURE_3D),
    TEXTURE_2D_ARRAY => (3, TEXTURE_2D_ARRAY),
    _ => return None,
  })
}

pub(crate) fn sampler_slot(kind: SamplerKind) -> usize {
  match kind {
    SamplerKind::D2 => 0,
    SamplerKind::Cube => 1,
    SamplerKind::D3 => 2,
    SamplerKind::D2Array => 3,
  }
}

fn key<K: Key>(raw: u64) -> K {
  K::from(KeyData::from_ffi(raw))
}

fn bytes_per_pixel(format: u32) -> Option<u32> {
  Some(match format {
    ALPHA | LUMINANCE => 1,
    LUMINANCE_ALPHA => 2,
    RGB => 3,
    RGBA => 4,
    _ => return None,
  })
}

fn uses_mipmap(filter: u32) -> bool {
  matches!(
    filter,
    NEAREST_MIPMAP_NEAREST
      | LINEAR_MIPMAP_NEAREST
      | NEAREST_MIPMAP_LINEAR
      | LINEAR_MIPMAP_LINEAR
  )
}

fn uses_known_min(filter: u32) -> bool {
  matches!(filter, NEAREST | LINEAR) || uses_mipmap(filter)
}

fn is_wrap(mode: u32) -> bool {
  matches!(mode, REPEAT | CLAMP_TO_EDGE | MIRRORED_REPEAT)
}

fn is_pot(value: u32) -> bool {
  value != 0 && value.is_power_of_two()
}

fn is_webgl2_store(pname: u32) -> bool {
  matches!(
    pname,
    UNPACK_ROW_LENGTH
      | UNPACK_SKIP_ROWS
      | UNPACK_SKIP_PIXELS
      | UNPACK_IMAGE_HEIGHT
      | UNPACK_SKIP_IMAGES
      | PACK_ROW_LENGTH
      | PACK_SKIP_ROWS
      | PACK_SKIP_PIXELS
  )
}

fn address(mode: u32) -> wgpu::AddressMode {
  match mode {
    CLAMP_TO_EDGE => wgpu::AddressMode::ClampToEdge,
    MIRRORED_REPEAT => wgpu::AddressMode::MirrorRepeat,
    _ => wgpu::AddressMode::Repeat,
  }
}

fn scale(color: u8, alpha: u8) -> u8 {
  ((u32::from(color) * u32::from(alpha) + 127) / 255) as u8
}

//! Texture objects, unpack, and sampling completeness.
//!
//! Uploaded row 0 stays texel row 0. A fragment at the bottom of the
//! framebuffer has texture `v = 0` and therefore reads that row, which is
//! the WebGL bottom. `UNPACK_FLIP_Y_WEBGL` is the only extra row swap.

use slotmap::{Key, KeyData};

use crate::engine::Engine;
use crate::glsl::{SamplerDim, SamplerKind};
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

/// `TEXTURE0` through `TEXTURE31`. `ACTIVE_TEXTURE` is the next enum.
pub(crate) const NAMED_TEXTURE_UNITS: usize = 32;

/// Per-stage counts, then the combined unit count. The enum space stops at 32.
pub(crate) fn unit_limits(stage: u32) -> (u32, u32, u32) {
  let stage = stage.min(NAMED_TEXTURE_UNITS as u32);
  let combined = stage
    .saturating_mul(2)
    .min(NAMED_TEXTURE_UNITS as u32)
    .max(stage);
  (stage, stage, combined)
}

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
const BYTE: u32 = 0x1400;
const UNSIGNED_BYTE: u32 = 0x1401;
const FLOAT: u32 = 0x1406;
const HALF_FLOAT: u32 = 0x140B;
const HALF_FLOAT_OES: u32 = 0x8D61;
const RGB8: u32 = 0x8051;
const RGBA4: u32 = 0x8056;
const RGB5_A1: u32 = 0x8057;
const RGBA8: u32 = 0x8058;
const R8_SNORM: u32 = 0x8F94;
const RG8_SNORM: u32 = 0x8F95;
const RGB8_SNORM: u32 = 0x8F96;
const RGBA8_SNORM: u32 = 0x8F97;
const RGB9_E5: u32 = 0x8C3D;
/// Not `UNSIGNED_INT_10F_11F_11F_REV` (`0x8C3B`).
const UNSIGNED_INT_5_9_9_9_REV: u32 = 0x8C3E;
const RGB565: u32 = 0x8D62;
const SRGB_EXT: u32 = 0x8C40;
const SRGB8: u32 = 0x8C41;
const SRGB_ALPHA_EXT: u32 = 0x8C42;
const SRGB8_ALPHA8: u32 = 0x8C43;
const RGBA32F: u32 = 0x8814;
const RGB32F: u32 = 0x8815;
const RGBA16F: u32 = 0x881A;
const RGB16F: u32 = 0x881B;
const RG16F: u32 = 0x822F;
const RG: u32 = 0x8227;
const RED: u32 = 0x1903;
const RED_INTEGER: u32 = 0x8D94;
const RGBA_INTEGER: u32 = 0x8D99;
const INT_TYPE: u32 = 0x1404;
const UNSIGNED_SHORT_4_4_4_4: u32 = 0x8033;
const UNSIGNED_SHORT: u32 = 0x1403;
const UNSIGNED_INT: u32 = 0x1405;
const DEPTH_COMPONENT: u32 = 0x1902;
const DEPTH_STENCIL: u32 = 0x84F9;
const UNSIGNED_INT_24_8: u32 = 0x84FA;
const DEPTH_COMPONENT16: u32 = 0x81A5;
const DEPTH_COMPONENT24: u32 = 0x81A6;
const DEPTH_COMPONENT32F: u32 = 0x8CAC;
const DEPTH24_STENCIL8: u32 = 0x88F0;
const DEPTH32F_STENCIL8: u32 = 0x8CAD;
const FLOAT_32_UNSIGNED_INT_24_8_REV: u32 = 0x8DAD;
const TEXTURE_MAX_ANISOTROPY_EXT: u32 = 0x84FE;
const TEXTURE_COMPARE_MODE: u32 = 0x884C;
const TEXTURE_MIN_LOD: u32 = 0x813A;
const TEXTURE_MAX_LOD: u32 = 0x813B;
const TEXTURE_BASE_LEVEL: u32 = 0x813C;
const TEXTURE_MAX_LEVEL: u32 = 0x813D;
const TEXTURE_IMMUTABLE_FORMAT: u32 = 0x912F;
const TEXTURE_IMMUTABLE_LEVELS: u32 = 0x82DF;
const TEXTURE_COMPARE_FUNC: u32 = 0x884D;
const COMPARE_REF_TO_TEXTURE: u32 = 0x884E;
/// Initial `TEXTURE_COMPARE_FUNC`. OpenGL ES 3.0 table 6.10.
const LEQUAL: u32 = 0x0203;

/// GPU layout of one texture. Unorm8 stays four bytes. Half float is four
/// binary16 channels and full float is four f32 channels. Signed normalized
/// 8-bit is four bytes and is not a color attachment.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum TexelKind {
  #[default]
  Rgba8,
  Rgba8Srgb,
  /// `R8_SNORM`, `RG8_SNORM`, `RGB8_SNORM`, and `RGBA8_SNORM`. Missing
  /// channels are 0 and a missing alpha is 1. wgpu's guaranteed usages for
  /// this format omit `RENDER_ATTACHMENT`.
  Rgba8Snorm,
  /// `RGB9_E5`. One packed `UNSIGNED_INT_5_9_9_9_REV` word. wgpu's guaranteed
  /// usages omit `RENDER_ATTACHMENT`.
  Rgb9e5,
  Rgba16Float,
  Rgba32Float,
  Compressed(wgpu::TextureFormat),
  /// An unnormalized integer format with four channels of `bits` each.
  Int {
    bits: u8,
    signed: bool,
  },
  /// Sampled as RGBA16F `(d, d, d, 1)`. The attachment is a depth texture.
  Depth {
    stencil: bool,
  },
}

impl TexelKind {
  pub(crate) fn gpu(self) -> wgpu::TextureFormat {
    match self {
      Self::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
      Self::Rgba8Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
      Self::Rgba8Snorm => wgpu::TextureFormat::Rgba8Snorm,
      Self::Rgb9e5 => wgpu::TextureFormat::Rgb9e5Ufloat,
      Self::Rgba16Float | Self::Depth { .. } => {
        wgpu::TextureFormat::Rgba16Float
      }
      Self::Rgba32Float => wgpu::TextureFormat::Rgba32Float,
      Self::Compressed(format) => format,
      Self::Int { bits, signed } => match (bits, signed) {
        (8, false) => wgpu::TextureFormat::Rgba8Uint,
        (8, true) => wgpu::TextureFormat::Rgba8Sint,
        (16, false) => wgpu::TextureFormat::Rgba16Uint,
        (16, true) => wgpu::TextureFormat::Rgba16Sint,
        (_, false) => wgpu::TextureFormat::Rgba32Uint,
        (_, true) => wgpu::TextureFormat::Rgba32Sint,
      },
    }
  }

  pub(crate) fn bytes(self) -> u32 {
    match self {
      Self::Rgba8 | Self::Rgba8Srgb | Self::Rgba8Snorm | Self::Rgb9e5 => 4,
      Self::Rgba16Float | Self::Depth { .. } => 8,
      Self::Rgba32Float => 16,
      Self::Compressed(_) => 0,
      Self::Int { bits, .. } => u32::from(bits) / 2,
    }
  }

  pub(crate) fn is_integer(self) -> bool {
    matches!(self, Self::Int { .. })
  }

  fn is_depth(self) -> bool {
    matches!(self, Self::Depth { .. })
  }

  fn is_compressed(self) -> bool {
    matches!(self, Self::Compressed(_))
  }
}

/// The element type of an `ArrayBufferView` passed as texture pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PixelView {
  Int8,
  Uint8,
  Int16,
  Uint16,
  Int32,
  Uint32,
  Float32,
  /// A `DataView`, `Float16Array`, `Float64Array`, or `BigInt64Array`.
  Other,
}

impl PixelView {
  /// The view type that WebGL's `texImage2D` table names for `type`.
  /// `FLOAT_32_UNSIGNED_INT_24_8_REV` takes no view.
  fn matches(self, type_: u32) -> bool {
    use crate::texformat as tf;
    let wanted = match type_ {
      BYTE => Self::Int8,
      UNSIGNED_BYTE => Self::Uint8,
      tf::SHORT => Self::Int16,
      UNSIGNED_SHORT
      | UNSIGNED_SHORT_4_4_4_4
      | tf::UNSIGNED_SHORT_5_5_5_1
      | tf::UNSIGNED_SHORT_5_6_5
      | HALF_FLOAT
      | HALF_FLOAT_OES => Self::Uint16,
      tf::INT => Self::Int32,
      UNSIGNED_INT
      | tf::UNSIGNED_INT_2_10_10_10_REV
      | tf::UNSIGNED_INT_10F_11F_11F_REV
      | UNSIGNED_INT_5_9_9_9_REV
      | UNSIGNED_INT_24_8 => Self::Uint32,
      FLOAT => Self::Float32,
      _ => return false,
    };
    self == wanted
  }
}

pub(crate) struct TextureLevel {
  pub texture: wgpu::Texture,
  pub view: wgpu::TextureView,
  /// The GPU mip that holds this level.
  pub mip_level: u32,
  /// The slice a render pass writes when the view is a 3D texture.
  pub depth_slice: Option<u32>,
  pub width: u32,
  pub height: u32,
  pub depth: bool,
  pub stencil: bool,
  pub format: wgpu::TextureFormat,
}

#[derive(Clone, Copy)]
pub(crate) struct TexEncoding {
  pub internal: u32,
  pub format: u32,
  pub type_: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct CompressedGeom {
  pub offset: [i32; 2],
  pub size: [i32; 2],
  pub depth: i32,
  pub z: i32,
  pub border: i32,
  pub sub: bool,
}

enum SubImage {
  Reuse(TexelKind),
  Mismatch,
  Classify,
}

impl TexEncoding {
  #[cfg_attr(not(test), allow(dead_code))]
  fn unorm(format: u32) -> Self {
    Self {
      internal: format,
      format,
      type_: UNSIGNED_BYTE,
    }
  }
}

const PACK_ALIGNMENT: u32 = 0x0D05;
const UNPACK_ALIGNMENT: u32 = 0x0CF5;
const UNPACK_ROW_LENGTH: u32 = 0x0CF2;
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
  /// `0` until the first successful bind. `isTexture` stays false until then.
  pub(crate) target: u32,
  levels: Vec<Option<Level>>,
  /// Transfer format of the last definition. `texSubImage` must match it.
  format: u32,
  type_: u32,
  /// Sized internal format. An unsized copy records the source's effective format.
  internal: u32,
  texel: TexelKind,
  min_filter: u32,
  mag_filter: u32,
  wrap_s: u32,
  wrap_t: u32,
  wrap_r: u32,
  /// `TEXTURE_MAX_ANISOTROPY_EXT`. The GPU sampler rounds this float.
  anisotropy: f32,
  /// `NONE` until `COMPARE_REF_TO_TEXTURE`. WebGL 1 rejects the pname.
  compare_mode: u32,
  compare_func: u32,
  /// `TEXTURE_BASE_LEVEL` and `TEXTURE_MAX_LEVEL` as set. An immutable
  /// texture clamps them to its levels when it samples.
  base_level: u32,
  max_level: u32,
  /// `TEXTURE_MIN_LOD` and `TEXTURE_MAX_LOD`. A bound sampler object
  /// overrides them.
  min_lod: f32,
  max_lod: f32,
  immutable: bool,
  /// The level that GPU mip 0 holds. It is the first defined level, or the
  /// base level when the chain from the first defined level does not reach it.
  gpu_base: u32,
  pub(crate) view: Option<wgpu::TextureView>,
  pub(crate) sampler: Option<wgpu::Sampler>,
  gpu: Option<wgpu::Texture>,
  depth_gpu: Option<wgpu::Texture>,
  /// The depth view and comparison sampler a shadow sampler reads, kept while
  /// the state in its key is unchanged.
  shadow: Option<(ShadowKey, wgpu::TextureView, wgpu::Sampler)>,
  /// The depth attachment was written after the RGBA16F sample image.
  sample_stale: bool,
  /// Set by `deleteTexture`. `isTexture` is false. The image stays while
  /// an unbound framebuffer still attaches it.
  pub(crate) deleted: bool,
}

impl Texture {
  fn new() -> Self {
    Self {
      target: 0,
      levels: Vec::new(),
      format: 0,
      type_: 0,
      internal: 0,
      texel: TexelKind::Rgba8,
      min_filter: NEAREST_MIPMAP_LINEAR,
      mag_filter: LINEAR,
      wrap_s: REPEAT,
      wrap_t: REPEAT,
      wrap_r: REPEAT,
      anisotropy: 1.0,
      compare_mode: 0,
      compare_func: LEQUAL,
      base_level: 0,
      max_level: 1000,
      min_lod: -1000.0,
      max_lod: 1000.0,
      immutable: false,
      gpu_base: 0,
      view: None,
      sampler: None,
      gpu: None,
      depth_gpu: None,
      shadow: None,
      sample_stale: false,
      deleted: false,
    }
  }

  /// `false` when this color image has no alpha channel. Those formats are
  /// stored as RGBA, and that channel stays 1.
  pub(crate) fn color_alpha(&self) -> bool {
    !matches!(
      self.internal,
      RGB | RGB8 | RGB565 | SRGB_EXT | SRGB8 | RGB16F | RGB32F
    ) && self.format != RGB
  }

  /// The channels the image format has. A sized format names them. An
  /// unsized `RGB` image has three.
  pub(crate) fn color_channels(&self) -> u8 {
    match crate::texformat::sized_color(self.internal) {
      Some(sized) => crate::texformat::channel_count(sized.format),
      None if !self.color_alpha() => 3,
      None => 4,
    }
  }

  /// The internal format the images were defined with.
  pub(crate) fn internal_format(&self) -> u32 {
    self.internal
  }

  /// Sized color format of this image. An unsized definition is `RGBA8`,
  /// except `RGB` and `SRGB_EXT`, which are `RGB8`.
  pub(crate) fn sized_color(&self) -> u32 {
    match self.internal {
      RGBA4 | RGB5_A1 | RGBA8 | RGB8 | RGB565 | SRGB8 | SRGB8_ALPHA8 => {
        self.internal
      }
      RGB | SRGB_EXT => RGB8,
      _ => RGBA8,
    }
  }

  /// One layer of a depth mip as a framebuffer attachment. A 2D image is
  /// layer 0, a cube face is its layer, and so is a 2D-array layer.
  fn depth_level(&self, level: u32, layer: u32) -> Option<TextureLevel> {
    let TexelKind::Depth { stencil } = self.texel else {
      return None;
    };
    let image = self.levels.get(level as usize)?.as_ref()?;
    if image.width == 0 || image.height == 0 || layer >= image.depth {
      return None;
    }
    let gpu = self.depth_gpu.as_ref()?;
    let mip = self.gpu_mip(gpu, level)?;
    Some(TextureLevel {
      texture: gpu.clone(),
      view: layer_view(gpu, mip, layer, wgpu::TextureAspect::All),
      mip_level: mip,
      depth_slice: None,
      width: image.width,
      height: image.height,
      depth: true,
      stencil,
      format: if stencil {
        wgpu::TextureFormat::Depth32FloatStencil8
      } else {
        wgpu::TextureFormat::Depth32Float
      },
    })
  }

  /// One mip as a framebuffer attachment. Depth textures attach the depth image.
  pub(crate) fn attachment(&self, level: u32) -> Option<TextureLevel> {
    if self.target == TEXTURE_3D || self.target == TEXTURE_2D_ARRAY {
      return None;
    }
    let image = self.levels.get(level as usize)?.as_ref()?;
    if image.width == 0 || image.height == 0 {
      return None;
    }
    if self.texel.is_depth() {
      return self.depth_level(level, 0);
    }
    let gpu = self.gpu.as_ref()?;
    let mip = self.gpu_mip(gpu, level)?;
    let view = gpu.create_view(&wgpu::TextureViewDescriptor {
      base_mip_level: mip,
      mip_level_count: Some(1),
      dimension: Some(if self.target == TEXTURE_CUBE_MAP {
        wgpu::TextureViewDimension::D2Array
      } else {
        wgpu::TextureViewDimension::D2
      }),
      ..Default::default()
    });
    Some(TextureLevel {
      texture: gpu.clone(),
      view,
      mip_level: mip,
      depth_slice: None,
      width: image.width,
      height: image.height,
      depth: false,
      stencil: false,
      format: self.texel.gpu(),
    })
  }

  pub(crate) fn target_cube(&self) -> bool {
    self.target == TEXTURE_CUBE_MAP
  }

  /// One defined cube face as a 2D framebuffer attachment.
  pub(crate) fn attachment_cube(
    &self,
    level: u32,
    face: u32,
  ) -> Option<TextureLevel> {
    if self.target != TEXTURE_CUBE_MAP
      || face >= 6
      || self.texel.is_compressed()
    {
      return None;
    }
    if self.texel.is_depth() {
      let defined = self
        .levels
        .get(level as usize)?
        .as_ref()
        .is_some_and(|image| image.faces & (1u8 << face) != 0);
      return if defined {
        self.depth_level(level, face)
      } else {
        None
      };
    }
    let image = self.levels.get(level as usize)?.as_ref()?;
    if image.width == 0 || image.height == 0 || image.faces & (1u8 << face) == 0
    {
      return None;
    }
    let gpu = self.gpu.as_ref()?;
    let mip = self.gpu_mip(gpu, level)?;
    let view = gpu.create_view(&wgpu::TextureViewDescriptor {
      base_mip_level: mip,
      mip_level_count: Some(1),
      base_array_layer: face,
      array_layer_count: Some(1),
      dimension: Some(wgpu::TextureViewDimension::D2),
      ..Default::default()
    });
    Some(TextureLevel {
      texture: gpu.clone(),
      view,
      mip_level: mip,
      depth_slice: None,
      width: image.width,
      height: image.height,
      depth: false,
      stencil: false,
      format: self.texel.gpu(),
    })
  }

  /// `TEXTURE_2D_ARRAY` and `TEXTURE_3D` attach one layer or slice.
  pub(crate) fn layered(&self) -> bool {
    self.target == TEXTURE_2D_ARRAY || self.target == TEXTURE_3D
  }

  /// Whether one color layer of this image may be attached.
  ///
  /// A texture that is not a 2D array or a 3D texture is `INVALID_OPERATION`. A defined level whose depth does not
  /// include `layer` is `INVALID_VALUE`. An undefined level inside the mip
  /// limit is stored and fails completeness later.
  pub(crate) fn layer_attachment(
    &self,
    level: u32,
    layer: u32,
  ) -> Result<(), u32> {
    const INVALID_VALUE: u32 = 0x0501;
    const INVALID_OPERATION: u32 = 0x0502;
    if !self.layered() {
      return Err(INVALID_OPERATION);
    }
    if let Some(depth) = self
      .levels
      .get(level as usize)
      .and_then(|level| level.as_ref())
      .map(|image| image.depth)
      && layer >= depth
    {
      return Err(INVALID_VALUE);
    }
    Ok(())
  }

  /// A 2D view of one 2D-array layer.
  ///
  /// A compressed image and a missing GPU texture return `None`, so the
  /// framebuffer stays incomplete. `create_view` is only called when the
  /// level exists and `layer` is inside its depth.
  pub(crate) fn attachment_layer(
    &self,
    level: u32,
    layer: u32,
  ) -> Option<TextureLevel> {
    if !self.layered() || self.texel.is_compressed() {
      return None;
    }
    if self.texel.is_depth() {
      return self.depth_level(level, layer);
    }
    let image = self.levels.get(level as usize)?.as_ref()?;
    if image.width == 0 || image.height == 0 || layer >= image.depth {
      return None;
    }
    let gpu = self.gpu.as_ref()?;
    let mip = self.gpu_mip(gpu, level)?;
    // wgpu has no 2D view of a 3D texture. A render pass writes one slice
    // of a 3D view instead.
    if self.target == TEXTURE_3D {
      let view = gpu.create_view(&wgpu::TextureViewDescriptor {
        base_mip_level: mip,
        mip_level_count: Some(1),
        dimension: Some(wgpu::TextureViewDimension::D3),
        ..Default::default()
      });
      return Some(TextureLevel {
        texture: gpu.clone(),
        view,
        mip_level: mip,
        depth_slice: Some(layer),
        width: image.width,
        height: image.height,
        depth: false,
        stencil: false,
        format: self.texel.gpu(),
      });
    }
    let view = gpu.create_view(&wgpu::TextureViewDescriptor {
      base_mip_level: mip,
      mip_level_count: Some(1),
      base_array_layer: layer,
      array_layer_count: Some(1),
      dimension: Some(wgpu::TextureViewDimension::D2),
      ..Default::default()
    });
    Some(TextureLevel {
      texture: gpu.clone(),
      view,
      mip_level: mip,
      depth_slice: None,
      width: image.width,
      height: image.height,
      depth: false,
      stencil: false,
      format: self.texel.gpu(),
    })
  }

  /// What a sampler reads from this texture: float, signed or unsigned
  /// integer, or depth. Compressed and normalized formats read as float.
  pub(crate) fn sample_class(&self) -> TextureClass {
    texture_class(self.internal, self.format, self.type_)
  }

  /// Whether the image is a normalized format stored as binary16, as
  /// `RGB10_A2` is, so `readPixels` reads it as unsigned bytes.
  pub(crate) fn normalized_half(&self) -> bool {
    self.internal == 0x8059 && self.texel == TexelKind::Rgba16Float
  }

  /// Whether the stored image is an unnormalized integer format.
  pub(crate) fn texel_is_integer(&self) -> bool {
    self.texel.is_integer()
  }

  /// `TEXTURE_COMPARE_MODE`. A bound sampler object overrides it.
  pub(crate) fn compare_mode(&self) -> u32 {
    self.compare_mode
  }

  /// The depth image and a comparison sampler for a shadow sampler. The view
  /// holds the sampled levels of the depth attachment, so it reads what a draw
  /// or an upload last stored. `None` when the texture has no depth image.
  pub(crate) fn shadow_pair(
    &mut self,
    device: &wgpu::Device,
  ) -> Option<(wgpu::TextureView, wgpu::Sampler)> {
    let gpu = self.depth_gpu.as_ref()?;
    let (base, max) = self.sampled_levels();
    let key = ShadowKey {
      levels: (base, max),
      filters: (self.min_filter, self.mag_filter),
      wraps: (self.wrap_s, self.wrap_t, self.wrap_r),
      lods: (self.min_lod.to_bits(), self.max_lod.to_bits()),
      compare_func: self.compare_func,
    };
    if let Some((stored, view, sampler)) = &self.shadow
      && *stored == key
    {
      return Some((view.clone(), sampler.clone()));
    }
    let first = self.gpu_mip(gpu, base)?;
    let last = max
      .saturating_sub(self.gpu_base)
      .clamp(first, gpu.mip_level_count() - 1);
    let dimension = match self.target {
      TEXTURE_CUBE_MAP => wgpu::TextureViewDimension::Cube,
      TEXTURE_2D_ARRAY => wgpu::TextureViewDimension::D2Array,
      _ => wgpu::TextureViewDimension::D2,
    };
    let view = gpu.create_view(&wgpu::TextureViewDescriptor {
      label: Some("yuzuko-webgl-shadow"),
      dimension: Some(dimension),
      aspect: wgpu::TextureAspect::DepthOnly,
      base_mip_level: first,
      mip_level_count: Some(last - first + 1),
      ..Default::default()
    });
    let sampler = sampling_sampler(
      device,
      self.min_filter,
      self.mag_filter,
      self.wrap_s,
      self.wrap_t,
      self.wrap_r,
      1,
      self.min_lod,
      self.max_lod,
      crate::draw::compare(self.compare_func),
    );
    self.shadow = Some((key, view.clone(), sampler.clone()));
    Some((view, sampler))
  }

  /// The GPU mip that holds `level`, when the GPU texture has it.
  fn gpu_mip(&self, gpu: &wgpu::Texture, level: u32) -> Option<u32> {
    let mip = level.checked_sub(self.gpu_base)?;
    (mip < gpu.mip_level_count()).then_some(mip)
  }

  /// The levels sampling uses. ES 3.0 §3.8.10 clamps an immutable
  /// texture's base to its last level, and its max between the base and that
  /// level.
  fn sampled_levels(&self) -> (u32, u32) {
    if self.immutable {
      let last = (self.levels.len() as u32).saturating_sub(1);
      let base = self.base_level.min(last);
      (base, self.max_level.clamp(base, last))
    } else {
      (self.base_level, self.max_level)
    }
  }

  /// The view an integer sampler reads. A min filter without mipmaps reads
  /// only the base level, so the view holds only that level and the
  /// shader's level choice stays there.
  /// The wrap modes and level-of-detail range an integer sampler applies in
  /// the shader: `(s, t, r, 0)` as 0 clamp, 1 repeat, 2 mirrored repeat,
  /// then `(min_lod, max_lod, 0, 0)`. A bound sampler object overrides them.
  pub(crate) fn integer_state(&self, sample: Option<SampleState>) -> [f32; 8] {
    let code = |mode: u32| match mode {
      REPEAT => 1.0,
      MIRRORED_REPEAT => 2.0,
      _ => 0.0,
    };
    let (wrap_s, wrap_t, wrap_r, min_lod, max_lod) = match sample {
      Some(state) => (
        state.wrap_s,
        state.wrap_t,
        state.wrap_r,
        state.min_lod,
        state.max_lod,
      ),
      None => (
        self.wrap_s,
        self.wrap_t,
        self.wrap_r,
        self.min_lod,
        self.max_lod,
      ),
    };
    // A NaN bound reads as the default, and GLSL `clamp` needs min <= max.
    let min_lod = if min_lod.is_nan() { -1000.0 } else { min_lod };
    let max_lod = if max_lod.is_nan() {
      1000.0
    } else {
      max_lod.max(min_lod)
    };
    [
      code(wrap_s),
      code(wrap_t),
      code(wrap_r),
      0.0,
      min_lod,
      max_lod,
      0.0,
      0.0,
    ]
  }

  pub(crate) fn integer_view(
    &self,
    sample: Option<SampleState>,
  ) -> Option<wgpu::TextureView> {
    let view = self.view.clone()?;
    let min_filter = sample
      .map(|state| state.min_filter)
      .unwrap_or(self.min_filter);
    if uses_mipmap(min_filter) {
      return Some(view);
    }
    self.sample_view_levels(true)
  }

  /// The view a sampler reads, from the base level through the max level
  /// or the last GPU mip. `None` when the GPU texture lacks the base level.
  fn sample_view(&self) -> Option<wgpu::TextureView> {
    self.sample_view_levels(false)
  }

  fn sample_view_levels(&self, base_only: bool) -> Option<wgpu::TextureView> {
    let gpu = self.gpu.as_ref()?;
    let (base, max) = self.sampled_levels();
    let first = self.gpu_mip(gpu, base)?;
    let last = if base_only {
      first
    } else {
      max
        .saturating_sub(self.gpu_base)
        .clamp(first, gpu.mip_level_count() - 1)
    };
    let dimension = match self.target {
      // The shader reads an integer cube as a six-layer array.
      TEXTURE_CUBE_MAP if self.texel.is_integer() => {
        wgpu::TextureViewDimension::D2Array
      }
      TEXTURE_CUBE_MAP => wgpu::TextureViewDimension::Cube,
      TEXTURE_3D => wgpu::TextureViewDimension::D3,
      TEXTURE_2D_ARRAY => wgpu::TextureViewDimension::D2Array,
      _ => wgpu::TextureViewDimension::D2,
    };
    Some(gpu.create_view(&wgpu::TextureViewDescriptor {
      dimension: Some(dimension),
      base_mip_level: first,
      mip_level_count: Some(last - first + 1),
      ..Default::default()
    }))
  }

  pub(crate) fn is_complete(
    &self,
    version: u8,
    half_linear: bool,
    float_linear: bool,
    sample: Option<SampleState>,
  ) -> bool {
    let (base_level, max_level) = self.sampled_levels();
    let Some(base) = self
      .levels
      .get(base_level as usize)
      .and_then(|level| level.as_ref())
    else {
      return false;
    };
    if base.width == 0 || base.height == 0 || self.view.is_none() {
      return false;
    }
    let min_filter = sample
      .map(|state| state.min_filter)
      .unwrap_or(self.min_filter);
    let mag_filter = sample
      .map(|state| state.mag_filter)
      .unwrap_or(self.mag_filter);
    let wrap_s = sample.map(|state| state.wrap_s).unwrap_or(self.wrap_s);
    let wrap_t = sample.map(|state| state.wrap_t).unwrap_or(self.wrap_t);
    let mipmapped = uses_mipmap(min_filter);
    if version < 2 && self.target == TEXTURE_2D {
      let npot = !is_pot(base.width) || !is_pot(base.height);
      let clamped = wrap_s == CLAMP_TO_EDGE && wrap_t == CLAMP_TO_EDGE;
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
    let linear = mag_filter == LINEAR
      || matches!(
        min_filter,
        LINEAR | LINEAR_MIPMAP_NEAREST | LINEAR_MIPMAP_LINEAR
      );
    // OpenGL ES 3.0 §3.8.13: an integer image is complete only with nearest
    // filtering, including between mip levels.
    if self.texel.is_integer()
      && (linear || min_filter == NEAREST_MIPMAP_LINEAR)
    {
      return false;
    }
    if linear {
      let allowed = match self.texel {
        TexelKind::Rgba16Float => half_linear,
        TexelKind::Rgba32Float => float_linear,
        // The sample image is RGBA16F, which the device can filter.
        TexelKind::Depth { .. } | TexelKind::Compressed(_) => true,
        TexelKind::Rgba8
        | TexelKind::Rgba8Srgb
        | TexelKind::Rgba8Snorm
        | TexelKind::Rgb9e5 => true,
        TexelKind::Int { .. } => false,
      };
      if !allowed {
        return false;
      }
    }
    if !mipmapped {
      return true;
    }
    // The levels a mipmapped sampler reads have to be on the GPU.
    let Some(top) = self.mipmap_top(base_level, max_level) else {
      return false;
    };
    let Some(gpu) = self.gpu.as_ref() else {
      return false;
    };
    self.mipmap_complete(base_level, max_level)
      && self.gpu_mip(gpu, base_level).is_some()
      && self.gpu_mip(gpu, top).is_some()
  }

  /// `q` of ES 3.0 §3.8.10: the last level a mipmapped sampler reads, which
  /// is the 1×1 level of the base image or the max level. `None` when the
  /// base image is missing or empty.
  fn mipmap_top(&self, base_level: u32, max_level: u32) -> Option<u32> {
    let base = self.levels.get(base_level as usize)?.as_ref()?;
    let span = if self.target == TEXTURE_3D {
      base.width.max(base.height).max(base.depth)
    } else {
      base.width.max(base.height)
    };
    if span == 0 || base.height == 0 || base.depth == 0 {
      return None;
    }
    Some(base_level.saturating_add(span.ilog2()).min(max_level))
  }

  /// ES 3.0 §3.8.13: the base is no higher than the max, and every level
  /// from the base through `q` is defined with half the size of the one
  /// before. A cube defines all six faces of each.
  fn mipmap_complete(&self, base_level: u32, max_level: u32) -> bool {
    if base_level > max_level {
      return false;
    }
    let Some(top) = self.mipmap_top(base_level, max_level) else {
      return false;
    };
    let Some(base) = self
      .levels
      .get(base_level as usize)
      .and_then(|level| level.as_ref())
    else {
      return false;
    };
    (base_level..=top).all(|level| {
      let shift = level - base_level;
      let Some(image) = self
        .levels
        .get(level as usize)
        .and_then(|item| item.as_ref())
      else {
        return false;
      };
      let depth = if self.target == TEXTURE_3D {
        (base.depth >> shift).max(1)
      } else {
        base.depth
      };
      image.width == (base.width >> shift).max(1)
        && image.height == (base.height >> shift).max(1)
        && image.depth == depth
        && image.faces == base.faces
    })
  }

  /// ES 3.0 §4.4.4.2: a level of a mutable texture attaches only inside
  /// `[level_base, q]`, and a level other than the base needs a
  /// mipmap-complete texture. WebGL 1 has no such rule.
  pub(crate) fn level_attachable(&self, version: u8, level: u32) -> bool {
    if version < 2 || self.immutable {
      return true;
    }
    let (base, max) = self.sampled_levels();
    let Some(top) = self.mipmap_top(base, max) else {
      return false;
    };
    (base..=top).contains(&level)
      && (level == base || self.mipmap_complete(base, max))
  }

  /// ES 3.0 §4.4.3.2: whether a draw that samples this complete texture
  /// reads `level`. A filter without mipmaps reads only the base level.
  pub(crate) fn samples_level(
    &self,
    level: u32,
    sample: Option<SampleState>,
  ) -> bool {
    let min_filter = sample
      .map(|state| state.min_filter)
      .unwrap_or(self.min_filter);
    let (base, max) = self.sampled_levels();
    let top = if uses_mipmap(min_filter) {
      self.mipmap_top(base, max).unwrap_or(base)
    } else {
      base
    };
    (base..=top).contains(&level)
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
    if unit >= self.max_combined_textures as usize {
      self.set_error(INVALID_VALUE);
      return;
    }
    if self.draw.units.get(unit).is_none() {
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
    if stored.deleted {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if stored.target == 0 {
      stored.target = canonical;
    } else if stored.target != canonical {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.draw.units[unit].bound[slot] = Some(key);
  }

  pub fn active_texture(&mut self, texture: u32) {
    let combined = self.max_combined_textures;
    if texture < TEXTURE0 || texture - TEXTURE0 >= combined {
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
        let Ok(value) = u32::try_from(param) else {
          self.set_error(INVALID_VALUE);
          return;
        };
        match pname {
          PACK_ROW_LENGTH => self.pack_row_length = value,
          PACK_SKIP_PIXELS => self.pack_skip_pixels = value,
          _ => self.pack_skip_rows = value,
        }
      }
      _ => self.set_error(INVALID_ENUM),
    }
  }

  pub fn tex_parameteri(&mut self, target: u32, pname: u32, param: i32) {
    let Some(key) = self.bound_key(target) else {
      return;
    };
    if pname == TEXTURE_MAX_ANISOTROPY_EXT {
      self.tex_parameter_anisotropy(target, f64::from(param));
      return;
    }
    if matches!(pname, TEXTURE_MIN_LOD | TEXTURE_MAX_LOD) {
      self.tex_parameter_lod(target, pname, param as f32);
      return;
    }
    let value = param as u32;
    let webgl2 = self.version >= 2;
    if webgl2 && matches!(pname, TEXTURE_BASE_LEVEL | TEXTURE_MAX_LEVEL) {
      self.tex_parameter_level(key, pname, param);
      return;
    }
    let valid = match pname {
      TEXTURE_MIN_FILTER => uses_known_min(value),
      TEXTURE_MAG_FILTER => matches!(value, NEAREST | LINEAR),
      TEXTURE_WRAP_S | TEXTURE_WRAP_T | TEXTURE_WRAP_R => is_wrap(value),
      TEXTURE_COMPARE_MODE if webgl2 => {
        value == 0 || value == COMPARE_REF_TO_TEXTURE
      }
      TEXTURE_COMPARE_FUNC if webgl2 => crate::draw::compare(value).is_some(),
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
      TEXTURE_COMPARE_MODE => texture.compare_mode = value,
      TEXTURE_COMPARE_FUNC => texture.compare_func = value,
      _ => {}
    }
    if texture.view.is_some() {
      texture.sampler = Some(make_sampler(&device, texture));
    }
  }

  /// `TEXTURE_MIN_LOD` and `TEXTURE_MAX_LOD` keep the float. WebGL 1
  /// rejects them.
  pub fn tex_parameter_lod(&mut self, target: u32, pname: u32, param: f32) {
    let Some(key) = self.bound_key(target) else {
      return;
    };
    if self.version < 2 {
      self.set_error(INVALID_ENUM);
      return;
    }
    let device = self.device.clone();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if pname == TEXTURE_MIN_LOD {
      texture.min_lod = param;
    } else {
      texture.max_lod = param;
    }
    if texture.view.is_some() {
      texture.sampler = Some(make_sampler(&device, texture));
    }
  }

  /// `TEXTURE_BASE_LEVEL` and `TEXTURE_MAX_LEVEL`. A negative level is
  /// `INVALID_VALUE`. The sample view follows the new range. A base level
  /// that the GPU texture does not hold rebuilds it from that level.
  fn tex_parameter_level(&mut self, key: TexKey, pname: u32, param: i32) {
    let Ok(level) = u32::try_from(param) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    let device = self.device.clone();
    let queue = self.queue();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if pname == TEXTURE_BASE_LEVEL {
      texture.base_level = level;
    } else {
      texture.max_level = level;
    }
    let Some(gpu) = texture.gpu.clone() else {
      if texture.levels.iter().any(Option::is_some) {
        rebuild(&device, &queue, texture);
      }
      return;
    };
    let (base, _) = texture.sampled_levels();
    let defined = texture
      .levels
      .get(base as usize)
      .is_some_and(Option::is_some);
    if defined && texture.gpu_mip(&gpu, base).is_none() {
      rebuild(&device, &queue, texture);
    } else {
      texture.view = texture.sample_view();
    }
  }

  /// `TEXTURE_MAX_ANISOTROPY_EXT` keeps the float. The range is 1 through 16.
  pub fn tex_parameter_anisotropy(&mut self, target: u32, param: f64) {
    let Some(key) = self.bound_key(target) else {
      return;
    };
    if !self.caps.anisotropic {
      self.set_error(INVALID_ENUM);
      return;
    }
    if !param.is_finite() || param < 1.0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let device = self.device.clone();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    texture.anisotropy = (param as f32).clamp(1.0, 16.0);
    if texture.view.is_some() {
      texture.sampler = Some(make_sampler(&device, texture));
    }
  }

  pub fn tex_parameter(
    &mut self,
    target: u32,
    pname: u32,
  ) -> Option<TexParameter> {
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
        texture.anisotropy,
        texture.compare_mode,
        texture.compare_func,
        texture.base_level,
        texture.max_level,
        texture.min_lod,
        texture.max_lod,
        texture.immutable,
        if texture.immutable {
          texture.levels.len() as u32
        } else {
          0
        },
      )
    };
    let webgl2 = self.version >= 2;
    match pname {
      TEXTURE_BASE_LEVEL if webgl2 => Some(TexParameter::Int(stored.8)),
      TEXTURE_MAX_LEVEL if webgl2 => Some(TexParameter::Int(stored.9)),
      TEXTURE_MIN_LOD if webgl2 => Some(TexParameter::Float(stored.10)),
      TEXTURE_MAX_LOD if webgl2 => Some(TexParameter::Float(stored.11)),
      TEXTURE_IMMUTABLE_FORMAT if webgl2 => Some(TexParameter::Bool(stored.12)),
      TEXTURE_IMMUTABLE_LEVELS if webgl2 => Some(TexParameter::Int(stored.13)),
      TEXTURE_MIN_FILTER => Some(TexParameter::Int(stored.0)),
      TEXTURE_MAG_FILTER => Some(TexParameter::Int(stored.1)),
      TEXTURE_WRAP_S => Some(TexParameter::Int(stored.2)),
      TEXTURE_WRAP_T => Some(TexParameter::Int(stored.3)),
      TEXTURE_WRAP_R => Some(TexParameter::Int(stored.4)),
      TEXTURE_MAX_ANISOTROPY_EXT if self.caps.anisotropic => {
        Some(TexParameter::Float(stored.5))
      }
      TEXTURE_COMPARE_MODE if self.version >= 2 => {
        Some(TexParameter::Int(stored.6))
      }
      TEXTURE_COMPARE_FUNC if self.version >= 2 => {
        Some(TexParameter::Int(stored.7))
      }
      _ => {
        self.set_error(INVALID_ENUM);
        None
      }
    }
  }

  #[cfg_attr(not(test), allow(dead_code))]
  pub fn tex_image_2d(
    &mut self,
    target: u32,
    level: i32,
    size: [i32; 2],
    format: u32,
    pixels: &[u8],
  ) {
    self.tex_image_2d_encoded(
      target,
      level,
      size,
      TexEncoding::unorm(format),
      pixels,
    );
  }

  pub(crate) fn tex_image_2d_encoded(
    &mut self,
    target: u32,
    level: i32,
    size: [i32; 2],
    encoding: TexEncoding,
    pixels: &[u8],
  ) {
    self.define_image(
      target,
      level,
      [0, 0, 0],
      [size[0], size[1], 1],
      encoding,
      (pixels, false),
    );
  }

  #[cfg_attr(not(test), allow(dead_code))]
  pub fn tex_sub_image_2d(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 2],
    size: [i32; 2],
    format: u32,
    pixels: &[u8],
  ) {
    self.tex_sub_image_2d_encoded(
      target,
      level,
      offset,
      size,
      TexEncoding::unorm(format),
      pixels,
    );
  }

  pub(crate) fn tex_sub_image_2d_encoded(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 2],
    size: [i32; 2],
    encoding: TexEncoding,
    pixels: &[u8],
  ) {
    self.define_image(
      target,
      level,
      [offset[0], offset[1], 0],
      [size[0], size[1], 1],
      encoding,
      (pixels, true),
    );
  }

  #[cfg_attr(not(test), allow(dead_code))]
  pub fn tex_image_3d(
    &mut self,
    target: u32,
    level: i32,
    size: [i32; 3],
    format: u32,
    pixels: &[u8],
  ) {
    self.tex_image_3d_encoded(
      target,
      level,
      size,
      TexEncoding::unorm(format),
      pixels,
    );
  }

  pub(crate) fn tex_image_3d_encoded(
    &mut self,
    target: u32,
    level: i32,
    size: [i32; 3],
    encoding: TexEncoding,
    pixels: &[u8],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.define_image(
      target,
      level,
      [0, 0, 0],
      size,
      encoding,
      (pixels, false),
    );
  }

  #[cfg_attr(not(test), allow(dead_code))]
  pub fn tex_sub_image_3d(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    size: [i32; 3],
    format: u32,
    pixels: &[u8],
  ) {
    self.tex_sub_image_3d_encoded(
      target,
      level,
      offset,
      size,
      TexEncoding::unorm(format),
      pixels,
    );
  }

  pub(crate) fn tex_sub_image_3d_encoded(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    size: [i32; 3],
    encoding: TexEncoding,
    pixels: &[u8],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.define_image(target, level, offset, size, encoding, (pixels, true));
  }

  pub fn copy_tex_image_2d(
    &mut self,
    target: u32,
    level: i32,
    internal: u32,
    origin: [i32; 2],
    size: [i32; 2],
    border: i32,
  ) {
    if border != 0 || !copy_size_ok(level, size, &[]) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if !is_copy_2d_target(target) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some((key, _)) = self.image_target(target) else {
      return;
    };
    if self
      .draw
      .textures
      .get(key)
      .is_some_and(|texture| texture.immutable)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // GLES 3.0 §3.7.2: an unsized copy records the source effective format.
    // A sized copy that names a different format is `INVALID_OPERATION`.
    let Some(source) = self.read_color_sized() else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(effective) = copy_effective(internal, source) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let encoding = copy_image_encoding(effective);
    let Some(kind) = self.copy_kind(encoding) else {
      return;
    };
    // The destination image is also the read color buffer.
    if self.copies_read_attachment(key, level, 0) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.copy_defined(
      target,
      level,
      [0, 0, 0],
      origin,
      size,
      encoding,
      kind,
      false,
    );
  }

  pub fn copy_tex_sub_image_2d(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 2],
    origin: [i32; 2],
    size: [i32; 2],
  ) {
    self.copy_sub_image(
      target,
      level,
      [offset[0], offset[1], 0],
      origin,
      size,
      false,
    );
  }

  pub fn copy_tex_sub_image_3d(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    origin: [i32; 2],
    size: [i32; 2],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !matches!(target, TEXTURE_3D | TEXTURE_2D_ARRAY) {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.copy_sub_image(target, level, offset, origin, size, true);
  }

  fn copy_sub_image(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    origin: [i32; 2],
    size: [i32; 2],
    volume: bool,
  ) {
    if !copy_size_ok(level, size, &offset) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if !volume && !is_copy_2d_target(target) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some((key, _)) = self.image_target(target) else {
      return;
    };
    let Some(encoding) = self.draw.textures.get(key).and_then(|texture| {
      let present = texture
        .levels
        .get(level as usize)
        .and_then(|level| level.as_ref())
        .is_some();
      if !present || texture.format == 0 {
        return None;
      }
      sub_copy_encoding(texture)
    }) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(kind) = self.copy_kind(encoding) else {
      return;
    };
    // A different level or layer of the attached texture is not the same image.
    if self.copies_read_attachment(key, level, offset[2]) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self
      .copy_defined(target, level, offset, origin, size, encoding, kind, true);
  }

  fn copies_read_attachment(
    &self,
    texture: TexKey,
    level: i32,
    layer: i32,
  ) -> bool {
    let (Ok(level), Ok(layer)) = (u32::try_from(level), u32::try_from(layer))
    else {
      return false;
    };
    self.read_color_image().is_some_and(
      |(attached, attached_level, attached_layer)| {
        attached == texture
          && attached_level == level
          && attached_layer == layer
      },
    )
  }

  fn copy_kind(&mut self, encoding: TexEncoding) -> Option<TexelKind> {
    match self.classify_texels(encoding) {
      Ok(kind) if matches!(kind, TexelKind::Rgba8 | TexelKind::Rgba8Srgb) => {
        Some(kind)
      }
      Ok(_) => {
        self.set_error(INVALID_OPERATION);
        None
      }
      Err(error) => {
        self.set_error(error);
        None
      }
    }
  }

  #[allow(clippy::too_many_arguments)]
  fn copy_defined(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    origin: [i32; 2],
    size: [i32; 2],
    encoding: TexEncoding,
    kind: TexelKind,
    sub: bool,
  ) {
    let pixels = match self.copy_read(origin, size) {
      Ok(Some(rgba)) => self.convert_copy(&rgba, kind, encoding.format),
      Ok(None) => Vec::new(),
      Err(()) => return,
    };
    self.with_raw_unpack(|engine| {
      engine.define_image(
        target,
        level,
        offset,
        [size[0], size[1], 1],
        encoding,
        (&pixels, sub),
      );
    });
  }

  fn copy_read(
    &mut self,
    origin: [i32; 2],
    size: [i32; 2],
  ) -> Result<Option<Vec<u8>>, ()> {
    if self.version >= 2 && self.read_source() == 0 {
      self.set_error(INVALID_OPERATION);
      return Err(());
    }
    if size[0] == 0 || size[1] == 0 {
      if self.read_images().is_none() {
        return Err(());
      }
      return Ok(None);
    }
    self
      .read_color_tight(origin[0], origin[1], size[0], size[1])
      .map(Some)
  }

  fn convert_copy(&self, rgba: &[u8], kind: TexelKind, format: u32) -> Vec<u8> {
    let mut rgba = rgba.to_vec();
    let destination = if matches!(kind, TexelKind::Rgba8Srgb) {
      yuzuko_image::ColorSpace::Srgb
    } else {
      self.drawing_buffer_color_space
    };
    yuzuko_image::convert_rgba8(
      &mut rgba,
      self.drawing_buffer_color_space,
      destination,
    );
    pack_copy_channels(&rgba, format)
  }

  /// `copyTex*` does not apply unpack state. Restore it even when the
  /// upload records an error. `NONE` skips a second color conversion.
  /// Runs an upload whose pixels came from `view`.
  pub(crate) fn with_pixel_view(
    &mut self,
    view: Option<PixelView>,
    body: impl FnOnce(&mut Self),
  ) {
    let saved = std::mem::replace(&mut self.pixel_view, view);
    body(self);
    self.pixel_view = saved;
  }

  fn with_raw_unpack(&mut self, body: impl FnOnce(&mut Self)) {
    let flip_y = self.draw.flip_y;
    let premultiply = self.draw.premultiply;
    let alignment = self.draw.unpack_alignment;
    let row_length = self.draw.unpack_row_length;
    let image_height = self.draw.unpack_image_height;
    let skip_pixels = self.draw.unpack_skip_pixels;
    let skip_rows = self.draw.unpack_skip_rows;
    let skip_images = self.draw.unpack_skip_images;
    let colorspace = self.unpack_colorspace;
    self.draw.flip_y = false;
    self.draw.premultiply = false;
    self.draw.unpack_alignment = 1;
    self.draw.unpack_row_length = 0;
    self.draw.unpack_image_height = 0;
    self.draw.unpack_skip_pixels = 0;
    self.draw.unpack_skip_rows = 0;
    self.draw.unpack_skip_images = 0;
    self.unpack_colorspace = 0;
    body(self);
    self.draw.flip_y = flip_y;
    self.draw.premultiply = premultiply;
    self.draw.unpack_alignment = alignment;
    self.draw.unpack_row_length = row_length;
    self.draw.unpack_image_height = image_height;
    self.draw.unpack_skip_pixels = skip_pixels;
    self.draw.unpack_skip_rows = skip_rows;
    self.draw.unpack_skip_images = skip_images;
    self.unpack_colorspace = colorspace;
  }

  pub fn tex_storage_2d(
    &mut self,
    target: u32,
    levels: i32,
    internal: u32,
    size: [i32; 2],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.allocate_storage(target, levels, internal, [size[0], size[1], 1]);
  }

  pub fn tex_storage_3d(
    &mut self,
    target: u32,
    levels: i32,
    internal: u32,
    size: [i32; 3],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.allocate_storage(target, levels, internal, size);
  }

  pub fn generate_mipmap(&mut self, target: u32) {
    let Some(key) = self.bound_key(target) else {
      return;
    };
    let version = self.version;
    let device = self.device.clone();
    let queue = self.queue();
    let float_linear =
      self.caps.texture_float_linear && self.float32_filterable;
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    // ES 3.0 §3.8.11: the chain starts at the base level and stops at the
    // max level.
    let (base_level, max_level) = texture.sampled_levels();
    let Some(base) = texture
      .levels
      .get(base_level as usize)
      .and_then(|level| level.as_ref())
      .filter(|level| level.width > 0 && level.height > 0 && level.depth > 0)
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
    // `RGB9_E5` is not color-renderable. The float downsample also cannot
    // pack a shared-exponent word, so it would store zeros. An integer image
    // is not filterable. ES 3.0 §3.8.11 also needs a filterable image, and
    // a 32-bit float image is filterable only with `OES_texture_float_linear`.
    if texture.texel.is_compressed()
      || texture.texel.is_depth()
      || texture.texel.is_integer()
      || matches!(texture.texel, TexelKind::Rgb9e5)
      || (version >= 2
        && texture.texel == TexelKind::Rgba32Float
        && !float_linear)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // A render to this texture lives on the GPU. The CPU copy is still the
    // allocation, so the chain has to start from the rendered base level.
    let mut base = base;
    if let Some(gpu) = texture.gpu.clone()
      && let Some(mip) = texture.gpu_mip(&gpu, base_level)
    {
      pull_rendered_base(
        &device,
        &queue,
        &gpu,
        mip,
        &mut base,
        texture.texel.bytes(),
      );
    }
    let mut chain = vec![base];
    let room = max_level.saturating_sub(base_level).min(16) as usize + 1;
    while chain.len() < room {
      let Some(prev) = chain.last() else {
        break;
      };
      let done = prev.width == 1
        && prev.height == 1
        && (texture.target != TEXTURE_3D || prev.depth == 1);
      if done {
        break;
      }
      let next = downsample(prev, texture.target, texture.texel);
      chain.push(next);
    }
    // GLES replaces the base level through the 1×1 level or the max level.
    // The other levels stay, so a later base can sample them again.
    let start = base_level as usize;
    grow_levels(&mut texture.levels, start + chain.len() - 1);
    for (offset, level) in chain.into_iter().enumerate() {
      texture.levels[start + offset] = Some(level);
    }
    rebuild(&device, &queue, texture);
  }

  fn classify_texels(&self, encoding: TexEncoding) -> Result<TexelKind, u32> {
    if is_depth_token(encoding.internal) || is_depth_token(encoding.format) {
      return self.classify_depth(encoding);
    }
    let TexEncoding {
      internal,
      format,
      type_,
    } = encoding;
    // WebGL 2 has no `HALF_FLOAT_OES`. The enum is rejected before the
    // sized format table, which would report `INVALID_OPERATION`.
    if self.version >= 2 && type_ == HALF_FLOAT_OES {
      return Err(INVALID_ENUM);
    }
    if self.version >= 2
      && let Some(sized) = crate::texformat::sized_color(internal)
    {
      return self.classify_sized(sized, format, type_);
    }
    if internal == format {
      // OpenGL ES 3.0 table 3.3: the packed unsized pairs.
      match (format, type_) {
        (RGB, crate::texformat::UNSIGNED_SHORT_5_6_5)
        | (
          RGBA,
          UNSIGNED_SHORT_4_4_4_4 | crate::texformat::UNSIGNED_SHORT_5_5_5_1,
        ) => return Ok(TexelKind::Rgba8),
        _ => {}
      }
    }
    match type_ {
      UNSIGNED_BYTE => self.classify_unorm(internal, format),
      // WebGL 2 accepts these sized formats as textures. `EXT_render_snorm`
      // is what makes `R8_SNORM`, `RG8_SNORM`, and `RGBA8_SNORM` color
      // attachments, and this runtime does not enable that extension.
      BYTE if self.version >= 2 => self.classify_snorm8(internal, format),
      UNSIGNED_INT_5_9_9_9_REV if self.version >= 2 => {
        self.classify_rgb9e5(internal, format)
      }
      FLOAT => self.classify_wide(internal, format, true),
      HALF_FLOAT if self.version >= 2 => {
        self.classify_wide(internal, format, false)
      }
      // WebGL 1 has no core `HALF_FLOAT`. WebGL 2 has no `HALF_FLOAT_OES`.
      HALF_FLOAT => Err(INVALID_ENUM),
      HALF_FLOAT_OES if self.version >= 2 => Err(INVALID_ENUM),
      HALF_FLOAT_OES => self.classify_wide(internal, format, false),
      _ if !known_transfer_type(type_) => Err(INVALID_ENUM),
      _ => Err(INVALID_OPERATION),
    }
  }

  /// A sized color format accepts one transfer format and the types of its
  /// row in OpenGL ES 3.0 table 3.2.
  fn classify_sized(
    &self,
    sized: crate::texformat::SizedColor,
    format: u32,
    type_: u32,
  ) -> Result<TexelKind, u32> {
    if !known_transfer_format(format) || !known_transfer_type(type_) {
      return Err(INVALID_ENUM);
    }
    if format != sized.format || !sized.types.contains(&type_) {
      return Err(INVALID_OPERATION);
    }
    if !self.storage_allowed(sized.kind) {
      return Err(INVALID_OPERATION);
    }
    Ok(sized.kind)
  }

  /// Depth uploads stay `INVALID_ENUM` until the cap is on. A bad pairing is
  /// `INVALID_OPERATION`.
  fn classify_depth(&self, encoding: TexEncoding) -> Result<TexelKind, u32> {
    if !self.caps.depth_texture {
      return Err(INVALID_ENUM);
    }
    let webgl2 = self.version >= 2;
    let stencil = matches!(
      encoding.internal,
      DEPTH_STENCIL | DEPTH24_STENCIL8 | DEPTH32F_STENCIL8
    ) || matches!(encoding.format, DEPTH_STENCIL);
    if stencil && !self.depth_stencil {
      return Err(INVALID_OPERATION);
    }
    let ok = match (encoding.internal, encoding.format, encoding.type_) {
      (DEPTH_COMPONENT, DEPTH_COMPONENT, UNSIGNED_SHORT | UNSIGNED_INT) => true,
      (DEPTH_COMPONENT, DEPTH_COMPONENT, FLOAT) if webgl2 => true,
      (DEPTH_STENCIL, DEPTH_STENCIL, UNSIGNED_INT_24_8) => true,
      (DEPTH_COMPONENT16, DEPTH_COMPONENT, UNSIGNED_SHORT | UNSIGNED_INT)
        if webgl2 =>
      {
        true
      }
      (DEPTH_COMPONENT24, DEPTH_COMPONENT, UNSIGNED_INT) if webgl2 => true,
      (DEPTH_COMPONENT32F, DEPTH_COMPONENT, FLOAT) if webgl2 => true,
      (DEPTH24_STENCIL8, DEPTH_STENCIL, UNSIGNED_INT_24_8) if webgl2 => true,
      (DEPTH32F_STENCIL8, DEPTH_STENCIL, FLOAT_32_UNSIGNED_INT_24_8_REV)
        if webgl2 =>
      {
        true
      }
      _ => false,
    };
    if !ok {
      let sized = matches!(
        encoding.internal,
        DEPTH_COMPONENT16
          | DEPTH_COMPONENT24
          | DEPTH_COMPONENT32F
          | DEPTH24_STENCIL8
          | DEPTH32F_STENCIL8
      );
      return Err(if !webgl2 && sized {
        INVALID_ENUM
      } else {
        INVALID_OPERATION
      });
    }
    Ok(TexelKind::Depth { stencil })
  }

  fn classify_snorm8(
    &self,
    internal: u32,
    format: u32,
  ) -> Result<TexelKind, u32> {
    let ok = matches!(
      (internal, format),
      (R8_SNORM, RED)
        | (RG8_SNORM, RG)
        | (RGB8_SNORM, RGB)
        | (RGBA8_SNORM, RGBA)
    );
    if ok {
      return Ok(TexelKind::Rgba8Snorm);
    }
    Err(if unsized_color(format) {
      INVALID_OPERATION
    } else {
      INVALID_ENUM
    })
  }

  fn classify_rgb9e5(
    &self,
    internal: u32,
    format: u32,
  ) -> Result<TexelKind, u32> {
    if internal == RGB9_E5 && format == RGB {
      return Ok(TexelKind::Rgb9e5);
    }
    Err(if unsized_color(format) {
      INVALID_OPERATION
    } else {
      INVALID_ENUM
    })
  }

  fn classify_unorm(
    &self,
    internal: u32,
    format: u32,
  ) -> Result<TexelKind, u32> {
    if internal == format && unsized_color(format) {
      return Ok(TexelKind::Rgba8);
    }
    if matches!(
      (internal, format),
      (RGBA4 | RGB5_A1 | RGBA8, RGBA) | (RGB8 | RGB565, RGB)
    ) {
      return Ok(TexelKind::Rgba8);
    }
    if srgb_pair(internal, format) {
      return if self.caps.srgb {
        Ok(TexelKind::Rgba8Srgb)
      } else {
        Err(INVALID_ENUM)
      };
    }
    Err(if unsized_color(format) {
      INVALID_OPERATION
    } else {
      INVALID_ENUM
    })
  }

  /// `full` selects 32-bit float. Otherwise the encoding is binary16.
  fn classify_wide(
    &self,
    internal: u32,
    format: u32,
    full: bool,
  ) -> Result<TexelKind, u32> {
    let allowed = if full {
      self.caps.texture_float && self.float32_filterable
    } else {
      self.caps.texture_half_float
    };
    if !allowed {
      return Err(INVALID_OPERATION);
    }
    let sized = if full {
      matches!((internal, format), (RGBA32F, RGBA) | (RGB32F, RGB))
    } else {
      matches!((internal, format), (RGBA16F, RGBA) | (RGB16F, RGB))
    };
    let plain = internal == format && unsized_color(format);
    if sized || plain {
      return Ok(if full {
        TexelKind::Rgba32Float
      } else {
        TexelKind::Rgba16Float
      });
    }
    Err(if unsized_color(format) {
      INVALID_OPERATION
    } else {
      INVALID_ENUM
    })
  }

  fn storage_allowed(&self, kind: TexelKind) -> bool {
    match kind {
      TexelKind::Rgba8
      | TexelKind::Rgba8Snorm
      | TexelKind::Rgb9e5
      | TexelKind::Int { .. } => self.version >= 2 || !kind.is_integer(),
      TexelKind::Rgba8Srgb => self.caps.srgb,
      TexelKind::Rgba16Float => self.caps.texture_half_float,
      TexelKind::Rgba32Float => {
        self.caps.texture_float && self.float32_filterable
      }
      TexelKind::Compressed(_) => false,
      TexelKind::Depth { .. } => self.caps.depth_texture,
    }
  }

  /// `texSubImage*` has no internal format. `RGBA` or `RGB` with
  /// `UNSIGNED_BYTE` is the transfer format of an sRGB texture, including one
  /// allocated by `texStorage2D(SRGB8_ALPHA8)`.
  fn sub_upload_kind(
    &self,
    key: TexKey,
    sub: bool,
    encoding: TexEncoding,
    kind: TexelKind,
  ) -> TexelKind {
    if !sub {
      return kind;
    }
    let Some(texture) = self.draw.textures.get(key) else {
      return kind;
    };
    if texture.format == 0
      || texture.format != encoding.format
      || texture.type_ != encoding.type_
    {
      return kind;
    }
    if texture.texel == TexelKind::Rgba8Srgb && kind == TexelKind::Rgba8 {
      TexelKind::Rgba8Srgb
    } else {
      kind
    }
  }

  fn sub_image_decision(&self, key: TexKey, encoding: TexEncoding) -> SubImage {
    let Some(texture) = self.draw.textures.get(key) else {
      return SubImage::Classify;
    };
    if texture.format == 0 {
      return SubImage::Classify;
    }
    if texture.format == encoding.format && texture.type_ == encoding.type_ {
      return SubImage::Reuse(texture.texel);
    }
    if self.version >= 2
      && let Some(sized) = crate::texformat::sized_color(texture.internal)
      && sized.format == encoding.format
      && sized.types.contains(&encoding.type_)
    {
      return SubImage::Reuse(texture.texel);
    }
    // A sized depth format also takes each type its row lists, such as
    // `UNSIGNED_INT` into `DEPTH_COMPONENT16`.
    if self.version >= 2
      && texture.texel.is_depth()
      && texture.internal != texture.format
      && self
        .classify_depth(TexEncoding {
          internal: texture.internal,
          ..encoding
        })
        .is_ok()
    {
      return SubImage::Reuse(texture.texel);
    }
    if known_transfer_format(encoding.format)
      && known_transfer_type(encoding.type_)
    {
      return SubImage::Mismatch;
    }
    SubImage::Classify
  }

  fn define_image(
    &mut self,
    target: u32,
    level: i32,
    offset: [i32; 3],
    size: [i32; 3],
    mut encoding: TexEncoding,
    upload: (&[u8], bool),
  ) {
    let (pixels, sub) = upload;
    // `texSubImage*` has no internal format. A known transfer pair that is
    // not the image's pair is `INVALID_OPERATION` before classification,
    // which would otherwise report `INVALID_ENUM` for `RG` or `RED`.
    let mut preset = None;
    if sub {
      let Some((key, _)) = self.image_target(target) else {
        return;
      };
      match self.sub_image_decision(key, encoding) {
        SubImage::Reuse(kind) => {
          if let Some(texture) = self.draw.textures.get(key) {
            encoding.internal = texture.internal;
          }
          preset = Some(kind);
        }
        SubImage::Mismatch => {
          self.set_error(INVALID_OPERATION);
          return;
        }
        SubImage::Classify => {}
      }
    }
    let kind = if let Some(kind) = preset {
      kind
    } else {
      match self.classify_texels(encoding) {
        Ok(kind) => kind,
        Err(error) => {
          self.set_error(error);
          return;
        }
      }
    };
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
    // WEBGL_depth_texture defines `TEXTURE_2D` only. WebGL 2 also takes a
    // cube face and `TEXTURE_2D_ARRAY`, and not `TEXTURE_3D`.
    let depth_target = target == TEXTURE_2D
      || (self.version >= 2 && (face.is_some() || target == TEXTURE_2D_ARRAY));
    if kind.is_depth() && !depth_target {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // A view whose element type does not match `type` is
    // `INVALID_OPERATION` after the enums are accepted.
    if self
      .pixel_view
      .is_some_and(|view| !view.matches(encoding.type_))
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let width = size[0] as u32;
    let height = size[1] as u32;
    let depth = size[2] as u32;
    // OpenGL ES 3.0 §3.8: a mip level cannot exceed the target maximum
    // shifted by that level. Array layers stay at every level.
    if !dimensions_allowed(target, level, width, height, depth) {
      self.set_error(INVALID_VALUE);
      return;
    }
    let kind = self.sub_upload_kind(key, sub, encoding, kind);
    let rgba = if width == 0 || height == 0 || depth == 0 {
      Vec::new()
    } else {
      match unpack_texels(self, [width, height, depth], encoding, kind, pixels)
      {
        Ok(rgba) => rgba,
        Err(error) => {
          self.set_error(error);
          return;
        }
      }
    };
    let device = self.device.clone();
    let queue = self.queue();
    let sync_depth = {
      let Some(texture) = self.draw.textures.get_mut(key) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if texture.immutable && !sub {
        self.set_error(INVALID_OPERATION);
        return;
      }
      // A sized format names its layout, so its accepted types may differ
      // between uploads.
      let same_transfer = (texture.format == encoding.format
        && texture.type_ == encoding.type_)
        || sub
        || (texture.internal == encoding.internal
          && crate::texformat::sized_color(encoding.internal).is_some());
      // `texImage` of a mutable color texture may change its format. The
      // texture stores one format, so the levels in the old one are
      // dropped. Depth and compressed images keep theirs.
      let changed = !same_transfer || texture.texel != kind;
      let replaces = !sub
        && !texture.immutable
        && !texture.texel.is_depth()
        && !texture.texel.is_compressed()
        && !kind.is_depth();
      let fresh = texture.format == 0 || (replaces && changed);
      if !fresh && changed {
        self.set_error(INVALID_OPERATION);
        return;
      }
      if fresh && texture.format != 0 {
        texture.levels.iter_mut().for_each(|level| *level = None);
      }
      if fresh {
        texture.format = encoding.format;
        texture.type_ = encoding.type_;
        texture.internal = encoding.internal;
        texture.texel = kind;
      }
      let stored_bytes = kind.bytes() as usize;
      let index = level as usize;
      if sub {
        let Some(existing) = texture
          .levels
          .get_mut(index)
          .and_then(|level| level.as_mut())
        else {
          if fresh {
            texture.format = 0;
            texture.type_ = 0;
            texture.internal = 0;
            texture.texel = TexelKind::Rgba8;
          }
          self.set_error(INVALID_OPERATION);
          return;
        };
        let z = face.map(|face| face as u32).unwrap_or(offset[2] as u32);
        let layers = if face.is_some() { 1 } else { depth };
        let x1 = (offset[0] as u32).checked_add(width);
        let y1 = (offset[1] as u32).checked_add(height);
        let z1 = z.checked_add(layers);
        if x1.is_none_or(|end| end > existing.width)
          || y1.is_none_or(|end| end > existing.height)
          || z1.is_none_or(|end| end > existing.depth)
        {
          self.set_error(INVALID_VALUE);
          return;
        }
        blit(
          existing,
          [offset[0] as u32, offset[1] as u32, z],
          &rgba,
          [width, height, layers],
          stored_bytes,
        );
      } else if let Some(face) = face {
        ensure_cube(texture, index, width, height);
        let Some(existing) = texture
          .levels
          .get_mut(index)
          .and_then(|level| level.as_mut())
        else {
          self.set_error(INVALID_OPERATION);
          return;
        };
        blit(
          existing,
          [0, 0, face as u32],
          &rgba,
          [width, height, 1],
          stored_bytes,
        );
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
      texture.texel.is_depth() && texture.depth_gpu.is_some()
    };
    if sync_depth {
      self.blit_sample_to_depth(key);
    }
  }

  fn allocate_storage(
    &mut self,
    target: u32,
    levels: i32,
    internal: u32,
    size: [i32; 3],
  ) {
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
    if let Some(found) = crate::compressed::lookup(internal) {
      self.allocate_compressed(
        key,
        target,
        levels,
        internal,
        size,
        found.format,
      );
      return;
    }
    let Some((kind, format, type_)) = storage_encoding(internal) else {
      self.set_error(INVALID_ENUM);
      return;
    };
    // A depth image is not `TEXTURE_3D`.
    if kind.is_depth() && target == TEXTURE_3D {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !self.storage_allowed(kind) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let bytes = kind.bytes() as usize;
    let device = self.device.clone();
    let queue = self.queue();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    // ES 3.0 §3.8.4: only an immutable texture rejects storage. Mutable
    // images are replaced.
    if texture.immutable {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let mut width = size[0] as u32;
    let mut height = size[1] as u32;
    let mut depth = size[2] as u32;
    if !dimensions_allowed(target, 0, width, height, depth)
      || levels as u32
        > storage_level_limit(texture.target, width, height, depth)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    // A cube level holds its six faces as layers.
    if texture.target == TEXTURE_CUBE_MAP {
      depth = 6;
    }
    let mut chain = Vec::new();
    for _ in 0..levels {
      let count = (width * height * depth) as usize;
      // A format with fewer than four channels stores 0 and an alpha of 1
      // in the channels it lacks.
      let rgba =
        crate::texformat::convert(&[], count, format, type_, kind, false)
          .filter(|_| !kind.is_depth())
          .unwrap_or_else(|| vec![0u8; count * bytes]);
      chain.push(Some(Level {
        width,
        height,
        depth,
        rgba,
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
    texture.format = format;
    texture.type_ = type_;
    texture.internal = internal;
    texture.texel = kind;
    texture.immutable = true;
    rebuild(&device, &queue, texture);
  }

  /// Immutable storage of an enabled compressed format. `TEXTURE_3D` needs
  /// the matching sliced-3D feature. ETC2 has no 3D image. A 2D array does
  /// not need that feature. The base size has to be a whole number of blocks.
  fn allocate_compressed(
    &mut self,
    key: TexKey,
    target: u32,
    levels: i32,
    internal: u32,
    size: [i32; 3],
    format: wgpu::TextureFormat,
  ) {
    if self.compressed_format(internal).is_err() {
      self.set_error(INVALID_ENUM);
      return;
    }
    let mut depth = match target {
      TEXTURE_2D => 1,
      TEXTURE_2D_ARRAY => size[2].max(0) as u32,
      TEXTURE_3D => {
        if self.compressed_3d(internal).is_err() {
          self.set_error(INVALID_OPERATION);
          return;
        }
        size[2].max(0) as u32
      }
      _ => {
        self.set_error(INVALID_OPERATION);
        return;
      }
    };
    if depth == 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let (block_w, block_h) = format.block_dimensions();
    let mut width = size[0] as u32;
    let mut height = size[1] as u32;
    if block_w == 0
      || block_h == 0
      || !width.is_multiple_of(block_w)
      || !height.is_multiple_of(block_h)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let device = self.device.clone();
    let queue = self.queue();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    // ES 3.0 §3.8.4: only an immutable texture rejects storage. Mutable
    // images are replaced.
    if texture.immutable {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !dimensions_allowed(target, 0, width, height, depth)
      || levels as u32
        > storage_level_limit(texture.target, width, height, depth)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let mut chain = Vec::new();
    for _ in 0..levels {
      let Some(slice) = crate::compressed::image_bytes(format, width, height)
      else {
        self.set_error(INVALID_VALUE);
        return;
      };
      let Some(bytes) = slice.checked_mul(depth as usize) else {
        self.set_error(INVALID_VALUE);
        return;
      };
      chain.push(Some(Level {
        width,
        height,
        depth,
        rgba: vec![0u8; bytes],
        faces: 1,
      }));
      width = (width / 2).max(1);
      height = (height / 2).max(1);
      if target == TEXTURE_3D {
        depth = (depth / 2).max(1);
      }
    }
    texture.levels = chain;
    texture.format = internal;
    texture.type_ = 0;
    texture.internal = internal;
    texture.texel = TexelKind::Compressed(format);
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
    // WebGL 1 has no 3D or 2D-array target. The enum is invalid even when
    // nothing is bound, which would otherwise be `INVALID_OPERATION`.
    if self.version < 2 && matches!(slot, 2 | 3) {
      self.set_error(INVALID_ENUM);
      return None;
    }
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
    self
      .draw
      .textures
      .get(key(texture))
      .is_some_and(|image| image.target != 0 && !image.deleted)
  }

  /// Unbind the texture and detach it from the framebuffers that are bound.
  /// An attachment on any other framebuffer stays. A second delete does not
  /// detach that attachment.
  pub fn delete_texture(&mut self, texture: u64) {
    if texture == 0 {
      return;
    }
    let key = key::<TexKey>(texture);
    let present = self.draw.textures.get(key).map(|stored| stored.deleted);
    let Some(already) = present else {
      return;
    };
    if already {
      return;
    }
    if let Some(stored) = self.draw.textures.get_mut(key) {
      stored.deleted = true;
    }
    for unit in &mut self.draw.units {
      for slot in &mut unit.bound {
        if *slot == Some(key) {
          *slot = None;
        }
      }
    }
    self.detach_bound_texture(key);
    self.reap_deleted_attachments();
  }

  pub fn compressed_tex_image_2d(
    &mut self,
    target: u32,
    level: i32,
    internal: u32,
    geometry: CompressedGeom,
    data: &[u8],
  ) {
    let cube_face = (CUBE_FACE_0..CUBE_FACE_0 + 6).contains(&target);
    if target != TEXTURE_2D && !cube_face {
      self.set_error(INVALID_ENUM);
      return;
    }
    if geometry.border != 0
      || level < 0
      || geometry.size.iter().any(|value| *value < 0)
      || geometry.offset.iter().any(|value| *value < 0)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let format = match self.compressed_format(internal) {
      Ok(format) => format,
      Err(error) => {
        self.set_error(error);
        return;
      }
    };
    let width = geometry.size[0] as u32;
    let height = geometry.size[1] as u32;
    // Level 0 through log2(4096). A later level, or a size past the
    // edge shifted by the level, is `INVALID_VALUE`.
    if level > MAX_TEXTURE_EDGE.ilog2() as i32
      || !dimensions_allowed(target, level, width, height, 1)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(expected) = crate::compressed::image_bytes(format, width, height)
    else {
      self.set_error(INVALID_VALUE);
      return;
    };
    if data.len() != expected {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some((key, face)) = self.image_target(target) else {
      return;
    };
    let device = self.device.clone();
    let queue = self.queue();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let upload = CompressedUpload {
      level: level as usize,
      face,
      internal,
      format,
      geometry,
      width,
      height,
      depth: 1,
      data,
    };
    if let Err(error) =
      write_compressed_upload(texture, &device, &queue, upload)
    {
      self.set_error(error);
    }
  }

  pub fn compressed_tex_image_3d(
    &mut self,
    target: u32,
    level: i32,
    internal: u32,
    geometry: CompressedGeom,
    data: &[u8],
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !matches!(target, TEXTURE_3D | TEXTURE_2D_ARRAY) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let depth = geometry.depth;
    if geometry.border != 0
      || level < 0
      || depth < 1
      || geometry.size.iter().any(|value| *value < 0)
      || geometry.offset.iter().any(|value| *value < 0)
      || geometry.z < 0
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let format = match self.compressed_format(internal) {
      Ok(format) => format,
      Err(error) => {
        self.set_error(error);
        return;
      }
    };
    if target == TEXTURE_3D && self.compressed_3d(internal).is_err() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let width = geometry.size[0] as u32;
    let height = geometry.size[1] as u32;
    let layers = depth as u32;
    if !dimensions_allowed(target, level, width, height, layers) || level > 16 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(slice) = crate::compressed::image_bytes(format, width, height)
    else {
      self.set_error(INVALID_VALUE);
      return;
    };
    let Some(expected) = slice.checked_mul(layers as usize) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    if data.len() != expected {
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
    let queue = self.queue();
    let Some(texture) = self.draw.textures.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let upload = CompressedUpload {
      level: level as usize,
      face: None,
      internal,
      format,
      geometry,
      width,
      height,
      depth: layers,
      data,
    };
    if let Err(error) =
      write_compressed_upload(texture, &device, &queue, upload)
    {
      self.set_error(error);
    }
  }

  /// `TEXTURE_3D` of BPTC or RGTC needs the sliced-3D feature. ASTC needs
  /// its own. S3TC and ETC2 have no 3D image, even when sliced BC is present.
  fn compressed_3d(&self, internal: u32) -> Result<(), u32> {
    let Some(found) = crate::compressed::lookup(internal) else {
      return Err(INVALID_OPERATION);
    };
    let enabled = match found.family {
      crate::compressed::Family::Bc if matches!(internal, 0x83F0..=0x83F3 | 0x8C4C..=0x8C4F) => {
        false
      }
      crate::compressed::Family::Bc => self.bc_sliced_3d,
      crate::compressed::Family::Astc => self.astc_sliced_3d,
      crate::compressed::Family::Etc2 => false,
    };
    if enabled {
      Ok(())
    } else {
      Err(INVALID_OPERATION)
    }
  }

  pub(crate) fn note_depth_sampled_stale(&mut self, key: Option<TexKey>) {
    let Some(key) = key else {
      return;
    };
    let Some(texture) = self.draw.textures.get_mut(key) else {
      return;
    };
    if texture.texel.is_depth() {
      texture.sample_stale = true;
    }
  }

  pub(crate) fn refresh_depth_samples(&mut self) {
    let stale = self
      .draw
      .textures
      .iter()
      .filter(|(_, texture)| texture.sample_stale)
      .map(|(key, _)| key)
      .collect::<Vec<_>>();
    for key in stale {
      self.blit_depth_to_sample(key);
    }
  }

  fn blit_sample_to_depth(&mut self, key: TexKey) {
    self.blit_depth(key, true);
  }

  fn blit_depth_to_sample(&mut self, key: TexKey) {
    self.blit_depth(key, false);
  }

  /// `upload` copies the RGBA16F sample into the depth attachment.
  /// Otherwise the attachment is copied back into the sample.
  fn blit_depth(&mut self, key: TexKey, upload: bool) {
    let Some(prepared) = self.depth_blit_views(key) else {
      return;
    };
    for mip in prepared {
      if upload {
        self.depth_upload_pass(&mip);
      } else {
        self.depth_readback_pass(&mip);
      }
    }
    if let Some(texture) = self.draw.textures.get_mut(key) {
      texture.sample_stale = false;
    }
  }
}

fn storage_encoding(internal: u32) -> Option<(TexelKind, u32, u32)> {
  Some(match internal {
    RGBA8 | RGBA4 | RGB5_A1 | 0x8229 | 0x822B => {
      (TexelKind::Rgba8, RGBA, UNSIGNED_BYTE)
    }
    RGB8 | RGB565 => (TexelKind::Rgba8, RGB, UNSIGNED_BYTE),
    SRGB8_ALPHA8 => (TexelKind::Rgba8Srgb, RGBA, UNSIGNED_BYTE),
    R8_SNORM => (TexelKind::Rgba8Snorm, RED, BYTE),
    RG8_SNORM => (TexelKind::Rgba8Snorm, RG, BYTE),
    RGB8_SNORM => (TexelKind::Rgba8Snorm, RGB, BYTE),
    RGBA8_SNORM => (TexelKind::Rgba8Snorm, RGBA, BYTE),
    RGB9_E5 => (TexelKind::Rgb9e5, RGB, UNSIGNED_INT_5_9_9_9_REV),
    RGBA16F => (TexelKind::Rgba16Float, RGBA, HALF_FLOAT),
    RGBA32F => (TexelKind::Rgba32Float, RGBA, FLOAT),
    RG16F => (TexelKind::Rgba16Float, RG, HALF_FLOAT),
    DEPTH_COMPONENT16 => (
      TexelKind::Depth { stencil: false },
      DEPTH_COMPONENT,
      UNSIGNED_SHORT,
    ),
    DEPTH_COMPONENT24 => (
      TexelKind::Depth { stencil: false },
      DEPTH_COMPONENT,
      UNSIGNED_INT,
    ),
    DEPTH_COMPONENT32F => {
      (TexelKind::Depth { stencil: false }, DEPTH_COMPONENT, FLOAT)
    }
    DEPTH24_STENCIL8 => (
      TexelKind::Depth { stencil: true },
      DEPTH_STENCIL,
      UNSIGNED_INT_24_8,
    ),
    DEPTH32F_STENCIL8 => (
      TexelKind::Depth { stencil: true },
      DEPTH_STENCIL,
      FLOAT_32_UNSIGNED_INT_24_8_REV,
    ),
    _ => {
      let sized = crate::texformat::sized_color(internal)?;
      (sized.kind, sized.format, sized.types[0])
    }
  })
}

fn unpack_texels(
  engine: &Engine,
  size: [u32; 3],
  encoding: TexEncoding,
  kind: TexelKind,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  if needs_conversion(kind, encoding) {
    return unpack_converted(engine, size, encoding, kind, pixels);
  }
  if let Some(special) = unpack_special(engine, size, encoding, kind, pixels) {
    return special;
  }
  let [width, height, depth] = size;
  match kind {
    TexelKind::Rgba8 | TexelKind::Rgba8Srgb => {
      let destination = if matches!(kind, TexelKind::Rgba8Srgb) {
        yuzuko_image::ColorSpace::Srgb
      } else {
        engine.drawing_buffer_color_space
      };
      unpack_rgba(
        engine,
        width,
        height,
        depth,
        encoding.format,
        destination,
        pixels,
      )
    }
    TexelKind::Rgba8Snorm => {
      unpack_snorm8(engine, width, height, depth, encoding.format, pixels)
    }
    TexelKind::Rgb9e5 => unpack_rgb9e5(engine, width, height, depth, pixels),
    TexelKind::Rgba16Float | TexelKind::Rgba32Float => {
      unpack_wide(engine, width, height, depth, encoding.format, kind, pixels)
    }
    TexelKind::Depth { .. } => {
      unpack_depth(engine, width, height, depth, encoding.type_, pixels)
    }
    TexelKind::Compressed(_) | TexelKind::Int { .. } => Err(INVALID_ENUM),
  }
}

/// Pairs the older unpackers do not read: integer images, packed types,
/// `RED` and `RG`, and a source type wider or narrower than the stored
/// float.
fn needs_conversion(kind: TexelKind, encoding: TexEncoding) -> bool {
  use crate::texformat::{
    UNSIGNED_INT_2_10_10_10_REV, UNSIGNED_INT_10F_11F_11F_REV,
    UNSIGNED_SHORT_5_5_5_1, UNSIGNED_SHORT_5_6_5,
  };
  let TexEncoding { format, type_, .. } = encoding;
  match kind {
    TexelKind::Int { .. } => true,
    TexelKind::Rgba8 | TexelKind::Rgba8Srgb => {
      matches!(format, RED | RG)
        || matches!(
          type_,
          UNSIGNED_SHORT_4_4_4_4
            | UNSIGNED_SHORT_5_5_5_1
            | UNSIGNED_SHORT_5_6_5
            | UNSIGNED_INT_2_10_10_10_REV
        )
    }
    TexelKind::Rgb9e5 => type_ != UNSIGNED_INT_5_9_9_9_REV,
    TexelKind::Rgba16Float => {
      format == RED
        || matches!(
          type_,
          FLOAT | UNSIGNED_INT_2_10_10_10_REV | UNSIGNED_INT_10F_11F_11F_REV
        )
    }
    TexelKind::Rgba32Float => matches!(format, RED | RG),
    TexelKind::Rgba8Snorm
    | TexelKind::Compressed(_)
    | TexelKind::Depth { .. } => false,
  }
}

fn unpack_converted(
  engine: &Engine,
  size: [u32; 3],
  encoding: TexEncoding,
  kind: TexelKind,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let [width, height, depth] = size;
  let count = (width as usize) * (height as usize) * (depth as usize);
  let bytes_per_pixel =
    crate::texformat::source_pixel_bytes(encoding.format, encoding.type_)
      .ok_or(INVALID_ENUM)?;
  let tight = if pixels.is_empty() || count == 0 {
    Vec::new()
  } else {
    unpack_image(
      pixels,
      UnpackRequest {
        width,
        height,
        depth,
        bytes_per_pixel,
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
    .map_err(|_| INVALID_OPERATION)?
  };
  crate::texformat::convert(
    &tight,
    count,
    encoding.format,
    encoding.type_,
    kind,
    engine.draw.premultiply && !kind.is_integer(),
  )
  .ok_or(INVALID_ENUM)
}

/// Layouts `bytes_per_pixel` does not name. `RG` must stay out of that
/// helper, or an RGBA upload would change width.
fn unpack_special(
  engine: &Engine,
  size: [u32; 3],
  encoding: TexEncoding,
  kind: TexelKind,
  pixels: &[u8],
) -> Option<Result<Vec<u8>, u32>> {
  let [width, height, depth] = size;
  match (kind, encoding.format, encoding.type_) {
    (TexelKind::Rgba16Float, RG, HALF_FLOAT) => {
      Some(unpack_rg_half(engine, width, height, depth, pixels))
    }
    _ => None,
  }
}

/// One `UNSIGNED_INT_5_9_9_9_REV` word per texel. A null upload is zero.
fn unpack_rgb9e5(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let count = (width as usize) * (height as usize) * (depth as usize);
  if pixels.is_empty() || count == 0 {
    return Ok(vec![0u8; count * 4]);
  }
  unpack_image(
    pixels,
    UnpackRequest {
      width,
      height,
      depth,
      bytes_per_pixel: 4,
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
  .map_err(|_| INVALID_OPERATION)
}

/// `BYTE` expands to four signed channels. A missing channel is 0, and a
/// missing alpha is 1 (`127`). A null upload is a zero source of that width.
fn unpack_snorm8(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  format: u32,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let components = match format {
    RED => 1,
    RG => 2,
    RGB => 3,
    RGBA => 4,
    _ => return Err(INVALID_ENUM),
  };
  let count = (width as usize) * (height as usize) * (depth as usize);
  let mut out = vec![0u8; count * 4];
  if format != RGBA {
    for pixel in out.as_chunks_mut::<4>().0 {
      pixel[3] = 127;
    }
  }
  if pixels.is_empty() || count == 0 {
    return Ok(out);
  }
  let tight = unpack_image(
    pixels,
    UnpackRequest {
      width,
      height,
      depth,
      bytes_per_pixel: components,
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
  for index in 0..count {
    let src = index * components as usize;
    let dst = index * 4;
    for component in 0..components as usize {
      if src + component < tight.len() {
        out[dst + component] = tight[src + component];
      }
    }
  }
  Ok(out)
}

fn unpack_rg_half(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let count = (width as usize) * (height as usize) * (depth as usize);
  let stored = TexelKind::Rgba16Float.bytes() as usize;
  if pixels.is_empty() || count == 0 {
    return Ok(vec![0u8; count * stored]);
  }
  let tight = unpack_image(
    pixels,
    UnpackRequest {
      width,
      height,
      depth,
      bytes_per_pixel: 4,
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
  let mut out = vec![0u8; count * stored];
  for index in 0..count {
    let at = index * 4;
    if at + 4 > tight.len() {
      break;
    }
    let red = half::f16::from_le_bytes([tight[at], tight[at + 1]]).to_f32();
    let green =
      half::f16::from_le_bytes([tight[at + 2], tight[at + 3]]).to_f32();
    store_pixel(
      &mut out,
      index * stored,
      TexelKind::Rgba16Float,
      [red, green, 0.0, 1.0],
    );
  }
  Ok(out)
}

fn unpack_depth(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  type_: u32,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let count = (width as usize) * (height as usize) * (depth as usize);
  let stored = TexelKind::Rgba16Float.bytes() as usize;
  let mut out = vec![0u8; count * stored];
  for pixel in out.chunks_mut(stored) {
    store_pixel(pixel, 0, TexelKind::Rgba16Float, [0.0, 0.0, 0.0, 1.0]);
  }
  if pixels.is_empty() || count == 0 {
    return Ok(out);
  }
  let bpp = match type_ {
    UNSIGNED_SHORT => 2,
    UNSIGNED_INT | FLOAT | UNSIGNED_INT_24_8 => 4,
    FLOAT_32_UNSIGNED_INT_24_8_REV => 8,
    _ => return Err(INVALID_OPERATION),
  };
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
  for (src, dst) in tight.chunks(bpp as usize).zip(out.chunks_mut(stored)) {
    if src.len() < bpp as usize {
      break;
    }
    let value = depth_unit(src, type_);
    store_pixel(dst, 0, TexelKind::Rgba16Float, [value, value, value, 1.0]);
  }
  Ok(out)
}

fn depth_unit(bytes: &[u8], type_: u32) -> f32 {
  let value = match type_ {
    UNSIGNED_SHORT => {
      let raw = u16::from_le_bytes([bytes[0], bytes[1]]);
      f32::from(raw) / 65535.0
    }
    UNSIGNED_INT => {
      let mut buf = [0u8; 4];
      buf.copy_from_slice(&bytes[..4]);
      (f64::from(u32::from_le_bytes(buf)) / 4294967295.0) as f32
    }
    FLOAT | FLOAT_32_UNSIGNED_INT_24_8_REV => {
      let mut buf = [0u8; 4];
      buf.copy_from_slice(&bytes[..4]);
      f32::from_le_bytes(buf)
    }
    UNSIGNED_INT_24_8 => {
      let mut buf = [0u8; 4];
      buf.copy_from_slice(&bytes[..4]);
      (f64::from(u32::from_le_bytes(buf) >> 8) / 16777215.0) as f32
    }
    _ => 0.0,
  };
  value.clamp(0.0, 1.0)
}

fn unpack_rgba(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  format: u32,
  destination: yuzuko_image::ColorSpace,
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
  let mut rgba = expand_rgba(&tight, format, count, engine.draw.premultiply)
    .ok_or(INVALID_ENUM)?;
  if engine.unpack_colorspace != 0 {
    yuzuko_image::convert_rgba8(
      &mut rgba,
      engine.unpack_color_space,
      destination,
    );
  }
  Ok(rgba)
}

fn unpack_wide(
  engine: &Engine,
  width: u32,
  height: u32,
  depth: u32,
  format: u32,
  kind: TexelKind,
  pixels: &[u8],
) -> Result<Vec<u8>, u32> {
  let components = bytes_per_pixel(format).ok_or(INVALID_ENUM)? as usize;
  let component_bytes = match kind {
    TexelKind::Rgba32Float => 4,
    TexelKind::Rgba16Float => 2,
    _ => return Err(INVALID_ENUM),
  };
  let count = (width as usize) * (height as usize) * (depth as usize);
  let stored = kind.bytes() as usize;
  if pixels.is_empty() {
    return Ok(vec![0u8; count * stored]);
  }
  let tight = unpack_image(
    pixels,
    UnpackRequest {
      width,
      height,
      depth,
      bytes_per_pixel: (components * component_bytes) as u32,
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
  let mut out = vec![0u8; count * stored];
  let premultiply =
    engine.draw.premultiply && matches!(format, RGBA | LUMINANCE_ALPHA);
  for index in 0..count {
    let src_at = index * components * component_bytes;
    let mut raw = [0f32; 4];
    for (component, slot) in raw.iter_mut().enumerate().take(components) {
      let at = src_at + component * component_bytes;
      *slot = read_component(&tight[at..at + component_bytes], kind);
    }
    let mut pixel = match format {
      RGBA => [raw[0], raw[1], raw[2], raw[3]],
      RGB => [raw[0], raw[1], raw[2], 1.0],
      ALPHA => [0.0, 0.0, 0.0, raw[0]],
      LUMINANCE => [raw[0], raw[0], raw[0], 1.0],
      LUMINANCE_ALPHA => [raw[0], raw[0], raw[0], raw[1]],
      _ => return Err(INVALID_ENUM),
    };
    if premultiply {
      let alpha = pixel[3];
      pixel[0] *= alpha;
      pixel[1] *= alpha;
      pixel[2] *= alpha;
    }
    store_pixel(&mut out, index * stored, kind, pixel);
  }
  Ok(out)
}

fn read_component(bytes: &[u8], kind: TexelKind) -> f32 {
  match kind {
    TexelKind::Rgba32Float => {
      let mut buf = [0u8; 4];
      let count = bytes.len().min(4);
      buf[..count].copy_from_slice(&bytes[..count]);
      f32::from_le_bytes(buf)
    }
    TexelKind::Rgba16Float => {
      let mut buf = [0u8; 2];
      let count = bytes.len().min(2);
      buf[..count].copy_from_slice(&bytes[..count]);
      half::f16::from_le_bytes(buf).to_f32()
    }
    _ => 0.0,
  }
}

fn load_pixel(src: &[u8], at: usize, kind: TexelKind) -> [f32; 4] {
  let step = match kind {
    TexelKind::Rgba32Float => 4,
    TexelKind::Rgba16Float => 2,
    _ => return [0.0; 4],
  };
  let mut pixel = [0f32; 4];
  for (channel, slot) in pixel.iter_mut().enumerate() {
    let start = at + channel * step;
    let end = (start + step).min(src.len());
    if start < src.len() {
      *slot = read_component(&src[start..end], kind);
    }
  }
  pixel
}

fn store_pixel(dst: &mut [u8], at: usize, kind: TexelKind, pixel: [f32; 4]) {
  match kind {
    TexelKind::Rgba32Float => {
      for (channel, value) in pixel.iter().enumerate() {
        let start = at + channel * 4;
        if start + 4 <= dst.len() {
          dst[start..start + 4].copy_from_slice(&value.to_le_bytes());
        }
      }
    }
    TexelKind::Rgba16Float => {
      for (channel, value) in pixel.iter().enumerate() {
        let start = at + channel * 2;
        if start + 2 <= dst.len() {
          dst[start..start + 2]
            .copy_from_slice(&half::f16::from_f32(*value).to_le_bytes());
        }
      }
    }
    _ => {}
  }
}

pub(crate) fn rgba16f_to_unorm8(bytes: &[u8]) -> Vec<u8> {
  let mut out = Vec::with_capacity(bytes.len() / 2);
  for chunk in bytes.as_chunks::<2>().0 {
    let unit = half::f16::from_le_bytes(*chunk).to_f32().clamp(0.0, 1.0);
    out.push((unit * 255.0).round() as u8);
  }
  out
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

fn blit(
  level: &mut Level,
  at: [u32; 3],
  src: &[u8],
  size: [u32; 3],
  pixel_bytes: usize,
) {
  let [x, y, z] = at;
  let [width, height, depth] = size;
  let slice_texels = (level.width * level.height) as usize;
  for layer in 0..depth {
    for row in 0..height {
      let src_at = ((layer * height + row) * width) as usize * pixel_bytes;
      let dst_layer = (z + layer) as usize;
      let dst_at = (dst_layer * slice_texels
        + ((y + row) * level.width + x) as usize)
        * pixel_bytes;
      let bytes = width as usize * pixel_bytes;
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
  let bytes = texture.texel.bytes() as usize;
  texture.levels[index] = Some(Level {
    width,
    height,
    depth: 6,
    rgba: vec![0u8; texels * bytes],
    faces: 0,
  });
}

const MAX_TEXTURE_EDGE: u32 = 4096;
const MAX_3D_TEXTURE_SIZE: u32 = 256;
const MAX_ARRAY_TEXTURE_LAYERS: u32 = 256;

/// `max` at mip `level`. Level 0 keeps `max`. A level past the last bit is 0.
fn shifted_limit(max: u32, level: i32) -> u32 {
  if !(0..32).contains(&level) {
    return 0;
  }
  max >> level
}

/// OpenGL ES 3.0 §3.8. Width and height, and a 3D depth, shrink by the mip
/// level. 2D-array layers use `MAX_ARRAY_TEXTURE_LAYERS` at every level.
fn dimensions_allowed(
  target: u32,
  level: i32,
  width: u32,
  height: u32,
  depth: u32,
) -> bool {
  let Some((_, canonical, _)) = image_slot(target) else {
    return false;
  };
  let (width_max, height_max, depth_max) = match canonical {
    TEXTURE_3D => {
      let max = shifted_limit(MAX_3D_TEXTURE_SIZE, level);
      (max, max, max)
    }
    TEXTURE_2D_ARRAY => (
      shifted_limit(MAX_TEXTURE_EDGE, level),
      shifted_limit(MAX_TEXTURE_EDGE, level),
      MAX_ARRAY_TEXTURE_LAYERS,
    ),
    _ => (
      shifted_limit(MAX_TEXTURE_EDGE, level),
      shifted_limit(MAX_TEXTURE_EDGE, level),
      u32::MAX,
    ),
  };
  width <= width_max && height <= height_max && depth <= depth_max
}

/// `floor(log2(span)) + 1`, the texStorage level count for that base.
fn storage_level_limit(
  target: u32,
  width: u32,
  height: u32,
  depth: u32,
) -> u32 {
  let span = if target == TEXTURE_3D {
    width.max(height).max(depth)
  } else {
    width.max(height)
  };
  if span <= 1 { 1 } else { span.ilog2() + 1 }
}

fn mip_fits(
  target: u32,
  base_width: u32,
  base_height: u32,
  base_depth: u32,
  level: usize,
  image: &Level,
) -> bool {
  let level = i32::try_from(level).unwrap_or(i32::MAX);
  let max_width = shifted_limit(base_width, level).max(1);
  let max_height = shifted_limit(base_height, level).max(1);
  if image.width > max_width || image.height > max_height {
    return false;
  }
  if target == TEXTURE_3D {
    image.depth <= shifted_limit(base_depth, level).max(1)
  } else {
    image.depth <= base_depth
  }
}

fn grow_levels(levels: &mut Vec<Option<Level>>, index: usize) {
  if levels.len() <= index {
    levels.resize_with(index + 1, || None);
  }
}

/// How many levels from `anchor` the GPU texture holds: each fits the
/// anchor's mip chain, and wgpu's limit for that size is not passed.
fn gpu_chain(texture: &Texture, anchor: usize) -> usize {
  let Some(base) = texture.levels.get(anchor).and_then(|level| level.as_ref())
  else {
    return 0;
  };
  if base.width == 0 || base.height == 0 || base.depth == 0 {
    return 0;
  }
  let target = texture.target;
  // A mip larger than this base is incomplete. Uploading it overruns the
  // wgpu mip and panics, so the chain stops at the last fitting level.
  let count = texture.levels[anchor..]
    .iter()
    .enumerate()
    .take_while(|(index, image)| {
      image.as_ref().is_some_and(|image| {
        mip_fits(target, base.width, base.height, base.depth, *index, image)
      })
    })
    .count();
  // wgpu allows one mip on a 1×1 texture. A defined higher level stays on
  // the CPU; the call has already returned `NO_ERROR`.
  count.min(
    storage_level_limit(target, base.width, base.height, base.depth) as usize,
  )
}

fn rebuild(device: &wgpu::Device, queue: &wgpu::Queue, texture: &mut Texture) {
  // GPU mip 0 is the first defined level. When that chain does not reach
  // the base level, it starts at the base level, so the image a sampler
  // reads is on the GPU.
  let Some(first) = texture.levels.iter().position(|level| {
    level.as_ref().is_some_and(|image| {
      image.width > 0 && image.height > 0 && image.depth > 0
    })
  }) else {
    release_gpu(texture);
    return;
  };
  let mut anchor = first;
  let mut count = gpu_chain(texture, first);
  let (base_level, _) = texture.sampled_levels();
  let base_level = base_level as usize;
  if base_level >= anchor + count && gpu_chain(texture, base_level) > 0 {
    anchor = base_level;
    count = gpu_chain(texture, base_level);
  }
  if count == 0 {
    release_gpu(texture);
    return;
  }
  texture.gpu_base = anchor as u32;
  let Some(base) = texture.levels.get(anchor).and_then(|level| level.as_ref())
  else {
    release_gpu(texture);
    return;
  };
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
  let mut usage = wgpu::TextureUsages::TEXTURE_BINDING
    | wgpu::TextureUsages::COPY_SRC
    | wgpu::TextureUsages::COPY_DST;
  // Guaranteed `rgba8snorm` and `rgb9e5ufloat` usages omit
  // `RENDER_ATTACHMENT`. Requesting it panics in `create_texture`.
  if !matches!(
    texture.texel,
    TexelKind::Compressed(_) | TexelKind::Rgba8Snorm | TexelKind::Rgb9e5
  ) {
    usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
  }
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
    format: texture.texel.gpu(),
    usage,
    view_formats: &[],
  });
  for (level, image) in texture.levels[anchor..].iter().take(count).enumerate()
  {
    let Some(image) = image.as_ref() else {
      continue;
    };
    let images = match texture.target {
      TEXTURE_CUBE_MAP | TEXTURE_3D | TEXTURE_2D_ARRAY => image.depth,
      _ => 1,
    };
    if let TexelKind::Compressed(format) = texture.texel {
      write_compressed(queue, &gpu, format, level as u32, image, images);
      continue;
    }
    let bytes = texture.texel.bytes();
    let Some((padded, stride)) = crate::unpack::pad_rows(
      &image.rgba,
      image.width,
      image.height,
      images,
      bytes,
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
  texture.depth_gpu = depth_attachment_texture(device, texture, count as u32);
  texture.shadow = None;
  texture.sample_stale = false;
  texture.gpu = Some(gpu);
  texture.view = texture.sample_view();
  texture.sampler = Some(make_sampler(device, texture));
}

fn make_sampler(device: &wgpu::Device, texture: &Texture) -> wgpu::Sampler {
  // Depth images are sampled through an RGBA16F view on a non-comparison
  // binding. A compare function on this sampler fails that binding.
  sampling_sampler(
    device,
    texture.min_filter,
    texture.mag_filter,
    texture.wrap_s,
    texture.wrap_t,
    texture.wrap_r,
    texture.anisotropy.round().clamp(1.0, 16.0) as u32,
    texture.min_lod,
    texture.max_lod,
    None,
  )
}

pub(crate) enum TexParameter {
  Int(u32),
  Float(f32),
  Bool(bool),
}

/// Min and mag filters and the S and T wrap modes that decide completeness.
#[derive(Clone, Copy)]
pub(crate) struct SampleState {
  pub min_filter: u32,
  pub mag_filter: u32,
  pub wrap_s: u32,
  pub wrap_t: u32,
  pub wrap_r: u32,
  pub min_lod: f32,
  pub max_lod: f32,
}

/// The texture state a cached shadow view and sampler were made from.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ShadowKey {
  levels: (u32, u32),
  filters: (u32, u32),
  wraps: (u32, u32, u32),
  lods: (u32, u32),
  compare_func: u32,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sampling_sampler(
  device: &wgpu::Device,
  min_filter: u32,
  mag_filter: u32,
  wrap_s: u32,
  wrap_t: u32,
  wrap_r: u32,
  anisotropy: u32,
  min_lod: f32,
  max_lod: f32,
  compare: Option<wgpu::CompareFunction>,
) -> wgpu::Sampler {
  // `NEAREST` and `LINEAR` sample level 0. A lod range would still select
  // another mip.
  let (min_lod, max_lod) = if uses_mipmap(min_filter) {
    // A NaN from `texParameterf` reads as the default range.
    let min_lod = if min_lod.is_nan() {
      0.0
    } else {
      min_lod.clamp(0.0, 32.0)
    };
    let max_lod = if max_lod.is_nan() {
      32.0
    } else {
      max_lod.clamp(min_lod, 32.0)
    };
    (min_lod, max_lod)
  } else {
    (0.0, 0.0)
  };
  let anisotropy_clamp =
    if mag_filter == LINEAR && min_filter == LINEAR_MIPMAP_LINEAR {
      anisotropy.clamp(1, 16) as u16
    } else {
      1
    };
  device.create_sampler(&wgpu::SamplerDescriptor {
    label: Some("yuzuko-webgl-sampler"),
    address_mode_u: address(wrap_s),
    address_mode_v: address(wrap_t),
    address_mode_w: address(wrap_r),
    mag_filter: if mag_filter == NEAREST {
      wgpu::FilterMode::Nearest
    } else {
      wgpu::FilterMode::Linear
    },
    min_filter: if matches!(
      min_filter,
      LINEAR | LINEAR_MIPMAP_NEAREST | LINEAR_MIPMAP_LINEAR
    ) {
      wgpu::FilterMode::Linear
    } else {
      wgpu::FilterMode::Nearest
    },
    mipmap_filter: if matches!(
      min_filter,
      NEAREST_MIPMAP_LINEAR | LINEAR_MIPMAP_LINEAR
    ) {
      wgpu::MipmapFilterMode::Linear
    } else {
      wgpu::MipmapFilterMode::Nearest
    },
    lod_min_clamp: min_lod,
    lod_max_clamp: max_lod,
    compare,
    anisotropy_clamp,
    ..Default::default()
  })
}

/// Copies GPU `mip` into `level` when that image was rendered after the upload.
/// A failed read leaves the CPU texels in place.
fn pull_rendered_base(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  gpu: &wgpu::Texture,
  mip: u32,
  level: &mut Level,
  bytes: u32,
) {
  if bytes == 0 || level.width == 0 || level.height == 0 || level.depth == 0 {
    return;
  }
  let tight = level.width as usize * bytes as usize;
  let stride = (tight as u32).div_ceil(256) * 256;
  let rows = level.height as usize * level.depth as usize;
  let need = tight * rows;
  if tight == 0 || level.rgba.len() < need {
    return;
  }
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgl-mip-read"),
    size: stride as u64 * rows as u64,
    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    mapped_at_creation: false,
  });
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgl-mip-read"),
    });
  encoder.copy_texture_to_buffer(
    wgpu::TexelCopyTextureInfo {
      texture: gpu,
      mip_level: mip,
      origin: wgpu::Origin3d::ZERO,
      aspect: wgpu::TextureAspect::All,
    },
    wgpu::TexelCopyBufferInfo {
      buffer: &buffer,
      layout: wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride),
        rows_per_image: Some(level.height),
      },
    },
    wgpu::Extent3d {
      width: level.width,
      height: level.height,
      depth_or_array_layers: level.depth,
    },
  );
  queue.submit([encoder.finish()]);
  let slice = buffer.slice(..);
  let (sender, receiver) = std::sync::mpsc::channel();
  slice.map_async(wgpu::MapMode::Read, move |result| {
    let _ = sender.send(result);
  });
  if !crate::gpu::wait_mapped(device, &receiver) {
    return;
  }
  let Ok(view) = slice.get_mapped_range() else {
    buffer.unmap();
    return;
  };
  for row in 0..rows {
    let from = row * stride as usize;
    let to = row * tight;
    level.rgba[to..to + tight].copy_from_slice(&view[from..from + tight]);
  }
  drop(view);
  buffer.unmap();
}

fn downsample(src: &Level, target: u32, kind: TexelKind) -> Level {
  let width = (src.width / 2).max(1);
  let height = (src.height / 2).max(1);
  let depth = if target == TEXTURE_3D {
    (src.depth / 2).max(1)
  } else {
    src.depth
  };
  let pixel = kind.bytes() as usize;
  let unorm = matches!(kind, TexelKind::Rgba8 | TexelKind::Rgba8Srgb);
  let mut rgba = vec![0u8; (width * height * depth) as usize * pixel];
  for z in 0..depth {
    for y in 0..height {
      for x in 0..width {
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
        let dst = ((z * height + y) * width + x) as usize * pixel;
        if unorm {
          let mut acc = [0u32; 4];
          let mut count = 0u32;
          for dz in 0..z_count {
            for dy in 0..y_count {
              for dx in 0..x_count {
                let at = (((z0 + dz) * src.height + (y0 + dy)) * src.width
                  + (x0 + dx)) as usize
                  * pixel;
                for channel in 0..4 {
                  acc[channel] += u32::from(src.rgba[at + channel]);
                }
                count += 1;
              }
            }
          }
          for channel in 0..4 {
            rgba[dst + channel] = (acc[channel] / count.max(1)) as u8;
          }
        } else if matches!(kind, TexelKind::Rgba8Snorm) {
          let mut acc = [0i32; 4];
          let mut count = 0i32;
          for dz in 0..z_count {
            for dy in 0..y_count {
              for dx in 0..x_count {
                let at = (((z0 + dz) * src.height + (y0 + dy)) * src.width
                  + (x0 + dx)) as usize
                  * pixel;
                for channel in 0..4 {
                  acc[channel] += i32::from(src.rgba[at + channel] as i8);
                }
                count += 1;
              }
            }
          }
          for channel in 0..4 {
            rgba[dst + channel] = (acc[channel] / count.max(1)) as i8 as u8;
          }
        } else {
          let mut acc = [0f32; 4];
          let mut count = 0f32;
          for dz in 0..z_count {
            for dy in 0..y_count {
              for dx in 0..x_count {
                let at = (((z0 + dz) * src.height + (y0 + dy)) * src.width
                  + (x0 + dx)) as usize
                  * pixel;
                let sample = load_pixel(&src.rgba, at, kind);
                for channel in 0..4 {
                  acc[channel] += sample[channel];
                }
                count += 1.0;
              }
            }
          }
          let scale = count.max(1.0);
          store_pixel(&mut rgba, dst, kind, acc.map(|channel| channel / scale));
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
  match kind.dim {
    SamplerDim::D2 => 0,
    SamplerDim::Cube => 1,
    SamplerDim::D3 => 2,
    SamplerDim::D2Array => 3,
  }
}

fn key<K: Key>(raw: u64) -> K {
  K::from(KeyData::from_ffi(raw))
}

fn copy_size_ok(level: i32, size: [i32; 2], offsets: &[i32]) -> bool {
  (0..=16).contains(&level)
    && size[0] >= 0
    && size[1] >= 0
    && offsets.iter().all(|value| *value >= 0)
}

fn is_copy_2d_target(target: u32) -> bool {
  target == TEXTURE_2D || (CUBE_FACE_0..CUBE_FACE_0 + 6).contains(&target)
}

/// Effective sized format of `copyTexImage2D`. `None` is a sized request
/// that is not the source format.
fn copy_effective(requested: u32, source: u32) -> Option<u32> {
  Some(match requested {
    RGBA | SRGB_ALPHA_EXT => match source {
      RGBA4 | RGB5_A1 | SRGB8_ALPHA8 => source,
      _ if requested == SRGB_ALPHA_EXT => SRGB8_ALPHA8,
      _ => RGBA8,
    },
    RGB | SRGB_EXT => match source {
      RGB565 | SRGB8 => source,
      _ if requested == SRGB_EXT => SRGB8,
      _ => RGB8,
    },
    ALPHA | LUMINANCE | LUMINANCE_ALPHA => requested,
    sized if sized == source => sized,
    _ => return None,
  })
}

fn copy_image_encoding(internal: u32) -> TexEncoding {
  let format = match internal {
    RGB | RGB8 | RGB565 | SRGB_EXT | SRGB8 => RGB,
    ALPHA => ALPHA,
    LUMINANCE => LUMINANCE,
    LUMINANCE_ALPHA => LUMINANCE_ALPHA,
    _ => RGBA,
  };
  TexEncoding {
    internal,
    format,
    type_: UNSIGNED_BYTE,
  }
}

fn sub_copy_encoding(texture: &Texture) -> Option<TexEncoding> {
  if texture.type_ != UNSIGNED_BYTE {
    return None;
  }
  let internal = match (texture.texel, texture.format) {
    (TexelKind::Rgba8, format) => format,
    (TexelKind::Rgba8Srgb, RGB) => SRGB8,
    (TexelKind::Rgba8Srgb, RGBA) => SRGB8_ALPHA8,
    _ => return None,
  };
  Some(TexEncoding {
    internal,
    format: texture.format,
    type_: UNSIGNED_BYTE,
  })
}

fn pack_copy_channels(rgba: &[u8], format: u32) -> Vec<u8> {
  let pixels = rgba.as_chunks::<4>().0;
  match format {
    RGBA => rgba.to_vec(),
    RGB => pixels
      .iter()
      .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
      .collect(),
    ALPHA => pixels.iter().map(|pixel| pixel[3]).collect(),
    LUMINANCE => pixels.iter().map(|pixel| pixel[0]).collect(),
    LUMINANCE_ALPHA => pixels
      .iter()
      .flat_map(|pixel| [pixel[0], pixel[3]])
      .collect(),
    _ => rgba.to_vec(),
  }
}

fn known_transfer_format(format: u32) -> bool {
  matches!(
    format,
    ALPHA
      | RGB
      | RGBA
      | LUMINANCE
      | LUMINANCE_ALPHA
      | RED
      | RG
      | RED_INTEGER
      | RGBA_INTEGER
      | crate::texformat::RG_INTEGER
      | crate::texformat::RGB_INTEGER
      | DEPTH_COMPONENT
      | DEPTH_STENCIL
  )
}

fn known_transfer_type(type_: u32) -> bool {
  matches!(
    type_,
    BYTE
      | UNSIGNED_BYTE
      | UNSIGNED_SHORT
      | UNSIGNED_INT
      | FLOAT
      | HALF_FLOAT
      | HALF_FLOAT_OES
      | INT_TYPE
      | crate::texformat::SHORT
      | UNSIGNED_SHORT_4_4_4_4
      | crate::texformat::UNSIGNED_SHORT_5_5_5_1
      | crate::texformat::UNSIGNED_SHORT_5_6_5
      | crate::texformat::UNSIGNED_INT_2_10_10_10_REV
      | crate::texformat::UNSIGNED_INT_10F_11F_11F_REV
      | UNSIGNED_INT_5_9_9_9_REV
      | UNSIGNED_INT_24_8
      | FLOAT_32_UNSIGNED_INT_24_8_REV
  )
}

fn unsized_color(format: u32) -> bool {
  matches!(format, ALPHA | RGB | RGBA | LUMINANCE | LUMINANCE_ALPHA)
}

fn srgb_pair(internal: u32, format: u32) -> bool {
  matches!(
    (internal, format),
    (SRGB_EXT | SRGB8, RGB) | (SRGB_ALPHA_EXT | SRGB8_ALPHA8, RGBA)
  )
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TextureClass {
  Float,
  Int,
  Uint,
  Depth,
}

/// The class of a sized internal format, or of an unsized one by its
/// transfer format and type.
pub(crate) fn texture_class(
  internal: u32,
  format: u32,
  type_: u32,
) -> TextureClass {
  const SIGNED: [u32; 12] = [
    0x8231, 0x8233, 0x8235, // R8I, R16I, R32I
    0x8237, 0x8239, 0x823B, // RG8I, RG16I, RG32I
    0x8D8F, 0x8D89, 0x8D83, // RGB8I, RGB16I, RGB32I
    0x8D8E, 0x8D88, 0x8D82, // RGBA8I, RGBA16I, RGBA32I
  ];
  const UNSIGNED: [u32; 13] = [
    0x8232, 0x8234, 0x8236, // R8UI, R16UI, R32UI
    0x8238, 0x823A, 0x823C, // RG8UI, RG16UI, RG32UI
    0x8D7D, 0x8D77, 0x8D71, // RGB8UI, RGB16UI, RGB32UI
    0x8D7C, 0x8D76, 0x8D70, // RGBA8UI, RGBA16UI, RGBA32UI
    0x906F, // RGB10_A2UI
  ];
  const INTEGER_FORMATS: [u32; 4] = [
    RED_INTEGER,
    0x8228, // RG_INTEGER
    0x8D98, // RGB_INTEGER
    0x8D99, // RGBA_INTEGER
  ];
  if SIGNED.contains(&internal) {
    return TextureClass::Int;
  }
  if UNSIGNED.contains(&internal) {
    return TextureClass::Uint;
  }
  if is_depth_token(internal) || is_depth_token(format) {
    return TextureClass::Depth;
  }
  if INTEGER_FORMATS.contains(&format) {
    return if matches!(type_, BYTE | 0x1402 | 0x1404) {
      TextureClass::Int
    } else {
      TextureClass::Uint
    };
  }
  TextureClass::Float
}

fn is_depth_token(token: u32) -> bool {
  matches!(
    token,
    DEPTH_COMPONENT
      | DEPTH_STENCIL
      | DEPTH_COMPONENT16
      | DEPTH_COMPONENT24
      | DEPTH_COMPONENT32F
      | DEPTH24_STENCIL8
      | DEPTH32F_STENCIL8
  )
}

fn release_gpu(texture: &mut Texture) {
  texture.gpu = None;
  texture.view = None;
  texture.sampler = None;
  texture.depth_gpu = None;
  texture.shadow = None;
  texture.sample_stale = false;
}

/// wgpu rejects `write_texture` into a depth format, so the attachment is a
/// second image filled by a fullscreen pass.
fn depth_attachment_texture(
  device: &wgpu::Device,
  texture: &Texture,
  mips: u32,
) -> Option<wgpu::Texture> {
  let TexelKind::Depth { stencil } = texture.texel else {
    return None;
  };
  if texture.target == TEXTURE_3D || mips == 0 {
    return None;
  }
  let base = texture.levels.get(texture.gpu_base as usize)?.as_ref()?;
  if base.width == 0 || base.height == 0 {
    return None;
  }
  let format = if stencil {
    wgpu::TextureFormat::Depth32FloatStencil8
  } else {
    wgpu::TextureFormat::Depth32Float
  };
  Some(device.create_texture(&wgpu::TextureDescriptor {
    label: Some("yuzuko-webgl-depth"),
    size: wgpu::Extent3d {
      width: base.width,
      height: base.height,
      depth_or_array_layers: base.depth.max(1),
    },
    mip_level_count: mips,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format,
    usage: wgpu::TextureUsages::TEXTURE_BINDING
      | wgpu::TextureUsages::RENDER_ATTACHMENT,
    view_formats: &[],
  }))
}

fn write_compressed(
  queue: &wgpu::Queue,
  gpu: &wgpu::Texture,
  format: wgpu::TextureFormat,
  mip: u32,
  level: &Level,
  images: u32,
) {
  let Some((blocks_x, blocks_y, block)) =
    crate::compressed::block_grid(format, level.width, level.height)
  else {
    return;
  };
  if images == 0 || blocks_x == 0 || blocks_y == 0 {
    return;
  }
  let row = (blocks_x * block) as usize;
  let need = row * blocks_y as usize * images as usize;
  if level.rgba.len() < need {
    return;
  }
  let (block_w, block_h) = format.block_dimensions();
  queue.write_texture(
    wgpu::TexelCopyTextureInfo {
      texture: gpu,
      mip_level: mip,
      origin: wgpu::Origin3d::ZERO,
      aspect: wgpu::TextureAspect::All,
    },
    &level.rgba[..need],
    wgpu::TexelCopyBufferLayout {
      offset: 0,
      bytes_per_row: Some(blocks_x * block),
      rows_per_image: Some(blocks_y),
    },
    wgpu::Extent3d {
      width: blocks_x * block_w,
      height: blocks_y * block_h,
      depth_or_array_layers: images,
    },
  );
}

struct CompressedUpload<'a> {
  level: usize,
  face: Option<usize>,
  internal: u32,
  format: wgpu::TextureFormat,
  geometry: CompressedGeom,
  width: u32,
  height: u32,
  depth: u32,
  data: &'a [u8],
}

fn write_compressed_upload(
  texture: &mut Texture,
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  upload: CompressedUpload<'_>,
) -> Result<(), u32> {
  if texture.immutable && !upload.geometry.sub {
    return Err(INVALID_OPERATION);
  }
  let fresh = texture.format == 0;
  let kind = TexelKind::Compressed(upload.format);
  if !fresh && (texture.format != upload.internal || texture.texel != kind) {
    return Err(INVALID_OPERATION);
  }
  if fresh {
    texture.format = upload.internal;
    texture.type_ = 0;
    texture.internal = upload.internal;
    texture.texel = kind;
  }
  let stored = if upload.geometry.sub {
    copy_compressed_sub(texture, &upload)
  } else {
    store_compressed_level(texture, &upload);
    Ok(())
  };
  if let Err(error) = stored {
    if fresh {
      texture.format = 0;
      texture.type_ = 0;
      texture.internal = 0;
      texture.texel = TexelKind::Rgba8;
    }
    return Err(error);
  }
  rebuild(device, queue, texture);
  Ok(())
}

fn store_compressed_level(
  texture: &mut Texture,
  upload: &CompressedUpload<'_>,
) {
  let index = upload.level;
  grow_levels(&mut texture.levels, index);
  let face_bytes = upload.data.len();
  let Some(face) = upload.face else {
    texture.levels[index] = Some(Level {
      width: upload.width,
      height: upload.height,
      depth: upload.depth.max(1),
      rgba: upload.data.to_vec(),
      faces: 1,
    });
    return;
  };
  let matches = texture.levels[index].as_ref().is_some_and(|level| {
    level.width == upload.width
      && level.height == upload.height
      && level.depth == 6
      && level.rgba.len() == face_bytes * 6
  });
  if !matches {
    texture.levels[index] = Some(Level {
      width: upload.width,
      height: upload.height,
      depth: 6,
      rgba: vec![0u8; face_bytes * 6],
      faces: 0,
    });
  }
  let Some(existing) = texture
    .levels
    .get_mut(index)
    .and_then(|level| level.as_mut())
  else {
    return;
  };
  let start = face * face_bytes;
  existing.rgba[start..start + face_bytes].copy_from_slice(upload.data);
  existing.faces |= 1 << face;
}

fn copy_compressed_sub(
  texture: &mut Texture,
  upload: &CompressedUpload<'_>,
) -> Result<(), u32> {
  let Some(level) = texture
    .levels
    .get_mut(upload.level)
    .and_then(|level| level.as_mut())
  else {
    return Err(INVALID_OPERATION);
  };
  let x = upload.geometry.offset[0] as u32;
  let y = upload.geometry.offset[1] as u32;
  if x.saturating_add(upload.width) > level.width
    || y.saturating_add(upload.height) > level.height
  {
    return Err(INVALID_VALUE);
  }
  let (layer0, layers) = if let Some(face) = upload.face {
    if face >= 6 || level.depth != 6 {
      return Err(INVALID_OPERATION);
    }
    (face as u32, 1)
  } else {
    let layers = upload.depth.max(1);
    if upload.geometry.z < 0 {
      return Err(INVALID_VALUE);
    }
    (upload.geometry.z as u32, layers)
  };
  if layer0.saturating_add(layers) > level.depth {
    return Err(INVALID_VALUE);
  }
  if !crate::compressed::sub_image_aligned(
    upload.format,
    [x, y],
    [upload.width, upload.height],
    [level.width, level.height],
  ) {
    return Err(INVALID_OPERATION);
  }
  let Some((src_blocks_x, src_blocks_y, block)) =
    crate::compressed::block_grid(upload.format, upload.width, upload.height)
  else {
    return Err(INVALID_VALUE);
  };
  let Some((dst_blocks_x, dst_blocks_y, _)) =
    crate::compressed::block_grid(upload.format, level.width, level.height)
  else {
    return Err(INVALID_VALUE);
  };
  let (block_w, block_h) = upload.format.block_dimensions();
  if block_w == 0 || block_h == 0 {
    return Err(INVALID_VALUE);
  }
  let origin_x = x / block_w;
  let origin_y = y / block_h;
  let row_bytes = (src_blocks_x * block) as usize;
  let dst_row = (dst_blocks_x * block) as usize;
  let src_slice = row_bytes * src_blocks_y as usize;
  let dst_slice = dst_row * dst_blocks_y as usize;
  for layer in 0..layers as usize {
    for row in 0..src_blocks_y as usize {
      let src_at = layer * src_slice + row * row_bytes;
      let dst_at = (layer0 as usize + layer) * dst_slice
        + (origin_y as usize + row) * dst_row
        + (origin_x * block) as usize;
      let end = dst_at + row_bytes;
      if src_at + row_bytes > upload.data.len() || end > level.rgba.len() {
        return Err(INVALID_OPERATION);
      }
      level.rgba[dst_at..end]
        .copy_from_slice(&upload.data[src_at..src_at + row_bytes]);
    }
  }
  Ok(())
}

struct DepthMip {
  sample: wgpu::TextureView,
  depth_attach: wgpu::TextureView,
  depth_sample: wgpu::TextureView,
  width: u32,
  height: u32,
  tag: u8,
}

impl Engine {
  fn depth_blit_views(&self, key: TexKey) -> Option<Vec<DepthMip>> {
    let texture = self.draw.textures.get(key)?;
    let TexelKind::Depth { stencil } = texture.texel else {
      return None;
    };
    let sample_tex = texture.gpu.clone()?;
    let depth_tex = texture.depth_gpu.clone()?;
    let count = sample_tex.mip_level_count() as usize;
    let tag = if stencil { 3 } else { 2 };
    let mut mips = Vec::new();
    let held = texture.levels.iter().skip(texture.gpu_base as usize);
    for (mip, image) in held.take(count).enumerate() {
      let image = image.as_ref()?;
      if image.width == 0 || image.height == 0 {
        continue;
      }
      let mip = mip as u32;
      // Each cube face and array layer is its own image.
      for layer in 0..image.depth {
        use wgpu::TextureAspect::{All, DepthOnly};
        mips.push(DepthMip {
          sample: layer_view(&sample_tex, mip, layer, All),
          depth_attach: layer_view(&depth_tex, mip, layer, All),
          depth_sample: layer_view(&depth_tex, mip, layer, DepthOnly),
          width: image.width,
          height: image.height,
          tag,
        });
      }
    }
    if mips.is_empty() { None } else { Some(mips) }
  }

  fn depth_upload_pass(&mut self, mip: &DepthMip) {
    let pipeline = self.depth_upload_pipeline(mip.tag);
    let layout = self.depth_upload_layout();
    let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("yuzuko-webgl-depth-upload"),
      layout: &layout,
      entries: &[wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::TextureView(&mip.sample),
      }],
    });
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-depth-upload"),
        });
    {
      let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-depth-upload"),
        color_attachments: &[],
        depth_stencil_attachment: Some(
          wgpu::RenderPassDepthStencilAttachment {
            view: &mip.depth_attach,
            depth_ops: Some(wgpu::Operations {
              load: wgpu::LoadOp::Clear(1.0),
              store: wgpu::StoreOp::Store,
            }),
            stencil_ops: (mip.tag == 3).then_some(wgpu::Operations {
              load: wgpu::LoadOp::Clear(0),
              store: wgpu::StoreOp::Store,
            }),
          },
        ),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
      pass.set_pipeline(&pipeline);
      pass.set_bind_group(0, &bind, &[]);
      pass.set_viewport(
        0.0,
        0.0,
        mip.width as f32,
        mip.height as f32,
        0.0,
        1.0,
      );
      pass.set_scissor_rect(0, 0, mip.width, mip.height);
      pass.draw(0..3, 0..1);
    }
    self.queue().submit([encoder.finish()]);
    crate::gpu::poll(&self.device);
  }

  fn depth_readback_pass(&mut self, mip: &DepthMip) {
    let pipeline = self.depth_readback_pipeline();
    let layout = self.depth_readback_layout();
    let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("yuzuko-webgl-depth-readback"),
      layout: &layout,
      entries: &[wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::TextureView(&mip.depth_sample),
      }],
    });
    let mut encoder =
      self
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
          label: Some("yuzuko-webgl-depth-readback"),
        });
    {
      let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-depth-readback"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
          view: &mip.sample,
          depth_slice: None,
          resolve_target: None,
          ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color {
              r: 0.0,
              g: 0.0,
              b: 0.0,
              a: 0.0,
            }),
            store: wgpu::StoreOp::Store,
          },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
      pass.set_pipeline(&pipeline);
      pass.set_bind_group(0, &bind, &[]);
      pass.set_viewport(
        0.0,
        0.0,
        mip.width as f32,
        mip.height as f32,
        0.0,
        1.0,
      );
      pass.set_scissor_rect(0, 0, mip.width, mip.height);
      pass.draw(0..3, 0..1);
    }
    self.queue().submit([encoder.finish()]);
    crate::gpu::poll(&self.device);
  }

  fn depth_upload_layout(&mut self) -> wgpu::BindGroupLayout {
    if let Some(layout) = &self.depth_upload_layout {
      return layout.clone();
    }
    let layout =
      self
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
          label: Some("yuzuko-webgl-depth-upload"),
          entries: &[float_texture_entry()],
        });
    self.depth_upload_layout = Some(layout.clone());
    layout
  }

  fn depth_upload_pipeline(&mut self, tag: u8) -> wgpu::RenderPipeline {
    if let Some(pipeline) = self.depth_upload_pipes.get(&tag) {
      return pipeline.clone();
    }
    let layout = self.depth_upload_layout();
    let shader =
      self
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
          label: Some("yuzuko-webgl-depth-upload"),
          source: wgpu::ShaderSource::Wgsl(DEPTH_UPLOAD_WGSL.into()),
        });
    let pipeline_layout =
      self
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
          label: Some("yuzuko-webgl-depth-upload"),
          bind_group_layouts: &[Some(&layout)],
          immediate_size: 0,
        });
    let targets: &[Option<wgpu::ColorTargetState>] = &[];
    let pipeline =
      self
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
          label: Some("yuzuko-webgl-depth-upload"),
          layout: Some(&pipeline_layout),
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
          depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::engine::depth_format_from_tag(tag),
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
          }),
          multisample: wgpu::MultisampleState::default(),
          fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets,
          }),
          multiview_mask: None,
          cache: None,
        });
    self.depth_upload_pipes.insert(tag, pipeline.clone());
    pipeline
  }

  fn depth_readback_layout(&mut self) -> wgpu::BindGroupLayout {
    if let Some(layout) = &self.depth_readback_layout {
      return layout.clone();
    }
    let layout =
      self
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
          label: Some("yuzuko-webgl-depth-readback"),
          entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
              sample_type: wgpu::TextureSampleType::Depth,
              view_dimension: wgpu::TextureViewDimension::D2,
              multisampled: false,
            },
            count: None,
          }],
        });
    self.depth_readback_layout = Some(layout.clone());
    layout
  }

  fn depth_readback_pipeline(&mut self) -> wgpu::RenderPipeline {
    if let Some(pipeline) = &self.depth_readback_pipe {
      return pipeline.clone();
    }
    let layout = self.depth_readback_layout();
    let shader =
      self
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
          label: Some("yuzuko-webgl-depth-readback"),
          source: wgpu::ShaderSource::Wgsl(DEPTH_READBACK_WGSL.into()),
        });
    let pipeline_layout =
      self
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
          label: Some("yuzuko-webgl-depth-readback"),
          bind_group_layouts: &[Some(&layout)],
          immediate_size: 0,
        });
    let targets = [Some(wgpu::ColorTargetState {
      format: wgpu::TextureFormat::Rgba16Float,
      blend: None,
      write_mask: wgpu::ColorWrites::ALL,
    })];
    let pipeline =
      self
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
          label: Some("yuzuko-webgl-depth-readback"),
          layout: Some(&pipeline_layout),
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
          depth_stencil: None,
          multisample: wgpu::MultisampleState::default(),
          fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &targets,
          }),
          multiview_mask: None,
          cache: None,
        });
    self.depth_readback_pipe = Some(pipeline.clone());
    pipeline
  }
}

/// A 2D view of one layer of one mip.
fn layer_view(
  texture: &wgpu::Texture,
  mip: u32,
  layer: u32,
  aspect: wgpu::TextureAspect,
) -> wgpu::TextureView {
  texture.create_view(&wgpu::TextureViewDescriptor {
    base_mip_level: mip,
    mip_level_count: Some(1),
    base_array_layer: layer,
    array_layer_count: Some(1),
    dimension: Some(wgpu::TextureViewDimension::D2),
    aspect,
    ..Default::default()
  })
}

fn float_texture_entry() -> wgpu::BindGroupLayoutEntry {
  wgpu::BindGroupLayoutEntry {
    binding: 0,
    visibility: wgpu::ShaderStages::FRAGMENT,
    ty: wgpu::BindingType::Texture {
      sample_type: wgpu::TextureSampleType::Float { filterable: false },
      view_dimension: wgpu::TextureViewDimension::D2,
      multisampled: false,
    },
    count: None,
  }
}

const DEPTH_UPLOAD_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  return vec4<f32>(positions[index], 0.0, 1.0);
}

struct FragOut {
  @builtin(frag_depth) depth: f32,
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> FragOut {
  let d = textureLoad(src, vec2<i32>(pos.xy), 0).r;
  return FragOut(d);
}
"#;

const DEPTH_READBACK_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_depth_2d;

@vertex
fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  return vec4<f32>(positions[index], 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let d = textureLoad(src, vec2<i32>(pos.xy), 0);
  return vec4<f32>(d, d, d, 1.0);
}
"#;

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn downsample_averages_snorm8() {
    let src = Level {
      width: 2,
      height: 1,
      depth: 1,
      rgba: vec![248, 0, 0, 127, 240, 0, 0, 127],
      faces: 1,
    };
    let out = downsample(&src, TEXTURE_2D, TexelKind::Rgba8Snorm);
    assert_eq!(out.rgba, vec![244, 0, 0, 127]);
  }

  #[test]
  fn downsample_averages_half_float() {
    let mut rgba = Vec::new();
    for value in [1.0f32, 3.0] {
      rgba.extend(half::f16::from_f32(value).to_le_bytes());
      rgba.extend(half::f16::from_f32(0.0).to_le_bytes());
      rgba.extend(half::f16::from_f32(0.0).to_le_bytes());
      rgba.extend(half::f16::from_f32(1.0).to_le_bytes());
    }
    let src = Level {
      width: 2,
      height: 1,
      depth: 1,
      rgba,
      faces: 1,
    };
    let out = downsample(&src, TEXTURE_2D, TexelKind::Rgba16Float);
    assert_eq!(out.width, 1);
    let red = half::f16::from_le_bytes([out.rgba[0], out.rgba[1]]).to_f32();
    assert!((red - 2.0).abs() < 0.02, "{red}");
  }

  #[test]
  fn unsized_copy_keeps_the_source_format() {
    assert_eq!(copy_effective(RGBA, RGBA8), Some(RGBA8));
    assert_eq!(copy_effective(RGBA, RGBA4), Some(RGBA4));
    assert_eq!(copy_effective(RGBA, RGB5_A1), Some(RGB5_A1));
    assert_eq!(copy_effective(RGB, RGBA8), Some(RGB8));
    assert_eq!(copy_effective(RGB, RGB565), Some(RGB565));
    assert_eq!(copy_effective(RGBA8, RGBA8), Some(RGBA8));
    assert_eq!(copy_effective(RGBA4, RGBA4), Some(RGBA4));
    assert_eq!(copy_effective(RGBA4, RGBA8), None);
    assert_eq!(copy_effective(RGBA8, RGBA4), None);
    assert_eq!(copy_effective(RGB8, RGB8), Some(RGB8));
    assert_eq!(copy_effective(ALPHA, RGBA8), Some(ALPHA));
  }

  fn snorm_image(engine: &Engine, texture: u64) -> Vec<u8> {
    let image = engine.draw.textures.get(key(texture)).expect("texture");
    assert_eq!(image.texel, TexelKind::Rgba8Snorm);
    let gpu = image.gpu.as_ref().expect("gpu texture");
    assert_eq!(gpu.format(), wgpu::TextureFormat::Rgba8Snorm);
    assert!(!gpu.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
    image.levels[0].as_ref().expect("level").rgba.clone()
  }

  /// WebGL 2 allocates the four 8-bit signed formats without
  /// `EXT_render_snorm`. They stay incomplete as color attachments.
  #[test]
  fn webgl2_snorm8_texture_allocates_and_stays_incomplete() {
    const SHORT: u32 = 0x1402;
    const R16_SNORM: u32 = 0x8F98;
    const FRAMEBUFFER: u32 = 0x8D40;
    const COLOR_ATTACHMENT0: u32 = 0x8CE0;
    const INCOMPLETE_ATTACHMENT: u32 = 0x8CD6;
    const RENDERBUFFER: u32 = 0x8D41;
    let formats = [
      (R8_SNORM, RED, vec![0, 0, 0, 127]),
      (RG8_SNORM, RG, vec![0, 0, 0, 127]),
      (RGB8_SNORM, RGB, vec![0, 0, 0, 127]),
      (RGBA8_SNORM, RGBA, vec![0, 0, 0, 0]),
    ];
    let mut engine =
      Engine::create(2, 1, 1, crate::engine::Attrs::default()).expect("gpu");
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(FRAMEBUFFER, fbo);
    for (internal, format, expected) in formats {
      let texture = engine.create_texture();
      engine.bind_texture(TEXTURE_2D, texture);
      engine.tex_image_2d_encoded(
        TEXTURE_2D,
        0,
        [1, 1],
        TexEncoding {
          internal,
          format,
          type_: BYTE,
        },
        &[],
      );
      assert_eq!(engine.error(), 0, "{internal:#x}");
      assert_eq!(snorm_image(&engine, texture), expected);
      engine.framebuffer_texture_2d(
        FRAMEBUFFER,
        COLOR_ATTACHMENT0,
        TEXTURE_2D,
        texture,
        0,
      );
      assert_eq!(engine.error(), 0);
      assert_eq!(
        engine.check_framebuffer_status(FRAMEBUFFER),
        INCOMPLETE_ATTACHMENT
      );
    }

    let texture = engine.create_texture();
    engine.bind_texture(TEXTURE_2D, texture);
    let pixels = vec![-8i8 as u8, -16i8 as u8, -32i8 as u8, -64i8 as u8];
    engine.tex_image_2d_encoded(
      TEXTURE_2D,
      0,
      [1, 1],
      TexEncoding {
        internal: RGBA8_SNORM,
        format: RGBA,
        type_: BYTE,
      },
      &pixels,
    );
    assert_eq!(engine.error(), 0);
    assert_eq!(snorm_image(&engine, texture), pixels);
    engine.tex_sub_image_2d_encoded(
      TEXTURE_2D,
      0,
      [0, 0],
      [1, 1],
      TexEncoding {
        internal: 0,
        format: RGBA,
        type_: BYTE,
      },
      &[-1i8 as u8, 2, 3, 4],
    );
    assert_eq!(engine.error(), 0);
    assert_eq!(snorm_image(&engine, texture), vec![-1i8 as u8, 2, 3, 4]);

    let rejected = engine.create_texture();
    engine.bind_texture(TEXTURE_2D, rejected);
    engine.tex_image_2d_encoded(
      TEXTURE_2D,
      0,
      [1, 1],
      TexEncoding {
        internal: R16_SNORM,
        format: RED,
        type_: SHORT,
      },
      &[],
    );
    assert_eq!(engine.error(), INVALID_OPERATION);
    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(RENDERBUFFER, renderbuffer);
    engine.renderbuffer_storage(RENDERBUFFER, R8_SNORM, 1, 1);
    assert_eq!(engine.error(), INVALID_ENUM);

    let mut webgl1 =
      Engine::create(1, 1, 1, crate::engine::Attrs::default()).expect("gpu");
    let texture = webgl1.create_texture();
    webgl1.bind_texture(TEXTURE_2D, texture);
    webgl1.tex_image_2d_encoded(
      TEXTURE_2D,
      0,
      [1, 1],
      TexEncoding {
        internal: R8_SNORM,
        format: RED,
        type_: BYTE,
      },
      &[],
    );
    assert_eq!(webgl1.error(), INVALID_OPERATION);
  }

  /// OpenGL ES 3.0 table 3.2: each sized color format accepts its transfer
  /// format and every type of its row, and stores four channels.
  #[test]
  fn webgl2_sized_color_formats_store_their_layout() {
    let mut engine =
      Engine::create(2, 1, 1, crate::engine::Attrs::default()).expect("gpu");
    let mut upload = |internal: u32, format: u32, type_: u32, pixels: &[u8]| {
      let texture = engine.create_texture();
      engine.bind_texture(TEXTURE_2D, texture);
      engine.tex_image_2d_encoded(
        TEXTURE_2D,
        0,
        [1, 1],
        TexEncoding {
          internal,
          format,
          type_,
        },
        pixels,
      );
      assert_eq!(engine.error(), 0, "{internal:#x}");
      let image = engine.draw.textures.get(key(texture)).expect("texture");
      let gpu = image.gpu.as_ref().expect("gpu texture").format();
      (gpu, image.levels[0].as_ref().expect("level").rgba.clone())
    };
    const R16F: u32 = 0x822D;
    const RG8UI: u32 = 0x8238;
    const R32I: u32 = 0x8235;
    const RGB10_A2UI: u32 = 0x906F;
    const RG_INTEGER: u32 = 0x8228;
    const UNSIGNED_INT_2_10_10_10_REV: u32 = 0x8368;
    let (gpu, rgba) = upload(R16F, RED, FLOAT, &0.5f32.to_le_bytes());
    assert_eq!(gpu, wgpu::TextureFormat::Rgba16Float);
    assert_eq!(rgba, vec![0x00, 0x38, 0, 0, 0, 0, 0x00, 0x3c]);
    let (gpu, rgba) = upload(RG8UI, RG_INTEGER, UNSIGNED_BYTE, &[200, 7]);
    assert_eq!(gpu, wgpu::TextureFormat::Rgba8Uint);
    assert_eq!(rgba, vec![200, 7, 0, 1]);
    let (gpu, rgba) =
      upload(R32I, RED_INTEGER, INT_TYPE, &(-5i32).to_le_bytes());
    assert_eq!(gpu, wgpu::TextureFormat::Rgba32Sint);
    assert_eq!(&rgba[..4], &(-5i32).to_le_bytes());
    let packed: u32 = 1000 | (3 << 30);
    let (gpu, rgba) = upload(
      RGB10_A2UI,
      RGBA_INTEGER,
      UNSIGNED_INT_2_10_10_10_REV,
      &packed.to_le_bytes(),
    );
    assert_eq!(gpu, wgpu::TextureFormat::Rgba16Uint);
    assert_eq!(rgba, vec![0xe8, 0x03, 0, 0, 0, 0, 3, 0]);
    // A type outside the row is `INVALID_OPERATION`.
    let texture = engine.create_texture();
    engine.bind_texture(TEXTURE_2D, texture);
    engine.tex_image_2d_encoded(
      TEXTURE_2D,
      0,
      [1, 1],
      TexEncoding {
        internal: RG8UI,
        format: RG_INTEGER,
        type_: BYTE,
      },
      &[],
    );
    assert_eq!(engine.error(), INVALID_OPERATION);
  }

  /// WebGL 2 allocates `RGB9_E5` without `WEBGL_render_shared_exponent`.
  /// The image stays incomplete as a color attachment.
  #[test]
  fn webgl2_rgb9e5_texture_allocates_and_stays_incomplete() {
    const FRAMEBUFFER: u32 = 0x8D40;
    const COLOR_ATTACHMENT0: u32 = 0x8CE0;
    const INCOMPLETE_ATTACHMENT: u32 = 0x8CD6;
    const RENDERBUFFER: u32 = 0x8D41;
    let mut engine =
      Engine::create(2, 1, 1, crate::engine::Attrs::default()).expect("gpu");
    let texture = engine.create_texture();
    engine.bind_texture(TEXTURE_2D, texture);
    engine.tex_image_2d_encoded(
      TEXTURE_2D,
      0,
      [1, 1],
      TexEncoding {
        internal: RGB9_E5,
        format: RGB,
        type_: UNSIGNED_INT_5_9_9_9_REV,
      },
      &[],
    );
    assert_eq!(engine.error(), 0);
    let image = engine.draw.textures.get(key(texture)).expect("texture");
    assert_eq!(image.texel, TexelKind::Rgb9e5);
    let gpu = image.gpu.as_ref().expect("gpu texture");
    assert_eq!(gpu.format(), wgpu::TextureFormat::Rgb9e5Ufloat);
    assert!(!gpu.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
    assert_eq!(
      image.levels[0].as_ref().expect("level").rgba,
      vec![0, 0, 0, 0]
    );
    let fbo = engine.create_framebuffer();
    engine.bind_framebuffer(FRAMEBUFFER, fbo);
    engine.framebuffer_texture_2d(
      FRAMEBUFFER,
      COLOR_ATTACHMENT0,
      TEXTURE_2D,
      texture,
      0,
    );
    assert_eq!(engine.error(), 0);
    assert_eq!(
      engine.check_framebuffer_status(FRAMEBUFFER),
      INCOMPLETE_ATTACHMENT
    );
    engine.generate_mipmap(TEXTURE_2D);
    assert_eq!(engine.error(), INVALID_OPERATION);
    let renderbuffer = engine.create_renderbuffer();
    engine.bind_renderbuffer(RENDERBUFFER, renderbuffer);
    engine.renderbuffer_storage(RENDERBUFFER, RGB9_E5, 1, 1);
    assert_eq!(engine.error(), INVALID_ENUM);

    let mut webgl1 =
      Engine::create(1, 1, 1, crate::engine::Attrs::default()).expect("gpu");
    let texture = webgl1.create_texture();
    webgl1.bind_texture(TEXTURE_2D, texture);
    webgl1.tex_image_2d_encoded(
      TEXTURE_2D,
      0,
      [1, 1],
      TexEncoding {
        internal: RGB9_E5,
        format: RGB,
        type_: UNSIGNED_INT_5_9_9_9_REV,
      },
      &[],
    );
    assert_eq!(webgl1.error(), INVALID_OPERATION);
  }
}

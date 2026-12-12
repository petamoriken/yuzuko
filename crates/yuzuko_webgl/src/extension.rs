//! Extensions this implementation can honor.
//!
//! `getExtension` returns the same object for a repeated name. A lost context
//! returns null. Enabling a name turns on the engine cap; restoring the
//! context enables those names again. On WebGL 2, a name the specification
//! moved into core returns null and is omitted from `getSupportedExtensions`.
//! Those caps start enabled, so the feature works without the call.

use yuzuko_core::op::Js;
use yuzuko_macros::op;

use crate::binding;
use crate::constants;
use crate::host;

pub(crate) const SUPPORTED: &[&str] = &[
  "ANGLE_instanced_arrays",
  "EXT_blend_minmax",
  "EXT_color_buffer_float",
  "EXT_color_buffer_half_float",
  "EXT_float_blend",
  "EXT_frag_depth",
  "EXT_sRGB",
  "EXT_shader_texture_lod",
  "EXT_texture_compression_bptc",
  "EXT_texture_compression_rgtc",
  "EXT_texture_filter_anisotropic",
  "KHR_parallel_shader_compile",
  "OES_element_index_uint",
  "OES_fbo_render_mipmap",
  "OES_standard_derivatives",
  "OES_texture_float",
  "OES_texture_float_linear",
  "OES_texture_half_float",
  "OES_texture_half_float_linear",
  "OES_vertex_array_object",
  "WEBGL_color_buffer_float",
  "WEBGL_compressed_texture_astc",
  "WEBGL_compressed_texture_etc",
  "WEBGL_compressed_texture_etc1",
  "WEBGL_compressed_texture_s3tc",
  "WEBGL_compressed_texture_s3tc_srgb",
  "WEBGL_debug_renderer_info",
  "WEBGL_debug_shaders",
  "WEBGL_depth_texture",
  "WEBGL_draw_buffers",
  "WEBGL_lose_context",
  "WEBGL_multi_draw",
];

/// WebGL 2 moved these into the core specification. `getExtension` returns
/// null and the cap is already on. Compressed formats stay extensions on
/// WebGL 2. `OES_texture_float` is listed only when the device can filter
/// 32-bit float; otherwise the name is omitted entirely.
const PROMOTED: &[&str] = &[
  "ANGLE_instanced_arrays",
  "EXT_blend_minmax",
  "EXT_color_buffer_half_float",
  "EXT_frag_depth",
  "EXT_sRGB",
  "EXT_shader_texture_lod",
  "OES_element_index_uint",
  "OES_fbo_render_mipmap",
  "OES_standard_derivatives",
  "OES_texture_float",
  "OES_texture_half_float",
  "OES_texture_half_float_linear",
  "OES_vertex_array_object",
  "WEBGL_depth_texture",
  "WEBGL_draw_buffers",
];

pub(crate) fn canonical(name: &str) -> Option<&'static str> {
  SUPPORTED.iter().copied().find(|item| *item == name)
}

pub(crate) fn promoted(name: &str) -> bool {
  PROMOTED.contains(&name)
}

/// Device features that decide which extension names are listed.
#[derive(Clone, Copy, Default)]
pub(crate) struct ListedDevice {
  pub webgl2: bool,
  pub filterable: bool,
  pub blendable: bool,
  pub bc: bool,
  pub etc2: bool,
  pub astc: bool,
  pub anisotropic: bool,
}

/// Names `getSupportedExtensions` returns. Feature-gated names are omitted
/// when the device cannot honor them. WebGL 2 also omits promoted names and
/// the WebGL 1-only `WEBGL_color_buffer_float`.
pub(crate) fn exposed(device: ListedDevice) -> Vec<&'static str> {
  SUPPORTED
    .iter()
    .copied()
    .filter(|name| listed(name, device))
    .collect()
}

fn listed(name: &str, device: ListedDevice) -> bool {
  if device.webgl2 && (promoted(name) || name == "WEBGL_color_buffer_float") {
    return false;
  }
  match name {
    "OES_texture_float" | "OES_texture_float_linear" => device.filterable,
    "EXT_float_blend" => device.blendable,
    "EXT_texture_compression_bptc"
    | "EXT_texture_compression_rgtc"
    | "WEBGL_compressed_texture_s3tc"
    | "WEBGL_compressed_texture_s3tc_srgb" => device.bc,
    "WEBGL_compressed_texture_etc" | "WEBGL_compressed_texture_etc1" => {
      device.etc2
    }
    "WEBGL_compressed_texture_astc" => device.astc,
    "EXT_texture_filter_anisotropic" => device.anisotropic,
    _ => true,
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  AngleInstancedArrays::install(scope);
  ExtBlendMinmax::install(scope);
  ExtFragDepth::install(scope);
  ExtShaderTextureLod::install(scope);
  OesElementIndexUint::install(scope);
  OesFboRenderMipmap::install(scope);
  OesStandardDerivatives::install(scope);
  OesVertexArrayObject::install(scope);
  WebglDebugRendererInfo::install(scope);
  WebglDrawBuffers::install(scope);
  WebglLoseContext::install(scope);
  ExtColorBufferFloat::install(scope);
  ExtColorBufferHalfFloat::install(scope);
  ExtFloatBlend::install(scope);
  ExtSrgb::install(scope);
  OesTextureFloat::install(scope);
  OesTextureFloatLinear::install(scope);
  OesTextureHalfFloat::install(scope);
  OesTextureHalfFloatLinear::install(scope);
  WebglColorBufferFloat::install(scope);
  constants::define_named(
    scope,
    "ANGLE_instanced_arrays",
    &[("VERTEX_ATTRIB_ARRAY_DIVISOR_ANGLE", 0x88FE)],
  );
  constants::define_named(
    scope,
    "EXT_blend_minmax",
    &[("MIN_EXT", 0x8007), ("MAX_EXT", 0x8008)],
  );
  constants::define_named(
    scope,
    "OES_standard_derivatives",
    &[("FRAGMENT_SHADER_DERIVATIVE_HINT_OES", 0x8B8B)],
  );
  constants::define_named(
    scope,
    "OES_vertex_array_object",
    &[("VERTEX_ARRAY_BINDING_OES", 0x85B5)],
  );
  constants::define_named(
    scope,
    "WEBGL_debug_renderer_info",
    &[
      ("UNMASKED_VENDOR_WEBGL", 0x9245),
      ("UNMASKED_RENDERER_WEBGL", 0x9246),
    ],
  );
  define_draw_buffers(scope);
  constants::define_named(
    scope,
    "EXT_sRGB",
    &[
      ("SRGB_EXT", 0x8C40),
      ("SRGB_ALPHA_EXT", 0x8C42),
      ("SRGB8_ALPHA8_EXT", 0x8C43),
      ("FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING_EXT", 0x8210),
    ],
  );
  constants::define_named(
    scope,
    "OES_texture_half_float",
    &[("HALF_FLOAT_OES", 0x8D61)],
  );
  constants::define_named(
    scope,
    "EXT_color_buffer_half_float",
    &[
      ("RGBA16F_EXT", 0x881A),
      ("RGB16F_EXT", 0x881B),
      ("FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT", 0x8211),
      ("UNSIGNED_NORMALIZED_EXT", 0x8C17),
    ],
  );
  constants::define_named(
    scope,
    "WEBGL_color_buffer_float",
    &[
      ("RGBA32F_EXT", 0x8814),
      ("FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE_EXT", 0x8211),
      ("UNSIGNED_NORMALIZED_EXT", 0x8C17),
    ],
  );
  ExtTextureCompressionBptc::install(scope);
  ExtTextureCompressionRgtc::install(scope);
  ExtTextureFilterAnisotropic::install(scope);
  KhrParallelShaderCompile::install(scope);
  WebglCompressedTextureAstc::install(scope);
  WebglCompressedTextureEtc::install(scope);
  WebglCompressedTextureEtc1::install(scope);
  WebglCompressedTextureS3tc::install(scope);
  WebglCompressedTextureS3tcSrgb::install(scope);
  WebglDebugShaders::install(scope);
  WebglDepthTexture::install(scope);
  WebglMultiDraw::install(scope);
  constants::define_named(
    scope,
    "EXT_texture_compression_bptc",
    &[
      ("COMPRESSED_RGBA_BPTC_UNORM_EXT", 0x8E8C),
      ("COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT", 0x8E8D),
      ("COMPRESSED_RGB_BPTC_SIGNED_FLOAT_EXT", 0x8E8E),
      ("COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT_EXT", 0x8E8F),
    ],
  );
  constants::define_named(
    scope,
    "EXT_texture_compression_rgtc",
    &[
      ("COMPRESSED_RED_RGTC1_EXT", 0x8DBB),
      ("COMPRESSED_SIGNED_RED_RGTC1_EXT", 0x8DBC),
      ("COMPRESSED_RED_GREEN_RGTC2_EXT", 0x8DBD),
      ("COMPRESSED_SIGNED_RED_GREEN_RGTC2_EXT", 0x8DBE),
    ],
  );
  constants::define_named(
    scope,
    "EXT_texture_filter_anisotropic",
    &[
      ("TEXTURE_MAX_ANISOTROPY_EXT", 0x84FE),
      ("MAX_TEXTURE_MAX_ANISOTROPY_EXT", 0x84FF),
    ],
  );
  constants::define_named(
    scope,
    "KHR_parallel_shader_compile",
    &[("COMPLETION_STATUS_KHR", 0x91B1)],
  );
  constants::define_named(scope, "WEBGL_compressed_texture_astc", ASTC);
  constants::define_named(
    scope,
    "WEBGL_compressed_texture_etc",
    &[
      ("COMPRESSED_R11_EAC", 0x9270),
      ("COMPRESSED_SIGNED_R11_EAC", 0x9271),
      ("COMPRESSED_RG11_EAC", 0x9272),
      ("COMPRESSED_SIGNED_RG11_EAC", 0x9273),
      ("COMPRESSED_RGB8_ETC2", 0x9274),
      ("COMPRESSED_SRGB8_ETC2", 0x9275),
      ("COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2", 0x9276),
      ("COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2", 0x9277),
      ("COMPRESSED_RGBA8_ETC2_EAC", 0x9278),
      ("COMPRESSED_SRGB8_ALPHA8_ETC2_EAC", 0x9279),
    ],
  );
  constants::define_named(
    scope,
    "WEBGL_compressed_texture_etc1",
    &[("COMPRESSED_RGB_ETC1_WEBGL", 0x8D64)],
  );
  constants::define_named(
    scope,
    "WEBGL_compressed_texture_s3tc",
    &[
      ("COMPRESSED_RGB_S3TC_DXT1_EXT", 0x83F0),
      ("COMPRESSED_RGBA_S3TC_DXT1_EXT", 0x83F1),
      ("COMPRESSED_RGBA_S3TC_DXT3_EXT", 0x83F2),
      ("COMPRESSED_RGBA_S3TC_DXT5_EXT", 0x83F3),
    ],
  );
  constants::define_named(
    scope,
    "WEBGL_compressed_texture_s3tc_srgb",
    &[
      ("COMPRESSED_SRGB_S3TC_DXT1_EXT", 0x8C4C),
      ("COMPRESSED_SRGB_ALPHA_S3TC_DXT1_EXT", 0x8C4D),
      ("COMPRESSED_SRGB_ALPHA_S3TC_DXT3_EXT", 0x8C4E),
      ("COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT", 0x8C4F),
    ],
  );
  constants::define_named(
    scope,
    "WEBGL_depth_texture",
    &[("UNSIGNED_INT_24_8_WEBGL", 0x84FA)],
  );
}

const ASTC: &[(&str, u32)] = &[
  ("COMPRESSED_RGBA_ASTC_4x4_KHR", 0x93B0),
  ("COMPRESSED_RGBA_ASTC_5x4_KHR", 0x93B1),
  ("COMPRESSED_RGBA_ASTC_5x5_KHR", 0x93B2),
  ("COMPRESSED_RGBA_ASTC_6x5_KHR", 0x93B3),
  ("COMPRESSED_RGBA_ASTC_6x6_KHR", 0x93B4),
  ("COMPRESSED_RGBA_ASTC_8x5_KHR", 0x93B5),
  ("COMPRESSED_RGBA_ASTC_8x6_KHR", 0x93B6),
  ("COMPRESSED_RGBA_ASTC_8x8_KHR", 0x93B7),
  ("COMPRESSED_RGBA_ASTC_10x5_KHR", 0x93B8),
  ("COMPRESSED_RGBA_ASTC_10x6_KHR", 0x93B9),
  ("COMPRESSED_RGBA_ASTC_10x8_KHR", 0x93BA),
  ("COMPRESSED_RGBA_ASTC_10x10_KHR", 0x93BB),
  ("COMPRESSED_RGBA_ASTC_12x10_KHR", 0x93BC),
  ("COMPRESSED_RGBA_ASTC_12x12_KHR", 0x93BD),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_4x4_KHR", 0x93D0),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_5x4_KHR", 0x93D1),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_5x5_KHR", 0x93D2),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_6x5_KHR", 0x93D3),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_6x6_KHR", 0x93D4),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_8x5_KHR", 0x93D5),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_8x6_KHR", 0x93D6),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_8x8_KHR", 0x93D7),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_10x5_KHR", 0x93D8),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_10x6_KHR", 0x93D9),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_10x8_KHR", 0x93DA),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_10x10_KHR", 0x93DB),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_12x10_KHR", 0x93DC),
  ("COMPRESSED_SRGB8_ALPHA8_ASTC_12x12_KHR", 0x93DD),
];

fn define_draw_buffers(scope: &mut v8::PinScope) {
  for index in 0..16u32 {
    constants::define_one(
      scope,
      "WEBGL_draw_buffers",
      &format!("COLOR_ATTACHMENT{index}_WEBGL"),
      0x8CE0 + index,
    );
    constants::define_one(
      scope,
      "WEBGL_draw_buffers",
      &format!("DRAW_BUFFER{index}_WEBGL"),
      0x8825 + index,
    );
  }
  constants::define_named(
    scope,
    "WEBGL_draw_buffers",
    &[
      ("MAX_COLOR_ATTACHMENTS_WEBGL", 0x8CDF),
      ("MAX_DRAW_BUFFERS_WEBGL", 0x8824),
    ],
  );
}

pub(crate) fn get_extension(
  scope: &mut v8::PinScope,
  id: u64,
  canvas: v8::Local<v8::Object>,
  name: &str,
) -> Js {
  let Some(name) = canonical(name) else {
    return Js::null(scope);
  };
  let webgl2 =
    host::with_engine(id, |engine| engine.version >= 2).unwrap_or(false);
  if webgl2 && (promoted(name) || name == "WEBGL_color_buffer_float") {
    return Js::null(scope);
  }
  if let Some(object) = host::cached_extension(scope, id, name) {
    return object_js(scope, object);
  }
  let enabled = host::with_engine(id, |engine| engine.enable_extension(name))
    .unwrap_or(false);
  if !enabled {
    return Js::null(scope);
  }
  host::note_enabled(id, name);
  let object = match name {
    "ANGLE_instanced_arrays" => wrap(scope, AngleInstancedArrays { id }),
    "EXT_blend_minmax" => wrap(scope, ExtBlendMinmax { id }),
    "EXT_frag_depth" => wrap(scope, ExtFragDepth { id }),
    "EXT_shader_texture_lod" => wrap(scope, ExtShaderTextureLod { id }),
    "OES_element_index_uint" => wrap(scope, OesElementIndexUint { id }),
    "OES_fbo_render_mipmap" => wrap(scope, OesFboRenderMipmap { id }),
    "OES_standard_derivatives" => wrap(scope, OesStandardDerivatives { id }),
    "OES_vertex_array_object" => wrap(scope, OesVertexArrayObject { id }),
    "WEBGL_debug_renderer_info" => wrap(scope, WebglDebugRendererInfo { id }),
    "WEBGL_draw_buffers" => wrap(scope, WebglDrawBuffers { id }),
    "EXT_color_buffer_float" => wrap(scope, ExtColorBufferFloat { id }),
    "EXT_color_buffer_half_float" => {
      wrap(scope, ExtColorBufferHalfFloat { id })
    }
    "EXT_float_blend" => wrap(scope, ExtFloatBlend { id }),
    "EXT_sRGB" => wrap(scope, ExtSrgb { id }),
    "OES_texture_float" => wrap(scope, OesTextureFloat { id }),
    "OES_texture_float_linear" => wrap(scope, OesTextureFloatLinear { id }),
    "OES_texture_half_float" => wrap(scope, OesTextureHalfFloat { id }),
    "OES_texture_half_float_linear" => {
      wrap(scope, OesTextureHalfFloatLinear { id })
    }
    "WEBGL_color_buffer_float" => wrap(scope, WebglColorBufferFloat { id }),
    "EXT_texture_compression_bptc" => {
      wrap(scope, ExtTextureCompressionBptc { id })
    }
    "EXT_texture_compression_rgtc" => {
      wrap(scope, ExtTextureCompressionRgtc { id })
    }
    "EXT_texture_filter_anisotropic" => {
      wrap(scope, ExtTextureFilterAnisotropic { id })
    }
    "KHR_parallel_shader_compile" => {
      wrap(scope, KhrParallelShaderCompile { id })
    }
    "WEBGL_compressed_texture_astc" => {
      wrap(scope, WebglCompressedTextureAstc { id })
    }
    "WEBGL_compressed_texture_etc" => {
      wrap(scope, WebglCompressedTextureEtc { id })
    }
    "WEBGL_compressed_texture_etc1" => {
      wrap(scope, WebglCompressedTextureEtc1 { id })
    }
    "WEBGL_compressed_texture_s3tc" => {
      wrap(scope, WebglCompressedTextureS3tc { id })
    }
    "WEBGL_compressed_texture_s3tc_srgb" => {
      wrap(scope, WebglCompressedTextureS3tcSrgb { id })
    }
    "WEBGL_debug_shaders" => wrap(scope, WebglDebugShaders { id }),
    "WEBGL_depth_texture" => wrap(scope, WebglDepthTexture { id }),
    "WEBGL_multi_draw" => wrap(scope, WebglMultiDraw { id }),
    "WEBGL_lose_context" => {
      let weak = {
        let unit: &mut v8::PinScope<'_, '_, ()> = &mut *scope;
        let isolate: &mut v8::Isolate = &mut *unit;
        v8::Weak::new(isolate, canvas)
      };
      wrap(scope, WebglLoseContext { id, canvas: weak })
    }
    _ => return Js::null(scope),
  };
  host::remember_extension(scope, id, name, object);
  object_js(scope, object)
}

fn object_js(scope: &mut v8::PinScope, object: v8::Local<v8::Object>) -> Js {
  let value: v8::Local<v8::Value> = object.into();
  Js(v8::Global::new(scope, value))
}

fn wrap<'s, T>(
  scope: &mut v8::PinScope<'s, '_>,
  value: T,
) -> v8::Local<'s, v8::Object>
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  unsafe { yuzuko_core::op::wrap_instance(scope, value) }
}

macro_rules! extension_object {
  ($name:ident, $cname:literal) => {
    struct $name {
      // Constant-only extensions never read the canvas id.
      #[allow(dead_code)]
      id: u64,
    }

    unsafe impl v8::cppgc::GarbageCollected for $name {
      fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

      fn get_name(&self) -> &'static std::ffi::CStr {
        $cname
      }
    }
  };
}

extension_object!(AngleInstancedArrays, c"ANGLE_instanced_arrays");
extension_object!(ExtBlendMinmax, c"EXT_blend_minmax");
extension_object!(ExtFragDepth, c"EXT_frag_depth");
extension_object!(ExtShaderTextureLod, c"EXT_shader_texture_lod");
extension_object!(OesElementIndexUint, c"OES_element_index_uint");
extension_object!(OesFboRenderMipmap, c"OES_fbo_render_mipmap");
extension_object!(OesStandardDerivatives, c"OES_standard_derivatives");
extension_object!(OesVertexArrayObject, c"OES_vertex_array_object");
extension_object!(WebglDebugRendererInfo, c"WEBGL_debug_renderer_info");
extension_object!(WebglDrawBuffers, c"WEBGL_draw_buffers");
extension_object!(ExtColorBufferFloat, c"EXT_color_buffer_float");
extension_object!(ExtColorBufferHalfFloat, c"EXT_color_buffer_half_float");
extension_object!(ExtFloatBlend, c"EXT_float_blend");
extension_object!(ExtSrgb, c"EXT_sRGB");
extension_object!(OesTextureFloat, c"OES_texture_float");
extension_object!(OesTextureFloatLinear, c"OES_texture_float_linear");
extension_object!(OesTextureHalfFloat, c"OES_texture_half_float");
extension_object!(OesTextureHalfFloatLinear, c"OES_texture_half_float_linear");
extension_object!(WebglColorBufferFloat, c"WEBGL_color_buffer_float");
extension_object!(ExtTextureCompressionBptc, c"EXT_texture_compression_bptc");
extension_object!(ExtTextureCompressionRgtc, c"EXT_texture_compression_rgtc");
extension_object!(
  ExtTextureFilterAnisotropic,
  c"EXT_texture_filter_anisotropic"
);
extension_object!(KhrParallelShaderCompile, c"KHR_parallel_shader_compile");
extension_object!(WebglCompressedTextureAstc, c"WEBGL_compressed_texture_astc");
extension_object!(WebglCompressedTextureEtc, c"WEBGL_compressed_texture_etc");
extension_object!(WebglCompressedTextureEtc1, c"WEBGL_compressed_texture_etc1");
extension_object!(WebglCompressedTextureS3tc, c"WEBGL_compressed_texture_s3tc");
extension_object!(
  WebglCompressedTextureS3tcSrgb,
  c"WEBGL_compressed_texture_s3tc_srgb"
);
extension_object!(WebglDebugShaders, c"WEBGL_debug_shaders");
extension_object!(WebglDepthTexture, c"WEBGL_depth_texture");
extension_object!(WebglMultiDraw, c"WEBGL_multi_draw");

#[op(name = "ANGLE_instanced_arrays")]
impl AngleInstancedArrays {
  #[rename("drawArraysInstancedANGLE")]
  fn draw_arrays_instanced_angle(
    &self,
    mode: u32,
    first: i32,
    count: i32,
    primcount: i32,
  ) {
    binding::draw_arrays_instanced(self.id, mode, first, count, primcount);
  }

  #[rename("drawElementsInstancedANGLE")]
  fn draw_elements_instanced_angle(
    &self,
    mode: u32,
    count: i32,
    type_: u32,
    offset: i32,
    primcount: i32,
  ) {
    binding::draw_elements_instanced(
      self.id, mode, count, type_, offset, primcount,
    );
  }

  #[rename("vertexAttribDivisorANGLE")]
  fn vertex_attrib_divisor_angle(
    &self,
    index: u32,
    divisor: u32,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::vertex_attrib_divisor(self.id, index, divisor)
  }
}

#[op(name = "EXT_blend_minmax")]
impl ExtBlendMinmax {}

#[op(name = "EXT_frag_depth")]
impl ExtFragDepth {}

#[op(name = "EXT_shader_texture_lod")]
impl ExtShaderTextureLod {}

#[op(name = "OES_element_index_uint")]
impl OesElementIndexUint {}

#[op(name = "OES_fbo_render_mipmap")]
impl OesFboRenderMipmap {}

#[op(name = "OES_standard_derivatives")]
impl OesStandardDerivatives {}

#[op(name = "OES_vertex_array_object")]
impl OesVertexArrayObject {
  #[rename("createVertexArrayOES")]
  fn create_vertex_array_oes(&self, scope: &mut v8::PinScope) -> Js {
    binding::create_vertex_array_oes(scope, self.id)
  }

  #[rename("deleteVertexArrayOES")]
  fn delete_vertex_array_oes(
    &self,
    scope: &mut v8::PinScope,
    array: v8::Local<v8::Value>,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::delete_vertex_array_oes(scope, self.id, array)
  }

  #[rename("isVertexArrayOES")]
  fn is_vertex_array_oes(
    &self,
    scope: &mut v8::PinScope,
    array: v8::Local<v8::Value>,
  ) -> bool {
    binding::is_vertex_array_oes(scope, self.id, array)
  }

  #[rename("bindVertexArrayOES")]
  fn bind_vertex_array_oes(
    &self,
    scope: &mut v8::PinScope,
    array: v8::Local<v8::Value>,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::bind_vertex_array_oes(scope, self.id, array)
  }
}

#[op(name = "WEBGL_debug_renderer_info")]
impl WebglDebugRendererInfo {}

#[op(name = "EXT_color_buffer_float")]
impl ExtColorBufferFloat {}

#[op(name = "EXT_color_buffer_half_float")]
impl ExtColorBufferHalfFloat {}

#[op(name = "EXT_float_blend")]
impl ExtFloatBlend {}

#[op(name = "EXT_sRGB")]
impl ExtSrgb {}

#[op(name = "OES_texture_float")]
impl OesTextureFloat {}

#[op(name = "OES_texture_float_linear")]
impl OesTextureFloatLinear {}

#[op(name = "OES_texture_half_float")]
impl OesTextureHalfFloat {}

#[op(name = "OES_texture_half_float_linear")]
impl OesTextureHalfFloatLinear {}

#[op(name = "WEBGL_color_buffer_float")]
impl WebglColorBufferFloat {}

#[op(name = "EXT_texture_compression_bptc")]
impl ExtTextureCompressionBptc {}

#[op(name = "EXT_texture_compression_rgtc")]
impl ExtTextureCompressionRgtc {}

#[op(name = "EXT_texture_filter_anisotropic")]
impl ExtTextureFilterAnisotropic {}

#[op(name = "KHR_parallel_shader_compile")]
impl KhrParallelShaderCompile {}

#[op(name = "WEBGL_compressed_texture_astc")]
impl WebglCompressedTextureAstc {
  #[rename("getSupportedProfiles")]
  fn get_supported_profiles(&self, scope: &mut v8::PinScope) -> Js {
    binding::astc_profiles(scope, self.id)
  }
}

#[op(name = "WEBGL_compressed_texture_etc")]
impl WebglCompressedTextureEtc {}

#[op(name = "WEBGL_compressed_texture_etc1")]
impl WebglCompressedTextureEtc1 {}

#[op(name = "WEBGL_compressed_texture_s3tc")]
impl WebglCompressedTextureS3tc {}

#[op(name = "WEBGL_compressed_texture_s3tc_srgb")]
impl WebglCompressedTextureS3tcSrgb {}

#[op(name = "WEBGL_debug_shaders")]
impl WebglDebugShaders {
  #[rename("getTranslatedShaderSource")]
  fn get_translated_shader_source(
    &self,
    scope: &mut v8::PinScope,
    shader: v8::Local<v8::Value>,
  ) -> Js {
    binding::translated_shader_source(scope, self.id, shader)
  }
}

#[op(name = "WEBGL_depth_texture")]
impl WebglDepthTexture {}

#[op(name = "WEBGL_multi_draw")]
impl WebglMultiDraw {
  #[rename("multiDrawArraysWEBGL")]
  #[length(6)]
  fn multi_draw_arrays_webgl(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::multi_draw_arrays(scope, self.id, args)
  }

  #[rename("multiDrawElementsWEBGL")]
  #[length(7)]
  fn multi_draw_elements_webgl(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::multi_draw_elements(scope, self.id, args)
  }

  #[rename("multiDrawArraysInstancedWEBGL")]
  #[length(8)]
  fn multi_draw_arrays_instanced_webgl(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::multi_draw_arrays_instanced(scope, self.id, args)
  }

  #[rename("multiDrawElementsInstancedWEBGL")]
  #[length(9)]
  fn multi_draw_elements_instanced_webgl(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::multi_draw_elements_instanced(scope, self.id, args)
  }
}

#[op(name = "WEBGL_draw_buffers")]
impl WebglDrawBuffers {
  #[rename("drawBuffersWEBGL")]
  #[length(1)]
  fn draw_buffers_webgl(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), yuzuko_core::op::OpError> {
    binding::draw_buffers(scope, self.id, args)
  }
}

struct WebglLoseContext {
  id: u64,
  canvas: v8::Weak<v8::Object>,
}

unsafe impl v8::cppgc::GarbageCollected for WebglLoseContext {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WEBGL_lose_context"
  }
}

#[op(name = "WEBGL_lose_context")]
impl WebglLoseContext {
  #[rename("loseContext")]
  fn lose_context(&self, scope: &mut v8::PinScope) {
    host::lose_context(scope, self.id, &self.canvas);
  }

  #[rename("restoreContext")]
  fn restore_context(&self, scope: &mut v8::PinScope) {
    host::restore_context(scope, self.id, &self.canvas);
  }
}

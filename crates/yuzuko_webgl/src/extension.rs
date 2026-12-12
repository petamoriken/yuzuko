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
  "EXT_frag_depth",
  "EXT_shader_texture_lod",
  "OES_element_index_uint",
  "OES_fbo_render_mipmap",
  "OES_standard_derivatives",
  "OES_vertex_array_object",
  "WEBGL_debug_renderer_info",
  "WEBGL_draw_buffers",
  "WEBGL_lose_context",
];

/// WebGL 2 moved these into the core specification. `EXT_sRGB`, float and
/// half-float textures, and `WEBGL_depth_texture` are also core there, and
/// this runtime does not implement them, so they stay unknown names.
const PROMOTED: &[&str] = &[
  "ANGLE_instanced_arrays",
  "EXT_blend_minmax",
  "EXT_frag_depth",
  "EXT_shader_texture_lod",
  "OES_element_index_uint",
  "OES_fbo_render_mipmap",
  "OES_standard_derivatives",
  "OES_vertex_array_object",
  "WEBGL_draw_buffers",
];

const WEBGL2_EXTENSIONS: &[&str] =
  &["WEBGL_debug_renderer_info", "WEBGL_lose_context"];

pub(crate) fn canonical(name: &str) -> Option<&'static str> {
  SUPPORTED.iter().copied().find(|item| *item == name)
}

pub(crate) fn promoted(name: &str) -> bool {
  PROMOTED.contains(&name)
}

pub(crate) fn exposed(webgl2: bool) -> &'static [&'static str] {
  if webgl2 { WEBGL2_EXTENSIONS } else { SUPPORTED }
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
}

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
  if webgl2 && promoted(name) {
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

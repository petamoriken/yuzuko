//! JavaScript arguments in, engine calls out.
//!
//! Buffer bytes are copied before the context slot is borrowed. GL errors stay
//! sticky. A foreign object sets `INVALID_OPERATION` and does not unbind.

use yuzuko_core::op::{FromV8, Js, OpError};

use crate::color::ColorSpace;
use crate::draw::{
  ActiveInfo, FixedState, IndexedParameter, MultiDraw, StencilFace,
  UniformQuery, UniformRead,
};
use crate::engine::Engine;
use crate::fbo::AttachmentQuery;
use crate::gl2::SamplerValue;
use crate::host::{self, ObjectRef};
use crate::objects::{
  GlName, KIND_BUFFER, KIND_FRAMEBUFFER, KIND_PROGRAM, KIND_QUERY,
  KIND_RENDERBUFFER, KIND_SAMPLER, KIND_SHADER, KIND_SYNC, KIND_TEXTURE,
  KIND_TRANSFORM_FEEDBACK, KIND_VERTEX_ARRAY, WebGLActiveInfo, WebGLBuffer,
  WebGLFramebuffer, WebGLProgram, WebGLQuery, WebGLRenderbuffer, WebGLSampler,
  WebGLShader, WebGLShaderPrecisionFormat, WebGLSync, WebGLTexture,
  WebGLTransformFeedback, WebGLUniformLocation, WebGLVertexArrayObject,
  WebGLVertexArrayObjectOES,
};
use crate::query::QueryRead;
use crate::texture::{CompressedGeom, PixelView, TexEncoding, TexParameter};

const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const UNSIGNED_BYTE: u32 = 0x1401;
const ALPHA: u32 = 0x1906;
const RGB: u32 = 0x1907;
const RGBA: u32 = 0x1908;
const LUMINANCE: u32 = 0x1909;
const LUMINANCE_ALPHA: u32 = 0x190A;
const MAX_BYTES: f64 = (256 * 1024 * 1024) as f64;

pub(crate) fn context_attributes(scope: &mut v8::PinScope, id: u64) -> Js {
  let Some(attrs) = host::with_engine(id, |engine| engine.attrs()) else {
    return Js::null(scope);
  };
  let object = v8::Object::new(scope);
  data_bool(scope, object, "alpha", attrs.alpha);
  data_bool(scope, object, "depth", attrs.depth);
  data_bool(scope, object, "stencil", attrs.stencil);
  data_bool(scope, object, "antialias", false);
  data_bool(
    scope,
    object,
    "premultipliedAlpha",
    attrs.premultiplied_alpha,
  );
  data_bool(
    scope,
    object,
    "preserveDrawingBuffer",
    attrs.preserve_drawing_buffer,
  );
  data_str(scope, object, "powerPreference", "default");
  data_bool(scope, object, "failIfMajorPerformanceCaveat", false);
  data_bool(scope, object, "desynchronized", false);
  data_bool(scope, object, "xrCompatible", false);
  js_value(scope, object.into())
}

pub(crate) fn drawing_size(id: u64) -> (u32, u32) {
  host::with_engine(id, |engine| engine.drawing_size()).unwrap_or((0, 0))
}

/// `RGBA8` when the context has an alpha channel, otherwise `RGB8`.
///
/// The drawing buffer is stored as RGBA8 either way.
pub(crate) fn drawing_buffer_format(id: u64) -> u32 {
  const RGBA8: u32 = 0x8058;
  const RGB8: u32 = 0x8051;
  match host::context_attrs(id) {
    Some(attrs) if !attrs.alpha => RGB8,
    _ => RGBA8,
  }
}

pub(crate) fn enable(id: u64, cap: u32) {
  let _ = host::with_engine(id, |engine| engine.enable(cap));
}

pub(crate) fn disable(id: u64, cap: u32) {
  let _ = host::with_engine(id, |engine| engine.disable(cap));
}

pub(crate) fn is_enabled(id: u64, cap: u32) -> bool {
  host::with_engine(id, |engine| engine.is_enabled(cap)).unwrap_or(false)
}

pub(crate) fn viewport(id: u64, x: i32, y: i32, width: i32, height: i32) {
  let _ = host::with_engine(id, |engine| engine.viewport(x, y, width, height));
}

pub(crate) fn scissor(id: u64, x: i32, y: i32, width: i32, height: i32) {
  let _ = host::with_engine(id, |engine| engine.scissor(x, y, width, height));
}

pub(crate) fn clear_color(
  id: u64,
  red: f64,
  green: f64,
  blue: f64,
  alpha: f64,
) {
  let _ = host::with_engine(id, |engine| {
    engine.clear_color(clampf(red), clampf(green), clampf(blue), clampf(alpha));
  });
}

pub(crate) fn clear_depth(id: u64, depth: f64) {
  let _ = host::with_engine(id, |engine| engine.clear_depth(clampf(depth)));
}

pub(crate) fn clear_stencil(id: u64, stencil: i32) {
  let _ = host::with_engine(id, |engine| engine.clear_stencil(stencil));
}

pub(crate) fn clear(id: u64, mask: u32) {
  let _ = host::with_engine(id, |engine| engine.clear(mask));
}

pub(crate) fn color_mask(
  id: u64,
  red: bool,
  green: bool,
  blue: bool,
  alpha: bool,
) {
  let _ =
    host::with_engine(id, |engine| engine.color_mask(red, green, blue, alpha));
}

pub(crate) fn finish(id: u64) {
  let _ = host::with_engine(id, |engine| {
    engine.flush_draws();
    crate::gpu::poll(&engine.device);
  });
}

pub(crate) fn flush(id: u64) {
  let _ = host::with_engine(id, |engine| engine.submit_draws());
}

pub(crate) fn create_buffer(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_BUFFER,
    |engine| engine.create_buffer(),
    |key| WebGLBuffer::new(id, key),
  )
}

pub(crate) fn bind_buffer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLBuffer>(
    scope,
    id,
    value,
    "Expected a WebGLBuffer",
    |engine, key| {
      engine.bind_buffer(target, key);
    },
  )
}

pub(crate) fn delete_buffer(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if value.is_null_or_undefined() {
    return Ok(());
  }
  match host::object_ref::<WebGLBuffer>(
    scope,
    id,
    value,
    "Expected a WebGLBuffer",
  )? {
    ObjectRef::Null => Ok(()),
    ObjectRef::Key(key) => {
      let removed = host::with_engine(id, |engine| engine.delete_buffer(key))
        .unwrap_or_default();
      forget_buffers(id, removed);
      Ok(())
    }
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(())
    }
  }
}

pub(crate) fn is_buffer(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLBuffer>(scope, id, value, Engine::has_buffer)
}

pub(crate) fn buffer_data(
  scope: &mut v8::PinScope,
  id: u64,
  webgl2: bool,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let target = u32::from_v8(scope, args.get(0))?;
  let usage = u32::from_v8(scope, args.get(2))?;
  let source = args.get(1);
  // `null` and `undefined` select the nullable buffer overload. WebGL
  // rejects that with `INVALID_VALUE`. Any other non-buffer uses the size
  // overload, and `ToNumber` of `NaN` is a zero-length allocation.
  let bytes = if source.is_null_or_undefined() {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  } else if host::is_buffer_source(scope, source) {
    let bytes = host::copy_source(scope, source)?;
    match view_element_range(scope, id, webgl2, source, bytes, 3, args)? {
      Some(bytes) => bytes,
      None => return Ok(()),
    }
  } else {
    let number = f64::from_v8(scope, source)?;
    if number.is_nan() {
      Vec::new()
    } else {
      match byte_size(number) {
        Ok(size) => vec![0u8; size],
        Err(true) => {
          return Err(OpError::type_("The buffer size is not a number"));
        }
        Err(false) => {
          gl_error(id, INVALID_VALUE);
          return Ok(());
        }
      }
    }
  };
  if !usage_ok(webgl2, usage) {
    gl_error(id, INVALID_ENUM);
    return Ok(());
  }
  let _ = host::with_engine(id, |engine| {
    engine.buffer_data_usage(target, &bytes, usage)
  });
  Ok(())
}

pub(crate) fn buffer_sub_data(
  scope: &mut v8::PinScope,
  id: u64,
  webgl2: bool,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let target = u32::from_v8(scope, args.get(0))?;
  let offset = i32::from_v8(scope, args.get(1))?;
  let source = args.get(2);
  if !host::is_buffer_source(scope, source) {
    return Err(OpError::type_("Expected a BufferSource"));
  }
  let bytes = host::copy_source(scope, source)?;
  let Some(bytes) =
    view_element_range(scope, id, webgl2, source, bytes, 3, args)?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.buffer_sub_data(target, offset, &bytes);
  });
  Ok(())
}

/// The bytes a WebGL 2 view overload uploads.
///
/// `srcOffset` and `length` count elements. A missing or zero `length` reads
/// through the end of the view. A bare `ArrayBuffer` keeps the 3-argument
/// overload, and WebGL 1 ignores the extra arguments. `None` means
/// `INVALID_VALUE` was already recorded.
fn view_element_range(
  scope: &mut v8::PinScope,
  id: u64,
  webgl2: bool,
  source: v8::Local<v8::Value>,
  mut bytes: Vec<u8>,
  offset_index: i32,
  args: &v8::FunctionCallbackArguments,
) -> Result<Option<Vec<u8>>, OpError> {
  if !webgl2
    || args.length() <= offset_index
    || v8::Local::<v8::ArrayBufferView>::try_from(source).is_err()
  {
    return Ok(Some(bytes));
  }
  let element = element_size(source);
  let count = bytes.len() / element;
  let offset = optional_u32(scope, args, offset_index)?.unwrap_or(0) as usize;
  let length =
    optional_u32(scope, args, offset_index + 1)?.unwrap_or(0) as usize;
  if offset > count {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  }
  let length = if length == 0 { count - offset } else { length };
  let Some(end) = offset.checked_add(length).filter(|end| *end <= count) else {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  };
  let start = offset * element;
  let end = end * element;
  bytes.truncate(end);
  bytes.drain(..start);
  Ok(Some(bytes))
}

pub(crate) fn create_shader(
  scope: &mut v8::PinScope,
  id: u64,
  type_: u32,
) -> Js {
  let key =
    host::with_engine(id, |engine| engine.create_shader(type_)).unwrap_or(0);
  if key == 0 {
    return Js::null(scope);
  }
  let object =
    unsafe { yuzuko_core::op::wrap_instance(scope, WebGLShader::new(id, key)) };
  publish_object(scope, id, KIND_SHADER, key, object)
}

pub(crate) fn shader_source(
  scope: &mut v8::PinScope,
  id: u64,
  shader: v8::Local<v8::Value>,
  source: String,
) -> Result<(), OpError> {
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.shader_source(shader, &source));
  Ok(())
}

pub(crate) fn compile_shader(
  scope: &mut v8::PinScope,
  id: u64,
  shader: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.compile_shader(shader));
  Ok(())
}

pub(crate) fn shader_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  shader: v8::Local<v8::Value>,
  pname: u32,
) -> Result<Js, OpError> {
  // KHR_parallel_shader_compile: nothing is pending on a lost context,
  // whose objects are no longer this context's.
  if pname == 0x91B1 && !shader.is_null_or_undefined() && host::is_lost(id) {
    return Ok(js_bool(scope, true));
  }
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(Js::null(scope));
  };
  let value =
    host::with_engine(id, |engine| engine.shader_parameter(shader, pname));
  Ok(match value {
    Some(Some(value)) if matches!(pname, 0x8B81 | 0x8B80 | 0x91B1) => {
      js_bool(scope, value != 0)
    }
    Some(Some(value)) => js_i32(scope, value),
    _ => Js::null(scope),
  })
}

pub(crate) fn shader_info_log(
  scope: &mut v8::PinScope,
  id: u64,
  shader: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(String::new());
  };
  Ok(
    host::with_engine(id, |engine| {
      if !engine.has_shader(shader) {
        engine.set_error(INVALID_OPERATION);
        return String::new();
      }
      engine.shader_log(shader)
    })
    .unwrap_or_default(),
  )
}

pub(crate) fn delete_shader(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_name::<WebGLShader>(
    scope,
    id,
    value,
    KIND_SHADER,
    "Expected a WebGLShader",
    Engine::delete_shader,
  )
}

pub(crate) fn is_shader(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLShader>(scope, id, value, Engine::has_shader)
}

pub(crate) fn create_program(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_PROGRAM,
    |engine| engine.create_program(),
    |key| WebGLProgram::new(id, key),
  )
}

pub(crate) fn attach_shader(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  shader: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.attach_shader(program, shader));
  Ok(())
}

pub(crate) fn detach_shader(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  shader: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.detach_shader(program, shader));
  Ok(())
}

pub(crate) fn bind_attrib_location(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  index: u32,
  name: String,
) -> Result<(), OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.bind_attrib_location(program, index, &name);
  });
  Ok(())
}

pub(crate) fn link_program(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.link_program(program));
  Ok(())
}

pub(crate) fn use_program(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let key = match host::object_ref::<WebGLProgram>(
    scope,
    id,
    value,
    "Expected a WebGLProgram",
  )? {
    ObjectRef::Null => 0,
    ObjectRef::Key(key) => key,
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      return Ok(());
    }
  };
  let _ = host::with_engine(id, |engine| engine.use_program(key));
  Ok(())
}

pub(crate) fn delete_program(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_name::<WebGLProgram>(
    scope,
    id,
    value,
    KIND_PROGRAM,
    "Expected a WebGLProgram",
    Engine::delete_program,
  )
}

pub(crate) fn is_program(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLProgram>(scope, id, value, Engine::has_program)
}

pub(crate) fn program_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  pname: u32,
) -> Result<Js, OpError> {
  // KHR_parallel_shader_compile: nothing is pending on a lost context,
  // whose objects are no longer this context's.
  if pname == 0x91B1 && !program.is_null_or_undefined() && host::is_lost(id) {
    return Ok(js_bool(scope, true));
  }
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  let value =
    host::with_engine(id, |engine| engine.program_parameter(program, pname));
  Ok(match value {
    Some(Some(value)) if matches!(pname, 0x8B82 | 0x8B80 | 0x8B83 | 0x91B1) => {
      js_bool(scope, value != 0)
    }
    Some(Some(value)) => js_i32(scope, value),
    _ => Js::null(scope),
  })
}

pub(crate) fn program_info_log(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(String::new());
  };
  Ok(
    host::with_engine(id, |engine| {
      if !engine.has_program(program) {
        engine.set_error(INVALID_OPERATION);
        return String::new();
      }
      engine.program_log(program)
    })
    .unwrap_or_default(),
  )
}

pub(crate) fn attrib_location(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  name: String,
) -> Result<i32, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(-1);
  };
  Ok(
    host::with_engine(id, |engine| engine.attrib_location(program, &name))
      .unwrap_or(-1),
  )
}

pub(crate) fn uniform_location(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  name: String,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  let key =
    host::with_engine(id, |engine| engine.uniform_location(program, &name))
      .unwrap_or(0);
  if key == 0 {
    return Ok(Js::null(scope));
  }
  let object = unsafe {
    yuzuko_core::op::wrap_instance(scope, WebGLUniformLocation::new(id, key))
  };
  Ok(js_value(scope, object.into()))
}

pub(crate) fn active_info(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  index: u32,
  uniform: bool,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  let info: Option<Option<ActiveInfo>> =
    host::with_engine(id, |engine| engine.active_info(program, index, uniform));
  let Some(Some(info)) = info else {
    return Ok(Js::null(scope));
  };
  let object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      WebGLActiveInfo::new(info.name, info.size, info.type_),
    )
  };
  Ok(js_value(scope, object.into()))
}

pub(crate) fn attached_shaders(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  let shaders =
    host::with_engine(id, |engine| engine.attached_shaders(program));
  let Some(Some(shaders)) = shaders else {
    return Ok(Js::null(scope));
  };
  let array = v8::Array::new(scope, shaders.len() as i32);
  for (index, key) in shaders.iter().copied().enumerate() {
    let value = match host::cached(scope, id, KIND_SHADER, key) {
      Some(object) => v8::Local::<v8::Value>::from(object),
      None => v8::null(scope).into(),
    };
    yuzuko_core::define_element(scope, array.into(), index as u32, value);
  }
  Ok(js_value(scope, array.into()))
}

pub(crate) fn uniform_f(
  scope: &mut v8::PinScope,
  id: u64,
  location: v8::Local<v8::Value>,
  values: &[f32],
) -> Result<(), OpError> {
  let Some(key) = location_key(scope, id, location)? else {
    return Ok(());
  };
  let components = values.len() as u8;
  let _ =
    host::with_engine(id, |engine| engine.uniform_f(key, components, values));
  Ok(())
}

pub(crate) fn uniform_i(
  scope: &mut v8::PinScope,
  id: u64,
  location: v8::Local<v8::Value>,
  values: &[i32],
) -> Result<(), OpError> {
  let Some(key) = location_key(scope, id, location)? else {
    return Ok(());
  };
  let components = values.len() as u8;
  let _ =
    host::with_engine(id, |engine| engine.uniform_i(key, components, values));
  Ok(())
}

pub(crate) fn uniform_u(
  scope: &mut v8::PinScope,
  id: u64,
  location: v8::Local<v8::Value>,
  values: &[u32],
) -> Result<(), OpError> {
  let Some(key) = location_key(scope, id, location)? else {
    return Ok(());
  };
  let components = values.len() as u8;
  let _ =
    host::with_engine(id, |engine| engine.uniform_u(key, components, values));
  Ok(())
}

pub(crate) fn uniform_uv(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  components: u8,
) -> Result<(), OpError> {
  let values =
    read_u32_list(scope, args.get(1), "The uniform value is not a sequence")?;
  let Some(key) = location_key(scope, id, args.get(0))? else {
    return Ok(());
  };
  let Some(values) = uniform_source(scope, id, args, 1, values)? else {
    return Ok(());
  };
  if components == 0 || values.len() % components as usize != 0 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let _ =
    host::with_engine(id, |engine| engine.uniform_u(key, components, &values));
  Ok(())
}

pub(crate) fn uniform_iv(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  components: u8,
) -> Result<(), OpError> {
  let values = read_i32_sequence(scope, args.get(1))?;
  let Some(key) = location_key(scope, id, args.get(0))? else {
    return Ok(());
  };
  let Some(values) = uniform_source(scope, id, args, 1, values)? else {
    return Ok(());
  };
  if components == 0 || values.len() % components as usize != 0 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let _ =
    host::with_engine(id, |engine| engine.uniform_i(key, components, &values));
  Ok(())
}

pub(crate) fn uniform_fv(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  components: u8,
) -> Result<(), OpError> {
  let values = read_f32_sequence(scope, args.get(1))?;
  let Some(key) = location_key(scope, id, args.get(0))? else {
    return Ok(());
  };
  let Some(values) = uniform_source(scope, id, args, 1, values)? else {
    return Ok(());
  };
  if components == 0 || values.len() % components as usize != 0 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let _ =
    host::with_engine(id, |engine| engine.uniform_f(key, components, &values));
  Ok(())
}

pub(crate) fn uniform_matrix(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  columns: u8,
  rows: u8,
) -> Result<(), OpError> {
  let transpose = bool::from_v8(scope, args.get(1))?;
  let values = read_f32_sequence(scope, args.get(2))?;
  let Some(key) = location_key(scope, id, args.get(0))? else {
    return Ok(());
  };
  let Some(values) = uniform_source(scope, id, args, 2, values)? else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.uniform_matrix(key, columns, rows, transpose, &values);
  });
  Ok(())
}

/// WebGL 2 reads `srcOffset` and `srcLength` after the data. A length of
/// zero reads to the end. A range past the data records `INVALID_VALUE`
/// and returns `None`.
fn uniform_source<T>(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  data_index: i32,
  mut values: Vec<T>,
) -> Result<Option<Vec<T>>, OpError> {
  let webgl2 =
    host::with_engine(id, |engine| engine.version >= 2).unwrap_or(false);
  if !webgl2 {
    return Ok(Some(values));
  }
  let offset = optional_u32(scope, args, data_index + 1)?.unwrap_or(0) as usize;
  let length = optional_u32(scope, args, data_index + 2)?.unwrap_or(0) as usize;
  if offset > values.len() {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  }
  let length = if length == 0 {
    values.len() - offset
  } else {
    length
  };
  let Some(end) = offset
    .checked_add(length)
    .filter(|end| *end <= values.len())
  else {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  };
  values.truncate(end);
  values.drain(..offset);
  Ok(Some(values))
}

/// A `GLuint` argument, converted with `ToUint32`, or `None` when absent.
fn optional_u32(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> Result<Option<u32>, OpError> {
  if args.length() <= index || args.get(index).is_undefined() {
    return Ok(None);
  }
  let value = args.get(index);
  let number = value
    .to_uint32(scope)
    .ok_or_else(|| OpError::type_("Expected a GLuint"))?;
  Ok(Some(number.value()))
}

pub(crate) fn vertex_attrib_pointer(
  id: u64,
  index: u32,
  size: i32,
  type_: u32,
  normalized: bool,
  stride: i32,
  offset: i64,
) {
  let _ = host::with_engine(id, |engine| {
    engine
      .vertex_attrib_pointer(index, size, type_, normalized, stride, offset);
  });
}

pub(crate) fn vertex_attrib_i_pointer(
  id: u64,
  index: u32,
  size: i32,
  type_: u32,
  stride: i32,
  offset: i64,
) {
  let _ = host::with_engine(id, |engine| {
    engine.vertex_attrib_i_pointer(index, size, type_, stride, offset);
  });
}

pub(crate) fn get_vertex_attrib(
  scope: &mut v8::PinScope,
  id: u64,
  index: u32,
  pname: u32,
) -> Js {
  use crate::draw::AttribValue;
  let value =
    host::with_engine(id, |engine| engine.vertex_attrib(index, pname));
  match value {
    Some(Ok(AttribValue::Flag(flag))) => js_bool(scope, flag),
    Some(Ok(AttribValue::Number(number))) => js_i32(scope, number),
    Some(Ok(AttribValue::Buffer(key))) => {
      binding_object(scope, id, KIND_BUFFER, key)
    }
    Some(Ok(AttribValue::Current(current))) => match current.class {
      crate::draw::AttribClass::Float => {
        js_f32s(scope, &current.bits.map(f32::from_bits))
      }
      crate::draw::AttribClass::Int => {
        js_i32s(scope, &current.bits.map(|bits| bits as i32))
      }
      crate::draw::AttribClass::Uint => js_u32s(scope, &current.bits),
    },
    _ => Js::null(scope),
  }
}

pub(crate) fn get_vertex_attrib_offset(id: u64, index: u32, pname: u32) -> i32 {
  host::with_engine(id, |engine| engine.vertex_attrib_offset(index, pname))
    .unwrap_or(0)
}

pub(crate) fn vertex_attrib_4f(id: u64, index: u32, values: [f32; 4]) {
  if values.iter().any(|value| !value.is_finite()) {
    gl_error(id, INVALID_VALUE);
    return;
  }
  let _ =
    host::with_engine(id, |engine| engine.vertex_attrib_4f(index, values));
}

pub(crate) fn vertex_attrib_f(
  id: u64,
  index: u32,
  x: f64,
  y: f64,
  z: f64,
  w: f64,
) {
  vertex_attrib_4f(id, index, [x as f32, y as f32, z as f32, w as f32]);
}

pub(crate) fn vertex_attrib_fv(
  scope: &mut v8::PinScope,
  id: u64,
  index: u32,
  count: usize,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let values =
    read_numbered(scope, value, "The attribute value is not a sequence")?;
  if values.len() < count {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let mut padded = [0.0, 0.0, 0.0, 1.0];
  for (slot, component) in values.iter().copied().take(count).enumerate() {
    padded[slot] = component;
  }
  vertex_attrib_4f(id, index, padded);
  Ok(())
}

pub(crate) fn vertex_attrib_i4(
  id: u64,
  index: u32,
  bits: [u32; 4],
  signed: bool,
) {
  let _ = host::with_engine(id, |engine| {
    engine.vertex_attrib_i4(index, bits, signed)
  });
}

/// `vertexAttribI4iv` and `vertexAttribI4uiv`: a typed array or a sequence
/// of at least four integers.
pub(crate) fn vertex_attrib_iv(
  scope: &mut v8::PinScope,
  id: u64,
  index: u32,
  value: v8::Local<v8::Value>,
  signed: bool,
) -> Result<(), OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The attribute value is not a sequence"))?;
  let length = sequence_length(scope, object)?;
  if length < 4 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let mut bits = [0u32; 4];
  for (at, slot) in bits.iter_mut().enumerate() {
    let item = index_value(scope, object, at as u32)?;
    *slot = if signed {
      i32::from_v8(scope, item)? as u32
    } else {
      u32::from_v8(scope, item)?
    };
  }
  vertex_attrib_i4(id, index, bits, signed);
  Ok(())
}

pub(crate) fn depth_range(id: u64, near: f64, far: f64) {
  let _ = host::with_engine(id, |engine| {
    engine.depth_range(clampf(near), clampf(far))
  });
}

pub(crate) fn hint(id: u64, target: u32, mode: u32) {
  let _ = host::with_engine(id, |engine| engine.hint(target, mode));
}

pub(crate) fn polygon_offset(id: u64, factor: f64, units: f64) {
  let _ = host::with_engine(id, |engine| {
    engine.polygon_offset(factor as f32, units as f32)
  });
}

pub(crate) fn sample_coverage(id: u64, value: f64, invert: bool) {
  let _ = host::with_engine(id, |engine| {
    engine.sample_coverage(value as f32, invert)
  });
}

pub(crate) fn tex_parameterf(id: u64, target: u32, pname: u32, param: f64) {
  // `TEXTURE_MIN_LOD` and `TEXTURE_MAX_LOD` take a float.
  if pname == 0x813A || pname == 0x813B {
    let _ = host::with_engine(id, |engine| {
      engine.tex_parameter_lod(target, pname, param as f32)
    });
    return;
  }
  if pname == 0x84FE {
    let _ = host::with_engine(id, |engine| {
      if !engine.caps.anisotropic {
        engine.set_error(INVALID_ENUM);
        return;
      }
      engine.tex_parameter_anisotropy(target, param);
    });
    return;
  }
  if !param.is_finite() || param.fract() != 0.0 {
    gl_error(id, INVALID_ENUM);
    return;
  }
  if param < f64::from(i32::MIN) || param > f64::from(i32::MAX) {
    gl_error(id, INVALID_ENUM);
    return;
  }
  let _ = host::with_engine(id, |engine| {
    engine.tex_parameteri(target, pname, param as i32)
  });
}

pub(crate) fn enable_vertex_attrib(id: u64, index: u32) {
  let _ = host::with_engine(id, |engine| engine.enable_vertex_attrib(index));
}

pub(crate) fn disable_vertex_attrib(id: u64, index: u32) {
  let _ = host::with_engine(id, |engine| engine.disable_vertex_attrib(index));
}

pub(crate) fn draw_arrays(id: u64, mode: u32, first: i32, count: i32) {
  let _ =
    host::with_engine(id, |engine| engine.draw_arrays(mode, first, count));
}

pub(crate) fn draw_elements(
  id: u64,
  mode: u32,
  count: i32,
  type_: u32,
  offset: i64,
) {
  let _ = host::with_engine(id, |engine| {
    engine.draw_elements(mode, count, type_, offset);
  });
}

pub(crate) fn draw_range_elements(
  id: u64,
  mode: u32,
  start: u32,
  end: u32,
  count: i32,
  type_: u32,
  offset: i64,
) {
  let _ = host::with_engine(id, |engine| {
    engine.draw_range_elements(mode, start, end, count, type_, offset);
  });
}

pub(crate) fn draw_arrays_instanced(
  id: u64,
  mode: u32,
  first: i32,
  count: i32,
  instances: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.draw_arrays_instanced(mode, first, count, instances);
  });
}

pub(crate) fn draw_elements_instanced(
  id: u64,
  mode: u32,
  count: i32,
  type_: u32,
  offset: i64,
  instances: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.draw_elements_instanced(mode, count, type_, offset, instances);
  });
}

pub(crate) fn vertex_attrib_divisor(id: u64, index: u32, divisor: u32) {
  let _ = host::with_engine(id, |engine| {
    engine.vertex_attrib_divisor(index, divisor);
  });
}

pub(crate) fn create_texture(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_TEXTURE,
    |engine| engine.create_texture(),
    |key| WebGLTexture::new(id, key),
  )
}

pub(crate) fn bind_texture(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLTexture>(
    scope,
    id,
    value,
    "Expected a WebGLTexture",
    |engine, key| {
      engine.bind_texture(target, key);
    },
  )
}

pub(crate) fn delete_texture(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_retained::<WebGLTexture>(
    scope,
    id,
    value,
    "Expected a WebGLTexture",
    Engine::delete_texture,
  )
}

pub(crate) fn is_texture(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLTexture>(scope, id, value, Engine::has_texture)
}

pub(crate) fn active_texture(id: u64, texture: u32) {
  let _ = host::with_engine(id, |engine| engine.active_texture(texture));
}

pub(crate) fn tex_parameteri(id: u64, target: u32, pname: u32, param: i32) {
  let _ =
    host::with_engine(id, |engine| engine.tex_parameteri(target, pname, param));
}

pub(crate) fn pixel_storei(id: u64, pname: u32, param: i32) {
  let _ = host::with_engine(id, |engine| engine.pixel_storei(pname, param));
}

pub(crate) fn tex_image_2d(
  scope: &mut v8::PinScope,
  id: u64,
  _webgl2: bool,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 8 {
    if args.length() != 6 {
      return Err(wrong_arity("texImage2D"));
    }
    return tex_image_2d_canvas(scope, id, args);
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let internal = u32::from_v8(scope, args.get(2))?;
  let width = i32::from_v8(scope, args.get(3))?;
  let height = i32::from_v8(scope, args.get(4))?;
  let border = i32::from_v8(scope, args.get(5))?;
  let format = u32::from_v8(scope, args.get(6))?;
  let type_ = u32::from_v8(scope, args.get(7))?;
  let pixels = if args.length() >= 9 {
    args.get(8)
  } else {
    v8::null(scope).into()
  };
  if border != 0 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  if let Some(texels) = source_texels(scope, pixels)? {
    upload_canvas(
      id,
      CanvasUpload {
        sub: false,
        target,
        level,
        offset: [0, 0],
        size: [width, height],
        depth: None,
        encoding: TexEncoding {
          internal,
          format,
          type_,
        },
        texels,
      },
    );
    return Ok(());
  }
  let view = pixel_view(pixels);
  let bytes = pixels_bytes(scope, pixels)?;
  let _ = host::with_engine(id, |engine| {
    engine.with_pixel_view(view, |engine| {
      engine.tex_image_2d_encoded(
        target,
        level,
        [width, height],
        TexEncoding {
          internal,
          format,
          type_,
        },
        &bytes,
      );
    });
  });
  Ok(())
}

fn tex_image_2d_canvas(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let internal = u32::from_v8(scope, args.get(2))?;
  let format = u32::from_v8(scope, args.get(3))?;
  let type_ = u32::from_v8(scope, args.get(4))?;
  let source = args.get(5);
  if source.is_null_or_undefined() {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let Some(texels) = source_texels(scope, source)? else {
    return Err(foreign_source("texImage2D"));
  };
  let Some(size) = canvas_size(texels.width, texels.height) else {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  };
  upload_canvas(
    id,
    CanvasUpload {
      sub: false,
      target,
      level,
      offset: [0, 0],
      size,
      depth: None,
      encoding: TexEncoding {
        internal,
        format,
        type_,
      },
      texels,
    },
  );
  Ok(())
}

pub(crate) fn tex_sub_image_2d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 9 {
    if args.length() != 7 {
      return Err(wrong_arity("texSubImage2D"));
    }
    return tex_sub_image_2d_canvas(scope, id, args);
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let x = i32::from_v8(scope, args.get(2))?;
  let y = i32::from_v8(scope, args.get(3))?;
  let width = i32::from_v8(scope, args.get(4))?;
  let height = i32::from_v8(scope, args.get(5))?;
  let format = u32::from_v8(scope, args.get(6))?;
  let type_ = u32::from_v8(scope, args.get(7))?;
  let pixels = args.get(8);
  if pixels.is_null_or_undefined() {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  if let Some(texels) = source_texels(scope, pixels)? {
    upload_canvas(
      id,
      CanvasUpload {
        sub: true,
        target,
        level,
        offset: [x, y],
        size: [width, height],
        depth: None,
        encoding: TexEncoding {
          internal: format,
          format,
          type_,
        },
        texels,
      },
    );
    return Ok(());
  }
  let view = pixel_view(pixels);
  let bytes = host::copy_source(scope, pixels)?;
  let _ = host::with_engine(id, |engine| {
    engine.with_pixel_view(view, |engine| {
      engine.tex_sub_image_2d_encoded(
        target,
        level,
        [x, y],
        [width, height],
        TexEncoding {
          internal: format,
          format,
          type_,
        },
        &bytes,
      );
    });
  });
  Ok(())
}

fn tex_sub_image_2d_canvas(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let x = i32::from_v8(scope, args.get(2))?;
  let y = i32::from_v8(scope, args.get(3))?;
  let format = u32::from_v8(scope, args.get(4))?;
  let type_ = u32::from_v8(scope, args.get(5))?;
  let source = args.get(6);
  if source.is_null_or_undefined() {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let Some(texels) = source_texels(scope, source)? else {
    return Err(foreign_source("texSubImage2D"));
  };
  let Some(size) = canvas_size(texels.width, texels.height) else {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  };
  upload_canvas(
    id,
    CanvasUpload {
      sub: true,
      target,
      level,
      offset: [x, y],
      size,
      depth: None,
      encoding: TexEncoding {
        internal: format,
        format,
        type_,
      },
      texels,
    },
  );
  Ok(())
}

pub(crate) fn tex_image_3d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 10 {
    return Err(wrong_arity("texImage3D"));
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let internal = u32::from_v8(scope, args.get(2))?;
  let width = i32::from_v8(scope, args.get(3))?;
  let height = i32::from_v8(scope, args.get(4))?;
  let depth = i32::from_v8(scope, args.get(5))?;
  let border = i32::from_v8(scope, args.get(6))?;
  let format = u32::from_v8(scope, args.get(7))?;
  let type_ = u32::from_v8(scope, args.get(8))?;
  if border != 0 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let pixels = args.get(9);
  if args.length() == 10
    && let Some(texels) = source_texels(scope, pixels)?
  {
    upload_canvas(
      id,
      CanvasUpload {
        sub: false,
        target,
        level,
        offset: [0, 0],
        size: [width, height],
        depth: Some((0, depth)),
        encoding: TexEncoding {
          internal,
          format,
          type_,
        },
        texels,
      },
    );
    return Ok(());
  }
  let view = pixel_view(pixels);
  let bytes = pixels_bytes(scope, pixels)?;
  let _ = host::with_engine(id, |engine| {
    engine.with_pixel_view(view, |engine| {
      engine.tex_image_3d_encoded(
        target,
        level,
        [width, height, depth],
        TexEncoding {
          internal,
          format,
          type_,
        },
        &bytes,
      );
    });
  });
  Ok(())
}

pub(crate) fn tex_sub_image_3d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 11 {
    return Err(wrong_arity("texSubImage3D"));
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let x = i32::from_v8(scope, args.get(2))?;
  let y = i32::from_v8(scope, args.get(3))?;
  let z = i32::from_v8(scope, args.get(4))?;
  let width = i32::from_v8(scope, args.get(5))?;
  let height = i32::from_v8(scope, args.get(6))?;
  let depth = i32::from_v8(scope, args.get(7))?;
  let format = u32::from_v8(scope, args.get(8))?;
  let type_ = u32::from_v8(scope, args.get(9))?;
  let pixels = args.get(10);
  if pixels.is_null_or_undefined() {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  if args.length() == 11
    && let Some(texels) = source_texels(scope, pixels)?
  {
    upload_canvas(
      id,
      CanvasUpload {
        sub: true,
        target,
        level,
        offset: [x, y],
        size: [width, height],
        depth: Some((z, depth)),
        encoding: TexEncoding {
          internal: format,
          format,
          type_,
        },
        texels,
      },
    );
    return Ok(());
  }
  let view = pixel_view(pixels);
  let bytes = host::copy_source(scope, pixels)?;
  let _ = host::with_engine(id, |engine| {
    engine.with_pixel_view(view, |engine| {
      engine.tex_sub_image_3d_encoded(
        target,
        level,
        [x, y, z],
        [width, height, depth],
        TexEncoding {
          internal: format,
          format,
          type_,
        },
        &bytes,
      );
    });
  });
  Ok(())
}

pub(crate) fn tex_storage_2d(
  id: u64,
  target: u32,
  levels: i32,
  internalformat: u32,
  width: i32,
  height: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.tex_storage_2d(target, levels, internalformat, [width, height]);
  });
}

pub(crate) fn tex_storage_3d(
  id: u64,
  target: u32,
  levels: i32,
  internalformat: u32,
  width: i32,
  height: i32,
  depth: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.tex_storage_3d(
      target,
      levels,
      internalformat,
      [width, height, depth],
    );
  });
}

pub(crate) fn generate_mipmap(id: u64, target: u32) {
  let _ = host::with_engine(id, |engine| engine.generate_mipmap(target));
}

pub(crate) fn compressed_tex_image_2d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 7 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let internal = u32::from_v8(scope, args.get(2))?;
  let width = i32::from_v8(scope, args.get(3))?;
  let height = i32::from_v8(scope, args.get(4))?;
  let border = i32::from_v8(scope, args.get(5))?;
  let Some(bytes) = compressed_bytes(scope, id, args.get(6), 7, args)? else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.compressed_tex_image_2d(
      target,
      level,
      internal,
      CompressedGeom {
        offset: [0, 0],
        size: [width, height],
        depth: 1,
        z: 0,
        border,
        sub: false,
      },
      &bytes,
    );
  });
  Ok(())
}

pub(crate) fn compressed_tex_sub_image_2d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 8 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let x = i32::from_v8(scope, args.get(2))?;
  let y = i32::from_v8(scope, args.get(3))?;
  let width = i32::from_v8(scope, args.get(4))?;
  let height = i32::from_v8(scope, args.get(5))?;
  let internal = u32::from_v8(scope, args.get(6))?;
  let Some(bytes) = compressed_bytes(scope, id, args.get(7), 8, args)? else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.compressed_tex_image_2d(
      target,
      level,
      internal,
      CompressedGeom {
        offset: [x, y],
        size: [width, height],
        depth: 1,
        z: 0,
        border: 0,
        sub: true,
      },
      &bytes,
    );
  });
  Ok(())
}

/// `None` when a GL error was already recorded. A numeric data argument is a
/// pixel-unpack-buffer overload, which this runtime does not store.
fn compressed_bytes(
  scope: &mut v8::PinScope,
  id: u64,
  data: v8::Local<v8::Value>,
  offset_index: i32,
  args: &v8::FunctionCallbackArguments,
) -> Result<Option<Vec<u8>>, OpError> {
  if data.is_number() {
    gl_error(id, INVALID_OPERATION);
    return Ok(None);
  }
  let bytes = if data.is_null_or_undefined() {
    Vec::new()
  } else {
    host::copy_source(scope, data)?
  };
  let src_offset = optional_i32(scope, args, offset_index)?;
  let src_length = optional_i32(scope, args, offset_index + 1)?;
  if src_offset.is_some_and(|value| value < 0)
    || src_length.is_some_and(|value| value < 0)
  {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  }
  let element = element_size(data);
  let start = src_offset.unwrap_or(0) as usize * element;
  if start > bytes.len() {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  }
  let end = match src_length {
    Some(length) => {
      let end = start + length as usize * element;
      if end > bytes.len() {
        gl_error(id, INVALID_VALUE);
        return Ok(None);
      }
      end
    }
    None => bytes.len(),
  };
  Ok(Some(bytes[start..end].to_vec()))
}

fn optional_i32(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> Result<Option<i32>, OpError> {
  if args.length() <= index || args.get(index).is_undefined() {
    return Ok(None);
  }
  Ok(Some(i32::from_v8(scope, args.get(index))?))
}

fn element_size(value: v8::Local<v8::Value>) -> usize {
  if v8::Local::<v8::Uint16Array>::try_from(value).is_ok()
    || v8::Local::<v8::Int16Array>::try_from(value).is_ok()
  {
    return 2;
  }
  if v8::Local::<v8::Uint32Array>::try_from(value).is_ok()
    || v8::Local::<v8::Int32Array>::try_from(value).is_ok()
    || v8::Local::<v8::Float32Array>::try_from(value).is_ok()
  {
    return 4;
  }
  if v8::Local::<v8::Float64Array>::try_from(value).is_ok()
    || v8::Local::<v8::BigInt64Array>::try_from(value).is_ok()
    || v8::Local::<v8::BigUint64Array>::try_from(value).is_ok()
  {
    return 8;
  }
  1
}

pub(crate) fn blend_func(id: u64, src: u32, dst: u32) {
  let _ = host::with_engine(id, |engine| engine.blend_func(src, dst));
}

pub(crate) fn blend_func_separate(
  id: u64,
  src_rgb: u32,
  dst_rgb: u32,
  src_a: u32,
  dst_a: u32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.blend_func_separate(src_rgb, dst_rgb, src_a, dst_a);
  });
}

pub(crate) fn blend_equation(id: u64, equation: u32) {
  let _ = host::with_engine(id, |engine| engine.blend_equation(equation));
}

pub(crate) fn blend_equation_separate(id: u64, rgb: u32, alpha: u32) {
  let _ =
    host::with_engine(id, |engine| engine.blend_equation_separate(rgb, alpha));
}

pub(crate) fn blend_color(
  id: u64,
  red: f64,
  green: f64,
  blue: f64,
  alpha: f64,
) {
  let _ = host::with_engine(id, |engine| {
    engine.blend_color(clampf(red), clampf(green), clampf(blue), clampf(alpha));
  });
}

pub(crate) fn depth_func(id: u64, func: u32) {
  let _ = host::with_engine(id, |engine| engine.depth_func(func));
}

pub(crate) fn depth_mask(id: u64, write: bool) {
  let _ = host::with_engine(id, |engine| engine.depth_mask(write));
}

pub(crate) fn stencil_func(id: u64, func: u32, reference: i32, mask: u32) {
  let _ = host::with_engine(id, |engine| {
    engine.stencil_func(func, reference, mask);
  });
}

pub(crate) fn stencil_func_separate(
  id: u64,
  face: u32,
  func: u32,
  reference: i32,
  mask: u32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.stencil_func_separate(face, func, reference, mask);
  });
}

pub(crate) fn stencil_mask(id: u64, mask: u32) {
  let _ = host::with_engine(id, |engine| engine.stencil_mask(mask));
}

pub(crate) fn stencil_mask_separate(id: u64, face: u32, mask: u32) {
  let _ =
    host::with_engine(id, |engine| engine.stencil_mask_separate(face, mask));
}

pub(crate) fn stencil_op(id: u64, fail: u32, zfail: u32, zpass: u32) {
  let _ = host::with_engine(id, |engine| engine.stencil_op(fail, zfail, zpass));
}

pub(crate) fn stencil_op_separate(
  id: u64,
  face: u32,
  fail: u32,
  zfail: u32,
  zpass: u32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.stencil_op_separate(face, fail, zfail, zpass);
  });
}

pub(crate) fn copy_tex_image_2d(
  id: u64,
  target: u32,
  level: i32,
  internal: u32,
  origin: [i32; 2],
  size: [i32; 2],
  border: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.copy_tex_image_2d(target, level, internal, origin, size, border);
  });
}

pub(crate) fn copy_tex_sub_image_2d(
  id: u64,
  target: u32,
  level: i32,
  offset: [i32; 2],
  origin: [i32; 2],
  size: [i32; 2],
) {
  let _ = host::with_engine(id, |engine| {
    engine.copy_tex_sub_image_2d(target, level, offset, origin, size);
  });
}

pub(crate) fn copy_tex_sub_image_3d(
  id: u64,
  target: u32,
  level: i32,
  offset: [i32; 3],
  origin: [i32; 2],
  size: [i32; 2],
) {
  let _ = host::with_engine(id, |engine| {
    engine.copy_tex_sub_image_3d(target, level, offset, origin, size);
  });
}

pub(crate) fn drawing_buffer_tone_mapping(
  scope: &mut v8::PinScope,
  id: u64,
  value: Option<v8::Local<v8::Value>>,
) -> Result<Js, OpError> {
  if let Some(value) = value {
    let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
      return Err(OpError::type_(
        "The provided value is not of type 'WebGLToneMapping'",
      ));
    };
    let extended = match yuzuko_core::dictionary_member(scope, object, "mode")?
    {
      None => false,
      Some(mode) => match mode.to_rust_string_lossy(scope).as_str() {
        "standard" => false,
        "extended" => true,
        _ => {
          return Err(OpError::type_(
            "The provided value is not a valid enum value of type WebGLToneMappingMode",
          ));
        }
      },
    };
    let _ = host::with_engine(id, |engine| {
      engine.tone_mapping_extended = extended;
    });
  }
  let extended = host::with_engine(id, |engine| engine.tone_mapping_extended)
    .unwrap_or(false);
  let mode = if extended { "extended" } else { "standard" };
  let object = v8::Object::new(scope);
  data_str(scope, object, "mode", mode);
  Ok(js_value(scope, object.into()))
}

pub(crate) fn drawing_buffer_color_space(id: u64) -> String {
  host::with_engine(id, |engine| {
    engine.drawing_buffer_color_space.as_str().to_string()
  })
  .unwrap_or_else(|| "srgb".to_string())
}

pub(crate) fn set_drawing_buffer_color_space(
  id: u64,
  value: &str,
) -> Result<(), OpError> {
  let space = ColorSpace::parse(value)?;
  let _ = host::with_engine(id, |engine| {
    engine.set_drawing_buffer_color_space(space);
  });
  Ok(())
}

pub(crate) fn unpack_color_space(id: u64) -> String {
  host::with_engine(id, |engine| engine.unpack_color_space.as_str().to_string())
    .unwrap_or_else(|| "srgb".to_string())
}

pub(crate) fn set_unpack_color_space(
  id: u64,
  value: &str,
) -> Result<(), OpError> {
  let space = ColorSpace::parse(value)?;
  let _ = host::with_engine(id, |engine| engine.set_unpack_color_space(space));
  Ok(())
}

pub(crate) fn cull_face(id: u64, mode: u32) {
  let _ = host::with_engine(id, |engine| engine.cull_face(mode));
}

pub(crate) fn front_face(id: u64, mode: u32) {
  let _ = host::with_engine(id, |engine| engine.front_face(mode));
}

pub(crate) fn line_width(id: u64, width: f64) {
  let _ = host::with_engine(id, |engine| engine.line_width(width as f32));
}

pub(crate) fn create_framebuffer(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_FRAMEBUFFER,
    |engine| engine.create_framebuffer(),
    |key| WebGLFramebuffer::new(id, key),
  )
}

pub(crate) fn bind_framebuffer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLFramebuffer>(
    scope,
    id,
    value,
    "Expected a WebGLFramebuffer",
    |engine, key| engine.bind_framebuffer(target, key),
  )
}

pub(crate) fn delete_framebuffer(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_name::<WebGLFramebuffer>(
    scope,
    id,
    value,
    KIND_FRAMEBUFFER,
    "Expected a WebGLFramebuffer",
    Engine::delete_framebuffer,
  )
}

pub(crate) fn is_framebuffer(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLFramebuffer>(scope, id, value, Engine::has_framebuffer)
}

pub(crate) fn framebuffer_texture_2d(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  attachment: u32,
  textarget: u32,
  texture: v8::Local<v8::Value>,
  level: i32,
) -> Result<(), OpError> {
  let key = match host::object_ref::<WebGLTexture>(
    scope,
    id,
    texture,
    "Expected a WebGLTexture",
  )? {
    ObjectRef::Null => 0,
    ObjectRef::Key(key) => key,
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      return Ok(());
    }
  };
  let _ = host::with_engine(id, |engine| {
    engine.framebuffer_texture_2d(target, attachment, textarget, key, level);
  });
  Ok(())
}

pub(crate) fn framebuffer_texture_layer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  attachment: u32,
  texture: v8::Local<v8::Value>,
  level: i32,
  layer: i32,
) -> Result<(), OpError> {
  let key = match host::object_ref::<WebGLTexture>(
    scope,
    id,
    texture,
    "Expected a WebGLTexture",
  )? {
    ObjectRef::Null => 0,
    ObjectRef::Key(key) => key,
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      return Ok(());
    }
  };
  let _ = host::with_engine(id, |engine| {
    engine.framebuffer_texture_layer(target, attachment, key, level, layer);
  });
  Ok(())
}

pub(crate) fn invalidate_framebuffer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  attachments: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let attachments = read_u32_sequence(scope, attachments)?;
  let _ = host::with_engine(id, |engine| {
    engine.invalidate_framebuffer(target, &attachments);
  });
  Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn invalidate_sub_framebuffer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  attachments: v8::Local<v8::Value>,
  x: i32,
  y: i32,
  width: i32,
  height: i32,
) -> Result<(), OpError> {
  let attachments = read_u32_sequence(scope, attachments)?;
  let _ = host::with_engine(id, |engine| {
    engine.invalidate_sub_framebuffer(
      target,
      &attachments,
      x,
      y,
      width,
      height,
    );
  });
  Ok(())
}

pub(crate) fn internalformat_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  internalformat: u32,
  pname: u32,
) -> Js {
  match host::with_engine(id, |engine| {
    engine.internalformat_samples(target, internalformat, pname)
  }) {
    Some(Ok(counts)) => js_i32s(scope, &counts),
    _ => Js::null(scope),
  }
}

pub(crate) fn copy_buffer_sub_data(
  id: u64,
  read_target: u32,
  write_target: u32,
  read_offset: f64,
  write_offset: f64,
  size: f64,
) -> Result<(), OpError> {
  let read_offset = gl_size(read_offset)?;
  let write_offset = gl_size(write_offset)?;
  let size = gl_size(size)?;
  let _ = host::with_engine(id, |engine| {
    engine.copy_buffer_sub_data(
      read_target,
      write_target,
      read_offset,
      write_offset,
      size,
    );
  });
  Ok(())
}

pub(crate) fn get_buffer_sub_data(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  src_byte_offset: f64,
  dst: v8::Local<v8::Value>,
  dst_offset: Option<f64>,
  length: Option<u32>,
) -> Result<(), OpError> {
  let src_byte_offset = gl_size(src_byte_offset)?;
  let view = v8::Local::<v8::ArrayBufferView>::try_from(dst)
    .map_err(|_| OpError::type_("Expected an ArrayBufferView"))?;
  if view
    .buffer(scope)
    .is_none_or(|buffer| buffer.was_detached())
  {
    return Err(OpError::type_("The buffer is detached"));
  }
  let (elements, element_size) = view_elements(dst, &view);
  let dst_offset = unsigned_offset(dst_offset)?;
  if dst_offset > elements {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let copy_len = match length {
    Some(0) | None => elements - dst_offset,
    Some(length) => length as usize,
  };
  if dst_offset.saturating_add(copy_len) > elements {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let byte_len = copy_len.saturating_mul(element_size);
  let copied = host::with_engine(id, |engine| {
    engine.read_buffer_bytes(target, src_byte_offset, byte_len)
  });
  let Some(Some(bytes)) = copied else {
    return Ok(());
  };
  host::write_bytes_at(scope, view, dst_offset * element_size, &bytes)
}

/// `RGBA8` resizes the canvas. Any other sized format is `INVALID_ENUM`.
/// `alpha: false` is `INVALID_OPERATION`. A lost context does nothing.
pub(crate) fn drawing_buffer_storage(
  scope: &mut v8::PinScope,
  id: u64,
  canvas: &v8::TracedReference<v8::Object>,
  format: u32,
  width: u32,
  height: u32,
) {
  const RGBA8: u32 = 0x8058;
  if !host::alive(id) {
    return;
  }
  if host::context_attrs(id).is_some_and(|attrs| !attrs.alpha) {
    gl_error(id, INVALID_OPERATION);
    return;
  }
  if format != RGBA8 {
    gl_error(id, INVALID_ENUM);
    return;
  }
  if width > 4096 || height > 4096 {
    gl_error(id, INVALID_VALUE);
    return;
  }
  let Some(canvas) = yuzuko_core::op::traced_local(scope, canvas) else {
    return;
  };
  yuzuko_window::reset_canvas_bitmap(
    scope,
    canvas,
    f64::from(width),
    f64::from(height),
  );
}

fn gl_size(value: f64) -> Result<i64, OpError> {
  if !value.is_finite()
    || value.fract() != 0.0
    || value < i64::MIN as f64
    || value > i64::MAX as f64
  {
    return Err(OpError::type_("The offset is out of range"));
  }
  Ok(value as i64)
}

fn unsigned_offset(value: Option<f64>) -> Result<usize, OpError> {
  let Some(value) = value else {
    return Ok(0);
  };
  if !value.is_finite()
    || value < 0.0
    || value.fract() != 0.0
    || value > u32::MAX as f64
  {
    return Err(OpError::type_("The offset is out of range"));
  }
  Ok(value as usize)
}

/// Element count and byte size. A `DataView` counts bytes.
fn view_elements(
  value: v8::Local<v8::Value>,
  view: &v8::Local<v8::ArrayBufferView>,
) -> (usize, usize) {
  if v8::Local::<v8::DataView>::try_from(value).is_ok() {
    return (view.byte_length(), 1);
  }
  let Ok(typed) = v8::Local::<v8::TypedArray>::try_from(value) else {
    return (view.byte_length(), 1);
  };
  let length = typed.length();
  let size = if length == 0 {
    typed_element_size(value)
  } else {
    view.byte_length() / length.max(1)
  };
  (length, size.max(1))
}

fn typed_element_size(value: v8::Local<v8::Value>) -> usize {
  if v8::Local::<v8::Int16Array>::try_from(value).is_ok()
    || v8::Local::<v8::Uint16Array>::try_from(value).is_ok()
  {
    2
  } else if v8::Local::<v8::Int32Array>::try_from(value).is_ok()
    || v8::Local::<v8::Uint32Array>::try_from(value).is_ok()
    || v8::Local::<v8::Float32Array>::try_from(value).is_ok()
  {
    4
  } else if v8::Local::<v8::Float64Array>::try_from(value).is_ok()
    || v8::Local::<v8::BigInt64Array>::try_from(value).is_ok()
    || v8::Local::<v8::BigUint64Array>::try_from(value).is_ok()
  {
    8
  } else {
    1
  }
}

pub(crate) fn framebuffer_renderbuffer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  attachment: u32,
  renderbuffertarget: u32,
  renderbuffer: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let key = match host::object_ref::<WebGLRenderbuffer>(
    scope,
    id,
    renderbuffer,
    "Expected a WebGLRenderbuffer",
  )? {
    ObjectRef::Null => 0,
    ObjectRef::Key(key) => key,
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      return Ok(());
    }
  };
  let _ = host::with_engine(id, |engine| {
    engine.framebuffer_renderbuffer(
      target,
      attachment,
      renderbuffertarget,
      key,
    );
  });
  Ok(())
}

pub(crate) fn check_framebuffer_status(id: u64, target: u32) -> u32 {
  host::with_engine(id, |engine| engine.check_framebuffer_status(target))
    .unwrap_or(0)
}

pub(crate) fn create_renderbuffer(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_RENDERBUFFER,
    |engine| engine.create_renderbuffer(),
    |key| WebGLRenderbuffer::new(id, key),
  )
}

pub(crate) fn bind_renderbuffer(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLRenderbuffer>(
    scope,
    id,
    value,
    "Expected a WebGLRenderbuffer",
    |engine, key| engine.bind_renderbuffer(target, key),
  )
}

pub(crate) fn delete_renderbuffer(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_retained::<WebGLRenderbuffer>(
    scope,
    id,
    value,
    "Expected a WebGLRenderbuffer",
    Engine::delete_renderbuffer,
  )
}

pub(crate) fn is_renderbuffer(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLRenderbuffer>(scope, id, value, Engine::has_renderbuffer)
}

pub(crate) fn renderbuffer_storage(
  id: u64,
  target: u32,
  format: u32,
  width: i32,
  height: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.renderbuffer_storage(target, format, width, height);
  });
}

pub(crate) fn renderbuffer_storage_multisample(
  id: u64,
  target: u32,
  samples: i32,
  format: u32,
  width: i32,
  height: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine
      .renderbuffer_storage_multisample(target, samples, format, width, height);
  });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn blit_framebuffer(
  id: u64,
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
  let _ = host::with_engine(id, |engine| {
    engine.blit_framebuffer(
      src_x0, src_y0, src_x1, src_y1, dst_x0, dst_y0, dst_x1, dst_y1, mask,
      filter,
    );
  });
}

pub(crate) fn read_pixels(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let x = i32::from_v8(scope, args.get(0))?;
  let y = i32::from_v8(scope, args.get(1))?;
  let width = i32::from_v8(scope, args.get(2))?;
  let height = i32::from_v8(scope, args.get(3))?;
  let format = u32::from_v8(scope, args.get(4))?;
  let type_ = u32::from_v8(scope, args.get(5))?;
  let pixels = args.get(6);
  let pack_bound = host::with_engine(id, |engine| {
    (engine.version >= 2).then(|| engine.pixel_pack_binding() != 0)
  })
  .flatten();
  // WebGL 2 reads into the bound pixel pack buffer at a byte offset.
  if pack_bound.is_some() && pixels.is_number() {
    let offset = gl_size(f64::from_v8(scope, pixels)?)?;
    let _ = host::with_engine(id, |engine| {
      engine.read_pixels_to_buffer(x, y, width, height, format, type_, offset);
    });
    return Ok(());
  }
  if pack_bound == Some(true) {
    gl_error(id, INVALID_OPERATION);
    return Ok(());
  }
  if pixels.is_null_or_undefined() {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(pixels) else {
    return Err(OpError::type_("readPixels expected a Uint8Array"));
  };
  let known = host::with_engine(id, |engine| engine.read_enums(format, type_));
  if known != Some(true) {
    return Ok(());
  }
  // WebGL 2 §3.7.10: the view type follows `type`.
  const INT: u32 = 0x1404;
  const UNSIGNED_INT: u32 = 0x1405;
  let matches = match type_ {
    INT => v8::Local::<v8::Int32Array>::try_from(pixels).is_ok(),
    UNSIGNED_INT => v8::Local::<v8::Uint32Array>::try_from(pixels).is_ok(),
    _ => {
      v8::Local::<v8::Uint8Array>::try_from(pixels).is_ok()
        || v8::Local::<v8::Uint8ClampedArray>::try_from(pixels).is_ok()
    }
  };
  if !matches {
    gl_error(id, INVALID_OPERATION);
    return Ok(());
  }
  // WebGL 2 has a `dstOffset`, in elements of the view.
  let dst_offset = if pack_bound.is_some() && !args.get(7).is_undefined() {
    unsigned_offset(Some(f64::from_v8(scope, args.get(7))?))?
  } else {
    0
  };
  let (elements, element_size) = view_elements(pixels, &view);
  if dst_offset > elements {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let offset = dst_offset * element_size;
  let limit = view.byte_length().saturating_sub(offset);
  let copied = host::with_engine(id, |engine| {
    engine.read_window(x, y, width, height, format, type_, Some(limit))
  });
  let Some(Ok(window)) = copied else {
    return Ok(());
  };
  if width <= 0 || height <= 0 {
    return Ok(());
  }
  // A texel outside the framebuffer is not written. The view still has to
  // be large enough for the whole rectangle.
  let inside = [
    window.inside_x,
    window.inside_y,
    window.inside_width,
    window.inside_height,
  ];
  for (at, from) in window.layout.rows(inside, window.pixel_bytes as usize) {
    host::write_bytes_at(scope, view, offset + at, &window.pixels[from])?;
  }
  Ok(())
}

pub(crate) fn create_vertex_array(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_VERTEX_ARRAY,
    |engine| engine.create_vertex_array(),
    |key| WebGLVertexArrayObject::new(id, key),
  )
}

pub(crate) fn create_vertex_array_oes(scope: &mut v8::PinScope, id: u64) -> Js {
  let webgl2 =
    host::with_engine(id, |engine| engine.version >= 2).unwrap_or(false);
  if webgl2 {
    return create_vertex_array(scope, id);
  }
  publish(
    scope,
    id,
    KIND_VERTEX_ARRAY,
    |engine| engine.create_vertex_array(),
    |key| WebGLVertexArrayObjectOES::new(id, key),
  )
}

pub(crate) fn delete_vertex_array_oes(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if value.is_null_or_undefined() {
    return Ok(());
  }
  let Some(key) = vao_key(scope, id, value)? else {
    return Ok(());
  };
  let removed = host::with_engine(id, |engine| engine.delete_vertex_array(key))
    .unwrap_or_default();
  host::forget(id, KIND_VERTEX_ARRAY, key);
  forget_buffers(id, removed);
  Ok(())
}

pub(crate) fn is_vertex_array_oes(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_vertex_array(scope, id, value)
    || is_name::<WebGLVertexArrayObjectOES>(
      scope,
      id,
      value,
      Engine::has_vertex_array,
    )
}

pub(crate) fn bind_vertex_array_oes(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if value.is_null_or_undefined() {
    let _ = host::with_engine(id, |engine| engine.bind_vertex_array(0));
    return Ok(());
  }
  let Some(key) = vao_key(scope, id, value)? else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.bind_vertex_array(key));
  Ok(())
}

fn vao_key(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<Option<u64>, OpError> {
  match host::object_ref::<WebGLVertexArrayObject>(
    scope,
    id,
    value,
    "Expected a WebGLVertexArrayObject",
  ) {
    Ok(ObjectRef::Key(key)) => return Ok(Some(key)),
    Ok(ObjectRef::Null) => return Ok(None),
    Ok(ObjectRef::Foreign) => {
      gl_error(id, INVALID_OPERATION);
      return Ok(None);
    }
    Err(_) => {}
  }
  match host::object_ref::<WebGLVertexArrayObjectOES>(
    scope,
    id,
    value,
    "Expected a WebGLVertexArrayObject",
  )? {
    ObjectRef::Key(key) => Ok(Some(key)),
    ObjectRef::Null => Ok(None),
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(None)
    }
  }
}

pub(crate) fn bind_vertex_array(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLVertexArrayObject>(
    scope,
    id,
    value,
    "Expected a WebGLVertexArrayObject",
    |engine, key| engine.bind_vertex_array(key),
  )
}

pub(crate) fn delete_vertex_array(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if value.is_null_or_undefined() {
    return Ok(());
  }
  match host::object_ref::<WebGLVertexArrayObject>(
    scope,
    id,
    value,
    "Expected a WebGLVertexArrayObject",
  )? {
    ObjectRef::Null => Ok(()),
    ObjectRef::Key(key) => {
      let removed =
        host::with_engine(id, |engine| engine.delete_vertex_array(key))
          .unwrap_or_default();
      host::forget(id, KIND_VERTEX_ARRAY, key);
      forget_buffers(id, removed);
      Ok(())
    }
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(())
    }
  }
}

pub(crate) fn is_vertex_array(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLVertexArrayObject>(scope, id, value, Engine::has_vertex_array)
}

pub(crate) fn uniform_block_index(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  name: String,
) -> Result<u32, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(0xFFFF_FFFF);
  };
  Ok(
    host::with_engine(id, |engine| engine.uniform_block_index(program, &name))
      .unwrap_or(0xFFFF_FFFF),
  )
}

pub(crate) fn indexed_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  index: u32,
) -> Js {
  match host::with_engine(id, |engine| engine.indexed_parameter(target, index))
  {
    Some(IndexedParameter::Buffer(0))
    | Some(IndexedParameter::Missing)
    | None => Js::null(scope),
    Some(IndexedParameter::Buffer(key)) => {
      binding_object(scope, id, KIND_BUFFER, key)
    }
    Some(IndexedParameter::Number(value)) => js_i32(scope, value),
  }
}

pub(crate) fn uniform_indices(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  names: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let names = read_string_sequence(scope, names)?;
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  match host::with_engine(id, |engine| engine.uniform_indices(program, &names))
  {
    Some(UniformQuery::Uints(values)) => Ok(js_u32s(scope, &values)),
    _ => Ok(Js::null(scope)),
  }
}

pub(crate) fn active_uniform_block_name(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  index: u32,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  match host::with_engine(id, |engine| {
    engine.active_uniform_block_name(program, index)
  }) {
    Some(UniformQuery::Text(name)) => Ok(js_str(scope, &name)),
    _ => Ok(Js::null(scope)),
  }
}

pub(crate) fn active_uniform_block_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  index: u32,
  pname: u32,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  match host::with_engine(id, |engine| {
    engine.active_uniform_block_parameter(program, index, pname)
  }) {
    Some(UniformQuery::Number(value)) => Ok(js_i32(scope, value)),
    Some(UniformQuery::Bool(value)) => Ok(js_bool(scope, value)),
    Some(UniformQuery::Uints(values)) => Ok(js_u32s(scope, &values)),
    Some(UniformQuery::Ints(values)) => Ok(js_i32s(scope, &values)),
    _ => Ok(Js::null(scope)),
  }
}

pub(crate) fn active_uniforms(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  indices: v8::Local<v8::Value>,
  pname: u32,
) -> Result<Js, OpError> {
  let indices =
    read_u32_list(scope, indices, "Expected a sequence of unsigned long")?;
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  match host::with_engine(id, |engine| {
    engine.active_uniforms(program, &indices, pname)
  }) {
    Some(UniformQuery::Uints(values)) => Ok(js_u32s(scope, &values)),
    Some(UniformQuery::Ints(values)) => Ok(js_i32s(scope, &values)),
    Some(UniformQuery::Bools(values)) => Ok(js_bools(scope, &values)),
    _ => Ok(Js::null(scope)),
  }
}

pub(crate) fn uniform_block_binding(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  index: u32,
  binding: u32,
) -> Result<(), OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.uniform_block_binding(program, index, binding);
  });
  Ok(())
}

pub(crate) fn bind_buffer_base(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  index: u32,
  buffer: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_range(scope, id, target, index, buffer, 0, -1)
}

pub(crate) fn bind_buffer_range(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  index: u32,
  buffer: v8::Local<v8::Value>,
  offset: i32,
  size: i32,
) -> Result<(), OpError> {
  bind_range(scope, id, target, index, buffer, offset, size)
}

pub(crate) fn read_buffer(id: u64, src: u32) {
  let _ = host::with_engine(id, |engine| engine.read_buffer(src));
}

pub(crate) fn draw_buffers(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let buffers = read_u32_sequence(scope, args.get(0))?;
  let _ = host::with_engine(id, |engine| engine.draw_buffers(&buffers));
  Ok(())
}

pub(crate) fn supported_extensions(scope: &mut v8::PinScope, id: u64) -> Js {
  let device = host::with_engine(id, |engine| crate::extension::ListedDevice {
    webgl2: engine.version >= 2,
    filterable: engine.float32_filterable,
    blendable: engine.float32_blendable,
    bc: engine.bc,
    etc2: engine.etc2,
    astc: engine.astc,
    anisotropic: engine.anisotropic,
  })
  .unwrap_or_default();
  let names = crate::extension::exposed(device);
  let array = v8::Array::new(scope, names.len() as i32);
  for (index, name) in names.iter().enumerate() {
    let Some(text) = v8::String::new(scope, name) else {
      continue;
    };
    yuzuko_core::define_element(scope, array.into(), index as u32, text.into());
  }
  js_value(scope, array.into())
}

pub(crate) fn translated_shader_source(
  scope: &mut v8::PinScope,
  id: u64,
  shader: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let Some(key) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(Js::null(scope));
  };
  match host::with_engine(id, |engine| engine.translated_shader_source(key)) {
    Some(Some(text)) => Ok(js_str(scope, &text)),
    _ => Ok(Js::null(scope)),
  }
}

pub(crate) fn astc_profiles(scope: &mut v8::PinScope, id: u64) -> Js {
  let hdr = host::with_engine(id, |engine| engine.astc_hdr).unwrap_or(false);
  let names: &[&str] = if hdr { &["ldr", "hdr"] } else { &["ldr"] };
  let array = v8::Array::new(scope, names.len() as i32);
  for (index, name) in names.iter().enumerate() {
    let Some(text) = v8::String::new(scope, name) else {
      continue;
    };
    yuzuko_core::define_element(scope, array.into(), index as u32, text.into());
  }
  js_value(scope, array.into())
}

pub(crate) fn multi_draw_arrays(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  multi_draw(scope, id, args, false, false)
}

pub(crate) fn multi_draw_elements(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  multi_draw(scope, id, args, true, false)
}

pub(crate) fn multi_draw_arrays_instanced(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  multi_draw(scope, id, args, false, true)
}

pub(crate) fn multi_draw_elements_instanced(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  multi_draw(scope, id, args, true, true)
}

fn multi_draw(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  elements: bool,
  instanced: bool,
) -> Result<(), OpError> {
  let need = 6 + i32::from(elements) + i32::from(instanced) * 2;
  if args.length() < need {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let mode = u32::from_v8(scope, args.get(0))?;
  let (counts_at, type_, firsts_at, instances_at, drawcount_at) = if elements {
    let type_ = u32::from_v8(scope, args.get(3))?;
    let instances_at = if instanced { Some(6) } else { None };
    (1, type_, 4, instances_at, need - 1)
  } else {
    let instances_at = if instanced { Some(5) } else { None };
    (3, 0, 1, instances_at, need - 1)
  };
  let Some(counts) = draw_list(scope, id, args, counts_at, drawcount_at)?
  else {
    return Ok(());
  };
  let Some(firsts) = draw_list(scope, id, args, firsts_at, drawcount_at)?
  else {
    return Ok(());
  };
  let instances = match instances_at {
    Some(at) => {
      let Some(values) = draw_list(scope, id, args, at, drawcount_at)? else {
        return Ok(());
      };
      Some(values)
    }
    None => None,
  };
  let _ = host::with_engine(id, |engine| {
    engine.multi_draw(MultiDraw {
      mode,
      counts,
      firsts,
      instances,
      type_,
      elements,
    });
  });
  Ok(())
}

/// `None` after recording a GL error. `list_at` is the list; the next argument
/// is its offset. `drawcount_at` is the draw count.
fn draw_list(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
  list_at: i32,
  drawcount_at: i32,
) -> Result<Option<Vec<i32>>, OpError> {
  let offset = i32::from_v8(scope, args.get(list_at + 1))?;
  let drawcount = i32::from_v8(scope, args.get(drawcount_at))?;
  let Ok(values) = read_i32_list(scope, args.get(list_at)) else {
    gl_error(id, INVALID_VALUE);
    return Ok(None);
  };
  match draw_window(&values, offset, drawcount) {
    Ok(window) => Ok(Some(window)),
    Err(error) => {
      gl_error(id, error);
      Ok(None)
    }
  }
}

fn draw_window(list: &[i32], offset: i32, count: i32) -> Result<Vec<i32>, u32> {
  if offset < 0 || count < 0 {
    return Err(INVALID_VALUE);
  }
  let start = offset as usize;
  let end = start.saturating_add(count as usize);
  if end > list.len() {
    return Err(INVALID_OPERATION);
  }
  Ok(list[start..end].to_vec())
}

fn read_i32_list(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<i32>, ()> {
  if value.is_null_or_undefined() {
    return Err(());
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(());
  };
  let Ok(length) = sequence_length(scope, object) else {
    return Err(());
  };
  let mut values = Vec::with_capacity(length);
  for index in 0..length {
    let Ok(item) = index_value(scope, object, index as u32) else {
      return Err(());
    };
    let Ok(number) = i32::from_v8(scope, item) else {
      return Err(());
    };
    values.push(number);
  }
  Ok(values)
}

pub(crate) fn get_shader_source(
  scope: &mut v8::PinScope,
  id: u64,
  shader: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let Some(shader) =
    required::<WebGLShader>(scope, id, shader, "Expected a WebGLShader")?
  else {
    return Ok(Js::null(scope));
  };
  let text = host::with_engine(id, |engine| engine.copy_shader_source(shader));
  match text {
    Some(Some(text)) => Ok(js_str(scope, &text)),
    _ => Ok(Js::null(scope)),
  }
}

pub(crate) fn get_buffer_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  pname: u32,
) -> Js {
  match host::with_engine(id, |engine| engine.buffer_parameter(target, pname)) {
    Some(Some(value)) => js_i32(scope, value),
    _ => Js::null(scope),
  }
}

pub(crate) fn get_renderbuffer_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  pname: u32,
) -> Js {
  match host::with_engine(id, |engine| {
    engine.renderbuffer_parameter(target, pname)
  }) {
    Some(Some(value)) => js_i32(scope, value),
    _ => Js::null(scope),
  }
}

pub(crate) fn get_framebuffer_attachment_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  attachment: u32,
  pname: u32,
) -> Js {
  match host::with_engine(id, |engine| {
    engine.framebuffer_attachment_parameter(target, attachment, pname)
  }) {
    Some(AttachmentQuery::Int(value)) => js_i32(scope, value),
    Some(AttachmentQuery::Texture(key)) => {
      binding_object(scope, id, KIND_TEXTURE, key)
    }
    Some(AttachmentQuery::Renderbuffer(key)) => {
      binding_object(scope, id, KIND_RENDERBUFFER, key)
    }
    _ => Js::null(scope),
  }
}

pub(crate) fn get_tex_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  pname: u32,
) -> Js {
  match host::with_engine(id, |engine| engine.tex_parameter(target, pname)) {
    Some(Some(TexParameter::Int(value))) => js_u32(scope, value),
    Some(Some(TexParameter::Float(value))) => js_f64(scope, f64::from(value)),
    Some(Some(TexParameter::Bool(value))) => js_bool(scope, value),
    _ => Js::null(scope),
  }
}

pub(crate) fn get_uniform(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  location: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  let Some(key) = required::<WebGLUniformLocation>(
    scope,
    id,
    location,
    "Expected a WebGLUniformLocation",
  )?
  else {
    return Ok(Js::null(scope));
  };
  let value = host::with_engine(id, |engine| engine.read_uniform(program, key));
  Ok(match value {
    Some(UniformRead::Number(number)) => js_f64(scope, f64::from(number)),
    Some(UniformRead::Bool(flag)) => js_bool(scope, flag),
    Some(UniformRead::Bools(flags)) => js_bools(scope, &flags),
    Some(UniformRead::Int(number)) => js_i32(scope, number),
    Some(UniformRead::Ints(values)) => js_i32s(scope, &values),
    Some(UniformRead::Sampler(unit)) => js_i32(scope, unit),
    Some(UniformRead::Floats(values)) => js_f32s(scope, &values),
    _ => Js::null(scope),
  })
}

pub(crate) fn get_shader_precision_format(
  scope: &mut v8::PinScope,
  id: u64,
  shader_type: u32,
  precision_type: u32,
) -> Js {
  let format = host::with_engine(id, |engine| {
    engine.precision_format(shader_type, precision_type)
  });
  let Some(Some((range_min, range_max, precision))) = format else {
    return Js::null(scope);
  };
  let object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      WebGLShaderPrecisionFormat::new(range_min, range_max, precision),
    )
  };
  js_value(scope, object.into())
}

pub(crate) fn validate_program(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.validate_program(program));
  Ok(())
}

pub(crate) fn get_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  webgl2: bool,
  pname: u32,
) -> Js {
  let Some(snap) = snapshot(id) else {
    return Js::null(scope);
  };
  if pname == 0x9245 || pname == 0x9246 {
    if !snap.debug_renderer {
      gl_error(id, INVALID_ENUM);
      return Js::null(scope);
    }
    let text = if pname == 0x9245 {
      snap.vendor.as_str()
    } else {
      snap.renderer.as_str()
    };
    return js_str(scope, text);
  }
  if let Some(value) = parameter_limit(scope, webgl2, pname, &snap) {
    return value;
  }
  if let Some(value) = parameter_state(scope, id, webgl2, pname, &snap) {
    return value;
  }
  gl_error(id, INVALID_ENUM);
  Js::null(scope)
}

struct Snap {
  viewport: [i32; 4],
  scissor: [i32; 4],
  scissor_test: bool,
  clear_color: [f32; 4],
  clear_depth: f32,
  clear_stencil: u32,
  color_mask: [bool; 4],
  depth_mask: bool,
  pack_alignment: u32,
  pack_row_length: u32,
  pack_skip_pixels: u32,
  pack_skip_rows: u32,
  unpack_colorspace: u32,
  flip_y: bool,
  premultiply: bool,
  unpack_alignment: u32,
  unpack_row_length: u32,
  unpack_image_height: u32,
  unpack_skip_pixels: u32,
  unpack_skip_rows: u32,
  unpack_skip_images: u32,
  fixed: FixedState,
  max_vertex_attribs: u32,
  max_fragment_textures: u32,
  max_vertex_textures: u32,
  max_combined_textures: u32,
  max_color_attachments: u32,
  uniform_offset_alignment: u32,
  draw_buffer: [u32; 4],
  depth_range: [f32; 2],
  mipmap_hint: u32,
  /// `Some(signed)` while the read buffer is an integer image.
  read_integer: Option<bool>,
  derivative_hint: u32,
  derivatives: bool,
  polygon_factor: f32,
  polygon_units: f32,
  coverage_value: f32,
  coverage_invert: bool,
  debug_renderer: bool,
  draw_buffers: bool,
  vertex_array_cap: bool,
  anisotropic: bool,
  compressed_formats: Vec<u32>,
  vendor: String,
  renderer: String,
  read_buffer: u32,
  stencil_front: StencilFace,
  stencil_back: StencilFace,
  texture_2d: u64,
  texture_cube: u64,
  texture_3d: u64,
  texture_array: u64,
  framebuffer: u64,
  read_framebuffer: u64,
  renderbuffer: u64,
  draw_bits: [i32; 6],
  max_uniform_blocks: u32,
}

fn snapshot(id: u64) -> Option<Snap> {
  host::with_engine(id, |engine| Snap {
    viewport: engine.viewport,
    scissor: engine.scissor_box,
    scissor_test: engine.scissor_test,
    clear_color: engine.clear_color,
    clear_depth: engine.clear_depth,
    clear_stencil: engine.clear_stencil,
    color_mask: engine.color_mask,
    depth_mask: engine.depth_mask,
    pack_alignment: engine.pack_alignment,
    pack_row_length: engine.pack_row_length,
    pack_skip_pixels: engine.pack_skip_pixels,
    pack_skip_rows: engine.pack_skip_rows,
    unpack_colorspace: engine.unpack_colorspace,
    flip_y: engine.draw.flip_y,
    premultiply: engine.draw.premultiply,
    unpack_alignment: engine.draw.unpack_alignment,
    unpack_row_length: engine.draw.unpack_row_length,
    unpack_image_height: engine.draw.unpack_image_height,
    unpack_skip_pixels: engine.draw.unpack_skip_pixels,
    unpack_skip_rows: engine.draw.unpack_skip_rows,
    unpack_skip_images: engine.draw.unpack_skip_images,
    fixed: engine.fixed_state(),
    max_vertex_attribs: engine.max_vertex_attribs,
    max_fragment_textures: engine.max_fragment_textures,
    max_vertex_textures: engine.max_vertex_textures,
    max_combined_textures: engine.max_combined_textures,
    max_color_attachments: engine.max_color_attachments,
    uniform_offset_alignment: engine.uniform_offset_alignment,
    depth_range: engine.depth_range,
    mipmap_hint: engine.mipmap_hint,
    read_integer: engine.read_integer(),
    draw_bits: engine.draw_bits(),
    max_uniform_blocks: engine.max_uniform_blocks(),
    derivative_hint: engine.derivative_hint,
    derivatives: engine.caps.standard_derivatives,
    polygon_factor: engine.polygon_factor,
    polygon_units: engine.polygon_units,
    coverage_value: engine.coverage_value,
    coverage_invert: engine.coverage_invert,
    debug_renderer: engine.caps.debug_renderer,
    draw_buffers: engine.caps.draw_buffers,
    vertex_array_cap: engine.caps.vertex_array,
    anisotropic: engine.caps.anisotropic,
    compressed_formats: engine.compressed_format_list(),
    vendor: engine.vendor.clone(),
    renderer: engine.renderer.clone(),
    draw_buffer: [
      engine.color_draw_buffer(0),
      engine.color_draw_buffer(1),
      engine.color_draw_buffer(2),
      engine.color_draw_buffer(3),
    ],
    read_buffer: engine.read_source(),
    stencil_front: engine.draw.stencil_front,
    stencil_back: engine.draw.stencil_back,
    texture_2d: engine.texture_binding(0x0DE1),
    texture_cube: engine.texture_binding(0x8513),
    texture_3d: engine.texture_binding(0x806F),
    texture_array: engine.texture_binding(0x8C1A),
    framebuffer: engine.draw_framebuffer(),
    read_framebuffer: engine.read_framebuffer(),
    renderbuffer: engine.renderbuffer_binding(),
  })
}

fn parameter_limit(
  scope: &mut v8::PinScope,
  webgl2: bool,
  pname: u32,
  snap: &Snap,
) -> Option<Js> {
  macro_rules! number {
    ($value:expr) => {
      js_u32(scope, $value)
    };
  }
  Some(match pname {
    0x0D33 | 0x851C | 0x84E8 => number!(4096),
    0x8869 => number!(snap.max_vertex_attribs),
    0x8872 => number!(snap.max_fragment_textures),
    0x8B4C => number!(snap.max_vertex_textures),
    0x8B4D => number!(snap.max_combined_textures),
    0x8DFB | 0x8DFD => number!(256),
    0x8DFC => number!(crate::glsl::max_varying_vectors(webgl2)),
    0x8B4A | 0x8B49 => number!(1024),
    0x0D52..=0x0D57 => {
      number!(snap.draw_bits[(pname - 0x0D52) as usize].max(0) as u32)
    }
    0x0D50 => number!(4),
    0x1F02 => js_str(
      scope,
      if webgl2 {
        "WebGL 2.0 (Yuzuko)"
      } else {
        "WebGL 1.0 (Yuzuko)"
      },
    ),
    0x8B8C => js_str(
      scope,
      if webgl2 {
        "WebGL GLSL ES 3.00 (Yuzuko)"
      } else {
        "WebGL GLSL ES 1.0 (Yuzuko)"
      },
    ),
    0x1F00 => js_str(scope, "Yuzuko"),
    0x1F01 => js_str(scope, "WebGL on wgpu"),
    0x8B9B if snap.read_integer.is_some() => number!(0x8D99),
    0x8B9B => number!(RGBA),
    0x8B9A => match snap.read_integer {
      Some(true) => number!(0x1404),
      Some(false) => number!(0x1405),
      None => number!(UNSIGNED_BYTE),
    },
    0x8192 => number!(snap.mipmap_hint),
    0x8B8B if webgl2 || snap.derivatives => number!(snap.derivative_hint),
    0x84FF if snap.anisotropic => number!(16),
    0x0D3A => js_i32s(scope, &[4096, 4096]),
    0x846E | 0x846D => js_f32s(scope, &[1.0, 1.0]),
    0x0B70 => js_f32s(scope, &snap.depth_range),
    0x86A3 => js_u32s(scope, &snap.compressed_formats),
    0x8073 | 0x88FF if webgl2 => number!(256),
    0x8824 | 0x8CDF if snap.draw_buffers => number!(snap.max_color_attachments),
    0x8A2F if webgl2 => number!(crate::draw::MAX_UNIFORM_BUFFER_BINDINGS),
    0x8A2B | 0x8A2D if webgl2 => number!(snap.max_uniform_blocks),
    0x8A2E if webgl2 => number!(snap.max_uniform_blocks * 2),
    // `MAX_*_UNIFORM_COMPONENTS` plus the blocks at `MAX_UNIFORM_BLOCK_SIZE`.
    0x8A31 | 0x8A33 if webgl2 => js_f64(
      scope,
      1024.0 + f64::from(snap.max_uniform_blocks) * 16384.0 / 4.0,
    ),
    // Draw calls take any count; these are advisory.
    0x80E8 | 0x80E9 if webgl2 => number!(i32::MAX as u32),
    0x9111 | 0x9247 if webgl2 => number!(0),
    // Four components for each varying vector, and gl_Position beside
    // them on the vertex side.
    0x8B4B | 0x9125 if webgl2 => number!(60),
    0x9122 if webgl2 => number!(64),
    0x8904 if webgl2 => js_i32(scope, -8),
    0x8905 if webgl2 => js_i32(scope, 7),
    0x8A30 if webgl2 => number!(16384),
    0x8A34 if webgl2 => number!(snap.uniform_offset_alignment),
    0x8D57 if webgl2 => number!(4),
    0x8D6B if webgl2 => number!(0xFFFF_FFFF),
    0x8C8A if webgl2 => number!(64),
    0x8C8B if webgl2 => number!(4),
    0x8C80 if webgl2 => number!(16),
    0x84FD if webgl2 => {
      js_f64(scope, f64::from(crate::glsl::MAX_TEXTURE_LOD_BIAS))
    }
    _ => return None,
  })
}

fn parameter_state(
  scope: &mut v8::PinScope,
  id: u64,
  webgl2: bool,
  pname: u32,
  snap: &Snap,
) -> Option<Js> {
  let fixed = &snap.fixed;
  macro_rules! number {
    ($value:expr) => {
      js_u32(scope, $value)
    };
  }
  macro_rules! flag {
    ($value:expr) => {
      js_bool(scope, $value)
    };
  }
  macro_rules! name {
    ($kind:expr, $key:expr) => {
      binding_object(scope, id, $kind, $key)
    };
  }
  Some(match pname {
    0x0BA2 => js_i32s(scope, &snap.viewport),
    0x0C10 => js_i32s(scope, &snap.scissor),
    0x0C11 => flag!(snap.scissor_test),
    0x0C22 => js_f32s(scope, &snap.clear_color),
    0x0B73 => js_f64(scope, f64::from(snap.clear_depth)),
    0x0B91 => js_u32(scope, snap.clear_stencil),
    0x0C23 => js_bools(scope, &snap.color_mask),
    0x0B72 => flag!(snap.depth_mask),
    0x0D05 => number!(snap.pack_alignment),
    0x0CF5 => number!(snap.unpack_alignment),
    0x9240 => flag!(snap.flip_y),
    0x9241 => flag!(snap.premultiply),
    0x9243 => number!(snap.unpack_colorspace),
    0x8894 => name!(KIND_BUFFER, fixed.array_buffer),
    0x8895 => name!(KIND_BUFFER, fixed.element_buffer),
    0x8B8D => name!(KIND_PROGRAM, fixed.program),
    0x8CA6 => name!(KIND_FRAMEBUFFER, snap.framebuffer),
    0x8CAA if webgl2 => name!(KIND_FRAMEBUFFER, snap.read_framebuffer),
    0x8CA7 => name!(KIND_RENDERBUFFER, snap.renderbuffer),
    0x8069 => name!(KIND_TEXTURE, snap.texture_2d),
    0x8514 => name!(KIND_TEXTURE, snap.texture_cube),
    0x84E0 => number!(fixed.active_texture),
    0x0BE2 => flag!(fixed.blend),
    0x80C9 => number!(fixed.src_rgb),
    0x80C8 => number!(fixed.dst_rgb),
    0x80CB => number!(fixed.src_alpha),
    0x80CA => number!(fixed.dst_alpha),
    0x8009 => number!(fixed.equation_rgb),
    0x883D => number!(fixed.equation_alpha),
    0x8005 => js_f32s(scope, &fixed.blend_color),
    0x0B71 => flag!(fixed.depth_test),
    0x0B74 => number!(fixed.depth_func),
    0x0B44 => flag!(fixed.cull),
    0x0B45 => number!(fixed.cull_face),
    0x0B46 => number!(fixed.front_face),
    0x0BD0 => flag!(fixed.dither),
    0x0B90 => flag!(fixed.stencil_test),
    0x0B21 => js_f64(scope, f64::from(fixed.line_width)),
    0x8037 => flag!(fixed.polygon_offset_fill),
    0x809E => flag!(fixed.sample_alpha_to_coverage),
    0x80A0 => flag!(fixed.sample_coverage),
    0x8038 => js_f64(scope, f64::from(snap.polygon_factor)),
    0x2A00 => js_f64(scope, f64::from(snap.polygon_units)),
    0x80AA => js_f64(scope, f64::from(snap.coverage_value)),
    0x80AB => flag!(snap.coverage_invert),
    0x0B92 => number!(snap.stencil_front.func),
    0x8800 => number!(snap.stencil_back.func),
    0x0B97 => number!(snap.stencil_front.reference as u32),
    0x8CA3 => number!(snap.stencil_back.reference as u32),
    0x0B93 => number!(snap.stencil_front.value_mask),
    0x0B98 => number!(snap.stencil_front.write_mask),
    0x8CA4 => number!(snap.stencil_back.value_mask),
    0x8CA5 => number!(snap.stencil_back.write_mask),
    0x0B94 => number!(snap.stencil_front.fail),
    0x0B95 => number!(snap.stencil_front.zfail),
    0x0B96 => number!(snap.stencil_front.zpass),
    0x8801 => number!(snap.stencil_back.fail),
    0x8802 => number!(snap.stencil_back.zfail),
    0x8803 => number!(snap.stencil_back.zpass),
    0x8A28 if webgl2 => name!(KIND_BUFFER, fixed.uniform_buffer),
    0x85B5 if snap.vertex_array_cap => {
      name!(KIND_VERTEX_ARRAY, fixed.vertex_array)
    }
    0x806A if webgl2 => name!(KIND_TEXTURE, snap.texture_3d),
    0x8C1D if webgl2 => name!(KIND_TEXTURE, snap.texture_array),
    0x8825..=0x8834 if webgl2 || snap.draw_buffers => {
      let index = (pname - 0x8825) as usize;
      number!(snap.draw_buffer.get(index).copied().unwrap_or(0))
    }
    0x0C02 if webgl2 => number!(snap.read_buffer),
    0x0D02 if webgl2 => number!(snap.pack_row_length),
    0x0D03 if webgl2 => number!(snap.pack_skip_rows),
    0x0D04 if webgl2 => number!(snap.pack_skip_pixels),
    0x0CF2 if webgl2 => number!(snap.unpack_row_length),
    0x0CF3 if webgl2 => number!(snap.unpack_skip_rows),
    0x0CF4 if webgl2 => number!(snap.unpack_skip_pixels),
    0x806E if webgl2 => number!(snap.unpack_image_height),
    0x806D if webgl2 => number!(snap.unpack_skip_images),
    0x80A8 | 0x80A9 => {
      let (buffers, samples) =
        host::with_engine(id, |engine| engine.draw_sample_state())
          .unwrap_or((0, 0));
      number!(if pname == 0x80A8 { buffers } else { samples })
    }
    0x0D02..=0x0D04 if webgl2 => number!(0),
    0x8919 if webgl2 => {
      let key =
        host::with_engine(id, |engine| engine.bound_sampler_key()).unwrap_or(0);
      name!(KIND_SAMPLER, key)
    }
    0x8F36 | 0x8F37 if webgl2 => {
      let key =
        host::with_engine(id, |engine| engine.copy_buffer_binding(pname))
          .unwrap_or(0);
      name!(KIND_BUFFER, key)
    }
    0x88ED if webgl2 => {
      let key = host::with_engine(id, |engine| engine.pixel_pack_binding())
        .unwrap_or(0);
      name!(KIND_BUFFER, key)
    }
    0x88EF if webgl2 => Js::null(scope),
    0x8C8F if webgl2 => {
      let key =
        host::with_engine(id, |engine| engine.feedback_buffer_binding())
          .unwrap_or(0);
      name!(KIND_BUFFER, key)
    }
    0x8E25 if webgl2 => {
      let key = host::with_engine(id, |engine| engine.bound_feedback_key())
        .unwrap_or(0);
      remembered(scope, id, KIND_TRANSFORM_FEEDBACK, key, |key| {
        WebGLTransformFeedback::new(id, key)
      })
    }
    0x8E24 if webgl2 => flag!(
      host::with_engine(id, |engine| engine.transform_feedback_active())
        .unwrap_or(false)
    ),
    0x8E23 if webgl2 => flag!(
      host::with_engine(id, |engine| engine.transform_feedback_paused())
        .unwrap_or(false)
    ),
    0x8C89 if webgl2 => flag!(
      host::with_engine(id, |engine| engine.draw.rasterizer_discard)
        .unwrap_or(false)
    ),
    _ => return None,
  })
}

pub(crate) fn create_sampler(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_SAMPLER,
    |engine| engine.create_sampler(),
    |key| WebGLSampler::new(id, key),
  )
}

pub(crate) fn bind_sampler(
  scope: &mut v8::PinScope,
  id: u64,
  unit: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLSampler>(
    scope,
    id,
    value,
    "Expected a WebGLSampler",
    |engine, key| engine.bind_sampler(unit, key),
  )
}

pub(crate) fn delete_sampler(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_name::<WebGLSampler>(
    scope,
    id,
    value,
    KIND_SAMPLER,
    "Expected a WebGLSampler",
    Engine::delete_sampler,
  )
}

pub(crate) fn is_sampler(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLSampler>(scope, id, value, Engine::has_sampler)
}

pub(crate) fn sampler_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  pname: u32,
  param: f64,
) -> Result<(), OpError> {
  let Some(sampler) =
    required::<WebGLSampler>(scope, id, value, "Expected a WebGLSampler")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.set_sampler_parameter(sampler, pname, param);
  });
  Ok(())
}

pub(crate) fn get_sampler_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  pname: u32,
) -> Result<Js, OpError> {
  let Some(sampler) =
    required::<WebGLSampler>(scope, id, value, "Expected a WebGLSampler")?
  else {
    return Ok(Js::null(scope));
  };
  let value =
    host::with_engine(id, |engine| engine.sampler_parameter(sampler, pname));
  Ok(match value.flatten() {
    Some(SamplerValue::Int(value)) => js_u32(scope, value),
    Some(SamplerValue::Float(value)) => js_f64(scope, f64::from(value)),
    None => Js::null(scope),
  })
}

pub(crate) fn fence_sync(
  scope: &mut v8::PinScope,
  id: u64,
  condition: u32,
  flags: u32,
) -> Js {
  let sync = publish(
    scope,
    id,
    KIND_SYNC,
    |engine| engine.fence_sync(condition, flags),
    |key| WebGLSync::new(id, key),
  );
  release_after_task(id);
  sync
}

pub(crate) fn client_wait_sync(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  flags: u32,
  timeout: f64,
) -> Result<u32, OpError> {
  let Some(sync) =
    required::<WebGLSync>(scope, id, value, "Expected a WebGLSync")?
  else {
    return Ok(0);
  };
  Ok(
    host::with_engine(id, |engine| {
      engine.client_wait_sync(sync, flags, timeout)
    })
    .unwrap_or(0),
  )
}

pub(crate) fn wait_sync(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  flags: u32,
  timeout: f64,
) -> Result<(), OpError> {
  let Some(sync) =
    required::<WebGLSync>(scope, id, value, "Expected a WebGLSync")?
  else {
    return Ok(());
  };
  let _ =
    host::with_engine(id, |engine| engine.wait_sync(sync, flags, timeout));
  Ok(())
}

pub(crate) fn delete_sync(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_name::<WebGLSync>(
    scope,
    id,
    value,
    KIND_SYNC,
    "Expected a WebGLSync",
    Engine::delete_sync,
  )
}

pub(crate) fn is_sync(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLSync>(scope, id, value, Engine::has_sync)
}

pub(crate) fn get_sync_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  pname: u32,
) -> Result<Js, OpError> {
  let Some(sync) =
    required::<WebGLSync>(scope, id, value, "Expected a WebGLSync")?
  else {
    return Ok(Js::null(scope));
  };
  let value =
    host::with_engine(id, |engine| engine.sync_parameter(sync, pname));
  Ok(match value.flatten() {
    Some(value) => js_u32(scope, value),
    None => Js::null(scope),
  })
}

pub(crate) fn clear_buffer_fv(
  scope: &mut v8::PinScope,
  id: u64,
  buffer: u32,
  drawbuffer: i32,
  values: v8::Local<v8::Value>,
  src_offset: Option<u32>,
) -> Result<(), OpError> {
  let values =
    read_numbered(scope, values, "The clear value is not a sequence")?;
  let values = offset_slice(&values, src_offset);
  let _ = host::with_engine(id, |engine| {
    engine.clear_buffer_fv(buffer, drawbuffer, values);
  });
  Ok(())
}

pub(crate) fn clear_buffer_iv(
  scope: &mut v8::PinScope,
  id: u64,
  buffer: u32,
  drawbuffer: i32,
  values: v8::Local<v8::Value>,
  src_offset: Option<u32>,
) -> Result<(), OpError> {
  let values =
    read_i32_values(scope, values, "The clear value is not a sequence")?;
  let values = offset_slice(&values, src_offset);
  let _ = host::with_engine(id, |engine| {
    engine.clear_buffer_iv(buffer, drawbuffer, values);
  });
  Ok(())
}

pub(crate) fn clear_buffer_uiv(
  scope: &mut v8::PinScope,
  id: u64,
  buffer: u32,
  drawbuffer: i32,
  values: v8::Local<v8::Value>,
  src_offset: Option<u32>,
) -> Result<(), OpError> {
  let values =
    read_u32_list(scope, values, "The clear value is not a sequence")?;
  let values = offset_slice(&values, src_offset);
  let _ = host::with_engine(id, |engine| {
    engine.clear_buffer_uiv(buffer, drawbuffer, values);
  });
  Ok(())
}

pub(crate) fn clear_buffer_fi(
  id: u64,
  buffer: u32,
  drawbuffer: i32,
  depth: f64,
  stencil: i32,
) {
  let _ = host::with_engine(id, |engine| {
    engine.clear_buffer_fi(buffer, drawbuffer, depth, stencil);
  });
}

pub(crate) fn frag_data_location(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  name: String,
) -> Result<i32, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(-1);
  };
  Ok(
    host::with_engine(id, |engine| engine.frag_data_location(program, &name))
      .unwrap_or(-1),
  )
}

pub(crate) fn create_query(scope: &mut v8::PinScope, id: u64) -> Js {
  publish(
    scope,
    id,
    KIND_QUERY,
    |engine| engine.create_query(),
    |key| WebGLQuery::new(id, key),
  )
}

pub(crate) fn delete_query(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  delete_name::<WebGLQuery>(
    scope,
    id,
    value,
    KIND_QUERY,
    "Expected a WebGLQuery",
    Engine::delete_query,
  )
}

pub(crate) fn is_query(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLQuery>(scope, id, value, Engine::has_query)
}

pub(crate) fn begin_query(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Some(query) =
    required::<WebGLQuery>(scope, id, value, "Expected a WebGLQuery")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| engine.begin_query(target, query));
  Ok(())
}

pub(crate) fn end_query(id: u64, target: u32) {
  let _ = host::with_engine(id, |engine| engine.end_query(target));
  release_after_task(id);
}

thread_local! {
  /// Contexts with a release task already queued.
  static RELEASE_QUEUED: std::cell::RefCell<std::collections::HashSet<u64>> =
    std::cell::RefCell::new(std::collections::HashSet::new());
}

/// Queues a task that signals this context's syncs and makes its ended
/// queries available. The task runs after the current one, so neither
/// changes before control returns to the event loop.
fn release_after_task(id: u64) {
  if !RELEASE_QUEUED.with(|queued| queued.borrow_mut().insert(id)) {
    return;
  }
  yuzuko_core::enqueue(move |_scope| {
    RELEASE_QUEUED.with(|queued| queued.borrow_mut().remove(&id));
    let _ = host::with_engine(id, |engine| engine.release_task_results());
  });
}

pub(crate) fn get_query(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  pname: u32,
) -> Js {
  if !crate::query::current_query_pname(pname) {
    gl_error(id, INVALID_ENUM);
    return Js::null(scope);
  }
  let key =
    host::with_engine(id, |engine| engine.current_query(target)).unwrap_or(0);
  remembered(scope, id, KIND_QUERY, key, |key| WebGLQuery::new(id, key))
}

pub(crate) fn get_query_parameter(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  pname: u32,
) -> Result<Js, OpError> {
  let Some(query) =
    required::<WebGLQuery>(scope, id, value, "Expected a WebGLQuery")?
  else {
    return Ok(Js::null(scope));
  };
  let value =
    host::with_engine(id, |engine| engine.query_parameter(query, pname));
  Ok(match value {
    Some(QueryRead::Bool(value)) => js_bool(scope, value),
    Some(QueryRead::Uint(value)) => js_u32(scope, value),
    _ => Js::null(scope),
  })
}

pub(crate) fn create_transform_feedback(
  scope: &mut v8::PinScope,
  id: u64,
) -> Js {
  publish(
    scope,
    id,
    KIND_TRANSFORM_FEEDBACK,
    |engine| engine.create_transform_feedback(),
    |key| WebGLTransformFeedback::new(id, key),
  )
}

pub(crate) fn delete_transform_feedback(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if value.is_null_or_undefined() {
    return Ok(());
  }
  match host::object_ref::<WebGLTransformFeedback>(
    scope,
    id,
    value,
    "Expected a WebGLTransformFeedback",
  )? {
    ObjectRef::Null => Ok(()),
    ObjectRef::Key(key) => {
      let removed = host::with_engine(id, |engine| {
        let present = engine.has_transform_feedback(key);
        engine.delete_transform_feedback(key);
        present && !engine.has_transform_feedback(key)
      })
      .unwrap_or(false);
      if removed {
        host::forget(id, KIND_TRANSFORM_FEEDBACK, key);
      }
      Ok(())
    }
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(())
    }
  }
}

pub(crate) fn is_transform_feedback(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> bool {
  is_name::<WebGLTransformFeedback>(
    scope,
    id,
    value,
    Engine::has_transform_feedback,
  )
}

pub(crate) fn bind_transform_feedback(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  bind_name::<WebGLTransformFeedback>(
    scope,
    id,
    value,
    "Expected a WebGLTransformFeedback",
    |engine, key| engine.bind_transform_feedback(target, key),
  )
}

pub(crate) fn begin_transform_feedback(id: u64, mode: u32) {
  let _ = host::with_engine(id, |engine| engine.begin_transform_feedback(mode));
}

pub(crate) fn end_transform_feedback(id: u64) {
  let _ = host::with_engine(id, |engine| engine.end_transform_feedback());
}

pub(crate) fn pause_transform_feedback(id: u64) {
  let _ = host::with_engine(id, |engine| engine.pause_transform_feedback());
}

pub(crate) fn resume_transform_feedback(id: u64) {
  let _ = host::with_engine(id, |engine| engine.resume_transform_feedback());
}

pub(crate) fn transform_feedback_varyings(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  names: v8::Local<v8::Value>,
  mode: u32,
) -> Result<(), OpError> {
  let names = read_string_sequence(scope, names)?;
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.transform_feedback_varyings(program, names, mode);
  });
  Ok(())
}

pub(crate) fn transform_feedback_varying(
  scope: &mut v8::PinScope,
  id: u64,
  program: v8::Local<v8::Value>,
  index: u32,
) -> Result<Js, OpError> {
  let Some(program) =
    required::<WebGLProgram>(scope, id, program, "Expected a WebGLProgram")?
  else {
    return Ok(Js::null(scope));
  };
  let info = host::with_engine(id, |engine| {
    engine.transform_feedback_varying(program, index)
  });
  let Some(Some(info)) = info else {
    return Ok(Js::null(scope));
  };
  let object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      WebGLActiveInfo::new(info.name, info.size, info.type_),
    )
  };
  Ok(js_value(scope, object.into()))
}

pub(crate) fn compressed_tex_image_3d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 8 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let internal = u32::from_v8(scope, args.get(2))?;
  let width = i32::from_v8(scope, args.get(3))?;
  let height = i32::from_v8(scope, args.get(4))?;
  let depth = i32::from_v8(scope, args.get(5))?;
  let border = i32::from_v8(scope, args.get(6))?;
  let Some(bytes) = compressed_bytes(scope, id, args.get(7), 8, args)? else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.compressed_tex_image_3d(
      target,
      level,
      internal,
      CompressedGeom {
        offset: [0, 0],
        size: [width, height],
        depth,
        z: 0,
        border,
        sub: false,
      },
      &bytes,
    );
  });
  Ok(())
}

pub(crate) fn compressed_tex_sub_image_3d(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  if args.length() < 10 {
    gl_error(id, INVALID_VALUE);
    return Ok(());
  }
  let target = u32::from_v8(scope, args.get(0))?;
  let level = i32::from_v8(scope, args.get(1))?;
  let x = i32::from_v8(scope, args.get(2))?;
  let y = i32::from_v8(scope, args.get(3))?;
  let z = i32::from_v8(scope, args.get(4))?;
  let width = i32::from_v8(scope, args.get(5))?;
  let height = i32::from_v8(scope, args.get(6))?;
  let depth = i32::from_v8(scope, args.get(7))?;
  let internal = u32::from_v8(scope, args.get(8))?;
  let Some(bytes) = compressed_bytes(scope, id, args.get(9), 10, args)? else {
    return Ok(());
  };
  let _ = host::with_engine(id, |engine| {
    engine.compressed_tex_image_3d(
      target,
      level,
      internal,
      CompressedGeom {
        offset: [x, y],
        size: [width, height],
        depth,
        z,
        border: 0,
        sub: true,
      },
      &bytes,
    );
  });
  Ok(())
}

fn offset_slice<T>(values: &[T], src_offset: Option<u32>) -> &[T] {
  let offset = src_offset.unwrap_or(0) as usize;
  values.get(offset..).unwrap_or(&[])
}

fn binding_object(scope: &mut v8::PinScope, id: u64, kind: u8, key: u64) -> Js {
  match host::cached(scope, id, kind, key) {
    Some(object) => js_value(scope, object.into()),
    None => Js::null(scope),
  }
}

fn publish<T>(
  scope: &mut v8::PinScope,
  id: u64,
  kind: u8,
  create: impl FnOnce(&mut Engine) -> u64,
  value: impl FnOnce(u64) -> T,
) -> Js
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  let key = host::with_engine(id, create).unwrap_or(0);
  if key == 0 {
    return Js::null(scope);
  }
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, value(key)) };
  publish_object(scope, id, kind, key, object)
}

fn publish_object(
  scope: &mut v8::PinScope,
  id: u64,
  kind: u8,
  key: u64,
  object: v8::Local<v8::Object>,
) -> Js {
  host::remember(scope, id, kind, key, object);
  js_value(scope, object.into())
}

/// The object already published for `key`, or a new wrapper remembered for it.
fn remembered<T>(
  scope: &mut v8::PinScope,
  id: u64,
  kind: u8,
  key: u64,
  value: impl FnOnce(u64) -> T,
) -> Js
where
  T: v8::cppgc::GarbageCollected + 'static,
{
  if key == 0 {
    return Js::null(scope);
  }
  if let Some(object) = host::cached(scope, id, kind, key) {
    return js_value(scope, object.into());
  }
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, value(key)) };
  publish_object(scope, id, kind, key, object)
}

fn bind_name<T>(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  expected: &'static str,
  bind: impl FnOnce(&mut Engine, u64),
) -> Result<(), OpError>
where
  T: GlName + 'static,
{
  match host::object_ref::<T>(scope, id, value, expected)? {
    ObjectRef::Null => {
      let _ = host::with_engine(id, |engine| bind(engine, 0));
    }
    ObjectRef::Key(key) => {
      let _ = host::with_engine(id, |engine| bind(engine, key));
    }
    ObjectRef::Foreign => gl_error(id, INVALID_OPERATION),
  }
  Ok(())
}

/// `deleteTexture` and `deleteRenderbuffer`. The wrapper stays while an
/// unbound framebuffer still attaches the name, and drops when the record
/// is removed.
fn delete_retained<T>(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  expected: &'static str,
  delete: fn(&mut Engine, u64),
) -> Result<(), OpError>
where
  T: GlName + 'static,
{
  if value.is_null_or_undefined() {
    return Ok(());
  }
  match host::object_ref::<T>(scope, id, value, expected)? {
    ObjectRef::Null => Ok(()),
    ObjectRef::Key(key) => {
      let _ = host::with_engine(id, |engine| delete(engine, key));
      Ok(())
    }
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(())
    }
  }
}

fn delete_name<T>(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  kind: u8,
  expected: &'static str,
  delete: fn(&mut Engine, u64),
) -> Result<(), OpError>
where
  T: GlName + 'static,
{
  if value.is_null_or_undefined() {
    return Ok(());
  }
  match host::object_ref::<T>(scope, id, value, expected)? {
    ObjectRef::Null => Ok(()),
    ObjectRef::Key(key) => {
      let _ = host::with_engine(id, |engine| delete(engine, key));
      host::forget(id, kind, key);
      Ok(())
    }
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(())
    }
  }
}

fn is_name<T>(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  has: fn(&Engine, u64) -> bool,
) -> bool
where
  T: GlName + 'static,
{
  let Some(key) = host::owned_key::<T>(scope, id, value) else {
    return false;
  };
  host::with_engine(id, |engine| has(engine, key)).unwrap_or(false)
}

fn required<T>(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
  expected: &'static str,
) -> Result<Option<u64>, OpError>
where
  T: GlName + 'static,
{
  if value.is_null_or_undefined() {
    return Err(OpError::type_(expected));
  }
  match host::object_ref::<T>(scope, id, value, expected)? {
    ObjectRef::Null => Err(OpError::type_(expected)),
    ObjectRef::Key(key) => Ok(Some(key)),
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(None)
    }
  }
}

fn location_key(
  scope: &mut v8::PinScope,
  id: u64,
  value: v8::Local<v8::Value>,
) -> Result<Option<u64>, OpError> {
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  match host::object_ref::<WebGLUniformLocation>(
    scope,
    id,
    value,
    "Expected a WebGLUniformLocation",
  )? {
    ObjectRef::Null => Ok(None),
    ObjectRef::Key(key) => Ok(Some(key)),
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      Ok(None)
    }
  }
}

fn bind_range(
  scope: &mut v8::PinScope,
  id: u64,
  target: u32,
  index: u32,
  buffer: v8::Local<v8::Value>,
  offset: i32,
  size: i32,
) -> Result<(), OpError> {
  let key = match host::object_ref::<WebGLBuffer>(
    scope,
    id,
    buffer,
    "Expected a WebGLBuffer",
  )? {
    ObjectRef::Null => 0,
    ObjectRef::Key(key) => key,
    ObjectRef::Foreign => {
      gl_error(id, INVALID_OPERATION);
      return Ok(());
    }
  };
  let _ = host::with_engine(id, |engine| {
    if offset == 0 && size < 0 {
      engine.bind_buffer_base(target, index, key);
    } else {
      engine.bind_buffer_range(target, index, key, offset, size);
    }
  });
  Ok(())
}

fn forget_buffers(id: u64, keys: Vec<u64>) {
  for key in keys {
    host::forget(id, KIND_BUFFER, key);
  }
}

fn gl_error(id: u64, error: u32) {
  let _ = host::with_engine(id, |engine| engine.set_error(error));
}

fn clampf(value: f64) -> f32 {
  if !value.is_finite() {
    return 0.0;
  }
  (value as f32).clamp(0.0, 1.0)
}

fn byte_size(number: f64) -> Result<usize, bool> {
  if !number.is_finite() {
    return Err(true);
  }
  if number < 0.0 || number > MAX_BYTES {
    return Err(false);
  }
  Ok(number.trunc() as usize)
}

fn usage_ok(webgl2: bool, usage: u32) -> bool {
  matches!(usage, 0x88E0 | 0x88E4 | 0x88E8)
    || webgl2
      && matches!(usage, 0x88E1 | 0x88E2 | 0x88E5 | 0x88E6 | 0x88E9 | 0x88EA)
}

/// The element type of a pixel `ArrayBufferView`. `None` for null.
fn pixel_view(value: v8::Local<v8::Value>) -> Option<PixelView> {
  if value.is_null_or_undefined() {
    return None;
  }
  Some(if value.is_int8_array() {
    PixelView::Int8
  } else if value.is_uint8_array() || value.is_uint8_clamped_array() {
    PixelView::Uint8
  } else if value.is_int16_array() {
    PixelView::Int16
  } else if value.is_uint16_array() {
    PixelView::Uint16
  } else if value.is_int32_array() {
    PixelView::Int32
  } else if value.is_uint32_array() {
    PixelView::Uint32
  } else if value.is_float32_array() {
    PixelView::Float32
  } else {
    PixelView::Other
  })
}

fn pixels_bytes(
  scope: &mut v8::PinScope,
  pixels: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  if pixels.is_null_or_undefined() {
    return Ok(Vec::new());
  }
  host::copy_source(scope, pixels)
}

fn wrong_arity(name: &str) -> OpError {
  OpError::type_(format!(
    "{name} was called with the wrong number of arguments"
  ))
}

/// WebIDL selects the source overload only for a `TexImageSource`. A plain
/// object is `TypeError`, and this does not read `width` or `height`. `null`
/// is `INVALID_VALUE` before this runs.
fn foreign_source(name: &str) -> OpError {
  OpError::type_(format!(
    "{name} source is not an OffscreenCanvas, a window surface, an ImageData, an ImageBitmap, or a VideoFrame"
  ))
}

/// Unpremultiplied RGBA8. Row 0 is the top of the bitmap.
struct CanvasTexels {
  width: u32,
  height: u32,
  space: ColorSpace,
  bytes: Vec<u8>,
}

struct CanvasUpload {
  sub: bool,
  target: u32,
  level: i32,
  offset: [i32; 2],
  size: [i32; 2],
  /// `Some((z, depth))` selects `texImage3D` or `texSubImage3D`.
  depth: Option<(i32, i32)>,
  encoding: TexEncoding,
  texels: CanvasTexels,
}

fn canvas_size(width: u32, height: u32) -> Option<[i32; 2]> {
  Some([i32::try_from(width).ok()?, i32::try_from(height).ok()?])
}

fn bitmap_edge(value: f64) -> u32 {
  if value.is_finite() && value > 0.0 {
    value as u32
  } else {
    0
  }
}

/// A canvas, an `ImageData`, an `ImageBitmap`, or a `VideoFrame`. `None`
/// when `value` is none of those. This does not read `width` or `height`.
fn source_texels(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<CanvasTexels>, OpError> {
  if let Some(texels) = canvas_texels(scope, value)? {
    return Ok(Some(texels));
  }
  image_texels(scope, value)
}

/// `None` when `value` is not a canvas. A detached canvas and an open layer
/// fail before any upload. A WebGL canvas copies its drawing buffer.
fn canvas_texels(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<CanvasTexels>, OpError> {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Ok(None);
  };
  if let Some(host) = unsafe {
    yuzuko_core::op::host_ref::<yuzuko_window::OffscreenCanvas>(scope, object)
  } {
    let canvas = host.get();
    if canvas.is_detached() {
      return Err(OpError::dom(
        "InvalidStateError",
        "The canvas has been transferred",
      ));
    }
  }
  let Some((id, width, height)) = yuzuko_window::offscreen_canvas(scope, value)
  else {
    return Ok(None);
  };
  if yuzuko_window::canvas_layers_open(id) {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has an open layer",
    ));
  }
  if let Some(texels) = webgl_drawing_texels(id) {
    return Ok(Some(texels));
  }
  match yuzuko_window::webgpu_canvas_image(id) {
    yuzuko_window::GpuCanvasImage::Ready(snapshot) => {
      return Ok(Some(texels_from_snapshot(snapshot)));
    }
    yuzuko_window::GpuCanvasImage::Unavailable => {
      return Err(OpError::dom(
        "InvalidStateError",
        "The canvas has no pixels",
      ));
    }
    yuzuko_window::GpuCanvasImage::Absent => {}
  }
  if let Some(snapshot) = yuzuko_window::snapshot_canvas(id) {
    return Ok(Some(texels_from_snapshot(snapshot)));
  }
  let width = bitmap_edge(width);
  let height = bitmap_edge(height);
  let len = (width as usize)
    .checked_mul(height as usize)
    .and_then(|count| count.checked_mul(4))
    .unwrap_or(0);
  Ok(Some(CanvasTexels {
    width,
    height,
    space: ColorSpace::Srgb,
    bytes: vec![0u8; len],
  }))
}

fn texels_from_snapshot(
  snapshot: yuzuko_window::CanvasSnapshot,
) -> CanvasTexels {
  let space = if snapshot.display_p3 {
    ColorSpace::DisplayP3
  } else {
    ColorSpace::Srgb
  };
  let expected = (snapshot.width as usize)
    .saturating_mul(snapshot.height as usize)
    .saturating_mul(4);
  let bytes = if snapshot.float16 {
    let quant = crate::texture::rgba16f_to_unorm8(&snapshot.bytes);
    if quant.len() == expected {
      quant
    } else {
      vec![0u8; expected]
    }
  } else if snapshot.bytes.len() == expected {
    snapshot.bytes
  } else {
    vec![0u8; expected]
  };
  CanvasTexels {
    width: snapshot.width,
    height: snapshot.height,
    space,
    bytes,
  }
}

fn image_texels(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<CanvasTexels>, OpError> {
  if yuzuko_core::brand::has(scope, value, "ImageBitmap") {
    return bitmap_texels(scope, value).map(Some);
  }
  if yuzuko_core::brand::has(scope, value, "ImageData") {
    return image_data_texels(scope, value).map(Some);
  }
  if yuzuko_core::brand::has(scope, value, "VideoFrame") {
    return match yuzuko_image::frame_pixels(scope, value) {
      yuzuko_image::FramePixels::Ready(raster) => {
        Ok(Some(texels_from_raster(raster)))
      }
      yuzuko_image::FramePixels::Closed
      | yuzuko_image::FramePixels::NotFrame => {
        Err(OpError::dom("InvalidStateError", "The frame is closed"))
      }
    };
  }
  Ok(None)
}

fn bitmap_texels(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<CanvasTexels, OpError> {
  let object =
    v8::Local::<v8::Object>::try_from(value).map_err(|_| detached_image())?;
  let host = unsafe {
    yuzuko_core::op::host_ref::<yuzuko_image::ImageBitmap>(scope, object)
  }
  .ok_or_else(detached_image)?;
  let bitmap = host.get();
  if bitmap.is_detached() {
    return Err(detached_image());
  }
  let raster = bitmap.copy_raster().ok_or_else(detached_image)?;
  Ok(texels_from_raster(raster))
}

fn image_data_texels(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<CanvasTexels, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
    OpError::dom("InvalidStateError", "ImageData data is detached")
  })?;
  let host = unsafe {
    yuzuko_core::op::host_ref::<yuzuko_image::ImageData>(scope, object)
  }
  .ok_or_else(|| {
    OpError::dom("InvalidStateError", "ImageData data is detached")
  })?;
  host.get().snapshot(scope).map(texels_from_raster)
}

fn detached_image() -> OpError {
  OpError::dom("InvalidStateError", "The image is detached")
}

fn texels_from_raster(mut raster: yuzuko_image::Raster) -> CanvasTexels {
  if raster.premultiplied {
    yuzuko_image::unpremultiply(&mut raster);
  }
  let space = match raster.color_space {
    yuzuko_image::ColorSpace::Srgb => ColorSpace::Srgb,
    yuzuko_image::ColorSpace::DisplayP3 => ColorSpace::DisplayP3,
  };
  let expected = (raster.width as usize)
    .saturating_mul(raster.height as usize)
    .saturating_mul(4);
  let bytes = if raster.format == yuzuko_image::SampleFormat::Float16 {
    let quant = crate::texture::rgba16f_to_unorm8(&raster.bytes);
    if quant.len() == expected {
      quant
    } else {
      vec![0u8; expected]
    }
  } else if raster.bytes.len() == expected {
    raster.bytes
  } else {
    vec![0u8; expected]
  };
  CanvasTexels {
    width: raster.width,
    height: raster.height,
    space,
    bytes,
  }
}

/// The drawing buffer for `drawImage` and the other canvas copies.
/// `Absent` when this id has no WebGL context.
pub(crate) fn canvas_image(id: u64) -> yuzuko_window::GpuCanvasImage {
  let known = host::with_engine(id, |engine| (engine.width, engine.height));
  let Some((width, height)) = known else {
    return yuzuko_window::GpuCanvasImage::Absent;
  };
  if !yuzuko_image::within_limits(width, height) {
    return yuzuko_window::GpuCanvasImage::Unavailable;
  }
  let Some(texels) = webgl_drawing_texels(id) else {
    return yuzuko_window::GpuCanvasImage::Absent;
  };
  yuzuko_window::GpuCanvasImage::Ready(yuzuko_window::CanvasSnapshot {
    width: texels.width,
    height: texels.height,
    display_p3: texels.space == ColorSpace::DisplayP3,
    float16: false,
    bytes: texels.bytes,
  })
}

/// The default framebuffer as a top-first, straight-alpha bitmap.
///
/// The color texture stores window y 0 in row 0, which is the bottom of the
/// canvas. Texel sources keep the top row first. The copy does not present
/// the canvas. `alpha: false` reports alpha 1, matching `readPixels`.
fn webgl_drawing_texels(id: u64) -> Option<CanvasTexels> {
  host::with_engine(id, |engine| {
    let width = engine.width;
    let height = engine.height;
    let space = engine.drawing_buffer_color_space;
    let premul = engine.attrs.premultiplied_alpha;
    let opaque = !engine.attrs.alpha;
    let len = (width as usize)
      .saturating_mul(height as usize)
      .saturating_mul(4);
    let mut bytes = engine
      .copy_default_color()
      .filter(|pixels| pixels.len() == len)
      .unwrap_or_else(|| vec![0u8; len]);
    top_first_straight(&mut bytes, width, opaque, premul);
    CanvasTexels {
      width,
      height,
      space,
      bytes,
    }
  })
}

/// Turns the stored color rows into a top-first, straight-alpha bitmap.
fn top_first_straight(
  bytes: &mut [u8],
  width: u32,
  opaque: bool,
  premul: bool,
) {
  flip_rows(bytes, width);
  if opaque {
    for pixel in bytes.as_chunks_mut::<4>().0 {
      pixel[3] = 255;
    }
  }
  if premul {
    unpremultiply_rgba8(bytes);
  }
}

/// [`canvas_image`] with the color texture read back after the call returns.
pub(crate) fn canvas_later(id: u64) -> yuzuko_window::GpuCanvasLater {
  use yuzuko_window::{CanvasSnapshot, GpuCanvasLater, Later};
  let later = host::with_engine(id, |engine| {
    let (width, height) = engine.drawing_size();
    if !yuzuko_image::within_limits(width, height) {
      return None;
    }
    let display_p3 = engine.drawing_buffer_color_space == ColorSpace::DisplayP3;
    let premul = engine.attrs.premultiplied_alpha;
    let opaque = !engine.attrs.alpha;
    let len = (width as usize).saturating_mul(height as usize) * 4;
    let finish = move |pixels: Option<Vec<u8>>| {
      let mut bytes = pixels
        .filter(|pixels| pixels.len() == len)
        .unwrap_or_else(|| vec![0u8; len]);
      top_first_straight(&mut bytes, width, opaque, premul);
      Some(CanvasSnapshot {
        width,
        height,
        display_p3,
        float16: false,
        bytes,
      })
    };
    Some(match engine.default_color() {
      Some((device, queue, texture)) if len > 0 => {
        Later::read_texture(&device, &queue, &texture, 4, finish)
      }
      _ => Later::new(move || finish(None)),
    })
  });
  match later {
    Some(Some(later)) => GpuCanvasLater::Later(later),
    Some(None) => GpuCanvasLater::Unavailable,
    None => GpuCanvasLater::Absent,
  }
}

/// Swaps rows so the last stored row becomes row 0.
fn flip_rows(bytes: &mut [u8], width: u32) {
  let row = (width as usize).saturating_mul(4);
  if row == 0 {
    return;
  }
  let height = bytes.len() / row;
  let usable = height.saturating_mul(row);
  let rows = &mut bytes[..usable];
  let mut temp = vec![0u8; row];
  for index in 0..height / 2 {
    let top = index * row;
    let bottom = (height - 1 - index) * row;
    temp.copy_from_slice(&rows[top..top + row]);
    rows.copy_within(bottom..bottom + row, top);
    rows[bottom..bottom + row].copy_from_slice(&temp);
  }
}

fn unpremultiply_rgba8(bytes: &mut [u8]) {
  for pixel in bytes.as_chunks_mut::<4>().0 {
    let alpha = pixel[3];
    if alpha == 255 {
      continue;
    }
    for channel in &mut pixel[..3] {
      *channel = if alpha == 0 {
        0
      } else {
        ((u16::from(*channel) * 255 + u16::from(alpha) / 2) / u16::from(alpha))
          .min(255) as u8
      };
    }
  }
}

fn pack_canvas_format(rgba: &[u8], format: u32) -> Option<Vec<u8>> {
  if !rgba.len().is_multiple_of(4) {
    return None;
  }
  match format {
    RGBA => Some(rgba.to_vec()),
    RGB => {
      let mut out = Vec::with_capacity(rgba.len() / 4 * 3);
      for pixel in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&pixel[..3]);
      }
      Some(out)
    }
    ALPHA => Some(rgba.iter().skip(3).step_by(4).copied().collect()),
    LUMINANCE => Some(rgba.iter().step_by(4).copied().collect()),
    LUMINANCE_ALPHA => {
      let mut out = Vec::with_capacity(rgba.len() / 2);
      for pixel in rgba.as_chunks::<4>().0 {
        out.push(pixel[0]);
        out.push(pixel[3]);
      }
      Some(out)
    }
    _ => None,
  }
}

/// Uploads a canvas through the unsigned-byte path. Alignment and row length
/// stay ignored, and the source width is the row length so a sub-rectangle
/// can use skip pixels and skip rows.
fn upload_canvas(id: u64, mut upload: CanvasUpload) {
  if upload.encoding.type_ != UNSIGNED_BYTE {
    gl_error(id, INVALID_OPERATION);
    return;
  }
  let _ = host::with_engine(id, |engine| {
    if engine.unpack_colorspace != 0 {
      crate::color::convert_rgba8(
        &mut upload.texels.bytes,
        upload.texels.space,
        engine.unpack_color_space,
      );
    }
    let Some(packed) =
      pack_canvas_format(&upload.texels.bytes, upload.encoding.format)
    else {
      engine.set_error(INVALID_OPERATION);
      return;
    };
    let alignment = engine.draw.unpack_alignment;
    let row_length = engine.draw.unpack_row_length;
    let skip_images = engine.draw.unpack_skip_images;
    engine.draw.unpack_alignment = 1;
    engine.draw.unpack_row_length = upload.texels.width;
    engine.draw.unpack_skip_images = 0;
    if let Some((z, depth)) = upload.depth {
      let offset = [upload.offset[0], upload.offset[1], z];
      let size = [upload.size[0], upload.size[1], depth];
      if upload.sub {
        engine.tex_sub_image_3d_encoded(
          upload.target,
          upload.level,
          offset,
          size,
          upload.encoding,
          &packed,
        );
      } else {
        engine.tex_image_3d_encoded(
          upload.target,
          upload.level,
          size,
          upload.encoding,
          &packed,
        );
      }
    } else if upload.sub {
      engine.tex_sub_image_2d_encoded(
        upload.target,
        upload.level,
        upload.offset,
        upload.size,
        upload.encoding,
        &packed,
      );
    } else {
      engine.tex_image_2d_encoded(
        upload.target,
        upload.level,
        upload.size,
        upload.encoding,
        &packed,
      );
    }
    engine.draw.unpack_alignment = alignment;
    engine.draw.unpack_row_length = row_length;
    engine.draw.unpack_skip_images = skip_images;
  });
}

fn read_i32_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<i32>, OpError> {
  read_i32_values(scope, value, "The uniform value is not a sequence")
}

fn read_i32_values(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  message: &str,
) -> Result<Vec<i32>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(message))?;
  let length = sequence_length(scope, object)?;
  let mut values = Vec::with_capacity(length);
  for index in 0..length {
    let item = index_value(scope, object, index as u32)?;
    values.push(i32::from_v8(scope, item)?);
  }
  Ok(values)
}

fn read_f32_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<f32>, OpError> {
  read_numbered(scope, value, "The uniform value is not a sequence")
}

fn read_numbered(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  message: &str,
) -> Result<Vec<f32>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(message))?;
  let length = sequence_length(scope, object)?;
  let mut values = Vec::with_capacity(length);
  for index in 0..length {
    let item = index_value(scope, object, index as u32)?;
    values.push(f64::from_v8(scope, item)? as f32);
  }
  Ok(values)
}

fn read_u32_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u32>, OpError> {
  read_u32_list(scope, value, "Expected a sequence of GLenum")
}

fn read_u32_list(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  message: &str,
) -> Result<Vec<u32>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(message))?;
  let length = sequence_length(scope, object)?;
  let mut values = Vec::with_capacity(length);
  for index in 0..length {
    let item = index_value(scope, object, index as u32)?;
    values.push(u32::from_v8(scope, item)?);
  }
  Ok(values)
}

fn read_string_sequence(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<String>, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("Expected a sequence of DOMString"))?;
  let length = sequence_length(scope, object)?;
  let mut values = Vec::with_capacity(length);
  for index in 0..length {
    let item = index_value(scope, object, index as u32)?;
    values.push(String::from_v8(scope, item)?);
  }
  Ok(values)
}

fn sequence_length(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<usize, OpError> {
  let key = v8::String::new(scope, "length")
    .ok_or_else(|| OpError::type_("The sequence is not readable"))?;
  let length = property(scope, object, key.into())?;
  let length = f64::from_v8(scope, length)?;
  if !length.is_finite() || !(0.0..=1_048_576.0).contains(&length) {
    return Err(OpError::type_("The sequence is too large"));
  }
  Ok(length.trunc() as usize)
}

fn property<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  key: v8::Local<v8::Value>,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let object = yuzuko_core::op::root(scope, object);
  let captured = {
    v8::tc_scope!(let tc, scope);
    match object.get(tc, key) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => Err(match tc.exception() {
        Some(thrown) => OpError::thrown(tc, thrown),
        None => OpError::type_("The value is not readable"),
      }),
    }
  };
  captured.map(|value| v8::Local::new(scope, &value))
}

fn index_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  index: u32,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let object = yuzuko_core::op::root(scope, object);
  let captured = {
    v8::tc_scope!(let tc, scope);
    match object.get_index(tc, index) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => match tc.exception() {
        Some(thrown) => Err(OpError::thrown(tc, thrown)),
        None => {
          let missing: v8::Local<v8::Value> = v8::undefined(tc).into();
          Ok(v8::Global::new(tc, missing))
        }
      },
    }
  };
  captured.map(|value| v8::Local::new(scope, &value))
}

fn data_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: bool,
) {
  data(scope, object, name, v8::Boolean::new(scope, value).into());
}

fn data_str(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let Some(text) = v8::String::new(scope, value) else {
    return;
  };
  data(scope, object, name, text.into());
}

fn data(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let _ = object.create_data_property(scope, key.into(), value);
}

fn js_value(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> Js {
  Js(v8::Global::new(scope, value))
}

fn js_bool(scope: &mut v8::PinScope, value: bool) -> Js {
  js_value(scope, v8::Boolean::new(scope, value).into())
}

fn js_i32(scope: &mut v8::PinScope, value: i32) -> Js {
  js_value(scope, v8::Integer::new(scope, value).into())
}

fn js_u32(scope: &mut v8::PinScope, value: u32) -> Js {
  js_value(scope, v8::Number::new(scope, f64::from(value)).into())
}

fn js_f64(scope: &mut v8::PinScope, value: f64) -> Js {
  js_value(scope, v8::Number::new(scope, value).into())
}

fn js_str(scope: &mut v8::PinScope, text: &str) -> Js {
  v8::String::new(scope, text)
    .map(|value| js_value(scope, value.into()))
    .unwrap_or_else(|| Js::null(scope))
}

fn js_bools(scope: &mut v8::PinScope, values: &[bool]) -> Js {
  let array = v8::Array::new(scope, values.len() as i32);
  for (index, value) in values.iter().copied().enumerate() {
    yuzuko_core::define_element(
      scope,
      array.into(),
      index as u32,
      v8::Boolean::new(scope, value).into(),
    );
  }
  js_value(scope, array.into())
}

fn js_u32s(scope: &mut v8::PinScope, values: &[u32]) -> Js {
  let mut bytes = Vec::with_capacity(values.len() * 4);
  for value in values {
    bytes.extend_from_slice(&value.to_le_bytes());
  }
  let buffer = yuzuko_core::array_buffer(scope, bytes);
  let view = v8::Uint32Array::new(scope, buffer, 0, values.len())
    .map(v8::Local::<v8::Value>::from)
    .unwrap_or_else(|| v8::null(scope).into());
  js_value(scope, view)
}

fn js_i32s(scope: &mut v8::PinScope, values: &[i32]) -> Js {
  let mut bytes = Vec::with_capacity(values.len() * 4);
  for value in values {
    bytes.extend_from_slice(&value.to_le_bytes());
  }
  let buffer = yuzuko_core::array_buffer(scope, bytes);
  let view = v8::Int32Array::new(scope, buffer, 0, values.len())
    .map(v8::Local::<v8::Value>::from)
    .unwrap_or_else(|| v8::null(scope).into());
  js_value(scope, view)
}

fn js_f32s(scope: &mut v8::PinScope, values: &[f32]) -> Js {
  let mut bytes = Vec::with_capacity(values.len() * 4);
  for value in values {
    bytes.extend_from_slice(&value.to_le_bytes());
  }
  match yuzuko_core::float32_array(scope, bytes) {
    Some(view) => js_value(scope, view.into()),
    None => Js::null(scope),
  }
}

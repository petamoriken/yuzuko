//! WebGL object brands. Each name is its own cppgc type.

use yuzuko_macros::op;

macro_rules! gl_objects {
  ($($name:ident => $js:literal, $cname:literal);* $(;)?) => {$(
    pub(crate) struct $name {
      pub(crate) canvas: u64,
      pub(crate) key: u64,
    }

    unsafe impl v8::cppgc::GarbageCollected for $name {
      fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

      fn get_name(&self) -> &'static std::ffi::CStr {
        $cname
      }
    }

    #[op(name = $js)]
    impl $name {}

    impl GlName for $name {
      fn parts(&self) -> (u64, u64) {
        (self.canvas, self.key)
      }
    }
  )*};
}

pub(crate) trait GlName {
  fn parts(&self) -> (u64, u64);
}

gl_objects! {
  WebGLBuffer => "WebGLBuffer", c"WebGLBuffer";
  WebGLTexture => "WebGLTexture", c"WebGLTexture";
  WebGLProgram => "WebGLProgram", c"WebGLProgram";
  WebGLShader => "WebGLShader", c"WebGLShader";
  WebGLFramebuffer => "WebGLFramebuffer", c"WebGLFramebuffer";
  WebGLRenderbuffer => "WebGLRenderbuffer", c"WebGLRenderbuffer";
  WebGLUniformLocation => "WebGLUniformLocation", c"WebGLUniformLocation";
  WebGLVertexArrayObject => "WebGLVertexArrayObject", c"WebGLVertexArrayObject";
  WebGLVertexArrayObjectOES => "WebGLVertexArrayObjectOES", c"WebGLVertexArrayObjectOES";
}

pub(crate) const KIND_BUFFER: u8 = 1;
pub(crate) const KIND_TEXTURE: u8 = 2;
pub(crate) const KIND_PROGRAM: u8 = 3;
pub(crate) const KIND_SHADER: u8 = 4;
pub(crate) const KIND_FRAMEBUFFER: u8 = 5;
pub(crate) const KIND_RENDERBUFFER: u8 = 6;
pub(crate) const KIND_VERTEX_ARRAY: u8 = 7;

pub(crate) fn install(scope: &mut v8::PinScope) {
  WebGLBuffer::install(scope);
  WebGLTexture::install(scope);
  WebGLProgram::install(scope);
  WebGLShader::install(scope);
  WebGLFramebuffer::install(scope);
  WebGLRenderbuffer::install(scope);
  WebGLUniformLocation::install(scope);
  WebGLVertexArrayObject::install(scope);
  WebGLVertexArrayObjectOES::install(scope);
  WebGLActiveInfo::install(scope);
  WebGLShaderPrecisionFormat::install(scope);
}

pub(crate) struct WebGLActiveInfo {
  name: String,
  size: i32,
  type_: u32,
}

unsafe impl v8::cppgc::GarbageCollected for WebGLActiveInfo {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WebGLActiveInfo"
  }
}

impl WebGLActiveInfo {
  pub(crate) fn new(name: String, size: i32, type_: u32) -> Self {
    Self { name, size, type_ }
  }
}

#[op(name = "WebGLActiveInfo")]
impl WebGLActiveInfo {
  #[getter]
  fn name(&self) -> String {
    self.name.clone()
  }

  #[getter]
  fn size(&self) -> i32 {
    self.size
  }

  #[getter]
  #[rename("type")]
  fn type_(&self) -> u32 {
    self.type_
  }
}

pub(crate) struct WebGLShaderPrecisionFormat {
  range_min: i32,
  range_max: i32,
  precision: i32,
}

unsafe impl v8::cppgc::GarbageCollected for WebGLShaderPrecisionFormat {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WebGLShaderPrecisionFormat"
  }
}

impl WebGLShaderPrecisionFormat {
  pub(crate) fn new(range_min: i32, range_max: i32, precision: i32) -> Self {
    Self {
      range_min,
      range_max,
      precision,
    }
  }
}

#[op(name = "WebGLShaderPrecisionFormat")]
impl WebGLShaderPrecisionFormat {
  #[getter]
  fn range_min(&self) -> i32 {
    self.range_min
  }

  #[getter]
  fn range_max(&self) -> i32 {
    self.range_max
  }

  #[getter]
  fn precision(&self) -> i32 {
    self.precision
  }
}

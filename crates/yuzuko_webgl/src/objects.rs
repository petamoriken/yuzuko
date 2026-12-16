//! WebGL object brands. Each name is its own cppgc type.
//!
//! `WebGLBuffer` and the other named objects inherit `WebGLObject`.
//! `WebGLUniformLocation`, `WebGLActiveInfo`, `WebGLShaderPrecisionFormat`,
//! and `WebGLVertexArrayObjectOES` do not.

use std::cell::RefCell;

use yuzuko_core::op::{FromV8, OpError};
use yuzuko_macros::op;

#[repr(C)]
pub(crate) struct WebGLObject {
  label: RefCell<String>,
}

unsafe impl v8::cppgc::GarbageCollected for WebGLObject {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WebGLObject"
  }
}

impl WebGLObject {
  pub(crate) fn new() -> Self {
    Self {
      label: RefCell::new(String::new()),
    }
  }
}

#[op(name = "WebGLObject")]
impl WebGLObject {
  #[getter]
  fn label(&self) -> String {
    self.label.borrow().clone()
  }

  /// `USVString`: `ToString`, then unpaired surrogates become U+FFFD.
  #[setter]
  fn label(
    &self,
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let text = String::from_v8(scope, value)?;
    *self.label.borrow_mut() = text;
    Ok(())
  }
}

macro_rules! gl_named {
  ($($name:ident => $js:literal, $cname:literal);* $(;)?) => {$(
    #[repr(C)]
    pub(crate) struct $name {
      base: WebGLObject,
      pub(crate) canvas: u64,
      pub(crate) key: u64,
      epoch: u64,
    }

    unsafe impl v8::cppgc::GarbageCollected for $name {
      fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
        v8::cppgc::GarbageCollected::trace(&self.base, visitor);
      }

      fn get_name(&self) -> &'static std::ffi::CStr {
        $cname
      }
    }

    #[op(name = $js, inherit = WebGLObject)]
    impl $name {}

    impl $name {
      pub(crate) fn new(canvas: u64, key: u64) -> Self {
        Self {
          base: WebGLObject::new(),
          canvas,
          key,
          epoch: crate::epoch::current(canvas),
        }
      }
    }

    impl GlName for $name {
      fn parts(&self) -> (u64, u64) {
        (self.canvas, self.key)
      }

      fn epoch(&self) -> u64 {
        self.epoch
      }
    }
  )*};
}

macro_rules! gl_plain {
  ($($name:ident => $js:literal, $cname:literal);* $(;)?) => {$(
    pub(crate) struct $name {
      pub(crate) canvas: u64,
      pub(crate) key: u64,
      epoch: u64,
    }

    unsafe impl v8::cppgc::GarbageCollected for $name {
      fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

      fn get_name(&self) -> &'static std::ffi::CStr {
        $cname
      }
    }

    #[op(name = $js)]
    impl $name {}

    impl $name {
      pub(crate) fn new(canvas: u64, key: u64) -> Self {
        Self {
          canvas,
          key,
          epoch: crate::epoch::current(canvas),
        }
      }
    }

    impl GlName for $name {
      fn parts(&self) -> (u64, u64) {
        (self.canvas, self.key)
      }

      fn epoch(&self) -> u64 {
        self.epoch
      }
    }
  )*};
}

pub(crate) trait GlName {
  fn parts(&self) -> (u64, u64);
  /// Context generation captured when the name was created.
  fn epoch(&self) -> u64;
}

gl_named! {
  WebGLBuffer => "WebGLBuffer", c"WebGLBuffer";
  WebGLTexture => "WebGLTexture", c"WebGLTexture";
  WebGLProgram => "WebGLProgram", c"WebGLProgram";
  WebGLShader => "WebGLShader", c"WebGLShader";
  WebGLFramebuffer => "WebGLFramebuffer", c"WebGLFramebuffer";
  WebGLRenderbuffer => "WebGLRenderbuffer", c"WebGLRenderbuffer";
  WebGLVertexArrayObject => "WebGLVertexArrayObject", c"WebGLVertexArrayObject";
  WebGLSampler => "WebGLSampler", c"WebGLSampler";
  WebGLSync => "WebGLSync", c"WebGLSync";
  WebGLQuery => "WebGLQuery", c"WebGLQuery";
  WebGLTransformFeedback => "WebGLTransformFeedback", c"WebGLTransformFeedback";
}

gl_plain! {
  WebGLUniformLocation => "WebGLUniformLocation", c"WebGLUniformLocation";
  WebGLVertexArrayObjectOES => "WebGLVertexArrayObjectOES", c"WebGLVertexArrayObjectOES";
}

pub(crate) const KIND_BUFFER: u8 = 1;
pub(crate) const KIND_TEXTURE: u8 = 2;
pub(crate) const KIND_PROGRAM: u8 = 3;
pub(crate) const KIND_SHADER: u8 = 4;
pub(crate) const KIND_FRAMEBUFFER: u8 = 5;
pub(crate) const KIND_RENDERBUFFER: u8 = 6;
pub(crate) const KIND_VERTEX_ARRAY: u8 = 7;
pub(crate) const KIND_SAMPLER: u8 = 8;
pub(crate) const KIND_SYNC: u8 = 9;
pub(crate) const KIND_QUERY: u8 = 10;
pub(crate) const KIND_TRANSFORM_FEEDBACK: u8 = 11;

pub(crate) fn install(scope: &mut v8::PinScope) {
  WebGLObject::install(scope);
  WebGLBuffer::install(scope);
  WebGLTexture::install(scope);
  WebGLProgram::install(scope);
  WebGLShader::install(scope);
  WebGLFramebuffer::install(scope);
  WebGLRenderbuffer::install(scope);
  WebGLVertexArrayObject::install(scope);
  WebGLQuery::install(scope);
  WebGLSampler::install(scope);
  WebGLSync::install(scope);
  WebGLTransformFeedback::install(scope);
  WebGLContextEvent::install(scope);
  WebGLUniformLocation::install(scope);
  WebGLVertexArrayObjectOES::install(scope);
  WebGLActiveInfo::install(scope);
  WebGLShaderPrecisionFormat::install(scope);
}

/// `WebGLContextEvent`. A host loss or restore is trusted and has an empty
/// `statusMessage`. A script constructor is untrusted.
#[repr(C)]
pub(crate) struct WebGLContextEvent {
  base: yuzuko_dom::Event,
  status_message: String,
}

unsafe impl v8::cppgc::GarbageCollected for WebGLContextEvent {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WebGLContextEvent"
  }
}

impl WebGLContextEvent {
  pub(crate) fn trusted(type_name: &str, cancelable: bool) -> Self {
    Self {
      base: yuzuko_dom::Event::new(type_name, false, cancelable, false, true),
      status_message: String::new(),
    }
  }
}

#[op(inherit = yuzuko_dom::Event, name = "WebGLContextEvent")]
impl WebGLContextEvent {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let base = yuzuko_dom::Event::from_args(scope, args, false)?;
    Ok(Self {
      base,
      status_message: status_message(scope, args)?,
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    let _ = self;
    yuzuko_dom::define_is_trusted(scope, object);
  }

  #[getter]
  fn status_message(&self) -> String {
    self.status_message.clone()
  }
}

fn status_message(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  if args.length() < 2 {
    return Ok(String::new());
  }
  let value = args.get(1);
  if value.is_null_or_undefined() {
    return Ok(String::new());
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(
      "The provided value is not of type 'WebGLContextEventInit'",
    ));
  };
  match yuzuko_core::dictionary_member(scope, object, "statusMessage")? {
    None => Ok(String::new()),
    Some(value) => String::from_v8(scope, value),
  }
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

//! `WebGLRenderingContext` and `WebGL2RenderingContext`.
//!
//! The two classes are separate. A WebGL2 context is not a WebGL1 context.
//! Both are created by `getContext`. `new` throws.

use std::cell::{Cell, RefCell};

use yuzuko_core::op::{FromV8, Js, OpError};
use yuzuko_macros::op;
use yuzuko_window::{ContextKind, OffscreenCanvas};

use crate::binding;
use crate::engine::{Attrs, Engine};
use crate::host;

struct Requested {
  alpha: bool,
  depth: bool,
  stencil: bool,
  premultiplied_alpha: bool,
  preserve_drawing_buffer: bool,
  fail_if_major: bool,
}

impl Default for Requested {
  fn default() -> Self {
    Self {
      alpha: true,
      depth: true,
      stencil: false,
      premultiplied_alpha: true,
      preserve_drawing_buffer: false,
      fail_if_major: false,
    }
  }
}

macro_rules! context_type {
  ($name:ident, $cname:literal) => {
    pub(crate) struct $name {
      id: u64,
      canvas: RefCell<v8::TracedReference<v8::Object>>,
      lost_reported: Cell<bool>,
    }

    unsafe impl v8::cppgc::GarbageCollected for $name {
      fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
        if let Ok(canvas) = self.canvas.try_borrow() {
          visitor.trace(&*canvas);
        }
      }

      fn get_name(&self) -> &'static std::ffi::CStr {
        $cname
      }
    }

    impl $name {
      fn create(
        scope: &mut v8::PinScope,
        id: u64,
        canvas: v8::Local<v8::Object>,
      ) -> Self {
        Self {
          id,
          canvas: RefCell::new(yuzuko_core::op::traced(scope, canvas)),
          lost_reported: Cell::new(false),
        }
      }
    }
  };
}

context_type!(WebGLRenderingContext, c"WebGLRenderingContext");
context_type!(WebGL2RenderingContext, c"WebGL2RenderingContext");

macro_rules! context_impl {
  ($name:ident, $js:literal, $webgl2:tt, { $($extra:tt)* }) => {
    #[op(name = $js)]
    impl $name {
      #[getter]
      fn drawing_buffer_width(&self) -> u32 {
        binding::drawing_size(self.id).0
      }

      #[getter]
      fn drawing_buffer_height(&self) -> u32 {
        binding::drawing_size(self.id).1
      }

      #[getter]
      fn drawing_buffer_color_space(&self) -> String {
        binding::drawing_buffer_color_space(self.id)
      }

      #[setter]
      fn drawing_buffer_color_space(
        &self,
        value: String,
      ) -> Result<(), OpError> {
        binding::set_drawing_buffer_color_space(self.id, &value)
      }

      fn drawing_buffer_tone_mapping(
        &self,
        scope: &mut v8::PinScope,
        value: Option<v8::Local<v8::Value>>,
      ) -> Result<Js, OpError> {
        binding::drawing_buffer_tone_mapping(scope, self.id, value)
      }

      #[getter]
      fn drawing_buffer_format(&self) -> u32 {
        binding::drawing_buffer_format(self.id)
      }

      fn drawing_buffer_storage(
        &self,
        scope: &mut v8::PinScope,
        sized_format: u32,
        width: u32,
        height: u32,
      ) {
        let canvas = self.canvas.borrow();
        binding::drawing_buffer_storage(
          scope,
          self.id,
          &canvas,
          sized_format,
          width,
          height,
        );
      }

      #[getter]
      fn unpack_color_space(&self) -> String {
        binding::unpack_color_space(self.id)
      }

      #[setter]
      fn unpack_color_space(&self, value: String) -> Result<(), OpError> {
        binding::set_unpack_color_space(self.id, &value)
      }

      #[getter]
      fn canvas(&self, scope: &mut v8::PinScope) -> Js {
        let value = yuzuko_core::op::traced_local(scope, &self.canvas.borrow())
          .map(v8::Local::<v8::Value>::from)
          .unwrap_or_else(|| v8::null(scope).into());
        Js(v8::Global::new(scope, value))
      }

      fn get_context_attributes(&self, scope: &mut v8::PinScope) -> Js {
        binding::context_attributes(scope, self.id)
      }

      fn get_error(&self) -> u32 {
        host::take_error(self.id, &self.lost_reported)
      }

      fn is_context_lost(&self) -> bool {
        !host::alive(self.id)
      }

      fn is_enabled(&self, cap: u32) -> bool {
        binding::is_enabled(self.id, cap)
      }

      fn enable(&self, cap: u32) {
        binding::enable(self.id, cap);
      }

      fn disable(&self, cap: u32) {
        binding::disable(self.id, cap);
      }

      fn viewport(&self, x: i32, y: i32, width: i32, height: i32) {
        binding::viewport(self.id, x, y, width, height);
      }

      fn scissor(&self, x: i32, y: i32, width: i32, height: i32) {
        binding::scissor(self.id, x, y, width, height);
      }

      fn clear_color(&self, red: f64, green: f64, blue: f64, alpha: f64) {
        binding::clear_color(self.id, red, green, blue, alpha);
      }

      fn clear_depth(&self, depth: f64) {
        binding::clear_depth(self.id, depth);
      }

      fn clear_stencil(&self, stencil: i32) {
        binding::clear_stencil(self.id, stencil);
      }

      fn clear(&self, mask: u32) {
        binding::clear(self.id, mask);
      }

      fn color_mask(&self, red: bool, green: bool, blue: bool, alpha: bool) {
        binding::color_mask(self.id, red, green, blue, alpha);
      }

      fn finish(&self) {
        binding::finish(self.id);
      }

      fn flush(&self) {
        binding::flush(self.id);
      }

      fn create_buffer(&self, scope: &mut v8::PinScope) -> Js {
        binding::create_buffer(scope, self.id)
      }

      fn bind_buffer(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        buffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::bind_buffer(scope, self.id, target, buffer)
      }

      fn delete_buffer(
        &self,
        scope: &mut v8::PinScope,
        buffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::delete_buffer(scope, self.id, buffer)
      }

      fn is_buffer(
        &self,
        scope: &mut v8::PinScope,
        buffer: v8::Local<v8::Value>,
      ) -> bool {
        binding::is_buffer(scope, self.id, buffer)
      }

      #[length(3)]
      fn buffer_data(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::buffer_data(scope, self.id, $webgl2, args)
      }

      #[length(3)]
      fn buffer_sub_data(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::buffer_sub_data(scope, self.id, args)
      }

      fn create_shader(&self, scope: &mut v8::PinScope, type_: u32) -> Js {
        binding::create_shader(scope, self.id, type_)
      }

      fn shader_source(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
        source: String,
      ) -> Result<(), OpError> {
        binding::shader_source(scope, self.id, shader, source)
      }

      fn compile_shader(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::compile_shader(scope, self.id, shader)
      }

      fn get_shader_parameter(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
        pname: u32,
      ) -> Result<Js, OpError> {
        binding::shader_parameter(scope, self.id, shader, pname)
      }

      fn get_shader_info_log(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
      ) -> Result<String, OpError> {
        binding::shader_info_log(scope, self.id, shader)
      }

      fn delete_shader(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::delete_shader(scope, self.id, shader)
      }

      fn is_shader(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
      ) -> bool {
        binding::is_shader(scope, self.id, shader)
      }

      fn create_program(&self, scope: &mut v8::PinScope) -> Js {
        binding::create_program(scope, self.id)
      }

      fn attach_shader(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        shader: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::attach_shader(scope, self.id, program, shader)
      }

      fn detach_shader(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        shader: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::detach_shader(scope, self.id, program, shader)
      }

      fn bind_attrib_location(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        index: u32,
        name: String,
      ) -> Result<(), OpError> {
        binding::bind_attrib_location(scope, self.id, program, index, name)
      }

      fn link_program(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::link_program(scope, self.id, program)
      }

      fn use_program(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::use_program(scope, self.id, program)
      }

      fn delete_program(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::delete_program(scope, self.id, program)
      }

      fn is_program(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> bool {
        binding::is_program(scope, self.id, program)
      }

      fn get_program_parameter(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        pname: u32,
      ) -> Result<Js, OpError> {
        binding::program_parameter(scope, self.id, program, pname)
      }

      fn get_program_info_log(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> Result<String, OpError> {
        binding::program_info_log(scope, self.id, program)
      }

      fn get_attrib_location(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        name: String,
      ) -> Result<i32, OpError> {
        binding::attrib_location(scope, self.id, program, name)
      }

      fn get_uniform_location(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        name: String,
      ) -> Result<Js, OpError> {
        binding::uniform_location(scope, self.id, program, name)
      }

      fn get_active_attrib(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        index: u32,
      ) -> Result<Js, OpError> {
        binding::active_info(scope, self.id, program, index, false)
      }

      fn get_active_uniform(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        index: u32,
      ) -> Result<Js, OpError> {
        binding::active_info(scope, self.id, program, index, true)
      }

      fn get_attached_shaders(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> Result<Js, OpError> {
        binding::attached_shaders(scope, self.id, program)
      }

      fn uniform_1f(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: f64,
      ) -> Result<(), OpError> {
        binding::uniform_f(scope, self.id, location, &[x as f32])
      }

      fn uniform_2f(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: f64,
        y: f64,
      ) -> Result<(), OpError> {
        binding::uniform_f(scope, self.id, location, &[x as f32, y as f32])
      }

      fn uniform_3f(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: f64,
        y: f64,
        z: f64,
      ) -> Result<(), OpError> {
        binding::uniform_f(
          scope,
          self.id,
          location,
          &[x as f32, y as f32, z as f32],
        )
      }

      fn uniform_4f(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: f64,
        y: f64,
        z: f64,
        w: f64,
      ) -> Result<(), OpError> {
        binding::uniform_f(
          scope,
          self.id,
          location,
          &[x as f32, y as f32, z as f32, w as f32],
        )
      }

      fn uniform_1i(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: i32,
      ) -> Result<(), OpError> {
        binding::uniform_i(scope, self.id, location, &[x])
      }

      fn uniform_2i(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: i32,
        y: i32,
      ) -> Result<(), OpError> {
        binding::uniform_i(scope, self.id, location, &[x, y])
      }

      fn uniform_3i(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: i32,
        y: i32,
        z: i32,
      ) -> Result<(), OpError> {
        binding::uniform_i(scope, self.id, location, &[x, y, z])
      }

      fn uniform_4i(
        &self,
        scope: &mut v8::PinScope,
        location: v8::Local<v8::Value>,
        x: i32,
        y: i32,
        z: i32,
        w: i32,
      ) -> Result<(), OpError> {
        binding::uniform_i(scope, self.id, location, &[x, y, z, w])
      }

      #[length(2)]
      fn uniform_1iv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_iv(scope, self.id, args, 1)
      }

      #[length(2)]
      fn uniform_2iv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_iv(scope, self.id, args, 2)
      }

      #[length(2)]
      fn uniform_3iv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_iv(scope, self.id, args, 3)
      }

      #[length(2)]
      fn uniform_4iv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_iv(scope, self.id, args, 4)
      }

      #[length(2)]
      fn uniform_1fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_fv(scope, self.id, args, 1)
      }

      #[length(2)]
      fn uniform_2fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_fv(scope, self.id, args, 2)
      }

      #[length(2)]
      fn uniform_3fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_fv(scope, self.id, args, 3)
      }

      #[length(2)]
      fn uniform_4fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_fv(scope, self.id, args, 4)
      }

      #[length(3)]
      fn uniform_matrix_2fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_matrix(scope, self.id, args, 2, 2)
      }

      #[length(3)]
      fn uniform_matrix_3fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_matrix(scope, self.id, args, 3, 3)
      }

      #[length(3)]
      fn uniform_matrix_4fv(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::uniform_matrix(scope, self.id, args, 4, 4)
      }

      #[length(6)]
      fn vertex_attrib_pointer(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::vertex_attrib_pointer(
          self.id,
          u32::from_v8(scope, args.get(0))?,
          i32::from_v8(scope, args.get(1))?,
          u32::from_v8(scope, args.get(2))?,
          bool::from_v8(scope, args.get(3))?,
          i32::from_v8(scope, args.get(4))?,
          // `GLintptr` is a WebIDL `long long`. ToInt32 would wrap
          // `-8000000000` into a positive offset.
          yuzuko_core::modulo_i64(f64::from_v8(scope, args.get(5))?),
        );
        Ok(())
      }

      fn get_vertex_attrib(
        &self,
        scope: &mut v8::PinScope,
        index: u32,
        pname: u32,
      ) -> Js {
        binding::get_vertex_attrib(scope, self.id, index, pname)
      }

      fn get_vertex_attrib_offset(&self, index: u32, pname: u32) -> i32 {
        binding::get_vertex_attrib_offset(self.id, index, pname)
      }

      fn vertex_attrib_4f(&self, index: u32, x: f64, y: f64, z: f64, w: f64) {
        binding::vertex_attrib_4f(
          self.id,
          index,
          [x as f32, y as f32, z as f32, w as f32],
        );
      }

      fn enable_vertex_attrib_array(&self, index: u32) {
        binding::enable_vertex_attrib(self.id, index);
      }

      fn disable_vertex_attrib_array(&self, index: u32) {
        binding::disable_vertex_attrib(self.id, index);
      }

      fn draw_arrays(&self, mode: u32, first: i32, count: i32) {
        binding::draw_arrays(self.id, mode, first, count);
      }

      fn draw_elements(
        &self,
        mode: u32,
        count: i32,
        type_: u32,
        offset: i32,
      ) {
        binding::draw_elements(self.id, mode, count, type_, offset);
      }

      fn create_texture(&self, scope: &mut v8::PinScope) -> Js {
        binding::create_texture(scope, self.id)
      }

      fn bind_texture(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        texture: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::bind_texture(scope, self.id, target, texture)
      }

      fn delete_texture(
        &self,
        scope: &mut v8::PinScope,
        texture: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::delete_texture(scope, self.id, texture)
      }

      fn is_texture(
        &self,
        scope: &mut v8::PinScope,
        texture: v8::Local<v8::Value>,
      ) -> bool {
        binding::is_texture(scope, self.id, texture)
      }

      fn active_texture(&self, texture: u32) {
        binding::active_texture(self.id, texture);
      }

      fn tex_parameteri(&self, target: u32, pname: u32, param: i32) {
        binding::tex_parameteri(self.id, target, pname, param);
      }

      fn pixel_storei(&self, pname: u32, param: i32) {
        binding::pixel_storei(self.id, pname, param);
      }

      #[length(6)]
      #[rename("texImage2D")]
      fn tex_image_2d(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::tex_image_2d(scope, self.id, $webgl2, args)
      }

      #[length(7)]
      #[rename("texSubImage2D")]
      fn tex_sub_image_2d(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::tex_sub_image_2d(scope, self.id, args)
      }

      #[length(7)]
      #[rename("compressedTexImage2D")]
      fn compressed_tex_image_2d(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::compressed_tex_image_2d(scope, self.id, args)
      }

      #[length(8)]
      #[rename("compressedTexSubImage2D")]
      fn compressed_tex_sub_image_2d(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::compressed_tex_sub_image_2d(scope, self.id, args)
      }

      fn generate_mipmap(&self, target: u32) {
        binding::generate_mipmap(self.id, target);
      }

      fn blend_func(&self, src: u32, dst: u32) {
        binding::blend_func(self.id, src, dst);
      }

      fn blend_func_separate(
        &self,
        src_rgb: u32,
        dst_rgb: u32,
        src_alpha: u32,
        dst_alpha: u32,
      ) {
        binding::blend_func_separate(
          self.id, src_rgb, dst_rgb, src_alpha, dst_alpha,
        );
      }

      fn blend_equation(&self, mode: u32) {
        binding::blend_equation(self.id, mode);
      }

      fn blend_equation_separate(&self, mode_rgb: u32, mode_alpha: u32) {
        binding::blend_equation_separate(self.id, mode_rgb, mode_alpha);
      }

      fn blend_color(&self, red: f64, green: f64, blue: f64, alpha: f64) {
        binding::blend_color(self.id, red, green, blue, alpha);
      }

      fn depth_func(&self, func: u32) {
        binding::depth_func(self.id, func);
      }

      fn depth_mask(&self, flag: bool) {
        binding::depth_mask(self.id, flag);
      }

      fn stencil_func(&self, func: u32, reference: i32, mask: u32) {
        binding::stencil_func(self.id, func, reference, mask);
      }

      fn stencil_func_separate(
        &self,
        face: u32,
        func: u32,
        reference: i32,
        mask: u32,
      ) {
        binding::stencil_func_separate(self.id, face, func, reference, mask);
      }

      fn stencil_mask(&self, mask: u32) {
        binding::stencil_mask(self.id, mask);
      }

      fn stencil_mask_separate(&self, face: u32, mask: u32) {
        binding::stencil_mask_separate(self.id, face, mask);
      }

      fn stencil_op(&self, fail: u32, zfail: u32, zpass: u32) {
        binding::stencil_op(self.id, fail, zfail, zpass);
      }

      fn stencil_op_separate(
        &self,
        face: u32,
        fail: u32,
        zfail: u32,
        zpass: u32,
      ) {
        binding::stencil_op_separate(self.id, face, fail, zfail, zpass);
      }

      #[allow(clippy::too_many_arguments)]
      #[rename("copyTexImage2D")]
      fn copy_tex_image_2d(
        &self,
        target: u32,
        level: i32,
        internalformat: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        border: i32,
      ) {
        binding::copy_tex_image_2d(
          self.id,
          target,
          level,
          internalformat,
          [x, y],
          [width, height],
          border,
        );
      }

      #[allow(clippy::too_many_arguments)]
      #[rename("copyTexSubImage2D")]
      fn copy_tex_sub_image_2d(
        &self,
        target: u32,
        level: i32,
        xoffset: i32,
        yoffset: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
      ) {
        binding::copy_tex_sub_image_2d(
          self.id,
          target,
          level,
          [xoffset, yoffset],
          [x, y],
          [width, height],
        );
      }

      fn cull_face(&self, mode: u32) {
        binding::cull_face(self.id, mode);
      }

      fn front_face(&self, mode: u32) {
        binding::front_face(self.id, mode);
      }

      fn line_width(&self, width: f64) {
        binding::line_width(self.id, width);
      }

      fn create_framebuffer(&self, scope: &mut v8::PinScope) -> Js {
        binding::create_framebuffer(scope, self.id)
      }

      fn bind_framebuffer(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        framebuffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::bind_framebuffer(scope, self.id, target, framebuffer)
      }

      fn delete_framebuffer(
        &self,
        scope: &mut v8::PinScope,
        framebuffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::delete_framebuffer(scope, self.id, framebuffer)
      }

      fn is_framebuffer(
        &self,
        scope: &mut v8::PinScope,
        framebuffer: v8::Local<v8::Value>,
      ) -> bool {
        binding::is_framebuffer(scope, self.id, framebuffer)
      }

      #[rename("framebufferTexture2D")]
      fn framebuffer_texture_2d(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        attachment: u32,
        textarget: u32,
        texture: v8::Local<v8::Value>,
        level: i32,
      ) -> Result<(), OpError> {
        binding::framebuffer_texture_2d(
          scope,
          self.id,
          target,
          attachment,
          textarget,
          texture,
          level,
        )
      }

      fn framebuffer_renderbuffer(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        attachment: u32,
        renderbuffertarget: u32,
        renderbuffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::framebuffer_renderbuffer(
          scope,
          self.id,
          target,
          attachment,
          renderbuffertarget,
          renderbuffer,
        )
      }

      fn check_framebuffer_status(&self, target: u32) -> u32 {
        binding::check_framebuffer_status(self.id, target)
      }

      fn create_renderbuffer(&self, scope: &mut v8::PinScope) -> Js {
        binding::create_renderbuffer(scope, self.id)
      }

      fn bind_renderbuffer(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        renderbuffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::bind_renderbuffer(scope, self.id, target, renderbuffer)
      }

      fn delete_renderbuffer(
        &self,
        scope: &mut v8::PinScope,
        renderbuffer: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::delete_renderbuffer(scope, self.id, renderbuffer)
      }

      fn is_renderbuffer(
        &self,
        scope: &mut v8::PinScope,
        renderbuffer: v8::Local<v8::Value>,
      ) -> bool {
        binding::is_renderbuffer(scope, self.id, renderbuffer)
      }

      fn renderbuffer_storage(
        &self,
        target: u32,
        internalformat: u32,
        width: i32,
        height: i32,
      ) {
        binding::renderbuffer_storage(
          self.id,
          target,
          internalformat,
          width,
          height,
        );
      }

      #[length(7)]
      fn read_pixels(
        &self,
        scope: &mut v8::PinScope,
        args: &v8::FunctionCallbackArguments,
      ) -> Result<(), OpError> {
        binding::read_pixels(scope, self.id, args)
      }

      fn get_shader_source(
        &self,
        scope: &mut v8::PinScope,
        shader: v8::Local<v8::Value>,
      ) -> Result<Js, OpError> {
        binding::get_shader_source(scope, self.id, shader)
      }

      fn get_buffer_parameter(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        pname: u32,
      ) -> Js {
        binding::get_buffer_parameter(scope, self.id, target, pname)
      }

      fn get_renderbuffer_parameter(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        pname: u32,
      ) -> Js {
        binding::get_renderbuffer_parameter(scope, self.id, target, pname)
      }

      fn get_framebuffer_attachment_parameter(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        attachment: u32,
        pname: u32,
      ) -> Js {
        binding::get_framebuffer_attachment_parameter(
          scope,
          self.id,
          target,
          attachment,
          pname,
        )
      }

      fn get_tex_parameter(
        &self,
        scope: &mut v8::PinScope,
        target: u32,
        pname: u32,
      ) -> Js {
        binding::get_tex_parameter(scope, self.id, target, pname)
      }

      fn get_uniform(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
        location: v8::Local<v8::Value>,
      ) -> Result<Js, OpError> {
        binding::get_uniform(scope, self.id, program, location)
      }

      fn get_shader_precision_format(
        &self,
        scope: &mut v8::PinScope,
        shader_type: u32,
        precision_type: u32,
      ) -> Js {
        binding::get_shader_precision_format(
          scope,
          self.id,
          shader_type,
          precision_type,
        )
      }

      fn validate_program(
        &self,
        scope: &mut v8::PinScope,
        program: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::validate_program(scope, self.id, program)
      }

      fn depth_range(&self, z_near: f64, z_far: f64) {
        binding::depth_range(self.id, z_near, z_far);
      }

      fn hint(&self, target: u32, mode: u32) {
        binding::hint(self.id, target, mode);
      }

      fn polygon_offset(&self, factor: f64, units: f64) {
        binding::polygon_offset(self.id, factor, units);
      }

      fn sample_coverage(&self, value: f64, invert: bool) {
        binding::sample_coverage(self.id, value, invert);
      }

      fn tex_parameterf(&self, target: u32, pname: u32, param: f64) {
        binding::tex_parameterf(self.id, target, pname, param);
      }

      fn vertex_attrib_1f(&self, index: u32, x: f64) {
        binding::vertex_attrib_f(self.id, index, x, 0.0, 0.0, 1.0);
      }

      fn vertex_attrib_2f(&self, index: u32, x: f64, y: f64) {
        binding::vertex_attrib_f(self.id, index, x, y, 0.0, 1.0);
      }

      fn vertex_attrib_3f(&self, index: u32, x: f64, y: f64, z: f64) {
        binding::vertex_attrib_f(self.id, index, x, y, z, 1.0);
      }

      fn vertex_attrib_1fv(
        &self,
        scope: &mut v8::PinScope,
        index: u32,
        values: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::vertex_attrib_fv(scope, self.id, index, 1, values)
      }

      fn vertex_attrib_2fv(
        &self,
        scope: &mut v8::PinScope,
        index: u32,
        values: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::vertex_attrib_fv(scope, self.id, index, 2, values)
      }

      fn vertex_attrib_3fv(
        &self,
        scope: &mut v8::PinScope,
        index: u32,
        values: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::vertex_attrib_fv(scope, self.id, index, 3, values)
      }

      fn vertex_attrib_4fv(
        &self,
        scope: &mut v8::PinScope,
        index: u32,
        values: v8::Local<v8::Value>,
      ) -> Result<(), OpError> {
        binding::vertex_attrib_fv(scope, self.id, index, 4, values)
      }

      fn get_supported_extensions(&self, scope: &mut v8::PinScope) -> Js {
        if !host::alive(self.id) {
          return Js::null(scope);
        }
        binding::supported_extensions(scope, self.id)
      }

      fn get_extension(&self, scope: &mut v8::PinScope, name: String) -> Js {
        if !host::alive(self.id) {
          return Js::null(scope);
        }
        let Some(canvas) =
          yuzuko_core::op::traced_local(scope, &self.canvas.borrow())
        else {
          return Js::null(scope);
        };
        crate::extension::get_extension(scope, self.id, canvas, &name)
      }

      fn get_parameter(&self, scope: &mut v8::PinScope, pname: u32) -> Js {
        binding::get_parameter(scope, self.id, $webgl2, pname)
      }

      $($extra)*
    }
  };
}

context_impl!(WebGLRenderingContext, "WebGLRenderingContext", false, {});

context_impl!(WebGL2RenderingContext, "WebGL2RenderingContext", true, {
  fn copy_buffer_sub_data(
    &self,
    read_target: u32,
    write_target: u32,
    read_offset: f64,
    write_offset: f64,
    size: f64,
  ) -> Result<(), OpError> {
    binding::copy_buffer_sub_data(
      self.id,
      read_target,
      write_target,
      read_offset,
      write_offset,
      size,
    )
  }

  fn get_buffer_sub_data(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    src_byte_offset: f64,
    dst_buffer: v8::Local<v8::Value>,
    dst_offset: Option<f64>,
    length: Option<u32>,
  ) -> Result<(), OpError> {
    binding::get_buffer_sub_data(
      scope,
      self.id,
      target,
      src_byte_offset,
      dst_buffer,
      dst_offset,
      length,
    )
  }

  fn framebuffer_texture_layer(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    attachment: u32,
    texture: v8::Local<v8::Value>,
    level: i32,
    layer: i32,
  ) -> Result<(), OpError> {
    binding::framebuffer_texture_layer(
      scope, self.id, target, attachment, texture, level, layer,
    )
  }

  fn invalidate_framebuffer(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    attachments: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::invalidate_framebuffer(scope, self.id, target, attachments)
  }

  #[allow(clippy::too_many_arguments)]
  fn invalidate_sub_framebuffer(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    attachments: v8::Local<v8::Value>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
  ) -> Result<(), OpError> {
    binding::invalidate_sub_framebuffer(
      scope,
      self.id,
      target,
      attachments,
      x,
      y,
      width,
      height,
    )
  }

  fn get_internalformat_parameter(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    internalformat: u32,
    pname: u32,
  ) -> Js {
    binding::internalformat_parameter(
      scope,
      self.id,
      target,
      internalformat,
      pname,
    )
  }

  fn draw_range_elements(
    &self,
    mode: u32,
    start: u32,
    end: u32,
    count: i32,
    type_: u32,
    offset: i32,
  ) {
    binding::draw_range_elements(
      self.id, mode, start, end, count, type_, offset,
    );
  }

  fn uniform_1ui(
    &self,
    scope: &mut v8::PinScope,
    location: v8::Local<v8::Value>,
    x: u32,
  ) -> Result<(), OpError> {
    binding::uniform_u(scope, self.id, location, &[x])
  }

  fn uniform_2ui(
    &self,
    scope: &mut v8::PinScope,
    location: v8::Local<v8::Value>,
    x: u32,
    y: u32,
  ) -> Result<(), OpError> {
    binding::uniform_u(scope, self.id, location, &[x, y])
  }

  fn uniform_3ui(
    &self,
    scope: &mut v8::PinScope,
    location: v8::Local<v8::Value>,
    x: u32,
    y: u32,
    z: u32,
  ) -> Result<(), OpError> {
    binding::uniform_u(scope, self.id, location, &[x, y, z])
  }

  fn uniform_4ui(
    &self,
    scope: &mut v8::PinScope,
    location: v8::Local<v8::Value>,
    x: u32,
    y: u32,
    z: u32,
    w: u32,
  ) -> Result<(), OpError> {
    binding::uniform_u(scope, self.id, location, &[x, y, z, w])
  }

  #[length(2)]
  fn uniform_1uiv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_uv(scope, self.id, args, 1)
  }

  #[length(2)]
  fn uniform_2uiv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_uv(scope, self.id, args, 2)
  }

  #[length(2)]
  fn uniform_3uiv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_uv(scope, self.id, args, 3)
  }

  #[length(2)]
  fn uniform_4uiv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_uv(scope, self.id, args, 4)
  }

  #[length(3)]
  fn uniform_matrix_2x3fv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_matrix(scope, self.id, args, 2, 3)
  }

  #[length(3)]
  fn uniform_matrix_2x4fv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_matrix(scope, self.id, args, 2, 4)
  }

  #[length(3)]
  fn uniform_matrix_3x2fv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_matrix(scope, self.id, args, 3, 2)
  }

  #[length(3)]
  fn uniform_matrix_3x4fv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_matrix(scope, self.id, args, 3, 4)
  }

  #[length(3)]
  fn uniform_matrix_4x2fv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_matrix(scope, self.id, args, 4, 2)
  }

  #[length(3)]
  fn uniform_matrix_4x3fv(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::uniform_matrix(scope, self.id, args, 4, 3)
  }

  fn get_indexed_parameter(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    index: u32,
  ) -> Js {
    binding::indexed_parameter(scope, self.id, target, index)
  }

  fn get_uniform_indices(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    names: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    binding::uniform_indices(scope, self.id, program, names)
  }

  fn get_active_uniform_block_name(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    index: u32,
  ) -> Result<Js, OpError> {
    binding::active_uniform_block_name(scope, self.id, program, index)
  }

  fn get_active_uniform_block_parameter(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    index: u32,
    pname: u32,
  ) -> Result<Js, OpError> {
    binding::active_uniform_block_parameter(
      scope, self.id, program, index, pname,
    )
  }

  fn get_active_uniforms(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    indices: v8::Local<v8::Value>,
    pname: u32,
  ) -> Result<Js, OpError> {
    binding::active_uniforms(scope, self.id, program, indices, pname)
  }

  #[length(5)]
  fn vertex_attrib_i_pointer(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::vertex_attrib_i_pointer(
      self.id,
      u32::from_v8(scope, args.get(0))?,
      i32::from_v8(scope, args.get(1))?,
      u32::from_v8(scope, args.get(2))?,
      i32::from_v8(scope, args.get(3))?,
      yuzuko_core::modulo_i64(f64::from_v8(scope, args.get(4))?),
    );
    Ok(())
  }

  fn create_vertex_array(&self, scope: &mut v8::PinScope) -> Js {
    binding::create_vertex_array(scope, self.id)
  }

  fn bind_vertex_array(
    &self,
    scope: &mut v8::PinScope,
    array: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::bind_vertex_array(scope, self.id, array)
  }

  fn delete_vertex_array(
    &self,
    scope: &mut v8::PinScope,
    array: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::delete_vertex_array(scope, self.id, array)
  }

  fn is_vertex_array(
    &self,
    scope: &mut v8::PinScope,
    array: v8::Local<v8::Value>,
  ) -> bool {
    binding::is_vertex_array(scope, self.id, array)
  }

  fn draw_arrays_instanced(
    &self,
    mode: u32,
    first: i32,
    count: i32,
    instance_count: i32,
  ) {
    binding::draw_arrays_instanced(self.id, mode, first, count, instance_count);
  }

  fn draw_elements_instanced(
    &self,
    mode: u32,
    count: i32,
    type_: u32,
    offset: i32,
    instance_count: i32,
  ) {
    binding::draw_elements_instanced(
      self.id,
      mode,
      count,
      type_,
      offset,
      instance_count,
    );
  }

  fn vertex_attrib_divisor(&self, index: u32, divisor: u32) {
    binding::vertex_attrib_divisor(self.id, index, divisor);
  }

  fn vertex_attrib_i4i(&self, index: u32, x: i32, y: i32, z: i32, w: i32) {
    binding::vertex_attrib_4f(
      self.id,
      index,
      [x as f32, y as f32, z as f32, w as f32],
    );
  }

  fn vertex_attrib_i4ui(&self, index: u32, x: u32, y: u32, z: u32, w: u32) {
    binding::vertex_attrib_4f(
      self.id,
      index,
      [x as f32, y as f32, z as f32, w as f32],
    );
  }

  fn vertex_attrib_i4iv(
    &self,
    scope: &mut v8::PinScope,
    index: u32,
    values: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::vertex_attrib_fv(scope, self.id, index, 4, values)
  }

  fn vertex_attrib_i4uiv(
    &self,
    scope: &mut v8::PinScope,
    index: u32,
    values: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::vertex_attrib_fv(scope, self.id, index, 4, values)
  }

  fn get_uniform_block_index(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    name: String,
  ) -> Result<u32, OpError> {
    binding::uniform_block_index(scope, self.id, program, name)
  }

  fn uniform_block_binding(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    index: u32,
    binding_index: u32,
  ) -> Result<(), OpError> {
    binding::uniform_block_binding(
      scope,
      self.id,
      program,
      index,
      binding_index,
    )
  }

  fn bind_buffer_base(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    index: u32,
    buffer: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::bind_buffer_base(scope, self.id, target, index, buffer)
  }

  fn bind_buffer_range(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    index: u32,
    buffer: v8::Local<v8::Value>,
    offset: i32,
    size: i32,
  ) -> Result<(), OpError> {
    binding::bind_buffer_range(
      scope, self.id, target, index, buffer, offset, size,
    )
  }

  #[rename("texStorage2D")]
  fn tex_storage_2d(
    &self,
    target: u32,
    levels: i32,
    internalformat: u32,
    width: i32,
    height: i32,
  ) {
    binding::tex_storage_2d(
      self.id,
      target,
      levels,
      internalformat,
      width,
      height,
    );
  }

  #[rename("texStorage3D")]
  fn tex_storage_3d(
    &self,
    target: u32,
    levels: i32,
    internalformat: u32,
    width: i32,
    height: i32,
    depth: i32,
  ) {
    binding::tex_storage_3d(
      self.id,
      target,
      levels,
      internalformat,
      width,
      height,
      depth,
    );
  }

  #[length(10)]
  #[rename("texImage3D")]
  fn tex_image_3d(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::tex_image_3d(scope, self.id, args)
  }

  #[length(10)]
  #[rename("texSubImage3D")]
  fn tex_sub_image_3d(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::tex_sub_image_3d(scope, self.id, args)
  }

  #[allow(clippy::too_many_arguments)]
  #[rename("copyTexSubImage3D")]
  fn copy_tex_sub_image_3d(
    &self,
    target: u32,
    level: i32,
    xoffset: i32,
    yoffset: i32,
    zoffset: i32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
  ) {
    binding::copy_tex_sub_image_3d(
      self.id,
      target,
      level,
      [xoffset, yoffset, zoffset],
      [x, y],
      [width, height],
    );
  }

  fn read_buffer(&self, src: u32) {
    binding::read_buffer(self.id, src);
  }

  #[length(1)]
  fn draw_buffers(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::draw_buffers(scope, self.id, args)
  }

  fn renderbuffer_storage_multisample(
    &self,
    target: u32,
    samples: i32,
    internalformat: u32,
    width: i32,
    height: i32,
  ) {
    binding::renderbuffer_storage_multisample(
      self.id,
      target,
      samples,
      internalformat,
      width,
      height,
    );
  }

  #[allow(clippy::too_many_arguments)]
  fn blit_framebuffer(
    &self,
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
    binding::blit_framebuffer(
      self.id, src_x0, src_y0, src_x1, src_y1, dst_x0, dst_y0, dst_x1, dst_y1,
      mask, filter,
    );
  }

  fn create_sampler(&self, scope: &mut v8::PinScope) -> Js {
    binding::create_sampler(scope, self.id)
  }

  fn bind_sampler(
    &self,
    scope: &mut v8::PinScope,
    unit: u32,
    sampler: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::bind_sampler(scope, self.id, unit, sampler)
  }

  fn delete_sampler(
    &self,
    scope: &mut v8::PinScope,
    sampler: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::delete_sampler(scope, self.id, sampler)
  }

  fn is_sampler(
    &self,
    scope: &mut v8::PinScope,
    sampler: v8::Local<v8::Value>,
  ) -> bool {
    binding::is_sampler(scope, self.id, sampler)
  }

  #[rename("samplerParameteri")]
  fn sampler_parameter_i(
    &self,
    scope: &mut v8::PinScope,
    sampler: v8::Local<v8::Value>,
    pname: u32,
    param: i32,
  ) -> Result<(), OpError> {
    binding::sampler_parameter(scope, self.id, sampler, pname, f64::from(param))
  }

  #[rename("samplerParameterf")]
  fn sampler_parameter_f(
    &self,
    scope: &mut v8::PinScope,
    sampler: v8::Local<v8::Value>,
    pname: u32,
    param: f64,
  ) -> Result<(), OpError> {
    binding::sampler_parameter(scope, self.id, sampler, pname, param)
  }

  fn get_sampler_parameter(
    &self,
    scope: &mut v8::PinScope,
    sampler: v8::Local<v8::Value>,
    pname: u32,
  ) -> Result<Js, OpError> {
    binding::get_sampler_parameter(scope, self.id, sampler, pname)
  }

  fn fence_sync(
    &self,
    scope: &mut v8::PinScope,
    condition: u32,
    flags: u32,
  ) -> Js {
    binding::fence_sync(scope, self.id, condition, flags)
  }

  fn client_wait_sync(
    &self,
    scope: &mut v8::PinScope,
    sync: v8::Local<v8::Value>,
    flags: u32,
    timeout: f64,
  ) -> Result<u32, OpError> {
    binding::client_wait_sync(scope, self.id, sync, flags, timeout)
  }

  fn wait_sync(
    &self,
    scope: &mut v8::PinScope,
    sync: v8::Local<v8::Value>,
    flags: u32,
    timeout: f64,
  ) -> Result<(), OpError> {
    binding::wait_sync(scope, self.id, sync, flags, timeout)
  }

  fn delete_sync(
    &self,
    scope: &mut v8::PinScope,
    sync: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::delete_sync(scope, self.id, sync)
  }

  fn is_sync(
    &self,
    scope: &mut v8::PinScope,
    sync: v8::Local<v8::Value>,
  ) -> bool {
    binding::is_sync(scope, self.id, sync)
  }

  fn get_sync_parameter(
    &self,
    scope: &mut v8::PinScope,
    sync: v8::Local<v8::Value>,
    pname: u32,
  ) -> Result<Js, OpError> {
    binding::get_sync_parameter(scope, self.id, sync, pname)
  }

  #[rename("clearBufferfv")]
  fn clear_buffer_fv(
    &self,
    scope: &mut v8::PinScope,
    buffer: u32,
    drawbuffer: i32,
    values: v8::Local<v8::Value>,
    src_offset: Option<u32>,
  ) -> Result<(), OpError> {
    binding::clear_buffer_fv(
      scope, self.id, buffer, drawbuffer, values, src_offset,
    )
  }

  #[rename("clearBufferiv")]
  fn clear_buffer_iv(
    &self,
    scope: &mut v8::PinScope,
    buffer: u32,
    drawbuffer: i32,
    values: v8::Local<v8::Value>,
    src_offset: Option<u32>,
  ) -> Result<(), OpError> {
    binding::clear_buffer_iv(
      scope, self.id, buffer, drawbuffer, values, src_offset,
    )
  }

  #[rename("clearBufferuiv")]
  fn clear_buffer_uiv(
    &self,
    scope: &mut v8::PinScope,
    buffer: u32,
    drawbuffer: i32,
    values: v8::Local<v8::Value>,
    src_offset: Option<u32>,
  ) -> Result<(), OpError> {
    binding::clear_buffer_uiv(
      scope, self.id, buffer, drawbuffer, values, src_offset,
    )
  }

  #[rename("clearBufferfi")]
  fn clear_buffer_fi(
    &self,
    buffer: u32,
    drawbuffer: i32,
    depth: f64,
    stencil: i32,
  ) {
    binding::clear_buffer_fi(self.id, buffer, drawbuffer, depth, stencil)
  }

  fn get_frag_data_location(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    name: String,
  ) -> Result<i32, OpError> {
    binding::frag_data_location(scope, self.id, program, name)
  }

  fn create_query(&self, scope: &mut v8::PinScope) -> Js {
    binding::create_query(scope, self.id)
  }

  fn delete_query(
    &self,
    scope: &mut v8::PinScope,
    query: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::delete_query(scope, self.id, query)
  }

  fn is_query(
    &self,
    scope: &mut v8::PinScope,
    query: v8::Local<v8::Value>,
  ) -> bool {
    binding::is_query(scope, self.id, query)
  }

  fn begin_query(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    query: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::begin_query(scope, self.id, target, query)
  }

  fn end_query(&self, target: u32) {
    binding::end_query(self.id, target)
  }

  fn get_query(&self, scope: &mut v8::PinScope, target: u32, pname: u32) -> Js {
    binding::get_query(scope, self.id, target, pname)
  }

  fn get_query_parameter(
    &self,
    scope: &mut v8::PinScope,
    query: v8::Local<v8::Value>,
    pname: u32,
  ) -> Result<Js, OpError> {
    binding::get_query_parameter(scope, self.id, query, pname)
  }

  fn create_transform_feedback(&self, scope: &mut v8::PinScope) -> Js {
    binding::create_transform_feedback(scope, self.id)
  }

  fn delete_transform_feedback(
    &self,
    scope: &mut v8::PinScope,
    feedback: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::delete_transform_feedback(scope, self.id, feedback)
  }

  fn is_transform_feedback(
    &self,
    scope: &mut v8::PinScope,
    feedback: v8::Local<v8::Value>,
  ) -> bool {
    binding::is_transform_feedback(scope, self.id, feedback)
  }

  fn bind_transform_feedback(
    &self,
    scope: &mut v8::PinScope,
    target: u32,
    feedback: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    binding::bind_transform_feedback(scope, self.id, target, feedback)
  }

  fn begin_transform_feedback(&self, mode: u32) {
    binding::begin_transform_feedback(self.id, mode)
  }

  fn end_transform_feedback(&self) {
    binding::end_transform_feedback(self.id)
  }

  fn pause_transform_feedback(&self) {
    binding::pause_transform_feedback(self.id)
  }

  fn resume_transform_feedback(&self) {
    binding::resume_transform_feedback(self.id)
  }

  fn transform_feedback_varyings(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    names: v8::Local<v8::Value>,
    mode: u32,
  ) -> Result<(), OpError> {
    binding::transform_feedback_varyings(scope, self.id, program, names, mode)
  }

  fn get_transform_feedback_varying(
    &self,
    scope: &mut v8::PinScope,
    program: v8::Local<v8::Value>,
    index: u32,
  ) -> Result<Js, OpError> {
    binding::transform_feedback_varying(scope, self.id, program, index)
  }

  #[length(8)]
  #[rename("compressedTexImage3D")]
  fn compressed_tex_image_3d(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::compressed_tex_image_3d(scope, self.id, args)
  }

  #[length(10)]
  #[rename("compressedTexSubImage3D")]
  fn compressed_tex_sub_image_3d(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    binding::compressed_tex_sub_image_3d(scope, self.id, args)
  }
});

pub(crate) fn install(scope: &mut v8::PinScope) {
  WebGLRenderingContext::install(scope);
  WebGL2RenderingContext::install(scope);
  crate::constants::define(scope, "WebGLRenderingContext", false);
  crate::constants::define(scope, "WebGL2RenderingContext", true);
}

pub(crate) fn get_context(
  scope: &mut v8::PinScope,
  canvas: &OffscreenCanvas,
  this: v8::Global<v8::Object>,
  type_name: String,
  options: Option<v8::Global<v8::Value>>,
) -> Result<Js, OpError> {
  let requested = read_requested(scope, options)?;
  if canvas.is_detached() {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has been transferred",
    ));
  }
  let Some((kind, version)) = kind_of(&type_name) else {
    return Ok(Js::null(scope));
  };
  if requested.fail_if_major && canvas.context_kind() == ContextKind::None {
    return Ok(Js::null(scope));
  }
  if canvas.context_kind() == kind
    && let Some(object) = canvas.context_object(scope)
  {
    let value: v8::Local<v8::Value> = object.into();
    return Ok(Js(v8::Global::new(scope, value)));
  }
  if canvas.context_kind() != ContextKind::None {
    return Ok(Js::null(scope));
  }
  let (width, height) = canvas.bitmap();
  let mut engine = match Engine::create(
    version,
    host::stored_dimension(width),
    host::stored_dimension(height),
    Attrs {
      alpha: requested.alpha,
      depth: requested.depth,
      stencil: requested.stencil,
      antialias: false,
      premultiplied_alpha: requested.premultiplied_alpha,
      preserve_drawing_buffer: requested.preserve_drawing_buffer,
    },
  ) {
    Ok(engine) => engine,
    Err(_) => return Ok(Js::null(scope)),
  };
  engine.set_canvas_id(canvas.id());
  host::insert(canvas.id(), engine);
  let this = v8::Local::new(scope, &this);
  let object = wrap_context(scope, version, canvas.id(), this);
  canvas.store_context(scope, kind, object);
  let value: v8::Local<v8::Value> = object.into();
  Ok(Js(v8::Global::new(scope, value)))
}

fn wrap_context<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  version: u8,
  id: u64,
  canvas: v8::Local<v8::Object>,
) -> v8::Local<'s, v8::Object> {
  if version == 1 {
    let context = WebGLRenderingContext::create(scope, id, canvas);
    unsafe { yuzuko_core::op::wrap_instance(scope, context) }
  } else {
    let context = WebGL2RenderingContext::create(scope, id, canvas);
    unsafe { yuzuko_core::op::wrap_instance(scope, context) }
  }
}

fn kind_of(type_name: &str) -> Option<(ContextKind, u8)> {
  match type_name {
    "webgl" => Some((ContextKind::WebGl, 1)),
    "webgl2" => Some((ContextKind::WebGl2, 2)),
    _ => None,
  }
}

fn read_requested(
  scope: &mut v8::PinScope,
  options: Option<v8::Global<v8::Value>>,
) -> Result<Requested, OpError> {
  let mut requested = Requested::default();
  let Some(options) = options else {
    return Ok(requested);
  };
  let value = v8::Local::new(scope, &options);
  if value.is_null_or_undefined() {
    return Ok(requested);
  }
  let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| {
    OpError::type_("The provided value is not of type 'WebGLContextAttributes'")
  })?;
  requested.alpha = member_bool(scope, object, "alpha", true)?;
  requested.depth = member_bool(scope, object, "depth", true)?;
  requested.stencil = member_bool(scope, object, "stencil", false)?;
  let _ = member_bool(scope, object, "antialias", true)?;
  requested.premultiplied_alpha =
    member_bool(scope, object, "premultipliedAlpha", true)?;
  requested.preserve_drawing_buffer =
    member_bool(scope, object, "preserveDrawingBuffer", false)?;
  if let Some(preference) =
    yuzuko_core::dictionary_member(scope, object, "powerPreference")?
  {
    let _ = String::from_v8(scope, preference)?;
  }
  requested.fail_if_major =
    member_bool(scope, object, "failIfMajorPerformanceCaveat", false)?;
  let _ = member_bool(scope, object, "desynchronized", false)?;
  let _ = member_bool(scope, object, "xrCompatible", false)?;
  Ok(requested)
}

fn member_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  default: bool,
) -> Result<bool, OpError> {
  match yuzuko_core::dictionary_member(scope, object, name)? {
    Some(value) => Ok(value.boolean_value(scope)),
    None => Ok(default),
  }
}

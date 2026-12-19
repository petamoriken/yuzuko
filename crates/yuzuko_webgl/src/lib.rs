//! WebGL and WebGL2 on a thread-local wgpu device.
//!
//! Shaders are rewritten to desktop GLSL 450 and parsed with naga. Drawing
//! state stays on the CPU until `clear` or a draw.

mod api;
mod binding;
mod color;
mod compressed;
mod constants;
mod draw;
mod engine;
mod epoch;
mod extension;
mod fbo;
mod feedback;
mod gl2;
mod glsl;
mod gpu;
mod host;
mod objects;
mod present;
mod query;
mod texformat;
mod texture;
mod unpack;
mod varying;

use std::sync::Once;

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&install);
    yuzuko_core::on_realm_drop(host::clear);
  });
}

fn install(scope: &mut v8::PinScope) {
  host::ensure_hooks();
  objects::install(scope);
  extension::install(scope);
  api::install(scope);
}

pub use glsl::{
  BlockUniform, IoVar, Member, Plan, Rewritten, SamplerKind, SamplerUniform,
  ShaderCaps, Stage, TypeKind, compile_shader, link_sources, parse_naga,
  prepare, rewrite, type_enum,
};
pub use unpack::{
  ROW_BYTES_ALIGNMENT, UnpackError, UnpackRequest, pad_rows, unpack_image,
};

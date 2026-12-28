//! WebGPU on the process wgpu device.
//!
//! The binding is handwritten. Generating the rest of the specification
//! would publish methods that succeed as no-ops, and those methods throw
//! `NotSupportedError` instead.

mod canvas;
mod device;
mod encoder;
mod fit;
mod js;
mod label;
mod resource;
mod state;
mod wgsl;
mod worker_device;

use std::sync::Once;

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_window::install_webgpu_hooks(yuzuko_window::WebGpuHooks {
      get_context: canvas::get_context,
      present_request: canvas::present_request,
      stage: canvas::stage,
      present: canvas::present,
      discard_staged: canvas::discard_staged,
      expire: canvas::expire,
      resized: canvas::resized,
      dispose: canvas::dispose,
      image: canvas::image,
      image_later: canvas::image_later,
    });
    yuzuko_core::add_extension(&device::install);
    yuzuko_core::on_realm_drop(shutdown);
    yuzuko_core::on_realm_drop(device::clear_pipeline_error);
    yuzuko_core::on_reload(shutdown);
  });
}

fn shutdown() {
  if yuzuko_core::reload_targets_modules() {
    state::drop_reloaded();
    return;
  }
  state::clear();
  canvas::clear();
}

pub(crate) fn device_id(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<u64> {
  device::device_id(scope, value)
}

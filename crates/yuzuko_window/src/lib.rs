//! `Yuzuko.Window`, headless frames, and OS windows.

#[cfg(feature = "accessibility")]
mod a11y;
mod activation;
mod canvas;
mod gpu;
mod identity;
mod input;
mod later;
mod media;
mod native;
mod navigator;
mod png_rgba;
mod screen;
mod session;
mod shell;
mod surface;
mod test_api;
mod util;
#[cfg(target_os = "windows")]
mod vblank;
mod wait;

use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

static TEST_INPUT: AtomicBool = AtomicBool::new(false);

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&install);
    yuzuko_core::on_realm_drop(shutdown);
    yuzuko_core::on_reload(reload_session);
    yuzuko_core::on_reload_scope(&disarm_windows);
    yuzuko_core::on_reload_settled(&retain_windows);
    yuzuko_core::set_loop_hooks(
      surface::frame::drive,
      surface::frame::interest,
      surface::frame::wait,
    );
    yuzuko_core::set_worker_frame_hook(surface::commit_worker_frames);
    yuzuko_dom::set_worker_frame_interval_hook(surface::worker_frame_interval);
    yuzuko_core::set_idle_frame_delay(surface::inbox::next_frame_wait);
    canvas::register_transfer();
  });
}

/// `YUZUKO_HEADLESS=1` also skips OS window creation. Omitted constructor
/// `width` and `height` are 1280×720 CSS pixels.
pub fn configure(headless: bool) {
  session::configure(headless);
}

/// Marks a `yuzuko test` process. Real gamepads are not polled. `Yuzuko.__test`
/// is installed only when `YUZUKO_TEST_INPUT=1`.
pub fn set_test_input(enabled: bool) {
  TEST_INPUT.store(enabled, Ordering::SeqCst);
}

fn test_inject_enabled() -> bool {
  std::env::var("YUZUKO_TEST_INPUT").ok().as_deref() == Some("1")
}

pub use canvas::{
  CanvasHooks, CanvasSnapshot, ContextKind, GpuCanvasImage, GpuCanvasLater,
  OffscreenCanvas, WebGlHooks, WebGpuHooks, canvas_layers_open,
  install_canvas_hooks, install_presented_bitmap, install_webgl_hooks,
  install_webgpu_hooks, offscreen_bitmap, offscreen_canvas, present_canvas,
  present_webgl, present_webgpu, reset_canvas_bitmap, snapshot_canvas,
  snapshot_canvas_later, stage_webgl, stored_dimension, webgl_canvas_image,
  webgl_canvas_later, webgl_present_request, webgl_presented,
  webgpu_canvas_image, webgpu_canvas_later, webgpu_present_request,
};
pub use gpu::{
  DetachedGpu, PresentRequest, PresentTarget, create_detached_device,
  ensure as ensure_gpu, failed as gpu_failed, foreign as gpu_foreign,
  instance_descriptor, set_uncaptured_hook, with_device, with_gpu,
};
pub use identity::set_app_identity;
pub use later::Later;
pub use native::{canvas_is_transparent, request_redraw};
pub use png_rgba::{MAX_IMAGE_EDGE, within_image_limits};
pub use session::headless;
pub use surface::fit::{
  ImageRendering, ObjectFit, PresentStyle, composite, composite_pad, dest_rect,
  integer_factor, rendering_is_smooth,
};
pub use surface::{
  RemoteGlFrame, canvas_needs_present, canvas_style, clear_canvas_present,
  default_title, note_canvas_draw, set_default_title, set_remote_gl_copy,
  set_remote_gl_deliver, set_remote_gl_prepare,
};
pub use wait::after_gpu;

fn install(scope: &mut v8::PinScope) {
  canvas::install(scope);
  if yuzuko_core::is_dedicated_worker() {
    return;
  }
  shell::menu::install(scope);
  shell::dialog::install(scope);
  shell::tray::install(scope);
  shell::dock::install(scope);
  surface::install(scope);
  #[cfg(feature = "accessibility")]
  a11y::install(scope);
  shell::clipboard::install(scope);
  navigator::wake::install(scope);
  input::gamepad::install(scope);
  navigator::install(scope);
  if TEST_INPUT.load(Ordering::SeqCst) && test_inject_enabled() {
    test_api::install(scope);
  }
  if std::env::var("YUZUKO_PRESENT_READBACK").ok().as_deref() == Some("1") {
    test_api::install_swapchain(scope);
  }
}

fn shutdown() {
  shell::tray::clear();
  shell::dock::clear();
  shell::dock::release();
  shell::menu::clear();
  input::keyboard::clear();
  native::shutdown();
  #[cfg(feature = "accessibility")]
  a11y::clear();
  surface::inbox::clear();
  input::gamepad::clear();
  navigator::wake::clear();
  media::clear();
}

/// Drops shell and input state for a hot reload. Open windows stay.
///
/// A window whose creating module is not re-evaluated keeps its accessible
/// tree, tray, and input routing. The module that built them does not run
/// again. When every open window comes from a re-evaluated module, the tree
/// is cleared so `attachAccessibleRoot` can run again.
fn reload_session() {
  if yuzuko_core::reload_targets_modules()
    && surface::inbox::ids().into_iter().any(|id| {
      surface::inbox::owner(id)
        .is_some_and(|owner| !yuzuko_core::module_reloaded(&owner))
    })
  {
    return;
  }
  shell::tray::clear();
  shell::dock::clear();
  shell::menu::clear();
  input::keyboard::clear();
  // The tree is rebuilt by the next evaluation. `attachAccessibleRoot` rejects
  // a second root, so the previous tree cannot stay with the window.
  #[cfg(feature = "accessibility")]
  a11y::clear();
  input::gamepad::clear();
  navigator::wake::clear();
}

fn disarm_windows(scope: &mut v8::PinScope) {
  surface::Window::disarm_for_reload(scope);
}

fn retain_windows(scope: &mut v8::PinScope, keep_current: bool) {
  surface::Window::retain_for_reload(scope, keep_current);
}

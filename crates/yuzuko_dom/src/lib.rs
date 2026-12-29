//! `EventTarget`, events, `DOMException`, DOM geometry, `AbortController`,
//! `scheduler`, `MessageChannel`, worker globals, `performance`, `FileReader`, idle and
//! animation-frame callbacks, and the WebSocket, `EventSource`, XHR, and
//! WebTransport classes.

mod abort;
mod animation_frame;
mod css;
mod event;
mod exception;
mod file_reader;
mod geom;
mod idle;
mod message;
mod net;
mod performance;
mod permission_status;
mod scheduler;
mod stream_transfer;
mod timing;
mod util;
mod worker;

pub use animation_frame::set_frame_interval_hook as set_worker_frame_interval_hook;
pub use css::{BoxSize, FontMetrics, LengthResolution, resolve_px};
pub use event::report::report_error;
pub use event::target::EventTarget;
pub use event::target::Listening;
pub use event::target::define_event_handlers;
pub use event::target::define_prototype_event_handlers;
pub use event::target::dispatch;
pub use event::target::dispatch_path;
pub use event::target::drop_reloaded_listeners;
#[cfg(feature = "window")]
pub use event::ui::{
  FiredComposition, FiredInput, FiredKey, FiredPointer, FiredTouch, FiredWheel,
  TouchPoint, dispatch_composition, dispatch_focus, dispatch_input,
  dispatch_key, dispatch_pointer, dispatch_pointer_through, dispatch_simple,
  dispatch_touch, dispatch_touch_through, dispatch_wheel, host_drag_event,
};
pub use event::{
  Event, define_is_trusted, dispatch_custom_on_path, dispatch_on_path,
};
pub use geom::{DomMatrix, Matrix, dom_rect_readonly, read_canvas_transform};
pub use message::entangled_ports;
pub use message::message_port_count;

use std::sync::Once;

/// Adds `Yuzuko.upgradeWebSocket`. Like `yuzuko_winter::register_serve`, it
/// follows the window extension.
#[cfg(all(feature = "serve", feature = "socket"))]
pub fn register_serve() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&net::websocket::install_upgrade);
  });
}

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&install);
    yuzuko_core::on_realm_drop(clear);
    yuzuko_core::on_reload(clear);
    yuzuko_core::on_reload_scope(&drop_reachable_listeners);
    exception::register_clone();
    geom::register_clone();
    message::register_clone();
    stream_transfer::register_clone();
    yuzuko_core::set_inbound_handler(worker::drain);
    yuzuko_core::set_notice_handler(dispatch_host_notice);
    yuzuko_core::set_idle_hooks(yuzuko_core::IdleHooks {
      has_pending: idle::has_pending,
      next_wait: idle::next_wait,
      poll_timeout: idle::poll_timeout,
      poll_idle: idle::poll_idle,
    });
  });
}

fn drop_reachable_listeners(scope: &mut v8::PinScope) {
  if !yuzuko_core::reload_targets_modules() {
    return;
  }
  let _finished = yuzuko_core::walk_objects(scope, |scope, object| {
    event::target::drop_reloaded_listeners(scope, object);
  });
}

fn dispatch_host_notice(
  scope: &mut v8::PinScope,
  notice: yuzuko_core::HostNotice,
) {
  let type_name = match notice {
    yuzuko_core::HostNotice::Language => "languagechange",
    yuzuko_core::HostNotice::Online => "online",
    yuzuko_core::HostNotice::Offline => "offline",
  };
  let global = yuzuko_core::global(scope);
  let event = event::Event::new(type_name, false, false, false, true);
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
  event::define_is_trusted(scope, object);
  let _ = event::target::dispatch(scope, global, object);
}

fn install(scope: &mut v8::PinScope) {
  exception::install(scope);
  event::install(scope);
  #[cfg(feature = "window")]
  event::ui::install(scope);
  event::target::install(scope);
  geom::install(scope);
  performance::install(scope);
  permission_status::install(scope);
  abort::install(scope);
  scheduler::install(scope);
  message::install(scope);
  file_reader::install(scope);
  event::report::install(scope);
  worker::install(scope);
  idle::install(scope);
  #[cfg(feature = "fetch")]
  net::event_source::install(scope);
  #[cfg(feature = "fetch")]
  net::xhr::install(scope);
  #[cfg(feature = "socket")]
  net::websocket::install(scope);
  #[cfg(feature = "socket")]
  net::websocket_stream::install(scope);
  #[cfg(feature = "socket")]
  net::webtransport::install(scope);
}

/// Dispatch a trusted, non-bubbling `ErrorEvent` at `target`.
pub fn dispatch_error_event(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  type_name: &str,
  message: &str,
  filename: &str,
  line: u32,
  column: u32,
) {
  let event = event::ErrorEvent::at(
    scope,
    type_name,
    message.to_string(),
    filename.to_string(),
    f64::from(line),
    f64::from(column),
  );
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
  event::define_is_trusted(scope, object);
  let _ = event::target::dispatch(scope, target, object);
}

/// Dispatch a trusted, non-bubbling `Event` at `target`.
pub fn dispatch_trusted_event(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  type_name: &str,
) {
  let event = event::Event::new(type_name, false, false, false, true);
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
  event::define_is_trusted(scope, object);
  let _ = event::target::dispatch(scope, target, object);
}

fn clear() {
  event::target::clear();
  message::clear();
  performance::clear();
  permission_status::clear();
  event::report::clear();
  event::clear_is_trusted();
  worker::clear();
  idle::clear();
  scheduler::clear();
  #[cfg(feature = "fetch")]
  net::event_source::clear();
  #[cfg(feature = "socket")]
  net::websocket::clear();
  #[cfg(feature = "socket")]
  net::websocket_stream::clear();
  #[cfg(feature = "socket")]
  net::webtransport::clear();
}

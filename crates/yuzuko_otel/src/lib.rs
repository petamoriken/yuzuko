//! OpenTelemetry traces, metrics, and logs for the runtime.

mod api;
mod config;
mod export;
mod http;
mod id;
mod install;
mod model;
mod pipeline;
mod propagators;
mod proto;
mod v8js;

use std::sync::Once;

use crate::config::ConsoleMode;

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    yuzuko_core::add_extension(&install::install);
    yuzuko_core::on_realm_drop(install::drop_flusher);
    yuzuko_core::telemetry::set_flush(&install::flush_realm);
  });
}

pub fn start() -> Result<(), String> {
  let config = config::from_env()?;
  if !config.enabled {
    return Ok(());
  }
  let replace = config.console_mode == ConsoleMode::Replace;
  pipeline::start(config)?;
  yuzuko_core::telemetry::set_hooks(
    pipeline::begin_client,
    pipeline::end_client,
    pipeline::begin_server,
    pipeline::end_server,
    pipeline::emit_log,
  );
  if replace {
    yuzuko_core::telemetry::set_suppress_stdio(true);
  }
  Ok(())
}

pub struct ShutdownGuard;

impl Drop for ShutdownGuard {
  fn drop(&mut self) {
    pipeline::shutdown();
  }
}

pub fn shutdown_guard() -> ShutdownGuard {
  ShutdownGuard
}

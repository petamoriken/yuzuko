//! Registers the OpenTelemetry JavaScript globals when export is on.

use std::time::Duration;

pub fn install(scope: &mut v8::PinScope) {
  if !crate::pipeline::export_enabled() {
    return;
  }
  crate::api::install(scope);
  if crate::pipeline::metrics_active() {
    crate::v8js::install_gc(scope);
    arm_metric_timer(crate::pipeline::metric_interval());
  }
}

pub fn flush_realm(scope: &mut v8::PinScope) {
  crate::api::flush_observables(scope);
  crate::v8js::sample(scope);
}

pub fn drop_realm_state() {
  crate::api::drop_state();
}

fn arm_metric_timer(interval: Duration) {
  let id = yuzuko_core::schedule_host(interval, move |scope| {
    flush_realm(scope);
    crate::pipeline::poke_metrics();
    arm_metric_timer(interval);
  });
  yuzuko_core::unref_host_timer(id);
}

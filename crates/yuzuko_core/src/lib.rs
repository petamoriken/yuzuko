//! Yuzuko runtime core: V8 isolate, module loader, and test runner.

extern crate self as yuzuko_core;

pub mod base64;
pub mod brand;
mod clone;
pub mod continuation;
mod demux_file;
mod errors;
mod event_loop;
mod extensions;
#[cfg(feature = "fs")]
mod fs;
mod globals;
mod host;
mod inspect;
pub mod intrinsics;
mod iterate;
mod js;
mod loader;
mod navigator;
mod net;
#[cfg(any(feature = "tcp", feature = "udp", feature = "dns"))]
pub use net::dns_query::{
  SERVICE_HTTPS, SERVICE_SVCB, ServiceBinding, ServiceParam, lookup_service,
};
pub mod op;
pub mod percent;
mod permissions;
mod realm_mark;
mod repl;
pub mod resource_timing;
mod runtime;
mod sys;
pub mod telemetry;
mod user_file;
mod watch;
mod webidl;
mod worker;

pub use clone::parcel::{
  Parcel, SharedStore, deserialize_parcel, serialize_parcel,
};
pub use demux_file::{DemuxSource, MediaFile};

/// Opens a branded `FsFile` for `Yuzuko.demux`.
///
/// The private brand is the only recognition. Without the `fs` feature
/// there is no file, and this returns `None`.
pub fn open_demux_file(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<DemuxSource>, op::OpError> {
  #[cfg(feature = "fs")]
  {
    fs::open_demux_file(scope, value)
  }
  #[cfg(not(feature = "fs"))]
  {
    let _ = (scope, value);
    Ok(None)
  }
}
pub use clone::{
  AllowSharedArrayBufferClone, CloneDiscardFn, CloneEnterFn, CloneFinisher,
  HostTransferGuard, Parked, ReadResult, StructuredTransferGuard, TransferKind,
  TransferList, TransferReject, TransferStatus, WriteResult,
  add_array_buffer_transfer_block, add_clone_discard, add_clone_enter,
  add_clone_finisher, add_host_clone, add_host_detach, add_host_transfer,
  add_pipe_frame_hooks, add_transfer_frames, begin_resource_frame, blob_realm,
  clear_structured_transfer, collect_transfers, cross_agent, cross_target,
  detach_structured_transfers, end_resource_frame, is_structured_transfer,
  mark_blob_realm, read_bytes, read_text, reject_clone, set_cross_agent,
  set_structured_transfer, write_bytes, write_text,
};
pub use event_loop::earliest;
pub use event_loop::idle::{
  IdleHooks, idle_frame_delay, idle_has_pending, idle_next_wait,
  next_host_delay, poll_idle_period, poll_idle_timeout, set_idle_frame_delay,
  set_idle_hooks,
};
pub use event_loop::jobs::{
  Listen, enqueue, enqueue_preferred, listen, offload, pending as jobs_pending,
  set_listen_referenced, spawn,
};
pub use event_loop::scheduler;
pub use event_loop::timers::{
  cancel_host, ref_host_timer, referenced_timeouts,
  schedule_animation_callback, schedule_callback, schedule_host,
  unref_host_timer,
};
pub use extensions::{
  add_extension, on_quiesce, on_realm_drop, on_reload, on_reload_scope,
  on_reload_settled,
};
#[cfg(feature = "fs")]
pub use fs::set_process_bundle_root;
pub use globals::{
  ClonePhase, clone_into_context, clone_value, clone_value_with_buffers,
  delete_intl_v8_break_iterator, delete_object_prototype_proto,
  performance_ms_at, performance_now_ms, time_origin_ms,
};
pub use host::{
  agent_id, entry_dir, entry_origin, entry_url, is_dedicated_worker,
  module_generation, module_reloaded, module_url, note_script_url,
  note_test_error, reload_keeps_module, reload_targets_modules,
  set_dom_exception, set_file_root, set_rejection_hook, try_agent_id,
  try_entry_url, try_is_dedicated_worker,
};
pub use inspect::{InspectFields, civil_from_days, register_inspect};
pub use iterate::{
  SequenceIterator, call_function, convert_sequence, iterator_method,
};
pub use js::{
  DomFallback, StringFailure, array_buffer, call_method, caller_module_url,
  define_data, define_data_bool, define_data_number, define_data_string,
  define_element, define_function, define_function_key, define_readonly,
  dictionary_member, enforce_range_i32, enforce_range_i64, enforce_range_u32,
  enforce_range_u64, exception_value, finite_number, float32_array,
  float64_array, freeze, get_property, global, modulo_i64, modulo_u32,
  modulo_u64, namespace, rust_string, rust_string_or, set_function, set_value,
  throw_type, to_number, to_object, to_string, try_define_function,
  uint8_array, uint8_clamped_array, view_bytes, wtf16_or,
};
pub use loader::module_source::url_of as module_source_url;
pub use loader::modules::{canonicalize, file_url, module_graph};
pub use loader::typescript::set_transform_types;
pub use navigator::locale::{
  languages_array, preferred_languages, primary_language,
};
pub use navigator::{HostNotice, on_line, set_notice_handler};
#[cfg(feature = "http")]
pub use net::{bind_server, bind_server_with_datagram};
pub use permissions::{
  PermissionQuery, PermissionRules, PermissionSpec, PermissionStatusHooks,
  authorize_url, check_env, check_env_all, check_ffi, check_net,
  check_net_host, check_read, check_run, check_write, check_write_all,
  grant_read, grant_write, install_permissions, numeric_ipv4, open_fetch_file,
  permission_generation, retain_resolved_addresses,
  set_permission_status_hooks, validate_permissions,
};
pub use repl::run_repl;
pub use runtime::{
  ClassicPart, ClassicRun, ClassicSession, InternedScript, LoopInterest,
  RuntimeError, WatchMode, mark_worklet_realm, poll_task_poke,
  print_v8_options, retain_host_loop, run_classic_scripts,
  run_classic_scripts_at, run_file, run_file_sandboxed, run_file_watch,
  run_scripts, run_tests, set_build_standalone, set_loop_hooks,
  set_retain_host_loop, set_task_waker, set_v8_flag, status_of, uncaught_error,
  wait_for_tasks,
};
pub use sys::process::{set_args, with_env};
pub use user_file::{
  FileObjectFn, file_identity, open_without_blocking, set_file_object_factory,
};
pub use watch::reach::walk_objects;
pub use webidl::{
  install_indexed_iterator, install_readonly_string_set,
  install_readonly_value_map, readonly_string_set, readonly_value_map,
};
pub use worker::{
  ImportScriptError, Inbound, LocationParts, ScriptKind, ScriptSite,
  WorkerLoadError, WorkerScript, WorkerUrlError, agent_alive,
  clear_script_site, close_worker, drain_inbound, eval_classic_in_worker,
  has_script_site, is_stopping, keeps_alive, load_worker_source,
  note_script_site, parent_agent, poke_agent, post_inbound, resolve_specifier,
  run_worker_frame_hook, set_blob_script_loader, set_classic_worker_source,
  set_inbound_handler, set_worker_frame_hook, set_worker_owner, spawn_worker,
  take_inbox, take_script_site, terminate_worker, worker_closing,
  worker_finished, worker_is_module, worker_location, worker_name,
};

#[cfg(test)]
mod tests;
pub mod trace;

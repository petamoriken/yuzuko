//! Dedicated `Worker`, `WorkerGlobalScope`, and `DedicatedWorkerGlobalScope`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use yuzuko_core::op::{Js, OpError, OpException};
use yuzuko_core::{
  ImportScriptError, Inbound, ScriptKind, WorkerScript, agent_alive, agent_id,
  eval_classic_in_worker, is_dedicated_worker, load_worker_source,
  module_source_url, note_script_site, parent_agent, post_inbound,
  resolve_specifier, rust_string, spawn_worker, take_inbox, terminate_worker,
  worker_finished, worker_is_module, worker_location, worker_name,
};
use yuzuko_macros::op;

use crate::animation_frame;
use crate::event::target::{self, EventTarget};
use crate::event::{ErrorEvent, define_is_trusted};
use crate::message::{
  capture_ports, fail_port_message, message_error_event, message_event_for,
  receive_port_message, receive_transferred_port, received_message,
  take_captured_ports,
};

thread_local! {
  /// Wrappers of the workers that can still deliver an event.
  static OWNED: RefCell<HashMap<u64, v8::Global<v8::Object>>> =
    RefCell::new(HashMap::new());
  /// Set while a batch taken from the inbox is being delivered.
  static DELIVERING: Cell<bool> = const { Cell::new(false) };
}

/// Releases workers that have ended. A batch already taken from the inbox is
/// not visible to `worker_finished`, so this does nothing during delivery.
fn release_finished() {
  if DELIVERING.get() {
    return;
  }
  let parent = agent_id();
  OWNED.with(|slot| {
    slot
      .borrow_mut()
      .retain(|worker, _| !worker_finished(parent, *worker));
  });
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  WorkerGlobalScope::install(scope);
  DedicatedWorkerGlobalScope::install(scope);
  WorkerLocation::install(scope);
  WorkerNavigator::install(scope);
  Worker::install(scope);
  let constructor =
    Worker::template(scope).get_function(scope).expect("Worker");
  target::define_prototype_event_handlers(
    scope,
    constructor,
    &["message", "messageerror", "error"],
  );
  if !is_dedicated_worker() {
    return;
  }
  let global = yuzuko_core::global(scope);
  if let Some(proto) = prototype(scope, "DedicatedWorkerGlobalScope") {
    let _ = global.set_prototype(scope, proto.into());
  }
  if let Some(proto) = prototype(scope, "WorkerGlobalScope") {
    yuzuko_core::set_function(scope, proto, "importScripts", import_scripts);
  }
  if let Some(proto) = prototype(scope, "DedicatedWorkerGlobalScope") {
    install_global_post_message(scope, proto);
    yuzuko_core::set_function(scope, proto, "close", close_worker);
  }
  install_location(scope, global);
  animation_frame::install(scope);
  if let Some(proto) = prototype(scope, "WorkerNavigator")
    && let Some(navigator) =
      global.get(scope, v8::String::new(scope, "navigator").unwrap().into())
    && let Ok(navigator) = v8::Local::<v8::Object>::try_from(navigator)
  {
    let _ = navigator.set_prototype(scope, proto.into());
  }
  let name = v8::String::new(scope, &worker_name()).unwrap();
  yuzuko_core::set_value(scope, global, "name", name.into());
  target::define_event_handlers(
    scope,
    global,
    &["message", "messageerror", "error"],
  );
  for property in ["onoffline", "ononline"] {
    yuzuko_core::set_value(scope, global, property, v8::null(scope).into());
  }
}

pub(crate) fn clear() {
  OWNED.with(|slot| slot.borrow_mut().clear());
}

pub(crate) fn drain(scope: &mut v8::PinScope) {
  // Snapshot the inbox. A worker that posts again while these run must not
  // keep this call from returning, or `setTimeout` and the test deadline
  // never get a turn (`terminate.html` flooded the heap that way).
  // Microtasks still run between items so a promise reaction can replace
  // `onmessage` before the next event already in this batch.
  let id = agent_id();
  let items = take_inbox(id);
  let delivering = DELIVERING.replace(true);
  for item in items {
    // `close()` has already taken this batch out of the inbox. Tasks after
    // the one that closed are discarded. The running script can still post.
    if yuzuko_core::worker_closing(id) {
      break;
    }
    match item {
      Inbound::Script {
        worker,
        parcel,
        ports,
      } => {
        deliver_script(scope, worker, parcel, ports);
      }
      Inbound::Port {
        port,
        parcel,
        ports,
      } => deliver_port(scope, port, parcel, &ports),
      Inbound::Failed {
        worker,
        message,
        filename,
        line,
        column,
        parse,
      } => {
        deliver_failure(scope, worker, message, filename, line, column, parse)
      }
    }
    scope.perform_microtask_checkpoint();
  }
  DELIVERING.set(delivering);
  release_finished();
}

fn deliver_script(
  scope: &mut v8::PinScope,
  worker: u64,
  parcel: yuzuko_core::Parcel,
  ports: Vec<u64>,
) {
  capture_ports(true);
  let value = match yuzuko_core::deserialize_parcel(scope, parcel) {
    Ok(value) => value,
    Err(_) => {
      let _ = take_captured_ports();
      deliver_message_error(scope, worker);
      return;
    }
  };
  // Deserialization records every port it installed, including a stream's
  // own channel. `ports` is only the caller's transfer list. A port that
  // was inside the value is already installed, and the second lookup
  // returns that wrapper.
  let _installed = take_captured_ports();
  let mut listed = Vec::with_capacity(ports.len());
  for id in ports {
    match receive_transferred_port(scope, id) {
      Ok(wrapper) => listed.push(wrapper),
      Err(()) => {
        deliver_message_error(scope, worker);
        return;
      }
    }
  }
  let event = message_event_for(scope, value, &listed);
  if worker == agent_id() {
    let global = yuzuko_core::global(scope);
    let _ = target::dispatch(scope, global, event);
    return;
  }
  let wrapper = OWNED.with(|slot| slot.borrow().get(&worker).cloned());
  let Some(wrapper) = wrapper else {
    return;
  };
  let target = v8::Local::new(scope, wrapper);
  let _ = target::dispatch(scope, target, event);
}

fn deliver_port(
  scope: &mut v8::PinScope,
  port: u64,
  parcel: yuzuko_core::Parcel,
  ports: &[u64],
) {
  match received_message(scope, parcel, ports) {
    Some(queued) => receive_port_message(scope, port, queued),
    None => fail_port_message(scope, port),
  }
}

fn deliver_message_error(scope: &mut v8::PinScope, worker: u64) {
  let event = message_error_event(scope);
  if worker == agent_id() {
    let global = yuzuko_core::global(scope);
    let _ = target::dispatch(scope, global, event);
    return;
  }
  let wrapper = OWNED.with(|slot| slot.borrow().get(&worker).cloned());
  let Some(wrapper) = wrapper else {
    return;
  };
  let target = v8::Local::new(scope, wrapper);
  let _ = target::dispatch(scope, target, event);
}

fn deliver_failure(
  scope: &mut v8::PinScope,
  worker: u64,
  message: String,
  filename: String,
  line: u32,
  column: u32,
  parse: bool,
) {
  let event = if parse {
    plain_error_event(scope)
  } else {
    error_event(scope, message, filename, line, column)
  };
  if worker == agent_id() {
    let global = yuzuko_core::global(scope);
    let _ = target::dispatch(scope, global, event);
    return;
  }
  let wrapper = OWNED.with(|slot| slot.borrow().get(&worker).cloned());
  let Some(wrapper) = wrapper else {
    return;
  };
  let target = v8::Local::new(scope, wrapper);
  let _ = target::dispatch(scope, target, event);
}

fn plain_error_event<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Object> {
  let built = crate::event::Event::new("error", false, true, false, true);
  let event = unsafe { yuzuko_core::op::wrap_instance(scope, built) };
  define_is_trusted(scope, event);
  event
}

fn error_event<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  message: String,
  filename: String,
  line: u32,
  column: u32,
) -> v8::Local<'s, v8::Object> {
  let _ = ErrorEvent::template(scope);
  let built = ErrorEvent::worker(
    scope,
    message,
    filename,
    f64::from(line),
    f64::from(column),
  );
  let event = unsafe { yuzuko_core::op::wrap_instance(scope, built) };
  define_is_trusted(scope, event);
  event
}

fn prototype<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  name: &str,
) -> Option<v8::Local<'s, v8::Object>> {
  let global = yuzuko_core::global(scope);
  let key = v8::String::new(scope, name)?;
  let ctor = global.get(scope, key.into())?;
  let ctor = v8::Local::<v8::Object>::try_from(ctor).ok()?;
  let proto_key = v8::String::new(scope, "prototype")?;
  let proto = ctor.get(scope, proto_key.into())?;
  v8::Local::<v8::Object>::try_from(proto).ok()
}

fn install_location(scope: &mut v8::PinScope, global: v8::Local<v8::Object>) {
  let parts = worker_location();
  let location = v8::Object::new(scope);
  set_string(scope, location, "href", &parts.href);
  set_string(scope, location, "origin", &parts.origin);
  set_string(scope, location, "protocol", &parts.protocol);
  set_string(scope, location, "host", &parts.host);
  set_string(scope, location, "hostname", &parts.hostname);
  set_string(scope, location, "port", &parts.port);
  set_string(scope, location, "pathname", &parts.pathname);
  set_string(scope, location, "search", &parts.search);
  set_string(scope, location, "hash", &parts.hash);
  if let Some(proto) = prototype(scope, "WorkerLocation") {
    let _ = location.set_prototype(scope, proto.into());
  }
  yuzuko_core::set_value(scope, global, "location", location.into());
}

fn set_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let Some(text) = v8::String::new(scope, value) else {
    return;
  };
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  // Sloppy assignment leaves the value in place and does not throw.
  let mut descriptor =
    v8::PropertyDescriptor::new_from_value_writable(text.into(), false);
  descriptor.set_enumerable(true);
  descriptor.set_configurable(true);
  let _ = object.define_property(scope, key.into(), &descriptor);
}

fn import_scripts(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if worker_is_module() {
    yuzuko_core::throw_type(
      scope,
      "importScripts is not available in a module worker",
    );
    return;
  }
  if args.length() == 0 {
    return;
  }
  // Parse every URL first. A blob URL's bytes are captured here, before
  // any script runs, so revokeObjectURL inside an earlier script does not
  // fail a later URL of this call.
  let sandbox = yuzuko_core::entry_dir();
  let mut imports = Vec::new();
  for index in 0..args.length() {
    let spec = rust_string(scope, args.get(index));
    let url = match resolve_specifier(&spec) {
      Ok(url) => url,
      Err(error) => {
        error.into_op().throw(scope);
        return;
      }
    };
    // A `data:` or `blob:` script needs a JavaScript MIME type, as a
    // fetched one does. An unknown blob URL fails in the load below.
    if (url.starts_with("data:") || url.starts_with("blob:"))
      && let Some(mime) = yuzuko_winter::local_url_type(&url)
      && !yuzuko_winter::is_javascript_mime(&mime)
    {
      throw_script(
        scope,
        ScriptError::Network(format!(
          "The worker script MIME type is not JavaScript: {mime}"
        )),
      );
      return;
    }
    let captured = if url.starts_with("blob:") {
      Some(
        load_worker_source(&url, sandbox.as_deref())
          .map(|loaded| loaded.text)
          .map_err(script_error),
      )
    } else {
      None
    };
    imports.push((url, captured));
  }
  for (url, captured) in imports {
    let text = match captured {
      Some(Ok(text)) => text,
      Some(Err(error)) => {
        throw_script(scope, error);
        return;
      }
      None => {
        if (url.starts_with("http:") || url.starts_with("https:"))
          && let Ok(parsed) = url::Url::parse(&url)
        {
          let host = parsed.host_str().unwrap_or("");
          let port = parsed.port_or_known_default().unwrap_or(0);
          if let Err(error) = yuzuko_core::check_net(host, port) {
            error.throw(scope);
            return;
          }
        }
        match load_import_script(&url, sandbox.as_deref()) {
          Ok(text) => text,
          Err(error) => {
            throw_script(scope, error);
            return;
          }
        }
      }
    };
    if let Err(error) = eval_classic_in_worker(scope, &url, &text) {
      match error {
        ImportScriptError::Parse {
          message,
          line,
          column,
        } => {
          note_script_site(url, line, column);
          throw_syntax(scope, &syntax_detail(&message));
        }
        ImportScriptError::Thrown {
          error,
          line,
          column,
        } => {
          // A nested `importScripts` already recorded the script that failed.
          if !yuzuko_core::has_script_site() {
            note_script_site(url, line, column);
          }
          let error = v8::Local::new(scope, error);
          scope.throw_exception(error);
        }
        // The TryCatch in the script evaluation rethrows this into the
        // caller. Do not report it and do not enter V8 again.
        ImportScriptError::Terminated => {}
        ImportScriptError::Exit => {}
      }
      return;
    }
  }
}

enum ScriptError {
  Network(String),
  Denied { name: String, message: String },
}

fn script_error(error: yuzuko_core::WorkerLoadError) -> ScriptError {
  match error {
    yuzuko_core::WorkerLoadError::Message(message) => {
      ScriptError::Network(message)
    }
    yuzuko_core::WorkerLoadError::Denied { name, message } => {
      ScriptError::Denied { name, message }
    }
  }
}

fn syntax_detail(text: &str) -> String {
  let line = text.lines().next().unwrap_or(text).trim();
  let detail = line
    .split_once("SyntaxError:")
    .map(|(_, rest)| rest.trim())
    .unwrap_or(line);
  if detail.is_empty() {
    "The script could not be parsed".to_string()
  } else {
    detail.to_string()
  }
}

fn throw_syntax(scope: &mut v8::PinScope, message: &str) {
  let Some(message) = v8::String::new(scope, message) else {
    return;
  };
  let error = v8::Exception::syntax_error(scope, message);
  scope.throw_exception(error);
}

fn throw_script(scope: &mut v8::PinScope, error: ScriptError) {
  match error {
    ScriptError::Network(message) => {
      OpError::dom("NetworkError", message).throw(scope);
    }
    ScriptError::Denied { name, message } => {
      OpError::dom(name, message).throw(scope);
    }
  }
}

fn load_import_script(
  url: &str,
  sandbox: Option<&std::path::Path>,
) -> Result<String, ScriptError> {
  if url.starts_with("http:") || url.starts_with("https:") {
    #[cfg(feature = "fetch")]
    {
      return fetch_import_script(url);
    }
  }
  load_worker_source(url, sandbox)
    .map(|loaded| loaded.text)
    .map_err(script_error)
}

#[cfg(feature = "fetch")]
fn fetch_import_script(url: &str) -> Result<String, ScriptError> {
  let (status, headers, body) = match yuzuko_winter::read_get(url) {
    Ok(fetched) => fetched,
    Err(yuzuko_winter::HttpFailure::Denied { name, message }) => {
      return Err(ScriptError::Denied { name, message });
    }
    Err(yuzuko_winter::HttpFailure::Abort) => {
      return Err(ScriptError::Network(
        "The operation was aborted".to_string(),
      ));
    }
    Err(
      yuzuko_winter::HttpFailure::Type(message)
      | yuzuko_winter::HttpFailure::Network(message),
    ) => return Err(ScriptError::Network(message)),
  };
  if !(200..300).contains(&status) {
    return Err(ScriptError::Network(format!(
      "The worker script could not be loaded: {url}"
    )));
  }
  let mime = headers
    .iter()
    .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    .map(|(_, value)| value.as_str())
    .unwrap_or("");
  if !yuzuko_winter::is_javascript_mime(mime) {
    return Err(ScriptError::Network(format!(
      "The worker script MIME type is not JavaScript: {mime}"
    )));
  }
  String::from_utf8(body)
    .map_err(|error| ScriptError::Network(error.to_string()))
}

fn install_global_post_message(
  scope: &mut v8::PinScope,
  proto: v8::Local<v8::Object>,
) {
  let _ = yuzuko_core::try_define_function(
    scope,
    proto,
    "postMessage",
    1,
    global_post_message,
  );
}

fn global_post_message(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if args.length() == 0 {
    yuzuko_core::throw_type(scope, "Not enough arguments");
    return;
  }
  let message = args.get(0);
  let transfer = if args.length() > 1 {
    args.get(1)
  } else {
    v8::undefined(scope).into()
  };
  let id = agent_id();
  let Some(parent) = parent_agent(id) else {
    return;
  };
  let message = rooted(scope, message);
  let transfer = rooted(scope, transfer);
  let (parcel, ports) = match prepare_message(scope, message, transfer, parent)
  {
    Ok(prepared) => prepared,
    Err(error) => {
      error.throw(scope);
      return;
    }
  };
  post_inbound(
    parent,
    Inbound::Script {
      worker: id,
      parcel,
      ports,
    },
  );
}

fn close_worker(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  yuzuko_core::close_worker(agent_id());
}

fn rooted<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> v8::Local<'s, v8::Value> {
  let global = v8::Global::new(scope, value);
  v8::Local::new(scope, global)
}

/// Restores the cross-agent flag around a transfer that follows serialization.
pub(crate) struct CrossAgentRestore {
  enabled: bool,
  target: u64,
}

impl CrossAgentRestore {
  pub(crate) fn enter(enabled: bool, target: u64) -> Self {
    let previous = Self {
      enabled: yuzuko_core::cross_agent(),
      target: yuzuko_core::cross_target(),
    };
    yuzuko_core::set_cross_agent(enabled, target);
    previous
  }
}

impl Drop for CrossAgentRestore {
  fn drop(&mut self) {
    yuzuko_core::set_cross_agent(self.enabled, self.target);
  }
}

fn prepare_message<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  message: v8::Local<'s, v8::Value>,
  transfer: v8::Local<'s, v8::Value>,
  target: u64,
) -> Result<(yuzuko_core::Parcel, Vec<u64>), OpError> {
  let (objects, buffers) = crate::message::transfer_parts(scope, transfer)?;
  let parcel = match yuzuko_core::serialize_parcel(
    scope, message, &objects, &buffers, target,
  ) {
    Ok(parcel) => parcel,
    Err(Some(thrown)) => return Err(OpError::Thrown(Box::new(thrown))),
    Err(None) => {
      return Err(OpError::dom(
        "DataCloneError",
        "The object could not be cloned.",
      ));
    }
  };
  // Serialization restores the previous cross-agent flag. A port the value
  // did not reach is still open, and moving it has to target this agent.
  let _restore = CrossAgentRestore::enter(true, target);
  let ports = crate::message::transfer_listed_ports(scope, &objects)?;
  Ok((parcel, ports))
}

#[repr(C)]
struct WorkerGlobalScope {
  base: EventTarget,
}

unsafe impl v8::cppgc::GarbageCollected for WorkerGlobalScope {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WorkerGlobalScope"
  }
}

#[op(name = "WorkerGlobalScope", inherit = EventTarget)]
impl WorkerGlobalScope {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }
}

#[repr(C)]
struct DedicatedWorkerGlobalScope {
  base: WorkerGlobalScope,
}

unsafe impl v8::cppgc::GarbageCollected for DedicatedWorkerGlobalScope {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"DedicatedWorkerGlobalScope"
  }
}

#[op(name = "DedicatedWorkerGlobalScope", inherit = WorkerGlobalScope)]
impl DedicatedWorkerGlobalScope {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }
}

struct WorkerLocation;

unsafe impl v8::cppgc::GarbageCollected for WorkerLocation {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WorkerLocation"
  }
}

#[op(name = "WorkerLocation")]
impl WorkerLocation {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }
}

struct WorkerNavigator;

unsafe impl v8::cppgc::GarbageCollected for WorkerNavigator {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WorkerNavigator"
  }
}

#[op(name = "WorkerNavigator")]
impl WorkerNavigator {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  // The dedicated-worker navigator is a plain object. These getters stay on
  // the prototype and accept that object, so they do not brand-check `this`.
  #[getter]
  fn app_code_name(#[this] _navigator: v8::Local<v8::Object>) -> &'static str {
    "Mozilla"
  }

  #[getter]
  fn app_name(#[this] _navigator: v8::Local<v8::Object>) -> &'static str {
    "Netscape"
  }

  #[getter]
  fn app_version(#[this] _navigator: v8::Local<v8::Object>) -> &'static str {
    "5.0"
  }

  #[getter]
  fn product(#[this] _navigator: v8::Local<v8::Object>) -> &'static str {
    "Gecko"
  }

  #[getter]
  fn on_line(#[this] _navigator: v8::Local<v8::Object>) -> bool {
    yuzuko_core::on_line()
  }

  #[getter]
  fn language(#[this] _navigator: v8::Local<v8::Object>) -> String {
    yuzuko_core::primary_language()
  }

  #[getter]
  fn languages(
    #[this] _navigator: v8::Local<v8::Object>,
    scope: &mut v8::PinScope,
  ) -> Js {
    let array = yuzuko_core::languages_array(scope);
    Js::new(scope, array)
  }
}

#[repr(C)]
struct Worker {
  base: EventTarget,
  id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for Worker {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"Worker"
  }
}

#[op(
  inherit = EventTarget,
  inspect = ["onerror", "onmessage", "onmessageerror"]
)]
impl Worker {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Worker, OpError> {
    if args.length() < 1 {
      return Err(OpError::type_("Worker requires a URL"));
    }
    let options = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    let (kind, name) = read_options(scope, options)?;
    let parent = yuzuko_core::telemetry::read_context(scope);
    let first = args.get(0);
    let script = if let Some(url) = module_source_url(scope, first) {
      if kind == WorkerKind::Classic {
        return Err(OpError::type_(
          "Worker type must be module when the script is a ModuleSource",
        ));
      }
      WorkerScript {
        url,
        kind: ScriptKind::Module,
        name,
        sandbox: yuzuko_core::entry_dir(),
        parent: parent.clone(),
      }
    } else if first.is_wasm_module_object() {
      return Err(OpError::type_(
        "A WebAssembly.Module is not a worker script",
      ));
    } else {
      let spec = rust_string(scope, first);
      let url = resolve_specifier(&spec).map_err(|error| error.into_op())?;
      WorkerScript {
        url,
        kind: if kind == WorkerKind::Module {
          ScriptKind::Module
        } else {
          ScriptKind::Classic
        },
        name,
        sandbox: yuzuko_core::entry_dir(),
        parent,
      }
    };
    let id = spawn_worker(agent_id(), script).map_err(OpError::type_)?;
    if let Some(owner) = yuzuko_core::caller_module_url(scope) {
      yuzuko_core::set_worker_owner(id, owner);
    }
    Ok(Worker {
      base: EventTarget::new(),
      id,
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    release_finished();
    OWNED.with(|slot| {
      slot
        .borrow_mut()
        .insert(self.id, v8::Global::new(scope, object));
    });
  }

  fn post_message(
    &self,
    scope: &mut v8::PinScope,
    message: v8::Local<v8::Value>,
    transfer: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    let transfer = transfer.unwrap_or_else(|| v8::undefined(scope).into());
    let message = rooted(scope, message);
    let transfer = rooted(scope, transfer);
    // HTML runs structured clone before the worker's liveness is consulted.
    // A terminated worker still detaches the transfer list, then the message
    // is dropped.
    let (parcel, ports) = prepare_message(scope, message, transfer, self.id)?;
    if !agent_alive(self.id) {
      return Ok(());
    }
    post_inbound(
      self.id,
      Inbound::Script {
        worker: self.id,
        parcel,
        ports,
      },
    );
    Ok(())
  }

  fn terminate(&self) {
    terminate_worker(self.id);
    // Its queued events were discarded with it.
    OWNED.with(|slot| slot.borrow_mut().remove(&self.id));
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkerKind {
  Unspecified,
  Classic,
  Module,
}

fn read_options(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(WorkerKind, String), OpError> {
  if value.is_null_or_undefined() {
    return Ok((WorkerKind::Unspecified, String::new()));
  }
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("Worker options are not an object"))?;
  let mut kind = WorkerKind::Unspecified;
  if let Some(value) = object_get(scope, object, "type")
    && !value.is_undefined()
  {
    match rust_string(scope, value).as_str() {
      "classic" => kind = WorkerKind::Classic,
      "module" => kind = WorkerKind::Module,
      _ => {
        return Err(OpError::type_("Worker type must be classic or module"));
      }
    }
  }
  let mut name = String::new();
  if let Some(value) = object_get(scope, object, "name")
    && !value.is_undefined()
  {
    name = rust_string(scope, value);
  }
  Ok((kind, name))
}

fn object_get<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<v8::Local<'s, v8::Value>> {
  let key = v8::String::new(scope, name)?;
  object.get(scope, key.into())
}

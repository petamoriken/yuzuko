//! Process-wide OpenTelemetry hooks.
//!
//! The hooks are no-ops until `yuzuko_otel` installs them. A build without
//! that crate never exports. `read_context` and `publish_context` stay here
//! so the HTTP server can publish a server span without linking an exporter.

use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSeverity {
  Debug,
  Info,
  Warn,
  Error,
}

/// A W3C trace context carried on the realm's continuation.
#[derive(Clone, Debug)]
pub struct TraceLink {
  pub trace_id: [u8; 16],
  pub span_id: [u8; 8],
  pub sampled: bool,
  pub recording: bool,
  pub tracestate: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpanToken(pub u64);

#[derive(Clone, Debug)]
pub struct ClientSpan {
  pub token: SpanToken,
  pub traceparent: String,
  pub tracestate: String,
}

pub struct ClientCall {
  pub method: String,
  pub url: String,
  pub parent: Option<TraceLink>,
}

#[derive(Clone, Debug)]
pub struct ServerSpan {
  pub token: SpanToken,
  pub context: TraceLink,
}

pub struct ServerCall {
  pub method: String,
  pub target: String,
  pub version: String,
  pub scheme: String,
  pub body_len: usize,
  pub received: Instant,
  pub server: SocketAddr,
  pub traceparent: Option<String>,
  pub tracestate: Option<String>,
  pub parent: Option<TraceLink>,
}

pub struct ServerEnd {
  pub token: SpanToken,
  pub status: Option<u16>,
  pub response_len: usize,
  pub error: Option<String>,
}

/// One log attribute. `Texts` is a string array.
pub enum LogValue {
  Text(String),
  Texts(Vec<String>),
}

pub struct LogField {
  pub key: &'static str,
  pub value: LogValue,
}

/// Console lines follow `OTEL_YUZUKO_CONSOLE`. Runtime lines do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSource {
  Console,
  Runtime,
}

type BeginClient = fn(ClientCall) -> Option<ClientSpan>;
type EndClient = fn(SpanToken, Option<u16>, bool);
type BeginServer = fn(ServerCall) -> Option<ServerSpan>;
type EndServer = fn(ServerEnd);
type EmitLog =
  fn(LogSeverity, &str, Option<&TraceLink>, &[LogField], LogSource);

pub type ScopeHook =
  &'static (dyn for<'s, 'i> Fn(&mut v8::PinScope<'s, 'i>) + Sync);

struct HookFns {
  begin_client: BeginClient,
  end_client: EndClient,
  begin_server: BeginServer,
  end_server: EndServer,
  emit_log: EmitLog,
}

fn begin_client_noop(_: ClientCall) -> Option<ClientSpan> {
  None
}

fn end_client_noop(_: SpanToken, _: Option<u16>, _: bool) {}

fn begin_server_noop(_: ServerCall) -> Option<ServerSpan> {
  None
}

fn end_server_noop(_: ServerEnd) {}

fn emit_log_noop(
  _: LogSeverity,
  _: &str,
  _: Option<&TraceLink>,
  _: &[LogField],
  _: LogSource,
) {
}

static HOOKS: Mutex<HookFns> = Mutex::new(HookFns {
  begin_client: begin_client_noop,
  end_client: end_client_noop,
  begin_server: begin_server_noop,
  end_server: end_server_noop,
  emit_log: emit_log_noop,
});

static FLUSH: Mutex<Option<ScopeHook>> = Mutex::new(None);
static SUPPRESS: AtomicBool = AtomicBool::new(false);

fn hooks() -> HookFns {
  let guard = HOOKS.lock().unwrap_or_else(|error| error.into_inner());
  HookFns {
    begin_client: guard.begin_client,
    end_client: guard.end_client,
    begin_server: guard.begin_server,
    end_server: guard.end_server,
    emit_log: guard.emit_log,
  }
}

pub fn set_hooks(
  begin_client: BeginClient,
  end_client: EndClient,
  begin_server: BeginServer,
  end_server: EndServer,
  emit_log: EmitLog,
) {
  let mut guard = HOOKS.lock().unwrap_or_else(|error| error.into_inner());
  guard.begin_client = begin_client;
  guard.end_client = end_client;
  guard.begin_server = begin_server;
  guard.end_server = end_server;
  guard.emit_log = emit_log;
}

pub fn set_flush(hook: ScopeHook) {
  *FLUSH.lock().unwrap_or_else(|error| error.into_inner()) = Some(hook);
}

pub fn set_suppress_stdio(suppress: bool) {
  SUPPRESS.store(suppress, Ordering::Release);
}

pub fn suppress_stdio() -> bool {
  SUPPRESS.load(Ordering::Acquire)
}

pub fn begin_client(call: ClientCall) -> Option<ClientSpan> {
  (hooks().begin_client)(call)
}

pub fn end_client(token: SpanToken, status: Option<u16>, failed: bool) {
  (hooks().end_client)(token, status, failed);
}

pub fn begin_server(call: ServerCall) -> Option<ServerSpan> {
  (hooks().begin_server)(call)
}

pub fn end_server(end: ServerEnd) {
  (hooks().end_server)(end);
}

pub fn emit_log(
  severity: LogSeverity,
  line: &str,
  context: Option<&TraceLink>,
  fields: &[LogField],
  source: LogSource,
) {
  (hooks().emit_log)(severity, line, context, fields, source);
}

/// `exception.type`, `exception.message`, and `exception.stacktrace` for a
/// native error. A throwing getter yields no fields.
pub fn exception_fields(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Vec<LogField> {
  if !value.is_native_error() {
    return Vec::new();
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Vec::new();
  };
  let type_name = object.get_constructor_name().to_rust_string_lossy(scope);
  let type_name = if type_name.is_empty() {
    "Error".to_string()
  } else {
    type_name
  };
  let Ok(message) = property_string(scope, object, "message") else {
    return Vec::new();
  };
  let Ok(stack) = property_string(scope, object, "stack") else {
    return Vec::new();
  };
  let mut fields = vec![
    LogField {
      key: "exception.type",
      value: LogValue::Text(type_name),
    },
    LogField {
      key: "exception.message",
      value: LogValue::Text(message),
    },
  ];
  if !stack.is_empty() {
    fields.push(LogField {
      key: "exception.stacktrace",
      value: LogValue::Text(stack),
    });
  }
  fields
}

fn property_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<String, ()> {
  v8::tc_scope!(let tc, scope);
  let Some(key) = v8::String::new(tc, name) else {
    return Err(());
  };
  match object.get(tc, key.into()) {
    Some(value) if value.is_string() => Ok(value.to_rust_string_lossy(tc)),
    Some(_) => Ok(String::new()),
    None if tc.exception().is_some() => Err(()),
    None => Ok(String::new()),
  }
}

/// Runs observable callbacks on this realm. Does not export.
pub fn flush_scope(scope: &mut v8::PinScope) {
  let hook = *FLUSH.lock().unwrap_or_else(|error| error.into_inner());
  if let Some(hook) = hook {
    hook(scope);
  }
}

/// Reads `traceId` and `spanId` from the continuation, skipping interceptors.
pub fn read_context(scope: &mut v8::PinScope) -> Option<TraceLink> {
  let value = scope.get_continuation_preserved_embedder_data();
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return None;
  };
  let trace_id = hex_field::<16>(scope, object, "traceId")?;
  let span_id = hex_field::<8>(scope, object, "spanId")?;
  if trace_id == [0; 16] || span_id == [0; 8] {
    return None;
  }
  Some(TraceLink {
    trace_id,
    span_id,
    sampled: bool_field(scope, object, "sampled").unwrap_or(false),
    recording: bool_field(scope, object, "recording").unwrap_or(false),
    tracestate: string_field(scope, object, "tracestate").unwrap_or_default(),
  })
}

/// Publishes a server span as own data. There is no token on the object, so
/// a later `end()` from JavaScript does not close the runtime span.
pub fn publish_context(scope: &mut v8::PinScope, link: &TraceLink) {
  let object = v8::Object::new(scope);
  let trace = hex_encode(&link.trace_id);
  let span = hex_encode(&link.span_id);
  data_string(scope, object, "traceId", &trace);
  data_string(scope, object, "spanId", &span);
  data_bool(scope, object, "sampled", link.sampled);
  data_bool(scope, object, "recording", link.recording);
  data_string(scope, object, "tracestate", &link.tracestate);
  scope.set_continuation_preserved_embedder_data(object.into());
}

fn data_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let Some(text) = v8::String::new(scope, value) else {
    return;
  };
  let _ = object.create_data_property(scope, key.into(), text.into());
}

fn data_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: bool,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let flag = v8::Boolean::new(scope, value);
  let _ = object.create_data_property(scope, key.into(), flag.into());
}

fn string_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<String> {
  let key = v8::String::new(scope, name)?;
  let value = object.get_real_named_property(scope, key.into())?;
  if !value.is_string() {
    return None;
  }
  Some(value.to_rust_string_lossy(scope))
}

fn bool_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<bool> {
  let key = v8::String::new(scope, name)?;
  let value = object.get_real_named_property(scope, key.into())?;
  if value.is_true() {
    Some(true)
  } else if value.is_false() {
    Some(false)
  } else {
    None
  }
}

fn hex_field<const N: usize>(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<[u8; N]> {
  let text = string_field(scope, object, name)?;
  if text.len() != N * 2 {
    return None;
  }
  let mut out = [0; N];
  for (index, byte) in out.iter_mut().enumerate() {
    *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
  }
  Some(out)
}

thread_local! {
  static LEASED_SCOPE: std::cell::Cell<*mut ()> =
    const { std::cell::Cell::new(std::ptr::null_mut()) };
}

/// Remembers the active scope so a permission check on this thread can read
/// the continuation and the stack. The pointer is valid until this lease drops.
pub struct ScopeLease {
  previous: *mut (),
}

impl ScopeLease {
  pub fn enter(scope: &mut v8::PinScope) -> Self {
    let current = scope as *mut v8::PinScope as *mut ();
    let previous = LEASED_SCOPE.with(|cell| cell.replace(current));
    Self { previous }
  }
}

impl Drop for ScopeLease {
  fn drop(&mut self) {
    LEASED_SCOPE.with(|cell| cell.set(self.previous));
  }
}

/// Runs `body` on the leased scope. `None` when this thread has no scope.
pub fn with_scope<R>(body: impl FnOnce(&mut v8::PinScope) -> R) -> Option<R> {
  let ptr = LEASED_SCOPE.with(|cell| cell.get());
  if ptr.is_null() {
    return None;
  }
  // The event loop still holds this scope. The lease is the only way back to
  // it from a permission check, and the check copies the strings out before
  // it returns.
  let scope = unsafe { &mut *(ptr as *mut v8::PinScope) };
  Some(body(scope))
}

fn hex_encode(bytes: &[u8]) -> String {
  const HEX: &[u8; 16] = b"0123456789abcdef";
  let mut out = String::with_capacity(bytes.len() * 2);
  for byte in bytes {
    out.push(HEX[(byte >> 4) as usize] as char);
    out.push(HEX[(byte & 0xf) as usize] as char);
  }
  out
}

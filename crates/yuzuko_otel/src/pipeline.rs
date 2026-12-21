//! Live spans, cumulative metrics, and the export thread.
//!
//! Console spans and logs are written when they finish. OTLP batches them.
//! Metrics are exported by the background thread, or once at shutdown when
//! that thread was not started. Observable callbacks only fill this state.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;
use yuzuko_core::telemetry::{
  ClientCall, ClientSpan, LogField, LogSeverity, LogSource, LogValue,
  ServerCall, ServerEnd, ServerSpan, SpanToken, TraceLink,
};

use crate::attr::{Attr, KeyValue, push_attr};
use crate::config::{Config, ConsoleMode, ExporterKind, VERSION};
use crate::export::proto::{
  EventOut, LinkOut, LogOut, MetricKind, MetricOut, PointOut, SpanOut,
};
use crate::export::{self, format_log, format_span};
use crate::id::{
  self, format_traceparent, parse_traceparent, random_id, should_sample,
};

const RUNTIME_SCOPE: &str = "yuzuko";
pub(crate) const DURATION_BOUNDS: [f64; 14] = [
  0.005, 0.01, 0.025, 0.05, 0.075, 0.1, 0.25, 0.5, 0.75, 1.0, 2.5, 5.0, 7.5,
  10.0,
];
const SIZE_BOUNDS: [f64; 9] = [
  0.0,
  100.0,
  1000.0,
  10_000.0,
  100_000.0,
  1_000_000.0,
  10_000_000.0,
  100_000_000.0,
  1_000_000_000.0,
];

static STATE: OnceLock<Arc<Shared>> = OnceLock::new();
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);

struct Shared {
  inner: Mutex<Pipeline>,
  wake: Condvar,
}

struct Pipeline {
  config: Config,
  next_id: u64,
  spans: HashMap<u64, LiveSpan>,
  traces: VecDeque<SpanOut>,
  logs: VecDeque<LogOut>,
  instruments: Vec<Instrument>,
  resource: Vec<KeyValue>,
  metric_now: bool,
  trace_due: Option<Instant>,
  log_due: Option<Instant>,
  metric_due: Instant,
}

struct LiveSpan {
  span: SpanOut,
  recording: bool,
  server: Option<ServerMeta>,
}

#[derive(Clone)]
struct ServerMeta {
  method: String,
  scheme: String,
  version: String,
  address: String,
  port: u16,
  body_len: usize,
  received: Instant,
  active: Vec<KeyValue>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstrumentKind {
  Counter,
  UpDown,
  Histogram,
  Gauge,
  ObsCounter,
  ObsUpDown,
  ObsGauge,
}

struct Instrument {
  name: String,
  description: String,
  unit: String,
  kind: InstrumentKind,
  scope_name: String,
  scope_version: String,
  bounds: Vec<f64>,
  start: u64,
  points: Vec<Point>,
}

struct Point {
  attributes: Vec<KeyValue>,
  value: f64,
  count: u64,
  sum: f64,
  buckets: Vec<u64>,
  min: f64,
  max: f64,
  has_extrema: bool,
}

struct Started {
  token: u64,
  trace_id: [u8; 16],
  span_id: [u8; 8],
  sampled: bool,
  recording: bool,
  tracestate: String,
}

struct AfterUnlock {
  span: Option<SpanOut>,
  log: Option<LogOut>,
  wake: bool,
}

impl AfterUnlock {
  fn none() -> Self {
    Self {
      span: None,
      log: None,
      wake: false,
    }
  }
}

struct Measurement {
  name: String,
  description: String,
  unit: String,
  kind: InstrumentKind,
  scope_name: String,
  scope_version: String,
  bounds: Vec<f64>,
  value: f64,
  absolute: bool,
  force_add: bool,
  attributes: Vec<KeyValue>,
}

pub fn start(config: Config) -> Result<(), String> {
  let propagators = config.propagators;
  let spawn_thread = needs_thread(&config);
  let resource = config
    .resource
    .iter()
    .map(|(key, value)| KeyValue {
      key: key.clone(),
      value: Attr::Str(value.clone()),
    })
    .collect();
  let metric_due = Instant::now() + config.metric_interval;
  let shared = Arc::new(Shared {
    inner: Mutex::new(Pipeline {
      config,
      next_id: 1,
      spans: HashMap::new(),
      traces: VecDeque::new(),
      logs: VecDeque::new(),
      instruments: Vec::new(),
      resource,
      metric_now: false,
      trace_due: None,
      log_due: None,
      metric_due,
    }),
    wake: Condvar::new(),
  });
  if STATE.set(shared.clone()).is_err() {
    return Ok(());
  }
  crate::propagators::install(propagators);
  if spawn_thread {
    let handle = std::thread::Builder::new()
      .name("yuzuko-otel".to_string())
      .spawn(move || batch_loop(shared))
      .map_err(|error| error.to_string())?;
    *THREAD.lock().unwrap_or_else(|error| error.into_inner()) = Some(handle);
  }
  Ok(())
}

pub fn shutdown() {
  STOP.store(true, Ordering::Release);
  if let Some(shared) = STATE.get() {
    shared.wake.notify_all();
  }
  let handle = THREAD
    .lock()
    .unwrap_or_else(|error| error.into_inner())
    .take();
  if let Some(handle) = handle {
    let _ = handle.join();
    return;
  }
  export_metrics_now();
}

pub fn poke_metrics() {
  let Some(shared) = STATE.get() else {
    return;
  };
  {
    let mut state = lock(shared);
    state.metric_now = true;
  }
  shared.wake.notify_one();
}

pub fn export_enabled() -> bool {
  STATE.get().is_some()
}

pub fn metrics_active() -> bool {
  let Some(shared) = STATE.get() else {
    return false;
  };
  lock(shared).config.metrics.kind != ExporterKind::None
}

pub fn metric_interval() -> Duration {
  STATE
    .get()
    .map(|shared| lock(shared).config.metric_interval)
    .unwrap_or(Duration::from_secs(60))
}

pub fn begin_client(call: ClientCall) -> Option<ClientSpan> {
  with_state(|state| {
    let parent = call.parent.as_ref();
    let (scheme, path, query) = url_parts(&call.url);
    let mut attributes = vec![
      (
        String::from("http.request.method"),
        Attr::Str(call.method.clone()),
      ),
      (String::from("url.full"), Attr::Str(call.url)),
      (String::from("url.scheme"), Attr::Str(scheme)),
      (String::from("url.path"), Attr::Str(path)),
    ];
    if let Some(query) = query {
      attributes.push((String::from("url.query"), Attr::Str(query)));
    }
    let started = open_span(
      state,
      &SpanRequest {
        name: call.method.clone(),
        kind: 3,
        parent_trace: parent.map(|parent| parent.trace_id),
        parent_span: parent.map(|parent| parent.span_id),
        parent_sampled: parent.map(|parent| parent.sampled),
        tracestate: parent
          .map(|parent| parent.tracestate.clone())
          .unwrap_or_default(),
        attributes,
        links: Vec::new(),
        start: id::unix_nanos_now(),
        scope_name: RUNTIME_SCOPE.to_string(),
        scope_version: VERSION.to_string(),
        server: None,
      },
    );
    (client_span(started), AfterUnlock::none())
  })
}

pub fn end_client(token: SpanToken, status: Option<u16>, failed: bool) {
  let _ = with_state(|state| {
    let Some(mut live) = state.spans.remove(&token.0) else {
      return ((), AfterUnlock::none());
    };
    if let Some(status) = status {
      push_span(
        state,
        &mut live.span,
        "http.status_code",
        Attr::Int(i64::from(status)),
      );
    }
    if failed || status.is_some_and(|status| status >= 400) {
      live.span.status_code = 2;
    }
    ((), finish(state, live, id::unix_nanos_now()))
  });
}

pub fn begin_server(call: ServerCall) -> Option<ServerSpan> {
  with_state(|state| {
    let RemoteParent {
      trace_id: parent_trace,
      span_id: parent_span,
      sampled: parent_sampled,
      tracestate,
    } = server_parent(&call);
    let (address, port) = (call.server.ip().to_string(), call.server.port());
    let (path, query) = split_target(&call.target);
    let scheme = call.scheme.clone();
    let mut attributes = vec![
      (
        String::from("http.request.method"),
        Attr::Str(call.method.clone()),
      ),
      (
        String::from("url.full"),
        Attr::Str(server_full(&scheme, call.server, &call.target)),
      ),
      (String::from("url.scheme"), Attr::Str(scheme.clone())),
      (String::from("url.path"), Attr::Str(path)),
      (
        String::from("network.protocol.version"),
        Attr::Str(call.version.clone()),
      ),
    ];
    if let Some(query) = query {
      attributes.push((String::from("url.query"), Attr::Str(query)));
    }
    let active = vec![
      KeyValue {
        key: String::from("http.request.method"),
        value: Attr::Str(call.method.clone()),
      },
      KeyValue {
        key: String::from("url.scheme"),
        value: Attr::Str(scheme.clone()),
      },
      KeyValue {
        key: String::from("server.address"),
        value: Attr::Str(address.clone()),
      },
      KeyValue {
        key: String::from("server.port"),
        value: Attr::Int(i64::from(port)),
      },
    ];
    let started = open_span(
      state,
      &SpanRequest {
        name: call.method.clone(),
        kind: 2,
        parent_trace,
        parent_span,
        parent_sampled,
        tracestate,
        attributes,
        links: Vec::new(),
        start: id::unix_nanos_now(),
        scope_name: RUNTIME_SCOPE.to_string(),
        scope_version: VERSION.to_string(),
        server: Some(ServerMeta {
          method: call.method,
          scheme,
          version: call.version,
          address,
          port,
          body_len: call.body_len,
          received: call.received,
          active,
        }),
      },
    );
    (
      ServerSpan {
        token: SpanToken(started.token),
        context: TraceLink {
          trace_id: started.trace_id,
          span_id: started.span_id,
          sampled: started.sampled,
          recording: started.recording,
          tracestate: started.tracestate,
        },
      },
      AfterUnlock::none(),
    )
  })
}

pub fn end_server(end: ServerEnd) {
  let _ = with_state(|state| {
    let Some(mut live) = state.spans.remove(&end.token.0) else {
      return ((), AfterUnlock::none());
    };
    if let Some(meta) = live.server.take() {
      record(state, gauge_delta(&meta.active, -1.0));
      let mut attrs = vec![
        KeyValue {
          key: String::from("http.request.method"),
          value: Attr::Str(meta.method),
        },
        KeyValue {
          key: String::from("url.scheme"),
          value: Attr::Str(meta.scheme.clone()),
        },
        KeyValue {
          key: String::from("network.protocol.version"),
          value: Attr::Str(meta.version),
        },
        KeyValue {
          key: String::from("server.address"),
          value: Attr::Str(meta.address),
        },
        KeyValue {
          key: String::from("server.port"),
          value: Attr::Int(i64::from(meta.port)),
        },
      ];
      if let Some(status) = end.status {
        let status = Attr::Int(i64::from(status));
        attrs.push(KeyValue {
          key: String::from("http.response.status_code"),
          value: status.clone(),
        });
        push_span(state, &mut live.span, "http.response.status_code", status);
      }
      if let Some(error) = end.error {
        let error = Attr::Str(error);
        attrs.push(KeyValue {
          key: String::from("error.type"),
          value: error.clone(),
        });
        push_span(state, &mut live.span, "error.type", error);
        live.span.status_code = 2;
      } else if end.status.is_some_and(|status| status >= 500) {
        live.span.status_code = 2;
      }
      let seconds = meta.received.elapsed().as_secs_f64();
      record(
        state,
        histogram(
          "http.server.request.duration",
          "s",
          &DURATION_BOUNDS,
          attrs.clone(),
          seconds,
        ),
      );
      record(
        state,
        histogram(
          "http.server.request.body.size",
          "By",
          &SIZE_BOUNDS,
          attrs.clone(),
          meta.body_len as f64,
        ),
      );
      if end.status.is_some() {
        record(
          state,
          histogram(
            "http.server.response.body.size",
            "By",
            &SIZE_BOUNDS,
            attrs,
            end.response_len as f64,
          ),
        );
      }
    }
    ((), finish(state, live, id::unix_nanos_now()))
  });
}

pub fn emit_log(
  severity: LogSeverity,
  line: &str,
  context: Option<&TraceLink>,
  fields: &[LogField],
  source: LogSource,
) {
  let (number, text) = match severity {
    LogSeverity::Debug => (5, "DEBUG"),
    LogSeverity::Info => (9, "INFO"),
    LogSeverity::Warn => (13, "WARN"),
    LogSeverity::Error => (17, "ERROR"),
  };
  let _ = with_state(|state| {
    if state.config.logs.kind == ExporterKind::None {
      return ((), AfterUnlock::none());
    }
    if source == LogSource::Console
      && state.config.console_mode == ConsoleMode::Ignore
    {
      return ((), AfterUnlock::none());
    }
    let mut attributes = Vec::new();
    let mut dropped = 0;
    for field in fields {
      let value = match &field.value {
        LogValue::Text(text) => Attr::Str(text.clone()),
        LogValue::Texts(texts) => Attr::Strs(texts.clone()),
      };
      push_attr(
        &mut attributes,
        &mut dropped,
        state.config.log_attribute_limit,
        state.config.attribute_value_length,
        field.key.to_string(),
        value,
      );
    }
    let log = LogOut {
      time_unix_nano: id::unix_nanos_now(),
      severity_number: number,
      severity_text: text.to_string(),
      body: line.to_string(),
      attributes,
      dropped_attributes: dropped,
      trace_id: context.map(|context| context.trace_id),
      span_id: context.map(|context| context.span_id),
      scope_name: RUNTIME_SCOPE.to_string(),
      scope_version: VERSION.to_string(),
    };
    ((), queue_log(state, log))
  });
}

pub fn span_start_json(text: &str) -> String {
  let Ok(value) = serde_json::from_str::<Value>(text) else {
    return started_json(&inert());
  };
  let Some(started) =
    with_state(|state| (start_from_json(state, &value), AfterUnlock::none()))
  else {
    return started_json(&inert());
  };
  started_json(&started)
}

pub fn span_update_json(text: &str) {
  let Ok(value) = serde_json::from_str::<Value>(text) else {
    return;
  };
  let _ = with_state(|state| ((), apply_update(state, &value)));
}

pub fn span_end_json(text: &str) {
  let Ok(value) = serde_json::from_str::<Value>(text) else {
    return;
  };
  let _ = with_state(|state| {
    let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
    let Some(live) = state.spans.remove(&id) else {
      return ((), AfterUnlock::none());
    };
    let end = value
      .get("end")
      .and_then(Value::as_str)
      .and_then(|text| text.parse().ok())
      .unwrap_or_else(id::unix_nanos_now);
    ((), finish(state, live, end))
  });
}

pub fn metric_json(text: &str) {
  let Ok(value) = serde_json::from_str::<Value>(text) else {
    return;
  };
  let _ = with_state(|state| {
    apply_metric(state, &value);
    ((), AfterUnlock::none())
  });
}

pub fn log_json(text: &str) {
  let Ok(value) = serde_json::from_str::<Value>(text) else {
    return;
  };
  let _ = with_state(|state| ((), apply_log(state, &value)));
}

fn needs_thread(config: &Config) -> bool {
  config.traces.kind == ExporterKind::Otlp
    || config.logs.kind == ExporterKind::Otlp
    || config.metrics.kind == ExporterKind::Otlp
    || config.metrics.kind == ExporterKind::Console
}

fn with_state<T>(
  f: impl FnOnce(&mut Pipeline) -> (T, AfterUnlock),
) -> Option<T> {
  let shared = STATE.get()?;
  let (value, after) = {
    let mut state = lock(shared);
    f(&mut state)
  };
  publish(shared, after);
  Some(value)
}

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Pipeline> {
  shared
    .inner
    .lock()
    .unwrap_or_else(|error| error.into_inner())
}

fn publish(shared: &Shared, after: AfterUnlock) {
  if let Some(span) = after.span {
    export::write_console(format_span(&span));
  }
  if let Some(log) = after.log {
    export::write_console(format_log(&log));
  }
  if after.wake {
    shared.wake.notify_one();
  }
}

struct SpanRequest {
  name: String,
  kind: i32,
  parent_trace: Option<[u8; 16]>,
  parent_span: Option<[u8; 8]>,
  parent_sampled: Option<bool>,
  tracestate: String,
  attributes: Vec<(String, Attr)>,
  links: Vec<LinkOut>,
  start: u64,
  scope_name: String,
  scope_version: String,
  server: Option<ServerMeta>,
}

fn open_span(state: &mut Pipeline, request: &SpanRequest) -> Started {
  let trace_id = request.parent_trace.unwrap_or_else(random_id);
  let span_id = random_id::<8>();
  let mut sampled = should_sample(
    state.config.sampler,
    state.config.ratio,
    &trace_id,
    request.parent_sampled,
  );
  let mut recording = sampled;
  if state.config.traces.kind == ExporterKind::None {
    sampled = false;
    recording = false;
  }
  let mut span = SpanOut {
    trace_id,
    span_id,
    parent_span_id: request.parent_span,
    tracestate: request.tracestate.clone(),
    name: request.name.clone(),
    kind: request.kind,
    start_unix_nano: request.start,
    end_unix_nano: request.start,
    attributes: Vec::new(),
    dropped_attributes: 0,
    events: Vec::new(),
    dropped_events: 0,
    links: Vec::new(),
    dropped_links: 0,
    status_code: 0,
    status_message: String::new(),
    scope_name: request.scope_name.clone(),
    scope_version: request.scope_version.clone(),
  };
  for (key, value) in &request.attributes {
    push_span(state, &mut span, key, value.clone());
  }
  for link in &request.links {
    push_link(state, &mut span, link.clone());
  }
  if let Some(meta) = &request.server {
    record(state, gauge_delta(&meta.active, 1.0));
  }
  let store = recording || request.server.is_some();
  let token = if store {
    let id = state.next_id;
    state.next_id = state.next_id.wrapping_add(1).max(1);
    state.spans.insert(
      id,
      LiveSpan {
        span,
        recording,
        server: request.server.clone(),
      },
    );
    id
  } else {
    0
  };
  Started {
    token,
    trace_id,
    span_id,
    sampled,
    recording,
    tracestate: request.tracestate.clone(),
  }
}

fn finish(state: &mut Pipeline, mut live: LiveSpan, end: u64) -> AfterUnlock {
  if !live.recording {
    return AfterUnlock::none();
  }
  live.span.end_unix_nano = end;
  queue_span(state, live.span)
}

fn queue_span(state: &mut Pipeline, span: SpanOut) -> AfterUnlock {
  match state.config.traces.kind {
    ExporterKind::Console => AfterUnlock {
      span: Some(span),
      log: None,
      wake: false,
    },
    ExporterKind::Otlp => {
      let wake = enqueue(
        &mut state.traces,
        &mut state.trace_due,
        state.config.bsp_delay,
        state.config.bsp_queue,
        span,
      );
      AfterUnlock {
        span: None,
        log: None,
        wake,
      }
    }
    ExporterKind::None => AfterUnlock::none(),
  }
}

fn queue_log(state: &mut Pipeline, log: LogOut) -> AfterUnlock {
  match state.config.logs.kind {
    ExporterKind::Console => AfterUnlock {
      span: None,
      log: Some(log),
      wake: false,
    },
    ExporterKind::Otlp => {
      let wake = enqueue(
        &mut state.logs,
        &mut state.log_due,
        state.config.blrp_delay,
        state.config.blrp_queue,
        log,
      );
      AfterUnlock {
        span: None,
        log: None,
        wake,
      }
    }
    ExporterKind::None => AfterUnlock::none(),
  }
}

fn enqueue<T>(
  queue: &mut VecDeque<T>,
  due: &mut Option<Instant>,
  delay: Duration,
  limit: usize,
  item: T,
) -> bool {
  if queue.len() >= limit {
    return false;
  }
  if due.is_none() {
    *due = Some(Instant::now() + delay);
  }
  queue.push_back(item);
  true
}

fn push_span(state: &Pipeline, span: &mut SpanOut, key: &str, value: Attr) {
  push_attr(
    &mut span.attributes,
    &mut span.dropped_attributes,
    state.config.span_attribute_limit,
    state.config.attribute_value_length,
    key.to_string(),
    value,
  );
}

fn push_link(state: &Pipeline, span: &mut SpanOut, mut link: LinkOut) {
  if span.links.len() >= state.config.span_link_limit {
    span.dropped_links = span.dropped_links.saturating_add(1);
    return;
  }
  let mut dropped = 0;
  let mut attributes = Vec::new();
  for item in link.attributes.drain(..) {
    push_attr(
      &mut attributes,
      &mut dropped,
      state.config.link_attribute_limit,
      state.config.attribute_value_length,
      item.key,
      item.value,
    );
  }
  link.attributes = attributes;
  link.dropped_attributes = dropped;
  span.links.push(link);
}

fn push_event(state: &Pipeline, span: &mut SpanOut, mut event: EventOut) {
  if span.events.len() >= state.config.span_event_limit {
    span.dropped_events = span.dropped_events.saturating_add(1);
    return;
  }
  let mut dropped = 0;
  let mut attributes = Vec::new();
  for item in event.attributes.drain(..) {
    push_attr(
      &mut attributes,
      &mut dropped,
      state.config.event_attribute_limit,
      state.config.attribute_value_length,
      item.key,
      item.value,
    );
  }
  event.attributes = attributes;
  event.dropped_attributes = dropped;
  span.events.push(event);
}

fn client_span(started: Started) -> ClientSpan {
  let inject = crate::propagators::tracecontext();
  ClientSpan {
    token: SpanToken(started.token),
    traceparent: if inject {
      format_traceparent(&started.trace_id, &started.span_id, started.sampled)
    } else {
      String::new()
    },
    tracestate: if inject {
      started.tracestate
    } else {
      String::new()
    },
  }
}

struct RemoteParent {
  trace_id: Option<[u8; 16]>,
  span_id: Option<[u8; 8]>,
  sampled: Option<bool>,
  tracestate: String,
}

fn server_parent(call: &ServerCall) -> RemoteParent {
  if crate::propagators::tracecontext()
    && let Some(header) = call.traceparent.as_deref()
    && let Some(parsed) = parse_traceparent(header)
  {
    return RemoteParent {
      trace_id: Some(parsed.trace_id),
      span_id: Some(parsed.span_id),
      sampled: Some(parsed.sampled),
      tracestate: call.tracestate.clone().unwrap_or_default(),
    };
  }
  if let Some(parent) = &call.parent {
    return RemoteParent {
      trace_id: Some(parent.trace_id),
      span_id: Some(parent.span_id),
      sampled: Some(parent.sampled),
      tracestate: parent.tracestate.clone(),
    };
  }
  RemoteParent {
    trace_id: None,
    span_id: None,
    sampled: None,
    tracestate: String::new(),
  }
}

fn server_full(scheme: &str, addr: SocketAddr, target: &str) -> String {
  match addr.ip() {
    IpAddr::V4(ip) => format!("{scheme}://{ip}:{}{target}", addr.port()),
    IpAddr::V6(ip) => format!("{scheme}://[{ip}]:{}{target}", addr.port()),
  }
}

fn split_target(target: &str) -> (String, Option<String>) {
  match target.split_once('?') {
    Some((path, query)) => (path.to_string(), Some(query.to_string())),
    None => (target.to_string(), None),
  }
}

fn url_parts(url: &str) -> (String, String, Option<String>) {
  let Ok(parsed) = url::Url::parse(url) else {
    return (String::new(), String::new(), None);
  };
  let path = if parsed.path().is_empty() {
    String::from("/")
  } else {
    parsed.path().to_string()
  };
  (
    parsed.scheme().to_string(),
    path,
    parsed.query().map(str::to_string),
  )
}

fn gauge_delta(attributes: &[KeyValue], delta: f64) -> Measurement {
  Measurement {
    name: String::from("http.server.active_requests"),
    description: String::new(),
    unit: String::from("{request}"),
    kind: InstrumentKind::Gauge,
    scope_name: RUNTIME_SCOPE.to_string(),
    scope_version: VERSION.to_string(),
    bounds: Vec::new(),
    value: delta,
    absolute: false,
    force_add: true,
    attributes: attributes.to_vec(),
  }
}

fn histogram(
  name: &str,
  unit: &str,
  bounds: &[f64],
  attributes: Vec<KeyValue>,
  value: f64,
) -> Measurement {
  Measurement {
    name: name.to_string(),
    description: String::new(),
    unit: unit.to_string(),
    kind: InstrumentKind::Histogram,
    scope_name: RUNTIME_SCOPE.to_string(),
    scope_version: VERSION.to_string(),
    bounds: bounds.to_vec(),
    value,
    absolute: false,
    force_add: false,
    attributes,
  }
}

fn record(state: &mut Pipeline, measurement: Measurement) {
  if !measurement.value.is_finite() {
    return;
  }
  let monotonic = matches!(
    measurement.kind,
    InstrumentKind::Counter | InstrumentKind::ObsCounter
  );
  if monotonic && measurement.value < 0.0 {
    return;
  }
  let index = upsert_instrument(state, &measurement);
  if measurement.kind == InstrumentKind::Histogram {
    let bucket =
      bucket_index(&state.instruments[index].bounds, measurement.value);
    let point =
      upsert_point(&mut state.instruments[index], measurement.attributes);
    point.count = point.count.saturating_add(1);
    point.sum += measurement.value;
    if let Some(slot) = point.buckets.get_mut(bucket) {
      *slot = slot.saturating_add(1);
    }
    if point.has_extrema {
      point.min = point.min.min(measurement.value);
      point.max = point.max.max(measurement.value);
    } else {
      point.min = measurement.value;
      point.max = measurement.value;
      point.has_extrema = true;
    }
    return;
  }
  let point =
    upsert_point(&mut state.instruments[index], measurement.attributes);
  if measurement.kind == InstrumentKind::Gauge
    || measurement.kind == InstrumentKind::ObsGauge
  {
    if measurement.force_add {
      point.value += measurement.value;
    } else {
      point.value = measurement.value;
    }
    return;
  }
  if measurement.absolute {
    point.value = measurement.value;
  } else {
    point.value += measurement.value;
  }
}

fn upsert_instrument(state: &mut Pipeline, measurement: &Measurement) -> usize {
  if let Some(index) = state.instruments.iter().position(|inst| {
    inst.name == measurement.name
      && inst.scope_name == measurement.scope_name
      && inst.scope_version == measurement.scope_version
      && inst.kind == measurement.kind
  }) {
    return index;
  }
  state.instruments.push(Instrument {
    name: measurement.name.clone(),
    description: measurement.description.clone(),
    unit: measurement.unit.clone(),
    kind: measurement.kind,
    scope_name: measurement.scope_name.clone(),
    scope_version: measurement.scope_version.clone(),
    bounds: if measurement.kind == InstrumentKind::Histogram {
      measurement.bounds.clone()
    } else {
      Vec::new()
    },
    start: id::unix_nanos_now(),
    points: Vec::new(),
  });
  state.instruments.len() - 1
}

fn upsert_point(
  inst: &mut Instrument,
  attributes: Vec<KeyValue>,
) -> &mut Point {
  if let Some(index) = inst
    .points
    .iter()
    .position(|point| point.attributes == attributes)
  {
    return &mut inst.points[index];
  }
  inst.points.push(Point {
    attributes,
    value: 0.0,
    count: 0,
    sum: 0.0,
    buckets: vec![0; inst.bounds.len() + 1],
    min: 0.0,
    max: 0.0,
    has_extrema: false,
  });
  let last = inst.points.len() - 1;
  &mut inst.points[last]
}

fn bucket_index(bounds: &[f64], value: f64) -> usize {
  for (index, bound) in bounds.iter().enumerate() {
    if value <= *bound {
      return index;
    }
  }
  bounds.len()
}

fn snapshot(state: &Pipeline, now: u64) -> Vec<MetricOut> {
  let mut out = Vec::new();
  for inst in &state.instruments {
    if inst.points.is_empty() {
      continue;
    }
    let kind = match inst.kind {
      InstrumentKind::Counter | InstrumentKind::ObsCounter => {
        MetricKind::Counter
      }
      InstrumentKind::UpDown | InstrumentKind::ObsUpDown => MetricKind::UpDown,
      InstrumentKind::Gauge | InstrumentKind::ObsGauge => MetricKind::Gauge,
      InstrumentKind::Histogram => MetricKind::Histogram,
    };
    let points = inst
      .points
      .iter()
      .map(|point| PointOut {
        attributes: point.attributes.clone(),
        start_unix_nano: inst.start,
        time_unix_nano: now,
        value: point.value,
        count: point.count,
        sum: point.sum,
        bounds: inst.bounds.clone(),
        buckets: point.buckets.clone(),
        min: point.min,
        max: point.max,
        has_extrema: point.has_extrema,
      })
      .collect();
    out.push(MetricOut {
      name: inst.name.clone(),
      description: inst.description.clone(),
      unit: inst.unit.clone(),
      kind,
      scope_name: inst.scope_name.clone(),
      scope_version: inst.scope_version.clone(),
      points,
    });
  }
  out
}

fn start_from_json(state: &mut Pipeline, value: &Value) -> Started {
  let root = value.get("root").and_then(Value::as_bool).unwrap_or(false);
  let parent = if root { None } else { value.get("parent") };
  let parent_trace =
    parent.and_then(|parent| named_hex::<16>(parent, "traceId"));
  let parent_span = parent.and_then(|parent| named_hex::<8>(parent, "spanId"));
  let parent_sampled = if parent_trace.is_some() {
    Some(
      parent
        .and_then(|parent| parent.get("sampled"))
        .and_then(Value::as_bool)
        .unwrap_or(false),
    )
  } else {
    None
  };
  let tracestate = parent
    .and_then(|parent| parent.get("tracestate"))
    .and_then(Value::as_str)
    .unwrap_or("")
    .to_string();
  let kind = value
    .get("kind")
    .and_then(Value::as_i64)
    .unwrap_or(1)
    .clamp(1, 5) as i32;
  let name = value
    .get("name")
    .and_then(Value::as_str)
    .unwrap_or("")
    .to_string();
  let (attributes, _) = parse_attr_list(
    value.get("attributes"),
    state.config.span_attribute_limit,
    state.config.attribute_value_length,
  );
  open_span(
    state,
    &SpanRequest {
      name,
      kind,
      parent_trace,
      parent_span,
      parent_sampled,
      tracestate,
      attributes: attributes
        .into_iter()
        .map(|item| (item.key, item.value))
        .collect(),
      links: parse_links(value.get("links")),
      start: nanos_field(value.get("start")),
      scope_name: scope_name(value.get("scope")),
      scope_version: text_field(value.get("version")),
      server: None,
    },
  )
}

fn apply_update(state: &mut Pipeline, value: &Value) -> AfterUnlock {
  let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
  let Some(mut live) = state.spans.remove(&id) else {
    return AfterUnlock::none();
  };
  if !live.recording {
    state.spans.insert(id, live);
    return AfterUnlock::none();
  }
  if let Some(name) = value.get("name").and_then(Value::as_str) {
    live.span.name = name.to_string();
  }
  if let Some(status) = value.get("status") {
    live.span.status_code = status
      .get("code")
      .and_then(Value::as_i64)
      .unwrap_or(0)
      .clamp(0, 2) as i32;
    live.span.status_message = status
      .get("message")
      .and_then(Value::as_str)
      .unwrap_or("")
      .to_string();
  }
  if let Some(attributes) = value.get("attributes") {
    let (items, _) = parse_attr_list(
      Some(attributes),
      state.config.span_attribute_limit,
      state.config.attribute_value_length,
    );
    for item in items {
      push_span(state, &mut live.span, &item.key, item.value);
    }
  }
  if let Some(event) = value.get("event") {
    let name = event
      .get("name")
      .and_then(Value::as_str)
      .unwrap_or("")
      .to_string();
    let (attributes, dropped) = parse_attr_list(
      event.get("attributes"),
      state.config.event_attribute_limit,
      state.config.attribute_value_length,
    );
    let event = EventOut {
      time_unix_nano: nanos_field(event.get("time")),
      name,
      attributes,
      dropped_attributes: dropped,
    };
    push_event(state, &mut live.span, event);
  }
  if let Some(link) = value.get("link")
    && let Some(link) = parse_link(link)
  {
    push_link(state, &mut live.span, link);
  }
  state.spans.insert(id, live);
  AfterUnlock::none()
}

fn apply_log(state: &mut Pipeline, value: &Value) -> AfterUnlock {
  if state.config.logs.kind == ExporterKind::None {
    return AfterUnlock::none();
  }
  let severity = value
    .get("severity")
    .and_then(Value::as_i64)
    .unwrap_or(9)
    .clamp(0, i32::MAX as i64) as i32;
  let given = text_field(value.get("severityText"));
  let (attributes, dropped) = parse_attr_list(
    value.get("attributes"),
    state.config.log_attribute_limit,
    state.config.attribute_value_length,
  );
  let trace = value
    .get("traceId")
    .and_then(Value::as_str)
    .and_then(parse_hex::<16>);
  let span = value
    .get("spanId")
    .and_then(Value::as_str)
    .and_then(parse_hex::<8>);
  let (trace_id, span_id) = match (trace, span) {
    (Some(trace), Some(span)) => (Some(trace), Some(span)),
    _ => (None, None),
  };
  let log = LogOut {
    time_unix_nano: nanos_field(value.get("time")),
    severity_number: severity,
    severity_text: severity_text(severity, &given),
    body: text_field(value.get("body")),
    attributes,
    dropped_attributes: dropped,
    trace_id,
    span_id,
    scope_name: scope_name(value.get("scope")),
    scope_version: text_field(value.get("version")),
  };
  queue_log(state, log)
}

fn apply_metric(state: &mut Pipeline, value: &Value) {
  let Some(kind) = value.get("kind").and_then(Value::as_str) else {
    return;
  };
  let kind = match kind {
    "counter" => InstrumentKind::Counter,
    "updown" => InstrumentKind::UpDown,
    "histogram" => InstrumentKind::Histogram,
    "gauge" => InstrumentKind::Gauge,
    "observable_counter" => InstrumentKind::ObsCounter,
    "observable_updown" => InstrumentKind::ObsUpDown,
    "observable_gauge" => InstrumentKind::ObsGauge,
    _ => return,
  };
  let Some(number) = value.get("value").and_then(Value::as_f64) else {
    return;
  };
  let (attributes, _) = parse_attr_list(
    value.get("attributes"),
    state.config.metric_attribute_limit,
    state.config.attribute_value_length,
  );
  record(
    state,
    Measurement {
      name: text_field(value.get("name")),
      description: text_field(value.get("description")),
      unit: text_field(value.get("unit")),
      kind,
      scope_name: scope_name(value.get("scope")),
      scope_version: text_field(value.get("version")),
      bounds: parse_bounds(value.get("bounds")),
      value: number,
      absolute: value
        .get("absolute")
        .and_then(Value::as_bool)
        .unwrap_or(false),
      force_add: false,
      attributes,
    },
  );
}

fn parse_attr_list(
  value: Option<&Value>,
  limit: usize,
  length: Option<usize>,
) -> (Vec<KeyValue>, u32) {
  let mut list = Vec::new();
  let mut dropped = 0;
  let Some(items) = value.and_then(Value::as_array) else {
    return (list, 0);
  };
  for item in items {
    let Some(key) = item.get("k").and_then(Value::as_str) else {
      continue;
    };
    let Some(attr) = parse_attr(item) else {
      continue;
    };
    push_attr(
      &mut list,
      &mut dropped,
      limit,
      length,
      key.to_string(),
      attr,
    );
  }
  (list, dropped)
}

fn parse_attr(item: &Value) -> Option<Attr> {
  let kind = item.get("t").and_then(Value::as_str)?;
  let value = item.get("v")?;
  match kind {
    "s" => Some(Attr::Str(value.as_str()?.to_string())),
    "b" => Some(Attr::Bool(value.as_bool()?)),
    "i" => Some(Attr::Int(parse_i64(value)?)),
    "d" => {
      let number = value.as_f64()?;
      number.is_finite().then_some(Attr::Double(number))
    }
    "as" => string_array(value).map(Attr::Strs),
    "ab" => bool_array(value).map(Attr::Bools),
    "ai" => int_array(value).map(Attr::Ints),
    "ad" => float_array(value).map(Attr::Doubles),
    _ => None,
  }
}

fn string_array(value: &Value) -> Option<Vec<String>> {
  let mut out = Vec::new();
  for item in value.as_array()? {
    if item.is_null() {
      continue;
    }
    out.push(item.as_str()?.to_string());
  }
  (!out.is_empty()).then_some(out)
}

fn bool_array(value: &Value) -> Option<Vec<bool>> {
  let mut out = Vec::new();
  for item in value.as_array()? {
    if item.is_null() {
      continue;
    }
    out.push(item.as_bool()?);
  }
  (!out.is_empty()).then_some(out)
}

fn int_array(value: &Value) -> Option<Vec<i64>> {
  let mut out = Vec::new();
  for item in value.as_array()? {
    if item.is_null() {
      continue;
    }
    out.push(parse_i64(item)?);
  }
  (!out.is_empty()).then_some(out)
}

fn float_array(value: &Value) -> Option<Vec<f64>> {
  let mut out = Vec::new();
  for item in value.as_array()? {
    if item.is_null() {
      continue;
    }
    let number = item.as_f64()?;
    if !number.is_finite() {
      return None;
    }
    out.push(number);
  }
  (!out.is_empty()).then_some(out)
}

fn parse_i64(value: &Value) -> Option<i64> {
  let text = value.as_str()?;
  if text.is_empty() {
    return None;
  }
  if let Ok(number) = text.parse::<i64>() {
    return Some(number);
  }
  Some(if text.starts_with('-') {
    i64::MIN
  } else {
    i64::MAX
  })
}

fn parse_links(value: Option<&Value>) -> Vec<LinkOut> {
  value
    .and_then(Value::as_array)
    .map(|items| items.iter().filter_map(parse_link).collect())
    .unwrap_or_default()
}

fn parse_link(value: &Value) -> Option<LinkOut> {
  Some(LinkOut {
    trace_id: parse_hex::<16>(value.get("traceId").and_then(Value::as_str)?)?,
    span_id: parse_hex::<8>(value.get("spanId").and_then(Value::as_str)?)?,
    tracestate: text_field(value.get("tracestate")),
    attributes: parse_attr_list(value.get("attributes"), usize::MAX, None).0,
    dropped_attributes: 0,
  })
}

fn parse_bounds(value: Option<&Value>) -> Vec<f64> {
  value
    .and_then(Value::as_array)
    .map(|items| {
      items
        .iter()
        .filter_map(Value::as_f64)
        .filter(|number| number.is_finite())
        .collect()
    })
    .unwrap_or_default()
}

fn named_hex<const N: usize>(value: &Value, name: &str) -> Option<[u8; N]> {
  parse_hex::<N>(value.get(name).and_then(Value::as_str)?)
}

fn parse_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
  if text.len() != N * 2 {
    return None;
  }
  let mut out = [0; N];
  for (index, byte) in out.iter_mut().enumerate() {
    *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
  }
  (out != [0; N]).then_some(out)
}

fn nanos_field(value: Option<&Value>) -> u64 {
  value
    .and_then(Value::as_str)
    .and_then(|text| text.parse().ok())
    .unwrap_or_else(id::unix_nanos_now)
}

fn text_field(value: Option<&Value>) -> String {
  value.and_then(Value::as_str).unwrap_or("").to_string()
}

fn scope_name(value: Option<&Value>) -> String {
  value
    .and_then(Value::as_str)
    .filter(|text| !text.is_empty())
    .unwrap_or(RUNTIME_SCOPE)
    .to_string()
}

fn severity_text(number: i32, given: &str) -> String {
  if !given.is_empty() {
    return given.to_string();
  }
  match number {
    5 => "DEBUG",
    9 => "INFO",
    13 => "WARN",
    17 => "ERROR",
    _ => "",
  }
  .to_string()
}

fn started_json(started: &Started) -> String {
  serde_json::json!({
    "id": started.token,
    "traceId": id::hex(&started.trace_id),
    "spanId": id::hex(&started.span_id),
    "sampled": started.sampled,
    "recording": started.recording,
    "tracestate": started.tracestate,
  })
  .to_string()
}

fn inert() -> Started {
  Started {
    token: 0,
    trace_id: random_id(),
    span_id: random_id(),
    sampled: false,
    recording: false,
    tracestate: String::new(),
  }
}

struct Batch {
  traces: Vec<SpanOut>,
  logs: Vec<LogOut>,
  metrics: Vec<MetricOut>,
  traces_export: crate::config::SignalExport,
  logs_export: crate::config::SignalExport,
  metrics_export: crate::config::SignalExport,
  resource: Vec<KeyValue>,
  stop: bool,
}

fn batch_loop(shared: Arc<Shared>) {
  loop {
    let batch = next_batch(&shared);
    export::send_traces(&batch.traces_export, &batch.resource, &batch.traces);
    export::send_logs(&batch.logs_export, &batch.resource, &batch.logs);
    export::send_metrics(
      &batch.metrics_export,
      &batch.resource,
      &batch.metrics,
    );
    if batch.stop {
      break;
    }
  }
}

fn next_batch(shared: &Shared) -> Batch {
  let mut state = lock(shared);
  loop {
    if STOP.load(Ordering::Acquire) {
      return take_remaining(&mut state, true);
    }
    let now = Instant::now();
    let prepared = {
      let state = &mut *state;
      let bsp_delay = state.config.bsp_delay;
      let bsp_batch = state.config.bsp_batch;
      let blrp_delay = state.config.blrp_delay;
      let blrp_batch = state.config.blrp_batch;
      let traces = take_queue(
        &mut state.traces,
        &mut state.trace_due,
        bsp_delay,
        bsp_batch,
        now,
      );
      let logs = take_queue(
        &mut state.logs,
        &mut state.log_due,
        blrp_delay,
        blrp_batch,
        now,
      );
      let metrics_ready = state.config.metrics.kind != ExporterKind::None
        && (state.metric_now || now >= state.metric_due);
      let metrics = if metrics_ready {
        state.metric_now = false;
        state.metric_due = now + state.config.metric_interval;
        snapshot(state, id::unix_nanos_now())
      } else {
        Vec::new()
      };
      let export = if traces.is_empty() && logs.is_empty() && metrics.is_empty()
      {
        None
      } else {
        Some((
          state.config.traces.clone(),
          state.config.logs.clone(),
          state.config.metrics.clone(),
          state.resource.clone(),
        ))
      };
      (traces, logs, metrics, export)
    };
    if let Some((traces_export, logs_export, metrics_export, resource)) =
      prepared.3
    {
      return Batch {
        traces: prepared.0,
        logs: prepared.1,
        metrics: prepared.2,
        traces_export,
        logs_export,
        metrics_export,
        resource,
        stop: false,
      };
    }
    let wait = wait_budget(&state, Instant::now());
    state = match wait {
      Some(wait) => {
        shared
          .wake
          .wait_timeout(state, wait)
          .unwrap_or_else(|error| error.into_inner())
          .0
      }
      None => shared
        .wake
        .wait(state)
        .unwrap_or_else(|error| error.into_inner()),
    };
  }
}

fn take_remaining(state: &mut Pipeline, stop: bool) -> Batch {
  let traces = state.traces.drain(..).collect();
  let logs = state.logs.drain(..).collect();
  state.trace_due = None;
  state.log_due = None;
  state.metric_now = false;
  let metrics = if state.config.metrics.kind == ExporterKind::None {
    Vec::new()
  } else {
    snapshot(state, id::unix_nanos_now())
  };
  Batch {
    traces,
    logs,
    metrics,
    traces_export: state.config.traces.clone(),
    logs_export: state.config.logs.clone(),
    metrics_export: state.config.metrics.clone(),
    resource: state.resource.clone(),
    stop,
  }
}

fn take_queue<T>(
  queue: &mut VecDeque<T>,
  due: &mut Option<Instant>,
  delay: Duration,
  batch: usize,
  now: Instant,
) -> Vec<T> {
  let full = batch > 0 && queue.len() >= batch;
  let timed = due.is_some_and(|due| now >= due);
  if queue.is_empty() || (!full && !timed) {
    return Vec::new();
  }
  let count = queue.len().min(batch.max(1));
  let items = queue.drain(..count).collect();
  if queue.is_empty() {
    *due = None;
  } else {
    *due = Some(now + delay);
  }
  items
}

fn wait_budget(state: &Pipeline, now: Instant) -> Option<Duration> {
  let mut best = None;
  if state.config.metrics.kind != ExporterKind::None {
    best = Some(state.metric_due);
  }
  for due in [state.trace_due, state.log_due].into_iter().flatten() {
    best = Some(match best {
      Some(current) if current < due => current,
      _ => due,
    });
  }
  best.map(|due| due.saturating_duration_since(now))
}

fn export_metrics_now() {
  let Some(shared) = STATE.get() else {
    return;
  };
  let (metrics, signal, resource) = {
    let state = lock(shared);
    if state.config.metrics.kind == ExporterKind::None {
      return;
    }
    (
      snapshot(&state, id::unix_nanos_now()),
      state.config.metrics.clone(),
      state.resource.clone(),
    )
  };
  export::send_metrics(&signal, &resource, &metrics);
}

#[cfg(test)]
mod tests {
  use super::{bucket_index, server_full, split_target};

  #[test]
  fn histogram_buckets_use_inclusive_upper_bounds() {
    let bounds = [0.0, 5.0];
    assert_eq!(bucket_index(&bounds, -1.0), 0);
    assert_eq!(bucket_index(&bounds, 0.0), 0);
    assert_eq!(bucket_index(&bounds, 1.0), 1);
    assert_eq!(bucket_index(&bounds, 5.0), 1);
    assert_eq!(bucket_index(&bounds, 6.0), 2);
    assert_eq!(bucket_index(&[], 3.0), 0);
  }

  #[test]
  fn server_url_brackets_ipv6() {
    let v4: std::net::SocketAddr = "127.0.0.1:8080".parse().unwrap();
    assert_eq!(
      server_full("http", v4, "/hello?x=1"),
      "http://127.0.0.1:8080/hello?x=1"
    );
    let v6: std::net::SocketAddr = "[::1]:9".parse().unwrap();
    assert_eq!(server_full("http", v6, "/"), "http://[::1]:9/");
    assert_eq!(server_full("https", v6, "/"), "https://[::1]:9/");
    assert_eq!(
      split_target("/hello?x=1"),
      ("/hello".to_string(), Some("x=1".to_string()))
    );
    assert_eq!(split_target("/hello"), ("/hello".to_string(), None));
  }
}

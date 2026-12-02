//! OpenTelemetry JavaScript API as host objects.
//!
//! `Symbol.for` is only the keys `@opentelemetry/api` looks up:
//! `opentelemetry.js.api.1`, `io.opentelemetry.js.api.logs`, and
//! `OpenTelemetry Context Key SPAN`. Every other symbol is
//! `v8::Symbol::for_api`.

use std::cell::{Cell, RefCell};

use serde_json::{Value, json};

const SPAN_KEY: &str = "OpenTelemetry Context Key SPAN";
const API_KEY: &str = "opentelemetry.js.api.1";
const LOGS_KEY: &str = "io.opentelemetry.js.api.logs";
const BAGGAGE_KEY: &str = "yuzuko.opentelemetry.baggage";

const SLOT_VALUES: &str = "yuzuko.otel.context.values";
const SLOT_ID: &str = "yuzuko.otel.span.id";
const SLOT_TRACE: &str = "yuzuko.otel.span.trace";
const SLOT_SPAN: &str = "yuzuko.otel.span.span";
const SLOT_SAMPLED: &str = "yuzuko.otel.span.sampled";
const SLOT_RECORDING: &str = "yuzuko.otel.span.recording";
const SLOT_STATE: &str = "yuzuko.otel.span.tracestate";
const SLOT_ENDED: &str = "yuzuko.otel.span.ended";
const SLOT_EXTERNAL: &str = "yuzuko.otel.span.external";
const SLOT_SCOPE: &str = "yuzuko.otel.scope";
const SLOT_VERSION: &str = "yuzuko.otel.version";
const SLOT_KIND: &str = "yuzuko.otel.metric.kind";
const SLOT_NAME: &str = "yuzuko.otel.metric.name";
const SLOT_DESCRIPTION: &str = "yuzuko.otel.metric.description";
const SLOT_UNIT: &str = "yuzuko.otel.metric.unit";
const SLOT_BOUNDS: &str = "yuzuko.otel.metric.bounds";
const SLOT_INDEX: &str = "yuzuko.otel.observable";
const SLOT_BOUND_CONTEXT: &str = "yuzuko.otel.bound.context";
const SLOT_BOUND_TARGET: &str = "yuzuko.otel.bound.target";

const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
const DEFAULT_BOUNDS: [f64; 15] = [
  0.0, 5.0, 10.0, 25.0, 50.0, 75.0, 100.0, 250.0, 500.0, 750.0, 1000.0, 2500.0,
  5000.0, 7500.0, 10000.0,
];

struct Pending;

#[derive(Clone)]
struct Observable {
  kind: String,
  name: String,
  scope_name: String,
  version: String,
  description: String,
  unit: String,
  callbacks: Vec<v8::Global<v8::Function>>,
}

struct SpanInfo {
  id: u64,
  trace_id: String,
  span_id: String,
  sampled: bool,
  recording: bool,
  tracestate: String,
  external: bool,
}

type TemporalSlot = RefCell<Option<v8::Global<v8::Function>>>;

thread_local! {
  static ENABLED: Cell<bool> = const { Cell::new(true) };
  static ROOT: RefCell<Option<v8::Global<v8::Object>>> =
    const { RefCell::new(None) };
  static TEMPORAL_INSTANT: TemporalSlot = const { RefCell::new(None) };
  static TEMPORAL_ZONED: TemporalSlot = const { RefCell::new(None) };
  static OBSERVABLES: RefCell<Vec<Observable>> = const { RefCell::new(Vec::new()) };
}

pub fn install(scope: &mut v8::PinScope) {
  ENABLED.with(|slot| slot.set(true));
  OBSERVABLES.with(|slot| slot.borrow_mut().clear());
  capture_temporal(scope);
  let root = create_context(scope, None);
  ROOT.with(|slot| *slot.borrow_mut() = Some(v8::Global::new(scope, root)));

  let trace = v8::Object::new(scope);
  data(scope, trace, "SpanKind", span_kind(scope).into());
  data(scope, trace, "SpanStatusCode", span_status(scope).into());
  method(scope, trace, "getTracer", get_tracer);

  let metrics = v8::Object::new(scope);
  method(scope, metrics, "getMeter", get_meter);

  let logs = v8::Object::new(scope);
  method(scope, logs, "getLogger", get_logger);

  let context = v8::Object::new(scope);
  method(scope, context, "active", context_active);
  method(scope, context, "bind", context_bind);
  method(scope, context, "enable", context_enable);
  method(scope, context, "disable", context_disable);
  method(scope, context, "with", context_with);

  let propagation = v8::Object::new(scope);
  method(scope, propagation, "fields", propagation_fields);
  method(scope, propagation, "inject", propagation_inject);
  method(scope, propagation, "extract", propagation_extract);

  let api = v8::Object::new(scope);
  data(scope, api, "trace", trace.into());
  data(scope, api, "metrics", metrics.into());
  data(scope, api, "logs", logs.into());
  data(scope, api, "context", context.into());
  data(scope, api, "propagation", propagation.into());
  if let (Some(key), Some(version)) = (
    v8::String::new(scope, "version"),
    v8::String::new(scope, "1.10.0"),
  ) {
    let _ = api.define_own_property(
      scope,
      key.into(),
      version.into(),
      v8::PropertyAttribute::READ_ONLY | v8::PropertyAttribute::DONT_DELETE,
    );
  }

  let global = yuzuko_core::global(scope);
  if let Some(symbol) = registry_symbol(scope, false, API_KEY) {
    let _ = global.create_data_property(scope, symbol.into(), api.into());
  }
  if let Some(symbol) = registry_symbol(scope, false, LOGS_KEY)
    && let Some(gateway) = v8::Function::new(scope, logs_gateway)
  {
    let _ = global.create_data_property(scope, symbol.into(), gateway.into());
  }
}

pub fn flush_observables(scope: &mut v8::PinScope) {
  let count = OBSERVABLES.with(|slot| slot.borrow().len());
  for index in 0..count {
    let callbacks = OBSERVABLES.with(|slot| {
      slot
        .borrow()
        .get(index)
        .map(|entry| entry.callbacks.clone())
        .unwrap_or_default()
    });
    for callback in callbacks {
      v8::tc_scope!(let scope, scope);
      let function = v8::Local::new(scope, &callback);
      let result = observe_result(scope, index);
      let undefined = v8::undefined(scope);
      let _ = function.call(scope, undefined.into(), &[result.into()]);
    }
  }
}

pub fn drop_state() {
  ENABLED.with(|slot| slot.set(true));
  ROOT.with(|slot| {
    slot.borrow_mut().take();
  });
  TEMPORAL_INSTANT.with(|slot| {
    slot.borrow_mut().take();
  });
  TEMPORAL_ZONED.with(|slot| {
    slot.borrow_mut().take();
  });
  OBSERVABLES.with(|slot| slot.borrow_mut().clear());
}

fn capture_temporal(scope: &mut v8::PinScope) {
  TEMPORAL_INSTANT.with(|slot| slot.borrow_mut().take());
  TEMPORAL_ZONED.with(|slot| slot.borrow_mut().take());
  let global = yuzuko_core::global(scope);
  let Some(key) = v8::String::new(scope, "Temporal") else {
    return;
  };
  let Some(temporal) = global.get(scope, key.into()) else {
    return;
  };
  if temporal.is_null_or_undefined()
    || !temporal.is_object()
    || temporal.is_function()
  {
    return;
  }
  let Ok(temporal) = v8::Local::<v8::Object>::try_from(temporal) else {
    return;
  };
  store_clock(scope, temporal, "Instant", &TEMPORAL_INSTANT);
  store_clock(scope, temporal, "ZonedDateTime", &TEMPORAL_ZONED);
}

fn store_clock(
  scope: &v8::PinScope,
  temporal: v8::Local<v8::Object>,
  name: &str,
  slot: &'static std::thread::LocalKey<TemporalSlot>,
) {
  let Some(clock) = capture_clock(scope, temporal, name) else {
    return;
  };
  slot.with(|slot| *slot.borrow_mut() = Some(clock));
}

fn capture_clock(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<v8::Global<v8::Function>> {
  let key = v8::String::new(scope, name)?;
  let value = object.get_real_named_property(scope, key.into())?;
  if !value.is_function() {
    return None;
  }
  let Ok(ctor) = v8::Local::<v8::Object>::try_from(value) else {
    return None;
  };
  let nanos =
    yuzuko_core::brand::prototype_getter(scope, ctor, "epochNanoseconds")?;
  Some(v8::Global::new(scope, nanos))
}

fn span_kind<'s>(scope: &v8::PinScope<'s, '_>) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  for (name, value) in [
    ("INTERNAL", 0),
    ("SERVER", 1),
    ("CLIENT", 2),
    ("PRODUCER", 3),
    ("CONSUMER", 4),
  ] {
    data(scope, object, name, v8::Integer::new(scope, value).into());
  }
  object
}

fn span_status<'s>(scope: &v8::PinScope<'s, '_>) -> v8::Local<'s, v8::Object> {
  let object = v8::Object::new(scope);
  for (name, value) in [("UNSET", 0), ("OK", 1), ("ERROR", 2)] {
    data(scope, object, name, v8::Integer::new(scope, value).into());
  }
  object
}

fn logs_gateway(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let version = args.get(0);
  if !version.is_number() {
    return;
  }
  let Some(number) = version.number_value(scope) else {
    return;
  };
  if number != 1.0 {
    return;
  }
  let Some(logs) = api_logs(scope) else {
    return;
  };
  ret.set(logs.into());
}

fn api_logs<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Object>> {
  let global = yuzuko_core::global(scope);
  let symbol = registry_symbol(scope, false, API_KEY)?;
  let api = global.get(scope, symbol.into())?;
  let api = v8::Local::<v8::Object>::try_from(api).ok()?;
  let key = v8::String::new(scope, "logs")?;
  let logs = api.get(scope, key.into())?;
  v8::Local::<v8::Object>::try_from(logs).ok()
}

fn get_tracer(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let tracer = v8::Object::new(scope);
  hide_string(scope, tracer, SLOT_SCOPE, &scope_name(scope, args.get(0)));
  hide_string(
    scope,
    tracer,
    SLOT_VERSION,
    &scope_version(scope, args.get(1)),
  );
  method(scope, tracer, "startSpan", tracer_start_span);
  method(scope, tracer, "startActiveSpan", tracer_start_active);
  ret.set(tracer.into());
}

fn tracer_start_span(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let tracer = args.this();
  let tracer_scope = hidden_string(scope, tracer, SLOT_SCOPE);
  let tracer_version = hidden_string(scope, tracer, SLOT_VERSION);
  if let Ok(span) = open_span(
    scope,
    &tracer_scope,
    &tracer_version,
    args.get(0),
    args.get(1),
    args.get(2),
  ) {
    ret.set(span.into());
  }
}

fn tracer_start_active(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let arg2 = args.get(1);
  let arg3 = args.get(2);
  let arg4 = args.get(3);
  let undefined = v8::undefined(scope).into();
  let (options, parent, function) = if arg2.is_function() {
    (undefined, undefined, arg2)
  } else if arg3.is_function() {
    (arg2, undefined, arg3)
  } else if arg4.is_function() {
    (arg2, arg3, arg4)
  } else {
    yuzuko_core::throw_type(
      scope,
      "startActiveSpan requires a function argument",
    );
    return;
  };
  let Ok(function) = v8::Local::<v8::Function>::try_from(function) else {
    yuzuko_core::throw_type(
      scope,
      "startActiveSpan requires a function argument",
    );
    return;
  };
  let tracer = args.this();
  let tracer_scope = hidden_string(scope, tracer, SLOT_SCOPE);
  let tracer_version = hidden_string(scope, tracer, SLOT_VERSION);
  let Ok(span) = open_span(
    scope,
    &tracer_scope,
    &tracer_version,
    args.get(0),
    options,
    parent,
  ) else {
    return;
  };
  let Ok(current) = active_context(scope) else {
    return;
  };
  let Some(span_key) = registry_symbol(scope, false, SPAN_KEY) else {
    return;
  };
  let Ok(entered) = assign(scope, current, span_key.into(), span.into()) else {
    return;
  };
  let undefined = v8::undefined(scope);
  if let Some(value) = enter(
    scope,
    entered.into(),
    function,
    undefined.into(),
    &[span.into()],
  ) {
    ret.set(value);
  }
}

fn open_span<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  scope_name: &str,
  scope_version: &str,
  name: v8::Local<v8::Value>,
  options: v8::Local<v8::Value>,
  parent: v8::Local<v8::Value>,
) -> Result<v8::Local<'s, v8::Object>, Pending> {
  let name = span_name(scope, name)?;
  let root = option_flag(scope, options, "root")?;
  let kind = proto_kind(scope, options)?;
  let start_time = option_value(scope, options, "startTime")?;
  let start = time_to_nanos(scope, start_time)?;
  let parent_link = parent_of(scope, options, parent)?;
  let attributes =
    encode_attrs(scope, option_value(scope, options, "attributes")?)?;
  let links = encode_links(scope, option_value(scope, options, "links")?)?;
  let parent_json = match parent_link {
    Some(link) => json!({
      "traceId": link.trace_id,
      "spanId": link.span_id,
      "sampled": link.sampled,
      "tracestate": link.tracestate,
    }),
    None => Value::Null,
  };
  let payload = json!({
    "name": name,
    "scope": scope_name,
    "version": scope_version,
    "kind": kind,
    "start": time_json(start),
    "root": root,
    "parent": parent_json,
    "attributes": attributes,
    "links": links,
  });
  let started = span_started(&payload);
  let recording = started
    .get("recording")
    .and_then(Value::as_bool)
    .unwrap_or(false);
  Ok(make_span(
    scope,
    &SpanInfo {
      id: json_u64(&started, "id"),
      trace_id: json_string(&started, "traceId"),
      span_id: json_string(&started, "spanId"),
      sampled: started
        .get("sampled")
        .and_then(Value::as_bool)
        .unwrap_or(false),
      recording,
      tracestate: json_string(&started, "tracestate"),
      external: !recording,
    },
  ))
}

fn span_started(payload: &Value) -> Value {
  let response = crate::pipeline::span_start_json(&payload.to_string());
  serde_json::from_str(&response).unwrap_or_else(|_| {
    json!({
      "id": 0,
      "traceId": "00000000000000000000000000000001",
      "spanId": "0000000000000001",
      "sampled": false,
      "recording": false,
      "tracestate": "",
    })
  })
}

fn make_span<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  info: &SpanInfo,
) -> v8::Local<'s, v8::Object> {
  let span = v8::Object::new(scope);
  hide_string(scope, span, SLOT_ID, &info.id.to_string());
  hide_string(scope, span, SLOT_TRACE, &info.trace_id);
  hide_string(scope, span, SLOT_SPAN, &info.span_id);
  hide_string(scope, span, SLOT_STATE, &info.tracestate);
  hide_bool(scope, span, SLOT_SAMPLED, info.sampled);
  hide_bool(scope, span, SLOT_RECORDING, info.recording);
  hide_bool(scope, span, SLOT_ENDED, false);
  hide_bool(scope, span, SLOT_EXTERNAL, info.external);
  method(scope, span, "spanContext", span_context);
  method(scope, span, "isRecording", span_is_recording);
  method(scope, span, "setAttribute", span_set_attribute);
  method(scope, span, "setAttributes", span_set_attributes);
  method(scope, span, "addEvent", span_add_event);
  method(scope, span, "addLink", span_add_link);
  method(scope, span, "setStatus", span_set_status);
  method(scope, span, "updateName", span_update_name);
  method(scope, span, "end", span_end);
  method(scope, span, "recordException", span_record_exception);
  span
}

fn span_context(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  let context = v8::Object::new(scope);
  data_string(
    scope,
    context,
    "traceId",
    &hidden_string(scope, span, SLOT_TRACE),
  );
  data_string(
    scope,
    context,
    "spanId",
    &hidden_string(scope, span, SLOT_SPAN),
  );
  let flags = i32::from(hidden_bool(scope, span, SLOT_SAMPLED));
  data(
    scope,
    context,
    "traceFlags",
    v8::Integer::new(scope, flags).into(),
  );
  let state = hidden_string(scope, span, SLOT_STATE);
  if !state.is_empty() {
    let holder = v8::Object::new(scope);
    hide_string(scope, holder, SLOT_STATE, &state);
    method(scope, holder, "serialize", trace_state_serialize);
    data(scope, context, "traceState", holder.into());
  }
  ret.set(context.into());
}

fn trace_state_serialize(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let state = hidden_string(scope, args.this(), SLOT_STATE);
  if let Some(text) = v8::String::new(scope, &state) {
    ret.set(text.into());
  }
}

fn span_is_recording(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  let recording = hidden_bool(scope, span, SLOT_RECORDING)
    && !hidden_bool(scope, span, SLOT_ENDED);
  ret.set(v8::Boolean::new(scope, recording).into());
}

fn span_set_attribute(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  ret.set(span.into());
  if !span_live(scope, span) {
    return;
  }
  let key = args.get(0);
  let mut attributes = Vec::new();
  if !key.is_symbol() {
    let Ok(name) = js_string(scope, key) else {
      return;
    };
    match encode_value(scope, args.get(1)) {
      Ok(Some(encoded)) => attributes.push(attr_row(&name, &encoded)),
      Ok(None) => {}
      Err(Pending) => return,
    }
  }
  let id = span_id(scope, span);
  submit_span_update(json!({ "id": id, "attributes": attributes }));
}

fn span_set_attributes(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  ret.set(span.into());
  if !span_live(scope, span) {
    return;
  }
  let Ok(attributes) = encode_attrs(scope, args.get(0)) else {
    return;
  };
  submit_span_update(json!({
    "id": span_id(scope, span),
    "attributes": attributes,
  }));
}

fn span_add_event(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  ret.set(span.into());
  let _ = push_event(scope, span, args.get(0), args.get(1), args.get(2));
}

fn span_add_link(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  ret.set(span.into());
  if !span_live(scope, span) {
    return;
  }
  let Ok(links) = encode_links(scope, one_array(scope, args.get(0))) else {
    return;
  };
  let Some(link) = links.into_iter().next() else {
    return;
  };
  submit_span_update(json!({ "id": span_id(scope, span), "link": link }));
}

fn span_set_status(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  ret.set(span.into());
  let status = args.get(0);
  if !span_live(scope, span) || !status.boolean_value(scope) {
    return;
  }
  let Some(status) = as_object(status) else {
    return;
  };
  let Ok(code) = prop(scope, status, "code") else {
    return;
  };
  let Some(code) = code.int32_value(scope) else {
    return;
  };
  let Ok(message_value) = prop(scope, status, "message") else {
    return;
  };
  let message = if message_value.boolean_value(scope) {
    let Ok(text) = js_string(scope, message_value) else {
      return;
    };
    text
  } else {
    String::new()
  };
  submit_span_update(json!({
    "id": span_id(scope, span),
    "status": { "code": code, "message": message },
  }));
}

fn span_update_name(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let span = args.this();
  ret.set(span.into());
  if !span_live(scope, span) {
    return;
  }
  let Ok(name) = js_string(scope, args.get(0)) else {
    return;
  };
  submit_span_update(json!({ "id": span_id(scope, span), "name": name }));
}

fn span_end(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let span = args.this();
  if !span_live(scope, span) {
    return;
  }
  hide_bool(scope, span, SLOT_ENDED, true);
  let Ok(end) = time_to_nanos(scope, args.get(0)) else {
    return;
  };
  crate::pipeline::span_end_json(
    &json!({ "id": span_id(scope, span), "end": time_json(end) }).to_string(),
  );
}

fn span_record_exception(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let span = args.this();
  if !span_live(scope, span) {
    return;
  }
  let exception = args.get(0);
  let attributes = bare_object(scope);
  if let Some(object) = as_object(exception) {
    if copy_exception(scope, attributes, object, "name", "exception.type")
      .is_err()
    {
      return;
    }
    if copy_exception(scope, attributes, object, "message", "exception.message")
      .is_err()
    {
      return;
    }
    if copy_exception(
      scope,
      attributes,
      object,
      "stack",
      "exception.stacktrace",
    )
    .is_err()
    {
      return;
    }
  } else if !exception.is_null_or_undefined() {
    let Ok(text) = js_string(scope, exception) else {
      return;
    };
    data_string(scope, attributes, "exception.message", &text);
  }
  let name = v8::String::new(scope, "exception").map(Into::into);
  let Some(name) = name else {
    return;
  };
  let _ = push_event(scope, span, name, attributes.into(), args.get(1));
}

fn copy_exception(
  scope: &v8::PinScope,
  target: v8::Local<v8::Object>,
  source: v8::Local<v8::Object>,
  from: &str,
  to: &str,
) -> Result<(), Pending> {
  let value = prop(scope, source, from)?;
  if !value.boolean_value(scope) {
    return Ok(());
  }
  data_string(scope, target, to, &js_string(scope, value)?);
  Ok(())
}

fn push_event(
  scope: &mut v8::PinScope,
  span: v8::Local<v8::Object>,
  name: v8::Local<v8::Value>,
  second: v8::Local<v8::Value>,
  third: v8::Local<v8::Value>,
) -> Result<(), Pending> {
  if !span_live(scope, span) {
    return Ok(());
  }
  let (attributes, when) = if is_time(scope, second)? {
    (v8::undefined(scope).into(), second)
  } else if second.boolean_value(scope) && as_object(second).is_some() {
    (second, third)
  } else {
    (v8::undefined(scope).into(), v8::undefined(scope).into())
  };
  let event_name = js_string(scope, name)?;
  let encoded = encode_attrs(scope, attributes)?;
  let time = time_to_nanos(scope, when)?;
  submit_span_update(json!({
    "id": span_id(scope, span),
    "event": {
      "name": event_name,
      "time": time_json(time),
      "attributes": encoded,
    },
  }));
  Ok(())
}

fn one_array<'s>(
  scope: &v8::PinScope<'s, '_>,
  value: v8::Local<v8::Value>,
) -> v8::Local<'s, v8::Value> {
  let array = v8::Array::new(scope, 1);
  define_index(scope, array.into(), 0, value);
  array.into()
}

fn get_meter(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let meter = v8::Object::new(scope);
  hide_string(scope, meter, SLOT_SCOPE, &scope_name(scope, args.get(0)));
  hide_string(
    scope,
    meter,
    SLOT_VERSION,
    &scope_version(scope, args.get(1)),
  );
  method(scope, meter, "createCounter", meter_counter);
  method(scope, meter, "createUpDownCounter", meter_updown);
  method(scope, meter, "createHistogram", meter_histogram);
  method(scope, meter, "createGauge", meter_gauge);
  method(scope, meter, "createObservableCounter", meter_obs_counter);
  method(
    scope,
    meter,
    "createObservableUpDownCounter",
    meter_obs_updown,
  );
  method(scope, meter, "createObservableGauge", meter_obs_gauge);
  ret.set(meter.into());
}

fn meter_counter(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_sync(scope, args, ret, "counter", "add");
}

fn meter_updown(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_sync(scope, args, ret, "updown", "add");
}

fn meter_histogram(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_sync(scope, args, ret, "histogram", "record");
}

fn meter_gauge(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_sync(scope, args, ret, "gauge", "record");
}

fn meter_obs_counter(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_observable(scope, args, ret, "observable_counter");
}

fn meter_obs_updown(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_observable(scope, args, ret, "observable_updown");
}

fn meter_obs_gauge(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  create_observable(scope, args, ret, "observable_gauge");
}

fn create_sync(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
  kind: &str,
  verb: &str,
) {
  let meter = args.this();
  let Ok(name) = js_string(scope, args.get(0)) else {
    return;
  };
  let options = args.get(1);
  let Ok(description) = option_string(scope, options, "description") else {
    return;
  };
  let Ok(unit) = option_string(scope, options, "unit") else {
    return;
  };
  let bounds = if kind == "histogram" {
    let Ok(bounds) = bounds_of(scope, options) else {
      return;
    };
    bounds
  } else {
    Vec::new()
  };
  let instrument = bare_object(scope);
  hide_string(scope, instrument, SLOT_KIND, kind);
  hide_string(scope, instrument, SLOT_NAME, &name);
  hide_string(
    scope,
    instrument,
    SLOT_SCOPE,
    &hidden_string(scope, meter, SLOT_SCOPE),
  );
  hide_string(
    scope,
    instrument,
    SLOT_VERSION,
    &hidden_string(scope, meter, SLOT_VERSION),
  );
  hide_string(scope, instrument, SLOT_DESCRIPTION, &description);
  hide_string(scope, instrument, SLOT_UNIT, &unit);
  hide_bounds(scope, instrument, &bounds);
  method(scope, instrument, verb, metric_measure);
  ret.set(instrument.into());
}

fn create_observable(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
  kind: &str,
) {
  let meter = args.this();
  let Ok(name) = js_string(scope, args.get(0)) else {
    return;
  };
  let options = args.get(1);
  let Ok(description) = option_string(scope, options, "description") else {
    return;
  };
  let Ok(unit) = option_string(scope, options, "unit") else {
    return;
  };
  let observable = Observable {
    kind: kind.to_string(),
    name,
    scope_name: hidden_string(scope, meter, SLOT_SCOPE),
    version: hidden_string(scope, meter, SLOT_VERSION),
    description,
    unit,
    callbacks: Vec::new(),
  };
  let index = OBSERVABLES.with(|slot| {
    let mut list = slot.borrow_mut();
    list.push(observable);
    list.len() - 1
  });
  let instrument = bare_object(scope);
  hide(
    scope,
    instrument,
    SLOT_INDEX,
    v8::Number::new(scope, index as f64).into(),
  );
  method(scope, instrument, "addCallback", observable_add);
  method(scope, instrument, "removeCallback", observable_remove);
  ret.set(instrument.into());
}

fn metric_measure(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let instrument = args.this();
  let Ok(Some(value)) = metric_number(scope, args.get(0)) else {
    return;
  };
  let kind = hidden_string(scope, instrument, SLOT_KIND);
  if !value.is_finite() || (kind == "counter" && value < 0.0) {
    return;
  }
  let Ok(attributes) = encode_attrs(scope, args.get(1)) else {
    return;
  };
  submit_metric(
    &hidden_string(scope, instrument, SLOT_NAME),
    &hidden_string(scope, instrument, SLOT_SCOPE),
    &hidden_string(scope, instrument, SLOT_VERSION),
    &hidden_string(scope, instrument, SLOT_DESCRIPTION),
    &hidden_string(scope, instrument, SLOT_UNIT),
    &kind,
    value,
    false,
    &hidden_bounds(scope, instrument),
    &attributes,
  );
}

fn observable_add(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Ok(function) = v8::Local::<v8::Function>::try_from(args.get(0)) else {
    return;
  };
  let Some(index) = hidden_index(scope, args.this()) else {
    return;
  };
  OBSERVABLES.with(|slot| {
    let mut list = slot.borrow_mut();
    let Some(entry) = list.get_mut(index) else {
      return;
    };
    let duplicate = entry.callbacks.iter().any(|existing| {
      v8::Local::new(scope, existing).strict_equals(function.into())
    });
    if !duplicate {
      entry.callbacks.push(v8::Global::new(scope, function));
    }
  });
}

fn observable_remove(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Ok(function) = v8::Local::<v8::Function>::try_from(args.get(0)) else {
    return;
  };
  let Some(index) = hidden_index(scope, args.this()) else {
    return;
  };
  OBSERVABLES.with(|slot| {
    let mut list = slot.borrow_mut();
    let Some(entry) = list.get_mut(index) else {
      return;
    };
    if let Some(position) = entry.callbacks.iter().position(|existing| {
      v8::Local::new(scope, existing).strict_equals(function.into())
    }) {
      entry.callbacks.remove(position);
    }
  });
}

fn observe_result<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  index: usize,
) -> v8::Local<'s, v8::Object> {
  let result = bare_object(scope);
  hide(
    scope,
    result,
    SLOT_INDEX,
    v8::Number::new(scope, index as f64).into(),
  );
  method(scope, result, "observe", observable_observe);
  result
}

fn observable_observe(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Some(index) = hidden_index(scope, args.this()) else {
    return;
  };
  let Ok(Some(value)) = metric_number(scope, args.get(0)) else {
    return;
  };
  let meta = OBSERVABLES.with(|slot| slot.borrow().get(index).cloned());
  let Some(meta) = meta else {
    return;
  };
  if !value.is_finite() || (meta.kind == "observable_counter" && value < 0.0) {
    return;
  }
  let Ok(attributes) = encode_attrs(scope, args.get(1)) else {
    return;
  };
  submit_metric(
    &meta.name,
    &meta.scope_name,
    &meta.version,
    &meta.description,
    &meta.unit,
    &meta.kind,
    value,
    true,
    &[],
    &attributes,
  );
}

fn get_logger(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let logger = v8::Object::new(scope);
  hide_string(scope, logger, SLOT_SCOPE, &scope_name(scope, args.get(0)));
  hide_string(
    scope,
    logger,
    SLOT_VERSION,
    &scope_version(scope, args.get(1)),
  );
  method(scope, logger, "emit", logger_emit);
  ret.set(logger.into());
}

fn logger_emit(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let record = args.get(0);
  let record = if record.boolean_value(scope) {
    record
  } else {
    v8::undefined(scope).into()
  };
  let record = as_object(record).unwrap_or_else(|| v8::Object::new(scope));
  let Ok(body_value) = prop(scope, record, "body") else {
    return;
  };
  let Ok(body) = log_body(scope, body_value) else {
    return;
  };
  let Ok(severity_value) = prop(scope, record, "severityNumber") else {
    return;
  };
  let severity = if severity_value.is_null_or_undefined() {
    9.0
  } else {
    match severity_value.number_value(scope) {
      Some(value) if value.is_finite() => value,
      Some(_) => 9.0,
      None => return,
    }
  };
  let Ok(severity_text) = prop(scope, record, "severityText") else {
    return;
  };
  let severity_text = if severity_text.is_string() {
    severity_text.to_rust_string_lossy(scope)
  } else {
    String::new()
  };
  let Ok(given) = prop(scope, record, "context") else {
    return;
  };
  let context = if given.boolean_value(scope) {
    given
  } else {
    match active_context(scope) {
      Ok(context) => context.into(),
      Err(Pending) => return,
    }
  };
  let (trace_id, span_id) = context_ids(scope, context);
  let Ok(attributes) = encode_attrs(
    scope,
    prop(scope, record, "attributes")
      .unwrap_or_else(|_| v8::undefined(scope).into()),
  ) else {
    return;
  };
  let Ok(timestamp) = prop(scope, record, "timestamp") else {
    return;
  };
  let Ok(time) = time_to_nanos(scope, timestamp) else {
    return;
  };
  let logger = args.this();
  crate::pipeline::log_json(
    &json!({
      "body": body,
      "severity": severity,
      "severityText": severity_text,
      "scope": hidden_string(scope, logger, SLOT_SCOPE),
      "version": hidden_string(scope, logger, SLOT_VERSION),
      "attributes": attributes,
      "traceId": trace_id,
      "spanId": span_id,
      "time": time_json(time),
    })
    .to_string(),
  );
}

fn log_body(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, Pending> {
  if value.is_string() {
    return Ok(value.to_rust_string_lossy(scope));
  }
  let stringified = {
    v8::tc_scope!(let scope, scope);
    v8::json::stringify(scope, value)
      .map(|text| text.to_rust_string_lossy(scope))
  };
  if let Some(text) = stringified {
    return Ok(text);
  }
  js_string(scope, value)
}

fn context_ids(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> (Option<String>, Option<String>) {
  let Some(object) = as_object(value) else {
    return (None, None);
  };
  let Ok(trace) = prop(scope, object, "traceId") else {
    return (None, None);
  };
  let Ok(span) = prop(scope, object, "spanId") else {
    return (None, None);
  };
  if trace.is_string() && span.is_string() {
    (
      Some(trace.to_rust_string_lossy(scope)),
      Some(span.to_rust_string_lossy(scope)),
    )
  } else {
    (None, None)
  }
}

fn context_active(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  if let Ok(context) = active_context(scope) {
    ret.set(context.into());
  }
}

fn context_with(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Ok(function) = v8::Local::<v8::Function>::try_from(args.get(1)) else {
    yuzuko_core::throw_type(scope, "context.with requires a function");
    return;
  };
  let mut rest = Vec::new();
  let mut index = 3;
  while index < args.length() {
    rest.push(args.get(index));
    index += 1;
  }
  if let Some(value) = enter(scope, args.get(0), function, args.get(2), &rest) {
    ret.set(value);
  }
}

fn context_bind(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let target = args.get(1);
  let Ok(function) = v8::Local::<v8::Function>::try_from(target) else {
    ret.set(target);
    return;
  };
  let Some(bound) = v8::Function::new(scope, bound_call) else {
    return;
  };
  let object = v8::Local::<v8::Object>::from(bound);
  hide(scope, object, SLOT_BOUND_CONTEXT, args.get(0));
  hide(scope, object, SLOT_BOUND_TARGET, function.into());
  ret.set(bound.into());
}

fn bound_call(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let receiver = args.this();
  let Some(target) = reveal(scope, receiver, SLOT_BOUND_TARGET) else {
    return;
  };
  let Ok(function) = v8::Local::<v8::Function>::try_from(target) else {
    return;
  };
  let context = reveal(scope, receiver, SLOT_BOUND_CONTEXT)
    .unwrap_or_else(|| v8::undefined(scope).into());
  let mut rest = Vec::new();
  let mut index = 0;
  while index < args.length() {
    rest.push(args.get(index));
    index += 1;
  }
  if let Some(value) = enter(scope, context, function, receiver.into(), &rest) {
    ret.set(value);
  }
}

fn context_enable(
  _scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  ENABLED.with(|slot| slot.set(true));
  ret.set(args.this().into());
}

fn context_disable(
  _scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  ENABLED.with(|slot| slot.set(false));
  ret.set(args.this().into());
}

fn context_get_value(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(map) = context_map(scope, args.this()) else {
    ret.set(v8::undefined(scope).into());
    return;
  };
  match map.has(scope, args.get(0)) {
    Some(true) => {
      if let Some(value) = map.get(scope, args.get(0)) {
        ret.set(value);
      }
    }
    Some(false) => ret.set(v8::undefined(scope).into()),
    None => {}
  }
}

fn context_set_value(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  if let Ok(next) = assign(scope, args.this(), args.get(0), args.get(1)) {
    ret.set(next.into());
  }
}

fn context_delete_value(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let next = create_context(scope, Some(args.this()));
  let key = args.get(0);
  if let Some(map) = context_map(scope, next)
    && map.delete(scope, key).is_none()
  {
    return;
  }
  if is_registry_symbol(scope, key, false, SPAN_KEY) {
    clear_trace(scope, next);
  }
  if is_registry_symbol(scope, key, true, BAGGAGE_KEY) {
    data_string(scope, next, "baggage", "");
  }
  ret.set(next.into());
}

fn propagation_fields(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let mut names = Vec::new();
  if crate::propagators::tracecontext() {
    names.push("traceparent");
    names.push("tracestate");
  }
  if crate::propagators::baggage() {
    names.push("baggage");
  }
  let array = v8::Array::new(scope, names.len() as i32);
  for (index, name) in names.iter().enumerate() {
    let Some(text) = v8::String::new(scope, name) else {
      continue;
    };
    define_index(scope, array.into(), index as u32, text.into());
  }
  ret.set(array.into());
}

fn propagation_inject(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let given = args.get(0);
  let context = if given.boolean_value(scope) {
    given
  } else {
    match active_context(scope) {
      Ok(context) => context.into(),
      Err(Pending) => return,
    }
  };
  let Some(object) = as_object(context) else {
    return;
  };
  if crate::propagators::tracecontext() {
    inject_tracecontext(scope, &args, object);
  }
  if !crate::propagators::baggage() {
    return;
  }
  let baggage = baggage_text(scope, object);
  if !baggage.is_empty()
    && let Some(value) = v8::String::new(scope, &baggage)
  {
    let _ =
      write_carrier(scope, args.get(1), args.get(2), "baggage", value.into());
  }
}

fn inject_tracecontext(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  object: v8::Local<v8::Object>,
) {
  let Ok(trace) = prop(scope, object, "traceId") else {
    return;
  };
  let Ok(span) = prop(scope, object, "spanId") else {
    return;
  };
  if !trace.boolean_value(scope) || !span.boolean_value(scope) {
    return;
  }
  if !trace.is_string() || !span.is_string() {
    return;
  }
  let Ok(sampled) = prop(scope, object, "sampled") else {
    return;
  };
  let flags = if sampled.boolean_value(scope) {
    "01"
  } else {
    "00"
  };
  let header = format!(
    "00-{}-{}-{flags}",
    trace.to_rust_string_lossy(scope),
    span.to_rust_string_lossy(scope)
  );
  let Some(header) = v8::String::new(scope, &header) else {
    return;
  };
  if write_carrier(
    scope,
    args.get(1),
    args.get(2),
    "traceparent",
    header.into(),
  )
  .is_err()
  {
    return;
  }
  let Ok(state) = prop(scope, object, "tracestate") else {
    return;
  };
  if state.is_string() {
    let text = state.to_rust_string_lossy(scope);
    if !text.is_empty()
      && let Some(value) = v8::String::new(scope, &text)
    {
      let _ = write_carrier(
        scope,
        args.get(1),
        args.get(2),
        "tracestate",
        value.into(),
      );
    }
  }
}

fn propagation_extract(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let given = args.get(0);
  let base = if given.boolean_value(scope) {
    given
  } else {
    match root_context(scope) {
      Some(context) => context.into(),
      None => v8::undefined(scope).into(),
    }
  };
  let carrier = args.get(1);
  let getter = args.get(2);
  let parsed = if crate::propagators::tracecontext() {
    let Ok(header) = read_carrier(scope, carrier, getter, "traceparent") else {
      return;
    };
    if header.is_string() {
      crate::id::parse_traceparent(&header.to_rust_string_lossy(scope))
    } else {
      None
    }
  } else {
    None
  };
  let baggage = if crate::propagators::baggage() {
    let Ok(baggage) = read_carrier(scope, carrier, getter, "baggage") else {
      return;
    };
    baggage
  } else {
    v8::undefined(scope).into()
  };
  if parsed.is_none() && !baggage.is_string() {
    ret.set(base);
    return;
  }
  let Some(base_object) = as_object(base) else {
    ret.set(base);
    return;
  };
  let next = create_context(scope, Some(base_object));
  if let Some(parsed) = parsed {
    let trace = crate::id::hex(&parsed.trace_id);
    let span = crate::id::hex(&parsed.span_id);
    data_string(scope, next, "traceId", &trace);
    data_string(scope, next, "spanId", &span);
    data_bool(scope, next, "sampled", parsed.sampled);
    data_bool(scope, next, "recording", false);
    let Ok(state_value) = read_carrier(scope, carrier, getter, "tracestate")
    else {
      return;
    };
    let state = if state_value.is_string() {
      state_value.to_rust_string_lossy(scope)
    } else {
      String::new()
    };
    data_string(scope, next, "tracestate", &state);
    let external = make_span(
      scope,
      &SpanInfo {
        id: 0,
        trace_id: trace,
        span_id: span,
        sampled: parsed.sampled,
        recording: false,
        tracestate: state,
        external: true,
      },
    );
    map_set(scope, next, false, SPAN_KEY, external.into());
  }
  if baggage.is_string() {
    data(scope, next, "baggage", baggage);
    map_set(scope, next, true, BAGGAGE_KEY, baggage);
  }
  ret.set(next.into());
}

fn baggage_text(scope: &v8::PinScope, object: v8::Local<v8::Object>) -> String {
  let Ok(value) = prop(scope, object, "baggage") else {
    return String::new();
  };
  if value.is_string() {
    let text = value.to_rust_string_lossy(scope);
    if !text.is_empty() {
      return text;
    }
  }
  let Some(map) = context_map(scope, object) else {
    return String::new();
  };
  let Some(key) = registry_symbol(scope, true, BAGGAGE_KEY) else {
    return String::new();
  };
  let Some(true) = map.has(scope, key.into()) else {
    return String::new();
  };
  let Some(stored) = map.get(scope, key.into()) else {
    return String::new();
  };
  if stored.is_string() {
    stored.to_rust_string_lossy(scope)
  } else {
    String::new()
  }
}

fn active_context<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Result<v8::Local<'s, v8::Object>, Pending> {
  if !ENABLED.with(Cell::get) {
    return root_context(scope).ok_or(Pending);
  }
  let raw = scope.get_continuation_preserved_embedder_data();
  if raw.is_null_or_undefined() {
    return root_context(scope).ok_or(Pending);
  }
  let Some(object) = as_object(raw) else {
    return root_context(scope).ok_or(Pending);
  };
  let getter = prop(scope, object, "getValue")?;
  if getter.is_function() {
    return Ok(object);
  }
  wrap_trace(scope, object)
}

fn wrap_trace<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  raw: v8::Local<v8::Object>,
) -> Result<v8::Local<'s, v8::Object>, Pending> {
  let context = create_context(scope, None);
  let trace = string_field(scope, raw, "traceId")?;
  let span = string_field(scope, raw, "spanId")?;
  let sampled = prop(scope, raw, "sampled")?.boolean_value(scope);
  let recording = prop(scope, raw, "recording")?.boolean_value(scope);
  let state_value = prop(scope, raw, "tracestate")?;
  let state = if state_value.is_string() {
    state_value.to_rust_string_lossy(scope)
  } else {
    String::new()
  };
  data_string(scope, context, "traceId", &trace);
  data_string(scope, context, "spanId", &span);
  data_bool(scope, context, "sampled", sampled);
  data_bool(scope, context, "recording", recording);
  data_string(scope, context, "tracestate", &state);
  let external = make_span(
    scope,
    &SpanInfo {
      id: 0,
      trace_id: trace,
      span_id: span,
      sampled,
      recording,
      tracestate: state,
      external: true,
    },
  );
  map_set(scope, context, false, SPAN_KEY, external.into());
  Ok(context)
}

fn string_field(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<String, Pending> {
  let value = prop(scope, object, name)?;
  if value.is_string() {
    Ok(value.to_rust_string_lossy(scope))
  } else {
    Ok(String::new())
  }
}

fn assign<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parent: v8::Local<v8::Object>,
  key: v8::Local<v8::Value>,
  value: v8::Local<v8::Value>,
) -> Result<v8::Local<'s, v8::Object>, Pending> {
  let next = create_context(scope, Some(parent));
  let Some(map) = context_map(scope, next) else {
    return Ok(next);
  };
  if map.set(scope, key, value).is_none() {
    return Err(Pending);
  }
  if is_registry_symbol(scope, key, false, SPAN_KEY) {
    copy_span_fields(scope, next, value)?;
  }
  if is_registry_symbol(scope, key, true, BAGGAGE_KEY) && value.is_string() {
    data(scope, next, "baggage", value);
  }
  Ok(next)
}

fn copy_span_fields(
  scope: &v8::PinScope,
  context: v8::Local<v8::Object>,
  value: v8::Local<v8::Value>,
) -> Result<(), Pending> {
  let Some(object) = as_object(value) else {
    return Ok(());
  };
  let method = prop(scope, object, "spanContext")?;
  let Ok(function) = v8::Local::<v8::Function>::try_from(method) else {
    return Ok(());
  };
  let result = function.call(scope, object.into(), &[]).ok_or(Pending)?;
  let Some(span_context) = as_object(result) else {
    return Ok(());
  };
  let trace = prop(scope, span_context, "traceId")?;
  let span = prop(scope, span_context, "spanId")?;
  if !trace.is_string() || !span.is_string() {
    return Ok(());
  }
  data(scope, context, "traceId", trace);
  data(scope, context, "spanId", span);
  let flags = prop(scope, span_context, "traceFlags")?;
  let flags = flags.int32_value(scope).ok_or(Pending)?;
  data_bool(scope, context, "sampled", flags & 1 == 1);
  data_bool(scope, context, "recording", recording_of(scope, object)?);
  let state =
    trace_state_text(scope, prop(scope, span_context, "traceState")?)?;
  data_string(scope, context, "tracestate", &state);
  Ok(())
}

fn recording_of(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<bool, Pending> {
  let method = prop(scope, object, "isRecording")?;
  let Ok(function) = v8::Local::<v8::Function>::try_from(method) else {
    return Ok(false);
  };
  let result = function.call(scope, object.into(), &[]).ok_or(Pending)?;
  Ok(result.boolean_value(scope))
}

fn clear_trace(scope: &v8::PinScope, context: v8::Local<v8::Object>) {
  data(scope, context, "traceId", v8::undefined(scope).into());
  data(scope, context, "spanId", v8::undefined(scope).into());
  data_bool(scope, context, "sampled", false);
  data_bool(scope, context, "recording", false);
  data_string(scope, context, "tracestate", "");
}

fn create_context<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parent: Option<v8::Local<v8::Object>>,
) -> v8::Local<'s, v8::Object> {
  let context = v8::Object::new(scope);
  let map = v8::Map::new(scope);
  if let Some(parent) = parent {
    if let Some(previous) = context_map(scope, parent) {
      copy_map(scope, previous, map);
    }
    copy_public(scope, parent, context);
  } else {
    blank_trace(scope, context);
  }
  hide(scope, context, SLOT_VALUES, map.into());
  method(scope, context, "getValue", context_get_value);
  method(scope, context, "setValue", context_set_value);
  method(scope, context, "deleteValue", context_delete_value);
  context
}

fn copy_map(
  scope: &v8::PinScope,
  from: v8::Local<v8::Map>,
  to: v8::Local<v8::Map>,
) {
  let entries = from.as_array(scope);
  let mut index = 0;
  while index + 1 < entries.length() {
    let Some(key) = entries.get_index(scope, index) else {
      return;
    };
    let Some(value) = entries.get_index(scope, index + 1) else {
      return;
    };
    if to.set(scope, key, value).is_none() {
      return;
    }
    index += 2;
  }
}

fn copy_public(
  scope: &v8::PinScope,
  parent: v8::Local<v8::Object>,
  child: v8::Local<v8::Object>,
) {
  for name in [
    "traceId",
    "spanId",
    "sampled",
    "recording",
    "tracestate",
    "baggage",
  ] {
    let Ok(value) = prop(scope, parent, name) else {
      return;
    };
    data(scope, child, name, value);
  }
}

fn blank_trace(scope: &v8::PinScope, context: v8::Local<v8::Object>) {
  data(scope, context, "traceId", v8::undefined(scope).into());
  data(scope, context, "spanId", v8::undefined(scope).into());
  data_bool(scope, context, "sampled", false);
  data_bool(scope, context, "recording", false);
  data_string(scope, context, "tracestate", "");
  data_string(scope, context, "baggage", "");
}

fn root_context<'s>(
  scope: &v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Object>> {
  let global = ROOT.with(|slot| slot.borrow().clone());
  global.map(|global| v8::Local::new(scope, global))
}

fn enter<'s>(
  scope: &v8::PinScope<'s, '_>,
  context: v8::Local<v8::Value>,
  function: v8::Local<v8::Function>,
  this_arg: v8::Local<v8::Value>,
  call_args: &[v8::Local<v8::Value>],
) -> Option<v8::Local<'s, v8::Value>> {
  if !ENABLED.with(Cell::get) {
    return function.call(scope, this_arg, call_args);
  }
  let truthy = match trace_truthy(scope, context) {
    Ok(truthy) => truthy,
    Err(Pending) => return None,
  };
  let previous = scope.get_continuation_preserved_embedder_data();
  if truthy {
    scope.set_continuation_preserved_embedder_data(context);
  } else {
    scope.set_continuation_preserved_embedder_data(v8::undefined(scope).into());
  }
  let result = function.call(scope, this_arg, call_args);
  scope.set_continuation_preserved_embedder_data(previous);
  result
}

fn trace_truthy(
  scope: &v8::PinScope,
  context: v8::Local<v8::Value>,
) -> Result<bool, Pending> {
  let Some(object) = as_object(context) else {
    return Ok(false);
  };
  Ok(prop(scope, object, "traceId")?.boolean_value(scope))
}

struct ParentLink {
  trace_id: String,
  span_id: String,
  sampled: bool,
  tracestate: String,
}

fn parent_of(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
  explicit: v8::Local<v8::Value>,
) -> Result<Option<ParentLink>, Pending> {
  if option_flag(scope, options, "root")? {
    return Ok(None);
  }
  let context = if explicit.boolean_value(scope) {
    explicit
  } else {
    active_context(scope)?.into()
  };
  let Some(object) = as_object(context) else {
    return Ok(None);
  };
  let trace = prop(scope, object, "traceId")?;
  let span = prop(scope, object, "spanId")?;
  if !trace.is_string()
    || !span.is_string()
    || !trace.boolean_value(scope)
    || !span.boolean_value(scope)
  {
    return Ok(None);
  }
  let sampled = prop(scope, object, "sampled")?.boolean_value(scope);
  let state = prop(scope, object, "tracestate")?;
  let tracestate = if state.is_string() {
    state.to_rust_string_lossy(scope)
  } else {
    String::new()
  };
  Ok(Some(ParentLink {
    trace_id: trace.to_rust_string_lossy(scope),
    span_id: span.to_rust_string_lossy(scope),
    sampled,
    tracestate,
  }))
}

fn proto_kind(
  scope: &v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<i64, Pending> {
  let kind = option_value(scope, options, "kind")?;
  let number = kind.int32_value(scope).ok_or(Pending)?.clamp(0, 4);
  Ok(i64::from(number) + 1)
}

fn option_flag(
  scope: &v8::PinScope,
  options: v8::Local<v8::Value>,
  name: &str,
) -> Result<bool, Pending> {
  Ok(option_value(scope, options, name)?.boolean_value(scope))
}

fn option_value<'s>(
  scope: &v8::PinScope<'s, '_>,
  options: v8::Local<v8::Value>,
  name: &str,
) -> Result<v8::Local<'s, v8::Value>, Pending> {
  let Some(object) = as_object(options) else {
    return Ok(v8::undefined(scope).into());
  };
  if options.is_function() {
    return Ok(v8::undefined(scope).into());
  }
  prop(scope, object, name)
}

fn option_string(
  scope: &v8::PinScope,
  options: v8::Local<v8::Value>,
  name: &str,
) -> Result<String, Pending> {
  let value = option_value(scope, options, name)?;
  if value.is_string() {
    Ok(value.to_rust_string_lossy(scope))
  } else {
    Ok(String::new())
  }
}

fn bounds_of(
  scope: &v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<Vec<f64>, Pending> {
  let advice = option_value(scope, options, "advice")?;
  let Some(advice) = as_object(advice) else {
    return Ok(DEFAULT_BOUNDS.to_vec());
  };
  if advice_is_function(advice) {
    return Ok(DEFAULT_BOUNDS.to_vec());
  }
  let list = prop(scope, advice, "explicitBucketBoundaries")?;
  if !list.is_array() {
    return Ok(DEFAULT_BOUNDS.to_vec());
  }
  let array = v8::Local::<v8::Array>::try_from(list).map_err(|_| Pending)?;
  let mut out = Vec::new();
  for index in 0..array.length() {
    let item = array.get_index(scope, index).ok_or(Pending)?;
    if !item.is_number() {
      return Ok(DEFAULT_BOUNDS.to_vec());
    }
    let number = item.number_value(scope).ok_or(Pending)?;
    if !number.is_finite() {
      return Ok(DEFAULT_BOUNDS.to_vec());
    }
    if index > 0 && number <= out[index as usize - 1] {
      return Ok(DEFAULT_BOUNDS.to_vec());
    }
    out.push(number);
  }
  Ok(out)
}

fn advice_is_function(value: v8::Local<v8::Object>) -> bool {
  v8::Local::<v8::Value>::from(value).is_function()
}

fn encode_attrs(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<Value>, Pending> {
  let Some(object) = as_object(value) else {
    return Ok(Vec::new());
  };
  if value.is_function() {
    return Ok(Vec::new());
  }
  let keys = object
    .get_own_property_names(scope, Default::default())
    .ok_or(Pending)?;
  let mut out = Vec::new();
  for index in 0..keys.length() {
    let key = keys.get_index(scope, index).ok_or(Pending)?;
    let Some(name) = property_key(scope, key)? else {
      continue;
    };
    let lookup = v8::String::new(scope, &name).ok_or(Pending)?;
    let item = object.get(scope, lookup.into()).ok_or(Pending)?;
    let Some(encoded) = encode_value(scope, item)? else {
      continue;
    };
    out.push(attr_row(&name, &encoded));
  }
  Ok(out)
}

fn encode_links(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<Value>, Pending> {
  if !value.is_array() {
    return Ok(Vec::new());
  }
  let array = v8::Local::<v8::Array>::try_from(value).map_err(|_| Pending)?;
  let mut out = Vec::new();
  for index in 0..array.length() {
    let link = array.get_index(scope, index).ok_or(Pending)?;
    if let Some(encoded) = encode_link(scope, link)? {
      out.push(encoded);
    }
  }
  Ok(out)
}

fn encode_link(
  scope: &v8::PinScope,
  link: v8::Local<v8::Value>,
) -> Result<Option<Value>, Pending> {
  let Some(link) = as_object(link) else {
    return Ok(None);
  };
  if v8::Local::<v8::Value>::from(link).is_function() {
    return Ok(None);
  }
  let context = prop(scope, link, "context")?;
  let Some(context) = as_object(context) else {
    return Ok(None);
  };
  let trace = prop(scope, context, "traceId")?;
  let span = prop(scope, context, "spanId")?;
  if !trace.is_string() || !span.is_string() {
    return Ok(None);
  }
  let state = trace_state_text(scope, prop(scope, context, "traceState")?)?;
  let attributes = encode_attrs(scope, prop(scope, link, "attributes")?)?;
  Ok(Some(json!({
    "traceId": trace.to_rust_string_lossy(scope),
    "spanId": span.to_rust_string_lossy(scope),
    "tracestate": state,
    "attributes": attributes,
  })))
}

fn trace_state_text(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, Pending> {
  if value.is_string() {
    return Ok(value.to_rust_string_lossy(scope));
  }
  let Some(object) = as_object(value) else {
    return Ok(String::new());
  };
  let serialize = prop(scope, object, "serialize")?;
  let Ok(function) = v8::Local::<v8::Function>::try_from(serialize) else {
    return Ok(String::new());
  };
  let result = function.call(scope, object.into(), &[]).ok_or(Pending)?;
  js_string(scope, result)
}

fn encode_value(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<Value>, Pending> {
  if value.is_string() {
    return Ok(Some(tagged("s", json!(value.to_rust_string_lossy(scope)))));
  }
  if value.is_boolean() {
    return Ok(Some(tagged("b", json!(value.is_true()))));
  }
  if value.is_big_int() {
    let bigint = value.to_big_int(scope).ok_or(Pending)?;
    return Ok(Some(tagged("i", json!(clamp_i64(&bigint).to_string()))));
  }
  if value.is_number() {
    let number = value.number_value(scope).ok_or(Pending)?;
    return Ok(encode_number(number));
  }
  if value.is_array() {
    return encode_array(scope, value);
  }
  Ok(None)
}

fn encode_number(value: f64) -> Option<Value> {
  if !value.is_finite() {
    return None;
  }
  if value.fract() == 0.0 && value.abs() <= MAX_SAFE {
    return Some(tagged("i", json!((value as i64).to_string())));
  }
  Some(tagged("d", json!(value)))
}

fn encode_array(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<Value>, Pending> {
  let array = v8::Local::<v8::Array>::try_from(value).map_err(|_| Pending)?;
  let mut kind = String::new();
  let mut items = Vec::new();
  for index in 0..array.length() {
    let item = array.get_index(scope, index).ok_or(Pending)?;
    if item.is_null_or_undefined() {
      continue;
    }
    let Some(encoded) = encode_value(scope, item)? else {
      return Ok(None);
    };
    let tag = encoded.get("t").and_then(Value::as_str).unwrap_or("");
    if tag.len() != 1 {
      return Ok(None);
    }
    if kind.is_empty() {
      kind = tag.to_string();
    } else if kind != tag {
      return Ok(None);
    }
    if let Some(item) = encoded.get("v") {
      items.push(item.clone());
    }
  }
  if kind.is_empty() || items.is_empty() {
    return Ok(None);
  }
  Ok(Some(tagged(&format!("a{kind}"), json!(items))))
}

fn tagged(kind: &str, value: Value) -> Value {
  json!({ "t": kind, "v": value })
}

fn attr_row(name: &str, encoded: &Value) -> Value {
  json!({
    "k": name,
    "t": encoded.get("t").and_then(Value::as_str).unwrap_or(""),
    "v": encoded.get("v").cloned().unwrap_or(Value::Null),
  })
}

fn is_time(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<bool, Pending> {
  if value.is_number() || value.is_date() || value.is_array() {
    return Ok(true);
  }
  Ok(temporal_nanos(scope, value)?.is_some())
}

fn time_to_nanos(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<String>, Pending> {
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  if value.is_date() {
    let date = v8::Local::<v8::Date>::try_from(value).map_err(|_| Pending)?;
    return Ok(millis_to_nanos(date.value_of()));
  }
  if let Some(text) = temporal_nanos(scope, value)? {
    return Ok(Some(text));
  }
  if value.is_array() {
    return hr_time(scope, value);
  }
  if value.is_number() {
    let number = value.number_value(scope).ok_or(Pending)?;
    return Ok(millis_to_nanos(number));
  }
  Ok(None)
}

fn hr_time(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<String>, Pending> {
  let array = v8::Local::<v8::Array>::try_from(value).map_err(|_| Pending)?;
  let seconds = array.get_index(scope, 0).ok_or(Pending)?;
  let nanos = array.get_index(scope, 1).ok_or(Pending)?;
  let seconds = seconds.number_value(scope).ok_or(Pending)?;
  let nanos = nanos.number_value(scope).ok_or(Pending)?;
  Ok(pair_to_nanos(seconds, nanos))
}

fn temporal_nanos(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<String>, Pending> {
  if !value.is_object() {
    return Ok(None);
  }
  let Some(object) = as_object(value) else {
    return Ok(None);
  };
  if let Some(text) = clock_nanos(scope, object, &TEMPORAL_INSTANT)? {
    return Ok(Some(text));
  }
  clock_nanos(scope, object, &TEMPORAL_ZONED)
}

fn clock_nanos(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  slot: &'static std::thread::LocalKey<TemporalSlot>,
) -> Result<Option<String>, Pending> {
  let getter = slot.with(|slot| slot.borrow().clone());
  let Some(getter) = getter else {
    return Ok(None);
  };
  let getter = v8::Local::new(scope, getter);
  let receiver: v8::Local<v8::Value> = object.into();
  // The captured getter rejects a receiver without the internal slot.
  let text = {
    v8::tc_scope!(let scope, scope);
    let Some(nanos) = getter.call(scope, receiver, &[]) else {
      return Ok(None);
    };
    if !nanos.is_big_int() {
      return Ok(None);
    }
    let Some(bigint) = nanos.to_big_int(scope) else {
      return Ok(None);
    };
    bigint_decimal(&bigint)
  };
  Ok(Some(text))
}

fn millis_to_nanos(millis: f64) -> Option<String> {
  let millis = trunc_i128(millis)?;
  Some(millis.checked_mul(1_000_000)?.to_string())
}

fn pair_to_nanos(seconds: f64, nanos: f64) -> Option<String> {
  let seconds = trunc_i128(seconds)?;
  let nanos = trunc_i128(nanos)?;
  Some(
    seconds
      .checked_mul(1_000_000_000)?
      .checked_add(nanos)?
      .to_string(),
  )
}

fn trunc_i128(value: f64) -> Option<i128> {
  if !value.is_finite() {
    return None;
  }
  let truncated = value.trunc();
  if truncated.abs() > 1.0e30 {
    return None;
  }
  Some(truncated as i128)
}

fn time_json(value: Option<String>) -> Value {
  value.map_or(Value::Null, Value::String)
}

fn metric_number(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<f64>, Pending> {
  if value.is_number() {
    return Ok(Some(value.number_value(scope).ok_or(Pending)?));
  }
  if value.is_big_int() {
    let bigint = value.to_big_int(scope).ok_or(Pending)?;
    return Ok(Some(bigint_to_f64(&bigint)));
  }
  Ok(None)
}

fn bigint_to_f64(bigint: &v8::BigInt) -> f64 {
  let (value, lossless) = bigint.i64_value();
  if lossless {
    return value as f64;
  }
  let count = bigint.word_count();
  if count == 0 {
    return 0.0;
  }
  let mut words = vec![0_u64; count];
  let (negative, words) = bigint.to_words_array(&mut words);
  let mut magnitude = 0.0_f64;
  for (index, word) in words.iter().enumerate() {
    magnitude += (*word as f64) * 2.0_f64.powi(index as i32 * 64);
    if !magnitude.is_finite() {
      break;
    }
  }
  if negative { -magnitude } else { magnitude }
}

fn clamp_i64(bigint: &v8::BigInt) -> i64 {
  let (value, lossless) = bigint.i64_value();
  if lossless {
    return value;
  }
  let mut word = [0_u64; 1];
  let (negative, _) = bigint.to_words_array(&mut word);
  if negative { i64::MIN } else { i64::MAX }
}

fn bigint_decimal(bigint: &v8::BigInt) -> String {
  let (value, lossless) = bigint.i64_value();
  if lossless {
    return value.to_string();
  }
  let count = bigint.word_count().max(1);
  let mut words = vec![0_u64; count];
  let (negative, words) = bigint.to_words_array(&mut words);
  if words.is_empty() || words.iter().all(|word| *word == 0) {
    return "0".to_string();
  }
  let mut digits: Vec<u8> = Vec::new();
  for word in words.iter().rev() {
    let mut carry = u128::from(*word);
    if digits.is_empty() {
      while carry > 0 {
        digits.push((carry % 10) as u8);
        carry /= 10;
      }
      continue;
    }
    for digit in &mut digits {
      carry += u128::from(*digit) << 64;
      *digit = (carry % 10) as u8;
      carry /= 10;
    }
    while carry > 0 {
      digits.push((carry % 10) as u8);
      carry /= 10;
    }
  }
  let mut text = String::new();
  if negative {
    text.push('-');
  }
  for digit in digits.iter().rev() {
    text.push(char::from(b'0' + digit));
  }
  if text.is_empty() || text == "-" {
    "0".to_string()
  } else {
    text
  }
}

fn read_carrier<'s>(
  scope: &v8::PinScope<'s, '_>,
  carrier: v8::Local<v8::Value>,
  getter: v8::Local<v8::Value>,
  key: &str,
) -> Result<v8::Local<'s, v8::Value>, Pending> {
  if let Some(getter) = as_object(getter)
    && !v8::Local::<v8::Value>::from(getter).is_function()
  {
    let method = prop(scope, getter, "get")?;
    if let Ok(function) = v8::Local::<v8::Function>::try_from(method) {
      let name = v8::String::new(scope, key).ok_or(Pending)?;
      return function
        .call(scope, getter.into(), &[carrier, name.into()])
        .ok_or(Pending);
    }
  }
  if let Some(object) = as_object(carrier) {
    let name = v8::String::new(scope, key).ok_or(Pending)?;
    return object.get(scope, name.into()).ok_or(Pending);
  }
  Ok(v8::undefined(scope).into())
}

fn write_carrier(
  scope: &v8::PinScope,
  carrier: v8::Local<v8::Value>,
  setter: v8::Local<v8::Value>,
  key: &str,
  value: v8::Local<v8::Value>,
) -> Result<(), Pending> {
  if let Some(setter) = as_object(setter)
    && !v8::Local::<v8::Value>::from(setter).is_function()
  {
    let method = prop(scope, setter, "set")?;
    if let Ok(function) = v8::Local::<v8::Function>::try_from(method) {
      let name = v8::String::new(scope, key).ok_or(Pending)?;
      function
        .call(scope, setter.into(), &[carrier, name.into(), value])
        .ok_or(Pending)?;
      return Ok(());
    }
  }
  if let Some(object) = as_object(carrier) {
    let name = v8::String::new(scope, key).ok_or(Pending)?;
    if object.set(scope, name.into(), value).is_none() {
      return Err(Pending);
    }
  }
  Ok(())
}

fn submit_span_update(payload: Value) {
  crate::pipeline::span_update_json(&payload.to_string());
}

#[allow(clippy::too_many_arguments)]
fn submit_metric(
  name: &str,
  scope_name: &str,
  version: &str,
  description: &str,
  unit: &str,
  kind: &str,
  value: f64,
  absolute: bool,
  bounds: &[f64],
  attributes: &[Value],
) {
  crate::pipeline::metric_json(
    &json!({
      "name": name,
      "scope": scope_name,
      "version": version,
      "description": description,
      "unit": unit,
      "kind": kind,
      "value": value,
      "absolute": absolute,
      "attributes": attributes,
      "bounds": bounds,
    })
    .to_string(),
  );
}

fn span_live(scope: &v8::PinScope, span: v8::Local<v8::Object>) -> bool {
  hidden_bool(scope, span, SLOT_RECORDING)
    && !hidden_bool(scope, span, SLOT_ENDED)
    && !hidden_bool(scope, span, SLOT_EXTERNAL)
}

fn span_id(scope: &v8::PinScope, span: v8::Local<v8::Object>) -> u64 {
  hidden_string(scope, span, SLOT_ID).parse().unwrap_or(0)
}

fn scope_name(scope: &v8::PinScope, value: v8::Local<v8::Value>) -> String {
  if value.is_string() {
    let text = value.to_rust_string_lossy(scope);
    if !text.is_empty() {
      return text;
    }
  }
  "yuzuko".to_string()
}

fn scope_version(scope: &v8::PinScope, value: v8::Local<v8::Value>) -> String {
  if value.is_string() {
    value.to_rust_string_lossy(scope)
  } else {
    String::new()
  }
}

fn span_name(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, Pending> {
  if value.is_null_or_undefined() {
    Ok(String::new())
  } else {
    js_string(scope, value)
  }
}

fn js_string(
  scope: &v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, Pending> {
  let text = value.to_string(scope).ok_or(Pending)?;
  Ok(text.to_rust_string_lossy(scope))
}

fn property_key(
  scope: &v8::PinScope,
  key: v8::Local<v8::Value>,
) -> Result<Option<String>, Pending> {
  if key.is_symbol() {
    return Ok(None);
  }
  if key.is_string() {
    return Ok(Some(key.to_rust_string_lossy(scope)));
  }
  Ok(Some(js_string(scope, key)?))
}

fn json_u64(value: &Value, name: &str) -> u64 {
  value.get(name).and_then(Value::as_u64).unwrap_or(0)
}

fn json_string(value: &Value, name: &str) -> String {
  value
    .get(name)
    .and_then(Value::as_str)
    .unwrap_or("")
    .to_string()
}

fn prop<'s>(
  scope: &v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<v8::Local<'s, v8::Value>, Pending> {
  let key = v8::String::new(scope, name).ok_or(Pending)?;
  object.get(scope, key.into()).ok_or(Pending)
}

fn as_object(value: v8::Local<v8::Value>) -> Option<v8::Local<v8::Object>> {
  if value.is_null_or_undefined() {
    return None;
  }
  v8::Local::<v8::Object>::try_from(value).ok()
}

fn context_map<'s>(
  scope: &v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
) -> Option<v8::Local<'s, v8::Map>> {
  let value = reveal(scope, object, SLOT_VALUES)?;
  v8::Local::<v8::Map>::try_from(value).ok()
}

fn map_set(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  api: bool,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let Some(map) = context_map(scope, object) else {
    return;
  };
  let Some(key) = registry_symbol(scope, api, name) else {
    return;
  };
  let _ = map.set(scope, key.into(), value);
}

fn hidden_index(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Option<usize> {
  let value = reveal(scope, object, SLOT_INDEX)?;
  let number = value.number_value(scope)?;
  if number.is_finite() && number >= 0.0 {
    Some(number as usize)
  } else {
    None
  }
}

fn hidden_bounds(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Vec<f64> {
  let Some(value) = reveal(scope, object, SLOT_BOUNDS) else {
    return Vec::new();
  };
  let Ok(array) = v8::Local::<v8::Array>::try_from(value) else {
    return Vec::new();
  };
  let mut out = Vec::new();
  for index in 0..array.length() {
    let Some(item) = array.get_index(scope, index) else {
      break;
    };
    let Some(number) = item.number_value(scope) else {
      break;
    };
    out.push(number);
  }
  out
}

fn hide_bounds(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  bounds: &[f64],
) {
  let array = v8::Array::new(scope, bounds.len() as i32);
  for (index, bound) in bounds.iter().enumerate() {
    let number = v8::Number::new(scope, *bound);
    define_index(scope, array.into(), index as u32, number.into());
  }
  hide(scope, object, SLOT_BOUNDS, array.into());
}

fn hidden_string(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> String {
  reveal(scope, object, name)
    .filter(|value| value.is_string())
    .map(|value| value.to_rust_string_lossy(scope))
    .unwrap_or_default()
}

fn hidden_bool(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> bool {
  reveal(scope, object, name).is_some_and(|value| value.is_true())
}

fn hide_string(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let Some(text) = v8::String::new(scope, value) else {
    return;
  };
  hide(scope, object, name, text.into());
}

fn hide_bool(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: bool,
) {
  hide(scope, object, name, v8::Boolean::new(scope, value).into());
}

fn hide(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let Some(symbol) = registry_symbol(scope, true, name) else {
    return;
  };
  let _ = object.define_own_property(
    scope,
    symbol.into(),
    value,
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn reveal<'s>(
  scope: &v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<v8::Local<'s, v8::Value>> {
  let symbol = registry_symbol(scope, true, name)?;
  object.get(scope, symbol.into())
}

fn is_registry_symbol(
  scope: &v8::PinScope,
  key: v8::Local<v8::Value>,
  api: bool,
  name: &str,
) -> bool {
  registry_symbol(scope, api, name)
    .is_some_and(|symbol| key.strict_equals(symbol.into()))
}

fn registry_symbol<'s>(
  scope: &v8::PinScope<'s, '_>,
  api: bool,
  name: &str,
) -> Option<v8::Local<'s, v8::Symbol>> {
  let key = v8::String::new(scope, name)?;
  Some(if api {
    v8::Symbol::for_api(scope, key)
  } else {
    v8::Symbol::for_key(scope, key)
  })
}

fn method(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
) {
  let Some(function) = v8::Function::new(scope, callback) else {
    return;
  };
  data(scope, object, name, function.into());
}

fn define_index(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  index: u32,
  value: v8::Local<v8::Value>,
) {
  let Some(key) = v8::String::new(scope, &index.to_string()) else {
    return;
  };
  let _ = object.create_data_property(scope, key.into(), value);
}

fn data(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let _ = object.create_data_property(scope, key.into(), value);
}

fn data_string(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let Some(text) = v8::String::new(scope, value) else {
    return;
  };
  data(scope, object, name, text.into());
}

fn data_bool(
  scope: &v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: bool,
) {
  data(scope, object, name, v8::Boolean::new(scope, value).into());
}

fn bare_object<'s>(scope: &v8::PinScope<'s, '_>) -> v8::Local<'s, v8::Object> {
  v8::Object::with_prototype_and_properties(
    scope,
    v8::null(scope).into(),
    &[],
    &[],
  )
}

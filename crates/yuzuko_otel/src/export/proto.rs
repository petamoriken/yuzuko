//! A small OTLP protobuf encoder and the protobuf JSON mapping.

use serde_json::{Map, Value, json};

use crate::attr::{Attr, KeyValue};

pub fn encode_traces(resource: &[KeyValue], spans: &[SpanOut]) -> Vec<u8> {
  let mut scope_spans = Vec::new();
  for group in groups(spans, |span| (&span.scope_name, &span.scope_version)) {
    let mut body = Vec::new();
    append_message(
      &mut body,
      1,
      &scope(&group[0].scope_name, &group[0].scope_version),
    );
    for span in group {
      append_message(&mut body, 2, &span_message(span));
    }
    scope_spans.push(body);
  }
  let mut resource_spans = Vec::new();
  append_message(&mut resource_spans, 1, &resource_message(resource));
  for scope in scope_spans {
    append_message(&mut resource_spans, 2, &scope);
  }
  let mut out = Vec::new();
  append_message(&mut out, 1, &resource_spans);
  out
}

pub fn encode_logs(resource: &[KeyValue], logs: &[LogOut]) -> Vec<u8> {
  let mut scope_logs = Vec::new();
  for group in groups(logs, |log| (&log.scope_name, &log.scope_version)) {
    let mut body = Vec::new();
    append_message(
      &mut body,
      1,
      &scope(&group[0].scope_name, &group[0].scope_version),
    );
    for log in group {
      append_message(&mut body, 2, &log_message(log));
    }
    scope_logs.push(body);
  }
  let mut resource_logs = Vec::new();
  append_message(&mut resource_logs, 1, &resource_message(resource));
  for scope in scope_logs {
    append_message(&mut resource_logs, 2, &scope);
  }
  let mut out = Vec::new();
  append_message(&mut out, 1, &resource_logs);
  out
}

pub fn encode_metrics(resource: &[KeyValue], metrics: &[MetricOut]) -> Vec<u8> {
  let mut scope_metrics = Vec::new();
  for group in groups(metrics, |metric| {
    (&metric.scope_name, &metric.scope_version)
  }) {
    let mut body = Vec::new();
    append_message(
      &mut body,
      1,
      &scope(&group[0].scope_name, &group[0].scope_version),
    );
    for metric in group {
      append_message(&mut body, 2, &metric_message(metric));
    }
    scope_metrics.push(body);
  }
  let mut resource_metrics = Vec::new();
  append_message(&mut resource_metrics, 1, &resource_message(resource));
  for scope in scope_metrics {
    append_message(&mut resource_metrics, 2, &scope);
  }
  let mut out = Vec::new();
  append_message(&mut out, 1, &resource_metrics);
  out
}

pub fn json_traces(resource: &[KeyValue], spans: &[SpanOut]) -> Value {
  let mut scope_spans = Vec::new();
  for group in groups(spans, |span| (&span.scope_name, &span.scope_version)) {
    scope_spans.push(json!({
      "scope": scope_json(&group[0].scope_name, &group[0].scope_version),
      "spans": group.iter().map(|span| span_json(span)).collect::<Vec<_>>(),
    }));
  }
  json!({
    "resourceSpans": [{
      "resource": { "attributes": attrs_json(resource) },
      "scopeSpans": scope_spans,
    }]
  })
}

pub fn json_logs(resource: &[KeyValue], logs: &[LogOut]) -> Value {
  let mut scope_logs = Vec::new();
  for group in groups(logs, |log| (&log.scope_name, &log.scope_version)) {
    scope_logs.push(json!({
      "scope": scope_json(&group[0].scope_name, &group[0].scope_version),
      "logRecords": group.iter().map(|log| log_json(log)).collect::<Vec<_>>(),
    }));
  }
  json!({
    "resourceLogs": [{
      "resource": { "attributes": attrs_json(resource) },
      "scopeLogs": scope_logs,
    }]
  })
}

pub fn json_metrics(resource: &[KeyValue], metrics: &[MetricOut]) -> Value {
  let mut scope_metrics = Vec::new();
  for group in groups(metrics, |metric| {
    (&metric.scope_name, &metric.scope_version)
  }) {
    scope_metrics.push(json!({
      "scope": scope_json(&group[0].scope_name, &group[0].scope_version),
      "metrics": group
        .iter()
        .map(|metric| metric_json(metric))
        .collect::<Vec<_>>(),
    }));
  }
  json!({
    "resourceMetrics": [{
      "resource": { "attributes": attrs_json(resource) },
      "scopeMetrics": scope_metrics,
    }]
  })
}

#[derive(Clone, Debug)]
pub struct SpanOut {
  pub trace_id: [u8; 16],
  pub span_id: [u8; 8],
  pub parent_span_id: Option<[u8; 8]>,
  pub tracestate: String,
  pub name: String,
  pub kind: i32,
  pub start_unix_nano: u64,
  pub end_unix_nano: u64,
  pub attributes: Vec<KeyValue>,
  pub dropped_attributes: u32,
  pub events: Vec<EventOut>,
  pub dropped_events: u32,
  pub links: Vec<LinkOut>,
  pub dropped_links: u32,
  pub status_code: i32,
  pub status_message: String,
  pub scope_name: String,
  pub scope_version: String,
}

#[derive(Clone, Debug)]
pub struct EventOut {
  pub time_unix_nano: u64,
  pub name: String,
  pub attributes: Vec<KeyValue>,
  pub dropped_attributes: u32,
}

#[derive(Clone, Debug)]
pub struct LinkOut {
  pub trace_id: [u8; 16],
  pub span_id: [u8; 8],
  pub tracestate: String,
  pub attributes: Vec<KeyValue>,
  pub dropped_attributes: u32,
}

#[derive(Clone, Debug)]
pub struct LogOut {
  pub time_unix_nano: u64,
  pub severity_number: i32,
  pub severity_text: String,
  pub body: String,
  pub attributes: Vec<KeyValue>,
  pub dropped_attributes: u32,
  pub trace_id: Option<[u8; 16]>,
  pub span_id: Option<[u8; 8]>,
  pub scope_name: String,
  pub scope_version: String,
}

#[derive(Clone, Debug)]
pub struct MetricOut {
  pub name: String,
  pub description: String,
  pub unit: String,
  pub kind: MetricKind,
  pub scope_name: String,
  pub scope_version: String,
  pub points: Vec<PointOut>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricKind {
  Counter,
  UpDown,
  Gauge,
  Histogram,
}

#[derive(Clone, Debug)]
pub struct PointOut {
  pub attributes: Vec<KeyValue>,
  pub start_unix_nano: u64,
  pub time_unix_nano: u64,
  pub value: f64,
  pub count: u64,
  pub sum: f64,
  pub bounds: Vec<f64>,
  pub buckets: Vec<u64>,
  pub min: f64,
  pub max: f64,
  pub has_extrema: bool,
}

fn groups<T>(items: &[T], key: impl Fn(&T) -> (&str, &str)) -> Vec<Vec<&T>> {
  let mut out: Vec<(&str, &str, Vec<&T>)> = Vec::new();
  for item in items {
    let (name, version) = key(item);
    if let Some(group) = out
      .iter_mut()
      .find(|(existing, ver, _)| *existing == name && *ver == version)
    {
      group.2.push(item);
    } else {
      out.push((name, version, vec![item]));
    }
  }
  out.into_iter().map(|(_, _, group)| group).collect()
}

fn resource_message(resource: &[KeyValue]) -> Vec<u8> {
  let mut out = Vec::new();
  for item in resource {
    append_message(&mut out, 1, &key_value(item));
  }
  out
}

fn scope(name: &str, version: &str) -> Vec<u8> {
  let mut out = Vec::new();
  append_string(&mut out, 1, name);
  if !version.is_empty() {
    append_string(&mut out, 2, version);
  }
  out
}

fn span_message(span: &SpanOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_bytes(&mut out, 1, &span.trace_id);
  append_bytes(&mut out, 2, &span.span_id);
  if !span.tracestate.is_empty() {
    append_string(&mut out, 3, &span.tracestate);
  }
  if let Some(parent) = span.parent_span_id {
    append_bytes(&mut out, 4, &parent);
  }
  append_string(&mut out, 5, &span.name);
  if span.kind != 0 {
    append_varint_field(&mut out, 6, span.kind as u64);
  }
  append_fixed64(&mut out, 7, span.start_unix_nano);
  append_fixed64(&mut out, 8, span.end_unix_nano);
  for item in &span.attributes {
    append_message(&mut out, 9, &key_value(item));
  }
  if span.dropped_attributes != 0 {
    append_varint_field(&mut out, 10, span.dropped_attributes as u64);
  }
  for event in &span.events {
    append_message(&mut out, 11, &event_message(event));
  }
  if span.dropped_events != 0 {
    append_varint_field(&mut out, 12, span.dropped_events as u64);
  }
  for link in &span.links {
    append_message(&mut out, 13, &link_message(link));
  }
  if span.dropped_links != 0 {
    append_varint_field(&mut out, 14, span.dropped_links as u64);
  }
  if span.status_code != 0 || !span.status_message.is_empty() {
    append_message(&mut out, 15, &status_message(span));
  }
  out
}

fn event_message(event: &EventOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_fixed64(&mut out, 1, event.time_unix_nano);
  append_string(&mut out, 2, &event.name);
  for item in &event.attributes {
    append_message(&mut out, 3, &key_value(item));
  }
  if event.dropped_attributes != 0 {
    append_varint_field(&mut out, 4, event.dropped_attributes as u64);
  }
  out
}

fn link_message(link: &LinkOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_bytes(&mut out, 1, &link.trace_id);
  append_bytes(&mut out, 2, &link.span_id);
  if !link.tracestate.is_empty() {
    append_string(&mut out, 3, &link.tracestate);
  }
  for item in &link.attributes {
    append_message(&mut out, 4, &key_value(item));
  }
  if link.dropped_attributes != 0 {
    append_varint_field(&mut out, 5, link.dropped_attributes as u64);
  }
  out
}

fn status_message(span: &SpanOut) -> Vec<u8> {
  let mut out = Vec::new();
  if !span.status_message.is_empty() {
    append_string(&mut out, 2, &span.status_message);
  }
  if span.status_code != 0 {
    append_varint_field(&mut out, 3, span.status_code as u64);
  }
  out
}

fn log_message(log: &LogOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_fixed64(&mut out, 1, log.time_unix_nano);
  if log.severity_number != 0 {
    append_varint_field(&mut out, 2, log.severity_number as u64);
  }
  if !log.severity_text.is_empty() {
    append_string(&mut out, 3, &log.severity_text);
  }
  append_message(&mut out, 5, &any_message(&Attr::Str(log.body.clone())));
  for item in &log.attributes {
    append_message(&mut out, 6, &key_value(item));
  }
  if log.dropped_attributes != 0 {
    append_varint_field(&mut out, 7, log.dropped_attributes as u64);
  }
  if let Some(trace) = log.trace_id {
    append_bytes(&mut out, 9, &trace);
  }
  if let Some(span) = log.span_id {
    append_bytes(&mut out, 10, &span);
  }
  append_fixed64(&mut out, 11, log.time_unix_nano);
  out
}

fn metric_message(metric: &MetricOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_string(&mut out, 1, &metric.name);
  if !metric.description.is_empty() {
    append_string(&mut out, 2, &metric.description);
  }
  if !metric.unit.is_empty() {
    append_string(&mut out, 3, &metric.unit);
  }
  match metric.kind {
    MetricKind::Gauge => append_message(&mut out, 5, &gauge_message(metric)),
    MetricKind::Counter | MetricKind::UpDown => {
      append_message(&mut out, 7, &sum_message(metric));
    }
    MetricKind::Histogram => {
      append_message(&mut out, 9, &histogram_message(metric));
    }
  }
  out
}

fn gauge_message(metric: &MetricOut) -> Vec<u8> {
  let mut out = Vec::new();
  for point in &metric.points {
    append_message(&mut out, 1, &number_point(point));
  }
  out
}

fn sum_message(metric: &MetricOut) -> Vec<u8> {
  let mut out = Vec::new();
  for point in &metric.points {
    append_message(&mut out, 1, &number_point(point));
  }
  append_varint_field(&mut out, 2, 2);
  append_varint_field(
    &mut out,
    3,
    if metric.kind == MetricKind::Counter {
      1
    } else {
      0
    },
  );
  out
}

fn histogram_message(metric: &MetricOut) -> Vec<u8> {
  let mut out = Vec::new();
  for point in &metric.points {
    append_message(&mut out, 1, &histogram_point(point));
  }
  append_varint_field(&mut out, 2, 2);
  out
}

fn number_point(point: &PointOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_fixed64(&mut out, 2, point.start_unix_nano);
  append_fixed64(&mut out, 3, point.time_unix_nano);
  append_fixed64(&mut out, 4, point.value.to_bits());
  for item in &point.attributes {
    append_message(&mut out, 7, &key_value(item));
  }
  out
}

fn histogram_point(point: &PointOut) -> Vec<u8> {
  let mut out = Vec::new();
  append_fixed64(&mut out, 2, point.start_unix_nano);
  append_fixed64(&mut out, 3, point.time_unix_nano);
  append_fixed64(&mut out, 4, point.count);
  append_fixed64(&mut out, 5, point.sum.to_bits());
  let mut buckets = Vec::new();
  for count in &point.buckets {
    buckets.extend_from_slice(&count.to_le_bytes());
  }
  append_bytes(&mut out, 6, &buckets);
  let mut bounds = Vec::new();
  for bound in &point.bounds {
    bounds.extend_from_slice(&bound.to_le_bytes());
  }
  append_bytes(&mut out, 7, &bounds);
  for item in &point.attributes {
    append_message(&mut out, 9, &key_value(item));
  }
  if point.has_extrema {
    append_fixed64(&mut out, 11, point.min.to_bits());
    append_fixed64(&mut out, 12, point.max.to_bits());
  }
  out
}

fn key_value(item: &KeyValue) -> Vec<u8> {
  let mut out = Vec::new();
  append_string(&mut out, 1, &item.key);
  append_message(&mut out, 2, &any_message(&item.value));
  out
}

fn any_message(value: &Attr) -> Vec<u8> {
  let mut out = Vec::new();
  match value {
    Attr::Str(text) => append_string(&mut out, 1, text),
    Attr::Bool(flag) => append_varint_field(&mut out, 2, u64::from(*flag)),
    Attr::Int(number) => append_varint_field(&mut out, 3, *number as u64),
    Attr::Double(number) => append_fixed64(&mut out, 4, number.to_bits()),
    Attr::Strs(values) => {
      append_message(
        &mut out,
        5,
        &array_message(values.iter().map(|v| Attr::Str(v.clone()))),
      );
    }
    Attr::Bools(values) => {
      append_message(
        &mut out,
        5,
        &array_message(values.iter().copied().map(Attr::Bool)),
      );
    }
    Attr::Ints(values) => {
      append_message(
        &mut out,
        5,
        &array_message(values.iter().copied().map(Attr::Int)),
      );
    }
    Attr::Doubles(values) => {
      append_message(
        &mut out,
        5,
        &array_message(values.iter().copied().map(Attr::Double)),
      );
    }
  }
  out
}

fn array_message(values: impl Iterator<Item = Attr>) -> Vec<u8> {
  let mut out = Vec::new();
  for value in values {
    append_message(&mut out, 1, &any_message(&value));
  }
  out
}

fn append_varint_field(out: &mut Vec<u8>, field: u32, value: u64) {
  append_key(out, field, 0);
  append_varint(out, value);
}

fn append_fixed64(out: &mut Vec<u8>, field: u32, value: u64) {
  append_key(out, field, 1);
  out.extend_from_slice(&value.to_le_bytes());
}

fn append_bytes(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
  append_key(out, field, 2);
  append_varint(out, bytes.len() as u64);
  out.extend_from_slice(bytes);
}

fn append_string(out: &mut Vec<u8>, field: u32, text: &str) {
  append_bytes(out, field, text.as_bytes());
}

fn append_message(out: &mut Vec<u8>, field: u32, message: &[u8]) {
  append_bytes(out, field, message);
}

fn append_key(out: &mut Vec<u8>, field: u32, wire: u32) {
  append_varint(out, u64::from((field << 3) | wire));
}

fn append_varint(out: &mut Vec<u8>, mut value: u64) {
  loop {
    let mut byte = (value & 0x7f) as u8;
    value >>= 7;
    if value != 0 {
      byte |= 0x80;
    }
    out.push(byte);
    if value == 0 {
      break;
    }
  }
}

fn scope_json(name: &str, version: &str) -> Value {
  let mut map = Map::new();
  map.insert("name".to_string(), Value::String(name.to_string()));
  if !version.is_empty() {
    map.insert("version".to_string(), Value::String(version.to_string()));
  }
  Value::Object(map)
}

fn attrs_json(items: &[KeyValue]) -> Value {
  Value::Array(items.iter().map(key_value_json).collect())
}

fn key_value_json(item: &KeyValue) -> Value {
  json!({
    "key": item.key,
    "value": any_json(&item.value),
  })
}

fn any_json(value: &Attr) -> Value {
  match value {
    Attr::Str(text) => json!({ "stringValue": text }),
    Attr::Bool(flag) => json!({ "boolValue": flag }),
    Attr::Int(number) => json!({ "intValue": number.to_string() }),
    Attr::Double(number) => json!({ "doubleValue": number }),
    Attr::Strs(values) => {
      array_json(values.iter().map(|v| Attr::Str(v.clone())))
    }
    Attr::Bools(values) => array_json(values.iter().copied().map(Attr::Bool)),
    Attr::Ints(values) => array_json(values.iter().copied().map(Attr::Int)),
    Attr::Doubles(values) => {
      array_json(values.iter().copied().map(Attr::Double))
    }
  }
}

fn array_json(values: impl Iterator<Item = Attr>) -> Value {
  json!({
    "arrayValue": {
      "values": values.map(|value| any_json(&value)).collect::<Vec<_>>(),
    }
  })
}

fn span_json(span: &SpanOut) -> Value {
  let mut map = Map::new();
  map.insert("traceId".to_string(), Value::String(hex(&span.trace_id)));
  map.insert("spanId".to_string(), Value::String(hex(&span.span_id)));
  if let Some(parent) = span.parent_span_id {
    map.insert("parentSpanId".to_string(), Value::String(hex(&parent)));
  }
  if !span.tracestate.is_empty() {
    map.insert(
      "traceState".to_string(),
      Value::String(span.tracestate.clone()),
    );
  }
  map.insert("name".to_string(), Value::String(span.name.clone()));
  map.insert("kind".to_string(), json!(span_kind(span.kind)));
  map.insert(
    "startTimeUnixNano".to_string(),
    Value::String(span.start_unix_nano.to_string()),
  );
  map.insert(
    "endTimeUnixNano".to_string(),
    Value::String(span.end_unix_nano.to_string()),
  );
  if !span.attributes.is_empty() {
    map.insert("attributes".to_string(), attrs_json(&span.attributes));
  }
  if span.dropped_attributes != 0 {
    map.insert(
      "droppedAttributesCount".to_string(),
      json!(span.dropped_attributes),
    );
  }
  if !span.events.is_empty() {
    map.insert(
      "events".to_string(),
      Value::Array(span.events.iter().map(event_json).collect()),
    );
  }
  if !span.links.is_empty() {
    map.insert(
      "links".to_string(),
      Value::Array(span.links.iter().map(link_json).collect()),
    );
  }
  if span.status_code != 0 || !span.status_message.is_empty() {
    let mut status = Map::new();
    status.insert("code".to_string(), json!(status_code(span.status_code)));
    if !span.status_message.is_empty() {
      status.insert(
        "message".to_string(),
        Value::String(span.status_message.clone()),
      );
    }
    map.insert("status".to_string(), Value::Object(status));
  }
  Value::Object(map)
}

fn event_json(event: &EventOut) -> Value {
  json!({
    "timeUnixNano": event.time_unix_nano.to_string(),
    "name": event.name,
    "attributes": attrs_json(&event.attributes),
  })
}

fn link_json(link: &LinkOut) -> Value {
  json!({
    "traceId": hex(&link.trace_id),
    "spanId": hex(&link.span_id),
    "attributes": attrs_json(&link.attributes),
  })
}

fn log_json(log: &LogOut) -> Value {
  let mut map = Map::new();
  map.insert(
    "timeUnixNano".to_string(),
    Value::String(log.time_unix_nano.to_string()),
  );
  map.insert(
    "observedTimeUnixNano".to_string(),
    Value::String(log.time_unix_nano.to_string()),
  );
  if log.severity_number != 0 {
    map.insert("severityNumber".to_string(), json!(log.severity_number));
  }
  if !log.severity_text.is_empty() {
    map.insert(
      "severityText".to_string(),
      Value::String(log.severity_text.clone()),
    );
  }
  map.insert("body".to_string(), any_json(&Attr::Str(log.body.clone())));
  if let Some(trace) = log.trace_id {
    map.insert("traceId".to_string(), Value::String(hex(&trace)));
  }
  if let Some(span) = log.span_id {
    map.insert("spanId".to_string(), Value::String(hex(&span)));
  }
  if !log.attributes.is_empty() {
    map.insert("attributes".to_string(), attrs_json(&log.attributes));
  }
  Value::Object(map)
}

fn metric_json(metric: &MetricOut) -> Value {
  let mut map = Map::new();
  map.insert("name".to_string(), Value::String(metric.name.clone()));
  if !metric.description.is_empty() {
    map.insert(
      "description".to_string(),
      Value::String(metric.description.clone()),
    );
  }
  if !metric.unit.is_empty() {
    map.insert("unit".to_string(), Value::String(metric.unit.clone()));
  }
  match metric.kind {
    MetricKind::Gauge => {
      map.insert(
        "gauge".to_string(),
        json!({ "dataPoints": metric.points.iter().map(number_json).collect::<Vec<_>>() }),
      );
    }
    MetricKind::Counter | MetricKind::UpDown => {
      map.insert(
        "sum".to_string(),
        json!({
          "dataPoints": metric.points.iter().map(number_json).collect::<Vec<_>>(),
          "aggregationTemporality": CUMULATIVE,
          "isMonotonic": metric.kind == MetricKind::Counter,
        }),
      );
    }
    MetricKind::Histogram => {
      map.insert(
        "histogram".to_string(),
        json!({
          "dataPoints": metric.points.iter().map(histogram_json).collect::<Vec<_>>(),
          "aggregationTemporality": CUMULATIVE,
        }),
      );
    }
  }
  Value::Object(map)
}

fn number_json(point: &PointOut) -> Value {
  let mut map = Map::new();
  map.insert(
    "startTimeUnixNano".to_string(),
    Value::String(point.start_unix_nano.to_string()),
  );
  map.insert(
    "timeUnixNano".to_string(),
    Value::String(point.time_unix_nano.to_string()),
  );
  map.insert("asDouble".to_string(), json!(point.value));
  if !point.attributes.is_empty() {
    map.insert("attributes".to_string(), attrs_json(&point.attributes));
  }
  Value::Object(map)
}

fn histogram_json(point: &PointOut) -> Value {
  json!({
    "startTimeUnixNano": point.start_unix_nano.to_string(),
    "timeUnixNano": point.time_unix_nano.to_string(),
    "count": point.count.to_string(),
    "sum": point.sum,
    "bucketCounts": point.buckets.iter().map(|count| count.to_string()).collect::<Vec<_>>(),
    "explicitBounds": point.bounds,
    "attributes": attrs_json(&point.attributes),
  })
}

/// `AGGREGATION_TEMPORALITY_CUMULATIVE`. OTLP/JSON writes enums as integers.
const CUMULATIVE: i32 = 2;

/// An unknown kind is internal.
fn span_kind(kind: i32) -> i32 {
  if (2..=5).contains(&kind) { kind } else { 1 }
}

/// An unknown status code is unset.
fn status_code(code: i32) -> i32 {
  if (1..=2).contains(&code) { code } else { 0 }
}

fn hex(bytes: &[u8]) -> String {
  bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn protobuf_contains_the_trace_id_and_the_name() {
    let trace_id = [
      0x4b, 0xf9, 0x2f, 0x35, 0x77, 0xb3, 0x4d, 0xa6, 0xa3, 0xce, 0x92, 0x9d,
      0x0e, 0x0e, 0x47, 0x36,
    ];
    let span = SpanOut {
      trace_id,
      span_id: [1, 2, 3, 4, 5, 6, 7, 8],
      parent_span_id: None,
      tracestate: String::new(),
      name: "work".to_string(),
      kind: 1,
      start_unix_nano: 1,
      end_unix_nano: 2,
      attributes: Vec::new(),
      dropped_attributes: 0,
      events: Vec::new(),
      dropped_events: 0,
      links: Vec::new(),
      dropped_links: 0,
      status_code: 0,
      status_message: String::new(),
      scope_name: "yuzuko".to_string(),
      scope_version: "0.3.0".to_string(),
    };
    let bytes = encode_traces(&[], std::slice::from_ref(&span));
    assert!(bytes.windows(16).any(|window| window == trace_id));
    assert!(bytes.windows(4).any(|window| window == b"work"));
  }

  /// OTLP/JSON, "JSON Protobuf Encoding": `traceId` and `spanId` are
  /// case-insensitive hex strings, not base64.
  #[test]
  fn otlp_json_ids_are_hex() {
    let (span, log, _) = otlp_json_samples();
    let span = &span["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
    let log = &log["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0];
    let ids = [
      &span["traceId"],
      &span["spanId"],
      &span["parentSpanId"],
      &span["links"][0]["traceId"],
      &span["links"][0]["spanId"],
      &log["traceId"],
      &log["spanId"],
    ]
    .map(|id| id.as_str().unwrap().to_ascii_lowercase());
    let trace = "ab".repeat(16);
    let id = "cd".repeat(8);
    assert_eq!(
      ids,
      [&trace, &id, &id, &trace, &id, &trace, &id].map(String::clone)
    );
  }

  /// The same section: enum values MUST be integers, never names.
  #[test]
  fn otlp_json_enums_are_integers() {
    let (span, log, metric) = otlp_json_samples();
    let span = &span["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
    let log = &log["resourceLogs"][0]["scopeLogs"][0]["logRecords"][0];
    let sum =
      &metric["resourceMetrics"][0]["scopeMetrics"][0]["metrics"][0]["sum"];
    assert_eq!(
      json!([
        span["kind"],
        span["status"]["code"],
        log["severityNumber"],
        sum["aggregationTemporality"],
      ]),
      json!([3, 2, 9, 2])
    );
  }

  fn otlp_json_samples() -> (Value, Value, Value) {
    let trace_id = [0xab; 16];
    let span_id = [0xcd; 8];
    let span = SpanOut {
      trace_id,
      span_id,
      parent_span_id: Some(span_id),
      tracestate: String::new(),
      name: "work".to_string(),
      kind: 3,
      start_unix_nano: 1,
      end_unix_nano: 2,
      attributes: Vec::new(),
      dropped_attributes: 0,
      events: Vec::new(),
      dropped_events: 0,
      links: vec![LinkOut {
        trace_id,
        span_id,
        tracestate: String::new(),
        attributes: Vec::new(),
        dropped_attributes: 0,
      }],
      dropped_links: 0,
      status_code: 2,
      status_message: String::new(),
      scope_name: "yuzuko".to_string(),
      scope_version: String::new(),
    };
    let log = LogOut {
      time_unix_nano: 1,
      severity_number: 9,
      severity_text: String::new(),
      body: "line".to_string(),
      attributes: Vec::new(),
      dropped_attributes: 0,
      trace_id: Some(trace_id),
      span_id: Some(span_id),
      scope_name: "yuzuko".to_string(),
      scope_version: String::new(),
    };
    let metric = MetricOut {
      name: "requests".to_string(),
      description: String::new(),
      unit: String::new(),
      kind: MetricKind::Counter,
      scope_name: "yuzuko".to_string(),
      scope_version: String::new(),
      points: Vec::new(),
    };
    (
      json_traces(&[], &[span]),
      json_logs(&[], &[log]),
      json_metrics(&[], &[metric]),
    )
  }
}

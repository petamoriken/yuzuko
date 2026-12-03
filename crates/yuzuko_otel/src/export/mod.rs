//! Console text and OTLP dispatch. The pipeline lock is not held here.

pub(crate) mod http;
pub(crate) mod proto;

use std::sync::Mutex;

use crate::config::{ExporterKind, Protocol, SignalExport};
use crate::export::proto::{
  LogOut, MetricKind, MetricOut, SpanOut, encode_logs, encode_metrics,
  encode_traces, json_logs, json_metrics, json_traces,
};
use crate::model::{KeyValue, format_number};

static OUTPUT: Mutex<()> = Mutex::new(());

pub fn write_console(text: String) {
  let _guard = OUTPUT.lock().unwrap_or_else(|error| error.into_inner());
  eprint!("{text}");
}

pub fn report_failure(error: String) {
  let _guard = OUTPUT.lock().unwrap_or_else(|error| error.into_inner());
  eprintln!("OpenTelemetry export failed: {error}");
}

pub fn format_span(span: &SpanOut) -> String {
  let kind = match span.kind {
    2 => "SERVER",
    3 => "CLIENT",
    4 => "PRODUCER",
    5 => "CONSUMER",
    _ => "INTERNAL",
  };
  let millis = span.end_unix_nano.saturating_sub(span.start_unix_nano) as f64
    / 1_000_000.0;
  let mut text = format!(
    "SPAN {} [{}/{}] {kind} {millis:.3}ms\n",
    span.name,
    crate::id::hex(&span.trace_id),
    crate::id::hex(&span.span_id),
  );
  if let Some(parent) = span.parent_span_id {
    text.push_str(&format!("  parent: {}\n", crate::id::hex(&parent)));
  }
  text.push_str(&scope_line(&span.scope_name, &span.scope_version));
  for item in &span.attributes {
    text.push_str(&format!("  {}: {}\n", item.key, item.value.display()));
  }
  text
}

pub fn format_log(log: &LogOut) -> String {
  let mut text = format!(
    "LOG [{}] {} {}\n",
    log.severity_text,
    crate::id::rfc3339_nanos(log.time_unix_nano),
    log.body
  );
  text.push_str(&scope_line(&log.scope_name, &log.scope_version));
  for item in &log.attributes {
    text.push_str(&format!("  {}: {}\n", item.key, item.value.display()));
  }
  if let (Some(trace), Some(span)) = (log.trace_id, log.span_id) {
    text.push_str(&format!(
      "  trace: {}/{}\n",
      crate::id::hex(&trace),
      crate::id::hex(&span)
    ));
  }
  text
}

pub fn format_metrics(metrics: &[MetricOut]) -> String {
  let mut text = String::new();
  for metric in metrics {
    let kind = match metric.kind {
      MetricKind::Counter => "counter",
      MetricKind::UpDown => "up_down_counter",
      MetricKind::Gauge => "gauge",
      MetricKind::Histogram => "histogram",
    };
    for point in &metric.points {
      text.push_str(&format!("METRIC {} {kind}\n", metric.name));
      if metric.kind == MetricKind::Histogram {
        text.push_str(&format!(
          "  count: {}\n  sum: {}\n",
          point.count,
          format_number(point.sum)
        ));
      } else {
        text.push_str(&format!("  value: {}\n", format_number(point.value)));
      }
      for item in &point.attributes {
        text.push_str(&format!("  {}: {}\n", item.key, item.value.display()));
      }
      text.push_str(&scope_line(&metric.scope_name, &metric.scope_version));
    }
  }
  text
}

fn scope_line(name: &str, version: &str) -> String {
  if version.is_empty() {
    format!("  scope: {name}\n")
  } else {
    format!("  scope: {name}@{version}\n")
  }
}

pub fn send_traces(
  signal: &SignalExport,
  resource: &[KeyValue],
  spans: &[SpanOut],
) {
  if spans.is_empty() {
    return;
  }
  match signal.kind {
    ExporterKind::Console => {
      for span in spans {
        write_console(format_span(span));
      }
    }
    ExporterKind::Otlp => {
      post(signal, "/unused", resource, SignalBody::Traces(spans))
    }
    ExporterKind::None => {}
  }
}

pub fn send_logs(
  signal: &SignalExport,
  resource: &[KeyValue],
  logs: &[LogOut],
) {
  if logs.is_empty() {
    return;
  }
  match signal.kind {
    ExporterKind::Console => {
      for log in logs {
        write_console(format_log(log));
      }
    }
    ExporterKind::Otlp => {
      post(signal, "/unused", resource, SignalBody::Logs(logs))
    }
    ExporterKind::None => {}
  }
}

pub fn send_metrics(
  signal: &SignalExport,
  resource: &[KeyValue],
  metrics: &[MetricOut],
) {
  if metrics.is_empty() || signal.kind == ExporterKind::None {
    return;
  }
  if signal.kind == ExporterKind::Console {
    write_console(format_metrics(metrics));
    return;
  }
  post(signal, "/unused", resource, SignalBody::Metrics(metrics));
}

enum SignalBody<'a> {
  Traces(&'a [SpanOut]),
  Logs(&'a [LogOut]),
  Metrics(&'a [MetricOut]),
}

fn post(
  signal: &SignalExport,
  _path: &str,
  resource: &[KeyValue],
  body: SignalBody<'_>,
) {
  let (content_type, bytes) = match signal.protocol {
    Protocol::Json => {
      let value = match body {
        SignalBody::Traces(spans) => json_traces(resource, spans),
        SignalBody::Logs(logs) => json_logs(resource, logs),
        SignalBody::Metrics(metrics) => json_metrics(resource, metrics),
      };
      match serde_json::to_vec(&value) {
        Ok(bytes) => ("application/json", bytes),
        Err(error) => {
          report_failure(error.to_string());
          return;
        }
      }
    }
    Protocol::Protobuf => {
      let bytes = match body {
        SignalBody::Traces(spans) => encode_traces(resource, spans),
        SignalBody::Logs(logs) => encode_logs(resource, logs),
        SignalBody::Metrics(metrics) => encode_metrics(resource, metrics),
      };
      ("application/x-protobuf", bytes)
    }
  };
  if let Err(error) = crate::export::http::post(
    &signal.endpoint,
    content_type,
    &signal.headers,
    &bytes,
    signal.timeout,
  ) {
    report_failure(error);
  }
}

//! Permission audit. The mode is read once, on the first check.
//!
//! `otel` emits a log through the telemetry hook. Any other non-empty value
//! is a JSONL path. The check itself does not fail when the file cannot be
//! written.

use std::cell::Cell;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::telemetry::{self, LogField, LogSeverity, LogSource, LogValue};

enum Mode {
  Off,
  Otel,
  File(PathBuf),
}

struct Config {
  mode: Mode,
  trace: bool,
}

thread_local! {
  static RECORDING: Cell<bool> = const { Cell::new(false) };
}

struct RecordingGuard;

impl Drop for RecordingGuard {
  fn drop(&mut self) {
    RECORDING.with(|flag| flag.set(false));
  }
}

pub(crate) fn record(permission: &str, value: &str, granted: bool) {
  let config = config();
  if matches!(config.mode, Mode::Off) {
    return;
  }
  if RECORDING.with(|flag| flag.replace(true)) {
    return;
  }
  let _guard = RecordingGuard;
  let want_scope = config.trace || matches!(config.mode, Mode::Otel);
  let (stack, context) = if want_scope {
    telemetry::with_scope(|scope| {
      let stack = if config.trace {
        Some(capture_stack(scope))
      } else {
        None
      };
      (stack, telemetry::read_context(scope))
    })
    .unwrap_or((None, None))
  } else {
    (None, None)
  };
  // An empty capture is the same as no capture: omit the stack key.
  let stack = stack.filter(|frames| !frames.is_empty());
  match &config.mode {
    Mode::Off => {}
    Mode::File(path) => write_jsonl(path, permission, value, stack.as_deref()),
    Mode::Otel => emit(permission, value, granted, stack.as_deref(), context),
  }
}

fn config() -> &'static Config {
  static CONFIG: OnceLock<Config> = OnceLock::new();
  CONFIG.get_or_init(|| {
    let mode = match std::env::var("YUZUKO_AUDIT_PERMISSIONS") {
      Ok(value) if value.is_empty() => Mode::Off,
      Ok(value) if value == "otel" => Mode::Otel,
      Ok(value) => Mode::File(PathBuf::from(value)),
      Err(_) => Mode::Off,
    };
    let trace =
      std::env::var("YUZUKO_TRACE_PERMISSIONS").ok().as_deref() == Some("1");
    Config { mode, trace }
  })
}

fn emit(
  permission: &str,
  value: &str,
  granted: bool,
  stack: Option<&[String]>,
  context: Option<telemetry::TraceLink>,
) {
  let verb = if granted { "allow" } else { "deny" };
  let body = if value.is_empty() {
    format!("{verb} {permission}")
  } else {
    format!("{verb} {permission} {value}")
  };
  let mut fields = vec![LogField {
    key: "yuzuko.permission.type",
    value: LogValue::Text(permission.to_string()),
  }];
  if !value.is_empty() {
    fields.push(LogField {
      key: "yuzuko.permission.value",
      value: LogValue::Text(value.to_string()),
    });
  }
  if let Some(frames) = stack {
    fields.push(LogField {
      key: "yuzuko.permission.stack",
      value: LogValue::Texts(frames.to_vec()),
    });
  }
  telemetry::emit_log(
    LogSeverity::Info,
    &body,
    context.as_ref(),
    &fields,
    LogSource::Runtime,
  );
}

fn capture_stack(scope: &mut v8::PinScope) -> Vec<String> {
  let Some(trace) = v8::StackTrace::current_stack_trace(scope, 16) else {
    return Vec::new();
  };
  let mut frames = Vec::new();
  for index in 0..trace.get_frame_count() {
    let Some(frame) = trace.get_frame(scope, index) else {
      continue;
    };
    let name = frame
      .get_function_name(scope)
      .map(|text| text.to_rust_string_lossy(scope))
      .filter(|text| !text.is_empty())
      .unwrap_or_else(|| "<anonymous>".to_string());
    let script = frame
      .get_script_name(scope)
      .map(|text| text.to_rust_string_lossy(scope))
      .filter(|text| !text.is_empty())
      .unwrap_or_else(|| "<anonymous>".to_string());
    frames.push(format!(
      "at {name} ({script}:{}:{})",
      frame.get_line_number(),
      frame.get_column()
    ));
  }
  frames
}

fn write_jsonl(
  path: &Path,
  permission: &str,
  value: &str,
  stack: Option<&[String]>,
) {
  let line =
    json_line(permission, value, stack, &rfc3339_millis(SystemTime::now()));
  static IO: Mutex<()> = Mutex::new(());
  let _guard = IO.lock().unwrap_or_else(|error| error.into_inner());
  let result = OpenOptions::new()
    .create(true)
    .append(true)
    .open(path)
    .and_then(|mut file| {
      file.write_all(line.as_bytes())?;
      file.write_all(b"\n")?;
      Ok(())
    });
  if let Err(error) = result {
    eprintln!("Permission audit failed: {error}");
  }
}

fn json_line(
  permission: &str,
  value: &str,
  stack: Option<&[String]>,
  datetime: &str,
) -> String {
  let mut out = String::new();
  out.push_str("{\"v\":1,\"datetime\":");
  push_string(&mut out, datetime);
  out.push_str(",\"permission\":");
  push_string(&mut out, permission);
  out.push_str(",\"value\":");
  if value.is_empty() {
    out.push_str("null");
  } else {
    push_string(&mut out, value);
  }
  if let Some(frames) = stack {
    out.push_str(",\"stack\":[");
    for (index, frame) in frames.iter().enumerate() {
      if index > 0 {
        out.push(',');
      }
      push_string(&mut out, frame);
    }
    out.push(']');
  }
  out.push('}');
  out
}

fn push_string(out: &mut String, text: &str) {
  out.push('"');
  for char in text.chars() {
    match char {
      '"' => out.push_str("\\\""),
      '\\' => out.push_str("\\\\"),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      '\u{2028}' => out.push_str("\\u2028"),
      '\u{2029}' => out.push_str("\\u2029"),
      char if char.is_control() => {
        out.push_str(&format!("\\u{:04x}", u32::from(char)));
      }
      char => out.push(char),
    }
  }
  out.push('"');
}

fn rfc3339_millis(time: SystemTime) -> String {
  let millis = time
    .duration_since(UNIX_EPOCH)
    .map(|duration| duration.as_millis())
    .unwrap_or(0);
  let secs = (millis / 1000) as i64;
  let ms = (millis % 1000) as u32;
  let days = secs.div_euclid(86_400);
  let tod = secs.rem_euclid(86_400) as u32;
  let (year, month, day) = civil_from_days(days);
  let hour = tod / 3600;
  let minute = (tod % 3600) / 60;
  let second = tod % 60;
  format!(
    "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{ms:03}Z"
  )
}

/// Howard Hinnant's `civil_from_days`. `days` is the Unix day count.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
  let z = days + 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = (z - era * 146_097) as u64;
  let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
  let year = yoe as i64 + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let day = doy - (153 * mp + 2) / 5 + 1;
  let month = if mp < 10 { mp + 3 } else { mp - 9 };
  let year = if month <= 2 { year + 1 } else { year };
  (year as i32, month as u32, day as u32)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn json_line_escapes_and_omits_an_empty_stack() {
    let line = json_line("read", "a\"b\\c\n", None, "1970-01-01T00:00:00.000Z");
    assert_eq!(
      line,
      "{\"v\":1,\"datetime\":\"1970-01-01T00:00:00.000Z\",\"permission\":\"read\",\"value\":\"a\\\"b\\\\c\\n\"}"
    );
    let empty = json_line("env", "", Some(&[]), "1970-01-01T00:00:00.000Z");
    assert!(empty.contains("\"value\":null"));
    assert!(empty.contains("\"stack\":[]"));
  }

  #[test]
  fn unix_epoch_is_1970() {
    assert_eq!(rfc3339_millis(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
  }
}

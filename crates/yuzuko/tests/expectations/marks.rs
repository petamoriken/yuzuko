//! `ignore` and `flaky` annotations that the WPT and WebGPU runners read, and
//! the JSON layout they write.

use serde_json::Value;

use super::expectations::*;
// Each suite orders its own annotation keys.
use super::object_keys;

pub(crate) fn parse_mark(
  key: &str,
  label: &str,
  value: Option<&Value>,
) -> Note {
  match value {
    None => Note::No,
    Some(Value::String(text)) => Note::All {
      reason: nonempty_reason(key, label, text),
    },
    Some(Value::Object(conditions)) => parse_conditions(key, label, conditions),
    Some(_) => {
      panic!("{key}: {label} must be a reason string or a condition object")
    }
  }
}

pub(crate) fn parse_conditions(
  key: &str,
  label: &str,
  value: &serde_json::Map<String, Value>,
) -> Note {
  let mut reason = None;
  let mut operating_systems = None;
  for (name, entry) in value {
    match name.as_str() {
      "reason" => reason = Some(parse_reason_value(key, label, entry)),
      "os" => operating_systems = Some(parse_os_list(key, label, entry)),
      _ => panic!("{key}: {label} field must be reason or os"),
    }
  }
  let Some(reason) = reason else {
    panic!("{key}: {label} needs a reason");
  };
  let Some(platforms) = operating_systems else {
    panic!("{key}: {label} needs os");
  };
  let mut slots: [Option<String>; 3] = [None, None, None];
  for platform in platforms {
    fill(&mut slots, platform, reason.clone(), key, label);
  }
  compact(&slots)
}

fn parse_reason_value(key: &str, label: &str, entry: &Value) -> String {
  let Value::String(text) = entry else {
    panic!("{key}: {label} reason must be a string");
  };
  nonempty_reason(key, label, text)
}

fn parse_os_list(key: &str, label: &str, entry: &Value) -> Vec<Platform> {
  let Value::Array(items) = entry else {
    panic!("{key}: {label} os must be an array");
  };
  if items.is_empty() {
    panic!("{key}: {label} os must not be empty");
  }
  let mut seen = [false; 3];
  let mut platforms = Vec::new();
  for item in items {
    let platform = match item.as_str() {
      Some("linux") => Platform::Linux,
      Some("macos") => Platform::Macos,
      Some("windows") => Platform::Windows,
      _ => panic!("{key}: os must be \"linux\", \"macos\", or \"windows\""),
    };
    let index = platform_index(platform);
    if seen[index] {
      panic!("{key}: {label} names {} twice", platform.as_str());
    }
    seen[index] = true;
    platforms.push(platform);
  }
  platforms
}

fn nonempty_reason(key: &str, label: &str, text: &str) -> String {
  let text = text.trim();
  if text.is_empty() {
    panic!("{key}: {label} must not be empty");
  }
  text.to_string()
}

/// `serde_json::Map` sorts keys. A condition object is written `reason`,
/// then `os`. Every other object keeps sorted keys, which is what
/// `to_string_pretty` emits.
pub(crate) fn pretty_json(value: &Value) -> String {
  let mut out = String::new();
  write_json(&mut out, value, 0);
  out
}

pub(crate) fn write_json(out: &mut String, value: &Value, indent: usize) {
  match value {
    Value::Null => out.push_str("null"),
    Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
    Value::Number(number) => out.push_str(&number.to_string()),
    Value::String(text) => {
      out.push_str(&serde_json::to_string(text).expect("string"));
    }
    Value::Array(items) if items.is_empty() => out.push_str("[]"),
    Value::Array(items) => {
      out.push_str("[\n");
      for (index, item) in items.iter().enumerate() {
        if index > 0 {
          out.push_str(",\n");
        }
        push_indent(out, indent + 1);
        write_json(out, item, indent + 1);
      }
      out.push('\n');
      push_indent(out, indent);
      out.push(']');
    }
    Value::Object(map) if map.is_empty() => out.push_str("{}"),
    Value::Object(map) => {
      let keys = object_keys(map);
      out.push_str("{\n");
      for (index, key) in keys.iter().enumerate() {
        if index > 0 {
          out.push_str(",\n");
        }
        push_indent(out, indent + 1);
        out.push_str(&serde_json::to_string(key).expect("key"));
        out.push_str(": ");
        write_json(out, &map[key], indent + 1);
      }
      out.push('\n');
      push_indent(out, indent);
      out.push('}');
    }
  }
}

fn push_indent(out: &mut String, level: usize) {
  for _ in 0..level {
    out.push_str("  ");
  }
}

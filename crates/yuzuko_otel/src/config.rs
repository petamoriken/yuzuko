//! OpenTelemetry environment. Disabled short-circuits before other variables.

use std::time::Duration;

use url::Url;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExporterKind {
  None,
  Console,
  Otlp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
  Protobuf,
  Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleMode {
  Capture,
  Replace,
  Ignore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampler {
  AlwaysOn,
  AlwaysOff,
  Ratio,
  ParentAlwaysOn,
  ParentAlwaysOff,
  ParentRatio,
}

#[derive(Clone, Debug)]
pub struct SignalExport {
  pub kind: ExporterKind,
  pub protocol: Protocol,
  pub endpoint: String,
  pub headers: Vec<(String, String)>,
  pub timeout: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Propagators {
  pub tracecontext: bool,
  pub baggage: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
  pub enabled: bool,
  pub console_mode: ConsoleMode,
  pub propagators: Propagators,
  pub resource: Vec<(String, String)>,
  pub traces: SignalExport,
  pub metrics: SignalExport,
  pub logs: SignalExport,
  pub sampler: Sampler,
  pub ratio: f64,
  pub metric_interval: Duration,
  pub bsp_delay: Duration,
  pub bsp_queue: usize,
  pub bsp_batch: usize,
  pub blrp_delay: Duration,
  pub blrp_queue: usize,
  pub blrp_batch: usize,
  pub span_attribute_limit: usize,
  pub span_event_limit: usize,
  pub span_link_limit: usize,
  pub event_attribute_limit: usize,
  pub link_attribute_limit: usize,
  pub log_attribute_limit: usize,
  pub metric_attribute_limit: usize,
  pub attribute_value_length: Option<usize>,
}

pub fn from_env() -> Result<Config, String> {
  parse(&|name| match std::env::var(name) {
    Ok(value) => Ok(Some(value)),
    Err(std::env::VarError::NotPresent) => Ok(None),
    Err(std::env::VarError::NotUnicode(_)) => {
      Err(format!("{name} is not Unicode."))
    }
  })
}

pub fn parse(
  get: &dyn Fn(&str) -> Result<Option<String>, String>,
) -> Result<Config, String> {
  let flag = get("OTEL_YUZUKO")?;
  if !flag_enabled(flag.as_deref())? {
    return Ok(disabled());
  }
  let console_mode = console_mode(get("OTEL_YUZUKO_CONSOLE")?)?;
  let resource_text = get("OTEL_RESOURCE_ATTRIBUTES")?;
  let mut resource = match resource_text.as_deref() {
    Some(text) if !text.is_empty() => pairs("OTEL_RESOURCE_ATTRIBUTES", text)?,
    _ => Vec::new(),
  };
  let service_name = match get("OTEL_SERVICE_NAME")? {
    Some(name) if !name.is_empty() => name,
    _ => resource
      .iter()
      .rev()
      .find(|(key, _)| key == "service.name")
      .map(|(_, value)| value.clone())
      .unwrap_or_else(|| "unknown_service".to_string()),
  };
  resource.retain(|(key, _)| !sdk_key(key));
  if let Some(slot) = resource.iter_mut().find(|(key, _)| key == "service.name")
  {
    slot.1 = service_name.clone();
  } else {
    resource.insert(0, ("service.name".to_string(), service_name.clone()));
  }
  for (key, value) in [
    ("telemetry.sdk.name", "yuzuko"),
    ("telemetry.sdk.language", "rust"),
    ("telemetry.sdk.version", VERSION),
    ("process.runtime.name", "yuzuko"),
    ("process.runtime.version", VERSION),
  ] {
    resource.push((key.to_string(), value.to_string()));
  }

  let protocol = protocol_value(
    "OTEL_EXPORTER_OTLP_PROTOCOL",
    get("OTEL_EXPORTER_OTLP_PROTOCOL")?,
  )?;
  let endpoint = endpoint_value(
    "OTEL_EXPORTER_OTLP_ENDPOINT",
    get("OTEL_EXPORTER_OTLP_ENDPOINT")?,
    "http://localhost:4318",
  )?;
  let headers = header_value(
    "OTEL_EXPORTER_OTLP_HEADERS",
    get("OTEL_EXPORTER_OTLP_HEADERS")?,
  )?;
  let timeout = positive_millis(
    "OTEL_EXPORTER_OTLP_TIMEOUT",
    get("OTEL_EXPORTER_OTLP_TIMEOUT")?,
    10_000,
  )?;
  let base = SignalBase {
    protocol,
    endpoint: &endpoint,
    headers: &headers,
    timeout,
  };
  let traces = signal(
    get,
    SignalNames {
      exporter: "OTEL_TRACES_EXPORTER",
      protocol: "OTEL_EXPORTER_OTLP_TRACES_PROTOCOL",
      endpoint: "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
      headers: "OTEL_EXPORTER_OTLP_TRACES_HEADERS",
      suffix: "/v1/traces",
    },
    &base,
  )?;
  let metrics = signal(
    get,
    SignalNames {
      exporter: "OTEL_METRICS_EXPORTER",
      protocol: "OTEL_EXPORTER_OTLP_METRICS_PROTOCOL",
      endpoint: "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT",
      headers: "OTEL_EXPORTER_OTLP_METRICS_HEADERS",
      suffix: "/v1/metrics",
    },
    &base,
  )?;
  let logs = signal(
    get,
    SignalNames {
      exporter: "OTEL_LOGS_EXPORTER",
      protocol: "OTEL_EXPORTER_OTLP_LOGS_PROTOCOL",
      endpoint: "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT",
      headers: "OTEL_EXPORTER_OTLP_LOGS_HEADERS",
      suffix: "/v1/logs",
    },
    &base,
  )?;
  let sampler = sampler_value(get("OTEL_TRACES_SAMPLER")?)?;
  let ratio = if matches!(sampler, Sampler::Ratio | Sampler::ParentRatio) {
    ratio_value(get("OTEL_TRACES_SAMPLER_ARG")?)?
  } else {
    1.0
  };
  let span_attribute_limit = count_limit(
    "OTEL_SPAN_ATTRIBUTE_COUNT_LIMIT",
    get("OTEL_SPAN_ATTRIBUTE_COUNT_LIMIT")?,
    count_limit(
      "OTEL_ATTRIBUTE_COUNT_LIMIT",
      get("OTEL_ATTRIBUTE_COUNT_LIMIT")?,
      128,
    )?,
  )?;
  let attribute_count = count_limit(
    "OTEL_ATTRIBUTE_COUNT_LIMIT",
    get("OTEL_ATTRIBUTE_COUNT_LIMIT")?,
    128,
  )?;
  let propagators = propagators(get("OTEL_PROPAGATORS")?)?;
  Ok(Config {
    enabled: true,
    console_mode,
    propagators,
    resource,
    traces,
    metrics,
    logs,
    sampler,
    ratio,
    metric_interval: positive_millis(
      "OTEL_METRIC_EXPORT_INTERVAL",
      get("OTEL_METRIC_EXPORT_INTERVAL")?,
      60_000,
    )?,
    bsp_delay: positive_millis(
      "OTEL_BSP_SCHEDULE_DELAY",
      get("OTEL_BSP_SCHEDULE_DELAY")?,
      5_000,
    )?,
    bsp_queue: count_at_least(
      "OTEL_BSP_MAX_QUEUE_SIZE",
      get("OTEL_BSP_MAX_QUEUE_SIZE")?,
      2048,
      1,
    )?,
    bsp_batch: count_at_least(
      "OTEL_BSP_MAX_EXPORT_BATCH_SIZE",
      get("OTEL_BSP_MAX_EXPORT_BATCH_SIZE")?,
      512,
      1,
    )?,
    blrp_delay: positive_millis(
      "OTEL_BLRP_SCHEDULE_DELAY",
      get("OTEL_BLRP_SCHEDULE_DELAY")?,
      1_000,
    )?,
    blrp_queue: count_at_least(
      "OTEL_BLRP_MAX_QUEUE_SIZE",
      get("OTEL_BLRP_MAX_QUEUE_SIZE")?,
      2048,
      1,
    )?,
    blrp_batch: count_at_least(
      "OTEL_BLRP_MAX_EXPORT_BATCH_SIZE",
      get("OTEL_BLRP_MAX_EXPORT_BATCH_SIZE")?,
      512,
      1,
    )?,
    span_attribute_limit,
    span_event_limit: count_limit(
      "OTEL_SPAN_EVENT_COUNT_LIMIT",
      get("OTEL_SPAN_EVENT_COUNT_LIMIT")?,
      128,
    )?,
    span_link_limit: count_limit(
      "OTEL_SPAN_LINK_COUNT_LIMIT",
      get("OTEL_SPAN_LINK_COUNT_LIMIT")?,
      128,
    )?,
    event_attribute_limit: count_limit(
      "OTEL_EVENT_ATTRIBUTE_COUNT_LIMIT",
      get("OTEL_EVENT_ATTRIBUTE_COUNT_LIMIT")?,
      span_attribute_limit,
    )?,
    link_attribute_limit: count_limit(
      "OTEL_LINK_ATTRIBUTE_COUNT_LIMIT",
      get("OTEL_LINK_ATTRIBUTE_COUNT_LIMIT")?,
      span_attribute_limit,
    )?,
    log_attribute_limit: attribute_count,
    metric_attribute_limit: attribute_count,
    attribute_value_length: match get("OTEL_ATTRIBUTE_VALUE_LENGTH_LIMIT")? {
      Some(value) if !value.is_empty() => {
        Some(count_text("OTEL_ATTRIBUTE_VALUE_LENGTH_LIMIT", &value)?)
      }
      _ => None,
    },
  })
}

fn disabled() -> Config {
  let signal = SignalExport {
    kind: ExporterKind::None,
    protocol: Protocol::Protobuf,
    endpoint: String::new(),
    headers: Vec::new(),
    timeout: Duration::from_millis(10_000),
  };
  Config {
    enabled: false,
    console_mode: ConsoleMode::Capture,
    propagators: Propagators {
      tracecontext: true,
      baggage: true,
    },
    resource: Vec::new(),
    traces: signal.clone(),
    metrics: signal.clone(),
    logs: signal,
    sampler: Sampler::ParentAlwaysOn,
    ratio: 1.0,
    metric_interval: Duration::from_millis(60_000),
    bsp_delay: Duration::from_millis(5_000),
    bsp_queue: 2048,
    bsp_batch: 512,
    blrp_delay: Duration::from_millis(1_000),
    blrp_queue: 2048,
    blrp_batch: 512,
    span_attribute_limit: 128,
    span_event_limit: 128,
    span_link_limit: 128,
    event_attribute_limit: 128,
    link_attribute_limit: 128,
    log_attribute_limit: 128,
    metric_attribute_limit: 128,
    attribute_value_length: None,
  }
}

fn sdk_key(key: &str) -> bool {
  matches!(
    key,
    "telemetry.sdk.name"
      | "telemetry.sdk.language"
      | "telemetry.sdk.version"
      | "process.runtime.name"
      | "process.runtime.version"
  )
}

fn flag_enabled(value: Option<&str>) -> Result<bool, String> {
  let Some(value) = value.map(str::trim).filter(|value| !value.is_empty())
  else {
    return Ok(false);
  };
  if eq_any(value, &["true", "1", "yes"]) {
    Ok(true)
  } else if eq_any(value, &["false", "0"]) {
    Ok(false)
  } else {
    Err(
      "OTEL_YUZUKO must be unset, empty, true, false, 1, 0, or yes."
        .to_string(),
    )
  }
}

fn propagators_error() -> String {
  "OTEL_PROPAGATORS must be unset, empty, none, or a comma-separated list of tracecontext and baggage.".to_string()
}

fn propagators(value: Option<String>) -> Result<Propagators, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(Propagators {
      tracecontext: true,
      baggage: true,
    });
  };
  let mut tracecontext = false;
  let mut baggage = false;
  let mut saw_none = false;
  let mut count = 0;
  for item in value.split(',') {
    let item = item.trim();
    if item.is_empty() {
      continue;
    }
    count += 1;
    match item {
      "none" => saw_none = true,
      "tracecontext" => tracecontext = true,
      "baggage" => baggage = true,
      _ => return Err(propagators_error()),
    }
  }
  if count == 0 {
    return Ok(Propagators {
      tracecontext: true,
      baggage: true,
    });
  }
  if saw_none && count != 1 {
    return Err(propagators_error());
  }
  if saw_none {
    return Ok(Propagators {
      tracecontext: false,
      baggage: false,
    });
  }
  Ok(Propagators {
    tracecontext,
    baggage,
  })
}

fn console_mode(value: Option<String>) -> Result<ConsoleMode, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(ConsoleMode::Capture);
  };
  if value.eq_ignore_ascii_case("capture") {
    Ok(ConsoleMode::Capture)
  } else if value.eq_ignore_ascii_case("replace") {
    Ok(ConsoleMode::Replace)
  } else if value.eq_ignore_ascii_case("ignore") {
    Ok(ConsoleMode::Ignore)
  } else {
    Err("OTEL_YUZUKO_CONSOLE must be capture, replace, or ignore.".to_string())
  }
}

struct SignalNames<'a> {
  exporter: &'a str,
  protocol: &'a str,
  endpoint: &'a str,
  headers: &'a str,
  suffix: &'a str,
}

struct SignalBase<'a> {
  protocol: Option<ProtocolChoice>,
  endpoint: &'a str,
  headers: &'a [(String, String)],
  timeout: Duration,
}

fn signal(
  get: &dyn Fn(&str) -> Result<Option<String>, String>,
  names: SignalNames<'_>,
  base: &SignalBase<'_>,
) -> Result<SignalExport, String> {
  let kind = exporter_kind(names.exporter, get(names.exporter)?)?;
  if kind == ExporterKind::None {
    return Ok(SignalExport {
      kind,
      protocol: Protocol::Protobuf,
      endpoint: String::new(),
      headers: Vec::new(),
      timeout: base.timeout,
    });
  }
  let choice =
    protocol_value(names.protocol, get(names.protocol)?)?.or(base.protocol);
  let mut kind = kind;
  let protocol = match choice {
    Some(ProtocolChoice::Console) if kind == ExporterKind::Otlp => {
      kind = ExporterKind::Console;
      Protocol::Protobuf
    }
    Some(ProtocolChoice::Json) => Protocol::Json,
    _ => Protocol::Protobuf,
  };
  let own = get(names.endpoint)?;
  let endpoint = if kind == ExporterKind::Console {
    String::new()
  } else {
    join_endpoint(names.endpoint, base.endpoint, names.suffix, own.as_deref())?
  };
  let mut merged = base.headers.to_vec();
  if let Some(text) = get(names.headers)?
    && !text.is_empty()
  {
    for (key, value) in pairs(names.headers, &text)? {
      if let Some(slot) = merged
        .iter_mut()
        .find(|(existing, _)| existing.eq_ignore_ascii_case(&key))
      {
        *slot = (key, value);
      } else {
        merged.push((key, value));
      }
    }
  }
  Ok(SignalExport {
    kind,
    protocol,
    endpoint,
    headers: merged,
    timeout: base.timeout,
  })
}

#[derive(Clone, Copy)]
enum ProtocolChoice {
  Protobuf,
  Json,
  Console,
}

fn protocol_value(
  name: &str,
  value: Option<String>,
) -> Result<Option<ProtocolChoice>, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(None);
  };
  if value.eq_ignore_ascii_case("http/protobuf") {
    Ok(Some(ProtocolChoice::Protobuf))
  } else if value.eq_ignore_ascii_case("http/json") {
    Ok(Some(ProtocolChoice::Json))
  } else if value.eq_ignore_ascii_case("console") {
    Ok(Some(ProtocolChoice::Console))
  } else {
    let _ = name;
    Err("The OpenTelemetry protocol is not supported.".to_string())
  }
}

fn exporter_kind(
  name: &str,
  value: Option<String>,
) -> Result<ExporterKind, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(ExporterKind::Otlp);
  };
  if value.eq_ignore_ascii_case("otlp") {
    Ok(ExporterKind::Otlp)
  } else if value.eq_ignore_ascii_case("console") {
    Ok(ExporterKind::Console)
  } else if value.eq_ignore_ascii_case("none") {
    Ok(ExporterKind::None)
  } else {
    Err(format!("{name} must be otlp, console, or none."))
  }
}

fn endpoint_value(
  name: &str,
  value: Option<String>,
  default_value: &str,
) -> Result<String, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(default_value.to_string());
  };
  check_http(name, &value)?;
  Ok(value)
}

pub fn join_endpoint(
  name: &str,
  base: &str,
  suffix: &str,
  per_signal: Option<&str>,
) -> Result<String, String> {
  if let Some(full) = per_signal.filter(|value| !value.is_empty()) {
    check_http(name, full)?;
    return Ok(full.to_string());
  }
  check_http(name, base)?;
  Ok(format!("{}{suffix}", base.trim_end_matches('/')))
}

fn check_http(name: &str, value: &str) -> Result<(), String> {
  let Ok(url) = Url::parse(value) else {
    return Err(format!("{name} must be an http or https URL."));
  };
  if url.scheme() == "http" || url.scheme() == "https" {
    Ok(())
  } else {
    Err(format!("{name} must be an http or https URL."))
  }
}

fn header_value(
  name: &str,
  value: Option<String>,
) -> Result<Vec<(String, String)>, String> {
  match value.as_deref() {
    Some(text) if !text.is_empty() => pairs(name, text),
    _ => Ok(Vec::new()),
  }
}

fn pairs(name: &str, text: &str) -> Result<Vec<(String, String)>, String> {
  let mut out: Vec<(String, String)> = Vec::new();
  for item in split_escaped(text) {
    let item = item.trim();
    if item.is_empty() {
      continue;
    }
    let Some((key, value)) = split_pair(item) else {
      return Err(format!("{name} must be a list of key=value."));
    };
    let key = key.trim().to_string();
    if key.is_empty() {
      return Err(format!("{name} has an empty key."));
    }
    let value = value.trim().to_string();
    if let Some(slot) = out
      .iter_mut()
      .find(|(existing, _)| existing.eq_ignore_ascii_case(&key))
    {
      *slot = (key, value);
    } else {
      out.push((key, value));
    }
  }
  Ok(out)
}

fn split_escaped(input: &str) -> Vec<String> {
  let mut items = Vec::new();
  let mut current = String::new();
  let mut chars = input.chars();
  while let Some(ch) = chars.next() {
    if ch == '\\' {
      current.push('\\');
      if let Some(next) = chars.next() {
        current.push(next);
      }
    } else if ch == ',' {
      items.push(std::mem::take(&mut current));
    } else {
      current.push(ch);
    }
  }
  items.push(current);
  items
}

fn split_pair(item: &str) -> Option<(String, String)> {
  let mut key = String::new();
  let mut chars = item.chars();
  while let Some(ch) = chars.next() {
    if ch == '\\' {
      match chars.next() {
        Some(next) => key.push(next),
        None => key.push('\\'),
      }
    } else if ch == '=' {
      let mut value = String::new();
      while let Some(ch) = chars.next() {
        if ch == '\\' {
          match chars.next() {
            Some(next) => value.push(next),
            None => value.push('\\'),
          }
        } else {
          value.push(ch);
        }
      }
      return Some((key, value));
    } else {
      key.push(ch);
    }
  }
  None
}

fn sampler_value(value: Option<String>) -> Result<Sampler, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(Sampler::ParentAlwaysOn);
  };
  if value.eq_ignore_ascii_case("always_on") {
    Ok(Sampler::AlwaysOn)
  } else if value.eq_ignore_ascii_case("always_off") {
    Ok(Sampler::AlwaysOff)
  } else if value.eq_ignore_ascii_case("traceidratio") {
    Ok(Sampler::Ratio)
  } else if value.eq_ignore_ascii_case("parentbased_always_on") {
    Ok(Sampler::ParentAlwaysOn)
  } else if value.eq_ignore_ascii_case("parentbased_always_off") {
    Ok(Sampler::ParentAlwaysOff)
  } else if value.eq_ignore_ascii_case("parentbased_traceidratio") {
    Ok(Sampler::ParentRatio)
  } else {
    Err(
      "OTEL_TRACES_SAMPLER must be always_on, always_off, traceidratio, \
       parentbased_always_on, parentbased_always_off, or \
       parentbased_traceidratio."
        .to_string(),
    )
  }
}

fn ratio_value(value: Option<String>) -> Result<f64, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(1.0);
  };
  let ratio: f64 = value
    .parse()
    .map_err(|_| "OTEL_TRACES_SAMPLER_ARG must be a ratio from 0 to 1.")?;
  if (0.0..=1.0).contains(&ratio) {
    Ok(ratio)
  } else {
    Err("OTEL_TRACES_SAMPLER_ARG must be a ratio from 0 to 1.".to_string())
  }
}

fn positive_millis(
  name: &str,
  value: Option<String>,
  default_ms: u64,
) -> Result<Duration, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(Duration::from_millis(default_ms));
  };
  let parsed = count_text(name, &value)?;
  if parsed == 0 {
    return Err(format!("{name} must be a positive integer."));
  }
  Ok(Duration::from_millis(parsed as u64))
}

fn count_limit(
  name: &str,
  value: Option<String>,
  default_value: usize,
) -> Result<usize, String> {
  let Some(value) = value.filter(|value| !value.is_empty()) else {
    return Ok(default_value);
  };
  count_text(name, &value)
}

fn count_at_least(
  name: &str,
  value: Option<String>,
  default_value: usize,
  minimum: usize,
) -> Result<usize, String> {
  let parsed = count_limit(name, value, default_value)?;
  if parsed < minimum {
    Err(format!("{name} must be a positive integer."))
  } else {
    Ok(parsed)
  }
}

fn count_text(name: &str, value: &str) -> Result<usize, String> {
  if !value.bytes().all(|byte| byte.is_ascii_digit()) {
    return Err(format!("{name} must be a non-negative integer."));
  }
  value
    .parse()
    .map_err(|_| format!("{name} must be a non-negative integer."))
}

fn eq_any(value: &str, choices: &[&str]) -> bool {
  choices
    .iter()
    .any(|choice| value.eq_ignore_ascii_case(choice))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn map(
    pairs: &[(&str, &str)],
  ) -> impl Fn(&str) -> Result<Option<String>, String> {
    let pairs = pairs
      .iter()
      .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
      .collect::<Vec<_>>();
    move |name: &str| {
      Ok(
        pairs
          .iter()
          .find(|(key, _)| key == name)
          .map(|(_, value)| value.clone()),
      )
    }
  }

  #[test]
  fn disabled_ignores_a_bad_protocol() {
    let config = parse(&map(&[
      ("OTEL_YUZUKO", "false"),
      ("OTEL_EXPORTER_OTLP_PROTOCOL", "grpc"),
    ]))
    .unwrap();
    assert!(!config.enabled);
  }

  #[test]
  fn grpc_is_rejected_only_when_export_is_on() {
    let error = parse(&map(&[
      ("OTEL_YUZUKO", "true"),
      ("OTEL_EXPORTER_OTLP_PROTOCOL", "grpc"),
    ]))
    .unwrap_err();
    assert_eq!(error, "The OpenTelemetry protocol is not supported.");
  }

  #[test]
  fn yes_enables_and_service_name_wins() {
    let config = parse(&map(&[
      ("OTEL_YUZUKO", "YES"),
      ("OTEL_SERVICE_NAME", "game"),
      (
        "OTEL_RESOURCE_ATTRIBUTES",
        r"service.name=other,team=a\,b,telemetry.sdk.name=nope",
      ),
    ]))
    .unwrap();
    assert!(config.enabled);
    assert!(
      config
        .resource
        .iter()
        .any(|(key, value)| { key == "service.name" && value == "game" })
    );
    assert!(
      config
        .resource
        .iter()
        .any(|(key, value)| { key == "team" && value == "a,b" })
    );
    assert!(config.resource.iter().any(|(key, value)| {
      key == "telemetry.sdk.name" && value == "yuzuko"
    }));
  }

  #[test]
  fn endpoint_suffix_and_signal_override() {
    assert_eq!(
      join_endpoint(
        "OTEL_EXPORTER_OTLP_ENDPOINT",
        "http://localhost:4318/",
        "/v1/traces",
        None
      )
      .unwrap(),
      "http://localhost:4318/v1/traces"
    );
    assert_eq!(
      join_endpoint(
        "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
        "http://localhost:4318",
        "/v1/traces",
        Some("http://collector.example/custom")
      )
      .unwrap(),
      "http://collector.example/custom"
    );
  }

  #[test]
  fn console_protocol_selects_the_console_exporter() {
    let config = parse(&map(&[
      ("OTEL_YUZUKO", "1"),
      ("OTEL_EXPORTER_OTLP_PROTOCOL", "console"),
      ("OTEL_TRACES_EXPORTER", "none"),
    ]))
    .unwrap();
    assert_eq!(config.traces.kind, ExporterKind::None);
    assert_eq!(config.metrics.kind, ExporterKind::Console);
    assert_eq!(config.logs.kind, ExporterKind::Console);
  }

  #[test]
  fn propagators_default_to_both_and_reject_unknown_names() {
    let config = parse(&map(&[("OTEL_YUZUKO", "true")])).unwrap();
    assert!(config.propagators.tracecontext);
    assert!(config.propagators.baggage);
    let baggage = parse(&map(&[
      ("OTEL_YUZUKO", "true"),
      ("OTEL_PROPAGATORS", " baggage "),
    ]))
    .unwrap();
    assert!(!baggage.propagators.tracecontext);
    assert!(baggage.propagators.baggage);
    let none = parse(&map(&[
      ("OTEL_YUZUKO", "true"),
      ("OTEL_PROPAGATORS", "none"),
    ]))
    .unwrap();
    assert!(!none.propagators.tracecontext);
    assert!(!none.propagators.baggage);
    let error =
      parse(&map(&[("OTEL_YUZUKO", "true"), ("OTEL_PROPAGATORS", "b3")]))
        .unwrap_err();
    assert_eq!(
      error,
      "OTEL_PROPAGATORS must be unset, empty, none, or a comma-separated list of tracecontext and baggage."
    );
    let mixed = parse(&map(&[
      ("OTEL_YUZUKO", "true"),
      ("OTEL_PROPAGATORS", "none,tracecontext"),
    ]))
    .unwrap_err();
    assert_eq!(mixed, error);
    let disabled = parse(&map(&[
      ("OTEL_YUZUKO", "false"),
      ("OTEL_PROPAGATORS", "b3"),
    ]))
    .unwrap();
    assert!(!disabled.enabled);
  }
}

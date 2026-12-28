//! OpenTelemetry export, auto instrumentation, and the disabled runtime.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn text(bytes: &[u8]) -> String {
  String::from_utf8_lossy(bytes).into_owned()
}

fn scrub(command: &mut Command) {
  for (key, _) in std::env::vars() {
    if key.starts_with("OTEL_")
      || key == "YUZUKO_AUDIT_PERMISSIONS"
      || key == "YUZUKO_TRACE_PERMISSIONS"
    {
      command.env_remove(key);
    }
  }
}

fn command_at(
  flags: &[&str],
  script: &str,
  args: &[&str],
  env: &[(&str, &str)],
) -> Command {
  let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
  command
    .current_dir(workspace())
    .arg("run")
    .args(flags)
    .arg(script)
    .args(args)
    .env("YUZUKO_HEADLESS", "1")
    .stdin(Stdio::null());
  scrub(&mut command);
  for (key, value) in env {
    command.env(key, value);
  }
  command
}

fn command(script: &str, args: &[&str], env: &[(&str, &str)]) -> Command {
  command_at(&["-A"], script, args, env)
}

fn run(script: &str, env: &[(&str, &str)]) -> Output {
  command(script, &[], env).output().expect("spawn yuzuko")
}

fn run_at(
  flags: &[&str],
  script: &str,
  args: &[&str],
  env: &[(&str, &str)],
) -> Output {
  command_at(flags, script, args, env)
    .output()
    .expect("spawn yuzuko")
}

fn console() -> [(&'static str, &'static str); 2] {
  [
    ("OTEL_YUZUKO", "true"),
    ("OTEL_EXPORTER_OTLP_PROTOCOL", "console"),
  ]
}

fn assert_ok(output: &Output) {
  assert!(
    output.status.success(),
    "stdout:\n{}\nstderr:\n{}",
    text(&output.stdout),
    text(&output.stderr)
  );
}

fn span_count(stderr: &str) -> usize {
  stderr
    .lines()
    .filter(|line| line.starts_with("SPAN "))
    .count()
}

struct Captured {
  path: String,
  headers: String,
  body: String,
}

/// Windows reports `ConnectionReset` and `ConnectionAborted` when an accept
/// loses the handshake. Those are not the client this test is waiting for.
fn transient_accept(error: &std::io::Error) -> bool {
  matches!(
    error.kind(),
    std::io::ErrorKind::WouldBlock
      | std::io::ErrorKind::Interrupted
      | std::io::ErrorKind::ConnectionReset
      | std::io::ErrorKind::ConnectionAborted
  )
}

/// Poll a nonblocking listener until `deadline`.
///
/// The accepted socket inherits nonblocking mode. `read_http` treats any
/// short read as the end of the headers, so the socket is made blocking
/// before it is returned.
fn accept_one(listener: &TcpListener, deadline: Instant) -> Option<TcpStream> {
  while Instant::now() < deadline {
    match listener.accept() {
      Ok((stream, _)) => {
        stream.set_nonblocking(false).expect("blocking socket");
        return Some(stream);
      }
      Err(error) if transient_accept(&error) => {
        thread::sleep(Duration::from_millis(10));
      }
      Err(_) => return None,
    }
  }
  None
}

fn read_http(stream: &mut TcpStream) -> Captured {
  stream
    .set_read_timeout(Some(Duration::from_secs(10)))
    .unwrap();
  let mut buf = Vec::new();
  let mut byte = [0u8; 1];
  while !buf.windows(4).any(|window| window == b"\r\n\r\n") {
    match stream.read(&mut byte) {
      Ok(1) => buf.push(byte[0]),
      _ => break,
    }
    if buf.len() > 1024 * 1024 {
      break;
    }
  }
  let head = String::from_utf8_lossy(&buf).into_owned();
  let mut lines = head.split("\r\n");
  let request = lines.next().unwrap_or("");
  let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
  let mut length = 0usize;
  for line in lines {
    let Some((name, value)) = line.split_once(':') else {
      continue;
    };
    if name.eq_ignore_ascii_case("content-length") {
      length = value.trim().parse().unwrap_or(0);
    }
  }
  let mut body = vec![0u8; length];
  if length > 0 {
    stream.read_exact(&mut body).expect("request body");
  }
  let _ = stream.write_all(
    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
  );
  let _ = stream.flush();
  Captured {
    path,
    headers: head,
    body: String::from_utf8_lossy(&body).into_owned(),
  }
}

fn json_field(body: &str, key: &str) -> Option<String> {
  let needle = format!("\"{key}\":\"");
  let start = body.find(&needle)? + needle.len();
  let rest = body.get(start..)?;
  let end = rest.find('"')?;
  Some(rest[..end].to_string())
}

struct Pipes {
  child: Child,
  stdout: thread::JoinHandle<Vec<u8>>,
  stderr: Arc<Mutex<String>>,
  stderr_done: thread::JoinHandle<()>,
}

fn spawn(script: &str, args: &[&str], env: &[(&str, &str)]) -> Pipes {
  let mut child = command(script, args, env)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let stdout_pipe = child.stdout.take().unwrap();
  let stderr_pipe = child.stderr.take().unwrap();
  let stdout = thread::spawn(move || {
    let mut output = Vec::new();
    let mut stdout_pipe = stdout_pipe;
    let _ = stdout_pipe.read_to_end(&mut output);
    output
  });
  let stderr = Arc::new(Mutex::new(String::new()));
  let collected = Arc::clone(&stderr);
  let stderr_done = thread::spawn(move || {
    let mut stderr_pipe = stderr_pipe;
    let mut output = Vec::new();
    let mut buf = [0u8; 256];
    loop {
      match stderr_pipe.read(&mut buf) {
        Ok(0) => break,
        Ok(count) => {
          output.extend_from_slice(&buf[..count]);
          *collected.lock().unwrap() = text(&output);
        }
        Err(_) => break,
      }
    }
  });
  Pipes {
    child,
    stdout,
    stderr,
    stderr_done,
  }
}

fn finish(mut pipes: Pipes, limit: Duration) -> Output {
  let started = Instant::now();
  let status = loop {
    if let Some(status) = pipes.child.try_wait().expect("wait") {
      break status;
    }
    if started.elapsed() > limit {
      let _ = pipes.child.kill();
      break pipes.child.wait().expect("kill");
    }
    thread::sleep(Duration::from_millis(20));
  };
  let stdout = pipes.stdout.join().expect("stdout");
  pipes.stderr_done.join().expect("stderr");
  let stderr = pipes.stderr.lock().unwrap().clone();
  Output {
    status,
    stdout,
    stderr: stderr.into_bytes(),
  }
}

fn header_value(headers: &str, name: &str) -> Option<String> {
  for line in headers.split("\r\n") {
    let Some((key, value)) = line.split_once(':') else {
      continue;
    };
    if key.eq_ignore_ascii_case(name) {
      return Some(value.trim().to_string());
    }
  }
  None
}

#[test]
fn telemetry_is_inert_until_the_process_starts_enabled() {
  let output = run("tests/otel/otel_disabled.ts", &[]);
  assert_ok(&output);
  assert_eq!(
    text(&output.stdout),
    "QUIET\nhello-otel\nundefined\nSTILL\n"
  );
  assert_eq!(span_count(&text(&output.stderr)), 0);
}

#[test]
fn a_bad_switch_is_a_startup_error() {
  let output = run("tests/otel/otel_disabled.ts", &[("OTEL_YUZUKO", "maybe")]);
  assert_eq!(output.status.code(), Some(1));
  assert!(
    text(&output.stderr)
      .contains("OTEL_YUZUKO must be unset, empty, true, false, 1, 0, or yes.")
  );
}

#[test]
fn grpc_is_rejected() {
  let output = run(
    "tests/otel/otel_disabled.ts",
    &[
      ("OTEL_YUZUKO", "true"),
      ("OTEL_EXPORTER_OTLP_PROTOCOL", "grpc"),
    ],
  );
  assert_eq!(output.status.code(), Some(1));
  assert!(
    text(&output.stderr)
      .contains("The OpenTelemetry protocol is not supported.")
  );
}

#[test]
fn console_modes_capture_replace_or_ignore_stdio() {
  for (mode, stdout_has_line, stderr_has_log) in [
    ("capture", true, true),
    ("replace", false, true),
    ("ignore", true, false),
  ] {
    let mut env = console().to_vec();
    env.push(("OTEL_YUZUKO_CONSOLE", mode));
    let output = run("tests/otel/otel_log.ts", &env);
    assert_ok(&output);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert_eq!(
      stdout.contains("hello-otel"),
      stdout_has_line,
      "{mode}\n{stdout}\n{stderr}"
    );
    // The package logger emits LOG [INFO] in every mode. hello-otel is the
    // runtime console line, and ignore does not export that line.
    assert_eq!(
      stderr.contains("hello-otel"),
      stderr_has_log,
      "{mode}\n{stderr}"
    );
    assert_eq!(stderr.contains("LOG [WARN]"), stderr_has_log, "{mode}");
    assert_eq!(stderr.contains("LOG [DEBUG]"), stderr_has_log, "{mode}");
    assert_eq!(stderr.contains("LOG [ERROR]"), stderr_has_log, "{mode}");
    assert!(stderr.contains("from-package"), "{mode}\n{stderr}");
    if mode == "ignore" {
      assert!(stderr.contains("careful"), "{stderr}");
      assert!(stderr.contains("bad"), "{stderr}");
    }
  }
}

#[test]
fn a_user_span_and_console_log_share_a_trace() {
  let output = run("tests/otel/otel_span.ts", &console());
  assert_ok(&output);
  let stdout = text(&output.stdout);
  let stderr = text(&output.stderr);
  assert!(stdout.contains("hello-otel"), "{stdout}");
  let span = span_ids(&stderr, "work");
  assert!(stderr.contains("letter: a"), "{stderr}");
  assert!(
    stderr.contains(&format!("trace: {}/{}", span.0, span.1)),
    "{stderr}"
  );
}

#[test]
fn a_timer_keeps_the_span_that_scheduled_it() {
  let output = run("tests/otel/otel_timer.ts", &console());
  assert_ok(&output);
  let stdout = text(&output.stdout);
  let stderr = text(&output.stderr);
  assert!(stdout.contains("SAME"), "{stdout}\n{stderr}");
  assert!(stdout.contains("hello-otel"), "{stdout}");
  let outer = span_ids(&stderr, "outer");
  let inner = span_ids(&stderr, "inner");
  assert_eq!(outer.0, inner.0, "{stderr}");
  assert!(stderr.contains(&format!("parent: {}", outer.1)), "{stderr}");
  assert!(stderr.contains("letter: a"), "{stderr}");
  assert!(stderr.contains(&format!("trace: {}", outer.0)), "{stderr}");
}

fn span_ids(stderr: &str, name: &str) -> (String, String) {
  let prefix = format!("SPAN {name} [");
  let line = stderr
    .lines()
    .find(|line| line.starts_with(&prefix))
    .unwrap_or_else(|| panic!("missing span {name}\n{stderr}"));
  let rest = line[prefix.len()..].trim_end();
  let ids = rest.split(']').next().unwrap_or("");
  let (trace, span) = ids.split_once('/').unwrap_or_else(|| {
    panic!("span id {line}");
  });
  (trace.to_string(), span.to_string())
}

#[test]
fn fetch_exports_one_client_span_and_injects_traceparent() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  listener.set_nonblocking(true).unwrap();
  let received = Arc::new(Mutex::new(None));
  let slot = Arc::clone(&received);
  let server = thread::spawn(move || {
    let deadline = Instant::now() + Duration::from_secs(20);
    if let Some(mut stream) = accept_one(&listener, deadline) {
      *slot.lock().unwrap() = Some(read_http(&mut stream));
    }
  });
  let url = format!("http://127.0.0.1:{port}/item?q=1");
  let pipes = spawn("tests/otel/otel_fetch.ts", &[&url], &console());
  let output = finish(pipes, Duration::from_secs(20));
  server.join().unwrap();
  assert_ok(&output);
  let stdout = text(&output.stdout);
  let stderr = text(&output.stderr);
  assert!(stdout.contains("fetched"), "{stdout}\n{stderr}");
  assert_eq!(span_count(&stderr), 1, "{stderr}");
  let (trace, span) = span_ids(&stderr, "GET");
  assert!(stderr.contains("CLIENT"), "{stderr}");
  let captured = received.lock().unwrap().take().expect("request");
  let parent = header_value(&captured.headers, "traceparent").expect("header");
  assert_eq!(parent, format!("00-{trace}-{span}-01"));
}

#[test]
fn serve_parents_the_server_span_on_traceparent() {
  let pipes = spawn("tests/otel/otel_http.ts", &[], &console());
  let stderr = Arc::clone(&pipes.stderr);
  let port = wait_for_port(&stderr, Duration::from_secs(15));
  let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
  stream
    .set_read_timeout(Some(Duration::from_secs(10)))
    .unwrap();
  stream
    .write_all(
      b"GET /hello?x=1 HTTP/1.1\r\n\
        Host: 127.0.0.1\r\n\
        traceparent: 00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01\r\n\
        tracestate: congo=t61rcWkgMzE\r\n\
        Connection: close\r\n\
        \r\n",
    )
    .unwrap();
  let mut response = Vec::new();
  let _ = stream.read_to_end(&mut response);
  let output = finish(pipes, Duration::from_secs(20));
  assert_ok(&output);
  let stderr = text(&output.stderr);
  let server = span_ids(&stderr, "GET");
  assert_eq!(server.0, "4bf92f3577b34da6a3ce929d0e0e4736");
  assert!(stderr.contains("parent: 00f067aa0ba902b7"), "{stderr}");
  assert!(
    stderr.contains("http.response.status_code: 200"),
    "{stderr}"
  );
  assert!(
    stderr.contains("METRIC http.server.request.duration"),
    "{stderr}"
  );
  let child = stderr
    .lines()
    .find(|line| line.starts_with("CHILD "))
    .unwrap_or_else(|| panic!("missing child\n{stderr}"));
  let mut parts = child.split_whitespace();
  assert_eq!(parts.next(), Some("CHILD"));
  let child_trace = parts.next().expect("child trace");
  let child_span = parts.next().expect("child span");
  // A span the handler starts is a child of the server span.
  assert_eq!(child_trace, server.0.as_str(), "{stderr}");
  let inside = span_ids(&stderr, "inside");
  assert_eq!(inside.0, child_trace);
  assert_eq!(inside.1, child_span);
  assert!(
    stderr.contains(&format!("parent: {}", server.1)),
    "{stderr}"
  );
}

fn wait_for_port(stderr: &Mutex<String>, limit: Duration) -> u16 {
  let started = Instant::now();
  loop {
    let text = stderr.lock().unwrap().clone();
    let complete = match text.rfind('\n') {
      Some(index) => &text[..=index],
      None => "",
    };
    for line in complete.lines() {
      if let Some(port) = line.strip_prefix("PORT ")
        && let Ok(port) = port.trim().parse::<u16>()
        && port != 0
      {
        return port;
      }
    }
    if started.elapsed() > limit {
      panic!("no PORT line\n{text}");
    }
    thread::sleep(Duration::from_millis(20));
  }
}

#[test]
fn always_off_exports_nothing_and_is_not_recording() {
  let mut env = console().to_vec();
  env.push(("OTEL_TRACES_SAMPLER", "always_off"));
  let output = run("tests/otel/otel_sampler.ts", &env);
  assert_ok(&output);
  assert_eq!(text(&output.stdout), "QUIET\n");
  assert_eq!(span_count(&text(&output.stderr)), 0);
}

#[test]
fn prototype_pollution_still_reaches_the_package_provider() {
  let output = run("tests/otel/otel_pollution.ts", &console());
  assert_ok(&output);
  let stdout = text(&output.stdout);
  let stderr = text(&output.stderr);
  assert!(stdout.contains("POISONED"), "{stdout}\n{stderr}");
  let _ids = span_ids(&stderr, "poisoned");
  assert!(stderr.contains("letter: a"), "{stderr}");
  assert!(stderr.contains("poisoned-log"), "{stderr}");
  assert!(
    stderr.contains("METRIC requests counter\n  value: 1\n"),
    "{stderr}"
  );
}

#[test]
fn v8js_metrics_include_heap_space_and_timeout() {
  let output = run("tests/otel/otel_span.ts", &console());
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(stderr.contains("v8js.memory.heap.space.size"), "{stderr}");
  assert!(stderr.contains("v8js.heap.space.name:"), "{stderr}");
  assert!(stderr.contains("v8js.resource.active"), "{stderr}");
  assert!(stderr.contains("v8js.resource.type: Timeout"), "{stderr}");
}

#[test]
fn a_counter_is_exported_on_shutdown() {
  let output = run("tests/otel/otel_metric.ts", &console());
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(
    stderr.contains("METRIC requests counter\n  value: 2\n"),
    "{stderr}"
  );
}

#[test]
fn otlp_json_posts_traces_and_metrics() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  let received = Arc::new(Mutex::new(Vec::new()));
  let slot = Arc::clone(&received);
  listener.set_nonblocking(true).unwrap();
  let server = thread::spawn(move || {
    let deadline = Instant::now() + Duration::from_secs(20);
    while slot.lock().unwrap().len() < 2 {
      let Some(mut stream) = accept_one(&listener, deadline) else {
        return;
      };
      slot.lock().unwrap().push(read_http(&mut stream));
    }
  });
  let endpoint = format!("http://127.0.0.1:{port}");
  let pipes = spawn(
    "tests/otel/otel_otlp.ts",
    &[],
    &[
      ("OTEL_YUZUKO", "true"),
      ("OTEL_EXPORTER_OTLP_PROTOCOL", "http/json"),
      ("OTEL_EXPORTER_OTLP_ENDPOINT", &endpoint),
    ],
  );
  let output = finish(pipes, Duration::from_secs(20));
  server.join().unwrap();
  assert_ok(&output);
  let captured = received.lock().unwrap();
  let traces = captured
    .iter()
    .find(|item| item.path == "/v1/traces")
    .expect("traces");
  let metrics = captured
    .iter()
    .find(|item| item.path == "/v1/metrics")
    .expect("metrics");
  let trace_id = json_field(&traces.body, "traceId").expect("traceId");
  assert_eq!(trace_id.len(), 32, "{trace_id}");
  assert!(
    trace_id.bytes().all(|byte| byte.is_ascii_hexdigit()),
    "{trace_id}"
  );
  assert_eq!(
    traces.body.matches("\"1577934245006007008\"").count(),
    4,
    "{}",
    traces.body
  );
  assert!(metrics.body.contains("requests"), "{}", metrics.body);
}

/// Console export records. A line that starts a record begins one. Indented
/// lines, including a stack trace, stay with that record. Other stderr does not.
fn export_records(stderr: &str) -> Vec<String> {
  let mut records = Vec::new();
  let mut current = String::new();
  for line in stderr.lines() {
    let starts = line.starts_with("LOG ")
      || line.starts_with("SPAN ")
      || line.starts_with("METRIC ");
    if starts {
      if !current.is_empty() {
        records.push(std::mem::take(&mut current));
      }
      current.push_str(line);
      current.push('\n');
    } else if !current.is_empty() && line.starts_with("  ") {
      current.push_str(line);
      current.push('\n');
    } else if !current.is_empty() {
      // A console line follows the export record. Indented lines after it
      // belong to that console text, not to the record.
      records.push(std::mem::take(&mut current));
    }
  }
  if !current.is_empty() {
    records.push(current);
  }
  records
}

fn record_with<'a>(records: &'a [String], needle: &str) -> &'a str {
  records
    .iter()
    .find(|record| record.contains(needle))
    .unwrap_or_else(|| panic!("missing {needle}\n{records:?}"))
}

fn temp_audit_path() -> PathBuf {
  let nanos = std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|duration| duration.as_nanos())
    .unwrap_or(0);
  std::env::temp_dir().join(format!(
    "yuzuko-permission-audit-{}-{nanos}.jsonl",
    std::process::id()
  ))
}

fn json_string_field(line: &str, key: &str) -> Option<String> {
  let needle = format!("\"{key}\":\"");
  let start = line.find(&needle)? + needle.len();
  let rest = line.get(start..)?;
  let end = rest.find('"')?;
  Some(rest[..end].to_string())
}

#[test]
fn permission_audit_exports_allow_and_deny_and_ignores_console_mode() {
  let mut env = console().to_vec();
  env.push(("YUZUKO_AUDIT_PERMISSIONS", "otel"));
  env.push(("YUZUKO_TRACE_PERMISSIONS", "1"));
  env.push(("OTEL_YUZUKO_CONSOLE", "ignore"));
  let output = run_at(
    &["-A"],
    "tests/otel/otel_audit.ts",
    &["otel-audit-target-7f3a"],
    &env,
  );
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(stderr.contains("allowed-audit"), "{stderr}");
  assert!(stderr.contains("ignore-console-line"), "{stderr}");
  let records = export_records(&stderr);
  assert!(
    records
      .iter()
      .all(|record| !record.contains("ignore-console-line")),
    "{stderr}"
  );
  let audit = record_with(&records, "otel-audit-target-7f3a");
  assert!(audit.contains("LOG [INFO]"), "{audit}");
  assert!(audit.contains("allow read"), "{audit}");
  assert!(audit.contains("yuzuko.permission.type: read"), "{audit}");
  assert!(audit.contains("yuzuko.permission.value:"), "{audit}");
  assert!(audit.contains("touchAuditTarget"), "{audit}");
  assert!(audit.contains("otel_audit.ts"), "{audit}");
  assert!(!audit.contains("yuzuko.permission.result"), "{audit}");

  let denied = run_at(
    &["--no-prompt", "--allow-read=."],
    "tests/otel/otel_audit.ts",
    &["/yuzuko-audit-denied-7f3a"],
    &env,
  );
  assert_ok(&denied);
  let stderr = text(&denied.stderr);
  assert!(stderr.contains("denied-audit"), "{stderr}");
  let records = export_records(&stderr);
  let audit = record_with(&records, "yuzuko-audit-denied-7f3a");
  assert!(audit.contains("deny read"), "{audit}");
  assert!(audit.contains("yuzuko.permission.type: read"), "{audit}");
  assert!(!audit.contains("yuzuko.permission.result"), "{audit}");
}

#[test]
fn permission_audit_jsonl_works_while_export_is_off() {
  let path = temp_audit_path();
  let _remove = RemoveFile(path.clone());
  let output = run_at(
    &["-A"],
    "tests/otel/otel_audit.ts",
    &["otel-audit-target-7f3a"],
    &[
      ("YUZUKO_AUDIT_PERMISSIONS", path.to_str().unwrap()),
      ("YUZUKO_TRACE_PERMISSIONS", "1"),
    ],
  );
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(stderr.contains("allowed-audit"), "{stderr}");
  assert!(!stderr.contains("LOG "), "{stderr}");
  assert!(!stderr.contains("Permission audit failed"), "{stderr}");
  let file = std::fs::read_to_string(&path).expect("jsonl");
  let line = file
    .lines()
    .find(|line| line.contains("otel-audit-target-7f3a"))
    .unwrap_or_else(|| panic!("missing target\n{file}"));
  assert!(line.starts_with("{\"v\":1,"), "{line}");
  assert_eq!(
    json_string_field(line, "permission").as_deref(),
    Some("read")
  );
  let datetime = json_string_field(line, "datetime").expect("datetime");
  assert_eq!(
    datetime.len(),
    "1970-01-01T00:00:00.000Z".len(),
    "{datetime}"
  );
  assert!(datetime.ends_with('Z'), "{datetime}");
  assert!(line.contains("touchAuditTarget"), "{line}");
  assert!(!line.contains("\"allow\""), "{line}");

  let denied_path = temp_audit_path();
  let _remove_denied = RemoveFile(denied_path.clone());
  let denied = run_at(
    &["--no-prompt", "--allow-read=."],
    "tests/otel/otel_audit.ts",
    &["/yuzuko-audit-denied-7f3a"],
    &[("YUZUKO_AUDIT_PERMISSIONS", denied_path.to_str().unwrap())],
  );
  assert_ok(&denied);
  let denied_stderr = text(&denied.stderr);
  assert!(denied_stderr.contains("denied-audit"), "{denied_stderr}");
  let denied_text = std::fs::read_to_string(&denied_path).expect("jsonl");
  let line = denied_text
    .lines()
    .find(|line| line.contains("yuzuko-audit-denied-7f3a"))
    .unwrap_or_else(|| panic!("missing deny\n{denied_text}"));
  assert_eq!(
    json_string_field(line, "permission").as_deref(),
    Some("read")
  );
  assert!(line.contains("\"v\":1"), "{line}");
  assert!(!line.contains("\"stack\""), "{line}");
}

#[test]
fn otel_permission_audit_is_quiet_when_export_is_off() {
  let output = run_at(
    &["-A"],
    "tests/otel/otel_audit.ts",
    &["otel-audit-target-7f3a"],
    &[("YUZUKO_AUDIT_PERMISSIONS", "otel")],
  );
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(stderr.contains("allowed-audit"), "{stderr}");
  assert!(!stderr.contains("LOG "), "{stderr}");
  assert!(!stderr.contains("Permission audit failed"), "{stderr}");
}

struct RemoveFile(PathBuf);

impl Drop for RemoveFile {
  fn drop(&mut self) {
    let _ = std::fs::remove_file(&self.0);
  }
}

#[test]
fn a_native_error_log_sets_exception_attributes() {
  let output = run("tests/otel/otel_exception.ts", &console());
  assert_ok(&output);
  let stderr = text(&output.stderr);
  let records = export_records(&stderr);
  let boom = record_with(&records, "boom-otel");
  assert!(boom.contains("exception.type: TypeError"), "{boom}");
  assert!(boom.contains("exception.message: boom-otel"), "{boom}");
  assert!(boom.contains("exception.stacktrace:"), "{boom}");
  let plain = record_with(&records, "plain-otel");
  assert!(!plain.contains("exception.type"), "{plain}");
  let multi = record_with(&records, "right-otel");
  assert!(multi.contains("left"), "{multi}");
  assert!(!multi.contains("exception.type"), "{multi}");
  let tricky = record_with(&records, "hidden-otel");
  assert!(!tricky.contains("exception.type"), "{tricky}");
  let _after = record_with(&records, "after-getter");
}

#[test]
fn a_rejected_evaluation_is_exported_when_console_is_ignored() {
  for mode in [None, Some("ignore")] {
    let mut env = console().to_vec();
    if let Some(mode) = mode {
      env.push(("OTEL_YUZUKO_CONSOLE", mode));
    }
    let output = run("tests/otel/otel_fatal.ts", &env);
    assert!(
      !output.status.success(),
      "{mode:?}\n{}",
      text(&output.stderr)
    );
    let stderr = text(&output.stderr);
    let records = export_records(&stderr);
    let fatal = record_with(&records, "fatal-otel");
    assert!(fatal.contains("LOG [ERROR]"), "{fatal}");
    assert!(fatal.contains("exception.type: TypeError"), "{fatal}");
    assert!(fatal.contains("exception.message: fatal-otel"), "{fatal}");
  }
}

#[test]
fn an_unhandled_rejection_is_exported_as_a_runtime_log() {
  let mut env = console().to_vec();
  env.push(("OTEL_YUZUKO_CONSOLE", "ignore"));
  let output = finish(
    spawn("tests/otel/otel_unhandled.ts", &[], &env),
    Duration::from_secs(20),
  );
  let stderr = text(&output.stderr);
  assert!(!output.status.success(), "{stderr}");
  let records = export_records(&stderr);
  let record = record_with(&records, "unhandled rejection:");
  assert!(record.contains("LOG [ERROR]"), "{record}");
  assert!(record.contains("unhandled-otel"), "{record}");
  assert!(!record.contains("exception.type"), "{record}");
}

#[test]
fn a_worker_copies_the_parent_trace_at_construction() {
  let output = finish(
    spawn("tests/otel/otel_worker.ts", &[], &console()),
    Duration::from_secs(20),
  );
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(!stderr.contains("worker-failed"), "{stderr}");
  let parent = span_ids(&stderr, "worker-parent");
  let records = export_records(&stderr);
  let mark = record_with(&records, "worker-otel-mark");
  assert!(
    mark.contains(&format!("trace: {}/{}", parent.0, parent.1)),
    "{mark}\n{stderr}"
  );
}

#[test]
fn an_unknown_propagator_is_a_startup_error() {
  let output = run(
    "tests/otel/otel_disabled.ts",
    &[("OTEL_YUZUKO", "true"), ("OTEL_PROPAGATORS", "b3")],
  );
  assert_eq!(output.status.code(), Some(1));
  assert!(text(&output.stderr).contains(
    "OTEL_PROPAGATORS must be unset, empty, none, or a comma-separated list of tracecontext and baggage."
  ));
}

#[test]
fn propagators_none_skips_traceparent_and_still_exports_the_client_span() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let port = listener.local_addr().unwrap().port();
  listener.set_nonblocking(true).unwrap();
  let received = Arc::new(Mutex::new(None));
  let slot = Arc::clone(&received);
  let server = thread::spawn(move || {
    let deadline = Instant::now() + Duration::from_secs(20);
    if let Some(mut stream) = accept_one(&listener, deadline) {
      *slot.lock().unwrap() = Some(read_http(&mut stream));
    }
  });
  let url = format!("http://127.0.0.1:{port}/item?q=1");
  let mut env = console().to_vec();
  env.push(("OTEL_PROPAGATORS", "none"));
  let output = finish(
    spawn("tests/otel/otel_fetch.ts", &[&url], &env),
    Duration::from_secs(20),
  );
  server.join().unwrap();
  assert_ok(&output);
  let stderr = text(&output.stderr);
  assert!(text(&output.stdout).contains("fetched"), "{stderr}");
  assert_eq!(span_count(&stderr), 1, "{stderr}");
  let _ids = span_ids(&stderr, "GET");
  let captured = received.lock().unwrap().take().expect("request");
  assert!(
    header_value(&captured.headers, "traceparent").is_none(),
    "{}",
    captured.headers
  );
}

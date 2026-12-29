//! Runs the first-party `*_test.ts` files that no other harness runs. Each test
//! names the features its file uses, so a smaller build skips it. The path is
//! relative to `tests/`.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Suite<'a> {
  file: &'a str,
  flags: &'a [&'a str],
  env: &'a [(&'a str, &'a str)],
  passed: usize,
}

const ALL: &[&str] = &["-A"];

/// A program that does not exit fails here and is not waited for.
const SUITE_TIMEOUT: Duration = Duration::from_secs(600);

fn output_within(mut command: Command, limit: Duration) -> Output {
  let mut child = command
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let stdout = drain(child.stdout.take().expect("stdout"));
  let stderr = drain(child.stderr.take().expect("stderr"));
  let deadline = Instant::now() + limit;
  let status = loop {
    if let Some(status) = child.try_wait().expect("wait for yuzuko") {
      break status;
    }
    if Instant::now() >= deadline {
      child.kill().expect("kill yuzuko");
      break child.wait().expect("wait for yuzuko");
    }
    thread::sleep(Duration::from_millis(20));
  };
  Output {
    status,
    stdout: stdout.join().expect("read stdout"),
    stderr: stderr.join().expect("read stderr"),
  }
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
  thread::spawn(move || {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes).expect("read from yuzuko");
    bytes
  })
}

fn run(suite: Suite<'_>) {
  let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
  command
    .current_dir(workspace())
    .arg("test")
    .args(suite.flags)
    .arg(format!("tests/{}", suite.file))
    .env("YUZUKO_CANVAS", "cpu")
    .env_remove("YUZUKO_HEADLESS");
  for (key, value) in suite.env {
    command.env(key, value);
  }
  let output = output_within(command, SUITE_TIMEOUT);
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  let summary = format!("ok | {} passed | 0 failed | 0 ignored", suite.passed);
  assert!(stdout.contains(&summary), "{stdout}\n{stderr}");
}

fn simple(file: &str, passed: usize) {
  run(Suite {
    file,
    flags: ALL,
    env: &[],
    passed,
  });
}

#[test]
fn build() {
  simple("runtime/build_test.ts", 2);
}

#[test]
#[cfg(feature = "canvas")]
fn offload() {
  simple("runtime/offload_test.ts", 7);
}

#[test]
#[cfg(feature = "fs")]
fn job_pool() {
  simple("runtime/job_pool_test.ts", 2);
}

#[test]
fn immediate() {
  simple("runtime/immediate_test.ts", 3);
}

#[test]
#[cfg(feature = "fs")]
fn frozen_records() {
  simple("runtime/frozen_records_test.ts", 5);
}

#[test]
#[cfg(feature = "fs")]
fn file_stream() {
  simple("runtime/file_stream_test.ts", 11);
}

#[test]
#[cfg(feature = "canvas")]
fn canvas_metrics() {
  simple("canvas/canvas_metrics_test.ts", 4);
}

#[test]
#[cfg(all(feature = "child", feature = "fs"))]
fn child() {
  simple("child/child_test.ts", 12);
}

#[test]
fn compression() {
  simple("compression/compression_test.ts", 1);
}

#[test]
fn defer_eager() {
  simple("defer/defer_eager_test.ts", 1);
}

#[test]
fn defer_static() {
  simple("defer/defer_static_test.ts", 9);
}

#[test]
#[cfg(all(feature = "ffi", feature = "child", feature = "fs"))]
fn ffi() {
  simple("ffi/ffi_test.ts", 4);
}

#[test]
#[cfg(all(
  feature = "window",
  feature = "fs",
  feature = "fetch",
  feature = "socket",
  feature = "tcp"
))]
fn file_body() {
  run(Suite {
    file: "window/file_body_test.ts",
    flags: ALL,
    env: &[("YUZUKO_TEST_INPUT", "1")],
    passed: 9,
  });
}

#[test]
#[cfg(all(feature = "window", feature = "fs"))]
fn file_drag() {
  // No read grant, so the test can see that a dropped file stays unreadable
  // through the file system API.
  run(Suite {
    file: "window/file_drag_test.ts",
    flags: &["--allow-write"],
    env: &[("YUZUKO_TEST_INPUT", "1")],
    passed: 6,
  });
}

#[test]
#[cfg(all(feature = "http", feature = "socket", feature = "tcp"))]
fn serve() {
  simple("net/serve_test.ts", 24);
}

#[test]
#[cfg(all(feature = "http", feature = "tcp"))]
fn http() {
  simple("net/http_test.ts", 3);
}

#[test]
#[cfg(all(feature = "image", feature = "canvas"))]
fn image() {
  simple("image_test.ts", 5);
}

#[test]
#[cfg(all(feature = "image", feature = "canvas", feature = "fetch"))]
fn svg() {
  simple("svg_test.ts", 12);
}

#[test]
fn idle() {
  simple("idle/idle_test.ts", 1);
}

#[test]
#[cfg(feature = "fetch")]
fn intrinsics() {
  simple("host/intrinsics_test.ts", 5);
}

#[test]
fn intl() {
  simple("intl_test.ts", 1);
}

#[test]
#[cfg(feature = "fetch")]
fn progress() {
  simple("net/progress_test.ts", 5);
}

#[test]
#[cfg(all(feature = "fetch", feature = "tcp"))]
fn xhr_body() {
  simple("net/xhr_body_test.ts", 7);
}

#[test]
#[cfg(feature = "audio")]
fn proto() {
  simple("proto_test.ts", 2);
}

// A Windows runner process has no console, so `GenerateConsoleCtrlEvent`
// cannot deliver Ctrl+C or Ctrl+Break to it.
#[test]
#[cfg(all(feature = "signal", unix))]
fn signal() {
  simple("signal/signal_test.ts", 2);
}

#[test]
#[cfg(feature = "tcp")]
fn tcp() {
  simple("net/tcp_test.ts", 4);
}

#[test]
fn text_bytes() {
  simple("text_bytes/text_bytes_test.ts", 5);
}

#[test]
#[cfg(feature = "udp")]
fn udp() {
  simple("net/udp_test.ts", 2);
}

#[test]
#[cfg(feature = "window")]
fn message_ports_are_collected() {
  run(Suite {
    file: "message/message_port_test.ts",
    flags: ALL,
    env: &[("YUZUKO_TEST_INPUT", "1")],
    passed: 5,
  });
}

#[test]
#[cfg(feature = "window")]
fn wake_lock() {
  run(Suite {
    file: "window/wake_lock_test.ts",
    flags: ALL,
    env: &[("YUZUKO_TEST_WAKE_LOCK", wake_lock_state())],
    passed: 3,
  });
}

/// Whether this host grants a screen wake lock. Linux takes it through
/// logind, which a container or WSL without systemd does not run, and then
/// `request()` rejects.
#[cfg(feature = "window")]
fn wake_lock_state() -> &'static str {
  if !cfg!(target_os = "linux") {
    return "granted";
  }
  let granted = ["/usr/bin/systemd-inhibit", "/bin/systemd-inhibit"]
    .into_iter()
    .find(|path| std::path::Path::new(path).is_file())
    .is_some_and(|inhibit| {
      Command::new(inhibit)
        .args([
          "--what=idle:sleep",
          "--who=Yuzuko test",
          "--why=probe",
          "--mode=block",
          "true",
        ])
        .status()
        .is_ok_and(|status| status.success())
    });
  if granted { "granted" } else { "refused" }
}

#[test]
#[cfg(all(
  feature = "webgpu",
  feature = "codec",
  feature = "audio",
  feature = "canvas",
  feature = "fetch"
))]
fn webidl_convert() {
  simple("host/webidl_convert_test.ts", 13);
}

#[test]
#[cfg(feature = "socket")]
fn webtransport() {
  simple("net/webtransport_test.ts", 3);
}

#[test]
fn streams() {
  simple("streams/streams_test.ts", 6);
}

#[test]
#[cfg(feature = "fetch")]
fn abort_memory() {
  run(Suite {
    file: "abort/memory_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 12,
  });
}

#[test]
fn scheduler() {
  run(Suite {
    file: "scheduler/post_task_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 7,
  });
}

#[test]
#[cfg(feature = "audio")]
fn audio_running_context() {
  run(Suite {
    file: "audio/running_context_test.ts",
    flags: &["-A"],
    env: &[],
    passed: 4,
  });
}

#[test]
#[cfg(feature = "audio")]
fn audio_memory() {
  run(Suite {
    file: "audio/memory_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 13,
  });
}

#[test]
#[cfg(feature = "canvas")]
fn canvas_memory() {
  run(Suite {
    file: "canvas/canvas_memory_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 4,
  });
}

#[test]
#[cfg(all(
  feature = "audio",
  feature = "canvas",
  feature = "codec",
  feature = "fetch",
  feature = "webgl",
  feature = "webgpu",
  feature = "window"
))]
fn every_class_is_collected() {
  run(Suite {
    file: "leaks/every_class_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 2,
  });
}

#[test]
#[cfg(feature = "socket")]
fn dom_exception() {
  run(Suite {
    file: "runtime/dom_exception_test.ts",
    flags: &[],
    env: &[],
    passed: 2,
  });
}

#[test]
#[cfg(all(
  feature = "audio",
  feature = "canvas",
  feature = "fetch",
  feature = "image",
  feature = "webgl",
  feature = "webgpu"
))]
fn deep_input() {
  simple("deep_input_test.ts", 8);
}

#[test]
fn worker_failure() {
  simple("runtime/worker_failure_test.ts", 9);
}

#[test]
fn release() {
  run(Suite {
    file: "runtime/release_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 7,
  });
}

#[test]
#[cfg(feature = "fetch")]
fn stream_memory() {
  run(Suite {
    file: "streams/memory_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 38,
  });
}

#[test]
fn handle_scope() {
  run(Suite {
    file: "runtime/handle_scope_test.ts",
    flags: &["-A", "--expose-gc"],
    env: &[],
    passed: 3,
  });
}

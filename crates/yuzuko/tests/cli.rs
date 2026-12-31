mod support;

use support::Scratch;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn yuzuko(args: &[&str]) -> Output {
  Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(args)
    .output()
    .expect("spawn yuzuko")
}

fn text(bytes: &[u8]) -> String {
  String::from_utf8_lossy(bytes).into_owned()
}

fn is_lavapipe_banner(line: &str) -> bool {
  line
    .to_ascii_lowercase()
    .contains("lavapipe is not a conformant vulkan")
}

/// Mesa prints this when Linux opens lavapipe, which has no GPU.
fn without_lavapipe_banner(text: &str) -> String {
  let lines: Vec<&str> = text.lines().collect();
  if !lines.iter().copied().any(is_lavapipe_banner) {
    return text.to_string();
  }
  lines
    .into_iter()
    .filter(|line| !line.trim().is_empty() && !is_lavapipe_banner(line))
    .collect::<Vec<_>>()
    .join("\n")
}

#[test]
fn hello_prints_the_imported_greeting() {
  let output = yuzuko(&["run", "tests/run/hello.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  assert_eq!(text(&output.stdout), "hello from greeting\n");
}

#[test]
fn javascript_specifier_prefers_the_typescript_sibling() {
  let output = yuzuko(&["run", "tests/run/via_js.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  assert_eq!(text(&output.stdout), "hello from greeting\n");
}

/// `target`, `arch`, `os`, `vendor`, and the printed `env` line for this host.
fn host_build() -> (
  &'static str,
  &'static str,
  &'static str,
  &'static str,
  &'static str,
) {
  #[cfg(all(target_arch = "aarch64", target_os = "macos"))]
  {
    (
      "aarch64-apple-darwin",
      "aarch64",
      "darwin",
      "apple",
      "env-absent",
    )
  }
  #[cfg(all(target_arch = "x86_64", target_os = "macos"))]
  {
    (
      "x86_64-apple-darwin",
      "x86_64",
      "darwin",
      "apple",
      "env-absent",
    )
  }
  #[cfg(all(target_arch = "aarch64", target_os = "linux"))]
  {
    (
      "aarch64-unknown-linux-gnu",
      "aarch64",
      "linux",
      "unknown",
      "env gnu",
    )
  }
  #[cfg(all(target_arch = "x86_64", target_os = "linux"))]
  {
    (
      "x86_64-unknown-linux-gnu",
      "x86_64",
      "linux",
      "unknown",
      "env gnu",
    )
  }
  #[cfg(all(target_arch = "x86_64", target_os = "windows"))]
  {
    (
      "x86_64-pc-windows-msvc",
      "x86_64",
      "windows",
      "pc",
      "env msvc",
    )
  }
  #[cfg(not(any(
    all(target_arch = "aarch64", target_os = "macos"),
    all(target_arch = "x86_64", target_os = "macos"),
    all(target_arch = "aarch64", target_os = "linux"),
    all(target_arch = "x86_64", target_os = "linux"),
    all(target_arch = "x86_64", target_os = "windows"),
  )))]
  {
    panic!("unsupported Yuzuko.build test host");
  }
}

#[test]
fn run_does_not_install_yuzuko_test() {
  let output = yuzuko(&["run", "tests/run/typeof_yuzuko.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let (target, arch, os, vendor, env) = host_build();
  let expected = format!(
    "undefined\nundefined\nfunction\nundefined\nobject\n{target}\n{arch}\n{os}\n{vendor}\n{env}\nfalse\nTypeError\n{os}\nworker {target} {os} false\n"
  );
  assert_eq!(text(&output.stdout), expected);
}

#[test]
fn test_installs_inject_only_when_enabled() {
  let hidden = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/harness/inject_absent_test.ts"])
    .env_remove("YUZUKO_TEST_INPUT")
    .output()
    .expect("spawn yuzuko");
  assert_eq!(hidden.status.code(), Some(0), "{}", text(&hidden.stderr));
  assert!(
    text(&hidden.stdout).contains("ok | 1 passed | 0 failed | 0 ignored"),
    "{}",
    text(&hidden.stdout)
  );

  let missing = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/harness/inject_present_test.ts"])
    .env_remove("YUZUKO_TEST_INPUT")
    .output()
    .expect("spawn yuzuko");
  assert_eq!(missing.status.code(), Some(1), "{}", text(&missing.stdout));

  let shown = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/harness/inject_present_test.ts"])
    .env("YUZUKO_TEST_INPUT", "1")
    .output()
    .expect("spawn yuzuko");
  assert_eq!(shown.status.code(), Some(0), "{}", text(&shown.stderr));
  assert!(
    text(&shown.stdout).contains("ok | 1 passed | 0 failed | 0 ignored"),
    "{}",
    text(&shown.stdout)
  );

  let unexpected = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/harness/inject_absent_test.ts"])
    .env("YUZUKO_TEST_INPUT", "1")
    .output()
    .expect("spawn yuzuko");
  assert_eq!(
    unexpected.status.code(),
    Some(1),
    "{}",
    text(&unexpected.stdout)
  );
}

#[test]
fn thrown_stack_names_the_typescript_file() {
  let output = yuzuko(&["run", "tests/run/throw.ts"]);
  assert_eq!(output.status.code(), Some(1));
  let stderr = text(&output.stderr);
  assert!(stderr.contains("throw.ts"), "{stderr}");
  assert!(stderr.contains(":2"), "{stderr}");
}

#[test]
fn unhandled_rejection_exits_1() {
  let output = yuzuko(&["run", "tests/run/reject.ts"]);
  assert_eq!(output.status.code(), Some(1));
  assert!(
    text(&output.stderr).contains("nope"),
    "{}",
    text(&output.stderr)
  );
}

#[test]
fn window_examples_stay_open() {
  for (name, read) in [
    ("hello.ts", false),
    ("breakout.ts", false),
    ("paint.ts", false),
    ("clock.ts", false),
    ("webgl.ts", false),
    ("player.ts", true),
  ] {
    let path = format!("examples/{name}");
    let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
    command.current_dir(workspace()).arg("run");
    if read {
      // file: fetch does not prompt, so the grant names the sample.
      command.arg("--allow-read=examples/assets/bipbop-av1.mp4");
    }
    let mut child = command
      .arg(&path)
      .env("YUZUKO_HEADLESS", "1")
      .stdout(Stdio::piped())
      .stderr(Stdio::piped())
      .spawn()
      .unwrap_or_else(|error| panic!("spawn {name}: {error}"));
    let started = Instant::now();
    let status = loop {
      match child.try_wait() {
        Ok(Some(status)) => break Some(status),
        Ok(None) if started.elapsed() >= Duration::from_secs(2) => break None,
        Ok(None) => std::thread::sleep(Duration::from_millis(50)),
        Err(error) => panic!("{name}: {error}"),
      }
    };
    let _ = child.kill();
    let output = child
      .wait_with_output()
      .unwrap_or_else(|error| panic!("wait {name}: {error}"));
    let raw_stderr = text(&output.stderr);
    let stderr = without_lavapipe_banner(&raw_stderr);
    let stdout = text(&output.stdout);
    assert!(
      status.is_none(),
      "{name} exited {:?}\n{raw_stderr}{stdout}",
      status.and_then(|code| code.code())
    );
    assert!(
      stderr.is_empty() && stdout.is_empty(),
      "{name}\n{raw_stderr}{stdout}"
    );
  }
}

#[test]
fn lavapipe_banner_is_not_example_output() {
  let banner = concat!(
    "WARNING: lavapipe is not a conformant vulkan implementation, ",
    "testing use only.\n"
  );
  assert_eq!(without_lavapipe_banner(banner), "");
  let mesa = concat!(
    "lavapipe: warning: lavapipe is not a conformant Vulkan ",
    "implementation, testing use only."
  );
  assert_eq!(without_lavapipe_banner(&format!("\n{mesa}\n\n")), "");
  assert_eq!(
    without_lavapipe_banner(&format!("{banner}real error\n")),
    "real error"
  );
  assert_eq!(without_lavapipe_banner("real error\n"), "real error\n");
  assert_eq!(without_lavapipe_banner("\n"), "\n");
}

#[test]
fn passing_tests_exit_0() {
  let output = yuzuko(&["test", "-A", "tests/harness/pass_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ok | addition\n"), "{stdout}");
  assert!(stdout.contains("ok | step\n"), "{stdout}");
  assert!(
    stdout.contains("ok | 2 passed | 0 failed | 0 ignored\n"),
    "{stdout}"
  );
}

#[test]
fn failing_tests_exit_1_and_print_the_summary() {
  let output = yuzuko(&["test", "-A", "tests/harness/fail_test.ts"]);
  assert_eq!(output.status.code(), Some(1));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("failed | fails\n"), "{stdout}");
  assert!(
    stdout.contains("ok | 0 passed | 1 failed | 0 ignored\n"),
    "{stdout}"
  );
  assert!(text(&output.stderr).contains("expected failure"));
}

#[test]
fn ignored_tests_do_not_fail() {
  let output = yuzuko(&["test", "-A", "tests/harness/ignore_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ignored | later\n"), "{stdout}");
  assert!(stdout.contains("ok | runs\n"), "{stdout}");
  assert!(
    stdout.contains("ok | 1 passed | 0 failed | 1 ignored\n"),
    "{stdout}"
  );
}

#[test]
fn only_exits_1_after_a_passing_run() {
  let output = yuzuko(&["test", "-A", "tests/harness/only_test.ts"]);
  assert_eq!(output.status.code(), Some(1));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ignored | skipped\n"), "{stdout}");
  assert!(stdout.contains("ok | focused\n"), "{stdout}");
  assert!(
    text(&output.stderr)
      .contains("error: Test failed because the \"only\" option was used"),
    "{}",
    text(&output.stderr)
  );
}

#[test]
fn nested_test_throws_type_error() {
  let output = yuzuko(&["test", "-A", "tests/harness/nested_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  assert!(text(&output.stdout).contains("ok | nested\n"));
}

#[test]
fn filter_keeps_matching_names() {
  let output = yuzuko(&[
    "test",
    "-A",
    "tests/harness/pass_test.ts",
    "--filter",
    "addition",
  ]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ok | addition\n"), "{stdout}");
  assert!(!stdout.contains("step"), "{stdout}");
  assert!(
    stdout.contains("ok | 1 passed | 0 failed | 0 ignored\n"),
    "{stdout}"
  );
}

#[test]
fn pollution_tests_pass() {
  let output = yuzuko(&["test", "-A", "tests/host/pollution_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(
    stdout.contains("ok | 10 passed | 0 failed | 0 ignored\n"),
    "{stdout}"
  );
}

#[test]
fn text_encoder_is_a_cppgc_class() {
  let output = yuzuko(&["test", "-A", "tests/encoding/encoding_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(
    stdout.contains("ok | text encoder and decoder\n"),
    "{stdout}"
  );
}

#[test]
fn abort_signal_any_keeps_source_and_dependent_weak() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/abort/abort_test.ts"])
    .env("YUZUKO_TEST_INPUT", "1")
    .output()
    .expect("spawn yuzuko");
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(
    stdout.contains("ok | 15 passed | 0 failed | 0 ignored\n"),
    "{stdout}"
  );
}

#[test]
fn structured_clone_copies_blob_file_and_dom_exception() {
  let output = yuzuko(&["test", "-A", "tests/clone/clone_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(
    stdout
      .contains("ok | structuredClone copies Blob, File, and DOMException\n"),
    "{stdout}"
  );
}

#[test]
fn host_arrays_define_their_elements() {
  let output = yuzuko(&["test", "-A", "tests/host/array_element_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ok | 1 passed | 0 failed"), "{stdout}");
}

#[test]
fn web_crypto_passes_under_yuzuko_test() {
  let output = yuzuko(&["test", "-A", "tests/crypto/crypto_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ok | 11 passed | 0 failed"), "{stdout}");
}

#[cfg(feature = "fetch")]
#[test]
fn form_data_encodes_and_parses_multipart() {
  let output = yuzuko(&["test", "-A", "tests/form_data/form_data_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ok | 6 passed | 0 failed"), "{stdout}");
}

#[cfg(all(feature = "fetch", feature = "http"))]
#[test]
fn event_source_reconnects() {
  let output = yuzuko(&["test", "-A", "tests/net/event_source_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("ok | 2 passed | 0 failed"), "{stdout}");
}

#[test]
fn microtask_runs_before_a_timer() {
  let output = yuzuko(&["test", "-A", "tests/runtime/order_test.ts"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(
    stdout.contains("ok | microtask runs before a timer\n"),
    "{stdout}"
  );
}

#[test]
fn usage_errors_exit_2() {
  // No command starts the REPL, which ends with status 0 at stdin EOF.
  assert_eq!(yuzuko(&[]).status.code(), Some(0));
  assert_eq!(yuzuko(&["run"]).status.code(), Some(2));
  let output = yuzuko(&["wpt"]);
  assert_eq!(output.status.code(), Some(2));
  assert!(
    text(&output.stderr).contains("unknown command wpt"),
    "{}",
    text(&output.stderr)
  );
}

#[test]
fn delayed_v8_housekeeping_does_not_keep_the_process_alive() {
  let mut child = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["run", "tests/process/allocate_exit.ts"])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let start = Instant::now();
  let status = loop {
    if let Some(status) = child.try_wait().expect("poll yuzuko") {
      break status;
    }
    // A hang never exits. The limit is long enough for a loaded machine.
    if start.elapsed() > Duration::from_secs(15) {
      let _ = child.kill();
      panic!("the script finished but the process stayed alive");
    }
    std::thread::sleep(Duration::from_millis(20));
  };
  let output = child.wait_with_output().expect("yuzuko output");
  assert!(status.success(), "{}", text(&output.stderr));
  assert_eq!(text(&output.stdout).trim(), "allocated");
}

fn scratch(name: &str) -> Scratch {
  let dir = std::env::temp_dir().join(format!(
    "yuzuko-process-{}-{}-{name}",
    std::process::id(),
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .unwrap_or_default()
      .as_nanos()
  ));
  let _ = fs::remove_dir_all(&dir);
  fs::create_dir_all(&dir).unwrap();
  Scratch::new(dir)
}

fn run_deadline(
  args: &[&str],
  dir: &Path,
  env: &[(&str, &str)],
  limit: Duration,
) -> Output {
  let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
  command.current_dir(dir).args(args);
  for (key, value) in env {
    command.env(key, value);
  }
  let mut child = command
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let start = Instant::now();
  loop {
    if child.try_wait().expect("poll yuzuko").is_some() {
      return child.wait_with_output().expect("yuzuko output");
    }
    if start.elapsed() > limit {
      let _ = child.kill();
      let output = child.wait_with_output().expect("killed yuzuko");
      panic!(
        "timed out after {limit:?}\nstdout:\n{}\nstderr:\n{}",
        text(&output.stdout),
        text(&output.stderr)
      );
    }
    std::thread::sleep(Duration::from_millis(20));
  }
}

fn field<'a>(stdout: &'a str, prefix: &str) -> &'a str {
  stdout
    .lines()
    .find_map(|line| line.strip_prefix(prefix))
    .unwrap_or_else(|| panic!("missing {prefix} in {stdout}"))
}

fn same_directory(printed: &str, expected: &Path) {
  let printed = fs::canonicalize(printed)
    .unwrap_or_else(|error| panic!("canonicalize {printed}: {error}"));
  let expected = fs::canonicalize(expected).unwrap();
  assert_eq!(printed, expected);
}

#[test]
fn run_records_script_arguments() {
  let script = "tests/run/print_args.ts";
  let cases = [
    (
      &["run", script, "--", "--fullscreen", "a"][..],
      "[\"--fullscreen\",\"a\"]\nTypeError\n",
    ),
    (
      &["run", script, "--fullscreen"][..],
      "[\"--fullscreen\"]\nTypeError\n",
    ),
    (&["run", script, "--", "--"][..], "[\"--\"]\nTypeError\n"),
    (
      &["run", "--", script, "--", "x"][..],
      "[\"x\"]\nTypeError\n",
    ),
  ];
  for (args, expected) in cases {
    let output = yuzuko(args);
    assert_eq!(
      output.status.code(),
      Some(0),
      "{args:?}\n{}",
      text(&output.stderr)
    );
    assert_eq!(text(&output.stdout), expected, "{args:?}");
  }

  let missing = yuzuko(&["run", "--"]);
  assert_eq!(missing.status.code(), Some(2));
  assert!(
    text(&missing.stderr).contains("yuzuko run <entry.ts>"),
    "{}",
    text(&missing.stderr)
  );

  let dir = scratch("flag-entry");
  fs::write(
    dir.join("-entry.ts"),
    "console.log(JSON.stringify(Yuzuko.args));\n",
  )
  .unwrap();
  let ran = run_deadline(
    &["run", "--", "-entry.ts", "extra"],
    &dir,
    &[],
    Duration::from_secs(20),
  );
  assert_eq!(ran.status.code(), Some(0), "{}", text(&ran.stderr));
  assert_eq!(text(&ran.stdout), "[\"extra\"]\n");
  let rejected =
    run_deadline(&["run", "-entry.ts"], &dir, &[], Duration::from_secs(20));
  assert_eq!(rejected.status.code(), Some(2));
  assert!(
    text(&rejected.stderr).contains("unknown flag -entry.ts"),
    "{}",
    text(&rejected.stderr)
  );
}

#[test]
fn exit_returns_the_requested_status() {
  let script = "tests/process/process_exit.ts";
  let limit = Duration::from_secs(20);
  let root = workspace();
  let run = |args: &[&str]| run_deadline(args, &root, &[], limit);

  let three = run(&["run", script, "code", "3"]);
  assert_eq!(three.status.code(), Some(3), "{}", text(&three.stderr));
  assert!(
    !text(&three.stdout).contains("after"),
    "{}",
    text(&three.stdout)
  );

  let extra = run(&["run", script, "code", "2"]);
  assert_eq!(extra.status.code(), Some(2), "{}", text(&extra.stderr));
  assert!(!text(&extra.stdout).contains("after"));

  let high = run(&["run", script, "code", "255"]);
  assert_eq!(high.status.code(), Some(255), "{}", text(&high.stderr));

  for mode in ["omit", "negzero", "undef"] {
    let output = run(&["run", script, mode]);
    assert_eq!(
      output.status.code(),
      Some(0),
      "{mode}\n{}",
      text(&output.stderr)
    );
    assert!(
      !text(&output.stdout).contains("after"),
      "{mode}\n{}",
      text(&output.stdout)
    );
  }

  let caught = run(&["run", script, "catch"]);
  assert_eq!(caught.status.code(), Some(4), "{}", text(&caught.stderr));
  let stdout = text(&caught.stdout);
  assert!(!stdout.contains("caught"), "{stdout}");
  assert!(!stdout.contains("still"), "{stdout}");
  assert!(!stdout.contains("after"), "{stdout}");

  let timed = run(&["run", script, "timer"]);
  assert_eq!(timed.status.code(), Some(7), "{}", text(&timed.stderr));

  let bad = run(&["run", script, "bad"]);
  assert_eq!(bad.status.code(), Some(0), "{}", text(&bad.stderr));
  let stdout = text(&bad.stdout);
  assert!(stdout.contains("stayed\n"), "{stdout}");
  assert!(
    stdout.contains("The exit code must be an integer from 0 through 255."),
    "{stdout}"
  );
  assert!(!stdout.contains("exited"), "{stdout}");
  assert_eq!(
    stdout
      .lines()
      .filter(|line| {
        *line == "The exit code must be an integer from 0 through 255."
      })
      .count(),
    11,
    "{stdout}"
  );

  for mode in ["worker", "worker-module"] {
    let output = run(&[
      "run",
      "--allow-read=tests/process/process_exit_worker.js",
      script,
      mode,
    ]);
    assert_eq!(
      output.status.code(),
      Some(9),
      "{mode}\nstdout:\n{}\nstderr:\n{}",
      text(&output.stdout),
      text(&output.stderr)
    );
    let stdout = text(&output.stdout);
    assert!(!stdout.contains("worker-error"), "{stdout}");
    assert!(!stdout.contains("worker-message"), "{stdout}");
    assert!(!stdout.contains("worker-ran"), "{stdout}");
  }
}

#[test]
fn process_info_reads_env_and_changes_directory() {
  let script = workspace().join("tests/process/process_info.ts");
  let script = script.to_str().unwrap();
  let info = run_deadline(
    &["run", "-A", script, "info"],
    &workspace(),
    &[("YUZUKO_PROCESS_PROBE", "from-parent")],
    Duration::from_secs(20),
  );
  assert_eq!(info.status.code(), Some(0), "{}", text(&info.stderr));
  let stdout = text(&info.stdout);
  assert_eq!(field(&stdout, "probe:"), "from-parent");
  assert_eq!(field(&stdout, "missing:"), "undefined");
  assert_eq!(field(&stdout, "lengths:"), "1,2,1,1,0,0,1,0");
  assert_eq!(field(&stdout, "has:"), "true");
  assert_eq!(field(&stdout, "get:"), "round");
  assert_eq!(field(&stdout, "snap:"), "round");
  assert_eq!(field(&stdout, "after:"), "undefined");
  assert_eq!(field(&stdout, "empty:"), "\"\"");
  assert_eq!(
    field(&stdout, "empty-name:"),
    "TypeError:The name must not be empty."
  );
  assert_eq!(
    field(&stdout, "equals:"),
    "TypeError:The name must not contain `=` or NUL."
  );
  assert_eq!(
    field(&stdout, "nul-name:"),
    "TypeError:The name must not contain `=` or NUL."
  );
  assert_eq!(
    field(&stdout, "nul-value:"),
    "TypeError:The value must not contain NUL."
  );
  assert_eq!(
    field(&stdout, "name-type:"),
    "TypeError:The name must be a string."
  );
  assert_eq!(
    field(&stdout, "value-type:"),
    "TypeError:The value must be a string."
  );
  assert_eq!(field(&stdout, "ok:"), "delete-missing");
  let case = field(&stdout, "case:");
  if cfg!(windows) {
    assert_eq!(case, "CaseValue");
  } else {
    assert_eq!(case, "undefined");
  }
  assert_eq!(field(&stdout, "proto-own:"), "true");
  assert_eq!(field(&stdout, "proto-value:"), "proto-value");
  assert_eq!(field(&stdout, "proto-same:"), "true");
  assert_eq!(field(&stdout, "worker-args:"), "[\"info\"]");
  same_directory(field(&stdout, "cwd:"), &workspace());

  let dir = scratch("chdir");
  fs::create_dir_all(dir.join("nested")).unwrap();
  fs::write(dir.join("nested/note.txt"), b"noted").unwrap();
  let changed = run_deadline(
    &["run", "-A", script, "chdir"],
    &dir,
    &[],
    Duration::from_secs(20),
  );
  assert_eq!(changed.status.code(), Some(0), "{}", text(&changed.stderr));
  let stdout = text(&changed.stdout);
  same_directory(field(&stdout, "before:"), &dir);
  same_directory(field(&stdout, "nested:"), &dir.join("nested"));
  same_directory(field(&stdout, "back:"), &dir);
  same_directory(field(&stdout, "empty:"), &dir);
  same_directory(field(&stdout, "dot:"), &dir);
  assert_eq!(field(&stdout, "note:"), "noted");
  let missing_error = field(&stdout, "missing:");
  assert!(
    missing_error.starts_with("NotFound:") && missing_error.contains("chdir '"),
    "{missing_error}"
  );
  let file_error = field(&stdout, "file:");
  assert!(
    file_error.starts_with("NotADirectory:") && file_error.contains("chdir '"),
    "{file_error}"
  );
  assert_eq!(
    field(&stdout, "nul:"),
    "TypeError:The path must not contain NUL."
  );
  assert_eq!(
    field(&stdout, "https:"),
    "TypeError:The URL scheme must be file."
  );
  assert_eq!(
    field(&stdout, "type:"),
    "TypeError:The path must be a string or a file URL."
  );
  assert_eq!(field(&stdout, "ok:"), "url");
}

#[test]
fn test_records_empty_args_and_exit_skips_the_summary() {
  let listed = yuzuko(&["test", "-A", "tests/harness/process_args_test.ts"]);
  assert_eq!(listed.status.code(), Some(0), "{}", text(&listed.stderr));
  let stdout = text(&listed.stdout);
  assert!(
    stdout.contains("ok | 1 passed | 0 failed | 0 ignored"),
    "{stdout}"
  );

  let stopped = run_deadline(
    &["test", "-A", "tests/harness/exit_from_runner.ts"],
    &workspace(),
    &[],
    Duration::from_secs(20),
  );
  assert_eq!(stopped.status.code(), Some(1), "{}", text(&stopped.stderr));
  let stdout = text(&stopped.stdout);
  let stderr = text(&stopped.stderr);
  assert!(stdout.contains("failed | exit from a test"), "{stdout}");
  assert!(stdout.contains("ok | the next test still runs"), "{stdout}");
  assert!(
    stderr.contains("Test case attempted to exit with exit code: 6"),
    "{stderr}"
  );
}

#[test]
fn console_continues_after_the_reader_of_a_pipe_exits() {
  let dir = scratch("closed-pipe");
  fs::write(
    dir.join("main.ts"),
    r#"console.log("first");
await new Promise((resolve) => setTimeout(resolve, 300));
for (let index = 0; index < 100; index += 1) console.log("lost", index);
console.error("still running");
Yuzuko.exit(7);
"#,
  )
  .unwrap();
  let mut child = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(&dir)
    .args(["run", "main.ts"])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let mut first = [0; 5];
  let mut stdout = child.stdout.take().unwrap();
  stdout.read_exact(&mut first).unwrap();
  assert_eq!(&first, b"first");
  drop(stdout);
  let output = child.wait_with_output().unwrap();
  let stderr = text(&output.stderr);
  assert!(stderr.contains("still running"), "{stderr}");
  assert_eq!(output.status.code(), Some(7), "{stderr}");
}

#[test]
fn test_reporter_continues_after_the_reader_of_a_pipe_exits() {
  let dir = scratch("closed-pipe-test");
  fs::write(
    dir.join("main_test.ts"),
    r#"Yuzuko.test("first", async () => {
  console.log("first");
  await new Promise((resolve) => setTimeout(resolve, 300));
});
Yuzuko.test({ name: "skipped", ignore: true, fn() {} });
"#,
  )
  .unwrap();
  let mut child = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(&dir)
    .args(["test", "main_test.ts"])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let mut first = [0; 5];
  let mut stdout = child.stdout.take().unwrap();
  stdout.read_exact(&mut first).unwrap();
  assert_eq!(&first, b"first");
  drop(stdout);
  let output = child.wait_with_output().unwrap();
  let stderr = text(&output.stderr);
  assert_eq!(output.status.code(), Some(0), "{stderr}");
}

#[test]
fn console_inspects_url_headers_and_search_params() {
  let output = yuzuko(&["run", "tests/console/console_inspect.js"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(
    stdout.contains(
      "URL {\n  href: \"https://example.com/a\",\n  origin: \"https://example.com\",\n  protocol: \"https:\",\n  username: \"\",\n  password: \"\",\n  host: \"example.com\",\n  hostname: \"example.com\",\n  port: \"\",\n  pathname: \"/a\",\n  hash: \"\",\n  search: \"\"\n}"
    ),
    "{stdout}"
  );
  let extra = stdout
    .split("extra\n")
    .nth(1)
    .unwrap_or("")
    .split("nested\n")
    .next()
    .unwrap_or("");
  assert!(!extra.contains("extra"), "{extra}");
  assert!(!extra.contains("searchParams"), "{extra}");
  assert!(stdout.contains("https://example.com/a"), "{stdout}");
  assert!(
    stdout.contains("Headers { a: \"3\", b: \"1, 3\", m: \"2\", z: \"1\" }"),
    "{stdout}"
  );
  assert!(
    stdout
      .contains("Headers { \"content-type\": \"text/plain\", \"x-a\": \"1\" }"),
    "{stdout}"
  );
  assert!(stdout.contains("Headers {}"), "{stdout}");
  assert!(
    stdout.contains("URLSearchParams { \"a\" => \"1\", \"b\" => \"2\" }"),
    "{stdout}"
  );
  assert!(
    stdout.contains(
      "URLSearchParams {\n  \"a\" => \"1\",\n  \"b\" => \"2\",\n  \"c\" => \"3\",\n  \"d\" => \"4\",\n  \"e\" => \"5\",\n  \"f\" => \"6\",\n  \"g\" => \"7\",\n  \"h\" => \"8\" }"
    ),
    "{stdout}"
  );
  assert!(
    stdout.contains("URLSearchParams { \"z\" => \"1\", \"a\" => \"2\" }"),
    "{stdout}"
  );
  assert!(stdout.contains("URLSearchParams {}"), "{stdout}");
  assert!(stdout.contains("MyURL {"), "{stdout}");
  assert!(stdout.contains("MyHeaders { a: \"1\" }"), "{stdout}");
  assert!(stdout.contains("MyParams { \"a\" => \"1\" }"), "{stdout}");
  assert!(
    stdout.contains("\n0\n") || stdout.ends_with("0\n"),
    "{stdout}"
  );
  assert!(!stdout.contains("Symbol("), "{stdout}");
  assert!(!stdout.contains("hook"), "{stdout}");
  let brand_url = stdout
    .split("brand-url\n")
    .nth(1)
    .unwrap_or("")
    .split("brand-null\n")
    .next()
    .unwrap_or("");
  assert!(
    brand_url.contains("href: \"https://example.com/a\""),
    "{brand_url}"
  );
  let brand_null = stdout
    .split("brand-null\n")
    .nth(1)
    .unwrap_or("")
    .split("brand-impostor\n")
    .next()
    .unwrap_or("");
  assert!(brand_null.contains("URL {"), "{brand_null}");
  assert!(brand_null.contains("href:"), "{brand_null}");
  let impostor = stdout.split("brand-impostor\n").nth(1).unwrap_or("");
  assert!(!impostor.contains("https://example.com"), "{impostor}");
}

fn section<'a>(text: &'a str, name: &str) -> &'a str {
  let marker = format!("MARK {name}\n");
  let rest = text.split(&marker).nth(1).unwrap_or("");
  rest.split("\nMARK ").next().unwrap_or(rest)
}

#[test]
fn console_inspects_host_instances() {
  let output = yuzuko(&["run", "tests/console/console_instances.js"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  let controller = section(&stdout, "controller");
  assert!(
    controller.contains(
      "AbortController {\n  signal: AbortSignal { aborted: false, reason: undefined, onabort: null }\n}"
    ),
    "{controller}"
  );
  let stopped = section(&stdout, "stopped");
  assert!(stopped.contains("aborted: true"), "{stopped}");
  assert!(stopped.contains("reason: \"stop\""), "{stopped}");
  assert!(stopped.contains("onabort: null"), "{stopped}");
  let subclass = section(&stdout, "subclass");
  assert!(subclass.contains("MyController {"), "{subclass}");
  assert!(subclass.contains("signal:"), "{subclass}");
  assert!(subclass.contains("more: 7"), "{subclass}");
  assert!(!subclass.contains("extra"), "{subclass}");
  let cycle = section(&stdout, "cycle");
  assert!(cycle.contains("<ref *1>"), "{cycle}");
  assert!(cycle.contains("[Circular *1]"), "{cycle}");
  assert!(cycle.contains("aborted: true"), "{cycle}");
  let prototype = section(&stdout, "prototype");
  assert!(prototype.contains("AbortController {"), "{prototype}");
  assert!(prototype.contains("signal: [Getter]"), "{prototype}");
  assert!(!prototype.contains("aborted:"), "{prototype}");
  let unbound = section(&stdout, "unbound");
  assert!(unbound.contains("signal: [Getter]"), "{unbound}");
  assert!(!unbound.contains("AbortSignal {"), "{unbound}");
  let event = section(&stdout, "event");
  assert!(event.contains("bubbles: true"), "{event}");
  assert!(event.contains("type: \"go\""), "{event}");
  assert!(event.contains("cancelable: false"), "{event}");
  assert!(
    event.find("bubbles:").unwrap() < event.find("type:").unwrap(),
    "{event}"
  );
  let custom = section(&stdout, "custom");
  assert!(custom.contains("detail: \"x\""), "{custom}");
  let myevent = section(&stdout, "myevent");
  assert!(myevent.contains("MyEvent {"), "{myevent}");
  assert!(myevent.contains("more: 3"), "{myevent}");
  assert!(!myevent.contains("extra"), "{myevent}");
  let message = section(&stdout, "message");
  assert!(message.contains("data: \"hi\""), "{message}");
  assert!(
    message.contains("origin: \"https://example.com\""),
    "{message}"
  );
  assert!(message.contains("lastEventId: \"1\""), "{message}");
  assert!(message.contains("source: null"), "{message}");
  assert!(message.contains("ports: []"), "{message}");
  let close = section(&stdout, "close");
  assert!(close.contains("wasClean: true"), "{close}");
  assert!(close.contains("code: 1000"), "{close}");
  assert!(close.contains("reason: \"bye\""), "{close}");
  let progress = section(&stdout, "progress");
  assert!(progress.contains("lengthComputable: true"), "{progress}");
  assert!(progress.contains("loaded: 3"), "{progress}");
  assert!(progress.contains("total: 8"), "{progress}");
  let pointer = section(&stdout, "pointer");
  assert!(pointer.contains("clientX: 4"), "{pointer}");
  assert!(pointer.contains("pointerId: 7"), "{pointer}");
  assert!(pointer.contains("bubbles: true"), "{pointer}");
  assert!(
    pointer.find("bubbles:").unwrap() < pointer.find("clientX:").unwrap(),
    "{pointer}"
  );
  assert_eq!(
    section(&stdout, "blob").trim(),
    "Blob { size: 2, type: \"text/plain\" }"
  );
  let dom_exception = section(&stdout, "dom-exception");
  assert!(
    dom_exception.contains("NotFoundError: boom"),
    "{dom_exception}"
  );
  // `name` and `message` come from the prototype, which this one has not.
  let dom_null = section(&stdout, "dom-null");
  assert!(dom_null.contains("console_instances.js"), "{dom_null}");
  let error_impostor = section(&stdout, "error-impostor");
  assert!(error_impostor.starts_with("Error {"), "{error_impostor}");
  assert!(!error_impostor.contains(" at "), "{error_impostor}");
  let file = section(&stdout, "file");
  assert!(file.contains("name: \"a.txt\""), "{file}");
  assert!(file.contains("lastModified:"), "{file}");
  assert!(file.contains("size: 2"), "{file}");
  assert!(file.contains("type: \"text/plain\""), "{file}");
  let myfile = section(&stdout, "myfile");
  assert!(myfile.contains("MyFile {"), "{myfile}");
  assert!(myfile.contains("more: 5"), "{myfile}");
  assert!(myfile.contains("name: \"a.txt\""), "{myfile}");
  assert!(myfile.contains("lastModified:"), "{myfile}");
  assert!(!myfile.contains("extra"), "{myfile}");
  assert_eq!(
    section(&stdout, "encoder").trim(),
    "TextEncoder { encoding: \"utf-8\" }"
  );
  assert_eq!(
    section(&stdout, "decoder").trim(),
    "TextDecoder { encoding: \"utf-8\", fatal: false, ignoreBOM: false }"
  );
  let request = section(&stdout, "request");
  assert!(request.contains("method: \"GET\""), "{request}");
  assert!(request.contains("bodyUsed: false"), "{request}");
  assert!(request.contains("redirect: \"follow\""), "{request}");
  assert!(request.contains("https://example.com"), "{request}");
  assert!(request.contains("Headers"), "{request}");
  assert!(request.contains("cache: \"default\""), "{request}");
  assert!(request.contains("duplex: \"half\""), "{request}");
  assert!(request.contains("signal: AbortSignal {"), "{request}");
  assert!(request.contains("body: null"), "{request}");
  let response = section(&stdout, "response");
  assert!(response.contains("status: 200"), "{response}");
  assert!(response.contains("ok: true"), "{response}");
  assert!(response.contains("ReadableStream {"), "{response}");
  assert!(response.contains("locked: false"), "{response}");
  assert!(response.contains("type: \"default\""), "{response}");
  assert_eq!(section(&stdout, "target").trim(), "EventTarget { a: 1 }");
  assert!(
    section(&stdout, "performance").contains("timeOrigin:"),
    "{stdout}"
  );
  let channel = section(&stdout, "channel");
  assert!(channel.contains("port1:"), "{channel}");
  assert!(channel.contains("port2:"), "{channel}");
  assert!(channel.contains("MessagePort {"), "{channel}");
  assert!(channel.contains("onmessage: null"), "{channel}");
  let reader = section(&stdout, "reader");
  assert!(reader.contains("readyState: 0"), "{reader}");
  assert!(reader.contains("result: null"), "{reader}");
  assert!(reader.contains("error: null"), "{reader}");
  assert_eq!(
    section(&stdout, "point").trim(),
    "DOMPoint { x: 1, y: 2, z: 3, w: 4 }"
  );
  let exception = section(&stdout, "exception");
  assert!(exception.contains("NotFoundError: boom"), "{exception}");
  assert!(!exception.contains("DOMException {"), "{exception}");
  let shadow = section(&stdout, "shadow");
  assert!(shadow.contains("signal: [Getter]"), "{shadow}");
  assert!(
    shadow.contains("\n0\n") || shadow.trim_end().ends_with("\n0"),
    "{shadow}"
  );
  let hook = section(&stdout, "hook");
  assert!(hook.contains("AbortSignal {"), "{hook}");
  assert!(!hook.contains("hook"), "{hook}");
  assert!(
    hook.contains("\n0\n") || hook.trim_end().ends_with("\n0"),
    "{hook}"
  );
  let deep = section(&stdout, "deep");
  assert!(deep.contains("AbortSignal {"), "{deep}");
  let deeper = section(&stdout, "deeper");
  assert!(deeper.contains("[Object]"), "{deeper}");
  assert!(!deeper.contains("AbortSignal"), "{deeper}");
}

const WATCH_MAIN: &str = r#"import { stamp } from "./stamp.ts";
const lives = (globalThis.lives ?? 0) + 1;
globalThis.lives = lives;
const url = import.meta.url;
const urlOk = url.includes("main.ts") && !url.includes("?");
console.log(`live ${lives} stamp ${stamp} url ${urlOk}`);
"#;

fn stamp_source(value: u32) -> String {
  // The marker changes the length so a coarse mtime still counts as a change.
  let mark = "x".repeat(value as usize);
  format!("export const stamp = {value}; // {mark}\n")
}

fn write_watch_app(dir: &Path, stamp: u32) {
  fs::write(dir.join("stamp.ts"), stamp_source(stamp)).unwrap();
  fs::write(dir.join("main.ts"), WATCH_MAIN).unwrap();
}

fn replace_file(path: &Path, body: &str) {
  let tmp = path.with_extension("tmp");
  fs::write(&tmp, body).unwrap();
  fs::rename(&tmp, path).unwrap();
}

struct WatchedChild {
  child: Child,
  stdout: Arc<Mutex<String>>,
  stderr: Arc<Mutex<String>>,
}

impl WatchedChild {
  fn spawn(args: &[&str], dir: &Path) -> Self {
    Self::spawn_env(args, dir, &[])
  }

  fn spawn_env(args: &[&str], dir: &Path, env: &[(&str, &str)]) -> Self {
    let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
    command
      .current_dir(dir)
      .args(args)
      .env("YUZUKO_HEADLESS", "1")
      .stdout(Stdio::piped())
      .stderr(Stdio::piped());
    for (key, value) in env {
      command.env(key, value);
    }
    let mut child = command.spawn().expect("spawn yuzuko");
    let stdout = Arc::new(Mutex::new(String::new()));
    let stderr = Arc::new(Mutex::new(String::new()));
    let out = child.stdout.take().expect("stdout");
    let err = child.stderr.take().expect("stderr");
    let out_buf = Arc::clone(&stdout);
    let err_buf = Arc::clone(&stderr);
    thread::spawn(move || drain(out, out_buf));
    thread::spawn(move || drain(err, err_buf));
    Self {
      child,
      stdout,
      stderr,
    }
  }

  fn wait_stdout(&self, needle: &str, limit: Duration) -> String {
    wait_text(&self.stdout, &self.stderr, needle, limit)
  }

  fn wait_stderr(&self, needle: &str, limit: Duration) -> String {
    wait_text(&self.stderr, &self.stdout, needle, limit)
  }
}

impl Drop for WatchedChild {
  fn drop(&mut self) {
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}

fn drain(mut pipe: impl Read, into: Arc<Mutex<String>>) {
  let mut buf = [0; 512];
  loop {
    match pipe.read(&mut buf) {
      Ok(0) | Err(_) => break,
      Ok(n) => {
        let text = String::from_utf8_lossy(&buf[..n]);
        into.lock().expect("watch output").push_str(&text);
      }
    }
  }
}

fn wait_text(
  primary: &Mutex<String>,
  other: &Mutex<String>,
  needle: &str,
  limit: Duration,
) -> String {
  let start = Instant::now();
  loop {
    let text = primary.lock().expect("watch output").clone();
    if text.contains(needle) {
      return text;
    }
    if start.elapsed() > limit {
      let other = other.lock().expect("watch output").clone();
      panic!(
        "timed out after {limit:?} waiting for {needle:?}\n--- primary ---\n{text}\n--- other ---\n{other}"
      );
    }
    thread::sleep(Duration::from_millis(20));
  }
}

#[test]
fn watch_restarts_in_a_new_realm() {
  let dir = scratch("watch-restart");
  write_watch_app(&dir, 1);
  let child = WatchedChild::spawn(&["run", "--watch", "main.ts"], &dir);
  let limit = Duration::from_secs(40);
  child.wait_stdout("live 1 stamp 1 url true", limit);
  replace_file(&dir.join("stamp.ts"), &stamp_source(2));
  let stdout = child.wait_stdout("live 1 stamp 2 url true", limit);
  assert!(
    !stdout.contains("live 2"),
    "a restart must not keep globalThis\n{stdout}"
  );
  let stderr = child.stderr.lock().expect("stderr").clone();
  assert!(stderr.contains("Watcher Process started."), "{stderr}");
  assert!(
    stderr.contains("Watcher Restarting! File change detected:"),
    "{stderr}"
  );
  assert!(stderr.contains("stamp.ts"), "{stderr}");
}

#[test]
fn watch_hmr_keeps_the_realm_and_the_module_url() {
  let dir = scratch("watch-hmr");
  write_watch_app(&dir, 1);
  let child = WatchedChild::spawn(
    &["run", "--watch-hmr", "--no-clear-screen", "main.ts"],
    &dir,
  );
  let limit = Duration::from_secs(40);
  child.wait_stdout("live 1 stamp 1 url true", limit);
  replace_file(&dir.join("stamp.ts"), &stamp_source(2));
  let stdout = child.wait_stdout("live 2 stamp 2 url true", limit);
  assert!(
    !stdout.contains("live 3"),
    "one reload increments the realm once\n{stdout}"
  );
  // `HMR Reloaded` is printed after the reloaded module's stdout.
  let stderr = child.wait_stderr("HMR Reloaded", limit);
  assert!(stderr.contains("HMR Process started."), "{stderr}");
  assert!(stderr.contains("stamp.ts"), "{stderr}");
  assert!(
    !stderr.contains("\u{1b}[2J"),
    "a pipe must not be cleared\n{stderr}"
  );
}

const WATCH_HOLD: &str = r#"import { stamp } from "./stamp.ts";
const lives = (globalThis.lives ?? 0) + 1;
globalThis.lives = lives;
const hold = (globalThis.hold ??= {});
const win = (hold.win ??= new Yuzuko.Window({ width: 320, height: 240 }));
const ctx = (hold.ctx ??= new AudioContext());
if (!hold.tone) {
  const osc = ctx.createOscillator();
  osc.connect(ctx.destination);
  osc.start();
  hold.tone = true;
}
const previousWin = globalThis.readWin ?? (() => false);
const orphan = new Yuzuko.Window({ width: 180, height: 180 });
globalThis.readWin = () => orphan.visible;
const previousCtx = globalThis.readCtx ?? (() => "none");
const fresh = new AudioContext();
globalThis.readCtx = () => fresh.state;
setTimeout(() => {
  const t0 = ctx.currentTime;
  setTimeout(() => {
    const moved = ctx.currentTime > t0 ? 1 : 0;
    console.log(
      `hold ${lives} ${stamp} ${win.visible} ${win.innerWidth} ${ctx.state} ${previousWin()} ${orphan.visible} ${previousCtx()} ${fresh.state} ${moved}`,
    );
  }, 200);
}, 0);
"#;

#[test]
fn watch_hmr_keeps_a_window_and_a_playing_context() {
  let dir = scratch("watch-hmr-hold");
  fs::write(dir.join("stamp.ts"), stamp_source(1)).unwrap();
  fs::write(dir.join("main.ts"), WATCH_HOLD).unwrap();
  let child = WatchedChild::spawn_env(
    &["run", "--watch-hmr", "--no-clear-screen", "main.ts"],
    &dir,
    &[("YUZUKO_AUDIO_TIMER", "1")],
  );
  let limit = Duration::from_secs(40);
  let first = "hold 1 1 true 320 running false true none running 1";
  child.wait_stdout(first, limit);
  replace_file(&dir.join("stamp.ts"), &stamp_source(2));
  let second = "hold 2 2 true 320 running false true closed running 1";
  let stdout = child.wait_stdout(second, limit);
  assert!(
    stdout.contains(first),
    "the first graph must keep the window and the context\n{stdout}"
  );
  let stderr = child.wait_stderr("HMR Reloaded", limit);
  assert!(stderr.contains("stamp.ts"), "{stderr}");
}

const WATCH_SHELL_MAIN: &str = r#"import { win, ctx, builtCount } from "./shell.ts";
import { stamp } from "./stamp.ts";
const lives = (globalThis.lives ?? 0) + 1;
globalThis.lives = lives;
setTimeout(() => {
  const t0 = ctx.currentTime;
  setTimeout(() => {
    const moved = ctx.currentTime > t0 ? 1 : 0;
    console.log(
      `shell ${builtCount()} ${lives} ${stamp} ${win.visible} ${win.innerWidth} ${ctx.state} ${moved}`,
    );
  }, 200);
}, 0);
"#;

fn shell_source(mark: usize) -> String {
  let mark = "x".repeat(mark);
  format!(
    r#"let built = 0;
export const win = new Yuzuko.Window({{ width: 320, height: 240 }});
export const ctx = new AudioContext();
const osc = ctx.createOscillator();
osc.connect(ctx.destination);
osc.start();
export function builtCount() {{
  built += 1;
  return built;
}}
// {mark}
"#
  )
}

#[test]
fn watch_hmr_keeps_a_shell_module() {
  let dir = scratch("watch-hmr-shell");
  fs::write(dir.join("stamp.ts"), stamp_source(1)).unwrap();
  fs::write(dir.join("shell.ts"), shell_source(1)).unwrap();
  fs::write(dir.join("main.ts"), WATCH_SHELL_MAIN).unwrap();
  let child = WatchedChild::spawn_env(
    &["run", "--watch-hmr", "--no-clear-screen", "main.ts"],
    &dir,
    &[("YUZUKO_AUDIO_TIMER", "1")],
  );
  let limit = Duration::from_secs(40);
  let first = "shell 1 1 1 true 320 running 1";
  child.wait_stdout(first, limit);
  replace_file(&dir.join("stamp.ts"), &stamp_source(2));
  let second = "shell 2 2 2 true 320 running 1";
  let stdout = child.wait_stdout(second, limit);
  assert_eq!(
    stdout.matches(second).count(),
    1,
    "editing stamp.ts must re-evaluate main and leave shell running\n{stdout}"
  );
  replace_file(&dir.join("shell.ts"), &shell_source(8));
  let third = "shell 1 3 2 true 320 running 1";
  let stdout = child.wait_stdout(third, limit);
  assert!(
    stdout.contains(first) && stdout.contains(second),
    "the shell must have stayed through the stamp edit\n{stdout}"
  );
  // The shell reload is printed before this stdout line. Wait until the
  // reader thread has copied it.
  let stderr = child.wait_stderr("shell.ts", limit);
  assert!(stderr.contains("HMR Reloaded"), "{stderr}");
  assert!(stderr.contains("stamp.ts"), "{stderr}");
}

#[test]
fn watch_recovers_after_a_compile_error() {
  recover_after_compile_error(
    "--watch",
    "Watcher Process failed",
    "live 1 stamp 3 url true",
    &["live 2", "stamp 2"],
  );
}

#[test]
fn watch_hmr_recovers_after_a_compile_error() {
  recover_after_compile_error(
    "--watch-hmr",
    "HMR failed to reload",
    "live 2 stamp 3 url true",
    &["live 3", "stamp 2"],
  );
}

fn recover_after_compile_error(
  flag: &str,
  failed: &str,
  recovered: &str,
  absent: &[&str],
) {
  let dir = scratch(&flag.replace("--", ""));
  write_watch_app(&dir, 1);
  let child = WatchedChild::spawn(&["run", flag, "main.ts"], &dir);
  let limit = Duration::from_secs(40);
  child.wait_stdout("live 1 stamp 1 url true", limit);
  // The restart line names stamp.ts before compile. Wait for the status
  // that is printed after the error, once the process is waiting again.
  replace_file(&dir.join("stamp.ts"), "export const stamp = ;\n");
  let stderr = child.wait_stderr(failed, limit);
  assert!(
    stderr.contains("stamp.ts"),
    "the compile error should name the file\n{stderr}"
  );
  replace_file(&dir.join("stamp.ts"), &stamp_source(3));
  let stdout = child.wait_stdout(recovered, limit);
  for line in absent {
    assert!(!stdout.contains(line), "{line} in\n{stdout}");
  }
}

#[test]
fn watch_flags_exit_2() {
  let both = yuzuko(&["run", "--watch", "--watch-hmr", "tests/run/hello.ts"]);
  assert_eq!(both.status.code(), Some(2));
  assert!(
    text(&both.stderr).contains("--watch and --watch-hmr cannot be combined"),
    "{}",
    text(&both.stderr)
  );

  let clear = yuzuko(&["run", "--no-clear-screen", "tests/run/hello.ts"]);
  assert_eq!(clear.status.code(), Some(2));
  assert!(
    text(&clear.stderr)
      .contains("--no-clear-screen requires --watch or --watch-hmr"),
    "{}",
    text(&clear.stderr)
  );

  let missing = yuzuko(&["run", "--watch", "tests/run/missing-entry.ts"]);
  assert_eq!(missing.status.code(), Some(2));
  assert!(
    text(&missing.stderr).contains("cannot open entry"),
    "{}",
    text(&missing.stderr)
  );

  let help = yuzuko(&["--help"]);
  assert_eq!(help.status.code(), Some(0));
  let stderr = text(&help.stderr);
  assert!(stderr.contains("yuzuko run <entry.ts>"), "{stderr}");
  assert!(
    stderr.contains("yuzuko run --watch [--no-clear-screen]"),
    "{stderr}"
  );
  assert!(stderr.contains("--watch-hmr"), "{stderr}");
}

#[test]
fn a_stopped_callback_reports_no_error() {
  let dir = scratch("stopped-callback");
  fs::write(dir.join("spin.js"), "setTimeout(() => { for (;;) {} });\n")
    .unwrap();
  let cases = [
    "setTimeout(() => Yuzuko.exit(0));",
    "queueMicrotask(() => Yuzuko.exit(0));",
    "requestIdleCallback(() => Yuzuko.exit(0));",
    r#"addEventListener("x", () => Yuzuko.exit(0));
setTimeout(() => dispatchEvent(new Event("x")));"#,
    r#"addEventListener("error", () => Yuzuko.exit(0));
setTimeout(() => { throw new Error("handled"); });"#,
    r#"const worker = new Worker(import.meta.resolve("./spin.js"), {
  type: "module",
});
setTimeout(() => worker.terminate(), 500);"#,
  ];
  for source in cases {
    fs::write(dir.join("main.js"), source).unwrap();
    let limit = Duration::from_secs(30);
    let output = run_deadline(&["run", "-A", "main.js"], &dir, &[], limit);
    let stdout = text(&output.stdout);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{source}\n{stderr}");
    assert_eq!(stdout, "", "{source}");
    assert_eq!(stderr, "", "{source}");
  }
}

#[test]
fn watch_exit_ends_the_session() {
  let dir = scratch("watch-exit");
  fs::write(dir.join("main.ts"), "Yuzuko.exit(4);\n").unwrap();
  let limit = Duration::from_secs(30);
  for flag in ["--watch", "--watch-hmr"] {
    let output = run_deadline(&["run", flag, "main.ts"], &dir, &[], limit);
    assert_eq!(
      output.status.code(),
      Some(4),
      "{flag}\n{}",
      text(&output.stderr)
    );
  }
}

#[test]
fn watch_after_the_entry_is_a_script_argument() {
  let output = run_deadline(
    &["run", "tests/run/print_args.ts", "--watch"],
    &workspace(),
    &[],
    Duration::from_secs(30),
  );
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  assert_eq!(text(&output.stdout), "[\"--watch\"]\nTypeError\n");
}

/// A collection while the isolate is being disposed used to call a weak
/// handle that was already freed. It also posted a sweeping task that the main
/// thread ran against the worker's heap, which host objects left behind made
/// likely.
#[test]
fn a_collection_during_teardown_does_not_crash() {
  let dir = std::env::temp_dir()
    .join(format!("yuzuko-teardown-gc-{}", std::process::id()));
  let _ = fs::remove_dir_all(&dir);
  fs::create_dir_all(&dir).unwrap();
  fs::write(
    dir.join("worker.js"),
    "for (let i = 0; i < 2000; i++) { new EventTarget(); new AbortController(); }\n\
     postMessage(1);\n",
  )
  .unwrap();
  let main = dir.join("main.js");
  fs::write(
    &main,
    "const worker = new Worker(new URL('./worker.js', import.meta.url));\n\
     await new Promise((resolve) => { worker.onmessage = resolve; });\n\
     worker.terminate();\n\
     console.log('done');\n",
  )
  .unwrap();
  // The sweeping task races the worker's disposal, so one run can miss it.
  for _ in 0..5 {
    let output = yuzuko(&[
      "run",
      "--max-semi-space-size=1",
      "--stress-compaction",
      "-A",
      main.to_str().unwrap(),
    ]);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(text(&output.stdout), "done\n", "{stderr}");
  }
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unknown_flags_go_to_v8() {
  let dir = std::env::temp_dir()
    .join(format!("yuzuko-v8-flags-{}", std::process::id()));
  let _ = fs::remove_dir_all(&dir);
  fs::create_dir_all(&dir).unwrap();
  let write = |name: &str, source: &str| {
    let path = dir.join(name);
    fs::write(&path, source).unwrap();
    path.to_str().unwrap().to_string()
  };
  write("worker.js", "postMessage(typeof gc);\n");
  let main = write(
    "main.js",
    "const worker = new Worker(new URL('./worker.js', import.meta.url));\n\
     const seen = await new Promise((resolve) => { worker.onmessage = (e) => resolve(e.data); });\n\
     worker.terminate();\n\
     console.log(typeof gc, seen, Yuzuko.args.length);\n",
  );
  let plain = yuzuko(&["run", "-A", &main]);
  assert_eq!(text(&plain.stdout), "undefined undefined 0\n");
  for flag in ["--expose-gc", "--expose_gc"] {
    let exposed = yuzuko(&["run", flag, "-A", &main]);
    let stderr = text(&exposed.stderr);
    assert_eq!(text(&exposed.stdout), "function function 0\n", "{stderr}");
  }
  let late = yuzuko(&["run", "-A", &main, "--expose-gc"]);
  assert_eq!(text(&late.stdout), "undefined undefined 1\n");

  let stack = write(
    "stack.js",
    "const f = () => new Error('x').stack.split('\\n').length;\nconsole.log((() => f())());\n",
  );
  let limited = yuzuko(&["run", "--stack-trace-limit=1", &stack]);
  assert_eq!(text(&limited.stdout), "2\n", "{}", text(&limited.stderr));

  // The command line wins over the flags this runtime sets.
  let buffer = write(
    "buffer.js",
    "console.log(typeof ArrayBuffer.prototype.transferToImmutable);\n",
  );
  let on = yuzuko(&["run", &buffer]);
  assert_eq!(text(&on.stdout), "function\n");
  let off = yuzuko(&["run", "--no-js-immutable-arraybuffer", &buffer]);
  assert_eq!(text(&off.stdout), "undefined\n", "{}", text(&off.stderr));

  let tests = write(
    "gc_test.js",
    "Yuzuko.test('gc', () => { if (typeof gc !== 'function') throw 1; });\n",
  );
  let tested = yuzuko(&["test", "--expose-gc", &tests]);
  assert_eq!(tested.status.code(), Some(0), "{}", text(&tested.stderr));
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_flag_v8_does_not_have_exits_2() {
  for flag in [
    "--not-a-flag",
    "--not-a-flag=1",
    "--help",
    "--stack-trace-limit",
    "--stack-trace-limit=x",
  ] {
    let run = yuzuko(&["run", flag, "tests/run/hello.ts"]);
    assert_eq!(run.status.code(), Some(2), "{flag} {}", text(&run.stdout));
    assert!(
      text(&run.stderr).contains(&format!("unknown flag {flag}")),
      "{flag} {}",
      text(&run.stderr)
    );
  }
  let test = yuzuko(&["test", "--not-a-flag"]);
  assert_eq!(test.status.code(), Some(2));
  let package = yuzuko(&["package", "--expose-gc", "tests/run/hello.ts"]);
  assert_eq!(package.status.code(), Some(2));
}

#[test]
fn v8_options_lists_the_flags() {
  let output = yuzuko(&["--v8-options"]);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  let stdout = text(&output.stdout);
  assert!(stdout.contains("--max-old-space-size"), "{stdout}");
}

/// V8 aborts on one 32 GiB step of external memory unless that check is off.
/// The pages stay untouched, and a host that refuses the size throws.
#[test]
fn a_large_array_buffer_does_not_abort() {
  let path = std::env::temp_dir()
    .join(format!("yuzuko-large-buffer-{}.js", std::process::id()));
  fs::write(
    &path,
    "try {\n  new ArrayBuffer(65 * 2 ** 30);\n} catch (error) {\n  \
     if (!(error instanceof RangeError)) throw error;\n}\nconsole.log('alive');\n",
  )
  .unwrap();
  let output = yuzuko(&["run", path.to_str().unwrap()]);
  assert_eq!(text(&output.stdout), "alive\n", "{}", text(&output.stderr));
  let _ = fs::remove_file(&path);
}

#[test]
fn yuzuko_test_retries_repeats_and_relaxes_its_checks() {
  let output = yuzuko(&["test", "-A", "tests/harness/options_test.ts"]);
  let stdout = String::from_utf8_lossy(&output.stdout);
  for line in [
    "retrying | retried (attempt 1 failed)",
    "ok | retried",
    "ok | repeated",
    "ok | counted",
    "retrying | out of attempts (attempt 1 failed)",
    "failed | out of attempts",
    "ok | a timer is left",
  ] {
    assert!(stdout.contains(line), "{line}: {stdout}");
  }
  assert_eq!(output.status.code(), Some(7), "{stdout}");
}

use std::path::PathBuf;
use std::process::Command;

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn dedicated_workers_pass_under_yuzuko_test() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/worker_test.ts"])
    .env_remove("YUZUKO_HEADLESS")
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  println!("{stdout}");
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  assert!(stdout.contains("ok | "), "{stdout}\n{stderr}");
  assert!(stdout.contains("0 failed"), "{stdout}\n{stderr}");
}

#[test]
fn worker_from_module_source() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/source/source_test.ts"])
    .env_remove("YUZUKO_HEADLESS")
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  println!("{stdout}");
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  assert!(stdout.contains("ok | "), "{stdout}\n{stderr}");
  assert!(stdout.contains("0 failed"), "{stdout}\n{stderr}");
}

#[test]
fn module_worker_defers_evaluation() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/defer/defer_worker_test.ts"])
    .env_remove("YUZUKO_HEADLESS")
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  println!("{stdout}");
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  assert!(stdout.contains("ok | "), "{stdout}\n{stderr}");
  assert!(stdout.contains("0 failed"), "{stdout}\n{stderr}");
}

#[test]
fn terminating_a_starting_worker_does_not_panic() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["run", "-A", "tests/runtime/terminate_startup.js"])
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  assert!(stdout.contains("done"), "{stdout}\n{stderr}");
  assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn terminating_an_endlessly_piping_worker_stops_it() {
  let mut child = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["run", "-A", "tests/runtime/terminate_pipe.js"])
    .spawn()
    .expect("spawn yuzuko");
  // A worker that ignores `terminate()` is never joined, so the exit hangs.
  let started = std::time::Instant::now();
  let status = loop {
    if let Some(status) = child.try_wait().expect("wait") {
      break status;
    }
    if started.elapsed() > std::time::Duration::from_secs(120) {
      let _ = child.kill();
      panic!("yuzuko did not exit");
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
  };
  assert!(status.success(), "{status}");
}

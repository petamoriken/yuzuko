use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn webgl_pixels_pass_under_yuzuko_test() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "tests/webgl_test.ts"])
    .env_remove("YUZUKO_HEADLESS")
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  assert!(
    stdout.contains("ok | 72 passed | 0 failed"),
    "{stdout}\n{stderr}"
  );
}

#[test]
fn webgl_objects_are_freed() {
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace())
    .args(["test", "-A", "--expose-gc", "tests/webgl_memory_test.ts"])
    .env_remove("YUZUKO_HEADLESS")
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert_eq!(output.status.code(), Some(0), "{stdout}\n{stderr}");
  assert!(
    stdout.contains("ok | 2 passed | 0 failed"),
    "{stdout}\n{stderr}"
  );
}

#[test]
fn webgl_presents_on_the_window() {
  let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
  command
    .current_dir(workspace())
    .args(["run", "tests/gpu/show_webgl.ts"])
    .env_remove("YUZUKO_HEADLESS")
    .env_remove("YUZUKO_SKIP_GPU")
    .env_remove("YUZUKO_CANVAS")
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
  let mut child = command.spawn().expect("spawn yuzuko");
  let start = Instant::now();
  let status = loop {
    if let Some(status) = child.try_wait().expect("poll window") {
      break status;
    }
    if start.elapsed() > Duration::from_secs(20) {
      let _ = child.kill();
      panic!("WebGL window did not close");
    }
    std::thread::sleep(Duration::from_millis(30));
  };
  let output = child.wait_with_output().expect("window output");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(status.success(), "{stderr}\n{stdout}");
  assert!(stdout.contains("presented\n"), "{stdout}\n{stderr}");
  assert!(stdout.contains("window-closed\n"), "{stdout}");
  assert!(!stdout.contains("draw-failed"), "{stdout}\n{stderr}");
}

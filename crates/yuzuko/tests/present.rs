use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn workspace() -> PathBuf {
  PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn gate() -> std::sync::MutexGuard<'static, ()> {
  static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

fn launch(
  script: &str,
  env: &[(&str, &str)],
  args: &[&str],
) -> (bool, String, String) {
  let mut command = Command::new(env!("CARGO_BIN_EXE_yuzuko"));
  command
    .current_dir(workspace())
    .arg("run")
    .args(args)
    .arg(script)
    .env_remove("YUZUKO_HEADLESS")
    .env_remove("YUZUKO_SKIP_GPU")
    .env_remove("YUZUKO_CANVAS")
    .env("YUZUKO_PRESENT_READBACK", "1")
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
  for (key, value) in env {
    command.env(key, value);
  }
  let mut child = command.spawn().expect("spawn yuzuko");
  let start = Instant::now();
  let status = loop {
    if let Some(status) = child.try_wait().expect("poll window") {
      break status;
    }
    if start.elapsed() > Duration::from_secs(20) {
      let _ = child.kill();
      panic!("window did not close: {script}");
    }
    std::thread::sleep(Duration::from_millis(30));
  };
  let output = child.wait_with_output().expect("window output");
  let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
  let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
  (status.success(), stdout, stderr)
}

fn assert_twice(
  script: &str,
  env: &[(&str, &str)],
  args: &[&str],
  lines: &[&str],
) {
  let _guard = gate();
  for _ in 0..2 {
    let (ok, stdout, stderr) = launch(script, env, args);
    assert!(ok, "{script}\n{stderr}\n{stdout}");
    for line in lines {
      assert!(
        stdout.contains(line),
        "{script} missing {line}\n{stdout}\n{stderr}"
      );
    }
    assert!(!stdout.contains("draw-failed"), "{stdout}\n{stderr}");
    assert!(!stdout.contains("skipped"), "{stdout}\n{stderr}");
  }
}

#[test]
fn canvas_gpu_swapchain_is_the_fill() {
  assert_twice(
    "tests/gpu/show_canvas.ts",
    &[("YUZUKO_CANVAS", "gpu")],
    &[],
    &[
      "renderer gpu\n",
      "swapchain 255,0,0,255\n",
      "offscreen 0,255,0,255\n",
      "presented\n",
      "window-closed\n",
    ],
  );
}

#[test]
fn canvas_cpu_swapchain_is_the_fill() {
  assert_twice(
    "tests/gpu/show_canvas.ts",
    &[("YUZUKO_CANVAS", "cpu")],
    &[],
    &[
      "renderer cpu\n",
      "swapchain 255,0,0,255\n",
      "offscreen 0,255,0,255\n",
      "presented\n",
      "window-closed\n",
    ],
  );
}

#[test]
fn webgpu_swapchain_pixels_differ_per_window() {
  assert_twice(
    "tests/gpu/show_present_webgpu.ts",
    &[],
    &[],
    &[
      "swapchain-left 255,0,0,255\n",
      "swapchain-right 0,255,0,255\n",
      "presented\n",
      "window-closed\n",
    ],
  );
}

#[test]
fn webgl_swapchain_survives_the_drawing_buffer_clear() {
  assert_twice(
    "tests/gpu/show_present_webgl.ts",
    &[],
    &[],
    &[
      "buffer 0,0,0,0\n",
      "offscreen 0,0,255,255\n",
      "swapchain 255,0,0,255\n",
      "presented\n",
      "window-closed\n",
    ],
  );
}

#[test]
fn webgl_bottom_is_the_bottom_of_the_window() {
  assert_twice(
    "tests/gpu/show_present_webgl_rows.ts",
    &[],
    &[],
    &["swapchain 0,0,255,255\n", "presented\n", "window-closed\n"],
  );
}

#[test]
fn webgl2_swapchain_survives_the_drawing_buffer_clear() {
  assert_twice(
    "tests/gpu/show_present_webgl2.ts",
    &[],
    &[],
    &[
      "buffer 0,0,0,0\n",
      "offscreen 0,0,255,255\n",
      "swapchain 255,0,0,255\n",
      "presented\n",
      "window-closed\n",
    ],
  );
}

#[test]
fn worker_canvas_swapchain_is_the_worker_fill() {
  assert_twice(
    "tests/gpu/show_present_worker.ts",
    &[("YUZUKO_CANVAS", "gpu")],
    &["--allow-read"],
    &[
      "swapchain 0,0,255,255\n",
      "offscreen 255,0,0,255\n",
      "presented\n",
      "window-closed\n",
    ],
  );
}

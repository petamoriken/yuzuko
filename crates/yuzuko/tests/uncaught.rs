//! An error that no script handled ends `yuzuko run` and fails a test.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
  let dir = std::env::temp_dir()
    .join(format!("yuzuko-uncaught-{name}-{}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
  Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(dir)
    .args(args)
    .output()
    .unwrap()
}

#[test]
fn an_uncaught_error_ends_the_process() {
  let dir = scratch("run");
  let cases = [
    ("timer", "setTimeout(() => { throw new Error('boom'); });"),
    ("report", "reportError(new Error('boom'));"),
    ("reject", "Promise.reject(new Error('boom'));"),
    (
      "listener",
      "const t = new EventTarget();\n\
       t.addEventListener('a', () => { throw new Error('boom'); });\n\
       t.dispatchEvent(new Event('a'));",
    ),
    (
      "worker",
      "new Worker(import.meta.resolve('./child.js'), { type: 'module' });",
    ),
  ];
  std::fs::write(dir.join("child.js"), "throw new Error('boom');").unwrap();
  for (name, body) in cases {
    let file = format!("{name}.js");
    // The interval keeps the process alive unless the error ends it.
    let source = format!(
      "setInterval(() => {{}}, 1000);\n\
       setTimeout(() => Yuzuko.exit(7), 5000);\n{body}\n"
    );
    std::fs::write(dir.join(&file), source).unwrap();
    let output = run(&dir, &["run", "--allow-read", &file]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
    assert!(stderr.contains("boom"), "{name}: {stderr}");
  }
}

#[test]
fn a_prevented_error_does_not_end_the_process() {
  let dir = scratch("prevented");
  std::fs::write(
    dir.join("main.js"),
    "addEventListener('error', (event) => event.preventDefault());\n\
     addEventListener('unhandledrejection', (e) => e.preventDefault());\n\
     setTimeout(() => { throw new Error('boom'); });\n\
     Promise.reject(new Error('boom'));\n\
     setTimeout(() => console.log('survived'), 20);\n",
  )
  .unwrap();
  let output = run(&dir, &["run", "main.js"]);
  assert_eq!(output.status.code(), Some(0));
  assert!(String::from_utf8_lossy(&output.stdout).contains("survived"));
}

#[test]
fn an_uncaught_error_fails_its_test() {
  let dir = scratch("test");
  std::fs::write(
    dir.join("main_test.js"),
    "Yuzuko.test('report', () => reportError(new Error('boom')));\n\
     Yuzuko.test('next', () => {});\n",
  )
  .unwrap();
  let output = run(&dir, &["test", "main_test.js"]);
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(stdout.contains("failed | report"), "{stdout}");
  assert!(stdout.contains("ok | next"), "{stdout}");
}

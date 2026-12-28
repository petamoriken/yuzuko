//! An error that no script handled ends `yuzuko run` and fails a test.

mod support;

use support::Scratch;

use std::path::Path;
use std::process::{Command, Output};

fn scratch(name: &str) -> Scratch {
  let dir = std::env::temp_dir()
    .join(format!("yuzuko-uncaught-{name}-{}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  Scratch::new(dir)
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

#[test]
fn test_steps_follow_deno() {
  let dir = scratch("steps");
  std::fs::write(
    dir.join("main_test.js"),
    r#"const check = (ok, what) => { if (!ok) throw new Error(what); };
Yuzuko.test("values", async (t) => {
  check(t.name === "values" && t.parent === undefined, "root");
  check(t.origin.endsWith("main_test.js"), t.origin);
  check(await t.step("a", () => {}) === true, "pass");
  check(await t.step({ name: "b", ignore: true, fn: () => {} }) === false, "i");
  check(await t.step(async function c(inner) {
    await new Promise((resolve) => setTimeout(resolve, 5));
    check(inner.name === "c" && inner.parent === t, "nested");
    check(await inner.step("d", () => {}), "d");
  }) === true, "async");
});
Yuzuko.test("failing", async (t) => {
  const passed = await t.step("outer", async (inner) => {
    await inner.step("bad", () => { throw new Error("boom"); });
  });
  console.log("outer", passed);
});
Yuzuko.test("late", (t) => {
  t.step("slow", () => new Promise((resolve) => setTimeout(resolve, 5)));
});
"#,
  )
  .unwrap();
  let output = run(&dir, &["test", "main_test.js"]);
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  for line in [
    "ok | values",
    "failed | failing",
    "outer false",
    "failed | late",
  ] {
    assert!(stdout.contains(line), "{line}\n{stdout}\n{stderr}");
  }
  assert!(stderr.contains("step bad failed: Error: boom"), "{stderr}");
  assert!(stderr.contains("Didn't complete before parent"), "{stderr}");
}

#[test]
fn a_test_that_leaves_a_timer_fails() {
  let dir = scratch("timers");
  std::fs::write(
    dir.join("main_test.js"),
    "Yuzuko.test('interval', () => { setInterval(() => {}, 5); });\n\
     Yuzuko.test('timeout', async () => { setTimeout(() => {}, 60000); });\n\
     Yuzuko.test('cleared', () => clearTimeout(setTimeout(() => {}, 5)));\n\
     Yuzuko.test('awaited', () => new Promise((r) => setTimeout(r, 5)));\n",
  )
  .unwrap();
  let output = run(&dir, &["test", "main_test.js"]);
  let stdout = String::from_utf8_lossy(&output.stdout);
  for line in [
    "failed | interval",
    "failed | timeout",
    "ok | cleared",
    "ok | awaited",
  ] {
    assert!(stdout.contains(line), "{line}\n{stdout}");
  }
}

#[cfg(unix)]
#[test]
fn a_path_that_cannot_be_walked_keeps_its_error_when_all_is_granted() {
  let dir = scratch("walk");
  std::fs::write(dir.join("file"), "").unwrap();
  let _ = std::os::unix::fs::symlink("loop", dir.join("loop"));
  std::fs::write(
    dir.join("main.js"),
    "for (const path of ['file/x', 'loop']) {\n\
       try { Yuzuko.statSync(path); } catch (e) { console.log(e.name); }\n\
     }\n",
  )
  .unwrap();
  let names = |args: &[&str]| {
    String::from_utf8_lossy(&run(&dir, args).stdout).into_owned()
  };
  assert_eq!(
    names(&["run", "-A", "main.js"]),
    "NotADirectory\nFilesystemLoop\n"
  );
  assert_eq!(
    names(&["run", "--allow-read", "main.js"]),
    "NotADirectory\nFilesystemLoop\n"
  );
  assert_eq!(
    names(&["run", "--allow-read", "--deny-read=other", "main.js"]),
    "NotCapable\nFilesystemLoop\n"
  );
}

#[test]
fn process_members_follow_deno() {
  let dir = scratch("process");
  std::fs::write(
    dir.join("main.js"),
    r#"const check = (ok, what) => { if (!ok) throw new Error(what); };
const fails = (run, name) => {
  try { run(); } catch (error) { check(error.name === name, error.name); return; }
  throw new Error("expected " + name);
};
check(Yuzuko.mainModule === import.meta.url, Yuzuko.mainModule);
check(Yuzuko.inspect("a") !== "" && Yuzuko.inspect({ b: 1 }).includes("b: 1"), "inspect");
check(Yuzuko.inspect(1, { colors: true }).includes("\x1b["), "colors");
fails(() => Yuzuko.inspect({}, { showHidden: true }), "NotSupported");
const nested = { b: { c: 1 }, a: [1, 2, 3], s: new Set([2, 1]) };
check(
  Yuzuko.inspect(nested, { depth: 0 }) === "{ b: [Object], a: [Array], s: [Set] }",
  Yuzuko.inspect(nested, { depth: 0 }),
);
check(
  Yuzuko.inspect(nested, { sorted: true, iterableLimit: 2, breakLength: 200 }) ===
    "{ a: [ 1, 2, ... 1 more item ], b: { c: 1 }, s: Set(2) { 1, 2 } }",
  Yuzuko.inspect(nested, { sorted: true, iterableLimit: 2, breakLength: 200 }),
);
check(
  Yuzuko.inspect(["abcdef"], { compact: false, trailingComma: true, strAbbreviateSize: 2 }) ===
    '[\n  "ab"... 4 more characters,\n]',
  Yuzuko.inspect(["abcdef"], { compact: false, trailingComma: true, strAbbreviateSize: 2 }),
);
const { user, system } = Yuzuko.cpuUsage();
check(user >= 0 && system >= 0 && user + system >= 0, "cpu");
fails(() => Yuzuko.consoleSize(), "Error");
fails(() => Yuzuko.kill(999999999), "NotFound");
fails(() => Yuzuko.kill(1, "SIGFOO"), "TypeError");
fails(() => { Yuzuko.exitCode = 256; }, "RangeError");
fails(() => { Yuzuko.exitCode = "1"; }, "TypeError");
check(Yuzuko.exitCode === 0, "initial");
Yuzuko.exitCode = 3;
check(Yuzuko.exitCode === 3, "set");
setTimeout(() => console.log("end"), 1);
if (Yuzuko.args[0] === "exit") Yuzuko.exit();
"#,
  )
  .unwrap();
  for (args, printed) in [(&[][..], "end\n"), (&["exit"][..], "")] {
    let mut command = vec!["run", "--allow-run", "main.js"];
    command.extend_from_slice(args);
    let output = run(&dir, &command);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(3), "{stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), printed, "{stderr}");
  }
}

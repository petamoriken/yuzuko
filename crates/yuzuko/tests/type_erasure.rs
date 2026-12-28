//! TypeScript erasure and `--transform-types` through the real binary.

mod support;

use support::Scratch;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const ENUM: &str = "enum Color { Red = 7 }\nconsole.log(Color.Red);\n";

fn scratch(name: &str) -> Scratch {
  let dir = std::env::temp_dir()
    .join(format!("yuzuko-type-erasure-{name}-{}", std::process::id()));
  let _ = fs::remove_dir_all(&dir);
  fs::create_dir_all(&dir).expect("scratch");
  Scratch::new(dir)
}

fn write(dir: &Path, name: &str, text: &str) {
  fs::write(dir.join(name), text).expect("write");
}

fn run(dir: &Path, args: &[&str], input: &str) -> Output {
  let mut child = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(dir)
    .args(args)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  // A command that rejects its arguments exits without reading.
  let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
  child.wait_with_output().expect("output")
}

fn text(bytes: &[u8]) -> String {
  String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_stack_names_the_typescript_position() {
  let dir = scratch("stack");
  write(
    &dir,
    "main.ts",
    "interface Unused {\n  a: string;\n}\n\n\
     function fail(a: number, b: '\u{1f600}'): never { throw new Error(`${a}${b}`); }\n\
     const call = (value: number): void => fail(value as number, '\u{1f600}');\n\
     try { call(1); } catch (error) { console.log((error as Error).stack); }\n",
  );
  let output = run(&dir, &["run", "main.ts"], "");
  let stdout = text(&output.stdout);
  assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
  for position in ["main.ts:5:50", "main.ts:6:39", "main.ts:7:7"] {
    assert!(stdout.contains(position), "{position}\n{stdout}");
  }
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn run_and_test_need_the_flag_for_an_enum() {
  let dir = scratch("run");
  write(&dir, "main.ts", ENUM);
  let refused = run(&dir, &["run", "main.ts"], "");
  let stderr = text(&refused.stderr);
  assert_eq!(refused.status.code(), Some(1), "{stderr}");
  assert!(
    stderr.contains(
      "main.ts:1:1: TypeScript enum is not supported in strip-only mode. Pass --transform-types to transform it."
    ),
    "{stderr}"
  );
  let accepted = run(&dir, &["run", "--transform-types", "main.ts"], "");
  assert_eq!(text(&accepted.stdout), "7\n", "{}", text(&accepted.stderr));
  // After the entry the token is a script argument.
  let late = run(&dir, &["run", "main.ts", "--transform-types"], "");
  assert_eq!(late.status.code(), Some(1));

  write(
    &dir,
    "enum_test.ts",
    "enum A { B }\nYuzuko.test('a', () => { if (A.B !== 0) throw 1; });\n",
  );
  let refused = run(&dir, &["test", "enum_test.ts"], "");
  assert_eq!(refused.status.code(), Some(1), "{}", text(&refused.stdout));
  let accepted = run(&dir, &["test", "--transform-types", "enum_test.ts"], "");
  assert_eq!(
    accepted.status.code(),
    Some(0),
    "{}",
    text(&accepted.stderr)
  );
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_flag_covers_dynamic_imports_and_workers() {
  let dir = scratch("realms");
  write(&dir, "color.ts", "export enum Color { Red = 7 }\n");
  write(
    &dir,
    "worker.ts",
    "import { Color } from './color.ts';\npostMessage(Color.Red);\n",
  );
  write(
    &dir,
    "main.ts",
    "const text = await import('./color.ts').then((m) => String(m.Color.Red), (e) => e.message);\n\
     console.log('import', text);\n\
     const worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });\n\
     const seen = await new Promise((resolve) => {\n\
       worker.onmessage = (event) => resolve(event.data);\n\
       worker.onerror = (event) => { event.preventDefault(); resolve('error'); };\n\
     });\n\
     console.log('worker', seen);\n\
     worker.terminate();\n",
  );
  let refused = run(&dir, &["run", "-A", "main.ts"], "");
  let stdout = text(&refused.stdout);
  assert!(stdout.contains("color.ts:1:8: TypeScript enum"), "{stdout}");
  assert!(stdout.contains("worker error"), "{stdout}");
  let accepted = run(&dir, &["run", "-A", "--transform-types", "main.ts"], "");
  assert_eq!(
    text(&accepted.stdout),
    "import 7\nworker 7\n",
    "{}",
    text(&accepted.stderr)
  );
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_import_of_a_type_needs_the_type_keyword() {
  let dir = scratch("imports");
  write(
    &dir,
    "a.ts",
    "export interface A { x: 1 }\nconsole.log('a');\n",
  );
  write(&dir, "value.ts", "import { A } from './a.ts';\nlet a: A;\n");
  write(
    &dir,
    "named.ts",
    "import { type A } from './a.ts';\nlet a: A;\n",
  );
  write(
    &dir,
    "whole.ts",
    "import type { A } from './a.ts';\nlet a: A;\n",
  );
  let value = run(&dir, &["run", "value.ts"], "");
  assert_eq!(value.status.code(), Some(1));
  let named = run(&dir, &["run", "named.ts"], "");
  assert_eq!(text(&named.stdout), "a\n", "{}", text(&named.stderr));
  let whole = run(&dir, &["run", "whole.ts"], "");
  assert_eq!(whole.status.code(), Some(0), "{}", text(&whole.stderr));
  assert_eq!(text(&whole.stdout), "");
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_repl_needs_the_flag_for_an_enum() {
  let dir = scratch("repl");
  let chunks = "interface A { x: 1 }\nconst a: number = 41\na + 1 as number\n\
                enum E { Five = 5 }\nE.Five\n";
  let refused = run(&dir, &["repl"], chunks);
  let shown = text(&refused.stdout) + &text(&refused.stderr);
  assert!(shown.contains("42"), "{shown}");
  assert!(
    shown.contains("TypeScript enum is not supported"),
    "{shown}"
  );
  let accepted = run(&dir, &["repl", "--transform-types"], chunks);
  let stdout = text(&accepted.stdout);
  assert!(stdout.contains("42") && stdout.contains('5'), "{stdout}");
  assert!(!text(&accepted.stderr).contains("enum"), "{stdout}");
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_package_stores_the_flag() {
  let dir = scratch("package");
  write(&dir, "yuzuko.json", r#"{ "name": "Color" }"#);
  write(&dir, "main.ts", ENUM);
  let name = if cfg!(target_os = "macos") {
    "Color.app"
  } else {
    "Color"
  };
  let bundle = dir.join(name);
  let refused = run(&dir, &["package", "main.ts", "--output", name], "");
  let stderr = text(&refused.stderr);
  assert_eq!(refused.status.code(), Some(1), "{stderr}");
  assert!(stderr.contains("Pass --transform-types"), "{stderr}");
  assert!(!bundle.exists());

  let args = ["package", "--transform-types", "main.ts", "--output", name];
  let packaged = run(&dir, &args, "");
  assert_eq!(
    packaged.status.code(),
    Some(0),
    "{}",
    text(&packaged.stderr)
  );
  let (manifest, exe) = if cfg!(target_os = "macos") {
    (
      bundle.join("Contents/Resources/yuzuko.bundle.json"),
      bundle.join("Contents/MacOS/color"),
    )
  } else if cfg!(windows) {
    (bundle.join("yuzuko.bundle.json"), bundle.join("color.exe"))
  } else {
    (bundle.join("yuzuko.bundle.json"), bundle.join("color"))
  };
  let manifest = fs::read_to_string(manifest).expect("manifest");
  assert!(manifest.contains("--transform-types"), "{manifest}");
  let launched = Command::new(exe)
    .current_dir(&dir)
    .output()
    .expect("launch");
  assert_eq!(text(&launched.stdout), "7\n", "{}", text(&launched.stderr));
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn config_flags_cover_run_test_and_package() {
  let dir = scratch("config");
  let config = |value: &str| {
    write(
      &dir,
      "yuzuko.json",
      &format!(r#"{{ "name": "Color", "flags": {value} }}"#),
    );
  };
  write(&dir, "main.ts", ENUM);
  write(
    &dir,
    "enum_test.ts",
    "enum A { B }\nYuzuko.test('a', () => { if (A.B !== 0) throw 1; });\n",
  );
  let name = if cfg!(target_os = "macos") {
    "Color.app"
  } else {
    "Color"
  };
  let package = ["package", "main.ts", "--output", name];
  config(r#"["--transform-types"]"#);
  let ran = run(&dir, &["run", "main.ts"], "");
  assert_eq!(text(&ran.stdout), "7\n", "{}", text(&ran.stderr));
  let tested = run(&dir, &["test", "enum_test.ts"], "");
  assert_eq!(tested.status.code(), Some(0), "{}", text(&tested.stderr));
  let packaged = run(&dir, &package, "");
  assert_eq!(
    packaged.status.code(),
    Some(0),
    "{}",
    text(&packaged.stderr)
  );
  let manifest = if cfg!(target_os = "macos") {
    dir.join(name).join("Contents/Resources/yuzuko.bundle.json")
  } else {
    dir.join(name).join("yuzuko.bundle.json")
  };
  let manifest = fs::read_to_string(manifest).expect("manifest");
  assert!(manifest.contains("--transform-types"), "{manifest}");

  config("[]");
  for args in [&["run", "main.ts"][..], &["test", "enum_test.ts"], &package] {
    let refused = run(&dir, args, "");
    assert_eq!(refused.status.code(), Some(1), "{args:?}");
  }
  let flagged = run(&dir, &["run", "--transform-types", "main.ts"], "");
  assert_eq!(text(&flagged.stdout), "7\n", "{}", text(&flagged.stderr));

  for (value, message) in [
    ("true", "yuzuko.json"),
    (r#"["--watch"]"#, "unknown flag in flags: --watch"),
    (r#"["expose-gc"]"#, "unknown flag in flags: expose-gc"),
    (r#"["-A"]"#, "flags does not accept -A. Use permissions"),
  ] {
    config(value);
    for args in [&["run", "main.ts"][..], &["test", "enum_test.ts"], &package] {
      let invalid = run(&dir, args, "");
      let stderr = text(&invalid.stderr);
      assert_eq!(invalid.status.code(), Some(1), "{args:?} {stderr}");
      assert!(stderr.contains(message), "{args:?} {stderr}");
    }
  }
  let _ = fs::remove_dir_all(&dir);
}

#[test]
fn config_flags_reach_v8_before_the_command_line() {
  let dir = scratch("config-v8");
  write(
    &dir,
    "yuzuko.json",
    r#"{ "name": "Color", "flags": ["--expose-gc", "--stack-trace-limit=1"] }"#,
  );
  write(
    &dir,
    "main.js",
    "const f = () => new Error('x').stack.split('\\n').length - 1;\n\
     console.log(typeof gc, (() => f())());\n",
  );
  let config = run(&dir, &["run", "main.js"], "");
  assert_eq!(
    text(&config.stdout),
    "function 1\n",
    "{}",
    text(&config.stderr)
  );
  let args = ["run", "--stack-trace-limit=2", "main.js"];
  let both = run(&dir, &args, "");
  assert_eq!(text(&both.stdout), "function 2\n", "{}", text(&both.stderr));

  let name = if cfg!(target_os = "macos") {
    "Color.app"
  } else {
    "Color"
  };
  let packaged = run(&dir, &["package", "main.js", "--output", name], "");
  assert_eq!(
    packaged.status.code(),
    Some(0),
    "{}",
    text(&packaged.stderr)
  );
  let exe = if cfg!(target_os = "macos") {
    dir.join(name).join("Contents/MacOS/color")
  } else if cfg!(windows) {
    dir.join(name).join("color.exe")
  } else {
    dir.join(name).join("color")
  };
  let launched = Command::new(exe).output().expect("launch");
  assert_eq!(
    text(&launched.stdout),
    "function 1\n",
    "{}",
    text(&launched.stderr)
  );
  let _ = fs::remove_dir_all(&dir);
}

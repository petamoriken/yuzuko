//! Web-platform-tests.
//!
//! `YUZUKO_WPT_UPDATE=1` rewrites `tests/wpt/expectations`.
//! `YUZUKO_WPT_NO_IGNORE=1` also runs ignored files, including an ignore
//! that covers this host. `YUZUKO_WPT_FILTER` keeps paths that contain the
//! substring.
//!
//! `ignore` and `flaky` are one reason. A string covers every host. An
//! object has `reason` and `os`. `os` lists `linux`, `macos`, and
//! `windows`. `expectedFailures` is an array of subtest names. `flaky`
//! retries that host up to three times.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

const DONE_KEY: &str = "__yuzukoWpt";

const GLOBAL_PRELUDE: &str = r#"
globalThis.GLOBAL = {
  isWindow: function() { return true; },
  isWorker: function() { return false; },
  isShadowRealm: function() { return false; }
};
// idlharness classifies the realm by the Window property. The runtime has
// no global Window constructor; this binding exists only for the test run.
if (!("Window" in globalThis)) {
  globalThis.Window = function Window() {};
}
// Page tests name the realm `window`. The product global does not.
if (!("window" in globalThis)) {
  globalThis.window = globalThis;
}
"#;

/// `promise_setup` records `assert_implements_optional` as a harness error.
/// Tag that rejection so a variant whose tests never started can be omitted.
const OPTIONAL_ASSERT: &str = r#"
if (typeof assert_implements_optional === "function") {
  var yuzukoOptionalAssert = assert_implements_optional;
  assert_implements_optional = function(condition, description) {
    try {
      return yuzukoOptionalAssert(condition, description);
    } catch (error) {
      if (typeof OptionalFeatureUnsupportedError === "function" &&
          error instanceof OptionalFeatureUnsupportedError &&
          String(error.message).indexOf("OptionalFeatureUnsupportedError:") !== 0) {
        error.message = "OptionalFeatureUnsupportedError: " + error.message;
      }
      throw error;
    }
  };
}
"#;

const COMPLETION: &str = r#"
add_result_callback(function(test) {
  console.log("DIAG t=" + (Date.now() % 1000000) + " subtest " + test.status + " " + test.name);
});
add_completion_callback(function(tests, status) {
  var results = [];
  for (var i = 0; i < tests.length; i++) {
    results.push({
      name: String(tests[i].name),
      status: tests[i].status,
      message: tests[i].message == null ? "" : String(tests[i].message)
    });
  }
  globalThis.__yuzukoWpt = JSON.stringify({
    status: status.status,
    message: status.message == null ? "" : String(status.message),
    tests: results
  });
});
"#;

/// Expectation filename, then the suite directories that file records.
const ENROLLED: &[(&str, &[&str])] = &[
  ("url", &["url"]),
  ("encoding", &["encoding"]),
  ("hr-time", &["hr-time"]),
  ("user-timing", &["user-timing"]),
  ("performance-timeline", &["performance-timeline"]),
  (
    "html",
    &[
      "html/webappapis/atob",
      "html/webappapis/timers",
      "html/webappapis/microtask-queuing",
      "html/webappapis/structured-clone",
      "html/canvas/element/manual/imagebitmap",
      "html/canvas/offscreen",
      "html/editing/dnd/datastore/datatransfer-constructor-001.html",
      "html/editing/dnd/datastore/datatransfer-getdata-url.html",
      "html/editing/dnd/datastore/datatransfer-text-plain-prefix-format.html",
      "html/editing/dnd/datastore/datatransfer-types.html",
    ],
  ),
  ("FileAPI", &["FileAPI"]),
  ("dom", &["dom/events", "dom/abort"]),
  ("wasm", &["wasm/jsapi", "wasm/webapi"]),
  ("console", &["console"]),
  ("uievents", &["uievents/constructors"]),
  ("pointerevents", &["pointerevents"]),
  ("fetch", &["fetch"]),
  ("streams", &["streams"]),
  ("compression", &["compression"]),
  ("urlpattern", &["urlpattern"]),
  ("WebCryptoAPI", &["WebCryptoAPI"]),
  ("mimesniff", &["mimesniff"]),
  ("css", &["css/geometry", "css/css-font-loading"]),
  ("gamepad", &["gamepad"]),
  ("clipboard-apis", &["clipboard-apis"]),
  ("screen-wake-lock", &["screen-wake-lock"]),
  ("workers", &["workers"]),
  ("webaudio", &["webaudio"]),
  ("requestidlecallback", &["requestidlecallback"]),
  ("eventsource", &["eventsource"]),
  ("websockets", &["websockets"]),
  ("webtransport", &["webtransport"]),
  ("webcodecs", &["webcodecs"]),
  (
    "imagebitmap-renderingcontext",
    &["imagebitmap-renderingcontext"],
  ),
  (
    "jpegxl",
    &[
      "jpegxl/imagedecoder.https.html",
      "jpegxl/imagedecoder-animation.https.html",
    ],
  ),
  ("webgl", &["webgl"]),
];

/// How many times a flaky file may run before the last attempt is reported.
const FLAKY_ATTEMPTS: u32 = 3;

/// One expectation leaf. `result` is what a host compares after it runs
/// the file. `ignore` skips the file before that comparison. `flaky`
/// retries the file until the result matches, up to [`FLAKY_ATTEMPTS`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct Expect {
  result: FileResult,
  ignore: Note,
  flaky: Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FileResult {
  Pass,
  Fail,
  Failures(Vec<String>),
}

/// An annotation and the hosts it covers. Every arm carries a reason.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Note {
  No,
  All { reason: String },
  Clauses(Vec<Clause>),
}

/// One operating system covered by an ignore or flaky reason.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Clause {
  platform: Platform,
  reason: String,
}

/// Names match `std::env::consts::OS` for the supported targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Platform {
  Linux,
  Macos,
  Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
  Script,
  Html,
  /// The file runs in the worker global.
  Worker,
  Ignore,
}

struct Case {
  key: String,
  kind: Kind,
}

struct Subtest {
  name: String,
  status: i64,
  message: String,
}

enum Outcome {
  Error(String),
  Report {
    status: i64,
    message: String,
    tests: Vec<Subtest>,
  },
}

#[test]
fn wpt_expectations_match() {
  yuzuko_dom::register();
  yuzuko_winter::register();
  yuzuko_window::register();
  yuzuko_image::register();
  yuzuko_canvas::register();
  yuzuko_webgpu::register();
  yuzuko_webgl::register();
  yuzuko_audio::register();
  yuzuko_codec::register();
  let update = env_flag("YUZUKO_WPT_UPDATE");
  let no_ignore = env_flag("YUZUKO_WPT_NO_IGNORE");
  let host = Platform::host();
  let filter = std::env::var("YUZUKO_WPT_FILTER").ok();
  let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
  let suite = workspace.join("tests/wpt/suite");
  let expectations = workspace.join("tests/wpt/expectations");
  fs::create_dir_all(&expectations).expect("expectations directory");
  let harness = fs::read_to_string(suite.join("resources/testharness.js"))
    .expect("testharness.js");
  let _server = WptServer::ensure(&suite);
  let mut session = yuzuko_core::ClassicSession::new();
  let shared = SharedScripts {
    prelude: session.intern(GLOBAL_PRELUDE),
    harness: session.intern(harness),
    completion: session.intern(COMPLETION),
    load_event: session.intern(
      "if (typeof dispatchEvent === 'function') {\n  dispatchEvent(new Event('load'));\n}\n",
    ),
  };
  let mut mismatches = Vec::new();
  for (name, roots) in ENROLLED {
    let mut cases = Vec::new();
    for root in *roots {
      discover(&suite, root, &mut cases);
    }
    cases.retain(|case| {
      filter
        .as_ref()
        .is_none_or(|needle| case.key.contains(needle))
    });
    cases.sort_by(|left, right| left.key.cmp(&right.key));
    if cases.is_empty() {
      continue;
    }
    let path = expectations.join(format!("{name}.json"));
    let mut saved = read_expectations(&path, update);
    let mut seen = Vec::new();
    for case in &cases {
      seen.push(case.key.clone());
      let runner_skip = case.kind == Kind::Ignore;
      if runner_skip && !no_ignore {
        let path = suite.join(&case.key);
        if update {
          let next = preserve_runner_ignore(
            saved.get(&case.key),
            &skip_reason(&path, &case.key),
          );
          saved.insert(case.key.clone(), next);
        } else if !saved.get(&case.key).is_some_and(ignored_everywhere) {
          mismatches.push(format!(
            "{}: expected {{\"ignore\": \"reason\"}} for a file this runner skips",
            case.key
          ));
        }
        continue;
      }
      if !no_ignore
        && saved
          .get(&case.key)
          .is_some_and(|expect| noted_on(&expect.ignore, host))
      {
        continue;
      }
      let flaky = !update
        && saved
          .get(&case.key)
          .is_some_and(|expect| noted_on(&expect.flaky, host));
      let attempts = if flaky { FLAKY_ATTEMPTS } else { 1 };
      let mut outcome = execute(&suite, case, &mut session, &shared);
      if env_flag("YUZUKO_WPT_VERBOSE") {
        eprintln!("{} {}", case.key, summarize(&outcome));
      }
      let mut matched = saved
        .get(&case.key)
        .is_some_and(|expect| expectation_matches(expect, &outcome));
      for attempt in 2..=attempts {
        if matched {
          break;
        }
        eprintln!("{} (attempt {attempt})", case.key);
        outcome = execute(&suite, case, &mut session, &shared);
        matched = saved
          .get(&case.key)
          .is_some_and(|expect| expectation_matches(expect, &outcome));
      }
      if update {
        let next = merge_observation(
          saved.get(&case.key),
          expect_of(&outcome),
          no_ignore,
          host,
        );
        saved.insert(case.key.clone(), next);
        continue;
      }
      match saved.get(&case.key) {
        Some(expected) if noted_on(&expected.ignore, host) => {
          mismatches.push(format!(
            "{}: ignored on {} but {}",
            case.key,
            host.as_str(),
            summarize(&outcome)
          ));
        }
        Some(expected) if expectation_matches(expected, &outcome) => {}
        Some(expected) => {
          let attempts = if flaky {
            format!(" after {FLAKY_ATTEMPTS} attempts")
          } else {
            String::new()
          };
          mismatches.push(format!(
            "{}: expected {} but {}{attempts} ({})",
            case.key,
            format_expect(expected),
            summarize(&outcome),
            host.as_str()
          ));
        }
        None => mismatches.push(format!("{}: missing expectation", case.key)),
      }
    }
    if update {
      if filter.is_none() {
        saved.retain(|key, _| {
          seen.binary_search(key).is_ok()
            || !roots
              .iter()
              .any(|root| key.starts_with(&format!("{root}/")) || key == *root)
        });
      }
      write_expectations(&path, &saved);
      eprintln!("updated {}", path.display());
    }
  }
  if !mismatches.is_empty() {
    let shown = mismatches.len().min(40);
    panic!(
      "{} WPT expectation mismatch(es)\n{}\n{}",
      mismatches.len(),
      mismatches[..shown].join("\n"),
      if mismatches.len() > shown {
        format!("... and {} more", mismatches.len() - shown)
      } else {
        String::new()
      }
    );
  }
}

fn env_flag(name: &str) -> bool {
  std::env::var(name).ok().is_some_and(|value| value == "1")
}

fn discover(suite: &Path, root: &str, cases: &mut Vec<Case>) {
  let path = suite.join(root);
  if path.is_file() {
    push_case(suite, &path, cases);
    return;
  }
  let directory = path;
  let mut pending = vec![directory];
  while let Some(directory) = pending.pop() {
    let Ok(entries) = fs::read_dir(&directory) else {
      continue;
    };
    for entry in entries.flatten() {
      let path = entry.path();
      if path.is_dir() {
        if path
          .file_name()
          .is_some_and(|name| name == "resources" || name == "support")
        {
          continue;
        }
        pending.push(path);
        continue;
      }
      push_case(suite, &path, cases);
    }
  }
}

fn push_case(suite: &Path, path: &Path, cases: &mut Vec<Case>) {
  let Some(key) = relative_key(suite, path) else {
    return;
  };
  let Some(kind) = classify(path, &key) else {
    return;
  };
  cases.push(Case { key, kind });
}

fn relative_key(suite: &Path, path: &Path) -> Option<String> {
  let relative = path.strip_prefix(suite).ok()?;
  Some(
    relative
      .components()
      .map(|component| component.as_os_str().to_string_lossy())
      .collect::<Vec<_>>()
      .join("/"),
  )
}

fn classify(path: &Path, key: &str) -> Option<Kind> {
  let name = path.file_name()?.to_string_lossy();
  if key.contains(".sub.") || name.contains(".sub.") {
    return Some(Kind::Ignore);
  }
  if key.starts_with("webaudio/") && webaudio_ignored(path, key, &name) {
    return Some(Kind::Ignore);
  }
  if shared_or_service(key, &name) {
    return Some(Kind::Ignore);
  }
  if name.ends_with(".worker.js") {
    return Some(Kind::Worker);
  }
  if name.ends_with(".any.js") {
    let source = fs::read_to_string(path).unwrap_or_default();
    if window_variant(&source) {
      return Some(Kind::Script);
    }
    if dedicated_worker_variant(&source) {
      return Some(Kind::Worker);
    }
    return Some(Kind::Ignore);
  }
  if name.ends_with(".window.js") {
    return Some(Kind::Script);
  }
  if name.ends_with(".html") || name.ends_with(".xhtml") {
    let source = fs::read_to_string(path).unwrap_or_default();
    return Some(if html_can_run(key, &source) {
      Kind::Html
    } else {
      Kind::Ignore
    });
  }
  None
}

/// The file needs a media element, `MediaStreamTrackAudioSourceNode`,
/// `ScriptProcessorNode`, or a permissions policy. Sink-id pages stay
/// skipped because they need `enumerateDevices`. The main global has no
/// `requestAnimationFrame`. `MediaStreamAudioSourceNode` and
/// `MediaStreamAudioDestinationNode` are part of the runtime.
fn webaudio_ignored(path: &Path, key: &str, name: &str) -> bool {
  webaudio_skip_reason(path, key, name).is_some()
}

fn webaudio_skip_reason(
  path: &Path,
  key: &str,
  name: &str,
) -> Option<&'static str> {
  let test_file = name.ends_with(".html")
    || name.ends_with(".xhtml")
    || name.ends_with(".window.js")
    || name.ends_with(".any.js")
    || name.ends_with(".worker.js");
  if !test_file {
    return None;
  }
  if key.contains("/the-mediaelementaudiosourcenode-interface/") {
    return Some("The runner has no media element audio source.");
  }
  if key.contains("/the-scriptprocessornode-interface/") {
    return Some("The runner has no ScriptProcessorNode.");
  }
  if key.contains("/media-playback-while-not-visible-permission-policy/") {
    return Some("The runner has no media playback permission policy.");
  }
  let lower = key.to_ascii_lowercase();
  if lower.contains("sinkid") {
    return Some("The runner has no setSinkId.");
  }
  if key.ends_with("/historical.html") {
    return Some("The runner does not implement historical Web Audio names.");
  }
  let Ok(source) = fs::read_to_string(path) else {
    return None;
  };
  // A dedicated worker has `requestAnimationFrame`. The main global does not.
  if !name.contains("worker") && source.contains("requestAnimationFrame") {
    return Some("The main global has no requestAnimationFrame.");
  }
  if source.contains("MediaStreamTrackAudioSourceNode")
    || source.contains("createMediaStreamTrackSource")
  {
    return Some("The runner has no MediaStreamTrackAudioSourceNode.");
  }
  const NEEDLES: &[&str] = &[
    "MediaElementAudioSourceNode",
    "ScriptProcessorNode",
    "createMediaElementSource",
    "createScriptProcessor",
    "setSinkId",
  ];
  if NEEDLES.iter().any(|needle| source.contains(needle)) {
    return Some("The runner has no media element or MediaStream audio node.");
  }
  None
}

/// Why [`classify`] returns [`Kind::Ignore`].
fn skip_reason(path: &Path, key: &str) -> String {
  let name = path
    .file_name()
    .map(|name| name.to_string_lossy().into_owned())
    .unwrap_or_default();
  if key.contains(".sub.") || name.contains(".sub.") {
    return "The runner does not apply .sub. substitutions.".to_string();
  }
  if key.starts_with("webaudio/")
    && let Some(reason) = webaudio_skip_reason(path, key, &name)
  {
    return reason.to_string();
  }
  if shared_or_service(key, &name) {
    return "The runner has no shared worker or service worker.".to_string();
  }
  if name.ends_with(".any.js") {
    return "The runner does not run this .any.js global.".to_string();
  }
  let source = fs::read_to_string(path).unwrap_or_default();
  if !source.contains("testharness.js") {
    return "The file is not a testharness document.".to_string();
  }
  if source.contains("{{") {
    return "The runner does not apply server-side substitutions.".to_string();
  }
  if key.starts_with("webgl/") {
    if let Some(reason) = webgl_absent_host(&source) {
      return reason.to_string();
    }
    let lower = source.to_ascii_lowercase();
    if contains_layout_tag(&lower, false) {
      return "The file needs a layout element.".to_string();
    }
    // A canvas page runs. This string is only compared for an ignored file.
    return "The runner skips this file.".to_string();
  }
  let lower = source.to_ascii_lowercase();
  if lower.contains("document.") || lower.contains("document[") {
    return "The file needs a document.".to_string();
  }
  if contains_skipped_tag(&lower) {
    return "The file needs a layout element.".to_string();
  }
  "The runner skips this file.".to_string()
}

fn shared_or_service(key: &str, name: &str) -> bool {
  let key = compact_worker_name(&key.to_ascii_lowercase());
  let name = compact_worker_name(&name.to_ascii_lowercase());
  key.contains("serviceworker")
    || key.contains("sharedworker")
    || name.contains("sharedworker")
}

/// `shared-worker`, `shared_worker`, and `sharedworker` are one name.
fn compact_worker_name(value: &str) -> String {
  value
    .chars()
    .filter(|ch| *ch != '-' && *ch != '_')
    .collect()
}

/// `global=worker` or `dedicatedworker`, without a window or shell variant.
fn dedicated_worker_variant(source: &str) -> bool {
  let Some(value) = meta_value(source, "global") else {
    return false;
  };
  let mut worker = false;
  let mut window = false;
  for item in value.split(',') {
    match item.trim() {
      "worker" | "dedicatedworker" => worker = true,
      "window" | "jsshell" => window = true,
      _ => {}
    }
  }
  worker && !window
}

fn window_variant(source: &str) -> bool {
  match meta_value(source, "global") {
    None => true,
    Some(value) => value.split(',').any(|item| {
      let item = item.trim();
      item == "window" || item == "jsshell"
    }),
  }
}

fn html_can_run(key: &str, source: &str) -> bool {
  if !source.contains("testharness.js") || source.contains("{{") {
    return false;
  }
  if key.starts_with("webgl/") {
    if webgl_absent_host(source).is_some() {
      return false;
    }
    let lower = source.to_ascii_lowercase();
    return !contains_layout_tag(&lower, false);
  }
  let lower = source.to_ascii_lowercase();
  if lower.contains("document.") || lower.contains("document[") {
    return false;
  }
  !contains_skipped_tag(&lower)
}

/// `new Image()` uploads stay out. A canvas is an `OffscreenCanvas`.
fn webgl_absent_host(source: &str) -> Option<&'static str> {
  if source.contains("new Image")
    || source.contains("HTMLImageElement")
    || source.contains("<img")
  {
    return Some("The runner has no HTML image element.");
  }
  None
}

/// A layout element. The name must end at a tag boundary so a comparison
/// such as `i < inputData` is not treated as an `<input>` element.
fn contains_skipped_tag(lower: &str) -> bool {
  contains_layout_tag(lower, true)
}

/// `canvas` is a layout element except on a WebGL page, where the runner
/// builds an `OffscreenCanvas` instead of a displayed element.
fn contains_layout_tag(lower: &str, canvas: bool) -> bool {
  const TAGS: &[&str] = &[
    "<iframe", "<frame", "<canvas", "<svg", "<video", "<img", "<input",
    "<table", "<object", "<embed",
  ];
  TAGS.iter().any(|tag| {
    if !canvas && *tag == "<canvas" {
      return false;
    }
    skipped_tag(lower, tag)
  })
}

fn skipped_tag(haystack: &str, tag: &str) -> bool {
  let mut rest = haystack;
  while let Some(index) = rest.find(tag) {
    let after = index + tag.len();
    let continues_name = rest.as_bytes().get(after).is_some_and(|byte| {
      byte.is_ascii_alphanumeric()
        || *byte == b'_'
        || *byte == b'-'
        || *byte == b':'
    });
    if !continues_name {
      return true;
    }
    rest = &rest[after..];
  }
  false
}

struct SharedScripts {
  prelude: yuzuko_core::InternedScript,
  harness: yuzuko_core::InternedScript,
  completion: yuzuko_core::InternedScript,
  load_event: yuzuko_core::InternedScript,
}

fn execute(
  suite: &Path,
  case: &Case,
  session: &mut yuzuko_core::ClassicSession,
  shared: &SharedScripts,
) -> Outcome {
  let path = suite.join(&case.key);
  let source = match read_lossy(&path) {
    Ok(source) => source,
    Err(error) => return Outcome::Error(error),
  };
  let queries = variant_queries(&source);
  let mut parts = Vec::with_capacity(queries.len());
  for query in &queries {
    parts.push(execute_query(
      suite, case, &path, &source, query, session, shared,
    ));
  }
  merge_outcomes(parts)
}

fn variant_queries(source: &str) -> Vec<String> {
  let found: Vec<String> = header_lines(source)
    .filter_map(|line| {
      line
        .strip_prefix("variant=")
        .map(|value| value.trim().to_string())
    })
    .collect();
  if found.is_empty() {
    vec![String::new()]
  } else {
    found
  }
}

fn execute_query(
  suite: &Path,
  case: &Case,
  path: &Path,
  source: &str,
  search: &str,
  session: &mut yuzuko_core::ClassicSession,
  shared: &SharedScripts,
) -> Outcome {
  let base = network_base(&case.key);
  let mut entry = base.map(|base| page_url(base, &case.key, search));
  let location = location_script(path, search, base, &case.key);
  let fetch = fetch_script(suite, base);
  let mut extra = Vec::new();
  let mut worker_scripts = None;
  // Holds the in-memory worker body until this query finishes.
  let _worker_source = match case.kind {
    Kind::Ignore => {
      return Outcome::Error("ignored file was executed".to_string());
    }
    Kind::Worker => {
      let url = format!("{WPT_HTTP}/{}", case.key);
      entry = Some(url.clone());
      let registered = if case.key.ends_with(".any.js") {
        let mut parts = Vec::new();
        if let Err(error) = push_meta_scripts(
          suite,
          &case.key,
          source,
          &mut parts,
          Some(WPT_HTTP),
        ) {
          return Outcome::Error(error);
        }
        parts.insert(0, OPTIONAL_ASSERT.to_string());
        parts.insert(0, session.interned_source(shared.harness).to_string());
        parts.push(source.to_string());
        // Dedicated workers set `wait_for_finish`. The WPT server always
        // appends `done()` after the test. `step_func_done` contains the
        // substring `done()` and is not that call.
        parts.push("done();\n".to_string());
        // The script URL stays on the WPT origin. A data: URL cannot resolve
        // a path-absolute importScripts, so the harness body is served for
        // this http URL instead of being inlined into a data: worker.
        yuzuko_core::set_classic_worker_source(Some((
          url.clone(),
          parts.join("\n"),
        )));
        Some(ClassicWorkerSourceGuard)
      } else {
        None
      };
      worker_scripts = Some(vec![worker_parent(&url)]);
      registered
    }
    Kind::Script => {
      if let Err(error) =
        push_meta_scripts(suite, &case.key, source, &mut extra, base)
      {
        return Outcome::Error(error);
      }
      extra.push(source.to_string());
      None
    }
    Kind::Html => {
      if let Err(error) =
        push_html_scripts(suite, &case.key, source, &mut extra, base)
      {
        return Outcome::Error(error);
      }
      None
    }
  };
  let deadline = if timeout_long(source) {
    Duration::from_secs(30)
  } else if matches!(case.kind, Kind::Worker) {
    // Font and fetch work in a worker can still be in flight when the
    // owner marks the harness done. Give that a little room.
    Duration::from_secs(15)
  } else {
    Duration::from_secs(8)
  };
  let run = if let Some(scripts) = worker_scripts {
    session.run(
      &scripts,
      DONE_KEY,
      deadline,
      Some(path),
      Some(suite),
      entry.as_deref(),
    )
  } else {
    let mut parts = vec![
      yuzuko_core::ClassicPart::Shared(shared.prelude),
      yuzuko_core::ClassicPart::Source(&location),
      yuzuko_core::ClassicPart::Source(&fetch),
      yuzuko_core::ClassicPart::Shared(shared.harness),
      yuzuko_core::ClassicPart::Source(OPTIONAL_ASSERT),
      yuzuko_core::ClassicPart::Shared(shared.completion),
    ];
    for script in &extra {
      parts.push(yuzuko_core::ClassicPart::Source(script));
    }
    if case.kind == Kind::Html {
      // Window tests can wait for `load`. There is no document, so dispatch
      // it after the page scripts have registered listeners.
      parts.push(yuzuko_core::ClassicPart::Shared(shared.load_event));
    }
    session.run_parts(
      &parts,
      DONE_KEY,
      deadline,
      Some(path),
      Some(suite),
      entry.as_deref(),
    )
  };
  match run {
    Ok(run) => match run.error {
      Some(error) => Outcome::Error(error),
      None => match run.value {
        Some(json) => parse_report(&json),
        None => {
          // DIAG: where every thread is while the file is stuck.
          eprintln!(
            "DIAG t={} did not finish: {}",
            std::time::SystemTime::now()
              .duration_since(std::time::UNIX_EPOCH)
              .map(|d| d.as_millis() % 1_000_000)
              .unwrap_or(0),
            path.display()
          );
          if path.to_string_lossy().contains("videoDecoder") {
            let _ = std::process::Command::new("/usr/bin/sample")
              .args([&std::process::id().to_string(), "2", "-mayDie"])
              .status();
          }
          Outcome::Error("harness did not finish".to_string())
        }
      },
    },
    Err(error) => Outcome::Error(error.message),
  }
}

/// Parent page for a dedicated-worker test. The worker posts testharness
/// `complete` and this page stores the same JSON shape as `COMPLETION`.
fn worker_parent(url: &str) -> String {
  let url = serde_json::to_string(url).unwrap_or_else(|_| "\"\"".to_string());
  let start = format!("var worker = new Worker({url});");
  format!(
    r#"{start}
worker.onmessage = function(event) {{
  var data = event.data;
  if (!data || data.type !== "complete") {{
    return;
  }}
  var results = [];
  var tests = data.tests || [];
  for (var i = 0; i < tests.length; i++) {{
    var test = tests[i];
    results.push({{
      name: String(test.name),
      status: test.status,
      message: test.message == null ? "" : String(test.message)
    }});
  }}
  var status = data.status || {{}};
  globalThis.__yuzukoWpt = JSON.stringify({{
    status: status.status,
    message: status.message == null ? "" : String(status.message),
    tests: results
  }});
}};
worker.onerror = function(event) {{
  if (globalThis.__yuzukoWpt) {{
    return;
  }}
  globalThis.__yuzukoWpt = JSON.stringify({{
    status: 1,
    message: event && event.message ? String(event.message) : "worker error",
    tests: []
  }});
}};
"#
  )
}

const WPT_HTTP: &str = "http://web-platform.test:8000";

struct ClassicWorkerSourceGuard;

impl Drop for ClassicWorkerSourceGuard {
  fn drop(&mut self) {
    yuzuko_core::set_classic_worker_source(None);
  }
}

/// These suites request a network origin, so they use the WPT server
/// instead of `file:`.
fn network_base(key: &str) -> Option<&'static str> {
  if key.starts_with("fetch/")
    || key.starts_with("mimesniff/")
    || key.starts_with("wasm/webapi/")
    || key.starts_with("webaudio/")
    || key.starts_with("eventsource/")
    || key.starts_with("websockets/")
    || key.starts_with("webcodecs/")
    || key.starts_with("jpegxl/")
    || (key.starts_with("WebCryptoAPI/") && !key.contains(".https."))
    // The XMLHttpRequest variant fetches resources/single-byte-raw.py.
    || key == "encoding/single-byte-decoder.any.js"
    // receiving-worker.js loads `/resources/testharness.js`. A file: base
    // resolves that path from the filesystem root.
    || key == "streams/transferable/worker.html"
  {
    Some(WPT_HTTP)
  } else {
    None
  }
}

fn page_url(base: &str, key: &str, search: &str) -> String {
  let mut href = format!("{base}/{key}");
  if !search.is_empty() {
    if let Some(query) = search.strip_prefix('?') {
      href.push('?');
      href.push_str(query);
    } else {
      href.push('?');
      href.push_str(search);
    }
  }
  href
}

struct WptServer {
  child: Option<Child>,
}

/// Python 3.15 removed `http.server.CGIHTTPRequestHandler`. Bundled
/// pywebsocket3 still subclasses it. The suite `.python-version` can also
/// name an interpreter that is not installed, so probe candidates from the
/// suite directory and keep the first one that still has the class.
fn wpt_python(suite: &Path) -> String {
  const CANDIDATES: &[&str] = &[
    "python3.14",
    "python3.13",
    "python3.12",
    "python3.11",
    "python3.10",
    "python3.9",
    "python3",
    // The python.org installer for Windows names the interpreter `python`.
    "python",
  ];
  for candidate in CANDIDATES {
    let ok = Command::new(*candidate)
      .arg("-c")
      .arg(
        "import http.server as http\n\
         raise SystemExit(\
           0 if hasattr(http, 'CGIHTTPRequestHandler') else 1)",
      )
      .current_dir(suite)
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status()
      .map(|status| status.success())
      .unwrap_or(false);
    if ok {
      return (*candidate).to_string();
    }
  }
  panic!("WPT server needs a Python with http.server.CGIHTTPRequestHandler");
}

impl WptServer {
  fn ensure(suite: &Path) -> Self {
    if port_open() {
      return Self { child: None };
    }
    // The server's own log is the only signal when it exits before listening.
    let log_path = std::env::temp_dir().join("yuzuko-wpt-serve.log");
    let log_file = fs::File::create(&log_path).expect("WPT server log");
    let stdout = log_file.try_clone().expect("WPT server log");
    let child = Command::new(wpt_python(suite))
      .arg("wpt")
      .arg("serve")
      .arg("--no-h2")
      .current_dir(suite)
      .stdin(Stdio::null())
      .stdout(Stdio::from(stdout))
      .stderr(Stdio::from(log_file))
      .spawn()
      .expect("start the WPT server");
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    while std::time::Instant::now() < deadline {
      if port_open() {
        return Self { child: Some(child) };
      }
      std::thread::sleep(Duration::from_millis(200));
    }
    let mut child = child;
    let _ = child.kill();
    let _ = child.wait();
    let bytes = fs::read(&log_path).unwrap_or_default();
    let start = bytes.len().saturating_sub(2000);
    let tail = String::from_utf8_lossy(&bytes[start..]);
    panic!("WPT server did not listen on 127.0.0.1:8000\n{tail}");
  }
}

impl Drop for WptServer {
  fn drop(&mut self) {
    if let Some(child) = self.child.as_mut() {
      let _ = child.kill();
      let _ = child.wait();
    }
  }
}

/// UTF-8 with U+FFFD, so a classic worker fixture can contain an invalid byte.
fn read_lossy(path: &Path) -> Result<String, String> {
  let bytes = fs::read(path).map_err(|error| error.to_string())?;
  Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn port_open() -> bool {
  std::net::TcpStream::connect_timeout(
    &std::net::SocketAddr::from(([127, 0, 0, 1], 8000)),
    Duration::from_millis(200),
  )
  .is_ok()
}

/// A root-relative URL such as `/images/red.png` is a file under the suite.
/// `file:` resolution would replace the path from the filesystem root, and
/// the sandbox would reject it.
fn fetch_script(suite: &Path, base: Option<&str>) -> String {
  let root = base
    .map(str::to_string)
    .unwrap_or_else(|| yuzuko_core::file_url(suite).unwrap_or_default());
  let root = root.trim_end_matches('/');
  let root = serde_json::to_string(root).unwrap_or_else(|_| "\"\"".to_string());
  format!(
    "\
(function () {{
  var root = {root};
  var original = globalThis.fetch;
  globalThis.fetch = function fetch(input) {{
    if (this != null && this !== globalThis) {{
      return Promise.reject(new TypeError(\"illegal invocation\"));
    }}
    if (arguments.length < 1) {{
      return Promise.reject(new TypeError(\"fetch requires a URL\"));
    }}
    var init = arguments[1];
    if (typeof input === \"string\" && input.charAt(0) === \"/\" && input.charAt(1) !== \"/\") {{
      input = root + input;
    }}
    return original.call(globalThis, input, init);
  }};
}})();
"
  )
}

/// Present only while a WPT file runs, so a variant query can read `search`.
fn location_script(
  path: &Path,
  search: &str,
  base: Option<&str>,
  key: &str,
) -> String {
  let (href, pathname, protocol, host, hostname, port, origin) =
    if let Some(base) = base {
      (
        page_url(base, key, search),
        format!("/{key}"),
        "http:".to_string(),
        "web-platform.test:8000".to_string(),
        "web-platform.test".to_string(),
        "8000".to_string(),
        WPT_HTTP.to_string(),
      )
    } else {
      let canonical =
        yuzuko_core::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
      let href = yuzuko_core::file_url(&canonical).unwrap_or_default();
      let pathname = href
        .strip_prefix("file://")
        .unwrap_or(&href)
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_string();
      (
        href,
        pathname,
        "file:".to_string(),
        String::new(),
        String::new(),
        String::new(),
        "null".to_string(),
      )
    };
  let href =
    serde_json::to_string(&href).unwrap_or_else(|_| "\"\"".to_string());
  let pathname =
    serde_json::to_string(&pathname).unwrap_or_else(|_| "\"\"".to_string());
  let search =
    serde_json::to_string(search).unwrap_or_else(|_| "\"\"".to_string());
  let protocol =
    serde_json::to_string(&protocol).unwrap_or_else(|_| "\"\"".to_string());
  let host =
    serde_json::to_string(&host).unwrap_or_else(|_| "\"\"".to_string());
  let hostname =
    serde_json::to_string(&hostname).unwrap_or_else(|_| "\"\"".to_string());
  let port =
    serde_json::to_string(&port).unwrap_or_else(|_| "\"\"".to_string());
  let origin =
    serde_json::to_string(&origin).unwrap_or_else(|_| "\"\"".to_string());
  // This file is the non-secure-context check. Other http WPT, including
  // `.https.any.js` served on the plain port, still use `crypto.subtle`.
  let strip_subtle = if key == "WebCryptoAPI/historical.any.js" {
    "\
if (globalThis.Crypto && globalThis.Crypto.prototype) {
  delete globalThis.Crypto.prototype.subtle;
}
delete globalThis.SubtleCrypto;
delete globalThis.CryptoKey;
"
  } else {
    ""
  };
  format!(
    "\
globalThis.location = {{
  href: {href},
  search: {search},
  hash: \"\",
  pathname: {pathname},
  protocol: {protocol},
  host: {host},
  hostname: {hostname},
  port: {port},
  origin: {origin},
  toString: function() {{ return this.href; }}
}};
{strip_subtle}
"
  )
}

fn merge_outcomes(parts: Vec<Outcome>) -> Outcome {
  let mut tests = Vec::new();
  let mut status = 0;
  let mut message = String::new();
  let mut kept = false;
  for part in parts {
    if optional_variant_skip(&part) {
      continue;
    }
    kept = true;
    match part {
      Outcome::Error(error) => return Outcome::Error(error),
      Outcome::Report {
        status: part_status,
        message: part_message,
        tests: part_tests,
      } => {
        if part_status != 0 && part_status != 3 {
          status = part_status;
          if message.is_empty() {
            message = part_message;
          }
        } else if message.is_empty() {
          message = part_message;
        }
        tests.extend(part_tests);
      }
    }
  }
  if !kept {
    return Outcome::Report {
      status: 3,
      message: String::new(),
      tests,
    };
  }
  Outcome::Report {
    status,
    message,
    tests,
  }
}

/// `promise_setup` turns `assert_implements_optional` into harness status 1.
/// A variant that never started its subtests is not a file failure.
fn optional_variant_skip(outcome: &Outcome) -> bool {
  let Outcome::Report {
    status,
    message,
    tests,
  } = outcome
  else {
    return false;
  };
  *status == 1
    && message.contains("OptionalFeatureUnsupportedError:")
    && tests
      .iter()
      .all(|test| test.status == 3 || test.status == 4)
}

fn push_meta_scripts(
  suite: &Path,
  key: &str,
  source: &str,
  scripts: &mut Vec<String>,
  base: Option<&str>,
) -> Result<(), String> {
  for script in meta_scripts(source) {
    push_support(suite, key, &script, scripts, base)?;
  }
  Ok(())
}

fn meta_scripts(source: &str) -> Vec<String> {
  let mut scripts = Vec::new();
  for line in header_lines(source) {
    let Some(value) = line.strip_prefix("script=") else {
      continue;
    };
    scripts.push(value.trim().to_string());
  }
  scripts
}

struct HtmlScript {
  external: Option<String>,
  body: String,
  id: Option<String>,
  worklet: bool,
  /// A classic script or a module. A shader or other data block is not run.
  executable: bool,
}

/// `document.createElement("canvas")` is an `OffscreenCanvas`. The historical
/// context name in `common.js` selects WebGL 1. The product global has no
/// `document`.
const WEBGL_CANVAS_DOCUMENT: &str = r#"
(function () {
  var canvases = [];
  function makeCanvas() {
    var canvas = new OffscreenCanvas(300, 150);
    var real = canvas.getContext;
    canvas.getContext = function (type, attrs) {
      if (type === "experimental-webgl") {
        type = "webgl";
      }
      return real.call(canvas, type, attrs);
    };
    canvases.push(canvas);
    return canvas;
  }
  globalThis.document = {
    createElement: function (tag) {
      if (String(tag).toLowerCase() === "canvas") {
        return makeCanvas();
      }
      return { nodeName: String(tag).toUpperCase() };
    },
    querySelector: function (selector) {
      return selector === "canvas" ? canvases[0] || null : null;
    },
    getElementById: function () {
      return null;
    },
    getElementsByTagName: function (name) {
      if (String(name).toLowerCase() === "canvas") {
        return canvases.slice();
      }
      return [];
    }
  };
})();
"#;

fn push_html_scripts(
  suite: &Path,
  key: &str,
  source: &str,
  scripts: &mut Vec<String>,
  base: Option<&str>,
) -> Result<(), String> {
  let found = html_scripts(source);
  if key.starts_with("webgl/") {
    scripts.push(WEBGL_CANVAS_DOCUMENT.to_string());
  }
  let needs_shim = found.iter().any(|script| script.worklet);
  let mut shim_done = false;
  for script in &found {
    if let Some(src) = &script.external {
      if script.executable
        && !src.ends_with("testharness.js")
        && !src.ends_with("testharnessreport.js")
      {
        push_support(suite, key, src, scripts, base)?;
      }
      continue;
    }
    // A worklet is not executable. Its body stays in the document shim.
    if !script.executable {
      continue;
    }
    if needs_shim && !shim_done {
      scripts.push(document_shim(&found));
      shim_done = true;
    }
    scripts.push(script.body.clone());
  }
  if needs_shim && !shim_done {
    scripts.push(document_shim(&found));
  }
  Ok(())
}

fn html_scripts(source: &str) -> Vec<HtmlScript> {
  let lower = source.to_ascii_lowercase();
  let mut found = Vec::new();
  let mut cursor = 0;
  while let Some(offset) = lower[cursor..].find("<script") {
    let start = cursor + offset;
    let Some(header_end) = lower[start..].find('>') else {
      break;
    };
    let header_end = start + header_end;
    let header = &source[start..=header_end];
    let header_lower = &lower[start..=header_end];
    let id = script_attr(header, "id");
    let worklet = script_attr(header, "type")
      .is_some_and(|value| value.eq_ignore_ascii_case("worklet"));
    let executable = script_executable(header);
    if let Some(src) = script_src(header) {
      found.push(HtmlScript {
        external: Some(src),
        body: String::new(),
        id,
        worklet,
        executable,
      });
      cursor = header_end + 1;
      continue;
    }
    if header_lower.contains("src=") {
      cursor = header_end + 1;
      continue;
    }
    let Some(close) = lower[header_end..].find("</script") else {
      break;
    };
    let body_start = header_end + 1;
    let body_end = header_end + close;
    found.push(HtmlScript {
      external: None,
      body: source[body_start..body_end].to_string(),
      id,
      worklet,
      executable,
    });
    cursor = body_end;
  }
  found
}

fn document_shim(scripts: &[HtmlScript]) -> String {
  let mut entries = String::new();
  let mut count = 0;
  for script in scripts {
    let Some(id) = &script.id else {
      continue;
    };
    if count > 0 {
      entries.push(',');
    }
    count += 1;
    entries.push_str(&js_string(id));
    entries.push(':');
    entries.push_str(&js_string(&script.body));
  }
  format!(
    "var document = {{ querySelector(selector) {{ const scripts = {{ {entries} }}; const match = /^script#(.+)$/.exec(String(selector)); if (!match || !Object.prototype.hasOwnProperty.call(scripts, match[1])) return null; const text = scripts[match[1]]; return {{ innerText: text, textContent: text }}; }} }};"
  )
}

fn js_string(text: &str) -> String {
  let mut out = String::from("\"");
  for ch in text.chars() {
    match ch {
      '\\' => out.push_str("\\\\"),
      '"' => out.push_str("\\\""),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      '\u{2028}' => out.push_str("\\u2028"),
      '\u{2029}' => out.push_str("\\u2029"),
      ch if ch.is_control() => {
        out.push_str(&format!("\\u{:04x}", ch as u32));
      }
      ch => out.push(ch),
    }
  }
  out.push('"');
  out
}

/// A missing or empty type is a classic script. `module` and a JavaScript
/// MIME type run. `x-shader/x-vertex` and `worklet` do not.
fn script_executable(header: &str) -> bool {
  let Some(value) = script_attr(header, "type") else {
    return true;
  };
  let value = value.trim();
  if value.is_empty() {
    return true;
  }
  let essence = value
    .split(';')
    .next()
    .unwrap_or(value)
    .trim()
    .to_ascii_lowercase();
  essence == "module"
    || matches!(
      essence.as_str(),
      "text/javascript"
        | "application/javascript"
        | "text/ecmascript"
        | "application/ecmascript"
        | "text/jscript"
        | "text/livescript"
        | "application/x-javascript"
        | "application/x-ecmascript"
        | "text/x-javascript"
        | "text/x-ecmascript"
        | "text/javascript1.0"
        | "text/javascript1.1"
        | "text/javascript1.2"
        | "text/javascript1.3"
        | "text/javascript1.4"
        | "text/javascript1.5"
    )
}

fn script_attr(header: &str, name: &str) -> Option<String> {
  let lower = header.to_ascii_lowercase();
  let needle = format!("{name}=");
  let index = lower.find(&needle)?;
  let rest = header[index + needle.len()..].trim_start();
  let quote = rest.chars().next()?;
  if quote == '"' || quote == '\'' {
    let rest = &rest[quote.len_utf8()..];
    let end = rest.find(quote)?;
    return Some(rest[..end].to_string());
  }
  let end = rest
    .find(|ch: char| ch.is_whitespace() || ch == '>' || ch == '/')
    .unwrap_or(rest.len());
  Some(rest[..end].to_string())
}

fn script_src(header: &str) -> Option<String> {
  let lower = header.to_ascii_lowercase();
  let index = lower.find("src=")?;
  let rest = header[index + 4..].trim_start();
  let quote = rest.chars().next()?;
  if quote == '"' || quote == '\'' {
    let rest = &rest[1..];
    let end = rest.find(quote)?;
    return Some(rest[..end].to_string());
  }
  let end = rest
    .find(|ch: char| ch.is_whitespace() || ch == '>')
    .unwrap_or(rest.len());
  Some(rest[..end].to_string())
}

fn push_support(
  suite: &Path,
  key: &str,
  specifier: &str,
  scripts: &mut Vec<String>,
  base: Option<&str>,
) -> Result<(), String> {
  // wpt serve rewrites this historical name to the webidl2 build.
  let specifier = if specifier == "/resources/WebIDLParser.js" {
    "/resources/webidl2/lib/webidl2.js"
  } else {
    specifier
  };
  let path = if let Some(absolute) = specifier.strip_prefix('/') {
    suite.join(absolute)
  } else {
    let parent = Path::new(key).parent().unwrap_or(Path::new(""));
    suite.join(parent).join(specifier)
  };
  let text = fs::read_to_string(&path)
    .map_err(|_| format!("missing script {specifier}"))?;
  if text.contains("{{")
    && let Some(base) = base
    && let Some(substituted) = fetch_substituted(base, key, specifier)
  {
    scripts.push(substituted);
    return Ok(());
  }
  scripts.push(text);
  Ok(())
}

fn fetch_substituted(base: &str, key: &str, specifier: &str) -> Option<String> {
  let url = script_url(base, key, specifier)?;
  let output = Command::new("curl")
    .args(["-fsS", "--max-time", "10", &url])
    .output()
    .ok()?;
  if !output.status.success() {
    return None;
  }
  String::from_utf8(output.stdout).ok()
}

fn script_url(base: &str, key: &str, specifier: &str) -> Option<String> {
  let parts: Vec<&str> = if let Some(absolute) = specifier.strip_prefix('/') {
    absolute
      .split('/')
      .filter(|part| !part.is_empty())
      .collect()
  } else {
    let mut parts: Vec<&str> = Path::new(key)
      .parent()
      .unwrap_or(Path::new(""))
      .components()
      .filter_map(|component| component.as_os_str().to_str())
      .collect();
    for part in specifier.split('/') {
      if part.is_empty() || part == "." {
        continue;
      }
      if part == ".." {
        parts.pop();
      } else {
        parts.push(part);
      }
    }
    parts
  };
  Some(format!(
    "{}/{}",
    base.trim_end_matches('/'),
    parts.join("/")
  ))
}

fn timeout_long(source: &str) -> bool {
  meta_value(source, "timeout").is_some_and(|value| value == "long")
    || source.contains("content=\"long\"")
    || source.contains("content=long")
}

fn meta_value(source: &str, name: &str) -> Option<String> {
  let prefix = format!("{name}=");
  header_lines(source).find_map(|line| {
    line
      .strip_prefix(&prefix)
      .map(|value| value.trim().to_string())
  })
}

fn header_lines(source: &str) -> impl Iterator<Item = String> + '_ {
  source
    .lines()
    .map(|line| line.trim().to_string())
    .take_while(|line| {
      line.is_empty()
        || line.starts_with("//")
        || line.starts_with("/*")
        || line.starts_with('*')
    })
    .filter_map(|line| {
      let line = line.trim_start_matches("//").trim();
      line
        .strip_prefix("META:")
        .map(|value| value.trim().to_string())
    })
}

fn parse_report(json: &str) -> Outcome {
  let Ok(value) = serde_json::from_str::<Value>(json) else {
    return Outcome::Error(format!("bad harness report: {json}"));
  };
  let status = value.get("status").and_then(Value::as_i64).unwrap_or(1);
  let message = value
    .get("message")
    .and_then(Value::as_str)
    .unwrap_or("")
    .to_string();
  let mut tests = Vec::new();
  if let Some(list) = value.get("tests").and_then(Value::as_array) {
    for test in list {
      tests.push(Subtest {
        name: test
          .get("name")
          .and_then(Value::as_str)
          .unwrap_or("")
          .to_string(),
        status: test.get("status").and_then(Value::as_i64).unwrap_or(1),
        message: test
          .get("message")
          .and_then(Value::as_str)
          .unwrap_or("")
          .to_string(),
      });
    }
  }
  Outcome::Report {
    status,
    message,
    tests,
  }
}

impl Platform {
  fn host() -> Self {
    match std::env::consts::OS {
      "linux" => Self::Linux,
      "macos" => Self::Macos,
      "windows" => Self::Windows,
      other => panic!("unsupported WPT platform {other}"),
    }
  }

  fn as_str(self) -> &'static str {
    match self {
      Self::Linux => "linux",
      Self::Macos => "macos",
      Self::Windows => "windows",
    }
  }
}

fn ignored_everywhere(expect: &Expect) -> bool {
  matches!(expect.ignore, Note::All { .. })
}

const PLATFORMS: [Platform; 3] =
  [Platform::Linux, Platform::Macos, Platform::Windows];

fn noted_on(note: &Note, host: Platform) -> bool {
  match note {
    Note::No => false,
    Note::All { .. } => true,
    Note::Clauses(clauses) => {
      clauses.iter().any(|clause| clause.platform == host)
    }
  }
}

fn platform_index(platform: Platform) -> usize {
  match platform {
    Platform::Linux => 0,
    Platform::Macos => 1,
    Platform::Windows => 2,
  }
}

/// Update keeps an all-host reason. Clauses that share one reason widen
/// to that all-host ignore. When the reasons differ, `fallback` is the
/// reason.
fn preserve_runner_ignore(previous: Option<&Expect>, fallback: &str) -> Expect {
  let reason = match previous.map(|expect| &expect.ignore) {
    Some(Note::All { reason }) => reason.clone(),
    Some(note) => shared_reason(note, fallback),
    _ => fallback.to_string(),
  };
  Expect {
    result: FileResult::Pass,
    ignore: Note::All { reason },
    flaky: Note::No,
  }
}

fn shared_reason(note: &Note, fallback: &str) -> String {
  let Note::Clauses(clauses) = note else {
    return fallback.to_string();
  };
  let mut found = None;
  for clause in clauses {
    match &found {
      None => found = Some(clause.reason.clone()),
      Some(previous) if previous == &clause.reason => {}
      Some(_) => return fallback.to_string(),
    }
  }
  found.unwrap_or_else(|| fallback.to_string())
}

/// Record `actual` for this host. Ignores for other hosts stay.
/// `no_ignore` drops the ignore that covered this host. `flaky` stays.
fn merge_observation(
  previous: Option<&Expect>,
  actual: FileResult,
  no_ignore: bool,
  host: Platform,
) -> Expect {
  let ignore = match previous.map(|expect| &expect.ignore) {
    Some(ignore) => retain_note(ignore, no_ignore, host),
    None => Note::No,
  };
  let flaky = previous
    .map(|expect| expect.flaky.clone())
    .unwrap_or(Note::No);
  Expect {
    result: normalize_result(actual),
    ignore,
    flaky,
  }
}

fn normalize_result(actual: FileResult) -> FileResult {
  match actual {
    FileResult::Failures(mut names) => {
      names.sort();
      names.dedup();
      if names.is_empty() {
        FileResult::Pass
      } else {
        FileResult::Failures(names)
      }
    }
    other => other,
  }
}

fn retain_note(note: &Note, drop_host: bool, host: Platform) -> Note {
  if drop_host {
    subtract_host(note, host)
  } else {
    note.clone()
  }
}

/// Drop the operating system that just ran.
fn subtract_host(note: &Note, host: Platform) -> Note {
  match note {
    Note::No => Note::No,
    Note::All { .. } => Note::No,
    Note::Clauses(clauses) => {
      let mut slots = expand(clauses);
      slots[platform_index(host)] = None;
      compact(&slots)
    }
  }
}

fn expand(clauses: &[Clause]) -> [Option<String>; 3] {
  let mut slots: [Option<String>; 3] = [None, None, None];
  for clause in clauses {
    fill(
      &mut slots,
      clause.platform,
      clause.reason.clone(),
      "",
      "ignore",
    );
  }
  slots
}

fn expect_of(outcome: &Outcome) -> FileResult {
  match outcome {
    Outcome::Error(_) => FileResult::Fail,
    Outcome::Report { status, tests, .. } => {
      if *status != 0 && *status != 3 {
        return FileResult::Fail;
      }
      let mut failed: Vec<String> = tests
        .iter()
        .filter(|test| test.status != 0 && test.status != 4)
        .map(|test| test.name.clone())
        .collect();
      failed.sort();
      failed.dedup();
      if failed.is_empty() {
        FileResult::Pass
      } else {
        FileResult::Failures(failed)
      }
    }
  }
}

fn expectation_matches(expect: &Expect, outcome: &Outcome) -> bool {
  let actual = expect_of(outcome);
  match &expect.result {
    FileResult::Pass => actual == FileResult::Pass,
    FileResult::Fail => actual != FileResult::Pass,
    FileResult::Failures(required) => match actual {
      FileResult::Failures(actual) => actual == *required,
      _ => false,
    },
  }
}

fn summarize(outcome: &Outcome) -> String {
  match outcome {
    Outcome::Error(error) => format!("error: {}", truncate(error)),
    Outcome::Report {
      status,
      message,
      tests,
    } => {
      let failed: Vec<&str> = tests
        .iter()
        .filter(|test| test.status != 0 && test.status != 4)
        .map(|test| test.name.as_str())
        .take(4)
        .collect();
      let detail = tests
        .iter()
        .find(|test| test.status != 0 && test.status != 4)
        .map(|test| test.message.as_str())
        .unwrap_or("");
      format!(
        "status {status} ({} subtests, failed {failed:?}) {} {}",
        tests.len(),
        truncate(message),
        truncate(detail)
      )
    }
  }
}

fn truncate(text: &str) -> String {
  let text = text.replace('\n', " ");
  if text.chars().count() > 180 {
    format!("{}…", text.chars().take(180).collect::<String>())
  } else {
    text
  }
}

fn format_expect(expect: &Expect) -> String {
  let result = match &expect.result {
    FileResult::Pass => "pass".to_string(),
    FileResult::Fail => "file failure".to_string(),
    FileResult::Failures(names) => format!("failures {names:?}"),
  };
  let result = format_note(&result, "flaky", &expect.flaky);
  format_note(&result, "ignored", &expect.ignore)
}

fn format_note(result: &str, label: &str, note: &Note) -> String {
  match note {
    Note::No => result.to_string(),
    Note::All { reason } => {
      if result == "pass" {
        format!("{label} ({reason})")
      } else {
        format!("{result}, {label} ({reason})")
      }
    }
    Note::Clauses(clauses) => {
      format!("{result}, {label} on {}", format_clauses(clauses))
    }
  }
}

fn format_clauses(clauses: &[Clause]) -> String {
  let slots = expand(clauses);
  match shared_slot_reason(&slots) {
    Some(reason) => format!("{} ({reason})", os_list(&slots)),
    None => clauses
      .iter()
      .map(|clause| format!("{} ({})", clause.platform.as_str(), clause.reason))
      .collect::<Vec<_>>()
      .join(", "),
  }
}

fn os_list(slots: &[Option<String>]) -> String {
  PLATFORMS
    .iter()
    .enumerate()
    .filter(|(index, _)| slots[*index].is_some())
    .map(|(_, platform)| platform.as_str())
    .collect::<Vec<_>>()
    .join(", ")
}

fn read_expectations(path: &Path, update: bool) -> BTreeMap<String, Expect> {
  if !path.exists() {
    if update {
      return BTreeMap::new();
    }
    return BTreeMap::new();
  }
  let text = fs::read_to_string(path).unwrap_or_else(|error| {
    panic!("read {}: {error}", path.display());
  });
  let Ok(Value::Object(map)) = serde_json::from_str(&text) else {
    panic!("{} is not a JSON object", path.display());
  };
  let mut expectations = BTreeMap::new();
  for (key, value) in map {
    expectations.insert(key.clone(), parse_expect(&key, value));
  }
  expectations
}

fn parse_expect(key: &str, value: Value) -> Expect {
  match value {
    Value::Bool(true) => Expect {
      result: FileResult::Pass,
      ignore: Note::No,
      flaky: Note::No,
    },
    Value::Bool(false) => Expect {
      result: FileResult::Fail,
      ignore: Note::No,
      flaky: Note::No,
    },
    Value::Object(map) => parse_expect_object(key, map),
    other => panic!("{key}: unsupported expectation {other}"),
  }
}

fn parse_expect_object(
  key: &str,
  map: serde_json::Map<String, Value>,
) -> Expect {
  if map.contains_key("fail") {
    panic!("{key}: use false for a whole-file failure");
  }
  for name in map.keys() {
    match name.as_str() {
      "ignore" | "flaky" | "expectedFailures" => {}
      "reason" => {
        panic!("{key}: write the reason as the value of ignore or flaky")
      }
      other => panic!("{key}: unsupported expectation field {other}"),
    }
  }
  let ignore = parse_mark(key, "ignore", map.get("ignore"));
  let flaky = parse_mark(key, "flaky", map.get("flaky"));
  if matches!(ignore, Note::All { .. }) && !matches!(flaky, Note::No) {
    panic!("{key}: an all-platform ignore cannot combine with flaky");
  }
  if matches!(flaky, Note::All { .. }) && !matches!(ignore, Note::No) {
    panic!("{key}: an all-platform flaky cannot combine with ignore");
  }
  if notes_overlap(&ignore, &flaky) {
    panic!("{key}: ignore and flaky cover the same host");
  }
  let has_failures = map.contains_key("expectedFailures");
  if matches!(ignore, Note::All { .. }) && has_failures {
    panic!("{key}: an all-platform ignore cannot set expectedFailures");
  }
  let names = if let Some(list) = map.get("expectedFailures") {
    let Some(list) = list.as_array() else {
      panic!("{key}: expectedFailures must be an array");
    };
    parse_failure_names(key, list)
  } else {
    Vec::new()
  };
  let result = if has_failures {
    FileResult::Failures(names)
  } else {
    FileResult::Pass
  };
  Expect {
    result,
    ignore,
    flaky,
  }
}

fn notes_overlap(left: &Note, right: &Note) -> bool {
  if matches!(left, Note::No) || matches!(right, Note::No) {
    return false;
  }
  PLATFORMS
    .iter()
    .any(|platform| noted_on(left, *platform) && noted_on(right, *platform))
}

fn parse_failure_names(key: &str, list: &[Value]) -> Vec<String> {
  let mut names = Vec::new();
  for item in list {
    let Value::String(name) = item else {
      panic!("{key}: expectedFailures entries must be strings");
    };
    names.push(name.clone());
  }
  names.sort();
  names.dedup();
  names
}

fn parse_mark(key: &str, label: &str, value: Option<&Value>) -> Note {
  match value {
    None => Note::No,
    Some(Value::String(text)) => Note::All {
      reason: nonempty_reason(key, label, text),
    },
    Some(Value::Object(conditions)) => parse_conditions(key, label, conditions),
    Some(_) => {
      panic!("{key}: {label} must be a reason string or a condition object")
    }
  }
}

fn parse_conditions(
  key: &str,
  label: &str,
  value: &serde_json::Map<String, Value>,
) -> Note {
  let mut reason = None;
  let mut operating_systems = None;
  for (name, entry) in value {
    match name.as_str() {
      "reason" => reason = Some(parse_reason_value(key, label, entry)),
      "os" => operating_systems = Some(parse_os_list(key, label, entry)),
      _ => panic!("{key}: {label} field must be reason or os"),
    }
  }
  let Some(reason) = reason else {
    panic!("{key}: {label} needs a reason");
  };
  let Some(platforms) = operating_systems else {
    panic!("{key}: {label} needs os");
  };
  let mut slots: [Option<String>; 3] = [None, None, None];
  for platform in platforms {
    fill(&mut slots, platform, reason.clone(), key, label);
  }
  compact(&slots)
}

fn parse_reason_value(key: &str, label: &str, entry: &Value) -> String {
  let Value::String(text) = entry else {
    panic!("{key}: {label} reason must be a string");
  };
  nonempty_reason(key, label, text)
}

fn parse_os_list(key: &str, label: &str, entry: &Value) -> Vec<Platform> {
  let Value::Array(items) = entry else {
    panic!("{key}: {label} os must be an array");
  };
  if items.is_empty() {
    panic!("{key}: {label} os must not be empty");
  }
  let mut seen = [false; 3];
  let mut platforms = Vec::new();
  for item in items {
    let platform = match item.as_str() {
      Some("linux") => Platform::Linux,
      Some("macos") => Platform::Macos,
      Some("windows") => Platform::Windows,
      _ => panic!("{key}: os must be \"linux\", \"macos\", or \"windows\""),
    };
    let index = platform_index(platform);
    if seen[index] {
      panic!("{key}: {label} names {} twice", platform.as_str());
    }
    seen[index] = true;
    platforms.push(platform);
  }
  platforms
}

fn fill(
  slots: &mut [Option<String>; 3],
  platform: Platform,
  reason: String,
  key: &str,
  label: &str,
) {
  let index = platform_index(platform);
  match &slots[index] {
    Some(previous) if previous != &reason => {
      panic!("{key}: {label} gives two reasons for one host");
    }
    Some(_) => {}
    None => slots[index] = Some(reason),
  }
}

fn compact(slots: &[Option<String>; 3]) -> Note {
  if slots.iter().all(Option::is_none) {
    return Note::No;
  }
  if slots.iter().all(Option::is_some)
    && let Some(reason) = shared_slot_reason(slots)
  {
    return Note::All { reason };
  }
  let mut clauses = Vec::new();
  for (index, slot) in slots.iter().enumerate() {
    let Some(reason) = slot else {
      continue;
    };
    clauses.push(Clause {
      platform: PLATFORMS[index],
      reason: reason.clone(),
    });
  }
  if clauses.is_empty() {
    Note::No
  } else {
    Note::Clauses(clauses)
  }
}

fn shared_slot_reason(slots: &[Option<String>]) -> Option<String> {
  let mut found = None;
  for slot in slots {
    let Some(reason) = slot else {
      continue;
    };
    match &found {
      None => found = Some(reason.clone()),
      Some(previous) if previous == reason => {}
      Some(_) => return None,
    }
  }
  found
}

fn nonempty_reason(key: &str, label: &str, text: &str) -> String {
  let text = text.trim();
  if text.is_empty() {
    panic!("{key}: {label} must not be empty");
  }
  text.to_string()
}

fn write_expectations(path: &Path, expectations: &BTreeMap<String, Expect>) {
  let mut map = serde_json::Map::new();
  for (key, expect) in expectations {
    map.insert(key.clone(), expect_json(expect));
  }
  let text = pretty_json(&Value::Object(map));
  fs::write(path, format!("{text}\n")).expect("write expectations");
}

fn expect_json(expect: &Expect) -> Value {
  if matches!(expect.ignore, Note::All { .. }) {
    return note_object("ignore", &expect.ignore);
  }
  // A whole-file failure is `false` and stands alone.
  if matches!(expect.result, FileResult::Fail) {
    return Value::Bool(false);
  }
  let failures = failure_array(expect);
  if matches!(expect.ignore, Note::No) && matches!(expect.flaky, Note::No) {
    return match &expect.result {
      FileResult::Pass => Value::Bool(true),
      FileResult::Failures(_) => {
        json!({"expectedFailures": failures.expect("failure names")})
      }
      FileResult::Fail => Value::Bool(false),
    };
  }
  if matches!(expect.flaky, Note::All { .. })
    && matches!(expect.result, FileResult::Pass)
    && failures.is_none()
  {
    return note_object("flaky", &expect.flaky);
  }
  let mut map = serde_json::Map::new();
  if let Some(list) = failures {
    map.insert("expectedFailures".to_string(), list);
  }
  insert_note(&mut map, "flaky", &expect.flaky);
  insert_note(&mut map, "ignore", &expect.ignore);
  Value::Object(map)
}

fn failure_array(expect: &Expect) -> Option<Value> {
  let FileResult::Failures(names) = &expect.result else {
    return None;
  };
  Some(Value::Array(
    names.iter().cloned().map(Value::String).collect(),
  ))
}

/// `serde_json::Map` sorts keys. A condition object is written `reason`,
/// then `os`. Every other object keeps sorted keys, which is what
/// `to_string_pretty` emits.
fn pretty_json(value: &Value) -> String {
  let mut out = String::new();
  write_json(&mut out, value, 0);
  out
}

fn write_json(out: &mut String, value: &Value, indent: usize) {
  match value {
    Value::Null => out.push_str("null"),
    Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
    Value::Number(number) => out.push_str(&number.to_string()),
    Value::String(text) => {
      out.push_str(&serde_json::to_string(text).expect("string"));
    }
    Value::Array(items) if items.is_empty() => out.push_str("[]"),
    Value::Array(items) => {
      out.push_str("[\n");
      for (index, item) in items.iter().enumerate() {
        if index > 0 {
          out.push_str(",\n");
        }
        push_indent(out, indent + 1);
        write_json(out, item, indent + 1);
      }
      out.push('\n');
      push_indent(out, indent);
      out.push(']');
    }
    Value::Object(map) if map.is_empty() => out.push_str("{}"),
    Value::Object(map) => {
      let keys = object_keys(map);
      out.push_str("{\n");
      for (index, key) in keys.iter().enumerate() {
        if index > 0 {
          out.push_str(",\n");
        }
        push_indent(out, indent + 1);
        out.push_str(&serde_json::to_string(key).expect("key"));
        out.push_str(": ");
        write_json(out, &map[key], indent + 1);
      }
      out.push('\n');
      push_indent(out, indent);
      out.push('}');
    }
  }
}

fn object_keys(map: &serde_json::Map<String, Value>) -> Vec<String> {
  let note = map.contains_key("reason")
    && map
      .keys()
      .all(|key| matches!(key.as_str(), "reason" | "os"));
  if note {
    ["reason", "os"]
      .into_iter()
      .filter(|key| map.contains_key(*key))
      .map(str::to_string)
      .collect()
  } else {
    map.keys().cloned().collect()
  }
}

fn push_indent(out: &mut String, level: usize) {
  for _ in 0..level {
    out.push_str("  ");
  }
}

fn note_object(name: &str, note: &Note) -> Value {
  let Note::All { reason } = note else {
    unreachable!("all-platform note");
  };
  json!({ name: reason })
}

fn insert_note(
  map: &mut serde_json::Map<String, Value>,
  name: &str,
  note: &Note,
) {
  match note {
    Note::No => {}
    Note::All { reason } => {
      map.insert(name.to_string(), Value::String(reason.clone()));
    }
    Note::Clauses(clauses) => {
      map.insert(name.to_string(), clauses_json(clauses));
    }
  }
}

fn clauses_json(clauses: &[Clause]) -> Value {
  let slots = expand(clauses);
  let Some(reason) = shared_slot_reason(&slots) else {
    panic!("a condition records one reason");
  };
  let os: Vec<Value> = PLATFORMS
    .iter()
    .enumerate()
    .filter(|(index, _)| slots[*index].is_some())
    .map(|(_, platform)| Value::String(platform.as_str().to_string()))
    .collect();
  if os.len() == PLATFORMS.len() {
    panic!("a condition that covers every host is a string");
  }
  if os.is_empty() {
    panic!("a condition records one reason");
  }
  let mut map = serde_json::Map::new();
  map.insert("reason".to_string(), Value::String(reason));
  map.insert("os".to_string(), Value::Array(os));
  Value::Object(map)
}

#[test]
fn optional_variant_skip_does_not_fail_the_file() {
  let passed = Outcome::Report {
    status: 0,
    message: String::new(),
    tests: vec![Subtest {
      name: "Test decoding".to_string(),
      status: 0,
      message: String::new(),
    }],
  };
  let skipped = Outcome::Report {
    status: 1,
    message: "Error: OptionalFeatureUnsupportedError: mp3 unsupported"
      .to_string(),
    tests: vec![Subtest {
      name: "Test decoding".to_string(),
      status: 3,
      message: String::new(),
    }],
  };
  assert_eq!(
    expect_of(&merge_outcomes(vec![passed, skipped])),
    FileResult::Pass
  );
  let broken = Outcome::Report {
    status: 1,
    message: "Error: boom".to_string(),
    tests: vec![Subtest {
      name: "Test decoding".to_string(),
      status: 3,
      message: String::new(),
    }],
  };
  assert_eq!(expect_of(&merge_outcomes(vec![broken])), FileResult::Fail);
  let mixed = Outcome::Report {
    status: 1,
    message: "Error: OptionalFeatureUnsupportedError: mp3 unsupported"
      .to_string(),
    tests: vec![Subtest {
      name: "Test decoding".to_string(),
      status: 1,
      message: "failed".to_string(),
    }],
  };
  assert_eq!(expect_of(&merge_outcomes(vec![mixed])), FileResult::Fail);
}

#[test]
fn expectation_ignore_reason_round_trips() {
  let value = json!({"ignore": "Needs a document"});
  let expect = parse_expect("example.js", value.clone());
  assert!(ignored_everywhere(&expect));
  assert!(noted_on(&expect.ignore, Platform::Linux));
  assert!(noted_on(&expect.ignore, Platform::Macos));
  assert!(noted_on(&expect.ignore, Platform::Windows));
  assert_eq!(expect_json(&expect), value);
  let spaced =
    parse_expect("example.js", json!({"ignore": "  Needs a document  "}));
  assert_eq!(expect_json(&spaced), value);
}

#[test]
fn expectation_platform_ignore_round_trips() {
  let value = json!({
    "expectedFailures": ["interlaced"],
    "ignore": {
      "reason": "No hardware decoder.",
      "os": ["linux", "windows"]
    }
  });
  let swapped = json!({
    "expectedFailures": ["interlaced"],
    "ignore": {
      "reason": "No hardware decoder.",
      "os": ["windows", "linux"]
    }
  });
  let expect = parse_expect("example.js", swapped);
  assert!(noted_on(&expect.ignore, Platform::Linux));
  assert!(noted_on(&expect.ignore, Platform::Windows));
  assert!(!noted_on(&expect.ignore, Platform::Macos));
  assert!(!ignored_everywhere(&expect));
  assert_eq!(expect_json(&expect), value);
}

#[test]
fn expectation_bool_and_failures_round_trip() {
  assert_eq!(
    expect_json(&parse_expect("example.js", json!(true))),
    json!(true)
  );
  assert_eq!(
    expect_json(&parse_expect("example.js", json!(false))),
    json!(false)
  );
  assert_eq!(
    expect_json(&parse_expect(
      "example.js",
      json!({"ignore": "Needs a document"}),
    )),
    json!({"ignore": "Needs a document"})
  );
  let parsed =
    parse_expect("example.js", json!({"expectedFailures": ["b", "a", "a"]}));
  assert_eq!(
    expect_json(&parsed),
    json!({"expectedFailures": ["a", "b"]})
  );
  assert_eq!(
    expect_json(&parse_expect(
      "example.js",
      json!({"expectedFailures": [""]}),
    )),
    json!({"expectedFailures": [""]})
  );
}

#[test]
fn expectation_update_keeps_reason_and_other_platforms() {
  let documented =
    parse_expect("example.js", json!({"ignore": "Needs a document"}));
  assert_eq!(
    expect_json(&preserve_runner_ignore(
      Some(&documented),
      "The runner skips this file."
    )),
    json!({"ignore": "Needs a document"})
  );
  let linux = parse_expect(
    "example.js",
    json!({"ignore": {"reason": "No VA-API.", "os": ["linux"]}}),
  );
  assert_eq!(
    expect_json(&preserve_runner_ignore(
      Some(&linux),
      "The runner skips this file."
    )),
    json!({"ignore": "No VA-API."})
  );
  let split = Expect {
    result: FileResult::Pass,
    ignore: Note::Clauses(vec![
      Clause {
        platform: Platform::Linux,
        reason: "No VA-API.".to_string(),
      },
      Clause {
        platform: Platform::Windows,
        reason: "No DXVA.".to_string(),
      },
    ]),
    flaky: Note::No,
  };
  assert_eq!(
    expect_json(&preserve_runner_ignore(
      Some(&split),
      "The runner skips this file."
    )),
    json!({"ignore": "The runner skips this file."})
  );

  let previous = parse_expect(
    "example.js",
    json!({"ignore": {"reason": "No VA-API.", "os": ["linux"]}}),
  );
  let observed = merge_observation(
    Some(&previous),
    FileResult::Failures(vec!["one".to_string()]),
    false,
    Platform::Macos,
  );
  assert_eq!(
    expect_json(&observed),
    json!({
      "expectedFailures": ["one"],
      "ignore": {"reason": "No VA-API.", "os": ["linux"]}
    })
  );
  let forced =
    merge_observation(Some(&previous), FileResult::Pass, true, Platform::Linux);
  assert_eq!(expect_json(&forced), json!(true));
  let file_failure = merge_observation(
    Some(&previous),
    FileResult::Fail,
    false,
    Platform::Macos,
  );
  assert_eq!(expect_json(&file_failure), json!(false));
  let whole = parse_expect("example.js", json!(false));
  assert!(!expectation_matches(
    &whole,
    &Outcome::Report {
      status: 0,
      message: String::new(),
      tests: Vec::new(),
    },
  ));
  assert!(expectation_matches(
    &whole,
    &Outcome::Error("boom".to_string()),
  ));
}

#[test]
fn expectation_platform_names_match_the_host() {
  assert_eq!(Platform::host().as_str(), std::env::consts::OS);
}

#[test]
#[should_panic(expected = "os must be \"linux\", \"macos\", or \"windows\"")]
fn expectation_rejects_darwin_as_a_platform() {
  parse_expect(
    "example.js",
    json!({"ignore": {"reason": "VideoToolbox", "os": ["darwin"]}}),
  );
}

#[test]
#[should_panic(expected = "ignore must not be empty")]
fn expectation_rejects_an_empty_reason() {
  parse_expect("example.js", json!({"ignore": "  "}));
}

#[test]
#[should_panic(expected = "write the reason as the value of ignore or flaky")]
fn expectation_rejects_a_sibling_reason() {
  parse_expect(
    "example.js",
    json!({"ignore": "No VA-API", "reason": "No VA-API"}),
  );
}

#[test]
#[should_panic(expected = "must be a reason string or a condition object")]
fn expectation_rejects_an_ignore_without_a_reason() {
  parse_expect("example.js", json!({"ignore": true}));
}

#[test]
#[should_panic(expected = "ignore needs a reason")]
fn expectation_rejects_a_condition_without_a_reason() {
  parse_expect("example.js", json!({"ignore": {"os": ["linux"]}}));
}

#[test]
#[should_panic(expected = "ignore field must be reason or os")]
fn expectation_rejects_a_gpu_field() {
  parse_expect(
    "example.js",
    json!({"ignore": {"reason": "No GPU.", "gpu": false}}),
  );
}

#[test]
#[should_panic(expected = "ignore needs os")]
fn expectation_rejects_a_reason_without_os() {
  parse_expect("example.js", json!({"ignore": {"reason": "No GPU."}}));
}

#[test]
#[should_panic(expected = "ignore os must not be empty")]
fn expectation_rejects_an_empty_os_list() {
  parse_expect(
    "example.js",
    json!({"ignore": {"reason": "No GPU.", "os": []}}),
  );
}

#[test]
#[should_panic(expected = "ignore names linux twice")]
fn expectation_rejects_a_repeated_os() {
  parse_expect(
    "example.js",
    json!({"ignore": {"reason": "No GPU.", "os": ["linux", "linux"]}}),
  );
}

#[test]
#[should_panic(expected = "expectedFailures entries must be strings")]
fn expectation_rejects_an_object_in_expected_failures() {
  parse_expect(
    "example.js",
    json!({"expectedFailures": [{"name": "hardware"}]}),
  );
}

#[test]
fn expectation_flaky_round_trips() {
  let value = json!({
    "expectedFailures": ["Cookie should be set"],
    "flaky": {
      "reason": "The handshake does not finish.",
      "os": ["macos"]
    }
  });
  let expect = parse_expect("example.js", value.clone());
  assert!(noted_on(&expect.flaky, Platform::Macos));
  assert!(!noted_on(&expect.flaky, Platform::Linux));
  assert_eq!(expect_json(&expect), value);
  let everywhere = json!({"flaky": "The handshake does not finish."});
  assert_eq!(
    expect_json(&parse_expect("example.js", everywhere.clone())),
    everywhere
  );
  let repeated = json!({
    "flaky": {
      "reason": "The handshake does not finish.",
      "os": ["windows", "macos", "linux"]
    }
  });
  assert_eq!(
    expect_json(&parse_expect("example.js", repeated)),
    everywhere
  );
}

#[test]
fn expectation_update_keeps_flaky() {
  let previous = parse_expect(
    "example.js",
    json!({
      "flaky": {
        "reason": "The handshake does not finish.",
        "os": ["macos"]
      },
      "ignore": {"reason": "No VA-API.", "os": ["linux"]}
    }),
  );
  let observed = merge_observation(
    Some(&previous),
    FileResult::Pass,
    false,
    Platform::Windows,
  );
  assert_eq!(
    expect_json(&observed),
    json!({
      "flaky": {
        "reason": "The handshake does not finish.",
        "os": ["macos"]
      },
      "ignore": {"reason": "No VA-API.", "os": ["linux"]}
    })
  );
}

#[test]
#[should_panic(expected = "cover the same host")]
fn expectation_rejects_ignore_and_flaky_on_one_platform() {
  parse_expect(
    "example.js",
    json!({
      "ignore": {"reason": "Skipped.", "os": ["macos"]},
      "flaky": {"reason": "Sometimes hangs.", "os": ["macos"]}
    }),
  );
}

#[test]
#[should_panic(expected = "use false for a whole-file failure")]
fn expectation_rejects_fail_without_a_platform() {
  parse_expect("example.js", json!({"fail": true}));
}

#[test]
#[should_panic(expected = "an all-platform ignore cannot set expectedFailures")]
fn expectation_rejects_failures_on_an_all_platform_ignore() {
  parse_expect(
    "example.js",
    json!({
      "ignore": "Needs a document",
      "expectedFailures": ["name"]
    }),
  );
}

fn failure_report(names: &[&str]) -> Outcome {
  let mut tests = vec![Subtest {
    name: "passes".to_string(),
    status: 0,
    message: String::new(),
  }];
  for name in names {
    tests.push(Subtest {
      name: (*name).to_string(),
      status: 1,
      message: "failed".to_string(),
    });
  }
  Outcome::Report {
    status: 0,
    message: String::new(),
    tests,
  }
}

#[test]
fn expectation_matches_the_named_failures() {
  let expect =
    parse_expect("example.js", json!({"expectedFailures": ["real failure"]}));
  assert!(expectation_matches(
    &expect,
    &failure_report(&["real failure"]),
  ));
  assert!(!expectation_matches(
    &expect,
    &failure_report(&["real failure", "other"]),
  ));
  assert!(!expectation_matches(&expect, &failure_report(&[])));
}

#[test]
fn expectation_note_object_orders_reason_first() {
  let leaf = json!({
    "expectedFailures": ["b", "a"],
    "ignore": "Needs a document"
  });
  assert_eq!(
    pretty_json(&leaf),
    serde_json::to_string_pretty(&leaf).expect("json")
  );
  let note = json!({
    "ignore": {"os": ["linux", "windows"], "reason": "No VA-API."}
  });
  let text = pretty_json(&note);
  let reason = text.find("\"reason\"").expect("reason");
  let os = text.find("\"os\"").expect("os");
  assert!(reason < os);
  assert!(!text.contains("\"gpu\""));
}

#[test]
fn expectation_update_drops_only_the_host_that_ran() {
  let previous = parse_expect(
    "example.js",
    json!({
      "ignore": {"reason": "No VA-API.", "os": ["linux", "windows"]}
    }),
  );
  assert_eq!(
    expect_json(&merge_observation(
      Some(&previous),
      FileResult::Pass,
      true,
      Platform::Linux,
    )),
    json!({"ignore": {"reason": "No VA-API.", "os": ["windows"]}})
  );
}

#[test]
#[should_panic(expected = "a condition records one reason")]
fn expectation_writer_rejects_two_reasons() {
  let expect = Expect {
    result: FileResult::Pass,
    ignore: Note::Clauses(vec![
      Clause {
        platform: Platform::Linux,
        reason: "No VA-API.".to_string(),
      },
      Clause {
        platform: Platform::Windows,
        reason: "No DXVA.".to_string(),
      },
    ]),
    flaky: Note::No,
  };
  expect_json(&expect);
}

#[test]
fn webgl_shader_scripts_are_not_evaluated() {
  let source = r#"
    <script id="vshader" type="x-shader/x-vertex">
    uniform mat2 m2;
    </script>
    <script type="text/javascript">var ready = true;</script>
    <script>var plain = true;</script>
    <script type="module">var modular = true;</script>
  "#;
  let found = html_scripts(source);
  assert!(found.iter().any(|script| {
    script.id.as_deref() == Some("vshader") && script.body.contains("mat2")
  }));
  assert!(
    !found
      .iter()
      .any(|script| { script.executable && script.body.contains("mat2") })
  );
  let mut scripts = Vec::new();
  push_html_scripts(
    Path::new("."),
    "webgl/uniformMatrixNfv.html",
    source,
    &mut scripts,
    None,
  )
  .expect("inline");
  assert!(scripts.iter().any(|script| script.contains("var ready")));
  assert!(scripts.iter().any(|script| script.contains("var plain")));
  assert!(scripts.iter().any(|script| script.contains("var modular")));
  assert!(!scripts.iter().any(|script| script.contains("mat2")));
}

#[test]
fn webgl_canvas_pages_run() {
  let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
  let suite = root.join("tests/wpt/suite");
  let page = suite.join("webgl/bufferSubData.html");
  assert_eq!(
    classify(&page, "webgl/bufferSubData.html"),
    Some(Kind::Html)
  );
  let image = suite.join("webgl/texImage2D-image-not-loaded.html");
  let image_key = "webgl/texImage2D-image-not-loaded.html";
  assert_eq!(classify(&image, image_key), Some(Kind::Ignore));
  assert_eq!(
    skip_reason(&image, image_key),
    "The runner has no HTML image element."
  );
  let reftest =
    suite.join("webgl/blitFramebuffer-presents-drawing-buffer.html");
  let reftest_key = "webgl/blitFramebuffer-presents-drawing-buffer.html";
  assert_eq!(classify(&reftest, reftest_key), Some(Kind::Ignore));
  assert_eq!(
    skip_reason(&reftest, reftest_key),
    "The file is not a testharness document."
  );
}

#[test]
fn runner_skip_reasons_match_the_classifier() {
  let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
  let suite = root.join("tests/wpt/suite");
  let expectations = root.join("tests/wpt/expectations");
  for entry in fs::read_dir(&expectations).expect("expectations") {
    let path = entry.expect("entry").path();
    if !path.extension().is_some_and(|ext| ext == "json") {
      continue;
    }
    for (key, expect) in read_expectations(&path, false) {
      let file = suite.join(&key);
      if classify(&file, &key) != Some(Kind::Ignore) {
        continue;
      }
      let Note::All { reason } = &expect.ignore else {
        panic!("{key}: a runner skip is an all-platform ignore");
      };
      assert_eq!(reason, &skip_reason(&file, &key), "{key}");
      assert!(matches!(expect.flaky, Note::No), "{key}");
    }
  }
}

#[test]
fn expectation_files_parse() {
  let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .join("../../tests/wpt/expectations");
  let mut count = 0;
  for entry in fs::read_dir(&root).expect("expectations") {
    let path = entry.expect("entry").path();
    if path.extension().is_some_and(|ext| ext == "json") {
      count += read_expectations(&path, false).len();
    }
  }
  assert!(count > 0);
}

//! Khronos WebGL conformance slice.
//!
//! `tests/webgl/suite` is the upstream `sdk/tests` pin. This cargo test
//! builds a test-only canvas page and runs each enrolled HTML file with
//! `yuzuko run`. There is no `yuzuko` subcommand for the suite.
//!
//! `tests/webgl/expectations/<category>.json` uses the WebGPU CTS leaf
//! schema: `true`, `false`, or `{"ignore": ...}`. The file name is the
//! directory before the first slash, so `conformance/` lands in
//! `conformance.json` and `conformance2/` lands in `conformance2.json`.
//! `YUZUKO_WEBGL_CTS_UPDATE=1` rewrites the category files that ran.
//! `YUZUKO_WEBGL_CTS_FILTER` runs paths that contain the filter. A filtered
//! update keeps keys that did not run. `YUZUKO_WEBGL_CTS_NO_IGNORE=1` runs
//! ignored files.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use serde_json::json;

const MARKER: &str = "YUZUKO_WEBGL_CTS ";

/// Paths under `sdk/tests`. One passing file from each required category.
const ENROLLED: &[&str] = &[
  "conformance/state/gl-enable-enum-test.html",
  "conformance/buffers/buffer-bind-test.html",
  "conformance/attribs/gl-vertexattribpointer.html",
  "conformance/textures/misc/tex-image-with-invalid-data.html",
  "conformance/glsl/misc/empty_main.vert.html",
  "conformance/rendering/gl-clear.html",
  "conformance2/vertex_arrays/vertex-array-object.html",
  "conformance2/rendering/framebuffer-completeness-unaffected.html",
  "conformance2/uniforms/query-uniform-blocks-after-shader-detach.html",
];

const PLATFORMS: [Platform; 3] =
  [Platform::Linux, Platform::Macos, Platform::Windows];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Expect {
  pass: bool,
  ignore: Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Note {
  No,
  All { reason: String },
  Clauses(Vec<Clause>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Clause {
  platform: Platform,
  reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
  Linux,
  Macos,
  Windows,
}

struct CanvasEl {
  id: String,
  width: u32,
  height: u32,
}

struct DomNode {
  id: String,
  tag: String,
  type_name: String,
  text: String,
}

struct Page {
  title: String,
  href: String,
  pathname: String,
  canvases: Vec<CanvasEl>,
  nodes: Vec<DomNode>,
  source: String,
}

#[test]
fn webgl_cts_expectations_match() {
  let update = env_flag("YUZUKO_WEBGL_CTS_UPDATE");
  let no_ignore = env_flag("YUZUKO_WEBGL_CTS_NO_IGNORE");
  let host = Platform::host();
  let filter = std::env::var("YUZUKO_WEBGL_CTS_FILTER")
    .ok()
    .filter(|value| !value.is_empty());
  let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
  let suite = workspace.join("tests/webgl/suite");
  assert!(
    suite.join("sdk/tests/js/js-test-pre.js").is_file(),
    "missing {}. The WebGL suite submodule is tests/webgl/suite.",
    suite.display()
  );
  let expectations = workspace.join("tests/webgl/expectations");
  let selected = select(&filter);
  let mut saved: BTreeMap<String, BTreeMap<String, Expect>> = BTreeMap::new();
  for key in &selected {
    let category = suite_name(key).to_string();
    if saved.contains_key(&category) {
      continue;
    }
    let path = expectations.join(format!("{category}.json"));
    saved.insert(
      category.clone(),
      read_expectations(&path, update, &category),
    );
  }
  let mut observed = BTreeMap::new();
  for key in &selected {
    let category = suite_name(key);
    if !no_ignore
      && saved
        .get(category)
        .and_then(|cases| cases.get(key))
        .is_some_and(|expect| noted_on(&expect.ignore, host))
    {
      continue;
    }
    let file = suite.join("sdk/tests").join(key);
    let ran = run_page(&workspace, &file, key);
    observed.insert(key.clone(), ran);
  }
  if update {
    for (key, passed) in &observed {
      let category = suite_name(key).to_string();
      if !saved.contains_key(&category) {
        let path = expectations.join(format!("{category}.json"));
        saved
          .insert(category.clone(), read_expectations(&path, true, &category));
      }
      let next = merge_observation(
        saved.get(&category).and_then(|cases| cases.get(key)),
        *passed,
        no_ignore,
        host,
      );
      saved
        .get_mut(&category)
        .expect("category")
        .insert(key.clone(), next);
    }
    for (category, cases) in &mut saved {
      if filter.is_none() {
        cases.retain(|key, _| {
          ENROLLED.contains(&key.as_str()) || observed.contains_key(key)
        });
      }
      let path = expectations.join(format!("{category}.json"));
      if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("expectations directory");
      }
      write_expectations(&path, cases);
    }
    return;
  }
  let mut mismatches = Vec::new();
  for (key, passed) in &observed {
    let category = suite_name(key);
    match saved.get(category).and_then(|cases| cases.get(key)) {
      Some(expect) if noted_on(&expect.ignore, host) => {
        mismatches.push(format!("{key}: ignored on {} but ran", host.as_str()));
      }
      Some(expect) if expect.pass == *passed => {}
      Some(expect) => {
        let wanted = if expect.pass { "pass" } else { "fail" };
        let got = if *passed { "pass" } else { "fail" };
        mismatches.push(format!("{key}: expected {wanted}, observed {got}"));
      }
      None => mismatches.push(format!("{key}: missing expectation")),
    }
  }
  if filter.is_none() {
    for cases in saved.values() {
      for key in cases.keys() {
        if !observed.contains_key(key)
          && !cases
            .get(key)
            .is_some_and(|expect| noted_on(&expect.ignore, host))
        {
          mismatches.push(format!("{key}: expected case did not run"));
        }
      }
    }
  }
  assert!(
    mismatches.is_empty(),
    "{} WebGL CTS expectation mismatch(es)\n{}",
    mismatches.len(),
    mismatches.join("\n")
  );
}

fn select(filter: &Option<String>) -> Vec<String> {
  let Some(needle) = filter else {
    return ENROLLED.iter().map(|path| (*path).to_string()).collect();
  };
  let matched: Vec<String> = ENROLLED
    .iter()
    .filter(|path| path.contains(needle))
    .map(|path| (*path).to_string())
    .collect();
  if matched.is_empty() {
    vec![needle.clone()]
  } else {
    matched
  }
}

fn run_page(workspace: &Path, file: &Path, key: &str) -> bool {
  let page = load_page(file, key).unwrap_or_else(|error| {
    panic!("{}: {error}", file.display());
  });
  let runner = RunnerFile::create(&page);
  let output = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace)
    .args(["run", "-A"])
    .arg(&runner.path)
    .output()
    .expect("spawn yuzuko");
  let stdout = String::from_utf8_lossy(&output.stdout);
  let stderr = String::from_utf8_lossy(&output.stderr);
  let Some(line) = stdout.lines().find(|line| line.starts_with(MARKER)) else {
    panic!(
      "{key}: no WebGL CTS marker\nstatus {:?}\n{stdout}\n{stderr}",
      output.status.code()
    );
  };
  let body = &line[MARKER.len()..];
  let value: Value = serde_json::from_str(body)
    .unwrap_or_else(|error| panic!("{key}: {error}\n{body}"));
  let pass = value.get("pass").and_then(Value::as_u64).unwrap_or(0);
  let fail = value.get("fail").and_then(Value::as_u64).unwrap_or(1);
  let ok = output.status.success() && fail == 0 && pass > 0;
  if !ok {
    eprintln!("{key}: pass {pass} fail {fail}\n{stdout}\n{stderr}");
  }
  ok
}

fn load_page(file: &Path, key: &str) -> Result<Page, String> {
  let html = fs::read_to_string(file)
    .map_err(|error| format!("read {}: {error}", file.display()))?;
  let html = html.trim_start_matches('\u{feff}');
  let base = file.parent().ok_or("html has no directory")?;
  let mut title = String::new();
  let mut canvases = Vec::new();
  let mut nodes = Vec::new();
  let mut sources = Vec::new();
  let mut index = 0;
  while let Some(at) = html[index..].find('<') {
    let start = index + at;
    if html[start..].starts_with("<!--") {
      index = html[start..]
        .find("-->")
        .map(|end| start + end + 3)
        .unwrap_or(html.len());
      continue;
    }
    let (name, attrs, open_end) = parse_open(html, start)?;
    let name = name.to_ascii_lowercase();
    if name == "script" {
      let close = find_close(html, open_end, "script")?;
      let body = &html[open_end..close];
      let type_name = attr(&attrs, "type");
      let id = attr(&attrs, "id");
      if executable(&type_name) {
        if let Some(src) = attrs.get("src") {
          let path = base.join(src);
          let text = fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
          sources.push(text);
        } else {
          sources.push(body.to_string());
        }
      } else if !id.is_empty() {
        nodes.push(DomNode {
          id,
          tag: "script".to_string(),
          type_name,
          text: body.to_string(),
        });
      }
      index = close + "</script>".len();
      continue;
    }
    if name == "canvas" {
      let id = attr(&attrs, "id");
      let width = attr(&attrs, "width").parse().unwrap_or(300);
      let height = attr(&attrs, "height").parse().unwrap_or(150);
      canvases.push(CanvasEl { id, width, height });
    }
    if name == "title" {
      let close = find_close(html, open_end, "title")?;
      title = html[open_end..close].trim().to_string();
      index = close + "</title>".len();
      continue;
    }
    index = open_end;
  }
  let (href, pathname) = page_location(key);
  Ok(Page {
    title,
    href,
    pathname,
    canvases,
    nodes,
    source: sources.join("\n"),
  })
}

fn executable(type_name: &str) -> bool {
  let type_name = type_name.trim().to_ascii_lowercase();
  type_name.is_empty()
    || type_name == "text/javascript"
    || type_name == "application/javascript"
}

fn attr(attrs: &BTreeMap<String, String>, name: &str) -> String {
  attrs.get(name).cloned().unwrap_or_default()
}

fn parse_open(
  html: &str,
  start: usize,
) -> Result<(String, BTreeMap<String, String>, usize), String> {
  let bytes = html.as_bytes();
  let mut index = start + 1;
  while index < bytes.len() && bytes[index].is_ascii_whitespace() {
    index += 1;
  }
  let name_at = index;
  while index < bytes.len()
    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-')
  {
    index += 1;
  }
  if name_at == index {
    return Ok((String::new(), BTreeMap::new(), start + 1));
  }
  let name = html[name_at..index].to_string();
  let mut attrs = BTreeMap::new();
  loop {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
      index += 1;
    }
    if index >= bytes.len() {
      return Err("unclosed tag".to_string());
    }
    if bytes[index] == b'>' {
      return Ok((name, attrs, index + 1));
    }
    if bytes[index] == b'/' {
      index += 1;
      continue;
    }
    let key_at = index;
    while index < bytes.len()
      && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-')
    {
      index += 1;
    }
    let key = html[key_at..index].to_ascii_lowercase();
    if key.is_empty() {
      index += 1;
      continue;
    }
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
      index += 1;
    }
    if index >= bytes.len() || bytes[index] != b'=' {
      if !key.is_empty() {
        attrs.insert(key, String::new());
      }
      continue;
    }
    index += 1;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
      index += 1;
    }
    if index >= bytes.len() {
      return Err("attribute has no value".to_string());
    }
    let quote = bytes[index];
    if quote == b'"' || quote == b'\'' {
      index += 1;
      let value_at = index;
      while index < bytes.len() && bytes[index] != quote {
        index += 1;
      }
      attrs.insert(key, html[value_at..index].to_string());
      if index < bytes.len() {
        index += 1;
      }
    } else {
      let value_at = index;
      while index < bytes.len()
        && !bytes[index].is_ascii_whitespace()
        && bytes[index] != b'>'
      {
        index += 1;
      }
      attrs.insert(key, html[value_at..index].to_string());
    }
  }
}

fn find_close(html: &str, from: usize, name: &str) -> Result<usize, String> {
  let marker = format!("</{name}");
  let rest = html.get(from..).ok_or("tag body is out of range")?;
  let Some(at) = rest.to_ascii_lowercase().find(&marker) else {
    return Err(format!("missing </{name}>"));
  };
  Ok(from + at)
}

struct RunnerFile {
  path: PathBuf,
}

impl RunnerFile {
  fn create(page: &Page) -> Self {
    let path = std::env::temp_dir()
      .join(format!("yuzuko-webgl-cts-{}.js", std::process::id()));
    fs::write(&path, runner_source(page)).expect("write webgl cts runner");
    Self { path }
  }
}

impl Drop for RunnerFile {
  fn drop(&mut self) {
    let _ = fs::remove_file(&self.path);
  }
}

fn runner_source(page: &Page) -> String {
  let payload = json!({
    "title": page.title,
    "href": page.href,
    "pathname": page.pathname,
    "canvases": page.canvases.iter().map(|canvas| json!({
      "id": canvas.id,
      "width": canvas.width,
      "height": canvas.height,
    })).collect::<Vec<_>>(),
    "nodes": page.nodes.iter().map(|node| json!({
      "id": node.id,
      "tag": node.tag,
      "type": node.type_name,
      "text": node.text,
    })).collect::<Vec<_>>(),
  });
  RUNNER
    .replace(
      "YUZUKO_WEBGL_PAGE",
      &serde_json::to_string(&payload).expect("page"),
    )
    .replace(
      "YUZUKO_WEBGL_SOURCE",
      &serde_json::to_string(&page.source).expect("source"),
    )
}

const RUNNER: &str = r#"
const page = YUZUKO_WEBGL_PAGE;
const source = YUZUKO_WEBGL_SOURCE;

function element(tag) {
  const node = {
    tagName: String(tag).toUpperCase(),
    id: "",
    type: "",
    src: "",
    text: "",
    textContent: "",
    innerHTML: "",
    width: 0,
    height: 0,
    style: {},
    children: [],
  };
  node.classList = { add() {}, remove() {}, toggle() {} };
  node.addEventListener = () => {};
  node.removeEventListener = () => {};
  node.firstChild = null;
  node.appendChild = (child) => {
    node.children.push(child);
    node.firstChild = node.children[0];
    return child;
  };
  node.replaceChild = (next, previous) => {
    const index = node.children.indexOf(previous);
    if (index >= 0) {
      node.children[index] = next;
    } else {
      node.children.push(next);
    }
    node.firstChild = node.children[0] ?? null;
    return previous;
  };
  node.setAttribute = (name, value) => {
    if (name === "id") node.id = String(value);
    if (name === "type") node.type = String(value);
  };
  node.getAttribute = (name) => (name === "id" ? node.id : null);
  return node;
}

const byId = new Map();
function remember(node) {
  if (node.id) byId.set(node.id, node);
  return node;
}

for (const canvas of page.canvases) {
  const node = new OffscreenCanvas(canvas.width, canvas.height);
  try {
    node.id = canvas.id;
  } catch {
    // A host canvas may reject an expando. The id map still finds it.
  }
  if (canvas.id) byId.set(canvas.id, node);
}
for (const item of page.nodes) {
  const node = element(item.tag);
  node.id = item.id;
  node.type = item.type;
  node.text = item.text;
  node.textContent = item.text;
  remember(node);
}
if (!byId.has("description")) {
  remember(Object.assign(element("div"), { id: "description" }));
}
if (!byId.has("console")) {
  remember(Object.assign(element("div"), { id: "console" }));
}
const body = element("body");

const documentShim = {
  title: page.title,
  body,
  createElement(tag) {
    if (String(tag).toLowerCase() === "canvas") {
      return new OffscreenCanvas(300, 150);
    }
    return element(tag);
  },
  createTextNode(text) {
    const node = element("text");
    node.nodeType = 3;
    node.textContent = String(text ?? "");
    node.nodeValue = node.textContent;
    return node;
  },
  getElementById(id) {
    return byId.get(id) ?? null;
  },
  getElementsByTagName() {
    return [];
  },
};

const href = page.href;
const location = {
  href,
  pathname: page.pathname,
  search: "",
  hash: "",
  toString() {
    return href;
  },
};

globalThis.document = documentShim;
globalThis.window = globalThis;
globalThis.location = location;
globalThis.parent = globalThis;

function textOf(node) {
  if (!node) return "";
  const parts = [];
  if (node.innerHTML) parts.push(String(node.innerHTML));
  if (node.nodeType === 3 && node.textContent) {
    parts.push(String(node.textContent));
  }
  if (node.children) {
    for (const child of node.children) parts.push(textOf(child));
  }
  return parts.join("\n");
}

let reported = { pass: 0, fail: 1 };
try {
  // `const RESULTS` in js-test-pre.js stays lexical to this script.
  (0, eval)(source + "\n;if (typeof RESULTS !== 'undefined') globalThis.RESULTS = RESULTS;\n");
  await new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
  const results = globalThis.RESULTS;
  if (results && typeof results.pass === "number") {
    reported = { pass: results.pass, fail: results.fail };
  }
} catch (error) {
  const message = error instanceof Error && error.stack
    ? error.stack
    : String(error);
  console.error(message);
  const results = globalThis.RESULTS;
  if (results && typeof results.pass === "number" && results.fail > 0) {
    reported = { pass: results.pass, fail: results.fail };
  } else {
    reported = { pass: 0, fail: 1 };
  }
}
if (reported.fail) {
  const detail = textOf(byId.get("console"));
  if (detail) console.warn(detail);
}
console.log("YUZUKO_WEBGL_CTS " + JSON.stringify(reported));
"#;

fn page_location(key: &str) -> (String, String) {
  let pathname = format!("/{key}");
  let href = format!("http://webgl.test{pathname}");
  (href, pathname)
}

fn env_flag(name: &str) -> bool {
  std::env::var(name).ok().is_some_and(|value| value == "1")
}

impl Platform {
  fn host() -> Self {
    match std::env::consts::OS {
      "linux" => Self::Linux,
      "macos" => Self::Macos,
      "windows" => Self::Windows,
      other => panic!("unsupported WebGL CTS platform {other}"),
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

fn noted_on(note: &Note, host: Platform) -> bool {
  match note {
    Note::No => false,
    Note::All { .. } => true,
    Note::Clauses(clauses) => {
      clauses.iter().any(|clause| clause.platform == host)
    }
  }
}

fn merge_observation(
  previous: Option<&Expect>,
  passed: bool,
  no_ignore: bool,
  host: Platform,
) -> Expect {
  let ignore = match previous.map(|expect| &expect.ignore) {
    Some(ignore) if no_ignore => subtract_host(ignore, host),
    Some(ignore) => ignore.clone(),
    None => Note::No,
  };
  if passed {
    if matches!(ignore, Note::All { .. }) {
      panic!("an all-host ignore does not combine with a result");
    }
    Expect { pass: true, ignore }
  } else {
    Expect {
      pass: false,
      ignore: Note::No,
    }
  }
}

fn subtract_host(note: &Note, host: Platform) -> Note {
  match note {
    Note::No => Note::No,
    Note::All { .. } => Note::No,
    Note::Clauses(clauses) => {
      let mut slots = [None, None, None];
      for clause in clauses {
        slots[platform_index(clause.platform)] = Some(clause.reason.clone());
      }
      slots[platform_index(host)] = None;
      compact(&slots)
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

fn compact(slots: &[Option<String>; 3]) -> Note {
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
    return Note::No;
  }
  if clauses.len() == 3
    && clauses
      .iter()
      .all(|clause| clause.reason == clauses[0].reason)
  {
    return Note::All {
      reason: clauses[0].reason.clone(),
    };
  }
  Note::Clauses(clauses)
}

/// The file name is the directory before the first slash.
/// `conformance/state/gl-enable-enum-test.html` is `conformance`.
fn suite_name(path: &str) -> &str {
  let Some((category, rest)) = path.split_once('/') else {
    panic!("{path}: a WebGL path has a category before the first slash");
  };
  let file_name = !category.is_empty()
    && !rest.is_empty()
    && category.chars().all(|character| {
      character.is_ascii_alphanumeric() || character == '_' || character == '-'
    });
  if !file_name {
    panic!("{path}: the category is not a file name");
  }
  category
}

fn read_expectations(
  path: &Path,
  update: bool,
  category: &str,
) -> BTreeMap<String, Expect> {
  if !path.exists() {
    if update {
      return BTreeMap::new();
    }
    panic!("missing {}", path.display());
  }
  let text = fs::read_to_string(path)
    .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
  let Value::Object(map) = serde_json::from_str(&text)
    .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
  else {
    panic!("{} is not a JSON object", path.display());
  };
  let mut expectations = BTreeMap::new();
  for (key, value) in map {
    let key_category = suite_name(&key);
    if key_category != category {
      panic!("{key}: this case belongs in {key_category}.json");
    }
    expectations.insert(key.clone(), parse_expect(&key, value));
  }
  expectations
}

fn parse_expect(key: &str, value: Value) -> Expect {
  match value {
    Value::Bool(pass) => Expect {
      pass,
      ignore: Note::No,
    },
    Value::Object(map) => {
      let Some(ignore) = map.get("ignore") else {
        panic!("{key}: unsupported expectation");
      };
      if map.len() != 1 {
        panic!("{key}: ignore stands alone");
      }
      Expect {
        pass: true,
        ignore: parse_note(key, ignore),
      }
    }
    other => panic!("{key}: unsupported expectation {other}"),
  }
}

fn parse_note(key: &str, value: &Value) -> Note {
  match value {
    Value::String(text) => {
      let text = text.trim();
      if text.is_empty() {
        panic!("{key}: ignore must not be empty");
      }
      Note::All {
        reason: text.to_string(),
      }
    }
    Value::Object(map) => {
      let reason = map
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
      if reason.is_empty() {
        panic!("{key}: ignore needs a reason");
      }
      let os = map
        .get("os")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{key}: ignore needs an os list"));
      if os.is_empty() {
        panic!("{key}: ignore os must not be empty");
      }
      let mut clauses = Vec::new();
      for item in os {
        let name = item.as_str().unwrap_or("");
        let platform = match name {
          "linux" => Platform::Linux,
          "macos" => Platform::Macos,
          "windows" => Platform::Windows,
          other => panic!("{key}: unknown os {other}"),
        };
        if clauses
          .iter()
          .any(|clause: &Clause| clause.platform == platform)
        {
          panic!("{key}: {name} is repeated");
        }
        clauses.push(Clause {
          platform,
          reason: reason.clone(),
        });
      }
      if clauses.len() == 3 {
        Note::All { reason }
      } else {
        Note::Clauses(clauses)
      }
    }
    _ => panic!("{key}: ignore must be a string or an object"),
  }
}

fn write_expectations(path: &Path, expectations: &BTreeMap<String, Expect>) {
  let mut map = serde_json::Map::new();
  for (key, expect) in expectations {
    map.insert(key.clone(), expect_json(expect));
  }
  let text = serde_json::to_string_pretty(&Value::Object(map)).expect("json");
  fs::write(path, format!("{text}\n")).expect("write expectations");
}

fn expect_json(expect: &Expect) -> Value {
  match &expect.ignore {
    Note::All { reason } => json!({"ignore": reason}),
    Note::Clauses(clauses) => {
      let os: Vec<&str> = clauses
        .iter()
        .map(|clause| clause.platform.as_str())
        .collect();
      json!({
        "ignore": {
          "reason": clauses[0].reason,
          "os": os,
        }
      })
    }
    Note::No => Value::Bool(expect.pass),
  }
}

#[cfg(test)]
mod parse_tests {
  use super::*;

  #[test]
  fn script_src_and_inline_stay_in_order() {
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-webgl-parse-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("js")).unwrap();
    fs::write(dir.join("js/pre.js"), "var pre = 1;\n").unwrap();
    let html = r#"<title>Sample</title>
<canvas id="c" width="2" height="3"></canvas>
<canvas id="comma" width="100", height="50"></canvas>
<script src="js/pre.js"></script>
<script id="v" type="x-shader/x-vertex">void main(){}</script>
<script>var inline = 2;</script>"#;
    let file = dir.join("case.html");
    fs::write(&file, html).unwrap();
    let page = load_page(&file, "conformance/state/case.html").unwrap();
    assert_eq!(page.title, "Sample");
    assert_eq!(page.pathname, "/conformance/state/case.html");
    assert!(page.href.ends_with("/conformance/state/case.html"));
    assert_eq!(page.canvases.len(), 2);
    assert_eq!(page.canvases[0].id, "c");
    assert_eq!(page.canvases[0].width, 2);
    assert_eq!(page.canvases[1].width, 100);
    assert_eq!(page.canvases[1].height, 50);
    assert_eq!(page.nodes.len(), 1);
    assert!(page.nodes[0].text.contains("void main"));
    assert!(page.source.contains("var pre = 1;"));
    assert!(page.source.contains("var inline = 2;"));
    let pre = page.source.find("var pre").unwrap();
    let inline = page.source.find("var inline").unwrap();
    assert!(pre < inline);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn suite_name_is_the_leading_category() {
    assert_eq!(
      suite_name("conformance/state/gl-enable-enum-test.html"),
      "conformance"
    );
    assert_eq!(
      suite_name("conformance2/vertex_arrays/vertex-array-object.html"),
      "conformance2"
    );
  }

  #[test]
  #[should_panic(
    expected = "a WebGL path has a category before the first slash"
  )]
  fn suite_name_rejects_a_path_without_a_category() {
    suite_name("gl-clear.html");
  }

  #[test]
  #[should_panic(expected = "this case belongs in conformance2.json")]
  fn expectation_file_rejects_another_category() {
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-webgl-expect-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("conformance.json");
    fs::write(&path, "{\n  \"conformance2/rendering/x.html\": true\n}\n")
      .unwrap();
    let _ = read_expectations(&path, false, "conformance");
    let _ = fs::remove_dir_all(&dir);
  }
}

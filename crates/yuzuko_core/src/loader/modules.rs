//! Module graph: oxc resolution, TypeScript erasure, and V8 module records.

pub(crate) mod dynamic;

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use oxc_resolver::{
  EnforceExtension, ModuleType, ResolveOptions, Resolver, TsconfigDiscovery,
};
use url::Url;

use crate::RuntimeError;
use crate::host::{
  self, DeferredImport, ModuleEntry, ModuleRecordKind, SyntheticSource,
};
use crate::js::define_data;
use crate::loader::typescript::prepare_source;

macro_rules! exception_text {
  ($tc:ident, $fallback:expr) => {{
    let exception = $tc.exception();
    let message = $tc.message();
    let trace = $tc.stack_trace();
    crate::loader::modules::format_exception(
      &mut *$tc, exception, message, trace, $fallback,
    )
  }};
}

pub(crate) use exception_text;

/// `Error.prototype.stack` when the thrown value has one.
pub(crate) fn exception_stack(
  scope: &mut v8::PinScope,
  exception: v8::Local<v8::Value>,
) -> Option<String> {
  let object = v8::Local::<v8::Object>::try_from(exception).ok()?;
  let key = v8::String::new(scope, "stack")?;
  let stack = object.get(scope, key.into())?;
  if !stack.is_string() {
    return None;
  }
  let text = stack.to_string(scope)?.to_rust_string_lossy(scope);
  if text.is_empty() { None } else { Some(text) }
}

pub(crate) fn format_exception(
  scope: &mut v8::PinScope,
  exception: Option<v8::Local<v8::Value>>,
  message: Option<v8::Local<v8::Message>>,
  trace: Option<v8::Local<v8::Value>>,
  fallback: &str,
) -> String {
  if let Some(exception) = exception
    && let Some(stack) = exception_stack(scope, exception)
  {
    return stack;
  }
  if let Some(trace) = trace
    && let Some(text) = trace
      .to_string(scope)
      .map(|value| value.to_rust_string_lossy(scope))
    && !text.is_empty()
  {
    return text;
  }
  let text = match exception {
    Some(value) => crate::js::rust_string_or(scope, value, fallback),
    None => fallback.to_string(),
  };
  let Some(message) = message else {
    return text;
  };
  let resource = match message.get_script_resource_name(scope) {
    Some(value) => crate::js::rust_string_or(scope, value, "(unknown)"),
    None => "(unknown)".to_string(),
  };
  match message.get_line_number(scope) {
    Some(line) => format!("{resource}:{line}: {text}"),
    None => format!("{resource}: {text}"),
  }
}

pub fn resolver() -> Resolver {
  Resolver::new(ResolveOptions {
    tsconfig: Some(TsconfigDiscovery::Auto),
    condition_names: vec!["import".into(), "default".into()],
    extensions: vec![
      ".ts".into(),
      ".mts".into(),
      ".js".into(),
      ".mjs".into(),
      ".json".into(),
      ".wasm".into(),
    ],
    extension_alias: vec![
      (".js".into(), vec![".ts".into(), ".js".into()]),
      (".mjs".into(), vec![".mts".into(), ".mjs".into()]),
    ],
    enforce_extension: EnforceExtension::Disabled,
    main_fields: vec!["module".into(), "main".into()],
    module_type: true,
    ..ResolveOptions::default()
  })
}

pub fn compile_entry(
  scope: &mut v8::PinScope<'_, '_>,
  path: &Path,
) -> Result<v8::Global<v8::Module>, RuntimeError> {
  let path = absolute(path)?;
  let url = file_url(&path)?;
  let module = compile_path(scope, &path, &path, &url, None)?;
  Ok(v8::Global::new(scope, module))
}

enum ModuleRun {
  Value(v8::Global<v8::Value>),
  Thrown(v8::Global<v8::Value>),
}

pub fn instantiate_and_evaluate<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  module: v8::Local<'a, v8::Module>,
) -> Result<v8::Local<'a, v8::Value>, RuntimeError> {
  match run_module(scope, module)? {
    ModuleRun::Value(value) => Ok(v8::Local::new(scope, value)),
    ModuleRun::Thrown(thrown) => {
      if let Some(code) = crate::sys::process::exit_code() {
        return Err(RuntimeError::exit(code));
      }
      let thrown = v8::Local::new(scope, thrown);
      let text = exception_stack(scope, thrown).unwrap_or_else(|| {
        thrown
          .to_string(scope)
          .map(|text| text.to_rust_string_lossy(scope))
          .unwrap_or_else(|| "failed to evaluate module".to_string())
      });
      Err(RuntimeError::message(text))
    }
  }
}

fn run_module(
  scope: &mut v8::PinScope,
  module: v8::Local<v8::Module>,
) -> Result<ModuleRun, RuntimeError> {
  let outcome = {
    v8::tc_scope!(let tc, scope);
    if module
      .instantiate_module2(tc, resolve_callback, source_callback)
      .is_none()
    {
      if let Some(code) = crate::sys::process::exit_code() {
        return Err(RuntimeError::exit(code));
      }
      if tc.has_terminated() {
        return Err(RuntimeError::terminated());
      }
      if let Some(exception) = tc.exception() {
        return Ok(ModuleRun::Thrown(v8::Global::new(tc, exception)));
      }
      let text = exception_text!(tc, "failed to instantiate module");
      return Err(RuntimeError::message(text));
    }
    match module.evaluate(tc) {
      Some(value) => ModuleRun::Value(v8::Global::new(tc, value)),
      None => {
        if let Some(code) = crate::sys::process::exit_code() {
          return Err(RuntimeError::exit(code));
        }
        if tc.has_terminated() {
          return Err(RuntimeError::terminated());
        }
        if let Some(exception) = tc.exception() {
          ModuleRun::Thrown(v8::Global::new(tc, exception))
        } else {
          let text = exception_text!(tc, "failed to evaluate module");
          return Err(RuntimeError::message(text));
        }
      }
    }
  };
  if matches!(&outcome, ModuleRun::Value(_)) {
    record_wasm_namespaces(scope);
  }
  Ok(outcome)
}

/// Sync Wasm wrappers store their instance before `evaluate` returns.
/// Point the evaluated namespace and the deferred namespace at that instance.
/// `WebAssembly.namespaceInstance` calls this again on a miss, so a module
/// that evaluates later through `import defer` is still found.
pub(crate) fn record_wasm_namespaces(scope: &mut v8::PinScope) {
  let stored = host::with(|state| state.wasm_instances.clone());
  let Some(stored) = stored else {
    return;
  };
  let modules = host::with(|state| {
    state
      .modules
      .values()
      .filter(|entry| entry.kind == ModuleRecordKind::Source)
      .map(|entry| (entry.url.clone(), entry.module.clone()))
      .collect::<Vec<_>>()
  });
  v8::tc_scope!(let scope, scope);
  let map = v8::Local::new(scope, stored);
  if map.size() == 0 {
    return;
  }
  for (url, module) in modules {
    let Some(key) = v8::String::new(scope, &url) else {
      return;
    };
    let Some(instance) = map.get(scope, key.into()) else {
      return;
    };
    if instance.is_null_or_undefined() {
      continue;
    }
    let module = v8::Local::new(scope, module);
    if !module_linked(module) {
      continue;
    }
    let namespace = module.get_module_namespace();
    let namespace = v8::Global::new(scope, namespace);
    let namespace = v8::Local::new(scope, namespace);
    if map.set(scope, namespace, instance).is_none() {
      return;
    }
    let deferred =
      module.get_module_namespace_with_phase(v8::ModuleImportPhase::kDefer);
    let deferred = v8::Global::new(scope, deferred);
    let deferred = v8::Local::new(scope, deferred);
    if map.set(scope, deferred, instance).is_none() {
      return;
    }
  }
}

fn module_linked(module: v8::Local<v8::Module>) -> bool {
  matches!(
    module.get_status(),
    v8::ModuleStatus::Instantiated
      | v8::ModuleStatus::Evaluating
      | v8::ModuleStatus::Evaluated
      | v8::ModuleStatus::Errored
  )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EvalKind {
  Script,
  Wasm,
  Json,
}

fn compile_path<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  path: &Path,
  label: &Path,
  url: &str,
  attributes: Option<&str>,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  match plan_module(scope, path, label, url, attributes)? {
    Plan::Module(module) => Ok(module),
    Plan::Read(pending) => {
      let content = read_content(*pending)?;
      finish_module(scope, content)
    }
  }
}

/// How a load starts.
enum Plan<'a> {
  /// The module map already has it.
  Module(v8::Local<'a, v8::Module>),
  Read(Box<PendingRead>),
}

/// An opened module file that passed its checks and has not been read.
struct PendingRead {
  file: fs::File,
  path: PathBuf,
  url: String,
  form: Form,
}

/// What the module is made from.
enum Form {
  Text,
  Bytes,
  Wasm,
  Json,
  /// With the file's time and length, and the code erased from it before,
  /// when they still match.
  Script {
    stamp: (SystemTime, u64),
    erased: Option<String>,
  },
}

/// A module file that has been read and needs only the realm.
struct Content {
  path: PathBuf,
  url: String,
  data: Data,
}

enum Data {
  Text(Vec<u8>),
  Bytes(Vec<u8>),
  Wasm(Vec<u8>),
  Json(String),
  Script {
    stamp: (SystemTime, u64),
    code: String,
  },
}

impl Content {
  fn url(&self) -> &str {
    &self.url
  }
}

/// Checks a load and opens its file, without reading it.
fn plan_module<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  path: &Path,
  label: &Path,
  url: &str,
  attributes: Option<&str>,
) -> Result<Plan<'a>, RuntimeError> {
  // Note before the read so a file that fails to compile is still watched.
  crate::watch::note(path);
  // `label` is the path the importer named. The resolver may already have
  // followed a symlink, and the rejection must not report that target.
  let gate = if same_module_file(label, path) {
    label
  } else {
    path
  };
  let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
  let kind = module_kind(attributes, extension);
  // `type` selects a raw module, including `{ type: "json" }` on a file
  // that is then parsed as a script. JavaScript and WebAssembly evaluation
  // imports stay ungated when every resolved form is that kind of file.
  // Text, bytes, and json of a recorded graph file are part of the
  // program when that file is inside the entry's directory. A non-json
  // file imported as json is included: it is already in the graph, and
  // it is then parsed as a script.
  let graph =
    matches!(attributes, Some("text" | "bytes" | "json")) && graph_allows(path);
  let granted = matches!(attributes, Some("text" | "bytes" | "json")) && !graph;
  if granted {
    permit_module_read(gate)?;
  }
  if let Some(existing) = existing_module(scope, url, kind) {
    return Ok(Plan::Module(existing));
  }
  // `type` wins over the extension, so `file.wasm` with `{ type: "text" }`
  // is the file text and `file.json` with `{ type: "bytes" }` is the raw bytes.
  let raw = ModuleRead {
    granted: !graph,
    kind: None,
    graph,
  };
  let pending = |file, form| {
    Ok(Plan::Read(Box::new(PendingRead {
      file,
      path: path.to_path_buf(),
      url: url.to_string(),
      form,
    })))
  };
  if kind == ModuleRecordKind::Text {
    return pending(open_module(path, gate, raw)?, Form::Text);
  }
  if kind == ModuleRecordKind::Bytes {
    return pending(open_module(path, gate, raw)?, Form::Bytes);
  }
  // `{ type: "json" }` on a non-json file is a script after the read check.
  // A `.wasm` file stays WebAssembly. A declaration file is not executed.
  if attributes == Some("json") && extension != "json" {
    if file_forms(gate).iter().any(|form| is_declaration(form)) {
      return Err(declaration_error(gate));
    }
    let file = open_module(path, gate, raw)?;
    let form = if extension == "wasm" {
      Form::Wasm
    } else {
      script_form(path, &file)?
    };
    return pending(file, form);
  }
  let eval = evaluation_kind(gate)?;
  let file = open_module(
    path,
    gate,
    ModuleRead {
      granted,
      kind: Some(eval),
      graph,
    },
  )?;
  let form = match eval {
    EvalKind::Wasm => Form::Wasm,
    EvalKind::Json => {
      if attributes != Some("json") {
        return Err(RuntimeError::message(format!(
          "JSON module {} must be imported with {{ type: \"json\" }}",
          gate.display()
        )));
      }
      Form::Json
    }
    EvalKind::Script => script_form(path, &file)?,
  };
  pending(file, form)
}

fn script_form(path: &Path, file: &fs::File) -> Result<Form, RuntimeError> {
  let meta = file.metadata().map_err(|error| read_error(path, error))?;
  let stamp = (
    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
    meta.len(),
  );
  let erased = host::with(|state| {
    state.strip_cache.get(path).and_then(|(time, size, code)| {
      ((*time, *size) == stamp).then(|| code.clone())
    })
  });
  Ok(Form::Script { stamp, erased })
}

impl Content {
  /// The bytes of a WebAssembly module.
  fn wasm(&self) -> Option<&[u8]> {
    match &self.data {
      Data::Wasm(bytes) => Some(bytes),
      _ => None,
    }
  }
}

/// Reads an opened module and erases TypeScript. Any thread can run it.
fn read_content(pending: PendingRead) -> Result<Content, RuntimeError> {
  let PendingRead {
    file,
    path,
    url,
    form,
  } = pending;
  let bytes = read_opened(&path, file)?;
  let utf8 = |bytes| {
    String::from_utf8(bytes).map_err(|_| {
      RuntimeError::message(format!("{} is not valid UTF-8", path.display()))
    })
  };
  let data = match form {
    Form::Text => Data::Text(bytes),
    Form::Bytes => Data::Bytes(bytes),
    Form::Wasm => Data::Wasm(bytes),
    Form::Json => Data::Json(utf8(bytes)?),
    Form::Script { stamp, erased } => {
      let source = utf8(bytes)?;
      let code = match erased {
        Some(code) => code,
        None => prepare_source(&path, &source)?,
      };
      Data::Script { stamp, code }
    }
  };
  Ok(Content { path, url, data })
}

/// Makes the module of a read file and adds it to the module map.
fn finish_module<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  content: Content,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  let Content { path, url, data } = content;
  match data {
    Data::Text(bytes) => synthetic_text(scope, &url, &path, bytes),
    Data::Bytes(bytes) => synthetic_bytes(scope, &url, &path, bytes),
    Data::Wasm(bytes) => compile_wasm(scope, &url, &path, bytes),
    Data::Json(text) => synthetic_json(scope, &url, &path, &text),
    Data::Script { stamp, code } => {
      host::with_mut(|state| {
        state
          .strip_cache
          .insert(path.clone(), (stamp.0, stamp.1, code.clone()));
      });
      compile_prepared(scope, &url, &path, &code)
    }
  }
}

/// What the opened module file must still be. The check before the open
/// looked at the path, and a symlink can change between that check and the
/// open, so the file the descriptor names is checked again.
#[derive(Clone, Copy)]
struct ModuleRead {
  /// The import needs read permission for the file.
  granted: bool,
  /// An ungated evaluation import needs the file to be this kind.
  kind: Option<EvalKind>,
  /// A text, bytes, or json file in a recorded module graph. The opened
  /// file is read without a read check only when it is still one of those
  /// files and inside the entry's directory.
  graph: bool,
}

fn read_error(path: &Path, error: std::io::Error) -> RuntimeError {
  RuntimeError::message(format!("{}: {error}", path.display()))
}

fn read_opened(
  path: &Path,
  mut file: fs::File,
) -> Result<Vec<u8>, RuntimeError> {
  use std::io::Read;
  let mut bytes = Vec::new();
  file
    .read_to_end(&mut bytes)
    .map_err(|error| read_error(path, error))?;
  Ok(bytes)
}

/// Opens `path` once and checks the opened file, which is read from that
/// descriptor. `gate` is the path the importer named, used in errors.
fn open_module(
  path: &Path,
  gate: &Path,
  check: ModuleRead,
) -> Result<fs::File, RuntimeError> {
  let file = fs::File::open(path).map_err(|error| read_error(path, error))?;
  let open = crate::permissions::permissions_are_open();
  let real = crate::sys::opened_path::opened_path(&file);
  let denied = || op_error(crate::permissions::path_not_allowed(false, gate));
  if let Some(kind) = check.kind {
    match &real {
      Ok(real) if eval_kind_of(real) != Some(kind) => {
        return Err(kind_error(gate));
      }
      Err(_) if !open => return Err(denied()),
      _ => {}
    }
  }
  // A graph file is exempt only while the descriptor still names that file.
  // A symlink swapped onto another file falls through to the read check.
  let graph_file = check.graph
    && real
      .as_ref()
      .ok()
      .is_some_and(|opened| graph_allows(opened));
  let needs_grant = !open && ((check.graph && !graph_file) || check.granted);
  if needs_grant {
    let real = real.as_ref().map_err(|_| denied())?;
    match crate::permissions::path_is_granted(false, real) {
      Ok(true) => {}
      Ok(false) => return Err(denied()),
      Err(error) => return Err(op_error(error)),
    }
  }
  Ok(file)
}

/// [`open_module`] and the read, on this thread.
fn read_module(
  path: &Path,
  gate: &Path,
  check: ModuleRead,
) -> Result<Vec<u8>, RuntimeError> {
  read_opened(path, open_module(path, gate, check)?)
}

fn compile_wasm<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  path: &Path,
  bytes: Vec<u8>,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  let source = crate::loader::wasm_module::wrapper_source(scope, url, &bytes)?;
  compile_prepared(scope, url, path, &source)
}

/// An evaluation import may read only when the lexical path and the
/// canonical target are the same kind of module. Anything else is rejected
/// before the file bytes are read.
fn evaluation_kind(path: &Path) -> Result<EvalKind, RuntimeError> {
  let forms = file_forms(path);
  if forms.iter().any(|form| is_declaration(form)) {
    return Err(declaration_error(path));
  }
  let kinds = forms
    .iter()
    .map(|form| eval_kind_of(form))
    .collect::<Vec<_>>();
  if kinds.iter().all(|kind| *kind == Some(EvalKind::Script)) {
    return Ok(EvalKind::Script);
  }
  if kinds.iter().all(|kind| *kind == Some(EvalKind::Wasm)) {
    return Ok(EvalKind::Wasm);
  }
  if kinds.iter().all(|kind| *kind == Some(EvalKind::Json)) {
    return Ok(EvalKind::Json);
  }
  Err(kind_error(path))
}

fn eval_kind_of(path: &Path) -> Option<EvalKind> {
  if is_declaration(path) {
    return None;
  }
  match path.extension().and_then(|ext| ext.to_str()) {
    Some("js" | "mjs" | "cjs" | "ts" | "mts") => Some(EvalKind::Script),
    Some("wasm") => Some(EvalKind::Wasm),
    Some("json") => Some(EvalKind::Json),
    _ => None,
  }
}

fn kind_error(path: &Path) -> RuntimeError {
  RuntimeError::message(format!(
    "{} must be imported with {{ type: \"text\" }} or {{ type: \"bytes\" }}",
    path.display()
  ))
}

fn declaration_error(path: &Path) -> RuntimeError {
  RuntimeError::message(format!(
    "cannot execute declaration file {}",
    path.display()
  ))
}

fn is_declaration(path: &Path) -> bool {
  let text = path.to_string_lossy();
  text.ends_with(".d.ts") || text.ends_with(".d.mts")
}

/// The path as named, plus its canonical path when that names a different
/// file. A missing final component keeps the parent's canonical directory.
fn file_forms(path: &Path) -> Vec<PathBuf> {
  let mut forms = vec![path.to_path_buf()];
  let real = canonicalize(path).ok().or_else(|| {
    let parent = path.parent()?;
    let name = path.file_name()?;
    if parent.as_os_str().is_empty() {
      return None;
    }
    Some(canonicalize(parent).ok()?.join(name))
  });
  if let Some(real) = real
    && real != path
  {
    forms.push(real);
  }
  forms
}

/// True when `label` and `path` are the same file. The resolver follows
/// symlinks, and the rejection still has to name the path the importer wrote.
fn same_module_file(label: &Path, path: &Path) -> bool {
  if label == path {
    return true;
  }
  let left = file_forms(label);
  let right = file_forms(path);
  left
    .iter()
    .any(|form| right.iter().any(|other| form == other))
}

/// The specifier as a path, without following a symlink. Package names have
/// no lexical path. `..` is collapsed without reading the file system, which
/// is the path the importer wrote, not the path the operating system opens.
fn lexical_request(referrer: &Path, specifier: &str) -> Option<PathBuf> {
  let joined = if specifier.starts_with("file:") {
    url_to_path(specifier).ok()?
  } else if specifier.starts_with('.') {
    referrer.parent()?.join(specifier)
  } else if Path::new(specifier).is_absolute() {
    PathBuf::from(specifier)
  } else {
    return None;
  };
  Some(lexical_normalize(&joined))
}

fn lexical_normalize(path: &Path) -> PathBuf {
  let mut out = PathBuf::new();
  for component in path.components() {
    match component {
      Component::CurDir => {}
      Component::ParentDir => {
        if matches!(out.components().next_back(), Some(Component::Normal(_))) {
          out.pop();
        }
      }
      other => out.push(other.as_os_str()),
    }
  }
  out
}

fn permit_module_read(path: &Path) -> Result<(), RuntimeError> {
  crate::permissions::check_read(path).map_err(op_error)
}

fn op_error(error: crate::op::OpError) -> RuntimeError {
  match error {
    crate::op::OpError::Dom { name, message } => {
      RuntimeError::dom(name, message)
    }
    crate::op::OpError::Type(message) | crate::op::OpError::Range(message) => {
      RuntimeError::message(message)
    }
    crate::op::OpError::Thrown(_) => {
      RuntimeError::message("The file could not be read.".to_string())
    }
  }
}

fn module_kind(attributes: Option<&str>, extension: &str) -> ModuleRecordKind {
  match attributes {
    Some("text") => ModuleRecordKind::Text,
    Some("bytes") => ModuleRecordKind::Bytes,
    Some("json") if extension == "json" => ModuleRecordKind::Json,
    _ => ModuleRecordKind::Source,
  }
}

fn compile_prepared<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  path: &Path,
  code: &str,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  let module = {
    v8::tc_scope!(let tc, scope);
    let Some(text) = v8::String::new(tc, code) else {
      return Err(RuntimeError::message(format!(
        "{} is too large to compile",
        path.display()
      )));
    };
    let name = v8::String::new(tc, url).expect("module url");
    let origin = v8::ScriptOrigin::new(
      tc,
      name.into(),
      0,
      0,
      false,
      -1,
      None,
      false,
      false,
      true,
      None,
    );
    let mut source = v8::script_compiler::Source::new(text, Some(&origin));
    match v8::script_compiler::compile_module(tc, &mut source) {
      Some(module) => v8::Global::new(tc, module),
      None => {
        let text = exception_text!(tc, &format!("failed to compile {url}"));
        return Err(RuntimeError::parse(text));
      }
    }
  };
  let module = v8::Local::new(scope, module);
  remember(scope, url, path, ModuleRecordKind::Source, module);
  Ok(module)
}

fn synthetic_json<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  path: &Path,
  text: &str,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  let name = v8::String::new(scope, url).expect("module url");
  let export_name = v8::String::new(scope, "default").expect("default");
  let module = v8::Module::create_synthetic_module(
    scope,
    name,
    &[export_name],
    evaluate_json,
  );
  Ok(bind_synthetic(
    scope,
    url,
    path,
    ModuleRecordKind::Json,
    module,
    SyntheticSource::Json(text.to_string()),
  ))
}

fn synthetic_text<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  path: &Path,
  bytes: Vec<u8>,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  let text = String::from_utf8_lossy(&bytes).into_owned();
  let name = v8::String::new(scope, url).expect("module url");
  let export_name = v8::String::new(scope, "default").expect("default");
  let module = v8::Module::create_synthetic_module(
    scope,
    name,
    &[export_name],
    evaluate_text,
  );
  Ok(bind_synthetic(
    scope,
    url,
    path,
    ModuleRecordKind::Text,
    module,
    SyntheticSource::Text(text),
  ))
}

fn synthetic_bytes<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  path: &Path,
  bytes: Vec<u8>,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  let name = v8::String::new(scope, url).expect("module url");
  let export_name = v8::String::new(scope, "default").expect("default");
  let module = v8::Module::create_synthetic_module(
    scope,
    name,
    &[export_name],
    evaluate_bytes,
  );
  Ok(bind_synthetic(
    scope,
    url,
    path,
    ModuleRecordKind::Bytes,
    module,
    SyntheticSource::Bytes(bytes),
  ))
}

fn bind_synthetic<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  path: &Path,
  kind: ModuleRecordKind,
  module: v8::Local<'a, v8::Module>,
  payload: SyntheticSource,
) -> v8::Local<'a, v8::Module> {
  let hash = module.get_identity_hash().get();
  host::with_mut(|state| {
    state.synthetic_sources.insert(hash, payload);
  });
  remember(scope, url, path, kind, module);
  module
}

fn synthetic_payload(hash: i32) -> Option<SyntheticSource> {
  host::with(|state| state.synthetic_sources.get(&hash).cloned())
}

/// The completion of a synthetic module's evaluation steps. V8 reads the
/// value as a promise when a deferred namespace evaluates the module
/// synchronously, so it must be a promise and not `undefined`.
pub(crate) fn evaluated<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Value>> {
  let resolver = crate::op::try_resolver(scope).ok()?;
  let undefined = v8::undefined(scope);
  resolver.resolve(scope, undefined.into())?;
  Some(resolver.get_promise(scope).into())
}

fn evaluate_json<'s>(
  context: v8::Local<'s, v8::Context>,
  module: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Value>> {
  v8::callback_scope!(unsafe outer, context);
  {
    let scope = &mut v8::ContextScope::new(outer, context);
    let hash = module.get_identity_hash().get();
    let text = match synthetic_payload(hash) {
      Some(SyntheticSource::Json(text)) => text,
      _ => "null".to_string(),
    };
    let source = v8::String::new(scope, &text)?;
    let value = v8::json::parse(scope, source)?;
    let name = v8::String::new(scope, "default")?;
    module.set_synthetic_module_export(scope, name, value)?;
  }
  evaluated(outer)
}

fn evaluate_text<'s>(
  context: v8::Local<'s, v8::Context>,
  module: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Value>> {
  v8::callback_scope!(unsafe outer, context);
  {
    let scope = &mut v8::ContextScope::new(outer, context);
    let hash = module.get_identity_hash().get();
    let SyntheticSource::Text(text) = synthetic_payload(hash)? else {
      return None;
    };
    let value = v8::String::new(scope, &text)?;
    let name = v8::String::new(scope, "default")?;
    module.set_synthetic_module_export(scope, name, value.into())?;
  }
  evaluated(outer)
}

fn evaluate_bytes<'s>(
  context: v8::Local<'s, v8::Context>,
  module: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Value>> {
  v8::callback_scope!(unsafe outer, context);
  {
    let scope = &mut v8::ContextScope::new(outer, context);
    let hash = module.get_identity_hash().get();
    let SyntheticSource::Bytes(bytes) = synthetic_payload(hash)? else {
      return None;
    };
    let view = immutable_uint8_array(scope, &bytes)?;
    let name = v8::String::new(scope, "default")?;
    module.set_synthetic_module_export(scope, name, view.into())?;
  }
  evaluated(outer)
}

/// rusty_v8 does not expose `MakeImmutable`. `transferToImmutable` detaches
/// the buffer it is called on and returns the immutable buffer the view uses.
fn immutable_uint8_array<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  bytes: &[u8],
) -> Option<v8::Local<'s, v8::Uint8Array>> {
  let buffer = v8::ArrayBuffer::new(scope, bytes.len());
  if !bytes.is_empty() {
    let data = buffer.data()?;
    // `data` addresses `bytes.len()` bytes of a buffer that is still attached.
    unsafe {
      std::ptr::copy_nonoverlapping(
        bytes.as_ptr(),
        data.as_ptr() as *mut u8,
        bytes.len(),
      );
    }
  }
  let key = v8::String::new(scope, "transferToImmutable")?;
  let method = buffer.get(scope, key.into())?;
  let function = v8::Local::<v8::Function>::try_from(method).ok()?;
  let transferred = function.call(scope, buffer.into(), &[])?;
  let immutable = v8::Local::<v8::ArrayBuffer>::try_from(transferred).ok()?;
  v8::Uint8Array::new(scope, immutable, 0, bytes.len())
}

fn resolve_callback<'s>(
  context: v8::Local<'s, v8::Context>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
  referrer: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
  v8::callback_scope!(unsafe scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  let spec = specifier.to_rust_string_lossy(scope);
  let referrer_hash = referrer.get_identity_hash().get();
  let referrer_path = host::module_path(referrer_hash);
  let Some(referrer_path) = referrer_path else {
    crate::js::throw_type(scope, "cannot resolve an import without a referrer");
    return None;
  };
  let attribute = import_type(scope, import_attributes);
  let compiled =
    resolve_and_compile(scope, &referrer_path, &spec, attribute.as_deref());
  match compiled {
    Ok(module) => {
      // The module handle is allocated in this callback's scope, which
      // stays on the stack until V8 copies the returned local.
      Some(unsafe {
        std::mem::transmute::<v8::Local<v8::Module>, v8::Local<'s, v8::Module>>(
          module,
        )
      })
    }
    Err(error) => {
      throw_load(scope, &error);
      None
    }
  }
}

fn source_callback<'s>(
  context: v8::Local<'s, v8::Context>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
  referrer: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Object>> {
  v8::callback_scope!(unsafe scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  let spec = specifier.to_rust_string_lossy(scope);
  let referrer_hash = referrer.get_identity_hash().get();
  let Some(referrer_path) = host::module_path(referrer_hash) else {
    crate::js::throw_type(scope, "cannot resolve an import without a referrer");
    return None;
  };
  let attribute = import_type(scope, import_attributes);
  match load_source(scope, &referrer_path, &spec, attribute.as_deref()) {
    Ok(module) => {
      // The module object is allocated in this callback's scope, which
      // stays on the stack until V8 copies the returned local.
      Some(unsafe {
        std::mem::transmute::<v8::Local<v8::Object>, v8::Local<'s, v8::Object>>(
          module,
        )
      })
    }
    Err(error) => {
      throw_load(scope, &error);
      None
    }
  }
}

const UNSUPPORTED_SOURCE_PHASE: &str = concat!(
  "import source is only supported for JavaScript, TypeScript, ",
  "and WebAssembly modules",
);

fn load_source<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  referrer: &Path,
  specifier: &str,
  attribute: Option<&str>,
) -> Result<v8::Local<'a, v8::Object>, RuntimeError> {
  if matches!(attribute, Some("text" | "bytes" | "json")) {
    return Err(RuntimeError::message(UNSUPPORTED_SOURCE_PHASE));
  }
  let (path, url) = locate(referrer, specifier)?;
  let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
  if extension == "wasm"
    || matches!(extension, "js" | "mjs" | "cjs" | "ts" | "mts")
  {
    // A `.ts` symlink to a secret file is not a source-phase module, and
    // the target is not read.
    return match evaluation_kind(&path)? {
      EvalKind::Wasm => {
        let check = ModuleRead {
          granted: false,
          kind: Some(EvalKind::Wasm),
          graph: false,
        };
        let bytes = read_module(&path, &path, check)?;
        crate::loader::wasm_module::source_object(scope, &url, &bytes)
      }
      EvalKind::Script => {
        compile_path(scope, &path, &path, &url, None)?;
        crate::loader::module_source::wrap(scope, &url)
      }
      EvalKind::Json => Err(RuntimeError::message(UNSUPPORTED_SOURCE_PHASE)),
    };
  }
  Err(RuntimeError::message(UNSUPPORTED_SOURCE_PHASE))
}

fn resolve_and_compile<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  referrer: &Path,
  specifier: &str,
  attribute: Option<&str>,
) -> Result<v8::Local<'a, v8::Module>, RuntimeError> {
  if attribute.is_none()
    && specifier == crate::loader::wasm_module::BRIDGE_SPECIFIER
    && referrer.extension().and_then(|ext| ext.to_str()) == Some("wasm")
  {
    return crate::loader::wasm_module::bridge_module(scope);
  }
  let (path, url) = locate(referrer, specifier)?;
  let label =
    lexical_request(referrer, specifier).unwrap_or_else(|| path.clone());
  compile_path(scope, &path, &label, &url, attribute)
}

fn locate(
  referrer: &Path,
  specifier: &str,
) -> Result<(PathBuf, String), RuntimeError> {
  if specifier.starts_with("node:") {
    return Err(RuntimeError::message(format!(
      "node: imports are not supported ({specifier})"
    )));
  }
  // A fragment is part of the module map key and `import.meta.url`.
  // The file path omits it. A query stays in the specifier.
  let (bare, fragment) = split_fragment(specifier);
  if bare.starts_with("file:") {
    let path = url_to_path(bare)?;
    let url = url_with_fragment(&file_url(&path)?, fragment)?;
    return Ok((path, url));
  }
  let resolved =
    host::with(|state| state.resolver.resolve_file(referrer, bare)).map_err(
      |error| {
        RuntimeError::message(format!(
          "failed to resolve \"{specifier}\" from {}: {error}",
          referrer.display()
        ))
      },
    )?;
  if matches!(
    resolved.module_type(),
    Some(ModuleType::CommonJs | ModuleType::Addon)
  ) {
    return Err(RuntimeError::message(format!(
      "cannot load {} as an ES module",
      resolved.path().display()
    )));
  }
  let path = resolved.path().to_path_buf();
  let url = url_with_fragment(&file_url(&path)?, fragment)?;
  Ok((path, url))
}

fn split_fragment(specifier: &str) -> (&str, Option<&str>) {
  // A package import is `#name`. That `#` is the name, not a URL fragment.
  // Splitting it would resolve an empty specifier.
  if specifier.starts_with('#') {
    return (specifier, None);
  }
  match specifier.split_once('#') {
    Some((bare, fragment)) => (bare, Some(fragment)),
    None => (specifier, None),
  }
}

fn url_with_fragment(
  url: &str,
  fragment: Option<&str>,
) -> Result<String, RuntimeError> {
  let Some(fragment) = fragment else {
    return Ok(url.to_string());
  };
  let mut parsed = Url::parse(url).map_err(|error| {
    RuntimeError::message(format!("invalid module URL {url}: {error}"))
  })?;
  parsed.set_fragment(Some(fragment));
  Ok(parsed.to_string())
}

/// Absolute `file:` URL `import()` would load for `specifier`.
///
/// `parent_url` is the module the resolution is relative to. A `file:`
/// specifier is normalized and does not have to exist. Any other specifier
/// that does not resolve produces the same error as a failed import.
fn resolve_from_parent(
  parent_url: &str,
  specifier: &str,
) -> Result<String, RuntimeError> {
  let referrer = url_to_path(parent_url)?;
  let (_path, url) = locate(&referrer, specifier)?;
  Ok(url)
}

fn existing_module<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  url: &str,
  kind: ModuleRecordKind,
) -> Option<v8::Local<'a, v8::Module>> {
  let global = host::with(|state| pick_module(state, url, kind))?;
  Some(v8::Local::new(scope, global))
}

/// The record a load should reuse.
///
/// During a hot reload, a specifier in the fresh set matches only the new
/// generation, so it is compiled again. Any other specifier reuses the newest
/// record from an earlier generation. Outside a reload, the newest record of
/// any generation is the module, including one a partial reload left in place.
fn pick_module(
  state: &host::HostState,
  url: &str,
  kind: ModuleRecordKind,
) -> Option<v8::Global<v8::Module>> {
  let current = state.module_generation;
  let mut older: Option<&ModuleEntry> = None;
  let mut current_entry: Option<&ModuleEntry> = None;
  let mut any: Option<&ModuleEntry> = None;
  for entry in state.modules.values() {
    if entry.url != url || entry.kind != kind {
      continue;
    }
    if any.is_none_or(|best| entry.generation >= best.generation) {
      any = Some(entry);
    }
    if entry.generation == current {
      current_entry = Some(entry);
    } else if older.is_none_or(|best| entry.generation >= best.generation) {
      older = Some(entry);
    }
  }
  let chosen = if let Some(fresh) = state.reload_fresh.as_ref() {
    if fresh.contains(&(url.to_string(), kind)) {
      current_entry
    } else {
      older.or(any)
    }
  } else {
    any
  };
  chosen.map(|entry| entry.module.clone())
}

fn remember(
  scope: &mut v8::PinScope<'_, '_>,
  url: &str,
  path: &Path,
  kind: ModuleRecordKind,
  module: v8::Local<v8::Module>,
) {
  let hash = module.get_identity_hash().get();
  let global = v8::Global::new(scope, module);
  host::with_mut(|state| {
    let generation = state.module_generation;
    state.modules.insert(
      hash,
      ModuleEntry {
        url: url.to_string(),
        path: path.to_path_buf(),
        kind,
        generation,
        module: global,
      },
    );
  });
}

/// Drops module records and source-phase objects from `generation`.
pub(crate) fn purge_generation(generation: u64) {
  host::with_mut(|state| {
    purge_where(state, |entry_generation| entry_generation == generation);
  });
}

/// Drops earlier records of specifiers this reload evaluated again.
///
/// A module that was not re-evaluated stays, including its source-phase
/// object. A record compiled at `keep` stays even when its specifier was not
/// in the fresh set, which is how a newly imported file survives.
pub(crate) fn purge_replaced(
  keep: u64,
  fresh: &HashSet<(String, ModuleRecordKind)>,
) {
  host::with_mut(|state| {
    let fresh_sources = fresh
      .iter()
      .filter(|(_, kind)| *kind == ModuleRecordKind::Source)
      .map(|(url, _)| url.clone())
      .collect::<HashSet<_>>();
    let hashes = state
      .modules
      .iter()
      .filter(|(_, entry)| {
        fresh.contains(&(entry.url.clone(), entry.kind))
          && entry.generation != keep
      })
      .map(|(hash, _)| *hash)
      .collect::<Vec<_>>();
    for hash in hashes {
      state.modules.remove(&hash);
      state.synthetic_sources.remove(&hash);
    }
    state
      .js_sources
      .retain(|key, _| !drop_replaced_cache(key, &fresh_sources, keep));
    state
      .wasm_modules
      .retain(|key, _| !drop_replaced_cache(key, &fresh_sources, keep));
  });
}

fn drop_replaced_cache(
  key: &str,
  fresh_sources: &HashSet<String>,
  keep: u64,
) -> bool {
  let generation = host::cache_key_generation(key);
  if generation == keep {
    return false;
  }
  let url = key.split('\0').next().unwrap_or(key);
  fresh_sources.contains(url)
}

struct LiveModule {
  url: String,
  path: PathBuf,
  kind: ModuleRecordKind,
  module: v8::Global<v8::Module>,
}

pub(crate) struct PlannedModule {
  url: String,
  path: PathBuf,
  kind: ModuleRecordKind,
}

/// The modules `--watch-hmr` compiles again, and the ones it evaluates.
pub(crate) struct ReloadPlan {
  pub fresh: HashSet<(String, ModuleRecordKind)>,
  compile: Vec<PlannedModule>,
  roots: Vec<(String, ModuleRecordKind)>,
}

/// Chooses modules to evaluate from the graph that is already running.
///
/// A changed file and every module that statically imports a re-evaluated
/// module are fresh. `import source` and `import defer` count. An already
/// evaluated dependency stays the live record, so linking a fresh importer
/// to it does not run that dependency again.
pub(crate) fn plan_reload(
  scope: &mut v8::PinScope,
  changed: &Path,
  entry: &Path,
) -> ReloadPlan {
  let live = host::with(|state| {
    state
      .modules
      .values()
      .map(|module| LiveModule {
        url: module.url.clone(),
        path: module.path.clone(),
        kind: module.kind,
        module: module.module.clone(),
      })
      .collect::<Vec<_>>()
  });
  let mut edges = Vec::new();
  for module in &live {
    let importer = (module.url.clone(), module.kind);
    let record = v8::Local::new(scope, &module.module);
    for dependency in static_dependencies(scope, record, &module.path) {
      edges.push((importer.clone(), dependency));
    }
  }
  let mut fresh = HashSet::new();
  for module in &live {
    if same_module_path(&module.path, changed) {
      fresh.insert((module.url.clone(), module.kind));
    }
  }
  if fresh.is_empty() {
    for module in &live {
      if same_module_path(&module.path, entry) {
        fresh.insert((module.url.clone(), module.kind));
      }
    }
  }
  let mut grew = true;
  while grew {
    grew = false;
    for (importer, dependency) in &edges {
      if fresh.contains(dependency) && fresh.insert(importer.clone()) {
        grew = true;
      }
    }
  }
  let mut covered = HashSet::new();
  for (importer, dependency) in &edges {
    if fresh.contains(importer) && fresh.contains(dependency) {
      covered.insert(dependency.clone());
    }
  }
  let mut roots = fresh
    .iter()
    .filter(|key| !covered.contains(*key))
    .cloned()
    .collect::<Vec<_>>();
  // A cycle has no module that is not imported by another fresh module.
  if roots.is_empty() {
    roots = fresh.iter().cloned().collect();
  }
  let mut seen = HashSet::new();
  let mut compile = Vec::new();
  for module in &live {
    let key = (module.url.clone(), module.kind);
    if !fresh.contains(&key) || !seen.insert(key) {
      continue;
    }
    compile.push(PlannedModule {
      url: module.url.clone(),
      path: module.path.clone(),
      kind: module.kind,
    });
  }
  ReloadPlan {
    fresh,
    compile,
    roots,
  }
}

fn same_module_path(stored: &Path, changed: &Path) -> bool {
  if stored == changed {
    return true;
  }
  match (canonicalize(stored), canonicalize(changed)) {
    (Ok(stored), Ok(changed)) => stored == changed,
    _ => false,
  }
}

fn static_dependencies(
  scope: &mut v8::PinScope,
  module: v8::Local<v8::Module>,
  referrer: &Path,
) -> Vec<(String, ModuleRecordKind)> {
  let requests = module.get_module_requests();
  let mut found = Vec::new();
  for index in 0..requests.length() {
    let Some(data) = requests.get(scope, index) else {
      continue;
    };
    if !data.is_module_request() {
      continue;
    }
    let Ok(request) = v8::Local::<v8::ModuleRequest>::try_from(data) else {
      continue;
    };
    let specifier = request.get_specifier().to_rust_string_lossy(scope);
    let attribute = request_type(scope, request);
    let Ok((path, url)) = locate(referrer, &specifier) else {
      continue;
    };
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    let kind = module_kind(attribute.as_deref(), extension);
    found.push((url, kind));
  }
  found
}

/// Import attributes on a module request are `[key, value, offset]` triples.
fn request_type(
  scope: &mut v8::PinScope,
  request: v8::Local<v8::ModuleRequest>,
) -> Option<String> {
  let attributes = request.get_import_attributes();
  let len = attributes.length();
  let mut index = 0;
  while index + 2 < len {
    let Some(key) = attributes.get(scope, index) else {
      break;
    };
    let Some(value) = attributes.get(scope, index + 1) else {
      break;
    };
    index += 3;
    let Ok(key) = v8::Local::<v8::String>::try_from(key) else {
      continue;
    };
    let Ok(value) = v8::Local::<v8::String>::try_from(value) else {
      continue;
    };
    if key.to_rust_string_lossy(scope) == "type" {
      return Some(value.to_rust_string_lossy(scope));
    }
  }
  None
}

fn kind_attribute(kind: ModuleRecordKind) -> Option<&'static str> {
  match kind {
    ModuleRecordKind::Text => Some("text"),
    ModuleRecordKind::Bytes => Some("bytes"),
    ModuleRecordKind::Json => Some("json"),
    ModuleRecordKind::Source => None,
  }
}

pub(crate) fn compile_fresh(
  scope: &mut v8::PinScope,
  plan: &ReloadPlan,
) -> Result<(), RuntimeError> {
  for module in &plan.compile {
    compile_path(
      scope,
      &module.path,
      &module.path,
      &module.url,
      kind_attribute(module.kind),
    )?;
  }
  Ok(())
}

pub(crate) fn link_fresh(
  scope: &mut v8::PinScope,
  plan: &ReloadPlan,
) -> Result<(), RuntimeError> {
  for (url, kind) in &plan.roots {
    let Some(module) = existing_module(scope, url, *kind) else {
      return Err(RuntimeError::message(format!("failed to link {url}")));
    };
    link_graph(scope, module)?;
  }
  Ok(())
}

pub(crate) fn evaluate_fresh(
  scope: &mut v8::PinScope,
  plan: &ReloadPlan,
) -> Result<Vec<v8::Global<v8::Value>>, RuntimeError> {
  let mut values = Vec::new();
  for (url, kind) in &plan.roots {
    let Some(module) = existing_module(scope, url, *kind) else {
      return Err(RuntimeError::message(format!("failed to evaluate {url}")));
    };
    let value = evaluate_graph(scope, module)?;
    values.push(v8::Global::new(scope, value));
  }
  Ok(values)
}

/// Copies Wasm instances whose modules this reload did not evaluate.
///
/// Fresh URLs are left for the new evaluation. Namespace keys are recorded
/// afterwards from the URL entries.
pub(crate) fn merge_stable_wasm(
  scope: &mut v8::PinScope,
  saved: Option<&v8::Global<v8::Map>>,
  fresh: &HashSet<(String, ModuleRecordKind)>,
) {
  let Some(saved) = saved else {
    return;
  };
  let current = host::wasm_instances(scope);
  let saved = v8::Local::new(scope, saved);
  let pairs = saved.as_array(scope);
  let len = pairs.length();
  let mut index = 0;
  while index < len {
    let key = pairs.get_index(scope, index);
    let value = (index + 1 < len).then(|| pairs.get_index(scope, index + 1));
    index = index.saturating_add(2);
    let (Some(key), Some(Some(value))) = (key, value) else {
      continue;
    };
    let Ok(text) = v8::Local::<v8::String>::try_from(key) else {
      continue;
    };
    let url = text.to_rust_string_lossy(scope);
    if fresh.contains(&(url, ModuleRecordKind::Source)) {
      continue;
    }
    if let Some(existing) = current.get(scope, key)
      && !existing.is_null_or_undefined()
    {
      continue;
    }
    if current.set(scope, key, value).is_none() {
      return;
    }
  }
}

fn purge_where(
  state: &mut host::HostState,
  drop_generation: impl Fn(u64) -> bool,
) {
  let hashes = state
    .modules
    .iter()
    .filter(|(_, entry)| drop_generation(entry.generation))
    .map(|(hash, _)| *hash)
    .collect::<Vec<_>>();
  for hash in hashes {
    state.modules.remove(&hash);
    state.synthetic_sources.remove(&hash);
  }
  state
    .js_sources
    .retain(|key, _| !drop_generation(host::cache_key_generation(key)));
  state
    .wasm_modules
    .retain(|key, _| !drop_generation(host::cache_key_generation(key)));
}

/// Links `module` and its imports. Does not evaluate.
pub(crate) fn link_graph(
  scope: &mut v8::PinScope,
  module: v8::Local<v8::Module>,
) -> Result<(), RuntimeError> {
  v8::tc_scope!(let tc, scope);
  if module
    .instantiate_module2(tc, resolve_callback, source_callback)
    .is_some()
  {
    return Ok(());
  }
  if let Some(code) = crate::sys::process::exit_code() {
    return Err(RuntimeError::exit(code));
  }
  if let Some(exception) = tc.exception() {
    return Err(RuntimeError::message(thrown_text(
      tc,
      exception,
      "failed to instantiate module",
    )));
  }
  Err(RuntimeError::message(exception_text!(
    tc,
    "failed to instantiate module"
  )))
}

/// Evaluates a module that [`link_graph`] already instantiated.
///
/// Wasm instance namespaces are not recorded here. A hot reload records them
/// after older generations have been dropped.
pub(crate) fn evaluate_graph<'a>(
  scope: &mut v8::PinScope<'a, '_>,
  module: v8::Local<v8::Module>,
) -> Result<v8::Local<'a, v8::Value>, RuntimeError> {
  let value = {
    v8::tc_scope!(let tc, scope);
    match module.evaluate(tc) {
      Some(value) => v8::Global::new(tc, value),
      None => {
        if let Some(code) = crate::sys::process::exit_code() {
          return Err(RuntimeError::exit(code));
        }
        if let Some(exception) = tc.exception() {
          return Err(RuntimeError::message(thrown_text(
            tc,
            exception,
            "failed to evaluate module",
          )));
        }
        return Err(RuntimeError::message(exception_text!(
          tc,
          "failed to evaluate module"
        )));
      }
    }
  };
  Ok(v8::Local::new(scope, value))
}

fn thrown_text(
  scope: &mut v8::PinScope,
  exception: v8::Local<v8::Value>,
  fallback: &str,
) -> String {
  exception_stack(scope, exception)
    .unwrap_or_else(|| crate::js::rust_string_or(scope, exception, fallback))
}

fn swallow_rejection(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
}

fn import_type(
  scope: &mut v8::PinScope<'_, '_>,
  attributes: v8::Local<v8::FixedArray>,
) -> Option<String> {
  let len = attributes.length();
  let mut index = 0;
  while index + 1 < len {
    let key = attributes.get(scope, index)?;
    let value = attributes.get(scope, index + 1)?;
    let Ok(key) = v8::Local::<v8::String>::try_from(key) else {
      index += 1;
      continue;
    };
    let Ok(value) = v8::Local::<v8::String>::try_from(value) else {
      index += 1;
      continue;
    };
    if key.to_rust_string_lossy(scope) == "type" {
      return Some(value.to_rust_string_lossy(scope));
    }
    index += 2;
  }
  None
}

/// Which of the three dynamic imports a call is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
  Evaluation,
  Source,
  Defer,
}

fn begin_import<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  phase: Phase,
  resource_name: v8::Local<'s, v8::Value>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
  let resolver = crate::op::try_resolver(scope).ok()?;
  let promise = resolver.get_promise(scope);
  let specifier = specifier.to_rust_string_lossy(scope);
  let referrer = resource_name.to_rust_string_lossy(scope);
  let attribute = import_type(scope, import_attributes);
  match url_to_path(&referrer).or_else(|_| absolute(Path::new(&referrer))) {
    Ok(referrer) => {
      let call = dynamic::Call {
        phase,
        resolver: v8::Global::new(scope, resolver),
        referrer,
        specifier,
        attribute,
      };
      dynamic::start(scope, call);
    }
    Err(error) => reject_load(scope, resolver, &error),
  }
  Some(promise)
}

pub fn dynamic_import<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  resource_name: v8::Local<'s, v8::Value>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
  let phase = Phase::Evaluation;
  begin_import(scope, phase, resource_name, specifier, import_attributes)
}

pub fn dynamic_import_source<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  resource_name: v8::Local<'s, v8::Value>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
  let phase = Phase::Source;
  begin_import(scope, phase, resource_name, specifier, import_attributes)
}

/// `import.defer()`. Link the graph and evaluate asynchronous dependencies.
/// The returned promise fulfills with the deferred namespace. The module body
/// stays unevaluated until that namespace is observed.
pub fn dynamic_import_defer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  resource_name: v8::Local<'s, v8::Value>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
  let phase = Phase::Defer;
  begin_import(scope, phase, resource_name, specifier, import_attributes)
}

/// Loads what the graph load left, and settles the call.
fn complete(scope: &mut v8::PinScope, call: dynamic::Call) {
  v8::scope!(let scope, scope);
  let dynamic::Call {
    phase,
    resolver,
    referrer,
    specifier,
    attribute,
  } = call;
  let resolver = v8::Local::new(scope, &resolver);
  let attribute = attribute.as_deref();
  match phase {
    Phase::Evaluation => {
      complete_import(scope, resolver, &referrer, &specifier, attribute);
    }
    Phase::Source => {
      match load_source(scope, &referrer, &specifier, attribute) {
        Ok(module) => {
          resolver.resolve(scope, module.into());
        }
        Err(error) => reject_load(scope, resolver, &error),
      }
    }
    Phase::Defer => {
      complete_defer(scope, resolver, &referrer, &specifier, attribute);
    }
  }
}

fn complete_import(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  referrer: &Path,
  specifier: &str,
  attribute: Option<&str>,
) {
  let loaded = resolve_and_compile(scope, referrer, specifier, attribute);
  match loaded {
    Ok(module) => match run_module(scope, module) {
      Ok(ModuleRun::Thrown(thrown)) => {
        let reason = v8::Local::new(scope, thrown);
        resolver.reject(scope, reason);
      }
      Ok(ModuleRun::Value(value)) => {
        let value = v8::Local::new(scope, value);
        if let Ok(evaluation) = v8::Local::<v8::Promise>::try_from(value)
          && evaluation.state() == v8::PromiseState::Rejected
        {
          // `import()` must reject with the evaluation exception. Marking
          // the evaluation promise handled keeps it off `unhandledrejection`.
          evaluation.mark_as_handled();
          let reason = evaluation.result(scope);
          if let Ok(swallow) = crate::op::try_function(scope, swallow_rejection)
          {
            let _ = evaluation.catch(scope, swallow);
          }
          resolver.reject(scope, reason);
        } else {
          let namespace = module.get_module_namespace();
          resolver.resolve(scope, namespace);
        }
      }
      Err(error) => {
        let message = v8::String::new(scope, &error.message).unwrap();
        let exception = v8::Exception::error(scope, message);
        resolver.reject(scope, exception);
      }
    },
    Err(error) => {
      reject_load(scope, resolver, &error);
    }
  }
}

fn complete_defer(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  referrer: &Path,
  specifier: &str,
  attribute: Option<&str>,
) {
  let loaded = resolve_and_compile(scope, referrer, specifier, attribute);
  let module = match loaded {
    Ok(module) => module,
    Err(error) => {
      reject_load(scope, resolver, &error);
      return;
    }
  };
  if let Err(fail) = link_module(scope, module) {
    reject_defer(scope, resolver, fail);
    return;
  }
  let evaluation = match defer_evaluation(scope, module) {
    Ok(value) => value,
    Err(fail) => {
      reject_defer(scope, resolver, fail);
      return;
    }
  };
  let evaluation = v8::Local::new(scope, evaluation);
  let Ok(inner) = v8::Local::<v8::Promise>::try_from(evaluation) else {
    reject_message(
      scope,
      resolver,
      "import.defer did not return a promise",
      true,
    );
    return;
  };
  match inner.state() {
    v8::PromiseState::Rejected => {
      settle_rejected_defer(scope, resolver, inner);
    }
    v8::PromiseState::Fulfilled => {
      resolve_deferred_namespace(scope, resolver, module);
    }
    v8::PromiseState::Pending => {
      watch_deferred_import(scope, resolver, module, inner);
    }
  }
}

enum DeferFail {
  Thrown(v8::Global<v8::Value>),
  Message(String),
}

fn link_module(
  scope: &mut v8::PinScope,
  module: v8::Local<v8::Module>,
) -> Result<(), DeferFail> {
  v8::tc_scope!(let tc, scope);
  if module
    .instantiate_module2(tc, resolve_callback, source_callback)
    .is_some()
  {
    return Ok(());
  }
  if let Some(exception) = tc.exception() {
    return Err(DeferFail::Thrown(v8::Global::new(tc, exception)));
  }
  Err(DeferFail::Message(exception_text!(
    tc,
    "failed to instantiate module"
  )))
}

fn defer_evaluation(
  scope: &mut v8::PinScope,
  module: v8::Local<v8::Module>,
) -> Result<v8::Global<v8::Value>, DeferFail> {
  v8::tc_scope!(let tc, scope);
  match module.evaluate_for_import_defer(tc) {
    Some(value) => Ok(v8::Global::new(tc, value)),
    None => {
      if let Some(exception) = tc.exception() {
        Err(DeferFail::Thrown(v8::Global::new(tc, exception)))
      } else {
        Err(DeferFail::Message(exception_text!(
          tc,
          "failed to defer module evaluation"
        )))
      }
    }
  }
}

fn reject_message(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  message: &str,
  type_error: bool,
) {
  let message = v8::String::new(scope, message).unwrap();
  let exception = if type_error {
    v8::Exception::type_error(scope, message)
  } else {
    v8::Exception::error(scope, message)
  };
  resolver.reject(scope, exception);
}

fn reject_defer(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  fail: DeferFail,
) {
  match fail {
    DeferFail::Thrown(thrown) => {
      let reason = v8::Local::new(scope, thrown);
      resolver.reject(scope, reason);
    }
    DeferFail::Message(text) => {
      reject_message(scope, resolver, &text, false);
    }
  }
}

fn settle_rejected_defer(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  inner: v8::Local<v8::Promise>,
) {
  // The user promise rejects with the same reason. Mark the inner promise
  // handled so it does not also fire `unhandledrejection`.
  inner.mark_as_handled();
  if let Ok(swallow) = crate::op::try_function(scope, swallow_rejection) {
    let _ = inner.catch(scope, swallow);
  }
  let reason = inner.result(scope);
  resolver.reject(scope, reason);
}

fn resolve_deferred_namespace(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  module: v8::Local<v8::Module>,
) {
  let Some(namespace) = deferred_namespace(scope, module) else {
    reject_message(
      scope,
      resolver,
      "deferred module namespace is not available",
      true,
    );
    return;
  };
  resolver.resolve(scope, namespace);
}

fn deferred_namespace<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  module: v8::Local<v8::Module>,
) -> Option<v8::Local<'s, v8::Value>> {
  if !module_linked(module) {
    return None;
  }
  // The namespace cell is stored on the module before this returns, so the
  // raw local stays reachable from `module` until it is rooted.
  let namespace =
    module.get_module_namespace_with_phase(v8::ModuleImportPhase::kDefer);
  let namespace = v8::Global::new(scope, namespace);
  Some(v8::Local::new(scope, namespace))
}

fn watch_deferred_import(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  module: v8::Local<v8::Module>,
  inner: v8::Local<v8::Promise>,
) {
  let id = alloc_deferred_import(scope, resolver, module);
  let data = v8::Integer::new(scope, id);
  let Ok(fulfill) = crate::op::try_build(
    scope,
    v8::Function::builder(defer_import_fulfilled).data(data.into()),
  ) else {
    abandon_deferred_import(scope, resolver, inner, id);
    return;
  };
  let Ok(reject) = crate::op::try_build(
    scope,
    v8::Function::builder(defer_import_rejected).data(data.into()),
  ) else {
    abandon_deferred_import(scope, resolver, inner, id);
    return;
  };
  if inner.then2(scope, fulfill, reject).is_none() {
    abandon_deferred_import(scope, resolver, inner, id);
  }
}

fn abandon_deferred_import(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  inner: v8::Local<v8::Promise>,
  id: i32,
) {
  drop_deferred_import(id);
  inner.mark_as_handled();
  if let Ok(swallow) = crate::op::try_function(scope, swallow_rejection) {
    let _ = inner.catch(scope, swallow);
  }
  reject_message(scope, resolver, "failed to defer module evaluation", false);
}

fn alloc_deferred_import(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  module: v8::Local<v8::Module>,
) -> i32 {
  let resolver = v8::Global::new(scope, resolver);
  let module = v8::Global::new(scope, module);
  host::with_mut(|state| {
    loop {
      let id = state.next_deferred_import;
      state.next_deferred_import = state.next_deferred_import.wrapping_add(1);
      if id != 0 && !state.deferred_imports.contains_key(&id) {
        state
          .deferred_imports
          .insert(id, DeferredImport { resolver, module });
        return id;
      }
    }
  })
}

fn take_deferred_import(id: i32) -> Option<DeferredImport> {
  host::with_mut(|state| state.deferred_imports.remove(&id))
}

fn drop_deferred_import(id: i32) {
  host::with_mut(|state| {
    state.deferred_imports.remove(&id);
  });
}

fn deferred_import_id(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Option<i32> {
  let data = args.data();
  if !data.is_int32() {
    return None;
  }
  data.int32_value(scope)
}

fn defer_import_fulfilled(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  // A throw here would reject the native `then` promise with no handler.
  let Some(id) = deferred_import_id(scope, &args) else {
    return;
  };
  let Some(job) = take_deferred_import(id) else {
    return;
  };
  let resolver = v8::Local::new(scope, job.resolver);
  let module = v8::Local::new(scope, job.module);
  resolve_deferred_namespace(scope, resolver, module);
}

fn defer_import_rejected(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(id) = deferred_import_id(scope, &args) else {
    return;
  };
  let Some(job) = take_deferred_import(id) else {
    return;
  };
  let resolver = v8::Local::new(scope, job.resolver);
  resolver.reject(scope, args.get(0));
}

pub fn absolute(path: &Path) -> Result<PathBuf, RuntimeError> {
  if path.is_absolute() {
    Ok(path.to_path_buf())
  } else {
    let cwd = std::env::current_dir()
      .map_err(|error| RuntimeError::message(error.to_string()))?;
    Ok(cwd.join(path))
  }
}

/// `std::fs::canonicalize` without the Windows verbatim prefix.
///
/// Windows returns `\\?\C:\dir` and `\\?\UNC\server\share`. A `file:` URL
/// converts back to `C:\dir` and `\\server\share`, so a sandbox check that
/// compares the two forms would reject every file. Other systems return the
/// canonical path unchanged.
pub fn canonicalize(path: &Path) -> std::io::Result<PathBuf> {
  let canonical = std::fs::canonicalize(path)?;
  Ok(strip_verbatim(canonical))
}

#[cfg(windows)]
fn strip_verbatim(path: PathBuf) -> PathBuf {
  use std::path::{Component, Prefix};
  let mut components = path.components();
  let Some(Component::Prefix(prefix)) = components.next() else {
    return path;
  };
  let mut plain = match prefix.kind() {
    Prefix::VerbatimDisk(letter) => {
      PathBuf::from(format!("{}:\\", char::from(letter)))
    }
    Prefix::VerbatimUNC(server, share) => {
      let mut root = std::ffi::OsString::from(r"\\");
      root.push(server);
      root.push(r"\");
      root.push(share);
      root.push(r"\");
      PathBuf::from(root)
    }
    _ => return path,
  };
  for component in components {
    if !matches!(component, Component::RootDir) {
      plain.push(component);
    }
  }
  plain
}

#[cfg(not(windows))]
fn strip_verbatim(path: PathBuf) -> PathBuf {
  path
}

pub fn file_url(path: &Path) -> Result<String, RuntimeError> {
  let absolute = absolute(path)?;
  Url::from_file_path(&absolute)
    .map(|url| url.to_string())
    .map_err(|()| {
      RuntimeError::message(format!(
        "cannot form a file URL for {}",
        absolute.display()
      ))
    })
}

/// Files whose text, bytes, and json imports are part of the program.
///
/// `entry` is the program entry. `root` is that entry's directory.
/// `workers` are module workers that have been recorded. `paths` holds
/// the canonical files in those graphs. A recorded file is exempt only
/// while it is inside `root`, so a symlink whose target is outside that
/// directory stays a read check. `generation` increases when the roots
/// change, so a walk that is still running does not publish over a newer
/// set. The walk stays outside the lock. `paths` is empty when no policy
/// is installed, because that process does not check read.
struct GraphAllow {
  generation: u64,
  entry: Option<PathBuf>,
  root: Option<PathBuf>,
  workers: Vec<PathBuf>,
  paths: HashSet<PathBuf>,
}

impl GraphAllow {
  fn empty() -> Self {
    Self {
      generation: 0,
      entry: None,
      root: None,
      workers: Vec::new(),
      paths: HashSet::new(),
    }
  }
}

static GRAPH_ALLOW: Mutex<Option<GraphAllow>> = Mutex::new(None);

fn graph_lock() -> std::sync::MutexGuard<'static, Option<GraphAllow>> {
  GRAPH_ALLOW
    .lock()
    .unwrap_or_else(|error| error.into_inner())
}

/// Records the module graph of the program entry `path`.
///
/// Call this before the entry evaluates. Text, bytes, and json imports of
/// those files then skip the read check. A later call, including a hot
/// reload, records the entry again and keeps every module worker already
/// recorded. The walk matches [`module_graph`] and keeps files it could
/// resolve when another edge cannot.
pub(crate) fn note_program_entry(path: &Path) {
  if let Ok(url) = file_url(path) {
    crate::sys::process::set_main_module(url);
  }
  if crate::permissions::permissions_are_open() {
    *graph_lock() = Some(GraphAllow::empty());
    return;
  }
  let entry = graph_key(path);
  let root = entry.parent().map(Path::to_path_buf);
  {
    let mut allow = graph_lock();
    let slot = allow.get_or_insert_with(GraphAllow::empty);
    slot.entry = Some(entry);
    slot.root = root;
    slot.generation = slot.generation.wrapping_add(1);
  }
  rebuild_graph();
}

/// Records the module graph of a module worker before that worker evaluates.
///
/// The worker's files are added to the files already recorded. A file
/// imported only from the worker then skips the read check. Noting the
/// entry again does not drop these files.
pub(crate) fn note_worker_entry(path: &Path) {
  if crate::permissions::permissions_are_open() {
    return;
  }
  let worker = graph_key(path);
  {
    let mut allow = graph_lock();
    let slot = allow.get_or_insert_with(GraphAllow::empty);
    if !slot.workers.contains(&worker) {
      slot.workers.push(worker);
    }
    slot.generation = slot.generation.wrapping_add(1);
  }
  rebuild_graph();
}

/// Publishes the graphs for the roots currently stored.
///
/// The filesystem walk runs outside the lock. When a worker starts, or the
/// entry is noted again, during that walk, the generation no longer matches
/// and this walks the newer roots instead of publishing the stale set.
fn rebuild_graph() {
  loop {
    let (entry, workers, seen) = {
      let allow = graph_lock();
      let Some(slot) = allow.as_ref() else {
        return;
      };
      (slot.entry.clone(), slot.workers.clone(), slot.generation)
    };
    let mut paths = HashSet::new();
    if let Some(entry) = &entry {
      paths.extend(program_graph_keys(entry));
    }
    for worker in &workers {
      paths.extend(program_graph_keys(worker));
    }
    let mut allow = graph_lock();
    let Some(slot) = allow.as_mut() else {
      return;
    };
    if slot.generation != seen {
      continue;
    }
    slot.paths = paths;
    return;
  }
}

fn program_graph_keys(entry: &Path) -> HashSet<PathBuf> {
  collect_module_graph(entry, false)
    .unwrap_or_default()
    .into_iter()
    .map(|path| graph_key(&path))
    .collect()
}

/// The canonical file `path` names now. A missing file keeps its absolute
/// spelling, so a path that was not there at startup does not match a key
/// recorded for a different file.
fn graph_key(path: &Path) -> PathBuf {
  if let Ok(canonical) = canonicalize(path) {
    return canonical;
  }
  absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn graph_allows(path: &Path) -> bool {
  let key = graph_key(path);
  graph_lock().as_ref().is_some_and(|allow| {
    allow.paths.contains(&key)
      && allow
        .root
        .as_ref()
        .is_some_and(|root| path_within(root, &key))
  })
}

/// `child` is strictly inside `root`. Comparison is by path component, so
/// a directory does not contain a sibling whose name only starts with the
/// directory name.
fn path_within(root: &Path, child: &Path) -> bool {
  let mut child = child.components();
  for component in root.components() {
    if child.next() != Some(component) {
      return false;
    }
  }
  child.next().is_some()
}

/// Files in the module graph of `entry`, including `entry`.
///
/// Static imports and re-exports are followed, including `import defer`
/// and `import source`. Type-only imports are left out. An import whose
/// attribute is `type: "text"` or `type: "bytes"` copies the file and
/// leaves its source unread. `import()`, `import.defer()`, and
/// `import.source()` are followed when the argument is one concrete
/// specifier: a string literal, a template literal with no substitution,
/// those strings joined by `+`, `import.meta.resolve` of such a specifier,
/// or `new URL(specifier, import.meta.url)`, including `.href` and
/// `.toString()`. A dynamic specifier that does not resolve is left out.
/// A computed specifier and a `Worker` URL are left out.
pub fn module_graph(entry: &Path) -> Result<Vec<PathBuf>, RuntimeError> {
  collect_module_graph(entry, true)
}

/// `strict` reports a static import that does not resolve. The permission
/// walk passes `false` so one missing edge does not drop the other files.
fn collect_module_graph(
  entry: &Path,
  strict: bool,
) -> Result<Vec<PathBuf>, RuntimeError> {
  let entry = absolute(entry)?;
  let resolver = resolver();
  let mut pending = vec![(entry, true)];
  let mut copied = std::collections::BTreeSet::new();
  let mut parsed = std::collections::BTreeSet::new();
  let mut files = Vec::new();
  while let Some((path, parse)) = pending.pop() {
    if copied.insert(path.clone()) {
      files.push(path.clone());
    }
    if !parse || !parsed.insert(path.clone()) {
      continue;
    }
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    if !matches!(extension, "js" | "mjs" | "cjs" | "ts" | "mts") {
      continue;
    }
    let source = match fs::read_to_string(&path) {
      Ok(source) => source,
      Err(error) if strict => {
        return Err(RuntimeError::message(format!(
          "{}: {error}",
          path.display()
        )));
      }
      Err(_) => continue,
    };
    if strict {
      // Syntax the packaged launch would refuse fails the package instead.
      prepare_source(&path, &source)?;
    }
    let edges = match graph::edges(&path, &source) {
      Ok(edges) => edges,
      Err(error) if strict => return Err(error),
      Err(_) => continue,
    };
    for edge in edges {
      match resolve_with(&resolver, &path, &edge.specifier) {
        Ok(resolved) => {
          if edge.dynamic && !resolved.is_file() {
            continue;
          }
          pending.push((resolved, edge.parse));
        }
        Err(_) if edge.dynamic || !strict => {}
        Err(error) => return Err(error),
      }
    }
  }
  Ok(files)
}

fn resolve_with(
  resolver: &Resolver,
  referrer: &Path,
  specifier: &str,
) -> Result<PathBuf, RuntimeError> {
  if specifier.starts_with("node:") {
    return Err(RuntimeError::message(format!(
      "node: imports are not supported ({specifier})"
    )));
  }
  if specifier.starts_with("file:") {
    return url_to_path(specifier);
  }
  if specifier.contains(':')
    && !specifier.starts_with('.')
    && !specifier.starts_with('/')
  {
    return Err(RuntimeError::message(format!(
      "cannot bundle \"{specifier}\""
    )));
  }
  let resolved =
    resolver
      .resolve_file(referrer, specifier)
      .map_err(|error| {
        RuntimeError::message(format!(
          "failed to resolve \"{specifier}\" from {}: {error}",
          referrer.display()
        ))
      })?;
  if matches!(
    resolved.module_type(),
    Some(ModuleType::CommonJs | ModuleType::Addon)
  ) {
    return Err(RuntimeError::message(format!(
      "cannot load {} as an ES module",
      resolved.path().display()
    )));
  }
  Ok(resolved.path().to_path_buf())
}

mod graph {
  use std::path::Path;

  use oxc_ast::ast::{
    BinaryOperator, CallExpression, ExportAllDeclaration,
    ExportFromDeclaration, Expression, ImportAttributeKey, ImportDeclaration,
    ImportExpression, ImportOrExportKind, NewExpression, ObjectPropertyKind,
    PropertyKey, StaticMemberExpression, StringLiteral, TemplateLiteral,
    WithClause, WithClauseKeyword,
  };
  use oxc_ast_visit::Visit;
  use oxc_ast_visit::walk::{
    walk_export_all_declaration, walk_export_from_declaration,
    walk_import_declaration, walk_import_expression,
  };

  use crate::RuntimeError;

  pub(super) struct Edge {
    pub specifier: String,
    pub dynamic: bool,
    /// False for `type: "text"` and `type: "bytes"`. The file is copied
    /// and its imports stay unread.
    pub parse: bool,
  }

  pub(super) fn edges(
    path: &Path,
    source: &str,
  ) -> Result<Vec<Edge>, RuntimeError> {
    let allocator = oxc_allocator::Allocator::default();
    let source_type =
      oxc_span::SourceType::from_path(path).map_err(|error| {
        RuntimeError::message(format!("{}: {error}", path.display()))
      })?;
    let parsed =
      oxc_parser::Parser::new(&allocator, source, source_type).parse();
    if let Some(error) = parsed.diagnostics.first() {
      return Err(RuntimeError::message(format!(
        "{}: {error}",
        path.display()
      )));
    }
    let mut visitor = Visitor { edges: Vec::new() };
    visitor.visit_program(&parsed.program);
    Ok(visitor.edges)
  }

  struct Visitor {
    edges: Vec<Edge>,
  }

  impl Visitor {
    fn push_static(
      &mut self,
      kind: ImportOrExportKind,
      source: &StringLiteral<'_>,
      with_clause: Option<&WithClause<'_>>,
    ) {
      if kind == ImportOrExportKind::Type {
        return;
      }
      self.edges.push(Edge {
        specifier: literal_text(source),
        dynamic: false,
        parse: !clause_is_raw(with_clause),
      });
    }
  }

  impl<'a> Visit<'a> for Visitor {
    fn visit_import_declaration(
      &mut self,
      declaration: &ImportDeclaration<'a>,
    ) {
      self.push_static(
        declaration.import_kind,
        &declaration.source,
        declaration.with_clause.as_deref(),
      );
      walk_import_declaration(self, declaration);
    }

    fn visit_export_from_declaration(
      &mut self,
      declaration: &ExportFromDeclaration<'a>,
    ) {
      self.push_static(
        declaration.export_kind,
        &declaration.source,
        declaration.with_clause.as_deref(),
      );
      walk_export_from_declaration(self, declaration);
    }

    fn visit_export_all_declaration(
      &mut self,
      declaration: &ExportAllDeclaration<'a>,
    ) {
      self.push_static(
        declaration.export_kind,
        &declaration.source,
        declaration.with_clause.as_deref(),
      );
      walk_export_all_declaration(self, declaration);
    }

    fn visit_import_expression(&mut self, expression: &ImportExpression<'a>) {
      if let Some(specifier) = concrete_specifier(&expression.source) {
        self.edges.push(Edge {
          specifier,
          dynamic: true,
          parse: !dynamic_import_is_raw(expression.options.as_ref()),
        });
      }
      walk_import_expression(self, expression);
    }
  }

  /// `with { type: "text" }` or `with { type: "bytes" }`.
  fn clause_is_raw(clause: Option<&WithClause<'_>>) -> bool {
    let Some(clause) = clause else {
      return false;
    };
    if clause.keyword != WithClauseKeyword::With {
      return false;
    }
    clause
      .with_entries
      .iter()
      .find_map(|entry| {
        let key = match &entry.key {
          ImportAttributeKey::Identifier(name) => name.name.as_str(),
          ImportAttributeKey::StringLiteral(literal) => {
            literal.value.as_str()?
          }
        };
        (key == "type").then_some(entry.value.value)
      })
      .is_some_and(|value| value == "text" || value == "bytes")
  }

  /// `import(specifier, { with: { type: "text" | "bytes" } })` when the
  /// options value is an object literal.
  fn dynamic_import_is_raw(options: Option<&Expression<'_>>) -> bool {
    let Some(options) = options else {
      return false;
    };
    let Some(with_value) = object_property(options, "with") else {
      return false;
    };
    let Some(type_value) = object_property(with_value, "type") else {
      return false;
    };
    let Expression::StringLiteral(literal) = type_value else {
      return false;
    };
    literal.value == "text" || literal.value == "bytes"
  }

  /// The value of the first property named `name` in an object literal.
  /// A spread or a computed key hides the rest of the object.
  fn object_property<'a>(
    object: &'a Expression<'a>,
    name: &str,
  ) -> Option<&'a Expression<'a>> {
    let Expression::ObjectExpression(object) = peel(object) else {
      return None;
    };
    for property in &object.properties {
      // A method, getter, or setter has a name and no value to return.
      let (property_key, data) = match property {
        ObjectPropertyKind::ObjectProperty(property) => {
          (&property.key, Some(property))
        }
        ObjectPropertyKind::MethodProperty(method) => (&method.key, None),
        ObjectPropertyKind::SpreadProperty(_) => return None,
      };
      if property_key.is_computed() {
        return None;
      }
      let key = match property_key {
        PropertyKey::StaticIdentifier(ident) => ident.name.as_str(),
        PropertyKey::StaticStringLiteral(literal) => {
          match literal.value.as_str() {
            Some(text) => text,
            None => continue,
          }
        }
        _ => return None,
      };
      if key != name {
        continue;
      }
      let property = data?;
      if property.shorthand {
        return None;
      }
      return Some(peel(&property.value));
    }
    None
  }

  /// One specifier an `import()` argument can name without execution.
  fn concrete_specifier(expression: &Expression<'_>) -> Option<String> {
    match peel(expression) {
      Expression::StringLiteral(literal) => Some(literal_text(literal)),
      Expression::TemplateLiteral(literal) => template_specifier(literal),
      Expression::BinaryExpression(binary)
        if binary.operator == BinaryOperator::Addition =>
      {
        let left = concrete_specifier(&binary.left)?;
        let right = concrete_specifier(&binary.right)?;
        Some(left + &right)
      }
      Expression::SequenceExpression(sequence) => {
        sequence.expressions.last().and_then(concrete_specifier)
      }
      Expression::CallExpression(call) => call_specifier(call),
      Expression::NewExpression(new) => new_url_specifier(new),
      Expression::StaticMemberExpression(member) => href_specifier(member),
      _ => None,
    }
  }

  fn peel<'a>(mut expression: &'a Expression<'a>) -> &'a Expression<'a> {
    loop {
      expression = match expression {
        Expression::ParenthesizedExpression(inner) => &inner.expression,
        Expression::TSAsExpression(inner) => &inner.expression,
        Expression::TSSatisfiesExpression(inner) => &inner.expression,
        Expression::TSTypeAssertion(inner) => &inner.expression,
        Expression::TSNonNullExpression(inner) => &inner.expression,
        _ => return expression,
      };
    }
  }

  fn template_specifier(literal: &TemplateLiteral<'_>) -> Option<String> {
    if !literal.expressions.is_empty() {
      return None;
    }
    let mut specifier = String::new();
    for quasi in &literal.quasis {
      push_js(&mut specifier, quasi.value.cooked?);
    }
    Some(specifier)
  }

  /// The specifier text the host resolver sees. A lone surrogate becomes
  /// U+FFFD, matching `to_rust_string_lossy` on the V8 string.
  fn literal_text(literal: &StringLiteral<'_>) -> String {
    let mut text = String::new();
    push_js(&mut text, literal.value);
    text
  }

  fn push_js(out: &mut String, value: oxc_str::JSStr<'_>) {
    if let Some(text) = value.as_str() {
      out.push_str(text);
      return;
    }
    for ch in value.chars() {
      out.push(ch.to_char().unwrap_or('\u{FFFD}'));
    }
  }

  fn call_specifier(call: &CallExpression<'_>) -> Option<String> {
    if call.optional {
      return None;
    }
    let Expression::StaticMemberExpression(member) = peel(&call.callee) else {
      return None;
    };
    if member.optional {
      return None;
    }
    match member.property.name.as_str() {
      "resolve" if is_import_meta(&member.object) => resolve_specifier(call),
      "toString" if call.arguments.is_empty() => new_url_from(&member.object),
      _ => None,
    }
  }

  fn resolve_specifier(call: &CallExpression<'_>) -> Option<String> {
    let mut arguments = call.arguments.iter();
    let specifier = concrete_specifier(arguments.next()?.as_expression()?)?;
    match arguments.next() {
      None => Some(specifier),
      Some(parent) => {
        if arguments.next().is_some()
          || !is_import_meta_url(parent.as_expression()?)
        {
          None
        } else {
          Some(specifier)
        }
      }
    }
  }

  fn href_specifier(member: &StaticMemberExpression<'_>) -> Option<String> {
    if member.optional || member.property.name.as_str() != "href" {
      return None;
    }
    new_url_from(&member.object)
  }

  fn new_url_from(expression: &Expression<'_>) -> Option<String> {
    match peel(expression) {
      Expression::NewExpression(new) => new_url_specifier(new),
      _ => None,
    }
  }

  fn new_url_specifier(new: &NewExpression<'_>) -> Option<String> {
    let Expression::Identifier(identifier) = peel(&new.callee) else {
      return None;
    };
    if identifier.name.as_str() != "URL" {
      return None;
    }
    let mut arguments = new.arguments.iter();
    let specifier = concrete_specifier(arguments.next()?.as_expression()?)?;
    let base = arguments.next()?.as_expression()?;
    if arguments.next().is_some() || !is_import_meta_url(base) {
      return None;
    }
    Some(specifier)
  }

  fn is_import_meta(expression: &Expression<'_>) -> bool {
    matches!(peel(expression), Expression::ImportMeta(_))
  }

  fn is_import_meta_url(expression: &Expression<'_>) -> bool {
    let Expression::StaticMemberExpression(member) = peel(expression) else {
      return false;
    };
    !member.optional
      && member.property.name.as_str() == "url"
      && is_import_meta(&member.object)
  }
}

/// `import.meta.url`, `main`, `filename`, `dirname`, and `resolve` for one
/// module.
///
/// `filename` and `dirname` are set only when `url` is a `file:` URL.
/// `resolve` closes over `url`, so the receiver is not the base URL.
pub(crate) fn install_import_meta(
  scope: &mut v8::PinScope,
  meta: v8::Local<v8::Object>,
  url: &str,
) {
  if let Some(value) = v8::String::new(scope, url) {
    define_data(scope, meta, "url", value.into());
  }
  let main = v8::Boolean::new(scope, crate::host::is_entry_module(url));
  define_data(scope, meta, "main", main.into());
  if let Ok(path) = url_to_path(url) {
    let filename = path.to_string_lossy();
    if let Some(value) = v8::String::new(scope, &filename) {
      define_data(scope, meta, "filename", value.into());
    }
    if let Some(parent) = path.parent() {
      let dirname = parent.to_string_lossy();
      if let Some(value) = v8::String::new(scope, &dirname) {
        define_data(scope, meta, "dirname", value.into());
      }
    }
  }
  if let Some(resolve) = import_meta_resolve_function(scope, url) {
    define_data(scope, meta, "resolve", resolve.into());
  }
}

fn import_meta_resolve_function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  url: &str,
) -> Option<v8::Local<'s, v8::Function>> {
  let data = v8::String::new(scope, url)?;
  let function = crate::op::try_build(
    scope,
    v8::Function::builder(on_import_meta_resolve)
      .data(data.into())
      .length(1)
      .constructor_behavior(v8::ConstructorBehavior::Throw),
  )
  .ok()?;
  let name = v8::String::new(scope, "resolve")?;
  function.set_name(name);
  Some(function)
}

fn on_import_meta_resolve(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(specifier) = callback_string(scope, args.get(0)) else {
    return;
  };
  let parent = if args.length() > 1 && !args.get(1).is_undefined() {
    let Some(parent) = callback_string(scope, args.get(1)) else {
      return;
    };
    parent
  } else {
    captured_module_url(scope, &args)
  };
  match resolve_from_parent(&parent, &specifier) {
    Ok(url) => {
      if let Some(value) = v8::String::new(scope, &url) {
        ret.set(value.into());
      }
    }
    Err(error) => throw_load(scope, &error),
  }
}

fn callback_string(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<String> {
  let text = value.to_string(scope)?;
  Some(text.to_rust_string_lossy(scope))
}

fn captured_module_url(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> String {
  v8::Local::<v8::String>::try_from(args.data())
    .map(|text| text.to_rust_string_lossy(scope))
    .unwrap_or_default()
}

fn url_to_path(specifier: &str) -> Result<PathBuf, RuntimeError> {
  let url = Url::parse(specifier).map_err(|error| {
    RuntimeError::message(format!("invalid module URL {specifier}: {error}"))
  })?;
  if url.scheme() != "file" {
    return Err(RuntimeError::message(format!(
      "only file URLs can be imported ({specifier})"
    )));
  }
  url.to_file_path().map_err(|()| {
    RuntimeError::message(format!("invalid file URL {specifier}"))
  })
}

fn throw_load(scope: &mut v8::PinScope, error: &RuntimeError) {
  let exception = load_exception(scope, error);
  scope.throw_exception(exception);
}

fn reject_load(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: &RuntimeError,
) {
  let exception = load_exception(scope, error);
  resolver.reject(scope, exception);
}

fn load_exception<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  error: &RuntimeError,
) -> v8::Local<'s, v8::Value> {
  if let Some(name) = error.dom_name.as_deref() {
    if let Some(exception) =
      crate::op::new_dom_exception(scope, name, &error.message)
    {
      return exception.into();
    }
    let text = format!("{name}: {}", error.message);
    let message = v8::String::new(scope, &text).unwrap();
    return v8::Exception::type_error(scope, message);
  }
  let message = v8::String::new(scope, &error.message).unwrap();
  v8::Exception::type_error(scope, message)
}

#[cfg(all(test, windows))]
mod verbatim_tests {
  use std::path::{Path, PathBuf};

  use super::{canonicalize, strip_verbatim};

  #[test]
  fn verbatim_prefixes_become_plain_paths() {
    assert_eq!(
      strip_verbatim(PathBuf::from(r"\\?\C:\games\app\main.ts")),
      PathBuf::from(r"C:\games\app\main.ts")
    );
    assert_eq!(
      strip_verbatim(PathBuf::from(r"\\?\UNC\host\share\app")),
      PathBuf::from(r"\\host\share\app")
    );
    assert_eq!(
      strip_verbatim(PathBuf::from(r"C:\plain")),
      PathBuf::from(r"C:\plain")
    );
  }

  #[test]
  fn canonical_paths_match_file_urls() {
    let here = canonicalize(Path::new(".")).unwrap();
    let url = url::Url::from_directory_path(&here).unwrap();
    assert!(url.to_file_path().unwrap().starts_with(&here), "{here:?}");
  }
}

#[cfg(test)]
mod graph_tests {
  use std::fs;
  use std::path::{Path, PathBuf};

  use super::module_graph;

  struct TempDir(PathBuf);

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn scratch() -> TempDir {
    use std::sync::atomic::{AtomicU64, Ordering};
    // Parallel tests can start in the same clock tick. A counter keeps each
    // directory unique so one test cannot overwrite another's entry.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir()
      .join(format!("yuzuko-graph-{}-{id}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    TempDir(path)
  }

  fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
      fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
  }

  const ENTRY: &str = r#"
import { value } from "./static.ts";
import defer * as deferred from "./deferred.ts";
import source wasm from "./add.wasm";
import type { Missing } from "./missing-type.ts";
export type { Missing as Again } from "./missing-type-export.ts";
export type * from "./missing-type-all.ts";
export { reexported } from "./reexport.ts";
export * from "./star.ts";
import("./dynamic.ts");
import(import.meta.resolve("./meta.ts"));
import(import.meta.resolve("./meta-parent.ts", import.meta.url));
import(import.meta.resolve("./joined" + "-meta.ts"));
import.defer("./defer-dyn.ts");
import.source("./source.wasm");
import(`./template.ts`);
import(`./esca\u0070e.ts`);
import("./plus" + ".ts");
import(new URL("./url.ts", import.meta.url).href);
import(new URL("./url-string.ts", import.meta.url).toString());
import(new URL("./url-bare.ts", import.meta.url));
import((new URL("./url-paren.ts", import.meta.url)).href);
import(new URL("./url-as.ts", import.meta.url).href as string);
import("./alias.js");
import("./data.json", { with: { type: "json" } });
import(("skip", "./sequence.ts"));
import("./asserted.ts" as string);
import(("./satisfies.ts" satisfies string));
import(("./nonnull.ts"!));
import((<string>"./angle.ts"));
import((import.meta.resolve(("./paren.ts"))));
import("./js-importer.js");
import(import("./nested-outer.ts"));
const bound = "./bound.ts";
import(bound);
import(`./dir/${bound}.ts`);
import(`./${"folded"}.ts`);
import(flag ? "./branch-a.ts" : "./branch-b.ts");
import(import.meta.resolve("./other-parent.ts", "./elsewhere.ts"));
import(import.meta.resolve("./three.ts", import.meta.url, "extra"));
import(import.meta.resolve?.("./optional.ts"));
import.meta.resolve("./alone.ts");
new URL("./alone-url.ts", import.meta.url);
new Worker("./worker.ts");
new Worker(new URL("./worker-url.ts", import.meta.url));
import(new URL("./to-string-args.ts", import.meta.url).toString("utf-8"));
import(new URL("./one-arg.ts"));
import("./missing-dynamic.ts");
import("node:fs");
import("https://example.invalid/mod.js");
import("not-a-real-package");
void value;
void deferred;
void wasm;
"#;

  #[test]
  fn module_graph_includes_concrete_dynamic_imports() {
    // The entry has an angle-bracket assertion.
    crate::set_transform_types(true);
    let dir = scratch();
    let root = &dir.0;
    for name in [
      "static-dep.ts",
      "deferred-dep.ts",
      "reexport.ts",
      "star.ts",
      "dynamic-dep.ts",
      "dynamic-nested.ts",
      "meta-parent.ts",
      "meta-static.ts",
      "joined-meta.ts",
      "defer-dyn.ts",
      "template.ts",
      "escape.ts",
      "plus.ts",
      "url.ts",
      "url-string.ts",
      "url-bare.ts",
      "url-paren.ts",
      "url-as.ts",
      "alias.ts",
      "sequence.ts",
      "asserted.ts",
      "satisfies.ts",
      "nonnull.ts",
      "angle.ts",
      "paren.ts",
      "from-js.ts",
      "nested-outer.ts",
      "file-url.ts",
      "alone.ts",
      "alone-url.ts",
      "bound.ts",
      "branch-a.ts",
      "branch-b.ts",
      "folded.ts",
      "other-parent.ts",
      "three.ts",
      "optional.ts",
      "worker.ts",
      "worker-url.ts",
      "to-string-args.ts",
      "one-arg.ts",
      "dir/not-scanned.ts",
    ] {
      write(root, name, "export {};\n");
    }
    write(
      root,
      "static.ts",
      "import \"./static-dep.ts\";\nexport const value = 1;\n",
    );
    write(
      root,
      "deferred.ts",
      "import \"./deferred-dep.ts\";\nexport const deferred = 1;\n",
    );
    write(
      root,
      "dynamic.ts",
      "import \"./dynamic-dep.ts\";\nimport(\"./dynamic-nested.ts\");\n",
    );
    write(
      root,
      "meta.ts",
      "import \"./meta-static.ts\";\nexport const meta = 1;\n",
    );
    write(root, "js-importer.js", "import.defer(\"./from-js.ts\");\n");
    write(root, "data.json", "{ \"ok\": true }\n");
    fs::write(root.join("add.wasm"), [0xff, 0xfe]).unwrap();
    fs::write(root.join("source.wasm"), [0xff, 0xfe]).unwrap();
    let present = url::Url::from_file_path(root.join("file-url.ts")).unwrap();
    let missing =
      url::Url::from_file_path(root.join("absent-file-url.ts")).unwrap();
    write(
      root,
      "entry.ts",
      &format!("{ENTRY}\nimport(\"{present}\");\nimport(\"{missing}\");\n"),
    );

    let files = module_graph(&root.join("entry.ts")).unwrap();
    let mut names: Vec<_> = files
      .iter()
      .map(|path| path.file_name().unwrap().to_str().unwrap().to_string())
      .collect();
    names.sort();
    assert_eq!(
      names,
      [
        "add.wasm",
        "alias.ts",
        "angle.ts",
        "asserted.ts",
        "data.json",
        "defer-dyn.ts",
        "deferred-dep.ts",
        "deferred.ts",
        "dynamic-dep.ts",
        "dynamic-nested.ts",
        "dynamic.ts",
        "entry.ts",
        "escape.ts",
        "file-url.ts",
        "from-js.ts",
        "joined-meta.ts",
        "js-importer.js",
        "meta-parent.ts",
        "meta-static.ts",
        "meta.ts",
        "nested-outer.ts",
        "nonnull.ts",
        "paren.ts",
        "plus.ts",
        "reexport.ts",
        "satisfies.ts",
        "sequence.ts",
        "source.wasm",
        "star.ts",
        "static-dep.ts",
        "static.ts",
        "template.ts",
        "url-as.ts",
        "url-bare.ts",
        "url-paren.ts",
        "url-string.ts",
        "url.ts",
      ]
    );
  }

  #[test]
  fn module_graph_follows_javascript_source_imports() {
    let dir = scratch();
    write(
      &dir.0,
      "entry.ts",
      "import source worker from \"./worker.ts\";\nvoid worker;\n",
    );
    write(&dir.0, "worker.ts", "import \"./dep.ts\";\nexport {};\n");
    write(&dir.0, "dep.ts", "export const n = 1;\n");
    write(&dir.0, "unused.ts", "export {};\n");
    let files = module_graph(&dir.0.join("entry.ts")).unwrap();
    let mut names: Vec<_> = files
      .iter()
      .map(|path| path.file_name().unwrap().to_str().unwrap().to_string())
      .collect();
    names.sort();
    assert_eq!(names, ["dep.ts", "entry.ts", "worker.ts"]);
  }

  #[test]
  fn module_graph_rejects_a_missing_static_import() {
    let dir = scratch();
    write(&dir.0, "entry.ts", "import \"./missing.ts\";\n");
    let error = module_graph(&dir.0.join("entry.ts")).unwrap_err();
    assert!(error.to_string().contains("missing.ts"), "{error}");
  }

  #[test]
  fn module_graph_rejects_a_static_import_from_a_dynamic_module() {
    let dir = scratch();
    write(&dir.0, "entry.ts", "import(\"./present.ts\");\n");
    write(&dir.0, "present.ts", "import \"./missing.ts\";\n");
    let error = module_graph(&dir.0.join("entry.ts")).unwrap_err();
    assert!(error.to_string().contains("missing.ts"), "{error}");
  }

  #[test]
  fn module_graph_copies_text_and_bytes_without_parsing() {
    let dir = scratch();
    let root = &dir.0;
    write(
      root,
      "entry.ts",
      r#"
import "./text.js" with { type: "text" };
import "./bytes.ts" with { type: "bytes" };
import("./dyn.js", { with: { type: "text" } });
import.defer("./defer.js", { with: { type: "bytes" } });
import("./extra.js", { with: { extra: "x", type: "bytes" } });
import("./keyed.js", { "with": { "type": "text" } });
export { value } from "./export.js" with { type: "text" };
export * from "./star.js" with { type: "bytes" };
import("./missing-dynamic.js", { with: { type: "text" } });
"#,
    );
    for name in [
      "text.js",
      "bytes.ts",
      "dyn.js",
      "defer.js",
      "extra.js",
      "keyed.js",
      "export.js",
      "star.js",
    ] {
      write(root, name, "import \"./missing-inside.ts\";\n");
    }
    let files = module_graph(&root.join("entry.ts")).unwrap();
    let mut names: Vec<_> = files
      .iter()
      .map(|path| path.file_name().unwrap().to_str().unwrap().to_string())
      .collect();
    names.sort();
    assert_eq!(
      names,
      [
        "bytes.ts",
        "defer.js",
        "dyn.js",
        "entry.ts",
        "export.js",
        "extra.js",
        "keyed.js",
        "star.js",
        "text.js",
      ]
    );
  }

  #[test]
  fn module_graph_parses_a_text_file_imported_as_javascript() {
    let dir = scratch();
    write(
      &dir.0,
      "entry.ts",
      "import \"./mod.js\" with { type: \"text\" };\nimport \"./mod.js\";\n",
    );
    write(&dir.0, "mod.js", "import \"./missing.ts\";\n");
    let error = module_graph(&dir.0.join("entry.ts")).unwrap_err();
    assert!(error.to_string().contains("missing.ts"), "{error}");
  }

  #[test]
  fn module_graph_parses_javascript_with_other_attributes() {
    let dir = scratch();
    write(
      &dir.0,
      "entry.ts",
      "import \"./mod.js\" with { type: \"css\" };\n",
    );
    write(&dir.0, "mod.js", "import \"./missing.ts\";\n");
    let error = module_graph(&dir.0.join("entry.ts")).unwrap_err();
    assert!(error.to_string().contains("missing.ts"), "{error}");

    let dir = scratch();
    write(
      &dir.0,
      "entry.ts",
      "import(\"./mod.js\", { with: { type: \"json\" } });\n",
    );
    write(&dir.0, "mod.js", "import \"./missing.ts\";\n");
    let error = module_graph(&dir.0.join("entry.ts")).unwrap_err();
    assert!(error.to_string().contains("missing.ts"), "{error}");
  }

  #[test]
  fn module_graph_rejects_a_missing_static_text_import() {
    let dir = scratch();
    write(
      &dir.0,
      "entry.ts",
      "import \"./missing.ts\" with { type: \"text\" };\n",
    );
    let error = module_graph(&dir.0.join("entry.ts")).unwrap_err();
    assert!(error.to_string().contains("missing.ts"), "{error}");
  }

  #[test]
  fn a_lenient_graph_keeps_text_when_a_static_import_is_missing() {
    let dir = scratch();
    write(
      &dir.0,
      "entry.ts",
      "import \"./note.txt\" with { type: \"text\" };\n\
       import \"./missing.ts\";\n",
    );
    write(&dir.0, "note.txt", "hi\n");
    let files =
      super::collect_module_graph(&dir.0.join("entry.ts"), false).unwrap();
    let mut names: Vec<_> = files
      .iter()
      .map(|path| path.file_name().unwrap().to_str().unwrap().to_string())
      .collect();
    names.sort();
    assert_eq!(names, ["entry.ts", "note.txt"]);
  }

  /// The graph records the file the symlink named at startup. Opening the
  /// link after it points somewhere else is a read check.
  #[cfg(unix)]
  #[test]
  fn graph_text_read_rejects_a_swapped_symlink() {
    if std::env::var_os("YUZUKO_GRAPH_SWAP").is_some() {
      graph_text_swap_child();
      return;
    }
    let marker = std::env::temp_dir().join(format!(
      "yuzuko-graph-swap-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
    ));
    let _ = fs::remove_file(&marker);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
      .env("YUZUKO_GRAPH_SWAP", &marker)
      .args([
        "--exact",
        "loader::modules::graph_tests::graph_text_read_rejects_a_swapped_symlink",
        "--test-threads",
        "1",
      ])
      .status()
      .unwrap();
    assert!(status.success(), "{status}");
    assert!(marker.is_file(), "the swap child did not run");
    let _ = fs::remove_file(&marker);
  }

  #[cfg(unix)]
  fn graph_text_swap_child() {
    let marker = std::env::var_os("YUZUKO_GRAPH_SWAP").unwrap();
    let dir = scratch();
    let root = &dir.0;
    let inside = root.join("inside.txt");
    let secret = root.join("secret.txt");
    fs::write(&inside, b"INSIDE").unwrap();
    fs::write(&secret, b"OUTSIDE").unwrap();
    let link = root.join("link.txt");
    std::os::unix::fs::symlink(&inside, &link).unwrap();
    let inside_json = root.join("inside.json");
    let secret_json = root.join("secret.json");
    fs::write(&inside_json, b"{\"ok\":true}").unwrap();
    fs::write(&secret_json, b"{\"leak\":\"OUTSIDE\"}").unwrap();
    let json_link = root.join("link.json");
    std::os::unix::fs::symlink(&inside_json, &json_link).unwrap();
    write(
      root,
      "entry.ts",
      "import value from \"./link.txt\" with { type: \"text\" };\n\
       import data from \"./link.json\" with { type: \"json\" };\n\
       console.log(value);\n",
    );
    let spec = crate::permissions::PermissionSpec::default();
    crate::permissions::install_permissions(&spec, root).unwrap();
    super::note_program_entry(&root.join("entry.ts"));
    let check = super::ModuleRead {
      granted: false,
      kind: None,
      graph: true,
    };
    let bytes = super::read_module(&link, &link, check).unwrap();
    assert_eq!(bytes, b"INSIDE");
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&secret, &link).unwrap();
    let error = super::read_module(&link, &link, check).unwrap_err();
    assert_eq!(error.dom_name.as_deref(), Some("NotCapable"));
    assert!(!error.message.contains("OUTSIDE"), "{}", error.message);
    let json_check = super::ModuleRead {
      granted: false,
      kind: Some(super::EvalKind::Json),
      graph: true,
    };
    let bytes = super::read_module(&json_link, &json_link, json_check).unwrap();
    assert_eq!(bytes, b"{\"ok\":true}");
    fs::remove_file(&json_link).unwrap();
    std::os::unix::fs::symlink(&secret_json, &json_link).unwrap();
    let error =
      super::read_module(&json_link, &json_link, json_check).unwrap_err();
    assert_eq!(error.dom_name.as_deref(), Some("NotCapable"));
    assert!(!error.message.contains("OUTSIDE"), "{}", error.message);
    fs::write(&marker, b"ok").unwrap();
  }

  /// Replacing the entry graph keeps module workers already recorded and
  /// drops files that belonged only to the previous entry.
  #[test]
  fn a_worker_graph_survives_replacing_the_entry() {
    if std::env::var_os("YUZUKO_GRAPH_KEEP").is_some() {
      worker_graph_child();
      return;
    }
    let marker = std::env::temp_dir().join(format!(
      "yuzuko-graph-keep-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
    ));
    let _ = fs::remove_file(&marker);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
      .env("YUZUKO_GRAPH_KEEP", &marker)
      .args([
        "--exact",
        "loader::modules::graph_tests::a_worker_graph_survives_replacing_the_entry",
        "--test-threads",
        "1",
      ])
      .status()
      .unwrap();
    assert!(status.success(), "{status}");
    assert!(marker.is_file(), "the worker-graph child did not run");
    let _ = fs::remove_file(&marker);
  }

  fn worker_graph_child() {
    let marker = std::env::var_os("YUZUKO_GRAPH_KEEP").unwrap();
    let dir = scratch();
    let root = &dir.0;
    write(
      root,
      "entry.ts",
      "import \"./entry.txt\" with { type: \"text\" };\n",
    );
    write(root, "entry.txt", "entry\n");
    write(
      root,
      "worker.ts",
      "import \"./worker.txt\" with { type: \"text\" };\n\
       import data from \"./worker.json\" with { type: \"json\" };\n\
       const name = \"./computed.txt\";\n\
       import(name, { with: { type: \"text\" } });\n",
    );
    write(root, "worker.txt", "worker\n");
    write(root, "worker.json", "{}\n");
    write(root, "computed.txt", "computed\n");
    write(
      root,
      "next.ts",
      "import \"./next.txt\" with { type: \"text\" };\n",
    );
    write(root, "next.txt", "next\n");
    let spec = crate::permissions::PermissionSpec::default();
    crate::permissions::install_permissions(&spec, root).unwrap();
    let allows = |name: &str| super::graph_allows(&root.join(name));
    super::note_program_entry(&root.join("entry.ts"));
    assert!(allows("entry.txt"));
    assert!(!allows("worker.txt"));
    super::note_worker_entry(&root.join("worker.ts"));
    assert!(allows("entry.txt"));
    assert!(allows("worker.txt"));
    assert!(allows("worker.json"));
    assert!(!allows("computed.txt"));
    super::note_worker_entry(&root.join("worker.ts"));
    assert!(allows("worker.txt"));
    super::note_program_entry(&root.join("next.ts"));
    assert!(allows("next.txt"));
    assert!(allows("worker.txt"));
    assert!(allows("worker.json"));
    assert!(!allows("entry.txt"));
    assert!(!allows("computed.txt"));
    #[cfg(unix)]
    {
      let outside = scratch();
      write(&outside.0, "secret.txt", "OUTSIDE\n");
      std::os::unix::fs::symlink(
        outside.0.join("secret.txt"),
        root.join("outside.txt"),
      )
      .unwrap();
      std::os::unix::fs::symlink(
        root.join("inside.txt"),
        root.join("alias.txt"),
      )
      .unwrap();
      write(root, "inside.txt", "in\n");
      write(
        root,
        "link.ts",
        "import \"./outside.txt\" with { type: \"text\" };\n\
         import \"./alias.txt\" with { type: \"text\" };\n\
         import \"./inside.txt\" with { type: \"text\" };\n",
      );
      super::note_program_entry(&root.join("link.ts"));
      assert!(allows("inside.txt"));
      assert!(allows("alias.txt"));
      assert!(!allows("outside.txt"));
      assert!(!super::graph_allows(&outside.0.join("secret.txt")));
      assert!(allows("worker.txt"));

      // `proj2` starts with the directory name `proj`. A component prefix
      // does not treat that sibling as inside the entry directory.
      let base = scratch();
      let proj = base.0.join("proj");
      let proj2 = base.0.join("proj2");
      fs::create_dir_all(&proj).unwrap();
      fs::create_dir_all(&proj2).unwrap();
      write(&proj2, "secret.txt", "OUT\n");
      std::os::unix::fs::symlink(
        proj2.join("secret.txt"),
        proj.join("link.txt"),
      )
      .unwrap();
      write(
        &proj,
        "entry.ts",
        "import \"./link.txt\" with { type: \"text\" };\n\
         import \"./note.txt\" with { type: \"text\" };\n",
      );
      write(&proj, "note.txt", "n\n");
      super::note_program_entry(&proj.join("entry.ts"));
      assert!(super::graph_allows(&proj.join("note.txt")));
      assert!(!super::graph_allows(&proj.join("link.txt")));
      assert!(!super::graph_allows(&proj2.join("secret.txt")));
    }
    fs::write(&marker, b"ok").unwrap();
  }
}

#[cfg(test)]
mod evaluation_tests {
  use std::fs;
  use std::path::PathBuf;

  use super::evaluation_kind;

  fn scratch() -> PathBuf {
    let path = std::env::temp_dir().join(format!(
      "yuzuko-eval-{}-{}",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    fs::canonicalize(&path).unwrap_or(path)
  }

  #[test]
  fn a_non_script_file_is_rejected_without_its_text() {
    let dir = scratch();
    let env = dir.join("ident.env");
    fs::write(&env, "API_KEY=sk_live_CanarySecretValue\n").unwrap();
    let error = evaluation_kind(&env).unwrap_err();
    assert!(
      error.message.contains("type: \"text\""),
      "{}",
      error.message
    );
    assert!(!error.message.contains("sk_live"), "{}", error.message);

    let upper = dir.join("credentials.JSON");
    fs::write(&upper, "export default \"CANARY-JSON-CASE\";\n").unwrap();
    let error = evaluation_kind(&upper).unwrap_err();
    assert!(
      error.message.contains("type: \"text\""),
      "{}",
      error.message
    );
    assert!(
      !error.message.contains("CANARY-JSON-CASE"),
      "{}",
      error.message
    );

    fs::write(dir.join("lib.ts"), "export const marker = 1;\n").unwrap();
    assert!(evaluation_kind(&dir.join("lib.ts")).is_ok());
    fs::write(dir.join("data.json"), "{}\n").unwrap();
    assert!(evaluation_kind(&dir.join("data.json")).is_ok());

    #[cfg(unix)]
    {
      let link = dir.join("linked.ts");
      std::os::unix::fs::symlink(&env, &link).unwrap();
      let error = evaluation_kind(&link).unwrap_err();
      assert!(
        error.message.contains("type: \"text\""),
        "{}",
        error.message
      );
      assert!(!error.message.contains("sk_live"), "{}", error.message);
    }
    let _ = fs::remove_dir_all(dir);
  }
}

#[cfg(test)]
mod package_import_tests {
  use std::fs;
  use std::path::PathBuf;
  use std::sync::atomic::{AtomicU64, Ordering};

  use super::{file_url, resolver, split_fragment, url_with_fragment};

  struct TempDir(PathBuf);

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  #[test]
  fn a_package_import_keeps_its_hash() {
    assert_eq!(split_fragment("#x"), ("#x", None));
    assert_eq!(
      split_fragment("./mod.js#section"),
      ("./mod.js", Some("section"))
    );

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-import-{}-{id}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let _dir = TempDir(dir.clone());
    fs::write(
      dir.join("package.json"),
      "{\"imports\":{\"#x\":\"./mod.js\"}}",
    )
    .unwrap();
    fs::write(dir.join("mod.js"), "export const value = 1;\n").unwrap();
    let referrer = dir.join("main.js");
    fs::write(&referrer, "import '#x';\n").unwrap();

    let (bare, fragment) = split_fragment("#x");
    let resolved = resolver().resolve_file(&referrer, bare).expect("#x");
    assert_eq!(
      resolved.path().canonicalize().unwrap(),
      dir.join("mod.js").canonicalize().unwrap()
    );
    assert!(fragment.is_none());

    let (bare, fragment) = split_fragment("./mod.js#section");
    let resolved = resolver().resolve_file(&referrer, bare).expect("relative");
    let url =
      url_with_fragment(&file_url(resolved.path()).unwrap(), fragment).unwrap();
    assert!(url.ends_with("mod.js#section"), "{url}");
  }
}

#[cfg(test)]
mod synthetic_tests {
  use std::path::Path;

  use super::{
    bind_synthetic, evaluate_bytes, evaluate_json, evaluate_text,
    resolve_callback, source_callback,
  };
  use crate::host::{ModuleRecordKind, SyntheticSource};

  fn names<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    url: &str,
  ) -> (v8::Local<'s, v8::String>, v8::Local<'s, v8::String>) {
    (
      v8::String::new(scope, url).unwrap(),
      v8::String::new(scope, "default").unwrap(),
    )
  }

  fn assert_fulfilled<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    url: &str,
    module: v8::Local<'s, v8::Module>,
    kind: ModuleRecordKind,
    payload: SyntheticSource,
  ) {
    let module = bind_synthetic(
      scope,
      url,
      Path::new("/synthetic"),
      kind,
      module,
      payload,
    );
    module
      .instantiate_module2(scope, resolve_callback, source_callback)
      .unwrap();
    let result = module.evaluate(scope).unwrap();
    let promise = v8::Local::<v8::Promise>::try_from(result)
      .unwrap_or_else(|_| panic!("{url} did not return a promise"));
    assert_eq!(promise.state(), v8::PromiseState::Fulfilled, "{url}");
  }

  #[test]
  fn synthetic_evaluation_steps_return_a_fulfilled_promise() {
    // A deferred namespace evaluates the module synchronously and reads the
    // steps' completion as a promise.
    crate::runtime::with_runtime(
      false,
      false,
      |_| {},
      |scope| {
        let url = "file:///synthetic.json";
        let (name, export) = names(scope, url);
        let module = v8::Module::create_synthetic_module(
          scope,
          name,
          &[export],
          evaluate_json,
        );
        let json = SyntheticSource::Json("{}".to_string());
        assert_fulfilled(scope, url, module, ModuleRecordKind::Json, json);

        let url = "file:///synthetic.txt";
        let (name, export) = names(scope, url);
        let module = v8::Module::create_synthetic_module(
          scope,
          name,
          &[export],
          evaluate_text,
        );
        let text = SyntheticSource::Text("text".to_string());
        assert_fulfilled(scope, url, module, ModuleRecordKind::Text, text);

        let url = "file:///synthetic.bin";
        let (name, export) = names(scope, url);
        let module = v8::Module::create_synthetic_module(
          scope,
          name,
          &[export],
          evaluate_bytes,
        );
        let bytes = SyntheticSource::Bytes(vec![1, 2]);
        assert_fulfilled(scope, url, module, ModuleRecordKind::Bytes, bytes);
        Ok(())
      },
    )
    .unwrap();
  }
}

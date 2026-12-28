//! Per-realm state. V8 callbacks reach it through a thread-local.
//!
//! The main realm stays on the main thread. A dedicated worker runs on its
//! own thread and enters only its own isolate.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use oxc_resolver::Resolver;

use crate::event_loop::platform::TaskQueue;

/// Which module record a URL occupies.
///
/// JavaScript, TypeScript, and a Wasm evaluation import share `Source`.
/// Text, bytes, and JSON of the same URL are separate records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ModuleRecordKind {
  Source,
  Json,
  Text,
  Bytes,
}

/// Source kept until a synthetic module evaluates.
#[derive(Clone, Debug)]
pub(crate) enum SyntheticSource {
  Json(String),
  Text(String),
  Bytes(Vec<u8>),
}

pub struct ModuleEntry {
  pub url: String,
  pub path: PathBuf,
  pub module: v8::Global<v8::Module>,
  pub kind: ModuleRecordKind,
  /// Module-map generation that owns this record. Lookup uses the current one.
  pub generation: u64,
}

pub struct RegisteredTest {
  pub name: String,
  pub function: v8::Global<v8::Function>,
  pub ignore: bool,
  pub only: bool,
  pub timeout: Option<std::time::Duration>,
  /// `None` inherits what the process has.
  pub permissions: Option<[crate::permissions::Wanted; 6]>,
  /// Attempts after a failed one.
  pub retry: u32,
  /// Runs after the first, each of which must pass.
  pub repeats: u32,
  /// Fail for a timer left running.
  pub sanitize_ops: bool,
  /// Fail for `Yuzuko.exit`.
  pub sanitize_exit: bool,
}

pub enum TimerCallback {
  Function(v8::Global<v8::Function>),
  Code(String),
  /// Report promise rejections that still have no handler.
  FlushRejections,
  /// A host callback. Its id is negative so `clearTimeout` does not see it.
  Host(Box<dyn FnOnce(&mut v8::PinScope)>),
}

pub struct DeferredRejection {
  pub promise: v8::Global<v8::Promise>,
  pub reason: Option<v8::Global<v8::Value>>,
}

/// A dynamic `import.defer()` whose asynchronous dependencies are still
/// running. The id is callback data. The globals stay on this state so they
/// drop while the isolate is alive.
pub(crate) struct DeferredImport {
  pub resolver: v8::Global<v8::PromiseResolver>,
  pub module: v8::Global<v8::Module>,
}

pub struct Timer {
  pub id: i32,
  pub when: Instant,
  pub repeat_ms: Option<f64>,
  pub callback: TimerCallback,
  pub args: Vec<v8::Global<v8::Value>>,
  /// `file:` URL of the script that scheduled this timer.
  ///
  /// Host timers stay `None`, so a hot reload does not drop them.
  pub owner: Option<String>,
  /// Continuation captured when a user timer or animation frame was scheduled.
  ///
  /// `None` for host timers, which must not change the continuation. `Some`
  /// is stored even when the value is `undefined`, so a timer scheduled
  /// outside a span does not observe a span that is active when it fires.
  pub continuation: Option<v8::Global<v8::Value>>,
  /// HTML timer nesting level of the task that runs this timer: one more
  /// than the level of the task that scheduled it.
  pub nesting: u32,
}

/// Which global this isolate is hosting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealmKind {
  Window,
  DedicatedWorker,
}

pub struct HostState {
  pub queue: Arc<TaskQueue>,
  pub kind: RealmKind,
  /// `0` is the main realm. Dedicated workers use a process-wide id.
  pub agent_id: u64,
  pub resolver: Resolver,
  pub modules: HashMap<i32, ModuleEntry>,
  pub strip_cache: HashMap<PathBuf, (SystemTime, u64, String)>,
  pub synthetic_sources: HashMap<i32, SyntheticSource>,
  /// Compiled `WebAssembly.Module` objects, keyed by [`source_cache_key`].
  /// Source-phase imports return these without instantiating them.
  pub wasm_modules: HashMap<String, v8::Global<v8::Object>>,
  /// JavaScript `ModuleSource` objects, keyed by [`source_cache_key`].
  pub js_sources: HashMap<String, v8::Global<v8::Object>>,
  /// `WebAssembly.Instance` objects. Keys are the module URL and, after
  /// evaluation, the module namespace. The Wasm ESM wrapper reads `.exports`
  /// through an internal module, so a mutable global stays a
  /// `WebAssembly.Global`. This map is not a property of `import.meta`.
  pub wasm_instances: Option<v8::Global<v8::Map>>,
  /// Synthetic module that wrapper imports to reach `wasm_instances`.
  pub(crate) wasm_bridge: Option<v8::Global<v8::Module>>,
  /// Function templates for `#[op]` classes, so inheritance reuses one template.
  pub templates: HashMap<std::any::TypeId, v8::Global<v8::FunctionTemplate>>,
  /// Whether an error no script handled ends the process.
  pub exit_on_uncaught: bool,
  /// Ids `setTimeout` and `setInterval` returned while a test ran.
  pub test_timers: std::collections::HashSet<i32>,
  /// The unhandled rejection that ended the process.
  pub fatal_rejection: Option<String>,
  pub unhandled: HashMap<i32, String>,
  /// Rejections waiting for the notification task. A handler attached before
  /// that task removes the entry and no event is fired.
  pub deferred_rejections: HashMap<i32, DeferredRejection>,
  pub deferred_imports: HashMap<i32, DeferredImport>,
  /// Dynamic imports whose files are still being read.
  pub(crate) dynamic_imports: crate::loader::modules::dynamic::Queue,
  /// Next id for [`DeferredImport`]. `0` is skipped.
  pub next_deferred_import: i32,
  pub rejection_notify_queued: bool,
  pub capture_log: bool,
  pub logs: Vec<String>,
  pub tests: Vec<RegisteredTest>,
  pub in_test: bool,
  /// The running test has `sanitizeExit: false`.
  pub test_may_exit: bool,
  pub test_error: Option<String>,
  pub timers: Vec<Timer>,
  /// Ids cleared while their own callback was on the stack, so that an
  /// interval is not scheduled again.
  pub cleared_timers: HashSet<i32>,
  pub next_timer_id: i32,
  /// Timer nesting level of the running task, or 0 outside a timer task.
  pub timer_nesting: u32,
  /// A timer ran since the last completed job.
  pub timer_ran_last: bool,
  /// Ids that must not keep the event loop alive.
  ///
  /// A timer is referenced unless its id is in this set. `fire` removes the
  /// timer before the callback, so an `unrefTimer` during that callback is
  /// recorded here and still applies when an interval is pushed back.
  pub timer_unref: HashSet<i32>,
  /// Ids whose callbacks are on the stack. An unref during the callback
  /// still names a live timer.
  pub firing_timers: HashSet<i32>,
  pub time_origin: Instant,
  pub time_origin_ms: f64,
  pub rejection_hook: Option<v8::Global<v8::Function>>,
  pub dom_exception: Option<v8::Global<v8::Function>>,
  /// Built-ins captured before user code runs. See [`crate::intrinsics`].
  pub intrinsics: HashMap<&'static str, v8::Global<v8::Value>>,
  /// WebIDL setlike and maplike interfaces for this realm.
  pub(crate) webidl: crate::webidl::RealmCollections,
  /// One `toString` per Temporal class, captured before user code.
  /// Calling it checks that class's internal slot.
  pub temporal_to_string: [Option<v8::Global<v8::Function>>; 8],
  /// `Function.prototype[Symbol.hasInstance]`, captured before user code.
  pub ordinary_has_instance: Option<v8::Global<v8::Function>>,
  /// `URL.prototype.href` getter, captured before user code.
  pub url_href: Option<v8::Global<v8::Function>>,
  /// `AbortSignal.prototype.aborted` getter, captured before user code.
  pub abort_aborted: Option<v8::Global<v8::Function>>,
  /// Adds an abort algorithm to a signal, installed by the DOM.
  pub abort_algorithm: Option<v8::Global<v8::Function>>,
  /// `AbortSignal.prototype.reason` getter, captured before user code.
  pub abort_reason: Option<v8::Global<v8::Function>>,
  /// Directory of the entry module. `file:` fetch may not leave it.
  pub entry_dir: Option<PathBuf>,
  /// Absolute `file:` URL of the entry module. Relative fetch resolves here.
  pub entry_url: Option<String>,
  /// Module-map generation. `0` for an ordinary run and for a worker.
  /// `--watch-hmr` advances it so a re-evaluated specifier is a new record.
  pub module_generation: u64,
  /// Specifiers this hot reload compiles again. `None` outside that reload.
  pub(crate) reload_fresh: Option<HashSet<(String, ModuleRecordKind)>>,
  /// Identity hash to URL for a module that is not in [`Self::modules`].
  ///
  /// An `AudioWorklet` module is compiled in the worklet context. `import.meta`
  /// reads this URL. Hot reload does not walk the map.
  pub script_urls: HashMap<i32, String>,
}

thread_local! {
    static STATE: RefCell<Option<HostState>> = const { RefCell::new(None) };
}

impl HostState {
  pub(crate) fn empty(
    queue: Arc<TaskQueue>,
    kind: RealmKind,
    agent_id: u64,
  ) -> Self {
    let (time_origin, time_origin_ms) = time_origin();
    Self {
      queue,
      kind,
      agent_id,
      resolver: crate::loader::modules::resolver(),
      modules: HashMap::new(),
      strip_cache: HashMap::new(),
      synthetic_sources: HashMap::new(),
      wasm_modules: HashMap::new(),
      js_sources: HashMap::new(),
      wasm_instances: None,
      wasm_bridge: None,
      templates: HashMap::new(),
      exit_on_uncaught: false,
      test_timers: Default::default(),
      fatal_rejection: None,
      unhandled: HashMap::new(),
      deferred_rejections: HashMap::new(),
      deferred_imports: HashMap::new(),
      dynamic_imports: Default::default(),
      next_deferred_import: 1,
      rejection_notify_queued: false,
      capture_log: false,
      logs: Vec::new(),
      tests: Vec::new(),
      in_test: false,
      test_may_exit: false,
      test_error: None,
      timers: Vec::new(),
      cleared_timers: HashSet::new(),
      next_timer_id: 0,
      timer_nesting: 0,
      timer_ran_last: false,
      timer_unref: HashSet::new(),
      firing_timers: HashSet::new(),
      time_origin,
      time_origin_ms,
      rejection_hook: None,
      dom_exception: None,
      intrinsics: HashMap::new(),
      webidl: crate::webidl::RealmCollections::empty(),
      temporal_to_string: std::array::from_fn(|_| None),
      ordinary_has_instance: None,
      url_href: None,
      abort_aborted: None,
      abort_algorithm: None,
      abort_reason: None,
      entry_dir: None,
      entry_url: None,
      module_generation: 0,
      reload_fresh: None,
      script_urls: HashMap::new(),
    }
  }
}

pub fn enter(state: HostState) {
  STATE.with(|slot| *slot.borrow_mut() = Some(state));
}

pub fn exit() {
  STATE.with(|slot| *slot.borrow_mut() = None);
}

#[inline]
pub fn with<T>(f: impl FnOnce(&HostState) -> T) -> T {
  STATE.with(|slot| {
    let state = slot.borrow();
    f(state.as_ref().expect("runtime state"))
  })
}

/// Time origin of the realm on this thread.
///
/// `None` when the thread has not entered a realm. A unit test can read the
/// performance clock without one.
#[inline]
pub(crate) fn try_clock() -> Option<(Instant, f64)> {
  STATE.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .map(|state| (state.time_origin, state.time_origin_ms))
  })
}

#[inline]
pub fn with_mut<T>(f: impl FnOnce(&mut HostState) -> T) -> T {
  STATE.with(|slot| {
    let mut state = slot.borrow_mut();
    f(state.as_mut().expect("runtime state"))
  })
}

pub fn module_path(hash: i32) -> Option<PathBuf> {
  with(|state| state.modules.get(&hash).map(|entry| entry.path.clone()))
}

pub fn module_url(hash: i32) -> Option<String> {
  with(|state| {
    state
      .modules
      .get(&hash)
      .map(|entry| entry.url.clone())
      .or_else(|| state.script_urls.get(&hash).cloned())
  })
}

/// Records `url` for a module that stays out of the application module map.
pub fn note_script_url(hash: i32, url: &str) {
  with_mut(|state| {
    state.script_urls.insert(hash, url.to_string());
  });
}

pub fn module_generation() -> u64 {
  with(|state| state.module_generation)
}

pub(crate) fn set_module_generation(generation: u64) {
  with_mut(|state| state.module_generation = generation);
}

pub(crate) fn set_reload_fresh(fresh: HashSet<(String, ModuleRecordKind)>) {
  with_mut(|state| state.reload_fresh = Some(fresh));
}

pub(crate) fn clear_reload_fresh() {
  with_mut(|state| state.reload_fresh = None);
}

/// `true` while `--watch-hmr` is reloading a chosen set of modules.
pub fn reload_targets_modules() -> bool {
  with(|state| state.reload_fresh.is_some())
}

/// `true` when `url` is one of the modules this reload evaluates again.
pub fn module_reloaded(url: &str) -> bool {
  with(|state| {
    state
      .reload_fresh
      .as_ref()
      .is_some_and(|fresh| fresh.iter().any(|(entry, _kind)| entry == url))
  })
}

/// `true` when a module record from an earlier generation stays in this reload.
///
/// A re-evaluated specifier's previous record is in the fresh set, so a
/// reload of every live module does not count.
pub fn reload_keeps_module() -> bool {
  with(|state| {
    let Some(fresh) = state.reload_fresh.as_ref() else {
      return false;
    };
    let current = state.module_generation;
    state.modules.values().any(|entry| {
      entry.generation != current
        && !fresh.contains(&(entry.url.clone(), entry.kind))
    })
  })
}

/// Cache key for a source-phase object.
///
/// The key follows the live record. A module that this reload does not
/// evaluate keeps the object from the generation that compiled it. Generation
/// 0 keeps the bare URL. Module URLs do not contain NUL.
pub(crate) fn source_cache_key(url: &str) -> String {
  let generation = with(|state| source_generation(state, url));
  if generation == 0 {
    url.to_string()
  } else {
    format!("{url}\0{generation}")
  }
}

fn source_generation(state: &HostState, url: &str) -> u64 {
  let current = state.module_generation;
  let mut older = None;
  let mut any = None;
  for entry in state.modules.values() {
    if entry.url != url || entry.kind != ModuleRecordKind::Source {
      continue;
    }
    if any.is_none_or(|best: u64| entry.generation > best) {
      any = Some(entry.generation);
    }
    if entry.generation != current
      && older.is_none_or(|best: u64| entry.generation > best)
    {
      older = Some(entry.generation);
    }
  }
  if let Some(fresh) = state.reload_fresh.as_ref() {
    if fresh.contains(&(url.to_string(), ModuleRecordKind::Source)) {
      return current;
    }
    if let Some(generation) = older {
      return generation;
    }
    return current;
  }
  any.unwrap_or(current)
}

pub(crate) fn cache_key_generation(key: &str) -> u64 {
  match key.rsplit_once('\0') {
    Some((_, generation)) => generation.parse().unwrap_or(0),
    None => 0,
  }
}

/// Installs an empty instance map so the next evaluation does not see the
/// previous graph's `WebAssembly.Instance` objects.
pub(crate) fn replace_wasm_instances(scope: &mut v8::PinScope) {
  let map = v8::Map::new(scope);
  let stored = v8::Global::new(scope, map);
  with_mut(|state| state.wasm_instances = Some(stored));
}

pub fn wasm_instances<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Map> {
  let existing = with(|state| state.wasm_instances.clone());
  if let Some(map) = existing {
    return v8::Local::new(scope, map);
  }
  let map = v8::Map::new(scope);
  let stored = v8::Global::new(scope, map);
  with_mut(|state| state.wasm_instances = Some(stored));
  map
}

#[inline]
pub fn queue() -> Arc<TaskQueue> {
  with(|state| Arc::clone(&state.queue))
}

#[inline]
pub fn is_dedicated_worker() -> bool {
  with(|state| state.kind == RealmKind::DedicatedWorker)
}

/// Whether this thread is a dedicated worker.
///
/// A thread that has not entered a realm is not one. Callers that record a
/// canvas draw use this so a unit test can mark the canvas without a realm.
#[inline]
pub fn try_is_dedicated_worker() -> bool {
  STATE.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .is_some_and(|state| state.kind == RealmKind::DedicatedWorker)
  })
}

#[inline]
pub fn agent_id() -> u64 {
  with(|state| state.agent_id)
}

#[inline]
pub fn try_agent_id() -> Option<u64> {
  STATE.with(|slot| slot.borrow().as_ref().map(|state| state.agent_id))
}

pub fn entry_dir() -> Option<PathBuf> {
  with(|state| state.entry_dir.clone())
}

pub fn entry_url() -> Option<String> {
  with(|state| state.entry_url.clone())
}

/// Whether `url` is the module this realm started with.
pub(crate) fn is_entry_module(url: &str) -> bool {
  with(|state| match state.kind {
    RealmKind::Window => crate::sys::process::is_main_module(url),
    RealmKind::DedicatedWorker => state.entry_url.as_deref() == Some(url),
  })
}

/// The serialized origin of the entry module. An opaque origin is `"null"`.
pub fn entry_origin() -> String {
  entry_url()
    .and_then(|entry| url::Url::parse(&entry).ok())
    .map_or_else(
      || "null".to_string(),
      |url| url.origin().ascii_serialization(),
    )
}

/// `None` when this thread has not entered a realm. A unit test can parse an
/// absolute URL without one. A relative URL then fails.
pub fn try_entry_url() -> Option<String> {
  STATE.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .and_then(|state| state.entry_url.clone())
  })
}

/// Resolves relative `fetch` and `Request` URLs against `url`.
///
/// The WPT runner points network tests at `http://web-platform.test` while
/// `file:` stays sandboxed under the suite directory.
pub fn set_entry_url(url: String) {
  with_mut(|state| state.entry_url = Some(url));
}

/// Widens the `file:` sandbox to a directory without changing the entry URL.
///
/// The WPT runner uses this so a test can fetch `/images/...` under the suite
/// root while relative URLs still resolve against the test file.
pub fn set_sandbox_dir(path: &std::path::Path) {
  let absolute = crate::loader::modules::absolute(path)
    .unwrap_or_else(|_| path.to_path_buf());
  let dir = crate::loader::modules::canonicalize(&absolute).unwrap_or(absolute);
  with_mut(|state| {
    state.entry_dir = Some(dir);
  });
}

/// Records the entry file used to sandbox `file:` fetch.
pub fn set_file_root(path: &std::path::Path) {
  let absolute = crate::loader::modules::absolute(path)
    .unwrap_or_else(|_| path.to_path_buf());
  let file =
    crate::loader::modules::canonicalize(&absolute).unwrap_or(absolute);
  let dir = file
    .parent()
    .map(std::path::Path::to_path_buf)
    .unwrap_or_else(|| file.clone());
  let url = crate::loader::modules::file_url(&file).ok();
  with_mut(|state| {
    state.entry_dir = Some(dir);
    state.entry_url = url;
  });
}

/// Records the first failure of the test that is currently running.
///
/// Returns whether a test is running. Callers report the exception on the
/// page only when this is false.
pub fn note_test_error(message: impl Into<String>) -> bool {
  with_mut(|state| {
    if !state.in_test {
      return false;
    }
    if state.test_error.is_none() {
      state.test_error = Some(message.into());
    }
    true
  })
}

pub fn set_rejection_hook(
  scope: &mut v8::PinScope,
  function: v8::Local<v8::Function>,
) {
  let function = v8::Global::new(scope, function);
  with_mut(|state| state.rejection_hook = Some(function));
}

pub fn set_dom_exception(
  scope: &mut v8::PinScope,
  constructor: v8::Local<v8::Function>,
) {
  let constructor = v8::Global::new(scope, constructor);
  with_mut(|state| state.dom_exception = Some(constructor));
}

pub fn time_origin() -> (Instant, f64) {
  let instant = Instant::now();
  let millis = SystemTime::now()
    .duration_since(SystemTime::UNIX_EPOCH)
    .map(|duration| duration.as_secs_f64() * 1000.0)
    .unwrap_or(0.0);
  (instant, millis)
}

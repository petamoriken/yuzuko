//! Process entry points for `yuzuko run` and `yuzuko test`.

use std::any::TypeId;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock};

use crate::event_loop::platform::{HostPlatform, TaskQueue};
use crate::host::{self, RealmKind, RegisteredTest};
use crate::loader::modules::{self, dynamic_import, instantiate_and_evaluate};
use crate::op::OpError;
use crate::permissions::{KIND_NAMES, Wanted};
use crate::telemetry::LogSeverity;
use std::rc::Rc;
use std::time::Duration;

static V8_INIT: Once = Once::new();
static QUEUE: OnceLock<Arc<TaskQueue>> = OnceLock::new();
static PLATFORM: OnceLock<v8::SharedRef<v8::Platform>> = OnceLock::new();
static RUNTIME: Mutex<()> = Mutex::new(());
static RETAIN_HOST_LOOP: AtomicBool = AtomicBool::new(false);
/// Set by a packaged launch before the first realm. `Yuzuko.build.standalone`
/// copies this value on the main realm and in a dedicated worker.
static BUILD_STANDALONE: AtomicBool = AtomicBool::new(false);

struct ConsoleState {
  times: HashMap<String, f64>,
  counts: HashMap<String, u32>,
  depth: u32,
}

thread_local! {
  static WASM_IN_FLIGHT: Cell<i32> = const { Cell::new(0) };
  static CONSOLE: RefCell<ConsoleState> = RefCell::new(ConsoleState {
    times: HashMap::new(),
    counts: HashMap::new(),
    depth: 0,
  });
  /// The line editor is sitting on a prompt. The next console line starts
  /// on its own row, and [`editor_line_broke`] reports that.
  static EDITOR_LINE: Cell<bool> = const { Cell::new(false) };
  static EDITOR_BROKE: Cell<bool> = const { Cell::new(false) };
}

/// Marks that the Unix line editor owns the current terminal row.
pub(crate) fn editor_hold_line(hold: bool) {
  EDITOR_LINE.with(|flag| flag.set(hold));
  if hold {
    EDITOR_BROKE.with(|flag| flag.set(false));
  }
}

/// Whether console output moved off the prompt line since the last call.
pub(crate) fn editor_line_broke() -> bool {
  EDITOR_BROKE.with(|flag| flag.replace(false))
}

fn wasm_in_flight() -> i32 {
  WASM_IN_FLIGHT.with(|count| count.get())
}

fn wasm_enter(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let _ = scope;
  WASM_IN_FLIGHT.with(|count| count.set(count.get().saturating_add(1)));
}

fn wasm_leave(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let _ = scope;
  WASM_IN_FLIGHT.with(|count| count.set(count.get().saturating_sub(1)));
}

#[derive(Debug)]
pub struct RuntimeError {
  pub message: String,
  /// Set when `Yuzuko.exit` requested this status. The message stays empty.
  pub exit_code: Option<u8>,
  /// Set when a watch session should load this path again.
  pub reload_path: Option<PathBuf>,
  /// DOMException name when the failure is a web exception.
  pub dom_name: Option<String>,
  /// The script failed to parse. The owner receives a plain `error` event.
  pub parse_error: bool,
  /// `Worker.terminate` aborted the script. The owner does not get an error.
  pub(crate) terminated: bool,
}

impl RuntimeError {
  pub fn message(message: impl Into<String>) -> Self {
    Self {
      message: message.into(),
      exit_code: None,
      reload_path: None,
      dom_name: None,
      parse_error: false,
      terminated: false,
    }
  }

  pub fn dom(name: impl Into<String>, message: impl Into<String>) -> Self {
    Self {
      message: message.into(),
      exit_code: None,
      reload_path: None,
      dom_name: Some(name.into()),
      parse_error: false,
      terminated: false,
    }
  }

  pub fn exit(code: u8) -> Self {
    Self {
      message: String::new(),
      exit_code: Some(code),
      reload_path: None,
      dom_name: None,
      parse_error: false,
      terminated: false,
    }
  }

  pub(crate) fn reload(path: PathBuf) -> Self {
    let message = path.display().to_string();
    Self {
      message,
      exit_code: None,
      reload_path: Some(path),
      dom_name: None,
      parse_error: false,
      terminated: false,
    }
  }

  pub(crate) fn parse(message: impl Into<String>) -> Self {
    Self {
      message: message.into(),
      exit_code: None,
      reload_path: None,
      dom_name: None,
      parse_error: true,
      terminated: false,
    }
  }

  pub(crate) fn terminated() -> Self {
    Self {
      message: String::new(),
      exit_code: None,
      reload_path: None,
      dom_name: None,
      parse_error: false,
      terminated: true,
    }
  }
}

/// How `yuzuko run` watches the module graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchMode {
  /// A new isolate and realm for each run.
  Restart,
  /// The same isolate and realm. The next generation is a new module graph.
  Hot,
}

/// Keeps the process window loop across `--watch` realm restarts.
///
/// winit often cannot build a second `EventLoop` in one process. A watch
/// session closes windows and leaves the loop in place.
pub fn set_retain_host_loop(retain: bool) {
  RETAIN_HOST_LOOP.store(retain, Ordering::Relaxed);
}

pub fn retain_host_loop() -> bool {
  RETAIN_HOST_LOOP.load(Ordering::Relaxed)
}

/// Maps a finished entry to a process status.
///
/// A normal return is 0. `Yuzuko.exit` returns its code and is not an error
/// to print. Any other failure stays an error.
pub fn status_of(result: Result<(), RuntimeError>) -> Result<u8, RuntimeError> {
  match result {
    Ok(()) => Ok(0),
    Err(error) => match error.exit_code {
      Some(code) => Ok(code),
      None => Err(error),
    },
  }
}

fn exiting() -> bool {
  crate::sys::process::exit_code().is_some()
}

fn bail_if_exit() -> Result<(), RuntimeError> {
  match crate::sys::process::exit_code() {
    Some(code) => Err(RuntimeError::exit(code)),
    None => Ok(()),
  }
}

impl std::fmt::Display for RuntimeError {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter.write_str(&self.message)
  }
}

impl std::error::Error for RuntimeError {}

pub fn run_file(path: &Path) -> Result<(), RuntimeError> {
  run_file_sandboxed(path, None)
}

/// Evaluates `path`. When `sandbox` is set, `file:` fetch may use that
/// directory instead of the entry file's parent. `import.meta.url` stays on
/// `path`.
pub fn run_file_sandboxed(
  path: &Path,
  sandbox: Option<&Path>,
) -> Result<(), RuntimeError> {
  let path = crate::loader::modules::canonicalize(path)
    .unwrap_or_else(|_| path.to_path_buf());
  let sandbox = sandbox.map(|path| {
    crate::loader::modules::canonicalize(path)
      .unwrap_or_else(|_| path.to_path_buf())
  });
  with_runtime(
    false,
    false,
    |_| {},
    |scope| {
      host::set_file_root(&path);
      host::with_mut(|state| state.exit_on_uncaught = true);
      if let Some(sandbox) = &sandbox {
        host::set_sandbox_dir(sandbox);
      }
      modules::note_program_entry(&path);
      let outcome = (|| {
        let module = modules::compile_entry(scope, &path)?;
        let module = v8::Local::new(scope, module);
        let value = instantiate_and_evaluate(scope, module)?;
        settle(scope, value)?;
        pump(scope)?;
        report_unhandled()
      })();
      match host::with_mut(|state| state.fatal_rejection.take()) {
        Some(message) => Err(RuntimeError::message(message)),
        // A script that ends by itself takes `Yuzuko.exitCode`.
        None => match (outcome, crate::sys::process::pending_status()) {
          (Ok(()), code) if code != 0 => Err(RuntimeError::exit(code)),
          (outcome, _) => outcome,
        },
      }
    },
  )
}

struct WatchSession {
  retain_loop: bool,
}

impl WatchSession {
  fn start(mode: WatchMode) -> Self {
    let retain_loop = mode == WatchMode::Restart;
    if retain_loop {
      set_retain_host_loop(true);
    }
    crate::watch::arm();
    Self { retain_loop }
  }
}

impl Drop for WatchSession {
  fn drop(&mut self) {
    crate::watch::disarm();
    if self.retain_loop {
      set_retain_host_loop(false);
    }
  }
}

/// Runs `path` until `Yuzuko.exit`. A missing file returns status 2.
pub fn run_file_watch(
  path: &Path,
  mode: WatchMode,
  clear_screen: bool,
) -> Result<u8, RuntimeError> {
  let path = crate::loader::modules::canonicalize(path)
    .unwrap_or_else(|_| path.to_path_buf());
  if !path.is_file() {
    eprintln!("cannot open entry {}", path.display());
    return Ok(2);
  }
  let _session = WatchSession::start(mode);
  match mode {
    WatchMode::Restart => run_watch_restart(&path, clear_screen),
    WatchMode::Hot => run_watch_hot(&path, clear_screen),
  }
}

fn run_watch_restart(
  path: &Path,
  clear_screen: bool,
) -> Result<u8, RuntimeError> {
  clear_watch_screen(clear_screen);
  eprintln!("Watcher Process started.");
  loop {
    let outcome = with_runtime(
      false,
      false,
      |_| {},
      |scope| {
        host::set_file_root(path);
        run_entry(scope, path)?;
        pump(scope)?;
        report_unhandled()
      },
    );
    match outcome {
      Ok(()) => {
        eprintln!("Watcher Process finished. Restarting on file change...");
        let changed = wait_for_file_change();
        clear_watch_screen(clear_screen);
        eprintln!(
          "Watcher Restarting! File change detected: {}",
          changed.display()
        );
      }
      Err(error) => {
        if let Some(code) = error.exit_code {
          return Ok(code);
        }
        if let Some(changed) = error.reload_path {
          clear_watch_screen(clear_screen);
          eprintln!(
            "Watcher Restarting! File change detected: {}",
            changed.display()
          );
          continue;
        }
        eprintln!("{error}");
        eprintln!("Watcher Process failed. Restarting on file change...");
        let changed = wait_for_file_change();
        clear_watch_screen(clear_screen);
        eprintln!(
          "Watcher Restarting! File change detected: {}",
          changed.display()
        );
      }
    }
  }
}

fn run_watch_hot(path: &Path, clear_screen: bool) -> Result<u8, RuntimeError> {
  clear_watch_screen(clear_screen);
  eprintln!("HMR Process started.");
  match with_runtime(
    false,
    false,
    |_| {},
    |scope| {
      host::set_file_root(path);
      drive_hot(scope, path, clear_screen)
    },
  ) {
    Ok(()) => Ok(0),
    Err(error) => match error.exit_code {
      Some(code) => Ok(code),
      None => Err(error),
    },
  }
}

fn drive_hot(
  scope: &mut v8::PinScope,
  path: &Path,
  clear_screen: bool,
) -> Result<(), RuntimeError> {
  let mut pending: Option<PathBuf> = None;
  loop {
    let changed = pending.take();
    let outcome = if let Some(changed_path) = changed.as_deref() {
      reload_entry(scope, path, changed_path, clear_screen)
    } else {
      run_entry(scope, path)
    };
    match outcome {
      Err(error) if error.exit_code.is_some() => return Err(error),
      Err(error) if error.reload_path.is_some() => {
        pending = error.reload_path;
        continue;
      }
      Err(error) => {
        eprintln!("{error}");
        let label = changed.as_deref().unwrap_or(path);
        eprintln!("HMR failed to reload {}.", label.display());
        if changed.is_none() {
          quiesce_for_reload(scope);
          modules::purge_generation(host::module_generation());
          // The failed generation's modules are gone, so a window or audio
          // context stays only when `globalThis` still points at it.
          crate::extensions::reload_settled(scope, false);
        }
      }
      Ok(()) => {
        if let Some(changed) = &changed {
          eprintln!("HMR Reloaded {}.", changed.display());
        }
      }
    }
    match pump(scope) {
      Err(error) if error.exit_code.is_some() => return Err(error),
      Err(error) if error.reload_path.is_some() => {
        pending = error.reload_path;
      }
      Err(error) => return Err(error),
      Ok(()) => {
        if let Err(error) = report_unhandled() {
          eprintln!("{error}");
        }
        if !crate::watch::active() {
          return Ok(());
        }
        pending = Some(wait_for_reload(scope)?);
      }
    }
  }
}

fn run_entry(
  scope: &mut v8::PinScope,
  path: &Path,
) -> Result<(), RuntimeError> {
  modules::note_program_entry(path);
  let module = modules::compile_entry(scope, path)?;
  let module = v8::Local::new(scope, module);
  let value = instantiate_and_evaluate(scope, module)?;
  settle(scope, value)
}

fn reload_entry(
  scope: &mut v8::PinScope,
  entry: &Path,
  changed: &Path,
  clear_screen: bool,
) -> Result<(), RuntimeError> {
  modules::note_program_entry(entry);
  let plan = modules::plan_reload(scope, changed, entry);
  let previous = host::module_generation();
  let next = previous + 1;
  host::set_module_generation(next);
  host::set_reload_fresh(plan.fresh.clone());
  if let Err(error) = modules::compile_fresh(scope, &plan) {
    abandon_reload(next, previous);
    return Err(error);
  }
  // `import.meta` is initialized while the graph links, so the fresh instance
  // map has to be in place before `instantiate`. A failed link puts the
  // previous map back and leaves that program running.
  let saved_instances = host::with(|state| state.wasm_instances.clone());
  host::replace_wasm_instances(scope);
  if let Err(error) = modules::link_fresh(scope, &plan) {
    host::with_mut(|state| state.wasm_instances = saved_instances);
    abandon_reload(next, previous);
    return Err(error);
  }
  modules::merge_stable_wasm(scope, saved_instances.as_ref(), &plan.fresh);
  clear_watch_screen(clear_screen);
  quiesce_for_reload(scope);
  let evaluated = modules::evaluate_fresh(scope, &plan);
  modules::purge_replaced(next, &plan.fresh);
  modules::record_wasm_namespaces(scope);
  // Retain reads which modules were re-evaluated. Clear that set before
  // settling, so a dynamic import during the promise uses the live record.
  crate::extensions::reload_settled(scope, true);
  host::clear_reload_fresh();
  let values = evaluated?;
  for value in values {
    let value = v8::Local::new(scope, &value);
    settle(scope, value)?;
  }
  Ok(())
}

fn abandon_reload(next: u64, previous: u64) {
  modules::purge_generation(next);
  host::set_module_generation(previous);
  host::clear_reload_fresh();
}

fn wait_for_reload(scope: &mut v8::PinScope) -> Result<PathBuf, RuntimeError> {
  loop {
    bail_if_exit()?;
    if let Some(path) = crate::watch::poll() {
      return Ok(path);
    }
    if pump_once(scope) {
      continue;
    }
    bail_if_exit()?;
    if let Some(path) = crate::watch::poll() {
      return Ok(path);
    }
    realm_wait(Some(crate::watch::POLL));
  }
}

fn wait_for_file_change() -> PathBuf {
  loop {
    if let Some(path) = crate::watch::poll() {
      return path;
    }
    std::thread::sleep(crate::watch::POLL);
  }
}

fn clear_watch_screen(enabled: bool) {
  if !enabled || !std::io::stderr().is_terminal() {
    return;
  }
  let mut err = std::io::stderr();
  let _ = write!(err, "\x1B[H\x1B[2J\x1B[3J");
  let _ = err.flush();
}

/// Drops host resources from the previous evaluation without leaving the realm.
///
/// A module reload drops listeners, timers, workers, and GPU devices owned by
/// the modules being evaluated again. A module that stays keeps its window,
/// its audio device, and the host timers that drive playback. The first
/// evaluation's failure has no such set and clears the realm's host resources.
fn quiesce_for_reload(scope: &mut v8::PinScope) {
  if host::reload_targets_modules() {
    crate::worker::terminate_reloaded_workers();
    crate::event_loop::timers::clear_reloaded();
    crate::extensions::reload();
    crate::extensions::reload_scope(scope);
    return;
  }
  crate::worker::terminate_child_workers();
  crate::event_loop::timers::clear_all();
  #[cfg(feature = "fs")]
  crate::fs::clear();
  #[cfg(feature = "udp")]
  crate::net::udp::clear();
  #[cfg(feature = "tcp")]
  crate::net::tcp::clear();
  #[cfg(feature = "tcp")]
  crate::net::tls::clear();
  #[cfg(feature = "signal")]
  crate::sys::signal::release_listeners();
  #[cfg(feature = "child")]
  crate::sys::child::clear();
  #[cfg(feature = "ffi")]
  crate::sys::ffi::clear();
  crate::event_loop::jobs::clear();
  crate::event_loop::scheduler::clear();
  host::with_mut(|state| {
    state.unhandled.clear();
    state.deferred_rejections.clear();
    state.deferred_imports.clear();
    state.dynamic_imports.clear();
    state.rejection_notify_queued = false;
  });
  crate::extensions::reload();
  crate::extensions::reload_scope(scope);
}

pub fn run_scripts(sources: &[&str]) -> Result<Vec<String>, RuntimeError> {
  run_script_list(sources, |_| {})
}

/// Result of classic scripts evaluated in a fresh realm.
pub struct ClassicRun {
  /// `done_key` on `globalThis` when it is a string.
  pub value: Option<String>,
  /// A script failed to compile or threw before the event loop finished.
  pub error: Option<String>,
}

/// Evaluates classic scripts in order, then pumps tasks until `done_key` is a
/// string, the loop is idle, or `deadline` passes.
///
/// `base` is the file dynamic `import()` resolves against. Classic scripts
/// have no module URL of their own.
pub fn run_classic_scripts(
  scripts: &[String],
  done_key: &str,
  deadline: std::time::Duration,
  base: Option<&Path>,
  sandbox: Option<&Path>,
) -> Result<ClassicRun, RuntimeError> {
  run_classic_scripts_at(scripts, done_key, deadline, base, sandbox, None)
}

/// Same as [`run_classic_scripts`], but relative URLs use `entry_url` when
/// it is set. `file:` remains confined to `sandbox`.
pub fn run_classic_scripts_at(
  scripts: &[String],
  done_key: &str,
  deadline: std::time::Duration,
  base: Option<&Path>,
  sandbox: Option<&Path>,
  entry_url: Option<&str>,
) -> Result<ClassicRun, RuntimeError> {
  let mut session = ClassicSession::new();
  session.run(scripts, done_key, deadline, base, sandbox, entry_url)
}

/// One isolate that hosts a fresh realm for each classic-script run.
///
/// WPT keeps this for the suite so each testharness file is a new context
/// without creating a new isolate. Function templates and interned scripts
/// stay on the isolate across those realms.
pub struct ClassicSession {
  _lock: MutexGuard<'static, ()>,
  isolate: v8::OwnedIsolate,
  queue: Arc<TaskQueue>,
  in_realm: bool,
  runs: u32,
  templates: HashMap<TypeId, v8::Global<v8::FunctionTemplate>>,
  shared: Vec<SharedScript>,
}

/// Source compiled once on a [`ClassicSession`] and bound in later realms.
#[derive(Clone, Copy, Debug)]
pub struct InternedScript(u32);

/// One classic script in a [`ClassicSession::run_parts`] list.
pub enum ClassicPart<'a> {
  Shared(InternedScript),
  Source(&'a str),
}

struct SharedScript {
  source: String,
  unbound: Option<v8::Global<v8::UnboundScript>>,
}

const SHARED_ORIGIN: &str = "yuzuko:wpt";

impl ClassicSession {
  pub fn new() -> Self {
    let lock = RUNTIME.lock().expect("runtime lock");
    crate::sys::process::clear_exit();
    WASM_IN_FLIGHT.with(|count| count.set(0));
    init_v8();
    let queue = QUEUE.get().expect("task queue").clone();
    queue.discard_v8_tasks();
    let mut isolate = v8::Isolate::new(isolate_params());
    configure_isolate(&mut isolate);
    Self {
      _lock: lock,
      isolate,
      queue,
      in_realm: false,
      runs: 0,
      templates: HashMap::new(),
      shared: Vec::new(),
    }
  }

  /// Compiles `source` on the first run and reuses that script in later realms.
  pub fn intern(&mut self, source: impl Into<String>) -> InternedScript {
    let id = u32::try_from(self.shared.len()).expect("interned scripts");
    self.shared.push(SharedScript {
      source: source.into(),
      unbound: None,
    });
    InternedScript(id)
  }

  pub fn interned_source(&self, script: InternedScript) -> &str {
    &self.shared[script.0 as usize].source
  }

  /// Evaluates classic scripts in a new realm on this isolate.
  pub fn run(
    &mut self,
    scripts: &[String],
    done_key: &str,
    deadline: std::time::Duration,
    base: Option<&Path>,
    sandbox: Option<&Path>,
    entry_url: Option<&str>,
  ) -> Result<ClassicRun, RuntimeError> {
    let parts: Vec<ClassicPart<'_>> = scripts
      .iter()
      .map(|script| ClassicPart::Source(script))
      .collect();
    self.run_parts(&parts, done_key, deadline, base, sandbox, entry_url)
  }

  /// Same as [`Self::run`], with interned scripts bound instead of recompiled.
  pub fn run_parts(
    &mut self,
    parts: &[ClassicPart<'_>],
    done_key: &str,
    deadline: std::time::Duration,
    base: Option<&Path>,
    sandbox: Option<&Path>,
    entry_url: Option<&str>,
  ) -> Result<ClassicRun, RuntimeError> {
    self.enter_realm();
    struct Guard<'a> {
      isolate: &'a mut v8::OwnedIsolate,
      queue: &'a Arc<TaskQueue>,
      in_realm: &'a mut bool,
      runs: &'a mut u32,
      templates: &'a mut HashMap<TypeId, v8::Global<v8::FunctionTemplate>>,
      shared: &'a mut Vec<SharedScript>,
    }
    impl Drop for Guard<'_> {
      fn drop(&mut self) {
        leave_realm(
          self.isolate,
          self.queue,
          self.in_realm,
          self.runs,
          self.templates,
        );
      }
    }
    let guard = Guard {
      isolate: &mut self.isolate,
      queue: &self.queue,
      in_realm: &mut self.in_realm,
      runs: &mut self.runs,
      templates: &mut self.templates,
      shared: &mut self.shared,
    };
    let deadline = std::time::Instant::now() + deadline;
    let base_url = base.and_then(|path| modules::file_url(path).ok());
    run_classic_body(
      guard.isolate,
      guard.shared,
      parts,
      done_key,
      deadline,
      base,
      sandbox,
      entry_url,
      base_url.as_deref(),
    )
  }

  fn enter_realm(&mut self) {
    crate::sys::process::clear_exit();
    WASM_IN_FLIGHT.with(|count| count.set(0));
    self.queue.discard_v8_tasks();
    let mut state =
      host::HostState::empty(Arc::clone(&self.queue), RealmKind::Window, 0);
    state.templates = std::mem::take(&mut self.templates);
    host::enter(state);
    crate::worker::attach_main(Arc::clone(&self.queue));
    crate::worker::set_isolate_handle(
      crate::worker::MAIN_AGENT,
      self.isolate.thread_safe_handle(),
    );
    self.in_realm = true;
  }
}

impl Default for ClassicSession {
  fn default() -> Self {
    Self::new()
  }
}

impl Drop for ClassicSession {
  fn drop(&mut self) {
    if self.in_realm {
      teardown_realm();
      self.in_realm = false;
    }
    self.queue.discard_v8_tasks();
    crate::worker::detach_main();
    host::exit();
  }
}

fn leave_realm(
  isolate: &mut v8::OwnedIsolate,
  queue: &Arc<TaskQueue>,
  in_realm: &mut bool,
  runs: &mut u32,
  templates: &mut HashMap<TypeId, v8::Global<v8::FunctionTemplate>>,
) {
  if !*in_realm {
    return;
  }
  teardown_realm();
  queue.discard_v8_tasks();
  crate::worker::detach_main();
  *templates = host::with_mut(|state| std::mem::take(&mut state.templates));
  host::exit();
  isolate.clear_kept_objects();
  *runs += 1;
  if (*runs).is_multiple_of(32) {
    isolate.low_memory_notification();
  }
  *in_realm = false;
}

#[allow(clippy::too_many_arguments)]
fn run_classic_body(
  isolate: &mut v8::OwnedIsolate,
  shared: &mut [SharedScript],
  parts: &[ClassicPart<'_>],
  done_key: &str,
  deadline: std::time::Instant,
  base: Option<&Path>,
  sandbox: Option<&Path>,
  entry_url: Option<&str>,
  base_url: Option<&str>,
) -> Result<ClassicRun, RuntimeError> {
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);
  install_realm(scope, false);
  if let Some(path) = base {
    host::set_file_root(path);
  }
  if let Some(root) = sandbox {
    host::set_sandbox_dir(root);
  }
  if let Some(url) = entry_url {
    host::set_entry_url(url.to_string());
  }
  for part in parts {
    if let Some(run) = run_classic_part(scope, shared, part, base_url)? {
      return Ok(run);
    }
  }
  pump_until(scope, deadline, done_key)?;
  Ok(ClassicRun {
    value: global_string(scope, done_key),
    error: None,
  })
}

fn run_classic_part(
  scope: &mut v8::PinScope<'_, '_>,
  shared: &mut [SharedScript],
  part: &ClassicPart<'_>,
  base_url: Option<&str>,
) -> Result<Option<ClassicRun>, RuntimeError> {
  match part {
    ClassicPart::Shared(InternedScript(id)) => {
      let slot = &mut shared[*id as usize];
      v8::tc_scope!(let tc, scope);
      if let Some(unbound) = slot.unbound.as_ref() {
        let local = v8::Local::new(tc, unbound);
        let compiled = local.bind_to_current_context(tc);
        if compiled.run(tc).is_none() {
          bail_if_exit()?;
          let text = modules::exception_text!(tc, "failed to run script");
          return Ok(Some(ClassicRun {
            value: None,
            error: Some(text),
          }));
        }
        return Ok(None);
      }
      let Some(code) = v8::String::new(tc, &slot.source) else {
        return Ok(Some(ClassicRun {
          value: None,
          error: Some("script is too large".to_string()),
        }));
      };
      let origin = script_origin(tc, Some(SHARED_ORIGIN));
      let Some(compiled) = v8::Script::compile(tc, code, origin.as_ref())
      else {
        let text = modules::exception_text!(tc, "failed to compile script");
        return Ok(Some(ClassicRun {
          value: None,
          error: Some(text),
        }));
      };
      let unbound = compiled.get_unbound_script(tc);
      slot.unbound = Some(v8::Global::new(tc, unbound));
      if compiled.run(tc).is_none() {
        bail_if_exit()?;
        let text = modules::exception_text!(tc, "failed to run script");
        return Ok(Some(ClassicRun {
          value: None,
          error: Some(text),
        }));
      }
      Ok(None)
    }
    ClassicPart::Source(script) => {
      v8::tc_scope!(let tc, scope);
      let Some(code) = v8::String::new(tc, script) else {
        return Ok(Some(ClassicRun {
          value: None,
          error: Some("script is too large".to_string()),
        }));
      };
      let origin = script_origin(tc, base_url);
      let Some(compiled) = v8::Script::compile(tc, code, origin.as_ref())
      else {
        let text = modules::exception_text!(tc, "failed to compile script");
        return Ok(Some(ClassicRun {
          value: None,
          error: Some(text),
        }));
      };
      if compiled.run(tc).is_none() {
        bail_if_exit()?;
        let text = modules::exception_text!(tc, "failed to run script");
        return Ok(Some(ClassicRun {
          value: None,
          error: Some(text),
        }));
      }
      Ok(None)
    }
  }
}

#[cfg(test)]
pub(crate) fn run_scripts_after(
  prepare: impl FnOnce(&mut v8::PinScope<'_, '_>),
  sources: &[&str],
) -> Result<Vec<String>, RuntimeError> {
  run_script_list(sources, prepare)
}

/// Runs one classic `importScripts` body.
///
/// A parse failure stays a string. A runtime throw is put back on `scope`
/// so the caller can propagate that value.
pub(crate) fn eval_classic_import(
  scope: &mut v8::PinScope,
  url: &str,
  source: &str,
) -> Result<(), crate::worker::ImportScriptError> {
  let failed: Result<(), (v8::Global<v8::Value>, u32, u32)> = {
    v8::tc_scope!(let tc, scope);
    let Some(code) = v8::String::new(tc, source) else {
      return Err(crate::worker::ImportScriptError::Parse {
        message: "script is too large".to_string(),
        line: 0,
        column: 0,
      });
    };
    let origin = script_origin(tc, Some(url));
    let Some(compiled) = v8::Script::compile(tc, code, origin.as_ref()) else {
      let message = tc.message();
      let (line, column) = site_from_message(tc, message);
      let text = modules::exception_text!(tc, "failed to compile script");
      return Err(crate::worker::ImportScriptError::Parse {
        message: text,
        line,
        column,
      });
    };
    if compiled.run(tc).is_some() {
      return Ok(());
    }
    if exiting() {
      return Err(crate::worker::ImportScriptError::Exit);
    }
    // Leave the termination exception in place. When this script was entered
    // from JavaScript, dropping the TryCatch rethrows it into the caller.
    if tc.has_terminated() {
      return Err(crate::worker::ImportScriptError::Terminated);
    }
    let message = tc.message();
    let (line, column) = site_from_message(tc, message);
    let exception = tc
      .exception()
      .map(|value| v8::Global::new(tc, value))
      .unwrap_or_else(|| {
        let undefined: v8::Local<v8::Value> = v8::undefined(tc).into();
        v8::Global::new(tc, undefined)
      });
    tc.reset();
    Err((exception, line, column))
  };
  let Err((exception, line, column)) = failed else {
    return Ok(());
  };
  Err(crate::worker::ImportScriptError::Thrown {
    error: exception,
    line,
    column,
  })
}

fn site_from_message(
  scope: &mut v8::PinScope,
  message: Option<v8::Local<v8::Message>>,
) -> (u32, u32) {
  let Some(message) = message else {
    return (0, 0);
  };
  let line = message
    .get_line_number(scope)
    .and_then(|number| u32::try_from(number).ok())
    .unwrap_or(0);
  let column = u32::try_from(message.get_start_column()).unwrap_or(0);
  (line, column)
}

/// Boots a dedicated worker isolate and runs `body` on its thread.
pub(crate) fn run_worker_isolate(
  id: u64,
  queue: Arc<TaskQueue>,
  script: crate::worker::WorkerScript,
) {
  init_v8();
  let mut state =
    host::HostState::empty(Arc::clone(&queue), RealmKind::DedicatedWorker, id);
  state.entry_dir = script.sandbox.clone();
  state.entry_url = Some(script.url.clone());
  host::enter(state);
  let mut isolate = v8::Isolate::new(isolate_params());
  let token = crate::event_loop::platform::isolate_token(&isolate);
  crate::event_loop::platform::bind_isolate(token, Arc::clone(&queue));
  configure_isolate(&mut isolate);
  {
    v8::scope!(let scope, &mut isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);
    let _lease = crate::telemetry::ScopeLease::enter(scope);
    install_realm(scope, false);
    // Published after the realm is installed, so that `terminate()` cannot
    // abort the host's own scripts. The check below sees an earlier one.
    crate::worker::set_isolate_handle(id, scope.thread_safe_handle());
    if let Some(parent) = &script.parent {
      crate::telemetry::publish_context(scope, parent);
    }
    let result: Result<(), RuntimeError> = (|| {
      if exiting() || !crate::worker::agent_alive(id) {
        return Ok(());
      }
      let loaded = crate::worker::load_worker_source(
        &script.url,
        script.sandbox.as_deref(),
      )
      .map_err(|error| match error {
        crate::worker::WorkerLoadError::Message(message) => {
          RuntimeError::message(message)
        }
        crate::worker::WorkerLoadError::Denied { name, message } => {
          RuntimeError::dom(name, message)
        }
      })?;
      crate::worker::clear_script_site();
      if script.kind == crate::worker::ScriptKind::Module {
        let path = loaded.path.ok_or_else(|| {
          RuntimeError::message("A module worker needs a file path".to_string())
        })?;
        // Record this worker's graph before it evaluates. Files it imports
        // are then part of the program, including files the entry never
        // imports. The worker script itself was already a read check.
        modules::note_worker_entry(&path);
        let module = modules::compile_entry(scope, &path)?;
        let module = v8::Local::new(scope, module);
        match instantiate_and_evaluate(scope, module) {
          Ok(value) => report_rejected_module(scope, value),
          Err(error) if error.terminated => return Err(error),
          Err(error)
            if error.parse_error
              || error.dom_name.is_some()
              || error.exit_code.is_some() =>
          {
            return Err(error);
          }
          Err(error) => {
            let text = v8::String::new(scope, &error.message)
              .unwrap_or_else(|| v8::String::new(scope, "").unwrap());
            let created = v8::Exception::error(scope, text);
            report_worker_exception(scope, created);
          }
        }
      } else {
        match eval_classic_import(scope, &script.url, &loaded.text) {
          Ok(()) => {}
          Err(crate::worker::ImportScriptError::Parse { message, .. }) => {
            return Err(RuntimeError::parse(message));
          }
          Err(crate::worker::ImportScriptError::Exit) => {
            return Err(RuntimeError::exit(
              crate::sys::process::exit_code().unwrap_or(0),
            ));
          }
          Err(crate::worker::ImportScriptError::Terminated) => {
            return Err(RuntimeError::terminated());
          }
          Err(crate::worker::ImportScriptError::Thrown { error, .. }) => {
            let error = v8::Local::new(scope, error);
            report_worker_exception(scope, error);
          }
        }
      }
      Ok(())
    })();
    if let Err(error) = result {
      // `Yuzuko.exit` from this worker is process shutdown, not an error
      // event on the parent. `terminate()` aborts the script and does not
      // report that abort.
      if !error.terminated && !exiting() && crate::worker::agent_alive(id) {
        report_worker_failure(id, &script.url, error);
      }
    } else {
      while crate::worker::agent_alive(id) && !crate::worker::worker_closing(id)
      {
        crate::worker::clear_script_site();
        if exiting() {
          break;
        }
        if !pump_once(scope) {
          if exiting()
            || !crate::worker::agent_alive(id)
            || crate::worker::worker_closing(id)
          {
            break;
          }
          // This loop is still alive for messages. An unreferenced timer does
          // not show up in `has_pending`, so include its deadline here.
          // Cap that sleep so a host language or connectivity change is sampled.
          queue.wait(cap_sample_wait(crate::event_loop::timers::next_wait()));
        }
      }
    }
    // `close()` leaves the agent alive through the script so the owner can
    // receive its last `postMessage`. Mark it dead once that script returns.
    crate::worker::mark_dead(id);
    crate::telemetry::flush_scope(scope);
    teardown_realm();
  }
  crate::event_loop::platform::unbind_isolate(token);
  host::exit();
}

/// A module evaluation returns a promise. A top-level throw rejects that
/// promise instead of throwing out of `evaluate`, at once or after an `await`.
/// Report the reason once.
fn report_rejected_module(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) {
  let Ok(promise) = v8::Local::<v8::Promise>::try_from(value) else {
    return;
  };
  if let Ok(report) = crate::op::try_function(scope, report_module_rejection) {
    let _ = promise.catch(scope, report);
  }
}

fn report_module_rejection(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  report_worker_exception(scope, args.get(0));
}

fn report_worker_exception(
  scope: &mut v8::PinScope,
  error: v8::Local<v8::Value>,
) {
  let global = crate::js::global(scope);
  let Some(name) = v8::String::new(scope, "reportError") else {
    return;
  };
  let Some(report) = global
    .get(scope, name.into())
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
  else {
    return;
  };
  let _ = report.call(scope, global.into(), &[error]);
}

fn report_worker_failure(id: u64, url: &str, error: RuntimeError) {
  let Some(parent) = crate::worker::parent_agent(id) else {
    crate::worker::mark_dead(id);
    return;
  };
  let message = match error.dom_name {
    Some(name) => format!("{name}: {}", error.message),
    None => error.message,
  };
  let site = crate::worker::take_script_site();
  let (filename, line, column) = match site {
    Some(site) => (site.filename, site.line, site.column),
    None => (url.to_string(), 0, 0),
  };
  crate::worker::post_inbound(
    parent,
    crate::worker::Inbound::Failed {
      worker: id,
      message,
      filename,
      line,
      column,
      parse: error.parse_error,
    },
  );
  crate::worker::mark_dead(id);
}

pub(crate) fn script_origin<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  base_url: Option<&str>,
) -> Option<v8::ScriptOrigin<'s>> {
  let url = base_url?;
  let name = v8::String::new(scope, url)?;
  Some(v8::ScriptOrigin::new(
    scope,
    name.into(),
    0,
    0,
    false,
    -1,
    None,
    false,
    false,
    false,
    None,
  ))
}

fn run_script_list(
  sources: &[&str],
  prepare: impl FnOnce(&mut v8::PinScope<'_, '_>),
) -> Result<Vec<String>, RuntimeError> {
  with_runtime(true, false, prepare, |scope| {
    for source in sources {
      {
        v8::tc_scope!(let tc, scope);
        let Some(code) = v8::String::new(tc, source) else {
          return Err(RuntimeError::message("script is too large".to_string()));
        };
        let script = match v8::Script::compile(tc, code, None) {
          Some(script) => script,
          None => {
            let text = modules::exception_text!(tc, "failed to compile script");
            return Err(RuntimeError::message(text));
          }
        };
        if script.run(tc).is_none() {
          bail_if_exit()?;
          let text = modules::exception_text!(tc, "failed to run script");
          return Err(RuntimeError::message(text));
        }
      }
      // The script is one macrotask. Checkpoint microtasks before the next one.
      pump(scope)?;
    }
    let logs = host::with(|state| state.logs.clone());
    Ok(logs)
  })
}

#[cfg(test)]
pub(crate) fn event_loop_waits() -> usize {
  init_v8();
  QUEUE.get().map(|queue| queue.wait_count()).unwrap_or(0)
}

pub fn run_tests(
  paths: &[PathBuf],
  filter: Option<&str>,
) -> Result<i32, RuntimeError> {
  let files = collect_tests(paths);
  if files.is_empty() {
    print_line(false, "ok | 0 passed | 0 failed | 0 ignored");
    return Ok(0);
  }
  let mut passed = 0;
  let mut failed = 0;
  let mut ignored = 0;
  let mut only_seen = false;
  for file in files {
    let outcome = run_test_file(&file, filter)?;
    passed += outcome.passed;
    failed += outcome.failed;
    ignored += outcome.ignored;
    only_seen |= outcome.only_seen;
  }
  print_line(
    false,
    &format!("ok | {passed} passed | {failed} failed | {ignored} ignored"),
  );
  if only_seen {
    print_line(
      true,
      "error: Test failed because the \"only\" option was used",
    );
    return Ok(1);
  }
  Ok(if failed == 0 { 0 } else { 1 })
}

struct TestOutcome {
  passed: u32,
  failed: u32,
  ignored: u32,
  only_seen: bool,
}

fn run_test_file(
  path: &Path,
  filter: Option<&str>,
) -> Result<TestOutcome, RuntimeError> {
  with_runtime(
    false,
    true,
    |_| {},
    |scope| {
      host::set_file_root(path);
      let contexts = test_contexts(scope)?;
      let origin = modules::file_url(path)?;
      modules::note_program_entry(path);
      let module = modules::compile_entry(scope, path)?;
      let module = v8::Local::new(scope, module);
      let value = instantiate_and_evaluate(scope, module)?;
      settle(scope, value)?;
      drain(scope)?;
      report_unhandled()?;
      let tests = host::with_mut(|state| std::mem::take(&mut state.tests));
      let only_seen = tests.iter().any(|test| test.only);
      let mut passed = 0;
      let mut failed = 0;
      let mut ignored = 0;
      for test in tests {
        if filter.is_some_and(|needle| !test.name.contains(needle)) {
          continue;
        }
        if test.ignore || (only_seen && !test.only) {
          ignored += 1;
          print_line(false, &format!("ignored | {}", test.name));
          continue;
        }
        match execute_repeatedly(scope, &test, &contexts, &origin) {
          Ok(()) => {
            passed += 1;
            print_line(false, &format!("ok | {}", test.name));
          }
          Err(error) if error.exit_code.is_some() => return Err(error),
          Err(error) => {
            failed += 1;
            print_line(false, &format!("failed | {}", test.name));
            print_line(true, &error.message);
          }
        }
      }
      Ok(TestOutcome {
        passed,
        failed,
        ignored,
        only_seen,
      })
    },
  )
}

/// Runs `test` once and `repeats` more times, giving each run `retry` more
/// attempts.
fn execute_repeatedly(
  scope: &mut v8::PinScope<'_, '_>,
  test: &RegisteredTest,
  contexts: &v8::Global<v8::Function>,
  origin: &str,
) -> Result<(), RuntimeError> {
  for _ in 0..=test.repeats {
    let mut attempt = 0;
    loop {
      match execute_test(scope, test, contexts, origin) {
        Ok(()) => break,
        Err(error) if error.exit_code.is_none() && attempt < test.retry => {
          attempt += 1;
          print_line(
            false,
            &format!("retrying | {} (attempt {attempt} failed)", test.name),
          );
          print_line(true, &error.message);
        }
        Err(error) => return Err(error),
      }
    }
  }
  Ok(())
}

fn execute_test(
  scope: &mut v8::PinScope<'_, '_>,
  test: &RegisteredTest,
  contexts: &v8::Global<v8::Function>,
  origin: &str,
) -> Result<(), RuntimeError> {
  host::with_mut(|state| {
    state.in_test = true;
    state.test_may_exit = !test.sanitize_exit;
    state.test_error = None;
    state.test_timers.clear();
    state.unhandled.clear();
  });
  let delayed_before = host::queue().pending_delayed();
  // Held until the test and what it left in the loop have run.
  let _narrowed = match &test.permissions {
    Some(wanted) => match crate::permissions::narrow(wanted) {
      Ok(narrowed) => Some(narrowed),
      Err(error) => {
        host::with_mut(|state| state.in_test = false);
        let text = match error {
          OpError::Dom { name, message } => format!("{name}: {message}"),
          OpError::Type(message) => format!("TypeError: {message}"),
          OpError::Range(message) => format!("RangeError: {message}"),
          OpError::Thrown(_) => "the permissions could not be read".to_string(),
        };
        return Err(RuntimeError::message(text));
      }
    },
    None => None,
  };
  let function = v8::Local::new(scope, &test.function);
  let receiver = scope.get_current_context().global(scope);
  let (test_context, finish) = {
    let failed =
      || RuntimeError::message("the test context failed".to_string());
    let name = v8::String::new(scope, &test.name).ok_or_else(failed)?;
    let origin = v8::String::new(scope, origin).ok_or_else(failed)?;
    let root = v8::Local::new(scope, contexts);
    let pair = root
      .call(scope, receiver.into(), &[name.into(), origin.into()])
      .and_then(|value| v8::Local::<v8::Array>::try_from(value).ok())
      .ok_or_else(failed)?;
    let context = pair
      .get_index(scope, 0)
      .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
      .ok_or_else(failed)?;
    let finish = pair
      .get_index(scope, 1)
      .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
      .ok_or_else(failed)?;
    (context, finish)
  };
  crate::navigator::bind_test_context(scope, test_context);
  crate::extensions::quiesce(scope, false);
  let result = {
    v8::tc_scope!(let tc, scope);
    match function.call(tc, receiver.into(), &[test_context.into()]) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => {
        bail_if_exit()?;
        let text = modules::exception_text!(tc, "test threw");
        Err(RuntimeError::message(text))
      }
    }
  };
  let outcome = (|| {
    let result = v8::Local::new(scope, result?);
    let settled = match test.timeout {
      Some(timeout) => settle_within(scope, result, timeout),
      None => settle(scope, result),
    };
    // A step still running when its parent ends fails the test.
    let receiver = v8::undefined(scope);
    finish.call(scope, receiver.into(), &[]);
    scope.perform_microtask_checkpoint();
    bail_if_exit()?;
    // A timer the test started and did not end fails it, and is cleared so
    // that the loop can empty.
    let left = crate::event_loop::timers::left_by_test();
    crate::event_loop::timers::clear_ids(&left);
    settled?;
    drain(scope)?;
    if let Some(error) = host::with_mut(|state| state.test_error.take()) {
      return Err(RuntimeError::message(error));
    }
    if test.sanitize_ops
      && (!left.is_empty() || host::queue().pending_delayed() > delayed_before)
    {
      return Err(RuntimeError::message(format!(
        "{} left a timer running",
        test.name
      )));
    }
    report_unhandled()?;
    Ok(())
  })();
  host::with_mut(|state| state.in_test = false);
  outcome
}

/// Runs what a test left in the event loop. Repeating host work stops until
/// the next test, so that the loop can empty.
fn drain(scope: &mut v8::PinScope<'_, '_>) -> Result<(), RuntimeError> {
  crate::extensions::quiesce(scope, true);
  pump(scope)
}

/// [`settle`], failing when `timeout` passes first. A test that never yields
/// is not interrupted.
fn settle_within(
  scope: &mut v8::PinScope<'_, '_>,
  value: v8::Local<v8::Value>,
  timeout: Duration,
) -> Result<(), RuntimeError> {
  let Ok(promise) = v8::Local::<v8::Promise>::try_from(value) else {
    return Ok(());
  };
  let expired = Rc::new(Cell::new(false));
  let flag = Rc::clone(&expired);
  // Also what wakes a loop that waits for something later.
  let timer = crate::event_loop::timers::schedule_host(timeout, move |_| {
    flag.set(true);
  });
  let outcome = loop {
    bail_if_exit()?;
    match promise.state() {
      v8::PromiseState::Fulfilled => break Ok(()),
      v8::PromiseState::Rejected => break rejected(scope, promise),
      v8::PromiseState::Pending if expired.get() => {
        break Err(RuntimeError::message(format!(
          "Test timed out after {}ms.",
          timeout.as_millis()
        )));
      }
      v8::PromiseState::Pending => {
        pump_once(scope);
      }
    }
  };
  crate::event_loop::timers::cancel_host(timer);
  outcome
}

fn settle(
  scope: &mut v8::PinScope<'_, '_>,
  value: v8::Local<v8::Value>,
) -> Result<(), RuntimeError> {
  let Ok(promise) = v8::Local::<v8::Promise>::try_from(value) else {
    return Ok(());
  };
  let promise = v8::Global::new(scope, promise);
  loop {
    bail_if_exit()?;
    if let Some(path) = crate::watch::poll() {
      return Err(RuntimeError::reload(path));
    }
    let local = v8::Local::new(scope, &promise);
    match local.state() {
      v8::PromiseState::Pending => {
        // The resolving reaction runs inside `pump_once`. That call can
        // then find an idle queue and return false, so read the state again
        // before treating the promise as stuck.
        if !pump_once(scope) {
          bail_if_exit()?;
          if let Some(path) = crate::watch::poll() {
            return Err(RuntimeError::reload(path));
          }
          if promise_is_pending(scope, &promise) {
            if crate::watch::active() {
              realm_wait(Some(crate::watch::POLL));
              continue;
            }
            return Err(RuntimeError::message(
              "the event loop stopped while a promise was still pending"
                .to_string(),
            ));
          }
        }
      }
      v8::PromiseState::Fulfilled => return Ok(()),
      v8::PromiseState::Rejected => {
        bail_if_exit()?;
        return rejected(scope, local);
      }
    }
  }
}

fn promise_is_pending(
  scope: &mut v8::PinScope,
  promise: &v8::Global<v8::Promise>,
) -> bool {
  v8::Local::new(scope, promise).state() == v8::PromiseState::Pending
}

fn rejected(
  scope: &mut v8::PinScope,
  promise: v8::Local<v8::Promise>,
) -> Result<(), RuntimeError> {
  let reason = promise.result(scope);
  let text = modules::exception_stack(scope, reason).unwrap_or_else(|| {
    crate::js::rust_string_or(scope, reason, "promise rejected")
  });
  let Some(fields) = crate::telemetry::exception_fields(scope, reason) else {
    return Err(RuntimeError::terminated());
  };
  let context = crate::telemetry::read_context(scope);
  crate::telemetry::emit_log(
    LogSeverity::Error,
    &text,
    context.as_ref(),
    &fields,
    crate::telemetry::LogSource::Runtime,
  );
  Err(RuntimeError::message(text))
}

fn global_string(scope: &mut v8::PinScope, key: &str) -> Option<String> {
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, key)?;
  let value = global.get(scope, key.into())?;
  if !value.is_string() {
    return None;
  }
  value
    .to_string(scope)
    .map(|text| text.to_rust_string_lossy(scope))
}

/// When to keep the event loop asleep, reported by a feature crate.
pub struct LoopInterest {
  /// An open surface (or similar host resource) is still alive.
  pub keep_alive: bool,
  /// Soonest moment that crate wants another turn. `None` waits until a task
  /// is posted.
  pub next_wait: Option<std::time::Duration>,
}

type DriveFn = fn(&mut v8::PinScope) -> bool;
type InterestFn = fn() -> LoopInterest;
type WaitFn = fn(Option<std::time::Duration>);

struct LoopHooks {
  drive: DriveFn,
  interest: InterestFn,
  wait: WaitFn,
}

fn default_drive(_scope: &mut v8::PinScope) -> bool {
  false
}

fn default_interest() -> LoopInterest {
  LoopInterest {
    keep_alive: false,
    next_wait: None,
  }
}

fn default_wait(timeout: Option<std::time::Duration>) {
  host::queue().wait(timeout);
}

fn loop_hooks() -> std::sync::MutexGuard<'static, LoopHooks> {
  use std::sync::Mutex;
  static HOOKS: Mutex<LoopHooks> = Mutex::new(LoopHooks {
    drive: default_drive,
    interest: default_interest,
    wait: default_wait,
  });
  HOOKS.lock().expect("event loop hooks")
}

/// Replaces the process-wide frame driver. Feature crates call this once.
pub fn set_loop_hooks(drive: DriveFn, interest: InterestFn, wait: WaitFn) {
  *loop_hooks() = LoopHooks {
    drive,
    interest,
    wait,
  };
}

pub fn set_task_waker(waker: Option<std::sync::Arc<dyn Fn() + Send + Sync>>) {
  host::queue().set_waker(waker);
}

/// Wakes the REPL editor when it is blocked on stdin.
///
/// [`set_task_waker`] stays the window event loop. A winit wake does not
/// interrupt `poll` on the terminal, so playback installs this beside it.
pub(crate) fn set_io_waker(
  waker: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
) {
  host::queue().set_io_waker(waker);
}

pub fn wait_for_tasks(timeout: Option<std::time::Duration>) {
  host::queue().wait(timeout);
}

/// Whether a worker [`crate::worker::post_inbound`] poked this agent since the
/// previous poll. Clears the flag.
pub fn poll_task_poke() -> bool {
  host::queue().poll_poke()
}

fn drive_loop(scope: &mut v8::PinScope) -> bool {
  let drive = loop_hooks().drive;
  drive(scope)
}

fn loop_interest() -> LoopInterest {
  let interest = loop_hooks().interest;
  interest()
}

pub(crate) fn loop_wait(timeout: Option<std::time::Duration>) {
  let wait = loop_hooks().wait;
  wait(cap_sample_wait(timeout));
}

fn pump_until(
  scope: &mut v8::PinScope<'_, '_>,
  deadline: std::time::Instant,
  done_key: &str,
) -> Result<(), RuntimeError> {
  loop {
    // Each turn has its own handle scope. Values made while it runs would
    // otherwise stay alive until the loop ends.
    v8::scope!(let scope, scope);
    bail_if_exit()?;
    if global_string(scope, done_key).is_some() {
      return bail_if_exit();
    }
    // A worker reply can land as the deadline expires. Deliver what is
    // already queued before treating the harness as unfinished.
    let expired = std::time::Instant::now() >= deadline;
    scope.perform_microtask_checkpoint();
    bail_if_exit()?;
    if global_string(scope, done_key).is_some() {
      return bail_if_exit();
    }
    if crate::event_loop::idle::poll_idle_timeout(scope) {
      continue;
    }
    if crate::event_loop::scheduler::run_before_timers(scope) {
      continue;
    }
    if let Some(timer) = crate::event_loop::timers::poll_due() {
      crate::event_loop::timers::fire(scope, timer);
      continue;
    }
    let queue = host::queue();
    if let Some(task) = queue.pop_ready() {
      task.run();
      continue;
    }
    if crate::event_loop::jobs::poll(scope) {
      continue;
    }
    if poll_signals(scope) {
      scope.perform_microtask_checkpoint();
      continue;
    }
    if poll_navigator(scope) {
      scope.perform_microtask_checkpoint();
      continue;
    }
    scope.perform_microtask_checkpoint();
    bail_if_exit()?;
    if global_string(scope, done_key).is_some() {
      return bail_if_exit();
    }
    if crate::worker::drain_inbound(scope) {
      if global_string(scope, done_key).is_some()
        || std::time::Instant::now() >= deadline
      {
        return bail_if_exit();
      }
      continue;
    }
    // A worker can `postMessage` and then become not alive in the gap after
    // the drain above. Deliver that message before the loop goes idle.
    if crate::worker::inbound_ready() {
      continue;
    }
    if expired {
      return bail_if_exit();
    }
    bail_if_exit()?;
    if !host::is_dedicated_worker() && drive_loop(scope) {
      continue;
    }
    if crate::event_loop::scheduler::run_next(scope) {
      continue;
    }
    if crate::event_loop::idle::poll_idle_period(scope) {
      continue;
    }
    let interest = loop_interest();
    let workers = crate::worker::keeps_alive(host::agent_id());
    if !crate::event_loop::timers::has_pending()
      && queue.is_idle()
      && !crate::event_loop::jobs::pending()
      && !signals_pending()
      && !crate::navigator::pending()
      && !interest.keep_alive
      && !workers
      && !crate::event_loop::idle::idle_has_pending()
      && !crate::event_loop::scheduler::has_pending()
    {
      // The worker pushes this inbox before it stores `alive = false`.
      // `keeps_alive` already observed that store, so the push is visible.
      // Returning here would drop the owner's `message` event.
      if crate::worker::inbound_ready() {
        continue;
      }
      if wasm_in_flight() == 0 || std::time::Instant::now() >= deadline {
        return bail_if_exit();
      }
      let remaining =
        deadline.saturating_duration_since(std::time::Instant::now());
      bail_if_exit()?;
      loop_wait(Some(remaining));
      continue;
    }
    let Some(wait) = crate::event_loop::earliest(
      crate::event_loop::earliest(
        queue.next_wait(),
        crate::event_loop::timers::next_wait(),
      ),
      crate::event_loop::earliest(
        interest.next_wait,
        crate::event_loop::idle::idle_next_wait(),
      ),
    ) else {
      let remaining =
        deadline.saturating_duration_since(std::time::Instant::now());
      if remaining.is_zero() {
        return bail_if_exit();
      }
      bail_if_exit()?;
      loop_wait(Some(remaining));
      continue;
    };
    let remaining =
      deadline.saturating_duration_since(std::time::Instant::now());
    if remaining.is_zero() {
      return bail_if_exit();
    }
    bail_if_exit()?;
    loop_wait(Some(wait.min(remaining)));
  }
}

pub(crate) fn pump(
  scope: &mut v8::PinScope<'_, '_>,
) -> Result<(), RuntimeError> {
  loop {
    if let Some(path) = crate::watch::poll() {
      return Err(RuntimeError::reload(path));
    }
    if !pump_once(scope) {
      bail_if_exit()?;
      if let Some(path) = crate::watch::poll() {
        return Err(RuntimeError::reload(path));
      }
      return Ok(());
    }
  }
}

/// One non-blocking turn for the REPL prompt.
///
/// Ready timers, host tasks, jobs, and window frames run. The returned delay
/// is how long the editor may block in the terminal before calling again.
/// The delay is at most the navigator sample interval, so a host language or
/// connectivity change still fires while the editor waits for a key. A host
/// job that has already finished returns zero, and the editor's wait is also
/// interrupted when that job finishes mid-poll.
pub(crate) fn poll_repl(
  scope: &mut v8::PinScope<'_, '_>,
) -> Option<std::time::Duration> {
  v8::scope!(let scope, scope);
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  scope.perform_microtask_checkpoint();
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  let _ = crate::worker::drain_inbound(scope);
  let _ = crate::event_loop::idle::poll_idle_timeout(scope);
  let _ = crate::event_loop::scheduler::run_before_timers(scope);
  if let Some(timer) = crate::event_loop::timers::poll_due() {
    crate::event_loop::timers::fire(scope, timer);
  }
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  if let Some(task) = host::queue().pop_ready() {
    task.run();
  }
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  let _ = crate::event_loop::jobs::poll(scope);
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  if poll_signals(scope) {
    return Some(std::time::Duration::ZERO);
  }
  if poll_navigator(scope) {
    return Some(std::time::Duration::ZERO);
  }
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  if !host::is_dedicated_worker() {
    let _ = drive_loop(scope);
  }
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  let _ = crate::event_loop::scheduler::run_next(scope);
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  let _ = crate::event_loop::idle::poll_idle_period(scope);
  scope.perform_microtask_checkpoint();
  if exiting() {
    return Some(std::time::Duration::ZERO);
  }
  repl_wait()
}

fn repl_wait() -> Option<std::time::Duration> {
  let queue = host::queue();
  // One playback quantum is one host job. The 16 ms cap is for a live loop
  // that has nothing ready yet, such as a listen the device has not fired.
  // Sleeping while a job is already queued lets the ring play out as silence.
  if queue.job_ready() || crate::event_loop::scheduler::has_pending() {
    return Some(std::time::Duration::ZERO);
  }
  let interest = if host::is_dedicated_worker() {
    LoopInterest {
      keep_alive: false,
      next_wait: None,
    }
  } else {
    loop_interest()
  };
  let hint = crate::event_loop::earliest(
    crate::event_loop::earliest(
      queue.next_wait(),
      crate::event_loop::timers::next_wait(),
    ),
    crate::event_loop::earliest(
      interest.next_wait,
      crate::event_loop::idle::idle_next_wait(),
    ),
  );
  let live = interest.keep_alive
    || !queue.is_idle()
    || crate::event_loop::jobs::pending()
    || signals_pending()
    || crate::navigator::pending()
    || crate::worker::keeps_alive(host::agent_id())
    || crate::event_loop::idle::idle_has_pending()
    || wasm_in_flight() > 0;
  let sample = crate::navigator::next_sample_wait();
  if live {
    Some(
      hint
        .unwrap_or(std::time::Duration::from_millis(16))
        .min(std::time::Duration::from_millis(16))
        .min(sample),
    )
  } else {
    Some(match hint {
      Some(hint) => hint.min(sample),
      None => sample,
    })
  }
}

/// A dedicated worker keeps running to receive messages after its script
/// returns. That wait is a reason for an unreferenced timer to run.
fn worker_loop_alive() -> bool {
  if !host::is_dedicated_worker() {
    return false;
  }
  let id = host::agent_id();
  crate::worker::agent_alive(id) && !crate::worker::worker_closing(id)
}

/// Referenced timers always run. An unreferenced timer runs only when
/// something besides that timer is keeping the realm alive.
///
/// A V8 platform task does not count. A larger heap posts one minor-GC or
/// incremental-marking task, and that task still runs because the loop turns
/// while the queue is not idle. It is not a script-visible reason to deliver
/// an already-due unreferenced timer.
fn due_timers_should_run(keep_alive: bool, workers: bool) -> bool {
  if crate::event_loop::timers::has_pending() || worker_loop_alive() {
    return true;
  }
  crate::event_loop::jobs::pending()
    || signals_pending()
    || crate::navigator::pending()
    || wasm_in_flight() > 0
    || keep_alive
    || workers
    || crate::event_loop::idle::idle_has_pending()
    || crate::event_loop::scheduler::has_pending()
    || crate::worker::inbound_ready()
}

pub(crate) fn pump_once(scope: &mut v8::PinScope<'_, '_>) -> bool {
  // Each turn has its own handle scope. Values made while it runs would
  // otherwise stay alive until the loop ends.
  v8::scope!(let scope, scope);
  if exiting() {
    return false;
  }
  if poll_signals(scope) {
    scope.perform_microtask_checkpoint();
    return true;
  }
  if poll_navigator(scope) {
    scope.perform_microtask_checkpoint();
    return true;
  }
  if crate::worker::drain_inbound(scope) {
    scope.perform_microtask_checkpoint();
    return true;
  }
  scope.perform_microtask_checkpoint();
  if exiting() {
    return false;
  }
  if crate::event_loop::idle::poll_idle_timeout(scope) {
    return true;
  }
  // `poll_due` is before the idle check. A delay of 0 is already due, so an
  // unreferenced timer would run and keep this turn alive. Run it only when a
  // referenced timer is pending or another script-visible resource is keeping
  // the realm alive. A queued V8 task is not one of those resources.
  let firing = if host::is_dedicated_worker() {
    LoopInterest {
      keep_alive: false,
      next_wait: None,
    }
  } else {
    loop_interest()
  };
  // A due window frame is not held back by scheduled tasks.
  if firing.next_wait != Some(std::time::Duration::ZERO)
    && crate::event_loop::scheduler::run_before_timers(scope)
  {
    return true;
  }
  if due_timers_should_run(
    firing.keep_alive,
    crate::worker::keeps_alive(host::agent_id()),
  ) && let Some(timer) = crate::event_loop::timers::poll_due()
  {
    crate::event_loop::timers::fire(scope, timer);
    return true;
  }
  // A playing AudioContext refills by queueing another job as soon as the
  // last one yields. That job is ready immediately, and taking it before a
  // due frame skips every frame until the buffer fills. A graph slower than
  // realtime never fills it, so the window stops painting and stops taking
  // input. Timers already ran above. Re-read the wait: the timer may have
  // returned on an earlier turn, and this turn is the frame's.
  if !host::is_dedicated_worker()
    && loop_interest().next_wait == Some(std::time::Duration::ZERO)
    && drive_loop(scope)
  {
    return true;
  }
  let queue = host::queue();
  if let Some(task) = queue.pop_ready() {
    task.run();
    return true;
  }
  if crate::event_loop::jobs::poll(scope) {
    return true;
  }
  scope.perform_microtask_checkpoint();
  if exiting() {
    return false;
  }
  if !host::is_dedicated_worker() && drive_loop(scope) {
    return true;
  }
  if crate::event_loop::scheduler::run_next(scope) {
    return true;
  }
  if crate::event_loop::idle::poll_idle_period(scope) {
    return true;
  }
  if exiting() {
    return false;
  }
  let interest = if host::is_dedicated_worker() {
    LoopInterest {
      keep_alive: false,
      next_wait: None,
    }
  } else {
    loop_interest()
  };
  let workers = crate::worker::keeps_alive(host::agent_id());
  if crate::event_loop::timers::has_pending()
    || !queue.is_idle()
    || crate::event_loop::jobs::pending()
    || signals_pending()
    || crate::navigator::pending()
    || wasm_in_flight() > 0
    || interest.keep_alive
    || workers
    || crate::event_loop::idle::idle_has_pending()
    || worker_loop_alive()
  {
    realm_wait(crate::event_loop::earliest(
      crate::event_loop::earliest(
        crate::event_loop::earliest(
          queue.next_wait(),
          crate::event_loop::timers::next_wait(),
        ),
        crate::event_loop::earliest(
          interest.next_wait,
          crate::event_loop::idle::idle_next_wait(),
        ),
      ),
      crate::watch::poll_wait(),
    ));
    return true;
  }
  // Same ordering as `pump_until`: a `postMessage` that landed before the
  // worker died is still in this inbox.
  crate::worker::inbound_ready()
}

fn poll_navigator(scope: &mut v8::PinScope) -> bool {
  crate::navigator::poll(scope)
}

#[cfg(feature = "signal")]
fn poll_signals(scope: &mut v8::PinScope) -> bool {
  crate::sys::signal::poll(scope)
}

#[cfg(not(feature = "signal"))]
fn poll_signals(_scope: &mut v8::PinScope) -> bool {
  false
}

#[cfg(feature = "signal")]
fn signals_pending() -> bool {
  crate::sys::signal::pending()
}

#[cfg(not(feature = "signal"))]
fn signals_pending() -> bool {
  false
}

fn realm_wait(timeout: Option<std::time::Duration>) {
  let timeout = cap_sample_wait(timeout);
  if host::is_dedicated_worker() {
    host::queue().wait(timeout);
  } else {
    // `loop_wait` caps again. The second cap is the same bound.
    loop_wait(timeout);
  }
}

/// A parked realm samples navigator state at least once a second.
fn cap_sample_wait(
  timeout: Option<std::time::Duration>,
) -> Option<std::time::Duration> {
  let sample = crate::navigator::next_sample_wait();
  Some(match timeout {
    Some(timeout) => timeout.min(sample),
    None => sample,
  })
}

fn report_unhandled() -> Result<(), RuntimeError> {
  let reasons =
    host::with(|state| state.unhandled.values().cloned().collect::<Vec<_>>());
  if reasons.is_empty() {
    return Ok(());
  }
  let message = format!("unhandled rejection: {}", reasons.join("\n"));
  let context =
    crate::telemetry::with_scope(crate::telemetry::read_context).flatten();
  crate::telemetry::emit_log(
    LogSeverity::Error,
    &message,
    context.as_ref(),
    &[],
    crate::telemetry::LogSource::Runtime,
  );
  Err(RuntimeError::message(message))
}

#[cfg(feature = "signal")]
struct SignalTestGuard;

#[cfg(feature = "signal")]
impl Drop for SignalTestGuard {
  fn drop(&mut self) {
    crate::sys::signal::set_test_process(false);
  }
}

pub(crate) fn with_runtime<T>(
  capture_log: bool,
  test_mode: bool,
  prepare: impl FnOnce(&mut v8::PinScope<'_, '_>),
  body: impl FnOnce(&mut v8::PinScope<'_, '_>) -> Result<T, RuntimeError>,
) -> Result<T, RuntimeError> {
  let _guard = RUNTIME.lock().expect("runtime lock");
  #[cfg(feature = "signal")]
  crate::sys::signal::set_test_process(test_mode);
  #[cfg(feature = "signal")]
  let _signal_test = SignalTestGuard;
  crate::sys::process::clear_exit();
  WASM_IN_FLIGHT.with(|count| count.set(0));
  init_v8();
  let queue = QUEUE.get().expect("task queue").clone();
  // The platform queue is process-wide. A previous isolate's housekeeping
  // tasks must not run on this one.
  queue.discard_v8_tasks();
  crate::worker::attach_main(Arc::clone(&queue));
  let mut state =
    host::HostState::empty(Arc::clone(&queue), RealmKind::Window, 0);
  state.capture_log = capture_log;
  host::enter(state);
  let mut isolate = v8::Isolate::new(isolate_params());
  crate::worker::set_isolate_handle(
    crate::worker::MAIN_AGENT,
    isolate.thread_safe_handle(),
  );
  configure_isolate(&mut isolate);
  let result = {
    v8::scope!(let scope, &mut isolate);
    let context = v8::Context::new(scope, Default::default());
    let scope = &mut v8::ContextScope::new(scope, context);
    let _lease = crate::telemetry::ScopeLease::enter(scope);
    install_realm(scope, test_mode);
    prepare(scope);
    let result = body(scope);
    crate::telemetry::flush_scope(scope);
    teardown_realm();
    result
  };
  // Drop leftover V8 tasks while this isolate is still alive.
  queue.discard_v8_tasks();
  crate::worker::detach_main();
  host::exit();
  result
}

fn configure_isolate(isolate: &mut v8::Isolate) {
  isolate.set_capture_stack_trace_for_uncaught_exceptions(true, 32);
  isolate.set_microtasks_policy(v8::MicrotasksPolicy::Explicit);
  isolate.set_promise_reject_callback(on_promise_reject);
  isolate.set_wasm_async_resolve_promise_callback(on_wasm_async_resolve);
  isolate.set_host_initialize_import_meta_object_callback(on_import_meta);
  isolate.set_host_import_module_dynamically_callback(on_dynamic_import);
  isolate.set_host_import_module_with_phase_dynamically_callback(
    on_dynamic_import_phase,
  );
}

fn isolate_params() -> v8::CreateParams {
  let platform = platform_handle();
  // Concurrent marking calls `trace` on a background thread. Host objects
  // borrow `RefCell`s there, which races the mutator and panics with
  // "RefCell already borrowed". Incremental marking stays on this thread.
  // Sweeping finalizers already run here.
  let heap_params = v8::cppgc::HeapCreateParams {
    marking_support: v8::cppgc::MarkingType::Incremental,
    ..v8::cppgc::HeapCreateParams::default()
  };
  let heap = v8::cppgc::Heap::create(platform, heap_params);
  v8::CreateParams::default().cpp_heap(heap)
}

fn platform_handle() -> v8::SharedRef<v8::Platform> {
  init_v8();
  PLATFORM.get().expect("platform").clone()
}

fn default_v8_flags() {
  static DEFAULTS: std::sync::Once = std::sync::Once::new();
  DEFAULTS.call_once(|| {
    // Source-phase `import source` for Wasm and JavaScript.
    // `import defer` is the deferred-evaluation syntax.
    // `transferToImmutable` makes the ArrayBuffer behind a bytes module.
    // V8 aborts the process when external memory grows by more than 32 GiB
    // in one step, so a large ArrayBuffer turns that check off.
    v8::V8::set_flags_from_string(
      "--js-source-phase-imports --js-defer-import-eval --js-immutable-arraybuffer --external-memory-max-reasonable-size=0",
    );
  });
}

/// Passes one command-line token to V8. False when V8 has no such flag.
///
/// Call it before the first realm: V8 freezes its flags when it initializes.
/// The token wins over this runtime's own V8 flags.
pub fn set_v8_flag(token: &str) -> bool {
  // V8 answers `--help` by printing its options and exiting. A token with a
  // NUL byte cannot reach it.
  if token.trim_start_matches('-') == "help" || token.contains('\0') {
    return false;
  }
  default_v8_flags();
  let args = vec!["yuzuko".to_string(), token.to_string()];
  v8::V8::set_flags_from_command_line(args).len() == 1
}

/// Prints the flags V8 accepts to standard output and exits the process.
pub fn print_v8_options() {
  default_v8_flags();
  v8::V8::set_flags_from_string("--help");
}

fn init_v8() {
  V8_INIT.call_once(|| {
    default_v8_flags();
    // rusty_v8 links the full ICU dataset into the binary, so ECMA-402
    // `Intl` resolves locales beyond English without a separate icudtl.dat.
    let queue = TaskQueue::new();
    let _ = QUEUE.set(Arc::clone(&queue));
    let platform =
      v8::new_custom_platform(0, false, false, HostPlatform { queue })
        .make_shared();
    v8::V8::initialize_platform(platform.clone());
    // cppgc must see the platform before V8::initialize, which installs the
    // process-wide page allocator cppgc also claims.
    v8::cppgc::initialize_process(platform.clone());
    v8::V8::initialize();
    let _ = PLATFORM.set(platform);
  });
}

fn install_realm(scope: &mut v8::PinScope<'_, '_>, test_mode: bool) {
  crate::navigator::install();
  install_console(scope);
  install_wasm_async(scope);
  crate::loader::module_source::install(scope);
  install_namespace_instance(scope);
  crate::event_loop::timers::install(scope);
  crate::globals::install(scope);
  install_yuzuko_namespace(scope);
  crate::extensions::install(scope);
  #[cfg(feature = "fs")]
  crate::fs::install(scope);
  #[cfg(feature = "udp")]
  crate::net::udp::install(scope);
  #[cfg(feature = "tcp")]
  crate::net::tcp::install(scope);
  #[cfg(feature = "signal")]
  crate::sys::signal::install(scope);
  #[cfg(feature = "child")]
  crate::sys::child::install(scope);
  #[cfg(feature = "ffi")]
  crate::sys::ffi::install(scope);
  // The window extension replaces `Yuzuko` with an EventTarget. Process
  // members are installed after that replacement. A worker keeps the
  // original object.
  install_process(scope);
  #[cfg(feature = "tcp")]
  crate::net::tcp::install_script(scope);
  bind_wasm_response(scope);
  if test_mode {
    install_test_api(scope);
  }
}

fn teardown_realm() {
  crate::navigator::clear();
  crate::errors::clear();
  #[cfg(feature = "fs")]
  crate::fs::clear();
  #[cfg(feature = "tcp")]
  crate::net::tls::clear();
  #[cfg(feature = "udp")]
  crate::net::udp::clear();
  #[cfg(feature = "tcp")]
  crate::net::tcp::clear();
  #[cfg(feature = "signal")]
  crate::sys::signal::clear();
  #[cfg(feature = "child")]
  crate::sys::child::clear();
  #[cfg(feature = "ffi")]
  crate::sys::ffi::clear();
  crate::event_loop::jobs::clear();
  crate::event_loop::scheduler::clear();
  crate::extensions::cleanup();
}

fn install_wasm_async(scope: &mut v8::PinScope<'_, '_>) {
  let global = crate::js::global(scope);
  let enter = crate::op::function(scope, wasm_enter);
  let leave = crate::op::function(scope, wasm_leave);
  let enter_key = v8::String::new(scope, "__yuzukoWasmEnter").unwrap();
  let leave_key = v8::String::new(scope, "__yuzukoWasmLeave").unwrap();
  global.set(scope, enter_key.into(), enter.into());
  global.set(scope, leave_key.into(), leave.into());
  // Intrinsics are closed over while the realm is still pristine. Later
  // assignments to Promise, Function.prototype, or Response.prototype must
  // not change compile, instantiate, or the streaming entry points.
  let source = v8::String::new(scope, WASM_ASYNC).unwrap();
  let script = v8::Script::compile(scope, source, None).expect("wasm async");
  if script.run(scope).is_none() {
    // Termination during worker startup must not abort the thread.
    if !host::is_dedicated_worker() {
      panic!("wasm async");
    }
  }
}

fn bind_wasm_response(scope: &mut v8::PinScope<'_, '_>) {
  let global = crate::js::global(scope);
  let key = v8::String::new(scope, "__yuzukoBindWasmResponse").unwrap();
  let Some(value) = global.get(scope, key.into()) else {
    return;
  };
  let Ok(function) = v8::Local::<v8::Function>::try_from(value) else {
    let _ = global.delete(scope, key.into());
    return;
  };
  // Response is installed by an extension, after the wrappers above.
  let _ = function.call(scope, global.into(), &[]);
  let _ = global.delete(scope, key.into());
}

const WASM_ASYNC: &str = r#"
  const reflectApply = Reflect.apply;
  const promiseThen = Promise.prototype.then;
  const promiseResolve = Promise.resolve;
  const PromiseCtor = Promise;
  const TypeErrorCtor = TypeError;
  const StringCtor = String;
  const trim = String.prototype.trim;
  const toLowerCase = String.prototype.toLowerCase;
  const defineProperty = Object.defineProperty;
  const wasmEnter = globalThis.__yuzukoWasmEnter;
  const wasmLeave = globalThis.__yuzukoWasmLeave;
  delete globalThis.__yuzukoWasmEnter;
  delete globalThis.__yuzukoWasmLeave;

  let responseArrayBuffer = null;
  let responseOk = null;
  let responseHeaders = null;
  let headersGet = null;

  function settle(promise) {
    return reflectApply(promiseThen, promise, [function(value) {
      wasmLeave();
      return value;
    }, function(error) {
      wasmLeave();
      throw error;
    }]);
  }

  function tracked(original, name) {
    function wrapped() {
      wasmEnter();
      try {
        const promise = reflectApply(original, this, arguments);
        return settle(promise);
      } catch (error) {
        wasmLeave();
        throw error;
      }
    }
    defineProperty(wrapped, "name", { value: name });
    defineProperty(wrapped, "length", { value: original.length });
    return wrapped;
  }

  function wasmResponseBytes(response) {
    if (
      response == null ||
      responseArrayBuffer == null ||
      responseOk == null ||
      responseHeaders == null ||
      headersGet == null
    ) {
      throw new TypeErrorCtor("WebAssembly streaming requires a Response");
    }
    if (reflectApply(responseOk, response, []) === false) {
      throw new TypeErrorCtor("The response is not ok");
    }
    const headers = reflectApply(responseHeaders, response, []);
    const mime = headers == null
      ? null
      : reflectApply(headersGet, headers, ["content-type"]);
    const mimeText = mime == null ? "" : StringCtor(mime);
    const normalized = reflectApply(
      toLowerCase,
      reflectApply(trim, mimeText, []),
      [],
    );
    if (normalized !== "application/wasm") {
      throw new TypeErrorCtor("The content type is not application/wasm");
    }
    return reflectApply(responseArrayBuffer, response, []);
  }

  const originalCompile = WebAssembly.compile;
  const originalInstantiate = WebAssembly.instantiate;
  WebAssembly.compileStreaming = function compileStreaming(source) {
    wasmEnter();
    try {
      const promise = reflectApply(promiseThen, reflectApply(
        promiseThen,
        reflectApply(promiseResolve, PromiseCtor, [source]),
        [wasmResponseBytes],
      ), [originalCompile]);
      return settle(promise);
    } catch (error) {
      wasmLeave();
      throw error;
    }
  };
  WebAssembly.instantiateStreaming = function instantiateStreaming(source) {
    const importObject = arguments[1];
    wasmEnter();
    try {
      const promise = reflectApply(promiseThen, reflectApply(
        promiseThen,
        reflectApply(promiseResolve, PromiseCtor, [source]),
        [wasmResponseBytes],
      ), [function(bytes) {
        return originalInstantiate(bytes, importObject);
      }]);
      return settle(promise);
    } catch (error) {
      wasmLeave();
      throw error;
    }
  };
  WebAssembly.compile = tracked(originalCompile, "compile");
  WebAssembly.instantiate = tracked(originalInstantiate, "instantiate");

  globalThis.__yuzukoBindWasmResponse = function() {
    delete globalThis.__yuzukoBindWasmResponse;
    if (typeof Response !== "function" || typeof Headers !== "function") {
      return;
    }
    const proto = Response.prototype;
    const describe = Object.getOwnPropertyDescriptor;
    responseArrayBuffer = proto.arrayBuffer;
    const ok = describe(proto, "ok");
    const headers = describe(proto, "headers");
    responseOk = ok && ok.get;
    responseHeaders = headers && headers.get;
    headersGet = Headers.prototype.get;
  };
"#;

fn install_namespace_instance(scope: &mut v8::PinScope<'_, '_>) {
  let global = crate::js::global(scope);
  let key = v8::String::new(scope, "WebAssembly").unwrap();
  let Some(value) = global.get(scope, key.into()) else {
    return;
  };
  let Ok(webassembly) = v8::Local::<v8::Object>::try_from(value) else {
    return;
  };
  let function = crate::op::function(scope, namespace_instance);
  let name = v8::String::new(scope, "namespaceInstance").unwrap();
  function.set_name(name);
  webassembly.set(scope, name.into(), function.into());
}

fn namespace_instance(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let value = args.get(0);
  if let Some(found) = wasm_namespace_instance(scope, value) {
    ret.set(found);
    return;
  }
  // A deferred Wasm module evaluates after the import that first linked it.
  // Index namespaces that have stored an instance since the last pass.
  modules::record_wasm_namespaces(scope);
  if let Some(found) = wasm_namespace_instance(scope, value) {
    ret.set(found);
    return;
  }
  crate::js::throw_type(
    scope,
    "WebAssembly.namespaceInstance requires a WebAssembly module namespace",
  );
}

fn wasm_namespace_instance<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: v8::Local<'_, v8::Value>,
) -> Option<v8::Local<'s, v8::Value>> {
  if !value.is_object() {
    return None;
  }
  let map = host::wasm_instances(scope);
  let found = map.get(scope, value)?;
  if found.is_null_or_undefined() {
    None
  } else {
    Some(found)
  }
}

/// The `Yuzuko` object exists on the main realm and in a dedicated worker
/// even when no Cargo feature is enabled. Feature crates attach members
/// afterwards. An AudioWorklet processor context is created separately and
/// does not receive this object.
///
/// Process members are not installed here. On the main realm the window
/// extension replaces this object with an `EventTarget`, so
/// [`install_process`] runs after extensions.
fn install_yuzuko_namespace(scope: &mut v8::PinScope<'_, '_>) {
  let _yuzuko = crate::js::namespace(scope, "Yuzuko");
}

fn install_process(scope: &mut v8::PinScope<'_, '_>) {
  let yuzuko = crate::js::namespace(scope, "Yuzuko");
  crate::sys::process::install(scope, yuzuko);
  install_build(scope, yuzuko);
  crate::permissions::install(scope, yuzuko);
  // Creates `Yuzuko.errors`. The captured constructors stay across an HMR
  // module reload. `teardown_realm` drops them.
  crate::errors::install(scope);
  #[cfg(any(feature = "tcp", feature = "udp"))]
  crate::net::dns::install(scope);
  #[cfg(feature = "tcp")]
  crate::net::tls::install(scope);
}

/// Records whether later realms report `Yuzuko.build.standalone` as true.
///
/// The CLI sets this when the executable is a packaged application. The
/// bundle layout stays in that crate.
pub fn set_build_standalone(standalone: bool) {
  BUILD_STANDALONE.store(standalone, Ordering::SeqCst);
}

/// `Yuzuko.build`. The fields come from the Rust target triple of this binary.
fn install_build(scope: &mut v8::PinScope, yuzuko: v8::Local<v8::Object>) {
  let build = v8::Object::new(scope);
  let (arch, vendor, os, env) = target_parts();
  set_build_string(scope, build, "target", TARGET);
  set_build_string(scope, build, "arch", arch);
  set_build_string(scope, build, "os", os);
  set_build_string(scope, build, "vendor", vendor);
  let env_key = v8::String::new(scope, "env").expect("env");
  let env_value = match env {
    Some(env) => v8::String::new(scope, env).expect("env").into(),
    None => v8::undefined(scope).into(),
  };
  let _ = build.set(scope, env_key.into(), env_value);
  let standalone_key =
    v8::String::new(scope, "standalone").expect("standalone");
  let _ = build.set(
    scope,
    standalone_key.into(),
    v8::Boolean::new(scope, BUILD_STANDALONE.load(Ordering::SeqCst)).into(),
  );
  let _ = build.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  let key = v8::String::new(scope, "build").expect("build");
  let _ = yuzuko.set(scope, key.into(), build.into());
}

const TARGET: &str = env!("YUZUKO_TARGET");

/// `arch`, `vendor`, `os`, and the optional environment of [`TARGET`].
fn target_parts() -> (
  &'static str,
  &'static str,
  &'static str,
  Option<&'static str>,
) {
  let mut parts = TARGET.splitn(4, '-');
  let arch = parts.next().unwrap_or("unknown");
  let vendor = parts.next().unwrap_or("unknown");
  let os = parts.next().unwrap_or("unknown");
  let env = parts.next().filter(|env| !env.is_empty());
  (arch, vendor, os, env)
}

fn set_build_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: &str,
) {
  let key = v8::String::new(scope, name).expect(name);
  let text = v8::String::new(scope, value).expect(name);
  let _ = object.set(scope, key.into(), text.into());
}

fn install_console(scope: &mut v8::PinScope<'_, '_>) {
  CONSOLE.with(|slot| {
    let mut state = slot.borrow_mut();
    state.times.clear();
    state.counts.clear();
    state.depth = 0;
  });
  // A Web IDL namespace object has an empty intermediate prototype.
  let prototype = v8::Object::new(scope);
  let console = v8::Object::new(scope);
  let _ = console.set_prototype(scope, prototype.into());
  crate::js::set_function(scope, console, "log", console_log);
  crate::js::set_function(scope, console, "info", console_log);
  crate::js::set_function(scope, console, "debug", console_debug);
  crate::js::set_function(scope, console, "warn", console_warn);
  crate::js::set_function(scope, console, "error", console_error);
  crate::js::set_function(scope, console, "trace", console_trace);
  crate::js::set_function(scope, console, "assert", console_assert);
  crate::js::set_function(scope, console, "time", console_time);
  crate::js::set_function(scope, console, "timeLog", console_time_log);
  crate::js::set_function(scope, console, "timeEnd", console_time_end);
  crate::js::set_function(scope, console, "timeStamp", console_time_stamp);
  crate::js::set_function(scope, console, "count", console_count);
  crate::js::set_function(scope, console, "countReset", console_count_reset);
  crate::js::set_function(scope, console, "group", console_group);
  crate::js::set_function(scope, console, "groupCollapsed", console_group);
  crate::js::set_function(scope, console, "groupEnd", console_group_end);
  crate::js::set_function(scope, console, "dir", console_log);
  crate::js::set_function(scope, console, "dirxml", console_log);
  crate::js::set_function(scope, console, "table", console_log);
  crate::js::set_function(scope, console, "clear", console_clear);
  let tag = v8::String::new(scope, "console").unwrap();
  let symbol = v8::Symbol::get_to_string_tag(scope);
  let _ = console.define_own_property(
    scope,
    symbol.into(),
    tag.into(),
    v8::PropertyAttribute::READ_ONLY | v8::PropertyAttribute::DONT_ENUM,
  );
  let global = crate::js::global(scope);
  let key = v8::String::new(scope, "console").unwrap();
  let _ = global.define_own_property(
    scope,
    key.into(),
    console.into(),
    v8::PropertyAttribute::DONT_ENUM,
  );
}

fn console_clear(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  // There is no console surface. The call still succeeds.
}

fn console_log(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let _ = console_emit(scope, &args, 0, false, LogSeverity::Info);
}

fn console_debug(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let _ = console_emit(scope, &args, 0, false, LogSeverity::Debug);
}

fn console_warn(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let _ = console_emit(scope, &args, 0, true, LogSeverity::Warn);
}

fn console_error(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let _ = console_emit(scope, &args, 0, true, LogSeverity::Error);
}

fn console_trace(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Ok(detail) = console_format(scope, &args, 0) else {
    return;
  };
  let mut line = if detail.is_empty() {
    "Trace".to_string()
  } else {
    format!("Trace: {detail}")
  };
  if let Some(trace) = v8::StackTrace::current_stack_trace(scope, 16) {
    for index in 0..trace.get_frame_count() {
      let Some(frame) = trace.get_frame(scope, index) else {
        continue;
      };
      let name = frame
        .get_function_name(scope)
        .map(|text| text.to_rust_string_lossy(scope))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "<anonymous>".to_string());
      let script = frame
        .get_script_name(scope)
        .map(|text| text.to_rust_string_lossy(scope))
        .unwrap_or_else(|| "<anonymous>".to_string());
      line.push_str(&format!(
        "\n    at {name} ({script}:{}:{})",
        frame.get_line_number(),
        frame.get_column()
      ));
    }
  }
  emit(scope, &line, true, LogSeverity::Error);
}

fn console_assert(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  if args.length() > 0 && args.get(0).boolean_value(scope) {
    return;
  }
  let detail = if args.length() <= 1 {
    String::new()
  } else {
    let Ok(detail) = console_format(scope, &args, 1) else {
      return;
    };
    detail
  };
  let line = if detail.is_empty() {
    "Assertion failed".to_string()
  } else {
    format!("Assertion failed: {detail}")
  };
  emit(scope, &line, true, LogSeverity::Error);
}

fn console_label(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, ()> {
  if args.length() == 0 || args.get(0).is_undefined() {
    return Ok("default".to_string());
  }
  stringify_thrown(scope, args.get(0))
}

/// `ToString`, rethrowing a user `toString` exception.
fn stringify_thrown(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, ()> {
  let converted = {
    v8::tc_scope!(let tc, scope);
    match value.to_string(tc) {
      Some(text) => Ok(text.to_rust_string_lossy(tc)),
      None => Err(tc.exception().map(|thrown| v8::Global::new(tc, thrown))),
    }
  };
  match converted {
    Ok(text) => Ok(text),
    Err(Some(thrown)) => {
      let thrown = v8::Local::new(scope, &thrown);
      scope.throw_exception(thrown);
      Err(())
    }
    Err(None) => Err(()),
  }
}

fn console_time_stamp(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let now = crate::performance_now_ms();
  if args.length() == 0 || args.get(0).is_undefined() {
    emit(
      scope,
      &format!("timeStamp @ {now:.3} ms"),
      false,
      LogSeverity::Info,
    );
    return;
  }
  let Ok(label) = stringify_thrown(scope, args.get(0)) else {
    return;
  };
  emit(
    scope,
    &format!("timeStamp: {label} @ {now:.3} ms"),
    false,
    LogSeverity::Info,
  );
}

fn console_time(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Ok(label) = console_label(scope, &args) else {
    return;
  };
  let duplicate = CONSOLE.with(|slot| {
    let mut state = slot.borrow_mut();
    if state.times.contains_key(&label) {
      return true;
    }
    state
      .times
      .insert(label.clone(), crate::performance_now_ms());
    false
  });
  if duplicate {
    emit(
      scope,
      &format!("Timer '{label}' already exists"),
      true,
      LogSeverity::Warn,
    );
  }
}

fn console_time_log(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Ok(label) = console_label(scope, &args) else {
    return;
  };
  let started = CONSOLE.with(|slot| slot.borrow().times.get(&label).copied());
  let Some(started) = started else {
    emit(
      scope,
      &format!("Timer '{label}' does not exist"),
      true,
      LogSeverity::Warn,
    );
    return;
  };
  let elapsed = crate::performance_now_ms() - started;
  let mut line = format!("{label}: {elapsed:.3} ms");
  if args.length() > 1 {
    let Ok(extra) = console_format(scope, &args, 1) else {
      return;
    };
    line.push(' ');
    line.push_str(&extra);
  }
  emit(scope, &line, false, LogSeverity::Info);
}

fn console_time_end(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Ok(label) = console_label(scope, &args) else {
    return;
  };
  let started = CONSOLE.with(|slot| slot.borrow_mut().times.remove(&label));
  let Some(started) = started else {
    emit(
      scope,
      &format!("Timer '{label}' does not exist"),
      true,
      LogSeverity::Warn,
    );
    return;
  };
  let elapsed = crate::performance_now_ms() - started;
  emit(
    scope,
    &format!("{label}: {elapsed:.3} ms"),
    false,
    LogSeverity::Info,
  );
}

fn console_count(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Ok(label) = console_label(scope, &args) else {
    return;
  };
  let count = CONSOLE.with(|slot| {
    let mut state = slot.borrow_mut();
    let count = state.counts.entry(label.clone()).or_insert(0);
    *count += 1;
    *count
  });
  emit(
    scope,
    &format!("{label}: {count}"),
    false,
    LogSeverity::Info,
  );
}

fn console_count_reset(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let Ok(label) = console_label(scope, &args) else {
    return;
  };
  let missing = CONSOLE.with(|slot| {
    let mut state = slot.borrow_mut();
    match state.counts.get_mut(&label) {
      Some(count) => {
        *count = 0;
        false
      }
      None => true,
    }
  });
  if missing {
    emit(
      scope,
      &format!("Count for '{label}' does not exist"),
      true,
      LogSeverity::Warn,
    );
  }
}

fn console_group(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  let label = if args.length() == 0 {
    "console.group".to_string()
  } else {
    let Ok(label) = console_format(scope, &args, 0) else {
      return;
    };
    label
  };
  emit(scope, &label, false, LogSeverity::Info);
  CONSOLE.with(|slot| {
    let mut state = slot.borrow_mut();
    state.depth = state.depth.saturating_add(1);
  });
}

fn console_group_end(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  CONSOLE.with(|slot| {
    let mut state = slot.borrow_mut();
    state.depth = state.depth.saturating_sub(1);
  });
}

fn emit(
  scope: &mut v8::PinScope,
  line: &str,
  stderr: bool,
  severity: LogSeverity,
) {
  emit_with(scope, line, stderr, severity, &[]);
}

fn emit_with(
  scope: &mut v8::PinScope,
  line: &str,
  stderr: bool,
  severity: LogSeverity,
  fields: &[crate::telemetry::LogField],
) {
  let depth = CONSOLE.with(|slot| slot.borrow().depth);
  let line = if depth == 0 {
    line.to_string()
  } else {
    let prefix = "  ".repeat(depth as usize);
    line
      .lines()
      .map(|part| format!("{prefix}{part}"))
      .collect::<Vec<_>>()
      .join("\n")
  };
  let context = crate::telemetry::read_context(scope);
  crate::telemetry::emit_log(
    severity,
    &line,
    context.as_ref(),
    fields,
    crate::telemetry::LogSource::Console,
  );
  if crate::telemetry::suppress_stdio() {
    return;
  }
  let capture = host::with(|state| state.capture_log);
  if capture && !stderr {
    host::with_mut(|state| state.logs.push(line.to_string()));
    return;
  }
  if EDITOR_LINE.with(|flag| flag.get())
    && !EDITOR_BROKE.with(|flag| flag.get())
  {
    print_line(false, "");
    EDITOR_BROKE.with(|flag| flag.set(true));
  }
  print_line(stderr, &line);
}

/// Prints one line. A line the stream does not accept is dropped: `println!`
/// panics there, and a program loses its reader in `yuzuko run main.ts | head`.
pub(crate) fn print_line(stderr: bool, line: &str) {
  let _ = if stderr {
    writeln!(std::io::stderr().lock(), "{line}")
  } else {
    writeln!(std::io::stdout().lock(), "{line}")
  };
}

fn console_emit(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  start: i32,
  stderr: bool,
  severity: LogSeverity,
) -> Result<(), ()> {
  let fields = if start == 0 && args.length() == 1 {
    crate::telemetry::exception_fields(scope, args.get(0)).ok_or(())?
  } else {
    Vec::new()
  };
  let line = console_format(scope, args, start)?;
  emit_with(scope, &line, stderr, severity, &fields);
  Ok(())
}

fn console_format(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  start: i32,
) -> Result<String, ()> {
  let formatted = crate::inspect::format_callback_args(scope, args, start);
  // A hook that the formatter ran may have ended the script.
  if crate::op::keep_terminating(scope) {
    return Err(());
  }
  match formatted {
    Ok(line) => Ok(line),
    Err(thrown) => {
      crate::inspect::rethrow(scope, thrown);
      Err(())
    }
  }
}

fn install_test_api(scope: &mut v8::PinScope<'_, '_>) {
  let yuzuko = crate::js::namespace(scope, "Yuzuko");
  let test = crate::op::function(scope, register_test);
  let ignore = crate::op::function(scope, register_ignored_test);
  let only = crate::op::function(scope, register_only_test);
  let ignore_name = v8::String::new(scope, "ignore").unwrap();
  let only_name = v8::String::new(scope, "only").unwrap();
  test.set(scope, ignore_name.into(), ignore.into());
  test.set(scope, only_name.into(), only.into());
  let test_name = v8::String::new(scope, "test").unwrap();
  yuzuko.set(scope, test_name.into(), test.into());
}

fn register_test(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  register(scope, &args, false, false);
}

fn register_ignored_test(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  register(scope, &args, true, false);
}

fn register_only_test(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _return: v8::ReturnValue,
) {
  register(scope, &args, false, true);
}

fn register(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  ignore: bool,
  only: bool,
) {
  if host::with(|state| state.in_test) {
    let message =
      v8::String::new(scope, "nested Yuzuko.test is not supported").unwrap();
    let error = v8::Exception::type_error(scope, message);
    scope.throw_exception(error);
    return;
  }
  let parsed = parse_registration(scope, args, ignore, only);
  match parsed {
    Ok(test) => host::with_mut(|state| {
      state.tests.push(test);
    }),
    Err(message) => {
      let text = v8::String::new(scope, &message).unwrap();
      let error = v8::Exception::type_error(scope, text);
      scope.throw_exception(error);
    }
  }
}

fn parse_registration(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  ignore: bool,
  only: bool,
) -> Result<RegisteredTest, String> {
  if args.length() == 1 {
    let value = args.get(0);
    if let Ok(function) = v8::Local::<v8::Function>::try_from(value) {
      let name = function_name(scope, function)?;
      return Ok(registered_test(scope, name, function, ignore, only));
    }
    if let Ok(object) = v8::Local::<v8::Object>::try_from(value) {
      return registration_from_object(scope, object, ignore, only);
    }
  }
  if args.length() == 2
    && let Ok(options) = v8::Local::<v8::Object>::try_from(args.get(0))
  {
    let function = v8::Local::<v8::Function>::try_from(args.get(1))
      .map_err(|_| "Yuzuko.test expected a function".to_string())?;
    let name = match option(scope, options, "name") {
      Some(name) => name.to_rust_string_lossy(scope),
      None => function_name(scope, function)?,
    };
    let mut test = registered_test(scope, name, function, ignore, only);
    read_options(scope, options, &mut test)?;
    return Ok(test);
  }
  if args.length() == 2 {
    let name = args.get(0).to_rust_string_lossy(scope);
    let function = v8::Local::<v8::Function>::try_from(args.get(1))
      .map_err(|_| "Yuzuko.test expected a function".to_string())?;
    return Ok(registered_test(scope, name, function, ignore, only));
  }
  if args.length() == 3 {
    let name = args.get(0).to_rust_string_lossy(scope);
    let options = v8::Local::<v8::Object>::try_from(args.get(1))
      .map_err(|_| "Yuzuko.test expected options".to_string())?;
    let function = v8::Local::<v8::Function>::try_from(args.get(2))
      .map_err(|_| "Yuzuko.test expected a function".to_string())?;
    let mut test = registered_test(scope, name, function, ignore, only);
    read_options(scope, options, &mut test)?;
    return Ok(test);
  }
  Err(
    "Yuzuko.test expected a name and function, or an options object"
      .to_string(),
  )
}

fn registration_from_object(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  ignore: bool,
  only: bool,
) -> Result<RegisteredTest, String> {
  let name_key = v8::String::new(scope, "name").unwrap();
  let fn_key = v8::String::new(scope, "fn").unwrap();
  let name = object
    .get(scope, name_key.into())
    .ok_or("Yuzuko.test options need a name")?
    .to_rust_string_lossy(scope);
  let function = object
    .get(scope, fn_key.into())
    .ok_or("Yuzuko.test options need a fn")?;
  let function = v8::Local::<v8::Function>::try_from(function)
    .map_err(|_| "Yuzuko.test fn must be a function".to_string())?;
  let mut test = registered_test(scope, name, function, ignore, only);
  read_options(scope, object, &mut test)?;
  Ok(test)
}

fn option<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<v8::Local<'s, v8::Value>> {
  let key = v8::String::new(scope, name)?;
  object
    .get(scope, key.into())
    .filter(|value| !value.is_undefined())
}

fn read_options(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  test: &mut RegisteredTest,
) -> Result<(), String> {
  test.ignore |=
    option(scope, object, "ignore").is_some_and(|value| value.is_true());
  test.only |=
    option(scope, object, "only").is_some_and(|value| value.is_true());
  if let Some(value) = option(scope, object, "timeout") {
    let number = v8::Local::<v8::Number>::try_from(value)
      .map_err(|_| TIMEOUT_TYPE.to_string())?
      .value();
    if number.fract() != 0.0 || !(1.0..=2_147_483_647.0).contains(&number) {
      return Err(TIMEOUT_TYPE.to_string());
    }
    test.timeout = Some(Duration::from_millis(number as u64));
  }
  for (name, slot) in
    [("retry", &mut test.retry), ("repeats", &mut test.repeats)]
  {
    if let Some(value) = option(scope, object, name) {
      let number = v8::Local::<v8::Number>::try_from(value)
        .map(|number| number.value())
        .ok()
        .filter(|number| {
          number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(number)
        })
        .ok_or_else(|| {
          format!("Yuzuko.test {name} must be a non-negative integer")
        })?;
      *slot = number as u32;
    }
  }
  if let Some(value) = option(scope, object, "sanitizeOps") {
    test.sanitize_ops = value.boolean_value(scope);
  }
  if let Some(value) = option(scope, object, "sanitizeExit") {
    test.sanitize_exit = value.boolean_value(scope);
  }
  if option(scope, object, "sanitizeResources")
    .is_some_and(|value| value.boolean_value(scope))
  {
    return Err("Yuzuko.test does not support sanitizeResources".to_string());
  }
  if let Some(value) = option(scope, object, "permissions") {
    test.permissions = read_permissions(scope, value)?;
  }
  Ok(())
}

const TIMEOUT_TYPE: &str =
  "Yuzuko.test timeout must be an integer from 1 through 2147483647";

/// `"inherit"`, `"none"`, or an object. A kind the object leaves out is not
/// granted.
fn read_permissions(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<[Wanted; 6]>, String> {
  const MESSAGE: &str = "Yuzuko.test permissions must be \"inherit\", \"none\", or an object of booleans and string arrays";
  if value.is_string() {
    return match value.to_rust_string_lossy(scope).as_str() {
      "inherit" => Ok(None),
      "none" => Ok(Some(std::array::from_fn(|_| Wanted::Nothing))),
      _ => Err(MESSAGE.to_string()),
    };
  }
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| MESSAGE.to_string())?;
  let mut wanted = std::array::from_fn(|_| Wanted::Nothing);
  for (slot, name) in wanted.iter_mut().zip(KIND_NAMES) {
    let Some(value) = option(scope, object, name) else {
      continue;
    };
    *slot = if value.is_true() {
      Wanted::All
    } else if value.is_false() {
      Wanted::Nothing
    } else if value.is_string()
      && value.to_rust_string_lossy(scope) == "inherit"
    {
      Wanted::Inherit
    } else if let Ok(list) = v8::Local::<v8::Array>::try_from(value) {
      let mut values = Vec::new();
      for index in 0..list.length() {
        let item = list
          .get_index(scope, index)
          .filter(|item| item.is_string())
          .ok_or_else(|| MESSAGE.to_string())?;
        values.push(item.to_rust_string_lossy(scope));
      }
      Wanted::Only(values)
    } else {
      return Err(MESSAGE.to_string());
    };
  }
  Ok(Some(wanted))
}

fn function_name(
  scope: &mut v8::PinScope,
  function: v8::Local<v8::Function>,
) -> Result<String, String> {
  let name = function.get_name(scope).to_rust_string_lossy(scope);
  if name.is_empty() {
    Err(
      "a test function passed without a name must be a named function"
        .to_string(),
    )
  } else {
    Ok(name)
  }
}

fn registered_test(
  scope: &mut v8::PinScope,
  name: String,
  function: v8::Local<v8::Function>,
  ignore: bool,
  only: bool,
) -> RegisteredTest {
  RegisteredTest {
    name,
    function: v8::Global::new(scope, function),
    ignore,
    only,
    timeout: None,
    permissions: None,
    retry: 0,
    repeats: 0,
    sanitize_ops: true,
    sanitize_exit: true,
  }
}

/// Makes `TestContext`, and `t.step` as `Deno.test` has it. The script runs
/// before the test module, so a test cannot replace what it uses.
const TEST_CONTEXT: &str = r#"(function (report) {
  "use strict";
  const reflectApply = Reflect.apply;
  const objectCreate = Object.create;
  const ErrorCtor = Error;
  const TypeErrorCtor = TypeError;
  const AFTER_PARENT = "Cannot run test step after parent scope has finished execution. Ensure any `.step(...)` calls are executed before their parent scope completes execution.";
  const INCOMPLETE = "Didn't complete before parent. Await step with `await t.step(...)`.";

  function create(name, origin, parent) {
    const steps = objectCreate(null);
    let count = 0;
    const scope = objectCreate(null);
    scope.finished = false;
    scope.failed = false;

    async function run(record, fn) {
      const child = create(record.name, origin, scope.context);
      try {
        await reflectApply(fn, undefined, [child.context]);
        child.finish();
      } catch (error) {
        child.finish();
        child.failed = true;
        report(record.name, error);
      }
      record.done = true;
      if (child.failed) scope.failed = true;
      return !child.failed;
    }

    scope.context = {
      name,
      parent,
      origin,
      step(first, second) {
        if (scope.finished) {
          throw new ErrorCtor(AFTER_PARENT);
        }
        let stepName = first;
        let fn = second;
        let ignore = false;
        if (typeof first === "function") {
          stepName = first.name;
          fn = first;
        } else if (typeof first === "object" && first !== null) {
          stepName = first.name;
          fn = first.fn;
          ignore = first.ignore === true;
        }
        if (typeof stepName !== "string" || stepName === "" || typeof fn !== "function") {
          throw new TypeErrorCtor("t.step expected a name and function");
        }
        if (ignore) {
          return (async () => false)();
        }
        const record = objectCreate(null);
        record.name = stepName;
        record.done = false;
        steps[count++] = record;
        return run(record, fn);
      },
    };
    scope.finish = function finish() {
      scope.finished = true;
      for (let index = 0; index < count; index++) {
        if (!steps[index].done) {
          scope.failed = true;
          report(steps[index].name, INCOMPLETE);
        }
      }
    };
    return scope;
  }

  return function root(name, origin) {
    const scope = create(name, origin, undefined);
    return [scope.context, scope.finish];
  };
})"#;

/// Returns the function that makes one test's `[context, finish]`.
fn test_contexts(
  scope: &mut v8::PinScope,
) -> Result<v8::Global<v8::Function>, RuntimeError> {
  let failed = || RuntimeError::message("the test context failed".to_string());
  let source = v8::String::new(scope, TEST_CONTEXT).ok_or_else(failed)?;
  let factory = v8::Script::compile(scope, source, None)
    .and_then(|script| script.run(scope))
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
    .ok_or_else(failed)?;
  let report = crate::op::function(scope, report_step);
  let receiver = v8::undefined(scope);
  factory
    .call(scope, receiver.into(), &[report.into()])
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
    .map(|root| v8::Global::new(scope, root))
    .ok_or_else(failed)
}

fn report_step(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _return: v8::ReturnValue,
) {
  let name = args.get(0).to_rust_string_lossy(scope);
  let error = args.get(1);
  let detail = modules::exception_stack(scope, error)
    .unwrap_or_else(|| crate::js::rust_string(scope, error));
  host::note_test_error(format!("step {name} failed: {detail}"));
}

unsafe extern "C" fn on_wasm_async_resolve(
  _isolate: v8::UnsafeRawIsolatePtr,
  context: v8::Local<v8::Context>,
  resolver: v8::Local<v8::PromiseResolver>,
  result: v8::Local<v8::Value>,
  success: v8::WasmAsyncSuccess,
) {
  v8::callback_scope!(unsafe scope, context);
  let settled = if success == v8::WasmAsyncSuccess::Success {
    resolver.resolve(scope, result)
  } else {
    resolver.reject(scope, result)
  };
  let _ = settled;
}

unsafe extern "C" fn on_promise_reject(message: v8::PromiseRejectMessage) {
  v8::callback_scope!(unsafe scope, &message);
  let event = message.get_event();
  let promise = message.get_promise();
  let hash = promise.get_identity_hash().get();
  let reason_value = message.get_value();
  match event {
    v8::PromiseRejectEvent::PromiseRejectWithNoHandler => {
      let promise = v8::Global::new(scope, promise);
      let reason = reason_value.map(|value| v8::Global::new(scope, value));
      host::with_mut(|state| {
        state
          .deferred_rejections
          .insert(hash, host::DeferredRejection { promise, reason });
      });
      // HTML queues the notification as a task so a handler attached in the
      // same turn still prevents `unhandledrejection`.
      crate::event_loop::timers::schedule_rejection_flush();
    }
    v8::PromiseRejectEvent::PromiseHandlerAddedAfterReject => {
      let still_deferred = host::with_mut(|state| {
        state.deferred_rejections.remove(&hash).is_some()
      });
      if still_deferred {
        return;
      }
      let notified = host::with(|state| state.unhandled.contains_key(&hash));
      if !notified {
        return;
      }
      dispatch_rejection(scope, event, promise, reason_value);
      host::with_mut(|state| {
        state.unhandled.remove(&hash);
      });
    }
    _ => {}
  }
}

/// What follows an error that no script handled, after it was printed. A
/// running test fails. A program run ends with status 1.
pub fn uncaught_error(scope: &mut v8::PinScope, text: impl FnOnce() -> String) {
  if host::with(|state| state.in_test) {
    host::note_test_error(text());
  } else if host::with(|state| state.exit_on_uncaught) {
    crate::sys::process::exit_now(scope, 1);
  }
}

pub(crate) fn flush_rejection_notifications(scope: &mut v8::PinScope) {
  let deferred = host::with_mut(|state| {
    state.rejection_notify_queued = false;
    std::mem::take(&mut state.deferred_rejections)
  });
  for (hash, rejection) in deferred {
    let promise = v8::Local::new(scope, &rejection.promise);
    let reason = rejection
      .reason
      .as_ref()
      .map(|value| v8::Local::new(scope, value));
    let text = reason
      .map(|value| {
        modules::exception_stack(scope, value)
          .unwrap_or_else(|| crate::js::rust_string(scope, value))
      })
      .unwrap_or_else(|| "undefined".to_string());
    host::with_mut(|state| {
      state.unhandled.insert(hash, text);
    });
    let prevented = dispatch_rejection(
      scope,
      v8::PromiseRejectEvent::PromiseRejectWithNoHandler,
      promise,
      reason,
    );
    if prevented {
      host::with_mut(|state| {
        state.unhandled.remove(&hash);
      });
    }
  }
  // A test reports these when its body has finished.
  if host::with(|state| state.exit_on_uncaught && !state.in_test)
    && let Err(error) = report_unhandled()
  {
    host::with_mut(|state| state.fatal_rejection = Some(error.message));
    crate::sys::process::exit_now(scope, 1);
  }
}

fn dispatch_rejection(
  scope: &mut v8::PinScope,
  event: v8::PromiseRejectEvent,
  promise: v8::Local<v8::Promise>,
  reason: Option<v8::Local<v8::Value>>,
) -> bool {
  let type_name = match event {
    v8::PromiseRejectEvent::PromiseRejectWithNoHandler => "unhandledrejection",
    v8::PromiseRejectEvent::PromiseHandlerAddedAfterReject => {
      "rejectionhandled"
    }
    _ => return false,
  };
  let hook = host::with(|state| state.rejection_hook.clone());
  let Some(hook) = hook else {
    return false;
  };
  v8::tc_scope!(let tc, scope);
  let hook = v8::Local::new(tc, hook);
  let global = crate::js::global(tc);
  let name = v8::String::new(tc, type_name).unwrap();
  let reason = reason.unwrap_or_else(|| v8::undefined(tc).into());
  hook
    .call(tc, global.into(), &[name.into(), promise.into(), reason])
    .is_some_and(|value| value.is_true())
}

unsafe extern "C" fn on_import_meta(
  context: v8::Local<v8::Context>,
  module: v8::Local<v8::Module>,
  meta: v8::Local<v8::Object>,
) {
  v8::callback_scope!(unsafe scope, context);
  let scope = &mut v8::ContextScope::new(scope, context);
  let url =
    host::module_url(module.get_identity_hash().get()).unwrap_or_default();
  modules::install_import_meta(scope, meta, &url);
}

/// Aligned embedder slot for an AudioWorklet realm.
///
/// Slot 0 marks a context that installed `Blob` and `File`. HTML rejects
/// dynamic `import()` in a worklet, and `import.defer()` and `import.source()`
/// use the same host callback.
const WORKLET_REALM_SLOT: i32 = 1;
static WORKLET_REALM_MARK: usize = 0;

/// Records that the current context is an AudioWorklet realm.
pub fn mark_worklet_realm(scope: &mut v8::PinScope) {
  let context = scope.get_current_context();
  unsafe {
    context.set_aligned_pointer_in_embedder_data(
      WORKLET_REALM_SLOT,
      std::ptr::from_ref(&WORKLET_REALM_MARK)
        .cast::<std::ffi::c_void>()
        .cast_mut(),
    );
  }
}

fn worklet_realm(scope: &mut v8::PinScope) -> bool {
  let context = scope.get_current_context();
  let mark = context.get_aligned_pointer_from_embedder_data(WORKLET_REALM_SLOT);
  mark
    == std::ptr::from_ref(&WORKLET_REALM_MARK)
      .cast::<std::ffi::c_void>()
      .cast_mut()
}

fn on_dynamic_import<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  _host_defined_options: v8::Local<'s, v8::Data>,
  resource_name: v8::Local<'s, v8::Value>,
  specifier: v8::Local<'s, v8::String>,
  import_attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
  if worklet_realm(scope) {
    return reject_worklet_import(scope);
  }
  dynamic_import(scope, resource_name, specifier, import_attributes)
}

fn on_dynamic_import_phase<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  _host_defined_options: v8::Local<'s, v8::Data>,
  resource_name: v8::Local<'s, v8::Value>,
  specifier: v8::Local<'s, v8::String>,
  phase: v8::ModuleImportPhase,
  import_attributes: v8::Local<'s, v8::FixedArray>,
) -> Option<v8::Local<'s, v8::Promise>> {
  if worklet_realm(scope) {
    return reject_worklet_import(scope);
  }
  if phase == v8::ModuleImportPhase::kSource {
    modules::dynamic_import_source(
      scope,
      resource_name,
      specifier,
      import_attributes,
    )
  } else if phase == v8::ModuleImportPhase::kDefer {
    modules::dynamic_import_defer(
      scope,
      resource_name,
      specifier,
      import_attributes,
    )
  } else {
    dynamic_import(scope, resource_name, specifier, import_attributes)
  }
}

/// Rejects `import()`, `import.defer()`, and `import.source()` in a worklet.
///
/// The promise is the one userland `import()` observes. Nothing is fetched
/// and the application module map is left unchanged.
fn reject_worklet_import<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> Option<v8::Local<'s, v8::Promise>> {
  let resolver = crate::op::try_resolver(scope).ok()?;
  let promise = resolver.get_promise(scope);
  let message =
    v8::String::new(scope, "Dynamic import is not allowed in an AudioWorklet")?;
  let error = v8::Exception::type_error(scope, message);
  resolver.reject(scope, error);
  Some(promise)
}

fn collect_tests(paths: &[PathBuf]) -> Vec<PathBuf> {
  let mut files = Vec::new();
  let mut seen = HashSet::new();
  if paths.is_empty() {
    collect_dir(Path::new("."), &mut files, &mut seen);
  } else {
    for path in paths {
      if path.is_dir() {
        collect_dir(path, &mut files, &mut seen);
      } else {
        files.push(path.clone());
      }
    }
  }
  files.sort();
  files
}

fn collect_dir(
  dir: &Path,
  files: &mut Vec<PathBuf>,
  seen: &mut HashSet<PathBuf>,
) {
  // `canonicalize` names the directory a symlink points at. A cycle is that
  // directory again, so the walk stops. A path that does not resolve is still
  // listed, and a symlink to a directory is not followed.
  let follow = match std::fs::canonicalize(dir) {
    Ok(canonical) => {
      if !seen.insert(canonical) {
        return;
      }
      true
    }
    Err(_) => {
      if !seen.insert(dir.to_path_buf()) {
        return;
      }
      false
    }
  };
  let entries = match std::fs::read_dir(dir) {
    Ok(entries) => entries,
    Err(_) => return,
  };
  for entry in entries.flatten() {
    let path = entry.path();
    let name = entry.file_name();
    let name = name.to_string_lossy();
    let kind = entry.file_type().ok();
    let symlink = kind.as_ref().is_some_and(|kind| kind.is_symlink());
    let directory = if symlink {
      path.is_dir()
    } else {
      match &kind {
        Some(kind) => kind.is_dir(),
        None => path.is_dir(),
      }
    };
    if directory {
      if symlink && !follow {
        continue;
      }
      if matches!(name.as_ref(), "target" | ".git" | "node_modules") {
        continue;
      }
      collect_dir(&path, files, seen);
      continue;
    }
    if is_test_file(&name) {
      files.push(path);
    }
  }
}

fn is_test_file(name: &str) -> bool {
  name.ends_with("_test.js")
    || name.ends_with(".test.js")
    || name.ends_with("_test.ts")
    || name.ends_with(".test.ts")
}

#[cfg(test)]
mod discover_tests {
  use std::fs;
  use std::path::{Path, PathBuf};
  use std::sync::atomic::{AtomicU64, Ordering};

  use super::collect_tests;

  struct TempDir(PathBuf);

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_file(self.0.join("other").join("up"));
      let _ = fs::remove_file(self.0.join("link"));
      let _ = fs::remove_file(self.0.join("alias_test.ts"));
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn scratch() -> TempDir {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir()
      .join(format!("yuzuko-discover-{}-{id}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    TempDir(path)
  }

  fn link_dir(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(target, link).unwrap();
  }

  fn link_file(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(target, link).unwrap();
  }

  #[test]
  fn discovery_stops_on_a_symlink_cycle() {
    let root = scratch();
    fs::write(root.0.join("real_test.ts"), "").unwrap();
    let other = root.0.join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("inside_test.ts"), "").unwrap();
    link_dir(&other, &root.0.join("link"));
    link_dir(&root.0, &other.join("up"));
    link_file(&root.0.join("real_test.ts"), &root.0.join("alias_test.ts"));
    fs::write(root.0.join("note.txt"), "").unwrap();

    let found = collect_tests(std::slice::from_ref(&root.0));
    let mut names: Vec<_> = found
      .iter()
      .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
      .collect();
    names.sort();
    assert_eq!(names, ["alias_test.ts", "inside_test.ts", "real_test.ts"]);
  }
}

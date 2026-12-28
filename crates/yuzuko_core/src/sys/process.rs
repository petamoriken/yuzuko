//! Process arguments, environment, current directory, and cooperative exit.
//!
//! These names are installed with the `Yuzuko` object in every realm that
//! receives it, including a build with no Cargo features. `Yuzuko.exit` does
//! not call `std::process::exit`. It records a status and stops each isolate
//! so the event loop can return that status.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{
  Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard,
};

use crate::op::{OpException, throw_dom};

static EXIT: AtomicI32 = AtomicI32::new(-1);
/// `Yuzuko.exitCode`, the status of a process that ends without `exit`.
static STATUS: AtomicI32 = AtomicI32::new(0);
/// The entry module's URL, for `Yuzuko.mainModule`.
static MAIN_MODULE: Mutex<Option<String>> = Mutex::new(None);
static ARGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// `NO_COLOR` from process start. A later environment change does not refresh it.
static NO_COLOR: OnceLock<bool> = OnceLock::new();
/// Shares environment reads and host lookup, and excludes changes.
///
/// `getaddrinfo` and `getenv` take the read side and may overlap. `setenv`,
/// `unsetenv`, and `chdir` take the write side.
static IO: RwLock<()> = RwLock::new(());

const EXIT_CODE: &str = "The exit code must be an integer from 0 through 255.";
const NAME_TYPE: &str = "The name must be a string.";
const NAME_EMPTY: &str = "The name must not be empty.";
const NAME_RESERVED: &str = "The name must not contain `=` or NUL.";
const VALUE_TYPE: &str = "The value must be a string.";
const VALUE_NUL: &str = "The value must not contain NUL.";
const PATH_TYPE: &str = "The path must be a string or a file URL.";
const PATH_SCHEME: &str = "The URL scheme must be file.";
const PATH_URL: &str = "The URL is invalid.";
const PATH_FILE: &str = "The file URL is invalid.";
const PATH_NUL: &str = "The path must not contain NUL.";
const CWD_FAILED: &str = "The current directory could not be read.";
const DIR_MISSING: &str = "The directory was not found.";
const DIR_KIND: &str = "The path is not a directory.";
const DIR_DENIED: &str = "The directory could not be changed.";
const EXEC_PATH: &str = "The executable path could not be read.";

pub(crate) fn exit_code() -> Option<u8> {
  u8::try_from(EXIT.load(Ordering::SeqCst)).ok()
}

pub(crate) fn pending_status() -> u8 {
  u8::try_from(STATUS.load(Ordering::SeqCst)).unwrap_or(0)
}

pub(crate) fn set_main_module(url: String) {
  *lock(&MAIN_MODULE) = Some(url);
}

pub(crate) fn is_main_module(url: &str) -> bool {
  lock(&MAIN_MODULE).as_deref() == Some(url)
}

pub(crate) fn clear_exit() {
  STATUS.store(0, Ordering::SeqCst);
  EXIT.store(-1, Ordering::SeqCst);
}

/// Records `code` when no exit has been requested yet, then stops every
/// agent. A later call keeps the first status.
pub(crate) fn request_exit(code: u8) {
  if EXIT
    .compare_exchange(-1, i32::from(code), Ordering::SeqCst, Ordering::SeqCst)
    .is_ok()
  {
    crate::worker::interrupt_agents();
  }
}

/// Replaces the arguments the next realm install copies into `Yuzuko.args`.
pub fn set_args(args: Vec<String>) {
  *lock(&ARGS) = args;
}

pub(crate) fn install(scope: &mut v8::PinScope, yuzuko: v8::Local<v8::Object>) {
  // Capture before the Windows parent-id failure returns. The property is
  // installed below, after `version`, with the other process facts.
  let _ = no_color_snapshot();
  install_args(scope, yuzuko);
  let env = v8::Object::new(scope);
  define_fn(scope, env, "get", 1, env_get);
  define_fn(scope, env, "set", 2, env_set);
  define_fn(scope, env, "delete", 1, env_delete);
  define_fn(scope, env, "has", 1, env_has);
  let snapshot = crate::op::function(scope, env_snapshot);
  let source = v8::String::new(scope, r#"(function(env, snapshot) {
    class EnvIterator extends Iterator {
      #entries = snapshot();
      #index = 0;
      next() {
        if (this.#index === this.#entries.length) return { done: true, value: undefined };
        return { done: false, value: this.#entries[this.#index++] };
      }
    }
    Object.defineProperty(env, Symbol.iterator, {
      value: { [Symbol.iterator]() { return new EnvIterator(); } }[Symbol.iterator],
      configurable: true, writable: true
    });
  })"#).expect("env iterator");
  let script = v8::Script::compile(scope, source, None).expect("env iterator");
  let install = script
    .run(scope)
    .and_then(|v| v8::Local::<v8::Function>::try_from(v).ok())
    .expect("env iterator");
  install
    .call(
      scope,
      v8::undefined(scope).into(),
      &[env.into(), snapshot.into()],
    )
    .expect("install env iterator");
  let env_key = v8::String::new(scope, "env").expect("env");
  yuzuko.set(scope, env_key.into(), env.into());
  define_fn(scope, yuzuko, "cwd", 0, cwd);
  define_fn(scope, yuzuko, "chdir", 1, chdir);
  define_fn(scope, yuzuko, "exit", 0, exit);
  define_fn(scope, yuzuko, "execPath", 0, exec_path);
  let pid = v8::Number::new(scope, f64::from(std::process::id()));
  let pid_key = v8::String::new(scope, "pid").expect("pid");
  yuzuko.set(scope, pid_key.into(), pid.into());
  match parent_id() {
    Ok(id) => {
      let value = v8::Number::new(scope, f64::from(id));
      let key = v8::String::new(scope, "ppid").expect("ppid");
      yuzuko.set(scope, key.into(), value.into());
    }
    Err(()) => {
      throw_dom(
        scope,
        "OperationError",
        "The parent process could not be read.",
      );
      return;
    }
  }
  install_version(scope, yuzuko);
  define_fn(scope, yuzuko, "memoryUsage", 0, memory_usage);
  let no_color = v8::Boolean::new(scope, no_color_snapshot());
  let no_color_key = v8::String::new(scope, "noColor").expect("noColor");
  yuzuko.set(scope, no_color_key.into(), no_color.into());
  define_fn(scope, yuzuko, "refTimer", 1, ref_timer);
  define_fn(scope, yuzuko, "unrefTimer", 1, unref_timer);
  define_fn(scope, yuzuko, "inspect", 1, inspect);
  define_fn(scope, yuzuko, "consoleSize", 0, console_size);
  define_fn(scope, yuzuko, "cpuUsage", 0, cpu_usage);
  let get = crate::op::function(scope, get_exit_code);
  let set = crate::op::function(scope, set_exit_code);
  define_accessor(scope, yuzuko, "exitCode", get, set.into());
  let get = crate::op::function(scope, main_module);
  let set = v8::undefined(scope);
  define_accessor(scope, yuzuko, "mainModule", get, set.into());
}

fn define_accessor(
  scope: &mut v8::PinScope,
  target: v8::Local<v8::Object>,
  name: &str,
  get: v8::Local<v8::Function>,
  set: v8::Local<v8::Value>,
) {
  let key = v8::String::new(scope, name).expect("accessor name");
  let mut descriptor =
    v8::PropertyDescriptor::new_from_get_set(get.into(), set);
  descriptor.set_enumerable(true);
  descriptor.set_configurable(true);
  let _ = target.define_property(scope, key.into(), &descriptor);
}

fn get_exit_code(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  ret.set(v8::Integer::new(scope, i32::from(pending_status())).into());
}

fn set_exit_code(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let value = args.get(0);
  if !value.is_number() {
    crate::js::throw_type(scope, EXIT_CODE);
    return;
  }
  match exit_byte(scope, value) {
    Ok(code) => STATUS.store(i32::from(code), Ordering::SeqCst),
    Err(_) => {
      if let Some(message) = v8::String::new(scope, EXIT_CODE) {
        let error = v8::Exception::range_error(scope, message);
        scope.throw_exception(error);
      }
    }
  }
}

fn main_module(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let url = lock(&MAIN_MODULE).clone();
  if let Some(url) = url.and_then(|url| v8::String::new(scope, &url)) {
    ret.set(url.into());
  }
}

/// `Deno.inspect` options that this formatter does not have.
const UNSUPPORTED_OPTIONS: [&str; 4] =
  ["escapeSequences", "getters", "showHidden", "showProxy"];

fn inspect(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let mut limits = crate::inspect::Limits::default();
  if let Ok(options) = v8::Local::<v8::Object>::try_from(args.get(1))
    && read_inspect_options(scope, options, &mut limits).is_none()
  {
    return;
  }
  let Ok(text) =
    crate::inspect::format_value_limited(scope, args.get(0), limits)
  else {
    return;
  };
  if let Some(text) = v8::String::new(scope, &text) {
    ret.set(text.into());
  }
}

/// `None` when an exception is pending.
fn read_inspect_options(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Object>,
  limits: &mut crate::inspect::Limits,
) -> Option<()> {
  let get = |scope: &mut v8::PinScope, name: &str| {
    let key = v8::String::new(scope, name)?;
    let value = options.get(scope, key.into())?;
    Some((!value.is_undefined()).then(|| v8::Global::new(scope, value)))
  };
  for name in UNSUPPORTED_OPTIONS {
    if get(scope, name)?.is_some() {
      let message = format!("Yuzuko.inspect does not support {name}.");
      let error = crate::errors::construct(scope, "NotSupported", &message);
      scope.throw_exception(error);
      return None;
    }
  }
  for (name, flag) in [
    ("colors", &mut limits.colors),
    ("sorted", &mut limits.sorted),
    ("trailingComma", &mut limits.trailing_comma),
  ] {
    if let Some(value) = get(scope, name)? {
      *flag = v8::Local::new(scope, value).boolean_value(scope);
    }
  }
  if let Some(value) = get(scope, "compact")? {
    let on = v8::Local::new(scope, value).boolean_value(scope);
    limits.compact = if on { 3 } else { 0 };
  }
  // A negative number or `NaN` counts as zero, and `Infinity` as no limit.
  let count = |scope: &mut v8::PinScope, name: &str| {
    let value = get(scope, name)?;
    match value {
      Some(value) => {
        let number = v8::Local::new(scope, value).number_value(scope)?;
        Some(Some(number as usize))
      }
      None => Some(None),
    }
  };
  if let Some(value) = count(scope, "depth")? {
    limits.depth = i32::try_from(value).unwrap_or(i32::MAX - 1);
  }
  if let Some(value) = count(scope, "breakLength")? {
    limits.break_length = value;
  }
  if let Some(value) = count(scope, "iterableLimit")? {
    limits.iterable = value;
  }
  if let Some(value) = count(scope, "strAbbreviateSize")? {
    limits.string = value;
  }
  Some(())
}

/// The columns and rows of the first standard stream that is a terminal.
fn terminal_size() -> Option<(u16, u16)> {
  #[cfg(unix)]
  {
    for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO, libc::STDIN_FILENO] {
      let mut size: libc::winsize = unsafe { std::mem::zeroed() };
      if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &raw mut size) } == 0 {
        return Some((size.ws_col, size.ws_row));
      }
    }
    None
  }
  #[cfg(windows)]
  {
    use windows_sys::Win32::System::Console::{
      CONSOLE_SCREEN_BUFFER_INFO, GetConsoleScreenBufferInfo, GetStdHandle,
      STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    for stream in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
      let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
      let handle = unsafe { GetStdHandle(stream) };
      if unsafe { GetConsoleScreenBufferInfo(handle, &raw mut info) } != 0 {
        let window = info.srWindow;
        return Some((
          u16::try_from(window.Right - window.Left + 1).unwrap_or(0),
          u16::try_from(window.Bottom - window.Top + 1).unwrap_or(0),
        ));
      }
    }
    None
  }
  #[cfg(not(any(unix, windows)))]
  None
}

fn console_size(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some((columns, rows)) = terminal_size() else {
    let message = "Could not get console size: stdin, stdout, and stderr are not connected to a terminal";
    if let Some(message) = v8::String::new(scope, message) {
      let error = v8::Exception::error(scope, message);
      scope.throw_exception(error);
    }
    return;
  };
  let size = v8::Object::new(scope);
  set_bytes(scope, size, "columns", u64::from(columns));
  set_bytes(scope, size, "rows", u64::from(rows));
  ret.set(size.into());
}

/// The user and system time of this process, in microseconds.
fn process_times() -> Option<(u64, u64)> {
  #[cfg(unix)]
  {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &raw mut usage) } != 0 {
      return None;
    }
    let micros = |time: libc::timeval| {
      time.tv_sec as u64 * 1_000_000 + time.tv_usec as u64
    };
    Some((micros(usage.ru_utime), micros(usage.ru_stime)))
  }
  #[cfg(windows)]
  {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{
      GetCurrentProcess, GetProcessTimes,
    };
    let mut times: [FILETIME; 4] = unsafe { std::mem::zeroed() };
    let [created, exited, kernel, user] = &mut times;
    if unsafe {
      GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user)
    } == 0
    {
      return None;
    }
    // A `FILETIME` counts 100 nanoseconds.
    let micros = |time: &FILETIME| {
      (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime))
        / 10
    };
    Some((micros(user), micros(kernel)))
  }
  #[cfg(not(any(unix, windows)))]
  None
}

fn cpu_usage(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let (user, system) = process_times().unwrap_or_default();
  let usage = v8::Object::new(scope);
  set_bytes(scope, usage, "user", user);
  set_bytes(scope, usage, "system", system);
  ret.set(usage.into());
}

fn install_args(scope: &mut v8::PinScope, yuzuko: v8::Local<v8::Object>) {
  let args = lock(&ARGS).clone();
  let array = v8::Array::new(scope, args.len() as i32);
  for (index, arg) in args.iter().enumerate() {
    let Some(text) = v8::String::new(scope, arg) else {
      continue;
    };
    let _ =
      crate::js::define_element(scope, array.into(), index as u32, text.into());
  }
  let _ = array.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  let key = v8::String::new(scope, "args").expect("args");
  yuzuko.set(scope, key.into(), array.into());
}

use crate::js::define_function as define_fn;

/// Requests `code` and stops the script that is running.
pub(crate) fn exit_now(scope: &mut v8::PinScope, code: u8) {
  request_exit(code);
  scope.terminate_execution();
  // Termination is delivered at a JavaScript stack check. A host call does
  // not check, so the statement after `Yuzuko.exit` would still run. Entering
  // this function reaches a check before the callback returns. `try` / `catch`
  // does not observe that exception.
  if let Some(source) = v8::String::new(scope, "(function(){})()")
    && let Some(script) = v8::Script::compile(scope, source, None)
  {
    let _ = script.run(scope);
  }
}

fn exit(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let code = if args.get(0).is_undefined() {
    pending_status()
  } else if let Ok(code) = exit_byte(scope, args.get(0)) {
    code
  } else {
    crate::js::throw_type(scope, EXIT_CODE);
    return;
  };
  // A test that exits fails, and the tests after it still run, as in Deno.
  if crate::host::with(|state| state.in_test && !state.test_may_exit) {
    let message = format!("Test case attempted to exit with exit code: {code}");
    if let Some(text) = v8::String::new(scope, &message) {
      let error = v8::Exception::error(scope, text);
      scope.throw_exception(error);
    }
    return;
  }
  exit_now(scope, code);
}

fn exit_byte(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u8, ()> {
  if value.is_undefined() {
    return Ok(0);
  }
  if !value.is_number() {
    return Err(());
  }
  let Some(code) = value.number_value(scope) else {
    return Err(());
  };
  if !code.is_finite() || !(0.0..=255.0).contains(&code) || code.fract() != 0.0
  {
    return Err(());
  }
  // `-0` compares equal to `0`.
  Ok(code as u8)
}

fn env_get(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(name) = permitted_env_name(scope, args.get(0)) else {
    return;
  };
  let value = {
    let _guard = io_read();
    std::env::var_os(&name).map(|value| value.to_string_lossy().into_owned())
  };
  let Some(value) = value else {
    return;
  };
  set_string(scope, &mut ret, &value);
}

fn env_set(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(name) = env_name(scope, args.get(0)) else {
    return;
  };
  let Some(value) = env_value(scope, args.get(1)) else {
    return;
  };
  if let Err(error) = crate::permissions::check_env(&name) {
    error.throw(scope);
    return;
  }
  let _guard = io_write();
  // SAFETY: `name` is not empty and contains neither `=` nor NUL, and
  // `value` contains no NUL, so these calls do not panic on those inputs.
  // The write lock keeps this `setenv` off `getaddrinfo` and off another
  // change. A lookup or an environment read may overlap another read.
  // Rust documents that `set_var` can race with a thread that does not
  // take this lock; this does not stop that thread.
  unsafe {
    std::env::set_var(&name, &value);
  }
}

fn env_delete(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(name) = permitted_env_name(scope, args.get(0)) else {
    return;
  };
  let _guard = io_write();
  // SAFETY: see [`env_set`]. A missing name is a successful removal.
  unsafe {
    std::env::remove_var(&name);
  }
}

fn env_has(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Some(name) = permitted_env_name(scope, args.get(0)) else {
    return;
  };
  let present = {
    let _guard = io_read();
    std::env::var_os(&name).is_some()
  };
  ret.set(v8::Boolean::new(scope, present).into());
}

fn env_snapshot(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let pairs = with_env(|| std::env::vars_os().collect::<Vec<_>>());
  let entries = v8::Array::new(scope, 0);
  let mut index = 0;
  for (name, value) in pairs {
    let name = name.to_string_lossy();
    if !crate::permissions::env_is_granted(&name) {
      continue;
    }
    let Some(name) = v8::String::new(scope, &name) else {
      throw_dom(scope, "OperationError", "The name could not be read.");
      return;
    };
    let Some(value) = v8::String::new(scope, &value.to_string_lossy()) else {
      throw_dom(scope, "OperationError", "The value could not be read.");
      return;
    };
    let entry =
      v8::Array::new_with_elements(scope, &[name.into(), value.into()]);
    crate::define_element(scope, entries.into(), index, entry.into());
    index += 1;
  }
  ret.set(entries.into());
}

fn permitted_env_name(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<String> {
  let name = env_name(scope, value)?;
  if let Err(error) = crate::permissions::check_env(&name) {
    error.throw(scope);
    return None;
  }
  Some(name)
}

fn env_name(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<String> {
  let Some(name) = string_primitive(scope, value) else {
    crate::js::throw_type(scope, NAME_TYPE);
    return None;
  };
  if name.is_empty() {
    crate::js::throw_type(scope, NAME_EMPTY);
    return None;
  }
  if name.as_bytes().contains(&b'=') || name.as_bytes().contains(&0) {
    crate::js::throw_type(scope, NAME_RESERVED);
    return None;
  }
  Some(name)
}

fn env_value(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<String> {
  let Some(value) = string_primitive(scope, value) else {
    crate::js::throw_type(scope, VALUE_TYPE);
    return None;
  };
  if value.as_bytes().contains(&0) {
    crate::js::throw_type(scope, VALUE_NUL);
    return None;
  }
  Some(value)
}

fn string_primitive(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<String> {
  crate::js::string_primitive(scope, value)
}

fn cwd(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let path = {
    let _guard = io_read();
    std::env::current_dir()
  };
  let Ok(path) = path else {
    throw_dom(scope, "OperationError", CWD_FAILED);
    return;
  };
  set_string(scope, &mut ret, &path.to_string_lossy());
}

fn exec_path(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  // `current_exe` and `canonicalize` do not call `getenv` or `getaddrinfo`.
  let Ok(path) = std::env::current_exe() else {
    throw_dom(scope, "OperationError", EXEC_PATH);
    return;
  };
  let path = std::fs::canonicalize(&path).unwrap_or(path);
  set_string(scope, &mut ret, &path.to_string_lossy());
}

fn no_color_snapshot() -> bool {
  *NO_COLOR.get_or_init(|| {
    let _guard = io_read();
    std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
  })
}

fn memory_usage(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let stats = scope.get_heap_statistics();
  let usage = v8::Object::new(scope);
  set_bytes(scope, usage, "rss", resident_set_size());
  set_bytes(scope, usage, "heapTotal", stats.total_heap_size() as u64);
  set_bytes(scope, usage, "heapUsed", stats.used_heap_size() as u64);
  set_bytes(scope, usage, "external", stats.external_memory() as u64);
  crate::js::freeze(scope, usage);
  ret.set(usage.into());
}

fn set_bytes(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  bytes: u64,
) {
  let key = v8::String::new(scope, name).expect(name);
  let value = v8::Number::new(scope, bytes as f64);
  let _ = object.create_data_property(scope, key.into(), value.into());
}

fn ref_timer(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  crate::event_loop::timers::set_referenced(scope, args.get(0), true);
}

fn unref_timer(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  crate::event_loop::timers::set_referenced(scope, args.get(0), false);
}

/// Current resident set size in bytes. `0` when the operating system cannot
/// report it. This is not the peak `ru_maxrss`.
#[cfg(target_os = "macos")]
fn resident_set_size() -> u64 {
  use std::mem::MaybeUninit;

  // `libc::mach_task_self` is deprecated in favor of the mach2 crate. The
  // libsystem function is the current task port and takes no arguments.
  unsafe extern "C" {
    fn mach_task_self() -> libc::mach_port_t;
  }

  let mut info = MaybeUninit::<libc::mach_task_basic_info>::zeroed();
  let mut count = libc::MACH_TASK_BASIC_INFO_COUNT;
  // Safety: `info` is a zeroed `mach_task_basic_info` and `count` is the
  // Mach field count for that struct. `task_info` writes both.
  let result = unsafe {
    libc::task_info(
      mach_task_self(),
      libc::MACH_TASK_BASIC_INFO,
      info.as_mut_ptr().cast(),
      &mut count,
    )
  };
  if result != libc::KERN_SUCCESS {
    return 0;
  }
  // The struct is packed. A reference to `resident_size` would be unaligned.
  unsafe { std::ptr::addr_of!((*info.as_ptr()).resident_size).read_unaligned() }
}

#[cfg(target_os = "linux")]
fn resident_set_size() -> u64 {
  let Ok(text) = std::fs::read_to_string("/proc/self/statm") else {
    return 0;
  };
  let Some(pages) = text
    .split_whitespace()
    .nth(1)
    .and_then(|field| field.parse::<u64>().ok())
  else {
    return 0;
  };
  // Safety: `_SC_PAGESIZE` is a fixed `sysconf` name and does not touch the
  // environment.
  let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
  if page <= 0 {
    return 0;
  }
  pages.saturating_mul(page as u64)
}

#[cfg(windows)]
fn resident_set_size() -> u64 {
  use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
  };
  use windows_sys::Win32::System::Threading::GetCurrentProcess;

  let mut counters = PROCESS_MEMORY_COUNTERS {
    cb: u32::try_from(std::mem::size_of::<PROCESS_MEMORY_COUNTERS>())
      .unwrap_or(0),
    ..PROCESS_MEMORY_COUNTERS::default()
  };
  // Safety: the process pseudo-handle is this process. `counters` is a
  // local `PROCESS_MEMORY_COUNTERS` and `cb` is its size.
  let ok = unsafe {
    K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb)
  };
  if ok == 0 {
    return 0;
  }
  u64::try_from(counters.WorkingSetSize).unwrap_or(0)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn resident_set_size() -> u64 {
  0
}

fn install_version(scope: &mut v8::PinScope, yuzuko: v8::Local<v8::Object>) {
  let version = v8::Object::new(scope);
  set_version_field(scope, version, "yuzuko", env!("CARGO_PKG_VERSION"));
  set_version_field(scope, version, "v8", v8::V8::get_version());
  let _ = version.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  let key = v8::String::new(scope, "version").expect("version");
  yuzuko.set(scope, key.into(), version.into());
}

fn set_version_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  text: &str,
) {
  let Some(key) = v8::String::new(scope, name) else {
    return;
  };
  let Some(value) = v8::String::new(scope, text) else {
    return;
  };
  object.set(scope, key.into(), value.into());
}

/// Parent process id captured when the realm starts.
///
/// Unix `getppid` does not fail. Windows reads
/// `InheritedFromUniqueProcessId` and fails when the status is negative or
/// the id is 0.
#[cfg(unix)]
fn parent_id() -> Result<u32, ()> {
  // Safety: `getppid` has no arguments and does not touch the environment.
  let id = unsafe { libc::getppid() };
  u32::try_from(id).map_err(|_| ())
}

#[cfg(windows)]
fn parent_id() -> Result<u32, ()> {
  use std::ffi::c_void;

  /// `PROCESS_BASIC_INFORMATION` for 64-bit Windows. `repr(C)` inserts the
  /// pointer alignment padding. Do not add explicit pad fields.
  #[repr(C)]
  struct ProcessBasicInformation {
    exit_status: i32,
    peb: *mut c_void,
    affinity: usize,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
  }

  #[link(name = "ntdll")]
  unsafe extern "system" {
    fn NtQueryInformationProcess(
      process: *mut c_void,
      class: u32,
      info: *mut ProcessBasicInformation,
      length: u32,
      returned: *mut u32,
    ) -> i32;
  }

  // Safety: the process pseudo-handle is this process. The buffer is a
  // local `ProcessBasicInformation` and the length is its size.
  unsafe {
    let mut info = std::mem::zeroed::<ProcessBasicInformation>();
    let status = NtQueryInformationProcess(
      windows_sys::Win32::System::Threading::GetCurrentProcess(),
      0,
      &mut info,
      u32::try_from(std::mem::size_of::<ProcessBasicInformation>())
        .map_err(|_| ())?,
      std::ptr::null_mut(),
    );
    if status < 0 || info.inherited_from_unique_process_id == 0 {
      return Err(());
    }
    u32::try_from(info.inherited_from_unique_process_id).map_err(|_| ())
  }
}

#[cfg(not(any(unix, windows)))]
fn parent_id() -> Result<u32, ()> {
  Err(())
}

fn set_string(scope: &mut v8::PinScope, ret: &mut v8::ReturnValue, text: &str) {
  let Some(text) = v8::String::new(scope, text) else {
    throw_dom(scope, "OperationError", "The value could not be read.");
    return;
  };
  ret.set(text.into());
}

fn chdir(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let path = match parse_directory(scope, args.get(0)) {
    Ok(path) => path,
    Err(message) => {
      crate::js::throw_type(scope, message);
      return;
    }
  };
  if path.as_os_str().is_empty() {
    return;
  }
  if path.as_os_str().as_encoded_bytes().contains(&0) {
    crate::js::throw_type(scope, PATH_NUL);
    return;
  }
  // Join a relative path before the check. The same absolute path is the
  // directory this call sets, so a later change cannot retarget it.
  let path = match crate::permissions::anchor_path(&path) {
    Ok(path) => path,
    Err(error) => {
      error.throw(scope);
      return;
    }
  };
  if let Err(error) = crate::permissions::check_read(&path) {
    error.throw(scope);
    return;
  }
  let guard = io_write();
  match std::fs::metadata(&path) {
    Ok(info) if info.is_dir() => {}
    Ok(_) => {
      drop(guard);
      throw_dom(scope, "InvalidStateError", DIR_KIND);
      return;
    }
    Err(error) => {
      let (name, message) = directory_error(&error);
      drop(guard);
      throw_dom(scope, name, message);
      return;
    }
  }
  if let Err(error) = std::env::set_current_dir(&path) {
    let (name, message) = directory_error(&error);
    drop(guard);
    throw_dom(scope, name, message);
  }
}

fn directory_error(error: &std::io::Error) -> (&'static str, &'static str) {
  match error.kind() {
    std::io::ErrorKind::NotFound => ("NotFoundError", DIR_MISSING),
    std::io::ErrorKind::NotADirectory => ("InvalidStateError", DIR_KIND),
    std::io::ErrorKind::PermissionDenied => ("NotAllowedError", DIR_DENIED),
    _ => ("OperationError", DIR_DENIED),
  }
}

fn parse_directory(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<PathBuf, &'static str> {
  if value.is_string() {
    let Some(text) = value.to_string(scope) else {
      return Err(PATH_TYPE);
    };
    return Ok(PathBuf::from(text.to_rust_string_lossy(scope)));
  }
  if crate::js::is_url(scope, value) {
    let object =
      v8::Local::<v8::Object>::try_from(value).map_err(|_| PATH_URL)?;
    let href = crate::js::url_href(scope, object).ok_or(PATH_URL)?;
    let url = url::Url::parse(&href).map_err(|_| PATH_URL)?;
    if url.scheme() != "file" {
      return Err(PATH_SCHEME);
    }
    return url.to_file_path().map_err(|_| PATH_FILE);
  }
  Err(PATH_TYPE)
}

fn io_read() -> RwLockReadGuard<'static, ()> {
  IO.read().unwrap_or_else(|poison| poison.into_inner())
}

fn io_write() -> RwLockWriteGuard<'static, ()> {
  IO.write().unwrap_or_else(|poison| poison.into_inner())
}

/// Runs `body` while no caller is inside `setenv`, `unsetenv`, or `chdir`.
///
/// `getaddrinfo` is not safe beside those libc calls. Lookups and
/// environment reads share the read side and may overlap. `Yuzuko.env.set`,
/// `delete`, and `chdir` take the write side.
pub fn with_env<T>(body: impl FnOnce() -> T) -> T {
  let _guard = io_read();
  body()
}

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
  mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

#[cfg(test)]
mod tests {
  use super::EXIT_CODE;

  fn logs(source: &str) -> Vec<String> {
    crate::run_scripts(&[source]).expect("script")
  }

  fn exited(source: &str) -> u8 {
    let error = crate::run_scripts(&[source]).expect_err("exit");
    error.exit_code.expect("exit status")
  }

  #[test]
  fn host_lookups_overlap() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    let entered = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(AtomicBool::new(false));
    let mut threads = Vec::new();
    for _ in 0..2 {
      let entered = Arc::clone(&entered);
      let release = Arc::clone(&release);
      threads.push(std::thread::spawn(move || {
        super::with_env(|| {
          entered.fetch_add(1, Ordering::SeqCst);
          let start = Instant::now();
          while !release.load(Ordering::SeqCst) {
            if start.elapsed() > Duration::from_secs(2) {
              break;
            }
            std::thread::sleep(Duration::from_millis(5));
          }
        });
      }));
    }
    let start = Instant::now();
    while entered.load(Ordering::SeqCst) < 2
      && start.elapsed() < Duration::from_secs(1)
    {
      std::thread::sleep(Duration::from_millis(5));
    }
    let overlapped = entered.load(Ordering::SeqCst) == 2;
    release.store(true, Ordering::SeqCst);
    for thread in threads {
      thread.join().unwrap();
    }
    assert!(overlapped);
  }

  #[test]
  fn exit_requests_the_status() {
    assert_eq!(exited("Yuzuko.exit(3)"), 3);
    assert_eq!(exited("Yuzuko.exit()"), 0);
    assert_eq!(exited("Yuzuko.exit(-0)"), 0);
    assert_eq!(exited("Yuzuko.exit(undefined)"), 0);
    assert_eq!(exited("Yuzuko.exit(255)"), 255);
    assert_eq!(exited("Yuzuko.exit(2, 'no')"), 2);
  }

  #[test]
  fn exit_is_not_caught() {
    let error = crate::run_scripts(&[r#"
      try {
        Yuzuko.exit(4);
        console.log("still");
      } catch (error) {
        console.log("caught");
      }
      console.log("after");
      "#])
    .expect_err("exit");
    assert_eq!(error.exit_code, Some(4));
    assert!(error.message.is_empty(), "{}", error.message);
  }

  #[test]
  fn bad_exit_codes_do_not_stop_the_process() {
    let logged = logs(
      r#"
      const samples = [1.5, -1, 256, "1", NaN, Infinity, null, true, false, Object(1), new Number(1)];
      for (const sample of samples) {
        try {
          Yuzuko.exit(sample);
          console.log("exited");
        } catch (error) {
          console.log(error.name + ":" + error.message);
        }
      }
      console.log("stayed");
      "#,
    );
    let expected = format!("TypeError:{EXIT_CODE}");
    assert_eq!(
      logged
        .iter()
        .filter(|line| line.as_str() == expected)
        .count(),
      11,
      "{logged:?}"
    );
    assert_eq!(logged.last().map(String::as_str), Some("stayed"));
    assert!(!logged.iter().any(|line| line == "exited"));
  }

  #[test]
  fn exit_stops_a_live_interval() {
    let error = crate::run_scripts(&[r#"
      setInterval(() => {}, 1000);
      setTimeout(() => Yuzuko.exit(7), 20);
      "#])
    .expect_err("exit");
    assert_eq!(error.exit_code, Some(7));
  }

  #[test]
  fn args_array_is_frozen_and_writable() {
    let logged = logs(
      r#"
      "use strict";
      const original = Yuzuko.args;
      try {
        Yuzuko.args.push("no");
        console.log("pushed");
      } catch (error) {
        console.log(error.name);
      }
      console.log(String(Object.isFrozen(Yuzuko.args)));
      Yuzuko.args = ["x"];
      console.log(String(Yuzuko.args[0]));
      console.log(String(original.length));
      "#,
    );
    assert_eq!(logged, vec!["TypeError", "true", "x", "0"]);
  }

  #[test]
  fn function_lengths() {
    let logged = logs(
      r#"
      console.log([
        Yuzuko.env.get.length,
        Yuzuko.env.set.length,
        Yuzuko.env.delete.length,
        Yuzuko.env.has.length,
        Yuzuko.env[Symbol.iterator].length,
        Yuzuko.cwd.length,
        Yuzuko.chdir.length,
        Yuzuko.exit.length,
      ].join(","));
      "#,
    );
    assert_eq!(logged, vec!["1,2,1,1,0,0,1,0"]);
  }

  #[test]
  fn env_rejects_names_and_values_before_mutation() {
    let logged = logs(
      r#"
      function check(fn) {
        try {
          fn();
          console.log("ok");
        } catch (error) {
          console.log(error.message);
        }
      }
      check(() => Yuzuko.env.get(1));
      check(() => Yuzuko.env.get(""));
      check(() => Yuzuko.env.get("A=B"));
      check(() => Yuzuko.env.get("A\0B"));
      check(() => Yuzuko.env.set("Name", 1));
      check(() => Yuzuko.env.set("Name", "a\0b"));
      check(() => Yuzuko.env.has(null));
      check(() => Yuzuko.env.delete(false));
      "#,
    );
    assert_eq!(
      logged,
      vec![
        "The name must be a string.",
        "The name must not be empty.",
        "The name must not contain `=` or NUL.",
        "The name must not contain `=` or NUL.",
        "The value must be a string.",
        "The value must not contain NUL.",
        "The name must be a string.",
        "The name must be a string.",
      ]
    );
  }
}

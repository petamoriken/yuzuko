//! Optional `Yuzuko.Command` child processes, shaped as `Deno.Command`.
//!
//! The `child` feature installs `Command` and `ChildProcess` on the main realm
//! and on a dedicated worker. The operating-system process is created on the
//! caller thread. Piped reads and writes use the host pool. Waiting for the
//! child to exit, and collecting for `output()`, uses its own thread, so a
//! full pool of children that are blocked on standard input does not stop the
//! writes that would let them exit.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{
  Child as StdChild, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus,
  Stdio,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use yuzuko_macros::op;

use crate::op::{Js, OpError, OpException, wrap_instance};

const MAX_ARGS: u32 = 4096;
const MAX_BUFFER: usize = 2_147_483_647;

const COMMAND_TYPE: &str = "The command must be a string.";
const COMMAND_EMPTY: &str = "The command must not be empty.";
const OPTIONS: &str = "Options must be an object.";
const OPTIONS_READ: &str = "The options could not be read.";
const ARGS: &str = "The arguments must be an array of strings.";
const TOO_MANY: &str = "There are too many arguments.";
const NUL: &str =
  "The command and arguments must not contain a null character.";
const SPAWN_FAIL: &str = "The child process could not be started.";
const FAILED: &str = "The child process failed.";
const STREAM_MODE: &str =
  "The standard stream must be \"null\", \"inherit\", or \"piped\".";
const OUTPUT_STDIN: &str = "Piped stdin is not supported for this function, use `Yuzuko.Command().spawn()` instead";
const STDIN_NOT_PIPED: &str = "The standard input is not piped.";
const STDOUT_NOT_PIPED: &str = "The standard output is not piped.";
const STDERR_NOT_PIPED: &str = "The standard error is not piped.";
const STDIN_CLOSED: &str = "The standard input is closed.";
const READ_WAITING: &str = "A read is already waiting.";
const WRITE_WAITING: &str = "A write is already waiting.";
const READ_FAIL: &str = "The bytes could not be read.";
const WRITE_FAIL: &str = "The bytes could not be written.";
const DATA: &str = "The data must be a BufferSource.";
const DETACHED: &str = "The buffer is detached.";
const BUFFER_TOO_LARGE: &str = "The buffer is too large.";
const ENV_TYPE: &str = "The environment must be an object.";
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
const DIR_MISSING: &str = "The directory was not found.";
const DIR_KIND: &str = "The path is not a directory.";
const BOOLEAN: &str =
  "clearEnv, detached, and windowsRawArguments must be booleans.";
const UID: &str = "The user id must be an integer from 0 through 4294967295.";
const GID: &str = "The group id must be an integer from 0 through 4294967295.";
const SIGNAL_ABORT: &str = "The signal must be an AbortSignal.";
const SIGNAL_TYPE: &str = "The signal must be a string or a number.";
#[cfg(not(unix))]
const POSIX_SIGNALS: [&str; 24] = [
  "SIGHUP", "SIGINT", "SIGQUIT", "SIGILL", "SIGTRAP", "SIGABRT", "SIGBUS",
  "SIGFPE", "SIGKILL", "SIGUSR1", "SIGSEGV", "SIGUSR2", "SIGPIPE", "SIGALRM",
  "SIGTERM", "SIGCHLD", "SIGCONT", "SIGSTOP", "SIGTSTP", "SIGTTIN", "SIGTTOU",
  "SIGURG", "SIGWINCH", "SIGSYS",
];
const KILL_UNKNOWN: &str = "The signal is not supported.";
const TERMINATED: &str = "Child process has already terminated";
#[cfg(windows)]
const WINDOWS_CHILD: &str = "Windows cannot signal a child with this signal.";
#[cfg(windows)]
const WINDOWS_ID: &str = "Windows cannot set a user or group id.";

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A spawned child and the abort algorithm its signal holds weakly.
type AbortWatch = (Weak<Shared>, v8::Global<v8::Function>);

thread_local! {
  static OPEN: RefCell<HashMap<u64, Weak<Shared>>> = RefCell::new(HashMap::new());
  static ABORTS: RefCell<HashMap<u64, AbortWatch>> =
    RefCell::new(HashMap::new());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StdioMode {
  Null,
  Inherit,
  Piped,
}

impl StdioMode {
  fn as_stdio(self) -> Stdio {
    match self {
      Self::Null => Stdio::null(),
      Self::Inherit => Stdio::inherit(),
      Self::Piped => Stdio::piped(),
    }
  }
}

/// The `Command` method that starts the process.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
  Spawn,
  Output,
  OutputSync,
}

struct IoSlot<T> {
  pipe: Option<T>,
  piped: bool,
  busy: bool,
  eof: bool,
  closed: bool,
}

struct Collected {
  code: Option<i32>,
  signal: Option<i32>,
  stdout: Option<Vec<u8>>,
  stderr: Option<Vec<u8>>,
}

struct Jobs {
  referenced: bool,
  ids: Vec<u64>,
}

struct Shared {
  live: Mutex<Option<u32>>,
  /// The exit has been delivered to the script.
  done: AtomicBool,
  jobs: Mutex<Jobs>,
  stdin: Mutex<IoSlot<ChildStdin>>,
  stdout: Mutex<IoSlot<ChildStdout>>,
  stderr: Mutex<IoSlot<ChildStderr>>,
}

impl Shared {
  /// Makes `id` follow `ref` and `unref`.
  fn track(&self, id: u64) {
    let mut jobs = lock(&self.jobs);
    if !jobs.referenced {
      crate::host::queue().set_job_referenced(id, false);
    }
    jobs.ids.push(id);
  }

  fn set_referenced(&self, referenced: bool) {
    let mut jobs = lock(&self.jobs);
    jobs.referenced = referenced;
    for id in &jobs.ids {
      crate::host::queue().set_job_referenced(*id, referenced);
    }
  }
}

struct SpawnRequest {
  args: Vec<String>,
  stdin: StdioMode,
  stdout: StdioMode,
  stderr: StdioMode,
  env: Vec<EnvChange>,
  cwd: Option<PathBuf>,
  clear_env: bool,
  #[cfg(unix)]
  uid: Option<u32>,
  #[cfg(unix)]
  gid: Option<u32>,
  signal: Option<v8::Global<v8::Object>>,
  detached: bool,
  #[cfg(windows)]
  windows_raw_arguments: bool,
}

struct EnvChange {
  name: String,
  value: String,
}

enum Target {
  View(v8::Global<v8::ArrayBufferView>),
  Buffer(v8::Global<v8::ArrayBuffer>),
  Shared(v8::Global<v8::SharedArrayBuffer>),
}

struct ReadDone<T> {
  pipe: T,
  result: Result<Option<Vec<u8>>, ()>,
}

struct WriteDone<T> {
  pipe: T,
  result: Result<usize, ()>,
}

enum Started {
  Empty,
  Thread(std::thread::JoinHandle<Result<Vec<u8>, ()>>),
}

#[derive(yuzuko_macros::Collected)]
pub struct ChildProcess {
  #[trace(skip)]
  shared: Arc<Shared>,
  #[trace(skip)]
  pid: u32,
}

impl Drop for ChildProcess {
  fn drop(&mut self) {
    release_stdin(&self.shared);
  }
}

#[op(name = "ChildProcess")]
impl ChildProcess {
  #[getter]
  fn pid(&self) -> u32 {
    self.pid
  }

  fn kill(
    &self,
    scope: &mut v8::PinScope,
    signo: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    kill_child(scope, &self.shared, signo)
  }

  #[rename("ref")]
  fn ref_(&self) {
    self.shared.set_referenced(true);
  }

  fn unref(&self) {
    self.shared.set_referenced(false);
  }

  // The rest is taken off the prototype by the script that builds the
  // streams.
  fn stdin_piped(&self) -> bool {
    lock(&self.shared.stdin).piped
  }

  fn stdout_piped(&self) -> bool {
    lock(&self.shared.stdout).piped
  }

  fn stderr_piped(&self) -> bool {
    lock(&self.shared.stderr).piped
  }

  fn read_stdout(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    read_side(scope, &self.shared, buffer, stdout_slot, STDOUT_NOT_PIPED)
  }

  fn read_stderr(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    read_side(scope, &self.shared, buffer, stderr_slot, STDERR_NOT_PIPED)
  }

  fn write_stdin(
    &self,
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    write_stdin(scope, &self.shared, data)
  }

  fn close_stdin(&self) -> Result<(), OpError> {
    let mut slot = lock(&self.shared.stdin);
    if !slot.piped {
      return Err(OpError::type_(STDIN_NOT_PIPED));
    }
    if slot.closed {
      return Err(OpError::type_(STDIN_CLOSED));
    }
    slot.closed = true;
    if !slot.busy {
      slot.pipe.take();
    }
    Ok(())
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  ChildProcess::install(scope);
  move_constructor(scope, "ChildProcess");
  install_script(scope);
  let yuzuko = crate::namespace(scope, "Yuzuko");
  crate::js::define_function(scope, yuzuko, "kill", 1, kill_process);
}

/// Lets go of the children of a realm that is ending. They keep running, as in
/// Deno.
pub(crate) fn clear() {
  ABORTS.with(|table| table.borrow_mut().clear());
  let open = OPEN.with(|open| std::mem::take(&mut *open.borrow_mut()));
  for weak in open.into_values() {
    if let Some(shared) = weak.upgrade() {
      release_stdin(&shared);
      shared.set_referenced(false);
    }
  }
}

fn start_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
  start: Start,
) {
  match start_process(scope, args.get(0), args.get(1), start) {
    Ok(value) => ret.set(value),
    Err(error) => OpException::throw(error, scope),
  }
}

fn spawn_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  start_callback(scope, args, ret, Start::Spawn);
}

fn output_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  start_callback(scope, args, ret, Start::Output);
}

fn output_sync_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  ret: v8::ReturnValue,
) {
  start_callback(scope, args, ret, Start::OutputSync);
}

/// Returns `[child, status]` for `spawn`, a promise for `output`, and the
/// result for `outputSync`.
fn start_process<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  command_value: v8::Local<v8::Value>,
  options: v8::Local<v8::Value>,
  start: Start,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let program = if command_value.is_string() {
    let program =
      crate::js::require_string_primitive(scope, command_value, COMMAND_TYPE)?;
    if program.contains('\0') {
      return Err(OpError::type_(NUL));
    }
    program
  } else if crate::js::is_url(scope, command_value) {
    parse_cwd(scope, command_value)?
      .and_then(|path| path.into_os_string().into_string().ok())
      .ok_or_else(|| OpError::type_(PATH_FILE))?
  } else {
    return Err(OpError::type_(COMMAND_TYPE));
  };
  if program.is_empty() {
    return Err(OpError::type_(COMMAND_EMPTY));
  }
  let mut request = read_options(scope, options, start)?;
  // Join a relative directory before the read check. The child uses that
  // absolute directory, so a later chdir cannot retarget it.
  if let Some(dir) = request.cwd.as_mut() {
    *dir = crate::permissions::anchor_path(dir)?;
  }
  if let Some(dir) = &request.cwd {
    crate::permissions::check_read(dir)?;
  }
  let overlay: Vec<_> = request
    .env
    .iter()
    .map(|change| crate::permissions::SpawnEnv {
      name: &change.name,
      value: Some(&change.value),
    })
    .collect();
  let (inherited, search_path) = crate::with_env(|| {
    let inherited = if request.clear_env {
      Vec::new()
    } else {
      std::env::vars_os().collect()
    };
    (inherited, std::env::var_os("PATH"))
  });
  let program = crate::permissions::resolve_spawn(
    &program,
    request.cwd.as_deref(),
    &overlay,
    &inherited,
    search_path,
  )?;
  for change in &request.env {
    crate::permissions::check_env(&change.name)?;
  }
  // A cleared environment does not inherit the rest, so the whole-env grant
  // is not required. Each assigned name was checked above.
  if !request.clear_env {
    crate::permissions::check_env_all()?;
  }
  if let Some(dir) = &request.cwd {
    ensure_directory(scope, dir)?;
  }
  let mut command = Command::new(&program);
  #[cfg(not(windows))]
  command.args(&request.args);
  #[cfg(windows)]
  {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    if request.windows_raw_arguments {
      for argument in &request.args {
        command.raw_arg(argument);
      }
    } else {
      command.args(&request.args);
    }
    if request.detached {
      command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
  }
  command.stdin(request.stdin.as_stdio());
  command.stdout(request.stdout.as_stdio());
  command.stderr(request.stderr.as_stdio());
  apply_env(&mut command, &request.env, inherited);
  if let Some(dir) = &request.cwd {
    command.current_dir(dir);
  }
  #[cfg(unix)]
  {
    use std::os::unix::process::CommandExt;
    if let Some(uid) = request.uid {
      command.uid(uid);
    }
    if let Some(gid) = request.gid {
      command.gid(gid);
    }
    if request.detached {
      // Safety: `setsid` is async-signal-safe.
      unsafe {
        command.pre_exec(|| {
          if libc::setsid() == -1 {
            return Err(std::io::Error::last_os_error());
          }
          Ok(())
        });
      }
    }
  }
  let mut child = command.spawn().map_err(|error| {
    crate::errors::io_exception_message(scope, &error, SPAWN_FAIL)
  })?;
  let pid = child.id();
  // `spawn` reads and writes the pipes from the script. The other methods
  // collect them here.
  let streamed = start == Start::Spawn;
  let (stdin_slot, _) = pipe_slot(true, child.stdin.take());
  let (stdout_slot, stdout_pipe) = pipe_slot(streamed, child.stdout.take());
  let (stderr_slot, stderr_pipe) = pipe_slot(streamed, child.stderr.take());
  let shared = Arc::new(Shared {
    live: Mutex::new(Some(pid)),
    done: AtomicBool::new(false),
    jobs: Mutex::new(Jobs {
      referenced: true,
      ids: Vec::new(),
    }),
    stdin: Mutex::new(stdin_slot),
    stdout: Mutex::new(stdout_slot),
    stderr: Mutex::new(stderr_slot),
  });
  if start == Start::OutputSync {
    let collected = collect(child, stdout_pipe, stderr_pipe, shared)
      .map_err(|()| OpError::type_(FAILED))?;
    return result_value(scope, collected, true)
      .ok_or_else(|| OpError::type_(FAILED));
  }
  let id = NEXT.fetch_add(1, Ordering::Relaxed);
  OPEN.with(|open| open.borrow_mut().insert(id, Arc::downgrade(&shared)));
  let resolver =
    crate::op::try_resolver(scope).map_err(|_| OpError::type_(SPAWN_FAIL))?;
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  let resolver = v8::Global::new(scope, resolver);
  // `wait` must not occupy a host-pool thread. Stdin writes use that pool,
  // and a child that has not exited is often waiting for those bytes.
  let outcome = Arc::new(Mutex::new(None::<Result<Collected, ()>>));
  let stored = Arc::clone(&outcome);
  let exited = Arc::clone(&shared);
  let listen = crate::event_loop::jobs::listen(move |scope| {
    exited.done.store(true, Ordering::SeqCst);
    OPEN.with(|open| open.borrow_mut().remove(&id));
    ABORTS.with(|table| table.borrow_mut().remove(&id));
    let outcome = lock(&outcome).take().unwrap_or(Err(()));
    let resolver = v8::Local::new(scope, &resolver);
    let value = outcome
      .ok()
      .and_then(|collected| result_value(scope, collected, !streamed));
    match value {
      Some(value) => {
        let _ = resolver.resolve(scope, value);
      }
      None => reject(scope, resolver, FAILED, false),
    }
  });
  shared.track(listen.id());
  let collect_shared = Arc::clone(&shared);
  let started = std::thread::Builder::new()
    .name("yuzuko-child-wait".to_string())
    .spawn(move || {
      let value =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
          collect(child, stdout_pipe, stderr_pipe, collect_shared)
        }));
      *lock(&stored) = Some(value.unwrap_or(Err(())));
      listen.notify();
    });
  if started.is_err() {
    return Err(OpError::type_(SPAWN_FAIL));
  }
  if let Some(signal) = request.signal.as_ref() {
    let object = v8::Local::new(scope, signal);
    // An aborted signal ends the process as soon as it exists, as in Deno.
    if crate::brand::signal_aborted(scope, object) {
      terminate_live(&shared);
    } else {
      match listen_abort(scope, signal, id) {
        Ok(algorithm) => ABORTS.with(|table| {
          let watch = (Arc::downgrade(&shared), algorithm);
          table.borrow_mut().insert(id, watch);
        }),
        Err(error) => {
          signal_live(&shared);
          return Err(error);
        }
      }
    }
  }
  if !streamed {
    return Ok(promise);
  }
  // Safety: `ChildProcess::install` cached this realm's template.
  let object = unsafe { wrap_instance(scope, ChildProcess { shared, pid }) };
  Ok(v8::Array::new_with_elements(scope, &[object.into(), promise]).into())
}

fn pipe_slot<T>(streamed: bool, pipe: Option<T>) -> (IoSlot<T>, Option<T>) {
  let piped = streamed && pipe.is_some();
  let (kept, collected) = if streamed { (pipe, None) } else { (None, pipe) };
  let slot = IoSlot {
    pipe: kept,
    piped,
    busy: false,
    eof: false,
    closed: false,
  };
  (slot, collected)
}

fn reject(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  message: &str,
  type_error: bool,
) {
  let Some(text) = v8::String::new(scope, message) else {
    return;
  };
  let error = if type_error {
    v8::Exception::type_error(scope, text)
  } else {
    v8::Exception::error(scope, text)
  };
  let _ = resolver.reject(scope, error);
}

/// `{ success, code, signal }`, and with `output` the collected bytes, `null`
/// for a stream that was not piped.
fn result_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  collected: Collected,
  output: bool,
) -> Option<v8::Local<'s, v8::Value>> {
  let object = v8::Object::new(scope);
  // A shell reports a signal as 128 plus its number, and so does Deno.
  let code = collected
    .code
    .unwrap_or_else(|| 128 + collected.signal.unwrap_or(0));
  let success = v8::Boolean::new(scope, collected.code == Some(0));
  set_value(scope, object, "success", success.into())?;
  let code = v8::Integer::new(scope, code);
  set_value(scope, object, "code", code.into())?;
  #[cfg(unix)]
  let name = collected
    .signal
    .and_then(crate::sys::signal_names::signal_name);
  #[cfg(not(unix))]
  let name: Option<&str> = None;
  let signal: v8::Local<v8::Value> = match name {
    Some(name) => v8::String::new(scope, name)?.into(),
    None => v8::null(scope).into(),
  };
  set_value(scope, object, "signal", signal)?;
  if output {
    for (name, bytes) in
      [("stdout", collected.stdout), ("stderr", collected.stderr)]
    {
      let value = match bytes {
        Some(bytes) => crate::js::uint8_array_value(scope, bytes)?,
        None => v8::null(scope).into(),
      };
      set_value(scope, object, name, value)?;
    }
  }
  Some(object.into())
}

fn set_value(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: v8::Local<v8::Value>,
) -> Option<()> {
  let key = v8::String::new(scope, name)?;
  object.create_data_property(scope, key.into(), value)?;
  Some(())
}

fn stdout_slot(shared: &Shared) -> &Mutex<IoSlot<ChildStdout>> {
  &shared.stdout
}

fn stderr_slot(shared: &Shared) -> &Mutex<IoSlot<ChildStderr>> {
  &shared.stderr
}

fn read_side<T>(
  scope: &mut v8::PinScope,
  shared: &Arc<Shared>,
  buffer: v8::Local<v8::Value>,
  slot_of: fn(&Shared) -> &Mutex<IoSlot<T>>,
  not_piped: &'static str,
) -> Result<Js, OpError>
where
  T: Read + Send + 'static,
{
  let (target, len) = classify(scope, buffer)?;
  let mut slot = lock(slot_of(shared));
  if !slot.piped {
    return Err(OpError::type_(not_piped));
  }
  if slot.busy {
    return Err(OpError::type_(READ_WAITING));
  }
  if len == 0 {
    drop(slot);
    return resolve_number(scope, 0.0, READ_FAIL);
  }
  if slot.eof {
    drop(slot);
    return resolve_null(scope, READ_FAIL);
  }
  let Some(pipe) = slot.pipe.take() else {
    slot.eof = true;
    drop(slot);
    return resolve_null(scope, READ_FAIL);
  };
  slot.busy = true;
  drop(slot);
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    let mut slot = lock(slot_of(shared));
    slot.pipe = Some(pipe);
    slot.busy = false;
    return Err(OpError::type_(READ_FAIL));
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  let resolver = v8::Global::new(scope, resolver);
  let shared = Arc::clone(shared);
  let tracked = Arc::clone(&shared);
  let job = crate::event_loop::jobs::spawn_job(
    move || {
      let mut pipe = pipe;
      let result = read_some(&mut pipe, len);
      ReadDone { pipe, result }
    },
    move |scope, done| {
      finish_read(scope, &shared, slot_of, done, target, resolver);
    },
  );
  tracked.track(job);
  Ok(Js(v8::Global::new(scope, promise_value)))
}

fn finish_read<T>(
  scope: &mut v8::PinScope,
  shared: &Shared,
  slot_of: fn(&Shared) -> &Mutex<IoSlot<T>>,
  done: Result<ReadDone<T>, ()>,
  target: Target,
  resolver: v8::Global<v8::PromiseResolver>,
) {
  let resolver = v8::Local::new(scope, &resolver);
  match done {
    Err(()) => {
      mark_eof(slot_of(shared));
      reject(scope, resolver, READ_FAIL, false);
    }
    Ok(done) => match done.result {
      Ok(None) => {
        mark_eof(slot_of(shared));
        drop(done.pipe);
        let _ = resolver.resolve(scope, v8::null(scope).into());
      }
      Ok(Some(bytes)) => {
        restore_reader(slot_of(shared), done.pipe);
        match write_target(scope, target, &bytes) {
          Ok(()) => {
            let count = v8::Number::new(scope, bytes.len() as f64);
            let _ = resolver.resolve(scope, count.into());
          }
          Err(()) => reject(scope, resolver, DETACHED, true),
        }
      }
      Err(()) => {
        restore_reader(slot_of(shared), done.pipe);
        reject(scope, resolver, READ_FAIL, false);
      }
    },
  }
}

fn mark_eof<T>(slot: &Mutex<IoSlot<T>>) {
  let mut slot = lock(slot);
  slot.busy = false;
  slot.eof = true;
  slot.pipe = None;
}

fn restore_reader<T>(slot: &Mutex<IoSlot<T>>, pipe: T) {
  let mut slot = lock(slot);
  slot.busy = false;
  slot.pipe = (!slot.closed).then_some(pipe);
}

fn read_some(pipe: &mut impl Read, len: usize) -> Result<Option<Vec<u8>>, ()> {
  let mut buf = vec![0u8; len];
  loop {
    match pipe.read(&mut buf) {
      Ok(0) => return Ok(None),
      Ok(count) => {
        buf.truncate(count);
        return Ok(Some(buf));
      }
      Err(error) if error.kind() == ErrorKind::Interrupted => continue,
      Err(_) => return Err(()),
    }
  }
}

fn write_stdin(
  scope: &mut v8::PinScope,
  shared: &Arc<Shared>,
  data: v8::Local<v8::Value>,
) -> Result<Js, OpError> {
  let bytes = copy_bytes(scope, data)?;
  let mut slot = lock(&shared.stdin);
  if !slot.piped {
    return Err(OpError::type_(STDIN_NOT_PIPED));
  }
  if slot.closed {
    return Err(OpError::type_(STDIN_CLOSED));
  }
  if slot.busy {
    return Err(OpError::type_(WRITE_WAITING));
  }
  if bytes.is_empty() {
    drop(slot);
    return resolve_number(scope, 0.0, WRITE_FAIL);
  }
  let Some(pipe) = slot.pipe.take() else {
    slot.closed = true;
    drop(slot);
    return Err(OpError::type_(STDIN_CLOSED));
  };
  slot.busy = true;
  drop(slot);
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    let mut slot = lock(&shared.stdin);
    slot.pipe = Some(pipe);
    slot.busy = false;
    return Err(OpError::type_(WRITE_FAIL));
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  let resolver = v8::Global::new(scope, resolver);
  let shared = Arc::clone(shared);
  let tracked = Arc::clone(&shared);
  let job = crate::event_loop::jobs::spawn_job(
    move || {
      let mut pipe = pipe;
      let result = write_all(&mut pipe, &bytes);
      WriteDone { pipe, result }
    },
    move |scope, done| finish_write(scope, &shared, done, resolver),
  );
  tracked.track(job);
  Ok(Js(v8::Global::new(scope, promise_value)))
}

fn finish_write(
  scope: &mut v8::PinScope,
  shared: &Shared,
  done: Result<WriteDone<ChildStdin>, ()>,
  resolver: v8::Global<v8::PromiseResolver>,
) {
  let resolver = v8::Local::new(scope, &resolver);
  match done {
    Err(()) => {
      abandon_stdin(shared);
      reject(scope, resolver, WRITE_FAIL, false);
    }
    Ok(done) => {
      restore_stdin(shared, done.pipe);
      match done.result {
        Ok(count) => {
          let count = v8::Number::new(scope, count as f64);
          let _ = resolver.resolve(scope, count.into());
        }
        Err(()) => reject(scope, resolver, WRITE_FAIL, false),
      }
    }
  }
}

fn restore_stdin(shared: &Shared, pipe: ChildStdin) {
  let mut slot = lock(&shared.stdin);
  slot.busy = false;
  if slot.closed {
    drop(pipe);
    slot.pipe = None;
  } else {
    slot.pipe = Some(pipe);
  }
}

fn abandon_stdin(shared: &Shared) {
  let mut slot = lock(&shared.stdin);
  slot.busy = false;
  slot.closed = true;
  slot.pipe = None;
}

fn write_all(pipe: &mut impl Write, bytes: &[u8]) -> Result<usize, ()> {
  let mut written = 0;
  while written < bytes.len() {
    match pipe.write(&bytes[written..]) {
      Ok(0) => return Ok(written),
      Ok(count) => written += count,
      Err(error) if error.kind() == ErrorKind::Interrupted => continue,
      Err(_) => {
        if written > 0 {
          return Ok(written);
        }
        return Err(());
      }
    }
  }
  Ok(written)
}

fn release_stdin(shared: &Shared) {
  let mut slot = lock(&shared.stdin);
  if !slot.piped || slot.closed {
    return;
  }
  slot.closed = true;
  if !slot.busy {
    slot.pipe.take();
  }
}

fn resolve_number(
  scope: &mut v8::PinScope,
  value: f64,
  fail: &'static str,
) -> Result<Js, OpError> {
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(OpError::type_(fail));
  };
  let number = v8::Number::new(scope, value);
  let _ = resolver.resolve(scope, number.into());
  Ok(js_promise(scope, resolver))
}

fn resolve_null(
  scope: &mut v8::PinScope,
  fail: &'static str,
) -> Result<Js, OpError> {
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(OpError::type_(fail));
  };
  let _ = resolver.resolve(scope, v8::null(scope).into());
  Ok(js_promise(scope, resolver))
}

fn js_promise(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
) -> Js {
  let promise = resolver.get_promise(scope);
  Js::new(scope, promise)
}

fn collect(
  mut child: StdChild,
  stdout: Option<ChildStdout>,
  stderr: Option<ChildStderr>,
  shared: Arc<Shared>,
) -> Result<Collected, ()> {
  let stdout_thread =
    match start_reader("yuzuko-child-stdout", stdout, Arc::clone(&shared)) {
      Ok(started) => started,
      Err(()) => return fail_child(child, &shared),
    };
  let stderr_thread =
    match start_reader("yuzuko-child-stderr", stderr, Arc::clone(&shared)) {
      Ok(started) => started,
      Err(()) => {
        signal_live(&shared);
        let _ = join_started(stdout_thread);
        return fail_child(child, &shared);
      }
    };
  let status = child.wait();
  *lock(&shared.live) = None;
  let stdout = join_started(stdout_thread);
  let stderr = join_started(stderr_thread);
  let status = status.map_err(|_| ())?;
  combine(status, stdout, stderr)
}

fn start_reader<R>(
  name: &str,
  pipe: Option<R>,
  shared: Arc<Shared>,
) -> Result<Started, ()>
where
  R: Read + Send + 'static,
{
  let Some(pipe) = pipe else {
    return Ok(Started::Empty);
  };
  let handle = std::thread::Builder::new()
    .name(name.to_string())
    .spawn(move || read_pipe(pipe, &shared))
    .map_err(|_| ())?;
  Ok(Started::Thread(handle))
}

fn join_started(started: Started) -> Result<Option<Vec<u8>>, ()> {
  match started {
    Started::Empty => Ok(None),
    Started::Thread(handle) => handle.join().map_err(|_| ())?.map(Some),
  }
}

fn fail_child(mut child: StdChild, shared: &Shared) -> Result<Collected, ()> {
  signal_live(shared);
  let _ = child.wait();
  *lock(&shared.live) = None;
  Err(())
}

fn combine(
  status: ExitStatus,
  stdout: Result<Option<Vec<u8>>, ()>,
  stderr: Result<Option<Vec<u8>>, ()>,
) -> Result<Collected, ()> {
  let (code, signal) = exit_parts(status);
  Ok(Collected {
    code,
    signal,
    stdout: stdout?,
    stderr: stderr?,
  })
}

fn read_pipe(mut pipe: impl Read, shared: &Shared) -> Result<Vec<u8>, ()> {
  let mut buf = Vec::new();
  if pipe.read_to_end(&mut buf).is_err() {
    signal_live(shared);
    return Err(());
  }
  Ok(buf)
}

fn exit_parts(status: ExitStatus) -> (Option<i32>, Option<i32>) {
  #[cfg(unix)]
  {
    use std::os::unix::process::ExitStatusExt;
    (status.code(), status.signal())
  }
  #[cfg(not(unix))]
  {
    (status.code(), None)
  }
}

fn signal_live(shared: &Shared) {
  let pid = *lock(&shared.live);
  let Some(pid) = pid else {
    return;
  };
  signal_pid(pid);
}

#[cfg(unix)]
fn signal_pid(pid: u32) {
  signal_pid_with(pid, libc::SIGKILL);
}

#[cfg(unix)]
fn signal_pid_with(pid: u32, signal: libc::c_int) {
  if pid == 0 {
    return;
  }
  unsafe {
    libc::kill(pid as i32, signal);
  }
}

#[cfg(windows)]
fn signal_pid(pid: u32) {
  if pid == 0 {
    return;
  }
  use windows_sys::Win32::Foundation::CloseHandle;
  use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_TERMINATE, TerminateProcess,
  };
  unsafe {
    let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
    if handle.is_null() {
      return;
    }
    let _ = TerminateProcess(handle, 1);
    let _ = CloseHandle(handle);
  }
}

/// [`signal_pid`] for a caller that reports a failure.
#[cfg(windows)]
fn terminate_process(pid: i32) -> std::io::Result<()> {
  use windows_sys::Win32::Foundation::CloseHandle;
  use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_TERMINATE, TerminateProcess,
  };
  // There are no process groups, which zero and a negative number name.
  let Ok(pid @ 1..) = u32::try_from(pid) else {
    return Err(std::io::ErrorKind::InvalidInput.into());
  };
  unsafe {
    let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
    if handle.is_null() {
      return Err(std::io::Error::last_os_error());
    }
    let ended = if TerminateProcess(handle, 1) == 0 {
      Err(std::io::Error::last_os_error())
    } else {
      Ok(())
    };
    let _ = CloseHandle(handle);
    ended
  }
}

#[cfg(not(any(unix, windows)))]
fn signal_pid(_pid: u32) {}

/// `SIGTERM`, the default of `kill` and what an abort sends.
fn terminate_live(shared: &Shared) {
  let pid = *lock(&shared.live);
  let Some(pid) = pid else {
    return;
  };
  #[cfg(unix)]
  signal_pid_with(pid, libc::SIGTERM);
  #[cfg(not(unix))]
  signal_pid(pid);
}

fn kill_child(
  scope: &mut v8::PinScope,
  shared: &Shared,
  signo: Option<v8::Local<v8::Value>>,
) -> Result<(), OpError> {
  if shared.done.load(Ordering::SeqCst) {
    return Err(OpError::type_(TERMINATED));
  }
  #[cfg(unix)]
  let signal = signal_argument(scope, signo)?;
  #[cfg(not(unix))]
  signal_argument(scope, signo)?;
  let pid = *lock(&shared.live);
  let Some(pid) = pid else {
    return Ok(());
  };
  #[cfg(unix)]
  signal_pid_with(pid, signal);
  #[cfg(not(unix))]
  signal_pid(pid);
  Ok(())
}

#[cfg(unix)]
type Signal = libc::c_int;
#[cfg(not(unix))]
type Signal = ();

/// The signal a `kill` names. It defaults to `SIGTERM`.
fn signal_argument(
  scope: &mut v8::PinScope,
  signo: Option<v8::Local<v8::Value>>,
) -> Result<Signal, OpError> {
  let value = signo.filter(|value| !value.is_undefined());
  let (name, number) = match value {
    None => (Some("SIGTERM".to_string()), None),
    Some(value) if value.is_number() => (None, value.integer_value(scope)),
    Some(value) => (
      Some(crate::js::require_string_primitive(
        scope,
        value,
        SIGNAL_TYPE,
      )?),
      None,
    ),
  };
  #[cfg(unix)]
  let signal = match (name.as_deref(), number) {
    (Some(name), _) => crate::sys::signal_names::sendable_signal(name),
    (None, number) => number
      .and_then(|number| libc::c_int::try_from(number).ok())
      .filter(|number| {
        crate::sys::signal_names::signal_name(*number)
          .and_then(crate::sys::signal_names::sendable_signal)
          .is_some()
      }),
  }
  .ok_or_else(|| OpError::type_(KILL_UNKNOWN))?;
  // A name no system has is a mistake, not a missing feature.
  #[cfg(not(unix))]
  if let Some(name) = name.as_deref()
    && !POSIX_SIGNALS.contains(&name)
  {
    return Err(OpError::type_(KILL_UNKNOWN));
  }
  #[cfg(not(unix))]
  if !matches!(name.as_deref(), Some("SIGKILL" | "SIGTERM"))
    && !matches!(number, Some(9 | 15))
  {
    return Err(crate::errors::exception(
      scope,
      "NotSupported",
      WINDOWS_CHILD,
    ));
  }
  #[cfg(not(unix))]
  let signal = ();
  Ok(signal)
}

/// `Yuzuko.kill(pid, signo)`. It can reach any process, so it needs `run` as
/// a whole, as in Deno.
fn kill_process(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  if let Err(error) = kill_pid(scope, &args) {
    crate::op::OpException::throw(error, scope);
  }
}

fn kill_pid(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let pid = args.get(0);
  let pid = pid
    .is_int32()
    .then(|| pid.int32_value(scope))
    .flatten()
    .ok_or_else(|| OpError::type_("The pid must be an integer."))?;
  #[cfg(unix)]
  let signal = signal_argument(scope, Some(args.get(1)))?;
  #[cfg(not(unix))]
  signal_argument(scope, Some(args.get(1)))?;
  crate::permissions::check_run_all()?;
  #[cfg(unix)]
  if unsafe { libc::kill(pid, signal) } != 0 {
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
      return Err(crate::errors::exception(
        scope,
        "NotFound",
        "The process was not found.",
      ));
    }
    return Err(crate::errors::io_exception_message(
      scope,
      &error,
      "The process could not be signalled.",
    ));
  }
  #[cfg(windows)]
  if let Err(error) = terminate_process(pid) {
    // Windows reports a process that does not exist as a bad parameter.
    const ERROR_INVALID_PARAMETER: i32 = 87;
    if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER) {
      return Err(crate::errors::exception(
        scope,
        "NotFound",
        "The process was not found.",
      ));
    }
    return Err(crate::errors::io_exception_message(
      scope,
      &error,
      "The process could not be signalled.",
    ));
  }
  Ok(())
}

/// Returns the algorithm. The signal holds it weakly, so it runs only while
/// the caller keeps it.
fn listen_abort(
  scope: &mut v8::PinScope,
  signal: &v8::Global<v8::Object>,
  id: u64,
) -> Result<v8::Global<v8::Function>, OpError> {
  let Ok(bits) = usize::try_from(id) else {
    return Err(OpError::type_(SIGNAL_ABORT));
  };
  let object = v8::Local::new(scope, signal);
  let data = v8::External::new(scope, bits as *mut std::ffi::c_void);
  let Ok(function) = crate::op::try_build(
    scope,
    v8::Function::builder(abort_child)
      .data(data.into())
      .constructor_behavior(v8::ConstructorBehavior::Throw),
  ) else {
    return Err(OpError::type_(SIGNAL_ABORT));
  };
  if !crate::brand::add_abort_algorithm(scope, object, function) {
    return Err(OpError::type_(SIGNAL_ABORT));
  }
  Ok(v8::Global::new(scope, function))
}

fn abort_child(
  _scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let data = args.data();
  let Ok(external) = v8::Local::<v8::External>::try_from(data) else {
    return;
  };
  let id = external.value() as usize as u64;
  let shared = ABORTS.with(|table| {
    table
      .borrow()
      .get(&id)
      .and_then(|(shared, _)| shared.upgrade())
  });
  if let Some(shared) = shared {
    terminate_live(&shared);
  }
}

fn read_options(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  start: Start,
) -> Result<SpawnRequest, OpError> {
  let (input, output) = match start {
    Start::Spawn => (StdioMode::Inherit, StdioMode::Inherit),
    Start::Output | Start::OutputSync => (StdioMode::Null, StdioMode::Piped),
  };
  if value.is_null_or_undefined() {
    return Ok(SpawnRequest {
      args: Vec::new(),
      stdin: input,
      stdout: output,
      stderr: output,
      env: Vec::new(),
      cwd: None,
      clear_env: false,
      #[cfg(unix)]
      uid: None,
      #[cfg(unix)]
      gid: None,
      signal: None,
      detached: false,
      #[cfg(windows)]
      windows_raw_arguments: false,
    });
  }
  if !value.is_object() || value.is_array() {
    return Err(OpError::type_(OPTIONS));
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(OPTIONS));
  };
  let args = read_args_field(scope, object)?;
  let stdin = read_mode(scope, object, "stdin", input)?;
  if start != Start::Spawn && stdin == StdioMode::Piped {
    return Err(OpError::type_(OUTPUT_STDIN));
  }
  let stdout = read_mode(scope, object, "stdout", output)?;
  let stderr = read_mode(scope, object, "stderr", output)?;
  let env = read_env(scope, object)?;
  let cwd = read_cwd_field(scope, object)?;
  let clear_env = read_bool(scope, object, "clearEnv")?;
  let detached = read_bool(scope, object, "detached")?;
  let windows_raw_arguments = read_bool(scope, object, "windowsRawArguments")?;
  #[cfg(not(windows))]
  let _ = windows_raw_arguments;
  let uid = read_id(scope, object, "uid", UID)?;
  let gid = read_id(scope, object, "gid", GID)?;
  // Reading them still throws where an id cannot be set.
  #[cfg(not(unix))]
  let _ = (uid, gid);
  // `outputSync` blocks, so nothing could abort it.
  let signal = match start {
    Start::OutputSync => None,
    Start::Spawn | Start::Output => read_abort(scope, object)?,
  };
  Ok(SpawnRequest {
    args,
    stdin,
    stdout,
    stderr,
    env,
    cwd,
    clear_env,
    #[cfg(unix)]
    uid,
    #[cfg(unix)]
    gid,
    signal,
    detached,
    #[cfg(windows)]
    windows_raw_arguments,
  })
}

fn read_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<bool, OpError> {
  let Some(field) = read_field(scope, object, name)? else {
    return Ok(false);
  };
  if field.is_null_or_undefined() {
    return Ok(false);
  }
  if !field.is_boolean() {
    return Err(OpError::type_(BOOLEAN));
  }
  Ok(field.is_true())
}

fn read_id(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  message: &'static str,
) -> Result<Option<u32>, OpError> {
  let Some(field) = read_field(scope, object, name)? else {
    return Ok(None);
  };
  if field.is_null_or_undefined() {
    return Ok(None);
  }
  if !field.is_number() {
    return Err(OpError::type_(message));
  }
  let Some(number) = field.number_value(scope) else {
    return Err(OpError::type_(message));
  };
  if !number.is_finite()
    || number.fract() != 0.0
    || !(0.0..=4_294_967_295.0).contains(&number)
  {
    return Err(OpError::type_(message));
  }
  #[cfg(windows)]
  {
    Err(crate::errors::exception(scope, "NotSupported", WINDOWS_ID))
  }
  #[cfg(not(windows))]
  {
    Ok(Some(number as u32))
  }
}

fn read_abort(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<v8::Global<v8::Object>>, OpError> {
  let Some(field) = read_field(scope, object, "signal")? else {
    return Ok(None);
  };
  if field.is_null_or_undefined() {
    return Ok(None);
  }
  if !crate::brand::has(scope, field, "AbortSignal") {
    return Err(OpError::type_(SIGNAL_ABORT));
  }
  let Ok(signal) = v8::Local::<v8::Object>::try_from(field) else {
    return Err(OpError::type_(SIGNAL_ABORT));
  };
  Ok(Some(v8::Global::new(scope, signal)))
}

fn read_args_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<String>, OpError> {
  let Some(field) = read_field(scope, object, "args")? else {
    return Ok(Vec::new());
  };
  if field.is_null_or_undefined() {
    return Ok(Vec::new());
  }
  let Ok(array) = v8::Local::<v8::Array>::try_from(field) else {
    return Err(OpError::type_(ARGS));
  };
  let length = array.length();
  if length > MAX_ARGS {
    return Err(OpError::type_(TOO_MANY));
  }
  let mut args = Vec::with_capacity(length as usize);
  for index in 0..length {
    let element = crate::js::array_element(scope, array, index, OPTIONS_READ)?;
    let text = crate::js::require_string_primitive(scope, element, ARGS)?;
    if text.contains('\0') {
      return Err(OpError::type_(NUL));
    }
    args.push(text);
  }
  Ok(args)
}

fn read_mode(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  default: StdioMode,
) -> Result<StdioMode, OpError> {
  let Some(field) = read_field(scope, object, name)? else {
    return Ok(default);
  };
  if field.is_null_or_undefined() {
    return Ok(default);
  }
  let text = crate::js::require_string_primitive(scope, field, STREAM_MODE)?;
  match text.as_str() {
    "null" => Ok(StdioMode::Null),
    "inherit" => Ok(StdioMode::Inherit),
    "piped" => Ok(StdioMode::Piped),
    _ => Err(OpError::type_(STREAM_MODE)),
  }
}

fn read_env(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<EnvChange>, OpError> {
  let Some(field) = read_field(scope, object, "env")? else {
    return Ok(Vec::new());
  };
  if field.is_null_or_undefined() {
    return Ok(Vec::new());
  }
  if !field.is_object() || field.is_array() {
    return Err(OpError::type_(ENV_TYPE));
  }
  let Ok(env) = v8::Local::<v8::Object>::try_from(field) else {
    return Err(OpError::type_(ENV_TYPE));
  };
  let names = own_names(scope, env)?;
  let mut changes = Vec::with_capacity(names.len());
  for name in names {
    if name.is_empty() {
      return Err(OpError::type_(NAME_EMPTY));
    }
    if name.as_bytes().contains(&b'=') || name.as_bytes().contains(&0) {
      return Err(OpError::type_(NAME_RESERVED));
    }
    let Some(value) = read_field(scope, env, &name)? else {
      return Err(OpError::type_(OPTIONS_READ));
    };
    if !value.is_string() {
      return Err(OpError::type_(VALUE_TYPE));
    }
    let text = crate::js::require_string_primitive(scope, value, VALUE_TYPE)?;
    if text.as_bytes().contains(&0) {
      return Err(OpError::type_(VALUE_NUL));
    }
    changes.push(EnvChange { name, value: text });
  }
  Ok(changes)
}

fn apply_env(
  command: &mut Command,
  env: &[EnvChange],
  inherited: Vec<(std::ffi::OsString, std::ffi::OsString)>,
) {
  command.env_clear().envs(inherited);
  for change in env {
    command.env(&change.name, &change.value);
  }
}

fn read_cwd_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<PathBuf>, OpError> {
  let Some(field) = read_field(scope, object, "cwd")? else {
    return Ok(None);
  };
  parse_cwd(scope, field)
}

fn parse_cwd(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Option<PathBuf>, OpError> {
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  if value.is_string() {
    let text = crate::js::require_string_primitive(scope, value, PATH_TYPE)?;
    if text.is_empty() {
      return Ok(None);
    }
    if text.as_bytes().contains(&0) {
      return Err(OpError::type_(PATH_NUL));
    }
    return Ok(Some(PathBuf::from(text)));
  }
  if crate::js::is_url(scope, value) {
    let object = v8::Local::<v8::Object>::try_from(value)
      .map_err(|_| OpError::type_(PATH_URL))?;
    let href = crate::js::url_href(scope, object)
      .ok_or_else(|| OpError::type_(PATH_URL))?;
    let url = url::Url::parse(&href).map_err(|_| OpError::type_(PATH_URL))?;
    if url.scheme() != "file" {
      return Err(OpError::type_(PATH_SCHEME));
    }
    let path = url.to_file_path().map_err(|_| OpError::type_(PATH_FILE))?;
    if path.as_os_str().as_encoded_bytes().contains(&0) {
      return Err(OpError::type_(PATH_NUL));
    }
    if path.as_os_str().is_empty() {
      return Ok(None);
    }
    return Ok(Some(path));
  }
  Err(OpError::type_(PATH_TYPE))
}

fn ensure_directory(
  scope: &mut v8::PinScope,
  path: &Path,
) -> Result<(), OpError> {
  match std::fs::metadata(path) {
    Ok(info) if info.is_dir() => Ok(()),
    Ok(_) => Err(crate::errors::exception(scope, "NotADirectory", DIR_KIND)),
    Err(error) => {
      let message = match error.kind() {
        ErrorKind::NotFound => DIR_MISSING,
        ErrorKind::NotADirectory => DIR_KIND,
        _ => SPAWN_FAIL,
      };
      Err(crate::errors::io_exception_message(scope, &error, message))
    }
  }
}

fn own_names(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<String>, OpError> {
  let names = crate::js::own_enumerable_names(scope, object, OPTIONS_READ)?;
  let length = names.length();
  let mut keys = Vec::with_capacity(length as usize);
  for index in 0..length {
    let value = crate::js::array_element(scope, names, index, OPTIONS_READ)?;
    keys.push(crate::js::require_string_primitive(
      scope, value, NAME_TYPE,
    )?);
  }
  Ok(keys)
}

fn classify(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(Target, usize), OpError> {
  if let Ok(buffer) = v8::Local::<v8::SharedArrayBuffer>::try_from(value) {
    let length = buffer.byte_length();
    if length > MAX_BUFFER {
      return Err(OpError::type_(BUFFER_TOO_LARGE));
    }
    return Ok((Target::Shared(v8::Global::new(scope, buffer)), length));
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    if view
      .buffer(scope)
      .is_none_or(|buffer| buffer.was_detached())
    {
      return Err(OpError::type_(DETACHED));
    }
    let length = view.byte_length();
    if length > MAX_BUFFER {
      return Err(OpError::type_(BUFFER_TOO_LARGE));
    }
    return Ok((Target::View(v8::Global::new(scope, view)), length));
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    if buffer.was_detached() {
      return Err(OpError::type_(DETACHED));
    }
    let length = buffer.byte_length();
    if length > MAX_BUFFER {
      return Err(OpError::type_(BUFFER_TOO_LARGE));
    }
    return Ok((Target::Buffer(v8::Global::new(scope, buffer)), length));
  }
  Err(OpError::type_(DATA))
}

fn copy_bytes(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  let mut limits =
    crate::js::BufferCopy::strict(MAX_BUFFER, BUFFER_TOO_LARGE, DETACHED, DATA);
  limits.missing_view_buffer = crate::js::MissingViewBuffer::Detached;
  crate::js::copy_buffer_source(scope, value, limits)
}

fn write_target(
  scope: &mut v8::PinScope,
  target: Target,
  bytes: &[u8],
) -> Result<(), ()> {
  match target {
    Target::View(global) => {
      let view = v8::Local::new(scope, &global);
      if view
        .buffer(scope)
        .is_none_or(|buffer| buffer.was_detached())
        || view.byte_length() < bytes.len()
      {
        return Err(());
      }
      if bytes.is_empty() {
        return Ok(());
      }
      let data = view.data();
      if data.is_null() {
        return Err(());
      }
      // Safety: `bytes` fits the view. `data()` includes the byte offset,
      // and `view` keeps the store alive for this copy.
      unsafe {
        std::ptr::copy_nonoverlapping(
          bytes.as_ptr(),
          data.cast::<u8>(),
          bytes.len(),
        );
      }
      Ok(())
    }
    Target::Buffer(global) => {
      let buffer = v8::Local::new(scope, &global);
      write_memory(
        buffer.was_detached(),
        buffer.byte_length(),
        buffer.data().map(std::ptr::NonNull::as_ptr),
        bytes,
      )
    }
    Target::Shared(global) => {
      let buffer = v8::Local::new(scope, &global);
      let store = buffer.get_backing_store();
      write_memory(
        false,
        buffer.byte_length(),
        store.data().map(std::ptr::NonNull::as_ptr),
        bytes,
      )
    }
  }
}

fn write_memory(
  detached: bool,
  length: usize,
  data: Option<*mut std::ffi::c_void>,
  bytes: &[u8],
) -> Result<(), ()> {
  if detached || length < bytes.len() {
    return Err(());
  }
  if bytes.is_empty() {
    return Ok(());
  }
  let Some(data) = data else {
    return Err(());
  };
  // Safety: `bytes` fits `length`, and the caller keeps the store alive.
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      data.cast::<u8>(),
      bytes.len(),
    );
  }
  Ok(())
}

fn read_field<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  crate::js::read_field(scope, object, name, OPTIONS_READ)
}

use crate::js::relocate_constructor as move_constructor;

fn install_script(scope: &mut v8::PinScope) {
  let source = v8::String::new(scope, SCRIPT).expect("child script");
  let script = v8::Script::compile(scope, source, None).expect("child script");
  let value = script.run(scope).expect("child script");
  let function =
    v8::Local::<v8::Function>::try_from(value).expect("child script");
  let yuzuko = crate::namespace(scope, "Yuzuko");
  let arguments = [
    yuzuko.into(),
    host_function(scope, spawn_callback).into(),
    host_function(scope, output_callback).into(),
    host_function(scope, output_sync_callback).into(),
    host_function(scope, require_child).into(),
    host_function(scope, close_read).into(),
    host_function(scope, decode_utf8).into(),
  ];
  let receiver = v8::undefined(scope);
  if function.call(scope, receiver.into(), &arguments).is_none() {
    panic!("child script");
  }
}

fn host_function<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
) -> v8::Local<'s, v8::Function> {
  crate::op::build(scope, |_| {
    v8::Function::builder(callback)
      .constructor_behavior(v8::ConstructorBehavior::Throw)
  })
}

fn decode_utf8(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(args.get(0)) else {
    return;
  };
  let mut bytes = vec![0u8; view.byte_length()];
  view.copy_contents(&mut bytes);
  let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
  match v8::String::new(scope, &String::from_utf8_lossy(bytes)) {
    Some(text) => ret.set(text.into()),
    None => OpException::throw(OpError::range("The text is too long."), scope),
  }
}

/// Closes the host end of a canceled `stdout` or `stderr`. The receiver is the
/// `ChildProcess` that the stream's getter checked.
fn close_read(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return;
  };
  // The value is the child that the stream was made for.
  let Some(child) =
    (unsafe { crate::op::host_ref::<ChildProcess>(scope, object) })
  else {
    return;
  };
  let shared = &child.get().shared;
  if args.get(1).is_true() {
    close_slot(&shared.stderr);
  } else {
    close_slot(&shared.stdout);
  }
}

/// A read in flight holds the pipe, and drops it when it returns.
fn close_slot<T>(slot: &Mutex<IoSlot<T>>) {
  let mut slot = lock(slot);
  slot.closed = true;
  slot.eof = true;
  slot.pipe = None;
}

/// The private stamped when `ChildProcess` is wrapped. A null prototype still matches.
fn require_child(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let value = args.get(0);
  if !crate::brand::of::<ChildProcess>(scope, value) {
    OpException::throw(OpError::type_("illegal invocation"), scope);
    return;
  }
  ret.set(value);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// `Command`, and the stream half of `ChildProcess`, stay in JavaScript so
/// this crate does not depend on the stream implementation. The script closes
/// over what it uses while the realm is still pristine. `requireChild` checks
/// the host private. A pull reads at most 16384 bytes.
const SCRIPT: &str = r#"(function (yuzuko, hostSpawn, hostOutput, hostOutputSync, requireChild, closeRead, decode) {
  "use strict";
  const reflectApply = Reflect.apply;
  const defineProperty = Object.defineProperty;
  const getDescriptor = Object.getOwnPropertyDescriptor;
  const objectCreate = Object.create;
  const TypeErrorCtor = TypeError;
  const Uint8ArrayCtor = Uint8Array;
  const jsonParse = JSON.parse;
  const typedArrayPrototype = Object.getPrototypeOf(Uint8ArrayCtor.prototype);
  const typedArrayTag = getDescriptor(typedArrayPrototype, Symbol.toStringTag).get;
  const typedBuffer = getDescriptor(typedArrayPrototype, "buffer").get;
  const typedByteOffset = getDescriptor(typedArrayPrototype, "byteOffset").get;
  const typedByteLength = getDescriptor(typedArrayPrototype, "byteLength").get;
  const typedSet = typedArrayPrototype.set;
  const dataViewPrototype = DataView.prototype;
  const dataViewBuffer = getDescriptor(dataViewPrototype, "buffer").get;
  const dataViewByteOffset = getDescriptor(dataViewPrototype, "byteOffset").get;
  const dataViewByteLength = getDescriptor(dataViewPrototype, "byteLength").get;
  const isView = ArrayBuffer.isView;
  const arrayBufferByteLength = getDescriptor(ArrayBuffer.prototype, "byteLength").get;
  const sharedByteLength = getDescriptor(SharedArrayBuffer.prototype, "byteLength").get;
  // A realm built from this crate alone has no streams, and then only the
  // getters below would need them.
  const ReadableStreamCtor = globalThis.ReadableStream;
  const WritableStreamCtor = globalThis.WritableStream;
  const hasStreams = typeof ReadableStreamBYOBRequest === "function";
  const readablePrototype = hasStreams ? ReadableStreamCtor.prototype : null;
  const getReader = hasStreams ? readablePrototype.getReader : null;
  const lockedGet = hasStreams ? getDescriptor(readablePrototype, "locked").get : null;
  const read = hasStreams ? ReadableStreamDefaultReader.prototype.read : null;
  const controllerPrototype = hasStreams ? ReadableByteStreamController.prototype : null;
  const enqueue = hasStreams ? controllerPrototype.enqueue : null;
  const closeController = hasStreams ? controllerPrototype.close : null;
  const byobRequestGet = hasStreams ? getDescriptor(controllerPrototype, "byobRequest").get : null;
  const respond = hasStreams ? ReadableStreamBYOBRequest.prototype.respond : null;
  const weakGet = WeakMap.prototype.get;
  const weakSet = WeakMap.prototype.set;

  const ChildProcess = yuzuko.ChildProcess;
  const proto = ChildProcess.prototype;
  function take(name) {
    const descriptor = getDescriptor(proto, name);
    delete proto[name];
    return descriptor.value ?? descriptor.get;
  }
  const readStdout = take("readStdout");
  const readStderr = take("readStderr");
  const writeStdin = take("writeStdin");
  const closeStdin = take("closeStdin");
  const stdinPiped = take("stdinPiped");
  const stdoutPiped = take("stdoutPiped");
  const stderrPiped = take("stderrPiped");
  const kill = proto.kill;
  const statuses = new WeakMap();
  const stdinStreams = new WeakMap();
  const stdoutStreams = new WeakMap();
  const stderrStreams = new WeakMap();

  function notPiped(name) {
    return new TypeErrorCtor("Cannot get '" + name + "': '" + name + "' is not piped");
  }

  async function collect(stream) {
    const reader = reflectApply(getReader, stream, []);
    const chunks = objectCreate(null);
    let count = 0;
    let length = 0;
    for (;;) {
      const result = await reflectApply(read, reader, []);
      if (result.done) break;
      chunks[count++] = result.value;
      length += reflectApply(typedByteLength, result.value, []);
    }
    const bytes = new Uint8ArrayCtor(length);
    let offset = 0;
    for (let index = 0; index < count; index++) {
      reflectApply(typedSet, bytes, [chunks[index], offset]);
      offset += reflectApply(typedByteLength, chunks[index], []);
    }
    return bytes;
  }

  const SubprocessReadableStream = hasStreams && class SubprocessReadableStream extends ReadableStreamCtor {
    async arrayBuffer() {
      return reflectApply(typedBuffer, await collect(this), []);
    }
    async bytes() {
      return await collect(this);
    }
    async json() {
      return jsonParse(decode(await collect(this)));
    }
    async text() {
      return decode(await collect(this));
    }
  };

  function viewBytes(chunk, bufferGet, offsetGet, lengthGet) {
    return new Uint8ArrayCtor(
      reflectApply(bufferGet, chunk, []),
      reflectApply(offsetGet, chunk, []),
      reflectApply(lengthGet, chunk, []),
    );
  }

  // A throw means this getter does not accept the receiver.
  function readsLength(getter, chunk) {
    try {
      reflectApply(getter, chunk, []);
      return true;
    } catch {
      return false;
    }
  }

  // The name reads `[[TypedArrayName]]`. `undefined` or a throw is not a
  // typed array. `isView` is then a DataView. A buffer is the captured
  // `byteLength` getter.
  function bytesOf(chunk) {
    let name;
    try {
      name = reflectApply(typedArrayTag, chunk, []);
    } catch {
      name = undefined;
    }
    if (name === "Uint8Array") {
      return chunk;
    }
    if (typeof name === "string") {
      return viewBytes(chunk, typedBuffer, typedByteOffset, typedByteLength);
    }
    if (reflectApply(isView, undefined, [chunk]) === true) {
      return viewBytes(chunk, dataViewBuffer, dataViewByteOffset, dataViewByteLength);
    }
    if (
      readsLength(arrayBufferByteLength, chunk)
      || readsLength(sharedByteLength, chunk)
    ) {
      return new Uint8ArrayCtor(chunk);
    }
    throw new TypeErrorCtor("The data must be a BufferSource.");
  }

  function bytesAt(view, start, end) {
    const buffer = reflectApply(typedBuffer, view, []);
    const offset = reflectApply(typedByteOffset, view, []);
    const length = reflectApply(typedByteLength, view, []);
    const to = end === undefined ? length : end;
    return new Uint8ArrayCtor(buffer, offset + start, to - start);
  }

  function writableSource(write, close, abort) {
    const source = objectCreate(null);
    source.write = write;
    source.close = close;
    source.abort = abort;
    return source;
  }

  function define(name, get) {
    defineProperty(proto, name, { enumerable: true, configurable: true, get });
  }

  function readableOf(self, name, piped, readSide, streams, isStderr) {
    if (!reflectApply(piped, self, [])) {
      throw notPiped(name);
    }
    const existing = reflectApply(weakGet, streams, [self]);
    if (existing) {
      return existing;
    }
    const source = objectCreate(null);
    source.type = "bytes";
    source.pull = async function pull(controller) {
      const buffer = new Uint8ArrayCtor(16384);
      const n = await reflectApply(readSide, self, [buffer]);
      if (n === null) {
        reflectApply(closeController, controller, []);
        const request = reflectApply(byobRequestGet, controller, []);
        if (request !== null) reflectApply(respond, request, [0]);
        return;
      }
      if (n !== 0) {
        reflectApply(enqueue, controller, [bytesAt(buffer, 0, n)]);
      }
    };
    source.cancel = function cancel() {
      reflectApply(closeRead, undefined, [self, isStderr]);
    };
    const stream = new SubprocessReadableStream(source);
    reflectApply(weakSet, streams, [self, stream]);
    return stream;
  }

  define("stdout", function stdout() {
    return readableOf(requireChild(this), "stdout", stdoutPiped, readStdout, stdoutStreams, false);
  });
  define("stderr", function stderr() {
    return readableOf(requireChild(this), "stderr", stderrPiped, readStderr, stderrStreams, true);
  });
  define("stdin", function stdin() {
    const self = requireChild(this);
    if (!reflectApply(stdinPiped, self, [])) {
      throw notPiped("stdin");
    }
    const existing = reflectApply(weakGet, stdinStreams, [self]);
    if (existing) {
      return existing;
    }
    const stream = new WritableStreamCtor(writableSource(async function write(chunk) {
      try {
        const view = bytesOf(chunk);
        let offset = 0;
        const length = reflectApply(typedByteLength, view, []);
        while (offset < length) {
          const slice = offset === 0 ? view : bytesAt(view, offset);
          const wrote = await reflectApply(writeStdin, self, [slice]);
          if (wrote === 0) {
            throw new TypeErrorCtor("The write wrote no bytes.");
          }
          offset += wrote;
        }
      } catch (error) {
        // The stream is errored, so nothing else can close the pipe.
        try {
          reflectApply(closeStdin, self, []);
        } catch {}
        throw error;
      }
    }, function close() {
      reflectApply(closeStdin, self, []);
    }, function abort() {
      // `closeStdin` may have closed it already.
      try {
        reflectApply(closeStdin, self, []);
      } catch {}
    }));
    reflectApply(weakSet, stdinStreams, [self, stream]);
    return stream;
  });
  define("status", function status() {
    return reflectApply(weakGet, statuses, [requireChild(this)]);
  });

  function outputOf(raw) {
    const stdout = raw.stdout;
    const stderr = raw.stderr;
    return {
      success: raw.success,
      code: raw.code,
      signal: raw.signal,
      get stdout() {
        if (stdout === null) throw notPiped("stdout");
        return stdout;
      },
      get stderr() {
        if (stderr === null) throw notPiped("stderr");
        return stderr;
      },
    };
  }

  async function settled(promise) {
    return outputOf(await promise);
  }

  // The streams that are piped, read while the exit is awaited.
  async function collectOutput(status, stdout, stderr) {
    const first = stdout === null ? null : collect(stdout);
    const second = stderr === null ? null : collect(stderr);
    const exit = await status;
    return outputOf({
      success: exit.success,
      code: exit.code,
      signal: exit.signal,
      stdout: await first,
      stderr: await second,
    });
  }

  const methods = {
    async output() {
      const self = requireChild(this);
      const stdout = reflectApply(stdoutPiped, self, [])
        ? readableOf(self, "stdout", stdoutPiped, readStdout, stdoutStreams, false)
        : null;
      const stderr = reflectApply(stderrPiped, self, [])
        ? readableOf(self, "stderr", stderrPiped, readStderr, stderrStreams, true)
        : null;
      if (stdout !== null && reflectApply(lockedGet, stdout, [])) {
        throw new TypeErrorCtor("Cannot collect output: 'stdout' is locked");
      }
      if (stderr !== null && reflectApply(lockedGet, stderr, [])) {
        throw new TypeErrorCtor("Cannot collect output: 'stderr' is locked");
      }
      return await collectOutput(reflectApply(weakGet, statuses, [self]), stdout, stderr);
    },
    async [Symbol.asyncDispose]() {
      const self = requireChild(this);
      try {
        reflectApply(kill, self, ["SIGTERM"]);
      } catch {
        // The process has already ended.
      }
      await reflectApply(weakGet, statuses, [self]);
    },
  };
  for (const key of [ "output", Symbol.asyncDispose ]) {
    defineProperty(proto, key, { writable: true, configurable: true, value: methods[key] });
  }

  class Command {
    #command;
    #options;
    constructor(command, options = undefined) {
      if (arguments.length === 0) {
        throw new TypeErrorCtor("Not enough arguments");
      }
      this.#command = command;
      this.#options = options;
    }
    spawn() {
      const started = hostSpawn(this.#command, this.#options);
      const child = started[0];
      reflectApply(weakSet, statuses, [child, started[1]]);
      return child;
    }
    output() {
      return settled(hostOutput(this.#command, this.#options));
    }
    outputSync() {
      return outputOf(hostOutputSync(this.#command, this.#options));
    }
  }
  defineProperty(yuzuko, "Command", { writable: true, configurable: true, value: Command });
})"#;

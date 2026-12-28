//! Optional `Yuzuko` child processes.
//!
//! The `child` feature installs `spawn` and `Child` on the main realm and on
//! a dedicated worker. The operating-system process is created on the caller
//! thread. Collected output and piped reads and writes use the host pool.
//! Waiting for the child to exit uses its own thread, so a full pool of
//! children that are blocked on standard input does not stop the writes that
//! would let them exit. Promises settle on that realm's event loop.
//!
//! A pipe that fills, or a piped standard input left open while the child
//! reads until the end, blocks the child. `status` and `output` then wait
//! until the caller reads, closes standard input, or kills the process.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{
  Child as StdChild, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus,
  Stdio,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use yuzuko_macros::op;

use crate::op::{Js, OpError, OpException, wrap_instance};

const MAX_OUTPUT: usize = 1_048_576;
const MAX_ARGS: u32 = 4096;
const MAX_BUFFER: usize = 2_147_483_647;

const ARITY: &str = "Not enough arguments";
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
const TOO_LARGE: &str = "The child output is too large.";
const NOT_COLLECTED: &str = "The child output is not collected.";
const STDIN_MODE: &str =
  "The standard input must be \"null\", \"inherit\", or \"piped\".";
const STREAM_MODE: &str = "The standard stream must be \"null\", \"inherit\", \"piped\", or \"collect\".";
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
const VALUE_TYPE: &str = "The value must be a string or null.";
const VALUE_NUL: &str = "The value must not contain NUL.";
const PATH_TYPE: &str = "The path must be a string or a file URL.";
const PATH_SCHEME: &str = "The URL scheme must be file.";
const PATH_URL: &str = "The URL is invalid.";
const PATH_FILE: &str = "The file URL is invalid.";
const PATH_NUL: &str = "The path must not contain NUL.";
const DIR_MISSING: &str = "The directory was not found.";
const DIR_KIND: &str = "The path is not a directory.";
const CLEAR_ENV: &str = "clearEnv must be a boolean.";
const UID: &str = "The user id must be an integer from 0 through 4294967295.";
const GID: &str = "The group id must be an integer from 0 through 4294967295.";
const SIGNAL_ABORT: &str = "The signal must be an AbortSignal.";
const ALREADY_ABORTED: &str = "The signal has already been aborted.";
const KILL_SIGNAL: &str = "The signal must be a string.";
#[cfg(unix)]
const KILL_UNKNOWN: &str = "The signal is not supported.";
#[cfg_attr(not(windows), allow(dead_code))]
const WINDOWS_CHILD: &str = "Windows cannot signal a child with this signal.";
#[cfg_attr(not(windows), allow(dead_code))]
const WINDOWS_ID: &str = "Windows cannot set a user or group id.";

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A spawned child and the abort algorithm its signal holds weakly.
type AbortWatch = (Weak<Shared>, v8::Global<v8::Function>);

thread_local! {
  static PENDING: RefCell<HashMap<u64, Pending>> =
    RefCell::new(HashMap::new());
  static OPEN: RefCell<HashMap<u64, Weak<Shared>>> = RefCell::new(HashMap::new());
  static ABORTS: RefCell<HashMap<u64, AbortWatch>> =
    RefCell::new(HashMap::new());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StdioMode {
  Null,
  Inherit,
  Piped,
  Collect,
}

impl StdioMode {
  fn name(self) -> &'static str {
    match self {
      Self::Null => "null",
      Self::Inherit => "inherit",
      Self::Piped => "piped",
      Self::Collect => "collect",
    }
  }

  fn as_stdio(self) -> Stdio {
    match self {
      Self::Null => Stdio::null(),
      Self::Inherit => Stdio::inherit(),
      Self::Piped | Self::Collect => Stdio::piped(),
    }
  }
}

struct IoSlot<T> {
  pipe: Option<T>,
  piped: bool,
  busy: bool,
  eof: bool,
  closed: bool,
}

struct Pending {
  result: Option<Result<Collected, OutputError>>,
  output_waiter: Option<v8::Global<v8::PromiseResolver>>,
  status_waiter: Option<v8::Global<v8::PromiseResolver>>,
  output_done: bool,
  status_done: bool,
}

struct Collected {
  code: Option<i32>,
  signal: Option<i32>,
  stdout: Vec<u8>,
  stderr: Vec<u8>,
}

struct StatusParts {
  code: Option<i32>,
  signal: Option<i32>,
}

#[derive(Clone, Copy)]
enum OutputError {
  Failed,
  TooLarge,
}

struct Shared {
  live: Mutex<Option<u32>>,
  stdin: Mutex<IoSlot<ChildStdin>>,
  stdout: Mutex<IoSlot<ChildStdout>>,
  stderr: Mutex<IoSlot<ChildStderr>>,
}

struct SpawnRequest {
  args: Vec<String>,
  stdin: StdioMode,
  stdout: StdioMode,
  stderr: StdioMode,
  env: Vec<EnvChange>,
  cwd: Option<PathBuf>,
  clear_env: bool,
  #[cfg_attr(windows, allow(dead_code))]
  uid: Option<u32>,
  #[cfg_attr(windows, allow(dead_code))]
  gid: Option<u32>,
  signal: Option<v8::Global<v8::Object>>,
}

struct EnvChange {
  name: String,
  value: Option<String>,
}

struct Delivery {
  output: Option<(
    v8::Global<v8::PromiseResolver>,
    Result<Collected, OutputError>,
  )>,
  status: Option<(
    v8::Global<v8::PromiseResolver>,
    Result<StatusParts, OutputError>,
  )>,
}

impl Delivery {
  fn empty() -> Self {
    Self {
      output: None,
      status: None,
    }
  }
}

enum Claim<T> {
  Ready(T),
  Pending,
  Missing,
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
  Thread(std::thread::JoinHandle<Result<Vec<u8>, OutputError>>),
}

#[derive(yuzuko_macros::Collected)]
pub struct Child {
  #[trace(skip)]
  shared: Arc<Shared>,
  #[trace(skip)]
  pid: u32,
  #[trace(skip)]
  id: u64,
  #[trace(skip)]
  collects: bool,
  #[trace(skip)]
  stdin_mode: StdioMode,
  #[trace(skip)]
  stdout_mode: StdioMode,
  #[trace(skip)]
  stderr_mode: StdioMode,
  output_promise: RefCell<Option<v8::TracedReference<v8::Value>>>,
  status_promise: RefCell<Option<v8::TracedReference<v8::Value>>>,
}

impl Drop for Child {
  fn drop(&mut self) {
    release_stdin(&self.shared);
    forget_child(self.id);
  }
}

// A promise already returned to JS can outlive its Child.
fn forget_child(id: u64) {
  let _ = PENDING.try_with(|table| {
    let mut table = table.borrow_mut();
    if let Some(slot) = table.get_mut(&id) {
      slot.output_done |= slot.output_waiter.is_none();
      slot.status_done |= slot.status_waiter.is_none();
      if slot.output_done && slot.status_done {
        table.remove(&id);
      }
    }
  });
}

#[op(name = "Child")]
impl Child {
  #[getter]
  fn pid(&self) -> u32 {
    self.pid
  }

  #[getter]
  fn stdin_mode(&self) -> &'static str {
    self.stdin_mode.name()
  }

  #[getter]
  fn stdout_mode(&self) -> &'static str {
    self.stdout_mode.name()
  }

  #[getter]
  fn stderr_mode(&self) -> &'static str {
    self.stderr_mode.name()
  }

  fn output(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if !self.collects {
      return Err(OpError::type_(NOT_COLLECTED));
    }
    promise_method(
      scope,
      &self.output_promise,
      self.id,
      claim_output,
      store_output_waiter,
      deliver_output,
    )
  }

  fn status(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    promise_method(
      scope,
      &self.status_promise,
      self.id,
      claim_status,
      store_status_waiter,
      deliver_status,
    )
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

  fn kill(
    &self,
    scope: &mut v8::PinScope,
    signal: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    kill_child(scope, &self.shared, signal)
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  Child::install(scope);
  move_constructor(scope, "Child");
  install_streams(scope);
  let yuzuko = crate::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "spawn", 1, spawn_callback);
}

pub(crate) fn clear() {
  PENDING.with(|slots| slots.borrow_mut().clear());
  ABORTS.with(|table| table.borrow_mut().clear());
  let open = OPEN.with(|open| std::mem::take(&mut *open.borrow_mut()));
  for weak in open.into_values() {
    if let Some(shared) = weak.upgrade() {
      signal_live(&shared);
      release_stdin(&shared);
    }
  }
}

fn spawn_callback(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match spawn_op(scope, &args) {
    Ok(object) => ret.set(object.into()),
    Err(error) => OpException::throw(error, scope),
  }
}

fn spawn_op<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if args.length() < 1 {
    return Err(OpError::type_(ARITY));
  }
  let program =
    crate::js::require_string_primitive(scope, args.get(0), COMMAND_TYPE)?;
  if program.is_empty() {
    return Err(OpError::type_(COMMAND_EMPTY));
  }
  if program.contains('\0') {
    return Err(OpError::type_(NUL));
  }
  let options = if args.length() == 1 {
    v8::undefined(scope).into()
  } else {
    args.get(1)
  };
  let mut request = read_options(scope, options)?;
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
      value: change.value.as_deref(),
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
  command.args(&request.args);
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
  }
  let mut child = command.spawn().map_err(|error| {
    crate::errors::io_exception_message(scope, &error, SPAWN_FAIL)
  })?;
  let pid = child.id();
  let (stdin_slot, _) = pipe_slot(request.stdin, child.stdin.take());
  let (stdout_slot, stdout_pipe) =
    pipe_slot(request.stdout, child.stdout.take());
  let (stderr_slot, stderr_pipe) =
    pipe_slot(request.stderr, child.stderr.take());
  let collects =
    request.stdout != StdioMode::Piped && request.stderr != StdioMode::Piped;
  let shared = Arc::new(Shared {
    live: Mutex::new(Some(pid)),
    stdin: Mutex::new(stdin_slot),
    stdout: Mutex::new(stdout_slot),
    stderr: Mutex::new(stderr_slot),
  });
  let id = NEXT.fetch_add(1, Ordering::Relaxed);
  PENDING.with(|slots| {
    slots.borrow_mut().insert(
      id,
      Pending {
        result: None,
        output_waiter: None,
        status_waiter: None,
        output_done: !collects,
        status_done: false,
      },
    );
  });
  OPEN.with(|open| open.borrow_mut().insert(id, Arc::downgrade(&shared)));
  let collect_shared = Arc::clone(&shared);
  // `wait` must not occupy a host-pool thread. Stdin writes use that pool,
  // and a child that has not exited is often waiting for those bytes.
  let outcome = Arc::new(Mutex::new(None::<Result<Collected, OutputError>>));
  let stored = Arc::clone(&outcome);
  let listen = crate::event_loop::jobs::listen(move |scope| {
    let outcome = outcome
      .lock()
      .unwrap_or_else(|error| error.into_inner())
      .take()
      .unwrap_or(Err(OutputError::Failed));
    finish_output(scope, id, outcome);
  });
  let started = std::thread::Builder::new()
    .name("yuzuko-child-wait".to_string())
    .spawn(move || {
      let value =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
          collect(child, stdout_pipe, stderr_pipe, collect_shared)
        }));
      let value = match value {
        Ok(value) => value,
        Err(_) => Err(OutputError::Failed),
      };
      *stored.lock().unwrap_or_else(|error| error.into_inner()) = Some(value);
      listen.notify();
    });
  if started.is_err() {
    OPEN.with(|open| {
      open.borrow_mut().remove(&id);
    });
    PENDING.with(|slots| {
      slots.borrow_mut().remove(&id);
    });
    return Err(OpError::type_(SPAWN_FAIL));
  }
  if let Some(signal) = request.signal.as_ref() {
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
  // Safety: `Child::install` cached this realm's `Child` template.
  let object = unsafe {
    wrap_instance(
      scope,
      Child {
        shared,
        pid,
        id,
        collects,
        stdin_mode: request.stdin,
        stdout_mode: request.stdout,
        stderr_mode: request.stderr,
        output_promise: RefCell::new(None),
        status_promise: RefCell::new(None),
      },
    )
  };
  Ok(object)
}

fn pipe_slot<T>(mode: StdioMode, pipe: Option<T>) -> (IoSlot<T>, Option<T>) {
  match mode {
    StdioMode::Piped => {
      let eof = pipe.is_none();
      (
        IoSlot {
          pipe,
          piped: true,
          busy: false,
          eof,
          closed: false,
        },
        None,
      )
    }
    StdioMode::Collect => (
      IoSlot {
        pipe: None,
        piped: false,
        busy: false,
        eof: false,
        closed: false,
      },
      pipe,
    ),
    StdioMode::Null | StdioMode::Inherit => (
      IoSlot {
        pipe: None,
        piped: false,
        busy: false,
        eof: false,
        closed: false,
      },
      None,
    ),
  }
}

fn promise_method<T, ClaimFn, StoreFn, DeliverFn>(
  scope: &mut v8::PinScope,
  slot: &RefCell<Option<v8::TracedReference<v8::Value>>>,
  id: u64,
  claim: ClaimFn,
  store: StoreFn,
  deliver: DeliverFn,
) -> Result<Js, OpError>
where
  ClaimFn: Fn(u64) -> Claim<T>,
  StoreFn: FnOnce(u64, v8::Global<v8::PromiseResolver>) -> bool,
  DeliverFn: FnOnce(&mut v8::PinScope, v8::Local<v8::PromiseResolver>, T),
{
  if let Some(existing) = slot.borrow().as_ref()
    && let Some(local) = crate::op::traced_local(scope, existing)
  {
    return Ok(Js(v8::Global::new(scope, local)));
  }
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(OpError::type_(FAILED));
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  slot
    .borrow_mut()
    .replace(v8::TracedReference::new(scope, promise_value));
  match claim(id) {
    Claim::Ready(result) => deliver(scope, resolver, result),
    Claim::Pending => {
      if !store(id, v8::Global::new(scope, resolver)) {
        match claim(id) {
          Claim::Ready(result) => deliver(scope, resolver, result),
          Claim::Pending | Claim::Missing => {
            reject(scope, resolver, FAILED, false)
          }
        }
      }
    }
    Claim::Missing => reject(scope, resolver, FAILED, false),
  }
  Ok(Js(v8::Global::new(scope, promise_value)))
}

fn finish_output(
  scope: &mut v8::PinScope,
  id: u64,
  outcome: Result<Collected, OutputError>,
) {
  OPEN.with(|open| open.borrow_mut().remove(&id));
  ABORTS.with(|table| {
    table.borrow_mut().remove(&id);
  });
  let delivery = PENDING.with(|slots| {
    let mut slots = slots.borrow_mut();
    let prepared = {
      let Some(pending) = slots.get_mut(&id) else {
        return Delivery::empty();
      };
      pending.result = Some(outcome);
      let output_waiter = pending.output_waiter.take();
      let status_waiter = pending.status_waiter.take();
      let mut output = None;
      let mut status = None;
      if let Some(waiter) = output_waiter {
        pending.output_done = true;
        if let Some(result) = pending.result.as_mut() {
          output = Some((waiter, take_output(result)));
        }
      }
      if let Some(waiter) = status_waiter {
        pending.status_done = true;
        if let Some(result) = pending.result.as_ref() {
          status = Some((waiter, status_view(result)));
        }
      }
      (output, status, pending.output_done && pending.status_done)
    };
    if prepared.2 {
      slots.remove(&id);
    }
    Delivery {
      output: prepared.0,
      status: prepared.1,
    }
  });
  if let Some((waiter, result)) = delivery.output {
    let resolver = v8::Local::new(scope, &waiter);
    deliver_output(scope, resolver, result);
  }
  if let Some((waiter, result)) = delivery.status {
    let resolver = v8::Local::new(scope, &waiter);
    deliver_status(scope, resolver, result);
  }
}

fn claim_output(id: u64) -> Claim<Result<Collected, OutputError>> {
  PENDING.with(|slots| {
    let mut slots = slots.borrow_mut();
    let ready = {
      let Some(pending) = slots.get_mut(&id) else {
        return Claim::Missing;
      };
      let Some(result) = pending.result.as_mut() else {
        return Claim::Pending;
      };
      let snapshot = take_output(result);
      pending.output_done = true;
      (snapshot, pending.status_done)
    };
    if ready.1 {
      slots.remove(&id);
    }
    Claim::Ready(ready.0)
  })
}

fn claim_status(id: u64) -> Claim<Result<StatusParts, OutputError>> {
  PENDING.with(|slots| {
    let mut slots = slots.borrow_mut();
    let ready = {
      let Some(pending) = slots.get_mut(&id) else {
        return Claim::Missing;
      };
      let Some(result) = pending.result.as_ref() else {
        return Claim::Pending;
      };
      let snapshot = status_view(result);
      pending.status_done = true;
      (snapshot, pending.output_done)
    };
    if ready.1 {
      slots.remove(&id);
    }
    Claim::Ready(ready.0)
  })
}

fn store_output_waiter(
  id: u64,
  waiter: v8::Global<v8::PromiseResolver>,
) -> bool {
  store_waiter(id, waiter, true)
}

fn store_status_waiter(
  id: u64,
  waiter: v8::Global<v8::PromiseResolver>,
) -> bool {
  store_waiter(id, waiter, false)
}

fn store_waiter(
  id: u64,
  waiter: v8::Global<v8::PromiseResolver>,
  output: bool,
) -> bool {
  PENDING.with(|slots| {
    let mut slots = slots.borrow_mut();
    let Some(pending) = slots.get_mut(&id) else {
      return false;
    };
    if pending.result.is_some() {
      return false;
    }
    if output {
      if pending.output_done {
        return false;
      }
      pending.output_waiter = Some(waiter);
    } else {
      if pending.status_done {
        return false;
      }
      pending.status_waiter = Some(waiter);
    }
    true
  })
}

fn take_output(
  result: &mut Result<Collected, OutputError>,
) -> Result<Collected, OutputError> {
  match result {
    Err(error) => Err(*error),
    Ok(collected) => Ok(Collected {
      code: collected.code,
      signal: collected.signal,
      stdout: std::mem::take(&mut collected.stdout),
      stderr: std::mem::take(&mut collected.stderr),
    }),
  }
}

fn status_view(
  result: &Result<Collected, OutputError>,
) -> Result<StatusParts, OutputError> {
  match result {
    Err(error) => Err(*error),
    Ok(collected) => Ok(StatusParts {
      code: collected.code,
      signal: collected.signal,
    }),
  }
}

fn deliver_output(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  result: Result<Collected, OutputError>,
) {
  match result {
    Ok(collected) => match output_value(scope, collected) {
      Some(value) => {
        let _ = resolver.resolve(scope, value);
      }
      None => reject(scope, resolver, FAILED, false),
    },
    Err(OutputError::TooLarge) => reject(scope, resolver, TOO_LARGE, false),
    Err(OutputError::Failed) => reject(scope, resolver, FAILED, false),
  }
}

fn deliver_status(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  result: Result<StatusParts, OutputError>,
) {
  match result {
    Ok(parts) => match status_value(scope, parts) {
      Some(value) => {
        let _ = resolver.resolve(scope, value);
      }
      None => reject(scope, resolver, FAILED, false),
    },
    Err(OutputError::TooLarge) => reject(scope, resolver, TOO_LARGE, false),
    Err(OutputError::Failed) => reject(scope, resolver, FAILED, false),
  }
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

fn output_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  collected: Collected,
) -> Option<v8::Local<'s, v8::Value>> {
  let object = v8::Object::new(scope);
  let code = nullable_i32(scope, collected.code);
  let signal = nullable_i32(scope, collected.signal);
  let stdout = crate::js::uint8_array_value(scope, collected.stdout)?;
  let stderr = crate::js::uint8_array_value(scope, collected.stderr)?;
  set_value(scope, object, "code", code)?;
  set_value(scope, object, "signal", signal)?;
  set_value(scope, object, "stdout", stdout)?;
  set_value(scope, object, "stderr", stderr)?;
  crate::js::freeze(scope, object);
  Some(object.into())
}

fn status_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parts: StatusParts,
) -> Option<v8::Local<'s, v8::Value>> {
  let object = v8::Object::new(scope);
  let code = nullable_i32(scope, parts.code);
  let signal = nullable_i32(scope, parts.signal);
  set_value(scope, object, "code", code)?;
  set_value(scope, object, "signal", signal)?;
  crate::js::freeze(scope, object);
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

fn nullable_i32<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: Option<i32>,
) -> v8::Local<'s, v8::Value> {
  match value {
    Some(number) => v8::Integer::new(scope, number).into(),
    None => v8::null(scope).into(),
  }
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
  crate::event_loop::jobs::spawn(
    move || {
      let mut pipe = pipe;
      let result = read_some(&mut pipe, len);
      ReadDone { pipe, result }
    },
    move |scope, done| {
      finish_read(scope, &shared, slot_of, done, target, resolver);
    },
  );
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
  crate::event_loop::jobs::spawn(
    move || {
      let mut pipe = pipe;
      let result = write_all(&mut pipe, &bytes);
      WriteDone { pipe, result }
    },
    move |scope, done| finish_write(scope, &shared, done, resolver),
  );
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
) -> Result<Collected, OutputError> {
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
  let status = status.map_err(|_| OutputError::Failed)?;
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

fn join_started(started: Started) -> Result<Vec<u8>, OutputError> {
  match started {
    Started::Empty => Ok(Vec::new()),
    Started::Thread(handle) => match handle.join() {
      Ok(value) => value,
      Err(_) => Err(OutputError::Failed),
    },
  }
}

fn fail_child(
  mut child: StdChild,
  shared: &Shared,
) -> Result<Collected, OutputError> {
  signal_live(shared);
  let _ = child.wait();
  *lock(&shared.live) = None;
  Err(OutputError::Failed)
}

fn combine(
  status: ExitStatus,
  stdout: Result<Vec<u8>, OutputError>,
  stderr: Result<Vec<u8>, OutputError>,
) -> Result<Collected, OutputError> {
  if matches!(stdout, Err(OutputError::TooLarge))
    || matches!(stderr, Err(OutputError::TooLarge))
  {
    return Err(OutputError::TooLarge);
  }
  let stdout = stdout?;
  let stderr = stderr?;
  let (code, signal) = exit_parts(status);
  Ok(Collected {
    code,
    signal,
    stdout,
    stderr,
  })
}

fn read_pipe(
  mut pipe: impl Read,
  shared: &Shared,
) -> Result<Vec<u8>, OutputError> {
  let mut buf = Vec::new();
  let mut chunk = [0u8; 8192];
  loop {
    match pipe.read(&mut chunk) {
      Ok(0) => return Ok(buf),
      Ok(count) => {
        if buf.len().saturating_add(count) > MAX_OUTPUT {
          signal_live(shared);
          return Err(OutputError::TooLarge);
        }
        buf.extend_from_slice(&chunk[..count]);
      }
      Err(error) if error.kind() == ErrorKind::Interrupted => continue,
      Err(_) => {
        signal_live(shared);
        return Err(OutputError::Failed);
      }
    }
  }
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

#[cfg(not(any(unix, windows)))]
fn signal_pid(_pid: u32) {}

fn kill_child(
  scope: &mut v8::PinScope,
  shared: &Shared,
  signal: Option<v8::Local<v8::Value>>,
) -> Result<(), OpError> {
  let requested = match signal {
    Some(value) => Some(crate::js::require_string_primitive(
      scope,
      value,
      KILL_SIGNAL,
    )?),
    None => None,
  };
  #[cfg(unix)]
  let number = match requested.as_deref() {
    None => libc::SIGKILL,
    Some(name) => crate::sys::signal_names::sendable_signal(name)
      .ok_or_else(|| OpError::type_(KILL_UNKNOWN))?,
  };
  #[cfg(windows)]
  {
    match requested.as_deref() {
      None | Some("SIGKILL") | Some("SIGTERM") => {}
      Some(_) => {
        return Err(crate::errors::exception(
          scope,
          "NotSupported",
          WINDOWS_CHILD,
        ));
      }
    }
  }
  #[cfg(not(any(unix, windows)))]
  {
    let _ = (requested, scope);
  }
  let pid = *lock(&shared.live);
  let Some(pid) = pid else {
    return Ok(());
  };
  #[cfg(unix)]
  signal_pid_with(pid, number);
  #[cfg(not(unix))]
  signal_pid(pid);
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
    signal_live(&shared);
  }
}

fn read_options(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<SpawnRequest, OpError> {
  if value.is_null_or_undefined() {
    return Ok(SpawnRequest {
      args: Vec::new(),
      stdin: StdioMode::Null,
      stdout: StdioMode::Collect,
      stderr: StdioMode::Collect,
      env: Vec::new(),
      cwd: None,
      clear_env: false,
      uid: None,
      gid: None,
      signal: None,
    });
  }
  if !value.is_object() || value.is_array() {
    return Err(OpError::type_(OPTIONS));
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(OPTIONS));
  };
  let args = read_args_field(scope, object)?;
  let stdin =
    read_mode(scope, object, "stdin", StdioMode::Null, false, STDIN_MODE)?;
  let stdout = read_mode(
    scope,
    object,
    "stdout",
    StdioMode::Collect,
    true,
    STREAM_MODE,
  )?;
  let stderr = read_mode(
    scope,
    object,
    "stderr",
    StdioMode::Collect,
    true,
    STREAM_MODE,
  )?;
  let env = read_env(scope, object)?;
  let cwd = read_cwd_field(scope, object)?;
  let clear_env = read_clear_env(scope, object)?;
  let uid = read_id(scope, object, "uid", UID)?;
  let gid = read_id(scope, object, "gid", GID)?;
  let signal = read_abort(scope, object)?;
  Ok(SpawnRequest {
    args,
    stdin,
    stdout,
    stderr,
    env,
    cwd,
    clear_env,
    uid,
    gid,
    signal,
  })
}

fn read_clear_env(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<bool, OpError> {
  let Some(field) = read_field(scope, object, "clearEnv")? else {
    return Ok(false);
  };
  if field.is_null_or_undefined() {
    return Ok(false);
  }
  if !field.is_boolean() {
    return Err(OpError::type_(CLEAR_ENV));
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
  if aborted_flag(scope, signal) {
    return Err(OpError::dom("AbortError", ALREADY_ABORTED));
  }
  Ok(Some(v8::Global::new(scope, signal)))
}

fn aborted_flag(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> bool {
  crate::brand::signal_aborted(scope, object)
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
  allow_collect: bool,
  message: &'static str,
) -> Result<StdioMode, OpError> {
  let Some(field) = read_field(scope, object, name)? else {
    return Ok(default);
  };
  if field.is_null_or_undefined() {
    return Ok(default);
  }
  let text = crate::js::require_string_primitive(scope, field, message)?;
  match text.as_str() {
    "null" => Ok(StdioMode::Null),
    "inherit" => Ok(StdioMode::Inherit),
    "piped" => Ok(StdioMode::Piped),
    "collect" if allow_collect => Ok(StdioMode::Collect),
    _ => Err(OpError::type_(message)),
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
    if value.is_null() {
      changes.push(EnvChange { name, value: None });
      continue;
    }
    if !value.is_string() {
      return Err(OpError::type_(VALUE_TYPE));
    }
    let text = crate::js::require_string_primitive(scope, value, VALUE_TYPE)?;
    if text.as_bytes().contains(&0) {
      return Err(OpError::type_(VALUE_NUL));
    }
    changes.push(EnvChange {
      name,
      value: Some(text),
    });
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
    if change.value.is_none() {
      command.env_remove(&change.name);
    }
  }
  for change in env {
    if let Some(value) = &change.value {
      command.env(&change.name, value);
    }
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

use crate::js::define_function as define_fn;
use crate::js::relocate_constructor as move_constructor;

fn install_streams(scope: &mut v8::PinScope) {
  let source = v8::String::new(scope, STREAMS).expect("child streams");
  let script = v8::Script::compile(scope, source, None).expect("child streams");
  let value = script.run(scope).expect("child streams");
  let function =
    v8::Local::<v8::Function>::try_from(value).expect("child streams");
  let require = stream_callback(scope, require_child);
  let close = stream_callback(scope, close_read);
  let receiver = v8::undefined(scope);
  if function
    .call(scope, receiver.into(), &[require.into(), close.into()])
    .is_none()
  {
    panic!("child streams");
  }
}

fn stream_callback<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  callback: impl v8::MapFnTo<v8::FunctionCallback>,
) -> v8::Local<'s, v8::Function> {
  crate::op::build(scope, |_| {
    v8::Function::builder(callback)
      .length(1)
      .constructor_behavior(v8::ConstructorBehavior::Throw)
  })
}

/// Closes the host end of a canceled `stdout` or `stderr`. The receiver is the
/// `Child` that the stream's getter checked.
fn close_read(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return;
  };
  // The value is the child that the stream was made for.
  let Some(child) = (unsafe { crate::op::host_ref::<Child>(scope, object) })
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

/// The private stamped when `Child` is wrapped. A null prototype still matches.
fn require_child(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let value = args.get(0);
  if !crate::brand::of::<Child>(scope, value) {
    OpException::throw(OpError::type_("illegal invocation"), scope);
    return;
  }
  ret.set(value);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// `stdin`, `stdout`, and `stderr` stay in JavaScript so this crate does not
/// depend on the stream implementation. The script closes over the stream
/// constructors, the controller methods, `ArrayBuffer.isView`, and the
/// `Symbol.toStringTag` getter on the prototype of `Uint8Array.prototype`.
/// `requireChild` checks the host private. A `DataView` is a view whose typed
/// array name is absent. A buffer is recognized by its captured `byteLength`
/// getter. A pull reads at most 16384 bytes.
const STREAMS: &str = r#"(function (requireChild, closeRead) {
  "use strict";
  const reflectApply = Reflect.apply;
  const objectCreate = Object.create;
  const TypeErrorCtor = TypeError;
  const Uint8ArrayCtor = Uint8Array;
  const typedArrayPrototype = Object.getPrototypeOf(Uint8ArrayCtor.prototype);
  const typedArrayTag = Object.getOwnPropertyDescriptor(typedArrayPrototype, Symbol.toStringTag).get;
  const typedBuffer = Object.getOwnPropertyDescriptor(typedArrayPrototype, "buffer").get;
  const typedByteOffset = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteOffset").get;
  const typedByteLength = Object.getOwnPropertyDescriptor(typedArrayPrototype, "byteLength").get;
  const dataViewPrototype = DataView.prototype;
  const dataViewBuffer = Object.getOwnPropertyDescriptor(dataViewPrototype, "buffer").get;
  const dataViewByteOffset = Object.getOwnPropertyDescriptor(dataViewPrototype, "byteOffset").get;
  const dataViewByteLength = Object.getOwnPropertyDescriptor(dataViewPrototype, "byteLength").get;
  const isView = ArrayBuffer.isView;
  const arrayBufferByteLength = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength").get;
  const sharedByteLength = Object.getOwnPropertyDescriptor(SharedArrayBuffer.prototype, "byteLength").get;
  const ReadableStreamCtor = globalThis.ReadableStream;
  const WritableStreamCtor = globalThis.WritableStream;
  const hasController = typeof ReadableStreamDefaultController === "function";
  const enqueue = hasController ? ReadableStreamDefaultController.prototype.enqueue : null;
  const closeController = hasController ? ReadableStreamDefaultController.prototype.close : null;
  const weakGet = WeakMap.prototype.get;
  const weakSet = WeakMap.prototype.set;

  const Child = globalThis.Yuzuko.Child;
  const proto = Child.prototype;
  const readStdout = proto.readStdout;
  const readStderr = proto.readStderr;
  const writeStdin = proto.writeStdin;
  const closeStdin = proto.closeStdin;
  const stdinModeGet = Object.getOwnPropertyDescriptor(proto, "stdinMode").get;
  const stdoutModeGet = Object.getOwnPropertyDescriptor(proto, "stdoutMode").get;
  const stderrModeGet = Object.getOwnPropertyDescriptor(proto, "stderrMode").get;
  const stdinStreams = new WeakMap();
  const stdoutStreams = new WeakMap();
  const stderrStreams = new WeakMap();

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

  function readableSource(pull, cancel) {
    const source = objectCreate(null);
    source.pull = pull;
    source.cancel = cancel;
    return source;
  }

  function writableSource(write, close, abort) {
    const source = objectCreate(null);
    source.write = write;
    source.close = close;
    source.abort = abort;
    return source;
  }

  function installReadable(name, modeGet, read, streams, isStderr) {
    Object.defineProperty(proto, name, {
      enumerable: true,
      configurable: true,
      get: function () {
        const self = requireChild(this);
        if (reflectApply(modeGet, self, []) !== "piped") {
          return null;
        }
        const existing = reflectApply(weakGet, streams, [self]);
        if (existing) {
          return existing;
        }
        const stream = new ReadableStreamCtor(readableSource(async function pull(controller) {
          const buffer = new Uint8ArrayCtor(16384);
          const n = await reflectApply(read, self, [buffer]);
          if (n === null) {
            reflectApply(closeController, controller, []);
            return;
          }
          if (n === 0) {
            return;
          }
          reflectApply(enqueue, controller, [bytesAt(buffer, 0, n)]);
        }, function cancel() {
          reflectApply(closeRead, undefined, [self, isStderr]);
        }));
        reflectApply(weakSet, streams, [self, stream]);
        return stream;
      },
    });
  }

  installReadable("stdout", stdoutModeGet, readStdout, stdoutStreams, false);
  installReadable("stderr", stderrModeGet, readStderr, stderrStreams, true);

  Object.defineProperty(proto, "stdin", {
    enumerable: true,
    configurable: true,
    get: function stdin() {
      const self = requireChild(this);
      if (reflectApply(stdinModeGet, self, []) !== "piped") {
        return null;
      }
      const existing = reflectApply(weakGet, stdinStreams, [self]);
      if (existing) {
        return existing;
      }
      const stream = new WritableStreamCtor(writableSource(async function write(chunk) {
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
    },
  });
})"#;

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn collected_child_drops_unrequested_output() {
    let id = 123;
    PENDING.with(|table| {
      table.borrow_mut().insert(
        id,
        Pending {
          result: Some(Ok(Collected {
            code: Some(0),
            signal: None,
            stdout: vec![1],
            stderr: Vec::new(),
          })),
          output_waiter: None,
          status_waiter: None,
          output_done: false,
          status_done: true,
        },
      );
    });
    forget_child(id);
    PENDING.with(|table| assert!(!table.borrow().contains_key(&id)));
  }

  #[test]
  fn spawn_materializes_the_checked_environment() {
    let mut command = Command::new("unused");
    let inherited = vec![
      ("VISIBLE".into(), "snapshot".into()),
      ("REMOVED".into(), "old".into()),
    ];
    apply_env(
      &mut command,
      &[EnvChange {
        name: "REMOVED".into(),
        value: None,
      }],
      inherited,
    );
    let entries: Vec<_> = command
      .get_envs()
      .filter_map(|(k, v)| v.map(|v| (k, v)))
      .collect();
    assert_eq!(
      entries,
      [(
        std::ffi::OsStr::new("VISIBLE"),
        std::ffi::OsStr::new("snapshot")
      )]
    );
  }
}

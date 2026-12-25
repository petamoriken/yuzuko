//! `navigator.wakeLock` on the main global.
//!
//! Sentinels share one platform assertion. The first `request("screen")`
//! asks the operating system to keep the display awake. The last `release()`
//! drops that assertion.

use std::cell::Cell;
use std::cell::RefCell;

use yuzuko_core::op::Js;
use yuzuko_dom::EventTarget;
use yuzuko_macros::op;

use crate::util::{reject, resolve};

const INVALID_TYPE: &str = "The wake lock type is invalid";
const REFUSED: &str = "The platform refused the screen wake lock";

/// Linux waits for logind, so the platform assertion is taken on the job pool.
/// `SetThreadExecutionState` on Windows belongs to the thread that calls it.
const ACQUIRE_OFF_THREAD: bool = !cfg!(windows);

struct ScreenLock {
  count: usize,
  hold: Option<platform::Hold>,
  /// Requests that wait for the assertion a job is taking.
  waiting: Vec<v8::Global<v8::PromiseResolver>>,
  /// Bumps when the realm goes away, so a late job result is dropped.
  epoch: u64,
}

std::thread_local! {
  static SCREEN: RefCell<ScreenLock> = const { RefCell::new(ScreenLock {
    count: 0,
    hold: None,
    waiting: Vec::new(),
    epoch: 0,
  }) };
  static WAKE_LOCK: RefCell<Option<v8::Global<v8::Object>>> =
    const { RefCell::new(None) };
}

pub fn install(scope: &mut v8::PinScope) {
  WakeLock::install(scope);
  WakeLockSentinel::install(scope);
  let constructor = WakeLockSentinel::template(scope)
    .get_function(scope)
    .expect("WakeLockSentinel");
  yuzuko_dom::define_prototype_event_handlers(scope, constructor, &["release"]);
}

pub fn instance(scope: &mut v8::PinScope) -> Js {
  let existing = WAKE_LOCK.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .map(|value| v8::Local::new(scope, value))
  });
  let object = existing.unwrap_or_else(|| {
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, WakeLock) };
    WAKE_LOCK.with(|slot| {
      *slot.borrow_mut() = Some(v8::Global::new(scope, object));
    });
    object
  });
  yuzuko_core::op::Js::new(scope, object)
}

/// Drops the platform assertion when the realm goes away.
pub fn clear() {
  SCREEN.with(|slot| {
    let mut screen = slot.borrow_mut();
    screen.count = 0;
    screen.hold = None;
    screen.waiting.clear();
    screen.epoch += 1;
  });
  WAKE_LOCK.with(|slot| *slot.borrow_mut() = None);
}

fn acquire_hold() -> Result<(), ()> {
  SCREEN.with(|slot| {
    let mut screen = slot.borrow_mut();
    if screen.count == 0 {
      screen.hold = Some(platform::Hold::acquire()?);
    }
    screen.count += 1;
    Ok(())
  })
}

fn release_hold() {
  SCREEN.with(|slot| {
    let mut screen = slot.borrow_mut();
    if screen.count == 0 {
      return;
    }
    screen.count -= 1;
    if screen.count == 0 {
      screen.hold = None;
    }
  });
}

struct WakeLock;

unsafe impl v8::cppgc::GarbageCollected for WakeLock {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WakeLock"
  }
}

#[op]
impl WakeLock {
  #[constructor]
  fn new() -> Result<Self, yuzuko_core::op::OpError> {
    Err(yuzuko_core::op::OpError::type_("Illegal constructor"))
  }

  #[promise]
  fn request(&self, scope: &mut v8::PinScope, type_name: Option<String>) -> Js {
    let _ = self;
    let type_name = type_name.unwrap_or_else(|| "screen".to_string());
    if type_name != "screen" {
      return reject(scope, "TypeError", INVALID_TYPE);
    }
    if ACQUIRE_OFF_THREAD && SCREEN.with(|slot| slot.borrow().hold.is_none()) {
      return request_later(scope);
    }
    if acquire_hold().is_err() {
      return reject(scope, "NotAllowedError", REFUSED);
    }
    let object = new_sentinel(scope);
    resolve(scope, object.into())
  }
}

fn new_sentinel<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Object> {
  let sentinel = WakeLockSentinel {
    base: EventTarget::new(),
    released: Cell::new(false),
  };
  unsafe { yuzuko_core::op::wrap_instance(scope, sentinel) }
}

/// Waits for the platform assertion, which one job takes for every request
/// made meanwhile.
fn request_later(scope: &mut v8::PinScope) -> Js {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return reject(scope, "NotAllowedError", REFUSED);
  };
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  let resolver = v8::Global::new(scope, resolver);
  let (first, epoch) = SCREEN.with(|slot| {
    let mut screen = slot.borrow_mut();
    screen.waiting.push(resolver);
    (screen.waiting.len() == 1, screen.epoch)
  });
  if first {
    yuzuko_core::spawn(platform::Hold::acquire, move |scope, result| {
      granted(scope, epoch, result.ok().and_then(Result::ok));
    });
  }
  Js(v8::Global::new(scope, promise))
}

fn granted(scope: &mut v8::PinScope, epoch: u64, hold: Option<platform::Hold>) {
  let refused = hold.is_none();
  let waiting = SCREEN.with(|slot| {
    let mut screen = slot.borrow_mut();
    if screen.epoch != epoch {
      return Vec::new();
    }
    let waiting = std::mem::take(&mut screen.waiting);
    if hold.is_some() {
      screen.count = waiting.len();
      screen.hold = hold;
    }
    waiting
  });
  for resolver in waiting {
    let resolver = v8::Local::new(scope, resolver);
    if refused {
      let error =
        yuzuko_core::op::new_dom_exception(scope, "NotAllowedError", REFUSED);
      if let Some(error) = error {
        let _ = resolver.reject(scope, error.into());
      }
    } else {
      let object = new_sentinel(scope);
      let _ = resolver.resolve(scope, object.into());
    }
  }
}

#[repr(C)]
struct WakeLockSentinel {
  base: EventTarget,
  released: Cell<bool>,
}

unsafe impl v8::cppgc::GarbageCollected for WakeLockSentinel {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"WakeLockSentinel"
  }
}

#[op(inherit = EventTarget)]
impl WakeLockSentinel {
  #[constructor]
  fn new() -> Result<Self, yuzuko_core::op::OpError> {
    Err(yuzuko_core::op::OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn released(&self) -> bool {
    self.released.get()
  }

  #[getter]
  #[rename("type")]
  fn wake_type(&self) -> String {
    let _ = self;
    "screen".to_string()
  }

  #[promise]
  fn release(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
  ) -> Js {
    if !self.released.replace(true) {
      release_hold();
      let _ = yuzuko_dom::dispatch_simple(scope, this, "release", false, false);
    }
    resolve(scope, v8::undefined(scope).into())
  }
}

#[cfg(target_os = "macos")]
mod platform {
  use std::ffi::c_char;
  use std::ffi::c_void;

  const LEVEL_ON: u32 = 255;
  const SUCCESS: i32 = 0;
  const UTF8: u32 = 0x0800_0100;

  #[link(name = "CoreFoundation", kind = "framework")]
  unsafe extern "C" {
    fn CFStringCreateWithCString(
      allocator: *const c_void,
      string: *const c_char,
      encoding: u32,
    ) -> *const c_void;

    fn CFRelease(value: *const c_void);
  }

  #[link(name = "IOKit", kind = "framework")]
  unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
      assertion_type: *const c_void,
      assertion_level: u32,
      assertion_name: *const c_void,
      assertion_id: *mut u32,
    ) -> i32;

    fn IOPMAssertionRelease(assertion_id: u32) -> i32;
  }

  pub struct Hold {
    id: u32,
  }

  impl Hold {
    pub fn acquire() -> Result<Self, ()> {
      unsafe {
        let assertion_type = cf_string(c"PreventUserIdleDisplaySleep");
        let name = cf_string(c"Yuzuko");
        if assertion_type.is_null() || name.is_null() {
          release_cf(assertion_type);
          release_cf(name);
          return Err(());
        }
        let mut id = 0;
        let result =
          IOPMAssertionCreateWithName(assertion_type, LEVEL_ON, name, &mut id);
        CFRelease(assertion_type);
        CFRelease(name);
        if result == SUCCESS {
          Ok(Self { id })
        } else {
          Err(())
        }
      }
    }
  }

  impl Drop for Hold {
    fn drop(&mut self) {
      unsafe {
        IOPMAssertionRelease(self.id);
      }
    }
  }

  fn cf_string(text: &std::ffi::CStr) -> *const c_void {
    unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) }
  }

  fn release_cf(value: *const c_void) {
    if !value.is_null() {
      unsafe { CFRelease(value) };
    }
  }
}

#[cfg(windows)]
mod platform {
  use windows_sys::Win32::System::Power::ES_CONTINUOUS;
  use windows_sys::Win32::System::Power::ES_DISPLAY_REQUIRED;
  use windows_sys::Win32::System::Power::SetThreadExecutionState;

  pub struct Hold;

  impl Hold {
    pub fn acquire() -> Result<Self, ()> {
      let previous =
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED) };
      if previous == 0 { Err(()) } else { Ok(Self) }
    }
  }

  impl Drop for Hold {
    fn drop(&mut self) {
      unsafe {
        SetThreadExecutionState(ES_CONTINUOUS);
      }
    }
  }
}

#[cfg(target_os = "linux")]
mod platform {
  use std::io::{Read, Write};
  use std::process::Child;
  use std::process::Command;
  use std::process::Stdio;
  use std::sync::mpsc;
  use std::time::Duration;

  pub struct Hold {
    child: Child,
  }

  /// The first of `candidates` that exists. Script can change `PATH` and
  /// write files, so a bare program name could run a file it planted.
  fn system_program(candidates: &[&'static str]) -> Option<&'static str> {
    candidates
      .iter()
      .copied()
      .find(|path| std::path::Path::new(path).is_file())
  }

  /// `systemd-inhibit` holding the lock around `cat`, which reads a pipe from
  /// this process. Both are absolute paths, and the child gets an empty
  /// environment, so neither `PATH` nor a loader variable set by script
  /// reaches it.
  pub(super) fn inhibit_command() -> Option<Command> {
    let inhibit =
      system_program(&["/usr/bin/systemd-inhibit", "/bin/systemd-inhibit"])?;
    let cat = system_program(&["/usr/bin/cat", "/bin/cat"])?;
    Some(holder_command(inhibit, cat))
  }

  /// When this process ends without dropping the hold, including on a crash
  /// or `SIGKILL`, the pipe closes, `cat` reads end of file and exits, and
  /// `systemd-inhibit` releases the lock as its command ends. A command that
  /// never exits on its own would keep the lock after the process is gone.
  fn holder_command(inhibit: &str, cat: &str) -> Command {
    let mut command = Command::new(inhibit);
    command
      .env_clear()
      .env("PATH", "/usr/bin:/bin")
      .args([
        "--what=idle:sleep",
        "--who=Yuzuko",
        "--why=screen wake lock",
        "--mode=block",
        cat,
      ])
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .stderr(Stdio::null());
    command
  }

  /// How long `request()` waits for logind to answer.
  const START_TIMEOUT: Duration = Duration::from_secs(5);

  impl Hold {
    pub fn acquire() -> Result<Self, ()> {
      Self::start(inhibit_command().ok_or(())?, START_TIMEOUT)
    }

    /// `systemd-inhibit` runs its command only after logind grants the lock.
    /// `cat` echoes a byte written to its pipe, so reading that byte back
    /// shows the lock is held. When `systemd-inhibit` exits first, for
    /// example because no logind is reachable, the read reaches end of file.
    fn start(mut command: Command, timeout: Duration) -> Result<Self, ()> {
      let mut child = command.spawn().map_err(|_| ())?;
      match Self::handshake(&mut child, timeout) {
        Some(()) => Ok(Self { child }),
        None => {
          drop(child.stdin.take());
          let _ = child.kill();
          let _ = child.wait();
          Err(())
        }
      }
    }

    fn handshake(child: &mut Child, timeout: Duration) -> Option<()> {
      let mut stdout = child.stdout.take()?;
      child.stdin.as_mut()?.write_all(b"\n").ok()?;
      let (send, receive) = mpsc::channel();
      std::thread::Builder::new()
        .name("yuzuko-wake-lock".to_string())
        .spawn(move || {
          let mut byte = [0u8; 1];
          let echoed = matches!(stdout.read(&mut byte), Ok(1));
          let _ = send.send((echoed, stdout));
        })
        .ok()?;
      let (echoed, stdout) = receive.recv_timeout(timeout).ok()?;
      // `cat` writes nothing more. Keeping the read end open means it never
      // meets a closed pipe.
      child.stdout = Some(stdout);
      echoed.then_some(())
    }
  }

  impl Drop for Hold {
    fn drop(&mut self) {
      drop(self.child.stdin.take());
      let _ = self.child.kill();
      let _ = self.child.wait();
    }
  }

  #[cfg(test)]
  mod tests {
    #[test]
    fn inhibit_runs_absolute_programs_with_a_fixed_path() {
      let Some(command) = super::inhibit_command() else {
        return;
      };
      assert!(std::path::Path::new(command.get_program()).is_absolute());
      let cat = command.get_args().nth(4).unwrap();
      assert!(std::path::Path::new(cat).is_absolute(), "{cat:?}");
      assert_eq!(command.get_args().count(), 5);
      let envs: Vec<_> = command.get_envs().collect();
      assert_eq!(
        envs,
        vec![(
          std::ffi::OsStr::new("PATH"),
          Some(std::ffi::OsStr::new("/usr/bin:/bin"))
        )]
      );
    }

    /// Writes a stand-in for `systemd-inhibit` that runs `body` and returns
    /// the holder command for it, or `None` without `cat`.
    fn stand_in(name: &str, body: &str) -> Option<std::process::Command> {
      use std::os::unix::fs::PermissionsExt;
      let cat = super::system_program(&["/usr/bin/cat", "/bin/cat"])?;
      let dir = std::env::temp_dir()
        .join(format!("yuzuko-wake-{}-{name}", std::process::id()));
      std::fs::create_dir_all(&dir).unwrap();
      let inhibit = dir.join("inhibit");
      std::fs::write(&inhibit, format!("#!/bin/sh\n{body}\n")).unwrap();
      std::fs::set_permissions(
        &inhibit,
        std::fs::Permissions::from_mode(0o755),
      )
      .unwrap();
      Some(super::holder_command(inhibit.to_str().unwrap(), cat))
    }

    /// Skips the options and runs the command, as `systemd-inhibit` does
    /// once logind grants the lock.
    const GRANTS: &str =
      "while [ \"${1#--}\" != \"$1\" ]; do shift; done\nexec \"$@\"";

    /// Closing the pipe, which is what happens when this process dies, ends
    /// the holder.
    #[test]
    fn the_holder_exits_when_the_pipe_closes() {
      let Some(command) = stand_in("pipe", GRANTS) else {
        return;
      };
      let mut hold =
        super::Hold::start(command, std::time::Duration::from_secs(10))
          .expect("the stand-in grants the lock");
      assert!(hold.child.try_wait().unwrap().is_none(), "the holder runs");
      drop(hold.child.stdin.take());
      let deadline =
        std::time::Instant::now() + std::time::Duration::from_secs(10);
      let status = loop {
        if let Some(status) = hold.child.try_wait().unwrap() {
          break status;
        }
        assert!(
          std::time::Instant::now() < deadline,
          "the holder kept running"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
      };
      assert!(status.success(), "{status:?}");
    }

    /// `systemd-inhibit` exits 1 without running the command when logind
    /// refuses or cannot be reached, as in a container without systemd.
    #[test]
    fn a_refused_lock_is_an_error() {
      let Some(command) = stand_in("refused", "exit 1") else {
        return;
      };
      let started = std::time::Instant::now();
      let result =
        super::Hold::start(command, std::time::Duration::from_secs(10));
      assert!(result.is_err());
      assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// A logind that does not answer is a refusal after the timeout, and the
    /// waiting `systemd-inhibit` is killed.
    #[test]
    fn an_unanswered_lock_times_out() {
      let Some(command) = stand_in("silent", "exec sleep 30") else {
        return;
      };
      let started = std::time::Instant::now();
      let result =
        super::Hold::start(command, std::time::Duration::from_millis(300));
      assert!(result.is_err());
      assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
  }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
  pub struct Hold;

  impl Hold {
    pub fn acquire() -> Result<Self, ()> {
      Err(())
    }
  }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
  use std::process::Command;

  use super::acquire_hold;
  use super::release_hold;

  struct Holds(usize);

  impl Drop for Holds {
    fn drop(&mut self) {
      for _ in 0..self.0 {
        release_hold();
      }
    }
  }

  #[test]
  fn display_sleep_assertion_follows_the_sentinel_count() {
    let pid = std::process::id();
    let mut holds = Holds(0);
    assert_held(pid, false);
    acquire_hold().expect("first acquire");
    holds.0 = 1;
    assert_held(pid, true);
    acquire_hold().expect("second acquire");
    holds.0 = 2;
    assert_held(pid, true);
    release_hold();
    holds.0 = 1;
    assert_held(pid, true);
    release_hold();
    holds.0 = 0;
    assert_held(pid, false);
  }

  fn assert_held(pid: u32, held: bool) {
    let output = pmset();
    let actual = output.lines().any(|line| {
      line.contains(&format!("pid {pid}("))
        && line.contains("PreventUserIdleDisplaySleep")
        && line.contains("named: \"Yuzuko\"")
    });
    assert_eq!(actual, held, "{output}");
  }

  fn pmset() -> String {
    let output = Command::new("pmset")
      .args(["-g", "assertions"])
      .output()
      .expect("pmset");
    assert!(output.status.success(), "pmset failed");
    String::from_utf8_lossy(&output.stdout).into_owned()
  }
}

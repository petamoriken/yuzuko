//! C functions that call JavaScript, and the calls into C that they can
//! run inside.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::ThreadId;

use libffi::middle::Cif;
use libffi::raw;

use super::types::{Held, Signature, Type, decode, encode};
use crate::event_loop::jobs::Port;
use crate::op::OpException;

static NEXT: AtomicU64 = AtomicU64::new(1);

thread_local! {
  /// The scope of the innermost call into C. A callback that C runs on this
  /// thread borrows it.
  static SCOPE: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
  /// Calls into C that have not returned.
  static DEPTH: Cell<u32> = const { Cell::new(0) };
  /// The first exception a callback threw during the innermost call.
  static THROWN: RefCell<Option<v8::Global<v8::Value>>> =
    const { RefCell::new(None) };
  /// Callbacks that have not been closed. They are strong roots.
  static OPEN: RefCell<HashMap<u64, Rc<Callback>>> =
    RefCell::new(HashMap::new());
  /// Closed callbacks whose code may still be running.
  static CLOSED: RefCell<Vec<Rc<Callback>>> = const { RefCell::new(Vec::new()) };
}

/// What the C side reads. Any thread may.
struct Info {
  id: u64,
  signature: Signature,
  owner: ThreadId,
  port: Port,
  /// Invocations that are running.
  running: AtomicUsize,
}

/// The executable memory that libffi fills in.
struct Code {
  closure: *mut c_void,
  address: usize,
  /// libffi keeps a pointer into this.
  _cif: Box<Cif>,
  info: Box<Info>,
}

impl Drop for Code {
  fn drop(&mut self) {
    // Safety: `ffi_closure_alloc` returned it, and it is freed once.
    unsafe { raw::ffi_closure_free(self.closure) };
  }
}

pub(super) struct Callback {
  code: Code,
  function: v8::Global<v8::Function>,
}

/// One invocation from another thread.
struct Request {
  args: Vec<Vec<u64>>,
  reply: mpsc::Sender<Vec<u64>>,
}

/// Creates a callback and returns its id and the address C calls.
pub(super) fn open(
  signature: Signature,
  function: v8::Global<v8::Function>,
) -> Option<(u64, usize)> {
  let id = NEXT.fetch_add(1, Ordering::Relaxed);
  let cif = Box::new(signature.cif());
  let port = Port::open(move |scope, message| {
    let Ok(request) = message.downcast::<Request>() else {
      return;
    };
    let Some(callback) = find(id) else {
      return;
    };
    let result = run(scope, &callback, &request.args, false);
    let _ = request.reply.send(result);
  });
  let info = Box::new(Info {
    id,
    signature,
    owner: std::thread::current().id(),
    port,
    running: AtomicUsize::new(0),
  });
  let mut address = std::ptr::null_mut();
  // Safety: the size is that of the structure libffi writes there.
  let closure = unsafe {
    raw::ffi_closure_alloc(size_of::<raw::ffi_closure>(), &mut address)
  };
  if closure.is_null() {
    info.port.close();
    return None;
  }
  let code = Code {
    closure,
    address: address as usize,
    _cif: cif,
    info,
  };
  // Safety: the cif and the information live as long as the closure does.
  let status = unsafe {
    raw::ffi_prep_closure_loc(
      closure.cast(),
      code._cif.as_raw_ptr(),
      Some(entry),
      std::ptr::from_ref::<Info>(&code.info).cast_mut().cast(),
      address,
    )
  };
  if status != raw::ffi_status_FFI_OK {
    code.info.port.close();
    return None;
  }
  let address = code.address;
  OPEN.with_borrow_mut(|open| {
    open.insert(id, Rc::new(Callback { code, function }));
  });
  Some((id, address))
}

fn find(id: u64) -> Option<Rc<Callback>> {
  OPEN.with_borrow(|open| open.get(&id).cloned())
}

pub(super) fn function(id: u64) -> Option<v8::Global<v8::Function>> {
  find(id).map(|callback| callback.function.clone())
}

pub(super) fn set_referenced(id: u64, referenced: bool) {
  if let Some(callback) = find(id) {
    callback.code.info.port.set_referenced(referenced);
  }
}

pub(super) fn close(id: u64) {
  let Some(callback) = OPEN.with_borrow_mut(|open| open.remove(&id)) else {
    return;
  };
  callback.code.info.port.close();
  CLOSED.with_borrow_mut(|closed| closed.push(callback));
  sweep();
}

pub(super) fn clear() {
  let ids = OPEN.with_borrow(|open| open.keys().copied().collect::<Vec<u64>>());
  for id in ids {
    close(id);
  }
}

/// Frees the closed callbacks once nothing can be inside them.
fn sweep() {
  if DEPTH.get() > 0 {
    return;
  }
  let free = CLOSED.with_borrow_mut(|closed| {
    let (busy, free): (Vec<_>, Vec<_>) =
      std::mem::take(closed).into_iter().partition(|callback| {
        callback.code.info.running.load(Ordering::SeqCst) > 0
      });
    *closed = busy;
    free
  });
  drop(free);
}

/// Runs `call`, a call into C during which callbacks may run JavaScript.
/// Returns what `call` returned, and the exception a callback threw.
pub(super) fn enter<T>(
  scope: &mut v8::PinScope,
  call: impl FnOnce() -> T,
) -> (T, Option<v8::Global<v8::Value>>) {
  let previous = SCOPE.replace(std::ptr::from_mut(scope).cast());
  let outer = THROWN.take();
  DEPTH.set(DEPTH.get() + 1);
  let result = call();
  DEPTH.set(DEPTH.get() - 1);
  SCOPE.set(previous);
  let thrown = THROWN.replace(outer);
  sweep();
  (result, thrown)
}

/// The C side of every callback.
unsafe extern "C" fn entry(
  _cif: *mut raw::ffi_cif,
  result: *mut c_void,
  args: *mut *mut c_void,
  info: *mut c_void,
) {
  // Safety: `open` passed a pointer to the information, which outlives the
  // closure.
  let info = unsafe { &*info.cast::<Info>() };
  info.running.fetch_add(1, Ordering::SeqCst);
  let args = info
    .signature
    .params
    .iter()
    .enumerate()
    .map(|(index, kind)| {
      let mut words = vec![0u64; kind.words()];
      // Safety: libffi passes one pointer for each parameter, to a value of
      // its type.
      unsafe {
        std::ptr::copy_nonoverlapping(
          (*args.add(index)).cast::<u8>(),
          words.as_mut_ptr().cast::<u8>(),
          kind.layout().0,
        );
      }
      words
    })
    .collect::<Vec<_>>();
  let words =
    catch_unwind(AssertUnwindSafe(|| dispatch(info, args))).unwrap_or_default();
  write_result(&info.signature.result, &words, result);
  info.running.fetch_sub(1, Ordering::SeqCst);
}

fn write_result(kind: &Type, words: &[u64], result: *mut c_void) {
  let size = kind.layout().0;
  if size == 0 {
    return;
  }
  // libffi reads a small integer as a whole register.
  let size = match kind {
    Type::Struct(_) | Type::F32 => size,
    _ => size.max(size_of::<usize>()),
  };
  let mut value = words.to_vec();
  value.resize(kind.words(), 0);
  // Safety: libffi gives room for the result type, and a register for one
  // that is smaller.
  unsafe {
    std::ptr::copy_nonoverlapping(
      value.as_ptr().cast::<u8>(),
      result.cast::<u8>(),
      size,
    );
  }
}

fn dispatch(info: &Info, args: Vec<Vec<u64>>) -> Vec<u64> {
  if std::thread::current().id() != info.owner {
    let (reply, answered) = mpsc::channel();
    info.port.send(Box::new(Request { args, reply }));
    return answered.recv().unwrap_or_default();
  }
  let pointer = SCOPE.get();
  let Some(callback) = find(info.id) else {
    return Vec::new();
  };
  if pointer.is_null() {
    crate::runtime::print_line(
      true,
      "error: a foreign callback ran outside a foreign call",
    );
    return Vec::new();
  }
  // Safety: `enter` set this to the scope of the call that is running, which
  // does not use it until C returns.
  let scope = unsafe { &mut *pointer.cast::<v8::PinScope>() };
  run(scope, &callback, &args, true)
}

/// Calls the JavaScript function. An exception reaches the caller of the
/// foreign function when `in_call`, and is reported as uncaught otherwise.
fn run(
  scope: &mut v8::PinScope,
  callback: &Callback,
  args: &[Vec<u64>],
  in_call: bool,
) -> Vec<u64> {
  v8::scope!(let scope, scope);
  v8::tc_scope!(let tc, scope);
  let signature = &callback.code.info.signature;
  let mut values = Vec::with_capacity(args.len());
  for (kind, words) in signature.params.iter().zip(args) {
    match decode(tc, kind, words) {
      Ok(value) => values.push(value),
      Err(error) => {
        error.throw(tc);
        break;
      }
    }
  }
  let mut result = None;
  if !tc.has_caught() {
    let function = v8::Local::new(tc, &callback.function);
    let receiver = v8::undefined(tc).into();
    if let Some(value) = function.call(tc, receiver, &values)
      && signature.result != Type::Void
    {
      match encode(tc, &signature.result, value, &mut Held::default()) {
        Ok(words) => result = Some(words),
        Err(error) => error.throw(tc),
      }
    }
  }
  if tc.has_caught()
    && !tc.has_terminated()
    && let Some(thrown) = tc.exception()
  {
    let thrown = v8::Global::new(tc, thrown);
    tc.reset();
    if in_call {
      THROWN.with_borrow_mut(|first| {
        first.get_or_insert(thrown);
      });
    } else {
      let thrown = v8::Local::new(tc, thrown);
      let message = crate::loader::modules::exception_stack(tc, thrown)
        .unwrap_or_else(|| "a foreign callback threw".to_string());
      if !crate::host::note_test_error(message) {
        crate::globals::report_uncaught(tc, thrown);
      }
    }
  }
  result.unwrap_or_default()
}

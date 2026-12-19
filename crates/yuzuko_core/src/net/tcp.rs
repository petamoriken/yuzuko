//! Optional `Yuzuko` TCP sockets.
//!
//! The `tcp` feature installs `listenTcp`, `connectTcp`, `TcpListener`, and
//! `TcpConn` on the main realm and on a dedicated worker. `accept`,
//! `connect`, `read`, and `write` run on the host pool and settle on that
//! realm's event loop. A read, write, or accept that would block returns the
//! pool thread and polls again after [`IO_WAIT`]. `connect` still blocks its
//! pool thread until the operating system finishes it.

use std::cell::RefCell;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener as StdListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use yuzuko_macros::op;

use crate::event_loop::jobs::{Pace, Step};
use crate::op::{Js, New, OpError, OpException, ToV8, wrap_instance};

const MAX_BUFFER: usize = 2_147_483_647;
const IO_WAIT: Duration = Duration::from_millis(50);

const OPTIONS: &str = "Options must be an object.";
const OPTIONS_READ: &str = "The options could not be read.";
const ADDRESS: &str = "The address must be an object.";
const ADDRESS_READ: &str = "The address could not be read.";
const PORT_BIND: &str = "The port must be an integer from 0 through 65535.";
const PORT_DEST: &str = "The port must be an integer from 1 through 65535.";
const BIND: &str = "The socket could not bind.";
const CLOSED: &str = "The socket is closed.";
const DATA: &str = "The data must be a BufferSource.";
const DETACHED: &str = "The buffer is detached.";
const TOO_LARGE: &str = "The buffer is too large.";
const CONNECT: &str = "The connection could not be opened.";
const ACCEPT: &str = "The connection could not be accepted.";
const READ_ERR: &str = "The bytes could not be read.";
const WRITE_ERR: &str = "The bytes could not be written.";
const BUSY_ACCEPT: &str = "An accept is already waiting.";
const BUSY_READ: &str = "A read is already waiting.";
const BUSY_WRITE: &str = "A write is already waiting.";
const NO_PROMISE: &str = "The socket operation failed.";
const ARITY: &str = "Not enough arguments";

thread_local! {
  static OPEN: RefCell<Vec<Live>> = const { RefCell::new(Vec::new()) };
}

enum Live {
  Listener(Weak<ListenerShared>),
  Conn(Weak<ConnShared>),
}

struct ListenerShared {
  listener: Mutex<Option<StdListener>>,
  bound: SocketAddr,
  closed: AtomicBool,
  accepting: AtomicBool,
}

struct ConnShared {
  stream: Mutex<Option<TcpStream>>,
  local: SocketAddr,
  remote: SocketAddr,
  closed: AtomicBool,
  reading: AtomicBool,
  writing: AtomicBool,
}

impl ListenerShared {
  fn is_closed(&self) -> bool {
    self.closed.load(Ordering::Acquire)
  }

  /// Returns whether the listener was already closed.
  fn mark_closed(&self) -> bool {
    let already = self.closed.swap(true, Ordering::AcqRel);
    if !already {
      let mut slot = lock(&self.listener);
      slot.take();
    }
    already
  }
}

impl ConnShared {
  fn is_closed(&self) -> bool {
    self.closed.load(Ordering::Acquire)
  }

  /// Returns whether the connection was already closed.
  fn mark_closed(&self) -> bool {
    let already = self.closed.swap(true, Ordering::AcqRel);
    if !already {
      let stream = {
        let mut slot = lock(&self.stream);
        slot.take()
      };
      if let Some(stream) = stream {
        let _ = stream.shutdown(Shutdown::Both);
      }
    }
    already
  }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Clears `reading` when the paced read is dropped, including when the
/// realm goes away before the promise settles.
struct HoldRead(Arc<ConnShared>);

impl Drop for HoldRead {
  fn drop(&mut self) {
    self.0.reading.store(false, Ordering::Release);
  }
}

struct HoldWrite(Arc<ConnShared>);

impl Drop for HoldWrite {
  fn drop(&mut self) {
    self.0.writing.store(false, Ordering::Release);
  }
}

struct HoldAccept(Arc<ListenerShared>);

impl Drop for HoldAccept {
  fn drop(&mut self) {
    self.0.accepting.store(false, Ordering::Release);
  }
}

struct ReadIo {
  stream: Option<TcpStream>,
  buf: Vec<u8>,
}

struct WriteIo {
  stream: Option<TcpStream>,
  offset: usize,
}

struct AcceptIo {
  listener: Option<StdListener>,
}

pub(crate) struct ConnParts {
  pub(crate) stream: TcpStream,
  pub(crate) local: SocketAddr,
  pub(crate) remote: SocketAddr,
}

#[derive(Clone, Debug)]
pub(crate) enum Fail {
  Closed,
  Connect,
  Accept,
  Read,
  Write,
  Detached,
  Class {
    class: crate::net::error::Class,
    code: Option<&'static str>,
  },
  /// An operating-system failure with no socket class. `InvalidInput` is a
  /// `TypeError`. `code` is set when Deno would set it.
  Io {
    message: &'static str,
    code: Option<&'static str>,
    type_error: bool,
  },
  Denied {
    name: String,
    message: String,
  },
  Resolve,
  Handshake,
}

impl Fail {
  pub(crate) fn message(&self) -> &'static str {
    match self {
      Self::Closed => CLOSED,
      Self::Connect => CONNECT,
      Self::Accept => ACCEPT,
      Self::Read => READ_ERR,
      Self::Write => WRITE_ERR,
      Self::Detached => DETACHED,
      Self::Class { class, .. } => class.message(),
      Self::Io { message, .. } => message,
      Self::Denied { .. } => CONNECT,
      Self::Resolve => crate::net::dns::UNRESOLVED,
      Self::Handshake => "The TLS handshake failed.",
    }
  }
}

pub(crate) fn io_fail(error: io::Error, generic: Fail) -> Fail {
  match crate::net::error::map_io(&error) {
    crate::net::error::Mapped::Class { class, code } => {
      Fail::Class { class, code }
    }
    crate::net::error::Mapped::Generic { code, type_error } => Fail::Io {
      message: generic.message(),
      code,
      type_error,
    },
  }
}

enum Deliver {
  Count(usize),
  Eof,
  Bytes(Vec<u8>),
  Conn(ConnParts),
}

pub(crate) enum Destination {
  View(v8::Global<v8::ArrayBufferView>),
  Buffer(v8::Global<v8::ArrayBuffer>),
  Shared(v8::Global<v8::SharedArrayBuffer>),
}

enum Finish {
  Count,
  Read(Destination),
  Conn,
}

fn track(live: Live) {
  OPEN.with(|open| {
    let mut open = open.borrow_mut();
    open.retain(|item| match item {
      Live::Listener(weak) => weak.strong_count() > 0,
      Live::Conn(weak) => weak.strong_count() > 0,
    });
    open.push(live);
  });
}

fn track_listener(shared: &Arc<ListenerShared>) {
  track(Live::Listener(Arc::downgrade(shared)));
}

fn track_conn(shared: &Arc<ConnShared>) {
  track(Live::Conn(Arc::downgrade(shared)));
}

pub(crate) fn clear() {
  let open = OPEN.with(|open| std::mem::take(&mut *open.borrow_mut()));
  for live in open {
    match live {
      Live::Listener(weak) => {
        if let Some(shared) = weak.upgrade() {
          let _ = shared.mark_closed();
        }
      }
      Live::Conn(weak) => {
        if let Some(shared) = weak.upgrade() {
          let _ = shared.mark_closed();
        }
      }
    }
  }
}

fn bind_tcp(addr: SocketAddr) -> io::Result<Arc<ListenerShared>> {
  let listener = if addr.is_ipv6() {
    crate::net::bind::tcp_listener_ipv6(addr)?
  } else {
    StdListener::bind(addr)?
  };
  finish_tcp(listener)
}

fn bind_tcp_reuse(addr: SocketAddr) -> io::Result<Arc<ListenerShared>> {
  finish_tcp(crate::net::bind::tcp_listener(addr)?)
}

fn finish_tcp(listener: StdListener) -> io::Result<Arc<ListenerShared>> {
  listener.set_nonblocking(true)?;
  let bound = listener.local_addr()?;
  let shared = Arc::new(ListenerShared {
    listener: Mutex::new(Some(listener)),
    bound,
    closed: AtomicBool::new(false),
    accepting: AtomicBool::new(false),
  });
  track_listener(&shared);
  Ok(shared)
}

fn configure(stream: &TcpStream) -> io::Result<()> {
  // A blocking read with a timeout holds a pool thread for the whole wait.
  // `WouldBlock` returns immediately so the waiter can poll off the pool.
  stream.set_nonblocking(true)?;
  let _ = stream.set_nodelay(true);
  Ok(())
}

#[cfg(test)]
fn accept_conn(shared: &ListenerShared) -> Result<ConnParts, Fail> {
  let mut io = AcceptIo { listener: None };
  loop {
    match accept_once(shared, &mut io) {
      Pace::Ready(result) => return result,
      Pace::Later => std::thread::sleep(IO_WAIT),
    }
  }
}

fn accept_once(
  shared: &ListenerShared,
  io: &mut AcceptIo,
) -> Pace<Result<ConnParts, Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if io.listener.is_none() {
    let slot = lock(&shared.listener);
    let Some(listener) = slot.as_ref() else {
      return Pace::Ready(Err(Fail::Closed));
    };
    // Windows does not carry non-blocking mode to a duplicated socket, and a
    // blocking accept would not see `close`.
    let Ok(clone) = listener.try_clone() else {
      return Pace::Ready(Err(Fail::Accept));
    };
    if clone.set_nonblocking(true).is_err() {
      return Pace::Ready(Err(Fail::Accept));
    }
    io.listener = Some(clone);
  }
  let Some(listener) = io.listener.as_ref() else {
    return Pace::Ready(Err(Fail::Accept));
  };
  loop {
    if shared.is_closed() {
      return Pace::Ready(Err(Fail::Closed));
    }
    match listener.accept() {
      Ok((stream, peer)) => {
        if shared.is_closed() {
          return Pace::Ready(Err(Fail::Closed));
        }
        if configure(&stream).is_err() {
          return Pace::Ready(Err(Fail::Accept));
        }
        let Ok(local) = stream.local_addr() else {
          return Pace::Ready(Err(Fail::Accept));
        };
        return Pace::Ready(Ok(ConnParts {
          stream,
          local,
          remote: peer,
        }));
      }
      Err(error) if crate::net::endpoint::is_accept_retry(error.kind()) => {
        if shared.is_closed() {
          return Pace::Ready(Err(Fail::Closed));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        return Pace::Later;
      }
      Err(_) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Accept))),
    }
  }
}

fn connect_conn(dest: SocketAddr) -> Result<ConnParts, Fail> {
  let stream = match TcpStream::connect(dest) {
    Ok(stream) => stream,
    Err(error) => return Err(io_fail(error, Fail::Connect)),
  };
  configure(&stream).map_err(|_| Fail::Connect)?;
  let local = stream.local_addr().map_err(|_| Fail::Connect)?;
  let remote = stream.peer_addr().map_err(|_| Fail::Connect)?;
  Ok(ConnParts {
    stream,
    local,
    remote,
  })
}

pub(crate) fn connect_target(
  target: crate::net::endpoint::Target,
) -> Result<ConnParts, Fail> {
  let addrs = match target {
    crate::net::endpoint::Target::Addr { addr, .. } => vec![addr],
    crate::net::endpoint::Target::Name { host, port } => {
      match crate::net::dns::lookup(&host, port) {
        Ok(addrs) => addrs,
        Err(crate::net::dns::LookupError::Resolve) => {
          return Err(Fail::Resolve);
        }
        Err(crate::net::dns::LookupError::Denied { name, message }) => {
          return Err(Fail::Denied { name, message });
        }
      }
    }
  };
  let mut last = Fail::Connect;
  for addr in addrs {
    match connect_conn(addr) {
      Ok(parts) => return Ok(parts),
      Err(fail) => last = fail,
    }
  }
  Err(last)
}

#[cfg(test)]
fn read_conn(shared: &ConnShared, max: usize) -> Result<Deliver, Fail> {
  let mut io = ReadIo {
    stream: None,
    buf: Vec::new(),
  };
  loop {
    match read_once(shared, max, &mut io) {
      Pace::Ready(result) => return result,
      Pace::Later => std::thread::sleep(IO_WAIT),
    }
  }
}

fn read_once(
  shared: &ConnShared,
  max: usize,
  io: &mut ReadIo,
) -> Pace<Result<Deliver, Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if io.stream.is_none() {
    let slot = lock(&shared.stream);
    let Some(stream) = slot.as_ref() else {
      return Pace::Ready(Err(Fail::Closed));
    };
    // Windows does not carry non-blocking mode to a duplicated socket.
    let Ok(stream) = stream.try_clone() else {
      return Pace::Ready(Err(Fail::Read));
    };
    if stream.set_nonblocking(true).is_err() {
      return Pace::Ready(Err(Fail::Read));
    }
    io.stream = Some(stream);
  }
  if io.buf.len() != max {
    io.buf.resize(max, 0);
  }
  let Some(stream) = io.stream.as_mut() else {
    return Pace::Ready(Err(Fail::Read));
  };
  loop {
    if shared.is_closed() {
      return Pace::Ready(Err(Fail::Closed));
    }
    match stream.read(&mut io.buf) {
      Ok(0) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Ok(0) => return Pace::Ready(Ok(Deliver::Eof)),
      Ok(_) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Ok(count) => {
        io.buf.truncate(count);
        return Pace::Ready(Ok(Deliver::Bytes(std::mem::take(&mut io.buf))));
      }
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        if shared.is_closed() {
          return Pace::Ready(Err(Fail::Closed));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        return Pace::Later;
      }
      Err(_) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Read))),
    }
  }
}

#[cfg(test)]
fn write_conn(shared: &ConnShared, bytes: &[u8]) -> Result<usize, Fail> {
  let mut io = WriteIo {
    stream: None,
    offset: 0,
  };
  loop {
    match write_once(shared, bytes, &mut io) {
      Pace::Ready(result) => return result,
      Pace::Later => std::thread::sleep(IO_WAIT),
    }
  }
}

fn write_once(
  shared: &ConnShared,
  bytes: &[u8],
  io: &mut WriteIo,
) -> Pace<Result<usize, Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if io.stream.is_none() {
    let slot = lock(&shared.stream);
    let Some(stream) = slot.as_ref() else {
      return Pace::Ready(Err(Fail::Closed));
    };
    // Windows does not carry non-blocking mode to a duplicated socket.
    let stream = match stream.try_clone() {
      Ok(stream) => stream,
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Write))),
    };
    if let Err(error) = stream.set_nonblocking(true) {
      return Pace::Ready(Err(io_fail(error, Fail::Write)));
    }
    io.stream = Some(stream);
  }
  let Some(stream) = io.stream.as_mut() else {
    return Pace::Ready(Err(Fail::Write));
  };
  while io.offset < bytes.len() {
    if shared.is_closed() {
      return Pace::Ready(Err(Fail::Closed));
    }
    match stream.write(&bytes[io.offset..]) {
      Ok(0) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Ok(0) => {
        return Pace::Ready(Err(Fail::Class {
          class: crate::net::error::Class::WriteZero,
          code: None,
        }));
      }
      Ok(_) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Ok(count) => io.offset += count,
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        if shared.is_closed() {
          return Pace::Ready(Err(Fail::Closed));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        return Pace::Later;
      }
      Err(_) if shared.is_closed() => return Pace::Ready(Err(Fail::Closed)),
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Write))),
    }
  }
  Pace::Ready(Ok(io.offset))
}

pub struct Listener {
  shared: Arc<ListenerShared>,
}

unsafe impl v8::cppgc::GarbageCollected for Listener {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"TcpListener"
  }
}

impl Drop for Listener {
  fn drop(&mut self) {
    let _ = self.shared.mark_closed();
  }
}

pub struct TcpConn {
  shared: Arc<ConnShared>,
}

unsafe impl v8::cppgc::GarbageCollected for TcpConn {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"TcpConn"
  }
}

impl Drop for TcpConn {
  fn drop(&mut self) {
    let _ = self.shared.mark_closed();
  }
}

pub(crate) enum TakeError {
  Closed,
  BusyRead,
  BusyWrite,
}

impl TcpConn {
  pub(crate) fn remote_port(&self) -> u16 {
    self.shared.remote.port()
  }

  /// Takes the stream for `startTls`.
  ///
  /// A waiting read or write leaves the connection open. Winning the closed
  /// flag takes the stream without shutting it down, so a concurrent
  /// `mark_closed` sees the connection as already closed.
  pub(crate) fn take_stream(
    &self,
  ) -> Result<(TcpStream, SocketAddr, SocketAddr), TakeError> {
    if self.shared.reading.load(Ordering::Acquire) {
      return Err(TakeError::BusyRead);
    }
    if self.shared.writing.load(Ordering::Acquire) {
      return Err(TakeError::BusyWrite);
    }
    let already = self.shared.closed.swap(true, Ordering::AcqRel);
    let stream = {
      let mut slot = lock(&self.shared.stream);
      slot.take()
    };
    if already {
      return Err(TakeError::Closed);
    }
    match stream {
      Some(stream) => Ok((stream, self.shared.local, self.shared.remote)),
      None => Err(TakeError::Closed),
    }
  }
}

#[op(name = "TcpListener")]
impl Listener {
  #[getter]
  fn addr(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    address_value(scope, self.shared.bound)
  }

  fn accept(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if self.shared.is_closed() {
      return crate::errors::reject(scope, "BadResource", CLOSED, NO_PROMISE);
    }
    if self
      .shared
      .accepting
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .is_err()
    {
      return rejected(scope, BUSY_ACCEPT);
    }
    let shared = Arc::clone(&self.shared);
    let hold = HoldAccept(Arc::clone(&shared));
    let io = Mutex::new(AcceptIo { listener: None });
    let step: Step<Result<Deliver, Fail>> = Arc::new(move || {
      let _busy = &hold;
      let mut io = lock(&io);
      match accept_once(&shared, &mut io) {
        Pace::Ready(result) => Pace::Ready(result.map(Deliver::Conn)),
        Pace::Later => Pace::Later,
      }
    });
    let settled = pace(scope, Fail::Accept, step, Finish::Conn);
    if settled.is_err() {
      self.shared.accepting.store(false, Ordering::Release);
    }
    settled
  }

  fn close(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if self.shared.mark_closed() {
      Err(crate::errors::exception(scope, "BadResource", CLOSED))
    } else {
      Ok(())
    }
  }
}

#[op(name = "TcpConn")]
impl TcpConn {
  #[getter]
  fn local_addr(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    address_value(scope, self.shared.local)
  }

  #[getter]
  fn remote_addr(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    address_value(scope, self.shared.remote)
  }

  fn read(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let (dest, length) = read_destination(scope, buffer)?;
    if length == 0 {
      return resolved_count(scope, 0);
    }
    if self.shared.is_closed() {
      return crate::errors::reject(scope, "BadResource", CLOSED, NO_PROMISE);
    }
    if self
      .shared
      .reading
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .is_err()
    {
      return rejected(scope, BUSY_READ);
    }
    let shared = Arc::clone(&self.shared);
    let hold = HoldRead(Arc::clone(&shared));
    let io = Mutex::new(ReadIo {
      stream: None,
      buf: Vec::new(),
    });
    let step: Step<Result<Deliver, Fail>> = Arc::new(move || {
      let _busy = &hold;
      let mut io = lock(&io);
      read_once(&shared, length, &mut io)
    });
    let settled = pace(scope, Fail::Read, step, Finish::Read(dest));
    if settled.is_err() {
      self.shared.reading.store(false, Ordering::Release);
    }
    settled
  }

  fn write(
    &self,
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let bytes = copy_source(scope, data)?;
    if bytes.is_empty() {
      return resolved_count(scope, 0);
    }
    if self.shared.is_closed() {
      return crate::errors::reject(scope, "BadResource", CLOSED, NO_PROMISE);
    }
    if self
      .shared
      .writing
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .is_err()
    {
      return rejected(scope, BUSY_WRITE);
    }
    let shared = Arc::clone(&self.shared);
    let hold = HoldWrite(Arc::clone(&shared));
    let io = Mutex::new(WriteIo {
      stream: None,
      offset: 0,
    });
    let step: Step<Result<Deliver, Fail>> = Arc::new(move || {
      let _busy = &hold;
      let mut io = lock(&io);
      match write_once(&shared, &bytes, &mut io) {
        Pace::Ready(result) => Pace::Ready(result.map(Deliver::Count)),
        Pace::Later => Pace::Later,
      }
    });
    let settled = pace(scope, Fail::Write, step, Finish::Count);
    if settled.is_err() {
      self.shared.writing.store(false, Ordering::Release);
    }
    settled
  }

  fn close(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if self.shared.mark_closed() {
      Err(crate::errors::exception(scope, "BadResource", CLOSED))
    } else {
      Ok(())
    }
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  Listener::install(scope);
  TcpConn::install(scope);
  move_constructor(scope, "TcpListener");
  move_constructor(scope, "TcpConn");
  let yuzuko = crate::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "listenTcp", 0, listen_tcp);
  define_fn(scope, yuzuko, "connectTcp", 1, connect_tcp);
}

fn listen_tcp(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let options = if args.length() == 0 {
    v8::undefined(scope).into()
  } else {
    args.get(0)
  };
  match listen_op(scope, options) {
    Ok(value) => value.to_v8(scope, &mut ret),
    Err(error) => OpException::throw(error, scope),
  }
}

fn connect_tcp(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match connect_op(scope, &args) {
    Ok(value) => value.to_v8(scope, &mut ret),
    Err(error) => OpException::throw(error, scope),
  }
}

fn listen_op(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<New<Listener>, OpError> {
  let addr = if options.is_null_or_undefined() {
    crate::net::endpoint::loopback_bind()?
  } else {
    crate::net::endpoint::read_endpoint(
      scope,
      options,
      0,
      PORT_BIND,
      OPTIONS,
      OPTIONS_READ,
    )?
  };
  let reuse = crate::net::endpoint::reuse_flag(scope, options, OPTIONS_READ)?;
  let shared = match if reuse {
    bind_tcp_reuse(addr)
  } else {
    bind_tcp(addr)
  } {
    Ok(shared) => shared,
    Err(error) => {
      return Err(crate::errors::io_exception(scope, &error, BIND));
    }
  };
  Ok(New(Listener { shared }))
}

fn connect_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  if args.length() < 1 {
    return Err(OpError::type_(ARITY));
  }
  let target = crate::net::endpoint::destination(
    scope,
    args.get(0),
    1,
    None,
    PORT_DEST,
    ADDRESS,
    ADDRESS_READ,
  )?;
  settle(
    scope,
    Fail::Connect,
    move || connect_target(target).map(Deliver::Conn),
    Finish::Conn,
  )
}

pub(crate) fn address_value(
  scope: &mut v8::PinScope,
  addr: SocketAddr,
) -> Result<Js, OpError> {
  let object = v8::Object::new(scope);
  crate::net::endpoint::address_fields(
    scope,
    object,
    &addr.ip().to_string(),
    addr.port(),
  )
  .map_err(|_| OpError::type_(ADDRESS_READ))?;
  let value: v8::Local<v8::Value> = object.into();
  Ok(Js(v8::Global::new(scope, value)))
}

pub(crate) fn read_destination(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(Destination, usize), OpError> {
  if let Ok(buffer) = v8::Local::<v8::SharedArrayBuffer>::try_from(value) {
    let length = buffer.byte_length();
    if length > MAX_BUFFER {
      return Err(OpError::type_(TOO_LARGE));
    }
    return Ok((Destination::Shared(v8::Global::new(scope, buffer)), length));
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(value) {
    if view
      .buffer(scope)
      .is_some_and(|buffer| buffer.was_detached())
    {
      return Err(OpError::type_(DETACHED));
    }
    let length = view.byte_length();
    if length > MAX_BUFFER {
      return Err(OpError::type_(TOO_LARGE));
    }
    return Ok((Destination::View(v8::Global::new(scope, view)), length));
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(value) {
    if buffer.was_detached() {
      return Err(OpError::type_(DETACHED));
    }
    let length = buffer.byte_length();
    if length > MAX_BUFFER {
      return Err(OpError::type_(TOO_LARGE));
    }
    return Ok((Destination::Buffer(v8::Global::new(scope, buffer)), length));
  }
  Err(OpError::type_(DATA))
}

pub(crate) fn copy_source(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  crate::js::copy_buffer_source(
    scope,
    value,
    crate::js::BufferCopy::strict(MAX_BUFFER, TOO_LARGE, DETACHED, DATA),
  )
}

pub(crate) fn write_dest(
  scope: &mut v8::PinScope,
  dest: Destination,
  bytes: &[u8],
) -> Result<usize, Fail> {
  match dest {
    Destination::View(global) => {
      let view = v8::Local::new(scope, &global);
      if view
        .buffer(scope)
        .is_some_and(|buffer| buffer.was_detached())
        || view.byte_length() < bytes.len()
      {
        return Err(Fail::Detached);
      }
      if bytes.is_empty() {
        return Ok(0);
      }
      let data = view.data();
      if data.is_null() {
        return Err(Fail::Detached);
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
      Ok(bytes.len())
    }
    Destination::Buffer(global) => {
      let buffer = v8::Local::new(scope, &global);
      write_buffer(
        buffer.was_detached(),
        buffer.byte_length(),
        buffer.data().map(std::ptr::NonNull::as_ptr),
        bytes,
      )
    }
    Destination::Shared(global) => {
      let buffer = v8::Local::new(scope, &global);
      let store = buffer.get_backing_store();
      write_buffer(
        false,
        buffer.byte_length(),
        store.data().map(std::ptr::NonNull::as_ptr),
        bytes,
      )
    }
  }
}

fn write_buffer(
  detached: bool,
  length: usize,
  data: Option<*mut std::ffi::c_void>,
  bytes: &[u8],
) -> Result<usize, Fail> {
  if detached || length < bytes.len() {
    return Err(Fail::Detached);
  }
  if bytes.is_empty() {
    return Ok(0);
  }
  let Some(data) = data else {
    return Err(Fail::Detached);
  };
  // Safety: `bytes` fits `length`, and the caller keeps the store alive.
  unsafe {
    std::ptr::copy_nonoverlapping(
      bytes.as_ptr(),
      data.cast::<u8>(),
      bytes.len(),
    );
  }
  Ok(bytes.len())
}

fn apply<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  finish: Finish,
  value: Deliver,
) -> Result<v8::Local<'s, v8::Value>, Fail> {
  match (finish, value) {
    (Finish::Count, Deliver::Count(count)) => {
      Ok(v8::Number::new(scope, count as f64).into())
    }
    (Finish::Read(_), Deliver::Eof) => Ok(v8::null(scope).into()),
    (Finish::Read(dest), Deliver::Bytes(bytes)) => {
      let count = write_dest(scope, dest, &bytes)?;
      Ok(v8::Number::new(scope, count as f64).into())
    }
    (Finish::Conn, Deliver::Conn(parts)) => conn_value(scope, parts),
    _ => Err(Fail::Read),
  }
}

fn conn_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parts: ConnParts,
) -> Result<v8::Local<'s, v8::Value>, Fail> {
  let shared = Arc::new(ConnShared {
    stream: Mutex::new(Some(parts.stream)),
    local: parts.local,
    remote: parts.remote,
    closed: AtomicBool::new(false),
    reading: AtomicBool::new(false),
    writing: AtomicBool::new(false),
  });
  track_conn(&shared);
  // Safety: `TcpConn::install` cached this realm's `TcpConn` template.
  let object = unsafe { wrap_instance(scope, TcpConn { shared }) };
  Ok(object.into())
}

fn settle(
  scope: &mut v8::PinScope,
  panicked: Fail,
  work: impl FnOnce() -> Result<Deliver, Fail> + Send + 'static,
  finish: Finish,
) -> Result<Js, OpError> {
  crate::event_loop::jobs::settle(
    scope, NO_PROMISE, panicked, work, finish, apply, fail_value,
  )
}

fn pace(
  scope: &mut v8::PinScope,
  panicked: Fail,
  step: Step<Result<Deliver, Fail>>,
  finish: Finish,
) -> Result<Js, OpError> {
  crate::event_loop::jobs::settle_paced(
    scope, NO_PROMISE, panicked, IO_WAIT, step, finish, apply, fail_value,
  )
}

pub(crate) fn resolved_count(
  scope: &mut v8::PinScope,
  count: usize,
) -> Result<Js, OpError> {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Err(OpError::type_(NO_PROMISE));
  };
  let value = v8::Number::new(scope, count as f64).into();
  let _ = resolver.resolve(scope, value);
  let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
  Ok(Js(v8::Global::new(scope, promise)))
}

pub(crate) fn rejected(
  scope: &mut v8::PinScope,
  message: &str,
) -> Result<Js, OpError> {
  crate::errors::reject(scope, "Busy", message, NO_PROMISE)
}

pub(crate) fn fail_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  fail: &Fail,
) -> v8::Local<'s, v8::Value> {
  match fail {
    Fail::Closed => crate::errors::construct(scope, "BadResource", CLOSED),
    Fail::Class { class, code } => {
      crate::errors::class_value(scope, *class, *code)
    }
    Fail::Io {
      message,
      code,
      type_error,
    } => crate::errors::coded_message(scope, message, *code, *type_error),
    Fail::Denied { name, message } => {
      crate::errors::denied_value(scope, name, message)
    }
    other => error_value(scope, other.message()),
  }
}

use crate::js::define_function as define_fn;
use crate::js::error_exception as error_value;
use crate::js::relocate_constructor as move_constructor;

#[cfg(test)]
mod tests {
  use std::io::{Read, Write};
  use std::time::Duration;

  use super::{Fail, accept_conn, bind_tcp, read_conn, write_conn};

  fn read_exact(conn: &super::ConnShared, length: usize) -> Vec<u8> {
    let mut got = Vec::new();
    while got.len() < length {
      match read_conn(conn, length - got.len()).unwrap() {
        super::Deliver::Bytes(chunk) => got.extend(chunk),
        super::Deliver::Eof => panic!("eof at {}", got.len()),
        _ => panic!("unexpected read"),
      }
    }
    got
  }

  #[test]
  fn local_sockets_exchange_bytes() {
    let listener = bind_tcp("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = listener.bound.port();
    assert_ne!(port, 0);
    let payload: Vec<u8> = (0..1000).map(|index| (index % 256) as u8).collect();
    let sent = payload.clone();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream.write_all(&sent).unwrap();
      let mut reply = [0u8; 4];
      stream.read_exact(&mut reply).unwrap();
      assert_eq!(&reply, b"pong");
    });
    let conn = accept_conn(&listener).unwrap();
    let shared = std::sync::Arc::new(super::ConnShared {
      stream: std::sync::Mutex::new(Some(conn.stream)),
      local: conn.local,
      remote: conn.remote,
      closed: std::sync::atomic::AtomicBool::new(false),
      reading: std::sync::atomic::AtomicBool::new(false),
      writing: std::sync::atomic::AtomicBool::new(false),
    });
    super::track_conn(&shared);
    let got = read_exact(&shared, payload.len());
    assert_eq!(got, payload);
    assert_eq!(shared.remote.ip().to_string(), "127.0.0.1");
    assert_eq!(write_conn(&shared, b"pong").unwrap(), 4);
    client.join().unwrap();
  }

  #[test]
  fn close_unblocks_accept_and_read() {
    let listener = bind_tcp("127.0.0.1:0".parse().unwrap()).unwrap();
    let waiting = std::sync::Arc::clone(&listener);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      let _ = tx.send(accept_conn(&waiting));
    });
    std::thread::sleep(Duration::from_millis(30));
    assert!(!listener.mark_closed());
    let result = rx
      .recv_timeout(Duration::from_secs(2))
      .expect("accept did not finish");
    assert!(matches!(result, Err(Fail::Closed)));
    assert!(listener.mark_closed());

    let listener = bind_tcp("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = listener.bound.port();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      let stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      ready_tx.send(stream).unwrap();
    });
    let conn = accept_conn(&listener).unwrap();
    let _peer = ready_rx
      .recv_timeout(Duration::from_secs(2))
      .expect("client did not connect");
    let shared = std::sync::Arc::new(super::ConnShared {
      stream: std::sync::Mutex::new(Some(conn.stream)),
      local: conn.local,
      remote: conn.remote,
      closed: std::sync::atomic::AtomicBool::new(false),
      reading: std::sync::atomic::AtomicBool::new(false),
      writing: std::sync::atomic::AtomicBool::new(false),
    });
    let reading = std::sync::Arc::clone(&shared);
    let (read_tx, read_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      let _ = read_tx.send(read_conn(&reading, 8));
    });
    std::thread::sleep(Duration::from_millis(30));
    assert!(!shared.mark_closed());
    let read = read_rx
      .recv_timeout(Duration::from_secs(2))
      .expect("read did not finish");
    assert!(matches!(read, Err(Fail::Closed)));
    assert!(matches!(write_conn(&shared, &[1]), Err(Fail::Closed)));
    assert!(shared.mark_closed());
  }

  #[test]
  fn a_silent_peer_does_not_block_read_or_write() {
    let listener = bind_tcp("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = listener.bound.port();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let client = std::thread::spawn(move || {
      let _stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      let _ = release_rx.recv();
    });
    let conn = accept_conn(&listener).unwrap();
    let shared = std::sync::Arc::new(super::ConnShared {
      stream: std::sync::Mutex::new(Some(conn.stream)),
      local: conn.local,
      remote: conn.remote,
      closed: std::sync::atomic::AtomicBool::new(false),
      reading: std::sync::atomic::AtomicBool::new(false),
      writing: std::sync::atomic::AtomicBool::new(false),
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let reading = std::sync::Arc::clone(&shared);
    std::thread::spawn(move || {
      let mut io = super::ReadIo {
        stream: None,
        buf: Vec::new(),
      };
      let started = std::time::Instant::now();
      let pace = super::read_once(&reading, 8, &mut io);
      let _ = tx.send((matches!(pace, super::Pace::Later), started.elapsed()));
    });
    let (later, elapsed) = rx
      .recv_timeout(Duration::from_secs(2))
      .expect("a silent read blocked");
    assert!(later, "silent read finished");
    assert!(
      elapsed < Duration::from_millis(200),
      "silent read took {elapsed:?}"
    );

    let payload = vec![7u8; 4 * 1024 * 1024];
    let (tx, rx) = std::sync::mpsc::channel();
    let writing = std::sync::Arc::clone(&shared);
    std::thread::spawn(move || {
      let mut io = super::WriteIo {
        stream: None,
        offset: 0,
      };
      let started = std::time::Instant::now();
      let pace = super::write_once(&writing, &payload, &mut io);
      let _ = tx.send((
        matches!(pace, super::Pace::Ready(Err(_))),
        started.elapsed(),
      ));
    });
    let (failed, elapsed) = rx
      .recv_timeout(Duration::from_secs(2))
      .expect("a full write blocked");
    assert!(!failed, "write failed");
    assert!(
      elapsed < Duration::from_secs(2),
      "full write took {elapsed:?}"
    );
    let _ = release_tx.send(());
    client.join().unwrap();
  }

  #[test]
  fn clear_closes_only_this_thread() {
    let listener = bind_tcp("127.0.0.1:0".parse().unwrap()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      super::clear();
      tx.send(()).unwrap();
    });
    rx.recv_timeout(Duration::from_secs(2))
      .expect("other thread did not finish");
    assert!(!listener.is_closed());
    let port = listener.bound.port();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream.write_all(&[7]).unwrap();
    });
    let conn = accept_conn(&listener).unwrap();
    let shared = std::sync::Arc::new(super::ConnShared {
      stream: std::sync::Mutex::new(Some(conn.stream)),
      local: conn.local,
      remote: conn.remote,
      closed: std::sync::atomic::AtomicBool::new(false),
      reading: std::sync::atomic::AtomicBool::new(false),
      writing: std::sync::atomic::AtomicBool::new(false),
    });
    super::track_conn(&shared);
    let got = read_exact(&shared, 1);
    assert_eq!(got, vec![7]);
    client.join().unwrap();
    super::clear();
    assert!(listener.is_closed());
    assert!(shared.is_closed());
  }

  #[test]
  fn bind_rejects_an_unassigned_address() {
    let error = match bind_tcp("192.0.2.1:0".parse().unwrap()) {
      Err(error) => error,
      Ok(_) => panic!("bind succeeded"),
    };
    assert_eq!(
      error.kind(),
      std::io::ErrorKind::AddrNotAvailable,
      "{error}"
    );
  }
}

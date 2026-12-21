//! Optional `Yuzuko` HTTP server.
//!
//! The `http` feature installs `listenHttp`, `HttpServer`, and `HttpRequest`
//! on the main realm and on a dedicated worker. `accept` and `respond` run
//! on the host pool and settle on that realm's event loop. An accept or a
//! response write that would block returns the pool thread and polls again
//! after [`IO_WAIT`]. A client that sends nothing still rejects `accept`
//! after [`REQUEST_WAIT`].

use std::cell::RefCell;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, TcpListener as StdListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use rustls::ServerConfig;
use yuzuko_macros::op;

use crate::event_loop::jobs::{Pace, Step};
use crate::net::http_tunnel::{self, Pipe, Transport, TunnelFail};
use crate::op::{FromV8, Js, New, OpError, OpException, ToV8, wrap_instance};

const MAX_HEAD: usize = 65_536;
const MAX_BODY: usize = 1_048_576;
const MAX_TARGET: usize = 8_192;
const IO_WAIT: Duration = Duration::from_millis(50);
/// How long an accepted connection has to deliver its whole request. A
/// client that sends nothing, or sends slowly, cannot hold `accept`.
const REQUEST_WAIT: Duration = Duration::from_secs(10);

const OPTIONS: &str = "Options must be an object.";
const OPTIONS_READ: &str = "The options could not be read.";
const PORT_BIND: &str = "The port must be an integer from 0 through 65535.";
const BIND: &str = "The socket could not bind.";
const CLOSED: &str = "The socket is closed.";
const DATA: &str = "The data must be a string or a BufferSource.";
const DETACHED: &str = "The buffer is detached.";
const TOO_LARGE: &str = "The data is too large.";
const REQUEST_LARGE: &str = "The request is too large.";
const REQUEST: &str = "The request could not be read.";
const ACCEPT: &str = "The connection could not be accepted.";
const WRITE_ERR: &str = "The response could not be written.";
const BUSY_ACCEPT: &str = "An accept is already waiting.";
const BUSY_RESPOND: &str = "A response is already waiting.";
const ALREADY: &str = "The response was already sent.";
const STATUS: &str = "The status must be an integer from 200 through 599.";
const NO_BODY: &str = "A 204 or 304 response cannot have a body.";
const NO_PROMISE: &str = "The socket operation failed.";
const TEXT_TYPE: &str = "text/plain;charset=UTF-8";
const BYTE_TYPE: &str = "application/octet-stream";
const HEADERS: &str = "The headers must be an object.";
const TOO_MANY_HEADERS: &str = "There are too many headers.";
const HEADER_SET: &str = "The header cannot be set.";
const HEADER_NAME: &str = "The header name is invalid.";
const HEADER_VALUE: &str = "The header value is invalid.";
const TLS_OBJECT: &str = "tls must be an object.";
const MAX_HEADERS: usize = 64;

thread_local! {
  static OPEN: RefCell<Vec<Live>> = const { RefCell::new(Vec::new()) };
}

enum Live {
  Server(Weak<ServerShared>),
  Request(Weak<RequestShared>),
}

struct ServerShared {
  listener: Mutex<Option<StdListener>>,
  bound: SocketAddr,
  closed: AtomicBool,
  accepting: AtomicBool,
  tls: Option<Arc<ServerConfig>>,
}

struct RequestShared {
  stream: Mutex<Option<Transport>>,
  method: String,
  url: String,
  body: Vec<u8>,
  closed: AtomicBool,
  sent: AtomicBool,
  responding: AtomicBool,
  /// Server span token. Taken once by `respond` or by `Drop`.
  ticket: Mutex<Option<u64>>,
}

#[derive(Debug)]
struct RequestParts {
  transport: Transport,
  method: String,
  url: String,
  body: Vec<u8>,
  version: String,
  secure: bool,
  traceparent: Option<String>,
  tracestate: Option<String>,
  received: Instant,
  server: SocketAddr,
}

struct Head {
  method: String,
  url: String,
  content_length: usize,
  version: String,
  traceparent: Option<String>,
  tracestate: Option<String>,
}

impl ServerShared {
  fn is_closed(&self) -> bool {
    self.closed.load(Ordering::Acquire)
  }

  /// Returns whether the server was already closed.
  fn mark_closed(&self) -> bool {
    let already = self.closed.swap(true, Ordering::AcqRel);
    if !already {
      let mut slot = lock(&self.listener);
      slot.take();
    }
    already
  }
}

impl RequestShared {
  fn is_closed(&self) -> bool {
    self.closed.load(Ordering::Acquire)
  }

  /// Returns whether the request was already closed.
  fn mark_closed(&self) -> bool {
    let already = self.closed.swap(true, Ordering::AcqRel);
    if !already {
      let stream = {
        let mut slot = lock(&self.stream);
        slot.take()
      };
      if let Some(mut transport) = stream {
        transport.shutdown();
      }
    }
    already
  }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

struct HoldAccept(Arc<ServerShared>);

impl Drop for HoldAccept {
  fn drop(&mut self) {
    self.0.accepting.store(false, Ordering::Release);
  }
}

struct HoldRespond(Arc<RequestShared>);

impl Drop for HoldRespond {
  fn drop(&mut self) {
    self.0.responding.store(false, Ordering::Release);
  }
}

enum Phase {
  Handshake,
  Sniff,
  Http1,
  H2(Box<http_tunnel::H2Read>),
}

struct AcceptIo {
  wait: Duration,
  deadline: Option<Instant>,
  pipe: Option<Pipe>,
  phase: Phase,
  buf: Vec<u8>,
  secure: bool,
}

struct RespondIo {
  stream: Option<Transport>,
  bytes: Vec<u8>,
  offset: usize,
  status: u16,
  content_type: String,
  extra: Vec<(String, String)>,
  body: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
enum Fail {
  Closed,
  Accept,
  Request,
  TooLarge,
  Write,
  /// A write that returned zero. The class is `WriteZero`, and the message
  /// stays the HTTP sentence rather than the socket sentence.
  Zero,
  Class {
    class: crate::net::error::Class,
    code: Option<&'static str>,
  },
  /// An operating-system failure with no socket class. `InvalidInput` is a
  /// `TypeError`. A request read that is not `InvalidInput` stays `Request`.
  Io {
    message: &'static str,
    code: Option<&'static str>,
    type_error: bool,
  },
}

impl Fail {
  fn message(self) -> &'static str {
    match self {
      Self::Closed => CLOSED,
      Self::Accept => ACCEPT,
      Self::Request => REQUEST,
      Self::TooLarge => REQUEST_LARGE,
      Self::Write | Self::Zero => WRITE_ERR,
      Self::Class { class, .. } => class.message(),
      Self::Io { message, .. } => message,
    }
  }
}

fn io_fail(error: io::Error, generic: Fail) -> Fail {
  match crate::net::error::map_io(&error) {
    crate::net::error::Mapped::Class { class, code } => {
      Fail::Class { class, code }
    }
    crate::net::error::Mapped::Generic {
      type_error: false, ..
    } if matches!(generic, Fail::Request) => Fail::Request,
    crate::net::error::Mapped::Generic { code, type_error } => Fail::Io {
      message: generic.message(),
      code,
      type_error,
    },
  }
}

enum Deliver {
  Request(RequestParts),
}

fn track(live: Live) {
  OPEN.with(|open| {
    let mut open = open.borrow_mut();
    open.retain(|item| match item {
      Live::Server(weak) => weak.strong_count() > 0,
      Live::Request(weak) => weak.strong_count() > 0,
    });
    open.push(live);
  });
}

pub(crate) fn clear() {
  let open = OPEN.with(|open| std::mem::take(&mut *open.borrow_mut()));
  for live in open {
    match live {
      Live::Server(weak) => {
        if let Some(shared) = weak.upgrade() {
          let _ = shared.mark_closed();
        }
      }
      Live::Request(weak) => {
        if let Some(shared) = weak.upgrade() {
          let _ = shared.mark_closed();
        }
      }
    }
  }
}

#[cfg(test)]
fn bind_http(addr: SocketAddr) -> io::Result<Arc<ServerShared>> {
  bind_http_with(addr, false, None)
}

fn bind_http_with(
  addr: SocketAddr,
  reuse: bool,
  tls: Option<Arc<ServerConfig>>,
) -> io::Result<Arc<ServerShared>> {
  let listener = if reuse {
    crate::net::bind::tcp_listener(addr)?
  } else if addr.is_ipv6() {
    crate::net::bind::tcp_listener_ipv6(addr)?
  } else {
    StdListener::bind(addr)?
  };
  finish_http(listener, tls)
}

fn finish_http(
  listener: StdListener,
  tls: Option<Arc<ServerConfig>>,
) -> io::Result<Arc<ServerShared>> {
  listener.set_nonblocking(true)?;
  let bound = listener.local_addr()?;
  let shared = Arc::new(ServerShared {
    listener: Mutex::new(Some(listener)),
    bound,
    closed: AtomicBool::new(false),
    accepting: AtomicBool::new(false),
    tls,
  });
  track(Live::Server(Arc::downgrade(&shared)));
  Ok(shared)
}

fn configure(stream: &TcpStream) -> io::Result<()> {
  stream.set_nonblocking(true)?;
  let _ = stream.set_nodelay(true);
  Ok(())
}

#[cfg(test)]
fn accept_request(shared: &ServerShared) -> Result<RequestParts, Fail> {
  accept_request_within(shared, REQUEST_WAIT)
}

#[cfg(test)]
fn accept_request_within(
  shared: &ServerShared,
  wait: Duration,
) -> Result<RequestParts, Fail> {
  let mut io = AcceptIo {
    wait,
    deadline: None,
    pipe: None,
    phase: Phase::Sniff,
    buf: Vec::new(),
    secure: false,
  };
  loop {
    match accept_once(shared, &mut io) {
      Pace::Ready(result) => return result,
      Pace::Later => std::thread::sleep(IO_WAIT),
    }
  }
}

enum Advance {
  Continue,
  Done(Box<Pace<Result<RequestParts, Fail>>>),
}

fn done(pace: Pace<Result<RequestParts, Fail>>) -> Advance {
  Advance::Done(Box::new(pace))
}

fn accept_once(
  shared: &ServerShared,
  io: &mut AcceptIo,
) -> Pace<Result<RequestParts, Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if io.pipe.is_none() && !matches!(io.phase, Phase::H2(_)) {
    match take_connection(shared) {
      Pace::Later => return Pace::Later,
      Pace::Ready(Err(fail)) => return Pace::Ready(Err(fail)),
      Pace::Ready(Ok(stream)) => {
        if let Err(error) = configure(&stream) {
          return Pace::Ready(Err(io_fail(error, Fail::Accept)));
        }
        io.deadline = Some(Instant::now() + io.wait);
        io.secure = shared.tls.is_some();
        match Pipe::open(stream, shared.tls.clone()) {
          Ok(pipe) => {
            io.phase = if io.secure {
              Phase::Handshake
            } else {
              Phase::Sniff
            };
            io.pipe = Some(pipe);
          }
          Err(_) => return Pace::Ready(Err(Fail::Request)),
        }
      }
    }
  }
  // A handshake or a preface that makes no progress must not spin.
  for _ in 0..8 {
    match advance(shared, io) {
      Advance::Continue => {}
      Advance::Done(pace) => return *pace,
    }
  }
  later_if_open(shared, io)
}

fn later_if_open(
  shared: &ServerShared,
  io: &AcceptIo,
) -> Pace<Result<RequestParts, Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if io
    .deadline
    .is_some_and(|deadline| Instant::now() >= deadline)
  {
    return Pace::Ready(Err(Fail::Request));
  }
  Pace::Later
}

fn advance(shared: &ServerShared, io: &mut AcceptIo) -> Advance {
  if shared.is_closed() {
    return done(Pace::Ready(Err(Fail::Closed)));
  }
  if matches!(io.phase, Phase::Http1) {
    return done(read_accepted(shared, io));
  }
  if matches!(io.phase, Phase::H2(_)) {
    return done(read_h2(shared, io));
  }
  if matches!(io.phase, Phase::Handshake) {
    return handshake_step(shared, io);
  }
  sniff_step(shared, io)
}

fn handshake_step(shared: &ServerShared, io: &mut AcceptIo) -> Advance {
  let Some(pipe) = io.pipe.as_mut() else {
    return done(Pace::Ready(Err(Fail::Request)));
  };
  match pipe.poll_handshake() {
    Ok(true) => {
      if pipe.is_h2() {
        let Some(pipe) = io.pipe.take() else {
          return done(Pace::Ready(Err(Fail::Request)));
        };
        io.phase = Phase::H2(Box::new(http_tunnel::begin(pipe)));
      } else {
        io.phase = Phase::Http1;
      }
      Advance::Continue
    }
    Ok(false) => Advance::Continue,
    Err(error) if error.kind() == ErrorKind::Interrupted => Advance::Continue,
    Err(error) => done(handshake_error(shared, io, error)),
  }
}

fn handshake_error(
  shared: &ServerShared,
  io: &AcceptIo,
  error: io::Error,
) -> Pace<Result<RequestParts, Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if !crate::net::endpoint::is_io_retry(error.kind()) {
    return Pace::Ready(Err(Fail::Request));
  }
  if io
    .deadline
    .is_some_and(|deadline| Instant::now() >= deadline)
  {
    return Pace::Ready(Err(Fail::Request));
  }
  Pace::Later
}

fn sniff_step(shared: &ServerShared, io: &mut AcceptIo) -> Advance {
  let Some(deadline) = io.deadline else {
    return done(Pace::Ready(Err(Fail::Request)));
  };
  match http_tunnel::preface_decision(&io.buf) {
    Some(true) => {
      let Some(mut pipe) = io.pipe.take() else {
        return done(Pace::Ready(Err(Fail::Request)));
      };
      pipe.push_pending(&io.buf);
      io.buf.clear();
      io.phase = Phase::H2(Box::new(http_tunnel::begin(pipe)));
      Advance::Continue
    }
    Some(false) => {
      io.phase = Phase::Http1;
      Advance::Continue
    }
    None => match read_chunk(io, &shared.closed, deadline) {
      Pace::Later => done(Pace::Later),
      Pace::Ready(Err(fail)) => done(Pace::Ready(Err(fail))),
      Pace::Ready(Ok(0)) => done(Pace::Ready(Err(if shared.is_closed() {
        Fail::Closed
      } else {
        Fail::Request
      }))),
      Pace::Ready(Ok(_)) => Advance::Continue,
    },
  }
}

fn read_h2(
  shared: &ServerShared,
  io: &mut AcceptIo,
) -> Pace<Result<RequestParts, Fail>> {
  let secure = io.secure;
  let result = {
    let Phase::H2(read) = &mut io.phase else {
      return Pace::Ready(Err(Fail::Request));
    };
    http_tunnel::poll_request(read)
  };
  match result {
    Pace::Later => later_if_open(shared, io),
    Pace::Ready(Err(fail)) => {
      if shared.is_closed() {
        Pace::Ready(Err(Fail::Closed))
      } else {
        Pace::Ready(Err(tunnel_fail(fail)))
      }
    }
    Pace::Ready(Ok(prepared)) => {
      Pace::Ready(Ok(parts_from_prepared(shared, secure, prepared, "2")))
    }
  }
}

fn parts_from_prepared(
  shared: &ServerShared,
  secure: bool,
  prepared: http_tunnel::Prepared,
  version: &str,
) -> RequestParts {
  RequestParts {
    transport: prepared.transport,
    method: prepared.method,
    url: prepared.url,
    body: prepared.body,
    version: version.to_string(),
    secure,
    traceparent: prepared.traceparent,
    tracestate: prepared.tracestate,
    received: Instant::now(),
    server: shared.bound,
  }
}

fn tunnel_fail(fail: TunnelFail) -> Fail {
  match fail {
    TunnelFail::Request => Fail::Request,
    TunnelFail::TooLarge => Fail::TooLarge,
    TunnelFail::Write => Fail::Write,
  }
}

fn take_connection(shared: &ServerShared) -> Pace<Result<TcpStream, Fail>> {
  let listener = {
    let slot = lock(&shared.listener);
    let Some(listener) = slot.as_ref() else {
      return Pace::Ready(Err(Fail::Closed));
    };
    // Windows does not carry non-blocking mode to a duplicated socket, and a
    // blocking accept would not see `close`.
    let clone = match listener.try_clone() {
      Ok(clone) => clone,
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Accept))),
    };
    if let Err(error) = clone.set_nonblocking(true) {
      return Pace::Ready(Err(io_fail(error, Fail::Accept)));
    }
    clone
  };
  loop {
    if shared.is_closed() {
      return Pace::Ready(Err(Fail::Closed));
    }
    match listener.accept() {
      Ok((stream, _peer)) => {
        if shared.is_closed() {
          return Pace::Ready(Err(Fail::Closed));
        }
        return Pace::Ready(Ok(stream));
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

fn read_accepted(
  shared: &ServerShared,
  io: &mut AcceptIo,
) -> Pace<Result<RequestParts, Fail>> {
  let Some(deadline) = io.deadline else {
    return Pace::Ready(Err(Fail::Request));
  };
  loop {
    if shared.is_closed() {
      return Pace::Ready(Err(Fail::Closed));
    }
    let head = match parse_head(&io.buf) {
      Ok(head) => head,
      Err(fail) => return Pace::Ready(Err(fail)),
    };
    if let Some((owned, start)) = head {
      let length = owned.content_length;
      if io.buf.len() >= start + length {
        let body = io.buf[start..start + length].to_vec();
        let Some(pipe) = io.pipe.take() else {
          return Pace::Ready(Err(Fail::Request));
        };
        return Pace::Ready(Ok(RequestParts {
          transport: Transport::Http1(pipe),
          method: owned.method,
          url: owned.url,
          body,
          version: owned.version,
          secure: io.secure,
          traceparent: owned.traceparent,
          tracestate: owned.tracestate,
          received: Instant::now(),
          server: shared.bound,
        }));
      }
    }
    if Instant::now() >= deadline {
      return Pace::Ready(Err(Fail::Request));
    }
    match read_chunk(io, &shared.closed, deadline) {
      Pace::Later => return Pace::Later,
      Pace::Ready(Err(fail)) => return Pace::Ready(Err(fail)),
      Pace::Ready(Ok(0)) => {
        return Pace::Ready(Err(if shared.is_closed() {
          Fail::Closed
        } else {
          Fail::Request
        }));
      }
      Pace::Ready(Ok(_)) => {}
    }
  }
}

fn read_chunk(
  io: &mut AcceptIo,
  closed: &AtomicBool,
  deadline: Instant,
) -> Pace<Result<usize, Fail>> {
  let Some(pipe) = io.pipe.as_mut() else {
    return Pace::Ready(Err(Fail::Request));
  };
  let mut chunk = [0u8; 8192];
  loop {
    if closed.load(Ordering::Acquire) {
      return Pace::Ready(Err(Fail::Closed));
    }
    match pipe.read_some(&mut chunk) {
      Ok(0) if closed.load(Ordering::Acquire) => {
        return Pace::Ready(Err(Fail::Closed));
      }
      Ok(0) => return Pace::Ready(Ok(0)),
      Ok(count) => {
        io.buf.extend_from_slice(&chunk[..count]);
        return Pace::Ready(Ok(count));
      }
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        if closed.load(Ordering::Acquire) {
          return Pace::Ready(Err(Fail::Closed));
        }
        if Instant::now() >= deadline {
          return Pace::Ready(Err(Fail::Request));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        return Pace::Later;
      }
      Err(_) if closed.load(Ordering::Acquire) => {
        return Pace::Ready(Err(Fail::Closed));
      }
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Request))),
    }
  }
}

/// Parses the request head with httparse once `buf` holds all of it.
/// Returns the head and the offset of the body, or `None` while the head is
/// still incomplete.
fn parse_head(buf: &[u8]) -> Result<Option<(Head, usize)>, Fail> {
  // The shortest header line is `a:` and a line end, so this many slots
  // cannot run out before the head reaches MAX_HEAD.
  let mut headers = vec![httparse::EMPTY_HEADER; MAX_HEAD / 3];
  let mut request = httparse::Request::new(&mut headers);
  let start = match request.parse(buf) {
    Ok(httparse::Status::Complete(start)) => start,
    Ok(httparse::Status::Partial) if buf.len() > MAX_HEAD => {
      return Err(Fail::TooLarge);
    }
    Ok(httparse::Status::Partial) => return Ok(None),
    Err(httparse::Error::TooManyHeaders) => return Err(Fail::TooLarge),
    Err(_) => return Err(Fail::Request),
  };
  if start > MAX_HEAD {
    return Err(Fail::TooLarge);
  }
  let (Some(method), Some(target)) = (request.method, request.path) else {
    return Err(Fail::Request);
  };
  if method.len() > 64 || !target.starts_with('/') || target.len() > MAX_TARGET
  {
    return Err(Fail::Request);
  }
  let version = match request.version {
    Some(0) => "1.0",
    Some(1) => "1.1",
    _ => return Err(Fail::Request),
  };
  let mut content_length: Option<usize> = None;
  let mut traceparent = None;
  let mut tracestate = None;
  for header in request.headers.iter() {
    let value = std::str::from_utf8(header.value)
      .map_err(|_| Fail::Request)?
      .trim();
    if header.name.eq_ignore_ascii_case("content-length") {
      let parsed = parse_content_length(value)?;
      if content_length.is_some_and(|existing| existing != parsed) {
        return Err(Fail::Request);
      }
      content_length = Some(parsed);
    } else if header.name.eq_ignore_ascii_case("transfer-encoding")
      && !is_identity(value)
    {
      return Err(Fail::Request);
    } else if traceparent.is_none()
      && header.name.eq_ignore_ascii_case("traceparent")
    {
      traceparent = Some(value.to_string());
    } else if tracestate.is_none()
      && header.name.eq_ignore_ascii_case("tracestate")
    {
      tracestate = Some(value.to_string());
    }
  }
  let head = Head {
    method: method.to_string(),
    url: target.to_string(),
    content_length: content_length.unwrap_or(0),
    version: version.to_string(),
    traceparent,
    tracestate,
  };
  Ok(Some((head, start)))
}

fn parse_content_length(value: &str) -> Result<usize, Fail> {
  if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
    return Err(Fail::Request);
  }
  let number: u64 = value.parse().map_err(|_| Fail::Request)?;
  if number > MAX_BODY as u64 {
    return Err(Fail::TooLarge);
  }
  Ok(number as usize)
}

fn is_identity(value: &str) -> bool {
  let mut saw = false;
  for coding in value.split(',') {
    let coding = coding.trim();
    if coding.is_empty() || !coding.eq_ignore_ascii_case("identity") {
      return false;
    }
    saw = true;
  }
  saw
}

fn is_token(value: &str) -> bool {
  !value.is_empty()
    && value.bytes().all(|byte| {
      matches!(
        byte,
        b'0'..=b'9'
          | b'A'..=b'Z'
          | b'a'..=b'z'
          | b'!'
          | b'#'
          | b'$'
          | b'%'
          | b'&'
          | b'\''
          | b'*'
          | b'+'
          | b'-'
          | b'.'
          | b'^'
          | b'_'
          | b'`'
          | b'|'
          | b'~'
      )
    })
}

fn response_headers(
  scope: &mut v8::PinScope,
  headers: Option<v8::Local<v8::Value>>,
  default_type: &str,
) -> Result<(String, Vec<(String, String)>), OpError> {
  let Some(value) = headers else {
    return Ok((default_type.to_owned(), Vec::new()));
  };
  if value.is_null_or_undefined() {
    return Ok((default_type.to_owned(), Vec::new()));
  }
  if value.is_array() || !value.is_object() {
    return Err(OpError::type_(HEADERS));
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(HEADERS));
  };
  let names = header_names(scope, object)?;
  if names.len() > MAX_HEADERS {
    return Err(OpError::type_(TOO_MANY_HEADERS));
  }
  let mut content_type = default_type.to_owned();
  let mut extra = Vec::new();
  for name in names {
    if !is_token(&name) {
      return Err(OpError::type_(HEADER_NAME));
    }
    let field = header_field(scope, object, &name)?;
    let lower = name.to_ascii_lowercase();
    if matches!(
      lower.as_str(),
      "content-length" | "transfer-encoding" | "connection"
    ) {
      return Err(OpError::type_(HEADER_SET));
    }
    let text = header_text(scope, field)?;
    if lower == "content-type" {
      content_type = text;
    } else {
      extra.push((name, text));
    }
  }
  Ok((content_type, extra))
}

fn header_names(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<String>, OpError> {
  enum Outcome {
    Names(v8::Global<v8::Array>),
    Throw(v8::Global<v8::Value>),
    Missing,
  }
  let outcome = {
    v8::tc_scope!(let tc, scope);
    let object = v8::Local::new(tc, object);
    let mut builder = v8::GetPropertyNamesArgsBuilder::new();
    let listed = builder
      .mode(v8::KeyCollectionMode::OwnOnly)
      .property_filter(
        v8::PropertyFilter::ONLY_ENUMERABLE | v8::PropertyFilter::SKIP_SYMBOLS,
      )
      .key_conversion(v8::KeyConversionMode::ConvertToString)
      .build();
    match object.get_own_property_names(tc, listed) {
      Some(names) => Outcome::Names(v8::Global::new(tc, names)),
      None => {
        if let Some(exception) = tc.exception() {
          Outcome::Throw(v8::Global::new(tc, exception))
        } else {
          Outcome::Missing
        }
      }
    }
  };
  let names = match outcome {
    Outcome::Names(names) => v8::Local::new(scope, names),
    Outcome::Throw(exception) => {
      return Err(OpError::thrown(scope, v8::Local::new(scope, exception)));
    }
    Outcome::Missing => return Err(OpError::type_(OPTIONS_READ)),
  };
  let length = names.length();
  let mut keys = Vec::with_capacity(length as usize);
  for index in 0..length {
    let Some(value) = names.get_index(scope, index) else {
      return Err(OpError::type_(OPTIONS_READ));
    };
    if !value.is_string() {
      return Err(OpError::type_(HEADER_NAME));
    }
    let Ok(text) = v8::Local::<v8::String>::try_from(value) else {
      return Err(OpError::type_(HEADER_NAME));
    };
    keys.push(text.to_rust_string_lossy(scope));
  }
  Ok(keys)
}

fn header_field<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let Some(key) = v8::String::new(scope, name) else {
    return Err(OpError::type_(HEADER_NAME));
  };
  enum Outcome {
    Value(v8::Global<v8::Value>),
    Throw(v8::Global<v8::Value>),
    Missing,
  }
  let outcome = {
    v8::tc_scope!(let tc, scope);
    let object = v8::Local::new(tc, object);
    let key = v8::Local::new(tc, key);
    match object.get(tc, key.into()) {
      Some(value) => Outcome::Value(v8::Global::new(tc, value)),
      None => {
        if let Some(exception) = tc.exception() {
          Outcome::Throw(v8::Global::new(tc, exception))
        } else {
          Outcome::Missing
        }
      }
    }
  };
  match outcome {
    Outcome::Value(value) => Ok(v8::Local::new(scope, value)),
    Outcome::Throw(exception) => {
      Err(OpError::thrown(scope, v8::Local::new(scope, exception)))
    }
    Outcome::Missing => Err(OpError::type_(OPTIONS_READ)),
  }
}

fn header_text(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  if !value.is_string() {
    return Err(OpError::type_(HEADER_VALUE));
  }
  let Ok(text) = v8::Local::<v8::String>::try_from(value) else {
    return Err(OpError::type_(HEADER_VALUE));
  };
  let text = text.to_rust_string_lossy(scope);
  if !header_text_ok(&text) {
    return Err(OpError::type_(HEADER_VALUE));
  }
  Ok(text)
}

fn header_text_ok(value: &str) -> bool {
  !value
    .bytes()
    .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
}

/// RFC 9110 15.3.5 and 15.4.5: a 204 or 304 response ends after its
/// header section, and a 204 response does not send `Content-Length`.
fn bodiless(status: u16) -> bool {
  matches!(status, 204 | 304)
}

fn response_message(
  status: u16,
  content_type: &str,
  extra: &[(String, String)],
  body: &[u8],
) -> Vec<u8> {
  let mut head = format!("HTTP/1.1 {status} {}\r\n", reason(status));
  if !bodiless(status) {
    head.push_str(&format!(
      "Content-Length: {}\r\nContent-Type: {content_type}\r\n",
      body.len()
    ));
  }
  for (name, value) in extra {
    head.push_str(name);
    head.push_str(": ");
    head.push_str(value);
    head.push_str("\r\n");
  }
  head.push_str("Connection: close\r\n\r\n");
  let mut bytes = head.into_bytes();
  bytes.extend_from_slice(body);
  bytes
}

fn reason(status: u16) -> &'static str {
  match status {
    100 => "Continue",
    101 => "Switching Protocols",
    200 => "OK",
    201 => "Created",
    202 => "Accepted",
    204 => "No Content",
    206 => "Partial Content",
    301 => "Moved Permanently",
    302 => "Found",
    304 => "Not Modified",
    400 => "Bad Request",
    401 => "Unauthorized",
    403 => "Forbidden",
    404 => "Not Found",
    405 => "Method Not Allowed",
    408 => "Request Timeout",
    409 => "Conflict",
    411 => "Length Required",
    413 => "Content Too Large",
    500 => "Internal Server Error",
    501 => "Not Implemented",
    502 => "Bad Gateway",
    503 => "Service Unavailable",
    _ => "Status",
  }
}

#[cfg(test)]
fn write_shared(
  shared: &RequestShared,
  status: u16,
  content_type: &str,
  extra: &[(String, String)],
  body: &[u8],
) -> Result<(), Fail> {
  let mut io = RespondIo {
    stream: None,
    bytes: Vec::new(),
    offset: 0,
    status,
    content_type: content_type.to_string(),
    extra: extra.to_vec(),
    body: body.to_vec(),
  };
  loop {
    match respond_step(shared, &mut io) {
      Pace::Ready(result) => return result,
      Pace::Later => std::thread::sleep(IO_WAIT),
    }
  }
}

fn respond_step(
  shared: &RequestShared,
  io: &mut RespondIo,
) -> Pace<Result<(), Fail>> {
  if shared.is_closed() {
    return Pace::Ready(Err(Fail::Closed));
  }
  if io.stream.is_none() {
    let mut slot = lock(&shared.stream);
    let Some(transport) = slot.take() else {
      return Pace::Ready(Err(Fail::Closed));
    };
    match transport {
      Transport::Http1(pipe) => {
        io.bytes =
          response_message(io.status, &io.content_type, &io.extra, &io.body);
        io.stream = Some(Transport::Http1(pipe));
      }
      Transport::H2(mut session) => {
        if http_tunnel::queue_response(
          &mut session,
          io.status,
          &io.content_type,
          &io.extra,
          &io.body,
        )
        .is_err()
        {
          return Pace::Ready(Err(Fail::Write));
        }
        io.stream = Some(Transport::H2(session));
      }
    }
  }
  match io.stream.as_mut() {
    Some(Transport::Http1(pipe)) => {
      match write_some(pipe, &io.bytes, &mut io.offset, &shared.closed) {
        Pace::Later => Pace::Later,
        Pace::Ready(Err(fail)) => Pace::Ready(Err(fail)),
        Pace::Ready(Ok(())) => {
          let _ = pipe.shutdown_io();
          Pace::Ready(Ok(()))
        }
      }
    }
    Some(Transport::H2(session)) => match http_tunnel::poll_response(session) {
      Pace::Later => Pace::Later,
      Pace::Ready(Ok(())) => Pace::Ready(Ok(())),
      Pace::Ready(Err(fail)) => Pace::Ready(Err(tunnel_fail(fail))),
    },
    None => Pace::Ready(Err(Fail::Closed)),
  }
}

fn write_some(
  pipe: &mut Pipe,
  bytes: &[u8],
  offset: &mut usize,
  closed: &AtomicBool,
) -> Pace<Result<(), Fail>> {
  while *offset < bytes.len() {
    if closed.load(Ordering::Acquire) {
      return Pace::Ready(Err(Fail::Closed));
    }
    match pipe.write_some(&bytes[*offset..]) {
      Ok(0) => return Pace::Ready(Err(Fail::Zero)),
      Ok(count) => *offset += count,
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        if closed.load(Ordering::Acquire) {
          return Pace::Ready(Err(Fail::Closed));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        return Pace::Later;
      }
      Err(_) if closed.load(Ordering::Acquire) => {
        return Pace::Ready(Err(Fail::Closed));
      }
      Err(error) => return Pace::Ready(Err(io_fail(error, Fail::Write))),
    }
  }
  Pace::Ready(Ok(()))
}

pub struct Server {
  shared: Arc<ServerShared>,
}

unsafe impl v8::cppgc::GarbageCollected for Server {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"HttpServer"
  }
}

impl Drop for Server {
  fn drop(&mut self) {
    let _ = self.shared.mark_closed();
  }
}

pub struct Request {
  shared: Arc<RequestShared>,
}

unsafe impl v8::cppgc::GarbageCollected for Request {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"HttpRequest"
  }
}

impl Drop for Request {
  fn drop(&mut self) {
    if let Some(token) = take_ticket(&self.shared) {
      crate::telemetry::end_server(crate::telemetry::ServerEnd {
        token: crate::telemetry::SpanToken(token),
        status: None,
        response_len: 0,
        error: Some(String::from("dropped")),
      });
    }
    let _ = self.shared.mark_closed();
  }
}

#[op(name = "HttpServer")]
impl Server {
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
    let io = Mutex::new(AcceptIo {
      wait: REQUEST_WAIT,
      deadline: None,
      pipe: None,
      phase: Phase::Sniff,
      buf: Vec::new(),
      secure: false,
    });
    let step: Step<Result<Deliver, Fail>> = Arc::new(move || {
      let _busy = &hold;
      let mut io = lock(&io);
      match accept_once(&shared, &mut io) {
        Pace::Ready(result) => Pace::Ready(result.map(Deliver::Request)),
        Pace::Later => Pace::Later,
      }
    });
    let settled = crate::event_loop::jobs::settle_paced(
      scope,
      NO_PROMISE,
      Fail::Request,
      IO_WAIT,
      step,
      Finish::Request,
      apply,
      fail_value,
    );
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

#[op(name = "HttpRequest")]
impl Request {
  #[getter]
  fn method(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    string_value(scope, &self.shared.method)
  }

  #[getter]
  fn url(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    string_value(scope, &self.shared.url)
  }

  #[getter]
  fn body(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let Some(value) = uint8_array(scope, self.shared.body.clone()) else {
      return Err(OpError::type_(REQUEST));
    };
    let value: v8::Local<v8::Value> = value;
    Ok(Js(v8::Global::new(scope, value)))
  }

  fn respond(
    &self,
    scope: &mut v8::PinScope,
    body: v8::Local<v8::Value>,
    status: Option<v8::Local<v8::Value>>,
    headers: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    let (bytes, default_type) = payload_bytes(scope, body)?;
    let status = match status {
      Some(value) => to_status(scope, value)?,
      None => 200,
    };
    if bodiless(status) && !bytes.is_empty() {
      return Err(OpError::type_(NO_BODY));
    }
    let (content_type, extra) = response_headers(scope, headers, default_type)?;
    if self.shared.responding.load(Ordering::Acquire) {
      return rejected(scope, BUSY_RESPOND);
    }
    if self.shared.sent.load(Ordering::Acquire) {
      return Err(plain_error(scope, ALREADY));
    }
    if self.shared.is_closed() {
      return crate::errors::reject(scope, "BadResource", CLOSED, NO_PROMISE);
    }
    if self
      .shared
      .responding
      .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
      .is_err()
    {
      return rejected(scope, BUSY_RESPOND);
    }
    let response_len = bytes.len();
    let shared = Arc::clone(&self.shared);
    let settled =
      settle_respond(scope, shared, status, content_type, extra, bytes);
    if settled.is_err() {
      self.shared.responding.store(false, Ordering::Release);
    } else if let Some(token) = take_ticket(&self.shared) {
      crate::telemetry::end_server(crate::telemetry::ServerEnd {
        token: crate::telemetry::SpanToken(token),
        status: Some(status),
        response_len,
        error: None,
      });
    }
    settled
  }
}

fn take_ticket(shared: &RequestShared) -> Option<u64> {
  lock(&shared.ticket).take()
}

enum Finish {
  Request,
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  Server::install(scope);
  Request::install(scope);
  move_constructor(scope, "HttpServer");
  move_constructor(scope, "HttpRequest");
  let yuzuko = crate::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "listenHttp", 0, listen_http);
}

fn listen_http(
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

fn listen_op(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<New<Server>, OpError> {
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
  let tls = tls_config(scope, options)?;
  let shared = match bind_http_with(addr, reuse, tls) {
    Ok(shared) => shared,
    Err(error) => {
      return Err(crate::errors::io_exception(scope, &error, BIND));
    }
  };
  Ok(New(Server { shared }))
}

fn to_status(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u16, OpError> {
  let number = f64::from_v8(scope, value)?;
  if !number.is_finite()
    || number.fract() != 0.0
    || !(200.0..=599.0).contains(&number)
  {
    return Err(OpError::type_(STATUS));
  }
  Ok(number as u16)
}

fn payload_bytes(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(Vec<u8>, &'static str), OpError> {
  if value.is_string() {
    let text = String::from_v8(scope, value)?;
    if text.len() > MAX_BODY {
      return Err(OpError::type_(TOO_LARGE));
    }
    return Ok((text.into_bytes(), TEXT_TYPE));
  }
  Ok((copy_source(scope, value)?, BYTE_TYPE))
}

fn copy_source(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  crate::js::copy_buffer_source(
    scope,
    value,
    crate::js::BufferCopy::strict(MAX_BODY, TOO_LARGE, DETACHED, DATA),
  )
}

fn address_value(
  scope: &mut v8::PinScope,
  addr: SocketAddr,
) -> Result<Js, OpError> {
  let object = v8::Object::new(scope);
  let Some(key) = v8::String::new(scope, "hostname") else {
    return Err(OpError::type_(OPTIONS_READ));
  };
  let Some(hostname) = v8::String::new(scope, &addr.ip().to_string()) else {
    return Err(OpError::type_(OPTIONS_READ));
  };
  let _ = object.create_data_property(scope, key.into(), hostname.into());
  let Some(key) = v8::String::new(scope, "port") else {
    return Err(OpError::type_(OPTIONS_READ));
  };
  let port = v8::Integer::new(scope, i32::from(addr.port()));
  let _ = object.create_data_property(scope, key.into(), port.into());
  let value: v8::Local<v8::Value> = object.into();
  Ok(Js(v8::Global::new(scope, value)))
}

fn string_value(scope: &mut v8::PinScope, text: &str) -> Result<Js, OpError> {
  let Some(value) = v8::String::new(scope, text) else {
    return Err(OpError::type_(REQUEST));
  };
  let value: v8::Local<v8::Value> = value.into();
  Ok(Js(v8::Global::new(scope, value)))
}

fn uint8_array<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  bytes: Vec<u8>,
) -> Option<v8::Local<'s, v8::Value>> {
  crate::js::uint8_array(scope, bytes).map(|view| view.into())
}

fn tls_config(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<Option<Arc<ServerConfig>>, OpError> {
  if options.is_null_or_undefined() {
    return Ok(None);
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(options) else {
    return Ok(None);
  };
  let Some(value) = crate::js::read_field(scope, object, "tls", OPTIONS_READ)?
  else {
    return Ok(None);
  };
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  if value.is_array() || !value.is_object() {
    return Err(OpError::type_(TLS_OBJECT));
  }
  let Ok(tls) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(TLS_OBJECT));
  };
  let cert = pem_text(scope, tls, "cert", http_tunnel::TLS_CERT)?;
  let key = pem_text(scope, tls, "key", http_tunnel::TLS_KEY)?;
  match http_tunnel::server_config(&cert, &key) {
    Ok(config) => Ok(Some(config)),
    Err(message) => Err(OpError::type_(message)),
  }
}

fn pem_text(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  message: &'static str,
) -> Result<String, OpError> {
  let Some(value) = crate::js::read_field(scope, object, name, OPTIONS_READ)?
  else {
    return Err(OpError::type_(message));
  };
  if !value.is_string() {
    return Err(OpError::type_(message));
  }
  String::from_v8(scope, value).map_err(|_| OpError::type_(message))
}

fn request_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parts: RequestParts,
) -> Result<v8::Local<'s, v8::Value>, Fail> {
  let parent = crate::telemetry::read_context(scope);
  let span = crate::telemetry::begin_server(crate::telemetry::ServerCall {
    method: parts.method.clone(),
    target: parts.url.clone(),
    version: parts.version,
    scheme: if parts.secure {
      String::from("https")
    } else {
      String::from("http")
    },
    body_len: parts.body.len(),
    received: parts.received,
    server: parts.server,
    traceparent: parts.traceparent,
    tracestate: parts.tracestate,
    parent,
  });
  if let Some(span) = &span {
    crate::telemetry::publish_context(scope, &span.context);
  }
  let shared = Arc::new(RequestShared {
    stream: Mutex::new(Some(parts.transport)),
    method: parts.method,
    url: parts.url,
    body: parts.body,
    closed: AtomicBool::new(false),
    sent: AtomicBool::new(false),
    responding: AtomicBool::new(false),
    ticket: Mutex::new(span.map(|span| span.token.0)),
  });
  track(Live::Request(Arc::downgrade(&shared)));
  // Safety: `Request::install` cached this realm's `HttpRequest` template.
  let object = unsafe { wrap_instance(scope, Request { shared }) };
  Ok(object.into())
}

fn apply<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  finish: Finish,
  value: Deliver,
) -> Result<v8::Local<'s, v8::Value>, Fail> {
  let Finish::Request = finish;
  let Deliver::Request(parts) = value;
  request_value(scope, parts)
}

fn settle_respond(
  scope: &mut v8::PinScope,
  shared: Arc<RequestShared>,
  status: u16,
  content_type: String,
  extra: Vec<(String, String)>,
  body: Vec<u8>,
) -> Result<Js, OpError> {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Err(OpError::type_(NO_PROMISE));
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  let promise_global = v8::Global::new(scope, promise_value);
  let resolver_global = v8::Global::new(scope, resolver);
  let flag = Arc::clone(&shared);
  let hold = HoldRespond(Arc::clone(&shared));
  let io = Mutex::new(RespondIo {
    stream: None,
    bytes: Vec::new(),
    offset: 0,
    status,
    content_type,
    extra,
    body,
  });
  let step: Step<Result<(), Fail>> = Arc::new(move || {
    let _busy = &hold;
    let mut io = lock(&io);
    respond_step(&shared, &mut io)
  });
  crate::event_loop::jobs::drive(IO_WAIT, step, move |scope, result| {
    flag.responding.store(false, Ordering::Release);
    let resolver = v8::Local::new(scope, &resolver_global);
    let outcome = match result {
      Ok(value) => value,
      Err(()) => {
        let _ = flag.mark_closed();
        Err(Fail::Write)
      }
    };
    match outcome {
      Ok(()) => {
        flag.sent.store(true, Ordering::Release);
        {
          let mut slot = lock(&flag.stream);
          slot.take();
        }
        let _ = resolver.resolve(scope, v8::undefined(scope).into());
      }
      Err(fail) => {
        if !matches!(fail, Fail::Closed) {
          let _ = flag.mark_closed();
        }
        let error = fail_value(scope, &fail);
        let _ = resolver.reject(scope, error);
      }
    }
  });
  Ok(Js(promise_global))
}

fn rejected(scope: &mut v8::PinScope, message: &str) -> Result<Js, OpError> {
  crate::errors::reject(scope, "Busy", message, NO_PROMISE)
}

fn fail_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  fail: &Fail,
) -> v8::Local<'s, v8::Value> {
  match fail {
    Fail::Closed => crate::errors::construct(scope, "BadResource", CLOSED),
    Fail::Request => crate::errors::construct(scope, "Http", REQUEST),
    Fail::Zero => crate::errors::construct(scope, "WriteZero", WRITE_ERR),
    Fail::Class { class, code } => {
      crate::errors::class_value(scope, *class, *code)
    }
    Fail::Io {
      message,
      code,
      type_error,
    } => crate::errors::coded_message(scope, message, *code, *type_error),
    other => error_value(scope, other.message()),
  }
}

use crate::js::define_function as define_fn;
use crate::js::error_exception as error_value;
use crate::js::relocate_constructor as move_constructor;
use crate::js::thrown_error as plain_error;

#[cfg(test)]
mod tests {
  use std::io::{Read, Write};
  use std::sync::atomic::AtomicBool;
  use std::time::Duration;

  use super::{
    Fail, TEXT_TYPE, accept_request, accept_request_within, bind_http,
    parse_head, write_shared,
  };

  #[test]
  fn request_heads_follow_http1_syntax() {
    let (head, start) =
      parse_head(b"POST /a?b HTTP/1.1\r\nContent-Length: 2\r\n\r\nhi")
        .unwrap()
        .unwrap();
    assert_eq!((head.method.as_str(), head.url.as_str()), ("POST", "/a?b"));
    assert_eq!((head.content_length, start), (2, 41));
    assert_eq!(head.version, "1.1");
    let (legacy, _) = parse_head(
      b"GET / HTTP/1.0\r\ntraceparent: 00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01\r\ntracestate: congo=t61rcWkgMzE\r\n\r\n",
    )
    .unwrap()
    .unwrap();
    assert_eq!(legacy.version, "1.0");
    assert_eq!(
      legacy.traceparent.as_deref(),
      Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")
    );
    assert_eq!(legacy.tracestate.as_deref(), Some("congo=t61rcWkgMzE"));
    assert!(parse_head(b"GET / HTTP/1.1\r\nHost: a").unwrap().is_none());
    for bad in [
      &b"GET / HTTP/2.0\r\n\r\n"[..],
      b"GET http://a/ HTTP/1.1\r\n\r\n",
      b"G(T / HTTP/1.1\r\n\r\n",
      b"GET / HTTP/1.1\r\nBad Name: x\r\n\r\n",
      b"GET / HTTP/1.1\r\nA: b\r\n folded\r\n\r\n",
      b"GET / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
      b"GET / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
      b"GET / HTTP/1.1\r\nTransfer-Encoding: gzip\r\n\r\n",
    ] {
      assert!(
        matches!(parse_head(bad), Err(Fail::Request)),
        "{}",
        String::from_utf8_lossy(bad)
      );
    }
  }

  fn header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
  }

  fn exchange(port: u16, request: &[u8]) -> Vec<u8> {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
      .set_read_timeout(Some(Duration::from_secs(2)))
      .unwrap();
    stream
      .set_write_timeout(Some(Duration::from_secs(2)))
      .unwrap();
    stream.write_all(request).unwrap();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
      match stream.read(&mut chunk) {
        Ok(0) => break,
        Ok(count) => buf.extend_from_slice(&chunk[..count]),
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
          panic!("response timed out: {buf:?}");
        }
        Err(error) => panic!("{error}"),
      }
    }
    buf
  }

  fn split_response(bytes: &[u8]) -> (u16, String, Vec<u8>) {
    let at =
      header_end(bytes).unwrap_or_else(|| panic!("no header in {bytes:?}"));
    let head = std::str::from_utf8(&bytes[..at]).unwrap().to_string();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, head, bytes[at + 4..].to_vec())
  }

  fn request_shared(
    parts: super::RequestParts,
  ) -> std::sync::Arc<super::RequestShared> {
    let shared = std::sync::Arc::new(super::RequestShared {
      stream: std::sync::Mutex::new(Some(parts.transport)),
      method: parts.method,
      url: parts.url,
      body: parts.body,
      closed: AtomicBool::new(false),
      sent: AtomicBool::new(false),
      responding: AtomicBool::new(false),
      ticket: std::sync::Mutex::new(None),
    });
    super::track(super::Live::Request(std::sync::Arc::downgrade(&shared)));
    shared
  }

  #[test]
  fn local_server_answers_get_and_post() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = server.bound.port();
    assert_ne!(port, 0);
    let client = std::thread::spawn(move || {
      exchange(
        port,
        b"GET /hello?x=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
      )
    });
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.method, "GET");
    assert_eq!(parts.url, "/hello?x=1");
    assert!(parts.body.is_empty());
    let shared = request_shared(parts);
    write_shared(&shared, 200, TEXT_TYPE, &[], b"pong").unwrap();
    let (status, head, body) = split_response(&client.join().unwrap());
    assert_eq!(status, 200);
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"), "{head}");
    assert!(head.contains("Content-Length: 4\r\n"), "{head}");
    assert!(
      head.contains("Content-Type: text/plain;charset=UTF-8\r\n"),
      "{head}"
    );
    assert!(head.ends_with("Connection: close"), "{head}");
    assert_eq!(body, b"pong");

    let client = std::thread::spawn(move || {
      exchange(
        port,
        b"POST /echo HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Length: 5\r\nTransfer-Encoding: identity\r\n\r\nhello",
      )
    });
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.method, "POST");
    assert_eq!(parts.url, "/echo");
    assert_eq!(parts.body, b"hello");
    let shared = request_shared(parts);
    write_shared(&shared, 201, "application/octet-stream", &[], b"hello")
      .unwrap();
    let (status, head, body) = split_response(&client.join().unwrap());
    assert_eq!(status, 201);
    assert!(head.contains("201 Created"), "{head}");
    assert_eq!(body, b"hello");
  }

  #[test]
  fn a_slow_or_silent_client_does_not_hold_accept() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = server.bound.port();
    let wait = Duration::from_millis(400);

    let silent = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let started = std::time::Instant::now();
    let result = accept_request_within(&server, wait);
    assert!(matches!(result, Err(Fail::Request)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(3));
    drop(silent);

    // One byte at a time keeps the socket busy but never finishes.
    let slow = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      for byte in b"GET / HTTP/1.1\r\nHost: x\r\n".iter().cycle().take(40) {
        if stream.write_all(&[*byte]).is_err() {
          return;
        }
        std::thread::sleep(Duration::from_millis(30));
      }
    });
    let started = std::time::Instant::now();
    let result = accept_request_within(&server, wait);
    assert!(matches!(result, Err(Fail::Request)), "{result:?}");
    assert!(started.elapsed() < Duration::from_millis(1000));
    slow.join().unwrap();

    // A slow client does not block the next accept.
    let client = std::thread::spawn(move || {
      exchange(port, b"GET /next HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
    });
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.url, "/next");
    let shared = request_shared(parts);
    write_shared(&shared, 200, TEXT_TYPE, &[], b"ok").unwrap();
    let (status, _, body) = split_response(&client.join().unwrap());
    assert_eq!(status, 200);
    assert_eq!(body, b"ok");
  }

  #[test]
  fn a_204_or_304_response_has_no_body_headers() {
    for status in [204u16, 304] {
      let bytes = super::response_message(
        status,
        TEXT_TYPE,
        &[("ETag".to_string(), "\"a\"".to_string())],
        b"",
      );
      let text = String::from_utf8(bytes).unwrap();
      assert!(!text.contains("Content-Length"), "{text}");
      assert!(!text.contains("Content-Type"), "{text}");
      assert!(text.contains("ETag: \"a\"\r\n"), "{text}");
      assert!(text.ends_with("Connection: close\r\n\r\n"), "{text}");
    }
  }

  #[test]
  fn malformed_and_oversized_requests_fail() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = server.bound.port();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
      let _ = stream.write_all(b"nope\r\n\r\n");
    });
    let result = accept_request(&server);
    assert!(matches!(result, Err(Fail::Request)), "{result:?}");
    client.join().unwrap();

    let port = server.bound.port();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
      let _ = stream.write_all(
        b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
      );
    });
    let result = accept_request(&server);
    assert!(matches!(result, Err(Fail::Request)), "{result:?}");
    client.join().unwrap();

    let port = server.bound.port();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
      let _ =
        stream.write_all(b"POST / HTTP/1.1\r\nContent-Length: 1048577\r\n\r\n");
    });
    let result = accept_request(&server);
    assert!(matches!(result, Err(Fail::TooLarge)), "{result:?}");
    client.join().unwrap();

    let port = server.bound.port();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
      let _ = stream.write_all(&vec![b'A'; 70_000]);
    });
    let result = accept_request(&server);
    assert!(matches!(result, Err(Fail::TooLarge)), "{result:?}");
    client.join().unwrap();
  }

  #[test]
  fn close_unblocks_accept() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let waiting = std::sync::Arc::clone(&server);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      let _ = tx.send(accept_request(&waiting));
    });
    std::thread::sleep(Duration::from_millis(30));
    assert!(!server.mark_closed());
    let result = rx
      .recv_timeout(Duration::from_secs(2))
      .expect("accept did not finish");
    assert!(matches!(result, Err(Fail::Closed)));
    assert!(server.mark_closed());
  }

  #[test]
  fn a_client_that_does_not_read_does_not_block_the_write() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = server.bound.port();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let client = std::thread::spawn(move || {
      let mut stream =
        std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
      stream
        .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .unwrap();
      let _ = release_rx.recv();
    });
    let parts = accept_request(&server).unwrap();
    let shared = request_shared(parts);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      let mut io = super::RespondIo {
        stream: None,
        bytes: Vec::new(),
        offset: 0,
        status: 200,
        content_type: TEXT_TYPE.to_string(),
        extra: Vec::new(),
        body: vec![1u8; 1024 * 1024],
      };
      let started = std::time::Instant::now();
      let pace = super::respond_step(&shared, &mut io);
      let _ = tx.send((
        matches!(pace, super::Pace::Ready(Err(_))),
        started.elapsed(),
      ));
    });
    let (failed, elapsed) = rx
      .recv_timeout(Duration::from_secs(2))
      .expect("a response write blocked");
    assert!(!failed, "response write failed");
    assert!(
      elapsed < Duration::from_secs(2),
      "response write took {elapsed:?}"
    );
    let _ = release_tx.send(());
    client.join().unwrap();
  }

  #[test]
  fn clear_closes_only_this_thread() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
      super::clear();
      tx.send(()).unwrap();
    });
    rx.recv_timeout(Duration::from_secs(2))
      .expect("other thread did not finish");
    assert!(!server.is_closed());
    let port = server.bound.port();
    let client = std::thread::spawn(move || {
      exchange(
        port,
        b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
      )
    });
    let parts = accept_request(&server).unwrap();
    let shared = request_shared(parts);
    write_shared(&shared, 200, TEXT_TYPE, &[], b"ok").unwrap();
    let (_status, _head, body) = split_response(&client.join().unwrap());
    assert_eq!(body, b"ok");
    super::clear();
    assert!(server.is_closed());
    assert!(shared.is_closed());
  }

  #[test]
  fn bind_rejects_an_unassigned_address() {
    let error = match bind_http("192.0.2.1:0".parse().unwrap()) {
      Err(error) => error,
      Ok(_) => panic!("bind succeeded"),
    };
    assert_eq!(
      error.kind(),
      std::io::ErrorKind::AddrNotAvailable,
      "{error}"
    );
  }

  struct Certs {
    pem: String,
    key: String,
    roots: rustls::RootCertStore,
  }

  fn certs() -> Certs {
    let ca_key = rcgen::KeyPair::generate().expect("ca key");
    let mut ca_params =
      rcgen::CertificateParams::new(Vec::<String>::new()).expect("ca params");
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![
      rcgen::KeyUsagePurpose::KeyCertSign,
      rcgen::KeyUsagePurpose::CrlSign,
    ];
    ca_params
      .distinguished_name
      .push(rcgen::DnType::CommonName, "Yuzuko Test CA");
    let ca = ca_params.self_signed(&ca_key).expect("ca");
    let issuer = rcgen::Issuer::from_params(&ca_params, &ca_key);
    let leaf_key = rcgen::KeyPair::generate().expect("leaf key");
    let mut leaf_params =
      rcgen::CertificateParams::new(vec!["127.0.0.1".into()])
        .expect("leaf params");
    leaf_params.is_ca = rcgen::IsCa::NoCa;
    leaf_params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    leaf_params.extended_key_usages =
      vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    leaf_params
      .distinguished_name
      .push(rcgen::DnType::CommonName, "127.0.0.1");
    let leaf = leaf_params.signed_by(&leaf_key, &issuer).expect("leaf");
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca.der().clone()).expect("trust anchor");
    Certs {
      pem: format!("{}\n{}", leaf.pem(), ca.pem()),
      key: leaf_key.serialize_pem(),
      roots,
    }
  }

  fn client_config(
    roots: rustls::RootCertStore,
    alpn: &[u8],
  ) -> rustls::ClientConfig {
    let provider =
      std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
      .with_protocol_versions(&[
        &rustls::version::TLS13,
        &rustls::version::TLS12,
      ])
      .expect("versions")
      .with_root_certificates(roots)
      .with_no_client_auth();
    config.alpn_protocols = vec![alpn.to_vec()];
    config
  }

  fn h2_exchange(
    pipe: super::Pipe,
    method: &str,
    path: &str,
    body: &[u8],
  ) -> (u16, Vec<u8>) {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, Waker};

    let waker = Waker::noop();
    let started = std::time::Instant::now();
    let limit = Duration::from_secs(5);
    let mut handshake = Box::pin(h2::client::handshake(pipe));
    let (mut send, mut connection) = loop {
      assert!(started.elapsed() < limit, "h2 handshake timed out");
      let mut context = Context::from_waker(waker);
      match handshake.as_mut().poll(&mut context) {
        Poll::Ready(Ok(pair)) => break pair,
        Poll::Ready(Err(error)) => panic!("h2 handshake: {error}"),
        Poll::Pending => std::thread::sleep(Duration::from_millis(10)),
      }
    };
    let mut builder = http::Request::builder().method(method).uri(path);
    if !body.is_empty() {
      builder =
        builder.header(http::header::CONTENT_LENGTH, body.len().to_string());
    }
    let request = builder.body(()).expect("request");
    let (mut response, mut outbound) = send
      .send_request(request, body.is_empty())
      .expect("send request");
    let mut pending = bytes::Bytes::copy_from_slice(body);
    let mut inbound = None;
    let mut status = 0;
    let mut received = Vec::new();
    while started.elapsed() < limit {
      let mut context = Context::from_waker(waker);
      let _ = Pin::new(&mut connection).poll(&mut context);
      if !pending.is_empty() {
        if outbound.capacity() == 0 {
          outbound.reserve_capacity(pending.len().min(65_535));
          if matches!(outbound.poll_capacity(&mut context), Poll::Pending) {
            std::thread::sleep(Duration::from_millis(10));
            continue;
          }
        }
        let count = outbound.capacity().min(pending.len());
        if count > 0 {
          let data = pending.split_to(count);
          let end = pending.is_empty();
          outbound.send_data(data, end).expect("send data");
        }
      }
      if inbound.is_none() {
        match Pin::new(&mut response).poll(&mut context) {
          Poll::Ready(Ok(response)) => {
            status = response.status().as_u16();
            inbound = Some(response.into_body());
          }
          Poll::Ready(Err(error)) => panic!("h2 response: {error}"),
          Poll::Pending => {
            std::thread::sleep(Duration::from_millis(10));
            continue;
          }
        }
      }
      let polled = {
        let Some(stream) = inbound.as_mut() else {
          continue;
        };
        stream.poll_data(&mut context)
      };
      match polled {
        Poll::Ready(Some(Ok(chunk))) => {
          let count = chunk.len();
          received.extend_from_slice(&chunk);
          let Some(stream) = inbound.as_mut() else {
            continue;
          };
          stream
            .flow_control()
            .release_capacity(count)
            .expect("release");
        }
        Poll::Ready(Some(Err(error))) => panic!("h2 body: {error}"),
        Poll::Ready(None) => return (status, received),
        Poll::Pending => std::thread::sleep(Duration::from_millis(10)),
      }
    }
    panic!("h2 exchange timed out");
  }

  fn plain_h2(
    port: u16,
    method: &str,
    path: &str,
    body: &[u8],
  ) -> (u16, Vec<u8>) {
    let tcp = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_nonblocking(true).unwrap();
    let _ = tcp.set_nodelay(true);
    h2_exchange(super::Pipe::plain(tcp), method, path, body)
  }

  fn tls_h2(
    port: u16,
    roots: rustls::RootCertStore,
    method: &str,
    path: &str,
    body: &[u8],
  ) -> (u16, Vec<u8>) {
    let tcp = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_nonblocking(true).unwrap();
    let _ = tcp.set_nodelay(true);
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1")
      .expect("server name")
      .to_owned();
    let session = rustls::ClientConnection::new(
      std::sync::Arc::new(client_config(roots, b"h2")),
      name,
    )
    .expect("client");
    h2_exchange(super::Pipe::client(tcp, session), method, path, body)
  }

  fn tls_http1(
    port: u16,
    roots: rustls::RootCertStore,
    request: &[u8],
  ) -> Vec<u8> {
    let mut tcp = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    tcp.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1")
      .expect("server name")
      .to_owned();
    let mut session = rustls::ClientConnection::new(
      std::sync::Arc::new(client_config(roots, b"http/1.1")),
      name,
    )
    .expect("client");
    let mut tls = rustls::Stream::new(&mut session, &mut tcp);
    tls.write_all(request).unwrap();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
      match tls.read(&mut chunk) {
        Ok(0) => break,
        Ok(count) => buf.extend_from_slice(&chunk[..count]),
        Err(error)
          if error.kind() == std::io::ErrorKind::TimedOut
            || error.kind() == std::io::ErrorKind::WouldBlock =>
        {
          assert!(!buf.is_empty(), "tls response timed out");
          break;
        }
        Err(error) => panic!("{error}"),
      }
    }
    buf
  }

  #[test]
  fn cleartext_http2_answers_get_and_post() {
    let server = bind_http("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = server.bound.port();
    let client =
      std::thread::spawn(move || plain_h2(port, "GET", "/hello?x=1", b""));
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.method, "GET");
    assert_eq!(parts.url, "/hello?x=1");
    assert!(parts.body.is_empty());
    assert_eq!(parts.version, "2");
    assert!(!parts.secure);
    let shared = request_shared(parts);
    write_shared(&shared, 200, TEXT_TYPE, &[], b"pong").unwrap();
    let (status, body) = client.join().unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, b"pong");

    let client =
      std::thread::spawn(move || plain_h2(port, "POST", "/echo", b"hello"));
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.method, "POST");
    assert_eq!(parts.url, "/echo");
    assert_eq!(parts.body, b"hello");
    assert_eq!(parts.version, "2");
    let shared = request_shared(parts);
    write_shared(&shared, 201, "application/octet-stream", &[], b"hello")
      .unwrap();
    let (status, body) = client.join().unwrap();
    assert_eq!(status, 201);
    assert_eq!(body, b"hello");
  }

  #[test]
  fn tls_serves_http1_or_http2_from_alpn() {
    let material = certs();
    let config =
      super::http_tunnel::server_config(&material.pem, &material.key)
        .expect("server config");
    let server = super::bind_http_with(
      "127.0.0.1:0".parse().unwrap(),
      false,
      Some(config),
    )
    .unwrap();
    let port = server.bound.port();
    let roots = material.roots.clone();
    let client = std::thread::spawn(move || {
      tls_http1(
        port,
        roots,
        b"GET /tls HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
      )
    });
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.method, "GET");
    assert_eq!(parts.url, "/tls");
    assert_eq!(parts.version, "1.1");
    assert!(parts.secure);
    let shared = request_shared(parts);
    write_shared(&shared, 200, TEXT_TYPE, &[], b"secure").unwrap();
    let (status, head, body) = split_response(&client.join().unwrap());
    assert_eq!(status, 200);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert_eq!(body, b"secure");

    let roots = material.roots;
    let client =
      std::thread::spawn(move || tls_h2(port, roots, "GET", "/secure", b""));
    let parts = accept_request(&server).unwrap();
    assert_eq!(parts.url, "/secure");
    assert_eq!(parts.version, "2");
    assert!(parts.secure);
    let shared = request_shared(parts);
    write_shared(&shared, 200, TEXT_TYPE, &[], b"h2").unwrap();
    let (status, body) = client.join().unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, b"h2");
  }
}

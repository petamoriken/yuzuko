//! `connectTls`, `startTls`, `listenTls`, `TlsConn`, and `TlsListener`.
//!
//! The handshake finishes before the promise resolves. Certificate
//! verification uses the web PKI roots plus any `caCerts` PEM the caller
//! passed. `startTls` takes an open `TcpConn` only after the net check.

use std::cell::RefCell;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use rustls::client::ClientConnection;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{
  ClientConfig, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
};
use yuzuko_macros::op;

use crate::event_loop::jobs::{Pace, Step, Waits};
use crate::net::endpoint::Target;
use crate::op::{FromV8, Js, New, OpError, OpException, ToV8, wrap_instance};

const IO_WAIT: Duration = Duration::from_millis(50);
const HANDSHAKE_ROUNDS: u8 = 64;

const OPTIONS: &str = "Options must be an object.";
const OPTIONS_READ: &str = "The options could not be read.";
const PORT: &str = "The port must be an integer from 1 through 65535.";
const HOSTNAME: &str = "The hostname must be an IP address or \"localhost\".";
const HOST_INVALID: &str = "The hostname is invalid.";
const CERTS: &str = "caCerts must be an array of PEM strings.";
const CERT: &str = "The certificate is not valid PEM.";
const CONN: &str = "The connection must be a TcpConn.";
const CLOSED: &str = "The socket is closed.";
const BUSY_READ: &str = "A read is already waiting.";
const BUSY_WRITE: &str = "A write is already waiting.";
const NO_PROMISE: &str = "The socket operation failed.";
const ARITY: &str = "Not enough arguments";
const SHUT: &str = "The write side is closed.";
const ALPN: &str = "alpnProtocols must be an array of strings.";
const PAIR: &str = "cert and key must be given together, as PEM strings.";
const KEY: &str = "The private key does not match the certificate.";

thread_local! {
  static OPEN: RefCell<Vec<Weak<Shared>>> = const { RefCell::new(Vec::new()) };
}

/// The TLS stream of either side.
enum Stream {
  Client(Box<StreamOwned<ClientConnection, TcpStream>>),
  Server(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Stream {
  fn sock(&self) -> &TcpStream {
    match self {
      Self::Client(stream) => &stream.sock,
      Self::Server(stream) => &stream.sock,
    }
  }

  /// Advances the handshake. A connection from a listener starts it here, so
  /// a client that says nothing does not hold up the next `accept`.
  fn drive_handshake(&mut self) -> io::Result<()> {
    let Self::Server(stream) = self else {
      return Ok(());
    };
    while stream.conn.is_handshaking() {
      if stream.conn.complete_io(&mut stream.sock)? == (0, 0) {
        return Err(ErrorKind::UnexpectedEof.into());
      }
    }
    Ok(())
  }

  fn alpn(&self) -> Option<String> {
    let name = match self {
      Self::Client(stream) => stream.conn.alpn_protocol(),
      Self::Server(stream) => stream.conn.alpn_protocol(),
    };
    name.map(|name| String::from_utf8_lossy(name).into_owned())
  }

  fn send_close_notify(&mut self) {
    match self {
      Self::Client(stream) => stream.conn.send_close_notify(),
      Self::Server(stream) => stream.conn.send_close_notify(),
    }
  }
}

impl Read for Stream {
  fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    self.drive_handshake()?;
    match self {
      Self::Client(stream) => stream.read(buf),
      Self::Server(stream) => stream.read(buf),
    }
  }
}

impl Write for Stream {
  fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
    self.drive_handshake()?;
    match self {
      Self::Client(stream) => stream.write(buf),
      Self::Server(stream) => stream.write(buf),
    }
  }

  fn flush(&mut self) -> io::Result<()> {
    self.drive_handshake()?;
    match self {
      Self::Client(stream) => stream.flush(),
      Self::Server(stream) => stream.flush(),
    }
  }
}

struct Shared {
  stream: Mutex<Option<Stream>>,
  local: SocketAddr,
  remote: SocketAddr,
  closed: AtomicBool,
  reading: AtomicBool,
  writing: AtomicBool,
  write_closed: AtomicBool,
  waits: Arc<Waits>,
}

impl Shared {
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
        let _ = stream.sock().shutdown(Shutdown::Both);
      }
    }
    already
  }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(|error| error.into_inner())
}

struct HoldRead(Arc<Shared>);

impl Drop for HoldRead {
  fn drop(&mut self) {
    self.0.reading.store(false, Ordering::Release);
  }
}

struct HoldWrite(Arc<Shared>);

impl Drop for HoldWrite {
  fn drop(&mut self) {
    self.0.writing.store(false, Ordering::Release);
  }
}

struct ReadIo {
  buf: Vec<u8>,
}

struct WriteIo {
  offset: usize,
}

/// What a handshake is configured with, beside the server name.
struct Settings {
  roots: Vec<CertificateDer<'static>>,
  alpn: Vec<Vec<u8>>,
  client: Option<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)>,
}

fn settings(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Settings, OpError> {
  let roots = ca_certs(scope, object)?;
  let alpn = alpn_protocols(scope, object)?;
  let cert = string_option(scope, object, "cert")?;
  let key = string_option(scope, object, "key")?;
  let client = match (cert, key) {
    (None, None) => None,
    (Some(cert), Some(key)) => {
      install_provider();
      let chain = parse_pem(&cert)?;
      let key = PrivateKeyDer::from_pem_slice(key.as_bytes())
        .map_err(|_| OpError::type_(KEY))?;
      Some((chain, key))
    }
    _ => return Err(OpError::type_(PAIR)),
  };
  Ok(Settings {
    roots,
    alpn,
    client,
  })
}

fn string_option(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<String>, OpError> {
  match crate::net::endpoint::read_field(scope, object, name, OPTIONS_READ)? {
    Some(value) if !value.is_undefined() => {
      if !value.is_string() {
        return Err(OpError::type_(PAIR));
      }
      Ok(Some(String::from_v8(scope, value)?))
    }
    _ => Ok(None),
  }
}

fn alpn_protocols(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<Vec<u8>>, OpError> {
  let value = match crate::net::endpoint::read_field(
    scope,
    object,
    "alpnProtocols",
    OPTIONS_READ,
  )? {
    Some(value) if !value.is_null_or_undefined() => value,
    _ => return Ok(Vec::new()),
  };
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_(ALPN))?;
  let mut names = Vec::new();
  for index in 0..array.length() {
    let item = array
      .get_index(scope, index)
      .filter(|item| item.is_string())
      .ok_or_else(|| OpError::type_(ALPN))?;
    let name = String::from_v8(scope, item)?;
    if name.is_empty() || name.len() > 255 {
      return Err(OpError::type_(ALPN));
    }
    names.push(name.into_bytes());
  }
  Ok(names)
}

struct Parts {
  stream: Stream,
  local: SocketAddr,
  remote: SocketAddr,
}

#[derive(yuzuko_macros::Collected)]
pub struct TlsConn {
  #[trace(skip)]
  shared: Arc<Shared>,
}

impl Drop for TlsConn {
  fn drop(&mut self) {
    let _ = self.shared.mark_closed();
  }
}

impl TlsConn {
  fn read_now(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let (dest, length) = crate::net::tcp::read_destination(scope, buffer)?;
    if length == 0 {
      return crate::net::tcp::resolved_count(scope, 0);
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
      return crate::net::tcp::rejected(scope, BUSY_READ);
    }
    let shared = Arc::clone(&self.shared);
    let hold = HoldRead(Arc::clone(&shared));
    let io = Mutex::new(ReadIo { buf: Vec::new() });
    let step: Step<Result<Deliver, crate::net::tcp::Fail>> =
      Arc::new(move || {
        let _busy = &hold;
        let mut io = lock(&io);
        match read_tls_once(&shared, length, &mut io) {
          Pace::Ready(result) => {
            Pace::Ready(result.map_err(crate::net::tcp::Fail::interrupted))
          }
          Pace::Later => Pace::Later,
        }
      });
    let settled = pace(
      scope,
      &self.shared.waits,
      crate::net::tcp::Fail::Read,
      step,
      Finish::Read(dest),
    );
    if settled.is_err() {
      self.shared.reading.store(false, Ordering::Release);
    }
    settled
  }
}

impl TlsConn {
  fn write_now(
    &self,
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    let bytes = crate::net::tcp::copy_source(scope, data)?;
    if bytes.is_empty() {
      return crate::net::tcp::resolved_count(scope, 0);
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
      return crate::net::tcp::rejected(scope, BUSY_WRITE);
    }
    if self.shared.write_closed.load(Ordering::Acquire) {
      self.shared.writing.store(false, Ordering::Release);
      return crate::errors::reject(scope, "BrokenPipe", SHUT, NO_PROMISE);
    }
    let shared = Arc::clone(&self.shared);
    let hold = HoldWrite(Arc::clone(&shared));
    let io = Mutex::new(WriteIo { offset: 0 });
    let step: Step<Result<Deliver, crate::net::tcp::Fail>> =
      Arc::new(move || {
        let _busy = &hold;
        let mut io = lock(&io);
        match write_tls_once(&shared, &bytes, &mut io) {
          Pace::Ready(result) => Pace::Ready(
            result
              .map(Deliver::Count)
              .map_err(crate::net::tcp::Fail::interrupted),
          ),
          Pace::Later => Pace::Later,
        }
      });
    let settled = pace(
      scope,
      &self.shared.waits,
      crate::net::tcp::Fail::Write,
      step,
      Finish::Count,
    );
    if settled.is_err() {
      self.shared.writing.store(false, Ordering::Release);
    }
    settled
  }
}

#[op(name = "TlsConn")]
impl TlsConn {
  #[rename("ref")]
  fn ref_(&self) {
    self.shared.waits.set_referenced(true);
  }

  fn unref(&self) {
    self.shared.waits.set_referenced(false);
  }

  /// Waits for the handshake and reports what it chose. `connectTls` and
  /// `startTls` finish it before they resolve.
  fn handshake(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if self.shared.is_closed() {
      return crate::errors::reject(scope, "BadResource", CLOSED, NO_PROMISE);
    }
    let shared = Arc::clone(&self.shared);
    let step: Step<Result<Deliver, crate::net::tcp::Fail>> =
      Arc::new(move || {
        let driven = attempt(&shared, |stream| {
          stream.drive_handshake().map(|()| stream.alpn())
        });
        Pace::Ready(match driven {
          Ok(Ok(alpn)) => Ok(Deliver::Handshake(alpn)),
          Ok(Err(error))
            if crate::net::endpoint::is_io_retry(error.kind())
              && !shared.is_closed() =>
          {
            return Pace::Later;
          }
          Ok(Err(_)) if shared.is_closed() => {
            Err(crate::net::tcp::Fail::Closed)
          }
          Ok(Err(error)) => Err(handshake_fail(error)),
          Err(fail) => Err(fail),
        })
      });
    pace(
      scope,
      &self.shared.waits,
      crate::net::tcp::Fail::Handshake,
      step,
      Finish::Handshake,
    )
  }

  /// Sends `close_notify` and shuts the write side down.
  fn close_write(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if self.shared.is_closed() {
      return crate::errors::reject(scope, "BadResource", CLOSED, NO_PROMISE);
    }
    if !self.shared.write_closed.swap(true, Ordering::AcqRel)
      && let Some(stream) = lock(&self.shared.stream).as_mut()
    {
      stream.send_close_notify();
      // Best effort: the socket is non-blocking, and the record is small.
      let _ = stream.flush();
      let _ = stream.sock().shutdown(Shutdown::Write);
    }
    crate::net::tcp::resolved_undefined(scope)
  }

  #[getter]
  fn local_addr(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    crate::net::tcp::address_value(scope, self.shared.local)
  }

  #[getter]
  fn remote_addr(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    crate::net::tcp::address_value(scope, self.shared.remote)
  }

  fn read(
    &self,
    scope: &mut v8::PinScope,
    buffer: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    crate::net::tcp::rejecting(scope, |scope| self.read_now(scope, buffer))
  }

  fn write(
    &self,
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
  ) -> Result<Js, OpError> {
    crate::net::tcp::rejecting(scope, |scope| self.write_now(scope, data))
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
  TlsConn::install(scope);
  TlsListener::install(scope);
  move_constructor(scope, "TlsConn");
  move_constructor(scope, "TlsListener");
  let yuzuko = crate::namespace(scope, "Yuzuko");
  define_fn(scope, yuzuko, "connectTls", 1, connect_tls);
  define_fn(scope, yuzuko, "startTls", 2, start_tls);
  define_fn(scope, yuzuko, "listenTls", 1, listen_tls);
}

pub(crate) fn clear() {
  let open = OPEN.with(|open| std::mem::take(&mut *open.borrow_mut()));
  for weak in open {
    if let Some(shared) = weak.upgrade() {
      let _ = shared.mark_closed();
    }
  }
}

fn connect_tls(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match crate::net::tcp::rejecting(scope, |scope| connect_op(scope, &args)) {
    Ok(value) => value.to_v8(scope, &mut ret),
    Err(error) => OpException::throw(error, scope),
  }
}

fn start_tls(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match crate::net::tcp::rejecting(scope, |scope| start_op(scope, &args)) {
    Ok(value) => value.to_v8(scope, &mut ret),
    Err(error) => OpException::throw(error, scope),
  }
}

fn connect_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  if args.length() < 1 {
    return Err(OpError::type_(ARITY));
  }
  let value = args.get(0);
  if !value.is_object() {
    return Err(OpError::type_(OPTIONS));
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(OPTIONS));
  };
  // Validate certificates before the net check so a bad PEM does not prompt.
  let settings = settings(scope, object)?;
  let target = crate::net::endpoint::destination(
    scope,
    value,
    1,
    Some(443),
    PORT,
    OPTIONS,
    OPTIONS_READ,
  )?;
  let host = match &target {
    Target::Addr { host, .. } | Target::Name { host, .. } => host.clone(),
  };
  let name =
    ServerName::try_from(host).map_err(|_| OpError::type_(HOST_INVALID))?;
  settle(
    scope,
    crate::net::tcp::Fail::Connect,
    move || {
      open_tls(target, name, settings)
        .map(|parts| Deliver::Conn(Box::new(parts)))
    },
    Finish::Conn,
  )
}

fn start_op(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  if args.length() < 2 {
    return Err(OpError::type_(ARITY));
  }
  let value = args.get(0);
  let Ok(conn_object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(CONN));
  };
  let port = {
    // Safety: `conn_object` is a live handle. The borrow ends with this block.
    let handle = unsafe {
      crate::op::host_ref::<crate::net::tcp::TcpConn>(scope, conn_object)
    }
    .ok_or_else(|| OpError::type_(CONN))?;
    handle.get().remote_port()
  };
  let options = args.get(1);
  if !options.is_object() {
    return Err(OpError::type_(OPTIONS));
  }
  let Ok(options) = v8::Local::<v8::Object>::try_from(options) else {
    return Err(OpError::type_(OPTIONS));
  };
  let settings = settings(scope, options)?;
  let host = match crate::net::endpoint::read_field(
    scope,
    options,
    "hostname",
    OPTIONS_READ,
  )? {
    Some(value) if !value.is_undefined() => String::from_v8(scope, value)?,
    _ => "127.0.0.1".to_string(),
  };
  crate::permissions::check_net(&host, port)?;
  let host = host.trim().to_string();
  if host.is_empty() || host.contains('[') || host.contains(']') {
    return Err(OpError::type_(HOSTNAME));
  }
  let name =
    ServerName::try_from(host).map_err(|_| OpError::type_(HOST_INVALID))?;
  let Ok(resolver) = crate::op::try_resolver(scope) else {
    return Err(OpError::type_(NO_PROMISE));
  };
  let taken = {
    // Safety: the handle is still live. `take_stream` returns an owned socket.
    let handle = unsafe {
      crate::op::host_ref::<crate::net::tcp::TcpConn>(scope, conn_object)
    }
    .ok_or_else(|| OpError::type_(CONN))?;
    handle.get().take_stream()
  };
  let (stream, local, remote) = match taken {
    Ok(parts) => parts,
    Err(crate::net::tcp::TakeError::BusyRead) => {
      return Err(crate::errors::exception(scope, "Busy", BUSY_READ));
    }
    Err(crate::net::tcp::TakeError::BusyWrite) => {
      return Err(crate::errors::exception(scope, "Busy", BUSY_WRITE));
    }
    Err(crate::net::tcp::TakeError::Closed) => {
      return Err(crate::errors::exception(scope, "BadResource", CLOSED));
    }
  };
  let promise = resolver.get_promise(scope);
  let promise_value: v8::Local<v8::Value> = promise.into();
  let promise_global = v8::Global::new(scope, promise_value);
  let resolver_global = v8::Global::new(scope, resolver);
  crate::event_loop::jobs::spawn(
    move || {
      handshake(stream, name, settings).map(|stream| Parts {
        stream: Stream::Client(Box::new(stream)),
        local,
        remote,
      })
    },
    move |scope, result| {
      let resolver = v8::Local::new(scope, &resolver_global);
      let outcome = match result {
        Ok(value) => value.map(|parts| Deliver::Conn(Box::new(parts))),
        Err(()) => Err(crate::net::tcp::Fail::Handshake),
      };
      let mapped = match outcome {
        Ok(value) => apply(scope, Finish::Conn, value),
        Err(fail) => Err(fail),
      };
      match mapped {
        Ok(value) => {
          let _ = resolver.resolve(scope, value);
        }
        Err(fail) => {
          let error = crate::net::tcp::fail_value(scope, &fail);
          let _ = resolver.reject(scope, error);
        }
      }
    },
  );
  Ok(Js(promise_global))
}

fn ca_certs(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<CertificateDer<'static>>, OpError> {
  let value = match crate::net::endpoint::read_field(
    scope,
    object,
    "caCerts",
    OPTIONS_READ,
  )? {
    Some(value) if !value.is_null_or_undefined() => value,
    _ => return Ok(Vec::new()),
  };
  let Ok(array) = v8::Local::<v8::Array>::try_from(value) else {
    return Err(OpError::type_(CERTS));
  };
  install_provider();
  let mut ders = Vec::new();
  let mut check = RootCertStore::empty();
  for index in 0..array.length() {
    let Some(item) = array.get_index(scope, index) else {
      return Err(OpError::type_(CERTS));
    };
    if !item.is_string() {
      return Err(OpError::type_(CERTS));
    }
    let Some(text) = item.to_string(scope) else {
      return Err(OpError::type_(CERTS));
    };
    let text = text.to_rust_string_lossy(scope);
    for der in parse_pem(&text)? {
      check.add(der.clone()).map_err(|_| OpError::type_(CERT))?;
      ders.push(der);
    }
  }
  Ok(ders)
}

fn parse_pem(text: &str) -> Result<Vec<CertificateDer<'static>>, OpError> {
  let mut out = Vec::new();
  for item in CertificateDer::pem_slice_iter(text.as_bytes()) {
    let der = item.map_err(|_| OpError::type_(CERT))?;
    out.push(der.into_owned());
  }
  if out.is_empty() {
    return Err(OpError::type_(CERT));
  }
  Ok(out)
}

fn open_tls(
  target: Target,
  name: ServerName<'static>,
  settings: Settings,
) -> Result<Parts, crate::net::tcp::Fail> {
  let parts = crate::net::tcp::connect_target(target)?;
  let stream = handshake(parts.stream, name, settings)?;
  Ok(Parts {
    stream: Stream::Client(Box::new(stream)),
    local: parts.local,
    remote: parts.remote,
  })
}

fn handshake(
  mut tcp: TcpStream,
  name: ServerName<'static>,
  settings: Settings,
) -> Result<StreamOwned<ClientConnection, TcpStream>, crate::net::tcp::Fail> {
  // The TCP socket is non-blocking so idle reads do not hold a pool thread.
  // The handshake itself still blocks until it finishes or fails.
  if tcp.set_nonblocking(false).is_err() {
    return Err(crate::net::tcp::Fail::Handshake);
  }
  let _ = tcp.set_read_timeout(None);
  let _ = tcp.set_write_timeout(None);
  install_provider();
  let mut roots = RootCertStore::empty();
  roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
  for der in settings.roots {
    if roots.add(der).is_err() {
      return Err(crate::net::tcp::Fail::Handshake);
    }
  }
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let builder = ClientConfig::builder_with_provider(provider)
    .with_safe_default_protocol_versions()
    .map_err(|_| crate::net::tcp::Fail::Handshake)?
    .with_root_certificates(roots);
  let mut config = match settings.client {
    Some((chain, key)) => builder
      .with_client_auth_cert(chain, key)
      .map_err(|_| crate::net::tcp::Fail::Handshake)?,
    None => builder.with_no_client_auth(),
  };
  config.alpn_protocols = settings.alpn;
  let mut conn = ClientConnection::new(Arc::new(config), name)
    .map_err(|_| crate::net::tcp::Fail::Handshake)?;
  let mut rounds = 0u8;
  while conn.is_handshaking() {
    if rounds == HANDSHAKE_ROUNDS {
      return Err(crate::net::tcp::Fail::Handshake);
    }
    rounds += 1;
    match conn.complete_io(&mut tcp) {
      Ok((0, 0)) if conn.is_handshaking() => {
        return Err(crate::net::tcp::Fail::Handshake);
      }
      Ok(_) => {}
      Err(error) => return Err(handshake_fail(error)),
    }
  }
  if tcp.set_nonblocking(true).is_err() {
    return Err(crate::net::tcp::Fail::Handshake);
  }
  let _ = tcp.set_nodelay(true);
  Ok(StreamOwned::new(conn, tcp))
}

fn handshake_fail(error: io::Error) -> crate::net::tcp::Fail {
  if error.kind() == ErrorKind::InvalidData {
    return crate::net::tcp::Fail::Handshake;
  }
  match crate::net::error::map_io(&error) {
    crate::net::error::Mapped::Class { class, code } => {
      crate::net::tcp::Fail::Class { class, code }
    }
    crate::net::error::Mapped::Generic { .. } => {
      crate::net::tcp::Fail::Handshake
    }
  }
}

fn install_provider() {
  let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// Runs one attempt on the stream while holding its lock. The socket is
/// non-blocking, so a waiting read releases the lock and the pool thread.
/// A write on another thread runs before the next read attempt.
fn attempt<R>(
  shared: &Shared,
  body: impl FnOnce(&mut Stream) -> R,
) -> Result<R, crate::net::tcp::Fail> {
  let mut slot = lock(&shared.stream);
  if shared.is_closed() {
    return Err(crate::net::tcp::Fail::Closed);
  }
  let Some(stream) = slot.as_mut() else {
    return Err(crate::net::tcp::Fail::Closed);
  };
  Ok(body(stream))
}

fn read_tls_once(
  shared: &Shared,
  max: usize,
  io: &mut ReadIo,
) -> Pace<Result<Deliver, crate::net::tcp::Fail>> {
  if io.buf.len() != max {
    io.buf.resize(max, 0);
  }
  loop {
    let read = match attempt(shared, |stream| stream.read(&mut io.buf)) {
      Ok(read) => read,
      Err(fail) => return Pace::Ready(Err(fail)),
    };
    match read {
      Ok(0) if shared.is_closed() => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
      }
      Ok(0) => return Pace::Ready(Ok(Deliver::Eof)),
      Ok(_) if shared.is_closed() => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
      }
      Ok(count) => {
        io.buf.truncate(count);
        return Pace::Ready(Ok(Deliver::Bytes(std::mem::take(&mut io.buf))));
      }
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        if shared.is_closed() {
          return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        // The lock is released with this return, so a waiting write can run
        // before the next poll.
        return Pace::Later;
      }
      Err(_) if shared.is_closed() => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
      }
      Err(error) => {
        return Pace::Ready(Err(crate::net::tcp::io_fail(
          error,
          crate::net::tcp::Fail::Read,
        )));
      }
    }
  }
}

fn write_tls_once(
  shared: &Shared,
  bytes: &[u8],
  io: &mut WriteIo,
) -> Pace<Result<usize, crate::net::tcp::Fail>> {
  loop {
    let step = match attempt(shared, |stream| {
      if io.offset == bytes.len() {
        stream.flush().map(|()| None)
      } else {
        stream.write(&bytes[io.offset..]).map(Some)
      }
    }) {
      Ok(step) => step,
      Err(fail) => return Pace::Ready(Err(fail)),
    };
    match step {
      Ok(None) => return Pace::Ready(Ok(io.offset)),
      Ok(Some(0)) if shared.is_closed() => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
      }
      Ok(Some(0)) => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Class {
          class: crate::net::error::Class::WriteZero,
          code: None,
        }));
      }
      Ok(Some(_)) if shared.is_closed() => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
      }
      Ok(Some(count)) => io.offset += count,
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        if shared.is_closed() {
          return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
        }
        if error.kind() == ErrorKind::Interrupted {
          continue;
        }
        return Pace::Later;
      }
      Err(_) if shared.is_closed() => {
        return Pace::Ready(Err(crate::net::tcp::Fail::Closed));
      }
      Err(error) => {
        return Pace::Ready(Err(crate::net::tcp::io_fail(
          error,
          crate::net::tcp::Fail::Write,
        )));
      }
    }
  }
}

fn handshake_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  alpn: Option<String>,
) -> Result<v8::Local<'s, v8::Value>, crate::net::tcp::Fail> {
  let failed = || crate::net::tcp::Fail::Handshake;
  let info = v8::Object::new(scope);
  let value: v8::Local<v8::Value> = match alpn {
    Some(name) => v8::String::new(scope, &name).ok_or_else(failed)?.into(),
    None => v8::null(scope).into(),
  };
  let key = v8::String::new(scope, "alpnProtocol").ok_or_else(failed)?;
  let _ = info.create_data_property(scope, key.into(), value);
  Ok(info.into())
}

/// The `TlsConn` of a connection a `TlsListener` accepted.
pub(crate) fn server_conn_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parts: crate::net::tcp::ConnParts,
  config: Arc<ServerConfig>,
) -> Result<v8::Local<'s, v8::Value>, crate::net::tcp::Fail> {
  let conn = ServerConnection::new(config)
    .map_err(|_| crate::net::tcp::Fail::Handshake)?;
  let stream = Stream::Server(Box::new(StreamOwned::new(conn, parts.stream)));
  conn_value(
    scope,
    Parts {
      stream,
      local: parts.local,
      remote: parts.remote,
    },
  )
}

#[derive(yuzuko_macros::Collected)]
pub struct TlsListener {
  #[trace(skip)]
  shared: Arc<crate::net::tcp::ListenerShared>,
  #[trace(skip)]
  config: Arc<ServerConfig>,
}

impl Drop for TlsListener {
  fn drop(&mut self) {
    let _ = self.shared.mark_closed();
  }
}

#[op(name = "TlsListener")]
impl TlsListener {
  #[rename("ref")]
  fn ref_(&self) {
    self.shared.waits.set_referenced(true);
  }

  fn unref(&self) {
    self.shared.waits.set_referenced(false);
  }

  #[getter]
  fn addr(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    crate::net::tcp::address_value(scope, self.shared.bound)
  }

  fn accept(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let config = Arc::clone(&self.config);
    crate::net::tcp::rejecting(scope, |scope| {
      crate::net::tcp::accept_tls(scope, &self.shared, config)
    })
  }

  fn close(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if self.shared.mark_closed() {
      Err(crate::errors::exception(scope, "BadResource", CLOSED))
    } else {
      Ok(())
    }
  }
}

fn listen_tls(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  match listen_op(scope, args.get(0)) {
    Ok(value) => value.to_v8(scope, &mut ret),
    Err(error) => OpException::throw(error, scope),
  }
}

fn listen_op(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<New<TlsListener>, OpError> {
  let Ok(options) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_(OPTIONS));
  };
  // The certificate is checked before the net check, so a bad PEM does not
  // prompt.
  let alpn = alpn_protocols(scope, options)?;
  let cert = string_option(scope, options, "cert")?;
  let key = string_option(scope, options, "key")?;
  let (Some(cert), Some(key)) = (cert, key) else {
    return Err(OpError::type_(PAIR));
  };
  let config = server_config(&cert, &key, alpn)?;
  let shared = crate::net::tcp::bind_listener(scope, value)?;
  Ok(New(TlsListener { shared, config }))
}

fn server_config(
  cert: &str,
  key: &str,
  alpn: Vec<Vec<u8>>,
) -> Result<Arc<ServerConfig>, OpError> {
  install_provider();
  let chain = parse_pem(cert)?;
  let key = PrivateKeyDer::from_pem_slice(key.as_bytes())
    .map_err(|_| OpError::type_(KEY))?;
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let mut config = ServerConfig::builder_with_provider(provider)
    .with_safe_default_protocol_versions()
    .map_err(|_| OpError::type_(KEY))?
    .with_no_client_auth()
    .with_single_cert(chain, key)
    .map_err(|_| OpError::type_(KEY))?;
  config.alpn_protocols = alpn;
  Ok(Arc::new(config))
}

fn track(shared: &Arc<Shared>) {
  OPEN.with(|open| {
    let mut open = open.borrow_mut();
    open.retain(|weak| weak.strong_count() > 0);
    open.push(Arc::downgrade(shared));
  });
}

enum Deliver {
  Count(usize),
  Eof,
  Bytes(Vec<u8>),
  Conn(Box<Parts>),
  Handshake(Option<String>),
}

enum Finish {
  Count,
  Read(crate::net::tcp::Destination),
  Conn,
  Handshake,
}

fn apply<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  finish: Finish,
  value: Deliver,
) -> Result<v8::Local<'s, v8::Value>, crate::net::tcp::Fail> {
  match (finish, value) {
    (Finish::Count, Deliver::Count(count)) => {
      Ok(v8::Number::new(scope, count as f64).into())
    }
    (Finish::Read(_), Deliver::Eof) => Ok(v8::null(scope).into()),
    (Finish::Read(dest), Deliver::Bytes(bytes)) => {
      let count = crate::net::tcp::write_dest(scope, dest, &bytes)?;
      Ok(v8::Number::new(scope, count as f64).into())
    }
    (Finish::Conn, Deliver::Conn(parts)) => conn_value(scope, *parts),
    (Finish::Handshake, Deliver::Handshake(alpn)) => {
      handshake_value(scope, alpn)
    }
    _ => Err(crate::net::tcp::Fail::Read),
  }
}

fn conn_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parts: Parts,
) -> Result<v8::Local<'s, v8::Value>, crate::net::tcp::Fail> {
  let shared = Arc::new(Shared {
    stream: Mutex::new(Some(parts.stream)),
    local: parts.local,
    remote: parts.remote,
    closed: AtomicBool::new(false),
    reading: AtomicBool::new(false),
    writing: AtomicBool::new(false),
    write_closed: AtomicBool::new(false),
    waits: Arc::default(),
  });
  track(&shared);
  // Safety: `TlsConn::install` cached this realm's template.
  let object = unsafe { wrap_instance(scope, TlsConn { shared }) };
  Ok(object.into())
}

fn settle(
  scope: &mut v8::PinScope,
  panicked: crate::net::tcp::Fail,
  work: impl FnOnce() -> Result<Deliver, crate::net::tcp::Fail> + Send + 'static,
  finish: Finish,
) -> Result<Js, OpError> {
  crate::event_loop::jobs::settle(
    scope,
    NO_PROMISE,
    panicked,
    work,
    finish,
    apply,
    crate::net::tcp::fail_value,
  )
}

fn pace(
  scope: &mut v8::PinScope,
  waits: &Arc<Waits>,
  panicked: crate::net::tcp::Fail,
  step: Step<Result<Deliver, crate::net::tcp::Fail>>,
  finish: Finish,
) -> Result<Js, OpError> {
  crate::event_loop::jobs::settle_paced_held(
    scope,
    NO_PROMISE,
    panicked,
    IO_WAIT,
    step,
    finish,
    apply,
    crate::net::tcp::fail_value,
    Some(Arc::clone(waits)),
  )
}

use crate::js::define_function as define_fn;
use crate::js::relocate_constructor as move_constructor;

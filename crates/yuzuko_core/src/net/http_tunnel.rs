//! TLS and HTTP/2 for one accepted connection.
//!
//! Cleartext HTTP/2 is only the 24-byte connection preface. Anything else
//! stays HTTP/1. A `tls` listener finishes the handshake, then uses ALPN:
//! `h2` is HTTP/2 and every other result is HTTP/1. The HTTP/2 connection
//! carries one request. `respond` sends that response and a GOAWAY.
//! The socket is nonblocking. A `WouldBlock` result is `Pace::Later`; the
//! caller polls again. The waker is a no-op because that poll is the wake.

use std::collections::VecDeque;
use std::future::Future;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};

use rustls::ServerConfig;
use rustls::ServerConnection;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::event_loop::jobs::Pace;

pub(crate) const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
pub(crate) const TLS_CERT: &str = "The certificate must be PEM.";
pub(crate) const TLS_KEY: &str = "The private key must be PEM.";
pub(crate) const TLS_READ: &str = "The certificate could not be read.";

const MAX_BODY: usize = 1_048_576;
const MAX_TARGET: usize = 8_192;

pub(crate) struct IoFlags {
  write_blocked: AtomicBool,
  progress: AtomicBool,
}

impl IoFlags {
  fn new() -> Arc<Self> {
    Arc::new(Self {
      write_blocked: AtomicBool::new(false),
      progress: AtomicBool::new(false),
    })
  }
}

trait TlsSession: Send + Unpin {
  fn drive_io(&mut self, tcp: &mut TcpStream) -> io::Result<(usize, usize)>;
  fn still_handshaking(&self) -> bool;
  fn alpn(&self) -> Option<Vec<u8>>;
  fn pull_tls(&mut self, tcp: &mut TcpStream) -> io::Result<usize>;
  fn push_tls(&mut self, tcp: &mut TcpStream) -> io::Result<usize>;
  fn ingest(&mut self) -> Result<(), String>;
  fn read_plain(&mut self, buf: &mut [u8]) -> io::Result<usize>;
  fn write_plain(&mut self, buf: &[u8]) -> io::Result<usize>;
  fn needs_write(&self) -> bool;
  fn close_notify(&mut self);
}

impl TlsSession for ServerConnection {
  fn drive_io(&mut self, tcp: &mut TcpStream) -> io::Result<(usize, usize)> {
    std::ops::DerefMut::deref_mut(self).complete_io(tcp)
  }

  fn still_handshaking(&self) -> bool {
    self.is_handshaking()
  }

  fn alpn(&self) -> Option<Vec<u8>> {
    self.alpn_protocol().map(<[u8]>::to_vec)
  }

  fn pull_tls(&mut self, tcp: &mut TcpStream) -> io::Result<usize> {
    std::ops::DerefMut::deref_mut(self).read_tls(tcp)
  }

  fn push_tls(&mut self, tcp: &mut TcpStream) -> io::Result<usize> {
    std::ops::DerefMut::deref_mut(self).write_tls(tcp)
  }

  fn ingest(&mut self) -> Result<(), String> {
    std::ops::DerefMut::deref_mut(self)
      .process_new_packets()
      .map(|_| ())
      .map_err(|error| error.to_string())
  }

  fn read_plain(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    self.reader().read(buf)
  }

  fn write_plain(&mut self, buf: &[u8]) -> io::Result<usize> {
    self.writer().write(buf)
  }

  fn needs_write(&self) -> bool {
    self.wants_write()
  }

  fn close_notify(&mut self) {
    self.send_close_notify();
  }
}

#[cfg(test)]
impl TlsSession for rustls::ClientConnection {
  fn drive_io(&mut self, tcp: &mut TcpStream) -> io::Result<(usize, usize)> {
    std::ops::DerefMut::deref_mut(self).complete_io(tcp)
  }

  fn still_handshaking(&self) -> bool {
    self.is_handshaking()
  }

  fn alpn(&self) -> Option<Vec<u8>> {
    self.alpn_protocol().map(<[u8]>::to_vec)
  }

  fn pull_tls(&mut self, tcp: &mut TcpStream) -> io::Result<usize> {
    std::ops::DerefMut::deref_mut(self).read_tls(tcp)
  }

  fn push_tls(&mut self, tcp: &mut TcpStream) -> io::Result<usize> {
    std::ops::DerefMut::deref_mut(self).write_tls(tcp)
  }

  fn ingest(&mut self) -> Result<(), String> {
    std::ops::DerefMut::deref_mut(self)
      .process_new_packets()
      .map(|_| ())
      .map_err(|error| error.to_string())
  }

  fn read_plain(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    self.reader().read(buf)
  }

  fn write_plain(&mut self, buf: &[u8]) -> io::Result<usize> {
    self.writer().write(buf)
  }

  fn needs_write(&self) -> bool {
    self.wants_write()
  }

  fn close_notify(&mut self) {
    self.send_close_notify();
  }
}

pub(crate) struct Pipe {
  tcp: TcpStream,
  tls: Option<Box<dyn TlsSession>>,
  pending: VecDeque<u8>,
  flags: Arc<IoFlags>,
}

impl Pipe {
  pub(crate) fn open(
    tcp: TcpStream,
    config: Option<Arc<ServerConfig>>,
  ) -> io::Result<Self> {
    let tls = match config {
      Some(config) => {
        let connection = ServerConnection::new(config).map_err(|error| {
          io::Error::new(ErrorKind::InvalidData, error.to_string())
        })?;
        Some(Box::new(connection) as Box<dyn TlsSession>)
      }
      None => None,
    };
    Ok(Self {
      tcp,
      tls,
      pending: VecDeque::new(),
      flags: IoFlags::new(),
    })
  }

  #[cfg(test)]
  pub(crate) fn client(
    tcp: TcpStream,
    connection: rustls::ClientConnection,
  ) -> Self {
    Self {
      tcp,
      tls: Some(Box::new(connection)),
      pending: VecDeque::new(),
      flags: IoFlags::new(),
    }
  }

  #[cfg(test)]
  pub(crate) fn plain(tcp: TcpStream) -> Self {
    Self {
      tcp,
      tls: None,
      pending: VecDeque::new(),
      flags: IoFlags::new(),
    }
  }

  pub(crate) fn push_pending(&mut self, bytes: &[u8]) {
    self.pending.extend(bytes);
  }

  /// `Ok(true)` when the handshake is finished. `Ok(false)` when this call
  /// moved the handshake forward and the caller should call again.
  pub(crate) fn poll_handshake(&mut self) -> io::Result<bool> {
    let Some(tls) = self.tls.as_mut() else {
      return Ok(true);
    };
    if !tls.still_handshaking() {
      return Ok(true);
    }
    tls.drive_io(&mut self.tcp)?;
    Ok(!tls.still_handshaking())
  }

  pub(crate) fn is_h2(&self) -> bool {
    self
      .tls
      .as_ref()
      .and_then(|tls| tls.alpn())
      .is_some_and(|protocol| protocol == b"h2")
  }

  pub(crate) fn read_some(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    if buf.is_empty() {
      return Ok(0);
    }
    if !self.pending.is_empty() {
      let count = buf.len().min(self.pending.len());
      for slot in buf.iter_mut().take(count) {
        *slot = self.pending.pop_front().unwrap_or(0);
      }
      return Ok(count);
    }
    if self.tls.is_none() {
      return self.tcp.read(buf);
    }
    self.read_tls_plain(buf)
  }

  fn read_tls_plain(&mut self, buf: &mut [u8]) -> io::Result<usize> {
    loop {
      let tls = self.tls.as_mut().expect("tls");
      match tls.read_plain(buf) {
        Ok(count) => return Ok(count),
        Err(error) if error.kind() == ErrorKind::Interrupted => continue,
        Err(error) if error.kind() != ErrorKind::WouldBlock => {
          return Err(error);
        }
        Err(_) => {}
      }
      let count = {
        let tls = self.tls.as_mut().expect("tls");
        match tls.pull_tls(&mut self.tcp) {
          Ok(count) => count,
          Err(error) if error.kind() == ErrorKind::Interrupted => continue,
          Err(error) => return Err(error),
        }
      };
      if count == 0 {
        return Ok(0);
      }
      let tls = self.tls.as_mut().expect("tls");
      tls
        .ingest()
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
    }
  }

  pub(crate) fn write_some(&mut self, buf: &[u8]) -> io::Result<usize> {
    if self.tls.is_none() {
      return self.tcp.write(buf);
    }
    self.flush_tls()?;
    let written = {
      let tls = self.tls.as_mut().expect("tls");
      tls.write_plain(buf)?
    };
    match self.flush_tls() {
      Ok(()) if written == 0 && !buf.is_empty() => {
        self.flags.write_blocked.store(true, Ordering::Release);
        Err(io::Error::new(ErrorKind::WouldBlock, "tls write"))
      }
      Ok(()) => Ok(written),
      Err(error) if error.kind() == ErrorKind::WouldBlock && written > 0 => {
        self.flags.write_blocked.store(true, Ordering::Release);
        Ok(written)
      }
      Err(error) => Err(error),
    }
  }

  fn flush_tls(&mut self) -> io::Result<()> {
    let Some(tls) = self.tls.as_mut() else {
      return Ok(());
    };
    while tls.needs_write() {
      match tls.push_tls(&mut self.tcp) {
        Ok(0) => break,
        Ok(_) => self.flags.progress.store(true, Ordering::Release),
        Err(error) if error.kind() == ErrorKind::Interrupted => continue,
        Err(error) => return Err(error),
      }
    }
    Ok(())
  }

  pub(crate) fn shutdown_io(&mut self) -> io::Result<()> {
    if let Some(tls) = self.tls.as_mut() {
      tls.close_notify();
      let _ = self.flush_tls();
    }
    self.tcp.shutdown(Shutdown::Both)
  }
}

impl AsyncRead for Pipe {
  fn poll_read(
    self: Pin<&mut Self>,
    _cx: &mut Context<'_>,
    buf: &mut ReadBuf<'_>,
  ) -> Poll<io::Result<()>> {
    let pipe = self.get_mut();
    let unfilled = buf.initialize_unfilled();
    match pipe.read_some(unfilled) {
      Ok(count) => {
        buf.advance(count);
        Poll::Ready(Ok(()))
      }
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        Poll::Pending
      }
      Err(error) => Poll::Ready(Err(error)),
    }
  }
}

impl AsyncWrite for Pipe {
  fn poll_write(
    self: Pin<&mut Self>,
    _cx: &mut Context<'_>,
    buf: &[u8],
  ) -> Poll<io::Result<usize>> {
    let pipe = self.get_mut();
    match pipe.write_some(buf) {
      Ok(count) => {
        if count > 0 {
          pipe.flags.progress.store(true, Ordering::Release);
        }
        Poll::Ready(Ok(count))
      }
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        pipe.flags.write_blocked.store(true, Ordering::Release);
        Poll::Pending
      }
      Err(error) => Poll::Ready(Err(error)),
    }
  }

  fn poll_flush(
    self: Pin<&mut Self>,
    _cx: &mut Context<'_>,
  ) -> Poll<io::Result<()>> {
    let pipe = self.get_mut();
    match pipe.flush_tls().and_then(|()| pipe.tcp.flush()) {
      Ok(()) => Poll::Ready(Ok(())),
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        pipe.flags.write_blocked.store(true, Ordering::Release);
        Poll::Pending
      }
      Err(error) => Poll::Ready(Err(error)),
    }
  }

  fn poll_shutdown(
    self: Pin<&mut Self>,
    _cx: &mut Context<'_>,
  ) -> Poll<io::Result<()>> {
    match self.get_mut().shutdown_io() {
      Ok(()) => Poll::Ready(Ok(())),
      Err(error) if crate::net::endpoint::is_io_retry(error.kind()) => {
        Poll::Pending
      }
      Err(error) => Poll::Ready(Err(error)),
    }
  }
}

/// `Some(true)` is the HTTP/2 preface. `Some(false)` is HTTP/1.
/// `None` is a short prefix of the preface.
pub(crate) fn preface_decision(buf: &[u8]) -> Option<bool> {
  if buf.starts_with(PREFACE) {
    return Some(true);
  }
  if buf.len() >= PREFACE.len() || !PREFACE.starts_with(buf) {
    Some(false)
  } else {
    None
  }
}

pub(crate) fn server_config(
  cert_pem: &str,
  key_pem: &str,
) -> Result<Arc<ServerConfig>, &'static str> {
  let certificates = CertificateDer::pem_slice_iter(cert_pem.as_bytes())
    .collect::<Result<Vec<_>, _>>()
    .map_err(|_| TLS_READ)?;
  if certificates.is_empty() {
    return Err(TLS_CERT);
  }
  let key =
    PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).map_err(|_| TLS_KEY)?;
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let mut config = ServerConfig::builder_with_provider(provider)
    .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
    .map_err(|_| TLS_READ)?
    .with_no_client_auth()
    .with_single_cert(certificates, key)
    .map_err(|_| TLS_READ)?;
  config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
  Ok(Arc::new(config))
}

pub(crate) enum TunnelFail {
  Request,
  TooLarge,
  Write,
}

pub(crate) struct Prepared {
  pub(crate) method: String,
  pub(crate) url: String,
  pub(crate) body: Vec<u8>,
  pub(crate) traceparent: Option<String>,
  pub(crate) tracestate: Option<String>,
  pub(crate) transport: Transport,
}

pub(crate) enum Transport {
  Http1(Pipe),
  H2(Box<H2Session>),
}

impl std::fmt::Debug for Transport {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Http1(_) => formatter.write_str("Http1"),
      Self::H2(_) => formatter.write_str("H2"),
    }
  }
}

impl Transport {
  pub(crate) fn shutdown(&mut self) {
    match self {
      Self::Http1(pipe) => {
        let _ = pipe.shutdown_io();
      }
      Self::H2(session) => {
        session.connection.abrupt_shutdown(h2::Reason::NO_ERROR);
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let _ = session.connection.poll_closed(&mut context);
      }
    }
  }
}

pub(crate) struct H2Session {
  connection: h2::server::Connection<Pipe, bytes::Bytes>,
  respond: h2::server::SendResponse<bytes::Bytes>,
  flags: Arc<IoFlags>,
  send: Option<H2Send>,
}

struct H2Send {
  response: http::Response<()>,
  body: bytes::Bytes,
  stream: Option<h2::SendStream<bytes::Bytes>>,
  queued: bool,
  goaway: bool,
}

pub(crate) enum H2Read {
  Handshake {
    handshake: Pin<Box<h2::server::Handshake<Pipe, bytes::Bytes>>>,
    flags: Arc<IoFlags>,
  },
  Open(Box<H2Open>),
  Done,
}

pub(crate) struct H2Open {
  connection: Option<h2::server::Connection<Pipe, bytes::Bytes>>,
  respond: Option<h2::server::SendResponse<bytes::Bytes>>,
  body: Option<h2::RecvStream>,
  buf: Vec<u8>,
  method: String,
  url: String,
  traceparent: Option<String>,
  tracestate: Option<String>,
  content_length: Option<usize>,
  flags: Arc<IoFlags>,
}

pub(crate) fn begin(pipe: Pipe) -> H2Read {
  let flags = Arc::clone(&pipe.flags);
  H2Read::Handshake {
    handshake: Box::pin(h2::server::handshake(pipe)),
    flags,
  }
}

pub(crate) fn poll_request(
  read: &mut H2Read,
) -> Pace<Result<Prepared, TunnelFail>> {
  let waker = Waker::noop();
  let mut context = Context::from_waker(waker);
  loop {
    let current = std::mem::replace(read, H2Read::Done);
    match current {
      H2Read::Handshake {
        mut handshake,
        flags,
      } => match handshake.as_mut().poll(&mut context) {
        Poll::Pending => {
          *read = H2Read::Handshake { handshake, flags };
          return Pace::Later;
        }
        Poll::Ready(Err(_)) => return Pace::Ready(Err(TunnelFail::Request)),
        Poll::Ready(Ok(connection)) => {
          *read = H2Read::Open(Box::new(H2Open {
            connection: Some(connection),
            respond: None,
            body: None,
            buf: Vec::new(),
            method: String::new(),
            url: String::new(),
            traceparent: None,
            tracestate: None,
            content_length: None,
            flags,
          }));
        }
      },
      H2Read::Open(mut open) => {
        let step = poll_open(&mut open, &mut context);
        match step {
          OpenStep::Again => *read = H2Read::Open(open),
          OpenStep::Later => {
            *read = H2Read::Open(open);
            return Pace::Later;
          }
          OpenStep::Fail(fail) => return Pace::Ready(Err(fail)),
          OpenStep::Ready(prepared) => return Pace::Ready(Ok(*prepared)),
        }
      }
      H2Read::Done => return Pace::Ready(Err(TunnelFail::Request)),
    }
  }
}

enum OpenStep {
  Again,
  Later,
  Fail(TunnelFail),
  Ready(Box<Prepared>),
}

fn poll_open(open: &mut H2Open, context: &mut Context<'_>) -> OpenStep {
  if open.body.is_none() {
    let Some(connection) = open.connection.as_mut() else {
      return OpenStep::Fail(TunnelFail::Request);
    };
    return match connection.poll_accept(context) {
      Poll::Pending => OpenStep::Later,
      Poll::Ready(None | Some(Err(_))) => OpenStep::Fail(TunnelFail::Request),
      Poll::Ready(Some(Ok((request, respond)))) => {
        if let Err(fail) = take_headers(open, &request) {
          return OpenStep::Fail(fail);
        }
        open.body = Some(request.into_body());
        open.respond = Some(respond);
        OpenStep::Again
      }
    };
  }
  let mut drove = false;
  loop {
    let polled = {
      let Some(body) = open.body.as_mut() else {
        return OpenStep::Fail(TunnelFail::Request);
      };
      body.poll_data(context)
    };
    match polled {
      Poll::Ready(Some(Ok(chunk))) => {
        let count = chunk.len();
        if open.buf.len().saturating_add(count) > MAX_BODY {
          return OpenStep::Fail(TunnelFail::TooLarge);
        }
        if open
          .content_length
          .is_some_and(|length| open.buf.len() + count > length)
        {
          return OpenStep::Fail(TunnelFail::Request);
        }
        open.buf.extend_from_slice(&chunk);
        let Some(body) = open.body.as_mut() else {
          return OpenStep::Fail(TunnelFail::Request);
        };
        if body.flow_control().release_capacity(count).is_err() {
          return OpenStep::Fail(TunnelFail::Request);
        }
      }
      Poll::Ready(Some(Err(_))) => return OpenStep::Fail(TunnelFail::Request),
      Poll::Ready(None) => {
        if open
          .content_length
          .is_some_and(|length| length != open.buf.len())
        {
          return OpenStep::Fail(TunnelFail::Request);
        }
        let Some(connection) = open.connection.take() else {
          return OpenStep::Fail(TunnelFail::Request);
        };
        let Some(respond) = open.respond.take() else {
          return OpenStep::Fail(TunnelFail::Request);
        };
        return OpenStep::Ready(Box::new(Prepared {
          method: std::mem::take(&mut open.method),
          url: std::mem::take(&mut open.url),
          body: std::mem::take(&mut open.buf),
          traceparent: open.traceparent.take(),
          tracestate: open.tracestate.take(),
          transport: Transport::H2(Box::new(H2Session {
            connection,
            respond,
            flags: Arc::clone(&open.flags),
            send: None,
          })),
        }));
      }
      Poll::Pending if drove => return OpenStep::Later,
      Poll::Pending => {
        let Some(connection) = open.connection.as_mut() else {
          return OpenStep::Fail(TunnelFail::Request);
        };
        match connection.poll_closed(context) {
          Poll::Pending => drove = true,
          Poll::Ready(_) => return OpenStep::Fail(TunnelFail::Request),
        }
      }
    }
  }
}

fn take_headers(
  open: &mut H2Open,
  request: &http::Request<h2::RecvStream>,
) -> Result<(), TunnelFail> {
  let method = request.method().as_str();
  if method.is_empty() || method.len() > 64 || !is_token(method) {
    return Err(TunnelFail::Request);
  }
  let url = request
    .uri()
    .path_and_query()
    .map(|path| path.as_str())
    .unwrap_or("");
  if !url.starts_with('/') || url.len() > MAX_TARGET {
    return Err(TunnelFail::Request);
  }
  if request
    .headers()
    .contains_key(http::header::TRANSFER_ENCODING)
  {
    return Err(TunnelFail::Request);
  }
  let mut content_length = None;
  for value in request.headers().get_all(http::header::CONTENT_LENGTH) {
    let text = value.to_str().map_err(|_| TunnelFail::Request)?;
    let parsed = parse_content_length(text)?;
    if content_length.is_some_and(|existing| existing != parsed) {
      return Err(TunnelFail::Request);
    }
    content_length = Some(parsed);
  }
  open.method = method.to_string();
  open.url = url.to_string();
  open.content_length = content_length;
  open.traceparent = header_text(request, "traceparent");
  open.tracestate = header_text(request, "tracestate");
  Ok(())
}

fn header_text(
  request: &http::Request<h2::RecvStream>,
  name: &str,
) -> Option<String> {
  request
    .headers()
    .get(name)
    .and_then(|value| value.to_str().ok())
    .map(|value| value.trim().to_string())
}

fn parse_content_length(value: &str) -> Result<usize, TunnelFail> {
  let value = value.trim();
  if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
    return Err(TunnelFail::Request);
  }
  let number: u64 = value.parse().map_err(|_| TunnelFail::Request)?;
  if number > MAX_BODY as u64 {
    return Err(TunnelFail::TooLarge);
  }
  Ok(number as usize)
}

pub(crate) fn is_token(value: &str) -> bool {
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

pub(crate) fn queue_response(
  session: &mut H2Session,
  status: u16,
  content_type: &str,
  extra: &[(String, String)],
  body: &[u8],
) -> Result<(), TunnelFail> {
  if session.send.is_some() {
    return Ok(());
  }
  let mut builder = http::Response::builder().status(status);
  if !matches!(status, 204 | 304) {
    builder = builder
      .header(http::header::CONTENT_TYPE, content_type)
      .header(http::header::CONTENT_LENGTH, body.len().to_string());
  }
  for (name, value) in extra {
    builder = builder.header(name, value);
  }
  let response = builder.body(()).map_err(|_| TunnelFail::Write)?;
  session.send = Some(H2Send {
    response,
    body: bytes::Bytes::copy_from_slice(body),
    stream: None,
    queued: false,
    goaway: false,
  });
  Ok(())
}

pub(crate) fn poll_response(
  session: &mut H2Session,
) -> Pace<Result<(), TunnelFail>> {
  let Some(send) = session.send.as_mut() else {
    return Pace::Ready(Err(TunnelFail::Write));
  };
  let waker = Waker::noop();
  let mut context = Context::from_waker(waker);
  session.flags.write_blocked.store(false, Ordering::Release);
  loop {
    if send.stream.is_none() {
      let end = send.body.is_empty();
      let response =
        std::mem::replace(&mut send.response, http::Response::new(()));
      match session.respond.send_response(response, end) {
        Ok(stream) => {
          send.queued = end;
          send.stream = Some(stream);
        }
        Err(_) => return Pace::Ready(Err(TunnelFail::Write)),
      }
    }
    if !send.body.is_empty() {
      let stream = send.stream.as_mut().expect("send stream");
      let available = stream.capacity();
      if available == 0 {
        let want = send.body.len().min(MAX_BODY);
        stream.reserve_capacity(want);
        let mut drove = false;
        loop {
          match stream.poll_capacity(&mut context) {
            Poll::Pending if drove => return Pace::Later,
            Poll::Pending => match session.connection.poll_closed(&mut context)
            {
              Poll::Pending => drove = true,
              Poll::Ready(_) => return Pace::Ready(Err(TunnelFail::Write)),
            },
            Poll::Ready(Some(Ok(_))) => break,
            Poll::Ready(_) => return Pace::Ready(Err(TunnelFail::Write)),
          }
        }
        continue;
      }
      let count = available.min(send.body.len());
      let data = send.body.split_to(count);
      let end = send.body.is_empty();
      if stream.send_data(data, end).is_err() {
        return Pace::Ready(Err(TunnelFail::Write));
      }
      if end {
        send.queued = true;
      }
      continue;
    }
    if send.queued && !send.goaway {
      session.connection.graceful_shutdown();
      send.goaway = true;
    }
    session.flags.progress.store(false, Ordering::Release);
    match session.connection.poll_closed(&mut context) {
      Poll::Ready(_) => return Pace::Ready(Ok(())),
      Poll::Pending => {
        let blocked = session.flags.write_blocked.load(Ordering::Acquire);
        let progress = session.flags.progress.swap(false, Ordering::AcqRel);
        if blocked {
          return Pace::Later;
        }
        if progress {
          continue;
        }
        if send.queued {
          return Pace::Ready(Ok(()));
        }
        return Pace::Later;
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::{PREFACE, TLS_CERT, TLS_READ, preface_decision, server_config};

  #[test]
  fn preface_is_only_the_connection_preface() {
    assert_eq!(preface_decision(b""), None);
    assert_eq!(preface_decision(b"PRI"), None);
    assert_eq!(preface_decision(b"GET /"), Some(false));
    assert_eq!(preface_decision(PREFACE), Some(true));
    let mut extra = PREFACE.to_vec();
    extra.extend_from_slice(b"extra");
    assert_eq!(preface_decision(&extra), Some(true));
  }

  #[test]
  fn a_certificate_that_is_not_pem_is_named() {
    assert_eq!(server_config("", "key").err(), Some(TLS_CERT));
    assert_eq!(server_config("not pem", "key").err(), Some(TLS_CERT));
    let bad = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----";
    assert_eq!(server_config(bad, "key").err(), Some(TLS_READ));
  }
}

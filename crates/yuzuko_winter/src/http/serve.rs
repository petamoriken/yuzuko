//! `Yuzuko.serve`, as `Deno.serve`.
//!
//! A thread of each server accepts connections and speaks HTTP with hyper.
//! The realm takes requests off a queue, and `serve.js` calls the handler and
//! reads the response body into a channel of the connection.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener as StdListener, UdpSocket};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::body::{Body, Frame, Incoming, SizeHint};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::sync::{mpsc, oneshot, watch};
use yuzuko_core::op::{OpError, OpException};
use yuzuko_core::telemetry;

use crate::http::HttpBody;

mod h3;

const SCRIPT: &str = include_str!("serve.js");
/// How long a TLS client has to finish its handshake.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

const PEM: &str = "cert and key must be given together, as PEM strings.";
const CERT: &str = "The certificate is not valid PEM.";
const KEY: &str = "The private key does not match the certificate.";
const HTTP3: &str = "http3 needs cert and key.";
const GONE: &str = "The client closed the connection.";
const CHUNK: &str = "A response body chunk must be a Uint8Array.";

struct Arrived {
  method: String,
  path: String,
  authority: Option<String>,
  version: String,
  headers: Vec<(String, String)>,
  remote: SocketAddr,
  local: SocketAddr,
  body: Option<HttpBody>,
  upgrade: Option<hyper::upgrade::OnUpgrade>,
  received: Instant,
  reply: oneshot::Sender<hyper::Response<Outgoing>>,
  /// Whether the whole response was sent, once the connection is done.
  ended: oneshot::Receiver<bool>,
}

#[derive(Default)]
struct Queue {
  arrived: VecDeque<Arrived>,
  /// Every connection has ended.
  over: bool,
  wake: Option<yuzuko_core::Listen>,
}

/// What a server thread shares with its realm.
struct Shared {
  queue: Mutex<Queue>,
  stop: watch::Sender<bool>,
  /// WebSockets still open. The thread runs until they end.
  #[cfg(feature = "socket")]
  sockets: watch::Sender<usize>,
  secure: bool,
  /// The `alt-svc` that tells an HTTP/1.1 or HTTP/2 client about HTTP/3.
  alt_svc: Option<hyper::header::HeaderValue>,
}

impl Shared {
  fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
    self.queue.lock().unwrap_or_else(|error| error.into_inner())
  }

  fn push(&self, change: impl FnOnce(&mut Queue)) {
    let wake = {
      let mut queue = self.queue();
      change(&mut queue);
      queue.wake.take()
    };
    if let Some(wake) = wake {
      wake.notify();
    }
  }
}

struct Server {
  shared: Arc<Shared>,
  runtime: tokio::runtime::Handle,
  referenced: Cell<bool>,
  waiting: Cell<Option<u64>>,
}

struct Exchange {
  runtime: tokio::runtime::Handle,
  reply: Option<oneshot::Sender<hyper::Response<Outgoing>>>,
  chunks: Option<mpsc::Sender<io::Result<Bytes>>>,
  ended: Option<oneshot::Receiver<bool>>,
  /// The connection is done, and no response has been given yet.
  over: bool,
  stream: Option<v8::Global<v8::Object>>,
  span: Option<telemetry::ServerSpan>,
  #[cfg(feature = "socket")]
  upgradable: Option<Upgradable>,
}

impl Drop for Exchange {
  fn drop(&mut self) {
    if self.reply.is_some()
      && let Some(span) = self.span.take()
    {
      end_span(span, None, 0, Some("dropped"));
    }
  }
}

thread_local! {
  static SERVERS: RefCell<HashMap<u32, Rc<Server>>> = RefCell::default();
  static EXCHANGES: RefCell<HashMap<u32, Exchange>> = RefCell::default();
  static LAST_ID: Cell<u32> = const { Cell::new(0) };
}

fn next_id() -> u32 {
  LAST_ID.with(|last| {
    last.set(last.get().wrapping_add(1));
    last.get()
  })
}

fn end_span(
  span: telemetry::ServerSpan,
  status: Option<u16>,
  response_len: usize,
  error: Option<&str>,
) {
  telemetry::end_server(telemetry::ServerEnd {
    token: span.token,
    status,
    response_len,
    error: error.map(String::from),
  });
}

/// Stops every server of a realm that is ending.
pub(crate) fn clear() {
  EXCHANGES.with(|exchanges| exchanges.borrow_mut().clear());
  for (_, server) in SERVERS.with(|servers| servers.take()) {
    let _ = server.shared.stop.send(true);
  }
}

// ---- The server thread ----

/// Reports how an exchange ended when it is dropped, with the connection's
/// future or with the response body.
struct Ending {
  report: Option<oneshot::Sender<bool>>,
  complete: bool,
}

impl Drop for Ending {
  fn drop(&mut self) {
    if let Some(report) = self.report.take() {
      let _ = report.send(self.complete);
    }
  }
}

/// The response body a connection writes.
struct Outgoing {
  content: Content,
  /// The bytes a `content-length` of a streamed body still announces.
  announced: Option<u64>,
  ending: Option<Ending>,
}

enum Content {
  Full(Option<Bytes>),
  Chunks(mpsc::Receiver<io::Result<Bytes>>),
}

impl Outgoing {
  fn complete(&mut self) {
    if let Some(ending) = self.ending.as_mut() {
      ending.complete = true;
    }
  }
}

impl Body for Outgoing {
  type Data = Bytes;
  type Error = io::Error;

  fn poll_frame(
    mut self: Pin<&mut Self>,
    cx: &mut Context<'_>,
  ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
    let chunk = match &mut self.content {
      Content::Full(bytes) => {
        let bytes = bytes.take();
        self.complete();
        return Poll::Ready(bytes.map(|bytes| Ok(Frame::data(bytes))));
      }
      Content::Chunks(chunks) => std::task::ready!(chunks.poll_recv(cx)),
    };
    // hyper stops asking once it has written the length announced.
    if let (Some(announced), Some(Ok(bytes))) = (self.announced, &chunk) {
      self.announced = Some(announced.saturating_sub(bytes.len() as u64));
    }
    if chunk.as_ref().is_none_or(Result::is_err) || self.announced == Some(0) {
      self.complete();
    }
    Poll::Ready(chunk.map(|chunk| chunk.map(Frame::data)))
  }

  fn is_end_stream(&self) -> bool {
    matches!(self.content, Content::Full(None))
  }

  fn size_hint(&self) -> SizeHint {
    match &self.content {
      Content::Full(bytes) => {
        SizeHint::with_exact(bytes.as_ref().map_or(0, |b| b.len() as u64))
      }
      Content::Chunks(_) => SizeHint::default(),
    }
  }
}

/// A header value as the one byte per code point that Fetch keeps.
fn latin1(bytes: &[u8]) -> String {
  bytes.iter().map(|&byte| char::from(byte)).collect()
}

/// What `upgradeWebSocket` needs of a request that asks to be one.
#[cfg(feature = "socket")]
struct Upgradable {
  request: v8::Global<v8::Object>,
  url: String,
  key: String,
  upgrade: hyper::upgrade::OnUpgrade,
  shared: Arc<Shared>,
}

async fn request(
  shared: Arc<Shared>,
  mut request: hyper::Request<Incoming>,
  remote: SocketAddr,
  local: SocketAddr,
) -> Result<hyper::Response<Outgoing>, Infallible> {
  let upgrade =
    asks_web_socket(&request).then(|| hyper::upgrade::on(&mut request));
  let (parts, incoming) = request.into_parts();
  let body = (!incoming.is_end_stream()).then(|| {
    let body = HttpBody::new(Arc::new(AtomicBool::new(false)));
    tokio::spawn(crate::http::forward_body(incoming, body.clone(), None));
    body
  });
  let head = parts.method == hyper::Method::HEAD;
  let exchange = Head {
    parts,
    body,
    upgrade,
    remote,
    local,
  };
  // Dropped with this future when the client leaves before the answer.
  let (mut response, mut ending) = hand_over(&shared, exchange).await;
  // hyper does not read the body of an answer to `HEAD`, or an empty one.
  ending.complete = head || response.body().is_end_stream();
  response.body_mut().ending = Some(ending);
  if let Some(alt_svc) = &shared.alt_svc
    && !response.headers().contains_key(hyper::header::ALT_SVC)
  {
    response
      .headers_mut()
      .insert(hyper::header::ALT_SVC, alt_svc.clone());
  }
  Ok(response)
}

/// What a connection read of one request.
struct Head {
  parts: hyper::http::request::Parts,
  body: Option<HttpBody>,
  upgrade: Option<hyper::upgrade::OnUpgrade>,
  remote: SocketAddr,
  local: SocketAddr,
}

/// Queues a request for the realm and waits for the answer. The [`Ending`]
/// goes with what writes the response.
async fn hand_over(
  shared: &Shared,
  head: Head,
) -> (hyper::Response<Outgoing>, Ending) {
  let received = Instant::now();
  let Head {
    parts,
    body,
    upgrade,
    remote,
    local,
  } = head;
  let (reply, replied) = oneshot::channel();
  let (report, ended) = oneshot::channel();
  let ending = Ending {
    report: Some(report),
    complete: false,
  };
  let arrived = Arrived {
    method: parts.method.as_str().to_string(),
    path: parts
      .uri
      .path_and_query()
      .map_or_else(|| String::from("/"), ToString::to_string),
    authority: parts.uri.authority().map(ToString::to_string).or_else(|| {
      let host = parts.headers.get(hyper::header::HOST)?;
      host.to_str().ok().map(String::from)
    }),
    version: match parts.version {
      hyper::Version::HTTP_10 => "1.0",
      hyper::Version::HTTP_2 => "2",
      hyper::Version::HTTP_3 => "3",
      _ => "1.1",
    }
    .to_string(),
    headers: parts
      .headers
      .iter()
      .map(|(name, value)| {
        (name.as_str().to_string(), latin1(value.as_bytes()))
      })
      .collect(),
    remote,
    local,
    body,
    upgrade,
    received,
    reply,
    ended,
  };
  shared.push(|queue| queue.arrived.push_back(arrived));
  let response = replied.await.unwrap_or_else(|_| {
    let mut response = hyper::Response::new(Outgoing {
      content: Content::Full(None),
      announced: None,
      ending: None,
    });
    *response.status_mut() = hyper::StatusCode::INTERNAL_SERVER_ERROR;
    response
  });
  (response, ending)
}

/// The guard `wait_for` returns must not live across another await.
async fn stopped(stop: &mut watch::Receiver<bool>) {
  let _ = stop.wait_for(|stop| *stop).await;
}

/// Whether an HTTP/1.1 request is a WebSocket opening handshake.
fn asks_web_socket(request: &hyper::Request<Incoming>) -> bool {
  let headers = request.headers();
  let lists = |name, wanted: &str| {
    headers.get_all(name).iter().any(|value| {
      value.to_str().is_ok_and(|value| {
        value
          .split(',')
          .any(|item| item.trim().eq_ignore_ascii_case(wanted))
      })
    })
  };
  request.method() == hyper::Method::GET
    && request.version() == hyper::Version::HTTP_11
    && lists(hyper::header::UPGRADE, "websocket")
    && lists(hyper::header::CONNECTION, "upgrade")
    && lists(hyper::header::SEC_WEBSOCKET_VERSION, "13")
    && headers.contains_key(hyper::header::SEC_WEBSOCKET_KEY)
}

async fn connection(
  shared: Arc<Shared>,
  tls: Option<tokio_rustls::TlsAcceptor>,
  stream: tokio::net::TcpStream,
  remote: SocketAddr,
) {
  let _ = stream.set_nodelay(true);
  let Ok(local) = stream.local_addr() else {
    return;
  };
  let mut stop = shared.stop.subscribe();
  let builder = {
    let mut builder =
      hyper_util::server::conn::auto::Builder::new(TokioExecutor::new());
    builder.http1().timer(TokioTimer::new());
    builder
  };
  let service = hyper::service::service_fn({
    let shared = Arc::clone(&shared);
    move |incoming| request(Arc::clone(&shared), incoming, remote, local)
  });
  macro_rules! serve {
    ($io:expr) => {{
      let conn =
        builder.serve_connection_with_upgrades(TokioIo::new($io), service);
      tokio::pin!(conn);
      tokio::select! {
        _ = conn.as_mut() => {}
        _ = stopped(&mut stop) => {
          conn.as_mut().graceful_shutdown();
          let _ = conn.await;
        }
      }
    }};
  }
  let Some(tls) = tls else {
    serve!(stream);
    return;
  };
  let handshake = tokio::time::timeout(HANDSHAKE_WAIT, tls.accept(stream));
  let stream = tokio::select! {
    stream = handshake => stream,
    _ = stopped(&mut stop) => return,
  };
  if let Ok(Ok(stream)) = stream {
    serve!(stream);
  }
}

async fn accept(
  shared: Arc<Shared>,
  listener: tokio::net::TcpListener,
  tls: Option<tokio_rustls::TlsAcceptor>,
) {
  let mut stop = shared.stop.subscribe();
  let mut connections = tokio::task::JoinSet::new();
  loop {
    tokio::select! {
      biased;
      _ = stopped(&mut stop) => break,
      Some(_) = connections.join_next() => {}
      accepted = listener.accept() => match accepted {
        Ok((stream, remote)) => {
          connections.spawn(connection(
            Arc::clone(&shared),
            tls.clone(),
            stream,
            remote,
          ));
        }
        // Out of descriptors, say. Waiting lets some be returned.
        Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
      }
    }
  }
  drop(listener);
  while connections.join_next().await.is_some() {}
}

fn spawn_server(
  shared: Arc<Shared>,
  listener: StdListener,
  tls: Option<Arc<ServerConfig>>,
  quic: Option<(UdpSocket, quinn::ServerConfig)>,
) -> io::Result<tokio::runtime::Handle> {
  listener.set_nonblocking(true)?;
  let runtime = tokio::runtime::Builder::new_current_thread()
    .enable_all()
    .build()?;
  let handle = runtime.handle().clone();
  let endpoint = {
    let _entered = runtime.enter();
    quic
      .map(|(socket, config)| h3::endpoint(socket, config))
      .transpose()?
  };
  std::thread::Builder::new()
    .name(String::from("yuzuko-serve"))
    .spawn(move || {
      runtime.block_on(async {
        if let Ok(listener) = tokio::net::TcpListener::from_std(listener) {
          let tls = tls.map(tokio_rustls::TlsAcceptor::from);
          let quic = async {
            if let Some(endpoint) = endpoint {
              h3::accept(Arc::clone(&shared), endpoint).await;
            }
          };
          tokio::join!(accept(Arc::clone(&shared), listener, tls), quic);
        }
      });
      shared.push(|queue| queue.over = true);
      #[cfg(feature = "socket")]
      runtime.block_on(async {
        let mut open = shared.sockets.subscribe();
        let _ = open.wait_for(|open| *open == 0).await;
      });
    })?;
  Ok(handle)
}

type Credentials = (Vec<CertificateDer<'static>>, PrivateKeyDer<'static>);

fn credentials(cert: &str, key: &str) -> Result<Credentials, OpError> {
  let chain = CertificateDer::pem_slice_iter(cert.as_bytes())
    .collect::<Result<Vec<_>, _>>()
    .map_err(|_| OpError::type_(CERT))?;
  if chain.is_empty() {
    return Err(OpError::type_(CERT));
  }
  let key = PrivateKeyDer::from_pem_slice(key.as_bytes())
    .map_err(|_| OpError::type_(KEY))?;
  Ok((chain, key))
}

/// The TLS of a listener that speaks `protocols`, in the versions `versions`.
fn server_config(
  (chain, key): &Credentials,
  versions: &[&'static rustls::SupportedProtocolVersion],
  protocols: &[&str],
) -> Result<ServerConfig, OpError> {
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let mut config = ServerConfig::builder_with_provider(provider)
    .with_protocol_versions(versions)
    .map_err(|_| OpError::type_(KEY))?
    .with_no_client_auth()
    .with_single_cert(chain.clone(), key.clone_key())
    .map_err(|_| OpError::type_(KEY))?;
  config.alpn_protocols = protocols
    .iter()
    .map(|name| name.as_bytes().to_vec())
    .collect();
  Ok(config)
}

/// A WebSocket that `upgradeWebSocket` started.
#[cfg(feature = "socket")]
pub struct UpgradedSocket<'s> {
  pub connection: crate::http::websocket::Connection,
  pub url: String,
  /// The `101` response the handler has to return.
  pub response: v8::Local<'s, v8::Object>,
}

/// Answers the opening handshake of `request`, which `serve` received.
#[cfg(feature = "socket")]
pub fn upgrade_web_socket<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  request: v8::Local<v8::Value>,
  protocol: Option<String>,
  idle: Option<Duration>,
) -> Result<UpgradedSocket<'s>, OpError> {
  const NOT: &str = "The request is not a WebSocket handshake that serve received, or it has been upgraded.";
  if let Some(protocol) = &protocol
    && !crate::http::websocket::valid_protocol(protocol)
  {
    return Err(OpError::type_("The protocol is not a token."));
  }
  let request = v8::Local::<v8::Object>::try_from(request)
    .map_err(|_| OpError::type_(NOT))?;
  let wanted = v8::Global::new(scope, request);
  let taken = EXCHANGES.with(|exchanges| {
    exchanges.borrow_mut().values_mut().find_map(|exchange| {
      if exchange.upgradable.as_ref()?.request != wanted {
        return None;
      }
      Some((exchange.upgradable.take()?, exchange.runtime.clone()))
    })
  });
  let (upgradable, runtime) = taken.ok_or_else(|| OpError::type_(NOT))?;
  let mut headers = vec![
    (String::from("upgrade"), String::from("websocket")),
    (String::from("connection"), String::from("Upgrade")),
    (
      String::from("sec-websocket-accept"),
      crate::http::websocket::accept_key(&upgradable.key),
    ),
  ];
  if let Some(protocol) = &protocol {
    headers.push((String::from("sec-websocket-protocol"), protocol.clone()));
  }
  let response = crate::http::fetch::switching_protocols(scope, headers)?;
  let shared = upgradable.shared;
  shared.sockets.send_modify(|open| *open += 1);
  let connection = crate::http::websocket::accept(
    upgradable.upgrade,
    &runtime,
    protocol.unwrap_or_default(),
    idle,
    move || shared.sockets.send_modify(|open| *open -= 1),
  );
  Ok(UpgradedSocket {
    connection,
    url: upgradable.url,
    response,
  })
}

// ---- The host functions `serve.js` calls ----

type Args<'s> = v8::FunctionCallbackArguments<'s>;

fn failed() -> OpError {
  OpError::type_("The server operation failed.")
}

fn answer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  result: Result<v8::Local<'s, v8::Value>, OpError>,
  ret: &mut v8::ReturnValue,
) {
  match result {
    Ok(value) => ret.set(value),
    Err(error) => OpException::throw(error, scope),
  }
}

fn id_of(scope: &mut v8::PinScope, args: &Args) -> u32 {
  args.get(0).uint32_value(scope).unwrap_or(0)
}

fn server_of(id: u32) -> Option<Rc<Server>> {
  SERVERS.with(|servers| servers.borrow().get(&id).cloned())
}

fn text<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  value: &str,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  v8::String::new(scope, value)
    .map(Into::into)
    .ok_or_else(failed)
}

fn start(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let result = start_server(scope, &args);
  answer(scope, result, &mut ret);
}

fn start_server<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &Args,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let (cert, key) = (args.get(1), args.get(2));
  let http3 = args.get(3).is_true();
  let credentials = if cert.is_undefined() && key.is_undefined() {
    None
  } else {
    if !cert.is_string() || !key.is_string() {
      return Err(OpError::type_(PEM));
    }
    let cert = cert.to_rust_string_lossy(scope);
    let key = key.to_rust_string_lossy(scope);
    Some(credentials(&cert, &key)?)
  };
  if http3 && credentials.is_none() {
    return Err(OpError::type_(HTTP3));
  }
  let tls = credentials
    .as_ref()
    .map(|credentials| {
      let config =
        server_config(credentials, rustls::ALL_VERSIONS, &["h2", "http/1.1"])?;
      Ok::<_, OpError>(Arc::new(config))
    })
    .transpose()?;
  let quic = match &credentials {
    Some(credentials) if http3 => Some(h3::config(credentials)?),
    _ => None,
  };
  let (listener, socket) = if quic.is_some() {
    let (listener, socket) =
      yuzuko_core::bind_server_with_datagram(scope, args.get(0))?;
    (listener, Some(socket))
  } else {
    (yuzuko_core::bind_server(scope, args.get(0))?, None)
  };
  let bound = listener.local_addr().map_err(|_| failed())?;
  let secure = tls.is_some();
  let alt_svc = socket.as_ref().and_then(|_| {
    let value = format!("h3=\":{}\"; ma=86400", bound.port());
    hyper::header::HeaderValue::from_str(&value).ok()
  });
  let shared = Arc::new(Shared {
    queue: Mutex::default(),
    stop: watch::Sender::new(false),
    secure,
    alt_svc,
    #[cfg(feature = "socket")]
    sockets: watch::Sender::new(0),
  });
  let runtime =
    spawn_server(Arc::clone(&shared), listener, tls, socket.zip(quic))
      .map_err(|_| failed())?;
  let id = next_id();
  SERVERS.with(|servers| {
    servers.borrow_mut().insert(
      id,
      Rc::new(Server {
        shared,
        runtime,
        referenced: Cell::new(true),
        waiting: Cell::new(None),
      }),
    )
  });
  let fields = [
    v8::Integer::new_from_unsigned(scope, id).into(),
    text(scope, &bound.ip().to_string())?,
    v8::Integer::new(scope, i32::from(bound.port())).into(),
    v8::Boolean::new(scope, secure).into(),
  ];
  Ok(v8::Array::new_with_elements(scope, &fields).into())
}

/// Resolves the next request of a server, or `null` when it has finished.
fn next(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let id = id_of(scope, &args);
  let resolver = yuzuko_core::op::resolver(scope);
  ret.set(resolver.get_promise(scope).into());
  let resolver = v8::Global::new(scope, resolver);
  deliver(scope, id, resolver);
}

fn deliver(
  scope: &mut v8::PinScope,
  id: u32,
  resolver: v8::Global<v8::PromiseResolver>,
) {
  let Some(server) = server_of(id) else {
    let resolver = v8::Local::new(scope, &resolver);
    let null = v8::null(scope).into();
    let _ = resolver.resolve(scope, null);
    return;
  };
  let (arrived, over) = {
    let mut queue = server.shared.queue();
    let arrived = queue.arrived.pop_front();
    if arrived.is_none() && !queue.over {
      // Under the lock, so a request that arrives now still wakes this.
      let listen = yuzuko_core::listen(move |scope| {
        deliver(scope, id, resolver);
      });
      server.waiting.set(Some(listen.id()));
      yuzuko_core::set_listen_referenced(listen.id(), server.referenced.get());
      queue.wake = Some(listen);
      return;
    }
    (arrived, queue.over)
  };
  server.waiting.set(None);
  let resolver = v8::Local::new(scope, &resolver);
  let Some(arrived) = arrived else {
    debug_assert!(over);
    SERVERS.with(|servers| servers.borrow_mut().remove(&id));
    let null = v8::null(scope).into();
    let _ = resolver.resolve(scope, null);
    return;
  };
  match item(scope, &server, arrived) {
    Ok(value) => {
      let _ = resolver.resolve(scope, value);
    }
    Err(error) => {
      v8::tc_scope!(let tc, scope);
      OpException::throw(error, tc);
      if let Some(exception) = tc.exception() {
        tc.reset();
        let _ = resolver.reject(tc, exception);
      }
    }
  }
}

/// `[rid, request, remoteHostname, remotePort]`.
fn item<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  server: &Server,
  arrived: Arrived,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let scheme = if server.shared.secure {
    "https"
  } else {
    "http"
  };
  // A `Host` that is not an authority must not reshape the URL.
  let authority = arrived
    .authority
    .filter(|host| {
      !host.is_empty()
        && !host.contains(['/', '\\', '?', '#', '@', ' '])
        && url::Url::parse(&format!("{scheme}://{host}/")).is_ok()
    })
    .unwrap_or_else(|| arrived.local.to_string());
  let url = format!("{scheme}://{authority}{}", arrived.path);
  let body_len = arrived
    .headers
    .iter()
    .find(|(name, _)| name == "content-length")
    .and_then(|(_, value)| value.parse().ok())
    .unwrap_or(0);
  let header = |wanted: &str| {
    arrived
      .headers
      .iter()
      .find(|(name, _)| name == wanted)
      .map(|(_, value)| value.clone())
  };
  let parent = telemetry::read_context(scope);
  let span = telemetry::begin_server(telemetry::ServerCall {
    method: arrived.method.clone(),
    target: arrived.path.clone(),
    version: arrived.version,
    scheme: scheme.to_string(),
    body_len,
    received: arrived.received,
    server: arrived.local,
    traceparent: header("traceparent"),
    tracestate: header("tracestate"),
    parent,
  });
  #[cfg(feature = "socket")]
  let asked = arrived.upgrade.zip(header("sec-websocket-key"));
  #[cfg(feature = "socket")]
  let socket_url = format!("ws{}", &url["http".len()..]);
  #[cfg(not(feature = "socket"))]
  let _ = arrived.upgrade;
  let stream = arrived
    .body
    .map(|body| crate::http::fetch::incoming_stream(scope, body));
  let request = crate::http::server_request(
    scope,
    arrived.method,
    url,
    arrived.headers,
    stream.clone(),
  )?;
  #[cfg(feature = "socket")]
  let upgradable = asked.map(|(upgrade, key)| Upgradable {
    request: v8::Global::new(scope, request),
    url: socket_url,
    key,
    upgrade,
    shared: Arc::clone(&server.shared),
  });
  let rid = next_id();
  EXCHANGES.with(|exchanges| {
    exchanges.borrow_mut().insert(
      rid,
      Exchange {
        runtime: server.runtime.clone(),
        reply: Some(arrived.reply),
        chunks: None,
        ended: Some(arrived.ended),
        over: false,
        stream,
        span,
        #[cfg(feature = "socket")]
        upgradable,
      },
    )
  });
  let remote_ip: IpAddr = arrived.remote.ip().to_canonical();
  let fields = [
    v8::Integer::new_from_unsigned(scope, rid).into(),
    request.into(),
    text(scope, &remote_ip.to_string())?,
    v8::Integer::new(scope, i32::from(arrived.remote.port())).into(),
  ];
  Ok(v8::Array::new_with_elements(scope, &fields).into())
}

/// Gives the request its signal, and makes its trace context current for the
/// handler.
fn enter(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let rid = id_of(scope, &args);
  if let Ok(signal) = v8::Local::<v8::Object>::try_from(args.get(2)) {
    crate::http::set_request_signal(scope, args.get(1), signal);
  }
  let context = EXCHANGES.with(|exchanges| {
    let exchanges = exchanges.borrow();
    Some(exchanges.get(&rid)?.span.as_ref()?.context.clone())
  });
  if let Some(context) = context {
    telemetry::publish_context(scope, &context);
  }
}

/// Sends the head of a response. Returns whether its body has to be read
/// from the stream.
fn respond(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let result = send_head(scope, &args);
  answer(scope, result, &mut ret);
}

fn send_head<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &Args,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let rid = id_of(scope, args);
  let response = crate::http::fetch::server_response(scope, args.get(1))?;
  let mut head = hyper::Response::builder().status(response.status);
  for (name, value) in &response.headers {
    let value: Vec<u8> = value.chars().map(|c| c as u8).collect();
    let value = hyper::header::HeaderValue::from_bytes(&value)
      .map_err(|_| OpError::type_("A response header value is invalid."))?;
    head = head.header(name.as_str(), value);
  }
  if !response.status_text.is_empty()
    && let Ok(reason) =
      hyper::ext::ReasonPhrase::try_from(response.status_text.as_bytes())
  {
    head = head.extension(reason);
  }
  let announced = response
    .headers
    .iter()
    .find(|(name, _)| name == "content-length")
    .and_then(|(_, value)| value.parse().ok());
  let pumped = response.body.is_none();
  let (content, chunks, length) = match response.body {
    Some(bytes) => {
      let length = bytes.len();
      let bytes = (length > 0).then(|| Bytes::from(bytes));
      (Content::Full(bytes), None, length)
    }
    None => {
      let (chunks, received) = mpsc::channel(1);
      (Content::Chunks(received), Some(chunks), 0)
    }
  };
  let head = head
    .body(Outgoing {
      content,
      announced,
      ending: None,
    })
    .map_err(|_| OpError::type_("A response header is invalid."))?;
  let status = response.status;
  EXCHANGES.with(|exchanges| {
    let mut exchanges = exchanges.borrow_mut();
    let exchange = exchanges.get_mut(&rid).ok_or_else(failed)?;
    let reply = exchange.reply.take().ok_or_else(failed)?;
    exchange.chunks = chunks;
    if let Some(span) = exchange.span.take() {
      end_span(span, Some(status), length, None);
    }
    // A client that left has dropped the receiver.
    let _ = reply.send(head);
    if exchange.over {
      exchanges.remove(&rid);
    }
    Ok::<_, OpError>(())
  })?;
  Ok(v8::Boolean::new(scope, pumped).into())
}

/// Resolves `promise` when `work` ends on the server thread, rejecting it
/// with `GONE` when `work` yields `false`.
fn on_server<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  runtime: &tokio::runtime::Handle,
  work: impl Future<Output = bool> + Send + 'static,
  then: impl FnOnce(&mut v8::PinScope) + 'static,
) -> v8::Local<'s, v8::Value> {
  let resolver = yuzuko_core::op::resolver(scope);
  let promise = resolver.get_promise(scope).into();
  let resolver = v8::Global::new(scope, resolver);
  let ok = Arc::new(AtomicBool::new(false));
  let result = Arc::clone(&ok);
  let listen = yuzuko_core::listen(move |scope| {
    then(scope);
    let resolver = v8::Local::new(scope, &resolver);
    if result.load(Ordering::Acquire) {
      let value = v8::undefined(scope).into();
      let _ = resolver.resolve(scope, value);
    } else if let Some(message) = v8::String::new(scope, GONE) {
      let error = v8::Exception::error(scope, message);
      let _ = resolver.reject(scope, error);
    }
  });
  runtime.spawn(async move {
    ok.store(work.await, Ordering::Release);
    listen.notify();
  });
  promise
}

fn write(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let result = write_chunk(scope, &args);
  answer(scope, result, &mut ret);
}

fn write_chunk<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &Args,
) -> Result<v8::Local<'s, v8::Value>, OpError> {
  let rid = id_of(scope, args);
  let view = v8::Local::<v8::Uint8Array>::try_from(args.get(1))
    .map_err(|_| OpError::type_(CHUNK))?;
  let mut bytes = vec![0; view.byte_length()];
  view.copy_contents(&mut bytes);
  let (chunks, runtime) = EXCHANGES
    .with(|exchanges| {
      let exchanges = exchanges.borrow();
      let exchange = exchanges.get(&rid)?;
      Some((exchange.chunks.clone()?, exchange.runtime.clone()))
    })
    .ok_or_else(|| OpError::type_(GONE))?;
  let work = async move {
    bytes.is_empty() || chunks.send(Ok(Bytes::from(bytes))).await.is_ok()
  };
  Ok(on_server(scope, &runtime, work, |_| {}))
}

/// Ends a streamed body, or cuts it short.
fn finish(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let rid = id_of(scope, &args);
  let abort = args.get(1).is_true();
  let taken = EXCHANGES.with(|exchanges| {
    let mut exchanges = exchanges.borrow_mut();
    let exchange = exchanges.get_mut(&rid)?;
    Some((exchange.chunks.take()?, exchange.runtime.clone()))
  });
  if let Some((chunks, runtime)) = taken
    && abort
  {
    runtime.spawn(async move {
      let _ = chunks.send(Err(io::Error::other("aborted"))).await;
    });
  }
}

/// Resolves when the connection is done with the exchange: `true` when the
/// whole response was sent, and `false` when the client left first.
fn watch(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let rid = id_of(scope, &args);
  let waiting = EXCHANGES.with(|exchanges| {
    let mut exchanges = exchanges.borrow_mut();
    let exchange = exchanges.get_mut(&rid)?;
    Some((exchange.ended.take()?, exchange.runtime.clone()))
  });
  let Some((ended, runtime)) = waiting else {
    return;
  };
  let resolver = yuzuko_core::op::resolver(scope);
  ret.set(resolver.get_promise(scope).into());
  let resolver = v8::Global::new(scope, resolver);
  let complete = Arc::new(AtomicBool::new(false));
  let result = Arc::clone(&complete);
  let listen = yuzuko_core::listen(move |scope| {
    finished(scope, rid);
    let resolver = v8::Local::new(scope, &resolver);
    let value = v8::Boolean::new(scope, result.load(Ordering::Acquire));
    let _ = resolver.resolve(scope, value.into());
  });
  runtime.spawn(async move {
    complete.store(ended.await.unwrap_or(false), Ordering::Release);
    listen.notify();
  });
}

fn finished(scope: &mut v8::PinScope, rid: u32) {
  let stream = EXCHANGES.with(|exchanges| {
    let mut exchanges = exchanges.borrow_mut();
    let exchange = exchanges.get_mut(&rid)?;
    let stream = exchange.stream.take();
    if exchange.reply.is_some() {
      // The handler is still to answer.
      exchange.over = true;
    } else {
      exchanges.remove(&rid);
    }
    stream
  });
  // A request body the handler never read would hold the connection.
  if let Some(stream) = stream {
    crate::http::fetch::cancel_unread(scope, &stream);
  }
}

fn shutdown(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  if let Some(server) = server_of(id_of(scope, &args)) {
    let _ = server.shared.stop.send(true);
  }
}

fn set_referenced(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  let id = id_of(scope, &args);
  let referenced = args.get(1).is_true();
  if let Some(server) = server_of(id) {
    server.referenced.set(referenced);
    if let Some(listen) = server.waiting.get() {
      yuzuko_core::set_listen_referenced(listen, referenced);
    }
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  let global = scope.get_current_context().global(scope);
  let key = v8::String::new(scope, "Response").expect("Response key");
  let response = global.get(scope, key.into()).expect("Response");
  let arguments: [v8::Local<v8::Value>; 11] = [
    yuzuko.into(),
    yuzuko_core::op::function(scope, start).into(),
    yuzuko_core::op::function(scope, next).into(),
    yuzuko_core::op::function(scope, enter).into(),
    yuzuko_core::op::function(scope, respond).into(),
    yuzuko_core::op::function(scope, write).into(),
    yuzuko_core::op::function(scope, finish).into(),
    yuzuko_core::op::function(scope, watch).into(),
    yuzuko_core::op::function(scope, shutdown).into(),
    yuzuko_core::op::function(scope, set_referenced).into(),
    response,
  ];
  let source = v8::String::new(scope, SCRIPT).expect("serve script");
  let install = v8::Script::compile(scope, source, None)
    .and_then(|script| script.run(scope))
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
    .expect("serve script");
  let receiver = v8::undefined(scope);
  install
    .call(scope, receiver.into(), &arguments)
    .expect("serve script");
}

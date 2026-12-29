//! One HTTP/3 connection for a server name, address, certificate trust, and
//! ECH configuration.
//!
//! `fetch` and WebTransport take a connection from this pool. A closed
//! connection is replaced. A failed QUIC connect or HTTP/3 handshake tries
//! the next permitted address. An earlier address that stays silent for 3
//! seconds is that failure. The last address is not on that timer. Different
//! targets dial at the same time. The endpoint stays on this runtime.

use std::collections::HashMap;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use bytes::Buf;
#[cfg(feature = "socket")]
use rustls::client::danger::{
  HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
use rustls::pki_types::ServerName;
#[cfg(feature = "socket")]
use rustls::pki_types::{CertificateDer, UnixTime};
#[cfg(feature = "socket")]
use rustls::{DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};

use super::resolve::{self, ResolveFailure};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub(super) enum Fail {
  Abort,
  Type(String),
  Network(
    #[cfg_attr(
      not(feature = "socket"),
      expect(dead_code, reason = "only WebTransport reports the message")
    )]
    String,
  ),
  Denied {
    name: String,
    message: String,
  },
}

#[derive(Clone)]
pub(super) enum Trust {
  Webpki,
  Anchors(Arc<rustls::RootCertStore>),
  #[cfg(feature = "socket")]
  Hashes(Vec<[u8; 32]>),
}

impl PartialEq for Trust {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (Self::Webpki, Self::Webpki) => true,
      (Self::Anchors(left), Self::Anchors(right)) => {
        spki_hashes(left) == spki_hashes(right)
      }
      #[cfg(feature = "socket")]
      (Self::Hashes(left), Self::Hashes(right)) => left == right,
      _ => false,
    }
  }
}

impl Eq for Trust {}

impl Hash for Trust {
  fn hash<H: Hasher>(&self, state: &mut H) {
    match self {
      Self::Webpki => 0u8.hash(state),
      Self::Anchors(store) => {
        1u8.hash(state);
        spki_hashes(store).hash(state);
      }
      #[cfg(feature = "socket")]
      Self::Hashes(hashes) => {
        2u8.hash(state);
        hashes.hash(state);
      }
    }
  }
}

#[derive(Clone, Copy)]
pub(super) enum Congestion {
  Default,
  #[cfg(feature = "socket")]
  Throughput,
  #[cfg(feature = "socket")]
  LowLatency,
}

pub(super) struct Dial {
  pub sni: String,
  pub host: String,
  pub port: u16,
  pub hints: Vec<SocketAddr>,
  pub ech: Vec<u8>,
  pub trust: Trust,
  pub congestion: Congestion,
  pub cancel: Arc<AtomicBool>,
}

#[derive(Clone)]
pub(super) struct Checkout {
  pub id: u64,
  pub send: H3Send,
  #[cfg(feature = "socket")]
  pub connection: quinn::Connection,
}

/// An earlier permitted address must fail while the request still has header
/// time left, so a later address can be dialed inside the 10 second budget.
const EARLIER_ADDRESS: Duration = Duration::from_secs(3);

pub(super) type H3Send = h3::client::SendRequest<InjectingOpen, bytes::Bytes>;

pub(super) fn handle() -> Result<tokio::runtime::Handle, String> {
  static HANDLE: std::sync::OnceLock<Result<tokio::runtime::Handle, String>> =
    std::sync::OnceLock::new();
  HANDLE
    .get_or_init(|| {
      let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?;
      let handle = runtime.handle().clone();
      std::thread::Builder::new()
        .name("yuzuko-h3".to_string())
        .spawn(move || {
          runtime.block_on(std::future::pending::<()>());
        })
        .map_err(|error| error.to_string())?;
      Ok(handle)
    })
    .clone()
}

pub(super) fn anchors(store: &rustls::RootCertStore) -> Trust {
  Trust::Anchors(Arc::new(store.clone()))
}

/// A live connection whose server name, one candidate address, trust, and
/// ECH bytes match. Otherwise dials, trying each permitted address.
///
/// One in-flight dial serves every caller for that target. A different
/// target dials at the same time. Dropping the leader, including when its
/// caller aborts, lets a waiter dial.
pub(super) async fn checkout(dial: Dial) -> Result<Checkout, Fail> {
  let cancel = Arc::clone(&dial.cancel);
  tokio::select! {
    biased;
    _ = cancelled(&cancel) => Err(Fail::Abort),
    result = checkout_shared(dial) => result,
  }
}

async fn checkout_shared(dial: Dial) -> Result<Checkout, Fail> {
  if ServerName::try_from(dial.sni.as_str()).is_err() {
    return Err(Fail::Network(
      "The HTTP/3 server name is invalid".to_string(),
    ));
  }
  if yuzuko_core::check_net(&dial.host, dial.port).is_err() {
    return Err(Fail::Network(
      "The HTTP/3 alternative is not allowed".to_string(),
    ));
  }
  let addrs = resolve::permitted(&dial.host, dial.port, &dial.hints)
    .await
    .map_err(map_resolve)?;
  if addrs.is_empty() {
    return Err(Fail::Network("HTTP/3 address lookup failed".to_string()));
  }
  if let Some(found) = find(&dial, &addrs).await {
    return Ok(found);
  }
  let key = FlightKey {
    sni: dial.sni.clone(),
    trust: dial.trust.clone(),
    ech: dial.ech.clone(),
    addrs: addrs.clone(),
  };
  loop {
    let join = {
      let mut flights = lock_flights();
      if let Some(flight) = flights.get_mut(&key) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        flight.waiters.push(tx);
        Join::Wait(rx)
      } else {
        flights.insert(
          key.clone(),
          Flight {
            waiters: Vec::new(),
          },
        );
        Join::Lead
      }
    };
    match join {
      Join::Wait(rx) => match rx.await {
        Ok(Joined::Ready(result)) => return result,
        Ok(Joined::Retry) | Err(_) => continue,
      },
      Join::Lead => {
        let guard = LeaderGuard { key: Some(key) };
        let outcome = dial_sequence(&dial, &addrs).await;
        return guard.finish(outcome);
      }
    }
  }
}

async fn dial_sequence(
  dial: &Dial,
  addrs: &[SocketAddr],
) -> Result<Checkout, Fail> {
  let mut last = None;
  let last_index = addrs.len().saturating_sub(1);
  for (index, addr) in addrs.iter().copied().enumerate() {
    let limit = (index != last_index).then_some(EARLIER_ADDRESS);
    match dial_one(dial, addr, limit).await {
      Ok(entry) => {
        let checked = Checkout {
          id: entry.id,
          send: entry.send.clone(),
          #[cfg(feature = "socket")]
          connection: entry.connection.clone(),
        };
        entries().lock().await.push(entry);
        return Ok(checked);
      }
      Err(Fail::Abort) => return Err(Fail::Abort),
      Err(Fail::Denied { name, message }) => {
        return Err(Fail::Denied { name, message });
      }
      Err(Fail::Type(message)) => return Err(Fail::Type(message)),
      Err(error) => last = Some(error),
    }
  }
  Err(last.unwrap_or_else(|| {
    Fail::Network("HTTP/3 address lookup failed".to_string())
  }))
}

/// Closes the pooled connection. A later request dials again.
pub(super) async fn retire(id: u64) {
  let pool = entries().lock().await;
  if let Some(entry) = pool.iter().find(|entry| entry.id == id) {
    entry.alive.store(false, Ordering::Release);
    entry
      .connection
      .close(quinn::VarInt::from_u32(0), b"retired");
  }
}

fn map_resolve(error: ResolveFailure) -> Fail {
  match error {
    ResolveFailure::Type(message) => Fail::Type(message),
    ResolveFailure::Network(message) => Fail::Network(message),
    ResolveFailure::Denied { name, message } => Fail::Denied { name, message },
  }
}

async fn find(dial: &Dial, addrs: &[SocketAddr]) -> Option<Checkout> {
  let mut pool = entries().lock().await;
  pool.retain(|entry| entry.alive.load(Ordering::Acquire));
  let entry = pool.iter().find(|entry| {
    entry.sni == dial.sni
      && entry.trust == dial.trust
      && entry.ech == dial.ech
      && addrs.contains(&entry.addr)
  })?;
  Some(Checkout {
    id: entry.id,
    send: entry.send.clone(),
    #[cfg(feature = "socket")]
    connection: entry.connection.clone(),
  })
}

async fn dial_one(
  dial: &Dial,
  addr: SocketAddr,
  limit: Option<Duration>,
) -> Result<Entry, Fail> {
  super::install_tls();
  let bind = if addr.is_ipv4() {
    SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0))
  } else {
    SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0))
  };
  let mut endpoint = quinn::Endpoint::client(bind)
    .map_err(|error| Fail::Network(error.to_string()))?;
  endpoint.set_default_client_config(client_config(dial)?);
  let connecting = endpoint
    .connect(addr, &dial.sni)
    .map_err(|error| Fail::Network(error.to_string()))?;
  let attempt = async move {
    let connection = connecting
      .await
      .map_err(|error| Fail::Network(error.to_string()))?;
    let built = h3::client::builder()
      .enable_datagram(true)
      .enable_extended_connect(true)
      .build(Injecting::new(connection.clone()))
      .await
      .map_err(|error| Fail::Network(error.to_string()))?;
    Ok::<_, Fail>((connection, built))
  };
  tokio::pin!(attempt);
  let (connection, built) = tokio::select! {
    biased;
    _ = address_timer(limit) => {
      return Err(Fail::Network(
        "The HTTP/3 address did not connect".to_string(),
      ));
    }
    result = &mut attempt => result?,
  };
  let (mut driver, send) = built;
  let alive = Arc::new(AtomicBool::new(true));
  let flag = Arc::clone(&alive);
  tokio::spawn(async move {
    let _ = std::future::poll_fn(|cx| driver.poll_close(cx)).await;
    flag.store(false, Ordering::Release);
  });
  Ok(Entry {
    id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
    sni: dial.sni.clone(),
    addr,
    trust: dial.trust.clone(),
    ech: dial.ech.clone(),
    alive,
    send,
    connection,
    _endpoint: endpoint,
  })
}

fn client_config(dial: &Dial) -> Result<quinn::ClientConfig, Fail> {
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let versions = rustls::ClientConfig::builder_with_provider(provider.clone());
  let versions = if dial.ech.is_empty() {
    versions
      .with_protocol_versions(&[&rustls::version::TLS13])
      .map_err(|error| Fail::Network(error.to_string()))?
  } else {
    let list = rustls::pki_types::EchConfigListBytes::from(dial.ech.as_slice());
    let config = rustls::client::EchConfig::new(
      list,
      rustls::crypto::aws_lc_rs::hpke::ALL_SUPPORTED_SUITES,
    )
    .map_err(|error| Fail::Network(error.to_string()))?;
    versions
      .with_ech(rustls::client::EchMode::from(config))
      .map_err(|error| Fail::Network(error.to_string()))?
  };
  let mut crypto = match &dial.trust {
    #[cfg(feature = "socket")]
    Trust::Hashes(hashes) => {
      let verifier = Arc::new(HashVerifier {
        algorithms: provider.signature_verification_algorithms,
        hashes: hashes.clone(),
      });
      versions
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth()
    }
    Trust::Anchors(store) => versions
      .with_root_certificates(store.as_ref().clone())
      .with_no_client_auth(),
    Trust::Webpki => versions
      .with_root_certificates(rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
      })
      .with_no_client_auth(),
  };
  crypto.alpn_protocols = vec![b"h3".to_vec()];
  let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(crypto)
    .map_err(|error| Fail::Network(error.to_string()))?;
  let mut config = quinn::ClientConfig::new(Arc::new(crypto));
  let mut transport = quinn::TransportConfig::default();
  // A later WebTransport session on this connection sends datagrams.
  transport.datagram_receive_buffer_size(Some(1024 * 1024));
  transport.datagram_send_buffer_size(1024 * 1024);
  match dial.congestion {
    #[cfg(feature = "socket")]
    Congestion::LowLatency => {
      transport.congestion_controller_factory(Arc::new(
        quinn::congestion::BbrConfig::default(),
      ));
    }
    #[cfg(feature = "socket")]
    Congestion::Throughput => {
      transport.congestion_controller_factory(Arc::new(
        quinn::congestion::CubicConfig::default(),
      ));
    }
    Congestion::Default => {}
  }
  config.transport_config(Arc::new(transport));
  Ok(config)
}

fn spki_hashes(store: &rustls::RootCertStore) -> Vec<[u8; 32]> {
  store
    .roots
    .iter()
    .map(|anchor| {
      let digest = Sha256::digest(anchor.subject_public_key_info.as_ref());
      let mut hash = [0u8; 32];
      hash.copy_from_slice(&digest);
      hash
    })
    .collect()
}

async fn cancelled(flag: &AtomicBool) {
  loop {
    if flag.load(Ordering::Relaxed) {
      return;
    }
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
  }
}

struct Entry {
  id: u64,
  sni: String,
  addr: SocketAddr,
  trust: Trust,
  ech: Vec<u8>,
  alive: Arc<AtomicBool>,
  send: H3Send,
  connection: quinn::Connection,
  /// Dropping the endpoint closes every connection it accepted.
  _endpoint: quinn::Endpoint,
}

fn entries() -> &'static tokio::sync::Mutex<Vec<Entry>> {
  static ENTRIES: std::sync::OnceLock<tokio::sync::Mutex<Vec<Entry>>> =
    std::sync::OnceLock::new();
  ENTRIES.get_or_init(|| tokio::sync::Mutex::new(Vec::new()))
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct FlightKey {
  sni: String,
  trust: Trust,
  ech: Vec<u8>,
  addrs: Vec<SocketAddr>,
}

struct Flight {
  waiters: Vec<tokio::sync::oneshot::Sender<Joined>>,
}

enum Joined {
  Ready(Result<Checkout, Fail>),
  Retry,
}

enum Join {
  Lead,
  Wait(tokio::sync::oneshot::Receiver<Joined>),
}

struct LeaderGuard {
  key: Option<FlightKey>,
}

impl LeaderGuard {
  fn finish(
    mut self,
    outcome: Result<Checkout, Fail>,
  ) -> Result<Checkout, Fail> {
    let Some(key) = self.key.take() else {
      return outcome;
    };
    publish(&key, Joined::Ready(outcome.clone()));
    outcome
  }
}

impl Drop for LeaderGuard {
  fn drop(&mut self) {
    let Some(key) = self.key.take() else {
      return;
    };
    // The leader's caller aborted. A waiter dials instead of failing.
    publish(&key, Joined::Retry);
  }
}

fn publish(key: &FlightKey, joined: Joined) {
  let mut flights = lock_flights();
  let Some(flight) = flights.remove(key) else {
    return;
  };
  drop(flights);
  for waiter in flight.waiters {
    let _ = waiter.send(match &joined {
      Joined::Ready(result) => Joined::Ready(result.clone()),
      Joined::Retry => Joined::Retry,
    });
  }
}

fn lock_flights() -> std::sync::MutexGuard<'static, HashMap<FlightKey, Flight>>
{
  flights().lock().unwrap_or_else(|error| error.into_inner())
}

fn flights() -> &'static std::sync::Mutex<HashMap<FlightKey, Flight>> {
  static FLIGHTS: std::sync::OnceLock<
    std::sync::Mutex<HashMap<FlightKey, Flight>>,
  > = std::sync::OnceLock::new();
  FLIGHTS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

async fn address_timer(limit: Option<Duration>) {
  match limit {
    Some(limit) => tokio::time::sleep(limit).await,
    None => std::future::pending::<()>().await,
  }
}

/// QUIC connection that rewrites the HTTP/3 SETTINGS frame so WebTransport
/// is offered. `h3`'s client builder cannot set that value above zero.
struct Injecting {
  conn: quinn::Connection,
  opener: h3_quinn::OpenStreams,
  inject: Arc<AtomicBool>,
  opening_uni: Option<UniOpen>,
  incoming_uni: Option<UniAccept>,
}

type UniOpen = Pin<
  Box<
    dyn Future<Output = Result<quinn::SendStream, quinn::ConnectionError>>
      + Send,
  >,
>;
type UniAccept = Pin<
  Box<
    dyn Future<Output = Result<quinn::RecvStream, quinn::ConnectionError>>
      + Send,
  >,
>;

impl Injecting {
  fn new(conn: quinn::Connection) -> Self {
    let opened = h3_quinn::Connection::new(conn.clone());
    let opener =
      <h3_quinn::Connection as h3::quic::Connection<bytes::Bytes>>::opener(
        &opened,
      );
    Self {
      conn,
      opener,
      inject: Arc::new(AtomicBool::new(true)),
      opening_uni: None,
      incoming_uni: None,
    }
  }
}

pub(super) struct InjectingOpen {
  opener: h3_quinn::OpenStreams,
  conn: quinn::Connection,
  inject: Arc<AtomicBool>,
  opening_uni: Option<UniOpen>,
}

impl Clone for InjectingOpen {
  fn clone(&self) -> Self {
    Self {
      opener: self.opener.clone(),
      conn: self.conn.clone(),
      inject: Arc::clone(&self.inject),
      opening_uni: None,
    }
  }
}

impl<B> h3::quic::OpenStreams<B> for Injecting
where
  B: Buf,
{
  type BidiStream = h3_quinn::BidiStream<B>;
  type SendStream = RawSend;

  fn poll_open_bidi(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<Self::BidiStream, h3::quic::StreamErrorIncoming>> {
    h3::quic::OpenStreams::poll_open_bidi(&mut self.opener, cx)
  }

  fn poll_open_send(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<Self::SendStream, h3::quic::StreamErrorIncoming>> {
    poll_open_uni(&self.conn, &self.inject, &mut self.opening_uni, cx)
  }

  fn close(&mut self, code: h3::error::Code, reason: &[u8]) {
    close_conn(&self.conn, code, reason);
  }
}

impl<B> h3::quic::Connection<B> for Injecting
where
  B: Buf,
{
  type RecvStream = RawRecv;
  type OpenStreams = InjectingOpen;

  fn poll_accept_recv(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<Self::RecvStream, h3::quic::ConnectionErrorIncoming>> {
    if self.incoming_uni.is_none() {
      let conn = self.conn.clone();
      self.incoming_uni =
        Some(Box::pin(async move { conn.accept_uni().await }));
    }
    let result = ready!(self.incoming_uni.as_mut().unwrap().as_mut().poll(cx));
    self.incoming_uni = None;
    Poll::Ready(match result {
      Ok(stream) => Ok(RawRecv::new(stream)),
      Err(error) => Err(map_connection(error)),
    })
  }

  fn poll_accept_bidi(
    &mut self,
    _cx: &mut Context<'_>,
  ) -> Poll<Result<Self::BidiStream, h3::quic::ConnectionErrorIncoming>> {
    // A server bidirectional stream belongs to WebTransport. Reporting it
    // here makes `h3` close the connection.
    Poll::Pending
  }

  fn opener(&self) -> Self::OpenStreams {
    InjectingOpen {
      opener: self.opener.clone(),
      conn: self.conn.clone(),
      inject: Arc::clone(&self.inject),
      opening_uni: None,
    }
  }
}

impl<B> h3::quic::OpenStreams<B> for InjectingOpen
where
  B: Buf,
{
  type BidiStream = h3_quinn::BidiStream<B>;
  type SendStream = RawSend;

  fn poll_open_bidi(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<Self::BidiStream, h3::quic::StreamErrorIncoming>> {
    h3::quic::OpenStreams::poll_open_bidi(&mut self.opener, cx)
  }

  fn poll_open_send(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<Self::SendStream, h3::quic::StreamErrorIncoming>> {
    poll_open_uni(&self.conn, &self.inject, &mut self.opening_uni, cx)
  }

  fn close(&mut self, code: h3::error::Code, reason: &[u8]) {
    close_conn(&self.conn, code, reason);
  }
}

fn poll_open_uni(
  conn: &quinn::Connection,
  inject: &Arc<AtomicBool>,
  opening: &mut Option<UniOpen>,
  cx: &mut Context<'_>,
) -> Poll<Result<RawSend, h3::quic::StreamErrorIncoming>> {
  if opening.is_none() {
    let conn = conn.clone();
    *opening = Some(Box::pin(async move { conn.open_uni().await }));
  }
  let result = ready!(opening.as_mut().unwrap().as_mut().poll(cx));
  *opening = None;
  Poll::Ready(match result {
    Ok(stream) => Ok(RawSend::new(stream, Arc::clone(inject))),
    Err(error) => Err(h3::quic::StreamErrorIncoming::ConnectionErrorIncoming {
      connection_error: map_connection(error),
    }),
  })
}

fn close_conn(conn: &quinn::Connection, code: h3::error::Code, reason: &[u8]) {
  conn.close(
    quinn::VarInt::from_u64(code.value()).unwrap_or(quinn::VarInt::MAX),
    reason,
  );
}

pub(super) struct RawSend {
  stream: quinn::SendStream,
  pending: Option<bytes::Bytes>,
  inject: Arc<AtomicBool>,
}

impl RawSend {
  fn new(stream: quinn::SendStream, inject: Arc<AtomicBool>) -> Self {
    Self {
      stream,
      pending: None,
      inject,
    }
  }
}

impl<B> h3::quic::SendStream<B> for RawSend
where
  B: Buf,
{
  fn poll_ready(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<(), h3::quic::StreamErrorIncoming>> {
    if let Some(pending) = self.pending.as_mut() {
      while !pending.is_empty() {
        let stream = Pin::new(&mut self.stream);
        let written =
          ready!(tokio::io::AsyncWrite::poll_write(stream, cx, pending))
            .map_err(map_write)?;
        if written == 0 {
          return Poll::Ready(Err(h3::quic::StreamErrorIncoming::Unknown(
            "The HTTP/3 stream accepted no bytes".into(),
          )));
        }
        let _ = pending.split_to(written);
      }
    }
    self.pending = None;
    Poll::Ready(Ok(()))
  }

  fn send_data<D: Into<h3::quic::WriteBuf<B>>>(
    &mut self,
    data: D,
  ) -> Result<(), h3::quic::StreamErrorIncoming> {
    if self.pending.is_some() {
      return Err(h3::quic::StreamErrorIncoming::ConnectionErrorIncoming {
        connection_error: h3::quic::ConnectionErrorIncoming::InternalError(
          "HTTP/3 write while the previous write is pending".to_string(),
        ),
      });
    }
    let bytes = collect_buf(data.into());
    let bytes = rewrite_if_settings(&self.inject, bytes);
    self.pending = Some(bytes::Bytes::from(bytes));
    Ok(())
  }

  fn poll_finish(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<(), h3::quic::StreamErrorIncoming>> {
    ready!(<Self as h3::quic::SendStream<B>>::poll_ready(self, cx))?;
    Poll::Ready(
      self
        .stream
        .finish()
        .map_err(|error| h3::quic::StreamErrorIncoming::Unknown(error.into())),
    )
  }

  fn reset(&mut self, reset_code: u64) {
    let _ = self
      .stream
      .reset(quinn::VarInt::from_u64(reset_code).unwrap_or(quinn::VarInt::MAX));
  }

  fn send_id(&self) -> h3::quic::StreamId {
    let num: u64 = self.stream.id().into();
    num.try_into().expect("invalid stream id")
  }
}

type PendingRead = Pin<
  Box<
    dyn Future<
        Output = (
          quinn::RecvStream,
          Result<Option<quinn::Chunk>, quinn::ReadError>,
        ),
      > + Send,
  >,
>;

struct RawRecv {
  stream: Option<quinn::RecvStream>,
  read: Option<PendingRead>,
  id: h3::quic::StreamId,
  pending_stop: Option<quinn::VarInt>,
}

impl RawRecv {
  fn new(stream: quinn::RecvStream) -> Self {
    let num: u64 = stream.id().into();
    Self {
      stream: Some(stream),
      read: None,
      id: num.try_into().expect("invalid stream id"),
      pending_stop: None,
    }
  }
}

impl h3::quic::RecvStream for RawRecv {
  type Buf = bytes::Bytes;

  fn poll_data(
    &mut self,
    cx: &mut Context<'_>,
  ) -> Poll<Result<Option<Self::Buf>, h3::quic::StreamErrorIncoming>> {
    if let Some(mut stream) = self.stream.take() {
      self.read = Some(Box::pin(async move {
        let chunk = stream.read_chunk(usize::MAX, true).await;
        (stream, chunk)
      }));
    }
    let (mut stream, chunk) =
      ready!(self.read.as_mut().unwrap().as_mut().poll(cx));
    self.read = None;
    if let Some(code) = self.pending_stop.take() {
      let _ = stream.stop(code);
    }
    self.stream = Some(stream);
    Poll::Ready(
      chunk
        .map_err(map_read)?
        .map(|chunk| Ok(chunk.bytes))
        .transpose(),
    )
  }

  fn stop_sending(&mut self, error_code: u64) {
    let code =
      quinn::VarInt::from_u64(error_code).unwrap_or(quinn::VarInt::MAX);
    if let Some(stream) = self.stream.as_mut() {
      let _ = stream.stop(code);
    } else {
      self.pending_stop = Some(code);
    }
  }

  fn recv_id(&self) -> h3::quic::StreamId {
    self.id
  }
}

impl h3::quic::Is0rtt for RawRecv {
  fn is_0rtt(&self) -> bool {
    false
  }
}

fn collect_buf(mut buf: impl Buf) -> Vec<u8> {
  let mut out = Vec::with_capacity(buf.remaining());
  while buf.has_remaining() {
    let chunk = buf.chunk();
    out.extend_from_slice(chunk);
    let read = chunk.len();
    buf.advance(read);
  }
  out
}

fn rewrite_if_settings(inject: &AtomicBool, bytes: Vec<u8>) -> Vec<u8> {
  if !inject.load(Ordering::Acquire) || !bytes.starts_with(&[0x00, 0x04]) {
    return bytes;
  }
  let Some(rewritten) = rewrite_settings(&bytes) else {
    return bytes;
  };
  inject.store(false, Ordering::Release);
  rewritten
}

/// Settings the HTTP/3 client must offer for a shared WebTransport session.
const WEBTRANSPORT_SETTINGS: [u64; 6] =
  [0x8, 0x33, 0xff_d277, 0x2b60_3742, 0x2b60_3743, 0xc671_706a];

fn rewrite_settings(input: &[u8]) -> Option<Vec<u8>> {
  let (stream_type, stream_len) = varint(input)?;
  if stream_type != 0 {
    return None;
  }
  let (frame_type, frame_len) = varint(&input[stream_len..])?;
  if frame_type != 0x04 {
    return None;
  }
  let (payload_len, length_len) = varint(&input[stream_len + frame_len..])?;
  let start = stream_len + frame_len + length_len;
  let payload_len = usize::try_from(payload_len).ok()?;
  if input.len() < start + payload_len {
    return None;
  }
  let payload = &input[start..start + payload_len];
  let rest = &input[start + payload_len..];
  let mut pairs = Vec::new();
  let mut index = 0;
  while index < payload.len() {
    let (id, id_len) = varint(&payload[index..])?;
    let (value, value_len) = varint(&payload[index + id_len..])?;
    pairs.push((id, value));
    index += id_len + value_len;
  }
  if index != payload.len() {
    return None;
  }
  for (id, value) in &mut pairs {
    if WEBTRANSPORT_SETTINGS.contains(id) && *value == 0 {
      *value = 1;
    }
  }
  for id in WEBTRANSPORT_SETTINGS {
    if !pairs.iter().any(|(have, _)| *have == id) {
      pairs.push((id, 1));
    }
  }
  let mut payload_out = Vec::new();
  for (id, value) in pairs {
    put_varint(&mut payload_out, id);
    put_varint(&mut payload_out, value);
  }
  let mut out = Vec::new();
  put_varint(&mut out, 0);
  put_varint(&mut out, 0x04);
  put_varint(&mut out, u64::try_from(payload_out.len()).ok()?);
  out.extend_from_slice(&payload_out);
  out.extend_from_slice(rest);
  Some(out)
}

fn varint(input: &[u8]) -> Option<(u64, usize)> {
  let first = *input.first()?;
  let len = 1usize << (first >> 6);
  if input.len() < len {
    return None;
  }
  let mut raw = [0u8; 8];
  raw[8 - len..].copy_from_slice(&input[..len]);
  let mut value = u64::from_be_bytes(raw);
  let bits = len * 8 - 2;
  value &= (1u64 << bits) - 1;
  Some((value, len))
}

fn put_varint(out: &mut Vec<u8>, value: u64) {
  if value < 64 {
    out.push(value as u8);
  } else if value < 16384 {
    let encoded = 0x4000 | u16::try_from(value).unwrap_or(u16::MAX);
    out.extend_from_slice(&encoded.to_be_bytes());
  } else if value < 1 << 30 {
    let encoded = 0x8000_0000 | u32::try_from(value).unwrap_or(u32::MAX);
    out.extend_from_slice(&encoded.to_be_bytes());
  } else {
    let encoded = 0xC000_0000_0000_0000 | value;
    out.extend_from_slice(&encoded.to_be_bytes());
  }
}

fn map_connection(
  error: quinn::ConnectionError,
) -> h3::quic::ConnectionErrorIncoming {
  use h3::quic::ConnectionErrorIncoming;
  match error {
    quinn::ConnectionError::ApplicationClosed(close) => {
      ConnectionErrorIncoming::ApplicationClose {
        error_code: close.error_code.into(),
      }
    }
    quinn::ConnectionError::ConnectionClosed(close) => {
      ConnectionErrorIncoming::ConnectionClosed {
        error_code: close.error_code.into(),
      }
    }
    quinn::ConnectionError::TimedOut => ConnectionErrorIncoming::Timeout,
    error => ConnectionErrorIncoming::Undefined(Arc::new(error)),
  }
}

fn map_write(error: std::io::Error) -> h3::quic::StreamErrorIncoming {
  h3::quic::StreamErrorIncoming::Unknown(error.into())
}

fn map_read(error: quinn::ReadError) -> h3::quic::StreamErrorIncoming {
  match error {
    quinn::ReadError::Reset(code) => {
      h3::quic::StreamErrorIncoming::StreamTerminated {
        error_code: code.into_inner(),
      }
    }
    quinn::ReadError::ConnectionLost(error) => {
      h3::quic::StreamErrorIncoming::ConnectionErrorIncoming {
        connection_error: map_connection(error),
      }
    }
    error => h3::quic::StreamErrorIncoming::Unknown(Box::new(error)),
  }
}

#[cfg(feature = "socket")]
struct HashVerifier {
  algorithms: rustls::crypto::WebPkiSupportedAlgorithms,
  hashes: Vec<[u8; 32]>,
}

#[cfg(feature = "socket")]
impl std::fmt::Debug for HashVerifier {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter
      .debug_struct("HashVerifier")
      .field("hashes", &self.hashes.len())
      .finish()
  }
}

#[cfg(feature = "socket")]
impl ServerCertVerifier for HashVerifier {
  fn verify_server_cert(
    &self,
    end_entity: &CertificateDer<'_>,
    _intermediates: &[CertificateDer<'_>],
    _server_name: &ServerName<'_>,
    _ocsp_response: &[u8],
    _now: UnixTime,
  ) -> Result<ServerCertVerified, rustls::Error> {
    let digest = Sha256::digest(end_entity.as_ref());
    if self
      .hashes
      .iter()
      .any(|hash| hash.as_slice() == digest.as_slice())
    {
      return Ok(ServerCertVerified::assertion());
    }
    Err(rustls::Error::General(
      "The certificate hash does not match".into(),
    ))
  }

  fn verify_tls12_signature(
    &self,
    message: &[u8],
    cert: &CertificateDer<'_>,
    dss: &DigitallySignedStruct,
  ) -> Result<HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
  }

  fn verify_tls13_signature(
    &self,
    message: &[u8],
    cert: &CertificateDer<'_>,
    dss: &DigitallySignedStruct,
  ) -> Result<HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
  }

  fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
    self.algorithms.supported_schemes()
  }
}

#[cfg(test)]
mod tests {
  use super::{WEBTRANSPORT_SETTINGS, rewrite_settings, varint};

  #[test]
  fn settings_enable_webtransport_and_keep_grease_at_zero() {
    let mut payload = Vec::new();
    super::put_varint(&mut payload, 0x21);
    super::put_varint(&mut payload, 0);
    super::put_varint(&mut payload, 0x06);
    super::put_varint(&mut payload, 100);
    super::put_varint(&mut payload, 0x2b60_3742);
    super::put_varint(&mut payload, 0);
    let mut input = Vec::new();
    super::put_varint(&mut input, 0);
    super::put_varint(&mut input, 0x04);
    super::put_varint(&mut input, payload.len() as u64);
    input.extend_from_slice(&payload);
    let rewritten = rewrite_settings(&input).expect("settings");
    let pairs = settings_pairs(&rewritten);
    assert_eq!(pairs.iter().find(|(id, _)| *id == 0x21).unwrap().1, 0);
    assert_eq!(
      pairs.iter().find(|(id, _)| *id == 0x2b60_3742).unwrap().1,
      1
    );
    for id in WEBTRANSPORT_SETTINGS {
      assert_eq!(pairs.iter().find(|(have, _)| *have == id).unwrap().1, 1);
    }
  }

  fn settings_pairs(input: &[u8]) -> Vec<(u64, u64)> {
    let (_, stream_len) = varint(input).unwrap();
    let (_, frame_len) = varint(&input[stream_len..]).unwrap();
    let (payload_len, length_len) =
      varint(&input[stream_len + frame_len..]).unwrap();
    let start = stream_len + frame_len + length_len;
    let payload = &input[start..start + payload_len as usize];
    let mut pairs = Vec::new();
    let mut index = 0;
    while index < payload.len() {
      let (id, id_len) = varint(&payload[index..]).unwrap();
      let (value, value_len) = varint(&payload[index + id_len..]).unwrap();
      pairs.push((id, value));
      index += id_len + value_len;
    }
    pairs
  }
}

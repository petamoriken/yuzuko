//! A WebTransport session over HTTP/3.
//!
//! The I/O thread never touches V8. Notes cross to the realm that created
//! the session. With `fetch`, the session uses the shared HTTP/3 connection
//! for that server name, address, certificate trust, and ECH configuration.
//! Without `fetch`, the session dials its own connection and tries each
//! permitted address. `serverCertificateHashes` replaces the webpki roots
//! for that handshake. An empty list uses the webpki roots.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
#[cfg(not(feature = "fetch"))]
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
#[cfg(feature = "fetch")]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

#[cfg(not(feature = "fetch"))]
use rustls::client::danger::{
  HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
};
#[cfg(not(feature = "fetch"))]
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
#[cfg(not(feature = "fetch"))]
use rustls::{DigitallySignedStruct, SignatureScheme};
#[cfg(not(feature = "fetch"))]
use sha2::{Digest, Sha256};

use super::websocket::PullGate;

static NEXT_STREAM: AtomicU64 = AtomicU64::new(1);

pub fn next_stream_id() -> u64 {
  NEXT_STREAM.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
pub enum Congestion {
  Default,
  Throughput,
  LowLatency,
}

pub struct Options {
  pub congestion: Congestion,
  pub hashes: Vec<[u8; 32]>,
  /// The caller supplied at least one hash. Trust is then the hash list
  /// alone, including when every hash was skipped.
  pub hashes_only: bool,
  pub require_unreliable: bool,
  /// Test-only trust anchors. The same store as `perform_with_roots`, so a
  /// fetch and a WebTransport session can share a connection.
  #[cfg(test)]
  pub roots: Option<Arc<rustls::RootCertStore>>,
}

pub enum Command {
  SendDatagram(Vec<u8>),
  PullDatagram,
  OpenBi { id: u64 },
  OpenUni { id: u64 },
  Write { id: u64, bytes: Vec<u8> },
  Finish { id: u64 },
  Reset { id: u64, code: u32 },
  Stop { id: u64, code: u32 },
  Pull { id: u64 },
  Close { code: u32, reason: String },
  Abort,
}

#[derive(Clone, Debug)]
pub enum Note {
  Ready {
    max_datagram: usize,
  },
  Closed {
    code: u32,
    reason: String,
    clean: bool,
    message: String,
  },
  Datagram(Vec<u8>),
  DatagramSent,
  DatagramFailed(String),
  BiOpened {
    id: u64,
  },
  UniOpened {
    id: u64,
  },
  IncomingBi {
    id: u64,
  },
  IncomingUni {
    id: u64,
  },
  Data {
    id: u64,
    bytes: Vec<u8>,
  },
  End {
    id: u64,
  },
  StreamError {
    id: u64,
    code: Option<u32>,
    message: String,
  },
  Wrote {
    id: u64,
  },
  WriteFailed {
    id: u64,
    code: Option<u32>,
    message: String,
  },
  Finished {
    id: u64,
  },
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct NoteQueue {
  notes: Arc<Mutex<VecDeque<Note>>>,
  wake: Arc<Mutex<Option<Wake>>>,
  ready: Arc<Condvar>,
}

impl NoteQueue {
  fn new() -> Self {
    Self {
      notes: Arc::new(Mutex::new(VecDeque::new())),
      wake: Arc::new(Mutex::new(None)),
      ready: Arc::new(Condvar::new()),
    }
  }

  pub fn push(&self, note: Note) {
    self
      .notes
      .lock()
      .expect("webtransport notes")
      .push_back(note);
    self.ready.notify_all();
    let wake = self.wake.lock().expect("webtransport wake").clone();
    if let Some(wake) = wake {
      wake();
    }
  }

  pub fn poll(&self) -> Option<Note> {
    self.notes.lock().expect("webtransport notes").pop_front()
  }

  pub fn listen(&self, wake: Wake) {
    *self.wake.lock().expect("webtransport wake") = Some(Arc::clone(&wake));
    if !self.notes.lock().expect("webtransport notes").is_empty() {
      wake();
    }
  }
}

#[derive(Clone)]
pub struct Connection {
  pub notes: NoteQueue,
  commands: tokio::sync::mpsc::UnboundedSender<Command>,
}

thread_local! {
  static COMMANDS: std::cell::RefCell<
    Vec<tokio::sync::mpsc::UnboundedSender<Command>>,
  > = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn abort_all() {
  let commands = COMMANDS.with(|slot| std::mem::take(&mut *slot.borrow_mut()));
  for commands in commands {
    let _ = commands.send(Command::Abort);
  }
}

impl Connection {
  pub fn command(&self, command: Command) {
    let _ = self.commands.send(command);
  }
}

pub fn connect(url: url::Url, options: Options) -> Connection {
  let notes = NoteQueue::new();
  let (commands, inbox) = tokio::sync::mpsc::unbounded_channel();
  COMMANDS.with(|slot| slot.borrow_mut().push(commands.clone()));
  let queued = notes.clone();
  #[cfg(feature = "fetch")]
  {
    match super::h3_pool::handle() {
      Ok(handle) => {
        handle.spawn(async move {
          session(url, options, inbox, queued).await;
        });
      }
      Err(error) => fail(&notes, error),
    }
    Connection { notes, commands }
  }
  #[cfg(not(feature = "fetch"))]
  {
    let started = std::thread::Builder::new().spawn(move || {
      let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
      {
        Ok(runtime) => runtime,
        Err(error) => {
          fail(&queued, error.to_string());
          return;
        }
      };
      runtime.block_on(session(url, options, inbox, queued));
    });
    if let Err(error) = started {
      fail(&notes, error.to_string());
    }
    Connection { notes, commands }
  }
}

fn fail(notes: &NoteQueue, message: String) {
  notes.push(Note::Closed {
    code: 0,
    reason: String::new(),
    clean: false,
    message,
  });
}

async fn session(
  url: url::Url,
  options: Options,
  mut inbox: tokio::sync::mpsc::UnboundedReceiver<Command>,
  notes: NoteQueue,
) {
  let connecting = handshake(&url, &options);
  tokio::pin!(connecting);
  let mut early = Vec::new();
  let established = loop {
    tokio::select! {
      biased;
      result = &mut connecting => break result,
      command = inbox.recv() => {
        match command {
          None | Some(Command::Abort) | Some(Command::Close { .. }) => {
            fail(&notes, "The connection failed".to_string());
            return;
          }
          Some(command) => early.push(command),
        }
      }
    }
  };
  let lane = match established {
    Ok(lane) => lane,
    Err(message) => {
      fail(&notes, message);
      return;
    }
  };
  let max_datagram = lane.max_datagram_size();
  if options.require_unreliable && max_datagram == 0 {
    fail(&notes, "Unreliable transport is unavailable".to_string());
    return;
  }
  notes.push(Note::Ready { max_datagram });
  drive(lane, inbox, notes, early).await;
}

async fn handshake(
  url: &url::Url,
  options: &Options,
) -> Result<Arc<dyn Lane>, String> {
  #[cfg(feature = "fetch")]
  {
    return pooled_session(url, options).await;
  }
  #[cfg(not(feature = "fetch"))]
  {
    own_session(url, options).await
  }
}

#[cfg(not(feature = "fetch"))]
async fn own_session(
  url: &url::Url,
  options: &Options,
) -> Result<Arc<dyn Lane>, String> {
  super::install_tls();
  let host = url
    .host_str()
    .ok_or_else(|| "The URL has no host".to_string())?;
  let port = url.port_or_known_default().unwrap_or(443);
  let addrs = match super::resolve::checked_addrs(host, port).await {
    Ok(addrs) => addrs,
    Err(super::resolve::ResolveFailure::Denied { message, .. }) => {
      return Err(message);
    }
    Err(
      super::resolve::ResolveFailure::Network(message)
      | super::resolve::ResolveFailure::Type(message),
    ) => return Err(message),
  };
  if addrs.is_empty() {
    return Err("The address lookup failed".to_string());
  }
  let sni = host.trim_matches(|ch| ch == '[' || ch == ']');
  let mut last = None;
  for addr in addrs {
    match own_connect(url, options, addr, sni).await {
      Ok(lane) => return Ok(lane),
      Err(error) => last = Some(error),
    }
  }
  Err(last.unwrap_or_else(|| "The address lookup failed".to_string()))
}

#[cfg(not(feature = "fetch"))]
async fn own_connect(
  url: &url::Url,
  options: &Options,
  addr: SocketAddr,
  sni: &str,
) -> Result<Arc<dyn Lane>, String> {
  let bind = match addr {
    SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
    SocketAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
  };
  let endpoint =
    quinn::Endpoint::client(bind).map_err(|error| error.to_string())?;
  let config = client_config(options)?;
  let connecting = endpoint
    .connect_with(config, addr, sni)
    .map_err(|error| error.to_string())?;
  let connection = connecting.await.map_err(|error| error.to_string())?;
  let session = web_transport_quinn::Session::connect(connection, url.clone())
    .await
    .map_err(|error| error.to_string())?;
  Ok(Arc::new(OwnLane {
    _endpoint: endpoint,
    session,
  }))
}

#[cfg(not(feature = "fetch"))]
fn client_config(options: &Options) -> Result<quinn::ClientConfig, String> {
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|error| error.to_string())?;
  let mut crypto = if options.hashes_only {
    // An empty webpki store cannot be built. Signature checks use the
    // certificate key directly. The hash list is the only trust decision.
    let verifier = Arc::new(HashVerifier {
      algorithms: provider.signature_verification_algorithms,
      hashes: options.hashes.clone(),
    });
    builder
      .dangerous()
      .with_custom_certificate_verifier(verifier)
      .with_no_client_auth()
  } else {
    builder
      .with_root_certificates(rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
      })
      .with_no_client_auth()
  };
  crypto.alpn_protocols = vec![web_transport_quinn::ALPN.as_bytes().to_vec()];
  let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(crypto)
    .map_err(|error| error.to_string())?;
  let mut config = quinn::ClientConfig::new(Arc::new(crypto));
  let mut transport = quinn::TransportConfig::default();
  match options.congestion {
    Congestion::LowLatency => {
      transport.congestion_controller_factory(Arc::new(
        quinn::congestion::BbrConfig::default(),
      ));
    }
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

#[cfg(not(feature = "fetch"))]
struct HashVerifier {
  algorithms: rustls::crypto::WebPkiSupportedAlgorithms,
  hashes: Vec<[u8; 32]>,
}

#[cfg(not(feature = "fetch"))]
impl std::fmt::Debug for HashVerifier {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter
      .debug_struct("HashVerifier")
      .field("hashes", &self.hashes.len())
      .finish()
  }
}

#[cfg(not(feature = "fetch"))]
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

type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

enum CloseNote {
  Clean { code: u32, reason: String },
  Remote { code: u32, reason: String },
  Failed(String),
}

impl Clone for CloseNote {
  fn clone(&self) -> Self {
    match self {
      Self::Clean { code, reason } => Self::Clean {
        code: *code,
        reason: reason.clone(),
      },
      Self::Remote { code, reason } => Self::Remote {
        code: *code,
        reason: reason.clone(),
      },
      Self::Failed(message) => Self::Failed(message.clone()),
    }
  }
}

enum WriteFail {
  Stopped(u32),
  Other(String),
}

enum ReadFail {
  Reset(u32),
  Other(String),
}

trait SendHalf: Send {
  fn write_all<'a>(
    &'a mut self,
    bytes: &'a [u8],
  ) -> BoxFut<'a, Result<(), WriteFail>>;
  fn finish(&mut self);
  fn reset(&mut self, code: u32);
}

trait RecvHalf: Send {
  fn read<'a>(
    &'a mut self,
    buf: &'a mut [u8],
  ) -> BoxFut<'a, Result<Option<usize>, ReadFail>>;
  fn stop(&mut self, code: u32);
}

type BiStreams<'a> =
  BoxFut<'a, Result<(Box<dyn SendHalf>, Box<dyn RecvHalf>), String>>;

trait Lane: Send + Sync {
  fn max_datagram_size(&self) -> usize;
  fn close(&self, code: u32, reason: &[u8]);
  fn closed(&self) -> BoxFut<'_, CloseNote>;
  fn send_datagram(&self, data: bytes::Bytes) -> Result<(), String>;
  fn read_datagram(&self) -> BoxFut<'_, Result<bytes::Bytes, String>>;
  fn accept_uni(&self) -> BoxFut<'_, Result<Box<dyn RecvHalf>, String>>;
  fn accept_bi(&self) -> BiStreams<'_>;
  fn open_uni(&self) -> BoxFut<'_, Result<Box<dyn SendHalf>, String>>;
  fn open_bi(&self) -> BiStreams<'_>;
}

#[cfg(feature = "fetch")]
fn origin_name(url: &url::Url) -> Result<String, String> {
  let host = url
    .host_str()
    .ok_or_else(|| "The URL has no host".to_string())?;
  Ok(host.trim_matches(|ch| ch == '[' || ch == ']').to_string())
}

#[cfg(feature = "fetch")]
async fn pooled_session(
  url: &url::Url,
  options: &Options,
) -> Result<Arc<dyn Lane>, String> {
  super::install_tls();
  let presented = url.as_str();
  if super::alt_svc::lookup(presented).is_none() {
    super::https_rr::prepare(presented).await;
  }
  let sni = origin_name(url)?;
  let (host, port, hints, ech) =
    if let Some(target) = super::https_rr::quic_target(presented) {
      (target.host, target.port, target.hints, target.ech)
    } else {
      (
        sni.clone(),
        url.port_or_known_default().unwrap_or(443),
        Vec::new(),
        Vec::new(),
      )
    };
  let checked = super::h3_pool::checkout(super::h3_pool::Dial {
    sni,
    host,
    port,
    hints,
    ech,
    trust: session_trust(options),
    congestion: session_congestion(options.congestion),
    cancel: Arc::new(AtomicBool::new(false)),
  })
  .await
  .map_err(pool_message)?;
  // A rejected CONNECT leaves the HTTP/3 connection in the pool.
  let lane = SharedLane::open(checked.connection, url.clone()).await?;
  Ok(Arc::new(lane))
}

#[cfg(feature = "fetch")]
fn session_trust(options: &Options) -> super::h3_pool::Trust {
  if options.hashes_only {
    return super::h3_pool::Trust::Hashes(options.hashes.clone());
  }
  #[cfg(test)]
  if let Some(roots) = &options.roots {
    return super::h3_pool::anchors(roots);
  }
  super::h3_pool::Trust::Webpki
}

#[cfg(feature = "fetch")]
fn session_congestion(congestion: Congestion) -> super::h3_pool::Congestion {
  match congestion {
    Congestion::LowLatency => super::h3_pool::Congestion::LowLatency,
    Congestion::Throughput => super::h3_pool::Congestion::Throughput,
    Congestion::Default => super::h3_pool::Congestion::Default,
  }
}

#[cfg(feature = "fetch")]
fn pool_message(error: super::h3_pool::Fail) -> String {
  match error {
    super::h3_pool::Fail::Abort => "The connection failed".to_string(),
    super::h3_pool::Fail::Type(message)
    | super::h3_pool::Fail::Network(message) => message,
    super::h3_pool::Fail::Denied { message, .. } => message,
  }
}

#[cfg(not(feature = "fetch"))]
struct OwnLane {
  /// Dropping the endpoint closes the connection.
  _endpoint: quinn::Endpoint,
  session: web_transport_quinn::Session,
}

#[cfg(not(feature = "fetch"))]
impl Lane for OwnLane {
  fn max_datagram_size(&self) -> usize {
    self.session.max_datagram_size()
  }

  fn close(&self, code: u32, reason: &[u8]) {
    self.session.close(code, reason);
  }

  fn closed(&self) -> BoxFut<'_, CloseNote> {
    let session = self.session.clone();
    Box::pin(async move {
      match session.closed().await {
        web_transport_quinn::SessionError::WebTransportError(
          web_transport_quinn::WebTransportError::Closed(code, reason),
        ) => CloseNote::Remote { code, reason },
        error => CloseNote::Failed(error.to_string()),
      }
    })
  }

  fn send_datagram(&self, data: bytes::Bytes) -> Result<(), String> {
    self
      .session
      .send_datagram(data)
      .map_err(|error| error.to_string())
  }

  fn read_datagram(&self) -> BoxFut<'_, Result<bytes::Bytes, String>> {
    let session = self.session.clone();
    Box::pin(async move {
      session
        .read_datagram()
        .await
        .map_err(|error| error.to_string())
    })
  }

  fn accept_uni(&self) -> BoxFut<'_, Result<Box<dyn RecvHalf>, String>> {
    let session = self.session.clone();
    Box::pin(async move {
      let recv = session
        .accept_uni()
        .await
        .map_err(|error| error.to_string())?;
      Ok(Box::new(OwnRecv(recv)) as Box<dyn RecvHalf>)
    })
  }

  fn accept_bi(&self) -> BiStreams<'_> {
    let session = self.session.clone();
    Box::pin(async move {
      let (send, recv) = session
        .accept_bi()
        .await
        .map_err(|error| error.to_string())?;
      Ok((
        Box::new(OwnSend(send)) as Box<dyn SendHalf>,
        Box::new(OwnRecv(recv)) as Box<dyn RecvHalf>,
      ))
    })
  }

  fn open_uni(&self) -> BoxFut<'_, Result<Box<dyn SendHalf>, String>> {
    let session = self.session.clone();
    Box::pin(async move {
      let send = session
        .open_uni()
        .await
        .map_err(|error| error.to_string())?;
      Ok(Box::new(OwnSend(send)) as Box<dyn SendHalf>)
    })
  }

  fn open_bi(&self) -> BiStreams<'_> {
    let session = self.session.clone();
    Box::pin(async move {
      let (send, recv) =
        session.open_bi().await.map_err(|error| error.to_string())?;
      Ok((
        Box::new(OwnSend(send)) as Box<dyn SendHalf>,
        Box::new(OwnRecv(recv)) as Box<dyn RecvHalf>,
      ))
    })
  }
}

#[cfg(not(feature = "fetch"))]
struct OwnSend(web_transport_quinn::SendStream);

#[cfg(not(feature = "fetch"))]
impl SendHalf for OwnSend {
  fn write_all<'a>(
    &'a mut self,
    bytes: &'a [u8],
  ) -> BoxFut<'a, Result<(), WriteFail>> {
    Box::pin(async move {
      self.0.write_all(bytes).await.map_err(|error| match error {
        web_transport_quinn::WriteError::Stopped(code) => {
          WriteFail::Stopped(code)
        }
        error => WriteFail::Other(error.to_string()),
      })
    })
  }

  fn finish(&mut self) {
    let _ = self.0.finish();
  }

  fn reset(&mut self, code: u32) {
    let _ = self.0.reset(code);
  }
}

#[cfg(not(feature = "fetch"))]
struct OwnRecv(web_transport_quinn::RecvStream);

#[cfg(not(feature = "fetch"))]
impl RecvHalf for OwnRecv {
  fn read<'a>(
    &'a mut self,
    buf: &'a mut [u8],
  ) -> BoxFut<'a, Result<Option<usize>, ReadFail>> {
    Box::pin(async move {
      self.0.read(buf).await.map_err(|error| match error {
        web_transport_quinn::ReadError::Reset(code) => ReadFail::Reset(code),
        error => ReadFail::Other(error.to_string()),
      })
    })
  }

  fn stop(&mut self, code: u32) {
    let _ = self.0.stop(code);
  }
}

#[cfg(feature = "fetch")]
struct SharedLane {
  conn: quinn::Connection,
  header_uni: Vec<u8>,
  header_bi: Vec<u8>,
  header_datagram: Vec<u8>,
  connect_send: Mutex<Option<quinn::SendStream>>,
  closed_tx: tokio::sync::watch::Sender<Option<CloseNote>>,
  closed_rx: tokio::sync::watch::Receiver<Option<CloseNote>>,
  signaled: Arc<AtomicBool>,
  datagrams:
    tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<bytes::Bytes>>,
  bidirectional: tokio::sync::Mutex<
    tokio::sync::mpsc::UnboundedReceiver<(
      quinn::SendStream,
      quinn::RecvStream,
    )>,
  >,
}

#[cfg(feature = "fetch")]
impl SharedLane {
  async fn open(
    conn: quinn::Connection,
    url: url::Url,
  ) -> Result<Self, String> {
    let (mut send, mut recv) =
      conn.open_bi().await.map_err(|error| error.to_string())?;
    let request = web_transport_quinn::proto::ConnectRequest::from(url);
    request
      .write(&mut send)
      .await
      .map_err(|error| error.to_string())?;
    let response = web_transport_quinn::proto::ConnectResponse::read(&mut recv)
      .await
      .map_err(|error| error.to_string())?;
    if response.status != web_transport_quinn::http::StatusCode::OK {
      return Err(format!("http error status: {}", response.status));
    }
    let session_id = quinn::VarInt::from(send.id()).into_inner();
    let id = encode_varint(session_id)?;
    let mut header_uni = Vec::new();
    web_transport_quinn::proto::StreamUni::WEBTRANSPORT.encode(&mut header_uni);
    header_uni.extend_from_slice(&id);
    let mut header_bi = Vec::new();
    web_transport_quinn::proto::Frame::WEBTRANSPORT.encode(&mut header_bi);
    header_bi.extend_from_slice(&id);
    let (closed_tx, closed_rx) = tokio::sync::watch::channel(None);
    let signaled = Arc::new(AtomicBool::new(false));
    let (datagram_tx, datagram_rx) = tokio::sync::mpsc::unbounded_channel();
    let (bi_tx, bi_rx) = tokio::sync::mpsc::unbounded_channel();
    routes_for(&conn)
      .lock()
      .unwrap_or_else(|error| error.into_inner())
      .register(session_id, datagram_tx, bi_tx);
    let watch = closed_tx.clone();
    let flag = Arc::clone(&signaled);
    tokio::spawn(async move {
      read_remote_close(recv, watch, flag).await;
    });
    Ok(Self {
      conn,
      header_uni,
      header_bi,
      header_datagram: id,
      connect_send: Mutex::new(Some(send)),
      closed_tx,
      closed_rx,
      signaled,
      datagrams: tokio::sync::Mutex::new(datagram_rx),
      bidirectional: tokio::sync::Mutex::new(bi_rx),
    })
  }
}

#[cfg(feature = "fetch")]
impl Lane for SharedLane {
  fn max_datagram_size(&self) -> usize {
    self
      .conn
      .max_datagram_size()
      .unwrap_or(0)
      .saturating_sub(self.header_datagram.len())
  }

  fn close(&self, code: u32, reason: &[u8]) {
    if self.signaled.swap(true, Ordering::AcqRel) {
      return;
    }
    let send = self
      .connect_send
      .lock()
      .unwrap_or_else(|error| error.into_inner())
      .take();
    let tx = self.closed_tx.clone();
    let reason = String::from_utf8_lossy(reason).into_owned();
    tokio::spawn(async move {
      if let Some(mut send) = send {
        let _ = write_close_capsule(&mut send, code, &reason).await;
        let _ = send.finish();
      }
      let _ = tx.send(Some(CloseNote::Clean { code, reason }));
    });
  }

  fn closed(&self) -> BoxFut<'_, CloseNote> {
    let mut rx = self.closed_rx.clone();
    let conn = self.conn.clone();
    Box::pin(async move {
      if let Some(note) = rx.borrow().clone() {
        return note;
      }
      tokio::select! {
        biased;
        changed = rx.changed() => {
          if changed.is_err() {
            return CloseNote::Failed("The connection failed".to_string());
          }
          rx.borrow().clone().unwrap_or_else(|| {
            CloseNote::Failed("The connection failed".to_string())
          })
        }
        error = conn.closed() => CloseNote::Failed(error.to_string()),
      }
    })
  }

  fn send_datagram(&self, data: bytes::Bytes) -> Result<(), String> {
    let mut buf =
      bytes::BytesMut::with_capacity(self.header_datagram.len() + data.len());
    buf.extend_from_slice(&self.header_datagram);
    buf.extend_from_slice(&data);
    self
      .conn
      .send_datagram(buf.freeze())
      .map_err(|error| error.to_string())
  }

  fn read_datagram(&self) -> BoxFut<'_, Result<bytes::Bytes, String>> {
    let datagrams = &self.datagrams;
    let conn = self.conn.clone();
    Box::pin(async move {
      let mut rx = datagrams.lock().await;
      tokio::select! {
        biased;
        error = conn.closed() => Err(error.to_string()),
        message = rx.recv() => {
          message.ok_or_else(|| "The connection failed".to_string())
        }
      }
    })
  }

  fn accept_uni(&self) -> BoxFut<'_, Result<Box<dyn RecvHalf>, String>> {
    let closed = self.closed();
    Box::pin(async move {
      let _ = closed.await;
      Err("The connection failed".to_string())
    })
  }

  fn accept_bi(&self) -> BiStreams<'_> {
    let incoming = &self.bidirectional;
    let conn = self.conn.clone();
    Box::pin(async move {
      let mut rx = incoming.lock().await;
      tokio::select! {
        biased;
        error = conn.closed() => Err(error.to_string()),
        message = rx.recv() => {
          let (send, recv) = message
            .ok_or_else(|| "The connection failed".to_string())?;
          Ok((
            Box::new(QuinnSend(send)) as Box<dyn SendHalf>,
            Box::new(QuinnRecv(recv)) as Box<dyn RecvHalf>,
          ))
        }
      }
    })
  }

  fn open_uni(&self) -> BoxFut<'_, Result<Box<dyn SendHalf>, String>> {
    let conn = self.conn.clone();
    let header = self.header_uni.clone();
    Box::pin(async move {
      let mut send =
        conn.open_uni().await.map_err(|error| error.to_string())?;
      send
        .write_all(&header)
        .await
        .map_err(|error| error.to_string())?;
      Ok(Box::new(QuinnSend(send)) as Box<dyn SendHalf>)
    })
  }

  fn open_bi(&self) -> BiStreams<'_> {
    let conn = self.conn.clone();
    let header = self.header_bi.clone();
    Box::pin(async move {
      let (mut send, recv) =
        conn.open_bi().await.map_err(|error| error.to_string())?;
      send
        .write_all(&header)
        .await
        .map_err(|error| error.to_string())?;
      Ok((
        Box::new(QuinnSend(send)) as Box<dyn SendHalf>,
        Box::new(QuinnRecv(recv)) as Box<dyn RecvHalf>,
      ))
    })
  }
}

#[cfg(feature = "fetch")]
fn encode_varint(value: u64) -> Result<Vec<u8>, String> {
  let id = web_transport_quinn::proto::VarInt::from_u64(value)
    .map_err(|_| "The session id is invalid".to_string())?;
  let mut out = Vec::new();
  id.encode(&mut out);
  Ok(out)
}

#[cfg(feature = "fetch")]
async fn write_close_capsule(
  send: &mut quinn::SendStream,
  code: u32,
  reason: &str,
) -> Result<(), ()> {
  let capsule = web_transport_quinn::proto::Capsule::CloseWebTransportSession {
    code,
    reason: reason.to_string(),
  };
  let mut capsule_bytes = Vec::new();
  capsule.encode(&mut capsule_bytes);
  let mut frame = Vec::new();
  web_transport_quinn::proto::Frame::DATA.encode(&mut frame);
  let len = web_transport_quinn::proto::VarInt::from_u64(
    u64::try_from(capsule_bytes.len()).map_err(|_| ())?,
  )
  .map_err(|_| ())?;
  len.encode(&mut frame);
  frame.extend_from_slice(&capsule_bytes);
  send.write_all(&frame).await.map_err(|_| ())
}

#[cfg(feature = "fetch")]
async fn read_remote_close(
  recv: quinn::RecvStream,
  tx: tokio::sync::watch::Sender<Option<CloseNote>>,
  signaled: Arc<AtomicBool>,
) {
  let mut reader = web_transport_quinn::proto::Http3CapsuleReader::new(recv);
  loop {
    let capsule = match reader.read().await {
      Ok(Some(capsule)) => capsule,
      Ok(None) | Err(_) => return,
    };
    let web_transport_quinn::proto::Capsule::CloseWebTransportSession {
      code,
      reason,
    } = capsule
    else {
      continue;
    };
    if signaled.swap(true, Ordering::AcqRel) {
      return;
    }
    let _ = tx.send(Some(CloseNote::Remote { code, reason }));
    return;
  }
}

#[cfg(feature = "fetch")]
#[derive(Default)]
struct Routes {
  datagrams: HashMap<u64, tokio::sync::mpsc::UnboundedSender<bytes::Bytes>>,
  bidirectional: HashMap<
    u64,
    tokio::sync::mpsc::UnboundedSender<(quinn::SendStream, quinn::RecvStream)>,
  >,
  pending_datagrams: Vec<(u64, bytes::Bytes)>,
  pending_bi: Vec<(u64, quinn::SendStream, quinn::RecvStream)>,
}

#[cfg(feature = "fetch")]
impl Routes {
  fn register(
    &mut self,
    id: u64,
    datagrams: tokio::sync::mpsc::UnboundedSender<bytes::Bytes>,
    bidirectional: tokio::sync::mpsc::UnboundedSender<(
      quinn::SendStream,
      quinn::RecvStream,
    )>,
  ) {
    self.pending_datagrams.retain(|(pending, payload)| {
      if *pending != id {
        return true;
      }
      let _ = datagrams.send(payload.clone());
      false
    });
    let pending = std::mem::take(&mut self.pending_bi);
    for (pending_id, send, recv) in pending {
      if pending_id == id {
        let _ = bidirectional.send((send, recv));
      } else {
        self.pending_bi.push((pending_id, send, recv));
      }
    }
    self.datagrams.insert(id, datagrams);
    self.bidirectional.insert(id, bidirectional);
  }
}

#[cfg(feature = "fetch")]
fn route_map() -> &'static Mutex<HashMap<usize, Arc<Mutex<Routes>>>> {
  static MAP: std::sync::OnceLock<Mutex<HashMap<usize, Arc<Mutex<Routes>>>>> =
    std::sync::OnceLock::new();
  MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "fetch")]
fn routes_for(conn: &quinn::Connection) -> Arc<Mutex<Routes>> {
  let id = conn.stable_id();
  let mut map = route_map()
    .lock()
    .unwrap_or_else(|error| error.into_inner());
  if let Some(existing) = map.get(&id) {
    return Arc::clone(existing);
  }
  let routes = Arc::new(Mutex::new(Routes::default()));
  map.insert(id, Arc::clone(&routes));
  drop(map);
  let connection = conn.clone();
  let routed = Arc::clone(&routes);
  tokio::spawn(async move {
    route_io(id, connection, routed).await;
  });
  routes
}

#[cfg(feature = "fetch")]
async fn route_io(
  id: usize,
  conn: quinn::Connection,
  routes: Arc<Mutex<Routes>>,
) {
  loop {
    tokio::select! {
      biased;
      datagram = conn.read_datagram() => {
        let Ok(datagram) = datagram else { break };
        let Some((session, payload)) = split_session(&datagram) else {
          continue;
        };
        let mut routes = routes.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(sender) = routes.datagrams.get(&session) {
          let _ = sender.send(payload);
        } else {
          routes.pending_datagrams.push((session, payload));
        }
      }
      incoming = conn.accept_bi() => {
        let Ok((send, mut recv)) = incoming else { break };
        let Ok(kind) = read_varint(&mut recv).await else { continue };
        if kind != 0x41 {
          continue;
        }
        let Ok(session) = read_varint(&mut recv).await else { continue };
        let mut routes = routes.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(sender) = routes.bidirectional.get(&session) {
          let _ = sender.send((send, recv));
        } else {
          routes.pending_bi.push((session, send, recv));
        }
      }
    }
  }
  route_map()
    .lock()
    .unwrap_or_else(|error| error.into_inner())
    .remove(&id);
}

#[cfg(feature = "fetch")]
fn split_session(datagram: &bytes::Bytes) -> Option<(u64, bytes::Bytes)> {
  let mut cursor = std::io::Cursor::new(datagram.as_ref());
  let id = web_transport_quinn::proto::VarInt::decode(&mut cursor).ok()?;
  let pos = usize::try_from(cursor.position()).ok()?;
  Some((id.into_inner(), datagram.slice(pos..)))
}

#[cfg(feature = "fetch")]
async fn read_varint(recv: &mut quinn::RecvStream) -> Result<u64, ()> {
  let mut buf = [0u8; 8];
  recv.read_exact(&mut buf[..1]).await.map_err(|_| ())?;
  let size = 1usize << (buf[0] >> 6);
  if size > 1 {
    recv.read_exact(&mut buf[1..size]).await.map_err(|_| ())?;
  }
  let mut raw = [0u8; 8];
  raw[8 - size..].copy_from_slice(&buf[..size]);
  let mut value = u64::from_be_bytes(raw);
  let bits = size * 8 - 2;
  value &= (1u64 << bits) - 1;
  Ok(value)
}

#[cfg(feature = "fetch")]
struct QuinnSend(quinn::SendStream);

#[cfg(feature = "fetch")]
impl SendHalf for QuinnSend {
  fn write_all<'a>(
    &'a mut self,
    bytes: &'a [u8],
  ) -> BoxFut<'a, Result<(), WriteFail>> {
    Box::pin(
      async move { self.0.write_all(bytes).await.map_err(map_quinn_write) },
    )
  }

  fn finish(&mut self) {
    let _ = self.0.finish();
  }

  fn reset(&mut self, code: u32) {
    let code = web_transport_quinn::proto::error_to_http3(code);
    let _ = self
      .0
      .reset(quinn::VarInt::from_u64(code).unwrap_or(quinn::VarInt::MAX));
  }
}

#[cfg(feature = "fetch")]
fn map_quinn_write(error: quinn::WriteError) -> WriteFail {
  match error {
    quinn::WriteError::Stopped(code) => {
      match web_transport_quinn::proto::error_from_http3(code.into_inner()) {
        Some(code) => WriteFail::Stopped(code),
        None => WriteFail::Other(format!("STOP_SENDING: {code}")),
      }
    }
    error => WriteFail::Other(error.to_string()),
  }
}

#[cfg(feature = "fetch")]
struct QuinnRecv(quinn::RecvStream);

#[cfg(feature = "fetch")]
impl RecvHalf for QuinnRecv {
  fn read<'a>(
    &'a mut self,
    buf: &'a mut [u8],
  ) -> BoxFut<'a, Result<Option<usize>, ReadFail>> {
    Box::pin(async move {
      match self.0.read(buf).await {
        Ok(read) => Ok(read),
        Err(quinn::ReadError::Reset(code)) => {
          match web_transport_quinn::proto::error_from_http3(code.into_inner())
          {
            Some(code) => Err(ReadFail::Reset(code)),
            None => Err(ReadFail::Other(format!("RESET_STREAM: {code}"))),
          }
        }
        Err(error) => Err(ReadFail::Other(error.to_string())),
      }
    })
  }

  fn stop(&mut self, code: u32) {
    let code = web_transport_quinn::proto::error_to_http3(code);
    let _ = self
      .0
      .stop(quinn::VarInt::from_u64(code).unwrap_or(quinn::VarInt::MAX));
  }
}

enum Incoming {
  Datagram(bytes::Bytes),
  Bi(Box<dyn SendHalf>, Box<dyn RecvHalf>),
  Uni(Box<dyn RecvHalf>),
}

struct Half {
  send: Option<Box<dyn SendHalf>>,
  pull: Option<Arc<PullGate>>,
  stop: Option<tokio::sync::mpsc::UnboundedSender<u32>>,
}

async fn drive(
  session: Arc<dyn Lane>,
  mut inbox: tokio::sync::mpsc::UnboundedReceiver<Command>,
  notes: NoteQueue,
  early: Vec<Command>,
) {
  let (incoming_tx, mut incoming_rx) = tokio::sync::mpsc::unbounded_channel();
  let datagram_pull = PullGate::new();
  spawn_datagrams(
    Arc::clone(&session),
    Arc::clone(&datagram_pull),
    incoming_tx.clone(),
  );
  spawn_accept(Arc::clone(&session), incoming_tx);
  let mut halves: HashMap<u64, Half> = HashMap::new();
  let mut local_close: Option<(u32, String)> = None;
  let mut readers = true;
  for command in early {
    if handle(
      &session,
      &notes,
      &mut halves,
      &datagram_pull,
      &mut local_close,
      command,
    )
    .await
    {
      return;
    }
  }
  loop {
    tokio::select! {
      biased;
      note = session.closed() => {
        if let Some((code, reason)) = local_close {
          notes.push(Note::Closed {
            code,
            reason,
            clean: true,
            message: String::new(),
          });
        } else {
          match note {
            CloseNote::Clean { code, reason }
            | CloseNote::Remote { code, reason } => {
              notes.push(Note::Closed {
                code,
                reason,
                clean: true,
                message: String::new(),
              });
            }
            CloseNote::Failed(message) => fail(&notes, message),
          }
        }
        return;
      }
      command = inbox.recv() => {
        let Some(command) = command else {
          session.close(0, b"");
          let _ = session.closed().await;
          fail(&notes, "The connection failed".to_string());
          return;
        };
        if handle(
          &session,
          &notes,
          &mut halves,
          &datagram_pull,
          &mut local_close,
          command,
        )
        .await
        {
          return;
        }
      }
      incoming = incoming_rx.recv(), if readers => {
        let Some(incoming) = incoming else {
          readers = false;
          continue;
        };
        match incoming {
          Incoming::Datagram(bytes) => {
            notes.push(Note::Datagram(bytes.to_vec()));
          }
          Incoming::Bi(send, recv) => {
            let id = next_stream_id();
            arm_reader(id, recv, &session, &notes, &mut halves);
            if let Some(half) = halves.get_mut(&id) {
              half.send = Some(send);
            }
            notes.push(Note::IncomingBi { id });
          }
          Incoming::Uni(recv) => {
            let id = next_stream_id();
            arm_reader(id, recv, &session, &notes, &mut halves);
            notes.push(Note::IncomingUni { id });
          }
        }
      }
    }
  }
}

fn spawn_datagrams(
  session: Arc<dyn Lane>,
  pull: Arc<PullGate>,
  incoming: tokio::sync::mpsc::UnboundedSender<Incoming>,
) {
  tokio::spawn(async move {
    loop {
      let woke = tokio::select! {
        biased;
        _ = session.closed() => false,
        _ = pull.wait() => true,
      };
      if !woke {
        return;
      }
      pull.take();
      match session.read_datagram().await {
        Ok(bytes) => {
          if incoming.send(Incoming::Datagram(bytes)).is_err() {
            return;
          }
        }
        Err(_) => return,
      }
    }
  });
}

fn spawn_accept(
  session: Arc<dyn Lane>,
  incoming: tokio::sync::mpsc::UnboundedSender<Incoming>,
) {
  let uni_session = Arc::clone(&session);
  let uni_incoming = incoming.clone();
  tokio::spawn(async move {
    loop {
      match uni_session.accept_uni().await {
        Ok(recv) => {
          if uni_incoming.send(Incoming::Uni(recv)).is_err() {
            return;
          }
        }
        Err(_) => return,
      }
    }
  });
  tokio::spawn(async move {
    loop {
      match session.accept_bi().await {
        Ok((send, recv)) => {
          if incoming.send(Incoming::Bi(send, recv)).is_err() {
            return;
          }
        }
        Err(_) => return,
      }
    }
  });
}

fn arm_reader(
  id: u64,
  recv: Box<dyn RecvHalf>,
  session: &Arc<dyn Lane>,
  notes: &NoteQueue,
  halves: &mut HashMap<u64, Half>,
) {
  let pull = PullGate::new();
  let (stop, stop_rx) = tokio::sync::mpsc::unbounded_channel();
  halves.insert(
    id,
    Half {
      send: None,
      pull: Some(Arc::clone(&pull)),
      stop: Some(stop),
    },
  );
  let session = Arc::clone(session);
  let notes = notes.clone();
  tokio::spawn(async move {
    read_loop(id, recv, pull, stop_rx, session, notes).await;
  });
}

async fn read_loop(
  id: u64,
  mut recv: Box<dyn RecvHalf>,
  pull: Arc<PullGate>,
  mut stop: tokio::sync::mpsc::UnboundedReceiver<u32>,
  session: Arc<dyn Lane>,
  notes: NoteQueue,
) {
  let mut buf = vec![0u8; 16 * 1024];
  loop {
    let woke = tokio::select! {
      biased;
      code = stop.recv() => {
        recv.stop(code.unwrap_or(0));
        return;
      }
      _ = session.closed() => return,
      _ = pull.wait() => true,
    };
    if !woke {
      return;
    }
    pull.take();
    let read = tokio::select! {
      biased;
      code = stop.recv() => Err(code.unwrap_or(0)),
      read = recv.read(&mut buf) => Ok(read),
    };
    let read = match read {
      Err(code) => {
        recv.stop(code);
        return;
      }
      Ok(read) => read,
    };
    match read {
      Ok(Some(size)) => {
        notes.push(Note::Data {
          id,
          bytes: buf[..size].to_vec(),
        });
      }
      Ok(None) => {
        notes.push(Note::End { id });
        return;
      }
      Err(ReadFail::Reset(code)) => {
        notes.push(Note::StreamError {
          id,
          code: Some(code),
          message: "The stream was reset".to_string(),
        });
        return;
      }
      Err(ReadFail::Other(message)) => {
        notes.push(Note::StreamError {
          id,
          code: None,
          message,
        });
        return;
      }
    }
  }
}

/// `true` when the session has finished and the driver should return.
async fn handle(
  session: &Arc<dyn Lane>,
  notes: &NoteQueue,
  halves: &mut HashMap<u64, Half>,
  datagram_pull: &Arc<PullGate>,
  local_close: &mut Option<(u32, String)>,
  command: Command,
) -> bool {
  match command {
    Command::SendDatagram(bytes) => {
      match session.send_datagram(bytes::Bytes::from(bytes)) {
        Ok(()) => notes.push(Note::DatagramSent),
        Err(error) => notes.push(Note::DatagramFailed(error)),
      }
    }
    Command::PullDatagram => datagram_pull.grant(),
    Command::OpenBi { id } => match session.open_bi().await {
      Ok((send, recv)) => {
        arm_reader(id, recv, session, notes, halves);
        if let Some(half) = halves.get_mut(&id) {
          half.send = Some(send);
        }
        notes.push(Note::BiOpened { id });
      }
      Err(message) => notes.push(Note::StreamError {
        id,
        code: None,
        message,
      }),
    },
    Command::OpenUni { id } => match session.open_uni().await {
      Ok(send) => {
        halves.insert(
          id,
          Half {
            send: Some(send),
            pull: None,
            stop: None,
          },
        );
        notes.push(Note::UniOpened { id });
      }
      Err(message) => notes.push(Note::StreamError {
        id,
        code: None,
        message,
      }),
    },
    Command::Write { id, bytes } => {
      let Some(send) = halves.get_mut(&id).and_then(|half| half.send.as_mut())
      else {
        notes.push(Note::WriteFailed {
          id,
          code: None,
          message: "The stream is closed".to_string(),
        });
        return false;
      };
      match send.write_all(&bytes).await {
        Ok(()) => notes.push(Note::Wrote { id }),
        Err(WriteFail::Stopped(code)) => {
          notes.push(Note::WriteFailed {
            id,
            code: Some(code),
            message: "The stream was stopped".to_string(),
          });
        }
        Err(WriteFail::Other(message)) => notes.push(Note::WriteFailed {
          id,
          code: None,
          message,
        }),
      }
    }
    Command::Finish { id } => {
      if let Some(send) =
        halves.get_mut(&id).and_then(|half| half.send.as_mut())
      {
        send.finish();
      }
      notes.push(Note::Finished { id });
    }
    Command::Reset { id, code } => {
      if let Some(send) =
        halves.get_mut(&id).and_then(|half| half.send.as_mut())
      {
        send.reset(code);
      }
      notes.push(Note::Finished { id });
    }
    Command::Stop { id, code } => {
      if let Some(stop) = halves.get(&id).and_then(|half| half.stop.as_ref()) {
        let _ = stop.send(code);
      }
    }
    Command::Pull { id } => {
      if let Some(pull) = halves.get(&id).and_then(|half| half.pull.as_ref()) {
        pull.grant();
      }
    }
    Command::Close { code, reason } => {
      if local_close.is_none() {
        // The capsule write runs on a spawned task. Waiting here records
        // the code we sent. A shared connection stays open.
        session.close(code, reason.as_bytes());
        *local_close = Some((code, reason));
      }
      let _ = session.closed().await;
      if let Some((code, reason)) = local_close.clone() {
        notes.push(Note::Closed {
          code,
          reason,
          clean: true,
          message: String::new(),
        });
      }
      return true;
    }
    Command::Abort => {
      session.close(0, b"");
      let _ = session.closed().await;
      fail(notes, "The connection failed".to_string());
      return true;
    }
  }
  false
}

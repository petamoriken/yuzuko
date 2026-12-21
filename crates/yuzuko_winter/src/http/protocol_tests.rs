//! Loopback checks for cleartext HTTP/1.1, TLS HTTP/2, Alt-Svc HTTP/3, and
//! DNS HTTPS records.
//!
//! Each server runs on its own thread. `perform` blocks the caller, so the
//! server cannot share that runtime. A stuck accept times out so the thread
//! does not keep the process alive.

use std::net::Ipv4Addr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use super::{BodyNote, HttpResponse, perform, perform_with_roots};

struct Identity {
  chain: Vec<CertificateDer<'static>>,
  key: PrivateKeyDer<'static>,
}

struct Material {
  chain: Vec<CertificateDer<'static>>,
  key: Vec<u8>,
  roots: rustls::RootCertStore,
}

impl Material {
  fn identity(&self) -> Identity {
    Identity {
      chain: self.chain.clone(),
      key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.clone())),
    }
  }
}

/// Drops the process-wide Alt-Svc entry even when the test panics.
struct ClearAltSvc(String);

impl Drop for ClearAltSvc {
  fn drop(&mut self) {
    super::alt_svc::invalidate(&self.0);
  }
}

fn install_provider() {
  let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

fn material() -> Material {
  material_for(&["127.0.0.1"])
}

fn material_for(names: &[&str]) -> Material {
  install_provider();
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
  let mut leaf_params = rcgen::CertificateParams::new(
    names
      .iter()
      .map(|name| (*name).to_string())
      .collect::<Vec<_>>(),
  )
  .expect("leaf params");
  leaf_params.is_ca = rcgen::IsCa::NoCa;
  leaf_params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
  leaf_params.extended_key_usages =
    vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
  leaf_params.distinguished_name.push(
    rcgen::DnType::CommonName,
    names.first().copied().unwrap_or("127.0.0.1"),
  );
  let leaf = leaf_params.signed_by(&leaf_key, &issuer).expect("leaf");

  let mut roots = rustls::RootCertStore::empty();
  roots.add(ca.der().clone()).expect("trust anchor");
  Material {
    chain: vec![leaf.der().clone(), ca.der().clone()],
    key: leaf_key.serialize_der(),
    roots,
  }
}

fn spawn_server<F, Fut>(server: F) -> u16
where
  F: FnOnce(mpsc::Sender<u16>) -> Fut + Send + 'static,
  Fut: std::future::Future<Output = ()> + Send + 'static,
{
  let (port_tx, port_rx) = mpsc::channel();
  std::thread::spawn(move || {
    let runtime = tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("runtime");
    runtime.block_on(async move {
      let _ =
        tokio::time::timeout(Duration::from_secs(20), server(port_tx)).await;
    });
  });
  port_rx
    .recv_timeout(Duration::from_secs(5))
    .expect("server port")
}

fn fetch(url: &str, roots: Option<rustls::RootCertStore>) -> HttpResponse {
  let cancel = Arc::new(AtomicBool::new(false));
  let result = if let Some(roots) = roots {
    perform_with_roots(
      "GET".to_string(),
      url.to_string(),
      Vec::new(),
      Vec::new(),
      "follow".to_string(),
      cancel,
      roots,
    )
  } else {
    perform(
      "GET".to_string(),
      url.to_string(),
      Vec::new(),
      Vec::new(),
      "follow".to_string(),
      cancel,
    )
  };
  match result {
    Ok(response) => response,
    Err(super::HttpFailure::Abort) => panic!("the fetch was aborted"),
    Err(
      super::HttpFailure::Type(message)
      | super::HttpFailure::Network(message)
      | super::HttpFailure::Denied { message, .. },
    ) => {
      panic!("{message}");
    }
  }
}

fn read_body(response: &HttpResponse) -> Vec<u8> {
  let mut bytes = Vec::new();
  loop {
    match response.body.wait_note(Duration::from_secs(5)) {
      Some(BodyNote::Chunk(chunk)) => bytes.extend(chunk),
      Some(BodyNote::End) => return bytes,
      Some(BodyNote::Failed(message)) => panic!("{message}"),
      None => panic!("the body timed out"),
    }
  }
}

fn tls_server(
  identity: Identity,
  alpn: Vec<Vec<u8>>,
  tls12: bool,
) -> rustls::ServerConfig {
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let versions: &[&rustls::SupportedProtocolVersion] = if tls12 {
    &[&rustls::version::TLS13, &rustls::version::TLS12]
  } else {
    &[&rustls::version::TLS13]
  };
  let mut config = rustls::ServerConfig::builder_with_provider(provider)
    .with_protocol_versions(versions)
    .expect("protocol versions")
    .with_no_client_auth()
    .with_single_cert(identity.chain, identity.key)
    .expect("server certificate");
  config.alpn_protocols = alpn;
  config
}

async fn serve_http1(port_tx: mpsc::Sender<u16>) {
  let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
    .await
    .expect("bind");
  port_tx
    .send(listener.local_addr().expect("local addr").port())
    .expect("port");
  let accepted =
    tokio::time::timeout(Duration::from_secs(15), listener.accept()).await;
  let Ok(Ok((mut stream, _))) = accepted else {
    return;
  };
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  let mut received = Vec::new();
  let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
  loop {
    if received.windows(4).any(|window| window == b"\r\n\r\n") {
      break;
    }
    let remaining =
      deadline.saturating_duration_since(tokio::time::Instant::now());
    if remaining.is_zero() {
      return;
    }
    let mut buf = [0u8; 1024];
    match tokio::time::timeout(remaining, stream.read(&mut buf)).await {
      Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
      Ok(Ok(read)) => received.extend_from_slice(&buf[..read]),
    }
  }
  let body = b"hello";
  let head = format!(
    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
    body.len()
  );
  let _ = stream.write_all(head.as_bytes()).await;
  let _ = stream.write_all(body).await;
  let _ = stream.shutdown().await;
}

async fn serve_h2(
  identity: Identity,
  body: &'static [u8],
  alt_svc: Option<String>,
  port_tx: mpsc::Sender<u16>,
) {
  let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
    .await
    .expect("bind");
  port_tx
    .send(listener.local_addr().expect("local addr").port())
    .expect("port");
  let config = tls_server(identity, vec![b"h2".to_vec()], true);
  let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
  let accepted =
    tokio::time::timeout(Duration::from_secs(15), listener.accept()).await;
  let Ok(Ok((stream, _))) = accepted else {
    return;
  };
  let Ok(tls) = acceptor.accept(stream).await else {
    return;
  };
  let io = hyper_util::rt::TokioIo::new(tls);
  let service = hyper::service::service_fn(
    move |_request: hyper::Request<hyper::body::Incoming>| {
      let alt_svc = alt_svc.clone();
      async move {
        let mut builder = hyper::Response::builder().status(200);
        if let Some(value) = alt_svc {
          builder = builder.header(hyper::header::ALT_SVC, value);
        }
        Ok::<_, std::convert::Infallible>(
          builder
            .body(http_body_util::Full::new(bytes::Bytes::from_static(body)))
            .expect("response"),
        )
      }
    },
  );
  let _ = hyper::server::conn::http2::Builder::new(
    hyper_util::rt::TokioExecutor::new(),
  )
  .serve_connection(io, service)
  .await;
}

/// A response body that never ends and counts the bytes it hands out.
struct Endless(Arc<std::sync::atomic::AtomicUsize>);

const ENDLESS_FRAME: usize = 64 * 1024;

impl hyper::body::Body for Endless {
  type Data = bytes::Bytes;
  type Error = std::convert::Infallible;

  fn poll_frame(
    self: std::pin::Pin<&mut Self>,
    _cx: &mut std::task::Context<'_>,
  ) -> std::task::Poll<
    Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>,
  > {
    self
      .0
      .fetch_add(ENDLESS_FRAME, std::sync::atomic::Ordering::Relaxed);
    let frame =
      hyper::body::Frame::data(bytes::Bytes::from(vec![7u8; ENDLESS_FRAME]));
    std::task::Poll::Ready(Some(Ok(frame)))
  }
}

async fn serve_endless_h2(
  identity: Identity,
  sent: Arc<std::sync::atomic::AtomicUsize>,
  port_tx: mpsc::Sender<u16>,
) {
  let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
    .await
    .expect("bind");
  port_tx
    .send(listener.local_addr().expect("local addr").port())
    .expect("port");
  let config = tls_server(identity, vec![b"h2".to_vec()], true);
  let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
  let accepted =
    tokio::time::timeout(Duration::from_secs(15), listener.accept()).await;
  let Ok(Ok((stream, _))) = accepted else {
    return;
  };
  let Ok(tls) = acceptor.accept(stream).await else {
    return;
  };
  let io = hyper_util::rt::TokioIo::new(tls);
  let service = hyper::service::service_fn(
    move |_request: hyper::Request<hyper::body::Incoming>| {
      let sent = Arc::clone(&sent);
      async move {
        Ok::<_, std::convert::Infallible>(
          hyper::Response::builder()
            .status(200)
            .body(Endless(sent))
            .expect("response"),
        )
      }
    },
  );
  let _ = hyper::server::conn::http2::Builder::new(
    hyper_util::rt::TokioExecutor::new(),
  )
  .serve_connection(io, service)
  .await;
}

async fn serve_h3(identity: Identity, port_tx: mpsc::Sender<u16>) {
  let config = tls_server(identity, vec![b"h3".to_vec()], false);
  let quic = quinn::crypto::rustls::QuicServerConfig::try_from(config)
    .expect("quic server config");
  let server = quinn::ServerConfig::with_crypto(Arc::new(quic));
  let endpoint = quinn::Endpoint::server(
    server,
    std::net::SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
  )
  .expect("quic endpoint");
  port_tx
    .send(endpoint.local_addr().expect("local addr").port())
    .expect("port");
  let incoming =
    tokio::time::timeout(Duration::from_secs(15), endpoint.accept()).await;
  let Ok(Some(incoming)) = incoming else {
    return;
  };
  let Ok(connection) = incoming.await else {
    return;
  };
  let mut connection = match h3::server::builder()
    .build::<_, bytes::Bytes>(h3_quinn::Connection::new(connection))
    .await
  {
    Ok(connection) => connection,
    Err(_) => return,
  };
  // `accept` drives the HTTP/3 connection while the spawned handler writes.
  loop {
    let accepted =
      tokio::time::timeout(Duration::from_secs(15), connection.accept()).await;
    let Ok(Ok(Some(resolver))) = accepted else {
      break;
    };
    tokio::spawn(async move {
      let Ok((_request, mut stream)) = resolver.resolve_request().await else {
        return;
      };
      let Ok(response) = hyper::Response::builder().status(200).body(()) else {
        return;
      };
      if stream.send_response(response).await.is_err() {
        return;
      }
      if stream
        .send_data(bytes::Bytes::from_static(b"from-h3"))
        .await
        .is_err()
      {
        return;
      }
      let _ = stream.finish().await;
    });
  }
}

#[test]
fn trust_store_drops_the_compromised_emsign_root() {
  // webpki-roots 1.0.10 removed emSign ECC Root CA - G3. 1.0.11 also
  // removed emSign Root CA - C1 and emSign ECC Root CA - C3.
  // rustls-webpki 0.103.16 rejects the compromised eMudhra intermediate
  // SPKIs and added `CertDistrusted`.
  let _ = webpki::Error::CertDistrusted;
  const ABSENT: &[&[u8]] = &[
    b"emSign ECC Root CA - G3",
    b"emSign Root CA - C1",
    b"emSign ECC Root CA - C3",
  ];
  // Subject public key info from the G3 trust anchor removed in 1.0.10.
  const SPKI: &[u8] = &[
    0x30, 0x10, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
    0x05, 0x2b, 0x81, 0x04, 0x00, 0x22, 0x03, 0x62, 0x00, 0x04, 0x23, 0xa5,
    0x0c, 0xb8, 0x2d, 0x12, 0xf5, 0x28, 0xf3, 0xb1, 0xb2, 0xdd, 0xe2, 0x02,
    0x12, 0x80, 0x9e, 0x39, 0x5f, 0x49, 0x4d, 0x9f, 0xc9, 0x25, 0x34, 0x59,
    0x74, 0xec, 0xbb, 0x06, 0x1c, 0xe7, 0xc0, 0x72, 0xaf, 0xe8, 0xae, 0x2f,
    0xe1, 0x41, 0x54, 0x87, 0x14, 0xa8, 0x4a, 0xb2, 0xe8, 0x7c, 0x82, 0xe6,
    0x5b, 0x6a, 0xb5, 0xdc, 0xb3, 0x75, 0xce, 0x8b, 0x06, 0xd0, 0x86, 0x23,
    0xbf, 0x46, 0xd5, 0x8e, 0x0f, 0x3f, 0x04, 0xf4, 0xd7, 0x1c, 0x92, 0x7e,
    0xf6, 0xa5, 0x63, 0xc2, 0xf5, 0x5f, 0x8e, 0x2e, 0x4f, 0xa1, 0x18, 0x19,
    0x02, 0x2b, 0x32, 0x0a, 0x82, 0x64, 0x7d, 0x16, 0x93, 0xd1,
  ];
  assert!(!webpki_roots::TLS_SERVER_ROOTS.is_empty());
  assert!(webpki_roots::TLS_SERVER_ROOTS.iter().all(|anchor| {
    let subject = anchor.subject.as_ref();
    ABSENT
      .iter()
      .all(|name| !subject.windows(name.len()).any(|part| part == *name))
      && anchor.subject_public_key_info.as_ref() != SPKI
  }));
  const KEPT: &[u8] = b"emSign Root CA - G1";
  assert!(webpki_roots::TLS_SERVER_ROOTS.iter().any(|anchor| {
    anchor
      .subject
      .as_ref()
      .windows(KEPT.len())
      .any(|part| part == KEPT)
  }));
}

#[test]
fn cleartext_http1_answers_content_length() {
  let port = spawn_server(serve_http1);
  let url = format!("http://127.0.0.1:{port}/");
  let response = fetch(&url, None);
  assert_eq!(response.status, 200);
  assert_eq!(read_body(&response), b"hello");
  response.body.stop();
}

#[test]
fn https_http2_only_server_answers() {
  let prepared = material();
  let roots = prepared.roots.clone();
  let port = spawn_server(move |port_tx| {
    serve_h2(prepared.identity(), b"from-h2", None, port_tx)
  });
  let url = format!("https://127.0.0.1:{port}/");
  let response = fetch(&url, Some(roots));
  assert_eq!(response.status, 200);
  assert_eq!(read_body(&response), b"from-h2");
  response.body.stop();
}

#[test]
fn https_http3_follows_alt_svc() {
  let prepared = material();
  let roots = prepared.roots.clone();
  let h3_material = Material {
    chain: prepared.chain.clone(),
    key: prepared.key.clone(),
    roots: prepared.roots.clone(),
  };
  let udp =
    spawn_server(move |port_tx| serve_h3(h3_material.identity(), port_tx));
  let tcp = spawn_server(move |port_tx| {
    serve_h2(
      prepared.identity(),
      b"from-h2",
      Some(format!("h3=\":{udp}\"")),
      port_tx,
    )
  });
  let url = format!("https://127.0.0.1:{tcp}/");
  let _clear = ClearAltSvc(url.clone());
  let first = fetch(&url, Some(roots.clone()));
  assert_eq!(first.status, 200);
  assert_eq!(read_body(&first), b"from-h2");
  first.body.stop();
  let second = fetch(&url, Some(roots));
  assert_eq!(second.status, 200);
  assert_eq!(read_body(&second), b"from-h3");
  second.body.stop();
}

/// Drops the HTTPS-record install and the process-wide cache entry.
struct ClearHttps(&'static str, &'static str);

impl Drop for ClearHttps {
  fn drop(&mut self) {
    super::https_rr::clear_test(self.0, self.1);
  }
}

#[test]
fn https_http3_follows_https_rr() {
  let prepared = material_for(&["h3.invalid"]);
  let roots = prepared.roots.clone();
  let udp = spawn_server(move |port_tx| serve_h3(prepared.identity(), port_tx));
  let _clear = ClearHttps("https://h3.invalid/", "h3.invalid");
  super::https_rr::install_test(
    "h3.invalid",
    yuzuko_core::SERVICE_HTTPS,
    vec![yuzuko_core::ServiceBinding {
      priority: 1,
      target: "h3.invalid".to_string(),
      ttl: 60,
      params: vec![
        yuzuko_core::ServiceParam::Alpn(vec!["h3".to_string()]),
        yuzuko_core::ServiceParam::Port(udp),
        yuzuko_core::ServiceParam::Ipv4(vec![std::net::Ipv4Addr::LOCALHOST]),
      ],
    }],
  );
  let response = fetch("https://h3.invalid/", Some(roots));
  assert_eq!(response.status, 200);
  assert_eq!(read_body(&response), b"from-h3");
  response.body.stop();
}

#[test]
fn an_unread_https_body_stops_receiving() {
  let prepared = material();
  let roots = prepared.roots.clone();
  let sent = Arc::new(std::sync::atomic::AtomicUsize::new(0));
  let counter = Arc::clone(&sent);
  let port = spawn_server(move |port_tx| {
    serve_endless_h2(prepared.identity(), counter, port_tx)
  });
  let url = format!("https://127.0.0.1:{port}/");
  let response = fetch(&url, Some(roots));
  assert_eq!(response.status, 200);
  std::thread::sleep(Duration::from_secs(2));
  let queued = response.body.queued();
  let first = sent.load(std::sync::atomic::Ordering::Relaxed);
  std::thread::sleep(Duration::from_millis(500));
  let second = sent.load(std::sync::atomic::Ordering::Relaxed);
  response.body.stop();
  // The producer stops a few chunks ahead of the reader, and then the
  // HTTP/2 flow-control window stops the server.
  assert!(queued <= 9, "{queued} chunks queued");
  assert_eq!(first, second, "the server kept sending");
}

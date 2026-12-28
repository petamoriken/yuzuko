//! `Yuzuko.serve` with `http3: true`, asked by an HTTP/3 client.
#![cfg(all(feature = "http", feature = "tcp"))]

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Once};
use std::time::Duration;

use bytes::{Buf, Bytes};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

mod support;

use support::Scratch;

/// The server must not outlive a test that fails.
struct Server(std::process::Child);

impl Drop for Server {
  fn drop(&mut self) {
    let _ = self.0.kill();
    let _ = self.0.wait();
  }
}

const SCRIPT: &str = r#"const server = Yuzuko.serve(
  {
    port: 0,
    hostname: "127.0.0.1",
    http3: true,
    cert: __CERT__,
    key: __KEY__,
    onListen() {},
  },
  async (request) => {
    const path = new URL(request.url).pathname;
    if (path === "/quit") {
      server.shutdown();
      return new Response(new Uint8Array(8_000_000).fill(98));
    }
    if (path === "/stream") {
      return new Response(ReadableStream.from([
        new TextEncoder().encode("one "),
        new TextEncoder().encode("two"),
      ]));
    }
    if (path === "/hang") {
      console.log("hanging");
      return await new Promise((resolve) => {
        request.signal.addEventListener("abort", () => {
          console.log("aborted");
          resolve(new Response());
        });
      });
    }
    const body = await request.text();
    return new Response(`${request.method} ${path} ${body.length}`, {
      headers: { "x-mark": "yes", "connection": "keep-alive" },
    });
  },
);
const conn = await Yuzuko.connectTls({
  hostname: "localhost",
  port: server.addr.port,
  caCerts: [__CA__],
});
await conn.write(new TextEncoder().encode(
  "GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n",
));
const reply = await new Response(conn.readable).text();
const advertised = `alt-svc: h3=":${server.addr.port}"; ma=86400`;
console.log(reply.toLowerCase().includes(advertised));
console.log(server.addr.port);
await server.finished;
console.log("finished");
"#;

fn install_provider() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
  });
}

struct Material {
  chain: Vec<CertificateDer<'static>>,
  key: PrivateKeyDer<'static>,
  ca_pem: String,
}

fn material() -> Material {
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
  let mut leaf_params =
    rcgen::CertificateParams::new(vec!["localhost".to_string()])
      .expect("leaf params");
  leaf_params.is_ca = rcgen::IsCa::NoCa;
  leaf_params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
  leaf_params.extended_key_usages =
    vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
  leaf_params
    .distinguished_name
    .push(rcgen::DnType::CommonName, "localhost");
  let leaf = leaf_params.signed_by(&leaf_key, &issuer).expect("leaf");
  Material {
    chain: vec![leaf.der().clone(), ca.der().clone()],
    key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
      leaf_key.serialize_der(),
    )),
    ca_pem: ca.pem(),
  }
}

fn pem(label: &str, der: &[u8]) -> String {
  use base64::Engine;
  let body = base64::engine::general_purpose::STANDARD.encode(der);
  let lines: Vec<_> = body
    .as_bytes()
    .chunks(64)
    .map(|line| std::str::from_utf8(line).unwrap())
    .collect();
  format!(
    "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
    lines.join("\n")
  )
}

type Sender = h3::client::SendRequest<h3_quinn::OpenStreams, Bytes>;

async fn ask(
  sender: &mut Sender,
  port: u16,
  method: &str,
  path: &str,
  body: Vec<u8>,
) -> (http::Response<()>, Vec<u8>) {
  let request = http::Request::builder()
    .method(method)
    .uri(format!("https://localhost:{port}{path}"))
    .body(())
    .unwrap();
  let mut stream = sender.send_request(request).await.expect("request");
  if !body.is_empty() {
    stream.send_data(Bytes::from(body)).await.expect("upload");
  }
  stream.finish().await.expect("finish");
  let response = stream.recv_response().await.expect("response");
  let mut content = Vec::new();
  while let Some(mut data) = stream.recv_data().await.expect("body") {
    content.extend_from_slice(&data.copy_to_bytes(data.remaining()));
  }
  (response, content)
}

async fn connect(
  endpoint: &quinn::Endpoint,
  port: u16,
) -> (quinn::Connection, Sender) {
  let connection = endpoint
    .connect(([127, 0, 0, 1], port).into(), "localhost")
    .expect("connect")
    .await
    .expect("handshake");
  let (mut driver, sender) =
    h3::client::new(h3_quinn::Connection::new(connection.clone()))
      .await
      .expect("h3");
  tokio::spawn(async move { driver.wait_idle().await });
  (connection, sender)
}

#[test]
fn serve_answers_http3() {
  let material = material();
  let dir = std::env::temp_dir()
    .join(format!("yuzuko-serve-http3-{}", std::process::id()));
  std::fs::create_dir_all(&dir).unwrap();
  let dir = Scratch::new(dir);
  let chain: String = material
    .chain
    .iter()
    .map(|der| pem("CERTIFICATE", der))
    .collect();
  let key = pem("PRIVATE KEY", material.key.secret_der());
  let json = |text: &str| serde_json::to_string(text).unwrap();
  let script = SCRIPT
    .replace("__CERT__", &json(&chain))
    .replace("__KEY__", &json(&key))
    .replace("__CA__", &json(&material.ca_pem));
  std::fs::write(dir.join("main.ts"), script).unwrap();
  let child = Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(dir.as_path())
    .args(["run", "--allow-net", "--no-prompt", "main.ts"])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .spawn()
    .expect("spawn yuzuko");
  let mut child = Server(child);
  let output = BufReader::new(child.0.stdout.take().unwrap());
  let (lines, received) = std::sync::mpsc::channel();
  std::thread::spawn(move || {
    for line in output.lines().map_while(Result::ok) {
      let _ = lines.send(line);
    }
  });
  let line = |wanted: &str| {
    received
      .recv_timeout(Duration::from_secs(20))
      .unwrap_or_else(|_| panic!("no line for {wanted}"))
  };
  assert_eq!(
    line("alt-svc"),
    "true",
    "the alt-svc of the HTTP/1.1 response"
  );
  let port: u16 = line("port").parse().expect("port");

  let mut roots = rustls::RootCertStore::empty();
  let ca =
    <CertificateDer as rustls::pki_types::pem::PemObject>::from_pem_slice(
      material.ca_pem.as_bytes(),
    )
    .unwrap();
  roots.add(ca).unwrap();
  let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(
    rustls::crypto::aws_lc_rs::default_provider(),
  ))
  .with_protocol_versions(&[&rustls::version::TLS13])
  .unwrap()
  .with_root_certificates(roots)
  .with_no_client_auth();
  tls.alpn_protocols = vec![b"h3".to_vec()];
  let tls = quinn::crypto::rustls::QuicClientConfig::try_from(tls).unwrap();

  let runtime = tokio::runtime::Builder::new_current_thread()
    .enable_all()
    .build()
    .unwrap();
  runtime.block_on(async {
    let mut endpoint =
      quinn::Endpoint::client(([127, 0, 0, 1], 0).into()).unwrap();
    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(tls)));
    let (connection, mut sender) = connect(&endpoint, port).await;

    let (response, body) =
      ask(&mut sender, port, "GET", "/a", Vec::new()).await;
    assert_eq!(response.status(), 200);
    assert_eq!(body, b"GET /a 0");
    let headers = response.headers();
    assert_eq!(headers["x-mark"], "yes");
    assert_eq!(headers["content-length"], "8");
    assert!(headers.contains_key("date"));
    assert!(!headers.contains_key("connection"));

    let upload = vec![b'x'; 2_000_000];
    let (_, body) = ask(&mut sender, port, "POST", "/b", upload).await;
    assert_eq!(body, b"POST /b 2000000");

    let (_, body) = ask(&mut sender, port, "GET", "/stream", Vec::new()).await;
    assert_eq!(body, b"one two");

    let (response, body) =
      ask(&mut sender, port, "HEAD", "/a", Vec::new()).await;
    assert_eq!(response.status(), 200);
    assert!(body.is_empty());

    // A client that leaves aborts the signal of its request.
    let (leaving, mut other) = connect(&endpoint, port).await;
    let request = http::Request::get(format!("https://localhost:{port}/hang"))
      .body(())
      .unwrap();
    let mut stream = other.send_request(request).await.unwrap();
    stream.finish().await.unwrap();
    // Waiting for a line blocks, and this thread sends the request.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(line("hanging"), "hanging");
    leaving.close(quinn::VarInt::from_u32(0x100), b"");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(line("aborted"), "aborted");

    let (_, body) = ask(&mut sender, port, "GET", "/quit", Vec::new()).await;
    // The server shuts down while this response is still on its way.
    assert_eq!(body.len(), 8_000_000);
    connection.closed().await;
  });
  assert_eq!(line("finished"), "finished");
  assert!(child.0.wait().unwrap().success());
}

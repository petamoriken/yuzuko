//! Loopback WebTransport session. The server thread has its own runtime so
//! the V8 pump is not the task that accepts the QUIC connection.
//!
//! The three sessions use the same certificate hash, so they share one QUIC
//! connection. This server demuxes every CONNECT, datagram, and stream on
//! that connection.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use tokio::io::AsyncRead;

use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};

const SCRIPT: &str = r#"
(async () => {
  try {
    const url = "__URL__";
    const hash = new Uint8Array([__HASH__]);
    function assert(condition, message) {
      if (!condition) {
        throw new Error(message);
      }
    }
    let syntax = false;
    try {
      new WebTransport("http://127.0.0.1/");
    } catch (error) {
      syntax = error.name === "SyntaxError";
    }
    assert(syntax, "http scheme");
    let chunks = false;
    try {
      new WebTransport(url, { datagramsReadableType: "chunks" });
    } catch (error) {
      chunks = error instanceof TypeError;
    }
    assert(chunks, "chunks");
    let protocols = false;
    try {
      new WebTransport(url, { protocols: ["a"] });
    } catch (error) {
      protocols = error.name === "NotSupportedError";
    }
    assert(protocols, "protocols");
    let congestion = false;
    try {
      new WebTransport(url, { congestionControl: "nope" });
    } catch (error) {
      congestion = error instanceof TypeError;
    }
    assert(congestion, "congestion");
    const failed = new WebTransportError("boom", {
      source: "session",
      streamErrorCode: 9,
    });
    assert(failed.name === "WebTransportError", "error name");
    assert(failed instanceof DOMException, "instanceof");
    assert(failed.source === "session", "source");
    assert(failed.streamErrorCode === 9, "streamErrorCode");
    assert(failed.code === 0, "code");
    assert(failed.message === "boom", "message");
    const plain = new WebTransportError("x");
    assert(plain.source === "stream", "default source");
    assert(plain.streamErrorCode === null, "default streamErrorCode");

    const hashes = [{ algorithm: "sha-256", value: hash }];
    const transport = new WebTransport(url, {
      serverCertificateHashes: hashes,
    });
    const bytes = new WebTransport(url, {
      datagramsReadableType: "bytes",
      serverCertificateHashes: hashes,
    });
    const views = new WebTransport(url, {
      datagramsReadableType: "bytes",
      serverCertificateHashes: hashes,
    });
    assert(transport.reliability === "pending", "pending");
    assert(transport.congestionControl === "default", "congestionControl");
    let defaultByob = false;
    try {
      transport.datagrams.readable.getReader({ mode: "byob" });
    } catch (error) {
      defaultByob = error instanceof TypeError;
    }
    assert(defaultByob, "default byob");
    await Promise.all([transport.ready, bytes.ready, views.ready]);
    assert(transport.reliability === "supports-unreliable", "unreliable");

    const datagram = (async () => {
      const writer = transport.datagrams.writable.getWriter();
      const reader = transport.datagrams.readable.getReader();
      const payload = new Uint8Array([1, 2, 3, 4]);
      const written = writer.write(payload);
      const chunk = await reader.read();
      assert(chunk.done === false, "datagram done");
      assert(chunk.value instanceof Uint8Array, "datagram type");
      assert(
        chunk.value.length === 4 &&
          chunk.value[0] === 1 &&
          chunk.value[3] === 4,
        "datagram bytes",
      );
      await written;
    })();
    const bytesRead = (async () => {
      const writer = bytes.datagrams.writable.getWriter();
      const defaults = bytes.datagrams.readable.getReader();
      const sent = writer.write(new Uint8Array([4]));
      const chunk = await defaults.read();
      assert(chunk.done === false, "bytes default done");
      assert(
        chunk.value.length === 1 && chunk.value[0] === 4,
        "bytes default",
      );
      await sent;
      defaults.releaseLock();
      const reader = bytes.datagrams.readable.getReader({ mode: "byob" });
      const byobSent = writer.write(new Uint8Array([5, 6, 7, 8, 9]));
      const byob = await reader.read(new Uint8Array(new ArrayBuffer(16)));
      assert(byob.done === false, "byob done");
      assert(byob.value.byteLength === 5, "byob length " + byob.value.byteLength);
      assert(byob.value[0] === 5 && byob.value[4] === 9, "byob bytes");
      await byobSent;
      const short = reader.read(new Uint8Array(new ArrayBuffer(1)));
      const shortSent = writer.write(new Uint8Array(10));
      let shortName = "";
      try {
        await short;
      } catch (error) {
        shortName = error.name;
      }
      assert(shortName === "RangeError", "short byob " + shortName);
      await shortSent;
    })();
    const viewRead = (async () => {
      const writer = views.datagrams.writable.getWriter();
      const reader = views.datagrams.readable.getReader({ mode: "byob" });
      const pending = reader.read(new DataView(new ArrayBuffer(32)));
      const sent = writer.write(new Uint8Array([1, 2, 3, 4]));
      let name = "";
      try {
        await pending;
      } catch (error) {
        name = error.name;
      }
      assert(name === "TypeError", "dataview " + name);
      await sent;
    })();
    const stream = (async () => {
      const pair = await transport.createBidirectionalStream();
      const writer = pair.writable.getWriter();
      const reader = pair.readable.getReader({ mode: "byob" });
      const payload = new Uint8Array([9, 8, 7]);
      const written = writer.write(payload);
      await writer.close();
      await written;
      const got = [];
      while (got.length < 3) {
        const chunk = await reader.read(new Uint8Array(new ArrayBuffer(1)));
        assert(chunk.done === false, "stream done early");
        assert(
          chunk.value.byteLength === 1,
          "stream split " + chunk.value.byteLength,
        );
        got.push(chunk.value[0]);
      }
      assert(got.join(",") === "9,8,7", "stream bytes " + got);
    })();
    await Promise.all([datagram, bytesRead, viewRead, stream]);
    bytes.close();
    views.close();
    transport.close({ closeCode: 7, reason: "bye" });
    const info = await transport.closed;
    assert(info.closeCode === 7, "closeCode " + info.closeCode);
    assert(info.reason === "bye", "reason " + info.reason);
    await bytes.closed;
    await views.closed;
    globalThis.done = "ok";
  } catch (error) {
    globalThis.done = error && error.stack ? String(error.stack) : String(error);
  }
})();
"#;

#[test]
fn session_echoes_datagram_and_stream() {
  let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
  let (port, hash) = start_server();
  let url = format!("https://127.0.0.1:{port}/");
  let listed = hash
    .iter()
    .map(|byte| byte.to_string())
    .collect::<Vec<_>>()
    .join(",");
  let script = SCRIPT.replace("__URL__", &url).replace("__HASH__", &listed);
  yuzuko_dom::register();
  yuzuko_winter::register();
  let run = yuzuko_core::run_classic_scripts(
    &[script],
    "done",
    Duration::from_secs(15),
    None,
    None,
  )
  .expect("runtime");
  if let Some(error) = &run.error {
    panic!("{error}");
  }
  let value = run.value.unwrap_or_else(|| "missing done".to_string());
  assert_eq!(value, "ok");
}

fn start_server() -> (u16, [u8; 32]) {
  let key = rcgen::KeyPair::generate().expect("key");
  let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_string()])
    .expect("params");
  params.is_ca = rcgen::IsCa::NoCa;
  params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
  params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
  let cert = params.self_signed(&key).expect("cert");
  let der = cert.der().clone();
  let digest = Sha256::digest(der.as_ref());
  let mut hash = [0u8; 32];
  hash.copy_from_slice(&digest);
  let chain = vec![der];
  let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
  let (port_tx, port_rx) = mpsc::channel();
  std::thread::spawn(move || {
    let runtime = tokio::runtime::Builder::new_current_thread()
      .enable_all()
      .build()
      .expect("runtime");
    runtime.block_on(async move {
      let _ = tokio::time::timeout(
        Duration::from_secs(20),
        serve(chain, key, port_tx),
      )
      .await;
    });
  });
  let port = port_rx
    .recv_timeout(Duration::from_secs(5))
    .expect("server port");
  (port, hash)
}

async fn serve(
  chain: Vec<rustls::pki_types::CertificateDer<'static>>,
  key: PrivateKeyDer<'static>,
  port_tx: mpsc::Sender<u16>,
) {
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let mut config = rustls::ServerConfig::builder_with_provider(provider)
    .with_protocol_versions(&[&rustls::version::TLS13])
    .expect("tls versions")
    .with_no_client_auth()
    .with_single_cert(chain, key)
    .expect("certificate");
  config.alpn_protocols = vec![b"h3".to_vec()];
  let quic =
    web_transport_quinn::quinn::crypto::rustls::QuicServerConfig::try_from(
      config,
    )
    .expect("quic config");
  let mut server = web_transport_quinn::quinn::ServerConfig::with_crypto(
    std::sync::Arc::new(quic),
  );
  let mut transport = web_transport_quinn::quinn::TransportConfig::default();
  transport.datagram_receive_buffer_size(Some(1024 * 1024));
  transport.datagram_send_buffer_size(1024 * 1024);
  server.transport_config(std::sync::Arc::new(transport));
  let endpoint = web_transport_quinn::quinn::Endpoint::server(
    server,
    std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
  )
  .expect("endpoint");
  port_tx
    .send(endpoint.local_addr().expect("local addr").port())
    .expect("port");
  let mut tasks = Vec::new();
  let mut first = true;
  loop {
    let wait = if first {
      Duration::from_secs(15)
    } else {
      Duration::from_secs(2)
    };
    first = false;
    let accepted = tokio::time::timeout(wait, endpoint.accept()).await;
    let Ok(Some(incoming)) = accepted else {
      break;
    };
    tasks.push(tokio::spawn(async move {
      if let Ok(connection) = incoming.await {
        serve_connection(connection).await;
      }
    }));
  }
  for task in tasks {
    let _ = task.await;
  }
}

async fn serve_connection(conn: web_transport_quinn::quinn::Connection) {
  let mut settings = web_transport_quinn::proto::Settings::default();
  settings.enable_webtransport(16);
  let mut control = match conn.open_uni().await {
    Ok(control) => control,
    Err(_) => return,
  };
  if settings.write(&mut control).await.is_err() {
    return;
  }
  loop {
    let mut uni = match conn.accept_uni().await {
      Ok(uni) => uni,
      Err(_) => return,
    };
    match web_transport_quinn::proto::Settings::read(&mut uni).await {
      Ok(_) => break,
      Err(web_transport_quinn::proto::SettingsError::UnexpectedStreamType(
        _,
      )) => {}
      Err(_) => return,
    }
  }
  let echoed = conn.clone();
  let datagrams = tokio::spawn(async move {
    loop {
      let Ok(bytes) = echoed.read_datagram().await else {
        return;
      };
      if echoed.send_datagram(bytes).is_err() {
        return;
      }
    }
  });
  // CONNECT streams stay open so the sessions are not reset.
  let mut sessions = vec![control];
  loop {
    let accepted =
      tokio::time::timeout(Duration::from_secs(12), conn.accept_bi()).await;
    let Ok(Ok((mut send, mut recv))) = accepted else {
      break;
    };
    let Ok(kind) = web_transport_quinn::proto::VarInt::read(&mut recv).await
    else {
      continue;
    };
    if kind.into_inner() == 0x01 {
      let mut prefix = Vec::new();
      kind.encode(&mut prefix);
      let mut replay = Replay {
        prefix: bytes::Bytes::from(prefix),
        inner: recv,
      };
      if web_transport_quinn::proto::ConnectRequest::read(&mut replay)
        .await
        .is_err()
      {
        continue;
      }
      let response = web_transport_quinn::proto::ConnectResponse::new(
        web_transport_quinn::http::StatusCode::OK,
      );
      if response.write(&mut send).await.is_err() {
        continue;
      }
      sessions.push(send);
      hold_recv(replay.inner);
      continue;
    }
    if kind.into_inner() == 0x41 {
      if web_transport_quinn::proto::VarInt::read(&mut recv)
        .await
        .is_err()
      {
        continue;
      }
      tokio::spawn(echo_stream(send, recv));
    }
  }
  datagrams.abort();
}

fn hold_recv(recv: web_transport_quinn::quinn::RecvStream) {
  tokio::spawn(async move {
    let mut recv = recv;
    let mut buf = [0u8; 1024];
    loop {
      match recv.read(&mut buf).await {
        Ok(Some(_)) => {}
        _ => return,
      }
    }
  });
}

async fn echo_stream(
  mut send: web_transport_quinn::quinn::SendStream,
  mut recv: web_transport_quinn::quinn::RecvStream,
) {
  let mut collected = Vec::new();
  let mut buf = [0u8; 2048];
  loop {
    match recv.read(&mut buf).await {
      Ok(Some(read)) if read > 0 => collected.extend_from_slice(&buf[..read]),
      Ok(Some(_)) => {}
      Ok(None) => break,
      Err(_) => return,
    }
  }
  if send.write_all(&collected).await.is_err() {
    return;
  }
  let _ = send.finish();
}

struct Replay<S> {
  prefix: bytes::Bytes,
  inner: S,
}

impl<S: AsyncRead + Unpin> AsyncRead for Replay<S> {
  fn poll_read(
    self: std::pin::Pin<&mut Self>,
    cx: &mut std::task::Context<'_>,
    buf: &mut tokio::io::ReadBuf<'_>,
  ) -> std::task::Poll<std::io::Result<()>> {
    let this = self.get_mut();
    if !this.prefix.is_empty() {
      let size = buf.remaining().min(this.prefix.len());
      buf.put_slice(&this.prefix[..size]);
      let _ = this.prefix.split_to(size);
      return std::task::Poll::Ready(Ok(()));
    }
    std::pin::Pin::new(&mut this.inner).poll_read(cx, buf)
  }
}

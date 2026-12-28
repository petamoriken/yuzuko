//! The HTTP/3 side of `serve`: QUIC on the port the TCP listener has.

use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use bytes::{Buf, Bytes};
use h3::server::{RequestResolver, RequestStream};
use h3_quinn::{RecvStream, SendStream};
use hyper::header::{self, HeaderMap, HeaderValue};
use hyper::{Method, StatusCode};
use yuzuko_core::op::OpError;

use super::{
  Content, Credentials, Head, KEY, Outgoing, Shared, hand_over, server_config,
  stopped,
};
use crate::http::{BodyNote, HttpBody};

/// How long a request has to send its head.
const HEAD_WAIT: Duration = Duration::from_secs(30);
/// The largest header section a request may have.
const HEAD_LIMIT: u64 = 64 * 1024;
/// How long a connection that is closing may still be sending.
const DRAIN_WAIT: Duration = Duration::from_secs(30);

pub(super) fn config(
  credentials: &Credentials,
) -> Result<quinn::ServerConfig, OpError> {
  let tls = server_config(credentials, &[&rustls::version::TLS13], &["h3"])?;
  let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)
    .map_err(|_| OpError::type_(KEY))?;
  Ok(quinn::ServerConfig::with_crypto(Arc::new(crypto)))
}

/// The caller has entered the runtime that drives the endpoint.
pub(super) fn endpoint(
  socket: UdpSocket,
  config: quinn::ServerConfig,
) -> io::Result<quinn::Endpoint> {
  quinn::Endpoint::new(
    quinn::EndpointConfig::default(),
    Some(config),
    socket,
    Arc::new(quinn::TokioRuntime),
  )
}

pub(super) async fn accept(shared: Arc<Shared>, endpoint: quinn::Endpoint) {
  let mut stop = shared.stop.subscribe();
  let mut connections = tokio::task::JoinSet::new();
  let local = endpoint.local_addr().ok();
  loop {
    tokio::select! {
      biased;
      _ = stopped(&mut stop) => break,
      Some(_) = connections.join_next() => {}
      incoming = endpoint.accept() => {
        let (Some(incoming), Some(local)) = (incoming, local) else {
          break;
        };
        connections.spawn(connection(Arc::clone(&shared), incoming, local));
      }
    }
  }
  // Each connection finishes the requests it has, and refuses new ones.
  endpoint.set_server_config(None);
  while connections.join_next().await.is_some() {}
  endpoint.wait_idle().await;
}

async fn connection(
  shared: Arc<Shared>,
  incoming: quinn::Incoming,
  local: SocketAddr,
) {
  let mut stop = shared.stop.subscribe();
  let quic = tokio::select! {
    quic = incoming => quic,
    _ = stopped(&mut stop) => return,
  };
  let Ok(quic) = quic else {
    return;
  };
  let local = quic
    .local_ip()
    .map_or(local, |ip| SocketAddr::new(ip, local.port()));
  let mut builder = h3::server::builder();
  builder.max_field_section_size(HEAD_LIMIT);
  let built = builder
    .build::<_, Bytes>(h3_quinn::Connection::new(quic.clone()))
    .await;
  let Ok(mut h3) = built else {
    return;
  };
  let mut requests = tokio::task::JoinSet::new();
  let mut closing = false;
  loop {
    tokio::select! {
      _ = stopped(&mut stop), if !closing => {
        closing = true;
        let _ = h3.shutdown(0).await;
      }
      Some(_) = requests.join_next() => {}
      accepted = h3.accept() => match accepted {
        Ok(Some(resolver)) => {
          requests.spawn(request(
            Arc::clone(&shared),
            resolver,
            quic.clone(),
            local,
          ));
        }
        _ => break,
      }
    }
    if closing && requests.is_empty() {
      break;
    }
  }
  while requests.join_next().await.is_some() {}
  delivered(&quic).await;
  quic.close(quinn::VarInt::from_u32(0x100), b"");
}

/// Waits for what was written to reach the client, since closing discards
/// it. QUIC sends again what is not acknowledged, so a connection that has
/// stopped sending has nothing left.
async fn delivered(quic: &quinn::Connection) {
  let until = tokio::time::Instant::now() + DRAIN_WAIT;
  while tokio::time::Instant::now() < until {
    let sent = quic.stats().udp_tx.bytes;
    let quiet = (quic.rtt() * 4).max(Duration::from_millis(100));
    tokio::select! {
      _ = quic.closed() => return,
      _ = tokio::time::sleep(quiet) => {}
    }
    if quic.stats().udp_tx.bytes == sent {
      return;
    }
  }
}

async fn request(
  shared: Arc<Shared>,
  resolver: RequestResolver<h3_quinn::Connection, Bytes>,
  quic: quinn::Connection,
  local: SocketAddr,
) {
  let resolved =
    tokio::time::timeout(HEAD_WAIT, resolver.resolve_request()).await;
  let Ok(Ok((request, stream))) = resolved else {
    return;
  };
  let (parts, ()) = request.into_parts();
  let (send, receive) = stream.split();
  let body = HttpBody::new(Arc::new(AtomicBool::new(false)));
  let forward = tokio::spawn(forward_body(receive, body.clone()));
  let head = parts.method == Method::HEAD;
  let exchange = Head {
    parts,
    body: Some(body),
    upgrade: None,
    remote: quic.remote_address(),
    local,
  };
  tokio::select! {
    _ = answer(&shared, exchange, head, send) => {}
    // Dropping `answer` reports that the client left.
    _ = quic.closed() => {}
  }
  // The rest of a body nobody can read any more is refused.
  if forward.is_finished() {
    let _ = forward.await;
  } else {
    forward.abort();
  }
}

async fn forward_body(
  mut receive: RequestStream<RecvStream, Bytes>,
  body: HttpBody,
) {
  loop {
    if !body.wait_room().await {
      receive.stop_sending(h3::error::Code::H3_NO_ERROR);
      return;
    }
    match receive.recv_data().await {
      Ok(Some(mut data)) => {
        body.emit(BodyNote::Chunk(
          data.copy_to_bytes(data.remaining()).to_vec(),
        ));
      }
      Ok(None) => return body.emit(BodyNote::End),
      Err(_) => {
        return body
          .emit(BodyNote::Failed(String::from("The request was cut short.")));
      }
    }
  }
}

/// The fields HTTP/3 forbids, which HTTP/1.1 uses to manage a connection.
fn strip_connection_fields(headers: &mut HeaderMap) {
  for name in [
    header::CONNECTION,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
    header::TE,
    header::TRAILER,
  ] {
    headers.remove(name);
  }
  headers.remove("keep-alive");
  headers.remove("proxy-connection");
}

async fn answer(
  shared: &Shared,
  exchange: Head,
  head: bool,
  mut send: RequestStream<SendStream<Bytes>, Bytes>,
) {
  let (response, mut ending) = hand_over(shared, exchange).await;
  let (mut parts, body) = response.into_parts();
  strip_connection_fields(&mut parts.headers);
  let bodyless = head
    || parts.status == StatusCode::NO_CONTENT
    || parts.status == StatusCode::NOT_MODIFIED;
  if !parts.headers.contains_key(header::DATE)
    && let Ok(date) = HeaderValue::from_str(&httpdate::fmt_http_date(
      std::time::SystemTime::now(),
    ))
  {
    parts.headers.insert(header::DATE, date);
  }
  let Outgoing {
    content, announced, ..
  } = body;
  if !bodyless
    && let Content::Full(bytes) = &content
    && !parts.headers.contains_key(header::CONTENT_LENGTH)
  {
    let length = bytes.as_ref().map_or(0, Bytes::len);
    parts.headers.insert(header::CONTENT_LENGTH, length.into());
  }
  let mut response = hyper::Response::new(());
  *response.status_mut() = parts.status;
  *response.headers_mut() = parts.headers;
  if send.send_response(response).await.is_err() {
    return;
  }
  let sent = match content {
    _ if bodyless => true,
    Content::Full(None) => true,
    Content::Full(Some(bytes)) => send.send_data(bytes).await.is_ok(),
    Content::Chunks(mut chunks) => {
      let mut left = announced;
      loop {
        let Some(chunk) = chunks.recv().await else {
          break true;
        };
        let Ok(mut chunk) = chunk else {
          send.stop_stream(h3::error::Code::H3_INTERNAL_ERROR);
          break false;
        };
        // A body may not outrun the `content-length` it announced.
        if let Some(left) = left.as_mut() {
          chunk.truncate(usize::try_from(*left).unwrap_or(usize::MAX));
          *left -= chunk.len() as u64;
        }
        if !chunk.is_empty() && send.send_data(chunk).await.is_err() {
          break false;
        }
        if left == Some(0) {
          break true;
        }
      }
    }
  };
  ending.complete = sent && send.finish().await.is_ok();
}

//! OTLP HTTP/1.1. This client does not use `fetch` and does not check net.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, Stream};
use url::Url;

use crate::config::VERSION;

pub fn post(
  endpoint: &str,
  content_type: &str,
  headers: &[(String, String)],
  body: &[u8],
  timeout: Duration,
) -> Result<(), String> {
  let url =
    Url::parse(endpoint).map_err(|_| format!("bad endpoint {endpoint}"))?;
  let host = url
    .host_str()
    .ok_or_else(|| format!("bad endpoint {endpoint}"))?
    .to_string();
  let port = url
    .port_or_known_default()
    .ok_or_else(|| format!("bad endpoint {endpoint}"))?;
  let addrs = resolve(&host, port)?;
  let mut stream = connect(&addrs, timeout)?;
  stream
    .set_read_timeout(Some(timeout))
    .map_err(|error| error.to_string())?;
  stream
    .set_write_timeout(Some(timeout))
    .map_err(|error| error.to_string())?;
  let request =
    build_request(&url, &host_header(&url), content_type, headers, body);
  if url.scheme() == "https" {
    let name = ServerName::try_from(host)
      .map_err(|_| format!("bad endpoint {endpoint}"))?;
    let config = tls_config()?;
    let mut conn =
      ClientConnection::new(config, name).map_err(|error| error.to_string())?;
    let mut tls = Stream::new(&mut conn, &mut stream);
    tls.write_all(&request).map_err(|error| error.to_string())?;
    read_status(&mut tls)
  } else {
    stream
      .write_all(&request)
      .map_err(|error| error.to_string())?;
    read_status(&mut stream)
  }
}

fn build_request(
  url: &Url,
  host: &str,
  content_type: &str,
  headers: &[(String, String)],
  body: &[u8],
) -> Vec<u8> {
  let path = match url.query() {
    Some(query) => format!("{}?{query}", url.path()),
    None => {
      let path = url.path();
      if path.is_empty() {
        "/".to_string()
      } else {
        path.to_string()
      }
    }
  };
  let mut head = format!(
    "POST {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: yuzuko/{VERSION}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
    body.len()
  );
  for (key, value) in headers {
    head.push_str(key);
    head.push_str(": ");
    head.push_str(value);
    head.push_str("\r\n");
  }
  head.push_str("\r\n");
  let mut bytes = head.into_bytes();
  bytes.extend_from_slice(body);
  bytes
}

fn host_header(url: &Url) -> String {
  let host = match url.host() {
    Some(url::Host::Ipv6(ip)) => format!("[{ip}]"),
    Some(_) => url.host_str().unwrap_or("localhost").to_string(),
    None => "localhost".to_string(),
  };
  match url.port() {
    Some(port) => format!("{host}:{port}"),
    None => host,
  }
}

fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
  let addrs: Vec<SocketAddr> = (host, port)
    .to_socket_addrs()
    .map_err(|error| error.to_string())?
    .collect();
  if addrs.is_empty() {
    return Err(format!("no address for {host}"));
  }
  Ok(addrs)
}

/// Connects to the first address that accepts, in resolver order. Windows
/// resolves `localhost` to `::1` before `127.0.0.1`, and a collector often
/// listens on IPv4 only, so the first address alone is not enough.
fn connect(
  addrs: &[SocketAddr],
  timeout: Duration,
) -> Result<TcpStream, String> {
  let mut last = None;
  for addr in addrs {
    match TcpStream::connect_timeout(addr, timeout) {
      Ok(stream) => return Ok(stream),
      Err(error) => last = Some(error),
    }
  }
  Err(last.map_or_else(|| "no address".to_string(), |error| error.to_string()))
}

fn read_status(stream: &mut impl Read) -> Result<(), String> {
  let mut buf = Vec::new();
  let mut chunk = [0; 1024];
  loop {
    if let Some(status) = status_of(&buf) {
      return if (200..300).contains(&status) {
        Ok(())
      } else {
        Err(format!("HTTP {status}"))
      };
    }
    match stream.read(&mut chunk) {
      Ok(0) => {
        return status_of(&buf)
          .filter(|status| (200..300).contains(status))
          .map(|_| ())
          .ok_or_else(|| "the export connection closed".to_string());
      }
      Ok(count) => buf.extend_from_slice(&chunk[..count]),
      Err(error) => {
        if let Some(status) = status_of(&buf)
          && (200..300).contains(&status)
        {
          return Ok(());
        }
        return Err(error.to_string());
      }
    }
  }
}

fn status_of(buf: &[u8]) -> Option<u16> {
  let end = buf.windows(4).position(|window| window == b"\r\n\r\n")?;
  let text = std::str::from_utf8(&buf[..end]).ok()?;
  let line = text.lines().next()?;
  line.split_whitespace().nth(1)?.parse().ok()
}

fn tls_config() -> Result<Arc<ClientConfig>, String> {
  static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
  if let Some(config) = CONFIG.get() {
    return Ok(Arc::clone(config));
  }
  let mut roots = RootCertStore::empty();
  roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
  // rustls 0.23.48 deprecates the *ring* provider. It has no post-quantum
  // key exchange, and this runtime still uses it.
  #[allow(deprecated)]
  let provider = Arc::new(rustls::crypto::ring::default_provider());
  let config = ClientConfig::builder_with_provider(provider)
    .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
    .map_err(|error| error.to_string())?
    .with_root_certificates(roots)
    .with_no_client_auth();
  let config = Arc::new(config);
  let _ = CONFIG.set(Arc::clone(&config));
  Ok(config)
}

#[cfg(test)]
mod tests {
  use std::net::{SocketAddr, TcpListener};
  use std::time::Duration;

  #[test]
  fn connect_tries_the_next_address_after_a_refusal() {
    let refused = {
      let listener = TcpListener::bind("127.0.0.1:0").unwrap();
      listener.local_addr().unwrap()
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let open: SocketAddr = listener.local_addr().unwrap();
    let stream = super::connect(&[refused, open], Duration::from_secs(5))
      .expect("the second address accepts");
    assert_eq!(stream.peer_addr().unwrap(), open);
    assert!(super::connect(&[refused], Duration::from_secs(5)).is_err());
  }
}

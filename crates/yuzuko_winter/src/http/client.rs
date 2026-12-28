//! HTTP client for `fetch`, `XMLHttpRequest`, and `EventSource`.
//!
//! Redirects are followed here. The worker thread never touches V8.
//! The fetch promise resolves when the response headers arrive. A side
//! thread keeps the body connection open and forwards chunks until the
//! caller sets `cancel`, which drops the socket.

#[path = "h3.rs"]
mod h3;
#[path = "net_guard.rs"]
mod net_guard;
#[path = "pool.rs"]
mod pool;

use pool::Connection;

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use http_body_util::BodyExt;
use hyper::Uri;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tower_service::Service;

pub struct HttpResponse {
  pub status: u16,
  pub status_text: String,
  pub url: String,
  pub redirected: bool,
  pub headers: Vec<(String, String)>,
  pub body: HttpBody,
  pub null_body: bool,
  /// The body is decoded from the `Content-Encoding` in `headers`.
  pub decoded: bool,
  /// `http/1.0`, `http/1.1`, `h2`, `h3`, or empty when the exchange has none.
  pub protocol: String,
  /// `Content-Length` before content decoding, when the header agrees.
  pub encoded_body_size: Option<u64>,
}

pub enum BodyNote {
  Chunk(Vec<u8>),
  End,
  Failed(String),
}

type BodyWake = Arc<dyn Fn() + Send + Sync>;

/// Unread chunks a body producer may queue before it waits.
const BODY_NOTES_AHEAD: usize = 8;

static NEXT_BODY: AtomicU64 = AtomicU64::new(1);

pub struct HttpBody {
  id: u64,
  notes: Arc<Mutex<VecDeque<BodyNote>>>,
  wake: Arc<Mutex<Option<BodyWake>>>,
  cancel: Arc<AtomicBool>,
  ready: Arc<Condvar>,
}

impl HttpBody {
  pub(super) fn new(cancel: Arc<AtomicBool>) -> Self {
    Self {
      id: NEXT_BODY.fetch_add(1, Ordering::Relaxed),
      notes: Arc::new(Mutex::new(VecDeque::new())),
      wake: Arc::new(Mutex::new(None)),
      cancel,
      ready: Arc::new(Condvar::new()),
    }
  }

  pub fn id(&self) -> u64 {
    self.id
  }

  pub fn poll(&self) -> Option<BodyNote> {
    self.notes.lock().expect("http body").pop_front()
  }

  /// Blocks until a note is queued, `stop` runs, or `timeout` elapses.
  pub fn wait_note(&self, timeout: Duration) -> Option<BodyNote> {
    let mut notes = self.notes.lock().expect("http body");
    let deadline = std::time::Instant::now() + timeout;
    loop {
      if let Some(note) = notes.pop_front() {
        return Some(note);
      }
      if self.cancel.load(Ordering::Relaxed) {
        return None;
      }
      let now = std::time::Instant::now();
      if now >= deadline {
        return None;
      }
      let (guard, _) = self
        .ready
        .wait_timeout(notes, deadline.saturating_duration_since(now))
        .expect("http body");
      notes = guard;
    }
  }

  pub(crate) fn queued(&self) -> usize {
    self.notes.lock().expect("http body").len()
  }

  /// Waits while more than `BODY_NOTES_AHEAD` notes are unread. Returns
  /// `false` when the body was stopped or the fetch aborted.
  pub(super) async fn wait_room(&self) -> bool {
    while self.queued() > BODY_NOTES_AHEAD {
      if self.cancel.load(Ordering::Relaxed) {
        return false;
      }
      tokio::time::sleep(Duration::from_millis(5)).await;
    }
    !self.cancel.load(Ordering::Relaxed)
  }

  /// Calls `wake` from the body thread when a note is waiting.
  ///
  /// If notes are already queued, `wake` runs on this thread.
  pub fn listen(&self, wake: BodyWake) {
    *self.wake.lock().expect("http body wake") = Some(Arc::clone(&wake));
    if !self.notes.lock().expect("http body").is_empty() {
      wake();
    }
  }

  pub fn stop(&self) {
    self.cancel.store(true, Ordering::Relaxed);
    self.ready.notify_all();
  }
}

impl Clone for HttpBody {
  fn clone(&self) -> Self {
    Self {
      id: self.id,
      notes: Arc::clone(&self.notes),
      wake: Arc::clone(&self.wake),
      cancel: Arc::clone(&self.cancel),
      ready: Arc::clone(&self.ready),
    }
  }
}

impl HttpBody {
  pub(super) fn emit(&self, note: BodyNote) {
    self.notes.lock().expect("http body").push_back(note);
    self.ready.notify_all();
    let wake = self.wake.lock().expect("http body wake").clone();
    if let Some(wake) = wake {
      wake();
    }
  }
}

pub enum HttpFailure {
  Abort,
  Type(String),
  Network(String),
  /// A permission check rejected this URL. `name` is a DOMException name.
  Denied {
    name: String,
    message: String,
  },
}

pub fn perform(
  method: String,
  url: String,
  headers: Vec<(String, String)>,
  body: Vec<u8>,
  redirect: String,
  cancel: Arc<AtomicBool>,
) -> Result<HttpResponse, HttpFailure> {
  drive(method, url, headers, body, redirect, cancel, None)
}

/// Blocking GET. `importScripts` needs the status, headers, and body before
/// it returns.
type Fetched = (u16, Vec<(String, String)>, Vec<u8>);

pub fn read_get(url: &str) -> Result<Fetched, HttpFailure> {
  let cancel = Arc::new(AtomicBool::new(false));
  let response = perform(
    "GET".to_string(),
    url.to_string(),
    Vec::new(),
    Vec::new(),
    "follow".to_string(),
    Arc::clone(&cancel),
  )?;
  let collected = collect_notes(&response.body);
  let body = collected.map_err(HttpFailure::Network)?;
  Ok((response.status, response.headers, body))
}

fn collect_notes(body: &HttpBody) -> Result<Vec<u8>, String> {
  let mut output = Vec::new();
  loop {
    match body.wait_note(Duration::from_secs(15)) {
      Some(BodyNote::Chunk(bytes)) => {
        // `importScripts` keeps the whole body. The same ceiling as the
        // buffered HTTP/1 reader stops a server from filling memory.
        let next = output.len().saturating_add(bytes.len());
        if next > BUFFERED_BODY_LIMIT {
          return Err("The response body is too large".to_string());
        }
        output.extend(bytes);
      }
      Some(BodyNote::End) => return Ok(output),
      Some(BodyNote::Failed(message)) => return Err(message),
      None => {
        return Err("The response timed out".to_string());
      }
    }
  }
}

/// Holds back a response until its whole body is known to match `metadata`.
pub(crate) fn verified(
  mut response: HttpResponse,
  metadata: &str,
) -> Result<HttpResponse, HttpFailure> {
  if metadata.is_empty() {
    return Ok(response);
  }
  let collected = collect_notes(&response.body);
  let bytes = collected.map_err(HttpFailure::Network)?;
  if !super::integrity::matches(metadata, &bytes) {
    return Err(HttpFailure::Type(
      "The response does not match the integrity metadata".to_string(),
    ));
  }
  let body = HttpBody::new(Arc::new(AtomicBool::new(false)));
  if !bytes.is_empty() {
    body.emit(BodyNote::Chunk(bytes));
  }
  body.emit(BodyNote::End);
  response.body = body;
  Ok(response)
}

#[cfg(test)]
pub(crate) fn perform_with_roots(
  method: String,
  url: String,
  headers: Vec<(String, String)>,
  body: Vec<u8>,
  redirect: String,
  cancel: Arc<AtomicBool>,
  roots: rustls::RootCertStore,
) -> Result<HttpResponse, HttpFailure> {
  drive(
    method,
    url,
    headers,
    body,
    redirect,
    cancel,
    Some(Arc::new(roots)),
  )
}

fn drive(
  method: String,
  url: String,
  headers: Vec<(String, String)>,
  body: Vec<u8>,
  redirect: String,
  cancel: Arc<AtomicBool>,
  roots: Option<Arc<rustls::RootCertStore>>,
) -> Result<HttpResponse, HttpFailure> {
  let headers = combine_request_headers(headers);
  let (sender, receiver) = std::sync::mpsc::channel();
  // Set when the caller stops waiting for the headers. Dropping the exchange
  // then closes its connection.
  let abandoned = Arc::new(AtomicBool::new(false));
  let gave_up = Arc::clone(&abandoned);
  let caller_cancel = Arc::clone(&cancel);
  std::thread::spawn(move || {
    let runtime = match pool::runtime() {
      Ok(runtime) => runtime,
      Err(error) => {
        let _ = sender.send(Err(HttpFailure::Network(error)));
        return;
      }
    };
    let outcome = runtime.block_on(async {
      let exchange = exchange(
        method,
        url,
        headers,
        body,
        redirect,
        cancel,
        sender.clone(),
        roots,
      );
      tokio::select! {
        outcome = exchange => outcome,
        () = until_set(&gave_up) => Err(HttpFailure::Abort),
      }
    });
    if let Err(error) = outcome {
      let _ = sender.send(Err(error));
    }
  });
  // A read of the headers does not watch `cancel`, so this thread does.
  loop {
    match receiver.recv_timeout(Duration::from_millis(10)) {
      Ok(response) => return response,
      Err(RecvTimeoutError::Timeout) => {
        if caller_cancel.load(Ordering::Relaxed) {
          abandoned.store(true, Ordering::Relaxed);
          return Err(HttpFailure::Abort);
        }
      }
      Err(RecvTimeoutError::Disconnected) => {
        return Err(HttpFailure::Network("The connection failed".to_string()));
      }
    }
  }
}

async fn until_set(flag: &AtomicBool) {
  while !flag.load(Ordering::Relaxed) {
    tokio::time::sleep(Duration::from_millis(10)).await;
  }
}

#[allow(clippy::too_many_arguments)]
async fn exchange(
  mut method: String,
  mut url: String,
  mut headers: Vec<(String, String)>,
  mut body: Vec<u8>,
  redirect: String,
  cancel: Arc<AtomicBool>,
  sender: std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
  roots: Option<Arc<rustls::RootCertStore>>,
) -> Result<(), HttpFailure> {
  let mut redirected = false;
  let mut redirects = 0u32;
  if url.starts_with("http://")
    && exchange_http1(
      &mut method,
      &mut url,
      &mut headers,
      &mut body,
      &redirect,
      &mut redirected,
      &mut redirects,
      &cancel,
      &sender,
    )
    .await?
  {
    return Ok(());
  }
  super::install_tls();
  let client = pool::client(roots.clone());
  loop {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    if header_values_need_raw(&headers) {
      let raw = raw_http1(&method, &url, &headers, &body, &cancel).await?;
      let mut cursor = ExchangeCursor {
        method: &mut method,
        url: &mut url,
        headers: &mut headers,
        body: &mut body,
        redirect: &redirect,
        redirected: &mut redirected,
        redirects: &mut redirects,
        cancel: &cancel,
        sender: &sender,
      };
      if finish_exchange(raw, &mut cursor)? {
        return Ok(());
      }
      continue;
    }
    if url.starts_with("https://") {
      let step = h3::attempt(h3::Attempt {
        method: &mut method,
        url: &mut url,
        headers: &mut headers,
        body: &mut body,
        redirect: &redirect,
        redirected: &mut redirected,
        redirects: &mut redirects,
        cancel: &cancel,
        sender: &sender,
        roots: roots.as_deref(),
      })
      .await?;
      match step {
        h3::Step::Delivered => return Ok(()),
        h3::Step::Redirected => continue,
        h3::Step::Skip => {}
      }
    }
    let request = build_request(&method, &url, &headers, &body)?;
    let response = tokio::select! {
      biased;
      _ = wait_cancel(cancel.clone()) => {
        return Err(HttpFailure::Abort);
      }
      response = client.request(request) => response,
    };
    let response = match response {
      Ok(response) => response,
      Err(error) => {
        if let Some(denied) = net_guard::denied_from(&error) {
          return Err(denied);
        }
        let idempotent = method.eq_ignore_ascii_case("GET")
          || method.eq_ignore_ascii_case("HEAD");
        if idempotent && url.starts_with("http://") {
          let raw = raw_http1(&method, &url, &headers, &body, &cancel).await?;
          let mut cursor = ExchangeCursor {
            method: &mut method,
            url: &mut url,
            headers: &mut headers,
            body: &mut body,
            redirect: &redirect,
            redirected: &mut redirected,
            redirects: &mut redirects,
            cancel: &cancel,
            sender: &sender,
          };
          if finish_exchange(raw, &mut cursor)? {
            return Ok(());
          }
          continue;
        }
        return Err(HttpFailure::Network(error.to_string()));
      }
    };
    super::alt_svc::observe(&url, response.headers());
    let status = response.status().as_u16();
    if is_redirect(status) {
      match redirect.as_str() {
        "error" => {
          return Err(HttpFailure::Type(
            "The redirect was rejected".to_string(),
          ));
        }
        "manual" => {
          deliver(&method, response, url, false, cancel, &sender).await?;
          return Ok(());
        }
        _ => {
          let location = response.headers().get("location");
          let Some(location) = location else {
            deliver(&method, response, url, redirected, cancel, &sender)
              .await?;
            return Ok(());
          };
          let location = redirect_location(location.as_bytes());
          if location.is_empty() {
            return Err(HttpFailure::Type(
              "The redirect URL is invalid".to_string(),
            ));
          }
          note_redirect(&mut redirects)?;
          let next = url::Url::parse(&url)
            .map_err(|_| HttpFailure::Type("The URL is invalid".to_string()))?
            .join(&location)
            .map_err(|_| {
              HttpFailure::Type("The redirect URL is invalid".to_string())
            })?;
          authorize_redirect(&next)?;
          drop_cross_origin_credentials(&mut headers, &url, &next);
          redirect_method(status, &mut method, &mut body, &mut headers);
          url = next.to_string();
          redirected = true;
          continue;
        }
      }
    }
    deliver(&method, response, url, redirected, cancel, &sender).await?;
    return Ok(());
  }
}

fn note_redirect(redirects: &mut u32) -> Result<(), HttpFailure> {
  if *redirects >= 20 {
    return Err(HttpFailure::Type(
      "The redirect count exceeded 20".to_string(),
    ));
  }
  *redirects += 1;
  Ok(())
}

fn is_null_body(method: &str, status: u16) -> bool {
  method.eq_ignore_ascii_case("HEAD") || matches!(status, 101 | 204 | 205 | 304)
}

async fn deliver(
  method: &str,
  response: hyper::Response<hyper::body::Incoming>,
  url: String,
  redirected: bool,
  cancel: Arc<AtomicBool>,
  sender: &std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
) -> Result<(), HttpFailure> {
  let status = response.status().as_u16();
  let status_text = response
    .status()
    .canonical_reason()
    .unwrap_or("")
    .to_string();
  let protocol = protocol_name(response.version()).to_string();
  let headers: Vec<(String, String)> = response
    .headers()
    .iter()
    .map(|(name, value)| {
      (
        name.as_str().to_ascii_lowercase(),
        String::from_utf8_lossy(value.as_bytes()).into_owned(),
      )
    })
    .collect();
  let encoded_body_size = list_content_length(&headers);
  let incoming = response.into_body();
  let body = HttpBody::new(cancel);
  let null_body = is_null_body(method, status);
  let decoder = if null_body {
    None
  } else {
    crate::http::content_coding::prepare(&headers)
  };
  if sender
    .send(Ok(HttpResponse {
      status,
      status_text,
      url,
      redirected,
      headers,
      body: body.clone(),
      null_body,
      protocol,
      decoded: decoder.is_some(),
      encoded_body_size,
    }))
    .is_err()
  {
    return Ok(());
  }
  if null_body {
    body.emit(BodyNote::End);
    return Ok(());
  }
  forward_body(incoming, body, decoder).await;
  Ok(())
}

pub(crate) async fn forward_body(
  mut incoming: hyper::body::Incoming,
  body: HttpBody,
  mut decoder: Option<crate::http::content_coding::ContentDecoder>,
) {
  loop {
    if !body.wait_room().await {
      return;
    }
    let frame = tokio::select! {
      biased;
      _ = wait_cancel(Arc::clone(&body.cancel)) => {
        return;
      }
      frame = incoming.frame() => frame,
    };
    match frame {
      Some(Ok(frame)) => {
        let Ok(data) = frame.into_data() else {
          continue;
        };
        if let Some(decoder) = decoder.as_mut() {
          match decoder.push(&data, false) {
            Ok(bytes) if !bytes.is_empty() => {
              body.emit(BodyNote::Chunk(bytes));
            }
            Ok(_) => {}
            Err(message) => {
              body.emit(BodyNote::Failed(message));
              return;
            }
          }
        } else if !data.is_empty() {
          body.emit(BodyNote::Chunk(data.to_vec()));
        }
      }
      Some(Err(error)) => {
        body.emit(BodyNote::Failed(error.to_string()));
        return;
      }
      None => {
        if let Some(decoder) = decoder.as_mut() {
          match decoder.push(&[], true) {
            Ok(bytes) => {
              if !bytes.is_empty() {
                body.emit(BodyNote::Chunk(bytes));
              }
              body.emit(BodyNote::End);
            }
            Err(message) => body.emit(BodyNote::Failed(message)),
          }
        } else {
          body.emit(BodyNote::End);
        }
        return;
      }
    }
  }
}

fn build_request(
  method: &str,
  url: &str,
  headers: &[(String, String)],
  body: &[u8],
) -> Result<hyper::Request<http_body_util::Full<bytes::Bytes>>, HttpFailure> {
  let mut builder = hyper::Request::builder().method(method).uri(url);
  for (name, value) in headers {
    builder = builder.header(name, value);
  }
  builder
    .body(http_body_util::Full::new(bytes::Bytes::copy_from_slice(
      body,
    )))
    .map_err(|error| HttpFailure::Type(error.to_string()))
}

fn is_redirect(status: u16) -> bool {
  matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn authorize_redirect(next: &url::Url) -> Result<(), HttpFailure> {
  match yuzuko_core::authorize_url(next) {
    Ok(()) => Ok(()),
    Err(yuzuko_core::op::OpError::Dom { name, message }) => {
      Err(HttpFailure::Denied { name, message })
    }
    Err(
      yuzuko_core::op::OpError::Type(message)
      | yuzuko_core::op::OpError::Range(message),
    ) => Err(HttpFailure::Type(message)),
    Err(yuzuko_core::op::OpError::Thrown(_)) => {
      Err(HttpFailure::Type("The redirect URL is invalid".to_string()))
    }
  }
}

/// Fetch HTTP-redirect fetch step: a hop to another origin removes
/// `Authorization`. Forbidden request headers are not enforced, so a
/// caller's `Cookie`, `Proxy-Authorization`, and `Host` are removed the
/// same way. The next request then sends `Host` for the redirect URL.
/// An `https:` to `http:` hop is another origin.
/// HTTP-redirect fetch step 12: a 301 or 302 after `POST`, or a 303 after
/// anything but `GET` or `HEAD`, becomes a `GET` without a body or the
/// request-body headers.
pub(super) fn redirect_method(
  status: u16,
  method: &mut String,
  body: &mut Vec<u8>,
  headers: &mut Vec<(String, String)>,
) {
  let post = method.eq_ignore_ascii_case("POST");
  let kept =
    method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD");
  if !((matches!(status, 301 | 302) && post) || (status == 303 && !kept)) {
    return;
  }
  *method = "GET".to_string();
  body.clear();
  headers.retain(|(name, _)| {
    ![
      "content-encoding",
      "content-language",
      "content-location",
      "content-type",
    ]
    .iter()
    .any(|body_header| name.eq_ignore_ascii_case(body_header))
  });
}

fn drop_cross_origin_credentials(
  headers: &mut Vec<(String, String)>,
  from: &str,
  next: &url::Url,
) {
  let same =
    url::Url::parse(from).is_ok_and(|from| from.origin() == next.origin());
  if same {
    return;
  }
  headers.retain(|(name, _)| {
    !name.eq_ignore_ascii_case("authorization")
      && !name.eq_ignore_ascii_case("cookie")
      && !name.eq_ignore_ascii_case("proxy-authorization")
      && !name.eq_ignore_ascii_case("host")
  });
}

fn https_connector(roots: Option<Arc<rustls::RootCertStore>>) -> Retarget {
  Retarget {
    inner: plain_https_connector(roots.as_deref()),
    roots,
  }
}

fn plain_https_connector(
  roots: Option<&rustls::RootCertStore>,
) -> hyper_rustls::HttpsConnector<net_guard::GuardedHttp> {
  let builder = hyper_rustls::HttpsConnectorBuilder::new();
  // ALPN stays empty here. `enable_http2` writes `h2` and `http/1.1`.
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let builder = if let Some(roots) = roots {
    let config = rustls::ClientConfig::builder_with_provider(provider)
      .with_safe_default_protocol_versions()
      .expect("protocol versions")
      .with_root_certificates(roots.clone())
      .with_no_client_auth();
    builder.with_tls_config(config)
  } else {
    builder
      .with_provider_and_webpki_roots(provider)
      .expect("protocol versions")
  };
  builder
    .https_or_http()
    .enable_http1()
    .enable_http2()
    .wrap_connector(net_guard::GuardedHttp)
}

type HttpsStream = hyper_rustls::MaybeHttpsStream<TokioIo<TcpStream>>;
type ConnectError = Box<dyn std::error::Error + Send + Sync>;

/// Dials the URL host unless an HTTPS or SVCB record moves the TCP target.
#[derive(Clone)]
struct Retarget {
  inner: hyper_rustls::HttpsConnector<net_guard::GuardedHttp>,
  roots: Option<Arc<rustls::RootCertStore>>,
}

impl Service<Uri> for Retarget {
  type Response = HttpsStream;
  type Error = ConnectError;
  type Future =
    Pin<Box<dyn Future<Output = Result<HttpsStream, ConnectError>> + Send>>;

  fn poll_ready(
    &mut self,
    _context: &mut Context<'_>,
  ) -> Poll<Result<(), Self::Error>> {
    Poll::Ready(Ok(()))
  }

  fn call(&mut self, uri: Uri) -> Self::Future {
    let mut inner = self.inner.clone();
    let roots = self.roots.clone();
    Box::pin(async move {
      if let Some(target) = tcp_retarget(&uri) {
        return dial_retarget(&uri, &target, roots.as_deref()).await;
      }
      inner.call(uri).await
    })
  }
}

/// A record that only repeats the URL host, port, and default ALPN keeps
/// the ordinary connector. Anything else is dialed from the record.
fn tcp_retarget(uri: &Uri) -> Option<super::https_rr::Target> {
  if uri.scheme_str() != Some("https") {
    return None;
  }
  let target = super::https_rr::lookup_tcp(&uri.to_string())?;
  let (host, port) = uri_host_port(uri).ok()?;
  let same_host = target.host.eq_ignore_ascii_case(&host);
  let default_alpn = target.tcp_alpn.len() == 2
    && target.tcp_alpn[0] == "h2"
    && target.tcp_alpn[1] == "http/1.1";
  if same_host
    && target.port == port
    && target.hints.is_empty()
    && target.ech.is_empty()
    && default_alpn
  {
    return None;
  }
  Some(target)
}

async fn dial_retarget(
  uri: &Uri,
  target: &super::https_rr::Target,
  roots: Option<&rustls::RootCertStore>,
) -> Result<HttpsStream, ConnectError> {
  let (host, _) = uri_host_port(uri).map_err(io_error)?;
  let addrs =
    super::resolve::permitted(&target.host, target.port, &target.hints)
      .await
      .map_err(resolve_io)?;
  if addrs.is_empty() {
    return Err(io_error("The address lookup returned no usable address"));
  }
  let stream = net_guard::connect_sequence(addrs).await?;
  // The certificate name and `:authority` stay the URL host.
  let name = rustls::pki_types::ServerName::try_from(host)
    .map_err(|error| io_error(error.to_string()))?;
  let config = tcp_tls_config(roots, &target.tcp_alpn, &target.ech)?;
  let tls = tokio_rustls::TlsConnector::from(Arc::new(config))
    .connect(name, TokioIo::new(TokioIo::new(stream)))
    .await
    .map_err(|error| io_error(error.to_string()))?;
  Ok(hyper_rustls::MaybeHttpsStream::Https(TokioIo::new(tls)))
}

fn tcp_tls_config(
  roots: Option<&rustls::RootCertStore>,
  alpn: &[String],
  ech: &[u8],
) -> Result<rustls::ClientConfig, ConnectError> {
  let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
  let builder = rustls::ClientConfig::builder_with_provider(provider);
  let builder = if ech.is_empty() {
    builder
      .with_safe_default_protocol_versions()
      .map_err(|error| io_error(error.to_string()))?
  } else {
    let list = rustls::pki_types::EchConfigListBytes::from(ech);
    let config = rustls::client::EchConfig::new(
      list,
      rustls::crypto::aws_lc_rs::hpke::ALL_SUPPORTED_SUITES,
    )
    .map_err(|error| io_error(error.to_string()))?;
    // `with_ech` selects TLS 1.3. A second version list is rejected.
    builder
      .with_ech(rustls::client::EchMode::from(config))
      .map_err(|error| io_error(error.to_string()))?
  };
  let mut crypto = if let Some(roots) = roots {
    builder
      .with_root_certificates(roots.clone())
      .with_no_client_auth()
  } else {
    builder
      .with_root_certificates(rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
      })
      .with_no_client_auth()
  };
  crypto.alpn_protocols =
    alpn.iter().map(|id| id.as_bytes().to_vec()).collect();
  Ok(crypto)
}

fn uri_host_port(uri: &Uri) -> Result<(String, u16), String> {
  let host = uri
    .host()
    .ok_or_else(|| "The URL has no host".to_string())?;
  let host = host
    .strip_prefix('[')
    .and_then(|rest| rest.strip_suffix(']'))
    .unwrap_or(host)
    .to_string();
  let port = uri
    .port_u16()
    .unwrap_or(if uri.scheme_str() == Some("https") {
      443
    } else {
      80
    });
  Ok((host, port))
}

fn resolve_io(error: super::resolve::ResolveFailure) -> std::io::Error {
  match error {
    super::resolve::ResolveFailure::Denied { name, message } => {
      net_guard::denied_io(name, message)
    }
    super::resolve::ResolveFailure::Type(message)
    | super::resolve::ResolveFailure::Network(message) => {
      std::io::Error::other(message)
    }
  }
}

fn io_error(message: impl Into<String>) -> ConnectError {
  std::io::Error::other(message.into()).into()
}

/// One wire header per name, using the first spelling. `set-cookie` stays
/// repeated. Values join with `", "`.
fn combine_request_headers(
  headers: Vec<(String, String)>,
) -> Vec<(String, String)> {
  let mut combined = Vec::new();
  for (name, value) in headers {
    if name.eq_ignore_ascii_case("set-cookie") {
      combined.push((name, value));
      continue;
    }
    if let Some((_, existing)) = combined
      .iter_mut()
      .find(|(stored, _)| stored.eq_ignore_ascii_case(&name))
    {
      existing.push_str(", ");
      existing.push_str(&value);
    } else {
      combined.push((name, value));
    }
  }
  combined
}

fn trim_http_whitespace(value: &str) -> String {
  value
    .trim_matches(|ch: char| matches!(ch, '\t' | '\n' | '\r' | ' '))
    .to_string()
}

async fn wait_cancel(cancel: Arc<AtomicBool>) {
  loop {
    if cancel.load(Ordering::Relaxed) {
      return;
    }
    tokio::time::sleep(Duration::from_millis(10)).await;
  }
}

struct RawHttp {
  status: u16,
  status_text: String,
  headers: Vec<(String, String)>,
  body: Vec<u8>,
  protocol: String,
}

/// `http` crate header values reject bytes outside tab and 0x20..=0x7E
/// except 0x7F. Fetch allows those bytes, so the exchange is written on
/// the socket and parsed without that check.
fn header_values_need_raw(headers: &[(String, String)]) -> bool {
  headers.iter().any(|(name, value)| {
    // `http` lowercases names. Fetch echoes the first spelling.
    name.bytes().any(|byte| byte.is_ascii_uppercase())
      || value.chars().any(|ch| {
        let code = u32::from(ch);
        if code > 0xFF {
          return true;
        }
        let byte = code as u8;
        !(byte >= 32 && byte != 127 || byte == b'\t')
      })
  })
}

struct ExchangeCursor<'a> {
  method: &'a mut String,
  url: &'a mut String,
  headers: &'a mut Vec<(String, String)>,
  body: &'a mut Vec<u8>,
  redirect: &'a str,
  redirected: &'a mut bool,
  redirects: &'a mut u32,
  cancel: &'a Arc<AtomicBool>,
  sender: &'a std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
}

fn finish_exchange(
  raw: RawHttp,
  cursor: &mut ExchangeCursor<'_>,
) -> Result<bool, HttpFailure> {
  if !is_redirect(raw.status) {
    deliver_buffered(
      raw,
      cursor.method,
      cursor.url.clone(),
      *cursor.redirected,
      Arc::clone(cursor.cancel),
      cursor.sender,
    )?;
    return Ok(true);
  }
  match cursor.redirect {
    "error" => Err(HttpFailure::Type("The redirect was rejected".to_string())),
    "manual" => {
      deliver_buffered(
        raw,
        cursor.method,
        cursor.url.clone(),
        false,
        Arc::clone(cursor.cancel),
        cursor.sender,
      )?;
      Ok(true)
    }
    _ => {
      let Some(location) = raw
        .headers
        .iter()
        .find(|(name, _)| name == "location")
        .map(|(_, value)| value.clone())
      else {
        deliver_buffered(
          raw,
          cursor.method,
          cursor.url.clone(),
          *cursor.redirected,
          Arc::clone(cursor.cancel),
          cursor.sender,
        )?;
        return Ok(true);
      };
      if location.is_empty() {
        return Err(HttpFailure::Type(
          "The redirect URL is invalid".to_string(),
        ));
      }
      note_redirect(cursor.redirects)?;
      let location = redirect_location_text(&location);
      let next = url::Url::parse(cursor.url)
        .map_err(|_| HttpFailure::Type("The URL is invalid".to_string()))?
        .join(&location)
        .map_err(|_| {
          HttpFailure::Type("The redirect URL is invalid".to_string())
        })?;
      authorize_redirect(&next)?;
      drop_cross_origin_credentials(cursor.headers, cursor.url, &next);
      redirect_method(raw.status, cursor.method, cursor.body, cursor.headers);
      *cursor.url = next.to_string();
      *cursor.redirected = true;
      Ok(false)
    }
  }
}

fn deliver_buffered(
  raw: RawHttp,
  method: &str,
  url: String,
  redirected: bool,
  cancel: Arc<AtomicBool>,
  sender: &std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
) -> Result<(), HttpFailure> {
  let RawHttp {
    status,
    status_text,
    headers,
    body: raw_body,
    protocol,
  } = raw;
  let encoded_body_size = list_content_length(&headers);
  let null_body = is_null_body(method, status);
  let decoder = if null_body {
    None
  } else {
    crate::http::content_coding::prepare(&headers)
  };
  let decoded = decoder.is_some();
  let body = HttpBody::new(cancel);
  if null_body {
    body.emit(BodyNote::End);
  } else if let Some(mut decoder) = decoder {
    match decoder.finish(&raw_body) {
      Ok(bytes) => {
        if !bytes.is_empty() {
          body.emit(BodyNote::Chunk(bytes));
        }
        body.emit(BodyNote::End);
      }
      Err(message) => body.emit(BodyNote::Failed(message)),
    }
  } else {
    if !raw_body.is_empty() {
      body.emit(BodyNote::Chunk(raw_body));
    }
    body.emit(BodyNote::End);
  }
  sender
    .send(Ok(HttpResponse {
      status,
      status_text,
      url,
      redirected,
      headers,
      body,
      null_body,
      protocol,
      decoded,
      encoded_body_size,
    }))
    .map_err(|_| HttpFailure::Network("The fetch was dropped".to_string()))
}

/// `true` when the final response was delivered. `false` when a redirect
/// left an `https:` URL for the Hyper client.
#[allow(clippy::too_many_arguments)]
async fn exchange_http1(
  method: &mut String,
  url: &mut String,
  headers: &mut Vec<(String, String)>,
  body: &mut Vec<u8>,
  redirect: &str,
  redirected: &mut bool,
  redirects: &mut u32,
  cancel: &Arc<AtomicBool>,
  sender: &std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
) -> Result<bool, HttpFailure> {
  use tokio::io::AsyncWriteExt;

  // Retry 421 once. The first socket stays open until this function
  // returns so its local port is not reused: the partition test counts a
  // connection by client address and port.
  let mut retried_421 = false;
  let mut held_421: Option<Connection> = None;
  // Set to dial anew for the next request.
  let mut fresh = false;
  while url.starts_with("http://") {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let parsed = url::Url::parse(url)
      .map_err(|_| HttpFailure::Type("The URL is invalid".to_string()))?;
    let host = parsed
      .host_str()
      .ok_or_else(|| HttpFailure::Type("The URL has no host".to_string()))?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    // A request that must not be sent twice does not risk an idle
    // connection that the server is about to close.
    let idle = if fresh || !is_idempotent(method) {
      None
    } else {
      Connection::take(host, port)
    };
    fresh = false;
    let reused = idle.is_some();
    let mut connection = match idle {
      Some(connection) => connection,
      None => {
        Connection::new(net_guard::connect_tcp(host, port).await?, host, port)
      }
    };
    let message = raw_request(method, &parsed, headers, body);
    let sent = match connection.stream.write_all(&message).await {
      Ok(()) => read_raw_head(&mut connection.stream, cancel).await,
      Err(error) => Err(HttpFailure::Network(error.to_string())),
    };
    let (mut parsed_head, mut rest) = match sent {
      Ok(head) => head,
      // The server closed it while it was idle.
      Err(HttpFailure::Network(_)) if reused => {
        fresh = true;
        continue;
      }
      Err(error) => return Err(error),
    };
    let mut interim = 0u32;
    while (100..200).contains(&parsed_head.status) && parsed_head.status != 101
    {
      // Each interim head is bounded, and so is their number, so a server
      // cannot stream interim responses forever.
      interim += 1;
      if interim > INTERIM_LIMIT {
        return Err(HttpFailure::Type("Failed to fetch".to_string()));
      }
      match next_http1_head(&mut connection.stream, rest, cancel).await {
        Ok((next, next_rest)) => {
          parsed_head = next;
          rest = next_rest;
        }
        Err(_) => {
          return Err(HttpFailure::Type("Failed to fetch".to_string()));
        }
      }
    }
    if parsed_head.status == 421 && !retried_421 {
      retried_421 = true;
      held_421 = Some(connection);
      fresh = true;
      continue;
    }
    // The second response is in hand, so the first port can close.
    drop(held_421.take());
    if !is_redirect(parsed_head.status) {
      deliver_raw(
        connection,
        parsed_head,
        rest,
        method,
        url.clone(),
        *redirected,
        Arc::clone(cancel),
        sender,
      )
      .await?;
      return Ok(true);
    }
    match redirect {
      "error" => {
        return Err(HttpFailure::Type("The redirect was rejected".to_string()));
      }
      "manual" => {
        deliver_raw(
          connection,
          parsed_head,
          rest,
          method,
          url.clone(),
          false,
          Arc::clone(cancel),
          sender,
        )
        .await?;
        return Ok(true);
      }
      _ => {}
    }
    let location = parsed_head
      .headers
      .iter()
      .find(|(name, _)| name == "location")
      .map(|(_, value)| value.clone());
    let Some(location) = location else {
      deliver_raw(
        connection,
        parsed_head,
        rest,
        method,
        url.clone(),
        *redirected,
        Arc::clone(cancel),
        sender,
      )
      .await?;
      return Ok(true);
    };
    if location.is_empty() {
      return Err(HttpFailure::Type("The redirect URL is invalid".to_string()));
    }
    note_redirect(redirects)?;
    let next =
      parsed
        .join(&redirect_location_text(&location))
        .map_err(|_| {
          HttpFailure::Type("The redirect URL is invalid".to_string())
        })?;
    authorize_redirect(&next)?;
    drop_cross_origin_credentials(headers, url, &next);
    redirect_method(parsed_head.status, method, body, headers);
    *url = next.to_string();
    *redirected = true;
    // A redirect with no body leaves the connection ready.
    if rest.is_empty()
      && keeps_alive(&parsed_head)
      && agreed_content_length(&parsed_head.headers) == Some(0)
    {
      connection.keep();
    }
  }
  Ok(false)
}

fn raw_request(
  method: &str,
  parsed: &url::Url,
  headers: &[(String, String)],
  body: &[u8],
) -> Vec<u8> {
  let mut path = parsed.path().to_string();
  if path.is_empty() {
    path.push('/');
  }
  if let Some(query) = parsed.query() {
    path.push('?');
    path.push_str(query);
  }
  let mut message = Vec::new();
  message.extend(method.as_bytes());
  message.extend(b" ");
  message.extend(path.as_bytes());
  message.extend(b" HTTP/1.1\r\n");
  let mut saw_host = false;
  for (name, value) in headers {
    if name.eq_ignore_ascii_case("host") {
      saw_host = true;
    }
    if is_framing_header(name) {
      continue;
    }
    message.extend(name.as_bytes());
    message.extend(b": ");
    message.extend(
      latin1_bytes(value).unwrap_or_else(|_| value.as_bytes().to_vec()),
    );
    message.extend(b"\r\n");
  }
  if !saw_host {
    let host = parsed.host_str().unwrap_or("");
    let host_value = match parsed.port() {
      Some(explicit) => format!("{host}:{explicit}"),
      None => host.to_string(),
    };
    message.extend(format!("Host: {host_value}\r\n").into_bytes());
  }
  message.extend(format!("Content-Length: {}\r\n", body.len()).into_bytes());
  message.extend(b"Connection: keep-alive\r\n\r\n");
  message.extend(body);
  message
}

fn is_idempotent(method: &str) -> bool {
  ["GET", "HEAD", "OPTIONS", "TRACE", "PUT", "DELETE"]
    .iter()
    .any(|known| method.eq_ignore_ascii_case(known))
}

/// Whether the connection of this response can carry another request once the
/// body has been read.
fn keeps_alive(head: &RawHttp) -> bool {
  let token = |name: &str, wanted: &str| {
    head.headers.iter().any(|(found, value)| {
      found == name
        && value
          .split(',')
          .any(|item| item.trim().eq_ignore_ascii_case(wanted))
    })
  };
  let framed_twice = head
    .headers
    .iter()
    .any(|(name, _)| name == "transfer-encoding")
    && head
      .headers
      .iter()
      .any(|(name, _)| name == "content-length");
  head.protocol == "http/1.1"
    && head.status != 101
    && !token("connection", "close")
    && !framed_twice
}

/// Headers that frame the message on the connection. The client writes its
/// own `Content-Length` and `Connection` for the body it sends, so a
/// caller's value cannot describe a different message and let the rest of
/// the body be read as a second request.
fn is_framing_header(name: &str) -> bool {
  [
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
  ]
  .iter()
  .any(|framing| name.eq_ignore_ascii_case(framing))
}

/// The largest response head, and the largest chunk trailer section.
const HEAD_LIMIT: usize = 1024 * 1024;

/// The most interim `1xx` responses accepted before the final one.
const INTERIM_LIMIT: u32 = 64;

/// The longest chunk-size or trailer line.
const LINE_LIMIT: usize = 64 * 1024;

async fn next_http1_head(
  stream: &mut tokio::net::TcpStream,
  mut pending: Vec<u8>,
  cancel: &Arc<AtomicBool>,
) -> Result<(RawHttp, Vec<u8>), HttpFailure> {
  use tokio::io::AsyncReadExt;
  let mut read_buf = [0u8; 8192];
  loop {
    if let Some((split, separator)) = find_header_end(&pending) {
      let header_bytes = pending[..split].to_vec();
      let rest = pending[split + separator..].to_vec();
      let parsed = parse_raw_headers(&header_bytes)?;
      return Ok((parsed, rest));
    }
    if pending.len() > HEAD_LIMIT {
      return Err(HttpFailure::Type(
        "The response headers are too large".to_string(),
      ));
    }
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      return Err(HttpFailure::Network(
        "The connection closed before the headers arrived".to_string(),
      ));
    }
    pending.extend_from_slice(&read_buf[..read]);
  }
}

async fn read_raw_head(
  stream: &mut tokio::net::TcpStream,
  cancel: &Arc<AtomicBool>,
) -> Result<(RawHttp, Vec<u8>), HttpFailure> {
  use tokio::io::AsyncReadExt;
  let mut buffered = Vec::new();
  let mut read_buf = [0u8; 8192];
  let (split, separator) = loop {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      if buffered.is_empty() {
        return Err(HttpFailure::Network(
          "The connection closed before the headers arrived".to_string(),
        ));
      }
      let parsed = parse_raw_headers(&buffered)?;
      return Ok((parsed, Vec::new()));
    }
    buffered.extend_from_slice(&read_buf[..read]);
    if let Some(found) = find_header_end(&buffered) {
      break found;
    }
    if buffered.len() > HEAD_LIMIT {
      return Err(HttpFailure::Type(
        "The response headers are too large".to_string(),
      ));
    }
  };
  let header_bytes = buffered[..split].to_vec();
  let rest = buffered[split + separator..].to_vec();
  let parsed = parse_raw_headers(&header_bytes)?;
  Ok((parsed, rest))
}

#[allow(clippy::too_many_arguments)]
async fn deliver_raw(
  connection: Connection,
  raw: RawHttp,
  rest: Vec<u8>,
  method: &str,
  url: String,
  redirected: bool,
  cancel: Arc<AtomicBool>,
  sender: &std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
) -> Result<(), HttpFailure> {
  let encoded_body_size = list_content_length(&raw.headers);
  let null_body = is_null_body(method, raw.status);
  let mut link = Link {
    keep: keeps_alive(&raw) && (!null_body || rest.is_empty()),
    connection: Some(connection),
  };
  let transport = raw.headers.clone();
  let headers = raw.headers;
  let decoder = if null_body {
    None
  } else {
    crate::http::content_coding::prepare(&headers)
  };
  let body = HttpBody::new(Arc::clone(&cancel));
  if null_body {
    // Kept first, so the next request can use it.
    link.finish();
    body.emit(BodyNote::End);
  }
  sender
    .send(Ok(HttpResponse {
      status: raw.status,
      status_text: raw.status_text,
      url,
      redirected,
      headers: headers.clone(),
      body: body.clone(),
      null_body,
      decoded: decoder.is_some(),
      protocol: raw.protocol,
      encoded_body_size,
    }))
    .map_err(|_| HttpFailure::Network("The fetch was dropped".to_string()))?;
  if null_body {
    return Ok(());
  }
  // A read of a silent server does not watch `cancel`.
  let forwarded = tokio::select! {
     forwarded = forward_raw_body(
  &mut link, &transport, rest, body.clone(), decoder, &cancel) => forwarded,
     () = wait_cancel(Arc::clone(&cancel)) => Ok(()),
   };
  if let Err(error) = forwarded {
    let HttpFailure::Abort = error else {
      body.emit(BodyNote::Failed(failure_message(&error)));
      return Ok(());
    };
  }
  Ok(())
}

fn failure_message(error: &HttpFailure) -> String {
  match error {
    HttpFailure::Abort => "The operation was aborted".to_string(),
    HttpFailure::Type(message)
    | HttpFailure::Network(message)
    | HttpFailure::Denied { message, .. } => message.clone(),
  }
}

/// The connection a response body is read from.
struct Link {
  /// Cleared when the bytes on the connection are not only this response.
  keep: bool,
  connection: Option<Connection>,
}

impl Link {
  /// The response has been read to its end.
  fn finish(&mut self) {
    if self.keep
      && let Some(connection) = self.connection.take()
    {
      connection.keep();
    }
  }

  fn stream(&mut self) -> Result<&mut tokio::net::TcpStream, HttpFailure> {
    self
      .connection
      .as_mut()
      .map(|connection| &mut connection.stream)
      .ok_or_else(|| {
        HttpFailure::Network("The connection is closed".to_string())
      })
  }
}

async fn forward_raw_body(
  link: &mut Link,
  headers: &[(String, String)],
  mut pending: Vec<u8>,
  body: HttpBody,
  mut decoder: Option<crate::http::content_coding::ContentDecoder>,
  cancel: &Arc<AtomicBool>,
) -> Result<(), HttpFailure> {
  use tokio::io::AsyncReadExt;
  let chunked = headers.iter().any(|(name, value)| {
    name == "transfer-encoding"
      && value
        .to_ascii_lowercase()
        .split(',')
        .any(|item| item.trim() == "chunked")
  });
  if chunked {
    return forward_chunked(link, pending, body, decoder, cancel).await;
  }
  if let Some(length) = agreed_content_length(headers) {
    let mut received = 0usize;
    if pending.len() > length {
      pending.truncate(length);
      link.keep = false;
    }
    if length == 0 {
      link.finish();
      let _ = emit_decoded(&body, decoder.as_mut(), &[], true);
      return Ok(());
    }
    if !pending.is_empty() {
      received += pending.len();
      if received == length {
        link.finish();
      }
      if !emit_decoded(&body, decoder.as_mut(), &pending, received == length) {
        return Ok(());
      }
      if received == length {
        return Ok(());
      }
    }
    let mut read_buf = [0u8; 8192];
    while received < length {
      if cancel.load(Ordering::Relaxed) {
        return Err(HttpFailure::Abort);
      }
      if !body.wait_room().await {
        return Err(HttpFailure::Abort);
      }
      let read = link
        .stream()?
        .read(&mut read_buf)
        .await
        .map_err(|error| HttpFailure::Network(error.to_string()))?;
      if read == 0 {
        return Err(HttpFailure::Network(
          "The connection closed before the body ended".to_string(),
        ));
      }
      let take = read.min(length - received);
      received += take;
      link.keep &= take == read;
      if received == length {
        link.finish();
      }
      if !emit_decoded(
        &body,
        decoder.as_mut(),
        &read_buf[..take],
        received == length,
      ) {
        return Ok(());
      }
    }
    return Ok(());
  }
  if !pending.is_empty()
    && !emit_decoded(&body, decoder.as_mut(), &pending, false)
  {
    return Ok(());
  }
  let mut read_buf = [0u8; 8192];
  loop {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    if !body.wait_room().await {
      return Err(HttpFailure::Abort);
    }
    let read = link
      .stream()?
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      let _ = emit_decoded(&body, decoder.as_mut(), &[], true);
      return Ok(());
    }
    if !emit_decoded(&body, decoder.as_mut(), &read_buf[..read], false) {
      return Ok(());
    }
  }
}

async fn forward_chunked(
  link: &mut Link,
  mut pending: Vec<u8>,
  body: HttpBody,
  mut decoder: Option<crate::http::content_coding::ContentDecoder>,
  cancel: &Arc<AtomicBool>,
) -> Result<(), HttpFailure> {
  loop {
    if !body.wait_room().await {
      return Err(HttpFailure::Abort);
    }
    let line = match read_line(link.stream()?, &mut pending, cancel).await {
      Ok(line) => line,
      Err(error) => {
        body.emit(BodyNote::Failed(failure_message(&error)));
        return Ok(());
      }
    };
    let line = latin1_string(&line);
    let size_text = line.split(';').next().unwrap_or("").trim();
    let Ok(size) = usize::from_str_radix(size_text, 16) else {
      body.emit(BodyNote::Failed("A chunk size is invalid".to_string()));
      return Ok(());
    };
    if size == 0 {
      let mut trailers = 0usize;
      loop {
        match read_line(link.stream()?, &mut pending, cancel).await {
          Ok(trailer) if trailer.is_empty() => {
            link.keep &= pending.is_empty();
            link.finish();
            break;
          }
          Ok(trailer) => {
            trailers += trailer.len() + 2;
            if trailers > HEAD_LIMIT {
              break;
            }
          }
          Err(_) => break,
        }
      }
      let _ = emit_decoded(&body, decoder.as_mut(), &[], true);
      return Ok(());
    }
    // The size comes from the server. Read and emit at most one piece at a
    // time so a large or false size does not reserve memory up front.
    let mut remaining = size;
    while remaining > CHUNK_PIECE {
      if !body.wait_room().await {
        return Err(HttpFailure::Abort);
      }
      let piece =
        match take_bytes(link.stream()?, &mut pending, CHUNK_PIECE, cancel)
          .await
        {
          Ok(piece) => piece,
          Err(error) => {
            body.emit(BodyNote::Failed(failure_message(&error)));
            return Ok(());
          }
        };
      if !emit_decoded(&body, decoder.as_mut(), &piece, false) {
        return Ok(());
      }
      remaining -= CHUNK_PIECE;
    }
    let data =
      match take_bytes(link.stream()?, &mut pending, remaining, cancel).await {
        Ok(data) => data,
        Err(error) => {
          body.emit(BodyNote::Failed(failure_message(&error)));
          return Ok(());
        }
      };
    let ending = match take_bytes(link.stream()?, &mut pending, 2, cancel).await
    {
      Ok(ending) => ending,
      Err(error) => {
        body.emit(BodyNote::Failed(failure_message(&error)));
        return Ok(());
      }
    };
    if ending.as_slice() != b"\r\n" {
      body.emit(BodyNote::Failed("A chunk ending is invalid".to_string()));
      return Ok(());
    }
    if !emit_decoded(&body, decoder.as_mut(), &data, false) {
      return Ok(());
    }
  }
}

fn protocol_name(version: hyper::Version) -> &'static str {
  if version == hyper::Version::HTTP_09 || version == hyper::Version::HTTP_10 {
    "http/1.0"
  } else if version == hyper::Version::HTTP_11 {
    "http/1.1"
  } else if version == hyper::Version::HTTP_2 {
    "h2"
  } else if version == hyper::Version::HTTP_3 {
    "h3"
  } else {
    ""
  }
}

fn raw_protocol(version: &str) -> &'static str {
  match version {
    "HTTP/1.0" | "HTTP/0.9" => "http/1.0",
    "HTTP/2" | "HTTP/2.0" => "h2",
    "HTTP/3" | "HTTP/3.0" => "h3",
    _ => "http/1.1",
  }
}

/// The agreed `Content-Length`, or `None` when the values disagree or do not
/// parse. Called before content decoding removes the header.
fn list_content_length(headers: &[(String, String)]) -> Option<u64> {
  let mut found = None;
  for (name, value) in headers {
    if name != "content-length" {
      continue;
    }
    let Ok(parsed) = value.trim().parse::<u64>() else {
      return None;
    };
    match found {
      None => found = Some(parsed),
      Some(previous) if previous != parsed => return None,
      Some(_) => {}
    }
  }
  found
}

fn agreed_content_length(headers: &[(String, String)]) -> Option<usize> {
  let mut found = None;
  for (name, value) in headers {
    if name != "content-length" {
      continue;
    }
    let parsed = value.trim().parse::<usize>().ok()?;
    match found {
      None => found = Some(parsed),
      Some(previous) if previous != parsed => return None,
      Some(_) => {}
    }
  }
  found
}

fn emit_decoded(
  body: &HttpBody,
  decoder: Option<&mut crate::http::content_coding::ContentDecoder>,
  bytes: &[u8],
  end: bool,
) -> bool {
  let Some(decoder) = decoder else {
    if !bytes.is_empty() {
      body.emit(BodyNote::Chunk(bytes.to_vec()));
    }
    if end {
      body.emit(BodyNote::End);
    }
    return true;
  };
  match decoder.push(bytes, end) {
    Ok(decoded) => {
      if !decoded.is_empty() {
        body.emit(BodyNote::Chunk(decoded));
      }
      if end {
        body.emit(BodyNote::End);
      }
      true
    }
    Err(message) => {
      body.emit(BodyNote::Failed(message));
      false
    }
  }
}

fn redirect_location(bytes: &[u8]) -> String {
  const HEX: &[u8; 16] = b"0123456789ABCDEF";
  let mut out = String::new();
  for &byte in bytes {
    if byte < 0x80 {
      out.push(char::from(byte));
    } else {
      out.push('%');
      out.push(char::from(HEX[(byte >> 4) as usize]));
      out.push(char::from(HEX[(byte & 0x0F) as usize]));
    }
  }
  out
}

fn redirect_location_text(value: &str) -> String {
  let bytes = value
    .chars()
    .map(|ch| u32::from(ch) as u8)
    .collect::<Vec<_>>();
  redirect_location(&bytes)
}

async fn raw_http1(
  method: &str,
  url: &str,
  headers: &[(String, String)],
  body: &[u8],
  cancel: &Arc<AtomicBool>,
) -> Result<RawHttp, HttpFailure> {
  let outcome = tokio::time::timeout(
    Duration::from_secs(15),
    raw_http1_exchange(method, url, headers, body, cancel),
  )
  .await;
  match outcome {
    Ok(result) => result,
    Err(_) => Err(HttpFailure::Network("The connection timed out".to_string())),
  }
}

async fn raw_http1_exchange(
  method: &str,
  url: &str,
  headers: &[(String, String)],
  body: &[u8],
  cancel: &Arc<AtomicBool>,
) -> Result<RawHttp, HttpFailure> {
  use tokio::io::AsyncReadExt;
  use tokio::io::AsyncWriteExt;

  let parsed = url::Url::parse(url)
    .map_err(|_| HttpFailure::Type("The URL is invalid".to_string()))?;
  if parsed.scheme() != "http" {
    return Err(HttpFailure::Type(
      "The URL scheme is not supported".to_string(),
    ));
  }
  let host = parsed
    .host_str()
    .ok_or_else(|| HttpFailure::Type("The URL has no host".to_string()))?;
  let port = parsed.port_or_known_default().unwrap_or(80);
  if cancel.load(Ordering::Relaxed) {
    return Err(HttpFailure::Abort);
  }
  let mut stream = net_guard::connect_tcp(host, port).await?;
  let mut path = parsed.path().to_string();
  if path.is_empty() {
    path.push('/');
  }
  if let Some(query) = parsed.query() {
    path.push('?');
    path.push_str(query);
  }
  let mut message = Vec::new();
  message.extend(method.as_bytes());
  message.extend(b" ");
  message.extend(path.as_bytes());
  message.extend(b" HTTP/1.1\r\n");
  let mut saw_host = false;
  for (name, value) in headers {
    if name.eq_ignore_ascii_case("host") {
      saw_host = true;
    }
    if is_framing_header(name) {
      continue;
    }
    message.extend(name.as_bytes());
    message.extend(b": ");
    message.extend(latin1_bytes(value)?);
    message.extend(b"\r\n");
  }
  if !saw_host {
    let host_value = match parsed.port() {
      Some(explicit) => format!("{host}:{explicit}"),
      None => host.to_string(),
    };
    message.extend(format!("Host: {host_value}\r\n").into_bytes());
  }
  message.extend(format!("Content-Length: {}\r\n", body.len()).into_bytes());
  message.extend(b"Connection: close\r\n\r\n");
  message.extend(body);
  stream
    .write_all(&message)
    .await
    .map_err(|error| HttpFailure::Network(error.to_string()))?;
  let mut buffered = Vec::new();
  let mut read_buf = [0u8; 8192];
  let split = loop {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      if buffered.is_empty() {
        return Err(HttpFailure::Network(
          "The connection closed before the headers arrived".to_string(),
        ));
      }
      // Fixtures such as `*.asis` end the header block by closing the socket.
      let mut parsed = parse_raw_headers(&buffered)?;
      parsed.body = Vec::new();
      return Ok(parsed);
    }
    buffered.extend_from_slice(&read_buf[..read]);
    if let Some(found) = find_header_end(&buffered) {
      break found;
    }
    if buffered.len() > HEAD_LIMIT {
      return Err(HttpFailure::Type(
        "The response headers are too large".to_string(),
      ));
    }
  };
  let (split, separator) = split;
  let header_bytes = buffered[..split].to_vec();
  let rest = buffered[split + separator..].to_vec();
  let mut parsed = parse_raw_headers(&header_bytes)?;
  parsed.body =
    read_raw_body(&mut stream, &parsed.headers, rest, cancel).await?;
  Ok(parsed)
}

fn latin1_bytes(value: &str) -> Result<Vec<u8>, HttpFailure> {
  let mut bytes = Vec::with_capacity(value.len());
  for ch in value.chars() {
    let code = u32::from(ch);
    if code > 0xFF {
      return Err(HttpFailure::Type("The header value is invalid".to_string()));
    }
    bytes.push(code as u8);
  }
  Ok(bytes)
}

fn latin1_string(bytes: &[u8]) -> String {
  bytes.iter().copied().map(char::from).collect()
}

fn find_header_end(bytes: &[u8]) -> Option<(usize, usize)> {
  if let Some(index) = bytes.windows(4).position(|window| window == b"\r\n\r\n")
  {
    return Some((index, 4));
  }
  bytes
    .windows(2)
    .position(|window| window == b"\n\n")
    .map(|index| (index, 2))
}

fn parse_raw_headers(bytes: &[u8]) -> Result<RawHttp, HttpFailure> {
  let lines = split_crlf(bytes);
  let Some(status_line) = lines.first() else {
    return Err(HttpFailure::Network(
      "The status line is missing".to_string(),
    ));
  };
  let status_line = latin1_string(status_line);
  let mut parts = status_line.splitn(3, ' ');
  let version = parts.next().unwrap_or("");
  let code = parts
    .next()
    .and_then(|text| text.parse::<u16>().ok())
    .ok_or_else(|| {
      HttpFailure::Network("The status line is invalid".to_string())
    })?;
  let status_text = parts.next().unwrap_or("").to_string();
  let mut headers = Vec::new();
  for line in lines.iter().skip(1) {
    if line.is_empty() {
      continue;
    }
    let Some(colon) = line.iter().position(|byte| *byte == b':') else {
      return Err(HttpFailure::Network(
        "A response header is invalid".to_string(),
      ));
    };
    let name = latin1_string(&line[..colon]).trim().to_ascii_lowercase();
    let mut value = &line[colon + 1..];
    while value
      .first()
      .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
    {
      value = &value[1..];
    }
    if value.contains(&0) {
      return Err(HttpFailure::Type("The header value is invalid".to_string()));
    }
    headers.push((name, trim_http_whitespace(&latin1_string(value))));
  }
  Ok(RawHttp {
    status: code,
    status_text,
    headers,
    body: Vec::new(),
    protocol: raw_protocol(version).to_string(),
  })
}

fn split_crlf(bytes: &[u8]) -> Vec<&[u8]> {
  let mut lines = Vec::new();
  let mut start = 0;
  let mut index = 0;
  while index < bytes.len() {
    if bytes[index] == b'\n' {
      let mut end = index;
      if end > start && bytes[end - 1] == b'\r' {
        end -= 1;
      }
      lines.push(&bytes[start..end]);
      index += 1;
      start = index;
    } else {
      index += 1;
    }
  }
  if start < bytes.len() {
    let mut end = bytes.len();
    if end > start && bytes[end - 1] == b'\r' {
      end -= 1;
    }
    lines.push(&bytes[start..end]);
  }
  lines
}

async fn read_raw_body(
  stream: &mut tokio::net::TcpStream,
  headers: &[(String, String)],
  rest: Vec<u8>,
  cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, HttpFailure> {
  let chunked = headers.iter().any(|(name, value)| {
    name == "transfer-encoding"
      && value
        .to_ascii_lowercase()
        .split(',')
        .any(|item| item.trim() == "chunked")
  });
  if chunked {
    return read_chunked(stream, rest, cancel).await;
  }
  if let Some(length) = headers.iter().find_map(|(name, value)| {
    if name == "content-length" {
      value.trim().parse::<usize>().ok()
    } else {
      None
    }
  }) {
    return read_limited(stream, rest, length, cancel).await;
  }
  read_until_end(stream, rest, cancel).await
}

async fn read_limited(
  stream: &mut tokio::net::TcpStream,
  mut body: Vec<u8>,
  length: usize,
  cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, HttpFailure> {
  use tokio::io::AsyncReadExt;
  if body.len() > length {
    body.truncate(length);
    return Ok(body);
  }
  if length > BUFFERED_BODY_LIMIT {
    return Err(body_too_large());
  }
  let mut read_buf = [0u8; 8192];
  while body.len() < length {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      return Err(HttpFailure::Network(
        "The connection closed before the body ended".to_string(),
      ));
    }
    let need = length - body.len();
    body.extend_from_slice(&read_buf[..read.min(need)]);
  }
  Ok(body)
}

/// The largest body the buffered HTTP/1 path collects.
const BUFFERED_BODY_LIMIT: usize = 64 * 1024 * 1024;

/// The largest piece of a chunk read before it is emitted.
const CHUNK_PIECE: usize = 64 * 1024;

fn body_too_large() -> HttpFailure {
  HttpFailure::Type("The response body is too large".into())
}

async fn read_until_end(
  stream: &mut tokio::net::TcpStream,
  mut body: Vec<u8>,
  cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, HttpFailure> {
  use tokio::io::AsyncReadExt;
  let mut read_buf = [0u8; 8192];
  loop {
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      return Ok(body);
    }
    body.extend_from_slice(&read_buf[..read]);
    if body.len() > BUFFERED_BODY_LIMIT {
      return Err(body_too_large());
    }
  }
}

async fn read_chunked(
  stream: &mut tokio::net::TcpStream,
  mut pending: Vec<u8>,
  cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, HttpFailure> {
  let mut body = Vec::new();
  loop {
    let line = read_line(stream, &mut pending, cancel).await?;
    let line = latin1_string(&line);
    let size_text = line.split(';').next().unwrap_or("").trim();
    let size = usize::from_str_radix(size_text, 16).map_err(|_| {
      HttpFailure::Network("A chunk size is invalid".to_string())
    })?;
    if size == 0 {
      let mut trailers = 0usize;
      loop {
        let trailer = read_line(stream, &mut pending, cancel).await?;
        if trailer.is_empty() {
          break;
        }
        trailers += trailer.len() + 2;
        if trailers > HEAD_LIMIT {
          return Err(HttpFailure::Network(
            "The chunk trailers are too large".to_string(),
          ));
        }
      }
      return Ok(body);
    }
    if size > BUFFERED_BODY_LIMIT - body.len() {
      return Err(body_too_large());
    }
    let data = take_bytes(stream, &mut pending, size, cancel).await?;
    body.extend(data);
    let ending = take_bytes(stream, &mut pending, 2, cancel).await?;
    if ending.as_slice() != b"\r\n" {
      return Err(HttpFailure::Network(
        "A chunk ending is invalid".to_string(),
      ));
    }
  }
}

/// One CRLF- or LF-terminated line. Bytes after it stay in `pending`.
async fn read_line(
  stream: &mut tokio::net::TcpStream,
  pending: &mut Vec<u8>,
  cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, HttpFailure> {
  use tokio::io::AsyncReadExt;
  let mut searched = 0;
  loop {
    if let Some(found) =
      pending[searched..].iter().position(|byte| *byte == b'\n')
    {
      let end = searched + found;
      let mut line: Vec<u8> = pending.drain(..=end).collect();
      line.pop();
      if line.last() == Some(&b'\r') {
        line.pop();
      }
      return Ok(line);
    }
    searched = pending.len();
    if pending.len() > LINE_LIMIT {
      return Err(HttpFailure::Network("A chunk line is too long".to_string()));
    }
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let mut read_buf = [0u8; 8192];
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      return Err(HttpFailure::Network(
        "The connection closed before the body ended".to_string(),
      ));
    }
    pending.extend_from_slice(&read_buf[..read]);
  }
}

async fn take_bytes(
  stream: &mut tokio::net::TcpStream,
  pending: &mut Vec<u8>,
  length: usize,
  cancel: &Arc<AtomicBool>,
) -> Result<Vec<u8>, HttpFailure> {
  use tokio::io::AsyncReadExt;
  // `length` can come from the server, so it does not size the buffer.
  let mut out = Vec::with_capacity(length.min(CHUNK_PIECE));
  while out.len() < length {
    if !pending.is_empty() {
      let need = length - out.len();
      let take = need.min(pending.len());
      out.extend(pending.drain(..take));
      continue;
    }
    if cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let mut read_buf = [0u8; 8192];
    let read = stream
      .read(&mut read_buf)
      .await
      .map_err(|error| HttpFailure::Network(error.to_string()))?;
    if read == 0 {
      return Err(HttpFailure::Network(
        "The connection closed before the body ended".to_string(),
      ));
    }
    pending.extend_from_slice(&read_buf[..read]);
  }
  Ok(out)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn an_import_script_body_stops_at_the_buffer_limit() {
    let cancel = Arc::new(AtomicBool::new(false));
    let body = HttpBody::new(Arc::clone(&cancel));
    body.emit(BodyNote::Chunk(vec![1; BUFFERED_BODY_LIMIT]));
    body.emit(BodyNote::Chunk(vec![2]));
    body.emit(BodyNote::End);
    let error = collect_notes(&body).expect_err("over the limit");
    assert_eq!(error, "The response body is too large");
    body.stop();
    assert!(cancel.load(Ordering::Relaxed));

    let body = HttpBody::new(Arc::new(AtomicBool::new(false)));
    body.emit(BodyNote::Chunk(vec![1; BUFFERED_BODY_LIMIT]));
    body.emit(BodyNote::End);
    let bytes = collect_notes(&body).expect("at the limit");
    assert_eq!(bytes.len(), BUFFERED_BODY_LIMIT);
  }

  #[test]
  fn a_cross_origin_redirect_replaces_the_caller_host() {
    let mut headers = vec![
      ("Host".to_string(), "evil.example".to_string()),
      ("Authorization".to_string(), "Bearer t".to_string()),
      ("X-Trace".to_string(), "stay".to_string()),
    ];
    let next = url::Url::parse("http://127.0.0.1:9/land").unwrap();
    drop_cross_origin_credentials(
      &mut headers,
      "http://127.0.0.1:8/start",
      &next,
    );
    let message = raw_request("GET", &next, &headers, b"");
    let text = String::from_utf8(message).unwrap();
    assert!(text.contains("Host: 127.0.0.1:9\r\n"), "{text}");
    assert!(
      !text.to_ascii_lowercase().contains("evil.example"),
      "{text}"
    );
    assert!(
      !text.to_ascii_lowercase().contains("authorization"),
      "{text}"
    );
    assert!(text.contains("X-Trace: stay\r\n"), "{text}");

    let mut same = vec![("Host".to_string(), "evil.example".to_string())];
    drop_cross_origin_credentials(&mut same, "http://127.0.0.1:9/start", &next);
    assert_eq!(same, vec![("Host".to_string(), "evil.example".to_string())]);
  }
}

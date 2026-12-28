//! One HTTP/3 request on the shared QUIC connection.
//!
//! Discovery is an `Alt-Svc` cache entry, or a DNS HTTPS / SVCB record when
//! that cache is empty. A failure to connect, or a 10 second wait for
//! response headers, suppresses that HTTP/3 target so the caller can use
//! HTTP/2 or HTTP/1.1. The body is read after that budget. Another request
//! for the same server name, address, trust, and ECH configuration reuses
//! the connection.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bytes::Buf;

use super::super::alt_svc;
use super::super::h3_pool::{self, Congestion, Trust};
use super::{BodyNote, HttpBody, HttpFailure, HttpResponse};

pub(super) enum Step {
  Delivered,
  Redirected,
  Skip,
}

pub(super) struct Attempt<'a> {
  pub method: &'a mut String,
  pub url: &'a mut String,
  pub headers: &'a mut Vec<(String, String)>,
  pub body: &'a mut Vec<u8>,
  pub redirect: &'a str,
  pub redirected: &'a mut bool,
  pub redirects: &'a mut u32,
  pub cancel: &'a Arc<AtomicBool>,
  pub sender: &'a std::sync::mpsc::Sender<Result<HttpResponse, HttpFailure>>,
  pub roots: Option<&'a rustls::RootCertStore>,
}

const HEADER_BUDGET: Duration = Duration::from_secs(10);

pub(super) async fn attempt(
  mut attempt: Attempt<'_>,
) -> Result<Step, HttpFailure> {
  if alt_svc::lookup(attempt.url).is_none() {
    if attempt.cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    super::super::https_rr::prepare(attempt.url).await;
    if attempt.cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
  }
  let mut allow_421_retry = true;
  loop {
    if attempt.cancel.load(Ordering::Relaxed) {
      return Err(HttpFailure::Abort);
    }
    let Some(target) = super::super::https_rr::quic_target(attempt.url) else {
      return Ok(Step::Skip);
    };
    let server_name = alt_svc::server_name(attempt.url)
      .ok_or_else(|| HttpFailure::Type("The URL is invalid".to_string()))?;
    let sni = server_name
      .trim_matches(|ch| ch == '[' || ch == ']')
      .to_string();
    let expired = Arc::new(AtomicBool::new(false));
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = h3_pool::handle().map_err(HttpFailure::Network)?;
    let job = Job {
      method: attempt.method.clone(),
      url: attempt.url.clone(),
      headers: attempt.headers.clone(),
      body: attempt.body.clone(),
      cancel: Arc::clone(attempt.cancel),
      expired: Arc::clone(&expired),
      allow_421: allow_421_retry,
      trust: match attempt.roots {
        Some(store) => h3_pool::anchors(store),
        None => Trust::Webpki,
      },
      dial_host: target.host,
      port: target.port,
      hints: target.hints,
      ech: target.ech,
      sni,
    };
    handle.spawn(async move {
      round_trip(job, tx).await;
    });
    match tokio::time::timeout(HEADER_BUDGET, rx).await {
      Ok(Ok(Ok(Head::Retry421))) => {
        allow_421_retry = false;
        continue;
      }
      Ok(Ok(Ok(Head::Ready(ready)))) => {
        return finish_head(&mut attempt, ready).await;
      }
      Ok(Ok(Err(error))) => return map_failure(attempt.url, error),
      Ok(Err(_)) | Err(_) => {
        expired.store(true, Ordering::Release);
        suppress(attempt.url);
        return Ok(Step::Skip);
      }
    }
  }
}

struct Job {
  method: String,
  url: String,
  headers: Vec<(String, String)>,
  body: Vec<u8>,
  cancel: Arc<AtomicBool>,
  expired: Arc<AtomicBool>,
  allow_421: bool,
  trust: Trust,
  dial_host: String,
  port: u16,
  hints: Vec<std::net::SocketAddr>,
  ech: Vec<u8>,
  sni: String,
}

enum Head {
  Ready(Ready),
  Retry421,
}

struct Ready {
  status: u16,
  status_text: String,
  headers: Vec<(String, String)>,
  gate: tokio::sync::oneshot::Sender<BodyPlan>,
}

struct BodyPlan {
  body: HttpBody,
  decoder: Option<super::super::content_coding::ContentDecoder>,
}

async fn round_trip(
  job: Job,
  tx: tokio::sync::oneshot::Sender<Result<Head, h3_pool::Fail>>,
) {
  let checked = match h3_pool::checkout(h3_pool::Dial {
    sni: job.sni.clone(),
    host: job.dial_host.clone(),
    port: job.port,
    hints: job.hints.clone(),
    ech: job.ech.clone(),
    trust: job.trust.clone(),
    congestion: Congestion::Default,
    cancel: Arc::clone(&job.cancel),
  })
  .await
  {
    Ok(checked) => checked,
    Err(error) => {
      let _ = tx.send(Err(error));
      return;
    }
  };
  if job.expired.load(Ordering::Relaxed) {
    h3_pool::retire(checked.id).await;
    let _ = tx.send(Err(h3_pool::Fail::Network(
      "HTTP/3 response headers timed out".to_string(),
    )));
    return;
  }
  if job.cancel.load(Ordering::Relaxed) {
    let _ = tx.send(Err(h3_pool::Fail::Abort));
    return;
  }
  let mut send = checked.send;
  let request = match build_request(&job) {
    Ok(request) => request,
    Err(error) => {
      let _ = tx.send(Err(error));
      return;
    }
  };
  let request_fut = async {
    let mut stream = send.send_request(request).await?;
    if !job.body.is_empty() {
      stream
        .send_data(bytes::Bytes::copy_from_slice(&job.body))
        .await?;
    }
    stream.finish().await?;
    let response = stream.recv_response().await?;
    Ok::<_, h3::error::StreamError>((response, stream))
  };
  tokio::pin!(request_fut);
  let (response, mut stream) = tokio::select! {
    biased;
    _ = flag(&job.expired) => {
      h3_pool::retire(checked.id).await;
      let _ = tx.send(Err(h3_pool::Fail::Network(
        "HTTP/3 response headers timed out".to_string(),
      )));
      return;
    }
    _ = flag(&job.cancel) => {
      let _ = tx.send(Err(h3_pool::Fail::Abort));
      return;
    }
    result = &mut request_fut => match result {
      Ok(opened) => opened,
      Err(error) => {
        let _ = tx.send(Err(h3_pool::Fail::Network(error.to_string())));
        return;
      }
    },
  };
  alt_svc::observe(&job.url, response.headers());
  if response.status().as_u16() == 421 && job.allow_421 {
    h3_pool::retire(checked.id).await;
    let _ = tx.send(Ok(Head::Retry421));
    return;
  }
  let (gate, gate_rx) = tokio::sync::oneshot::channel();
  let ready = Ready {
    status: response.status().as_u16(),
    status_text: response
      .status()
      .canonical_reason()
      .unwrap_or("")
      .to_string(),
    headers: response
      .headers()
      .iter()
      .map(|(name, value)| {
        (
          name.as_str().to_ascii_lowercase(),
          String::from_utf8_lossy(value.as_bytes()).into_owned(),
        )
      })
      .collect(),
    gate,
  };
  if tx.send(Ok(Head::Ready(ready))).is_err() {
    // The header budget elapsed. Dropping the receiver retires the
    // connection so the abandoned request is not reused.
    h3_pool::retire(checked.id).await;
    return;
  }
  // Headers are outside this wait. Dropping the gate leaves the connection.
  tokio::select! {
    biased;
    _ = flag(&job.expired) => {
      h3_pool::retire(checked.id).await;
    }
    _ = flag(&job.cancel) => {}
    plan = gate_rx => {
      if let Ok(plan) = plan {
        forward(&mut stream, plan).await;
      }
    }
  }
}

fn build_request(job: &Job) -> Result<hyper::Request<()>, h3_pool::Fail> {
  let mut builder = hyper::Request::builder()
    .method(job.method.as_str())
    .uri(job.url.as_str());
  for (name, value) in &job.headers {
    builder = builder.header(name, value);
  }
  builder
    .body(())
    .map_err(|error| h3_pool::Fail::Type(error.to_string()))
}

async fn flag(cancel: &AtomicBool) {
  loop {
    if cancel.load(Ordering::Relaxed) {
      return;
    }
    tokio::time::sleep(Duration::from_millis(10)).await;
  }
}

fn map_failure(url: &str, error: h3_pool::Fail) -> Result<Step, HttpFailure> {
  match error {
    h3_pool::Fail::Abort => Err(HttpFailure::Abort),
    h3_pool::Fail::Type(message) => Err(HttpFailure::Type(message)),
    h3_pool::Fail::Denied { name, message } => {
      Err(HttpFailure::Denied { name, message })
    }
    h3_pool::Fail::Network(_) => {
      suppress(url);
      Ok(Step::Skip)
    }
  }
}

fn suppress(url: &str) {
  if alt_svc::lookup(url).is_some() {
    alt_svc::invalidate(url);
  } else {
    super::super::https_rr::break_endpoint(url);
  }
}

async fn finish_head(
  attempt: &mut Attempt<'_>,
  ready: Ready,
) -> Result<Step, HttpFailure> {
  if super::is_redirect(ready.status) {
    return redirect(attempt, ready).await;
  }
  deliver(attempt, ready).await?;
  Ok(Step::Delivered)
}

async fn redirect(
  attempt: &mut Attempt<'_>,
  ready: Ready,
) -> Result<Step, HttpFailure> {
  let status = ready.status;
  match attempt.redirect {
    "error" => Err(HttpFailure::Type("The redirect was rejected".to_string())),
    "manual" => {
      deliver(attempt, ready).await?;
      Ok(Step::Delivered)
    }
    _ => {
      let location = ready
        .headers
        .iter()
        .find(|(name, _)| name == "location")
        .map(|(_, value)| super::redirect_location(value.as_bytes()));
      let Some(location) = location else {
        deliver(attempt, ready).await?;
        return Ok(Step::Delivered);
      };
      drop(ready);
      if location.is_empty() {
        return Err(HttpFailure::Type(
          "The redirect URL is invalid".to_string(),
        ));
      }
      super::note_redirect(attempt.redirects)?;
      let next = url::Url::parse(attempt.url)
        .map_err(|_| HttpFailure::Type("The URL is invalid".to_string()))?
        .join(&location)
        .map_err(|_| {
          HttpFailure::Type("The redirect URL is invalid".to_string())
        })?;
      super::authorize_redirect(&next)?;
      super::drop_cross_origin_credentials(attempt.headers, attempt.url, &next);
      super::redirect_method(
        status,
        attempt.method,
        attempt.body,
        attempt.headers,
      );
      *attempt.url = next.to_string();
      *attempt.redirected = true;
      Ok(Step::Redirected)
    }
  }
}

async fn deliver(
  attempt: &Attempt<'_>,
  ready: Ready,
) -> Result<(), HttpFailure> {
  let headers = ready.headers;
  let body = HttpBody::new(Arc::clone(attempt.cancel));
  let null_body = super::is_null_body(attempt.method, ready.status);
  let encoded_body_size = super::list_content_length(&headers);
  let decoder = if null_body {
    None
  } else {
    super::super::content_coding::prepare(&headers)
  };
  if attempt
    .sender
    .send(Ok(HttpResponse {
      status: ready.status,
      status_text: ready.status_text,
      url: attempt.url.clone(),
      redirected: *attempt.redirected,
      headers,
      body: body.clone(),
      null_body,
      decoded: decoder.is_some(),
      protocol: "h3".to_string(),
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
  let _ = ready.gate.send(BodyPlan { body, decoder });
  Ok(())
}

async fn forward(
  stream: &mut h3::client::RequestStream<
    h3_quinn::BidiStream<bytes::Bytes>,
    bytes::Bytes,
  >,
  plan: BodyPlan,
) {
  let body = plan.body;
  let mut decoder = plan.decoder;
  loop {
    if !body.wait_room().await {
      return;
    }
    tokio::select! {
      biased;
      _ = flag(&body.cancel) => return,
      chunk = stream.recv_data() => {
        match chunk {
          Ok(Some(mut data)) => {
            let mut bytes = vec![0; data.remaining()];
            data.copy_to_slice(&mut bytes);
            if !push_chunk(&mut decoder, &body, &bytes) {
              return;
            }
          }
          Ok(None) => {
            finish_decoder(&mut decoder, &body);
            return;
          }
          Err(error) => {
            if error.is_h3_no_error() {
              finish_decoder(&mut decoder, &body);
            } else {
              body.emit(BodyNote::Failed(error.to_string()));
            }
            return;
          }
        }
      }
    }
  }
}

fn push_chunk(
  decoder: &mut Option<super::super::content_coding::ContentDecoder>,
  body: &HttpBody,
  bytes: &[u8],
) -> bool {
  if let Some(decoder) = decoder.as_mut() {
    match decoder.push(bytes, false) {
      Ok(decoded) if !decoded.is_empty() => {
        body.emit(BodyNote::Chunk(decoded));
        true
      }
      Ok(_) => true,
      Err(message) => {
        body.emit(BodyNote::Failed(message));
        false
      }
    }
  } else if !bytes.is_empty() {
    body.emit(BodyNote::Chunk(bytes.to_vec()));
    true
  } else {
    true
  }
}

fn finish_decoder(
  decoder: &mut Option<super::super::content_coding::ContentDecoder>,
  body: &HttpBody,
) {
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
}

//! `Request`. Bodies are buffered. A streamed request body is read from the
//! stream's queue when the stream was already filled.

use std::cell::Cell;
use std::cell::RefCell;
use std::sync::Arc;

use yuzuko_core::op::Js;
use yuzuko_core::op::OpError;
use yuzuko_core::op::host_ref;
use yuzuko_core::op::traced;
use yuzuko_core::op::traced_local;
use yuzuko_macros::op;

use crate::blob::Blob;
use crate::blob::BlobSource;
use crate::blob::BlobUrlLease;
use crate::http::fetch::Extracted;
use crate::http::fetch::Headers;
use crate::http::fetch::extract_body;
use crate::http::fetch::read_header_init;
use crate::js_buffers;
use crate::lease_blob_url;
use crate::stream::StreamBody;
use crate::util::{reject, resolve, string_value};

pub struct Prepared {
  pub method: String,
  pub url: String,
  pub headers: Vec<(String, String)>,
  pub body: BlobSource,
  pub redirect: String,
  pub integrity: String,
  pub signal: Option<v8::Global<v8::Object>>,
  /// Keeps the bytes of a `blob:` URL from the time the request was made.
  pub blob: Option<Arc<BlobUrlLease>>,
}

/// The members of a request that are kept and reported, and that change
/// nothing about how this runtime sends it.
#[derive(Clone)]
pub(crate) struct Policy {
  mode: String,
  credentials: String,
  referrer: String,
  referrer_policy: String,
  /// What `fetch` checks the response body against.
  pub(crate) integrity: String,
  keepalive: bool,
}

impl Default for Policy {
  fn default() -> Self {
    Self {
      mode: String::from("cors"),
      credentials: String::from("same-origin"),
      referrer: String::from("about:client"),
      referrer_policy: String::new(),
      integrity: String::new(),
      keepalive: false,
    }
  }
}

#[derive(yuzuko_macros::Collected)]
pub struct Request {
  method: String,
  url: String,
  redirect: String,
  cache: String,
  #[trace(skip)]
  policy: Policy,
  headers: RefCell<Option<v8::TracedReference<v8::Object>>>,
  #[trace(skip)]
  body: RefCell<Option<BlobSource>>,
  stream: RefCell<Option<v8::TracedReference<v8::Object>>>,
  stream_id: Cell<u64>,
  consumed: Cell<bool>,
  mime: String,
  signal: RefCell<Option<v8::TracedReference<v8::Object>>>,
  #[trace(skip)]
  blob: Option<Arc<BlobUrlLease>>,
}

/// The `Request` that `Yuzuko.serve` gives its handler.
#[cfg(feature = "serve")]
pub(crate) fn server_request<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  method: String,
  url: String,
  headers: Vec<(String, String)>,
  stream: Option<v8::Global<v8::Object>>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let mime = headers
    .iter()
    .find(|(name, _)| name == "content-type")
    .map(|(_, value)| value.clone())
    .unwrap_or_default();
  let request = Request {
    method,
    url,
    redirect: String::from("follow"),
    cache: String::from("default"),
    policy: Policy::default(),
    headers: RefCell::new(None),
    body: RefCell::new(None),
    stream: RefCell::new(None),
    stream_id: Cell::new(0),
    consumed: Cell::new(false),
    mime,
    signal: RefCell::new(None),
    blob: None,
  };
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, request) };
  let host = unsafe { host_ref::<Request>(scope, object) }
    .ok_or_else(|| OpError::type_("The request could not be created."))?;
  let headers =
    Headers::from_pairs(headers, crate::http::fetch::HeaderGuard::Immutable)?;
  let headers = unsafe { yuzuko_core::op::wrap_instance(scope, headers) };
  *host.get().headers.borrow_mut() = Some(traced(scope, headers));
  if let Some(stream) = stream {
    host.get().cache_stream(scope, stream);
  }
  Ok(object)
}

/// Sets the signal of a [`server_request`].
#[cfg(feature = "serve")]
pub(crate) fn set_request_signal(
  scope: &mut v8::PinScope,
  request: v8::Local<v8::Value>,
  signal: v8::Local<v8::Object>,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(request) else {
    return;
  };
  if let Some(host) = unsafe { host_ref::<Request>(scope, object) } {
    *host.get().signal.borrow_mut() = Some(traced(scope, signal));
  }
}

struct Built {
  request: Request,
}

#[op(inspect = [
  "bodyUsed",
  "headers",
  "method",
  "redirect",
  "url",
  "cache",
  "mode",
  "credentials",
  "referrer",
  "referrerPolicy",
  "integrity",
  "keepalive",
  "duplex",
  "signal",
  "body",
])]
impl Request {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    input: v8::Local<v8::Value>,
    init: Option<v8::Local<v8::Value>>,
  ) -> Result<Self, OpError> {
    Ok(build(scope, input, init)?.request)
  }

  #[getter]
  fn method(&self) -> String {
    self.method.clone()
  }

  #[getter]
  fn url(&self) -> String {
    self.url.clone()
  }

  #[getter]
  fn redirect(&self) -> String {
    self.redirect.clone()
  }

  #[getter]
  fn cache(&self) -> String {
    self.cache.clone()
  }

  #[getter]
  fn mode(&self) -> String {
    self.policy.mode.clone()
  }

  #[getter]
  fn credentials(&self) -> String {
    self.policy.credentials.clone()
  }

  #[getter]
  fn referrer(&self) -> String {
    self.policy.referrer.clone()
  }

  #[getter]
  #[rename("referrerPolicy")]
  fn referrer_policy(&self) -> String {
    self.policy.referrer_policy.clone()
  }

  #[getter]
  fn integrity(&self) -> String {
    self.policy.integrity.clone()
  }

  #[getter]
  fn keepalive(&self) -> bool {
    self.policy.keepalive
  }

  #[getter]
  fn duplex(&self) -> String {
    "half".to_string()
  }

  #[getter]
  fn headers(&self, scope: &mut v8::PinScope) -> Js {
    traced_or_undefined(scope, &self.headers)
  }

  #[getter]
  fn signal(&self, scope: &mut v8::PinScope) -> Js {
    traced_or_undefined(scope, &self.signal)
  }

  #[getter]
  fn body_used(&self) -> bool {
    self.body_is_used()
  }

  #[getter]
  fn body(&self, scope: &mut v8::PinScope) -> Js {
    if let Some(existing) = self.stream.borrow().as_ref()
      && let Some(object) = traced_local(scope, existing)
    {
      return Js::new(scope, object);
    }
    let Some(source) = self.body.borrow().clone() else {
      let value: v8::Local<v8::Value> = v8::null(scope).into();
      return Js(v8::Global::new(scope, value));
    };
    let object = crate::stream::stream_from_source(scope, source);
    self.cache_stream(scope, object.clone());
    let local = v8::Local::new(scope, &object);
    Js::new(scope, local)
  }

  fn clone(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if self.body_is_used() {
      return Err(OpError::type_("Body has already been used"));
    }
    let headers = header_pairs(scope, &self.headers);
    let parent = {
      let borrowed = self.signal.borrow();
      borrowed
        .as_ref()
        .and_then(|reference| traced_local(scope, reference))
    };
    let signal = match parent {
      Some(parent) => dependent_signal(scope, &[parent])?,
      None => dependent_signal(scope, &[])?,
    };
    let stream_id = self.stream_id.get();
    let request = Request {
      method: self.method.clone(),
      url: self.url.clone(),
      redirect: self.redirect.clone(),
      cache: self.cache.clone(),
      policy: self.policy.clone(),
      headers: RefCell::new(None),
      body: RefCell::new(if stream_id == 0 {
        self.body.borrow().clone()
      } else {
        None
      }),
      stream: RefCell::new(None),
      stream_id: Cell::new(0),
      consumed: Cell::new(false),
      mime: self.mime.clone(),
      signal: RefCell::new(None),
      blob: self.blob.clone(),
    };
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, request) };
    let host = unsafe { host_ref::<Request>(scope, object) }.unwrap();
    host.get().install_headers(scope, headers, None)?;
    *host.get().signal.borrow_mut() = Some(traced(scope, signal));
    if stream_id != 0 {
      let (left, right) = crate::stream::tee_pair(scope, stream_id)?;
      self.cache_stream(scope, left);
      host.get().cache_stream(scope, right);
    }
    Ok(Js::new(scope, object))
  }

  #[promise]
  fn text(&self, scope: &mut v8::PinScope) -> Js {
    self.consume(scope, resolve_text)
  }

  #[promise]
  fn array_buffer(&self, scope: &mut v8::PinScope) -> Js {
    self.consume(scope, |scope, bytes| {
      let buffer = js_buffers::array_buffer(scope, bytes);
      let value: v8::Local<v8::Value> = buffer.into();
      resolve(scope, value)
    })
  }

  #[promise]
  fn bytes(&self, scope: &mut v8::PinScope) -> Js {
    self.consume(scope, |scope, bytes| {
      let view = js_buffers::uint8_array(scope, bytes);
      let value: v8::Local<v8::Value> = view.into();
      resolve(scope, value)
    })
  }

  #[promise]
  fn blob(&self, scope: &mut v8::PinScope) -> Js {
    let mime = crate::http::fetch::header_list_value(
      &header_pairs(scope, &self.headers),
      "content-type",
    );
    self.consume(scope, move |scope, bytes| {
      let blob = unsafe {
        yuzuko_core::op::wrap_instance(scope, Blob::from_parts(bytes, mime))
      };
      let value: v8::Local<v8::Value> = blob.into();
      resolve(scope, value)
    })
  }

  #[promise]
  fn json(&self, scope: &mut v8::PinScope) -> Js {
    self.consume(scope, |scope, bytes| {
      let text = crate::blob::decode_utf8(&bytes);
      let Some(source) = v8::String::new(scope, &text) else {
        return reject(scope, OpError::type_("JSON text is too large"));
      };
      match v8::json::parse(scope, source) {
        Some(value) => resolve(scope, value),
        None => reject_syntax(scope),
      }
    })
  }

  #[rename("textStream")]
  fn text_stream(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if self.body_is_used() {
      return Err(OpError::type_("Body has already been used"));
    }
    let null_body =
      self.stream.borrow().is_none() && self.body.borrow().is_none();
    if null_body {
      let stream = crate::stream::stream_from_bytes(scope, Vec::new());
      let local = v8::Local::new(scope, &stream);
      let value: v8::Local<v8::Value> = local.into();
      return Ok(Js(v8::Global::new(scope, value)));
    }
    let body = self.body_get_impl(scope);
    let local = v8::Local::new(scope, &body.0);
    let object = v8::Local::<v8::Object>::try_from(local)
      .map_err(|_| OpError::type_("The body is not a stream"))?;
    let decoded = crate::stream::text_stream_from_body(scope, object)?;
    let decoded = v8::Local::new(scope, &decoded);
    Ok(Js::new(scope, decoded))
  }

  #[promise]
  fn form_data(&self, scope: &mut v8::PinScope) -> Js {
    let mime = crate::http::fetch::header_list_value(
      &header_pairs(scope, &self.headers),
      "content-type",
    );
    let null_body = self.stream_id.get() == 0 && self.body.borrow().is_none();
    if null_body && mime.to_ascii_lowercase().starts_with("multipart/form-data")
    {
      return reject(scope, OpError::type_("The multipart body is incomplete"));
    }
    self.consume(scope, move |scope, bytes| {
      match crate::http::form::parse(&mime, &bytes) {
        Ok(form) => {
          let object = crate::http::form::wrap(scope, form);
          let value: v8::Local<v8::Value> = object.into();
          resolve(scope, value)
        }
        Err(error) => reject(scope, error),
      }
    })
  }
}

impl Request {
  fn install_headers(
    &self,
    scope: &mut v8::PinScope,
    pairs: Vec<(String, String)>,
    content_type: Option<String>,
  ) -> Result<(), OpError> {
    let headers =
      Headers::from_pairs(pairs, crate::http::fetch::HeaderGuard::Request)?;
    if let Some(mime) = content_type
      && !headers.contains("content-type")
    {
      headers.append_pair("content-type".to_string(), mime)?;
    }
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, headers) };
    *self.headers.borrow_mut() = Some(traced(scope, object));
    Ok(())
  }

  fn cache_stream(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Global<v8::Object>,
  ) {
    let id = crate::stream::stream_id_of(scope, &object).unwrap_or(0);
    let local = v8::Local::new(scope, &object);
    *self.stream.borrow_mut() = Some(traced(scope, local));
    self.stream_id.set(id);
  }

  fn body_is_used(&self) -> bool {
    self.consumed.get() || crate::stream::is_disturbed(self.stream_id.get())
  }

  fn take_body(&self, scope: &mut v8::PinScope) -> Result<StreamBody, OpError> {
    if self.body_is_used() {
      return Err(OpError::type_("Body has already been used"));
    }
    if self.stream_id.get() == 0 {
      let file = self.body.borrow().as_ref().map(BlobSource::is_file);
      match file {
        // A null body reads as empty and stays undisturbed.
        None => return Ok(StreamBody::Ready(Vec::new())),
        Some(false) => {
          self.consumed.set(true);
          let source = self.body.borrow_mut().take();
          let bytes = source.map(|source| source.read_all());
          // Bytes in memory cannot fail to read.
          return Ok(StreamBody::Ready(
            bytes.and_then(Result::ok).unwrap_or_default(),
          ));
        }
        Some(true) => {
          if let Some(source) = self.body.borrow_mut().take() {
            let object = crate::stream::stream_from_source(scope, source);
            self.cache_stream(scope, object);
          }
        }
      }
    }
    let body = crate::stream::read_stream_bytes(scope, self.stream_id.get())?;
    self.consumed.set(true);
    Ok(body)
  }

  /// The body `fetch` sends. Bytes on disk stay unread.
  fn outgoing_body(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<BlobSource, OpError> {
    let id = self.stream_id.get();
    if id == 0 {
      if self.body.borrow().is_some() {
        self.consumed.set(true);
      }
      let source = self.body.borrow_mut().take();
      return Ok(source.unwrap_or_else(|| BlobSource::from_vec(Vec::new())));
    }
    if let Some(source) = crate::stream::take_file_source(scope, id) {
      self.consumed.set(true);
      return Ok(source);
    }
    match self.take_body(scope)? {
      StreamBody::Ready(bytes) => Ok(BlobSource::from_vec(bytes)),
      StreamBody::Pending(_) => Err(OpError::type_("The body is not buffered")),
    }
  }

  /// Settles a body method with `finish` once the bytes are here.
  fn consume(
    &self,
    scope: &mut v8::PinScope,
    finish: impl FnOnce(&mut v8::PinScope, Vec<u8>) -> Js + 'static,
  ) -> Js {
    match self.take_body(scope) {
      Ok(StreamBody::Ready(bytes)) => finish(scope, bytes),
      Ok(StreamBody::Pending(promise)) => follow_body(scope, promise, finish),
      Err(error) => reject(scope, error),
    }
  }
}

pub fn is_request(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return false;
  };
  unsafe { host_ref::<Request>(scope, object) }.is_some()
}

/// Method and URL of a `Request`. Cache storage records these and not the
/// request's `AbortSignal`.
pub(crate) fn request_method_url(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(String, String), OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("Cache.put requires a Request"))?;
  let request = unsafe { host_ref::<Request>(scope, object) }
    .ok_or_else(|| OpError::type_("Cache.put requires a Request"))?;
  let request = request.get();
  Ok((request.method.clone(), request.url.clone()))
}

pub(crate) fn ensure_default_headers(headers: &mut Vec<(String, String)>) {
  let has = |headers: &[(String, String)], wanted: &str| {
    headers
      .iter()
      .any(|(name, _)| name.eq_ignore_ascii_case(wanted))
  };
  // A Range request is not compressed. Fetch sets Accept-Encoding to identity.
  let encoding = if has(headers, "range") {
    "identity"
  } else {
    "gzip, deflate, br, zstd"
  };
  for (name, value) in [
    ("accept", "*/*"),
    ("accept-language", "*"),
    ("accept-encoding", encoding),
    // What `navigator.userAgent` returns.
    ("user-agent", concat!("Yuzuko/", env!("CARGO_PKG_VERSION"))),
  ] {
    if !has(headers, name) {
      headers.push((name.to_string(), value.to_string()));
    }
  }
}

pub fn prepare_fetch(
  scope: &mut v8::PinScope,
  input: v8::Local<v8::Value>,
  init: Option<v8::Local<v8::Value>>,
) -> Result<Prepared, OpError> {
  let built = build(scope, input, init)?;
  let signal = {
    let borrowed = built.request.signal.borrow();
    borrowed
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
      .map(|value| v8::Global::new(scope, value))
  };
  let mut headers = header_pairs(scope, &built.request.headers);
  if built.request.url.starts_with("http://")
    || built.request.url.starts_with("https://")
  {
    ensure_default_headers(&mut headers);
  }
  let body = built.request.outgoing_body(scope)?;
  Ok(Prepared {
    method: built.request.method,
    url: built.request.url,
    headers,
    body,
    redirect: built.request.redirect,
    integrity: built.request.policy.integrity,
    signal,
    blob: built.request.blob,
  })
}

fn build(
  scope: &mut v8::PinScope,
  input: v8::Local<v8::Value>,
  init: Option<v8::Local<v8::Value>>,
) -> Result<Built, OpError> {
  let init_object = match init {
    Some(value) if !value.is_null_or_undefined() => Some(
      v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| OpError::type_("Request init is not an object"))?,
    ),
    _ => None,
  };
  let source = snapshot_source(scope, input)?;
  let mut method = source
    .as_ref()
    .map(|request| request.method.clone())
    .unwrap_or_else(|| "GET".to_string());
  if let Some(object) = init_object
    && let Some(value) =
      yuzuko_core::dictionary_member(scope, object, "method")?
  {
    method = string_value(scope, value)?;
  }
  method = normalize_method(&method)?;
  let url = if let Some(source) = source.as_ref() {
    source.url.clone()
  } else {
    let text = string_value(scope, input)?;
    resolve_request_url(&text)?
  };
  let mut redirect = source
    .as_ref()
    .map(|request| request.redirect.clone())
    .unwrap_or_else(|| "follow".to_string());
  let mut cache = source
    .as_ref()
    .map(|request| request.cache.clone())
    .unwrap_or_else(|| "default".to_string());
  let mut policy = source
    .as_ref()
    .map(|request| request.policy.clone())
    .unwrap_or_default();
  let mut duplex = None;
  if let Some(object) = init_object {
    if let Some(value) =
      yuzuko_core::dictionary_member(scope, object, "redirect")?
    {
      redirect = string_value(scope, value)?;
    }
    if let Some(value) = yuzuko_core::dictionary_member(scope, object, "cache")?
    {
      cache = string_value(scope, value)?;
    }
    read_policy(scope, object, &mut policy)?;
    if let Some(value) =
      yuzuko_core::dictionary_member(scope, object, "window")?
      && !value.is_null()
    {
      return Err(OpError::type_("Window can only be null"));
    }
    if let Some(value) =
      yuzuko_core::dictionary_member(scope, object, "priority")?
    {
      validate_priority(&string_value(scope, value)?)?;
    }
    if let Some(value) =
      yuzuko_core::dictionary_member(scope, object, "duplex")?
    {
      let text = string_value(scope, value)?;
      if text != "half" {
        return Err(OpError::type_("The duplex mode is invalid"));
      }
      duplex = Some(text);
    }
  }
  validate_enums(&cache, &redirect)?;
  let init_headers = match init_object {
    Some(object) => yuzuko_core::dictionary_member(scope, object, "headers")?,
    None => None,
  };
  let pairs = if let Some(value) = init_headers {
    read_header_init(scope, Some(value))?
  } else if let Some(source) = source.as_ref() {
    source.headers.clone()
  } else {
    Vec::new()
  };
  let init_body = match init_object {
    Some(object) => yuzuko_core::dictionary_member(scope, object, "body")?
      .filter(|value| !value.is_null_or_undefined()),
    None => None,
  };
  let source_has_body = source.as_ref().is_some_and(|request| request.has_body);
  if (init_body.is_some() || source_has_body)
    && matches!(method.as_str(), "GET" | "HEAD")
  {
    return Err(OpError::type_("A GET or HEAD request cannot have a body"));
  }
  let mut took_source_body = false;
  let mut stream_body = None;
  let extracted = if init_body.is_some() {
    extract_body(scope, init_body)?
  } else if source_has_body {
    let source = source.as_ref().unwrap();
    if source.body_used || source.locked {
      return Err(OpError::type_("Body has already been used"));
    }
    took_source_body = true;
    if let Some(body) = source.body.clone() {
      Some(Extracted::Source(body, None))
    } else {
      stream_body = source.stream.clone();
      None
    }
  } else {
    None
  };
  let (bytes, content_type) = match extracted {
    Some(Extracted::Source(body, mime)) => (Some(body), mime),
    Some(Extracted::Stream(object, mime)) => {
      if duplex.as_deref() != Some("half") {
        return Err(OpError::type_("A streamed body requires duplex \"half\""));
      }
      let id = crate::stream::stream_id_of(scope, &object).unwrap_or(0);
      if id == 0
        || crate::stream::is_disturbed(id)
        || crate::stream::is_locked(id)
      {
        return Err(OpError::type_("Body has already been used"));
      }
      stream_body = Some(object);
      (None, mime)
    }
    None => (None, None),
  };
  let signal = request_signal(scope, init_object, source.as_ref())?;
  let (header_object, mime) = guarded_headers(scope, pairs, content_type)?;
  let blob = match source.as_ref() {
    Some(source) => source.blob.clone(),
    None if url.starts_with("blob:") => lease_blob_url(&url).map(Arc::new),
    None => None,
  };
  let request = Request {
    method,
    url,
    redirect,
    cache,
    policy,
    headers: RefCell::new(Some(traced(
      scope,
      v8::Local::new(scope, &header_object),
    ))),
    body: RefCell::new(bytes),
    stream: RefCell::new(None),
    stream_id: Cell::new(0),
    consumed: Cell::new(false),
    mime,
    signal: RefCell::new(Some(traced(scope, v8::Local::new(scope, &signal)))),
    blob,
  };
  if let Some(stream) = stream_body {
    request.cache_stream(scope, stream);
  }
  if took_source_body {
    disturb_source(scope, input);
  }
  Ok(Built { request })
}

pub(crate) fn validate_priority(value: &str) -> Result<(), OpError> {
  if matches!(value, "high" | "low" | "auto") {
    Ok(())
  } else {
    Err(OpError::type_("The priority is invalid"))
  }
}

struct SourceSnap {
  method: String,
  url: String,
  redirect: String,
  cache: String,
  policy: Policy,
  has_body: bool,
  body_used: bool,
  locked: bool,
  body: Option<BlobSource>,
  stream: Option<v8::Global<v8::Object>>,
  headers: Vec<(String, String)>,
  signal: Option<v8::Global<v8::Object>>,
  blob: Option<Arc<BlobUrlLease>>,
}

fn snapshot_source(
  scope: &mut v8::PinScope,
  input: v8::Local<v8::Value>,
) -> Result<Option<SourceSnap>, OpError> {
  let Some(host) = request_host(scope, input) else {
    return Ok(None);
  };
  let request = host.get();
  let signal = {
    let borrowed = request.signal.borrow();
    borrowed
      .as_ref()
      .and_then(|reference| traced_local(scope, reference))
      .map(|value| v8::Global::new(scope, value))
  };
  let headers = header_pairs(scope, &request.headers);
  Ok(Some(SourceSnap {
    method: request.method.clone(),
    url: request.url.clone(),
    redirect: request.redirect.clone(),
    cache: request.cache.clone(),
    policy: request.policy.clone(),
    has_body: request.body.borrow().is_some() || request.stream_id.get() != 0,
    body_used: request.body_is_used(),
    locked: crate::stream::is_locked(request.stream_id.get()),
    body: request.body.borrow().clone(),
    stream: request.stream.borrow().as_ref().and_then(|stored| {
      traced_local(scope, stored).map(|object| v8::Global::new(scope, object))
    }),
    headers,
    signal,
    blob: request.blob.clone(),
  }))
}

fn request_host(
  scope: &mut v8::PinScope,
  input: v8::Local<v8::Value>,
) -> Option<yuzuko_core::op::HostRef<Request>> {
  let object = v8::Local::<v8::Object>::try_from(input).ok()?;
  unsafe { host_ref::<Request>(scope, object) }
}

fn disturb_source(scope: &mut v8::PinScope, input: v8::Local<v8::Value>) {
  let Some(host) = request_host(scope, input) else {
    return;
  };
  host.get().consumed.set(true);
}

fn guarded_headers(
  scope: &mut v8::PinScope,
  pairs: Vec<(String, String)>,
  content_type: Option<String>,
) -> Result<(v8::Global<v8::Object>, String), OpError> {
  let headers =
    Headers::from_pairs(pairs, crate::http::fetch::HeaderGuard::Request)?;
  if let Some(mime) = content_type
    && !headers.contains("content-type")
  {
    headers.append_pair("content-type".to_string(), mime)?;
  }
  let mime = headers
    .snapshot()
    .into_iter()
    .find(|(name, _)| name == "content-type")
    .map(|(_, value)| value)
    .unwrap_or_default();
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, headers) };
  Ok((v8::Global::new(scope, object), mime))
}

fn request_signal(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Object>>,
  source: Option<&SourceSnap>,
) -> Result<v8::Global<v8::Object>, OpError> {
  let parent = if let Some(object) = init
    && let Some(value) =
      yuzuko_core::dictionary_member(scope, object, "signal")?
  {
    if value.is_null() {
      None
    } else {
      let object = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| OpError::type_("The abort signal is invalid"))?;
      Some(object)
    }
  } else if let Some(source) = source {
    source
      .signal
      .as_ref()
      .map(|signal| v8::Local::new(scope, signal))
  } else {
    None
  };
  let signal = match parent {
    Some(parent) => dependent_signal(scope, &[parent])?,
    None => dependent_signal(scope, &[])?,
  };
  Ok(v8::Global::new(scope, signal))
}

pub(crate) fn normalize_method(method: &str) -> Result<String, OpError> {
  if method.is_empty()
    || !method.bytes().all(|byte| {
      byte.is_ascii_alphanumeric()
        || matches!(
          byte,
          b'!'
            | b'#'
            | b'$'
            | b'%'
            | b'&'
            | b'\''
            | b'*'
            | b'+'
            | b'-'
            | b'.'
            | b'^'
            | b'_'
            | b'`'
            | b'|'
            | b'~'
        )
    })
  {
    return Err(OpError::type_("The method is invalid"));
  }
  if method.eq_ignore_ascii_case("delete")
    || method.eq_ignore_ascii_case("get")
    || method.eq_ignore_ascii_case("head")
    || method.eq_ignore_ascii_case("options")
    || method.eq_ignore_ascii_case("post")
    || method.eq_ignore_ascii_case("put")
  {
    Ok(method.to_ascii_uppercase())
  } else {
    Ok(method.to_string())
  }
}

/// The members of `init` that [`Policy`] keeps.
pub(crate) fn read_policy(
  scope: &mut v8::PinScope,
  init: v8::Local<v8::Object>,
  policy: &mut Policy,
) -> Result<(), OpError> {
  let text = |scope: &mut v8::PinScope, name: &str| {
    yuzuko_core::dictionary_member(scope, init, name)?
      .map(|value| string_value(scope, value))
      .transpose()
  };
  if let Some(value) = text(scope, "credentials")? {
    if !matches!(value.as_str(), "omit" | "same-origin" | "include") {
      return Err(OpError::type_("The request credentials mode is invalid"));
    }
    policy.credentials = value;
  }
  if let Some(value) = text(scope, "mode")? {
    if !matches!(value.as_str(), "cors" | "no-cors" | "same-origin") {
      return Err(OpError::type_("The request mode is invalid"));
    }
    policy.mode = value;
  }
  if let Some(value) = text(scope, "referrer")? {
    policy.referrer = if value.is_empty() || value == "about:client" {
      value
    } else {
      resolve_request_url(&value)?
    };
  }
  if let Some(value) = text(scope, "referrerPolicy")? {
    if !matches!(
      value.as_str(),
      "" | "no-referrer"
        | "no-referrer-when-downgrade"
        | "same-origin"
        | "origin"
        | "strict-origin"
        | "origin-when-cross-origin"
        | "strict-origin-when-cross-origin"
        | "unsafe-url"
    ) {
      return Err(OpError::type_("The referrer policy is invalid"));
    }
    policy.referrer_policy = value;
  }
  if let Some(value) = text(scope, "integrity")? {
    policy.integrity = value;
  }
  if let Some(value) = yuzuko_core::dictionary_member(scope, init, "keepalive")?
  {
    policy.keepalive = value.boolean_value(scope);
  }
  Ok(())
}

pub(crate) fn validate_enums(
  cache: &str,
  redirect: &str,
) -> Result<(), OpError> {
  if !matches!(
    cache,
    "default"
      | "no-store"
      | "reload"
      | "no-cache"
      | "force-cache"
      | "only-if-cached"
  ) {
    return Err(OpError::type_("The request cache mode is invalid"));
  }
  if !matches!(redirect, "follow" | "error" | "manual") {
    return Err(OpError::type_("The request redirect mode is invalid"));
  }
  Ok(())
}

fn resolve_request_url(input: &str) -> Result<String, OpError> {
  let url = if let Ok(url) = url::Url::parse(input) {
    url
  } else {
    let Some(base) = yuzuko_core::entry_url() else {
      return Err(OpError::type_("The URL is invalid"));
    };
    let base = url::Url::parse(&base)
      .map_err(|_| OpError::type_("The URL is invalid"))?;
    base
      .join(input)
      .map_err(|_| OpError::type_("The URL is invalid"))?
  };
  if !url.username().is_empty() || url.password().is_some() {
    return Err(OpError::type_("The URL contains credentials"));
  }
  Ok(url.to_string())
}

fn dependent_signal<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  sources: &[v8::Local<'_, v8::Object>],
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let rooted = sources
    .iter()
    .map(|source| v8::Global::new(scope, *source))
    .collect::<Vec<_>>();
  let captured = {
    v8::tc_scope!(let tc, scope);
    let locals = rooted
      .iter()
      .map(|source| v8::Local::new(tc, source))
      .collect::<Vec<_>>();
    match call_abort_signal_any(tc, &locals) {
      Some(signal) => Ok(v8::Global::new(tc, signal)),
      None => Err(tc.exception().map(|value| v8::Global::new(tc, value))),
    }
  };
  match captured {
    Ok(signal) => Ok(v8::Local::new(scope, signal)),
    Err(Some(thrown)) => Err(OpError::Thrown(Box::new(thrown))),
    Err(None) => Err(OpError::type_("The abort signal is invalid")),
  }
}

fn call_abort_signal_any<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  sources: &[v8::Local<'s, v8::Object>],
) -> Option<v8::Local<'s, v8::Object>> {
  let ctor = yuzuko_core::intrinsics::intrinsic_function(scope, "AbortSignal")?;
  let any =
    yuzuko_core::intrinsics::intrinsic_function(scope, "AbortSignal.any")?;
  let list = v8::Array::new(scope, sources.len() as i32);
  for (index, source) in sources.iter().enumerate() {
    let value: v8::Local<v8::Value> = (*source).into();
    yuzuko_core::define_element(scope, list.into(), index as u32, value);
  }
  let list: v8::Local<v8::Value> = list.into();
  let value = any.call(scope, ctor.into(), &[list])?;
  v8::Local::<v8::Object>::try_from(value).ok()
}

fn header_pairs(
  scope: &mut v8::PinScope,
  headers: &RefCell<Option<v8::TracedReference<v8::Object>>>,
) -> Vec<(String, String)> {
  let object = {
    let borrowed = headers.borrow();
    match borrowed.as_ref() {
      Some(reference) => traced_local(scope, reference),
      None => None,
    }
  };
  let Some(object) = object else {
    return Vec::new();
  };
  unsafe { host_ref::<Headers>(scope, object) }
    .map(|headers| headers.get().snapshot())
    .unwrap_or_default()
}

fn traced_or_undefined(
  scope: &mut v8::PinScope,
  reference: &RefCell<Option<v8::TracedReference<v8::Object>>>,
) -> Js {
  let value = reference
    .borrow()
    .as_ref()
    .and_then(|reference| traced_local(scope, reference))
    .map(v8::Local::<v8::Value>::from)
    .unwrap_or_else(|| v8::undefined(scope).into());
  Js(v8::Global::new(scope, value))
}

fn follow_body(
  scope: &mut v8::PinScope,
  promise: v8::Global<v8::Promise>,
  finish: impl FnOnce(&mut v8::PinScope, Vec<u8>) -> Js + 'static,
) -> Js {
  let resolver = yuzuko_core::op::resolver(scope);
  let outer = resolver.get_promise(scope);
  let stored = v8::Global::new(scope, resolver);
  crate::stream::when_stream_bytes(scope, promise, move |scope, result| {
    let resolver = v8::Local::new(scope, &stored);
    match result {
      Ok(bytes) => {
        let settled = finish(scope, bytes);
        let settled = v8::Local::new(scope, &settled.0);
        resolver.resolve(scope, settled);
      }
      Err(error) => {
        let error = v8::Local::new(scope, &error);
        resolver.reject(scope, error);
      }
    }
  });
  Js::new(scope, outer)
}

fn resolve_text(scope: &mut v8::PinScope, bytes: Vec<u8>) -> Js {
  let text = crate::blob::decode_utf8(&bytes);
  match yuzuko_core::op::string_or_range_error(scope, &text) {
    Ok(text) => resolve(scope, text.into()),
    Err(_) => reject(scope, OpError::range("Invalid string length")),
  }
}

fn reject_syntax(scope: &mut v8::PinScope) -> Js {
  let resolver = yuzuko_core::op::resolver(scope);
  let message = v8::String::new(scope, "The response is not JSON").unwrap();
  resolver.reject(scope, v8::Exception::syntax_error(scope, message));
  let promise = resolver.get_promise(scope);
  Js::new(scope, promise)
}

pub fn install(scope: &mut v8::PinScope) {
  Request::install(scope);
}

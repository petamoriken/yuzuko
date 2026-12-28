//! `fetch`, `Headers`, `Request`, and `Response`.
//!
//! The runtime uses the unrestricted fetch posture: no forbidden headers or
//! methods, no CORS, and `redirect: "manual"` returns the redirect response.
//! `file:` stays under the entry directory and is read when the body is pulled.
//! `http:` and `https:` use the network client.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use yuzuko_core::SequenceIterator;
use yuzuko_core::op::Js;
use yuzuko_core::op::New;
use yuzuko_core::op::OpError;
use yuzuko_core::op::traced;
use yuzuko_core::op::traced_local;
use yuzuko_macros::op;

use crate::blob::Blob;
use crate::js_buffers;
use crate::stream::StreamBody;
use crate::util::iterator_result;

struct AbortWatch {
  cancel: Arc<AtomicBool>,
  stream: Cell<u64>,
  reason: RefCell<Option<v8::Global<v8::Value>>>,
  signal: v8::Global<v8::Object>,
  /// Keeps the signal's weak abort algorithm alive while the watch lasts.
  algorithm: Option<v8::Global<v8::Function>>,
}

/// Owns one `ABORT_FLAGS` entry, which keeps the signal alive. It moves with
/// the request and then the response body, and dropping it ends the watch.
struct AbortGuard(u64);

impl Drop for AbortGuard {
  fn drop(&mut self) {
    let watch = ABORT_FLAGS.try_with(|slot| slot.borrow_mut().remove(&self.0));
    drop(watch);
  }
}

struct PendingResource {
  /// Held until the body ends, so an abort can still error its stream.
  _abort: Option<AbortGuard>,
  name: String,
  fetch_start: f64,
  response_start: f64,
  protocol: String,
  status: u16,
  content_type: String,
  decoded: u64,
  encoded: Option<u64>,
}

thread_local! {
  static ABORT_FLAGS: RefCell<HashMap<u64, AbortWatch>> =
    RefCell::new(HashMap::new());
  static PENDING_RESOURCES: RefCell<HashMap<u64, PendingResource>> =
    RefCell::new(HashMap::new());
}

pub(crate) fn clear_pending_resources() {
  // Dropping a resource borrows `ABORT_FLAGS`, so take the map out first.
  let pending = PENDING_RESOURCES
    .with(|pending| std::mem::take(&mut *pending.borrow_mut()));
  drop(pending);
}

static NEXT_ABORT: AtomicU64 = AtomicU64::new(1);

pub(super) struct Loaded {
  pub(super) source: crate::blob::BlobSource,
  pub(super) mime: String,
  url: String,
  pub(super) status: u16,
  pub(super) status_text: &'static str,
  content_length: Option<u64>,
  pub(super) content_range: Option<String>,
  /// Range responses include `Content-Type` even when the blob type is empty.
  force_type: bool,
}

impl Loaded {
  fn new(source: crate::blob::BlobSource, mime: String, url: String) -> Self {
    Self {
      source,
      mime,
      url,
      status: 200,
      status_text: "OK",
      content_length: None,
      content_range: None,
      force_type: false,
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeaderGuard {
  None,
  Immutable,
  Request,
  RequestNoCors,
  Response,
}

#[derive(yuzuko_macros::Collected)]
pub struct Headers {
  pairs: RefCell<Vec<(String, String)>>,
  #[trace(skip)]
  guard: HeaderGuard,
}

impl Headers {
  pub(crate) fn from_pairs(
    pairs: Vec<(String, String)>,
    guard: HeaderGuard,
  ) -> Result<Self, OpError> {
    let headers = Self {
      pairs: RefCell::new(Vec::new()),
      guard,
    };
    if guard == HeaderGuard::Immutable {
      *headers.pairs.borrow_mut() = pairs;
      return Ok(headers);
    }
    for (name, value) in pairs {
      headers.append_pair(name, value)?;
    }
    Ok(headers)
  }

  pub(crate) fn snapshot(&self) -> Vec<(String, String)> {
    self.pairs.borrow().clone()
  }

  pub(crate) fn contains(&self, name: &str) -> bool {
    self.pairs.borrow().iter().any(|(key, _)| key == name)
  }

  pub(crate) fn append_pair(
    &self,
    name: String,
    value: String,
  ) -> Result<(), OpError> {
    let name = normalize_header(&name)?;
    let value = normalize_value(&value)?;
    if !self.allow(&name, &value)? {
      return Ok(());
    }
    if self.guard == HeaderGuard::RequestNoCors {
      let temporary = self.combined(&name, &value);
      if !is_no_cors_safelisted(&name, &temporary) {
        return Ok(());
      }
    }
    self.pairs.borrow_mut().push((name, value));
    self.strip_privileged();
    Ok(())
  }

  pub(crate) fn set_pair(
    &self,
    name: String,
    value: String,
  ) -> Result<(), OpError> {
    let name = normalize_header(&name)?;
    let value = normalize_value(&value)?;
    if !self.allow(&name, &value)? {
      return Ok(());
    }
    if self.guard == HeaderGuard::RequestNoCors
      && !is_no_cors_safelisted(&name, &value)
    {
      return Ok(());
    }
    {
      let mut pairs = self.pairs.borrow_mut();
      pairs.retain(|(key, _)| key != &name);
      pairs.push((name, value));
    }
    self.strip_privileged();
    Ok(())
  }

  pub(crate) fn delete_name(&self, name: String) -> Result<(), OpError> {
    let name = normalize_header(&name)?;
    if !self.allow(&name, "")? {
      return Ok(());
    }
    if self.guard == HeaderGuard::RequestNoCors
      && !is_no_cors_name(&name)
      && name != "range"
    {
      return Ok(());
    }
    self.pairs.borrow_mut().retain(|(key, _)| key != &name);
    self.strip_privileged();
    Ok(())
  }

  fn allow(&self, name: &str, value: &str) -> Result<bool, OpError> {
    match self.guard {
      HeaderGuard::Immutable => Err(OpError::type_("Headers are immutable")),
      HeaderGuard::Request if is_forbidden_request_header(name, value) => {
        Ok(false)
      }
      _ => Ok(true),
    }
  }

  fn combined(&self, name: &str, value: &str) -> String {
    let pairs = self.pairs.borrow();
    if !pairs.iter().any(|(key, _)| key == name) {
      return value.to_string();
    }
    let current = pairs
      .iter()
      .filter(|(key, _)| key == name)
      .map(|(_, item)| item.as_str())
      .collect::<Vec<_>>()
      .join(", ");
    format!("{current}, {value}")
  }

  fn strip_privileged(&self) {
    if self.guard == HeaderGuard::RequestNoCors {
      self.pairs.borrow_mut().retain(|(key, _)| key != "range");
    }
  }
}

#[op]
impl Headers {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    init: Option<v8::Local<v8::Value>>,
  ) -> Result<Headers, OpError> {
    let pairs = read_header_init(scope, init)?;
    Headers::from_pairs(pairs, HeaderGuard::None)
  }

  fn get(&self, name: String) -> Result<JsPending, OpError> {
    let name = normalize_header(&name)?;
    let joined = self
      .pairs
      .borrow()
      .iter()
      .filter(|(key, _)| key == &name)
      .map(|(_, value)| value.as_str())
      .collect::<Vec<_>>()
      .join(", ");
    if joined.is_empty()
      && !self.pairs.borrow().iter().any(|(key, _)| key == &name)
    {
      Ok(JsPending::Null)
    } else {
      Ok(JsPending::Text(joined))
    }
  }

  fn has(&self, name: String) -> Result<bool, OpError> {
    let name = normalize_header(&name)?;
    Ok(self.pairs.borrow().iter().any(|(key, _)| key == &name))
  }

  fn set(&self, name: String, value: String) -> Result<(), OpError> {
    self.set_pair(name, value)
  }

  fn append(&self, name: String, value: String) -> Result<(), OpError> {
    self.append_pair(name, value)
  }

  fn delete(&self, name: String) -> Result<(), OpError> {
    self.delete_name(name)
  }

  #[rename("getSetCookie")]
  fn get_set_cookie(&self, scope: &mut v8::PinScope) -> Js {
    let pairs = self.pairs.borrow();
    let values = pairs
      .iter()
      .filter(|(name, _)| name == "set-cookie")
      .map(|(_, value)| value.as_str())
      .collect::<Vec<_>>();
    let array = v8::Array::new(scope, values.len() as i32);
    for (index, value) in values.iter().enumerate() {
      let text = v8::String::new(scope, value).unwrap();
      yuzuko_core::define_element(
        scope,
        array.into(),
        index as u32,
        text.into(),
      );
    }
    Js::new(scope, array)
  }

  fn for_each(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
    callback: v8::Local<v8::Value>,
    this_arg: Option<v8::Local<v8::Value>>,
  ) {
    let Ok(callback) = v8::Local::<v8::Function>::try_from(callback) else {
      yuzuko_core::op::OpException::throw(
        OpError::type_("Headers.forEach requires a function"),
        scope,
      );
      return;
    };
    let receiver = this_arg.unwrap_or_else(|| v8::undefined(scope).into());
    let pairs = sorted_combined(&self.pairs.borrow());
    for (name, value) in pairs {
      let Some(name) = v8::String::new(scope, &name) else {
        return;
      };
      let Some(value) = v8::String::new(scope, &value) else {
        return;
      };
      if callback
        .call(scope, receiver, &[value.into(), name.into(), object.into()])
        .is_none()
      {
        return;
      }
    }
  }

  fn entries(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) -> Js {
    header_iterator(scope, object, HeaderIterKind::Entries)
  }

  fn keys(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) -> Js {
    header_iterator(scope, object, HeaderIterKind::Keys)
  }

  fn values(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) -> Js {
    header_iterator(scope, object, HeaderIterKind::Values)
  }
}

enum JsPending {
  Null,
  Text(String),
}

#[derive(Clone, Copy)]
enum HeaderIterKind {
  Entries,
  Keys,
  Values,
}

#[derive(yuzuko_macros::Collected)]
#[collected(name = "Headers Iterator")]
struct HeaderIter {
  headers: v8::TracedReference<v8::Object>,
  index: Cell<usize>,
  #[trace(skip)]
  kind: HeaderIterKind,
}

#[op(name = "Headers Iterator")]
impl HeaderIter {
  fn next(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let object = traced_local(scope, &self.headers)
      .ok_or_else(|| OpError::type_("illegal invocation"))?;
    let host = unsafe { yuzuko_core::op::host_ref::<Headers>(scope, object) }
      .ok_or_else(|| OpError::type_("illegal invocation"))?;
    // The index walks the sorted list as it exists on each step. A deletion
    // or insertion changes later slots, which is the iteration the tests lock.
    let pairs = sorted_combined(&host.get().pairs.borrow());
    let index = self.index.get();
    if index >= pairs.len() {
      return Ok(iterator_result(scope, true, v8::undefined(scope).into()));
    }
    self.index.set(index + 1);
    let (name, value) = &pairs[index];
    let Some(name) = v8::String::new(scope, name) else {
      return Ok(iterator_result(scope, true, v8::undefined(scope).into()));
    };
    let Some(value) = v8::String::new(scope, value) else {
      return Ok(iterator_result(scope, true, v8::undefined(scope).into()));
    };
    let item = match self.kind {
      HeaderIterKind::Entries => {
        let array = v8::Array::new(scope, 2);
        yuzuko_core::define_element(scope, array.into(), 0, name.into());
        yuzuko_core::define_element(scope, array.into(), 1, value.into());
        array.into()
      }
      HeaderIterKind::Keys => name.into(),
      HeaderIterKind::Values => value.into(),
    };
    Ok(iterator_result(scope, false, item))
  }
}

fn sorted_combined(pairs: &[(String, String)]) -> Vec<(String, String)> {
  let mut names = pairs
    .iter()
    .map(|(name, _)| name.as_str())
    .collect::<Vec<_>>();
  names.sort_unstable();
  names.dedup();
  let mut combined = Vec::new();
  for name in names {
    if name == "set-cookie" {
      for (key, value) in pairs {
        if key == name {
          combined.push((key.clone(), value.clone()));
        }
      }
      continue;
    }
    let value = pairs
      .iter()
      .filter(|(key, _)| key == name)
      .map(|(_, value)| value.as_str())
      .collect::<Vec<_>>()
      .join(", ");
    combined.push((name.to_string(), value));
  }
  combined
}

fn header_iterator(
  scope: &mut v8::PinScope,
  headers: v8::Local<v8::Object>,
  kind: HeaderIterKind,
) -> Js {
  let _ = HeaderIter::template(scope);
  let headers = traced(scope, headers);
  let iter = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      HeaderIter {
        headers,
        index: Cell::new(0),
        kind,
      },
    )
  };
  let symbol = v8::Symbol::get_iterator(scope);
  let function = yuzuko_core::op::function(scope, iterate_header_self);
  let _ = iter.create_data_property(scope, symbol.into(), function.into());
  Js::new(scope, iter)
}

fn install_headers_iterator(scope: &mut v8::PinScope) {
  let constructor = Headers::template(scope)
    .get_function(scope)
    .expect("Headers");
  let Some(prototype) = constructor
    .get(scope, v8::String::new(scope, "prototype").unwrap().into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
  else {
    return;
  };
  let entries_key = v8::String::new(scope, "entries").unwrap();
  let Some(entries) = prototype.get(scope, entries_key.into()) else {
    return;
  };
  let _ = prototype.define_own_property(
    scope,
    v8::Symbol::get_iterator(scope).into(),
    entries,
    v8::PropertyAttribute::DONT_ENUM,
  );
  install_header_iter_prototype(scope);
}

fn install_header_iter_prototype(scope: &mut v8::PinScope) {
  let template = HeaderIter::template(scope);
  crate::util::adopt_iterator_prototype(scope, template);
}

fn iterate_header_self(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let object = args.this();
  if unsafe { yuzuko_core::op::host_ref::<HeaderIter>(scope, object) }.is_none()
  {
    yuzuko_core::op::OpException::throw(
      OpError::type_("Illegal invocation"),
      scope,
    );
    return;
  }
  ret.set(object.into());
}

impl yuzuko_core::op::ToV8 for JsPending {
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    match self {
      Self::Null => ret.set(v8::null(scope).into()),
      Self::Text(text) => text.to_v8(scope, ret),
    }
  }
}

#[derive(yuzuko_macros::Collected)]
pub struct Response {
  status: u16,
  status_text: String,
  url: String,
  mime: String,
  redirected: bool,
  decoded: bool,
  #[trace(skip)]
  kind: &'static str,
  #[trace(skip)]
  body: RefCell<Option<crate::blob::BlobSource>>,
  stream: RefCell<Option<v8::TracedReference<v8::Object>>>,
  stream_id: Cell<u64>,
  consumed: Cell<bool>,
  headers: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

impl Response {
  fn from_loaded(
    scope: &mut v8::PinScope,
    loaded: Loaded,
  ) -> Result<Response, OpError> {
    let mut pairs = Vec::new();
    if !loaded.mime.is_empty() || loaded.force_type {
      pairs.push(("content-type".to_string(), loaded.mime.clone()));
    }
    if let Some(length) = loaded.content_length {
      pairs.push(("content-length".to_string(), length.to_string()));
    }
    if let Some(range) = loaded.content_range {
      pairs.push(("content-range".to_string(), range));
    }
    let headers = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        Headers::from_pairs(pairs, HeaderGuard::Immutable)?,
      )
    };
    Ok(Response {
      status: loaded.status,
      status_text: loaded.status_text.to_string(),
      url: loaded.url,
      mime: loaded.mime,
      redirected: false,
      decoded: false,
      kind: "default",
      body: RefCell::new(Some(loaded.source)),
      stream: RefCell::new(None),
      stream_id: Cell::new(0),
      consumed: Cell::new(false),
      headers: RefCell::new(Some(traced(scope, headers))),
    })
  }

  fn from_http(
    scope: &mut v8::PinScope,
    response: crate::http::HttpResponse,
    abort: Option<AbortGuard>,
    fetch_start: f64,
    response_start: f64,
  ) -> Result<Response, OpError> {
    let mime = response
      .headers
      .iter()
      .find(|(name, _)| name == "content-type")
      .map(|(_, value)| value.clone())
      .unwrap_or_default();
    let content_type = crate::mime_essence(&mime).unwrap_or_default();
    let headers = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        Headers::from_pairs(response.headers, HeaderGuard::Immutable)?,
      )
    };
    let null_body = response.null_body;
    if null_body {
      response.body.stop();
      let now = yuzuko_core::performance_now_ms();
      report_fetch(
        scope,
        ReportedFetch {
          name: response.url.clone(),
          fetch_start,
          response_start: now,
          response_end: now,
          protocol: response.protocol.clone(),
          status: response.status,
          content_type: content_type.clone(),
          decoded: 0,
          encoded: response.encoded_body_size.unwrap_or(0),
        },
      );
      return Ok(Response {
        status: response.status,
        status_text: response.status_text,
        url: response.url,
        mime,
        redirected: response.redirected,
        decoded: response.decoded,
        kind: "default",
        body: RefCell::new(None),
        stream: RefCell::new(None),
        stream_id: Cell::new(0),
        consumed: Cell::new(false),
        headers: RefCell::new(Some(traced(scope, headers))),
      });
    }
    let abort_id = abort.as_ref().map(|abort| abort.0);
    remember_resource(
      response.body.id(),
      PendingResource {
        _abort: abort,
        name: response.url.clone(),
        fetch_start,
        response_start,
        protocol: response.protocol.clone(),
        status: response.status,
        content_type,
        decoded: 0,
        encoded: response.encoded_body_size,
      },
    );
    let body = response.body;
    let stream = crate::stream::open_byte_stream(scope, move |stream| {
      arm_http_body(stream, body)
    });
    let stream_id = crate::stream::byte_stream_id(scope, &stream);
    if let Some(abort_id) = abort_id {
      bind_abort_stream(abort_id, stream_id);
    }
    let response = Response {
      status: response.status,
      status_text: response.status_text,
      url: response.url,
      mime,
      redirected: response.redirected,
      decoded: response.decoded,
      kind: "default",
      body: RefCell::new(None),
      stream: RefCell::new(None),
      stream_id: Cell::new(0),
      consumed: Cell::new(false),
      headers: RefCell::new(Some(traced(scope, headers))),
    };
    response.cache_stream(scope, stream);
    Ok(response)
  }

  fn clone_response(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<Response, OpError> {
    if self.consumed.get() || crate::stream::is_disturbed(self.stream_id.get())
    {
      return Err(OpError::type_("Body has already been used"));
    }
    self.ensure_stream(scope)?;
    let (left, right) = crate::stream::tee_pair(scope, self.stream_id.get())?;
    self.cache_stream(scope, left);
    let pairs = self.header_pairs(scope);
    let headers = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        Headers::from_pairs(pairs, HeaderGuard::Immutable)?,
      )
    };
    let cloned = Response {
      status: self.status,
      status_text: self.status_text.clone(),
      url: self.url.clone(),
      mime: self.mime.clone(),
      redirected: self.redirected,
      decoded: self.decoded,
      kind: self.kind,
      body: RefCell::new(None),
      stream: RefCell::new(None),
      stream_id: Cell::new(0),
      consumed: Cell::new(false),
      headers: RefCell::new(Some(traced(scope, headers))),
    };
    cloned.cache_stream(scope, right);
    Ok(cloned)
  }

  fn ensure_stream(&self, scope: &mut v8::PinScope) -> Result<(), OpError> {
    if self.stream_id.get() != 0 {
      return Ok(());
    }
    let object = match self.body.borrow_mut().take() {
      Some(source) => crate::stream::stream_from_source(scope, source),
      None => crate::stream::closed_byte_stream(scope),
    };
    self.cache_stream(scope, object);
    Ok(())
  }

  fn header_pairs(&self, scope: &mut v8::PinScope) -> Vec<(String, String)> {
    let headers = self.headers.borrow();
    let Some(stored) = headers.as_ref() else {
      return Vec::new();
    };
    let Some(object) = traced_local(scope, stored) else {
      return Vec::new();
    };
    unsafe { yuzuko_core::op::host_ref::<Headers>(scope, object) }
      .map(|host| host.get().snapshot())
      .unwrap_or_default()
  }

  fn take_body(&self, scope: &mut v8::PinScope) -> Result<StreamBody, OpError> {
    let mut stream_id = self.stream_id.get();
    if let Some(error) = crate::stream::stream_error(scope, stream_id) {
      return Err(OpError::Thrown(Box::new(error)));
    }
    if stream_id == 0 {
      let Some(source) = self.body.borrow_mut().take() else {
        if self.consumed.get() {
          return Err(OpError::type_("Body has already been used"));
        }
        // A null body reads as empty and stays undisturbed.
        return Ok(StreamBody::Ready(Vec::new()));
      };
      let object = crate::stream::stream_from_source(scope, source);
      self.cache_stream(scope, object);
      stream_id = self.stream_id.get();
    }
    if let Some(error) = crate::stream::stream_error(scope, stream_id) {
      return Err(OpError::Thrown(Box::new(error)));
    }
    if self.consumed.get() || crate::stream::is_disturbed(stream_id) {
      return Err(OpError::type_("Body has already been used"));
    }
    let body = crate::stream::read_stream_bytes(scope, stream_id)?;
    self.consumed.set(true);
    Ok(body)
  }

  fn consume_as(
    &self,
    scope: &mut v8::PinScope,
    finish: impl FnOnce(&mut v8::PinScope, Vec<u8>, v8::Local<v8::PromiseResolver>)
    + 'static,
  ) -> ResponsePromise {
    match self.take_body(scope) {
      Err(error) => reject_consumed(scope, error),
      Ok(StreamBody::Ready(bytes)) => {
        settle_later(scope, move |scope, resolver| {
          finish(scope, bytes, resolver);
        })
      }
      Ok(StreamBody::Pending(promise)) => follow_body(scope, promise, finish),
    }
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

  pub(crate) fn cache_status(&self) -> u16 {
    self.status
  }

  /// Copies a response for `Cache.put` without disturbing a buffered body.
  /// A stream body is teed, so the original stays readable.
  pub(crate) fn snapshot_for_cache(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<CachedResponse, OpError> {
    if self.status == 206 {
      return Err(OpError::type_(
        "Partial response (status code 206) is unsupported",
      ));
    }
    let headers = self.header_pairs(scope);
    if vary_contains_star(&headers) {
      return Err(OpError::type_("Vary header contains *"));
    }
    let stream_id = self.stream_id.get();
    if self.consumed.get()
      || crate::stream::is_disturbed(stream_id)
      || crate::stream::is_locked(stream_id)
    {
      return Err(OpError::type_("Body has already been used"));
    }
    let body = if stream_id == 0 {
      match self.body.borrow().clone() {
        Some(source) if source.is_file() => {
          CachedBody::Pending(read_for_cache(scope, source)?)
        }
        Some(source) => {
          let bytes = source
            .read_all()
            .map_err(|_| OpError::type_("The body could not be read"))?;
          CachedBody::Bytes(bytes)
        }
        None => CachedBody::Null,
      }
    } else {
      let cloned = self.clone_response(scope)?;
      match cloned.take_body(scope)? {
        StreamBody::Ready(bytes) => CachedBody::Bytes(bytes),
        StreamBody::Pending(promise) => CachedBody::Pending(promise),
      }
    };
    Ok(CachedResponse {
      status: self.status,
      status_text: self.status_text.clone(),
      url: self.url.clone(),
      redirected: self.redirected,
      decoded: self.decoded,
      kind: self.kind.to_string(),
      headers,
      body,
    })
  }
}

/// A promise for the bytes of a file-backed body, read on the pool.
fn read_for_cache(
  scope: &mut v8::PinScope,
  source: crate::blob::BlobSource,
) -> Result<v8::Global<v8::Promise>, OpError> {
  let promise = yuzuko_core::offload(
    scope,
    move || source.read_all(),
    |scope, resolver, result| match result {
      Ok(Ok(bytes)) => {
        let view = js_buffers::uint8_array(scope, bytes);
        resolver.resolve(scope, view.into());
      }
      Ok(Err(_)) | Err(()) => {
        let error =
          crate::blob::not_readable(scope, "The body could not be read");
        resolver.reject(scope, error);
      }
    },
  )?;
  let local = v8::Local::new(scope, &promise.0);
  let local = v8::Local::<v8::Promise>::try_from(local)
    .map_err(|_| OpError::type_("Promise failed"))?;
  Ok(v8::Global::new(scope, local))
}

struct ResponsePromise(v8::Global<v8::Promise>);

impl yuzuko_core::op::ToV8 for ResponsePromise {
  fn to_v8(self, scope: &mut v8::PinScope, ret: &mut v8::ReturnValue) {
    ret.set(v8::Local::new(scope, self.0).into());
  }
}

#[op(inspect = [
  "body",
  "bodyUsed",
  "headers",
  "ok",
  "redirected",
  "status",
  "statusText",
  "url",
  "type",
])]
impl Response {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    body: Option<v8::Local<v8::Value>>,
    init: Option<v8::Local<v8::Value>>,
  ) -> Result<Response, OpError> {
    let (status, status_text, mut pairs) = response_init(scope, init)?;
    let extracted = extract_body(scope, body)?;
    if extracted.is_some() && matches!(status, 101 | 204 | 205 | 304) {
      return Err(OpError::type_(
        "Response with a null body status cannot have a body",
      ));
    }
    let (bytes, default_type, stream) = match extracted {
      Some(Extracted::Source(source, default_type)) => {
        (Some(source), default_type, None)
      }
      Some(Extracted::Stream(object, default_type)) => {
        (None, default_type, Some(object))
      }
      None => (None, None, None),
    };
    if let Some(default_type) = default_type
      && !pairs
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
      pairs.push(("content-type".to_string(), default_type));
    }
    let mime = pairs
      .iter()
      .find(|(name, _)| name == "content-type")
      .map(|(_, value)| value.clone())
      .unwrap_or_default();
    let headers = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        Headers::from_pairs(pairs, HeaderGuard::Response)?,
      )
    };
    let response = Response {
      status,
      status_text,
      url: String::new(),
      mime,
      redirected: false,
      decoded: false,
      kind: "default",
      body: RefCell::new(bytes),
      stream: RefCell::new(None),
      stream_id: Cell::new(0),
      consumed: Cell::new(false),
      headers: RefCell::new(Some(traced(scope, headers))),
    };
    if let Some(stream) = stream {
      response.cache_stream(scope, stream);
    }
    Ok(response)
  }

  #[getter]
  fn status(&self) -> f64 {
    f64::from(self.status)
  }

  #[getter]
  fn status_text(&self) -> String {
    self.status_text.clone()
  }

  #[getter]
  fn ok(&self) -> bool {
    (200..300).contains(&self.status)
  }

  #[getter]
  fn url(&self) -> String {
    self.url.clone()
  }

  #[getter]
  fn redirected(&self) -> bool {
    self.redirected
  }

  #[getter]
  #[rename("type")]
  fn type_(&self) -> String {
    self.kind.to_string()
  }

  fn clone(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let cloned = self.clone_response(scope)?;
    let object = unsafe { yuzuko_core::op::wrap_instance(scope, cloned) };
    Ok(Js::new(scope, object))
  }

  #[getter]
  fn body_used(&self) -> bool {
    self.consumed.get() || crate::stream::is_disturbed(self.stream_id.get())
  }

  #[getter]
  fn body(&self, scope: &mut v8::PinScope) -> Js {
    if let Some(existing) = self.stream.borrow().as_ref()
      && let Some(object) = traced_local(scope, existing)
    {
      return Js::new(scope, object);
    }
    let Some(source) = self.body.borrow_mut().take() else {
      let value: v8::Local<v8::Value> = v8::null(scope).into();
      return Js(v8::Global::new(scope, value));
    };
    let object = crate::stream::stream_from_source(scope, source);
    self.cache_stream(scope, object.clone());
    let local = v8::Local::new(scope, &object);
    Js::new(scope, local)
  }

  #[getter]
  fn headers(&self, scope: &mut v8::PinScope) -> Js {
    let value = self
      .headers
      .borrow()
      .as_ref()
      .and_then(|headers| traced_local(scope, headers))
      .map(v8::Local::<v8::Value>::from)
      .unwrap_or_else(|| v8::undefined(scope).into());
    Js(v8::Global::new(scope, value))
  }

  #[promise]
  fn blob(&self, scope: &mut v8::PinScope) -> ResponsePromise {
    let mime = header_list_value(&self.header_pairs(scope), "content-type");
    self.consume_as(scope, move |scope, bytes, resolver| {
      let blob = unsafe {
        yuzuko_core::op::wrap_instance(scope, Blob::from_parts(bytes, mime))
      };
      resolver.resolve(scope, blob.into());
    })
  }

  #[promise]
  fn text(&self, scope: &mut v8::PinScope) -> ResponsePromise {
    self.consume_as(scope, |scope, bytes, resolver| {
      let text = crate::blob::decode_utf8(&bytes);
      match yuzuko_core::op::string_or_range_error(scope, &text) {
        Ok(text) => resolver.resolve(scope, text.into()),
        Err(error) => resolver.reject(scope, error),
      };
    })
  }

  #[promise]
  fn array_buffer(&self, scope: &mut v8::PinScope) -> ResponsePromise {
    self.consume_as(scope, |scope, bytes, resolver| {
      let buffer = js_buffers::array_buffer(scope, bytes);
      resolver.resolve(scope, buffer.into());
    })
  }

  #[promise]
  fn bytes(&self, scope: &mut v8::PinScope) -> ResponsePromise {
    self.consume_as(scope, |scope, bytes, resolver| {
      let view = js_buffers::uint8_array(scope, bytes);
      resolver.resolve(scope, view.into());
    })
  }

  #[promise]
  fn json(&self, scope: &mut v8::PinScope) -> ResponsePromise {
    self.consume_as(scope, |scope, bytes, resolver| {
      let text = crate::blob::decode_utf8(&bytes);
      let Some(source) = v8::String::new(scope, &text) else {
        reject_type(scope, resolver, "JSON text is too large");
        return;
      };
      match v8::json::parse(scope, source) {
        Some(value) => {
          resolver.resolve(scope, value);
        }
        None => reject_syntax(scope, resolver),
      }
    })
  }

  #[promise]
  fn form_data(&self, scope: &mut v8::PinScope) -> ResponsePromise {
    let mime = header_list_value(&self.header_pairs(scope), "content-type");
    let null_body = self.stream_id.get() == 0
      && self.stream.borrow().is_none()
      && self.body.borrow().is_none();
    if null_body && mime.to_ascii_lowercase().starts_with("multipart/form-data")
    {
      let resolver = yuzuko_core::op::resolver(scope);
      let promise = resolver.get_promise(scope);
      reject_type(scope, resolver, "The multipart body is incomplete");
      return ResponsePromise(v8::Global::new(scope, promise));
    }
    self.consume_as(scope, move |scope, bytes, resolver| {
      match crate::http::form::parse(&mime, &bytes) {
        Ok(form) => {
          let object = crate::http::form::wrap(scope, form);
          resolver.resolve(scope, object.into());
        }
        Err(error) => reject_op(scope, resolver, error),
      }
    })
  }

  #[rename("textStream")]
  fn text_stream(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let used =
      self.consumed.get() || crate::stream::is_disturbed(self.stream_id.get());
    let null_body = self.stream.borrow().is_none()
      && self.body.borrow().is_none()
      && self.stream_id.get() == 0;
    let body = if null_body {
      Js::null(scope)
    } else {
      self.body_get_impl(scope)
    };
    text_stream_of(scope, used, null_body, body)
  }

  #[static_method]
  fn error(scope: &mut v8::PinScope) -> Result<New<Response>, OpError> {
    Ok(New(response_from_parts(
      scope,
      0,
      String::new(),
      Vec::new(),
      None,
      "error",
      HeaderGuard::Immutable,
    )?))
  }

  #[static_method]
  fn redirect(
    scope: &mut v8::PinScope,
    url: String,
    status: Option<f64>,
  ) -> Result<New<Response>, OpError> {
    let status = status.unwrap_or(302.0);
    if !status.is_finite() || status.fract() != 0.0 {
      return Err(OpError::range("The redirect status is invalid"));
    }
    let code = status as u16;
    if !matches!(code, 301 | 302 | 303 | 307 | 308) {
      return Err(OpError::range("The redirect status is invalid"));
    }
    let location = resolve_fetch_url(&url)?.to_string();
    Ok(New(response_from_parts(
      scope,
      code,
      String::new(),
      vec![("location".to_string(), location)],
      None,
      "default",
      HeaderGuard::Immutable,
    )?))
  }

  #[static_method]
  #[rename("json")]
  fn json_static(
    scope: &mut v8::PinScope,
    data: v8::Local<v8::Value>,
    init: Option<v8::Local<v8::Value>>,
  ) -> Result<New<Response>, OpError> {
    let bytes = json_bytes(scope, data)?;
    let (status, status_text, mut pairs) = response_init(scope, init)?;
    if matches!(status, 101 | 204 | 205 | 304) {
      return Err(OpError::type_(
        "Response with a null body status cannot have a body",
      ));
    }
    if !pairs
      .iter()
      .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
      pairs.push(("content-type".to_string(), "application/json".to_string()));
    }
    Ok(New(response_from_parts(
      scope,
      status,
      status_text,
      pairs,
      Some(bytes),
      "default",
      HeaderGuard::Response,
    )?))
  }
}

fn json_bytes(
  scope: &mut v8::PinScope,
  data: v8::Local<v8::Value>,
) -> Result<Vec<u8>, OpError> {
  // %JSON.stringify% does not read its receiver.
  let stringify =
    yuzuko_core::intrinsics::intrinsic_function(scope, "JSON.stringify")
      .ok_or_else(|| OpError::type_("JSON.stringify is unavailable"))?;
  let json: v8::Local<v8::Value> = v8::undefined(scope).into();
  let json = yuzuko_core::op::root(scope, json);
  let stringify = yuzuko_core::op::root(scope, stringify);
  let data = yuzuko_core::op::root(scope, data);
  let captured = {
    v8::tc_scope!(let tc, scope);
    let json = v8::Local::new(tc, &json);
    let stringify = v8::Local::new(tc, &stringify);
    let data = v8::Local::new(tc, &data);
    match stringify.call(tc, json, &[data]) {
      Some(value) => {
        if value.is_undefined() {
          Err(None)
        } else {
          Ok(
            value
              .to_string(tc)
              .map(|text| text.to_rust_string_lossy(tc))
              .unwrap_or_default(),
          )
        }
      }
      None => Err(tc.exception().map(|value| v8::Global::new(tc, value))),
    }
  };
  match captured {
    Ok(text) => Ok(text.into_bytes()),
    Err(Some(thrown)) => Err(OpError::Thrown(Box::new(thrown))),
    Err(None) => {
      Err(OpError::type_("Response.json cannot serialize the value"))
    }
  }
}

fn text_stream_of(
  scope: &mut v8::PinScope,
  used: bool,
  null_body: bool,
  body: Js,
) -> Result<Js, OpError> {
  if used {
    return Err(OpError::type_("Body has already been used"));
  }
  if null_body {
    let stream = crate::stream::stream_from_bytes(scope, Vec::new());
    let local = v8::Local::new(scope, &stream);
    let value: v8::Local<v8::Value> = local.into();
    return Ok(Js(v8::Global::new(scope, value)));
  }
  let local = v8::Local::new(scope, &body.0);
  let object = v8::Local::<v8::Object>::try_from(local)
    .map_err(|_| OpError::type_("The body is not a stream"))?;
  let decoded = crate::stream::text_stream_from_body(scope, object)?;
  let local = v8::Local::new(scope, &decoded);
  Ok(Js::new(scope, local))
}

pub(crate) enum CachedBody {
  Null,
  Bytes(Vec<u8>),
  Pending(v8::Global<v8::Promise>),
}

pub(crate) struct CachedResponse {
  pub status: u16,
  pub status_text: String,
  pub url: String,
  pub redirected: bool,
  pub decoded: bool,
  pub kind: String,
  pub headers: Vec<(String, String)>,
  pub body: CachedBody,
}

pub(crate) fn is_response(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> bool {
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return false;
  };
  unsafe { yuzuko_core::op::host_ref::<Response>(scope, object) }.is_some()
}

pub(crate) fn response_status(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  missing: &str,
) -> Result<u16, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(missing))?;
  let host = unsafe { yuzuko_core::op::host_ref::<Response>(scope, object) }
    .ok_or_else(|| OpError::type_(missing))?;
  Ok(host.get().cache_status())
}

pub(crate) fn snapshot_response(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  missing: &str,
) -> Result<CachedResponse, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(missing))?;
  let host = unsafe { yuzuko_core::op::host_ref::<Response>(scope, object) }
    .ok_or_else(|| OpError::type_(missing))?;
  host.get().snapshot_for_cache(scope)
}

pub(crate) fn response_from_cache<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  cached: CachedResponse,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let body = match cached.body {
    CachedBody::Null => None,
    CachedBody::Bytes(bytes) => Some(bytes),
    CachedBody::Pending(_) => {
      return Err(OpError::type_("The body could not be read"));
    }
  };
  let mime = cached
    .headers
    .iter()
    .find(|(name, _)| name == "content-type")
    .map(|(_, value)| value.clone())
    .unwrap_or_default();
  let headers = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      Headers::from_pairs(cached.headers, HeaderGuard::Immutable)?,
    )
  };
  let response = Response {
    status: cached.status,
    status_text: cached.status_text,
    url: cached.url,
    mime,
    redirected: cached.redirected,
    decoded: cached.decoded,
    kind: static_response_type(&cached.kind),
    body: RefCell::new(body.map(crate::blob::BlobSource::from_vec)),
    stream: RefCell::new(None),
    stream_id: Cell::new(0),
    consumed: Cell::new(false),
    headers: RefCell::new(Some(traced(scope, headers))),
  };
  Ok(unsafe { yuzuko_core::op::wrap_instance(scope, response) })
}

fn static_response_type(kind: &str) -> &'static str {
  match kind {
    "basic" => "basic",
    "cors" => "cors",
    "error" => "error",
    "opaque" => "opaque",
    "opaqueredirect" => "opaqueredirect",
    _ => "default",
  }
}

fn vary_contains_star(pairs: &[(String, String)]) -> bool {
  pairs.iter().any(|(name, value)| {
    name.eq_ignore_ascii_case("vary")
      && value
        .split(',')
        .any(|token| token.trim().eq_ignore_ascii_case("*"))
  })
}

fn response_from_parts(
  scope: &mut v8::PinScope,
  status: u16,
  status_text: String,
  pairs: Vec<(String, String)>,
  bytes: Option<Vec<u8>>,
  kind: &'static str,
  guard: HeaderGuard,
) -> Result<Response, OpError> {
  let mime = pairs
    .iter()
    .find(|(name, _)| name == "content-type")
    .map(|(_, value)| value.clone())
    .unwrap_or_default();
  let headers = unsafe {
    yuzuko_core::op::wrap_instance(scope, Headers::from_pairs(pairs, guard)?)
  };
  Ok(Response {
    status,
    status_text,
    url: String::new(),
    mime,
    redirected: false,
    decoded: false,
    kind,
    body: RefCell::new(bytes.map(crate::blob::BlobSource::from_vec)),
    stream: RefCell::new(None),
    stream_id: Cell::new(0),
    consumed: Cell::new(false),
    headers: RefCell::new(Some(traced(scope, headers))),
  })
}

fn follow_body(
  scope: &mut v8::PinScope,
  promise: v8::Global<v8::Promise>,
  finish: impl FnOnce(&mut v8::PinScope, Vec<u8>, v8::Local<v8::PromiseResolver>)
  + 'static,
) -> ResponsePromise {
  let resolver = yuzuko_core::op::resolver(scope);
  let outer = resolver.get_promise(scope);
  let stored = v8::Global::new(scope, resolver);
  crate::stream::when_stream_bytes(scope, promise, move |scope, result| {
    let resolver = v8::Local::new(scope, &stored);
    let resolver = yuzuko_core::op::root(scope, resolver);
    match result {
      Ok(bytes) => finish(scope, bytes, resolver),
      Err(error) => {
        let error = v8::Local::new(scope, &error);
        resolver.reject(scope, error);
      }
    }
  });
  ResponsePromise(v8::Global::new(scope, outer))
}

pub fn install(scope: &mut v8::PinScope) {
  Headers::install(scope);
  yuzuko_core::brand::register::<Headers>("Headers");
  install_headers_iterator(scope);
  Response::install(scope);
  crate::http::request::install(scope);
  let global = scope.get_current_context().global(scope);
  yuzuko_core::define_function(scope, global, "fetch", 1, fetch);
}

fn fetch(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let global = scope.get_current_context().global(scope);
  let this = args.this();
  if !this.is_null_or_undefined() && !this.strict_equals(global.into()) {
    ret.set(rejected(
      scope,
      Reject::Type("illegal invocation".to_string()),
    ));
    return;
  }
  ret.set(start_fetch(scope, &args));
}

fn start_fetch<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> v8::Local<'s, v8::Value> {
  if args.length() < 1 {
    return rejected(scope, Reject::Type("fetch requires a URL".to_string()));
  }
  let init = if args.length() > 1 {
    Some(args.get(1))
  } else {
    None
  };
  if crate::http::request::is_request(scope, args.get(0)) {
    let request =
      match crate::http::request::prepare_fetch(scope, args.get(0), init) {
        Ok(request) => request,
        Err(error) => return rejected(scope, op_to_reject(error)),
      };
    return dispatch_prepared(scope, request);
  }
  let input = match js_string(scope, args.get(0)) {
    Ok(input) => input,
    Err(error) => return rejected(scope, error),
  };
  let url = match resolve_url(&input) {
    Ok(url) => url,
    Err(error) => return rejected(scope, error),
  };
  match url.scheme() {
    "http" | "https" => {
      if let Err(error) = yuzuko_core::authorize_url(&url) {
        return rejected(scope, op_to_reject(error));
      }
      spawn_http(scope, url, args)
    }
    // `init` converts for every scheme, so an exception it throws rejects.
    _ => {
      let input = v8::String::new(scope, url.as_str()).unwrap();
      match crate::http::request::prepare_fetch(scope, input.into(), init) {
        Ok(request) => dispatch_prepared(scope, request),
        Err(error) => rejected(scope, op_to_reject(error)),
      }
    }
  }
}

fn unsupported_scheme<'s>(
  scope: &mut v8::PinScope<'s, '_>,
) -> v8::Local<'s, v8::Value> {
  rejected(
    scope,
    Reject::Dom(
      "NotSupportedError".to_string(),
      "The URL scheme is not supported".to_string(),
    ),
  )
}

fn op_to_reject(error: OpError) -> Reject {
  match error {
    OpError::Type(message) | OpError::Range(message) => Reject::Type(message),
    OpError::Dom { name, message } => Reject::Dom(name, message),
    OpError::Thrown(value) => Reject::Thrown(*value),
  }
}

pub(crate) fn resolve_fetch_url(input: &str) -> Result<url::Url, OpError> {
  resolve_url(input).map_err(|error| match error {
    Reject::Type(message) => OpError::type_(message),
    Reject::Dom(name, message) => OpError::dom(name, message),
    Reject::Thrown(_) => OpError::type_("The URL is invalid"),
  })
}

fn resolve_url(input: &str) -> Result<url::Url, Reject> {
  if let Ok(url) = url::Url::parse(input) {
    if !url.username().is_empty() || url.password().is_some() {
      return Err(Reject::Type("The URL contains credentials".to_string()));
    }
    return Ok(url);
  }
  let Some(base) = yuzuko_core::entry_url() else {
    return Err(Reject::Type("fetch has no entry URL".to_string()));
  };
  let base = url::Url::parse(&base)
    .map_err(|_| Reject::Type("fetch has no entry URL".to_string()))?;
  base
    .join(input)
    .map_err(|_| Reject::Type("The URL is invalid".to_string()))
}

fn traced_http<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  mut request: HttpInit,
) -> v8::Local<'s, v8::Value> {
  let parent = yuzuko_core::telemetry::read_context(scope);
  let span =
    yuzuko_core::telemetry::begin_client(yuzuko_core::telemetry::ClientCall {
      method: request.method.clone(),
      url: request.url.clone(),
      parent,
    });
  if let Some(span) = &span
    && !span.traceparent.is_empty()
  {
    let drop_state = !span.tracestate.is_empty();
    request.headers.retain(|(name, _)| {
      let lower = name.to_ascii_lowercase();
      lower != "traceparent" && !(drop_state && lower == "tracestate")
    });
    request
      .headers
      .push(("traceparent".to_string(), span.traceparent.clone()));
    if drop_state {
      request
        .headers
        .push(("tracestate".to_string(), span.tracestate.clone()));
    }
  }
  let token = span.as_ref().map(|span| span.token);
  let integrity = std::mem::take(&mut request.integrity);
  let cancel = Arc::clone(&request.cancel);
  let abort = request.abort.take();
  promise_http(scope, abort, Arc::clone(&cancel), move || {
    // A file-backed body is read here, on the pool.
    let result = request
      .body
      .read_all()
      .map_err(|_| {
        crate::http::HttpFailure::Type(
          "The request body could not be read".to_string(),
        )
      })
      .and_then(|body| {
        crate::http::perform(
          request.method,
          request.url,
          request.headers,
          body,
          request.redirect,
          cancel,
        )
      })
      .and_then(|response| crate::http::verified(response, &integrity));
    if let Some(token) = token {
      match &result {
        Ok(response) => yuzuko_core::telemetry::end_client(
          token,
          Some(response.status),
          response.status >= 400,
        ),
        Err(_) => yuzuko_core::telemetry::end_client(token, None, true),
      }
    }
    result
  })
}

fn spawn_http<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  url: url::Url,
  args: &v8::FunctionCallbackArguments,
) -> v8::Local<'s, v8::Value> {
  let init = if args.length() > 1 {
    Some(args.get(1))
  } else {
    None
  };
  let request = match read_http_init(scope, &url, init) {
    Ok(request) => request,
    Err(error) => return rejected(scope, error),
  };
  if request.cancel.load(Ordering::Relaxed) {
    return rejected(
      scope,
      request.abort_reason.unwrap_or_else(|| {
        Reject::Dom(
          "AbortError".to_string(),
          "The operation was aborted".to_string(),
        )
      }),
    );
  }
  traced_http(scope, request)
}

struct HttpInit {
  method: String,
  url: String,
  headers: Vec<(String, String)>,
  body: crate::blob::BlobSource,
  redirect: String,
  integrity: String,
  cancel: Arc<AtomicBool>,
  abort_reason: Option<Reject>,
  abort: Option<AbortGuard>,
  request_stream: Option<v8::Global<v8::Object>>,
}

fn read_http_init(
  scope: &mut v8::PinScope,
  url: &url::Url,
  init: Option<v8::Local<v8::Value>>,
) -> Result<HttpInit, Reject> {
  let cancel = Arc::new(AtomicBool::new(false));
  let mut request = HttpInit {
    method: "GET".to_string(),
    url: url.to_string(),
    headers: Vec::new(),
    body: from_bytes(Vec::new()),
    redirect: "follow".to_string(),
    integrity: String::new(),
    cancel: cancel.clone(),
    abort_reason: None,
    abort: None,
    request_stream: None,
  };
  let Some(init) = init.filter(|value| !value.is_null_or_undefined()) else {
    crate::http::request::ensure_default_headers(&mut request.headers);
    return Ok(request);
  };
  let Ok(object) = v8::Local::<v8::Object>::try_from(init) else {
    return Err(Reject::Type("Request init is not an object".to_string()));
  };
  if let Some(window) = http_property(scope, object, "window")?
    && !window.is_null()
  {
    return Err(Reject::Type("Window can only be null".to_string()));
  }
  if let Some(priority) = http_property(scope, object, "priority")? {
    crate::http::request::validate_priority(&js_string(scope, priority)?)
      .map_err(op_to_reject)?;
  }
  if let Some(method) = http_property(scope, object, "method")? {
    request.method =
      crate::http::request::normalize_method(&js_string(scope, method)?)
        .map_err(op_to_reject)?;
  }
  if let Some(redirect) = http_property(scope, object, "redirect")? {
    request.redirect = js_string(scope, redirect)?;
  }
  let cache = match http_property(scope, object, "cache")? {
    Some(value) => js_string(scope, value)?,
    None => "no-store".to_string(),
  };
  crate::http::request::validate_enums(&cache, &request.redirect)
    .map_err(op_to_reject)?;
  let mut policy = crate::http::request::Policy::default();
  crate::http::request::read_policy(scope, object, &mut policy)
    .map_err(op_to_reject)?;
  request.integrity = policy.integrity;
  if let Some(headers) = http_property(scope, object, "headers")? {
    request.headers =
      read_header_init(scope, Some(headers)).map_err(op_to_reject)?;
  }
  let mut saw_body = false;
  if let Some(body) = http_property(scope, object, "body")? {
    saw_body = true;
    match extract_body(scope, Some(body)).map_err(op_to_reject)? {
      Some(Extracted::Source(source, _)) => request.body = source,
      Some(Extracted::Stream(stream, _)) => {
        request.request_stream = Some(stream);
      }
      None => {}
    }
  }
  if saw_body && matches!(request.method.as_str(), "GET" | "HEAD") {
    return Err(Reject::Type(
      "A GET or HEAD request cannot have a body".to_string(),
    ));
  }
  crate::http::request::ensure_default_headers(&mut request.headers);
  if let Some(signal) = http_property(scope, object, "signal")? {
    watch_abort(scope, signal, &mut request)?;
  }
  if request.cancel.load(Ordering::Relaxed) {
    if let Some(stream) = request.request_stream.take() {
      let reason = abort_reason_value(scope, &request);
      crate::stream::cancel_stream_object(scope, &stream, reason);
    }
    return Ok(request);
  }
  if request.request_stream.take().is_some() {
    return Err(Reject::Type(
      "A streamed request body is not supported".to_string(),
    ));
  }
  let _ = cancel;
  Ok(request)
}

fn watch_abort(
  scope: &mut v8::PinScope,
  signal: v8::Local<v8::Value>,
  request: &mut HttpInit,
) -> Result<(), Reject> {
  let Ok(object) = v8::Local::<v8::Object>::try_from(signal) else {
    return Ok(());
  };
  let branded = yuzuko_core::brand::has(scope, object.into(), "AbortSignal");
  let aborted = if branded {
    yuzuko_core::brand::signal_aborted(scope, object)
  } else {
    http_property(scope, object, "aborted")?
      .is_some_and(|value| value.boolean_value(scope))
  };
  if aborted {
    request.cancel.store(true, Ordering::Relaxed);
    let reason = if branded {
      yuzuko_core::brand::signal_reason(scope, object)
    } else {
      http_property(scope, object, "reason")?
    };
    request.abort_reason = Some(match reason {
      Some(reason) if !reason.is_null_or_undefined() => {
        Reject::Thrown(v8::Global::new(scope, reason))
      }
      _ => default_abort(),
    });
    return Ok(());
  }
  let add = if branded {
    None
  } else {
    let key = v8::String::new(scope, "addEventListener").unwrap();
    let add = object
      .get(scope, key.into())
      .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok());
    if add.is_none() {
      return Ok(());
    }
    add
  };
  let id = NEXT_ABORT.fetch_add(1, Ordering::Relaxed);
  request.abort = Some(AbortGuard(id));
  ABORT_FLAGS.with(|slot| {
    slot.borrow_mut().insert(
      id,
      AbortWatch {
        cancel: Arc::clone(&request.cancel),
        stream: Cell::new(0),
        reason: RefCell::new(None),
        signal: v8::Global::new(scope, object),
        algorithm: None,
      },
    );
  });
  let callback = yuzuko_core::op::function(scope, on_fetch_abort);
  let id_value: v8::Local<v8::Value> = v8::Number::new(scope, id as f64).into();
  let bound = crate::stream::bind_function(
    scope,
    callback,
    &[v8::undefined(scope).into(), id_value],
  )
  .map_err(op_to_reject)?;
  if let Some(add) = add {
    let name = v8::String::new(scope, "abort").unwrap();
    let _ = add.call(scope, object.into(), &[name.into(), bound.into()]);
  } else {
    let algorithm = v8::Global::new(scope, bound);
    ABORT_FLAGS.with(|slot| {
      if let Some(watch) = slot.borrow_mut().get_mut(&id) {
        watch.algorithm = Some(algorithm);
      }
    });
    yuzuko_core::brand::add_abort_algorithm(scope, object, bound);
  }
  Ok(())
}

fn on_fetch_abort(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let Some(id) = args.get(0).number_value(scope) else {
    return;
  };
  let id = id as u64;
  let found = ABORT_FLAGS.with(|slot| {
    let watches = slot.borrow();
    let watch = watches.get(&id)?;
    watch.cancel.store(true, Ordering::Relaxed);
    Some((watch.stream.get(), watch.signal.clone()))
  });
  let Some((stream, signal)) = found else {
    return;
  };
  let signal = v8::Local::new(scope, &signal);
  let reason = abort_reason_from_signal(scope, signal);
  ABORT_FLAGS.with(|slot| {
    if let Some(watch) = slot.borrow().get(&id) {
      *watch.reason.borrow_mut() = Some(v8::Global::new(scope, reason));
    }
  });
  if stream != 0 {
    crate::stream::error_byte_stream(scope, stream, reason);
  }
}

fn bind_abort_stream(abort_id: u64, stream: u64) {
  ABORT_FLAGS.with(|slot| {
    if let Some(watch) = slot.borrow().get(&abort_id) {
      watch.stream.set(stream);
    }
  });
}

fn stored_abort_reason(abort_id: Option<u64>) -> Reject {
  let reason = abort_id.and_then(|abort_id| {
    ABORT_FLAGS.with(|slot| {
      slot
        .borrow()
        .get(&abort_id)
        .and_then(|watch| watch.reason.borrow().clone())
    })
  });
  match reason {
    Some(reason) => Reject::Thrown(reason),
    None => default_abort(),
  }
}

fn abort_reason_from_signal<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  signal: v8::Local<v8::Object>,
) -> v8::Local<'s, v8::Value> {
  let key = v8::String::new(scope, "reason").unwrap();
  if let Some(reason) = signal.get(scope, key.into())
    && !reason.is_null_or_undefined()
  {
    return reason;
  }
  yuzuko_core::op::new_dom_exception(
    scope,
    "AbortError",
    "The operation was aborted",
  )
  .map(v8::Local::<v8::Value>::from)
  .unwrap_or_else(|| {
    let message = v8::String::new(scope, "The operation was aborted").unwrap();
    v8::Exception::error(scope, message)
  })
}

fn abort_reason_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  request: &HttpInit,
) -> v8::Local<'s, v8::Value> {
  if let Some(Reject::Thrown(reason)) = &request.abort_reason {
    return v8::Local::new(scope, reason);
  }
  yuzuko_core::op::new_dom_exception(
    scope,
    "AbortError",
    "The operation was aborted",
  )
  .map(v8::Local::<v8::Value>::from)
  .unwrap_or_else(|| {
    let message = v8::String::new(scope, "The operation was aborted").unwrap();
    v8::Exception::error(scope, message)
  })
}

/// The stream of a request body that a server is receiving.
#[cfg(feature = "serve")]
pub(crate) fn incoming_stream(
  scope: &mut v8::PinScope,
  body: crate::http::HttpBody,
) -> v8::Global<v8::Object> {
  crate::stream::open_byte_stream(scope, |id| arm_http_body(id, body))
}

/// Cancels a request body stream that nothing has read from.
#[cfg(feature = "serve")]
pub(crate) fn cancel_unread(
  scope: &mut v8::PinScope,
  stream: &v8::Global<v8::Object>,
) {
  let Some(id) = crate::stream::stream_id_of(scope, stream) else {
    return;
  };
  if !crate::stream::is_disturbed(id) && !crate::stream::is_locked(id) {
    let reason: v8::Local<v8::Value> = v8::undefined(scope).into();
    crate::stream::cancel_stream_object(scope, stream, reason);
  }
}

/// The `101` response of a WebSocket handshake, which the `Response`
/// constructor refuses to make.
#[cfg(all(feature = "serve", feature = "socket"))]
pub(crate) fn switching_protocols<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  headers: Vec<(String, String)>,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  let response = response_from_parts(
    scope,
    101,
    String::new(),
    headers,
    None,
    "default",
    HeaderGuard::Response,
  )?;
  Ok(unsafe { yuzuko_core::op::wrap_instance(scope, response) })
}

/// What `Yuzuko.serve` sends for a `Response`.
#[cfg(feature = "serve")]
pub(crate) struct ServerResponse {
  pub(crate) status: u16,
  pub(crate) status_text: String,
  pub(crate) headers: Vec<(String, String)>,
  /// `None` when the body has to be read from `Response.body`.
  pub(crate) body: Option<Vec<u8>>,
}

#[cfg(feature = "serve")]
pub(crate) fn server_response(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<ServerResponse, OpError> {
  const NOT: &str = "The serve handler must return a Response.";
  const USED: &str = "The response body has already been used.";
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_(NOT))?;
  let host = unsafe { yuzuko_core::op::host_ref::<Response>(scope, object) }
    .ok_or_else(|| OpError::type_(NOT))?;
  let response = host.get();
  let id = response.stream_id.get();
  if response.consumed.get()
    || (id != 0
      && (crate::stream::is_disturbed(id) || crate::stream::is_locked(id)))
  {
    return Err(OpError::type_(USED));
  }
  let mut headers = response.header_pairs(scope);
  // A fetched response keeps the headers the server sent, and its body is
  // decoded. Passing it on must not label the plain bytes as encoded, as in
  // Deno.
  if response.decoded {
    headers.retain(|(name, _)| {
      name != "content-encoding" && name != "content-length"
    });
  }
  let body = if id != 0 {
    None
  } else {
    let file = response.body.borrow().as_ref().map(|body| body.is_file());
    match file {
      None => Some(Vec::new()),
      Some(true) => None,
      Some(false) => {
        response.consumed.set(true);
        let source = response.body.borrow_mut().take();
        let bytes = source.map(|body| body.read_all()).transpose();
        let bytes = bytes.map_err(|_| OpError::type_(USED))?;
        Some(bytes.unwrap_or_default())
      }
    }
  };
  Ok(ServerResponse {
    status: response.status,
    status_text: response.status_text.clone(),
    headers,
    body,
  })
}

/// Waits for the next note of a response body, and returns what stops the
/// download when its stream is canceled.
fn arm_http_body(
  stream: u64,
  body: crate::http::HttpBody,
) -> crate::stream::StopProducer {
  let retained = body.clone();
  // A download in progress keeps its stream, because a pending read may have
  // nothing else that does.
  let pin = crate::stream::Pin::new(stream);
  let listen = yuzuko_core::listen(move |scope| {
    let id = pin.get(scope);
    pump_http_body(scope, id, retained);
  });
  let slot = Arc::new(Mutex::new(Some(listen)));
  let wake = Arc::clone(&slot);
  // A silent server sends nothing that would wake the pump, so a cancel does.
  let stopped = Arc::clone(&slot);
  let stopping = body.clone();
  body.listen(Arc::new(move || {
    if let Some(listen) = wake.lock().expect("http body wake").take() {
      listen.notify();
    }
  }));
  Box::new(move || {
    stopping.stop();
    if let Some(listen) = stopped.lock().expect("http body wake").take() {
      listen.notify();
    }
  })
}

/// Bytes a response body may queue in its stream before the pump waits for
/// a read.
const PUMP_QUEUE_LIMIT: usize = 1024 * 1024;

/// A body whose pump waits for a read. Dropping it without a resume, as
/// when the realm closes, stops the producer.
struct PausedBody {
  stream: u64,
  body: Option<crate::http::HttpBody>,
}

impl PausedBody {
  fn resume(mut self) {
    let Some(body) = self.body.take() else {
      return;
    };
    let stream = crate::stream::Pin::new(self.stream);
    yuzuko_core::enqueue(move |scope| {
      let id = stream.get(scope);
      pump_http_body(scope, id, body);
    });
  }
}

impl Drop for PausedBody {
  fn drop(&mut self) {
    if let Some(body) = self.body.take() {
      // Nothing can read this response any more. There is no scope to report
      // its timing from, so the pending entry is only released.
      let pending =
        PENDING_RESOURCES.try_with(|slot| slot.borrow_mut().remove(&body.id()));
      drop(pending);
      body.stop();
    }
  }
}

fn pump_http_body(
  scope: &mut v8::PinScope,
  stream: u64,
  body: crate::http::HttpBody,
) {
  let id = body.id();
  loop {
    if !crate::stream::byte_stream_open(stream) {
      body.stop();
      finish_pending(scope, id);
      return;
    }
    // A full stream waits for its reader. The producer then waits too,
    // because notes stay queued. Pausing does not finish the resource entry.
    if crate::stream::byte_stream_queued(stream) >= PUMP_QUEUE_LIMIT {
      let paused = PausedBody {
        stream,
        body: Some(body),
      };
      crate::stream::resume_byte_stream(stream, move || paused.resume());
      return;
    }
    let Some(note) = body.poll() else {
      break;
    };
    match note {
      crate::http::BodyNote::Chunk(bytes) => {
        add_pending_bytes(id, bytes.len() as u64);
        if !crate::stream::push_byte_chunk(scope, stream, bytes) {
          body.stop();
          finish_pending(scope, id);
          return;
        }
      }
      crate::http::BodyNote::End => {
        finish_pending(scope, id);
        crate::stream::finish_byte_stream(scope, stream);
        return;
      }
      crate::http::BodyNote::Failed(message) => {
        finish_pending(scope, id);
        let message = v8::String::new(scope, &message).unwrap();
        let error = v8::Exception::type_error(scope, message);
        crate::stream::error_byte_stream(scope, stream, error);
        return;
      }
    }
  }
  if !crate::stream::byte_stream_open(stream) {
    body.stop();
    finish_pending(scope, id);
    return;
  }
  let stop = arm_http_body(stream, body);
  crate::stream::stop_byte_stream(stream, stop);
}

fn remember_resource(id: u64, pending: PendingResource) {
  PENDING_RESOURCES.with(|resources| {
    resources.borrow_mut().insert(id, pending);
  });
}

fn add_pending_bytes(id: u64, bytes: u64) {
  PENDING_RESOURCES.with(|resources| {
    if let Some(pending) = resources.borrow_mut().get_mut(&id) {
      pending.decoded = pending.decoded.saturating_add(bytes);
    }
  });
}

fn finish_pending(scope: &mut v8::PinScope, id: u64) {
  let Some(pending) =
    PENDING_RESOURCES.with(|resources| resources.borrow_mut().remove(&id))
  else {
    return;
  };
  let encoded = pending.encoded.unwrap_or(pending.decoded);
  report_fetch(
    scope,
    ReportedFetch {
      name: pending.name,
      fetch_start: pending.fetch_start,
      response_start: pending.response_start,
      response_end: yuzuko_core::performance_now_ms(),
      protocol: pending.protocol,
      status: pending.status,
      content_type: pending.content_type,
      decoded: pending.decoded,
      encoded,
    },
  );
}

struct ReportedFetch {
  name: String,
  fetch_start: f64,
  response_start: f64,
  response_end: f64,
  protocol: String,
  status: u16,
  content_type: String,
  decoded: u64,
  encoded: u64,
}

fn report_fetch(scope: &mut v8::PinScope, reported: ReportedFetch) {
  yuzuko_core::resource_timing::report(
    scope,
    &yuzuko_core::resource_timing::ResourceSample {
      name: reported.name,
      initiator_type: "fetch",
      fetch_start: reported.fetch_start,
      response_start: reported.response_start,
      response_end: reported.response_end,
      protocol: reported.protocol,
      status: reported.status,
      content_type: reported.content_type,
      decoded_body_size: reported.decoded,
      encoded_body_size: reported.encoded,
    },
  );
}

fn report_loaded(scope: &mut v8::PinScope, loaded: &Loaded, fetch_start: f64) {
  let now = yuzuko_core::performance_now_ms();
  let decoded = loaded.source.size();
  let encoded = loaded.content_length.unwrap_or(decoded);
  let content_type = crate::mime_essence(&loaded.mime).unwrap_or_default();
  report_fetch(
    scope,
    ReportedFetch {
      name: loaded.url.clone(),
      fetch_start,
      response_start: now,
      response_end: now,
      protocol: String::new(),
      status: loaded.status,
      content_type,
      decoded,
      encoded,
    },
  );
}

fn http_property<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, Reject> {
  yuzuko_core::dictionary_member(scope, object, name).map_err(op_to_reject)
}

fn js_string(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, Reject> {
  yuzuko_core::to_string(scope, value).map_err(op_to_reject)
}

fn promise_http<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  abort: Option<AbortGuard>,
  cancel: Arc<AtomicBool>,
  work: impl FnOnce() -> Result<crate::http::HttpResponse, crate::http::HttpFailure>
  + Send
  + 'static,
) -> v8::Local<'s, v8::Value> {
  let fetch_start = yuzuko_core::performance_now_ms();
  let resolver = yuzuko_core::op::resolver(scope);
  let promise = resolver.get_promise(scope);
  let resolver = v8::Global::new(scope, resolver);
  yuzuko_core::spawn(work, move |scope, result| {
    let resolver = v8::Local::new(scope, resolver);
    let abort_id = abort.as_ref().map(|abort| abort.0);
    if cancel.load(Ordering::Relaxed) {
      if let Ok(Ok(response)) = &result {
        response.body.stop();
      }
      reject_value(scope, resolver, stored_abort_reason(abort_id));
      return;
    }
    match result {
      Ok(Ok(response)) => {
        let response_start = yuzuko_core::performance_now_ms();
        match Response::from_http(
          scope,
          response,
          abort,
          fetch_start,
          response_start,
        ) {
          Ok(response) => {
            let object =
              unsafe { yuzuko_core::op::wrap_instance(scope, response) };
            resolver.resolve(scope, object.into());
          }
          Err(error) => reject_op(scope, resolver, error),
        }
      }
      Ok(Err(crate::http::HttpFailure::Abort)) => {
        reject_value(scope, resolver, stored_abort_reason(abort_id));
      }
      Ok(Err(crate::http::HttpFailure::Type(message))) => {
        reject_value(scope, resolver, Reject::Type(message));
      }
      Ok(Err(crate::http::HttpFailure::Denied { name, message })) => {
        reject_value(scope, resolver, Reject::Dom(name, message));
      }
      Ok(Err(crate::http::HttpFailure::Network(_message))) => {
        reject_value(
          scope,
          resolver,
          Reject::Type("Failed to fetch".to_string()),
        );
      }
      Err(()) => reject_type(scope, resolver, "fetch failed"),
    }
  });
  promise.into()
}

fn spawn_file<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  url: url::Url,
  signal: Option<v8::Global<v8::Object>>,
  integrity: String,
) -> v8::Local<'s, v8::Value> {
  let (root, path) = match file_inside_entry(&url) {
    Ok(path) => path,
    Err(error) => return rejected(scope, error),
  };
  let href = url.to_string();
  let mime = mime_from_path(&path);
  promise_task(scope, signal, move || {
    let file =
      yuzuko_core::open_fetch_file(&path, &root).map_err(op_to_reject)?;
    let meta = file
      .metadata()
      .map_err(|_| Reject::Type("The file could not be read".into()))?;
    checked(
      Loaded::new(
        crate::blob::BlobSource::opened(
          file,
          crate::blob::Snapshot::new(&meta),
        ),
        mime,
        href,
      ),
      &integrity,
    )
  })
}

/// [`crate::http::integrity`] for a body that is not from the network.
fn checked(loaded: Loaded, metadata: &str) -> Result<Loaded, Reject> {
  if metadata.is_empty() {
    return Ok(loaded);
  }
  let bytes = loaded
    .source
    .read_all()
    .map_err(|_| Reject::Type("The body could not be read".to_string()))?;
  if !crate::http::integrity_matches(metadata, &bytes) {
    return Err(Reject::Type(
      "The response does not match the integrity metadata".to_string(),
    ));
  }
  Ok(loaded)
}

fn load_blob<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  url: &url::Url,
  prepared: crate::http::request::Prepared,
) -> v8::Local<'s, v8::Value> {
  // Only `GET` reads a blob URL.
  if prepared.method != "GET" {
    return rejected(scope, Reject::Type("Failed to fetch".to_string()));
  }
  let Some((source, mime)) =
    prepared.blob.as_ref().and_then(|lease| lease.source())
  else {
    return rejected(
      scope,
      Reject::Type("The blob URL is unknown".to_string()),
    );
  };
  let mut url = url.clone();
  url.set_fragment(None);
  let loaded =
    match ranged_blob(source, mime, url.to_string(), &prepared.headers) {
      Ok(loaded) => loaded,
      Err(()) => {
        return rejected(scope, Reject::Type("Failed to fetch".to_string()));
      }
    };
  let integrity = prepared.integrity;
  promise_task(scope, prepared.signal, move || checked(loaded, &integrity))
}

/// `Err` is a network error from an unsatisfiable or unparsable `Range`.
pub(super) fn ranged_blob(
  source: crate::blob::BlobSource,
  mime: String,
  url: String,
  headers: &[(String, String)],
) -> Result<Loaded, ()> {
  let Some((start, end)) = blob_satisfying_range(headers, source.size())?
  else {
    return Ok(Loaded::new(source, mime, url));
  };
  let full = source.size();
  let sliced = source.slice(start, end.saturating_add(1));
  let length = sliced.size();
  Ok(Loaded {
    source: sliced,
    mime,
    url,
    status: 206,
    status_text: "Partial Content",
    content_length: Some(length),
    content_range: Some(format!("bytes {start}-{end}/{full}")),
    force_type: true,
  })
}

/// Inclusive range from a blob URL `Range` header.
/// `Ok(None)` when the header is absent.
fn blob_satisfying_range(
  headers: &[(String, String)],
  full_length: u64,
) -> Result<Option<(u64, u64)>, ()> {
  let Some(value) = combined_header(headers, "range") else {
    return Ok(None);
  };
  Ok(Some(parse_single_range(&value, full_length)?))
}

fn combined_header(headers: &[(String, String)], name: &str) -> Option<String> {
  let mut combined = String::new();
  let mut any = false;
  for (key, value) in headers {
    if !key.eq_ignore_ascii_case(name) {
      continue;
    }
    if any {
      combined.push_str(", ");
    }
    any = true;
    combined.push_str(value);
  }
  any.then_some(combined)
}

/// Fetch's "parse a single range header value" with `allowWhitespace`,
/// then the blob scheme steps that turn it into an inclusive byte range.
fn parse_single_range(value: &str, full_length: u64) -> Result<(u64, u64), ()> {
  let chars: Vec<char> = value.chars().collect();
  if chars.len() < 5 || chars[..5] != ['b', 'y', 't', 'e', 's'] {
    return Err(());
  }
  let mut position = 5;
  skip_tab_or_space(&chars, &mut position);
  if chars.get(position).copied() != Some('=') {
    return Err(());
  }
  position += 1;
  skip_tab_or_space(&chars, &mut position);
  let start = decimal_bound(&chars, &mut position);
  skip_tab_or_space(&chars, &mut position);
  if chars.get(position).copied() != Some('-') {
    return Err(());
  }
  position += 1;
  skip_tab_or_space(&chars, &mut position);
  let end = decimal_bound(&chars, &mut position);
  if position != chars.len() {
    return Err(());
  }
  resolve_range(start, end, full_length)
}

fn skip_tab_or_space(chars: &[char], position: &mut usize) {
  while chars
    .get(*position)
    .is_some_and(|ch| *ch == ' ' || *ch == '\t')
  {
    *position += 1;
  }
}

enum Bound {
  Absent,
  Number(u64),
  Huge,
}

fn decimal_bound(chars: &[char], position: &mut usize) -> Bound {
  let start = *position;
  while chars.get(*position).is_some_and(|ch| ch.is_ascii_digit()) {
    *position += 1;
  }
  if start == *position {
    return Bound::Absent;
  }
  let digits: String = chars[start..*position].iter().collect();
  match digits.parse::<u64>() {
    Ok(value) => Bound::Number(value),
    Err(_) => Bound::Huge,
  }
}

fn resolve_range(
  start: Bound,
  end: Bound,
  full_length: u64,
) -> Result<(u64, u64), ()> {
  match start {
    Bound::Huge => Err(()),
    Bound::Number(start) => {
      if let Bound::Number(end_value) = end
        && start > end_value
      {
        return Err(());
      }
      if start >= full_length {
        return Err(());
      }
      let end = match end {
        Bound::Number(end) if end < full_length => end,
        _ => full_length.checked_sub(1).ok_or(())?,
      };
      Ok((start, end))
    }
    Bound::Absent => match end {
      Bound::Absent => Err(()),
      Bound::Huge => {
        let end = full_length.checked_sub(1).ok_or(())?;
        Ok((0, end))
      }
      Bound::Number(suffix) => {
        if suffix == 0 {
          return Err(());
        }
        let end = full_length.checked_sub(1).ok_or(())?;
        let start = full_length.saturating_sub(suffix);
        Ok((start, end))
      }
    },
  }
}

fn spawn_data<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  url: url::Url,
  signal: Option<v8::Global<v8::Object>>,
  integrity: String,
) -> v8::Local<'s, v8::Value> {
  let href = url.to_string();
  promise_task(scope, signal, move || {
    let (bytes, mime) = parse_data_url(&url)?;
    checked(
      Loaded::new(crate::blob::BlobSource::from_vec(bytes), mime, href),
      &integrity,
    )
  })
}

fn file_inside_entry(
  url: &url::Url,
) -> Result<(std::path::PathBuf, std::path::PathBuf), Reject> {
  let path = url
    .to_file_path()
    .map_err(|()| Reject::Type("The file URL is invalid".to_string()))?;
  let root = yuzuko_core::entry_dir()
    .ok_or_else(|| Reject::Type("fetch has no entry directory".to_string()))?;
  let normalized = normalize(&path);
  if !normalized.starts_with(&root) {
    return Err(Reject::Type(
      "The file URL is outside the entry directory".to_string(),
    ));
  }
  match yuzuko_core::canonicalize(&path) {
    Ok(canonical) if canonical.starts_with(&root) => Ok((root, path)),
    Ok(_) => Err(Reject::Type(
      "The file URL is outside the entry directory".to_string(),
    )),
    Err(_) => Ok((root, path)),
  }
}

fn normalize(path: &Path) -> std::path::PathBuf {
  let mut out = std::path::PathBuf::new();
  for component in path.components() {
    match component {
      std::path::Component::ParentDir => {
        out.pop();
      }
      std::path::Component::CurDir => {}
      other => out.push(other),
    }
  }
  out
}

fn mime_from_path(path: &Path) -> String {
  let extension = path
    .extension()
    .and_then(|value| value.to_str())
    .unwrap_or("")
    .to_ascii_lowercase();
  match extension.as_str() {
    "png" => "image/png",
    "jpg" | "jpeg" => "image/jpeg",
    "webp" => "image/webp",
    "jxl" => "image/jxl",
    "avif" => "image/avif",
    "gif" => "image/gif",
    "svg" => "image/svg+xml",
    "txt" => "text/plain",
    "html" | "htm" => "text/html",
    "json" => "application/json",
    "js" | "mjs" => "text/javascript",
    "wasm" => "application/wasm",
    _ => "application/octet-stream",
  }
  .to_string()
}

fn parse_data_url(url: &url::Url) -> Result<(Vec<u8>, String), Reject> {
  crate::text::mime::data_url(url)
    .ok_or_else(|| Reject::Type("The data URL is invalid".to_string()))
}

/// The abort reason once `signal`, a host `AbortSignal`, is aborted.
fn aborted_reason(
  scope: &mut v8::PinScope,
  signal: Option<&v8::Global<v8::Object>>,
) -> Option<Reject> {
  let signal = v8::Local::new(scope, signal?);
  if !yuzuko_core::brand::signal_aborted(scope, signal) {
    return None;
  }
  Some(match yuzuko_core::brand::signal_reason(scope, signal) {
    Some(reason) => Reject::Thrown(v8::Global::new(scope, reason)),
    None => default_abort(),
  })
}

/// Settles with the response `work` loads. An abort before that rejects.
fn promise_task<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  signal: Option<v8::Global<v8::Object>>,
  work: impl FnOnce() -> Result<Loaded, Reject> + Send + 'static,
) -> v8::Local<'s, v8::Value> {
  let fetch_start = yuzuko_core::performance_now_ms();
  let resolver = yuzuko_core::op::resolver(scope);
  let promise = resolver.get_promise(scope);
  let resolver = v8::Global::new(scope, resolver);
  yuzuko_core::spawn(work, move |scope, result| {
    let resolver = v8::Local::new(scope, resolver);
    if let Some(reason) = aborted_reason(scope, signal.as_ref()) {
      reject_value(scope, resolver, reason);
      return;
    }
    match result {
      Ok(Ok(loaded)) => {
        report_loaded(scope, &loaded, fetch_start);
        match Response::from_loaded(scope, loaded) {
          Ok(response) => {
            let object =
              unsafe { yuzuko_core::op::wrap_instance(scope, response) };
            resolver.resolve(scope, object.into());
          }
          Err(error) => reject_op(scope, resolver, error),
        };
      }
      Ok(Err(error)) => reject_value(scope, resolver, error),
      Err(()) => reject_type(scope, resolver, "fetch failed"),
    }
  });
  promise.into()
}

fn reject_consumed(
  scope: &mut v8::PinScope,
  error: OpError,
) -> ResponsePromise {
  let resolver = yuzuko_core::op::resolver(scope);
  let promise = resolver.get_promise(scope);
  reject_op(scope, resolver, error);
  ResponsePromise(v8::Global::new(scope, promise))
}

fn settle_later(
  scope: &mut v8::PinScope,
  finish: impl FnOnce(&mut v8::PinScope, v8::Local<v8::PromiseResolver>) + 'static,
) -> ResponsePromise {
  let resolver = yuzuko_core::op::resolver(scope);
  let promise = resolver.get_promise(scope);
  let stored = v8::Global::new(scope, resolver);
  yuzuko_core::enqueue(move |scope| {
    let resolver = v8::Local::new(scope, stored);
    finish(scope, resolver);
  });
  ResponsePromise(v8::Global::new(scope, promise))
}

enum Reject {
  Type(String),
  Dom(String, String),
  Thrown(v8::Global<v8::Value>),
}

fn default_abort() -> Reject {
  Reject::Dom(
    "AbortError".to_string(),
    "The operation was aborted".to_string(),
  )
}

fn dispatch_prepared<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  prepared: crate::http::request::Prepared,
) -> v8::Local<'s, v8::Value> {
  if let Some(reason) = aborted_reason(scope, prepared.signal.as_ref()) {
    return rejected(scope, reason);
  }
  let url = match resolve_url(&prepared.url) {
    Ok(url) => url,
    Err(error) => return rejected(scope, error),
  };
  if let Err(error) = yuzuko_core::authorize_url(&url) {
    return rejected(scope, op_to_reject(error));
  }
  match url.scheme() {
    "http" | "https" => spawn_prepared_http(scope, prepared, url),
    "file" => spawn_file(scope, url, prepared.signal, prepared.integrity),
    "blob" => load_blob(scope, &url, prepared),
    "data" => spawn_data(scope, url, prepared.signal, prepared.integrity),
    // `about:` is a network error for fetch. The fetch tests expect TypeError.
    "about" => rejected(
      scope,
      Reject::Type("The URL scheme is not supported".to_string()),
    ),
    _ => unsupported_scheme(scope),
  }
}

fn spawn_prepared_http<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  prepared: crate::http::request::Prepared,
  url: url::Url,
) -> v8::Local<'s, v8::Value> {
  let cancel = Arc::new(AtomicBool::new(false));
  let mut request = HttpInit {
    method: prepared.method,
    url: url.to_string(),
    headers: prepared.headers,
    body: prepared.body,
    redirect: prepared.redirect,
    integrity: prepared.integrity,
    cancel: Arc::clone(&cancel),
    abort_reason: None,
    abort: None,
    request_stream: None,
  };
  if let Some(signal) = prepared.signal {
    let signal = v8::Local::new(scope, signal);
    if let Err(error) = watch_abort(scope, signal.into(), &mut request) {
      return rejected(scope, error);
    }
  }
  if request.cancel.load(Ordering::Relaxed) {
    return rejected(scope, request.abort_reason.unwrap_or_else(default_abort));
  }
  traced_http(scope, request)
}

fn rejected<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  error: Reject,
) -> v8::Local<'s, v8::Value> {
  let resolver = yuzuko_core::op::resolver(scope);
  let promise = resolver.get_promise(scope);
  reject_value(scope, resolver, error);
  promise.into()
}

fn reject_value(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: Reject,
) {
  let exception = match error {
    Reject::Type(message) => {
      let message = v8::String::new(scope, &message).unwrap();
      v8::Exception::type_error(scope, message)
    }
    Reject::Dom(name, message) => {
      yuzuko_core::op::new_dom_exception(scope, &name, &message)
        .map(v8::Local::<v8::Value>::from)
        .unwrap_or_else(|| {
          let message = v8::String::new(scope, &message).unwrap();
          v8::Exception::error(scope, message)
        })
    }
    Reject::Thrown(value) => v8::Local::new(scope, value),
  };
  resolver.reject(scope, exception);
}

fn reject_type(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  message: &str,
) {
  reject_value(scope, resolver, Reject::Type(message.to_string()));
}

fn reject_op(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  error: OpError,
) {
  if let OpError::Thrown(value) = error {
    let value = v8::Local::new(scope, value.as_ref());
    resolver.reject(scope, value);
    return;
  }
  let message = match error {
    OpError::Type(message) | OpError::Range(message) => message,
    OpError::Dom { message, .. } => message,
    OpError::Thrown(_) => "fetch failed".to_string(),
  };
  reject_type(scope, resolver, &message);
}

fn reject_syntax(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
) {
  let message = v8::String::new(scope, "The response is not JSON").unwrap();
  resolver.reject(scope, v8::Exception::syntax_error(scope, message));
}

pub(crate) enum Extracted {
  /// The bytes, which a file-backed `Blob` has not read yet.
  Source(crate::blob::BlobSource, Option<String>),
  Stream(v8::Global<v8::Object>, Option<String>),
}

type ResponseInit = (u16, String, Vec<(String, String)>);

fn response_init(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
) -> Result<ResponseInit, OpError> {
  let Some(init) = init.filter(|value| !value.is_null_or_undefined()) else {
    return Ok((200, String::new(), Vec::new()));
  };
  let object = v8::Local::<v8::Object>::try_from(init)
    .map_err(|_| OpError::type_("Response init is not an object"))?;
  let status = match yuzuko_core::dictionary_member(scope, object, "status")? {
    Some(value) => {
      let number = yuzuko_core::to_number(scope, value)?;
      if !number.is_finite() || !(200.0..=599.0).contains(&number) {
        return Err(OpError::range("The status is invalid"));
      }
      number as u16
    }
    None => 200,
  };
  let status_text =
    match yuzuko_core::dictionary_member(scope, object, "statusText")? {
      Some(value) => {
        let text = latin1_string(scope, value)?;
        if text.chars().any(|ch| {
          let code = u32::from(ch);
          code == 0 || code == 0x0A || code == 0x0D || code > 0xFF
        }) {
          return Err(OpError::type_("The status text is invalid"));
        }
        text
      }
      None => String::new(),
    };
  let headers = match yuzuko_core::dictionary_member(scope, object, "headers")?
  {
    Some(value) => read_header_init(scope, Some(value))?,
    None => Vec::new(),
  };
  Ok((status, status_text, headers))
}

fn from_bytes(bytes: Vec<u8>) -> crate::blob::BlobSource {
  crate::blob::BlobSource::from_vec(bytes)
}

pub(crate) fn extract_body(
  scope: &mut v8::PinScope,
  body: Option<v8::Local<v8::Value>>,
) -> Result<Option<Extracted>, OpError> {
  let Some(body) = body.filter(|value| !value.is_null_or_undefined()) else {
    return Ok(None);
  };
  if let Ok(object) = v8::Local::<v8::Object>::try_from(body)
    && let Some(form) = unsafe {
      yuzuko_core::op::host_ref::<crate::http::form::FormData>(scope, object)
    }
  {
    let (source, mime) = crate::http::form::encode(form.get());
    return Ok(Some(Extracted::Source(source, Some(mime))));
  }
  if let Some((source, mime)) = crate::blob::blob_body(scope, body) {
    let mime = (!mime.is_empty()).then_some(mime);
    return Ok(Some(Extracted::Source(source, mime)));
  }
  if let Some(bytes) = crate::js_buffers::buffer_source(scope, body)? {
    return Ok(Some(Extracted::Source(from_bytes(bytes), None)));
  }
  if let Ok(object) = v8::Local::<v8::Object>::try_from(body) {
    if let Some(params) = unsafe {
      yuzuko_core::op::host_ref::<crate::url::UrlSearchParams>(scope, object)
    } {
      let text = params.get().serialized();
      return Ok(Some(Extracted::Source(
        from_bytes(text.into_bytes()),
        Some("application/x-www-form-urlencoded;charset=UTF-8".to_string()),
      )));
    }
    if unsafe {
      yuzuko_core::op::host_ref::<crate::stream::ReadableStream>(scope, object)
    }
    .is_some()
    {
      let global = v8::Global::new(scope, object);
      let id = crate::stream::stream_id_of(scope, &global).unwrap_or(0);
      if crate::stream::is_disturbed(id) || crate::stream::is_locked(id) {
        return Err(OpError::type_("Body has already been used"));
      }
      return Ok(Some(Extracted::Stream(global, None)));
    }
  }
  let text = {
    v8::tc_scope!(let tc, scope);
    match body.to_string(tc) {
      Some(text) => Ok(text.to_rust_string_lossy(tc)),
      None => Err(tc.exception().map(|value| v8::Global::new(tc, value))),
    }
  };
  match text {
    Ok(text) => Ok(Some(Extracted::Source(
      from_bytes(text.into_bytes()),
      Some("text/plain;charset=UTF-8".to_string()),
    ))),
    Err(Some(thrown)) => Err(OpError::Thrown(Box::new(thrown))),
    Err(None) => Err(OpError::type_("The response body is invalid")),
  }
}

pub(crate) fn read_header_init(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
) -> Result<Vec<(String, String)>, OpError> {
  let Some(init) = init else {
    return Ok(Vec::new());
  };
  if init.is_null() {
    return Err(OpError::type_("Headers initialization cannot be null"));
  }
  if init.is_undefined() {
    return Ok(Vec::new());
  }
  let object = v8::Local::<v8::Object>::try_from(init)
    .map_err(|_| OpError::type_("Headers initialization is not an object"))?;
  // HeadersInit is a sequence when @@iterator is present, including a Headers
  // object whose iterator was replaced.
  if let Some(method) = yuzuko_core::iterator_method(scope, object)? {
    return read_header_pairs(scope, object, method);
  }
  read_header_record(scope, object)
}

fn latin1_string(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<String, OpError> {
  let captured = {
    v8::tc_scope!(let tc, scope);
    match value.to_string(tc) {
      Some(text) => {
        let text = text.to_rust_string_lossy(tc);
        if text.chars().any(|ch| u32::from(ch) > 0xFF) {
          Err(None)
        } else {
          Ok(text)
        }
      }
      None => Err(tc.exception().map(|value| v8::Global::new(tc, value))),
    }
  };
  match captured {
    Ok(text) => Ok(text),
    Err(Some(thrown)) => Err(OpError::Thrown(Box::new(thrown))),
    Err(None) => Err(OpError::type_("The string is not a ByteString")),
  }
}

fn realm_method<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object_name: &str,
  method: &str,
) -> Result<(v8::Local<'s, v8::Object>, v8::Local<'s, v8::Function>), OpError> {
  let global = scope.get_current_context().global(scope);
  let object_key = v8::String::new(scope, object_name).unwrap();
  let object = global
    .get(scope, object_key.into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    .ok_or_else(|| OpError::type_("The header record is invalid"))?;
  let method_key = v8::String::new(scope, method).unwrap();
  let function = object
    .get(scope, method_key.into())
    .and_then(|value| v8::Local::<v8::Function>::try_from(value).ok())
    .ok_or_else(|| OpError::type_("The header record is invalid"))?;
  Ok((object, function))
}

/// `sequence<sequence<ByteString>>`, then the pair checks of "fill a Headers".
fn read_header_pairs(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  method: v8::Local<v8::Function>,
) -> Result<Vec<(String, String)>, OpError> {
  const NOT_ITERABLE: &str = "Headers initialization is not iterable";
  const NOT_PAIR: &str = "A header pair is required";
  let iterator =
    SequenceIterator::from_method(scope, object, method, NOT_ITERABLE)?;
  let mut items = Vec::new();
  while let Some(item) = iterator.next(scope)? {
    let pair = v8::Local::<v8::Object>::try_from(item)
      .map_err(|_| OpError::type_(NOT_PAIR))?;
    let strings = SequenceIterator::open(scope, pair, NOT_PAIR)?;
    let mut pair = Vec::new();
    while let Some(value) = strings.next(scope)? {
      pair.push(latin1_string(scope, value)?);
    }
    items.push(pair);
  }
  items
    .into_iter()
    .map(|pair| {
      let Ok([name, value]) = <[String; 2]>::try_from(pair) else {
        return Err(OpError::type_("A header pair must have two items"));
      };
      // Keep the caller’s spelling. `append` byte-lowercases the stored name.
      let _ = normalize_header(&name)?;
      Ok((name, normalize_value(&value)?))
    })
    .collect()
}

fn read_header_record(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Vec<(String, String)>, OpError> {
  // Web IDL record conversion: OwnPropertyKeys, then GetOwnProperty, then
  // ByteString(key) before Get, skipping non-enumerable keys.
  let (reflect, own_keys) = realm_method(scope, "Reflect", "ownKeys")?;
  let keys_value = yuzuko_core::call_function(
    scope,
    own_keys,
    reflect.into(),
    &[object.into()],
  )?;
  let keys = v8::Local::<v8::Array>::try_from(keys_value)
    .map_err(|_| OpError::type_("Reflect.ownKeys did not return an array"))?;
  let (object_ctor, get_descriptor) =
    realm_method(scope, "Object", "getOwnPropertyDescriptor")?;
  let mut pairs = Vec::new();
  for index in 0..keys.length() {
    let key = keys
      .get_index(scope, index)
      .ok_or_else(|| OpError::type_("A header name is required"))?;
    let descriptor = yuzuko_core::call_function(
      scope,
      get_descriptor,
      object_ctor.into(),
      &[object.into(), key],
    )?;
    if descriptor.is_undefined() || !descriptor_enumerable(scope, descriptor)? {
      continue;
    }
    let name = latin1_string(scope, key)?;
    let value = yuzuko_core::get_property(scope, object, key)?;
    let value = latin1_string(scope, value)?;
    let _ = normalize_header(&name)?;
    pairs.push((name, normalize_value(&value)?));
  }
  Ok(pairs)
}

fn descriptor_enumerable(
  scope: &mut v8::PinScope,
  descriptor: v8::Local<v8::Value>,
) -> Result<bool, OpError> {
  let object = v8::Local::<v8::Object>::try_from(descriptor)
    .map_err(|_| OpError::type_("The property descriptor is invalid"))?;
  let key = v8::String::new(scope, "enumerable").unwrap();
  let value = yuzuko_core::get_property(scope, object, key.into())?;
  Ok(value.boolean_value(scope))
}

pub(crate) fn normalize_header(name: &str) -> Result<String, OpError> {
  if name.is_empty()
    || !name.bytes().all(|byte| {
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
    return Err(OpError::type_("The header name is invalid"));
  }
  Ok(name.to_ascii_lowercase())
}

/// Unrestricted fetch posture: no request header is forbidden.
fn is_forbidden_request_header(_name: &str, _value: &str) -> bool {
  false
}

fn is_no_cors_name(name: &str) -> bool {
  matches!(
    name,
    "accept" | "accept-language" | "content-language" | "content-type"
  )
}

fn is_no_cors_safelisted(name: &str, value: &str) -> bool {
  is_no_cors_name(name) && is_cors_safelisted(name, value)
}

fn is_cors_safelisted(name: &str, value: &str) -> bool {
  if value.len() > 128 {
    return false;
  }
  match name {
    "accept" => !value.bytes().any(cors_unsafe_byte),
    "accept-language" | "content-language" => {
      value.bytes().all(is_language_byte)
    }
    "content-type" => safelisted_content_type(value),
    _ => false,
  }
}

fn cors_unsafe_byte(byte: u8) -> bool {
  (byte < 0x20 && byte != b'\t')
    || matches!(
      byte,
      b'"'
        | b'('
        | b')'
        | b':'
        | b'<'
        | b'>'
        | b'?'
        | b'@'
        | b'['
        | b'\\'
        | b']'
        | b'{'
        | b'}'
        | 0x7f
    )
}

fn is_language_byte(byte: u8) -> bool {
  byte.is_ascii_alphanumeric()
    || matches!(byte, b' ' | b'*' | b',' | b'-' | b'.' | b';' | b'=')
}

/// Fetch's CORS-safelisted `Content-Type`: no CORS-unsafe byte, and the
/// essence of the parsed MIME type is one of the three form types.
fn safelisted_content_type(value: &str) -> bool {
  if value.bytes().any(cors_unsafe_byte) {
    return false;
  }
  matches!(
    crate::text::mime::mime_essence(value).as_deref(),
    Some(
      "application/x-www-form-urlencoded"
        | "multipart/form-data"
        | "text/plain"
    )
  )
}

/// Fetch header-value normalize: strip leading and trailing HTTP whitespace,
/// then reject NUL and HTTP newlines. Code points above U+00FF are not a
/// `ByteString`.
pub(crate) fn normalize_value(value: &str) -> Result<String, OpError> {
  if value.chars().any(|ch| u32::from(ch) > 0xFF) {
    return Err(OpError::type_("The header value is invalid"));
  }
  let value = value.trim_matches(crate::text::mime::is_http_whitespace);
  if value
    .chars()
    .any(|ch| ch == '\0' || ch == '\n' || ch == '\r')
  {
    return Err(OpError::type_("The header value is invalid"));
  }
  Ok(value.to_string())
}

pub(crate) fn header_list_value(
  pairs: &[(String, String)],
  name: &str,
) -> String {
  let mut combined = String::new();
  let mut any = false;
  for (key, value) in pairs {
    if key != name {
      continue;
    }
    if any {
      combined.push_str(", ");
    }
    any = true;
    combined.push_str(value);
  }
  combined
}

#[cfg(test)]
mod tests {
  use super::blob_satisfying_range;
  use super::ranged_blob;
  use crate::blob::BlobSource;

  fn headers(range: &str) -> Vec<(String, String)> {
    vec![("range".to_string(), range.to_string())]
  }

  fn slice_text(data: &str, range: &str) -> Result<String, ()> {
    let source = BlobSource::from_vec(data.as_bytes().to_vec());
    let loaded = ranged_blob(
      source,
      "text/plain".to_string(),
      "blob:null/test".to_string(),
      &headers(range),
    )?;
    assert_eq!(loaded.status, 206);
    assert_eq!(loaded.status_text, "Partial Content");
    assert!(loaded.force_type);
    let bytes = loaded.source.read_all().unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let length = loaded.content_length.unwrap();
    assert_eq!(length, text.len() as u64);
    Ok(format!(
      "{text}|{}|{}",
      length,
      loaded.content_range.unwrap()
    ))
  }

  #[test]
  fn supported_blob_ranges_match_wpt() {
    let cases = [
      (
        "A simple Hello, World! example",
        "bytes=9-21",
        "Hello, World!|13|bytes 9-21/30",
      ),
      ("Range with no end", "bytes=11-", "no end|6|bytes 11-16/17"),
      (
        "Range with no start",
        "bytes=-8",
        "no start|8|bytes 11-18/19",
      ),
      (
        "A simple Hello, World! example",
        "bytes= \t9-21",
        "Hello, World!|13|bytes 9-21/30",
      ),
      (
        "Not much here",
        "bytes=4-100000000000",
        "much here|9|bytes 4-12/13",
      ),
      ("Not much here", "bytes=4-13", "much here|9|bytes 4-12/13"),
      (
        "Valid whitespace #1",
        "bytes=5 - 10",
        " white|6|bytes 5-10/19",
      ),
      (
        "Valid whitespace #2",
        "bytes=-\t 5",
        "ce #2|5|bytes 14-18/19",
      ),
      (
        "Valid whitespace #3",
        "bytes \t =\t 6-",
        "whitespace #3|13|bytes 6-18/19",
      ),
    ];
    for (data, range, expected) in cases {
      assert_eq!(slice_text(data, range).unwrap(), expected, "{range}");
    }
  }

  #[test]
  fn unsupported_blob_ranges_are_network_errors() {
    let ranges = [
      "",
      "byte=0-",
      "BYTES=0-5",
      "ByTes=0-5",
      "bytes",
      "bytes\t \t",
      "bytes=\u{000C}0-5",
      "bytes=0\u{000C}-5",
      "bytes=\u{000B}0-5",
      "bytes=0-5,15-",
      "bytes=0-5, 15-",
      "bytes=0-5,",
      "bytes=-",
      "bytes=10-5",
      "bytes=x-5",
      "bytes=5",
      "bytes=5-x",
      "bytes=+0-5",
      "bytes=+5-",
      "bytes=0-+5",
      "bytes=x",
      "bytes 5-",
      "5-",
      "bytes=100000-",
      "bytes=13-",
    ];
    for range in ranges {
      let error = slice_text("Not much here", range);
      assert!(error.is_err(), "{range}");
    }
  }

  #[test]
  fn missing_range_header_keeps_the_whole_blob() {
    let source = BlobSource::from_vec(b"whole".to_vec());
    assert_eq!(blob_satisfying_range(&[], source.size()).unwrap(), None);
    let loaded =
      ranged_blob(source, String::new(), "blob:null/test".to_string(), &[])
        .unwrap();
    assert_eq!(loaded.status, 200);
    assert!(!loaded.force_type);
    assert!(loaded.content_range.is_none());
    assert_eq!(loaded.source.read_all().unwrap(), b"whole");
  }

  #[test]
  fn repeated_range_headers_fail() {
    let headers = vec![
      ("Range".to_string(), "bytes=0-1".to_string()),
      ("range".to_string(), "bytes=2-3".to_string()),
    ];
    assert!(blob_satisfying_range(&headers, 10).is_err());
  }
}

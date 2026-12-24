//! `XMLHttpRequest`. An asynchronous completion dispatches
//! `readystatechange`, `loadstart`, `progress`, one of `load`, `error`, or
//! `timeout`, and `loadend`. A synchronous `send` dispatches
//! `readystatechange`, `load`, and `loadend` before it returns.

use std::cell::RefCell;

use yuzuko_core::op::{FromV8, Js, OpError, traced, traced_local};
use yuzuko_macros::op;
use yuzuko_winter::{XhrResponseValue, XhrSend, XhrState, extract_xhr_body};

use super::common::define_constant;
use crate::event::dispatch_progress;
use crate::event::target::EventTarget;

#[repr(C)]
pub struct XMLHttpRequest {
  base: EventTarget,
  inner: RefCell<XhrState>,
  /// The object `response` returned, and the `send` it came from.
  response: RefCell<Option<(u64, v8::TracedReference<v8::Value>)>>,
}

unsafe impl v8::cppgc::GarbageCollected for XMLHttpRequest {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    if let Ok(response) = self.response.try_borrow()
      && let Some((_, value)) = response.as_ref()
    {
      visitor.trace(value);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"XMLHttpRequest"
  }
}

#[op(inherit = EventTarget)]
impl XMLHttpRequest {
  #[constructor]
  fn new() -> Self {
    Self {
      base: EventTarget::new(),
      inner: RefCell::new(XhrState::new()),
      response: RefCell::new(None),
    }
  }

  /// `.length` stays 2. An omitted third argument is asynchronous. An
  /// explicit `undefined` is synchronous, because WebIDL boolean conversion
  /// of `undefined` is false.
  #[length(2)]
  fn open(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
    args: &v8::FunctionCallbackArguments,
    method: String,
    url: String,
  ) -> Result<(), OpError> {
    let asynchronous = if args.length() < 3 {
      true
    } else {
      args.get(2).boolean_value(scope)
    };
    let username = optional_string(scope, args, 3)?;
    let password = optional_string(scope, args, 4)?;
    let fire = self.inner.borrow().open(
      &method,
      &url,
      asynchronous,
      username.as_deref(),
      password.as_deref(),
    )?;
    if fire {
      dispatch_readystatechange(scope, object);
    }
    Ok(())
  }

  #[rename("setRequestHeader")]
  fn set_request_header(
    &self,
    name: String,
    value: String,
  ) -> Result<(), OpError> {
    self.inner.borrow().set_request_header(&name, &value)
  }

  fn send(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
    body: Option<v8::Local<v8::Value>>,
  ) -> Result<(), OpError> {
    // Extract before `send` stores the flag. `ToString` can reenter.
    // `GET` and `HEAD` skip extraction, so a value that would throw is ignored.
    // An asynchronous request stays `OPENED` until the queued task. A
    // synchronous request dispatches before this returns.
    let carries = self.inner.borrow().carries_body()?;
    let extracted = if carries {
      extract_xhr_body(scope, body)?
    } else {
      None
    };
    let sent = self.inner.borrow().send(extracted)?;
    match sent {
      XhrSend::Load(generation, request) => {
        let object = v8::Global::new(scope, object);
        let loaded = std::sync::Arc::new(std::sync::Mutex::new(None));
        let result = std::sync::Arc::clone(&loaded);
        // Keeps the event loop awake until the loading thread is done.
        let done = yuzuko_core::listen(move |scope| {
          let object = v8::Local::new(scope, &object);
          let outcome = result.lock().ok().and_then(|mut slot| slot.take());
          receive(scope, object, generation, outcome);
          settle(scope, object, generation);
        });
        std::thread::spawn(move || {
          let outcome = request.run();
          if let Ok(mut slot) = loaded.lock() {
            *slot = Some(outcome);
          }
          done.notify();
        });
      }
      XhrSend::Queued(generation) => {
        let object = v8::Global::new(scope, object);
        yuzuko_core::enqueue(move |scope| {
          let object = v8::Local::new(scope, &object);
          settle(scope, object, generation);
        });
      }
      XhrSend::Finished(generation, note) => {
        settle_sync(scope, object, generation, &note);
      }
    }
    Ok(())
  }

  fn abort(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
  ) {
    if !self.inner.borrow().begin_abort() {
      return;
    }
    // `readyState` is `DONE` for these events. `finish_abort` then sets
    // `UNSENT` without another `readystatechange`.
    dispatch_readystatechange(scope, object);
    dispatch_stopped(scope, object, "abort");
    self.inner.borrow().finish_abort();
  }

  #[rename("overrideMimeType")]
  fn override_mime_type(&self, mime: String) -> Result<(), OpError> {
    self.inner.borrow().override_mime_type(&mime)
  }

  #[rename("getResponseHeader")]
  fn get_response_header(
    &self,
    scope: &mut v8::PinScope,
    name: String,
  ) -> Result<Js, OpError> {
    match self.inner.borrow().response_header(&name)? {
      Some(value) => {
        let text = v8::String::new(scope, &value).unwrap();
        let local: v8::Local<v8::Value> = text.into();
        Ok(Js(v8::Global::new(scope, local)))
      }
      None => Ok(Js::null(scope)),
    }
  }

  #[rename("getAllResponseHeaders")]
  fn get_all_response_headers(&self) -> String {
    self.inner.borrow().all_response_headers()
  }

  #[getter]
  fn status(&self) -> f64 {
    self.inner.borrow().status()
  }

  #[getter]
  #[rename("readyState")]
  fn ready_state(&self) -> f64 {
    f64::from(self.inner.borrow().ready_state())
  }

  #[getter]
  fn timeout(&self) -> f64 {
    f64::from(self.inner.borrow().timeout())
  }

  #[setter]
  fn timeout(
    &self,
    scope: &mut v8::PinScope,
    #[this] object: v8::Local<v8::Object>,
    value: v8::Local<v8::Value>,
  ) {
    let Some(millis) = unsigned_long(scope, value) else {
      return;
    };
    if !self.inner.borrow().set_timeout(millis) {
      return;
    }
    dispatch_readystatechange(scope, object);
    dispatch_stopped(scope, object, "timeout");
  }

  #[getter]
  #[rename("statusText")]
  fn status_text(&self) -> String {
    self.inner.borrow().status_text()
  }

  #[getter]
  #[rename("responseText")]
  fn response_text(&self) -> Result<String, OpError> {
    let inner = self.inner.borrow();
    if !matches!(inner.response_type(), "" | "text") {
      return Err(OpError::dom(
        "InvalidStateError",
        "The response is not text",
      ));
    }
    Ok(inner.response_text())
  }

  #[getter]
  #[rename("responseType")]
  fn response_type(&self) -> String {
    self.inner.borrow().response_type().to_string()
  }

  #[setter]
  #[rename("responseType")]
  fn response_type(&self, value: String) -> Result<(), OpError> {
    self.inner.borrow().set_response_type(&value)
  }

  #[getter]
  fn response(&self, scope: &mut v8::PinScope) -> Js {
    let (generation, data) = {
      let inner = self.inner.borrow();
      (inner.generation(), inner.response())
    };
    let keeps =
      !matches!(data, XhrResponseValue::Null | XhrResponseValue::Text(_));
    if keeps
      && let Some((stored, value)) = self.response.borrow().as_ref()
      && *stored == generation
      && let Some(value) = traced_local(scope, value)
    {
      return Js(v8::Global::new(scope, value));
    }
    let value = response_object(scope, data);
    if keeps {
      *self.response.borrow_mut() = Some((generation, traced(scope, value)));
    }
    Js(v8::Global::new(scope, value))
  }
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  XMLHttpRequest::install(scope);
  let constructor = XMLHttpRequest::template(scope)
    .get_function(scope)
    .expect("XMLHttpRequest");
  crate::event::target::define_prototype_event_handlers(
    scope,
    constructor,
    &[
      "loadstart",
      "progress",
      "load",
      "error",
      "loadend",
      "abort",
      "timeout",
      "readystatechange",
    ],
  );
  let constructor = v8::Local::<v8::Object>::try_from(
    v8::Local::<v8::Value>::from(constructor),
  )
  .expect("XMLHttpRequest constructor");
  let prototype = constructor
    .get(scope, v8::String::new(scope, "prototype").unwrap().into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    .expect("XMLHttpRequest prototype");
  for (name, value) in [
    ("UNSENT", 0),
    ("OPENED", 1),
    ("HEADERS_RECEIVED", 2),
    ("LOADING", 3),
    ("DONE", 4),
  ] {
    define_constant(scope, constructor, name, value);
    define_constant(scope, prototype, name, value);
  }
}

fn response_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  data: XhrResponseValue,
) -> v8::Local<'s, v8::Value> {
  match data {
    XhrResponseValue::Null => v8::null(scope).into(),
    XhrResponseValue::Text(text) => match v8::String::new(scope, &text) {
      Some(text) => text.into(),
      // Longer than a JavaScript string can be.
      None => v8::String::empty(scope).into(),
    },
    XhrResponseValue::ArrayBuffer(bytes) => {
      yuzuko_winter::array_buffer(scope, bytes).into()
    }
    XhrResponseValue::Blob(bytes, mime) => {
      yuzuko_winter::new_script_blob(scope, bytes, &mime).into()
    }
    XhrResponseValue::Json(text) => {
      let Some(text) = v8::String::new(scope, &text) else {
        return v8::null(scope).into();
      };
      // A body that is not JSON reads as `null`, without an exception.
      v8::tc_scope!(let tc, scope);
      let parsed = v8::json::parse(tc, text);
      match parsed {
        Some(value) => v8::Local::new(tc, value),
        None => v8::null(tc).into(),
      }
    }
  }
}

fn optional_string(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> Result<Option<String>, OpError> {
  if index >= args.length() {
    return Ok(None);
  }
  let value = args.get(index);
  if value.is_null_or_undefined() {
    return Ok(None);
  }
  FromV8::from_v8(scope, value).map(Some)
}

fn record_xhr_resource(
  scope: &mut v8::PinScope,
  note: &yuzuko_winter::XhrProgress,
) {
  if note.type_name != "load" {
    return;
  }
  let Some(resource) = &note.resource else {
    return;
  };
  yuzuko_core::resource_timing::report(
    scope,
    &yuzuko_core::resource_timing::ResourceSample {
      name: resource.name.clone(),
      initiator_type: "xmlhttprequest",
      fetch_start: resource.fetch_start,
      response_start: resource.response_start,
      response_end: resource.response_end,
      protocol: resource.protocol.clone(),
      status: resource.status,
      content_type: resource.content_type.clone(),
      decoded_body_size: resource.decoded_body_size,
      encoded_body_size: resource.encoded_body_size,
    },
  );
}

/// Synchronous success. No `loadstart` and no `progress`. `open` during
/// `readystatechange` bumps the generation and stops the rest. `abort` of a
/// finished request does not, so `load` and `loadend` still run.
fn settle_sync(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  generation: u64,
  note: &yuzuko_winter::XhrProgress,
) {
  record_xhr_resource(scope, note);
  dispatch_readystatechange(scope, object);
  if !still_current(scope, object, generation) {
    return;
  }
  dispatch_progress(
    scope,
    object,
    note.type_name,
    note.length_computable,
    note.loaded,
    note.total,
  );
  if !still_current(scope, object, generation) {
    return;
  }
  dispatch_progress(
    scope,
    object,
    "loadend",
    note.length_computable,
    note.loaded,
    note.total,
  );
}

fn receive(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  generation: u64,
  outcome: Option<yuzuko_winter::XhrOutcome>,
) {
  let Some(xhr) =
    (unsafe { yuzuko_core::op::host_ref::<XMLHttpRequest>(scope, object) })
  else {
    return;
  };
  // A thread that panicked leaves no outcome.
  match outcome {
    Some(outcome) => xhr.get().inner.borrow().receive(generation, outcome),
    None => xhr.get().inner.borrow().fail(generation),
  }
}

fn settle(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  generation: u64,
) {
  let note = {
    let Some(xhr) =
      (unsafe { yuzuko_core::op::host_ref::<XMLHttpRequest>(scope, object) })
    else {
      return;
    };
    xhr.get().inner.borrow().publish(generation)
  };
  let Some(note) = note else {
    return;
  };
  record_xhr_resource(scope, &note);
  dispatch_readystatechange(scope, object);
  if !still_current(scope, object, generation) {
    return;
  }
  dispatch_progress(
    scope,
    object,
    "loadstart",
    note.length_computable,
    0.0,
    note.total,
  );
  if !still_current(scope, object, generation) {
    return;
  }
  if note.type_name == "load" && note.loaded > 0.0 {
    dispatch_progress(
      scope,
      object,
      "progress",
      note.length_computable,
      note.loaded,
      note.total,
    );
    if !still_current(scope, object, generation) {
      return;
    }
  }
  dispatch_progress(
    scope,
    object,
    note.type_name,
    note.length_computable,
    note.loaded,
    note.total,
  );
  if !still_current(scope, object, generation) {
    return;
  }
  dispatch_progress(
    scope,
    object,
    "loadend",
    note.length_computable,
    note.loaded,
    note.total,
  );
}

fn dispatch_readystatechange(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) {
  crate::dispatch_trusted_event(scope, object, "readystatechange");
}

fn dispatch_stopped(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  type_name: &str,
) {
  dispatch_progress(scope, object, type_name, false, 0.0, 0.0);
  dispatch_progress(scope, object, "loadend", false, 0.0, 0.0);
}

fn still_current(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  generation: u64,
) -> bool {
  let Some(xhr) =
    (unsafe { yuzuko_core::op::host_ref::<XMLHttpRequest>(scope, object) })
  else {
    return false;
  };
  xhr.get().inner.borrow().is_current(generation)
}

/// WebIDL unsigned long: `ToNumber`, then modulo 2^32. Non-finite values are 0.
fn unsigned_long(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<u32> {
  let number = value.number_value(scope)?;
  if !number.is_finite() || number == 0.0 {
    return Some(0);
  }
  let width = 4294967296.0;
  let mut modulo = number.trunc() % width;
  if modulo < 0.0 {
    modulo += width;
  }
  Some(modulo as u32)
}

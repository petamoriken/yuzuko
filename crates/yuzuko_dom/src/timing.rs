//! Resource, navigation, and event timing entries.
//!
//! The constructors are illegal. `performance.mark` does not create the
//! navigation entry; the first timeline read does. Event entries are stored
//! against the smallest registered `durationThreshold`, or 104 ms when no
//! `"event"` observer is registered.

use std::cell::RefCell;

use yuzuko_core::op::{Js, OpError, traced, traced_local};
use yuzuko_core::{
  define_data, define_data_bool, define_data_number, define_data_string,
};
use yuzuko_macros::op;

use crate::performance::{self, PerformanceEntry, fill_entry, new_entry};
use crate::util::{self, key};

const EVENT_TYPES: &[&str] = &[
  "click",
  "contextmenu",
  "dblclick",
  "pointerdown",
  "pointerup",
  "pointermove",
  "keydown",
  "keyup",
  "wheel",
  "mousedown",
  "mouseup",
  "touchstart",
  "touchend",
];

#[repr(C)]
pub(crate) struct PerformanceResourceTiming {
  pub(crate) base: PerformanceEntry,
  initiator_type: String,
  protocol: String,
  status: u16,
  content_type: String,
  decoded: f64,
  encoded: f64,
  transfer: f64,
  fetch_start: f64,
  response_start: f64,
  response_end: f64,
  server_timing: RefCell<Option<v8::TracedReference<v8::Array>>>,
}

unsafe impl v8::cppgc::GarbageCollected for PerformanceResourceTiming {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    if let Ok(server_timing) = self.server_timing.try_borrow() {
      visitor.trace(&*server_timing);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"PerformanceResourceTiming"
  }
}

#[op(inherit = PerformanceEntry, inspect_after = [
  "initiatorType",
  "nextHopProtocol",
  "responseStatus",
  "decodedBodySize"
])]
impl PerformanceResourceTiming {
  #[getter]
  fn connect_end(&self) -> f64 {
    0.0
  }

  #[getter]
  fn connect_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn content_type(&self) -> String {
    self.content_type.clone()
  }

  #[getter]
  fn decoded_body_size(&self) -> f64 {
    self.decoded
  }

  #[getter]
  fn delivery_type(&self) -> String {
    String::new()
  }

  #[getter]
  fn domain_lookup_end(&self) -> f64 {
    0.0
  }

  #[getter]
  fn domain_lookup_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn encoded_body_size(&self) -> f64 {
    self.encoded
  }

  #[getter]
  fn fetch_start(&self) -> f64 {
    self.fetch_start
  }

  #[getter]
  fn final_response_headers_start(&self) -> f64 {
    self.response_start
  }

  #[getter]
  fn first_interim_response_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn initiator_type(&self) -> String {
    self.initiator_type.clone()
  }

  #[getter]
  fn next_hop_protocol(&self) -> String {
    self.protocol.clone()
  }

  #[getter]
  fn redirect_end(&self) -> f64 {
    0.0
  }

  #[getter]
  fn redirect_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn request_start(&self) -> f64 {
    self.fetch_start
  }

  #[getter]
  fn response_end(&self) -> f64 {
    self.response_end
  }

  #[getter]
  fn response_start(&self) -> f64 {
    self.response_start
  }

  #[getter]
  fn response_status(&self) -> f64 {
    f64::from(self.status)
  }

  #[getter]
  fn secure_connection_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn server_timing(&self, scope: &mut v8::PinScope) -> Js {
    server_timing_value(scope, &self.server_timing)
  }

  #[getter]
  fn transfer_size(&self) -> f64 {
    self.transfer
  }

  #[getter]
  fn worker_cache_lookup_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn worker_router_evaluation_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn worker_start(&self) -> f64 {
    0.0
  }

  /// The value is `"non-blocking"`. There is no document to block on.
  #[getter]
  fn render_blocking_status(&self) -> String {
    "non-blocking".to_string()
  }

  #[rename("toJSON")]
  fn to_json(&self, scope: &mut v8::PinScope) -> Js {
    let object = v8::Object::new(scope);
    self.write_json(scope, object);
    owned_value(scope, object.into())
  }
}

impl PerformanceResourceTiming {
  fn write_json(
    &self,
    scope: &mut v8::PinScope,
    object: v8::Local<v8::Object>,
  ) {
    fill_entry(scope, object, &self.base);
    define_data_number(scope, object, "connectEnd", 0.0);
    define_data_number(scope, object, "connectStart", 0.0);
    define_data_string(scope, object, "contentType", &self.content_type);
    define_data_number(scope, object, "decodedBodySize", self.decoded);
    define_data_string(scope, object, "deliveryType", "");
    define_data_number(scope, object, "domainLookupEnd", 0.0);
    define_data_number(scope, object, "domainLookupStart", 0.0);
    define_data_number(scope, object, "encodedBodySize", self.encoded);
    define_data_number(scope, object, "fetchStart", self.fetch_start);
    define_data_number(
      scope,
      object,
      "finalResponseHeadersStart",
      self.response_start,
    );
    define_data_number(scope, object, "firstInterimResponseStart", 0.0);
    define_data_string(scope, object, "initiatorType", &self.initiator_type);
    define_data_string(scope, object, "nextHopProtocol", &self.protocol);
    define_data_number(scope, object, "redirectEnd", 0.0);
    define_data_number(scope, object, "redirectStart", 0.0);
    define_data_string(scope, object, "renderBlockingStatus", "non-blocking");
    define_data_number(scope, object, "requestStart", self.fetch_start);
    define_data_number(scope, object, "responseEnd", self.response_end);
    define_data_number(scope, object, "responseStart", self.response_start);
    define_data_number(scope, object, "responseStatus", f64::from(self.status));
    define_data_number(scope, object, "secureConnectionStart", 0.0);
    let server_timing = server_timing_local(scope, &self.server_timing);
    define_data(scope, object, "serverTiming", server_timing);
    define_data_number(scope, object, "transferSize", self.transfer);
    define_data_number(scope, object, "workerCacheLookupStart", 0.0);
    define_data_number(scope, object, "workerRouterEvaluationStart", 0.0);
    define_data_number(scope, object, "workerStart", 0.0);
  }
}

#[repr(C)]
struct PerformanceNavigationTiming {
  base: PerformanceResourceTiming,
}

unsafe impl v8::cppgc::GarbageCollected for PerformanceNavigationTiming {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"PerformanceNavigationTiming"
  }
}

#[op(inherit = PerformanceResourceTiming, inspect_after = ["type"])]
impl PerformanceNavigationTiming {
  #[getter]
  fn dom_complete(&self) -> f64 {
    0.0
  }

  #[getter]
  fn dom_content_loaded_event_end(&self) -> f64 {
    0.0
  }

  #[getter]
  fn dom_content_loaded_event_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn dom_interactive(&self) -> f64 {
    0.0
  }

  #[getter]
  fn load_event_end(&self) -> f64 {
    0.0
  }

  #[getter]
  fn load_event_start(&self) -> f64 {
    0.0
  }

  #[getter]
  fn redirect_count(&self) -> f64 {
    0.0
  }

  #[getter]
  #[rename("type")]
  fn type_(&self) -> String {
    "navigate".to_string()
  }

  #[getter]
  fn unload_event_end(&self) -> f64 {
    0.0
  }

  #[getter]
  fn unload_event_start(&self) -> f64 {
    0.0
  }

  #[rename("toJSON")]
  fn to_json(&self, scope: &mut v8::PinScope) -> Js {
    let object = v8::Object::new(scope);
    self.base.write_json(scope, object);
    define_data_number(scope, object, "domComplete", 0.0);
    define_data_number(scope, object, "domContentLoadedEventEnd", 0.0);
    define_data_number(scope, object, "domContentLoadedEventStart", 0.0);
    define_data_number(scope, object, "domInteractive", 0.0);
    define_data_number(scope, object, "loadEventEnd", 0.0);
    define_data_number(scope, object, "loadEventStart", 0.0);
    define_data_number(scope, object, "redirectCount", 0.0);
    define_data_string(scope, object, "type", "navigate");
    define_data_number(scope, object, "unloadEventEnd", 0.0);
    define_data_number(scope, object, "unloadEventStart", 0.0);
    owned_value(scope, object.into())
  }
}

#[repr(C)]
struct PerformanceEventTiming {
  base: PerformanceEntry,
  processing_start: f64,
  processing_end: f64,
  cancelable: bool,
  interaction_id: u32,
}

unsafe impl v8::cppgc::GarbageCollected for PerformanceEventTiming {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"PerformanceEventTiming"
  }
}

#[op(inherit = PerformanceEntry, inspect_after = [
  "processingStart",
  "processingEnd",
  "interactionId"
])]
impl PerformanceEventTiming {
  #[getter]
  fn cancelable(&self) -> bool {
    self.cancelable
  }

  #[getter]
  fn interaction_id(&self) -> f64 {
    f64::from(self.interaction_id)
  }

  #[getter]
  fn processing_end(&self) -> f64 {
    self.processing_end
  }

  #[getter]
  fn processing_start(&self) -> f64 {
    self.processing_start
  }

  #[getter]
  fn target(&self, scope: &mut v8::PinScope) -> Js {
    Js::null(scope)
  }

  #[rename("toJSON")]
  fn to_json(&self, scope: &mut v8::PinScope) -> Js {
    let object = v8::Object::new(scope);
    fill_entry(scope, object, &self.base);
    define_data_bool(scope, object, "cancelable", self.cancelable);
    define_data_number(
      scope,
      object,
      "interactionId",
      f64::from(self.interaction_id),
    );
    define_data_number(scope, object, "processingEnd", self.processing_end);
    define_data_number(scope, object, "processingStart", self.processing_start);
    define_data(scope, object, "target", v8::null(scope).into());
    owned_value(scope, object.into())
  }
}

struct PerformanceServerTiming;

unsafe impl v8::cppgc::GarbageCollected for PerformanceServerTiming {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"PerformanceServerTiming"
  }
}

#[op(inspect = ["name", "duration", "description"])]
impl PerformanceServerTiming {
  #[getter]
  fn description(&self) -> String {
    String::new()
  }

  #[getter]
  fn duration(&self) -> f64 {
    0.0
  }

  #[getter]
  fn name(&self) -> String {
    String::new()
  }

  #[rename("toJSON")]
  fn to_json(&self, scope: &mut v8::PinScope) -> Js {
    let _ = self;
    let object = v8::Object::new(scope);
    define_data_string(scope, object, "description", "");
    define_data_number(scope, object, "duration", 0.0);
    define_data_string(scope, object, "name", "");
    owned_value(scope, object.into())
  }
}

struct EventCounts;

unsafe impl v8::cppgc::GarbageCollected for EventCounts {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"EventCounts"
  }
}

#[op]
impl EventCounts {
  #[getter]
  fn size(&self) -> f64 {
    performance::event_count_len() as f64
  }

  #[length(1)]
  fn get(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let _ = self;
    let name = count_key(scope, args)?;
    match performance::event_count(&name) {
      Some(count) => Ok(number_value(scope, count as f64)),
      None => Ok(undefined_value(scope)),
    }
  }

  #[length(1)]
  fn has(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<bool, OpError> {
    let _ = self;
    let name = count_key(scope, args)?;
    Ok(performance::event_count(&name).is_some())
  }

  fn entries(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let _ = self;
    count_iterator(scope, CountIter::Entries)
  }

  fn keys(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let _ = self;
    count_iterator(scope, CountIter::Keys)
  }

  fn values(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    let _ = self;
    count_iterator(scope, CountIter::Values)
  }

  #[length(1)]
  fn for_each(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let _ = self;
    if args.length() < 1 || !args.get(0).is_function() {
      return Err(OpError::type_("The callback is not a function."));
    }
    let function = v8::Local::<v8::Function>::try_from(args.get(0))
      .map_err(|_| OpError::type_("The callback is not a function."))?;
    let this_arg = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    let snapshot = performance::event_count_snapshot();
    for (name, count) in snapshot {
      let key = v8::String::new(scope, &name).unwrap();
      let value = v8::Number::new(scope, count as f64);
      let captured = {
        v8::tc_scope!(let tc, scope);
        match function.call(
          tc,
          this_arg,
          &[value.into(), key.into(), this.into()],
        ) {
          Some(_) => Ok(()),
          None => Err(
            tc.exception()
              .map(|exception| v8::Global::new(tc, exception)),
          ),
        }
      };
      if let Err(exception) = captured {
        let Some(exception) = exception else {
          return Err(OpError::type_("The callback failed."));
        };
        return Err(OpError::thrown(scope, v8::Local::new(scope, exception)));
      }
    }
    Ok(())
  }
}

enum CountIter {
  Entries,
  Keys,
  Values,
}

pub(crate) fn install(scope: &mut v8::PinScope) {
  PerformanceResourceTiming::install(scope);
  PerformanceNavigationTiming::install(scope);
  PerformanceEventTiming::install(scope);
  PerformanceServerTiming::install(scope);
  EventCounts::install(scope);
}

pub(crate) fn finish(
  scope: &mut v8::PinScope,
) -> (v8::Global<v8::Object>, v8::Global<v8::Function>) {
  let constructor = EventCounts::template(scope)
    .get_function(scope)
    .expect("EventCounts");
  let prototype = constructor
    .get(scope, key(scope, "prototype").into())
    .and_then(|value| v8::Local::<v8::Object>::try_from(value).ok())
    .expect("EventCounts prototype");
  let entries = prototype
    .get(scope, key(scope, "entries").into())
    .expect("EventCounts entries");
  let symbol = v8::Symbol::get_iterator(scope);
  let _ = prototype.define_own_property(
    scope,
    symbol.into(),
    entries,
    v8::PropertyAttribute::DONT_ENUM,
  );
  let counts = unsafe { yuzuko_core::op::wrap_instance(scope, EventCounts) };
  (v8::Global::new(scope, counts), capture_array_values(scope))
}

pub(crate) fn record_resource(
  scope: &mut v8::PinScope,
  sample: &yuzuko_core::resource_timing::ResourceSample,
) {
  if !performance::admit_resource() {
    performance::fire_resource_full(scope);
    return;
  }
  let duration = sample.response_end - sample.fetch_start;
  let resource = resource_entry(
    scope,
    new_entry(
      sample.name.clone(),
      "resource",
      sample.fetch_start,
      duration,
    ),
    ResourceBody {
      initiator_type: sample.initiator_type.to_string(),
      protocol: sample.protocol.clone(),
      status: sample.status,
      content_type: sample.content_type.clone(),
      decoded: sample.decoded_body_size as f64,
      encoded: sample.encoded_body_size as f64,
      fetch_start: sample.fetch_start,
      response_start: sample.response_start,
      response_end: sample.response_end,
    },
  );
  let name = resource.base.name.clone();
  let start_time = resource.base.start_time;
  let duration = resource.base.duration;
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, resource) };
  performance::queue_entry(
    scope, object, &name, "resource", start_time, duration,
  );
}

pub(crate) fn ensure_navigation(scope: &mut v8::PinScope) {
  if !performance::navigation_pending() {
    return;
  }
  let Some(name) = yuzuko_core::entry_url() else {
    return;
  };
  performance::mark_navigation();
  let resource = resource_entry(
    scope,
    new_entry(name, "navigation", 0.0, 0.0),
    ResourceBody {
      initiator_type: "navigation".to_string(),
      protocol: String::new(),
      status: 0,
      content_type: String::new(),
      decoded: 0.0,
      encoded: 0.0,
      fetch_start: 0.0,
      response_start: 0.0,
      response_end: 0.0,
    },
  );
  let navigation = PerformanceNavigationTiming { base: resource };
  let name = navigation.base.base.name.clone();
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, navigation) };
  performance::queue_entry(scope, object, &name, "navigation", 0.0, 0.0);
}

pub(crate) fn note_event(
  scope: &mut v8::PinScope,
  event: v8::Local<v8::Object>,
  started: f64,
  ended: f64,
) {
  if !crate::event::is_trusted(scope, event) {
    return;
  }
  let Some(type_name) = crate::event::event_type(scope, event) else {
    return;
  };
  if !EVENT_TYPES.contains(&type_name.as_str()) {
    return;
  }
  performance::increment_event_count(&type_name);
  let interaction_id = if is_interaction(&type_name) {
    performance::take_interaction()
  } else {
    0
  };
  let duration = ended - started;
  if duration < performance::event_store_threshold(scope) {
    return;
  }
  let cancelable = crate::event::is_cancelable(scope, event);
  let timing = PerformanceEventTiming {
    base: new_entry(type_name.clone(), "event", started, duration),
    processing_start: started,
    processing_end: ended,
    cancelable,
    interaction_id,
  };
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, timing) };
  performance::queue_entry(
    scope, object, &type_name, "event", started, duration,
  );
}

fn is_interaction(type_name: &str) -> bool {
  matches!(type_name, "pointerdown" | "keydown" | "click")
}

struct ResourceBody {
  initiator_type: String,
  protocol: String,
  status: u16,
  content_type: String,
  decoded: f64,
  encoded: f64,
  fetch_start: f64,
  response_start: f64,
  response_end: f64,
}

fn resource_entry(
  scope: &mut v8::PinScope,
  base: PerformanceEntry,
  body: ResourceBody,
) -> PerformanceResourceTiming {
  PerformanceResourceTiming {
    base,
    initiator_type: body.initiator_type,
    protocol: body.protocol,
    status: body.status,
    content_type: body.content_type,
    decoded: body.decoded,
    encoded: body.encoded,
    transfer: body.encoded,
    fetch_start: body.fetch_start,
    response_start: body.response_start,
    response_end: body.response_end,
    server_timing: RefCell::new(Some(frozen_array(scope))),
  }
}

fn frozen_array(scope: &mut v8::PinScope) -> v8::TracedReference<v8::Array> {
  let array = v8::Array::new(scope, 0);
  let _ = array.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  traced(scope, array)
}

fn server_timing_local<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  server_timing: &RefCell<Option<v8::TracedReference<v8::Array>>>,
) -> v8::Local<'s, v8::Value> {
  server_timing
    .borrow()
    .as_ref()
    .and_then(|reference| traced_local(scope, reference))
    .map(|array| {
      let value: v8::Local<v8::Value> = array.into();
      value
    })
    .unwrap_or_else(|| v8::Array::new(scope, 0).into())
}

fn server_timing_value(
  scope: &mut v8::PinScope,
  server_timing: &RefCell<Option<v8::TracedReference<v8::Array>>>,
) -> Js {
  let value = server_timing_local(scope, server_timing);
  owned_value(scope, value)
}

fn owned_value(scope: &mut v8::PinScope, value: v8::Local<v8::Value>) -> Js {
  Js(v8::Global::new(scope, value))
}

fn capture_array_values(scope: &mut v8::PinScope) -> v8::Global<v8::Function> {
  let global = scope.get_current_context().global(scope);
  let array_key = v8::String::new(scope, "Array").unwrap();
  let constructor = global
    .get_real_named_property(scope, array_key.into())
    .expect("Array");
  let constructor =
    v8::Local::<v8::Object>::try_from(constructor).expect("Array");
  let prototype = constructor
    .get_real_named_property(scope, key(scope, "prototype").into())
    .expect("Array.prototype");
  let prototype =
    v8::Local::<v8::Object>::try_from(prototype).expect("Array.prototype");
  let values = prototype
    .get_real_named_property(scope, key(scope, "values").into())
    .expect("Array.prototype.values");
  let values = v8::Local::<v8::Function>::try_from(values)
    .expect("Array.prototype.values");
  v8::Global::new(scope, values)
}

fn count_key(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<String, OpError> {
  if args.length() < 1 {
    return Err(OpError::type_("The event type is missing."));
  }
  util::try_string(scope, args.get(0))
}

fn count_iterator(
  scope: &mut v8::PinScope,
  kind: CountIter,
) -> Result<Js, OpError> {
  let snapshot = performance::event_count_snapshot();
  let list = v8::Array::new(scope, snapshot.len() as i32);
  for (index, (name, count)) in snapshot.iter().enumerate() {
    let item: v8::Local<v8::Value> = match kind {
      CountIter::Keys => v8::String::new(scope, name).unwrap().into(),
      CountIter::Values => v8::Number::new(scope, *count as f64).into(),
      CountIter::Entries => {
        let pair = v8::Array::new(scope, 2);
        let key = v8::String::new(scope, name).unwrap();
        let value = v8::Number::new(scope, *count as f64);
        yuzuko_core::define_element(scope, pair.into(), 0, key.into());
        yuzuko_core::define_element(scope, pair.into(), 1, value.into());
        pair.into()
      }
    };
    yuzuko_core::define_element(scope, list.into(), index as u32, item);
  }
  let Some(values) = performance::array_values(scope) else {
    return Err(OpError::type_("The iterator is missing."));
  };
  let captured = {
    v8::tc_scope!(let tc, scope);
    match values.call(tc, list.into(), &[]) {
      Some(value) => Ok(v8::Global::new(tc, value)),
      None => Err(
        tc.exception()
          .map(|exception| v8::Global::new(tc, exception)),
      ),
    }
  };
  match captured {
    Ok(value) => Ok(Js(value)),
    Err(Some(exception)) => {
      Err(OpError::thrown(scope, v8::Local::new(scope, exception)))
    }
    Err(None) => Err(OpError::type_("The iterator failed.")),
  }
}

fn number_value(scope: &mut v8::PinScope, number: f64) -> Js {
  owned_value(scope, v8::Number::new(scope, number).into())
}

fn undefined_value(scope: &mut v8::PinScope) -> Js {
  owned_value(scope, v8::undefined(scope).into())
}

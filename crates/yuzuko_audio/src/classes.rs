//! Web Audio classes installed on `globalThis`.

use std::cell::RefCell;
use std::collections::HashMap;

use yuzuko_core::op::{Js, New, OpError};
use yuzuko_dom::EventTarget;
use yuzuko_macros::op;

use crate::decode::{self, DecodeFailure};
use crate::engine::{
  self, AudioSink, ConstructError, Constructed, EvalError, Fault, Kind,
  ModuleStep, NodeShell, Play, ProcessorConfig, RenderHint, Wave, WorkletParam,
};
use crate::util;

fn trace_event(target: &EventTarget, visitor: &mut v8::cppgc::Visitor) {
  v8::cppgc::GarbageCollected::trace(target, visitor);
}

pub(crate) fn op_fault(fault: Fault) -> OpError {
  fault.op()
}

pub(crate) fn as_u32(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u32, OpError> {
  // `channelCount` is a plain `unsigned long`: `ToNumber`, then modulo `2^32`.
  Ok(yuzuko_core::modulo_u32(yuzuko_core::to_number(
    scope, value,
  )?))
}

fn promise_of(
  scope: &mut v8::PinScope,
  settle: impl FnOnce(&mut v8::PinScope, v8::Local<v8::PromiseResolver>),
) -> Js {
  let resolver = v8::PromiseResolver::new(scope).unwrap();
  let promise = resolver.get_promise(scope);
  settle(scope, resolver);
  let promise: v8::Local<v8::Value> = promise.into();
  Js(v8::Global::new(scope, promise))
}

fn resolve_undefined(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
) {
  let value: v8::Local<v8::Value> = v8::undefined(scope).into();
  resolver.resolve(scope, value);
}

fn parse_sink(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<AudioSink, Fault> {
  if value.is_null_or_undefined() {
    return Err(Fault::type_("The audio sink is missing"));
  }
  if value.is_object() {
    let object = v8::Local::<v8::Object>::try_from(value)
      .map_err(|_| Fault::type_("The audio sink is invalid"))?;
    let Some(kind) = util::member(scope, object, "type")? else {
      return Err(Fault::type_("The audio sink type is missing"));
    };
    if !kind.is_string() {
      return Err(Fault::type_("The audio sink type is invalid"));
    }
    return match util::rust_string(scope, kind)?.as_str() {
      "none" => Ok(AudioSink::None),
      _ => Err(Fault::type_("The audio sink type is invalid")),
    };
  }
  Ok(AudioSink::Device(util::rust_string(scope, value)?))
}

fn require_sink(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<AudioSink, OpError> {
  let sink = parse_sink(scope, value).map_err(Fault::op)?;
  engine::known_sink(&sink).map_err(Fault::op)?;
  Ok(sink)
}

fn sink_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  sink: AudioSink,
) -> v8::Local<'s, v8::Value> {
  match sink {
    AudioSink::Device(name) => v8::String::new(scope, &name).unwrap().into(),
    AudioSink::None => {
      let object = v8::Object::new(scope);
      let key = v8::String::new(scope, "type").unwrap();
      let value = v8::String::new(scope, "none").unwrap();
      let _ = object.create_data_property(scope, key.into(), value.into());
      object.into()
    }
  }
}

pub fn require_context(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u64, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The context is not an AudioContext"))?;
  let Some(host) =
    (unsafe { yuzuko_core::op::host_ref::<BaseAudioContext>(scope, object) })
  else {
    return Err(OpError::type_("The context is not an AudioContext"));
  };
  let id = host.get().id;
  if engine::context_rate(id).is_none() {
    return Err(OpError::type_("The context is not an AudioContext"));
  }
  Ok(id)
}

fn node_id(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u64, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The destination is not an AudioNode"))?;
  let Some(host) =
    (unsafe { yuzuko_core::op::host_ref::<AudioNode>(scope, object) })
  else {
    return Err(OpError::type_("The destination is not an AudioNode"));
  };
  Ok(host.get().id)
}

fn parse_hint(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<RenderHint, OpError> {
  if value.is_null() {
    return Err(OpError::type_("renderSizeHint is null"));
  }
  if value.is_number() {
    let size = as_u32(scope, value)?;
    return Ok(RenderHint::Frames(size));
  }
  if value.is_string() {
    return match util::rust_string(scope, value)?.as_str() {
      "default" => Ok(RenderHint::Default),
      "hardware" => Ok(RenderHint::Hardware),
      _ => Err(OpError::type_("renderSizeHint is not supported")),
    };
  }
  Err(OpError::type_("renderSizeHint is invalid"))
}

fn check_latency(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if value.is_number() {
    let number = value
      .number_value(scope)
      .ok_or_else(|| OpError::type_("latencyHint is not a number"))?;
    if !number.is_finite() {
      return Err(OpError::type_("latencyHint is not finite"));
    }
    return Ok(());
  }
  if value.is_string() {
    return match util::rust_string(scope, value)?.as_str() {
      "interactive" | "balanced" | "playback" => Ok(()),
      _ => Err(OpError::type_("latencyHint is invalid")),
    };
  }
  Err(OpError::type_("latencyHint is invalid"))
}

pub(crate) struct NodeOpts {
  pub count: u32,
  pub mode: &'static str,
  pub interpretation: &'static str,
}

pub(crate) fn node_options(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  count: u32,
  mode: &'static str,
  interpretation: &'static str,
) -> Result<NodeOpts, OpError> {
  if value.is_null_or_undefined() {
    return Ok(NodeOpts {
      count,
      mode,
      interpretation,
    });
  }
  if !value.is_object() {
    return Err(OpError::type_("AudioNode options are not an object"));
  }
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("AudioNode options are not an object"))?;
  let mut count = count;
  let mut mode = mode;
  let mut interpretation = interpretation;
  if let Some(raw) = util::member(scope, object, "channelCount")? {
    let next = as_u32(scope, raw)?;
    if next == 0 || next > 32 {
      return Err(OpError::dom(
        "NotSupportedError",
        "The channel count is not supported",
      ));
    }
    count = next;
  }
  if let Some(raw) = util::member(scope, object, "channelCountMode")? {
    mode = match util::rust_string(scope, raw)?.as_str() {
      "max" => "max",
      "clamped-max" => "clamped-max",
      "explicit" => "explicit",
      _ => return Err(OpError::type_("The channel count mode is invalid")),
    };
  }
  if let Some(raw) = util::member(scope, object, "channelInterpretation")? {
    interpretation = match util::rust_string(scope, raw)?.as_str() {
      "speakers" => "speakers",
      "discrete" => "discrete",
      _ => {
        return Err(OpError::type_("The channel interpretation is invalid"));
      }
    };
  }
  Ok(NodeOpts {
    count,
    mode,
    interpretation,
  })
}

pub(crate) fn option_number(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  name: &str,
) -> Result<Option<f64>, OpError> {
  if value.is_null_or_undefined() || !value.is_object() {
    return Ok(None);
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Ok(None);
  };
  let Some(raw) = util::member(scope, object, name)? else {
    return Ok(None);
  };
  Ok(Some(util::finite_number(scope, raw)?))
}

pub(crate) fn shell(
  context: u64,
  opts: &NodeOpts,
  inputs: u32,
  outputs: u32,
) -> NodeShell {
  NodeShell {
    context,
    inputs,
    outputs,
    channel_count: opts.count,
    max_channels: 32,
    index_over_max: false,
    mode: opts.mode,
    interpretation: opts.interpretation,
  }
}

pub(crate) fn make_param(
  scope: &mut v8::PinScope,
  context: u64,
  value: f64,
  default: f64,
  min: f64,
  max: f64,
  a_rate: bool,
) -> u64 {
  let id = engine::alloc();
  engine::insert_param(id, context, value, default, min, max, a_rate);
  let object =
    unsafe { yuzuko_core::op::wrap_instance(scope, AudioParam { id }) };
  engine::set_param_object(scope, id, object);
  id
}

pub(crate) fn param_js(scope: &mut v8::PinScope, id: u64) -> Js {
  engine::param_object(id)
    .map(|object| {
      let local: v8::Local<v8::Value> = v8::Local::new(scope, object).into();
      Js(v8::Global::new(scope, local))
    })
    .unwrap_or_else(|| Js::null(scope))
}

fn object_js(scope: &mut v8::PinScope, object: v8::Global<v8::Object>) -> Js {
  let local: v8::Local<v8::Value> = v8::Local::new(scope, object).into();
  Js(v8::Global::new(scope, local))
}

#[repr(C)]
pub struct AudioBuffer {
  id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for AudioBuffer {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioBuffer"
  }
}

#[op]
impl AudioBuffer {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<AudioBuffer, OpError> {
    let init = args.get(0);
    if !init.is_object() || init.is_null() {
      return Err(OpError::type_("AudioBuffer options are not an object"));
    }
    let object = v8::Local::<v8::Object>::try_from(init)
      .map_err(|_| OpError::type_("AudioBuffer options are not an object"))?;
    let Some(length) = util::member(scope, object, "length")? else {
      return Err(OpError::type_("length is required"));
    };
    let Some(rate) = util::member(scope, object, "sampleRate")? else {
      return Err(OpError::type_("sampleRate is required"));
    };
    let channels = util::member(scope, object, "numberOfChannels")?
      .map(|value| as_u32(scope, value))
      .transpose()?
      .unwrap_or(1);
    build_buffer(
      engine::check_channels(channels).map_err(op_fault)?,
      engine::check_length(as_u32(scope, length)?).map_err(op_fault)?,
      engine::check_rate(util::finite_number(scope, rate)?)
        .map_err(op_fault)?,
    )
  }

  #[getter]
  fn sample_rate(&self) -> f64 {
    engine::buffer_view(self.id)
      .map(|view| view.rate)
      .unwrap_or(0.0)
  }

  #[getter]
  fn length(&self) -> u32 {
    engine::buffer_view(self.id)
      .map(|view| view.length)
      .unwrap_or(0)
  }

  #[getter]
  fn duration(&self) -> f64 {
    let Some(view) = engine::buffer_view(self.id) else {
      return 0.0;
    };
    if view.rate == 0.0 {
      0.0
    } else {
      f64::from(view.length) / view.rate
    }
  }

  #[getter]
  fn number_of_channels(&self) -> u32 {
    engine::buffer_view(self.id)
      .map(|view| view.channels)
      .unwrap_or(0)
  }

  #[length(1)]
  fn get_channel_data(
    &self,
    scope: &mut v8::PinScope,
    channel: u32,
  ) -> Result<Js, OpError> {
    engine::channel_view(scope, self.id, channel).map_err(op_fault)
  }

  #[length(2)]
  fn copy_from_channel(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let destination = v8::Local::<v8::Float32Array>::try_from(args.get(0))
      .map_err(|_| OpError::type_("destination is not a Float32Array"))?;
    let channel = as_u32(scope, args.get(1))?;
    let start = if args.length() > 2 && !args.get(2).is_undefined() {
      as_u32(scope, args.get(2))?
    } else {
      0
    };
    engine::copy_from_channel(scope, self.id, channel, start, destination)
      .map_err(op_fault)
  }

  #[length(2)]
  fn copy_to_channel(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let source = v8::Local::<v8::Float32Array>::try_from(args.get(0))
      .map_err(|_| OpError::type_("source is not a Float32Array"))?;
    let channel = as_u32(scope, args.get(1))?;
    let start = if args.length() > 2 && !args.get(2).is_undefined() {
      as_u32(scope, args.get(2))?
    } else {
      0
    };
    engine::copy_to_channel(scope, self.id, channel, start, source)
      .map_err(op_fault)
  }
}

fn build_buffer(
  channels: u32,
  length: u32,
  rate: f64,
) -> Result<AudioBuffer, OpError> {
  let id = engine::alloc();
  let data = vec![vec![0.0; length as usize]; channels as usize];
  engine::insert_buffer(id, rate, data);
  Ok(AudioBuffer { id })
}

fn buffer_from_pcm(pcm: decode::Pcm) -> Result<u64, OpError> {
  if pcm.channels.is_empty() {
    return Err(OpError::dom(
      "EncodingError",
      "The audio data could not be decoded",
    ));
  }
  let id = engine::alloc();
  engine::insert_buffer(id, pcm.sample_rate, pcm.channels);
  Ok(id)
}

#[repr(C)]
pub struct AudioParam {
  id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for AudioParam {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioParam"
  }
}

fn to_f64(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<f64, OpError> {
  yuzuko_core::op::FromV8::from_v8(scope, value)
}

pub(crate) fn curve_values(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<Vec<f32>, OpError> {
  if let Ok(view) = v8::Local::<v8::Float32Array>::try_from(value) {
    let samples = util::read_f32_view(scope, view);
    if samples.iter().any(|sample| !sample.is_finite()) {
      return Err(OpError::type_("The value is not finite"));
    }
    return Ok(samples);
  }
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_("The curve is not a sequence"))?;
  let mut samples = Vec::with_capacity(array.length() as usize);
  for index in 0..array.length() {
    let item = array
      .get_index(scope, index)
      .ok_or_else(|| OpError::type_("The curve is not a sequence"))?;
    let number = to_f64(scope, item)?;
    if !number.is_finite() {
      return Err(OpError::type_("The value is not finite"));
    }
    samples.push(number as f32);
  }
  Ok(samples)
}

fn idl_float(value: f64) -> f64 {
  f64::from(value as f32)
}

#[op]
impl AudioParam {
  #[getter]
  fn value(&self) -> f64 {
    engine::param_view(self.id)
      .map(|param| idl_float(param.value))
      .unwrap_or(0.0)
  }

  #[setter]
  fn value(&self, value: f64) -> Result<(), OpError> {
    engine::set_param_value(self.id, value).map_err(op_fault)
  }

  #[getter]
  fn default_value(&self) -> f64 {
    engine::param_view(self.id)
      .map(|param| idl_float(param.default))
      .unwrap_or(0.0)
  }

  #[getter]
  fn min_value(&self) -> f64 {
    engine::param_view(self.id)
      .map(|param| idl_float(param.min))
      .unwrap_or(0.0)
  }

  #[getter]
  fn max_value(&self) -> f64 {
    engine::param_view(self.id)
      .map(|param| idl_float(param.max))
      .unwrap_or(0.0)
  }

  #[getter]
  fn automation_rate(&self) -> String {
    if engine::param_view(self.id).is_some_and(|param| param.a_rate) {
      "a-rate".to_string()
    } else {
      "k-rate".to_string()
    }
  }

  #[setter]
  fn automation_rate(&self, value: String) -> Result<(), OpError> {
    let a_rate = match value.as_str() {
      "a-rate" => true,
      "k-rate" => false,
      _ => return Err(OpError::type_("The automation rate is invalid")),
    };
    engine::set_param_rate(self.id, a_rate).map_err(op_fault)
  }

  #[length(2)]
  fn set_value_at_time(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let value = to_f64(scope, args.get(0))?;
    let time = to_f64(scope, args.get(1))?;
    engine::set_value_at_time(self.id, value, time).map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }

  #[length(2)]
  fn linear_ramp_to_value_at_time(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let value = to_f64(scope, args.get(0))?;
    let time = to_f64(scope, args.get(1))?;
    engine::linear_ramp_to_value_at_time(self.id, value, time)
      .map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }

  #[length(2)]
  fn exponential_ramp_to_value_at_time(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let value = to_f64(scope, args.get(0))?;
    let time = to_f64(scope, args.get(1))?;
    engine::exponential_ramp_to_value_at_time(self.id, value, time)
      .map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }

  #[length(3)]
  fn set_target_at_time(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let target = to_f64(scope, args.get(0))?;
    let time = to_f64(scope, args.get(1))?;
    let constant = to_f64(scope, args.get(2))?;
    engine::set_target_at_time(self.id, target, time, constant)
      .map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }

  #[length(3)]
  fn set_value_curve_at_time(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let values = curve_values(scope, args.get(0))?;
    let time = to_f64(scope, args.get(1))?;
    let duration = to_f64(scope, args.get(2))?;
    engine::set_value_curve_at_time(self.id, values, time, duration)
      .map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }

  #[length(1)]
  fn cancel_scheduled_values(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let time = to_f64(scope, args.get(0))?;
    engine::cancel_scheduled_values(self.id, time).map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }

  #[length(1)]
  fn cancel_and_hold_at_time(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let time = to_f64(scope, args.get(0))?;
    engine::cancel_and_hold_at_time(self.id, time).map_err(op_fault)?;
    Ok(param_js(scope, self.id))
  }
}

#[repr(C)]
pub struct AudioNode {
  pub base: EventTarget,
  pub id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for AudioNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_event(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioNode"
  }
}

#[op(inherit = EventTarget)]
impl AudioNode {
  #[getter]
  fn context(&self, scope: &mut v8::PinScope) -> Js {
    engine::node_info(self.id)
      .and_then(|info| engine::context_object(info.context))
      .map(|object| object_js(scope, object))
      .unwrap_or_else(|| Js::null(scope))
  }

  #[getter]
  fn number_of_inputs(&self) -> u32 {
    engine::node_info(self.id)
      .map(|info| info.inputs)
      .unwrap_or(0)
  }

  #[getter]
  fn number_of_outputs(&self) -> u32 {
    if engine::is_destination(self.id) {
      return 1;
    }
    engine::node_info(self.id)
      .map(|info| info.outputs)
      .unwrap_or(0)
  }

  #[getter]
  fn channel_count(&self) -> u32 {
    engine::node_info(self.id)
      .map(|info| info.channel_count)
      .unwrap_or(0)
  }

  #[setter]
  fn channel_count(&self, value: u32) -> Result<(), OpError> {
    engine::set_channel_count(self.id, value).map_err(op_fault)
  }

  #[getter]
  fn channel_count_mode(&self) -> String {
    engine::node_info(self.id)
      .map(|info| info.mode.to_string())
      .unwrap_or_else(|| "max".to_string())
  }

  #[setter]
  fn channel_count_mode(&self, value: String) -> Result<(), OpError> {
    engine::set_channel_mode(self.id, &value).map_err(op_fault)
  }

  #[getter]
  fn channel_interpretation(&self) -> String {
    engine::node_info(self.id)
      .map(|info| info.interpretation.to_string())
      .unwrap_or_else(|| "speakers".to_string())
  }

  #[setter]
  fn channel_interpretation(&self, value: String) -> Result<(), OpError> {
    engine::set_interpretation(self.id, &value).map_err(op_fault)
  }

  #[length(1)]
  fn connect(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let destination = args.get(0);
    if let Some(param) = audio_param_id(scope, destination) {
      let output = if args.length() > 1 && !args.get(1).is_undefined() {
        as_u32(scope, args.get(1))?
      } else {
        0
      };
      engine::connect_param(self.id, param, output).map_err(op_fault)?;
      let undefined: v8::Local<v8::Value> = v8::undefined(scope).into();
      return Ok(Js(v8::Global::new(scope, undefined)));
    }
    let dest = node_id(scope, destination)?;
    let output = if args.length() > 1 && !args.get(1).is_undefined() {
      as_u32(scope, args.get(1))?
    } else {
      0
    };
    let input = if args.length() > 2 && !args.get(2).is_undefined() {
      as_u32(scope, args.get(2))?
    } else {
      0
    };
    engine::connect_node(self.id, dest, output, input).map_err(op_fault)?;
    Ok(Js(v8::Global::new(scope, destination)))
  }

  fn disconnect(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    if args.length() == 0 || args.get(0).is_undefined() {
      return engine::disconnect_all(self.id).map_err(op_fault);
    }
    let value = args.get(0);
    if value.is_number() {
      return engine::disconnect_output(self.id, as_u32(scope, value)?)
        .map_err(op_fault);
    }
    let output = if args.length() > 1 && !args.get(1).is_undefined() {
      Some(as_u32(scope, args.get(1))?)
    } else {
      None
    };
    let input = if args.length() > 2 && !args.get(2).is_undefined() {
      Some(as_u32(scope, args.get(2))?)
    } else {
      None
    };
    if let Some(param) = audio_param_id(scope, value) {
      return engine::disconnect_param(self.id, param, output)
        .map_err(op_fault);
    }
    let dest = node_id(scope, value)?;
    engine::disconnect_dest(self.id, dest, output, input).map_err(op_fault)
  }
}

fn audio_param_id(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<u64> {
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  let host = unsafe { yuzuko_core::op::host_ref::<AudioParam>(scope, object) }?;
  Some(host.get().id)
}

#[repr(C)]
pub struct AudioDestinationNode {
  pub base: AudioNode,
}

unsafe impl v8::cppgc::GarbageCollected for AudioDestinationNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioDestinationNode"
  }
}

#[op(inherit = AudioNode)]
impl AudioDestinationNode {
  #[getter]
  fn max_channel_count(&self) -> u32 {
    engine::node_info(self.base.id)
      .map(|info| info.max_channels)
      .unwrap_or(2)
  }
}

fn make_destination(
  scope: &mut v8::PinScope,
  context: u64,
  channels: u32,
  realtime: bool,
) -> (u64, v8::Global<v8::Object>) {
  let id = engine::alloc();
  let max = if realtime { channels.max(2) } else { channels };
  engine::insert_node(
    id,
    NodeShell {
      context,
      inputs: 1,
      outputs: 0,
      channel_count: channels,
      max_channels: max,
      index_over_max: true,
      mode: "explicit",
      interpretation: "speakers",
    },
    Kind::Destination,
  );
  let object = unsafe {
    yuzuko_core::op::wrap_instance(
      scope,
      AudioDestinationNode {
        base: AudioNode {
          base: EventTarget::new(),
          id,
        },
      },
    )
  };
  engine::set_node_object(scope, id, object);
  (id, v8::Global::new(scope, object))
}

#[repr(C)]
pub struct AudioScheduledSourceNode {
  pub base: AudioNode,
}

unsafe impl v8::cppgc::GarbageCollected for AudioScheduledSourceNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioScheduledSourceNode"
  }
}

#[op(inherit = AudioNode)]
impl AudioScheduledSourceNode {
  fn start(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    start_source(scope, self.base.id, args)
  }

  fn stop(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<(), OpError> {
    let when = optional_time(scope, self.base.id, args)?;
    engine::source_stop(self.base.id, when).map_err(op_fault)
  }
}

fn optional_time(
  scope: &mut v8::PinScope,
  node: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<f64, OpError> {
  if args.length() == 0 || args.get(0).is_undefined() {
    let context_id = engine::node_info(node)
      .map(|info| info.context)
      .unwrap_or(0);
    return Ok(engine::context_time(context_id).unwrap_or(0.0));
  }
  util::finite_number(scope, args.get(0))
}

fn start_source(
  scope: &mut v8::PinScope,
  id: u64,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let when = optional_time(scope, id, args)?;
  let offset = if args.length() > 1 && !args.get(1).is_undefined() {
    util::finite_number(scope, args.get(1))?
  } else {
    0.0
  };
  let duration = if args.length() > 2 && !args.get(2).is_undefined() {
    Some(util::finite_number(scope, args.get(2))?)
  } else {
    None
  };
  engine::source_start(scope, id, when, offset, duration).map_err(op_fault)
}

pub(crate) fn remember(
  scope: &mut v8::PinScope,
  id: u64,
  object: v8::Local<v8::Object>,
) {
  engine::set_node_object(scope, id, object);
}

#[repr(C)]
pub struct GainNode {
  pub base: AudioNode,
  gain: u64,
}

unsafe impl v8::cppgc::GarbageCollected for GainNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GainNode"
  }
}

fn build_gain(
  scope: &mut v8::PinScope,
  context: u64,
  options: v8::Local<v8::Value>,
) -> Result<GainNode, OpError> {
  let opts = node_options(scope, options, 2, "max", "speakers")?;
  let gain = option_number(scope, options, "gain")?.unwrap_or(1.0);
  let (min, max) = engine::float_limits();
  let param = make_param(scope, context, gain, 1.0, min, max, true);
  let id = engine::alloc();
  engine::insert_node(id, shell(context, &opts, 1, 1), Kind::Gain { param });
  Ok(GainNode {
    base: AudioNode {
      base: EventTarget::new(),
      id,
    },
    gain: param,
  })
}

#[op(inherit = AudioNode)]
impl GainNode {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<GainNode, OpError> {
    let context = require_context(scope, args.get(0))?;
    let options = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    build_gain(scope, context, options)
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    remember(scope, self.base.id, object);
  }

  #[getter]
  fn gain(&self, scope: &mut v8::PinScope) -> Js {
    param_js(scope, self.gain)
  }
}

#[repr(C)]
pub struct ConstantSourceNode {
  pub base: AudioScheduledSourceNode,
  offset: u64,
}

unsafe impl v8::cppgc::GarbageCollected for ConstantSourceNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"ConstantSourceNode"
  }
}

fn build_constant(
  scope: &mut v8::PinScope,
  context: u64,
  options: v8::Local<v8::Value>,
) -> Result<ConstantSourceNode, OpError> {
  let opts = node_options(scope, options, 2, "max", "speakers")?;
  let offset = option_number(scope, options, "offset")?.unwrap_or(1.0);
  let (min, max) = engine::float_limits();
  let param = make_param(scope, context, offset, 1.0, min, max, true);
  let id = engine::alloc();
  engine::insert_node(
    id,
    shell(context, &opts, 0, 1),
    Kind::Constant {
      offset: param,
      play: Play::idle(),
    },
  );
  Ok(ConstantSourceNode {
    base: AudioScheduledSourceNode {
      base: AudioNode {
        base: EventTarget::new(),
        id,
      },
    },
    offset: param,
  })
}

#[op(inherit = AudioScheduledSourceNode)]
impl ConstantSourceNode {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<ConstantSourceNode, OpError> {
    let context = require_context(scope, args.get(0))?;
    let options = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    build_constant(scope, context, options)
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    remember(scope, self.base.base.id, object);
  }

  #[getter]
  fn offset(&self, scope: &mut v8::PinScope) -> Js {
    param_js(scope, self.offset)
  }
}

#[repr(C)]
pub struct OscillatorNode {
  pub base: AudioScheduledSourceNode,
  frequency: u64,
  detune: u64,
}

unsafe impl v8::cppgc::GarbageCollected for OscillatorNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"OscillatorNode"
  }
}

fn build_oscillator(
  scope: &mut v8::PinScope,
  context: u64,
  options: v8::Local<v8::Value>,
) -> Result<OscillatorNode, OpError> {
  let opts = node_options(scope, options, 2, "max", "speakers")?;
  let rate = engine::context_rate(context).unwrap_or(48000.0);
  let nyquist = rate / 2.0;
  let frequency = option_number(scope, options, "frequency")?.unwrap_or(440.0);
  let detune = option_number(scope, options, "detune")?.unwrap_or(0.0);
  let (min, max) = engine::float_limits();
  let frequency_id =
    make_param(scope, context, frequency, 440.0, -nyquist, nyquist, true);
  let detune_id = make_param(scope, context, detune, 0.0, min, max, true);
  let wave = oscillator_wave(scope, context, options)?;
  let id = engine::alloc();
  engine::insert_node(
    id,
    shell(context, &opts, 0, 1),
    Kind::Oscillator {
      frequency: frequency_id,
      detune: detune_id,
      wave,
      play: Play::idle(),
    },
  );
  Ok(OscillatorNode {
    base: AudioScheduledSourceNode {
      base: AudioNode {
        base: EventTarget::new(),
        id,
      },
    },
    frequency: frequency_id,
    detune: detune_id,
  })
}

fn oscillator_wave(
  scope: &mut v8::PinScope,
  context: u64,
  options: v8::Local<v8::Value>,
) -> Result<Wave, OpError> {
  let object = if options.is_object() && !options.is_null() {
    v8::Local::<v8::Object>::try_from(options).ok()
  } else {
    None
  };
  if let Some(object) = object
    && let Some(raw) = util::member(scope, object, "periodicWave")?
  {
    if raw.is_null() {
      return Err(OpError::type_("periodicWave is null"));
    }
    let wave = wave_id(scope, raw)?;
    let Some((wave_context, wave)) = engine::copy_wave(wave) else {
      return Err(OpError::type_("The periodic wave is invalid"));
    };
    if wave_context != context {
      return Err(OpError::dom(
        "InvalidAccessError",
        "The periodic wave belongs to a different context",
      ));
    }
    return Ok(wave);
  }
  let name = match object {
    Some(object) => match util::member(scope, object, "type")? {
      Some(value) => util::rust_string(scope, value)?,
      None => "sine".to_string(),
    },
    None => "sine".to_string(),
  };
  match name.as_str() {
    "sine" => Ok(Wave::Sine),
    "square" => Ok(Wave::Square),
    "sawtooth" => Ok(Wave::Sawtooth),
    "triangle" => Ok(Wave::Triangle),
    "custom" => Err(OpError::dom(
      "InvalidStateError",
      "A custom oscillator requires a PeriodicWave",
    )),
    _ => Err(OpError::type_("The oscillator type is invalid")),
  }
}

#[op(inherit = AudioScheduledSourceNode)]
impl OscillatorNode {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<OscillatorNode, OpError> {
    let context = require_context(scope, args.get(0))?;
    let options = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    build_oscillator(scope, context, options)
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    remember(scope, self.base.base.id, object);
  }

  #[getter]
  #[rename("type")]
  fn type_(&self) -> String {
    engine::oscillator_type(self.base.base.id)
      .unwrap_or_else(|| "sine".to_string())
  }

  #[setter]
  #[rename("type")]
  fn type_(&self, value: String) -> Result<(), OpError> {
    engine::set_oscillator_type(self.base.base.id, &value).map_err(op_fault)
  }

  #[getter]
  fn frequency(&self, scope: &mut v8::PinScope) -> Js {
    param_js(scope, self.frequency)
  }

  #[getter]
  fn detune(&self, scope: &mut v8::PinScope) -> Js {
    param_js(scope, self.detune)
  }

  #[length(1)]
  fn set_periodic_wave(
    &self,
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let wave = wave_id(scope, value)?;
    engine::set_periodic_wave(self.base.base.id, wave).map_err(op_fault)
  }
}

#[repr(C)]
pub struct AudioBufferSourceNode {
  pub base: AudioScheduledSourceNode,
  playback_rate: u64,
  detune: u64,
}

unsafe impl v8::cppgc::GarbageCollected for AudioBufferSourceNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioBufferSourceNode"
  }
}

fn build_buffer_source(
  scope: &mut v8::PinScope,
  context: u64,
  options: v8::Local<v8::Value>,
) -> Result<AudioBufferSourceNode, OpError> {
  let opts = node_options(scope, options, 2, "max", "speakers")?;
  let playback = option_number(scope, options, "playbackRate")?.unwrap_or(1.0);
  let detune = option_number(scope, options, "detune")?.unwrap_or(0.0);
  let (min, max) = engine::float_limits();
  let rate_id = make_param(scope, context, playback, 1.0, min, max, false);
  let detune_id = make_param(scope, context, detune, 0.0, min, max, false);
  engine::set_k_rate_only(rate_id);
  engine::set_k_rate_only(detune_id);
  let stored = source_buffer_option(scope, options)?;
  let buffer = stored.as_ref().map(|(buffer, _)| *buffer);
  let looped = option_bool(scope, options, "loop")?;
  let loop_start = option_number(scope, options, "loopStart")?.unwrap_or(0.0);
  let loop_end = option_number(scope, options, "loopEnd")?.unwrap_or(0.0);
  let id = engine::alloc();
  engine::insert_node(
    id,
    shell(context, &opts, 0, 1),
    Kind::Buffer {
      buffer,
      buffer_assigned: buffer.is_some(),
      acquired: None,
      rate: rate_id,
      detune: detune_id,
      play: Play::idle(),
      looped,
      loop_start,
      loop_end,
    },
  );
  if let Some((_, object)) = stored {
    engine::remember_source_buffer(id, Some(object));
  }
  Ok(AudioBufferSourceNode {
    base: AudioScheduledSourceNode {
      base: AudioNode {
        base: EventTarget::new(),
        id,
      },
    },
    playback_rate: rate_id,
    detune: detune_id,
  })
}

pub(crate) fn option_bool(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  name: &str,
) -> Result<bool, OpError> {
  if !value.is_object() || value.is_null() {
    return Ok(false);
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Ok(false);
  };
  Ok(
    util::member(scope, object, name)?
      .is_some_and(|value| value.boolean_value(scope)),
  )
}

fn source_buffer_option(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
) -> Result<Option<(u64, v8::Global<v8::Object>)>, OpError> {
  if !options.is_object() || options.is_null() {
    return Ok(None);
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(options) else {
    return Ok(None);
  };
  let Some(raw) = util::member(scope, object, "buffer")? else {
    return Ok(None);
  };
  if raw.is_null() {
    return Ok(None);
  }
  let id = buffer_id(scope, raw)?;
  let buffer = v8::Local::<v8::Object>::try_from(raw)
    .map_err(|_| OpError::type_("The buffer is not an AudioBuffer"))?;
  Ok(Some((id, v8::Global::new(scope, buffer))))
}

pub(crate) fn buffer_id(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u64, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The buffer is not an AudioBuffer"))?;
  let Some(host) =
    (unsafe { yuzuko_core::op::host_ref::<AudioBuffer>(scope, object) })
  else {
    return Err(OpError::type_("The buffer is not an AudioBuffer"));
  };
  Ok(host.get().id)
}

#[op(inherit = AudioScheduledSourceNode)]
impl AudioBufferSourceNode {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<AudioBufferSourceNode, OpError> {
    let context = require_context(scope, args.get(0))?;
    let options = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    build_buffer_source(scope, context, options)
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    remember(scope, self.base.base.id, object);
  }

  #[getter]
  fn buffer(&self, scope: &mut v8::PinScope) -> Js {
    engine::source_buffer_object(self.base.base.id)
      .map(|object| object_js(scope, object))
      .unwrap_or_else(|| Js::null(scope))
  }

  #[setter]
  fn buffer(
    &self,
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
  ) -> Result<(), OpError> {
    let id = self.base.base.id;
    if value.is_null() {
      engine::set_source_buffer(scope, id, None).map_err(op_fault)?;
      engine::remember_source_buffer(id, None);
      return Ok(());
    }
    let buffer = buffer_id(scope, value)?;
    engine::set_source_buffer(scope, id, Some(buffer)).map_err(op_fault)?;
    let object = v8::Local::<v8::Object>::try_from(value)
      .map_err(|_| OpError::type_("The buffer is not an AudioBuffer"))?;
    engine::remember_source_buffer(id, Some(v8::Global::new(scope, object)));
    Ok(())
  }

  #[getter]
  fn playback_rate(&self, scope: &mut v8::PinScope) -> Js {
    param_js(scope, self.playback_rate)
  }

  #[getter]
  fn detune(&self, scope: &mut v8::PinScope) -> Js {
    param_js(scope, self.detune)
  }

  #[getter]
  #[rename("loop")]
  fn loop_(&self) -> bool {
    engine::loop_state(self.base.base.id)
      .map(|(looped, _, _)| looped)
      .unwrap_or(false)
  }

  #[setter]
  #[rename("loop")]
  fn loop_(&self, value: bool) {
    engine::set_loop(self.base.base.id, value, None, None);
  }

  #[getter]
  fn loop_start(&self) -> f64 {
    engine::loop_state(self.base.base.id)
      .map(|(_, start, _)| start)
      .unwrap_or(0.0)
  }

  #[setter]
  fn loop_start(&self, value: f64) {
    let looped = engine::loop_state(self.base.base.id)
      .map(|(looped, _, _)| looped)
      .unwrap_or(false);
    engine::set_loop(self.base.base.id, looped, Some(value), None);
  }

  #[getter]
  fn loop_end(&self) -> f64 {
    engine::loop_state(self.base.base.id)
      .map(|(_, _, end)| end)
      .unwrap_or(0.0)
  }

  #[setter]
  fn loop_end(&self, value: f64) {
    let looped = engine::loop_state(self.base.base.id)
      .map(|(looped, _, _)| looped)
      .unwrap_or(false);
    engine::set_loop(self.base.base.id, looped, None, Some(value));
  }
}

#[repr(C)]
pub struct PeriodicWave {
  id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for PeriodicWave {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"PeriodicWave"
  }
}

fn wave_id(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<u64, OpError> {
  let object = v8::Local::<v8::Object>::try_from(value)
    .map_err(|_| OpError::type_("The periodic wave is invalid"))?;
  let Some(host) =
    (unsafe { yuzuko_core::op::host_ref::<PeriodicWave>(scope, object) })
  else {
    return Err(OpError::type_("The periodic wave is invalid"));
  };
  Ok(host.get().id)
}

/// An omitted coefficient list is a zero sequence of the other list's length.
/// Both lists, when present, must already have the same length.
fn pair_coefficients(
  real: Option<Vec<f32>>,
  imag: Option<Vec<f32>>,
) -> (Vec<f32>, Vec<f32>) {
  match (real, imag) {
    (Some(real), None) => {
      let imag = vec![0.0; real.len()];
      (real, imag)
    }
    (None, Some(imag)) => {
      let real = vec![0.0; imag.len()];
      (real, imag)
    }
    (Some(real), Some(imag)) => (real, imag),
    (None, None) => (Vec::new(), Vec::new()),
  }
}

fn coefficient_list(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<Vec<f32>>, OpError> {
  let Some(value) = util::member(scope, object, name)? else {
    return Ok(None);
  };
  Ok(Some(util::read_f32_sequence(scope, value)?))
}

fn build_wave(
  _scope: &mut v8::PinScope,
  context: u64,
  real: Vec<f32>,
  imag: Vec<f32>,
  disable_normalization: bool,
) -> Result<PeriodicWave, OpError> {
  if real.len() != imag.len() {
    return Err(OpError::dom(
      "IndexSizeError",
      "PeriodicWave real and imag have different lengths",
    ));
  }
  let count = real.len();
  if count < 2 {
    return Err(OpError::dom(
      "IndexSizeError",
      "PeriodicWave requires at least two coefficients",
    ));
  }
  let mut real = real;
  let mut imag = imag;
  if !disable_normalization {
    let mut sum = 0.0f32;
    for index in 1..count {
      sum += real[index].abs() + imag[index].abs();
    }
    if sum > 0.0 {
      let scale = 1.0 / sum;
      for index in 0..count {
        real[index] *= scale;
        imag[index] *= scale;
      }
    }
  }
  let id = engine::alloc();
  engine::register_wave(id, context, real, imag);
  Ok(PeriodicWave { id })
}

#[op]
impl PeriodicWave {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<PeriodicWave, OpError> {
    let context = require_context(scope, args.get(0))?;
    let options = if args.length() > 1 {
      args.get(1)
    } else {
      v8::undefined(scope).into()
    };
    if !options.is_object() || options.is_null() {
      return Err(OpError::type_("PeriodicWave options are not an object"));
    }
    let object = v8::Local::<v8::Object>::try_from(options)
      .map_err(|_| OpError::type_("PeriodicWave options are not an object"))?;
    let real = coefficient_list(scope, object, "real")?;
    let imag = coefficient_list(scope, object, "imag")?;
    let (real, imag) = pair_coefficients(real, imag);
    let disable = util::member(scope, object, "disableNormalization")?
      .is_some_and(|value| value.boolean_value(scope));
    build_wave(scope, context, real, imag, disable)
  }
}

#[repr(C)]
pub struct BaseAudioContext {
  pub base: EventTarget,
  pub id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for BaseAudioContext {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_event(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"BaseAudioContext"
  }
}

#[op(inherit = EventTarget)]
impl BaseAudioContext {
  #[getter]
  fn destination(&self, scope: &mut v8::PinScope) -> Js {
    engine::destination_object(self.id)
      .map(|object| object_js(scope, object))
      .unwrap_or_else(|| Js::null(scope))
  }

  #[getter]
  fn sample_rate(&self) -> f64 {
    engine::context_rate(self.id).unwrap_or(0.0)
  }

  #[getter]
  fn current_time(&self) -> f64 {
    engine::context_time(self.id).unwrap_or(0.0)
  }

  #[getter]
  fn render_quantum_size(&self) -> u32 {
    engine::context_quantum(self.id).unwrap_or(128)
  }

  #[getter]
  fn state(&self) -> String {
    engine::context_state(self.id)
      .unwrap_or("closed")
      .to_string()
  }

  #[getter]
  fn listener(&self, scope: &mut v8::PinScope) -> Js {
    engine::listener_object(self.id)
      .map(|object| object_js(scope, object))
      .unwrap_or_else(|| Js::null(scope))
  }

  #[getter]
  fn audio_worklet(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    if let Some(object) = worklet_object(self.id) {
      return Ok(object_js(scope, object));
    }
    engine::ensure_worklet(scope, self.id).map_err(op_fault)?;
    let object = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        AudioWorklet {
          base: EventTarget::new(),
          id: self.id,
        },
      )
    };
    let global = v8::Global::new(scope, object);
    store_worklet(self.id, global.clone());
    Ok(object_js(scope, global))
  }

  #[promise]
  #[length(1)]
  fn decode_audio_data(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Js, OpError> {
    let value = args.get(0);
    let buffer = v8::Local::<v8::ArrayBuffer>::try_from(value)
      .map_err(|_| OpError::type_("decodeAudioData requires an ArrayBuffer"))?;
    let success = callback_at(scope, args, 1);
    let failure = callback_at(scope, args, 2);
    if buffer.was_detached() {
      let Some(resolver) = v8::PromiseResolver::new(scope) else {
        return Err(OpError::type_("Promise failed"));
      };
      let promise: v8::Local<v8::Value> = resolver.get_promise(scope).into();
      settle_decode(scope, resolver, Ok(DecodeSettle::Clone), success, failure);
      return Ok(Js(v8::Global::new(scope, promise)));
    }
    let length = buffer.byte_length();
    let mut bytes = vec![0u8; length];
    if let Some(data) = buffer.data()
      && length > 0
    {
      unsafe {
        std::ptr::copy_nonoverlapping(
          data.as_ptr().cast::<u8>(),
          bytes.as_mut_ptr(),
          length,
        );
      }
    }
    let _ = buffer.detach(None);
    yuzuko_core::offload(
      scope,
      move || decode::decode(&bytes),
      move |scope, resolver, result| {
        let decoded = match result {
          Ok(Ok(pcm)) => buffer_from_pcm(pcm).map(DecodeSettle::Buffer),
          Ok(Err(DecodeFailure::Encoding)) => Ok(DecodeSettle::Encoding),
          Ok(Err(DecodeFailure::Panic)) | Err(()) => Ok(DecodeSettle::Invalid),
        };
        settle_decode(scope, resolver, decoded, success, failure);
      },
    )
  }

  #[length(3)]
  fn create_buffer(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<AudioBuffer>, OpError> {
    let channels =
      engine::check_channels(as_u32(scope, args.get(0))?).map_err(op_fault)?;
    let length =
      engine::check_length(as_u32(scope, args.get(1))?).map_err(op_fault)?;
    let rate = engine::check_rate(util::finite_number(scope, args.get(2))?)
      .map_err(op_fault)?;
    Ok(New(build_buffer(channels, length, rate)?))
  }

  fn create_buffer_source(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<AudioBufferSourceNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(build_buffer_source(scope, self.id, options)?))
  }

  fn create_constant_source(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<ConstantSourceNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(build_constant(scope, self.id, options)?))
  }

  fn create_gain(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<GainNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(build_gain(scope, self.id, options)?))
  }

  fn create_oscillator(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<OscillatorNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(build_oscillator(scope, self.id, options)?))
  }

  fn create_media_stream_destination(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::MediaStreamAudioDestinationNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_media_stream_destination(
      scope, self.id, options,
    )?))
  }

  #[length(1)]
  fn create_media_stream_source(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::MediaStreamAudioSourceNode>, OpError> {
    let stream = crate::stream::require_stream(scope, args.get(0))?;
    let options = v8::undefined(scope).into();
    Ok(New(crate::nodes::build_media_stream_source(
      scope, self.id, stream, options,
    )?))
  }

  #[length(2)]
  fn create_periodic_wave(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<PeriodicWave>, OpError> {
    let real = util::read_f32_sequence(scope, args.get(0))?;
    let imag = util::read_f32_sequence(scope, args.get(1))?;
    let disable = if args.length() > 2 && args.get(2).is_object() {
      let object = v8::Local::<v8::Object>::try_from(args.get(2)).ok();
      match object {
        Some(object) => util::member(scope, object, "disableNormalization")?
          .is_some_and(|value| value.boolean_value(scope)),
        None => false,
      }
    } else {
      false
    };
    Ok(New(build_wave(scope, self.id, real, imag, disable)?))
  }

  fn create_analyser(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::AnalyserNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_analyser(scope, self.id, options)?))
  }

  fn create_biquad_filter(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::BiquadFilterNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_biquad(scope, self.id, options)?))
  }

  fn create_channel_merger(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::ChannelMergerNode>, OpError> {
    let count = optional_u32(scope, args)?;
    let options = v8::undefined(scope);
    Ok(New(crate::nodes::build_merger(
      scope,
      self.id,
      options.into(),
      count,
    )?))
  }

  fn create_channel_splitter(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::ChannelSplitterNode>, OpError> {
    let count = optional_u32(scope, args)?;
    let options = v8::undefined(scope);
    Ok(New(crate::nodes::build_splitter(
      scope,
      self.id,
      options.into(),
      count,
    )?))
  }

  fn create_convolver(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::ConvolverNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_convolver(scope, self.id, options)?))
  }

  fn create_delay(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::DelayNode>, OpError> {
    let max = if args.length() > 0 && !args.get(0).is_undefined() {
      Some(util::finite_number(scope, args.get(0))?)
    } else {
      None
    };
    let options = v8::undefined(scope);
    Ok(New(crate::nodes::build_delay(
      scope,
      self.id,
      options.into(),
      max,
    )?))
  }

  fn create_dynamics_compressor(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::DynamicsCompressorNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_dynamics_compressor(
      scope, self.id, options,
    )?))
  }

  #[length(2)]
  #[rename("createIIRFilter")]
  fn create_iir_filter(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::IIRFilterNode>, OpError> {
    let feedforward = args.get(0);
    let feedback = args.get(1);
    Ok(New(crate::nodes::build_iir(
      scope,
      self.id,
      feedforward,
      feedback,
    )?))
  }

  fn create_panner(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::PannerNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_panner(scope, self.id, options)?))
  }

  fn create_stereo_panner(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::StereoPannerNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_stereo_panner(
      scope, self.id, options,
    )?))
  }

  fn create_wave_shaper(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<New<crate::nodes::WaveShaperNode>, OpError> {
    let options = if args.length() > 0 {
      args.get(0)
    } else {
      v8::undefined(scope).into()
    };
    Ok(New(crate::nodes::build_wave_shaper(
      scope, self.id, options,
    )?))
  }
}

fn optional_u32(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<Option<u32>, OpError> {
  if args.length() == 0 || args.get(0).is_undefined() {
    return Ok(None);
  }
  Ok(Some(as_u32(scope, args.get(0))?))
}

enum DecodeSettle {
  Buffer(u64),
  Encoding,
  Invalid,
  Clone,
}

fn callback_at(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> Option<v8::Global<v8::Function>> {
  if args.length() <= index {
    return None;
  }
  v8::Local::<v8::Function>::try_from(args.get(index))
    .ok()
    .map(|function| v8::Global::new(scope, function))
}

fn call_callback(
  scope: &mut v8::PinScope,
  callback: &Option<v8::Global<v8::Function>>,
  value: v8::Local<v8::Value>,
) {
  let Some(callback) = callback else {
    return;
  };
  v8::tc_scope!(let scope, scope);
  let callback = v8::Local::new(scope, callback);
  let receiver: v8::Local<v8::Value> = v8::undefined(scope).into();
  let _ = callback.call(scope, receiver, &[value]);
}

fn settle_decode(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  decoded: Result<DecodeSettle, OpError>,
  success: Option<v8::Global<v8::Function>>,
  failure: Option<v8::Global<v8::Function>>,
) {
  match decoded {
    Ok(DecodeSettle::Buffer(id)) => {
      let object =
        unsafe { yuzuko_core::op::wrap_instance(scope, AudioBuffer { id }) };
      let value: v8::Local<v8::Value> = object.into();
      call_callback(scope, &success, value);
      resolver.resolve(scope, value);
    }
    other => {
      let (name, message) = match other {
        Ok(DecodeSettle::Clone) => {
          ("DataCloneError", "The ArrayBuffer is detached")
        }
        Ok(DecodeSettle::Invalid) => {
          ("InvalidStateError", "The audio decoder failed")
        }
        _ => ("EncodingError", "The audio data could not be decoded"),
      };
      let error = util::dom_exception(scope, name, message);
      call_callback(scope, &failure, error);
      resolver.reject(scope, error);
    }
  }
}

#[repr(C)]
pub struct AudioContext {
  pub base: BaseAudioContext,
}

unsafe impl v8::cppgc::GarbageCollected for AudioContext {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioContext"
  }
}

#[op(inherit = BaseAudioContext)]
impl AudioContext {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<AudioContext, OpError> {
    let mut rate = 48000.0;
    let mut hint = RenderHint::Default;
    let mut sink = AudioSink::Device(String::new());
    if args.length() > 0 && !args.get(0).is_null_or_undefined() {
      let init = args.get(0);
      if !init.is_object() {
        return Err(OpError::type_("AudioContext options are not an object"));
      }
      let object = v8::Local::<v8::Object>::try_from(init).map_err(|_| {
        OpError::type_("AudioContext options are not an object")
      })?;
      if let Some(value) = util::member(scope, object, "sampleRate")? {
        rate = engine::check_rate(util::finite_number(scope, value)?)
          .map_err(op_fault)?;
      }
      if let Some(value) = util::member(scope, object, "renderSizeHint")? {
        hint = parse_hint(scope, value)?;
      }
      if let Some(value) = util::member(scope, object, "latencyHint")? {
        check_latency(scope, value)?;
      }
      if let Some(value) = util::member(scope, object, "sinkId")? {
        sink = require_sink(scope, value)?;
      }
    }
    let quantum = engine::quantum_for(rate, hint, true).map_err(op_fault)?;
    let id = engine::alloc();
    let (destination, destination_object) =
      make_destination(scope, id, 2, true);
    let owner = yuzuko_core::caller_module_url(scope);
    engine::register_context(
      id,
      rate,
      quantum,
      true,
      2,
      None,
      destination,
      destination_object,
      sink,
      owner,
    );
    crate::nodes::install_listener(scope, id);
    Ok(AudioContext {
      base: BaseAudioContext {
        base: EventTarget::new(),
        id,
      },
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    engine::set_context_object(scope, self.base.id, object);
  }

  #[getter]
  fn base_latency(&self) -> f64 {
    engine::base_latency(self.base.id).unwrap_or(0.0)
  }

  #[getter]
  fn output_latency(&self) -> f64 {
    engine::output_latency(self.base.id)
  }

  #[getter]
  fn sink_id(&self, scope: &mut v8::PinScope) -> Js {
    let sink = engine::context_sink(self.base.id)
      .unwrap_or_else(|| AudioSink::Device(String::new()));
    let value = sink_value(scope, sink);
    Js(v8::Global::new(scope, value))
  }

  #[getter]
  fn playback_stats(&self, scope: &mut v8::PinScope) -> Js {
    if let Some(object) = engine::playback_stats_object(self.base.id) {
      return object_js(scope, object);
    }
    let object = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        AudioPlaybackStats {
          context: self.base.id,
        },
      )
    };
    let global = v8::Global::new(scope, object);
    engine::store_playback_stats(self.base.id, global.clone());
    object_js(scope, global)
  }

  #[promise]
  fn suspend(&self, scope: &mut v8::PinScope) -> Js {
    promise_of(scope, |scope, resolver| {
      match engine::suspend_realtime(scope, self.base.id) {
        Ok(()) => resolve_undefined(scope, resolver),
        Err(fault) => fault.reject(scope, resolver),
      }
    })
  }

  #[promise]
  fn resume(&self, scope: &mut v8::PinScope) -> Js {
    promise_of(scope, |scope, resolver| {
      match engine::resume_realtime(scope, self.base.id) {
        Ok(()) => resolve_undefined(scope, resolver),
        Err(fault) => fault.reject(scope, resolver),
      }
    })
  }

  fn get_output_timestamp(&self, scope: &mut v8::PinScope) -> Js {
    let context_time = engine::context_time(self.base.id).unwrap_or(0.0);
    let performance_time = yuzuko_core::performance_now_ms();
    let object = v8::Object::new(scope);
    let context_key = v8::String::new(scope, "contextTime").unwrap();
    let performance_key = v8::String::new(scope, "performanceTime").unwrap();
    let _ = object.create_data_property(
      scope,
      context_key.into(),
      v8::Number::new(scope, context_time).into(),
    );
    let _ = object.create_data_property(
      scope,
      performance_key.into(),
      v8::Number::new(scope, performance_time).into(),
    );
    let value: v8::Local<v8::Value> = object.into();
    Js(v8::Global::new(scope, value))
  }

  #[promise]
  fn close(&self, scope: &mut v8::PinScope) -> Js {
    promise_of(scope, |scope, resolver| {
      match engine::close_context(scope, self.base.id) {
        Ok(()) => resolve_undefined(scope, resolver),
        Err(fault) => fault.reject(scope, resolver),
      }
    })
  }

  #[promise]
  #[length(1)]
  fn set_sink_id(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    let parsed = if args.length() == 0 {
      Err(Fault::type_("The audio sink is missing"))
    } else {
      parse_sink(scope, args.get(0))
    };
    let id = self.base.id;
    let requested =
      parsed.and_then(|sink| Ok((engine::request_sink(id)?, sink)));
    match requested {
      // Only a named device has to be looked up in the host's list.
      Ok((request, AudioSink::Device(name))) if !name.is_empty() => {
        set_named_sink(scope, id, request, name)
      }
      requested => promise_of(scope, move |scope, resolver| {
        let settled = requested
          .and_then(|(request, sink)| engine::apply_sink(id, request, sink));
        settle_sink(scope, resolver, settled);
      }),
    }
  }
}

/// Looks `name` up on the job pool, then selects it.
fn set_named_sink(
  scope: &mut v8::PinScope,
  id: u64,
  request: u64,
  name: String,
) -> Js {
  let offloaded = yuzuko_core::offload(
    scope,
    move || (crate::playback::sink_available(&name), name),
    move |scope, resolver, result| {
      let settled = match result {
        Ok((true, name)) => {
          engine::apply_sink(id, request, AudioSink::Device(name))
        }
        _ => Err(Fault::dom("NotFoundError", "The audio sink was not found")),
      };
      settle_sink(scope, resolver, settled);
    },
  );
  offloaded.unwrap_or_else(|_| {
    promise_of(scope, |scope, resolver| {
      let fault = Fault::type_("Promise failed");
      fault.reject(scope, resolver);
    })
  })
}

fn settle_sink(
  scope: &mut v8::PinScope,
  resolver: v8::Local<v8::PromiseResolver>,
  settled: Result<(), Fault>,
) {
  match settled {
    Ok(()) => resolve_undefined(scope, resolver),
    Err(fault) => fault.reject(scope, resolver),
  }
}

#[repr(C)]
pub struct AudioPlaybackStats {
  context: u64,
}

unsafe impl v8::cppgc::GarbageCollected for AudioPlaybackStats {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioPlaybackStats"
  }
}

fn playback_stat(scope: &mut v8::PinScope, id: u64) -> engine::PlaybackNumbers {
  engine::playback_numbers(scope, id)
}

fn data_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  value: f64,
) {
  let key = v8::String::new(scope, name).unwrap();
  let _ = object.create_data_property(
    scope,
    key.into(),
    v8::Number::new(scope, value).into(),
  );
}

#[op]
impl AudioPlaybackStats {
  #[getter]
  fn total_duration(&self, scope: &mut v8::PinScope) -> f64 {
    playback_stat(scope, self.context).total_duration
  }

  #[getter]
  fn underrun_duration(&self, scope: &mut v8::PinScope) -> f64 {
    playback_stat(scope, self.context).underrun_duration
  }

  #[getter]
  fn underrun_events(&self, scope: &mut v8::PinScope) -> u32 {
    playback_stat(scope, self.context).underrun_events
  }

  #[getter]
  fn minimum_latency(&self, scope: &mut v8::PinScope) -> f64 {
    playback_stat(scope, self.context).minimum_latency
  }

  #[getter]
  fn maximum_latency(&self, scope: &mut v8::PinScope) -> f64 {
    playback_stat(scope, self.context).maximum_latency
  }

  #[getter]
  fn average_latency(&self, scope: &mut v8::PinScope) -> f64 {
    playback_stat(scope, self.context).average_latency
  }

  fn reset_latency(&self) {
    engine::reset_playback_latency(self.context);
  }

  #[rename("toJSON")]
  fn to_json(&self, scope: &mut v8::PinScope) -> Js {
    let numbers = playback_stat(scope, self.context);
    let object = v8::Object::new(scope);
    data_number(scope, object, "totalDuration", numbers.total_duration);
    data_number(scope, object, "underrunDuration", numbers.underrun_duration);
    data_number(
      scope,
      object,
      "underrunEvents",
      f64::from(numbers.underrun_events),
    );
    data_number(scope, object, "minimumLatency", numbers.minimum_latency);
    data_number(scope, object, "maximumLatency", numbers.maximum_latency);
    data_number(scope, object, "averageLatency", numbers.average_latency);
    let value: v8::Local<v8::Value> = object.into();
    Js(v8::Global::new(scope, value))
  }
}

#[repr(C)]
pub struct OfflineAudioCompletionEvent {
  base: yuzuko_dom::Event,
  rendered: RefCell<v8::TracedReference<v8::Object>>,
}

unsafe impl v8::cppgc::GarbageCollected for OfflineAudioCompletionEvent {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    if let Ok(rendered) = self.rendered.try_borrow() {
      visitor.trace(&*rendered);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"OfflineAudioCompletionEvent"
  }
}

fn completion_buffer<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<v8::Local<'s, v8::Object>, OpError> {
  if args.length() < 2 || args.get(1).is_null_or_undefined() {
    return Err(OpError::type_("renderedBuffer is required"));
  }
  let init = v8::Local::<v8::Object>::try_from(args.get(1))
    .map_err(|_| OpError::type_("renderedBuffer is required"))?;
  let Some(raw) = util::member(scope, init, "renderedBuffer")? else {
    return Err(OpError::type_("renderedBuffer is required"));
  };
  if raw.is_null_or_undefined() {
    return Err(OpError::type_("renderedBuffer is required"));
  }
  let buffer = v8::Local::<v8::Object>::try_from(raw)
    .map_err(|_| OpError::type_("renderedBuffer is not an AudioBuffer"))?;
  if unsafe { yuzuko_core::op::host_ref::<AudioBuffer>(scope, buffer) }
    .is_none()
  {
    return Err(OpError::type_("renderedBuffer is not an AudioBuffer"));
  }
  Ok(buffer)
}

#[op(inherit = yuzuko_dom::Event, inspect_after = ["renderedBuffer"])]
impl OfflineAudioCompletionEvent {
  #[constructor]
  #[length(2)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let base = yuzuko_dom::Event::from_args(scope, args, false)?;
    let rendered = completion_buffer(scope, args)?;
    Ok(Self {
      base,
      rendered: RefCell::new(yuzuko_core::op::traced(scope, rendered)),
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    let _ = self;
    yuzuko_dom::define_is_trusted(scope, object);
  }

  #[getter]
  fn rendered_buffer(&self, scope: &mut v8::PinScope) -> Js {
    let value = yuzuko_core::op::traced_local(scope, &self.rendered.borrow())
      .map(v8::Local::<v8::Value>::from)
      .unwrap_or_else(|| v8::null(scope).into());
    Js(v8::Global::new(scope, value))
  }
}

/// Dispatches `complete` for a finite context, then resolves the slice with
/// the same `AudioBuffer`. The handler runs before the promise reaction.
pub(crate) fn settle_offline_chunk(
  scope: &mut v8::PinScope,
  context: u64,
  buffer: u64,
  resolver: v8::Global<v8::PromiseResolver>,
  complete: bool,
) {
  let rendered = unsafe {
    yuzuko_core::op::wrap_instance(scope, AudioBuffer { id: buffer })
  };
  if complete {
    let event = OfflineAudioCompletionEvent {
      base: yuzuko_dom::Event::new("complete", false, false, false, true),
      rendered: RefCell::new(yuzuko_core::op::traced(scope, rendered)),
    };
    let event_object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
    yuzuko_dom::define_is_trusted(scope, event_object);
    if let Some(target) = engine::context_object(context) {
      let target = v8::Local::new(scope, target);
      let _ = yuzuko_dom::dispatch(scope, target, event_object);
    }
  }
  let resolver = v8::Local::new(scope, resolver);
  resolver.resolve(scope, rendered.into());
}

#[repr(C)]
pub struct OfflineAudioContext {
  pub base: BaseAudioContext,
}

unsafe impl v8::cppgc::GarbageCollected for OfflineAudioContext {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"OfflineAudioContext"
  }
}

#[op(inherit = BaseAudioContext)]
impl OfflineAudioContext {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<OfflineAudioContext, OpError> {
    if args.length() == 0 {
      return Err(OpError::type_(
        "OfflineAudioContext requires options or three arguments",
      ));
    }
    let first = args.get(0);
    let (channels, length, rate, hint) = if first.is_object()
      && !first.is_null()
    {
      let object = v8::Local::<v8::Object>::try_from(first).map_err(|_| {
        OpError::type_("OfflineAudioContext options are not an object")
      })?;
      let Some(rate) = util::member(scope, object, "sampleRate")? else {
        return Err(OpError::type_("sampleRate is required"));
      };
      let rate = engine::check_rate(util::finite_number(scope, rate)?)
        .map_err(op_fault)?;
      let channels = util::member(scope, object, "numberOfChannels")?
        .map(|value| as_u32(scope, value))
        .transpose()?
        .unwrap_or(1);
      let channels = engine::check_channels(channels).map_err(op_fault)?;
      let length = match util::member(scope, object, "length")? {
        None => None,
        Some(value) if value.is_null() => None,
        Some(value) => {
          Some(engine::check_length(as_u32(scope, value)?).map_err(op_fault)?)
        }
      };
      let hint = util::member(scope, object, "renderSizeHint")?
        .map(|value| parse_hint(scope, value))
        .transpose()?
        .unwrap_or(RenderHint::Default);
      (channels, length, rate, hint)
    } else {
      if args.length() != 3 {
        return Err(OpError::type_(
          "OfflineAudioContext requires options or three arguments",
        ));
      }
      let channels =
        engine::check_channels(as_u32(scope, first)?).map_err(op_fault)?;
      let length =
        engine::check_length(as_u32(scope, args.get(1))?).map_err(op_fault)?;
      let rate = engine::check_rate(util::finite_number(scope, args.get(2))?)
        .map_err(op_fault)?;
      (channels, Some(length), rate, RenderHint::Default)
    };
    let quantum = engine::quantum_for(rate, hint, false).map_err(op_fault)?;
    let id = engine::alloc();
    let (destination, destination_object) =
      make_destination(scope, id, channels, false);
    let owner = yuzuko_core::caller_module_url(scope);
    engine::register_context(
      id,
      rate,
      quantum,
      false,
      channels,
      length,
      destination,
      destination_object,
      AudioSink::Device(String::new()),
      owner,
    );
    crate::nodes::install_listener(scope, id);
    Ok(OfflineAudioContext {
      base: BaseAudioContext {
        base: EventTarget::new(),
        id,
      },
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    engine::set_context_object(scope, self.base.id, object);
  }

  #[getter]
  fn length(&self, scope: &mut v8::PinScope) -> Js {
    match engine::context_length(self.base.id) {
      Some(Some(length)) => {
        let number: v8::Local<v8::Value> =
          v8::Number::new(scope, f64::from(length)).into();
        Js(v8::Global::new(scope, number))
      }
      _ => Js::null(scope),
    }
  }

  #[promise]
  fn start_rendering(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    let id = self.base.id;
    let argument = if args.length() == 0 {
      None
    } else {
      Some(args.get(0))
    };
    promise_of(scope, move |scope, resolver| {
      let requested = match argument {
        None => None,
        Some(value) if value.is_null_or_undefined() => None,
        Some(value) => match as_u32(scope, value) {
          Ok(frames) => Some(u64::from(frames)),
          Err(error) => {
            Fault::from(error).reject(scope, resolver);
            return;
          }
        },
      };
      if let Err(fault) = engine::accept_offline_slice(
        scope,
        id,
        requested,
        v8::Global::new(scope, resolver),
      ) {
        fault.reject(scope, resolver);
      }
    })
  }

  #[promise]
  #[length(1)]
  fn suspend(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    let id = self.base.id;
    let time = args.get(0);
    promise_of(scope, move |scope, resolver| {
      match util::finite_number(scope, time).map_err(Fault::from) {
        Ok(time) => match engine::suspend_frame(id, time) {
          Ok(frame) => {
            engine::push_suspend(id, frame, v8::Global::new(scope, resolver));
          }
          Err(fault) => fault.reject(scope, resolver),
        },
        Err(fault) => fault.reject(scope, resolver),
      }
    })
  }

  #[promise]
  fn resume(&self, scope: &mut v8::PinScope) -> Js {
    let id = self.base.id;
    promise_of(scope, move |scope, resolver| {
      match engine::resume_offline(scope, id) {
        Ok(()) => resolve_undefined(scope, resolver),
        Err(fault) => fault.reject(scope, resolver),
      }
    })
  }

  #[promise]
  fn close(&self, scope: &mut v8::PinScope) -> Js {
    let id = self.base.id;
    promise_of(scope, move |scope, resolver| {
      match engine::close_context(scope, id) {
        Ok(()) => resolve_undefined(scope, resolver),
        Err(fault) => fault.reject(scope, resolver),
      }
    })
  }
}

#[repr(C)]
pub struct AudioWorklet {
  pub base: EventTarget,
  id: u64,
}

unsafe impl v8::cppgc::GarbageCollected for AudioWorklet {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    trace_event(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioWorklet"
  }
}

struct Job {
  resolvers: Vec<v8::Global<v8::PromiseResolver>>,
  context: u64,
  root: String,
  fetching: String,
}

thread_local! {
  static JOBS: RefCell<HashMap<u64, Job>> = RefCell::new(HashMap::new());
  static WORKLETS: RefCell<HashMap<u64, v8::Global<v8::Object>>> =
    RefCell::new(HashMap::new());
}

pub fn clear() {
  JOBS.with(|jobs| jobs.borrow_mut().clear());
  WORKLETS.with(|worklets| worklets.borrow_mut().clear());
}

fn store_worklet(id: u64, object: v8::Global<v8::Object>) {
  WORKLETS.with(|worklets| {
    worklets.borrow_mut().insert(id, object);
  });
}

fn worklet_object(id: u64) -> Option<v8::Global<v8::Object>> {
  WORKLETS.with(|worklets| worklets.borrow().get(&id).cloned())
}

#[op(inherit = EventTarget)]
impl AudioWorklet {
  #[getter]
  fn port(&self, scope: &mut v8::PinScope) -> Js {
    engine::worklet_port(self.id)
      .map(|port| object_js(scope, port))
      .unwrap_or_else(|| Js::null(scope))
  }

  #[promise]
  #[length(1)]
  fn add_module(
    &self,
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Js {
    let url = match util::rust_string(scope, args.get(0)) {
      Ok(url) => url,
      Err(error) => {
        return promise_of(scope, move |scope, resolver| {
          let thrown = yuzuko_core::exception_value(
            scope,
            error,
            yuzuko_core::DomFallback::Error,
            yuzuko_core::StringFailure::Unwrap,
          );
          resolver.reject(scope, thrown);
        });
      }
    };
    let context = self.id;
    promise_of(scope, move |scope, resolver| {
      if engine::module_settled(scope, context, &url) {
        resolve_undefined(scope, resolver);
        return;
      }
      if attach_waiter(scope, context, &url, resolver) {
        return;
      }
      let id = engine::alloc();
      JOBS.with(|jobs| {
        jobs.borrow_mut().insert(
          id,
          Job {
            resolvers: vec![v8::Global::new(scope, resolver)],
            context,
            root: url.clone(),
            fetching: url.clone(),
          },
        );
      });
      start_fetch(scope, id, &url);
    })
  }
}

fn call_fetch<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  url: &str,
) -> Result<v8::Local<'s, v8::Promise>, ()> {
  // Captured before user code. A later `globalThis.fetch` is not the loader.
  let function =
    yuzuko_core::intrinsics::intrinsic_function(scope, "fetch").ok_or(())?;
  let global = scope.get_current_context().global(scope);
  let argument = v8::String::new(scope, url).ok_or(())?;
  let result = function
    .call(scope, global.into(), &[argument.into()])
    .ok_or(())?;
  v8::Local::<v8::Promise>::try_from(result).map_err(|_| ())
}

fn module_fetched(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let id = args.data().number_value(scope).unwrap_or(0.0) as u64;
  let Ok(response) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    fail_job(scope, id);
    return;
  };
  let Ok(ok) = util::member(scope, response, "ok") else {
    fail_job(scope, id);
    return;
  };
  if !ok.is_some_and(|value| value.boolean_value(scope)) {
    fail_job(scope, id);
    return;
  }
  let Ok(text) = util::member(scope, response, "text") else {
    fail_job(scope, id);
    return;
  };
  let Some(text) = text else {
    fail_job(scope, id);
    return;
  };
  let Ok(function) = v8::Local::<v8::Function>::try_from(text) else {
    fail_job(scope, id);
    return;
  };
  let Some(result) = function.call(scope, response.into(), &[]) else {
    fail_job(scope, id);
    return;
  };
  let Ok(promise) = v8::Local::<v8::Promise>::try_from(result) else {
    fail_job(scope, id);
    return;
  };
  let data = args.data();
  let Some(ok) = v8::Function::builder(module_text).data(data).build(scope)
  else {
    fail_job(scope, id);
    return;
  };
  let Some(err) = v8::Function::builder(module_failed).data(data).build(scope)
  else {
    fail_job(scope, id);
    return;
  };
  let _ = promise.then2(scope, ok, err);
}

fn module_text(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let id = args.data().number_value(scope).unwrap_or(0.0) as u64;
  let Some(job) = take_job(id) else {
    return;
  };
  let source = match util::rust_string(scope, args.get(0)) {
    Ok(source) => source,
    Err(error) => {
      engine::abandon_load(scope, job.context, &job.root);
      let thrown = yuzuko_core::exception_value(
        scope,
        error,
        yuzuko_core::DomFallback::Error,
        yuzuko_core::StringFailure::Unwrap,
      );
      reject_resolvers(scope, job.resolvers, thrown);
      return;
    }
  };
  let context = job.context;
  let root = job.root.clone();
  let fetching = job.fetching.clone();
  match engine::advance_module(scope, context, &root, &fetching, &source) {
    Ok(ModuleStep::Ready) => resolve_resolvers(scope, job.resolvers),
    Ok(ModuleStep::Fetch(next)) => {
      let mut job = job;
      job.fetching = next.clone();
      restore_job(id, job);
      start_fetch(scope, id, &next);
    }
    Err(EvalError::Thrown(value)) => {
      let value = v8::Local::new(scope, value);
      reject_resolvers(scope, job.resolvers, value);
    }
    Err(EvalError::Fault(fault)) => reject_fault(scope, job.resolvers, fault),
  }
}

fn module_failed(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  let id = args.data().number_value(scope).unwrap_or(0.0) as u64;
  fail_job(scope, id);
}

fn take_job(id: u64) -> Option<Job> {
  JOBS.with(|jobs| jobs.borrow_mut().remove(&id))
}

fn fail_job(scope: &mut v8::PinScope, id: u64) {
  let Some(job) = take_job(id) else {
    return;
  };
  engine::abandon_load(scope, job.context, &job.root);
  reject_fault(
    scope,
    job.resolvers,
    Fault::dom("AbortError", "The worklet script could not be loaded"),
  );
}

fn start_fetch(scope: &mut v8::PinScope, id: u64, url: &str) {
  match call_fetch(scope, url) {
    Ok(fetch) => {
      let data = v8::Number::new(scope, id as f64);
      let Some(ok) = v8::Function::builder(module_fetched)
        .data(data.into())
        .build(scope)
      else {
        fail_job(scope, id);
        return;
      };
      let Some(err) = v8::Function::builder(module_failed)
        .data(data.into())
        .build(scope)
      else {
        fail_job(scope, id);
        return;
      };
      let _ = fetch.then2(scope, ok, err);
    }
    Err(()) => fail_job(scope, id),
  }
}

fn attach_waiter(
  scope: &mut v8::PinScope,
  context: u64,
  url: &str,
  resolver: v8::Local<v8::PromiseResolver>,
) -> bool {
  JOBS.with(|jobs| {
    for job in jobs.borrow_mut().values_mut() {
      if job.context == context && job.root == url {
        job.resolvers.push(v8::Global::new(scope, resolver));
        return true;
      }
    }
    false
  })
}

fn restore_job(id: u64, job: Job) {
  JOBS.with(|jobs| {
    jobs.borrow_mut().insert(id, job);
  });
}

fn resolve_resolvers(
  scope: &mut v8::PinScope,
  resolvers: Vec<v8::Global<v8::PromiseResolver>>,
) {
  for resolver in resolvers {
    let resolver = v8::Local::new(scope, resolver);
    resolve_undefined(scope, resolver);
  }
}

fn reject_resolvers(
  scope: &mut v8::PinScope,
  resolvers: Vec<v8::Global<v8::PromiseResolver>>,
  reason: v8::Local<v8::Value>,
) {
  for resolver in resolvers {
    let resolver = v8::Local::new(scope, resolver);
    resolver.reject(scope, reason);
  }
}

fn reject_fault(
  scope: &mut v8::PinScope,
  resolvers: Vec<v8::Global<v8::PromiseResolver>>,
  fault: Fault,
) {
  let reason = yuzuko_core::exception_value(
    scope,
    fault.op(),
    yuzuko_core::DomFallback::Error,
    yuzuko_core::StringFailure::Unwrap,
  );
  reject_resolvers(scope, resolvers, reason);
}

#[repr(C)]
pub struct AudioWorkletNode {
  pub base: AudioNode,
}

unsafe impl v8::cppgc::GarbageCollected for AudioWorkletNode {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"AudioWorkletNode"
  }
}

#[op(inherit = AudioNode)]
impl AudioWorkletNode {
  #[constructor]
  #[length(2)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<AudioWorkletNode, OpError> {
    let context = require_context(scope, args.get(0))?;
    let name = util::rust_string(scope, args.get(1))?;
    if name.is_empty() {
      return Err(OpError::dom(
        "NotSupportedError",
        "The processor name is empty",
      ));
    }
    let options = if args.length() > 2 {
      args.get(2)
    } else {
      v8::undefined(scope).into()
    };
    engine::ensure_worklet(scope, context).map_err(op_fault)?;
    let templates =
      engine::processor_templates(context, &name).map_err(op_fault)?;
    let opts = node_options(scope, options, 2, "max", "speakers")?;
    let (inputs, outputs, output_channels, explicit) =
      worklet_counts(scope, options, &opts)?;
    let mut params = Vec::new();
    for template in &templates {
      let id = make_param(
        scope,
        context,
        template.default,
        template.default,
        template.min,
        template.max,
        template.a_rate,
      );
      params.push(WorkletParam {
        name: template.name.clone(),
        id,
        a_rate: template.a_rate,
      });
    }
    if options.is_object()
      && let Ok(object) = v8::Local::<v8::Object>::try_from(options)
      && let Some(data) = util::member(scope, object, "parameterData")?
      && data.is_object()
    {
      let data = v8::Local::<v8::Object>::try_from(data)
        .map_err(|_| OpError::type_("parameterData is not an object"))?;
      for param in &params {
        if let Some(value) = util::member(scope, data, &param.name)? {
          let number = util::finite_number(scope, value)?;
          engine::set_param_value(param.id, number).map_err(op_fault)?;
        }
      }
    }
    let (port, processor_port) = engine::create_port_pair(scope);
    let script = engine::processor_script(context, &name);
    let parameter_data = supplied_global(scope, options, "parameterData")?;
    let processor_options =
      supplied_global(scope, options, "processorOptions")?;
    let constructed = engine::construct_processor(
      scope,
      context,
      &name,
      processor_port,
      ProcessorConfig {
        inputs,
        outputs,
        output_channels: if explicit {
          Some(output_channels.clone())
        } else {
          None
        },
        parameter_data,
        processor_options,
      },
    )
    .map_err(|error| match error {
      ConstructError::Fault(fault) => op_fault(fault),
      ConstructError::Thrown(value) => OpError::Thrown(Box::new(value)),
    })?;
    let (instance, failed, fault) = match constructed {
      Constructed::Ready(instance) => (Some(instance), false, None),
      Constructed::Failed(fault) => (None, true, Some(fault)),
    };
    let id = engine::alloc();
    let mut node_shell = shell(context, &opts, inputs, outputs);
    node_shell.outputs = outputs;
    node_shell.inputs = inputs;
    let listed: Vec<(String, u64)> = params
      .iter()
      .map(|param| (param.name.clone(), param.id))
      .collect();
    engine::register_worklet_node(
      id,
      node_shell,
      instance,
      params,
      output_channels,
      explicit,
      failed,
      script,
    );
    engine::set_node_port(id, port);
    let mut entries = Vec::new();
    for (name, param_id) in listed {
      let Some(object) = engine::param_object(param_id) else {
        continue;
      };
      let object = v8::Local::new(scope, object);
      entries.push((name, v8::Local::<v8::Value>::from(object)));
    }
    let map = yuzuko_core::readonly_value_map(scope, "AudioParamMap", entries)
      .expect("AudioParamMap");
    engine::set_parameters(id, v8::Global::new(scope, map));
    if let Some(fault) = fault {
      engine::queue_processor_error(
        id,
        fault.message,
        fault.filename,
        fault.line,
        fault.column,
      );
    }
    engine::arm_worklet_clock(scope, context);
    Ok(AudioWorkletNode {
      base: AudioNode {
        base: EventTarget::new(),
        id,
      },
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    remember(scope, self.base.id, object);
  }

  #[getter]
  fn port(&self, scope: &mut v8::PinScope) -> Js {
    engine::node_port(self.base.id)
      .map(|port| object_js(scope, port))
      .unwrap_or_else(|| Js::null(scope))
  }

  #[getter]
  fn parameters(&self, scope: &mut v8::PinScope) -> Js {
    engine::parameters(self.base.id)
      .map(|map| object_js(scope, map))
      .unwrap_or_else(|| Js::null(scope))
  }
}

fn worklet_counts(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
  _opts: &NodeOpts,
) -> Result<(u32, u32, Vec<u32>, bool), OpError> {
  let mut inputs = 1u32;
  let mut outputs = 1u32;
  if options.is_object() && !options.is_null() {
    let object = v8::Local::<v8::Object>::try_from(options).map_err(|_| {
      OpError::type_("AudioWorkletNode options are not an object")
    })?;
    if let Some(value) = util::member(scope, object, "numberOfInputs")? {
      inputs = as_u32(scope, value)?;
    }
    if let Some(value) = util::member(scope, object, "numberOfOutputs")? {
      outputs = as_u32(scope, value)?;
    }
    if let Some(value) = util::member(scope, object, "outputChannelCount")? {
      let list = v8::Local::<v8::Array>::try_from(value)
        .map_err(|_| OpError::type_("outputChannelCount is not a sequence"))?;
      if list.length() != outputs {
        return Err(OpError::dom(
          "IndexSizeError",
          "outputChannelCount does not match numberOfOutputs",
        ));
      }
      let mut channels = Vec::new();
      for index in 0..list.length() {
        let item = list.get_index(scope, index).ok_or_else(|| {
          OpError::type_("outputChannelCount is not a sequence")
        })?;
        let count = as_u32(scope, item)?;
        if count == 0 || count > 32 {
          return Err(OpError::dom(
            "NotSupportedError",
            "The output channel count is not supported",
          ));
        }
        channels.push(count);
      }
      return Ok((inputs, outputs, channels, true));
    }
  }
  Ok((inputs, outputs, vec![1; outputs as usize], false))
}

fn supplied_global(
  scope: &mut v8::PinScope,
  options: v8::Local<v8::Value>,
  name: &str,
) -> Result<Option<v8::Global<v8::Value>>, OpError> {
  if !options.is_object() {
    return Ok(None);
  }
  let Ok(object) = v8::Local::<v8::Object>::try_from(options) else {
    return Ok(None);
  };
  Ok(
    util::member(scope, object, name)?
      .map(|value| v8::Global::new(scope, value)),
  )
}

pub fn install(scope: &mut v8::PinScope) {
  yuzuko_core::install_readonly_value_map(scope, "AudioParamMap");
  AudioBuffer::install(scope);
  AudioParam::install(scope);
  AudioNode::install(scope);
  AudioDestinationNode::install(scope);
  AudioScheduledSourceNode::install(scope);
  let scheduled = AudioScheduledSourceNode::template(scope)
    .get_function(scope)
    .expect("AudioScheduledSourceNode");
  yuzuko_dom::define_prototype_event_handlers(scope, scheduled, &["ended"]);
  GainNode::install(scope);
  ConstantSourceNode::install(scope);
  OscillatorNode::install(scope);
  AudioBufferSourceNode::install(scope);
  PeriodicWave::install(scope);
  BaseAudioContext::install(scope);
  let base_context = BaseAudioContext::template(scope)
    .get_function(scope)
    .expect("BaseAudioContext");
  yuzuko_dom::define_prototype_event_handlers(
    scope,
    base_context,
    &["statechange"],
  );
  AudioPlaybackStats::install(scope);
  AudioContext::install(scope);
  OfflineAudioCompletionEvent::install(scope);
  OfflineAudioContext::install(scope);
  let offline = OfflineAudioContext::template(scope)
    .get_function(scope)
    .expect("OfflineAudioContext");
  yuzuko_dom::define_prototype_event_handlers(scope, offline, &["complete"]);
  AudioWorklet::install(scope);
  AudioWorkletNode::install(scope);
  let worklet_node = AudioWorkletNode::template(scope)
    .get_function(scope)
    .expect("AudioWorkletNode");
  yuzuko_dom::define_prototype_event_handlers(
    scope,
    worklet_node,
    &["processorerror"],
  );
  crate::nodes::install(scope);
}

//! `gamepadconnected` / `gamepaddisconnected` on `globalThis`, and the list
//! `navigator.getGamepads()` returns. Already-connected devices are exposed
//! without waiting for a button press. Dual-rumble plays when the device
//! supports force feedback. Trigger-rumble plays when that pad's trigger
//! motors accept an output report. Pose and touches stay empty until a
//! sample arrives.

use super::hid_pad;
use super::sense;

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::time::Duration;

use gilrs::Axis;
use gilrs::Button;
use gilrs::Gilrs;
use gilrs::MappingSource;
use gilrs::ff::BaseEffect;
use gilrs::ff::BaseEffectType;
use gilrs::ff::Effect;
use gilrs::ff::EffectBuilder;
use gilrs::ff::Repeat;
use gilrs::ff::Replay;
use gilrs::ff::Ticks;
use yuzuko_core::op::Js;
use yuzuko_core::op::OpError;
use yuzuko_core::op::OpException;
use yuzuko_dom::Event;
use yuzuko_dom::define_is_trusted;
use yuzuko_macros::op;

use crate::TEST_INPUT;
use crate::surface::inbox;
use crate::util::{js_object, reject};

const STANDARD_BUTTONS: [Button; 17] = [
  Button::South,
  Button::East,
  Button::West,
  Button::North,
  Button::LeftTrigger,
  Button::RightTrigger,
  Button::LeftTrigger2,
  Button::RightTrigger2,
  Button::Select,
  Button::Start,
  Button::LeftThumb,
  Button::RightThumb,
  Button::DPadUp,
  Button::DPadDown,
  Button::DPadLeft,
  Button::DPadRight,
  Button::Mode,
];

const STANDARD_AXES: [Axis; 4] = [
  Axis::LeftStickX,
  Axis::LeftStickY,
  Axis::RightStickX,
  Axis::RightStickY,
];

/// The Gamepad spec recommends capping `startDelay + duration` at 5 seconds.
const MAX_EFFECT_MS: u64 = 5_000;

#[derive(Clone, Copy, PartialEq)]
struct ButtonReading {
  pressed: bool,
  touched: bool,
  value: f64,
}

struct Playing {
  generation: u64,
  resolver: v8::Global<v8::PromiseResolver>,
  timer: i32,
}

struct Pad {
  object: v8::Global<v8::Object>,
  buttons: Vec<v8::Global<v8::Object>>,
  actuator: Option<v8::Global<v8::Object>>,
  effect_list: v8::Global<v8::Value>,
  id: String,
  index: i32,
  connected: bool,
  exposed: bool,
  timestamp: f64,
  mapping: String,
  axes: Vec<f64>,
  readings: Vec<ButtonReading>,
  dual_rumble: bool,
  trigger_rumble: bool,
  gilrs_id: Option<gilrs::GamepadId>,
  vendor: Option<u16>,
  product: Option<u16>,
  kind: sense::Kind,
  hand: String,
  pose: Option<sense::Pose>,
  pose_object: Option<v8::Global<v8::Object>>,
  touches: Vec<sense::Touch>,
  touch_objects: Vec<v8::Global<v8::Object>>,
  motion: sense::Filter,
  device: Option<hid_pad::Device>,
  play_seq: u64,
  playing: Option<Playing>,
  motor: Option<Motor>,
}

enum Motor {
  Gilrs(Box<Effect>),
  Trigger,
}

struct Store {
  slots: Vec<Option<u64>>,
  pads: HashMap<u64, Pad>,
  gilrs_ids: HashMap<gilrs::GamepadId, u64>,
  next: u64,
  scanned: bool,
}

struct Devices {
  /// Not dropped. On Windows, gilrs joins its input thread in `Drop`, and a
  /// thread-local destructor at exit runs after Windows has already ended
  /// that thread, which aborts the process.
  gilrs: Option<ManuallyDrop<Gilrs>>,
  failed: bool,
}

thread_local! {
  static STORE: RefCell<Store> = RefCell::new(Store {
    slots: Vec::new(),
    pads: HashMap::new(),
    gilrs_ids: HashMap::new(),
    next: 1,
    scanned: false,
  });
  static DEVICES: RefCell<Devices> =
    const { RefCell::new(Devices { gilrs: None, failed: false }) };
}

pub fn clear() {
  let timers = STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let mut timers = Vec::new();
    for pad in store.pads.values_mut() {
      if let Some(playing) = pad.playing.take() {
        timers.push(playing.timer);
      }
      stop_motor(pad);
    }
    *store = Store {
      slots: Vec::new(),
      pads: HashMap::new(),
      gilrs_ids: HashMap::new(),
      next: 1,
      scanned: false,
    };
    timers
  });
  for timer in timers {
    yuzuko_core::cancel_host(timer);
  }
}

pub fn poll(scope: &mut v8::PinScope) -> bool {
  if TEST_INPUT.load(std::sync::atomic::Ordering::SeqCst) {
    return false;
  }
  let scan = STORE.with(|slot| {
    let store = slot.borrow();
    !store.scanned || inbox::any_open()
  });
  if !scan {
    return false;
  }
  STORE.with(|slot| slot.borrow_mut().scanned = true);
  let Some(snaps) = read_devices() else {
    return false;
  };
  let fired = apply_snapshots(scope, snaps);
  refresh_hid(scope);
  fired
}

pub fn install(scope: &mut v8::PinScope) {
  crate::input::keyboard::install(scope);
  Gamepad::install(scope);
  GamepadButton::install(scope);
  GamepadHapticActuator::install(scope);
  GamepadPose::install(scope);
  GamepadTouch::install(scope);
  GamepadEvent::install(scope);
  let global = scope.get_current_context().global(scope);
  yuzuko_dom::define_event_handlers(
    scope,
    global,
    &["gamepadconnected", "gamepaddisconnected"],
  );
}

pub fn install_test(scope: &mut v8::PinScope, api: v8::Local<v8::Object>) {
  let function = v8::Function::builder(test_gamepad)
    .length(1)
    .constructor_behavior(v8::ConstructorBehavior::Throw)
    .build(scope)
    .expect("gamepad");
  let name = v8::String::new(scope, "gamepad").unwrap();
  api.set(scope, name.into(), function.into());
}

fn test_gamepad(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if let Err(error) = apply_test(scope, args.get(0)) {
    OpException::throw(error, scope);
  }
}

fn apply_test(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  let Ok(record) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_("gamepad requires an object"));
  };
  let kind = object_string(scope, record, "type").unwrap_or_default();
  match kind.as_str() {
    "connect" => {
      let mapping = object_string(scope, record, "mapping")
        .unwrap_or_else(|| "standard".to_string());
      let id = object_string(scope, record, "id")
        .unwrap_or_else(|| "Test Gamepad".to_string());
      let mut axes = object_numbers(scope, record, "axes")?;
      let mut readings = object_buttons(scope, record, "buttons")?;
      if mapping == "standard" {
        if axes.len() < STANDARD_AXES.len() {
          axes.resize(STANDARD_AXES.len(), 0.0);
        }
        if readings.len() < STANDARD_BUTTONS.len() {
          readings.resize(
            STANDARD_BUTTONS.len(),
            ButtonReading {
              pressed: false,
              touched: false,
              value: 0.0,
            },
          );
        }
      }
      // Test pads have no gilrs device. `vibration` and `triggerRumble`
      // list those effects and run the promise state machine without a motor.
      let dual_rumble =
        object_flag(scope, record, "vibration").unwrap_or(false);
      let trigger_rumble =
        object_flag(scope, record, "triggerRumble").unwrap_or(false);
      let hand = match hand_field(scope, record)? {
        Field::Value(hand) => hand,
        Field::Absent | Field::Clear => String::new(),
      };
      let pose = match pose_field(scope, record)? {
        Field::Value(pose) => Some(pose),
        Field::Absent | Field::Clear => None,
      };
      let touches = match touches_field(scope, record)? {
        Field::Value(touches) => touches,
        Field::Absent | Field::Clear => Vec::new(),
      };
      connect_pad(
        scope,
        Arrival {
          id,
          mapping,
          axes,
          readings,
          dual_rumble,
          trigger_rumble,
          gilrs_id: None,
          vendor: None,
          product: None,
          kind: sense::Kind::Plain,
          hand,
          pose,
          touches,
          device: None,
        },
      );
      Ok(())
    }
    "update" => {
      let index = object_index(scope, record)?;
      let axes = object_numbers(scope, record, "axes")?;
      let readings = object_buttons(scope, record, "buttons")?;
      let hand = hand_field(scope, record)?;
      let pose = pose_field(scope, record)?;
      let touches = touches_field(scope, record)?;
      let token = token_at(index)
        .ok_or_else(|| OpError::type_("The gamepad index is not connected"))?;
      STORE.with(|slot| {
        let mut store = slot.borrow_mut();
        let Some(pad) = store.pads.get_mut(&token) else {
          return;
        };
        if !axes.is_empty() {
          pad.axes = axes;
        }
        if !readings.is_empty() {
          pad.readings = readings;
        }
        if let Field::Value(hand) = hand {
          pad.hand = hand;
        }
        match pose {
          Field::Absent => {}
          Field::Clear => pad.pose = None,
          Field::Value(pose) => pad.pose = Some(pose),
        }
        match touches {
          Field::Absent => {}
          Field::Clear => pad.touches.clear(),
          Field::Value(touches) => pad.touches = touches,
        }
        pad.timestamp = yuzuko_core::performance_now_ms();
      });
      refresh_buttons(scope, token);
      sync_views(scope, token);
      Ok(())
    }
    "disconnect" => {
      let index = object_index(scope, record)?;
      let token = token_at(index)
        .ok_or_else(|| OpError::type_("The gamepad index is not connected"))?;
      disconnect_pad(scope, token);
      Ok(())
    }
    _ => Err(OpError::type_(
      "gamepad type must be connect, update, or disconnect",
    )),
  }
}

struct Snapshot {
  gid: gilrs::GamepadId,
  id: String,
  mapping: String,
  axes: Vec<f64>,
  readings: Vec<ButtonReading>,
  dual_rumble: bool,
  vendor: Option<u16>,
  product: Option<u16>,
}

fn read_devices() -> Option<Vec<Snapshot>> {
  DEVICES.with(|slot| {
    let mut devices = slot.borrow_mut();
    if devices.failed {
      return None;
    }
    if devices.gilrs.is_none() {
      // gilrs panics when the operating system refuses its event thread.
      // That shortage can pass, so a later poll tries again.
      let Ok(created) = std::panic::catch_unwind(Gilrs::new) else {
        return None;
      };
      match created {
        Ok(gilrs) => devices.gilrs = Some(ManuallyDrop::new(gilrs)),
        Err(_) => {
          devices.failed = true;
          return None;
        }
      }
    }
    let gilrs = devices.gilrs.as_mut().unwrap();
    for _ in 0..64 {
      if gilrs.next_event().is_none() {
        break;
      }
    }
    let snaps = gilrs
      .gamepads()
      .filter(|(_, pad)| pad.is_connected())
      .map(|(_, pad)| snapshot(&pad))
      .collect();
    Some(snaps)
  })
}

fn snapshot(pad: &gilrs::Gamepad) -> Snapshot {
  let standard = pad.mapping_source() != MappingSource::None;
  let id = match (pad.vendor_id(), pad.product_id()) {
    (Some(vendor), Some(product)) => format!(
      "{} (Vendor: {vendor:04x} Product: {product:04x})",
      pad.name()
    ),
    _ => pad.name().to_string(),
  };
  let (mapping, axes, readings) = if standard {
    (
      "standard".to_string(),
      STANDARD_AXES
        .into_iter()
        .map(|axis| {
          pad
            .axis_data(axis)
            .map(|data| f64::from(data.value()))
            .unwrap_or(0.0)
        })
        .collect(),
      STANDARD_BUTTONS
        .into_iter()
        .map(|button| button_reading(pad, button))
        .collect(),
    )
  } else {
    (
      String::new(),
      pad
        .state()
        .axes()
        .map(|(_, data)| f64::from(data.value()))
        .collect(),
      pad
        .state()
        .buttons()
        .map(|(_, data)| reading_from(data.is_pressed(), data.value()))
        .collect(),
    )
  };
  Snapshot {
    gid: pad.id(),
    id,
    mapping,
    axes,
    readings,
    dual_rumble: pad.is_ff_supported(),
    vendor: pad.vendor_id(),
    product: pad.product_id(),
  }
}

fn button_reading(pad: &gilrs::Gamepad, button: Button) -> ButtonReading {
  match pad.button_data(button) {
    Some(data) => reading_from(data.is_pressed(), data.value()),
    None => ButtonReading {
      pressed: false,
      touched: false,
      value: 0.0,
    },
  }
}

fn reading_from(pressed: bool, value: f32) -> ButtonReading {
  let value = f64::from(value);
  ButtonReading {
    pressed,
    touched: pressed || value > 0.0,
    value,
  }
}

fn apply_snapshots(scope: &mut v8::PinScope, snaps: Vec<Snapshot>) -> bool {
  let seen: Vec<gilrs::GamepadId> = snaps.iter().map(|snap| snap.gid).collect();
  let gone = STORE.with(|slot| {
    slot
      .borrow()
      .gilrs_ids
      .keys()
      .copied()
      .filter(|id| !seen.contains(id))
      .collect::<Vec<_>>()
  });
  let mut fired = false;
  for gid in gone {
    let token = STORE.with(|slot| slot.borrow_mut().gilrs_ids.remove(&gid));
    if let Some(token) = token {
      fired |= disconnect_pad(scope, token);
    }
  }
  for snap in snaps {
    let existing =
      STORE.with(|slot| slot.borrow().gilrs_ids.get(&snap.gid).copied());
    if let Some(token) = existing {
      fired |= update_from_snapshot(scope, token, &snap);
    } else {
      let gid = snap.gid;
      let kind = match (snap.vendor, snap.product) {
        (Some(vendor), Some(product)) => sense::kind(vendor, product),
        _ => sense::Kind::Plain,
      };
      let hand = match (snap.vendor, snap.product) {
        (Some(vendor), Some(product)) => {
          sense::hand(vendor, product).to_string()
        }
        _ => String::new(),
      };
      let device = match (snap.vendor, snap.product) {
        (Some(vendor), Some(product)) if sense::reads_hid(kind) => {
          hid_pad::Device::open(vendor, product, hid_index(vendor, product))
        }
        _ => None,
      };
      let trigger_rumble = kind == sense::Kind::DualSense
        && device.as_ref().is_some_and(|device| device.can_write());
      let token = connect_pad(
        scope,
        Arrival {
          id: snap.id,
          mapping: snap.mapping,
          axes: snap.axes,
          readings: snap.readings,
          dual_rumble: snap.dual_rumble,
          trigger_rumble,
          gilrs_id: Some(gid),
          vendor: snap.vendor,
          product: snap.product,
          kind,
          hand,
          pose: None,
          touches: Vec::new(),
          device,
        },
      );
      STORE.with(|slot| {
        slot.borrow_mut().gilrs_ids.insert(gid, token);
      });
      fired = true;
    }
  }
  fired
}

fn update_from_snapshot(
  scope: &mut v8::PinScope,
  token: u64,
  snap: &Snapshot,
) -> bool {
  let changed = STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let Some(pad) = store.pads.get_mut(&token) else {
      return false;
    };
    if pad.axes == snap.axes && pad.readings == snap.readings {
      return false;
    }
    pad.axes = snap.axes.clone();
    pad.readings = snap.readings.clone();
    pad.timestamp = yuzuko_core::performance_now_ms();
    true
  });
  if changed {
    refresh_buttons(scope, token);
  }
  false
}

struct Arrival {
  id: String,
  mapping: String,
  axes: Vec<f64>,
  readings: Vec<ButtonReading>,
  dual_rumble: bool,
  trigger_rumble: bool,
  gilrs_id: Option<gilrs::GamepadId>,
  vendor: Option<u16>,
  product: Option<u16>,
  kind: sense::Kind,
  hand: String,
  pose: Option<sense::Pose>,
  touches: Vec<sense::Touch>,
  device: Option<hid_pad::Device>,
}

fn connect_pad(scope: &mut v8::PinScope, arrival: Arrival) -> u64 {
  let (token, index) = STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let token = store.next;
    store.next += 1;
    let index = match store.slots.iter().position(|slot| slot.is_none()) {
      Some(index) => index,
      None => {
        store.slots.push(None);
        store.slots.len() - 1
      }
    };
    store.slots[index] = Some(token);
    (token, index)
  });
  let gamepad =
    unsafe { yuzuko_core::op::wrap_instance(scope, Gamepad { token }) };
  let object = v8::Global::new(scope, gamepad);
  let mut buttons = Vec::with_capacity(arrival.readings.len());
  for index in 0..arrival.readings.len() {
    let button = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        GamepadButton {
          token,
          index: index as u32,
        },
      )
    };
    buttons.push(v8::Global::new(scope, button));
  }
  let actuator = unsafe {
    yuzuko_core::op::wrap_instance(scope, GamepadHapticActuator { token })
  };
  let effect_list =
    effect_names(scope, arrival.dual_rumble, arrival.trigger_rumble);
  STORE.with(|slot| {
    slot.borrow_mut().pads.insert(
      token,
      Pad {
        object,
        buttons,
        actuator: Some(v8::Global::new(scope, actuator)),
        effect_list,
        id: arrival.id,
        index: index as i32,
        connected: true,
        exposed: true,
        timestamp: yuzuko_core::performance_now_ms(),
        mapping: arrival.mapping,
        axes: arrival.axes,
        readings: arrival.readings,
        dual_rumble: arrival.dual_rumble,
        trigger_rumble: arrival.trigger_rumble,
        gilrs_id: arrival.gilrs_id,
        vendor: arrival.vendor,
        product: arrival.product,
        kind: arrival.kind,
        hand: arrival.hand,
        pose: arrival.pose,
        pose_object: None,
        touches: arrival.touches,
        touch_objects: Vec::new(),
        motion: sense::Filter::new(),
        device: arrival.device,
        play_seq: 0,
        playing: None,
        motor: None,
      },
    );
  });
  sync_views(scope, token);
  fire(scope, "gamepadconnected", token);
  token
}

/// How many already-connected pads of this id hold a HID device. The next
/// open uses that ordinal so two pads of one product follow path order.
fn hid_index(vendor: u16, product: u16) -> u32 {
  let count = STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .values()
      .filter(|pad| {
        pad.connected
          && pad.device.is_some()
          && pad.vendor == Some(vendor)
          && pad.product == Some(product)
      })
      .count()
  });
  u32::try_from(count).unwrap_or(u32::MAX)
}

fn refresh_hid(scope: &mut v8::PinScope) {
  let tokens = STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .iter()
      .filter(|(_, pad)| pad.connected && pad.device.is_some())
      .map(|(token, _)| *token)
      .collect::<Vec<_>>()
  });
  for token in tokens {
    let changed = STORE.with(|slot| {
      let mut store = slot.borrow_mut();
      let pad = store.pads.get_mut(&token)?;
      let kind = pad.kind;
      let bytes = pad.device.as_mut()?.poll_report()?;
      let report = sense::parse(kind, &bytes)?;
      let pose = pad.motion.push(report.motion, std::time::Instant::now());
      let touches = report.touches;
      let changed = pad.pose.as_ref() != Some(&pose) || pad.touches != touches;
      if changed {
        pad.pose = Some(pose);
        pad.touches = touches;
        pad.timestamp = yuzuko_core::performance_now_ms();
      }
      Some(changed)
    });
    if changed == Some(true) {
      sync_views(scope, token);
    }
  }
}

fn sync_views(scope: &mut v8::PinScope, token: u64) {
  let (need_pose, drop_pose, touch_count) = STORE.with(|slot| {
    let store = slot.borrow();
    let Some(pad) = store.pads.get(&token) else {
      return (false, false, None);
    };
    let need_pose = pad.pose.is_some() && pad.pose_object.is_none();
    let drop_pose = pad.pose.is_none() && pad.pose_object.is_some();
    let touch_count = (pad.touch_objects.len() != pad.touches.len())
      .then_some(pad.touches.len());
    (need_pose, drop_pose, touch_count)
  });
  let pose_object = need_pose.then(|| {
    let object =
      unsafe { yuzuko_core::op::wrap_instance(scope, GamepadPose { token }) };
    v8::Global::new(scope, object)
  });
  let touch_objects = touch_count.map(|count| {
    let mut objects = Vec::with_capacity(count);
    for index in 0..count {
      let object = unsafe {
        yuzuko_core::op::wrap_instance(
          scope,
          GamepadTouch {
            token,
            index: index as u32,
          },
        )
      };
      objects.push(v8::Global::new(scope, object));
    }
    objects
  });
  STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let Some(pad) = store.pads.get_mut(&token) else {
      return;
    };
    if drop_pose {
      pad.pose_object = None;
    }
    if let Some(object) = pose_object {
      pad.pose_object = Some(object);
    }
    if let Some(objects) = touch_objects {
      pad.touch_objects = objects;
    }
  });
}

fn disconnect_pad(scope: &mut v8::PinScope, token: u64) -> bool {
  preempt_playing(token);
  let exposed = STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let Some(pad) = store.pads.get_mut(&token) else {
      return false;
    };
    if !pad.connected {
      return false;
    }
    pad.connected = false;
    pad.device = None;
    pad.timestamp = yuzuko_core::performance_now_ms();
    pad.exposed
  });
  if !exposed {
    return false;
  }
  fire(scope, "gamepaddisconnected", token);
  STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    if let Some(pad) = store.pads.get(&token) {
      let index = pad.index as usize;
      if store.slots.get(index) == Some(&Some(token)) {
        store.slots[index] = None;
      }
    }
    while store.slots.last() == Some(&None) {
      store.slots.pop();
    }
  });
  true
}

fn refresh_buttons(scope: &mut v8::PinScope, token: u64) {
  let count = STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .map(|pad| pad.readings.len())
      .unwrap_or(0)
  });
  let have = STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .map(|pad| pad.buttons.len())
      .unwrap_or(0)
  });
  if have == count {
    return;
  }
  let mut buttons = Vec::with_capacity(count);
  for index in 0..count {
    let button = unsafe {
      yuzuko_core::op::wrap_instance(
        scope,
        GamepadButton {
          token,
          index: index as u32,
        },
      )
    };
    buttons.push(v8::Global::new(scope, button));
  }
  STORE.with(|slot| {
    if let Some(pad) = slot.borrow_mut().pads.get_mut(&token) {
      pad.buttons = buttons;
    }
  });
}

fn fire(scope: &mut v8::PinScope, type_name: &str, token: u64) {
  let Some(gamepad) = pad_object(scope, token) else {
    return;
  };
  let event = GamepadEvent {
    base: Event::new(type_name, false, false, false, true),
    gamepad: RefCell::new(Some(yuzuko_core::op::traced(scope, gamepad))),
  };
  let object = unsafe { yuzuko_core::op::wrap_instance(scope, event) };
  define_is_trusted(scope, object);
  let global = scope.get_current_context().global(scope);
  let _ = yuzuko_dom::dispatch(scope, global, object);
}

fn token_at(index: i32) -> Option<u64> {
  if index < 0 {
    return None;
  }
  STORE.with(|slot| slot.borrow().slots.get(index as usize).copied().flatten())
}

fn pad_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  token: u64,
) -> Option<v8::Local<'s, v8::Object>> {
  STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .map(|pad| v8::Local::new(scope, &pad.object))
  })
}

pub(crate) fn get_gamepads(scope: &mut v8::PinScope) -> Js {
  let slots = STORE.with(|slot| slot.borrow().slots.clone());
  let array = v8::Array::new(scope, slots.len() as i32);
  for (index, token) in slots.into_iter().enumerate() {
    let value = match token.and_then(|token| pad_object(scope, token)) {
      Some(object) => {
        let value: v8::Local<v8::Value> = object.into();
        value
      }
      None => v8::null(scope).into(),
    };
    yuzuko_core::define_element(scope, array.into(), index as u32, value);
  }
  js_array(scope, array)
}

fn object_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<String> {
  let value =
    object.get(scope, v8::String::new(scope, name).unwrap().into())?;
  if value.is_undefined() || value.is_null() {
    return None;
  }
  value
    .to_string(scope)
    .map(|text| text.to_rust_string_lossy(scope))
}

fn object_index(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<i32, OpError> {
  let Some(value) =
    object.get(scope, v8::String::new(scope, "index").unwrap().into())
  else {
    return Err(OpError::type_("The gamepad index is missing"));
  };
  let Some(number) = value.number_value(scope) else {
    return Err(OpError::type_("The gamepad index is missing"));
  };
  if !number.is_finite() || number < 0.0 {
    return Err(OpError::type_("The gamepad index is invalid"));
  }
  Ok(number as i32)
}

fn object_numbers(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Vec<f64>, OpError> {
  let Some(value) =
    object.get(scope, v8::String::new(scope, name).unwrap().into())
  else {
    return Ok(Vec::new());
  };
  if value.is_undefined() || value.is_null() {
    return Ok(Vec::new());
  }
  let Ok(list) = v8::Local::<v8::Array>::try_from(value) else {
    return Err(OpError::type_(format!("The {name} value is not an array")));
  };
  let mut numbers = Vec::with_capacity(list.length() as usize);
  for index in 0..list.length() {
    let Some(item) = list.get_index(scope, index) else {
      numbers.push(0.0);
      continue;
    };
    numbers.push(item.number_value(scope).unwrap_or(0.0));
  }
  Ok(numbers)
}

fn object_buttons(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Vec<ButtonReading>, OpError> {
  let Some(value) =
    object.get(scope, v8::String::new(scope, name).unwrap().into())
  else {
    return Ok(Vec::new());
  };
  if value.is_undefined() || value.is_null() {
    return Ok(Vec::new());
  }
  let Ok(list) = v8::Local::<v8::Array>::try_from(value) else {
    return Err(OpError::type_(format!("The {name} value is not an array")));
  };
  let mut readings = Vec::with_capacity(list.length() as usize);
  for index in 0..list.length() {
    let Some(item) = list.get_index(scope, index) else {
      readings.push(ButtonReading {
        pressed: false,
        touched: false,
        value: 0.0,
      });
      continue;
    };
    if item.is_number() {
      let number = item.number_value(scope).unwrap_or(0.0);
      let pressed = number > 0.0;
      readings.push(ButtonReading {
        pressed,
        touched: pressed,
        value: number,
      });
      continue;
    }
    let Ok(record) = v8::Local::<v8::Object>::try_from(item) else {
      return Err(OpError::type_("A gamepad button must be an object"));
    };
    let value = object_numbers_one(scope, record);
    let pressed = object_flag(scope, record, "pressed").unwrap_or(value > 0.0);
    let touched =
      object_flag(scope, record, "touched").unwrap_or(pressed || value > 0.0);
    readings.push(ButtonReading {
      pressed,
      touched,
      value,
    });
  }
  Ok(readings)
}

fn object_numbers_one(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> f64 {
  object
    .get(scope, v8::String::new(scope, "value").unwrap().into())
    .and_then(|value| value.number_value(scope))
    .unwrap_or(0.0)
}

fn object_flag(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Option<bool> {
  let value =
    object.get(scope, v8::String::new(scope, name).unwrap().into())?;
  if value.is_undefined() {
    return None;
  }
  Some(value.boolean_value(scope))
}

enum Field<T> {
  Absent,
  Clear,
  Value(T),
}

fn named<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Option<v8::Local<'s, v8::Value>> {
  object.get(scope, v8::String::new(scope, name).unwrap().into())
}

fn hand_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Field<String>, OpError> {
  let Some(value) = named(scope, object, "hand") else {
    return Ok(Field::Absent);
  };
  if value.is_undefined() {
    return Ok(Field::Absent);
  }
  if !value.is_string() {
    return Err(OpError::type_("The gamepad hand is invalid"));
  }
  let Some(text) = value.to_string(scope) else {
    return Err(OpError::type_("The gamepad hand is invalid"));
  };
  let text = text.to_rust_string_lossy(scope);
  match text.as_str() {
    "" | "left" | "right" => Ok(Field::Value(text)),
    _ => Err(OpError::type_("The gamepad hand is invalid")),
  }
}

fn pose_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Field<sense::Pose>, OpError> {
  let Some(value) = named(scope, object, "pose") else {
    return Ok(Field::Absent);
  };
  if value.is_undefined() {
    return Ok(Field::Absent);
  }
  if value.is_null() {
    return Ok(Field::Clear);
  }
  if !value.is_object() || value.is_array() {
    return Err(OpError::type_("The gamepad pose is invalid"));
  }
  let Ok(record) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_("The gamepad pose is invalid"));
  };
  Ok(Field::Value(parse_pose(scope, record)?))
}

fn parse_pose(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<sense::Pose, OpError> {
  let orientation =
    vector_field(scope, object, "orientation", "The gamepad pose is invalid")?;
  let position =
    vector_field(scope, object, "position", "The gamepad pose is invalid")?;
  let angular_velocity = vector_field(
    scope,
    object,
    "angularVelocity",
    "The gamepad pose is invalid",
  )?;
  let linear_velocity = vector_field(
    scope,
    object,
    "linearVelocity",
    "The gamepad pose is invalid",
  )?;
  let angular_acceleration = vector_field(
    scope,
    object,
    "angularAcceleration",
    "The gamepad pose is invalid",
  )?;
  let linear_acceleration = vector_field(
    scope,
    object,
    "linearAcceleration",
    "The gamepad pose is invalid",
  )?;
  Ok(sense::Pose {
    has_orientation: object_flag(scope, object, "hasOrientation")
      .unwrap_or(orientation.is_some()),
    has_position: object_flag(scope, object, "hasPosition")
      .unwrap_or(position.is_some()),
    orientation,
    position,
    angular_velocity,
    linear_velocity,
    angular_acceleration,
    linear_acceleration,
  })
}

fn touches_field(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Field<Vec<sense::Touch>>, OpError> {
  let Some(value) = named(scope, object, "touches") else {
    return Ok(Field::Absent);
  };
  if value.is_undefined() {
    return Ok(Field::Absent);
  }
  if value.is_null() {
    return Ok(Field::Clear);
  }
  let Ok(list) = v8::Local::<v8::Array>::try_from(value) else {
    return Err(OpError::type_("The gamepad touch is invalid"));
  };
  if list.length() == 0 {
    return Ok(Field::Clear);
  }
  let mut touches = Vec::with_capacity(list.length() as usize);
  for index in 0..list.length() {
    let Some(item) = list.get_index(scope, index) else {
      return Err(OpError::type_("The gamepad touch is invalid"));
    };
    if !item.is_object() || item.is_array() {
      return Err(OpError::type_("The gamepad touch is invalid"));
    }
    let Ok(record) = v8::Local::<v8::Object>::try_from(item) else {
      return Err(OpError::type_("The gamepad touch is invalid"));
    };
    touches.push(parse_touch(scope, record)?);
  }
  Ok(Field::Value(touches))
}

fn parse_touch(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<sense::Touch, OpError> {
  let touch_id =
    whole_number(scope, object, "touchId", "The gamepad touch is invalid")?
      .unwrap_or(0);
  let surface_id =
    whole_number(scope, object, "surfaceId", "The gamepad touch is invalid")?
      .unwrap_or(0);
  let position =
    vector_field(scope, object, "position", "The gamepad touch is invalid")?;
  let Some([x, y]) = position else {
    return Err(OpError::type_("The gamepad touch is invalid"));
  };
  let surface =
    vector_field(scope, object, "surface", "The gamepad touch is invalid")?;
  let (width, height, has_surface) = match surface {
    Some([width, height]) => (width, height, true),
    None => (0.0, 0.0, false),
  };
  Ok(sense::Touch {
    touch_id,
    surface_id,
    x,
    y,
    width,
    height,
    has_surface,
  })
}

fn vector_field<const N: usize>(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  message: &'static str,
) -> Result<Option<[f32; N]>, OpError> {
  let Some(value) = named(scope, object, name) else {
    return Ok(None);
  };
  if value.is_undefined() || value.is_null() {
    return Ok(None);
  }
  let Ok(list) = v8::Local::<v8::Array>::try_from(value) else {
    return Err(OpError::type_(message));
  };
  if list.length() != N as u32 {
    return Err(OpError::type_(message));
  }
  let mut out = [0.0f32; N];
  for (index, slot) in out.iter_mut().enumerate() {
    let Some(item) = list.get_index(scope, index as u32) else {
      return Err(OpError::type_(message));
    };
    let Some(number) = item.number_value(scope) else {
      return Err(OpError::type_(message));
    };
    if !number.is_finite() {
      return Err(OpError::type_(message));
    }
    *slot = number as f32;
  }
  Ok(Some(out))
}

fn whole_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
  message: &'static str,
) -> Result<Option<u32>, OpError> {
  let Some(value) = named(scope, object, name) else {
    return Ok(None);
  };
  if value.is_undefined() || value.is_null() {
    return Ok(None);
  }
  let Some(number) = value.number_value(scope) else {
    return Err(OpError::type_(message));
  };
  if !number.is_finite() || number < 0.0 || number > f64::from(u32::MAX) {
    return Err(OpError::type_(message));
  }
  Ok(Some(number.trunc() as u32))
}

fn frozen_strings<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  values: &[&str],
) -> v8::Local<'s, v8::Array> {
  let array = v8::Array::new(scope, values.len() as i32);
  for (index, value) in values.iter().enumerate() {
    let text = v8::String::new(scope, value).unwrap();
    yuzuko_core::define_element(scope, array.into(), index as u32, text.into());
  }
  array.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  array
}

fn effect_names(
  scope: &mut v8::PinScope,
  dual_rumble: bool,
  trigger_rumble: bool,
) -> v8::Global<v8::Value> {
  let names: &[&str] = match (dual_rumble, trigger_rumble) {
    (true, true) => &["dual-rumble", "trigger-rumble"],
    (true, false) => &["dual-rumble"],
    (false, true) => &["trigger-rumble"],
    (false, false) => &[],
  };
  let array = frozen_strings(scope, names);
  let value: v8::Local<v8::Value> = array.into();
  v8::Global::new(scope, value)
}

fn frozen_numbers<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  values: &[f64],
) -> v8::Local<'s, v8::Array> {
  let array = v8::Array::new(scope, values.len() as i32);
  for (index, value) in values.iter().enumerate() {
    let number = v8::Number::new(scope, *value);
    yuzuko_core::define_element(
      scope,
      array.into(),
      index as u32,
      number.into(),
    );
  }
  array.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  array
}

fn frozen_objects<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  values: &[v8::Global<v8::Object>],
) -> v8::Local<'s, v8::Array> {
  let array = v8::Array::new(scope, values.len() as i32);
  for (index, value) in values.iter().enumerate() {
    let object = v8::Local::new(scope, value);
    yuzuko_core::define_element(
      scope,
      array.into(),
      index as u32,
      object.into(),
    );
  }
  array.set_integrity_level(scope, v8::IntegrityLevel::Frozen);
  array
}

fn js_array(scope: &mut v8::PinScope, array: v8::Local<v8::Array>) -> Js {
  let value: v8::Local<v8::Value> = array.into();
  Js(v8::Global::new(scope, value))
}

fn js_null(scope: &mut v8::PinScope) -> Js {
  let value: v8::Local<v8::Value> = v8::null(scope).into();
  Js(v8::Global::new(scope, value))
}

fn resolve_text(scope: &mut v8::PinScope, text: &str) -> Js {
  let resolver = v8::PromiseResolver::new(scope).unwrap();
  let promise = resolver.get_promise(scope);
  let text = v8::String::new(scope, text).unwrap();
  resolver.resolve(scope, text.into());
  let promise: v8::Local<v8::Value> = promise.into();
  Js(v8::Global::new(scope, promise))
}

fn pad_connected(token: u64) -> bool {
  STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .is_some_and(|pad| pad.connected)
  })
}

pub struct Gamepad {
  token: u64,
}

unsafe impl v8::cppgc::GarbageCollected for Gamepad {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"Gamepad"
  }
}

#[op]
impl Gamepad {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn id(&self) -> String {
    STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.id.clone())
        .unwrap_or_default()
    })
  }

  #[getter]
  fn index(&self) -> i32 {
    STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.index)
        .unwrap_or(0)
    })
  }

  #[getter]
  fn connected(&self) -> bool {
    pad_connected(self.token)
  }

  #[getter]
  fn timestamp(&self) -> f64 {
    STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.timestamp)
        .unwrap_or(0.0)
    })
  }

  #[getter]
  fn mapping(&self) -> String {
    STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.mapping.clone())
        .unwrap_or_default()
    })
  }

  #[getter]
  fn axes(&self, scope: &mut v8::PinScope) -> Js {
    let axes = STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.axes.clone())
        .unwrap_or_default()
    });
    let array = frozen_numbers(scope, &axes);
    js_array(scope, array)
  }

  #[getter]
  fn buttons(&self, scope: &mut v8::PinScope) -> Js {
    let buttons = STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.buttons.clone())
        .unwrap_or_default()
    });
    let array = frozen_objects(scope, &buttons);
    js_array(scope, array)
  }

  #[getter]
  fn touches(&self, scope: &mut v8::PinScope) -> Js {
    let touches = STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.touch_objects.clone())
        .unwrap_or_default()
    });
    let array = frozen_objects(scope, &touches);
    js_array(scope, array)
  }

  #[getter]
  fn vibration_actuator(&self, scope: &mut v8::PinScope) -> Js {
    let actuator = STORE.with(|slot| {
      slot.borrow().pads.get(&self.token).and_then(|pad| {
        pad
          .actuator
          .as_ref()
          .map(|actuator| v8::Local::new(scope, actuator))
      })
    });
    match actuator {
      Some(actuator) => js_object(scope, actuator),
      None => js_null(scope),
    }
  }

  #[getter]
  fn hand(&self) -> String {
    STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.hand.clone())
        .unwrap_or_default()
    })
  }

  #[getter]
  fn haptic_actuators(&self, scope: &mut v8::PinScope) -> Js {
    let actuator = STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .and_then(|pad| pad.actuator.clone())
    });
    let values = actuator.into_iter().collect::<Vec<_>>();
    let array = frozen_objects(scope, &values);
    js_array(scope, array)
  }

  #[getter]
  fn pose(&self, scope: &mut v8::PinScope) -> Js {
    let pose = STORE.with(|slot| {
      slot.borrow().pads.get(&self.token).and_then(|pad| {
        pad.pose?;
        pad
          .pose_object
          .as_ref()
          .map(|object| v8::Local::new(scope, object))
      })
    });
    match pose {
      Some(pose) => js_object(scope, pose),
      None => js_null(scope),
    }
  }
}

pub struct GamepadButton {
  token: u64,
  index: u32,
}

unsafe impl v8::cppgc::GarbageCollected for GamepadButton {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GamepadButton"
  }
}

#[op]
impl GamepadButton {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn pressed(&self) -> bool {
    reading(self.token, self.index).is_some_and(|reading| reading.pressed)
  }

  #[getter]
  fn touched(&self) -> bool {
    reading(self.token, self.index).is_some_and(|reading| reading.touched)
  }

  #[getter]
  fn value(&self) -> f64 {
    reading(self.token, self.index)
      .map(|reading| reading.value)
      .unwrap_or(0.0)
  }
}

fn reading(token: u64, index: u32) -> Option<ButtonReading> {
  STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .and_then(|pad| pad.readings.get(index as usize).copied())
  })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EffectKind {
  Dual,
  Trigger,
}

struct EffectParams {
  delay_ms: u64,
  duration_ms: u64,
  strong: f64,
  weak: f64,
  left_trigger: f64,
  right_trigger: f64,
}

fn disconnected(scope: &mut v8::PinScope) -> Js {
  reject(scope, "InvalidStateError", "The gamepad is disconnected")
}

fn open_promise(
  scope: &mut v8::PinScope,
) -> (v8::Global<v8::PromiseResolver>, Js) {
  let resolver = v8::PromiseResolver::new(scope).unwrap();
  let promise = resolver.get_promise(scope);
  let resolver = v8::Global::new(scope, resolver);
  let promise: v8::Local<v8::Value> = promise.into();
  (resolver, Js(v8::Global::new(scope, promise)))
}

fn resolve_resolver(
  scope: &mut v8::PinScope,
  resolver: v8::Global<v8::PromiseResolver>,
  text: &str,
) {
  let resolver = v8::Local::new(scope, resolver);
  let text = v8::String::new(scope, text).unwrap();
  resolver.resolve(scope, text.into());
}

fn reject_resolver(
  scope: &mut v8::PinScope,
  resolver: v8::Global<v8::PromiseResolver>,
  name: &str,
  message: &str,
) {
  let resolver = v8::Local::new(scope, resolver);
  let error = yuzuko_core::op::new_dom_exception(scope, name, message)
    .map(v8::Local::<v8::Value>::from)
    .unwrap_or_else(|| {
      let message = v8::String::new(scope, message).unwrap();
      v8::Exception::type_error(scope, message)
    });
  resolver.reject(scope, error);
}

/// WebIDL `unsigned long long`, then the 5 second cap.
///
/// A negative value wraps to a huge unsigned integer, which the cap clamps.
fn effect_millis(number: f64) -> Result<u64, ()> {
  if !number.is_finite() {
    return Err(());
  }
  let trunc = number.trunc();
  if trunc < 0.0 || trunc >= MAX_EFFECT_MS as f64 {
    return Ok(MAX_EFFECT_MS);
  }
  Ok(trunc as u64)
}

fn clamp_effect(start_delay: u64, duration: u64) -> (u64, u64) {
  let start_delay = start_delay.min(MAX_EFFECT_MS);
  let duration = duration.min(MAX_EFFECT_MS - start_delay);
  (start_delay, duration)
}

fn unit_interval(number: f64) -> Result<f64, ()> {
  if number.is_finite() && (0.0..=1.0).contains(&number) {
    Ok(number)
  } else {
    Err(())
  }
}

fn motor_magnitude(value: f64) -> u16 {
  let scaled = (value * 65535.0).round();
  if scaled <= 0.0 {
    0
  } else if scaled >= 65535.0 {
    65535
  } else {
    scaled as u16
  }
}

fn effect_kind(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<EffectKind, ()> {
  let text = {
    v8::tc_scope!(let tc, scope);
    match value.to_string(tc) {
      Some(text) => Ok(text.to_rust_string_lossy(tc)),
      None => Err(()),
    }
  }?;
  match text.as_str() {
    "dual-rumble" => Ok(EffectKind::Dual),
    "trigger-rumble" => Ok(EffectKind::Trigger),
    _ => Err(()),
  }
}

fn effect_parameters(
  scope: &mut v8::PinScope,
  kind: EffectKind,
  params: Option<v8::Local<v8::Value>>,
) -> Result<EffectParams, ()> {
  let Some(value) = params.filter(|value| !value.is_null_or_undefined()) else {
    return Ok(EffectParams {
      delay_ms: 0,
      duration_ms: 0,
      strong: 0.0,
      weak: 0.0,
      left_trigger: 0.0,
      right_trigger: 0.0,
    });
  };
  let Ok(object) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(());
  };
  let duration_ms = dictionary_millis(scope, object, "duration")?.unwrap_or(0);
  let delay_ms = dictionary_millis(scope, object, "startDelay")?.unwrap_or(0);
  let strong =
    dictionary_unit(scope, object, "strongMagnitude")?.unwrap_or(0.0);
  let weak = dictionary_unit(scope, object, "weakMagnitude")?.unwrap_or(0.0);
  let (left_trigger, right_trigger) = if kind == EffectKind::Trigger {
    (
      dictionary_unit(scope, object, "leftTrigger")?.unwrap_or(0.0),
      dictionary_unit(scope, object, "rightTrigger")?.unwrap_or(0.0),
    )
  } else {
    (0.0, 0.0)
  };
  Ok(EffectParams {
    delay_ms,
    duration_ms,
    strong,
    weak,
    left_trigger,
    right_trigger,
  })
}

fn dictionary_millis(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<u64>, ()> {
  match dictionary_number(scope, object, name)? {
    Some(number) => effect_millis(number).map(Some),
    None => Ok(None),
  }
}

fn dictionary_unit(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<f64>, ()> {
  match dictionary_number(scope, object, name)? {
    Some(number) => unit_interval(number).map(Some),
    None => Ok(None),
  }
}

fn dictionary_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<f64>, ()> {
  v8::tc_scope!(let tc, scope);
  let Some(key) = v8::String::new(tc, name) else {
    return Err(());
  };
  match object.get(tc, key.into()) {
    None => Err(()),
    Some(value) if value.is_undefined() => Ok(None),
    Some(value) => match value.number_value(tc) {
      Some(number) => Ok(Some(number)),
      None => Err(()),
    },
  }
}

fn effect_supported(token: u64, kind: EffectKind) -> bool {
  STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .is_some_and(|pad| match kind {
        EffectKind::Dual => pad.dual_rumble,
        EffectKind::Trigger => pad.trigger_rumble,
      })
  })
}

fn start_effect(
  scope: &mut v8::PinScope,
  token: u64,
  kind: EffectKind,
  params: EffectParams,
) -> Js {
  if !pad_connected(token) {
    return disconnected(scope);
  }
  preempt_playing(token);
  if !effect_supported(token, kind) {
    return reject(
      scope,
      "NotSupportedError",
      "The haptic effect is not supported",
    );
  }
  let (delay_ms, duration_ms) =
    clamp_effect(params.delay_ms, params.duration_ms);
  let (resolver, promise) = open_promise(scope);
  let uploaded = match kind {
    EffectKind::Dual => start_motors(
      token,
      motor_magnitude(params.strong),
      motor_magnitude(params.weak),
      delay_ms as u32,
      duration_ms as u32,
    ),
    EffectKind::Trigger => start_triggers(
      token,
      params.left_trigger,
      params.right_trigger,
      duration_ms as u32,
    ),
  };
  let motor = match uploaded {
    Ok(motor) => motor,
    Err(()) => {
      reject_resolver(
        scope,
        resolver,
        "NotSupportedError",
        "The haptic effect is not supported",
      );
      return promise;
    }
  };
  let Some(generation) = next_generation(token) else {
    if let Some(Motor::Gilrs(effect)) = motor {
      let _ = effect.stop();
    }
    reject_resolver(
      scope,
      resolver,
      "InvalidStateError",
      "The gamepad is disconnected",
    );
    return promise;
  };
  let timer = yuzuko_core::schedule_host(
    Duration::from_millis(delay_ms + duration_ms),
    move |scope| complete_playing(scope, token, generation),
  );
  if !store_playing(token, generation, resolver.clone(), timer, motor) {
    yuzuko_core::cancel_host(timer);
    reject_resolver(
      scope,
      resolver,
      "InvalidStateError",
      "The gamepad is disconnected",
    );
  }
  promise
}

fn next_generation(token: u64) -> Option<u64> {
  STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let pad = store.pads.get_mut(&token)?;
    pad.play_seq = pad.play_seq.wrapping_add(1);
    Some(pad.play_seq)
  })
}

fn store_playing(
  token: u64,
  generation: u64,
  resolver: v8::Global<v8::PromiseResolver>,
  timer: i32,
  motor: Option<Motor>,
) -> bool {
  STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let Some(pad) = store.pads.get_mut(&token) else {
      if let Some(Motor::Gilrs(effect)) = motor {
        let _ = effect.stop();
      }
      return false;
    };
    pad.playing = Some(Playing {
      generation,
      resolver,
      timer,
    });
    pad.motor = motor;
    true
  })
}

fn complete_playing(scope: &mut v8::PinScope, token: u64, generation: u64) {
  let taken = STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let pad = store.pads.get_mut(&token)?;
    if pad
      .playing
      .as_ref()
      .is_none_or(|playing| playing.generation != generation)
    {
      return None;
    }
    let playing = pad.playing.take()?;
    stop_motor(pad);
    Some(playing.resolver)
  });
  let Some(resolver) = taken else {
    return;
  };
  resolve_resolver(scope, resolver, "complete");
}

fn preempt_playing(token: u64) {
  let Some((resolver, timer)) = take_playing(token) else {
    return;
  };
  yuzuko_core::cancel_host(timer);
  yuzuko_core::enqueue(move |scope| {
    resolve_resolver(scope, resolver, "preempted");
  });
}

fn take_playing(token: u64) -> Option<(v8::Global<v8::PromiseResolver>, i32)> {
  STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let pad = store.pads.get_mut(&token)?;
    let playing = pad.playing.take()?;
    stop_motor(pad);
    Some((playing.resolver, playing.timer))
  })
}

fn stop_motor(pad: &mut Pad) {
  match pad.motor.take() {
    Some(Motor::Gilrs(effect)) => {
      let _ = effect.stop();
    }
    Some(Motor::Trigger) => {
      let Some(device) = pad.device.as_mut() else {
        return;
      };
      let seq = device.next_seq();
      let report = sense::trigger_report(device.bus(), 0.0, 0.0, seq);
      let _ = device.write_report(&report);
    }
    None => {}
  }
}

/// A missing device is a test pad: the promise still settles, and no report
/// is written. Trigger magnitudes stay off the dual-rumble motors.
fn start_triggers(
  token: u64,
  left: f64,
  right: f64,
  duration_ms: u32,
) -> Result<Option<Motor>, ()> {
  if duration_ms == 0 || (left == 0.0 && right == 0.0) {
    return Ok(None);
  }
  enum Wrote {
    Missing,
    Idle,
    Sent,
    Failed,
  }
  let wrote = STORE.with(|slot| {
    let mut store = slot.borrow_mut();
    let Some(pad) = store.pads.get_mut(&token) else {
      return Wrote::Missing;
    };
    let Some(device) = pad.device.as_mut() else {
      return Wrote::Idle;
    };
    let seq = device.next_seq();
    let bus = device.bus();
    let report = sense::trigger_report(bus, left as f32, right as f32, seq);
    if device.write_report(&report) {
      Wrote::Sent
    } else {
      Wrote::Failed
    }
  });
  match wrote {
    Wrote::Missing | Wrote::Failed => Err(()),
    Wrote::Idle => Ok(None),
    Wrote::Sent => Ok(Some(Motor::Trigger)),
  }
}

/// `EffectBuilder` repeats forever unless `Repeat::For` is set. A
/// `play_for` of zero ticks also makes gilrs divide by zero, so a silent
/// effect stays on the host timer.
fn start_motors(
  token: u64,
  strong: u16,
  weak: u16,
  delay_ms: u32,
  duration_ms: u32,
) -> Result<Option<Motor>, ()> {
  if duration_ms == 0 || (strong == 0 && weak == 0) {
    return Ok(None);
  }
  let gid = STORE
    .with(|slot| slot.borrow().pads.get(&token).and_then(|pad| pad.gilrs_id));
  let Some(gid) = gid else {
    return Ok(None);
  };
  DEVICES.with(|slot| {
    let mut devices = slot.borrow_mut();
    let Some(gilrs) = devices.gilrs.as_deref_mut() else {
      return Err(());
    };
    let replay = Replay {
      after: Ticks::from_ms(delay_ms),
      play_for: Ticks::from_ms(duration_ms),
      with_delay: Ticks::from_ms(0),
    };
    if replay.play_for == Ticks::from_ms(0) {
      return Ok(None);
    }
    let span = replay.after + replay.play_for;
    let mut builder = EffectBuilder::new();
    let effect = builder
      .repeat(Repeat::For(span))
      .gamepads(&[gid])
      .add_effect(BaseEffect {
        kind: BaseEffectType::Strong { magnitude: strong },
        scheduling: replay,
        envelope: Default::default(),
      })
      .add_effect(BaseEffect {
        kind: BaseEffectType::Weak { magnitude: weak },
        scheduling: replay,
        envelope: Default::default(),
      })
      .finish(gilrs)
      .map_err(|_| ())?;
    effect.play().map_err(|_| ())?;
    Ok(Some(Motor::Gilrs(Box::new(effect))))
  })
}

pub struct GamepadHapticActuator {
  token: u64,
}

unsafe impl v8::cppgc::GarbageCollected for GamepadHapticActuator {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GamepadHapticActuator"
  }
}

#[op]
impl GamepadHapticActuator {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn effects(&self, scope: &mut v8::PinScope) -> Js {
    let effects = STORE.with(|slot| {
      slot
        .borrow()
        .pads
        .get(&self.token)
        .map(|pad| pad.effect_list.clone())
    });
    match effects {
      Some(effects) => Js(effects),
      None => {
        let array = frozen_strings(scope, &[]);
        js_array(scope, array)
      }
    }
  }

  #[promise]
  fn play_effect(
    &self,
    scope: &mut v8::PinScope,
    effect_type: v8::Local<v8::Value>,
    params: Option<v8::Local<v8::Value>>,
  ) -> Js {
    if !pad_connected(self.token) {
      return disconnected(scope);
    }
    let kind = match effect_kind(scope, effect_type) {
      Ok(kind) => kind,
      Err(()) => {
        return reject(scope, "TypeError", "The haptic effect type is invalid");
      }
    };
    let params = match effect_parameters(scope, kind, params) {
      Ok(params) => params,
      Err(()) => {
        return reject(
          scope,
          "TypeError",
          "The haptic effect parameters are invalid",
        );
      }
    };
    start_effect(scope, self.token, kind, params)
  }

  #[promise]
  fn reset(&self, scope: &mut v8::PinScope) -> Js {
    if !pad_connected(self.token) {
      return disconnected(scope);
    }
    preempt_playing(self.token);
    resolve_text(scope, "complete")
  }
}

pub struct GamepadPose {
  token: u64,
}

unsafe impl v8::cppgc::GarbageCollected for GamepadPose {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GamepadPose"
  }
}

#[op]
impl GamepadPose {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn has_orientation(&self) -> bool {
    pose_sample(self.token).is_some_and(|pose| pose.has_orientation)
  }

  #[getter]
  fn has_position(&self) -> bool {
    pose_sample(self.token).is_some_and(|pose| pose.has_position)
  }

  #[getter]
  fn position(&self, scope: &mut v8::PinScope) -> Js {
    js_vec3(
      scope,
      pose_sample(self.token).and_then(|pose| pose.position),
    )
  }

  #[getter]
  fn linear_velocity(&self, scope: &mut v8::PinScope) -> Js {
    js_vec3(
      scope,
      pose_sample(self.token).and_then(|pose| pose.linear_velocity),
    )
  }

  #[getter]
  fn linear_acceleration(&self, scope: &mut v8::PinScope) -> Js {
    js_vec3(
      scope,
      pose_sample(self.token).and_then(|pose| pose.linear_acceleration),
    )
  }

  #[getter]
  fn orientation(&self, scope: &mut v8::PinScope) -> Js {
    match pose_sample(self.token).and_then(|pose| pose.orientation) {
      Some(values) => js_f32(scope, &values),
      None => js_null(scope),
    }
  }

  #[getter]
  fn angular_velocity(&self, scope: &mut v8::PinScope) -> Js {
    js_vec3(
      scope,
      pose_sample(self.token).and_then(|pose| pose.angular_velocity),
    )
  }

  #[getter]
  fn angular_acceleration(&self, scope: &mut v8::PinScope) -> Js {
    js_vec3(
      scope,
      pose_sample(self.token).and_then(|pose| pose.angular_acceleration),
    )
  }
}

fn pose_sample(token: u64) -> Option<sense::Pose> {
  STORE.with(|slot| slot.borrow().pads.get(&token).and_then(|pad| pad.pose))
}

fn js_vec3(scope: &mut v8::PinScope, values: Option<[f32; 3]>) -> Js {
  match values {
    Some(values) => js_f32(scope, &values),
    None => js_null(scope),
  }
}

fn js_f32(scope: &mut v8::PinScope, values: &[f32]) -> Js {
  let mut bytes = Vec::with_capacity(values.len() * 4);
  for value in values {
    bytes.extend_from_slice(&value.to_le_bytes());
  }
  match yuzuko_core::float32_array(scope, bytes) {
    Some(array) => {
      let value: v8::Local<v8::Value> = array.into();
      Js(v8::Global::new(scope, value))
    }
    None => js_null(scope),
  }
}

pub struct GamepadTouch {
  token: u64,
  index: u32,
}

unsafe impl v8::cppgc::GarbageCollected for GamepadTouch {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GamepadTouch"
  }
}

#[op]
impl GamepadTouch {
  #[constructor]
  fn new() -> Result<Self, OpError> {
    Err(OpError::type_("Illegal constructor"))
  }

  #[getter]
  fn touch_id(&self) -> u32 {
    touch_at(self.token, self.index)
      .map(|touch| touch.touch_id)
      .unwrap_or(0)
  }

  #[getter]
  fn surface_id(&self) -> u32 {
    touch_at(self.token, self.index)
      .map(|touch| touch.surface_id)
      .unwrap_or(0)
  }

  #[getter]
  fn position(&self, scope: &mut v8::PinScope) -> Js {
    match touch_at(self.token, self.index) {
      Some(touch) => js_f32(scope, &[touch.x, touch.y]),
      None => js_f32(scope, &[0.0, 0.0]),
    }
  }

  #[getter]
  fn surface_dimensions(&self, scope: &mut v8::PinScope) -> Js {
    let Some(touch) = touch_at(self.token, self.index) else {
      return js_null(scope);
    };
    if !touch.has_surface {
      return js_null(scope);
    }
    let rect = yuzuko_dom::dom_rect_readonly(
      scope,
      0.0,
      0.0,
      f64::from(touch.width),
      f64::from(touch.height),
    );
    js_object(scope, rect)
  }
}

fn touch_at(token: u64, index: u32) -> Option<sense::Touch> {
  STORE.with(|slot| {
    slot
      .borrow()
      .pads
      .get(&token)
      .and_then(|pad| pad.touches.get(index as usize).copied())
  })
}

#[repr(C)]
pub struct GamepadEvent {
  base: Event,
  gamepad: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

unsafe impl v8::cppgc::GarbageCollected for GamepadEvent {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    if let Ok(gamepad) = self.gamepad.try_borrow() {
      visitor.trace(&*gamepad);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"GamepadEvent"
  }
}

#[op(inherit = Event)]
impl GamepadEvent {
  #[constructor]
  #[length(1)]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<Self, OpError> {
    let base = Event::from_args(scope, args, false)?;
    let init = if args.length() > 1 {
      Some(args.get(1))
    } else {
      None
    };
    let gamepad = read_gamepad_init(scope, init)?;
    Ok(Self {
      base,
      gamepad: RefCell::new(gamepad),
    })
  }

  #[construct_hook]
  fn finish(&self, scope: &mut v8::PinScope, object: v8::Local<v8::Object>) {
    let _ = self;
    define_is_trusted(scope, object);
  }

  #[getter]
  fn gamepad(&self, scope: &mut v8::PinScope) -> Js {
    let gamepad = self
      .gamepad
      .borrow()
      .as_ref()
      .and_then(|reference| yuzuko_core::op::traced_local(scope, reference));
    match gamepad {
      Some(gamepad) => js_object(scope, gamepad),
      None => js_null(scope),
    }
  }
}

fn read_gamepad_init(
  scope: &mut v8::PinScope,
  init: Option<v8::Local<v8::Value>>,
) -> Result<Option<v8::TracedReference<v8::Object>>, OpError> {
  let Some(init) = init.filter(|value| value.is_object()) else {
    return Ok(None);
  };
  let Ok(object) = v8::Local::<v8::Object>::try_from(init) else {
    return Ok(None);
  };
  let Some(value) =
    object.get(scope, v8::String::new(scope, "gamepad").unwrap().into())
  else {
    return Err(OpError::type_("GamepadEvent init is invalid"));
  };
  if value.is_undefined() || value.is_null() {
    return Ok(None);
  }
  let Ok(gamepad) = v8::Local::<v8::Object>::try_from(value) else {
    return Err(OpError::type_("GamepadEvent requires a Gamepad"));
  };
  if unsafe { yuzuko_core::op::host_ref::<Gamepad>(scope, gamepad) }.is_none() {
    return Err(OpError::type_("GamepadEvent requires a Gamepad"));
  }
  Ok(Some(yuzuko_core::op::traced(scope, gamepad)))
}

#[cfg(test)]
mod tests {
  use super::{MAX_EFFECT_MS, clamp_effect, effect_millis, motor_magnitude};

  #[test]
  fn effect_time_truncates_and_caps_the_total() {
    assert_eq!(effect_millis(10.9), Ok(10));
    assert_eq!(effect_millis(0.0), Ok(0));
    assert_eq!(effect_millis(-1.0), Ok(MAX_EFFECT_MS));
    assert_eq!(effect_millis(6_000.0), Ok(MAX_EFFECT_MS));
    assert!(effect_millis(f64::NAN).is_err());
    assert!(effect_millis(f64::INFINITY).is_err());
    assert_eq!(clamp_effect(2_000, 4_000), (2_000, 3_000));
    assert_eq!(clamp_effect(5_000, 10), (5_000, 0));
    assert_eq!(motor_magnitude(0.0), 0);
    assert_eq!(motor_magnitude(1.0), 65535);
    assert_eq!(motor_magnitude(0.5), 32768);
  }
}

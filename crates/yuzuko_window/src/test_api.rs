//! `Yuzuko.__test`: input injection, garbage collection, and media-list and
//! accessibility counters. Installed for `yuzuko test` when
//! `YUZUKO_TEST_INPUT=1`. `swapchainPixel` is also installed when
//! `YUZUKO_PRESENT_READBACK=1`.

use yuzuko_core::op::{OpError, OpException, host_ref};

use crate::input;
use crate::input::gamepad;
use crate::surface::Window;
use crate::surface::inbox::{
  self, FilePhase, PointerKind, Raw, RawIme, RawKey, RawPointer, RawWheel,
};

pub fn install(scope: &mut v8::PinScope) {
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  let api = v8::Object::new(scope);
  let inject = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::Function::new(scope, inject)
  });
  let name = v8::String::new(scope, "inject").unwrap();
  api.set(scope, name.into(), inject.into());
  let collect = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::Function::new(scope, collect_garbage)
  });
  let name = v8::String::new(scope, "collectGarbage").unwrap();
  api.set(scope, name.into(), collect.into());
  let count = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::Function::new(scope, media_list_count)
  });
  let name = v8::String::new(scope, "mediaListCount").unwrap();
  api.set(scope, name.into(), count.into());
  let ports = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::Function::new(scope, message_port_count)
  });
  let name = v8::String::new(scope, "messagePortCount").unwrap();
  api.set(scope, name.into(), ports.into());
  #[cfg(feature = "accessibility")]
  {
    let nodes = yuzuko_core::op::even_terminating(scope, |scope| {
      v8::Function::new(scope, accessible_node_count)
    });
    let name = v8::String::new(scope, "accessibleNodeCount").unwrap();
    api.set(scope, name.into(), nodes.into());
    let windows = yuzuko_core::op::even_terminating(scope, |scope| {
      v8::Function::new(scope, accessible_window_count)
    });
    let name = v8::String::new(scope, "accessibleWindowCount").unwrap();
    api.set(scope, name.into(), windows.into());
  }
  gamepad::install_test(scope, api);
  let key = v8::String::new(scope, "__test").unwrap();
  yuzuko.set(scope, key.into(), api.into());
}

/// Adds `swapchainPixel` to `Yuzuko.__test`, creating that object when the
/// test inject API was not installed.
pub fn install_swapchain(scope: &mut v8::PinScope) {
  let yuzuko = yuzuko_core::namespace(scope, "Yuzuko");
  let key = v8::String::new(scope, "__test").unwrap();
  let api = match yuzuko.get(scope, key.into()) {
    Some(existing) if !existing.is_null_or_undefined() => {
      let Ok(object) = v8::Local::<v8::Object>::try_from(existing) else {
        return;
      };
      object
    }
    _ => {
      let api = v8::Object::new(scope);
      yuzuko.set(scope, key.into(), api.into());
      api
    }
  };
  let read = yuzuko_core::op::even_terminating(scope, |scope| {
    v8::Function::new(scope, swapchain_pixel)
  });
  let name = v8::String::new(scope, "swapchainPixel").unwrap();
  api.set(scope, name.into(), read.into());
}

fn swapchain_pixel(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    OpException::throw(OpError::type_("The window is invalid"), scope);
    return;
  };
  let Some(window) = (unsafe { host_ref::<Window>(scope, object) }) else {
    OpException::throw(OpError::type_("The window is invalid"), scope);
    return;
  };
  let Some(pixel) = crate::native::swapchain_pixel(window.get().id()) else {
    ret.set_null();
    return;
  };
  let Some(array) = yuzuko_core::uint8_array(scope, pixel.to_vec()) else {
    ret.set_null();
    return;
  };
  ret.set(array.into());
}

/// A full collection of the V8 and cppgc heaps.
fn collect_garbage(
  scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  _ret: v8::ReturnValue,
) {
  scope.low_memory_notification();
}

/// `MessagePort` objects this realm still tracks.
fn message_port_count(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let count =
    u32::try_from(yuzuko_dom::message_port_count()).unwrap_or(u32::MAX);
  ret.set_uint32(count);
}

/// The `MediaQueryList`s `window` still holds and that are still alive.
fn media_list_count(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    OpException::throw(OpError::type_("The window is invalid"), scope);
    return;
  };
  let Some(window) = (unsafe { host_ref::<Window>(scope, object) }) else {
    OpException::throw(OpError::type_("The window is invalid"), scope);
    return;
  };
  let count = {
    let lists = window.get().media_lists().borrow();
    lists
      .iter()
      .filter(|list| crate::media::list_local(scope, list.id).is_some())
      .count()
  };
  ret.set_uint32(count as u32);
}

#[cfg(feature = "accessibility")]
fn accessible_node_count(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let count = u32::try_from(crate::a11y::weak_count()).unwrap_or(u32::MAX);
  ret.set_uint32(count);
}

#[cfg(feature = "accessibility")]
fn accessible_window_count(
  _scope: &mut v8::PinScope,
  _args: v8::FunctionCallbackArguments,
  mut ret: v8::ReturnValue,
) {
  let count = u32::try_from(crate::a11y::window_records()).unwrap_or(u32::MAX);
  ret.set_uint32(count);
}

fn inject(
  scope: &mut v8::PinScope,
  args: v8::FunctionCallbackArguments,
  mut _ret: v8::ReturnValue,
) {
  if let Err(error) = inject_events(scope, &args) {
    OpException::throw(error, scope);
  }
}

fn inject_events(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<(), OpError> {
  let Ok(object) = v8::Local::<v8::Object>::try_from(args.get(0)) else {
    return Err(OpError::type_("inject requires a Window"));
  };
  let Some(host) = (unsafe { host_ref::<Window>(scope, object) }) else {
    return Err(OpError::type_("inject requires a Window"));
  };
  let id = host.get().id();
  if !inbox::contains(id) {
    return Err(OpError::dom("InvalidStateError", "The surface is closed."));
  }
  let Ok(list) = v8::Local::<v8::Array>::try_from(args.get(1)) else {
    return Err(OpError::type_("inject requires an array of events"));
  };
  for index in 0..list.length() {
    let Some(item) = list.get_index(scope, index) else {
      continue;
    };
    let Ok(record) = v8::Local::<v8::Object>::try_from(item) else {
      return Err(OpError::type_("inject events must be objects"));
    };
    if prop_string(scope, record, "kind")?.as_deref() == Some("trayclick") {
      crate::shell::tray::dispatch_primary_click(scope)?;
      continue;
    }
    if let Some(phase) =
      file_phase(prop_string(scope, record, "kind")?.as_deref())
    {
      for path in read_paths(scope, record)? {
        inbox::push(id, Raw::File { phase, path });
      }
      continue;
    }
    // The injected operating-system leave. It dispatches `dragleave`.
    if prop_string(scope, record, "kind")?.as_deref() == Some("filehovercancel")
    {
      inbox::push(id, Raw::FileCancel);
      continue;
    }
    if prop_string(scope, record, "kind")?.as_deref() == Some("accessible") {
      #[cfg(feature = "accessibility")]
      {
        read_accessible(scope, record)?;
        continue;
      }
      #[cfg(not(feature = "accessibility"))]
      {
        return Err(OpError::type_("unknown inject kind accessible"));
      }
    }
    inbox::push(id, read_event(scope, record)?);
  }
  input::flush(scope, id);
  Ok(())
}

#[cfg(feature = "accessibility")]
fn read_accessible(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<(), OpError> {
  let type_name = prop_string(scope, record, "type")?.unwrap_or_default();
  let kind = match type_name.as_str() {
    "click" => crate::a11y::ActionKind::Click,
    "contextmenu" => crate::a11y::ActionKind::ContextMenu,
    "decrement" => crate::a11y::ActionKind::Decrement,
    "focus" => crate::a11y::ActionKind::Focus,
    "increment" => crate::a11y::ActionKind::Increment,
    "scrollintoview" => crate::a11y::ActionKind::ScrollIntoView,
    "setvalue" => crate::a11y::ActionKind::SetValue,
    _ => return Err(OpError::type_("The value is not a valid token.")),
  };
  let Some(node) = prop(scope, record, "node")? else {
    return Err(OpError::type_("The node must be an AccessibleNode."));
  };
  let id = crate::a11y::node_id(scope, node)?;
  let value = if kind == crate::a11y::ActionKind::SetValue {
    prop_number(scope, record, "value")?
  } else {
    None
  };
  crate::a11y::inject_and_drain(scope, id, kind, value);
  Ok(())
}

fn file_phase(kind: Option<&str>) -> Option<FilePhase> {
  match kind {
    // The injected operating-system drop. It dispatches `drop`.
    Some("filedrop") => Some(FilePhase::Drop),
    // The injected operating-system hover. It dispatches `dragenter`
    // and `dragover`.
    Some("filehover") => Some(FilePhase::Hover),
    _ => None,
  }
}

fn read_paths(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<Vec<String>, OpError> {
  let Some(value) = prop(scope, record, "paths")? else {
    return Err(OpError::type_("A file event requires paths"));
  };
  let Ok(list) = v8::Local::<v8::Array>::try_from(value) else {
    return Err(OpError::type_("A file event requires paths"));
  };
  if list.length() == 0 {
    return Err(OpError::type_("A file event requires paths"));
  }
  let mut paths = Vec::new();
  for index in 0..list.length() {
    let Some(item) = list.get_index(scope, index) else {
      return Err(OpError::type_("A file path must be a string"));
    };
    if !item.is_string() {
      return Err(OpError::type_("A file path must be a string"));
    }
    let text = item.to_rust_string_lossy(scope);
    if text.is_empty() {
      return Err(OpError::type_("A file path must not be empty"));
    }
    let path = crate::util::absolute_path(std::path::PathBuf::from(text));
    if path.is_empty() {
      return Err(OpError::type_("A file path must not be empty"));
    }
    paths.push(path);
  }
  Ok(paths)
}

fn read_event(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<Raw, OpError> {
  let kind = prop_string(scope, record, "kind")?.unwrap_or_default();
  match kind.as_str() {
    "pointer" => Ok(Raw::Pointer(read_pointer(scope, record)?)),
    "key" => Ok(Raw::Key(read_key(scope, record)?)),
    "ime" => Ok(Raw::Ime(read_ime(scope, record)?)),
    "wheel" => Ok(Raw::Wheel(read_wheel(scope, record)?)),
    "focus" => Ok(Raw::Focus),
    "blur" => Ok(Raw::Blur),
    "resize" => Ok(Raw::Resize),
    "visibility" => {
      let state = prop_string(scope, record, "state")?.unwrap_or_default();
      match state.as_str() {
        "visible" => Ok(Raw::Visibility(true)),
        "hidden" => Ok(Raw::Visibility(false)),
        _ => Err(OpError::type_("visibility state must be visible or hidden")),
      }
    }
    "menu" => {
      let Some(action) = prop_string(scope, record, "action")? else {
        return Err(OpError::type_("menu inject requires an action"));
      };
      if !crate::shell::menu::known(&action) {
        return Err(OpError::type_("The menu action is not installed"));
      }
      Ok(Raw::Menu(action))
    }
    other => Err(OpError::type_(format!("unknown inject kind {other}"))),
  }
}

fn read_pointer(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<RawPointer, OpError> {
  let type_name = prop_string(scope, record, "type")?
    .unwrap_or_else(|| "pointermove".to_string());
  let kind = match type_name.as_str() {
    "pointerdown" => PointerKind::Down,
    "pointerup" => PointerKind::Up,
    "pointercancel" => PointerKind::Cancel,
    _ => PointerKind::Move,
  };
  let button = prop_number(scope, record, "button")?
    .map(|value| value as i32)
    .unwrap_or(if kind == PointerKind::Move { -1 } else { 0 });
  let x = prop_number(scope, record, "x")?.unwrap_or(0.0);
  let y = prop_number(scope, record, "y")?.unwrap_or(0.0);
  Ok(RawPointer {
    kind,
    pointer_id: prop_number(scope, record, "pointerId")?
      .map(|value| value as i32)
      .unwrap_or(1),
    pointer_type: prop_string(scope, record, "pointerType")?
      .unwrap_or_else(|| "mouse".to_string()),
    is_primary: prop_bool(scope, record, "isPrimary")?.unwrap_or(true),
    x,
    y,
    screen_x: prop_number(scope, record, "screenX")?.unwrap_or(x),
    screen_y: prop_number(scope, record, "screenY")?.unwrap_or(y),
    button,
    pressure: prop_number(scope, record, "pressure")?,
    movement_x: prop_number(scope, record, "movementX")?,
    movement_y: prop_number(scope, record, "movementY")?,
    ctrl: prop_bool(scope, record, "ctrlKey")?.unwrap_or(false),
    shift: prop_bool(scope, record, "shiftKey")?.unwrap_or(false),
    alt: prop_bool(scope, record, "altKey")?.unwrap_or(false),
    meta: prop_bool(scope, record, "metaKey")?.unwrap_or(false),
    tilt_x: prop_number(scope, record, "tiltX")?.unwrap_or(0.0) as i32,
    tilt_y: prop_number(scope, record, "tiltY")?.unwrap_or(0.0) as i32,
    twist: prop_number(scope, record, "twist")?.unwrap_or(0.0) as i32,
    width: prop_number(scope, record, "width")?.unwrap_or(1.0),
    height: prop_number(scope, record, "height")?.unwrap_or(1.0),
    tangential: prop_number(scope, record, "tangentialPressure")?
      .unwrap_or(0.0),
  })
}

fn read_key(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<RawKey, OpError> {
  let type_name = prop_string(scope, record, "type")?
    .unwrap_or_else(|| "keydown".to_string());
  Ok(RawKey {
    down: type_name != "keyup",
    key: prop_string(scope, record, "key")?.unwrap_or_default(),
    code: prop_string(scope, record, "code")?
      .unwrap_or_else(|| "Unidentified".to_string()),
    location: prop_number(scope, record, "location")?.unwrap_or(0.0) as u32,
    repeat: prop_bool(scope, record, "repeat")?.unwrap_or(false),
    text: prop_string(scope, record, "text")?,
    ctrl: prop_bool(scope, record, "ctrlKey")?.unwrap_or(false),
    shift: prop_bool(scope, record, "shiftKey")?.unwrap_or(false),
    alt: prop_bool(scope, record, "altKey")?.unwrap_or(false),
    meta: prop_bool(scope, record, "metaKey")?.unwrap_or(false),
  })
}

fn read_ime(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<RawIme, OpError> {
  let action = prop_string(scope, record, "action")?.unwrap_or_default();
  let data = prop_string(scope, record, "data")?.unwrap_or_default();
  match action.as_str() {
    "enabled" => Ok(RawIme::Enabled),
    "preedit" => Ok(RawIme::Preedit(data)),
    "commit" => Ok(RawIme::Commit(data)),
    "disabled" => Ok(RawIme::Disabled),
    other => Err(OpError::type_(format!("unknown ime action {other}"))),
  }
}

fn read_wheel(
  scope: &mut v8::PinScope,
  record: v8::Local<v8::Object>,
) -> Result<RawWheel, OpError> {
  let x = prop_number(scope, record, "x")?.unwrap_or(0.0);
  let y = prop_number(scope, record, "y")?.unwrap_or(0.0);
  Ok(RawWheel {
    x,
    y,
    screen_x: prop_number(scope, record, "screenX")?.unwrap_or(x),
    screen_y: prop_number(scope, record, "screenY")?.unwrap_or(y),
    delta_x: prop_number(scope, record, "deltaX")?.unwrap_or(0.0),
    delta_y: prop_number(scope, record, "deltaY")?.unwrap_or(0.0),
    delta_z: prop_number(scope, record, "deltaZ")?.unwrap_or(0.0),
    delta_mode: prop_number(scope, record, "deltaMode")?.unwrap_or(0.0) as u32,
    ctrl: prop_bool(scope, record, "ctrlKey")?.unwrap_or(false),
    shift: prop_bool(scope, record, "shiftKey")?.unwrap_or(false),
    alt: prop_bool(scope, record, "altKey")?.unwrap_or(false),
    meta: prop_bool(scope, record, "metaKey")?.unwrap_or(false),
  })
}

fn prop<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  object: v8::Local<'_, v8::Object>,
  name: &str,
) -> Result<Option<v8::Local<'s, v8::Value>>, OpError> {
  yuzuko_core::dictionary_member(scope, object, name)
}

fn prop_string(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<String>, OpError> {
  let Some(value) = prop(scope, object, name)? else {
    return Ok(None);
  };
  if value.is_null() {
    return Ok(None);
  }
  <String as yuzuko_core::op::FromV8>::from_v8(scope, value).map(Some)
}

fn prop_number(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<f64>, OpError> {
  let Some(value) = prop(scope, object, name)? else {
    return Ok(None);
  };
  if value.is_null() {
    return Ok(None);
  }
  <f64 as yuzuko_core::op::FromV8>::from_v8(scope, value).map(Some)
}

fn prop_bool(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<bool>, OpError> {
  Ok(prop(scope, object, name)?.map(|value| value.boolean_value(scope)))
}

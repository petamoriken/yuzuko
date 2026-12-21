//! Keyboard layout map for `navigator.keyboard.getLayoutMap`.
//!
//! Named keys keep their UI Events key values. Writing keys come from the
//! operating-system layout with no modifiers. A missing translation, and a
//! layout that cannot be read, uses the US QWERTY character for that key.

#[cfg(target_os = "linux")]
use std::cell::RefCell;
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(target_os = "linux")]
use std::time::Instant;

struct Glyph {
  code: &'static str,
  us: &'static str,
  #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
  mac: u16,
  #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
  evdev: u16,
}

const NAMED: &[(&str, &str)] = &[
  ("AltLeft", "Alt"),
  ("AltRight", "Alt"),
  ("ControlLeft", "Control"),
  ("ControlRight", "Control"),
  ("MetaLeft", "Meta"),
  ("MetaRight", "Meta"),
  ("ShiftLeft", "Shift"),
  ("ShiftRight", "Shift"),
  ("Enter", "Enter"),
  ("NumpadEnter", "Enter"),
  ("Tab", "Tab"),
  ("Escape", "Escape"),
  ("Backspace", "Backspace"),
  ("Space", " "),
  ("ArrowLeft", "ArrowLeft"),
  ("ArrowRight", "ArrowRight"),
  ("ArrowUp", "ArrowUp"),
  ("ArrowDown", "ArrowDown"),
  ("PageUp", "PageUp"),
  ("PageDown", "PageDown"),
  ("Home", "Home"),
  ("End", "End"),
  ("Insert", "Insert"),
  ("Delete", "Delete"),
  ("CapsLock", "CapsLock"),
  ("NumLock", "NumLock"),
  ("ScrollLock", "ScrollLock"),
  ("ContextMenu", "ContextMenu"),
  ("Pause", "Pause"),
  ("PrintScreen", "PrintScreen"),
];

const GLYPHS: &[Glyph] = &[
  Glyph {
    code: "KeyA",
    us: "a",
    mac: 0x00,
    evdev: 30,
  },
  Glyph {
    code: "KeyB",
    us: "b",
    mac: 0x0B,
    evdev: 48,
  },
  Glyph {
    code: "KeyC",
    us: "c",
    mac: 0x08,
    evdev: 46,
  },
  Glyph {
    code: "KeyD",
    us: "d",
    mac: 0x02,
    evdev: 32,
  },
  Glyph {
    code: "KeyE",
    us: "e",
    mac: 0x0E,
    evdev: 18,
  },
  Glyph {
    code: "KeyF",
    us: "f",
    mac: 0x03,
    evdev: 33,
  },
  Glyph {
    code: "KeyG",
    us: "g",
    mac: 0x05,
    evdev: 34,
  },
  Glyph {
    code: "KeyH",
    us: "h",
    mac: 0x04,
    evdev: 35,
  },
  Glyph {
    code: "KeyI",
    us: "i",
    mac: 0x22,
    evdev: 23,
  },
  Glyph {
    code: "KeyJ",
    us: "j",
    mac: 0x26,
    evdev: 36,
  },
  Glyph {
    code: "KeyK",
    us: "k",
    mac: 0x28,
    evdev: 37,
  },
  Glyph {
    code: "KeyL",
    us: "l",
    mac: 0x25,
    evdev: 38,
  },
  Glyph {
    code: "KeyM",
    us: "m",
    mac: 0x2E,
    evdev: 50,
  },
  Glyph {
    code: "KeyN",
    us: "n",
    mac: 0x2D,
    evdev: 49,
  },
  Glyph {
    code: "KeyO",
    us: "o",
    mac: 0x1F,
    evdev: 24,
  },
  Glyph {
    code: "KeyP",
    us: "p",
    mac: 0x23,
    evdev: 25,
  },
  Glyph {
    code: "KeyQ",
    us: "q",
    mac: 0x0C,
    evdev: 16,
  },
  Glyph {
    code: "KeyR",
    us: "r",
    mac: 0x0F,
    evdev: 19,
  },
  Glyph {
    code: "KeyS",
    us: "s",
    mac: 0x01,
    evdev: 31,
  },
  Glyph {
    code: "KeyT",
    us: "t",
    mac: 0x11,
    evdev: 20,
  },
  Glyph {
    code: "KeyU",
    us: "u",
    mac: 0x20,
    evdev: 22,
  },
  Glyph {
    code: "KeyV",
    us: "v",
    mac: 0x09,
    evdev: 47,
  },
  Glyph {
    code: "KeyW",
    us: "w",
    mac: 0x0D,
    evdev: 17,
  },
  Glyph {
    code: "KeyX",
    us: "x",
    mac: 0x07,
    evdev: 45,
  },
  Glyph {
    code: "KeyY",
    us: "y",
    mac: 0x10,
    evdev: 21,
  },
  Glyph {
    code: "KeyZ",
    us: "z",
    mac: 0x06,
    evdev: 44,
  },
  Glyph {
    code: "Digit1",
    us: "1",
    mac: 0x12,
    evdev: 2,
  },
  Glyph {
    code: "Digit2",
    us: "2",
    mac: 0x13,
    evdev: 3,
  },
  Glyph {
    code: "Digit3",
    us: "3",
    mac: 0x14,
    evdev: 4,
  },
  Glyph {
    code: "Digit4",
    us: "4",
    mac: 0x15,
    evdev: 5,
  },
  Glyph {
    code: "Digit5",
    us: "5",
    mac: 0x17,
    evdev: 6,
  },
  Glyph {
    code: "Digit6",
    us: "6",
    mac: 0x16,
    evdev: 7,
  },
  Glyph {
    code: "Digit7",
    us: "7",
    mac: 0x1A,
    evdev: 8,
  },
  Glyph {
    code: "Digit8",
    us: "8",
    mac: 0x1C,
    evdev: 9,
  },
  Glyph {
    code: "Digit9",
    us: "9",
    mac: 0x19,
    evdev: 10,
  },
  Glyph {
    code: "Digit0",
    us: "0",
    mac: 0x1D,
    evdev: 11,
  },
  Glyph {
    code: "Minus",
    us: "-",
    mac: 0x1B,
    evdev: 12,
  },
  Glyph {
    code: "Equal",
    us: "=",
    mac: 0x18,
    evdev: 13,
  },
  Glyph {
    code: "BracketLeft",
    us: "[",
    mac: 0x21,
    evdev: 26,
  },
  Glyph {
    code: "BracketRight",
    us: "]",
    mac: 0x1E,
    evdev: 27,
  },
  Glyph {
    code: "Backslash",
    us: "\\",
    mac: 0x2A,
    evdev: 43,
  },
  Glyph {
    code: "Semicolon",
    us: ";",
    mac: 0x29,
    evdev: 39,
  },
  Glyph {
    code: "Quote",
    us: "'",
    mac: 0x27,
    evdev: 40,
  },
  Glyph {
    code: "Backquote",
    us: "`",
    mac: 0x32,
    evdev: 41,
  },
  Glyph {
    code: "Comma",
    us: ",",
    mac: 0x2B,
    evdev: 51,
  },
  Glyph {
    code: "Period",
    us: ".",
    mac: 0x2F,
    evdev: 52,
  },
  Glyph {
    code: "Slash",
    us: "/",
    mac: 0x2C,
    evdev: 53,
  },
  Glyph {
    code: "IntlBackslash",
    us: "\\",
    mac: 0x0A,
    evdev: 86,
  },
  Glyph {
    code: "Numpad0",
    us: "0",
    mac: 0x52,
    evdev: 82,
  },
  Glyph {
    code: "Numpad1",
    us: "1",
    mac: 0x53,
    evdev: 79,
  },
  Glyph {
    code: "Numpad2",
    us: "2",
    mac: 0x54,
    evdev: 80,
  },
  Glyph {
    code: "Numpad3",
    us: "3",
    mac: 0x55,
    evdev: 81,
  },
  Glyph {
    code: "Numpad4",
    us: "4",
    mac: 0x56,
    evdev: 75,
  },
  Glyph {
    code: "Numpad5",
    us: "5",
    mac: 0x57,
    evdev: 76,
  },
  Glyph {
    code: "Numpad6",
    us: "6",
    mac: 0x58,
    evdev: 77,
  },
  Glyph {
    code: "Numpad7",
    us: "7",
    mac: 0x59,
    evdev: 71,
  },
  Glyph {
    code: "Numpad8",
    us: "8",
    mac: 0x5B,
    evdev: 72,
  },
  Glyph {
    code: "Numpad9",
    us: "9",
    mac: 0x5C,
    evdev: 73,
  },
  Glyph {
    code: "NumpadDecimal",
    us: ".",
    mac: 0x41,
    evdev: 83,
  },
  Glyph {
    code: "NumpadMultiply",
    us: "*",
    mac: 0x43,
    evdev: 55,
  },
  Glyph {
    code: "NumpadAdd",
    us: "+",
    mac: 0x45,
    evdev: 78,
  },
  Glyph {
    code: "NumpadSubtract",
    us: "-",
    mac: 0x4E,
    evdev: 74,
  },
  Glyph {
    code: "NumpadDivide",
    us: "/",
    mac: 0x4B,
    evdev: 98,
  },
];

#[cfg(target_os = "linux")]
const LINUX_INTERVAL: Duration = Duration::from_secs(1);

#[cfg(target_os = "linux")]
std::thread_local! {
  static LINUX_ID: RefCell<Option<(Instant, String)>> =
    const { RefCell::new(None) };
}

/// Layout identity for `layoutchange`. `"us"` means the OS layout was unread.
pub(crate) fn current_id() -> String {
  #[cfg(target_os = "linux")]
  if let Some(id) = cached_linux_id() {
    return id;
  }
  let id = os::id().unwrap_or_else(|| "us".to_string());
  let id = if id.is_empty() { "us".to_string() } else { id };
  #[cfg(target_os = "linux")]
  store_linux_id(&id);
  id
}

/// Code and unmodified key value, named keys first, then writing keys.
pub(crate) fn entries() -> Vec<(String, String)> {
  entries_from(os::chars())
}

pub(crate) fn clear() {
  #[cfg(target_os = "linux")]
  LINUX_ID.with(|slot| *slot.borrow_mut() = None);
}

fn entries_from(writing: Option<Vec<(&str, String)>>) -> Vec<(String, String)> {
  let writing = writing.unwrap_or_default();
  let mut out = Vec::new();
  for (code, key) in NAMED {
    out.push(((*code).to_string(), (*key).to_string()));
  }
  for number in 1..=12 {
    let name = format!("F{number}");
    out.push((name.clone(), name));
  }
  for glyph in GLYPHS {
    let value = writing
      .iter()
      .find(|(code, _)| *code == glyph.code)
      .map(|(_, value)| value.clone())
      .filter(|value| !value.is_empty());
    let value = value.unwrap_or_else(|| glyph.us.to_string());
    out.push((glyph.code.to_string(), value));
  }
  out
}

fn keep(text: String) -> Option<String> {
  if text.is_empty() { None } else { Some(text) }
}

#[cfg(target_os = "linux")]
fn cached_linux_id() -> Option<String> {
  LINUX_ID.with(|slot| {
    let stored = slot.borrow();
    let (at, id) = stored.as_ref()?;
    if Instant::now().saturating_duration_since(*at) < LINUX_INTERVAL {
      Some(id.clone())
    } else {
      None
    }
  })
}

#[cfg(target_os = "linux")]
fn store_linux_id(id: &str) {
  LINUX_ID.with(|slot| {
    *slot.borrow_mut() = Some((Instant::now(), id.to_string()));
  });
}

#[cfg(target_os = "macos")]
mod os {
  use std::ffi::CStr;
  use std::ffi::c_char;
  use std::ffi::c_ulong;
  use std::ffi::c_void;

  const UTF8: u32 = 0x0800_0100;

  #[link(name = "Carbon", kind = "framework")]
  unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    static kTISPropertyInputSourceID: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(
      source: *const c_void,
      property: *const c_void,
    ) -> *const c_void;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
      layout: *const u8,
      virtual_key: u16,
      action: u16,
      modifiers: u32,
      keyboard_type: u32,
      options: u32,
      dead: *mut u32,
      max_len: c_ulong,
      actual: *mut c_ulong,
      chars: *mut u16,
    ) -> i32;
  }

  #[link(name = "CoreFoundation", kind = "framework")]
  unsafe extern "C" {
    fn CFRelease(value: *const c_void);
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFDataGetLength(data: *const c_void) -> isize;
    fn CFStringGetCString(
      string: *const c_void,
      buffer: *mut c_char,
      size: isize,
      encoding: u32,
    ) -> u8;
  }

  struct Source(*const c_void);

  impl Drop for Source {
    fn drop(&mut self) {
      if !self.0.is_null() {
        unsafe { CFRelease(self.0) };
      }
    }
  }

  impl Source {
    fn current() -> Option<Self> {
      let source = unsafe { TISCopyCurrentKeyboardLayoutInputSource() };
      if source.is_null() {
        None
      } else {
        Some(Self(source))
      }
    }

    fn id(&self) -> Option<String> {
      let key = unsafe { kTISPropertyInputSourceID };
      let value = unsafe { TISGetInputSourceProperty(self.0, key) };
      cf_string(value)
    }

    fn bytes(&self) -> Option<*const u8> {
      let key = unsafe { kTISPropertyUnicodeKeyLayoutData };
      let data = unsafe { TISGetInputSourceProperty(self.0, key) };
      if data.is_null() {
        return None;
      }
      let ptr = unsafe { CFDataGetBytePtr(data) };
      let len = unsafe { CFDataGetLength(data) };
      if ptr.is_null() || len < 16 {
        None
      } else {
        Some(ptr)
      }
    }
  }

  pub(super) fn id() -> Option<String> {
    Source::current()?.id()
  }

  pub(super) fn chars() -> Option<Vec<(&'static str, String)>> {
    let source = Source::current()?;
    let data = source.bytes()?;
    let kind = u32::from(unsafe { LMGetKbdType() });
    let mut found = Vec::new();
    for glyph in super::GLYPHS {
      if let Some(text) = mac_char(data, kind, glyph.mac) {
        found.push((glyph.code, text));
      }
    }
    Some(found)
  }

  fn mac_char(
    layout: *const u8,
    kind: u32,
    virtual_key: u16,
  ) -> Option<String> {
    let mut dead = 0u32;
    let mut len: c_ulong = 0;
    let mut chars = [0u16; 8];
    let status = unsafe {
      UCKeyTranslate(
        layout,
        virtual_key,
        0,
        0,
        kind,
        0,
        &mut dead,
        chars.len() as c_ulong,
        &mut len,
        chars.as_mut_ptr(),
      )
    };
    if status != 0 {
      return None;
    }
    if dead != 0 {
      return Some("Dead".to_string());
    }
    let Ok(n) = usize::try_from(len) else {
      return None;
    };
    if n == 0 || n > chars.len() {
      return None;
    }
    super::keep(String::from_utf16(&chars[..n]).ok()?)
  }

  fn cf_string(value: *const c_void) -> Option<String> {
    if value.is_null() {
      return None;
    }
    let mut buffer = [0u8; 512];
    let ok = unsafe {
      CFStringGetCString(
        value,
        buffer.as_mut_ptr().cast(),
        buffer.len() as isize,
        UTF8,
      )
    };
    if ok == 0 {
      return None;
    }
    let text = unsafe { CStr::from_ptr(buffer.as_ptr().cast()) };
    super::keep(text.to_string_lossy().into_owned())
  }
}

#[cfg(target_os = "windows")]
mod os {
  use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
  use windows_sys::Win32::UI::Input::KeyboardAndMouse::MAPVK_VK_TO_VSC;
  use windows_sys::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyExW;
  use windows_sys::Win32::UI::Input::KeyboardAndMouse::ToUnicodeEx;

  pub(super) fn id() -> Option<String> {
    let layout = unsafe { GetKeyboardLayout(0) };
    if layout.is_null() {
      None
    } else {
      let bits = layout as usize;
      Some(format!("{bits:x}"))
    }
  }

  pub(super) fn chars() -> Option<Vec<(&'static str, String)>> {
    let layout = unsafe { GetKeyboardLayout(0) };
    if layout.is_null() {
      return None;
    }
    let mut found = Vec::new();
    for glyph in super::GLYPHS {
      let Some(virtual_key) = windows_vk(glyph.code) else {
        continue;
      };
      if let Some(text) = unicode(layout, virtual_key) {
        found.push((glyph.code, text));
      }
    }
    Some(found)
  }

  fn windows_vk(code: &str) -> Option<u16> {
    if code == "IntlBackslash" {
      Some(0xE2)
    } else {
      super::super::keyboard::virtual_key(code)
    }
  }

  fn unicode(
    layout: *mut std::ffi::c_void,
    virtual_key: u16,
  ) -> Option<String> {
    let scan = unsafe {
      MapVirtualKeyExW(u32::from(virtual_key), MAPVK_VK_TO_VSC, layout)
    };
    let state = [0u8; 256];
    let mut buffer = [0u16; 16];
    let written = unsafe {
      ToUnicodeEx(
        u32::from(virtual_key),
        scan,
        state.as_ptr(),
        buffer.as_mut_ptr(),
        buffer.len() as i32,
        0,
        layout,
      )
    };
    if written < 0 {
      let _ = unsafe {
        ToUnicodeEx(
          u32::from(virtual_key),
          scan,
          state.as_ptr(),
          buffer.as_mut_ptr(),
          buffer.len() as i32,
          0,
          layout,
        )
      };
      return Some("Dead".to_string());
    }
    if written == 0 {
      return None;
    }
    let Ok(n) = usize::try_from(written) else {
      return None;
    };
    if n == 0 || n > buffer.len() {
      return None;
    }
    super::keep(String::from_utf16(&buffer[..n]).ok()?)
  }
}

#[cfg(target_os = "linux")]
mod os {
  use std::ffi::CStr;
  use std::ffi::c_char;
  use std::ffi::c_int;
  use std::ffi::c_void;

  use xkbcommon_dl::xkb_context;
  use xkbcommon_dl::xkb_context_flags;
  use xkbcommon_dl::xkb_keymap;
  use xkbcommon_dl::xkb_keymap_compile_flags;
  use xkbcommon_dl::xkb_keymap_format;
  use xkbcommon_dl::xkb_state;

  unsafe extern "C" {
    fn free(ptr: *mut c_void);
  }

  struct Session {
    lib: &'static xkbcommon_dl::XkbCommon,
    ctx: *mut xkb_context,
    keymap: *mut xkb_keymap,
    state: *mut xkb_state,
  }

  impl Drop for Session {
    fn drop(&mut self) {
      unsafe {
        (self.lib.xkb_state_unref)(self.state);
        (self.lib.xkb_keymap_unref)(self.keymap);
        (self.lib.xkb_context_unref)(self.ctx);
      }
    }
  }

  impl Session {
    fn open() -> Option<Self> {
      let lib = xkbcommon_dl::xkbcommon_option()?;
      let ctx = unsafe {
        (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS)
      };
      if ctx.is_null() {
        return None;
      }
      let keymap = unsafe {
        (lib.xkb_keymap_new_from_names)(
          ctx,
          std::ptr::null(),
          xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
        )
      };
      if keymap.is_null() {
        unsafe { (lib.xkb_context_unref)(ctx) };
        return None;
      }
      let state = unsafe { (lib.xkb_state_new)(keymap) };
      if state.is_null() {
        unsafe {
          (lib.xkb_keymap_unref)(keymap);
          (lib.xkb_context_unref)(ctx);
        }
        return None;
      }
      Some(Self {
        lib,
        ctx,
        keymap,
        state,
      })
    }

    fn text(&self) -> Option<String> {
      let ptr = unsafe {
        (self.lib.xkb_keymap_get_as_string)(
          self.keymap,
          xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
        )
      };
      if ptr.is_null() {
        return None;
      }
      let text = unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
      unsafe { free(ptr.cast_mut().cast()) };
      super::keep(text)
    }

    fn glyph(&self, evdev: u16) -> Option<String> {
      let code = u32::from(evdev).saturating_add(8);
      if self
        .keysym_name(code)
        .is_some_and(|name| name.starts_with("dead"))
      {
        return Some("Dead".to_string());
      }
      self.utf8(code)
    }

    fn keysym_name(&self, code: u32) -> Option<String> {
      let sym =
        unsafe { (self.lib.xkb_state_key_get_one_sym)(self.state, code) };
      let mut buffer = [0u8; 64];
      let written = unsafe {
        (self.lib.xkb_keysym_get_name)(
          sym,
          buffer.as_mut_ptr().cast(),
          buffer.len(),
        )
      };
      utf8_prefix(&buffer, written)
    }

    fn utf8(&self, code: u32) -> Option<String> {
      let mut buffer = [0u8; 32];
      let written = unsafe {
        (self.lib.xkb_state_key_get_utf8)(
          self.state,
          code,
          buffer.as_mut_ptr().cast(),
          buffer.len(),
        )
      };
      utf8_prefix(&buffer, written)
    }
  }

  pub(super) fn id() -> Option<String> {
    Session::open()?.text()
  }

  pub(super) fn chars() -> Option<Vec<(&'static str, String)>> {
    let session = Session::open()?;
    let mut found = Vec::new();
    for glyph in super::GLYPHS {
      if let Some(text) = session.glyph(glyph.evdev) {
        found.push((glyph.code, text));
      }
    }
    Some(found)
  }

  fn utf8_prefix(buffer: &[u8], written: c_int) -> Option<String> {
    if written <= 0 {
      return None;
    }
    let Ok(n) = usize::try_from(written) else {
      return None;
    };
    if n >= buffer.len() {
      return None;
    }
    super::keep(String::from_utf8(buffer[..n].to_vec()).ok()?)
  }
}

#[cfg(not(any(
  target_os = "macos",
  target_os = "windows",
  target_os = "linux"
)))]
mod os {
  pub(super) fn id() -> Option<String> {
    None
  }

  pub(super) fn chars() -> Option<Vec<(&'static str, String)>> {
    None
  }
}

#[cfg(test)]
mod tests {
  #[test]
  fn us_fallback_uses_named_key_values() {
    let map = super::entries_from(None);
    assert_eq!(value(&map, "Enter").as_deref(), Some("Enter"));
    assert_eq!(value(&map, "NumpadEnter").as_deref(), Some("Enter"));
    assert_eq!(value(&map, "ShiftLeft").as_deref(), Some("Shift"));
    assert_eq!(value(&map, "Space").as_deref(), Some(" "));
    assert_eq!(value(&map, "KeyA").as_deref(), Some("a"));
    assert_eq!(value(&map, "F12").as_deref(), Some("F12"));
    assert!(map.len() > 20);
  }

  fn value(map: &[(String, String)], code: &str) -> Option<String> {
    map
      .iter()
      .find(|(key, _)| key == code)
      .map(|(_, key)| key.clone())
  }

  #[cfg(target_os = "macos")]
  #[test]
  fn macos_translates_the_current_layout() {
    let id = super::current_id();
    assert!(
      id.starts_with("com.apple."),
      "layout id {id} is not an input source"
    );
    let found = super::os::chars().expect("layout data");
    let letter = found
      .iter()
      .find(|(code, _)| *code == "KeyA")
      .map(|(_, key)| key.as_str())
      .expect("KeyA");
    assert_eq!(letter.chars().count(), 1, "{id} KeyA={letter:?}");
    assert!(
      !letter.chars().next().is_some_and(char::is_control),
      "{id} KeyA={letter:?}"
    );
    assert_eq!(super::current_id(), id);
  }
}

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
  #[cfg(target_os = "macos")]
  mac: u16,
  #[cfg(target_os = "linux")]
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

/// Builds [`GLYPHS`] from `(code, US character, macOS key code, evdev key
/// code)`. Each key code exists only on the system that reads it.
macro_rules! glyphs {
  ($(($code:literal, $us:literal, $mac:literal, $evdev:literal),)*) => {
    &[$(Glyph {
      code: $code,
      us: $us,
      #[cfg(target_os = "macos")]
      mac: $mac,
      #[cfg(target_os = "linux")]
      evdev: $evdev,
    }),*]
  };
}

const GLYPHS: &[Glyph] = glyphs![
  ("KeyA", "a", 0x00, 30),
  ("KeyB", "b", 0x0B, 48),
  ("KeyC", "c", 0x08, 46),
  ("KeyD", "d", 0x02, 32),
  ("KeyE", "e", 0x0E, 18),
  ("KeyF", "f", 0x03, 33),
  ("KeyG", "g", 0x05, 34),
  ("KeyH", "h", 0x04, 35),
  ("KeyI", "i", 0x22, 23),
  ("KeyJ", "j", 0x26, 36),
  ("KeyK", "k", 0x28, 37),
  ("KeyL", "l", 0x25, 38),
  ("KeyM", "m", 0x2E, 50),
  ("KeyN", "n", 0x2D, 49),
  ("KeyO", "o", 0x1F, 24),
  ("KeyP", "p", 0x23, 25),
  ("KeyQ", "q", 0x0C, 16),
  ("KeyR", "r", 0x0F, 19),
  ("KeyS", "s", 0x01, 31),
  ("KeyT", "t", 0x11, 20),
  ("KeyU", "u", 0x20, 22),
  ("KeyV", "v", 0x09, 47),
  ("KeyW", "w", 0x0D, 17),
  ("KeyX", "x", 0x07, 45),
  ("KeyY", "y", 0x10, 21),
  ("KeyZ", "z", 0x06, 44),
  ("Digit1", "1", 0x12, 2),
  ("Digit2", "2", 0x13, 3),
  ("Digit3", "3", 0x14, 4),
  ("Digit4", "4", 0x15, 5),
  ("Digit5", "5", 0x17, 6),
  ("Digit6", "6", 0x16, 7),
  ("Digit7", "7", 0x1A, 8),
  ("Digit8", "8", 0x1C, 9),
  ("Digit9", "9", 0x19, 10),
  ("Digit0", "0", 0x1D, 11),
  ("Minus", "-", 0x1B, 12),
  ("Equal", "=", 0x18, 13),
  ("BracketLeft", "[", 0x21, 26),
  ("BracketRight", "]", 0x1E, 27),
  ("Backslash", "\\", 0x2A, 43),
  ("Semicolon", ";", 0x29, 39),
  ("Quote", "'", 0x27, 40),
  ("Backquote", "`", 0x32, 41),
  ("Comma", ",", 0x2B, 51),
  ("Period", ".", 0x2F, 52),
  ("Slash", "/", 0x2C, 53),
  ("IntlBackslash", "\\", 0x0A, 86),
  ("Numpad0", "0", 0x52, 82),
  ("Numpad1", "1", 0x53, 79),
  ("Numpad2", "2", 0x54, 80),
  ("Numpad3", "3", 0x55, 81),
  ("Numpad4", "4", 0x56, 75),
  ("Numpad5", "5", 0x57, 76),
  ("Numpad6", "6", 0x58, 77),
  ("Numpad7", "7", 0x59, 71),
  ("Numpad8", "8", 0x5B, 72),
  ("Numpad9", "9", 0x5C, 73),
  ("NumpadDecimal", ".", 0x41, 83),
  ("NumpadMultiply", "*", 0x43, 55),
  ("NumpadAdd", "+", 0x45, 78),
  ("NumpadSubtract", "-", 0x4E, 74),
  ("NumpadDivide", "/", 0x4B, 98),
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

//! CSSOM View `Screen` for the monitor a `Yuzuko.Window` is on.
//!
//! The interface has no constructor. `width` and `height` are that monitor's
//! size in CSS pixels. `availWidth` and `availHeight` exclude permanent
//! operating-system chrome when the platform reports a work area.

use std::panic::AssertUnwindSafe;

use winit::monitor::MonitorHandle;
use yuzuko_macros::op;

use crate::native;
use crate::session;

/// CSS pixels for one monitor, already converted to Web IDL `long` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Metrics {
  width: i32,
  height: i32,
  avail_width: i32,
  avail_height: i32,
  color_depth: u32,
}

impl Metrics {
  const fn empty() -> Self {
    Self {
      width: 0,
      height: 0,
      avail_width: 0,
      avail_height: 0,
      color_depth: 24,
    }
  }
}

/// Physical pixels divided by `scale`, rounded to the nearest `long`.
fn css_long(physical: f64, scale: f64) -> i32 {
  let scale = if scale.is_finite() && scale > 0.0 {
    scale
  } else {
    1.0
  };
  if !physical.is_finite() || physical <= 0.0 {
    return 0;
  }
  let css = physical / scale;
  if !css.is_finite() || css <= 0.0 {
    return 0;
  }
  let rounded = css.round();
  if rounded >= i32::MAX as f64 {
    i32::MAX
  } else {
    rounded as i32
  }
}

/// Color bits excluding an alpha channel. An unknown depth is 24.
fn color_bits(bits: u16) -> u32 {
  match bits {
    0 | 32 => 24,
    other => u32::from(other),
  }
}

fn metrics(window_id: u64) -> Metrics {
  if session::headless() {
    return Metrics::empty();
  }
  native::with_window(window_id, |window| {
    let Some(monitor) = window
      .current_monitor()
      .or_else(|| window.primary_monitor())
    else {
      return Metrics::empty();
    };
    metrics_of(&monitor)
  })
  .unwrap_or_else(Metrics::empty)
}

fn metrics_of(monitor: &MonitorHandle) -> Metrics {
  let scale = monitor.scale_factor();
  let size = monitor.size();
  let width = css_long(f64::from(size.width), scale);
  let height = css_long(f64::from(size.height), scale);
  let full = (width, height);
  let (avail_width, avail_height) =
    available_css(monitor, scale, full).unwrap_or(full);
  Metrics {
    width,
    height,
    avail_width,
    avail_height,
    color_depth: color_depth(monitor),
  }
}

fn color_depth(monitor: &MonitorHandle) -> u32 {
  // winit panics for a macOS pixel encoding it does not recognize.
  let read = std::panic::catch_unwind(AssertUnwindSafe(|| mode_depth(monitor)));
  match read {
    Ok(bits) => color_bits(bits),
    Err(_) => 24,
  }
}

fn mode_depth(monitor: &MonitorHandle) -> u16 {
  let size = monitor.size();
  let refresh = monitor.refresh_rate_millihertz();
  let mut fallback = None;
  for mode in monitor.video_modes() {
    if mode.size() != size {
      continue;
    }
    if refresh.is_some_and(|rate| mode.refresh_rate_millihertz() == rate) {
      return mode.bit_depth();
    }
    fallback.get_or_insert(mode.bit_depth());
  }
  fallback.unwrap_or(0)
}

#[cfg(target_os = "macos")]
fn available_css(
  monitor: &MonitorHandle,
  _scale: f64,
  full: (i32, i32),
) -> Option<(i32, i32)> {
  use objc2::MainThreadMarker;
  use objc2::rc::Retained;
  use objc2_app_kit::NSScreen;
  use winit::platform::macos::MonitorHandleExtMacOS;

  // The platform method returns a pointer after releasing its retain. Match
  // that address in the live screen list and read the object the list holds.
  let wanted = monitor.ns_screen()?.cast::<NSScreen>();
  if wanted.is_null() {
    return None;
  }
  let marker = MainThreadMarker::new()?;
  let screens = NSScreen::screens(marker);
  let mut visible = None;
  for index in 0..screens.count() {
    let screen = screens.objectAtIndex(index);
    if !std::ptr::eq(Retained::as_ptr(&screen), wanted) {
      continue;
    }
    let frame = screen.visibleFrame();
    visible = Some((
      css_long(frame.size.width, 1.0),
      css_long(frame.size.height, 1.0),
    ));
    break;
  }
  let size = visible?;
  if size.0 > 0 && size.1 > 0 {
    Some(size)
  } else {
    Some(full)
  }
}

#[cfg(target_os = "windows")]
fn available_css(
  monitor: &MonitorHandle,
  scale: f64,
  full: (i32, i32),
) -> Option<(i32, i32)> {
  use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITORINFO,
  };
  use winit::platform::windows::MonitorHandleExtWindows;

  let mut info = MONITORINFO {
    cbSize: u32::try_from(std::mem::size_of::<MONITORINFO>()).unwrap_or(0),
    rcMonitor: windows_sys::Win32::Foundation::RECT {
      left: 0,
      top: 0,
      right: 0,
      bottom: 0,
    },
    rcWork: windows_sys::Win32::Foundation::RECT {
      left: 0,
      top: 0,
      right: 0,
      bottom: 0,
    },
    dwFlags: 0,
  };
  // winit's handle is `isize`. The monitor call takes `HMONITOR`.
  let handle = monitor.hmonitor() as HMONITOR;
  if unsafe { GetMonitorInfoW(handle, &mut info) } == 0 {
    return None;
  }
  let width = css_long(
    f64::from(info.rcWork.right.saturating_sub(info.rcWork.left)),
    scale,
  );
  let height = css_long(
    f64::from(info.rcWork.bottom.saturating_sub(info.rcWork.top)),
    scale,
  );
  if width > 0 && height > 0 {
    Some((width, height))
  } else {
    Some(full)
  }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn available_css(
  _monitor: &MonitorHandle,
  _scale: f64,
  _full: (i32, i32),
) -> Option<(i32, i32)> {
  None
}

pub struct Screen {
  window_id: u64,
}

impl Screen {
  pub(crate) fn for_window(window_id: u64) -> Self {
    Self { window_id }
  }
}

unsafe impl v8::cppgc::GarbageCollected for Screen {
  fn trace(&self, _visitor: &mut v8::cppgc::Visitor) {}

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"Screen"
  }
}

#[op]
impl Screen {
  #[getter]
  fn avail_width(&self) -> i32 {
    metrics(self.window_id).avail_width
  }

  #[getter]
  fn avail_height(&self) -> i32 {
    metrics(self.window_id).avail_height
  }

  #[getter]
  fn width(&self) -> i32 {
    metrics(self.window_id).width
  }

  #[getter]
  fn height(&self) -> i32 {
    metrics(self.window_id).height
  }

  #[getter]
  fn color_depth(&self) -> u32 {
    metrics(self.window_id).color_depth
  }

  #[getter]
  fn pixel_depth(&self) -> u32 {
    metrics(self.window_id).color_depth
  }
}

pub fn install(scope: &mut v8::PinScope) {
  Screen::install(scope);
}

#[cfg(test)]
mod tests {
  use super::{color_bits, css_long};

  #[test]
  fn css_pixels_round_to_a_long() {
    assert_eq!(css_long(3024.0, 2.0), 1512);
    assert_eq!(css_long(1000.0, 1.25), 800);
    assert_eq!(css_long(1.0, 2.0), 1);
    assert_eq!(css_long(0.0, 2.0), 0);
    assert_eq!(css_long(-4.0, 2.0), 0);
    assert_eq!(css_long(f64::NAN, 2.0), 0);
    assert_eq!(css_long(100.0, 0.0), 100);
    assert_eq!(css_long(f64::MAX, 1.0), i32::MAX);
  }

  #[test]
  fn color_depth_drops_alpha_and_unknown() {
    assert_eq!(color_bits(0), 24);
    assert_eq!(color_bits(32), 24);
    assert_eq!(color_bits(24), 24);
    assert_eq!(color_bits(30), 30);
    assert_eq!(color_bits(16), 16);
  }
}

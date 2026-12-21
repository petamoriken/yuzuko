//! Linux menus. winit does not hand over a GTK window, so the application
//! menu is a GTK menu bar in its own utility window, and a context menu is
//! a GTK popup. Both need `gtk::init` on this thread.

use std::cell::RefCell;

use gtk::prelude::{GtkWindowExt, WidgetExt};

thread_local! {
  static HOST: RefCell<Option<gtk::Window>> = const { RefCell::new(None) };
}

pub(super) fn install(
  menu: &muda::Menu,
  previous: Option<&muda::Menu>,
  window: Option<u64>,
) -> Result<(), String> {
  if crate::session::headless() {
    return Ok(());
  }
  crate::shell::gtk_loop::ready()?;
  let host = host();
  if let Some(previous) = previous {
    let _ = previous.remove_for_gtk_window(&host);
  }
  if let Err(error) = menu.init_for_gtk_window(&host, None::<&gtk::Box>) {
    clear(None);
    return Err(error.to_string());
  }
  host.show_all();
  if let Some(id) = window {
    place(id);
  }
  Ok(())
}

pub(super) fn place(id: u64) {
  let Some(host) = HOST.with(|slot| slot.borrow().clone()) else {
    return;
  };
  let Some((x, y, width)) = crate::native::with_window(id, |window| {
    let origin = window.outer_position().ok()?;
    let width = i32::try_from(window.outer_size().width).unwrap_or(i32::MAX);
    Some((origin.x, origin.y, width.max(1)))
  })
  .flatten() else {
    return;
  };
  host.set_size_request(width, -1);
  host.move_(x, y);
}

pub(super) fn show_context(
  menu: &muda::Menu,
  id: u64,
  x: f64,
  y: f64,
) -> Result<(), String> {
  use muda::ContextMenu;
  crate::shell::gtk_loop::ready()?;
  let anchor = gtk::Window::new(gtk::WindowType::Popup);
  anchor.set_decorated(false);
  anchor.set_default_size(1, 1);
  anchor.set_accept_focus(false);
  anchor.set_skip_taskbar_hint(true);
  anchor.set_skip_pager_hint(true);
  let point = screen_point(id, x, y);
  if let Some((sx, sy)) = point {
    anchor.move_(sx, sy);
  }
  anchor.show_all();
  if anchor.window().is_none() {
    dismiss(&anchor);
    return Err(
      "This window system has no GTK window to host a context menu."
        .to_string(),
    );
  }
  let position = point.map(|_| {
    muda::dpi::Position::Logical(muda::dpi::LogicalPosition::new(0.0, 0.0))
  });
  let _ = menu.show_context_menu_for_gtk_window(&anchor, position);
  dismiss(&anchor);
  Ok(())
}

pub(super) fn clear(menu: Option<&muda::Menu>) {
  let host = HOST.with(|slot| slot.borrow_mut().take());
  let Some(host) = host else {
    return;
  };
  if let Some(menu) = menu {
    let _ = menu.remove_for_gtk_window(&host);
  }
  dismiss(&host);
}

fn host() -> gtk::Window {
  HOST.with(|slot| {
    if let Some(window) = slot.borrow().clone() {
      return window;
    }
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_decorated(false);
    window.set_resizable(false);
    window.set_skip_taskbar_hint(true);
    window.set_skip_pager_hint(true);
    window.set_focus_on_map(false);
    window.set_keep_above(true);
    window.set_type_hint(gtk::gdk::WindowTypeHint::Utility);
    window.set_title("Menu");
    *slot.borrow_mut() = Some(window.clone());
    window
  })
}

fn screen_point(id: u64, x: f64, y: f64) -> Option<(i32, i32)> {
  crate::native::with_window(id, |window| {
    let origin = window.inner_position().ok()?;
    let scale = window.scale_factor();
    let sx = origin.x.saturating_add(physical(x, scale));
    let sy = origin.y.saturating_add(physical(y, scale));
    Some((sx, sy))
  })
  .flatten()
}

fn physical(css: f64, scale: f64) -> i32 {
  let value = css * scale;
  if value.is_finite() {
    value.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32
  } else {
    0
  }
}

fn dismiss(widget: &impl gtk::prelude::WidgetExtManual) {
  // SAFETY: the caller does not use the widget after this.
  unsafe { widget.destroy() }
}

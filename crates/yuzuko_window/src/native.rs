//! Native windows through winit: the event loop, canvas and WebGPU
//! presentation, display refresh, IME, cursor, and fullscreen. Headless
//! sessions never call this.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{
  DeviceEvent, ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
#[cfg(not(target_os = "macos"))]
use winit::window::UserAttentionType;
use winit::window::{
  CursorGrabMode, CursorIcon, Fullscreen, Window, WindowId, WindowLevel,
};

use crate::input::keys;
use crate::session;
use crate::surface::inbox::{
  self, FilePhase, PointerKind, Raw, RawIme, RawKey, RawPointer, RawWheel, Size,
};

struct Wake;

#[cfg(feature = "accessibility")]
struct InitialTree {
  id: u64,
}

#[cfg(feature = "accessibility")]
impl accesskit::ActivationHandler for InitialTree {
  fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
    Some(crate::a11y::full_tree(self.id))
  }
}

#[cfg(feature = "accessibility")]
struct ActionBridge {
  proxy: EventLoopProxy<Wake>,
}

#[cfg(feature = "accessibility")]
impl accesskit::ActionHandler for ActionBridge {
  fn do_action(&mut self, request: accesskit::ActionRequest) {
    crate::a11y::enqueue(request);
    let _ = self.proxy.send_event(Wake);
  }
}

#[cfg(feature = "accessibility")]
struct IgnoreDeactivation;

#[cfg(feature = "accessibility")]
impl accesskit::DeactivationHandler for IgnoreDeactivation {
  fn deactivate_accessibility(&mut self) {}
}

struct PendingWindow {
  id: u64,
  title: String,
  width: f64,
  height: f64,
  resizable: bool,
  position: Option<(f64, f64)>,
  always_on_top: bool,
  decorations: bool,
  active: bool,
  visible: bool,
  maximized: bool,
  min_width: Option<f64>,
  min_height: Option<f64>,
  max_width: Option<f64>,
  max_height: Option<f64>,
  transparent: bool,
}

/// Options for one OS window. Size comes from the inbox, not from here.
pub struct OpenRequest {
  pub title: String,
  pub resizable: bool,
  /// Outer frame origin in CSS pixels. `None` centers on the primary monitor.
  pub position: Option<(f64, f64)>,
  pub always_on_top: bool,
  pub decorations: bool,
  pub active: bool,
  pub visible: bool,
  pub maximized: bool,
  pub min_width: Option<f64>,
  pub min_height: Option<f64>,
  pub max_width: Option<f64>,
  pub max_height: Option<f64>,
  pub transparent: bool,
}

/// Frame and client origins in CSS pixels. Y grows downward.
pub struct FrameOrigin {
  pub outer_x: f64,
  pub outer_y: f64,
  pub inner_x: f64,
  pub inner_y: f64,
}

struct Gpu {
  adapter: wgpu::Adapter,
  device: wgpu::Device,
  queue: wgpu::Queue,
  format: wgpu::TextureFormat,
  color_space: wgpu::SurfaceColorSpace,
  present_mode: wgpu::PresentMode,
  alpha: wgpu::CompositeAlphaMode,
  /// Whether a drawable acquired and dropped unpresented goes back to the
  /// swapchain. See [`releases_discarded_drawable`].
  probe_drawable: bool,
}

/// Whether `backend` returns a drawable that is dropped without a present.
///
/// Metal releases it. Vulkan's discard is a no-op in wgpu-hal, so each
/// dropped image stays acquired until the swapchain runs out and every later
/// acquire times out. Other backends are not probed.
fn releases_discarded_drawable(backend: wgpu::Backend) -> bool {
  backend == wgpu::Backend::Metal
}

struct HostWindow {
  /// Dropped before the wgpu surface and the winit window. The adapter borrows
  /// that window.
  #[cfg(feature = "accessibility")]
  adapter: Option<accesskit_winit::Adapter>,
  /// Dropped in `Drop` before `window`. The `'static` lifetime is a lie: the
  /// surface borrows `window` and must not outlive it.
  surface: Option<wgpu::Surface<'static>>,
  window: Window,
  surface_id: u64,
  transparent: bool,
  /// Whether `surface` has been configured. wgpu panics when an unconfigured
  /// surface is asked for a texture.
  configured: bool,
  /// The swapchain was configured with `COPY_SRC` so a present can copy one
  /// texel. Set only when `YUZUKO_PRESENT_READBACK=1` and the surface lists
  /// that usage.
  copy_src: bool,
  /// Asks for this window's monitor rate while an animation frame is armed.
  /// Invalidated before `window` is dropped.
  #[cfg(target_os = "macos")]
  frame_link: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
  /// Waits for this window's vertical blank while an animation frame is
  /// armed. Dropping it ends the thread.
  #[cfg(target_os = "windows")]
  vblank: Option<crate::vblank::Source>,
  /// Wayland frame callbacks that start this window's frames.
  #[cfg(target_os = "linux")]
  frame_callback: frame_callback::State,
}

impl Drop for HostWindow {
  fn drop(&mut self) {
    #[cfg(feature = "accessibility")]
    self.adapter.take();
    #[cfg(target_os = "macos")]
    frame_link::invalidate(&mut self.frame_link);
    self.surface.take();
  }
}

struct App {
  pending: Vec<PendingWindow>,
  windows: HashMap<WindowId, HostWindow>,
  by_surface: HashMap<u64, WindowId>,
  errors: HashMap<u64, String>,
  instance: Option<wgpu::Instance>,
  gpu: Option<Gpu>,
  gpu_failed: bool,
  modifiers: ModifiersState,
  cursor: PhysicalCursor,
  #[cfg(feature = "accessibility")]
  proxy: EventLoopProxy<Wake>,
}

struct PhysicalCursor {
  x: f64,
  y: f64,
  valid: bool,
}

struct OsLoop {
  event_loop: EventLoop<Wake>,
  proxy: EventLoopProxy<Wake>,
  app: App,
}

thread_local! {
  static OS: RefCell<Option<OsLoop>> = const { RefCell::new(None) };
  /// Wakes the run loop without borrowing [`OS`]. The display link fires
  /// while `pump` holds that borrow.
  static PROXY: RefCell<Option<EventLoopProxy<Wake>>> =
    const { RefCell::new(None) };
  static IN_PUMP: Cell<bool> = const { Cell::new(false) };
  /// The display connection ended. See `lose_connection`.
  static LOST: Cell<bool> = const { Cell::new(false) };
  static LOCKED: Cell<Option<u64>> = const { Cell::new(None) };
  /// Windows that acquired a drawable during this event-loop turn.
  static PRESENTED_TURN: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
}

pub(crate) fn begin_present_turn() {
  PRESENTED_TURN.with(|turn| turn.borrow_mut().clear());
}

pub(crate) fn note_presented(id: u64) {
  PRESENTED_TURN.with(|turn| {
    turn.borrow_mut().insert(id);
  });
}

pub(crate) fn presented_this_turn(id: u64) -> bool {
  PRESENTED_TURN.with(|turn| turn.borrow().contains(&id))
}

fn swapchain_readback_enabled() -> bool {
  std::env::var("YUZUKO_PRESENT_READBACK").ok().as_deref() == Some("1")
}

static SWAPCHAIN_PIXELS: std::sync::LazyLock<
  std::sync::Mutex<HashMap<u64, [u8; 4]>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

/// The center pixel of the latest present for `id`, as RGBA unorm8.
pub(crate) fn swapchain_pixel(id: u64) -> Option<[u8; 4]> {
  SWAPCHAIN_PIXELS
    .lock()
    .expect("swapchain pixels")
    .get(&id)
    .copied()
}

fn store_swapchain_pixel(id: u64, pixel: [u8; 4]) {
  SWAPCHAIN_PIXELS
    .lock()
    .expect("swapchain pixels")
    .insert(id, pixel);
}

struct SwapchainRead {
  buffer: wgpu::Buffer,
  index: wgpu::SubmissionIndex,
}

/// Copies the center texel. The copy is submitted before `queue.present`.
/// Mapping waits until after present: polling while the drawable is still
/// held makes the next acquire time out.
fn begin_swapchain_read(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  texture: &wgpu::Texture,
) -> Option<SwapchainRead> {
  let size = texture.size();
  if size.width == 0 || size.height == 0 {
    return None;
  }
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-swapchain-read"),
    size: 256,
    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
    mapped_at_creation: false,
  });
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-swapchain-read"),
    });
  encoder.copy_texture_to_buffer(
    wgpu::TexelCopyTextureInfo {
      texture,
      mip_level: 0,
      origin: wgpu::Origin3d {
        x: size.width / 2,
        y: size.height / 2,
        z: 0,
      },
      aspect: wgpu::TextureAspect::All,
    },
    wgpu::TexelCopyBufferInfo {
      buffer: &buffer,
      layout: wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(256),
        rows_per_image: Some(1),
      },
    },
    wgpu::Extent3d {
      width: 1,
      height: 1,
      depth_or_array_layers: 1,
    },
  );
  let index = queue.submit([encoder.finish()]);
  Some(SwapchainRead { buffer, index })
}

fn finish_swapchain_read(
  device: &wgpu::Device,
  read: SwapchainRead,
  format: wgpu::TextureFormat,
) -> Option<[u8; 4]> {
  let swap = match format {
    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
      false
    }
    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
      true
    }
    _ => return None,
  };
  let slice = read.buffer.slice(..);
  let (sender, receiver) = std::sync::mpsc::channel();
  slice.map_async(wgpu::MapMode::Read, move |result| {
    let _ = sender.send(result);
  });
  if device
    .poll(wgpu::PollType::Wait {
      submission_index: Some(read.index),
      timeout: Some(Duration::from_secs(2)),
    })
    .is_err()
  {
    return None;
  }
  receiver
    .recv_timeout(Duration::from_millis(50))
    .ok()
    .and_then(Result::ok)?;
  let view = slice.get_mapped_range().ok()?;
  if view.len() < 4 {
    drop(view);
    read.buffer.unmap();
    return None;
  }
  let mut pixel = [view[0], view[1], view[2], view[3]];
  drop(view);
  read.buffer.unmap();
  if swap {
    pixel.swap(0, 2);
  }
  Some(pixel)
}

struct PumpGuard;

impl Drop for PumpGuard {
  fn drop(&mut self) {
    IN_PUMP.with(|flag| flag.set(false));
  }
}

pub fn current_size(id: u64) -> Option<crate::surface::inbox::Size> {
  if session::headless() {
    return None;
  }
  OS.with(|slot| {
    let os = slot.borrow();
    let os = os.as_ref()?;
    let window_id = *os.app.by_surface.get(&id)?;
    let host = os.app.windows.get(&window_id)?;
    Some(size_of(&host.window))
  })
}

fn size_of(window: &Window) -> crate::surface::inbox::Size {
  let scale = window.scale_factor();
  let physical = window.inner_size();
  let scale = if scale.is_finite() && scale > 0.0 {
    scale
  } else {
    1.0
  };
  crate::surface::inbox::Size {
    css_width: physical.width as f64 / scale,
    css_height: physical.height as f64 / scale,
    scale,
    bitmap_width: physical.width as f64,
    bitmap_height: physical.height as f64,
  }
}

pub fn open(id: u64, request: OpenRequest) -> Result<(), String> {
  if session::headless() {
    return Ok(());
  }
  let size =
    inbox::size(id).ok_or_else(|| "The surface is closed.".to_string())?;
  ensure_loop()?;
  OS.with(|slot| {
    if let Some(os) = slot.borrow_mut().as_mut() {
      os.app.pending.push(PendingWindow {
        id,
        title: request.title,
        width: size.css_width,
        height: size.css_height,
        resizable: request.resizable,
        position: request.position,
        always_on_top: request.always_on_top,
        decorations: request.decorations,
        active: request.active,
        visible: request.visible,
        maximized: request.maximized,
        min_width: request.min_width,
        min_height: request.min_height,
        max_width: request.max_width,
        max_height: request.max_height,
        transparent: request.transparent,
      });
      // A zero-timeout pump after the first `resumed` can return before
      // `about_to_wait`. A user event still runs `create_pending`.
      let _ = os.proxy.send_event(Wake);
    }
  });
  pump(Some(Duration::ZERO));
  if !has_window(id) {
    // `resumed` already ran for an earlier window. Wait until
    // `about_to_wait` drains this one.
    pump(Some(Duration::from_millis(16)));
  }
  if let Some(error) = take_error(id) {
    return Err(error);
  }
  if !has_window(id) {
    return Err("The window was not created.".to_string());
  }
  Ok(())
}

/// Matches the window's refresh signal to whether it has a frame armed.
///
/// That signal is the macOS display link, the Windows vertical blank, or a
/// Wayland frame callback. A window without one, including an X11 window,
/// arms the timer one monitor period after the frame that queued it.
pub fn sync_frame_link(id: u64) {
  if session::headless() {
    return;
  }
  let synced = OS.with(|slot| {
    let mut guard = slot.borrow_mut();
    let Some(os) = guard.as_mut() else {
      return false;
    };
    let Some(window_id) = os.app.by_surface.get(&id).copied() else {
      return false;
    };
    os.app.sync_link(window_id)
  });
  if !synced {
    inbox::fall_back_to_timer(id);
  }
}

/// Starts the cycles whose refresh a vertical-blank thread recorded.
pub(crate) fn collect_refreshes() {
  #[cfg(target_os = "windows")]
  for (id, at) in crate::vblank::take() {
    inbox::note_display_refresh(id, at);
  }
}

pub fn close(id: u64) {
  if LOCKED.with(|locked| locked.get()) == Some(id) {
    unlock_pointer(id);
  }
  if session::headless() {
    return;
  }
  OS.with(|slot| {
    let mut guard = slot.borrow_mut();
    let Some(os) = guard.as_mut() else {
      return;
    };
    let Some(window_id) = os.app.by_surface.remove(&id) else {
      return;
    };
    os.app.windows.remove(&window_id);
  });
}

pub fn set_title(id: u64, title: &str) {
  with_window(id, |window| window.set_title(title));
}

/// Publishes the current author tree when this window has a live adapter.
#[cfg(feature = "accessibility")]
pub fn publish_accessible(id: u64) {
  if session::headless() {
    return;
  }
  OS.with(|slot| {
    let mut guard = slot.borrow_mut();
    let Some(os) = guard.as_mut() else {
      return;
    };
    if crate::a11y::is_closed(id) {
      return;
    }
    let Some(window_id) = os.app.by_surface.get(&id).copied() else {
      return;
    };
    os.app.refresh_accessible(window_id);
  });
}

pub fn frame_origin(id: u64) -> Option<FrameOrigin> {
  with_window(id, origin_of).flatten()
}

/// Title bar and borders, in CSS pixels.
///
/// `None` when this id has no OS window. The pair is the frame size minus the
/// viewport, so a later viewport change can keep the same chrome.
pub fn frame_chrome(id: u64) -> Option<(f64, f64)> {
  with_window(id, chrome_of).flatten()
}

/// Returns true after a live window pump.
pub fn move_outer(id: u64, x: f64, y: f64) -> bool {
  let found = with_window(id, |window| {
    window.set_outer_position(LogicalPosition::new(x, y));
  });
  found.is_some() && pump_if_idle()
}

pub fn set_visible(id: u64, visible: bool) {
  with_window(id, |window| window.set_visible(visible));
  let _ = pump_if_idle();
}

pub fn focus(id: u64) {
  with_window(id, |window| window.focus_window());
  let _ = pump_if_idle();
}

pub fn is_maximized(id: u64) -> Option<bool> {
  with_window(id, |window| window.is_maximized())
}

pub fn set_always_on_top(id: u64, enabled: bool) {
  let level = if enabled {
    WindowLevel::AlwaysOnTop
  } else {
    WindowLevel::Normal
  };
  with_window(id, |window| window.set_window_level(level));
}

pub fn set_resizable(id: u64, enabled: bool) {
  with_window(id, |window| window.set_resizable(enabled));
}

/// Starts the OS loop when tray or dock code needs `NSApp` to be running.
pub fn ensure_running() -> Result<(), String> {
  ensure_loop()?;
  let _ = pump(Some(Duration::ZERO));
  Ok(())
}

/// Signals the first open OS window only.
#[cfg(not(target_os = "macos"))]
pub fn request_attention(critical: bool) -> bool {
  let kind = if critical {
    UserAttentionType::Critical
  } else {
    UserAttentionType::Informational
  };
  for id in inbox::ids() {
    if with_window(id, |window| {
      window.request_user_attention(Some(kind));
    })
    .is_some()
    {
      return true;
    }
  }
  false
}

fn pump_if_idle() -> bool {
  if session::headless() || IN_PUMP.with(|flag| flag.get()) {
    return false;
  }
  pump(Some(Duration::ZERO));
  true
}

fn origin_of(window: &Window) -> Option<FrameOrigin> {
  let scale = positive_scale(window.scale_factor());
  let outer = window.outer_position().ok()?.to_logical::<f64>(scale);
  let inner = window.inner_position().ok()?.to_logical::<f64>(scale);
  Some(FrameOrigin {
    outer_x: outer.x,
    outer_y: outer.y,
    inner_x: inner.x,
    inner_y: inner.y,
  })
}

fn chrome_of(window: &Window) -> Option<(f64, f64)> {
  let scale = positive_scale(window.scale_factor());
  let outer = window.outer_size().to_logical::<f64>(scale);
  let inner = window.inner_size().to_logical::<f64>(scale);
  let width = outer.width - inner.width;
  let height = outer.height - inner.height;
  if width.is_finite() && height.is_finite() {
    Some((width, height))
  } else {
    None
  }
}

pub(crate) fn positive_scale(scale: f64) -> f64 {
  if scale.is_finite() && scale > 0.0 {
    scale
  } else {
    1.0
  }
}

fn chrome_attributes(
  request: &PendingWindow,
) -> winit::window::WindowAttributes {
  let level = if request.always_on_top {
    WindowLevel::AlwaysOnTop
  } else {
    WindowLevel::Normal
  };
  let mut attributes = Window::default_attributes()
    .with_title(request.title.as_str())
    .with_inner_size(LogicalSize::new(request.width, request.height))
    .with_resizable(request.resizable)
    .with_decorations(request.decorations)
    .with_active(request.active)
    .with_visible(request.visible)
    .with_maximized(request.maximized)
    .with_transparent(request.transparent)
    .with_window_level(level);
  if let Some((x, y)) = request.position {
    attributes = attributes.with_position(LogicalPosition::new(x, y));
  }
  if let Some(size) = inner_bound(request.min_width, request.min_height, 0.0) {
    attributes =
      attributes.with_min_inner_size(LogicalSize::new(size.0, size.1));
  }
  if let Some(size) =
    inner_bound(request.max_width, request.max_height, 100_000.0)
  {
    attributes =
      attributes.with_max_inner_size(LogicalSize::new(size.0, size.1));
  }
  crate::identity::apply(attributes)
}

/// One optional edge. The missing edge is `fill` so winit still receives a size.
fn inner_bound(
  width: Option<f64>,
  height: Option<f64>,
  fill: f64,
) -> Option<(f64, f64)> {
  if width.is_none() && height.is_none() {
    return None;
  }
  Some((width.unwrap_or(fill), height.unwrap_or(fill)))
}

// Present holds `OS` borrowed. Transparency is read from the canvas present
// hook, so it cannot look that map up again.
static TRANSPARENT_WINDOWS: std::sync::LazyLock<
  std::sync::Mutex<HashSet<u64>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

pub fn canvas_is_transparent(canvas_id: u64) -> bool {
  let windows = TRANSPARENT_WINDOWS.lock().expect("transparent windows");
  if windows.contains(&canvas_id) {
    return true;
  }
  windows
    .iter()
    .any(|id| crate::surface::canvas_for_window(*id) == Some(canvas_id))
}

fn note_refresh_from(window: &Window, id: u64) {
  inbox::set_frame_interval(id, monitor_interval(window));
}

fn monitor_interval(window: &Window) -> Duration {
  inbox::interval_from_millihertz(monitor_millihertz(window))
}

fn monitor_millihertz(window: &Window) -> Option<u32> {
  #[cfg(target_os = "macos")]
  if let Some(rate) = frame_link::maximum_millihertz(window) {
    return Some(rate);
  }
  window
    .current_monitor()
    .or_else(|| window.primary_monitor())
    .and_then(|monitor| monitor.refresh_rate_millihertz())
}

/// Keeps a window's display link matched to its animation frames.
///
/// `CAMetalLayer` has no frame-rate property on macOS. A variable-refresh
/// display stays below its maximum until a `CADisplayLink` requests that
/// rate. The callback does not draw. The window still presents from its
/// rendering update, and Fifo presentation still waits for vertical sync.
#[cfg(target_os = "macos")]
mod frame_link {
  use std::cell::RefCell;
  use std::time::Duration;

  use std::collections::HashMap;

  use objc2::rc::Retained;
  use objc2::runtime::{AnyObject, NSObject};
  use objc2::{AnyThread, define_class, msg_send, sel};
  use objc2_app_kit::NSView;
  use objc2_foundation::{NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes};
  use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
  use winit::window::Window;

  use super::monitor_interval;
  use crate::surface::inbox;

  define_class!(
    #[unsafe(super(NSObject))]
    #[ivars = ()]
    #[name = "YuzukoFrameLink"]
    struct FrameLinkTarget;

    impl FrameLinkTarget {
      #[unsafe(method(onDisplayLink:))]
      fn on_display_link(&self, link: &AnyObject) {
        let Some(id) = owner(link) else {
          return;
        };
        // This fire is the refresh that starts the cycle. The callbacks
        // run when the event loop next turns, before that frame is submitted.
        if inbox::note_display_refresh(id, std::time::Instant::now()) {
          super::wake_loop();
        }
      }
    }
  );

  impl FrameLinkTarget {
    fn new() -> Retained<Self> {
      let this = Self::alloc().set_ivars(());
      unsafe { msg_send![super(this), init] }
    }
  }

  thread_local! {
    static TARGET: RefCell<Option<Retained<FrameLinkTarget>>> =
      const { RefCell::new(None) };
    static LINKS: RefCell<HashMap<usize, u64>> = RefCell::new(HashMap::new());
  }

  fn link_key(link: &AnyObject) -> usize {
    std::ptr::from_ref(link) as usize
  }

  fn remember(link: &AnyObject, id: u64) {
    LINKS.with(|links| {
      links.borrow_mut().insert(link_key(link), id);
    });
  }

  fn forget(link: &AnyObject) {
    LINKS.with(|links| {
      links.borrow_mut().remove(&link_key(link));
    });
  }

  fn owner(link: &AnyObject) -> Option<u64> {
    LINKS.with(|links| links.borrow().get(&link_key(link)).copied())
  }

  fn target() -> Retained<FrameLinkTarget> {
    TARGET.with(|slot| {
      let mut slot = slot.borrow_mut();
      if let Some(target) = slot.as_ref() {
        return target.clone();
      }
      let target = FrameLinkTarget::new();
      *slot = Some(target.clone());
      target
    })
  }

  pub(super) fn maximum_millihertz(window: &Window) -> Option<u32> {
    let screen = ns_window(window)?.screen()?;
    if !screen.respondsToSelector(sel!(maximumFramesPerSecond)) {
      return None;
    }
    let fps = screen.maximumFramesPerSecond();
    u32::try_from(fps)
      .ok()
      .filter(|fps| *fps > 0)
      .map(|fps| fps.saturating_mul(1000))
  }

  pub(super) fn sync(host: &mut super::HostWindow) {
    if !inbox::frame_armed(host.surface_id) {
      invalidate(&mut host.frame_link);
      return;
    }
    if host.frame_link.is_none() {
      host.frame_link = make(&host.window);
    }
    let Some(link) = host.frame_link.as_ref() else {
      // No link, so a timestamp is the only way to start the cycle.
      inbox::fall_back_to_timer(host.surface_id);
      return;
    };
    remember(link, host.surface_id);
    set_rate(link, monitor_interval(&host.window));
  }

  pub(super) fn invalidate(slot: &mut Option<Retained<AnyObject>>) {
    let Some(link) = slot.take() else {
      return;
    };
    forget(&link);
    let _: () = unsafe { msg_send![&*link, invalidate] };
  }

  fn make(window: &Window) -> Option<Retained<AnyObject>> {
    let ns_window = ns_window(window)?;
    let selector = sel!(displayLinkWithTarget:selector:);
    if !ns_window.respondsToSelector(selector) {
      return None;
    }
    let target = target();
    let callback = sel!(onDisplayLink:);
    let link: Option<Retained<AnyObject>> = unsafe {
      msg_send![
        &*ns_window,
        displayLinkWithTarget: &*target,
        selector: callback
      ]
    };
    let link = link?;
    let run_loop = NSRunLoop::mainRunLoop();
    let mode = unsafe { NSRunLoopCommonModes };
    let _: () =
      unsafe { msg_send![&*link, addToRunLoop: &*run_loop, forMode: mode] };
    Some(link)
  }

  fn set_rate(link: &AnyObject, interval: Duration) {
    let selector = sel!(setPreferredFrameRateRange:);
    let responds: objc2::runtime::Bool =
      unsafe { msg_send![link, respondsToSelector: selector] };
    if !responds.as_bool() {
      return;
    }
    let hz = (1_000_000_000.0 / interval.as_nanos().max(1) as f64) as f32;
    let range = FrameRateRange {
      minimum: hz,
      maximum: hz,
      preferred: hz,
    };
    let _: () = unsafe { msg_send![link, setPreferredFrameRateRange: range] };
  }

  fn ns_window(window: &Window) -> Option<Retained<objc2_app_kit::NSWindow>> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
      return None;
    };
    let view =
      unsafe { Retained::retain(appkit.ns_view.as_ptr() as *mut NSView) }?;
    view.window()
  }

  #[repr(C)]
  #[derive(Clone, Copy)]
  struct FrameRateRange {
    minimum: f32,
    maximum: f32,
    preferred: f32,
  }

  // `CAFrameRateRange` is three floats. `@encode` is `{CAFrameRateRange=fff}`.
  unsafe impl objc2::encode::Encode for FrameRateRange {
    const ENCODING: objc2::Encoding = objc2::Encoding::Struct(
      "CAFrameRateRange",
      &[
        <f32 as objc2::encode::Encode>::ENCODING,
        <f32 as objc2::encode::Encode>::ENCODING,
        <f32 as objc2::encode::Encode>::ENCODING,
      ],
    );
  }
}

fn center_window(window: &Window) {
  let Some(monitor) = window
    .current_monitor()
    .or_else(|| window.primary_monitor())
  else {
    return;
  };
  let mon_pos = monitor.position();
  let mon_size = monitor.size();
  let outer = window.outer_size();
  let x = mon_pos.x + (mon_size.width as i32 - outer.width as i32) / 2;
  let y = mon_pos.y + (mon_size.height as i32 - outer.height as i32) / 2;
  window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

/// Canonical cursor keyword, or `None` when `name` is not a CSS cursor.
pub fn canonical_cursor(name: &str) -> Option<String> {
  let name = name.trim().to_ascii_lowercase();
  if name == "none" {
    return Some(name);
  }
  CursorIcon::from_str(&name).ok()?;
  Some(name)
}

pub fn set_cursor(id: u64, name: &str) {
  let Some(name) = canonical_cursor(name) else {
    return;
  };
  let locked = LOCKED.with(|locked| locked.get()) == Some(id);
  with_window(id, |window| apply_cursor(window, &name, locked));
}

pub fn resize(id: u64, width: f64, height: f64) {
  with_window(id, |window| {
    let _ = window.request_inner_size(LogicalSize::new(width, height));
  });
}

pub fn set_ime(id: u64, allowed: bool) {
  with_window(id, |window| window.set_ime_allowed(allowed));
}

pub fn set_caret(id: u64, x: f64, y: f64, width: f64, height: f64) {
  with_window(id, |window| {
    window.set_ime_cursor_area(
      LogicalPosition::new(x, y),
      LogicalSize::new(width, height),
    );
  });
}

pub fn lock_pointer(id: u64) -> Result<(), String> {
  if !inbox::contains(id) {
    return Err("The surface is closed.".to_string());
  }
  if let Some(holder) = LOCKED.with(|locked| locked.get())
    && holder != id
  {
    return Err("The pointer is locked on another surface.".to_string());
  }
  if !session::headless() {
    let grabbed = with_window(id, |window| {
      window
        .set_cursor_grab(CursorGrabMode::Locked)
        .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
        .is_ok()
    });
    if grabbed != Some(true) {
      return Err("The pointer could not be locked.".to_string());
    }
    with_window(id, |window| window.set_cursor_visible(false));
  }
  LOCKED.with(|locked| locked.set(Some(id)));
  Ok(())
}

pub fn unlock_pointer(id: u64) {
  if LOCKED.with(|locked| locked.get()) != Some(id) {
    return;
  }
  LOCKED.with(|locked| locked.set(None));
  with_window(id, |window| {
    let _ = window.set_cursor_grab(CursorGrabMode::None);
    window.set_cursor_visible(true);
  });
}

pub fn set_fullscreen(id: u64, enabled: bool) -> Result<(), String> {
  if !inbox::contains(id) {
    return Err("The surface is closed.".to_string());
  }
  with_window(id, |window| {
    window.set_fullscreen(enabled.then_some(Fullscreen::Borderless(None)));
  });
  Ok(())
}

pub fn request_redraw(id: u64) {
  with_window(id, |window| window.request_redraw());
}

/// `true` when a drawable was presented.
pub fn present(id: u64) -> bool {
  if session::headless() {
    return false;
  }
  OS.with(|slot| {
    let mut guard = slot.borrow_mut();
    let Some(os) = guard.as_mut() else {
      return false;
    };
    let Some(window_id) = os.app.by_surface.get(&id).copied() else {
      return false;
    };
    os.app.present_window(window_id)
  })
}

pub fn close_all() {
  let ids = OS.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .map(|os| os.app.by_surface.keys().copied().collect::<Vec<_>>())
      .unwrap_or_default()
  });
  for id in ids {
    close(id);
  }
}

pub fn shutdown() {
  close_all();
  LOCKED.with(|locked| locked.set(None));
  // A `--watch` restart cannot build a second `EventLoop` in this process.
  if yuzuko_core::retain_host_loop() {
    return;
  }
  yuzuko_core::set_task_waker(None);
  PROXY.with(|slot| *slot.borrow_mut() = None);
  OS.with(|slot| {
    *slot.borrow_mut() = None;
  });
}

#[cfg(target_os = "macos")]
fn wake_loop() {
  PROXY.with(|slot| {
    if let Some(proxy) = slot.borrow().as_ref() {
      let _ = proxy.send_event(Wake);
    }
  });
}

pub fn pump(timeout: Option<Duration>) -> bool {
  if session::headless() && OS.with(|slot| slot.borrow().is_none()) {
    return false;
  }
  if IN_PUMP.with(|flag| flag.get()) {
    return true;
  }
  OS.with(|slot| {
    let mut slot = slot.borrow_mut();
    let Some(os) = slot.as_mut() else {
      return false;
    };
    IN_PUMP.with(|flag| flag.set(true));
    let _guard = PumpGuard;
    let OsLoop {
      event_loop, app, ..
    } = os;
    // GLib events do not wake winit, so a GTK user bounds the sleep.
    #[cfg(target_os = "linux")]
    let timeout = if crate::shell::gtk_loop::active() {
      const GLIB_SLICE: Duration = Duration::from_millis(16);
      Some(timeout.map_or(GLIB_SLICE, |wait| wait.min(GLIB_SLICE)))
    } else {
      timeout
    };
    // Runtime code never asks winit to exit, so `Exit` means the display
    // connection failed. Pumping again would restart winit's loop on a dead
    // connection and spin.
    let status = event_loop.pump_app_events(timeout, app);
    if let PumpStatus::Exit(code) = status {
      lose_connection(slot.take(), code);
      return true;
    }
    #[cfg(target_os = "linux")]
    crate::shell::gtk_loop::drain();
    true
  })
}

fn ensure_loop() -> Result<(), String> {
  if LOST.with(Cell::get) {
    return Err("The connection to the window system was lost.".to_string());
  }
  if OS.with(|slot| slot.borrow().is_some()) {
    return Ok(());
  }
  #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
  let mut builder = EventLoop::<Wake>::with_user_event();
  // winit's X11 backend panics when it cannot load libxkbcommon-x11. Without
  // that library only Wayland is tried, so a missing window system is an
  // error instead of an abort.
  #[cfg(target_os = "linux")]
  let x11_missing = xkbcommon_dl::x11::xkbcommon_x11_option().is_none();
  #[cfg(target_os = "linux")]
  if x11_missing {
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    builder.with_wayland();
  }
  let event_loop = builder.build().map_err(|error| {
    #[cfg(target_os = "linux")]
    if x11_missing {
      return format!(
        "{error}. X11 was not tried because libxkbcommon-x11.so.0 could not be loaded."
      );
    }
    error.to_string()
  })?;
  let proxy = event_loop.create_proxy();
  PROXY.with(|slot| *slot.borrow_mut() = Some(proxy.clone()));
  let waker = proxy.clone();
  #[cfg(feature = "accessibility")]
  let action_proxy = proxy.clone();
  yuzuko_core::set_task_waker(Some(Arc::new(move || {
    let _ = waker.send_event(Wake);
  })));
  OS.with(|slot| {
    *slot.borrow_mut() = Some(OsLoop {
      event_loop,
      proxy,
      app: App {
        pending: Vec::new(),
        windows: HashMap::new(),
        by_surface: HashMap::new(),
        errors: HashMap::new(),
        instance: None,
        gpu: None,
        gpu_failed: false,
        modifiers: ModifiersState::empty(),
        cursor: PhysicalCursor {
          x: 0.0,
          y: 0.0,
          valid: false,
        },
        #[cfg(feature = "accessibility")]
        proxy: action_proxy,
      },
    });
  });
  Ok(())
}

/// The display connection ended, for example when the Wayland compositor
/// or X server went away. Every window closes the way a destroyed window
/// does, and the event loop is dropped. winit's Wayland backend keeps a
/// `pump_events` monitor thread that spins on a dead socket, printing a
/// wayland-backend error each turn, until the `EventLoop` is dropped. winit
/// does not allow a second `EventLoop`, so the runtime does not reconnect.
fn lose_connection(os: Option<OsLoop>, code: i32) {
  LOST.with(|lost| lost.set(true));
  yuzuko_core::set_task_waker(None);
  PROXY.with(|slot| *slot.borrow_mut() = None);
  let Some(mut os) = os else {
    return;
  };
  let ids = os
    .app
    .by_surface
    .drain()
    .map(|(id, _)| id)
    .chain(os.app.pending.drain(..).map(|pending| pending.id))
    .collect::<Vec<_>>();
  os.app.windows.clear();
  for id in ids {
    inbox::push(id, Raw::Close);
  }
  eprintln!(
    "error: The connection to the window system was lost (status {code})."
  );
}

fn take_error(id: u64) -> Option<String> {
  OS.with(|slot| {
    slot
      .borrow_mut()
      .as_mut()
      .and_then(|os| os.app.errors.remove(&id))
  })
}

fn has_window(id: u64) -> bool {
  OS.with(|slot| {
    slot
      .borrow()
      .as_ref()
      .is_some_and(|os| os.app.by_surface.contains_key(&id))
  })
}

#[cfg(target_os = "windows")]
pub fn focused_hwnd() -> Option<isize> {
  let id = crate::activation::focused_id()?;
  with_window(id, hwnd_of).flatten()
}

#[cfg(target_os = "windows")]
fn hwnd_of(window: &Window) -> Option<isize> {
  use raw_window_handle::HasWindowHandle;
  let handle = window.window_handle().ok()?;
  match handle.as_raw() {
    raw_window_handle::RawWindowHandle::Win32(win) => Some(win.hwnd.get()),
    _ => None,
  }
}

/// Starts a window's frames on the vertical blank of its monitor.
#[cfg(target_os = "windows")]
mod vertical_blank {
  use std::sync::{Arc, Mutex};

  use crate::surface::inbox;
  use crate::vblank::{Source, Waker};

  pub(super) fn sync(host: &mut super::HostWindow) {
    let id = host.surface_id;
    if !inbox::frame_armed(id) {
      if let Some(source) = host.vblank.as_ref() {
        source.disarm();
      }
      return;
    }
    let Some(hwnd) = super::hwnd_of(&host.window) else {
      inbox::fall_back_to_timer(id);
      return;
    };
    // Read on every arm, so the frame after a move waits on the new monitor.
    let monitor = crate::vblank::monitor_of(hwnd);
    if host.vblank.is_none() {
      host.vblank = waker().and_then(|wake| Source::start(id, monitor, wake));
    }
    let armed = host
      .vblank
      .as_ref()
      .is_some_and(|source| source.arm(monitor));
    if !armed {
      // No vertical blank can be read. A timestamp is the only way to start
      // the cycle.
      inbox::fall_back_to_timer(id);
    }
  }

  fn waker() -> Option<Waker> {
    let proxy = super::PROXY.with(|slot| slot.borrow().clone())?;
    let proxy = Mutex::new(proxy);
    Some(Arc::new(move || {
      if let Ok(proxy) = proxy.lock() {
        let _ = proxy.send_event(super::Wake);
      }
    }))
  }
}

/// Starts a Wayland window's frames on the compositor's frame callback.
///
/// A present asks for a frame callback through `pre_present_notify`, and
/// winit holds a requested redraw until that callback arrives. An armed
/// frame requests that redraw and starts its cycle when it is delivered.
/// X11 has no such signal, so an X11 window uses the timer.
#[cfg(target_os = "linux")]
mod frame_callback {
  use std::cell::Cell;
  use std::time::Instant;

  use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
  use winit::window::Window;

  use crate::surface::inbox;

  pub(super) struct State {
    wayland: bool,
    /// A present since the last refresh asked for a frame callback.
    requested: Cell<bool>,
    /// The armed frame waits for the redraw that callback releases.
    awaiting: Cell<bool>,
  }

  impl State {
    pub(super) fn new(window: &Window) -> Self {
      let wayland = window.window_handle().is_ok_and(|handle| {
        matches!(handle.as_raw(), RawWindowHandle::Wayland(_))
      });
      Self {
        wayland,
        requested: Cell::new(false),
        awaiting: Cell::new(false),
      }
    }

    pub(super) fn note_present(&self) {
      self.requested.set(true);
    }
  }

  pub(super) fn sync(host: &super::HostWindow) {
    let state = &host.frame_callback;
    let id = host.surface_id;
    if !inbox::frame_armed(id) {
      state.awaiting.set(false);
      return;
    }
    if !state.wayland {
      inbox::fall_back_to_timer(id);
      return;
    }
    if state.awaiting.replace(true) {
      return;
    }
    host.window.request_redraw();
  }

  /// `true` when this redraw is the one an armed frame waited for.
  pub(super) fn on_redraw(host: &super::HostWindow) -> bool {
    let state = &host.frame_callback;
    if !state.awaiting.replace(false) {
      return false;
    }
    if state.requested.replace(false) {
      inbox::note_display_refresh(host.surface_id, Instant::now());
    } else {
      // Nothing was presented, so no callback was pending and winit
      // delivered the redraw at once. Wait one period instead.
      inbox::fall_back_to_timer(host.surface_id);
    }
    true
  }
}

pub(crate) fn with_window<T>(
  id: u64,
  body: impl FnOnce(&Window) -> T,
) -> Option<T> {
  OS.with(|slot| {
    let slot = slot.borrow();
    let os = slot.as_ref()?;
    let window_id = os.app.by_surface.get(&id)?;
    let host = os.app.windows.get(window_id)?;
    Some(body(&host.window))
  })
}

fn apply_cursor(window: &Window, name: &str, locked: bool) {
  window.set_cursor_visible(name != "none" && !locked);
  if let Ok(icon) = CursorIcon::from_str(name) {
    window.set_cursor(icon);
  }
}

impl App {
  fn create_pending(&mut self, event_loop: &ActiveEventLoop) {
    let pending = std::mem::take(&mut self.pending);
    for request in pending {
      let attributes = chrome_attributes(&request);
      // AccessKit attaches before the window is shown for the first time.
      #[cfg(feature = "accessibility")]
      let attributes = attributes.with_visible(false);
      match event_loop.create_window(attributes) {
        Ok(window) => {
          if request.position.is_none() {
            center_window(&window);
          }
          self.attach(
            event_loop,
            request.id,
            window,
            request.transparent,
            request.visible,
            request.title,
          );
        }
        Err(error) => {
          self.errors.insert(request.id, error.to_string());
        }
      }
    }
  }

  fn attach(
    &mut self,
    event_loop: &ActiveEventLoop,
    id: u64,
    window: Window,
    transparent: bool,
    visible: bool,
    title: String,
  ) {
    #[cfg(feature = "accessibility")]
    let adapter = {
      let scale = window.scale_factor();
      let scale = if scale.is_finite() && scale > 0.0 {
        scale
      } else {
        1.0
      };
      let physical = window.inner_size();
      crate::a11y::note_viewport(
        id,
        title,
        physical.width as f64 / scale,
        physical.height as f64 / scale,
        scale,
      );
      accesskit_winit::Adapter::with_direct_handlers(
        event_loop,
        &window,
        InitialTree { id },
        ActionBridge {
          proxy: self.proxy.clone(),
        },
        IgnoreDeactivation,
      )
    };
    #[cfg(not(feature = "accessibility"))]
    let _ = (event_loop, visible, &title);
    if let Some(theme) = window.theme() {
      crate::media::prefs::note_scheme(theme == winit::window::Theme::Dark);
    }
    let window_id = window.id();
    let surface = self.make_surface(&window);
    #[cfg(target_os = "linux")]
    let frame_callback = frame_callback::State::new(&window);
    self.windows.insert(
      window_id,
      HostWindow {
        #[cfg(feature = "accessibility")]
        adapter: Some(adapter),
        surface,
        window,
        surface_id: id,
        transparent,
        configured: false,
        copy_src: false,
        #[cfg(target_os = "macos")]
        frame_link: None,
        #[cfg(target_os = "windows")]
        vblank: None,
        #[cfg(target_os = "linux")]
        frame_callback,
      },
    );
    self.by_surface.insert(id, window_id);
    if transparent {
      TRANSPARENT_WINDOWS
        .lock()
        .expect("transparent windows")
        .insert(id);
    }
    #[cfg(feature = "accessibility")]
    if let Some(host) = self.windows.get(&window_id) {
      host.window.set_visible(visible);
    }
    self.publish_size(window_id);
    self.configure_surface(window_id);
    self.present_window(window_id);
    self.note_refresh(window_id);
  }

  fn make_surface(
    &mut self,
    window: &Window,
  ) -> Option<wgpu::Surface<'static>> {
    if self.instance.is_none() {
      // `ensure` leaks the process device. A private instance is dropped
      // after the window, and wgpu's GLES backend then panics on Windows.
      let _ = crate::gpu::ensure();
      if let Some(instance) = crate::gpu::cloned_instance() {
        self.instance = Some(instance);
      }
    }
    let instance = self.instance.get_or_insert_with(|| {
      wgpu::Instance::new(crate::gpu::instance_descriptor())
    });
    // The instance is created without a display handle. wgpu 29 then rejects
    // `from_window`, which leaves that handle empty, and the window stays the
    // unpainted view color. The window itself has the display handle.
    let target = match unsafe {
      wgpu::SurfaceTargetUnsafe::from_display_and_window(window, window)
    } {
      Ok(target) => target,
      Err(error) => {
        eprintln!("yuzuko: window surface: {error}");
        return None;
      }
    };
    let surface = match unsafe { instance.create_surface_unsafe(target) } {
      Ok(surface) => surface,
      Err(error) => {
        eprintln!("yuzuko: window surface: {error}");
        return None;
      }
    };
    // Safety: `HostWindow` drops this surface before its window.
    Some(unsafe {
      std::mem::transmute::<wgpu::Surface<'_>, wgpu::Surface<'static>>(surface)
    })
  }

  fn ensure_gpu(&mut self, window_id: WindowId) -> bool {
    if self.gpu.is_some() {
      return true;
    }
    if self.gpu_failed {
      return false;
    }
    let built = build_gpu(self.instance.as_ref(), self.windows.get(&window_id));
    match built {
      Ok(Some(gpu)) => {
        self.gpu = Some(gpu);
        true
      }
      Ok(None) => false,
      Err(message) => {
        self.note_gpu_failure(&message);
        false
      }
    }
  }

  fn note_gpu_failure(&mut self, message: &str) {
    if !self.gpu_failed {
      eprintln!("yuzuko: window will not clear: {message}");
    }
    self.gpu_failed = true;
  }

  fn note_refresh(&mut self, window_id: WindowId) {
    let Some(id) = self.windows.get(&window_id).map(|host| host.surface_id)
    else {
      return;
    };
    if let Some(host) = self.windows.get(&window_id) {
      note_refresh_from(&host.window, id);
    }
    #[cfg(target_os = "macos")]
    self.sync_link(window_id);
  }

  /// `false` when the window does not exist yet.
  fn sync_link(&mut self, window_id: WindowId) -> bool {
    let Some(host) = self.windows.get_mut(&window_id) else {
      return false;
    };
    #[cfg(target_os = "macos")]
    frame_link::sync(host);
    #[cfg(target_os = "windows")]
    vertical_blank::sync(host);
    #[cfg(target_os = "linux")]
    frame_callback::sync(host);
    #[cfg(not(any(
      target_os = "macos",
      target_os = "windows",
      target_os = "linux"
    )))]
    inbox::fall_back_to_timer(host.surface_id);
    true
  }

  fn publish_size(&mut self, window_id: WindowId) {
    let (id, size) = {
      let Some(host) = self.windows.get(&window_id) else {
        return;
      };
      let scale = host.window.scale_factor();
      let physical = host.window.inner_size();
      let scale = if scale.is_finite() && scale > 0.0 {
        scale
      } else {
        1.0
      };
      let size = Size {
        css_width: physical.width as f64 / scale,
        css_height: physical.height as f64 / scale,
        scale,
        bitmap_width: physical.width as f64,
        bitmap_height: physical.height as f64,
      };
      (host.surface_id, size)
    };
    if inbox::set_size(id, size) {
      inbox::push(id, Raw::Resize);
    }
    #[cfg(feature = "accessibility")]
    {
      crate::a11y::note_size(id, size.css_width, size.css_height, size.scale);
      self.refresh_accessible(window_id);
    }
  }

  #[cfg(feature = "accessibility")]
  fn refresh_accessible(&mut self, window_id: WindowId) {
    let Some(id) = self.windows.get(&window_id).map(|host| host.surface_id)
    else {
      return;
    };
    if crate::a11y::is_closed(id) {
      return;
    }
    let Some(host) = self.windows.get_mut(&window_id) else {
      return;
    };
    let HostWindow { adapter, .. } = host;
    if let Some(adapter) = adapter.as_mut() {
      adapter.update_if_active(|| crate::a11y::full_tree(id));
    }
  }

  fn configure_surface(&mut self, window_id: WindowId) {
    if !self.ensure_gpu(window_id) {
      return;
    }
    let Some(surface_id) =
      self.windows.get(&window_id).map(|host| host.surface_id)
    else {
      return;
    };
    let Some(size) = inbox::size(surface_id) else {
      return;
    };
    let width = size.bitmap_width.round() as u32;
    let height = size.bitmap_height.round() as u32;
    if width == 0 || height == 0 {
      return;
    }
    let surface_usages = {
      let gpu = self.gpu.as_ref();
      let surface = self
        .windows
        .get(&window_id)
        .and_then(|host| host.surface.as_ref());
      match (gpu, surface) {
        (Some(gpu), Some(surface)) => {
          Some(surface.get_capabilities(&gpu.adapter).usages)
        }
        _ => None,
      }
    };
    let copy_src = swapchain_readback_enabled()
      && surface_usages
        .is_some_and(|usage| usage.contains(wgpu::TextureUsages::COPY_SRC));
    if swapchain_readback_enabled()
      && surface_usages
        .is_some_and(|usage| !usage.contains(wgpu::TextureUsages::COPY_SRC))
    {
      static ONCE: std::sync::Once = std::sync::Once::new();
      ONCE.call_once(|| {
        eprintln!("yuzuko: swapchain readback is unavailable on this surface");
      });
    }
    let Some(gpu) = self.gpu.as_ref() else {
      return;
    };
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if copy_src {
      usage |= wgpu::TextureUsages::COPY_SRC;
    }
    let config = wgpu::SurfaceConfiguration {
      usage,
      format: gpu.format,
      color_space: gpu.color_space,
      width,
      height,
      present_mode: gpu.present_mode,
      alpha_mode: gpu.alpha,
      view_formats: vec![],
      desired_maximum_frame_latency: 2,
    };
    let Some(host) = self.windows.get_mut(&window_id) else {
      return;
    };
    let Some(surface) = host.surface.as_ref() else {
      return;
    };
    surface.configure(&gpu.device, &config);
    host.configured = true;
    host.copy_src = copy_src;
  }

  /// Presents `frame` and, when this window's swapchain includes `COPY_SRC`,
  /// stores its center pixel. The copy is submitted first and mapped after
  /// present.
  fn present_frame(
    &self,
    window_id: WindowId,
    window_surface: u64,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: wgpu::SurfaceTexture,
    format: wgpu::TextureFormat,
  ) {
    let copy_src = self
      .windows
      .get(&window_id)
      .is_some_and(|host| host.copy_src);
    let read = if copy_src {
      begin_swapchain_read(device, queue, &frame.texture)
    } else {
      None
    };
    queue.present(frame);
    if let Some(read) = read
      && let Some(pixel) = finish_swapchain_read(device, read, format)
    {
      store_swapchain_pixel(window_surface, pixel);
    }
    note_presented(window_surface);
  }

  /// `Err(true)` asks the caller to configure the surface again.
  ///
  /// `notify` is for the drawable that will be presented. A probe that is
  /// discarded must not tell the window a present is starting.
  fn acquire_drawable(
    &self,
    window_id: WindowId,
    width: u32,
    height: u32,
    notify: bool,
  ) -> Result<wgpu::SurfaceTexture, bool> {
    let Some(host) = self.windows.get(&window_id) else {
      return Err(false);
    };
    if notify {
      host.window.pre_present_notify();
      #[cfg(target_os = "linux")]
      host.frame_callback.note_present();
    }
    let Some(surface) = host.surface.as_ref() else {
      return Err(false);
    };
    match surface.get_current_texture() {
      wgpu::CurrentSurfaceTexture::Success(frame)
      | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
        let size = frame.texture.size();
        if size.width == width && size.height == height {
          Ok(frame)
        } else {
          Err(true)
        }
      }
      wgpu::CurrentSurfaceTexture::Lost
      | wgpu::CurrentSurfaceTexture::Outdated => Err(true),
      wgpu::CurrentSurfaceTexture::Timeout
      | wgpu::CurrentSurfaceTexture::Occluded
      | wgpu::CurrentSurfaceTexture::Validation => Err(false),
    }
  }

  fn present_window(&mut self, window_id: WindowId) -> bool {
    if self.gpu.is_none() {
      self.configure_surface(window_id);
    }
    let Some(host) = self.windows.get(&window_id) else {
      return false;
    };
    let window_surface = host.surface_id;
    let surface_id = crate::surface::canvas_for_window(window_surface)
      .unwrap_or(window_surface);
    let transparent = host.transparent;
    // Without a device, or before the first non-empty size, the surface was
    // never configured and has no texture to present.
    if !host.configured {
      return false;
    }
    let Some(size) = inbox::size(window_surface) else {
      return false;
    };
    let width = size.bitmap_width.round() as u32;
    let height = size.bitmap_height.round() as u32;
    if width == 0 || height == 0 {
      return false;
    }
    let Some(gpu) = self.gpu.as_ref() else {
      return false;
    };
    let device = gpu.device.clone();
    let queue = gpu.queue.clone();
    let adapter = gpu.adapter.clone();
    let probe_drawable = gpu.probe_drawable;
    let request = crate::canvas::canvas_present_request(surface_id)
      .or_else(|| crate::canvas::webgpu_present_request(surface_id))
      .or_else(|| crate::canvas::webgl_present_request(surface_id))
      .unwrap_or(crate::gpu::PresentRequest::SrgbUnorm8);
    let Some(choice) = self.windows.get(&window_id).and_then(|host| {
      host.surface.as_ref().map(|surface| {
        let caps = surface.get_capabilities(&adapter);
        crate::gpu::choose_present(&caps, request)
      })
    }) else {
      return false;
    };
    let Some(choice) = choice else {
      return false;
    };
    // Reconfigure before the probe acquire and before rasterizing. The format
    // passed to present has to be the one the swapchain was just given.
    if self.gpu.as_ref().is_some_and(|gpu| {
      gpu.format != choice.format || gpu.color_space != choice.color_space
    }) {
      if let Some(gpu) = self.gpu.as_mut() {
        gpu.format = choice.format;
        gpu.color_space = choice.color_space;
      }
      self.configure_surface(window_id);
    }
    let format = choice.format;
    let target = choice.target;
    // Refuse the drawable before building the scene. An occluded window, a
    // timeout, or a size change would otherwise rasterize and then discard
    // that scene, and the same turn would build it again. The probe is
    // released before rasterizing: a readback while a swapchain texture is
    // held makes the next drawable time out after about a second. Only a
    // backend that takes the dropped drawable back is probed.
    if probe_drawable {
      match self.acquire_drawable(window_id, width, height, false) {
        Ok(probe) => drop(probe),
        Err(true) => {
          self.configure_surface(window_id);
          return false;
        }
        Err(false) => return false,
      }
    }
    let canvas_ready = crate::canvas::stage_canvas(
      &device, &queue, surface_id, width, height, target,
    );
    let webgpu_ready = !canvas_ready
      && crate::canvas::stage_webgpu(
        &device, &queue, surface_id, width, height, target,
      );
    let webgl_ready = !canvas_ready
      && !webgpu_ready
      && crate::canvas::stage_webgl(
        &device, &queue, surface_id, width, height, target,
      );
    let frame = match self.acquire_drawable(window_id, width, height, true) {
      Ok(frame) => frame,
      Err(true) => {
        crate::canvas::discard_staged();
        self.configure_surface(window_id);
        return false;
      }
      Err(false) => {
        crate::canvas::discard_staged();
        return false;
      }
    };
    let view = frame
      .texture
      .create_view(&wgpu::TextureViewDescriptor::default());
    if canvas_ready
      && crate::canvas::present_canvas(
        &device, &queue, &view, surface_id, width, height, format,
      )
    {
      self.present_frame(
        window_id,
        window_surface,
        &device,
        &queue,
        frame,
        format,
      );
      // The staged bitmap is on screen. A later redraw can present again,
      // but this change is done.
      crate::surface::clear_canvas_present(surface_id);
      return true;
    }
    if webgpu_ready
      && crate::canvas::present_webgpu(
        &device, &queue, &view, surface_id, width, height, format,
      )
    {
      self.present_frame(
        window_id,
        window_surface,
        &device,
        &queue,
        frame,
        format,
      );
      return true;
    }
    if webgl_ready
      && crate::canvas::present_webgl(
        &device, &queue, &view, surface_id, width, height, format,
      )
    {
      self.present_frame(
        window_id,
        window_surface,
        &device,
        &queue,
        frame,
        format,
      );
      // The drawing buffer is discarded only after the swapchain presents.
      // Clearing the dirty mark stops the next turn from showing that discard.
      crate::canvas::webgl_presented(surface_id);
      crate::surface::clear_canvas_present(surface_id);
      return true;
    }
    crate::canvas::discard_staged();
    let mut encoder =
      device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yuzuko-clear"),
      });
    {
      let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
          view: &view,
          depth_slice: None,
          resolve_target: None,
          ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color {
              r: 0.0,
              g: 0.0,
              b: 0.0,
              a: if transparent { 0.0 } else { 1.0 },
            }),
            store: wgpu::StoreOp::Store,
          },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
    }
    queue.submit([encoder.finish()]);
    self.present_frame(
      window_id,
      window_surface,
      &device,
      &queue,
      frame,
      format,
    );
    // The canvas was not shown. Leave its dirty mark so a later turn retries
    // without presenting twice in this one.
    true
  }

  fn on_window(&mut self, window_id: WindowId, event: WindowEvent) {
    let Some(id) = self.windows.get(&window_id).map(|host| host.surface_id)
    else {
      return;
    };
    #[cfg(feature = "accessibility")]
    if let Some(host) = self.windows.get_mut(&window_id) {
      let HostWindow {
        adapter, window, ..
      } = host;
      if let Some(adapter) = adapter.as_mut() {
        adapter.process_event(window, &event);
      }
    }
    match event {
      WindowEvent::CloseRequested => inbox::push(id, Raw::Close),
      WindowEvent::Destroyed => {
        self.by_surface.remove(&id);
        self.windows.remove(&window_id);
        TRANSPARENT_WINDOWS
          .lock()
          .expect("transparent windows")
          .remove(&id);
        inbox::push(id, Raw::Close);
      }
      WindowEvent::Focused(true) => inbox::push(id, Raw::Focus),
      WindowEvent::Focused(false) => inbox::push(id, Raw::Blur),
      WindowEvent::Occluded(occluded) => {
        inbox::push(id, Raw::Visibility(!occluded));
      }
      WindowEvent::Moved(_) => self.note_refresh(window_id),
      WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
        self.publish_size(window_id);
        self.configure_surface(window_id);
        self.note_refresh(window_id);
      }
      WindowEvent::ThemeChanged(theme) => {
        crate::media::prefs::note_scheme(theme == winit::window::Theme::Dark);
        inbox::push(id, crate::surface::inbox::Raw::Media);
      }
      WindowEvent::RedrawRequested => {
        #[cfg(target_os = "linux")]
        if self
          .windows
          .get(&window_id)
          .is_some_and(frame_callback::on_redraw)
        {
          return;
        }
        let _ = self.present_window(window_id);
      }
      WindowEvent::ModifiersChanged(modifiers) => {
        self.modifiers = modifiers.state();
      }
      WindowEvent::CursorMoved { position, .. } => {
        self.cursor.x = position.x;
        self.cursor.y = position.y;
        self.cursor.valid = true;
        if LOCKED.with(|locked| locked.get()) == Some(id) {
          return;
        }
        inbox::push(
          id,
          Raw::Pointer(self.pointer_at(window_id, PointerKind::Move, -1)),
        );
      }
      WindowEvent::MouseInput { state, button, .. } => {
        let kind = if state == ElementState::Pressed {
          PointerKind::Down
        } else {
          PointerKind::Up
        };
        inbox::push(
          id,
          Raw::Pointer(self.pointer_at(window_id, kind, mouse_button(button))),
        );
      }
      WindowEvent::MouseWheel { delta, .. } => {
        if let Some(wheel) = self.wheel_at(window_id, delta) {
          inbox::push(id, Raw::Wheel(wheel));
        }
      }
      WindowEvent::KeyboardInput {
        event,
        is_synthetic,
        ..
      } => {
        if is_synthetic {
          return;
        }
        inbox::push(id, Raw::Key(key_event(&event, self.modifiers)));
      }
      WindowEvent::Ime(ime) => {
        if !inbox::ime_allowed(id) {
          return;
        }
        if let Some(raw) = map_ime(ime) {
          inbox::push(id, Raw::Ime(raw));
        }
      }
      WindowEvent::DroppedFile(path) => {
        push_file(id, FilePhase::Drop, path);
      }
      WindowEvent::HoveredFile(path) => {
        push_file(id, FilePhase::Hover, path);
      }
      WindowEvent::HoveredFileCancelled => {
        inbox::push(id, Raw::FileCancel);
      }
      WindowEvent::Touch(touch) => {
        let kind = match touch.phase {
          winit::event::TouchPhase::Started => PointerKind::Down,
          winit::event::TouchPhase::Moved => PointerKind::Move,
          winit::event::TouchPhase::Ended => PointerKind::Up,
          winit::event::TouchPhase::Cancelled => PointerKind::Cancel,
        };
        let mut pointer = self.pointer_at(
          window_id,
          kind,
          if kind == PointerKind::Move { -1 } else { 0 },
        );
        pointer.pointer_type = "touch".to_string();
        pointer.pointer_id = 2 + (touch.id as u32 % 1_000_000) as i32;
        pointer.x = touch.location.x;
        pointer.y = touch.location.y;
        if let Some(force) = touch.force {
          pointer.pressure = Some(force.normalized().clamp(0.0, 1.0));
        }
        let (x, y, screen_x, screen_y) = point_of(
          self.windows.get(&window_id).map(|host| &host.window),
          touch.location.x,
          touch.location.y,
        );
        pointer.x = x;
        pointer.y = y;
        pointer.screen_x = screen_x;
        pointer.screen_y = screen_y;
        inbox::push(id, Raw::Pointer(pointer));
      }
      _ => {}
    }
  }

  fn pointer_at(
    &self,
    window_id: WindowId,
    kind: PointerKind,
    button: i32,
  ) -> RawPointer {
    let window = self.windows.get(&window_id).map(|host| &host.window);
    let (x, y, screen_x, screen_y) =
      point_of(window, self.cursor.x, self.cursor.y);
    let (ctrl, shift, alt, meta) = modifier_flags(self.modifiers);
    RawPointer {
      kind,
      pointer_id: 1,
      pointer_type: "mouse".to_string(),
      is_primary: true,
      x,
      y,
      screen_x,
      screen_y,
      button,
      pressure: None,
      movement_x: None,
      movement_y: None,
      ctrl,
      shift,
      alt,
      meta,
      tilt_x: 0,
      tilt_y: 0,
      twist: 0,
      width: 1.0,
      height: 1.0,
      tangential: 0.0,
    }
  }

  fn wheel_at(
    &self,
    window_id: WindowId,
    delta: MouseScrollDelta,
  ) -> Option<RawWheel> {
    let window = self.windows.get(&window_id).map(|host| &host.window);
    let scale = window.map(|window| window.scale_factor()).unwrap_or(1.0);
    let scale = if scale.is_finite() && scale > 0.0 {
      scale
    } else {
      1.0
    };
    // winit's positive axis moves content down and right, matching WheelEvent.
    let (delta_x, delta_y, delta_mode) = match delta {
      MouseScrollDelta::LineDelta(x, y) => (f64::from(x), f64::from(y), 1),
      MouseScrollDelta::PixelDelta(position) => {
        (position.x / scale, position.y / scale, 0)
      }
    };
    let (x, y, screen_x, screen_y) =
      point_of(window, self.cursor.x, self.cursor.y);
    let (ctrl, shift, alt, meta) = modifier_flags(self.modifiers);
    Some(RawWheel {
      x,
      y,
      screen_x,
      screen_y,
      delta_x,
      delta_y,
      delta_z: 0.0,
      delta_mode,
      ctrl,
      shift,
      alt,
      meta,
    })
  }

  fn on_motion(&mut self, delta: (f64, f64)) {
    let Some(id) = LOCKED.with(|locked| locked.get()) else {
      return;
    };
    let Some(window_id) = self.by_surface.get(&id).copied() else {
      return;
    };
    let mut pointer = self.pointer_at(window_id, PointerKind::Move, -1);
    pointer.movement_x = Some(delta.0);
    pointer.movement_y = Some(delta.1);
    inbox::push(id, Raw::Pointer(pointer));
  }
}

fn push_file(id: u64, phase: FilePhase, path: std::path::PathBuf) {
  let path = crate::util::absolute_path(path);
  if path.is_empty() {
    return;
  }
  inbox::push(id, Raw::File { phase, path });
}

impl ApplicationHandler<Wake> for App {
  fn resumed(&mut self, event_loop: &ActiveEventLoop) {
    self.create_pending(event_loop);
  }

  fn window_event(
    &mut self,
    _event_loop: &ActiveEventLoop,
    window_id: WindowId,
    event: WindowEvent,
  ) {
    self.on_window(window_id, event);
  }

  fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: Wake) {
    self.create_pending(event_loop);
  }

  fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
    self.create_pending(event_loop);
  }

  fn device_event(
    &mut self,
    _event_loop: &ActiveEventLoop,
    _device_id: winit::event::DeviceId,
    event: DeviceEvent,
  ) {
    if let DeviceEvent::MouseMotion { delta } = event {
      self.on_motion(delta);
    }
  }
}

fn build_gpu(
  instance: Option<&wgpu::Instance>,
  host: Option<&HostWindow>,
) -> Result<Option<Gpu>, String> {
  let Some(instance) = instance else {
    return Ok(None);
  };
  let Some(surface) = host.and_then(|host| host.surface.as_ref()) else {
    return Ok(None);
  };
  let (adapter, device, queue) = if let Some(parts) = crate::gpu::cloned_parts()
  {
    parts
  } else {
    let adapter = pollster::block_on(instance.request_adapter(
      &wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        force_fallback_adapter: false,
        compatible_surface: Some(surface),
        apply_limit_buckets: false,
      },
    ))
    .map_err(|error| error.to_string())?;
    let (device, queue) = crate::gpu::request_device(&adapter)?;
    (adapter, device, queue)
  };
  let probe_drawable = releases_discarded_drawable(adapter.get_info().backend);
  let caps = surface.get_capabilities(&adapter);
  let choice =
    crate::gpu::choose_present(&caps, crate::gpu::PresentRequest::SrgbUnorm8)
      .ok_or_else(|| {
      "The window surface has no presentation format.".to_string()
    })?;
  let present_mode = caps
    .present_modes
    .first()
    .copied()
    .ok_or_else(|| "The window surface has no present mode.".to_string())?;
  let alpha = choose_alpha(&caps.alpha_modes)
    .ok_or_else(|| "The window surface has no alpha mode.".to_string())?;
  Ok(Some(Gpu {
    adapter,
    device,
    queue,
    format: choice.format,
    color_space: choice.color_space,
    present_mode,
    alpha,
    probe_drawable,
  }))
}

fn choose_alpha(
  modes: &[wgpu::CompositeAlphaMode],
) -> Option<wgpu::CompositeAlphaMode> {
  modes
    .iter()
    .copied()
    .find(|mode| *mode == wgpu::CompositeAlphaMode::PreMultiplied)
    .or_else(|| modes.first().copied())
}

/// CSS pixels for a physical window point. The origin is the client area's
/// top-left, and `y` grows downward, matching `PointerEvent`.
fn point_of(
  window: Option<&Window>,
  physical_x: f64,
  physical_y: f64,
) -> (f64, f64, f64, f64) {
  let scale = window.map(|window| window.scale_factor()).unwrap_or(1.0);
  let scale = if scale.is_finite() && scale > 0.0 {
    scale
  } else {
    1.0
  };
  let x = physical_x / scale;
  let y = physical_y / scale;
  let (screen_x, screen_y) =
    match window.and_then(|window| window.inner_position().ok()) {
      Some(origin) => (
        (origin.x as f64 + physical_x) / scale,
        (origin.y as f64 + physical_y) / scale,
      ),
      None => (x, y),
    };
  (x, y, screen_x, screen_y)
}

fn modifier_flags(state: ModifiersState) -> (bool, bool, bool, bool) {
  (
    state.control_key(),
    state.shift_key(),
    state.alt_key(),
    state.super_key(),
  )
}

fn mouse_button(button: MouseButton) -> i32 {
  match button {
    MouseButton::Left => 0,
    MouseButton::Middle => 1,
    MouseButton::Right => 2,
    MouseButton::Back => 3,
    MouseButton::Forward => 4,
    MouseButton::Other(code) => i32::from(code),
  }
}

fn key_event(
  event: &winit::event::KeyEvent,
  modifiers: ModifiersState,
) -> RawKey {
  let (ctrl, shift, alt, meta) = modifier_flags(modifiers);
  RawKey {
    down: event.state == ElementState::Pressed,
    key: keys::key_name(&event.logical_key),
    code: keys::code_name(event.physical_key).to_string(),
    location: keys::location_value(event.location),
    repeat: event.repeat,
    text: event.text.as_ref().map(|text| text.to_string()),
    ctrl,
    shift,
    alt,
    meta,
  }
}

fn map_ime(ime: Ime) -> Option<RawIme> {
  match ime {
    Ime::Enabled => Some(RawIme::Enabled),
    Ime::Preedit(text, _) => Some(RawIme::Preedit(text)),
    Ime::Commit(text) => Some(RawIme::Commit(text)),
    Ime::Disabled => Some(RawIme::Disabled),
  }
}

#[cfg(test)]
mod tests {
  use super::releases_discarded_drawable;

  #[test]
  fn only_metal_probes_the_drawable() {
    assert!(releases_discarded_drawable(wgpu::Backend::Metal));
    assert!(!releases_discarded_drawable(wgpu::Backend::Vulkan));
    assert!(!releases_discarded_drawable(wgpu::Backend::Dx12));
    assert!(!releases_discarded_drawable(wgpu::Backend::Gl));
  }
}

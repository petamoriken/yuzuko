//! `OffscreenCanvas`. Drawing contexts are installed by `yuzuko_canvas`.

use crate::later::Later;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use yuzuko_core::op::{Js, OpError};
use yuzuko_dom::EventTarget;
use yuzuko_macros::op;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
  None,
  TwoD,
  Bitmap,
  WebGpu,
  WebGl,
  WebGl2,
}

/// An `OffscreenCanvas` detached for transfer to another realm.
pub struct CanvasTicket {
  pub width: f64,
  pub height: f64,
  /// Unpremultiplied canvas pixels. Absent when the canvas has no context.
  pub slot: Option<Box<dyn Any + Send>>,
  /// Window whose bitmap this canvas presents, when control was transferred.
  pub placeholder: Option<crate::surface::Placeholder>,
}

pub struct CanvasSnapshot {
  pub width: u32,
  pub height: u32,
  pub display_p3: bool,
  pub float16: bool,
  pub bytes: Vec<u8>,
}

/// A copy of a WebGPU canvas for `drawImage`, `createImageBitmap`, and
/// `transferToImageBitmap`. `Absent` means this id is not a WebGPU context.
pub enum GpuCanvasImage {
  Absent,
  Ready(CanvasSnapshot),
  Unavailable,
}

/// Like [`GpuCanvasImage`], with the pixels produced after the call returns.
pub enum GpuCanvasLater {
  Absent,
  Unavailable,
  Later(Later<Option<CanvasSnapshot>>),
}

pub type GetContextFn = fn(
  &mut v8::PinScope,
  &OffscreenCanvas,
  v8::Global<v8::Object>,
  String,
  Option<v8::Global<v8::Value>>,
) -> Result<Js, OpError>;

pub type ConvertToBlobFn = fn(
  &mut v8::PinScope,
  u64,
  Option<v8::Global<v8::Value>>,
) -> Result<Js, OpError>;

pub struct CanvasHooks {
  pub get_context: GetContextFn,
  pub convert_to_blob: ConvertToBlobFn,
  pub transfer_to_image_bitmap:
    fn(&mut v8::PinScope, u64) -> Result<Js, OpError>,
  pub resized: fn(u64, f64, f64),
  pub snapshot: fn(u64) -> Option<CanvasSnapshot>,
  /// The pixels `snapshot` returns, rasterized and read back after the call.
  pub snapshot_later: fn(u64) -> Option<Later<Option<CanvasSnapshot>>>,
  /// A 2D context on this canvas has a `beginLayer` that is still open.
  pub layers_open: fn(u64) -> bool,
  /// The canvas encoding, read without rasterizing. `None` when this canvas
  /// has no 2D context.
  pub present_request: fn(u64) -> Option<crate::gpu::PresentRequest>,
  /// Rasterize before the swapchain texture is acquired. May wait on the GPU.
  /// `target` is the encoding [`crate::gpu::choose_present`] selected.
  pub stage: fn(
    &wgpu::Device,
    &wgpu::Queue,
    u64,
    u32,
    u32,
    crate::gpu::PresentTarget,
  ) -> bool,
  pub present: fn(
    &wgpu::Device,
    &wgpu::Queue,
    &wgpu::TextureView,
    u64,
    u32,
    u32,
    wgpu::TextureFormat,
  ) -> bool,
  pub discard_staged: fn(),
  pub dispose: fn(u64),
  pub take_slot: fn(u64) -> Option<Box<dyn Any + Send>>,
  pub put_slot: fn(u64, Box<dyn Any + Send>),
  pub install_presented_bitmap: fn(u64, CanvasSnapshot),
}

fn canvas_hooks() -> Option<&'static CanvasHooks> {
  HOOKS.get()
}

pub struct WebGpuHooks {
  pub get_context: GetContextFn,
  /// The configured canvas color space, without reading the texture back.
  pub present_request: fn(u64) -> Option<crate::gpu::PresentRequest>,
  /// Read back, if needed, before the swapchain texture is acquired.
  pub stage: fn(
    &wgpu::Device,
    &wgpu::Queue,
    u64,
    u32,
    u32,
    crate::gpu::PresentTarget,
  ) -> bool,
  pub present: fn(
    &wgpu::Device,
    &wgpu::Queue,
    &wgpu::TextureView,
    u64,
    u32,
    u32,
    wgpu::TextureFormat,
  ) -> bool,
  pub discard_staged: fn(),
  pub expire: fn(u64),
  pub resized: fn(u64, f64, f64),
  pub dispose: fn(u64),
  /// The current drawing buffer, straight alpha, in the canvas color space.
  /// `Unavailable` when the bitmap cannot be copied.
  pub image: fn(u64) -> GpuCanvasImage,
  pub image_later: fn(u64) -> GpuCanvasLater,
}

fn webgpu_hooks() -> Option<&'static WebGpuHooks> {
  WEBGPU_HOOKS
    .try_with(|slot| slot.get().map(|hooks| unsafe { &*hooks }))
    .ok()
    .flatten()
}

pub struct WebGlHooks {
  pub get_context: GetContextFn,
  pub resized: fn(u64, f64, f64),
  pub dispose: fn(u64),
  pub present_request: fn(u64) -> Option<crate::gpu::PresentRequest>,
  pub stage: fn(
    &wgpu::Device,
    &wgpu::Queue,
    u64,
    u32,
    u32,
    crate::gpu::PresentTarget,
  ) -> bool,
  pub present: fn(
    &wgpu::Device,
    &wgpu::Queue,
    &wgpu::TextureView,
    u64,
    u32,
    u32,
    wgpu::TextureFormat,
  ) -> bool,
  pub discard_staged: fn(),
  pub presented: fn(u64),
  /// The current drawing buffer, straight alpha, top row first.
  /// `Absent` when this id is not a WebGL context.
  pub image: fn(u64) -> GpuCanvasImage,
  pub image_later: fn(u64) -> GpuCanvasLater,
}

fn webgl_hooks() -> Option<&'static WebGlHooks> {
  WEBGL_HOOKS
    .try_with(|slot| slot.get().map(|hooks| unsafe { &*hooks }))
    .ok()
    .flatten()
}

static HOOKS: std::sync::OnceLock<CanvasHooks> = std::sync::OnceLock::new();

std::thread_local! {
  static WEBGPU_HOOKS: Cell<Option<*const WebGpuHooks>> = const { Cell::new(None) };
  static WEBGL_HOOKS: Cell<Option<*const WebGlHooks>> = const { Cell::new(None) };
}

pub fn install_canvas_hooks(hooks: CanvasHooks) {
  let _ = HOOKS.set(hooks);
}

pub fn install_webgpu_hooks(hooks: WebGpuHooks) {
  let leaked = Box::leak(Box::new(hooks)) as *const WebGpuHooks;
  WEBGPU_HOOKS.with(|slot| slot.set(Some(leaked)));
}

pub fn install_webgl_hooks(hooks: WebGlHooks) {
  WEBGL_HOOKS.with(|slot| {
    if slot.get().is_some() {
      return;
    }
    let leaked = Box::leak(Box::new(hooks)) as *const WebGlHooks;
    slot.set(Some(leaked));
  });
}

pub fn present_webgpu(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  view: &wgpu::TextureView,
  id: u64,
  width: u32,
  height: u32,
  format: wgpu::TextureFormat,
) -> bool {
  webgpu_hooks().is_some_and(|hooks| {
    (hooks.present)(device, queue, view, id, width, height, format)
  })
}

pub(crate) fn webgpu_after_frame(id: u64) {
  if !crate::session::headless() {
    return;
  }
  if let Some(hooks) = webgpu_hooks() {
    (hooks.expire)(id);
  }
}

pub fn snapshot_canvas(id: u64) -> Option<CanvasSnapshot> {
  canvas_hooks().and_then(|hooks| (hooks.snapshot)(id))
}

/// The bitmap of this canvas, produced after the call. Later drawing does not
/// change it.
pub fn snapshot_canvas_later(id: u64) -> Option<Later<Option<CanvasSnapshot>>> {
  canvas_hooks().and_then(|hooks| (hooks.snapshot_later)(id))
}

/// The WebGPU drawing buffer of this canvas, produced after the call.
pub fn webgpu_canvas_later(id: u64) -> GpuCanvasLater {
  webgpu_hooks()
    .map(|hooks| (hooks.image_later)(id))
    .unwrap_or(GpuCanvasLater::Absent)
}

/// The WebGL drawing buffer of this canvas, produced after the call.
pub fn webgl_canvas_later(id: u64) -> GpuCanvasLater {
  webgl_hooks()
    .map(|hooks| (hooks.image_later)(id))
    .unwrap_or(GpuCanvasLater::Absent)
}

/// The WebGPU drawing buffer for this canvas, when its context is WebGPU.
pub fn webgpu_canvas_image(id: u64) -> GpuCanvasImage {
  webgpu_hooks()
    .map(|hooks| (hooks.image)(id))
    .unwrap_or(GpuCanvasImage::Absent)
}

/// True when this canvas's 2D context has an unmatched `beginLayer`.
pub fn canvas_layers_open(id: u64) -> bool {
  canvas_hooks().is_some_and(|hooks| (hooks.layers_open)(id))
}

pub fn install_presented_bitmap(id: u64, snapshot: CanvasSnapshot) {
  if let Some(hooks) = canvas_hooks() {
    (hooks.install_presented_bitmap)(id, snapshot);
  }
}

pub fn reset_canvas_bitmap(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  width: f64,
  height: f64,
) {
  if let Some(host) =
    unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) }
  {
    host.get().reset_bitmap(width, height);
    return;
  }
  if let Some(host) = unsafe {
    yuzuko_core::op::host_ref::<crate::surface::WindowSurface>(scope, object)
  } {
    host.get().resize_bitmap(width, height);
  }
}

pub fn canvas_present_request(id: u64) -> Option<crate::gpu::PresentRequest> {
  canvas_hooks().and_then(|hooks| (hooks.present_request)(id))
}

pub fn webgpu_present_request(id: u64) -> Option<crate::gpu::PresentRequest> {
  webgpu_hooks().and_then(|hooks| (hooks.present_request)(id))
}

pub fn stage_canvas(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  id: u64,
  width: u32,
  height: u32,
  target: crate::gpu::PresentTarget,
) -> bool {
  canvas_hooks().is_some_and(|hooks| {
    (hooks.stage)(device, queue, id, width, height, target)
  })
}

pub fn stage_webgpu(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  id: u64,
  width: u32,
  height: u32,
  target: crate::gpu::PresentTarget,
) -> bool {
  webgpu_hooks().is_some_and(|hooks| {
    (hooks.stage)(device, queue, id, width, height, target)
  })
}

pub fn discard_staged() {
  if let Some(hooks) = canvas_hooks() {
    (hooks.discard_staged)();
  }
  if let Some(hooks) = webgpu_hooks() {
    (hooks.discard_staged)();
  }
  if let Some(hooks) = webgl_hooks() {
    (hooks.discard_staged)();
  }
}

pub fn webgl_present_request(id: u64) -> Option<crate::gpu::PresentRequest> {
  webgl_hooks().and_then(|hooks| (hooks.present_request)(id))
}

/// The WebGL drawing buffer for this canvas. `Absent` when it is not WebGL.
pub fn webgl_canvas_image(id: u64) -> GpuCanvasImage {
  webgl_hooks()
    .map(|hooks| (hooks.image)(id))
    .unwrap_or(GpuCanvasImage::Absent)
}

pub fn stage_webgl(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  id: u64,
  width: u32,
  height: u32,
  target: crate::gpu::PresentTarget,
) -> bool {
  webgl_hooks().is_some_and(|hooks| {
    (hooks.stage)(device, queue, id, width, height, target)
  })
}

pub fn present_webgl(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  view: &wgpu::TextureView,
  id: u64,
  width: u32,
  height: u32,
  format: wgpu::TextureFormat,
) -> bool {
  webgl_hooks().is_some_and(|hooks| {
    (hooks.present)(device, queue, view, id, width, height, format)
  })
}

pub fn webgl_presented(id: u64) {
  if let Some(hooks) = webgl_hooks() {
    (hooks.presented)(id);
  }
}

pub fn present_canvas(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  view: &wgpu::TextureView,
  id: u64,
  width: u32,
  height: u32,
  format: wgpu::TextureFormat,
) -> bool {
  canvas_hooks().is_some_and(|hooks| {
    (hooks.present)(device, queue, view, id, width, height, format)
  })
}

#[repr(C)]
pub struct OffscreenCanvas {
  pub base: EventTarget,
  id: u64,
  width: Cell<f64>,
  height: Cell<f64>,
  kind: Cell<ContextKind>,
  detached: Cell<bool>,
  context: RefCell<Option<v8::TracedReference<v8::Object>>>,
}

unsafe impl v8::cppgc::GarbageCollected for OffscreenCanvas {
  fn trace(&self, visitor: &mut v8::cppgc::Visitor) {
    v8::cppgc::GarbageCollected::trace(&self.base, visitor);
    if let Ok(context) = self.context.try_borrow()
      && let Some(context) = context.as_ref()
    {
      visitor.trace(context);
    }
  }

  fn get_name(&self) -> &'static std::ffi::CStr {
    c"OffscreenCanvas"
  }
}

impl Drop for OffscreenCanvas {
  fn drop(&mut self) {
    if let Some(link) = crate::surface::take_placeholder(self.id) {
      crate::surface::queue_rebind(link);
    }
    if let Some(hooks) = canvas_hooks() {
      (hooks.dispose)(self.id);
    }
    if let Some(hooks) = webgpu_hooks() {
      (hooks.dispose)(self.id);
    }
    if let Some(hooks) = webgl_hooks() {
      (hooks.dispose)(self.id);
    }
  }
}

impl OffscreenCanvas {
  pub fn create(width: f64, height: f64) -> Self {
    Self {
      base: EventTarget::new(),
      id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
      width: Cell::new(width),
      height: Cell::new(height),
      kind: Cell::new(ContextKind::None),
      detached: Cell::new(false),
      context: RefCell::new(None),
    }
  }

  pub fn is_detached(&self) -> bool {
    self.detached.get()
  }

  fn ensure_attached(&self) -> Result<(), OpError> {
    if self.detached.get() {
      return Err(OpError::dom(
        "InvalidStateError",
        "The canvas has been transferred",
      ));
    }
    Ok(())
  }

  /// Moves the bitmap to another thread and neuters this canvas.
  pub fn detach_for_transfer(&self) -> CanvasTicket {
    let width = self.width.get();
    let height = self.height.get();
    let slot = canvas_hooks().and_then(|hooks| (hooks.take_slot)(self.id));
    let placeholder = crate::surface::take_placeholder(self.id);
    self.detached.set(true);
    self.width.set(0.0);
    self.height.set(0.0);
    self.kind.set(ContextKind::None);
    *self.context.borrow_mut() = None;
    CanvasTicket {
      width,
      height,
      slot,
      placeholder,
    }
  }

  pub fn id(&self) -> u64 {
    self.id
  }

  pub fn bitmap(&self) -> (f64, f64) {
    (self.width.get(), self.height.get())
  }

  pub fn context_kind(&self) -> ContextKind {
    self.kind.get()
  }

  /// Updates the bitmap size. Resets a drawing context when the size changes.
  pub fn set_bitmap(&self, width: f64, height: f64) {
    self.assign_bitmap(width, height, false);
  }

  /// Sets the bitmap size and resets a drawing context even when unchanged.
  pub fn reset_bitmap(&self, width: f64, height: f64) {
    self.assign_bitmap(width, height, true);
  }

  fn assign_bitmap(&self, width: f64, height: f64, always: bool) {
    let changed = self.width.get() != width || self.height.get() != height;
    self.width.set(width);
    self.height.set(height);
    if always || changed {
      if let Some(hooks) = canvas_hooks() {
        (hooks.resized)(self.id, width, height);
      }
      if let Some(hooks) = webgpu_hooks() {
        (hooks.resized)(self.id, width, height);
      }
      if let Some(hooks) = webgl_hooks() {
        (hooks.resized)(self.id, width, height);
      }
    }
  }

  pub fn context_object<'s>(
    &self,
    scope: &mut v8::PinScope<'s, '_>,
  ) -> Option<v8::Local<'s, v8::Object>> {
    let context = self.context.borrow();
    let reference = context.as_ref()?;
    yuzuko_core::op::traced_local(scope, reference)
  }

  pub fn store_context(
    &self,
    scope: &mut v8::PinScope,
    kind: ContextKind,
    object: v8::Local<v8::Object>,
  ) {
    self.kind.set(kind);
    *self.context.borrow_mut() = Some(yuzuko_core::op::traced(scope, object));
  }

  pub fn set_width(&self, value: f64) -> Result<(), OpError> {
    self.ensure_attached()?;
    self.reset_bitmap(enforce_size(value)?, self.height.get());
    Ok(())
  }

  pub fn set_height(&self, value: f64) -> Result<(), OpError> {
    self.ensure_attached()?;
    self.reset_bitmap(self.width.get(), enforce_size(value)?);
    Ok(())
  }

  pub fn open_context(
    &self,
    scope: &mut v8::PinScope,
    this: v8::Local<v8::Object>,
    type_: String,
    options: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    let this_global = v8::Global::new(scope, this);
    let options = options
      .filter(|value| !value.is_null_or_undefined())
      .map(|value| v8::Global::new(scope, value));
    if type_ == "webgpu" {
      let Some(hooks) = webgpu_hooks() else {
        return self.rejected_context(scope);
      };
      return (hooks.get_context)(scope, self, this_global, type_, options);
    }
    if type_ == "webgl" || type_ == "webgl2" {
      let Some(hooks) = webgl_hooks() else {
        return self.rejected_context(scope);
      };
      return (hooks.get_context)(scope, self, this_global, type_, options);
    }
    let Some(hooks) = canvas_hooks() else {
      return self.rejected_context(scope);
    };
    (hooks.get_context)(scope, self, this_global, type_, options)
  }

  /// A context type with no installed hook still rejects a transferred canvas.
  fn rejected_context(&self, scope: &mut v8::PinScope) -> Result<Js, OpError> {
    self.ensure_attached()?;
    Ok(Js::null(scope))
  }

  pub fn to_image_bitmap(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<Js, OpError> {
    self.ensure_attached()?;
    let Some(hooks) = canvas_hooks() else {
      return Err(OpError::dom(
        "NotSupportedError",
        "transferToImageBitmap is not supported",
      ));
    };
    (hooks.transfer_to_image_bitmap)(scope, self.id)
  }

  pub fn to_blob(
    &self,
    scope: &mut v8::PinScope,
    options: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    self.ensure_attached()?;
    let Some(hooks) = canvas_hooks() else {
      return Err(OpError::dom(
        "NotSupportedError",
        "convertToBlob is not supported",
      ));
    };
    let options = options
      .filter(|value| !value.is_null_or_undefined())
      .map(|value| v8::Global::new(scope, value));
    (hooks.convert_to_blob)(scope, self.id, options)
  }
}

/// A canvas dimension as pixels. `OffscreenCanvas` already truncated the
/// value. A non-finite or out-of-range number has no pixels.
pub fn stored_dimension(value: f64) -> u32 {
  if value.is_finite() && value >= 0.0 && value <= f64::from(u32::MAX) {
    value as u32
  } else {
    0
  }
}

/// HTML `[EnforceRange] unsigned long long` for a canvas width or height.
///
/// Finite values are truncated toward zero. A non-finite value, or a result
/// outside `0` through `2^53 - 1`, is a `TypeError`. A truncation in `(-1, 0)`
/// is `+0`.
pub fn enforce_size(number: f64) -> Result<f64, OpError> {
  if !number.is_finite() {
    return Err(OpError::type_(
      "The provided value cannot be converted to 'unsigned long long'.",
    ));
  }
  let truncated = number.trunc();
  let truncated = if truncated == 0.0 { 0.0 } else { truncated };
  // WebIDL caps a 64-bit `[EnforceRange]` integer at `2^53 - 1`.
  if !(0.0..=9_007_199_254_740_991.0).contains(&truncated) {
    return Err(OpError::type_(
      "The provided value is outside the 'unsigned long long' range.",
    ));
  }
  Ok(truncated)
}

fn argument_number(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Result<f64, OpError> {
  <f64 as yuzuko_core::op::FromV8>::from_v8(scope, value)
}

#[op(inherit = EventTarget)]
impl OffscreenCanvas {
  #[constructor]
  fn new(
    scope: &mut v8::PinScope,
    args: &v8::FunctionCallbackArguments,
  ) -> Result<OffscreenCanvas, OpError> {
    if args.length() < 2 {
      return Err(OpError::type_(
        "OffscreenCanvas requires a width and a height",
      ));
    }
    let width = enforce_size(argument_number(scope, args.get(0))?)?;
    let height = enforce_size(argument_number(scope, args.get(1))?)?;
    Ok(OffscreenCanvas::create(width, height))
  }

  #[getter]
  fn width(&self) -> f64 {
    self.width.get()
  }

  #[setter]
  fn width(&self, value: f64) -> Result<(), OpError> {
    self.set_width(value)
  }

  #[getter]
  fn height(&self) -> f64 {
    self.height.get()
  }

  #[setter]
  fn height(&self, value: f64) -> Result<(), OpError> {
    self.set_height(value)
  }

  fn get_context(
    &self,
    scope: &mut v8::PinScope,
    #[this] this: v8::Local<v8::Object>,
    type_: String,
    options: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    self.open_context(scope, this, type_, options)
  }

  fn transfer_to_image_bitmap(
    &self,
    scope: &mut v8::PinScope,
  ) -> Result<Js, OpError> {
    self.to_image_bitmap(scope)
  }

  fn convert_to_blob(
    &self,
    scope: &mut v8::PinScope,
    options: Option<v8::Local<v8::Value>>,
  ) -> Result<Js, OpError> {
    self.to_blob(scope, options)
  }
}

pub fn install(scope: &mut v8::PinScope) {
  OffscreenCanvas::install(scope);
  let constructor = OffscreenCanvas::template(scope)
    .get_function(scope)
    .expect("OffscreenCanvas");
  yuzuko_dom::define_prototype_event_handlers(
    scope,
    constructor,
    &["contextlost", "contextrestored"],
  );
}

/// Bitmap size of an `OffscreenCanvas`, including a `Window`.
pub fn offscreen_bitmap(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<(f64, f64)> {
  offscreen_canvas(scope, value).map(|(_, width, height)| (width, height))
}

/// Identity and bitmap size of an `OffscreenCanvas`.
pub fn offscreen_canvas(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
) -> Option<(u64, f64, f64)> {
  let object = v8::Local::<v8::Object>::try_from(value).ok()?;
  if let Some(host) =
    unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) }
  {
    let canvas = host.get();
    let (width, height) = canvas.bitmap();
    return Some((canvas.id(), width, height));
  }
  // A `WindowSurface` is not an `OffscreenCanvas`, but a WebGPU context on
  // it draws into the canvas the surface owns.
  let host = unsafe {
    yuzuko_core::op::host_ref::<crate::surface::WindowSurface>(scope, object)
  }?;
  let canvas = host.get().drawing_canvas();
  let (width, height) = canvas.bitmap();
  Some((canvas.id(), width, height))
}

const TAG_CANVAS: u32 = 13;

static CANVAS_TICKETS: LazyLock<Mutex<HashMap<u64, CanvasTicket>>> =
  LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);

struct PendingCanvas {
  ticket: u64,
  canvas_id: u64,
  object: v8::Global<v8::Object>,
}

thread_local! {
  /// Canvases recorded by the current serialize. Each stays attached until
  /// that serialize's transfer frame is applied.
  static CANVAS_FRAMES: RefCell<Vec<Vec<PendingCanvas>>> =
    const { RefCell::new(Vec::new()) };
}

pub fn register_transfer() {
  yuzuko_core::add_host_clone(write_canvas, read_canvas);
  yuzuko_core::add_host_transfer(probe_canvas);
  yuzuko_core::add_transfer_frames(
    begin_canvas_frame,
    precheck_canvas_frame,
    apply_canvas_frame,
    abandon_canvas_frame,
  );
}

fn begin_canvas_frame() {
  CANVAS_FRAMES.with(|slot| slot.borrow_mut().push(Vec::new()));
}

fn abandon_canvas_frame() {
  CANVAS_FRAMES.with(|slot| {
    slot.borrow_mut().pop();
  });
}

fn precheck_canvas_frame(scope: &mut v8::PinScope) -> bool {
  let objects = CANVAS_FRAMES.with(|slot| {
    slot
      .borrow()
      .last()
      .map(|frame| {
        frame
          .iter()
          .map(|pending| v8::Global::clone(&pending.object))
          .collect::<Vec<_>>()
      })
      .unwrap_or_default()
  });
  objects
    .into_iter()
    .all(|object| canvas_still_attached(scope, object))
}

fn apply_canvas_frame(scope: &mut v8::PinScope) -> bool {
  let pending =
    CANVAS_FRAMES.with(|slot| slot.borrow_mut().pop().unwrap_or_default());
  for item in pending {
    let object = v8::Local::new(scope, &item.object);
    let Some(canvas) =
      (unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) })
    else {
      return false;
    };
    if canvas.get().is_detached() {
      return false;
    }
    let ticket = canvas.get().detach_for_transfer();
    CANVAS_TICKETS
      .lock()
      .expect("canvas transfer")
      .insert(item.ticket, ticket);
  }
  true
}

fn canvas_still_attached(
  scope: &mut v8::PinScope,
  object: v8::Global<v8::Object>,
) -> bool {
  let object = v8::Local::new(scope, object);
  let Some(canvas) =
    (unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) })
  else {
    return false;
  };
  !canvas.get().is_detached()
}

fn probe_canvas(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> yuzuko_core::TransferStatus {
  let Some(canvas) =
    (unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) })
  else {
    return yuzuko_core::TransferStatus::Skip;
  };
  if canvas.get().is_detached() {
    yuzuko_core::TransferStatus::Detached
  } else {
    yuzuko_core::TransferStatus::Ready
  }
}

fn write_canvas(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  helper: &dyn v8::ValueSerializerHelper,
) -> yuzuko_core::WriteResult {
  let Some(canvas) =
    (unsafe { yuzuko_core::op::host_ref::<OffscreenCanvas>(scope, object) })
  else {
    return yuzuko_core::WriteResult::Skip;
  };
  if unsafe {
    yuzuko_core::op::host_ref::<crate::surface::Window>(scope, object)
  }
  .is_some()
  {
    yuzuko_core::reject_clone(scope);
    return yuzuko_core::WriteResult::Failed;
  }
  if !yuzuko_core::is_structured_transfer(scope, object)
    || canvas.get().is_detached()
  {
    yuzuko_core::reject_clone(scope);
    return yuzuko_core::WriteResult::Failed;
  }
  let canvas_id = canvas.get().id();
  // The ticket id is reserved here. The canvas stays attached, and keeps a
  // window placeholder, until the transfer frame applies.
  let ticket = CANVAS_FRAMES.with(|slot| {
    let mut frames = slot.borrow_mut();
    let frame = frames.last_mut()?;
    if let Some(pending) =
      frame.iter().find(|pending| pending.canvas_id == canvas_id)
    {
      return Some(pending.ticket);
    }
    let ticket = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
    frame.push(PendingCanvas {
      ticket,
      canvas_id,
      object: v8::Global::new(scope, object),
    });
    Some(ticket)
  });
  let Some(ticket) = ticket else {
    yuzuko_core::reject_clone(scope);
    return yuzuko_core::WriteResult::Failed;
  };
  helper.write_uint32(TAG_CANVAS);
  helper.write_uint64(ticket);
  yuzuko_core::WriteResult::Wrote
}

fn read_canvas(
  scope: &mut v8::PinScope,
  tag: u32,
  helper: &dyn v8::ValueDeserializerHelper,
) -> yuzuko_core::ReadResult {
  if tag != TAG_CANVAS {
    return yuzuko_core::ReadResult::Skip;
  }
  let mut id = 0u64;
  if !helper.read_uint64(&mut id) {
    yuzuko_core::reject_clone(scope);
    return yuzuko_core::ReadResult::Failed;
  }
  let Some(ticket) =
    CANVAS_TICKETS.lock().expect("canvas transfer").remove(&id)
  else {
    yuzuko_core::reject_clone(scope);
    return yuzuko_core::ReadResult::Failed;
  };
  let canvas = OffscreenCanvas::create(ticket.width, ticket.height);
  let canvas_id = canvas.id();
  if let Some(slot) = ticket.slot
    && let Some(hooks) = canvas_hooks()
  {
    (hooks.put_slot)(canvas_id, slot);
  }
  if let Some(placeholder) = ticket.placeholder {
    crate::surface::adopt_placeholder(canvas_id, placeholder);
  }
  let _ = OffscreenCanvas::template(scope);
  let wrapper = unsafe { yuzuko_core::op::wrap_instance(scope, canvas) };
  yuzuko_core::ReadResult::Done(v8::Global::new(scope, wrapper))
}

//! `VideoFrame` constructors, `allocationSize`, and `copyTo`.

use std::sync::Arc;

use yuzuko_core::op::{Js, OpError, host_ref};
use yuzuko_image::{ColorSpace, ImageBitmap, Raster, SampleFormat};
use yuzuko_window::{CanvasSnapshot, OffscreenCanvas, snapshot_canvas};
use yuzuko_winter::buffer_source;

use crate::classes::{
  COLOR_MATRIX, COLOR_PRIMARIES, COLOR_TRANSFER, VideoFrame, closed_frame,
  color_bool, color_enum, detach_transfer_list, dictionary, enforce_u64,
  idl_string, long_long, member,
};
use crate::video::layout::{
  FormatClass, FrameColor, FrameData, LayoutError, PixelFormat, PlaneLayoutIn,
  PlaneLayoutOut, RectF64, allocation, classify, discard_alpha, display_size,
  full_rect, parse_visible, raster_color, read_buffer, rgba_plane,
  visible_raster, write_copy, yuv_conversion,
};

const MAX_EDGE: u32 = 16_384;
const MAX_PIXELS: u64 = 100_000_000;

struct ImageInit {
  timestamp: Option<f64>,
  duration: Option<f64>,
  /// `duration` was present in `init`, including an explicit null.
  duration_set: bool,
  discard: bool,
  visible: Option<RectF64>,
  display: Option<(u32, u32)>,
  rotation: u16,
  flip: bool,
}

struct CopyOptions {
  rect: Option<RectF64>,
  layout: Option<Vec<PlaneLayoutIn>>,
  format: Option<PixelFormat>,
  /// Present only when `options.colorSpace` was set.
  color_space: Option<ColorSpace>,
}

pub(crate) fn construct(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
) -> Result<VideoFrame, OpError> {
  if args.length() < 1 || args.get(0).is_null_or_undefined() {
    return Err(OpError::type_(
      "VideoFrame constructor requires an image or a buffer",
    ));
  }
  let source = args.get(0);
  if is_buffer_source(source) {
    if args.length() < 2 || args.get(1).is_null_or_undefined() {
      return Err(OpError::type_("VideoFrameBufferInit is required"));
    }
    return construct_buffer(scope, source, args.get(1));
  }
  let object = v8::Local::<v8::Object>::try_from(source).map_err(|_| {
    OpError::type_("The image is not a supported VideoFrame source")
  })?;
  if let Some(frame) = unsafe { host_ref::<VideoFrame>(scope, object) } {
    return construct_from_frame(scope, frame.get(), args);
  }
  if let Some(bitmap) = unsafe { host_ref::<ImageBitmap>(scope, object) } {
    return construct_from_bitmap(scope, bitmap.get(), args);
  }
  if let Some(canvas) = unsafe { host_ref::<OffscreenCanvas>(scope, object) } {
    return construct_from_canvas(scope, canvas.get(), args);
  }
  Err(OpError::type_(
    "The image is not a supported VideoFrame source",
  ))
}

pub(crate) fn allocation_size(
  scope: &mut v8::PinScope,
  frame: &VideoFrame,
  args: &v8::FunctionCallbackArguments,
) -> Result<f64, OpError> {
  // `allocationSize(options)` has no destination, so the dictionary is argument 0.
  let options = copy_options(scope, args, 0)?;
  let data = frame.share().ok_or_else(closed_frame)?;
  let (rect, format, layout) = copy_target(&data, &options)?;
  let (size, _) = allocation(format, rect, layout)
    .map_err(|error| layout_error(error, false))?;
  Ok(size as f64)
}

/// One plane of a finished copy: where its rows are in the tight buffer, and
/// where the caller's layout puts them.
struct PlaneRows {
  from: usize,
  to: usize,
  stride: usize,
  row_bytes: usize,
  rows: usize,
}

struct CopyPlan {
  data: Arc<FrameData>,
  rect: RectF64,
  format: PixelFormat,
  dest_color: Option<ColorSpace>,
  size: u64,
  layouts: Vec<PlaneLayoutOut>,
}

/// The conversion and the copy out of the frame run on the job pool. The rows
/// are written into the destination when the promise resolves.
pub(crate) fn copy_to(
  scope: &mut v8::PinScope,
  frame: &VideoFrame,
  args: &v8::FunctionCallbackArguments,
) -> Result<Js, OpError> {
  let plan = (|| {
    // `copyTo(destination, options)` keeps the dictionary in argument 1.
    let options = copy_options(scope, args, 1)?;
    let data = frame.share().ok_or_else(closed_frame)?;
    let (rect, format, layout) = copy_target(&data, &options)?;
    let (size, layouts) = allocation(format, rect, layout)
      .map_err(|error| layout_error(error, false))?;
    if format != data.format && !format.is_rgb() {
      return Err(layout_error(LayoutError::Format, false));
    }
    with_destination(scope, args.get(0), size, |_| Ok(()))?;
    let dest_color = rgb_destination_color(options.format, options.color_space);
    Ok(CopyPlan {
      data,
      rect,
      format,
      dest_color,
      size,
      layouts,
    })
  })();
  let plan = match plan {
    Ok(plan) => plan,
    Err(error) => return settle(scope, Err(error)),
  };
  let destination = v8::Global::new(scope, args.get(0));
  let CopyPlan {
    data,
    rect,
    format,
    dest_color,
    size,
    layouts,
  } = plan;
  yuzuko_core::offload(
    scope,
    move || {
      tight_copy(&data, rect, format, dest_color, &layouts)
        .map(|(bytes, rows)| (bytes, rows, layouts))
    },
    move |scope, resolver, result| {
      let outcome = match result {
        Ok(Ok((bytes, rows, layouts))) => {
          let destination = v8::Local::new(scope, &destination);
          // Write sample bytes only, so stride padding already in the
          // destination stays as the caller left it.
          with_destination(scope, destination, size, |dest| {
            write_rows(&bytes, &rows, dest)
          })
          .map(|()| layouts)
        }
        Ok(Err(error)) => Err(layout_error(error, false)),
        Err(()) => Err(OpError::dom(
          "EncodingError",
          "The frame could not be copied",
        )),
      };
      match outcome {
        Ok(layouts) => {
          let value = layout_array(scope, &layouts);
          let _ = resolver.resolve(scope, value);
        }
        Err(error) => {
          let rejected = exception_value(scope, error);
          let _ = resolver.reject(scope, rejected);
        }
      }
    },
  )
}

/// Copies the frame into a buffer with no gaps.
fn tight_copy(
  data: &FrameData,
  rect: RectF64,
  format: PixelFormat,
  dest_color: Option<ColorSpace>,
  layouts: &[PlaneLayoutOut],
) -> Result<(Vec<u8>, Vec<PlaneRows>), LayoutError> {
  let (size, tight) = allocation(format, rect, None)?;
  let size = usize::try_from(size).map_err(|_| LayoutError::Overflow)?;
  let mut bytes = vec![0; size];
  let yuv = yuv_conversion(&data.color);
  write_copy(data, rect, format, None, yuv, dest_color, &mut bytes)?;
  let mut rows = Vec::with_capacity(tight.len());
  for (index, (from, to)) in tight.iter().zip(layouts).enumerate() {
    let end = tight.get(index + 1).map_or(size as u64, |next| next.offset);
    let row_bytes = from.stride as usize;
    rows.push(PlaneRows {
      from: from.offset as usize,
      to: to.offset as usize,
      stride: to.stride as usize,
      row_bytes,
      rows: (end - from.offset) as usize / row_bytes.max(1),
    });
  }
  Ok((bytes, rows))
}

fn write_rows(
  bytes: &[u8],
  planes: &[PlaneRows],
  dest: &mut [u8],
) -> Result<(), OpError> {
  for plane in planes {
    for row in 0..plane.rows {
      let from = plane.from + row * plane.row_bytes;
      let to = plane.to + row * plane.stride;
      let slot = dest
        .get_mut(to..to + plane.row_bytes)
        .ok_or_else(|| OpError::type_("The destination is too small"))?;
      slot.copy_from_slice(&bytes[from..from + plane.row_bytes]);
    }
  }
  Ok(())
}

pub(crate) fn visible_rect(scope: &mut v8::PinScope, frame: &VideoFrame) -> Js {
  match frame.snapshot() {
    Some(data) => rect_value(
      scope,
      data.visible_x,
      data.visible_y,
      data.visible_width,
      data.visible_height,
    ),
    None => null_value(scope),
  }
}

pub(crate) fn coded_rect(scope: &mut v8::PinScope, frame: &VideoFrame) -> Js {
  match frame.snapshot() {
    Some(data) => rect_value(
      scope,
      0.0,
      0.0,
      f64::from(data.coded_width),
      f64::from(data.coded_height),
    ),
    None => null_value(scope),
  }
}

fn construct_buffer(
  scope: &mut v8::PinScope,
  source: v8::Local<v8::Value>,
  init: v8::Local<v8::Value>,
) -> Result<VideoFrame, OpError> {
  let object = dictionary(scope, init, "VideoFrameBufferInit")?;
  let (rotation, flip) = read_orientation(scope, object)?;
  let format = pixel_format(scope, object)?;
  let coded_width = required_size(scope, object, "codedWidth")?;
  let coded_height = required_size(scope, object, "codedHeight")?;
  ensure_size(coded_width, coded_height)?;
  let timestamp = required_timestamp(scope, object)?;
  let duration = enforced_duration(scope, object)?;
  let color = color_of(scope, object, format)?;
  let visible = optional_rect(scope, object, "visibleRect")?;
  let visible = parse_visible(
    full_rect(coded_width, coded_height),
    visible,
    coded_width,
    coded_height,
    format,
  )
  .map_err(|error| layout_error(error, true))?;
  let layout = optional_layout(scope, object)?;
  let bytes = buffer_source(scope, source)?
    .ok_or_else(|| OpError::type_("data is not a BufferSource"))?;
  let pixels = read_buffer(
    &bytes,
    format,
    coded_width,
    coded_height,
    visible,
    layout.as_deref(),
  )
  .map_err(|error| layout_error(error, true))?;
  let visible = full_rect(pixels.coded_width, pixels.coded_height);
  let explicit = display_pair(scope, object)?;
  let display = match explicit {
    Some(pair) => pair,
    None => (pixels.coded_width, pixels.coded_height),
  };
  let display = oriented_display(display, explicit.is_some(), 0, rotation);
  let frame = assemble(
    format,
    pixels.coded_width,
    pixels.coded_height,
    visible,
    display,
    rotation,
    flip,
    color,
    pixels.planes,
    timestamp,
    duration,
  )?;
  detach_transfer_list(scope, object)?;
  Ok(frame)
}

fn construct_from_bitmap(
  scope: &mut v8::PinScope,
  bitmap: &ImageBitmap,
  args: &v8::FunctionCallbackArguments,
) -> Result<VideoFrame, OpError> {
  if bitmap.is_detached() {
    return Err(OpError::dom("InvalidStateError", "The image is closed"));
  }
  let Some(raster) = bitmap.copy_raster() else {
    return Err(OpError::dom("InvalidStateError", "The image is closed"));
  };
  image_frame(scope, args, &raster)
}

fn construct_from_canvas(
  scope: &mut v8::PinScope,
  canvas: &OffscreenCanvas,
  args: &v8::FunctionCallbackArguments,
) -> Result<VideoFrame, OpError> {
  if canvas.is_detached() {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has been transferred",
    ));
  }
  let (width, height) = canvas.bitmap();
  if width == 0.0 || height == 0.0 || !width.is_finite() || !height.is_finite()
  {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has no pixels",
    ));
  }
  let raster = if let Some(snapshot) = snapshot_canvas(canvas.id()) {
    raster_from_snapshot(snapshot)?
  } else {
    let width = width as u32;
    let height = height as u32;
    ensure_size(width, height)?;
    Raster::new(width, height, ColorSpace::Srgb, SampleFormat::Unorm8)
      .map_err(|_| OpError::type_("The frame is too large"))?
  };
  image_frame(scope, args, &raster)
}

fn construct_from_frame(
  scope: &mut v8::PinScope,
  source: &VideoFrame,
  args: &v8::FunctionCallbackArguments,
) -> Result<VideoFrame, OpError> {
  let mut data = source.snapshot().ok_or_else(closed_frame)?;
  let init = image_init(scope, args, Some(source.timestamp_us()))?;
  if init.discard {
    data.format = discard_alpha(data.format, &mut data.planes);
  }
  let visible = if let Some(visible) = init.visible {
    parse_visible(
      full_rect(data.coded_width, data.coded_height),
      Some(visible),
      data.coded_width,
      data.coded_height,
      data.format,
    )
    .map_err(|error| layout_error(error, true))?
  } else {
    RectF64 {
      x: data.visible_x,
      y: data.visible_y,
      width: data.visible_width,
      height: data.visible_height,
    }
  };
  let (rotation, flip) =
    compose_orientation(data.rotation, data.flip, init.rotation, init.flip);
  let display = if let Some(display) = init.display {
    display
  } else {
    scaled_display(
      visible.width,
      visible.height,
      data.visible_width,
      data.visible_height,
      (data.display_width, data.display_height),
      data.rotation,
      rotation,
    )
    .map_err(|error| layout_error(error, true))?
  };
  let timestamp = init.timestamp.unwrap_or_else(|| source.timestamp_us());
  let duration = if init.duration_set {
    init.duration
  } else {
    source.duration_us()
  };
  assemble(
    data.format,
    data.coded_width,
    data.coded_height,
    visible,
    display,
    rotation,
    flip,
    data.color,
    data.planes,
    timestamp,
    duration,
  )
}

fn image_frame(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  raster: &Raster,
) -> Result<VideoFrame, OpError> {
  ensure_size(raster.width, raster.height)?;
  let init = image_init(scope, args, None)?;
  let Some(timestamp) = init.timestamp else {
    return Err(OpError::type_("timestamp is required"));
  };
  let mut format = PixelFormat::Rgba;
  let mut planes = vec![rgba_plane(raster)];
  if init.discard {
    format = discard_alpha(format, &mut planes);
  }
  let visible = parse_visible(
    full_rect(raster.width, raster.height),
    init.visible,
    raster.width,
    raster.height,
    format,
  )
  .map_err(|error| layout_error(error, true))?;
  let explicit = init.display.is_some();
  let display = if let Some(display) = init.display {
    display
  } else {
    display_size(
      visible.width,
      visible.height,
      f64::from(raster.width),
      f64::from(raster.height),
      f64::from(raster.width),
      f64::from(raster.height),
    )
    .map_err(|error| layout_error(error, true))?
  };
  let display = oriented_display(display, explicit, 0, init.rotation);
  let color = FrameColor::from_color_space(raster.color_space);
  assemble(
    format,
    raster.width,
    raster.height,
    visible,
    display,
    init.rotation,
    init.flip,
    color,
    planes,
    timestamp,
    init.duration,
  )
}

#[allow(clippy::too_many_arguments)]
fn assemble(
  format: PixelFormat,
  coded_width: u32,
  coded_height: u32,
  visible: RectF64,
  display: (u32, u32),
  rotation: u16,
  flip: bool,
  color: FrameColor,
  planes: Vec<Vec<u8>>,
  timestamp: f64,
  duration: Option<f64>,
) -> Result<VideoFrame, OpError> {
  let raster = visible_raster(
    format,
    &planes,
    coded_width,
    coded_height,
    visible,
    raster_color(&color),
    yuv_conversion(&color),
  )
  .map_err(|error| layout_error(error, true))?;
  Ok(VideoFrame::from_data(
    FrameData {
      format,
      coded_width,
      coded_height,
      visible_x: visible.x,
      visible_y: visible.y,
      visible_width: visible.width,
      visible_height: visible.height,
      display_width: display.0,
      display_height: display.1,
      rotation,
      flip,
      color,
      planes,
      raster,
    },
    timestamp,
    duration,
  ))
}

fn copy_target<'a>(
  data: &FrameData,
  options: &'a CopyOptions,
) -> Result<(RectF64, PixelFormat, Option<&'a [PlaneLayoutIn]>), OpError> {
  let rect = parse_visible(
    RectF64 {
      x: data.visible_x,
      y: data.visible_y,
      width: data.visible_width,
      height: data.visible_height,
    },
    options.rect,
    data.coded_width,
    data.coded_height,
    data.format,
  )
  .map_err(|error| layout_error(error, false))?;
  let format = match options.format {
    None => data.format,
    Some(format) if format == data.format || format.is_rgb() => format,
    Some(_) => {
      return Err(OpError::dom(
        "NotSupportedError",
        "The pixel format is not supported",
      ));
    }
  };
  Ok((rect, format, options.layout.as_deref()))
}

fn image_init(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  timestamp_fallback: Option<f64>,
) -> Result<ImageInit, OpError> {
  let Some(object) = init_object(scope, args)? else {
    return Ok(ImageInit {
      timestamp: timestamp_fallback,
      duration: None,
      duration_set: false,
      discard: false,
      visible: None,
      display: None,
      rotation: 0,
      flip: false,
    });
  };
  let (rotation, flip) = read_orientation(scope, object)?;
  let (duration_set, duration) = duration_member(scope, object)?;
  Ok(ImageInit {
    timestamp: modulo_timestamp(scope, object, timestamp_fallback)?,
    duration,
    duration_set,
    discard: alpha_discard(scope, object)?,
    visible: optional_rect(scope, object, "visibleRect")?,
    display: display_pair(scope, object)?,
    rotation,
    flip,
  })
}

fn init_object<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  args: &v8::FunctionCallbackArguments,
) -> Result<Option<v8::Local<'s, v8::Object>>, OpError> {
  if args.length() < 2 || args.get(1).is_null_or_undefined() {
    return Ok(None);
  }
  Ok(Some(dictionary(scope, args.get(1), "VideoFrameInit")?))
}

fn copy_options(
  scope: &mut v8::PinScope,
  args: &v8::FunctionCallbackArguments,
  index: i32,
) -> Result<CopyOptions, OpError> {
  if args.length() <= index || args.get(index).is_null_or_undefined() {
    return Ok(CopyOptions {
      rect: None,
      layout: None,
      format: None,
      color_space: None,
    });
  }
  let object = dictionary(scope, args.get(index), "VideoFrameCopyToOptions")?;
  let color_space = match member(scope, object, "colorSpace")? {
    None => None,
    Some(value) => match idl_string(scope, value)?.as_str() {
      "srgb" => Some(ColorSpace::Srgb),
      "display-p3" => Some(ColorSpace::DisplayP3),
      _ => return Err(OpError::type_("colorSpace is invalid")),
    },
  };
  let format = match member(scope, object, "format")? {
    None => None,
    Some(value) => Some(require_format(&idl_string(scope, value)?)?),
  };
  Ok(CopyOptions {
    rect: optional_rect(scope, object, "rect")?,
    layout: optional_layout(scope, object)?,
    format,
    color_space,
  })
}

/// An explicit RGB `format` converts into `colorSpace`, which defaults to sRGB.
/// A same-format copy ignores `colorSpace`.
fn rgb_destination_color(
  format: Option<PixelFormat>,
  color: Option<ColorSpace>,
) -> Option<ColorSpace> {
  match format {
    Some(format) if format.is_rgb() => Some(color.unwrap_or(ColorSpace::Srgb)),
    _ => None,
  }
}

fn pixel_format(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<PixelFormat, OpError> {
  let Some(value) = member(scope, object, "format")? else {
    return Err(OpError::type_("format is required"));
  };
  require_format(&idl_string(scope, value)?)
}

fn require_format(name: &str) -> Result<PixelFormat, OpError> {
  match classify(name) {
    FormatClass::Stored(format) => Ok(format),
    FormatClass::Unsupported => Err(OpError::dom(
      "NotSupportedError",
      "The pixel format is not supported",
    )),
    FormatClass::Unknown => Err(OpError::type_("The format is invalid")),
  }
}

fn optional_rect(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<Option<RectF64>, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Ok(None);
  };
  // `null` converts to an empty dictionary, whose defaults are all `0`.
  if value.is_null() {
    return Ok(Some(RectF64 {
      x: 0.0,
      y: 0.0,
      width: 0.0,
      height: 0.0,
    }));
  }
  let rect = dictionary(scope, value, name)?;
  Ok(Some(RectF64 {
    x: finite_member(scope, rect, "x")?,
    y: finite_member(scope, rect, "y")?,
    width: finite_member(scope, rect, "width")?,
    height: finite_member(scope, rect, "height")?,
  }))
}

fn optional_layout(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<Vec<PlaneLayoutIn>>, OpError> {
  let Some(value) = member(scope, object, "layout")? else {
    return Ok(None);
  };
  let array = v8::Local::<v8::Array>::try_from(value)
    .map_err(|_| OpError::type_("layout is not a sequence"))?;
  let mut layouts = Vec::with_capacity(array.length() as usize);
  for index in 0..array.length() {
    let item = {
      v8::tc_scope!(let tc, scope);
      match array.get_index(tc, index) {
        Some(value) => Ok(v8::Global::new(tc, value)),
        None => Err(match tc.exception() {
          Some(thrown) => OpError::thrown(tc, thrown),
          None => OpError::type_("layout is not a sequence"),
        }),
      }
    }?;
    let item = v8::Local::new(scope, item);
    let plane = dictionary(scope, item, "PlaneLayout")?;
    let offset = required_enforce(scope, plane, "offset")?;
    let stride = required_enforce(scope, plane, "stride")?;
    layouts.push(PlaneLayoutIn {
      offset: u64::from(offset),
      stride: u64::from(stride),
    });
  }
  Ok(Some(layouts))
}

fn display_pair(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<(u32, u32)>, OpError> {
  let width = member(scope, object, "displayWidth")?;
  let height = member(scope, object, "displayHeight")?;
  match (width, height) {
    (None, None) => Ok(None),
    (Some(width), Some(height)) => {
      let width = enforce_u32(scope, width, "displayWidth")?;
      let height = enforce_u32(scope, height, "displayHeight")?;
      if width == 0 || height == 0 {
        return Err(OpError::type_("displayWidth is out of range"));
      }
      Ok(Some((width, height)))
    }
    _ => Err(OpError::type_(
      "displayWidth and displayHeight are required together",
    )),
  }
}

fn required_timestamp(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<f64, OpError> {
  let Some(value) = member(scope, object, "timestamp")? else {
    return Err(OpError::type_("timestamp is required"));
  };
  Ok(long_long(scope, value)? as f64)
}

/// `VideoFrameInit.timestamp` is a plain `long long`.
fn modulo_timestamp(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  fallback: Option<f64>,
) -> Result<Option<f64>, OpError> {
  let Some(value) = member(scope, object, "timestamp")? else {
    return Ok(fallback);
  };
  let number = yuzuko_core::to_number(scope, value)?;
  Ok(Some(yuzuko_core::modulo_i64(number) as f64))
}

/// `VideoFrameInit.duration` is a plain `unsigned long long`.
fn duration_member(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<(bool, Option<f64>), OpError> {
  let Some(value) = member(scope, object, "duration")? else {
    return Ok((false, None));
  };
  let number = yuzuko_core::to_number(scope, value)?;
  Ok((true, Some(yuzuko_core::modulo_u64(number) as f64)))
}

/// `VideoFrameBufferInit.duration` is `[EnforceRange] unsigned long long`.
fn enforced_duration(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<Option<f64>, OpError> {
  let Some(value) = member(scope, object, "duration")? else {
    return Ok(None);
  };
  Ok(Some(enforce_u64(scope, value, "duration")? as f64))
}

fn alpha_discard(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<bool, OpError> {
  let Some(value) = member(scope, object, "alpha")? else {
    return Ok(false);
  };
  match idl_string(scope, value)?.as_str() {
    "keep" => Ok(false),
    "discard" => Ok(true),
    _ => Err(OpError::type_("alpha is invalid")),
  }
}

fn color_of(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  format: PixelFormat,
) -> Result<FrameColor, OpError> {
  let Some(value) = member(scope, object, "colorSpace")? else {
    return Ok(if format.is_rgb() {
      FrameColor::srgb()
    } else {
      FrameColor::rec709()
    });
  };
  if value.is_null() {
    return Ok(FrameColor::empty());
  }
  let dict = dictionary(scope, value, "colorSpace")?;
  Ok(FrameColor {
    primaries: color_enum(scope, dict, "primaries", COLOR_PRIMARIES)?,
    transfer: color_enum(scope, dict, "transfer", COLOR_TRANSFER)?,
    matrix: color_enum(scope, dict, "matrix", COLOR_MATRIX)?,
    full_range: color_bool(scope, dict, "fullRange")?,
  })
}

fn read_orientation(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
) -> Result<(u16, bool), OpError> {
  let rotation = if let Some(value) = member(scope, object, "rotation")? {
    let number = yuzuko_core::to_number(scope, value)?;
    if !number.is_finite() {
      return Err(OpError::type_("rotation is invalid"));
    }
    normalize_rotation(number)
  } else {
    0
  };
  let flip = member(scope, object, "flip")?
    .is_some_and(|value| value.boolean_value(scope));
  Ok((rotation, flip))
}

/// Nearest multiple of 90, ties toward positive infinity, then reduced to
/// `[0, 360)`. The residue is the exact value of `floor(number)` modulo 360,
/// so magnitudes past `2^53` still land on the quarter turn `videoFrame-rotation`
/// expects.
pub(crate) fn normalize_rotation(number: f64) -> u16 {
  let residue = nonnegative_residue(number.floor());
  let quarter = (residue + 45) / 90;
  ((quarter % 4) * 90) as u16
}

/// Non-negative residue of an integer-valued `f64` modulo 360.
fn nonnegative_residue(floored: f64) -> i32 {
  if !floored.is_finite() || floored == 0.0 {
    return 0;
  }
  let bits = floored.to_bits();
  let negative = bits >> 63 != 0;
  let exponent = ((bits >> 52) & 0x7ff) as i32;
  let fraction = bits & ((1 << 52) - 1);
  if exponent == 0 {
    return 0;
  }
  let significand = fraction | (1 << 52);
  let power = exponent - 1023 - 52;
  let magnitude = magnitude_mod_360(significand, power);
  if !negative || magnitude == 0 {
    magnitude
  } else {
    360 - magnitude
  }
}

fn magnitude_mod_360(significand: u64, power: i32) -> i32 {
  if power < 0 {
    let shift = (-power) as u32;
    if shift >= 64 {
      return 0;
    }
    return ((significand >> shift) % 360) as i32;
  }
  if power >= 3 {
    // `360 = 8 * 45`, and `2^power` supplies the factor of 8.
    let reduced = (significand % 45) as i32;
    let factor = pow2_mod_45((power - 3) as u32);
    return 8 * ((reduced * factor) % 45);
  }
  ((significand << power) % 360) as i32
}

/// `2^exponent` modulo 45. The order of 2 modulo 45 is 12.
fn pow2_mod_45(exponent: u32) -> i32 {
  let mut result = 1i32;
  for _ in 0..(exponent % 12) {
    result = (result * 2) % 45;
  }
  result
}

pub(crate) fn compose_orientation(
  base_rotation: u16,
  base_flip: bool,
  delta_rotation: u16,
  delta_flip: bool,
) -> (u16, bool) {
  let applied = if base_flip {
    (360 - u32::from(delta_rotation)) % 360
  } else {
    u32::from(delta_rotation)
  };
  let rotation = (u32::from(base_rotation) + applied) % 360;
  (rotation as u16, base_flip ^ delta_flip)
}

fn oriented_display(
  display: (u32, u32),
  explicit: bool,
  before: u16,
  after: u16,
) -> (u32, u32) {
  let swapped = |rotation: u16| rotation == 90 || rotation == 270;
  if explicit || swapped(before) == swapped(after) {
    display
  } else {
    (display.1, display.0)
  }
}

/// Scale a copied frame's display size in coded axes, then apply `rotation`.
///
/// The stored display size is already oriented. A source rotation of 90 or
/// 270 is removed before the visible-rectangle ratio is applied, and the
/// composed rotation swaps the result again.
fn scaled_display(
  visible_width: f64,
  visible_height: f64,
  source_visible_width: f64,
  source_visible_height: f64,
  source_display: (u32, u32),
  source_rotation: u16,
  rotation: u16,
) -> Result<(u32, u32), LayoutError> {
  let aligned = if source_rotation == 90 || source_rotation == 270 {
    (source_display.1, source_display.0)
  } else {
    source_display
  };
  let scaled = display_size(
    visible_width,
    visible_height,
    source_visible_width,
    source_visible_height,
    f64::from(aligned.0),
    f64::from(aligned.1),
  )?;
  Ok(if rotation == 90 || rotation == 270 {
    (scaled.1, scaled.0)
  } else {
    scaled
  })
}

fn required_size(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<u32, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Err(OpError::type_(format!("{name} is required")));
  };
  let size = enforce_u32(scope, value, name)?;
  if size == 0 {
    return Err(OpError::type_(format!("{name} is out of range")));
  }
  Ok(size)
}

fn required_enforce(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<u32, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Err(OpError::type_(format!("{name} is required")));
  };
  enforce_u32(scope, value, name)
}

fn enforce_u32(
  scope: &mut v8::PinScope,
  value: v8::Local<v8::Value>,
  name: &str,
) -> Result<u32, OpError> {
  let number = yuzuko_core::to_number(scope, value)?;
  yuzuko_core::enforce_range_u32(number)
    .ok_or_else(|| OpError::type_(format!("{name} is out of range")))
}

fn finite_member(
  scope: &mut v8::PinScope,
  object: v8::Local<v8::Object>,
  name: &str,
) -> Result<f64, OpError> {
  let Some(value) = member(scope, object, name)? else {
    return Ok(0.0);
  };
  yuzuko_core::to_number(scope, value)
}

fn ensure_size(width: u32, height: u32) -> Result<(), OpError> {
  if width == 0
    || height == 0
    || width > MAX_EDGE
    || height > MAX_EDGE
    || u64::from(width) * u64::from(height) > MAX_PIXELS
  {
    return Err(OpError::type_("The frame is too large"));
  }
  Ok(())
}

fn raster_from_snapshot(snapshot: CanvasSnapshot) -> Result<Raster, OpError> {
  if snapshot.width == 0 || snapshot.height == 0 {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has no pixels",
    ));
  }
  ensure_size(snapshot.width, snapshot.height)?;
  let color = if snapshot.display_p3 {
    ColorSpace::DisplayP3
  } else {
    ColorSpace::Srgb
  };
  let format = if snapshot.float16 {
    SampleFormat::Float16
  } else {
    SampleFormat::Unorm8
  };
  let mut raster = Raster::new(snapshot.width, snapshot.height, color, format)
    .map_err(|_| OpError::type_("The frame is too large"))?;
  if raster.bytes.len() != snapshot.bytes.len() {
    return Err(OpError::dom(
      "InvalidStateError",
      "The canvas has no pixels",
    ));
  }
  raster.bytes = snapshot.bytes;
  Ok(raster)
}

fn is_buffer_source(value: v8::Local<v8::Value>) -> bool {
  v8::Local::<v8::ArrayBuffer>::try_from(value).is_ok()
    || v8::Local::<v8::SharedArrayBuffer>::try_from(value).is_ok()
    || v8::Local::<v8::ArrayBufferView>::try_from(value).is_ok()
}

fn layout_error(error: LayoutError, constructing: bool) -> OpError {
  let message = match error {
    LayoutError::PlaneCount => "The layout plane count is invalid",
    LayoutError::Stride => "The stride is too small",
    LayoutError::Overflow => "The layout exceeds the address space",
    LayoutError::Overlap => "The plane layout overlaps",
    LayoutError::Rect => "The visible rectangle is invalid",
    LayoutError::Alignment => "The visible rectangle is not sample aligned",
    LayoutError::TooSmall => {
      if constructing {
        "data is too small"
      } else {
        "The destination is too small"
      }
    }
    LayoutError::Format => "The pixel format is not supported",
  };
  if error == LayoutError::Format {
    OpError::dom("NotSupportedError", message)
  } else {
    OpError::type_(message)
  }
}

pub(crate) fn write_bytes(
  scope: &mut v8::PinScope,
  dest: v8::Local<v8::Value>,
  bytes: &[u8],
) -> Result<(), OpError> {
  if bytes.is_empty() {
    return require_buffer(scope, dest);
  }
  let size = u64::try_from(bytes.len())
    .map_err(|_| OpError::type_("The destination is too small"))?;
  with_destination(scope, dest, size, |slice| {
    let into = slice
      .get_mut(..bytes.len())
      .ok_or_else(|| OpError::type_("The destination is too small"))?;
    into.copy_from_slice(bytes);
    Ok(())
  })
}

fn require_buffer(
  scope: &mut v8::PinScope,
  dest: v8::Local<v8::Value>,
) -> Result<(), OpError> {
  if v8::Local::<v8::SharedArrayBuffer>::try_from(dest).is_ok() {
    return Ok(());
  }
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(dest) {
    if view
      .buffer(scope)
      .is_some_and(|buffer| buffer.was_detached())
    {
      return Err(OpError::type_("The destination is detached"));
    }
    return Ok(());
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(dest) {
    if buffer.was_detached() {
      return Err(OpError::type_("The destination is detached"));
    }
    return Ok(());
  }
  Err(OpError::type_("The destination is not a BufferSource"))
}

fn with_destination(
  scope: &mut v8::PinScope,
  dest: v8::Local<v8::Value>,
  size: u64,
  write: impl FnOnce(&mut [u8]) -> Result<(), OpError>,
) -> Result<(), OpError> {
  let size = usize::try_from(size)
    .map_err(|_| OpError::type_("The layout exceeds the address space"))?;
  if let Ok(view) = v8::Local::<v8::ArrayBufferView>::try_from(dest) {
    if view.byte_length() < size {
      return Err(OpError::type_("The destination is too small"));
    }
    if let Some(buffer) = view.buffer(scope) {
      if buffer.was_detached() {
        return Err(OpError::type_("The destination is too small"));
      }
      return with_buffer(
        &buffer,
        view.byte_offset(),
        view.byte_length(),
        write,
      );
    }
    // A SharedArrayBuffer view has no ArrayBuffer. `data` includes the offset.
    let data = view.data();
    if data.is_null() {
      return Err(OpError::type_("The destination is detached"));
    }
    let slice = unsafe {
      std::slice::from_raw_parts_mut(data.cast::<u8>(), view.byte_length())
    };
    return write(slice);
  }
  if let Ok(buffer) = v8::Local::<v8::ArrayBuffer>::try_from(dest) {
    if buffer.was_detached() || buffer.byte_length() < size {
      return Err(OpError::type_("The destination is too small"));
    }
    return with_buffer(&buffer, 0, buffer.byte_length(), write);
  }
  if let Ok(buffer) = v8::Local::<v8::SharedArrayBuffer>::try_from(dest) {
    if buffer.byte_length() < size {
      return Err(OpError::type_("The destination is too small"));
    }
    let store = buffer.get_backing_store();
    let Some(data) = store.data() else {
      return Err(OpError::type_("The destination is detached"));
    };
    let slice = unsafe {
      std::slice::from_raw_parts_mut(
        data.as_ptr().cast::<u8>(),
        buffer.byte_length(),
      )
    };
    return write(slice);
  }
  Err(OpError::type_("The destination is not a BufferSource"))
}

fn with_buffer(
  buffer: &v8::ArrayBuffer,
  offset: usize,
  length: usize,
  write: impl FnOnce(&mut [u8]) -> Result<(), OpError>,
) -> Result<(), OpError> {
  let store = buffer.get_backing_store();
  let Some(data) = store.data() else {
    return Err(OpError::type_("The destination is detached"));
  };
  let slice = unsafe {
    std::slice::from_raw_parts_mut(
      data.as_ptr().cast::<u8>().add(offset),
      length,
    )
  };
  write(slice)
}

fn settle(
  scope: &mut v8::PinScope,
  result: Result<Vec<PlaneLayoutOut>, OpError>,
) -> Result<Js, OpError> {
  let Some(resolver) = v8::PromiseResolver::new(scope) else {
    return Err(OpError::type_("Promise is unavailable"));
  };
  let promise = resolver.get_promise(scope);
  match result {
    Ok(layouts) => {
      let value = layout_array(scope, &layouts);
      resolver.resolve(scope, value);
    }
    Err(error) => {
      let rejected = exception_value(scope, error);
      resolver.reject(scope, rejected);
    }
  }
  let promise: v8::Local<v8::Value> = promise.into();
  Ok(Js(v8::Global::new(scope, promise)))
}

fn layout_array<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  layouts: &[PlaneLayoutOut],
) -> v8::Local<'s, v8::Value> {
  let array = v8::Array::new(scope, layouts.len() as i32);
  for (index, layout) in layouts.iter().enumerate() {
    let object = v8::Object::new(scope);
    let offset = v8::Number::new(scope, layout.offset as f64);
    let stride = v8::Number::new(scope, layout.stride as f64);
    let offset_key = v8::String::new(scope, "offset").unwrap();
    let stride_key = v8::String::new(scope, "stride").unwrap();
    let _ =
      object.create_data_property(scope, offset_key.into(), offset.into());
    let _ =
      object.create_data_property(scope, stride_key.into(), stride.into());
    yuzuko_core::define_element(
      scope,
      array.into(),
      index as u32,
      object.into(),
    );
  }
  array.into()
}

fn rect_value(
  scope: &mut v8::PinScope,
  x: f64,
  y: f64,
  width: f64,
  height: f64,
) -> Js {
  let value = dom_rect(scope, x, y, width, height);
  Js(v8::Global::new(scope, value))
}

fn null_value(scope: &mut v8::PinScope) -> Js {
  let value: v8::Local<v8::Value> = v8::null(scope).into();
  Js(v8::Global::new(scope, value))
}

fn dom_rect<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  x: f64,
  y: f64,
  width: f64,
  height: f64,
) -> v8::Local<'s, v8::Value> {
  let global = yuzuko_core::global(scope);
  if let Some(key) = v8::String::new(scope, "DOMRectReadOnly")
    && let Some(ctor) = global.get(scope, key.into())
    && let Ok(ctor) = v8::Local::<v8::Function>::try_from(ctor)
  {
    let args = [
      v8::Number::new(scope, x).into(),
      v8::Number::new(scope, y).into(),
      v8::Number::new(scope, width).into(),
      v8::Number::new(scope, height).into(),
    ];
    if let Some(object) = ctor.new_instance(scope, &args) {
      return object.into();
    }
  }
  let object = v8::Object::new(scope);
  for (name, value) in [
    ("x", x),
    ("y", y),
    ("width", width),
    ("height", height),
    ("top", y),
    ("left", x),
    ("right", x + width),
    ("bottom", y + height),
  ] {
    let key = v8::String::new(scope, name).unwrap();
    let _ = object.create_data_property(
      scope,
      key.into(),
      v8::Number::new(scope, value).into(),
    );
  }
  object.into()
}

fn exception_value<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  error: OpError,
) -> v8::Local<'s, v8::Value> {
  yuzuko_core::exception_value(
    scope,
    error,
    yuzuko_core::DomFallback::Undefined,
    yuzuko_core::StringFailure::Undefined,
  )
}

#[cfg(test)]
mod tests {
  use super::compose_orientation;
  use super::normalize_rotation;

  #[test]
  fn rotation_rounds_like_math_round() {
    let cases = [
      (-315.0, 90),
      (-360.0, 0),
      (-90.0, 270),
      (-45.0, 0),
      (-135.0, 270),
      (-1.0, 0),
      (44.0, 0),
      (45.0, 90),
      (89.9, 90),
      (135.0, 180),
      (315.0, 0),
      (359.0, 0),
      (360.0, 0),
      (450.0, 90),
      (720.0, 0),
      (0.5, 0),
      (-0.5, 0),
      (1080.5, 0),
      (-1080.5, 0),
      (1124.99, 0),
      (-1124.99, 0),
      (1125.0, 90),
      (-1125.0, 0),
      (123456.789, 0),
      (1e6, 270),
      (-1e6, 90),
      ((1u64 << 53) as f64, 0),
      (((1u64 << 53) + 2) as f64, 0),
      (1e15, 270),
      (1e16, 270),
      (1e17, 270),
      (1e20, 270),
      (1e300, 0),
      (-1e300, 0),
      (f64::MAX, 90),
      (-f64::MAX, 270),
      (f64::from_bits(1), 0),
      (-f64::from_bits(1), 0),
    ];
    for (number, expected) in cases {
      assert_eq!(normalize_rotation(number), expected, "{number}");
    }
  }

  #[test]
  fn visible_rect_scales_on_coded_axes() {
    use super::scaled_display;
    assert_eq!(
      scaled_display(2.0, 2.0, 4.0, 2.0, (2, 4), 90, 180).unwrap(),
      (2, 2)
    );
    assert_eq!(
      scaled_display(4.0, 2.0, 4.0, 2.0, (2, 4), 90, 90).unwrap(),
      (2, 4)
    );
    assert_eq!(
      scaled_display(4.0, 2.0, 4.0, 2.0, (4, 2), 0, 90).unwrap(),
      (2, 4)
    );
    assert_eq!(
      scaled_display(2.0, 2.0, 4.0, 2.0, (20, 10), 90, 90).unwrap(),
      (20, 5)
    );
  }

  #[test]
  fn flip_reverses_an_added_rotation() {
    assert_eq!(compose_orientation(90, true, 90, true), (0, false));
    assert_eq!(compose_orientation(0, false, 180, false), (180, false));
    assert_eq!(compose_orientation(90, false, 0, false), (90, false));
  }
}

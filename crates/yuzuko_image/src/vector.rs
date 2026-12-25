//! Resolution-independent picture stored by an SVG `ImageBitmap`.
//!
//! The canvas feature parses the file and rasterizes it. This crate owns the
//! picture so a clone can move the bytes without a canvas or GPU dependency.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::OnceLock;

use kurbo::Affine;
use kurbo::BezPath;
use kurbo::PathEl;

use crate::raster::Crop;
use crate::raster::PixelError;
use crate::raster::Raster;
use crate::raster::normalize_crop;
use crate::raster::output_size;
use crate::raster::within_limits;

pub const MAX_SVG_BYTES: usize = 32 * 1024 * 1024;
const MAX_ITEMS: u32 = 100_000;
const MAX_SEGMENTS: u32 = 1_000_000;
const MAX_STOPS: u32 = 4_096;
const MAX_DASHES: u32 = 1_024;
const MAX_CLIPS: u32 = 64;
const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgDecodeError {
  External,
  TooLarge,
  Corrupt,
}

pub type SvgDecode =
  fn(&[u8], &[(String, Vec<u8>)]) -> Result<VectorPicture, SvgDecodeError>;
pub type SvgRasterize = fn(&VectorPicture) -> Option<Raster>;
pub type SvgFontSnapshot = fn() -> Vec<(String, Vec<u8>)>;

struct SvgHooks {
  decode: SvgDecode,
  rasterize: SvgRasterize,
  fonts: SvgFontSnapshot,
}

static HOOKS: OnceLock<SvgHooks> = OnceLock::new();

pub fn install_svg_hooks(
  decode: SvgDecode,
  rasterize: SvgRasterize,
  fonts: SvgFontSnapshot,
) {
  let _ = HOOKS.set(SvgHooks {
    decode,
    rasterize,
    fonts,
  });
}

pub(crate) fn loaded_svg_fonts() -> Vec<(String, Vec<u8>)> {
  HOOKS.get().map(|hooks| (hooks.fonts)()).unwrap_or_default()
}

pub(crate) fn decode_svg(
  bytes: &[u8],
  fonts: &[(String, Vec<u8>)],
) -> Result<VectorPicture, SvgDecodeError> {
  if bytes.len() > MAX_SVG_BYTES {
    return Err(SvgDecodeError::TooLarge);
  }
  let Some(hooks) = HOOKS.get() else {
    return Err(SvgDecodeError::Corrupt);
  };
  match std::panic::catch_unwind(AssertUnwindSafe(|| {
    (hooks.decode)(bytes, fonts)
  })) {
    Ok(result) => result,
    Err(_) => Err(SvgDecodeError::Corrupt),
  }
}

pub(crate) fn rasterize_picture(picture: &VectorPicture) -> Option<Raster> {
  let hooks = HOOKS.get()?;
  (hooks.rasterize)(picture)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorRule {
  NonZero,
  EvenOdd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorExtend {
  Pad,
  Repeat,
  Reflect,
}

#[derive(Clone, Debug)]
pub struct VectorStop {
  pub offset: f32,
  pub color: [f32; 4],
}

#[derive(Clone, Debug)]
pub enum VectorBrush {
  Solid([f32; 4]),
  Linear {
    start: (f32, f32),
    end: (f32, f32),
    extend: VectorExtend,
    stops: Arc<[VectorStop]>,
  },
  Radial {
    start: (f32, f32, f32),
    end: (f32, f32, f32),
    extend: VectorExtend,
    stops: Arc<[VectorStop]>,
  },
}

#[derive(Clone, Debug)]
pub struct VectorStroke {
  pub width: f32,
  pub cap: u8,
  pub join: u8,
  pub miter: f32,
  pub dash_offset: f32,
  pub dashes: Arc<[f32]>,
}

#[derive(Clone, Debug)]
pub struct VectorClip {
  pub path: Arc<BezPath>,
  pub rule: VectorRule,
  pub transform: [f64; 6],
}

#[derive(Clone, Debug)]
pub enum VectorItem {
  Fill {
    path: Arc<BezPath>,
    rule: VectorRule,
    brush: VectorBrush,
    alpha: f32,
    transform: [f64; 6],
    brush_transform: [f64; 6],
    clips: Arc<[VectorClip]>,
  },
  Stroke {
    path: Arc<BezPath>,
    stroke: VectorStroke,
    brush: VectorBrush,
    alpha: f32,
    transform: [f64; 6],
    brush_transform: [f64; 6],
    clips: Arc<[VectorClip]>,
  },
  Image {
    raster: Arc<Raster>,
    alpha: f32,
    transform: [f64; 6],
    clips: Arc<[VectorClip]>,
  },
}

/// Geometry is the coordinate space of `items`. `width` and `height` are the
/// bitmap size reported to script. A resize changes only the reported size.
#[derive(Clone, Debug)]
pub struct VectorPicture {
  pub width: u32,
  pub height: u32,
  pub geometry_width: f64,
  pub geometry_height: f64,
  pub items: Arc<[VectorItem]>,
}

impl VectorPicture {
  pub fn new(
    width: u32,
    height: u32,
    geometry_width: f64,
    geometry_height: f64,
    items: Vec<VectorItem>,
  ) -> Result<Self, PixelError> {
    if !picture_limits(width, height, geometry_width, geometry_height, &items) {
      return Err(PixelError::TooLarge);
    }
    Ok(Self {
      width,
      height,
      geometry_width,
      geometry_height,
      items: Arc::from(items),
    })
  }

  /// Crop in reported pixels, then flip inside that crop, then change the
  /// reported size. `resizeQuality` does not resample the picture.
  pub fn prepare(
    &self,
    flip_y: bool,
    crop: Option<Crop>,
    resize_width: Option<u32>,
    resize_height: Option<u32>,
  ) -> Result<Self, PixelError> {
    if !self.scalable() {
      return Err(PixelError::Empty);
    }
    let mut items = self.items.iter().cloned().collect::<Vec<_>>();
    let mut geo_w = self.geometry_width;
    let mut geo_h = self.geometry_height;
    let mut rep_w = self.width;
    let mut rep_h = self.height;
    if let Some(crop) = crop {
      let (x, y, cw, ch) = normalize_crop(crop)?;
      let sx = geo_w / f64::from(rep_w);
      let sy = geo_h / f64::from(rep_h);
      let gx = x as f64 * sx;
      let gy = y as f64 * sy;
      let gw = f64::from(cw) * sx;
      let gh = f64::from(ch) * sy;
      if !gw.is_finite() || !gh.is_finite() || gw <= 0.0 || gh <= 0.0 {
        return Err(PixelError::Empty);
      }
      apply_affine(&mut items, Affine::translate((-gx, -gy)))?;
      push_crop_clip(&mut items, gw, gh)?;
      geo_w = gw;
      geo_h = gh;
      rep_w = cw;
      rep_h = ch;
    }
    if flip_y {
      apply_affine(&mut items, Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, geo_h]))?;
    }
    let (rep_w, rep_h) =
      output_size(rep_w, rep_h, resize_width, resize_height)?;
    if !picture_limits(rep_w, rep_h, geo_w, geo_h, &items) {
      return Err(PixelError::TooLarge);
    }
    Ok(Self {
      width: rep_w,
      height: rep_h,
      geometry_width: geo_w,
      geometry_height: geo_h,
      items: Arc::from(items),
    })
  }

  fn scalable(&self) -> bool {
    self.width > 0
      && self.height > 0
      && self.geometry_width.is_finite()
      && self.geometry_height.is_finite()
      && self.geometry_width > 0.0
      && self.geometry_height > 0.0
  }
}

fn picture_limits(
  width: u32,
  height: u32,
  geometry_width: f64,
  geometry_height: f64,
  items: &[VectorItem],
) -> bool {
  within_limits(width, height)
    && geometry_width.is_finite()
    && geometry_height.is_finite()
    && geometry_width > 0.0
    && geometry_height > 0.0
    && items.len() <= MAX_ITEMS as usize
    && segment_count(items) <= MAX_SEGMENTS
}

fn segment_count(items: &[VectorItem]) -> u32 {
  let mut count = 0u32;
  for item in items {
    if let Some(path) = item_path(item) {
      count = count.saturating_add(path_len(path));
    }
    for clip in item_clips(item) {
      count = count.saturating_add(path_len(&clip.path));
    }
  }
  count
}

fn path_len(path: &BezPath) -> u32 {
  u32::try_from(path.elements().len()).unwrap_or(u32::MAX)
}

fn item_path(item: &VectorItem) -> Option<&BezPath> {
  match item {
    VectorItem::Fill { path, .. } | VectorItem::Stroke { path, .. } => {
      Some(path)
    }
    VectorItem::Image { .. } => None,
  }
}

pub fn item_clips(item: &VectorItem) -> &[VectorClip] {
  match item {
    VectorItem::Fill { clips, .. }
    | VectorItem::Stroke { clips, .. }
    | VectorItem::Image { clips, .. } => clips,
  }
}

fn apply_affine(
  items: &mut [VectorItem],
  affine: Affine,
) -> Result<(), PixelError> {
  for item in items {
    match item {
      VectorItem::Fill {
        transform,
        brush_transform,
        clips,
        ..
      }
      | VectorItem::Stroke {
        transform,
        brush_transform,
        clips,
        ..
      } => {
        *transform = compose(affine, *transform);
        *brush_transform = compose(affine, *brush_transform);
        *clips = map_clips(clips, affine)?;
      }
      VectorItem::Image {
        transform, clips, ..
      } => {
        *transform = compose(affine, *transform);
        *clips = map_clips(clips, affine)?;
      }
    }
  }
  Ok(())
}

fn map_clips(
  clips: &[VectorClip],
  affine: Affine,
) -> Result<Arc<[VectorClip]>, PixelError> {
  if clips.len() > MAX_CLIPS as usize {
    return Err(PixelError::TooLarge);
  }
  let mut next = Vec::with_capacity(clips.len());
  for clip in clips {
    next.push(VectorClip {
      path: Arc::clone(&clip.path),
      rule: clip.rule,
      transform: compose(affine, clip.transform),
    });
  }
  Ok(Arc::from(next))
}

fn push_crop_clip(
  items: &mut [VectorItem],
  width: f64,
  height: f64,
) -> Result<(), PixelError> {
  let mut path = BezPath::new();
  path.move_to((0.0, 0.0));
  path.line_to((width, 0.0));
  path.line_to((width, height));
  path.line_to((0.0, height));
  path.close_path();
  let path = Arc::new(path);
  for item in items {
    let next = {
      let clips = item_clips(item);
      if clips.len() >= MAX_CLIPS as usize {
        return Err(PixelError::TooLarge);
      }
      let mut next = clips.to_vec();
      next.push(VectorClip {
        path: Arc::clone(&path),
        rule: VectorRule::NonZero,
        transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
      });
      Arc::<[VectorClip]>::from(next)
    };
    match item {
      VectorItem::Fill { clips, .. }
      | VectorItem::Stroke { clips, .. }
      | VectorItem::Image { clips, .. } => *clips = next,
    }
  }
  Ok(())
}

fn compose(affine: Affine, coeffs: [f64; 6]) -> [f64; 6] {
  (affine * Affine::new(coeffs)).as_coeffs()
}

/// An SVG document after a raster signature has already been ruled out.
///
/// The scan allows a BOM, whitespace, an XML declaration, comments, and a
/// DOCTYPE. The root element's local name is `svg`, ignoring a prefix and
/// ASCII case. A namespace is checked by the decoder.
pub fn looks_like_svg(bytes: &[u8]) -> bool {
  let mut index = 0;
  if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
    index = 3;
  }
  loop {
    index = skip_xml_space(bytes, index);
    if index >= bytes.len() || bytes[index] != b'<' {
      return false;
    }
    if bytes.get(index + 1) == Some(&b'?') {
      let Some(next) = skip_until(bytes, index + 2, b"?>") else {
        return false;
      };
      index = next;
      continue;
    }
    if bytes.get(index..index + 4) == Some(b"<!--") {
      let Some(next) = skip_until(bytes, index + 4, b"-->") else {
        return false;
      };
      index = next;
      continue;
    }
    if bytes.get(index + 1) == Some(&b'!') {
      let Some(next) = skip_doctype(bytes, index) else {
        return false;
      };
      index = next;
      continue;
    }
    if bytes.get(index + 1) == Some(&b'/') {
      return false;
    }
    let name_at = index + 1;
    let mut end = name_at;
    while end < bytes.len()
      && !matches!(bytes[end], b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')
    {
      end += 1;
    }
    return local_name_is_svg(&bytes[name_at..end]);
  }
}

fn skip_xml_space(bytes: &[u8], mut index: usize) -> usize {
  while index < bytes.len()
    && matches!(bytes[index], b' ' | b'\t' | b'\n' | b'\r')
  {
    index += 1;
  }
  index
}

fn skip_until(bytes: &[u8], mut index: usize, marker: &[u8]) -> Option<usize> {
  while index + marker.len() <= bytes.len() {
    if &bytes[index..index + marker.len()] == marker {
      return Some(index + marker.len());
    }
    index += 1;
  }
  None
}

fn skip_doctype(bytes: &[u8], index: usize) -> Option<usize> {
  let rest = bytes.get(index + 2..)?;
  let name_len = b"DOCTYPE".len();
  if rest.len() < name_len || !rest[..name_len].eq_ignore_ascii_case(b"DOCTYPE")
  {
    return None;
  }
  let mut cursor = index + 2 + name_len;
  let mut depth = 0i32;
  let mut quote = 0u8;
  while cursor < bytes.len() {
    let byte = bytes[cursor];
    cursor += 1;
    if quote != 0 {
      if byte == quote {
        quote = 0;
      }
      continue;
    }
    match byte {
      b'"' | b'\'' => quote = byte,
      b'[' => depth += 1,
      b']' => depth -= 1,
      b'>' if depth == 0 => return Some(cursor),
      _ => {}
    }
  }
  None
}

fn local_name_is_svg(name: &[u8]) -> bool {
  if name.is_empty() {
    return false;
  }
  let local = name
    .iter()
    .rposition(|byte| *byte == b':')
    .map(|split| &name[split + 1..])
    .unwrap_or(name);
  local.eq_ignore_ascii_case(b"svg")
}

pub(crate) fn write_picture(
  helper: &dyn v8::ValueSerializerHelper,
  picture: &VectorPicture,
) {
  helper.write_uint32(VERSION);
  helper.write_uint32(picture.width);
  helper.write_uint32(picture.height);
  helper.write_double(picture.geometry_width);
  helper.write_double(picture.geometry_height);
  helper.write_uint32(picture.items.len() as u32);
  for item in picture.items.iter() {
    write_item(helper, item);
  }
}

pub(crate) fn read_picture(
  helper: &dyn v8::ValueDeserializerHelper,
) -> Option<VectorPicture> {
  let mut version = 0u32;
  let mut width = 0u32;
  let mut height = 0u32;
  let mut geometry_width = 0.0;
  let mut geometry_height = 0.0;
  let mut count = 0u32;
  if !helper.read_uint32(&mut version)
    || version != VERSION
    || !helper.read_uint32(&mut width)
    || !helper.read_uint32(&mut height)
    || !helper.read_double(&mut geometry_width)
    || !helper.read_double(&mut geometry_height)
    || !helper.read_uint32(&mut count)
    || count > MAX_ITEMS
    || !within_limits(width, height)
    || !geometry_width.is_finite()
    || !geometry_height.is_finite()
    || geometry_width <= 0.0
    || geometry_height <= 0.0
  {
    return None;
  }
  let mut segments = 0u32;
  let mut items = Vec::with_capacity(count as usize);
  for _ in 0..count {
    items.push(read_item(helper, &mut segments)?);
  }
  if segments > MAX_SEGMENTS {
    return None;
  }
  Some(VectorPicture {
    width,
    height,
    geometry_width,
    geometry_height,
    items: Arc::from(items),
  })
}

fn write_item(helper: &dyn v8::ValueSerializerHelper, item: &VectorItem) {
  match item {
    VectorItem::Fill {
      path,
      rule,
      brush,
      alpha,
      transform,
      brush_transform,
      clips,
    } => {
      helper.write_uint32(1);
      write_path(helper, path);
      helper.write_uint32(rule_code(*rule));
      write_brush(helper, brush);
      write_f32(helper, *alpha);
      write_affine(helper, *transform);
      write_affine(helper, *brush_transform);
      write_clips(helper, clips);
    }
    VectorItem::Stroke {
      path,
      stroke,
      brush,
      alpha,
      transform,
      brush_transform,
      clips,
    } => {
      helper.write_uint32(2);
      write_path(helper, path);
      write_stroke(helper, stroke);
      write_brush(helper, brush);
      write_f32(helper, *alpha);
      write_affine(helper, *transform);
      write_affine(helper, *brush_transform);
      write_clips(helper, clips);
    }
    VectorItem::Image {
      raster,
      alpha,
      transform,
      clips,
    } => {
      helper.write_uint32(3);
      crate::clone::write_raster(helper, raster);
      write_f32(helper, *alpha);
      write_affine(helper, *transform);
      write_clips(helper, clips);
    }
  }
}

fn read_item(
  helper: &dyn v8::ValueDeserializerHelper,
  segments: &mut u32,
) -> Option<VectorItem> {
  let mut kind = 0u32;
  if !helper.read_uint32(&mut kind) {
    return None;
  }
  match kind {
    1 => {
      let path = read_path(helper, segments)?;
      let rule = read_rule(helper)?;
      let brush = read_brush(helper)?;
      let alpha = read_finite_f32(helper)?;
      let transform = read_affine(helper)?;
      let brush_transform = read_affine(helper)?;
      let clips = read_clips(helper, segments)?;
      Some(VectorItem::Fill {
        path,
        rule,
        brush,
        alpha,
        transform,
        brush_transform,
        clips,
      })
    }
    2 => {
      let path = read_path(helper, segments)?;
      let stroke = read_stroke(helper)?;
      let brush = read_brush(helper)?;
      let alpha = read_finite_f32(helper)?;
      let transform = read_affine(helper)?;
      let brush_transform = read_affine(helper)?;
      let clips = read_clips(helper, segments)?;
      Some(VectorItem::Stroke {
        path,
        stroke,
        brush,
        alpha,
        transform,
        brush_transform,
        clips,
      })
    }
    3 => {
      let raster = crate::clone::read_raster(helper)?;
      if !within_limits(raster.width, raster.height) {
        return None;
      }
      let alpha = read_finite_f32(helper)?;
      let transform = read_affine(helper)?;
      let clips = read_clips(helper, segments)?;
      Some(VectorItem::Image {
        raster: Arc::new(raster),
        alpha,
        transform,
        clips,
      })
    }
    _ => None,
  }
}

fn write_path(helper: &dyn v8::ValueSerializerHelper, path: &BezPath) {
  helper.write_uint32(path.elements().len() as u32);
  for element in path.elements() {
    match element {
      PathEl::MoveTo(point) => {
        helper.write_uint32(1);
        write_point(helper, point.x, point.y);
      }
      PathEl::LineTo(point) => {
        helper.write_uint32(2);
        write_point(helper, point.x, point.y);
      }
      PathEl::QuadTo(control, point) => {
        helper.write_uint32(3);
        write_point(helper, control.x, control.y);
        write_point(helper, point.x, point.y);
      }
      PathEl::CurveTo(control1, control2, point) => {
        helper.write_uint32(4);
        write_point(helper, control1.x, control1.y);
        write_point(helper, control2.x, control2.y);
        write_point(helper, point.x, point.y);
      }
      PathEl::ClosePath => helper.write_uint32(5),
    }
  }
}

fn read_path(
  helper: &dyn v8::ValueDeserializerHelper,
  segments: &mut u32,
) -> Option<Arc<BezPath>> {
  let mut count = 0u32;
  if !helper.read_uint32(&mut count) {
    return None;
  }
  *segments = segments.checked_add(count)?;
  if *segments > MAX_SEGMENTS {
    return None;
  }
  let mut path = BezPath::new();
  for _ in 0..count {
    let mut kind = 0u32;
    if !helper.read_uint32(&mut kind) {
      return None;
    }
    match kind {
      1 => {
        let (x, y) = read_point(helper)?;
        path.move_to((x, y));
      }
      2 => {
        let (x, y) = read_point(helper)?;
        path.line_to((x, y));
      }
      3 => {
        let (x1, y1) = read_point(helper)?;
        let (x2, y2) = read_point(helper)?;
        path.quad_to((x1, y1), (x2, y2));
      }
      4 => {
        let (x1, y1) = read_point(helper)?;
        let (x2, y2) = read_point(helper)?;
        let (x3, y3) = read_point(helper)?;
        path.curve_to((x1, y1), (x2, y2), (x3, y3));
      }
      5 => path.close_path(),
      _ => return None,
    }
  }
  Some(Arc::new(path))
}

fn write_brush(helper: &dyn v8::ValueSerializerHelper, brush: &VectorBrush) {
  match brush {
    VectorBrush::Solid(color) => {
      helper.write_uint32(1);
      for channel in color {
        write_f32(helper, *channel);
      }
    }
    VectorBrush::Linear {
      start,
      end,
      extend,
      stops,
    } => {
      helper.write_uint32(2);
      write_f32(helper, start.0);
      write_f32(helper, start.1);
      write_f32(helper, end.0);
      write_f32(helper, end.1);
      helper.write_uint32(extend_code(*extend));
      write_stops(helper, stops);
    }
    VectorBrush::Radial {
      start,
      end,
      extend,
      stops,
    } => {
      helper.write_uint32(3);
      write_f32(helper, start.0);
      write_f32(helper, start.1);
      write_f32(helper, start.2);
      write_f32(helper, end.0);
      write_f32(helper, end.1);
      write_f32(helper, end.2);
      helper.write_uint32(extend_code(*extend));
      write_stops(helper, stops);
    }
  }
}

fn read_brush(helper: &dyn v8::ValueDeserializerHelper) -> Option<VectorBrush> {
  let mut kind = 0u32;
  if !helper.read_uint32(&mut kind) {
    return None;
  }
  match kind {
    1 => {
      let mut color = [0.0; 4];
      for channel in &mut color {
        *channel = read_finite_f32(helper)?;
      }
      Some(VectorBrush::Solid(color))
    }
    2 => {
      let start = (read_finite_f32(helper)?, read_finite_f32(helper)?);
      let end = (read_finite_f32(helper)?, read_finite_f32(helper)?);
      let extend = read_extend(helper)?;
      let stops = read_stops(helper)?;
      Some(VectorBrush::Linear {
        start,
        end,
        extend,
        stops,
      })
    }
    3 => {
      let start = (
        read_finite_f32(helper)?,
        read_finite_f32(helper)?,
        read_finite_f32(helper)?,
      );
      let end = (
        read_finite_f32(helper)?,
        read_finite_f32(helper)?,
        read_finite_f32(helper)?,
      );
      let extend = read_extend(helper)?;
      let stops = read_stops(helper)?;
      Some(VectorBrush::Radial {
        start,
        end,
        extend,
        stops,
      })
    }
    _ => None,
  }
}

fn write_stops(helper: &dyn v8::ValueSerializerHelper, stops: &[VectorStop]) {
  helper.write_uint32(stops.len() as u32);
  for stop in stops {
    write_f32(helper, stop.offset);
    for channel in stop.color {
      write_f32(helper, channel);
    }
  }
}

fn read_stops(
  helper: &dyn v8::ValueDeserializerHelper,
) -> Option<Arc<[VectorStop]>> {
  let mut count = 0u32;
  if !helper.read_uint32(&mut count) || count > MAX_STOPS {
    return None;
  }
  let mut stops = Vec::with_capacity(count as usize);
  for _ in 0..count {
    let offset = read_finite_f32(helper)?;
    let mut color = [0.0; 4];
    for channel in &mut color {
      *channel = read_finite_f32(helper)?;
    }
    stops.push(VectorStop { offset, color });
  }
  Some(Arc::from(stops))
}

fn write_stroke(helper: &dyn v8::ValueSerializerHelper, stroke: &VectorStroke) {
  write_f32(helper, stroke.width);
  helper.write_uint32(u32::from(stroke.cap));
  helper.write_uint32(u32::from(stroke.join));
  write_f32(helper, stroke.miter);
  write_f32(helper, stroke.dash_offset);
  helper.write_uint32(stroke.dashes.len() as u32);
  for dash in stroke.dashes.iter() {
    write_f32(helper, *dash);
  }
}

fn read_stroke(
  helper: &dyn v8::ValueDeserializerHelper,
) -> Option<VectorStroke> {
  let width = read_finite_f32(helper)?;
  let mut cap = 0u32;
  let mut join = 0u32;
  if !helper.read_uint32(&mut cap)
    || !helper.read_uint32(&mut join)
    || cap > 2
    || join > 2
  {
    return None;
  }
  let miter = read_finite_f32(helper)?;
  let dash_offset = read_finite_f32(helper)?;
  let mut count = 0u32;
  if !helper.read_uint32(&mut count) || count > MAX_DASHES {
    return None;
  }
  let mut dashes = Vec::with_capacity(count as usize);
  for _ in 0..count {
    dashes.push(read_finite_f32(helper)?);
  }
  Some(VectorStroke {
    width,
    cap: cap as u8,
    join: join as u8,
    miter,
    dash_offset,
    dashes: Arc::from(dashes),
  })
}

fn write_clips(helper: &dyn v8::ValueSerializerHelper, clips: &[VectorClip]) {
  helper.write_uint32(clips.len() as u32);
  for clip in clips {
    write_path(helper, &clip.path);
    helper.write_uint32(rule_code(clip.rule));
    write_affine(helper, clip.transform);
  }
}

fn read_clips(
  helper: &dyn v8::ValueDeserializerHelper,
  segments: &mut u32,
) -> Option<Arc<[VectorClip]>> {
  let mut count = 0u32;
  if !helper.read_uint32(&mut count) || count > MAX_CLIPS {
    return None;
  }
  let mut clips = Vec::with_capacity(count as usize);
  for _ in 0..count {
    let path = read_path(helper, segments)?;
    let rule = read_rule(helper)?;
    let transform = read_affine(helper)?;
    clips.push(VectorClip {
      path,
      rule,
      transform,
    });
  }
  Some(Arc::from(clips))
}

fn write_affine(helper: &dyn v8::ValueSerializerHelper, coeffs: [f64; 6]) {
  for coeff in coeffs {
    helper.write_double(coeff);
  }
}

fn read_affine(helper: &dyn v8::ValueDeserializerHelper) -> Option<[f64; 6]> {
  let mut coeffs = [0.0; 6];
  for coeff in &mut coeffs {
    if !helper.read_double(coeff) || !coeff.is_finite() {
      return None;
    }
  }
  Some(coeffs)
}

fn write_point(helper: &dyn v8::ValueSerializerHelper, x: f64, y: f64) {
  helper.write_double(x);
  helper.write_double(y);
}

fn read_point(helper: &dyn v8::ValueDeserializerHelper) -> Option<(f64, f64)> {
  let mut x = 0.0;
  let mut y = 0.0;
  if !helper.read_double(&mut x)
    || !helper.read_double(&mut y)
    || !x.is_finite()
    || !y.is_finite()
  {
    return None;
  }
  Some((x, y))
}

fn write_f32(helper: &dyn v8::ValueSerializerHelper, value: f32) {
  helper.write_uint32(value.to_bits());
}

fn read_finite_f32(helper: &dyn v8::ValueDeserializerHelper) -> Option<f32> {
  let mut bits = 0u32;
  if !helper.read_uint32(&mut bits) {
    return None;
  }
  let value = f32::from_bits(bits);
  value.is_finite().then_some(value)
}

fn rule_code(rule: VectorRule) -> u32 {
  match rule {
    VectorRule::NonZero => 0,
    VectorRule::EvenOdd => 1,
  }
}

fn read_rule(helper: &dyn v8::ValueDeserializerHelper) -> Option<VectorRule> {
  let mut code = 0u32;
  if !helper.read_uint32(&mut code) {
    return None;
  }
  match code {
    0 => Some(VectorRule::NonZero),
    1 => Some(VectorRule::EvenOdd),
    _ => None,
  }
}

fn extend_code(extend: VectorExtend) -> u32 {
  match extend {
    VectorExtend::Pad => 0,
    VectorExtend::Repeat => 1,
    VectorExtend::Reflect => 2,
  }
}

fn read_extend(
  helper: &dyn v8::ValueDeserializerHelper,
) -> Option<VectorExtend> {
  let mut code = 0u32;
  if !helper.read_uint32(&mut code) {
    return None;
  }
  match code {
    0 => Some(VectorExtend::Pad),
    1 => Some(VectorExtend::Repeat),
    2 => Some(VectorExtend::Reflect),
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use super::looks_like_svg;

  #[test]
  fn svg_sniff_skips_the_preamble() {
    assert!(looks_like_svg(b"<svg xmlns='http://www.w3.org/2000/svg'/>"));
    assert!(looks_like_svg(
      b"\xef\xbb\xbf\n<?xml version=\"1.0\"?>\n<!-- c --><SVG></SVG>"
    ));
    assert!(looks_like_svg(
      b"<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\"><svg/>"
    ));
    assert!(looks_like_svg(
      b"<!DOCTYPE svg [<!ENTITY x \"a\">]><svg:svg/>"
    ));
    assert!(!looks_like_svg(b"<html></html>"));
    assert!(!looks_like_svg(b"<?xml version=\"1.0\"?><g/>"));
    assert!(!looks_like_svg(b"\x89PNG\r\n\x1a\n"));
    assert!(!looks_like_svg(b""));
  }
}

//! SVG `createImageBitmap`. `usvg` resolves the file. Painting stays on the
//! canvas command list, so the picture can be replayed by either renderer.

mod emit;
mod scan;
mod wrapped_text;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;

use kurbo::Affine;
use kurbo::BezPath;
use parley::GenericFamily;
use yuzuko_image::ImageDecodeError;
use yuzuko_image::PixelError;
use yuzuko_image::SvgDecodeError;
use yuzuko_image::VectorBrush;
use yuzuko_image::VectorClip;
use yuzuko_image::VectorExtend;
use yuzuko_image::VectorItem;
use yuzuko_image::VectorPicture;
use yuzuko_image::VectorRule;
use yuzuko_image::VectorStop;
use yuzuko_image::VectorStroke;
use yuzuko_image::decode_image;
use yuzuko_image::within_limits;

pub(crate) use emit::RecordOpts;
pub(crate) use emit::rasterize;
pub(crate) use emit::rasterize_region;
pub(crate) use emit::record;

const MAX_ITEMS: u32 = 100_000;
const MAX_SEGMENTS: u32 = 1_000_000;
const MAX_STOPS: usize = 4_096;
const MAX_DASHES: usize = 1_024;
const MAX_CLIPS: usize = 64;

pub(crate) fn register() {
  yuzuko_image::install_svg_hooks(
    decode,
    rasterize,
    crate::text::loaded_face_bytes,
  );
}

/// Stack for one decode. A job pool thread has too little for nested elements.
const DECODE_STACK: usize = 32 * 1024 * 1024;

pub(crate) fn decode(
  bytes: &[u8],
  fonts: &[(String, Vec<u8>)],
) -> Result<VectorPicture, SvgDecodeError> {
  stacker::grow(DECODE_STACK, || decode_document(bytes, fonts))
}

fn decode_document(
  bytes: &[u8],
  fonts: &[(String, Vec<u8>)],
) -> Result<VectorPicture, SvgDecodeError> {
  let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
  if bytes.len() > 32 * 1024 * 1024 {
    return Err(SvgDecodeError::TooLarge);
  }
  let text = std::str::from_utf8(bytes).map_err(|_| SvgDecodeError::Corrupt)?;
  // usvg does not parse CSS math. Resolve geometry lengths first so `scan`
  // and the tree see the same user-unit values.
  let rewritten = wrapped_text::substitute_geometry(text);
  let scanned = scan::scan(&rewritten)?;
  let mut database = system_fonts();
  for (family, bytes) in &scanned.fonts {
    install_face(&mut database, family, bytes.clone());
  }
  for (family, bytes) in fonts {
    install_face(&mut database, family, bytes.clone());
  }
  let mut options = usvg::Options {
    resources_dir: None,
    ..Default::default()
  };
  if let Some(size) = scanned.default_size {
    options.default_size = size;
  }
  // usvg 0.51 loads fonts through a resolver. The database is built above,
  // including the faces this document and the caller installed.
  let font_resolver = usvg::FontdbResolver::new(move || database);
  let resolvers = usvg::Resolvers {
    image_href: usvg::ImageHrefResolver {
      resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
      resolve_string: Box::new(|_href, _options, _resolvers| None),
    },
    font: &font_resolver,
  };
  let tree = usvg::Tree::from_data(rewritten.as_bytes(), &options, &resolvers)
    .map_err(|_| SvgDecodeError::Corrupt)?;
  let size = tree.size();
  let width = reported_edge(size.width())?;
  let height = reported_edge(size.height())?;
  if !within_limits(width, height) {
    return Err(SvgDecodeError::TooLarge);
  }
  let mut built = Built::default();
  // Filters, masks, and non-normal blend modes are dropped. Group opacity
  // multiplies each shape instead of isolating the group.
  let mut css = wrapped_text::collect(
    &rewritten,
    f64::from(size.width()),
    f64::from(size.height()),
    &scanned.fonts,
    fonts,
  );
  walk(
    tree.root(),
    Affine::IDENTITY,
    1.0,
    &[],
    &mut built,
    &mut css,
  )?;
  VectorPicture::new(
    width,
    height,
    f64::from(size.width()),
    f64::from(size.height()),
    built.items,
  )
  .map_err(pixel_error)
}

fn reported_edge(value: f32) -> Result<u32, SvgDecodeError> {
  if !value.is_finite() || value <= 0.0 {
    return Err(SvgDecodeError::Corrupt);
  }
  let rounded = value.round();
  if !rounded.is_finite() {
    return Err(SvgDecodeError::TooLarge);
  }
  let edge = if rounded < 1.0 { 1 } else { rounded as u32 };
  if edge == 0 {
    return Err(SvgDecodeError::Corrupt);
  }
  Ok(edge)
}

fn pixel_error(error: PixelError) -> SvgDecodeError {
  match error {
    PixelError::TooLarge => SvgDecodeError::TooLarge,
    PixelError::Empty => SvgDecodeError::Corrupt,
  }
}

fn system_fonts() -> usvg::fontdb::Database {
  static FONTS: OnceLock<usvg::fontdb::Database> = OnceLock::new();
  FONTS
    .get_or_init(|| {
      let mut database = usvg::fontdb::Database::new();
      database.load_system_fonts();
      // The defaults are Arial, Times New Roman, Comic Sans MS, Impact or
      // Papyrus, and Courier New. Those strings are not fontconfig aliases.
      // Canvas resolves the same generics through fontique.
      bind_generic_families(&mut database);
      database
    })
    .clone()
}

#[derive(Clone, Copy)]
enum GenericSlot {
  Sans,
  Serif,
  Cursive,
  Fantasy,
  Mono,
}

fn set_slot(
  database: &mut usvg::fontdb::Database,
  slot: GenericSlot,
  name: String,
) {
  match slot {
    GenericSlot::Sans => database.set_sans_serif_family(name),
    GenericSlot::Serif => database.set_serif_family(name),
    GenericSlot::Cursive => database.set_cursive_family(name),
    GenericSlot::Fantasy => database.set_fantasy_family(name),
    GenericSlot::Mono => database.set_monospace_family(name),
  }
}

fn loaded_family_names(
  database: &usvg::fontdb::Database,
) -> HashMap<String, String> {
  let mut names = HashMap::new();
  for face in database.faces() {
    for (family, _) in &face.families {
      names
        .entry(family.to_ascii_lowercase())
        .or_insert_with(|| family.clone());
    }
  }
  names
}

fn slot_of(generic: GenericFamily) -> GenericSlot {
  match generic {
    GenericFamily::Serif => GenericSlot::Serif,
    GenericFamily::Monospace => GenericSlot::Mono,
    GenericFamily::Cursive => GenericSlot::Cursive,
    GenericFamily::Fantasy => GenericSlot::Fantasy,
    _ => GenericSlot::Sans,
  }
}

fn assign_platform_face(
  database: &mut usvg::fontdb::Database,
  slot: GenericSlot,
  face: &crate::text::PlatformFace,
) {
  let mut present = loaded_family_names(database);
  if !present.contains_key(&face.name.to_ascii_lowercase())
    && !face.bytes.is_empty()
  {
    database.load_font_data(face.bytes.clone());
    present = loaded_family_names(database);
  }
  let Some(name) = present.get(&face.name.to_ascii_lowercase()) else {
    return;
  };
  set_slot(database, slot, name.clone());
}

fn bind_generic_families(database: &mut usvg::fontdb::Database) {
  for (generic, face) in crate::text::generic_faces() {
    let Some(face) = face else {
      continue;
    };
    assign_platform_face(database, slot_of(generic), &face);
  }
}

fn install_face(
  database: &mut usvg::fontdb::Database,
  family: &str,
  bytes: Vec<u8>,
) {
  if family.is_empty() || bytes.is_empty() {
    return;
  }
  let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes);
  let ids = database.load_font_source(usvg::fontdb::Source::Binary(data));
  for id in ids {
    let Some(mut info) = database.face(id).cloned() else {
      continue;
    };
    info.families.insert(
      0,
      (
        family.to_string(),
        usvg::fontdb::Language::English_UnitedStates,
      ),
    );
    info.id = usvg::fontdb::ID::dummy();
    database.remove_face(id);
    database.push_face_info(info);
  }
}

#[derive(Default)]
struct Built {
  items: Vec<VectorItem>,
  segments: u32,
}

fn walk(
  group: &usvg::Group,
  prefix: Affine,
  parent_alpha: f32,
  inherited: &[VectorClip],
  built: &mut Built,
  css: &mut wrapped_text::WrappedText,
) -> Result<(), SvgDecodeError> {
  let alpha = parent_alpha * group.opacity().get();
  if alpha <= 0.0 {
    return Ok(());
  }
  let mut clips = inherited.to_vec();
  if let Some(clip) = group.clip_path() {
    collect_clip(
      clip,
      prefix * affine(group.abs_transform()),
      &mut clips,
      built,
    )?;
  }
  if clips.len() > MAX_CLIPS {
    return Err(SvgDecodeError::TooLarge);
  }
  let clips = Arc::<[VectorClip]>::from(clips);
  for child in group.children() {
    match child {
      usvg::Node::Group(group) => {
        walk(group, prefix, alpha, &clips, built, css)?;
      }
      usvg::Node::Path(path) => emit_path(path, prefix, alpha, &clips, built)?,
      usvg::Node::Image(image) => {
        emit_image(image, prefix, alpha, &clips, built)?
      }
      usvg::Node::Text(text) => {
        if let Some(shape) = css.take(text) {
          emit_css(shape, text, prefix, alpha, &clips, built)?;
        } else {
          walk(text.flattened(), prefix, alpha, &clips, built, css)?;
        }
      }
    }
  }
  Ok(())
}

fn collect_clip(
  clip: &usvg::ClipPath,
  group_abs: Affine,
  clips: &mut Vec<VectorClip>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  let base = group_abs * affine(clip.transform());
  for child in clip.root().children() {
    clip_node(child, base, clips, built)?;
  }
  if let Some(nested) = clip.clip_path() {
    collect_clip(nested, group_abs, clips, built)?;
  }
  Ok(())
}

fn clip_node(
  node: &usvg::Node,
  base: Affine,
  clips: &mut Vec<VectorClip>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  match node {
    usvg::Node::Path(path) if path.is_visible() => {
      let shape = bez_path(path.data(), built)?;
      clips.push(VectorClip {
        path: shape,
        rule: fill_rule(path.fill().map(|fill| fill.rule())),
        transform: coeffs(base * affine(path.abs_transform())),
      });
    }
    usvg::Node::Group(group) => {
      for child in group.children() {
        clip_node(child, base, clips, built)?;
      }
    }
    usvg::Node::Text(text) => {
      for child in text.flattened().children() {
        clip_node(child, base, clips, built)?;
      }
    }
    _ => {}
  }
  Ok(())
}

fn emit_path(
  path: &usvg::Path,
  prefix: Affine,
  alpha: f32,
  clips: &Arc<[VectorClip]>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  if !path.is_visible() {
    return Ok(());
  }
  let shape = bez_path(path.data(), built)?;
  let local = affine(path.abs_transform());
  let placed = Placed {
    prefix,
    local,
    transform: coeffs(prefix * local),
    alpha,
    clips,
  };
  let fill_first = path.paint_order() != usvg::PaintOrder::StrokeAndFill;
  if fill_first {
    emit_fill(path, &shape, &placed, built)?;
    emit_stroke(path, &shape, &placed, built)?;
  } else {
    emit_stroke(path, &shape, &placed, built)?;
    emit_fill(path, &shape, &placed, built)?;
  }
  Ok(())
}

struct Placed<'a> {
  prefix: Affine,
  local: Affine,
  transform: [f64; 6],
  alpha: f32,
  clips: &'a Arc<[VectorClip]>,
}

fn emit_fill(
  path: &usvg::Path,
  shape: &Arc<BezPath>,
  placed: &Placed<'_>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  let Some(fill) = path.fill() else {
    return Ok(());
  };
  let Some(brush) = paint_brush(fill.paint(), placed.prefix, placed.local)?
  else {
    return Ok(());
  };
  let (brush, brush_transform) = brush;
  push_item(
    built,
    VectorItem::Fill {
      path: Arc::clone(shape),
      rule: fill_rule(Some(fill.rule())),
      brush,
      alpha: placed.alpha * fill.opacity().get(),
      transform: placed.transform,
      brush_transform,
      clips: Arc::clone(placed.clips),
    },
  )
}

fn emit_stroke(
  path: &usvg::Path,
  shape: &Arc<BezPath>,
  placed: &Placed<'_>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  let Some(stroke) = path.stroke() else {
    return Ok(());
  };
  let Some(brush) = paint_brush(stroke.paint(), placed.prefix, placed.local)?
  else {
    return Ok(());
  };
  let (brush, brush_transform) = brush;
  push_item(
    built,
    VectorItem::Stroke {
      path: Arc::clone(shape),
      stroke: vector_stroke(stroke)?,
      brush,
      alpha: placed.alpha * stroke.opacity().get(),
      transform: placed.transform,
      brush_transform,
      clips: Arc::clone(placed.clips),
    },
  )
}

fn emit_css(
  shape: wrapped_text::WrappedShape,
  text: &usvg::Text,
  prefix: Affine,
  alpha: f32,
  clips: &Arc<[VectorClip]>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  let transform = coeffs(prefix * affine(text.abs_transform()));
  for drawn in shape.paths {
    let path = share_bez(drawn.path, built)?;
    if drawn.stroke_first {
      emit_css_stroke(drawn.stroke, &path, transform, alpha, clips, built)?;
      emit_css_fill(drawn.fill, &path, transform, alpha, clips, built)?;
    } else {
      emit_css_fill(drawn.fill, &path, transform, alpha, clips, built)?;
      emit_css_stroke(drawn.stroke, &path, transform, alpha, clips, built)?;
    }
  }
  Ok(())
}

fn emit_css_fill(
  color: Option<[f32; 4]>,
  path: &Arc<BezPath>,
  transform: [f64; 6],
  alpha: f32,
  clips: &Arc<[VectorClip]>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  let Some(color) = color else {
    return Ok(());
  };
  push_item(
    built,
    VectorItem::Fill {
      path: Arc::clone(path),
      rule: VectorRule::NonZero,
      brush: VectorBrush::Solid([color[0], color[1], color[2], 1.0]),
      alpha: alpha * color[3],
      transform,
      brush_transform: transform,
      clips: Arc::clone(clips),
    },
  )
}

fn emit_css_stroke(
  stroke: Option<wrapped_text::WrappedStroke>,
  path: &Arc<BezPath>,
  transform: [f64; 6],
  alpha: f32,
  clips: &Arc<[VectorClip]>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  let Some(stroke) = stroke else {
    return Ok(());
  };
  if stroke.width <= 0.0 {
    return Ok(());
  }
  push_item(
    built,
    VectorItem::Stroke {
      path: Arc::clone(path),
      stroke: VectorStroke {
        width: stroke.width,
        cap: stroke.cap,
        join: stroke.join,
        miter: stroke.miter,
        dash_offset: 0.0,
        dashes: Arc::from([]),
      },
      brush: VectorBrush::Solid([
        stroke.color[0],
        stroke.color[1],
        stroke.color[2],
        1.0,
      ]),
      alpha: alpha * stroke.color[3],
      transform,
      brush_transform: transform,
      clips: Arc::clone(clips),
    },
  )
}

fn emit_image(
  image: &usvg::Image,
  prefix: Affine,
  alpha: f32,
  clips: &Arc<[VectorClip]>,
  built: &mut Built,
) -> Result<(), SvgDecodeError> {
  if !image.is_visible() {
    return Ok(());
  }
  let placed = prefix * affine(image.abs_transform());
  match image.kind() {
    usvg::ImageKind::SVG(tree) => {
      // A nested image keeps usvg's unwrapped outlines.
      let mut nested = wrapped_text::WrappedText::default();
      walk(tree.root(), placed, alpha, clips, built, &mut nested)
    }
    usvg::ImageKind::JPEG(bytes)
    | usvg::ImageKind::PNG(bytes)
    | usvg::ImageKind::GIF(bytes)
    | usvg::ImageKind::WEBP(bytes) => {
      let decoded = decode_image(bytes, true).map_err(decode_error)?;
      let raster = decoded.raster;
      let transform =
        image_transform(placed, image, raster.width, raster.height);
      push_item(
        built,
        VectorItem::Image {
          raster: Arc::new(raster),
          alpha,
          transform,
          clips: Arc::clone(clips),
        },
      )
    }
  }
}

fn image_transform(
  placed: Affine,
  image: &usvg::Image,
  decoded_width: u32,
  decoded_height: u32,
) -> [f64; 6] {
  if decoded_width == 0 || decoded_height == 0 {
    return coeffs(placed);
  }
  let sx = f64::from(image.size().width()) / f64::from(decoded_width);
  let sy = f64::from(image.size().height()) / f64::from(decoded_height);
  if (sx - 1.0).abs() < 0.001 && (sy - 1.0).abs() < 0.001 {
    return coeffs(placed);
  }
  coeffs(placed * Affine::scale_non_uniform(sx, sy))
}

fn paint_brush(
  paint: &usvg::Paint,
  prefix: Affine,
  local: Affine,
) -> Result<Option<(VectorBrush, [f64; 6])>, SvgDecodeError> {
  let brush_at =
    |gradient: usvg::Transform| coeffs(prefix * (local * affine(gradient)));
  match paint {
    usvg::Paint::Color(color) => Ok(Some((
      VectorBrush::Solid([
        f32::from(color.red) / 255.0,
        f32::from(color.green) / 255.0,
        f32::from(color.blue) / 255.0,
        1.0,
      ]),
      coeffs(prefix * local),
    ))),
    usvg::Paint::LinearGradient(gradient) => {
      let stops = stops(gradient.stops())?;
      Ok(Some((
        VectorBrush::Linear {
          start: (gradient.x1(), gradient.y1()),
          end: (gradient.x2(), gradient.y2()),
          extend: extend(gradient.spread_method()),
          stops,
        },
        brush_at(gradient.transform()),
      )))
    }
    usvg::Paint::RadialGradient(gradient) => {
      let stops = stops(gradient.stops())?;
      Ok(Some((
        VectorBrush::Radial {
          start: (gradient.fx(), gradient.fy(), gradient.fr().get()),
          end: (gradient.cx(), gradient.cy(), gradient.r().get()),
          extend: extend(gradient.spread_method()),
          stops,
        },
        brush_at(gradient.transform()),
      )))
    }
    usvg::Paint::Pattern(_) => Ok(None),
  }
}

fn stops(stops: &[usvg::Stop]) -> Result<Arc<[VectorStop]>, SvgDecodeError> {
  if stops.len() > MAX_STOPS {
    return Err(SvgDecodeError::TooLarge);
  }
  Ok(Arc::from(
    stops
      .iter()
      .map(|stop| VectorStop {
        offset: stop.offset().get(),
        color: [
          f32::from(stop.color().red) / 255.0,
          f32::from(stop.color().green) / 255.0,
          f32::from(stop.color().blue) / 255.0,
          stop.opacity().get(),
        ],
      })
      .collect::<Vec<_>>(),
  ))
}

fn extend(method: usvg::SpreadMethod) -> VectorExtend {
  match method {
    usvg::SpreadMethod::Pad => VectorExtend::Pad,
    usvg::SpreadMethod::Repeat => VectorExtend::Repeat,
    usvg::SpreadMethod::Reflect => VectorExtend::Reflect,
  }
}

fn vector_stroke(
  stroke: &usvg::Stroke,
) -> Result<VectorStroke, SvgDecodeError> {
  let mut dashes = stroke.dasharray().unwrap_or(&[]).to_vec();
  if dashes.len() % 2 == 1 {
    let extra = dashes.clone();
    dashes.extend(extra);
  }
  if dashes.len() > MAX_DASHES {
    return Err(SvgDecodeError::TooLarge);
  }
  let cap = match stroke.linecap() {
    usvg::LineCap::Butt => 0,
    usvg::LineCap::Round => 1,
    usvg::LineCap::Square => 2,
  };
  let join = match stroke.linejoin() {
    usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => 0,
    usvg::LineJoin::Round => 1,
    usvg::LineJoin::Bevel => 2,
  };
  Ok(VectorStroke {
    width: stroke.width().get(),
    cap,
    join,
    miter: stroke.miterlimit().get(),
    dash_offset: stroke.dashoffset(),
    dashes: Arc::from(dashes),
  })
}

fn push_item(
  built: &mut Built,
  item: VectorItem,
) -> Result<(), SvgDecodeError> {
  if built.items.len() >= MAX_ITEMS as usize {
    return Err(SvgDecodeError::TooLarge);
  }
  let alpha = match &item {
    VectorItem::Fill { alpha, .. }
    | VectorItem::Stroke { alpha, .. }
    | VectorItem::Image { alpha, .. } => *alpha,
  };
  if alpha <= 0.0 {
    return Ok(());
  }
  built.items.push(item);
  Ok(())
}

fn share_bez(
  path: BezPath,
  built: &mut Built,
) -> Result<Arc<BezPath>, SvgDecodeError> {
  let count = u32::try_from(path.elements().len()).unwrap_or(u32::MAX);
  built.segments = built
    .segments
    .checked_add(count)
    .ok_or(SvgDecodeError::TooLarge)?;
  if built.segments > MAX_SEGMENTS {
    return Err(SvgDecodeError::TooLarge);
  }
  Ok(Arc::new(path))
}

fn bez_path(
  path: &usvg::tiny_skia_path::Path,
  built: &mut Built,
) -> Result<Arc<BezPath>, SvgDecodeError> {
  let mut shape = BezPath::new();
  let mut count = 0u32;
  for segment in path.segments() {
    count = count.checked_add(1).ok_or(SvgDecodeError::TooLarge)?;
    match segment {
      usvg::tiny_skia_path::PathSegment::MoveTo(point) => {
        shape.move_to((f64::from(point.x), f64::from(point.y)));
      }
      usvg::tiny_skia_path::PathSegment::LineTo(point) => {
        shape.line_to((f64::from(point.x), f64::from(point.y)));
      }
      usvg::tiny_skia_path::PathSegment::QuadTo(control, point) => {
        shape.quad_to(
          (f64::from(control.x), f64::from(control.y)),
          (f64::from(point.x), f64::from(point.y)),
        );
      }
      usvg::tiny_skia_path::PathSegment::CubicTo(control1, control2, point) => {
        shape.curve_to(
          (f64::from(control1.x), f64::from(control1.y)),
          (f64::from(control2.x), f64::from(control2.y)),
          (f64::from(point.x), f64::from(point.y)),
        );
      }
      usvg::tiny_skia_path::PathSegment::Close => shape.close_path(),
    }
  }
  built.segments = built
    .segments
    .checked_add(count)
    .ok_or(SvgDecodeError::TooLarge)?;
  if built.segments > MAX_SEGMENTS {
    return Err(SvgDecodeError::TooLarge);
  }
  Ok(Arc::new(shape))
}

fn fill_rule(rule: Option<usvg::FillRule>) -> VectorRule {
  match rule {
    Some(usvg::FillRule::EvenOdd) => VectorRule::EvenOdd,
    _ => VectorRule::NonZero,
  }
}

fn affine(transform: usvg::Transform) -> Affine {
  Affine::new([
    f64::from(transform.sx),
    f64::from(transform.ky),
    f64::from(transform.kx),
    f64::from(transform.sy),
    f64::from(transform.tx),
    f64::from(transform.ty),
  ])
}

fn coeffs(affine: Affine) -> [f64; 6] {
  affine.as_coeffs()
}

fn decode_error(error: ImageDecodeError) -> SvgDecodeError {
  match error {
    ImageDecodeError::TooLarge => SvgDecodeError::TooLarge,
    ImageDecodeError::Unsupported | ImageDecodeError::Corrupt => {
      SvgDecodeError::Corrupt
    }
  }
}

#[cfg(test)]
mod tests {
  use super::decode;
  use yuzuko_image::Raster;
  use yuzuko_image::SvgDecodeError;

  fn pixel(raster: &Raster, x: u32, y: u32) -> [u8; 4] {
    let index = ((y * raster.width + x) * 4) as usize;
    [
      raster.bytes[index],
      raster.bytes[index + 1],
      raster.bytes[index + 2],
      raster.bytes[index + 3],
    ]
  }

  #[test]
  fn view_box_sets_the_bitmap_size() {
    let picture = decode(br#"<svg viewBox="0 0 32 24"></svg>"#, &[]).unwrap();
    assert_eq!((picture.width, picture.height), (32, 24));
  }

  #[test]
  fn percent_without_a_view_box_is_rejected() {
    let error =
      decode(br#"<svg width="50%" height="10"></svg>"#, &[]).unwrap_err();
    assert_eq!(error, SvgDecodeError::Corrupt);
  }

  #[test]
  fn a_percentage_calc_without_a_view_box_is_rejected() {
    let error =
      decode(br#"<svg width="calc(50% - 10px)" height="10"></svg>"#, &[])
        .unwrap_err();
    assert_eq!(error, SvgDecodeError::Corrupt);
  }

  #[test]
  fn a_root_calc_sets_the_bitmap_size() {
    let picture = decode(
      br#"<svg width="calc(80px + 20px)" height="calc(30px + 10px)"></svg>"#,
      &[],
    )
    .unwrap();
    assert_eq!((picture.width, picture.height), (100, 40));
  }

  #[test]
  fn a_presentation_calc_offsets_the_rect() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect x="calc(50% - 25px)" y="0" width="10" height="20" fill="red"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 30, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 10, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_style_calc_offsets_the_rect() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect y="0" width="10" height="20" fill="red" style="x: calc(10px + 5px)"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 20, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 5, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_stylesheet_calc_offsets_the_rect() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <style>rect { x: calc(50% - 25px); }</style>
        <rect y="0" width="10" height="20" fill="red"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 30, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 10, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_unitless_presentation_length_stays() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect x="25" y="0" width="calc(10px)" height="20" fill="red"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 30, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 10, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_unitless_style_length_does_not_move_the_rect() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect y="0" width="10" height="calc(20px)" fill="red" style="x: 25"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 5, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 30, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn min_picks_the_smaller_length() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect x="min(80px, 40px)" y="0" width="10" height="20" fill="red"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 45, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 10, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_viewport_unit_uses_the_user_space() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect x="calc(10vw + 5px)" y="0" width="10" height="20" fill="red"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 20, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 5, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn calc_em_uses_the_css_font_size() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" font-size="20" xmlns="http://www.w3.org/2000/svg">
        <rect x="calc(1em)" y="0" width="10" height="20" fill="red"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 25, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 5, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn an_important_presentation_length_is_invalid() {
    let raster = svg_raster(
      r#"<svg width="100" height="40" xmlns="http://www.w3.org/2000/svg">
        <rect x="calc(40px) !important" y="0" width="10" height="20" fill="red" style="x: calc(10px)"/>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 15, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 45, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_stylesheet_does_not_override_a_nested_svg_width() {
    let raster = svg_raster(
      r#"<svg width="40" height="20" xmlns="http://www.w3.org/2000/svg">
        <style>svg.inner { width: calc(10px); height: calc(10px); }</style>
        <svg class="inner" x="0" y="0" width="40" height="20">
          <rect width="40" height="20" fill="red"/>
        </svg>
      </svg>"#,
    );
    assert_eq!(pixel(&raster, 30, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 5, 5), [255, 0, 0, 255]);
  }

  #[test]
  fn an_external_image_rejects_the_file() {
    let error = decode(
      br#"<svg width="10" height="10" xmlns="http://www.w3.org/2000/svg">
        <image href="https://example.com/a.png" width="10" height="10"/>
      </svg>"#,
      &[],
    )
    .unwrap_err();
    assert_eq!(error, SvgDecodeError::External);
  }

  #[test]
  fn an_anchor_href_is_not_a_resource() {
    decode(
      br#"<svg width="8" height="8" xmlns="http://www.w3.org/2000/svg">
        <a href="https://example.com"><rect width="8" height="8" fill="red"/></a>
      </svg>"#,
      &[],
    )
    .unwrap();
  }

  #[test]
  fn a_clip_keeps_the_top_left() {
    let picture = decode(
      br#"<svg width="20" height="20" xmlns="http://www.w3.org/2000/svg">
        <clipPath id="c"><rect width="10" height="10"/></clipPath>
        <rect width="20" height="20" fill="red" clip-path="url(#c)"/>
      </svg>"#,
      &[],
    )
    .unwrap();
    let raster = super::rasterize(&picture).unwrap();
    assert_eq!(pixel(&raster, 5, 5), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 15, 15), [0, 0, 0, 0]);
  }

  #[test]
  fn a_translated_clip_follows_the_group() {
    let picture = decode(
      br#"<svg width="40" height="40" xmlns="http://www.w3.org/2000/svg">
        <clipPath id="c"><rect width="10" height="10"/></clipPath>
        <g transform="translate(10,10)">
          <rect width="20" height="20" fill="red" clip-path="url(#c)"/>
        </g>
      </svg>"#,
      &[],
    )
    .unwrap();
    let raster = super::rasterize(&picture).unwrap();
    assert_eq!(pixel(&raster, 15, 15), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 5, 5), [0, 0, 0, 0]);
    assert_eq!(pixel(&raster, 25, 25), [0, 0, 0, 0]);
  }

  #[test]
  fn an_upscaled_edge_stays_on_one_pixel() {
    let picture = decode(
      br#"<svg width="2" height="2" xmlns="http://www.w3.org/2000/svg">
        <rect width="1" height="2" fill="red"/>
      </svg>"#,
      &[],
    )
    .unwrap();
    let commands = super::record(
      &picture,
      super::RecordOpts {
        draw: kurbo::Affine::scale(10.0),
        canvas_clips: &[],
        dest_clip: None,
        alpha: 1.0,
        shade: crate::paint::shade::Shade::source_over(),
        filter: crate::paint::record::empty_filter(),
      },
    );
    let drawing = crate::paint::record::Drawing::scratch(20, 20, commands);
    let raster = crate::paint::replay::rasterize(&drawing).unwrap();
    assert_eq!(pixel(&raster, 0, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 8, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&raster, 11, 10), [0, 0, 0, 0]);
    assert_eq!(pixel(&raster, 19, 10), [0, 0, 0, 0]);
  }

  #[test]
  fn a_gradient_is_darker_on_the_left() {
    let picture = decode(
      br#"<svg width="20" height="4" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <linearGradient id="g" x1="0" y1="0" x2="20" y2="0">
            <stop offset="0" stop-color="black"/>
            <stop offset="1" stop-color="white"/>
          </linearGradient>
        </defs>
        <rect width="20" height="4" fill="url(#g)"/>
      </svg>"#,
      &[],
    )
    .unwrap();
    let raster = super::rasterize(&picture).unwrap();
    assert!(pixel(&raster, 1, 2)[0] < pixel(&raster, 18, 2)[0]);
  }

  #[test]
  fn an_embedded_data_font_changes_the_glyph() {
    let font = include_bytes!("../../../../../tests/fonts/YuzukoTest.ttf");
    let encoded = base64(font);
    let markup = format!(
      r#"<svg width="64" height="32" xmlns="http://www.w3.org/2000/svg">
        <style>
          @font-face {{ font-family: Embed; src: url("data:font/ttf;base64,{encoded}"); }}
        </style>
        <text x="1" y="26" font-size="28" font-family="Embed">A</text>
      </svg>"#
    );
    let scanned = super::scan::scan(&markup).unwrap();
    assert_eq!(scanned.fonts, vec![("Embed".to_string(), font.to_vec())]);
    let embedded = raster_of(markup.as_bytes(), &[]);
    let fallback = raster_of(
      br#"<svg width="64" height="32" xmlns="http://www.w3.org/2000/svg">
        <text x="1" y="26" font-size="28" font-family="Embed">A</text>
      </svg>"#,
      &[],
    );
    assert_ne!(embedded, fallback);
    let supplied = raster_of(
      br#"<svg width="64" height="32" xmlns="http://www.w3.org/2000/svg">
        <text x="1" y="26" font-size="28" font-family="YuzukoSvg">A</text>
      </svg>"#,
      &[("YuzukoSvg".to_string(), font.to_vec())],
    );
    assert_ne!(supplied, fallback);
  }

  fn raster_of(bytes: &[u8], fonts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let picture = decode(bytes, fonts).unwrap();
    super::rasterize(&picture).unwrap().bytes
  }

  fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] =
      b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut index = 0;
    while index + 3 <= bytes.len() {
      let value = (u32::from(bytes[index]) << 16)
        | (u32::from(bytes[index + 1]) << 8)
        | u32::from(bytes[index + 2]);
      out.push(TABLE[((value >> 18) & 63) as usize] as char);
      out.push(TABLE[((value >> 12) & 63) as usize] as char);
      out.push(TABLE[((value >> 6) & 63) as usize] as char);
      out.push(TABLE[(value & 63) as usize] as char);
      index += 3;
    }
    let rest = bytes.len() - index;
    if rest == 0 {
      return out;
    }
    let mut value = u32::from(bytes[index]) << 16;
    if rest == 2 {
      value |= u32::from(bytes[index + 1]) << 8;
    }
    out.push(TABLE[((value >> 18) & 63) as usize] as char);
    out.push(TABLE[((value >> 12) & 63) as usize] as char);
    if rest == 2 {
      out.push(TABLE[((value >> 6) & 63) as usize] as char);
      out.push('=');
    } else {
      out.push('=');
      out.push('=');
    }
    out
  }

  fn ink_bounds(raster: &Raster) -> (u32, u32, u32, u32) {
    let mut min_x = raster.width;
    let mut min_y = raster.height;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut any = false;
    for y in 0..raster.height {
      for x in 0..raster.width {
        let index = ((y * raster.width + x) * 4 + 3) as usize;
        if raster.bytes[index] == 0 {
          continue;
        }
        any = true;
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
      }
    }
    assert!(any, "expected ink");
    (min_x, min_y, max_x, max_y)
  }

  fn svg_raster(markup: &str) -> Raster {
    let picture = decode(markup.as_bytes(), &[]).unwrap();
    super::rasterize(&picture).unwrap()
  }

  #[test]
  fn inline_size_wraps_a_long_word() {
    let wrapped = svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
    let line = svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    );
    let wrapped = ink_bounds(&wrapped);
    let line = ink_bounds(&line);
    assert!(wrapped.3 > line.3, "wrapped line is taller");
    assert!(wrapped.2 < line.2, "wrapped line is narrower");
  }

  #[test]
  fn a_stylesheet_inline_size_wraps() {
    let wrapped = svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>/* wrap */ text { inline-size: 30px !important; word-break: break-all; }</style>
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    );
    let line = svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    );
    let wrapped = ink_bounds(&wrapped);
    let line = ink_bounds(&line);
    assert!(wrapped.3 > line.3);
    assert!(wrapped.2 < line.2);
  }

  #[test]
  fn white_space_pre_keeps_a_line_break() {
    let preserved = svg_raster(
      "<svg width=\"200\" height=\"80\" xmlns=\"http://www.w3.org/2000/svg\">\n\
        <text x=\"0\" y=\"24\" font-size=\"20\" inline-size=\"180\" white-space=\"pre\">A\nA</text>\n\
      </svg>",
    );
    let collapsed = svg_raster(
      "<svg width=\"200\" height=\"80\" xmlns=\"http://www.w3.org/2000/svg\">\n\
        <text x=\"0\" y=\"24\" font-size=\"20\" inline-size=\"180\" white-space=\"normal\">A\nA</text>\n\
      </svg>",
    );
    assert!(ink_bounds(&preserved).3 > ink_bounds(&collapsed).3);
  }

  #[test]
  fn text_align_end_moves_the_line() {
    let start = svg_raster(
      r#"<svg width="120" height="40" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="30" font-size="20" inline-size="100" text-align="start">A</text>
      </svg>"#,
    );
    let end = svg_raster(
      r#"<svg width="120" height="40" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="30" font-size="20" inline-size="100" text-align="end">A</text>
      </svg>"#,
    );
    assert!(ink_bounds(&end).0 > ink_bounds(&start).0);
  }

  #[test]
  fn a_paint_server_fill_stays_a_gradient() {
    let raster = svg_raster(
      r#"<svg width="80" height="40" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="80" y2="0">
            <stop offset="0" stop-color="black"/>
            <stop offset="1" stop-color="white"/>
          </linearGradient>
        </defs>
        <text x="2" y="32" font-size="28" inline-size="70" fill="url(#g)">H</text>
      </svg>"#,
    );
    let (min_x, _, max_x, _) = ink_bounds(&raster);
    let mid = min_x + (max_x - min_x) / 2;
    let left = mean_red(&raster, min_x, mid);
    let right = mean_red(&raster, mid, max_x + 1);
    assert!(left < right, "gradient left {left} right {right}");
  }

  fn mean_red(raster: &Raster, x0: u32, x1: u32) -> u32 {
    let mut sum = 0u32;
    let mut count = 0u32;
    for y in 0..raster.height {
      for x in x0..x1 {
        let index = ((y * raster.width + x) * 4) as usize;
        if raster.bytes[index + 3] < 128 {
          continue;
        }
        sum += u32::from(raster.bytes[index]);
        count += 1;
      }
    }
    assert!(count > 0, "expected opaque ink");
    sum / count
  }

  fn assert_wraps(markup: &str) {
    let wrapped = ink_bounds(&svg_raster(markup));
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(wrapped.3 > line.3, "wrapped line is taller");
    assert!(wrapped.2 < line.2, "wrapped line is narrower");
  }

  #[test]
  fn important_inline_size_beats_a_later_normal_value() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>
          text { inline-size: 30px ! important; word-break: break-all; }
          text { inline-size: auto; }
        </style>
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    );
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>text { inline-size: 30px !important; word-break: break-all; }</style>
        <text x="0" y="24" font-size="20" font-family="sans-serif" style="inline-size: auto">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_comment_in_a_declaration_still_wraps() {
    let raster = svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>
          text { fill: /* red */ rgb(255, 0, 0); inline-size: /* wide */ 30px; word-break: break-all; }
        </style>
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    );
    let bounds = ink_bounds(&raster);
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(bounds.3 > line.3);
    assert!(bounds.2 < line.2);
    let red = mean_red(&raster, bounds.0, bounds.2 + 1);
    assert!(red > 128, "red {red}");
  }

  #[test]
  fn a_media_rule_does_not_wrap() {
    let media = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>@media all { text { inline-size: 30px; word-break: break-all; } }</style>
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    ));
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(media.3 <= line.3 + 1);
    assert!(media.2 + 2 >= line.2);
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>
          @media all { text { inline-size: 80px; word-break: break-all; } }
          text { inline-size: 30px; word-break: break-all; }
        </style>
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn font_size_em_uses_the_parent() {
    let em = ink_bounds(&svg_raster(
      r#"<svg width="80" height="90" xmlns="http://www.w3.org/2000/svg">
        <g font-size="16">
          <text x="0" y="80" inline-size="70" font-size="10" style="font-size: 2em">A</text>
        </g>
      </svg>"#,
    ));
    let big = ink_bounds(&svg_raster(
      r#"<svg width="80" height="90" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="80" inline-size="70" font-size="32">A</text>
      </svg>"#,
    ));
    let small = ink_bounds(&svg_raster(
      r#"<svg width="80" height="90" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="80" inline-size="70" font-size="20">A</text>
      </svg>"#,
    ));
    let em_y = em.1 as i32;
    assert!(
      (em_y - big.1 as i32).abs() < (em_y - small.1 as i32).abs(),
      "em {} parent {} attribute {}",
      em.1,
      big.1,
      small.1
    );
  }

  #[test]
  fn an_earlier_length_uses_the_winning_font_size() {
    let width = |markup: &str| {
      let (min_x, _, max_x, _) = ink_bounds(&svg_raster(markup));
      max_x - min_x
    };
    let em = width(
      r#"<svg width="220" height="50" xmlns="http://www.w3.org/2000/svg">
        <style>
          text { letter-spacing: 3em; inline-size: 200px; }
          text { font-size: 24px; }
        </style>
        <text x="0" y="40" font-size="8" font-family="sans-serif">AA</text>
      </svg>"#,
    );
    let wide = width(
      r#"<svg width="220" height="50" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="40" font-size="24" font-family="sans-serif" letter-spacing="72" inline-size="200">AA</text>
      </svg>"#,
    );
    let narrow = width(
      r#"<svg width="220" height="50" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="40" font-size="24" font-family="sans-serif" letter-spacing="24" inline-size="200">AA</text>
      </svg>"#,
    );
    assert!(
      em > narrow + (wide - narrow) / 2,
      "em {em} wide {wide} narrow {narrow}"
    );
  }

  #[test]
  fn view_box_percentage_uses_user_space() {
    let width = |inline_size: &str| {
      let (min_x, _, max_x, _) = ink_bounds(&svg_raster(&format!(
        r#"<svg width="200" height="120" viewBox="0 0 100 60" xmlns="http://www.w3.org/2000/svg">
          <text x="0" y="16" font-size="12" font-family="sans-serif" inline-size="{inline_size}" word-break="break-all">AAAAAAAAAAAAAAAA</text>
        </svg>"#
      )));
      max_x - min_x
    };
    let percent = width("20%");
    let narrow = width("20");
    let wide = width("40");
    assert!(
      (percent as i32 - narrow as i32).abs()
        < (percent as i32 - wide as i32).abs(),
      "percent {percent} narrow {narrow} wide {wide}"
    );
  }

  #[test]
  fn nested_svg_percentage_uses_its_viewport() {
    let wrapped = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <svg x="0" y="0" width="36" height="110">
          <text x="0" y="20" font-size="16" font-family="sans-serif" inline-size="100%" word-break="break-all">AAAAAAAA</text>
        </svg>
      </svg>"#,
    ));
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <svg x="0" y="0" width="36" height="110">
          <text x="0" y="20" font-size="16" font-family="sans-serif">AAAAAAAA</text>
        </svg>
      </svg>"#,
    ));
    assert!(wrapped.3 > line.3, "nested {} line {}", wrapped.3, line.3);
  }

  #[test]
  fn a_hidden_tspan_does_not_move_the_anchor() {
    let hidden = ink_bounds(&svg_raster(
      r#"<svg width="80" height="100" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="16" font-size="20" font-family="sans-serif" inline-size="70">
          <tspan display="none" y="90">A</tspan>B
        </text>
      </svg>"#,
    ));
    let shown = ink_bounds(&svg_raster(
      r#"<svg width="80" height="100" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="16" font-size="20" font-family="sans-serif" inline-size="70">B</text>
      </svg>"#,
    ));
    assert!(
      (hidden.1 as i32 - shown.1 as i32).abs() < 8,
      "hidden {} shown {}",
      hidden.1,
      shown.1
    );
  }

  #[test]
  fn a_hidden_paint_server_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <linearGradient id="g"><stop offset="0" stop-color="red"/></linearGradient>
        </defs>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">
          <tspan display="none" fill="url(#g)">A</tspan>AAAAAAAA
        </text>
      </svg>"#,
    );
  }

  #[test]
  fn a_symbol_use_does_not_steal_wrapped_text() {
    let used = ink_bounds(&svg_raster(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <symbol id="s"><text fill="none">AAAAAAAA</text></symbol>
        <use href="#s"/>
        <use href="#s"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    ));
    let clean = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(used.2.abs_diff(clean.2) <= 2, "x {} vs {}", used.2, clean.2);
    assert!(used.3.abs_diff(clean.3) <= 2, "y {} vs {}", used.3, clean.3);
  }

  #[test]
  fn a_used_group_wraps() {
    let wrapped = ink_bounds(&svg_raster(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
        <defs>
          <g id="g">
            <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
          </g>
        </defs>
        <use xlink:href="#g"/>
      </svg>"##,
    ));
    let line = ink_bounds(&svg_raster(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
        <defs>
          <g id="g">
            <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </g>
        </defs>
        <use xlink:href="#g"/>
      </svg>"##,
    ));
    assert!(wrapped.3 > line.3, "wrapped {} line {}", wrapped.3, line.3);
    assert!(wrapped.2 < line.2, "wrapped {} line {}", wrapped.2, line.2);
  }

  #[test]
  fn a_rejected_switch_child_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <switch>
          <text requiredFeatures="http://www.w3.org/TR/SVG11/feature#NotAFeature" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        </switch>
      </svg>"#,
    );
  }

  #[test]
  fn a_used_text_with_an_id_wraps() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <text id="t" x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        </defs>
        <use href="#t"/>
      </svg>"##,
    );
  }

  #[test]
  fn an_id_inside_a_symbol_does_not_steal_wrapped_text() {
    let used = ink_bounds(&svg_raster(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <symbol id="s"><text id="t" fill="none">AAAAAAAA</text></symbol>
        <use href="#s"/>
        <use href="#s"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    ));
    let clean = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(used.2.abs_diff(clean.2) <= 2, "x {} vs {}", used.2, clean.2);
    assert!(used.3.abs_diff(clean.3) <= 2, "y {} vs {}", used.3, clean.3);
  }

  #[test]
  fn a_stylesheet_hidden_tspan_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>.hide { display: none }</style>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan class="hide">NO</tspan>AAAAAAAA</text>
      </svg>"#,
    );
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan style="display: none">NO</tspan>AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_spaced_important_presentation_value_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30px ! important" word-break="break-all" style="inline-size: auto">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_stylesheet_width_sets_the_nested_viewport() {
    let wrapped = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>svg.box { width: 36px; height: 110px; }</style>
        <svg class="box">
          <text x="0" y="20" font-size="16" font-family="sans-serif" inline-size="100%" word-break="break-all">AAAAAAAA</text>
        </svg>
      </svg>"#,
    ));
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>svg.box { width: 36px; height: 110px; }</style>
        <svg class="box">
          <text x="0" y="20" font-size="16" font-family="sans-serif">AAAAAAAA</text>
        </svg>
      </svg>"#,
    ));
    assert!(wrapped.3 > line.3, "nested {} line {}", wrapped.3, line.3);
    assert!(wrapped.2 < line.2, "nested {} line {}", wrapped.2, line.2);
  }

  #[test]
  fn a_title_or_group_inside_text_does_not_change_the_wrap() {
    let clean = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    ));
    for extra in ["<title>caption</title>AAAAAAAA", "<g>NO</g>AAAAAAAA"] {
      let bounds = ink_bounds(&svg_raster(&format!(
        r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
          <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">{extra}</text>
        </svg>"#
      )));
      assert!(
        bounds.0.abs_diff(clean.0) <= 2 && bounds.2.abs_diff(clean.2) <= 2,
        "x {bounds:?} vs {clean:?}"
      );
      assert!(
        bounds.1.abs_diff(clean.1) <= 2 && bounds.3.abs_diff(clean.3) <= 2,
        "y {bounds:?} vs {clean:?}"
      );
    }
  }

  #[test]
  fn a_tref_wraps() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs><text id="src">AAAAAAAA</text></defs>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tref href="#src"/></text>
      </svg>"##,
    );
  }

  #[test]
  fn current_color_fills_the_glyphs() {
    let raster = svg_raster(
      r#"<svg width="80" height="80" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="60" font-size="40" font-family="sans-serif" fill="currentColor" color="red" inline-size="70">A</text>
      </svg>"#,
    );
    let red = mean_red(&raster, 0, raster.width);
    assert!(red > 128, "red {red}");
  }

  #[test]
  fn inherit_undoes_an_earlier_length() {
    let width = |markup: &str| {
      let (min_x, _, max_x, _) = ink_bounds(&svg_raster(markup));
      max_x - min_x
    };
    let inherited = width(
      r#"<svg width="400" height="50" xmlns="http://www.w3.org/2000/svg">
        <style>
          text { letter-spacing: 3em; inline-size: 300px; font-size: 24px; }
          text { letter-spacing: inherit; }
        </style>
        <g>
          <text x="0" y="40" font-family="sans-serif">AA</text>
        </g>
      </svg>"#,
    );
    let tight = width(
      r#"<svg width="400" height="50" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="40" font-size="24" font-family="sans-serif" letter-spacing="0" inline-size="300">AA</text>
      </svg>"#,
    );
    let wide = width(
      r#"<svg width="400" height="50" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="40" font-size="24" font-family="sans-serif" letter-spacing="72" inline-size="300">AA</text>
      </svg>"#,
    );
    assert!(
      (inherited as i32 - tight as i32).abs()
        < (inherited as i32 - wide as i32).abs(),
      "inherited {inherited} tight {tight} wide {wide}"
    );

    let min_y = |markup: &str| ink_bounds(&svg_raster(markup)).1;
    let inherited_y = min_y(
      r#"<svg width="80" height="90" xmlns="http://www.w3.org/2000/svg">
        <g font-size="16">
          <text x="0" y="80" inline-size="70" font-family="sans-serif" style="font-size: 40px; font-size: inherit">A</text>
        </g>
      </svg>"#,
    ) as i32;
    let small = min_y(
      r#"<svg width="80" height="90" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="80" inline-size="70" font-size="16" font-family="sans-serif">A</text>
      </svg>"#,
    ) as i32;
    let big = min_y(
      r#"<svg width="80" height="90" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="80" inline-size="70" font-size="40" font-family="sans-serif">A</text>
      </svg>"#,
    ) as i32;
    assert!(
      (inherited_y - small).abs() < (inherited_y - big).abs(),
      "inherited {inherited_y} small {small} big {big}"
    );
  }

  #[test]
  fn a_first_child_rule_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        <style>text:first-child { display: none }</style>
      </svg>"#,
    );
  }

  #[test]
  fn an_attribute_selector_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>text[fill="none"] { display: none }</style>
        <text fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_marker_does_not_steal_wrapped_text() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <marker id="m">
            <text id="label" fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </marker>
        </defs>
        <path fill="none" d="M 0 0 L 10 0 L 20 0 L 30 0" marker-mid="url(#m)"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_marker_on_the_group_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <marker id="m">
            <text fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </marker>
        </defs>
        <g marker-mid="url(#m)">
          <path fill="none" d="M 0 0 L 10 0 L 20 0 L 30 0"/>
        </g>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_zero_stroke_width_does_not_draw_markers() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <marker id="m">
            <text fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </marker>
        </defs>
        <path fill="none" stroke-width="0" d="M 0 0 L 10 0 L 20 0 L 30 0" marker-mid="url(#m)"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_user_space_marker_ignores_a_zero_stroke() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <marker id="m" markerUnits="userSpaceOnUse">
            <text fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </marker>
        </defs>
        <path fill="none" stroke-width="0" d="M 0 0 L 10 0 L 20 0 L 30 0" marker-mid="url(#m)"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_zero_font_size_tspan_does_not_change_the_wrap() {
    let clean = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    ));
    let bounds = ink_bounds(&svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <linearGradient id="g" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stop-color="red"/>
          </linearGradient>
        </defs>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan font-size="0" fill="url(#g)">caption</tspan>AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(
      bounds.0.abs_diff(clean.0) <= 2 && bounds.2.abs_diff(clean.2) <= 2,
      "x {bounds:?} vs {clean:?}"
    );
    assert!(
      bounds.1.abs_diff(clean.1) <= 2 && bounds.3.abs_diff(clean.3) <= 2,
      "y {bounds:?} vs {clean:?}"
    );
  }

  #[test]
  fn an_adjacent_sibling_rule_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>text + text { display: none }</style>
        <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <g>
          <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        </g>
      </svg>"#,
    );
  }

  #[test]
  fn a_tref_prefers_xlink_href() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
        <defs>
          <text id="src">AAAAAAAA</text>
          <text id="other">A</text>
        </defs>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tref href="#other" xlink:href="#src"/></text>
      </svg>"##,
    );
  }

  #[test]
  fn an_unknown_tref_target_does_not_steal() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <foo id="src">AAAAAAAA</foo>
        <text font-size="20" font-family="sans-serif"><tref href="#src"/></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    );
  }

  #[test]
  fn a_tref_iri_with_trailing_data_does_not_steal() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <text id="id extra">AAAAAAAA</text>
        </defs>
        <text font-size="20" font-family="sans-serif"><tref href="#id extra"/></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    );
  }

  #[test]
  fn an_unknown_container_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <foo>
          <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        </foo>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn text_inside_an_image_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <image>
          <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        </image>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_nested_text_path_does_not_steal() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text font-size="20" font-family="sans-serif"><tspan><textPath href="#p">AAAAAAAA</textPath></tspan></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    );
  }

  #[test]
  fn a_zero_scale_hides_the_text() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <g transform="scale(0)">
          <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        </g>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn an_unparsed_transform_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <g transform="nope">
          <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        </g>
      </svg>"#,
    );
  }

  #[test]
  fn a_marker_shorthand_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <marker id="m">
            <text fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </marker>
        </defs>
        <style>path { marker: url(#m); }</style>
        <path fill="none" d="M 0 0 L 10 0 L 20 0 L 30 0"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_switch_skips_an_unknown_child() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <switch>
          <foo>
            <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </foo>
          <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        </switch>
      </svg>"#,
    );
  }

  #[test]
  fn a_use_iri_with_trailing_data_does_not_steal() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <g id="id extra">
            <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
          </g>
        </defs>
        <use href="#id extra"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    );
  }

  #[test]
  fn a_prefixed_display_hides_the_group() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg" xmlns:svg="http://www.w3.org/2000/svg">
        <g svg:display="none">
          <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        </g>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn display_none_is_case_sensitive() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text display="None" fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn the_first_important_display_wins() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>.hid { display: none !important; }</style>
        <text class="hid" style="display: inline !important" font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_less_specific_important_display_sticks() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>
          text { display: inline !important; }
          .hid { display: none !important; }
        </style>
        <text class="hid" fill="none" font-size="20" font-family="sans-serif">AAAAAAAA</text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_foreign_tspan_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text font-size="20" font-family="sans-serif"><tspan xmlns="http://example.com">AAAAAAAA</tspan></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn text_inside_a_filter_primitive_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <feFlood>
          <text font-size="20" font-family="sans-serif">AAAAAAAA</text>
        </feFlood>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_switch_skips_a_style_child() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <switch>
          <style></style>
          <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
        </switch>
      </svg>"#,
    );
  }

  #[test]
  fn a_zero_scale_tspan_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text font-size="20" font-family="sans-serif"><tspan transform="scale(0)">AAAAAAAA</tspan></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn an_unresolved_text_path_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text font-size="20" font-family="sans-serif"><textPath>AAAAAAAA</textPath></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn an_unresolved_text_path_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA<textPath>ZZ</textPath></text>
      </svg>"#,
    );
  }

  #[test]
  fn a_resolved_text_path_does_not_steal() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <path id="p" d="M 0 20 L 80 20"/>
        <text fill="none" font-size="20" font-family="sans-serif"><textPath href="#p">AAAAAAAA</textPath></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    );
  }

  #[test]
  fn a_hidden_descendant_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text fill="none" font-size="20" font-family="sans-serif"><tspan display="none"><tspan>AAAAAAAA</tspan></tspan></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_zero_scale_descendant_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text fill="none" font-size="20" font-family="sans-serif"><tspan transform="scale(0)"><tspan>AAAAAAAA</tspan></tspan></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_visible_descendant_of_a_hidden_span_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan visibility="hidden"><tspan visibility="visible">AAAAAAAA</tspan></tspan></text>
      </svg>"#,
    );
  }

  #[test]
  fn a_collapsed_span_is_not_painted() {
    let raster = svg_raster(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan visibility="collapse">AAAAAAAA</tspan></text>
      </svg>"#,
    );
    assert!(
      raster
        .bytes
        .iter()
        .skip(3)
        .step_by(4)
        .all(|alpha| *alpha == 0)
    );
  }

  #[test]
  fn a_visible_descendant_of_a_collapsed_span_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan visibility="collapse"><tspan visibility="visible">AAAAAAAA</tspan></tspan></text>
      </svg>"#,
    );
  }

  #[test]
  fn a_hidden_span_does_not_move_the_anchor() {
    let hidden = ink_bounds(&svg_raster(
      r#"<svg width="80" height="100" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="16" font-size="20" font-family="sans-serif" inline-size="70">
          <tspan visibility="hidden" y="90">A</tspan>B
        </text>
      </svg>"#,
    ));
    let shown = ink_bounds(&svg_raster(
      r#"<svg width="80" height="100" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="16" font-size="20" font-family="sans-serif" inline-size="70">B</text>
      </svg>"#,
    ));
    assert!(
      (hidden.1 as i32 - shown.1 as i32).abs() < 8,
      "hidden {} shown {}",
      hidden.1,
      shown.1
    );
  }

  #[test]
  fn a_hidden_descendant_still_wraps() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><tspan display="none"><tspan>AAAAAAAA</tspan></tspan></text>
      </svg>"#,
    );
  }

  #[test]
  fn a_hidden_descendant_paint_server_stays_a_gradient() {
    let raster = svg_raster(
      r#"<svg width="80" height="40" xmlns="http://www.w3.org/2000/svg">
        <defs>
          <linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="80" y2="0">
            <stop offset="0" stop-color="black"/>
            <stop offset="1" stop-color="white"/>
          </linearGradient>
        </defs>
        <text x="2" y="32" font-size="28" inline-size="70" fill="url(#g)"><tspan display="none"><tspan>H</tspan></tspan></text>
      </svg>"#,
    );
    let (min_x, _, max_x, _) = ink_bounds(&raster);
    let mid = min_x + (max_x - min_x) / 2;
    let left = mean_red(&raster, min_x, mid);
    let right = mean_red(&raster, mid, max_x + 1);
    assert!(left < right, "gradient left {left} right {right}");
  }

  #[test]
  fn a_resolved_text_path_stays_unwrapped() {
    let along = ink_bounds(&svg_raster(
      r##"<svg width="200" height="80" xmlns="http://www.w3.org/2000/svg">
        <path id="p" d="M 0 24 L 180 24"/>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><textPath href="#p">AAAAAAAA</textPath></text>
      </svg>"##,
    ));
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="80" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(
      along.3 <= line.3 + 4,
      "textPath {} line {}",
      along.3,
      line.3
    );
  }

  #[test]
  fn a_text_path_attribute_stays_unwrapped() {
    let along = ink_bounds(&svg_raster(
      r#"<svg width="200" height="80" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all"><textPath path="M 0 24 L 180 24">AAAAAAAA</textPath></text>
      </svg>"#,
    ));
    let line = ink_bounds(&svg_raster(
      r#"<svg width="200" height="80" xmlns="http://www.w3.org/2000/svg">
        <text x="0" y="24" font-size="20" font-family="sans-serif">AAAAAAAA</text>
      </svg>"#,
    ));
    assert!(
      along.3 <= line.3 + 4,
      "textPath {} line {}",
      along.3,
      line.3
    );
  }

  #[test]
  fn a_text_path_on_an_empty_rect_does_not_steal() {
    assert_wraps(
      r##"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <rect id="r" width="0" height="10"/>
        <text font-size="20" font-family="sans-serif"><textPath href="#r">AAAAAAAA</textPath></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"##,
    );
  }

  #[test]
  fn a_rejected_descendant_does_not_steal() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <text fill="none" font-size="20" font-family="sans-serif"><tspan requiredFeatures="http://example.com/no"><tspan>AAAAAAAA</tspan></tspan></text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  #[test]
  fn a_less_specific_important_font_size_sticks() {
    assert_wraps(
      r#"<svg width="200" height="120" xmlns="http://www.w3.org/2000/svg">
        <style>
          text { font-size: 20px !important; }
          .zero { font-size: 0 !important; }
        </style>
        <text class="zero" fill="none" font-family="sans-serif">AAAAAAAA</text>
        <text x="0" y="24" font-size="20" font-family="sans-serif" inline-size="30" word-break="break-all">AAAAAAAA</text>
      </svg>"#,
    );
  }

  const YUZUKO_TTF: &[u8] =
    include_bytes!("../../../../../tests/fonts/YuzukoTest.ttf");

  fn sans_id(database: &usvg::fontdb::Database) -> Option<usvg::fontdb::ID> {
    database.query(&usvg::fontdb::Query {
      families: &[usvg::fontdb::Family::SansSerif],
      weight: usvg::fontdb::Weight::NORMAL,
      stretch: usvg::fontdb::Stretch::Normal,
      style: usvg::fontdb::Style::Normal,
    })
  }

  fn yuzuko_face() -> crate::text::PlatformFace {
    crate::text::PlatformFace {
      name: "yuzukotest".to_string(),
      bytes: YUZUKO_TTF.to_vec(),
    }
  }

  #[test]
  fn the_platform_name_uses_the_stored_family() {
    let mut database = usvg::fontdb::Database::new();
    database.load_font_data(YUZUKO_TTF.to_vec());
    super::assign_platform_face(
      &mut database,
      super::GenericSlot::Sans,
      &crate::text::PlatformFace {
        name: "yuzukotest".to_string(),
        bytes: Vec::new(),
      },
    );
    assert_eq!(
      database.family_name(&usvg::fontdb::Family::SansSerif),
      "YuzukoTest"
    );
    assert!(sans_id(&database).is_some());
  }

  #[test]
  fn a_missing_platform_face_is_loaded_from_its_bytes() {
    let mut database = usvg::fontdb::Database::new();
    super::assign_platform_face(
      &mut database,
      super::GenericSlot::Sans,
      &yuzuko_face(),
    );
    assert_eq!(
      database.family_name(&usvg::fontdb::Family::SansSerif),
      "YuzukoTest"
    );
    assert!(sans_id(&database).is_some());
  }

  #[test]
  fn an_unknown_platform_name_keeps_the_default() {
    let mut database = usvg::fontdb::Database::new();
    super::assign_platform_face(
      &mut database,
      super::GenericSlot::Sans,
      &crate::text::PlatformFace {
        name: "NotAFont".to_string(),
        bytes: Vec::new(),
      },
    );
    assert_eq!(
      database.family_name(&usvg::fontdb::Family::SansSerif),
      "Arial"
    );
    assert!(sans_id(&database).is_none());
  }

  #[test]
  fn sans_serif_matches_the_fontique_family() {
    let faces = crate::text::generic_faces();
    let face = faces[0].1.clone().expect("platform sans-serif");
    let database = super::system_fonts();
    let id = sans_id(&database).expect("sans");
    let stored = database.face(id).expect("face");
    assert!(
      stored
        .families
        .iter()
        .any(|(name, _)| { name.eq_ignore_ascii_case(&face.name) })
    );
  }
}

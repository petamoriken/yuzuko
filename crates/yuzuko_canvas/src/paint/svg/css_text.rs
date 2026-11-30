//! SVG 2 auto-wrapped text.
//!
//! A `<text>` with `inline-size` is shaped on this thread with parley and
//! stored as glyph outlines, so the picture stays resolution-independent.
//! usvg has already collapsed white space, so the characters come from the
//! XML. `<textPath>`, vertical writing modes, and a paint-server fill or
//! stroke stay on usvg's flattened paths.

use std::borrow::Cow;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::OnceLock;

use cssparser::AtRuleParser;
use cssparser::BasicParseErrorKind;
use cssparser::CowRcStr;
use cssparser::DeclarationParser;
use cssparser::ParseError;
use cssparser::Parser;
use cssparser::ParserState;
use cssparser::QualifiedRuleParser;
use cssparser::RuleBodyItemParser;
use cssparser::RuleBodyParser;
use cssparser::StyleSheetParser;
use cssparser::Token;
use cssparser::parse_important;
use kurbo::BezPath;
use parley::Alignment;
use parley::AlignmentOptions;
use parley::BaseDirection;
use parley::FontContext;
use parley::FontFamily;
use parley::FontFamilyName;
use parley::FontFeatures;
use parley::FontStyle;
use parley::FontWeight;
use parley::FontWidth;
use parley::GenericFamily;
use parley::LayoutContext;
use parley::LineBreak;
use parley::LineHeight;
use parley::OverflowWrap;
use parley::StyleProperty;
use parley::TextStyle;
use parley::TextWrapMode;
use parley::WhiteSpaceCollapse;
use parley::WordBreak;
use parley::fontique::Blob;
use parley::fontique::FontInfoOverride;
use skrifa::GlyphId;
use skrifa::MetadataProvider;
use skrifa::instance::LocationRef;
use skrifa::instance::NormalizedCoord;
use skrifa::instance::Size;
use skrifa::outline::DrawSettings;
use skrifa::outline::OutlinePen;

/// Outlines for one wrapped `<text>`, in that element's user space.
#[derive(Clone, Default)]
pub(super) struct CssShape {
  pub(super) paths: Vec<CssPath>,
}

#[derive(Clone)]
pub(super) struct CssPath {
  pub(super) path: BezPath,
  pub(super) fill: Option<[f32; 4]>,
  pub(super) stroke: Option<CssStroke>,
  pub(super) stroke_first: bool,
}

#[derive(Clone, Copy)]
pub(super) struct CssStroke {
  pub(super) color: [f32; 4],
  pub(super) width: f32,
  pub(super) cap: u8,
  pub(super) join: u8,
  pub(super) miter: f32,
}

#[derive(Clone)]
struct Anon {
  sample: String,
  shape: Option<CssShape>,
  used: bool,
}

#[derive(Default)]
pub(super) struct CssText {
  by_id: std::collections::HashMap<String, Option<CssShape>>,
  anonymous: Vec<Anon>,
}

impl CssText {
  /// The wrapped shape for this usvg text, when the element opted into CSS
  /// layout. `None` means the caller should draw `flattened()`.
  pub(super) fn take(&mut self, text: &usvg::Text) -> Option<CssShape> {
    if !text.id().is_empty() {
      return self.by_id.get(text.id()).cloned().flatten();
    }
    let sample = chunk_sample(text);
    let slot = self
      .anonymous
      .iter_mut()
      .find(|slot| !slot.used && slot.sample == sample)?;
    slot.used = true;
    slot.shape.clone()
  }
}

pub(super) fn collect(
  xml: &str,
  viewport_w: f64,
  viewport_h: f64,
  embedded: &[(String, Vec<u8>)],
  loaded: &[(String, Vec<u8>)],
  database: &usvg::fontdb::Database,
) -> CssText {
  if !mentions_inline_size(xml) {
    return CssText::default();
  }
  let options = usvg::roxmltree::ParsingOptions {
    allow_dtd: true,
    ..Default::default()
  };
  let Ok(document) =
    usvg::roxmltree::Document::parse_with_options(xml, options)
  else {
    return CssText::default();
  };
  let faces = generic_names(database);
  let mut fonts = layout_fonts(database);
  for (family, bytes) in embedded.iter().chain(loaded) {
    register_face(&mut fonts, family, bytes);
  }
  let mut layout = LayoutContext::new();
  let sheet = stylesheets(&document);
  let root = document.root_element();
  // Percentages use the current user space. A root `viewBox` is that space;
  // otherwise it is the resolved viewport passed in by the decoder.
  let (user_w, user_h) =
    element_viewport(root, viewport_w as f32, viewport_h as f32, None);
  let mut built = CssText::default();
  let mut env = Env {
    fonts: &mut fonts,
    layout: &mut layout,
    cascade: Cascade {
      sheet: &sheet,
      viewport_w: user_w,
      viewport_h: user_h,
      rem: 16.0,
      faces: &faces,
    },
  };
  let mut walk = Walk {
    root,
    stack: Vec::new(),
    force_flat: false,
    inside_use: false,
    depth: 0,
    root_w: user_w,
    root_h: user_h,
  };
  walk_rendered(
    root,
    &Resolved::initial(),
    true,
    &mut env,
    &mut built,
    &mut walk,
  );
  built
}

struct Walk<'doc, 'input> {
  root: usvg::roxmltree::Node<'doc, 'input>,
  stack: Vec<usvg::roxmltree::NodeId>,
  force_flat: bool,
  // usvg parses a `<use>` target with ids ignored, so the copy has no id.
  inside_use: bool,
  depth: u32,
  root_w: f32,
  root_h: f32,
}

struct Env<'a> {
  fonts: &'a mut FontContext,
  layout: &'a mut LayoutContext<Ink>,
  cascade: Cascade<'a>,
}

#[derive(Clone, Copy)]
struct Cascade<'a> {
  sheet: &'a [Rule],
  viewport_w: f32,
  viewport_h: f32,
  rem: f32,
  faces: &'a GenericNames,
}

fn walk_rendered(
  node: usvg::roxmltree::Node<'_, '_>,
  parent: &Resolved,
  is_root: bool,
  env: &mut Env<'_>,
  built: &mut CssText,
  walk: &mut Walk<'_, '_>,
) {
  // usvg drops an unknown name or a foreign namespace, and does not walk
  // its children. `<style>` is parsed for CSS and is not inserted.
  if !usvg_inserts(node) {
    return;
  }
  let name = node.tag_name().name();
  if is_skipped_container(name) || !passes_condition(node) {
    return;
  }
  let mut style = parent.clone();
  let display_none = apply_element(&mut style, node, &env.cascade);
  // A parsed transform that is not finite, or whose scale is zero, hides
  // the element. A value that does not parse still paints.
  if display_none || transform_hides(node, &env.cascade) {
    return;
  }
  let rem = if is_root {
    style.font_size
  } else {
    env.cascade.rem
  };
  let mut child_env = Env {
    fonts: env.fonts,
    layout: env.layout,
    cascade: Cascade { rem, ..env.cascade },
  };
  if name == "svg" && !is_root {
    let (width, height) = element_viewport(
      node,
      child_env.cascade.viewport_w,
      child_env.cascade.viewport_h,
      Some((style.width, style.height)),
    );
    child_env.cascade.viewport_w = width;
    child_env.cascade.viewport_h = height;
  }
  if name == "text" {
    record_text(
      node,
      &style,
      &mut child_env,
      built,
      walk.force_flat,
      walk.inside_use,
    );
    return;
  }
  if name == "use" {
    expand_use(node, &style, &mut child_env, built, walk);
    return;
  }
  if name == "switch" {
    // usvg keeps the first child whose condition passes, even when that
    // child is `display: none`, and does not fall through. Children it
    // never inserts, such as an unknown element, are not candidates.
    if let Some(child) = node
      .children()
      .find(|child| usvg_inserts(*child) && passes_condition(*child))
    {
      walk_rendered(child, &style, false, &mut child_env, built, walk);
    }
    return;
  }
  if is_marker_shape(name) {
    expand_markers(node, &style, &mut child_env, built, walk);
    return;
  }
  // `fe*` elements, `<image>`, and `<stop>` are parsed and not painted,
  // so a `<text>` inside them is not a usvg text node.
  if !matches!(name, "g" | "a" | "svg") {
    return;
  }
  for child in node.children() {
    if child.is_element() {
      walk_rendered(child, &style, false, &mut child_env, built, walk);
    }
  }
}

fn expand_use(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &mut Env<'_>,
  built: &mut CssText,
  walk: &mut Walk<'_, '_>,
) {
  let Some(id) = fragment_id(node) else {
    return;
  };
  let Some(target) = element_by_id(walk.root, id) else {
    return;
  };
  if walk.depth >= usvg::DEFAULT_MAX_DEPTH || walk.stack.contains(&target.id())
  {
    return;
  }
  if use_is_recursive(node, target, walk.root) {
    return;
  }
  walk.depth += 1;
  walk.stack.push(node.id());
  walk.stack.push(target.id());
  let saved_flat = walk.force_flat;
  let saved_use = walk.inside_use;
  walk.inside_use = true;
  if target.tag_name().name() == "symbol" {
    // Symbol text stays on usvg's unwrapped outlines. The placeholder sample
    // stops that instance from consuming a later wrapped `<text>`.
    walk.force_flat = true;
    for child in target.children() {
      if child.is_element() {
        walk_rendered(child, style, false, env, built, walk);
      }
    }
  } else {
    walk_rendered(target, style, false, env, built, walk);
  }
  walk.force_flat = saved_flat;
  walk.inside_use = saved_use;
  walk.stack.pop();
  walk.stack.pop();
  walk.depth -= 1;
}

fn is_marker_shape(name: &str) -> bool {
  matches!(
    name,
    "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon"
  )
}

// Each vertex is its own anonymous text. usvg clears ids inside a marker,
// and the instance still wraps when `inline-size` is set.
fn expand_markers(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &mut Env<'_>,
  built: &mut CssText,
  walk: &mut Walk<'_, '_>,
) {
  if style.visibility_hidden || style.visibility_collapse {
    return;
  }
  if style.marker_start.is_none()
    && style.marker_mid.is_none()
    && style.marker_end.is_none()
  {
    return;
  }
  let Some(verbs) = shape_verbs(node, style, env) else {
    return;
  };
  emit_marker_kind(
    style.marker_start.as_deref(),
    instance_count(&verbs, MarkerPlace::Start),
    style,
    env,
    built,
    walk,
  );
  emit_marker_kind(
    style.marker_mid.as_deref(),
    instance_count(&verbs, MarkerPlace::Mid),
    style,
    env,
    built,
    walk,
  );
  emit_marker_kind(
    style.marker_end.as_deref(),
    instance_count(&verbs, MarkerPlace::End),
    style,
    env,
    built,
    walk,
  );
}

fn emit_marker_kind(
  id: Option<&str>,
  count: usize,
  style: &Resolved,
  env: &mut Env<'_>,
  built: &mut CssText,
  walk: &mut Walk<'_, '_>,
) {
  if count == 0 {
    return;
  }
  let Some(id) = id else {
    return;
  };
  let Some(marker) = element_by_id(walk.root, id) else {
    return;
  };
  if !is_svg_element(marker) || marker.tag_name().name() != "marker" {
    return;
  }
  if walk.depth >= usvg::DEFAULT_MAX_DEPTH || walk.stack.contains(&marker.id())
  {
    return;
  }
  let marker_style = style_of(marker, walk, env);
  let marker_decls = ordered_decls(marker, &env.cascade);
  if !marker_size_ok(
    &marker_decls,
    marker_style.font_size,
    env.cascade.rem,
    env.cascade.viewport_w,
    env.cascade.viewport_h,
  ) || !marker_stroke_ok(&marker_decls, style)
  {
    return;
  }
  let saved_flat = walk.force_flat;
  let saved_use = walk.inside_use;
  walk.force_flat = false;
  walk.inside_use = true;
  walk.depth += 1;
  walk.stack.push(marker.id());
  let mut local = CssText::default();
  // Percentages inside the marker use the referencing shape's viewport.
  // Presentation style comes from the marker's own ancestors.
  let mut nested = Env {
    fonts: env.fonts,
    layout: env.layout,
    cascade: env.cascade,
  };
  for child in marker.children() {
    if child.is_element() {
      walk_rendered(child, &marker_style, false, &mut nested, &mut local, walk);
    }
  }
  walk.stack.pop();
  walk.depth -= 1;
  walk.force_flat = saved_flat;
  walk.inside_use = saved_use;
  for _ in 0..count {
    built.anonymous.extend(local.anonymous.iter().cloned());
  }
}

fn style_of(
  node: usvg::roxmltree::Node<'_, '_>,
  walk: &Walk<'_, '_>,
  env: &Env<'_>,
) -> Resolved {
  let mut chain = Vec::new();
  let mut cursor = Some(node);
  while let Some(current) = cursor {
    chain.push(current);
    cursor = current.parent_element();
  }
  chain.reverse();
  let mut style = Resolved::initial();
  let mut cascade = Cascade {
    sheet: env.cascade.sheet,
    viewport_w: walk.root_w,
    viewport_h: walk.root_h,
    rem: 16.0,
    faces: env.cascade.faces,
  };
  for (index, element) in chain.iter().enumerate() {
    apply_element(&mut style, *element, &cascade);
    if index == 0 {
      cascade.rem = style.font_size;
    }
    if index != 0 && element.tag_name().name() == "svg" {
      let (width, height) = element_viewport(
        *element,
        cascade.viewport_w,
        cascade.viewport_h,
        Some((style.width, style.height)),
      );
      cascade.viewport_w = width;
      cascade.viewport_h = height;
    }
  }
  style
}

fn marker_size_ok(
  decls: &[(String, String)],
  em: f32,
  rem: f32,
  viewport_w: f32,
  viewport_h: f32,
) -> bool {
  let width = marker_edge(decls, "markerwidth", em, rem, Some(viewport_w));
  let height = marker_edge(decls, "markerheight", em, rem, Some(viewport_h));
  width > 0.0 && height > 0.0
}

fn marker_edge(
  decls: &[(String, String)],
  name: &str,
  em: f32,
  rem: f32,
  percent_of: Option<f32>,
) -> f32 {
  match cascaded(decls, name) {
    Some(value) => css_length(strip_important(value), em, rem, percent_of)
      .filter(|length| length.is_finite())
      .unwrap_or(3.0),
    None => 3.0,
  }
}

fn marker_stroke_ok(decls: &[(String, String)], shape: &Resolved) -> bool {
  if cascaded(decls, "markerunits")
    .is_some_and(|value| value.trim() == "userSpaceOnUse")
  {
    return true;
  }
  shape.ink.stroke_width.is_finite() && shape.ink.stroke_width > 0.0
}

fn marker_reference(value: &str) -> Option<String> {
  if value.eq_ignore_ascii_case("none") {
    return None;
  }
  svgtypes::FuncIRI::from_str(value)
    .ok()
    .map(|iri| iri.0.to_string())
    .filter(|id| !id.is_empty())
}

#[derive(Clone, Copy)]
enum MarkerPlace {
  Start,
  Mid,
  End,
}

#[derive(Clone, Copy)]
enum Verb {
  Move,
  Line,
  Quad,
  Cubic,
  Close,
}

fn instance_count(verbs: &[Verb], place: MarkerPlace) -> usize {
  match place {
    MarkerPlace::Start => {
      usize::from(matches!(verbs.first(), Some(Verb::Move)))
    }
    MarkerPlace::End => usize::from(matches!(
      verbs.last(),
      Some(Verb::Line | Verb::Quad | Verb::Cubic | Verb::Close)
    )),
    MarkerPlace::Mid => verbs
      .get(1..verbs.len().saturating_sub(1))
      .map(|middle| {
        middle
          .iter()
          .filter(|verb| {
            matches!(verb, Verb::Move | Verb::Line | Verb::Quad | Verb::Cubic)
          })
          .count()
      })
      .unwrap_or(0),
  }
}

fn shape_verbs(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &Env<'_>,
) -> Option<Vec<Verb>> {
  let decls = ordered_decls(node, &env.cascade);
  let em = style.font_size;
  let rem = env.cascade.rem;
  let width = env.cascade.viewport_w;
  let height = env.cascade.viewport_h;
  match node.tag_name().name() {
    "path" => path_verbs(strip_important(cascaded(&decls, "d")?)),
    "line" => Some(vec![Verb::Move, Verb::Line]),
    "polyline" => {
      points_verbs(strip_important(cascaded(&decls, "points")?), false)
    }
    "polygon" => {
      points_verbs(strip_important(cascaded(&decls, "points")?), true)
    }
    "rect" => rect_verbs(&decls, style, em, rem, width, height),
    "circle" => {
      let diagonal = ((width * width + height * height) / 2.0).sqrt();
      let radius = user_length(&decls, "r", em, rem, Some(diagonal));
      if radius <= 0.0 {
        return None;
      }
      let cx = user_length(&decls, "cx", em, rem, Some(width));
      let cy = user_length(&decls, "cy", em, rem, Some(height));
      Some(ellipse_verbs(cx, cy, radius, radius))
    }
    "ellipse" => {
      let (rx, ry) = paired_radii(&decls, em, rem, width, height);
      if rx <= 0.0 || ry <= 0.0 {
        return None;
      }
      let cx = user_length(&decls, "cx", em, rem, Some(width));
      let cy = user_length(&decls, "cy", em, rem, Some(height));
      Some(ellipse_verbs(cx, cy, rx, ry))
    }
    _ => None,
  }
}

fn rect_verbs(
  decls: &[(String, String)],
  style: &Resolved,
  em: f32,
  rem: f32,
  viewport_w: f32,
  viewport_h: f32,
) -> Option<Vec<Verb>> {
  let width = style.width.filter(|edge| edge.is_finite() && *edge > 0.0)?;
  let height = style
    .height
    .filter(|edge| edge.is_finite() && *edge > 0.0)?;
  let (mut rx, mut ry) = paired_radii(decls, em, rem, viewport_w, viewport_h);
  if rx > width / 2.0 {
    rx = width / 2.0;
  }
  if ry > height / 2.0 {
    ry = height / 2.0;
  }
  if approx_zero(rx) {
    return Some(vec![
      Verb::Move,
      Verb::Line,
      Verb::Line,
      Verb::Line,
      Verb::Close,
    ]);
  }
  let x = user_length(decls, "x", em, rem, Some(viewport_w));
  let y = user_length(decls, "y", em, rem, Some(viewport_h));
  let mut verbs = vec![Verb::Move, Verb::Line];
  push_arc(&mut verbs, (x + width - rx, y), rx, ry, (x + width, y + ry));
  verbs.push(Verb::Line);
  push_arc(
    &mut verbs,
    (x + width, y + height - ry),
    rx,
    ry,
    (x + width - rx, y + height),
  );
  verbs.push(Verb::Line);
  push_arc(
    &mut verbs,
    (x + rx, y + height),
    rx,
    ry,
    (x, y + height - ry),
  );
  verbs.push(Verb::Line);
  push_arc(&mut verbs, (x, y + ry), rx, ry, (x + rx, y));
  verbs.push(Verb::Close);
  Some(verbs)
}

fn paired_radii(
  decls: &[(String, String)],
  em: f32,
  rem: f32,
  viewport_w: f32,
  viewport_h: f32,
) -> (f32, f32) {
  let rx = non_negative_length(decls, "rx", em, rem, Some(viewport_w));
  let ry = non_negative_length(decls, "ry", em, rem, Some(viewport_h));
  match (rx, ry) {
    (None, None) => (0.0, 0.0),
    (Some(rx), None) => (rx, rx),
    (None, Some(ry)) => (ry, ry),
    (Some(rx), Some(ry)) => (rx, ry),
  }
}

fn ellipse_verbs(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Verb> {
  let mut verbs = vec![Verb::Move];
  push_arc(&mut verbs, (cx + rx, cy), rx, ry, (cx, cy + ry));
  push_arc(&mut verbs, (cx, cy + ry), rx, ry, (cx - rx, cy));
  push_arc(&mut verbs, (cx - rx, cy), rx, ry, (cx, cy - ry));
  push_arc(&mut verbs, (cx, cy - ry), rx, ry, (cx + rx, cy));
  verbs.push(Verb::Close);
  verbs
}

fn push_arc(
  verbs: &mut Vec<Verb>,
  from: (f32, f32),
  rx: f32,
  ry: f32,
  to: (f32, f32),
) {
  let svg_arc = kurbo::SvgArc {
    from: kurbo::Point::new(f64::from(from.0), f64::from(from.1)),
    to: kurbo::Point::new(f64::from(to.0), f64::from(to.1)),
    radii: kurbo::Vec2::new(f64::from(rx), f64::from(ry)),
    x_rotation: 0.0,
    large_arc: false,
    sweep: true,
  };
  match kurbo::Arc::from_svg_arc(&svg_arc) {
    Some(arc) => arc.to_cubic_beziers(0.1, |_, _, _| verbs.push(Verb::Cubic)),
    None => verbs.push(Verb::Line),
  }
}

fn path_verbs(data: &str) -> Option<Vec<Verb>> {
  let mut verbs = Vec::new();
  for segment in svgtypes::SimplifyingPathParser::from(data) {
    let Ok(segment) = segment else {
      break;
    };
    verbs.push(match segment {
      svgtypes::SimplePathSegment::MoveTo { .. } => Verb::Move,
      svgtypes::SimplePathSegment::LineTo { .. } => Verb::Line,
      svgtypes::SimplePathSegment::Quadratic { .. } => Verb::Quad,
      svgtypes::SimplePathSegment::CurveTo { .. } => Verb::Cubic,
      svgtypes::SimplePathSegment::ClosePath => Verb::Close,
    });
  }
  (verbs.len() >= 2).then_some(verbs)
}

fn points_verbs(data: &str, close: bool) -> Option<Vec<Verb>> {
  let mut verbs = Vec::new();
  for _ in svgtypes::PointsParser::from(data) {
    verbs.push(if verbs.is_empty() {
      Verb::Move
    } else {
      Verb::Line
    });
  }
  if verbs.len() < 2 {
    return None;
  }
  if close {
    verbs.push(Verb::Close);
  }
  Some(verbs)
}

fn user_length(
  decls: &[(String, String)],
  name: &str,
  em: f32,
  rem: f32,
  percent_of: Option<f32>,
) -> f32 {
  cascaded(decls, name)
    .and_then(|value| css_length(strip_important(value), em, rem, percent_of))
    .filter(|length| length.is_finite())
    .unwrap_or(0.0)
}

fn non_negative_length(
  decls: &[(String, String)],
  name: &str,
  em: f32,
  rem: f32,
  percent_of: Option<f32>,
) -> Option<f32> {
  let length =
    css_length(strip_important(cascaded(decls, name)?), em, rem, percent_of)?;
  (length.is_finite() && length >= 0.0).then_some(length)
}

fn approx_zero(value: f32) -> bool {
  value == 0.0 || value.to_bits().abs_diff(0.0f32.to_bits()) <= 4
}

fn cascaded<'a>(decls: &'a [(String, String)], name: &str) -> Option<&'a str> {
  decls
    .iter()
    .rev()
    .find(|(key, _)| key == name)
    .map(|(_, value)| value.as_str())
}

fn record_text(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &mut Env<'_>,
  built: &mut CssText,
  force_flat: bool,
  inside_use: bool,
) {
  let sample = xml_sample(node, style, &env.cascade);
  let shape = if force_flat || style.visibility_hidden {
    None
  } else {
    layout_text(node, style, env)
  };
  // The in-document element keeps its id. The `<use>` copy does not.
  if !inside_use
    && let Some(id) = node.attribute("id").filter(|id| !id.is_empty())
  {
    if !force_flat {
      built.by_id.entry(id.to_string()).or_insert(shape);
    }
    return;
  }
  // No usvg text node exists when the chunk has no characters, so an
  // empty sample must not occupy a slot.
  if sample.is_empty() {
    return;
  }
  built.anonymous.push(Anon {
    sample,
    shape,
    used: false,
  });
}

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

fn fragment_id<'doc, 'input>(
  node: usvg::roxmltree::Node<'doc, 'input>,
) -> Option<&'doc str> {
  let href = node
    .attributes()
    .find(|attr| attr.name() == "href" && attr.namespace().is_none())
    .or_else(|| {
      node.attributes().find(|attr| {
        attr.name() == "href" && attr.namespace() == Some(XLINK_NS)
      })
    })?;
  iri_id(href.value())
}

fn iri_id(value: &str) -> Option<&str> {
  let id = svgtypes::IRI::from_str(value).ok()?.0;
  (!id.is_empty()).then_some(id)
}

// `<tref>` prefers `xlink:href`. `<use>` keeps the unprefixed `href` first.
fn tref_fragment_id<'doc, 'input>(
  node: usvg::roxmltree::Node<'doc, 'input>,
) -> Option<&'doc str> {
  let href = node
    .attributes()
    .find(|attr| attr.name() == "href" && attr.namespace() == Some(XLINK_NS))
    .or_else(|| {
      node
        .attributes()
        .find(|attr| attr.name() == "href" && attr.namespace().is_none())
    })?;
  iri_id(href.value())
}

fn element_by_id<'doc, 'input>(
  root: usvg::roxmltree::Node<'doc, 'input>,
  id: &str,
) -> Option<usvg::roxmltree::Node<'doc, 'input>> {
  root
    .descendants()
    .find(|node| node.is_element() && node.attribute("id") == Some(id))
}

fn use_is_recursive(
  use_node: usvg::roxmltree::Node<'_, '_>,
  target: usvg::roxmltree::Node<'_, '_>,
  root: usvg::roxmltree::Node<'_, '_>,
) -> bool {
  if target.id() == use_node.id() {
    return true;
  }
  target.descendants().skip(1).any(|node| {
    if !node.is_element() || node.tag_name().name() != "use" {
      return false;
    }
    fragment_id(node)
      .and_then(|id| element_by_id(root, id))
      .is_some_and(|dest| {
        dest.id() == use_node.id() || dest.id() == target.id()
      })
  })
}

fn mentions_inline_size(xml: &str) -> bool {
  xml
    .as_bytes()
    .windows(11)
    .any(|window| window.eq_ignore_ascii_case(b"inline-size"))
}

fn usvg_inserts(node: usvg::roxmltree::Node<'_, '_>) -> bool {
  is_svg_element(node) && node.tag_name().name() != "style"
}

fn is_svg_element(node: usvg::roxmltree::Node<'_, '_>) -> bool {
  if !node.is_element() {
    return false;
  }
  if !matches!(node.tag_name().namespace(), None | Some(SVG_NS)) {
    return false;
  }
  is_known_svg_name(node.tag_name().name())
}

// Element names usvg 0.50 parses. Any other name is ignored with its subtree.
fn is_known_svg_name(name: &str) -> bool {
  matches!(
    name,
    "a"
      | "circle"
      | "clipPath"
      | "defs"
      | "ellipse"
      | "feBlend"
      | "feColorMatrix"
      | "feComponentTransfer"
      | "feComposite"
      | "feConvolveMatrix"
      | "feDiffuseLighting"
      | "feDisplacementMap"
      | "feDistantLight"
      | "feDropShadow"
      | "feFlood"
      | "feFuncA"
      | "feFuncB"
      | "feFuncG"
      | "feFuncR"
      | "feGaussianBlur"
      | "feImage"
      | "feMerge"
      | "feMergeNode"
      | "feMorphology"
      | "feOffset"
      | "fePointLight"
      | "feSpecularLighting"
      | "feSpotLight"
      | "feTile"
      | "feTurbulence"
      | "filter"
      | "g"
      | "image"
      | "line"
      | "linearGradient"
      | "marker"
      | "mask"
      | "path"
      | "pattern"
      | "polygon"
      | "polyline"
      | "radialGradient"
      | "rect"
      | "stop"
      | "style"
      | "svg"
      | "switch"
      | "symbol"
      | "text"
      | "textPath"
      | "tref"
      | "tspan"
      | "use"
  )
}

fn is_skipped_container(name: &str) -> bool {
  matches!(
    name,
    "clipPath"
      | "mask"
      | "pattern"
      | "marker"
      | "symbol"
      | "defs"
      | "filter"
      | "linearGradient"
      | "radialGradient"
      | "style"
      | "script"
      | "title"
      | "desc"
      | "metadata"
      | "foreignObject"
  )
}

// Feature strings usvg 0.50 accepts, with its default language list of `en`.
const SVG_FEATURES: &[&str] = &[
  "http://www.w3.org/TR/SVG11/feature#SVGDOM-static",
  "http://www.w3.org/TR/SVG11/feature#SVG-static",
  "http://www.w3.org/TR/SVG11/feature#CoreAttribute",
  "http://www.w3.org/TR/SVG11/feature#Structure",
  "http://www.w3.org/TR/SVG11/feature#BasicStructure",
  "http://www.w3.org/TR/SVG11/feature#ContainerAttribute",
  "http://www.w3.org/TR/SVG11/feature#ConditionalProcessing",
  "http://www.w3.org/TR/SVG11/feature#Image",
  "http://www.w3.org/TR/SVG11/feature#Style",
  "http://www.w3.org/TR/SVG11/feature#Shape",
  "http://www.w3.org/TR/SVG11/feature#Text",
  "http://www.w3.org/TR/SVG11/feature#BasicText",
  "http://www.w3.org/TR/SVG11/feature#PaintAttribute",
  "http://www.w3.org/TR/SVG11/feature#BasicPaintAttribute",
  "http://www.w3.org/TR/SVG11/feature#OpacityAttribute",
  "http://www.w3.org/TR/SVG11/feature#GraphicsAttribute",
  "http://www.w3.org/TR/SVG11/feature#BasicGraphicsAttribute",
  "http://www.w3.org/TR/SVG11/feature#Marker",
  "http://www.w3.org/TR/SVG11/feature#Gradient",
  "http://www.w3.org/TR/SVG11/feature#Pattern",
  "http://www.w3.org/TR/SVG11/feature#Clip",
  "http://www.w3.org/TR/SVG11/feature#BasicClip",
  "http://www.w3.org/TR/SVG11/feature#Mask",
  "http://www.w3.org/TR/SVG11/feature#Filter",
  "http://www.w3.org/TR/SVG11/feature#BasicFilter",
  "http://www.w3.org/TR/SVG11/feature#XlinkAttribute",
];

fn passes_condition(node: usvg::roxmltree::Node<'_, '_>) -> bool {
  if node.attribute("requiredExtensions").is_some() {
    return false;
  }
  if let Some(features) = node.attribute("requiredFeatures") {
    for feature in features.split(' ') {
      if !SVG_FEATURES.contains(&feature) {
        return false;
      }
    }
  }
  system_language_matches(node)
}

fn system_language_matches(node: usvg::roxmltree::Node<'_, '_>) -> bool {
  let Some(langs) = node.attribute("systemLanguage") else {
    return true;
  };
  langs.split(',').any(|lang| {
    let lang = lang.trim();
    lang == "en" || (lang.split('-').next() == Some("en") && lang.contains('-'))
  })
}

fn chunk_sample(text: &usvg::Text) -> String {
  let mut raw = String::new();
  for chunk in text.chunks() {
    raw.push_str(chunk.text());
  }
  collapse_sample(&raw)
}

fn xml_sample(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &Cascade<'_>,
) -> String {
  let mut raw = String::new();
  collect_chars(node, style, env, &mut raw);
  collapse_sample(&raw)
}

fn collect_chars(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &Cascade<'_>,
  raw: &mut String,
) {
  // usvg omits this span's characters when it is not visible or its font-size
  // is not positive, then still walks children. A descendant can show again.
  let paints = text_parent_paints(node, env);
  for child in node.children() {
    if child.is_text() {
      if paints {
        raw.push_str(child.text().unwrap_or(""));
      }
      continue;
    }
    if !kept_text_child(node, child) {
      continue;
    }
    let name = child.tag_name().name();
    let mut nested = style.clone();
    apply_element(&mut nested, child, env);
    // A `textPath` whose path does not resolve is left out of the chunk,
    // including its descendants. A resolved path stays in the chunk.
    if name == "textPath" && !text_path_kept(child, env) {
      continue;
    }
    if name == "tref" {
      if text_parent_paints(child, env) {
        raw.push_str(&tref_chars(child));
      }
      continue;
    }
    collect_chars(child, &nested, env, raw);
  }
}

// The element that owns a text node. `display: none`, a rejected condition,
// and a zero scale hide that element's own characters only.
fn text_parent_paints(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  !usvg_display_none(node, env)
    && passes_condition(node)
    && !transform_hides(node, env)
    && font_paints(node, env)
}

fn font_paints(node: usvg::roxmltree::Node<'_, '_>, env: &Cascade<'_>) -> bool {
  let size = usvg_font_size(node, env);
  size.is_finite() && size > 0.0
}

fn is_text_content(name: &str) -> bool {
  matches!(name, "tspan" | "textPath" | "a" | "tref")
}

// usvg only parses `tspan`, `a`, `textPath`, and `tref` inside `<text>`.
// `textPath` has to be a direct child of `<text>`; a nested one is dropped.
fn kept_text_child(
  parent: usvg::roxmltree::Node<'_, '_>,
  child: usvg::roxmltree::Node<'_, '_>,
) -> bool {
  if !is_svg_element(child) || !is_text_content(child.tag_name().name()) {
    return false;
  }
  child.tag_name().name() != "textPath" || parent.tag_name().name() == "text"
}

fn tref_chars(node: usvg::roxmltree::Node<'_, '_>) -> String {
  let Some(id) = tref_fragment_id(node) else {
    return String::new();
  };
  let Some(target) = element_by_id(node.document().root_element(), id) else {
    return String::new();
  };
  // The target has to be an element usvg knows. Character data inside an
  // unknown element, or one in another namespace, is not collected.
  if !is_svg_element(target) {
    return String::new();
  }
  let mut raw = String::new();
  for desc in target.descendants() {
    if desc.is_text() {
      raw.push_str(desc.text().unwrap_or(""));
    }
  }
  raw
}

fn collapse_sample(text: &str) -> String {
  let mut out = String::new();
  let mut space = false;
  for ch in text.chars() {
    if ch.is_whitespace() {
      space = true;
      continue;
    }
    if space && !out.is_empty() {
      out.push(' ');
    }
    space = false;
    out.push(ch);
  }
  out
}

fn layout_text(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &mut Env<'_>,
) -> Option<CssShape> {
  let inline = style.inline_size?;
  if !inline.is_finite() || inline <= 0.0 || !style.horizontal {
    return None;
  }
  if has_text_path(node, &env.cascade)
    || has_paint_server(node, style, &env.cascade)
  {
    return None;
  }
  let (anchor_x, anchor_y) = anchor(node, style, &env.cascade);
  let root = parley_style(style, env.cascade.faces);
  let cascade = env.cascade;
  let mut builder = env.layout.tree_builder(env.fonts, 1.0, false, &root);
  builder.set_base_direction(style.direction);
  push_children(&mut builder, node, style, &cascade);
  let (mut layout, _) = builder.build();
  layout.set_alignment(
    style.align,
    AlignmentOptions {
      align_when_overflowing: true,
      last_line_alignment: style.align_last,
    },
  );
  layout.break_all_lines(Some(inline));
  let shape = outline_layout(&layout, style, anchor_x, anchor_y, inline);
  let meaningful = xml_sample(node, style, &env.cascade);
  if shape.paths.is_empty() && !meaningful.is_empty() {
    None
  } else {
    Some(shape)
  }
}

fn has_text_path(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  node.children().any(|child| {
    is_svg_element(child)
      && child.tag_name().name() == "textPath"
      && text_path_kept(child, env)
  })
}

// usvg keeps a direct `textPath` when its `path` parses, or when `href`
// points at a shape that converts. `path` wins, and a failed `path` falls
// through to `href`.
fn text_path_kept(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  if usvg_specified(node, env, "path")
    .is_some_and(|value| path_verbs(&value).is_some())
  {
    return true;
  }
  let Some(id) = fragment_id(node) else {
    return false;
  };
  let Some(target) = element_by_id(node.document().root_element(), id) else {
    return false;
  };
  is_svg_element(target) && referenced_shape_kept(target, env)
}

fn referenced_shape_kept(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  let em = usvg_font_size(node, env);
  let width = env.viewport_w;
  let height = env.viewport_h;
  match node.tag_name().name() {
    "path" => usvg_specified(node, env, "d")
      .is_some_and(|value| path_verbs(&value).is_some()),
    "line" => true,
    "polyline" => referenced_points(node, env, false),
    "polygon" => referenced_points(node, env, true),
    "rect" => {
      positive_user(node, env, "width", width, em)
        && positive_user(node, env, "height", height, em)
    }
    "circle" => {
      let diagonal = ((width * width + height * height) / 2.0).sqrt();
      positive_user(node, env, "r", diagonal, em)
    }
    "ellipse" => referenced_ellipse(node, env, em, width, height),
    _ => false,
  }
}

fn referenced_points(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
  close: bool,
) -> bool {
  usvg_specified(node, env, "points")
    .is_some_and(|value| points_verbs(&value, close).is_some())
}

fn positive_user(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
  name: &str,
  percent_of: f32,
  em: f32,
) -> bool {
  usvg_specified(node, env, name)
    .and_then(|value| usvg_user_px(&value, percent_of, em))
    .is_some_and(|length| length > 0.0)
}

fn referenced_ellipse(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
  em: f32,
  width: f32,
  height: f32,
) -> bool {
  let rx = nonnegative_user(node, env, "rx", width, em);
  let ry = nonnegative_user(node, env, "ry", height, em);
  let (rx, ry) = match (rx, ry) {
    (None, None) => return false,
    (Some(rx), None) => (rx, rx),
    (None, Some(ry)) => (ry, ry),
    (Some(rx), Some(ry)) => (rx, ry),
  };
  rx > 0.0 && ry > 0.0
}

fn nonnegative_user(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
  name: &str,
  percent_of: f32,
  em: f32,
) -> Option<f32> {
  let length = usvg_user_px(&usvg_specified(node, env, name)?, percent_of, em)?;
  (length >= 0.0).then_some(length)
}

fn usvg_user_px(value: &str, percent_of: f32, em: f32) -> Option<f32> {
  let length = svgtypes::Length::from_str(value).ok()?;
  let number = length.number as f32;
  let px = match length.unit {
    svgtypes::LengthUnit::None | svgtypes::LengthUnit::Px => number,
    svgtypes::LengthUnit::Em => number * em,
    svgtypes::LengthUnit::Ex => number * em / 2.0,
    svgtypes::LengthUnit::In => number * 96.0,
    svgtypes::LengthUnit::Cm => number * 96.0 / 2.54,
    svgtypes::LengthUnit::Mm => number * 96.0 / 25.4,
    svgtypes::LengthUnit::Pt => number * 96.0 / 72.0,
    svgtypes::LengthUnit::Pc => number * 96.0 / 6.0,
    svgtypes::LengthUnit::Percent => number * percent_of * 0.01,
  };
  px.is_finite().then_some(px)
}

fn has_paint_server(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &Cascade<'_>,
) -> bool {
  // `visibility: hidden` and `collapse` stay in the chunk and are not painted,
  // so they are not paint servers. A hidden span can still contain one.
  if span_visible(style)
    && is_server(&style.ink)
    && paints_characters(node, env)
  {
    return true;
  }
  for child in node.children() {
    if !kept_text_child(node, child) {
      continue;
    }
    let mut nested = style.clone();
    apply_element(&mut nested, child, env);
    if skips_layout_child(child, env) {
      continue;
    }
    if has_paint_server(child, &nested, env) {
      return true;
    }
  }
  false
}

fn paints_characters(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  if !text_parent_paints(node, env) {
    return false;
  }
  if node.tag_name().name() == "tref" && !tref_chars(node).is_empty() {
    return true;
  }
  node.children().any(|child| {
    child.is_text() && child.text().is_some_and(|text| !text.is_empty())
  })
}

fn is_server(ink: &Ink) -> bool {
  matches!(ink.fill, Paint::Server) || matches!(ink.stroke, Paint::Server)
}

// usvg keeps these characters in the chunk and does not draw them.
fn span_visible(style: &Resolved) -> bool {
  !style.visibility_hidden && !style.visibility_collapse
}

// An unresolved `textPath` is absent from the chunk. `visibility: hidden`
// still has descendants: a child can set `visibility: visible`.
fn skips_layout_child(
  child: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  child.tag_name().name() == "textPath" && !text_path_kept(child, env)
}

fn push_children(
  builder: &mut parley::TreeBuilder<'_, Ink>,
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &Cascade<'_>,
) {
  for child in node.children() {
    if child.is_text() {
      if text_parent_paints(node, env) && span_visible(style) {
        builder.push_text(child.text().unwrap_or(""));
      }
      continue;
    }
    if !kept_text_child(node, child) {
      continue;
    }
    let name = child.tag_name().name();
    let mut nested = style.clone();
    apply_element(&mut nested, child, env);
    if skips_layout_child(child, env) {
      continue;
    }
    if name == "tref" {
      if text_parent_paints(child, env) {
        let props = parley_properties(&nested, env.faces);
        builder.push_style_modification_span(props.iter());
        builder.push_text(&tref_chars(child));
        builder.pop_style_span();
      }
      continue;
    }
    let props = parley_properties(&nested, env.faces);
    builder.push_style_modification_span(props.iter());
    push_children(builder, child, &nested, env);
    builder.pop_style_span();
  }
}

fn anchor(
  node: usvg::roxmltree::Node<'_, '_>,
  style: &Resolved,
  env: &Cascade<'_>,
) -> (f32, f32) {
  // The nearest `x` and `y` on the way up from the first rendered character
  // place the box. `em` is that element's font size.
  let start = first_rendered(node, style, env).unwrap_or(node);
  let mut x = None;
  let mut y = None;
  let mut cursor = Some(start);
  while let Some(current) = cursor {
    let resolved = style_at(node, style, current, env);
    if x.is_none() {
      x = list_length(
        current,
        "x",
        resolved.font_size,
        env.rem,
        Some(env.viewport_w),
      );
    }
    if y.is_none() {
      y = list_length(
        current,
        "y",
        resolved.font_size,
        env.rem,
        Some(env.viewport_h),
      );
    }
    if current.id() == node.id() {
      break;
    }
    cursor = current.parent_element();
  }
  (x.unwrap_or(0.0), y.unwrap_or(0.0))
}

fn style_at(
  text: usvg::roxmltree::Node<'_, '_>,
  text_style: &Resolved,
  target: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> Resolved {
  if target.id() == text.id() {
    return text_style.clone();
  }
  let mut chain = vec![target];
  let mut cursor = target;
  while cursor.id() != text.id() {
    let Some(parent) = cursor.parent_element() else {
      break;
    };
    chain.push(parent);
    cursor = parent;
  }
  chain.reverse();
  let mut style = text_style.clone();
  for element in chain.into_iter().skip(1) {
    apply_element(&mut style, element, env);
  }
  style
}

fn first_rendered<'doc, 'input>(
  node: usvg::roxmltree::Node<'doc, 'input>,
  style: &Resolved,
  env: &Cascade<'_>,
) -> Option<usvg::roxmltree::Node<'doc, 'input>> {
  for child in node.children() {
    if child.is_text() {
      if text_parent_paints(node, env)
        && span_visible(style)
        && child
          .text()
          .is_some_and(|text| text.chars().any(|ch| !ch.is_whitespace()))
      {
        return child.parent_element();
      }
      continue;
    }
    if !kept_text_child(node, child) {
      continue;
    }
    let mut nested = style.clone();
    apply_element(&mut nested, child, env);
    if skips_layout_child(child, env) {
      continue;
    }
    if child.tag_name().name() == "tref" {
      if text_parent_paints(child, env)
        && tref_chars(child).chars().any(|ch| !ch.is_whitespace())
      {
        return Some(child);
      }
      continue;
    }
    if let Some(found) = first_rendered(child, &nested, env) {
      return Some(found);
    }
  }
  None
}

fn outline_layout(
  layout: &parley::Layout<Ink>,
  style: &Resolved,
  anchor_x: f32,
  anchor_y: f32,
  inline: f32,
) -> CssShape {
  let Some(first) = layout.first_baseline() else {
    return CssShape::default();
  };
  // `positioned_glyphs` already includes alignment. This is only the box.
  let origin_x = box_origin(style.anchor, style.direction, anchor_x, inline);
  let shift_y = anchor_y - first;
  let mut shape = CssShape::default();
  for line in layout.lines() {
    for item in line.items() {
      let parley::PositionedLayoutItem::GlyphRun(run) = item else {
        continue;
      };
      let ink = run.style().brush;
      let mut path = BezPath::new();
      let coords: Vec<NormalizedCoord> = run
        .run()
        .normalized_coords()
        .iter()
        .map(|coord| NormalizedCoord::from_bits(coord.to_bits()))
        .collect();
      let font = run.run().font();
      let Ok(face) = skrifa::FontRef::from_index(font.data.data(), font.index)
      else {
        continue;
      };
      let outlines = face.outline_glyphs();
      let size = run.run().font_size();
      for glyph in run.positioned_glyphs() {
        let Some(outline) = outlines.get(GlyphId::new(glyph.id)) else {
          continue;
        };
        let mut pen = Pen {
          path: &mut path,
          x: f64::from(origin_x + glyph.x),
          y: f64::from(shift_y + glyph.y),
        };
        let settings =
          DrawSettings::unhinted(Size::new(size), LocationRef::new(&coords));
        let _ = outline.draw(settings, &mut pen);
      }
      push_ink(&mut shape, path, &ink);
      paint_decorations(&mut shape, &run, origin_x, shift_y, &face, &coords);
    }
  }
  shape
}

fn box_origin(
  anchor: TextAnchor,
  direction: BaseDirection,
  x: f32,
  inline: f32,
) -> f32 {
  let rtl = direction == BaseDirection::Rtl;
  match anchor {
    TextAnchor::Middle => x - inline / 2.0,
    TextAnchor::End if !rtl => x - inline,
    TextAnchor::Start if rtl => x - inline,
    _ => x,
  }
}

fn push_ink(shape: &mut CssShape, path: BezPath, ink: &Ink) {
  if path.is_empty() {
    return;
  }
  let fill = match ink.fill {
    Paint::Solid(color) if color[3] > 0.0 => Some(color),
    _ => None,
  };
  let stroke = match ink.stroke {
    Paint::Solid(color) if color[3] > 0.0 && ink.stroke_width > 0.0 => {
      Some(CssStroke {
        color,
        width: ink.stroke_width,
        cap: ink.cap,
        join: ink.join,
        miter: ink.miter,
      })
    }
    _ => None,
  };
  if fill.is_none() && stroke.is_none() {
    return;
  }
  shape.paths.push(CssPath {
    path,
    fill,
    stroke,
    stroke_first: ink.stroke_first,
  });
}

fn paint_decorations(
  shape: &mut CssShape,
  run: &parley::GlyphRun<'_, Ink>,
  origin_x: f32,
  shift_y: f32,
  face: &skrifa::FontRef<'_>,
  coords: &[NormalizedCoord],
) {
  let ink = &run.style().brush;
  if !ink.underline && !ink.overline && !ink.strike {
    return;
  }
  let size = run.run().font_size();
  let metrics = skrifa::metrics::Metrics::new(
    face,
    Size::new(size),
    LocationRef::new(coords),
  );
  let thickness = metrics
    .underline
    .map(|line| line.thickness)
    .filter(|value| *value > 0.0)
    .unwrap_or(size / 18.0);
  let baseline = shift_y + run.baseline();
  let x0 = f64::from(origin_x + run.offset());
  let x1 = x0 + f64::from(run.advance());
  if x1 <= x0 {
    return;
  }
  let color = ink.deco;
  if color[3] <= 0.0 {
    return;
  }
  if ink.underline {
    let offset = metrics
      .underline
      .map(|line| line.offset)
      .unwrap_or(-thickness);
    push_rule(shape, x0, x1, baseline - offset, thickness, color);
  }
  if ink.strike {
    let offset = metrics
      .strikeout
      .map(|line| line.offset)
      .unwrap_or(metrics.ascent * 0.5);
    push_rule(shape, x0, x1, baseline - offset, thickness, color);
  }
  if ink.overline {
    push_rule(
      shape,
      x0,
      x1,
      baseline - metrics.ascent.abs(),
      thickness,
      color,
    );
  }
}

fn push_rule(
  shape: &mut CssShape,
  x0: f64,
  x1: f64,
  top: f32,
  thickness: f32,
  color: [f32; 4],
) {
  let y0 = f64::from(top);
  let y1 = y0 + f64::from(thickness.abs());
  let mut path = BezPath::new();
  path.move_to((x0, y0));
  path.line_to((x1, y0));
  path.line_to((x1, y1));
  path.line_to((x0, y1));
  path.close_path();
  shape.paths.push(CssPath {
    path,
    fill: Some(color),
    stroke: None,
    stroke_first: false,
  });
}

struct Pen<'a> {
  path: &'a mut BezPath,
  x: f64,
  y: f64,
}

impl OutlinePen for Pen<'_> {
  fn move_to(&mut self, x: f32, y: f32) {
    self
      .path
      .move_to((self.x + f64::from(x), self.y - f64::from(y)));
  }

  fn line_to(&mut self, x: f32, y: f32) {
    self
      .path
      .line_to((self.x + f64::from(x), self.y - f64::from(y)));
  }

  fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
    self.path.quad_to(
      (self.x + f64::from(cx), self.y - f64::from(cy)),
      (self.x + f64::from(x), self.y - f64::from(y)),
    );
  }

  fn curve_to(
    &mut self,
    c0x: f32,
    c0y: f32,
    c1x: f32,
    c1y: f32,
    x: f32,
    y: f32,
  ) {
    self.path.curve_to(
      (self.x + f64::from(c0x), self.y - f64::from(c0y)),
      (self.x + f64::from(c1x), self.y - f64::from(c1y)),
      (self.x + f64::from(x), self.y - f64::from(y)),
    );
  }

  fn close(&mut self) {
    self.path.close_path();
  }
}

fn register_face(fonts: &mut FontContext, family: &str, bytes: &[u8]) {
  if family.is_empty() || bytes.is_empty() {
    return;
  }
  let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes.to_vec());
  let info = FontInfoOverride {
    family_name: Some(family),
    ..FontInfoOverride::default()
  };
  fonts.collection.register_fonts(Blob::new(data), Some(info));
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Paint {
  None,
  Solid([f32; 4]),
  /// `currentColor`. Resolved from the `color` property when the ink is emitted.
  Current,
  Server,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum TextAnchor {
  #[default]
  Start,
  Middle,
  End,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum WhiteSpace {
  Normal,
  Nowrap,
  Pre,
  PreWrap,
  PreLine,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Ink {
  fill: Paint,
  stroke: Paint,
  stroke_width: f32,
  cap: u8,
  join: u8,
  miter: f32,
  stroke_first: bool,
  underline: bool,
  overline: bool,
  strike: bool,
  deco: [f32; 4],
  deco_custom: bool,
}

impl Default for Ink {
  fn default() -> Self {
    Self {
      fill: Paint::Solid([0.0, 0.0, 0.0, 1.0]),
      stroke: Paint::None,
      stroke_width: 1.0,
      cap: 0,
      join: 0,
      miter: 4.0,
      stroke_first: false,
      underline: false,
      overline: false,
      strike: false,
      deco: [0.0, 0.0, 0.0, 1.0],
      deco_custom: false,
    }
  }
}

#[derive(Clone)]
struct Resolved {
  family: String,
  font_size: f32,
  weight: f32,
  font_style: FontStyle,
  stretch: FontWidth,
  features: String,
  small_caps: bool,
  letter_spacing: f32,
  word_spacing: f32,
  line_height: LineHeight,
  direction: BaseDirection,
  white_space: Option<WhiteSpace>,
  xml_preserve: bool,
  align: Alignment,
  align_last: Option<Alignment>,
  anchor: TextAnchor,
  word_break: WordBreak,
  line_break: LineBreak,
  overflow_wrap: OverflowWrap,
  ink: Ink,
  color: [f32; 4],
  inline_size: Option<f32>,
  width: Option<f32>,
  height: Option<f32>,
  horizontal: bool,
  visibility_hidden: bool,
  visibility_collapse: bool,
  fill_opacity: f32,
  stroke_opacity: f32,
  marker_start: Option<String>,
  marker_mid: Option<String>,
  marker_end: Option<String>,
}

impl Resolved {
  fn initial() -> Self {
    Self {
      family: "sans-serif".to_string(),
      font_size: 16.0,
      weight: 400.0,
      font_style: FontStyle::Normal,
      stretch: FontWidth::NORMAL,
      features: String::new(),
      small_caps: false,
      letter_spacing: 0.0,
      word_spacing: 0.0,
      line_height: LineHeight::NORMAL,
      direction: BaseDirection::Ltr,
      white_space: None,
      xml_preserve: false,
      align: Alignment::Start,
      align_last: None,
      anchor: TextAnchor::Start,
      word_break: WordBreak::Normal,
      line_break: LineBreak::Normal,
      overflow_wrap: OverflowWrap::Normal,
      ink: Ink::default(),
      color: [0.0, 0.0, 0.0, 1.0],
      inline_size: None,
      width: None,
      height: None,
      horizontal: true,
      visibility_hidden: false,
      visibility_collapse: false,
      fill_opacity: 1.0,
      stroke_opacity: 1.0,
      marker_start: None,
      marker_mid: None,
      marker_end: None,
    }
  }
}

struct GenericNames {
  sans: Option<String>,
  serif: Option<String>,
  mono: Option<String>,
  cursive: Option<String>,
  fantasy: Option<String>,
}

fn bare_faces() -> &'static GenericNames {
  static FACES: GenericNames = GenericNames {
    sans: None,
    serif: None,
    mono: None,
    cursive: None,
    fantasy: None,
  };
  &FACES
}

fn generic_names(database: &usvg::fontdb::Database) -> GenericNames {
  GenericNames {
    sans: resolved_family(database, usvg::fontdb::Family::SansSerif),
    serif: resolved_family(database, usvg::fontdb::Family::Serif),
    mono: resolved_family(database, usvg::fontdb::Family::Monospace),
    cursive: resolved_family(database, usvg::fontdb::Family::Cursive),
    fantasy: resolved_family(database, usvg::fontdb::Family::Fantasy),
  }
}

fn resolved_family(
  database: &usvg::fontdb::Database,
  family: usvg::fontdb::Family<'_>,
) -> Option<String> {
  let id = database.query(&usvg::fontdb::Query {
    families: &[family],
    weight: usvg::fontdb::Weight::NORMAL,
    stretch: usvg::fontdb::Stretch::Normal,
    style: usvg::fontdb::Style::Normal,
  })?;
  database
    .face(id)?
    .families
    .first()
    .map(|(name, _)| name.clone())
}

fn concrete_family(
  faces: &GenericNames,
  generic: GenericFamily,
) -> Option<&str> {
  match generic {
    GenericFamily::SansSerif => faces.sans.as_deref(),
    GenericFamily::Serif => faces.serif.as_deref(),
    GenericFamily::Monospace => faces.mono.as_deref(),
    GenericFamily::Cursive => faces.cursive.as_deref(),
    GenericFamily::Fantasy => faces.fantasy.as_deref(),
    _ => None,
  }
}

// `FontFamily::Source("sans-serif")` is the generic, but a platform map can
// be empty on a later collection in the same process. The concrete face
// fontdb resolved, such as DejaVu Sans, is the next family in the list.
fn parley_family(value: &str, faces: &GenericNames) -> FontFamily<'static> {
  let mut names = Vec::new();
  for item in FontFamilyName::parse_css_list(value) {
    let Ok(name) = item else {
      break;
    };
    let concrete = match &name {
      FontFamilyName::Generic(generic) => {
        concrete_family(faces, *generic).map(str::to_string)
      }
      FontFamilyName::Named(_) => None,
    };
    names.push(name.into_owned());
    let Some(concrete) = concrete else {
      continue;
    };
    let already = names.iter().any(|item| {
      let FontFamilyName::Named(existing) = item else {
        return false;
      };
      existing.eq_ignore_ascii_case(&concrete)
    });
    if !already {
      names.push(FontFamilyName::Named(Cow::Owned(concrete)));
    }
  }
  if names.is_empty() {
    return GenericFamily::SansSerif.into();
  }
  if names.len() == 1 {
    return FontFamily::Single(names.remove(0));
  }
  FontFamily::List(Cow::Owned(names))
}

fn layout_fonts(database: &usvg::fontdb::Database) -> FontContext {
  static BASE: OnceLock<FontContext> = OnceLock::new();
  BASE
    .get_or_init(|| {
      let mut fonts = FontContext::new();
      // The first platform scan can succeed and a later `FontContext` still
      // report no generic families. Register the face fontdb already
      // resolved so wrapped text has outlines either way.
      seed_missing_generics(&mut fonts, database);
      fonts
    })
    .clone()
}

fn seed_missing_generics(
  fonts: &mut FontContext,
  database: &usvg::fontdb::Database,
) {
  for (generic, family) in [
    (GenericFamily::SansSerif, usvg::fontdb::Family::SansSerif),
    (GenericFamily::Serif, usvg::fontdb::Family::Serif),
    (GenericFamily::Monospace, usvg::fontdb::Family::Monospace),
    (GenericFamily::Cursive, usvg::fontdb::Family::Cursive),
    (GenericFamily::Fantasy, usvg::fontdb::Family::Fantasy),
  ] {
    if fonts.collection.generic_families(generic).next().is_some() {
      continue;
    }
    let Some(id) = database.query(&usvg::fontdb::Query {
      families: &[family],
      weight: usvg::fontdb::Weight::NORMAL,
      stretch: usvg::fontdb::Stretch::Normal,
      style: usvg::fontdb::Style::Normal,
    }) else {
      continue;
    };
    let Some(name) = database
      .face(id)
      .and_then(|face| face.families.first().map(|(name, _)| name.clone()))
    else {
      continue;
    };
    if fonts.collection.family_by_name(&name).is_none() {
      let Some(bytes) = database.with_face_data(id, |data, _| data.to_vec())
      else {
        continue;
      };
      register_face(fonts, &name, &bytes);
    }
    let Some(info) = fonts.collection.family_by_name(&name) else {
      continue;
    };
    let family_id = info.id();
    fonts
      .collection
      .append_generic_families(generic, std::iter::once(family_id));
  }
}

fn parley_style(
  style: &Resolved,
  faces: &GenericNames,
) -> TextStyle<'static, 'static, Ink> {
  let (collapse, wrap) = computed_white(style);
  TextStyle {
    font_family: parley_family(&style.family, faces),
    font_size: style.font_size,
    font_width: style.stretch,
    font_style: style.font_style,
    font_weight: FontWeight::new(style.weight),
    font_features: features_of(style),
    brush: emitted_ink(style),
    line_height: style.line_height,
    word_spacing: style.word_spacing,
    letter_spacing: style.letter_spacing,
    word_break: style.word_break,
    line_break: style.line_break,
    overflow_wrap: style.overflow_wrap,
    text_wrap_mode: wrap,
    white_space_collapse: collapse,
    ..TextStyle::default()
  }
}

fn parley_properties(
  style: &Resolved,
  faces: &GenericNames,
) -> Vec<StyleProperty<'static, Ink>> {
  let (collapse, wrap) = computed_white(style);
  vec![
    StyleProperty::FontFamily(parley_family(&style.family, faces)),
    StyleProperty::FontSize(style.font_size),
    StyleProperty::FontWidth(style.stretch),
    StyleProperty::FontStyle(style.font_style),
    StyleProperty::FontWeight(FontWeight::new(style.weight)),
    StyleProperty::FontFeatures(features_of(style)),
    StyleProperty::Brush(emitted_ink(style)),
    StyleProperty::LineHeight(style.line_height),
    StyleProperty::WordSpacing(style.word_spacing),
    StyleProperty::LetterSpacing(style.letter_spacing),
    StyleProperty::WordBreak(style.word_break),
    StyleProperty::LineBreak(style.line_break),
    StyleProperty::OverflowWrap(style.overflow_wrap),
    StyleProperty::TextWrapMode(wrap),
    StyleProperty::WhiteSpaceCollapse(collapse),
  ]
}

fn features_of(style: &Resolved) -> FontFeatures<'static> {
  let mut text = style.features.clone();
  if style.small_caps {
    if !text.is_empty() && !text.ends_with(',') {
      text.push_str(", ");
    }
    text.push_str("\"smcp\" 1");
  }
  if text.is_empty() {
    FontFeatures::empty()
  } else {
    FontFeatures::Source(Cow::Owned(text))
  }
}

fn computed_white(style: &Resolved) -> (WhiteSpaceCollapse, TextWrapMode) {
  let white = style.white_space.unwrap_or(if style.xml_preserve {
    WhiteSpace::Pre
  } else {
    WhiteSpace::Normal
  });
  match white {
    WhiteSpace::Normal => (WhiteSpaceCollapse::Collapse, TextWrapMode::Wrap),
    WhiteSpace::Nowrap => (WhiteSpaceCollapse::Collapse, TextWrapMode::NoWrap),
    WhiteSpace::Pre => (WhiteSpaceCollapse::Preserve, TextWrapMode::NoWrap),
    WhiteSpace::PreWrap => (WhiteSpaceCollapse::Preserve, TextWrapMode::Wrap),
    WhiteSpace::PreLine => {
      (WhiteSpaceCollapse::PreserveBreaks, TextWrapMode::Wrap)
    }
  }
}

struct Staged {
  important: bool,
  origin: u8,
  specificity: u32,
  order: u32,
  name: String,
  value: String,
}

struct Sticky {
  value: String,
  important: bool,
}

fn copied_namespace(namespace: Option<&str>) -> bool {
  matches!(
    namespace,
    None | Some(SVG_NS) | Some(XLINK_NS) | Some(XML_NS)
  )
}

// usvg sorts rules by ascending specificity and then keeps the first
// `!important` value. A less specific `!important` beats a later one, and
// it beats an `!important` declaration in the style attribute.
fn usvg_specified(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
  property: &str,
) -> Option<String> {
  let mut sticky = None;
  for attr in node.attributes() {
    if attr.name() == property && copied_namespace(attr.namespace()) {
      stick(&mut sticky, attr.value(), false);
    }
  }
  let ancestors = ancestors_of(node);
  let mut matched = Vec::new();
  let mut sequence = 0u32;
  for rule in env.sheet {
    for selector in &rule.selectors {
      if selector_matches(selector, node, &ancestors) {
        matched.push((specificity_of(selector), sequence, rule));
      }
      sequence += 1;
    }
  }
  matched.sort_by_key(|(specificity, sequence, _)| (*specificity, *sequence));
  for (_, _, rule) in matched {
    for decl in &rule.decls {
      consider_decl(&mut sticky, property, decl);
    }
  }
  if let Some(style) = node.attribute("style") {
    for decl in declarations(style) {
      consider_decl(&mut sticky, property, &decl);
    }
  }
  sticky.map(|item| item.value)
}

fn consider_decl(sticky: &mut Option<Sticky>, property: &str, decl: &Decl) {
  if decl.source == property {
    stick(sticky, &decl.value, decl.important);
  } else if property == "font-size" && decl.source == "font" {
    if let Ok(shorthand) = svgtypes::FontShorthand::from_str(&decl.value) {
      stick(sticky, shorthand.font_size, decl.important);
    }
  } else if matches!(property, "marker-start" | "marker-mid" | "marker-end")
    && decl.source == "marker"
  {
    stick(sticky, &decl.value, decl.important);
  }
}

fn stick(sticky: &mut Option<Sticky>, value: &str, important: bool) {
  if sticky.as_ref().is_some_and(|item| item.important) {
    return;
  }
  *sticky = Some(Sticky {
    value: value.to_string(),
    important,
  });
}

fn usvg_display_none(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  usvg_specified(node, env, "display").is_some_and(|value| value == "none")
}

fn assign_usvg_marker(
  slot: &mut Option<String>,
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
  property: &str,
) {
  let Some(value) = usvg_specified(node, env, property) else {
    return;
  };
  if value == "inherit" {
    return;
  }
  *slot = marker_reference(&value);
}

fn transform_hides(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  let Some(value) = usvg_specified(node, env, "transform") else {
    return false;
  };
  if value == "inherit" {
    return false;
  }
  let Ok(transform) = svgtypes::Transform::from_str(&value) else {
    return false;
  };
  let (a, b, c, d, e, f) = (
    transform.a as f32,
    transform.b as f32,
    transform.c as f32,
    transform.d as f32,
    transform.e as f32,
    transform.f as f32,
  );
  if !a.is_finite()
    || !b.is_finite()
    || !c.is_finite()
    || !d.is_finite()
    || !e.is_finite()
    || !f.is_finite()
  {
    return true;
  }
  let scale_x = (a * a + c * c).sqrt();
  let scale_y = (b * b + d * d).sqrt();
  scale_x <= f32::EPSILON || scale_y <= f32::EPSILON
}

// usvg's default font size is 12. `inherit` keeps that computed size: the
// sign matches usvg, which reapplies the specified length instead.
fn usvg_font_size(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> f32 {
  let mut chain = Vec::new();
  let mut cursor = Some(node);
  while let Some(current) = cursor {
    chain.push(current);
    cursor = current.parent_element();
  }
  chain.reverse();
  let mut size = 12.0;
  for element in chain {
    let Some(value) = usvg_specified(element, env, "font-size") else {
      continue;
    };
    if value == "inherit" {
      continue;
    }
    size = usvg_font_length(&value, size);
  }
  size
}

fn usvg_font_length(value: &str, parent: f32) -> f32 {
  if let Ok(length) = svgtypes::Length::from_str(value) {
    let number = length.number as f32;
    return match length.unit {
      svgtypes::LengthUnit::None | svgtypes::LengthUnit::Px => number,
      svgtypes::LengthUnit::Em => number * parent,
      svgtypes::LengthUnit::Ex => number * parent / 2.0,
      svgtypes::LengthUnit::In => number * 96.0,
      svgtypes::LengthUnit::Cm => number * 96.0 / 2.54,
      svgtypes::LengthUnit::Mm => number * 96.0 / 25.4,
      svgtypes::LengthUnit::Pt => number * 96.0 / 72.0,
      svgtypes::LengthUnit::Pc => number * 96.0 / 6.0,
      svgtypes::LengthUnit::Percent => number * parent * 0.01,
    };
  }
  let factor = match value {
    "xx-small" => -3,
    "x-small" => -2,
    "small" => -1,
    "medium" => 0,
    "large" => 1,
    "x-large" => 2,
    "xx-large" => 3,
    "smaller" => -1,
    "larger" => 1,
    _ => 0,
  };
  parent * 1.2f32.powi(factor)
}

fn apply_element(
  style: &mut Resolved,
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> bool {
  // Taken before the clear so `inline-size: inherit` sees the parent value.
  // `inline-size`, `width`, and `height` do not inherit on their own.
  let parent = style.clone();
  style.inline_size = None;
  style.width = None;
  style.height = None;
  if let Some(space) =
    node.attribute(("http://www.w3.org/XML/1998/namespace", "space"))
  {
    style.xml_preserve = space.eq_ignore_ascii_case("preserve");
  }
  let ordered = ordered_decls(node, env);
  apply_decls(style, &ordered, env, &parent);
  // Marker longhands follow usvg: the `marker` shorthand sets all three,
  // and the first `!important` value sticks.
  assign_usvg_marker(&mut style.marker_start, node, env, "marker-start");
  assign_usvg_marker(&mut style.marker_mid, node, env, "marker-mid");
  assign_usvg_marker(&mut style.marker_end, node, env, "marker-end");
  usvg_display_none(node, env)
}

fn ordered_decls(
  node: usvg::roxmltree::Node<'_, '_>,
  env: &Cascade<'_>,
) -> Vec<(String, String)> {
  let mut staged = Vec::new();
  let mut order = 0u32;
  for attribute in node.attributes() {
    if attribute.namespace().is_some()
      || attribute.name().eq_ignore_ascii_case("style")
    {
      continue;
    }
    let (value, important) = split_important(attribute.value());
    staged.push(Staged {
      important,
      origin: 0,
      specificity: 0,
      order,
      name: attribute.name().to_ascii_lowercase(),
      value: value.to_string(),
    });
    order += 1;
  }
  // Author cascade, lowest priority first: presentation attributes, then
  // stylesheet rules by specificity and source order, then the style
  // attribute. `!important` in any of those beats every normal declaration.
  let ancestors = ancestors_of(node);
  for (index, rule) in env.sheet.iter().enumerate() {
    let Some(rank) = matching_specificity(rule, node, &ancestors) else {
      continue;
    };
    for decl in &rule.decls {
      staged.push(Staged {
        important: decl.important,
        origin: 1,
        specificity: rank,
        order: index as u32,
        name: decl.name.clone(),
        value: decl.value.clone(),
      });
    }
  }
  if let Some(value) = node.attribute("style") {
    for (index, decl) in declarations(value).into_iter().enumerate() {
      staged.push(Staged {
        important: decl.important,
        origin: 2,
        specificity: 0,
        order: index as u32,
        name: decl.name,
        value: decl.value,
      });
    }
  }
  staged.sort_by_key(|item| {
    (item.important, item.origin, item.specificity, item.order)
  });
  staged
    .into_iter()
    .map(|item| (item.name, item.value))
    .collect()
}

fn apply_decls(
  style: &mut Resolved,
  decls: &[(String, String)],
  env: &Cascade<'_>,
  parent: &Resolved,
) {
  // `em` in `font-size` is the parent size. Every other length uses the
  // element's winning size, including a `letter-spacing` that came first.
  let parent_size = style.font_size;
  style.font_size = winning_font_size(decls, parent_size, env.rem);
  for (name, value) in decls {
    if name == "font-size" {
      continue;
    }
    let raw = strip_important(value);
    // `inherit` is the parent's computed value, so it undoes an earlier
    // declaration. `font-size` was already resolved above.
    if raw.eq_ignore_ascii_case("inherit") && name != "display" {
      inherit_property(style, parent, name);
      continue;
    }
    if name == "font" {
      apply_font_shorthand(style, raw, parent_size, env.rem);
      continue;
    }
    apply_decl(style, name, value, style.font_size, env);
  }
}

fn inherit_property(style: &mut Resolved, parent: &Resolved, name: &str) {
  match name {
    "font" => {
      style.family.clone_from(&parent.family);
      style.weight = parent.weight;
      style.font_style = parent.font_style;
      style.stretch = parent.stretch;
      style.small_caps = parent.small_caps;
      style.line_height = parent.line_height;
    }
    "font-family" => style.family.clone_from(&parent.family),
    "font-weight" => style.weight = parent.weight,
    "font-style" => style.font_style = parent.font_style,
    "font-stretch" | "font-width" => style.stretch = parent.stretch,
    "font-variant" | "font-variant-caps" => {
      style.small_caps = parent.small_caps;
    }
    "font-feature-settings" => style.features.clone_from(&parent.features),
    "letter-spacing" => style.letter_spacing = parent.letter_spacing,
    "word-spacing" => style.word_spacing = parent.word_spacing,
    "line-height" => style.line_height = parent.line_height,
    "direction" => style.direction = parent.direction,
    "white-space" => {
      // The computed value, so the child's `xml:space` does not apply again.
      style.white_space =
        Some(parent.white_space.unwrap_or(if parent.xml_preserve {
          WhiteSpace::Pre
        } else {
          WhiteSpace::Normal
        }));
    }
    "text-align" => style.align = parent.align,
    "text-align-last" => style.align_last = parent.align_last,
    "text-anchor" => style.anchor = parent.anchor,
    "word-break" => style.word_break = parent.word_break,
    "line-break" => style.line_break = parent.line_break,
    "overflow-wrap" | "word-wrap" => style.overflow_wrap = parent.overflow_wrap,
    "inline-size" => style.inline_size = parent.inline_size,
    "width" => style.width = parent.width,
    "height" => style.height = parent.height,
    "fill" => style.ink.fill = parent.ink.fill,
    "stroke" => style.ink.stroke = parent.ink.stroke,
    "fill-opacity" => style.fill_opacity = parent.fill_opacity,
    "stroke-opacity" => style.stroke_opacity = parent.stroke_opacity,
    "stroke-width" => style.ink.stroke_width = parent.ink.stroke_width,
    "stroke-linecap" => style.ink.cap = parent.ink.cap,
    "stroke-linejoin" => style.ink.join = parent.ink.join,
    "stroke-miterlimit" => style.ink.miter = parent.ink.miter,
    "paint-order" => style.ink.stroke_first = parent.ink.stroke_first,
    "text-decoration" | "text-decoration-line" => {
      style.ink.underline = parent.ink.underline;
      style.ink.overline = parent.ink.overline;
      style.ink.strike = parent.ink.strike;
      style.ink.deco = parent.ink.deco;
      style.ink.deco_custom = parent.ink.deco_custom;
    }
    "visibility" => {
      style.visibility_hidden = parent.visibility_hidden;
      style.visibility_collapse = parent.visibility_collapse;
    }
    "marker-start" => style.marker_start.clone_from(&parent.marker_start),
    "marker-mid" => style.marker_mid.clone_from(&parent.marker_mid),
    "marker-end" => style.marker_end.clone_from(&parent.marker_end),
    "color" => style.color = parent.color,
    "writing-mode" => style.horizontal = parent.horizontal,
    _ => {}
  }
}

fn winning_font_size(decls: &[(String, String)], parent: f32, rem: f32) -> f32 {
  let mut size = parent;
  for (name, value) in decls {
    let value = strip_important(value);
    if value.eq_ignore_ascii_case("inherit") {
      if name == "font-size" || name == "font" {
        size = parent;
      }
      continue;
    }
    let next = if name == "font-size" {
      font_size(value, parent, rem)
    } else if name == "font" {
      shorthand_size(value, parent, rem)
    } else {
      None
    };
    if let Some(next) = next {
      size = next;
    }
  }
  size
}

fn shorthand_size(value: &str, parent: f32, rem: f32) -> Option<f32> {
  let tokens = font_tokens(value);
  let token = tokens.iter().find(|token| {
    !token.starts_with('/') && font_size(token, parent, rem).is_some()
  })?;
  font_size(token, parent, rem)
}

fn apply_decl(
  style: &mut Resolved,
  name: &str,
  value: &str,
  em_for_font: f32,
  env: &Cascade<'_>,
) {
  let value = strip_important(value);
  if value.eq_ignore_ascii_case("inherit") && name != "display" {
    return;
  }
  match name {
    "font" => apply_font_shorthand(style, value, em_for_font, env.rem),
    "font-family" => {
      if !is_css_wide(value) {
        style.family = value.to_string();
      }
    }
    "font-size" => {
      if let Some(size) = font_size(value, em_for_font, env.rem) {
        style.font_size = size;
      }
    }
    "font-weight" => {
      if let Some(weight) = font_weight(value, style.weight) {
        style.weight = weight;
      }
    }
    "font-style" => {
      if let Some(parsed) = FontStyle::parse_css(&value.to_ascii_lowercase()) {
        style.font_style = parsed;
      }
    }
    "font-stretch" | "font-width" => {
      if let Some(parsed) = FontWidth::parse_css(&value.to_ascii_lowercase()) {
        style.stretch = parsed;
      }
    }
    "font-variant" | "font-variant-caps" => {
      style.small_caps = value
        .split_whitespace()
        .any(|token| token.eq_ignore_ascii_case("small-caps"));
    }
    "font-feature-settings" => {
      style.features = if value.eq_ignore_ascii_case("normal")
        || value.eq_ignore_ascii_case("none")
      {
        String::new()
      } else {
        value.to_string()
      };
    }
    "letter-spacing" => {
      if value.eq_ignore_ascii_case("normal") {
        style.letter_spacing = 0.0;
      } else if let Some(length) =
        css_length(value, style.font_size, env.rem, None)
      {
        style.letter_spacing = length;
      }
    }
    "word-spacing" => {
      if value.eq_ignore_ascii_case("normal") {
        style.word_spacing = 0.0;
      } else if let Some(length) =
        css_length(value, style.font_size, env.rem, None)
      {
        style.word_spacing = length;
      }
    }
    "line-height" => {
      if let Some(height) = line_height(value, style.font_size, env.rem) {
        style.line_height = height;
      }
    }
    "direction" => {
      if value.eq_ignore_ascii_case("rtl") {
        style.direction = BaseDirection::Rtl;
      } else if value.eq_ignore_ascii_case("ltr") {
        style.direction = BaseDirection::Ltr;
      }
    }
    "white-space" => {
      if let Some(white) = white_space(value) {
        style.white_space = Some(white);
      }
    }
    "text-align" => {
      if let Some(align) = alignment(value) {
        style.align = align;
      }
    }
    "text-align-last" => {
      style.align_last = if value.eq_ignore_ascii_case("auto") {
        None
      } else {
        alignment(value)
      };
    }
    "text-anchor" => {
      style.anchor = match value.trim() {
        text if text.eq_ignore_ascii_case("middle") => TextAnchor::Middle,
        text if text.eq_ignore_ascii_case("end") => TextAnchor::End,
        text if text.eq_ignore_ascii_case("start") => TextAnchor::Start,
        _ => style.anchor,
      };
    }
    "word-break" => {
      style.word_break = match value.trim() {
        text if text.eq_ignore_ascii_case("break-all") => WordBreak::BreakAll,
        text if text.eq_ignore_ascii_case("keep-all") => WordBreak::KeepAll,
        text if text.eq_ignore_ascii_case("normal") => WordBreak::Normal,
        _ => style.word_break,
      };
    }
    "line-break" => {
      style.line_break = match value.trim() {
        text if text.eq_ignore_ascii_case("loose") => LineBreak::Loose,
        text if text.eq_ignore_ascii_case("strict") => LineBreak::Strict,
        text if text.eq_ignore_ascii_case("anywhere") => LineBreak::Anywhere,
        text
          if text.eq_ignore_ascii_case("normal")
            || text.eq_ignore_ascii_case("auto") =>
        {
          LineBreak::Normal
        }
        _ => style.line_break,
      };
    }
    "overflow-wrap" | "word-wrap" => {
      style.overflow_wrap = match value.trim() {
        text if text.eq_ignore_ascii_case("anywhere") => OverflowWrap::Anywhere,
        text if text.eq_ignore_ascii_case("break-word") => {
          OverflowWrap::BreakWord
        }
        text if text.eq_ignore_ascii_case("normal") => OverflowWrap::Normal,
        _ => style.overflow_wrap,
      };
    }
    "inline-size" => {
      style.inline_size = if value.eq_ignore_ascii_case("auto") {
        None
      } else {
        css_length(value, style.font_size, env.rem, Some(env.viewport_w))
      };
    }
    "width" => {
      style.width =
        css_length(value, style.font_size, env.rem, Some(env.viewport_w));
    }
    "height" => {
      style.height =
        css_length(value, style.font_size, env.rem, Some(env.viewport_h));
    }
    "writing-mode" => {
      let text = value.trim();
      style.horizontal = !(text.eq_ignore_ascii_case("vertical-rl")
        || text.eq_ignore_ascii_case("vertical-lr")
        || text.eq_ignore_ascii_case("tb")
        || text.eq_ignore_ascii_case("tb-rl")
        || text.eq_ignore_ascii_case("sideways-rl")
        || text.eq_ignore_ascii_case("sideways-lr"));
    }
    "fill" => style.ink.fill = paint_value(value),
    "stroke" => style.ink.stroke = paint_value(value),
    "fill-opacity" => {
      if let Some(opacity) = opacity(value) {
        style.fill_opacity = opacity;
      }
    }
    "stroke-opacity" => {
      if let Some(opacity) = opacity(value) {
        style.stroke_opacity = opacity;
      }
    }
    "stroke-width" => {
      if let Some(width) = css_length(value, style.font_size, env.rem, None) {
        style.ink.stroke_width = width;
      }
    }
    "stroke-linecap" => style.ink.cap = line_cap(value),
    "stroke-linejoin" => style.ink.join = line_join(value),
    "stroke-miterlimit" => {
      if let Some(miter) = css_length(value, style.font_size, env.rem, None)
        && miter.is_finite()
      {
        style.ink.miter = miter;
      }
    }
    "paint-order" => {
      style.ink.stroke_first = value
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .find(|token| !token.is_empty())
        .is_some_and(|token| token.eq_ignore_ascii_case("stroke"));
    }
    "text-decoration" | "text-decoration-line" => {
      apply_decoration(style, value)
    }
    "visibility" => {
      if value.eq_ignore_ascii_case("hidden") {
        style.visibility_hidden = true;
        style.visibility_collapse = false;
      } else if value.eq_ignore_ascii_case("collapse") {
        style.visibility_hidden = false;
        style.visibility_collapse = true;
      } else if value.eq_ignore_ascii_case("visible") {
        style.visibility_hidden = false;
        style.visibility_collapse = false;
      }
    }
    "marker-start" => style.marker_start = marker_reference(value),
    "marker-mid" => style.marker_mid = marker_reference(value),
    "marker-end" => style.marker_end = marker_reference(value),
    "color" => {
      if let Paint::Solid(color) = paint_value(value) {
        style.color = color;
      }
    }
    _ => {}
  }
}

fn emitted_ink(style: &Resolved) -> Ink {
  // `currentColor` becomes this element's `color`. Opacity is applied once
  // here, so a cloned child does not multiply `fill-opacity` again.
  let mut ink = style.ink;
  ink.fill = concrete_paint(ink.fill, style.color);
  ink.stroke = concrete_paint(ink.stroke, style.color);
  ink.fill = scale_alpha(ink.fill, style.fill_opacity);
  ink.stroke = scale_alpha(ink.stroke, style.stroke_opacity);
  if !ink.deco_custom {
    ink.deco = match ink.fill {
      Paint::Solid(color) => color,
      _ => [0.0, 0.0, 0.0, 0.0],
    };
  }
  ink
}

fn concrete_paint(paint: Paint, color: [f32; 4]) -> Paint {
  match paint {
    Paint::Current => Paint::Solid(color),
    other => other,
  }
}

fn scale_alpha(paint: Paint, opacity: f32) -> Paint {
  match paint {
    Paint::Solid(mut color) => {
      color[3] *= opacity;
      Paint::Solid(color)
    }
    other => other,
  }
}

fn apply_decoration(style: &mut Resolved, value: &str) {
  if value.eq_ignore_ascii_case("none") {
    style.ink.underline = false;
    style.ink.overline = false;
    style.ink.strike = false;
    return;
  }
  style.ink.underline = false;
  style.ink.overline = false;
  style.ink.strike = false;
  for token in value.split_whitespace() {
    if token.eq_ignore_ascii_case("underline") {
      style.ink.underline = true;
    } else if token.eq_ignore_ascii_case("overline") {
      style.ink.overline = true;
    } else if token.eq_ignore_ascii_case("line-through") {
      style.ink.strike = true;
    } else if let Some(color) = crate::paint::color::parse_color(token) {
      style.ink.deco = [color.r, color.g, color.b, color.a];
      style.ink.deco_custom = true;
    }
  }
}

fn paint_value(value: &str) -> Paint {
  let text = value.trim();
  if text.eq_ignore_ascii_case("none") {
    return Paint::None;
  }
  if text.eq_ignore_ascii_case("currentcolor") {
    return Paint::Current;
  }
  if is_paint_server(text) {
    return Paint::Server;
  }
  crate::paint::color::parse_color(text)
    .map(|color| Paint::Solid([color.r, color.g, color.b, color.a]))
    .unwrap_or(Paint::Server)
}

fn is_paint_server(value: &str) -> bool {
  let lower = value.to_ascii_lowercase();
  lower.contains("url(")
    || lower.starts_with("context-fill")
    || lower.starts_with("context-stroke")
}

fn font_size(value: &str, parent: f32, rem: f32) -> Option<f32> {
  let text = value.trim();
  let keyword = match text.to_ascii_lowercase().as_str() {
    "xx-small" => Some(9.6),
    "x-small" => Some(12.0),
    "small" => Some(14.4),
    "medium" => Some(16.0),
    "large" => Some(19.2),
    "x-large" => Some(24.0),
    "xx-large" => Some(32.0),
    "xxx-large" => Some(48.0),
    "smaller" => Some(parent / 1.2),
    "larger" => Some(parent * 1.2),
    _ => None,
  };
  keyword.or_else(|| css_length(text, parent, rem, Some(parent)))
}

fn font_weight(value: &str, parent: f32) -> Option<f32> {
  let text = value.trim();
  if text.eq_ignore_ascii_case("bolder") {
    return Some(match parent {
      weight if weight < 350.0 => 400.0,
      weight if weight < 550.0 => 700.0,
      weight if weight < 750.0 => 900.0,
      _ => 900.0,
    });
  }
  if text.eq_ignore_ascii_case("lighter") {
    return Some(match parent {
      weight if weight < 550.0 => 100.0,
      weight if weight < 750.0 => 400.0,
      _ => 700.0,
    });
  }
  FontWeight::parse_css(&text.to_ascii_lowercase()).map(|weight| weight.value())
}

fn line_height(value: &str, em: f32, rem: f32) -> Option<LineHeight> {
  let text = value.trim();
  if text.eq_ignore_ascii_case("normal") {
    return Some(LineHeight::NORMAL);
  }
  if let Some(number) = text
    .parse::<f32>()
    .ok()
    .filter(|n| n.is_finite() && *n >= 0.0)
  {
    return Some(LineHeight::FontSizeRelative(number));
  }
  if text.ends_with('%')
    && let Some(length) = css_length(text, em, rem, Some(em))
  {
    return Some(LineHeight::FontSizeRelative(length / em));
  }
  css_length(text, em, rem, None).map(LineHeight::Absolute)
}

fn white_space(value: &str) -> Option<WhiteSpace> {
  Some(match value.trim() {
    text if text.eq_ignore_ascii_case("normal") => WhiteSpace::Normal,
    text if text.eq_ignore_ascii_case("nowrap") => WhiteSpace::Nowrap,
    text if text.eq_ignore_ascii_case("pre") => WhiteSpace::Pre,
    text if text.eq_ignore_ascii_case("pre-wrap") => WhiteSpace::PreWrap,
    text if text.eq_ignore_ascii_case("pre-line") => WhiteSpace::PreLine,
    _ => return None,
  })
}

fn alignment(value: &str) -> Option<Alignment> {
  Some(match value.trim() {
    text if text.eq_ignore_ascii_case("start") => Alignment::Start,
    text if text.eq_ignore_ascii_case("end") => Alignment::End,
    text if text.eq_ignore_ascii_case("left") => Alignment::Left,
    text if text.eq_ignore_ascii_case("right") => Alignment::Right,
    text if text.eq_ignore_ascii_case("center") => Alignment::Center,
    text if text.eq_ignore_ascii_case("justify") => Alignment::Justify,
    _ => return None,
  })
}

fn apply_font_shorthand(
  style: &mut Resolved,
  value: &str,
  parent: f32,
  rem: f32,
) {
  let tokens = font_tokens(value);
  let Some(size_at) = tokens.iter().position(|token| {
    font_size(token, parent, rem).is_some() && !token.starts_with('/')
  }) else {
    return;
  };
  style.font_style = FontStyle::Normal;
  style.weight = 400.0;
  style.stretch = FontWidth::NORMAL;
  style.small_caps = false;
  style.line_height = LineHeight::NORMAL;
  // The winning `font-size` is already on `style`. `2em` in the shorthand
  // uses that size, not the size token, when a later `font-size` wins.
  let mut family_at = size_at + 1;
  if tokens
    .get(family_at)
    .is_some_and(|token| token.starts_with('/'))
  {
    let line = tokens[family_at].trim_start_matches('/');
    if let Some(height) = line_height(line, style.font_size, rem) {
      style.line_height = height;
    }
    family_at += 1;
  }
  for token in &tokens[..size_at] {
    let lower = token.to_ascii_lowercase();
    if let Some(parsed) = FontStyle::parse_css(&lower) {
      style.font_style = parsed;
    } else if lower == "small-caps" {
      style.small_caps = true;
    } else if let Some(parsed) = FontWidth::parse_css(&lower) {
      style.stretch = parsed;
    } else if let Some(weight) = font_weight(&lower, style.weight) {
      style.weight = weight;
    }
  }
  if family_at < tokens.len() {
    style.family = tokens[family_at..].join(" ");
  }
}

fn font_tokens(value: &str) -> Vec<String> {
  let mut tokens = Vec::new();
  let mut current = String::new();
  let mut quote = None;
  for ch in value.chars() {
    if let Some(mark) = quote {
      current.push(ch);
      if ch == mark {
        quote = None;
      }
      continue;
    }
    if ch == '"' || ch == '\'' {
      quote = Some(ch);
      current.push(ch);
      continue;
    }
    if ch.is_whitespace() {
      if !current.is_empty() {
        tokens.push(std::mem::take(&mut current));
      }
      continue;
    }
    current.push(ch);
  }
  if !current.is_empty() {
    tokens.push(current);
  }
  tokens
}

fn element_viewport(
  node: usvg::roxmltree::Node<'_, '_>,
  parent_w: f32,
  parent_h: f32,
  specified: Option<(Option<f32>, Option<f32>)>,
) -> (f32, f32) {
  if let Some(size) = view_box_size(node) {
    return size;
  }
  let Some((width, height)) = specified else {
    return (parent_w, parent_h);
  };
  // A missing or non-positive length is 100% of the parent viewport.
  let edge = |value: Option<f32>, parent: f32| {
    value
      .filter(|edge| edge.is_finite() && *edge > 0.0)
      .unwrap_or(parent)
  };
  (edge(width, parent_w), edge(height, parent_h))
}

fn view_box_size(node: usvg::roxmltree::Node<'_, '_>) -> Option<(f32, f32)> {
  let value = node.attribute("viewBox")?;
  let mut nums = [0.0f32; 4];
  let mut count = 0;
  for token in value.split(|ch: char| ch.is_whitespace() || ch == ',') {
    if token.is_empty() {
      continue;
    }
    if count == 4 {
      return None;
    }
    nums[count] = token.parse().ok()?;
    count += 1;
  }
  if count != 4 {
    return None;
  }
  (nums[2].is_finite() && nums[3].is_finite() && nums[2] > 0.0 && nums[3] > 0.0)
    .then_some((nums[2], nums[3]))
}

fn css_length(
  value: &str,
  em: f32,
  rem: f32,
  percent_of: Option<f32>,
) -> Option<f32> {
  let value = value.trim();
  if value.is_empty() || has_box_unit(value) {
    return None;
  }
  // A unitless number is a length here, including on text properties. A math
  // function that resolves to a bare number, such as `calc(1.2)`, is not.
  let resolution = crate::css::numeric::LengthResolution {
    font: crate::css::numeric::FontMetrics::fallback(f64::from(em)),
    root: crate::css::numeric::FontMetrics::fallback(f64::from(rem)),
    percentage_basis: percent_of.map(f64::from),
    viewport: crate::css::numeric::BoxSize::default(),
  };
  let px =
    crate::css::numeric::resolve_px(value, &resolution, !value.contains('('))?;
  let px = px as f32;
  px.is_finite().then_some(px)
}

/// Viewport and container units. This helper has no box, so `10vw` must stay
/// unresolved instead of becoming 0.
fn has_box_unit(value: &str) -> bool {
  const UNITS: &[&str] = &[
    "svmin", "svmax", "lvmin", "lvmax", "dvmin", "dvmax", "cqmin", "cqmax",
    "vmin", "vmax", "svw", "svh", "svi", "svb", "lvw", "lvh", "lvi", "lvb",
    "dvw", "dvh", "dvi", "dvb", "cqw", "cqh", "cqi", "cqb", "vw", "vh", "vi",
    "vb",
  ];
  let lower = value.to_ascii_lowercase();
  let bytes = lower.as_bytes();
  let mut index = 0;
  while index < bytes.len() {
    let start = index;
    if bytes[index] == b'+' || bytes[index] == b'-' {
      index += 1;
    }
    let digits = index;
    while index < bytes.len()
      && (bytes[index].is_ascii_digit() || bytes[index] == b'.')
    {
      index += 1;
    }
    if index == digits {
      index = start + 1;
      continue;
    }
    let rest = &lower[index..];
    if UNITS.iter().any(|unit| {
      let Some(tail) = rest.strip_prefix(unit) else {
        return false;
      };
      !tail
        .bytes()
        .next()
        .is_some_and(|next| next.is_ascii_alphanumeric())
    }) {
      return true;
    }
  }
  false
}

fn list_length(
  node: usvg::roxmltree::Node<'_, '_>,
  name: &str,
  em: f32,
  rem: f32,
  percent_of: Option<f32>,
) -> Option<f32> {
  let value = node.attribute(name)?;
  let first = value
    .split(|ch: char| ch.is_whitespace() || ch == ',')
    .find(|token| !token.is_empty())?;
  css_length(first, em, rem, percent_of)
}

fn opacity(value: &str) -> Option<f32> {
  let number = if let Some(percent) = value.trim().strip_suffix('%') {
    percent.trim().parse::<f32>().ok()? / 100.0
  } else {
    value.trim().parse::<f32>().ok()?
  };
  number.is_finite().then_some(number.clamp(0.0, 1.0))
}

fn line_cap(value: &str) -> u8 {
  if value.eq_ignore_ascii_case("round") {
    1
  } else if value.eq_ignore_ascii_case("square") {
    2
  } else {
    0
  }
}

fn line_join(value: &str) -> u8 {
  if value.eq_ignore_ascii_case("round") {
    1
  } else if value.eq_ignore_ascii_case("bevel") {
    2
  } else {
    0
  }
}

fn is_css_wide(value: &str) -> bool {
  matches!(
    value.trim().to_ascii_lowercase().as_str(),
    "initial" | "unset" | "revert" | "revert-layer"
  )
}

fn split_important(value: &str) -> (&str, bool) {
  let trimmed = value.trim();
  let Some(bang) = trimmed.rfind('!') else {
    return (trimmed, false);
  };
  if trimmed[bang + 1..].trim().eq_ignore_ascii_case("important") {
    (trimmed[..bang].trim(), true)
  } else {
    (trimmed, false)
  }
}

fn strip_important(value: &str) -> &str {
  split_important(value).0
}

fn ancestors_of<'doc, 'input>(
  node: usvg::roxmltree::Node<'doc, 'input>,
) -> Vec<usvg::roxmltree::Node<'doc, 'input>> {
  let mut ancestors = Vec::new();
  let mut cursor = node.parent_element();
  while let Some(parent) = cursor {
    ancestors.push(parent);
    cursor = parent.parent_element();
  }
  ancestors
}

struct Decl {
  name: String,
  // The property name as written. usvg matches it case-sensitively.
  source: String,
  value: String,
  important: bool,
}

struct Rule {
  selectors: Vec<Selector>,
  decls: Vec<Decl>,
}

struct Selector {
  compounds: Vec<Compound>,
}

// usvg matches `:first-child` and `[attr]`. Any other pseudo-class fails the
// selector, so a `display: none` rule stays on the same elements.
#[derive(Clone)]
struct Compound {
  combinator: Combinator,
  element: Option<String>,
  classes: Vec<String>,
  id: Option<String>,
  first_child: bool,
  attrs: Vec<AttrSel>,
}

#[derive(Clone)]
struct AttrSel {
  name: String,
  op: AttrOp,
}

#[derive(Clone)]
enum AttrOp {
  Exists,
  Eq(String),
  Tilde(String),
  Bar(String),
}

// `+` matches the previous element sibling. `~` is not a simplecss combinator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Combinator {
  Descendant,
  Child,
  Adjacent,
}

fn stylesheets(document: &usvg::roxmltree::Document<'_>) -> Vec<Rule> {
  let mut rules = Vec::new();
  for node in document.descendants() {
    if node.is_element() && node.tag_name().name() == "style" {
      let mut css = String::new();
      for child in node.children() {
        if let Some(text) = child.text() {
          css.push_str(text);
        }
      }
      parse_stylesheet(&css, &mut rules);
    }
  }
  rules
}

fn parse_stylesheet(css: &str, rules: &mut Vec<Rule>) {
  let mut input = Parser::new(css);
  let mut sheet = Sheet;
  for rule in StyleSheetParser::new(&mut input, &mut sheet).flatten() {
    if !rule.selectors.is_empty() {
      rules.push(rule);
    }
  }
}

// A rejected at-rule still has to return `Ok` from the prelude, so cssparser
// consumes the following block. `@media` and `@font-face` are not applied.
struct Sheet;

impl<'i> QualifiedRuleParser<'i> for Sheet {
  type Prelude = Vec<Selector>;
  type QualifiedRule = Rule;
  type Error = ();

  fn parse_prelude(
    &mut self,
    input: &mut Parser<'i>,
  ) -> Result<Self::Prelude, ParseError<()>> {
    let selectors = input.parse_comma_separated_ignoring_errors(parse_selector);
    while consume_token(input) {}
    Ok(selectors)
  }

  fn parse_block(
    &mut self,
    selectors: Self::Prelude,
    _start: &ParserState,
    input: &mut Parser<'i>,
  ) -> Result<Self::QualifiedRule, ParseError<()>> {
    Ok(Rule {
      selectors,
      decls: declarations_in(input),
    })
  }
}

impl<'i> AtRuleParser<'i> for Sheet {
  type Prelude = ();
  type AtRule = Rule;
  type Error = ();

  fn parse_prelude(
    &mut self,
    _name: CowRcStr<'i>,
    input: &mut Parser<'i>,
  ) -> Result<(), ParseError<()>> {
    while consume_token(input) {}
    Ok(())
  }

  fn rule_without_block(
    &mut self,
    _prelude: (),
    _start: &ParserState,
  ) -> Result<Rule, ()> {
    Err(())
  }

  fn parse_block(
    &mut self,
    _prelude: (),
    _start: &ParserState,
    _input: &mut Parser<'i>,
  ) -> Result<Rule, ParseError<()>> {
    Err(ParseError::from_basic_kind(
      BasicParseErrorKind::AtRuleBodyInvalid,
    ))
  }
}

struct DeclList;

impl<'i> DeclarationParser<'i> for DeclList {
  type Declaration = Decl;
  type Error = ();

  fn parse_value(
    &mut self,
    name: CowRcStr<'i>,
    input: &mut Parser<'i>,
    _declaration_start: &ParserState,
  ) -> Result<Self::Declaration, ParseError<()>> {
    let (value, important) = declaration_value(input);
    Ok(Decl {
      name: name.to_ascii_lowercase(),
      source: name.to_string(),
      value,
      important,
    })
  }
}

impl<'i> AtRuleParser<'i> for DeclList {
  type Prelude = ();
  type AtRule = Decl;
  type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for DeclList {
  type Prelude = ();
  type QualifiedRule = Decl;
  type Error = ();
}

impl<'i> RuleBodyItemParser<'i, Decl, ()> for DeclList {
  fn parse_declarations(&self) -> bool {
    true
  }

  fn parse_qualified(&self) -> bool {
    false
  }
}

fn declarations(css: &str) -> Vec<Decl> {
  let mut input = Parser::new(css);
  declarations_in(&mut input)
}

fn declarations_in(input: &mut Parser<'_>) -> Vec<Decl> {
  let mut parser = DeclList;
  RuleBodyParser::new(input, &mut parser)
    .filter_map(Result::ok)
    .collect()
}

fn declaration_value(input: &mut Parser<'_>) -> (String, bool) {
  let start = input.position();
  let mut end = start;
  loop {
    if input.is_exhausted() {
      break;
    }
    let state = input.state();
    if input.try_parse(parse_important).is_ok() && input.is_exhausted() {
      return (declared_text(input, start, end), true);
    }
    input.reset(&state);
    if !consume_token(input) {
      break;
    }
    end = input.position();
  }
  (declared_text(input, start, end), false)
}

fn declared_text(
  input: &Parser<'_>,
  start: cssparser::SourcePosition,
  end: cssparser::SourcePosition,
) -> String {
  without_comments(input.slice(start..end)).trim().to_string()
}

fn without_comments(value: &str) -> String {
  let mut out = String::with_capacity(value.len());
  let mut rest = value;
  let mut quote = None;
  while let Some(ch) = rest.chars().next() {
    if let Some(mark) = quote {
      if ch == '\\' {
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
        if let Some(escaped) = rest.chars().next() {
          out.push(escaped);
          rest = &rest[escaped.len_utf8()..];
        }
        continue;
      }
      out.push(ch);
      rest = &rest[ch.len_utf8()..];
      if ch == mark {
        quote = None;
      }
      continue;
    }
    if rest.starts_with("/*") {
      if let Some(end) = rest.find("*/") {
        rest = &rest[end + 2..];
      } else {
        break;
      }
      continue;
    }
    if ch == '"' || ch == '\'' {
      quote = Some(ch);
    }
    out.push(ch);
    rest = &rest[ch.len_utf8()..];
  }
  out
}

fn consume_token(input: &mut Parser<'_>) -> bool {
  let opens = match input.next() {
    Ok(token) => opens_block(token),
    Err(_) => return false,
  };
  if opens {
    let _ = input.parse_nested_block::<_, (), ()>(|inner| {
      while consume_token(inner) {}
      Ok(())
    });
  }
  true
}

fn opens_block(token: &Token<'_>) -> bool {
  matches!(
    token,
    Token::Function(_)
      | Token::ParenthesisBlock
      | Token::SquareBracketBlock
      | Token::CurlyBracketBlock
  )
}

fn parse_selector(input: &mut Parser<'_>) -> Result<Selector, ParseError<()>> {
  let mut compounds = Vec::new();
  loop {
    let mut compound = parse_compound(input)?;
    if input.is_exhausted() {
      compounds.push(compound);
      return Ok(Selector { compounds });
    }
    match next_combinator(input)? {
      Some(kind) => {
        compound.combinator = kind;
        compounds.push(compound);
        if input.is_exhausted() {
          return Err(invalid());
        }
      }
      None => return Err(invalid()),
    }
  }
}

fn parse_compound(input: &mut Parser<'_>) -> Result<Compound, ParseError<()>> {
  let mut element = None;
  let mut classes = Vec::new();
  let mut id = None;
  let mut universal = false;
  let mut first_child = false;
  let mut attrs = Vec::new();
  loop {
    let state = input.state();
    match next_simple(input)? {
      None => break,
      Some(Simple::Element(name))
        if element_slot_open(
          &element,
          universal,
          &classes,
          &id,
          first_child,
          &attrs,
        ) =>
      {
        element = Some(name);
      }
      Some(Simple::Universal)
        if element_slot_open(
          &element,
          universal,
          &classes,
          &id,
          first_child,
          &attrs,
        ) =>
      {
        universal = true;
      }
      Some(Simple::Class(name)) => classes.push(name),
      Some(Simple::Id(name)) => id = Some(name),
      Some(Simple::FirstChild) => first_child = true,
      Some(Simple::Attr(attr)) => attrs.push(attr),
      Some(_) => {
        input.reset(&state);
        break;
      }
    }
  }
  if element.is_none()
    && classes.is_empty()
    && id.is_none()
    && !universal
    && !first_child
    && attrs.is_empty()
  {
    return Err(invalid());
  }
  Ok(Compound {
    combinator: Combinator::Descendant,
    element,
    classes,
    id,
    first_child,
    attrs,
  })
}

fn element_slot_open(
  element: &Option<String>,
  universal: bool,
  classes: &[String],
  id: &Option<String>,
  first_child: bool,
  attrs: &[AttrSel],
) -> bool {
  element.is_none()
    && !universal
    && classes.is_empty()
    && id.is_none()
    && !first_child
    && attrs.is_empty()
}

enum Simple {
  Element(String),
  Universal,
  Class(String),
  Id(String),
  FirstChild,
  Attr(AttrSel),
}

fn next_simple(
  input: &mut Parser<'_>,
) -> Result<Option<Simple>, ParseError<()>> {
  let state = input.state();
  let token = match input.next() {
    Ok(token) => token.clone(),
    Err(_) => return Ok(None),
  };
  match token {
    Token::Ident(name) => Ok(Some(Simple::Element(name.to_string()))),
    Token::Delim('*') => Ok(Some(Simple::Universal)),
    Token::Delim('.') => {
      let name = input.expect_ident_cloned()?;
      Ok(Some(Simple::Class(name.to_string())))
    }
    Token::IDHash(name) | Token::Hash(name) => {
      Ok(Some(Simple::Id(name.to_string())))
    }
    Token::Colon => {
      let name = input.expect_ident_cloned()?;
      if name == "first-child" {
        Ok(Some(Simple::FirstChild))
      } else {
        Err(invalid())
      }
    }
    Token::SquareBracketBlock => {
      let attr = input.parse_nested_block(parse_attribute)?;
      Ok(Some(Simple::Attr(attr)))
    }
    _ => {
      input.reset(&state);
      Ok(None)
    }
  }
}

fn parse_attribute(input: &mut Parser<'_>) -> Result<AttrSel, ParseError<()>> {
  let name = input.expect_ident_cloned()?.to_string();
  if input.is_exhausted() {
    return Ok(AttrSel {
      name,
      op: AttrOp::Exists,
    });
  }
  let op = match input.next()?.clone() {
    Token::Delim('=') => AttrOp::Eq(attribute_value(input)?),
    Token::IncludeMatch => AttrOp::Tilde(attribute_value(input)?),
    Token::DashMatch => AttrOp::Bar(attribute_value(input)?),
    _ => return Err(invalid()),
  };
  input.expect_exhausted()?;
  Ok(AttrSel { name, op })
}

fn attribute_value(input: &mut Parser<'_>) -> Result<String, ParseError<()>> {
  Ok(match input.next()?.clone() {
    Token::Ident(value)
    | Token::QuotedString(value)
    | Token::IDHash(value)
    | Token::Hash(value) => value.to_string(),
    _ => return Err(invalid()),
  })
}

fn next_combinator(
  input: &mut Parser<'_>,
) -> Result<Option<Combinator>, ParseError<()>> {
  let start = input.state();
  let mut saw_ws = false;
  loop {
    let before = input.state();
    match input.next_including_whitespace() {
      Ok(Token::WhiteSpace(_)) => saw_ws = true,
      Ok(Token::Delim('>')) => return Ok(Some(Combinator::Child)),
      Ok(Token::Delim('+')) => return Ok(Some(Combinator::Adjacent)),
      Ok(Token::Delim('~' | '|')) => return Err(invalid()),
      Ok(_) if saw_ws => {
        input.reset(&before);
        return Ok(Some(Combinator::Descendant));
      }
      _ => {
        input.reset(&start);
        return Ok(None);
      }
    }
  }
}

fn invalid<T>() -> ParseError<T> {
  ParseError::from_basic_kind(BasicParseErrorKind::QualifiedRuleInvalid)
}

fn selector_matches(
  selector: &Selector,
  element: usvg::roxmltree::Node<'_, '_>,
  ancestors: &[usvg::roxmltree::Node<'_, '_>],
) -> bool {
  let Some(subject) = selector.compounds.last() else {
    return false;
  };
  if !compound_matches(subject, element) {
    return false;
  }
  let mut current = element;
  let mut rest = ancestors;
  for compound in selector.compounds.iter().rev().skip(1) {
    match compound.combinator {
      Combinator::Child => {
        let Some((parent, tail)) = rest.split_first() else {
          return false;
        };
        if !compound_matches(compound, *parent) {
          return false;
        }
        current = *parent;
        rest = tail;
      }
      Combinator::Descendant => {
        let Some(index) = rest
          .iter()
          .position(|ancestor| compound_matches(compound, *ancestor))
        else {
          return false;
        };
        current = rest[index];
        rest = &rest[index + 1..];
      }
      Combinator::Adjacent => {
        let Some(sibling) = current.prev_sibling_element() else {
          return false;
        };
        if !compound_matches(compound, sibling) {
          return false;
        }
        current = sibling;
      }
    }
  }
  true
}

fn compound_matches(
  compound: &Compound,
  element: usvg::roxmltree::Node<'_, '_>,
) -> bool {
  if compound
    .element
    .as_deref()
    .is_some_and(|name| name != element.tag_name().name())
  {
    return false;
  }
  if compound
    .id
    .as_deref()
    .is_some_and(|id| element.attribute("id") != Some(id))
  {
    return false;
  }
  if compound.first_child && element.prev_sibling_element().is_some() {
    return false;
  }
  if !compound
    .attrs
    .iter()
    .all(|attr| attribute_matches(element, attr))
  {
    return false;
  }
  if compound.classes.is_empty() {
    return true;
  }
  let Some(class) = element.attribute("class") else {
    return false;
  };
  compound
    .classes
    .iter()
    .all(|name| class.split_whitespace().any(|token| token == name))
}

fn attribute_matches(
  element: usvg::roxmltree::Node<'_, '_>,
  attr: &AttrSel,
) -> bool {
  let Some(value) = element.attribute(attr.name.as_str()) else {
    return false;
  };
  match &attr.op {
    AttrOp::Exists => true,
    AttrOp::Eq(expected) => value == expected,
    AttrOp::Tilde(expected) => value.split(' ').any(|part| part == expected),
    AttrOp::Bar(expected) => {
      value == expected
        || (value.starts_with(expected.as_str())
          && value.get(expected.len()..expected.len() + 1) == Some("-"))
    }
  }
}

fn matching_specificity(
  rule: &Rule,
  element: usvg::roxmltree::Node<'_, '_>,
  ancestors: &[usvg::roxmltree::Node<'_, '_>],
) -> Option<u32> {
  rule
    .selectors
    .iter()
    .filter(|selector| selector_matches(selector, element, ancestors))
    .map(specificity_of)
    .max()
}

fn specificity_of(selector: &Selector) -> u32 {
  selector
    .compounds
    .iter()
    .map(|compound| {
      let class_like = compound.classes.len() as u32
        + compound.attrs.len() as u32
        + u32::from(compound.first_child);
      u32::from(compound.id.is_some()) * 100
        + class_like * 10
        + u32::from(compound.element.is_some())
    })
    .sum()
}

/// Rewrites geometry lengths usvg cannot parse into user-unit pixel lengths.
///
/// A presentation attribute is the CSS value at author origin and specificity
/// 0. `!important` in that attribute invalidates it. `width` and `height` on a
/// nested `svg`, `use`, or `symbol` are attributes, not CSS properties.
/// https://www.w3.org/TR/SVG2/geometry.html
/// https://www.w3.org/TR/SVG2/styling.html#PresentationAttributes
/// https://www.w3.org/TR/SVG2/types.html#presentation-attribute-css-value
pub(super) fn substitute_geometry(text: &str) -> String {
  if !mentions_math(text) {
    return text.to_string();
  }
  let options = usvg::roxmltree::ParsingOptions {
    allow_dtd: true,
    ..Default::default()
  };
  let Ok(document) =
    usvg::roxmltree::Document::parse_with_options(text, options)
  else {
    return text.to_string();
  };
  let sheet = stylesheets(&document);
  let mut edits = Vec::new();
  let root = document.root_element();
  let root_viewport = view_box_size(root)
    .map(|(width, height)| (f64::from(width), f64::from(height)));
  let pass = GeoPass {
    sheet: &sheet,
    parent_em: 16.0,
    rem: 16.0,
    viewport: root_viewport,
    len: text.len(),
  };
  walk_geometry(root, &pass, true, &mut edits);
  if edits.is_empty() {
    return text.to_string();
  }
  apply_edits(text, edits)
}

fn mentions_math(text: &str) -> bool {
  const FNS: &[&str] = &[
    "calc(", "min(", "max(", "clamp(", "round(", "mod(", "rem(", "sin(",
    "cos(", "tan(", "asin(", "acos(", "atan2(", "atan(", "pow(", "sqrt(",
    "hypot(", "log(", "exp(", "abs(", "sign(",
  ];
  let lower = text.to_ascii_lowercase();
  FNS.iter().any(|name| lower.contains(name))
}

#[derive(Clone, Copy)]
enum Axis {
  Width,
  Height,
  Diagonal,
}

#[derive(Clone, Copy)]
enum Negative {
  Keep,
  Zero,
  /// A negative radius is `auto`: drop the attribute so the other radius applies.
  Auto,
}

struct GeomProp {
  name: &'static str,
  axis: Axis,
  /// Stylesheets and the style attribute apply. The attribute always does.
  css: bool,
  negative: Negative,
}

fn geometry_props(tag: &str, outermost: bool) -> &'static [GeomProp] {
  const RECT: &[GeomProp] = &[
    GeomProp {
      name: "x",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "width",
      axis: Axis::Width,
      css: true,
      negative: Negative::Zero,
    },
    GeomProp {
      name: "height",
      axis: Axis::Height,
      css: true,
      negative: Negative::Zero,
    },
    GeomProp {
      name: "rx",
      axis: Axis::Width,
      css: true,
      negative: Negative::Auto,
    },
    GeomProp {
      name: "ry",
      axis: Axis::Height,
      css: true,
      negative: Negative::Auto,
    },
  ];
  const CIRCLE: &[GeomProp] = &[
    GeomProp {
      name: "cx",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "cy",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "r",
      axis: Axis::Diagonal,
      css: true,
      negative: Negative::Zero,
    },
  ];
  const ELLIPSE: &[GeomProp] = &[
    GeomProp {
      name: "cx",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "cy",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "rx",
      axis: Axis::Width,
      css: true,
      negative: Negative::Auto,
    },
    GeomProp {
      name: "ry",
      axis: Axis::Height,
      css: true,
      negative: Negative::Auto,
    },
  ];
  const BOX: &[GeomProp] = &[
    GeomProp {
      name: "x",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "width",
      axis: Axis::Width,
      css: true,
      negative: Negative::Zero,
    },
    GeomProp {
      name: "height",
      axis: Axis::Height,
      css: true,
      negative: Negative::Zero,
    },
  ];
  const SVG_OUTER: &[GeomProp] = &[
    GeomProp {
      name: "x",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "width",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "height",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
  ];
  const SVG_INNER: &[GeomProp] = &[
    GeomProp {
      name: "x",
      axis: Axis::Width,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y",
      axis: Axis::Height,
      css: true,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "width",
      axis: Axis::Width,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "height",
      axis: Axis::Height,
      css: false,
      negative: Negative::Keep,
    },
  ];
  const LINE: &[GeomProp] = &[
    GeomProp {
      name: "x1",
      axis: Axis::Width,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y1",
      axis: Axis::Height,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "x2",
      axis: Axis::Width,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y2",
      axis: Axis::Height,
      css: false,
      negative: Negative::Keep,
    },
  ];
  const USE: &[GeomProp] = &[
    GeomProp {
      name: "x",
      axis: Axis::Width,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "y",
      axis: Axis::Height,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "width",
      axis: Axis::Width,
      css: false,
      negative: Negative::Keep,
    },
    GeomProp {
      name: "height",
      axis: Axis::Height,
      css: false,
      negative: Negative::Keep,
    },
  ];
  match tag {
    "rect" => RECT,
    "circle" => CIRCLE,
    "ellipse" => ELLIPSE,
    "image" | "foreignObject" => BOX,
    "line" => LINE,
    "use" | "symbol" => USE,
    "svg" if outermost => SVG_OUTER,
    "svg" => SVG_INNER,
    _ => &[],
  }
}

struct GeoWin {
  value: String,
  from_attribute: bool,
}

struct GeoPass<'a> {
  sheet: &'a [Rule],
  /// CSS font size of the parent. `em` on this element starts here.
  parent_em: f32,
  /// `rem`. On the root this is the initial `medium` until properties resolve.
  rem: f32,
  viewport: Option<(f64, f64)>,
  len: usize,
}

struct SourceEdit {
  start: usize,
  end: usize,
  text: String,
}

fn walk_geometry(
  node: usvg::roxmltree::Node<'_, '_>,
  pass: &GeoPass<'_>,
  outermost: bool,
  edits: &mut Vec<SourceEdit>,
) {
  let cascade = Cascade {
    sheet: pass.sheet,
    viewport_w: 0.0,
    viewport_h: 0.0,
    rem: pass.rem,
    faces: bare_faces(),
  };
  let css_em =
    winning_font_size(&ordered_decls(node, &cascade), pass.parent_em, pass.rem);
  let usvg_em = usvg_font_size(node, &cascade);
  // Properties on the root use its computed font size as `rem`. Descendants
  // keep that same root size.
  let rem = if outermost { css_em } else { pass.rem };
  let here = GeoPass {
    sheet: pass.sheet,
    parent_em: css_em,
    rem,
    viewport: pass.viewport,
    len: pass.len,
  };
  let mut edge_w = None;
  let mut edge_h = None;
  for prop in geometry_props(node.tag_name().name(), outermost) {
    let px = assign_geometry(node, prop, &here, usvg_em, edits);
    if node.tag_name().name() == "svg" {
      if prop.name == "width" {
        edge_w = px;
      } else if prop.name == "height" {
        edge_h = px;
      }
    }
  }
  let child_viewport = if node.tag_name().name() == "svg" {
    view_box_size(node)
      .map(|(width, height)| (f64::from(width), f64::from(height)))
      .or(match (edge_w, edge_h) {
        (Some(width), Some(height)) if width > 0.0 && height > 0.0 => {
          Some((width, height))
        }
        _ if !outermost => pass.viewport,
        _ => None,
      })
  } else {
    pass.viewport
  };
  let child = GeoPass {
    parent_em: css_em,
    viewport: child_viewport,
    ..here
  };
  for element in node.children() {
    if element.is_element() {
      walk_geometry(element, &child, false, edits);
    }
  }
}

fn assign_geometry(
  node: usvg::roxmltree::Node<'_, '_>,
  prop: &GeomProp,
  pass: &GeoPass<'_>,
  usvg_em: f32,
  edits: &mut Vec<SourceEdit>,
) -> Option<f64> {
  let basis = axis_basis(prop.axis, pass.viewport);
  let resolution =
    geometry_resolution(pass.parent_em, pass.rem, basis, pass.viewport);
  let winner = winning_geometry(node, prop, pass.sheet, &resolution)?;
  if winner.from_attribute && plain_length(&winner.value) {
    return usvg_plain_px(&winner.value, basis, usvg_em);
  }
  let mut px = resolve_px(&winner.value, &resolution, winner.from_attribute)?;
  if px < 0.0 {
    match prop.negative {
      Negative::Keep => {}
      Negative::Zero => px = 0.0,
      Negative::Auto => {
        remove_attribute(node, prop.name, pass.len, edits);
        return None;
      }
    }
  }
  write_attribute(node, prop.name, &format_px(px), pass.len, edits);
  Some(px)
}

fn axis_basis(axis: Axis, viewport: Option<(f64, f64)>) -> Option<f64> {
  let (width, height) = viewport.filter(|(width, height)| {
    width.is_finite() && height.is_finite() && *width > 0.0 && *height > 0.0
  })?;
  Some(match axis {
    Axis::Width => width,
    Axis::Height => height,
    Axis::Diagonal => ((width * width + height * height) / 2.0).sqrt(),
  })
}

fn geometry_resolution(
  em: f32,
  rem: f32,
  basis: Option<f64>,
  viewport: Option<(f64, f64)>,
) -> crate::css::numeric::LengthResolution {
  let (width, height) = viewport.unwrap_or((0.0, 0.0));
  crate::css::numeric::LengthResolution {
    font: crate::css::numeric::FontMetrics::fallback(f64::from(em)),
    root: crate::css::numeric::FontMetrics::fallback(f64::from(rem)),
    percentage_basis: basis,
    viewport: crate::css::numeric::BoxSize { width, height },
  }
}

fn winning_geometry(
  node: usvg::roxmltree::Node<'_, '_>,
  prop: &GeomProp,
  sheet: &[Rule],
  resolution: &crate::css::numeric::LengthResolution,
) -> Option<GeoWin> {
  let mut candidates = Vec::new();
  if let Some(attr) = geometry_attribute(node, prop.name)
    && let Some(value) = presentation_length(attr.value())
    && geometry_valid(&value, true, resolution)
  {
    candidates.push((false, 0u8, 0u32, 0u32, value, true));
  }
  if prop.css {
    let ancestors = ancestors_of(node);
    for (index, rule) in sheet.iter().enumerate() {
      let Some(rank) = matching_specificity(rule, node, &ancestors) else {
        continue;
      };
      for decl in &rule.decls {
        if decl.name != prop.name
          || !geometry_valid(&decl.value, false, resolution)
        {
          continue;
        }
        candidates.push((
          decl.important,
          1,
          rank,
          index as u32,
          decl.value.clone(),
          false,
        ));
      }
    }
    if let Some(style) = node.attribute("style") {
      for (index, decl) in declarations(style).into_iter().enumerate() {
        if decl.name != prop.name
          || !geometry_valid(&decl.value, false, resolution)
        {
          continue;
        }
        candidates.push((
          decl.important,
          2,
          0,
          index as u32,
          decl.value,
          false,
        ));
      }
    }
  }
  candidates.sort_by_key(|item| (item.0, item.1, item.2, item.3));
  candidates.pop().map(|item| GeoWin {
    value: item.4,
    from_attribute: item.5,
  })
}

fn geometry_attribute<'a, 'input>(
  node: usvg::roxmltree::Node<'a, 'input>,
  name: &str,
) -> Option<usvg::roxmltree::Attribute<'a, 'input>> {
  node.attributes().find(|attr| {
    attr.name() == name
      && matches!(attr.namespace(), None | Some("http://www.w3.org/2000/svg"))
  })
}

/// `!important` in a presentation attribute invalidates the whole value.
fn presentation_length(raw: &str) -> Option<String> {
  let (value, important) = split_important(raw);
  if important || value.is_empty() {
    None
  } else {
    Some(value.to_string())
  }
}

fn geometry_valid(
  value: &str,
  allow_number: bool,
  resolution: &crate::css::numeric::LengthResolution,
) -> bool {
  if has_box_unit(value) && resolution.viewport.width <= 0.0 {
    return false;
  }
  resolve_px(value, resolution, allow_number).is_some()
    || (allow_number && plain_length(value))
}

fn plain_length(value: &str) -> bool {
  svgtypes::Length::from_str(value.trim()).is_ok()
}

fn resolve_px(
  value: &str,
  resolution: &crate::css::numeric::LengthResolution,
  allow_number: bool,
) -> Option<f64> {
  if has_box_unit(value)
    && (resolution.viewport.width <= 0.0 || resolution.viewport.height <= 0.0)
  {
    return None;
  }
  crate::css::numeric::resolve_px(value, resolution, allow_number)
}

fn usvg_plain_px(value: &str, basis: Option<f64>, em: f32) -> Option<f64> {
  let length = svgtypes::Length::from_str(value.trim()).ok()?;
  if length.unit == svgtypes::LengthUnit::Percent && basis.is_none() {
    return None;
  }
  usvg_user_px(value.trim(), basis.unwrap_or(0.0) as f32, em).map(f64::from)
}

fn write_attribute(
  node: usvg::roxmltree::Node<'_, '_>,
  name: &str,
  px: &str,
  len: usize,
  edits: &mut Vec<SourceEdit>,
) {
  if let Some(attr) = geometry_attribute(node, name) {
    let range = attr.range_value();
    push_edit(edits, range.start, range.end, px.to_string(), len);
    return;
  }
  let Some(at) = start_tag_insert(node) else {
    return;
  };
  push_edit(edits, at, at, format!(" {name}=\"{px}\""), len);
}

fn remove_attribute(
  node: usvg::roxmltree::Node<'_, '_>,
  name: &str,
  len: usize,
  edits: &mut Vec<SourceEdit>,
) {
  let Some(attr) = geometry_attribute(node, name) else {
    return;
  };
  let range = attr.range();
  push_edit(edits, range.start, range.end, String::new(), len);
}

fn push_edit(
  edits: &mut Vec<SourceEdit>,
  start: usize,
  end: usize,
  text: String,
  len: usize,
) {
  if start <= end && end <= len {
    edits.push(SourceEdit { start, end, text });
  }
}

fn start_tag_insert(node: usvg::roxmltree::Node<'_, '_>) -> Option<usize> {
  let text = node.document().input_text();
  let bytes = text.as_bytes();
  let mut index = node.range().start;
  let mut quote = 0u8;
  while index < bytes.len() {
    let byte = bytes[index];
    if quote != 0 {
      if byte == quote {
        quote = 0;
      }
      index += 1;
      continue;
    }
    if byte == b'"' || byte == b'\'' {
      quote = byte;
      index += 1;
      continue;
    }
    if byte == b'>' {
      if index > 0 && bytes[index - 1] == b'/' {
        return Some(index - 1);
      }
      return Some(index);
    }
    index += 1;
  }
  None
}

fn format_px(value: f64) -> String {
  let rounded = value.round();
  if (value - rounded).abs() < 1e-6 && rounded.abs() < 1e15 {
    return format!("{rounded:.0}px");
  }
  let mut body = format!("{value:.6}");
  if body.contains('.') {
    while body.ends_with('0') {
      body.pop();
    }
    if body.ends_with('.') {
      body.pop();
    }
  }
  body.push_str("px");
  body
}

fn apply_edits(text: &str, mut edits: Vec<SourceEdit>) -> String {
  edits.sort_by(|left, right| {
    left.start.cmp(&right.start).then(left.end.cmp(&right.end))
  });
  let mut merged: Vec<SourceEdit> = Vec::new();
  for edit in edits {
    if let Some(last) = merged.last_mut()
      && last.start == edit.start
      && last.end == edit.end
      && last.start == last.end
    {
      last.text.push_str(&edit.text);
      continue;
    }
    merged.push(edit);
  }
  let mut out = text.to_string();
  for edit in merged.into_iter().rev() {
    if edit.start <= edit.end && edit.end <= out.len() {
      out.replace_range(edit.start..edit.end, &edit.text);
    }
  }
  out
}

#[cfg(test)]
mod tests {
  use super::FontFamily;
  use super::FontFamilyName;
  use super::GenericFamily;
  use super::GenericNames;
  use super::parley_family;

  #[test]
  fn a_generic_family_keeps_the_keyword_and_the_installed_face() {
    let faces = GenericNames {
      sans: Some("DejaVu Sans".to_string()),
      serif: None,
      mono: None,
      cursive: None,
      fantasy: None,
    };
    let FontFamily::List(list) = parley_family("sans-serif", &faces) else {
      panic!("expected a family list");
    };
    assert!(matches!(
      &list[0],
      FontFamilyName::Generic(GenericFamily::SansSerif)
    ));
    assert!(matches!(
      &list[1],
      FontFamilyName::Named(name) if name == "DejaVu Sans"
    ));
  }

  #[test]
  fn a_quoted_generic_stays_a_named_family() {
    let family = parley_family(
      "\"sans-serif\"",
      &GenericNames {
        sans: Some("DejaVu Sans".to_string()),
        serif: None,
        mono: None,
        cursive: None,
        fantasy: None,
      },
    );
    let FontFamily::Single(FontFamilyName::Named(name)) = family else {
      panic!("expected one named family");
    };
    assert_eq!(name, "sans-serif");
  }

  const YUZUKO_TTF: &[u8] =
    include_bytes!("../../../../../tests/fonts/YuzukoTest.ttf");

  fn yuzuko_database() -> usvg::fontdb::Database {
    let mut database = usvg::fontdb::Database::new();
    database.load_font_data(YUZUKO_TTF.to_vec());
    database.set_sans_serif_family("YuzukoTest");
    database
  }

  fn empty_fonts() -> super::FontContext {
    super::FontContext {
      collection: parley::fontique::Collection::new(
        parley::fontique::CollectionOptions {
          shared: false,
          system_fonts: false,
        },
      ),
      source_cache: parley::fontique::SourceCache::default(),
    }
  }

  #[test]
  fn an_empty_generic_map_uses_the_resolved_face() {
    let database = yuzuko_database();
    let mut fonts = empty_fonts();
    assert!(
      fonts
        .collection
        .generic_families(GenericFamily::SansSerif)
        .next()
        .is_none()
    );
    super::seed_missing_generics(&mut fonts, &database);
    let id = fonts
      .collection
      .generic_families(GenericFamily::SansSerif)
      .next()
      .expect("sans-serif");
    assert_eq!(fonts.collection.family_name(id), Some("YuzukoTest"));
  }

  #[test]
  fn a_present_generic_map_is_left_alone() {
    let mut fonts = super::FontContext::new();
    let before: Vec<_> = fonts
      .collection
      .generic_families(GenericFamily::SansSerif)
      .collect();
    // A later platform scan can report no generic families. That case is
    // `an_empty_generic_map_uses_the_resolved_face`.
    if before.is_empty() {
      return;
    }
    super::seed_missing_generics(&mut fonts, &yuzuko_database());
    let after: Vec<_> = fonts
      .collection
      .generic_families(GenericFamily::SansSerif)
      .collect();
    assert_eq!(before, after);
  }
}

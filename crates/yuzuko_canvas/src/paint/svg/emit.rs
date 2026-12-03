//! Turn a vector picture into canvas commands, or into one raster.

use std::sync::Arc;

use kurbo::Affine;
use kurbo::Cap;
use kurbo::Join;
use kurbo::Stroke;
use vello_cpu::peniko::Extend;
use vello_cpu::peniko::Fill;
use yuzuko_image::ColorSpace;
use yuzuko_image::Raster;
use yuzuko_image::SampleFormat;
use yuzuko_image::VectorBrush;
use yuzuko_image::VectorExtend;
use yuzuko_image::VectorItem;
use yuzuko_image::VectorPicture;
use yuzuko_image::VectorRule;
use yuzuko_image::VectorStop;
use yuzuko_image::convert_color_space;
use yuzuko_image::premultiply;
use yuzuko_image::within_limits;

use crate::paint::color::ColorSyntax;
use crate::paint::color::CssColor;
use crate::paint::record::Brush;
use crate::paint::record::Clip;
use crate::paint::record::Command;
use crate::paint::record::Drawing;
use crate::paint::record::ImageBuf;
use crate::paint::record::SampleQuality;
use crate::paint::record::empty_filter;
use crate::paint::shade::Shade;

pub(crate) struct RecordOpts<'a> {
  pub draw: Affine,
  pub canvas_clips: &'a [Clip],
  pub dest_clip: Option<Clip>,
  pub alpha: f32,
  pub shade: Shade,
  pub filter: Arc<[crate::paint::filter::Resolved]>,
}

pub(crate) fn record(
  picture: &VectorPicture,
  opts: RecordOpts<'_>,
) -> Vec<Command> {
  let mut commands = Vec::new();
  for item in picture.items.iter() {
    let item_alpha = item_alpha(item);
    let alpha = opts.alpha * item_alpha;
    if alpha <= 0.0 && opts.shade.is_plain() {
      continue;
    }
    let clips = command_clips(&opts, item_clips(item));
    match item {
      VectorItem::Fill {
        path,
        rule,
        brush,
        transform,
        brush_transform,
        ..
      } => {
        let Some(brush) = brush_of(brush) else {
          continue;
        };
        commands.push(Command::Fill {
          path: (**path).clone(),
          fill: fill_of(*rule),
          brush,
          transform: opts.draw * Affine::new(*transform),
          brush_transform: opts.draw * Affine::new(*brush_transform),
          alpha,
          shade: opts.shade,
          filter: Arc::clone(&opts.filter),
          clips: Arc::clone(&clips),
        });
      }
      VectorItem::Stroke {
        path,
        stroke,
        brush,
        transform,
        brush_transform,
        ..
      } => {
        let Some(brush) = brush_of(brush) else {
          continue;
        };
        commands.push(Command::Stroke {
          path: (**path).clone(),
          stroke: stroke_of(stroke),
          brush,
          transform: opts.draw * Affine::new(*transform),
          brush_transform: opts.draw * Affine::new(*brush_transform),
          alpha,
          shade: opts.shade,
          filter: Arc::clone(&opts.filter),
          clips: Arc::clone(&clips),
        });
      }
      VectorItem::Image {
        raster, transform, ..
      } => {
        commands.push(Command::Image {
          image: Arc::new(image_buf(raster)),
          transform: opts.draw * Affine::new(*transform),
          alpha,
          quality: SampleQuality::Low,
          shade: opts.shade,
          filter: Arc::clone(&opts.filter),
          clips,
        });
      }
    }
  }
  commands
}

pub(crate) fn rasterize(picture: &VectorPicture) -> Option<Raster> {
  if !within_limits(picture.width, picture.height) {
    return None;
  }
  if picture.geometry_width <= 0.0 || picture.geometry_height <= 0.0 {
    return None;
  }
  let draw = Affine::scale_non_uniform(
    f64::from(picture.width) / picture.geometry_width,
    f64::from(picture.height) / picture.geometry_height,
  );
  rasterize_draw(picture, draw, picture.width, picture.height, None)
}

pub(crate) fn rasterize_region(
  picture: &VectorPicture,
  sx: f64,
  sy: f64,
  sw: f64,
  sh: f64,
  width: u32,
  height: u32,
) -> Option<Raster> {
  if !within_limits(width, height) || sw == 0.0 || sh == 0.0 {
    return None;
  }
  if picture.geometry_width <= 0.0 || picture.geometry_height <= 0.0 {
    return None;
  }
  let fit = Affine::scale_non_uniform(
    f64::from(picture.width) / picture.geometry_width,
    f64::from(picture.height) / picture.geometry_height,
  );
  let draw =
    Affine::scale_non_uniform(f64::from(width) / sw, f64::from(height) / sh)
      * Affine::translate((-sx, -sy))
      * fit;
  let mut path = kurbo::BezPath::new();
  path.move_to((0.0, 0.0));
  path.line_to((f64::from(width), 0.0));
  path.line_to((f64::from(width), f64::from(height)));
  path.line_to((0.0, f64::from(height)));
  path.close_path();
  let clip = Clip {
    path,
    fill: Fill::NonZero,
    transform: Affine::IDENTITY,
  };
  rasterize_draw(picture, draw, width, height, Some(clip))
}

fn rasterize_draw(
  picture: &VectorPicture,
  draw: Affine,
  width: u32,
  height: u32,
  dest_clip: Option<Clip>,
) -> Option<Raster> {
  let commands = record(
    picture,
    RecordOpts {
      draw,
      canvas_clips: &[],
      dest_clip,
      alpha: 1.0,
      shade: Shade::source_over(),
      filter: empty_filter(),
    },
  );
  let drawing = Drawing::scratch(width, height, commands);
  crate::paint::replay::rasterize(&drawing)
}

fn command_clips(
  opts: &RecordOpts<'_>,
  svg: &[yuzuko_image::VectorClip],
) -> Arc<[Clip]> {
  let mut clips = Vec::with_capacity(
    opts.canvas_clips.len() + usize::from(opts.dest_clip.is_some()) + svg.len(),
  );
  clips.extend(opts.canvas_clips.iter().cloned());
  if let Some(clip) = opts.dest_clip.clone() {
    clips.push(clip);
  }
  for clip in svg {
    clips.push(Clip {
      path: (*clip.path).clone(),
      fill: fill_of(clip.rule),
      transform: opts.draw * Affine::new(clip.transform),
    });
  }
  Arc::from(clips)
}

fn item_alpha(item: &VectorItem) -> f32 {
  match item {
    VectorItem::Fill { alpha, .. }
    | VectorItem::Stroke { alpha, .. }
    | VectorItem::Image { alpha, .. } => *alpha,
  }
}

fn item_clips(item: &VectorItem) -> &[yuzuko_image::VectorClip] {
  match item {
    VectorItem::Fill { clips, .. }
    | VectorItem::Stroke { clips, .. }
    | VectorItem::Image { clips, .. } => clips,
  }
}

fn brush_of(brush: &VectorBrush) -> Option<Brush> {
  match brush {
    VectorBrush::Solid(color) => Some(Brush::Solid(css_color(*color))),
    VectorBrush::Linear {
      start,
      end,
      extend,
      stops,
    } => {
      if stops.is_empty() || start == end {
        return None;
      }
      Some(Brush::Linear {
        start: *start,
        end: *end,
        stops: color_stops(stops),
        extend: extend_of(*extend),
      })
    }
    VectorBrush::Radial {
      start,
      end,
      extend,
      stops,
    } => {
      if stops.is_empty()
        || (start.0 == end.0 && start.1 == end.1 && start.2 == end.2)
      {
        return None;
      }
      Some(Brush::Radial {
        start: *start,
        end: *end,
        stops: color_stops(stops),
        extend: extend_of(*extend),
      })
    }
  }
}

fn color_stops(stops: &[VectorStop]) -> Arc<[(f32, CssColor)]> {
  Arc::from(
    stops
      .iter()
      .map(|stop| (stop.offset, css_color(stop.color)))
      .collect::<Vec<_>>(),
  )
}

fn css_color(color: [f32; 4]) -> CssColor {
  CssColor {
    r: color[0],
    g: color[1],
    b: color[2],
    a: color[3],
    syntax: ColorSyntax::Srgb,
  }
}

fn extend_of(extend: VectorExtend) -> Extend {
  match extend {
    VectorExtend::Pad => Extend::Pad,
    VectorExtend::Repeat => Extend::Repeat,
    VectorExtend::Reflect => Extend::Reflect,
  }
}

fn fill_of(rule: VectorRule) -> Fill {
  match rule {
    VectorRule::NonZero => Fill::NonZero,
    VectorRule::EvenOdd => Fill::EvenOdd,
  }
}

fn stroke_of(stroke: &yuzuko_image::VectorStroke) -> Stroke {
  let dashes = stroke
    .dashes
    .iter()
    .map(|dash| f64::from(*dash))
    .collect::<Vec<_>>();
  Stroke::new(f64::from(stroke.width))
    .with_caps(match stroke.cap {
      1 => Cap::Round,
      2 => Cap::Square,
      _ => Cap::Butt,
    })
    .with_join(match stroke.join {
      1 => Join::Round,
      2 => Join::Bevel,
      _ => Join::Miter,
    })
    .with_miter_limit(f64::from(stroke.miter))
    .with_dashes(f64::from(stroke.dash_offset), dashes)
}

fn image_buf(raster: &Raster) -> ImageBuf {
  let mut raster = raster.clone();
  convert_color_space(&mut raster, ColorSpace::Srgb);
  if raster.format != SampleFormat::Unorm8 {
    let mut bytes = Vec::new();
    for y in 0..raster.height {
      for x in 0..raster.width {
        let sample = raster.sample(i64::from(x), i64::from(y));
        for channel in sample {
          bytes.push((channel.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
      }
    }
    raster =
      Raster::from_rgba8(raster.width, raster.height, ColorSpace::Srgb, &bytes)
        .expect("rgba");
  }
  if !raster.premultiplied {
    premultiply(&mut raster);
  }
  ImageBuf {
    width: raster.width,
    height: raster.height,
    display_p3: false,
    float16: false,
    premultiplied: true,
    bytes: raster.bytes,
  }
}

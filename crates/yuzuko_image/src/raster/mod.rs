//! Bitmap storage, geometry, color conversion, and decoding.

pub(crate) mod color;
pub(crate) mod decode;

use half::f16;

pub use yuzuko_window::within_image_limits as within_limits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
  Srgb,
  DisplayP3,
}

impl ColorSpace {
  /// The `PredefinedColorSpace` value.
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Srgb => "srgb",
      Self::DisplayP3 => "display-p3",
    }
  }

  /// A `PredefinedColorSpace` value. The caller reports any other string.
  pub fn from_name(name: &str) -> Option<Self> {
    match name {
      "srgb" => Some(Self::Srgb),
      "display-p3" => Some(Self::DisplayP3),
      _ => None,
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
  Unorm8,
  Float16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeQuality {
  Nearest,
  Triangle,
}

#[derive(Clone, Debug)]
pub struct Raster {
  pub width: u32,
  pub height: u32,
  pub color_space: ColorSpace,
  pub format: SampleFormat,
  pub premultiplied: bool,
  /// RGBA, tightly packed. Unorm8 is one byte per channel. Float16 is
  /// little-endian binary16.
  pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct Crop {
  pub sx: i32,
  pub sy: i32,
  pub sw: i32,
  pub sh: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PixelError {
  TooLarge,
  Empty,
}

impl Raster {
  pub fn new(
    width: u32,
    height: u32,
    color_space: ColorSpace,
    format: SampleFormat,
  ) -> Result<Self, PixelError> {
    if !within_limits(width, height) {
      return Err(PixelError::TooLarge);
    }
    let channels = u64::from(width) * u64::from(height) * 4;
    let bytes_len = match format {
      SampleFormat::Unorm8 => channels,
      SampleFormat::Float16 => channels * 2,
    };
    let len = usize::try_from(bytes_len).map_err(|_| PixelError::TooLarge)?;
    Ok(Self {
      width,
      height,
      color_space,
      format,
      premultiplied: false,
      bytes: vec![0; len],
    })
  }

  pub fn from_rgba8(
    width: u32,
    height: u32,
    color_space: ColorSpace,
    rgba: &[u8],
  ) -> Result<Self, PixelError> {
    if rgba.len() != width as usize * height as usize * 4 {
      return Err(PixelError::Empty);
    }
    if !within_limits(width, height) {
      return Err(PixelError::TooLarge);
    }
    Ok(Self {
      width,
      height,
      color_space,
      format: SampleFormat::Unorm8,
      premultiplied: false,
      bytes: rgba.to_vec(),
    })
  }

  pub fn from_float16(
    width: u32,
    height: u32,
    color_space: ColorSpace,
    samples: &[f32],
  ) -> Result<Self, PixelError> {
    if samples.len() != width as usize * height as usize * 4 {
      return Err(PixelError::Empty);
    }
    let mut raster =
      Self::new(width, height, color_space, SampleFormat::Float16)?;
    for (index, sample) in samples.iter().enumerate() {
      raster.put_channel(index, *sample);
    }
    Ok(raster)
  }

  #[inline]
  fn stride(&self) -> usize {
    match self.format {
      SampleFormat::Unorm8 => 1,
      SampleFormat::Float16 => 2,
    }
  }

  #[inline]
  pub(crate) fn channel(&self, index: usize) -> f32 {
    let offset = index * self.stride();
    match self.format {
      SampleFormat::Unorm8 => f32::from(self.bytes[offset]),
      SampleFormat::Float16 => {
        let bits =
          u16::from_le_bytes([self.bytes[offset], self.bytes[offset + 1]]);
        f16::from_bits(bits).to_f32()
      }
    }
  }

  #[inline]
  pub(crate) fn put_channel(&mut self, index: usize, value: f32) {
    let offset = index * self.stride();
    match self.format {
      SampleFormat::Unorm8 => {
        let rounded = value.round().clamp(0.0, 255.0);
        self.bytes[offset] = rounded as u8;
      }
      SampleFormat::Float16 => {
        let bits = f16::from_f32(value).to_bits();
        let bytes = bits.to_le_bytes();
        self.bytes[offset] = bytes[0];
        self.bytes[offset + 1] = bytes[1];
      }
    }
  }

  #[inline]
  pub fn sample(&self, x: i64, y: i64) -> [f32; 4] {
    if x < 0
      || y < 0
      || x >= i64::from(self.width)
      || y >= i64::from(self.height)
    {
      return [0.0; 4];
    }
    let pixel = (y as u32 * self.width + x as u32) as usize * 4;
    [
      self.channel(pixel),
      self.channel(pixel + 1),
      self.channel(pixel + 2),
      self.channel(pixel + 3),
    ]
  }

  #[inline]
  pub fn write_sample(&mut self, x: i64, y: i64, pixel: [f32; 4]) {
    if x < 0
      || y < 0
      || x >= i64::from(self.width)
      || y >= i64::from(self.height)
    {
      return;
    }
    self.write_pixel(x as u32, y as u32, pixel);
  }

  #[inline]
  fn write_pixel(&mut self, x: u32, y: u32, pixel: [f32; 4]) {
    let index = (y * self.width + x) as usize * 4;
    for (offset, channel) in pixel.into_iter().enumerate() {
      self.put_channel(index + offset, channel);
    }
  }

  #[cfg_attr(not(test), allow(dead_code))]
  #[inline]
  pub fn pixel_u8(&self, x: u32, y: u32) -> [u8; 4] {
    let sample = self.sample(i64::from(x), i64::from(y));
    match self.format {
      SampleFormat::Unorm8 => sample.map(|channel| channel as u8),
      SampleFormat::Float16 => {
        sample.map(|channel| (channel * 255.0).round().clamp(0.0, 255.0) as u8)
      }
    }
  }

  #[cfg_attr(not(test), allow(dead_code))]
  #[inline]
  pub fn pixel_f32(&self, x: u32, y: u32) -> [f32; 4] {
    self.sample(i64::from(x), i64::from(y))
  }
}

/// Copies `raster` into `format`. Unorm8 channels are encoded values times
/// 255. Float16 channels are the encoded values themselves, including
/// components outside 0..1.
pub fn convert_format(
  raster: Raster,
  format: SampleFormat,
) -> Result<Raster, PixelError> {
  if raster.format == format {
    return Ok(raster);
  }
  let mut output =
    Raster::new(raster.width, raster.height, raster.color_space, format)?;
  output.premultiplied = raster.premultiplied;
  let scale = match (raster.format, format) {
    (SampleFormat::Unorm8, SampleFormat::Float16) => 1.0 / 255.0,
    (SampleFormat::Float16, SampleFormat::Unorm8) => 255.0,
    (SampleFormat::Unorm8, SampleFormat::Unorm8)
    | (SampleFormat::Float16, SampleFormat::Float16) => 1.0,
  };
  for y in 0..raster.height {
    for x in 0..raster.width {
      let sample = raster.sample(i64::from(x), i64::from(y));
      output.write_sample(
        i64::from(x),
        i64::from(y),
        sample.map(|channel| channel * scale),
      );
    }
  }
  Ok(output)
}

pub fn orient(raster: Raster, orientation: u8) -> Result<Raster, PixelError> {
  if orientation <= 1 {
    return Ok(raster);
  }
  remap(&raster, orientation)
}

pub fn flip_y(raster: Raster) -> Result<Raster, PixelError> {
  orient(raster, 4)
}

/// Clockwise `rotation` of 0, 90, 180, or 270, then a horizontal mirror
/// when `flip` is set. The sample count is unchanged.
pub fn orient_display(
  raster: &Raster,
  rotation: u16,
  flip: bool,
) -> Result<Raster, PixelError> {
  let rotation = rotation % 360;
  if !matches!(rotation, 0 | 90 | 180 | 270) {
    return Err(PixelError::Empty);
  }
  // These match EXIF orientations 2–8, which copy pixel bytes.
  let orientation = match (rotation, flip) {
    (0, false) => return Ok(raster.clone()),
    (0, true) => 2,
    (90, false) => 6,
    (90, true) => 5,
    (180, false) => 3,
    (180, true) => 4,
    (270, false) => 8,
    (270, true) => 7,
    _ => return Err(PixelError::Empty),
  };
  remap(raster, orientation)
}

pub fn crop_resize(
  raster: &Raster,
  crop: Option<Crop>,
  resize_width: Option<u32>,
  resize_height: Option<u32>,
  quality: ResizeQuality,
) -> Result<Raster, PixelError> {
  let (origin_x, origin_y, crop_w, crop_h) = match crop {
    Some(crop) => normalize_crop(crop)?,
    None => (0, 0, raster.width, raster.height),
  };
  if crop_w == 0 || crop_h == 0 {
    return Err(PixelError::Empty);
  }
  let (width, height) =
    output_size(crop_w, crop_h, resize_width, resize_height)?;
  if !within_limits(width, height) {
    return Err(PixelError::TooLarge);
  }
  // At 1:1 both filters reproduce the source pixel. Copy the bytes,
  // including a cropped window and its transparent margin.
  if width == crop_w && height == crop_h {
    if origin_x == 0
      && origin_y == 0
      && crop_w == raster.width
      && crop_h == raster.height
    {
      return Ok(raster.clone());
    }
    let mut output =
      Raster::new(width, height, raster.color_space, raster.format)?;
    output.premultiplied = raster.premultiplied;
    blit_window(raster, origin_x, origin_y, &mut output);
    return Ok(output);
  }
  let mut output =
    Raster::new(width, height, raster.color_space, raster.format)?;
  output.premultiplied = raster.premultiplied;
  for y in 0..height {
    for x in 0..width {
      let pixel = match quality {
        ResizeQuality::Nearest => {
          let sx = origin_x + nearest_index(x, width, crop_w);
          let sy = origin_y + nearest_index(y, height, crop_h);
          raster.sample(sx, sy)
        }
        ResizeQuality::Triangle => triangle_sample(
          raster,
          &Triangle {
            origin_x,
            origin_y,
            crop_w,
            crop_h,
            dest_w: width,
            dest_h: height,
          },
          x,
          y,
        ),
      };
      output.write_pixel(x, y, pixel);
    }
  }
  Ok(output)
}

fn bytes_per_pixel(format: SampleFormat) -> usize {
  match format {
    SampleFormat::Unorm8 => 4,
    SampleFormat::Float16 => 8,
  }
}

fn byte_range(
  width: u32,
  x: u32,
  y: u32,
  count: u32,
  bpp: usize,
  len: usize,
) -> Option<std::ops::Range<usize>> {
  let end_x = x.checked_add(count)?;
  if count == 0 || end_x > width {
    return None;
  }
  let start = (y as usize)
    .checked_mul(width as usize)?
    .checked_add(x as usize)?
    .checked_mul(bpp)?;
  let nbytes = (count as usize).checked_mul(bpp)?;
  let end = start.checked_add(nbytes)?;
  if end > len {
    return None;
  }
  Some(start..end)
}

fn copy_span(
  src: &Raster,
  src_x: u32,
  src_y: u32,
  dst: &mut Raster,
  dst_x: u32,
  dst_y: u32,
  count: u32,
) {
  let bpp = bytes_per_pixel(src.format);
  let Some(from) =
    byte_range(src.width, src_x, src_y, count, bpp, src.bytes.len())
  else {
    return;
  };
  let Some(to) =
    byte_range(dst.width, dst_x, dst_y, count, bpp, dst.bytes.len())
  else {
    return;
  };
  dst.bytes[to].copy_from_slice(&src.bytes[from]);
}

/// Copies the crop window. `Raster::new` already zeroed the margin, and a
/// 1:1 filter would sample that same transparent pixel.
fn blit_window(src: &Raster, origin_x: i64, origin_y: i64, dst: &mut Raster) {
  let dst_w = i64::from(dst.width);
  let dst_h = i64::from(dst.height);
  let x0 = (-origin_x).clamp(0, dst_w);
  let x1 = (i64::from(src.width) - origin_x).clamp(0, dst_w);
  let y0 = (-origin_y).clamp(0, dst_h);
  let y1 = (i64::from(src.height) - origin_y).clamp(0, dst_h);
  if x0 >= x1 || y0 >= y1 {
    return;
  }
  let (Some(count), Some(src_x), Some(dst_x)) = (
    u32::try_from(x1 - x0).ok(),
    u32::try_from(origin_x + x0).ok(),
    u32::try_from(x0).ok(),
  ) else {
    return;
  };
  for y in y0..y1 {
    let (Some(src_y), Some(dst_y)) =
      (u32::try_from(origin_y + y).ok(), u32::try_from(y).ok())
    else {
      return;
    };
    copy_span(src, src_x, src_y, dst, dst_x, dst_y, count);
  }
}

/// Moves stored pixels for an EXIF orientation. Bytes are copied as stored,
/// so a float16 payload is unchanged.
fn remap(src: &Raster, orientation: u8) -> Result<Raster, PixelError> {
  let (width, height) = match orientation {
    5..=8 => (src.height, src.width),
    _ => (src.width, src.height),
  };
  let mut dst = Raster::new(width, height, src.color_space, src.format)?;
  dst.premultiplied = src.premultiplied;
  match orientation {
    2 => flip_rows(src, &mut dst, false, true),
    3 => flip_rows(src, &mut dst, true, true),
    4 => flip_rows(src, &mut dst, true, false),
    5 => copy_turned(src, &mut dst, false, false),
    6 => copy_turned(src, &mut dst, false, true),
    7 => copy_turned(src, &mut dst, true, true),
    8 => copy_turned(src, &mut dst, true, false),
    _ => flip_rows(src, &mut dst, false, false),
  }
  Ok(dst)
}

/// `invert_y` takes the source row from the bottom. `invert_x` reverses it.
fn flip_rows(src: &Raster, dst: &mut Raster, invert_y: bool, invert_x: bool) {
  let height = src.height;
  for y in 0..height {
    let sy = if invert_y { height - 1 - y } else { y };
    if invert_x {
      reverse_row(src, sy, dst, y);
    } else {
      copy_span(src, 0, sy, dst, 0, y, src.width);
    }
  }
}

fn reverse_row(src: &Raster, src_y: u32, dst: &mut Raster, dst_y: u32) {
  let bpp = bytes_per_pixel(src.format);
  let Some(from) =
    byte_range(src.width, 0, src_y, src.width, bpp, src.bytes.len())
  else {
    return;
  };
  let Some(to) =
    byte_range(dst.width, 0, dst_y, dst.width, bpp, dst.bytes.len())
  else {
    return;
  };
  let src_row = &src.bytes[from];
  let dst_row = &mut dst.bytes[to];
  for (dst_px, src_px) in dst_row
    .chunks_exact_mut(bpp)
    .zip(src_row.chunks_exact(bpp).rev())
  {
    dst_px.copy_from_slice(src_px);
  }
}

/// A quarter turn. `mirror_x` reads columns from the right. `upward` reads
/// each column from the bottom. Destination size is swapped.
fn copy_turned(src: &Raster, dst: &mut Raster, mirror_x: bool, upward: bool) {
  let src_w = src.width;
  let src_h = src.height;
  for y in 0..src_w {
    let sx = if mirror_x { src_w - 1 - y } else { y };
    for x in 0..src_h {
      let sy = if upward { src_h - 1 - x } else { x };
      copy_span(src, sx, sy, dst, x, y, 1);
    }
  }
}

pub(crate) fn normalize_crop(
  crop: Crop,
) -> Result<(i64, i64, u32, u32), PixelError> {
  let mut x = i64::from(crop.sx);
  let mut y = i64::from(crop.sy);
  let mut w = i64::from(crop.sw);
  let mut h = i64::from(crop.sh);
  if w < 0 {
    x += w;
    w = -w;
  }
  if h < 0 {
    y += h;
    h = -h;
  }
  if w == 0 || h == 0 {
    return Err(PixelError::Empty);
  }
  let Ok(width) = u32::try_from(w) else {
    return Err(PixelError::TooLarge);
  };
  let Ok(height) = u32::try_from(h) else {
    return Err(PixelError::TooLarge);
  };
  Ok((x, y, width, height))
}

pub(crate) fn output_size(
  crop_w: u32,
  crop_h: u32,
  resize_width: Option<u32>,
  resize_height: Option<u32>,
) -> Result<(u32, u32), PixelError> {
  let width = match (resize_width, resize_height) {
    (Some(width), _) => width,
    (None, Some(height)) => scale_ceil(crop_w, height, crop_h)?,
    (None, None) => crop_w,
  };
  let height = match (resize_width, resize_height) {
    (_, Some(height)) => height,
    (Some(width), None) => scale_ceil(crop_h, width, crop_w)?,
    (None, None) => crop_h,
  };
  if width == 0 || height == 0 {
    return Err(PixelError::Empty);
  }
  Ok((width, height))
}

fn scale_ceil(length: u32, numer: u32, denom: u32) -> Result<u32, PixelError> {
  if denom == 0 {
    return Err(PixelError::Empty);
  }
  let value = u64::from(length) * u64::from(numer);
  let rounded = value.div_ceil(u64::from(denom));
  u32::try_from(rounded).map_err(|_| PixelError::TooLarge)
}

fn nearest_index(dest: u32, dest_len: u32, src_len: u32) -> i64 {
  let pos = (f64::from(dest) + 0.5) * f64::from(src_len) / f64::from(dest_len);
  pos.floor() as i64
}

struct Triangle {
  origin_x: i64,
  origin_y: i64,
  crop_w: u32,
  crop_h: u32,
  dest_w: u32,
  dest_h: u32,
}

fn triangle_sample(
  raster: &Raster,
  window: &Triangle,
  x: u32,
  y: u32,
) -> [f32; 4] {
  let x_kernel = kernel_range(x, window.dest_w, window.crop_w);
  let y_kernel = kernel_range(y, window.dest_h, window.crop_h);
  // A crop of 2^31 resized to one pixel used to store one weight per tap.
  let span = x_kernel
    .1
    .saturating_sub(x_kernel.0)
    .max(y_kernel.1.saturating_sub(y_kernel.0));
  if span <= 4096 {
    return triangle_sample_table(raster, window, x, y);
  }
  triangle_sample_wide(raster, window, x_kernel, y_kernel)
}

fn triangle_sample_table(
  raster: &Raster,
  window: &Triangle,
  x: u32,
  y: u32,
) -> [f32; 4] {
  let xs = triangle_weights(x, window.dest_w, window.crop_w);
  let ys = triangle_weights(y, window.dest_h, window.crop_h);
  let mut acc = [0.0; 4];
  for (sy, wy) in &ys {
    for (sx, wx) in &xs {
      let weight = (wy * wx) as f32;
      let sample = raster.sample(window.origin_x + sx, window.origin_y + sy);
      for channel in 0..4 {
        acc[channel] += sample[channel] * weight;
      }
    }
  }
  acc
}

fn triangle_sample_wide(
  raster: &Raster,
  window: &Triangle,
  x_kernel: (i64, i64, f64, f64),
  y_kernel: (i64, i64, f64, f64),
) -> [f32; 4] {
  let (x0, x1, x_center, x_support) = x_kernel;
  let (y0, y1, y_center, y_support) = y_kernel;
  let sum_x = tent_sum(x0, x1, x_center, x_support);
  let sum_y = tent_sum(y0, y1, y_center, y_support);
  if sum_x == 0.0 || sum_y == 0.0 {
    return [0.0; 4];
  }
  // Taps outside the bitmap are 0 and stay in the tent sum.
  let sx0 = x0.max(-window.origin_x);
  let sx1 = x1.min(i64::from(raster.width) - 1 - window.origin_x);
  let sy0 = y0.max(-window.origin_y);
  let sy1 = y1.min(i64::from(raster.height) - 1 - window.origin_y);
  if sx0 > sx1 || sy0 > sy1 {
    return [0.0; 4];
  }
  let mut acc = [0.0; 4];
  for sy in sy0..=sy1 {
    let wy = tent_weight(sy, y_center, y_support) / sum_y;
    for sx in sx0..=sx1 {
      let wx = tent_weight(sx, x_center, x_support) / sum_x;
      let weight = (wy * wx) as f32;
      let sample = raster.sample(window.origin_x + sx, window.origin_y + sy);
      for channel in 0..4 {
        acc[channel] += sample[channel] * weight;
      }
    }
  }
  acc
}

/// Inclusive source indices whose tent weight is positive, plus the center
/// and support used to compute those weights.
fn kernel_range(
  dest: u32,
  dest_len: u32,
  src_len: u32,
) -> (i64, i64, f64, f64) {
  let scale = f64::from(src_len) / f64::from(dest_len);
  let support = scale.max(1.0);
  let center = (f64::from(dest) + 0.5) * scale - 0.5;
  let lo = (center - support).floor() as i64 + 1;
  let hi = (center + support).ceil() as i64 - 1;
  (lo, hi, center, support)
}

fn tent_weight(index: i64, center: f64, support: f64) -> f64 {
  let distance = (index as f64 - center).abs() / support;
  if distance < 1.0 { 1.0 - distance } else { 0.0 }
}

/// Sum of tent weights on `lo..=hi`. The terms are an arithmetic series on
/// each side of `center`.
fn tent_sum(lo: i64, hi: i64, center: f64, support: f64) -> f64 {
  if lo > hi {
    return 0.0;
  }
  let split = center.floor() as i64;
  let mut sum = 0.0;
  let left_end = split.min(hi);
  if lo <= left_end {
    let count = (left_end - lo + 1) as f64;
    let offset = support - center;
    sum += (index_sum(lo, left_end) + count * offset) / support;
  }
  let right_start = (split + 1).max(lo);
  if right_start <= hi {
    let count = (hi - right_start + 1) as f64;
    let offset = support + center;
    sum += (count * offset - index_sum(right_start, hi)) / support;
  }
  sum
}

fn index_sum(first: i64, last: i64) -> f64 {
  let count = (last - first + 1) as f64;
  count * (first as f64 + last as f64) * 0.5
}

fn triangle_weights(dest: u32, dest_len: u32, src_len: u32) -> Vec<(i64, f64)> {
  let scale = f64::from(src_len) / f64::from(dest_len);
  let support = scale.max(1.0);
  let center = (f64::from(dest) + 0.5) * scale - 0.5;
  let start = (center - support).floor() as i64;
  let end = (center + support).ceil() as i64;
  let mut weights = Vec::new();
  let mut sum = 0.0;
  for index in start..=end {
    let distance = (index as f64 - center).abs() / support;
    if distance < 1.0 {
      let weight = 1.0 - distance;
      weights.push((index, weight));
      sum += weight;
    }
  }
  if sum > 0.0 {
    for weight in &mut weights {
      weight.1 /= sum;
    }
  }
  weights
}

pub fn premultiply(raster: &mut Raster) {
  if raster.premultiplied {
    return;
  }
  map_alpha(raster, true);
  raster.premultiplied = true;
}

pub fn unpremultiply(raster: &mut Raster) {
  if !raster.premultiplied {
    return;
  }
  map_alpha(raster, false);
  raster.premultiplied = false;
}

fn map_alpha(raster: &mut Raster, multiply: bool) {
  if raster.format == SampleFormat::Unorm8 {
    let pixels = raster.width as usize * raster.height as usize;
    let len = pixels.saturating_mul(4);
    if raster.bytes.len() >= len {
      map_unorm8(&mut raster.bytes[..len], multiply);
    }
    return;
  }
  let count = raster.width as usize * raster.height as usize;
  for pixel in 0..count {
    let index = pixel * 4;
    let alpha = raster.channel(index + 3);
    for channel in 0..3 {
      let color = raster.channel(index + channel);
      let next = if multiply {
        color * alpha
      } else if alpha == 0.0 {
        0.0
      } else {
        color / alpha
      };
      raster.put_channel(index + channel, next);
    }
  }
}

/// Premultiplies tight RGBA8 in place.
pub fn premultiply_rgba8(pixels: &mut [u8]) {
  map_unorm8(pixels, true);
}

/// Undoes `premultiply_rgba8`. A pixel with alpha 0 becomes transparent black.
pub fn unpremultiply_rgba8(pixels: &mut [u8]) {
  map_unorm8(pixels, false);
}

/// Straight and premultiplied unorm8 match when alpha is 255, so those
/// pixels stay put. A video frame is opaque and is drawn on every refresh.
fn map_unorm8(bytes: &mut [u8], multiply: bool) {
  let mut index = 0;
  while index + 3 < bytes.len() {
    let alpha = bytes[index + 3];
    if alpha != 255 {
      if multiply {
        bytes[index] = premul_u8(bytes[index], alpha);
        bytes[index + 1] = premul_u8(bytes[index + 1], alpha);
        bytes[index + 2] = premul_u8(bytes[index + 2], alpha);
      } else {
        bytes[index] = unpremul_u8(bytes[index], alpha);
        bytes[index + 1] = unpremul_u8(bytes[index + 1], alpha);
        bytes[index + 2] = unpremul_u8(bytes[index + 2], alpha);
      }
    }
    index += 4;
  }
}

#[inline]
fn premul_u8(color: u8, alpha: u8) -> u8 {
  ((u16::from(color) * u16::from(alpha) + 127) / 255) as u8
}

#[inline]
fn unpremul_u8(color: u8, alpha: u8) -> u8 {
  if alpha == 0 {
    0
  } else {
    ((u16::from(color) * 255 + u16::from(alpha) / 2) / u16::from(alpha))
      .min(255) as u8
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn opaque_unorm8_premultiply_keeps_every_byte() {
    let pixels = [10u8, 20, 30, 255, 1, 2, 3, 255];
    let mut raster =
      Raster::from_rgba8(2, 1, ColorSpace::Srgb, &pixels).unwrap();
    premultiply(&mut raster);
    assert!(raster.premultiplied);
    assert_eq!(raster.bytes, pixels);
    unpremultiply(&mut raster);
    assert!(!raster.premultiplied);
    assert_eq!(raster.bytes, pixels);
  }

  #[test]
  fn partial_alpha_premultiply_rounds_like_the_byte_formula() {
    let mut raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[255, 128, 0, 128]).unwrap();
    premultiply(&mut raster);
    assert_eq!(raster.bytes[0], premul_u8(255, 128));
    assert_eq!(raster.bytes[1], premul_u8(128, 128));
    assert_eq!(raster.bytes[2], 0);
    assert_eq!(raster.bytes[3], 128);
    unpremultiply(&mut raster);
    assert_eq!(raster.bytes[0], 255);
    assert_eq!(raster.bytes[1], 128);
    assert_eq!(raster.bytes[2], 0);
    assert_eq!(raster.bytes[3], 128);
  }

  #[test]
  fn exif_orientation_6_rotates_clockwise() {
    let raster = Raster::from_rgba8(
      2,
      1,
      ColorSpace::Srgb,
      &[255, 0, 0, 255, 0, 255, 0, 255],
    )
    .unwrap();
    let turned = orient(raster, 6).unwrap();
    assert_eq!((turned.width, turned.height), (1, 2));
    assert_eq!(turned.pixel_u8(0, 0), [255, 0, 0, 255]);
    assert_eq!(turned.pixel_u8(0, 1), [0, 255, 0, 255]);
  }

  #[test]
  fn same_size_crop_resize_keeps_the_source_bytes() {
    let pixels = [1u8, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 128];
    let mut raster =
      Raster::from_rgba8(2, 2, ColorSpace::Srgb, &pixels).unwrap();
    raster.premultiplied = true;
    for quality in [ResizeQuality::Nearest, ResizeQuality::Triangle] {
      let copied = crop_resize(&raster, None, None, None, quality).unwrap();
      assert_eq!(copied.bytes, pixels);
      assert!(copied.premultiplied);
      assert_eq!((copied.width, copied.height), (2, 2));
      assert_eq!(copied.format, SampleFormat::Unorm8);
    }
    let scaled =
      crop_resize(&raster, None, Some(1), Some(1), ResizeQuality::Nearest)
        .unwrap();
    assert_eq!((scaled.width, scaled.height), (1, 1));
    assert_ne!(scaled.bytes, raster.bytes);
  }

  #[test]
  fn negative_crop_normalizes_and_pads_transparent() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[10, 20, 30, 255]).unwrap();
    for quality in [ResizeQuality::Nearest, ResizeQuality::Triangle] {
      let cropped = crop_resize(
        &raster,
        Some(Crop {
          sx: 1,
          sy: 1,
          sw: -2,
          sh: -2,
        }),
        None,
        None,
        quality,
      )
      .unwrap();
      assert_eq!((cropped.width, cropped.height), (2, 2));
      assert_eq!(cropped.pixel_u8(0, 0), [0, 0, 0, 0]);
      assert_eq!(cropped.pixel_u8(1, 1), [10, 20, 30, 255]);
    }
  }

  #[test]
  fn one_to_one_crop_copies_the_window_bytes() {
    let pixels = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let mut raster =
      Raster::from_rgba8(2, 2, ColorSpace::DisplayP3, &pixels).unwrap();
    raster.premultiplied = true;
    let column = Crop {
      sx: 1,
      sy: 0,
      sw: 1,
      sh: 2,
    };
    for quality in [ResizeQuality::Nearest, ResizeQuality::Triangle] {
      let cropped =
        crop_resize(&raster, Some(column), None, None, quality).unwrap();
      assert_eq!(cropped.bytes, [5, 6, 7, 8, 13, 14, 15, 16]);
      assert!(cropped.premultiplied);
      assert_eq!(cropped.color_space, ColorSpace::DisplayP3);
    }
    let row = crop_resize(
      &raster,
      Some(Crop {
        sx: 0,
        sy: 1,
        sw: 2,
        sh: 1,
      }),
      None,
      None,
      ResizeQuality::Triangle,
    )
    .unwrap();
    assert_eq!(row.bytes, [9, 10, 11, 12, 13, 14, 15, 16]);
    let padded = crop_resize(
      &raster,
      Some(Crop {
        sx: 1,
        sy: 0,
        sw: 2,
        sh: 1,
      }),
      None,
      None,
      ResizeQuality::Nearest,
    )
    .unwrap();
    assert_eq!(padded.bytes, [5, 6, 7, 8, 0, 0, 0, 0]);
    let outside = crop_resize(
      &raster,
      Some(Crop {
        sx: 10,
        sy: 10,
        sw: 2,
        sh: 2,
      }),
      None,
      None,
      ResizeQuality::Triangle,
    )
    .unwrap();
    assert_eq!(outside.bytes, [0; 16]);
    let nearest =
      crop_resize(&raster, None, Some(1), Some(1), ResizeQuality::Nearest)
        .unwrap();
    let triangle =
      crop_resize(&raster, None, Some(1), Some(1), ResizeQuality::Triangle)
        .unwrap();
    assert_ne!(nearest.bytes, triangle.bytes);
  }

  #[test]
  fn tent_sum_matches_the_weight_loop() {
    let cases = [(0u32, 1u32, 2u32), (0, 1, 64), (2, 5, 300), (1, 3, 2000)];
    for (dest, dest_len, src_len) in cases {
      let (lo, hi, center, support) = kernel_range(dest, dest_len, src_len);
      let mut naive = 0.0;
      if lo <= hi {
        for index in lo..=hi {
          naive += tent_weight(index, center, support);
        }
      }
      let closed = tent_sum(lo, hi, center, support);
      assert!(
        (naive - closed).abs() <= 1e-6 * naive.max(1.0),
        "dest {dest} {dest_len}x{src_len}: {naive} vs {closed}"
      );
      let weights = triangle_weights(dest, dest_len, src_len);
      assert_eq!(weights.len() as i64, (hi - lo + 1).max(0));
    }
  }

  #[test]
  fn wide_triangle_matches_the_table_on_a_small_crop() {
    let mut bytes = Vec::new();
    for y in 0..4u8 {
      for x in 0..4u8 {
        bytes.extend([x * 40, y * 40, 20, 255]);
      }
    }
    let raster = Raster::from_rgba8(4, 4, ColorSpace::Srgb, &bytes).unwrap();
    let window = Triangle {
      origin_x: -2,
      origin_y: 1,
      crop_w: 64,
      crop_h: 40,
      dest_w: 3,
      dest_h: 2,
    };
    for y in 0..window.dest_h {
      for x in 0..window.dest_w {
        let table = triangle_sample_table(&raster, &window, x, y);
        let wide = triangle_sample_wide(
          &raster,
          &window,
          kernel_range(x, window.dest_w, window.crop_w),
          kernel_range(y, window.dest_h, window.crop_h),
        );
        for channel in 0..4 {
          assert!(
            (table[channel] - wide[channel]).abs() < 1e-2,
            "pixel {x},{y} channel {channel}: {table:?} vs {wide:?}"
          );
        }
      }
    }
  }

  #[test]
  fn huge_crop_resized_to_one_pixel_stays_finite() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[255, 0, 0, 255]).unwrap();
    let resized = crop_resize(
      &raster,
      Some(Crop {
        sx: 0,
        sy: 0,
        sw: i32::MAX,
        sh: i32::MAX,
      }),
      Some(1),
      Some(1),
      ResizeQuality::Triangle,
    )
    .unwrap();
    assert_eq!((resized.width, resized.height), (1, 1));
    let pixel = resized.pixel_u8(0, 0);
    assert!(pixel.iter().all(|channel| *channel < 255));
    assert_eq!(pixel[1], 0);
    assert_eq!(pixel[2], 0);
  }

  #[test]
  fn quarter_turns_and_flips_permute_pixel_bytes() {
    // 1 2
    // 3 4
    let pixels = [
      1, 10, 100, 201, 2, 20, 110, 202, 3, 30, 120, 203, 4, 40, 130, 204,
    ];
    let mut raster =
      Raster::from_rgba8(2, 2, ColorSpace::DisplayP3, &pixels).unwrap();
    raster.premultiplied = true;
    let order = [
      (2u8, [2u8, 1, 4, 3]),
      (3, [4, 3, 2, 1]),
      (4, [3, 4, 1, 2]),
      (5, [1, 3, 2, 4]),
      (6, [3, 1, 4, 2]),
      (7, [4, 2, 3, 1]),
      (8, [2, 4, 1, 3]),
    ];
    for (orientation, ids) in order {
      let turned = orient(raster.clone(), orientation).unwrap();
      assert_eq!(turned.bytes, permute_pixels(&pixels, &ids), "{orientation}");
      assert!(turned.premultiplied);
      assert_eq!(turned.color_space, ColorSpace::DisplayP3);
      assert_eq!((turned.width, turned.height), (2, 2));
    }
    let display = [
      (0u16, true, 2u8),
      (90, false, 6),
      (90, true, 5),
      (180, false, 3),
      (180, true, 4),
      (270, false, 8),
      (270, true, 7),
    ];
    for (rotation, flip, orientation) in display {
      let turned = orient_display(&raster, rotation, flip).unwrap();
      let expected = orient(raster.clone(), orientation).unwrap();
      assert_eq!(turned.bytes, expected.bytes, "{rotation} {flip}");
      assert_eq!(
        (turned.width, turned.height),
        (expected.width, expected.height)
      );
    }
    let same = orient_display(&raster, 360, false).unwrap();
    assert_eq!(same.bytes, pixels);
  }

  #[test]
  fn flip_and_quarter_turn_keep_float16_bytes() {
    let mut raster =
      Raster::new(1, 2, ColorSpace::DisplayP3, SampleFormat::Float16).unwrap();
    // The first channel is a binary16 NaN payload. A float round trip would
    // not keep these bits.
    let pixels = [
      0x01, 0x7c, 0x00, 0x00, 0x00, 0x3c, 0x00, 0x3c, 0x22, 0x00, 0x44, 0x00,
      0x66, 0x00, 0x88, 0x00,
    ];
    raster.bytes.copy_from_slice(&pixels);
    raster.premultiplied = true;
    let flipped = orient(raster.clone(), 4).unwrap();
    assert_eq!(flipped.bytes[..8], pixels[8..]);
    assert_eq!(flipped.bytes[8..], pixels[..8]);
    assert!(flipped.premultiplied);
    assert_eq!(flipped.color_space, ColorSpace::DisplayP3);
    let turned = orient(raster, 6).unwrap();
    assert_eq!((turned.width, turned.height), (2, 1));
    assert_eq!(turned.bytes[..8], pixels[8..]);
    assert_eq!(turned.bytes[8..], pixels[..8]);
  }

  fn permute_pixels(pixels: &[u8], ids: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len());
    for id in ids {
      let start = (usize::from(*id) - 1) * 4;
      out.extend_from_slice(&pixels[start..start + 4]);
    }
    out
  }

  #[test]
  fn clockwise_rotation_then_horizontal_flip_matches_the_display() {
    // y y r r
    // b b g g
    let bytes = [
      255, 255, 0, 255, 255, 255, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 0, 0,
      255, 255, 0, 0, 255, 255, 0, 255, 0, 255, 0, 255, 0, 255,
    ];
    let raster = Raster::from_rgba8(4, 2, ColorSpace::Srgb, &bytes).unwrap();
    let turned = orient_display(&raster, 90, true).unwrap();
    assert_eq!((turned.width, turned.height), (2, 4));
    assert_eq!(turned.pixel_u8(0, 0), [255, 255, 0, 255]);
    assert_eq!(turned.pixel_u8(1, 0), [0, 0, 255, 255]);
    assert_eq!(turned.pixel_u8(0, 3), [255, 0, 0, 255]);
    assert_eq!(turned.pixel_u8(1, 3), [0, 255, 0, 255]);
  }

  #[test]
  fn convert_format_scales_unorm8_into_encoded_float16() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[5, 250, 128, 255]).unwrap();
    let converted = convert_format(raster, SampleFormat::Float16).unwrap();
    let sample = converted.sample(0, 0);
    assert!((sample[0] - 5.0 / 255.0).abs() < 1.0e-4);
    assert!((sample[1] - 250.0 / 255.0).abs() < 1.0e-4);
    assert!((sample[2] - 128.0 / 255.0).abs() < 1.0e-4);
    assert!((sample[3] - 1.0).abs() < 1.0e-4);
    let back = convert_format(converted, SampleFormat::Unorm8).unwrap();
    assert_eq!(back.pixel_u8(0, 0), [5, 250, 128, 255]);
  }

  #[test]
  fn resize_rejects_an_edge_past_the_limit() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[0, 0, 0, 255]).unwrap();
    let error = crop_resize(
      &raster,
      None,
      Some(yuzuko_window::MAX_IMAGE_EDGE + 1),
      Some(1),
      ResizeQuality::Nearest,
    );
    assert_eq!(error.err(), Some(PixelError::TooLarge));
  }
}

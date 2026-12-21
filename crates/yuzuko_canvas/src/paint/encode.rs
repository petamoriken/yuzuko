//! `convertToBlob` encoders. WebP is lossless VP8L.

use std::io::Write;

use yuzuko_image::ColorSpace;
use yuzuko_image::Raster;
use yuzuko_image::SampleFormat;
use yuzuko_image::convert_color_space;

pub fn encode(
  raster: &Raster,
  mime: &str,
  quality: f32,
) -> Result<Vec<u8>, String> {
  let mut raster = raster.clone();
  if raster.premultiplied {
    yuzuko_image::unpremultiply(&mut raster);
  }
  // PNG can carry Display P3. JPEG, WebP, and JPEG XL stay sRGB.
  let keep_p3 =
    mime == "image/png" && raster.color_space == ColorSpace::DisplayP3;
  if !keep_p3 {
    convert_color_space(&mut raster, ColorSpace::Srgb);
  }
  if raster.format != SampleFormat::Unorm8 {
    raster = quantize(raster);
  }
  match mime {
    "image/jpeg" => encode_jpeg(&raster, quality),
    "image/webp" => encode_webp(&raster),
    "image/jxl" => encode_jxl(&raster, quality),
    _ => encode_png(&raster),
  }
}

fn quantize(raster: Raster) -> Raster {
  let mut output = Raster::new(
    raster.width,
    raster.height,
    raster.color_space,
    SampleFormat::Unorm8,
  )
  .expect("quantize");
  for y in 0..raster.height {
    for x in 0..raster.width {
      let sample = raster.sample(i64::from(x), i64::from(y));
      output.write_sample(
        i64::from(x),
        i64::from(y),
        sample.map(|channel| channel.clamp(0.0, 1.0) * 255.0),
      );
    }
  }
  output
}

fn encode_png(raster: &Raster) -> Result<Vec<u8>, String> {
  let mut bytes = Vec::new();
  let mut encoder = png::Encoder::new(&mut bytes, raster.width, raster.height);
  encoder.set_color(png::ColorType::Rgba);
  encoder.set_depth(png::BitDepth::Eight);
  let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
  if raster.color_space == ColorSpace::DisplayP3 {
    // Primaries 12 and transfer 13 are Display P3, full range.
    writer
      .write_chunk(png::chunk::cICP, &[12, 13, 0, 1])
      .map_err(|error| error.to_string())?;
  }
  writer
    .write_image_data(&raster.bytes)
    .map_err(|error| error.to_string())?;
  drop(writer);
  Ok(bytes)
}

fn encode_jpeg(raster: &Raster, quality: f32) -> Result<Vec<u8>, String> {
  let mut rgb =
    Vec::with_capacity(raster.width as usize * raster.height as usize * 3);
  for pixel in raster.bytes.as_chunks::<4>().0 {
    let alpha = f32::from(pixel[3]) / 255.0;
    for channel in &pixel[..3] {
      let value = f32::from(*channel) * alpha + 255.0 * (1.0 - alpha);
      rgb.push(value.round().clamp(0.0, 255.0) as u8);
    }
  }
  let quality = (quality.clamp(0.0, 1.0) * 100.0).round() as u8;
  let quality = quality.max(1);
  let mut bytes = Vec::new();
  jpeg_encoder::Encoder::new(&mut bytes, quality)
    .encode(
      &rgb,
      u16::try_from(raster.width)
        .map_err(|_| "JPEG is too wide".to_string())?,
      u16::try_from(raster.height)
        .map_err(|_| "JPEG is too tall".to_string())?,
      jpeg_encoder::ColorType::Rgb,
    )
    .map_err(|error| error.to_string())?;
  Ok(bytes)
}

/// `quality` is the canvas range 0..=1. 1 is lossless. A lower value is
/// jxlite's near-lossless scale. Fully transparent pixels are stored with
/// RGB cleared. The encoder is pure Rust and does not link `libjxl`.
fn encode_jxl(raster: &Raster, quality: f32) -> Result<Vec<u8>, String> {
  let quality = (quality.clamp(0.0, 1.0) * 100.0).clamp(0.0, 100.0);
  let image = jxlite::Image::rgba8(&raster.bytes, raster.width, raster.height);
  let encoded = if quality >= 99.5 {
    image.encode()
  } else {
    image.quality(quality).encode()
  };
  encoded.map_err(|error| error.to_string())
}

fn encode_webp(raster: &Raster) -> Result<Vec<u8>, String> {
  let mut bytes = Vec::new();
  image_webp::WebPEncoder::new(&mut bytes)
    .encode(
      &raster.bytes,
      raster.width,
      raster.height,
      image_webp::ColorType::Rgba8,
    )
    .map_err(|error| error.to_string())?;
  let _ = Write::flush(&mut bytes);
  Ok(bytes)
}

#[cfg(test)]
mod tests {
  use super::encode;
  use yuzuko_image::ColorSpace;
  use yuzuko_image::Raster;
  use yuzuko_image::SampleFormat;
  use yuzuko_image::decode_image;

  #[test]
  fn display_p3_png_round_trips_samples() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::DisplayP3, &[102, 0, 0, 255])
        .unwrap();
    let bytes = encode(&raster, "image/png", 1.0).unwrap();
    let decoded = decode_image(&bytes, true).unwrap().raster;
    assert_eq!(decoded.color_space, ColorSpace::DisplayP3);
    assert_eq!(decoded.format, SampleFormat::Unorm8);
    assert_eq!(decoded.pixel_u8(0, 0), [102, 0, 0, 255]);
  }

  #[test]
  fn jpeg_xl_round_trips_an_opaque_pixel() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[17, 34, 51, 255]).unwrap();
    let bytes = encode(&raster, "image/jxl", 1.0).unwrap();
    assert!(
      bytes.starts_with(&[0xff, 0x0a])
        || bytes.windows(4).any(|w| w == b"jxl ")
    );
    let decoded = decode_image(&bytes, true).unwrap().raster;
    assert_eq!(decoded.color_space, ColorSpace::Srgb);
    assert_eq!(decoded.pixel_u8(0, 0), [17, 34, 51, 255]);
  }

  #[test]
  fn jpeg_xl_clears_rgb_under_a_transparent_pixel() {
    let raster =
      Raster::from_rgba8(1, 1, ColorSpace::Srgb, &[17, 34, 51, 0]).unwrap();
    let bytes = encode(&raster, "image/jxl", 1.0).unwrap();
    let decoded = decode_image(&bytes, true).unwrap().raster;
    assert_eq!(decoded.pixel_u8(0, 0), [0, 0, 0, 0]);
  }
}

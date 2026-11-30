//! Image decoders, `ImageData`, `ImageBitmap`, and `createImageBitmap`.

pub mod av1;
mod bitmap;
mod clone;
mod create;
mod data;
mod frame;
mod raster;
mod vector;

use std::sync::Once;

pub use bitmap::ImageBitmap;
pub use clone::{read_raster, write_raster};
pub use data::ImageData;
pub use frame::{FramePixels, frame_pixels, install_frame_lookup};
pub use raster::color::{convert, convert_encoded};
pub use raster::decode::{
  DecodeError as ImageDecodeError, ImageFrame, ImageFrames,
  decode as decode_image, decode_frames,
};
pub use raster::{
  ColorSpace, PixelError, Raster, ResizeQuality, SampleFormat, convert_format,
  crop_resize, orient, orient_display, premultiply, unpremultiply,
  within_limits,
};
pub use vector::{
  SvgDecodeError, VectorBrush, VectorClip, VectorExtend, VectorItem,
  VectorPicture, VectorRule, VectorStop, VectorStroke, install_svg_hooks,
  looks_like_svg,
};

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    clone::register();
    yuzuko_core::add_extension(&install);
  });
}

fn install(scope: &mut v8::PinScope) {
  data::ImageData::install(scope);
  bitmap::ImageBitmap::install(scope);
  create::install(scope);
}

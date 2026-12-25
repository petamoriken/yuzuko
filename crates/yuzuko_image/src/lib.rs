//! Image decoders, `ImageData`, `ImageBitmap`, and `createImageBitmap`.

mod bitmap;
mod clone;
mod create_image_bitmap;
mod data;
mod frame_lookup;
mod raster;
pub mod rav1d;
mod vector;
mod yuv;

use std::sync::Once;

pub use bitmap::ImageBitmap;
pub use clone::{read_raster, write_raster};
pub use create_image_bitmap::pixel_message;
pub use data::ImageData;
pub use frame_lookup::{FramePixels, frame_pixels, install_frame_lookup};
pub use raster::color::{convert_color_space, convert_encoded, convert_rgba8};
pub use raster::decode::{
  DecodeError as ImageDecodeError, ImageFrame, ImageFrames,
  decode as decode_image, decode_frames,
};
pub use raster::{
  ColorSpace, PixelError, Raster, ResizeQuality, SampleFormat, convert_format,
  crop_resize, orient, orient_display, premultiply, premultiply_rgba8,
  unpremultiply, unpremultiply_rgba8, within_limits,
};
pub use vector::{
  SvgDecodeError, VectorBrush, VectorClip, VectorExtend, VectorItem,
  VectorPicture, VectorRule, VectorStop, VectorStroke, install_svg_hooks,
  item_clips, looks_like_svg,
};
pub use yuv::{Matrix, Yuv, yuv_to_rgb};

pub fn register() {
  static ONCE: Once = Once::new();
  ONCE.call_once(|| {
    clone::register();
    yuzuko_core::add_extension(&install);
  });
}

fn install(scope: &mut v8::PinScope) {
  yuzuko_core::brand::register::<data::ImageData>("ImageData");
  yuzuko_core::brand::register::<bitmap::ImageBitmap>("ImageBitmap");
  data::ImageData::install(scope);
  bitmap::ImageBitmap::install(scope);
  create_image_bitmap::install(scope);
}

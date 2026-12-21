//! libva 2.20 picture parameters. Layout is checked against clang.

mod av1;
mod h264;
mod image;
mod vp9;

pub use av1::*;
pub use h264::*;
pub use image::*;
pub use vp9::*;

#[cfg(test)]
mod tests {
  use std::mem::{offset_of, size_of};

  use super::{
    VaDecPictureParameterBufferAV1, VaDecPictureParameterBufferVP9,
    VaFilmGrainStructAV1, VaImage, VaImageFormat, VaIqMatrixBufferH264,
    VaPictureH264, VaPictureParameterBufferH264, VaSegmentParameterVP9,
    VaSegmentationStructAV1, VaSliceParameterBufferAV1,
    VaSliceParameterBufferH264, VaSliceParameterBufferVP9,
    VaWarpedMotionParamsAV1,
  };

  #[test]
  fn layouts_match_libva_2_20() {
    assert_eq!(size_of::<VaPictureH264>(), 36);
    assert_eq!(size_of::<VaPictureParameterBufferH264>(), 672);
    assert_eq!(offset_of!(VaPictureParameterBufferH264, seq_fields), 620);
    assert_eq!(offset_of!(VaPictureParameterBufferH264, pic_fields), 632);
    assert_eq!(offset_of!(VaPictureParameterBufferH264, frame_num), 636);
    assert_eq!(offset_of!(VaPictureParameterBufferH264, reserved), 640);
    assert_eq!(size_of::<VaIqMatrixBufferH264>(), 240);
    assert_eq!(size_of::<VaSliceParameterBufferH264>(), 3128);
    assert_eq!(offset_of!(VaSliceParameterBufferH264, ref_pic_list0), 28);
    assert_eq!(
      offset_of!(VaSliceParameterBufferH264, luma_log2_weight_denom),
      2332
    );
    assert_eq!(offset_of!(VaSliceParameterBufferH264, luma_weight_l0), 2336);
    assert_eq!(
      offset_of!(VaSliceParameterBufferH264, chroma_weight_l0_flag),
      2464
    );
    assert_eq!(
      offset_of!(VaSliceParameterBufferH264, chroma_weight_l0),
      2466
    );
    assert_eq!(offset_of!(VaSliceParameterBufferH264, reserved), 3112);
    assert_eq!(size_of::<VaImageFormat>(), 48);
    assert_eq!(size_of::<VaImage>(), 120);

    assert_eq!(size_of::<VaSegmentationStructAV1>(), 156);
    assert_eq!(offset_of!(VaSegmentationStructAV1, feature_data), 4);
    assert_eq!(offset_of!(VaSegmentationStructAV1, feature_mask), 132);
    assert_eq!(offset_of!(VaSegmentationStructAV1, va_reserved), 140);
    assert_eq!(size_of::<VaFilmGrainStructAV1>(), 176);
    assert_eq!(offset_of!(VaFilmGrainStructAV1, cb_offset), 154);
    assert_eq!(offset_of!(VaFilmGrainStructAV1, va_reserved), 160);
    assert_eq!(size_of::<VaWarpedMotionParamsAV1>(), 56);
    assert_eq!(offset_of!(VaWarpedMotionParamsAV1, invalid), 36);
    assert_eq!(offset_of!(VaWarpedMotionParamsAV1, va_reserved), 40);
    assert_eq!(size_of::<VaDecPictureParameterBufferAV1>(), 1160);
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, anchor_frames_list),
      24
    );
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, frame_width_minus1),
      32
    );
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, ref_frame_map),
      40
    );
    assert_eq!(offset_of!(VaDecPictureParameterBufferAV1, seg_info), 84);
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, film_grain_info),
      240
    );
    assert_eq!(offset_of!(VaDecPictureParameterBufferAV1, tile_cols), 416);
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, width_in_sbs_minus_1),
      418
    );
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, pic_info_fields),
      676
    );
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, qmatrix_fields),
      704
    );
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, mode_control_fields),
      708
    );
    assert_eq!(offset_of!(VaDecPictureParameterBufferAV1, wm), 732);
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferAV1, va_reserved),
      1124
    );
    assert_eq!(size_of::<VaSliceParameterBufferAV1>(), 40);
    assert_eq!(
      offset_of!(VaSliceParameterBufferAV1, tile_idx_in_tile_list),
      22
    );

    assert_eq!(size_of::<VaDecPictureParameterBufferVP9>(), 92);
    assert_eq!(offset_of!(VaDecPictureParameterBufferVP9, pic_fields), 36);
    assert_eq!(
      offset_of!(VaDecPictureParameterBufferVP9, first_partition_size),
      46
    );
    assert_eq!(offset_of!(VaDecPictureParameterBufferVP9, profile), 58);
    assert_eq!(offset_of!(VaDecPictureParameterBufferVP9, va_reserved), 60);
    assert_eq!(size_of::<VaSegmentParameterVP9>(), 36);
    assert_eq!(offset_of!(VaSegmentParameterVP9, filter_level), 2);
    assert_eq!(offset_of!(VaSegmentParameterVP9, luma_ac_quant_scale), 10);
    assert_eq!(offset_of!(VaSegmentParameterVP9, va_reserved), 20);
    assert_eq!(size_of::<VaSliceParameterBufferVP9>(), 316);
    assert_eq!(offset_of!(VaSliceParameterBufferVP9, seg_param), 12);
    assert_eq!(offset_of!(VaSliceParameterBufferVP9, va_reserved), 300);
  }
}

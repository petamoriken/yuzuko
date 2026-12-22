//! Khronos WebGL conformance slice.
//!
//! `tests/webgl/suite` is the upstream `sdk/tests` pin. This cargo test
//! builds a test-only canvas page and runs each enrolled HTML file with
//! `yuzuko run`. There is no `yuzuko` subcommand for the suite.
//!
//! `tests/webgl/expectations/<category>.json` uses the WebGPU CTS leaf
//! schema: `true`, `false`, or `{"ignore": ...}`. The file name is the
//! directory before the first slash, so `conformance/` lands in
//! `conformance.json` and `conformance2/` lands in `conformance2.json`.
//! `YUZUKO_WEBGL_CTS_UPDATE=1` rewrites the category files that ran.
//! `YUZUKO_WEBGL_CTS_FILTER` runs paths that contain the filter. A filter
//! that ends with `/` runs every HTML file under that `sdk/tests` directory.
//! A filtered update keeps keys that did not run.
//! `YUZUKO_WEBGL_CTS_NO_IGNORE=1` runs ignored files.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use serde_json::json;

const MARKER: &str = "YUZUKO_WEBGL_CTS ";

/// `makeImageFromCanvas` builds the image a page shows beside a result. It
/// reads `toDataURL`, which an `OffscreenCanvas` does not have, so a shader
/// test that renders stopped after its first draw. Results are read with
/// `readPixels`, so the shown image is an empty `img`.
const IMAGE_FROM_CANVAS: &str = "WebGLTestUtils.makeImageFromCanvas = \
function (canvas, onload) { \
return WebGLTestUtils.makeImage(undefined, onload); };";

/// Paths under `sdk/tests` that pass on this runtime.
const ENROLLED: &[&str] = &[
  "conformance/attribs/gl-bindAttribLocation-aliasing.html",
  "conformance/attribs/gl-bindAttribLocation-nonexistent-attribute.html",
  "conformance/attribs/gl-bindAttribLocation-repeated.html",
  "conformance/attribs/gl-disabled-vertex-attrib-update.html",
  "conformance/attribs/gl-disabled-vertex-attrib.html",
  "conformance/attribs/gl-vertex-attrib-context-switch.html",
  "conformance/attribs/gl-vertex-attrib-render.html",
  "conformance/attribs/gl-vertex-attrib-unconsumed-out-of-bounds.html",
  "conformance/attribs/gl-vertex-attrib-zero-issues.html",
  "conformance/attribs/gl-vertex-attrib.html",
  "conformance/attribs/gl-vertexattribpointer-offsets.html",
  "conformance/attribs/gl-vertexattribpointer.html",
  "conformance/buffers/buffer-bind-test.html",
  "conformance/buffers/buffer-data-array-buffer-delete.html",
  "conformance/buffers/buffer-data-dynamic-delay.html",
  "conformance/buffers/buffer-uninitialized.html",
  "conformance/buffers/element-array-buffer-delete-recreate.html",
  "conformance/buffers/index-validation-copies-indices.html",
  "conformance/buffers/index-validation-crash-with-buffer-sub-data.html",
  "conformance/buffers/index-validation-large-buffer.html",
  "conformance/buffers/index-validation-verifies-too-many-indices.html",
  "conformance/buffers/index-validation-with-resized-buffer.html",
  "conformance/buffers/vertex-buffer-updated-after-draw.html",
  "conformance/extensions/ext-blend-minmax.html",
  "conformance/extensions/ext-clip-control.html",
  "conformance/extensions/ext-depth-clamp.html",
  "conformance/extensions/ext-disjoint-timer-query.html",
  "conformance/extensions/ext-frag-depth.html",
  "conformance/extensions/ext-polygon-offset-clamp.html",
  "conformance/extensions/ext-shader-texture-lod.html",
  "conformance/extensions/ext-texture-filter-anisotropic.html",
  "conformance/extensions/ext-texture-mirror-clamp-to-edge.html",
  "conformance/extensions/oes-element-index-uint.html",
  "conformance/extensions/oes-fbo-render-mipmap.html",
  "conformance/extensions/oes-standard-derivatives.html",
  "conformance/extensions/oes-vertex-array-object-bufferData.html",
  "conformance/extensions/oes-vertex-array-object.html",
  "conformance/extensions/webgl-blend-func-extended.html",
  "conformance/extensions/webgl-compressed-texture-etc1.html",
  "conformance/extensions/webgl-compressed-texture-pvrtc.html",
  "conformance/extensions/webgl-compressed-texture-size-limit.html",
  "conformance/extensions/webgl-debug-renderer-info.html",
  "conformance/extensions/webgl-debug-shaders.html",
  "conformance/extensions/webgl-draw-buffers-broadcast-return.html",
  "conformance/extensions/webgl-draw-buffers-framebuffer-unsupported.html",
  "conformance/extensions/webgl-draw-buffers-max-draw-buffers.html",
  "conformance/extensions/webgl-polygon-mode.html",
  "conformance/glsl/bugs/angle-ambiguous-function-call.html",
  "conformance/glsl/bugs/assign-to-swizzled-twice-in-function.html",
  "conformance/glsl/bugs/compare-loop-index-to-uniform.html",
  "conformance/glsl/bugs/compound-assignment-type-combination.html",
  "conformance/glsl/bugs/constant-precision-qualifier.html",
  "conformance/glsl/bugs/essl3-shaders-with-webgl1.html",
  "conformance/glsl/bugs/floored-division-accuracy.html",
  "conformance/glsl/bugs/gl-fragcoord-multisampling-bug.html",
  "conformance/glsl/bugs/if-return-and-elseif.html",
  "conformance/glsl/bugs/in-parameter-passed-as-inout-argument-and-global.html",
  "conformance/glsl/bugs/init-array-with-loop.html",
  "conformance/glsl/bugs/logic-inside-block-without-braces.html",
  "conformance/glsl/bugs/long-expressions-should-not-crash.html",
  "conformance/glsl/bugs/modulo-arithmetic-accuracy.html",
  "conformance/glsl/bugs/nested-functions-should-not-crash.html",
  "conformance/glsl/bugs/nested-sequence-operator.html",
  "conformance/glsl/bugs/pow-with-constant-exponent-should-not-crash.html",
  "conformance/glsl/bugs/sampler-array-using-loop-index.html",
  "conformance/glsl/bugs/sequence-operator-evaluation-order.html",
  "conformance/glsl/bugs/struct-constructor-highp-bug.html",
  "conformance/glsl/bugs/unary-minus-operator-float-bug.html",
  "conformance/glsl/bugs/vector-scalar-arithmetic-inside-loop-complex.html",
  "conformance/glsl/bugs/vector-scalar-arithmetic-inside-loop.html",
  "conformance/glsl/constructors/glsl-construct-bvec2.html",
  "conformance/glsl/constructors/glsl-construct-bvec3.html",
  "conformance/glsl/constructors/glsl-construct-bvec4.html",
  "conformance/glsl/constructors/glsl-construct-ivec2.html",
  "conformance/glsl/constructors/glsl-construct-ivec3.html",
  "conformance/glsl/constructors/glsl-construct-ivec4.html",
  "conformance/glsl/constructors/glsl-construct-mat2.html",
  "conformance/glsl/constructors/glsl-construct-mat3.html",
  "conformance/glsl/constructors/glsl-construct-mat4.html",
  "conformance/glsl/constructors/glsl-construct-vec-mat-index.html",
  "conformance/glsl/constructors/glsl-construct-vec2.html",
  "conformance/glsl/constructors/glsl-construct-vec3.html",
  "conformance/glsl/constructors/glsl-construct-vec4.html",
  "conformance/glsl/functions/glsl-function-abs.html",
  "conformance/glsl/functions/glsl-function-acos.html",
  "conformance/glsl/functions/glsl-function-asin.html",
  "conformance/glsl/functions/glsl-function-atan-xy.html",
  "conformance/glsl/functions/glsl-function-atan.html",
  "conformance/glsl/functions/glsl-function-ceil.html",
  "conformance/glsl/functions/glsl-function-clamp-float.html",
  "conformance/glsl/functions/glsl-function-clamp-gentype.html",
  "conformance/glsl/functions/glsl-function-cos.html",
  "conformance/glsl/functions/glsl-function-cross.html",
  "conformance/glsl/functions/glsl-function-distance.html",
  "conformance/glsl/functions/glsl-function-dot.html",
  "conformance/glsl/functions/glsl-function-faceforward.html",
  "conformance/glsl/functions/glsl-function-floor.html",
  "conformance/glsl/functions/glsl-function-fract.html",
  "conformance/glsl/functions/glsl-function-length.html",
  "conformance/glsl/functions/glsl-function-max-float.html",
  "conformance/glsl/functions/glsl-function-max-gentype.html",
  "conformance/glsl/functions/glsl-function-min-float.html",
  "conformance/glsl/functions/glsl-function-min-gentype.html",
  "conformance/glsl/functions/glsl-function-mix-float.html",
  "conformance/glsl/functions/glsl-function-mix-gentype.html",
  "conformance/glsl/functions/glsl-function-mod-float.html",
  "conformance/glsl/functions/glsl-function-mod-gentype.html",
  "conformance/glsl/functions/glsl-function-normalize.html",
  "conformance/glsl/functions/glsl-function-reflect.html",
  "conformance/glsl/functions/glsl-function-sign.html",
  "conformance/glsl/functions/glsl-function-sin.html",
  "conformance/glsl/functions/glsl-function-smoothstep-float.html",
  "conformance/glsl/functions/glsl-function-smoothstep-gentype.html",
  "conformance/glsl/functions/glsl-function-step-float.html",
  "conformance/glsl/functions/glsl-function-step-gentype.html",
  "conformance/glsl/functions/glsl-function.html",
  "conformance/glsl/implicit/add_int_float.vert.html",
  "conformance/glsl/implicit/add_int_mat2.vert.html",
  "conformance/glsl/implicit/add_int_mat3.vert.html",
  "conformance/glsl/implicit/add_int_mat4.vert.html",
  "conformance/glsl/implicit/add_int_vec2.vert.html",
  "conformance/glsl/implicit/add_int_vec3.vert.html",
  "conformance/glsl/implicit/add_int_vec4.vert.html",
  "conformance/glsl/implicit/add_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/add_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/add_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/assign_int_to_float.vert.html",
  "conformance/glsl/implicit/assign_ivec2_to_vec2.vert.html",
  "conformance/glsl/implicit/assign_ivec3_to_vec3.vert.html",
  "conformance/glsl/implicit/assign_ivec4_to_vec4.vert.html",
  "conformance/glsl/implicit/construct_struct.vert.html",
  "conformance/glsl/implicit/divide_int_float.vert.html",
  "conformance/glsl/implicit/divide_int_mat2.vert.html",
  "conformance/glsl/implicit/divide_int_mat3.vert.html",
  "conformance/glsl/implicit/divide_int_mat4.vert.html",
  "conformance/glsl/implicit/divide_int_vec2.vert.html",
  "conformance/glsl/implicit/divide_int_vec3.vert.html",
  "conformance/glsl/implicit/divide_int_vec4.vert.html",
  "conformance/glsl/implicit/divide_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/divide_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/divide_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/equal_int_float.vert.html",
  "conformance/glsl/implicit/equal_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/equal_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/equal_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/function_int_float.vert.html",
  "conformance/glsl/implicit/function_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/function_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/function_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/greater_than.vert.html",
  "conformance/glsl/implicit/greater_than_equal.vert.html",
  "conformance/glsl/implicit/less_than.vert.html",
  "conformance/glsl/implicit/less_than_equal.vert.html",
  "conformance/glsl/implicit/multiply_int_float.vert.html",
  "conformance/glsl/implicit/multiply_int_mat2.vert.html",
  "conformance/glsl/implicit/multiply_int_mat3.vert.html",
  "conformance/glsl/implicit/multiply_int_mat4.vert.html",
  "conformance/glsl/implicit/multiply_int_vec2.vert.html",
  "conformance/glsl/implicit/multiply_int_vec3.vert.html",
  "conformance/glsl/implicit/multiply_int_vec4.vert.html",
  "conformance/glsl/implicit/multiply_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/multiply_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/multiply_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/not_equal_int_float.vert.html",
  "conformance/glsl/implicit/not_equal_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/not_equal_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/not_equal_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/subtract_int_float.vert.html",
  "conformance/glsl/implicit/subtract_int_mat2.vert.html",
  "conformance/glsl/implicit/subtract_int_mat3.vert.html",
  "conformance/glsl/implicit/subtract_int_mat4.vert.html",
  "conformance/glsl/implicit/subtract_int_vec2.vert.html",
  "conformance/glsl/implicit/subtract_int_vec3.vert.html",
  "conformance/glsl/implicit/subtract_int_vec4.vert.html",
  "conformance/glsl/implicit/subtract_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/subtract_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/subtract_ivec4_vec4.vert.html",
  "conformance/glsl/implicit/ternary_int_float.vert.html",
  "conformance/glsl/implicit/ternary_ivec2_vec2.vert.html",
  "conformance/glsl/implicit/ternary_ivec3_vec3.vert.html",
  "conformance/glsl/implicit/ternary_ivec4_vec4.vert.html",
  "conformance/glsl/literals/float_literal.vert.html",
  "conformance/glsl/literals/literal_precision.html",
  "conformance/glsl/matrices/glsl-mat3-construction.html",
  "conformance/glsl/matrices/glsl-mat4-to-mat3.html",
  "conformance/glsl/matrices/matrix-compound-multiply.html",
  "conformance/glsl/misc/const-variable-initialization.html",
  "conformance/glsl/misc/empty_main.vert.html",
  "conformance/glsl/misc/expression-list-in-declarator-initializer.html",
  "conformance/glsl/misc/fragcolor-fragdata-invariant.html",
  "conformance/glsl/misc/global-variable-init.html",
  "conformance/glsl/misc/non-ascii-comments.vert.html",
  "conformance/glsl/misc/non-ascii.vert.html",
  "conformance/glsl/misc/shader-uniform-packing-restrictions.html",
  "conformance/glsl/misc/shader-with-comma-assignment.html",
  "conformance/glsl/misc/shader-with-comma-conditional-assignment.html",
  "conformance/glsl/misc/shader-with-global-variable-precision-mismatch.html",
  "conformance/glsl/misc/shader-with-illegal-default-precision.frag.html",
  "conformance/glsl/misc/shader-with-illegal-default-precision.vert.html",
  "conformance/glsl/misc/shader-with-non-reserved-words-2-of-8.html",
  "conformance/glsl/misc/shader-with-non-reserved-words-4-of-8.html",
  "conformance/glsl/misc/shader-with-non-reserved-words-8-of-8.html",
  "conformance/glsl/misc/shaders-with-mis-matching-varyings.html",
  "conformance/glsl/misc/shaders-with-missing-varyings.html",
  "conformance/glsl/misc/shaders-with-uniform-structs.html",
  "conformance/glsl/misc/struct-as-inout-parameter.html",
  "conformance/glsl/misc/struct-as-out-parameter.html",
  "conformance/glsl/misc/struct-assign.html",
  "conformance/glsl/misc/struct-equals.html",
  "conformance/glsl/misc/struct-mixed-array-declarators.html",
  "conformance/glsl/misc/struct-nesting-exceeds-maximum.html",
  "conformance/glsl/misc/struct-nesting-of-variable-names.html",
  "conformance/glsl/misc/struct-nesting-under-maximum.html",
  "conformance/glsl/misc/struct-specifiers-in-uniforms.html",
  "conformance/glsl/misc/struct-unary-operators.html",
  "conformance/glsl/misc/ternary-operator-on-arrays.html",
  "conformance/glsl/misc/ternary-operators-in-global-initializers.html",
  "conformance/glsl/misc/ternary-operators-in-initializers.html",
  "conformance/glsl/preprocessor/comments.html",
  "conformance/glsl/preprocessor/macro-expansion-tricky.html",
  "conformance/glsl/reserved/_webgl_field.vert.html",
  "conformance/glsl/reserved/_webgl_function.vert.html",
  "conformance/glsl/reserved/_webgl_struct.vert.html",
  "conformance/glsl/reserved/_webgl_variable.vert.html",
  "conformance/glsl/reserved/webgl_field.vert.html",
  "conformance/glsl/reserved/webgl_function.vert.html",
  "conformance/glsl/reserved/webgl_struct.vert.html",
  "conformance/glsl/reserved/webgl_variable.vert.html",
  "conformance/glsl/variables/gl-fragdata-and-fragcolor.html",
  "conformance/glsl/variables/gl-frontfacing.html",
  "conformance/glsl/variables/gl-pointcoord.html",
  "conformance/limits/gl-min-attribs.html",
  "conformance/misc/boolean-argument-conversion.html",
  "conformance/misc/delayed-drawing.html",
  "conformance/misc/error-reporting.html",
  "conformance/misc/expando-loss.html",
  "conformance/misc/functions-returning-strings.html",
  "conformance/misc/hint.html",
  "conformance/misc/instanceof-test.html",
  "conformance/ogles/GL/abs/abs_001_to_006.html",
  "conformance/ogles/GL/acos/acos_001_to_006.html",
  "conformance/ogles/GL/all/all_001_to_004.html",
  "conformance/ogles/GL/any/any_001_to_004.html",
  "conformance/ogles/GL/array/array_001_to_006.html",
  "conformance/ogles/GL/asin/asin_001_to_006.html",
  "conformance/ogles/GL/atan/atan_001_to_008.html",
  "conformance/ogles/GL/atan/atan_009_to_012.html",
  "conformance/ogles/GL/biConstants/biConstants_001_to_008.html",
  "conformance/ogles/GL/biConstants/biConstants_009_to_016.html",
  "conformance/ogles/GL/biuDepthRange/biuDepthRange_001_to_002.html",
  "conformance/ogles/GL/build/build_001_to_008.html",
  "conformance/ogles/GL/build/build_009_to_016.html",
  "conformance/ogles/GL/build/build_033_to_040.html",
  "conformance/ogles/GL/build/build_041_to_048.html",
  "conformance/ogles/GL/build/build_129_to_136.html",
  "conformance/ogles/GL/ceil/ceil_001_to_006.html",
  "conformance/ogles/GL/clamp/clamp_001_to_006.html",
  "conformance/ogles/GL/control_flow/control_flow_001_to_008.html",
  "conformance/ogles/GL/control_flow/control_flow_009_to_010.html",
  "conformance/ogles/GL/cos/cos_001_to_006.html",
  "conformance/ogles/GL/cross/cross_001_to_002.html",
  "conformance/ogles/GL/default/default_001_to_001.html",
  "conformance/ogles/GL/degrees/degrees_001_to_006.html",
  "conformance/ogles/GL/discard/discard_001_to_002.html",
  "conformance/ogles/GL/distance/distance_001_to_006.html",
  "conformance/ogles/GL/dot/dot_001_to_006.html",
  "conformance/ogles/GL/equal/equal_001_to_008.html",
  "conformance/ogles/GL/equal/equal_009_to_012.html",
  "conformance/ogles/GL/exp/exp_001_to_008.html",
  "conformance/ogles/GL/exp/exp_009_to_012.html",
  "conformance/ogles/GL/exp2/exp2_001_to_008.html",
  "conformance/ogles/GL/exp2/exp2_009_to_012.html",
  "conformance/ogles/GL/faceforward/faceforward_001_to_006.html",
  "conformance/ogles/GL/floor/floor_001_to_006.html",
  "conformance/ogles/GL/fract/fract_001_to_006.html",
  "conformance/ogles/GL/functions/functions_001_to_008.html",
  "conformance/ogles/GL/functions/functions_009_to_016.html",
  "conformance/ogles/GL/functions/functions_017_to_024.html",
  "conformance/ogles/GL/functions/functions_025_to_032.html",
  "conformance/ogles/GL/functions/functions_033_to_040.html",
  "conformance/ogles/GL/functions/functions_041_to_048.html",
  "conformance/ogles/GL/functions/functions_049_to_056.html",
  "conformance/ogles/GL/functions/functions_057_to_064.html",
  "conformance/ogles/GL/functions/functions_065_to_072.html",
  "conformance/ogles/GL/functions/functions_073_to_080.html",
  "conformance/ogles/GL/functions/functions_081_to_088.html",
  "conformance/ogles/GL/functions/functions_089_to_096.html",
  "conformance/ogles/GL/functions/functions_097_to_104.html",
  "conformance/ogles/GL/functions/functions_105_to_112.html",
  "conformance/ogles/GL/functions/functions_113_to_120.html",
  "conformance/ogles/GL/functions/functions_121_to_126.html",
  "conformance/ogles/GL/gl_FragCoord/gl_FragCoord_001_to_003.html",
  "conformance/ogles/GL/gl_FrontFacing/gl_FrontFacing_001_to_001.html",
  "conformance/ogles/GL/greaterThan/greaterThan_001_to_008.html",
  "conformance/ogles/GL/greaterThanEqual/greaterThanEqual_001_to_008.html",
  "conformance/ogles/GL/inversesqrt/inversesqrt_001_to_006.html",
  "conformance/ogles/GL/length/length_001_to_006.html",
  "conformance/ogles/GL/lessThan/lessThan_001_to_008.html",
  "conformance/ogles/GL/lessThanEqual/lessThanEqual_001_to_008.html",
  "conformance/ogles/GL/log/log_001_to_008.html",
  "conformance/ogles/GL/log/log_009_to_012.html",
  "conformance/ogles/GL/log2/log2_001_to_008.html",
  "conformance/ogles/GL/log2/log2_009_to_012.html",
  "conformance/ogles/GL/mat/mat_001_to_008.html",
  "conformance/ogles/GL/mat/mat_009_to_016.html",
  "conformance/ogles/GL/mat/mat_017_to_024.html",
  "conformance/ogles/GL/mat/mat_025_to_032.html",
  "conformance/ogles/GL/mat/mat_033_to_040.html",
  "conformance/ogles/GL/mat/mat_041_to_046.html",
  "conformance/ogles/GL/mat3/mat3_001_to_006.html",
  "conformance/ogles/GL/matrixCompMult/matrixCompMult_001_to_004.html",
  "conformance/ogles/GL/max/max_001_to_006.html",
  "conformance/ogles/GL/min/min_001_to_006.html",
  "conformance/ogles/GL/mix/mix_001_to_006.html",
  "conformance/ogles/GL/mod/mod_001_to_008.html",
  "conformance/ogles/GL/normalize/normalize_001_to_006.html",
  "conformance/ogles/GL/not/not_001_to_004.html",
  "conformance/ogles/GL/notEqual/notEqual_001_to_008.html",
  "conformance/ogles/GL/notEqual/notEqual_009_to_012.html",
  "conformance/ogles/GL/operators/operators_001_to_008.html",
  "conformance/ogles/GL/operators/operators_009_to_016.html",
  "conformance/ogles/GL/operators/operators_017_to_024.html",
  "conformance/ogles/GL/operators/operators_025_to_026.html",
  "conformance/ogles/GL/pow/pow_001_to_008.html",
  "conformance/ogles/GL/pow/pow_009_to_016.html",
  "conformance/ogles/GL/pow/pow_017_to_024.html",
  "conformance/ogles/GL/radians/radians_001_to_006.html",
  "conformance/ogles/GL/reflect/reflect_001_to_006.html",
  "conformance/ogles/GL/refract/refract_001_to_006.html",
  "conformance/ogles/GL/sign/sign_001_to_006.html",
  "conformance/ogles/GL/sin/sin_001_to_006.html",
  "conformance/ogles/GL/smoothstep/smoothstep_001_to_006.html",
  "conformance/ogles/GL/sqrt/sqrt_001_to_006.html",
  "conformance/ogles/GL/step/step_001_to_006.html",
  "conformance/ogles/GL/struct/struct_001_to_008.html",
  "conformance/ogles/GL/struct/struct_009_to_016.html",
  "conformance/ogles/GL/struct/struct_017_to_024.html",
  "conformance/ogles/GL/struct/struct_025_to_032.html",
  "conformance/ogles/GL/struct/struct_033_to_040.html",
  "conformance/ogles/GL/struct/struct_041_to_048.html",
  "conformance/ogles/GL/struct/struct_049_to_056.html",
  "conformance/ogles/GL/swizzlers/swizzlers_001_to_008.html",
  "conformance/ogles/GL/swizzlers/swizzlers_009_to_016.html",
  "conformance/ogles/GL/swizzlers/swizzlers_017_to_024.html",
  "conformance/ogles/GL/swizzlers/swizzlers_025_to_032.html",
  "conformance/ogles/GL/swizzlers/swizzlers_033_to_040.html",
  "conformance/ogles/GL/swizzlers/swizzlers_041_to_048.html",
  "conformance/ogles/GL/swizzlers/swizzlers_049_to_056.html",
  "conformance/ogles/GL/swizzlers/swizzlers_057_to_064.html",
  "conformance/ogles/GL/swizzlers/swizzlers_065_to_072.html",
  "conformance/ogles/GL/swizzlers/swizzlers_073_to_080.html",
  "conformance/ogles/GL/swizzlers/swizzlers_081_to_088.html",
  "conformance/ogles/GL/swizzlers/swizzlers_089_to_096.html",
  "conformance/ogles/GL/swizzlers/swizzlers_097_to_104.html",
  "conformance/ogles/GL/swizzlers/swizzlers_105_to_112.html",
  "conformance/ogles/GL/swizzlers/swizzlers_113_to_120.html",
  "conformance/ogles/GL/tan/tan_001_to_006.html",
  "conformance/ogles/GL/vec/vec_001_to_008.html",
  "conformance/ogles/GL/vec/vec_009_to_016.html",
  "conformance/ogles/GL/vec/vec_017_to_018.html",
  "conformance/ogles/GL/vec3/vec3_001_to_008.html",
  "conformance/programs/gl-bind-attrib-location-long-names-test.html",
  "conformance/programs/gl-bind-attrib-location-test.html",
  "conformance/programs/gl-getshadersource.html",
  "conformance/programs/invalid-UTF-16.html",
  "conformance/programs/program-handling.html",
  "conformance/programs/program-infolog.html",
  "conformance/programs/use-program-crash-with-discard-in-fragment-shader.html",
  "conformance/reading/fbo-remains-unchanged-after-read-pixels.html",
  "conformance/reading/read-pixels-pack-alignment.html",
  "conformance/reading/read-pixels-test.html",
  "conformance/renderbuffers/framebuffer-state-restoration.html",
  "conformance/renderbuffers/framebuffer-test.html",
  "conformance/renderbuffers/renderbuffer-initialization.html",
  "conformance/renderbuffers/depth-renderbuffer-initialization.html",
  "conformance/renderbuffers/framebuffer-object-attachment.html",
  "conformance/rendering/gl-clear.html",
  "conformance/state/gl-enable-enum-test.html",
  "conformance/state/gl-geterror.html",
  "conformance/state/gl-getstring.html",
  "conformance/state/gl-initial-state.html",
  "conformance/state/gl-object-get-calls.html",
  "conformance/state/state-uneffected-after-compositing.html",
  "conformance/textures/misc/tex-image-with-invalid-data.html",
  "conformance/textures/misc/tex-image-and-sub-image-2d-with-array-buffer-view.html",
  "conformance/textures/misc/texture-formats-test.html",
  "conformance/typedarrays/array-buffer-crash.html",
  "conformance/typedarrays/array-buffer-view-crash.html",
  "conformance/typedarrays/array-unit-tests.html",
  "conformance/typedarrays/data-view-crash.html",
  "conformance/typedarrays/data-view-test.html",
  "conformance/uniforms/gl-get-uniform-non-current-program.html",
  "conformance/uniforms/gl-uniform-arrays.html",
  "conformance/uniforms/gl-uniform-bool.html",
  "conformance/uniforms/gl-unknown-uniform.html",
  "conformance/uniforms/no-over-optimization-on-uniform-array-00.html",
  "conformance/uniforms/no-over-optimization-on-uniform-array-01.html",
  "conformance/uniforms/null-uniform-location.html",
  "conformance/uniforms/out-of-bounds-uniform-array-access.html",
  "conformance/uniforms/uniform-samplers-test.html",
  "conformance/uniforms/uniform-values-per-program.html",
  "conformance2/attribs/gl-bindAttribLocation-aliasing-inactive.html",
  "conformance2/buffers/buffer-data-and-buffer-sub-data-sub-source.html",
  "conformance2/buffers/buffer-overflow-test.html",
  "conformance2/buffers/get-buffer-sub-data.html",
  "conformance2/buffers/uniform-buffers-second-compile.html",
  "conformance2/buffers/uniform-buffers-state-restoration.html",
  "conformance2/buffers/uniform-buffers.html",
  "conformance2/glsl3/array-as-return-value.html",
  "conformance2/glsl3/array-assign-constructor.html",
  "conformance2/glsl3/array-assign.html",
  "conformance2/glsl3/array-complex-indexing.html",
  "conformance2/glsl3/array-element-increment.html",
  "conformance2/glsl3/array-equality.html",
  "conformance2/glsl3/array-in-complex-expression.html",
  "conformance2/glsl3/array-initialize-with-same-name-array.html",
  "conformance2/glsl3/array-length-side-effects.html",
  "conformance2/glsl3/compare-structs-containing-arrays.html",
  "conformance2/glsl3/compound-assignment-type-combination.html",
  "conformance2/glsl3/const-array-init.html",
  "conformance2/glsl3/const-struct-from-array-as-function-parameter.html",
  "conformance2/glsl3/float-parsing.html",
  "conformance2/glsl3/gradient-in-discontinuous-loop.html",
  "conformance2/glsl3/matrix-row-major-dynamic-indexing.html",
  "conformance2/glsl3/matrix-row-major.html",
  "conformance2/glsl3/shader-with-invalid-characters.html",
  "conformance2/glsl3/short-circuiting-in-loop-condition.html",
  "conformance2/glsl3/switch-case.html",
  "conformance2/glsl3/tricky-loop-conditions.html",
  "conformance2/glsl3/uniform-struct-with-non-square-matrix.html",
  "conformance2/glsl3/varying-struct-inline-definition.html",
  "conformance2/glsl3/vector-dynamic-indexing-nv-driver-bug.html",
  "conformance2/glsl3/vector-dynamic-indexing-swizzled-lvalue.html",
  "conformance2/glsl3/vector-dynamic-indexing.html",
  "conformance2/reading/read-pixels-from-rgb8-into-pbo-bug.html",
  "conformance2/reading/read-pixels-into-pixel-pack-buffer.html",
  "conformance2/reading/read-pixels-pack-parameters.html",
  "conformance2/rendering/framebuffer-completeness-unaffected.html",
  "conformance2/rendering/framebuffer-mismatched-attachment-targets.html",
  "conformance2/rendering/framebuffer-render-to-layer-angle-issue.html",
  "conformance2/rendering/framebuffer-render-to-layer.html",
  "conformance2/rendering/framebuffer-texture-changing-base-level.html",
  "conformance2/rendering/framebuffer-texture-level1.html",
  "conformance2/rendering/framebuffer-unsupported.html",
  "conformance2/rendering/fs-color-type-mismatch-color-buffer-type.html",
  "conformance2/rendering/blitframebuffer-filter-srgb.html",
  "conformance2/rendering/blitframebuffer-outside-readbuffer.html",
  "conformance2/rendering/blitframebuffer-scissor-enabled.html",
  "conformance2/rendering/blitframebuffer-srgb-and-linear-drawbuffers.html",
  "conformance2/rendering/clear-func-buffer-type-match.html",
  "conformance2/rendering/draw-buffers.html",
  "conformance2/rendering/draw-with-integer-texture-base-level.html",
  "conformance2/rendering/uniform-block-buffer-size.html",
  "conformance2/rendering/attrib-type-match.html",
  "conformance2/renderbuffers/framebuffer-texture-layer.html",
  "conformance2/renderbuffers/framebuffer-object-attachment.html",
  "conformance2/renderbuffers/framebuffer-test.html",
  "conformance2/state/gl-getstring.html",
  "conformance2/state/gl-get-calls.html",
  "conformance2/state/gl-object-get-calls.html",
  "conformance2/samplers/samplers.html",
  "conformance2/sync/sync-webgl-specific.html",
  "conformance2/uniforms/gl-uniform-arrays-sub-source.html",
  "conformance2/uniforms/incompatible-texture-type-for-sampler.html",
  "conformance2/uniforms/query-uniform-blocks-after-shader-detach.html",
  "conformance2/uniforms/uniform-block-idents-as-expr.html",
  "conformance2/uniforms/uniform-blocks-with-arrays.html",
  "conformance2/vertex_arrays/vertex-array-object-and-disabled-attributes.html",
  "conformance2/vertex_arrays/vertex-array-object.html",
  "conformance2/textures/misc/tex-3d-size-limit.html",
  "conformance2/textures/misc/tex-new-formats.html",
  "conformance2/textures/misc/generate-mipmap-with-large-base-level.html",
  "conformance2/textures/misc/gl-get-tex-parameter.html",
  "conformance2/textures/misc/immutable-tex-render-feedback.html",
  "conformance2/textures/misc/integer-cubemap-specification-order-bug.html",
  "conformance2/textures/misc/integer-cubemap-texture-sampling.html",
  "conformance2/textures/misc/tex-3d-mipmap-levels-intel-bug.html",
  "conformance2/textures/misc/tex-base-level-bug.html",
  "conformance2/textures/misc/tex-mipmap-levels.html",
  "conformance2/extensions/webgl-stencil-texturing.html",
  "conformance2/query/occlusion-query.html",
  "conformance2/query/occlusion-query-scissor.html",
  "conformance2/query/query.html",
];

const PLATFORMS: [Platform; 3] =
  [Platform::Linux, Platform::Macos, Platform::Windows];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Expect {
  pass: bool,
  ignore: Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Note {
  No,
  All { reason: String },
  Clauses(Vec<Clause>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Clause {
  platform: Platform,
  reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
  Linux,
  Macos,
  Windows,
}

struct CanvasEl {
  id: String,
  width: u32,
  height: u32,
}

struct DomNode {
  id: String,
  tag: String,
  type_name: String,
  text: String,
}

struct ScriptEl {
  id: String,
  src: String,
  type_name: String,
  text: String,
}

struct Page {
  title: String,
  href: String,
  pathname: String,
  /// `file:` URL of the HTML file. Relative shader loads resolve against it.
  file_href: String,
  canvases: Vec<CanvasEl>,
  nodes: Vec<DomNode>,
  scripts: Vec<ScriptEl>,
  source: String,
}

#[test]
fn webgl_cts_expectations_match() {
  let update = env_flag("YUZUKO_WEBGL_CTS_UPDATE");
  let no_ignore = env_flag("YUZUKO_WEBGL_CTS_NO_IGNORE");
  let host = Platform::host();
  let filter = std::env::var("YUZUKO_WEBGL_CTS_FILTER")
    .ok()
    .filter(|value| !value.is_empty());
  let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
  let suite = workspace.join("tests/webgl/suite");
  assert!(
    suite.join("sdk/tests/js/js-test-pre.js").is_file(),
    "missing {}. The WebGL suite submodule is tests/webgl/suite.",
    suite.display()
  );
  let expectations = workspace.join("tests/webgl/expectations");
  let selected = select(&filter, &suite);
  let mut saved: BTreeMap<String, BTreeMap<String, Expect>> = BTreeMap::new();
  for key in &selected {
    let category = suite_name(key).to_string();
    if saved.contains_key(&category) {
      continue;
    }
    let path = expectations.join(format!("{category}.json"));
    saved.insert(
      category.clone(),
      read_expectations(&path, update, &category),
    );
  }
  let mut observed = BTreeMap::new();
  for key in &selected {
    let category = suite_name(key);
    if !no_ignore
      && saved
        .get(category)
        .and_then(|cases| cases.get(key))
        .is_some_and(|expect| noted_on(&expect.ignore, host))
    {
      continue;
    }
    let file = suite.join("sdk/tests").join(key);
    let ran = run_page(&workspace, &file, key);
    observed.insert(key.clone(), ran);
  }
  if update {
    for (key, passed) in &observed {
      let category = suite_name(key).to_string();
      if !saved.contains_key(&category) {
        let path = expectations.join(format!("{category}.json"));
        saved
          .insert(category.clone(), read_expectations(&path, true, &category));
      }
      let next = merge_observation(
        saved.get(&category).and_then(|cases| cases.get(key)),
        *passed,
        no_ignore,
        host,
      );
      saved
        .get_mut(&category)
        .expect("category")
        .insert(key.clone(), next);
    }
    for (category, cases) in &mut saved {
      if filter.is_none() {
        cases.retain(|key, _| {
          ENROLLED.contains(&key.as_str()) || observed.contains_key(key)
        });
      }
      let path = expectations.join(format!("{category}.json"));
      if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("expectations directory");
      }
      write_expectations(&path, cases);
    }
    return;
  }
  let mut mismatches = Vec::new();
  for (key, passed) in &observed {
    let category = suite_name(key);
    match saved.get(category).and_then(|cases| cases.get(key)) {
      Some(expect) if noted_on(&expect.ignore, host) => {
        mismatches.push(format!("{key}: ignored on {} but ran", host.as_str()));
      }
      Some(expect) if expect.pass == *passed => {}
      Some(expect) => {
        let wanted = if expect.pass { "pass" } else { "fail" };
        let got = if *passed { "pass" } else { "fail" };
        mismatches.push(format!("{key}: expected {wanted}, observed {got}"));
      }
      None => mismatches.push(format!("{key}: missing expectation")),
    }
  }
  if filter.is_none() {
    for cases in saved.values() {
      for key in cases.keys() {
        if !observed.contains_key(key)
          && !cases
            .get(key)
            .is_some_and(|expect| noted_on(&expect.ignore, host))
        {
          mismatches.push(format!("{key}: expected case did not run"));
        }
      }
    }
  }
  assert!(
    mismatches.is_empty(),
    "{} WebGL CTS expectation mismatch(es)\n{}",
    mismatches.len(),
    mismatches.join("\n")
  );
}

fn select(filter: &Option<String>, suite: &Path) -> Vec<String> {
  let Some(needle) = filter else {
    return ENROLLED.iter().map(|path| (*path).to_string()).collect();
  };
  if needle.ends_with('/') {
    return html_under(suite, needle);
  }
  let matched: Vec<String> = ENROLLED
    .iter()
    .filter(|path| path.contains(needle))
    .map(|path| (*path).to_string())
    .collect();
  if matched.is_empty() {
    vec![needle.clone()]
  } else {
    matched
  }
}

fn html_under(suite: &Path, prefix: &str) -> Vec<String> {
  let root = suite.join("sdk/tests").join(prefix.trim_end_matches('/'));
  assert!(
    root.is_dir(),
    "{}: WebGL CTS directory is missing",
    root.display()
  );
  let mut files = Vec::new();
  let mut stack = vec![root];
  while let Some(dir) = stack.pop() {
    let entries = fs::read_dir(&dir)
      .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
    for entry in entries {
      let entry =
        entry.unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
      let path = entry.path();
      if path.is_dir() {
        let name = path
          .file_name()
          .and_then(|name| name.to_str())
          .unwrap_or("");
        if name == "resources" || name == "manual" {
          continue;
        }
        stack.push(path);
        continue;
      }
      if path.extension().is_some_and(|ext| ext == "html") {
        let rel = path.strip_prefix(suite.join("sdk/tests")).unwrap_or(&path);
        files.push(rel.to_string_lossy().replace('\\', "/"));
      }
    }
  }
  files.sort();
  assert!(!files.is_empty(), "{prefix}: no HTML files");
  files
}

static RUNNER_SEQ: AtomicU64 = AtomicU64::new(0);

fn run_page(workspace: &Path, file: &Path, key: &str) -> bool {
  let page = match load_page(file, key) {
    Ok(page) => page,
    Err(error) => {
      eprintln!("{key}: {error}");
      return false;
    }
  };
  let runner = RunnerFile::create(&page);
  let mut child = match Command::new(env!("CARGO_BIN_EXE_yuzuko"))
    .current_dir(workspace)
    .args(["run", "-A"])
    .arg(&runner.path)
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
  {
    Ok(child) => child,
    Err(error) => {
      eprintln!("{key}: spawn yuzuko: {error}");
      return false;
    }
  };
  let mut stdout_pipe = child.stdout.take().expect("stdout");
  let mut stderr_pipe = child.stderr.take().expect("stderr");
  let stdout_thread = std::thread::spawn(move || {
    let mut buf = Vec::new();
    let _ = std::io::Read::read_to_end(&mut stdout_pipe, &mut buf);
    buf
  });
  let stderr_thread = std::thread::spawn(move || {
    let mut buf = Vec::new();
    let _ = std::io::Read::read_to_end(&mut stderr_pipe, &mut buf);
    buf
  });
  let started = Instant::now();
  let status = loop {
    match child.try_wait() {
      Ok(Some(status)) => break status,
      // The sync page calls readPixels 20000 times before it yields, and
      // the array-buffer texture page uploads every typed-array case. The
      // GitHub macOS runner does not finish either within 20 seconds.
      Ok(None) if started.elapsed() > Duration::from_secs(180) => {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stdout_thread.join();
        let _ = stderr_thread.join();
        eprintln!("{key}: timed out");
        return false;
      }
      Ok(None) => std::thread::sleep(Duration::from_millis(20)),
      Err(error) => {
        eprintln!("{key}: {error}");
        return false;
      }
    }
  };
  let stdout_buf = stdout_thread.join().unwrap_or_default();
  let stderr_buf = stderr_thread.join().unwrap_or_default();
  let stdout = String::from_utf8_lossy(&stdout_buf);
  let stderr = String::from_utf8_lossy(&stderr_buf);
  let Some(line) = stdout.lines().find(|line| line.starts_with(MARKER)) else {
    eprintln!(
      "{key}: no WebGL CTS marker\nstatus {:?}\n{}\n{}",
      status.code(),
      tail(&stdout, 40),
      tail(&stderr, 40)
    );
    return false;
  };
  let body = &line[MARKER.len()..];
  let Ok(value) = serde_json::from_str::<Value>(body) else {
    eprintln!("{key}: marker is not JSON\n{body}");
    return false;
  };
  let pass = value.get("pass").and_then(Value::as_u64).unwrap_or(0);
  let fail = value.get("fail").and_then(Value::as_u64).unwrap_or(1);
  let ok = status.success() && fail == 0 && pass > 0;
  if !ok {
    eprintln!(
      "{key}: pass {pass} fail {fail}\n{}\n{}",
      tail(&stdout, 20),
      tail(&stderr, 40)
    );
  }
  ok
}

fn tail(text: &str, lines: usize) -> String {
  let all: Vec<&str> = text.lines().collect();
  let start = all.len().saturating_sub(lines);
  all[start..].join("\n")
}

fn load_page(file: &Path, key: &str) -> Result<Page, String> {
  let html = fs::read_to_string(file)
    .map_err(|error| format!("read {}: {error}", file.display()))?;
  // HTML replaces CR LF and CR with LF before parsing. A shader's first
  // line is then `#version 300 es`, which is what the conformance harness
  // compares against when it picks the default vertex shader.
  let html = html
    .trim_start_matches('\u{feff}')
    .replace("\r\n", "\n")
    .replace('\r', "\n");
  let html = html.as_str();
  let base = file.parent().ok_or("html has no directory")?;
  let mut title = String::new();
  let mut canvases = Vec::new();
  let mut nodes = Vec::new();
  let mut scripts = Vec::new();
  let mut sources = Vec::new();
  let mut onload = None;
  let mut index = 0;
  while let Some(at) = html[index..].find('<') {
    let start = index + at;
    if html[start..].starts_with("<!--") {
      index = html[start..]
        .find("-->")
        .map(|end| start + end + 3)
        .unwrap_or(html.len());
      continue;
    }
    let (name, attrs, open_end) = parse_open(html, start)?;
    let name = name.to_ascii_lowercase();
    if name == "script" {
      let close = find_close(html, open_end, "script")?;
      let body = &html[open_end..close];
      let type_name = attr(&attrs, "type");
      let language = attr(&attrs, "language");
      let id = attr(&attrs, "id");
      let src = attr(&attrs, "src");
      scripts.push(ScriptEl {
        id: id.clone(),
        src,
        type_name: type_name.clone(),
        text: body.to_string(),
      });
      if executable(&type_name, &language) {
        if let Some(src) = attrs.get("src") {
          let path = base.join(src);
          let text = fs::read_to_string(&path)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
          let utils = src.ends_with("webgl-test-utils.js");
          let pre = src.ends_with("js-test-pre.js");
          sources.push(text);
          // `finishTest` appends js-test-post.js, which checks
          // `successfullyParsed` and reports the end of the page.
          if pre {
            let post = path.with_file_name("js-test-post.js");
            let text = fs::read_to_string(&post)
              .map_err(|error| format!("read {}: {error}", post.display()))?;
            // A function in the same script sees its `const RESULTS`.
            sources.push(format!(
              "globalThis.__yuzukoTestPost = () => {{\n{text}\n}};"
            ));
          }
          if utils {
            sources.push(IMAGE_FROM_CANVAS.to_string());
          }
        } else {
          sources.push(body.to_string());
        }
      } else if !id.is_empty() {
        nodes.push(DomNode {
          id,
          tag: "script".to_string(),
          type_name,
          text: body.to_string(),
        });
      }
      index = close + "</script>".len();
      continue;
    }
    // A page that starts from `<body onload="...">` runs that handler
    // after every script.
    if name == "body"
      && let Some(handler) = attrs.get("onload")
    {
      onload = Some(handler.clone());
    }
    // Another element with an id is found by `getElementById`.
    if !matches!(name.as_str(), "canvas" | "title" | "body" | "html")
      && let Some(id) = attrs.get("id").filter(|id| !id.is_empty())
    {
      nodes.push(DomNode {
        id: id.clone(),
        tag: name.clone(),
        type_name: String::new(),
        text: String::new(),
      });
    }
    if name == "canvas" {
      let id = attr(&attrs, "id");
      let width = attr(&attrs, "width").parse().unwrap_or(300);
      let height = attr(&attrs, "height").parse().unwrap_or(150);
      canvases.push(CanvasEl { id, width, height });
    }
    if name == "title" {
      let close = find_close(html, open_end, "title")?;
      title = html[open_end..close].trim().to_string();
      index = close + "</title>".len();
      continue;
    }
    index = open_end;
  }
  if let Some(handler) = onload {
    sources.push(format!(";{{\n{handler}\n}}"));
  }
  let (href, pathname) = page_location(key);
  Ok(Page {
    title,
    href,
    pathname,
    file_href: file_href(file),
    canvases,
    nodes,
    scripts,
    source: sources.join("\n"),
  })
}

fn file_href(path: &Path) -> String {
  let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
  file_url(&abs.to_string_lossy())
}

/// `file:` URL for an absolute path.
///
/// Windows `canonicalize` returns the `\\?\` verbatim prefix. A base of
/// `file:////?/D:/...` drops the drive when a relative shader URL is resolved,
/// so `readFile` misses `vertexShader.vert` and `attachShader` then throws.
fn file_url(path: &str) -> String {
  let mut text = path.replace('\\', "/");
  if let Some(rest) = text.strip_prefix("//?/UNC/") {
    text = format!("//{rest}");
  } else if let Some(rest) = text.strip_prefix("//?/") {
    text = rest.to_string();
  }
  if !text.starts_with('/') {
    text.insert(0, '/');
  }
  format!("file://{text}")
}

fn executable(type_name: &str, language: &str) -> bool {
  let type_name = type_name.trim().to_ascii_lowercase();
  let script = type_name.is_empty()
    || type_name == "text/javascript"
    || type_name == "application/javascript";
  if !script {
    return false;
  }
  // Khronos pages put GLSL in `<script language="x-shader/x-vertex">` with
  // no type. A classic script whose language is not JavaScript is a data
  // block, which is how those shaders are loaded by id.
  if type_name.is_empty() {
    let language = language.trim().to_ascii_lowercase();
    if !language.is_empty()
      && language != "javascript"
      && !language.starts_with("javascript")
    {
      return false;
    }
  }
  true
}

fn attr(attrs: &BTreeMap<String, String>, name: &str) -> String {
  attrs.get(name).cloned().unwrap_or_default()
}

fn parse_open(
  html: &str,
  start: usize,
) -> Result<(String, BTreeMap<String, String>, usize), String> {
  let bytes = html.as_bytes();
  let mut index = start + 1;
  while index < bytes.len() && bytes[index].is_ascii_whitespace() {
    index += 1;
  }
  let name_at = index;
  while index < bytes.len()
    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-')
  {
    index += 1;
  }
  if name_at == index {
    return Ok((String::new(), BTreeMap::new(), start + 1));
  }
  let name = html[name_at..index].to_string();
  let mut attrs = BTreeMap::new();
  loop {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
      index += 1;
    }
    if index >= bytes.len() {
      return Err("unclosed tag".to_string());
    }
    if bytes[index] == b'>' {
      return Ok((name, attrs, index + 1));
    }
    if bytes[index] == b'/' {
      index += 1;
      continue;
    }
    let key_at = index;
    while index < bytes.len()
      && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'-')
    {
      index += 1;
    }
    let key = html[key_at..index].to_ascii_lowercase();
    if key.is_empty() {
      index += 1;
      continue;
    }
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
      index += 1;
    }
    if index >= bytes.len() || bytes[index] != b'=' {
      if !key.is_empty() {
        attrs.insert(key, String::new());
      }
      continue;
    }
    index += 1;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
      index += 1;
    }
    if index >= bytes.len() {
      return Err("attribute has no value".to_string());
    }
    let quote = bytes[index];
    if quote == b'"' || quote == b'\'' {
      index += 1;
      let value_at = index;
      while index < bytes.len() && bytes[index] != quote {
        index += 1;
      }
      attrs.insert(key, html[value_at..index].to_string());
      if index < bytes.len() {
        index += 1;
      }
    } else {
      let value_at = index;
      while index < bytes.len()
        && !bytes[index].is_ascii_whitespace()
        && bytes[index] != b'>'
      {
        index += 1;
      }
      attrs.insert(key, html[value_at..index].to_string());
    }
  }
}

fn find_close(html: &str, from: usize, name: &str) -> Result<usize, String> {
  let marker = format!("</{name}");
  let rest = html.get(from..).ok_or("tag body is out of range")?;
  let Some(at) = rest.to_ascii_lowercase().find(&marker) else {
    return Err(format!("missing </{name}>"));
  };
  Ok(from + at)
}

struct RunnerFile {
  path: PathBuf,
}

impl RunnerFile {
  fn create(page: &Page) -> Self {
    let n = RUNNER_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir()
      .join(format!("yuzuko-webgl-cts-{}-{n}.js", std::process::id()));
    fs::write(&path, runner_source(page)).expect("write webgl cts runner");
    Self { path }
  }
}

impl Drop for RunnerFile {
  fn drop(&mut self) {
    let _ = fs::remove_file(&self.path);
  }
}

fn runner_source(page: &Page) -> String {
  let payload = json!({
    "title": page.title,
    "href": page.href,
    "pathname": page.pathname,
    "fileHref": page.file_href,
    "canvases": page.canvases.iter().map(|canvas| json!({
      "id": canvas.id,
      "width": canvas.width,
      "height": canvas.height,
    })).collect::<Vec<_>>(),
    "scripts": page.scripts.iter().map(|script| json!({
      "id": script.id,
      "src": script.src,
      "type": script.type_name,
      "text": script.text,
    })).collect::<Vec<_>>(),
    "nodes": page.nodes.iter().map(|node| json!({
      "id": node.id,
      "tag": node.tag,
      "type": node.type_name,
      "text": node.text,
    })).collect::<Vec<_>>(),
  });
  RUNNER
    .replace(
      "YUZUKO_WEBGL_PAGE",
      &serde_json::to_string(&payload).expect("page"),
    )
    .replace(
      "YUZUKO_WEBGL_SOURCE",
      &serde_json::to_string(&page.source).expect("source"),
    )
}

const RUNNER: &str = r#"
const page = YUZUKO_WEBGL_PAGE;
const source = YUZUKO_WEBGL_SOURCE;

function element(tag) {
  const node = {
    tagName: String(tag).toUpperCase(),
    id: "",
    type: "",
    src: "",
    innerHTML: "",
    width: 0,
    height: 0,
    style: {},
    children: [],
  };
  // `text` and `textContent` are one string, as on a script element.
  let content = "";
  Object.defineProperty(node, "text", {
    get: () => content,
    set: (value) => {
      content = String(value);
    },
    enumerable: true,
  });
  Object.defineProperty(node, "textContent", {
    get: () => content,
    set: (value) => {
      content = String(value);
    },
    enumerable: true,
  });
  node.classList = { add() {}, remove() {}, toggle() {} };
  node.addEventListener = () => {};
  node.removeEventListener = () => {};
  node.firstChild = null;
  node.appendChild = (child) => {
    if (
      String(child?.src ?? "").endsWith("js-test-post.js") &&
      typeof globalThis.__yuzukoTestPost === "function"
    ) {
      const post = globalThis.__yuzukoTestPost;
      globalThis.__yuzukoTestPost = undefined;
      post();
    }
    node.children.push(child);
    node.firstChild = node.children[0];
    return child;
  };
  node.replaceChild = (next, previous) => {
    const index = node.children.indexOf(previous);
    if (index >= 0) {
      node.children[index] = next;
    } else {
      node.children.push(next);
    }
    node.firstChild = node.children[0] ?? null;
    return previous;
  };
  node.setAttribute = (name, value) => {
    if (name === "id") node.id = String(value);
    if (name === "type") node.type = String(value);
  };
  node.getAttribute = (name) => (name === "id" ? node.id : null);
  return node;
}

const byId = new Map();
function remember(node) {
  if (node.id) byId.set(node.id, node);
  return node;
}

const canvases = [];
for (const canvas of page.canvases) {
  const node = new OffscreenCanvas(canvas.width, canvas.height);
  canvases.push(node);
  try {
    node.id = canvas.id;
  } catch {
    // A host canvas may reject an expando. The id map still finds it.
  }
  if (canvas.id) byId.set(canvas.id, node);
}
for (const item of page.nodes) {
  const node = element(item.tag);
  node.id = item.id;
  node.type = item.type;
  node.text = item.text;
  node.textContent = item.text;
  remember(node);
}
// An element with an id is a named property of the window.
for (const [id, node] of byId) {
  if (/^[A-Za-z_$][\w$]*$/.test(id) && !(id in globalThis)) {
    globalThis[id] = node;
  }
}
if (!byId.has("description")) {
  remember(Object.assign(element("div"), { id: "description" }));
}
if (!byId.has("console")) {
  remember(Object.assign(element("div"), { id: "console" }));
}
const body = element("body");

const documentShim = {
  title: page.title,
  body,
  createElement(tag) {
    if (String(tag).toLowerCase() === "canvas") {
      const canvas = new OffscreenCanvas(300, 150);
      try {
        canvas.style = {};
      } catch {
        // A host canvas may reject an expando.
      }
      return canvas;
    }
    return element(tag);
  },
  createTextNode(text) {
    const node = element("text");
    node.nodeType = 3;
    node.textContent = String(text ?? "");
    node.nodeValue = node.textContent;
    return node;
  },
  getElementById(id) {
    return byId.get(id) ?? null;
  },
  getElementsByTagName(name) {
    const tag = String(name).toLowerCase();
    if (tag === "script") {
      return page.scripts.map((item) => {
        const node = element("script");
        node.id = item.id;
        node.type = item.type;
        node.src = item.src;
        node.text = item.text;
        node.textContent = item.text;
        return node;
      });
    }
    if (tag === "canvas") return canvases.slice();
    if (tag === "title") {
      const node = element("title");
      node.text = page.title;
      node.textContent = page.title;
      node.innerText = page.title;
      return [node];
    }
    return [];
  },
};

const href = page.href;
const location = {
  href,
  pathname: page.pathname,
  search: "",
  hash: "",
  toString() {
    return href;
  },
};

globalThis.document = documentShim;
globalThis.window = globalThis;
globalThis.location = location;
globalThis.parent = globalThis;

// A page that animates can request frames forever, so the runner ends it.
let animated = false;
if (typeof requestAnimationFrame !== "function") {
  globalThis.requestAnimationFrame = (callback) => {
    animated = true;
    return setTimeout(() => callback(performance.now()), 0);
  };
  globalThis.cancelAnimationFrame = (id) => clearTimeout(id);
}

// Synchronous `readFile` loads shader text. `XMLHttpRequest` does not read
// `file:`, so this page resolves a relative URL against the HTML file and
// reads it with `Yuzuko.readFileSync`. Status 0 is the file-protocol success
// the WebGL harness accepts.
function filePath(url) {
  const parsed = new URL(url, page.fileHref);
  if (parsed.protocol !== "file:") return null;
  let path = decodeURIComponent(parsed.pathname);
  if (/^\/[A-Za-z]:\//.test(path)) path = path.slice(1);
  return path;
}
function FileXHR() {
  this.readyState = 0;
  this.status = 0;
  this.statusText = "";
  this.responseText = "";
  this.response = "";
  this._listeners = {};
}
FileXHR.UNSENT = 0;
FileXHR.OPENED = 1;
FileXHR.HEADERS_RECEIVED = 2;
FileXHR.LOADING = 3;
FileXHR.DONE = 4;
FileXHR.prototype.UNSENT = 0;
FileXHR.prototype.OPENED = 1;
FileXHR.prototype.HEADERS_RECEIVED = 2;
FileXHR.prototype.LOADING = 3;
FileXHR.prototype.DONE = 4;
FileXHR.prototype.addEventListener = function (type, fn) {
  (this._listeners[type] ??= []).push(fn);
};
FileXHR.prototype.removeEventListener = function () {};
FileXHR.prototype.dispatchEvent = function (event) {
  event.target = this;
  for (const fn of this._listeners[event.type] ?? []) fn.call(this, event);
  const handler = this["on" + event.type];
  if (typeof handler === "function") handler.call(this, event);
};
FileXHR.prototype.open = function (method, url, async) {
  this._method = method;
  this._url = new URL(url, page.fileHref);
  this._async = arguments.length < 3 ? true : Boolean(async);
  this.readyState = 1;
  this.dispatchEvent({ type: "readystatechange" });
};
FileXHR.prototype.overrideMimeType = function () {};
FileXHR.prototype.setRequestHeader = function () {};
FileXHR.prototype.getResponseHeader = function () {
  return null;
};
FileXHR.prototype.getAllResponseHeaders = function () {
  return "";
};
FileXHR.prototype.abort = function () {};
FileXHR.prototype.send = function () {
  const finish = () => {
    let text = "";
    let ok = false;
    const path = this._url && filePath(this._url.href);
    if (path && String(this._method).toUpperCase() === "GET") {
      try {
        text = new TextDecoder().decode(Yuzuko.readFileSync(path));
        ok = true;
      } catch {
        ok = false;
      }
    }
    this.readyState = 4;
    this.status = ok ? 0 : 404;
    this.responseText = ok ? text : "";
    this.response = this.responseText;
    this.dispatchEvent({ type: "readystatechange" });
    if (this._async) this.dispatchEvent({ type: "loadstart" });
    if (ok) this.dispatchEvent({ type: "load" });
    else this.dispatchEvent({ type: "error" });
    this.dispatchEvent({ type: "loadend" });
  };
  if (this._async) setTimeout(finish, 0);
  else finish();
};
globalThis.XMLHttpRequest = FileXHR;

function textOf(node) {
  if (!node) return "";
  const parts = [];
  if (node.innerHTML) parts.push(String(node.innerHTML));
  if (node.nodeType === 3 && node.textContent) {
    parts.push(String(node.textContent));
  }
  if (node.children) {
    for (const child of node.children) parts.push(textOf(child));
  }
  return parts.join("\n");
}

let reported = { pass: 0, fail: 1 };
try {
  // `const RESULTS` in js-test-pre.js stays lexical to this script.
  (0, eval)(source + "\n;if (typeof RESULTS !== 'undefined') globalThis.RESULTS = RESULTS;\n");
  // One frame is a macrotask. A later frame, or a shader load, finishes
  // inside this cap. A test that never stops still returns.
  for (let i = 0; i < 32; i++) {
    await new Promise((resolve) => {
      setTimeout(resolve, 0);
    });
  }
  // `finishTest` takes the post script. An animated page may still be
  // waiting on the GPU.
  const deadline = performance.now() + 120_000;
  while (
    animated && typeof globalThis.__yuzukoTestPost === "function" &&
    performance.now() < deadline
  ) {
    await new Promise((resolve) => {
      setTimeout(resolve, 10);
    });
  }
  const results = globalThis.RESULTS;
  if (results && typeof results.pass === "number") {
    reported = { pass: results.pass, fail: results.fail };
  }
} catch (error) {
  const message = error instanceof Error && error.stack
    ? error.stack
    : String(error);
  console.error(message);
  const results = globalThis.RESULTS;
  if (results && typeof results.pass === "number" && results.fail > 0) {
    reported = { pass: results.pass, fail: results.fail };
  } else {
    reported = { pass: 0, fail: 1 };
  }
}
if (reported.fail) {
  const detail = textOf(byId.get("console"));
  if (detail) console.warn(detail);
}
console.log("YUZUKO_WEBGL_CTS " + JSON.stringify(reported));
if (animated) Yuzuko.exit(0);
"#;

fn page_location(key: &str) -> (String, String) {
  let pathname = format!("/{key}");
  let href = format!("http://webgl.test{pathname}");
  (href, pathname)
}

fn env_flag(name: &str) -> bool {
  std::env::var(name).ok().is_some_and(|value| value == "1")
}

impl Platform {
  fn host() -> Self {
    match std::env::consts::OS {
      "linux" => Self::Linux,
      "macos" => Self::Macos,
      "windows" => Self::Windows,
      other => panic!("unsupported WebGL CTS platform {other}"),
    }
  }

  fn as_str(self) -> &'static str {
    match self {
      Self::Linux => "linux",
      Self::Macos => "macos",
      Self::Windows => "windows",
    }
  }
}

fn noted_on(note: &Note, host: Platform) -> bool {
  match note {
    Note::No => false,
    Note::All { .. } => true,
    Note::Clauses(clauses) => {
      clauses.iter().any(|clause| clause.platform == host)
    }
  }
}

fn merge_observation(
  previous: Option<&Expect>,
  passed: bool,
  no_ignore: bool,
  host: Platform,
) -> Expect {
  let ignore = match previous.map(|expect| &expect.ignore) {
    Some(ignore) if no_ignore => subtract_host(ignore, host),
    Some(ignore) => ignore.clone(),
    None => Note::No,
  };
  if passed {
    if matches!(ignore, Note::All { .. }) {
      panic!("an all-host ignore does not combine with a result");
    }
    Expect { pass: true, ignore }
  } else {
    Expect {
      pass: false,
      ignore: Note::No,
    }
  }
}

fn subtract_host(note: &Note, host: Platform) -> Note {
  match note {
    Note::No => Note::No,
    Note::All { .. } => Note::No,
    Note::Clauses(clauses) => {
      let mut slots = [None, None, None];
      for clause in clauses {
        slots[platform_index(clause.platform)] = Some(clause.reason.clone());
      }
      slots[platform_index(host)] = None;
      compact(&slots)
    }
  }
}

fn platform_index(platform: Platform) -> usize {
  match platform {
    Platform::Linux => 0,
    Platform::Macos => 1,
    Platform::Windows => 2,
  }
}

fn compact(slots: &[Option<String>; 3]) -> Note {
  let mut clauses = Vec::new();
  for (index, slot) in slots.iter().enumerate() {
    let Some(reason) = slot else {
      continue;
    };
    clauses.push(Clause {
      platform: PLATFORMS[index],
      reason: reason.clone(),
    });
  }
  if clauses.is_empty() {
    return Note::No;
  }
  if clauses.len() == 3
    && clauses
      .iter()
      .all(|clause| clause.reason == clauses[0].reason)
  {
    return Note::All {
      reason: clauses[0].reason.clone(),
    };
  }
  Note::Clauses(clauses)
}

/// The file name is the directory before the first slash.
/// `conformance/state/gl-enable-enum-test.html` is `conformance`.
fn suite_name(path: &str) -> &str {
  let Some((category, rest)) = path.split_once('/') else {
    panic!("{path}: a WebGL path has a category before the first slash");
  };
  let file_name = !category.is_empty()
    && !rest.is_empty()
    && category.chars().all(|character| {
      character.is_ascii_alphanumeric() || character == '_' || character == '-'
    });
  if !file_name {
    panic!("{path}: the category is not a file name");
  }
  category
}

fn read_expectations(
  path: &Path,
  update: bool,
  category: &str,
) -> BTreeMap<String, Expect> {
  if !path.exists() {
    if update {
      return BTreeMap::new();
    }
    panic!("missing {}", path.display());
  }
  let text = fs::read_to_string(path)
    .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
  let Value::Object(map) = serde_json::from_str(&text)
    .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
  else {
    panic!("{} is not a JSON object", path.display());
  };
  let mut expectations = BTreeMap::new();
  for (key, value) in map {
    let key_category = suite_name(&key);
    if key_category != category {
      panic!("{key}: this case belongs in {key_category}.json");
    }
    expectations.insert(key.clone(), parse_expect(&key, value));
  }
  expectations
}

fn parse_expect(key: &str, value: Value) -> Expect {
  match value {
    Value::Bool(pass) => Expect {
      pass,
      ignore: Note::No,
    },
    Value::Object(map) => {
      let Some(ignore) = map.get("ignore") else {
        panic!("{key}: unsupported expectation");
      };
      if map.len() != 1 {
        panic!("{key}: ignore stands alone");
      }
      Expect {
        pass: true,
        ignore: parse_note(key, ignore),
      }
    }
    other => panic!("{key}: unsupported expectation {other}"),
  }
}

fn parse_note(key: &str, value: &Value) -> Note {
  match value {
    Value::String(text) => {
      let text = text.trim();
      if text.is_empty() {
        panic!("{key}: ignore must not be empty");
      }
      Note::All {
        reason: text.to_string(),
      }
    }
    Value::Object(map) => {
      let reason = map
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
      if reason.is_empty() {
        panic!("{key}: ignore needs a reason");
      }
      let os = map
        .get("os")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{key}: ignore needs an os list"));
      if os.is_empty() {
        panic!("{key}: ignore os must not be empty");
      }
      let mut clauses = Vec::new();
      for item in os {
        let name = item.as_str().unwrap_or("");
        let platform = match name {
          "linux" => Platform::Linux,
          "macos" => Platform::Macos,
          "windows" => Platform::Windows,
          other => panic!("{key}: unknown os {other}"),
        };
        if clauses
          .iter()
          .any(|clause: &Clause| clause.platform == platform)
        {
          panic!("{key}: {name} is repeated");
        }
        clauses.push(Clause {
          platform,
          reason: reason.clone(),
        });
      }
      if clauses.len() == 3 {
        Note::All { reason }
      } else {
        Note::Clauses(clauses)
      }
    }
    _ => panic!("{key}: ignore must be a string or an object"),
  }
}

fn write_expectations(path: &Path, expectations: &BTreeMap<String, Expect>) {
  let mut map = serde_json::Map::new();
  for (key, expect) in expectations {
    map.insert(key.clone(), expect_json(expect));
  }
  let text = serde_json::to_string_pretty(&Value::Object(map)).expect("json");
  fs::write(path, format!("{text}\n")).expect("write expectations");
}

fn expect_json(expect: &Expect) -> Value {
  match &expect.ignore {
    Note::All { reason } => json!({"ignore": reason}),
    Note::Clauses(clauses) => {
      let os: Vec<&str> = clauses
        .iter()
        .map(|clause| clause.platform.as_str())
        .collect();
      json!({
        "ignore": {
          "reason": clauses[0].reason,
          "os": os,
        }
      })
    }
    Note::No => Value::Bool(expect.pass),
  }
}

#[cfg(test)]
mod parse_tests {
  use super::*;

  #[test]
  fn script_src_and_inline_stay_in_order() {
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-webgl-parse-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("js")).unwrap();
    fs::write(dir.join("js/pre.js"), "var pre = 1;\n").unwrap();
    let html = r#"<title>Sample</title>
<canvas id="c" width="2" height="3"></canvas>
<canvas id="comma" width="100", height="50"></canvas>
<script src="js/pre.js"></script>
<script id="v" type="x-shader/x-vertex">void main(){}</script>
<script>var inline = 2;</script>"#;
    let file = dir.join("case.html");
    fs::write(&file, html).unwrap();
    let page = load_page(&file, "conformance/state/case.html").unwrap();
    assert_eq!(page.title, "Sample");
    assert_eq!(page.pathname, "/conformance/state/case.html");
    assert!(page.href.ends_with("/conformance/state/case.html"));
    assert_eq!(page.canvases.len(), 2);
    assert_eq!(page.canvases[0].id, "c");
    assert_eq!(page.canvases[0].width, 2);
    assert_eq!(page.canvases[1].width, 100);
    assert_eq!(page.canvases[1].height, 50);
    assert_eq!(page.nodes.len(), 1);
    assert!(page.nodes[0].text.contains("void main"));
    assert!(page.source.contains("var pre = 1;"));
    assert!(page.source.contains("var inline = 2;"));
    let pre = page.source.find("var pre").unwrap();
    let inline = page.source.find("var inline").unwrap();
    assert!(pre < inline);
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_language_shader_is_not_javascript() {
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-webgl-lang-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let html = r#"<script id="vertexShader" language="x-shader/x-vertex">
attribute vec4 a;
void main() { gl_Position = a; }
</script>
<script>var inline = 1;</script>"#;
    let file = dir.join("case.html");
    fs::write(&file, html).unwrap();
    let page = load_page(&file, "conformance/programs/case.html").unwrap();
    assert_eq!(page.nodes.len(), 1);
    assert!(page.nodes[0].text.contains("gl_Position"));
    assert!(!page.source.contains("gl_Position"));
    assert!(page.source.contains("var inline"));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn a_shader_script_loses_carriage_returns() {
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-webgl-crlf-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let html = "\u{feff}<script id=\"f\" type=\"x-shader/x-fragment\">#version 300 es\r\nvoid main() {\r}\n</script>\r\n<script>var inline = 1;\r\n</script>\n";
    let file = dir.join("case.html");
    fs::write(&file, html).unwrap();
    let page = load_page(&file, "conformance2/glsl3/case.html").unwrap();
    assert_eq!(page.nodes.len(), 1);
    assert!(!page.nodes[0].text.contains('\r'), "{}", page.nodes[0].text);
    assert_eq!(
      page.nodes[0].text.split('\n').next(),
      Some("#version 300 es")
    );
    assert!(!page.source.contains('\r'), "{}", page.source);
    assert!(page.source.contains("var inline = 1;\n"));
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn suite_name_is_the_leading_category() {
    assert_eq!(
      suite_name("conformance/state/gl-enable-enum-test.html"),
      "conformance"
    );
    assert_eq!(
      suite_name("conformance2/vertex_arrays/vertex-array-object.html"),
      "conformance2"
    );
  }

  #[test]
  #[should_panic(
    expected = "a WebGL path has a category before the first slash"
  )]
  fn suite_name_rejects_a_path_without_a_category() {
    suite_name("gl-clear.html");
  }

  #[test]
  #[should_panic(expected = "this case belongs in conformance2.json")]
  fn expectation_file_rejects_another_category() {
    let dir = std::env::temp_dir()
      .join(format!("yuzuko-webgl-expect-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("conformance.json");
    fs::write(&path, "{\n  \"conformance2/rendering/x.html\": true\n}\n")
      .unwrap();
    let _ = read_expectations(&path, false, "conformance");
    let _ = fs::remove_dir_all(&dir);
  }

  #[test]
  fn windows_verbatim_prefix_stays_a_drive_file_url() {
    assert_eq!(
      file_url(r"\\?\D:\a\yuzuko\tests\case.html"),
      "file:///D:/a/yuzuko/tests/case.html"
    );
    assert_eq!(
      file_url(r"D:\a\yuzuko\tests\case.html"),
      "file:///D:/a/yuzuko/tests/case.html"
    );
    assert_eq!(
      file_url(r"\\?\UNC\server\share\case.html"),
      "file:////server/share/case.html"
    );
    assert_eq!(
      file_url("/Users/a/tests/case.html"),
      "file:///Users/a/tests/case.html"
    );
  }
}

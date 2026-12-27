//! Draw state. Setters stay on the CPU until `draw_arrays` or `draw_elements`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use slotmap::{Key, KeyData, SlotMap, new_key_type};

use crate::engine::{Engine, PackLayout, TightRead};
use crate::glsl::{self, IoVar, Plan, Stage};
use crate::query::SampleCount;

/// Indexed `UNIFORM_BUFFER` binding points, the ES 3.0 minimum.
pub(crate) const MAX_UNIFORM_BUFFER_BINDINGS: u32 = 24;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
const DELETE_STATUS: u32 = 0x8B80;
const COMPILE_STATUS: u32 = 0x8B81;
const ATTACHED_SHADERS: u32 = 0x8B85;
const COMPLETION_STATUS_KHR: u32 = 0x91B1;
/// `drawArrays` builds an index list before the draw, and `assemble` may
/// expand it. A larger count records `OUT_OF_MEMORY` instead of allocating.
const MAX_DRAW_VERTICES: u32 = 16_777_216;

pub const ARRAY_BUFFER: u32 = 0x8892;
pub const ELEMENT_ARRAY_BUFFER: u32 = 0x8893;
pub const COPY_READ_BUFFER: u32 = 0x8F36;
pub const PIXEL_PACK_BUFFER: u32 = 0x88EB;
pub const COPY_WRITE_BUFFER: u32 = 0x8F37;
pub const UNIFORM_BUFFER: u32 = 0x8A11;
pub const FLOAT: u32 = 0x1406;
pub const VERTEX_SHADER: u32 = 0x8B31;
pub const FRAGMENT_SHADER: u32 = 0x8B30;

const MAX_ATTRIBS: usize = 8;
const BLEND: u32 = 0x0BE2;
const CULL_FACE: u32 = 0x0B44;
const DEPTH_TEST: u32 = 0x0B71;
const DITHER: u32 = 0x0BD0;
const POLYGON_OFFSET_FILL: u32 = 0x8037;
const SAMPLE_ALPHA_TO_COVERAGE: u32 = 0x809E;
const SAMPLE_COVERAGE: u32 = 0x80A0;
const STENCIL_TEST: u32 = 0x0B90;
const TRANSFORM_FEEDBACK_BUFFER: u32 = 0x8C8E;
const INTERLEAVED_ATTRIBS: u32 = 0x8C8C;
const SEPARATE_ATTRIBS: u32 = 0x8C8D;
const TRANSFORM_FEEDBACK: u32 = 0x8E22;

new_key_type! {
  pub(crate) struct BufferKey;
  struct ShaderKey;
  struct ProgramKey;
  struct LocationKey;
  struct VaoKey;
  pub(crate) struct SamplerKey;
  pub(crate) struct SyncKey;
  pub(crate) struct QueryKey;
  struct FeedbackKey;
}

struct GpuBuffer {
  bytes: Vec<u8>,
  /// First target this buffer was bound to. `0` means it has no target yet.
  /// A later bind to a different target is `INVALID_OPERATION`.
  target: u32,
  /// `STATIC_DRAW` until `bufferData` records another usage.
  usage: u32,
  /// `isBuffer` stays false until the first successful bind.
  bound: bool,
  /// `deleteBuffer` has run. Storage stays while a vertex array still names it.
  deleted: bool,
}

struct Shader {
  stage: Stage,
  source: String,
  compiled: bool,
  log: String,
  /// Caps captured by the last `compileShader`. Link uses this snapshot.
  caps: glsl::ShaderCaps,
  /// Desktop GLSL 450 produced by the last successful compile.
  translated: String,
  /// GLSL ES source of that compile. `linkProgram` uses it after a later
  /// `shaderSource`.
  compiled_source: String,
  /// The last `compileShader`, until something reads its result.
  pending: Option<PendingCompile>,
  /// `deleteShader` has run. An attached shader stays until it is detached.
  deleted: bool,
}

struct PendingCompile {
  job: glsl::Job<String>,
  source: String,
}

/// A shader as it was at `linkProgram`.
struct LinkShader {
  stage: Stage,
  caps: glsl::ShaderCaps,
  /// GLSL ES source of the last successful compile.
  source: String,
  compiled: bool,
  /// A compile the link waits for, which then replaces `compiled`.
  job: Option<glsl::Job<String>>,
}

/// What `linkProgram` reads from the context when it is called.
struct LinkInput {
  shaders: Vec<LinkShader>,
  bindings: HashMap<String, u32>,
  feedback: Option<FeedbackRequest>,
  webgl2: bool,
  point_sprites: bool,
  max_vertex_attribs: u32,
  max_fragment_textures: u32,
  max_vertex_textures: u32,
  max_combined_textures: u32,
  varying_budget: u32,
  max_blocks: usize,
}

/// The part of a link the compiler thread makes. The device objects are
/// created from it on the context's thread.
struct LinkedSource {
  vs_ir: naga::Module,
  fs_ir: naga::Module,
  flat_ir: Option<naga::Module>,
  span: u32,
  uniforms: Vec<Uni>,
  depth_range: Vec<(u32, DepthField)>,
  block_info: Vec<BlockInfo>,
  plan: Plan,
  color_targets: u8,
  vertex: glsl::Rewritten,
  vs_source: String,
  outputs: Vec<IoVar>,
  draw_mask: u8,
  feedback: crate::feedback::Resolved,
}

/// A link that no call has read yet. The result is taken once.
type LinkJob = glsl::Job<std::sync::Mutex<Option<Box<LinkedSource>>>>;

#[derive(Clone)]
struct FeedbackRequest {
  names: Vec<String>,
  interleaved: bool,
}

struct Program {
  shaders: Vec<ShaderKey>,
  attrib_bindings: HashMap<String, u32>,
  link_ok: bool,
  /// `VALIDATE_STATUS`. Cleared by the next link attempt.
  validated: bool,
  log: String,
  generation: u32,
  linked: Option<Linked>,
  /// The last `linkProgram`, until something reads its result.
  pending: Option<LinkJob>,
  /// Varyings recorded before link. Absent until `transformFeedbackVaryings`.
  feedback: Option<FeedbackRequest>,
  /// `deleteProgram` has run. The current program stays until another is used.
  deleted: bool,
}

struct Linked {
  vs: wgpu::ShaderModule,
  fs: wgpu::ShaderModule,
  /// Used when the pass has no depth attachment. wgpu rejects `gl_FragDepth`
  /// otherwise. `None` when the fragment shader does not write it.
  fs_no_depth: Option<wgpu::ShaderModule>,
  layout: Option<wgpu::BindGroupLayout>,
  uniform: Option<wgpu::Buffer>,
  shadow: Vec<u8>,
  dirty: bool,
  uniforms: Vec<Uni>,
  inputs: Vec<IoVar>,
  /// `inputs` with each matrix split into its columns, as a draw reads them.
  attrib_inputs: Rc<[IoVar]>,
  frag_outputs: Vec<IoVar>,
  plan: Rc<Plan>,
  sampler_units: Vec<i32>,
  block_bindings: Vec<u32>,
  /// Data size and stages of each uniform block.
  block_info: Vec<BlockInfo>,
  color_targets: u8,
  /// Bits of draw buffers the fragment shader writes. Bit 0 is draw buffer 0.
  draw_mask: u8,
  /// Hidden attribute that carries `gl_VertexID`. Not one of `inputs`.
  vertex_id: Option<u32>,
  /// The vertex shader uses `gl_InstanceID`.
  instance_id: bool,
  /// Desktop GLSL 450 vertex shader, after the point-sprite rewrite.
  vs_source: Rc<str>,
  /// Locations of inputs the vertex shader declares and does not read.
  /// Their attribute type is not checked.
  inactive_inputs: Rc<[u32]>,
  feedback: Rc<crate::feedback::Resolved>,
  /// Byte offsets of `gl_DepthRange.near`, `.far`, and `.diff` in `shadow`.
  depth_range: Vec<(u32, DepthField)>,
}

#[derive(Clone, Copy)]
enum DepthField {
  Near,
  Far,
  Diff,
}

struct Uni {
  name: String,
  kind: UniKind,
  /// The GLSL type was `bool` or `bvec`. Storage is still a 32-bit integer.
  boolean: bool,
  /// Declared as an array. The active name is `name[0]`.
  array: bool,
  offset: u32,
  count: u32,
  stride: u32,
  /// False for a named uniform-block member. It is active and has no location.
  located: bool,
  /// The uniform block that holds this member.
  block: Option<usize>,
  /// A matrix in a block laid out by rows.
  row_major: bool,
}

#[derive(Clone, Copy)]
enum UniKind {
  F32 { components: u8 },
  I32 { components: u8 },
  U32 { components: u8 },
  Mat { columns: u8, rows: u8 },
  Sampler { index: usize },
}

struct Location {
  program: ProgramKey,
  generation: u32,
  index: u32,
  /// Element of an array uniform. Zero for a scalar.
  element: u32,
}

#[derive(Clone, Copy)]
struct Attrib {
  enabled: bool,
  buffer: Option<BufferKey>,
  size: i32,
  type_: u32,
  normalized: bool,
  stride: i32,
  offset: i32,
  divisor: u32,
  /// `vertexAttribIPointer`. An integer shader reads the raw components.
  integer: bool,
}

impl Default for Attrib {
  fn default() -> Self {
    Self {
      enabled: false,
      buffer: None,
      size: 4,
      type_: FLOAT,
      normalized: false,
      stride: 0,
      offset: 0,
      divisor: 0,
      integer: false,
    }
  }
}

/// A value `getVertexAttrib` can return. The current generic value is context
/// state, not vertex-array state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AttribValue {
  Flag(bool),
  Number(i32),
  Buffer(u64),
  Current(CurrentAttrib),
}

/// The type a generic attribute value was set with, and the type an
/// attribute pointer or a shader input reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttribClass {
  Float,
  Int,
  Uint,
}

/// A generic attribute value: four components as bits of `class`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurrentAttrib {
  pub bits: [u32; 4],
  pub class: AttribClass,
}

impl CurrentAttrib {
  const DEFAULT: Self = Self {
    bits: [0, 0, 0, 0x3F80_0000],
    class: AttribClass::Float,
  };
}

#[derive(Clone)]
struct Vao {
  attribs: [Attrib; MAX_ATTRIBS],
  element: Option<BufferKey>,
}

#[derive(Clone)]
struct IndexedUniform {
  buffer: BufferKey,
  offset: u32,
  size: Option<u32>,
}

impl Default for Vao {
  fn default() -> Self {
    Self {
      attribs: [Attrib::default(); MAX_ATTRIBS],
      element: None,
    }
  }
}

#[derive(Clone, Copy)]
struct Blend {
  enabled: bool,
  src_rgb: u32,
  dst_rgb: u32,
  src_a: u32,
  dst_a: u32,
  eq_rgb: u32,
  eq_a: u32,
  color: [f32; 4],
}

impl Default for Blend {
  fn default() -> Self {
    Self {
      enabled: false,
      src_rgb: 1,
      dst_rgb: 0,
      src_a: 1,
      dst_a: 0,
      eq_rgb: 0x8006,
      eq_a: 0x8006,
      color: [0.0, 0.0, 0.0, 0.0],
    }
  }
}

#[derive(Clone, Copy)]
struct Depth {
  test: bool,
  func: u32,
}

impl Default for Depth {
  fn default() -> Self {
    Self {
      test: false,
      func: 0x0201,
    }
  }
}

#[derive(Clone, Copy)]
struct Cull {
  enabled: bool,
  face: u32,
  cw: bool,
}

impl Default for Cull {
  fn default() -> Self {
    Self {
      enabled: false,
      face: 0x0405,
      cw: false,
    }
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct StencilFace {
  pub func: u32,
  pub reference: i32,
  pub value_mask: u32,
  pub write_mask: u32,
  pub fail: u32,
  pub zfail: u32,
  pub zpass: u32,
}

impl Default for StencilFace {
  fn default() -> Self {
    Self {
      func: 0x0207,
      reference: 0,
      value_mask: 0xFFFF_FFFF,
      write_mask: 0xFFFF_FFFF,
      fail: 0x1E00,
      zfail: 0x1E00,
      zpass: 0x1E00,
    }
  }
}

/// Compare and operations are per face. The reference and the masks are the
/// single values wgpu can set. `on` is false when the test is off or the
/// pass has no stencil, and the other fields are then zero.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
struct StencilKey {
  on: bool,
  front_func: u32,
  front_fail: u32,
  front_zfail: u32,
  front_zpass: u32,
  back_func: u32,
  back_fail: u32,
  back_zfail: u32,
  back_zpass: u32,
  read_mask: u32,
  write_mask: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PipeKey {
  program: u64,
  generation: u32,
  topology: u32,
  blend: bool,
  src_rgb: u32,
  dst_rgb: u32,
  src_a: u32,
  dst_a: u32,
  eq_rgb: u32,
  eq_a: u32,
  depth_test: bool,
  depth_func: u32,
  depth_write: bool,
  cull: bool,
  cull_face: u32,
  front_cw: bool,
  mask: u8,
  steps: [u8; MAX_ATTRIBS],
  has_depth: bool,
  has_stencil: bool,
  colors: u8,
  /// Color format tag of each draw buffer.
  formats: [u8; 4],
  depth_format: u8,
  stencil: StencilKey,
  /// wgpu sample count of the draw framebuffer, 1 or 4.
  samples: u32,
  /// `polygonOffset` slope factor bits. Zero unless fill offset applies.
  polygon_slope_bits: u32,
  /// `polygonOffset` units as a signed constant. Zero unless fill offset applies.
  polygon_units: i32,
}

struct Extras {
  cube: wgpu::TextureView,
  d3: wgpu::TextureView,
  array: wgpu::TextureView,
  sampler: wgpu::Sampler,
  /// Depth and integer images. A color view cannot fill those bindings.
  special: HashMap<
    (glsl::SamplerDim, glsl::SamplerClass),
    (wgpu::TextureView, wgpu::Sampler),
  >,
}

/// A WebGL 2 sampler object. `gpu` is rebuilt after a parameter change.
pub(crate) struct GpuSampler {
  pub(crate) min_filter: u32,
  pub(crate) mag_filter: u32,
  pub(crate) wrap_s: u32,
  pub(crate) wrap_t: u32,
  pub(crate) wrap_r: u32,
  pub(crate) min_lod: f32,
  pub(crate) max_lod: f32,
  pub(crate) compare_mode: u32,
  pub(crate) compare_func: u32,
  pub(crate) max_anisotropy: f32,
  pub(crate) gpu: Option<wgpu::Sampler>,
}

pub(crate) struct GpuQuery {
  pub(crate) target: Option<u32>,
  pub(crate) result: u64,
  pub(crate) active: bool,
  pub(crate) available: bool,
  /// Ended in the current task. The result becomes available once control
  /// returns to the event loop.
  pub(crate) held: bool,
  /// Occlusion counts of draws the GPU has not reported yet.
  pub(crate) pending: Vec<Rc<SampleCount>>,
  /// `isQuery` stays false until the first successful begin.
  pub(crate) begun: bool,
}

impl GpuQuery {
  pub(crate) fn new() -> Self {
    Self {
      target: None,
      result: 0,
      active: false,
      available: false,
      held: false,
      pending: Vec::new(),
      begun: false,
    }
  }
}

#[derive(Clone, Copy)]
struct TfBinding {
  buffer: BufferKey,
  offset: u32,
  size: Option<u32>,
}

struct GpuFeedback {
  slots: [Option<TfBinding>; 4],
  cursors: [u32; 4],
  active: bool,
  paused: bool,
  mode: u32,
  program: Option<ProgramKey>,
  /// `isTransformFeedback` stays false until the first successful bind.
  /// The default object is created already bound.
  bound: bool,
}

impl GpuFeedback {
  fn fresh() -> Self {
    Self {
      slots: [None, None, None, None],
      cursors: [0; 4],
      active: false,
      paused: false,
      mode: 0,
      program: None,
      bound: false,
    }
  }
}

impl GpuSampler {
  pub(crate) fn new() -> Self {
    Self {
      min_filter: 0x2702,
      mag_filter: 0x2601,
      wrap_s: 0x2901,
      wrap_t: 0x2901,
      wrap_r: 0x2901,
      min_lod: -1000.0,
      max_lod: 1000.0,
      compare_mode: 0,
      compare_func: 0x0203,
      max_anisotropy: 1.0,
      gpu: None,
    }
  }
}

pub struct State {
  buffers: SlotMap<BufferKey, GpuBuffer>,
  /// Vertex data already converted and uploaded for a `FLOAT` attribute.
  vertex_cache: VertexCache,
  shaders: SlotMap<ShaderKey, Shader>,
  programs: SlotMap<ProgramKey, Program>,
  locations: SlotMap<LocationKey, Location>,
  vao: Vao,
  default_vao: Vao,
  vaos: SlotMap<VaoKey, Vao>,
  bound_vao: Option<VaoKey>,
  /// Vertex arrays that have been bound. `isVertexArray` is false before that.
  seen_vaos: HashSet<VaoKey>,
  array_buffer: Option<BufferKey>,
  uniform_buffer: Option<BufferKey>,
  copy_read: Option<BufferKey>,
  copy_write: Option<BufferKey>,
  indexed_uniforms: Vec<Option<IndexedUniform>>,
  pub(crate) framebuffers: SlotMap<crate::fbo::FbKey, crate::fbo::Framebuffer>,
  pub(crate) renderbuffers:
    SlotMap<crate::fbo::RboKey, crate::fbo::Renderbuffer>,
  pub(crate) draw_fbo: Option<crate::fbo::FbKey>,
  pub(crate) read_fbo: Option<crate::fbo::FbKey>,
  /// Draw buffer 0 of the default framebuffer. `BACK` until `drawBuffers`.
  pub(crate) default_draw_buffer: u32,
  /// `readBuffer` source for the default framebuffer. `BACK` until changed.
  pub(crate) default_read_buffer: u32,
  /// Generic attribute values. They stay when a vertex array is bound.
  current: [CurrentAttrib; MAX_ATTRIBS],
  pub(crate) renderbuffer: Option<crate::fbo::RboKey>,
  program: Option<ProgramKey>,
  blend: Blend,
  depth: Depth,
  cull: Cull,
  dither: bool,
  polygon_offset_fill: bool,
  sample_alpha_to_coverage: bool,
  sample_coverage: bool,
  stencil_test: bool,
  pub(crate) stencil_front: StencilFace,
  pub(crate) stencil_back: StencilFace,
  line_width: f32,
  pipelines: HashMap<PipeKey, wgpu::RenderPipeline>,
  extras: Option<Extras>,
  pub(crate) textures: SlotMap<crate::texture::TexKey, crate::texture::Texture>,
  pub(crate) units: [crate::texture::Unit; crate::texture::NAMED_TEXTURE_UNITS],
  pub(crate) samplers: SlotMap<SamplerKey, GpuSampler>,
  pub(crate) sampler_units:
    [Option<SamplerKey>; crate::texture::NAMED_TEXTURE_UNITS],
  /// Every entry is a fence that is already signaled.
  /// Whether each sync is signaled. A sync is signaled once control returns
  /// to the event loop.
  pub(crate) syncs: SlotMap<SyncKey, crate::gl2::Sync>,
  /// `PIXEL_PACK_BUFFER`.
  pack_buffer: Option<BufferKey>,
  pub(crate) pack_reads: Vec<crate::engine::PackRead>,
  pub(crate) queries: SlotMap<QueryKey, GpuQuery>,
  pub(crate) occlusion: Option<QueryKey>,
  pub(crate) occlusion_conservative: Option<QueryKey>,
  pub(crate) primitives_query: Option<QueryKey>,
  feedbacks: SlotMap<FeedbackKey, GpuFeedback>,
  default_feedback: FeedbackKey,
  bound_feedback: FeedbackKey,
  generic_tf_buffer: Option<BufferKey>,
  pub(crate) rasterizer_discard: bool,
  pub(crate) active_texture: usize,
  pub(crate) flip_y: bool,
  pub(crate) premultiply: bool,
  pub(crate) unpack_alignment: u32,
  pub(crate) unpack_row_length: u32,
  pub(crate) unpack_image_height: u32,
  pub(crate) unpack_skip_pixels: u32,
  pub(crate) unpack_skip_rows: u32,
  pub(crate) unpack_skip_images: u32,
}

impl State {
  pub fn new() -> Self {
    let mut feedbacks = SlotMap::with_key();
    let mut initial = GpuFeedback::fresh();
    initial.bound = true;
    let default_feedback = feedbacks.insert(initial);
    Self {
      buffers: SlotMap::with_key(),
      vertex_cache: VertexCache::default(),
      shaders: SlotMap::with_key(),
      programs: SlotMap::with_key(),
      locations: SlotMap::with_key(),
      vao: Vao::default(),
      default_vao: Vao::default(),
      vaos: SlotMap::with_key(),
      bound_vao: None,
      seen_vaos: HashSet::new(),
      array_buffer: None,
      uniform_buffer: None,
      copy_read: None,
      copy_write: None,
      indexed_uniforms: vec![None; MAX_UNIFORM_BUFFER_BINDINGS as usize],
      framebuffers: SlotMap::with_key(),
      renderbuffers: SlotMap::with_key(),
      draw_fbo: None,
      read_fbo: None,
      default_draw_buffer: 0x0405,
      default_read_buffer: 0x0405,
      current: [CurrentAttrib::DEFAULT; MAX_ATTRIBS],
      renderbuffer: None,
      program: None,
      blend: Blend::default(),
      depth: Depth::default(),
      cull: Cull::default(),
      dither: true,
      polygon_offset_fill: false,
      sample_alpha_to_coverage: false,
      sample_coverage: false,
      stencil_test: false,
      stencil_front: StencilFace::default(),
      stencil_back: StencilFace::default(),
      line_width: 1.0,
      pipelines: HashMap::new(),
      extras: None,
      textures: SlotMap::with_key(),
      units: [crate::texture::Unit::default();
        crate::texture::NAMED_TEXTURE_UNITS],
      samplers: SlotMap::with_key(),
      sampler_units: [None; crate::texture::NAMED_TEXTURE_UNITS],
      syncs: SlotMap::with_key(),
      pack_buffer: None,
      pack_reads: Vec::new(),
      queries: SlotMap::with_key(),
      occlusion: None,
      occlusion_conservative: None,
      primitives_query: None,
      feedbacks,
      default_feedback,
      bound_feedback: default_feedback,
      generic_tf_buffer: None,
      rasterizer_discard: false,
      active_texture: 0,
      flip_y: false,
      premultiply: false,
      unpack_alignment: 4,
      unpack_row_length: 0,
      unpack_image_height: 0,
      unpack_skip_pixels: 0,
      unpack_skip_rows: 0,
      unpack_skip_images: 0,
    }
  }

  pub fn set_cap(&mut self, cap: u32, enabled: bool) -> bool {
    match cap {
      BLEND => self.blend.enabled = enabled,
      CULL_FACE => self.cull.enabled = enabled,
      DEPTH_TEST => self.depth.test = enabled,
      DITHER => self.dither = enabled,
      POLYGON_OFFSET_FILL => self.polygon_offset_fill = enabled,
      SAMPLE_ALPHA_TO_COVERAGE => self.sample_alpha_to_coverage = enabled,
      SAMPLE_COVERAGE => self.sample_coverage = enabled,
      STENCIL_TEST => self.stencil_test = enabled,
      _ => return false,
    }
    true
  }

  pub fn cap_enabled(&self, cap: u32) -> Option<bool> {
    Some(match cap {
      BLEND => self.blend.enabled,
      CULL_FACE => self.cull.enabled,
      DEPTH_TEST => self.depth.test,
      DITHER => self.dither,
      POLYGON_OFFSET_FILL => self.polygon_offset_fill,
      SAMPLE_ALPHA_TO_COVERAGE => self.sample_alpha_to_coverage,
      SAMPLE_COVERAGE => self.sample_coverage,
      STENCIL_TEST => self.stencil_test,
      _ => return None,
    })
  }
}

/// One `WEBGL_multi_draw` call. `firsts` are array starts or element byte offsets.
pub(crate) struct MultiDraw {
  pub mode: u32,
  pub counts: Vec<i32>,
  pub firsts: Vec<i32>,
  pub instances: Option<Vec<i32>>,
  pub type_: u32,
  pub elements: bool,
}

impl Engine {
  pub fn create_buffer(&mut self) -> u64 {
    self
      .draw
      .buffers
      .insert(GpuBuffer {
        bytes: Vec::new(),
        target: 0,
        usage: 0x88E4,
        bound: false,
        deleted: false,
      })
      .data()
      .as_ffi()
  }

  pub fn bind_buffer(&mut self, target: u32, buffer: u64) {
    if !self.buffer_target_ok(target) {
      self.set_error(INVALID_ENUM);
      return;
    }
    if !self.claim_buffer_target(buffer, target) {
      return;
    }
    let key = (buffer != 0).then(|| key::<BufferKey>(buffer));
    if target == TRANSFORM_FEEDBACK_BUFFER && self.feedback_is_active() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    match target {
      ARRAY_BUFFER => self.draw.array_buffer = key,
      ELEMENT_ARRAY_BUFFER => self.draw.vao.element = key,
      UNIFORM_BUFFER => self.draw.uniform_buffer = key,
      TRANSFORM_FEEDBACK_BUFFER => self.draw.generic_tf_buffer = key,
      COPY_READ_BUFFER => self.draw.copy_read = key,
      COPY_WRITE_BUFFER => self.draw.copy_write = key,
      PIXEL_PACK_BUFFER => self.draw.pack_buffer = key,
      _ => self.set_error(INVALID_ENUM),
    }
  }

  fn buffer_target_ok(&self, target: u32) -> bool {
    match target {
      ARRAY_BUFFER | ELEMENT_ARRAY_BUFFER => true,
      UNIFORM_BUFFER
      | TRANSFORM_FEEDBACK_BUFFER
      | COPY_READ_BUFFER
      | COPY_WRITE_BUFFER
      | PIXEL_PACK_BUFFER => self.version >= 2,
      _ => false,
    }
  }

  /// Record `target` on a buffer that has none. A different target is
  /// `INVALID_OPERATION` and leaves the binding unchanged. A copy binding
  /// does not record a target and accepts a buffer already bound elsewhere.
  /// `0` unbinds.
  fn claim_buffer_target(&mut self, buffer: u64, target: u32) -> bool {
    if buffer == 0 {
      return true;
    }
    let key = key::<BufferKey>(buffer);
    let Some(stored) = self.draw.buffers.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return false;
    };
    if stored.deleted {
      self.set_error(INVALID_OPERATION);
      return false;
    }
    stored.bound = true;
    if matches!(target, COPY_READ_BUFFER | COPY_WRITE_BUFFER) {
      return true;
    }
    if stored.target == 0 {
      stored.target = target;
      return true;
    }
    if stored.target != target {
      self.set_error(INVALID_OPERATION);
      return false;
    }
    true
  }

  /// Tests upload with `STATIC_DRAW`. The host entry passes the usage enum.
  #[cfg(test)]
  pub fn buffer_data(&mut self, target: u32, data: &[u8]) {
    self.buffer_data_usage(target, data, 0x88E4);
  }

  pub fn buffer_data_usage(&mut self, target: u32, data: &[u8], usage: u32) {
    self.settle_pack_reads();
    let Some(buffer_key) = self.buffer_key(target) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if self.feedback_buffer_locked(buffer_key) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(buffer) = self.draw.buffers.get_mut(buffer_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    buffer.bytes = data.to_vec();
    buffer.usage = usage;
    self.draw.vertex_cache.forget(buffer_key);
  }

  pub fn buffer_parameter(&mut self, target: u32, pname: u32) -> Option<i32> {
    if !self.buffer_target_ok(target) {
      self.set_error(INVALID_ENUM);
      return None;
    }
    let (size, usage) = {
      let Some(buffer) = self.buffer_ref(target) else {
        self.set_error(INVALID_OPERATION);
        return None;
      };
      (buffer.bytes.len(), buffer.usage)
    };
    match pname {
      0x8764 => Some(size.min(i32::MAX as usize) as i32),
      0x8765 => Some(usage as i32),
      _ => {
        self.set_error(INVALID_ENUM);
        None
      }
    }
  }

  pub fn buffer_sub_data(&mut self, target: u32, offset: i32, data: &[u8]) {
    self.settle_pack_reads();
    if offset < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(buffer_key) = self.buffer_key(target) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if self.feedback_buffer_locked(buffer_key) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(buffer) = self.draw.buffers.get_mut(buffer_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let start = offset as usize;
    let end = start.saturating_add(data.len());
    if end > buffer.bytes.len() {
      self.set_error(INVALID_VALUE);
      return;
    }
    buffer.bytes[start..end].copy_from_slice(data);
    self.draw.vertex_cache.forget(buffer_key);
  }

  /// Copy between bound buffer targets. An element-array binding cannot copy
  /// directly to or from another target. A copy binding can. Overlap in one
  /// buffer uses `copy_within`.
  pub fn copy_buffer_sub_data(
    &mut self,
    read_target: u32,
    write_target: u32,
    read_offset: i64,
    write_offset: i64,
    size: i64,
  ) {
    self.settle_pack_reads();
    if !self.buffer_target_ok(read_target)
      || !self.buffer_target_ok(write_target)
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    if read_offset < 0 || write_offset < 0 || size < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(read_key) = self.buffer_key(read_target) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(write_key) = self.buffer_key(write_target) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if self.feedback_buffer_locked(read_key)
      || self.feedback_buffer_locked(write_key)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let neutral = matches!(read_target, COPY_READ_BUFFER | COPY_WRITE_BUFFER)
      || matches!(write_target, COPY_READ_BUFFER | COPY_WRITE_BUFFER);
    if !neutral
      && (read_target == ELEMENT_ARRAY_BUFFER)
        != (write_target == ELEMENT_ARRAY_BUFFER)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let read_off = read_offset as usize;
    let write_off = write_offset as usize;
    let size = size as usize;
    let Some(read_end) = read_off.checked_add(size) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    let Some(write_end) = write_off.checked_add(size) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    if read_key == write_key {
      let Some(buffer) = self.draw.buffers.get_mut(read_key) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if read_end > buffer.bytes.len() || write_end > buffer.bytes.len() {
        self.set_error(INVALID_VALUE);
        return;
      }
      buffer.bytes.copy_within(read_off..read_end, write_off);
      self.draw.vertex_cache.forget(read_key);
      return;
    }
    let Some(source) = self.draw.buffers.get(read_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if read_end > source.bytes.len() {
      self.set_error(INVALID_VALUE);
      return;
    }
    let copied = source.bytes[read_off..read_end].to_vec();
    let Some(dest) = self.draw.buffers.get_mut(write_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if write_end > dest.bytes.len() {
      self.set_error(INVALID_VALUE);
      return;
    }
    dest.bytes[write_off..write_end].copy_from_slice(&copied);
    self.draw.vertex_cache.forget(write_key);
  }

  /// Bytes for `getBufferSubData`. `None` records the GL error and writes nothing.
  pub fn read_buffer_bytes(
    &mut self,
    target: u32,
    src_offset: i64,
    byte_len: usize,
  ) -> Option<Vec<u8>> {
    self.settle_pack_reads();
    if !self.buffer_target_ok(target) {
      self.set_error(INVALID_ENUM);
      return None;
    }
    if src_offset < 0 {
      self.set_error(INVALID_VALUE);
      return None;
    }
    let Some(buffer_key) = self.buffer_key(target) else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    if self.feedback_buffer_locked(buffer_key) {
      self.set_error(INVALID_OPERATION);
      return None;
    }
    let Some(buffer) = self.draw.buffers.get(buffer_key) else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    // A range past the buffer is `INVALID_VALUE`. A missing binding stays
    // `INVALID_OPERATION`, which was recorded above.
    let start = src_offset as usize;
    let Some(end) = start.checked_add(byte_len) else {
      self.set_error(INVALID_VALUE);
      return None;
    };
    if end > buffer.bytes.len() {
      self.set_error(INVALID_VALUE);
      return None;
    }
    Some(buffer.bytes[start..end].to_vec())
  }

  pub(crate) fn pixel_pack_binding(&self) -> u64 {
    self.draw.pack_buffer.map_or(0, |key| key.data().as_ffi())
  }

  /// The bound pixel pack buffer and its length. `None` recorded an error.
  pub(crate) fn pack_target(&mut self) -> Option<(BufferKey, usize)> {
    let found = self.draw.pack_buffer.and_then(|key| {
      let buffer = self.draw.buffers.get(key)?;
      Some((key, buffer.bytes.len()))
    });
    if found.is_none_or(|(key, _)| self.feedback_buffer_locked(key)) {
      self.set_error(INVALID_OPERATION);
      return None;
    }
    found
  }

  /// Writes the texels of `read` that were inside the framebuffer, laid out
  /// by `layout`, at `offset`.
  pub(crate) fn write_pack_read(
    &mut self,
    buffer: BufferKey,
    offset: usize,
    read: &TightRead,
    layout: PackLayout,
    pixel_bytes: usize,
  ) {
    let Some(stored) = self.draw.buffers.get_mut(buffer) else {
      return;
    };
    let inside = [
      read.inside_x,
      read.inside_y,
      read.inside_width,
      read.inside_height,
    ];
    for (at, from) in layout.rows(inside, pixel_bytes) {
      let to = offset + at;
      if let (Some(target), Some(source)) = (
        stored.bytes.get_mut(to..to + from.len()),
        read.pixels.get(from),
      ) {
        target.copy_from_slice(source);
      }
    }
    self.draw.vertex_cache.forget(buffer);
  }

  fn buffer_key(&self, target: u32) -> Option<BufferKey> {
    match target {
      ARRAY_BUFFER => self.draw.array_buffer,
      ELEMENT_ARRAY_BUFFER => self.draw.vao.element,
      UNIFORM_BUFFER => self.draw.uniform_buffer,
      TRANSFORM_FEEDBACK_BUFFER => self.draw.generic_tf_buffer,
      COPY_READ_BUFFER => self.draw.copy_read,
      COPY_WRITE_BUFFER => self.draw.copy_write,
      PIXEL_PACK_BUFFER => self.draw.pack_buffer,
      _ => None,
    }
  }

  pub fn create_shader(&mut self, type_: u32) -> u64 {
    let stage = match type_ {
      VERTEX_SHADER => Stage::Vertex,
      FRAGMENT_SHADER => Stage::Fragment,
      _ => {
        self.set_error(INVALID_ENUM);
        return 0;
      }
    };
    self
      .draw
      .shaders
      .insert(Shader {
        stage,
        source: String::new(),
        compiled: false,
        log: String::new(),
        caps: glsl::ShaderCaps::default(),
        translated: String::new(),
        compiled_source: String::new(),
        pending: None,
        deleted: false,
      })
      .data()
      .as_ffi()
  }

  pub fn shader_source(&mut self, shader: u64, source: &str) {
    let Some(shader) = self.draw.shaders.get_mut(key(shader)) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    // A later `shaderSource` does not replace the last successful compile.
    shader.source = source.to_string();
  }

  pub fn copy_shader_source(&mut self, shader: u64) -> Option<String> {
    match self.draw.shaders.get(key(shader)) {
      Some(shader) => Some(shader.source.clone()),
      None => {
        self.set_error(INVALID_OPERATION);
        None
      }
    }
  }

  pub fn compile_shader(&mut self, shader: u64) {
    let Some(record) = self.draw.shaders.get(key(shader)) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    let source = record.source.clone();
    let stage = record.stage;
    let webgl2 = self.version >= 2;
    let caps = self.shader_caps();
    let job = {
      let source = source.clone();
      glsl::Job::spawn(move || {
        glsl::compile_shader(&source, stage, webgl2, caps)
      })
    };
    let Some(record) = self.draw.shaders.get_mut(key(shader)) else {
      return;
    };
    record.caps = caps;
    record.pending = Some(PendingCompile { job, source });
  }

  /// Waits for the last compile of `shader` and records its result.
  fn settle_shader(&mut self, shader: u64) {
    let Some(record) = self.draw.shaders.get_mut(key(shader)) else {
      return;
    };
    let Some(PendingCompile { job, source }) = record.pending.take() else {
      return;
    };
    match job.wait() {
      Ok(translated) => {
        record.compiled = true;
        record.log.clear();
        record.translated = translated.clone();
        record.compiled_source = source;
      }
      Err(error) => {
        record.compiled = false;
        record.log = error.clone();
        record.translated.clear();
        record.compiled_source.clear();
      }
    }
  }

  fn shader_caps(&self) -> glsl::ShaderCaps {
    glsl::ShaderCaps {
      derivatives: self.caps.standard_derivatives,
      texture_lod: self.caps.shader_texture_lod,
      frag_depth: self.caps.frag_depth,
      draw_buffers: self.caps.draw_buffers,
      max_draw_buffers: self.max_color_attachments,
    }
  }

  #[cfg(test)]
  pub fn shader_compiled(&mut self, shader: u64) -> bool {
    self.settle_shader(shader);
    self
      .draw
      .shaders
      .get(key(shader))
      .is_some_and(|shader| shader.compiled)
  }

  pub fn shader_log(&mut self, shader: u64) -> String {
    self.settle_shader(shader);
    self
      .draw
      .shaders
      .get(key(shader))
      .map(|shader| shader.log.clone())
      .unwrap_or_default()
  }

  pub fn create_program(&mut self) -> u64 {
    self
      .draw
      .programs
      .insert(Program {
        shaders: Vec::new(),
        attrib_bindings: HashMap::new(),
        link_ok: false,
        validated: false,
        log: String::new(),
        generation: 0,
        linked: None,
        pending: None,
        feedback: None,
        deleted: false,
      })
      .data()
      .as_ffi()
  }

  pub fn attach_shader(&mut self, program: u64, shader: u64) {
    let shader_key = key::<ShaderKey>(shader);
    let program_key = key::<ProgramKey>(program);
    let Some(stage) =
      self.draw.shaders.get(shader_key).map(|shader| shader.stage)
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(record) = self.draw.programs.get(program_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let duplicate = record.shaders.iter().any(|attached| {
      self
        .draw
        .shaders
        .get(*attached)
        .is_some_and(|shader| shader.stage == stage)
    }) || record.shaders.contains(&shader_key);
    if duplicate {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if let Some(record) = self.draw.programs.get_mut(program_key) {
      record.shaders.push(shader_key);
    }
  }

  pub fn detach_shader(&mut self, program: u64, shader: u64) {
    let shader_key = key::<ShaderKey>(shader);
    if self.draw.shaders.get(shader_key).is_none() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(record) = self.draw.programs.get_mut(key(program)) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(index) =
      record.shaders.iter().position(|item| *item == shader_key)
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    record.shaders.remove(index);
    self.release_shader(shader_key);
  }

  pub fn bind_attrib_location(&mut self, program: u64, index: u32, name: &str) {
    if name.starts_with("gl_") {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if index as usize >= MAX_ATTRIBS
      || name.chars().count() > glsl::identifier_limit(self.version >= 2)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(program) = self.draw.programs.get_mut(key(program)) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    program.attrib_bindings.insert(name.to_string(), index);
  }

  pub fn link_program(&mut self, program: u64) {
    let program_key = key::<ProgramKey>(program);
    let Some(record) = self.draw.programs.get(program_key) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    if self.feedback_program_locked(program_key) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let shaders = record
      .shaders
      .iter()
      .filter_map(|shader| self.draw.shaders.get(*shader))
      .map(|record| {
        let pending = record.pending.as_ref();
        LinkShader {
          stage: record.stage,
          caps: record.caps,
          source: pending
            .map_or(&record.compiled_source, |pending| &pending.source)
            .clone(),
          compiled: record.compiled,
          job: pending.map(|pending| pending.job.clone()),
        }
      })
      .collect();
    let input = LinkInput {
      shaders,
      bindings: record.attrib_bindings.clone(),
      feedback: record.feedback.clone(),
      webgl2: self.version >= 2,
      point_sprites: self.point_sprites,
      max_vertex_attribs: self.max_vertex_attribs,
      max_fragment_textures: self.max_fragment_textures,
      max_vertex_textures: self.max_vertex_textures,
      max_combined_textures: self.max_combined_textures,
      // A point list takes one inter-stage location, so every draw leaves
      // one free.
      varying_budget: self
        .device
        .limits()
        .max_inter_stage_shader_variables
        .saturating_sub(1),
      // ES 3.0 §2.12.6: each stage reads at most MAX_*_UNIFORM_BLOCKS.
      max_blocks: self.max_uniform_blocks() as usize,
    };
    let job = glsl::Job::spawn(move || {
      link_source(input)
        .map(|linked| std::sync::Mutex::new(Some(Box::new(linked))))
    });
    if let Some(record) = self.draw.programs.get_mut(program_key) {
      record.pending = Some(job);
    }
    // A draw and a uniform setter use the current program's executable, so
    // its link is finished now.
    if self.draw.program == Some(program_key) {
      self.settle_program(program);
    }
  }

  /// Waits for the last link of `program` and records its result.
  fn settle_program(&mut self, program: u64) {
    let program_key = key::<ProgramKey>(program);
    let Some(job) = self
      .draw
      .programs
      .get_mut(program_key)
      .and_then(|record| record.pending.take())
    else {
      return;
    };
    match job.wait() {
      Ok(linked) => {
        let linked = linked.lock().ok().and_then(|mut slot| slot.take());
        if let Some(linked) = linked {
          self.finish_link(program_key, *linked);
        }
      }
      Err(error) => self.fail_link(program_key, error),
    }
  }

  /// Creates the device objects of a link.
  fn finish_link(&mut self, program_key: ProgramKey, linked: LinkedSource) {
    let LinkedSource {
      vs_ir,
      fs_ir,
      flat_ir,
      span,
      uniforms,
      depth_range,
      block_info,
      plan,
      color_targets,
      vertex,
      vs_source,
      outputs,
      draw_mask,
      feedback,
    } = linked;
    let device = self.device.clone();
    let layout_entries = layout_entries(&plan, &block_info);
    let layout = if layout_entries.is_empty() {
      None
    } else {
      Some(
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
          label: Some("yuzuko-webgl"),
          entries: &layout_entries,
        }),
      )
    };
    let uniform = if span == 0 {
      None
    } else {
      Some(device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("yuzuko-webgl-uniform"),
        size: span.div_ceil(16) as u64 * 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
      }))
    };
    let vs = glsl::on_shader_stack(|| {
      device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yuzuko-webgl-vertex"),
        source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(vs_ir)),
      })
    });
    let fs = glsl::on_shader_stack(|| {
      device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yuzuko-webgl-fragment"),
        source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(fs_ir)),
      })
    });
    let fs_no_depth = flat_ir.map(|ir| {
      glsl::on_shader_stack(|| {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
          label: Some("yuzuko-webgl-fragment-no-depth"),
          source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(ir)),
        })
      })
    });
    let sampler_units = vec![0; plan.samplers.len()];
    let block_bindings = plan
      .blocks
      .iter()
      .map(|block| block.default_gl_binding)
      .collect();
    let Some(record) = self.draw.programs.get_mut(program_key) else {
      return;
    };
    record.generation = record.generation.wrapping_add(1);
    record.link_ok = true;
    record.validated = false;
    record.log.clear();
    record.linked = Some(Linked {
      vs,
      fs,
      fs_no_depth,
      layout,
      uniform,
      shadow: vec![0; span as usize],
      dirty: false,
      uniforms,
      inactive_inputs: vertex
        .inputs
        .iter()
        .filter(|input| identifier_count(&vs_source, &input.name) == 1)
        .map(|input| input.location)
        .collect(),
      attrib_inputs: expand_matrix_attributes(&vertex.inputs).into(),
      inputs: vertex.inputs,
      frag_outputs: outputs,
      plan: Rc::new(plan),
      sampler_units,
      block_bindings,
      block_info,
      color_targets,
      draw_mask,
      vertex_id: vertex.vertex_id,
      instance_id: vertex.instance_id,
      vs_source: vs_source.into(),
      feedback: Rc::new(feedback),
      depth_range,
    });
  }

  #[cfg(test)]
  pub fn program_linked(&mut self, program: u64) -> bool {
    self.settle_program(program);
    self
      .draw
      .programs
      .get(key(program))
      .is_some_and(|program| program.link_ok)
  }

  #[cfg(test)]
  pub fn active_uniform(
    &mut self,
    program: u64,
    index: u32,
  ) -> Option<ActiveInfo> {
    self.settle_program(program);
    lookup_active(&self.draw, program, index, true).ok()
  }

  pub fn program_log(&mut self, program: u64) -> String {
    self.settle_program(program);
    self
      .draw
      .programs
      .get(key(program))
      .map(|program| program.log.clone())
      .unwrap_or_default()
  }

  pub fn use_program(&mut self, program: u64) {
    self.settle_program(program);
    let next = if program == 0 {
      None
    } else {
      let key = key::<ProgramKey>(program);
      let Some(record) = self.draw.programs.get(key) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if !record.link_ok {
        self.set_error(INVALID_OPERATION);
        return;
      }
      Some(key)
    };
    if self.feedback_blocks_program(next) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let previous = self.draw.program;
    self.draw.program = next;
    if previous != next
      && let Some(previous) = previous
      && self
        .draw
        .programs
        .get(previous)
        .is_some_and(|program| program.deleted)
    {
      self.destroy_program(previous);
    }
  }

  pub fn attrib_location(&mut self, program: u64, name: &str) -> i32 {
    self.settle_program(program);
    // A name past the identifier limit, or a character GLSL cannot spell,
    // is `INVALID_VALUE` before the program is examined.
    if name.chars().count() > glsl::identifier_limit(self.version >= 2)
      || name
        .chars()
        .any(|ch| !ch.is_ascii_alphanumeric() && ch != '_')
    {
      self.set_error(INVALID_VALUE);
      return -1;
    }
    let Some(record) = self.draw.programs.get(key(program)) else {
      // A deleted program is `INVALID_VALUE`.
      self.set_error(INVALID_VALUE);
      return -1;
    };
    let Some(linked) = record.linked.as_ref() else {
      self.set_error(INVALID_OPERATION);
      return -1;
    };
    linked
      .inputs
      .iter()
      .find(|input| input.name == name)
      .map(|input| input.location as i32)
      .unwrap_or(-1)
  }

  /// Location of a user-defined fragment output. A missing name is -1.
  /// `name` and `name[0]` are the first element. `name[i]` adds `i` when
  /// that element exists. A missing program and an unlinked program are
  /// `INVALID_OPERATION`.
  pub fn frag_data_location(&mut self, program: u64, name: &str) -> i32 {
    self.settle_program(program);
    let found = {
      let Some(record) = self.draw.programs.get(key(program)) else {
        self.set_error(INVALID_OPERATION);
        return -1;
      };
      if !record.link_ok {
        None
      } else {
        record
          .linked
          .as_ref()
          .map(|linked| output_location(&linked.frag_outputs, name))
      }
    };
    let Some(location) = found else {
      self.set_error(INVALID_OPERATION);
      return -1;
    };
    location.unwrap_or(-1)
  }

  pub fn uniform_location(&mut self, program: u64, name: &str) -> u64 {
    self.settle_program(program);
    if uniform_name_rejected(name, self.version >= 2) {
      self.set_error(INVALID_VALUE);
      return 0;
    }
    let program_key = key::<ProgramKey>(program);
    let Some(record) = self.draw.programs.get(program_key) else {
      // A deleted program is `INVALID_VALUE`. A program from another
      // context never reaches this function.
      self.set_error(INVALID_VALUE);
      return 0;
    };
    if !record.link_ok || record.linked.is_none() {
      self.set_error(INVALID_OPERATION);
      return 0;
    }
    let generation = record.generation;
    let Some(linked) = record.linked.as_ref() else {
      self.set_error(INVALID_OPERATION);
      return 0;
    };
    let (base, element, indexed) = split_uniform_name(name);
    let Some(index) = linked.uniforms.iter().position(|uni| uni.name == base)
    else {
      return 0;
    };
    let uni = &linked.uniforms[index];
    if !uni.located || (indexed && !uni.array) || element >= uni.count.max(1) {
      return 0;
    }
    self
      .draw
      .locations
      .insert(Location {
        program: program_key,
        generation,
        index: index as u32,
        element,
      })
      .data()
      .as_ffi()
  }

  pub fn uniform_f(&mut self, location: u64, components: u8, values: &[f32]) {
    self.write_uniform(location, UniformScalars::Float(values), components);
  }

  pub fn uniform_i(&mut self, location: u64, components: u8, values: &[i32]) {
    self.write_uniform(location, UniformScalars::Int(values), components);
  }

  pub fn uniform_u(&mut self, location: u64, components: u8, values: &[u32]) {
    self.write_uniform(location, UniformScalars::Uint(values), components);
  }

  pub fn uniform_matrix(
    &mut self,
    location: u64,
    columns: u8,
    rows: u8,
    transpose: bool,
    values: &[f32],
  ) {
    if transpose {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(location) = self.location(location) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if !self.program_is_current(location.program) {
      return;
    }
    let Some(program) = self.draw.programs.get_mut(location.program) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if program.generation != location.generation {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(linked) = program.linked.as_mut() else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(uni) =
      linked
        .uniforms
        .get(location.index as usize)
        .map(|uni| UniCopy {
          kind: uni.kind,
          boolean: uni.boolean,
          offset: uni.offset,
          count: uni.count.max(1),
          stride: uni.stride,
        })
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let UniKind::Mat {
      columns: got_c,
      rows: got_r,
    } = uni.kind
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if got_c != columns || got_r != rows {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let cells = got_c as usize * got_r as usize;
    let element = location.element as usize;
    // A length that is not one or more whole matrices does not write.
    if cells == 0 || values.is_empty() || !values.len().is_multiple_of(cells) {
      self.set_error(INVALID_VALUE);
      return;
    }
    let sets = values.len() / cells;
    if element >= uni.count as usize || sets > uni.count as usize - element {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !write_matrix(&mut linked.shadow, &uni, element, values) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    linked.dirty = true;
  }

  pub fn vertex_attrib_pointer(
    &mut self,
    index: u32,
    size: i32,
    type_: u32,
    normalized: bool,
    stride: i32,
    offset: i64,
  ) {
    self.attrib_pointer(index, size, type_, normalized, stride, offset, false);
  }

  /// Integer fetch. `FLOAT` and `HALF_FLOAT` are `INVALID_ENUM`.
  pub fn vertex_attrib_i_pointer(
    &mut self,
    index: u32,
    size: i32,
    type_: u32,
    stride: i32,
    offset: i64,
  ) {
    if !matches!(type_, 0x1400..=0x1405) {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.attrib_pointer(index, size, type_, false, stride, offset, true);
  }

  #[allow(clippy::too_many_arguments)]
  fn attrib_pointer(
    &mut self,
    index: u32,
    size: i32,
    type_: u32,
    normalized: bool,
    stride: i32,
    offset: i64,
    integer: bool,
  ) {
    // The stored offset is a signed 32-bit byte offset. A negative value, and
    // one that does not fit, is `INVALID_VALUE` before any buffer check.
    if index as usize >= MAX_ATTRIBS
      || !(1..=4).contains(&size)
      || !(0..=255).contains(&stride)
      || !(0..=i64::from(i32::MAX)).contains(&offset)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    let offset = offset as i32;
    let component = type_size(type_);
    // WebGL 1 rejects desktop integer types. `FIXED` has no component size.
    if component == 0 || (self.version < 2 && matches!(type_, 0x1404 | 0x1405))
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    if offset % component as i32 != 0
      || (stride != 0 && stride % component as i32 != 0)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // A zero offset may describe an unbound buffer. A draw that enables it
    // still fails. A non-zero offset needs a bound `ARRAY_BUFFER`.
    if self.draw.array_buffer.is_none() && offset != 0 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let attrib = &mut self.draw.vao.attribs[index as usize];
    attrib.buffer = self.draw.array_buffer;
    attrib.size = size;
    attrib.type_ = type_;
    attrib.normalized = normalized && !integer;
    attrib.stride = stride;
    attrib.offset = offset;
    attrib.integer = integer;
  }

  pub fn vertex_attrib(
    &mut self,
    index: u32,
    pname: u32,
  ) -> Result<AttribValue, ()> {
    let Some(slot) = usize::try_from(index)
      .ok()
      .filter(|slot| *slot < MAX_ATTRIBS)
    else {
      self.set_error(INVALID_VALUE);
      return Err(());
    };
    let enabled = self.draw.vao.attribs[slot].enabled;
    let size = self.draw.vao.attribs[slot].size;
    let stride = self.draw.vao.attribs[slot].stride;
    let type_ = self.draw.vao.attribs[slot].type_;
    let normalized = self.draw.vao.attribs[slot].normalized;
    let integer = self.draw.vao.attribs[slot].integer;
    let buffer = self.draw.vao.attribs[slot]
      .buffer
      .map(|key| key.data().as_ffi())
      .unwrap_or(0);
    let current = self.draw.current[slot];
    let value = match pname {
      0x8622 => AttribValue::Flag(enabled),
      0x8623 => AttribValue::Number(size),
      0x8624 => AttribValue::Number(stride),
      0x8625 => AttribValue::Number(type_ as i32),
      0x886A => AttribValue::Flag(normalized),
      0x889F => AttribValue::Buffer(buffer),
      0x8626 => AttribValue::Current(current),
      0x88FE => {
        if !self.caps.instanced {
          self.set_error(INVALID_ENUM);
          return Err(());
        }
        AttribValue::Number(self.draw.vao.attribs[slot].divisor as i32)
      }
      0x88FD => {
        if self.version < 2 {
          self.set_error(INVALID_ENUM);
          return Err(());
        }
        AttribValue::Flag(integer)
      }
      0x8645 => {
        self.set_error(INVALID_OPERATION);
        return Err(());
      }
      _ => {
        self.set_error(INVALID_ENUM);
        return Err(());
      }
    };
    Ok(value)
  }

  pub fn vertex_attrib_offset(&mut self, index: u32, pname: u32) -> i32 {
    if pname != 0x8645 {
      self.set_error(INVALID_ENUM);
      return 0;
    }
    if index as usize >= MAX_ATTRIBS {
      self.set_error(INVALID_VALUE);
      return 0;
    }
    self.draw.vao.attribs[index as usize].offset
  }

  pub fn enable_vertex_attrib(&mut self, index: u32) {
    self.set_attrib_enabled(index, true);
  }

  pub fn disable_vertex_attrib(&mut self, index: u32) {
    self.set_attrib_enabled(index, false);
  }

  pub fn vertex_attrib_4f(&mut self, index: u32, values: [f32; 4]) {
    if index as usize >= MAX_ATTRIBS {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.draw.current[index as usize] = CurrentAttrib {
      bits: values.map(f32::to_bits),
      class: AttribClass::Float,
    };
  }

  /// `vertexAttribI4i` and `vertexAttribI4ui`, and their array forms.
  pub fn vertex_attrib_i4(&mut self, index: u32, bits: [u32; 4], signed: bool) {
    if index as usize >= MAX_ATTRIBS {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.draw.current[index as usize] = CurrentAttrib {
      bits,
      class: if signed {
        AttribClass::Int
      } else {
        AttribClass::Uint
      },
    };
  }

  /// Any `GLuint` divisor is stored. An instanced draw fetches
  /// `floor(instance / divisor)`. A divisor other than 0 without instancing
  /// records `INVALID_OPERATION`.
  pub fn vertex_attrib_divisor(&mut self, index: u32, divisor: u32) {
    if !self.caps.instanced && divisor != 0 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if index as usize >= MAX_ATTRIBS {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.draw.vao.attribs[index as usize].divisor = divisor;
  }

  pub fn draw_arrays(&mut self, mode: u32, first: i32, count: i32) {
    self.draw_arrays_instanced(mode, first, count, 1);
  }

  pub fn draw_arrays_instanced(
    &mut self,
    mode: u32,
    first: i32,
    count: i32,
    instances: i32,
  ) {
    self.settle_pack_reads();
    if !self.caps.instanced && instances != 1 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if first < 0 || count < 0 || instances < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    if count == 0 || instances == 0 {
      return;
    }
    // Mode and program are checked before the index list exists. Building
    // `first..first + count` first tries to allocate the whole range.
    if !matches!(mode, 0x0000..=0x0006) {
      self.set_error(INVALID_ENUM);
      return;
    }
    let Some(program_key) = self.draw.program else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(program) = self.draw.programs.get(program_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if !program.link_ok {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if self
      .draw
      .vao
      .attribs
      .iter()
      .any(|attrib| attrib.enabled && attrib.buffer.is_none())
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if count as u32 > MAX_DRAW_VERTICES || instances as u32 > MAX_DRAW_VERTICES
    {
      self.set_error(OUT_OF_MEMORY);
      return;
    }
    let mut indices = Vec::new();
    if indices.try_reserve_exact(count as usize).is_err() {
      self.set_error(OUT_OF_MEMORY);
      return;
    }
    let end = first as u32 + count as u32;
    indices.extend(first as u32..end);
    self.draw_assembled(mode, indices, instances as u32, None);
  }

  pub fn draw_elements(
    &mut self,
    mode: u32,
    count: i32,
    type_: u32,
    offset: i64,
  ) {
    self.draw_elements_instanced(mode, count, type_, offset, 1);
  }

  /// `drawElements` after rejecting `end < start`. An index outside that
  /// range is undefined in GLES and is not scanned.
  pub fn draw_range_elements(
    &mut self,
    mode: u32,
    start: u32,
    end: u32,
    count: i32,
    type_: u32,
    offset: i64,
  ) {
    if end < start {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.draw_elements(mode, count, type_, offset);
  }

  pub fn draw_elements_instanced(
    &mut self,
    mode: u32,
    count: i32,
    type_: u32,
    offset: i64,
    instances: i32,
  ) {
    self.settle_pack_reads();
    if !self.caps.instanced && instances != 1 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if count < 0 || offset < 0 || instances < 0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    let type_size: usize = match type_ {
      0x1401 => 1,
      0x1403 => 2,
      0x1405 if self.caps.element_index_uint => 4,
      _ => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    // GLES leaves a misaligned index offset undefined. WebGL records
    // `INVALID_OPERATION` before the byte range is checked. The offset is a
    // `GLintptr`, so a value above 2^31-1 stays a byte offset.
    if !(offset as u64).is_multiple_of(type_size as u64) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // A count or instance count of 0 does not read indices. An unbound
    // element buffer is still `INVALID_OPERATION`.
    let Some(buffer_key) = self.draw.vao.element else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if count == 0 || instances == 0 {
      return;
    }
    let Some(buffer) = self.draw.buffers.get(buffer_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let start = offset as usize;
    let Some(bytes) = (count as usize).checked_mul(type_size) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(end) = start.checked_add(bytes) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if end > buffer.bytes.len() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let mut indices = Vec::with_capacity(count as usize);
    for index in 0..count as usize {
      let Some(at) = index
        .checked_mul(type_size)
        .and_then(|offset| start.checked_add(offset))
      else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      let Some(value) = read_element(&buffer.bytes, at, type_size) else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      indices.push(value);
    }
    self.draw_assembled(
      mode,
      indices,
      instances as u32,
      Some(ElementRead {
        buffer: buffer_key,
        offset: offset as u64,
        type_,
      }),
    );
  }

  pub fn multi_draw(&mut self, call: MultiDraw) {
    if call.instances.is_some() && !self.caps.instanced {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let draws = call.counts.len();
    if call.firsts.len() != draws
      || call
        .instances
        .as_ref()
        .is_some_and(|values| values.len() != draws)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    for index in 0..draws {
      let instances = call
        .instances
        .as_ref()
        .map(|values| values[index])
        .unwrap_or(1);
      if call.elements {
        self.draw_elements_instanced(
          call.mode,
          call.counts[index],
          call.type_,
          i64::from(call.firsts[index]),
          instances,
        );
      } else {
        self.draw_arrays_instanced(
          call.mode,
          call.firsts[index],
          call.counts[index],
          instances,
        );
      }
    }
  }

  pub fn blend_func(&mut self, src: u32, dst: u32) {
    self.blend_func_separate(src, dst, src, dst);
  }

  pub fn blend_func_separate(
    &mut self,
    src_rgb: u32,
    dst_rgb: u32,
    src_a: u32,
    dst_a: u32,
  ) {
    // `SRC_ALPHA_SATURATE` is a source factor. A destination factor records
    // `INVALID_ENUM` until `WEBGL_blend_func_extended` is enabled.
    if blend_factor(src_rgb).is_none()
      || blend_factor(dst_rgb).is_none()
      || blend_factor(src_a).is_none()
      || blend_factor(dst_a).is_none()
      || dst_rgb == 0x0308
      || dst_a == 0x0308
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.draw.blend.src_rgb = src_rgb;
    self.draw.blend.dst_rgb = dst_rgb;
    self.draw.blend.src_a = src_a;
    self.draw.blend.dst_a = dst_a;
  }

  pub fn blend_equation(&mut self, equation: u32) {
    self.blend_equation_separate(equation, equation);
  }

  pub fn blend_equation_separate(&mut self, rgb: u32, alpha: u32) {
    let minmax = self.caps.blend_minmax;
    if blend_op(rgb, minmax).is_none() || blend_op(alpha, minmax).is_none() {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.draw.blend.eq_rgb = rgb;
    self.draw.blend.eq_a = alpha;
  }

  pub fn blend_color(&mut self, red: f32, green: f32, blue: f32, alpha: f32) {
    self.draw.blend.color = [red, green, blue, alpha];
  }

  pub fn depth_func(&mut self, func: u32) {
    if compare(func).is_none() {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.draw.depth.func = func;
  }

  pub fn depth_mask(&mut self, write: bool) {
    self.depth_mask = write;
  }

  pub fn stencil_func(&mut self, func: u32, reference: i32, mask: u32) {
    self.stencil_func_separate(0x0408, func, reference, mask);
  }

  pub fn stencil_func_separate(
    &mut self,
    face: u32,
    func: u32,
    reference: i32,
    mask: u32,
  ) {
    if !is_stencil_face(face) || compare(func).is_none() {
      self.set_error(INVALID_ENUM);
      return;
    }
    let reference = reference.clamp(0, 255);
    self.write_stencil_face(face, |stored| {
      stored.func = func;
      stored.reference = reference;
      stored.value_mask = mask;
    });
  }

  pub fn stencil_mask(&mut self, mask: u32) {
    self.stencil_mask_separate(0x0408, mask);
  }

  pub fn stencil_mask_separate(&mut self, face: u32, mask: u32) {
    if !is_stencil_face(face) {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.write_stencil_face(face, |stored| stored.write_mask = mask);
  }

  pub fn stencil_op(&mut self, fail: u32, zfail: u32, zpass: u32) {
    self.stencil_op_separate(0x0408, fail, zfail, zpass);
  }

  pub fn stencil_op_separate(
    &mut self,
    face: u32,
    fail: u32,
    zfail: u32,
    zpass: u32,
  ) {
    if !is_stencil_face(face)
      || stencil_operation(fail).is_none()
      || stencil_operation(zfail).is_none()
      || stencil_operation(zpass).is_none()
    {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.write_stencil_face(face, |stored| {
      stored.fail = fail;
      stored.zfail = zfail;
      stored.zpass = zpass;
    });
  }

  fn write_stencil_face(
    &mut self,
    face: u32,
    apply: impl Fn(&mut StencilFace),
  ) {
    if face != 0x0405 {
      apply(&mut self.draw.stencil_front);
    }
    if face != 0x0404 {
      apply(&mut self.draw.stencil_back);
    }
  }

  pub fn create_vertex_array(&mut self) -> u64 {
    if !self.caps.vertex_array {
      self.set_error(INVALID_OPERATION);
      return 0;
    }
    self.draw.vaos.insert(Vao::default()).data().as_ffi()
  }

  pub fn bind_vertex_array(&mut self, array: u64) {
    if !self.caps.vertex_array {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.save_vao();
    if array == 0 {
      self.draw.bound_vao = None;
      self.draw.vao = self.draw.default_vao.clone();
      return;
    }
    let key = key::<VaoKey>(array);
    if self.draw.vaos.get(key).is_none() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.draw.seen_vaos.insert(key);
    self.draw.bound_vao = Some(key);
    self.draw.vao = self.draw.vaos[key].clone();
  }

  pub fn uniform_block_index(&mut self, program: u64, name: &str) -> u32 {
    self.settle_program(program);
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return 0xFFFF_FFFF;
    }
    let Some(record) = self.draw.programs.get(key(program)) else {
      self.set_error(INVALID_OPERATION);
      return 0xFFFF_FFFF;
    };
    let Some(linked) = record.linked.as_ref() else {
      return 0xFFFF_FFFF;
    };
    linked
      .plan
      .blocks
      .iter()
      .position(|block| block_api_name(&block.name) == name)
      .map(|index| index as u32)
      .unwrap_or(0xFFFF_FFFF)
  }

  pub fn uniform_block_binding(
    &mut self,
    program: u64,
    index: u32,
    binding: u32,
  ) {
    self.settle_program(program);
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(record) = self.draw.programs.get_mut(key(program)) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(linked) = record.linked.as_mut() else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(slot) = linked.block_bindings.get_mut(index as usize) else {
      self.set_error(INVALID_VALUE);
      return;
    };
    if binding >= MAX_UNIFORM_BUFFER_BINDINGS {
      self.set_error(INVALID_VALUE);
      return;
    }
    *slot = binding;
  }

  pub fn indexed_parameter(
    &mut self,
    target: u32,
    index: u32,
  ) -> IndexedParameter {
    const BINDING: u32 = 0x8A28;
    const START: u32 = 0x8A29;
    const SIZE: u32 = 0x8A2A;
    const TF_BINDING: u32 = 0x8C8F;
    const TF_START: u32 = 0x8C84;
    const TF_SIZE: u32 = 0x8C85;
    if matches!(target, TF_BINDING | TF_START | TF_SIZE) {
      if index >= 4 {
        self.set_error(INVALID_VALUE);
        return IndexedParameter::Missing;
      }
      let Some(tf) = self.draw.feedbacks.get(self.draw.bound_feedback) else {
        return IndexedParameter::Missing;
      };
      let Some(slot) = tf.slots[index as usize] else {
        return match target {
          TF_BINDING => IndexedParameter::Buffer(0),
          _ => IndexedParameter::Number(0),
        };
      };
      return match target {
        TF_BINDING => IndexedParameter::Buffer(slot.buffer.data().as_ffi()),
        TF_START => IndexedParameter::Number(slot.offset as i32),
        _ => {
          let size = match slot.size {
            Some(size) => size,
            None => self
              .draw
              .buffers
              .get(slot.buffer)
              .map(|buffer| {
                buffer.bytes.len().saturating_sub(slot.offset as usize)
              })
              .unwrap_or(0) as u32,
          };
          IndexedParameter::Number(size as i32)
        }
      };
    }
    if !matches!(target, BINDING | START | SIZE) {
      self.set_error(INVALID_ENUM);
      return IndexedParameter::Missing;
    }
    if index >= MAX_UNIFORM_BUFFER_BINDINGS {
      self.set_error(INVALID_VALUE);
      return IndexedParameter::Missing;
    }
    let Some(indexed) = self.draw.indexed_uniforms[index as usize].clone()
    else {
      return match target {
        BINDING => IndexedParameter::Buffer(0),
        _ => IndexedParameter::Number(0),
      };
    };
    match target {
      BINDING => IndexedParameter::Buffer(indexed.buffer.data().as_ffi()),
      START => IndexedParameter::Number(indexed.offset as i32),
      _ => {
        let size = match indexed.size {
          Some(size) => size,
          None => self
            .draw
            .buffers
            .get(indexed.buffer)
            .map(|buffer| {
              buffer.bytes.len().saturating_sub(indexed.offset as usize)
            })
            .unwrap_or(0) as u32,
        };
        IndexedParameter::Number(size as i32)
      }
    }
  }

  pub fn uniform_indices(
    &mut self,
    program: u64,
    names: &[String],
  ) -> UniformQuery {
    let Some(linked) = self.linked_program(program) else {
      return UniformQuery::Missing;
    };
    let indices = names
      .iter()
      .map(|name| uniform_index(&linked.uniforms, name))
      .collect();
    UniformQuery::Uints(indices)
  }

  pub fn active_uniform_block_name(
    &mut self,
    program: u64,
    index: u32,
  ) -> UniformQuery {
    let name = {
      let Some(linked) = self.linked_program(program) else {
        return UniformQuery::Missing;
      };
      linked
        .plan
        .blocks
        .get(index as usize)
        .map(|block| block_api_name(&block.name))
    };
    match name {
      Some(name) => UniformQuery::Text(name),
      None => {
        self.set_error(INVALID_VALUE);
        UniformQuery::Missing
      }
    }
  }

  pub fn active_uniform_block_parameter(
    &mut self,
    program: u64,
    index: u32,
    pname: u32,
  ) -> UniformQuery {
    const BINDING: u32 = 0x8A3F;
    const DATA_SIZE: u32 = 0x8A40;
    const ACTIVE_UNIFORMS: u32 = 0x8A42;
    const ACTIVE_INDICES: u32 = 0x8A43;
    const REFERENCED_BY_VERTEX: u32 = 0x8A44;
    const REFERENCED_BY_FRAGMENT: u32 = 0x8A46;
    // `UNIFORM_BLOCK_NAME_LENGTH` is the desktop enum 0x8A41. WebGL
    // omits it, so that pname records `INVALID_ENUM`.
    if !matches!(
      pname,
      BINDING
        | DATA_SIZE
        | ACTIVE_UNIFORMS
        | ACTIVE_INDICES
        | REFERENCED_BY_VERTEX
        | REFERENCED_BY_FRAGMENT
    ) {
      self.set_error(INVALID_ENUM);
      return UniformQuery::Missing;
    }
    let queried = {
      let Some(linked) = self.linked_program(program) else {
        return UniformQuery::Missing;
      };
      linked.plan.blocks.get(index as usize).map(|_| {
        let info = linked
          .block_info
          .get(index as usize)
          .copied()
          .unwrap_or_default();
        let indices: Vec<u32> = linked
          .uniforms
          .iter()
          .enumerate()
          .filter(|(_, uni)| uni.block == Some(index as usize))
          .map(|(at, _)| at as u32)
          .collect();
        match pname {
          BINDING => UniformQuery::Number(
            linked
              .block_bindings
              .get(index as usize)
              .copied()
              .unwrap_or(0) as i32,
          ),
          DATA_SIZE => UniformQuery::Number(info.size as i32),
          ACTIVE_UNIFORMS => UniformQuery::Number(indices.len() as i32),
          REFERENCED_BY_VERTEX => UniformQuery::Bool(info.vertex),
          REFERENCED_BY_FRAGMENT => UniformQuery::Bool(info.fragment),
          _ => UniformQuery::Uints(indices),
        }
      })
    };
    match queried {
      Some(value) => value,
      None => {
        self.set_error(INVALID_VALUE);
        UniformQuery::Missing
      }
    }
  }

  pub fn active_uniforms(
    &mut self,
    program: u64,
    indices: &[u32],
    pname: u32,
  ) -> UniformQuery {
    const TYPE: u32 = 0x8A37;
    const SIZE: u32 = 0x8A38;
    const BLOCK_INDEX: u32 = 0x8A3A;
    const OFFSET: u32 = 0x8A3B;
    const ARRAY_STRIDE: u32 = 0x8A3C;
    const MATRIX_STRIDE: u32 = 0x8A3D;
    const ROW_MAJOR: u32 = 0x8A3E;
    // `UNIFORM_NAME_LENGTH` is the desktop enum 0x8A39. WebGL omits it,
    // so that pname records `INVALID_ENUM`.
    if !matches!(
      pname,
      TYPE
        | SIZE
        | BLOCK_INDEX
        | OFFSET
        | ARRAY_STRIDE
        | MATRIX_STRIDE
        | ROW_MAJOR
    ) {
      self.set_error(INVALID_ENUM);
      return UniformQuery::Missing;
    }
    let numbers = {
      let Some(linked) = self.linked_program(program) else {
        return UniformQuery::Missing;
      };
      let mut numbers = Vec::with_capacity(indices.len());
      for index in indices {
        let Some(uni) = linked.uniforms.get(*index as usize) else {
          numbers.clear();
          break;
        };
        let value = match pname {
          TYPE => {
            uniform_type(uni.kind, uni.boolean, &linked.plan.samplers) as i32
          }
          SIZE => uni.count.max(1) as i32,
          BLOCK_INDEX => block_index_of(uni),
          // A uniform outside a block has no offset or stride.
          OFFSET if uni.block.is_some() => uni.offset as i32,
          ARRAY_STRIDE if uni.block.is_some() => uni.stride as i32,
          // std140 puts each column of a matrix at a multiple of 16.
          MATRIX_STRIDE if uni.block.is_some() => {
            if matches!(uni.kind, UniKind::Mat { .. }) {
              16
            } else {
              0
            }
          }
          OFFSET | ARRAY_STRIDE | MATRIX_STRIDE => -1,
          ROW_MAJOR => i32::from(uni.row_major),
          _ => 0,
        };
        numbers.push(value);
      }
      if numbers.len() == indices.len() {
        Some(numbers)
      } else {
        None
      }
    };
    let Some(numbers) = numbers else {
      self.set_error(INVALID_VALUE);
      return UniformQuery::Missing;
    };
    if pname == ROW_MAJOR {
      UniformQuery::Bools(numbers.into_iter().map(|value| value != 0).collect())
    } else if matches!(
      pname,
      BLOCK_INDEX | OFFSET | ARRAY_STRIDE | MATRIX_STRIDE
    ) {
      UniformQuery::Ints(numbers)
    } else {
      UniformQuery::Uints(
        numbers.into_iter().map(|value| value as u32).collect(),
      )
    }
  }

  fn linked_program(&mut self, program: u64) -> Option<&Linked> {
    self.settle_program(program);
    let present = self
      .draw
      .programs
      .get(key(program))
      .map(|record| record.linked.is_some());
    match present {
      None | Some(false) => {
        self.set_error(INVALID_OPERATION);
        None
      }
      Some(true) => self.draw.programs.get(key(program))?.linked.as_ref(),
    }
  }

  pub fn bind_buffer_base(&mut self, target: u32, index: u32, buffer: u64) {
    self.bind_buffer_range(target, index, buffer, 0, -1);
  }

  pub fn bind_buffer_range(
    &mut self,
    target: u32,
    index: u32,
    buffer: u64,
    offset: i32,
    size: i32,
  ) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if target == TRANSFORM_FEEDBACK_BUFFER {
      self.bind_feedback_range(index, buffer, offset, size);
      return;
    }
    if target != UNIFORM_BUFFER {
      self.set_error(INVALID_ENUM);
      return;
    }
    if index >= MAX_UNIFORM_BUFFER_BINDINGS
      || offset < 0
      || (size < 0 && size != -1)
    {
      self.set_error(INVALID_VALUE);
      return;
    }
    // Only the offset has to be a multiple of the alignment.
    if !(offset as u32).is_multiple_of(self.uniform_offset_alignment.max(1)) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if !self.claim_buffer_target(buffer, target) {
      return;
    }
    let stored = if buffer == 0 {
      None
    } else {
      Some(IndexedUniform {
        buffer: key::<BufferKey>(buffer),
        offset: offset as u32,
        size: (size >= 0).then_some(size as u32),
      })
    };
    self.draw.indexed_uniforms[index as usize] = stored;
    // A uniform block reads the indexed slot. `bufferData` writes the
    // generic binding, and this call sets both. `bindBuffer` leaves the slot.
    self.draw.uniform_buffer = (buffer != 0).then(|| key::<BufferKey>(buffer));
  }

  fn save_vao(&mut self) {
    if let Some(key) = self.draw.bound_vao {
      if let Some(slot) = self.draw.vaos.get_mut(key) {
        *slot = self.draw.vao.clone();
      }
    } else {
      self.draw.default_vao = self.draw.vao.clone();
    }
  }

  /// WebGL 2 §5.24: each active uniform block reads a bound buffer range
  /// at least as large as its data size.
  /// `MAX_VERTEX_UNIFORM_BLOCKS` and `MAX_FRAGMENT_UNIFORM_BLOCKS`: 12, or
  /// fewer when the device holds fewer uniform buffers per stage. The
  /// default uniforms and the integer sampler state take two.
  pub(crate) fn max_uniform_blocks(&self) -> u32 {
    self
      .device
      .limits()
      .max_uniform_buffers_per_shader_stage
      .saturating_sub(2)
      .min(12)
  }

  fn uniform_blocks_backed(&self, bindings: &[u32], sizes: &[u32]) -> bool {
    bindings.iter().zip(sizes).all(|(point, size)| {
      if *size == 0 {
        return true;
      }
      let Some(Some(indexed)) = self.draw.indexed_uniforms.get(*point as usize)
      else {
        return false;
      };
      let stored = self
        .draw
        .buffers
        .get(indexed.buffer)
        .map(|buffer| {
          buffer.bytes.len().saturating_sub(indexed.offset as usize)
        })
        .unwrap_or(0);
      let available = match indexed.size {
        Some(range) => stored.min(range as usize),
        None => stored,
      };
      available >= *size as usize
    })
  }

  fn uniform_gpu(
    &self,
    device: &wgpu::Device,
    point: u32,
  ) -> Option<wgpu::Buffer> {
    let indexed = self.draw.indexed_uniforms.get(point as usize)?.as_ref()?;
    let bytes = &self.draw.buffers.get(indexed.buffer)?.bytes;
    let start = indexed.offset as usize;
    if start > bytes.len() {
      return None;
    }
    let end = indexed
      .size
      .map(|size| start.saturating_add(size as usize))
      .unwrap_or(bytes.len())
      .min(bytes.len());
    let mut data = bytes[start..end].to_vec();
    if data.is_empty() {
      return None;
    }
    data.resize(data.len().div_ceil(16) * 16, 0);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-webgl-ubo"),
      size: data.len() as u64,
      usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
      mapped_at_creation: true,
    });
    {
      let Ok(mut mapped) = buffer.slice(..).get_mapped_range_mut() else {
        return None;
      };
      mapped.copy_from_slice(&data);
    }
    buffer.unmap();
    Some(buffer)
  }

  pub fn cull_face(&mut self, mode: u32) {
    if !matches!(mode, 0x0404 | 0x0405 | 0x0408) {
      self.set_error(INVALID_ENUM);
      return;
    }
    self.draw.cull.face = mode;
  }

  pub fn front_face(&mut self, mode: u32) {
    match mode {
      0x0900 => self.draw.cull.cw = true,
      0x0901 => self.draw.cull.cw = false,
      _ => self.set_error(INVALID_ENUM),
    }
  }

  pub fn line_width(&mut self, width: f32) {
    // `NaN <= 0` is false. A non-finite width is still `INVALID_VALUE`, and
    // the stored width stays.
    if !width.is_finite() || width <= 0.0 {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.draw.line_width = width;
  }

  fn buffer_ref(&self, target: u32) -> Option<&GpuBuffer> {
    self.draw.buffers.get(self.buffer_key(target)?)
  }

  fn fail_link(&mut self, program: ProgramKey, message: &str) {
    let Some(record) = self.draw.programs.get_mut(program) else {
      return;
    };
    record.link_ok = false;
    record.validated = false;
    record.log = message.to_string();
    record.linked = None;
    record.generation = record.generation.wrapping_add(1);
  }

  fn set_attrib_enabled(&mut self, index: u32, enabled: bool) {
    if index as usize >= MAX_ATTRIBS {
      self.set_error(INVALID_VALUE);
      return;
    }
    self.draw.vao.attribs[index as usize].enabled = enabled;
  }

  fn location(&self, location: u64) -> Option<Location> {
    let location = self.draw.locations.get(key(location))?;
    Some(Location {
      program: location.program,
      generation: location.generation,
      index: location.index,
      element: location.element,
    })
  }

  fn program_is_current(&mut self, program: ProgramKey) -> bool {
    if self.draw.program == Some(program) {
      true
    } else {
      self.set_error(INVALID_OPERATION);
      false
    }
  }

  fn write_uniform(
    &mut self,
    location: u64,
    values: UniformScalars<'_>,
    components: u8,
  ) {
    let len = values.len();
    if components == 0 || len == 0 || !len.is_multiple_of(components as usize) {
      self.set_error(INVALID_VALUE);
      return;
    }
    let Some(location) = self.location(location) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if !self.program_is_current(location.program) {
      return;
    }
    let Some(program) = self.draw.programs.get_mut(location.program) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if program.generation != location.generation {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(linked) = program.linked.as_mut() else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let Some(uni) = linked
      .uniforms
      .get(location.index as usize)
      .and_then(Uni::copied_kind)
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let element = location.element as usize;
    if element >= uni.count as usize {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if let UniKind::Sampler { index } = uni.kind {
      let UniformScalars::Int(values) = values else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if components != 1 {
        self.set_error(INVALID_OPERATION);
        return;
      }
      let room = uni.count as usize - element;
      if values.len() > room {
        self.set_error(INVALID_OPERATION);
        return;
      }
      for (offset, unit) in values.iter().copied().enumerate() {
        if unit < 0 || unit as u32 >= self.max_combined_textures {
          self.set_error(INVALID_VALUE);
          return;
        }
        if let Some(slot) =
          linked.sampler_units.get_mut(index + element + offset)
        {
          *slot = unit;
        }
      }
      return;
    }
    if matches!(values, UniformScalars::Uint(_))
      && !matches!(uni.kind, UniKind::U32 { .. })
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let got = match uni.kind {
      UniKind::F32 { components }
      | UniKind::I32 { components }
      | UniKind::U32 { components } => components,
      UniKind::Mat { .. } | UniKind::Sampler { .. } => {
        self.set_error(INVALID_OPERATION);
        return;
      }
    };
    if got != components {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let sets = (len / components as usize).min(uni.count as usize - element);
    for set in 0..sets {
      let at =
        uni.offset as usize + (element + set) * uni.stride.max(1) as usize;
      for component in 0..components as usize {
        let src = set * components as usize + component;
        let bytes = uniform_bytes(&uni, &values, src);
        let start = at + component * 4;
        if start + 4 > linked.shadow.len() {
          self.set_error(INVALID_OPERATION);
          return;
        }
        linked.shadow[start..start + 4].copy_from_slice(&bytes);
      }
    }
    linked.dirty = true;
  }

  pub fn read_uniform(&mut self, program: u64, location: u64) -> UniformRead {
    self.settle_program(program);
    let Some(location) = self.location(location) else {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    };
    if location.program.data().as_ffi() != program {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    };
    let Some(program) = self.draw.programs.get(location.program) else {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    };
    if program.generation != location.generation {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    }
    let Some(linked) = program.linked.as_ref() else {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    };
    let Some(uni) = linked
      .uniforms
      .get(location.index as usize)
      .and_then(Uni::copied_kind)
    else {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    };
    if let UniKind::Sampler { index } = uni.kind {
      let at = index + location.element as usize;
      let unit = linked.sampler_units.get(at).copied().unwrap_or(0);
      return UniformRead::Sampler(unit);
    }
    let element = location.element as usize;
    if element >= uni.count as usize {
      self.set_error(INVALID_OPERATION);
      return UniformRead::Invalid;
    }
    // One location is one array element.
    read_uniform_at(&linked.shadow, &uni, element, 1)
  }

  pub fn validate_program(&mut self, program: u64) {
    self.settle_program(program);
    let Some(record) = self.draw.programs.get_mut(key(program)) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    record.validated = record.link_ok;
  }

  /// `elements` is the element buffer range `indices` came from.
  fn draw_assembled(
    &mut self,
    mode: u32,
    indices: Vec<u32>,
    instances: u32,
    elements: Option<ElementRead>,
  ) {
    let Some(assembled) = assemble(mode, &indices) else {
      self.set_error(INVALID_ENUM);
      return;
    };
    if assembled.is_empty() {
      return;
    }
    let Some(program_key) = self.draw.program else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let [near, far] = self.depth_range;
    if let Some(linked) = self
      .draw
      .programs
      .get_mut(program_key)
      .and_then(|program| program.linked.as_mut())
    {
      for &(offset, which) in &linked.depth_range {
        let value = match which {
          DepthField::Near => near,
          DepthField::Far => far,
          DepthField::Diff => far - near,
        };
        let start = offset as usize;
        if let Some(slot) = linked.shadow.get_mut(start..start + 4)
          && slot != value.to_le_bytes()
        {
          slot.copy_from_slice(&value.to_le_bytes());
          linked.dirty = true;
        }
      }
    }
    let Some(program) = self.draw.programs.get(program_key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if !program.link_ok {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let generation = program.generation;
    let Some(linked) = program.linked.as_ref() else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let inputs = linked.attrib_inputs.clone();
    let vs = linked.vs.clone();
    let fs_depth = linked.fs.clone();
    let fs_flat = linked.fs_no_depth.clone();
    let layout = linked.layout.clone();
    let uniform = linked.uniform.clone();
    let plan = linked.plan.clone();
    let sampler_units = linked.sampler_units.clone();
    let block_bindings = linked.block_bindings.clone();
    let block_sizes: Vec<u32> =
      linked.block_info.iter().map(|info| info.size).collect();
    let color_targets = linked.color_targets;
    let fragment_mask = linked.draw_mask;
    let vertex_id = linked.vertex_id;
    let vs_source = linked.vs_source.clone();
    let inactive_inputs = linked.inactive_inputs.clone();
    let feedback = linked.feedback.clone();
    let dirty = linked.dirty;
    if dirty
      && let (Some(buffer), Some(record)) = (
        uniform.clone(),
        self
          .draw
          .programs
          .get_mut(program_key)
          .and_then(|program| program.linked.as_mut()),
      )
    {
      // The copy is recorded with the draws, so a draw recorded earlier keeps
      // the values it was made with.
      record.dirty = false;
      let staging = (!record.shadow.is_empty()).then(|| {
        upload_bytes(&self.device, &record.shadow, wgpu::BufferUsages::COPY_SRC)
      });
      if let Some(staging) = staging {
        let size = staging.size();
        self
          .pending_encoder()
          .copy_buffer_to_buffer(&staging, 0, &buffer, 0, size);
      }
    }
    // The stencil side and transform feedback read the fetched vertices.
    let keep_data =
      self.draw.stencil_test || self.active_feedback_key().is_some();
    // Indices read from an element buffer, or `first..first + n` when this
    // draw reads its vertices in order.
    let order = match elements {
      Some(read) => Some(VertexOrder::Elements {
        buffer: read.buffer,
        offset: read.offset,
        type_: read.type_,
        mode,
      }),
      None => assembled
        .first()
        .copied()
        .filter(|&first| {
          assembled
            .iter()
            .enumerate()
            .all(|(at, &index)| index == first.wrapping_add(at as u32))
        })
        .map(|first| VertexOrder::Range { first }),
    };
    let attribs = self.draw.vao.attribs;
    let current = self.draw.current;
    // An enabled attribute with no buffer fails the draw even when the
    // current program does not read it. A short buffer is checked only for
    // an attribute that program reads.
    if attribs
      .iter()
      .any(|attrib| attrib.enabled && attrib.buffer.is_none())
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let mut steps = [255u8; MAX_ATTRIBS];
    let mut fetched = Vec::new();
    for input in inputs.iter() {
      let location = input.location as usize;
      if location >= MAX_ATTRIBS {
        self.set_error(INVALID_OPERATION);
        return;
      }
      let attrib = attribs[location];
      // A disabled attribute reads the current value for every vertex, so it
      // is one element per instance rather than one per vertex.
      let instanced = attrib.divisor > 0 || !attrib.enabled;
      let count = if instanced {
        instances
      } else {
        assembled.len() as u32
      };
      let bytes = attrib
        .buffer
        .and_then(|key| self.draw.buffers.get(key))
        .map(|buffer| buffer.bytes.as_slice());
      if attrib.enabled && bytes.is_none() {
        self.set_error(INVALID_OPERATION);
        return;
      }
      let shader_components = components(&input.type_name);
      let integer_shader = integer_attribute(&input.type_name);
      // WebGL 2 §5.13: the pointer or the generic value must have the
      // input's type: float, signed integer, or unsigned integer.
      let source_class = if !attrib.enabled {
        current[location].class
      } else if !attrib.integer {
        AttribClass::Float
      } else if matches!(attrib.type_, 0x1400 | 0x1402 | 0x1404) {
        AttribClass::Int
      } else {
        AttribClass::Uint
      };
      if self.version >= 2
        && source_class != shader_class(&input.type_name)
        && !inactive_inputs.contains(&input.location)
      {
        self.set_error(INVALID_OPERATION);
        return;
      }
      // A `FLOAT` attribute read by a float input is copied as bytes. This is
      // the common case, and a draw of a large mesh spends its time here.
      // Vertices read in order or through an element buffer are uploaded once
      // and reused until either buffer changes, unless this draw also reads
      // them on the CPU.
      if attrib.enabled && attrib.type_ == FLOAT && !integer_shader {
        let cache_key = match (instanced || keep_data, order, attrib.buffer) {
          (false, Some(order), Some(buffer)) => Some(VertexCacheKey {
            buffer,
            offset: attrib.offset,
            stride: attrib.stride,
            size: attrib.size,
            components: shader_components,
            order,
            count,
          }),
          _ => None,
        };
        let cached = cache_key.and_then(|key| self.draw.vertex_cache.get(&key));
        let mut data = Vec::new();
        let uploaded = if cached.is_some() {
          cached
        } else {
          if !try_reserve_vertices(&mut data, count as usize, shader_components)
          {
            self.set_error(OUT_OF_MEMORY);
            return;
          }
          copy_float_attribute(
            &mut data,
            bytes.unwrap_or(&[]),
            attrib,
            shader_components,
            count,
            |slot| {
              if instanced {
                slot / attrib.divisor.max(1)
              } else {
                assembled[slot as usize]
              }
            },
          );
          cache_key.filter(|_| !data.is_empty()).map(|key| {
            let buffer = upload_vertices(&self.device, &data);
            self.draw.vertex_cache.insert(key, buffer.clone());
            data = Vec::new();
            buffer
          })
        };
        steps[location] = u8::from(instanced);
        fetched.push(Fetched {
          location: input.location,
          format: vertex_format(&input.type_name),
          step: if instanced {
            wgpu::VertexStepMode::Instance
          } else {
            wgpu::VertexStepMode::Vertex
          },
          data,
          uploaded,
        });
        continue;
      }
      let mut data = Vec::new();
      if !try_reserve_vertices(&mut data, count as usize, shader_components) {
        self.set_error(OUT_OF_MEMORY);
        return;
      }
      for slot in 0..count {
        let source = if instanced {
          slot / attrib.divisor.max(1)
        } else {
          assembled[slot as usize]
        };
        if attrib.enabled && attrib.integer && integer_shader {
          let raw = fetch_integer(
            bytes.unwrap_or(&[]),
            attrib.offset,
            attrib.stride,
            source,
            attrib.size,
            attrib.type_,
          );
          for component in raw.iter().take(shader_components) {
            data.extend(component.to_le_bytes());
          }
          continue;
        }
        // A generic value is uploaded as the bits it was set with, which
        // the check above matched to the input's type.
        if !attrib.enabled {
          for component in current[location].bits.iter().take(shader_components)
          {
            data.extend(component.to_le_bytes());
          }
          continue;
        }
        let value = fetch(
          bytes.unwrap_or(&[]),
          attrib.offset,
          attrib.stride,
          source,
          attrib.size,
          attrib.type_,
          attrib.normalized,
        );
        for component in value.iter().take(shader_components) {
          data.extend(component.to_le_bytes());
        }
      }
      steps[location] = u8::from(instanced);
      fetched.push(Fetched {
        location: input.location,
        format: vertex_format(&input.type_name),
        step: if instanced {
          wgpu::VertexStepMode::Instance
        } else {
          wgpu::VertexStepMode::Vertex
        },
        data,
        uploaded: None,
      });
    }
    if let Some(location) = vertex_id {
      if location as usize >= MAX_ATTRIBS {
        self.set_error(INVALID_OPERATION);
        return;
      }
      // `assembled` is the element index, or `first + i` for drawArrays.
      let mut data = Vec::new();
      if !try_reserve_vertices(&mut data, assembled.len(), 1) {
        self.set_error(OUT_OF_MEMORY);
        return;
      }
      for index in &assembled {
        data.extend((*index as i32).to_le_bytes());
      }
      steps[location as usize] = 0;
      fetched.push(Fetched {
        location,
        format: wgpu::VertexFormat::Sint32,
        step: wgpu::VertexStepMode::Vertex,
        data,
        uploaded: None,
      });
    }
    let topology = match mode {
      0x0000 => wgpu::PrimitiveTopology::PointList,
      0x0001..=0x0003 => wgpu::PrimitiveTopology::LineList,
      _ => wgpu::PrimitiveTopology::TriangleList,
    };
    self.refresh_depth_samples();
    // A zero-size default framebuffer has no wgpu texture and is complete.
    // `pass_images` would treat the missing color image as incomplete.
    if self.draw.draw_fbo.is_none() && (self.width == 0 || self.height == 0) {
      return;
    }
    let Some(images) = self.pass_images(color_targets as usize) else {
      return;
    };
    let fs = if images.depth.is_none() {
      fs_flat.unwrap_or(fs_depth)
    } else {
      fs_depth
    };
    // Each draw buffer keeps its own format. A `NONE` buffer takes the
    // first attached format for the target the pass discards.
    let first = crate::engine::color_format_tag(
      crate::engine::pass_color_format(&images),
    );
    let mut formats = [first; 4];
    for (slot, color) in images.colors.iter().enumerate().take(4) {
      if let Some(color) = color {
        formats[slot] = crate::engine::color_format_tag(color.format);
      }
    }
    let float32 = images
      .colors
      .iter()
      .flatten()
      .any(|color| crate::engine::color_format_tag(color.format) == 3);
    if self.draw.blend.enabled && float32 && !self.caps.float_blend {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let stencil_on = self.draw.stencil_test && images.stencil;
    // The winding of every triangle is read only when the stencil test uses it.
    let side = if stencil_on {
      stencil_side(
        self.draw.cull.enabled,
        self.draw.cull.face,
        self.draw.cull.cw,
        mode,
        &fetched,
        assembled.len(),
      )
    } else {
      StencilSide::Front
    };
    let stencil = if stencil_on {
      stencil_key(&self.draw.stencil_front, &self.draw.stencil_back, side)
    } else {
      StencilKey::default()
    };
    let stencil_reference = if stencil_on {
      stencil_reference_value(
        &self.draw.stencil_front,
        &self.draw.stencil_back,
        side,
      )
    } else {
      0
    };
    // Fill offset is pipeline state, and only for triangles. wgpu rejects a
    // depth bias on a point or a line, and a disabled fill keeps a zero bias
    // even when factor and units are stored.
    let (polygon_slope_bits, polygon_units) =
      if self.draw.polygon_offset_fill && topology.is_triangles() {
        (self.polygon_factor.to_bits(), self.polygon_units as i32)
      } else {
        (0, 0)
      };
    let key = PipeKey {
      program: program_key.data().as_ffi(),
      generation,
      topology: topology as u32,
      blend: self.draw.blend.enabled,
      src_rgb: self.draw.blend.src_rgb,
      dst_rgb: self.draw.blend.dst_rgb,
      src_a: self.draw.blend.src_a,
      dst_a: self.draw.blend.dst_a,
      eq_rgb: self.draw.blend.eq_rgb,
      eq_a: self.draw.blend.eq_a,
      depth_test: self.draw.depth.test,
      depth_func: self.draw.depth.func,
      depth_write: self.depth_mask,
      cull: self.draw.cull.enabled,
      cull_face: self.draw.cull.face,
      front_cw: self.draw.cull.cw,
      // A framebuffer object has an alpha plane even when the drawing buffer
      // was created with `alpha: false`. An RGB attachment does not: a draw
      // leaves the stored alpha at 1.
      mask: draw_mask(
        self.color_mask,
        self.attrs.alpha,
        self.draw.draw_fbo.is_some(),
        &images,
      ),
      steps,
      has_depth: images.depth.is_some(),
      has_stencil: images.stencil,
      colors: color_targets,
      formats,
      depth_format: images.depth_format,
      stencil,
      samples: images.samples,
      polygon_slope_bits,
      polygon_units,
    };
    if !self.sampler_units_ok(&plan, &sampler_units)
      || !self.sampler_types_ok(&plan, &sampler_units)
      || !self.uniform_blocks_backed(&block_bindings, &block_sizes)
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // A complete texture attached to the draw framebuffer and sampled by this
    // program is a feedback loop. An incomplete texture is not. Depth, stencil,
    // and a color attachment excluded by `drawBuffers` still count.
    if self.samples_attached_texture(&plan, &sampler_units) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    // A color mask that disables every channel does not write a draw buffer,
    // and `RASTERIZER_DISCARD` writes none.
    if !self.draw.rasterizer_discard
      && self.color_mask != [false; 4]
      && self.active_draw_mask() & !fragment_mask != 0
    {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let device = self.device.clone();
    if !self.capture_transform_feedback(CaptureDraw {
      device: &device,
      mode,
      assembled: &assembled,
      instances,
      source: &vs_source,
      resolved: &feedback,
      plan: &plan,
      uniform: &uniform,
      sampler_units: &sampler_units,
      block_bindings: &block_bindings,
      fetched: &fetched,
    }) {
      return;
    }
    let [_, _, view_width, view_height] = self.viewport;
    let scissor_empty =
      self.scissor_test && self.clip_rect(self.scissor_box).is_none();
    if self.draw.rasterizer_discard
      || (self.draw.cull.enabled && self.draw.cull.face == 0x0408)
      || images.width == 0
      || images.height == 0
      || scissor_empty
      || view_width <= 0
      || view_height <= 0
    {
      return;
    }
    let mut vertex_buffers = Vec::new();
    for item in &fetched {
      if let Some(buffer) = &item.uploaded {
        vertex_buffers.push(buffer.clone());
      } else if !item.data.is_empty() {
        vertex_buffers.push(upload_vertices(&device, &item.data));
      }
    }
    let depth_texture = images.depth_texture;
    let wrote_depth =
      images.depth.is_some() && self.draw.depth.test && self.depth_mask;
    let pipeline = if let Some(pipeline) = self.draw.pipelines.get(&key) {
      pipeline.clone()
    } else {
      match self.create_pipeline(
        &device,
        (&vs, &fs),
        &layout,
        &fetched,
        key,
        topology,
      ) {
        Some(pipeline) => pipeline,
        None => return,
      }
    };
    let bind = self.bind_group(
      &device,
      &layout,
      &uniform,
      &plan,
      &sampler_units,
      &block_bindings,
    );
    let (target_width, target_height) = (images.width, images.height);
    let scissor = if self.scissor_test {
      self.scissor_box
    } else {
      [0, 0, target_width as i32, target_height as i32]
    };
    let Some((sx, sy, sw, sh)) = self.clip_rect(scissor) else {
      return;
    };
    let [vx, vy, vw, vh] = self.viewport;
    if vw <= 0 || vh <= 0 {
      return;
    }
    let wgpu_y = if crate::engine::ROW0_IS_TOP {
      target_height as i32 - (vy + vh)
    } else {
      vy
    };
    let has_stencil = images.stencil;
    // A draw buffer of `NONE`, and a depth-only framebuffer, still has a
    // fragment output. The pass targets a texture that is dropped after submit.
    let samples = images.samples.max(1);
    let discard_colors = images
      .colors
      .iter()
      .enumerate()
      .filter(|(_, color)| color.is_none())
      .map(|(slot, _)| {
        let discard_format = crate::engine::color_format_from_tag(
          key.formats.get(slot).copied().unwrap_or(key.formats[0]),
        );
        device.create_texture(&wgpu::TextureDescriptor {
          label: Some("yuzuko-webgl-discard-color"),
          size: wgpu::Extent3d {
            width: images.width,
            height: images.height,
            depth_or_array_layers: 1,
          },
          mip_level_count: 1,
          sample_count: samples,
          dimension: wgpu::TextureDimension::D2,
          format: discard_format,
          usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
          view_formats: &[],
        })
      })
      .collect::<Vec<_>>();
    let discard_views = discard_colors
      .iter()
      .map(|texture| {
        texture.create_view(&wgpu::TextureViewDescriptor::default())
      })
      .collect::<Vec<_>>();
    let occlusion = if self.draw.occlusion.is_some()
      || self.draw.occlusion_conservative.is_some()
    {
      Some(device.create_query_set(&wgpu::QuerySetDescriptor {
        label: Some("yuzuko-webgl-occlusion"),
        ty: wgpu::QueryType::Occlusion,
        count: 1,
      }))
    } else {
      None
    };
    let mut encoder = self.take_encoder();
    {
      let depth = images.depth.as_ref().map(|view| {
        wgpu::RenderPassDepthStencilAttachment {
          view,
          depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
          }),
          stencil_ops: has_stencil.then_some(wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
          }),
        }
      });
      let mut discard_at = 0usize;
      let attachments: Vec<Option<wgpu::RenderPassColorAttachment>> = images
        .colors
        .iter()
        .map(|color| {
          let (view, depth_slice) = if let Some(color) = color.as_ref() {
            (&color.view, color.depth_slice)
          } else {
            let view = discard_views.get(discard_at)?;
            discard_at += 1;
            (view, None)
          };
          Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice,
            resolve_target: None,
            ops: wgpu::Operations {
              load: wgpu::LoadOp::Load,
              store: wgpu::StoreOp::Store,
            },
          })
        })
        .collect();
      let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-draw"),
        color_attachments: &attachments,
        depth_stencil_attachment: depth,
        timestamp_writes: None,
        occlusion_query_set: occlusion.as_ref(),
        multiview_mask: None,
      });
      pass.set_pipeline(&pipeline);
      if let Some(bind) = &bind {
        pass.set_bind_group(0, bind, &[]);
      }
      // Naga turns OpenGL clip z into wgpu's [0, 1] clip, so these viewport
      // depths are the WebGL window-depth range. The clear pass stays at
      // [0, 1] because its shader writes the clear depth as clip z.
      let [z_near, z_far] = self.depth_range;
      pass.set_viewport(
        vx as f32,
        wgpu_y as f32,
        vw as f32,
        vh as f32,
        z_near,
        z_far,
      );
      pass.set_scissor_rect(sx, sy, sw, sh);
      if key.stencil.on {
        pass.set_stencil_reference(stencil_reference);
      }
      let [r, g, b, a] = self.draw.blend.color;
      pass.set_blend_constant(wgpu::Color {
        r: r as f64,
        g: g as f64,
        b: b as f64,
        a: a as f64,
      });
      for (slot, buffer) in vertex_buffers.iter().enumerate() {
        pass.set_vertex_buffer(slot as u32, buffer.slice(..));
      }
      if occlusion.is_some() {
        pass.begin_occlusion_query(0);
      }
      pass.draw(0..assembled.len() as u32, 0..instances);
      if occlusion.is_some() {
        pass.end_occlusion_query();
      }
    }
    let count = occlusion
      .as_ref()
      .map(|set| crate::query::resolve_occlusion(&device, &mut encoder, set));
    self.record_draw(encoder);
    if self.draw.draw_fbo.is_none() {
      self.note_default_framebuffer();
    }
    if let Some(count) = count {
      self.record_occlusion_samples(count);
    }
    if wrote_depth {
      self.note_depth_sampled_stale(depth_texture);
    }
  }

  /// `false` records a GL error and the draw, including raster, has no effect.
  fn capture_transform_feedback(&mut self, draw: CaptureDraw<'_>) -> bool {
    let Some(feedback_key) = self.active_feedback_key() else {
      return true;
    };
    let (paused, begin_mode, slots) = {
      let Some(feedback) = self.draw.feedbacks.get(feedback_key) else {
        return true;
      };
      (feedback.paused, feedback.mode, feedback.slots)
    };
    if paused {
      return true;
    }
    if !feedback_mode_matches(begin_mode, draw.mode) {
      self.set_error(INVALID_OPERATION);
      return false;
    }
    let captures =
      draw.resolved.slots.iter().any(|slot| {
        matches!(slot, crate::feedback::FeedbackSlot::Value { .. })
      });
    if !captures {
      self.set_error(INVALID_OPERATION);
      return false;
    }
    let primitive = match begin_mode {
      0x0000 => 1,
      0x0001 => 2,
      _ => 3,
    };
    let total = draw.assembled.len() as u32 * draw.instances.max(1);
    let mut fit = (total / primitive) * primitive;
    for (index, components) in draw.resolved.buffers.iter().copied().enumerate()
    {
      if components == 0 {
        continue;
      }
      let Some(slot) = slots.get(index).copied().flatten() else {
        self.set_error(INVALID_OPERATION);
        return false;
      };
      let Some(buffer) = self.draw.buffers.get(slot.buffer) else {
        self.set_error(INVALID_OPERATION);
        return false;
      };
      let cursor = self
        .draw
        .feedbacks
        .get(feedback_key)
        .map(|feedback| feedback.cursors[index])
        .unwrap_or(slot.offset) as usize;
      let end = slot
        .size
        .map(|size| slot.offset as usize + size as usize)
        .unwrap_or(buffer.bytes.len())
        .min(buffer.bytes.len());
      let room = end.saturating_sub(cursor) / (components as usize * 4);
      fit = fit.min((room as u32 / primitive) * primitive);
    }
    if fit == 0 {
      self.add_primitives_written(0);
      return true;
    }
    let attributes = draw
      .fetched
      .iter()
      .map(|item| crate::feedback::CaptureAttr {
        location: item.location,
        per_instance: item.step == wgpu::VertexStepMode::Instance,
        bytes: item.data.clone(),
      })
      .collect::<Vec<_>>();
    let capture_set = u32::from(!compute_layout_entries(draw.plan).is_empty());
    let built =
      match crate::feedback::build_capture(crate::feedback::CaptureJob {
        source: draw.source,
        attributes: &attributes,
        resolved: draw.resolved,
        assembled: draw.assembled.len() as u32,
        written: fit,
        capture_set,
      }) {
        Ok(built) => built,
        Err(_) => {
          self.set_error(INVALID_OPERATION);
          return false;
        }
      };
    let entries = compute_layout_entries(draw.plan);
    let compute_layout = if entries.is_empty() {
      None
    } else {
      Some(draw.device.create_bind_group_layout(
        &wgpu::BindGroupLayoutDescriptor {
          label: Some("yuzuko-webgl-feedback-uniforms"),
          entries: &entries,
        },
      ))
    };
    let compute_group = self.bind_group(
      draw.device,
      &compute_layout,
      draw.uniform,
      draw.plan,
      draw.sampler_units,
      draw.block_bindings,
    );
    let uniforms = match (compute_layout.as_ref(), compute_group.as_ref()) {
      (Some(layout), Some(group)) => Some((layout, group)),
      _ => None,
    };
    let queue = self.queue();
    let captured =
      match crate::feedback::execute(draw.device, &queue, &built, uniforms) {
        Ok(captured) => captured,
        Err(_) => {
          self.set_error(INVALID_OPERATION);
          return false;
        }
      };
    self.write_captured(feedback_key, draw.resolved, &captured);
    self.add_primitives_written(fit / primitive);
    true
  }

  fn write_captured(
    &mut self,
    key: FeedbackKey,
    resolved: &crate::feedback::Resolved,
    captured: &[Vec<u8>],
  ) {
    let (mut cursors, slots) = {
      let Some(feedback) = self.draw.feedbacks.get(key) else {
        return;
      };
      (feedback.cursors, feedback.slots)
    };
    let mut output = 0;
    for (index, components) in resolved.buffers.iter().copied().enumerate() {
      if components == 0 {
        continue;
      }
      let Some(bytes) = captured.get(output) else {
        break;
      };
      output += 1;
      let Some(slot) = slots.get(index).copied().flatten() else {
        continue;
      };
      let start = cursors[index] as usize;
      let end = start + bytes.len();
      let Some(buffer) = self.draw.buffers.get_mut(slot.buffer) else {
        continue;
      };
      if end <= buffer.bytes.len() {
        buffer.bytes[start..end].copy_from_slice(bytes);
        self.draw.vertex_cache.forget(slot.buffer);
        cursors[index] = end as u32;
      }
    }
    if let Some(feedback) = self.draw.feedbacks.get_mut(key) {
      feedback.cursors = cursors;
    }
  }

  fn active_feedback_key(&self) -> Option<FeedbackKey> {
    let key = self.draw.bound_feedback;
    self
      .draw
      .feedbacks
      .get(key)
      .filter(|feedback| feedback.active)
      .map(|_| key)
  }

  fn feedback_is_active(&self) -> bool {
    self.active_feedback_key().is_some()
  }

  fn feedback_program_locked(&self, program: ProgramKey) -> bool {
    self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .is_some_and(|feedback| {
        feedback.active && !feedback.paused && feedback.program == Some(program)
      })
  }

  fn feedback_blocks_program(&self, next: Option<ProgramKey>) -> bool {
    self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .is_some_and(|feedback| {
        feedback.active && !feedback.paused && feedback.program != next
      })
  }

  fn feedback_buffer_locked(&self, key: BufferKey) -> bool {
    self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .is_some_and(|feedback| {
        feedback.active
          && feedback
            .slots
            .iter()
            .flatten()
            .any(|slot| slot.buffer == key)
      })
  }

  fn bind_feedback_range(
    &mut self,
    index: u32,
    buffer: u64,
    offset: i32,
    size: i32,
  ) {
    if index >= 4 || offset < 0 || (size < 0 && size != -1) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if offset % 4 != 0 || (size != -1 && size % 4 != 0) {
      self.set_error(INVALID_VALUE);
      return;
    }
    if self.feedback_is_active() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !self.claim_buffer_target(buffer, TRANSFORM_FEEDBACK_BUFFER) {
      return;
    }
    let stored = (buffer != 0).then(|| TfBinding {
      buffer: key(buffer),
      offset: offset as u32,
      size: (size >= 0).then_some(size as u32),
    });
    let feedback_key = self.draw.bound_feedback;
    if let Some(feedback) = self.draw.feedbacks.get_mut(feedback_key) {
      feedback.slots[index as usize] = stored;
    }
    self.draw.generic_tf_buffer = (buffer != 0).then(|| key(buffer));
  }

  pub fn create_transform_feedback(&mut self) -> u64 {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return 0;
    }
    self
      .draw
      .feedbacks
      .insert(GpuFeedback::fresh())
      .data()
      .as_ffi()
  }

  pub fn delete_transform_feedback(&mut self, feedback: u64) {
    if feedback == 0 || self.version < 2 {
      return;
    }
    let key = key::<FeedbackKey>(feedback);
    if key == self.draw.default_feedback {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let active = self.draw.feedbacks.get(key).map(|stored| stored.active);
    let Some(active) = active else {
      return;
    };
    if active {
      self.set_error(INVALID_OPERATION);
      return;
    }
    self.draw.feedbacks.remove(key);
    if self.draw.bound_feedback == key {
      self.draw.bound_feedback = self.draw.default_feedback;
    }
  }

  pub fn has_transform_feedback(&self, feedback: u64) -> bool {
    self
      .draw
      .feedbacks
      .get(key::<FeedbackKey>(feedback))
      .is_some_and(|stored| stored.bound)
  }

  pub fn bind_transform_feedback(&mut self, target: u32, feedback: u64) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if target != TRANSFORM_FEEDBACK {
      self.set_error(INVALID_ENUM);
      return;
    }
    if self.feedback_is_active() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if feedback == 0 {
      self.draw.bound_feedback = self.draw.default_feedback;
      return;
    }
    let key = key::<FeedbackKey>(feedback);
    let Some(stored) = self.draw.feedbacks.get_mut(key) else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    stored.bound = true;
    self.draw.bound_feedback = key;
  }

  pub fn begin_transform_feedback(&mut self, mode: u32) {
    if self.version < 2 {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if !matches!(mode, 0x0000 | 0x0001 | 0x0004) {
      self.set_error(INVALID_ENUM);
      return;
    }
    if self.feedback_is_active() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let Some(program_key) = self.draw.program else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let buffers = self.draw.programs.get(program_key).and_then(|program| {
      program
        .linked
        .as_ref()
        .filter(|_| program.link_ok)
        .map(|linked| {
          (
            linked.feedback.buffers.clone(),
            linked.feedback.slots.iter().any(|slot| {
              matches!(slot, crate::feedback::FeedbackSlot::Value { .. })
            }),
          )
        })
    });
    let Some((buffers, captures)) = buffers else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    if !captures {
      self.set_error(INVALID_OPERATION);
      return;
    }
    let feedback_key = self.draw.bound_feedback;
    let Some(slots) = self
      .draw
      .feedbacks
      .get(feedback_key)
      .map(|feedback| feedback.slots)
    else {
      self.set_error(INVALID_OPERATION);
      return;
    };
    let mut seen = Vec::new();
    for (index, components) in buffers.iter().copied().enumerate() {
      if components == 0 {
        continue;
      }
      let Some(slot) = slots.get(index).copied().flatten() else {
        self.set_error(INVALID_OPERATION);
        return;
      };
      if seen.contains(&slot.buffer) {
        self.set_error(INVALID_OPERATION);
        return;
      }
      seen.push(slot.buffer);
    }
    // A point with no shader output still conflicts when it holds a buffer
    // that another point already holds.
    for (index, slot) in slots.iter().copied().enumerate() {
      if buffers.get(index).copied().unwrap_or(0) != 0 {
        continue;
      }
      let Some(slot) = slot else {
        continue;
      };
      if seen.contains(&slot.buffer) {
        self.set_error(INVALID_OPERATION);
        return;
      }
      seen.push(slot.buffer);
    }
    if let Some(feedback) = self.draw.feedbacks.get_mut(feedback_key) {
      feedback.active = true;
      feedback.paused = false;
      feedback.mode = mode;
      feedback.program = Some(program_key);
      for (index, slot) in feedback.slots.iter().enumerate() {
        feedback.cursors[index] = slot.map(|item| item.offset).unwrap_or(0);
      }
    }
  }

  pub fn end_transform_feedback(&mut self) {
    let active = self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .map(|feedback| feedback.active);
    if active != Some(true) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if let Some(feedback) =
      self.draw.feedbacks.get_mut(self.draw.bound_feedback)
    {
      feedback.active = false;
      feedback.paused = false;
    }
  }

  pub fn pause_transform_feedback(&mut self) {
    let state = self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .map(|feedback| (feedback.active, feedback.paused));
    if state != Some((true, false)) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if let Some(feedback) =
      self.draw.feedbacks.get_mut(self.draw.bound_feedback)
    {
      feedback.paused = true;
    }
  }

  pub fn resume_transform_feedback(&mut self) {
    let program = self.draw.program;
    let state = self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .map(|feedback| (feedback.paused, feedback.program));
    if state != Some((true, program)) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if let Some(feedback) =
      self.draw.feedbacks.get_mut(self.draw.bound_feedback)
    {
      feedback.paused = false;
    }
  }

  pub fn transform_feedback_varyings(
    &mut self,
    program: u64,
    names: Vec<String>,
    mode: u32,
  ) {
    let interleaved = match mode {
      INTERLEAVED_ATTRIBS => true,
      SEPARATE_ATTRIBS => false,
      _ => {
        self.set_error(INVALID_ENUM);
        return;
      }
    };
    let program_key = key::<ProgramKey>(program);
    if self.draw.programs.get(program_key).is_none() {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if self.feedback_program_locked(program_key) {
      self.set_error(INVALID_OPERATION);
      return;
    }
    if let Some(program) = self.draw.programs.get_mut(program_key) {
      program.feedback = Some(FeedbackRequest { names, interleaved });
    }
  }

  pub fn transform_feedback_varying(
    &mut self,
    program: u64,
    index: u32,
  ) -> Option<ActiveInfo> {
    let slot = {
      let linked = self.linked_program(program)?;
      linked.feedback.slots.get(index as usize).cloned()
    };
    let Some(slot) = slot else {
      self.set_error(INVALID_VALUE);
      return None;
    };
    Some(match slot {
      crate::feedback::FeedbackSlot::Skip(count) => ActiveInfo {
        name: format!("gl_SkipComponents{count}"),
        size: 1,
        type_: 0,
      },
      crate::feedback::FeedbackSlot::Next => ActiveInfo {
        name: "gl_NextBuffer".to_string(),
        size: 1,
        type_: 0,
      },
      crate::feedback::FeedbackSlot::Value {
        name,
        type_name,
        exprs,
      } => ActiveInfo {
        name,
        size: exprs.len() as i32,
        type_: glsl::type_enum(&type_name).unwrap_or(0),
      },
    })
  }

  pub fn bound_feedback_key(&self) -> u64 {
    // The default object is the null handle.
    if self.draw.bound_feedback == self.draw.default_feedback {
      0
    } else {
      self.draw.bound_feedback.data().as_ffi()
    }
  }

  pub fn feedback_buffer_binding(&self) -> u64 {
    ffi(self.draw.generic_tf_buffer)
  }

  pub fn copy_buffer_binding(&self, target: u32) -> u64 {
    ffi(match target {
      COPY_READ_BUFFER => self.draw.copy_read,
      COPY_WRITE_BUFFER => self.draw.copy_write,
      _ => None,
    })
  }

  pub fn transform_feedback_active(&self) -> bool {
    self.feedback_is_active()
  }

  pub fn transform_feedback_paused(&self) -> bool {
    self
      .draw
      .feedbacks
      .get(self.draw.bound_feedback)
      .is_some_and(|feedback| feedback.paused)
  }

  fn create_pipeline(
    &mut self,
    device: &wgpu::Device,
    stages: (&wgpu::ShaderModule, &wgpu::ShaderModule),
    layout: &Option<wgpu::BindGroupLayout>,
    fetched: &[Fetched],
    key: PipeKey,
    topology: wgpu::PrimitiveTopology,
  ) -> Option<wgpu::RenderPipeline> {
    let (vs, fs) = stages;
    let mut attributes = Vec::new();
    let mut strides = Vec::new();
    let mut steps = Vec::new();
    for item in fetched {
      attributes.push(wgpu::VertexAttribute {
        format: item.format,
        offset: 0,
        shader_location: item.location,
      });
      strides.push(format_size(item.format));
      steps.push(item.step);
    }
    let mut buffers = Vec::new();
    for (index, attribute) in attributes.iter().enumerate() {
      buffers.push(Some(wgpu::VertexBufferLayout {
        array_stride: strides[index],
        step_mode: steps[index],
        attributes: std::slice::from_ref(attribute),
      }));
    }
    let group_slot = [layout.as_ref()];
    let groups: &[Option<&wgpu::BindGroupLayout>] =
      if layout.is_some() { &group_slot } else { &[] };
    let pipeline_layout =
      device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("yuzuko-webgl"),
        bind_group_layouts: groups,
        immediate_size: 0,
      });
    let blend = self.draw.blend.enabled.then(|| wgpu::BlendState {
      color: wgpu::BlendComponent {
        src_factor: blend_factor(self.draw.blend.src_rgb)
          .unwrap_or(wgpu::BlendFactor::One),
        dst_factor: blend_factor(self.draw.blend.dst_rgb)
          .unwrap_or(wgpu::BlendFactor::Zero),
        operation: blend_op(self.draw.blend.eq_rgb, self.caps.blend_minmax)
          .unwrap_or(wgpu::BlendOperation::Add),
      },
      alpha: wgpu::BlendComponent {
        src_factor: blend_factor(self.draw.blend.src_a)
          .unwrap_or(wgpu::BlendFactor::One),
        dst_factor: blend_factor(self.draw.blend.dst_a)
          .unwrap_or(wgpu::BlendFactor::Zero),
        operation: blend_op(self.draw.blend.eq_a, self.caps.blend_minmax)
          .unwrap_or(wgpu::BlendOperation::Add),
      },
    });
    let mut targets = Vec::new();
    for slot in 0..key.colors.max(1) as usize {
      let format = crate::engine::color_format_from_tag(
        key.formats.get(slot).copied().unwrap_or(key.formats[0]),
      );
      // An integer target is not blended. OpenGL ES 3.0 §4.1.7.
      let blend = if crate::engine::integer_sample(format) {
        None
      } else {
        blend
      };
      targets.push(Some(wgpu::ColorTargetState {
        format,
        blend,
        write_mask: crate::engine::color_writes(key.mask),
      }));
    }
    let depth_compare = if key.depth_test {
      Some(compare(key.depth_func).unwrap_or(wgpu::CompareFunction::Less))
    } else if key.stencil.on {
      Some(wgpu::CompareFunction::Always)
    } else {
      None
    };
    let depth_stencil = key.has_depth.then(|| wgpu::DepthStencilState {
      format: crate::engine::depth_format_from_tag(key.depth_format),
      depth_write_enabled: Some(key.depth_test && key.depth_write),
      depth_compare,
      stencil: stencil_pipeline(&key.stencil),
      bias: wgpu::DepthBiasState {
        constant: key.polygon_units,
        slope_scale: f32::from_bits(key.polygon_slope_bits),
        clamp: 0.0,
      },
    });
    let cull_mode = if self.draw.cull.enabled {
      match self.draw.cull.face {
        0x0404 => Some(wgpu::Face::Front),
        0x0405 => Some(wgpu::Face::Back),
        _ => None,
      }
    } else {
      None
    };
    // Clip Y is negated so window y 0 is wgpu row 0. That reversal swaps
    // window-space winding, so GL CCW is wgpu CW.
    let front_face = if self.draw.cull.cw {
      wgpu::FrontFace::Ccw
    } else {
      wgpu::FrontFace::Cw
    };
    // HLSL reports an unsupported builtin as an internal error. A
    // validation scope does not catch it, and the default handler aborts.
    let internal_scope = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = glsl::on_shader_stack(|| {
      device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("yuzuko-webgl"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
          module: vs,
          entry_point: Some("main"),
          compilation_options: wgpu::PipelineCompilationOptions::default(),
          buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
          topology,
          front_face,
          cull_mode,
          ..Default::default()
        },
        depth_stencil,
        multisample: wgpu::MultisampleState {
          count: key.samples.max(1),
          mask: !0,
          alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
          module: fs,
          entry_point: Some("main"),
          compilation_options: wgpu::PipelineCompilationOptions::default(),
          targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
      })
    });
    let error = pollster::block_on(error_scope.pop());
    let internal = pollster::block_on(internal_scope.pop());
    if let Some(error) = error.or(internal) {
      self.set_error(INVALID_OPERATION);
      if let Some(program) = self.draw.programs.get_mut(key_from_pipe(key)) {
        program.log = error.to_string();
      }
      return None;
    }
    self.draw.pipelines.insert(key, pipeline.clone());
    Some(pipeline)
  }

  fn bind_group(
    &mut self,
    device: &wgpu::Device,
    layout: &Option<wgpu::BindGroupLayout>,
    uniform: &Option<wgpu::Buffer>,
    plan: &Plan,
    sampler_units: &[i32],
    block_bindings: &[u32],
  ) -> Option<wgpu::BindGroup> {
    let layout = layout.as_ref()?;
    let mut entries = Vec::new();
    if let (Some(binding), Some(buffer)) = (plan.default_binding, uniform) {
      entries.push(wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
      });
    }
    let zero = crate::gpu::with_gpu(|gpu| gpu.zero_buffer.clone());
    let mut block_buffers = Vec::new();
    for (index, _) in plan.blocks.iter().enumerate() {
      let point = block_bindings.get(index).copied().unwrap_or(0);
      block_buffers.push(self.uniform_gpu(device, point));
    }
    let sampled = self.sampled_pair(device, plan, sampler_units);
    let int_state = plan.int_state_binding.map(|binding| {
      (
        binding,
        self.integer_state_buffer(device, plan, sampler_units),
      )
    });
    for (index, sampler) in plan.samplers.iter().enumerate() {
      let Some((view, gpu_sampler)) = sampled.get(index) else {
        continue;
      };
      entries.push(wgpu::BindGroupEntry {
        binding: sampler.texture_binding,
        resource: wgpu::BindingResource::TextureView(view),
      });
      entries.push(wgpu::BindGroupEntry {
        binding: sampler.sampler_binding,
        resource: wgpu::BindingResource::Sampler(gpu_sampler),
      });
    }
    if let Some((binding, buffer)) = &int_state {
      entries.push(wgpu::BindGroupEntry {
        binding: *binding,
        resource: buffer.as_entire_binding(),
      });
    }
    for (block, buffer) in plan.blocks.iter().zip(&block_buffers) {
      let resource = if let Some(buffer) = buffer {
        buffer.as_entire_binding()
      } else if let Some(zero) = &zero {
        zero.as_entire_binding()
      } else {
        continue;
      };
      entries.push(wgpu::BindGroupEntry {
        binding: block.wgpu_binding,
        resource,
      });
    }
    Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("yuzuko-webgl"),
      layout,
      entries: &entries,
    }))
  }

  fn samples_attached_texture(&mut self, plan: &Plan, units: &[i32]) -> bool {
    let attached = self.draw_attachment_textures();
    if attached.iter().all(Option::is_none) {
      return false;
    }
    for (index, sampler) in plan.samplers.iter().enumerate() {
      let unit = units.get(index).copied().unwrap_or(0);
      if unit < 0 {
        continue;
      }
      let unit = unit as usize;
      let slot = crate::texture::sampler_slot(sampler.kind);
      let Some(texture_key) =
        self.draw.units.get(unit).and_then(|unit| unit.bound[slot])
      else {
        continue;
      };
      let sample = self.sampler_for_unit(unit).map(|(state, _)| state);
      let Some(texture) = self.draw.textures.get(texture_key) else {
        continue;
      };
      // ES 3.0 §4.4.3.2: the loop exists only when a complete texture
      // samples an attached level.
      let reads_attached = attached.iter().flatten().any(|(key, level)| {
        *key == texture_key && texture.samples_level(*level, sample)
      });
      if reads_attached
        && texture.is_complete(
          self.version,
          self.caps.texture_half_float_linear,
          self.caps.texture_float_linear && self.float32_filterable,
          sample,
        )
      {
        return true;
      }
    }
    false
  }

  /// Each sampler reads a complete texture of a matching kind. A float
  /// sampler reads a float, normalized, or depth texture whose compare mode
  /// is `NONE`. An integer sampler reads an integer texture of its
  /// signedness. A shadow sampler reads a depth texture whose compare mode
  /// is `COMPARE_REF_TO_TEXTURE`. A bound sampler object's compare mode
  /// replaces the texture's. An incomplete texture is not checked.
  fn sampler_types_ok(&self, plan: &Plan, units: &[i32]) -> bool {
    use crate::texture::TextureClass;
    const COMPARE_REF_TO_TEXTURE: u32 = 0x884E;
    for (index, sampler) in plan.samplers.iter().enumerate() {
      let unit = units.get(index).copied().unwrap_or(0).max(0) as usize;
      let slot = crate::texture::sampler_slot(sampler.kind);
      let Some(texture) = self
        .draw
        .units
        .get(unit)
        .and_then(|unit| unit.bound[slot])
        .and_then(|key| self.draw.textures.get(key))
      else {
        continue;
      };
      let object = self
        .draw
        .sampler_units
        .get(unit)
        .copied()
        .flatten()
        .and_then(|key| self.draw.samplers.get(key));
      let sample = object.map(|stored| crate::texture::SampleState {
        min_filter: stored.min_filter,
        mag_filter: stored.mag_filter,
        wrap_s: stored.wrap_s,
        wrap_t: stored.wrap_t,
        wrap_r: stored.wrap_r,
        min_lod: stored.min_lod,
        max_lod: stored.max_lod,
      });
      if !texture.is_complete(
        self.version,
        self.caps.texture_half_float_linear,
        self.caps.texture_float_linear && self.float32_filterable,
        sample,
      ) {
        continue;
      }
      let compare = object
        .map_or(texture.compare_mode(), |stored| stored.compare_mode)
        == COMPARE_REF_TO_TEXTURE;
      let class = texture.sample_class();
      let ok = match sampler.kind.class {
        glsl::SamplerClass::Float => {
          class == TextureClass::Float
            || (class == TextureClass::Depth && !compare)
        }
        glsl::SamplerClass::Int => class == TextureClass::Int,
        glsl::SamplerClass::Uint => class == TextureClass::Uint,
        glsl::SamplerClass::Shadow => class == TextureClass::Depth && compare,
      };
      if !ok {
        return false;
      }
    }
    true
  }

  fn sampler_units_ok(&self, plan: &Plan, units: &[i32]) -> bool {
    let mut used = Vec::new();
    for (index, sampler) in plan.samplers.iter().enumerate() {
      let unit = units.get(index).copied().unwrap_or(0);
      if unit < 0 || unit as u32 >= self.max_combined_textures {
        return false;
      }
      if let Some((_, kind)) = used.iter().find(|(found, _)| *found == unit) {
        if *kind != sampler.kind {
          return false;
        }
      } else {
        used.push((unit, sampler.kind));
      }
    }
    true
  }

  /// The sampler bound to `unit`, rebuilt when its parameters changed.
  /// The borrow ends before the caller reads the texture.
  fn sampler_for_unit(
    &mut self,
    unit: usize,
  ) -> Option<(crate::texture::SampleState, wgpu::Sampler)> {
    let key = self.draw.sampler_units.get(unit).copied().flatten()?;
    let device = self.device.clone();
    let stored = self.draw.samplers.get_mut(key)?;
    if stored.gpu.is_none() {
      let compare = if stored.compare_mode == 0x884E {
        compare(stored.compare_func)
      } else {
        None
      };
      let anisotropy = stored.max_anisotropy.round().clamp(1.0, 16.0) as u32;
      stored.gpu = Some(crate::texture::sampling_sampler(
        &device,
        stored.min_filter,
        stored.mag_filter,
        stored.wrap_s,
        stored.wrap_t,
        stored.wrap_r,
        anisotropy,
        stored.min_lod,
        stored.max_lod,
        compare,
      ));
    }
    let state = crate::texture::SampleState {
      min_filter: stored.min_filter,
      mag_filter: stored.mag_filter,
      wrap_s: stored.wrap_s,
      wrap_t: stored.wrap_t,
      wrap_r: stored.wrap_r,
      min_lod: stored.min_lod,
      max_lod: stored.max_lod,
    };
    stored.gpu.clone().map(|sampler| (state, sampler))
  }

  /// `_yzk_int_state`: two vec4s per integer sampler, at its slot.
  fn integer_state_buffer(
    &mut self,
    device: &wgpu::Device,
    plan: &Plan,
    sampler_units: &[i32],
  ) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let count = plan
      .samplers
      .iter()
      .filter(|sampler| sampler.kind.integer())
      .count()
      .max(1);
    let mut state = vec![0f32; count * 8];
    for (index, sampler) in plan.samplers.iter().enumerate() {
      if !sampler.kind.integer() {
        continue;
      }
      let unit = sampler_units.get(index).copied().unwrap_or(0).max(0) as usize;
      let bound = self.sampler_for_unit(unit).map(|(sample, _)| sample);
      let slot = crate::texture::sampler_slot(sampler.kind);
      let values = self
        .draw
        .units
        .get(unit)
        .and_then(|unit| unit.bound[slot])
        .and_then(|key| self.draw.textures.get(key))
        .map(|texture| texture.integer_state(bound))
        .unwrap_or([0.0, 0.0, 0.0, 0.0, -1000.0, 1000.0, 0.0, 0.0]);
      let at = sampler.int_slot as usize * 8;
      if let Some(target) = state.get_mut(at..at + 8) {
        target.copy_from_slice(&values);
      }
    }
    let bytes: Vec<u8> =
      state.iter().flat_map(|value| value.to_le_bytes()).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
      label: Some("yuzuko-webgl-int-state"),
      contents: &bytes,
      usage: wgpu::BufferUsages::UNIFORM,
    })
  }

  fn sampled_pair(
    &mut self,
    device: &wgpu::Device,
    plan: &Plan,
    sampler_units: &[i32],
  ) -> Vec<(wgpu::TextureView, wgpu::Sampler)> {
    let mut resolved = Vec::with_capacity(plan.samplers.len());
    for (index, sampler) in plan.samplers.iter().enumerate() {
      // An integer image is read with `texelFetch`, so its binding takes the
      // placeholder's nearest sampler. Its texture view of an integer cube is
      // a six-layer array.
      let integer = integer_class(sampler.kind.class);
      let unit = sampler_units.get(index).copied().unwrap_or(0).max(0) as usize;
      let bound = self.sampler_for_unit(unit);
      let slot = crate::texture::sampler_slot(sampler.kind);
      let texture_key =
        self.draw.units.get(unit).and_then(|unit| unit.bound[slot]);
      // A shadow sampler reads the depth attachment, not the RGBA16F sample,
      // through a comparison sampler. `sampler_types_ok` rejected a draw
      // whose texture or sampler object does not compare.
      if sampler.kind.class == glsl::SamplerClass::Shadow {
        let found = texture_key.and_then(|texture_key| {
          let half_linear = self.caps.texture_half_float_linear;
          let float_linear =
            self.caps.texture_float_linear && self.float32_filterable;
          let texture = self.draw.textures.get_mut(texture_key)?;
          if !texture.is_complete(
            self.version,
            half_linear,
            float_linear,
            bound.as_ref().map(|item| item.0),
          ) {
            return None;
          }
          let (view, own) = texture.shadow_pair(device)?;
          let sampler = bound.as_ref().map_or(own, |item| item.1.clone());
          Some((view, Some(sampler)))
        });
        resolved.push((sampler.kind, found));
        continue;
      }
      let found = texture_key.and_then(|texture_key| {
        let texture = self.draw.textures.get(texture_key)?;
        if !texture.is_complete(
          self.version,
          self.caps.texture_half_float_linear,
          self.caps.texture_float_linear && self.float32_filterable,
          bound.as_ref().map(|item| item.0),
        ) {
          return None;
        }
        // `sampler_types_ok` rejected a draw whose image does not match.
        if texture.texel_is_integer() != integer {
          return None;
        }
        if integer {
          let view = texture.integer_view(bound.as_ref().map(|item| item.0))?;
          return Some((view, None));
        }
        let view = texture.view.clone()?;
        let sampler = bound
          .as_ref()
          .map(|item| item.1.clone())
          .or_else(|| texture.sampler.clone())?;
        Some((view, Some(sampler)))
      });
      resolved.push((sampler.kind, found));
    }
    resolved
      .into_iter()
      .map(|(kind, found)| match found {
        Some((view, Some(sampler))) => (view, sampler),
        Some((view, None)) => (view, self.placeholder_pair(device, kind).1),
        None => self.placeholder_pair(device, kind),
      })
      .collect()
  }

  fn placeholder_pair(
    &mut self,
    device: &wgpu::Device,
    kind: glsl::SamplerKind,
  ) -> (wgpu::TextureView, wgpu::Sampler) {
    if kind.class != glsl::SamplerClass::Float {
      return self.special_placeholder(device, kind);
    }
    let (cube, volume, array, sampler) = {
      let extras = self.extras(device);
      (
        extras.cube.clone(),
        extras.d3.clone(),
        extras.array.clone(),
        extras.sampler.clone(),
      )
    };
    let view = match kind.dim {
      glsl::SamplerDim::D2 => {
        crate::gpu::with_gpu(|gpu| gpu.placeholder_view.clone())
          .unwrap_or(array)
      }
      glsl::SamplerDim::Cube => cube,
      glsl::SamplerDim::D3 => volume,
      glsl::SamplerDim::D2Array => array,
    };
    (view, sampler)
  }

  fn special_placeholder(
    &mut self,
    device: &wgpu::Device,
    kind: glsl::SamplerKind,
  ) -> (wgpu::TextureView, wgpu::Sampler) {
    if self.draw.extras.is_none() {
      let _ = self.extras(device);
    }
    let key = (kind.dim, kind.class);
    if let Some(pair) = self
      .draw
      .extras
      .as_ref()
      .and_then(|extras| extras.special.get(&key))
    {
      return pair.clone();
    }
    let (dimension, layers, view_dimension) = match kind.dim {
      glsl::SamplerDim::D2 => (
        wgpu::TextureDimension::D2,
        1,
        wgpu::TextureViewDimension::D2,
      ),
      glsl::SamplerDim::Cube => {
        (wgpu::TextureDimension::D2, 6, view_dimension(kind))
      }
      glsl::SamplerDim::D3 => (
        wgpu::TextureDimension::D3,
        1,
        wgpu::TextureViewDimension::D3,
      ),
      glsl::SamplerDim::D2Array => (
        wgpu::TextureDimension::D2,
        1,
        wgpu::TextureViewDimension::D2Array,
      ),
    };
    let format = match kind.class {
      glsl::SamplerClass::Shadow => wgpu::TextureFormat::Depth32Float,
      glsl::SamplerClass::Int => wgpu::TextureFormat::R32Sint,
      glsl::SamplerClass::Uint => wgpu::TextureFormat::R32Uint,
      glsl::SamplerClass::Float => wgpu::TextureFormat::Rgba8Unorm,
    };
    let queue = self.queue();
    let view =
      solid_view(device, &queue, dimension, layers, view_dimension, format);
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
      label: Some("yuzuko-webgl-sampler-kind"),
      address_mode_u: wgpu::AddressMode::ClampToEdge,
      address_mode_v: wgpu::AddressMode::ClampToEdge,
      address_mode_w: wgpu::AddressMode::ClampToEdge,
      mag_filter: wgpu::FilterMode::Nearest,
      min_filter: wgpu::FilterMode::Nearest,
      mipmap_filter: wgpu::MipmapFilterMode::Nearest,
      compare: if kind.class == glsl::SamplerClass::Shadow {
        Some(wgpu::CompareFunction::LessEqual)
      } else {
        None
      },
      ..Default::default()
    });
    let pair = (view, sampler);
    if let Some(extras) = self.draw.extras.as_mut() {
      extras.special.insert(key, pair.clone());
    }
    pair
  }

  fn extras(&mut self, device: &wgpu::Device) -> &Extras {
    if self.draw.extras.is_none() {
      let queue = self.queue();
      self.draw.extras = Some(Extras {
        cube: solid_view(
          device,
          &queue,
          wgpu::TextureDimension::D2,
          6,
          wgpu::TextureViewDimension::Cube,
          wgpu::TextureFormat::Rgba8Unorm,
        ),
        d3: solid_view(
          device,
          &queue,
          wgpu::TextureDimension::D3,
          1,
          wgpu::TextureViewDimension::D3,
          wgpu::TextureFormat::Rgba8Unorm,
        ),
        array: solid_view(
          device,
          &queue,
          wgpu::TextureDimension::D2,
          1,
          wgpu::TextureViewDimension::D2Array,
          wgpu::TextureFormat::Rgba8Unorm,
        ),
        sampler: device.create_sampler(&wgpu::SamplerDescriptor {
          label: Some("yuzuko-webgl-placeholder"),
          address_mode_u: wgpu::AddressMode::ClampToEdge,
          address_mode_v: wgpu::AddressMode::ClampToEdge,
          address_mode_w: wgpu::AddressMode::ClampToEdge,
          mag_filter: wgpu::FilterMode::Nearest,
          min_filter: wgpu::FilterMode::Nearest,
          mipmap_filter: wgpu::MipmapFilterMode::Nearest,
          ..Default::default()
        }),
        special: HashMap::new(),
      });
    }
    self.draw.extras.as_ref().unwrap()
  }
}

impl Engine {
  pub fn fixed_state(&self) -> FixedState {
    FixedState {
      array_buffer: ffi(self.draw.array_buffer),
      element_buffer: ffi(self.draw.vao.element),
      uniform_buffer: ffi(self.draw.uniform_buffer),
      program: ffi(self.draw.program),
      vertex_array: ffi(self.draw.bound_vao),
      blend: self.draw.blend.enabled,
      src_rgb: self.draw.blend.src_rgb,
      dst_rgb: self.draw.blend.dst_rgb,
      src_alpha: self.draw.blend.src_a,
      dst_alpha: self.draw.blend.dst_a,
      equation_rgb: self.draw.blend.eq_rgb,
      equation_alpha: self.draw.blend.eq_a,
      blend_color: self.draw.blend.color,
      depth_test: self.draw.depth.test,
      depth_func: self.draw.depth.func,
      cull: self.draw.cull.enabled,
      cull_face: self.draw.cull.face,
      front_face: if self.draw.cull.cw { 0x0900 } else { 0x0901 },
      dither: self.draw.dither,
      stencil_test: self.draw.stencil_test,
      polygon_offset_fill: self.draw.polygon_offset_fill,
      sample_alpha_to_coverage: self.draw.sample_alpha_to_coverage,
      sample_coverage: self.draw.sample_coverage,
      line_width: self.draw.line_width,
      active_texture: 0x84C0 + self.draw.active_texture as u32,
    }
  }

  pub fn has_buffer(&self, buffer: u64) -> bool {
    self
      .draw
      .buffers
      .get(key::<BufferKey>(buffer))
      .is_some_and(|stored| stored.bound && !stored.deleted)
  }

  /// Detach `buffer` from the bound vertex array and from context bind
  /// points. An unbound vertex array keeps the name, and the bytes stay
  /// until that attachment is gone. The returned ids were removed.
  pub fn delete_buffer(&mut self, buffer: u64) -> Vec<u64> {
    if buffer == 0 {
      return Vec::new();
    }
    let key = key::<BufferKey>(buffer);
    let present = self.draw.buffers.get(key).map(|stored| stored.deleted);
    let Some(already) = present else {
      return Vec::new();
    };
    if already {
      return Vec::new();
    }
    if self.feedback_buffer_locked(key) {
      self.set_error(INVALID_OPERATION);
      return Vec::new();
    }
    if let Some(stored) = self.draw.buffers.get_mut(key) {
      stored.deleted = true;
    }
    if self.draw.generic_tf_buffer == Some(key) {
      self.draw.generic_tf_buffer = None;
    }
    for feedback in self.draw.feedbacks.values_mut() {
      for slot in &mut feedback.slots {
        if slot.is_some_and(|item| item.buffer == key) {
          *slot = None;
        }
      }
    }
    if self.draw.array_buffer == Some(key) {
      self.draw.array_buffer = None;
    }
    if self.draw.uniform_buffer == Some(key) {
      self.draw.uniform_buffer = None;
    }
    if self.draw.copy_read == Some(key) {
      self.draw.copy_read = None;
    }
    if self.draw.copy_write == Some(key) {
      self.draw.copy_write = None;
    }
    if self.draw.pack_buffer == Some(key) {
      self.draw.pack_buffer = None;
    }
    for slot in &mut self.draw.indexed_uniforms {
      if slot.as_ref().is_some_and(|item| item.buffer == key) {
        *slot = None;
      }
    }
    detach_buffer(&mut self.draw.vao, key);
    if self.draw.bound_vao.is_none() {
      self.draw.default_vao = self.draw.vao.clone();
    }
    self.reap_deleted_buffers()
  }

  pub fn has_shader(&self, shader: u64) -> bool {
    shader != 0 && self.draw.shaders.contains_key(key(shader))
  }

  pub fn delete_shader(&mut self, shader: u64) {
    if shader == 0 {
      return;
    }
    let key = key::<ShaderKey>(shader);
    let Some(record) = self.draw.shaders.get_mut(key) else {
      return;
    };
    // An attached shader stays until every program detaches it.
    record.deleted = true;
    self.release_shader(key);
  }

  pub fn has_program(&self, program: u64) -> bool {
    program != 0 && self.draw.programs.contains_key(key(program))
  }

  pub fn delete_program(&mut self, program: u64) {
    if program == 0 {
      return;
    }
    let key = key::<ProgramKey>(program);
    if self.draw.programs.get(key).is_none() {
      return;
    }
    if self.draw.program == Some(key) {
      // The installed program stays until `useProgram` selects another.
      if let Some(record) = self.draw.programs.get_mut(key) {
        record.deleted = true;
      }
      return;
    }
    self.destroy_program(key);
  }

  fn destroy_program(&mut self, key: ProgramKey) {
    let Some(program) = self.draw.programs.remove(key) else {
      return;
    };
    if self.draw.program == Some(key) {
      self.draw.program = None;
    }
    for shader in program.shaders {
      self.release_shader(shader);
    }
  }

  fn shader_attached(&self, key: ShaderKey) -> bool {
    self
      .draw
      .programs
      .values()
      .any(|program| program.shaders.contains(&key))
  }

  fn release_shader(&mut self, key: ShaderKey) {
    let flagged = self
      .draw
      .shaders
      .get(key)
      .is_some_and(|shader| shader.deleted);
    if flagged && !self.shader_attached(key) {
      self.draw.shaders.remove(key);
    }
  }

  /// Whether a binding, an attachment, or an active object names `id`.
  pub(crate) fn references(&self, kind: u8, id: u64) -> bool {
    use crate::objects as kinds;
    let draw = &self.draw;
    match kind {
      kinds::KIND_BUFFER => {
        let buffer = key::<BufferKey>(id);
        let vao_uses = |vao: &Vao| {
          vao.element == Some(buffer)
            || vao.attribs.iter().any(|a| a.buffer == Some(buffer))
        };
        [
          draw.array_buffer,
          draw.uniform_buffer,
          draw.copy_read,
          draw.copy_write,
          draw.pack_buffer,
          draw.generic_tf_buffer,
        ]
        .contains(&Some(buffer))
          || vao_uses(&draw.vao)
          || vao_uses(&draw.default_vao)
          || draw.vaos.values().any(vao_uses)
          || draw
            .indexed_uniforms
            .iter()
            .flatten()
            .any(|item| item.buffer == buffer)
          || draw.feedbacks.values().any(|feedback| {
            feedback
              .slots
              .iter()
              .flatten()
              .any(|item| item.buffer == buffer)
          })
      }
      kinds::KIND_TEXTURE => {
        let texture = Some(key::<crate::texture::TexKey>(id));
        draw.units.iter().any(|unit| unit.bound.contains(&texture))
          || draw.framebuffers.values().any(|fb| fb.attaches(true, id))
      }
      kinds::KIND_RENDERBUFFER => {
        draw.renderbuffer == Some(key::<crate::fbo::RboKey>(id))
          || draw.framebuffers.values().any(|fb| fb.attaches(false, id))
      }
      kinds::KIND_FRAMEBUFFER => {
        let framebuffer = Some(key::<crate::fbo::FbKey>(id));
        draw.draw_fbo == framebuffer || draw.read_fbo == framebuffer
      }
      kinds::KIND_PROGRAM => {
        let program = Some(key::<ProgramKey>(id));
        draw.program == program
          || draw
            .feedbacks
            .values()
            .any(|feedback| feedback.program == program)
      }
      kinds::KIND_SHADER => self.shader_attached(key::<ShaderKey>(id)),
      kinds::KIND_VERTEX_ARRAY => draw.bound_vao == Some(key::<VaoKey>(id)),
      kinds::KIND_SAMPLER => {
        draw.sampler_units.contains(&Some(key::<SamplerKey>(id)))
      }
      kinds::KIND_QUERY => {
        let query = Some(key::<QueryKey>(id));
        [
          draw.occlusion,
          draw.occlusion_conservative,
          draw.primitives_query,
        ]
        .contains(&query)
      }
      kinds::KIND_TRANSFORM_FEEDBACK => {
        let feedback = key::<FeedbackKey>(id);
        draw.bound_feedback == feedback
          || draw.feedbacks.get(feedback).is_some_and(|item| item.active)
      }
      // A sync is never bound.
      _ => false,
    }
  }

  /// Deletes a name script can no longer pass in. Returns the buffers that
  /// were only kept by it.
  pub(crate) fn delete_unreferenced(&mut self, kind: u8, id: u64) -> Vec<u64> {
    use crate::objects as kinds;
    match kind {
      kinds::KIND_BUFFER => return self.delete_buffer(id),
      kinds::KIND_VERTEX_ARRAY => return self.delete_vertex_array(id),
      kinds::KIND_TEXTURE => self.delete_texture(id),
      kinds::KIND_RENDERBUFFER => self.delete_renderbuffer(id),
      kinds::KIND_FRAMEBUFFER => self.delete_framebuffer(id),
      kinds::KIND_PROGRAM => self.delete_program(id),
      kinds::KIND_SHADER => self.delete_shader(id),
      kinds::KIND_SAMPLER => self.delete_sampler(id),
      kinds::KIND_SYNC => self.delete_sync(id),
      kinds::KIND_QUERY => self.delete_query(id),
      kinds::KIND_TRANSFORM_FEEDBACK => self.delete_transform_feedback(id),
      _ => {}
    }
    Vec::new()
  }

  pub fn has_vertex_array(&self, array: u64) -> bool {
    let key = key::<VaoKey>(array);
    self.draw.seen_vaos.contains(&key) && self.draw.vaos.contains_key(key)
  }

  /// Remove the vertex array. Buffer ids returned with it were kept only by
  /// that array after `deleteBuffer`.
  pub fn delete_vertex_array(&mut self, array: u64) -> Vec<u64> {
    if array == 0 {
      return Vec::new();
    }
    if !self.caps.vertex_array {
      self.set_error(INVALID_OPERATION);
      return Vec::new();
    }
    let key = key::<VaoKey>(array);
    if self.draw.vaos.remove(key).is_none() {
      return Vec::new();
    }
    self.draw.seen_vaos.remove(&key);
    if self.draw.bound_vao == Some(key) {
      self.draw.vao = self.draw.default_vao.clone();
      self.draw.bound_vao = None;
    }
    self.reap_deleted_buffers()
  }

  fn buffer_referenced(&self, key: BufferKey) -> bool {
    if vao_uses(&self.draw.vao, key) {
      return true;
    }
    if self.draw.bound_vao.is_some() && vao_uses(&self.draw.default_vao, key) {
      return true;
    }
    self
      .draw
      .vaos
      .iter()
      .any(|(id, vao)| self.draw.bound_vao != Some(id) && vao_uses(vao, key))
  }

  fn reap_deleted_buffers(&mut self) -> Vec<u64> {
    let deleted: Vec<BufferKey> = self
      .draw
      .buffers
      .iter()
      .filter(|(_, buffer)| buffer.deleted)
      .map(|(key, _)| key)
      .collect();
    let mut removed = Vec::new();
    for key in deleted {
      if self.buffer_referenced(key) {
        continue;
      }
      self.draw.buffers.remove(key);
      self.draw.vertex_cache.forget(key);
      removed.push(key.data().as_ffi());
    }
    removed
  }

  pub fn shader_parameter(&mut self, shader: u64, pname: u32) -> Option<i32> {
    if pname == COMPLETION_STATUS_KHR {
      let done = self.draw.shaders.get(key(shader)).map(|shader| {
        shader
          .pending
          .as_ref()
          .is_none_or(|pending| pending.job.done())
      });
      return self.completion_status(done);
    }
    if pname == COMPILE_STATUS {
      self.settle_shader(shader);
    }
    let (compiled, stage, deleted) = {
      let Some(shader) = self.draw.shaders.get(key(shader)) else {
        self.set_error(INVALID_OPERATION);
        return None;
      };
      (shader.compiled, shader.stage, shader.deleted)
    };
    match pname {
      0x8B81 => Some(i32::from(compiled)),
      0x8B80 => Some(i32::from(deleted)),
      0x8B4F => Some(match stage {
        glsl::Stage::Vertex => VERTEX_SHADER,
        glsl::Stage::Fragment => FRAGMENT_SHADER,
      } as i32),
      _ => {
        self.set_error(INVALID_ENUM);
        None
      }
    }
  }

  /// Translated GLSL 450, or an empty string when the compile has not succeeded.
  /// `None` when `shader` is not a shader of this context.
  pub fn translated_shader_source(&mut self, shader: u64) -> Option<String> {
    let Some(shader) = self.draw.shaders.get(key(shader)) else {
      self.set_error(0x0501);
      return None;
    };
    Some(if shader.compiled {
      shader.translated.clone()
    } else {
      String::new()
    })
  }

  pub fn program_parameter(&mut self, program: u64, pname: u32) -> Option<i32> {
    if pname == COMPLETION_STATUS_KHR {
      let done = self
        .draw
        .programs
        .get(key(program))
        .map(|program| program.pending.as_ref().is_none_or(LinkJob::done));
      return self.completion_status(done);
    }
    // These do not depend on the link.
    if !matches!(pname, DELETE_STATUS | ATTACHED_SHADERS) {
      self.settle_program(program);
    }
    let (
      linked,
      deleted,
      validated,
      attached,
      attributes,
      uniforms,
      blocks,
      varyings,
      feedback_mode,
    ) = {
      let Some(program) = self.draw.programs.get(key(program)) else {
        self.set_error(INVALID_OPERATION);
        return None;
      };
      let varyings = program
        .feedback
        .as_ref()
        .map(|request| request.names.len())
        .unwrap_or(0) as i32;
      let feedback_mode = match program.feedback.as_ref() {
        Some(request) if !request.interleaved => SEPARATE_ATTRIBS,
        _ => INTERLEAVED_ATTRIBS,
      } as i32;
      (
        program.link_ok,
        program.deleted,
        program.validated,
        program.shaders.len() as i32,
        program
          .linked
          .as_ref()
          .map(|item| {
            item.inputs.len()
              + usize::from(item.vertex_id.is_some())
              + usize::from(item.instance_id)
          })
          .unwrap_or(0) as i32,
        program
          .linked
          .as_ref()
          .map(|item| item.uniforms.len())
          .unwrap_or(0) as i32,
        program
          .linked
          .as_ref()
          .map(|item| item.plan.blocks.len())
          .unwrap_or(0) as i32,
        varyings,
        feedback_mode,
      )
    };
    match pname {
      0x8B82 => Some(i32::from(linked)),
      0x8B80 => Some(i32::from(deleted)),
      0x8B83 => Some(i32::from(validated)),
      0x8B85 => Some(attached),
      0x8B89 => Some(attributes),
      0x8B86 => Some(uniforms),
      0x8A36 => {
        if self.version < 2 {
          self.set_error(INVALID_ENUM);
          None
        } else {
          Some(blocks)
        }
      }
      0x8C83 if self.version >= 2 => Some(varyings),
      0x8C7F if self.version >= 2 => Some(feedback_mode),
      _ => {
        self.set_error(INVALID_ENUM);
        None
      }
    }
  }

  /// `done` is `None` when the object is not one of this context's.
  fn completion_status(&mut self, done: Option<bool>) -> Option<i32> {
    let Some(done) = done else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    if !self.caps.parallel_compile {
      self.set_error(INVALID_ENUM);
      return None;
    }
    Some(i32::from(done))
  }

  pub fn active_info(
    &mut self,
    program: u64,
    index: u32,
    uniform: bool,
  ) -> Option<ActiveInfo> {
    self.settle_program(program);
    let found = lookup_active(&self.draw, program, index, uniform);
    match found {
      Ok(info) => Some(info),
      Err(error) => {
        self.set_error(error);
        None
      }
    }
  }

  pub fn attached_shaders(&mut self, program: u64) -> Option<Vec<u64>> {
    let Some(program) = self.draw.programs.get(key(program)) else {
      self.set_error(INVALID_OPERATION);
      return None;
    };
    Some(
      program
        .shaders
        .iter()
        .map(|shader| shader.data().as_ffi())
        .collect(),
    )
  }
}

pub struct FixedState {
  pub array_buffer: u64,
  pub element_buffer: u64,
  pub uniform_buffer: u64,
  pub program: u64,
  pub vertex_array: u64,
  pub blend: bool,
  pub src_rgb: u32,
  pub dst_rgb: u32,
  pub src_alpha: u32,
  pub dst_alpha: u32,
  pub equation_rgb: u32,
  pub equation_alpha: u32,
  pub blend_color: [f32; 4],
  pub depth_test: bool,
  pub depth_func: u32,
  pub cull: bool,
  pub cull_face: u32,
  pub front_face: u32,
  pub dither: bool,
  pub stencil_test: bool,
  pub polygon_offset_fill: bool,
  pub sample_alpha_to_coverage: bool,
  pub sample_coverage: bool,
  pub line_width: f32,
  pub active_texture: u32,
}

pub struct ActiveInfo {
  pub name: String,
  pub size: i32,
  pub type_: u32,
}

fn ffi<K: Key>(key: Option<K>) -> u64 {
  key.map(|key| key.data().as_ffi()).unwrap_or(0)
}

fn detach_buffer(vao: &mut Vao, key: BufferKey) {
  if vao.element == Some(key) {
    vao.element = None;
  }
  for attrib in &mut vao.attribs {
    if attrib.buffer == Some(key) {
      attrib.buffer = None;
    }
  }
}

fn vao_uses(vao: &Vao, key: BufferKey) -> bool {
  vao.element == Some(key)
    || vao.attribs.iter().any(|attrib| attrib.buffer == Some(key))
}

/// Everything of a link that needs no device.
fn link_source(input: LinkInput) -> Result<LinkedSource, String> {
  let mut vertex = None;
  let mut fragment = None;
  let mut vertex_caps = glsl::ShaderCaps::default();
  let mut fragment_caps = glsl::ShaderCaps::default();
  for shader in input.shaders {
    let LinkShader {
      stage,
      caps,
      source,
      compiled,
      job,
    } = shader;
    if !job.map_or(compiled, |job| job.wait().is_ok()) {
      return Err("a shader has not been compiled".to_string());
    }
    match stage {
      Stage::Vertex if vertex.is_none() => {
        vertex = Some(source);
        vertex_caps = caps;
      }
      Stage::Fragment if fragment.is_none() => {
        fragment = Some(source);
        fragment_caps = caps;
      }
      _ => {
        return Err(
          "the program needs one vertex and one fragment shader".to_string(),
        );
      }
    }
  }
  let (Some(vertex), Some(fragment)) = (vertex, fragment) else {
    return Err(
      "the program needs one vertex and one fragment shader".to_string(),
    );
  };
  let (vs_rewritten, fs_rewritten, plan) = glsl::link_sources(
    &vertex,
    &fragment,
    input.webgl2,
    vertex_caps,
    fragment_caps,
    &input.bindings,
  )?;
  // naga's HLSL backend rejects these builtins. The query range is
  // [1, 1], so a one-pixel point's fragment coordinate is the center.
  let (vs_source, fs_source) = if input.point_sprites {
    (vs_rewritten.source.clone(), fs_rewritten.source.clone())
  } else {
    let vertex = glsl::lower_point_sprites(&vs_rewritten.source);
    let fragment = glsl::lower_point_sprites(&fs_rewritten.source);
    glsl::lower_frag_coord_w(&vertex, &fragment)
  };
  if let Some(location) = vs_rewritten.vertex_id
    && location >= input.max_vertex_attribs
  {
    return Err("gl_VertexID exceeds MAX_VERTEX_ATTRIBS".to_string());
  }
  if let Some(message) = texture_unit_link_error(
    &plan,
    input.max_fragment_textures,
    input.max_vertex_textures,
    input.max_combined_textures,
  ) {
    return Err(message);
  }
  let (render_vs, render_fs) =
    crate::varying::pack(&vs_source, &fs_source, input.varying_budget)?
      .unwrap_or_else(|| (vs_source.clone(), fs_source.clone()));
  let vs_ir = glsl::parse_naga(&render_vs, Stage::Vertex)?;
  let fs_ir = glsl::parse_naga(&render_fs, Stage::Fragment)?;
  let (span, uniforms, block_info) = reflect(&vs_ir, &fs_ir, &plan);
  let max_blocks = input.max_blocks;
  if block_info.iter().filter(|info| info.vertex).count() > max_blocks
    || block_info.iter().filter(|info| info.fragment).count() > max_blocks
  {
    return Err("too many uniform blocks in one stage".to_string());
  }
  let flat_ir = if render_fs.contains("gl_FragDepth") {
    let flat = glsl::discard_frag_depth(&render_fs);
    Some(glsl::parse_naga(&flat, Stage::Fragment)?)
  } else {
    None
  };
  let color_targets = fs_rewritten
    .outputs
    .iter()
    .map(|output| output.location.saturating_add(output.elements.max(1)))
    .max()
    .unwrap_or(1)
    .min(4) as u8;
  let feedback = match &input.feedback {
    Some(request) => crate::feedback::resolve(
      &request.names,
      request.interleaved,
      &vs_rewritten.outputs,
    )?,
    None => crate::feedback::Resolved::empty(),
  };
  // The hidden uniform that carries `gl_DepthRange` is reported by its
  // built-in name. It has no location, and a draw writes it.
  let mut uniforms = uniforms;
  let mut depth_range = Vec::new();
  let hidden = format!("{}.", glsl::DEPTH_RANGE_UNIFORM);
  for uni in &mut uniforms {
    let Some(field) = uni.name.strip_prefix(&hidden) else {
      continue;
    };
    let which = match field {
      "near" => DepthField::Near,
      "far" => DepthField::Far,
      _ => DepthField::Diff,
    };
    depth_range.push((uni.offset, which));
    uni.name = format!("gl_DepthRange.{field}");
    uni.located = false;
  }
  Ok(LinkedSource {
    vs_ir,
    fs_ir,
    flat_ir,
    span,
    uniforms,
    depth_range,
    block_info,
    plan,
    color_targets,
    draw_mask: fs_rewritten.draw_mask,
    outputs: fs_rewritten.outputs,
    vertex: vs_rewritten,
    vs_source,
    feedback,
  })
}

fn lookup_active(
  draw: &State,
  program: u64,
  index: u32,
  uniform: bool,
) -> Result<ActiveInfo, u32> {
  let Some(program) = draw.programs.get(key(program)) else {
    // A deleted program is `INVALID_VALUE`. A program from another
    // context never reaches this function.
    return Err(INVALID_VALUE);
  };
  let Some(linked) = program.linked.as_ref() else {
    return Err(INVALID_OPERATION);
  };
  if uniform {
    let Some(uni) = linked.uniforms.get(index as usize) else {
      return Err(INVALID_VALUE);
    };
    return Ok(ActiveInfo {
      name: active_uniform_name(uni),
      size: uni.count.max(1) as i32,
      type_: uniform_type(uni.kind, uni.boolean, &linked.plan.samplers),
    });
  }
  let user = linked.inputs.len();
  let index = index as usize;
  if let Some(input) = linked.inputs.get(index) {
    return Ok(ActiveInfo {
      name: input.name.clone(),
      size: 1,
      type_: glsl::type_enum(&input.type_name).unwrap_or(FLOAT),
    });
  }
  // Built-ins follow the declared attributes. They have no user location.
  let mut next = user;
  if linked.vertex_id.is_some() {
    if index == next {
      return Ok(builtin_attribute("gl_VertexID"));
    }
    next += 1;
  }
  if linked.instance_id && index == next {
    return Ok(builtin_attribute("gl_InstanceID"));
  }
  Err(INVALID_VALUE)
}

fn builtin_attribute(name: &str) -> ActiveInfo {
  ActiveInfo {
    name: name.to_string(),
    size: 1,
    type_: glsl::type_enum("int").unwrap_or(0x1404),
  }
}

fn active_uniform_name(uni: &Uni) -> String {
  if uni.array {
    format!("{}[0]", uni.name)
  } else {
    uni.name.clone()
  }
}

fn uniform_index(uniforms: &[Uni], name: &str) -> u32 {
  uniforms
    .iter()
    .position(|uni| uni.name == name || active_uniform_name(uni) == name)
    .map(|index| index as u32)
    .unwrap_or(0xFFFF_FFFF)
}

fn block_index_of(uni: &Uni) -> i32 {
  uni.block.map_or(-1, |block| block as i32)
}

/// How many times `name` appears as a whole identifier in `source`. An
/// input that appears only in its declaration is not read.
fn identifier_count(source: &str, name: &str) -> usize {
  let ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
  let bytes = source.as_bytes();
  source
    .match_indices(name)
    .filter(|(at, _)| {
      let before = at.checked_sub(1).map(|index| bytes[index]);
      let after = bytes.get(at + name.len()).copied();
      !before.is_some_and(ident) && !after.is_some_and(ident)
    })
    .count()
}

fn shader_class(type_name: &str) -> AttribClass {
  match type_name {
    "int" | "ivec2" | "ivec3" | "ivec4" => AttribClass::Int,
    "uint" | "uvec2" | "uvec3" | "uvec4" => AttribClass::Uint,
    _ => AttribClass::Float,
  }
}

fn integer_attribute(type_name: &str) -> bool {
  matches!(
    type_name,
    "int" | "ivec2" | "ivec3" | "ivec4" | "uint" | "uvec2" | "uvec3" | "uvec4"
  )
}

fn uniform_type(
  kind: UniKind,
  boolean: bool,
  samplers: &[glsl::SamplerUniform],
) -> u32 {
  if boolean {
    let components = match kind {
      UniKind::I32 { components } | UniKind::F32 { components } => components,
      _ => 1,
    };
    return match components {
      1 => 0x8B56,
      2 => 0x8B57,
      3 => 0x8B58,
      _ => 0x8B59,
    };
  }
  match kind {
    UniKind::F32 { components: 1 } => 0x1406,
    UniKind::F32 { components: 2 } => 0x8B50,
    UniKind::F32 { components: 3 } => 0x8B51,
    UniKind::F32 { components } => {
      let _ = components;
      0x8B52
    }
    UniKind::I32 { components: 1 } => 0x1404,
    UniKind::I32 { components: 2 } => 0x8B53,
    UniKind::I32 { components: 3 } => 0x8B54,
    UniKind::I32 { components } => {
      let _ = components;
      0x8B55
    }
    UniKind::U32 { components: 1 } => 0x1405,
    UniKind::U32 { components: 2 } => 0x8DC6,
    UniKind::U32 { components: 3 } => 0x8DC7,
    UniKind::U32 { components } => {
      let _ = components;
      0x8DC8
    }
    UniKind::Mat {
      columns: 2,
      rows: 2,
    } => 0x8B5A,
    UniKind::Mat {
      columns: 3,
      rows: 3,
    } => 0x8B5B,
    UniKind::Mat {
      columns: 4,
      rows: 4,
    } => 0x8B5C,
    UniKind::Mat {
      columns: 2,
      rows: 3,
    } => 0x8B65,
    UniKind::Mat {
      columns: 2,
      rows: 4,
    } => 0x8B66,
    UniKind::Mat {
      columns: 3,
      rows: 2,
    } => 0x8B67,
    UniKind::Mat {
      columns: 3,
      rows: 4,
    } => 0x8B68,
    UniKind::Mat {
      columns: 4,
      rows: 2,
    } => 0x8B69,
    UniKind::Mat { columns, rows } => {
      let _ = (columns, rows);
      0x8B6A
    }
    // The enum selects the texture target. `SAMPLER_2D` would bind a
    // cube, 3D, array, shadow, or integer sampler to `TEXTURE_2D`.
    UniKind::Sampler { index } => samplers
      .get(index)
      .map(|sampler| sampler.kind.gl_enum())
      .unwrap_or(0x8B5E),
  }
}

struct Fetched {
  location: u32,
  format: wgpu::VertexFormat,
  step: wgpu::VertexStepMode,
  data: Vec<u8>,
  /// The same vertices, already on the GPU. `data` is then empty.
  uploaded: Option<wgpu::Buffer>,
}

/// One `FLOAT` attribute read for `count` assembled vertices.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct VertexCacheKey {
  buffer: BufferKey,
  offset: i32,
  stride: i32,
  size: i32,
  components: usize,
  order: VertexOrder,
  count: u32,
}

/// Which vertices a draw reads, in the order it reads them.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum VertexOrder {
  /// `first..first + count`.
  Range { first: u32 },
  /// The indices at `offset` in an element buffer, assembled for `mode`.
  Elements {
    buffer: BufferKey,
    offset: u64,
    type_: u32,
    mode: u32,
  },
}

/// The element buffer range a `drawElements` call read its indices from.
#[derive(Clone, Copy)]
struct ElementRead {
  buffer: BufferKey,
  offset: u64,
  type_: u32,
}

/// Converted vertex data that later draws reuse while the WebGL buffer is
/// unchanged. Every write to a buffer forgets that buffer's entries.
#[derive(Default)]
struct VertexCache {
  entries: HashMap<VertexCacheKey, wgpu::Buffer>,
  bytes: u64,
}

impl VertexCache {
  /// Entries past this total are dropped before another is added.
  const LIMIT: u64 = 256 << 20;

  fn get(&self, key: &VertexCacheKey) -> Option<wgpu::Buffer> {
    self.entries.get(key).cloned()
  }

  fn insert(&mut self, key: VertexCacheKey, buffer: wgpu::Buffer) {
    if self.bytes + buffer.size() > Self::LIMIT {
      self.entries.clear();
      self.bytes = 0;
    }
    self.bytes += buffer.size();
    if let Some(old) = self.entries.insert(key, buffer) {
      self.bytes -= old.size();
    }
  }

  fn forget(&mut self, buffer: BufferKey) {
    if self.entries.is_empty() {
      return;
    }
    let mut freed = 0;
    self.entries.retain(|key, stored| {
      let keep = key.buffer != buffer
        && !matches!(
          key.order,
          VertexOrder::Elements { buffer: elements, .. } if elements == buffer
        );
      if !keep {
        freed += stored.size();
      }
      keep
    });
    self.bytes -= freed;
  }
}

/// A buffer for `data`, mapped at creation. Every component is 4 bytes, so
/// the data fills it.
fn upload_vertices(device: &wgpu::Device, data: &[u8]) -> wgpu::Buffer {
  upload_bytes(
    device,
    data,
    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
  )
}

/// A buffer that holds `data`, which is not empty and is a multiple of four
/// bytes long.
fn upload_bytes(
  device: &wgpu::Device,
  data: &[u8],
  usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgl-upload"),
    size: data.len() as u64,
    usage,
    mapped_at_creation: true,
  });
  buffer
    .slice(..)
    .get_mapped_range_mut()
    .unwrap()
    .copy_from_slice(data);
  buffer.unmap();
  buffer
}

pub(crate) fn key<K: Key>(raw: u64) -> K {
  K::from(KeyData::from_ffi(raw))
}

fn key_from_pipe(key: PipeKey) -> ProgramKey {
  ProgramKey::from(KeyData::from_ffi(key.program))
}

trait CopiedKind {
  fn copied_kind(&self) -> Option<UniCopy>;
}

struct UniCopy {
  kind: UniKind,
  boolean: bool,
  offset: u32,
  count: u32,
  stride: u32,
}

impl CopiedKind for Uni {
  fn copied_kind(&self) -> Option<UniCopy> {
    Some(UniCopy {
      kind: self.kind,
      boolean: self.boolean,
      offset: self.offset,
      count: self.count.max(1),
      stride: self.stride,
    })
  }
}

pub enum UniformRead {
  Invalid,
  Number(f32),
  Bool(bool),
  Bools(Vec<bool>),
  Int(i32),
  Ints(Vec<i32>),
  Sampler(i32),
  Floats(Vec<f32>),
}

pub enum IndexedParameter {
  Missing,
  Buffer(u64),
  Number(i32),
}

pub enum UniformQuery {
  Missing,
  Number(i32),
  Bool(bool),
  Bools(Vec<bool>),
  Ints(Vec<i32>),
  Uints(Vec<u32>),
  Text(String),
}

enum UniformScalars<'a> {
  Float(&'a [f32]),
  Int(&'a [i32]),
  Uint(&'a [u32]),
}

impl UniformScalars<'_> {
  fn len(&self) -> usize {
    match self {
      Self::Float(values) => values.len(),
      Self::Int(values) => values.len(),
      Self::Uint(values) => values.len(),
    }
  }
}

fn read_uniform_at(
  shadow: &[u8],
  uni: &UniCopy,
  element: usize,
  sets: usize,
) -> UniformRead {
  match uni.kind {
    UniKind::Mat { columns, rows } => {
      let mut values = Vec::new();
      for set in 0..sets {
        let base =
          uni.offset as usize + (element + set) * uni.stride.max(1) as usize;
        for column in 0..columns as usize {
          for row in 0..rows as usize {
            values.push(read_f32_at(shadow, base + column * 16 + row * 4));
          }
        }
      }
      if values.len() == 1 {
        UniformRead::Number(values[0])
      } else {
        UniformRead::Floats(values)
      }
    }
    UniKind::F32 { components } => {
      let mut values = Vec::new();
      for set in 0..sets {
        let base =
          uni.offset as usize + (element + set) * uni.stride.max(1) as usize;
        for component in 0..components as usize {
          values.push(read_f32_at(shadow, base + component * 4));
        }
      }
      if components == 1 && values.len() == 1 {
        UniformRead::Number(values[0])
      } else {
        UniformRead::Floats(values)
      }
    }
    UniKind::I32 { components } | UniKind::U32 { components } => {
      let mut values = Vec::new();
      for set in 0..sets {
        let base =
          uni.offset as usize + (element + set) * uni.stride.max(1) as usize;
        for component in 0..components as usize {
          values.push(read_i32_at(shadow, base + component * 4));
        }
      }
      if uni.boolean {
        let flags: Vec<bool> =
          values.into_iter().map(|value| value != 0).collect();
        if flags.len() == 1 {
          UniformRead::Bool(flags[0])
        } else {
          UniformRead::Bools(flags)
        }
      } else if values.len() == 1 {
        UniformRead::Int(values[0])
      } else {
        UniformRead::Ints(values)
      }
    }
    UniKind::Sampler { .. } => UniformRead::Invalid,
  }
}

fn read_element(bytes: &[u8], at: usize, type_size: usize) -> Option<u32> {
  let end = at.checked_add(type_size)?;
  let chunk = bytes.get(at..end)?;
  match type_size {
    1 => chunk.first().copied().map(u32::from),
    2 => {
      let mut word = [0u8; 2];
      word.copy_from_slice(chunk);
      Some(u32::from(u16::from_le_bytes(word)))
    }
    4 => {
      let mut word = [0u8; 4];
      word.copy_from_slice(chunk);
      Some(u32::from_le_bytes(word))
    }
    _ => None,
  }
}

fn read_i32_at(shadow: &[u8], at: usize) -> i32 {
  if at + 4 > shadow.len() {
    return 0;
  }
  i32::from_le_bytes(shadow[at..at + 4].try_into().unwrap())
}

fn read_f32_at(shadow: &[u8], at: usize) -> f32 {
  if at + 4 > shadow.len() {
    return 0.0;
  }
  f32::from_le_bytes(shadow[at..at + 4].try_into().unwrap())
}

fn write_matrix(
  shadow: &mut [u8],
  uni: &UniCopy,
  element: usize,
  values: &[f32],
) -> bool {
  let UniKind::Mat { columns, rows } = uni.kind else {
    return false;
  };
  let columns = columns as usize;
  let rows = rows as usize;
  let cells = columns * rows;
  if cells == 0 || !values.len().is_multiple_of(cells) {
    return false;
  }
  let sets = values.len() / cells;
  for set in 0..sets {
    let base =
      uni.offset as usize + (element + set) * uni.stride.max(1) as usize;
    for column in 0..columns {
      for row in 0..rows {
        let value = values[set * cells + column * rows + row];
        let at = base + column * 16 + row * 4;
        if at + 4 > shadow.len() {
          return false;
        }
        shadow[at..at + 4].copy_from_slice(&value.to_le_bytes());
      }
    }
  }
  true
}

fn reflect(
  vs: &naga::Module,
  fs: &naga::Module,
  plan: &Plan,
) -> (u32, Vec<Uni>, Vec<BlockInfo>) {
  let mut uniforms = Vec::new();
  let mut span = 0u32;
  if let Some((block_span, module, members)) =
    find_block(fs, plan).or_else(|| find_block(vs, plan))
  {
    span = block_span.max(16);
    for member in &plan.members {
      let Some(found) = members
        .iter()
        .find(|item| item.name.as_deref() == Some(member.name.as_str()))
      else {
        continue;
      };
      if member.ty == glsl::TypeKind::Struct {
        expand_struct_uniform(
          &mut uniforms,
          module,
          plan,
          &member.name,
          found.ty,
          found.offset,
        );
        continue;
      }
      // The block stores a 2-row matrix as `vec4 name[columns]`. The
      // active uniform is still the matrix, at the same column stride.
      if let Some(columns) = glsl::two_row_matrix_columns(member.ty) {
        uniforms.push(Uni {
          name: member.name.clone(),
          kind: UniKind::Mat { columns, rows: 2 },
          boolean: false,
          array: member.array,
          offset: found.offset,
          count: member.active.max(1),
          stride: u32::from(columns) * 16,
          located: true,
          block: None,
          row_major: false,
        });
        continue;
      }
      // The block stores each scalar or 2-component element in its own
      // `vec4` slot. The active uniform stays the declared type.
      if member.array && glsl::std140_array_slot(member.ty).is_some() {
        let boolean = matches!(
          member.ty,
          glsl::TypeKind::Scalar(glsl::Scalar::Bool)
            | glsl::TypeKind::Vector {
              scalar: glsl::Scalar::Bool,
              ..
            }
        );
        let kind = match member.ty {
          glsl::TypeKind::Scalar(glsl::Scalar::Float) => {
            UniKind::F32 { components: 1 }
          }
          glsl::TypeKind::Scalar(glsl::Scalar::Int | glsl::Scalar::Bool) => {
            UniKind::I32 { components: 1 }
          }
          glsl::TypeKind::Scalar(glsl::Scalar::Uint) => {
            UniKind::U32 { components: 1 }
          }
          glsl::TypeKind::Vector {
            scalar: glsl::Scalar::Float,
            size: 2,
          } => UniKind::F32 { components: 2 },
          glsl::TypeKind::Vector {
            scalar: glsl::Scalar::Int | glsl::Scalar::Bool,
            size: 2,
          } => UniKind::I32 { components: 2 },
          glsl::TypeKind::Vector {
            scalar: glsl::Scalar::Uint,
            size: 2,
          } => UniKind::U32 { components: 2 },
          _ => continue,
        };
        uniforms.push(Uni {
          name: member.name.clone(),
          kind,
          boolean,
          array: true,
          offset: found.offset,
          count: member.active.max(1),
          stride: 16,
          located: true,
          block: None,
          row_major: false,
        });
        continue;
      }
      let (kind, count, stride, array) = describe(module, found.ty);
      let count = if member.array {
        count.min(member.active).max(1)
      } else {
        count
      };
      uniforms.push(Uni {
        name: member.name.clone(),
        kind,
        boolean: matches!(
          member.type_name.as_str(),
          "bool" | "bvec2" | "bvec3" | "bvec4"
        ),
        array: array || member.count > 1,
        offset: found.offset,
        count,
        stride,
        located: true,
        block: None,
        row_major: false,
      });
    }
  }
  let mut emitted_samplers = HashSet::new();
  for (index, sampler) in plan.samplers.iter().enumerate() {
    if !emitted_samplers.insert(sampler.name.clone()) {
      continue;
    }
    uniforms.push(Uni {
      name: sampler.name.clone(),
      kind: UniKind::Sampler { index },
      boolean: false,
      // `sampler2D name[1]` is an array. The active name is `name[0]`.
      array: sampler.array || sampler.count > 1,
      offset: 0,
      count: sampler.count,
      stride: 0,
      located: true,
      block: None,
      row_major: false,
    });
  }
  if span as usize > 0
    && uniforms.iter().any(|uni| {
      matches!(
        uni.kind,
        UniKind::F32 { .. } | UniKind::I32 { .. } | UniKind::Mat { .. }
      )
    })
  {
    let end = uniforms
      .iter()
      .map(|uni| uni.offset + uni.stride.max(16) * uni.count.max(1))
      .max()
      .unwrap_or(span);
    span = span.max(end);
  }
  let mut blocks = Vec::with_capacity(plan.blocks.len());
  for (index, block) in plan.blocks.iter().enumerate() {
    let vertex = find_user_block(vs, block);
    let fragment = find_user_block(fs, block);
    let Some((module, members, size)) = fragment.or(vertex) else {
      blocks.push(BlockInfo::default());
      continue;
    };
    blocks.push(BlockInfo {
      size,
      vertex: vertex.is_some(),
      fragment: fragment.is_some(),
    });
    // A block with an instance name names its members with the block's
    // name.
    let prefix = match &block.instance {
      Some(_) => format!(
        "{}.",
        glsl::block_element(&block.name)
          .map_or(block.name.as_str(), |(name, _)| name)
      ),
      None => String::new(),
    };
    for member in &block.members {
      let Some(found) = members
        .iter()
        .find(|item| item.name.as_deref() == Some(member.name.as_str()))
      else {
        continue;
      };
      let declared = (member.ty != glsl::TypeKind::Struct).then_some(member.ty);
      expand_block_member(
        &mut uniforms,
        module,
        plan,
        BlockLeaf {
          name: format!("{prefix}{}", member.name),
          declared,
          array: Some(member.count > 0),
          columns: glsl::block_member_columns(member),
          row_major: member.row_major == Some(true)
            && matches!(member.ty, glsl::TypeKind::Matrix { .. }),
          block: index,
        },
        found.ty,
        found.offset,
      );
    }
  }
  (span, uniforms, blocks)
}

/// The data size of a uniform block and the stages that declare it.
#[derive(Clone, Copy, Default)]
struct BlockInfo {
  size: u32,
  vertex: bool,
  fragment: bool,
}

/// The struct a user uniform block declares, by its binding.
fn find_user_block<'a>(
  module: &'a naga::Module,
  block: &glsl::BlockUniform,
) -> Option<(&'a naga::Module, &'a [naga::StructMember], u32)> {
  module.global_variables.iter().find_map(|(_, global)| {
    if global.space != naga::AddressSpace::Uniform
      || global.binding.as_ref().map(|binding| binding.binding)
        != Some(block.wgpu_binding)
    {
      return None;
    }
    match &module.types[global.ty].inner {
      naga::TypeInner::Struct { members, span } => {
        Some((module, members.as_slice(), *span))
      }
      _ => None,
    }
  })
}

/// An active uniform of a block being named.
struct BlockLeaf {
  name: String,
  /// The declared type when it is known and not a struct. The block may
  /// store another.
  declared: Option<glsl::TypeKind>,
  /// Whether the declaration is an array, when that is known.
  array: Option<bool>,
  /// The `vec4` columns stored for each element of a two-row matrix,
  /// when that is known.
  columns: Option<u8>,
  row_major: bool,
  block: usize,
}

/// One active uniform per non-struct member. A struct contributes its
/// fields, and an array of structs each element's fields.
fn expand_block_member(
  uniforms: &mut Vec<Uni>,
  module: &naga::Module,
  plan: &Plan,
  leaf: BlockLeaf,
  ty: naga::Handle<naga::Type>,
  offset: u32,
) {
  match &module.types[ty].inner {
    naga::TypeInner::Struct { members, .. } => {
      let struct_name = module.types[ty].name.clone().unwrap_or_default();
      for member in members {
        let Some(field) = member.name.as_deref() else {
          continue;
        };
        let declared = glsl::declared_field_type(plan, &struct_name, field)
          .filter(|ty| *ty != glsl::TypeKind::Struct);
        expand_block_member(
          uniforms,
          module,
          plan,
          BlockLeaf {
            name: format!("{}.{field}", leaf.name),
            declared,
            array: None,
            columns: None,
            row_major: false,
            block: leaf.block,
          },
          member.ty,
          offset + member.offset,
        );
      }
    }
    naga::TypeInner::Array {
      base, size, stride, ..
    } if struct_type(module, *base) => {
      let count = match size {
        naga::ArraySize::Constant(count) => count.get(),
        _ => 1,
      };
      for at in 0..count {
        expand_block_member(
          uniforms,
          module,
          plan,
          BlockLeaf {
            name: format!("{}[{at}]", leaf.name),
            declared: None,
            array: None,
            columns: None,
            row_major: false,
            block: leaf.block,
          },
          *base,
          offset + at * stride,
        );
      }
    }
    _ => {
      let (mut kind, mut count, mut stride, mut array) = describe(module, ty);
      // A two-row matrix is stored as `vec4` columns.
      // A block member says how it is stored. A struct field stores a
      // two-row matrix as columns.
      let columns = match leaf.array {
        Some(_) => leaf.columns,
        None => leaf.declared.and_then(glsl::two_row_matrix_columns),
      };
      if let Some(columns) = columns {
        let columns = u32::from(columns);
        count = (count / columns).max(1);
        stride = columns * 16;
        array = leaf.array.unwrap_or(count > 1);
      }
      if let Some(declared) = leaf.declared
        && let Some(declared_kind) = block_member_kind(declared)
      {
        kind = declared_kind;
      }
      let boolean = matches!(
        leaf.declared,
        Some(
          glsl::TypeKind::Scalar(glsl::Scalar::Bool)
            | glsl::TypeKind::Vector {
              scalar: glsl::Scalar::Bool,
              ..
            }
        )
      );
      uniforms.push(Uni {
        name: leaf.name,
        kind,
        boolean,
        array,
        offset,
        count,
        stride: if array { stride } else { 0 },
        located: false,
        block: Some(leaf.block),
        row_major: leaf.row_major,
      });
    }
  }
}

fn block_member_kind(ty: glsl::TypeKind) -> Option<UniKind> {
  use glsl::{Scalar, TypeKind};
  Some(match ty {
    TypeKind::Scalar(Scalar::Float) => UniKind::F32 { components: 1 },
    TypeKind::Scalar(Scalar::Int | Scalar::Bool) => {
      UniKind::I32 { components: 1 }
    }
    TypeKind::Scalar(Scalar::Uint) => UniKind::U32 { components: 1 },
    TypeKind::Vector {
      scalar: Scalar::Float,
      size,
    } => UniKind::F32 { components: size },
    TypeKind::Vector {
      scalar: Scalar::Int | Scalar::Bool,
      size,
    } => UniKind::I32 { components: size },
    TypeKind::Vector {
      scalar: Scalar::Uint,
      size,
    } => UniKind::U32 { components: size },
    TypeKind::Matrix { columns, rows } => UniKind::Mat { columns, rows },
    TypeKind::Sampler(_) | TypeKind::Struct => return None,
  })
}

/// One active uniform per field. `lights[1].color` is its own location.
fn expand_struct_uniform(
  uniforms: &mut Vec<Uni>,
  module: &naga::Module,
  plan: &Plan,
  prefix: &str,
  ty: naga::Handle<naga::Type>,
  offset: u32,
) {
  match &module.types[ty].inner {
    naga::TypeInner::Array { base, size, stride } => {
      let count = match size {
        naga::ArraySize::Constant(count) => count.get(),
        _ => 1,
      };
      if struct_type(module, *base) {
        for index in 0..count {
          let name = format!("{prefix}[{index}]");
          expand_struct_uniform(
            uniforms,
            module,
            plan,
            &name,
            *base,
            offset + index * stride,
          );
        }
      }
    }
    naga::TypeInner::Struct { members, .. } => {
      for member in members {
        let Some(field) = member.name.as_deref() else {
          continue;
        };
        let name = format!("{prefix}.{field}");
        let at = offset + member.offset;
        if let Some(columns) =
          stored_matrix_columns(plan, module, ty, field, member.ty)
        {
          uniforms.push(Uni {
            name,
            kind: UniKind::Mat { columns, rows: 2 },
            boolean: false,
            array: false,
            offset: at,
            count: 1,
            stride: u32::from(columns) * 16,
            located: true,
            block: None,
            row_major: false,
          });
          continue;
        }
        if struct_type(module, member.ty)
          || matches!(
            module.types[member.ty].inner,
            naga::TypeInner::Array { base, .. } if struct_type(module, base)
          )
        {
          expand_struct_uniform(uniforms, module, plan, &name, member.ty, at);
          continue;
        }
        let (mut kind, count, stride, array) = describe(module, member.ty);
        // A uniform's struct copy stores a boolean as an integer, and an
        // array of scalars or 2-component vectors in `vec4` slots. The
        // active uniform keeps the declared type.
        let declared =
          module.types[ty].name.as_deref().and_then(|struct_name| {
            glsl::declared_field_type(plan, struct_name, field)
          });
        if let Some(declared) = declared
          && let Some(declared_kind) = block_member_kind(declared)
        {
          kind = declared_kind;
        }
        let boolean = matches!(
          declared,
          Some(
            glsl::TypeKind::Scalar(glsl::Scalar::Bool)
              | glsl::TypeKind::Vector {
                scalar: glsl::Scalar::Bool,
                ..
              }
          )
        );
        uniforms.push(Uni {
          name,
          kind,
          boolean,
          array,
          offset: at,
          count,
          stride,
          located: true,
          block: None,
          row_major: false,
        });
      }
    }
    _ => {}
  }
}

/// A two-row matrix field is stored as `vec4` columns. The active uniform
/// keeps the matrix type.
fn stored_matrix_columns(
  plan: &Plan,
  module: &naga::Module,
  struct_ty: naga::Handle<naga::Type>,
  field: &str,
  field_ty: naga::Handle<naga::Type>,
) -> Option<u8> {
  let struct_name = module.types[struct_ty].name.as_deref()?;
  let def = plan.structs.iter().find(|def| def.name == struct_name)?;
  let recorded = def.fields.iter().find(|item| item.name == field)?;
  if recorded.columns < 2 {
    return None;
  }
  let naga::TypeInner::Array { base, size, .. } = &module.types[field_ty].inner
  else {
    return None;
  };
  let naga::ArraySize::Constant(count) = size else {
    return None;
  };
  if count.get() != u32::from(recorded.columns) {
    return None;
  }
  match &module.types[*base].inner {
    naga::TypeInner::Vector {
      size: naga::VectorSize::Quad,
      scalar,
    } if scalar.kind == naga::ScalarKind::Float => Some(recorded.columns),
    _ => None,
  }
}

fn struct_type(module: &naga::Module, ty: naga::Handle<naga::Type>) -> bool {
  matches!(module.types[ty].inner, naga::TypeInner::Struct { .. })
}

fn find_block<'a>(
  module: &'a naga::Module,
  plan: &Plan,
) -> Option<(u32, &'a naga::Module, &'a [naga::StructMember])> {
  let first = plan.members.first()?;
  for (_, global) in module.global_variables.iter() {
    if global.space != naga::AddressSpace::Uniform {
      continue;
    }
    let naga::TypeInner::Struct { members, span } =
      &module.types[global.ty].inner
    else {
      continue;
    };
    if members
      .iter()
      .any(|member| member.name.as_deref() == Some(first.name.as_str()))
    {
      return Some((*span, module, members));
    }
  }
  None
}

fn describe(
  module: &naga::Module,
  ty: naga::Handle<naga::Type>,
) -> (UniKind, u32, u32, bool) {
  match &module.types[ty].inner {
    naga::TypeInner::Array { base, size, stride } => {
      let count = match size {
        naga::ArraySize::Constant(count) => count.get(),
        _ => 1,
      };
      let (kind, _, _, _) = describe(module, *base);
      (kind, count, *stride, true)
    }
    naga::TypeInner::Scalar(scalar) => (scalar_kind(*scalar, 1), 1, 4, false),
    naga::TypeInner::Vector { size, scalar } => {
      (scalar_kind(*scalar, *size as u8), 1, 16, false)
    }
    naga::TypeInner::Matrix { columns, rows, .. } => (
      UniKind::Mat {
        columns: *columns as u8,
        rows: *rows as u8,
      },
      1,
      *columns as u32 * 16,
      false,
    ),
    _ => (UniKind::F32 { components: 4 }, 1, 16, false),
  }
}

/// The name the API reports for a block. Element `k` of a block array `B`
/// is `B[k]`.
fn block_api_name(name: &str) -> String {
  match glsl::block_element(name) {
    Some((block, element)) => format!("{block}[{element}]"),
    None => name.to_string(),
  }
}

fn uniform_name_rejected(name: &str, webgl2: bool) -> bool {
  if name.chars().count() > glsl::identifier_limit(webgl2) {
    return true;
  }
  name.chars().any(|ch| {
    !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '.' | '[' | ']')
  })
}

/// Location of `name`, `name[0]`, or `name[index]` among fragment outputs.
fn output_location(outputs: &[IoVar], name: &str) -> Option<i32> {
  let (base, index, _) = split_uniform_name(name);
  let output = outputs.iter().find(|output| output.name == base)?;
  let elements = output.elements.max(1);
  if index >= elements {
    return None;
  }
  Some(output.location as i32 + index as i32)
}

/// `name`, or `name[index]` when the suffix is a decimal array index.
fn split_uniform_name(name: &str) -> (&str, u32, bool) {
  let Some(open) = name.rfind('[') else {
    return (name, 0, false);
  };
  if !name.ends_with(']') {
    return (name, 0, false);
  }
  let inner = &name[open + 1..name.len() - 1];
  if inner.is_empty() || !inner.bytes().all(|byte| byte.is_ascii_digit()) {
    return (name, 0, false);
  }
  match inner.parse::<u32>() {
    Ok(index) => (&name[..open], index, true),
    Err(_) => (name, 0, false),
  }
}

fn uniform_bytes(
  uni: &UniCopy,
  values: &UniformScalars<'_>,
  src: usize,
) -> [u8; 4] {
  match uni.kind {
    UniKind::F32 { .. } => {
      let value = match values {
        UniformScalars::Float(values) => values[src],
        UniformScalars::Int(values) => values[src] as f32,
        UniformScalars::Uint(values) => values[src] as f32,
      };
      value.to_le_bytes()
    }
    UniKind::I32 { .. } => {
      let value = if uni.boolean {
        let nonzero = match values {
          UniformScalars::Float(values) => values[src] != 0.0,
          UniformScalars::Int(values) => values[src] != 0,
          UniformScalars::Uint(values) => values[src] != 0,
        };
        i32::from(nonzero)
      } else {
        match values {
          UniformScalars::Int(values) => values[src],
          UniformScalars::Uint(values) => values[src] as i32,
          UniformScalars::Float(values) => f32_to_i32(values[src]),
        }
      };
      value.to_le_bytes()
    }
    UniKind::U32 { .. } => {
      let value = match values {
        UniformScalars::Uint(values) => values[src],
        UniformScalars::Int(values) => values[src] as u32,
        UniformScalars::Float(values) => f32_to_u32(values[src]),
      };
      value.to_le_bytes()
    }
    UniKind::Mat { .. } | UniKind::Sampler { .. } => 0f32.to_le_bytes(),
  }
}

fn f32_to_i32(value: f32) -> i32 {
  if !value.is_finite() {
    return 0;
  }
  let rounded = value.round();
  if rounded >= i32::MAX as f32 {
    return i32::MAX;
  }
  if rounded <= i32::MIN as f32 {
    return i32::MIN;
  }
  rounded as i32
}

fn f32_to_u32(value: f32) -> u32 {
  if !value.is_finite() || value <= 0.0 {
    return 0;
  }
  let rounded = value.round();
  if rounded >= u32::MAX as f32 {
    return u32::MAX;
  }
  rounded as u32
}

fn scalar_kind(scalar: naga::Scalar, components: u8) -> UniKind {
  match scalar.kind {
    naga::ScalarKind::Sint | naga::ScalarKind::Bool => {
      UniKind::I32 { components }
    }
    naga::ScalarKind::Uint => UniKind::U32 { components },
    _ => UniKind::F32 { components },
  }
}

fn texture_unit_link_error(
  plan: &Plan,
  fragment_limit: u32,
  vertex_limit: u32,
  combined_limit: u32,
) -> Option<String> {
  let fragment = plan
    .samplers
    .iter()
    .filter(|sampler| sampler.fragment)
    .count();
  let vertex = plan
    .samplers
    .iter()
    .filter(|sampler| sampler.vertex)
    .count();
  if fragment > fragment_limit as usize {
    return Some(format!(
      "the fragment shader uses {fragment} texture samplers"
    ));
  }
  if vertex > vertex_limit as usize {
    return Some(format!("the vertex shader uses {vertex} texture samplers"));
  }
  if plan.samplers.len() > combined_limit as usize {
    return Some(format!(
      "the program uses {} texture samplers",
      plan.samplers.len()
    ));
  }
  None
}

fn sampler_stages(sampler: &glsl::SamplerUniform) -> wgpu::ShaderStages {
  let mut stages = wgpu::ShaderStages::empty();
  if sampler.vertex {
    stages |= wgpu::ShaderStages::VERTEX;
  }
  if sampler.fragment {
    stages |= wgpu::ShaderStages::FRAGMENT;
  }
  stages
}

fn compute_layout_entries(plan: &Plan) -> Vec<wgpu::BindGroupLayoutEntry> {
  layout_entries(plan, &[])
    .into_iter()
    .map(|mut entry| {
      entry.visibility = wgpu::ShaderStages::COMPUTE;
      entry
    })
    .collect()
}

fn feedback_mode_matches(begin: u32, draw: u32) -> bool {
  match begin {
    0x0000 => draw == 0x0000,
    0x0001 => matches!(draw, 0x0001..=0x0003),
    0x0004 => matches!(draw, 0x0004..=0x0006),
    _ => false,
  }
}

struct CaptureDraw<'a> {
  device: &'a wgpu::Device,
  mode: u32,
  assembled: &'a [u32],
  instances: u32,
  source: &'a str,
  resolved: &'a crate::feedback::Resolved,
  plan: &'a Plan,
  uniform: &'a Option<wgpu::Buffer>,
  sampler_units: &'a [i32],
  block_bindings: &'a [u32],
  fetched: &'a [Fetched],
}

/// `blocks` gives the stages each uniform block is read in. A block that is
/// not listed is visible to both.
fn layout_entries(
  plan: &Plan,
  blocks: &[BlockInfo],
) -> Vec<wgpu::BindGroupLayoutEntry> {
  let mut entries = Vec::new();
  if let Some(binding) = plan.default_binding {
    entries.push(uniform_entry(binding));
  }
  if let Some(binding) = plan.int_state_binding {
    entries.push(uniform_entry(binding));
  }
  for sampler in &plan.samplers {
    let visibility = sampler_stages(sampler);
    let (sample_type, sampler_type) = binding_sample(sampler.kind);
    entries.push(wgpu::BindGroupLayoutEntry {
      binding: sampler.texture_binding,
      visibility,
      ty: wgpu::BindingType::Texture {
        sample_type,
        view_dimension: view_dimension(sampler.kind),
        multisampled: false,
      },
      count: None,
    });
    entries.push(wgpu::BindGroupLayoutEntry {
      binding: sampler.sampler_binding,
      visibility,
      ty: wgpu::BindingType::Sampler(sampler_type),
      count: None,
    });
  }
  for (index, block) in plan.blocks.iter().enumerate() {
    let mut entry = uniform_entry(block.wgpu_binding);
    // Only the stages that read a block count against their limit.
    if let Some(info) = blocks.get(index) {
      entry.visibility = wgpu::ShaderStages::NONE;
      if info.vertex {
        entry.visibility |= wgpu::ShaderStages::VERTEX;
      }
      if info.fragment {
        entry.visibility |= wgpu::ShaderStages::FRAGMENT;
      }
    }
    entries.push(entry);
  }
  entries
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
  wgpu::BindGroupLayoutEntry {
    binding,
    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
    ty: wgpu::BindingType::Buffer {
      ty: wgpu::BufferBindingType::Uniform,
      has_dynamic_offset: false,
      min_binding_size: None,
    },
    count: None,
  }
}

fn binding_sample(
  kind: glsl::SamplerKind,
) -> (wgpu::TextureSampleType, wgpu::SamplerBindingType) {
  match kind.class {
    glsl::SamplerClass::Float => (
      wgpu::TextureSampleType::Float { filterable: true },
      wgpu::SamplerBindingType::Filtering,
    ),
    glsl::SamplerClass::Shadow => (
      wgpu::TextureSampleType::Depth,
      wgpu::SamplerBindingType::Comparison,
    ),
    glsl::SamplerClass::Int => (
      wgpu::TextureSampleType::Sint,
      wgpu::SamplerBindingType::NonFiltering,
    ),
    glsl::SamplerClass::Uint => (
      wgpu::TextureSampleType::Uint,
      wgpu::SamplerBindingType::NonFiltering,
    ),
  }
}

fn integer_class(class: glsl::SamplerClass) -> bool {
  matches!(class, glsl::SamplerClass::Int | glsl::SamplerClass::Uint)
}

fn view_dimension(kind: glsl::SamplerKind) -> wgpu::TextureViewDimension {
  match kind.dim {
    glsl::SamplerDim::D2 => wgpu::TextureViewDimension::D2,
    // The shader reads an integer cube as a six-layer array.
    glsl::SamplerDim::Cube if integer_class(kind.class) => {
      wgpu::TextureViewDimension::D2Array
    }
    glsl::SamplerDim::Cube => wgpu::TextureViewDimension::Cube,
    glsl::SamplerDim::D3 => wgpu::TextureViewDimension::D3,
    glsl::SamplerDim::D2Array => wgpu::TextureViewDimension::D2Array,
  }
}

fn solid_view(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  dimension: wgpu::TextureDimension,
  layers: u32,
  view_dimension: wgpu::TextureViewDimension,
  format: wgpu::TextureFormat,
) -> wgpu::TextureView {
  let depth = format.is_depth_stencil_format();
  let texture = device.create_texture(&wgpu::TextureDescriptor {
    label: Some("yuzuko-webgl-placeholder"),
    size: wgpu::Extent3d {
      width: 1,
      height: 1,
      depth_or_array_layers: layers,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension,
    format,
    usage: if depth {
      wgpu::TextureUsages::TEXTURE_BINDING
        | wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
      wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
    },
    view_formats: &[],
  });
  if depth {
    // A depth texture cannot be a copy destination. Every layer is cleared
    // to depth 1, so a shadow lookup with a reference in [0, 1] passes.
    let mut encoder =
      device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yuzuko-webgl-placeholder"),
      });
    for layer in 0..layers {
      let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2),
        base_array_layer: layer,
        array_layer_count: Some(1),
        ..Default::default()
      });
      encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("yuzuko-webgl-placeholder"),
        color_attachments: &[],
        depth_stencil_attachment: Some(
          wgpu::RenderPassDepthStencilAttachment {
            view: &view,
            depth_ops: Some(wgpu::Operations {
              load: wgpu::LoadOp::Clear(1.0),
              store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
          },
        ),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
    }
    queue.submit([encoder.finish()]);
    return texture.create_view(&wgpu::TextureViewDescriptor {
      dimension: Some(view_dimension),
      ..Default::default()
    });
  }
  let mut data = vec![0u8; 256 * layers as usize];
  if format == wgpu::TextureFormat::Rgba8Unorm {
    for layer in 0..layers as usize {
      data[layer * 256 + 3] = 255;
    }
  }
  queue.write_texture(
    texture.as_image_copy(),
    &data,
    wgpu::TexelCopyBufferLayout {
      offset: 0,
      bytes_per_row: Some(256),
      rows_per_image: Some(1),
    },
    texture.size(),
  );
  texture.create_view(&wgpu::TextureViewDescriptor {
    dimension: Some(view_dimension),
    ..Default::default()
  })
}

fn try_reserve_vertices(
  data: &mut Vec<u8>,
  count: usize,
  components: usize,
) -> bool {
  count
    .checked_mul(components)
    .and_then(|bytes| bytes.checked_mul(4))
    .filter(|bytes| isize::try_from(*bytes).is_ok())
    .is_some_and(|bytes| data.try_reserve(bytes).is_ok())
}

fn assemble(mode: u32, indices: &[u32]) -> Option<Vec<u32>> {
  let mut out = Vec::new();
  match mode {
    0x0000 => out.extend_from_slice(indices),
    0x0001 => {
      let pairs = indices.len() / 2;
      out.extend_from_slice(&indices[..pairs * 2]);
    }
    0x0003 => {
      if indices.len() >= 2 {
        for pair in indices.windows(2) {
          out.extend_from_slice(pair);
        }
      }
    }
    0x0002 => {
      if indices.len() >= 2 {
        for pair in indices.windows(2) {
          out.extend_from_slice(pair);
        }
        out.push(indices[indices.len() - 1]);
        out.push(indices[0]);
      }
    }
    0x0004 => {
      let triples = indices.len() / 3;
      out.extend_from_slice(&indices[..triples * 3]);
    }
    0x0005 => {
      if indices.len() >= 3 {
        for index in 0..indices.len() - 2 {
          let winding = if index % 2 == 0 {
            [indices[index], indices[index + 1], indices[index + 2]]
          } else {
            [indices[index + 1], indices[index], indices[index + 2]]
          };
          out.extend_from_slice(&winding);
        }
      }
    }
    0x0006 => {
      if indices.len() >= 3 {
        for index in 1..indices.len() - 1 {
          out.extend_from_slice(&[
            indices[0],
            indices[index],
            indices[index + 1],
          ]);
        }
      }
    }
    _ => return None,
  }
  Some(out)
}

/// A matrix attribute is stored as one column vector per location. The
/// active attribute stays the matrix; the draw reads the columns Three.js
/// bound at the following locations.
fn expand_matrix_attributes(inputs: &[IoVar]) -> Vec<IoVar> {
  let mut out = Vec::new();
  for input in inputs {
    let Some((columns, column_type)) = matrix_attribute(&input.type_name)
    else {
      out.push(input.clone());
      continue;
    };
    for column in 0..columns {
      out.push(IoVar {
        name: format!("{}_yzk_c{column}", input.name),
        location: input.location + column,
        elements: 1,
        type_name: column_type.to_string(),
      });
    }
  }
  out
}

fn matrix_attribute(type_name: &str) -> Option<(u32, &'static str)> {
  match type_name {
    "mat2" | "mat2x2" => Some((2, "vec2")),
    "mat3" | "mat3x3" => Some((3, "vec3")),
    "mat4" | "mat4x4" => Some((4, "vec4")),
    "mat2x3" => Some((2, "vec3")),
    "mat2x4" => Some((2, "vec4")),
    "mat3x2" => Some((3, "vec2")),
    "mat3x4" => Some((3, "vec4")),
    "mat4x2" => Some((4, "vec2")),
    "mat4x3" => Some((4, "vec3")),
    _ => None,
  }
}

fn components(type_name: &str) -> usize {
  match type_name {
    "float" | "int" | "uint" | "bool" => 1,
    "vec2" | "ivec2" | "uvec2" | "bvec2" => 2,
    "vec3" | "ivec3" | "uvec3" | "bvec3" => 3,
    _ => 4,
  }
}

fn format_size(format: wgpu::VertexFormat) -> u64 {
  match format {
    wgpu::VertexFormat::Float32
    | wgpu::VertexFormat::Sint32
    | wgpu::VertexFormat::Uint32 => 4,
    wgpu::VertexFormat::Float32x2
    | wgpu::VertexFormat::Sint32x2
    | wgpu::VertexFormat::Uint32x2 => 8,
    wgpu::VertexFormat::Float32x3
    | wgpu::VertexFormat::Sint32x3
    | wgpu::VertexFormat::Uint32x3 => 12,
    _ => 16,
  }
}

fn vertex_format(type_name: &str) -> wgpu::VertexFormat {
  match type_name {
    "float" => wgpu::VertexFormat::Float32,
    "vec2" => wgpu::VertexFormat::Float32x2,
    "vec3" => wgpu::VertexFormat::Float32x3,
    "int" => wgpu::VertexFormat::Sint32,
    "ivec2" => wgpu::VertexFormat::Sint32x2,
    "ivec3" => wgpu::VertexFormat::Sint32x3,
    "ivec4" => wgpu::VertexFormat::Sint32x4,
    "uint" => wgpu::VertexFormat::Uint32,
    "uvec2" => wgpu::VertexFormat::Uint32x2,
    "uvec3" => wgpu::VertexFormat::Uint32x3,
    "uvec4" => wgpu::VertexFormat::Uint32x4,
    _ => wgpu::VertexFormat::Float32x4,
  }
}

fn type_size(type_: u32) -> usize {
  match type_ {
    0x1400 | 0x1401 => 1,
    0x1402 | 0x1403 => 2,
    0x1404..=0x1406 => 4,
    _ => 0,
  }
}

fn fetch_integer(
  bytes: &[u8],
  offset: i32,
  stride: i32,
  index: u32,
  size: i32,
  type_: u32,
) -> [u32; 4] {
  let size = size.clamp(1, 4) as usize;
  let type_size = type_size(type_).max(1);
  let stride = if stride == 0 {
    size * type_size
  } else {
    stride as usize
  };
  let start = offset as usize + index as usize * stride;
  let mut out = [0, 0, 0, 1];
  for (component, slot) in out.iter_mut().enumerate().take(size) {
    *slot = read_integer(bytes, start + component * type_size, type_);
  }
  out
}

fn read_integer(bytes: &[u8], at: usize, type_: u32) -> u32 {
  if at >= bytes.len() {
    return 0;
  }
  match type_ {
    0x1400 => bytes[at] as i8 as u32,
    0x1401 => u32::from(bytes[at]),
    0x1402 => {
      if at + 2 > bytes.len() {
        return 0;
      }
      i16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as u32
    }
    0x1403 => {
      if at + 2 > bytes.len() {
        return 0;
      }
      u32::from(u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()))
    }
    0x1404 => {
      if at + 4 > bytes.len() {
        return 0;
      }
      u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }
    0x1405 => {
      if at + 4 > bytes.len() {
        return 0;
      }
      u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }
    _ => 0,
  }
}

/// Appends `count` vertices of a `FLOAT` attribute, `shader_components` floats
/// each, as `fetch` would produce them. `source` maps a vertex slot to the
/// element it reads. A vertex that runs past the buffer reads its components
/// one at a time, so a component outside the buffer is 0.
fn copy_float_attribute(
  data: &mut Vec<u8>,
  bytes: &[u8],
  attrib: Attrib,
  shader_components: usize,
  count: u32,
  source: impl Fn(u32) -> u32,
) {
  const DEFAULTS: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
  let size = attrib.size.clamp(1, 4) as usize;
  let copied = size.min(shader_components) * 4;
  let stride = if attrib.stride == 0 {
    size * 4
  } else {
    attrib.stride as usize
  };
  let offset = attrib.offset as usize;
  for slot in 0..count {
    let start = offset + source(slot) as usize * stride;
    match bytes.get(start..start + copied) {
      Some(row) => data.extend_from_slice(row),
      None => {
        let value = fetch(
          bytes,
          attrib.offset,
          attrib.stride,
          source(slot),
          attrib.size,
          FLOAT,
          false,
        );
        for component in value.iter().take(copied / 4) {
          data.extend(component.to_le_bytes());
        }
      }
    }
    for component in DEFAULTS.iter().take(shader_components).skip(size) {
      data.extend(component.to_le_bytes());
    }
  }
}

fn fetch(
  bytes: &[u8],
  offset: i32,
  stride: i32,
  index: u32,
  size: i32,
  type_: u32,
  normalized: bool,
) -> [f32; 4] {
  let size = size.clamp(1, 4) as usize;
  let type_size = type_size(type_).max(1);
  let stride = if stride == 0 {
    size * type_size
  } else {
    stride as usize
  };
  let start = offset as usize + index as usize * stride;
  let mut out = [0.0, 0.0, 0.0, 1.0];
  for (component, slot) in out.iter_mut().enumerate().take(size) {
    *slot =
      read_component(bytes, start + component * type_size, type_, normalized);
  }
  out
}

fn read_component(
  bytes: &[u8],
  at: usize,
  type_: u32,
  normalized: bool,
) -> f32 {
  if at >= bytes.len() {
    return 0.0;
  }
  match type_ {
    0x1406 => {
      if at + 4 > bytes.len() {
        return 0.0;
      }
      f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }
    0x1401 => {
      let value = bytes[at];
      if normalized {
        value as f32 / 255.0
      } else {
        value as f32
      }
    }
    0x1400 => {
      let value = bytes[at] as i8;
      if normalized {
        (value as f32 / 127.0).max(-1.0)
      } else {
        value as f32
      }
    }
    0x1403 => {
      if at + 2 > bytes.len() {
        return 0.0;
      }
      let value = u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
      if normalized {
        value as f32 / 65535.0
      } else {
        value as f32
      }
    }
    0x1402 => {
      if at + 2 > bytes.len() {
        return 0.0;
      }
      let value = i16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
      if normalized {
        (value as f32 / 32767.0).max(-1.0)
      } else {
        value as f32
      }
    }
    0x1405 => {
      if at + 4 > bytes.len() {
        return 0.0;
      }
      u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as f32
    }
    0x1404 => {
      if at + 4 > bytes.len() {
        return 0.0;
      }
      i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as f32
    }
    _ => 0.0,
  }
}

fn blend_factor(factor: u32) -> Option<wgpu::BlendFactor> {
  Some(match factor {
    0 => wgpu::BlendFactor::Zero,
    1 => wgpu::BlendFactor::One,
    0x0300 => wgpu::BlendFactor::Src,
    0x0301 => wgpu::BlendFactor::OneMinusSrc,
    0x0302 => wgpu::BlendFactor::SrcAlpha,
    0x0303 => wgpu::BlendFactor::OneMinusSrcAlpha,
    0x0304 => wgpu::BlendFactor::DstAlpha,
    0x0305 => wgpu::BlendFactor::OneMinusDstAlpha,
    0x0306 => wgpu::BlendFactor::Dst,
    0x0307 => wgpu::BlendFactor::OneMinusDst,
    0x0308 => wgpu::BlendFactor::SrcAlphaSaturated,
    0x8001 | 0x8003 => wgpu::BlendFactor::Constant,
    0x8002 | 0x8004 => wgpu::BlendFactor::OneMinusConstant,
    _ => return None,
  })
}

fn blend_op(op: u32, minmax: bool) -> Option<wgpu::BlendOperation> {
  Some(match op {
    0x8006 => wgpu::BlendOperation::Add,
    0x800A => wgpu::BlendOperation::Subtract,
    0x800B => wgpu::BlendOperation::ReverseSubtract,
    0x8007 if minmax => wgpu::BlendOperation::Min,
    0x8008 if minmax => wgpu::BlendOperation::Max,
    _ => return None,
  })
}

fn is_stencil_face(face: u32) -> bool {
  matches!(face, 0x0404 | 0x0405 | 0x0408)
}

fn stencil_operation(op: u32) -> Option<wgpu::StencilOperation> {
  Some(match op {
    0x0000 => wgpu::StencilOperation::Zero,
    0x1E00 => wgpu::StencilOperation::Keep,
    0x1E01 => wgpu::StencilOperation::Replace,
    0x1E02 => wgpu::StencilOperation::IncrementClamp,
    0x1E03 => wgpu::StencilOperation::DecrementClamp,
    0x150A => wgpu::StencilOperation::Invert,
    0x8507 => wgpu::StencilOperation::IncrementWrap,
    0x8508 => wgpu::StencilOperation::DecrementWrap,
    _ => return None,
  })
}

fn stencil_key(
  front: &StencilFace,
  back: &StencilFace,
  side: StencilSide,
) -> StencilKey {
  let masks = match side {
    StencilSide::Back => back,
    StencilSide::Front => front,
  };
  StencilKey {
    on: true,
    front_func: front.func,
    front_fail: front.fail,
    front_zfail: front.zfail,
    front_zpass: front.zpass,
    back_func: back.func,
    back_fail: back.fail,
    back_zfail: back.zfail,
    back_zpass: back.zpass,
    read_mask: masks.value_mask,
    write_mask: masks.write_mask,
  }
}

fn stencil_reference_value(
  front: &StencilFace,
  back: &StencilFace,
  side: StencilSide,
) -> u32 {
  let face = match side {
    StencilSide::Back => back,
    StencilSide::Front => front,
  };
  face.reference.clamp(0, 255) as u32
}

fn stencil_pipeline(key: &StencilKey) -> wgpu::StencilState {
  if !key.on {
    return wgpu::StencilState::default();
  }
  wgpu::StencilState {
    front: stencil_face_state(
      key.front_func,
      key.front_fail,
      key.front_zfail,
      key.front_zpass,
    ),
    back: stencil_face_state(
      key.back_func,
      key.back_fail,
      key.back_zfail,
      key.back_zpass,
    ),
    read_mask: key.read_mask,
    write_mask: key.write_mask,
  }
}

fn stencil_face_state(
  func: u32,
  fail: u32,
  zfail: u32,
  zpass: u32,
) -> wgpu::StencilFaceState {
  wgpu::StencilFaceState {
    compare: compare(func).unwrap_or(wgpu::CompareFunction::Always),
    fail_op: stencil_operation(fail).unwrap_or(wgpu::StencilOperation::Keep),
    depth_fail_op: stencil_operation(zfail)
      .unwrap_or(wgpu::StencilOperation::Keep),
    pass_op: stencil_operation(zpass).unwrap_or(wgpu::StencilOperation::Keep),
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StencilSide {
  Front,
  Back,
}

/// wgpu stores one reference and one pair of masks. Culling selects the
/// rasterized face. With culling off, a draw whose triangles are all back
/// faces uses the back values. A draw that includes a front face uses the
/// front values for both.
fn stencil_side(
  cull: bool,
  cull_face: u32,
  front_cw: bool,
  mode: u32,
  fetched: &[Fetched],
  vertices: usize,
) -> StencilSide {
  if cull {
    return if cull_face == 0x0404 {
      StencilSide::Back
    } else {
      StencilSide::Front
    };
  }
  if !matches!(mode, 0x0004..=0x0006) {
    return StencilSide::Front;
  }
  let Some(crosses) = position_crosses(fetched, vertices) else {
    return StencilSide::Front;
  };
  let mut saw_front = false;
  let mut saw_back = false;
  for cross in crosses {
    if cross == 0.0 {
      continue;
    }
    let ccw = cross > 0.0;
    let front = if front_cw { !ccw } else { ccw };
    if front {
      saw_front = true;
    } else {
      saw_back = true;
    }
  }
  if saw_back && !saw_front {
    StencilSide::Back
  } else {
    StencilSide::Front
  }
}

fn position_crosses(fetched: &[Fetched], vertices: usize) -> Option<Vec<f32>> {
  let position = fetched
    .iter()
    .filter(|item| item.step == wgpu::VertexStepMode::Vertex)
    .filter(|item| {
      matches!(
        item.format,
        wgpu::VertexFormat::Float32x2
          | wgpu::VertexFormat::Float32x3
          | wgpu::VertexFormat::Float32x4
      )
    })
    .min_by_key(|item| item.location)?;
  let stride = format_size(position.format) as usize;
  if stride < 8 || vertices < 3 {
    return Some(Vec::new());
  }
  let mut crosses = Vec::new();
  for triangle in 0..vertices / 3 {
    let point = |vertex: usize| -> Option<(f32, f32)> {
      let at = (triangle * 3 + vertex) * stride;
      if at + 8 > position.data.len() {
        return None;
      }
      let x = f32::from_le_bytes(position.data[at..at + 4].try_into().ok()?);
      let y =
        f32::from_le_bytes(position.data[at + 4..at + 8].try_into().ok()?);
      Some((x, y))
    };
    let (ax, ay) = point(0)?;
    let (bx, by) = point(1)?;
    let (cx, cy) = point(2)?;
    crosses.push((bx - ax) * (cy - ay) - (by - ay) * (cx - ax));
  }
  Some(crosses)
}

pub(crate) fn compare(func: u32) -> Option<wgpu::CompareFunction> {
  Some(match func {
    0x0200 => wgpu::CompareFunction::Never,
    0x0201 => wgpu::CompareFunction::Less,
    0x0202 => wgpu::CompareFunction::Equal,
    0x0203 => wgpu::CompareFunction::LessEqual,
    0x0204 => wgpu::CompareFunction::Greater,
    0x0205 => wgpu::CompareFunction::NotEqual,
    0x0206 => wgpu::CompareFunction::GreaterEqual,
    0x0207 => wgpu::CompareFunction::Always,
    _ => return None,
  })
}

fn draw_mask(
  mask: [bool; 4],
  drawing_alpha: bool,
  framebuffer: bool,
  images: &crate::fbo::PassImages,
) -> u8 {
  let rgb = framebuffer
    && images.colors.iter().any(|color| color.is_some())
    && images.colors.iter().flatten().all(|color| !color.alpha);
  let mut bits = crate::engine::mask_bits(mask, drawing_alpha || framebuffer);
  if rgb {
    bits &= !8u8;
  }
  // A channel the format lacks keeps its stored 0 or alpha 1.
  if framebuffer
    && let Some(channels) = images
      .colors
      .iter()
      .flatten()
      .map(|color| color.channels)
      .min()
    && channels < 4
  {
    bits &= (1u8 << channels) - 1;
  }
  bits
}

//! GLSL ES 1.00 and 3.00 rewritten to desktop GLSL 450 for naga.
//!
//! naga's GLSL frontend accepts `#version 440`, `450`, and `460` only.
//! WebGL shaders are rewritten: version, `attribute` / `varying`,
//! `gl_FragColor`, combined samplers, loose uniforms, and clip Z.

use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
  Vertex,
  Fragment,
}

impl Stage {
  fn naga(self) -> naga::ShaderStage {
    match self {
      Self::Vertex => naga::ShaderStage::Vertex,
      Self::Fragment => naga::ShaderStage::Fragment,
    }
  }
}

/// `MAX_TEXTURE_LOD_BIAS`. A fragment-shader bias is clamped to this
/// magnitude.
pub(crate) const MAX_TEXTURE_LOD_BIAS: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
  Float,
  Int,
  Uint,
  Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SamplerDim {
  D2,
  Cube,
  D3,
  D2Array,
}

/// Float, signed, unsigned, or a depth comparison. Shadow samplers are
/// float-only. naga's `sampler2DShadow` constructor turns the image into a
/// depth texture and pairs it with `samplerShadow`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SamplerClass {
  Float,
  Int,
  Uint,
  Shadow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SamplerKind {
  pub dim: SamplerDim,
  pub class: SamplerClass,
}

impl SamplerKind {
  const fn new(dim: SamplerDim, class: SamplerClass) -> Self {
    Self { dim, class }
  }

  fn image_type_name(self) -> &'static str {
    match (self.class, self.dim) {
      (SamplerClass::Int, SamplerDim::D2) => "itexture2D",
      (SamplerClass::Int, SamplerDim::Cube) => "itextureCube",
      (SamplerClass::Int, SamplerDim::D3) => "itexture3D",
      (SamplerClass::Int, SamplerDim::D2Array) => "itexture2DArray",
      (SamplerClass::Uint, SamplerDim::D2) => "utexture2D",
      (SamplerClass::Uint, SamplerDim::Cube) => "utextureCube",
      (SamplerClass::Uint, SamplerDim::D3) => "utexture3D",
      (SamplerClass::Uint, SamplerDim::D2Array) => "utexture2DArray",
      (_, SamplerDim::D2) => "texture2D",
      (_, SamplerDim::Cube) => "textureCube",
      (_, SamplerDim::D3) => "texture3D",
      (_, SamplerDim::D2Array) => "texture2DArray",
    }
  }

  fn sampler_type_name(self) -> &'static str {
    match self.class {
      SamplerClass::Shadow => "samplerShadow",
      SamplerClass::Float | SamplerClass::Int | SamplerClass::Uint => "sampler",
    }
  }

  fn ctor_name(self) -> &'static str {
    match (self.class, self.dim) {
      (SamplerClass::Float, SamplerDim::D2) => "sampler2D",
      (SamplerClass::Float, SamplerDim::Cube) => "samplerCube",
      (SamplerClass::Float, SamplerDim::D3) => "sampler3D",
      (SamplerClass::Float, SamplerDim::D2Array) => "sampler2DArray",
      (SamplerClass::Shadow, SamplerDim::D2) => "sampler2DShadow",
      (SamplerClass::Shadow, SamplerDim::Cube) => "samplerCubeShadow",
      (SamplerClass::Shadow, SamplerDim::D2Array) => "sampler2DArrayShadow",
      // GLSL ES has no `sampler3DShadow`. The name is unused.
      (SamplerClass::Shadow, SamplerDim::D3) => "sampler2DShadow",
      (SamplerClass::Int, SamplerDim::D2) => "isampler2D",
      (SamplerClass::Int, SamplerDim::Cube) => "isamplerCube",
      (SamplerClass::Int, SamplerDim::D3) => "isampler3D",
      (SamplerClass::Int, SamplerDim::D2Array) => "isampler2DArray",
      (SamplerClass::Uint, SamplerDim::D2) => "usampler2D",
      (SamplerClass::Uint, SamplerDim::Cube) => "usamplerCube",
      (SamplerClass::Uint, SamplerDim::D3) => "usampler3D",
      (SamplerClass::Uint, SamplerDim::D2Array) => "usampler2DArray",
    }
  }

  pub(crate) fn gl_enum(self) -> u32 {
    match (self.class, self.dim) {
      (SamplerClass::Float, SamplerDim::D2) => 0x8B5E,
      (SamplerClass::Float, SamplerDim::D3) => 0x8B5F,
      (SamplerClass::Float, SamplerDim::Cube) => 0x8B60,
      (SamplerClass::Shadow, SamplerDim::D2) => 0x8B62,
      (SamplerClass::Float, SamplerDim::D2Array) => 0x8DC1,
      (SamplerClass::Shadow, SamplerDim::D2Array) => 0x8DC4,
      (SamplerClass::Shadow, SamplerDim::Cube) => 0x8DC5,
      (SamplerClass::Shadow, SamplerDim::D3) => 0x8B5E,
      (SamplerClass::Int, SamplerDim::D2) => 0x8DCA,
      (SamplerClass::Int, SamplerDim::D3) => 0x8DCB,
      (SamplerClass::Int, SamplerDim::Cube) => 0x8DCC,
      (SamplerClass::Int, SamplerDim::D2Array) => 0x8DCF,
      (SamplerClass::Uint, SamplerDim::D2) => 0x8DD2,
      (SamplerClass::Uint, SamplerDim::D3) => 0x8DD3,
      (SamplerClass::Uint, SamplerDim::Cube) => 0x8DD4,
      (SamplerClass::Uint, SamplerDim::D2Array) => 0x8DD7,
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
  Scalar(Scalar),
  Vector {
    scalar: Scalar,
    size: u8,
  },
  Matrix {
    columns: u8,
    rows: u8,
  },
  Sampler(SamplerKind),
  /// A `struct` declared in the shader. The name is `Member::type_name`.
  Struct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
  pub name: String,
  pub type_name: String,
  pub ty: TypeKind,
  pub count: u32,
  /// Largest constant index that is used, plus one. `count` when an index
  /// is not an integer literal. The uniform block still stores `count`.
  pub active: u32,
  /// The declaration had brackets, including a length of one.
  pub array: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamplerUniform {
  pub name: String,
  /// Element of a sampler array. Zero for one sampler.
  pub element: u32,
  /// Declared array length. One when the sampler is not an array.
  pub count: u32,
  /// The declaration had brackets, including a length of one.
  pub array: bool,
  pub kind: SamplerKind,
  pub texture_binding: u32,
  pub sampler_binding: u32,
  pub vertex: bool,
  pub fragment: bool,
  /// Base of the texture and sampler names in the translated source.
  pub stem: String,
}

/// A sampler declared as a field. Desktop GLSL has no opaque struct member,
/// so the field is removed from `StructDef::source`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructSampler {
  pub name: String,
  pub kind: SamplerKind,
  pub count: u32,
  pub array: bool,
}

/// A field of a `struct`. `columns` is 2, 3, or 4 when the declared type is
/// a matrix with two rows. The emitted struct stores that many `vec4`s.
/// `count` is the length of an array field, and zero otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructField {
  pub name: String,
  pub type_name: String,
  pub columns: u8,
  pub count: u32,
}

/// A `struct` lifted out of the shader so both stages can name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructDef {
  pub name: String,
  pub source: String,
  pub samplers: Vec<StructSampler>,
  /// Every field was a sampler. The source keeps one float so the type is
  /// legal, and the uniform is not stored in the loose-uniform block.
  pub sampler_only: bool,
  /// Empty when the struct has no two-row matrix field.
  pub fields: Vec<StructField>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockMember {
  pub name: String,
  /// `TypeKind::Struct` for a struct, named by `type_name`.
  pub ty: TypeKind,
  pub type_name: String,
  /// The array length. Zero when the member is not an array.
  pub count: u32,
  /// `row_major` or `column_major` from the member's layout, then from the
  /// block's or the default.
  pub row_major: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockUniform {
  pub name: String,
  pub wgpu_binding: u32,
  pub default_gl_binding: u32,
  /// Instance name. Absent when members are declared at block scope.
  pub instance: Option<String>,
  /// Named members. They are active uniforms and have no location.
  pub members: Vec<BlockMember>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
  pub members: Vec<Member>,
  pub samplers: Vec<SamplerUniform>,
  pub blocks: Vec<BlockUniform>,
  /// Each struct of both stages by name, the vertex stage's first.
  pub structs: Vec<StructDef>,
  pub default_binding: Option<u32>,
  /// The structs each stage is written with: its own, then the struct
  /// types of the other stage's uniforms, which the shared uniform block
  /// stores. A struct that only one stage uses may differ between stages.
  pub(crate) stage_structs: [Vec<StructDef>; 2],
}

impl Plan {
  /// This plan with the structs that `stage` is written with.
  fn for_stage(&self, stage: Stage) -> Plan {
    let index = usize::from(stage == Stage::Fragment);
    Plan {
      structs: self.stage_structs[index].clone(),
      ..self.clone()
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IoVar {
  pub name: String,
  pub location: u32,
  /// Consecutive locations this variable occupies. A scalar is 1.
  /// An array occupies one location per element, starting at `location`.
  pub elements: u32,
  pub type_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewritten {
  pub source: String,
  pub inputs: Vec<IoVar>,
  pub outputs: Vec<IoVar>,
  /// Location of the hidden `gl_VertexID` attribute. Absent from `inputs`.
  pub vertex_id: Option<u32>,
  /// The vertex shader uses `gl_InstanceID`. It is not an input.
  pub instance_id: bool,
  /// Bits of draw buffers this fragment shader writes. Zero for a vertex shader.
  pub draw_mask: u8,
  /// Each struct varying split into one varying per field, with its
  /// struct's definition. Both stages must declare the same struct.
  pub struct_varyings: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
enum Tok {
  Space(String),
  Ident(String),
  Num(String),
  Sym(char),
  Line(String),
}

struct Extracted {
  tokens: Vec<Tok>,
  members: Vec<Member>,
  samplers: Vec<(String, SamplerKind, u32, bool)>,
  blocks: Vec<(String, u32, Option<String>, Vec<BlockMember>)>,
  structs: Vec<StructDef>,
  /// Effective precision of each global uniform, recorded before `strip`
  /// deletes the qualifier. Absent when a preprocessor branch hides it.
  precisions: HashMap<String, UniformPrecision>,
  /// Invariant varyings and built-ins, recorded before `strip` deletes the
  /// qualifier and a standalone `invariant name;` statement.
  invariance: Invariance,
}

/// Extensions a shader may enable. WebGL 2 turns all three on at creation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShaderCaps {
  pub derivatives: bool,
  pub texture_lod: bool,
  pub frag_depth: bool,
  /// The context has `WEBGL_draw_buffers`, including every WebGL 2 context.
  pub draw_buffers: bool,
  /// `MAX_DRAW_BUFFERS` when `draw_buffers` is set. Otherwise ignored.
  pub max_draw_buffers: u32,
}

pub struct RewriteInput<'a> {
  pub source: &'a str,
  pub stage: Stage,
  pub webgl2: bool,
  pub caps: ShaderCaps,
  pub plan: &'a Plan,
  pub attrib_locations: &'a HashMap<String, u32>,
  pub varying_locations: &'a HashMap<String, u32>,
  /// Drop a fragment `in` that nothing reads when the vertex does not write
  /// it. WebGL drivers strip that declaration. Three.js leaves `vNormal` in
  /// a MeshBasic fragment that never reads it.
  pub strip_unmatched: bool,
}

#[derive(Clone, Copy, Debug)]
struct Language {
  essl3: bool,
  derivatives: bool,
  /// The context enabled `OES_standard_derivatives`. `#extension` does not
  /// remove `GL_OES_standard_derivatives`.
  derivative_macro: bool,
  texture_lod: bool,
  /// The context enabled `EXT_shader_texture_lod`. `#extension` does not
  /// remove `GL_EXT_shader_texture_lod`.
  texture_lod_macro: bool,
  frag_depth: bool,
  /// The context enabled `EXT_frag_depth`. `#extension` does not remove
  /// `GL_EXT_frag_depth`.
  frag_depth_macro: bool,
  /// The context enables draw buffers. Not cleared by `#extension disable`.
  draw_buffers: bool,
  /// The shader enabled `GL_EXT_draw_buffers`.
  draw_buffers_enabled: bool,
  max_draw_buffers: u32,
}

/// Merges uniform declarations from a vertex and fragment shader.
pub fn prepare(
  vertex: &str,
  fragment: &str,
  webgl2: bool,
) -> Result<Plan, String> {
  prepare_with(
    vertex,
    fragment,
    webgl2,
    ShaderCaps::default(),
    ShaderCaps::default(),
  )
}

/// Caps are those captured for each stage. A uniform inside
/// `#ifdef GL_EXT_draw_buffers` is planned only when that stage's context
/// defined the macro.
fn prepare_with(
  vertex: &str,
  fragment: &str,
  webgl2: bool,
  vertex_caps: ShaderCaps,
  fragment_caps: ShaderCaps,
) -> Result<Plan, String> {
  let max = identifier_limit(webgl2);
  if source_has_long_identifier(vertex, max)
    || source_has_long_identifier(fragment, max)
  {
    return Err("an identifier exceeds the WebGL length limit".to_string());
  }
  let vs = extract_with(
    vertex,
    vertex_caps.draw_buffers,
    vertex_caps.derivatives,
    vertex_caps.texture_lod,
    vertex_caps.frag_depth,
    false,
  )?;
  let fs = extract_with(
    fragment,
    fragment_caps.draw_buffers,
    fragment_caps.derivatives,
    fragment_caps.texture_lod,
    fragment_caps.frag_depth,
    true,
  )?;
  let vertex_uniform_structs = uniform_struct_names(&vs.members);
  let fragment_uniform_structs = uniform_struct_names(&fs.members);
  let mut members = vs.members;
  for member in fs.members {
    if let Some(existing) = members.iter().find(|item| item.name == member.name)
    {
      if existing.ty != member.ty
        || existing.type_name != member.type_name
        || existing.count != member.count
        || existing.array != member.array
      {
        return Err(format!(
          "uniform {} is declared with two types",
          member.name
        ));
      }
    } else {
      members.push(member);
    }
  }
  limit_active_arrays(&mut members, vertex, fragment);
  let mut samplers = Vec::new();
  for (name, kind, count, array) in vs.samplers {
    note_sampler(&mut samplers, name, kind, count, array, true)?;
  }
  for (name, kind, count, array) in fs.samplers {
    note_sampler(&mut samplers, name, kind, count, array, false)?;
  }
  let mut blocks = Vec::new();
  for (name, binding, instance, members) in
    vs.blocks.into_iter().chain(fs.blocks)
  {
    if !blocks.iter().any(|(existing, _, _, _)| existing == &name) {
      blocks.push((name, binding, instance, members));
    }
  }
  let vertex_structs =
    stage_structs(&vs.structs, &fs.structs, &fragment_uniform_structs)?;
  let fragment_structs =
    stage_structs(&fs.structs, &vs.structs, &vertex_uniform_structs)?;
  let mut structs = vertex_structs.clone();
  for def in &fragment_structs {
    if !structs.iter().any(|item| item.name == def.name) {
      structs.push(def.clone());
    }
  }
  // Precision is not part of the stripped type. Compare the qualifiers
  // recorded before that strip, including each stage's default.
  for (name, fragment_precision) in &fs.precisions {
    if let Some(vertex_precision) = vs.precisions.get(name)
      && vertex_precision != fragment_precision
    {
      return Err(format!("uniform {name} is declared with two precisions"));
    }
  }
  // `compileShader` links one stage against an empty source. A fragment
  // `invariant gl_FragCoord` still compiles; the match is a link failure.
  if !vertex.trim().is_empty() && !fragment.trim().is_empty() {
    reject_invariance_mismatch(&vs.invariance, &fs.invariance)?;
  }
  let mut next = 0u32;
  let default_binding = if members.is_empty() {
    None
  } else {
    let binding = next;
    next += 1;
    Some(binding)
  };
  let mut sampler_uniforms = Vec::new();
  for (name, kind, count, array, vertex, fragment) in samplers {
    for element in 0..count {
      let texture_binding = next;
      next += 1;
      let sampler_binding = next;
      next += 1;
      sampler_uniforms.push(SamplerUniform {
        stem: sampler_stem_of(&name, element, count),
        name: name.clone(),
        element,
        count,
        array,
        kind,
        texture_binding,
        sampler_binding,
        vertex,
        fragment,
      });
    }
  }
  disambiguate_sampler_stems(&mut sampler_uniforms);
  let samplers = sampler_uniforms;
  let blocks = blocks
    .into_iter()
    .map(|(name, default_gl_binding, instance, members)| {
      let wgpu_binding = next;
      next += 1;
      BlockUniform {
        name,
        wgpu_binding,
        default_gl_binding,
        instance,
        members,
      }
    })
    .collect();
  Ok(Plan {
    members,
    samplers,
    blocks,
    structs,
    default_binding,
    stage_structs: [vertex_structs, fragment_structs],
  })
}

fn uniform_struct_names(members: &[Member]) -> HashSet<String> {
  members
    .iter()
    .filter(|member| member.ty == TypeKind::Struct)
    .map(|member| member.type_name.clone())
    .collect()
}

/// `own`, then each struct of `other` that a uniform of the other stage
/// stores, with the structs it contains. A struct with that name in `own`
/// must be the same type.
fn stage_structs(
  own: &[StructDef],
  other: &[StructDef],
  uniform_types: &HashSet<String>,
) -> Result<Vec<StructDef>, String> {
  let mut needed = uniform_types.clone();
  loop {
    let before = needed.len();
    let contained: Vec<String> = other
      .iter()
      .filter(|def| needed.contains(&def.name))
      .flat_map(|def| struct_field_types(&def.source))
      .map(|field| field.type_name)
      .collect();
    needed.extend(contained);
    if needed.len() == before {
      break;
    }
  }
  let mut listed = own.to_vec();
  for def in other.iter().filter(|def| needed.contains(&def.name)) {
    note_struct(&mut listed, def.clone())?;
  }
  Ok(listed)
}

fn record_uniform_decl(
  members: &mut Vec<Member>,
  samplers: &mut Vec<(String, SamplerKind, u32, bool)>,
  decl: Member,
  structs: &[StructDef],
) {
  if let TypeKind::Sampler(kind) = decl.ty {
    samplers.push((decl.name, kind, decl.count, decl.array));
    return;
  }
  if decl.ty == TypeKind::Struct
    && let Some(def) = structs.iter().find(|def| def.name == decl.type_name)
  {
    let elements = if decl.array { decl.count.max(1) } else { 1 };
    for element in 0..elements {
      for field in &def.samplers {
        let name = if decl.array {
          format!("{}[{element}].{}", decl.name, field.name)
        } else {
          format!("{}.{}", decl.name, field.name)
        };
        samplers.push((name, field.kind, field.count, field.array));
      }
    }
    if def.sampler_only {
      return;
    }
  }
  members.push(decl);
}

fn note_sampler(
  listed: &mut Vec<(String, SamplerKind, u32, bool, bool, bool)>,
  name: String,
  kind: SamplerKind,
  count: u32,
  array: bool,
  vertex: bool,
) -> Result<(), String> {
  if let Some(existing) = listed.iter_mut().find(|item| item.0 == name) {
    if existing.1 != kind || existing.2 != count || existing.3 != array {
      return Err(format!("sampler {name} is declared with two types"));
    }
    if vertex {
      existing.4 = true;
    } else {
      existing.5 = true;
    }
    return Ok(());
  }
  listed.push((name, kind, count, array, vertex, !vertex));
  Ok(())
}

fn note_struct(
  listed: &mut Vec<StructDef>,
  mut def: StructDef,
) -> Result<(), String> {
  // A sampler of a nested struct is a sampler of this one, named by its
  // path: `a.t`, or `a[1].t` for each element of an array field.
  let nested: Vec<StructSampler> = struct_field_types(&def.source)
    .iter()
    .filter_map(|field| {
      let inner = listed.iter().find(|item| item.name == field.type_name)?;
      Some((field, inner))
    })
    .flat_map(|(field, inner)| {
      let prefixes: Vec<String> = match field.count {
        Some(count) => (0..count)
          .map(|element| format!("{}[{element}]", field.name))
          .collect(),
        None => vec![field.name.clone()],
      };
      prefixes.into_iter().flat_map(move |prefix| {
        inner.samplers.iter().map(move |sampler| StructSampler {
          name: format!("{prefix}.{}", sampler.name),
          ..sampler.clone()
        })
      })
    })
    .collect();
  for sampler in nested {
    if !def.samplers.iter().any(|known| known.name == sampler.name) {
      def.samplers.push(sampler);
    }
  }
  if let Some(existing) = listed.iter().find(|item| item.name == def.name) {
    if normalize_ws(&existing.source) != normalize_ws(&def.source)
      || existing.samplers != def.samplers
      || existing.fields != def.fields
    {
      return Err(format!("struct {} is declared with two types", def.name));
    }
    return Ok(());
  }
  listed.push(def);
  Ok(())
}

fn normalize_ws(source: &str) -> String {
  source.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn rewrite(input: RewriteInput<'_>) -> Result<Rewritten, String> {
  let language = shader_language(input.source, input.caps, input.webgl2)?;
  let extracted = extract_with(
    input.source,
    input.caps.draw_buffers,
    input.caps.derivatives,
    input.caps.texture_lod,
    input.caps.frag_depth,
    input.stage == Stage::Fragment,
  )?;
  reject_webgl_reserved(&extracted.tokens)?;
  if !language.essl3 {
    reject_array_type_syntax(&extracted.tokens, input.plan)?;
  }
  // Macro expansion can nest deeper than the source text.
  reject_deep_nesting(&emit_tokens(&extracted.tokens), MAX_NESTING)?;
  let (tokens, needs_overflow) =
    expand_infinite_float_literals(extracted.tokens);
  let (tokens, overflow_ops) = if needs_overflow {
    lower_overflow_arithmetic(tokens)
  } else {
    (tokens, OverflowOps::default())
  };
  // GLSL 450 reads `sample`, `buffer`, and some type names as keywords.
  // An ESSL variable, function, or struct with that name takes another.
  let tokens = rename_desktop_keywords(&tokens, input.plan, language.essl3);
  let tokens = rename_shadowed_locals(&tokens, input.plan);
  let tokens = fold_constant_initializers(&tokens, language.essl3)?;
  let (tokens, struct_varyings) =
    flatten_struct_varyings(&tokens, input.plan, input.stage)?;
  let (tokens, compared, compared_arrays) =
    lower_struct_equality(tokens, input.plan);
  let tokens = rename_sampler_overloads(&tokens, input.plan)?;
  let tokens = lift_struct_samplers(&tokens, input.plan)?;
  let tokens = wrap_packed_out_arguments(&tokens, input.plan)?;
  let tokens = rewrite_struct_matrix_uses(&tokens, input.plan)?;
  let lowered = lower_syntax(tokens, input.stage, language, input.plan)?;
  let frag_color = lowered.frag_color;
  let wrote_frag_color = lowered.wrote_frag_color;
  let frag_data_array = lowered.frag_data_array;
  let frag_data = lowered.frag_data;
  let frag_data_mask = lowered.frag_data_mask;
  let needs_modf = lowered.needs_modf;
  let needs_matrix_comp = lowered.needs_matrix_comp;
  let needs_negate = lowered.needs_negate;
  let lowered = relax_parameter_qualifiers(lowered.tokens);
  let lowered = split_sampler_parameters(&lowered, input.plan)?;
  let lowered = rewrite_integer_texture(&lowered);
  let lowered = if input.strip_unmatched {
    strip_unmatched_inputs(&lowered, input.varying_locations)?
  } else {
    lowered
  };
  let (lowered, matrix_inputs, matrix_outputs) = split_matrix_io(&lowered)?;
  // `gl_VertexID` is the element index, which wgpu's `gl_VertexIndex` is not
  // after the draw is assembled on the CPU. The declaration stays in front
  // of any use. Its location is assigned after the other inputs, so a bound
  // attribute can keep location 0. The hidden name stays out of `inputs`.
  // The engine still reports `gl_VertexID` as an active attribute.
  let uses_vertex_id = lowered
    .iter()
    .any(|token| matches!(token, Tok::Ident(name) if name == "yz_vertex_id"));
  let lowered = if uses_vertex_id {
    let mut declared = vec![
      Tok::Ident("in".to_string()),
      Tok::Space(" ".to_string()),
      Tok::Ident("int".to_string()),
      Tok::Space(" ".to_string()),
      Tok::Ident("yz_vertex_id".to_string()),
      Tok::Sym(';'),
      Tok::Space("\n".to_string()),
    ];
    declared.extend(lowered);
    declared
  } else {
    lowered
  };
  let lowered = split_io_declarators(&lowered)?;
  let (mut tokens, inputs, mut outputs) = insert_locations(
    &lowered,
    input.stage,
    input.attrib_locations,
    input.varying_locations,
  )?;
  // Fragment inputs keep the column names. The vertex outputs use those
  // names, and collapsing the fragment side would hide the match.
  let inputs = if input.stage == Stage::Vertex {
    collapse_matrix_inputs(inputs, &matrix_inputs)
  } else {
    inputs
  };
  let mut vertex_id = None;
  let inputs = inputs
    .into_iter()
    .filter(|var| {
      if var.name == "yz_vertex_id" {
        vertex_id = Some(var.location);
        false
      } else {
        true
      }
    })
    .collect();
  // `gl_InstanceID` is `int(gl_InstanceIndex)`. It takes no attribute slot.
  let instance_id = tokens.iter().any(
    |token| matches!(token, Tok::Ident(name) if name == "gl_InstanceIndex"),
  );
  if input.stage == Stage::Vertex {
    inject_clip_z(&mut tokens, input.caps.draw_buffers);
  }
  inject_block_layouts(&mut tokens, input.plan)?;
  let tokens = rewrite_block_storage(&tokens, input.plan);
  let tokens = rewrite_two_row_uniforms(&tokens, input.plan);
  let mut tokens = rewrite_strided_arrays(&tokens, input.plan);
  let broadcast = input.stage == Stage::Fragment
    && wrote_frag_color
    && language.draw_buffers_enabled
    && !frag_data_array
    && !frag_data
    && frag_data_mask == 0;
  if !matrix_outputs.is_empty() {
    let mut stores = String::from("\n");
    for matrix in &matrix_outputs {
      let elements = matrix.array.unwrap_or(1);
      for element in 0..elements {
        for column in 0..matrix.columns {
          if matrix.array.is_some() {
            stores.push_str(&format!(
              "  {}_yz_c{column}[{element}] = {}[{element}][{column}];\n",
              matrix.name, matrix.name
            ));
          } else {
            stores.push_str(&format!(
              "  {}_yz_c{column} = {}[{column}];\n",
              matrix.name, matrix.name
            ));
          }
        }
      }
    }
    inject_before_exits(&mut tokens, input.caps.draw_buffers, &stores);
  }
  if input.stage == Stage::Fragment && frag_data_array {
    inject_frag_data_array(&mut tokens, input.caps.draw_buffers);
  } else if broadcast {
    inject_before_exits(
      &mut tokens,
      input.caps.draw_buffers,
      "\n  yz_frag_data_1 = yz_frag_color;\n  yz_frag_data_2 = yz_frag_color;\n  yz_frag_data_3 = yz_frag_color;\n",
    );
  } else if input.stage == Stage::Fragment
    && !frag_color
    && !frag_data_array
    && frag_data_mask == 0
    && outputs.is_empty()
  {
    // An empty fragment shader still needs one target so the pipeline
    // builds. The assignment is not a draw-buffer write.
    inject_main_start(
      &mut tokens,
      input.caps.draw_buffers,
      "\n  yz_frag_unused = vec4(0.0);\n",
    );
  }
  let mut source = String::from("#version 450\n");
  if input.caps.draw_buffers {
    source.push_str("#define GL_EXT_draw_buffers 1\n");
  }
  if input.caps.derivatives {
    source.push_str("#define GL_OES_standard_derivatives 1\n");
  }
  if input.caps.texture_lod {
    source.push_str("#define GL_EXT_shader_texture_lod 1\n");
  }
  if input.caps.frag_depth {
    source.push_str("#define GL_EXT_frag_depth 1\n");
  }
  if input.stage == Stage::Fragment && frag_color && !frag_data_array {
    source.push_str("layout(location = 0) out vec4 yz_frag_color;\n");
  }
  if input.stage == Stage::Fragment && frag_data_array {
    for slot in 0..4u32 {
      source.push_str(&format!(
        "layout(location = {slot}) out vec4 yz_frag_data_{slot};\n"
      ));
      outputs.push(IoVar {
        name: format!("yz_frag_data_{slot}"),
        location: slot,
        elements: 1,
        type_name: "vec4".to_string(),
      });
    }
    // A function other than `main` may write `gl_FragData[i]`, so the
    // array is a global.
    source.push_str("vec4 yz_frag_data_local[4];\n");
  } else if input.stage == Stage::Fragment {
    let extra = if broadcast { 0b1110u8 } else { frag_data_mask };
    for slot in 1..4u32 {
      if extra & (1u8 << slot) == 0 {
        continue;
      }
      source.push_str(&format!(
        "layout(location = {slot}) out vec4 yz_frag_data_{slot};\n"
      ));
      outputs.push(IoVar {
        name: format!("yz_frag_data_{slot}"),
        location: slot,
        elements: 1,
        type_name: "vec4".to_string(),
      });
    }
  }
  if input.stage == Stage::Fragment
    && !frag_color
    && !frag_data_array
    && frag_data_mask == 0
    && outputs.is_empty()
  {
    source.push_str("layout(location = 0) out vec4 yz_frag_unused;\n");
  }
  let stored = stored_bool_structs(input.plan);
  let compared = compared_structs(input.plan, &compared);
  for def in &input.plan.structs {
    source.push_str(&def.source);
    if !def.source.ends_with('\n') {
      source.push('\n');
    }
    if stored.contains(&def.name) {
      source.push_str(&stored_struct_source(def, &stored));
    }
    if compared.contains(&def.name) {
      source.push_str(&struct_equality_source(def));
    }
  }
  for (type_name, count) in &compared_arrays {
    source.push_str(&array_equality_source(type_name, *count));
  }
  if needs_overflow {
    // Squaring `1e37` overflows f32. A direct infinite literal does not
    // compile, and a multiplied pair of literals is folded first.
    source.push_str("float yz_overflow(float x) { return x * x; }\n");
    append_overflow_helpers(&mut source, overflow_ops);
  }
  if needs_modf {
    source.push_str(MODF_HELPERS);
  }
  if needs_matrix_comp {
    source.push_str(MATRIX_COMP_HELPERS);
  }
  if needs_negate {
    source.push_str(NEGATE_HELPERS);
  }
  source.push_str(&struct_matrix_helpers(input.plan));
  for def in &input.plan.structs {
    source.push_str(&struct_array_helpers(def));
  }
  source.push_str(&block_column_loaders(input.plan));
  if input.plan.default_binding.is_some() && !extracted.members.is_empty() {
    source.push_str(&emit_default_block(input.plan));
    source.push_str(&two_row_array_loaders(input.plan));
  }
  for sampler in &input.plan.samplers {
    let used = match input.stage {
      Stage::Vertex => sampler.vertex,
      Stage::Fragment => sampler.fragment,
    };
    if !used {
      continue;
    }
    if !extracted
      .samplers
      .iter()
      .any(|(name, _, _, _)| name == &sampler.name)
    {
      continue;
    }
    source.push_str(&emit_sampler(sampler));
  }
  let (tokens, swizzle_helpers) = lower_indexed_swizzle_lvalues(&tokens);
  // naga rejects a store through a dynamically indexed swizzle. A static
  // swizzle assignment is left as it is.
  let (tokens, vector_helpers) = if language.essl3 {
    lower_vector_swizzle_index_stores(&tokens)
  } else {
    (tokens, String::new())
  };
  // Both operands of `&&` and `||` would run. A ternary arm runs only
  // when it is selected, and `^^` still runs both operands.
  let tokens = lower_short_circuit(tokens);
  // A type name at the start of a for condition is read as a declaration.
  // A constructor is an expression, so the condition is parenthesized.
  let tokens = lower_for_condition_constructors(&tokens, input.plan);
  // naga rejects a float, int, or uint vector of a scalar bool. `float` or
  // `uint` of that bool compiles, `int` of it is lowered next, and the
  // constructor then splats the scalar.
  let tokens = lower_bool_vector_constructors(&tokens, input.plan);
  // naga rejects `int` of a bool. The value is 1 or 0.
  let tokens = lower_int_from_bool(&tokens, input.plan);
  // A one-argument matrix constructor repeats a vector as every column.
  // `mat2` of one `vec4` is that vector, column by column. The argument
  // may be a `vec4` variable, arithmetic on one, or a call that returns
  // `vec4`.
  let (tokens, mat2_vec4) = lower_mat2_from_vec4(&tokens);
  // naga builds one column per chunk of the flattened arguments and keeps
  // every component. Extra components of the argument that fills the matrix
  // are dropped. Each argument is still evaluated once, from left to right.
  let (tokens, wide_matrix) =
    lower_wide_matrix_constructors(&tokens, &language, input.plan)?;
  // naga compares a parameter's type by its fields. Two overloads whose
  // parameters are different struct types, with the same fields, are one
  // function. Each overload is renamed, and each call follows the struct
  // the argument was declared with.
  let tokens = lower_identical_struct_overloads(&tokens, input.plan);
  // naga resolves a left-deep arithmetic tree by recursing on the left
  // operand. A few hundred additions overflow the calling thread. The same
  // value is a sequence of assignments, which its statement parser walks
  // in a loop. A longer chain fails to compile.
  let tokens = lower_long_arithmetic(tokens, input.plan)?;
  // naga validates functions in declaration order and panics when an
  // earlier function calls a later one. Declare the callees first.
  let tokens = order_function_prototypes(tokens);
  // naga's dot, normalize, faceforward, reflect, and refract accept
  // vectors only. A float argument uses the scalar formula.
  let (tokens, scalar_geometry) = lower_scalar_geometry(tokens, input.plan);
  if !swizzle_helpers.is_empty() {
    source.push_str(&swizzle_helpers);
  }
  if !vector_helpers.is_empty() {
    source.push_str(&vector_helpers);
  }
  if mat2_vec4 {
    source.push_str(MAT2_FROM_VEC4);
  }
  if !wide_matrix.is_empty() {
    source.push_str(&wide_matrix);
  }
  if !scalar_geometry.is_empty() {
    source.push_str(&scalar_geometry);
  }
  source.push_str(&emit_tokens(&tokens));
  let draw_mask = if input.stage == Stage::Fragment {
    fragment_draw_mask(frag_color && !frag_data_array, &outputs)
  } else {
    0
  };
  Ok(Rewritten {
    source,
    inputs,
    outputs,
    vertex_id,
    instance_id,
    draw_mask,
    struct_varyings,
  })
}

fn fragment_draw_mask(frag_color: bool, outputs: &[IoVar]) -> u8 {
  let mut mask = u8::from(frag_color);
  for var in outputs {
    let end = var.location.saturating_add(var.elements.max(1));
    let mut bit = var.location;
    while bit < end && bit < 8 {
      mask |= 1u8 << bit;
      bit += 1;
    }
  }
  mask
}

/// Rewrites one shader and parses it. Used by `compileShader`.
///
/// A panic in the rewrite is a compile failure. It must not abort the
/// process.
pub fn compile_shader(
  source: &str,
  stage: Stage,
  webgl2: bool,
  caps: ShaderCaps,
) -> Result<String, String> {
  guard_panic(|| compile_shader_unguarded(source, stage, webgl2, caps))
}

fn guard_panic<T: Send>(
  run: impl FnOnce() -> Result<T, String> + Send,
) -> Result<T, String> {
  on_compiler_stack(|| {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
      .unwrap_or_else(|_| Err("the shader compiler panicked".to_string()))
  })
}

/// Deepest nesting a shader may use. naga's parser and several rewrite
/// passes recurse once per level.
pub(crate) const MAX_NESTING: usize = 256;

/// The rewrite adds a few levels. The output is checked against this bound
/// before naga parses it.
const MAX_OUTPUT_NESTING: usize = 2 * MAX_NESTING;

/// Stack for one compile. naga's frames are large in a debug build, and a
/// dedicated worker's thread has the 2 MiB default. The pages are reserved,
/// not committed, until the parser reaches them.
const COMPILER_STACK: usize = 64 * 1024 * 1024;

thread_local! {
  static ON_COMPILER_STACK: std::cell::Cell<bool> =
    const { std::cell::Cell::new(false) };
  static COMPILER_LIMITS: std::cell::Cell<Option<DeviceLimits>> =
    const { std::cell::Cell::new(None) };
}

/// Runs `run` on a thread whose stack holds `MAX_NESTING` levels, unless
/// the caller is already on one.
fn on_compiler_stack<T: Send>(
  run: impl FnOnce() -> Result<T, String> + Send,
) -> Result<T, String> {
  if ON_COMPILER_STACK.with(|flag| flag.get()) {
    return run();
  }
  let limits = device_limits();
  std::thread::scope(|scope| {
    let spawned = std::thread::Builder::new()
      .name("yuzuko-glsl".to_string())
      .stack_size(COMPILER_STACK)
      .spawn_scoped(scope, move || {
        ON_COMPILER_STACK.with(|flag| flag.set(true));
        COMPILER_LIMITS.with(|slot| slot.set(Some(limits)));
        run()
      });
    match spawned {
      Ok(handle) => handle
        .join()
        .unwrap_or_else(|_| Err("the shader compiler panicked".to_string())),
      Err(_) => Err("the shader compiler could not start".to_string()),
    }
  })
}

/// Runs `run` on a stack of [`COMPILER_STACK`] bytes on the calling thread.
/// wgpu lowers a shader module to the backend language when it creates the
/// module or the pipeline, and the writer recurses once per expression
/// level. A dedicated worker has the 2 MiB default stack, and the device
/// stays on its own thread, so the stack is switched in place.
pub(crate) fn on_shader_stack<T>(run: impl FnOnce() -> T) -> T {
  stacker::maybe_grow(COMPILER_STACK, COMPILER_STACK, run)
}

/// Rejects source that nests deeper than `limit`. Each open bracket, each
/// pending `if`, `else`, `for`, `while`, or `do` of an unbraced statement,
/// each `?` or assignment in the current statement, and each prefix operator
/// in a run counts as one level. A directive line is measured on its own.
fn reject_deep_nesting(source: &str, limit: usize) -> Result<(), String> {
  let deepest = nesting_depth(source, false);
  if deepest > limit {
    return Err(format!("the shader nests more than {limit} levels deep"));
  }
  Ok(())
}

/// Rejects rewritten source that naga would lower deeper than `limit`. On
/// top of [`reject_deep_nesting`], each binary operator counts as one level
/// until its statement or bracket ends, because naga lowers the left
/// operand of `a + b + c` one level down for each operator.
fn reject_deep_output(source: &str, limit: usize) -> Result<(), String> {
  let deepest = nesting_depth(source, true);
  if deepest > limit {
    return Err(format!(
      "an expression in the shader nests more than {limit} levels deep"
    ));
  }
  Ok(())
}

#[derive(Default)]
struct Nesting {
  /// Pending statement levels per open bracket. Index 0 is the outside.
  levels: Vec<usize>,
  pending: usize,
  unary: usize,
  deepest: usize,
  /// The last token ends an operand, so a `+` or `-` is binary.
  operand: bool,
}

impl Nesting {
  fn new() -> Self {
    Self {
      levels: vec![0],
      ..Self::default()
    }
  }

  fn note(&mut self) {
    let depth = self.levels.len() - 1 + self.pending + self.unary;
    self.deepest = self.deepest.max(depth);
  }

  fn push_pending(&mut self) {
    if let Some(level) = self.levels.last_mut() {
      *level += 1;
    }
    self.pending += 1;
  }

  fn end_statement(&mut self) {
    if let Some(level) = self.levels.last_mut() {
      self.pending -= *level;
      *level = 0;
    }
  }

  fn open(&mut self) {
    self.levels.push(0);
  }

  fn close(&mut self) {
    if self.levels.len() > 1
      && let Some(level) = self.levels.pop()
    {
      self.pending -= level;
    }
  }
}

/// With `binary`, each binary operator also counts as a pending level.
fn nesting_depth(source: &str, binary: bool) -> usize {
  let bytes = source.as_bytes();
  let mut body = Nesting::new();
  let mut directive: Option<Nesting> = None;
  let mut deepest = 0;
  let mut line_start = true;
  let mut at = 0;
  while at < bytes.len() {
    let byte = bytes[at];
    if byte == b'\\'
      && let Some(next) = bytes.get(at + 1)
      && (*next == b'\n' || *next == b'\r')
    {
      at += 2;
      continue;
    }
    if byte == b'/' && bytes.get(at + 1) == Some(&b'/') {
      while at < bytes.len() && bytes[at] != b'\n' {
        at += 1;
      }
      continue;
    }
    if byte == b'/' && bytes.get(at + 1) == Some(&b'*') {
      at += 2;
      while at < bytes.len()
        && !(bytes[at] == b'*' && bytes.get(at + 1) == Some(&b'/'))
      {
        at += 1;
      }
      at += 2;
      continue;
    }
    if byte == b'\n' {
      if let Some(state) = directive.take() {
        deepest = deepest.max(state.deepest);
      }
      line_start = true;
      at += 1;
      continue;
    }
    if byte.is_ascii_whitespace() {
      at += 1;
      continue;
    }
    if line_start && byte == b'#' {
      directive = Some(Nesting::new());
    }
    line_start = false;
    let state = directive.as_mut().unwrap_or(&mut body);
    if is_ident_start(byte) {
      let start = at;
      while at < bytes.len() && is_ident_continue(bytes[at]) {
        at += 1;
      }
      state.unary = 0;
      if matches!(&source[start..at], "if" | "else" | "for" | "while" | "do") {
        state.push_pending();
      }
      state.operand = true;
      state.note();
      continue;
    }
    if byte.is_ascii_digit() {
      while at < bytes.len()
        && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'.')
      {
        at += 1;
      }
      state.unary = 0;
      state.operand = true;
      continue;
    }
    let operand = std::mem::take(&mut state.operand);
    let binary_op = binary && operand;
    match byte {
      b'(' | b'[' | b'{' => {
        state.unary = 0;
        state.open();
      }
      b')' | b']' => {
        state.unary = 0;
        state.close();
        state.operand = true;
      }
      b'}' => {
        state.unary = 0;
        state.close();
        state.end_statement();
      }
      b';' => {
        state.unary = 0;
        state.end_statement();
      }
      b'-' | b'+' if bytes.get(at + 1) == Some(&b'=') => {
        state.unary = 0;
        state.push_pending();
        at += 1;
      }
      b'!' if bytes.get(at + 1) == Some(&b'=') => {
        state.unary = 0;
        at += 1;
        if binary_op {
          state.push_pending();
        }
      }
      b'-' | b'+' if binary_op => {
        state.unary = 0;
        state.push_pending();
      }
      b'-' | b'+' | b'!' | b'~' => state.unary += 1,
      b'?' => {
        state.unary = 0;
        state.push_pending();
      }
      b'=' => {
        state.unary = 0;
        if bytes.get(at + 1) == Some(&b'=') {
          at += 1;
          if binary_op {
            state.push_pending();
          }
        } else {
          state.push_pending();
        }
      }
      b'<' | b'>' => {
        state.unary = 0;
        let shift = bytes.get(at + 1) == Some(&byte);
        if shift {
          at += 1;
        }
        let assign = bytes.get(at + 1) == Some(&b'=');
        if assign {
          at += 1;
        }
        // `<<=` and `>>=` assign. `<=`, `>=`, `<`, `>`, `<<`, and `>>` are
        // binary operators.
        if (assign && shift) || binary_op {
          state.push_pending();
        }
      }
      b'*' | b'/' | b'%' | b'&' | b'|' | b'^' => {
        state.unary = 0;
        let doubled = bytes.get(at + 1) == Some(&byte);
        if doubled {
          at += 1;
        }
        if bytes.get(at + 1) == Some(&b'=') {
          at += 1;
          state.push_pending();
        } else if binary_op {
          state.push_pending();
        }
      }
      _ => state.unary = 0,
    }
    state.note();
    at += 1;
  }
  if let Some(state) = directive {
    deepest = deepest.max(state.deepest);
  }
  deepest.max(body.deepest)
}

fn compile_shader_unguarded(
  source: &str,
  stage: Stage,
  webgl2: bool,
  caps: ShaderCaps,
) -> Result<String, String> {
  reject_deep_nesting(source, MAX_NESTING)?;
  let (vertex, fragment) = match stage {
    Stage::Vertex => (source, ""),
    Stage::Fragment => ("", source),
  };
  reject_uniform_packing(source, true, caps)?;
  let plan = prepare_with(vertex, fragment, webgl2, caps, caps)?;
  let rewritten = rewrite(RewriteInput {
    source,
    stage,
    webgl2,
    caps,
    plan: &plan,
    attrib_locations: &HashMap::new(),
    varying_locations: &HashMap::new(),
    strip_unmatched: false,
  })?;
  parse_naga(&rewritten.source, stage)?;
  Ok(rewritten.source)
}

/// A fragment module that writes `gl_FragDepth` is rejected by wgpu when the
/// pass has no depth attachment. The substitute assigns a local instead.
pub(crate) fn discard_frag_depth(source: &str) -> String {
  let (head, body) = source
    .strip_prefix("#version 450\n")
    .map(|body| ("#version 450\n", body))
    .unwrap_or(("", source));
  let mut out = String::from(head);
  out.push_str("float yz_frag_depth;\n");
  out.push_str(&body.replace("gl_FragDepth", "yz_frag_depth"));
  out
}

/// The variable `lower_point_sprites` writes in place of `gl_PointSize`.
pub(crate) const POINT_SIZE_DECLARATION: &str = "float yz_point_size = 1.0;";

/// Direct3D 12 cannot emit these builtins. The advertised point size is 1,
/// so the only fragment coordinate is the center of that pixel. A write to
/// `gl_PointSize` goes to a private variable, which keeps the statement and
/// the side effects of its value.
pub(crate) fn lower_point_sprites(source: &str) -> String {
  let bytes = source.as_bytes();
  let mut out = String::with_capacity(source.len());
  let mut point_size = false;
  let mut index = 0;
  while index < bytes.len() {
    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'/') {
      let end = source[index..]
        .find('\n')
        .map(|offset| index + offset + 1)
        .unwrap_or(source.len());
      out.push_str(&source[index..end]);
      index = end;
      continue;
    }
    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
      let end = source[index + 2..]
        .find("*/")
        .map(|offset| index + 2 + offset + 2)
        .unwrap_or(source.len());
      out.push_str(&source[index..end]);
      index = end;
      continue;
    }
    if is_ident_start(bytes[index])
      && (index == 0 || !is_ident_continue(bytes[index - 1]))
    {
      let start = index;
      index += 1;
      while index < bytes.len() && is_ident_continue(bytes[index]) {
        index += 1;
      }
      let ident = &source[start..index];
      if ident == "gl_PointCoord" {
        out.push_str("(vec2(0.5, 0.5))");
      } else if ident == "gl_PointSize" {
        point_size = true;
        out.push_str("yz_point_size");
      } else {
        out.push_str(ident);
      }
      continue;
    }
    let ch = source[index..].chars().next().unwrap();
    out.push(ch);
    index += ch.len_utf8();
  }
  if !point_size {
    return out;
  }
  match out.strip_prefix("#version 450\n") {
    Some(body) => format!("#version 450\n{POINT_SIZE_DECLARATION}\n{body}"),
    None => format!("{POINT_SIZE_DECLARATION}\n{out}"),
  }
}

fn is_ident_start(byte: u8) -> bool {
  byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
  byte.is_ascii_alphanumeric() || byte == b'_'
}

const MAX_VARYING_VECTORS: u32 = 8;

struct VaryingSlot {
  columns: u32,
  rows: u32,
}

/// `GL_ES` and the enabled extension macros, plus `__VERSION__` from the
/// shader's `#version` line. A missing version is 100.
fn directive_macros(
  tokens: &[Tok],
  caps: ShaderCaps,
) -> HashMap<String, MacroDef> {
  let mut macros = extension_macros(
    caps.draw_buffers,
    caps.derivatives,
    caps.texture_lod,
    caps.frag_depth,
  );
  let version = tokens
    .iter()
    .find_map(|token| {
      let Tok::Line(text) = token else {
        return None;
      };
      if directive_name(text) == Some("version") {
        version_directive(text).ok()
      } else {
        None
      }
    })
    .unwrap_or(100);
  macros.insert(
    "__VERSION__".to_string(),
    object_macro(&version.to_string()),
  );
  macros
}

/// GLSL ES 1.00 appendix A, section 7, with the WebGL rule that a `mat2`
/// occupies two complete rows. `MAX_VARYING_VECTORS` is 8.
fn reject_varying_packing(
  fragment: &str,
  caps: ShaderCaps,
) -> Result<(), String> {
  let tokens = tokenize(fragment)?;
  let mut macros = directive_macros(&tokens, caps);
  let consts = global_const_ints(&tokens, &macros);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut slots = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Line(text) => {
        apply_directive(text, &mut macros, &mut conds)?;
      }
      Tok::Ident(name)
        if depth == 0
          && parens == 0
          && cond_live(&conds)
          && (name == "varying" || name == "in") =>
      {
        let scoped = with_consts(&macros, &consts);
        if let Some(found) = varying_slots(&tokens, i, true, &scoped)? {
          slots.extend(found);
        }
      }
      token => count_live_group(token, &conds, &mut depth, &mut parens),
    }
    i += 1;
  }
  if pack_varyings(&slots) {
    Ok(())
  } else {
    Err("varyings exceed MAX_VARYING_VECTORS".to_string())
  }
}

fn varying_qualifier(name: &str) -> bool {
  matches!(
    name,
    "flat"
      | "smooth"
      | "centroid"
      | "sample"
      | "noperspective"
      | "invariant"
      | "highp"
      | "mediump"
      | "lowp"
      | "precise"
  )
}

fn varying_slots(
  tokens: &[Tok],
  keyword_at: usize,
  require_literal_length: bool,
  macros: &HashMap<String, MacroDef>,
) -> Result<Option<Vec<VaryingSlot>>, String> {
  let mut cursor = keyword_at + 1;
  loop {
    let Some(at) = next_significant(tokens, cursor) else {
      return Ok(None);
    };
    let Tok::Ident(qualifier) = &tokens[at] else {
      break;
    };
    if !varying_qualifier(qualifier) {
      break;
    }
    cursor = at + 1;
  }
  let Some(type_at) = next_significant(tokens, cursor) else {
    return Ok(None);
  };
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return Ok(None);
  };
  let Some(shape) =
    classify_type(type_name).and_then(|ty| varying_element_shape(&ty))
  else {
    return Ok(None);
  };
  let (columns, rows) = shape;
  cursor = type_at + 1;
  let mut slots = Vec::new();
  while let Some(name_at) = next_significant(tokens, cursor) {
    let Tok::Ident(var_name) = &tokens[name_at] else {
      break;
    };
    if var_name == "main" || var_name.starts_with("gl_") {
      break;
    }
    cursor = name_at + 1;
    let mut count = 1u32;
    let mut count_slot = true;
    if let Some(bracket) = next_significant(tokens, cursor)
      && matches!(tokens[bracket], Tok::Sym('['))
    {
      let close = matching_bracket(tokens, bracket)
        .ok_or_else(|| "varying array length must be an integer".to_string())?;
      match const_int_expr(&tokens[bracket + 1..close], macros) {
        Some(value) if value > 0 && value <= i64::from(u32::MAX) => {
          count = value as u32;
        }
        Some(_) => {
          return Err("varying array length must be positive".to_string());
        }
        None if require_literal_length => {
          return Err("varying array length must be an integer".to_string());
        }
        // Leave a uniform length that does not evaluate out of the pack.
        None => count_slot = false,
      }
      cursor = close + 1;
    }
    if count_slot && varying_name_used(tokens, var_name, name_at)? {
      // Uniforms pack one past the largest integer literal index. A
      // varying, and any other index, keeps the declared length.
      let packed = if !require_literal_length && count > 1 {
        match array_index_use(tokens, var_name) {
          IndexUse::Max(index) => index.saturating_add(1).min(count).max(1),
          IndexUse::Dynamic | IndexUse::None => count,
        }
      } else {
        count
      };
      slots.push(VaryingSlot {
        columns,
        rows: rows.saturating_mul(packed),
      });
    }
    let Some(sep) = next_significant(tokens, cursor) else {
      break;
    };
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      _ => break,
    }
  }
  Ok(Some(slots))
}

fn varying_name_used(
  tokens: &[Tok],
  name: &str,
  decl_at: usize,
) -> Result<bool, String> {
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  for (index, token) in tokens.iter().enumerate() {
    if let Tok::Line(text) = token {
      apply_directive(text, &mut macros, &mut conds)?;
      continue;
    }
    if index != decl_at
      && cond_live(&conds)
      && matches!(token, Tok::Ident(found) if found == name)
    {
      return Ok(true);
    }
  }
  Ok(false)
}

fn varying_element_shape(ty: &TypeKind) -> Option<(u32, u32)> {
  match ty {
    TypeKind::Scalar(_) => Some((1, 1)),
    TypeKind::Vector { size, .. } => Some((u32::from(*size), 1)),
    TypeKind::Matrix { columns, rows } => {
      let columns = u32::from(*columns);
      let rows = u32::from(*rows);
      // A `mat2` occupies two complete rows. Other matrices use their
      // column and row counts.
      let columns = if columns == 2 && rows == 2 {
        4
      } else {
        columns
      };
      Some((columns, rows))
    }
    TypeKind::Sampler(_) | TypeKind::Struct => None,
  }
}

fn pack_varyings(slots: &[VaryingSlot]) -> bool {
  pack_slots(slots, MAX_VARYING_VECTORS as usize)
}

const MAX_UNIFORM_VECTORS: u32 = 256;

/// Same packing as varyings. `MAX_VERTEX_UNIFORM_VECTORS` and
/// `MAX_FRAGMENT_UNIFORM_VECTORS` are both 256. Samplers have their own limit.
///
/// At compile time, one array that occupies more than 256 rows still
/// compiles and the link fails. Separate uniforms that do not fit fail here,
/// before their sum is parsed.
fn reject_uniform_packing(
  source: &str,
  compile_time: bool,
  caps: ShaderCaps,
) -> Result<(), String> {
  if source.is_empty() {
    return Ok(());
  }
  let tokens = tokenize(source)?;
  let mut macros = directive_macros(&tokens, caps);
  let consts = global_const_ints(&tokens, &macros);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut slots = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Line(text) => {
        apply_directive(text, &mut macros, &mut conds)?;
      }
      Tok::Ident(name)
        if depth == 0
          && parens == 0
          && cond_live(&conds)
          && name == "uniform" =>
      {
        let scoped = with_consts(&macros, &consts);
        if let Some(found) = varying_slots(&tokens, i, false, &scoped)? {
          slots.extend(found);
        }
      }
      token => count_live_group(token, &conds, &mut depth, &mut parens),
    }
    i += 1;
  }
  if pack_slots(&slots, MAX_UNIFORM_VECTORS as usize) {
    return Ok(());
  }
  if compile_time && slots.iter().any(|slot| slot.rows > MAX_UNIFORM_VECTORS) {
    return Ok(());
  }
  Err("uniforms exceed MAX_UNIFORM_VECTORS".to_string())
}

fn pack_slots(slots: &[VaryingSlot], max: usize) -> bool {
  let mut order: Vec<&VaryingSlot> = slots.iter().collect();
  order.sort_by(|left, right| {
    right
      .columns
      .cmp(&left.columns)
      .then(right.rows.cmp(&left.rows))
  });
  let mut grid = vec![[false; 4]; max];
  order
    .into_iter()
    .all(|slot| pack_one(&mut grid, slot.columns, slot.rows))
}

fn pack_one(grid: &mut [[bool; 4]], columns: u32, rows: u32) -> bool {
  let max = grid.len();
  let rows_n = rows as usize;
  let columns_n = columns as usize;
  if rows_n == 0 || rows_n > max || columns_n == 0 || columns_n > 4 {
    return false;
  }
  if columns >= 2 {
    for row in 0..=max - rows_n {
      if range_free(grid, row, 0, rows_n, columns_n) {
        fill(grid, row, 0, rows_n, columns_n);
        return true;
      }
    }
    if columns == 2 {
      for row in (0..=max - rows_n).rev() {
        if range_free(grid, row, 2, rows_n, 2) {
          fill(grid, row, 2, rows_n, 2);
          return true;
        }
      }
    }
    return false;
  }
  let mut contiguous = [0u32; 4];
  let mut best_contiguous = [0u32; 4];
  let mut total = [0u32; 4];
  for row in grid.iter() {
    for column in 0..4 {
      if row[column] {
        contiguous[column] = 0;
      } else {
        contiguous[column] += 1;
        total[column] += 1;
        if contiguous[column] > best_contiguous[column] {
          best_contiguous[column] = contiguous[column];
        }
      }
    }
  }
  let mut best = 0usize;
  for column in 1..4 {
    if best_contiguous[column] >= rows
      && (best_contiguous[best] < rows || total[column] < total[best])
    {
      best = column;
    }
  }
  if best_contiguous[best] < rows {
    return false;
  }
  for row in 0..=max - rows_n {
    if range_free(grid, row, best, rows_n, 1) {
      fill(grid, row, best, rows_n, 1);
      return true;
    }
  }
  false
}

fn range_free(
  grid: &[[bool; 4]],
  row: usize,
  column: usize,
  rows: usize,
  columns: usize,
) -> bool {
  (0..rows).all(|offset| {
    (0..columns).all(|across| !grid[row + offset][column + across])
  })
}

fn fill(
  grid: &mut [[bool; 4]],
  row: usize,
  column: usize,
  rows: usize,
  columns: usize,
) {
  for offset in 0..rows {
    for across in 0..columns {
      grid[row + offset][column + across] = true;
    }
  }
}

/// Rewrites a linked pair. Varying locations come from the vertex shader.
///
/// Each stage uses the caps captured when that shader was compiled.
pub fn link_sources(
  vertex: &str,
  fragment: &str,
  webgl2: bool,
  vertex_caps: ShaderCaps,
  fragment_caps: ShaderCaps,
  attrib_locations: &HashMap<String, u32>,
) -> Result<(Rewritten, Rewritten, Plan), String> {
  guard_panic(|| {
    link_sources_unguarded(
      vertex,
      fragment,
      webgl2,
      vertex_caps,
      fragment_caps,
      attrib_locations,
    )
  })
}

fn link_sources_unguarded(
  vertex: &str,
  fragment: &str,
  webgl2: bool,
  vertex_caps: ShaderCaps,
  fragment_caps: ShaderCaps,
  attrib_locations: &HashMap<String, u32>,
) -> Result<(Rewritten, Rewritten, Plan), String> {
  reject_deep_nesting(vertex, MAX_NESTING)?;
  reject_deep_nesting(fragment, MAX_NESTING)?;
  // The rewrite drops `#version`, so either language would link. GLSL ES
  // requires both stages to declare the same version.
  let vertex_version = glsl_version(&tokenize(vertex)?);
  let fragment_version = glsl_version(&tokenize(fragment)?);
  if vertex_version != fragment_version {
    return Err(
      "a GLSL ES 1.00 shader cannot link with a GLSL ES 3.00 shader"
        .to_string(),
    );
  }
  let plan =
    prepare_with(vertex, fragment, webgl2, vertex_caps, fragment_caps)?;
  let vertex_plan = plan.for_stage(Stage::Vertex);
  let fragment_plan = plan.for_stage(Stage::Fragment);
  let vs = rewrite(RewriteInput {
    source: vertex,
    stage: Stage::Vertex,
    webgl2,
    caps: vertex_caps,
    plan: &vertex_plan,
    attrib_locations,
    varying_locations: &HashMap::new(),
    strip_unmatched: false,
  })?;
  let varyings = vs
    .outputs
    .iter()
    .map(|var| (var.name.clone(), var.location))
    .collect::<HashMap<_, _>>();
  let fs = rewrite(RewriteInput {
    source: fragment,
    stage: Stage::Fragment,
    webgl2,
    caps: fragment_caps,
    plan: &fragment_plan,
    attrib_locations,
    varying_locations: &varyings,
    strip_unmatched: true,
  })?;
  for input in &fs.inputs {
    let Some(output) = vs.outputs.iter().find(|var| var.name == input.name)
    else {
      return Err(format!(
        "fragment input {} has no matching vertex output",
        input.name
      ));
    };
    if output.type_name != input.type_name || output.elements != input.elements
    {
      return Err(format!("varying {} is declared with two types", input.name));
    }
  }
  // A struct varying declared in both stages names the same struct, even
  // when the fragment shader reads none of its fields.
  for (name, definition) in &fs.struct_varyings {
    if vs.struct_varyings.iter().any(|(other, other_definition)| {
      other == name && other_definition != definition
    }) {
      return Err(format!("varying {name} is declared with two types"));
    }
  }
  reject_varying_packing(fragment, fragment_caps)?;
  reject_uniform_packing(vertex, false, vertex_caps)?;
  reject_uniform_packing(fragment, false, fragment_caps)?;
  parse_naga(&vs.source, Stage::Vertex)?;
  parse_naga(&fs.source, Stage::Fragment)?;
  Ok((vs, fs, plan))
}

pub fn parse_naga(source: &str, stage: Stage) -> Result<naga::Module, String> {
  parse_naga_stage(source, stage.naga())
}

pub(crate) fn parse_naga_stage(
  source: &str,
  stage: naga::ShaderStage,
) -> Result<naga::Module, String> {
  on_compiler_stack(|| parse_naga_unguarded(source, stage))
}

/// std140 rounds the alignment and the size of a struct up to 16 bytes.
/// naga's GLSL frontend aligns a struct to its widest member, so a field
/// after a struct of `float`s, or the next element of an array of one,
/// starts early, and naga then rejects the block. Each struct a uniform
/// holds is laid out again, and each array of one takes the new size as
/// its stride.
fn align_uniform_structs(module: &mut naga::Module) {
  let mut uniform = HashSet::new();
  let mut pending: Vec<_> = module
    .global_variables
    .iter()
    .filter(|(_, global)| global.space == naga::AddressSpace::Uniform)
    .map(|(_, global)| global.ty)
    .collect();
  while let Some(ty) = pending.pop() {
    if !uniform.insert(ty) {
      continue;
    }
    match &module.types[ty].inner {
      naga::TypeInner::Array { base, .. } => pending.push(*base),
      naga::TypeInner::Struct { members, .. } => {
        pending.extend(members.iter().map(|member| member.ty));
      }
      _ => {}
    }
  }
  // A member's type precedes its struct in the arena.
  let handles: Vec<_> = module
    .types
    .iter()
    .map(|(handle, _)| handle)
    .filter(|handle| uniform.contains(handle))
    .collect();
  for handle in handles {
    let ty = &module.types[handle];
    if let naga::TypeInner::Array { base, size, stride } = ty.inner {
      let (align, span) = std140_align_span(&module.types, base);
      let replaced = naga::Type {
        name: ty.name.clone(),
        inner: naga::TypeInner::Array {
          base,
          size,
          stride: span.next_multiple_of(align.max(16)).max(stride),
        },
      };
      if replaced != *ty && module.types.get(&replaced).is_none() {
        module.types.replace(handle, replaced);
      }
      continue;
    }
    let naga::TypeInner::Struct { members, .. } = &ty.inner else {
      continue;
    };
    let mut members = members.clone();
    let mut end = 0u32;
    for member in &mut members {
      let (align, span) = std140_align_span(&module.types, member.ty);
      end = end.next_multiple_of(align);
      member.offset = end;
      end += span;
    }
    let replaced = naga::Type {
      name: ty.name.clone(),
      inner: naga::TypeInner::Struct {
        members,
        span: end.next_multiple_of(16),
      },
    };
    if replaced != *ty && module.types.get(&replaced).is_none() {
      module.types.replace(handle, replaced);
    }
  }
}

/// Alignment and size of a type in a std140 block, given that each struct
/// it holds is already laid out.
fn std140_align_span(
  types: &naga::UniqueArena<naga::Type>,
  ty: naga::Handle<naga::Type>,
) -> (u32, u32) {
  match &types[ty].inner {
    naga::TypeInner::Scalar(scalar) => {
      (u32::from(scalar.width), u32::from(scalar.width))
    }
    naga::TypeInner::Vector { size, scalar } => {
      let count = *size as u32;
      let width = u32::from(scalar.width);
      (count.next_power_of_two() * width, count * width)
    }
    naga::TypeInner::Matrix {
      columns,
      rows,
      scalar,
    } => {
      let align =
        ((*rows as u32).next_power_of_two() * u32::from(scalar.width)).max(16);
      (align, align * *columns as u32)
    }
    naga::TypeInner::Array { base, size, stride } => {
      let count = match size {
        naga::ArraySize::Constant(count) => count.get(),
        _ => 1,
      };
      (std140_align_span(types, *base).0.max(16), stride * count)
    }
    naga::TypeInner::Struct { span, .. } => (16, *span),
    _ => (16, 16),
  }
}

fn parse_naga_unguarded(
  source: &str,
  stage: naga::ShaderStage,
) -> Result<naga::Module, String> {
  reject_deep_output(source, MAX_OUTPUT_NESTING)?;
  let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    let mut frontend = naga::front::glsl::Frontend::default();
    let options = naga::front::glsl::Options {
      stage,
      defines: Default::default(),
    };
    frontend.parse(&options, source)
  }));
  let mut module = match parsed {
    Ok(Ok(module)) => module,
    Ok(Err(errors)) => return Err(errors.to_string()),
    Err(_) => return Err("the shader compiler panicked".to_string()),
  };
  align_uniform_structs(&mut module);
  let mut capabilities = naga::valid::Capabilities::default();
  // `packHalf2x16` stores f16 bits in a u32. This is not the shader-f16
  // feature. Metal and wgpu's default downlevel provide the instructions.
  capabilities.insert(naga::valid::Capabilities::SHADER_FLOAT16_IN_FLOAT32);
  let mut validator = naga::valid::Validator::new(
    naga::valid::ValidationFlags::all(),
    capabilities,
  );
  // A shader the frontend accepts can still panic the validator. That is a
  // compile failure. It must not abort the process. Map the error inside the
  // closure: `ValidationError` is too large to return across `catch_unwind`.
  let validated =
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match validator
      .validate(&module)
    {
      Ok(_) => Ok(()),
      Err(error) => Err(naga_error_chain(&error)),
    }));
  match validated {
    Ok(Ok(())) => Ok(module),
    Ok(Err(message)) => Err(message),
    Err(_) => Err("the shader compiler panicked".to_string()),
  }
}

/// `to_string` on a naga error stops at the outer wrapper. The source chain
/// names the expression or varying that failed.
fn naga_error_chain(error: &dyn std::error::Error) -> String {
  let mut message = error.to_string();
  let mut current = error.source();
  for _ in 0..8 {
    let Some(inner) = current else {
      break;
    };
    message.push_str(": ");
    message.push_str(&inner.to_string());
    current = inner.source();
  }
  message
}

pub fn type_enum(type_name: &str) -> Option<u32> {
  if let Some(TypeKind::Sampler(kind)) = classify_type(type_name) {
    return Some(kind.gl_enum());
  }
  Some(match type_name {
    "float" => 0x1406,
    "vec2" => 0x8B50,
    "vec3" => 0x8B51,
    "vec4" => 0x8B52,
    "int" => 0x1404,
    "ivec2" => 0x8B53,
    "ivec3" => 0x8B54,
    "ivec4" => 0x8B55,
    "bool" => 0x8B56,
    "bvec2" => 0x8B57,
    "bvec3" => 0x8B58,
    "bvec4" => 0x8B59,
    "mat2" | "mat2x2" => 0x8B5A,
    "mat3" | "mat3x3" => 0x8B5B,
    "mat4" | "mat4x4" => 0x8B5C,
    "mat2x3" => 0x8B65,
    "mat2x4" => 0x8B66,
    "mat3x2" => 0x8B67,
    "mat3x4" => 0x8B68,
    "mat4x2" => 0x8B69,
    "mat4x3" => 0x8B6A,
    "uint" => 0x1405,
    "uvec2" => 0x8DC6,
    "uvec3" => 0x8DC7,
    "uvec4" => 0x8DC8,
    _ => return None,
  })
}

fn emit_default_block(plan: &Plan) -> String {
  let binding = plan.default_binding.unwrap_or(0);
  let mut body = format!(
    "layout(std140, set = 0, binding = {binding}) uniform yz_default_uniforms {{\n"
  );
  for member in &plan.members {
    // naga rejects a matrix with two rows in a std140 block. Each column
    // is already a `vec4`, so the block stores that many `vec4`s and each
    // use rebuilds the matrix. An array element is `columns` of those.
    if let Some((columns, _)) = two_row_matrix(member.ty) {
      let count =
        u32::from(columns) * if member.array { member.count.max(1) } else { 1 };
      body.push_str(&format!("  vec4 {}[{count}];\n", member.name));
      continue;
    }
    // std140 rounds a scalar or 2-component array element up to a `vec4`.
    // Metal lays a `float` or `vec2` array out tightly, so the slot is a
    // `vec4` and each use keeps `.x` or `.xy`.
    if member.array
      && let Some(slot) = std140_array_slot(member.ty)
    {
      body.push_str(&format!("  {slot} {}[{}];\n", member.name, member.count));
      continue;
    }
    // `bool` is not host-shareable. std140 stores one as a 32-bit zero or
    // one, so the block carries an `int` and reads compare it with zero.
    let stored_name;
    let type_name = if member.ty == TypeKind::Struct
      && stored_bool_structs(plan).contains(&member.type_name)
    {
      stored_name = format!("yz_std_{}", member.type_name);
      stored_name.as_str()
    } else {
      host_shareable_type(&member.type_name)
    };
    if member.array {
      body.push_str(&format!(
        "  {type_name} {}[{}];\n",
        member.name, member.count
      ));
    } else {
      body.push_str(&format!("  {type_name} {};\n", member.name));
    }
  }
  body.push_str("};\n");
  body
}

/// One function per array of a two-row matrix. It rebuilds an element
/// from its columns, so the index expression runs once.
fn two_row_array_loaders(plan: &Plan) -> String {
  let mut source = String::new();
  for member in &plan.members {
    let Some((columns, type_name)) = two_row_matrix(member.ty) else {
      continue;
    };
    if !member.array {
      continue;
    }
    let reads = (0..columns)
      .map(|column| format!("{}[i * {columns} + {column}].xy", member.name))
      .collect::<Vec<_>>()
      .join(", ");
    source.push_str(&format!(
      "{type_name} {}(int i) {{ return {type_name}({reads}); }}\n",
      two_row_loader(&member.name)
    ));
  }
  source
}

fn two_row_loader(name: &str) -> String {
  format!("yz_load_{name}")
}

fn host_shareable_type(type_name: &str) -> &str {
  match type_name {
    "bool" => "int",
    "bvec2" => "ivec2",
    "bvec3" => "ivec3",
    "bvec4" => "ivec4",
    other => other,
  }
}

/// The compared structs and every struct one of them holds.
fn compared_structs(plan: &Plan, used: &HashSet<String>) -> HashSet<String> {
  let mut all = HashSet::new();
  let mut pending: Vec<String> = used.iter().cloned().collect();
  while let Some(name) = pending.pop() {
    if !all.insert(name.clone()) {
      continue;
    }
    if let Some(def) = plan.structs.iter().find(|def| def.name == name) {
      pending.extend(
        struct_field_types(&def.source)
          .into_iter()
          .map(|field| field.type_name)
          .filter(|type_name| {
            plan.structs.iter().any(|def| def.name == *type_name)
          }),
      );
    }
  }
  all
}

/// `bool yz_eq_<name>(S a, S b)`, which compares each field. naga has no
/// struct equality.
fn struct_equality_source(def: &StructDef) -> String {
  let mut terms = Vec::new();
  for field in struct_field_types(&def.source) {
    let reads: Vec<String> = match field.count {
      Some(count) => (0..count)
        .map(|at| format!("{}[{at}]", field.name))
        .collect(),
      None => vec![field.name.clone()],
    };
    // A two-row matrix column is stored in `.xy` of a `vec4`.
    let packed = def
      .fields
      .iter()
      .any(|stored| stored.name == field.name && stored.columns > 0);
    for read in reads {
      if packed {
        terms.push(format!("all(equal(a.{read}.xy, b.{read}.xy))"));
        continue;
      }
      let term = match classify_type(&field.type_name) {
        None => format!("yz_eq_{}(a.{read}, b.{read})", field.type_name),
        Some(TypeKind::Vector { .. }) => {
          format!("all(equal(a.{read}, b.{read}))")
        }
        Some(TypeKind::Matrix { columns, .. }) => (0..columns)
          .map(|column| {
            format!("all(equal(a.{read}[{column}], b.{read}[{column}]))")
          })
          .collect::<Vec<_>>()
          .join(" && "),
        Some(_) => format!("a.{read} == b.{read}"),
      };
      terms.push(term);
    }
  }
  if terms.is_empty() {
    terms.push("true".to_string());
  }
  format!(
    "bool yz_eq_{name}({name} a, {name} b) {{ return {}; }}\n",
    terms.join(" && "),
    name = def.name,
  )
}

/// The struct type of the operand that ends at `last`, and where it
/// starts: a struct variable, a constructor, or a call that returns one.
fn struct_operand_before(
  tokens: &[Tok],
  last: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<(usize, String)> {
  let is_struct = |name: &str| plan.structs.iter().any(|def| def.name == name);
  match &tokens[last] {
    Tok::Ident(_) if !prev_is_member(tokens, last) => {
      let found = declared.uses.get(last)?.as_ref()?;
      is_struct(&found.type_name).then(|| (last, found.type_name.clone()))
    }
    Tok::Sym(')') => {
      let open = matching_open(tokens, last)?;
      let name_at = prev_significant(tokens, open)?;
      let Tok::Ident(name) = &tokens[name_at] else {
        return None;
      };
      if prev_is_member(tokens, name_at) {
        return None;
      }
      let type_name = if is_struct(name) {
        name.clone()
      } else {
        declared.functions.get(name)?.clone()
      };
      is_struct(&type_name).then_some((name_at, type_name))
    }
    _ => None,
  }
}

/// The struct type of the operand that starts at `first`, and its end.
fn struct_operand_after(
  tokens: &[Tok],
  first: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<(usize, String)> {
  let is_struct = |name: &str| plan.structs.iter().any(|def| def.name == name);
  let Tok::Ident(name) = &tokens[first] else {
    return None;
  };
  let next = next_significant(tokens, first + 1);
  if let Some(open) = next
    && matches!(tokens[open], Tok::Sym('('))
  {
    let close = matching_close(tokens, open)?;
    let type_name = if is_struct(name) {
      name.clone()
    } else {
      declared.functions.get(name)?.clone()
    };
    let after = next_significant(tokens, close + 1);
    if after.is_some_and(|at| matches!(tokens[at], Tok::Sym('.' | '['))) {
      return None;
    }
    return is_struct(&type_name).then_some((close + 1, type_name));
  }
  if next.is_some_and(|at| matches!(tokens[at], Tok::Sym('.' | '['))) {
    return None;
  }
  let found = declared.uses.get(first)?.as_ref()?;
  is_struct(&found.type_name).then(|| (first + 1, found.type_name.clone()))
}

/// An array operand of `==` or `!=`: its element type and length.
type ArrayOperand = (String, u32);

/// `bool yz_aeq_<type>_<count>(a, b)` compares each element.
fn array_equality_source(type_name: &str, count: u32) -> String {
  let terms: Vec<String> = (0..count)
    .map(|at| match classify_type(type_name) {
      None => format!("yz_eq_{type_name}(a[{at}], b[{at}])"),
      Some(TypeKind::Vector { .. }) => format!("all(equal(a[{at}], b[{at}]))"),
      Some(TypeKind::Matrix { columns, .. }) => (0..columns)
        .map(|column| {
          format!("all(equal(a[{at}][{column}], b[{at}][{column}]))")
        })
        .collect::<Vec<_>>()
        .join(" && "),
      Some(_) => format!("a[{at}] == b[{at}]"),
    })
    .collect();
  format!(
    "bool yz_aeq_{type_name}_{count}({type_name} a[{count}], {type_name} b[{count}]) {{ return {}; }}\n",
    if terms.is_empty() {
      "true".to_string()
    } else {
      terms.join(" && ")
    },
  )
}

/// Declaration ids of arrays with a literal length, and that length.
fn declared_array_lengths(
  tokens: &[Tok],
  declared: &Declarations,
) -> HashMap<usize, u32> {
  let mut lengths = HashMap::new();
  let mut seen = HashSet::new();
  for (at, found) in declared.uses.iter().enumerate() {
    let Some(found) = found else {
      continue;
    };
    if !seen.insert(found.id) {
      continue;
    }
    // `T name[N]`, or GLSL ES 3.00 `T[N] name`.
    let bracket = next_significant(tokens, at + 1)
      .filter(|next| matches!(tokens[*next], Tok::Sym('[')))
      .or_else(|| {
        prev_significant(tokens, at)
          .filter(|prev| matches!(tokens[*prev], Tok::Sym(']')))
          .and_then(|close| matching_open_bracket(tokens, close))
      });
    if let Some(bracket) = bracket
      && let Some(length) = next_significant(tokens, bracket + 1)
      && let Tok::Num(text) = &tokens[length]
      && let Some(count) = int_literal(text)
      && next_significant(tokens, length + 1)
        .is_some_and(|close| matches!(tokens[close], Tok::Sym(']')))
    {
      lengths.insert(found.id, count);
    }
  }
  lengths
}

/// The array that a whole operand names: a variable, a uniform, or an
/// array constructor `T[N](...)`. `name_at` is the name or the type.
fn array_operand_at(
  tokens: &[Tok],
  name_at: usize,
  declared: &Declarations,
  lengths: &HashMap<usize, u32>,
  plan: &Plan,
) -> Option<ArrayOperand> {
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  if prev_is_member(tokens, name_at) {
    return None;
  }
  let next = next_significant(tokens, name_at + 1);
  if let Some(open) = next
    && matches!(tokens[open], Tok::Sym('['))
  {
    // A constructor: `T[N](`.
    let length = next_significant(tokens, open + 1)?;
    let Tok::Num(text) = &tokens[length] else {
      return None;
    };
    let close = next_significant(tokens, length + 1)?;
    let call = next_significant(tokens, close + 1)?;
    if !matches!(tokens[close], Tok::Sym(']'))
      || !matches!(tokens[call], Tok::Sym('('))
      || !(classify_type(name).is_some()
        || plan.structs.iter().any(|def| def.name == *name))
    {
      return None;
    }
    return Some((name.clone(), int_literal(text)?));
  }
  if next.is_some_and(|at| matches!(tokens[at], Tok::Sym('.' | '(')))
    || prev_significant(tokens, name_at)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym(']')))
  {
    return None;
  }
  if let Some(Some(found)) = declared.uses.get(name_at) {
    let count = lengths.get(&found.id)?;
    return Some((found.type_name.clone(), *count));
  }
  let member = plan.members.iter().find(|member| member.name == *name)?;
  member
    .array
    .then(|| (member.type_name.clone(), member.count))
}

/// `a == b` and `a != b` of structs call `yz_eq_<name>`, and of arrays
/// call `yz_aeq_<type>_<length>`.
fn lower_struct_equality(
  tokens: Vec<Tok>,
  plan: &Plan,
) -> (Vec<Tok>, HashSet<String>, Vec<ArrayOperand>) {
  let mut used = HashSet::new();
  let mut arrays: Vec<ArrayOperand> = Vec::new();
  let compares = tokens
    .windows(2)
    .any(|pair| matches!(pair, [Tok::Sym('=' | '!'), Tok::Sym('=')]));
  if !compares {
    return (tokens, used, arrays);
  }
  let declared = resolve_declarations(&tokens, &plan.structs);
  let lengths = declared_array_lengths(&tokens, &declared);
  let mut edits = Vec::new();
  let mut index = 0;
  while index + 1 < tokens.len() {
    let negate = match (&tokens[index], &tokens[index + 1]) {
      (Tok::Sym('='), Tok::Sym('=')) => false,
      (Tok::Sym('!'), Tok::Sym('=')) => true,
      _ => {
        index += 1;
        continue;
      }
    };
    let after_op = !matches!(tokens.get(index + 2), Some(Tok::Sym('=')));
    let before_op = index == 0
      || !matches!(tokens[index - 1], Tok::Sym('=' | '<' | '>' | '!'));
    // An array of structs is an array operand, so arrays come first.
    if after_op
      && before_op
      && let Some(last) = prev_significant(&tokens, index)
      && let Some(first) = next_significant(&tokens, index + 2)
      && let Some((start, left)) =
        array_operand_before(&tokens, last, &declared, &lengths, plan)
          .or_else(|| field_array_before(&tokens, last, &declared, plan))
      && let Some((end, right)) = array_operand_end(&tokens, first)
        .zip(array_operand_at(&tokens, first, &declared, &lengths, plan))
        .or_else(|| field_array_at(&tokens, first, &declared, plan))
      && left == right
    {
      if classify_type(&left.0).is_none() {
        used.insert(left.0.clone());
      }
      let helper = format!("yz_aeq_{}_{}", left.0, left.1);
      if !arrays.contains(&left) {
        arrays.push(left);
      }
      edits.push((start, index, first, end, negate, helper));
      index = end;
      continue;
    }
    if after_op
      && before_op
      && let Some(last) = prev_significant(&tokens, index)
      && let Some(first) = next_significant(&tokens, index + 2)
      && let Some((start, left)) =
        struct_operand_before(&tokens, last, &declared, plan)
      && let Some((end, right)) =
        struct_operand_after(&tokens, first, &declared, plan)
      && left == right
    {
      edits.push((start, index, first, end, negate, format!("yz_eq_{left}")));
      used.insert(left);
      index = end;
      continue;
    }
    index += 2;
  }
  if edits.is_empty() {
    return (tokens, used, arrays);
  }
  let mut out = Vec::with_capacity(tokens.len() + edits.len() * 6);
  let mut cursor = 0;
  for (start, op, first, end, negate, helper) in edits {
    out.extend_from_slice(&tokens[cursor..start]);
    out.push(Tok::Sym('('));
    if negate {
      out.push(Tok::Sym('!'));
    }
    out.push(Tok::Ident(helper));
    out.push(Tok::Sym('('));
    out.extend_from_slice(&tokens[start..op]);
    out.push(Tok::Sym(','));
    out.push(Tok::Space(" ".to_string()));
    out.extend_from_slice(&tokens[first..end]);
    out.push(Tok::Sym(')'));
    out.push(Tok::Sym(')'));
    cursor = end;
  }
  out.extend_from_slice(&tokens[cursor..]);
  (out, used, arrays)
}

/// The array operand that ends at `last`, and where it starts.
fn array_operand_before(
  tokens: &[Tok],
  last: usize,
  declared: &Declarations,
  lengths: &HashMap<usize, u32>,
  plan: &Plan,
) -> Option<(usize, ArrayOperand)> {
  let start = match &tokens[last] {
    Tok::Ident(_) => last,
    // `T[N](...)`
    Tok::Sym(')') => {
      let open = matching_open(tokens, last)?;
      let close = prev_significant(tokens, open)?;
      if !matches!(tokens[close], Tok::Sym(']')) {
        return None;
      }
      prev_significant(tokens, matching_open_bracket(tokens, close)?)?
    }
    _ => return None,
  };
  let operand = array_operand_at(tokens, start, declared, lengths, plan)?;
  (array_operand_end(tokens, start)? == last + 1).then_some((start, operand))
}

/// An array field of a struct variable or uniform: `s.a`, `s.list[1].a`,
/// or `u[0].a`. `first` is the variable, and `end` follows the last field.
fn field_array_operand(
  tokens: &[Tok],
  first: usize,
  end: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<ArrayOperand> {
  let Tok::Ident(name) = &tokens[first] else {
    return None;
  };
  if prev_is_member(tokens, first) {
    return None;
  }
  let (mut type_name, mut count) = match declared.uses.get(first) {
    Some(Some(found)) => (found.type_name.clone(), None),
    _ => {
      let member = plan.members.iter().find(|member| member.name == *name)?;
      (
        member.type_name.clone(),
        member.array.then_some(member.count),
      )
    }
  };
  let mut cursor = first + 1;
  let mut field = false;
  while cursor < end {
    let at = next_significant(tokens, cursor).filter(|at| *at < end)?;
    match tokens[at] {
      Tok::Sym('[') => {
        count = None;
        field = false;
        cursor = matching_bracket(tokens, at)? + 1;
      }
      Tok::Sym('.') => {
        let field_at = next_significant(tokens, at + 1)?;
        let Tok::Ident(field_name) = &tokens[field_at] else {
          return None;
        };
        let def = plan.structs.iter().find(|def| def.name == type_name)?;
        let found = struct_field_types(&def.source)
          .into_iter()
          .find(|candidate| candidate.name == *field_name)?;
        type_name = found.type_name;
        count = found.count;
        field = true;
        cursor = field_at + 1;
      }
      _ => return None,
    }
  }
  field.then_some(())?;
  Some((type_name, count?))
}

/// The end of a chain of elements and fields that starts at `first`.
fn field_chain_end(tokens: &[Tok], first: usize) -> usize {
  let mut end = first + 1;
  while let Some(at) = next_significant(tokens, end) {
    match tokens[at] {
      Tok::Sym('[') => match matching_bracket(tokens, at) {
        Some(close) => end = close + 1,
        None => break,
      },
      Tok::Sym('.') => {
        let Some(field_at) = next_significant(tokens, at + 1) else {
          break;
        };
        if !matches!(tokens[field_at], Tok::Ident(_))
          || next_significant(tokens, field_at + 1)
            .is_some_and(|open| matches!(tokens[open], Tok::Sym('(')))
        {
          break;
        }
        end = field_at + 1;
      }
      _ => break,
    }
  }
  end
}

fn field_array_at(
  tokens: &[Tok],
  first: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<(usize, ArrayOperand)> {
  let end = field_chain_end(tokens, first);
  let operand = field_array_operand(tokens, first, end, declared, plan)?;
  Some((end, operand))
}

/// The array field operand that ends at `last`, and where it starts.
fn field_array_before(
  tokens: &[Tok],
  last: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<(usize, ArrayOperand)> {
  if !matches!(tokens[last], Tok::Ident(_)) {
    return None;
  }
  let mut start = last;
  while let Some(prev) = prev_significant(tokens, start) {
    match tokens[prev] {
      Tok::Sym('.') => {
        let before = prev_significant(tokens, prev)?;
        start = match tokens[before] {
          Tok::Ident(_) => before,
          Tok::Sym(']') => {
            let open = matching_open_bracket(tokens, before)?;
            let name = prev_significant(tokens, open)?;
            matches!(tokens[name], Tok::Ident(_)).then_some(name)?
          }
          _ => return None,
        };
      }
      _ => break,
    }
  }
  if start == last {
    return None;
  }
  let operand = field_array_operand(tokens, start, last + 1, declared, plan)?;
  (field_chain_end(tokens, start) == last + 1).then_some((start, operand))
}

/// The end of the whole array operand that starts at `first`.
fn array_operand_end(tokens: &[Tok], first: usize) -> Option<usize> {
  let next = next_significant(tokens, first + 1);
  match next {
    Some(open) if matches!(tokens[open], Tok::Sym('[')) => {
      let close = matching_bracket(tokens, open)?;
      let call = next_significant(tokens, close + 1)?;
      Some(matching_close(tokens, call)? + 1)
    }
    _ => Some(first + 1),
  }
}

/// A field of a lifted struct: its type and array length.
struct FieldType {
  name: String,
  type_name: String,
  count: Option<u32>,
}

fn struct_field_types(source: &str) -> Vec<FieldType> {
  let Ok(tokens) = tokenize(source) else {
    return Vec::new();
  };
  let Some(open) = tokens.iter().position(|tok| matches!(tok, Tok::Sym('{')))
  else {
    return Vec::new();
  };
  let close = matching_close(&tokens, open).unwrap_or(tokens.len());
  let mut fields = Vec::new();
  let mut type_name: Option<String> = None;
  let mut at = open + 1;
  while at < close {
    match &tokens[at] {
      Tok::Ident(word)
        if type_name.is_none()
          && !is_decl_qualifier(word)
          && !is_precision_word(word) =>
      {
        type_name = Some(word.clone());
      }
      Tok::Ident(word) => {
        let mut count = None;
        if let Some(bracket) = next_significant(&tokens, at + 1)
          && matches!(tokens[bracket], Tok::Sym('['))
          && let Some(end) = matching_bracket(&tokens, bracket)
        {
          count =
            next_significant(&tokens, bracket + 1).and_then(
              |len| match &tokens[len] {
                Tok::Num(text) => int_literal(text),
                _ => None,
              },
            );
          at = end;
        }
        if let Some(type_name) = &type_name {
          fields.push(FieldType {
            name: word.clone(),
            type_name: type_name.clone(),
            count,
          });
        }
      }
      Tok::Sym(';') => type_name = None,
      _ => {}
    }
    at += 1;
  }
  fields
}

/// Structs a default uniform stores with a boolean field, directly or in a
/// nested struct. `bool` is not host-shareable, so the block holds a copy
/// named `yz_std_<name>` with integer fields. An array of scalars or
/// 2-component vectors is copied too: Metal lays one out tightly inside a
/// struct, so the copy holds each element in a `vec4` slot.
fn stored_bool_structs(plan: &Plan) -> HashSet<String> {
  let mut with_bool = HashSet::new();
  for def in &plan.structs {
    if struct_field_types(&def.source).iter().any(|field| {
      bool_type_size(&field.type_name).is_some()
        || with_bool.contains(&field.type_name)
        || narrow_array_field(field).is_some()
    }) {
      with_bool.insert(def.name.clone());
    }
  }
  let mut stored = HashSet::new();
  let block_structs = plan
    .blocks
    .iter()
    .flat_map(|block| &block.members)
    .filter(|member| member.ty == TypeKind::Struct)
    .map(|member| &member.type_name);
  let mut pending: Vec<String> = plan
    .members
    .iter()
    .filter(|member| member.ty == TypeKind::Struct)
    .map(|member| &member.type_name)
    .chain(block_structs)
    .filter(|name| with_bool.contains(*name))
    .cloned()
    .collect();
  while let Some(name) = pending.pop() {
    if !stored.insert(name.clone()) {
      continue;
    }
    if let Some(def) = plan.structs.iter().find(|def| def.name == name) {
      pending.extend(
        struct_field_types(&def.source)
          .into_iter()
          .filter(|field| with_bool.contains(&field.type_name))
          .map(|field| field.type_name),
      );
    }
  }
  stored
}

/// The declared type of a field of a struct, or of its `yz_std_` copy that
/// a uniform stores.
pub(crate) fn declared_field_type(
  plan: &Plan,
  struct_name: &str,
  field: &str,
) -> Option<TypeKind> {
  let name = struct_name.strip_prefix("yz_std_").unwrap_or(struct_name);
  let def = plan.structs.iter().find(|def| def.name == name)?;
  let found = struct_field_types(&def.source)
    .into_iter()
    .find(|candidate| candidate.name == field)?;
  classify_type(&found.type_name)
}

/// The slot and the swizzle of an array field of scalars or 2-component
/// vectors.
fn narrow_array_field(
  field: &FieldType,
) -> Option<(&'static str, &'static str)> {
  field.count?;
  let ty = classify_type(&field.type_name)?;
  Some((std140_array_slot(ty)?, std140_array_swizzle(ty)?))
}

/// `yz_std_<name>` and the `yz_load_<name>` function that rebuilds the
/// user's struct from it.
fn stored_struct_source(def: &StructDef, stored: &HashSet<String>) -> String {
  let fields = struct_field_types(&def.source);
  let mut source = format!("struct yz_std_{} {{", def.name);
  let mut values = Vec::new();
  let mut helpers = String::new();
  for field in &fields {
    let narrow = narrow_array_field(field);
    let type_name = if let Some((slot, _)) = narrow {
      slot.to_string()
    } else if stored.contains(&field.type_name) {
      format!("yz_std_{}", field.type_name)
    } else {
      host_shareable_type(&field.type_name).to_string()
    };
    let suffix = field.count.map(|n| format!("[{n}]")).unwrap_or_default();
    source.push_str(&format!(" {type_name} {}{suffix};", field.name));
    let load = |read: String| -> String {
      let read = match narrow {
        Some((_, swizzle)) => format!("{read}.{swizzle}"),
        None => read,
      };
      if stored.contains(&field.type_name) {
        format!("yz_load_{}({read})", field.type_name)
      } else {
        match bool_type_size(&field.type_name) {
          Some(1) => format!("({read} != 0)"),
          Some(size) => format!("notEqual({read}, ivec{size}(0))"),
          None => read,
        }
      }
    };
    // A whole read of the field passes the slots to one function, so the
    // path to them runs once.
    if let (Some((slot, _)), Some(count)) = (narrow, field.count) {
      let elements: Vec<String> =
        (0..count).map(|at| load(format!("s[{at}]"))).collect();
      helpers.push_str(&format!(
        "{ty}[{count}] yz_slots_{name}_{field}({slot} s[{count}]) {{ return {ty}[{count}]({}); }}\n",
        elements.join(", "),
        ty = field.type_name,
        name = def.name,
        field = field.name,
      ));
    }
    // naga gives an array constructor a type other than the field's, so
    // each element is assigned.
    match field.count {
      Some(count) if field.type_name != type_name => {
        for at in 0..count {
          values.push(format!(
            "r.{name}[{at}] = {};",
            load(format!("v.{}[{at}]", field.name)),
            name = field.name,
          ));
        }
      }
      _ => values.push(format!(
        "r.{name} = {};",
        load(format!("v.{}", field.name)),
        name = field.name,
      )),
    }
  }
  source.push_str(&format!(
    " }};\n{name} yz_load_{name}(yz_std_{name} v) {{ {name} r; {} return r; }}\n",
    values.join(" "),
    name = def.name,
  ));
  source.push_str(&helpers);
  source
}

/// `mat2`, `mat3x2`, and `mat4x2`. The second value is the constructor.
fn two_row_matrix(ty: TypeKind) -> Option<(u8, &'static str)> {
  match ty {
    TypeKind::Matrix {
      columns: 2,
      rows: 2,
    } => Some((2, "mat2")),
    TypeKind::Matrix {
      columns: 3,
      rows: 2,
    } => Some((3, "mat3x2")),
    TypeKind::Matrix {
      columns: 4,
      rows: 2,
    } => Some((4, "mat4x2")),
    _ => None,
  }
}

pub(crate) fn two_row_matrix_columns(ty: TypeKind) -> Option<u8> {
  two_row_matrix(ty).map(|(columns, _)| columns)
}

/// Storage type of a loose array whose std140 stride is 16 bytes and whose
/// Metal array stride is smaller. `None` for types that already match.
pub(crate) fn std140_array_slot(ty: TypeKind) -> Option<&'static str> {
  match ty {
    TypeKind::Scalar(Scalar::Float)
    | TypeKind::Vector {
      scalar: Scalar::Float,
      size: 2,
    } => Some("vec4"),
    TypeKind::Scalar(Scalar::Int | Scalar::Bool)
    | TypeKind::Vector {
      scalar: Scalar::Int | Scalar::Bool,
      size: 2,
    } => Some("ivec4"),
    TypeKind::Scalar(Scalar::Uint)
    | TypeKind::Vector {
      scalar: Scalar::Uint,
      size: 2,
    } => Some("uvec4"),
    _ => None,
  }
}

fn std140_array_swizzle(ty: TypeKind) -> Option<&'static str> {
  match ty {
    TypeKind::Scalar(_) => Some("x"),
    TypeKind::Vector { size: 2, .. } => Some("xy"),
    _ => None,
  }
}

/// How a uniform block stores a member whose type is not host-shareable
/// or whose Metal layout differs from std140.
enum BlockStore {
  /// A two-row matrix held as `vec4` columns. A row-major matrix is held
  /// as its transpose and transposed back.
  Columns {
    columns: u8,
    type_name: &'static str,
    transpose: bool,
  },
  /// A row-major matrix held as its transpose, a column-major matrix.
  Transposed,
  /// An array of scalars or 2-component vectors held in `vec4` slots,
  /// read through the swizzle. A boolean element has its size.
  Slots {
    slot: &'static str,
    swizzle: &'static str,
    boolean: Option<u8>,
  },
  /// A boolean of this size held as an integer.
  Bool(u8),
  /// A struct held as its `yz_std_` copy.
  Struct,
}

fn block_store(
  member: &BlockMember,
  stored: &HashSet<String>,
) -> Option<BlockStore> {
  let transpose = member.row_major == Some(true);
  if let Some((columns, type_name)) = two_row_matrix(block_stored_type(member))
  {
    return Some(BlockStore::Columns {
      columns,
      type_name,
      transpose,
    });
  }
  if transpose && matches!(member.ty, TypeKind::Matrix { .. }) {
    return Some(BlockStore::Transposed);
  }
  if member.count > 0
    && let Some(slot) = std140_array_slot(member.ty)
    && let Some(swizzle) = std140_array_swizzle(member.ty)
  {
    return Some(BlockStore::Slots {
      slot,
      swizzle,
      boolean: bool_type_size(&member.type_name),
    });
  }
  if let Some(size) = bool_type_size(&member.type_name) {
    return Some(BlockStore::Bool(size));
  }
  (member.ty == TypeKind::Struct && stored.contains(&member.type_name))
    .then_some(BlockStore::Struct)
}

/// The struct, or a struct it holds, has a matrix field.
fn struct_holds_matrix(structs: &[StructDef], name: &str) -> bool {
  let mut pending = vec![name.to_string()];
  let mut seen = HashSet::new();
  while let Some(name) = pending.pop() {
    if !seen.insert(name.clone()) {
      continue;
    }
    let Some(def) = structs.iter().find(|def| def.name == name) else {
      continue;
    };
    // A two-row matrix field is already `vec4` columns in the source.
    if def.fields.iter().any(|field| field.columns >= 2) {
      return true;
    }
    for field in struct_field_types(&def.source) {
      match classify_type(&field.type_name) {
        Some(TypeKind::Matrix { .. }) => return true,
        None => pending.push(field.type_name),
        _ => {}
      }
    }
  }
  false
}

/// The type a block stores a member as, before two-row columns. A
/// row-major matrix is its transpose.
fn block_stored_type(member: &BlockMember) -> TypeKind {
  match member.ty {
    TypeKind::Matrix { columns, rows } if member.row_major == Some(true) => {
      TypeKind::Matrix {
        columns: rows,
        rows: columns,
      }
    }
    ty => ty,
  }
}

/// The number of `vec4` columns a block stores for each element of a
/// two-row matrix member, after a row-major transpose.
pub(crate) fn block_member_columns(member: &BlockMember) -> Option<u8> {
  two_row_matrix(block_stored_type(member)).map(|(columns, _)| columns)
}

/// The declaration of a uniform block member as the block stores it.
fn block_member_storage(
  member: &BlockMember,
  stored: &HashSet<String>,
) -> String {
  let array = |count: u32| {
    if count > 0 {
      format!("[{count}]")
    } else {
      String::new()
    }
  };
  match block_store(member, stored) {
    Some(BlockStore::Columns { columns, .. }) => format!(
      "vec4 {}[{}]",
      member.name,
      u32::from(columns) * member.count.max(1)
    ),
    Some(BlockStore::Slots { slot, .. }) => {
      format!("{slot} {}{}", member.name, array(member.count))
    }
    Some(BlockStore::Transposed) => {
      let TypeKind::Matrix { columns, rows } = block_stored_type(member) else {
        return String::new();
      };
      format!(
        "{} {}{}",
        matrix_name(columns, rows),
        member.name,
        array(member.count)
      )
    }
    Some(BlockStore::Bool(_)) => format!(
      "{} {}{}",
      host_shareable_type(&member.type_name),
      member.name,
      array(member.count)
    ),
    Some(BlockStore::Struct) => format!(
      "yz_std_{} {}{}",
      member.type_name,
      member.name,
      array(member.count)
    ),
    None => {
      format!(
        "{} {}{}",
        member.type_name,
        member.name,
        array(member.count)
      )
    }
  }
}

fn block_column_loader(block: &str, member: &str) -> String {
  format!("yz_columns_{block}_{member}")
}

/// One function per array of two-row matrices in a uniform block. It
/// rebuilds an element from its columns, so the index runs once.
fn block_column_loaders(plan: &Plan) -> String {
  let mut source = String::new();
  for block in &plan.blocks {
    for member in &block.members {
      let Some((columns, type_name)) =
        two_row_matrix(block_stored_type(member))
      else {
        continue;
      };
      if member.count == 0 {
        continue;
      }
      let reads = (0..columns)
        .map(|column| format!("s[i * {columns} + {column}].xy"))
        .collect::<Vec<_>>()
        .join(", ");
      source.push_str(&format!(
        "{type_name} {}(vec4 s[{}], int i) {{ return {type_name}({reads}); }}\n",
        block_column_loader(&block.name, &member.name),
        u32::from(columns) * member.count
      ));
    }
  }
  source
}

/// Stores each uniform block member std140 and Metal lay out alike, and
/// converts every read back to the declared type. naga rejects `bool` and
/// a two-row matrix in a uniform block, and Metal packs a `float` or
/// `vec2` array tightly where std140 gives each element 16 bytes.
fn rewrite_block_storage(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let stored = stored_bool_structs(plan);
  let converted = |block: &BlockUniform| {
    block
      .members
      .iter()
      .any(|member| block_store(member, &stored).is_some())
  };
  if !plan.blocks.iter().any(converted) {
    return tokens.to_vec();
  }
  let mut names = HashSet::new();
  for block in plan.blocks.iter().filter(|block| converted(block)) {
    match &block.instance {
      Some(instance) => {
        names.insert(instance.clone());
      }
      None => names.extend(block.members.iter().map(|m| m.name.clone())),
    }
  }
  let local = local_shadows(tokens, &names, &plan.structs);
  let context = BlockRewrite {
    tokens,
    plan,
    stored: &stored,
    local: &local,
  };
  let mut out = Vec::with_capacity(tokens.len());
  context.rewrite(0, tokens.len(), &mut out);
  out
}

struct BlockRewrite<'a> {
  tokens: &'a [Tok],
  plan: &'a Plan,
  stored: &'a HashSet<String>,
  local: &'a [bool],
}

impl BlockRewrite<'_> {
  fn rewrite(&self, start: usize, end: usize, out: &mut Vec<Tok>) {
    let tokens = self.tokens;
    let mut i = start;
    while i < end {
      if let Some(next) = self.declaration(i, out) {
        i = next;
        continue;
      }
      if let Some(next) = self.read(i, end, out) {
        i = next;
        continue;
      }
      out.push(tokens[i].clone());
      i += 1;
    }
  }

  /// `uniform Name { ... }` with its members as the block stores them.
  fn declaration(&self, i: usize, out: &mut Vec<Tok>) -> Option<usize> {
    let tokens = self.tokens;
    if !matches!(&tokens[i], Tok::Ident(word) if word == "uniform") {
      return None;
    }
    let name_at = next_significant(tokens, i + 1)?;
    let Tok::Ident(name) = &tokens[name_at] else {
      return None;
    };
    let block = self.plan.blocks.iter().find(|block| block.name == *name)?;
    let open = next_significant(tokens, name_at + 1)
      .filter(|at| matches!(tokens[*at], Tok::Sym('{')))?;
    let close = matching_close(tokens, open)?;
    let body = block
      .members
      .iter()
      .map(|member| format!(" {};", block_member_storage(member, self.stored)))
      .collect::<String>();
    out.extend(tokens[i..=open].iter().cloned());
    out.extend(tokenize(&format!("{body} ")).unwrap_or_default());
    out.push(Tok::Sym('}'));
    Some(close + 1)
  }

  /// A read of a converted member, as `instance.member` or as the member's
  /// own name.
  fn read(&self, i: usize, end: usize, out: &mut Vec<Tok>) -> Option<usize> {
    let tokens = self.tokens;
    let Tok::Ident(name) = &tokens[i] else {
      return None;
    };
    if self.local.get(i).copied().unwrap_or(false)
      || prev_is_member(tokens, i)
      || prev_is_declaration(tokens, i)
    {
      return None;
    }
    let (block, member, member_at) =
      self
        .plan
        .blocks
        .iter()
        .find_map(|block| match &block.instance {
          Some(instance) if instance == name => {
            let dot = next_significant(tokens, i + 1)
              .filter(|at| *at < end && matches!(tokens[*at], Tok::Sym('.')))?;
            let at =
              next_significant(tokens, dot + 1).filter(|at| *at < end)?;
            let Tok::Ident(field) = &tokens[at] else {
              return None;
            };
            let member =
              block.members.iter().find(|member| member.name == *field)?;
            Some((block, member, at))
          }
          None => {
            let member =
              block.members.iter().find(|member| member.name == *name)?;
            Some((block, member, i))
          }
          _ => None,
        })?;
    let store = block_store(member, self.stored)?;
    let base = emit_tokens(&tokens[i..=member_at]);
    let mut next = member_at + 1;
    let mut index = None;
    if member.count > 0 {
      if let Some(open) = next_significant(tokens, next)
        .filter(|at| *at < end && matches!(tokens[*at], Tok::Sym('[')))
      {
        let close = matching_bracket(tokens, open).filter(|at| *at < end)?;
        let mut inner = Vec::new();
        self.rewrite(open + 1, close, &mut inner);
        index = Some(emit_tokens(&inner));
        next = close + 1;
      } else if let Some(dot) = next_significant(tokens, next)
        .filter(|at| *at < end && matches!(tokens[*at], Tok::Sym('.')))
        && let Some(word) = next_significant(tokens, dot + 1)
        && matches!(&tokens[word], Tok::Ident(word) if word == "length")
      {
        // The stored array has the declared length, except for columns.
        if let BlockStore::Columns { .. } = store {
          let open = next_significant(tokens, word + 1)
            .filter(|at| matches!(tokens[*at], Tok::Sym('(')))?;
          let close = next_significant(tokens, open + 1)
            .filter(|at| matches!(tokens[*at], Tok::Sym(')')))?;
          out
            .extend(tokenize(&format!("{}", member.count)).unwrap_or_default());
          return Some(close + 1);
        }
        out.extend(tokens[i..next].iter().cloned());
        return Some(next);
      }
    }
    let element = |at: &str| -> String {
      let value = if member.count > 0 {
        format!("{base}[{at}]")
      } else {
        base.clone()
      };
      match &store {
        BlockStore::Columns {
          columns,
          type_name,
          transpose,
        } => {
          let matrix = if member.count > 0 {
            format!(
              "{}({base}, int({at}))",
              block_column_loader(&block.name, &member.name)
            )
          } else {
            let reads = (0..*columns)
              .map(|column| format!("{base}[{column}].xy"))
              .collect::<Vec<_>>()
              .join(", ");
            format!("{type_name}({reads})")
          };
          if *transpose {
            format!("transpose({matrix})")
          } else {
            matrix
          }
        }
        BlockStore::Transposed => format!("transpose({value})"),
        BlockStore::Slots {
          swizzle, boolean, ..
        } => match boolean {
          None => format!("{value}.{swizzle}"),
          Some(1) => format!("({value}.x != 0)"),
          Some(size) => {
            format!("notEqual({value}.{swizzle}, ivec{size}(0))")
          }
        },
        BlockStore::Bool(1) => format!("({value} != 0)"),
        BlockStore::Bool(size) => format!("notEqual({value}, ivec{size}(0))"),
        BlockStore::Struct => format!("yz_load_{}({value})", member.type_name),
      }
    };
    let text = match (&index, member.count) {
      (Some(at), _) => element(at),
      (None, 0) => element(""),
      (None, count) => {
        let items = (0..count)
          .map(|at| element(&at.to_string()))
          .collect::<Vec<_>>()
          .join(", ");
        format!("{}[{count}]({items})", member.type_name)
      }
    };
    out.extend(tokenize(&text).unwrap_or_default());
    Some(next)
  }
}

/// Rebuilds a 2-row matrix uniform from the `vec4` columns in the block.
fn rewrite_two_row_uniforms(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  if !plan
    .members
    .iter()
    .any(|member| two_row_matrix(member.ty).is_some())
  {
    return tokens.to_vec();
  }
  let local = local_shadows(
    tokens,
    &uniform_names(plan, |member| two_row_matrix(member.ty).is_some()),
    &plan.structs,
  );
  let mut out = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    let Tok::Ident(name) = &tokens[i] else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    let Some(member) = plan.members.iter().find(|member| {
      member.name == *name && two_row_matrix(member.ty).is_some()
    }) else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    if local[i] {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    let (columns, type_name) = two_row_matrix(member.ty).unwrap();
    if prev_is_declaration(tokens, i)
      || next_significant(tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let index = if member.array {
      let Some(open) = next_significant(tokens, i + 1) else {
        out.push(tokens[i].clone());
        i += 1;
        continue;
      };
      if !matches!(tokens[open], Tok::Sym('[')) {
        out.push(tokens[i].clone());
        i += 1;
        continue;
      }
      let Some(close) = matching_bracket(tokens, open) else {
        out.push(tokens[i].clone());
        i += 1;
        continue;
      };
      let index = tokens[open + 1..close].to_vec();
      i = close + 1;
      Some(index)
    } else {
      i += 1;
      None
    };
    push_two_row_use(&mut out, type_name, name, columns, index.as_deref());
  }
  out
}

fn prev_is_declaration(tokens: &[Tok], index: usize) -> bool {
  let Some(at) = prev_significant(tokens, index) else {
    return false;
  };
  match &tokens[at] {
    Tok::Sym('.') => true,
    Tok::Ident(name) => classify_type(name).is_some(),
    _ => false,
  }
}

fn matching_bracket(tokens: &[Tok], open: usize) -> Option<usize> {
  let mut depth = 1i32;
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym('[') => depth += 1,
      Tok::Sym(']') => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

fn push_two_row_use(
  out: &mut Vec<Tok>,
  type_name: &str,
  name: &str,
  columns: u8,
  index: Option<&[Tok]>,
) {
  if let Some(index) = index {
    out.push(Tok::Ident(two_row_loader(name)));
    out.push(Tok::Sym('('));
    out.push(Tok::Ident("int".to_string()));
    out.push(Tok::Sym('('));
    out.extend(index.iter().cloned());
    out.push(Tok::Sym(')'));
    out.push(Tok::Sym(')'));
    return;
  }
  out.push(Tok::Ident(type_name.to_string()));
  out.push(Tok::Sym('('));
  for column in 0..columns {
    if column > 0 {
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
    }
    out.push(Tok::Ident(name.to_string()));
    out.push(Tok::Sym('['));
    out.push(Tok::Num(column.to_string()));
    out.push(Tok::Sym(']'));
    out.push(Tok::Sym('.'));
    out.push(Tok::Ident("xy".to_string()));
  }
  out.push(Tok::Sym(')'));
}

fn is_bool_kind(ty: TypeKind) -> bool {
  matches!(
    ty,
    TypeKind::Scalar(Scalar::Bool)
      | TypeKind::Vector {
        scalar: Scalar::Bool,
        ..
      }
  )
}

/// `.` and `[]` are legal in a WebGL uniform name and illegal in a GLSL
/// identifier. `green[0].source` becomes `green_0_d_source`.
fn glsl_ident(name: &str) -> String {
  let mut out = String::with_capacity(name.len());
  for ch in name.chars() {
    match ch {
      '.' => out.push_str("_d_"),
      '[' => out.push('_'),
      ']' => {}
      other => out.push(other),
    }
  }
  out
}

fn sampler_stems(sampler: &SamplerUniform) -> (String, String) {
  let stem = &sampler.stem;
  (format!("{stem}_yz_tex"), format!("{stem}_yz_samp"))
}

/// `u[1]` and a sampler named `u_1` both read as `u_1`. A stem two samplers
/// share takes the texture binding, so each keeps its own pair.
fn sampler_stem_of(name: &str, element: u32, count: u32) -> String {
  if count > 1 {
    format!("{}_{element}", glsl_ident(name))
  } else {
    glsl_ident(name)
  }
}

fn disambiguate_sampler_stems(samplers: &mut [SamplerUniform]) {
  let mut seen: HashMap<String, usize> = HashMap::new();
  for sampler in samplers.iter() {
    *seen.entry(sampler.stem.clone()).or_default() += 1;
  }
  let mut taken: HashSet<String> = seen
    .iter()
    .filter(|(_, count)| **count == 1)
    .map(|(stem, _)| stem.clone())
    .collect();
  for sampler in samplers.iter_mut() {
    if seen[&sampler.stem] == 1 {
      continue;
    }
    let mut stem = format!("{}_yz{}", sampler.stem, sampler.texture_binding);
    while taken.contains(&stem) {
      stem.push_str(&format!("_yz{}", sampler.texture_binding));
    }
    taken.insert(stem.clone());
    sampler.stem = stem;
  }
}

fn emit_sampler(sampler: &SamplerUniform) -> String {
  let image = sampler.kind.image_type_name();
  let sampler_ty = sampler.kind.sampler_type_name();
  let (tex_name, samp_name) = sampler_stems(sampler);
  format!(
    "layout(set = 0, binding = {tex}) uniform {image} {tex_name};\nlayout(set = 0, binding = {samp}) uniform {sampler_ty} {samp_name};\n",
    tex = sampler.texture_binding,
    samp = sampler.sampler_binding,
  )
}

/// Unary minus by overload. An unsigned value subtracts from zero, which
/// wraps modulo 2^32, and a matrix is scaled by -1.
const NEGATE_HELPERS: &str = "\
float yz_neg(float v) { return -v; }
vec2 yz_neg(vec2 v) { return -v; }
vec3 yz_neg(vec3 v) { return -v; }
vec4 yz_neg(vec4 v) { return -v; }
int yz_neg(int v) { return -v; }
ivec2 yz_neg(ivec2 v) { return -v; }
ivec3 yz_neg(ivec3 v) { return -v; }
ivec4 yz_neg(ivec4 v) { return -v; }
uint yz_neg(uint v) { return 0u - v; }
uvec2 yz_neg(uvec2 v) { return uvec2(0u) - v; }
uvec3 yz_neg(uvec3 v) { return uvec3(0u) - v; }
uvec4 yz_neg(uvec4 v) { return uvec4(0u) - v; }
mat2 yz_neg(mat2 v) { return v * -1.0; }
mat3 yz_neg(mat3 v) { return v * -1.0; }
mat4 yz_neg(mat4 v) { return v * -1.0; }
mat2x3 yz_neg(mat2x3 v) { return v * -1.0; }
mat2x4 yz_neg(mat2x4 v) { return v * -1.0; }
mat3x2 yz_neg(mat3x2 v) { return v * -1.0; }
mat3x4 yz_neg(mat3x4 v) { return v * -1.0; }
mat4x2 yz_neg(mat4x2 v) { return v * -1.0; }
mat4x3 yz_neg(mat4x3 v) { return v * -1.0; }
";

/// `modf` is not in naga's desktop GLSL. The helper truncates toward zero.
const MODF_HELPERS: &str = "\
float yz_modf(float x, out float ip) { ip = x < 0.0 ? ceil(x) : floor(x); return x - ip; }
vec2 yz_modf(vec2 x, out vec2 ip) { ip = mix(ceil(x), floor(x), step(vec2(0.0), x)); return x - ip; }
vec3 yz_modf(vec3 x, out vec3 ip) { ip = mix(ceil(x), floor(x), step(vec3(0.0), x)); return x - ip; }
vec4 yz_modf(vec4 x, out vec4 ip) { ip = mix(ceil(x), floor(x), step(vec4(0.0), x)); return x - ip; }
";

/// naga has no component-wise matrix multiply. Each column is a vector.
const MATRIX_COMP_HELPERS: &str = "\
mat2 yz_matrixCompMult(mat2 a, mat2 b) { return mat2(a[0] * b[0], a[1] * b[1]); }
mat3 yz_matrixCompMult(mat3 a, mat3 b) { return mat3(a[0] * b[0], a[1] * b[1], a[2] * b[2]); }
mat4 yz_matrixCompMult(mat4 a, mat4 b) { return mat4(a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]); }
mat2x3 yz_matrixCompMult(mat2x3 a, mat2x3 b) { return mat2x3(a[0] * b[0], a[1] * b[1]); }
mat2x4 yz_matrixCompMult(mat2x4 a, mat2x4 b) { return mat2x4(a[0] * b[0], a[1] * b[1]); }
mat3x2 yz_matrixCompMult(mat3x2 a, mat3x2 b) { return mat3x2(a[0] * b[0], a[1] * b[1], a[2] * b[2]); }
mat3x4 yz_matrixCompMult(mat3x4 a, mat3x4 b) { return mat3x4(a[0] * b[0], a[1] * b[1], a[2] * b[2]); }
mat4x2 yz_matrixCompMult(mat4x2 a, mat4x2 b) { return mat4x2(a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]); }
mat4x3 yz_matrixCompMult(mat4x3 a, mat4x3 b) { return mat4x3(a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]); }
";

/// naga lays every struct out as std140 and rejects a matrix with two rows.
/// The field is that many `vec4` columns. The helpers convert at the use.
const STRUCT_MAT2_HELPERS: &str = "\
vec4[2] yz_pack_mat2(mat2 m) { return vec4[2](vec4(m[0], 0.0, 0.0), vec4(m[1], 0.0, 0.0)); }
mat2 yz_unpack_mat2(vec4 c[2]) { return mat2(c[0].xy, c[1].xy); }
";

const STRUCT_MAT3X2_HELPERS: &str = "\
vec4[3] yz_pack_mat3x2(mat3x2 m) { return vec4[3](vec4(m[0], 0.0, 0.0), vec4(m[1], 0.0, 0.0), vec4(m[2], 0.0, 0.0)); }
mat3x2 yz_unpack_mat3x2(vec4 c[3]) { return mat3x2(c[0].xy, c[1].xy, c[2].xy); }
";

const STRUCT_MAT4X2_HELPERS: &str = "\
vec4[4] yz_pack_mat4x2(mat4x2 m) { return vec4[4](vec4(m[0], 0.0, 0.0), vec4(m[1], 0.0, 0.0), vec4(m[2], 0.0, 0.0), vec4(m[3], 0.0, 0.0)); }
mat4x2 yz_unpack_mat4x2(vec4 c[4]) { return mat4x2(c[0].xy, c[1].xy, c[2].xy, c[3].xy); }
";

/// One `vec4` fills a `mat2` in column order. The helper evaluates the
/// vector once and builds the two columns naga accepts.
const MAT2_FROM_VEC4: &str = "\
mat2 yz_mat2_from_vec4(vec4 v) { return mat2(v.xy, v.zw); }
";

const SCALAR_DOT: &str = "\
float yz_dot_scalar(float a, float b) { return a * b; }
";

const SCALAR_NORMALIZE: &str = "\
float yz_normalize_scalar(float x) { return x / abs(x); }
";

const SCALAR_FACEFORWARD: &str = "\
float yz_faceforward_scalar(float n, float i, float nref) { return nref * i < 0.0 ? n : -n; }
";

const SCALAR_REFLECT: &str = "\
float yz_reflect_scalar(float i, float n) { return i - 2.0 * n * i * n; }
";

const SCALAR_REFRACT: &str = "\
float yz_refract_scalar(float i, float n, float eta) { float d = n * i; float k = 1.0 - eta * eta * (1.0 - d * d); return k < 0.0 ? 0.0 : eta * i - (eta * d + sqrt(k)) * n; }
";

/// A user function parameter. `sampler` is set when naga must receive the
/// separate texture and sampler instead of a combined `sampler2D`.
struct SamplerSig {
  /// Name, kind, and array length of each sampler parameter.
  params: Vec<Option<(String, SamplerKind, Option<u32>)>>,
}

struct ParsedFn {
  name: String,
  name_at: usize,
  paren_end: usize,
  params: Vec<ParsedParam>,
}

struct ParsedParam {
  start: usize,
  end: usize,
  name: String,
  sampler: Option<SamplerKind>,
  /// Length of a sampler array parameter.
  count: Option<u32>,
}

#[derive(Clone)]
struct StructParam {
  name: String,
  type_name: String,
  count: u32,
  array: bool,
  sampler_only: bool,
}

#[derive(Clone)]
struct ExtraSampler {
  from: usize,
  struct_param: String,
  element: u32,
  field: String,
  field_element: u32,
  field_array: bool,
  struct_array: bool,
  kind: SamplerKind,
  glsl_param: String,
  /// The struct has no data fields, so this sampler replaces that parameter.
  inline: bool,
}

#[derive(Clone)]
struct FnLift {
  arity: usize,
  params: Vec<StructParam>,
  extras: Vec<ExtraSampler>,
}

struct FieldUse {
  end: usize,
  element: u32,
  field: String,
  field_element: u32,
}

enum Bracket {
  None,
  Index(u32, usize),
  Dynamic(usize),
}

fn lifted_sampler_param(
  param: &str,
  array: bool,
  element: u32,
  field: &str,
  field_array: bool,
  field_element: u32,
) -> String {
  let mut name = format!("yz_{param}");
  if array {
    name.push('_');
    name.push_str(&element.to_string());
  }
  name.push('_');
  // A nested field is a path: `a.t` is `a_ft`, and `a[1].t` is `a_e1_ft`.
  for part in field.chars() {
    match part {
      '.' => name.push_str("_f"),
      '[' => name.push_str("_e"),
      ']' => {}
      other => name.push(other),
    }
  }
  if field_array {
    name.push('_');
    name.push_str(&field_element.to_string());
  }
  name
}

fn push_comma(out: &mut Vec<Tok>) {
  out.push(Tok::Sym(','));
  out.push(Tok::Space(" ".to_string()));
}

fn push_sampler_param(out: &mut Vec<Tok>, kind: SamplerKind, name: &str) {
  out.push(Tok::Ident(kind.ctor_name().to_string()));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Ident(name.to_string()));
}

fn struct_fields<'a>(plan: &'a Plan, type_name: &str) -> &'a [StructSampler] {
  plan
    .structs
    .iter()
    .find(|def| def.name == type_name)
    .map(|def| def.samplers.as_slice())
    .unwrap_or(&[])
}

fn param_type_at(tokens: &[Tok], param: &ParsedParam) -> Option<usize> {
  let mut at = next_significant(tokens, param.start)?;
  while at < param.end {
    let Tok::Ident(word) = &tokens[at] else {
      return None;
    };
    if !field_qualifier(word) {
      return Some(at);
    }
    at = next_significant(tokens, at + 1)?;
  }
  None
}

fn param_as_struct(
  tokens: &[Tok],
  param: &ParsedParam,
  plan: &Plan,
) -> Result<Option<StructParam>, String> {
  let Some(type_at) = param_type_at(tokens, param) else {
    return Ok(None);
  };
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return Ok(None);
  };
  let Some(def) = plan.structs.iter().find(|def| def.name == *type_name) else {
    return Ok(None);
  };
  if def.samplers.is_empty() {
    return Ok(None);
  }
  let Some(name_at) = next_significant(tokens, type_at + 1) else {
    return Ok(None);
  };
  if name_at >= param.end {
    return Ok(None);
  }
  let mut count = 1u32;
  let mut array = false;
  if let Some(bracket) = next_significant(tokens, name_at + 1)
    && bracket < param.end
    && matches!(tokens[bracket], Tok::Sym('['))
  {
    array = true;
    let number = next_significant(tokens, bracket + 1)
      .filter(|at| *at < param.end)
      .ok_or_else(|| "struct array length must be an integer".to_string())?;
    let Tok::Num(text) = &tokens[number] else {
      return Err("struct array length must be an integer".to_string());
    };
    count = int_literal(text)
      .ok_or_else(|| "struct array length must be an integer".to_string())?;
    if count == 0 {
      return Err("struct array length must be an integer".to_string());
    }
  }
  Ok(Some(StructParam {
    name: param.name.clone(),
    type_name: type_name.clone(),
    count,
    array,
    sampler_only: def.sampler_only,
  }))
}

fn extras_for(
  index: usize,
  param: &StructParam,
  fields: &[StructSampler],
) -> Vec<ExtraSampler> {
  let elements = if param.array { param.count } else { 1 };
  let mut extras = Vec::new();
  for element in 0..elements {
    for field in fields {
      let field_elems = if field.array { field.count } else { 1 };
      for field_element in 0..field_elems {
        extras.push(ExtraSampler {
          from: index,
          struct_param: param.name.clone(),
          element,
          field: field.name.clone(),
          field_element,
          field_array: field.array,
          struct_array: param.array,
          kind: field.kind,
          glsl_param: lifted_sampler_param(
            &param.name,
            param.array,
            element,
            &field.name,
            field.array,
            field_element,
          ),
          inline: param.sampler_only,
        });
      }
    }
  }
  extras
}

fn struct_sampler_signatures(
  tokens: &[Tok],
  plan: &Plan,
) -> Result<HashMap<String, FnLift>, String> {
  let mut sigs = HashMap::new();
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if cond_live(&conds)
      && depth == 0
      && let Some(head) = parse_function_at(tokens, index)?
    {
      let mut params = Vec::new();
      let mut extras = Vec::new();
      for (param_index, param) in head.params.iter().enumerate() {
        let Some(info) = param_as_struct(tokens, param, plan)? else {
          continue;
        };
        let fields = struct_fields(plan, &info.type_name);
        extras.extend(extras_for(param_index, &info, fields));
        params.push(info);
      }
      if !extras.is_empty() {
        sigs.insert(
          head.name.clone(),
          FnLift {
            arity: head.params.len(),
            params,
            extras,
          },
        );
      }
    }
    if cond_live(&conds) {
      match &tokens[index] {
        Tok::Sym('{') => depth += 1,
        Tok::Sym('}') => depth -= 1,
        _ => {}
      }
    }
    index += 1;
  }
  Ok(sigs)
}

fn emit_lifted_signature(
  out: &mut Vec<Tok>,
  tokens: &[Tok],
  at: usize,
  head: &ParsedFn,
  sig: &FnLift,
) {
  out.extend(tokens[at..=head.name_at].iter().cloned());
  out.push(Tok::Sym('('));
  let mut wrote = false;
  for (index, param) in head.params.iter().enumerate() {
    let inline = sig
      .extras
      .iter()
      .filter(|extra| extra.from == index && extra.inline)
      .collect::<Vec<_>>();
    if !inline.is_empty() {
      for extra in inline {
        if wrote {
          push_comma(out);
        }
        wrote = true;
        push_sampler_param(out, extra.kind, &extra.glsl_param);
      }
      continue;
    }
    if wrote {
      push_comma(out);
    }
    wrote = true;
    out.extend(tokens[param.start..param.end].iter().cloned());
  }
  for extra in sig.extras.iter().filter(|extra| !extra.inline) {
    if wrote {
      push_comma(out);
    }
    wrote = true;
    push_sampler_param(out, extra.kind, &extra.glsl_param);
  }
  out.push(Tok::Sym(')'));
}

fn sampler_ref_tokens(
  base: &str,
  field_array: bool,
  field_element: u32,
) -> Vec<Tok> {
  let mut out = vec![Tok::Ident(base.to_string())];
  if field_array {
    out.push(Tok::Sym('['));
    out.push(Tok::Num(field_element.to_string()));
    out.push(Tok::Sym(']'));
  }
  out
}

fn lifted_argument(
  arg: &[Tok],
  extra: &ExtraSampler,
  plan: &Plan,
  caller: Option<&FnLift>,
) -> Result<Vec<Tok>, String> {
  // `u`, a parameter, or a path of constant elements and fields of a
  // uniform: `u[1]`, `u.a`, or `u[0].a[1]`.
  let arg = strip_wrapping_parens(arg);
  let error = || STRUCT_SAMPLER_ARG.to_string();
  let name_at = next_significant(arg, 0).ok_or_else(error)?;
  let Tok::Ident(name) = &arg[name_at] else {
    return Err(error());
  };
  let mut path = name.clone();
  let mut cursor = name_at + 1;
  while let Some(at) = next_significant(arg, cursor) {
    match &arg[at] {
      Tok::Sym('[') => {
        let close = matching_bracket(arg, at).ok_or_else(error)?;
        let value = const_int_expr(&arg[at + 1..close], &HashMap::new())
          .ok_or_else(|| "sampler array index must be constant".to_string())?;
        path.push_str(&format!("[{value}]"));
        cursor = close + 1;
      }
      Tok::Sym('.') => {
        let field_at = next_significant(arg, at + 1).ok_or_else(error)?;
        let Tok::Ident(field) = &arg[field_at] else {
          return Err(error());
        };
        path.push('.');
        path.push_str(field);
        cursor = field_at + 1;
      }
      _ => return Err(error()),
    }
  }
  if let Some(caller) = caller
    && let Some(param) = caller.params.iter().find(|param| param.name == *name)
  {
    // A parameter of the caller, or a path into one: the caller already
    // takes each sampler it holds.
    let mut rest = &path[name.len()..];
    let mut indexed = None;
    if param.array
      && let Some(open) = rest.strip_prefix('[')
      && let Some(close) = open.find(']')
    {
      indexed = open[..close].parse::<u32>().ok();
      rest = &open[close + 1..];
    }
    let inner = rest.strip_prefix('.').unwrap_or(rest);
    let nested = || {
      if extra.struct_array {
        format!("{inner}[{}].{}", extra.element, extra.field)
      } else {
        format!("{inner}.{}", extra.field)
      }
    };
    let (element, field) = match (indexed, inner.is_empty()) {
      (None, true) => (extra.element, extra.field.clone()),
      (None, false) if !param.array => (0, nested()),
      (Some(element), true) => (element, extra.field.clone()),
      (Some(element), false) => (element, nested()),
      (None, false) => return Err(error()),
    };
    return caller
      .extras
      .iter()
      .find(|item| {
        item.struct_param == param.name
          && item.element == element
          && item.field == field
          && item.field_element == extra.field_element
      })
      .map(|found| vec![Tok::Ident(found.glsl_param.clone())])
      .ok_or_else(error);
  }
  let base = if extra.struct_array {
    format!("{path}[{}].{}", extra.element, extra.field)
  } else {
    format!("{path}.{}", extra.field)
  };
  if !plan.samplers.iter().any(|sampler| sampler.name == base) {
    return Err(STRUCT_SAMPLER_ARG.to_string());
  }
  Ok(sampler_ref_tokens(
    &base,
    extra.field_array,
    extra.field_element,
  ))
}

fn emit_lifted_call(
  tokens: &[Tok],
  fn_at: usize,
  sig: &FnLift,
  plan: &Plan,
  caller: Option<&FnLift>,
) -> Result<(Vec<Tok>, usize), String> {
  let open = next_significant(tokens, fn_at + 1)
    .ok_or_else(|| "expected '('".to_string())?;
  let (args, end) = split_call_args(tokens, open)?;
  if args.len() != sig.arity {
    let name = match &tokens[fn_at] {
      Tok::Ident(name) => name.as_str(),
      _ => "call",
    };
    return Err(format!("function {name} expects {} arguments", sig.arity));
  }
  let mut out = vec![tokens[fn_at].clone(), Tok::Sym('(')];
  let mut wrote = false;
  for (index, arg) in args.iter().enumerate() {
    let inline = sig
      .extras
      .iter()
      .filter(|extra| extra.from == index && extra.inline)
      .collect::<Vec<_>>();
    if !inline.is_empty() {
      for extra in inline {
        if wrote {
          push_comma(&mut out);
        }
        wrote = true;
        out.extend(lifted_argument(arg, extra, plan, caller)?);
      }
      continue;
    }
    if wrote {
      push_comma(&mut out);
    }
    wrote = true;
    out.extend(arg.iter().cloned());
  }
  for extra in sig.extras.iter().filter(|extra| !extra.inline) {
    if wrote {
      push_comma(&mut out);
    }
    wrote = true;
    out.extend(lifted_argument(&args[extra.from], extra, plan, caller)?);
  }
  out.push(Tok::Sym(')'));
  Ok((out, end))
}

fn bracket_at(tokens: &[Tok], at: usize) -> Result<Bracket, String> {
  let Some(open) = next_significant(tokens, at) else {
    return Ok(Bracket::None);
  };
  if !matches!(tokens[open], Tok::Sym('[')) {
    return Ok(Bracket::None);
  }
  let Some(close) = matching_bracket(tokens, open) else {
    return Err("sampler array index must be constant".to_string());
  };
  let mut significant = tokens[open + 1..close]
    .iter()
    .filter(|token| !matches!(token, Tok::Space(_)));
  let Some(Tok::Num(text)) = significant.next() else {
    return Ok(Bracket::Dynamic(close + 1));
  };
  if significant.next().is_some() {
    return Ok(Bracket::Dynamic(close + 1));
  }
  let Some(index) = int_literal(text) else {
    return Ok(Bracket::Dynamic(close + 1));
  };
  Ok(Bracket::Index(index, close + 1))
}

/// The sampler field that `.t`, `.a.t`, or `.a[1].t` at `at` names, and
/// the index of its last name. A nested struct array takes a constant
/// index.
fn sampler_field_at<'a>(
  tokens: &[Tok],
  at: usize,
  fields: &'a [StructSampler],
) -> Option<(usize, &'a StructSampler)> {
  let mut path = String::new();
  let mut cursor = at;
  loop {
    let dot = next_significant(tokens, cursor)?;
    if !matches!(tokens[dot], Tok::Sym('.')) {
      return None;
    }
    let field_at = next_significant(tokens, dot + 1)?;
    let Tok::Ident(name) = &tokens[field_at] else {
      return None;
    };
    if !path.is_empty() {
      path.push('.');
    }
    path.push_str(name);
    if let Some(field) = fields.iter().find(|field| field.name == path) {
      return Some((field_at, field));
    }
    let prefix = format!("{path}.");
    let indexed = format!("{path}[");
    if fields.iter().any(|field| field.name.starts_with(&prefix)) {
      cursor = field_at + 1;
      continue;
    }
    if !fields.iter().any(|field| field.name.starts_with(&indexed)) {
      return None;
    }
    let Ok(Bracket::Index(index, next)) = bracket_at(tokens, field_at + 1)
    else {
      return None;
    };
    path.push_str(&format!("[{index}]"));
    cursor = next;
  }
}

fn sampler_use(
  tokens: &[Tok],
  at: usize,
  array: bool,
  count: u32,
  fields: &[StructSampler],
) -> Result<Option<FieldUse>, String> {
  let mut cursor = at;
  let element = if array {
    match bracket_at(tokens, cursor)? {
      Bracket::None => return Ok(None),
      Bracket::Dynamic(end) => {
        if sampler_field_at(tokens, end, fields).is_some() {
          return Err("sampler array index must be constant".to_string());
        }
        return Ok(None);
      }
      Bracket::Index(index, next) => {
        if sampler_field_at(tokens, next, fields).is_none() {
          return Ok(None);
        }
        if index >= count {
          return Err("sampler array index is out of range".to_string());
        }
        cursor = next;
        index
      }
    }
  } else {
    0
  };
  let Some((field_at, field)) = sampler_field_at(tokens, cursor, fields) else {
    return Ok(None);
  };
  let mut end = field_at + 1;
  let field_element = match bracket_at(tokens, end)? {
    Bracket::None => {
      if field.array {
        return Err("sampler array index must be constant".to_string());
      }
      0
    }
    Bracket::Dynamic(_) => {
      return Err("sampler array index must be constant".to_string());
    }
    Bracket::Index(index, next) => {
      if (field.array && index >= field.count) || (!field.array && index != 0) {
        return Err("sampler array index is out of range".to_string());
      }
      end = next;
      index
    }
  };
  Ok(Some(FieldUse {
    end,
    element,
    field: field.name.clone(),
    field_element,
  }))
}

fn param_sampler_access(
  tokens: &[Tok],
  at: usize,
  param: &StructParam,
  sig: &FnLift,
  plan: &Plan,
) -> Result<Option<(usize, String)>, String> {
  let fields = struct_fields(plan, &param.type_name);
  let Some(use_) =
    sampler_use(tokens, at + 1, param.array, param.count, fields)?
  else {
    return Ok(None);
  };
  let Some(extra) = sig.extras.iter().find(|extra| {
    extra.struct_param == param.name
      && extra.element == use_.element
      && extra.field == use_.field
      && extra.field_element == use_.field_element
  }) else {
    return Ok(None);
  };
  Ok(Some((use_.end, extra.glsl_param.clone())))
}

/// The field path of a sampler of `uniform`: `t`, or `a.t` in a nested
/// struct.
fn field_of_uniform(sampler_name: &str, uniform: &str) -> Option<String> {
  let dotted = format!("{uniform}.");
  if let Some(rest) = sampler_name.strip_prefix(&dotted) {
    return Some(rest.to_string());
  }
  let indexed = format!("{uniform}[");
  let rest = sampler_name.strip_prefix(&indexed)?;
  let end = rest.find(']')?;
  let index = &rest[..end];
  if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
    return None;
  }
  let rest = rest[end + 1..].strip_prefix('.')?;
  Some(rest.to_string())
}

fn fields_for_uniform(plan: &Plan, name: &str) -> Vec<StructSampler> {
  let mut fields: Vec<StructSampler> = Vec::new();
  for sampler in &plan.samplers {
    if sampler.element != 0 {
      continue;
    }
    let Some(field) = field_of_uniform(&sampler.name, name) else {
      continue;
    };
    if fields.iter().any(|existing| existing.name == field) {
      continue;
    }
    fields.push(StructSampler {
      name: field,
      kind: sampler.kind,
      count: sampler.count,
      array: sampler.array,
    });
  }
  fields
}

fn uniform_sampler_access(
  tokens: &[Tok],
  at: usize,
  plan: &Plan,
) -> Result<Option<(usize, Vec<Tok>)>, String> {
  let Tok::Ident(name) = &tokens[at] else {
    return Ok(None);
  };
  let fields = fields_for_uniform(plan, name);
  if fields.is_empty() {
    return Ok(None);
  }
  let array = plan
    .samplers
    .iter()
    .any(|sampler| sampler.name.starts_with(&format!("{name}[")));
  let Some(use_) = sampler_use(tokens, at + 1, array, u32::MAX, &fields)?
  else {
    return Ok(None);
  };
  let base = if array {
    format!("{name}[{}].{}", use_.element, use_.field)
  } else {
    format!("{name}.{}", use_.field)
  };
  let Some(sampler) = plan
    .samplers
    .iter()
    .find(|sampler| sampler.name == base && sampler.element == 0)
  else {
    return Err("sampler array index is out of range".to_string());
  };
  if use_.field_element >= sampler.count {
    return Err("sampler array index is out of range".to_string());
  }
  Ok(Some((
    use_.end,
    sampler_ref_tokens(
      &base,
      sampler.array || sampler.count > 1,
      use_.field_element,
    ),
  )))
}

/// Parameter type names of a function, without qualifiers. An array
/// parameter ends in `[]`.
fn parameter_types(tokens: &[Tok], head: &ParsedFn) -> Vec<String> {
  head
    .params
    .iter()
    .map(|param| {
      let range = &tokens[param.start..param.end.min(tokens.len())];
      let mut type_name = range
        .iter()
        .find_map(|token| match token {
          Tok::Ident(word)
            if !is_precision_word(word)
              && !matches!(word.as_str(), "in" | "out" | "inout" | "const") =>
          {
            Some(word.clone())
          }
          _ => None,
        })
        .unwrap_or_default();
      if range.iter().any(|token| matches!(token, Tok::Sym('['))) {
        type_name.push_str("[]");
      }
      type_name
    })
    .collect()
}

/// The type of an argument that names a variable, an element, or a sampler
/// field of a struct. Other expressions have no type here.
fn argument_type(
  tokens: &[Tok],
  start: usize,
  end: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<String> {
  let first = next_significant(tokens, start).filter(|at| *at < end)?;
  let last = (start..end)
    .rev()
    .find(|at| !matches!(tokens[*at], Tok::Space(_)))?;
  if matches!(tokens[first], Tok::Sym('('))
    && matching_close(tokens, first) == Some(last)
  {
    return argument_type(tokens, first + 1, last, declared, plan);
  }
  let mut type_name = match declared.uses.get(first) {
    Some(Some(found)) => found.type_name.clone(),
    _ => match &tokens[first] {
      Tok::Ident(name) if !prev_is_member(tokens, first) => {
        uniform_type(name, plan)?
      }
      _ => return None,
    },
  };
  let mut at = first + 1;
  loop {
    let Some(next) = next_significant(tokens, at).filter(|at| *at < end) else {
      return Some(type_name);
    };
    match tokens[next] {
      Tok::Sym('[') => at = matching_bracket(tokens, next)? + 1,
      Tok::Sym('.') => {
        let field_at = next_significant(tokens, next + 1)?;
        let Tok::Ident(field) = &tokens[field_at] else {
          return None;
        };
        let def = plan.structs.iter().find(|def| def.name == type_name)?;
        let sampler =
          def.samplers.iter().find(|sampler| sampler.name == *field)?;
        type_name = sampler.kind.ctor_name().to_string();
        at = field_at + 1;
      }
      _ => return None,
    }
  }
}

/// The type of a uniform, which the extracted source no longer declares.
fn uniform_type(name: &str, plan: &Plan) -> Option<String> {
  if let Some(sampler) =
    plan.samplers.iter().find(|sampler| sampler.name == name)
  {
    return Some(sampler.kind.ctor_name().to_string());
  }
  if let Some(member) = plan.members.iter().find(|member| member.name == name) {
    return Some(member.type_name.clone());
  }
  // A struct with only sampler fields stores each field as `name.field`.
  let prefix = format!("{name}.");
  let fields: HashSet<&str> = plan
    .samplers
    .iter()
    .filter_map(|sampler| sampler.name.strip_prefix(&prefix))
    .map(|field| field.split(['[', '.']).next().unwrap_or(field))
    .collect();
  plan
    .structs
    .iter()
    .find(|def| {
      def.sampler_only
        && !fields.is_empty()
        && def.samplers.len() == fields.len()
        && def
          .samplers
          .iter()
          .all(|sampler| fields.contains(sampler.name.as_str()))
    })
    .map(|def| def.name.clone())
}

/// A sampler or a struct that holds one. Those parameters are rewritten.
fn opaque_parameter(type_name: &str, plan: &Plan) -> bool {
  matches!(classify_type(type_name), Some(TypeKind::Sampler(_)))
    || plan
      .structs
      .iter()
      .any(|def| def.name == type_name && !def.samplers.is_empty())
}

/// The sampler rewrites find a function by name. Each overload with a
/// sampler or struct-with-sampler parameter takes its own name, and a call
/// takes the name of the overload its argument types select.
fn rename_sampler_overloads(
  tokens: &[Tok],
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut live = vec![false; tokens.len()];
  let mut heads: HashMap<usize, (String, Vec<String>)> = HashMap::new();
  let mut overloads: HashMap<String, Vec<Vec<String>>> = HashMap::new();
  let mut depth = 0i32;
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    live[index] = true;
    if depth == 0
      && let Some(head) = parse_function_at(tokens, index)?
    {
      let types = parameter_types(tokens, &head);
      let known = overloads.entry(head.name.clone()).or_default();
      if !known.contains(&types) {
        known.push(types.clone());
      }
      heads.insert(head.name_at, (head.name.clone(), types));
      live[index..=head.paren_end].fill(true);
      index = head.paren_end + 1;
      continue;
    }
    match tokens[index] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      _ => {}
    }
    index += 1;
  }
  let mut renamed: HashMap<(String, Vec<String>), String> = HashMap::new();
  for (name, signatures) in &overloads {
    if signatures.len() < 2 {
      continue;
    }
    for (at, types) in signatures.iter().enumerate() {
      if types.iter().any(|ty| opaque_parameter(ty, plan)) {
        renamed
          .insert((name.clone(), types.clone()), format!("yz_ov{at}_{name}"));
      }
    }
  }
  if renamed.is_empty() {
    return Ok(tokens.to_vec());
  }
  let declared = resolve_declarations(tokens, &plan.structs);
  let mut out = tokens.to_vec();
  for (at, token) in tokens.iter().enumerate() {
    let Tok::Ident(name) = token else {
      continue;
    };
    if let Some((head_name, types)) = heads.get(&at) {
      if let Some(new_name) = renamed.get(&(head_name.clone(), types.clone())) {
        out[at] = Tok::Ident(new_name.clone());
      }
      continue;
    }
    let Some(signatures) = overloads.get(name) else {
      continue;
    };
    if !live[at] || signatures.len() < 2 || prev_is_member(tokens, at) {
      continue;
    }
    let Some(open) = next_significant(tokens, at + 1)
      .filter(|open| matches!(tokens[*open], Tok::Sym('(')))
    else {
      continue;
    };
    let (ranges, _) = call_arg_ranges(tokens, open)?;
    let args: Vec<Option<String>> = ranges
      .iter()
      .map(|&(start, end)| argument_type(tokens, start, end, &declared, plan))
      .collect();
    let chosen = signatures.iter().find(|types| {
      types.len() == args.len()
        && types.iter().zip(&args).all(|(param, arg)| {
          if opaque_parameter(param, plan) {
            arg.as_ref().is_some_and(|arg| {
              arg == param
                || classify_type(arg) == classify_type(param)
                  && classify_type(arg).is_some()
            })
          } else {
            !arg.as_ref().is_some_and(|arg| opaque_parameter(arg, plan))
          }
        })
    });
    if let Some(types) = chosen
      && let Some(new_name) = renamed.get(&(name.clone(), types.clone()))
    {
      out[at] = Tok::Ident(new_name.clone());
    }
  }
  Ok(out)
}

const STRUCT_SAMPLER_ARG: &str =
  "a function argument of a struct that contains a sampler must be a uniform";

/// A sampler field is not a member of the emitted struct. A function that
/// takes the struct receives one sampler parameter per element instead.
fn lift_struct_samplers(
  tokens: &[Tok],
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  if plan.structs.iter().all(|def| def.samplers.is_empty()) {
    return Ok(tokens.to_vec());
  }
  let sigs = struct_sampler_signatures(tokens, plan)?;
  let mut out = Vec::new();
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut active: Option<String> = None;
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      out.push(tokens[index].clone());
      index += 1;
      continue;
    }
    let live = cond_live(&conds);
    if live
      && depth == 0
      && let Some(head) = parse_function_at(tokens, index)?
      && let Some(sig) = sigs.get(&head.name)
    {
      emit_lifted_signature(&mut out, tokens, index, &head, sig);
      let body = next_significant(tokens, head.paren_end + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('{')));
      active = body.then(|| head.name.clone());
      index = head.paren_end + 1;
      continue;
    }
    if live
      && let Tok::Ident(name) = &tokens[index]
      && !prev_is_member(tokens, index)
    {
      if let Some(sig) = sigs.get(name).cloned()
        && next_significant(tokens, index + 1)
          .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
      {
        let caller = active
          .as_ref()
          .and_then(|fn_name| sigs.get(fn_name).cloned());
        let (call, next) =
          emit_lifted_call(tokens, index, &sig, plan, caller.as_ref())?;
        out.extend(call);
        index = next;
        continue;
      }
      if let Some(fn_name) = &active
        && let Some(sig) = sigs.get(fn_name)
        && let Some(param) = sig.params.iter().find(|param| param.name == *name)
        && let Some((end, ident)) =
          param_sampler_access(tokens, index, param, sig, plan)?
      {
        out.push(Tok::Ident(ident));
        index = end;
        continue;
      }
      if let Some((end, replacement)) =
        uniform_sampler_access(tokens, index, plan)?
      {
        out.extend(replacement);
        index = end;
        continue;
      }
    }
    if live {
      match &tokens[index] {
        Tok::Sym('{') => depth += 1,
        Tok::Sym('}') => {
          depth -= 1;
          if depth == 0 {
            active = None;
          }
        }
        _ => {}
      }
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  Ok(out)
}

/// naga's desktop parser accepts `sampler2D` only as a constructor. A WebGL
/// function that takes a sampler is rewritten to take the split pair.
fn split_sampler_parameters(
  tokens: &[Tok],
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  let sigs = sampler_signatures(tokens)?;
  if sigs.is_empty() {
    return Ok(tokens.to_vec());
  }
  let mut out = Vec::new();
  let mut locals: HashMap<String, (SamplerKind, Option<u32>)> = HashMap::new();
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let live = cond_live(&conds);
    if live
      && depth == 0
      && let Some(head) = parse_function_at(tokens, i)?
      && sigs.contains_key(&head.name)
    {
      out.extend(tokens[i..=head.name_at].iter().cloned());
      out.push(Tok::Sym('('));
      emit_split_params(&mut out, tokens, &head);
      out.push(Tok::Sym(')'));
      locals = head
        .params
        .iter()
        .filter_map(|param| {
          param
            .sampler
            .map(|kind| (param.name.clone(), (kind, param.count)))
        })
        .collect();
      i = head.paren_end + 1;
      continue;
    }
    if live
      && let Tok::Ident(name) = &tokens[i]
      && next_significant(tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
      && let Some(sig) = sigs.get(name)
    {
      let (call, next) = rewrite_sampler_call(tokens, i, sig, plan, &locals)?;
      out.extend(call);
      i = next;
      continue;
    }
    if live
      && let Tok::Ident(name) = &tokens[i]
      && locals.contains_key(name)
      && !prev_is_member(tokens, i)
    {
      let (kind, count) = locals[name];
      let (stem, next) = match count {
        Some(count) => {
          let element = constant_sampler_index(tokens, i, count)?;
          (format!("{name}_{}", element.0), element.1)
        }
        None => (name.clone(), i + 1),
      };
      out.push(Tok::Ident(kind.ctor_name().to_string()));
      out.push(Tok::Sym('('));
      out.push(Tok::Ident(format!("{stem}_yz_tex")));
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Ident(format!("{stem}_yz_samp")));
      out.push(Tok::Sym(')'));
      i = next;
      continue;
    }
    if live {
      match &tokens[i] {
        Tok::Sym('{') => depth += 1,
        Tok::Sym('}') => {
          depth -= 1;
          if depth == 0 {
            locals.clear();
          }
        }
        _ => {}
      }
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  Ok(out)
}

fn sampler_signatures(
  tokens: &[Tok],
) -> Result<HashMap<String, SamplerSig>, String> {
  let mut sigs = HashMap::new();
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
      i += 1;
      continue;
    }
    if cond_live(&conds)
      && depth == 0
      && let Some(head) = parse_function_at(tokens, i)?
      && head.params.iter().any(|param| param.sampler.is_some())
    {
      sigs.insert(
        head.name.clone(),
        SamplerSig {
          params: head
            .params
            .iter()
            .map(|param| {
              param
                .sampler
                .map(|kind| (param.name.clone(), kind, param.count))
            })
            .collect(),
        },
      );
    }
    if cond_live(&conds) {
      match &tokens[i] {
        Tok::Sym('{') => depth += 1,
        Tok::Sym('}') => depth -= 1,
        _ => {}
      }
    }
    i += 1;
  }
  Ok(sigs)
}

fn parse_function_at(
  tokens: &[Tok],
  at: usize,
) -> Result<Option<ParsedFn>, String> {
  let Tok::Ident(type_name) = &tokens[at] else {
    return Ok(None);
  };
  if classify_type(type_name).is_none() && type_name != "void" {
    return Ok(None);
  }
  let Some(name_at) = next_significant(tokens, at + 1) else {
    return Ok(None);
  };
  let Tok::Ident(name) = &tokens[name_at] else {
    return Ok(None);
  };
  if classify_type(name).is_some() {
    return Ok(None);
  }
  let Some(paren_at) = next_significant(tokens, name_at + 1) else {
    return Ok(None);
  };
  if !matches!(tokens[paren_at], Tok::Sym('(')) {
    return Ok(None);
  }
  let mut params = Vec::new();
  let mut cursor = paren_at + 1;
  loop {
    let Some(next) = next_significant(tokens, cursor) else {
      return Err("unbalanced function parameters".to_string());
    };
    if matches!(tokens[next], Tok::Sym(')')) {
      return Ok(Some(ParsedFn {
        name: name.clone(),
        name_at,
        paren_end: next,
        params,
      }));
    }
    if let Tok::Ident(word) = &tokens[next]
      && word == "void"
      && next_significant(tokens, next + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym(')')))
    {
      let paren_end = next_significant(tokens, next + 1).unwrap();
      return Ok(Some(ParsedFn {
        name: name.clone(),
        name_at,
        paren_end,
        params,
      }));
    }
    let start = next;
    let mut type_at = next;
    while let Tok::Ident(word) = &tokens[type_at]
      && matches!(
        word.as_str(),
        "in" | "out" | "inout" | "const" | "highp" | "mediump" | "lowp"
      )
    {
      let Some(step) = next_significant(tokens, type_at + 1) else {
        return Err("expected a parameter type".to_string());
      };
      type_at = step;
    }
    let Tok::Ident(param_type) = &tokens[type_at] else {
      return Err("expected a parameter type".to_string());
    };
    let sampler = match classify_type(param_type) {
      Some(TypeKind::Sampler(kind)) => Some(kind),
      _ => None,
    };
    let Some(after_type) = next_significant(tokens, type_at + 1) else {
      return Err("expected a parameter name".to_string());
    };
    // A prototype may omit the name (`void f(S);`). A sampler parameter
    // still needs one, because the split names the texture and the sampler.
    let (param_name, mut end) = match &tokens[after_type] {
      Tok::Ident(param_name) => (param_name.clone(), after_type + 1),
      Tok::Sym(',') | Tok::Sym(')') if sampler.is_none() => {
        (String::new(), type_at + 1)
      }
      _ => return Err("expected a parameter name".to_string()),
    };
    let mut count = None;
    if let Some(bracket) = next_significant(tokens, end)
      && matches!(tokens[bracket], Tok::Sym('['))
    {
      count =
        next_significant(tokens, bracket + 1).and_then(|at| {
          match &tokens[at] {
            Tok::Num(text) => int_literal(text).filter(|count| *count > 0),
            _ => None,
          }
        });
      if sampler.is_some() && count.is_none() {
        return Err("sampler array length must be an integer".to_string());
      }
      let mut brackets = 0i32;
      let mut closed = None;
      for (index, token) in tokens.iter().enumerate().skip(bracket) {
        match token {
          Tok::Sym('[') => brackets += 1,
          Tok::Sym(']') => {
            brackets -= 1;
            if brackets == 0 {
              closed = Some(index + 1);
              break;
            }
          }
          _ => {}
        }
      }
      end = closed.ok_or_else(|| "unbalanced parameter array".to_string())?;
    }
    let Some(sep) = next_significant(tokens, end) else {
      return Err("unbalanced function parameters".to_string());
    };
    params.push(ParsedParam {
      start,
      end,
      name: param_name,
      sampler,
      count: count.filter(|_| sampler.is_some()),
    });
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(')') => {
        // The omission is only legal on a prototype. A definition is
        // `void f(int) {`, and that still needs the name.
        if params.iter().any(|param| param.name.is_empty())
          && next_significant(tokens, sep + 1)
            .is_some_and(|at| matches!(tokens[at], Tok::Sym('{')))
        {
          return Err(
            "a function definition needs a parameter name".to_string(),
          );
        }
        return Ok(Some(ParsedFn {
          name: name.clone(),
          name_at,
          paren_end: sep,
          params,
        }));
      }
      _ => return Err("expected ',' or ')' after a parameter".to_string()),
    }
  }
}

/// The constant element of `name[i]` in a sampler array parameter, and
/// the token after `]`.
fn constant_sampler_index(
  tokens: &[Tok],
  name_at: usize,
  count: u32,
) -> Result<(u32, usize), String> {
  let error = || "sampler array index must be constant".to_string();
  let open = next_significant(tokens, name_at + 1)
    .filter(|at| matches!(tokens[*at], Tok::Sym('[')))
    .ok_or_else(error)?;
  let close = matching_bracket(tokens, open).ok_or_else(error)?;
  let value = const_int_expr(&tokens[open + 1..close], &HashMap::new())
    .ok_or_else(error)?;
  let element = u32::try_from(value)
    .ok()
    .filter(|element| *element < count)
    .ok_or_else(|| "sampler array index is out of range".to_string())?;
  Ok((element, close + 1))
}

fn emit_split_params(out: &mut Vec<Tok>, tokens: &[Tok], head: &ParsedFn) {
  for (index, param) in head.params.iter().enumerate() {
    if index > 0 {
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
    }
    if let Some(kind) = param.sampler {
      let stems: Vec<String> = match param.count {
        Some(count) => (0..count)
          .map(|at| format!("{}_{at}", param.name))
          .collect(),
        None => vec![param.name.clone()],
      };
      for (at, stem) in stems.iter().enumerate() {
        if at > 0 {
          out.push(Tok::Sym(','));
          out.push(Tok::Space(" ".to_string()));
        }
        out.push(Tok::Ident(kind.image_type_name().to_string()));
        out.push(Tok::Space(" ".to_string()));
        out.push(Tok::Ident(format!("{stem}_yz_tex")));
        out.push(Tok::Sym(','));
        out.push(Tok::Space(" ".to_string()));
        out.push(Tok::Ident(kind.sampler_type_name().to_string()));
        out.push(Tok::Space(" ".to_string()));
        out.push(Tok::Ident(format!("{stem}_yz_samp")));
      }
    } else {
      out.extend(tokens[param.start..param.end].iter().cloned());
    }
  }
}

fn rewrite_sampler_call(
  tokens: &[Tok],
  fn_at: usize,
  sig: &SamplerSig,
  plan: &Plan,
  locals: &HashMap<String, (SamplerKind, Option<u32>)>,
) -> Result<(Vec<Tok>, usize), String> {
  let open = next_significant(tokens, fn_at + 1)
    .ok_or_else(|| "expected '('".to_string())?;
  let args = split_call_args(tokens, open)?;
  if args.0.len() != sig.params.len() {
    return Err(format!(
      "function {} expects {} arguments",
      match &tokens[fn_at] {
        Tok::Ident(name) => name.as_str(),
        _ => "call",
      },
      sig.params.len()
    ));
  }
  let mut out = vec![tokens[fn_at].clone(), Tok::Sym('(')];
  let mut wrote = false;
  for (arg, param) in args.0.iter().zip(&sig.params) {
    if wrote {
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
    }
    wrote = true;
    if let Some((_, _, Some(count))) = param {
      out.extend(split_sampler_array(arg, *count, plan, locals)?);
    } else if param.is_some() {
      out.extend(split_sampler_expr(arg, plan, locals)?);
    } else {
      out.extend(arg.iter().cloned());
    }
  }
  out.push(Tok::Sym(')'));
  Ok((out, args.1))
}

fn split_call_args(
  tokens: &[Tok],
  open: usize,
) -> Result<(Vec<Vec<Tok>>, usize), String> {
  let mut args = Vec::new();
  let mut current = Vec::new();
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym('(') => {
        depth += 1;
        current.push(token.clone());
      }
      Tok::Sym(')') if depth == 0 => {
        if current.iter().any(|token| !matches!(token, Tok::Space(_))) {
          args.push(current);
        }
        return Ok((args, index + 1));
      }
      Tok::Sym(')') => {
        depth -= 1;
        current.push(token.clone());
      }
      Tok::Sym(',') if depth == 0 => {
        args.push(std::mem::take(&mut current));
      }
      _ => current.push(token.clone()),
    }
  }
  Err("unbalanced function call".to_string())
}

/// A whole sampler array passed to an array parameter: each element's pair.
fn split_sampler_array(
  arg: &[Tok],
  count: u32,
  plan: &Plan,
  locals: &HashMap<String, (SamplerKind, Option<u32>)>,
) -> Result<Vec<Tok>, String> {
  let error =
    || "a sampler array argument must be a uniform or a parameter".to_string();
  let arg = strip_wrapping_parens(arg);
  let name = whole_ident(arg).ok_or_else(error)?;
  let mut stems = Vec::new();
  if let Some((_, Some(length))) = locals.get(name) {
    if *length != count {
      return Err(error());
    }
    stems.extend((0..count).map(|at| format!("{name}_{at}")));
  } else {
    let elements: Vec<&SamplerUniform> = plan
      .samplers
      .iter()
      .filter(|sampler| sampler.name == name && sampler.array)
      .collect();
    if elements.len() != count as usize {
      return Err(error());
    }
    stems.extend(elements.iter().map(|sampler| sampler.stem.clone()));
  }
  let mut out = Vec::new();
  for (at, stem) in stems.iter().enumerate() {
    if at > 0 {
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
    }
    out.extend(sampler_pair(stem));
  }
  Ok(out)
}

fn split_sampler_expr(
  arg: &[Tok],
  plan: &Plan,
  locals: &HashMap<String, (SamplerKind, Option<u32>)>,
) -> Result<Vec<Tok>, String> {
  let arg = strip_wrapping_parens(arg);
  let significant = arg
    .iter()
    .filter(|token| !matches!(token, Tok::Space(_)))
    .collect::<Vec<_>>();
  if let Some(Tok::Ident(name)) = significant.first().map(|token| &**token)
    && significant.len() == 1
    && matches!(locals.get(name), Some((_, None)))
  {
    return Ok(sampler_pair(name));
  }
  if let Some(name_at) = next_significant(arg, 0)
    && let Tok::Ident(name) = &arg[name_at]
    && let Some((_, Some(count))) = locals.get(name)
  {
    let (element, end) = constant_sampler_index(arg, name_at, *count)?;
    if next_significant(arg, end).is_none() {
      return Ok(sampler_pair(&format!("{name}_{element}")));
    }
  }
  if let Some(sampler) = sampler_from_arg(arg, plan)? {
    let (tex_name, samp_name) = sampler_stems(sampler);
    return Ok(vec![
      Tok::Ident(tex_name),
      Tok::Sym(','),
      Tok::Space(" ".to_string()),
      Tok::Ident(samp_name),
    ]);
  }
  Err("a sampler argument must be a uniform or a sampler parameter".to_string())
}

fn sampler_pair(name: &str) -> Vec<Tok> {
  vec![
    Tok::Ident(format!("{name}_yz_tex")),
    Tok::Sym(','),
    Tok::Space(" ".to_string()),
    Tok::Ident(format!("{name}_yz_samp")),
  ]
}

fn prev_is_member(tokens: &[Tok], index: usize) -> bool {
  prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
}

enum TextureKind {
  Plain(&'static str),
  /// ES 1.00 vertex-shader lod. A fragment shader uses the EXT names.
  VertexLod(&'static str),
  /// `EXT_shader_texture_lod` fragment functions.
  FragmentLod(&'static str),
  /// GLSL ES 3.00 names.
  Essl3(&'static str),
}

fn texture_kind(name: &str) -> Option<TextureKind> {
  Some(match name {
    "texture2D" | "textureCube" | "texture3D" | "texture" => {
      TextureKind::Plain("texture")
    }
    "texture2DProj" | "textureCubeProj" | "textureProj" => {
      TextureKind::Plain("textureProj")
    }
    "texture2DLod" | "textureCubeLod" => TextureKind::VertexLod("textureLod"),
    "texture2DProjLod" => TextureKind::VertexLod("textureProjLod"),
    "texture2DLodEXT" | "textureCubeLodEXT" => {
      TextureKind::FragmentLod("textureLod")
    }
    "texture2DProjLodEXT" => TextureKind::FragmentLod("textureProjLod"),
    "texture2DGradEXT" | "textureCubeGradEXT" => {
      TextureKind::FragmentLod("textureGrad")
    }
    "texture2DProjGradEXT" => TextureKind::FragmentLod("textureProjGrad"),
    "textureLod" => TextureKind::Essl3("textureLod"),
    "textureProjLod" => TextureKind::Essl3("textureProjLod"),
    "textureGrad" => TextureKind::Essl3("textureGrad"),
    "textureProjGrad" => TextureKind::Essl3("textureProjGrad"),
    "textureOffset" => TextureKind::Essl3("textureOffset"),
    "textureProjOffset" => TextureKind::Essl3("textureProjOffset"),
    "textureLodOffset" => TextureKind::Essl3("textureLodOffset"),
    "textureProjLodOffset" => TextureKind::Essl3("textureProjLodOffset"),
    "textureGradOffset" => TextureKind::Essl3("textureGradOffset"),
    "textureProjGradOffset" => TextureKind::Essl3("textureProjGradOffset"),
    "texelFetch" => TextureKind::Essl3("texelFetch"),
    "texelFetchOffset" => TextureKind::Essl3("texelFetchOffset"),
    "textureSize" => TextureKind::Essl3("textureSize"),
    _ => return None,
  })
}

/// Whether the language declares this texture function. GLSL ES 1.00 names
/// the sampler type in the function, and GLSL ES 3.00 does not. A shader
/// may define a function with the other language's name.
fn texture_builtin_in(name: &str, essl3: bool) -> bool {
  let essl1 =
    name.contains("2D") || name.contains("3D") || name.contains("Cube");
  essl1 != essl3
}

fn allowed_texture(
  name: &str,
  kind: TextureKind,
  stage: Stage,
  language: Language,
) -> Result<&'static str, String> {
  match kind {
    TextureKind::Plain(function) => Ok(function),
    TextureKind::VertexLod(function) if stage == Stage::Vertex => Ok(function),
    TextureKind::VertexLod(_) => {
      Err(format!("{name} is not available in a fragment shader"))
    }
    TextureKind::FragmentLod(function)
      if stage == Stage::Fragment && language.texture_lod =>
    {
      Ok(function)
    }
    TextureKind::FragmentLod(_) => {
      Err(format!("{name} requires EXT_shader_texture_lod"))
    }
    TextureKind::Essl3(function) if language.essl3 => Ok(function),
    TextureKind::Essl3(_) => Err(format!("{name} requires GLSL ES 3.00")),
  }
}

fn classify_type(name: &str) -> Option<TypeKind> {
  Some(match name {
    "float" => TypeKind::Scalar(Scalar::Float),
    "int" => TypeKind::Scalar(Scalar::Int),
    "uint" => TypeKind::Scalar(Scalar::Uint),
    "bool" => TypeKind::Scalar(Scalar::Bool),
    "vec2" => TypeKind::Vector {
      scalar: Scalar::Float,
      size: 2,
    },
    "vec3" => TypeKind::Vector {
      scalar: Scalar::Float,
      size: 3,
    },
    "vec4" => TypeKind::Vector {
      scalar: Scalar::Float,
      size: 4,
    },
    "ivec2" => TypeKind::Vector {
      scalar: Scalar::Int,
      size: 2,
    },
    "ivec3" => TypeKind::Vector {
      scalar: Scalar::Int,
      size: 3,
    },
    "ivec4" => TypeKind::Vector {
      scalar: Scalar::Int,
      size: 4,
    },
    "uvec2" => TypeKind::Vector {
      scalar: Scalar::Uint,
      size: 2,
    },
    "uvec3" => TypeKind::Vector {
      scalar: Scalar::Uint,
      size: 3,
    },
    "uvec4" => TypeKind::Vector {
      scalar: Scalar::Uint,
      size: 4,
    },
    "bvec2" => TypeKind::Vector {
      scalar: Scalar::Bool,
      size: 2,
    },
    "bvec3" => TypeKind::Vector {
      scalar: Scalar::Bool,
      size: 3,
    },
    "bvec4" => TypeKind::Vector {
      scalar: Scalar::Bool,
      size: 4,
    },
    "mat2" | "mat2x2" => TypeKind::Matrix {
      columns: 2,
      rows: 2,
    },
    "mat3" | "mat3x3" => TypeKind::Matrix {
      columns: 3,
      rows: 3,
    },
    "mat4" | "mat4x4" => TypeKind::Matrix {
      columns: 4,
      rows: 4,
    },
    "mat2x3" => TypeKind::Matrix {
      columns: 2,
      rows: 3,
    },
    "mat2x4" => TypeKind::Matrix {
      columns: 2,
      rows: 4,
    },
    "mat3x2" => TypeKind::Matrix {
      columns: 3,
      rows: 2,
    },
    "mat3x4" => TypeKind::Matrix {
      columns: 3,
      rows: 4,
    },
    "mat4x2" => TypeKind::Matrix {
      columns: 4,
      rows: 2,
    },
    "mat4x3" => TypeKind::Matrix {
      columns: 4,
      rows: 3,
    },
    "sampler2D" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D2, SamplerClass::Float))
    }
    "samplerCube" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::Cube, SamplerClass::Float))
    }
    "sampler3D" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D3, SamplerClass::Float))
    }
    "sampler2DArray" => TypeKind::Sampler(SamplerKind::new(
      SamplerDim::D2Array,
      SamplerClass::Float,
    )),
    "sampler2DShadow" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D2, SamplerClass::Shadow))
    }
    "samplerCubeShadow" => TypeKind::Sampler(SamplerKind::new(
      SamplerDim::Cube,
      SamplerClass::Shadow,
    )),
    "sampler2DArrayShadow" => TypeKind::Sampler(SamplerKind::new(
      SamplerDim::D2Array,
      SamplerClass::Shadow,
    )),
    "isampler2D" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D2, SamplerClass::Int))
    }
    "isamplerCube" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::Cube, SamplerClass::Int))
    }
    "isampler3D" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D3, SamplerClass::Int))
    }
    "isampler2DArray" => TypeKind::Sampler(SamplerKind::new(
      SamplerDim::D2Array,
      SamplerClass::Int,
    )),
    "usampler2D" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D2, SamplerClass::Uint))
    }
    "usamplerCube" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::Cube, SamplerClass::Uint))
    }
    "usampler3D" => {
      TypeKind::Sampler(SamplerKind::new(SamplerDim::D3, SamplerClass::Uint))
    }
    "usampler2DArray" => TypeKind::Sampler(SamplerKind::new(
      SamplerDim::D2Array,
      SamplerClass::Uint,
    )),
    _ => return None,
  })
}

/// A `#define`. `params` is `None` for an object-like macro. A function-like
/// macro has no space between the name and `(`.
#[derive(Clone)]
struct MacroDef {
  params: Option<Vec<String>>,
  body: String,
}

struct CondFrame {
  parent_live: bool,
  taken: bool,
  unknown: bool,
  seen: bool,
}

fn cond_live(frames: &[CondFrame]) -> bool {
  frames.iter().all(|frame| frame.taken)
}

/// A known-false frame already excluded this branch. An unknown condition
/// is left for naga, which still honors a `#error` in that arm.
fn cond_skipped(frames: &[CondFrame]) -> bool {
  let mut unknown = false;
  for frame in frames {
    if unknown || frame.unknown {
      unknown = true;
      continue;
    }
    if !frame.taken {
      return true;
    }
  }
  false
}

/// `{` `}` `(` `)` in a branch the preprocessor will delete do not change
/// the live nesting. Three.js writes both signatures of one function:
/// `#ifdef` / `void name(...) {` / `#else` / `void name(...) {` / `#endif`.
fn count_live_group(
  token: &Tok,
  frames: &[CondFrame],
  depth: &mut i32,
  parens: &mut i32,
) {
  if !cond_live(frames) {
    return;
  }
  match token {
    Tok::Sym('{') => *depth += 1,
    Tok::Sym('}') => *depth -= 1,
    Tok::Sym('(') => *parens += 1,
    Tok::Sym(')') => *parens -= 1,
    _ => {}
  }
}

fn push_cond(frames: &mut Vec<CondFrame>, decision: Option<bool>) {
  let parent_live = cond_live(frames);
  let (taken, unknown) = if !parent_live {
    (false, false)
  } else {
    match decision {
      Some(true) => (true, false),
      Some(false) => (false, false),
      None => (false, true),
    }
  };
  frames.push(CondFrame {
    parent_live,
    taken,
    unknown,
    seen: taken,
  });
}

fn apply_directive(
  line: &str,
  macros: &mut HashMap<String, MacroDef>,
  frames: &mut Vec<CondFrame>,
) -> Result<(), String> {
  let Some(name) = directive_name(line) else {
    return Ok(());
  };
  let body = directive_body(line).unwrap_or("");
  match name {
    "define" if cond_live(frames) => {
      if let Some((macro_name, def)) = parse_define(body) {
        macros.insert(macro_name, def);
      }
    }
    "undef" if cond_live(frames) => {
      if let Some(macro_name) = first_ident(body) {
        macros.remove(macro_name);
      }
    }
    "ifdef" => {
      let macro_name = first_ident(body)
        .ok_or_else(|| "expected a name after #ifdef".to_string())?;
      push_cond(frames, Some(macros.contains_key(macro_name)));
    }
    "ifndef" => {
      let macro_name = first_ident(body)
        .ok_or_else(|| "expected a name after #ifndef".to_string())?;
      push_cond(frames, Some(!macros.contains_key(macro_name)));
    }
    "if" => {
      // A skipped group is not evaluated. GLSL ES rejects an undefined
      // name only in a condition that is actually tested.
      if cond_live(frames) {
        match condition_value(body, macros)? {
          Some(value) => push_cond(frames, Some(value != 0)),
          None => push_cond(frames, None),
        }
      } else {
        push_cond(frames, Some(false));
      }
    }
    "elif" => {
      let frame = frames
        .last_mut()
        .ok_or_else(|| "unbalanced #elif".to_string())?;
      if frame.unknown || !frame.parent_live || frame.seen {
        frame.taken = false;
      } else {
        match condition_value(body, macros)? {
          Some(value) if value != 0 => {
            frame.taken = true;
            frame.seen = true;
          }
          Some(_) => frame.taken = false,
          None => {
            frame.taken = false;
            frame.unknown = true;
          }
        }
      }
    }
    "else" => {
      let frame = frames
        .last_mut()
        .ok_or_else(|| "unbalanced #else".to_string())?;
      if frame.unknown || !frame.parent_live || frame.seen {
        frame.taken = false;
      } else {
        frame.taken = true;
        frame.seen = true;
      }
    }
    "endif" => {
      frames
        .pop()
        .ok_or_else(|| "unbalanced #endif".to_string())?;
    }
    _ => {}
  }
  Ok(())
}

fn parse_define(body: &str) -> Option<(String, MacroDef)> {
  let name = first_ident(body)?;
  let rest = &body[name.len()..];
  // A space before `(` is an object-like macro whose body starts with `(`.
  if rest.starts_with('(') {
    let close = rest.find(')')?;
    let params = parse_params(&rest[1..close])?;
    return Some((
      name.to_string(),
      MacroDef {
        params: Some(params),
        body: rest[close + 1..].trim().to_string(),
      },
    ));
  }
  Some((
    name.to_string(),
    MacroDef {
      params: None,
      body: rest.trim().to_string(),
    },
  ))
}

fn parse_params(text: &str) -> Option<Vec<String>> {
  let text = text.trim();
  if text.is_empty() {
    return Some(Vec::new());
  }
  let mut params = Vec::new();
  for piece in text.split(',') {
    let piece = piece.trim();
    if first_ident(piece) != Some(piece) {
      return None;
    }
    params.push(piece.to_string());
  }
  Some(params)
}

fn object_macro(body: &str) -> MacroDef {
  MacroDef {
    params: None,
    body: body.to_string(),
  }
}

/// Desktop GLSL does not define these. WebGL shaders test them.
fn builtin_macros() -> HashMap<String, MacroDef> {
  let mut macros = HashMap::new();
  macros.insert("GL_ES".to_string(), object_macro("1"));
  macros.insert("GL_FRAGMENT_PRECISION_HIGH".to_string(), object_macro("1"));
  macros
}

/// `GL_EXT_draw_buffers` is 1 for the whole shader when the context has the
/// extension. A later `#define` in the source still replaces it.
fn syntax_macros(draw_buffers: bool) -> HashMap<String, MacroDef> {
  extension_macros(draw_buffers, false, false, false)
}

/// `GL_EXT_draw_buffers`, `GL_OES_standard_derivatives`,
/// `GL_EXT_shader_texture_lod`, and `GL_EXT_frag_depth` are 1 for the whole
/// shader when the context enabled that extension. A later `#define` in the
/// source still replaces any of them.
fn extension_macros(
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> HashMap<String, MacroDef> {
  let mut macros = builtin_macros();
  if draw_buffers {
    macros.insert("GL_EXT_draw_buffers".to_string(), object_macro("1"));
  }
  if derivatives {
    macros.insert("GL_OES_standard_derivatives".to_string(), object_macro("1"));
  }
  if texture_lod {
    macros.insert("GL_EXT_shader_texture_lod".to_string(), object_macro("1"));
  }
  if frag_depth {
    macros.insert("GL_EXT_frag_depth".to_string(), object_macro("1"));
  }
  macros
}

fn first_ident(text: &str) -> Option<&str> {
  let text = text.trim();
  let mut chars = text.chars();
  let first = chars.next()?;
  if first != '_' && !first.is_ascii_alphabetic() {
    return None;
  }
  let mut end = first.len_utf8();
  for c in chars {
    if c == '_' || c.is_ascii_alphanumeric() {
      end += c.len_utf8();
    } else {
      break;
    }
  }
  Some(&text[..end])
}

/// Evaluates a `#if` or `#elif` condition. `defined` is read first, then the
/// rest is macro-expanded and evaluated with the GLSL ES preprocessor
/// operators. A skipped operand of `&&` or `||` is not evaluated, so an
/// undefined name or a division by zero there is not an error. Every
/// malformed condition is an error. `Ok(None)` is not returned.
fn condition_value(
  src: &str,
  macros: &HashMap<String, MacroDef>,
) -> Result<Option<i64>, String> {
  let tokens = replace_defined(tokenize(src)?, macros)?;
  let (expanded, _) = expand_token_list(&tokens, macros, &mut Vec::new(), &[])?;
  let expanded = replace_defined(expanded, macros)?;
  let terms = pp_terms(&expanded)?;
  if terms.is_empty() {
    return Err("#if needs an expression".to_string());
  }
  let mut pp = Pp {
    terms: &terms,
    at: 0,
    depth: 0,
  };
  let value = pp.binary(0, true)?;
  if pp.at != terms.len() {
    return Err("unexpected token in #if".to_string());
  }
  Ok(Some(value))
}

fn eval_pp(src: &str, macros: &HashMap<String, MacroDef>) -> Option<i64> {
  condition_value(src, macros).ok().flatten()
}

/// `defined NAME` and `defined ( NAME )` become `1` or `0`.
fn replace_defined(
  tokens: Vec<Tok>,
  macros: &HashMap<String, MacroDef>,
) -> Result<Vec<Tok>, String> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if !matches!(&tokens[index], Tok::Ident(name) if name == "defined") {
      out.push(tokens[index].clone());
      index += 1;
      continue;
    }
    let missing = || "expected a name after defined".to_string();
    let mut at = next_significant(&tokens, index + 1).ok_or_else(missing)?;
    let paren = matches!(tokens[at], Tok::Sym('('));
    if paren {
      at = next_significant(&tokens, at + 1).ok_or_else(missing)?;
    }
    let Tok::Ident(name) = &tokens[at] else {
      return Err(missing());
    };
    let value = macros.contains_key(name);
    if paren {
      at = next_significant(&tokens, at + 1)
        .filter(|&close| matches!(tokens[close], Tok::Sym(')')))
        .ok_or_else(|| "expected ')' after defined".to_string())?;
    }
    out.push(Tok::Num(if value { "1" } else { "0" }.to_string()));
    index = at + 1;
  }
  Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
enum PpTerm {
  Num(i64),
  Name(String),
  Op(&'static str),
}

const PP_OPERATORS: [&str; 19] = [
  "||", "&&", "==", "!=", "<=", ">=", "<<", ">>", "(", ")", "!", "~", "-", "+",
  "*", "/", "%", "<", ">",
];

fn pp_terms(tokens: &[Tok]) -> Result<Vec<PpTerm>, String> {
  let mut terms = Vec::new();
  let mut index = 0;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Space(_) | Tok::Line(_) => {}
      Tok::Num(text) => terms.push(PpTerm::Num(pp_integer(text)?)),
      Tok::Ident(name) => terms.push(PpTerm::Name(name.clone())),
      Tok::Sym(first) => {
        let pair = match tokens.get(index + 1) {
          Some(Tok::Sym(second)) => {
            let pair: String = [*first, *second].iter().collect();
            PP_OPERATORS.iter().find(|op| **op == pair).copied()
          }
          _ => None,
        };
        if let Some(op) = pair {
          terms.push(PpTerm::Op(op));
          index += 2;
          continue;
        }
        let single = first.to_string();
        let op = PP_OPERATORS
          .iter()
          .chain(["&", "^", "|"].iter())
          .find(|op| **op == single)
          .copied()
          .ok_or_else(|| format!("'{first}' is not an operator in #if"))?;
        terms.push(PpTerm::Op(op));
      }
    }
    index += 1;
  }
  Ok(terms)
}

/// A decimal, octal, or hexadecimal integer.
fn pp_integer(text: &str) -> Result<i64, String> {
  let invalid = || format!("{text} is not an integer in #if");
  let (digits, radix) = if let Some(hex) =
    text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
  {
    (hex, 16)
  } else if text.len() > 1 && text.starts_with('0') {
    (&text[1..], 8)
  } else {
    (text, 10)
  };
  if digits.is_empty() {
    return Err(invalid());
  }
  u64::from_str_radix(digits, radix)
    .map(|value| value as i64)
    .map_err(|_| invalid())
}

struct Pp<'a> {
  terms: &'a [PpTerm],
  at: usize,
  depth: usize,
}

impl Pp<'_> {
  fn peek_op(&self) -> Option<&'static str> {
    match self.terms.get(self.at) {
      Some(PpTerm::Op(op)) => Some(op),
      _ => None,
    }
  }

  fn binding(op: &str) -> Option<u8> {
    Some(match op {
      "||" => 1,
      "&&" => 2,
      "|" => 3,
      "^" => 4,
      "&" => 5,
      "==" | "!=" => 6,
      "<" | ">" | "<=" | ">=" => 7,
      "<<" | ">>" => 8,
      "+" | "-" => 9,
      "*" | "/" | "%" => 10,
      _ => return None,
    })
  }

  /// Operators that bind tighter than `min`, left to right. `live` is false
  /// in an operand that `&&` or `||` skips.
  fn binary(&mut self, min: u8, live: bool) -> Result<i64, String> {
    let mut left = self.unary(live)?;
    while let Some(op) = self.peek_op() {
      let Some(power) = Self::binding(op) else {
        break;
      };
      if power <= min {
        break;
      }
      self.at += 1;
      let right_live = match op {
        "||" => live && left == 0,
        "&&" => live && left != 0,
        _ => live,
      };
      let right = self.binary(power, right_live)?;
      left = match op {
        "||" => i64::from(left != 0 || right != 0),
        "&&" => i64::from(left != 0 && right != 0),
        "|" => left | right,
        "^" => left ^ right,
        "&" => left & right,
        "==" => i64::from(left == right),
        "!=" => i64::from(left != right),
        "<" => i64::from(left < right),
        ">" => i64::from(left > right),
        "<=" => i64::from(left <= right),
        ">=" => i64::from(left >= right),
        "<<" => left.wrapping_shl(right as u32),
        ">>" => left.wrapping_shr(right as u32),
        "+" => left.wrapping_add(right),
        "-" => left.wrapping_sub(right),
        "*" => left.wrapping_mul(right),
        "/" | "%" if right == 0 => {
          if live {
            return Err("division by zero in #if".to_string());
          }
          0
        }
        "/" => left.wrapping_div(right),
        _ => left.wrapping_rem(right),
      };
    }
    Ok(left)
  }

  fn unary(&mut self, live: bool) -> Result<i64, String> {
    self.depth += 1;
    if self.depth > MAX_NESTING {
      return Err(format!("#if nests more than {MAX_NESTING} levels deep"));
    }
    let value = self.operand(live);
    self.depth -= 1;
    value
  }

  fn operand(&mut self, live: bool) -> Result<i64, String> {
    let term = self
      .terms
      .get(self.at)
      .cloned()
      .ok_or_else(|| "#if ends before an operand".to_string())?;
    self.at += 1;
    match term {
      PpTerm::Num(value) => Ok(value),
      PpTerm::Name(name) => {
        // Desktop GLSL replaces the name with 0. GLSL ES does not.
        if live {
          Err(format!("an undefined macro {name} in #if"))
        } else {
          Ok(0)
        }
      }
      PpTerm::Op("(") => {
        let value = self.binary(0, live)?;
        if self.peek_op() != Some(")") {
          return Err("expected ')' in #if".to_string());
        }
        self.at += 1;
        Ok(value)
      }
      PpTerm::Op("!") => Ok(i64::from(self.unary(live)? == 0)),
      PpTerm::Op("~") => Ok(!self.unary(live)?),
      PpTerm::Op("-") => Ok(self.unary(live)?.wrapping_neg()),
      PpTerm::Op("+") => self.unary(live),
      PpTerm::Op(op) => Err(format!("unexpected '{op}' in #if")),
    }
  }
}

/// This pass expands every macro and decides every condition. naga runs its
/// preprocessor again on the output, so a `#define` or `#undef` would expand
/// a name a second time, or rewrite generated code. Those lines become
/// comments. A condition becomes `#if 0` or `#if 1`, because naga defines
/// neither `GL_ES` nor the user's macros, and its `__VERSION__` is 450. The
/// original text stays in a line comment.
fn resolve_directive_line(text: &str, frames: &[CondFrame]) -> String {
  let taken = || u8::from(frames.last().is_some_and(|frame| frame.taken));
  match directive_name(text) {
    Some("define" | "undef") => format!("// {text}"),
    Some("if" | "ifdef" | "ifndef") => format!("#if {} // {text}", taken()),
    Some("elif") => format!("#elif {} // {text}", taken()),
    _ => text.to_string(),
  }
}

const CHARSET_ERROR: &str =
  "a dollar sign or a double quote is outside the GLSL ES character set";

fn conditional_directive(line: &str) -> bool {
  matches!(
    directive_name(line),
    Some("if" | "ifdef" | "ifndef" | "elif" | "else" | "endif")
  )
}

/// `$` and `"` are outside the GLSL ES set once a branch is excluded.
/// A `//` comment or a `/* */` comment on that directive may contain either.
fn directive_has_forbidden_char(line: &str) -> bool {
  let chars: Vec<char> = line.chars().collect();
  let mut index = 0;
  while index < chars.len() {
    if chars[index] == '/' && chars.get(index + 1) == Some(&'/') {
      return false;
    }
    if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
      index += 2;
      while index + 1 < chars.len()
        && !(chars[index] == '*' && chars[index + 1] == '/')
      {
        index += 1;
      }
      index = (index + 2).min(chars.len());
      continue;
    }
    if chars[index] == '"' || chars[index] == '$' {
      return true;
    }
    index += 1;
  }
  false
}

/// A taken arm is checked, and so is `#elif`, `#else`, or `#endif` of a
/// group that is still open. A nested directive inside a known-false arm
/// is not checked.
fn charset_examined(line: &str, frames: &[CondFrame]) -> bool {
  if cond_live(frames) {
    return true;
  }
  if !matches!(directive_name(line), Some("elif" | "else" | "endif")) {
    return false;
  }
  frames
    .last()
    .is_some_and(|frame| frame.parent_live && !frame.unknown)
}

/// The original directive can contain `$` or `"`. The replacement keeps
/// the group balanced and stays excluded.
fn excluded_conditional(line: &str) -> String {
  match directive_name(line) {
    Some("endif") => "#endif".to_string(),
    Some("else") => "#else".to_string(),
    Some("elif") => "#elif 0".to_string(),
    _ => "#if 0".to_string(),
  }
}

fn expand_macros(
  tokens: Vec<Tok>,
  version: u32,
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> Result<Vec<Tok>, String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  // `strip` removes `#version` before the second expansion. The number is
  // the language version, not the desktop `#version 450` prefix.
  macros.insert(
    "__VERSION__".to_string(),
    object_macro(&version.to_string()),
  );
  let mut conds = Vec::new();
  let mut out = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      // `$` and `"` are checked after a known-false arm is excluded.
      // `#error` in that arm is ignored. The same line is rejected once
      // the branch is known live. Other tokens in the arm stay, and an
      // unknown condition is left in place.
      let skipped = cond_skipped(&conds);
      if charset_examined(text, &conds) {
        if directive_name(text) == Some("error") {
          return Err(text.clone());
        }
        if directive_has_forbidden_char(text) {
          return Err(CHARSET_ERROR.to_string());
        }
      }
      let structural = conditional_directive(text);
      let forbidden = directive_has_forbidden_char(text);
      apply_directive(text, &mut macros, &mut conds)?;
      let rewritten = if skipped && structural && forbidden {
        excluded_conditional(text)
      } else {
        resolve_directive_line(text, &conds)
      };
      let drop_line = skipped
        && !structural
        && (forbidden || directive_name(text) == Some("error"));
      if !drop_line {
        out.push(Tok::Line(rewritten));
      }
      i += 1;
      continue;
    }
    if !cond_live(&conds) {
      // A known-false arm keeps its text. `$` and `"` would be read
      // before that arm is deleted, so those two characters are omitted.
      if !(cond_skipped(&conds) && matches!(tokens[i], Tok::Sym('$' | '"'))) {
        out.push(tokens[i].clone());
      }
      i += 1;
      continue;
    }
    if matches!(tokens[i], Tok::Sym('$' | '"')) {
      return Err(CHARSET_ERROR.to_string());
    }
    if matches!(&tokens[i], Tok::Ident(_))
      && let Some((expanded, next, _)) =
        expand_ident_at(&tokens, i, &macros, &mut Vec::new(), &[])?
    {
      out.extend(expanded);
      i = next;
      continue;
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  Ok(out)
}

fn expand_ident_at(
  tokens: &[Tok],
  index: usize,
  macros: &HashMap<String, MacroDef>,
  disabled: &mut Vec<String>,
  tail: &[Tok],
) -> Result<Option<(Vec<Tok>, usize, usize)>, String> {
  let Tok::Ident(name) = &tokens[index] else {
    return Ok(None);
  };
  if disabled.iter().any(|item| item == name) || disabled.len() > 32 {
    return Ok(None);
  }
  let Some(def) = macros.get(name) else {
    return Ok(None);
  };
  let params = def.params.clone();
  let body = def.body.clone();
  match params {
    None => {
      let body = tokenize(&body)?;
      disabled.push(name.clone());
      // The replacement is rescanned with the tokens that follow the name.
      // A function-like call that starts in the replacement can end there.
      let (expanded, after_used, tail_used) =
        expand_with_tail(&body, macros, disabled, &tokens[index + 1..], tail)?;
      disabled.pop();
      Ok(Some((
        space_if_empty(expanded),
        index + 1 + after_used,
        tail_used,
      )))
    }
    Some(params) => {
      let Some((arg_tokens, end, tail_used)) =
        macro_invocation(tokens, index, tail)?
      else {
        return Ok(None);
      };
      let mut args = split_macro_args(&arg_tokens);
      // `name()` with one parameter is one empty argument.
      if args.is_empty() && !params.is_empty() {
        args.push(Vec::new());
      }
      if args.len() != params.len() {
        return Err(format!("macro {name} expects {} arguments", params.len()));
      }
      let mut expanded_args = Vec::new();
      for arg in args {
        let (expanded, _) = expand_token_list(&arg, macros, disabled, &[])?;
        expanded_args.push(expanded);
      }
      let substituted =
        substitute_params(&tokenize(&body)?, &params, &expanded_args);
      disabled.push(name.clone());
      let after = if tail_used == 0 { &tokens[end..] } else { &[] };
      let rescan_tail = if tail_used == 0 {
        tail
      } else {
        &tail[tail_used..]
      };
      let (expanded, after_used, more_tail) =
        expand_with_tail(&substituted, macros, disabled, after, rescan_tail)?;
      disabled.pop();
      let total_tail = if tail_used == 0 {
        more_tail
      } else {
        tail_used + more_tail
      };
      Ok(Some((
        space_if_empty(expanded),
        end + after_used,
        total_tail,
      )))
    }
  }
}

/// Expand `body`, reading `after` and then `tail` only to finish a call that
/// started in `body`. Returns the expansion, how much of `after` was read,
/// and how much of `tail` was read.
fn expand_with_tail(
  body: &[Tok],
  macros: &HashMap<String, MacroDef>,
  disabled: &mut Vec<String>,
  after: &[Tok],
  tail: &[Tok],
) -> Result<(Vec<Tok>, usize, usize), String> {
  if tail.is_empty() {
    let (expanded, consumed) =
      expand_token_list(body, macros, disabled, after)?;
    return Ok((expanded, consumed, 0));
  }
  if after.is_empty() {
    let (expanded, consumed) = expand_token_list(body, macros, disabled, tail)?;
    return Ok((expanded, 0, consumed));
  }
  let mut joined = Vec::with_capacity(after.len() + tail.len());
  joined.extend_from_slice(after);
  joined.extend_from_slice(tail);
  let (expanded, consumed) =
    expand_token_list(body, macros, disabled, &joined)?;
  if consumed <= after.len() {
    Ok((expanded, consumed, 0))
  } else {
    Ok((expanded, after.len(), consumed - after.len()))
  }
}

/// Arguments of a function-like invocation, the next index in `tokens`, and
/// how many `tail` tokens the invocation reads. `None` is a name with no `(`.
fn macro_invocation(
  tokens: &[Tok],
  fn_at: usize,
  tail: &[Tok],
) -> Result<Option<(Vec<Tok>, usize, usize)>, String> {
  let mut depth = 0i32;
  let mut args = Vec::new();
  let mut saw_open = false;
  let mut index = fn_at + 1;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Space(_) => {
        if saw_open {
          args.push(tokens[index].clone());
        }
        index += 1;
      }
      Tok::Sym('(') if !saw_open => {
        saw_open = true;
        index += 1;
      }
      Tok::Sym('(') => {
        depth += 1;
        args.push(tokens[index].clone());
        index += 1;
      }
      Tok::Sym(')') if saw_open && depth == 0 => {
        return Ok(Some((args, index + 1, 0)));
      }
      Tok::Sym(')') if saw_open => {
        depth -= 1;
        args.push(tokens[index].clone());
        index += 1;
      }
      _ if !saw_open => return Ok(None),
      _ => {
        args.push(tokens[index].clone());
        index += 1;
      }
    }
  }
  let mut tail_at = 0;
  if !saw_open {
    while tail_at < tail.len() {
      match &tail[tail_at] {
        Tok::Space(_) => tail_at += 1,
        Tok::Sym('(') => {
          saw_open = true;
          tail_at += 1;
          break;
        }
        _ => return Ok(None),
      }
    }
    if !saw_open {
      return Ok(None);
    }
  }
  while tail_at < tail.len() {
    match &tail[tail_at] {
      Tok::Sym('(') => {
        depth += 1;
        args.push(tail[tail_at].clone());
      }
      Tok::Sym(')') if depth == 0 => {
        return Ok(Some((args, tokens.len(), tail_at + 1)));
      }
      _ => args.push(tail[tail_at].clone()),
    }
    if matches!(tail[tail_at], Tok::Sym(')') if depth > 0) {
      depth -= 1;
    }
    tail_at += 1;
  }
  Err("unbalanced '('".to_string())
}

/// An empty replacement is one space. Emitting nothing glues the tokens on
/// either side, so `+` around an empty macro becomes `++`.
fn space_if_empty(expanded: Vec<Tok>) -> Vec<Tok> {
  if expanded.is_empty() {
    vec![Tok::Space(" ".to_string())]
  } else {
    expanded
  }
}

fn expand_token_list(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
  disabled: &mut Vec<String>,
  tail: &[Tok],
) -> Result<(Vec<Tok>, usize), String> {
  let mut out = Vec::new();
  let mut index = 0;
  let mut used = 0;
  while index < tokens.len() {
    if matches!(&tokens[index], Tok::Ident(_))
      && let Some((expanded, next, tail_used)) =
        expand_ident_at(tokens, index, macros, disabled, &tail[used..])?
    {
      out.extend(expanded);
      index = next;
      used += tail_used;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  Ok((out, used))
}

fn split_macro_args(tokens: &[Tok]) -> Vec<Vec<Tok>> {
  // `F( )` passes no argument, as `F()` does.
  if tokens.iter().all(|token| matches!(token, Tok::Space(_))) {
    return Vec::new();
  }
  let mut args = Vec::new();
  let mut current = Vec::new();
  let mut depth = 0i32;
  for token in tokens {
    match token {
      Tok::Sym('(' | '[' | '{') => {
        depth += 1;
        current.push(token.clone());
      }
      Tok::Sym(')' | ']' | '}') => {
        depth -= 1;
        current.push(token.clone());
      }
      Tok::Sym(',') if depth == 0 => args.push(std::mem::take(&mut current)),
      _ => current.push(token.clone()),
    }
  }
  args.push(current);
  args
}

fn substitute_params(
  body: &[Tok],
  params: &[String],
  args: &[Vec<Tok>],
) -> Vec<Tok> {
  let mut out = Vec::new();
  for token in body {
    let Tok::Ident(name) = token else {
      out.push(token.clone());
      continue;
    };
    if let Some(index) = params.iter().position(|param| param == name) {
      out.extend(args[index].iter().cloned());
    } else {
      out.push(token.clone());
    }
  }
  out
}

/// A GLSL ES 3.00 sampler other than `sampler2D` and `samplerCube` has no
/// default precision. The declaration needs `lowp`, `mediump`, or `highp`,
/// or a `precision` statement for that type that is still in scope.
fn reject_defaultless_samplers(
  tokens: &[Tok],
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> Result<(), String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  let mut conds = Vec::new();
  let mut scopes = vec![HashSet::new()];
  for (index, token) in tokens.iter().enumerate() {
    if let Tok::Line(text) = token {
      apply_directive(text, &mut macros, &mut conds)?;
      continue;
    }
    if !cond_live(&conds) {
      continue;
    }
    match token {
      Tok::Sym('{') => scopes.push(HashSet::new()),
      Tok::Sym('}') => {
        if scopes.len() > 1 {
          scopes.pop();
        }
      }
      Tok::Ident(name) if name == "precision" => {
        note_sampler_precision(tokens, index, &mut scopes);
      }
      Tok::Ident(name)
        if sampler_needs_precision(name)
          && unqualified_sampler_declaration(tokens, index, name, &scopes) =>
      {
        return Err(format!("{name} requires a precision qualifier"));
      }
      _ => {}
    }
  }
  Ok(())
}

fn sampler_needs_precision(name: &str) -> bool {
  matches!(
    name,
    "sampler3D"
      | "samplerCubeShadow"
      | "sampler2DShadow"
      | "sampler2DArray"
      | "sampler2DArrayShadow"
      | "isampler2D"
      | "isampler3D"
      | "isamplerCube"
      | "isampler2DArray"
      | "usampler2D"
      | "usampler3D"
      | "usamplerCube"
      | "usampler2DArray"
  )
}

fn note_sampler_precision(
  tokens: &[Tok],
  at: usize,
  scopes: &mut [HashSet<String>],
) {
  let Some(qual_at) = next_significant(tokens, at + 1) else {
    return;
  };
  let Tok::Ident(qual) = &tokens[qual_at] else {
    return;
  };
  if !matches!(qual.as_str(), "lowp" | "mediump" | "highp") {
    return;
  }
  let Some(type_at) = next_significant(tokens, qual_at + 1) else {
    return;
  };
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return;
  };
  if sampler_needs_precision(type_name)
    && let Some(scope) = scopes.last_mut()
  {
    scope.insert(type_name.clone());
  }
}

fn unqualified_sampler_declaration(
  tokens: &[Tok],
  index: usize,
  name: &str,
  scopes: &[HashSet<String>],
) -> bool {
  if scopes.iter().any(|scope| scope.contains(name)) {
    return false;
  }
  let Some(next) = next_significant(tokens, index + 1) else {
    return false;
  };
  if !matches!(tokens[next], Tok::Ident(_)) {
    return false;
  }
  !declaration_has_precision(tokens, index)
}

fn declaration_has_precision(tokens: &[Tok], type_at: usize) -> bool {
  let mut cursor = type_at;
  loop {
    let Some(prev) = prev_significant(tokens, cursor) else {
      return false;
    };
    match &tokens[prev] {
      Tok::Ident(name)
        if matches!(name.as_str(), "lowp" | "mediump" | "highp") =>
      {
        return true;
      }
      Tok::Ident(name) if is_decl_qualifier(name) => cursor = prev,
      Tok::Sym(')') => {
        let Some(open) = matching_open(tokens, prev) else {
          return false;
        };
        let Some(layout_at) = prev_significant(tokens, open) else {
          return false;
        };
        let Tok::Ident(name) = &tokens[layout_at] else {
          return false;
        };
        if name != "layout" {
          return false;
        }
        cursor = layout_at;
      }
      _ => return false,
    }
  }
}

fn is_decl_qualifier(name: &str) -> bool {
  matches!(
    name,
    "const"
      | "in"
      | "out"
      | "inout"
      | "uniform"
      | "attribute"
      | "varying"
      | "centroid"
      | "sample"
      | "flat"
      | "smooth"
      | "invariant"
      | "precise"
  )
}

/// GLSL ES 1.00 and 3.00 allow `precision <qual> int`, `float`, or a sampler.
/// A vector, a matrix, `uint`, `void`, or a boolean is not that type.
/// Desktop GLSL accepts the statement and the qualifier, and `strip` drops both.
fn reject_illegal_precision(
  tokens: &[Tok],
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
  fragment: bool,
) -> Result<(), String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  let mut conds = Vec::new();
  // A fragment shader has no default precision for float. A vertex shader
  // does, so the same declaration is legal there.
  let mut float_precision = vec![false];
  for (index, token) in tokens.iter().enumerate() {
    if let Tok::Line(text) = token {
      apply_directive(text, &mut macros, &mut conds)?;
      continue;
    }
    if !cond_live(&conds) {
      continue;
    }
    if fragment {
      match token {
        Tok::Sym('{') => {
          float_precision
            .push(float_precision.last().copied().unwrap_or(false));
          continue;
        }
        Tok::Sym('}') => {
          if float_precision.len() > 1 {
            float_precision.pop();
          }
          continue;
        }
        _ => {}
      }
    }
    let Tok::Ident(name) = token else {
      continue;
    };
    if name == "precision" {
      reject_precision_statement(tokens, index)?;
      if fragment
        && precision_statement_type(tokens, index) == Some("float")
        && let Some(slot) = float_precision.last_mut()
      {
        *slot = true;
      }
      continue;
    }
    if fragment
      && floating_type(name)
      && declared_without_precision(tokens, index)
      && !float_precision.last().copied().unwrap_or(false)
    {
      return Err("a fragment float declaration needs a precision".to_string());
    }
    if matches!(name.as_str(), "lowp" | "mediump" | "highp")
      && let Some(next) = next_significant(tokens, index + 1)
      && let Tok::Ident(type_name) = &tokens[next]
      && boolean_type(type_name)
    {
      return Err("a boolean cannot have a precision qualifier".to_string());
    }
  }
  Ok(())
}

fn floating_type(name: &str) -> bool {
  matches!(
    classify_type(name),
    Some(TypeKind::Scalar(Scalar::Float) | TypeKind::Matrix { .. })
      | Some(TypeKind::Vector {
        scalar: Scalar::Float,
        ..
      })
  )
}

/// A float type followed by a name or an array is a declaration. A call
/// is a constructor. A precision qualifier on the declaration is enough.
fn declared_without_precision(tokens: &[Tok], index: usize) -> bool {
  let Some(next) = next_significant(tokens, index + 1) else {
    return false;
  };
  if matches!(tokens.get(next), Some(Tok::Sym('(') | Tok::Sym(';'))) {
    return false;
  }
  if let Some(prev) = prev_significant(tokens, index)
    && let Tok::Ident(word) = &tokens[prev]
    && matches!(word.as_str(), "lowp" | "mediump" | "highp")
  {
    return false;
  }
  true
}

fn precision_statement_type(tokens: &[Tok], at: usize) -> Option<&str> {
  let qual_at = next_significant(tokens, at + 1)?;
  let type_at = next_significant(tokens, qual_at + 1)?;
  let Tok::Ident(name) = &tokens[type_at] else {
    return None;
  };
  Some(name)
}

fn reject_precision_statement(tokens: &[Tok], at: usize) -> Result<(), String> {
  let message = "a default precision applies to int, float, or a sampler";
  let Some(qual_at) = next_significant(tokens, at + 1) else {
    return Err(message.to_string());
  };
  let Tok::Ident(qual) = &tokens[qual_at] else {
    return Err(message.to_string());
  };
  if !matches!(qual.as_str(), "lowp" | "mediump" | "highp") {
    return Err(message.to_string());
  }
  let Some(type_at) = next_significant(tokens, qual_at + 1) else {
    return Err(message.to_string());
  };
  let Tok::Ident(name) = &tokens[type_at] else {
    return Err(message.to_string());
  };
  if default_precision_type(name) {
    Ok(())
  } else {
    Err(message.to_string())
  }
}

fn default_precision_type(name: &str) -> bool {
  matches!(name, "int" | "float")
    || matches!(classify_type(name), Some(TypeKind::Sampler(_)))
}

fn boolean_type(name: &str) -> bool {
  matches!(
    classify_type(name),
    Some(
      TypeKind::Scalar(Scalar::Bool)
        | TypeKind::Vector {
          scalar: Scalar::Bool,
          ..
        }
    )
  )
}

/// Appendix A of GLSL ES 1.00 does not require `while` or `do-while`. WebGL
/// rejects both so a shader stays portable. A `for` condition has to be a
/// constant expression. GLSL ES 3.00 has none of these limits.
fn reject_essl1_loops(
  tokens: &[Tok],
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> Result<(), String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  let mut conds = Vec::new();
  let mut scopes = vec![HashSet::new()];
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    match &tokens[index] {
      Tok::Sym('{') => {
        scopes.push(HashSet::new());
        index += 1;
      }
      Tok::Sym('}') => {
        if scopes.len() > 1 {
          scopes.pop();
        }
        index += 1;
      }
      Tok::Ident(name) if name == "while" || name == "do" => {
        return Err("GLSL ES 1.00 has no while or do-while loop".to_string());
      }
      Tok::Ident(name) if name == "const" => {
        index = note_const_variable(tokens, index, &mut scopes);
      }
      Tok::Ident(name) if name == "for" => {
        for_condition_is_constant(tokens, index, &scopes)?;
        index += 1;
      }
      _ => index += 1,
    }
  }
  Ok(())
}

/// Records `const int name = <constant>`. A const parameter has no
/// initializer, and its value is not a constant expression.
fn note_const_variable(
  tokens: &[Tok],
  const_at: usize,
  scopes: &mut [HashSet<String>],
) -> usize {
  let Some(mut cursor) = next_significant(tokens, const_at + 1) else {
    return const_at + 1;
  };
  if let Tok::Ident(word) = &tokens[cursor]
    && matches!(word.as_str(), "highp" | "mediump" | "lowp")
  {
    let Some(next) = next_significant(tokens, cursor + 1) else {
      return const_at + 1;
    };
    cursor = next;
  }
  if !matches!(tokens.get(cursor), Some(Tok::Ident(_))) {
    return const_at + 1;
  }
  let Some(name_at) = next_significant(tokens, cursor + 1) else {
    return const_at + 1;
  };
  let Tok::Ident(name) = &tokens[name_at] else {
    return const_at + 1;
  };
  let Some(eq) = next_significant(tokens, name_at + 1) else {
    return const_at + 1;
  };
  if !matches!(tokens[eq], Tok::Sym('=')) {
    return const_at + 1;
  }
  let end = initializer_end(tokens, eq + 1);
  if expression_is_constant(tokens, eq + 1, end, scopes)
    && let Some(scope) = scopes.last_mut()
  {
    scope.insert(name.clone());
  }
  if matches!(tokens.get(end), Some(Tok::Sym(';'))) {
    end + 1
  } else {
    end
  }
}

fn expression_is_constant(
  tokens: &[Tok],
  start: usize,
  end: usize,
  scopes: &[HashSet<String>],
) -> bool {
  for token in &tokens[start..end] {
    let Tok::Ident(name) = token else {
      continue;
    };
    if classify_type(name).is_some()
      || name == "true"
      || name == "false"
      || name.starts_with("gl_Max")
      || scopes.iter().any(|scope| scope.contains(name))
    {
      continue;
    }
    return false;
  }
  true
}

fn for_condition_is_constant(
  tokens: &[Tok],
  for_at: usize,
  scopes: &[HashSet<String>],
) -> Result<(), String> {
  let Some(paren) = next_significant(tokens, for_at + 1) else {
    return Ok(());
  };
  if !matches!(tokens[paren], Tok::Sym('(')) {
    return Ok(());
  }
  let Some(close) = closing_delimiter(tokens, paren, '(', ')') else {
    return Ok(());
  };
  let mut semis = Vec::new();
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().take(close).skip(paren + 1) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(';') if depth == 0 => semis.push(index),
      _ => {}
    }
  }
  if semis.len() != 2 {
    return Ok(());
  }
  let mut indexes = HashSet::new();
  for token in &tokens[paren + 1..semis[0]] {
    if let Tok::Ident(name) = token {
      indexes.insert(name.clone());
    }
  }
  for token in &tokens[semis[0] + 1..semis[1]] {
    let Tok::Ident(name) = token else {
      continue;
    };
    if indexes.contains(name)
      || classify_type(name).is_some()
      || name == "true"
      || name == "false"
      || name.starts_with("gl_Max")
      || scopes.iter().any(|scope| scope.contains(name))
    {
      continue;
    }
    return Err(
      "a for-loop condition must be a constant expression".to_string(),
    );
  }
  Ok(())
}

/// GLSL ES 1.00 allows `in` and `out` on a parameter. A global variable uses
/// `attribute` or `varying`. Desktop GLSL accepts the GLSL ES 3.00 form.
fn reject_essl1_global_io(
  tokens: &[Tok],
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> Result<(), String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  for token in tokens {
    if let Tok::Line(text) = token {
      apply_directive(text, &mut macros, &mut conds)?;
      continue;
    }
    if !cond_live(&conds) {
      continue;
    }
    match token {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Sym('(') => parens += 1,
      Tok::Sym(')') => parens -= 1,
      Tok::Ident(name)
        if depth == 0 && parens == 0 && (name == "in" || name == "out") =>
      {
        return Err(
          "GLSL ES 1.00 has no global in or out qualifier".to_string(),
        );
      }
      _ => {}
    }
  }
  Ok(())
}

/// Precision of one uniform after default precision and explicit qualifiers.
/// `strip` deletes both, so the link comparison has to remember them here.
#[derive(Clone, Debug, PartialEq, Eq)]
enum UniformPrecision {
  /// A bool, or a member that has no precision.
  Absent,
  Value(QualPrecision),
  /// Members in declaration order. A struct variable takes this signature.
  Struct(Vec<(String, UniformPrecision)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QualPrecision {
  Low,
  Medium,
  High,
}

#[derive(Clone)]
struct PrecisionScope {
  float: Option<QualPrecision>,
  int: Option<QualPrecision>,
  samplers: HashMap<String, QualPrecision>,
}

/// GLSL ES defaults. A fragment shader has no default float precision, and
/// its default int precision is mediump. A vertex shader defaults both to
/// highp. `sampler2D` and `samplerCube` are lowp in either stage.
fn precision_scope(fragment: bool) -> PrecisionScope {
  let mut samplers = HashMap::new();
  samplers.insert("sampler2D".to_string(), QualPrecision::Low);
  samplers.insert("samplerCube".to_string(), QualPrecision::Low);
  if fragment {
    PrecisionScope {
      float: None,
      int: Some(QualPrecision::Medium),
      samplers,
    }
  } else {
    PrecisionScope {
      float: Some(QualPrecision::High),
      int: Some(QualPrecision::High),
      samplers,
    }
  }
}

fn precision_word(name: &str) -> Option<QualPrecision> {
  match name {
    "lowp" => Some(QualPrecision::Low),
    "mediump" => Some(QualPrecision::Medium),
    "highp" => Some(QualPrecision::High),
    _ => None,
  }
}

fn uniform_precisions(
  tokens: &[Tok],
  fragment: bool,
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> Result<HashMap<String, UniformPrecision>, String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  let mut conds = Vec::new();
  let mut scopes = vec![precision_scope(fragment)];
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut structs: HashMap<String, Option<UniformPrecision>> = HashMap::new();
  let mut precisions = HashMap::new();
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    match &tokens[index] {
      Tok::Sym('{') => {
        if let Some(scope) = scopes.last().cloned() {
          scopes.push(scope);
        }
        depth += 1;
        index += 1;
      }
      Tok::Sym('}') => {
        if scopes.len() > 1 {
          scopes.pop();
        }
        depth -= 1;
        index += 1;
      }
      Tok::Sym('(') => {
        parens += 1;
        index += 1;
      }
      Tok::Sym(')') => {
        parens -= 1;
        index += 1;
      }
      Tok::Ident(name) if name == "precision" => {
        if let Some(scope) = scopes.last_mut() {
          index = apply_precision_statement(tokens, index, scope);
        } else {
          index += 1;
        }
      }
      Tok::Ident(name) if name == "struct" && depth == 0 && parens == 0 => {
        index =
          record_struct_precision(tokens, index, scopes.last(), &mut structs);
      }
      Tok::Ident(name) if name == "uniform" && depth == 0 && parens == 0 => {
        index = record_uniform_precision(
          tokens,
          index,
          scopes.last(),
          &structs,
          &mut precisions,
        );
      }
      _ => index += 1,
    }
  }
  Ok(precisions)
}

fn apply_precision_statement(
  tokens: &[Tok],
  at: usize,
  scope: &mut PrecisionScope,
) -> usize {
  let Some(qual_at) = next_significant(tokens, at + 1) else {
    return at + 1;
  };
  let Tok::Ident(qual) = &tokens[qual_at] else {
    return at + 1;
  };
  let Some(qual) = precision_word(qual) else {
    return at + 1;
  };
  let Some(type_name) = precision_statement_type(tokens, at) else {
    return skip_to_semicolon(tokens, at);
  };
  match type_name {
    "float" => scope.float = Some(qual),
    "int" => scope.int = Some(qual),
    other if matches!(classify_type(other), Some(TypeKind::Sampler(_))) => {
      scope.samplers.insert(other.to_string(), qual);
    }
    _ => {}
  }
  skip_to_semicolon(tokens, at)
}

fn record_struct_precision(
  tokens: &[Tok],
  at: usize,
  scope: Option<&PrecisionScope>,
  structs: &mut HashMap<String, Option<UniformPrecision>>,
) -> usize {
  let Some(scope) = scope else {
    return at + 1;
  };
  let Some(name_at) = next_significant(tokens, at + 1) else {
    return at + 1;
  };
  let Tok::Ident(name) = &tokens[name_at] else {
    return at + 1;
  };
  let Some(open) = next_significant(tokens, name_at + 1) else {
    return at + 1;
  };
  if !matches!(tokens[open], Tok::Sym('{')) {
    return at + 1;
  }
  let Some(close) = matching_close(tokens, open) else {
    return at + 1;
  };
  let signature = struct_signature(tokens, open, close, scope, structs);
  structs.insert(name.clone(), signature);
  skip_to_semicolon(tokens, close + 1)
}

fn struct_signature(
  tokens: &[Tok],
  open: usize,
  close: usize,
  scope: &PrecisionScope,
  structs: &HashMap<String, Option<UniformPrecision>>,
) -> Option<UniformPrecision> {
  if tokens[open + 1..close]
    .iter()
    .any(|token| matches!(token, Tok::Line(_)))
  {
    return None;
  }
  let mut members = Vec::new();
  let mut cursor = open + 1;
  while cursor < close {
    let Some(at) = next_significant(tokens, cursor) else {
      break;
    };
    if at >= close {
      break;
    }
    let (fields, next) = field_precisions(tokens, at, scope, structs)?;
    if next <= cursor {
      return None;
    }
    members.extend(fields);
    cursor = next;
  }
  Some(UniformPrecision::Struct(members))
}

fn record_uniform_precision(
  tokens: &[Tok],
  at: usize,
  scope: Option<&PrecisionScope>,
  structs: &HashMap<String, Option<UniformPrecision>>,
  precisions: &mut HashMap<String, UniformPrecision>,
) -> usize {
  let Some(scope) = scope else {
    return at + 1;
  };
  match scan_uniform_type(tokens, at) {
    UniformScan::Opaque { next } => next,
    UniformScan::Block { name, open, next } => {
      if let Some(close) = matching_close(tokens, open)
        && let Some(precision) =
          struct_signature(tokens, open, close, scope, structs)
      {
        precisions.insert(name, precision);
      }
      next
    }
    UniformScan::Loose {
      type_name,
      explicit,
      names_at,
    } => {
      let Some(precision) =
        type_precision(&type_name, explicit, scope, structs)
      else {
        return skip_to_semicolon(tokens, at);
      };
      let Some((names, next)) = declaration_names(tokens, names_at) else {
        return skip_to_semicolon(tokens, at);
      };
      if tokens[at..next]
        .iter()
        .any(|token| matches!(token, Tok::Line(_)))
      {
        return next;
      }
      for name in names {
        precisions.insert(name, precision.clone());
      }
      next
    }
  }
}

enum UniformScan {
  Opaque {
    next: usize,
  },
  Block {
    name: String,
    open: usize,
    next: usize,
  },
  Loose {
    type_name: String,
    explicit: Option<QualPrecision>,
    names_at: usize,
  },
}

fn scan_uniform_type(tokens: &[Tok], uniform_at: usize) -> UniformScan {
  let mut explicit = precision_before_uniform(tokens, uniform_at);
  let mut cursor = uniform_at + 1;
  loop {
    let Some(at) = next_significant(tokens, cursor) else {
      return UniformScan::Opaque { next: tokens.len() };
    };
    match &tokens[at] {
      Tok::Line(_) => {
        return UniformScan::Opaque {
          next: uniform_at + 1,
        };
      }
      Tok::Ident(word) => {
        if let Some(prec) = precision_word(word) {
          explicit = Some(prec);
          cursor = at + 1;
          continue;
        }
        if word == "layout" {
          let Some(next) = skip_layout(tokens, at) else {
            return UniformScan::Opaque { next: at + 1 };
          };
          cursor = next;
          continue;
        }
        if is_decl_qualifier(word) {
          cursor = at + 1;
          continue;
        }
        let Some(after) = next_significant(tokens, at + 1) else {
          return UniformScan::Opaque { next: at + 1 };
        };
        if matches!(tokens[after], Tok::Sym('{')) {
          let Some(close) = matching_close(tokens, after) else {
            return UniformScan::Opaque { next: at + 1 };
          };
          return UniformScan::Block {
            name: word.clone(),
            open: after,
            next: skip_to_semicolon(tokens, close + 1),
          };
        }
        return UniformScan::Loose {
          type_name: word.clone(),
          explicit,
          names_at: at + 1,
        };
      }
      _ => {
        return UniformScan::Opaque { next: at + 1 };
      }
    }
  }
}

fn precision_before_uniform(
  tokens: &[Tok],
  uniform_at: usize,
) -> Option<QualPrecision> {
  let mut at = uniform_at;
  loop {
    let prev = prev_significant(tokens, at)?;
    match &tokens[prev] {
      Tok::Ident(word) => {
        if let Some(prec) = precision_word(word) {
          return Some(prec);
        }
        if is_decl_qualifier(word) || word == "layout" {
          at = prev;
          continue;
        }
        return None;
      }
      Tok::Sym(')') => {
        at = matching_open_paren(tokens, prev)?;
      }
      _ => return None,
    }
  }
}

fn skip_layout(tokens: &[Tok], layout_at: usize) -> Option<usize> {
  let open = next_significant(tokens, layout_at + 1)?;
  if !matches!(tokens[open], Tok::Sym('(')) {
    return None;
  }
  Some(matching_close(tokens, open)? + 1)
}

fn matching_open_paren(tokens: &[Tok], close: usize) -> Option<usize> {
  let mut depth = 1i32;
  let mut index = close;
  while index > 0 {
    index -= 1;
    match &tokens[index] {
      Tok::Sym(')') => depth += 1,
      Tok::Sym('(') => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

fn type_precision(
  type_name: &str,
  explicit: Option<QualPrecision>,
  scope: &PrecisionScope,
  structs: &HashMap<String, Option<UniformPrecision>>,
) -> Option<UniformPrecision> {
  if let Some(recorded) = structs.get(type_name) {
    return recorded.clone();
  }
  classify_type(type_name)?;
  Some(scalar_precision(type_name, explicit, scope))
}

fn field_precisions(
  tokens: &[Tok],
  at: usize,
  scope: &PrecisionScope,
  structs: &HashMap<String, Option<UniformPrecision>>,
) -> Option<(Vec<(String, UniformPrecision)>, usize)> {
  let mut cursor = at;
  let mut explicit = None;
  let type_at = loop {
    let Tok::Ident(word) = tokens.get(cursor)? else {
      return None;
    };
    if let Some(prec) = precision_word(word) {
      explicit = Some(prec);
      cursor = next_significant(tokens, cursor + 1)?;
      continue;
    }
    if is_decl_qualifier(word) {
      cursor = next_significant(tokens, cursor + 1)?;
      continue;
    }
    break cursor;
  };
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return None;
  };
  let precision = type_precision(type_name, explicit, scope, structs)?;
  let (names, next) = declaration_names(tokens, type_at + 1)?;
  let fields = names
    .into_iter()
    .map(|name| (name, precision.clone()))
    .collect();
  Some((fields, next))
}

fn scalar_precision(
  type_name: &str,
  explicit: Option<QualPrecision>,
  scope: &PrecisionScope,
) -> UniformPrecision {
  if let Some(prec) = explicit {
    return UniformPrecision::Value(prec);
  }
  let found = match classify_type(type_name) {
    Some(
      TypeKind::Scalar(Scalar::Float)
      | TypeKind::Vector {
        scalar: Scalar::Float,
        ..
      }
      | TypeKind::Matrix { .. },
    ) => scope.float,
    Some(
      TypeKind::Scalar(Scalar::Int | Scalar::Uint)
      | TypeKind::Vector {
        scalar: Scalar::Int | Scalar::Uint,
        ..
      },
    ) => scope.int,
    Some(TypeKind::Sampler(_)) => scope.samplers.get(type_name).copied(),
    _ => None,
  };
  match found {
    Some(prec) => UniformPrecision::Value(prec),
    None => UniformPrecision::Absent,
  }
}

fn declaration_names(
  tokens: &[Tok],
  mut cursor: usize,
) -> Option<(Vec<String>, usize)> {
  let mut names = Vec::new();
  loop {
    let name_at = next_significant(tokens, cursor)?;
    let Tok::Ident(name) = &tokens[name_at] else {
      return None;
    };
    if precision_word(name).is_some() || is_decl_qualifier(name) {
      return None;
    }
    names.push(name.clone());
    let sep = declarator_separator(tokens, name_at)?;
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(';') => return Some((names, sep + 1)),
      _ => return None,
    }
  }
}

fn declarator_separator(tokens: &[Tok], name_at: usize) -> Option<usize> {
  let mut cursor = name_at + 1;
  if let Some(bracket) = next_significant(tokens, cursor)
    && matches!(tokens[bracket], Tok::Sym('['))
  {
    cursor = closing_delimiter(tokens, bracket, '[', ']')? + 1;
  }
  let sep = next_significant(tokens, cursor)?;
  if matches!(tokens[sep], Tok::Sym('=')) {
    return separator_after_initializer(tokens, sep + 1);
  }
  matches!(tokens[sep], Tok::Sym(',') | Tok::Sym(';')).then_some(sep)
}

fn separator_after_initializer(tokens: &[Tok], start: usize) -> Option<usize> {
  let mut paren = 0i32;
  let mut bracket = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Sym('[') => bracket += 1,
      Tok::Sym(']') => bracket -= 1,
      Tok::Sym(',' | ';') if paren == 0 && bracket == 0 => return Some(index),
      Tok::Line(_) => return None,
      _ => {}
    }
  }
  None
}

fn skip_to_semicolon(tokens: &[Tok], start: usize) -> usize {
  let mut paren = 0i32;
  let mut brace = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Sym('{') => brace += 1,
      Tok::Sym('}') => brace -= 1,
      Tok::Sym(';') if paren == 0 && brace == 0 => return index + 1,
      _ => {}
    }
  }
  tokens.len()
}

/// Invariant outputs, and the fragment inputs that have to match them.
/// `strip` removes the qualifier, so the link check reads this record.
#[derive(Clone, Debug, Default)]
struct Invariance {
  essl3: bool,
  varyings: HashMap<String, bool>,
  position: bool,
  point_size: bool,
  frag_coord: bool,
  point_coord: bool,
}

fn varying_invariance(
  tokens: &[Tok],
  fragment: bool,
  essl3: bool,
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
) -> Result<Invariance, String> {
  let mut macros =
    extension_macros(draw_buffers, derivatives, texture_lod, frag_depth);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut all_outputs = false;
  // Set when a live `invariant` starts a declaration. Looking backward would
  // also see a qualifier hidden in `#if 0`.
  let mut pending_invariant = false;
  let mut invariance = Invariance {
    essl3,
    ..Invariance::default()
  };
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      let live = cond_live(&conds);
      apply_directive(text, &mut macros, &mut conds)?;
      if live && invariant_all_pragma(text) {
        if essl3 && fragment {
          return Err(
            "#pragma STDGL invariant(all) is not allowed in a fragment shader"
              .to_string(),
          );
        }
        if !fragment {
          all_outputs = true;
          invariance.position = true;
          invariance.point_size = true;
        }
      }
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    match &tokens[index] {
      Tok::Sym('{') => {
        depth += 1;
        pending_invariant = false;
        index += 1;
      }
      Tok::Sym('}') => {
        depth -= 1;
        index += 1;
      }
      Tok::Sym('(') => {
        parens += 1;
        index += 1;
      }
      Tok::Sym(')') => {
        parens -= 1;
        index += 1;
      }
      Tok::Sym(';') if depth == 0 && parens == 0 => {
        pending_invariant = false;
        index += 1;
      }
      Tok::Ident(name) if name == "invariant" && depth == 0 && parens == 0 => {
        if essl3 && fragment {
          return Err(
            "invariant is not allowed in a fragment shader".to_string(),
          );
        }
        if invariant_starts_declaration(tokens, index) {
          pending_invariant = true;
          index += 1;
        } else {
          index = record_standalone_invariant(
            tokens,
            index,
            fragment,
            &mut invariance,
          )?;
        }
      }
      Tok::Ident(name) if name == "invariant" && essl3 && fragment => {
        return Err(
          "invariant is not allowed in a fragment shader".to_string(),
        );
      }
      Tok::Ident(name)
        if depth == 0
          && parens == 0
          && interface_qualifier(name, fragment, essl3) =>
      {
        let explicit = pending_invariant;
        pending_invariant = false;
        index = record_interface(
          tokens,
          index,
          fragment,
          all_outputs,
          explicit,
          &mut invariance,
        );
      }
      _ => index += 1,
    }
  }
  Ok(invariance)
}

fn invariant_all_pragma(line: &str) -> bool {
  if directive_name(line) != Some("pragma") {
    return false;
  }
  let Some(body) = directive_body(line) else {
    return false;
  };
  let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
  compact == "STDGLinvariant(all)"
}

fn invariant_starts_declaration(tokens: &[Tok], at: usize) -> bool {
  let Some(next) = next_significant(tokens, at + 1) else {
    return false;
  };
  let Tok::Ident(name) = &tokens[next] else {
    return false;
  };
  is_decl_qualifier(name)
    || precision_word(name).is_some()
    || classify_type(name).is_some()
    || name == "struct"
    || name == "layout"
}

fn interface_qualifier(name: &str, fragment: bool, essl3: bool) -> bool {
  if !essl3 {
    return name == "varying";
  }
  if fragment {
    name == "in"
  } else {
    name == "out"
  }
}

fn record_interface(
  tokens: &[Tok],
  io_at: usize,
  fragment: bool,
  all_outputs: bool,
  explicit: bool,
  invariance: &mut Invariance,
) -> usize {
  let is_output = matches!(
    &tokens[io_at],
    Tok::Ident(name) if name == "out" || (name == "varying" && !fragment)
  );
  let marked = explicit || (all_outputs && is_output);
  let Some((names, next)) = interface_declarators(tokens, io_at) else {
    return io_at + 1;
  };
  for name in names {
    if marked {
      invariance.varyings.insert(name, true);
    } else {
      invariance.varyings.entry(name).or_insert(false);
    }
  }
  next
}

fn interface_declarators(
  tokens: &[Tok],
  io_at: usize,
) -> Option<(Vec<String>, usize)> {
  let mut cursor = io_at + 1;
  loop {
    let at = next_significant(tokens, cursor)?;
    match &tokens[at] {
      Tok::Ident(word) if word == "layout" => {
        cursor = skip_layout(tokens, at)?;
      }
      Tok::Ident(word)
        if is_decl_qualifier(word) || precision_word(word).is_some() =>
      {
        cursor = at + 1;
      }
      Tok::Ident(word) if word == "struct" => return None,
      Tok::Ident(_) => return declaration_names(tokens, at + 1),
      _ => return None,
    }
  }
}

fn record_standalone_invariant(
  tokens: &[Tok],
  at: usize,
  fragment: bool,
  invariance: &mut Invariance,
) -> Result<usize, String> {
  let mut cursor = at + 1;
  loop {
    let name_at = next_significant(tokens, cursor).ok_or_else(|| {
      "an invariant qualifier must follow the varying declaration".to_string()
    })?;
    let Tok::Ident(name) = &tokens[name_at] else {
      return Err(
        "an invariant qualifier must follow the varying declaration"
          .to_string(),
      );
    };
    note_invariant_name(name, fragment, invariance)?;
    let sep = next_significant(tokens, name_at + 1).ok_or_else(|| {
      "an invariant qualifier must follow the varying declaration".to_string()
    })?;
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(';') => return Ok(sep + 1),
      _ => {
        return Err(
          "an invariant qualifier must follow the varying declaration"
            .to_string(),
        );
      }
    }
  }
}

fn note_invariant_name(
  name: &str,
  fragment: bool,
  invariance: &mut Invariance,
) -> Result<(), String> {
  if name == "gl_FrontFacing" {
    return Err("gl_FrontFacing cannot be invariant".to_string());
  }
  if fragment {
    match name {
      "gl_FragCoord" => invariance.frag_coord = true,
      "gl_PointCoord" => invariance.point_coord = true,
      "gl_FragColor" | "gl_FragData" => {}
      other => set_declared_invariant(&mut invariance.varyings, other)?,
    }
    return Ok(());
  }
  match name {
    "gl_Position" => invariance.position = true,
    "gl_PointSize" => invariance.point_size = true,
    other => set_declared_invariant(&mut invariance.varyings, other)?,
  }
  Ok(())
}

fn set_declared_invariant(
  varyings: &mut HashMap<String, bool>,
  name: &str,
) -> Result<(), String> {
  let slot = varyings.get_mut(name).ok_or_else(|| {
    "an invariant qualifier must follow the varying declaration".to_string()
  })?;
  *slot = true;
  Ok(())
}

fn standalone_invariant_semicolon(tokens: &[Tok], at: usize) -> Option<usize> {
  let mut cursor = at + 1;
  loop {
    let name_at = next_significant(tokens, cursor)?;
    if !matches!(tokens[name_at], Tok::Ident(_)) {
      return None;
    }
    let sep = next_significant(tokens, name_at + 1)?;
    match tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(';') => return Some(sep),
      _ => return None,
    }
  }
}

fn reject_invariance_mismatch(
  vertex: &Invariance,
  fragment: &Invariance,
) -> Result<(), String> {
  if !vertex.essl3 && !fragment.essl3 {
    for (name, fragment_invariant) in &fragment.varyings {
      if let Some(vertex_invariant) = vertex.varyings.get(name)
        && vertex_invariant != fragment_invariant
      {
        return Err(format!("varying {name} is invariant in one shader"));
      }
    }
  }
  if fragment.frag_coord && !vertex.position {
    return Err("gl_FragCoord is invariant but gl_Position is not".to_string());
  }
  if fragment.point_coord && !vertex.point_size {
    return Err(
      "gl_PointCoord is invariant but gl_PointSize is not".to_string(),
    );
  }
  Ok(())
}

fn extract_with(
  source: &str,
  draw_buffers: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
  fragment: bool,
) -> Result<Extracted, String> {
  let raw = tokenize(source)?;
  // `strip` drops `#version` and both forms of precision. Desktop GLSL then
  // accepts a sampler, a boolean precision, or a default precision for a
  // vector that GLSL ES must reject, so those checks see the tokens first.
  let version = glsl_version(&raw);
  let essl3 = version == 300;
  let expanded = expand_macros(
    raw.clone(),
    version,
    draw_buffers,
    derivatives,
    texture_lod,
    frag_depth,
  )?;
  reject_implementation_names(&expanded)?;
  reject_illegal_precision(
    &expanded,
    draw_buffers,
    derivatives,
    texture_lod,
    frag_depth,
    fragment,
  )?;
  if !essl3 {
    reject_essl1_loops(
      &expanded,
      draw_buffers,
      derivatives,
      texture_lod,
      frag_depth,
    )?;
    reject_essl1_global_io(
      &expanded,
      draw_buffers,
      derivatives,
      texture_lod,
      frag_depth,
    )?;
  }
  if essl3 {
    reject_defaultless_samplers(
      &expanded,
      draw_buffers,
      derivatives,
      texture_lod,
      frag_depth,
    )?;
  }
  let precisions = uniform_precisions(
    &expanded,
    fragment,
    draw_buffers,
    derivatives,
    texture_lod,
    frag_depth,
  )?;
  let invariance = varying_invariance(
    &expanded,
    fragment,
    essl3,
    draw_buffers,
    derivatives,
    texture_lod,
    frag_depth,
  )?;
  let tokens = brace_unbraced_declarations(&expand_macros(
    strip(raw)?,
    version,
    draw_buffers,
    derivatives,
    texture_lod,
    frag_depth,
  )?);
  let mut out = Vec::new();
  let mut members = Vec::new();
  let mut samplers = Vec::new();
  let mut blocks = Vec::new();
  let mut structs = Vec::new();
  let mut macros = syntax_macros(draw_buffers);
  let consts = global_const_ints(&tokens, &macros);
  let mut conds = Vec::new();
  let mut i = 0;
  let mut depth = 0i32;
  let mut parens = 0i32;
  // The current brace scope's struct names. A nested scope may reuse a name.
  // naga accepts a second type of that name in one scope.
  let mut struct_scopes = vec![HashSet::new()];
  let mut anon_struct = 0u32;
  // True for a brace that opened a struct body. Desktop GLSL nests a
  // structure; GLSL ES does not. A global struct is consumed by `parse_struct`.
  let mut in_struct: Vec<bool> = Vec::new();
  let mut struct_brace: Option<usize> = None;
  let mut default_row_major = false;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    if depth == 0
      && parens == 0
      && cond_live(&conds)
      && matches!(&tokens[i], Tok::Ident(name) if name == "struct")
    {
      // Desktop GLSL accepts `varying struct S { int i; } s`. GLSL ES does
      // not. The qualifier is already in `out` when the struct is hoisted.
      if interface_qualifier_before(&out) {
        return Err("a struct cannot be varying".to_string());
      }
      let parsed = parse_struct(&tokens, i, &with_consts(&macros, &consts))?;
      note_struct(&mut structs, parsed.def)?;
      out.extend(parsed.instances);
      i = parsed.next;
      continue;
    }
    if cond_live(&conds)
      && matches!(&tokens[i], Tok::Ident(name) if name == "struct")
    {
      if in_struct.contains(&true) {
        return Err("a struct cannot contain a struct definition".to_string());
      }
      struct_brace = struct_body_open(&tokens, i);
    }
    // A uniform inside `#if` stays in the source unless that branch is
    // live. naga then keeps the taken arm. Hoisting an inactive sampler
    // would require a texture the draw never binds.
    if depth == 0
      && parens == 0
      && cond_live(&conds)
      && matches!(&tokens[i], Tok::Ident(name) if name == "uniform")
    {
      if let Some(struct_at) = uniform_struct_at(&tokens, i) {
        let scoped = with_consts(&macros, &consts);
        let defined =
          parse_uniform_struct(&tokens, struct_at, &scoped, &mut anon_struct)?;
        let next = defined.next;
        note_struct(&mut structs, defined.def)?;
        let mut uniform_tokens = vec![
          Tok::Ident("uniform".to_string()),
          Tok::Space(" ".to_string()),
        ];
        uniform_tokens.extend(defined.instances);
        let parsed = parse_uniform(&uniform_tokens, 0, &structs, &scoped)?;
        let UniformKind::Loose(decls) = parsed.kind else {
          return Err("expected a uniform name".to_string());
        };
        if let Some(start) = layout_start_at_end(&out) {
          out.truncate(start);
        }
        for decl in decls {
          record_uniform_decl(&mut members, &mut samplers, decl, &structs);
        }
        i = next;
        continue;
      }
      // `layout(row_major) uniform;` sets the default for later blocks.
      if next_significant(&tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym(';')))
        && let Some(start) = layout_start_at_end(&out)
      {
        if let Some(major) = layout_major_at_end(&out) {
          default_row_major = major;
        }
        out.truncate(start);
        i = next_significant(&tokens, i + 1).map_or(tokens.len(), |at| at + 1);
        continue;
      }
      let binding = layout_binding_at_end(&out);
      let block_row_major =
        layout_major_at_end(&out).unwrap_or(default_row_major);
      let parsed =
        parse_uniform(&tokens, i, &structs, &with_consts(&macros, &consts))?;
      match parsed.kind {
        UniformKind::Loose(decls) => {
          if let Some(start) = layout_start_at_end(&out) {
            out.truncate(start);
          }
          for decl in decls {
            record_uniform_decl(&mut members, &mut samplers, decl, &structs);
          }
          i = parsed.next;
          continue;
        }
        UniformKind::Block {
          name,
          instance,
          mut members,
        } => {
          for member in &mut members {
            let row_major = *member.row_major.get_or_insert(block_row_major);
            if row_major
              && member.ty == TypeKind::Struct
              && struct_holds_matrix(&structs, &member.type_name)
            {
              return Err(format!(
                "a row-major uniform block member of struct type {} is not supported",
                member.type_name
              ));
            }
          }
          blocks.push((name, binding.unwrap_or(0), instance, members));
          out.extend(tokens[i..parsed.next].iter().cloned());
          i = parsed.next;
          continue;
        }
      }
    }
    if cond_live(&conds)
      && matches!(&tokens[i], Tok::Ident(name) if name == "struct")
      && next_significant(&tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('{')))
    {
      // naga's desktop parser requires a name. GLSL ES allows
      // `struct { ... } variable`.
      out.push(tokens[i].clone());
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Ident(format!("yz_anon_{anon_struct}")));
      anon_struct += 1;
      i += 1;
      continue;
    }
    if cond_live(&conds) {
      if depth > 0
        && matches!(&tokens[i], Tok::Ident(name) if name == "struct")
        && let Some(name) = struct_definition_name(&tokens, i)
      {
        let Some(scope) = struct_scopes.last_mut() else {
          return Err("unbalanced '{'".to_string());
        };
        if scope.contains(&name) {
          return Err(format!(
            "struct {name} is declared twice in the same scope"
          ));
        }
        scope.insert(name);
      }
      match &tokens[i] {
        Tok::Sym('{') => {
          depth += 1;
          struct_scopes.push(HashSet::new());
          let opens = struct_brace == Some(i);
          if opens {
            struct_brace = None;
          }
          in_struct.push(opens);
        }
        Tok::Sym('}') => {
          depth -= 1;
          struct_scopes.pop();
          in_struct.pop();
          if depth < 0 {
            return Err("unbalanced '}'".to_string());
          }
        }
        Tok::Sym('(') => parens += 1,
        Tok::Sym(')') => parens -= 1,
        _ => {}
      }
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  if depth != 0 {
    return Err("unbalanced '{'".to_string());
  }
  if !conds.is_empty() {
    return Err("unbalanced #if".to_string());
  }
  // WebGL 1 requires a nesting level of at most four. A field of a struct
  // that contains only non-structs is level 1, and each struct-typed field
  // adds one. naga accepts a deeper chain. GLSL ES 3.00 does not have this
  // limit.
  if !essl3 {
    reject_struct_nesting(&out, &structs, draw_buffers)?;
  }
  Ok(Extracted {
    tokens: out,
    members,
    samplers,
    blocks,
    structs,
    precisions,
    invariance,
  })
}

struct ParsedStruct {
  def: StructDef,
  instances: Vec<Tok>,
  next: usize,
}

fn reject_struct_nesting(
  tokens: &[Tok],
  structs: &[StructDef],
  draw_buffers: bool,
) -> Result<(), String> {
  let mut fields = HashMap::<String, Vec<String>>::new();
  for def in structs {
    let parsed = tokenize(&def.source)?;
    collect_struct_fields(&parsed, &mut fields, false)?;
  }
  collect_struct_fields(tokens, &mut fields, draw_buffers)?;
  let mut memo = HashMap::<String, u32>::new();
  for name in fields.keys() {
    if struct_nesting_depth(name, &fields, &mut memo, &mut Vec::new())? > 4 {
      return Err("a structure nested more than four levels deep".to_string());
    }
  }
  Ok(())
}

fn collect_struct_fields(
  tokens: &[Tok],
  fields: &mut HashMap<String, Vec<String>>,
  draw_buffers: bool,
) -> Result<(), String> {
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    let Tok::Ident(keyword) = &tokens[index] else {
      index += 1;
      continue;
    };
    if keyword != "struct" {
      index += 1;
      continue;
    }
    let Some(name_at) = next_significant(tokens, index + 1) else {
      break;
    };
    let Tok::Ident(struct_name) = &tokens[name_at] else {
      index += 1;
      continue;
    };
    let Some(open) = next_significant(tokens, name_at + 1) else {
      break;
    };
    if !matches!(tokens.get(open), Some(Tok::Sym('{'))) {
      index += 1;
      continue;
    }
    let Some(close) = matching_close(tokens, open) else {
      index += 1;
      continue;
    };
    fields.insert(
      struct_name.clone(),
      struct_member_types(tokens, open, close),
    );
    index = close + 1;
  }
  Ok(())
}

fn struct_member_types(
  tokens: &[Tok],
  open: usize,
  close: usize,
) -> Vec<String> {
  let mut types = Vec::new();
  let mut index = open + 1;
  while index < close {
    let Some(at) = next_significant(tokens, index) else {
      break;
    };
    if at >= close {
      break;
    }
    let Tok::Ident(name) = &tokens[at] else {
      index = at + 1;
      continue;
    };
    if is_decl_qualifier(name) {
      index = at + 1;
      continue;
    }
    if classify_type(name).is_none() {
      types.push(name.clone());
    }
    index = next_field_semicolon(tokens, at, close);
  }
  types
}

fn next_field_semicolon(tokens: &[Tok], from: usize, close: usize) -> usize {
  let mut index = from;
  while index < close {
    if matches!(tokens[index], Tok::Sym(';')) {
      return index + 1;
    }
    index += 1;
  }
  close
}

fn struct_nesting_depth(
  name: &str,
  fields: &HashMap<String, Vec<String>>,
  memo: &mut HashMap<String, u32>,
  stack: &mut Vec<String>,
) -> Result<u32, String> {
  if let Some(depth) = memo.get(name) {
    return Ok(*depth);
  }
  if stack.iter().any(|seen| seen == name) {
    return Err("a structure nested more than four levels deep".to_string());
  }
  stack.push(name.to_string());
  let mut depth = 1u32;
  if let Some(members) = fields.get(name) {
    for member in members {
      if !fields.contains_key(member) {
        continue;
      }
      let nested = struct_nesting_depth(member, fields, memo, stack)?;
      depth = depth.max(nested.saturating_add(1));
    }
  }
  stack.pop();
  memo.insert(name.to_string(), depth);
  Ok(depth)
}

fn struct_body_open(tokens: &[Tok], at: usize) -> Option<usize> {
  let next = next_significant(tokens, at + 1)?;
  if matches!(tokens[next], Tok::Sym('{')) {
    return Some(next);
  }
  let Tok::Ident(_) = &tokens[next] else {
    return None;
  };
  let open = next_significant(tokens, next + 1)?;
  matches!(tokens[open], Tok::Sym('{')).then_some(open)
}

fn struct_definition_name(tokens: &[Tok], at: usize) -> Option<String> {
  let name_at = next_significant(tokens, at + 1)?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  let open = next_significant(tokens, name_at + 1)?;
  if matches!(tokens[open], Tok::Sym('{')) {
    Some(name.clone())
  } else {
    None
  }
}

fn field_qualifier(name: &str) -> bool {
  matches!(
    name,
    "highp"
      | "mediump"
      | "lowp"
      | "const"
      | "in"
      | "out"
      | "inout"
      | "centroid"
      | "flat"
      | "smooth"
      | "invariant"
  )
}

fn declaration_semicolon(
  tokens: &[Tok],
  start: usize,
  limit: usize,
) -> Option<usize> {
  let mut brackets = 0i32;
  let mut index = start;
  while index < limit {
    match &tokens[index] {
      Tok::Sym('[') => brackets += 1,
      Tok::Sym(']') => brackets -= 1,
      Tok::Sym(';') if brackets == 0 => return Some(index + 1),
      _ => {}
    }
    index += 1;
  }
  None
}

fn skip_field_qualifiers(tokens: &[Tok], mut at: usize, limit: usize) -> usize {
  while at < limit {
    let Tok::Ident(word) = &tokens[at] else {
      break;
    };
    if !field_qualifier(word) {
      break;
    }
    let Some(next) =
      next_significant(tokens, at + 1).filter(|next| *next < limit)
    else {
      break;
    };
    at = next;
  }
  at
}

fn record_sampler_fields(
  tokens: &[Tok],
  type_at: usize,
  limit: usize,
  kind: SamplerKind,
  macros: &HashMap<String, MacroDef>,
  out: &mut Vec<StructSampler>,
) -> Result<usize, String> {
  let mut cursor = type_at + 1;
  loop {
    let name_at = next_significant(tokens, cursor)
      .filter(|at| *at < limit)
      .ok_or_else(|| "expected a field name".to_string())?;
    let Tok::Ident(name) = &tokens[name_at] else {
      return Err("expected a field name".to_string());
    };
    let name = name.clone();
    cursor = name_at + 1;
    let mut count = 1u32;
    let mut array = false;
    if let Some(bracket) =
      next_significant(tokens, cursor).filter(|at| *at < limit)
      && matches!(tokens[bracket], Tok::Sym('['))
    {
      array = true;
      let (length, close) =
        uniform_array_length(tokens, bracket, limit, macros)?;
      count = length;
      cursor = close + 1;
    }
    out.push(StructSampler {
      name,
      kind,
      count,
      array,
    });
    let sep = next_significant(tokens, cursor)
      .filter(|at| *at < limit)
      .ok_or_else(|| "expected ';' after a field".to_string())?;
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(';') => return Ok(sep + 1),
      _ => return Err("expected ';' after a field".to_string()),
    }
  }
}

/// Drops sampler fields. An otherwise empty struct keeps one float: desktop
/// GLSL rejects both an empty struct and a sampler member.
fn strip_struct_samplers(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
) -> Result<(Vec<Tok>, Vec<StructSampler>, bool), String> {
  let Some(open) = tokens
    .iter()
    .position(|token| matches!(token, Tok::Sym('{')))
  else {
    return Ok((tokens.to_vec(), Vec::new(), false));
  };
  let Some(close) = matching_close(tokens, open) else {
    return Err("unbalanced struct".to_string());
  };
  let mut samplers = Vec::new();
  let mut body = Vec::new();
  let mut kept = false;
  let mut index = open + 1;
  while index < close {
    let Some(at) = next_significant(tokens, index).filter(|at| *at < close)
    else {
      break;
    };
    if matches!(tokens[at], Tok::Line(_)) {
      body.push(tokens[at].clone());
      index = at + 1;
      continue;
    }
    let type_at = skip_field_qualifiers(tokens, at, close);
    let Tok::Ident(type_name) = &tokens[type_at] else {
      let end = declaration_semicolon(tokens, at, close).unwrap_or(close);
      body.extend(tokens[at..end].iter().cloned());
      kept = true;
      index = end;
      continue;
    };
    if let Some(TypeKind::Sampler(kind)) = classify_type(type_name) {
      index = record_sampler_fields(
        tokens,
        type_at,
        close,
        kind,
        macros,
        &mut samplers,
      )?;
      continue;
    }
    let end = declaration_semicolon(tokens, type_at, close)
      .ok_or_else(|| "expected ';' after a field".to_string())?;
    if !body.is_empty() {
      body.push(Tok::Space(" ".to_string()));
    }
    body.extend(tokens[at..end].iter().cloned());
    kept = true;
    index = end;
  }
  if samplers.is_empty() {
    return Ok((tokens.to_vec(), samplers, false));
  }
  let sampler_only = !kept;
  if sampler_only {
    body.push(Tok::Space(" ".to_string()));
    body.push(Tok::Ident("float".to_string()));
    body.push(Tok::Space(" ".to_string()));
    body.push(Tok::Ident("yz_unused".to_string()));
    body.push(Tok::Sym(';'));
  }
  let mut out = tokens[..=open].to_vec();
  out.extend(body);
  out.push(Tok::Space(" ".to_string()));
  out.extend(tokens[close..].iter().cloned());
  Ok((out, samplers, sampler_only))
}

fn matrix_columns(type_name: &str) -> Option<u8> {
  let ty = classify_type(type_name)?;
  two_row_matrix(ty).map(|(columns, _)| columns)
}

fn has_array_field(def: &StructDef) -> bool {
  def
    .fields
    .iter()
    .any(|field| field.columns == 0 && field.count > 0)
}

/// naga lays an array field out with a std140 stride, so it is not the
/// type of an array value. `yz_make_<S>` builds the struct, `yz_get_<S>_<f>`
/// reads the field as a value, and `yz_set_<S>_<f>` assigns one, each by
/// element.
fn struct_array_helpers(def: &StructDef) -> String {
  if !has_array_field(def) {
    return String::new();
  }
  let name = &def.name;
  let mut params = Vec::new();
  let mut stores = Vec::new();
  let mut source = String::new();
  for (index, field) in def.fields.iter().enumerate() {
    let ty = &field.type_name;
    let f = &field.name;
    if field.columns > 0 {
      params.push(format!("{ty} p{index}"));
      stores.push(format!("r.{f} = {}(p{index});", pack_name(field.columns)));
      continue;
    }
    if field.count == 0 {
      params.push(format!("{ty} p{index}"));
      stores.push(format!("r.{f} = p{index};"));
      continue;
    }
    let count = field.count;
    params.push(format!("{ty} p{index}[{count}]"));
    let reads = (0..count)
      .map(|at| format!("v.{f}[{at}]"))
      .collect::<Vec<_>>()
      .join(", ");
    let copy = |target: &str, value: &str| {
      (0..count)
        .map(|at| format!("{target}.{f}[{at}] = {value}[{at}];"))
        .collect::<Vec<_>>()
        .join(" ")
    };
    stores.push(copy("r", &format!("p{index}")));
    source.push_str(&format!(
      "{ty}[{count}] yz_get_{name}_{f}({name} v) {{ return {ty}[{count}]({reads}); }}\n"
    ));
    source.push_str(&format!(
      "{ty}[{count}] yz_set_{name}_{f}(inout {name} v, {ty} x[{count}]) {{ {} return x; }}\n",
      copy("v", "x")
    ));
  }
  source.push_str(&format!(
    "{name} yz_make_{name}({}) {{ {name} r; {} return r; }}\n",
    params.join(", "),
    stores.join(" ")
  ));
  source
}

fn struct_matrix_helpers(plan: &Plan) -> String {
  let mut need = [false; 5];
  for def in &plan.structs {
    for field in &def.fields {
      if let Some(slot) = need.get_mut(field.columns as usize) {
        *slot = true;
      }
    }
  }
  let mut out = String::new();
  if need[2] {
    out.push_str(STRUCT_MAT2_HELPERS);
  }
  if need[3] {
    out.push_str(STRUCT_MAT3X2_HELPERS);
  }
  if need[4] {
    out.push_str(STRUCT_MAT4X2_HELPERS);
  }
  out
}

fn pack_name(columns: u8) -> &'static str {
  match columns {
    3 => "yz_pack_mat3x2",
    4 => "yz_pack_mat4x2",
    _ => "yz_pack_mat2",
  }
}

fn unpack_name(columns: u8) -> &'static str {
  match columns {
    3 => "yz_unpack_mat3x2",
    4 => "yz_unpack_mat4x2",
    _ => "yz_unpack_mat2",
  }
}

fn pack_call(columns: u8, arg: Vec<Tok>) -> Vec<Tok> {
  let mut out = vec![Tok::Ident(pack_name(columns).to_string()), Tok::Sym('(')];
  out.extend(arg);
  out.push(Tok::Sym(')'));
  out
}

fn unpack_call(columns: u8, access: &[Tok]) -> Vec<Tok> {
  let mut out =
    vec![Tok::Ident(unpack_name(columns).to_string()), Tok::Sym('(')];
  out.extend(access.iter().cloned());
  out.push(Tok::Sym(')'));
  out
}

fn prev_code(tokens: &[Tok], index: usize) -> Option<usize> {
  let mut cursor = index;
  while cursor > 0 {
    cursor -= 1;
    if !matches!(tokens[cursor], Tok::Space(_) | Tok::Line(_)) {
      return Some(cursor);
    }
  }
  None
}

/// Replaces a two-row matrix field with `vec4` columns. An array of those
/// matrices is left unchanged: naga would still reject it, and the index
/// arithmetic is a different lowering.
fn rewrite_struct_matrix_fields(
  tokens: &[Tok],
) -> Result<(Vec<Tok>, Vec<StructField>), String> {
  // An array field is recorded too: naga gives it a std140 stride, so a
  // value of the shader's array type is copied in by element.
  let has_matrix = tokens.iter().any(|token| {
    matches!(token, Tok::Ident(name) if matrix_columns(name).is_some())
      || matches!(token, Tok::Sym('['))
  });
  if !has_matrix {
    return Ok((tokens.to_vec(), Vec::new()));
  }
  let Some(open) = tokens
    .iter()
    .position(|token| matches!(token, Tok::Sym('{')))
  else {
    return Ok((tokens.to_vec(), Vec::new()));
  };
  let Some(close) = matching_close(tokens, open) else {
    return Err("unbalanced struct".to_string());
  };
  let mut fields = Vec::new();
  let mut body = Vec::new();
  let mut index = open + 1;
  while index < close {
    let Some(at) = next_significant(tokens, index).filter(|at| *at < close)
    else {
      break;
    };
    if matches!(tokens[at], Tok::Line(_)) {
      body.push(tokens[at].clone());
      index = at + 1;
      continue;
    }
    let type_at = skip_field_qualifiers(tokens, at, close);
    let Tok::Ident(type_name) = &tokens[type_at] else {
      let end = declaration_semicolon(tokens, at, close).unwrap_or(close);
      body.extend(tokens[at..end].iter().cloned());
      index = end;
      continue;
    };
    let type_name = type_name.clone();
    if let Some(columns) = matrix_columns(&type_name) {
      let (rewritten, next) = rewrite_matrix_declarators(
        tokens,
        at,
        type_at,
        close,
        columns,
        &type_name,
        &mut fields,
      )?;
      if rewritten.is_empty() {
        return Ok((tokens.to_vec(), Vec::new()));
      }
      if !body.is_empty() && !matches!(body.last(), Some(Tok::Line(_))) {
        body.push(Tok::Space(" ".to_string()));
      }
      body.extend(rewritten);
      index = next;
      continue;
    }
    let end = declaration_semicolon(tokens, type_at, close)
      .ok_or_else(|| "expected ';' after a field".to_string())?;
    record_plain_fields(tokens, type_at, end, &type_name, &mut fields);
    if !body.is_empty() && !matches!(body.last(), Some(Tok::Line(_))) {
      body.push(Tok::Space(" ".to_string()));
    }
    body.extend(tokens[at..end].iter().cloned());
    index = end;
  }
  let mut out = tokens[..=open].to_vec();
  out.extend(body);
  out.extend(tokens[close..].iter().cloned());
  Ok((out, fields))
}

fn rewrite_matrix_declarators(
  tokens: &[Tok],
  at: usize,
  type_at: usize,
  limit: usize,
  columns: u8,
  type_name: &str,
  fields: &mut Vec<StructField>,
) -> Result<(Vec<Tok>, usize), String> {
  let mut out = tokens[at..type_at].to_vec();
  if !out.is_empty()
    && !matches!(out.last(), Some(Tok::Space(_) | Tok::Line(_)))
  {
    out.push(Tok::Space(" ".to_string()));
  }
  out.push(Tok::Ident("vec4".to_string()));
  out.push(Tok::Space(" ".to_string()));
  let mut cursor = type_at + 1;
  loop {
    let name_at = next_code(tokens, cursor)
      .filter(|cursor| *cursor < limit)
      .ok_or_else(|| "expected a field name".to_string())?;
    let Tok::Ident(name) = &tokens[name_at] else {
      return Err("expected a field name".to_string());
    };
    let name = name.clone();
    cursor = name_at + 1;
    if next_code(tokens, cursor)
      .filter(|bracket| *bracket < limit)
      .is_some_and(|bracket| matches!(tokens[bracket], Tok::Sym('[')))
    {
      fields.clear();
      return Ok((Vec::new(), 0));
    }
    fields.push(StructField {
      name: name.clone(),
      type_name: type_name.to_string(),
      columns,
      count: 0,
    });
    out.push(Tok::Ident(name));
    out.push(Tok::Sym('['));
    out.push(Tok::Num(columns.to_string()));
    out.push(Tok::Sym(']'));
    let sep = next_code(tokens, cursor)
      .filter(|sep| *sep < limit)
      .ok_or_else(|| "expected ';' after a field".to_string())?;
    match &tokens[sep] {
      Tok::Sym(',') => {
        out.push(Tok::Sym(','));
        out.push(Tok::Space(" ".to_string()));
        cursor = sep + 1;
      }
      Tok::Sym(';') => {
        out.push(Tok::Sym(';'));
        return Ok((out, sep + 1));
      }
      _ => {
        fields.clear();
        return Ok((Vec::new(), 0));
      }
    }
  }
}

fn record_plain_fields(
  tokens: &[Tok],
  type_at: usize,
  end: usize,
  type_name: &str,
  fields: &mut Vec<StructField>,
) {
  let mut cursor = type_at + 1;
  while cursor < end {
    let Some(name_at) = next_code(tokens, cursor).filter(|at| *at < end) else {
      break;
    };
    let Tok::Ident(name) = &tokens[name_at] else {
      break;
    };
    let mut count = 0;
    cursor = name_at + 1;
    if let Some(open) = next_code(tokens, cursor).filter(|at| *at < end)
      && matches!(tokens[open], Tok::Sym('['))
      && let Some(close) = matching_bracket(tokens, open)
    {
      count = next_code(tokens, open + 1)
        .filter(|at| *at < close)
        .and_then(|at| match &tokens[at] {
          Tok::Num(text) => int_literal(text),
          _ => None,
        })
        .unwrap_or(0);
      cursor = close + 1;
    }
    fields.push(StructField {
      name: name.clone(),
      type_name: type_name.to_string(),
      columns: 0,
      count,
    });
    let Some(sep) = next_code(tokens, cursor).filter(|at| *at < end) else {
      break;
    };
    if matches!(tokens[sep], Tok::Sym(',')) {
      cursor = sep + 1;
      continue;
    }
    break;
  }
}

/// naga lowers `?:`, `&&`, and `||` to branches, which are not constant
/// expressions, so `const float x = c ? a : b;` failed to compile. A
/// GLSL ES 3.00 global keeps its initializer, and naga failed on such a
/// branch there too. In a `const` declaration and a GLSL ES 3.00 global,
/// `a && b` becomes `all(bvec2(a, b))` and `a || b` becomes `any(...)`. An
/// initializer that is one choice, or a chain of them, becomes `mix` with
/// a boolean selector, which naga folds. naga folds neither `int(bool)` nor an index into a
/// constant matrix, so a boolean choice goes through `float`, and a matrix
/// choice is `a * float(c) + b * (1.0 - float(c))`. A choice inside a
/// larger expression, or of a struct or array, is left as written.
fn fold_constant_initializers(
  tokens: &[Tok],
  essl3: bool,
) -> Result<Vec<Tok>, String> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut parens = 0i32;
  let mut depth = 0i32;
  let mut index = 0;
  // The type of each `const` vector or matrix declared so far.
  let mut constants: HashMap<String, TypeKind> = HashMap::new();
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => parens += 1,
      Tok::Sym(')') => parens -= 1,
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      _ => {}
    }
    let is_const =
      matches!(&tokens[index], Tok::Ident(word) if word == "const");
    let declared = match &tokens[index] {
      Tok::Ident(word) if word == "const" && parens == 0 => {
        next_significant(tokens, index + 1)
          .and_then(|first| declared_type_from(tokens, first))
      }
      Tok::Ident(word)
        if essl3
          && depth == 0
          && parens == 0
          && word != "precision"
          && (is_precision_word(word) || classify_type(word).is_some())
          && prev_significant(tokens, index).is_none_or(|prev| {
            matches!(tokens[prev], Tok::Sym(';' | '}' | '{') | Tok::Line(_))
          }) =>
      {
        declared_type_from(tokens, index)
      }
      _ => None,
    };
    // A function definition is not a declaration.
    let function = declared.as_ref().is_some_and(|(_, cursor)| {
      next_significant(tokens, *cursor)
        .and_then(|name| next_significant(tokens, name + 1))
        .is_some_and(|after| matches!(tokens[after], Tok::Sym('(')))
    });
    let Some((ty, mut cursor)) = declared.filter(|_| !function) else {
      out.push(tokens[index].clone());
      index += 1;
      continue;
    };
    out.extend_from_slice(&tokens[index..cursor]);
    // Each declarator: `name`, `name[...]`, or `name = init`, up to `;`.
    loop {
      let end = const_declarator_end(tokens, cursor);
      let equals = (cursor..end).find(|&at| {
        matches!(tokens[at], Tok::Sym('='))
          && !matches!(tokens.get(at + 1), Some(Tok::Sym('=')))
          && !matches!(
            tokens.get(at.wrapping_sub(1)),
            Some(Tok::Sym('=' | '!' | '<' | '>'))
          )
      });
      let array = (cursor..equals.unwrap_or(end))
        .any(|at| matches!(tokens[at], Tok::Sym('[')));
      if is_const
        && !array
        && let Some(name_at) = next_significant(tokens, cursor)
        && let Tok::Ident(name) = &tokens[name_at]
      {
        constants.insert(name.clone(), ty);
      }
      match equals {
        Some(eq) if !array => {
          out.extend_from_slice(&tokens[cursor..=eq]);
          let init = index_as_swizzle(&tokens[eq + 1..end], &constants);
          let init = logical_as_all_any(&init);
          let init = bool_int_through_float(&init, &constants);
          match ternary_as_mix(&init, &ty) {
            Some(text) => {
              out.push(Tok::Space(" ".to_string()));
              out.extend(tokenize(&text)?);
            }
            None => out.extend(init),
          }
        }
        _ => out.extend_from_slice(&tokens[cursor..end]),
      }
      let Some(sep) = tokens.get(end) else {
        cursor = end;
        break;
      };
      out.push(sep.clone());
      cursor = end + 1;
      if !matches!(sep, Tok::Sym(',')) {
        break;
      }
    }
    index = cursor;
  }
  Ok(out)
}

/// naga panics on a constant index into a constant vector or matrix. `v[1]`
/// becomes `v.y`, a column `m[1]` becomes `(m * vec2(0.0, 1.0))`, and
/// `m[1][0]` reads `.x` of that column.
fn index_as_swizzle(
  init: &[Tok],
  constants: &HashMap<String, TypeKind>,
) -> Vec<Tok> {
  const COMPONENTS: [&str; 4] = ["x", "y", "z", "w"];
  let literal_index = |open: usize| -> Option<(u32, usize)> {
    if !matches!(init.get(open), Some(Tok::Sym('['))) {
      return None;
    }
    let at = next_significant(init, open + 1)?;
    let Tok::Num(text) = &init[at] else {
      return None;
    };
    let close = next_significant(init, at + 1)?;
    matches!(init[close], Tok::Sym(']'))
      .then_some(())
      .and(int_literal(text).map(|value| (value, close)))
  };
  let mut out = Vec::with_capacity(init.len());
  let mut index = 0;
  while index < init.len() {
    let Tok::Ident(name) = &init[index] else {
      out.push(init[index].clone());
      index += 1;
      continue;
    };
    let member = prev_significant(init, index)
      .is_some_and(|prev| matches!(init[prev], Tok::Sym('.')));
    let open = next_significant(init, index + 1);
    let first = open.and_then(literal_index);
    match (constants.get(name).filter(|_| !member), first) {
      (Some(TypeKind::Vector { size, .. }), Some((at, close)))
        if at < u32::from(*size) =>
      {
        out.extend(
          tokenize(&format!("{name}.{}", COMPONENTS[at as usize]))
            .unwrap_or_default(),
        );
        index = close + 1;
      }
      (Some(TypeKind::Matrix { columns, rows }), Some((at, close)))
        if at < u32::from(*columns) =>
      {
        let unit: Vec<&str> = (0..*columns)
          .map(|column| {
            if u32::from(column) == at {
              "1.0"
            } else {
              "0.0"
            }
          })
          .collect();
        let mut text = format!("({name} * vec{columns}({}))", unit.join(", "));
        index = close + 1;
        if let Some((row, close)) =
          next_significant(init, index).and_then(literal_index)
          && row < u32::from(*rows)
        {
          text.push('.');
          text.push_str(COMPONENTS[row as usize]);
          index = close + 1;
        }
        out.extend(tokenize(&text).unwrap_or_default());
      }
      _ => {
        out.push(init[index].clone());
        index += 1;
      }
    }
  }
  out
}

/// naga folds `float(bool)` and not `int(bool)`, so `int(c)` of a boolean
/// is `int(float(c))`.
fn bool_int_through_float(
  init: &[Tok],
  constants: &HashMap<String, TypeKind>,
) -> Vec<Tok> {
  let mut out = Vec::with_capacity(init.len());
  let mut index = 0;
  while index < init.len() {
    let is_int = matches!(&init[index], Tok::Ident(word) if word == "int");
    let open = next_significant(init, index + 1)
      .filter(|at| matches!(init[*at], Tok::Sym('(')));
    let close = open.and_then(|open| matching_close(init, open));
    if let (true, Some(open), Some(close)) = (is_int, open, close)
      && boolean_expr(&init[open + 1..close], constants)
    {
      out.push(init[index].clone());
      out.push(Tok::Sym('('));
      out.push(Tok::Ident("float".to_string()));
      out.push(Tok::Sym('('));
      out.extend(bool_int_through_float(&init[open + 1..close], constants));
      out.push(Tok::Sym(')'));
      out.push(Tok::Sym(')'));
      index = close + 1;
      continue;
    }
    out.push(init[index].clone());
    index += 1;
  }
  out
}

/// An expression that is a boolean by its form: a literal, a `const bool`,
/// a negation, a comparison, or `all` or `any`.
fn boolean_expr(tokens: &[Tok], constants: &HashMap<String, TypeKind>) -> bool {
  let tokens = strip_wrapping_parens(tokens);
  let Some(first) = next_significant(tokens, 0) else {
    return false;
  };
  let single = next_significant(tokens, first + 1).is_none();
  match &tokens[first] {
    Tok::Ident(word) if single => {
      word == "true"
        || word == "false"
        || matches!(constants.get(word), Some(TypeKind::Scalar(Scalar::Bool)))
    }
    Tok::Ident(word) if word == "all" || word == "any" => {
      next_significant(tokens, first + 1)
        .filter(|at| matches!(tokens[*at], Tok::Sym('(')))
        .and_then(|open| matching_close(tokens, open))
        .is_some_and(|close| next_significant(tokens, close + 1).is_none())
    }
    Tok::Sym('!') if !matches!(tokens.get(first + 1), Some(Tok::Sym('='))) => {
      true
    }
    _ => {
      let mut depth = 0i32;
      tokens.iter().enumerate().any(|(at, token)| match token {
        Tok::Sym('(' | '[') => {
          depth += 1;
          false
        }
        Tok::Sym(')' | ']') => {
          depth -= 1;
          false
        }
        Tok::Sym('<' | '>') if depth == 0 => {
          !matches!(tokens.get(at + 1), Some(Tok::Sym('<' | '>')))
            && !matches!(
              tokens.get(at.wrapping_sub(1)),
              Some(Tok::Sym('<' | '>'))
            )
        }
        // `==` or `!=`, not the second `=` of either.
        Tok::Sym('=' | '!') if depth == 0 => {
          matches!(tokens.get(at + 1), Some(Tok::Sym('=')))
            && !matches!(
              tokens.get(at.wrapping_sub(1)),
              Some(Tok::Sym('=' | '!' | '<' | '>'))
            )
        }
        _ => false,
      })
    }
  }
}

/// `a && b` as `all(bvec2(a, b))` and `a || b` as `any(bvec2(a, b))`, which
/// naga folds and which evaluate both sides, as a constant may.
fn logical_as_all_any(init: &[Tok]) -> Vec<Tok> {
  let mut tokens = init.to_vec();
  let mut from = 0;
  while let Some(op) = find_logical(&tokens, from) {
    let min_prec = if op.and { 7 } else { 5 };
    let (Some(left), Some(right)) = (
      expr_start(&tokens, op.start, min_prec),
      parse_expr(&tokens, op.end, min_prec),
    ) else {
      from = op.end;
      continue;
    };
    if left >= op.start || right <= op.end {
      from = op.end;
      continue;
    }
    let mut next = tokens[..left].to_vec();
    next.push(Tok::Ident(if op.and { "all" } else { "any" }.to_string()));
    next.push(Tok::Sym('('));
    next.push(Tok::Ident("bvec2".to_string()));
    next.push(Tok::Sym('('));
    next.extend_from_slice(&tokens[left..op.start]);
    next.push(Tok::Sym(','));
    next.extend_from_slice(&tokens[op.end..right]);
    next.push(Tok::Sym(')'));
    next.push(Tok::Sym(')'));
    next.extend_from_slice(&tokens[right..]);
    tokens = next;
    from = 0;
  }
  tokens
}

/// The type starting at `first`, after its precision, and the index after
/// it.
fn declared_type_from(
  tokens: &[Tok],
  first: usize,
) -> Option<(TypeKind, usize)> {
  let mut type_at = first;
  while matches!(&tokens[type_at], Tok::Ident(word) if is_precision_word(word))
  {
    type_at = next_significant(tokens, type_at + 1)?;
  }
  let Tok::Ident(name) = &tokens[type_at] else {
    return None;
  };
  let ty = classify_type(name)?;
  if matches!(ty, TypeKind::Sampler(_) | TypeKind::Struct) {
    return None;
  }
  // `float[2] x` declares arrays.
  let next = next_significant(tokens, type_at + 1)?;
  if matches!(tokens[next], Tok::Sym('[')) {
    return None;
  }
  Some((ty, type_at + 1))
}

/// The top-level `,` or `;` that ends the declarator starting at `start`.
fn const_declarator_end(tokens: &[Tok], start: usize) -> usize {
  let mut depth = 0i32;
  for (at, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') => depth -= 1,
      Tok::Sym(',' | ';') if depth == 0 => return at,
      _ => {}
    }
  }
  tokens.len()
}

/// `c ? a : b` at the top of `init`, split into its three parts.
fn split_ternary(init: &[Tok]) -> Option<(&[Tok], &[Tok], &[Tok])> {
  let init = strip_wrapping_parens(init);
  let mut depth = 0i32;
  let mut question = None;
  let mut pending = 0;
  for (at, token) in init.iter().enumerate() {
    match token {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') => depth -= 1,
      Tok::Sym('?') if depth == 0 => {
        if question.is_none() {
          question = Some(at);
        } else {
          pending += 1;
        }
      }
      Tok::Sym(':') if depth == 0 && question.is_some() => {
        if pending == 0 {
          let q = question?;
          return Some((&init[..q], &init[q + 1..at], &init[at + 1..]));
        }
        pending -= 1;
      }
      _ => {}
    }
  }
  None
}

fn ternary_as_mix(init: &[Tok], ty: &TypeKind) -> Option<String> {
  let (cond, when_true, when_false) = split_ternary(init)?;
  let branch = |part: &[Tok]| {
    ternary_as_mix(part, ty)
      .unwrap_or_else(|| format!("({})", emit_tokens(part).trim()))
  };
  let c = format!("({})", emit_tokens(cond).trim());
  let (a, b) = (branch(when_true), branch(when_false));
  Some(match *ty {
    TypeKind::Scalar(Scalar::Bool) => {
      format!("(mix(float{b}, float{a}, {c}) != 0.0)")
    }
    TypeKind::Scalar(_) => format!("mix({b}, {a}, {c})"),
    TypeKind::Vector {
      scalar: Scalar::Bool,
      size,
    } => format!("bvec{size}(mix(vec{size}{b}, vec{size}{a}, bvec{size}{c}))"),
    TypeKind::Vector { size, .. } => {
      format!("mix({b}, {a}, bvec{size}{c})")
    }
    TypeKind::Matrix { .. } => {
      format!("({a} * float{c} + {b} * (1.0 - float{c}))")
    }
    TypeKind::Sampler(_) | TypeKind::Struct => return None,
  })
}

/// Each struct varying's name and its struct's definition.
type StructVaryings = Vec<(String, String)>;

/// A vertex output or fragment input of a struct type.
struct StructVarying {
  /// The qualifiers through the type, and the declaration's end after `;`.
  start: usize,
  end: usize,
  qualifiers: Vec<Tok>,
  name: String,
  id: usize,
  type_name: String,
  /// Each field's declared type, name, and array length.
  fields: Vec<(String, String, Option<u32>)>,
  /// The struct's definition, compared with the other stage's.
  definition: String,
}

/// naga gives each field of a struct varying the next location, so a
/// matrix field, which takes several, overlaps the next field, and naga
/// rejects a matrix in an interface. Every struct varying also took
/// location 0 next to the other varyings. GLSL ES 3.00 allows only
/// scalars, vectors, and matrices in one, so each field becomes its own
/// varying `yz_<v>_<f>`. `v.f` names that varying, a whole read builds
/// the struct, and `v = value;` assigns each field.
fn flatten_struct_varyings(
  tokens: &[Tok],
  plan: &Plan,
  stage: Stage,
) -> Result<(Vec<Tok>, StructVaryings), String> {
  let wanted = match stage {
    Stage::Vertex => "out",
    Stage::Fragment => "in",
  };
  let declared = resolve_declarations(tokens, &plan.structs);
  let mut varyings = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Sym('(') => parens += 1,
      Tok::Sym(')') => parens -= 1,
      Tok::Ident(word) if depth == 0 && parens == 0 && word == wanted => {
        if let Some(varying) = struct_varying_at(tokens, index, plan, &declared)
        {
          varyings.push(varying);
        }
      }
      _ => {}
    }
  }
  if varyings.is_empty() {
    return Ok((tokens.to_vec(), Vec::new()));
  }
  let declared_structs = varyings
    .iter()
    .map(|item| (item.name.clone(), item.definition.clone()))
    .collect();
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if let Some(varying) = varyings.iter().find(|item| item.start == index) {
      for (type_name, field, count) in &varying.fields {
        out.extend(varying.qualifiers.iter().cloned());
        out.push(Tok::Space(" ".to_string()));
        out.push(Tok::Ident(type_name.clone()));
        out.push(Tok::Space(" ".to_string()));
        out.push(Tok::Ident(format!("yz_{}_{field}", varying.name)));
        if let Some(count) = count {
          out.push(Tok::Sym('['));
          out.push(Tok::Num(count.to_string()));
          out.push(Tok::Sym(']'));
        }
        out.push(Tok::Sym(';'));
        out.push(Tok::Space("\n".to_string()));
      }
      index = varying.end;
      continue;
    }
    let use_of = match &tokens[index] {
      Tok::Ident(_) => declared.uses[index]
        .as_ref()
        .and_then(|found| varyings.iter().find(|item| item.id == found.id)),
      _ => None,
    };
    let Some(varying) = use_of else {
      out.push(tokens[index].clone());
      index += 1;
      continue;
    };
    let after = next_significant(tokens, index + 1);
    if let Some(dot) = after.filter(|at| matches!(tokens[*at], Tok::Sym('.')))
      && let Some(field_at) = next_significant(tokens, dot + 1)
      && let Tok::Ident(field) = &tokens[field_at]
      && varying.fields.iter().any(|(_, name, _)| name == field)
    {
      out.push(Tok::Ident(format!("yz_{}_{field}", varying.name)));
      index = field_at + 1;
      continue;
    }
    let assign = after.filter(|op| {
      matches!(tokens[*op], Tok::Sym('='))
        && !matches!(tokens.get(op + 1), Some(Tok::Sym('=')))
    });
    if let Some(op) = assign
      && statement_starts_before(&out)
    {
      let stop = expression_end(tokens, op + 1, tokens.len());
      if matches!(tokens.get(stop), Some(Tok::Sym(';'))) {
        let value = format!("yz_{}_value", varying.name);
        let mut text = format!("{{ {} {value} = ", varying.type_name);
        text.push_str(&emit_tokens(&tokens[op + 1..stop]));
        text.push(';');
        for (_, field, _) in &varying.fields {
          text.push_str(&format!(
            " yz_{}_{field} = {value}.{field};",
            varying.name
          ));
        }
        text.push_str(" }");
        out.extend(tokenize(&text)?);
        index = stop + 1;
        continue;
      }
    }
    // A whole read builds the struct from its fields.
    out.push(Tok::Ident(varying.type_name.clone()));
    out.push(Tok::Sym('('));
    for (at, (_, field, _)) in varying.fields.iter().enumerate() {
      if at > 0 {
        out.push(Tok::Sym(','));
        out.push(Tok::Space(" ".to_string()));
      }
      out.push(Tok::Ident(format!("yz_{}_{field}", varying.name)));
    }
    out.push(Tok::Sym(')'));
    index += 1;
  }
  Ok((out, declared_structs))
}

fn struct_varying_at(
  tokens: &[Tok],
  io_at: usize,
  plan: &Plan,
  declared: &Declarations,
) -> Option<StructVarying> {
  let start = qualifier_start(tokens, io_at);
  let mut type_at = next_significant(tokens, io_at + 1)?;
  while matches!(&tokens[type_at], Tok::Ident(word) if is_precision_word(word))
  {
    type_at = next_significant(tokens, type_at + 1)?;
  }
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return None;
  };
  let def = plan.structs.iter().find(|def| def.name == *type_name)?;
  let name_at = next_significant(tokens, type_at + 1)?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  let semicolon = next_significant(tokens, name_at + 1)?;
  if !matches!(tokens[semicolon], Tok::Sym(';')) {
    return None;
  }
  let id = declared.uses.get(name_at)?.as_ref()?.id;
  // A two-row matrix field is recorded with its declared type.
  let mut fields = Vec::new();
  for field in struct_field_types(&def.source) {
    let recorded = def.fields.iter().find(|item| item.name == field.name);
    // The source holds a packed matrix as one `vec4` per column. An
    // array of such matrices is left to naga.
    let (type_name, count) = match recorded {
      Some(item) if item.columns > 0 => {
        if field.count != Some(u32::from(item.columns)) {
          return None;
        }
        (item.type_name.clone(), None)
      }
      _ => {
        classify_type(&field.type_name)?;
        (field.type_name, field.count)
      }
    };
    fields.push((type_name, field.name, count));
  }
  if fields.is_empty() {
    return None;
  }
  let mut qualifiers = tokens[start..=io_at].to_vec();
  qualifiers.extend_from_slice(&tokens[io_at + 1..type_at]);
  Some(StructVarying {
    start,
    end: semicolon + 1,
    qualifiers,
    name: name.clone(),
    id,
    type_name: type_name.clone(),
    fields,
    definition: normalize_ws(&def.source),
  })
}

/// A function defined at the top level.
struct TopFunction {
  name: String,
  /// The first token of the return type, with its precision.
  start: usize,
  name_at: usize,
  /// Each parameter's range, `out` or `inout`, and name.
  params: Vec<(usize, usize, bool, String)>,
  body_open: usize,
  body_close: usize,
}

fn top_functions(tokens: &[Tok]) -> Vec<TopFunction> {
  let mut found = Vec::new();
  let mut depth = 0i32;
  let mut index = 0;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(name) if depth == 0 => {
        if let Some(function) = top_function_at(tokens, index, name) {
          index = function.body_close + 1;
          found.push(function);
          continue;
        }
      }
      _ => {}
    }
    index += 1;
  }
  found
}

fn top_function_at(
  tokens: &[Tok],
  name_at: usize,
  name: &str,
) -> Option<TopFunction> {
  let type_at = prev_significant(tokens, name_at)?;
  if !matches!(tokens[type_at], Tok::Ident(_)) {
    return None;
  }
  let mut start = type_at;
  while let Some(prev) = prev_significant(tokens, start)
    && matches!(&tokens[prev], Tok::Ident(word) if is_precision_word(word))
  {
    start = prev;
  }
  let open = next_significant(tokens, name_at + 1)?;
  if !matches!(tokens[open], Tok::Sym('(')) {
    return None;
  }
  let (ranges, close) = call_arg_ranges(tokens, open).ok()?;
  let body_open = next_significant(tokens, close + 1)?;
  if !matches!(tokens[body_open], Tok::Sym('{')) {
    return None;
  }
  let body_close = matching_close(tokens, body_open)?;
  let params = ranges
    .into_iter()
    .filter_map(|(first, stop)| {
      let words: Vec<&String> = tokens[first..stop]
        .iter()
        .filter_map(|token| match token {
          Tok::Ident(word) => Some(word),
          _ => None,
        })
        .collect();
      let out = words
        .iter()
        .any(|word| matches!(word.as_str(), "out" | "inout"));
      let name = tokens[first..stop]
        .iter()
        .rev()
        .scan(0i32, |brackets, token| {
          match token {
            Tok::Sym(']') => *brackets += 1,
            Tok::Sym('[') => *brackets -= 1,
            _ => {}
          }
          Some((*brackets, token))
        })
        .find_map(|(brackets, token)| match token {
          Tok::Ident(word) if brackets == 0 => Some(word.clone()),
          _ => None,
        })?;
      (words.len() > 1 && words[0] != "void")
        .then_some((first, stop, out, name))
    })
    .collect();
  Some(TopFunction {
    name: name.to_string(),
    start,
    name_at,
    params,
    body_open,
    body_close,
  })
}

/// An argument that names a stored field of a struct variable: a two-row
/// matrix or an array. The base range ends before the `.`.
struct PackedArg {
  base: (usize, usize),
  struct_name: String,
  field: StructField,
}

fn packed_field_arg(
  tokens: &[Tok],
  first: usize,
  stop: usize,
  declared: &Declarations,
  plan: &Plan,
) -> Option<PackedArg> {
  let first = next_significant(tokens, first).filter(|at| *at < stop)?;
  if !matches!(tokens[first], Tok::Ident(_)) || prev_is_member(tokens, first) {
    return None;
  }
  let last = (first..stop)
    .rev()
    .find(|at| !matches!(tokens[*at], Tok::Space(_) | Tok::Line(_)))?;
  if field_chain_end(tokens, first) != last + 1 {
    return None;
  }
  let mut type_name = declared.uses.get(first)?.as_ref()?.type_name.clone();
  let mut array = false;
  let mut cursor = first + 1;
  let mut packed = None;
  while let Some(at) = next_significant(tokens, cursor).filter(|at| *at <= last)
  {
    packed = None;
    match tokens[at] {
      Tok::Sym('[') if array => {
        array = false;
        cursor = matching_bracket(tokens, at)? + 1;
      }
      Tok::Sym('.') if !array => {
        let field_at = next_significant(tokens, at + 1)?;
        let Tok::Ident(field_name) = &tokens[field_at] else {
          return None;
        };
        let def = plan.structs.iter().find(|def| def.name == type_name)?;
        let field = def
          .fields
          .iter()
          .find(|field| field.name == *field_name)
          .cloned();
        let found = struct_field_types(&def.source)
          .into_iter()
          .find(|candidate| candidate.name == *field_name)?;
        if let Some(field) = field
          && (field.columns > 0 || field.count > 0)
        {
          packed = Some(PackedArg {
            base: (first, at),
            struct_name: type_name.clone(),
            field,
          });
        }
        type_name = found.type_name;
        array = found.count.is_some();
        cursor = field_at + 1;
      }
      _ => return None,
    }
  }
  packed
}

/// A two-row matrix field and an array field are stored in another type,
/// so neither can be an `out` or `inout` argument. A call that passes one
/// goes through `yz_out_<n>`, defined before the calling function. It takes
/// the struct `inout`, copies the field to a local, calls the function, and
/// copies the local back.
fn wrap_packed_out_arguments(
  tokens: &[Tok],
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  if plan.structs.iter().all(|def| {
    def
      .fields
      .iter()
      .all(|field| field.columns == 0 && field.count == 0)
  }) {
    return Ok(tokens.to_vec());
  }
  let functions = top_functions(tokens);
  let mut defined: HashMap<&str, usize> = HashMap::new();
  for function in &functions {
    *defined.entry(function.name.as_str()).or_default() += 1;
  }
  let declared = resolve_declarations(tokens, &plan.structs);
  let mut out = Vec::with_capacity(tokens.len());
  let mut wrappers = 0usize;
  let mut cursor = 0;
  for caller in &functions {
    out.extend_from_slice(&tokens[cursor..caller.start]);
    let mut body = Vec::new();
    let mut helpers = String::new();
    let mut index = caller.start;
    while index <= caller.body_close {
      let call = match &tokens[index] {
        Tok::Ident(name)
          if index > caller.body_open
            && !prev_is_member(tokens, index)
            && defined.get(name.as_str()) == Some(&1) =>
        {
          functions.iter().find(|function| function.name == *name)
        }
        _ => None,
      };
      let wrapped = match call {
        Some(callee) if callee.params.iter().any(|param| param.2) => {
          wrap_call(tokens, index, callee, &declared, plan, wrappers)?
        }
        _ => None,
      };
      if let Some((source, replacement, next)) = wrapped {
        helpers.push_str(&source);
        body.extend(replacement);
        wrappers += 1;
        index = next;
        continue;
      }
      body.push(tokens[index].clone());
      index += 1;
    }
    if !helpers.is_empty() {
      out.extend(tokenize(&helpers)?);
    }
    out.extend(body);
    cursor = caller.body_close + 1;
  }
  out.extend_from_slice(&tokens[cursor..]);
  Ok(out)
}

/// The wrapper's source, the call that replaces `callee(...)` at `at`, and
/// the index after that call.
fn wrap_call(
  tokens: &[Tok],
  at: usize,
  callee: &TopFunction,
  declared: &Declarations,
  plan: &Plan,
  number: usize,
) -> Result<Option<(String, Vec<Tok>, usize)>, String> {
  let Some(open) = next_significant(tokens, at + 1) else {
    return Ok(None);
  };
  if !matches!(tokens[open], Tok::Sym('(')) {
    return Ok(None);
  }
  let (args, close) = call_arg_ranges(tokens, open)?;
  if args.len() != callee.params.len() {
    return Ok(None);
  }
  let packed: Vec<Option<PackedArg>> = args
    .iter()
    .zip(&callee.params)
    .map(|((first, stop), param)| {
      param
        .2
        .then(|| packed_field_arg(tokens, *first, *stop, declared, plan))
        .flatten()
    })
    .collect();
  if packed.iter().all(Option::is_none) {
    return Ok(None);
  }
  let name = format!("yz_out_{number}");
  let return_type = emit_tokens(&tokens[callee.start..callee.name_at]);
  let void = return_type.trim() == "void";
  let mut params = Vec::new();
  let mut copies_in = Vec::new();
  let mut call_args = Vec::new();
  let mut copies_out = Vec::new();
  let mut replacement = vec![Tok::Ident(name.clone()), Tok::Sym('(')];
  // One struct passed for two fields is one parameter. HLSL copies an
  // `inout` parameter back, so a second copy would undo the first.
  let mut bases: Vec<(String, usize)> = Vec::new();
  let mut wrote = false;
  for (index, (arg, param)) in packed.iter().zip(&callee.params).enumerate() {
    let (first, stop) = args[index];
    let shared = arg.as_ref().and_then(|arg| {
      let text = normalize_ws(&emit_tokens(&tokens[arg.base.0..arg.base.1]));
      match bases.iter().find(|(known, _)| *known == text) {
        Some((_, owner)) => Some(*owner),
        None => {
          bases.push((text, index));
          None
        }
      }
    });
    if shared.is_none() {
      if wrote {
        replacement.push(Tok::Sym(','));
        replacement.push(Tok::Space(" ".to_string()));
      }
      wrote = true;
    }
    match arg {
      Some(arg) => {
        let field = &arg.field;
        let owner = shared.unwrap_or(index);
        if shared.is_none() {
          params.push(format!("inout {} yz_v{index}", arg.struct_name));
        }
        let suffix = if field.columns == 0 {
          format!("[{}]", field.count)
        } else {
          String::new()
        };
        copies_in.push(format!(
          "{} yz_t{index}{suffix} = yz_v{owner}.{};",
          field.type_name, field.name
        ));
        copies_out.push(format!("yz_v{owner}.{} = yz_t{index};", field.name));
        call_args.push(format!("yz_t{index}"));
        if shared.is_none() {
          replacement.extend_from_slice(&tokens[arg.base.0..arg.base.1]);
        }
      }
      None => {
        let mut declaration = tokens[param.0..param.1].to_vec();
        if let Some(name_at) = declaration.iter().rposition(
          |token| matches!(token, Tok::Ident(word) if *word == param.3),
        ) {
          declaration[name_at] = Tok::Ident(format!("yz_a{index}"));
        }
        params.push(emit_tokens(&declaration));
        call_args.push(format!("yz_a{index}"));
        replacement.extend_from_slice(&tokens[first..stop]);
      }
    }
  }
  replacement.push(Tok::Sym(')'));
  let call = format!("{}({})", callee.name, call_args.join(", "));
  let (invoke, finish) = if void {
    (format!("{call};"), String::new())
  } else {
    (
      format!("{return_type} yz_r = {call};"),
      " return yz_r;".to_string(),
    )
  };
  let source = format!(
    "{return_type} {name}({}) {{ {} {invoke} {}{finish} }}\n",
    params.join(", "),
    copies_in.join(" "),
    copies_out.join(" "),
  );
  Ok(Some((source, replacement, close + 1)))
}

fn rewrite_struct_matrix_uses(
  tokens: &[Tok],
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  if plan.structs.iter().all(|def| {
    def
      .fields
      .iter()
      .all(|field| field.columns == 0 && field.count == 0)
  }) {
    return Ok(tokens.to_vec());
  }
  let declared = resolve_declarations(tokens, &plan.structs);
  let context = MatrixFields {
    tokens,
    plan,
    declared: &declared,
  };
  context.rewritten(0, tokens.len())
}

/// The last code in `out` starts a statement: a `;`, a brace, or nothing.
fn statement_starts_before(out: &[Tok]) -> bool {
  out
    .iter()
    .rev()
    .find(|token| !matches!(token, Tok::Space(_) | Tok::Line(_)))
    .is_none_or(|token| matches!(token, Tok::Sym(';' | '{' | '}')))
}

/// `++` or `--` that starts a statement at the end of `out`.
fn statement_prefix_step(out: &[Tok]) -> Option<char> {
  let mut code = out
    .iter()
    .enumerate()
    .rev()
    .filter(|(_, token)| !matches!(token, Tok::Space(_) | Tok::Line(_)));
  let (second_at, second) = code.next()?;
  let (first_at, first) = code.next()?;
  let symbol = match (first, second) {
    (Tok::Sym('+'), Tok::Sym('+')) if first_at + 1 == second_at => '+',
    (Tok::Sym('-'), Tok::Sym('-')) if first_at + 1 == second_at => '-',
    _ => return None,
  };
  statement_starts_before(&out[..first_at]).then_some(symbol)
}

/// A two-row matrix field is stored as `vec4` columns. A read unpacks the
/// field, a write packs the value, and a written column selects `.xy`.
struct MatrixFields<'a> {
  tokens: &'a [Tok],
  plan: &'a Plan,
  declared: &'a Declarations,
}

impl MatrixFields<'_> {
  fn rewritten(&self, start: usize, end: usize) -> Result<Vec<Tok>, String> {
    let mut out = Vec::with_capacity(end.saturating_sub(start));
    let mut index = start;
    while index < end {
      if let Some(next) = self.field_use(index, end, &mut out)? {
        index = next;
        continue;
      }
      if let Some(next) = self.constructor(index, end, &mut out)? {
        index = next;
        continue;
      }
      out.push(self.tokens[index].clone());
      index += 1;
    }
    Ok(out)
  }

  fn struct_def(&self, name: &str) -> Option<&StructDef> {
    self
      .plan
      .structs
      .iter()
      .find(|def| def.name == name && !def.fields.is_empty())
  }

  fn code_before(&self, at: usize, end: usize) -> Option<usize> {
    next_code(self.tokens, at).filter(|at| *at < end)
  }

  fn constructor(
    &self,
    at: usize,
    end: usize,
    out: &mut Vec<Tok>,
  ) -> Result<Option<usize>, String> {
    let tokens = self.tokens;
    let Tok::Ident(name) = &tokens[at] else {
      return Ok(None);
    };
    if prev_code(tokens, at)
      .is_some_and(|prev| matches!(tokens[prev], Tok::Sym('.')))
    {
      return Ok(None);
    }
    let Some(def) = self.struct_def(name) else {
      return Ok(None);
    };
    let Some(open) = self.code_before(at + 1, end) else {
      return Ok(None);
    };
    if !matches!(tokens[open], Tok::Sym('(')) {
      return Ok(None);
    }
    let (args, close) = call_arg_ranges(tokens, open)?;
    if close >= end {
      return Ok(None);
    }
    let pack = args.len() == def.fields.len();
    // The helper copies each array field in by element and packs each
    // two-row matrix itself.
    let make = pack && has_array_field(def);
    if make {
      out.push(Tok::Ident(format!("yz_make_{name}")));
    } else {
      out.push(Tok::Ident(name.clone()));
    }
    out.push(Tok::Sym('('));
    for (index, (start, stop)) in args.into_iter().enumerate() {
      if index > 0 {
        out.push(Tok::Sym(','));
        out.push(Tok::Space(" ".to_string()));
      }
      let rewritten = self.rewritten(start, stop)?;
      let columns = if pack && !make {
        def.fields[index].columns
      } else {
        0
      };
      if columns > 0 {
        out.extend(pack_call(columns, rewritten));
      } else {
        out.extend(rewritten);
      }
    }
    out.push(Tok::Sym(')'));
    Ok(Some(close + 1))
  }

  /// A field access on a struct variable or on the result of a function
  /// that returns a struct.
  fn field_use(
    &self,
    at: usize,
    end: usize,
    out: &mut Vec<Tok>,
  ) -> Result<Option<usize>, String> {
    let tokens = self.tokens;
    let Tok::Ident(name) = &tokens[at] else {
      return Ok(None);
    };
    if prev_code(tokens, at)
      .is_some_and(|prev| matches!(tokens[prev], Tok::Sym('.')))
    {
      return Ok(None);
    }
    let call = self
      .code_before(at + 1, end)
      .filter(|open| matches!(tokens[*open], Tok::Sym('(')));
    let (mut access, mut ty, mut cursor) = if let Some(open) = call {
      let Some(ret) = self.declared.functions.get(name) else {
        return Ok(None);
      };
      if self.struct_def(ret).is_none() {
        return Ok(None);
      }
      let Some(close) = matching_close(tokens, open).filter(|at| *at < end)
      else {
        return Ok(None);
      };
      if !self
        .code_before(close + 1, end)
        .is_some_and(|dot| matches!(tokens[dot], Tok::Sym('.')))
      {
        return Ok(None);
      }
      let mut access = vec![Tok::Ident(name.clone()), Tok::Sym('(')];
      access.extend(self.rewritten(open + 1, close)?);
      access.push(Tok::Sym(')'));
      (access, ret.clone(), close + 1)
    } else {
      // A local, or else a struct uniform the block stores as declared.
      let type_name = match &self.declared.uses[at] {
        Some(declared) => declared.type_name.clone(),
        None => {
          let Some(member) = self.plan.members.iter().find(|member| {
            member.name == *name && member.ty == TypeKind::Struct
          }) else {
            return Ok(None);
          };
          if stored_bool_structs(self.plan).contains(&member.type_name) {
            return Ok(None);
          }
          member.type_name.clone()
        }
      };
      if self.struct_def(&type_name).is_none() {
        return Ok(None);
      }
      (vec![tokens[at].clone()], type_name, at + 1)
    };
    loop {
      if let Some(open) = self.code_before(cursor, end)
        && matches!(tokens[open], Tok::Sym('['))
        && let Some(close) = matching_bracket(tokens, open)
        && close < end
        && self
          .code_before(close + 1, end)
          .is_some_and(|dot| matches!(tokens[dot], Tok::Sym('.')))
      {
        access.push(Tok::Sym('['));
        access.extend(self.rewritten(open + 1, close)?);
        access.push(Tok::Sym(']'));
        cursor = close + 1;
      }
      let Some(dot) = self.code_before(cursor, end) else {
        return Ok(None);
      };
      if !matches!(tokens[dot], Tok::Sym('.')) {
        return Ok(None);
      }
      let Some(field_at) = self.code_before(dot + 1, end) else {
        return Ok(None);
      };
      let Tok::Ident(field_name) = &tokens[field_at] else {
        return Ok(None);
      };
      let Some(field) = self.struct_def(&ty).and_then(|def| {
        def.fields.iter().find(|field| field.name == *field_name)
      }) else {
        return Ok(None);
      };
      if field.columns == 0 && field.count > 0 {
        return self
          .array_use(access, &ty, field_name, field_at + 1, end, out)
          .map(Some);
      }
      access.push(Tok::Sym('.'));
      access.push(Tok::Ident(field_name.clone()));
      if field.columns > 0 {
        let columns = field.columns;
        return self
          .matrix_use(access, columns, field_at + 1, end, out)
          .map(Some);
      }
      if self.struct_def(&field.type_name).is_none() {
        return Ok(None);
      }
      ty = field.type_name.clone();
      cursor = field_at + 1;
    }
  }

  /// An array field read or assigned whole goes through `yz_get_` or
  /// `yz_set_`. An element, `.length()`, or a field of an element keeps
  /// the access. `base` is the struct.
  fn array_use(
    &self,
    base: Vec<Tok>,
    struct_name: &str,
    field: &str,
    next: usize,
    end: usize,
    out: &mut Vec<Tok>,
  ) -> Result<usize, String> {
    let tokens = self.tokens;
    let after = self.code_before(next, end);
    if after.is_some_and(|at| matches!(tokens[at], Tok::Sym('[' | '.'))) {
      out.extend(base);
      out.push(Tok::Sym('.'));
      out.push(Tok::Ident(field.to_string()));
      return Ok(next);
    }
    let assign = after.filter(|op| {
      matches!(tokens[*op], Tok::Sym('='))
        && !matches!(tokens.get(op + 1), Some(Tok::Sym('=')))
    });
    if let Some(op) = assign {
      let stop = expression_end(tokens, op + 1, end);
      out.push(Tok::Ident(format!("yz_set_{struct_name}_{field}")));
      out.push(Tok::Sym('('));
      out.extend(base);
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
      out.extend(self.rewritten(op + 1, stop)?);
      out.push(Tok::Sym(')'));
      return Ok(stop);
    }
    out.push(Tok::Ident(format!("yz_get_{struct_name}_{field}")));
    out.push(Tok::Sym('('));
    out.extend(base);
    out.push(Tok::Sym(')'));
    Ok(next)
  }

  fn matrix_use(
    &self,
    access: Vec<Tok>,
    columns: u8,
    next: usize,
    end: usize,
    out: &mut Vec<Tok>,
  ) -> Result<usize, String> {
    let tokens = self.tokens;
    let after = self.code_before(next, end);
    if let Some(op) = after
      && is_assignment(tokens, op)
    {
      let stop = expression_end(tokens, op + 1, end);
      out.extend(access);
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('='));
      out.push(Tok::Space(" ".to_string()));
      out.extend(pack_call(columns, self.rewritten(op + 1, stop)?));
      return Ok(stop);
    }
    if let Some(op) = after
      && let Tok::Sym(symbol @ ('+' | '-' | '*' | '/')) = tokens[op]
      && matches!(tokens.get(op + 1), Some(Tok::Sym('=')))
      && side_effect_free(&access)
    {
      let stop = expression_end(tokens, op + 2, end);
      let mut value = unpack_call(columns, &access);
      value.push(Tok::Space(" ".to_string()));
      value.push(Tok::Sym(symbol));
      value.push(Tok::Space(" ".to_string()));
      value.push(Tok::Sym('('));
      value.extend(self.rewritten(op + 2, stop)?);
      value.push(Tok::Sym(')'));
      out.extend(access);
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('='));
      out.push(Tok::Space(" ".to_string()));
      out.extend(pack_call(columns, value));
      return Ok(stop);
    }
    // `s.m++;` and `++s.m;` add one to each component. The statement's
    // value is not read, so it becomes a packed assignment.
    let postfix = after.filter(|op| {
      matches!(tokens[*op], Tok::Sym('+' | '-')) && doubled_symbol(tokens, *op)
    });
    let prefix = statement_prefix_step(out);
    let step = match (postfix, prefix) {
      (Some(op), None) => {
        let close = self.code_before(op + 2, end);
        close
          .filter(|at| matches!(tokens[*at], Tok::Sym(';')))
          .and_then(|_| {
            statement_starts_before(out).then_some((tokens[op].clone(), op + 2))
          })
      }
      (None, Some(symbol)) => after
        .filter(|at| matches!(tokens[*at], Tok::Sym(';')))
        .map(|_| (Tok::Sym(symbol), next)),
      _ => None,
    };
    if let Some((Tok::Sym(symbol), stop)) = step
      && side_effect_free(&access)
    {
      if prefix.is_some() {
        let keep = out
          .iter()
          .rposition(|token| matches!(token, Tok::Sym('+' | '-')))
          .unwrap_or(out.len())
          .saturating_sub(1);
        out.truncate(keep);
      }
      let mut value = unpack_call(columns, &access);
      value.push(Tok::Space(" ".to_string()));
      value.push(Tok::Sym(symbol));
      value.push(Tok::Space(" ".to_string()));
      value.push(Tok::Num("1.0".to_string()));
      out.extend(access);
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('='));
      out.push(Tok::Space(" ".to_string()));
      out.extend(pack_call(columns, value));
      return Ok(stop);
    }
    if let Some(open) = after
      && matches!(tokens[open], Tok::Sym('['))
      && let Some(close) = matching_bracket(tokens, open)
      && close < end
      && self.column_is_written(close + 1, end)
    {
      out.extend(access);
      out.push(Tok::Sym('['));
      out.extend(self.rewritten(open + 1, close)?);
      out.push(Tok::Sym(']'));
      let selects = self
        .code_before(close + 1, end)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('.' | '[')));
      if !selects {
        out.push(Tok::Sym('.'));
        out.push(Tok::Ident("xy".to_string()));
      }
      return Ok(close + 1);
    }
    out.extend(unpack_call(columns, &access));
    Ok(next)
  }

  /// `m[1] = v`, `m[1].x += 1.0`, or `m[1]++` after the column index.
  fn column_is_written(&self, mut cursor: usize, end: usize) -> bool {
    let tokens = self.tokens;
    loop {
      let Some(at) = self.code_before(cursor, end) else {
        return false;
      };
      match &tokens[at] {
        Tok::Sym('.') => {
          let Some(field) = self.code_before(at + 1, end) else {
            return false;
          };
          cursor = field + 1;
        }
        Tok::Sym('[') => {
          let Some(close) = matching_bracket(tokens, at) else {
            return false;
          };
          cursor = close + 1;
        }
        Tok::Sym(symbol @ ('+' | '-' | '*' | '/')) => {
          let next = tokens.get(at + 1);
          return matches!(next, Some(Tok::Sym('=')))
            || (matches!(symbol, '+' | '-')
              && matches!(next, Some(Tok::Sym(following)) if following == symbol));
        }
        _ => return is_assignment(tokens, at),
      }
    }
  }
}

/// An access with no call, increment, or assignment can be evaluated twice.
fn side_effect_free(access: &[Tok]) -> bool {
  !access.iter().enumerate().any(|(index, token)| match token {
    Tok::Sym('(' | '=') => true,
    Tok::Sym(symbol @ ('+' | '-')) => {
      matches!(access.get(index + 1), Some(Tok::Sym(next)) if next == symbol)
    }
    _ => false,
  })
}

/// The end of the assignment value that starts at `start`: the `;`, `,`,
/// or closing bracket at its own depth.
fn expression_end(tokens: &[Tok], start: usize, end: usize) -> usize {
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().take(end).skip(start) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') => {
        if depth == 0 {
          return index;
        }
        depth -= 1;
      }
      Tok::Sym(';' | ',') if depth == 0 => return index,
      _ => {}
    }
  }
  end
}

/// The token range of each argument of the call whose `(` is at `open`,
/// and the index of its `)`.
fn call_arg_ranges(
  tokens: &[Tok],
  open: usize,
) -> Result<(Vec<(usize, usize)>, usize), String> {
  let mut args = Vec::new();
  let mut start = open + 1;
  let mut depth = 0i32;
  let blank = |from: usize, to: usize| {
    tokens[from..to]
      .iter()
      .all(|token| matches!(token, Tok::Space(_)))
  };
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth == 0 => {
        if !blank(start, index) {
          args.push((start, index));
        }
        return Ok((args, index));
      }
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(',') if depth == 0 => {
        args.push((start, index));
        start = index + 1;
      }
      _ => {}
    }
  }
  Err("unbalanced function call".to_string())
}

fn parse_struct(
  tokens: &[Tok],
  at: usize,
  macros: &HashMap<String, MacroDef>,
) -> Result<ParsedStruct, String> {
  let name_at = next_significant(tokens, at + 1)
    .ok_or_else(|| "expected a struct name".to_string())?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return Err("expected a struct name".to_string());
  };
  let name = name.clone();
  let open = next_significant(tokens, name_at + 1)
    .ok_or_else(|| "expected '{' after a struct name".to_string())?;
  if !matches!(tokens[open], Tok::Sym('{')) {
    return Err("expected '{' after a struct name".to_string());
  }
  let close = matching_close(tokens, open)
    .ok_or_else(|| "unbalanced struct".to_string())?;
  // The struct is emitted above the shader, before `#define` lines that
  // originally preceded it. Resolve branches here, where those macros are
  // already defined. An unknown condition stays in the text.
  let span = &tokens[at..=close];
  // The body is not in the later scan. Desktop GLSL accepts
  // `struct A { struct B { int x; } b; }`, and GLSL ES does not.
  reject_embedded_struct(span, macros)?;
  let resolved =
    splice_struct_conditionals(span, macros).unwrap_or_else(|| span.to_vec());
  let resolved = fold_array_lengths(&resolved, macros);
  // The declaration leaves the token stream, so the later scan cannot see a
  // field. `struct Foo { int _webgl_bar; };` never names that field again.
  reject_webgl_reserved(&resolved)?;
  let (resolved, samplers, sampler_only) =
    strip_struct_samplers(&resolved, macros)?;
  let (resolved, fields) = rewrite_struct_matrix_fields(&resolved)?;
  let mut source = emit_tokens(&resolved);
  source.push(';');
  source.push('\n');
  let def = StructDef {
    name: name.clone(),
    source,
    samplers,
    sampler_only,
    fields,
  };
  let after = next_significant(tokens, close + 1)
    .ok_or_else(|| "expected ';' after a struct".to_string())?;
  if matches!(tokens[after], Tok::Sym(';')) {
    return Ok(ParsedStruct {
      def,
      instances: Vec::new(),
      next: after + 1,
    });
  }
  let mut instances = vec![Tok::Ident(name), Tok::Space(" ".to_string())];
  let mut cursor = close + 1;
  while cursor < tokens.len() {
    instances.push(tokens[cursor].clone());
    if matches!(tokens[cursor], Tok::Sym(';')) {
      instances.push(Tok::Space("\n".to_string()));
      return Ok(ParsedStruct {
        def,
        instances,
        next: cursor + 1,
      });
    }
    cursor += 1;
  }
  Err("expected ';' after a struct".to_string())
}

fn ident_is(tokens: &[Tok], index: usize, name: &str) -> bool {
  matches!(tokens.get(index), Some(Tok::Ident(text)) if text == name)
}

fn next_code(tokens: &[Tok], mut index: usize) -> Option<usize> {
  while index < tokens.len() {
    if !matches!(tokens[index], Tok::Space(_) | Tok::Line(_)) {
      return Some(index);
    }
    index += 1;
  }
  None
}

fn copy_through(tokens: &[Tok], out: &mut Vec<Tok>, from: usize, to: usize) {
  out.extend(tokens[from..to].iter().cloned());
}

/// naga keeps a variable declared as an `if`, `else`, or `while` statement
/// in the enclosing block. GLSL scopes that variable to the statement, so
/// the declaration is wrapped in braces. An assignment statement is left as it
/// is, which keeps a dangling `else` attached to the inner `if`.
fn brace_unbraced_declarations(tokens: &[Tok]) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if ident_is(tokens, index, "if") {
      index = rewrite_if(tokens, index, &mut out);
    } else if ident_is(tokens, index, "while") {
      index = rewrite_while(tokens, index, &mut out);
    } else {
      out.push(tokens[index].clone());
      index += 1;
    }
  }
  out
}

fn rewrite_if(tokens: &[Tok], mut index: usize, out: &mut Vec<Tok>) -> usize {
  out.push(tokens[index].clone());
  index += 1;
  let Some(open) = next_code(tokens, index) else {
    copy_through(tokens, out, index, tokens.len());
    return tokens.len();
  };
  if !matches!(tokens[open], Tok::Sym('(')) {
    return index;
  }
  let Some(close) = matching_close(tokens, open) else {
    copy_through(tokens, out, index, tokens.len());
    return tokens.len();
  };
  copy_through(tokens, out, index, close + 1);
  index = rewrite_controlled(tokens, close + 1, out);
  let Some(else_at) = next_code(tokens, index) else {
    copy_through(tokens, out, index, tokens.len());
    return tokens.len();
  };
  if !ident_is(tokens, else_at, "else") {
    return index;
  }
  copy_through(tokens, out, index, else_at + 1);
  rewrite_controlled(tokens, else_at + 1, out)
}

/// `while (c) body`. The `while` of a `do` loop ends in `;`, which is
/// copied as an empty statement.
fn rewrite_while(
  tokens: &[Tok],
  mut index: usize,
  out: &mut Vec<Tok>,
) -> usize {
  out.push(tokens[index].clone());
  index += 1;
  let Some(open) = next_code(tokens, index) else {
    copy_through(tokens, out, index, tokens.len());
    return tokens.len();
  };
  if !matches!(tokens[open], Tok::Sym('(')) {
    return index;
  }
  let Some(close) = matching_close(tokens, open) else {
    copy_through(tokens, out, index, tokens.len());
    return tokens.len();
  };
  copy_through(tokens, out, index, close + 1);
  rewrite_controlled(tokens, close + 1, out)
}

fn rewrite_controlled(
  tokens: &[Tok],
  mut index: usize,
  out: &mut Vec<Tok>,
) -> usize {
  let Some(at) = next_code(tokens, index) else {
    copy_through(tokens, out, index, tokens.len());
    return tokens.len();
  };
  copy_through(tokens, out, index, at);
  index = at;
  if ident_is(tokens, index, "if") {
    return rewrite_if(tokens, index, out);
  }
  if ident_is(tokens, index, "while") {
    return rewrite_while(tokens, index, out);
  }
  if matches!(tokens[index], Tok::Sym('{')) {
    return rewrite_block(tokens, index, out);
  }
  if declaration_starts(tokens, index) {
    out.push(Tok::Sym('{'));
    out.push(Tok::Space(" ".to_string()));
    index = copy_until_semicolon(tokens, index, out);
    out.push(Tok::Space(" ".to_string()));
    out.push(Tok::Sym('}'));
    return index;
  }
  copy_until_semicolon(tokens, index, out)
}

fn rewrite_block(
  tokens: &[Tok],
  mut index: usize,
  out: &mut Vec<Tok>,
) -> usize {
  out.push(tokens[index].clone());
  index += 1;
  let mut depth = 1i32;
  while index < tokens.len() && depth > 0 {
    if ident_is(tokens, index, "if") {
      index = rewrite_if(tokens, index, out);
      continue;
    }
    if ident_is(tokens, index, "while") {
      index = rewrite_while(tokens, index, out);
      continue;
    }
    match &tokens[index] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      _ => {}
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  index
}

fn declaration_starts(tokens: &[Tok], mut index: usize) -> bool {
  for _ in 0..3 {
    let Tok::Ident(name) = &tokens[index] else {
      return false;
    };
    if matches!(
      name.as_str(),
      "const" | "lowp" | "mediump" | "highp" | "invariant"
    ) {
      let Some(next) = next_code(tokens, index + 1) else {
        return false;
      };
      index = next;
      continue;
    }
    let Some(after) = next_code(tokens, index + 1) else {
      return false;
    };
    // A built-in type, or a struct name followed by the declared name.
    if classify_type(name).is_none() {
      return matches!(tokens[after], Tok::Ident(_))
        && !matches!(
          name.as_str(),
          "return" | "else" | "case" | "do" | "discard" | "break" | "continue"
        );
    }
    return !matches!(tokens[after], Tok::Sym('('));
  }
  false
}

fn copy_until_semicolon(
  tokens: &[Tok],
  mut index: usize,
  out: &mut Vec<Tok>,
) -> usize {
  let mut parens = 0i32;
  let mut braces = 0i32;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => parens += 1,
      Tok::Sym(')') => parens -= 1,
      Tok::Sym('{') => braces += 1,
      Tok::Sym('}') => braces -= 1,
      Tok::Sym(';') if parens == 0 && braces == 0 => {
        out.push(tokens[index].clone());
        return index + 1;
      }
      _ => {}
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  index
}

/// Desktop GLSL nests one structure inside another. GLSL ES section 4.1.8
/// does not, including a definition that a macro expands to. A branch the
/// preprocessor deletes does not count.
fn reject_embedded_struct(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
) -> Result<(), String> {
  let mut macros = macros.clone();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  for token in tokens {
    if let Tok::Line(text) = token {
      apply_directive(text, &mut macros, &mut conds)?;
      continue;
    }
    if !cond_live(&conds) {
      continue;
    }
    match token {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(name) if name == "struct" && depth > 0 => {
        return Err("a struct cannot contain a struct definition".to_string());
      }
      _ => {}
    }
  }
  Ok(())
}

/// Drops preprocessor branches inside a struct when every condition can be
/// evaluated. `None` leaves the original text, directives included.
fn splice_struct_conditionals(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
) -> Option<Vec<Tok>> {
  let mut macros = macros.clone();
  let mut frames = Vec::new();
  let mut out = Vec::new();
  for token in tokens {
    let Tok::Line(text) = token else {
      if cond_live(&frames) {
        out.push(token.clone());
      }
      continue;
    };
    let Some(name) = directive_name(text) else {
      if cond_live(&frames) {
        out.push(token.clone());
      }
      continue;
    };
    if !struct_directive_known(
      name,
      directive_body(text).unwrap_or(""),
      &macros,
      &frames,
    ) {
      return None;
    }
    apply_directive(text, &mut macros, &mut frames).ok()?;
  }
  if frames.is_empty() { Some(out) } else { None }
}

fn struct_directive_known(
  name: &str,
  body: &str,
  macros: &HashMap<String, MacroDef>,
  frames: &[CondFrame],
) -> bool {
  match name {
    "define" | "undef" | "else" | "endif" => true,
    "ifdef" | "ifndef" => first_ident(body).is_some(),
    "if" => eval_pp(body, macros).is_some(),
    "elif" => match frames.last() {
      Some(frame) if frame.unknown || !frame.parent_live || frame.seen => true,
      Some(_) => eval_pp(body, macros).is_some(),
      None => false,
    },
    _ => false,
  }
}

struct ParsedUniform {
  kind: UniformKind,
  next: usize,
}

enum UniformKind {
  Loose(Vec<Member>),
  Block {
    name: String,
    instance: Option<String>,
    members: Vec<BlockMember>,
  },
}

fn parse_declarators(
  tokens: &[Tok],
  type_at: usize,
  type_name: &str,
  ty: TypeKind,
  macros: &HashMap<String, MacroDef>,
) -> Result<ParsedUniform, String> {
  let mut decls = Vec::new();
  let mut cursor = type_at + 1;
  // GLSL ES 3.00 `uniform float[4] a, b;` makes every name an array.
  let mut type_count = None;
  if let Some(bracket) = next_significant(tokens, cursor)
    && matches!(tokens[bracket], Tok::Sym('['))
  {
    let (length, close) =
      uniform_array_length(tokens, bracket, tokens.len(), macros)?;
    type_count = Some(length);
    cursor = close + 1;
  }
  loop {
    let name_at = next_significant(tokens, cursor)
      .ok_or_else(|| "expected a uniform name".to_string())?;
    let Tok::Ident(name) = &tokens[name_at] else {
      return Err("expected a uniform name".to_string());
    };
    let name = name.clone();
    // A uniform is removed from the token stream, so the later declaration
    // walk never sees this name. `gl_FragColor` is a built-in use, not a
    // uniform.
    if name.starts_with("gl_") {
      return Err(format!("reserved identifier {name}"));
    }
    cursor = name_at + 1;
    let mut count = type_count.unwrap_or(1);
    let mut array = type_count.is_some();
    if let Some(bracket) = next_significant(tokens, cursor)
      && matches!(tokens[bracket], Tok::Sym('['))
    {
      if array {
        return Err("an array of arrays is not allowed".to_string());
      }
      array = true;
      let (length, close) =
        uniform_array_length(tokens, bracket, tokens.len(), macros)?;
      count = length;
      cursor = close + 1;
    }
    decls.push(Member {
      name,
      type_name: type_name.to_string(),
      ty,
      count,
      active: count,
      array,
    });
    let sep = next_significant(tokens, cursor)
      .ok_or_else(|| "expected ';' after uniform".to_string())?;
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(';') => {
        return Ok(ParsedUniform {
          kind: UniformKind::Loose(decls),
          next: sep + 1,
        });
      }
      _ => return Err("expected ';' after uniform".to_string()),
    }
  }
}

/// The active prefix of an array uniform. A non-literal index keeps `count`.
fn limit_active_arrays(members: &mut [Member], vertex: &str, fragment: &str) {
  let Ok(vertex_tokens) = tokenize(vertex) else {
    return;
  };
  let Ok(fragment_tokens) = tokenize(fragment) else {
    return;
  };
  for member in members.iter_mut() {
    if !member.array || member.count <= 1 || member.ty == TypeKind::Struct {
      continue;
    }
    let vertex_use = array_index_use(&vertex_tokens, &member.name);
    let fragment_use = array_index_use(&fragment_tokens, &member.name);
    if let Some(active) =
      combined_active(vertex_use, fragment_use, member.count)
    {
      member.active = active;
    }
  }
}

enum IndexUse {
  None,
  Dynamic,
  Max(u32),
}

fn combined_active(
  vertex: IndexUse,
  fragment: IndexUse,
  declared: u32,
) -> Option<u32> {
  let max = match (vertex, fragment) {
    (IndexUse::Dynamic, _) | (_, IndexUse::Dynamic) => return None,
    (IndexUse::None, IndexUse::None) => return None,
    (IndexUse::Max(index), IndexUse::None)
    | (IndexUse::None, IndexUse::Max(index)) => index,
    (IndexUse::Max(left), IndexUse::Max(right)) => left.max(right),
  };
  Some(max.saturating_add(1).min(declared).max(1))
}

fn array_index_use(tokens: &[Tok], name: &str) -> IndexUse {
  let mut max_index: Option<u32> = None;
  let mut i = 0;
  while i < tokens.len() {
    let Tok::Ident(ident) = &tokens[i] else {
      i += 1;
      continue;
    };
    if ident != name || prev_is_declaration(tokens, i) {
      i += 1;
      continue;
    }
    // A use without an index, such as an argument or an assignment of the
    // whole array, reads every element.
    let Some(open) = next_significant(tokens, i + 1) else {
      return IndexUse::Dynamic;
    };
    if !matches!(tokens[open], Tok::Sym('[')) {
      return IndexUse::Dynamic;
    }
    let Some(close) = matching_bracket(tokens, open) else {
      return IndexUse::Dynamic;
    };
    match literal_index(&tokens[open + 1..close]) {
      Some(index) => {
        max_index = Some(max_index.map_or(index, |current| current.max(index)));
      }
      None => return IndexUse::Dynamic,
    }
    i = close + 1;
  }
  match max_index {
    Some(index) => IndexUse::Max(index),
    None => IndexUse::None,
  }
}

fn literal_index(tokens: &[Tok]) -> Option<u32> {
  let mut significant = tokens
    .iter()
    .filter(|token| !matches!(token, Tok::Space(_)));
  let Tok::Num(text) = significant.next()? else {
    return None;
  };
  if significant.next().is_some() {
    return None;
  }
  int_literal(text)
}

/// The value of a GLSL integer literal: decimal, octal with a leading `0`,
/// or hexadecimal, with an optional `u` suffix. `None` for a float literal
/// or a value past `u32`.
fn int_literal(text: &str) -> Option<u32> {
  let text = text
    .strip_suffix('u')
    .or_else(|| text.strip_suffix('U'))
    .unwrap_or(text);
  let (digits, radix) = if let Some(hex) =
    text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
  {
    (hex, 16)
  } else if text.len() > 1 && text.starts_with('0') {
    (&text[1..], 8)
  } else {
    (text, 10)
  };
  if digits.is_empty() || !digits.chars().all(|ch| ch.is_digit(radix)) {
    return None;
  }
  u32::from_str_radix(digits, radix).ok()
}

/// The length inside the brackets that open at `open`, and the index of
/// the closing bracket. The length is a constant integer expression: a
/// literal, a macro, a global `const int`, or arithmetic on those.
fn uniform_array_length(
  tokens: &[Tok],
  open: usize,
  limit: usize,
  macros: &HashMap<String, MacroDef>,
) -> Result<(u32, usize), String> {
  let close = matching_bracket(tokens, open)
    .filter(|close| *close < limit)
    .ok_or_else(|| "expected ']'".to_string())?;
  let length = &tokens[open + 1..close];
  if length.iter().all(|token| matches!(token, Tok::Space(_))) {
    return Err("expected an array length".to_string());
  }
  let value = const_int_expr(length, macros)
    .ok_or_else(|| "uniform array length must be an integer".to_string())?;
  if value == 0 {
    return Err("uniform array length must be positive".to_string());
  }
  if value < 0 || value > i64::from(u32::MAX) {
    return Err("uniform array length is out of range".to_string());
  }
  Ok((value as u32, close))
}

/// The value of a constant integer expression. Macros expand first, so a
/// global `const int` passed as an object macro takes its value. `None`
/// for a float, a name, or anything else that is not an integer constant.
fn const_int_expr(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
) -> Option<i64> {
  let (expanded, _) =
    expand_token_list(tokens, macros, &mut Vec::new(), &[]).ok()?;
  let expanded = expanded
    .into_iter()
    .map(|token| match token {
      Tok::Num(text) => Tok::Num(
        text
          .strip_suffix(['u', 'U'])
          .map(str::to_string)
          .unwrap_or(text),
      ),
      other => other,
    })
    .collect::<Vec<_>>();
  let terms = pp_terms(&expanded).ok()?;
  if terms.is_empty()
    || terms.iter().any(|term| matches!(term, PpTerm::Name(_)))
  {
    return None;
  }
  let mut pp = Pp {
    terms: &terms,
    at: 0,
    depth: 0,
  };
  let value = pp.binary(0, true).ok()?;
  (pp.at == terms.len()).then_some(value)
}

/// Each live global `const int` or `const uint` whose value is a constant
/// integer expression, as an object macro for array lengths. `#define`
/// lines in `tokens` update `macros` along the way.
fn global_const_ints(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
) -> HashMap<String, MacroDef> {
  let mut walk = macros.clone();
  let mut consts: HashMap<String, MacroDef> = HashMap::new();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Line(text) => {
        let _ = apply_directive(text, &mut walk, &mut conds);
      }
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(word)
        if word == "const" && depth == 0 && cond_live(&conds) =>
      {
        let mut at = next_significant(tokens, i + 1);
        while let Some(index) = at
          && matches!(&tokens[index], Tok::Ident(word) if matches!(word.as_str(), "highp" | "mediump" | "lowp"))
        {
          at = next_significant(tokens, index + 1);
        }
        let integer = at.is_some_and(|index| {
          matches!(&tokens[index], Tok::Ident(word) if word == "int" || word == "uint")
        });
        if !integer {
          i += 1;
          continue;
        }
        let mut cursor = at.unwrap_or(i) + 1;
        while let Some(name_at) = next_significant(tokens, cursor) {
          let Tok::Ident(name) = &tokens[name_at] else {
            break;
          };
          let Some(eq) = next_significant(tokens, name_at + 1) else {
            break;
          };
          if !matches!(tokens[eq], Tok::Sym('=')) {
            break;
          }
          let end = expression_end(tokens, eq + 1, tokens.len());
          let mut scope = walk.clone();
          scope.extend(consts.iter().map(|(k, v)| (k.clone(), v.clone())));
          if let Some(value) = const_int_expr(&tokens[eq + 1..end], &scope) {
            consts.insert(name.clone(), object_macro(&value.to_string()));
          }
          if !matches!(tokens.get(end), Some(Tok::Sym(','))) {
            break;
          }
          cursor = end + 1;
        }
      }
      _ => {}
    }
    i += 1;
  }
  consts
}

fn with_consts(
  macros: &HashMap<String, MacroDef>,
  consts: &HashMap<String, MacroDef>,
) -> HashMap<String, MacroDef> {
  let mut out = macros.clone();
  for (name, value) in consts {
    out.entry(name.clone()).or_insert_with(|| value.clone());
  }
  out
}

/// Replaces each array length in a struct body with its value. The struct
/// is emitted above the shader, before a `const int` the length names.
fn fold_array_lengths(
  tokens: &[Tok],
  macros: &HashMap<String, MacroDef>,
) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut i = 0;
  while i < tokens.len() {
    if matches!(tokens[i], Tok::Sym('['))
      && let Some(close) = matching_bracket(tokens, i)
      && let Some(value) = const_int_expr(&tokens[i + 1..close], macros)
      && value > 0
    {
      out.push(Tok::Sym('['));
      out.push(Tok::Num(value.to_string()));
      out.push(Tok::Sym(']'));
      i = close + 1;
      continue;
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  out
}

/// `uniform struct ...` defines a struct type. A `{` with no name is an
/// unnamed struct. naga rejects that form, so the declaration is given a
/// name and becomes an ordinary struct uniform.
fn uniform_struct_at(tokens: &[Tok], uniform_at: usize) -> Option<usize> {
  let type_at = next_significant(tokens, uniform_at + 1)?;
  let Tok::Ident(name) = &tokens[type_at] else {
    return None;
  };
  (name == "struct").then_some(type_at)
}

fn parse_uniform_struct(
  tokens: &[Tok],
  struct_at: usize,
  macros: &HashMap<String, MacroDef>,
  anon_struct: &mut u32,
) -> Result<ParsedStruct, String> {
  let next = next_significant(tokens, struct_at + 1)
    .ok_or_else(|| "expected a struct name".to_string())?;
  if !matches!(tokens[next], Tok::Sym('{')) {
    return parse_struct(tokens, struct_at, macros);
  }
  let name = format!("yz_anon_{anon_struct}");
  *anon_struct += 1;
  let mut synthetic = Vec::with_capacity(tokens.len() - next + 3);
  synthetic.push(tokens[struct_at].clone());
  synthetic.push(Tok::Space(" ".to_string()));
  synthetic.push(Tok::Ident(name));
  synthetic.extend(tokens[next..].iter().cloned());
  let parsed = parse_struct(&synthetic, 0, macros)?;
  let tail = parsed
    .next
    .checked_sub(3)
    .ok_or_else(|| "expected ';' after a struct".to_string())?;
  Ok(ParsedStruct {
    def: parsed.def,
    instances: parsed.instances,
    next: next + tail,
  })
}

fn parse_uniform(
  tokens: &[Tok],
  uniform_at: usize,
  structs: &[StructDef],
  macros: &HashMap<String, MacroDef>,
) -> Result<ParsedUniform, String> {
  let type_at = next_significant(tokens, uniform_at + 1)
    .ok_or_else(|| "expected a type after uniform".to_string())?;
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return Err("expected a name after uniform".to_string());
  };
  if let Some(ty) = classify_type(type_name) {
    return parse_declarators(tokens, type_at, type_name, ty, macros);
  }
  let name = type_name.clone();
  let open = next_significant(tokens, type_at + 1)
    .ok_or_else(|| "expected '{' in a uniform block".to_string())?;
  if structs.iter().any(|def| def.name == name)
    && !matches!(tokens[open], Tok::Sym('{'))
  {
    return parse_declarators(tokens, type_at, &name, TypeKind::Struct, macros);
  }
  if !matches!(tokens[open], Tok::Sym('{')) {
    return Err(format!("unsupported uniform type {name}"));
  }
  let body_start = open + 1;
  let mut depth = 1i32;
  let mut cursor = body_start;
  while cursor < tokens.len() && depth > 0 {
    match &tokens[cursor] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      _ => {}
    }
    cursor += 1;
  }
  if depth != 0 {
    return Err("unbalanced uniform block".to_string());
  }
  let members = block_members(tokens, body_start, cursor - 1, macros)?;
  let mut instance = None;
  if let Some(at) = next_significant(tokens, cursor)
    && let Tok::Ident(name) = &tokens[at]
  {
    instance = Some(name.clone());
    cursor = at + 1;
  }
  let end = next_significant(tokens, cursor)
    .ok_or_else(|| "expected ';' after a uniform block".to_string())?;
  if !matches!(tokens[end], Tok::Sym(';')) {
    return Err("expected ';' after a uniform block".to_string());
  }
  Ok(ParsedUniform {
    kind: UniformKind::Block {
      name,
      instance,
      members,
    },
    next: end + 1,
  })
}

/// Types and names inside a uniform block. Qualifiers are skipped.
/// Types and names inside a uniform block, one per declarator. Qualifiers
/// are skipped. An array length that is not a constant is an error.
fn block_members(
  tokens: &[Tok],
  start: usize,
  end: usize,
  macros: &HashMap<String, MacroDef>,
) -> Result<Vec<BlockMember>, String> {
  let mut members = Vec::new();
  let mut i = start;
  // The matrix layout of the declaration being read.
  let mut row_major = None;
  while i < end {
    let Some(type_at) = next_significant(tokens, i) else {
      break;
    };
    if type_at >= end {
      break;
    }
    let Tok::Ident(type_name) = &tokens[type_at] else {
      i = type_at + 1;
      continue;
    };
    // A name that is not a type and not a qualifier names a struct.
    let ty = match classify_type(type_name) {
      Some(TypeKind::Sampler(_)) => {
        return Err(format!("a uniform block cannot hold {type_name}"));
      }
      Some(ty) => ty,
      None if is_precision_word(type_name) => {
        i = type_at + 1;
        continue;
      }
      None if type_name == "layout" => {
        let Some(open) = next_significant(tokens, type_at + 1)
          .filter(|at| matches!(tokens[*at], Tok::Sym('(')))
        else {
          return Err("expected '(' after layout".to_string());
        };
        let close = matching_close(tokens, open)
          .ok_or_else(|| "unbalanced layout qualifier".to_string())?;
        if let Some(major) = layout_major(&tokens[open + 1..close]) {
          row_major = Some(major);
        }
        i = close + 1;
        continue;
      }
      None => TypeKind::Struct,
    };
    let mut cursor = type_at + 1;
    // `float[2] a, b;` makes every name an array.
    let mut type_count = None;
    if let Some(bracket) = next_significant(tokens, cursor)
      .filter(|at| *at < end && matches!(tokens[*at], Tok::Sym('[')))
    {
      let (length, close) = uniform_array_length(tokens, bracket, end, macros)?;
      type_count = Some(length);
      cursor = close + 1;
    }
    loop {
      let Some(name_at) =
        next_significant(tokens, cursor).filter(|at| *at < end)
      else {
        return Err("expected a uniform block member name".to_string());
      };
      let Tok::Ident(name) = &tokens[name_at] else {
        return Err("expected a uniform block member name".to_string());
      };
      cursor = name_at + 1;
      let mut count = type_count.unwrap_or(0);
      if let Some(bracket) = next_significant(tokens, cursor)
        .filter(|at| *at < end && matches!(tokens[*at], Tok::Sym('[')))
      {
        if type_count.is_some() {
          return Err("an array of arrays is not allowed".to_string());
        }
        let (length, close) =
          uniform_array_length(tokens, bracket, end, macros)?;
        count = length;
        cursor = close + 1;
      }
      members.push(BlockMember {
        name: name.clone(),
        ty,
        type_name: type_name.clone(),
        count,
        row_major,
      });
      let Some(sep) = next_significant(tokens, cursor).filter(|at| *at < end)
      else {
        return Err("expected ';' after a uniform block member".to_string());
      };
      match tokens[sep] {
        Tok::Sym(',') => cursor = sep + 1,
        Tok::Sym(';') => {
          i = sep + 1;
          row_major = None;
          break;
        }
        _ => {
          return Err("expected ';' after a uniform block member".to_string());
        }
      }
    }
  }
  Ok(members)
}

struct LoweredSyntax {
  tokens: Vec<Tok>,
  frag_color: bool,
  /// The identifier `gl_FragColor` was written. `gl_FragData[0]` does not set this.
  wrote_frag_color: bool,
  /// A live `gl_FragData` index is not a constant from 0 through 3.
  frag_data_array: bool,
  /// Any live `gl_FragData` was rewritten.
  frag_data: bool,
  /// Bit `n` is set when `gl_FragData[n]` is used for `n` of 1, 2, or 3.
  frag_data_mask: u8,
  needs_modf: bool,
  needs_matrix_comp: bool,
  /// A unary minus of an operand whose type is not known calls `yz_neg`.
  needs_negate: bool,
}

struct GlobalNames {
  functions: HashSet<String>,
  attributes: HashSet<String>,
  varyings: HashSet<String>,
  structs: HashSet<String>,
}

struct DeclHead {
  type_at: usize,
  name_at: usize,
  constant: bool,
  attribute: bool,
  varying: bool,
  storage: bool,
  function: bool,
}

/// naga keeps a global initializer only when it can lift the expression to a
/// constant, and it lowers `?:` to statements. GLSL ES 1.00 on WebGL allows a
/// global initializer to read uniforms and other globals. Those assignments
/// run at the start of `main`, after the initializer is checked.
fn relocate_essl1_global_initializers(
  tokens: Vec<Tok>,
  draw_buffers: bool,
  structs: &[StructDef],
) -> Result<Vec<Tok>, String> {
  let mut names = scan_global_names(&tokens, draw_buffers)?;
  // A global `struct` is hoisted out of this token stream. Its name still
  // starts a declaration such as `S s = us`.
  for def in structs {
    names.structs.insert(def.name.clone());
  }
  let main_end = main_body(&tokens, draw_buffers).map(|body| body.end);
  let has_main = main_end.is_some();
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut out = Vec::with_capacity(tokens.len());
  let mut moved = Vec::new();
  // Declarations after `main` whose initializers moved into it. Each is
  // declared before `main` so the assignment sees it.
  let mut late = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    if cond_live(&conds)
      && depth == 0
      && parens == 0
      && !continues_decl(&tokens, i, &names.structs)
      && let Some(split) = split_global_initializer(&tokens, i, &names)?
      && has_main
    {
      if main_end.is_some_and(|end| i > end) && !split.moved.is_empty() {
        late.extend(split.kept);
        late.push(Tok::Space("\n".to_string()));
      } else {
        out.extend(split.kept);
      }
      moved.extend(split.moved);
      i = split.next;
      continue;
    }
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    out.push(tokens[i].clone());
    i += 1;
  }
  if moved.is_empty() {
    return Ok(out);
  }
  let Some(body) = main_body(&out, draw_buffers) else {
    return Ok(out);
  };
  let mut with_main = Vec::with_capacity(out.len() + moved.len() * 4);
  if late.is_empty() {
    with_main.extend_from_slice(&out[..body.start]);
  } else {
    // `void main ( ) {`: the return type starts the definition.
    let head = prev_significant(&out, body.start - 1)
      .and_then(|close| matching_open(&out, close))
      .and_then(|open| prev_significant(&out, open))
      .and_then(|name| prev_significant(&out, name))
      .unwrap_or(body.start);
    with_main.extend_from_slice(&out[..head]);
    with_main.extend(late);
    with_main.extend_from_slice(&out[head..body.start]);
  }
  for (name, init) in moved {
    with_main.push(Tok::Space("\n".to_string()));
    with_main.push(Tok::Ident(name));
    with_main.push(Tok::Space(" ".to_string()));
    with_main.push(Tok::Sym('='));
    with_main.push(Tok::Space(" ".to_string()));
    with_main.extend(init);
    with_main.push(Tok::Sym(';'));
  }
  with_main.extend_from_slice(&out[body.start..]);
  Ok(with_main)
}

fn scan_global_names(
  tokens: &[Tok],
  draw_buffers: bool,
) -> Result<GlobalNames, String> {
  let mut names = GlobalNames {
    functions: HashSet::new(),
    attributes: HashSet::new(),
    varyings: HashSet::new(),
    structs: HashSet::new(),
  };
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
      i += 1;
      continue;
    }
    if cond_live(&conds) && depth == 0 && parens == 0 {
      if let Tok::Ident(word) = &tokens[i]
        && word == "struct"
        && let Some(at) = next_significant(tokens, i + 1)
        && let Tok::Ident(struct_name) = &tokens[at]
      {
        names.structs.insert(struct_name.clone());
      } else if !continues_decl(tokens, i, &names.structs)
        && let Some(head) = decl_head(tokens, i, &names.structs)
      {
        if head.function {
          if let Tok::Ident(name) = &tokens[head.name_at] {
            names.functions.insert(name.clone());
          }
        } else if head.attribute {
          record_decl_names(tokens, head.name_at, &mut names.attributes);
        } else if head.varying {
          record_decl_names(tokens, head.name_at, &mut names.varyings);
        }
      }
    }
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    i += 1;
  }
  Ok(names)
}

fn continues_decl(
  tokens: &[Tok],
  index: usize,
  structs: &HashSet<String>,
) -> bool {
  let Some(prev) = prev_significant(tokens, index) else {
    return false;
  };
  let Tok::Ident(word) = &tokens[prev] else {
    return false;
  };
  is_decl_qualifier(word)
    || word == "void"
    || word == "struct"
    || classify_type(word).is_some()
    || structs.contains(word)
}

fn decl_head(
  tokens: &[Tok],
  index: usize,
  structs: &HashSet<String>,
) -> Option<DeclHead> {
  let mut at = index;
  let mut constant = false;
  let mut attribute = false;
  let mut varying = false;
  let mut storage = false;
  let mut guard = 0u8;
  let type_at = loop {
    guard += 1;
    if guard > 8 {
      return None;
    }
    let Tok::Ident(word) = tokens.get(at)? else {
      return None;
    };
    if is_decl_qualifier(word) {
      constant |= word == "const";
      attribute |= word == "attribute";
      varying |= word == "varying";
      storage |= matches!(
        word.as_str(),
        "uniform" | "attribute" | "varying" | "in" | "out" | "inout"
      );
      at = next_significant(tokens, at + 1)?;
      continue;
    }
    if !is_type_name(word, structs) {
      return None;
    }
    break at;
  };
  let name_at = next_significant(tokens, type_at + 1)?;
  if !matches!(tokens.get(name_at), Some(Tok::Ident(_))) {
    return None;
  }
  let after = next_significant(tokens, name_at + 1)?;
  Some(DeclHead {
    type_at,
    name_at,
    constant,
    attribute,
    varying,
    storage,
    function: matches!(tokens.get(after), Some(Tok::Sym('('))),
  })
}

fn is_type_name(name: &str, structs: &HashSet<String>) -> bool {
  name == "void" || classify_type(name).is_some() || structs.contains(name)
}

fn record_decl_names(
  tokens: &[Tok],
  mut name_at: usize,
  names: &mut HashSet<String>,
) {
  loop {
    let Tok::Ident(name) = &tokens[name_at] else {
      return;
    };
    names.insert(name.clone());
    let spec = array_spec_end(tokens, name_at + 1);
    let cursor = if matches!(tokens.get(spec), Some(Tok::Sym('='))) {
      initializer_end(tokens, spec + 1)
    } else {
      spec
    };
    if !matches!(tokens.get(cursor), Some(Tok::Sym(','))) {
      return;
    }
    let Some(next) = next_significant(tokens, cursor + 1) else {
      return;
    };
    name_at = next;
  }
}

struct SplitInit {
  kept: Vec<Tok>,
  moved: Vec<(String, Vec<Tok>)>,
  next: usize,
}

fn split_global_initializer(
  tokens: &[Tok],
  index: usize,
  names: &GlobalNames,
) -> Result<Option<SplitInit>, String> {
  let Some(head) = decl_head(tokens, index, &names.structs) else {
    return Ok(None);
  };
  if head.function || head.storage || head.constant {
    return Ok(None);
  }
  let Tok::Ident(type_name) = &tokens[head.type_at] else {
    return Ok(None);
  };
  if is_float_type(type_name) && integer_float_initializer(tokens, head.type_at)
  {
    return Err("an integer cannot initialize a float".to_string());
  }
  let mut name_at = head.name_at;
  let mut cursor = index;
  let mut kept = Vec::new();
  let mut moved = Vec::new();
  loop {
    let Tok::Ident(name) = &tokens[name_at] else {
      return Ok(None);
    };
    let name = name.clone();
    let spec = array_spec_end(tokens, name_at + 1);
    if matches!(tokens.get(spec), Some(Tok::Sym('='))) {
      let init_end = initializer_end(tokens, spec + 1);
      reject_global_initializer(tokens, spec + 1, init_end, names)?;
      kept.extend_from_slice(&tokens[cursor..spec]);
      let mut init = tokens[spec + 1..init_end].to_vec();
      while matches!(init.first(), Some(Tok::Space(_))) {
        init.remove(0);
      }
      moved.push((name, init));
      cursor = init_end;
    } else {
      kept.extend_from_slice(&tokens[cursor..spec]);
      cursor = spec;
    }
    if matches!(tokens.get(cursor), Some(Tok::Sym(','))) {
      let Some(next) = next_significant(tokens, cursor + 1) else {
        return Ok(None);
      };
      kept.extend_from_slice(&tokens[cursor..next]);
      cursor = next;
      name_at = next;
      continue;
    }
    if matches!(tokens.get(cursor), Some(Tok::Sym(';'))) {
      kept.push(tokens[cursor].clone());
      if moved.is_empty() {
        return Ok(None);
      }
      return Ok(Some(SplitInit {
        kept,
        moved,
        next: cursor + 1,
      }));
    }
    return Ok(None);
  }
}

fn array_spec_end(tokens: &[Tok], mut index: usize) -> usize {
  while let Some(at) = next_significant(tokens, index) {
    if !matches!(tokens.get(at), Some(Tok::Sym('['))) {
      return at;
    }
    let mut depth = 0i32;
    index = at;
    while index < tokens.len() {
      match &tokens[index] {
        Tok::Sym('[') => depth += 1,
        Tok::Sym(']') => {
          depth -= 1;
          if depth == 0 {
            index += 1;
            break;
          }
        }
        _ => {}
      }
      index += 1;
    }
  }
  tokens.len()
}

fn initializer_end(tokens: &[Tok], mut index: usize) -> usize {
  let mut paren = 0i32;
  let mut bracket = 0i32;
  let mut brace = 0i32;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') if paren > 0 => paren -= 1,
      Tok::Sym('[') => bracket += 1,
      Tok::Sym(']') if bracket > 0 => bracket -= 1,
      Tok::Sym('{') => brace += 1,
      Tok::Sym('}') if brace > 0 => brace -= 1,
      Tok::Sym(',' | ';') if paren == 0 && bracket == 0 && brace == 0 => {
        return index;
      }
      _ => {}
    }
    index += 1;
  }
  index
}

fn reject_global_initializer(
  tokens: &[Tok],
  start: usize,
  end: usize,
  names: &GlobalNames,
) -> Result<(), String> {
  let mut index = start;
  while index < end {
    if is_update(tokens, index) || is_assignment(tokens, index) {
      return Err("a global initializer cannot assign a global".to_string());
    }
    if let Tok::Ident(name) = &tokens[index] {
      let field = prev_significant(tokens, index)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')));
      if !field {
        let call = next_significant(tokens, index + 1)
          .is_some_and(|at| at < end && matches!(tokens[at], Tok::Sym('(')));
        if call && texture_kind(name).is_some() {
          return Err(
            "a global initializer cannot call a texture function".to_string(),
          );
        }
        if call && names.functions.contains(name) {
          return Err(
            "a global initializer cannot call a user function".to_string(),
          );
        }
        if !call
          && (names.attributes.contains(name) || names.varyings.contains(name))
        {
          return Err(
            "a global initializer cannot read an attribute or a varying"
              .to_string(),
          );
        }
        if !call && name.starts_with("gl_") && !builtin_constant(name) {
          return Err(
            "a global initializer cannot read a built-in variable".to_string(),
          );
        }
      }
    }
    index += 1;
  }
  Ok(())
}

fn is_update(tokens: &[Tok], index: usize) -> bool {
  let Tok::Sym(op) = tokens[index] else {
    return false;
  };
  if op != '+' && op != '-' {
    return false;
  }
  matches!(tokens.get(index + 1), Some(Tok::Sym(next)) if *next == op)
}

fn is_assignment(tokens: &[Tok], index: usize) -> bool {
  if !matches!(tokens.get(index), Some(Tok::Sym('='))) {
    return false;
  }
  if matches!(tokens.get(index + 1), Some(Tok::Sym('='))) {
    return false;
  }
  match prev_significant(tokens, index) {
    Some(prev) => !matches!(tokens[prev], Tok::Sym('=' | '!' | '<' | '>')),
    None => true,
  }
}

fn builtin_constant(name: &str) -> bool {
  name == "gl_DepthRange"
    || name == "gl_MaxDrawBuffers"
    || essl1_builtin_limit(name).is_some()
}

/// GLSL ES 1.00 implementation constants. The integers are the values
/// `getParameter` reports for the matching limit. naga has no `gl_Max*`
/// variables, so a live use is replaced with the integer.
fn essl1_builtin_limit(name: &str) -> Option<u32> {
  Some(match name {
    "gl_MaxVertexUniformVectors" | "gl_MaxFragmentUniformVectors" => 256,
    "gl_MaxVaryingVectors" => 8,
    "gl_MaxVertexAttribs" => vertex_attrib_limit(),
    "gl_MaxTextureImageUnits" => texture_unit_limits().0,
    "gl_MaxVertexTextureImageUnits" => texture_unit_limits().1,
    "gl_MaxCombinedTextureImageUnits" => texture_unit_limits().2,
    _ => return None,
  })
}

fn vertex_attrib_limit() -> u32 {
  device_limits().vertex_attribs
}

fn texture_unit_limits() -> (u32, u32, u32) {
  device_limits().texture_units
}

/// Limits of the calling thread's WebGL device. The compiler thread has no
/// device, so `on_compiler_stack` copies these into it.
#[derive(Clone, Copy)]
struct DeviceLimits {
  vertex_attribs: u32,
  texture_units: (u32, u32, u32),
}

fn device_limits() -> DeviceLimits {
  if let Some(limits) = COMPILER_LIMITS.with(std::cell::Cell::get) {
    return limits;
  }
  crate::gpu::with_gpu(|gpu| DeviceLimits {
    vertex_attribs: gpu.max_vertex_attribs,
    texture_units: (
      gpu.max_fragment_textures,
      gpu.max_vertex_textures,
      gpu.max_combined_textures,
    ),
  })
  .unwrap_or_else(|| DeviceLimits {
    vertex_attribs: 8,
    texture_units: crate::texture::unit_limits(8),
  })
}

/// The variable declared by a `for` initializer is in scope for the body.
/// `for (int i = 0; i < 10; i++) { int i = 1; }` is one scope in GLSL ES.
/// A nested block may declare the name again.
fn reject_for_init_scope(
  tokens: &[Tok],
  draw_buffers: bool,
) -> Result<(), String> {
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if cond_live(&conds)
      && matches!(&tokens[index], Tok::Ident(name) if name == "for")
      && let Some(open) = next_significant(tokens, index + 1)
      && matches!(tokens.get(open), Some(Tok::Sym('(')))
      && let Some(close) = for_header_end(tokens, open)
    {
      let names = for_init_names(tokens, open);
      if let Some(name) = for_body_redeclares(tokens, close, &names) {
        return Err(format!(
          "a for-loop variable {name} is redeclared in its body"
        ));
      }
    }
    index += 1;
  }
  Ok(())
}

fn for_header_end(tokens: &[Tok], open: usize) -> Option<usize> {
  let mut depth = 0i32;
  let mut index = open;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
    index += 1;
  }
  None
}

fn for_init_names(tokens: &[Tok], open: usize) -> HashSet<String> {
  let mut names = HashSet::new();
  let mut depth = 0i32;
  let mut want_name = false;
  let mut index = open + 1;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth == 0 => break,
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(';') if depth == 0 => break,
      Tok::Sym(',') if depth == 0 => want_name = true,
      Tok::Sym('=') if depth == 0 => {
        index = initializer_end(tokens, index + 1);
        continue;
      }
      Tok::Ident(word) if depth == 0 && for_qualifier(word) => {}
      Tok::Ident(word)
        if depth == 0 && !want_name && classify_type(word).is_some() =>
      {
        want_name = true;
      }
      Tok::Ident(word) if depth == 0 && want_name => {
        names.insert(word.clone());
        want_name = false;
      }
      _ => {}
    }
    index += 1;
  }
  names
}

fn for_qualifier(name: &str) -> bool {
  is_decl_qualifier(name) || matches!(name, "highp" | "mediump" | "lowp")
}

fn for_body_redeclares(
  tokens: &[Tok],
  close: usize,
  names: &HashSet<String>,
) -> Option<String> {
  if names.is_empty() {
    return None;
  }
  let body = next_significant(tokens, close + 1)?;
  if matches!(tokens.get(body), Some(Tok::Sym('{'))) {
    return block_redeclares(tokens, body, names);
  }
  statement_redeclares(tokens, body, names)
}

fn block_redeclares(
  tokens: &[Tok],
  brace: usize,
  names: &HashSet<String>,
) -> Option<String> {
  let mut depth = 0i32;
  let mut index = brace;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => {
        depth -= 1;
        if depth == 0 {
          return None;
        }
      }
      Tok::Ident(_) if depth == 1 && statement_starts(tokens, index) => {
        if let Some(name) = statement_redeclares(tokens, index, names) {
          return Some(name);
        }
      }
      _ => {}
    }
    index += 1;
  }
  None
}

fn statement_starts(tokens: &[Tok], index: usize) -> bool {
  prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens.get(at), Some(Tok::Sym('{' | ';' | '}'))))
}

fn statement_redeclares(
  tokens: &[Tok],
  index: usize,
  names: &HashSet<String>,
) -> Option<String> {
  let mut index = index;
  while matches!(tokens.get(index), Some(Tok::Ident(word)) if for_qualifier(word))
  {
    index = next_significant(tokens, index + 1)?;
  }
  let Tok::Ident(word) = &tokens[index] else {
    return None;
  };
  classify_type(word)?;
  let mut name_at = next_significant(tokens, index + 1)?;
  loop {
    let Tok::Ident(name) = &tokens[name_at] else {
      return None;
    };
    if names.contains(name) {
      return Some(name.clone());
    }
    let spec = array_spec_end(tokens, name_at + 1);
    let cursor = if matches!(tokens.get(spec), Some(Tok::Sym('='))) {
      initializer_end(tokens, spec + 1)
    } else {
      spec
    };
    if !matches!(tokens.get(cursor), Some(Tok::Sym(','))) {
      return None;
    }
    name_at = next_significant(tokens, cursor + 1)?;
  }
}

/// A function parameter is in scope for the whole body. The body's own
/// braces do not hide it. A nested block may declare the name again.
fn reject_parameter_scope(
  tokens: &[Tok],
  draw_buffers: bool,
) -> Result<(), String> {
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if cond_live(&conds) {
      match &tokens[index] {
        Tok::Sym('{') => depth += 1,
        Tok::Sym('}') => depth -= 1,
        _ if depth == 0 => {
          if let Some(head) = parse_function_at(tokens, index)? {
            let names: HashSet<String> = head
              .params
              .iter()
              .filter(|param| !param.name.is_empty())
              .map(|param| param.name.clone())
              .collect();
            if !names.is_empty()
              && let Some(body) = next_significant(tokens, head.paren_end + 1)
              && matches!(tokens.get(body), Some(Tok::Sym('{')))
              && let Some(name) = block_redeclares(tokens, body, &names)
            {
              return Err(format!(
                "a function parameter {name} is redeclared in its body"
              ));
            }
          }
        }
        _ => {}
      }
    }
    index += 1;
  }
  Ok(())
}

struct FunctionBody {
  name: String,
  /// Parameter types, which tell overloads apart.
  types: Vec<String>,
  open: usize,
  close: usize,
}

/// GLSL ES does not allow recursion. naga's analyzer panics on a cycle.
fn reject_recursion(
  tokens: &[Tok],
  draw_buffers: bool,
  structs: &[StructDef],
) -> Result<(), String> {
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut funcs = Vec::new();
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if cond_live(&conds) {
      match &tokens[index] {
        Tok::Sym('{') => depth += 1,
        Tok::Sym('}') => depth -= 1,
        _ if depth == 0 => {
          if let Some(body) = function_body_at(tokens, index)? {
            funcs.push(body);
          }
        }
        _ => {}
      }
    }
    index += 1;
  }
  let names: HashSet<String> =
    funcs.iter().map(|func| func.name.clone()).collect();
  // A node is one overload. A call to an overloaded name has an edge to
  // each overload its argument types allow.
  let node =
    |func: &FunctionBody| format!("{}({})", func.name, func.types.join(","));
  let declared = resolve_declarations(tokens, structs);
  let mut edges: HashMap<String, Vec<String>> = HashMap::new();
  // The brace can sit in the live arm of a signature `#if`, with `#endif`
  // after it. The condition stack has to stay the file's stack.
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if cond_live(&conds)
      && let Some(func) = funcs
        .iter()
        .find(|func| index > func.open && index < func.close)
      && let Tok::Ident(name) = &tokens[index]
      && names.contains(name)
      && !prev_is_member(tokens, index)
      && next_significant(tokens, index + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      let candidates: Vec<&FunctionBody> =
        funcs.iter().filter(|callee| callee.name == *name).collect();
      let args = next_significant(tokens, index + 1)
        .and_then(|open| call_arg_ranges(tokens, open).ok())
        .map(|(ranges, _)| {
          ranges
            .iter()
            .map(|&(start, end)| {
              simple_expr_type(tokens, start, end, &declared)
            })
            .collect::<Vec<_>>()
        });
      for callee in candidates {
        let allowed = candidates_len_one(&funcs, name)
          || args.as_ref().is_none_or(|args| {
            args.len() == callee.types.len()
              && args
                .iter()
                .zip(&callee.types)
                .all(|(arg, param)| arg.as_ref().is_none_or(|arg| arg == param))
          });
        if allowed {
          edges.entry(node(func)).or_default().push(node(callee));
        }
      }
    }
    index += 1;
  }
  if let Some(name) = recursive_call(&edges) {
    let name = name.split('(').next().unwrap_or(&name).to_string();
    return Err(format!("function {name} calls itself"));
  }
  Ok(())
}

fn candidates_len_one(funcs: &[FunctionBody], name: &str) -> bool {
  funcs.iter().filter(|func| func.name == name).count() == 1
}

/// The type of a literal, a constructor, a variable, or a swizzle of a
/// vector variable. Other expressions have no type here.
fn simple_expr_type(
  tokens: &[Tok],
  start: usize,
  end: usize,
  declared: &Declarations,
) -> Option<String> {
  let first = next_significant(tokens, start).filter(|at| *at < end)?;
  let last = (start..end)
    .rev()
    .find(|at| !matches!(tokens[*at], Tok::Space(_)))?;
  if matches!(tokens[first], Tok::Sym('('))
    && matching_close(tokens, first) == Some(last)
  {
    return simple_expr_type(tokens, first + 1, last, declared);
  }
  match &tokens[first] {
    Tok::Num(text) => {
      let unsigned = matches!(
        tokens.get(first + 1),
        Some(Tok::Ident(suffix)) if suffix == "u" || suffix == "U"
      );
      let tail = if unsigned { first + 1 } else { first };
      if tail != last {
        return None;
      }
      Some(
        if unsigned {
          "uint"
        } else if is_float_literal(text) {
          "float"
        } else {
          "int"
        }
        .to_string(),
      )
    }
    Tok::Ident(word)
      if (word == "true" || word == "false") && first == last =>
    {
      Some("bool".to_string())
    }
    Tok::Ident(word) => {
      if let Some(open) = next_significant(tokens, first + 1)
        && matches!(tokens[open], Tok::Sym('('))
      {
        let close = matching_close(tokens, open)?;
        return (close == last && classify_type(word).is_some())
          .then(|| word.clone());
      }
      let type_name = declared.uses.get(first)?.as_ref()?.type_name.clone();
      if first == last {
        return Some(type_name);
      }
      // `v.xy` of a vector.
      let dot = next_significant(tokens, first + 1)?;
      let field = next_significant(tokens, dot + 1)?;
      if !matches!(tokens[dot], Tok::Sym('.')) || field != last {
        return None;
      }
      let Tok::Ident(swizzle) = &tokens[field] else {
        return None;
      };
      let Some(TypeKind::Vector { scalar, .. }) = classify_type(&type_name)
      else {
        return None;
      };
      let width = swizzle_width(swizzle)?;
      let (scalar_name, prefix) = match scalar {
        Scalar::Float => ("float", "vec"),
        Scalar::Int => ("int", "ivec"),
        Scalar::Uint => ("uint", "uvec"),
        Scalar::Bool => ("bool", "bvec"),
      };
      Some(if width == 1 {
        scalar_name.to_string()
      } else {
        format!("{prefix}{width}")
      })
    }
    _ => None,
  }
}

fn function_body_at(
  tokens: &[Tok],
  at: usize,
) -> Result<Option<FunctionBody>, String> {
  if let Some(head) = parse_function_at(tokens, at)? {
    return Ok(defined_body(tokens, &head.name, head.paren_end));
  }
  Ok(user_function_body(tokens, at))
}

fn defined_body(
  tokens: &[Tok],
  name: &str,
  paren_end: usize,
) -> Option<FunctionBody> {
  let open = next_significant(tokens, paren_end + 1)?;
  if !matches!(tokens[open], Tok::Sym('{')) {
    return None;
  }
  let close = closing_delimiter(tokens, open, '{', '}')?;
  let paren_at = matching_open(tokens, paren_end)?;
  let types = parameter_names(&tokens[paren_at + 1..paren_end])
    .into_iter()
    .map(|(_, _, type_name)| type_name)
    .collect();
  Some(FunctionBody {
    name: name.to_string(),
    types,
    open,
    close,
  })
}

/// `parse_function_at` only sees a built-in or `void` return. A struct
/// return is still a function, and a recursive one panics in naga too.
fn user_function_body(tokens: &[Tok], at: usize) -> Option<FunctionBody> {
  let Tok::Ident(type_name) = &tokens[at] else {
    return None;
  };
  if classify_type(type_name).is_some()
    || matches!(
      type_name.as_str(),
      "void"
        | "uniform"
        | "attribute"
        | "varying"
        | "struct"
        | "precision"
        | "layout"
        | "const"
        | "in"
        | "out"
        | "inout"
        | "if"
        | "while"
        | "for"
        | "do"
        | "else"
        | "return"
        | "discard"
    )
  {
    return None;
  }
  let name_at = next_significant(tokens, at + 1)?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  if classify_type(name).is_some() {
    return None;
  }
  let paren_at = next_significant(tokens, name_at + 1)?;
  if !matches!(tokens[paren_at], Tok::Sym('(')) {
    return None;
  }
  let paren_end = closing_delimiter(tokens, paren_at, '(', ')')?;
  defined_body(tokens, name, paren_end)
}

fn closing_delimiter(
  tokens: &[Tok],
  open: usize,
  open_ch: char,
  close_ch: char,
) -> Option<usize> {
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(open) {
    match token {
      Tok::Sym(ch) if *ch == open_ch => depth += 1,
      Tok::Sym(ch) if *ch == close_ch => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

struct FunctionProto {
  name: String,
  /// Parameter types, which tell overloads apart.
  types: Vec<String>,
  start: usize,
  end: usize,
  calls: Vec<String>,
}

fn head_types(tokens: &[Tok], head: &ParsedFn) -> Vec<String> {
  let Some(open) = matching_open(tokens, head.paren_end) else {
    return Vec::new();
  };
  parameter_names(&tokens[open + 1..head.paren_end])
    .into_iter()
    .map(|(_, _, type_name)| type_name)
    .collect()
}

/// Puts a callee's prototype before the caller. naga's function index is
/// the prototype order, and its validator reads only functions it has
/// already finished.
fn order_function_prototypes(tokens: Vec<Tok>) -> Vec<Tok> {
  let Ok(protos) = collect_function_prototypes(&tokens) else {
    return tokens;
  };
  if protos.len() < 2 {
    return tokens;
  }
  let first = protos[0].start;
  let last = protos.iter().map(|proto| proto.end).max().unwrap_or(first);
  if tokens[first..=last]
    .iter()
    .any(|token| matches!(token, Tok::Line(_)))
  {
    return tokens;
  }
  let order = callee_first(&protos);
  if order.iter().enumerate().all(|(index, slot)| *slot == index) {
    return tokens;
  }
  let mut out = Vec::with_capacity(tokens.len() + protos.len());
  let mut index = 0;
  while index < tokens.len() {
    if let Some(slot) = protos.iter().position(|proto| proto.start == index) {
      if index == first {
        for item in &order {
          let proto = &protos[*item];
          out.extend_from_slice(&tokens[proto.start..=proto.end]);
          out.push(Tok::Space("\n".to_string()));
        }
      }
      index = protos[slot].end + 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  out
}

fn collect_function_prototypes(
  tokens: &[Tok],
) -> Result<Vec<FunctionProto>, String> {
  let mut protos = Vec::new();
  let mut defs = Vec::new();
  let mut depth = 0i32;
  let mut at_stmt = true;
  let mut index = 0;
  while index < tokens.len() {
    if matches!(tokens[index], Tok::Space(_) | Tok::Line(_)) {
      index += 1;
      continue;
    }
    match &tokens[index] {
      Tok::Sym('{') => {
        depth += 1;
        at_stmt = true;
        index += 1;
        continue;
      }
      Tok::Sym('}') => {
        depth = depth.saturating_sub(1);
        at_stmt = true;
        index += 1;
        continue;
      }
      Tok::Sym(';') => {
        at_stmt = true;
        index += 1;
        continue;
      }
      _ => {}
    }
    if at_stmt
      && depth == 0
      && let Some(fun) = parse_function_at(tokens, index)?
    {
      let Some(after) = next_significant(tokens, fun.paren_end + 1) else {
        return Err("unbalanced function".to_string());
      };
      if matches!(tokens[after], Tok::Sym(';')) {
        protos.push(FunctionProto {
          types: head_types(tokens, &fun),
          name: fun.name,
          start: index,
          end: after,
          calls: Vec::new(),
        });
        index = after;
        continue;
      }
      if matches!(tokens[after], Tok::Sym('{'))
        && let Some(close) = closing_delimiter(tokens, after, '{', '}')
      {
        defs.push((head_types(tokens, &fun), fun.name, after, close));
        index = after;
        continue;
      }
    }
    at_stmt = false;
    index += 1;
  }
  let names: HashSet<String> =
    protos.iter().map(|proto| proto.name.clone()).collect();
  // GLSL ES has no recursion, so a call to the function's own name is a
  // call to another overload.
  for (types, name, open, close) in defs {
    let mut calls = Vec::new();
    let mut cursor = open + 1;
    while cursor < close {
      if let Tok::Ident(found) = &tokens[cursor]
        && names.contains(found)
        && next_significant(tokens, cursor + 1)
          .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
        && !calls.contains(found)
      {
        calls.push(found.clone());
      }
      cursor += 1;
    }
    for proto in protos
      .iter_mut()
      .filter(|proto| proto.name == name && proto.types == types)
    {
      for call in &calls {
        if !proto.calls.contains(call) {
          proto.calls.push(call.clone());
        }
      }
    }
  }
  Ok(protos)
}

fn callee_first(protos: &[FunctionProto]) -> Vec<usize> {
  let mut incoming = vec![0usize; protos.len()];
  let mut after = vec![Vec::new(); protos.len()];
  for (caller, proto) in protos.iter().enumerate() {
    for name in &proto.calls {
      for (callee, other) in protos.iter().enumerate() {
        if callee != caller && other.name == *name {
          after[callee].push(caller);
          incoming[caller] += 1;
        }
      }
    }
  }
  let mut ready: VecDeque<usize> = incoming
    .iter()
    .enumerate()
    .filter(|(_, count)| **count == 0)
    .map(|(index, _)| index)
    .collect();
  let mut order = Vec::with_capacity(protos.len());
  while let Some(node) = ready.pop_front() {
    order.push(node);
    for caller in &after[node] {
      incoming[*caller] -= 1;
      if incoming[*caller] == 0 {
        ready.push_back(*caller);
      }
    }
  }
  if order.len() == protos.len() {
    order
  } else {
    (0..protos.len()).collect()
  }
}

fn recursive_call(edges: &HashMap<String, Vec<String>>) -> Option<String> {
  let mut stack = HashSet::new();
  let mut seen = HashSet::new();
  for name in edges.keys() {
    if let Some(found) = cycle_from(name, edges, &mut stack, &mut seen) {
      return Some(found);
    }
  }
  None
}

fn cycle_from<'a>(
  name: &'a str,
  edges: &'a HashMap<String, Vec<String>>,
  stack: &mut HashSet<&'a str>,
  seen: &mut HashSet<&'a str>,
) -> Option<String> {
  if !stack.insert(name) {
    return Some(name.to_string());
  }
  if seen.insert(name)
    && let Some(calls) = edges.get(name)
  {
    for callee in calls {
      if let Some(found) = cycle_from(callee, edges, stack, seen) {
        return Some(found);
      }
    }
  }
  stack.remove(name);
  None
}

/// WebGL keeps `std140` and rejects `packed` and `shared` on a uniform block.
fn disallowed_block_layout(tokens: &[Tok], layout_at: usize) -> bool {
  let Some(open) = next_significant(tokens, layout_at + 1) else {
    return false;
  };
  if !matches!(tokens[open], Tok::Sym('(')) {
    return false;
  }
  let Some(close) = matching_close(tokens, open) else {
    return false;
  };
  let disallowed = tokens[open + 1..close].iter().any(|token| {
    matches!(token, Tok::Ident(name) if matches!(name.as_str(), "packed" | "shared"))
  });
  if !disallowed {
    return false;
  }
  let Some(uniform_at) = next_significant(tokens, close + 1) else {
    return false;
  };
  if !matches!(&tokens[uniform_at], Tok::Ident(name) if name == "uniform") {
    return false;
  }
  let mut cursor = uniform_at;
  loop {
    let Some(next) = next_significant(tokens, cursor + 1) else {
      return false;
    };
    match &tokens[next] {
      Tok::Ident(name)
        if matches!(
          name.as_str(),
          "highp" | "mediump" | "lowp" | "centroid"
        ) =>
      {
        cursor = next;
      }
      Tok::Ident(name) if classify_type(name).is_some() => return false,
      Tok::Ident(_) => {
        let Some(after) = next_significant(tokens, next + 1) else {
          return false;
        };
        return matches!(tokens[after], Tok::Sym('{'));
      }
      _ => return false,
    }
  }
}

/// WebGL rejects an array, or a struct that contains an array, as an
/// operand of `?:` or the sequence operator. GLSL ES 3.00 allows both.
/// Desktop GLSL accepts unary plus on a struct. GLSL ES allows only field
/// selection, assignment, and equality.
fn unary_plus_on_struct(
  tokens: &[Tok],
  index: usize,
  scopes: &[AggregateScope],
) -> bool {
  if doubled_symbol(tokens, index)
    || matches!(tokens.get(index + 1), Some(Tok::Sym('=')))
    || follows_expression(tokens, index)
  {
    return false;
  }
  let Some(operand) = next_significant(tokens, index + 1) else {
    return false;
  };
  let end = expr_end(tokens, operand);
  let kind = span_kind(tokens, operand, end, scopes);
  kind.struct_name.is_some() && !kind.array
}

/// A struct as the shader declared it. A two-row matrix field is stored as
/// `vec4 name[columns]`, which is not an array to the shader.
fn declared_struct_tokens(def: &StructDef) -> Result<Vec<Tok>, String> {
  let tokens = tokenize(&def.source)?;
  if def.fields.is_empty() {
    return Ok(tokens);
  }
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Ident(name) = &tokens[index]
      && let Some(field) = def
        .fields
        .iter()
        .find(|field| field.name == *name && field.columns > 0)
      && let Some(open) = next_significant(&tokens, index + 1)
      && matches!(tokens[open], Tok::Sym('['))
      && let Some(close) = matching_bracket(&tokens, open)
    {
      // `vec4` before the name becomes the matrix type.
      if let Some(type_at) = out
        .iter()
        .rposition(|token| matches!(token, Tok::Ident(word) if word == "vec4"))
      {
        out[type_at] = Tok::Ident(field.type_name.clone());
      }
      out.push(tokens[index].clone());
      index = close + 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  Ok(out)
}

fn reject_aggregate_operators(
  tokens: &[Tok],
  language: &Language,
  structs: &[StructDef],
) -> Result<(), String> {
  let mut macros = extension_macros(
    language.draw_buffers,
    language.derivative_macro,
    language.texture_lod_macro,
    language.frag_depth_macro,
  );
  let mut conds = Vec::new();
  let mut scopes = vec![AggregateScope::default()];
  // Global struct bodies are hoisted out of the token stream before this
  // walk. Their fields still decide whether a later operand is an array.
  for def in structs {
    let struct_tokens = declared_struct_tokens(def)?;
    let Some(at) = struct_tokens
      .iter()
      .position(|token| matches!(token, Tok::Ident(name) if name == "struct"))
    else {
      continue;
    };
    consume_struct(&struct_tokens, at, &mut scopes);
  }
  let mut calls = Vec::new();
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    match &tokens[index] {
      Tok::Sym('{') => {
        scopes.push(AggregateScope::default());
      }
      Tok::Sym('}') if scopes.len() > 1 => {
        scopes.pop();
      }
      Tok::Sym('(') => calls.push(paren_is_call(tokens, index)),
      Tok::Sym(')') => {
        calls.pop();
      }
      Tok::Sym('?') => {
        if ternary_operand_is_aggregate(tokens, index, &scopes)? {
          return Err(
            "an array or a struct containing an array cannot be an operand of a ternary or sequence operator"
              .to_string(),
          );
        }
      }
      Tok::Sym(',') if calls.last().copied() == Some(false) => {
        if sequence_operand_is_aggregate(tokens, index, &scopes) {
          return Err(
            "an array or a struct containing an array cannot be an operand of a ternary or sequence operator"
              .to_string(),
          );
        }
      }
      Tok::Sym('+') if unary_plus_on_struct(tokens, index, &scopes) => {
        return Err("a struct cannot use a unary operator".to_string());
      }
      Tok::Ident(name) if name == "struct" => {
        if let Some(next) = consume_struct(tokens, index, &mut scopes) {
          index = next;
          continue;
        }
      }
      Tok::Ident(_) if calls.is_empty() => {
        note_aggregate_declaration(tokens, index, &mut scopes);
      }
      _ => {}
    }
    index += 1;
  }
  Ok(())
}

#[derive(Clone)]
struct Agg {
  array: bool,
  struct_name: Option<String>,
}

impl Agg {
  fn plain() -> Self {
    Self {
      array: false,
      struct_name: None,
    }
  }

  fn is_aggregate(&self, scopes: &[AggregateScope]) -> bool {
    if self.array {
      return true;
    }
    self.struct_name.as_ref().is_some_and(|name| {
      lookup_struct(scopes, name).is_some_and(|info| info.contains_array)
    })
  }
}

struct StructInfo {
  fields: HashMap<String, Agg>,
  contains_array: bool,
}

#[derive(Default)]
struct AggregateScope {
  vars: HashMap<String, Agg>,
  structs: HashMap<String, StructInfo>,
  functions: HashMap<String, Agg>,
}

fn lookup_var<'a>(scopes: &'a [AggregateScope], name: &str) -> Option<&'a Agg> {
  scopes.iter().rev().find_map(|scope| scope.vars.get(name))
}

fn lookup_struct<'a>(
  scopes: &'a [AggregateScope],
  name: &str,
) -> Option<&'a StructInfo> {
  scopes
    .iter()
    .rev()
    .find_map(|scope| scope.structs.get(name))
}

fn lookup_fn<'a>(scopes: &'a [AggregateScope], name: &str) -> Option<&'a Agg> {
  scopes
    .iter()
    .rev()
    .find_map(|scope| scope.functions.get(name))
}

fn paren_is_call(tokens: &[Tok], open: usize) -> bool {
  let Some(prev) = prev_significant(tokens, open) else {
    return false;
  };
  match &tokens[prev] {
    Tok::Ident(name) => is_call_name(name),
    Tok::Sym(']') => true,
    _ => false,
  }
}

fn declaration_context(tokens: &[Tok], index: usize) -> bool {
  let Some(prev) = prev_significant(tokens, index) else {
    return true;
  };
  match &tokens[prev] {
    Tok::Sym(';' | '{' | '}') => true,
    Tok::Ident(name) if is_leading_qualifier(name) => true,
    _ => false,
  }
}

fn is_leading_qualifier(name: &str) -> bool {
  is_decl_qualifier(name)
    || matches!(name, "highp" | "mediump" | "lowp" | "inout")
}

fn note_aggregate_declaration(
  tokens: &[Tok],
  index: usize,
  scopes: &mut [AggregateScope],
) {
  let Tok::Ident(type_name) = &tokens[index] else {
    return;
  };
  if !declaration_context(tokens, index) {
    return;
  }
  let mut base = if classify_type(type_name).is_some() {
    Agg::plain()
  } else if lookup_struct(scopes, type_name).is_some() {
    Agg {
      array: false,
      struct_name: Some(type_name.clone()),
    }
  } else {
    return;
  };
  let Some(mut cursor) = next_significant(tokens, index + 1) else {
    return;
  };
  if matches!(tokens[cursor], Tok::Sym('[')) {
    let Some(close) = matching_forward(tokens, cursor, '[', ']') else {
      return;
    };
    let Some(after) = next_significant(tokens, close + 1) else {
      return;
    };
    if matches!(tokens[after], Tok::Sym('(')) {
      return;
    }
    base.array = true;
    cursor = after;
  }
  record_aggregate_declarators(tokens, cursor, base, scopes);
}

fn record_aggregate_declarators(
  tokens: &[Tok],
  mut name_at: usize,
  base: Agg,
  scopes: &mut [AggregateScope],
) {
  loop {
    let Tok::Ident(name) = &tokens[name_at] else {
      return;
    };
    let name = name.clone();
    let Some(after_name) = next_significant(tokens, name_at + 1) else {
      insert_aggregate(scopes, name, base);
      return;
    };
    if matches!(tokens[after_name], Tok::Sym('(')) {
      if let Some(scope) = scopes.first_mut() {
        scope.functions.insert(name, base);
      }
      return;
    }
    let mut kind = base.clone();
    let mut cursor = after_name;
    if matches!(tokens[cursor], Tok::Sym('[')) {
      kind.array = true;
      let Some(close) = matching_forward(tokens, cursor, '[', ']') else {
        insert_aggregate(scopes, name, kind);
        return;
      };
      cursor = next_significant(tokens, close + 1).unwrap_or(close + 1);
    }
    insert_aggregate(scopes, name, kind);
    if !matches!(tokens.get(cursor), Some(Tok::Sym(','))) {
      return;
    }
    let Some(next) = next_significant(tokens, cursor + 1) else {
      return;
    };
    let Tok::Ident(word) = &tokens[next] else {
      return;
    };
    if classify_type(word).is_some() || is_leading_qualifier(word) {
      return;
    }
    name_at = next;
  }
}

fn insert_aggregate(scopes: &mut [AggregateScope], name: String, kind: Agg) {
  if let Some(scope) = scopes.last_mut() {
    scope.vars.insert(name, kind);
  }
}

fn consume_struct(
  tokens: &[Tok],
  struct_at: usize,
  scopes: &mut [AggregateScope],
) -> Option<usize> {
  if !declaration_context(tokens, struct_at) {
    return None;
  }
  let mut cursor = next_significant(tokens, struct_at + 1)?;
  let mut struct_name = None;
  if let Tok::Ident(name) = &tokens[cursor] {
    struct_name = Some(name.clone());
    cursor = next_significant(tokens, cursor + 1)?;
  }
  if !matches!(tokens[cursor], Tok::Sym('{')) {
    return None;
  }
  let close = matching_close(tokens, cursor)?;
  let info = parse_struct_body(tokens, cursor + 1, close, scopes);
  if let Some(name) = struct_name.clone() {
    scopes.last_mut()?.structs.insert(name, info);
  }
  let after = next_significant(tokens, close + 1)?;
  if matches!(tokens[after], Tok::Ident(_)) {
    let base = Agg {
      array: false,
      struct_name,
    };
    record_aggregate_declarators(tokens, after, base, scopes);
    return semicolon_after(tokens, after);
  }
  matches!(tokens[after], Tok::Sym(';')).then_some(after + 1)
}

fn semicolon_after(tokens: &[Tok], start: usize) -> Option<usize> {
  let mut depth = 0i32;
  let mut index = start;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth > 0 => depth -= 1,
      Tok::Sym(';') if depth == 0 => return Some(index + 1),
      _ => {}
    }
    index += 1;
  }
  None
}

fn parse_struct_body(
  tokens: &[Tok],
  start: usize,
  end: usize,
  scopes: &[AggregateScope],
) -> StructInfo {
  let mut fields = HashMap::new();
  let mut contains_array = false;
  let mut index = start;
  while index < end {
    let Some(at) = next_in(tokens, index, end) else {
      break;
    };
    let Tok::Ident(word) = &tokens[at] else {
      index = at + 1;
      continue;
    };
    if is_leading_qualifier(word) {
      index = at + 1;
      continue;
    }
    let mut base = if classify_type(word).is_some() {
      Agg::plain()
    } else if lookup_struct(scopes, word).is_some() {
      Agg {
        array: false,
        struct_name: Some(word.clone()),
      }
    } else {
      index = at + 1;
      continue;
    };
    let Some(mut cursor) = next_in(tokens, at + 1, end) else {
      break;
    };
    if matches!(tokens[cursor], Tok::Sym('[')) {
      let Some(close) = matching_forward(tokens, cursor, '[', ']') else {
        break;
      };
      base.array = true;
      let Some(after) = next_in(tokens, close + 1, end) else {
        break;
      };
      cursor = after;
    }
    while cursor < end {
      let Tok::Ident(field) = &tokens[cursor] else {
        break;
      };
      let field = field.clone();
      let mut kind = base.clone();
      let Some(after) = next_in(tokens, cursor + 1, end) else {
        if kind.is_aggregate(scopes) {
          contains_array = true;
        }
        fields.insert(field, kind);
        index = end;
        break;
      };
      let mut next = after;
      if matches!(tokens[next], Tok::Sym('[')) {
        kind.array = true;
        let Some(close) = matching_forward(tokens, next, '[', ']') else {
          break;
        };
        next = next_in(tokens, close + 1, end).unwrap_or(end);
      }
      if kind.is_aggregate(scopes) {
        contains_array = true;
      }
      fields.insert(field, kind);
      if matches!(tokens.get(next), Some(Tok::Sym(';'))) {
        index = next + 1;
        break;
      }
      if matches!(tokens.get(next), Some(Tok::Sym(','))) {
        let Some(more) = next_in(tokens, next + 1, end) else {
          index = end;
          break;
        };
        cursor = more;
        continue;
      }
      index = next;
      break;
    }
    if index <= at {
      index = at + 1;
    }
  }
  StructInfo {
    fields,
    contains_array,
  }
}

fn ternary_operand_is_aggregate(
  tokens: &[Tok],
  question: usize,
  scopes: &[AggregateScope],
) -> Result<bool, String> {
  let colon = matching_ternary_colon(tokens, question)
    .ok_or_else(|| "a ternary operator is missing ':'".to_string())?;
  let middle = span_kind(tokens, question + 1, colon, scopes);
  let right_end = expr_end(tokens, colon + 1);
  let right = span_kind(tokens, colon + 1, right_end, scopes);
  Ok(middle.is_aggregate(scopes) || right.is_aggregate(scopes))
}

fn matching_ternary_colon(tokens: &[Tok], question: usize) -> Option<usize> {
  let mut depth = 0i32;
  let mut nested = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(question + 1) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth > 0 => depth -= 1,
      Tok::Sym('?') if depth == 0 => nested += 1,
      Tok::Sym(':') if depth == 0 && nested == 0 => return Some(index),
      Tok::Sym(':') if depth == 0 => nested -= 1,
      _ => {}
    }
  }
  None
}

fn sequence_operand_is_aggregate(
  tokens: &[Tok],
  comma: usize,
  scopes: &[AggregateScope],
) -> bool {
  let (left_start, left_end) = operand_before(tokens, comma);
  let (right_start, right_end) = operand_after(tokens, comma);
  span_kind(tokens, left_start, left_end, scopes).is_aggregate(scopes)
    || span_kind(tokens, right_start, right_end, scopes).is_aggregate(scopes)
}

fn operand_before(tokens: &[Tok], comma: usize) -> (usize, usize) {
  let mut depth = 0i32;
  let mut index = comma;
  while index > 0 {
    index -= 1;
    match &tokens[index] {
      Tok::Sym(')' | ']' | '}') => depth += 1,
      Tok::Sym('(' | '[' | '{') if depth == 0 => {
        return (index + 1, comma);
      }
      Tok::Sym('(' | '[' | '{') => depth -= 1,
      Tok::Sym(',') if depth == 0 => return (index + 1, comma),
      _ => {}
    }
  }
  (0, comma)
}

fn operand_after(tokens: &[Tok], comma: usize) -> (usize, usize) {
  let start = comma + 1;
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth == 0 => return (start, index),
      Tok::Sym(')' | ']' | '}') => depth -= 1,
      Tok::Sym(',' | ';') if depth == 0 => return (start, index),
      _ => {}
    }
  }
  (start, tokens.len())
}

fn expr_end(tokens: &[Tok], start: usize) -> usize {
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth == 0 => return index,
      Tok::Sym(')' | ']' | '}') => depth -= 1,
      Tok::Sym(',' | ';') if depth == 0 => return index,
      _ => {}
    }
  }
  tokens.len()
}

fn span_kind(
  tokens: &[Tok],
  start: usize,
  end: usize,
  scopes: &[AggregateScope],
) -> Agg {
  let Some(first) = next_in(tokens, start, end) else {
    return Agg::plain();
  };
  let Some(last) = prev_in(tokens, first, end) else {
    return Agg::plain();
  };
  if matches!(tokens[first], Tok::Sym('('))
    && matching_forward(tokens, first, '(', ')') == Some(last)
  {
    return span_kind(tokens, first + 1, last, scopes);
  }
  if other_operator(tokens, first, end) {
    return Agg::plain();
  }
  postfix_kind(tokens, first, end, scopes)
}

/// A comparison, arithmetic, or logical operator yields a scalar or a
/// vector. `==` is two `=` tokens, so a bare assignment stays an aggregate
/// when its left side is one.
fn other_operator(tokens: &[Tok], start: usize, end: usize) -> bool {
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().take(end).skip(start) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth > 0 => depth -= 1,
      Tok::Sym(symbol)
        if depth == 0
          && matches!(
            *symbol,
            '+'
              | '-'
              | '*'
              | '/'
              | '%'
              | '<'
              | '>'
              | '!'
              | '&'
              | '|'
              | '^'
              | '~'
          ) =>
      {
        return true;
      }
      Tok::Sym('=') if depth == 0 && equals_is_operator(tokens, index) => {
        return true;
      }
      _ => {}
    }
  }
  false
}

fn equals_is_operator(tokens: &[Tok], index: usize) -> bool {
  let next_is_eq = next_significant(tokens, index + 1)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('=')));
  let prev_is_op = prev_significant(tokens, index).is_some_and(|at| {
    matches!(
      tokens[at],
      Tok::Sym(
        '=' | '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^'
      )
    )
  });
  next_is_eq || prev_is_op
}

fn postfix_kind(
  tokens: &[Tok],
  start: usize,
  end: usize,
  scopes: &[AggregateScope],
) -> Agg {
  let Tok::Ident(name) = &tokens[start] else {
    return Agg::plain();
  };
  let mut cursor = next_in(tokens, start + 1, end);
  if lookup_var(scopes, name).is_none()
    && (classify_type(name).is_some() || lookup_struct(scopes, name).is_some())
  {
    return constructor_kind(tokens, name, cursor, end);
  }
  let mut kind = if let Some(var) = lookup_var(scopes, name) {
    var.clone()
  } else if let Some(at) = cursor
    && matches!(tokens[at], Tok::Sym('('))
    && let Some(result) = lookup_fn(scopes, name)
  {
    cursor = skip_group(tokens, at, end);
    result.clone()
  } else {
    if let Some(at) = cursor
      && matches!(tokens[at], Tok::Sym('('))
    {
      cursor = skip_group(tokens, at, end);
    }
    Agg::plain()
  };
  while let Some(at) = cursor {
    if at >= end {
      break;
    }
    match &tokens[at] {
      Tok::Sym('[') => {
        let Some(close) = matching_forward(tokens, at, '[', ']') else {
          return kind;
        };
        if kind.array {
          kind.array = false;
        } else {
          kind = Agg::plain();
        }
        cursor = next_in(tokens, close + 1, end);
      }
      Tok::Sym('.') => {
        let Some(field_at) = next_in(tokens, at + 1, end) else {
          return Agg::plain();
        };
        let Tok::Ident(field) = &tokens[field_at] else {
          return Agg::plain();
        };
        kind = if kind.array {
          Agg::plain()
        } else if let Some(struct_name) = kind.struct_name.as_deref()
          && let Some(info) = lookup_struct(scopes, struct_name)
          && let Some(field_kind) = info.fields.get(field)
        {
          field_kind.clone()
        } else {
          Agg::plain()
        };
        cursor = next_in(tokens, field_at + 1, end);
      }
      Tok::Sym('(') => {
        kind = Agg::plain();
        cursor = skip_group(tokens, at, end);
      }
      _ => break,
    }
  }
  kind
}

fn constructor_kind(
  tokens: &[Tok],
  name: &str,
  mut cursor: Option<usize>,
  end: usize,
) -> Agg {
  let mut kind = if classify_type(name).is_some() {
    Agg::plain()
  } else {
    Agg {
      array: false,
      struct_name: Some(name.to_string()),
    }
  };
  if let Some(at) = cursor
    && matches!(tokens[at], Tok::Sym('['))
  {
    kind.array = true;
    let Some(close) = matching_forward(tokens, at, '[', ']') else {
      return kind;
    };
    cursor = next_in(tokens, close + 1, end);
  }
  if let Some(at) = cursor
    && matches!(tokens[at], Tok::Sym('('))
  {
    cursor = skip_group(tokens, at, end);
  }
  while let Some(at) = cursor {
    if at >= end {
      break;
    }
    match &tokens[at] {
      Tok::Sym('[') => {
        let Some(close) = matching_forward(tokens, at, '[', ']') else {
          return kind;
        };
        if kind.array {
          kind.array = false;
        } else {
          kind = Agg::plain();
        }
        cursor = next_in(tokens, close + 1, end);
      }
      _ => break,
    }
  }
  kind
}

fn skip_group(tokens: &[Tok], open: usize, end: usize) -> Option<usize> {
  let close = matching_forward(tokens, open, '(', ')')?;
  if close >= end {
    return None;
  }
  next_in(tokens, close + 1, end)
}

fn next_in(tokens: &[Tok], mut index: usize, end: usize) -> Option<usize> {
  while index < end {
    if !matches!(tokens[index], Tok::Space(_) | Tok::Line(_)) {
      return Some(index);
    }
    index += 1;
  }
  None
}

fn prev_in(tokens: &[Tok], start: usize, mut index: usize) -> Option<usize> {
  while index > start {
    index -= 1;
    if !matches!(tokens[index], Tok::Space(_) | Tok::Line(_)) {
      return Some(index);
    }
  }
  None
}

/// A scalar integer on the left of `|`, `&`, or `^` is constructed as the
/// integer vector on the right. `||`, `&&`, and `|=` stay as written.
fn splat_bitwise_scalars(tokens: Vec<Tok>) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if let Some((name, end)) = bitwise_scalar_ctor(&tokens, index) {
      out.push(Tok::Ident(name.to_string()));
      out.push(Tok::Sym('('));
      out.extend_from_slice(&tokens[index..end]);
      out.push(Tok::Sym(')'));
      index = end;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  out
}

fn bitwise_scalar_ctor(
  tokens: &[Tok],
  index: usize,
) -> Option<(&'static str, usize)> {
  let Tok::Num(text) = &tokens[index] else {
    return None;
  };
  if !plain_uint_number(text) {
    return None;
  }
  let unsigned = matches!(
    tokens.get(index + 1),
    Some(Tok::Ident(suffix)) if suffix == "u" || suffix == "U"
  );
  let end = if unsigned { index + 2 } else { index + 1 };
  let op = next_significant(tokens, end)?;
  if !single_bitwise(tokens, op) {
    return None;
  }
  let rhs = next_significant(tokens, op + 1)?;
  let ctor = integer_vector_ctor(tokens, rhs)?;
  if ctor.starts_with('u') != unsigned {
    return None;
  }
  Some((ctor, end))
}

fn single_bitwise(tokens: &[Tok], op: usize) -> bool {
  let Tok::Sym(ch) = tokens[op] else {
    return false;
  };
  if !matches!(ch, '|' | '&' | '^') || doubled_symbol(tokens, op) {
    return false;
  }
  if matches!(tokens.get(op + 1), Some(Tok::Sym('='))) {
    return false;
  }
  if op > 0 && matches!(tokens.get(op - 1), Some(Tok::Sym(prev)) if *prev == ch)
  {
    return false;
  }
  true
}

fn integer_vector_ctor(tokens: &[Tok], index: usize) -> Option<&'static str> {
  let at = if matches!(tokens.get(index), Some(Tok::Sym('('))) {
    next_significant(tokens, index + 1)?
  } else {
    index
  };
  let Tok::Ident(name) = &tokens[at] else {
    return None;
  };
  let open = next_significant(tokens, at + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  match name.as_str() {
    "ivec2" => Some("ivec2"),
    "ivec3" => Some("ivec3"),
    "ivec4" => Some("ivec4"),
    "uvec2" => Some("uvec2"),
    "uvec3" => Some("uvec3"),
    "uvec4" => Some("uvec4"),
    _ => None,
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueWidth {
  Unsigned(u8),
  Other,
}

/// Naga rejects unary minus of `uint` and `uvec`. Subtraction from zero
/// wraps modulo 2^32. A binary minus, `++`, `--`, and `-=` stay as written.
fn lower_uint_negation(tokens: Vec<Tok>, plan: &Plan) -> (Vec<Tok>, bool) {
  let mut negate = false;
  let mut scopes = vec![uniform_widths(plan)];
  let mut pending = HashMap::new();
  let mut paren = 0i32;
  let mut closes = Vec::new();
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    flush_uint_closes(&mut out, &mut closes, index);
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Sym('{') if paren == 0 => {
        scopes.push(std::mem::take(&mut pending));
      }
      Tok::Sym('}') if scopes.len() > 1 => {
        scopes.pop();
      }
      Tok::Sym(';') if paren == 0 => pending.clear(),
      Tok::Ident(_) => {
        note_uint_binding(
          &tokens,
          index,
          paren,
          &mut scopes,
          &mut pending,
          plan,
        );
      }
      _ => {}
    }
    if matches!(tokens[index], Tok::Sym('-'))
      && uint_minus_is_unary(&tokens, index)
      && let Some(start) = next_significant(&tokens, index + 1)
      && let Some((end, size)) = uint_unary(&tokens, start, &pending, &scopes)
    {
      push_uint_negation(&mut out, size);
      closes.push(end);
      index = start;
      continue;
    }
    // An operand whose type is not known here may be unsigned. Inside a
    // function body, outside a constant expression, naga picks the
    // overload.
    if matches!(tokens[index], Tok::Sym('-'))
      && scopes.len() > 1
      && uint_minus_is_unary(&tokens, index)
      && let Some(start) = next_significant(&tokens, index + 1)
      && let Some(end) = untyped_operand_end(&tokens, start, &pending, &scopes)
      && !in_constant_statement(&tokens, index)
    {
      negate = true;
      out.push(Tok::Ident("yz_neg".to_string()));
      out.push(Tok::Sym('('));
      closes.push(end);
      index = start;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  flush_uint_closes(&mut out, &mut closes, index);
  (out, negate)
}

/// The end of a unary operand whose type the name tracking cannot tell: a
/// call, a parenthesized expression, a member or element access, or a
/// name that is not tracked. A literal, a tracked name, and a constructor
/// of a signed type return `None`.
fn untyped_operand_end(
  tokens: &[Tok],
  start: usize,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<usize> {
  let mut end = match &tokens[start] {
    Tok::Sym('(') => matching_close(tokens, start)? + 1,
    Tok::Ident(name) => {
      if let Some(open) = next_significant(tokens, start + 1)
        && matches!(tokens[open], Tok::Sym('('))
      {
        if classify_type(name).is_some() && unsigned_type_size(name).is_none() {
          return None;
        }
        matching_close(tokens, open)? + 1
      } else {
        start + 1
      }
    }
    _ => return None,
  };
  let mut chained = false;
  while let Some(at) = next_significant(tokens, end) {
    match &tokens[at] {
      Tok::Sym('[') => {
        end = matching_bracket(tokens, at)? + 1;
        chained = true;
      }
      Tok::Sym('.') => {
        let field = next_significant(tokens, at + 1)?;
        if !matches!(tokens[field], Tok::Ident(_)) {
          return None;
        }
        end = field + 1;
        chained = true;
      }
      Tok::Sym('+' | '-') if doubled_symbol(tokens, at) => end = at + 2,
      _ => break,
    }
  }
  if let Tok::Ident(name) = &tokens[start]
    && !chained
    && end == start + 1
  {
    let known = pending.contains_key(name)
      || scopes.iter().any(|scope| scope.contains_key(name));
    if known || name.starts_with("gl_") {
      return None;
    }
  }
  Some(end)
}

/// The statement holding `index` declares a constant or is a `case` label.
fn in_constant_statement(tokens: &[Tok], index: usize) -> bool {
  let mut at = index;
  let mut depth = 0i32;
  while at > 0 {
    at -= 1;
    match &tokens[at] {
      Tok::Sym(')' | ']') => depth += 1,
      Tok::Sym('(' | '[') if depth > 0 => depth -= 1,
      Tok::Sym(';' | '{' | '}' | ':') if depth == 0 => return false,
      Tok::Ident(word) if word == "const" || word == "case" => return true,
      _ => {}
    }
  }
  false
}

fn uniform_widths(plan: &Plan) -> HashMap<String, ValueWidth> {
  let mut widths = HashMap::new();
  for member in &plan.members {
    let width = match member.ty {
      TypeKind::Scalar(Scalar::Uint) => ValueWidth::Unsigned(1),
      TypeKind::Vector {
        scalar: Scalar::Uint,
        size,
      } if !member.array => ValueWidth::Unsigned(size),
      _ => ValueWidth::Other,
    };
    widths.insert(member.name.clone(), width);
  }
  widths
}

fn unsigned_type_size(name: &str) -> Option<u8> {
  match name {
    "uint" => Some(1),
    "uvec2" => Some(2),
    "uvec3" => Some(3),
    "uvec4" => Some(4),
    _ => None,
  }
}

fn tracked_width(name: &str, plan: &Plan) -> Option<ValueWidth> {
  if let Some(size) = unsigned_type_size(name) {
    return Some(ValueWidth::Unsigned(size));
  }
  if classify_type(name).is_some()
    || plan.structs.iter().any(|def| def.name == name)
  {
    return Some(ValueWidth::Other);
  }
  None
}

fn flush_uint_closes(
  out: &mut Vec<Tok>,
  closes: &mut Vec<usize>,
  index: usize,
) {
  while closes.last().copied() == Some(index) {
    closes.pop();
    out.push(Tok::Sym(')'));
  }
}

fn push_uint_negation(out: &mut Vec<Tok>, size: u8) {
  out.push(Tok::Sym('('));
  if size <= 1 {
    out.push(Tok::Num("0".to_string()));
    out.push(Tok::Ident("u".to_string()));
  } else {
    out.push(Tok::Ident(format!("uvec{size}")));
    out.push(Tok::Sym('('));
    out.push(Tok::Num("0".to_string()));
    out.push(Tok::Ident("u".to_string()));
    out.push(Tok::Sym(')'));
  }
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Sym('-'));
  out.push(Tok::Space(" ".to_string()));
}

fn note_uint_binding(
  tokens: &[Tok],
  type_at: usize,
  paren: i32,
  scopes: &mut [HashMap<String, ValueWidth>],
  pending: &mut HashMap<String, ValueWidth>,
  plan: &Plan,
) {
  if prev_is_dot(tokens, type_at) {
    return;
  }
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return;
  };
  let Some(type_width) = tracked_width(type_name, plan) else {
    return;
  };
  let Some(mut at) = next_significant(tokens, type_at + 1) else {
    return;
  };
  let mut type_array = false;
  while matches!(tokens.get(at), Some(Tok::Sym('['))) {
    let Some(end) = closing_delimiter(tokens, at, '[', ']') else {
      return;
    };
    type_array = true;
    let Some(next) = next_significant(tokens, end + 1) else {
      return;
    };
    at = next;
  }
  if matches!(tokens.get(at), Some(Tok::Sym('('))) {
    return;
  }
  loop {
    let Tok::Ident(name) = &tokens[at] else {
      return;
    };
    let Some(mut cursor) = next_significant(tokens, at + 1) else {
      insert_width(scopes, pending, paren, name, type_width, type_array);
      return;
    };
    if matches!(tokens.get(cursor), Some(Tok::Sym('('))) {
      return;
    }
    let mut is_array = type_array;
    while matches!(tokens.get(cursor), Some(Tok::Sym('['))) {
      let Some(end) = closing_delimiter(tokens, cursor, '[', ']') else {
        return;
      };
      is_array = true;
      let Some(next) = next_significant(tokens, end + 1) else {
        insert_width(scopes, pending, paren, name, type_width, true);
        return;
      };
      cursor = next;
    }
    insert_width(scopes, pending, paren, name, type_width, is_array);
    if matches!(tokens.get(cursor), Some(Tok::Sym('='))) {
      cursor = initializer_end(tokens, cursor);
    }
    if !matches!(tokens.get(cursor), Some(Tok::Sym(','))) {
      return;
    }
    let Some(next) = next_significant(tokens, cursor + 1) else {
      return;
    };
    let Tok::Ident(next_name) = &tokens[next] else {
      return;
    };
    if tracked_width(next_name, plan).is_some() {
      return;
    }
    at = next;
  }
}

fn insert_width(
  scopes: &mut [HashMap<String, ValueWidth>],
  pending: &mut HashMap<String, ValueWidth>,
  paren: i32,
  name: &str,
  type_width: ValueWidth,
  is_array: bool,
) {
  let width = match type_width {
    ValueWidth::Unsigned(1) => ValueWidth::Unsigned(1),
    ValueWidth::Unsigned(size) if !is_array => ValueWidth::Unsigned(size),
    _ => ValueWidth::Other,
  };
  if paren > 0 {
    pending.insert(name.to_string(), width);
  } else if let Some(map) = scopes.last_mut() {
    map.insert(name.to_string(), width);
  }
}

fn uint_minus_is_unary(tokens: &[Tok], index: usize) -> bool {
  if matches!(tokens.get(index + 1), Some(Tok::Sym('-' | '='))) {
    return false;
  }
  if index > 0 && matches!(tokens.get(index - 1), Some(Tok::Sym('-'))) {
    return false;
  }
  !follows_expression(tokens, index)
}

fn follows_expression(tokens: &[Tok], index: usize) -> bool {
  let Some(prev) = prev_significant(tokens, index) else {
    return false;
  };
  match &tokens[prev] {
    Tok::Num(_) | Tok::Sym(')' | ']') => true,
    Tok::Ident(name) => expression_word(name),
    Tok::Sym('+') => {
      prev > 0 && matches!(tokens.get(prev - 1), Some(Tok::Sym('+')))
    }
    Tok::Sym('-') => {
      prev > 0 && matches!(tokens.get(prev - 1), Some(Tok::Sym('-')))
    }
    _ => false,
  }
}

fn expression_word(name: &str) -> bool {
  if classify_type(name).is_some() || !is_call_name(name) {
    return false;
  }
  !matches!(
    name,
    "void"
      | "const"
      | "uniform"
      | "attribute"
      | "varying"
      | "struct"
      | "in"
      | "out"
      | "inout"
      | "flat"
      | "smooth"
      | "centroid"
      | "invariant"
      | "highp"
      | "mediump"
      | "lowp"
  )
}

fn lookup_unsigned(
  name: &str,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<u8> {
  let width = if let Some(width) = pending.get(name) {
    *width
  } else {
    scopes
      .iter()
      .rev()
      .find_map(|scope| scope.get(name).copied())?
  };
  match width {
    ValueWidth::Unsigned(size) => Some(size),
    ValueWidth::Other => None,
  }
}

fn uint_unary(
  tokens: &[Tok],
  index: usize,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<(usize, u8)> {
  let at = next_significant(tokens, index)?;
  match &tokens[at] {
    Tok::Sym('!') => None,
    Tok::Sym('+' | '-' | '~') => {
      if matches!(tokens[at], Tok::Sym('+' | '-')) && doubled_symbol(tokens, at)
      {
        uint_unary(tokens, at + 2, pending, scopes)
      } else {
        uint_unary(tokens, at + 1, pending, scopes)
      }
    }
    _ => uint_postfix(tokens, at, pending, scopes),
  }
}

fn uint_postfix(
  tokens: &[Tok],
  index: usize,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<(usize, u8)> {
  let (mut end, mut size) = uint_primary(tokens, index, pending, scopes)?;
  while let Some(at) = next_significant(tokens, end) {
    match &tokens[at] {
      Tok::Sym('[') => {
        let close = closing_delimiter(tokens, at, '[', ']')?;
        if size > 1 {
          size = 1;
        }
        end = close + 1;
      }
      Tok::Sym('.') => {
        let field = next_significant(tokens, at + 1)?;
        let Tok::Ident(text) = &tokens[field] else {
          return None;
        };
        size = swizzle_width(text)?;
        end = field + 1;
      }
      Tok::Sym('(') => return None,
      Tok::Sym('+' | '-') if doubled_symbol(tokens, at) => end = at + 2,
      _ => break,
    }
  }
  Some((end, size))
}

fn uint_primary(
  tokens: &[Tok],
  index: usize,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<(usize, u8)> {
  let at = next_significant(tokens, index)?;
  if let Some(end) = uint_literal_end(tokens, at) {
    return Some((end, 1));
  }
  match &tokens[at] {
    Tok::Ident(name) => {
      if let Some(size) = unsigned_type_size(name)
        && let Some(open) = next_significant(tokens, at + 1)
        && matches!(tokens.get(open), Some(Tok::Sym('(')))
        && let Some(close) = closing_delimiter(tokens, open, '(', ')')
      {
        return Some((close + 1, size));
      }
      let size = lookup_unsigned(name, pending, scopes)?;
      Some((at + 1, size))
    }
    Tok::Sym('(') => {
      let close = closing_delimiter(tokens, at, '(', ')')?;
      let (end, size) = uint_additive(tokens, at + 1, pending, scopes)?;
      if next_significant(tokens, end)? != close {
        return None;
      }
      Some((close + 1, size))
    }
    _ => None,
  }
}

fn uint_literal_end(tokens: &[Tok], at: usize) -> Option<usize> {
  let Tok::Num(text) = &tokens[at] else {
    return None;
  };
  if !plain_uint_number(text) {
    return None;
  }
  match tokens.get(at + 1) {
    Some(Tok::Ident(suffix)) if suffix == "u" || suffix == "U" => Some(at + 2),
    _ => None,
  }
}

fn plain_uint_number(text: &str) -> bool {
  if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
  {
    return !hex.is_empty() && hex.chars().all(|ch| ch.is_ascii_hexdigit());
  }
  !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit())
}

fn uint_multiplicative(
  tokens: &[Tok],
  index: usize,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<(usize, u8)> {
  let (mut end, size) = uint_unary(tokens, index, pending, scopes)?;
  while let Some(at) = next_significant(tokens, end) {
    if !matches!(tokens.get(at), Some(Tok::Sym('*' | '/' | '%'))) {
      break;
    }
    if matches!(tokens.get(at + 1), Some(Tok::Sym('='))) {
      return None;
    }
    let (rhs_end, rhs_size) = uint_unary(tokens, at + 1, pending, scopes)?;
    if rhs_size != size {
      return None;
    }
    end = rhs_end;
  }
  Some((end, size))
}

fn uint_additive(
  tokens: &[Tok],
  index: usize,
  pending: &HashMap<String, ValueWidth>,
  scopes: &[HashMap<String, ValueWidth>],
) -> Option<(usize, u8)> {
  let (mut end, size) = uint_multiplicative(tokens, index, pending, scopes)?;
  while let Some(at) = next_significant(tokens, end) {
    if !binary_add_sub(tokens, at) {
      break;
    }
    let (rhs_end, rhs_size) =
      uint_multiplicative(tokens, at + 1, pending, scopes)?;
    if rhs_size != size {
      return None;
    }
    end = rhs_end;
  }
  Some((end, size))
}

fn binary_add_sub(tokens: &[Tok], at: usize) -> bool {
  matches!(tokens.get(at), Some(Tok::Sym('+' | '-')))
    && !doubled_symbol(tokens, at)
    && !matches!(tokens.get(at + 1), Some(Tok::Sym('=')))
}

fn doubled_symbol(tokens: &[Tok], at: usize) -> bool {
  match (&tokens[at], tokens.get(at + 1)) {
    (Tok::Sym(op), Some(Tok::Sym(next))) => op == next,
    _ => false,
  }
}

fn lower_syntax(
  tokens: Vec<Tok>,
  stage: Stage,
  language: Language,
  plan: &Plan,
) -> Result<LoweredSyntax, String> {
  reject_for_init_scope(&tokens, language.draw_buffers)?;
  reject_parameter_scope(&tokens, language.draw_buffers)?;
  reject_recursion(&tokens, language.draw_buffers, &plan.structs)?;
  reject_aggregate_operators(&tokens, &language, &plan.structs)?;
  let mut needs_negate = false;
  let tokens = if language.essl3 {
    // Naga rejects unary minus of an unsigned value. Subtracting from
    // zero wraps modulo 2^32. A scalar on the left of a bitwise op is
    // not applied component-wise to an integer vector.
    let tokens = splat_bitwise_scalars(tokens);
    let (tokens, negate) = lower_uint_negation(tokens, plan);
    needs_negate = negate;
    tokens
  } else {
    relocate_essl1_global_initializers(
      tokens,
      language.draw_buffers,
      &plan.structs,
    )?
  };
  let mut out = Vec::new();
  let mut frag_color = false;
  let mut wrote_frag_color = false;
  let mut assigned_frag_color = false;
  let mut assigned_frag_data = false;
  let mut frag_data_array = false;
  let mut frag_data = false;
  let mut frag_data_mask = 0u8;
  let mut needs_modf = false;
  let mut texture_calls = Vec::new();
  let user_textures: HashSet<String> = user_function_names(&tokens)
    .into_iter()
    .filter(|name| {
      texture_kind(name).is_some() && !texture_builtin_in(name, language.essl3)
    })
    .collect();
  let mut needs_matrix_comp = false;
  // `#define gl_FragColor pc_fragColor` already names the draw buffer.
  // Rewriting the identifier and adding `yz_frag_color` would declare two
  // outputs at location 0.
  let frag_alias = frag_color_alias(&tokens);
  let dynamic = stage == Stage::Fragment
    && live_dynamic_frag_data(&tokens, language.draw_buffers);
  let constants = const_names(&tokens);
  let mut macros = syntax_macros(language.draw_buffers);
  if language.derivative_macro {
    macros.insert("GL_OES_standard_derivatives".to_string(), object_macro("1"));
  }
  if language.texture_lod_macro {
    macros.insert("GL_EXT_shader_texture_lod".to_string(), object_macro("1"));
  }
  if language.frag_depth_macro {
    macros.insert("GL_EXT_frag_depth".to_string(), object_macro("1"));
  }
  reject_essl_values(&tokens, language.essl3, &macros, plan)?;
  let stored = stored_bool_structs(plan);
  let local = local_shadows(
    &tokens,
    &uniform_names(plan, |member| {
      is_bool_kind(member.ty) || member.ty == TypeKind::Struct
    }),
    &plan.structs,
  );
  let mut conds = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let Tok::Ident(name) = &tokens[i] else {
      // GLSL ES 1.00 has no unsized array and no empty index. Desktop GLSL
      // accepts `float f[];` and `f[];`. GLSL ES 3.00 uses `float[](...)`.
      if cond_live(&conds)
        && !language.essl3
        && matches!(tokens[i], Tok::Sym('['))
        && empty_array_brackets(&tokens, i)
      {
        return Err("an array needs a size or an index".to_string());
      }
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    // An inactive branch is removed by naga's preprocessor. Rewriting it
    // would reject an extension call the program never compiles, or would
    // sample a uniform that branch never declares.
    let live = cond_live(&conds);
    if !live {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    reject_essl_declaration(&tokens, i, name, language.essl3)?;
    if language.essl3 && name == "layout" && disallowed_block_layout(&tokens, i)
    {
      return Err(
        "a uniform block cannot use packed or shared layout".to_string(),
      );
    }
    if matches!(name.as_str(), "dFdx" | "dFdy" | "fwidth")
      && next_significant(&tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      if stage != Stage::Fragment || !(language.essl3 || language.derivatives) {
        return Err(format!("{name} requires OES_standard_derivatives"));
      }
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    if name == "gl_FragDepthEXT" {
      if stage != Stage::Fragment || !language.frag_depth {
        return Err("gl_FragDepthEXT requires EXT_frag_depth".to_string());
      }
      out.push(Tok::Ident("gl_FragDepth".to_string()));
      i += 1;
      continue;
    }
    if name == "gl_FragDepth" {
      if stage != Stage::Fragment || !language.essl3 {
        return Err("gl_FragDepth requires GLSL ES 3.00".to_string());
      }
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    // WebGL 2 still accepts an ES 1.00 shader. `attribute` and `varying`
    // appear only in that language, so rewrite them for both versions.
    if name == "attribute" {
      // A fragment `attribute` is not a vertex input. Keeping it as `in`
      // would require a matching vertex output. The declaration stays a
      // private global, so a name such as `foo__bar` still compiles and links.
      if stage != Stage::Fragment {
        out.push(Tok::Ident("in".to_string()));
      }
      i += 1;
      continue;
    }
    if name == "varying" {
      let keyword = if stage == Stage::Vertex { "out" } else { "in" };
      out.push(Tok::Ident(keyword.to_string()));
      i += 1;
      continue;
    }
    if name == "gl_MaxDrawBuffers" {
      let value = if language.draw_buffers {
        language.max_draw_buffers
      } else {
        1
      };
      out.push(Tok::Num(value.to_string()));
      i += 1;
      continue;
    }
    if !language.essl3
      && let Some(value) = essl1_builtin_limit(name)
    {
      out.push(Tok::Num(value.to_string()));
      i += 1;
      continue;
    }
    if let Some(end) = bare_builtin_statement(&tokens, i) {
      // `strip` already removed `invariant`. The leftover names a built-in
      // and is not a write. Desktop GLSL rejects the rewritten name here.
      i = end;
      continue;
    }
    // GLSL ES 1.00 rejects a static assignment to both outputs. Rewriting
    // both onto one color would let the shader link.
    if stage == Stage::Fragment
      && (name == "gl_FragColor" || name == "gl_FragData")
      && output_assigned(&tokens, i)
    {
      if name == "gl_FragColor" {
        assigned_frag_color = true;
      } else {
        assigned_frag_data = true;
      }
      if assigned_frag_color && assigned_frag_data {
        return Err(
          "a shader cannot assign both gl_FragColor and gl_FragData"
            .to_string(),
        );
      }
    }
    if name == "gl_FragColor" {
      if let Some(alias) = &frag_alias {
        out.push(Tok::Ident(alias.clone()));
      } else if dynamic {
        wrote_frag_color = true;
        frag_data_array = true;
        out.push(Tok::Ident("yz_frag_data_local".to_string()));
        out.push(Tok::Sym('['));
        out.push(Tok::Num("0".to_string()));
        out.push(Tok::Sym(']'));
      } else {
        frag_color = true;
        wrote_frag_color = true;
        out.push(Tok::Ident("yz_frag_color".to_string()));
      }
      i += 1;
      continue;
    }
    if !local[i]
      && let Some(end) = bool_uniform_use(&tokens, i, plan)
    {
      out.extend(bool_uniform_expr(&tokens[i..end], plan));
      i = end;
      continue;
    }
    if !local[i]
      && let Some((end, read)) = stored_struct_read(&tokens, i, plan, &stored)
    {
      let span = &tokens[i..end];
      match read {
        StoredRead::Bool(1) => out.extend(wrap_not_zero(span)),
        StoredRead::Bool(size) => out.extend(not_equal_span(span, size)),
        StoredRead::Struct(name) => {
          out.push(Tok::Ident(format!("yz_load_{name}")));
          out.push(Tok::Sym('('));
          out.extend(span.iter().cloned());
          out.push(Tok::Sym(')'));
        }
        StoredRead::Slot(swizzle, boolean) => {
          out.extend(slot_read(span.to_vec(), swizzle, boolean));
        }
        StoredRead::Slots(helper) => {
          out.push(Tok::Ident(helper));
          out.push(Tok::Sym('('));
          out.extend(span.iter().cloned());
          out.push(Tok::Sym(')'));
        }
      }
      i = end;
      continue;
    }
    if name == "gl_FragData" && dynamic {
      frag_data = true;
      frag_data_array = true;
      out.push(Tok::Ident("yz_frag_data_local".to_string()));
      i += 1;
      continue;
    }
    if name == "gl_FragData"
      && let Some((close, slot)) = frag_data_slot(&tokens, i)
    {
      frag_data = true;
      if slot == 0 {
        if let Some(alias) = &frag_alias {
          out.push(Tok::Ident(alias.clone()));
        } else {
          frag_color = true;
          out.push(Tok::Ident("yz_frag_color".to_string()));
        }
      } else {
        frag_data_mask |= 1u8 << slot;
        out.push(Tok::Ident(format!("yz_frag_data_{slot}")));
      }
      i = close + 1;
      continue;
    }
    if name == "gl_VertexID" {
      // The value is supplied as an `int` attribute. Desktop
      // `gl_VertexIndex` is the assembled slot, not the element index.
      if stage != Stage::Vertex || !language.essl3 {
        return Err(
          "gl_VertexID requires a GLSL ES 3.00 vertex shader".to_string(),
        );
      }
      out.push(Tok::Ident("yz_vertex_id".to_string()));
      i += 1;
      continue;
    }
    if name == "gl_InstanceID" {
      // Desktop `gl_InstanceIndex` is `uint`. WebGL's name is `int`.
      // An `int` parameter does not accept the `uint`.
      out.push(Tok::Ident("int".to_string()));
      out.push(Tok::Sym('('));
      out.push(Tok::Ident("gl_InstanceIndex".to_string()));
      out.push(Tok::Sym(')'));
      i += 1;
      continue;
    }
    if next_significant(&tokens, i + 1)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      let helper = match name.as_str() {
        "modf" => {
          needs_modf = true;
          Some("yz_modf")
        }
        "matrixCompMult" => {
          needs_matrix_comp = true;
          Some("yz_matrixCompMult")
        }
        _ => None,
      };
      if let Some(helper) = helper {
        out.push(Tok::Ident(helper.to_string()));
        i += 1;
        continue;
      }
    }
    // GLSL 450 has a `texture2D` type and a `texture` function, so the
    // user's function takes another name.
    if user_textures.contains(name)
      && !prev_is_member(&tokens, i)
      && next_significant(&tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      out.push(Tok::Ident(format!("yz_user_{name}")));
      i += 1;
      continue;
    }
    if let Some(kind) = texture_kind(name)
      && !user_textures.contains(name)
      && next_significant(&tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      let function = allowed_texture(name, kind, stage, language)?;
      let end = call_end(&tokens, i)?;
      let call = &tokens[i..end];
      if stage == Stage::Vertex && vertex_bias(function, call) {
        return Err(format!("{name} bias is not available in a vertex shader"));
      }
      // naga rejects a non-constant `texture*Offset` and accepts the same
      // argument on `texelFetchOffset`.
      if let Some(slot) = texture_offset_slot(name)
        && let Some(open) = next_significant(call, 1)
        && matches!(call.get(open), Some(Tok::Sym('(')))
        && let Ok((args, _)) = split_call_args(call, open)
        && let Some(offset) = args.get(slot)
      {
        if !offset_is_constant(offset, &constants) {
          return Err(format!("{name} offset must be a constant expression"));
        }
        if offset_outside_range(offset) {
          return Err(format!(
            "{name} offset is outside the texel offset range"
          ));
        }
      }
      // The arguments still take the rewrites below. The call itself is
      // rewritten once the loop ends.
      texture_calls.push(out.len());
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  let out = lower_texture_calls(out, &texture_calls, stage, language, plan)?;
  let out = if language.essl3 {
    expand_texel_offset_limits(out)
  } else {
    out
  };
  Ok(LoweredSyntax {
    tokens: out,
    frag_color,
    wrote_frag_color,
    frag_data_array,
    frag_data,
    frag_data_mask,
    needs_modf,
    needs_matrix_comp,
    needs_negate,
  })
}

/// Rewrites each texture call to the desktop function and splits its
/// sampler argument. `calls` holds the position of each live call. The last
/// call is rewritten first, so a call nested in an argument is already
/// rewritten when its outer call is.
fn lower_texture_calls(
  mut tokens: Vec<Tok>,
  calls: &[usize],
  stage: Stage,
  language: Language,
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  for &i in calls.iter().rev() {
    let Tok::Ident(name) = &tokens[i] else {
      continue;
    };
    let Some(kind) = texture_kind(name) else {
      continue;
    };
    let name = name.clone();
    let function = allowed_texture(&name, kind, stage, language)?;
    // An implicit-LOD sample is not legal in a vertex shader. The LOD is
    // 0, which is the level those derivatives would select.
    let function = if stage == Stage::Vertex && vertex_implicit_lod(&name) {
      vertex_lod_function(&name)
    } else {
      function
    };
    let end = call_end(&tokens, i)?;
    let call = clamp_texture_bias(&tokens[i..end], function);
    let mut rewritten = rewrite_call(&call, plan, function)?;
    if stage == Stage::Vertex && vertex_implicit_lod(&name) {
      add_zero_lod(&mut rewritten, &name);
    }
    tokens.splice(i..end, rewritten);
  }
  Ok(tokens)
}

/// A live `gl_FragData[` whose index is not a constant 0 through 3.
fn live_dynamic_frag_data(tokens: &[Tok], draw_buffers: bool) -> bool {
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      let _ = apply_directive(text, &mut macros, &mut conds);
      i += 1;
      continue;
    }
    if cond_live(&conds)
      && matches!(&tokens[i], Tok::Ident(name) if name == "gl_FragData")
      && frag_data_slot(tokens, i).is_none()
      && next_significant(tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('[')))
    {
      return true;
    }
    i += 1;
  }
  false
}

/// GLSL ES allows a bias only in a fragment shader. The desktop name is
/// `texture`, `textureProj`, `textureOffset`, or `textureProjOffset`.
fn texture_offset_slot(name: &str) -> Option<usize> {
  match name {
    "textureOffset" | "textureProjOffset" => Some(2),
    "textureLodOffset" | "textureProjLodOffset" | "texelFetchOffset" => Some(3),
    "textureGradOffset" | "textureProjGradOffset" => Some(4),
    _ => None,
  }
}

fn const_names(tokens: &[Tok]) -> HashSet<String> {
  let mut names = HashSet::new();
  let mut index = 0;
  while index < tokens.len() {
    if matches!(&tokens[index], Tok::Ident(name) if name == "const") {
      index = record_const_declarators(tokens, index + 1, &mut names);
    } else {
      index += 1;
    }
  }
  names
}

fn record_const_declarators(
  tokens: &[Tok],
  mut index: usize,
  names: &mut HashSet<String>,
) -> usize {
  while let Some(at) = next_significant(tokens, index) {
    let Tok::Ident(name) = &tokens[at] else {
      return at;
    };
    let Some(next) = next_significant(tokens, at + 1) else {
      return tokens.len();
    };
    match &tokens[next] {
      Tok::Sym('=') => {
        names.insert(name.clone());
        let after = skip_const_initializer(tokens, next + 1);
        let Some(mark) = next_significant(tokens, after) else {
          return tokens.len();
        };
        if matches!(tokens[mark], Tok::Sym(',')) {
          index = mark + 1;
          continue;
        }
        return mark + 1;
      }
      Tok::Sym(';') => return next + 1,
      _ => index = at + 1,
    }
  }
  tokens.len()
}

fn skip_const_initializer(tokens: &[Tok], mut index: usize) -> usize {
  let mut depth = 0i32;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth > 0 => depth -= 1,
      Tok::Sym(',' | ';') if depth == 0 => return index,
      _ => {}
    }
    index += 1;
  }
  index
}

fn offset_is_constant(tokens: &[Tok], constants: &HashSet<String>) -> bool {
  let mut saw = false;
  for token in tokens {
    match token {
      Tok::Space(_)
      | Tok::Sym('(' | ')' | ',' | '+' | '-' | '*' | '/' | '%') => {}
      Tok::Num(_) => saw = true,
      Tok::Ident(name)
        if offset_type(name)
          || constants.contains(name)
          || texel_offset_limit(name).is_some() =>
      {
        saw = true;
      }
      _ => return false,
    }
  }
  saw
}

/// `MIN_PROGRAM_TEXEL_OFFSET` and `MAX_PROGRAM_TEXEL_OFFSET`.
fn texel_offset_limit(name: &str) -> Option<i32> {
  match name {
    "gl_MinProgramTexelOffset" => Some(-8),
    "gl_MaxProgramTexelOffset" => Some(7),
    _ => None,
  }
}

fn expand_texel_offset_limits(tokens: Vec<Tok>) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len());
  for token in tokens {
    match token {
      Tok::Ident(name) if name == "gl_MinProgramTexelOffset" => {
        out.push(Tok::Sym('-'));
        out.push(Tok::Num("8".to_string()));
      }
      Tok::Ident(name) if name == "gl_MaxProgramTexelOffset" => {
        out.push(Tok::Num("7".to_string()));
      }
      other => out.push(other),
    }
  }
  out
}

/// A fully evaluated offset has a component outside [-8, 7]. An expression
/// this fold does not understand stays for naga, which still has the
/// constant-expression check above.
fn offset_outside_range(tokens: &[Tok]) -> bool {
  let Some((values, next)) = parse_offset_value(tokens, 0) else {
    return false;
  };
  if next_significant(tokens, next).is_some() {
    return false;
  }
  values.iter().any(|value| !(-8..=7).contains(value))
}

fn parse_offset_value(tokens: &[Tok], at: usize) -> Option<(Vec<i32>, usize)> {
  let at = next_significant(tokens, at)?;
  if let Tok::Ident(name) = &tokens[at]
    && offset_type(name)
    && !matches!(name.as_str(), "int" | "uint")
  {
    return parse_offset_constructor(tokens, at, name);
  }
  let (value, next) = parse_offset_int(tokens, at)?;
  Some((vec![value], next))
}

fn parse_offset_constructor(
  tokens: &[Tok],
  at: usize,
  name: &str,
) -> Option<(Vec<i32>, usize)> {
  let width = match name {
    "ivec2" | "uvec2" => 2,
    "ivec3" | "uvec3" => 3,
    "ivec4" | "uvec4" => 4,
    _ => return None,
  };
  let open = next_significant(tokens, at + 1)?;
  if !matches!(tokens[open], Tok::Sym('(')) {
    return None;
  }
  let mut args = Vec::new();
  let mut cursor = open + 1;
  loop {
    let (value, next) = parse_offset_int(tokens, cursor)?;
    args.push(value);
    let sep = next_significant(tokens, next)?;
    match tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      Tok::Sym(')') => {
        cursor = sep + 1;
        break;
      }
      _ => return None,
    }
  }
  let values = if args.len() == 1 && width > 1 {
    vec![args[0]; width]
  } else if args.len() == width {
    args
  } else {
    return None;
  };
  Some((values, cursor))
}

fn parse_offset_int(tokens: &[Tok], at: usize) -> Option<(i32, usize)> {
  let (mut value, mut at) = parse_offset_term(tokens, at)?;
  loop {
    let Some(op_at) = next_significant(tokens, at) else {
      return Some((value, at));
    };
    let op = match tokens[op_at] {
      Tok::Sym('+') => '+',
      Tok::Sym('-') => '-',
      _ => return Some((value, at)),
    };
    let (rhs, next) = parse_offset_term(tokens, op_at + 1)?;
    value = match op {
      '+' => value.checked_add(rhs)?,
      _ => value.checked_sub(rhs)?,
    };
    at = next;
  }
}

fn parse_offset_term(tokens: &[Tok], at: usize) -> Option<(i32, usize)> {
  let (mut value, mut at) = parse_offset_unary(tokens, at)?;
  loop {
    let Some(op_at) = next_significant(tokens, at) else {
      return Some((value, at));
    };
    let op = match tokens[op_at] {
      Tok::Sym('*') => '*',
      Tok::Sym('/') => '/',
      Tok::Sym('%') => '%',
      _ => return Some((value, at)),
    };
    let (rhs, next) = parse_offset_unary(tokens, op_at + 1)?;
    value = match op {
      '*' => value.checked_mul(rhs)?,
      '/' if rhs != 0 => value.checked_div(rhs)?,
      '%' if rhs != 0 => value.checked_rem(rhs)?,
      _ => return None,
    };
    at = next;
  }
}

fn parse_offset_unary(tokens: &[Tok], at: usize) -> Option<(i32, usize)> {
  let at = next_significant(tokens, at)?;
  if matches!(tokens[at], Tok::Sym('+') | Tok::Sym('-')) {
    let (value, next) = parse_offset_unary(tokens, at + 1)?;
    let value = if matches!(tokens[at], Tok::Sym('-')) {
      value.checked_neg()?
    } else {
      value
    };
    return Some((value, next));
  }
  parse_offset_primary(tokens, at)
}

fn parse_offset_primary(tokens: &[Tok], at: usize) -> Option<(i32, usize)> {
  match &tokens[at] {
    Tok::Num(text) => {
      if is_float_literal(text) {
        return None;
      }
      Some((i32::try_from(int_literal(text)?).ok()?, at + 1))
    }
    Tok::Sym('(') => {
      let (value, next) = parse_offset_int(tokens, at + 1)?;
      let close = next_significant(tokens, next)?;
      matches!(tokens[close], Tok::Sym(')')).then_some((value, close + 1))
    }
    Tok::Ident(name) if texel_offset_limit(name).is_some() => {
      Some((texel_offset_limit(name)?, at + 1))
    }
    Tok::Ident(name) if matches!(name.as_str(), "int" | "uint") => {
      let open = next_significant(tokens, at + 1)?;
      if !matches!(tokens[open], Tok::Sym('(')) {
        return None;
      }
      let (value, next) = parse_offset_int(tokens, open + 1)?;
      let close = next_significant(tokens, next)?;
      matches!(tokens[close], Tok::Sym(')')).then_some((value, close + 1))
    }
    _ => None,
  }
}

fn offset_type(name: &str) -> bool {
  matches!(
    name,
    "int" | "uint" | "ivec2" | "ivec3" | "ivec4" | "uvec2" | "uvec3" | "uvec4"
  )
}

fn vertex_bias(function: &str, call: &[Tok]) -> bool {
  texture_bias_slot(function, top_level_args(call)).is_some()
}

fn vertex_implicit_lod(name: &str) -> bool {
  matches!(
    name,
    "texture2D"
      | "textureCube"
      | "texture3D"
      | "texture2DProj"
      | "textureCubeProj"
      | "texture"
      | "textureProj"
      | "textureOffset"
      | "textureProjOffset"
  )
}

fn vertex_lod_function(name: &str) -> &'static str {
  match name {
    "texture2DProj" | "textureCubeProj" | "textureProj" => "textureProjLod",
    "textureOffset" => "textureLodOffset",
    "textureProjOffset" => "textureProjLodOffset",
    _ => "textureLod",
  }
}

/// Adds the level 0 to a vertex-shader call. An offset stays last.
fn add_zero_lod(call: &mut Vec<Tok>, name: &str) {
  if !name.ends_with("Offset") {
    append_zero_lod(call);
    return;
  }
  let mut depth = 0i32;
  let mut last_comma = None;
  for (at, token) in call.iter().enumerate() {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(',') if depth == 1 => last_comma = Some(at),
      _ => {}
    }
  }
  if let Some(at) = last_comma {
    call.splice(
      at..at,
      [
        Tok::Sym(','),
        Tok::Space(" ".to_string()),
        Tok::Num("0.0".to_string()),
      ],
    );
  }
}

fn append_zero_lod(call: &mut Vec<Tok>) {
  let Some(close) = call
    .iter()
    .rposition(|token| matches!(token, Tok::Sym(')')))
  else {
    return;
  };
  call.insert(close, Tok::Num("0.0".to_string()));
  call.insert(close, Tok::Space(" ".to_string()));
  call.insert(close, Tok::Sym(','));
}

fn texture_bias_slot(function: &str, args: usize) -> Option<usize> {
  match function {
    "texture" | "textureProj" if args == 3 => Some(2),
    "textureOffset" | "textureProjOffset" if args == 4 => Some(3),
    _ => None,
  }
}

/// A fragment bias is clamped to `MAX_TEXTURE_LOD_BIAS`. The argument
/// count stays the same, so a vertex shader still rejects the bias.
fn clamp_texture_bias(call: &[Tok], function: &str) -> Vec<Tok> {
  let Some(slot) = texture_bias_slot(function, top_level_args(call)) else {
    return call.to_vec();
  };
  let Some(open) = next_significant(call, 1) else {
    return call.to_vec();
  };
  let Ok((args, end)) = split_call_args(call, open) else {
    return call.to_vec();
  };
  if args.len() <= slot {
    return call.to_vec();
  }
  let mut out = Vec::with_capacity(call.len() + 8);
  out.extend_from_slice(&call[..=open]);
  for (index, arg) in args.iter().enumerate() {
    if index > 0 {
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
    }
    if index == slot {
      push_clamped_bias(&mut out, arg);
    } else {
      out.extend(arg.iter().cloned());
    }
  }
  out.extend_from_slice(&call[end - 1..]);
  out
}

fn push_clamped_bias(out: &mut Vec<Tok>, bias: &[Tok]) {
  let limit = format!("{MAX_TEXTURE_LOD_BIAS:.1}");
  out.push(Tok::Ident("clamp".to_string()));
  out.push(Tok::Sym('('));
  out.extend(bias.iter().cloned());
  out.push(Tok::Sym(','));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Num(format!("-{limit}")));
  out.push(Tok::Sym(','));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Num(limit));
  out.push(Tok::Sym(')'));
}

fn top_level_args(call: &[Tok]) -> usize {
  let Some(open) = next_significant(call, 1) else {
    return 0;
  };
  let mut depth = 0i32;
  let mut commas = 0usize;
  let mut any = false;
  for token in call.iter().skip(open + 1) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth == 0 => break,
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(',') if depth == 0 => commas += 1,
      Tok::Space(_) => {}
      _ if depth == 0 => any = true,
      _ => {}
    }
  }
  if !any && commas == 0 { 0 } else { commas + 1 }
}

/// `gl_FragData[n]` is ES 1.00 draw buffer `n`. Indices above 3 stay in the
/// source so a later compile reports them.
fn frag_data_slot(tokens: &[Tok], index: usize) -> Option<(usize, u32)> {
  let open = next_significant(tokens, index + 1)?;
  if !matches!(tokens[open], Tok::Sym('[')) {
    return None;
  }
  let number = next_significant(tokens, open + 1)?;
  let Tok::Num(text) = &tokens[number] else {
    return None;
  };
  let slot = int_literal(text)?;
  if slot > 3 {
    return None;
  }
  let close = next_significant(tokens, number + 1)?;
  if !matches!(tokens[close], Tok::Sym(']')) {
    return None;
  }
  Some((close, slot))
}

/// `texture` on `isampler*` / `usampler*` becomes `texelFetch` at mip 0.
/// The coordinate is truncated toward zero. An integer cube becomes
/// `ivec4(0)` or `uvec4(0)`, so a following `.x` still type-checks.
fn rewrite_integer_texture(tokens: &[Tok]) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if let Some((rewritten, end)) = integer_texture_at(tokens, index) {
      out.extend(rewritten);
      index = end;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  out
}

enum IntegerFetch {
  Texel(&'static str),
  Zero(&'static str),
}

fn integer_ctor(name: &str) -> Option<IntegerFetch> {
  Some(match name {
    "isampler2D" | "usampler2D" => IntegerFetch::Texel("ivec2"),
    "isampler3D" | "usampler3D" | "isampler2DArray" | "usampler2DArray" => {
      IntegerFetch::Texel("ivec3")
    }
    "isamplerCube" => IntegerFetch::Zero("ivec4"),
    "usamplerCube" => IntegerFetch::Zero("uvec4"),
    _ => return None,
  })
}

fn leading_ident(tokens: &[Tok]) -> Option<&str> {
  for token in tokens {
    match token {
      Tok::Space(_) => {}
      Tok::Ident(name) => return Some(name),
      _ => return None,
    }
  }
  None
}

fn integer_texture_at(
  tokens: &[Tok],
  index: usize,
) -> Option<(Vec<Tok>, usize)> {
  let Tok::Ident(name) = &tokens[index] else {
    return None;
  };
  if name != "texture" {
    return None;
  }
  let open = next_significant(tokens, index + 1)?;
  if !matches!(tokens[open], Tok::Sym('(')) {
    return None;
  }
  let (args, end) = split_call_args(tokens, open).ok()?;
  if args.len() < 2 {
    return None;
  }
  let kind = integer_ctor(leading_ident(&args[0])?)?;
  Some((integer_sample_tokens(kind, &args[0], &args[1]), end))
}

fn integer_sample_tokens(
  kind: IntegerFetch,
  sampler: &[Tok],
  coord: &[Tok],
) -> Vec<Tok> {
  match kind {
    IntegerFetch::Zero(name) => vec![
      Tok::Ident(name.to_string()),
      Tok::Sym('('),
      Tok::Num("0".to_string()),
      Tok::Sym(')'),
    ],
    IntegerFetch::Texel(cast) => {
      let mut out = vec![Tok::Ident("texelFetch".to_string()), Tok::Sym('(')];
      out.extend(sampler.iter().cloned());
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Ident(cast.to_string()));
      out.push(Tok::Sym('('));
      out.extend(rewrite_integer_texture(coord));
      out.push(Tok::Sym(')'));
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Num("0".to_string()));
      out.push(Tok::Sym(')'));
      out
    }
  }
}

fn rewrite_call(
  call: &[Tok],
  plan: &Plan,
  function: &str,
) -> Result<Vec<Tok>, String> {
  let Tok::Ident(_) = &call[0] else {
    return Err("expected a texture call".to_string());
  };
  let open =
    next_significant(call, 1).ok_or_else(|| "expected '('".to_string())?;
  let mut depth = 0i32;
  let mut arg_end = None;
  for (index, token) in call.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth == 0 => {
        arg_end = Some(index);
        break;
      }
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(',') if depth == 0 => {
        arg_end = Some(index);
        break;
      }
      _ => {}
    }
  }
  let arg_end = arg_end.ok_or_else(|| "unbalanced texture call".to_string())?;
  let arg = &call[open + 1..arg_end];
  let mut rewritten = vec![Tok::Ident(function.to_string())];
  rewritten.extend(call[1..=open].iter().cloned());
  if let Some(sampler) = sampler_from_arg(arg, plan)? {
    let (tex_name, samp_name) = sampler_stems(sampler);
    rewritten.push(Tok::Ident(sampler.kind.ctor_name().to_string()));
    rewritten.push(Tok::Sym('('));
    rewritten.push(Tok::Ident(tex_name));
    rewritten.push(Tok::Sym(','));
    rewritten.push(Tok::Space(" ".to_string()));
    rewritten.push(Tok::Ident(samp_name));
    rewritten.push(Tok::Sym(')'));
  } else {
    rewritten.extend(arg.iter().cloned());
  }
  rewritten.extend(call[arg_end..].iter().cloned());
  Ok(rewritten)
}

fn sampler_from_arg<'a>(
  arg: &[Tok],
  plan: &'a Plan,
) -> Result<Option<&'a SamplerUniform>, String> {
  let significant = arg
    .iter()
    .filter(|token| !matches!(token, Tok::Space(_)))
    .collect::<Vec<_>>();
  let Some(Tok::Ident(name)) = significant.first().map(|token| &**token) else {
    return Ok(None);
  };
  let Some(base) = plan
    .samplers
    .iter()
    .find(|sampler| sampler.name == *name && sampler.element == 0)
  else {
    return Ok(None);
  };
  if significant.len() == 1 {
    if base.count > 1 {
      return Err("sampler array index must be constant".to_string());
    }
    return Ok(Some(base));
  }
  let open = matches!(
    significant.get(1).map(|token| &**token),
    Some(Tok::Sym('['))
  );
  let close = matches!(
    significant.get(3).map(|token| &**token),
    Some(Tok::Sym(']'))
  );
  if !(significant.len() == 4 && open && close) {
    if base.count > 1 && open {
      return Err("sampler array index must be constant".to_string());
    }
    return Ok(None);
  }
  if base.count == 1 {
    // `sampler2D map[1]` is still indexed. A bare sampler is not.
    let Tok::Num(text) = significant[2] else {
      return Err("sampler array index must be constant".to_string());
    };
    if text == "0" {
      return Ok(Some(base));
    }
    return Err("sampler array index is out of range".to_string());
  }
  let Tok::Num(text) = significant[2] else {
    return Err("sampler array index must be constant".to_string());
  };
  let index = int_literal(text)
    .ok_or_else(|| "sampler array index must be constant".to_string())?;
  if index >= base.count {
    return Err("sampler array index is out of range".to_string());
  }
  Ok(
    plan
      .samplers
      .iter()
      .find(|sampler| sampler.name == *name && sampler.element == index),
  )
}

fn call_end(tokens: &[Tok], fn_at: usize) -> Result<usize, String> {
  let open = next_significant(tokens, fn_at + 1)
    .ok_or_else(|| "expected '('".to_string())?;
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth == 0 => return Ok(index + 1),
      Tok::Sym(')') => depth -= 1,
      _ => {}
    }
  }
  Err("unbalanced '('".to_string())
}

struct SplitMatrix {
  name: String,
  type_name: String,
  columns: u32,
  /// Bracket length, including one. Absent for a single matrix.
  array: Option<u32>,
}

fn matrix_input_shape(type_name: &str) -> Option<(u32, &'static str)> {
  match classify_type(type_name)? {
    TypeKind::Matrix { columns, rows } => {
      let column = match rows {
        2 => "vec2",
        3 => "vec3",
        4 => "vec4",
        _ => return None,
      };
      Some((u32::from(columns), column))
    }
    _ => None,
  }
}

type SplitShaders =
  Result<(Vec<Tok>, Vec<SplitMatrix>, Vec<SplitMatrix>), String>;

/// naga rejects a matrix as an entry-point input or output. A WebGL matrix
/// attribute or varying is that many column vectors at consecutive
/// locations, and `getActiveAttrib` still reports the matrix. An array of
/// matrices is an array of those columns. An output keeps a private matrix
/// so assignments stay legal, and the columns are copied at each exit.
fn split_matrix_io(tokens: &[Tok]) -> SplitShaders {
  let mut groups = Vec::new();
  let mut outputs = Vec::new();
  let mut edits = Vec::new();
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Line(text) => {
        apply_directive(text, &mut macros, &mut conds)?;
      }
      Tok::Ident(name)
        if depth == 0
          && parens == 0
          && cond_live(&conds)
          && (name == "in" || name == "out") =>
      {
        if let Some(edit) =
          matrix_io_edit(tokens, i, &mut groups, &mut outputs)?
        {
          i = edit.1;
          edits.push(edit);
          continue;
        }
      }
      token => count_live_group(token, &conds, &mut depth, &mut parens),
    }
    i += 1;
  }
  let tokens = apply_edits(tokens, &edits);
  let tokens = replace_matrix_uses(&tokens, &groups);
  Ok((tokens, groups, outputs))
}

fn matrix_io_edit(
  tokens: &[Tok],
  io_at: usize,
  groups: &mut Vec<SplitMatrix>,
  outputs: &mut Vec<SplitMatrix>,
) -> Result<Option<(usize, usize, Vec<Tok>)>, String> {
  let type_at = next_significant(tokens, io_at + 1).unwrap_or(io_at);
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return Ok(None);
  };
  let Some((columns, column_type)) = matrix_input_shape(type_name) else {
    return Ok(None);
  };
  let type_name = type_name.clone();
  let Tok::Ident(qualifier) = &tokens[io_at] else {
    return Ok(None);
  };
  let qualifier = qualifier.clone();
  let mut names: Vec<(String, Option<u32>)> = Vec::new();
  let mut cursor = type_at + 1;
  while let Some(name_at) = next_significant(tokens, cursor) {
    let Tok::Ident(var_name) = &tokens[name_at] else {
      break;
    };
    if var_name == "main" {
      break;
    }
    let mut array = None;
    cursor = name_at + 1;
    if let Some(bracket) = next_significant(tokens, cursor)
      && matches!(tokens[bracket], Tok::Sym('['))
    {
      let size_at = next_significant(tokens, bracket + 1)
        .ok_or_else(|| "matrix array length must be an integer".to_string())?;
      let close = next_significant(tokens, size_at + 1)
        .ok_or_else(|| "matrix array length must be an integer".to_string())?;
      if !matches!(tokens[close], Tok::Sym(']')) {
        return Err("matrix array length must be an integer".to_string());
      }
      let Tok::Num(text) = &tokens[size_at] else {
        return Err("matrix array length must be an integer".to_string());
      };
      let count = int_literal(text)
        .ok_or_else(|| "matrix array length must be an integer".to_string())?;
      if count == 0 {
        return Err("matrix array length must be positive".to_string());
      }
      array = Some(count);
      cursor = close + 1;
    }
    names.push((var_name.clone(), array));
    let Some(sep) = next_significant(tokens, cursor) else {
      break;
    };
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      _ => break,
    }
  }
  if names.is_empty() {
    return Ok(None);
  }
  let start = io_decl_start(tokens, io_at);
  let end = statement_end(tokens, io_at)
    .ok_or_else(|| "expected ';' after a matrix attribute".to_string())?;
  let explicit = explicit_location(tokens, qualifier_start(tokens, io_at));
  // Each column keeps the interpolation and invariance of the matrix.
  let kept = tokens[qualifier_start(tokens, io_at)..io_at]
    .iter()
    .filter_map(|token| match token {
      Tok::Ident(word)
        if matches!(
          word.as_str(),
          "flat" | "smooth" | "centroid" | "noperspective" | "invariant"
        ) =>
      {
        Some(word.clone())
      }
      _ => None,
    })
    .collect::<Vec<_>>();
  let mut replacement = Vec::new();
  for (ordinal, (name, array)) in names.iter().enumerate() {
    let stride = array.unwrap_or(1);
    for column in 0..columns {
      if let Some(base) = explicit {
        let location =
          base + ordinal as u32 * columns * stride + column * stride;
        replacement.extend(location_prefix(location));
      }
      for word in &kept {
        replacement.push(Tok::Ident(word.clone()));
        replacement.push(Tok::Space(" ".to_string()));
      }
      replacement.push(Tok::Ident(qualifier.clone()));
      replacement.push(Tok::Space(" ".to_string()));
      replacement.push(Tok::Ident(column_type.to_string()));
      replacement.push(Tok::Space(" ".to_string()));
      replacement.push(Tok::Ident(format!("{name}_yz_c{column}")));
      if let Some(count) = array {
        replacement.push(Tok::Sym('['));
        replacement.push(Tok::Num(count.to_string()));
        replacement.push(Tok::Sym(']'));
      }
      replacement.push(Tok::Sym(';'));
      replacement.push(Tok::Space("\n".to_string()));
    }
    let split = SplitMatrix {
      name: name.clone(),
      type_name: type_name.clone(),
      columns,
      array: *array,
    };
    if qualifier == "out" {
      replacement.push(Tok::Ident(type_name.clone()));
      replacement.push(Tok::Space(" ".to_string()));
      replacement.push(Tok::Ident(name.clone()));
      if let Some(count) = array {
        replacement.push(Tok::Sym('['));
        replacement.push(Tok::Num(count.to_string()));
        replacement.push(Tok::Sym(']'));
      }
      replacement.push(Tok::Sym(';'));
      replacement.push(Tok::Space("\n".to_string()));
      outputs.push(split);
    } else {
      groups.push(split);
    }
  }
  Ok(Some((start, end, replacement)))
}

fn location_prefix(location: u32) -> Vec<Tok> {
  vec![
    Tok::Ident("layout".to_string()),
    Tok::Sym('('),
    Tok::Ident("location".to_string()),
    Tok::Space(" ".to_string()),
    Tok::Sym('='),
    Tok::Space(" ".to_string()),
    Tok::Num(location.to_string()),
    Tok::Sym(')'),
    Tok::Space(" ".to_string()),
  ]
}

fn replace_matrix_uses(tokens: &[Tok], groups: &[SplitMatrix]) -> Vec<Tok> {
  let mut out = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    let Tok::Ident(name) = &tokens[i] else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    let Some(group) = groups.iter().find(|group| group.name == *name) else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    let index = group.array.and_then(|_| matrix_index(tokens, i + 1));
    if group.array.is_some() && index.is_none() {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    out.push(Tok::Ident(group.type_name.clone()));
    out.push(Tok::Sym('('));
    for column in 0..group.columns {
      if column > 0 {
        out.push(Tok::Sym(','));
        out.push(Tok::Space(" ".to_string()));
      }
      out.push(Tok::Ident(format!("{}_yz_c{column}", group.name)));
      if let Some((start, end)) = index {
        out.push(Tok::Sym('['));
        out.extend(tokens[start..end].iter().cloned());
        out.push(Tok::Sym(']'));
      }
    }
    out.push(Tok::Sym(')'));
    i = index.map(|(_, end)| end + 1).unwrap_or(i + 1);
  }
  out
}

/// The inside of `name[...]` when `from` is the first token after `name`.
fn matrix_index(tokens: &[Tok], from: usize) -> Option<(usize, usize)> {
  let open = next_significant(tokens, from)?;
  if !matches!(tokens[open], Tok::Sym('[')) {
    return None;
  }
  let mut depth = 1i32;
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym('[') => depth += 1,
      Tok::Sym(']') => {
        depth -= 1;
        if depth == 0 {
          return Some((open + 1, index));
        }
      }
      _ => {}
    }
  }
  None
}

fn collapse_matrix_inputs(
  inputs: Vec<IoVar>,
  groups: &[SplitMatrix],
) -> Vec<IoVar> {
  let mut out = Vec::new();
  for input in inputs {
    let Some((group, column)) = matrix_column(&input.name, groups) else {
      out.push(input);
      continue;
    };
    if column == 0 {
      out.push(IoVar {
        name: group.name.clone(),
        location: input.location,
        elements: 1,
        type_name: group.type_name.clone(),
      });
    }
  }
  out
}

fn matrix_column<'a>(
  name: &str,
  groups: &'a [SplitMatrix],
) -> Option<(&'a SplitMatrix, u32)> {
  for group in groups {
    for column in 0..group.columns {
      if name == format!("{}_yz_c{column}", group.name) {
        return Some((group, column));
      }
    }
  }
  None
}

type LocatedShaders = Result<(Vec<Tok>, Vec<IoVar>, Vec<IoVar>), String>;

/// naga accepts one parameter qualifier. GLSL ES stacks them (`const in`,
/// `highp in`). A redundant `in` is the default, and precision is not a
/// desktop GLSL parameter qualifier, so those tokens are dropped. `out`,
/// `inout`, and `const` stay.
fn relax_parameter_qualifiers(tokens: Vec<Tok>) -> Vec<Tok> {
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut out = Vec::with_capacity(tokens.len());
  for (index, token) in tokens.iter().enumerate() {
    if let Tok::Line(text) = token {
      let _ = apply_directive(text, &mut macros, &mut conds);
      out.push(token.clone());
      continue;
    }
    let drop = cond_live(&conds)
      && matches!(token, Tok::Ident(name) if {
        depth == 0
          && parens > 0
          && drop_parameter_qualifier(name, &tokens, index)
      });
    count_live_group(token, &conds, &mut depth, &mut parens);
    if drop {
      continue;
    }
    out.push(token.clone());
  }
  out
}

fn drop_parameter_qualifier(name: &str, tokens: &[Tok], index: usize) -> bool {
  let precision = matches!(name, "highp" | "mediump" | "lowp" | "precise");
  if name != "in" && !precision {
    return false;
  }
  let Some(next_at) = next_significant(tokens, index + 1) else {
    return false;
  };
  let Tok::Ident(next) = &tokens[next_at] else {
    return false;
  };
  let next_is_qualifier = matches!(
    next.as_str(),
    "in" | "out" | "inout" | "const" | "highp" | "mediump" | "lowp" | "precise"
  );
  if precision {
    return true;
  }
  if next_is_qualifier {
    return prev_significant(tokens, index).is_some_and(
      |at| matches!(&tokens[at], Tok::Ident(prev) if prev == "const"),
    );
  }
  true
}

/// Drops a fragment `in` that nothing reads when the vertex does not write
/// it. A matrix varying written as `name_yz_cN` still counts as `name`.
/// A read of an unmatched name stays, so the link still reports it.
fn strip_unmatched_inputs(
  tokens: &[Tok],
  varyings: &HashMap<String, u32>,
) -> Result<Vec<Tok>, String> {
  let uses = live_ident_counts(tokens)?;
  let mut edits = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    match &tokens[i] {
      Tok::Line(text) => {
        apply_directive(text, &mut macros, &mut conds)?;
      }
      Tok::Ident(name)
        if depth == 0 && parens == 0 && cond_live(&conds) && name == "in" =>
      {
        if let Some(edit) = fragment_input_edit(tokens, i, &uses, varyings)? {
          i = edit.1;
          edits.push(edit);
          continue;
        }
      }
      _ => {}
    }
    i += 1;
  }
  Ok(apply_edits(tokens, &edits))
}

fn live_ident_counts(tokens: &[Tok]) -> Result<HashMap<String, u32>, String> {
  let mut counts = HashMap::new();
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  for token in tokens {
    if let Tok::Line(text) = token {
      apply_directive(text, &mut macros, &mut conds)?;
      continue;
    }
    if !cond_live(&conds) {
      continue;
    }
    if let Tok::Ident(name) = token {
      *counts.entry(name.clone()).or_insert(0) += 1;
    }
  }
  Ok(counts)
}

/// A vertex matrix varying is already `name_yz_cN` when the fragment is
/// stripped. Those columns are still that varying.
fn vertex_writes_varying(name: &str, varyings: &HashMap<String, u32>) -> bool {
  if varyings.contains_key(name) {
    return true;
  }
  let prefix = format!("{name}_yz_c");
  varyings.keys().any(|key| {
    key.strip_prefix(&prefix).is_some_and(|rest| {
      !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit())
    })
  })
}

/// `(start, end, replacement)` when this `in` declaration drops a name.
/// `end` is exclusive. `None` leaves the declaration alone.
fn fragment_input_edit(
  tokens: &[Tok],
  io_at: usize,
  uses: &HashMap<String, u32>,
  varyings: &HashMap<String, u32>,
) -> Result<Option<(usize, usize, Vec<Tok>)>, String> {
  let type_at = next_significant(tokens, io_at + 1).unwrap_or(io_at);
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return Ok(None);
  };
  if classify_type(type_name).is_none() {
    return Ok(None);
  }
  let mut names = Vec::new();
  let mut cursor = type_at + 1;
  while let Some(name_at) = next_significant(tokens, cursor) {
    let Tok::Ident(var_name) = &tokens[name_at] else {
      break;
    };
    if var_name == "main" {
      break;
    }
    let mut end = name_at + 1;
    if let Some(bracket) = next_significant(tokens, end)
      && matches!(tokens[bracket], Tok::Sym('['))
    {
      let mut depth = 0i32;
      for (index, token) in tokens.iter().enumerate().skip(bracket) {
        match token {
          Tok::Sym('[') => depth += 1,
          Tok::Sym(']') => {
            depth -= 1;
            if depth == 0 {
              end = index + 1;
              break;
            }
          }
          _ => {}
        }
      }
    }
    names.push((var_name.clone(), name_at, end));
    cursor = end;
    let Some(sep) = next_significant(tokens, cursor) else {
      break;
    };
    match &tokens[sep] {
      Tok::Sym(',') => cursor = sep + 1,
      _ => break,
    }
  }
  if names.is_empty() {
    return Ok(None);
  }
  let droppable = |name: &str| {
    uses.get(name).copied().unwrap_or(0) <= 1
      && !vertex_writes_varying(name, varyings)
  };
  if !names.iter().any(|(name, _, _)| droppable(name)) {
    return Ok(None);
  }
  let start = io_decl_start(tokens, io_at);
  let end = statement_end(tokens, io_at)
    .ok_or_else(|| "expected ';' after a fragment input".to_string())?;
  if names.iter().all(|(name, _, _)| droppable(name)) {
    return Ok(Some((start, end, Vec::new())));
  }
  let mut replacement = tokens[start..=type_at].to_vec();
  let mut first = true;
  for (name, name_at, name_end) in &names {
    if droppable(name) {
      continue;
    }
    if !first {
      replacement.push(Tok::Sym(','));
    }
    first = false;
    replacement.push(Tok::Space(" ".to_string()));
    replacement.extend(tokens[*name_at..*name_end].iter().cloned());
  }
  replacement.push(Tok::Sym(';'));
  Ok(Some((start, end, replacement)))
}

fn io_decl_start(tokens: &[Tok], io_at: usize) -> usize {
  let mut start = qualifier_start(tokens, io_at);
  if let Some(close) = prev_significant(tokens, start)
    && matches!(tokens[close], Tok::Sym(')'))
    && let Some(open) = matching_open(tokens, close)
    && let Some(layout) = prev_significant(tokens, open)
    && matches!(&tokens[layout], Tok::Ident(name) if name == "layout")
  {
    start = layout;
  }
  start
}

fn statement_end(tokens: &[Tok], from: usize) -> Option<usize> {
  let mut parens = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(from) {
    match token {
      Tok::Sym('(') => parens += 1,
      Tok::Sym(')') => parens -= 1,
      Tok::Sym(';') if parens == 0 => return Some(index + 1),
      Tok::Sym('{') => return None,
      _ => {}
    }
  }
  None
}

fn apply_edits(tokens: &[Tok], edits: &[(usize, usize, Vec<Tok>)]) -> Vec<Tok> {
  let mut out = Vec::new();
  let mut cursor = 0;
  for (start, end, replacement) in edits {
    out.extend(tokens[cursor..*start].iter().cloned());
    out.extend(replacement.iter().cloned());
    cursor = *end;
  }
  out.extend(tokens[cursor..].iter().cloned());
  out
}

/// `bindAttribLocation` names the matrix. The vertex input was already split
/// into `name_yz_cN` columns, which occupy that location and the next ones.
fn matrix_column_location(
  name: &str,
  locations: &HashMap<String, u32>,
) -> Option<u32> {
  let (base, column) = name.rsplit_once("_yz_c")?;
  let column = column.parse::<u32>().ok()?;
  locations.get(base).copied()?.checked_add(column)
}

fn insert_locations(
  tokens: &[Tok],
  stage: Stage,
  attrib_locations: &HashMap<String, u32>,
  varying_locations: &HashMap<String, u32>,
) -> LocatedShaders {
  let mut inserts: HashMap<usize, u32> = HashMap::new();
  // Variables in declaration order. Fixed locations are claimed before any
  // other location is chosen, the way the GL linker assigns them, so a
  // later bound or explicit location does not collide with an earlier
  // automatic one.
  let mut pending: Vec<PendingIo> = Vec::new();
  // Attribute locations, varying locations, and fragment outputs are three
  // spaces. A vertex `out` may use location 0 while an attribute also does.
  let mut used_in: HashSet<u32> = HashSet::new();
  let mut used_out: HashSet<u32> = HashSet::new();
  // `yz_vertex_id` is declared first, but a bound attribute may also want
  // location 0. Claim it after every other input.
  let mut deferred_vertex_id: Option<usize> = None;
  let mut depth = 0i32;
  // `in` and `out` on a function parameter are not shader inputs. Those
  // qualifiers sit inside the parameter list, still at brace depth 0.
  let mut parens = 0i32;
  // Declarations inside a failing `#if` are not linked. Three.js leaves
  // instancing attributes there, and giving them locations pushes `position`
  // past the eight attribute slots.
  let mut macros = HashMap::new();
  let mut conds = Vec::new();
  // GLSL ES allows one fragment output, including an array, to omit its
  // location. Every output needs a location when the shader declares more
  // than one.
  struct FragDecl {
    explicit: bool,
    variables: u32,
  }
  let mut frag_decls = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    match &tokens[i] {
      Tok::Line(text) => {
        apply_directive(text, &mut macros, &mut conds)?;
      }
      Tok::Ident(name)
        if depth == 0
          && parens == 0
          && cond_live(&conds)
          && (name == "in" || name == "out") =>
      {
        let start = qualifier_start(tokens, i);
        let explicit = if start > 0 {
          explicit_location(tokens, start)
        } else {
          None
        };
        let mut type_at = next_significant(tokens, i + 1)
          .ok_or_else(|| "expected a type".to_string())?;
        while let Tok::Ident(qualifier) = &tokens[type_at]
          && matches!(
            qualifier.as_str(),
            "highp" | "mediump" | "lowp" | "precise"
          )
        {
          type_at = next_significant(tokens, type_at + 1)
            .ok_or_else(|| "expected a type".to_string())?;
        }
        let Tok::Ident(type_name) = &tokens[type_at] else {
          return Err("expected a type".to_string());
        };
        if classify_type(type_name).is_none() && type_name != "void" {
          i += 1;
          continue;
        }
        let type_name = type_name.clone();
        let pending_before = pending.len();
        let mut cursor = type_at + 1;
        let mut ordinal = 0u32;
        let base = explicit;
        while let Some(name_at) = next_significant(tokens, cursor) {
          let Tok::Ident(var_name) = &tokens[name_at] else {
            break;
          };
          if var_name == "main" {
            break;
          }
          let var_name = var_name.clone();
          cursor = name_at + 1;
          let mut elements = 1u32;
          if let Some(bracket) = next_significant(tokens, cursor)
            && matches!(tokens[bracket], Tok::Sym('['))
          {
            let size_at = next_significant(tokens, bracket + 1);
            if let Some(size_at) = size_at {
              let after = next_significant(tokens, size_at + 1);
              if matches!(after, Some(at) if matches!(tokens[at], Tok::Sym(']')))
              {
                if let Tok::Num(text) = &tokens[size_at]
                  && let Some(count) = int_literal(text)
                  && count > 1
                {
                  elements = count;
                }
                cursor = after.unwrap() + 1;
              }
            }
          }
          let preferred = if name == "in" && stage == Stage::Vertex {
            attrib_locations
              .get(&var_name)
              .copied()
              .or_else(|| matrix_column_location(&var_name, attrib_locations))
          } else if (name == "out" && stage == Stage::Vertex)
            || (name == "in" && stage == Stage::Fragment)
          {
            varying_locations.get(&var_name).copied()
          } else {
            None
          };
          if var_name == "yz_vertex_id" && base.is_none() && preferred.is_none()
          {
            deferred_vertex_id = Some(start);
            let Some(sep) = next_significant(tokens, cursor) else {
              break;
            };
            match &tokens[sep] {
              Tok::Sym(',') => cursor = sep + 1,
              _ => break,
            }
            continue;
          }
          let fixed = match base {
            Some(base) => Some(
              base
                .checked_add(ordinal)
                .ok_or_else(|| "location is out of range".to_string())?,
            ),
            None => preferred,
          };
          pending.push(PendingIo {
            input: name == "in",
            start,
            explicit: explicit.is_some(),
            fixed,
            var: IoVar {
              name: var_name,
              location: 0,
              elements,
              type_name: type_name.clone(),
            },
          });
          ordinal += elements;
          let Some(sep) = next_significant(tokens, cursor) else {
            break;
          };
          match &tokens[sep] {
            Tok::Sym(',') => cursor = sep + 1,
            _ => break,
          }
        }
        if stage == Stage::Fragment && name == "out" {
          let added = pending.len() - pending_before;
          if added > 0 {
            frag_decls.push(FragDecl {
              explicit: explicit.is_some(),
              variables: added as u32,
            });
          }
        }
      }
      _ => {}
    }
    i += 1;
  }
  let several =
    frag_decls.len() > 1 || frag_decls.iter().any(|decl| decl.variables > 1);
  if several && frag_decls.iter().any(|decl| !decl.explicit) {
    return Err("fragment outputs need explicit locations".to_string());
  }
  for item in &mut pending {
    let Some(location) = item.fixed else {
      continue;
    };
    let used = if item.input {
      &mut used_in
    } else {
      &mut used_out
    };
    claim_run(used, location, item.var.elements)?;
    item.var.location = location;
  }
  // The columns of an unbound matrix attribute are consecutive, because
  // the attribute is set through its first location.
  let mut column_base: HashMap<String, u32> = HashMap::new();
  for index in 0..pending.len() {
    if pending[index].fixed.is_some() {
      continue;
    }
    let input = pending[index].input;
    let used = if input { &mut used_in } else { &mut used_out };
    let name = pending[index].var.name.clone();
    let column = (input && stage == Stage::Vertex)
      .then(|| name.rsplit_once("_yz_c"))
      .flatten()
      .and_then(|(base, column)| {
        Some((base.to_string(), column.parse::<u32>().ok()?))
      });
    let location = match &column {
      Some((base, column)) if *column > 0 => column_base
        .get(base)
        .and_then(|first| first.checked_add(*column))
        .ok_or_else(|| {
          format!("matrix attribute {base} has no first column")
        })?,
      Some((base, _)) => {
        let columns = pending
          .iter()
          .filter(|item| {
            item.input
              && item.var.name.rsplit_once("_yz_c").is_some_and(
                |(other, column)| {
                  other == base && column.parse::<u32>().is_ok()
                },
              )
          })
          .count() as u32;
        let location = allocate_run(used, columns)?;
        column_base.insert(base.clone(), location);
        location
      }
      None => allocate_run(used, pending[index].var.elements)?,
    };
    pending[index].var.location = location;
  }
  let mut inputs = Vec::new();
  let mut outputs = Vec::new();
  for item in pending {
    if !item.explicit {
      inserts.entry(item.start).or_insert(item.var.location);
    }
    if item.input {
      inputs.push(item.var);
    } else {
      outputs.push(item.var);
    }
  }
  if let Some(start) = deferred_vertex_id {
    let location = allocate_run(&mut used_in, 1)?;
    inserts.insert(start, location);
    inputs.push(IoVar {
      name: "yz_vertex_id".to_string(),
      location,
      elements: 1,
      type_name: "int".to_string(),
    });
  }
  let mut out = Vec::new();
  for (index, token) in tokens.iter().enumerate() {
    if let Some(location) = inserts.get(&index) {
      out.push(Tok::Ident("layout".to_string()));
      out.push(Tok::Sym('('));
      out.push(Tok::Ident("location".to_string()));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('='));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Num(location.to_string()));
      out.push(Tok::Sym(')'));
      out.push(Tok::Space(" ".to_string()));
    }
    out.push(token.clone());
  }
  Ok((out, inputs, outputs))
}

/// `in vec4 a, b;` becomes `in vec4 a; in vec4 b;`, so each variable gets
/// its own `layout(location)`. A declaration with an explicit location keeps
/// its declarators together.
fn split_io_declarators(tokens: &[Tok]) -> Result<Vec<Tok>, String> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut macros = HashMap::new();
  let mut conds = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    if let Tok::Line(text) = &tokens[i] {
      apply_directive(text, &mut macros, &mut conds)?;
    }
    let io =
      matches!(&tokens[i], Tok::Ident(name) if name == "in" || name == "out");
    if !(io && depth == 0 && parens == 0 && cond_live(&conds)) {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let start = qualifier_start(tokens, i);
    let Some(split) = io_declarators(tokens, i, start) else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    // The qualifiers before `in` or `out` are already in `out`.
    out.truncate(out.len() - (i - start));
    let (head, declarators, semicolon) = split;
    for (index, declarator) in declarators.iter().enumerate() {
      if index > 0 {
        out.push(Tok::Space(" ".to_string()));
      }
      out.extend_from_slice(&tokens[start..head]);
      out.push(Tok::Space(" ".to_string()));
      out.extend_from_slice(declarator);
      out.push(Tok::Sym(';'));
    }
    i = semicolon + 1;
  }
  Ok(out)
}

/// The end of the type, each declarator, and the `;` of an `in` or `out`
/// declaration with more than one declarator and no explicit location.
fn io_declarators(
  tokens: &[Tok],
  io_at: usize,
  start: usize,
) -> Option<(usize, Vec<Vec<Tok>>, usize)> {
  if start > 0 && explicit_location(tokens, start).is_some() {
    return None;
  }
  let mut type_at = next_significant(tokens, io_at + 1)?;
  while let Tok::Ident(word) = &tokens[type_at]
    && matches!(word.as_str(), "highp" | "mediump" | "lowp" | "precise")
  {
    type_at = next_significant(tokens, type_at + 1)?;
  }
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return None;
  };
  classify_type(type_name)?;
  let mut declarators = Vec::new();
  let mut current = Vec::new();
  let mut nesting = 0i32;
  let mut at = type_at + 1;
  while at < tokens.len() {
    match &tokens[at] {
      Tok::Sym('(' | '[') => nesting += 1,
      Tok::Sym(')' | ']') => nesting -= 1,
      Tok::Sym(',') if nesting == 0 => {
        declarators.push(std::mem::take(&mut current));
        at += 1;
        continue;
      }
      Tok::Sym(';') if nesting == 0 => {
        declarators.push(current);
        return (declarators.len() > 1).then_some((
          type_at + 1,
          declarators,
          at,
        ));
      }
      Tok::Sym('{' | '}') | Tok::Line(_) => return None,
      _ => {}
    }
    current.push(tokens[at].clone());
    at += 1;
  }
  None
}

struct PendingIo {
  input: bool,
  /// First token of the declaration, where a `layout` is inserted.
  start: usize,
  explicit: bool,
  /// An explicit, bound, or varying location.
  fixed: Option<u32>,
  var: IoVar,
}

fn claim_run(
  used: &mut HashSet<u32>,
  location: u32,
  count: u32,
) -> Result<(), String> {
  for offset in 0..count.max(1) {
    let slot = location
      .checked_add(offset)
      .ok_or_else(|| "location is out of range".to_string())?;
    if !used.insert(slot) {
      return Err(format!("location {slot} is used twice"));
    }
  }
  Ok(())
}

/// The lowest `count` consecutive locations that are free.
fn allocate_run(used: &mut HashSet<u32>, count: u32) -> Result<u32, String> {
  let count = count.max(1);
  let mut location = 0u32;
  loop {
    let free = (0..count).all(|offset| {
      location
        .checked_add(offset)
        .is_some_and(|slot| !used.contains(&slot))
    });
    if free {
      claim_run(used, location, count)?;
      return Ok(location);
    }
    location = location
      .checked_add(1)
      .ok_or_else(|| "location is out of range".to_string())?;
  }
}

fn qualifier_start(tokens: &[Tok], io_at: usize) -> usize {
  let mut start = io_at;
  while let Some(prev) = prev_significant(tokens, start) {
    match &tokens[prev] {
      Tok::Ident(name)
        if matches!(
          name.as_str(),
          "flat"
            | "smooth"
            | "centroid"
            | "noperspective"
            | "invariant"
            | "highp"
            | "mediump"
            | "lowp"
            | "precise"
        ) =>
      {
        start = prev;
      }
      _ => break,
    }
  }
  start
}

fn explicit_location(tokens: &[Tok], decl_at: usize) -> Option<u32> {
  let close = prev_significant(tokens, decl_at)?;
  if !matches!(tokens[close], Tok::Sym(')')) {
    return None;
  }
  let open = matching_open(tokens, close)?;
  let layout = prev_significant(tokens, open)?;
  if !matches!(&tokens[layout], Tok::Ident(name) if name == "layout") {
    return None;
  }
  binding_or_location(&tokens[open + 1..close], "location")
}

fn inject_clip_z(tokens: &mut Vec<Tok>, draw_buffers: bool) {
  // wgpu addresses row 0 from the top. Negating clip Y puts window y 0 on
  // that row, which is also texture coordinate v 0. The pipeline swaps the
  // front face so winding stays counterclockwise.
  inject_before_exits(
    tokens,
    draw_buffers,
    "\n  gl_Position.y = -gl_Position.y;\n  gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;\n",
  );
}

fn inject_before_exits(
  tokens: &mut Vec<Tok>,
  draw_buffers: bool,
  statement: &str,
) {
  let Some(body) = main_body(tokens, draw_buffers) else {
    return;
  };
  let statement = Tok::Space(statement.to_string());
  // A `return` may be the whole body of an `if`, an `else`, or a loop, so
  // the statements and the `return` go into one block.
  let mut returns = Vec::new();
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  for (index, token) in
    tokens.iter().enumerate().take(body.end).skip(body.start)
  {
    if let Tok::Line(text) = token {
      let _ = apply_directive(text, &mut macros, &mut conds);
      continue;
    }
    let is_return = cond_live(&conds)
      && matches!(token, Tok::Ident(name) if name == "return" && depth >= 0);
    count_live_group(token, &conds, &mut depth, &mut parens);
    if is_return
      && let Some(semicolon) =
        (index + 1..body.end).find(|&at| matches!(tokens[at], Tok::Sym(';')))
    {
      returns.push((index, semicolon));
    }
  }
  tokens.insert(body.end, statement.clone());
  for (index, semicolon) in returns.into_iter().rev() {
    tokens.insert(semicolon + 1, Tok::Sym('}'));
    tokens.insert(index, statement.clone());
    tokens.insert(index, Tok::Sym('{'));
  }
}

fn inject_main_start(
  tokens: &mut Vec<Tok>,
  draw_buffers: bool,
  statement: &str,
) {
  let Some(body) = main_body(tokens, draw_buffers) else {
    return;
  };
  tokens.insert(body.start, Tok::Space(statement.to_string()));
}

/// Constant stores from the global array into the four draw-buffer outputs
/// before each exit of `main`.
fn inject_frag_data_array(tokens: &mut Vec<Tok>, draw_buffers: bool) {
  inject_before_exits(
    tokens,
    draw_buffers,
    "\n  yz_frag_data_0 = yz_frag_data_local[0];\n  yz_frag_data_1 = yz_frag_data_local[1];\n  yz_frag_data_2 = yz_frag_data_local[2];\n  yz_frag_data_3 = yz_frag_data_local[3];\n",
  );
}

struct Span {
  start: usize,
  end: usize,
}

fn main_body(tokens: &[Tok], draw_buffers: bool) -> Option<Span> {
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut macros = syntax_macros(draw_buffers);
  let mut conds = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      let _ = apply_directive(text, &mut macros, &mut conds);
      i += 1;
      continue;
    }
    let live = cond_live(&conds);
    match &tokens[i] {
      Tok::Ident(name) if live && depth == 0 && name == "main" => {
        let open = next_significant(tokens, i + 1)?;
        if !matches!(tokens[open], Tok::Sym('(')) {
          i += 1;
          continue;
        }
        let close = matching_close(tokens, open)?;
        let brace = next_significant(tokens, close + 1)?;
        if !matches!(tokens[brace], Tok::Sym('{')) {
          // A prototype. The definition follows.
          i = brace + 1;
          continue;
        }
        let end = matching_close(tokens, brace)?;
        return Some(Span {
          start: brace + 1,
          end,
        });
      }
      _ => {}
    }
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    i += 1;
  }
  None
}

fn inject_block_layouts(
  tokens: &mut Vec<Tok>,
  plan: &Plan,
) -> Result<(), String> {
  if plan.blocks.is_empty() {
    return Ok(());
  }
  let mut out = Vec::new();
  let mut i = 0;
  let mut depth = 0i32;
  let mut parens = 0i32;
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      let _ = apply_directive(text, &mut macros, &mut conds);
    }
    if depth == 0
      && cond_live(&conds)
      && matches!(&tokens[i], Tok::Ident(name) if name == "uniform")
      && let Some(type_at) = next_significant(tokens, i + 1)
      && let Tok::Ident(name) = &tokens[type_at]
      && classify_type(name).is_none()
      && let Some(block) = plan.blocks.iter().find(|block| block.name == *name)
    {
      if let Some(start) = layout_start_at_end(&out) {
        out.truncate(start);
      }
      out.push(Tok::Ident("layout".to_string()));
      out.push(Tok::Sym('('));
      out.push(Tok::Ident("std140".to_string()));
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Ident("set".to_string()));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('='));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Num("0".to_string()));
      out.push(Tok::Sym(','));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Ident("binding".to_string()));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('='));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Num(block.wgpu_binding.to_string()));
      out.push(Tok::Sym(')'));
      out.push(Tok::Space(" ".to_string()));
    }
    count_live_group(&tokens[i], &conds, &mut depth, &mut parens);
    out.push(tokens[i].clone());
    i += 1;
  }
  *tokens = out;
  Ok(())
}

/// WebGL 1 rejects an identifier past 256 characters. WebGL 2 uses the
/// GLSL ES 3.00 limit of 1024.
pub(crate) fn identifier_limit(webgl2: bool) -> usize {
  if webgl2 { 1024 } else { 256 }
}

/// A token longer than `max` fails compilation. Comments are skipped.
/// A `#define` replacement is still a token.
fn source_has_long_identifier(source: &str, max: usize) -> bool {
  let chars: Vec<char> = source.chars().collect();
  let mut i = 0;
  while i < chars.len() {
    let c = chars[i];
    if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
      i += 2;
      while i < chars.len() && chars[i] != '\n' {
        i += 1;
      }
      continue;
    }
    if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
      i += 2;
      while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
        i += 1;
      }
      i = (i + 2).min(chars.len());
      continue;
    }
    if c == '_' || c.is_ascii_alphabetic() {
      let start = i;
      i += 1;
      while i < chars.len()
        && (chars[i] == '_' || chars[i].is_ascii_alphanumeric())
      {
        i += 1;
      }
      if i - start > max {
        return true;
      }
      continue;
    }
    i += 1;
  }
  false
}

/// GLSL ES 3.00 joins a line that ends in `\` with the next. GLSL ES 1.00
/// has no `\`, so its source is unchanged. Each removed line break is
/// restored after the joined line, so later lines keep their numbers.
fn splice_lines(source: &str) -> std::borrow::Cow<'_, str> {
  if !source.contains("\\\n") && !source.contains("\\\r\n")
    || !declares_essl3(source)
  {
    return std::borrow::Cow::Borrowed(source);
  }
  let mut out = String::with_capacity(source.len());
  let mut pending = 0usize;
  let mut chars = source.chars().peekable();
  while let Some(c) = chars.next() {
    if c == '\\' {
      if chars.peek() == Some(&'\n') {
        chars.next();
        pending += 1;
        continue;
      }
      if chars.peek() == Some(&'\r') {
        let mut ahead = chars.clone();
        ahead.next();
        if ahead.peek() == Some(&'\n') {
          chars.next();
          chars.next();
          pending += 1;
          continue;
        }
      }
    }
    out.push(c);
    if c == '\n' {
      for _ in 0..pending {
        out.push('\n');
      }
      pending = 0;
    }
  }
  std::borrow::Cow::Owned(out)
}

/// The source starts with `#version 300 es`. Only whitespace may come
/// before it.
fn declares_essl3(source: &str) -> bool {
  let rest = source.trim_start();
  let Some(rest) = rest.strip_prefix('#') else {
    return false;
  };
  let rest = rest.trim_start_matches([' ', '\t']);
  let Some(rest) = rest.strip_prefix("version") else {
    return false;
  };
  rest.trim_start_matches([' ', '\t']).starts_with("300")
}

fn tokenize(source: &str) -> Result<Vec<Tok>, String> {
  let source = splice_lines(source);
  let chars: Vec<char> = source.chars().collect();
  let mut tokens = Vec::new();
  let mut i = 0;
  let mut line_start = true;
  // The number of the current line, for `__LINE__` in a condition.
  let mut line = 1u64;
  while i < chars.len() {
    let c = chars[i];
    if c == '\n' {
      tokens.push(Tok::Space("\n".to_string()));
      i += 1;
      line += 1;
      line_start = true;
      continue;
    }
    if c.is_whitespace() {
      let start = i;
      i += 1;
      while i < chars.len() && chars[i].is_whitespace() && chars[i] != '\n' {
        i += 1;
      }
      tokens.push(Tok::Space(chars[start..i].iter().collect()));
      continue;
    }
    if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
      let start = i;
      i += 2;
      while i < chars.len() && chars[i] != '\n' {
        i += 1;
      }
      tokens.push(Tok::Space(chars[start..i].iter().collect()));
      continue;
    }
    if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
      let start = i;
      i += 2;
      while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
        i += 1;
      }
      if i + 1 >= chars.len() {
        return Err("unterminated block comment".to_string());
      }
      i += 2;
      let comment: String = chars[start..i].iter().collect();
      line += comment.matches('\n').count() as u64;
      tokens.push(Tok::Space(comment));
      continue;
    }
    if line_start && c == '#' {
      // A block comment is one space, even when it spans lines. Its line
      // breaks follow the directive.
      let mut text = String::new();
      let mut breaks = 0u64;
      while i < chars.len() && chars[i] != '\n' {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '\n' {
          text.push_str("\\\n");
          i += 2;
          continue;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
          let mut end = i + 2;
          while end + 1 < chars.len()
            && !(chars[end] == '*' && chars[end + 1] == '/')
          {
            end += 1;
          }
          if end + 1 >= chars.len() {
            return Err("unterminated block comment".to_string());
          }
          breaks += chars[i..end].iter().filter(|c| **c == '\n').count() as u64;
          text.push(' ');
          i = end + 2;
          continue;
        }
        text.push(chars[i]);
        i += 1;
      }
      let text = directive_line_number(&text, line);
      if let Some(next) = line_directive(&text) {
        line = next.saturating_sub(1 + breaks);
      }
      tokens.push(Tok::Line(text));
      for _ in 0..breaks {
        tokens.push(Tok::Space("\n".to_string()));
      }
      line += breaks;
      line_start = false;
      continue;
    }
    line_start = false;
    if c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()
      || c.is_ascii_digit()
    {
      let start = i;
      if c == '0' && i + 1 < chars.len() && matches!(chars[i + 1], 'x' | 'X') {
        i += 2;
        while i < chars.len() && chars[i].is_ascii_hexdigit() {
          i += 1;
        }
      } else {
        while i < chars.len() && chars[i].is_ascii_digit() {
          i += 1;
        }
        if i < chars.len() && chars[i] == '.' {
          i += 1;
          while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
          }
        }
        if i < chars.len() && matches!(chars[i], 'e' | 'E') {
          i += 1;
          if i < chars.len() && matches!(chars[i], '+' | '-') {
            i += 1;
          }
          while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
          }
        }
      }
      tokens.push(Tok::Num(chars[start..i].iter().collect()));
      continue;
    }
    if c == '_' || c.is_ascii_alphabetic() {
      let start = i;
      i += 1;
      while i < chars.len()
        && (chars[i] == '_' || chars[i].is_ascii_alphanumeric())
      {
        i += 1;
      }
      tokens.push(Tok::Ident(chars[start..i].iter().collect()));
      continue;
    }
    tokens.push(Tok::Sym(c));
    i += 1;
  }
  Ok(tokens)
}

/// `__LINE__` in `#if` or `#elif` is the directive's line number.
fn directive_line_number(text: &str, line: u64) -> String {
  let body = text[1..].trim_start();
  if !(body.starts_with("if") || body.starts_with("elif"))
    || body.starts_with("ifdef")
    || body.starts_with("ifndef")
    || !text.contains("__LINE__")
  {
    return text.to_string();
  }
  let mut out = String::with_capacity(text.len());
  let mut rest = text;
  while let Some(at) = rest.find("__LINE__") {
    let before = rest[..at].chars().next_back();
    let after = rest[at + 8..].chars().next();
    let ident = |c: Option<char>| {
      c.is_some_and(|c| c == '_' || c.is_ascii_alphanumeric())
    };
    out.push_str(&rest[..at]);
    if ident(before) || ident(after) {
      out.push_str("__LINE__");
    } else {
      out.push_str(&line.to_string());
    }
    rest = &rest[at + 8..];
  }
  out.push_str(rest);
  out
}

/// The number `#line` gives the next line.
fn line_directive(text: &str) -> Option<u64> {
  let body = text[1..].trim_start().strip_prefix("line")?;
  if !body.starts_with([' ', '\t']) {
    return None;
  }
  body.split_whitespace().next()?.parse().ok()
}

fn strip(tokens: Vec<Tok>) -> Result<Vec<Tok>, String> {
  let mut out = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Line(text) => {
        match directive_name(text).map(str::to_string).as_deref() {
          Some("version" | "extension" | "line" | "pragma") => {}
          _ => out.push(tokens[i].clone()),
        }
      }
      Tok::Ident(name) if name == "precision" => {
        while i < tokens.len() && !matches!(tokens[i], Tok::Sym(';')) {
          i += 1;
        }
      }
      Tok::Ident(name)
        if matches!(name.as_str(), "lowp" | "mediump" | "highp") =>
      {
        if next_significant(&tokens, i + 1)
          .is_some_and(|next| matches!(tokens[next], Tok::Num(_)))
        {
          return Err(
            "a precision qualifier cannot apply to a literal".to_string(),
          );
        }
      }
      // `invariant varying` keeps the storage qualifier. `invariant name;`
      // is only a marker, and the name would otherwise be a statement.
      Tok::Ident(name) if name == "invariant" => {
        if !invariant_starts_declaration(&tokens, i)
          && let Some(semi) = standalone_invariant_semicolon(&tokens, i)
        {
          i = semi;
        }
      }
      _ => out.push(tokens[i].clone()),
    }
    i += 1;
  }
  Ok(out)
}

/// The name may touch the next token. `#if(1)` is an `if` directive.
fn directive_name(line: &str) -> Option<&str> {
  let rest = line.trim().strip_prefix('#')?.trim_start();
  let mut chars = rest.char_indices();
  let (_, first) = chars.next()?;
  if first != '_' && !first.is_ascii_alphabetic() {
    return None;
  }
  let end = chars
    .find(|(_, c)| *c != '_' && !c.is_ascii_alphanumeric())
    .map(|(index, _)| index)
    .unwrap_or(rest.len());
  Some(&rest[..end])
}

fn directive_body(line: &str) -> Option<&str> {
  let name = directive_name(line)?;
  let rest = line.trim().strip_prefix('#')?.trim_start();
  let rest = rest.strip_prefix(name)?.trim_start();
  let rest = match rest.find("//") {
    Some(at) => rest[..at].trim(),
    None => rest,
  };
  Some(rest)
}

/// The identifier a live `gl_FragColor` already writes, when the shader
/// defines that alias. The directive may already be commented so naga does
/// not expand it a second time.
fn frag_color_alias(tokens: &[Tok]) -> Option<String> {
  tokens.iter().find_map(|token| {
    let Tok::Line(text) = token else {
      return None;
    };
    let text = uncommented_directive(text);
    if directive_name(text) != Some("define") {
      return None;
    }
    let body = directive_body(text)?;
    let mut words = body.split_whitespace();
    let macro_name = words.next();
    let value = words.next()?;
    if words.next().is_none()
      && macro_name == Some("gl_FragColor")
      && is_glsl_ident(value)
    {
      Some(value.to_string())
    } else {
      None
    }
  })
}

fn uncommented_directive(text: &str) -> &str {
  let trimmed = text.trim();
  if let Some(rest) = trimmed.strip_prefix("//") {
    let rest = rest.trim_start();
    if rest.starts_with('#') {
      return rest;
    }
  }
  trimmed
}

fn is_glsl_ident(text: &str) -> bool {
  let mut chars = text.chars();
  match chars.next() {
    Some(c) if c == '_' || c.is_ascii_alphabetic() => {}
    _ => return false,
  }
  chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The end of a bool-uniform use, when that use should become a comparison.
/// An index on a scalar bool is included. A call is left alone.
fn bool_uniform_use(
  tokens: &[Tok],
  index: usize,
  plan: &Plan,
) -> Option<usize> {
  let Tok::Ident(name) = &tokens[index] else {
    return None;
  };
  let member = plan.members.iter().find(|member| member.name == *name)?;
  if !is_bool_kind(member.ty) {
    return None;
  }
  // `t.x` names a field, and `x(` a function.
  if prev_is_member(tokens, index)
    || next_significant(tokens, index + 1)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
  {
    return None;
  }
  if member.array {
    if next_significant(tokens, index + 1)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('[')))
    {
      return index_end(tokens, index).map(|close| close + 1);
    }
    return None;
  }
  Some(index + 1)
}

/// What a read through a uniform struct becomes.
enum StoredRead {
  /// A boolean field of this size, compared with zero.
  Bool(u8),
  /// An element of an array field held in `vec4` slots: the swizzle, and
  /// the size of a boolean element.
  Slot(&'static str, Option<u8>),
  /// A whole array field held in `vec4` slots, rebuilt by
  /// `yz_slots_<struct>_<field>`.
  Slots(String),
  /// A struct value, rebuilt by `yz_load_<name>`.
  Struct(String),
}

/// `uni.b`, `uni.t`, `uni`, or `uni[i].t.b` when the read has a boolean
/// in it. The block stores those as integers. Returns the end of the
/// access chain and its conversion.
fn stored_struct_read(
  tokens: &[Tok],
  index: usize,
  plan: &Plan,
  stored: &HashSet<String>,
) -> Option<(usize, StoredRead)> {
  if prev_is_declaration(tokens, index) || prev_is_member(tokens, index) {
    return None;
  }
  let Tok::Ident(name) = &tokens[index] else {
    return None;
  };
  let member = plan.members.iter().find(|member| {
    member.name == *name
      && member.ty == TypeKind::Struct
      && stored.contains(&member.type_name)
  })?;
  let mut type_name = member.type_name.clone();
  let mut array = member.array;
  let mut end = index + 1;
  // The swizzle of the array field just named, and of its element once
  // indexed.
  let mut field_slot: Option<(&'static str, String)> = None;
  let mut element_slot = None;
  while let Some(next) = next_significant(tokens, end) {
    match tokens[next] {
      Tok::Sym('[') if array => {
        end = matching_bracket(tokens, next)? + 1;
        array = false;
        element_slot = field_slot.take().map(|(swizzle, _)| swizzle);
      }
      Tok::Sym('.') if !array => {
        let Some(def) = plan.structs.iter().find(|def| def.name == type_name)
        else {
          break;
        };
        let Some(field_at) = next_significant(tokens, next + 1) else {
          break;
        };
        let Tok::Ident(field) = &tokens[field_at] else {
          break;
        };
        let Some(found) = struct_field_types(&def.source)
          .into_iter()
          .find(|candidate| candidate.name == *field)
        else {
          break;
        };
        field_slot = narrow_array_field(&found).map(|(_, swizzle)| {
          (swizzle, format!("yz_slots_{}_{}", def.name, found.name))
        });
        type_name = found.type_name;
        array = found.count.is_some();
        end = field_at + 1;
      }
      _ => break,
    }
  }
  if array {
    let (_, helper) = field_slot?;
    return Some((end, StoredRead::Slots(helper)));
  }
  if let Some(swizzle) = element_slot {
    return Some((end, StoredRead::Slot(swizzle, bool_type_size(&type_name))));
  }
  if let Some(size) = bool_type_size(&type_name) {
    return Some((end, StoredRead::Bool(size)));
  }
  stored
    .contains(&type_name)
    .then_some((end, StoredRead::Struct(type_name)))
}

/// `read.x` or `read.xy`, compared with zero for a boolean element.
fn slot_read(
  mut read: Vec<Tok>,
  swizzle: &str,
  boolean: Option<u8>,
) -> Vec<Tok> {
  read.push(Tok::Sym('.'));
  read.push(Tok::Ident(swizzle.to_string()));
  match boolean {
    Some(1) => wrap_not_zero(&read),
    Some(size) => not_equal_span(&read, size),
    None => read,
  }
}

fn bool_type_size(name: &str) -> Option<u8> {
  match name {
    "bool" => Some(1),
    "bvec2" => Some(2),
    "bvec3" => Some(3),
    "bvec4" => Some(4),
    _ => None,
  }
}

fn bool_uniform_expr(span: &[Tok], plan: &Plan) -> Vec<Tok> {
  let Some(name) = span.iter().find_map(|token| match token {
    Tok::Ident(name) => Some(name.clone()),
    _ => None,
  }) else {
    return span.to_vec();
  };
  let kind = plan
    .members
    .iter()
    .find(|member| member.name == name)
    .map(|member| member.ty);
  let Some(kind) = kind else {
    return span.to_vec();
  };
  match kind {
    TypeKind::Scalar(Scalar::Bool) => wrap_not_zero(span),
    TypeKind::Vector {
      scalar: Scalar::Bool,
      size,
    } if span.iter().any(|token| matches!(token, Tok::Sym('['))) => {
      not_equal_span(span, size)
    }
    TypeKind::Vector {
      scalar: Scalar::Bool,
      size,
    } => not_equal_zero(&name, size),
    _ => span.to_vec(),
  }
}

/// Marks each identifier in `names` that refers to a local variable or a
/// parameter of that name instead of the global uniform. A declarator is
/// marked too.
fn local_shadows(
  tokens: &[Tok],
  names: &HashSet<String>,
  structs: &[StructDef],
) -> Vec<bool> {
  if names.is_empty() {
    return vec![false; tokens.len()];
  }
  let declared = resolve_declarations(tokens, structs);
  tokens
    .iter()
    .zip(&declared.uses)
    .map(|(token, declared)| {
      matches!(token, Tok::Ident(name) if names.contains(name))
        && declared.as_ref().is_some_and(|declared| declared.local)
    })
    .collect()
}

/// The declaration an identifier refers to.
#[derive(Clone)]
struct Declared {
  type_name: String,
  /// A local variable or a parameter, not a global.
  local: bool,
  /// The same for every use of one declaration.
  id: usize,
}

struct Declarations {
  /// For each identifier token, the variable it names when `tokens`
  /// declares it. A declarator names its own variable.
  uses: Vec<Option<Declared>>,
  /// The return type of each function `tokens` defines or declares.
  functions: HashMap<String, String>,
}

/// A scope's names with their type and declaration id, the last token of a
/// `for` scope, and whether the scope is a body of fields.
type ResolveScope = (HashMap<String, (String, usize)>, Option<usize>, bool);

/// Resolves each variable use to its declaration by scope. A name enters
/// scope after its declarator, so the initializer of `float u = u;` reads
/// the outer `u`. A parameter is in scope in its function body, and a
/// `for` initializer through the loop.
fn resolve_declarations(tokens: &[Tok], structs: &[StructDef]) -> Declarations {
  let mut uses: Vec<Option<Declared>> = vec![None; tokens.len()];
  let mut functions = HashMap::new();
  let mut struct_names: HashSet<String> =
    structs.iter().map(|def| def.name.clone()).collect();
  for (index, token) in tokens.iter().enumerate() {
    if matches!(token, Tok::Ident(word) if word == "struct")
      && let Some(at) = next_significant(tokens, index + 1)
      && let Tok::Ident(name) = &tokens[at]
    {
      struct_names.insert(name.clone());
    }
  }
  // `void` declares only a function, so its parameters are resolved too.
  let is_type = |name: &str| {
    classify_type(name).is_some()
      || struct_names.contains(name)
      || name == "void"
  };
  // The first scope is global. A block scope ends at its closing brace. A
  // `for` scope ends after the token index it carries. A struct or block
  // body declares fields, which are not variables.
  let mut scopes: Vec<ResolveScope> = vec![(HashMap::new(), None, false)];
  let mut next_id = 0usize;
  let mut parameters = HashMap::new();
  let mut parameter_list = None;
  let mut activations: Vec<(usize, String, String, usize)> = Vec::new();
  let mut depth = 0i32;
  let mut statement_start = true;
  // The paren depth and type of the declaration being read, and whether
  // the next identifier is a declarator.
  let mut declaration: Option<(i32, String)> = None;
  let mut expect_declarator = false;
  let mut skip_to = 0;
  for i in 0..tokens.len() {
    if i < skip_to {
      continue;
    }
    while scopes.len() > 1
      && scopes
        .last()
        .is_some_and(|(_, end, _)| end.is_some_and(|end| i > end))
    {
      scopes.pop();
    }
    activations.retain(|(at, name, type_name, id)| {
      if *at != i {
        return true;
      }
      if let Some((scope, _, _)) = scopes.last_mut() {
        scope.insert(name.clone(), (type_name.clone(), *id));
      }
      false
    });
    let global = scopes.len() == 1;
    let fields = scopes.last().is_some_and(|(_, _, fields)| *fields);
    match &tokens[i] {
      Tok::Space(_) | Tok::Line(_) => {}
      Tok::Sym('{') => {
        // `struct S {`, `uniform B {`, or `struct {` open a body of fields.
        let body = prev_significant(tokens, i).is_some_and(|at| {
          matches!(&tokens[at], Tok::Ident(word) if word != "else" && word != "do")
        });
        // A `for` body shares the scope of its initializer.
        let loop_body = prev_significant(tokens, i)
          .filter(|at| matches!(tokens[*at], Tok::Sym(')')))
          .and_then(|close| matching_open(tokens, close))
          .and_then(|open| prev_significant(tokens, open))
          .is_some_and(
            |at| matches!(&tokens[at], Tok::Ident(word) if word == "for"),
          );
        let mut scope = std::mem::take(&mut parameters);
        if loop_body && let Some((parent, Some(_), _)) = scopes.last() {
          scope.extend(parent.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        scopes.push((scope, None, body));
        statement_start = true;
        declaration = None;
        expect_declarator = false;
        depth = 0;
      }
      Tok::Sym('}') => {
        while scopes.len() > 1 {
          if let Some((_, None, _)) = scopes.pop() {
            break;
          }
        }
        statement_start = true;
        declaration = None;
        expect_declarator = false;
        depth = 0;
      }
      Tok::Sym(';') => {
        if global {
          parameters.clear();
        }
        statement_start = true;
        declaration = None;
        expect_declarator = false;
      }
      Tok::Sym('(') => {
        depth += 1;
        // The initializer of a `for` is the first statement inside its
        // parens.
        statement_start = prev_significant(tokens, i).is_some_and(
          |at| matches!(&tokens[at], Tok::Ident(word) if word == "for"),
        );
        if parameter_list == Some(i)
          && let Some(close) = matching_close(tokens, i)
        {
          for (at, name, type_name) in parameter_names(&tokens[i + 1..close]) {
            next_id += 1;
            uses[i + 1 + at] = Some(Declared {
              type_name: type_name.clone(),
              local: true,
              id: next_id,
            });
            parameters.insert(name, (type_name, next_id));
          }
        }
      }
      Tok::Sym(')') => {
        depth -= 1;
        if declaration
          .as_ref()
          .is_some_and(|(level, _)| depth < *level)
        {
          declaration = None;
          expect_declarator = false;
        }
      }
      Tok::Sym(',') => {
        if declaration
          .as_ref()
          .is_some_and(|(level, _)| *level == depth)
        {
          expect_declarator = true;
        }
      }
      Tok::Ident(word) if word == "for" => {
        statement_start = false;
        if !global
          && let Some(open) = next_significant(tokens, i + 1)
          && matches!(tokens[open], Tok::Sym('('))
          && let Some(close) = matching_close(tokens, open)
          && let Some(body) = next_significant(tokens, close + 1)
        {
          let end = if matches!(tokens[body], Tok::Sym('{')) {
            matching_close(tokens, body)
          } else {
            (body..tokens.len()).find(|&at| matches!(tokens[at], Tok::Sym(';')))
          };
          scopes.push((
            HashMap::new(),
            Some(end.unwrap_or(tokens.len())),
            false,
          ));
        }
      }
      Tok::Ident(word)
        if statement_start
          && word == "layout"
          && let Some(open) = next_significant(tokens, i + 1)
          && matches!(tokens[open], Tok::Sym('('))
          && let Some(close) = matching_close(tokens, open) =>
      {
        skip_to = close + 1;
      }
      Tok::Ident(word) => {
        let qualifier = matches!(
          word.as_str(),
          "const"
            | "highp"
            | "mediump"
            | "lowp"
            | "precise"
            | "invariant"
            | "uniform"
            | "varying"
            | "attribute"
            | "in"
            | "out"
            | "inout"
            | "centroid"
            | "flat"
            | "smooth"
        );
        if statement_start && qualifier {
          continue;
        }
        // `float a` or the GLSL ES 3.00 form `float[2] a`.
        let declarator_at = next_significant(tokens, i + 1).and_then(|at| {
          if matches!(tokens[at], Tok::Sym('[')) {
            let close = matching_bracket(tokens, at)?;
            next_significant(tokens, close + 1)
          } else {
            Some(at)
          }
        });
        if statement_start
          && is_type(word)
          && declarator_at.is_some_and(|at| matches!(tokens[at], Tok::Ident(_)))
        {
          declaration = Some((depth, word.clone()));
          expect_declarator = true;
          statement_start = false;
          continue;
        }
        statement_start = false;
        if expect_declarator
          && let Some((level, type_name)) = &declaration
          && *level == depth
        {
          let type_name = type_name.clone();
          expect_declarator = false;
          if global
            && let Some(open) = next_significant(tokens, i + 1)
            && matches!(tokens[open], Tok::Sym('('))
          {
            functions.insert(word.clone(), type_name);
            parameter_list = Some(open);
            declaration = None;
            continue;
          }
          if fields {
            continue;
          }
          // A second declaration in one scope is an error naga reports.
          // It keeps the first declaration's identity, so both keep one name.
          // A function body starts with its parameters, and a `for` body
          // with its initializer, so those count as the same scope.
          let same_scope = scopes
            .last()
            .and_then(|(scope, _, _)| scope.get(word))
            .map(|(_, id)| *id);
          let id = same_scope.unwrap_or_else(|| {
            next_id += 1;
            next_id
          });
          uses[i] = Some(Declared {
            type_name: type_name.clone(),
            local: !global,
            id,
          });
          let end = declarator_end(tokens, i, depth).unwrap_or(tokens.len());
          activations.push((end, word.clone(), type_name, id));
          continue;
        }
        // A parameter is already resolved by its list.
        if prev_is_member(tokens, i) || uses[i].is_some() {
          continue;
        }
        if let Some((level, (type_name, id))) = scopes
          .iter()
          .enumerate()
          .rev()
          .find_map(|(level, (scope, _, _))| {
            scope.get(word).map(|found| (level, found))
          })
        {
          uses[i] = Some(Declared {
            type_name: type_name.clone(),
            local: level > 0,
            id: *id,
          });
        }
      }
      _ => statement_start = false,
    }
  }
  Declarations { uses, functions }
}

/// Renames each local variable and parameter whose name is declared more
/// than once in the shader, or names a uniform. Later rewrites recognize a
/// variable by name, so a name with one meaning per shader keeps them
/// correct across functions and nested scopes. Globals keep their names.
/// A word naga reads as a keyword or a type that the ESSL version allows as
/// an identifier. A word ESSL reserves is not listed.
fn desktop_keyword(word: &str, essl3: bool) -> bool {
  fn suffix_in(word: &str, prefix: &str, suffixes: &[&str]) -> bool {
    word
      .strip_prefix(prefix)
      .is_some_and(|rest| suffixes.contains(&rest))
  }
  const SIZES: &[&str] = &["2", "3", "4"];
  const MATRICES: &[&str] = &[
    "2", "3", "4", "2x2", "2x3", "2x4", "3x2", "3x3", "3x4", "4x2", "4x3",
    "4x4",
  ];
  const TEXTURES: &[&str] = &[
    "1D",
    "1DArray",
    "2D",
    "2DArray",
    "2DMS",
    "2DMSArray",
    "3D",
    "Cube",
    "CubeArray",
  ];
  const IMAGES: &[&str] = &["1D", "1DArray", "2D", "2DArray", "3D"];
  if matches!(
    word,
    "buffer" | "shared" | "sampler" | "samplerShadow" | "float16_t"
  ) || suffix_in(word, "dmat", MATRICES)
    || suffix_in(word, "f16vec", SIZES)
    || suffix_in(word, "f16mat", MATRICES)
  {
    return true;
  }
  let texture = ["texture", "itexture", "utexture"]
    .iter()
    .any(|prefix| suffix_in(word, prefix, TEXTURES));
  if essl3 {
    return texture;
  }
  // `texture2D` and `textureCube` are ESSL 1.00 built-in functions.
  (texture && word != "texture2D" && word != "textureCube")
    || ["image", "iimage", "uimage"]
      .iter()
      .any(|prefix| suffix_in(word, prefix, IMAGES))
    || matches!(
      word,
      "layout"
        | "noperspective"
        | "smooth"
        | "centroid"
        | "sample"
        | "restrict"
        | "readonly"
        | "writeonly"
        | "case"
        | "uint"
        | "sampler2DArray"
        | "sampler2DArrayShadow"
        | "samplerCubeShadow"
    )
    || suffix_in(word, "uvec", SIZES)
    || (word.starts_with("mat")
      && word.contains('x')
      && suffix_in(word, "mat", MATRICES))
    || ["isampler", "usampler"]
      .iter()
      .any(|prefix| suffix_in(word, prefix, &["2D", "3D", "Cube", "2DArray"]))
}

/// Renames a variable or function whose name is a [`desktop_keyword`] to
/// `yz_kw_<name>`. A uniform, an attribute, a varying, and a block keep
/// their names, because the program reports them. A struct and its fields
/// keep theirs, because the struct is written from its definition.
fn rename_desktop_keywords(
  tokens: &[Tok],
  plan: &Plan,
  essl3: bool,
) -> Vec<Tok> {
  let mut kept = HashSet::new();
  for name in plan
    .members
    .iter()
    .map(|member| member.name.as_str())
    .chain(plan.samplers.iter().map(|sampler| sampler.name.as_str()))
    .chain(plan.blocks.iter().flat_map(|block| {
      std::iter::once(block.name.as_str())
        .chain(block.instance.as_deref())
        .chain(block.members.iter().map(|member| member.name.as_str()))
    }))
  {
    let base = name.split(['.', '[']).next().unwrap_or(name);
    kept.insert(base.to_string());
  }
  for def in &plan.structs {
    kept.insert(def.name.clone());
    for field in struct_field_types(&def.source) {
      kept.insert(field.name);
    }
  }
  // A global declared with a storage qualifier is an interface name.
  let mut depth = 0i32;
  let mut statement = 0;
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => {
        depth -= 1;
        statement = index + 1;
      }
      Tok::Sym(';') if depth == 0 => {
        let qualified = tokens[statement..index].iter().any(|token| {
          matches!(
            token,
            Tok::Ident(word) if matches!(
              word.as_str(),
              "attribute" | "varying" | "in" | "out" | "uniform" | "buffer"
            )
          )
        });
        if qualified {
          for token in &tokens[statement..index] {
            if let Tok::Ident(word) = token
              && desktop_keyword(word, essl3)
            {
              kept.insert(word.clone());
            }
          }
        }
        statement = index + 1;
      }
      Tok::Line(_) => statement = index + 1,
      _ => {}
    }
  }
  if !tokens.iter().any(|token| {
    matches!(token, Tok::Ident(word) if desktop_keyword(word, essl3) && !kept.contains(word))
  }) {
    return tokens.to_vec();
  }
  let mut out = Vec::with_capacity(tokens.len());
  // The end of a GLSL ES 3.00 `layout(...)` list, whose words are
  // qualifiers. GLSL ES 1.00 has no `layout`.
  let mut layout_end = 0;
  for (index, token) in tokens.iter().enumerate() {
    if let Tok::Ident(word) = token
      && essl3
      && word == "layout"
      && let Some(open) = next_significant(tokens, index + 1)
      && matches!(tokens[open], Tok::Sym('('))
      && let Some(close) = matching_close(tokens, open)
    {
      layout_end = close;
    }
    if let Tok::Ident(word) = token
      && index > layout_end
      && desktop_keyword(word, essl3)
      && !kept.contains(word)
      && !prev_significant(tokens, index)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
      // A call of a texture name is a texture function or a user function
      // that the texture lowering renames.
      && !(word.contains("texture")
        && next_significant(tokens, index + 1)
          .is_some_and(|at| matches!(tokens[at], Tok::Sym('('))))
    {
      out.push(Tok::Ident(format!("yz_kw_{word}")));
      continue;
    }
    out.push(token.clone());
  }
  out
}

fn rename_shadowed_locals(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let declared = resolve_declarations(tokens, &plan.structs);
  let mut ids: HashMap<&str, HashSet<usize>> = HashMap::new();
  for (token, found) in tokens.iter().zip(&declared.uses) {
    if let (Tok::Ident(name), Some(found)) = (token, found) {
      ids.entry(name.as_str()).or_default().insert(found.id);
    }
  }
  let uniforms: HashSet<&str> = plan
    .members
    .iter()
    .map(|member| member.name.split(['.', '[']).next().unwrap_or(&member.name))
    .chain(plan.samplers.iter().map(|sampler| sampler.name.as_str()))
    .collect();
  tokens
    .iter()
    .zip(&declared.uses)
    .map(|(token, found)| match (token, found) {
      (Tok::Ident(name), Some(found))
        if found.local
          && (ids.get(name.as_str()).is_some_and(|ids| ids.len() > 1)
            || uniforms.contains(name.as_str())) =>
      {
        Tok::Ident(format!("yz_v{}_{name}", found.id))
      }
      _ => token.clone(),
    })
    .collect()
}

/// The `,` or `;` after a declarator, or the `)` that closes a `for`
/// initializer. Indices are absolute.
fn declarator_end(tokens: &[Tok], start: usize, depth: i32) -> Option<usize> {
  let mut level = depth;
  for (index, token) in tokens.iter().enumerate().skip(start + 1) {
    match token {
      Tok::Sym('(' | '[' | '{') => level += 1,
      Tok::Sym(')' | ']' | '}') => {
        if level == depth {
          return Some(index);
        }
        level -= 1;
      }
      Tok::Sym(',' | ';') if level == depth => return Some(index),
      _ => {}
    }
  }
  None
}

/// The name and type of each parameter in a parameter list, with the
/// index of the name in `params`. A parameter without a name is skipped.
fn parameter_names(params: &[Tok]) -> Vec<(usize, String, String)> {
  let mut names = Vec::new();
  let mut level = 0i32;
  let mut idents: Vec<(usize, String)> = Vec::new();
  let mut finish = |idents: &mut Vec<(usize, String)>| {
    if idents.len() >= 2 {
      let (at, name) = idents[idents.len() - 1].clone();
      let type_name = idents[idents.len() - 2].1.clone();
      names.push((at, name, type_name));
    }
    idents.clear();
  };
  for (index, token) in params.iter().enumerate() {
    match token {
      Tok::Sym('(' | '[') => level += 1,
      Tok::Sym(')' | ']') => level -= 1,
      Tok::Sym(',') if level == 0 => finish(&mut idents),
      Tok::Ident(word) if level == 0 => idents.push((index, word.clone())),
      _ => {}
    }
  }
  finish(&mut idents);
  names
}

fn uniform_names(
  plan: &Plan,
  wanted: impl Fn(&Member) -> bool,
) -> HashSet<String> {
  plan
    .members
    .iter()
    .filter(|member| wanted(member))
    .map(|member| member.name.clone())
    .collect()
}

/// One `vec4` slot per element. A use that does not already select a
/// component narrows back to the declared scalar or `vec2`. A use of the
/// whole array builds an array of the declared type from the elements.
fn rewrite_strided_arrays(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let local = local_shadows(
    tokens,
    &uniform_names(plan, |member| {
      member.array && std140_array_swizzle(member.ty).is_some()
    }),
    &plan.structs,
  );
  strided_range(tokens, 0, tokens.len(), plan, &local)
}

fn strided_range(
  tokens: &[Tok],
  start: usize,
  end: usize,
  plan: &Plan,
  local: &[bool],
) -> Vec<Tok> {
  let mut out = Vec::new();
  let mut i = start;
  while i < end {
    let Tok::Ident(name) = &tokens[i] else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    let found = plan.members.iter().find_map(|member| {
      if member.name == *name && member.array {
        std140_array_swizzle(member.ty).map(|swizzle| (member, swizzle))
      } else {
        None
      }
    });
    let Some((member, swizzle)) = found else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    if local[i]
      || prev_is_declaration(tokens, i)
      || prev_significant(tokens, i)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
    {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let indexed = next_significant(tokens, i + 1)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('[')));
    // A bool array is read through a comparison elsewhere.
    let bool_array = matches!(
      member.ty,
      TypeKind::Scalar(Scalar::Bool)
        | TypeKind::Vector {
          scalar: Scalar::Bool,
          ..
        }
    );
    if !indexed && !bool_array {
      out.push(Tok::Ident(member.type_name.clone()));
      out.push(Tok::Sym('['));
      out.push(Tok::Num(member.count.to_string()));
      out.push(Tok::Sym(']'));
      out.push(Tok::Sym('('));
      for element in 0..member.count {
        if element > 0 {
          out.push(Tok::Sym(','));
          out.push(Tok::Space(" ".to_string()));
        }
        out.push(Tok::Ident(name.clone()));
        out.push(Tok::Sym('['));
        out.push(Tok::Num(element.to_string()));
        out.push(Tok::Sym(']'));
        out.push(Tok::Sym('.'));
        out.push(Tok::Ident(swizzle.to_string()));
      }
      out.push(Tok::Sym(')'));
      i += 1;
      continue;
    }
    let Some(open) = next_significant(tokens, i + 1) else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    if !matches!(tokens[open], Tok::Sym('[')) {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let Some(close) = matching_bracket(tokens, open) else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    out.extend(tokens[i..open].iter().cloned());
    out.push(Tok::Sym('['));
    out.extend(strided_range(tokens, open + 1, close, plan, local));
    out.push(Tok::Sym(']'));
    let selects = next_significant(tokens, close + 1)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('.' | '[')));
    if !selects {
      out.push(Tok::Sym('.'));
      out.push(Tok::Ident(swizzle.to_string()));
    }
    i = close + 1;
  }
  out
}

fn wrap_not_zero(span: &[Tok]) -> Vec<Tok> {
  let mut out = vec![Tok::Sym('(')];
  out.extend(span.iter().cloned());
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Ident("!=".to_string()));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Num("0".to_string()));
  out.push(Tok::Sym(')'));
  out
}

fn not_equal_span(span: &[Tok], size: u8) -> Vec<Tok> {
  let ivec = match size {
    2 => "ivec2",
    3 => "ivec3",
    _ => "ivec4",
  };
  let mut out = vec![
    Tok::Sym('('),
    Tok::Ident("notEqual".to_string()),
    Tok::Sym('('),
  ];
  out.extend(span.iter().cloned());
  out.push(Tok::Sym(','));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Ident(ivec.to_string()));
  out.push(Tok::Sym('('));
  out.push(Tok::Num("0".to_string()));
  out.push(Tok::Sym(')'));
  out.push(Tok::Sym(')'));
  out.push(Tok::Sym(')'));
  out
}

fn not_equal_zero(name: &str, size: u8) -> Vec<Tok> {
  let ivec = match size {
    2 => "ivec2",
    3 => "ivec3",
    _ => "ivec4",
  };
  vec![
    Tok::Sym('('),
    Tok::Ident("notEqual".to_string()),
    Tok::Sym('('),
    Tok::Ident(name.to_string()),
    Tok::Sym(','),
    Tok::Space(" ".to_string()),
    Tok::Ident(ivec.to_string()),
    Tok::Sym('('),
    Tok::Num("0".to_string()),
    Tok::Sym(')'),
    Tok::Sym(')'),
    Tok::Sym(')'),
  ]
}

fn index_end(tokens: &[Tok], ident_at: usize) -> Option<usize> {
  let open = next_significant(tokens, ident_at + 1)?;
  if !matches!(tokens[open], Tok::Sym('[')) {
    return None;
  }
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(open) {
    match token {
      Tok::Sym('[') => depth += 1,
      Tok::Sym(']') => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

/// Reads `#version` and the shader extensions this runtime honors.
///
/// `enable` or `require` of `GL_OES_standard_derivatives`,
/// `GL_EXT_shader_texture_lod`, `GL_EXT_frag_depth`, or
/// `GL_EXT_draw_buffers` fails unless that extension is on. `require` of
/// any other name fails. `enable`, `warn`, and `disable` of that name are
/// ignored. A directive without a colon fails. A second `#version` fails.
/// `#version` has to be the first token. GLSL ES 1.00 may have a comment or
/// a blank line before it. `#version 300 es` must be on the first line.
/// Spaces and tabs on that line may precede it. Only `#version 100` is
/// accepted, plus `#version 300 es` on WebGL 2.
fn shader_language(
  source: &str,
  caps: ShaderCaps,
  webgl2: bool,
) -> Result<Language, String> {
  let tokens = tokenize(source)?;
  let mut language = Language {
    essl3: false,
    derivatives: false,
    derivative_macro: caps.derivatives,
    texture_lod: false,
    texture_lod_macro: caps.texture_lod,
    frag_depth: false,
    frag_depth_macro: caps.frag_depth,
    draw_buffers: caps.draw_buffers,
    draw_buffers_enabled: false,
    max_draw_buffers: caps.max_draw_buffers,
  };
  let mut versions = 0u32;
  let mut seen_code = false;
  // A newline or a comment before the directive. `#version 300 es` is
  // processed before comments, and it is only legal on the first line.
  let mut broke_first_line = false;
  for token in &tokens {
    if let Tok::Space(text) = token {
      if versions == 0 && text.contains(['\n', '\r', '/']) {
        broke_first_line = true;
      }
      continue;
    }
    let Tok::Line(text) = token else {
      seen_code = true;
      continue;
    };
    match directive_name(text) {
      Some("version") => {
        if versions > 0 {
          return Err("a shader has more than one #version".to_string());
        }
        let version = version_directive(text)?;
        if seen_code || (broke_first_line && version == 300) {
          return Err("#version is not the first token".to_string());
        }
        versions += 1;
        if version == 300 {
          if !webgl2 {
            return Err("#version 300 es requires WebGL 2".to_string());
          }
          language.essl3 = true;
        }
      }
      Some("extension") => {
        seen_code = true;
        apply_extension(text, caps, &mut language)?;
      }
      _ => seen_code = true,
    }
  }
  Ok(language)
}

/// 100, or 300 when the profile is `es`. Any other `#version` fails.
fn version_directive(line: &str) -> Result<u32, String> {
  let words = directive_words(line)?;
  let mut words = words.iter().map(String::as_str);
  if words.next() != Some("version") {
    return Err("#version must be 100 or 300 es".to_string());
  }
  let number = words.next();
  let profile = words.next();
  if words.next().is_some() {
    return Err("#version must be 100 or 300 es".to_string());
  }
  match (number, profile) {
    (Some("100"), None) => Ok(100),
    (Some("300"), Some("es")) => Ok(300),
    _ => Err("#version must be 100 or 300 es".to_string()),
  }
}

/// Words of one directive after comments are removed. `//` ends the line.
/// A block comment separates words and does not hide a later word.
fn directive_words(line: &str) -> Result<Vec<String>, String> {
  let rest = line.trim().strip_prefix('#').unwrap_or("").trim_start();
  let chars: Vec<char> = rest.chars().collect();
  let mut text = String::new();
  let mut index = 0;
  while index < chars.len() {
    if chars[index] == '/' && chars.get(index + 1) == Some(&'/') {
      break;
    }
    if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
      index += 2;
      let mut closed = false;
      while index + 1 < chars.len() {
        if chars[index] == '*' && chars[index + 1] == '/' {
          index += 2;
          closed = true;
          break;
        }
        index += 1;
      }
      if !closed {
        return Err("unterminated block comment".to_string());
      }
      text.push(' ');
      continue;
    }
    text.push(chars[index]);
    index += 1;
  }
  Ok(text.split_whitespace().map(str::to_string).collect())
}

/// The GLSL ES version a shader declared, or 100 when it declared none.
fn glsl_version(tokens: &[Tok]) -> u32 {
  tokens
    .iter()
    .find_map(|token| {
      let Tok::Line(text) = token else {
        return None;
      };
      if directive_name(text) != Some("version") {
        return None;
      }
      version_directive(text).ok()
    })
    .unwrap_or(100)
}

fn apply_extension(
  line: &str,
  caps: ShaderCaps,
  language: &mut Language,
) -> Result<(), String> {
  let Some(rest) = line.trim().strip_prefix('#') else {
    return Ok(());
  };
  let Some(rest) = rest.trim_start().strip_prefix("extension") else {
    return Ok(());
  };
  // A colon inside a `//` comment is not the behavior separator.
  let rest = match rest.find("//") {
    Some(at) => &rest[..at],
    None => rest,
  };
  let Some((name, behavior)) = rest.trim_start().split_once(':') else {
    return Err("invalid #extension".to_string());
  };
  let name = name.trim();
  let Some(behavior) = behavior.split_whitespace().next() else {
    return Err("invalid #extension".to_string());
  };
  if name.is_empty() {
    return Err("invalid #extension".to_string());
  }
  if !matches!(behavior, "enable" | "require" | "warn" | "disable") {
    return Err(format!("invalid #extension behavior {behavior}"));
  }
  let known = matches!(
    name,
    "all"
      | "GL_OES_standard_derivatives"
      | "GL_EXT_shader_texture_lod"
      | "GL_EXT_frag_depth"
      | "GL_EXT_draw_buffers"
  );
  // `require` promises the extension. `enable` only warns in GLSL ES, and
  // shaders use it for names this runtime does not implement.
  if !known {
    if behavior == "require" {
      return Err(format!("{name} is not supported"));
    }
    return Ok(());
  }
  if name == "all" {
    if matches!(behavior, "enable" | "require") {
      return Err("#extension all cannot be enabled".to_string());
    }
    if behavior == "disable" {
      language.derivatives = false;
      language.texture_lod = false;
      language.frag_depth = false;
      language.draw_buffers_enabled = false;
    }
    return Ok(());
  }
  if behavior == "warn" {
    return Ok(());
  }
  if behavior == "disable" {
    match name {
      "GL_OES_standard_derivatives" => language.derivatives = false,
      "GL_EXT_shader_texture_lod" => language.texture_lod = false,
      "GL_EXT_frag_depth" => language.frag_depth = false,
      "GL_EXT_draw_buffers" => language.draw_buffers_enabled = false,
      _ => {}
    }
    return Ok(());
  }
  let enabled = match name {
    "GL_OES_standard_derivatives" => caps.derivatives,
    "GL_EXT_shader_texture_lod" => caps.texture_lod,
    "GL_EXT_frag_depth" => caps.frag_depth,
    "GL_EXT_draw_buffers" => caps.draw_buffers,
    _ => false,
  };
  if !enabled {
    return Err(format!("{name} is not enabled"));
  }
  match name {
    "GL_OES_standard_derivatives" => language.derivatives = true,
    "GL_EXT_shader_texture_lod" => language.texture_lod = true,
    "GL_EXT_frag_depth" => language.frag_depth = true,
    "GL_EXT_draw_buffers" => language.draw_buffers_enabled = true,
    _ => {}
  }
  Ok(())
}

fn layout_binding_at_end(tokens: &[Tok]) -> Option<u32> {
  let close = prev_significant(tokens, tokens.len())?;
  if !matches!(tokens[close], Tok::Sym(')')) {
    return None;
  }
  let open = matching_open(tokens, close)?;
  let layout = prev_significant(tokens, open)?;
  if !matches!(&tokens[layout], Tok::Ident(name) if name == "layout") {
    return None;
  }
  binding_or_location(&tokens[open + 1..close], "binding")
}

/// `Some(true)` for `row_major` and `Some(false)` for `column_major` in a
/// layout qualifier's list. The last one wins.
fn layout_major(tokens: &[Tok]) -> Option<bool> {
  tokens.iter().rev().find_map(|token| match token {
    Tok::Ident(word) if word == "row_major" => Some(true),
    Tok::Ident(word) if word == "column_major" => Some(false),
    _ => None,
  })
}

/// The matrix layout named by a `layout(...)` that ends `tokens`.
fn layout_major_at_end(tokens: &[Tok]) -> Option<bool> {
  let start = layout_start_at_end(tokens)?;
  let open = next_significant(tokens, start + 1)?;
  let close = matching_close(tokens, open)?;
  layout_major(&tokens[open + 1..close])
}

fn layout_start_at_end(tokens: &[Tok]) -> Option<usize> {
  let close = prev_significant(tokens, tokens.len())?;
  if !matches!(tokens[close], Tok::Sym(')')) {
    return None;
  }
  let open = matching_open(tokens, close)?;
  let layout = prev_significant(tokens, open)?;
  if matches!(&tokens[layout], Tok::Ident(name) if name == "layout") {
    Some(layout)
  } else {
    None
  }
}

fn binding_or_location(tokens: &[Tok], key: &str) -> Option<u32> {
  let mut i = 0;
  while i < tokens.len() {
    if matches!(&tokens[i], Tok::Ident(name) if name == key) {
      let eq = next_significant(tokens, i + 1)?;
      if !matches!(tokens[eq], Tok::Sym('=')) {
        return None;
      }
      let number = next_significant(tokens, eq + 1)?;
      let Tok::Num(text) = &tokens[number] else {
        return None;
      };
      return text.parse().ok();
    }
    i += 1;
  }
  None
}

fn matching_open(tokens: &[Tok], close: usize) -> Option<usize> {
  let mut depth = 1i32;
  let mut j = close;
  while j > 0 && depth > 0 {
    j -= 1;
    match &tokens[j] {
      Tok::Sym(')') => depth += 1,
      Tok::Sym('(') => depth -= 1,
      _ => {}
    }
  }
  (depth == 0).then_some(j)
}

fn matching_close(tokens: &[Tok], open: usize) -> Option<usize> {
  let open_sym = match tokens.get(open) {
    Some(Tok::Sym(sym)) => *sym,
    _ => return None,
  };
  let close_sym = match open_sym {
    '(' => ')',
    '{' => '}',
    _ => return None,
  };
  let mut depth = 1i32;
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym(sym) if *sym == open_sym => depth += 1,
      Tok::Sym(sym) if *sym == close_sym => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

/// Desktop GLSL converts an integer literal to a float and allows an
/// initializer on `attribute` and `varying`. GLSL ES 1.00 does neither.
/// Desktop GLSL accepts a non-constant `const` initializer, an `int` where
/// GLSL ES 1.00 wants a `float`, and a vector constructor argument that is
/// never consumed. Extra components in the argument that fills the vector
/// are discarded. One scalar argument fills every component. A built-in
/// constructor may convert its arguments. An operator, a comparison, an
/// assignment, a user-function argument, and a struct constructor may not.
fn reject_essl_values(
  tokens: &[Tok],
  essl3: bool,
  macros: &HashMap<String, MacroDef>,
  plan: &Plan,
) -> Result<(), String> {
  let structs = &plan.structs;
  let mut macros = macros.clone();
  let mut conds = Vec::new();
  let mut scopes = vec![HashMap::<String, Bound>::new()];
  if essl3 {
    // Loose uniforms are already gone from the token stream. A global
    // initializer still cannot read one.
    for member in &plan.members {
      let root = member.name.split(['.', '[']).next().unwrap_or(&member.name);
      scopes[0].insert(
        root.to_string(),
        Bound {
          shape: None,
          constant: false,
          function: false,
          params: Vec::new(),
          overloaded: false,
        },
      );
    }
  }
  let mut struct_fields = HashMap::<String, Vec<Option<ExprShape>>>::new();
  if !essl3 {
    for def in structs {
      let Ok(parsed) = tokenize(&def.source) else {
        continue;
      };
      let Some(kw) = parsed.iter().position(
        |token| matches!(token, Tok::Ident(name) if name == "struct"),
      ) else {
        continue;
      };
      if let Some((name, shapes)) = struct_field_list(&parsed, kw) {
        struct_fields.insert(name, shapes);
      }
    }
  }
  let struct_names: HashSet<String> =
    structs.iter().map(|def| def.name.clone()).collect();
  let mut loops = Vec::new();
  let mut paren = 0i32;
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      index += 1;
      continue;
    }
    if !cond_live(&conds) {
      index += 1;
      continue;
    }
    track_scope(tokens, index, &mut scopes, &mut loops, &struct_names, essl3)?;
    let qualified = previous_qualifier(tokens, index);
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') if paren > 0 => paren -= 1,
      Tok::Sym('+' | '-' | '*' | '/')
        if !essl3
          && follows_expression(tokens, index)
          && !doubled_symbol(tokens, index) =>
      {
        reject_mixed_operands(tokens, index, &scopes)?;
      }
      Tok::Sym('<' | '>') if !essl3 && follows_expression(tokens, index) => {
        let compared = next_significant(tokens, index + 1)
          .is_some_and(|at| matches!(tokens[at], Tok::Sym('=')));
        if !compared {
          reject_mixed_operands(tokens, index, &scopes)?;
        }
      }
      Tok::Sym('=') if !essl3 => {
        reject_equal_or_assign(tokens, index, &scopes)?;
      }
      Tok::Sym('?') if !essl3 => {
        reject_mixed_ternary(tokens, index, &scopes)?;
      }
      Tok::Ident(name) if name == "struct" && !essl3 => {
        if let Some((struct_name, shapes)) = struct_field_list(tokens, index) {
          struct_fields.insert(struct_name, shapes);
        }
      }
      Tok::Ident(_) if !qualified => {
        let declared = paren == 0
          && note_declaration(
            tokens,
            index,
            &mut scopes,
            true,
            essl3,
            &struct_names,
          )?;
        if !declared && !essl3 {
          reject_converted_call(tokens, index, &scopes, &struct_fields)?;
        }
        if !declared {
          reject_long_constructor(tokens, index, &scopes)?;
        }
      }
      _ => {}
    }
    index += 1;
  }
  Ok(())
}

fn previous_qualifier(tokens: &[Tok], index: usize) -> bool {
  prev_significant(tokens, index).is_some_and(
    |at| matches!(&tokens[at], Tok::Ident(name) if is_decl_qualifier(name)),
  )
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ExprShape {
  scalar: Scalar,
  size: u8,
}

struct Bound {
  shape: Option<ExprShape>,
  constant: bool,
  function: bool,
  /// Parameter shapes of a user function. Empty for a variable and for an
  /// overloaded function, whose call is not checked.
  params: Vec<Option<ExprShape>>,
  overloaded: bool,
}

fn shape_of(kind: TypeKind) -> Option<ExprShape> {
  match kind {
    TypeKind::Scalar(scalar) => Some(ExprShape { scalar, size: 1 }),
    TypeKind::Vector { scalar, size } => Some(ExprShape { scalar, size }),
    TypeKind::Matrix { .. } | TypeKind::Sampler(_) | TypeKind::Struct => None,
  }
}

fn vector_width(name: &str) -> Option<u8> {
  match name {
    "vec2" | "ivec2" | "uvec2" | "bvec2" => Some(2),
    "vec3" | "ivec3" | "uvec3" | "bvec3" => Some(3),
    "vec4" | "ivec4" | "uvec4" | "bvec4" => Some(4),
    _ => None,
  }
}

fn lookup_bound<'a>(
  scopes: &'a [HashMap<String, Bound>],
  name: &str,
) -> Option<&'a Bound> {
  scopes.iter().rev().find_map(|scope| scope.get(name))
}

/// Opens and closes scopes for the token at `index`. A function body starts
/// with its parameters, and a `for` initializer stays in scope until the
/// loop ends. `loops` holds the scope count and last token of each `for`.
fn track_scope(
  tokens: &[Tok],
  index: usize,
  scopes: &mut Vec<HashMap<String, Bound>>,
  loops: &mut Vec<(usize, usize)>,
  structs: &HashSet<String>,
  essl3: bool,
) -> Result<(), String> {
  while let Some(&(count, end)) = loops.last()
    && index > end
  {
    scopes.truncate(count.saturating_sub(1).max(1));
    loops.pop();
  }
  match &tokens[index] {
    Tok::Sym('{') => {
      let mut scope = HashMap::new();
      if scopes.len() == 1
        && let Some(close) = prev_significant(tokens, index)
        && matches!(tokens[close], Tok::Sym(')'))
        && let Some(open) = matching_open(tokens, close)
      {
        let params = &tokens[open + 1..close];
        for (at, name, type_name) in parameter_names(params) {
          let array = next_significant(params, at + 1)
            .is_some_and(|next| matches!(params[next], Tok::Sym('[')));
          let shape = if array {
            None
          } else {
            classify_type(&type_name).and_then(shape_of)
          };
          scope.insert(
            name,
            Bound {
              shape,
              constant: false,
              function: false,
              params: Vec::new(),
              overloaded: false,
            },
          );
        }
      }
      scopes.push(scope);
    }
    Tok::Sym('}') if scopes.len() > 1 => {
      scopes.pop();
    }
    Tok::Ident(word) if word == "for" => {
      if let Some(open) = next_significant(tokens, index + 1)
        && matches!(tokens[open], Tok::Sym('('))
        && let Some(close) = matching_close(tokens, open)
        && let Some(body) = next_significant(tokens, close + 1)
      {
        let end = if matches!(tokens[body], Tok::Sym('{')) {
          matching_close(tokens, body)
        } else {
          (body..tokens.len()).find(|&at| matches!(tokens[at], Tok::Sym(';')))
        }
        .unwrap_or(tokens.len());
        scopes.push(HashMap::new());
        loops.push((scopes.len(), end));
        note_declaration(tokens, open + 1, scopes, false, essl3, structs)?;
      }
    }
    _ => {}
  }
  Ok(())
}

/// `essl3` makes a global initializer without a storage qualifier a
/// constant expression, as GLSL ES 3.00 requires.
fn note_declaration(
  tokens: &[Tok],
  index: usize,
  scopes: &mut [HashMap<String, Bound>],
  check_const: bool,
  essl3: bool,
  structs: &HashSet<String>,
) -> Result<bool, String> {
  let mut at = index;
  let mut constant = false;
  let mut storage = false;
  let mut guard = 0u8;
  let (type_at, shape) = loop {
    guard += 1;
    if guard > 8 {
      return Ok(false);
    }
    let Some(token_at) = next_significant(tokens, at) else {
      return Ok(false);
    };
    let Tok::Ident(word) = &tokens[token_at] else {
      return Ok(false);
    };
    if is_decl_qualifier(word) {
      constant |= word == "const";
      storage |= matches!(
        word.as_str(),
        "in" | "out" | "inout" | "uniform" | "attribute" | "varying"
      );
      at = token_at + 1;
      continue;
    }
    if word == "void" {
      return note_function(tokens, token_at, scopes);
    }
    if classify_type(word).is_none() && !structs.contains(word) {
      return Ok(false);
    }
    break (token_at, classify_type(word).and_then(shape_of));
  };
  let Some(name_at) = next_significant(tokens, type_at + 1) else {
    return Ok(false);
  };
  let Tok::Ident(_) = &tokens[name_at] else {
    return Ok(false);
  };
  let Some(after) = next_significant(tokens, name_at + 1) else {
    return Ok(false);
  };
  if matches!(tokens[after], Tok::Sym('(')) {
    return note_function(tokens, type_at, scopes);
  }
  if !matches!(tokens[after], Tok::Sym('=' | ',' | ';' | ')' | '[')) {
    return Ok(false);
  }
  let check = if !check_const {
    None
  } else if constant {
    Some("a const")
  } else if essl3 && !storage && scopes.len() == 1 {
    Some("a global initializer")
  } else {
    None
  };
  record_variables(tokens, name_at, shape, constant, scopes, check)?;
  Ok(true)
}

fn note_function(
  tokens: &[Tok],
  type_at: usize,
  scopes: &mut [HashMap<String, Bound>],
) -> Result<bool, String> {
  if scopes.len() != 1 {
    return Ok(false);
  }
  let Some(name_at) = next_significant(tokens, type_at + 1) else {
    return Ok(false);
  };
  let Tok::Ident(name) = &tokens[name_at] else {
    return Ok(false);
  };
  let Some(after) = next_significant(tokens, name_at + 1) else {
    return Ok(false);
  };
  if !matches!(tokens[after], Tok::Sym('(')) {
    return Ok(false);
  }
  let name = name.clone();
  let mut params = parameter_shapes(tokens, after);
  if let Some(global) = scopes.first_mut() {
    // A second signature makes the call ambiguous here. naga resolves it.
    let overloaded = global.get(&name).is_some_and(|bound| {
      bound.function && (bound.overloaded || bound.params != params)
    });
    if overloaded {
      params = Vec::new();
    }
    global.insert(
      name,
      Bound {
        shape: None,
        constant: false,
        function: true,
        params,
        overloaded,
      },
    );
  }
  Ok(true)
}

fn record_variables(
  tokens: &[Tok],
  mut name_at: usize,
  shape: Option<ExprShape>,
  constant: bool,
  scopes: &mut [HashMap<String, Bound>],
  check_const: Option<&str>,
) -> Result<(), String> {
  loop {
    let Some(Tok::Ident(name)) = tokens.get(name_at) else {
      return Ok(());
    };
    let name = name.clone();
    let Some(mut cursor) = next_significant(tokens, name_at + 1) else {
      insert_variable(scopes, name, shape, constant);
      return Ok(());
    };
    let mut stored = shape;
    if matches!(tokens[cursor], Tok::Sym('[')) {
      stored = None;
      let mut depth = 0i32;
      while cursor < tokens.len() {
        match &tokens[cursor] {
          Tok::Sym('[') => depth += 1,
          Tok::Sym(']') => {
            depth -= 1;
            if depth == 0 {
              cursor += 1;
              break;
            }
          }
          _ => {}
        }
        cursor += 1;
      }
      if let Some(next) = next_significant(tokens, cursor) {
        cursor = next;
      }
    }
    if matches!(tokens.get(cursor), Some(Tok::Sym('='))) {
      let init = cursor + 1;
      if let Some(subject) = check_const {
        reject_const_initializer(tokens, init, scopes, subject)?;
      }
      insert_variable(scopes, name, stored, constant);
      let end = skip_const_initializer(tokens, init);
      if let Some(next) = continue_declarator(tokens, end) {
        name_at = next;
        continue;
      }
      return Ok(());
    }
    insert_variable(scopes, name, stored, constant);
    if let Some(next) = continue_declarator(tokens, cursor) {
      name_at = next;
      continue;
    }
    return Ok(());
  }
}

fn continue_declarator(tokens: &[Tok], cursor: usize) -> Option<usize> {
  if !matches!(tokens.get(cursor), Some(Tok::Sym(','))) {
    return None;
  }
  let next = next_significant(tokens, cursor + 1)?;
  let Tok::Ident(word) = &tokens[next] else {
    return None;
  };
  if classify_type(word).is_some() || is_decl_qualifier(word) || word == "void"
  {
    return None;
  }
  Some(next)
}

fn insert_variable(
  scopes: &mut [HashMap<String, Bound>],
  name: String,
  shape: Option<ExprShape>,
  constant: bool,
) {
  if let Some(scope) = scopes.last_mut() {
    scope.insert(
      name,
      Bound {
        shape,
        constant,
        function: false,
        params: Vec::new(),
        overloaded: false,
      },
    );
  }
}

fn reject_const_initializer(
  tokens: &[Tok],
  start: usize,
  scopes: &[HashMap<String, Bound>],
  subject: &str,
) -> Result<(), String> {
  let mut depth = 0i32;
  let mut index = start;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      Tok::Sym(',' | ';') if depth == 0 => return Ok(()),
      Tok::Ident(name) => {
        let swizzle = prev_significant(tokens, index)
          .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')));
        if !swizzle && let Some(bound) = lookup_bound(scopes, name) {
          let call = next_significant(tokens, index + 1)
            .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')));
          if bound.function && call {
            return Err(format!("{subject} cannot call a user function"));
          }
          if !bound.function && !bound.constant {
            return Err(format!("{subject} cannot use a non-constant value"));
          }
        }
      }
      _ => {}
    }
    index += 1;
  }
  Ok(())
}

fn value_shape(name: &str) -> Option<ExprShape> {
  match classify_type(name)? {
    TypeKind::Scalar(scalar) => Some(ExprShape { scalar, size: 1 }),
    TypeKind::Vector { scalar, size } => Some(ExprShape { scalar, size }),
    TypeKind::Matrix { .. } => Some(ExprShape {
      scalar: Scalar::Float,
      size: 0,
    }),
    TypeKind::Sampler(_) | TypeKind::Struct => None,
  }
}

fn literal_shape(text: &str) -> ExprShape {
  number_shape(text)
}

/// `0xE` is an integer. Only a decimal literal has an exponent.
fn is_float_literal(text: &str) -> bool {
  !text.starts_with("0x")
    && !text.starts_with("0X")
    && text.contains(['.', 'e', 'E'])
}

fn is_precision_word(name: &str) -> bool {
  matches!(name, "highp" | "mediump" | "lowp" | "precision")
}

fn expression_continues(tokens: &[Tok], at: usize) -> bool {
  matches!(
    tokens.get(at),
    Some(Tok::Sym(
      '+'
        | '-'
        | '*'
        | '/'
        | '='
        | '<'
        | '>'
        | '!'
        | '?'
        | ':'
        | '&'
        | '|'
        | '^'
        | '.'
    ))
  )
}

/// A constructor, a literal, a variable, or a unary plus or minus of one of
/// those. `size` 0 is a matrix. The second value is the token after it.
fn primary_shape(
  tokens: &[Tok],
  index: usize,
  scopes: &[HashMap<String, Bound>],
) -> Option<(ExprShape, usize)> {
  match &tokens[index] {
    Tok::Sym('+' | '-') if !follows_expression(tokens, index) => {
      let next = next_significant(tokens, index + 1)?;
      primary_shape(tokens, next, scopes)
    }
    Tok::Num(text) => Some((literal_shape(text), index + 1)),
    Tok::Sym('(') => {
      let close = matching_close(tokens, index)?;
      let inner = next_significant(tokens, index + 1)?;
      if inner >= close {
        return None;
      }
      let (shape, after) = primary_shape(tokens, inner, scopes)?;
      let next = next_significant(tokens, after)?;
      if next != close {
        return None;
      }
      Some((shape, close + 1))
    }
    Tok::Ident(name) => {
      if prev_significant(tokens, index)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
      {
        return None;
      }
      if let Some(open) = next_significant(tokens, index + 1)
        && matches!(tokens.get(open), Some(Tok::Sym('(')))
      {
        let shape = value_shape(name)?;
        let close = matching_close(tokens, open)?;
        return Some((shape, close + 1));
      }
      let bound = lookup_bound(scopes, name)?;
      if bound.function {
        return None;
      }
      Some((bound.shape?, index + 1))
    }
    _ => None,
  }
}

fn shape_ending_at(
  tokens: &[Tok],
  end: usize,
  scopes: &[HashMap<String, Bound>],
) -> Option<ExprShape> {
  match &tokens[end] {
    Tok::Num(text) => Some(literal_shape(text)),
    Tok::Ident(name) => {
      if prev_significant(tokens, end)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
      {
        return None;
      }
      let bound = lookup_bound(scopes, name)?;
      if bound.function {
        return None;
      }
      bound.shape
    }
    Tok::Sym(')') => {
      let open = matching_open(tokens, end)?;
      if let Some(name_at) = prev_significant(tokens, open)
        && let Tok::Ident(name) = &tokens[name_at]
        && let Some(shape) = value_shape(name)
      {
        return Some(shape);
      }
      let inner = next_significant(tokens, open + 1)?;
      if inner >= end {
        return None;
      }
      let (shape, after) = primary_shape(tokens, inner, scopes)?;
      let next = next_significant(tokens, after)?;
      (next == end).then_some(shape)
    }
    _ => None,
  }
}

fn reject_scalar_pair(
  tokens: &[Tok],
  left_at: usize,
  right_at: usize,
  scopes: &[HashMap<String, Bound>],
) -> Result<(), String> {
  let Some(left) = shape_ending_at(tokens, left_at, scopes) else {
    return Ok(());
  };
  let Some((right, _)) = primary_shape(tokens, right_at, scopes) else {
    return Ok(());
  };
  if left.scalar != right.scalar {
    return Err("no implicit conversion".to_string());
  }
  Ok(())
}

fn reject_mixed_operands(
  tokens: &[Tok],
  op_at: usize,
  scopes: &[HashMap<String, Bound>],
) -> Result<(), String> {
  let Some(left_at) = prev_significant(tokens, op_at) else {
    return Ok(());
  };
  let Some(right_at) = next_significant(tokens, op_at + 1) else {
    return Ok(());
  };
  reject_scalar_pair(tokens, left_at, right_at, scopes)
}

fn reject_equal_or_assign(
  tokens: &[Tok],
  eq_at: usize,
  scopes: &[HashMap<String, Bound>],
) -> Result<(), String> {
  let Some(prev) = prev_significant(tokens, eq_at) else {
    return Ok(());
  };
  if matches!(tokens[prev], Tok::Sym('=' | '!' | '<' | '>')) {
    let Some(left_at) = prev_significant(tokens, prev) else {
      return Ok(());
    };
    let Some(right_at) = next_significant(tokens, eq_at + 1) else {
      return Ok(());
    };
    return reject_scalar_pair(tokens, left_at, right_at, scopes);
  }
  let Tok::Ident(name) = &tokens[prev] else {
    return Ok(());
  };
  if prev_is_member(tokens, prev) {
    return Ok(());
  }
  let Some(bound) = lookup_bound(scopes, name) else {
    return Ok(());
  };
  if bound.function {
    return Ok(());
  }
  let Some(expected) = bound.shape else {
    return Ok(());
  };
  let Some(right_at) = next_significant(tokens, eq_at + 1) else {
    return Ok(());
  };
  let Some((got, end)) = primary_shape(tokens, right_at, scopes) else {
    return Ok(());
  };
  if next_significant(tokens, end)
    .is_some_and(|at| expression_continues(tokens, at))
  {
    return Ok(());
  }
  // `float f = 1` and `float f = -1` already fail with their own error.
  if expected.scalar == Scalar::Float
    && expected.size == 1
    && got.scalar == Scalar::Int
    && got.size == 1
    && bare_int_literal(tokens, right_at)
  {
    return Ok(());
  }
  if expected != got {
    return Err("no implicit conversion".to_string());
  }
  Ok(())
}

fn bare_int_literal(tokens: &[Tok], index: usize) -> bool {
  let mut at = index;
  if matches!(tokens.get(at), Some(Tok::Sym('+' | '-')))
    && !follows_expression(tokens, at)
  {
    let Some(next) = next_significant(tokens, at + 1) else {
      return false;
    };
    at = next;
  }
  let Tok::Num(text) = &tokens[at] else {
    return false;
  };
  is_decimal_int(text)
}

fn reject_mixed_ternary(
  tokens: &[Tok],
  question: usize,
  scopes: &[HashMap<String, Bound>],
) -> Result<(), String> {
  let Some(then_at) = next_significant(tokens, question + 1) else {
    return Ok(());
  };
  let Some((then_ty, then_end)) = primary_shape(tokens, then_at, scopes) else {
    return Ok(());
  };
  let Some(colon) = next_significant(tokens, then_end) else {
    return Ok(());
  };
  if !matches!(tokens[colon], Tok::Sym(':')) {
    return Ok(());
  }
  let Some(else_at) = next_significant(tokens, colon + 1) else {
    return Ok(());
  };
  let Some((else_ty, _)) = primary_shape(tokens, else_at, scopes) else {
    return Ok(());
  };
  if then_ty != else_ty {
    return Err("ternary branches have different types".to_string());
  }
  Ok(())
}

fn parameter_shapes(tokens: &[Tok], open: usize) -> Vec<Option<ExprShape>> {
  let Some(close) = matching_close(tokens, open) else {
    return Vec::new();
  };
  let mut shapes = Vec::new();
  let mut index = open + 1;
  while index < close {
    let Some(at) = next_significant(tokens, index) else {
      break;
    };
    if at >= close {
      break;
    }
    let Tok::Ident(word) = &tokens[at] else {
      index = at + 1;
      continue;
    };
    if is_decl_qualifier(word) || is_precision_word(word) {
      index = at + 1;
      continue;
    }
    if let Some(shape) = value_shape(word) {
      let array = param_is_array(tokens, at, close);
      shapes.push((!array).then_some(shape));
      index = skip_param(tokens, at, close);
      continue;
    }
    shapes.push(None);
    index = skip_param(tokens, at, close);
  }
  shapes
}

fn param_is_array(tokens: &[Tok], from: usize, close: usize) -> bool {
  let mut index = from;
  let mut depth = 0i32;
  while index < close {
    match &tokens[index] {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') if depth > 0 => depth -= 1,
      Tok::Sym('[') if depth == 0 => return true,
      Tok::Sym(',') if depth == 0 => return false,
      _ => {}
    }
    index += 1;
  }
  false
}

fn next_field(tokens: &[Tok], from: usize, close: usize) -> usize {
  let mut index = from;
  let mut depth = 0i32;
  while index < close {
    match &tokens[index] {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      Tok::Sym(';') if depth == 0 => return index + 1,
      _ => {}
    }
    index += 1;
  }
  close
}

fn skip_param(tokens: &[Tok], from: usize, close: usize) -> usize {
  let mut index = from;
  let mut depth = 0i32;
  while index < close {
    match &tokens[index] {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      Tok::Sym(',') if depth == 0 => return index + 1,
      _ => {}
    }
    index += 1;
  }
  close
}

fn struct_field_list(
  tokens: &[Tok],
  struct_kw: usize,
) -> Option<(String, Vec<Option<ExprShape>>)> {
  let name_at = next_significant(tokens, struct_kw + 1)?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  let open = next_significant(tokens, name_at + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('{'))) {
    return None;
  }
  let close = matching_close(tokens, open)?;
  let mut shapes = Vec::new();
  let mut index = open + 1;
  while index < close {
    let Some(at) = next_significant(tokens, index) else {
      break;
    };
    if at >= close {
      break;
    }
    let Tok::Ident(word) = &tokens[at] else {
      index = at + 1;
      continue;
    };
    if is_decl_qualifier(word) || is_precision_word(word) {
      index = at + 1;
      continue;
    }
    // One shape per declarator. A struct or array field has no shape.
    let end = next_field(tokens, at, close);
    let mut depth = 0i32;
    let mut array = false;
    let mut push = |array: bool| {
      shapes.push(if array { None } else { value_shape(word) });
    };
    for token in &tokens[at + 1..end] {
      match token {
        Tok::Sym('(' | '[') => {
          depth += 1;
          array = true;
        }
        Tok::Sym(')' | ']') => depth -= 1,
        Tok::Sym(',') if depth == 0 => {
          push(array);
          array = false;
        }
        _ => {}
      }
    }
    push(array);
    index = end;
  }
  Some((name.clone(), shapes))
}

fn reject_converted_call(
  tokens: &[Tok],
  index: usize,
  scopes: &[HashMap<String, Bound>],
  structs: &HashMap<String, Vec<Option<ExprShape>>>,
) -> Result<(), String> {
  let Tok::Ident(name) = &tokens[index] else {
    return Ok(());
  };
  if prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
  {
    return Ok(());
  }
  let Some(open) = next_significant(tokens, index + 1) else {
    return Ok(());
  };
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return Ok(());
  }
  if classify_type(name).is_some() {
    return Ok(());
  }
  let expected = if let Some(fields) = structs.get(name) {
    fields.clone()
  } else if let Some(bound) = lookup_bound(scopes, name)
    && bound.function
  {
    bound.params.clone()
  } else {
    return Ok(());
  };
  let Some(close) = matching_close(tokens, open) else {
    return Ok(());
  };
  for (want, got) in expected
    .iter()
    .zip(argument_shapes(tokens, open, close, scopes))
  {
    if let (Some(want), Some(got)) = (want.as_ref(), got)
      && want != &got
    {
      return Err("no implicit conversion".to_string());
    }
  }
  Ok(())
}

fn argument_shapes(
  tokens: &[Tok],
  open: usize,
  close: usize,
  scopes: &[HashMap<String, Bound>],
) -> Vec<Option<ExprShape>> {
  let mut shapes = Vec::new();
  let mut index = open + 1;
  while let Some(start) = next_significant(tokens, index) {
    if start >= close {
      break;
    }
    if let Some((shape, end)) = primary_shape(tokens, start, scopes) {
      let clean = next_significant(tokens, end)
        .is_none_or(|at| at >= close || matches!(tokens[at], Tok::Sym(',')));
      shapes.push(clean.then_some(shape));
      index = skip_param(tokens, end, close);
    } else {
      shapes.push(None);
      index = skip_param(tokens, start, close);
    }
    if index >= close {
      break;
    }
  }
  shapes
}

fn reject_long_constructor(
  tokens: &[Tok],
  index: usize,
  scopes: &[HashMap<String, Bound>],
) -> Result<(), String> {
  let Tok::Ident(name) = &tokens[index] else {
    return Ok(());
  };
  let Some(open) = next_significant(tokens, index + 1) else {
    return Ok(());
  };
  if !matches!(tokens[open], Tok::Sym('(')) {
    return Ok(());
  }
  let Some(args) = constructor_args(tokens, open) else {
    return Ok(());
  };
  if args.is_empty() {
    return Ok(());
  }
  // Components are consumed from the left. Extra components in the
  // argument that fills the value are discarded. An argument that starts
  // after the value is full is not consumed. A one-argument matrix
  // constructor is a diagonal, a column fill, or a matrix copy.
  if let Some(needed) = vector_width(name) {
    let mut remaining = needed;
    for (start, end) in args {
      let Some(width) = arg_width(tokens, start, end, scopes) else {
        return Ok(());
      };
      if remaining == 0 {
        return Err("a constructor has too many arguments".to_string());
      }
      if width > remaining {
        remaining = 0;
      } else {
        remaining -= width;
      }
    }
    return Ok(());
  }
  if !matrix_type_name(tokens, index) {
    return Ok(());
  }
  let Some(TypeKind::Matrix { columns, rows }) = classify_type(name) else {
    return Ok(());
  };
  if args.len() < 2 {
    return Ok(());
  }
  let mut remaining = columns.saturating_mul(rows);
  for (start, end) in args {
    if remaining == 0 {
      return Err("a constructor has too many arguments".to_string());
    }
    let Some(shape) = arg_result_shape(tokens, start, end, scopes) else {
      return Ok(());
    };
    if shape.size > remaining {
      remaining = 0;
    } else {
      remaining -= shape.size;
    }
  }
  if remaining > 0 {
    return Err("a constructor has too few arguments".to_string());
  }
  Ok(())
}

fn constructor_args(
  tokens: &[Tok],
  open: usize,
) -> Option<Vec<(usize, usize)>> {
  let mut depth = 0i32;
  let mut start = open + 1;
  let mut args = Vec::new();
  for (index, token) in tokens.iter().enumerate().skip(open) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => {
        depth -= 1;
        if depth == 0 {
          if arg_significant(tokens, start, index) {
            args.push((start, index));
          }
          return Some(args);
        }
      }
      Tok::Sym(',') if depth == 1 => {
        if arg_significant(tokens, start, index) {
          args.push((start, index));
        }
        start = index + 1;
      }
      _ => {}
    }
  }
  None
}

fn arg_significant(tokens: &[Tok], start: usize, end: usize) -> bool {
  (start..end).any(|index| !matches!(tokens[index], Tok::Space(_)))
}

fn arg_width(
  tokens: &[Tok],
  start: usize,
  end: usize,
  scopes: &[HashMap<String, Bound>],
) -> Option<u8> {
  let sig: Vec<usize> = (start..end)
    .filter(|index| !matches!(tokens[*index], Tok::Space(_)))
    .collect();
  match sig.as_slice() {
    [one] => match &tokens[*one] {
      Tok::Num(_) => Some(1),
      Tok::Ident(name) => {
        lookup_bound(scopes, name)?.shape.map(|shape| shape.size)
      }
      _ => None,
    },
    [base, dot, field]
      if matches!(tokens[*dot], Tok::Sym('.'))
        && matches!(tokens[*base], Tok::Ident(_)) =>
    {
      let Tok::Ident(text) = &tokens[*field] else {
        return None;
      };
      swizzle_width(text)
    }
    [name, open, ..] if matches!(tokens[*open], Tok::Sym('(')) => {
      let Tok::Ident(type_name) = &tokens[*name] else {
        return None;
      };
      let width = vector_width(type_name)?;
      let close = matching_close(tokens, *open)?;
      next_significant(tokens, close + 1)
        .is_none_or(|after| after >= end)
        .then_some(width)
    }
    _ => None,
  }
}

fn swizzle_width(text: &str) -> Option<u8> {
  if text.is_empty() || text.len() > 4 {
    return None;
  }
  let bytes = text.as_bytes();
  let set = |marks: &[u8]| bytes.iter().all(|byte| marks.contains(byte));
  if set(b"xyzw") || set(b"rgba") || set(b"stpq") {
    Some(text.len() as u8)
  } else {
    None
  }
}

fn matrix_type_name(tokens: &[Tok], index: usize) -> bool {
  let Tok::Ident(name) = &tokens[index] else {
    return false;
  };
  matches!(classify_type(name), Some(TypeKind::Matrix { .. }))
    && !prev_significant(tokens, index)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
}

fn number_shape(text: &str) -> ExprShape {
  let scalar = if is_float_literal(text) {
    Scalar::Float
  } else if text.ends_with(['u', 'U']) {
    Scalar::Uint
  } else {
    Scalar::Int
  };
  ExprShape { scalar, size: 1 }
}

fn shape_type_name(shape: ExprShape) -> Option<&'static str> {
  Some(match (shape.scalar, shape.size) {
    (Scalar::Float, 1) => "float",
    (Scalar::Int, 1) => "int",
    (Scalar::Uint, 1) => "uint",
    (Scalar::Float, 2) => "vec2",
    (Scalar::Float, 3) => "vec3",
    (Scalar::Float, 4) => "vec4",
    (Scalar::Int, 2) => "ivec2",
    (Scalar::Int, 3) => "ivec3",
    (Scalar::Int, 4) => "ivec4",
    (Scalar::Uint, 2) => "uvec2",
    (Scalar::Uint, 3) => "uvec3",
    (Scalar::Uint, 4) => "uvec4",
    _ => return None,
  })
}

/// The value a constructor argument produces, when it is a literal, a
/// variable, a swizzle, a constructor, or a unary or postfix of one of
/// those. A binary expression stays untyped.
fn arg_result_shape(
  tokens: &[Tok],
  start: usize,
  end: usize,
  scopes: &[HashMap<String, Bound>],
) -> Option<ExprShape> {
  let at = next_significant(tokens, start)?;
  if at >= end {
    return None;
  }
  if let Some(shape) = bare_number_arg(tokens, at, end) {
    return Some(shape);
  }
  let (mut shape, mut cursor) = primary_shape(tokens, at, scopes)?;
  if let Some(dot) = next_significant(tokens, cursor)
    && dot < end
    && matches!(tokens[dot], Tok::Sym('.'))
  {
    if shape.size == 0 {
      return None;
    }
    let field = next_significant(tokens, dot + 1)?;
    if field >= end {
      return None;
    }
    let Tok::Ident(name) = &tokens[field] else {
      return None;
    };
    let width = swizzle_width(name)?;
    if width > shape.size {
      return None;
    }
    shape.size = width;
    cursor = field + 1;
  }
  if let Some(op) = next_significant(tokens, cursor)
    && op < end
    && let Tok::Sym(mark) = tokens[op]
    && matches!(mark, '+' | '-')
    && let Some(second) = next_significant(tokens, op + 1)
    && second < end
    && matches!(tokens[second], Tok::Sym(next) if next == mark)
  {
    cursor = second + 1;
  }
  if next_significant(tokens, cursor).is_some_and(|rest| rest < end) {
    return None;
  }
  (shape.size > 0).then_some(shape)
}

fn bare_number_arg(tokens: &[Tok], at: usize, end: usize) -> Option<ExprShape> {
  let mut cursor = at;
  if matches!(tokens[cursor], Tok::Sym('+' | '-'))
    && !follows_expression(tokens, cursor)
  {
    cursor = next_significant(tokens, cursor + 1)?;
    if cursor >= end {
      return None;
    }
  }
  let Tok::Num(text) = &tokens[cursor] else {
    return None;
  };
  if next_significant(tokens, cursor + 1).is_some_and(|rest| rest < end) {
    return None;
  }
  Some(number_shape(text))
}

/// GLSL ES 3.00 does convert that literal, so the integer check stays off
/// for `#version 300 es`. A `const` still needs an initializer in both.
fn reject_essl_declaration(
  tokens: &[Tok],
  index: usize,
  name: &str,
  essl3: bool,
) -> Result<(), String> {
  if !essl3 && is_float_type(name) && integer_float_initializer(tokens, index) {
    return Err("an integer cannot initialize a float".to_string());
  }
  if name == "const" && bare_const_uninitialized(tokens, index) {
    return Err("const must be initialized".to_string());
  }
  // GLSL ES 1.00 folds a comma expression. GLSL ES 3.00 does not, so a
  // `const` initializer or an array size that uses one fails to compile.
  if essl3 && name == "const" && const_initializer_has_sequence(tokens, index) {
    return Err("a sequence operator is not a constant expression".to_string());
  }
  if essl3 && is_value_type(name) && array_size_has_sequence(tokens, index) {
    return Err("a sequence operator is not a constant expression".to_string());
  }
  // Desktop GLSL allows `int a[2][2]`. GLSL ES 1.00 and 3.00 allow one
  // dimension. `m[0][1]` indexes a matrix and is not a declaration.
  if is_value_type(name) && multidimensional_array(tokens, index) {
    return Err("only one-dimensional arrays are allowed".to_string());
  }
  if matches!(name, "attribute" | "varying")
    && declaration_initialized(tokens, index)
  {
    return Err(format!("{name} cannot be initialized"));
  }
  // GLSL ES 1.00 attributes are float vectors or matrices, never arrays.
  // Desktop GLSL accepts `attribute int` and `attribute float f[2]`.
  if name == "attribute"
    && let Some(message) = illegal_attribute(tokens, index)
  {
    return Err(message);
  }
  // `gl_FragColor` is a built-in use. `int gl_int` declares a reserved name.
  if name.starts_with("gl_") && gl_declarator(tokens, index) {
    return Err(format!("reserved identifier {name}"));
  }
  Ok(())
}

fn interface_qualifier_before(tokens: &[Tok]) -> bool {
  let mut index = tokens.len();
  while index > 0 {
    index -= 1;
    match &tokens[index] {
      Tok::Space(_) => {}
      Tok::Ident(word)
        if matches!(
          word.as_str(),
          "highp"
            | "mediump"
            | "lowp"
            | "invariant"
            | "flat"
            | "smooth"
            | "centroid"
            | "precise"
            | "const"
        ) => {}
      Tok::Sym(')') => {
        let Some(open) = matching_open(tokens, index) else {
          return false;
        };
        let Some(layout) = prev_significant(tokens, open) else {
          return false;
        };
        if !matches!(&tokens[layout], Tok::Ident(name) if name == "layout") {
          return false;
        }
        index = layout;
      }
      Tok::Ident(word)
        if matches!(word.as_str(), "varying" | "attribute" | "in" | "out") =>
      {
        return true;
      }
      _ => return false,
    }
  }
  false
}

/// `gl_FragColor =`, `gl_FragData[0].x +=`, and `gl_FragColor++` assign.
/// A read does not.
fn output_assigned(tokens: &[Tok], index: usize) -> bool {
  let mut at = index;
  loop {
    let Some(next) = next_significant(tokens, at + 1) else {
      return false;
    };
    match &tokens[next] {
      Tok::Sym('.') => {
        let Some(field) = next_significant(tokens, next + 1) else {
          return false;
        };
        if !matches!(tokens[field], Tok::Ident(_)) {
          return false;
        }
        at = field;
      }
      Tok::Sym('[') => {
        let Some(end) = balanced_end(tokens, next, '[', ']') else {
          return false;
        };
        at = end - 1;
      }
      Tok::Sym('=') => {
        return !matches!(tokens.get(next + 1), Some(Tok::Sym('=')));
      }
      Tok::Sym('+' | '-' | '*' | '/' | '%' | '&' | '|' | '^')
        if matches!(tokens.get(next + 1), Some(Tok::Sym('='))) =>
      {
        return true;
      }
      Tok::Sym('+' | '-') if same_adjacent(tokens, next) => return true,
      _ => return false,
    }
  }
}

/// The index after a bare `gl_FragColor;`. `strip` has removed `invariant`.
/// `None` keeps an assignment, a call argument, and a user varying.
fn bare_builtin_statement(tokens: &[Tok], index: usize) -> Option<usize> {
  let Tok::Ident(name) = &tokens[index] else {
    return None;
  };
  if !matches!(
    name.as_str(),
    "gl_FragColor" | "gl_FragData" | "gl_Position" | "gl_PointSize"
  ) {
    return None;
  }
  if let Some(prev) = prev_significant(tokens, index)
    && !matches!(tokens[prev], Tok::Sym(';' | '{' | '}') | Tok::Line(_))
  {
    return None;
  }
  let semi = next_significant(tokens, index + 1)?;
  matches!(tokens[semi], Tok::Sym(';')).then_some(semi + 1)
}

fn gl_declarator(tokens: &[Tok], index: usize) -> bool {
  let Some(prev) = prev_significant(tokens, index) else {
    return false;
  };
  match &tokens[prev] {
    Tok::Ident(word)
      if word == "struct"
        || word == "void"
        || classify_type(word).is_some() =>
    {
      true
    }
    Tok::Sym(',') => comma_continues_declaration(tokens, prev),
    _ => false,
  }
}

fn comma_continues_declaration(tokens: &[Tok], comma_at: usize) -> bool {
  let mut paren = 0i32;
  let mut bracket = 0i32;
  let mut brace = 0i32;
  let mut index = comma_at;
  while index > 0 {
    index -= 1;
    match &tokens[index] {
      Tok::Sym(')') => paren += 1,
      Tok::Sym('(') => {
        if paren == 0 {
          return false;
        }
        paren -= 1;
      }
      Tok::Sym(']') => bracket += 1,
      Tok::Sym('[') => {
        if bracket == 0 {
          return false;
        }
        bracket -= 1;
      }
      Tok::Sym('}') => brace += 1,
      Tok::Sym('{') => {
        if brace == 0 {
          return false;
        }
        brace -= 1;
      }
      Tok::Sym(';') if paren == 0 && bracket == 0 && brace == 0 => {
        return false;
      }
      Tok::Ident(word)
        if paren == 0
          && bracket == 0
          && brace == 0
          && (word == "struct"
            || word == "void"
            || classify_type(word).is_some()) =>
      {
        return true;
      }
      _ => {}
    }
  }
  false
}

fn is_float_type(name: &str) -> bool {
  matches!(
    name,
    "float" | "vec2" | "vec3" | "vec4" | "mat2" | "mat3" | "mat4"
  )
}

fn illegal_attribute(tokens: &[Tok], start: usize) -> Option<String> {
  let mut index = start + 1;
  let mut ty = None;
  while let Some(at) = next_significant(tokens, index) {
    match &tokens[at] {
      Tok::Ident(word)
        if matches!(
          word.as_str(),
          "highp" | "mediump" | "lowp" | "invariant"
        ) && ty.is_none() =>
      {
        index = at + 1;
      }
      Tok::Ident(word) if ty.is_none() => {
        ty = Some(word.clone());
        index = at + 1;
      }
      Tok::Ident(_) => {
        index = at + 1;
        while let Some(next) = next_significant(tokens, index) {
          match &tokens[next] {
            Tok::Sym('[') => {
              return Some("an attribute cannot be an array".to_string());
            }
            Tok::Sym(';') => break,
            _ => index = next + 1,
          }
        }
        break;
      }
      _ => break,
    }
  }
  let floaty = matches!(
    ty.as_deref(),
    Some("float" | "vec2" | "vec3" | "vec4" | "mat2" | "mat3" | "mat4")
  );
  if floaty {
    None
  } else {
    Some("an attribute must be a float, vector, or matrix".to_string())
  }
}

fn is_value_type(name: &str) -> bool {
  matches!(
    name,
    "float"
      | "int"
      | "bool"
      | "uint"
      | "vec2"
      | "vec3"
      | "vec4"
      | "ivec2"
      | "ivec3"
      | "ivec4"
      | "bvec2"
      | "bvec3"
      | "bvec4"
      | "uvec2"
      | "uvec3"
      | "uvec4"
      | "mat2"
      | "mat3"
      | "mat4"
  )
}

fn multidimensional_array(tokens: &[Tok], type_at: usize) -> bool {
  let Some(name_at) = next_significant(tokens, type_at + 1) else {
    return false;
  };
  if !matches!(tokens[name_at], Tok::Ident(_)) {
    return false;
  }
  let Some(open) = next_significant(tokens, name_at + 1) else {
    return false;
  };
  if !matches!(tokens[open], Tok::Sym('[')) {
    return false;
  }
  let mut depth = 0i32;
  let mut index = open;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('[') => depth += 1,
      Tok::Sym(']') => {
        depth -= 1;
        if depth == 0 {
          return next_significant(tokens, index + 1)
            .is_some_and(|after| matches!(tokens[after], Tok::Sym('[')));
        }
      }
      Tok::Sym(';') | Tok::Sym('=') if depth == 0 => return false,
      _ => {}
    }
    index += 1;
  }
  false
}

fn empty_array_brackets(tokens: &[Tok], open: usize) -> bool {
  next_significant(tokens, open + 1)
    .is_some_and(|close| matches!(tokens[close], Tok::Sym(']')))
}

fn is_decimal_int(num: &str) -> bool {
  !num.is_empty() && num.bytes().all(|byte| byte.is_ascii_digit())
}

/// The declarator after a float type is `name = <integer>`. A constructor
/// argument is not an initializer, so `vec4(1, 0, 0, 1)` stays legal.
fn integer_float_initializer(tokens: &[Tok], type_at: usize) -> bool {
  let Some(mut name_at) = next_significant(tokens, type_at + 1) else {
    return false;
  };
  loop {
    if !matches!(tokens[name_at], Tok::Ident(_)) {
      return false;
    }
    let Some(next) = next_significant(tokens, name_at + 1) else {
      return false;
    };
    match &tokens[next] {
      Tok::Sym('=') => {
        let Some(mut value) = next_significant(tokens, next + 1) else {
          return false;
        };
        if matches!(tokens[value], Tok::Sym('+' | '-')) {
          let Some(signed) = next_significant(tokens, value + 1) else {
            return false;
          };
          value = signed;
        }
        let Tok::Num(num) = &tokens[value] else {
          return false;
        };
        if !is_decimal_int(num) {
          return false;
        }
        let Some(after) = next_significant(tokens, value + 1) else {
          return false;
        };
        return matches!(tokens[after], Tok::Sym(';' | ','));
      }
      Tok::Sym(',') => {
        let Some(more) = next_significant(tokens, next + 1) else {
          return false;
        };
        name_at = more;
      }
      _ => return false,
    }
  }
}

fn bare_const_uninitialized(tokens: &[Tok], start: usize) -> bool {
  let mut index = start + 1;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Space(_) | Tok::Line(_) => {}
      // `{` is a struct body. `)` closes a parameter list, so this `const`
      // qualifies a parameter rather than declaring a value.
      Tok::Sym('{') | Tok::Sym('=') | Tok::Sym(')') => return false,
      Tok::Sym(';') => return true,
      _ => {}
    }
    index += 1;
  }
  false
}

/// A comma inside grouping parentheses. A constructor or call argument
/// list is not a sequence operator, and neither is a declarator comma.
fn grouping_comma(tokens: &[Tok], start: usize, end: usize) -> bool {
  let mut calls = Vec::new();
  let mut index = start;
  while index < end && index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => {
        // `float[2](...)` constructs an array, so its commas are arguments.
        let call = prev_significant(tokens, index).is_some_and(|at| {
          matches!(&tokens[at], Tok::Ident(name) if is_call_name(name))
            || matches!(tokens[at], Tok::Sym(']'))
        });
        calls.push(call);
      }
      Tok::Sym(')') => {
        calls.pop();
      }
      Tok::Sym(',') if calls.last().copied() == Some(false) => return true,
      _ => {}
    }
    index += 1;
  }
  false
}

fn const_initializer_has_sequence(tokens: &[Tok], const_at: usize) -> bool {
  let mut paren = 0i32;
  let mut index = const_at + 1;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => {
        if paren == 0 {
          return false;
        }
        paren -= 1;
      }
      Tok::Sym(';') if paren == 0 => return false,
      Tok::Sym('=') if paren == 0 => {
        let end = initializer_end(tokens, index + 1);
        if grouping_comma(tokens, index + 1, end) {
          return true;
        }
        index = end;
        continue;
      }
      _ => {}
    }
    index += 1;
  }
  false
}

fn array_size_has_sequence(tokens: &[Tok], type_at: usize) -> bool {
  let Some(next) = next_significant(tokens, type_at + 1) else {
    return false;
  };
  // `float(1.0)` is a constructor. Its commas are arguments.
  if matches!(tokens[next], Tok::Sym('(')) {
    return false;
  }
  let mut paren = 0i32;
  let mut index = type_at + 1;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => {
        if paren == 0 {
          break;
        }
        paren -= 1;
      }
      Tok::Sym(';' | '{') if paren == 0 => break,
      Tok::Sym('[') if paren == 0 => {
        let mut depth = 1i32;
        let mut cursor = index + 1;
        while cursor < tokens.len() && depth > 0 {
          match &tokens[cursor] {
            Tok::Sym('[') => depth += 1,
            Tok::Sym(']') => depth -= 1,
            _ => {}
          }
          if depth == 0 {
            break;
          }
          cursor += 1;
        }
        if grouping_comma(tokens, index + 1, cursor) {
          return true;
        }
        index = cursor;
      }
      _ => {}
    }
    index += 1;
  }
  false
}

fn declaration_initialized(tokens: &[Tok], start: usize) -> bool {
  let mut index = start + 1;
  let mut paren = 0i32;
  let mut brace = 0i32;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Sym('{') => brace += 1,
      Tok::Sym('}') => brace -= 1,
      Tok::Sym('=') if paren == 0 && brace == 0 => return true,
      Tok::Sym(';') if paren == 0 && brace == 0 => return false,
      _ => {}
    }
    index += 1;
  }
  false
}

fn next_significant(tokens: &[Tok], mut index: usize) -> Option<usize> {
  while index < tokens.len() {
    if !matches!(tokens[index], Tok::Space(_)) {
      return Some(index);
    }
    index += 1;
  }
  None
}

fn prev_significant(tokens: &[Tok], index: usize) -> Option<usize> {
  let mut j = index;
  while j > 0 {
    j -= 1;
    if !matches!(tokens[j], Tok::Space(_)) {
      return Some(j);
    }
  }
  None
}

/// The rewrite names its own variables and functions with `yz_`. A shader
/// identifier with that prefix would capture or shadow one of them, so it
/// fails to compile. A preprocessor branch that is not taken is not checked.
/// Every condition is already `#if 0` or `#if 1` here.
fn reject_implementation_names(tokens: &[Tok]) -> Result<(), String> {
  let mut macros = HashMap::new();
  let mut conds = Vec::new();
  for token in tokens {
    match token {
      Tok::Line(text) => apply_directive(text, &mut macros, &mut conds)?,
      Tok::Ident(text) if text.starts_with("yz_") && cond_live(&conds) => {
        return Err(format!("reserved identifier {text}"));
      }
      _ => {}
    }
  }
  Ok(())
}

/// `webgl_` and `_webgl_` are reserved for the implementation. A shader that
/// uses one fails to compile.
fn reject_webgl_reserved(tokens: &[Tok]) -> Result<(), String> {
  for token in tokens {
    let Tok::Ident(text) = token else {
      continue;
    };
    if text.starts_with("webgl_") || text.starts_with("_webgl_") {
      return Err(format!("reserved identifier {text}"));
    }
  }
  Ok(())
}

/// GLSL ES 1.00 puts an array size only after a name. `float[4] a`, a
/// function returning `float[2]`, and the constructor `float[2](...)` are
/// GLSL ES 3.00.
fn reject_array_type_syntax(tokens: &[Tok], plan: &Plan) -> Result<(), String> {
  for (index, token) in tokens.iter().enumerate() {
    let Tok::Ident(word) = token else {
      continue;
    };
    let is_type = classify_type(word).is_some()
      || plan.structs.iter().any(|def| def.name == *word);
    if is_type
      && next_significant(tokens, index + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('[')))
    {
      return Err(format!("the array type {word}[] requires GLSL ES 3.00"));
    }
  }
  Ok(())
}

fn infinite_float_literal(text: &str) -> bool {
  if text.starts_with("0x") || text.starts_with("0X") {
    return false;
  }
  // `1E100` fits in f64 and overflows f32. Naga stores the literal as f32.
  let Ok(value) = text.parse::<f64>() else {
    return false;
  };
  !value.is_finite() || value.abs() > f64::from(f32::MAX)
}

/// Naga rejects an infinite float literal and folds `1e37 * 1e37` into one.
/// Squaring `1e37` inside a function overflows when the shader runs. A
/// unary minus in front of the literal keeps the sign. Adding or subtracting
/// a uniform flushes that infinity, so `lower_overflow_arithmetic` rewrites
/// those operators.
fn expand_infinite_float_literals(tokens: Vec<Tok>) -> (Vec<Tok>, bool) {
  let mut out = Vec::with_capacity(tokens.len());
  let mut overflow = false;
  for token in tokens {
    let Tok::Num(text) = &token else {
      out.push(token);
      continue;
    };
    if infinite_float_literal(text) {
      overflow = true;
      out.push(Tok::Ident("yz_overflow".to_string()));
      out.push(Tok::Sym('('));
      out.push(Tok::Num("1e37".to_string()));
      out.push(Tok::Sym(')'));
    } else {
      out.push(token);
    }
  }
  (out, overflow)
}

#[derive(Clone, Copy, Default)]
struct OverflowOps {
  inf_sub: bool,
  inf_add: bool,
  ninf_add: bool,
  ninf_sub: bool,
}

impl OverflowOps {
  fn record(&mut self, kind: OverflowKind) {
    match kind {
      OverflowKind::InfSub => self.inf_sub = true,
      OverflowKind::InfAdd => self.inf_add = true,
      OverflowKind::NinfAdd => self.ninf_add = true,
      OverflowKind::NinfSub => self.ninf_sub = true,
    }
  }

  fn has(self, kind: OverflowKind) -> bool {
    match kind {
      OverflowKind::InfSub => self.inf_sub,
      OverflowKind::InfAdd => self.inf_add,
      OverflowKind::NinfAdd => self.ninf_add,
      OverflowKind::NinfSub => self.ninf_sub,
    }
  }

  fn merge(&mut self, other: Self) {
    self.inf_sub |= other.inf_sub;
    self.inf_add |= other.inf_add;
    self.ninf_add |= other.ninf_add;
    self.ninf_sub |= other.ninf_sub;
  }
}

#[derive(Clone, Copy)]
enum OverflowKind {
  InfSub,
  InfAdd,
  NinfAdd,
  NinfSub,
}

impl OverflowKind {
  fn name(self) -> &'static str {
    match self {
      Self::InfSub => "yz_inf_sub",
      Self::InfAdd => "yz_inf_add",
      Self::NinfAdd => "yz_ninf_add",
      Self::NinfSub => "yz_ninf_sub",
    }
  }

  fn negative(self) -> bool {
    matches!(self, Self::NinfAdd | Self::NinfSub)
  }

  fn op(self) -> char {
    match self {
      Self::InfAdd | Self::NinfAdd => '+',
      Self::InfSub | Self::NinfSub => '-',
    }
  }
}

struct OverflowSum {
  kind: OverflowKind,
  rhs: Vec<Tok>,
  next: usize,
}

/// `+inf - uniform` flushes to a finite value. A comparison that succeeds
/// keeps the overflowed infinity, which is every operand except NaN.
fn append_overflow_helpers(source: &mut String, ops: OverflowOps) {
  for kind in [
    OverflowKind::InfSub,
    OverflowKind::InfAdd,
    OverflowKind::NinfAdd,
    OverflowKind::NinfSub,
  ] {
    if ops.has(kind) {
      append_overflow_kind(source, kind);
    }
  }
}

fn append_overflow_kind(source: &mut String, kind: OverflowKind) {
  let name = kind.name();
  let sign = if kind.negative() { "-" } else { "" };
  let op = kind.op();
  source.push_str(&format!(
    "float {name}(float b) {{ float a = {sign}yz_overflow(1e37); if (b == b) return a; return a {op} b; }}\n"
  ));
  for (ty, finite) in [
    ("vec2", "b.x == b.x && b.y == b.y"),
    ("vec3", "b.x == b.x && b.y == b.y && b.z == b.z"),
    (
      "vec4",
      "b.x == b.x && b.y == b.y && b.z == b.z && b.w == b.w",
    ),
  ] {
    source.push_str(&format!(
      "{ty} {name}({ty} b) {{ {ty} a = {sign}{ty}(yz_overflow(1e37)); if ({finite}) return a; return a {op} b; }}\n"
    ));
  }
  source.push_str(&format!(
    "float {name}(int b) {{ return {name}(float(b)); }}\n"
  ));
  source.push_str(&format!(
    "float {name}(uint b) {{ return {name}(float(b)); }}\n"
  ));
}

fn lower_overflow_arithmetic(tokens: Vec<Tok>) -> (Vec<Tok>, OverflowOps) {
  let mut out = Vec::with_capacity(tokens.len());
  let mut ops = OverflowOps::default();
  let mut index = 0;
  while index < tokens.len() {
    if let Some(matched) = take_overflow_sum(&tokens, index) {
      ops.record(matched.kind);
      let (rhs, rhs_ops) = lower_overflow_arithmetic(matched.rhs);
      ops.merge(rhs_ops);
      out.push(Tok::Ident(matched.kind.name().to_string()));
      out.push(Tok::Sym('('));
      out.extend(rhs);
      out.push(Tok::Sym(')'));
      index = matched.next;
    } else {
      out.push(tokens[index].clone());
      index += 1;
    }
  }
  (out, ops)
}

fn take_overflow_sum(tokens: &[Tok], index: usize) -> Option<OverflowSum> {
  if let Some(matched) = take_signed_overflow(tokens, index) {
    return Some(matched);
  }
  if !starts_additive_operand(tokens, index) {
    return None;
  }
  let call_end = overflow_call_span(tokens, index)?;
  let op_at = next_significant(tokens, call_end)?;
  let op = lone_additive(tokens, op_at)?;
  let rhs_at = next_significant(tokens, op_at + 1)?;
  let rhs_end = multiplicative_end(tokens, rhs_at)?;
  let kind = if op == '+' {
    OverflowKind::InfAdd
  } else {
    OverflowKind::InfSub
  };
  Some(OverflowSum {
    kind,
    rhs: tokens[rhs_at..rhs_end].to_vec(),
    next: rhs_end,
  })
}

fn take_signed_overflow(tokens: &[Tok], index: usize) -> Option<OverflowSum> {
  if !matches!(tokens[index], Tok::Sym('-'))
    || overflow_follows_value(tokens, index)
    || same_adjacent(tokens, index)
    || !starts_additive_operand(tokens, index)
  {
    return None;
  }
  let after_minus = next_significant(tokens, index + 1)?;
  let call_end = overflow_call_span(tokens, after_minus)?;
  let op_at = next_significant(tokens, call_end)?;
  let op = lone_additive(tokens, op_at)?;
  let rhs_at = next_significant(tokens, op_at + 1)?;
  let rhs_end = multiplicative_end(tokens, rhs_at)?;
  let kind = if op == '+' {
    OverflowKind::NinfAdd
  } else {
    OverflowKind::NinfSub
  };
  Some(OverflowSum {
    kind,
    rhs: tokens[rhs_at..rhs_end].to_vec(),
    next: rhs_end,
  })
}

/// The infinity is the whole left operand of the `+` or `-` that follows
/// only when no `*`, `/`, or `%` binds it first. `u / 1e40 + u` is `u`.
fn starts_additive_operand(tokens: &[Tok], index: usize) -> bool {
  let Some(at) = prev_significant(tokens, index) else {
    return true;
  };
  match tokens[at] {
    Tok::Sym('*' | '/' | '%') => false,
    // A unary sign belongs to the same operand.
    Tok::Sym('-' | '+') if !overflow_follows_value(tokens, at) => {
      starts_additive_operand(tokens, at)
    }
    _ => true,
  }
}

fn overflow_call_span(tokens: &[Tok], index: usize) -> Option<usize> {
  let Tok::Ident(name) = &tokens[index] else {
    return None;
  };
  if name != "yz_overflow" {
    return None;
  }
  let open = next_significant(tokens, index + 1)?;
  if !matches!(tokens[open], Tok::Sym('(')) {
    return None;
  }
  let number = next_significant(tokens, open + 1)?;
  let Tok::Num(text) = &tokens[number] else {
    return None;
  };
  if text != "1e37" {
    return None;
  }
  let close = next_significant(tokens, number + 1)?;
  if !matches!(tokens[close], Tok::Sym(')')) {
    return None;
  }
  Some(close + 1)
}

fn lone_additive(tokens: &[Tok], index: usize) -> Option<char> {
  let Tok::Sym(op @ ('+' | '-')) = tokens[index] else {
    return None;
  };
  match tokens.get(index + 1) {
    Some(Tok::Sym('=' | '+' | '-')) => None,
    _ => Some(op),
  }
}

fn same_adjacent(tokens: &[Tok], index: usize) -> bool {
  match (&tokens[index], tokens.get(index + 1)) {
    (Tok::Sym(op), Some(Tok::Sym(next))) => op == next,
    _ => false,
  }
}

fn overflow_follows_value(tokens: &[Tok], index: usize) -> bool {
  let Some(prev) = prev_significant(tokens, index) else {
    return false;
  };
  match &tokens[prev] {
    Tok::Num(_) | Tok::Sym(')' | ']') => true,
    Tok::Ident(name) => expression_word(name),
    Tok::Sym('+') => prev_significant(tokens, prev).is_some_and(|at| {
      matches!(tokens[at], Tok::Sym('+')) && overflow_follows_value(tokens, at)
    }),
    Tok::Sym('-') => prev_significant(tokens, prev).is_some_and(|at| {
      matches!(tokens[at], Tok::Sym('-')) && overflow_follows_value(tokens, at)
    }),
    _ => false,
  }
}

fn multiplicative_end(tokens: &[Tok], mut index: usize) -> Option<usize> {
  index = unary_expr_end(tokens, index)?;
  while let Some(op_at) = next_significant(tokens, index) {
    if !matches!(tokens[op_at], Tok::Sym('*' | '/' | '%')) {
      break;
    }
    if matches!(tokens.get(op_at + 1), Some(Tok::Sym('='))) {
      break;
    }
    index = unary_expr_end(tokens, op_at + 1)?;
  }
  Some(index)
}

fn unary_expr_end(tokens: &[Tok], index: usize) -> Option<usize> {
  let index = next_significant(tokens, index)?;
  if matches!(tokens[index], Tok::Sym('+' | '-' | '!' | '~'))
    && !same_adjacent(tokens, index)
  {
    return unary_expr_end(tokens, index + 1);
  }
  postfix_expr_end(tokens, index)
}

fn postfix_expr_end(tokens: &[Tok], index: usize) -> Option<usize> {
  let mut index = primary_expr_end(tokens, index)?;
  while let Some(at) = next_significant(tokens, index) {
    match tokens[at] {
      Tok::Sym('[') => index = balanced_end(tokens, at, '[', ']')?,
      Tok::Sym('(') => index = balanced_end(tokens, at, '(', ')')?,
      Tok::Sym('.') => {
        let field = next_significant(tokens, at + 1)?;
        if !matches!(tokens[field], Tok::Ident(_)) {
          return None;
        }
        index = field + 1;
      }
      Tok::Sym('+') | Tok::Sym('-') if same_adjacent(tokens, at) => {
        index = at + 2;
      }
      _ => break,
    }
  }
  Some(index)
}

fn primary_expr_end(tokens: &[Tok], index: usize) -> Option<usize> {
  let index = next_significant(tokens, index)?;
  match tokens[index] {
    Tok::Ident(_) | Tok::Num(_) => Some(index + 1),
    Tok::Sym('(') => balanced_end(tokens, index, '(', ')'),
    _ => None,
  }
}

fn balanced_end(
  tokens: &[Tok],
  open: usize,
  left: char,
  right: char,
) -> Option<usize> {
  if !matches!(tokens.get(open), Some(Tok::Sym(sym)) if *sym == left) {
    return None;
  }
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(open) {
    match token {
      Tok::Sym(sym) if *sym == left => depth += 1,
      Tok::Sym(sym) if *sym == right => {
        depth -= 1;
        if depth == 0 {
          return Some(index + 1);
        }
      }
      _ => {}
    }
  }
  None
}

/// naga keeps an indexed matrix column as a pointer and then rejects a
/// swizzle on that pointer. The column is a vector, and a swizzle of that
/// vector stores.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SwizzleOp {
  Set,
  Add,
  Sub,
  Mul,
  Div,
  PreInc,
  PreDec,
  PostInc,
  PostDec,
}

impl SwizzleOp {
  fn word(self) -> &'static str {
    match self {
      Self::Set => "set",
      Self::Add => "add",
      Self::Sub => "sub",
      Self::Mul => "mul",
      Self::Div => "div",
      Self::PreInc => "pre",
      Self::PreDec => "pred",
      Self::PostInc => "post",
      Self::PostDec => "postd",
    }
  }

  fn takes_value(self) -> bool {
    !matches!(
      self,
      Self::PreInc | Self::PreDec | Self::PostInc | Self::PostDec
    )
  }
}

struct ColumnSwizzle {
  base: Vec<Tok>,
  index: Vec<Tok>,
  comps: Vec<u32>,
  /// Components in the column vector. `mat4` is 4, `mat3x2` is 2.
  rows: u8,
  swizzle_at: usize,
}

struct SwizzleEdit {
  tokens: Vec<Tok>,
  next: usize,
  rhs_depth: Option<i32>,
  /// Helper name and source. The name deduplicates one definition.
  helper: Option<(String, String)>,
}

fn swizzle_edit(
  swizzle: &ColumnSwizzle,
  op: SwizzleOp,
  next: usize,
  rhs_depth: Option<i32>,
) -> SwizzleEdit {
  let name = swizzle_name(op, swizzle.rows, &swizzle.comps);
  SwizzleEdit {
    tokens: swizzle_call(swizzle, op),
    next,
    rhs_depth,
    helper: Some((name, swizzle_helper(op, swizzle.rows, &swizzle.comps))),
  }
}

fn swizzle_components(name: &str) -> Option<Vec<u32>> {
  if name.is_empty() || name.len() > 4 {
    return None;
  }
  let set = if name.bytes().all(|byte| b"xyzw".contains(&byte)) {
    "xyzw"
  } else if name.bytes().all(|byte| b"rgba".contains(&byte)) {
    "rgba"
  } else if name.bytes().all(|byte| b"stpq".contains(&byte)) {
    "stpq"
  } else {
    return None;
  };
  Some(
    name
      .chars()
      .map(|ch| set.find(ch).unwrap_or(0) as u32)
      .collect(),
  )
}

fn bracket_close(tokens: &[Tok], open: usize) -> Option<usize> {
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(open) {
    match token {
      Tok::Sym('[') => depth += 1,
      Tok::Sym(']') => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

fn adjacent_repeat(tokens: &[Tok], at: usize, symbol: char) -> bool {
  matches!(tokens.get(at), Some(Tok::Sym(found)) if *found == symbol)
    && matches!(tokens.get(at + 1), Some(Tok::Sym(found)) if *found == symbol)
}

fn matrix_rows(name: &str) -> Option<u8> {
  match classify_type(name) {
    Some(TypeKind::Matrix { rows, .. }) => Some(rows),
    _ => None,
  }
}

/// Names declared as a matrix or a matrix array, with the column size.
/// A swizzle after `[` is a column only for those names. `items[i].x` is a
/// field, and `v[i].xy` is a vector naga already stores.
fn declared_matrix_names(tokens: &[Tok]) -> HashMap<String, u8> {
  let mut names = HashMap::new();
  let mut i = 0;
  while i < tokens.len() {
    let Tok::Ident(name) = &tokens[i] else {
      i += 1;
      continue;
    };
    let Some(rows) = matrix_rows(name) else {
      i += 1;
      continue;
    };
    let Some(next) = next_significant(tokens, i + 1) else {
      break;
    };
    if matches!(tokens[next], Tok::Sym('(')) {
      i = next + 1;
      continue;
    }
    // A constant is not a variable the helpers can take as `inout`, and
    // naga reads a swizzle of its column directly.
    let mut before = prev_significant(tokens, i);
    while let Some(at) = before
      && matches!(&tokens[at], Tok::Ident(word) if is_precision_word(word))
    {
      before = prev_significant(tokens, at);
    }
    if before.is_some_and(
      |at| matches!(&tokens[at], Tok::Ident(word) if word == "const"),
    ) {
      let mut skipped = HashMap::new();
      i = collect_declarators(tokens, next, rows, &mut skipped);
      for name in skipped.keys() {
        names.remove(name);
      }
      continue;
    }
    i = collect_declarators(tokens, next, rows, &mut names);
  }
  names
}

fn collect_declarators<T: Clone>(
  tokens: &[Tok],
  start: usize,
  value: T,
  names: &mut HashMap<String, T>,
) -> usize {
  let mut i = start;
  let mut first = true;
  loop {
    let Some(at) = next_significant(tokens, i) else {
      return tokens.len();
    };
    let Tok::Ident(name) = &tokens[at] else {
      return at;
    };
    if !first && classify_type(name).is_some() {
      return at;
    }
    first = false;
    names.insert(name.clone(), value.clone());
    let mut j = at + 1;
    loop {
      let Some(next) = next_significant(tokens, j) else {
        return tokens.len();
      };
      match &tokens[next] {
        Tok::Sym('[') => {
          j = bracket_close(tokens, next)
            .map(|close| close + 1)
            .unwrap_or(tokens.len());
        }
        Tok::Sym('=') => {
          let sep = skip_to_list_sep(tokens, next + 1);
          if matches!(tokens.get(sep), Some(Tok::Sym(','))) {
            i = sep + 1;
            break;
          }
          return sep;
        }
        Tok::Sym(',') => {
          i = next + 1;
          break;
        }
        _ => return next,
      }
    }
  }
}

fn skip_to_list_sep(tokens: &[Tok], start: usize) -> usize {
  let mut depth = 0i32;
  let mut i = start;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') => {
        if depth == 0 {
          return i;
        }
        depth -= 1;
      }
      Tok::Sym(',' | ';') if depth == 0 => return i,
      _ => {}
    }
    i += 1;
  }
  i
}

/// A postfix `base[index].swizzle` starting at `start`. The base's first
/// name has to be a declared matrix, and it is not a field (`s.m[0].x`).
fn column_swizzle(
  tokens: &[Tok],
  start: usize,
  matrices: &HashMap<String, u8>,
) -> Option<ColumnSwizzle> {
  let name_at = match tokens.get(start)? {
    Tok::Ident(_) => start,
    Tok::Space(_) => next_significant(tokens, start)?,
    Tok::Sym('(') => next_significant(tokens, start + 1)?,
    _ => return None,
  };
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  let rows = *matrices.get(name)?;
  if prev_significant(tokens, name_at)
    .is_some_and(|prev| matches!(tokens[prev], Tok::Sym('.')))
  {
    return None;
  }
  let mut pos = start;
  let mut last_bracket = None;
  loop {
    match tokens.get(pos)? {
      Tok::Space(_) => pos += 1,
      Tok::Ident(_) => {
        pos += 1;
        let next = next_significant(tokens, pos)?;
        match &tokens[next] {
          Tok::Sym('[' | '.') => pos = next,
          _ => return None,
        }
      }
      Tok::Sym('(') if pos == start => {
        pos = matching_close(tokens, pos)? + 1;
      }
      Tok::Sym('[') => {
        let close = bracket_close(tokens, pos)?;
        last_bracket = Some((pos, close));
        pos = close + 1;
      }
      Tok::Sym('.') => {
        let (open, close) = last_bracket?;
        if prev_significant(tokens, pos)? != close {
          return None;
        }
        let name_at = next_significant(tokens, pos + 1)?;
        let Tok::Ident(name) = &tokens[name_at] else {
          return None;
        };
        let comps = swizzle_components(name)?;
        if start >= open {
          return None;
        }
        return Some(ColumnSwizzle {
          base: tokens[start..open].to_vec(),
          index: tokens[open + 1..close].to_vec(),
          comps,
          rows,
          swizzle_at: name_at,
        });
      }
      _ => return None,
    }
  }
}

fn op_after(tokens: &[Tok], swizzle_at: usize) -> Option<(SwizzleOp, usize)> {
  let next = next_significant(tokens, swizzle_at + 1)?;
  match &tokens[next] {
    Tok::Sym('=') => {
      let equal = next_significant(tokens, next + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('=')));
      if equal {
        return None;
      }
      Some((SwizzleOp::Set, next + 1))
    }
    Tok::Sym(op @ ('+' | '-' | '*' | '/')) => {
      let after = next_significant(tokens, next + 1)?;
      if !matches!(tokens[after], Tok::Sym('=')) {
        return None;
      }
      let kind = match op {
        '+' => SwizzleOp::Add,
        '-' => SwizzleOp::Sub,
        '*' => SwizzleOp::Mul,
        _ => SwizzleOp::Div,
      };
      Some((kind, after + 1))
    }
    _ => None,
  }
}

fn swizzle_letters(comps: &[u32]) -> String {
  comps
    .iter()
    .filter_map(|comp| "xyzw".chars().nth(*comp as usize))
    .collect()
}

fn swizzle_name(op: SwizzleOp, rows: u8, comps: &[u32]) -> String {
  format!(
    "yz_sw_{}{}_v{rows}_{}",
    op.word(),
    comps.len(),
    swizzle_letters(comps)
  )
}

fn vector_type(len: usize) -> &'static str {
  match len {
    1 => "float",
    2 => "vec2",
    3 => "vec3",
    _ => "vec4",
  }
}

fn column_type(rows: u8) -> &'static str {
  match rows {
    2 => "vec2",
    3 => "vec3",
    _ => "vec4",
  }
}

/// The column is one `inout` vector. naga stores a swizzle of that vector,
/// and it rejects the same swizzle on the matrix column itself.
fn swizzle_call(swizzle: &ColumnSwizzle, op: SwizzleOp) -> Vec<Tok> {
  let mut tokens = vec![
    Tok::Ident(swizzle_name(op, swizzle.rows, &swizzle.comps)),
    Tok::Sym('('),
  ];
  tokens.extend(swizzle.base.iter().cloned());
  tokens.push(Tok::Sym('['));
  tokens.extend(swizzle.index.iter().cloned());
  tokens.push(Tok::Sym(']'));
  if op.takes_value() {
    tokens.push(Tok::Sym(','));
  } else {
    tokens.push(Tok::Sym(')'));
  }
  tokens
}

fn rewrite_inc(
  tokens: &[Tok],
  at: usize,
  matrices: &HashMap<String, u8>,
) -> Option<SwizzleEdit> {
  let plus = matches!(tokens.get(at), Some(Tok::Sym('+')));
  let symbol = if plus { '+' } else { '-' };
  if !adjacent_repeat(tokens, at, symbol) {
    return None;
  }
  let after = next_significant(tokens, at + 2)?;
  let (expr_at, close) = if matches!(tokens[after], Tok::Sym('(')) {
    let expr_at = next_significant(tokens, after + 1)?;
    let swizzle = column_swizzle(tokens, expr_at, matrices)?;
    let close = next_significant(tokens, swizzle.swizzle_at + 1)?;
    if !matches!(tokens[close], Tok::Sym(')'))
      || matching_open(tokens, close) != Some(after)
    {
      return None;
    }
    (expr_at, Some(close))
  } else {
    (after, None)
  };
  let swizzle = column_swizzle(tokens, expr_at, matrices)?;
  let next = close
    .map(|close| close + 1)
    .unwrap_or(swizzle.swizzle_at + 1);
  let op = if plus {
    SwizzleOp::PreInc
  } else {
    SwizzleOp::PreDec
  };
  Some(swizzle_edit(&swizzle, op, next, None))
}

fn postfix_op(tokens: &[Tok], swizzle_at: usize) -> Option<(SwizzleOp, usize)> {
  let inc = next_significant(tokens, swizzle_at + 1)?;
  let plus = adjacent_repeat(tokens, inc, '+');
  if !plus && !adjacent_repeat(tokens, inc, '-') {
    return None;
  }
  let op = if plus {
    SwizzleOp::PostInc
  } else {
    SwizzleOp::PostDec
  };
  Some((op, inc + 2))
}

fn rewrite_post(
  tokens: &[Tok],
  open: usize,
  matrices: &HashMap<String, u8>,
) -> Option<SwizzleEdit> {
  let expr_at = next_significant(tokens, open + 1)?;
  let swizzle = column_swizzle(tokens, expr_at, matrices)?;
  let close = next_significant(tokens, swizzle.swizzle_at + 1)?;
  if !matches!(tokens[close], Tok::Sym(')'))
    || matching_open(tokens, close) != Some(open)
  {
    return None;
  }
  let (op, next) = postfix_op(tokens, close)?;
  Some(swizzle_edit(&swizzle, op, next, None))
}

fn rewrite_bare_post(
  tokens: &[Tok],
  start: usize,
  matrices: &HashMap<String, u8>,
) -> Option<SwizzleEdit> {
  let swizzle = column_swizzle(tokens, start, matrices)?;
  let (op, next) = postfix_op(tokens, swizzle.swizzle_at)?;
  Some(swizzle_edit(&swizzle, op, next, None))
}

fn rewrite_assign(
  tokens: &[Tok],
  start: usize,
  depth: i32,
  matrices: &HashMap<String, u8>,
) -> Option<SwizzleEdit> {
  let swizzle = column_swizzle(tokens, start, matrices)?;
  let (op, next) = op_after(tokens, swizzle.swizzle_at)?;
  Some(swizzle_edit(&swizzle, op, next, Some(depth)))
}

fn read_name(rows: u8, comps: &[u32]) -> String {
  format!(
    "yz_sw_get{}_v{rows}_{}",
    comps.len(),
    swizzle_letters(comps)
  )
}

fn read_helper(rows: u8, comps: &[u32]) -> String {
  let letters = swizzle_letters(comps);
  let value_ty = vector_type(comps.len());
  let col_ty = column_type(rows);
  format!(
    "{value_ty} {}(inout {col_ty} col) {{ return {}; }}\n",
    read_name(rows, comps),
    read_components(&letters)
  )
}

fn read_call(swizzle: &ColumnSwizzle) -> Vec<Tok> {
  let mut tokens = vec![
    Tok::Ident(read_name(swizzle.rows, &swizzle.comps)),
    Tok::Sym('('),
  ];
  tokens.extend(swizzle.base.iter().cloned());
  tokens.push(Tok::Sym('['));
  tokens.extend(swizzle.index.iter().cloned());
  tokens.push(Tok::Sym(']'));
  tokens.push(Tok::Sym(')'));
  tokens
}

fn rewrite_read(
  tokens: &[Tok],
  start: usize,
  matrices: &HashMap<String, u8>,
) -> Option<SwizzleEdit> {
  let swizzle = column_swizzle(tokens, start, matrices)?;
  if op_after(tokens, swizzle.swizzle_at).is_some()
    || postfix_op(tokens, swizzle.swizzle_at).is_some()
  {
    return None;
  }
  let name = read_name(swizzle.rows, &swizzle.comps);
  Some(SwizzleEdit {
    tokens: read_call(&swizzle),
    next: swizzle.swizzle_at + 1,
    rhs_depth: None,
    helper: Some((name, read_helper(swizzle.rows, &swizzle.comps))),
  })
}

fn read_components(letters: &str) -> String {
  if letters.len() == 1 {
    return format!("col.{letters}");
  }
  let list = letters
    .chars()
    .map(|ch| format!("col.{ch}"))
    .collect::<Vec<_>>()
    .join(", ");
  format!("{}({list})", vector_type(letters.len()))
}

/// One component at a time. naga rejects a multi-component swizzle store
/// through an `inout` parameter.
fn store_components(letters: &str, value: &str) -> String {
  if letters.len() == 1 {
    return format!("col.{letters} = {value};");
  }
  letters
    .chars()
    .enumerate()
    .map(|(index, ch)| {
      let src = "xyzw".chars().nth(index).unwrap_or('x');
      format!("col.{ch} = {value}.{src};")
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn swizzle_helper(op: SwizzleOp, rows: u8, comps: &[u32]) -> String {
  let name = swizzle_name(op, rows, comps);
  let letters = swizzle_letters(comps);
  let value_ty = vector_type(comps.len());
  let col_ty = column_type(rows);
  let read = read_components(&letters);
  let one = if comps.len() == 1 {
    "1.0".to_string()
  } else {
    format!("{value_ty}(1.0)")
  };
  if !op.takes_value() {
    let sign = if matches!(op, SwizzleOp::PreDec | SwizzleOp::PostDec) {
      "-"
    } else {
      "+"
    };
    let body = if matches!(op, SwizzleOp::PostInc | SwizzleOp::PostDec) {
      let stored = store_components(&letters, "n");
      format!(
        "{value_ty} o = {read}; {value_ty} n = o {sign} {one}; {stored} return o;"
      )
    } else {
      let stored = store_components(&letters, "n");
      format!("{value_ty} n = {read} {sign} {one}; {stored} return n;")
    };
    return format!("{value_ty} {name}(inout {col_ty} col) {{ {body} }}\n");
  }
  let stored = store_components(&letters, "n");
  let body = match op {
    SwizzleOp::Set => {
      let stored = store_components(&letters, "v");
      format!("{stored} return v;")
    }
    SwizzleOp::Add => format!("{value_ty} n = {read} + v; {stored} return n;"),
    SwizzleOp::Sub => format!("{value_ty} n = {read} - v; {stored} return n;"),
    SwizzleOp::Mul => format!("{value_ty} n = {read} * v; {stored} return n;"),
    SwizzleOp::Div => format!("{value_ty} n = {read} / v; {stored} return n;"),
    SwizzleOp::PreInc
    | SwizzleOp::PreDec
    | SwizzleOp::PostInc
    | SwizzleOp::PostDec => unreachable!("increment has no value argument"),
  };
  let mut source = format!(
    "{value_ty} {name}(inout {col_ty} col, {value_ty} v) {{ {body} }}\n"
  );
  // `col.xyz *= 2.0` takes a scalar, and `col.xy *= m` a matrix.
  if comps.len() > 1 && op != SwizzleOp::Set {
    let scalar_body = body.replace(" v;", &format!(" {value_ty}(v);"));
    source.push_str(&format!(
      "{value_ty} {name}(inout {col_ty} col, float v) {{ {scalar_body} }}\n"
    ));
  }
  if comps.len() > 1 && op == SwizzleOp::Mul {
    source.push_str(&format!(
      "{value_ty} {name}(inout {col_ty} col, mat{} v) {{ {body} }}\n",
      comps.len()
    ));
  }
  source
}

fn is_type_qualifier(name: &str) -> bool {
  matches!(
    name,
    "const"
      | "uniform"
      | "buffer"
      | "in"
      | "out"
      | "inout"
      | "attribute"
      | "varying"
      | "highp"
      | "mediump"
      | "lowp"
      | "invariant"
      | "centroid"
      | "flat"
      | "smooth"
      | "precise"
      | "coherent"
      | "volatile"
      | "restrict"
      | "readonly"
      | "writeonly"
      | "shared"
  )
}

/// naga folds each array size into the type and reuses that type for the
/// next name, so `mat4 a[4], b[4]` declares `b` as an array of arrays.
/// A declaration splits only when an earlier name has an array size.
/// `out vec4 a, b` stays one declaration, so one explicit location still
/// covers the following names.
fn split_multi_declarators(tokens: &[Tok]) -> Vec<Tok> {
  let mut out = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    // A statement starts at a token, so the `for` below is seen first.
    if matches!(tokens[i], Tok::Space(_)) {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    // A split for-init declaration is several statements, so they go
    // before the loop, and a block keeps them scoped to it.
    if matches!(&tokens[i], Tok::Ident(word) if word == "for")
      && let Some(open) = next_significant(tokens, i + 1)
      && matches!(tokens[open], Tok::Sym('('))
      && let Some(init) = next_significant(tokens, open + 1)
      && let Some(semi) = statement_semi(tokens, init)
      && let Some(split) = split_declaration(tokens, init, semi)
      && let Some(close) = matching_close(tokens, open)
      && let Some(body) = next_significant(tokens, close + 1)
      && let Some(end) = whole_statement_end(tokens, body)
    {
      out.push(Tok::Sym('{'));
      out.extend(split);
      out.extend(tokens[i..=open].iter().cloned());
      out.extend(split_multi_declarators(&tokens[semi..end]));
      out.push(Tok::Sym('}'));
      i = end;
      continue;
    }
    let Some(semi) = statement_semi(tokens, i) else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
    match split_declaration(tokens, i, semi) {
      Some(split) => out.extend(split),
      None => out.extend(tokens[i..=semi].iter().cloned()),
    }
    i = semi + 1;
  }
  out
}

/// The end, exclusive, of the statement that starts at `at`.
fn whole_statement_end(tokens: &[Tok], at: usize) -> Option<usize> {
  match &tokens[at] {
    Tok::Sym('{') => Some(matching_close(tokens, at)? + 1),
    Tok::Ident(word) if word == "if" => {
      let open = next_significant(tokens, at + 1)?;
      let close = matching_close(tokens, open)?;
      let then = next_significant(tokens, close + 1)?;
      let end = whole_statement_end(tokens, then)?;
      match next_significant(tokens, end) {
        Some(other) if matches!(&tokens[other], Tok::Ident(word) if word == "else") => {
          whole_statement_end(tokens, next_significant(tokens, other + 1)?)
        }
        _ => Some(end),
      }
    }
    Tok::Ident(word) if matches!(word.as_str(), "for" | "while" | "switch") => {
      let open = next_significant(tokens, at + 1)?;
      let close = matching_close(tokens, open)?;
      whole_statement_end(tokens, next_significant(tokens, close + 1)?)
    }
    Tok::Ident(word) if word == "do" => {
      let body = next_significant(tokens, at + 1)?;
      let end = whole_statement_end(tokens, body)?;
      Some(statement_semi(tokens, end)? + 1)
    }
    _ => Some(statement_semi(tokens, at)? + 1),
  }
}

/// `type a[2], b;` as one declaration per name, when an array size would
/// carry over to a later name. `None` keeps the statement.
fn split_declaration(
  tokens: &[Tok],
  i: usize,
  semi: usize,
) -> Option<Vec<Tok>> {
  let mut out = Vec::new();
  {
    let splittable = !tokens[i..=semi]
      .iter()
      .any(|token| matches!(token, Tok::Line(_)))
      && depth0_comma(tokens, i, semi).is_some();
    let name_at = splittable
      .then(|| declarator_name(tokens, i, semi))
      .flatten()?;
    let mut declarators = Vec::new();
    let mut decl_start = name_at;
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    for (index, token) in tokens.iter().enumerate().take(semi).skip(name_at) {
      match token {
        Tok::Sym('(') => paren += 1,
        Tok::Sym(')') => paren -= 1,
        Tok::Sym('[') => bracket += 1,
        Tok::Sym(']') => bracket -= 1,
        Tok::Sym('{') => brace += 1,
        Tok::Sym('}') => brace -= 1,
        Tok::Sym(',') if paren == 0 && bracket == 0 && brace == 0 => {
          declarators.push(decl_start..index);
          decl_start = index + 1;
        }
        _ => {}
      }
    }
    declarators.push(decl_start..semi);
    let carries_array = declarators.iter().rev().skip(1).any(|declarator| {
      tokens[declarator.start..declarator.end]
        .iter()
        .any(|token| matches!(token, Tok::Sym('[')))
    });
    if !carries_array {
      return None;
    }
    for declarator in declarators {
      out.extend(tokens[i..name_at].iter().cloned());
      let body = declarator.start
        + tokens[declarator.start..declarator.end]
          .iter()
          .position(|token| !matches!(token, Tok::Space(_)))
          .unwrap_or(0);
      out.extend(tokens[body..declarator.end].iter().cloned());
      out.push(Tok::Sym(';'));
    }
  }
  Some(out)
}

fn statement_semi(tokens: &[Tok], start: usize) -> Option<usize> {
  let mut paren = 0i32;
  let mut brace = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Sym('{') if paren == 0 && brace == 0 => return None,
      Tok::Sym('{') => brace += 1,
      Tok::Sym('}') if brace == 0 => return None,
      Tok::Sym('}') => brace -= 1,
      Tok::Sym(';') if paren == 0 && brace == 0 => return Some(index),
      _ => {}
    }
  }
  None
}

fn depth0_comma(tokens: &[Tok], start: usize, semi: usize) -> Option<usize> {
  let mut paren = 0i32;
  let mut bracket = 0i32;
  let mut brace = 0i32;
  for (index, token) in tokens.iter().enumerate().take(semi).skip(start) {
    match token {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Sym('[') => bracket += 1,
      Tok::Sym(']') => bracket -= 1,
      Tok::Sym('{') => brace += 1,
      Tok::Sym('}') => brace -= 1,
      Tok::Sym(',') if paren == 0 && bracket == 0 && brace == 0 => {
        return Some(index);
      }
      _ => {}
    }
  }
  None
}

fn declarator_name(tokens: &[Tok], start: usize, semi: usize) -> Option<usize> {
  let mut i = start;
  while i < semi {
    let at = next_significant(tokens, i)?;
    if at >= semi {
      return None;
    }
    match &tokens[at] {
      Tok::Ident(name) if is_type_qualifier(name) => i = at + 1,
      Tok::Ident(name) if name == "layout" => {
        let open = next_significant(tokens, at + 1)?;
        if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
          return None;
        }
        i = matching_close(tokens, open)? + 1;
      }
      Tok::Ident(_) => {
        let name_at = next_significant(tokens, at + 1)?;
        if name_at >= semi
          || !matches!(tokens.get(name_at), Some(Tok::Ident(_)))
        {
          return None;
        }
        return Some(name_at);
      }
      _ => return None,
    }
  }
  None
}

fn lower_indexed_swizzle_lvalues(tokens: &[Tok]) -> (Vec<Tok>, String) {
  let owned = split_multi_declarators(tokens);
  let tokens = owned.as_slice();
  let matrices = declared_matrix_names(tokens);
  let mut out = Vec::new();
  let mut pending = Vec::new();
  let mut depth = 0i32;
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut helpers = Vec::new();
  let mut seen = HashSet::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      let _ = apply_directive(text, &mut macros, &mut conds);
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    if !cond_live(&conds) {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let terminator = matches!(tokens[i], Tok::Sym(',' | ')' | ';'));
    if terminator {
      while pending.last().copied() == Some(depth) {
        out.push(Tok::Sym(')'));
        pending.pop();
      }
    }
    let edit = if matches!(tokens[i], Tok::Sym('+' | '-')) {
      rewrite_inc(tokens, i, &matrices)
    } else if matches!(tokens[i], Tok::Sym('(')) {
      rewrite_post(tokens, i, &matrices)
        .or_else(|| rewrite_assign(tokens, i, depth, &matrices))
    } else if matches!(tokens[i], Tok::Ident(_)) {
      rewrite_assign(tokens, i, depth, &matrices)
        .or_else(|| rewrite_bare_post(tokens, i, &matrices))
        .or_else(|| rewrite_read(tokens, i, &matrices))
    } else {
      None
    };
    if let Some(edit) = edit {
      if let Some((name, helper)) = edit.helper
        && seen.insert(name)
      {
        helpers.push(helper);
      }
      if let Some(rhs_depth) = edit.rhs_depth {
        pending.push(rhs_depth);
      }
      out.extend(edit.tokens);
      i = edit.next;
      continue;
    }
    match &tokens[i] {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => depth -= 1,
      _ => {}
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  helpers.sort();
  (out, helpers.join(""))
}

#[derive(Clone, Copy)]
struct VectorTy {
  scalar: Scalar,
  size: u8,
}

fn vector_ty(name: &str) -> Option<VectorTy> {
  match classify_type(name) {
    Some(TypeKind::Vector { scalar, size }) => Some(VectorTy { scalar, size }),
    _ => None,
  }
}

/// A swizzle is an l-value when it has at least two distinct components
/// and every component belongs to the vector.
fn swizzle_is_lvalue(comps: &[u32], size: u8) -> bool {
  if !(2..=4).contains(&comps.len()) {
    return false;
  }
  let mut seen = [false; 4];
  for comp in comps {
    let slot = *comp as usize;
    if slot >= size as usize || seen[slot] {
      return false;
    }
    seen[slot] = true;
  }
  true
}

fn vector_index_name(ty: VectorTy, comps: &[u32]) -> String {
  let tag = match ty.scalar {
    Scalar::Float => "f",
    Scalar::Int => "i",
    Scalar::Uint => "u",
    Scalar::Bool => "b",
  };
  format!("yz_vidx_set{tag}_v{}_{}", ty.size, swizzle_letters(comps))
}

fn vector_glsl(ty: VectorTy) -> String {
  let prefix = match ty.scalar {
    Scalar::Float => "",
    Scalar::Int => "i",
    Scalar::Uint => "u",
    Scalar::Bool => "b",
  };
  format!("{prefix}vec{}", ty.size)
}

fn scalar_glsl(scalar: Scalar) -> &'static str {
  match scalar {
    Scalar::Float => "float",
    Scalar::Int => "int",
    Scalar::Uint => "uint",
    Scalar::Bool => "bool",
  }
}

/// One component store. naga rejects `v.zyx[i] = ...` because the swizzle
/// is not a pointer it can index and store through.
fn vector_index_helper(ty: VectorTy, comps: &[u32]) -> String {
  let name = vector_index_name(ty, comps);
  let value = scalar_glsl(ty.scalar);
  let vec_ty = vector_glsl(ty);
  let mut body = String::new();
  for (index, comp) in comps.iter().enumerate() {
    let letter = "xyzw".chars().nth(*comp as usize).unwrap_or('x');
    if index == 0 {
      body.push_str(&format!("if (i == {index}) v.{letter} = x;"));
    } else {
      body.push_str(&format!(" else if (i == {index}) v.{letter} = x;"));
    }
  }
  format!(
    "{value} {name}(inout {vec_ty} v, int i, {value} x) {{ {body} return x; }}\n"
  )
}

fn vector_index_call(
  tokens: &[Tok],
  start: usize,
  dot: usize,
  open: usize,
  close: usize,
  name: &str,
) -> Vec<Tok> {
  let mut out = vec![Tok::Ident(name.to_string()), Tok::Sym('(')];
  out.extend(tokens[start..dot].iter().cloned());
  out.push(Tok::Sym(','));
  out.push(Tok::Sym('('));
  out.extend(tokens[open + 1..close].iter().cloned());
  out.push(Tok::Sym(')'));
  out.push(Tok::Sym(','));
  out
}

/// `base.swizzle[index] =`. The base may include array indexes. A static
/// swizzle, a repeated component, and a read stay unchanged.
fn vector_index_store(
  tokens: &[Tok],
  start: usize,
  ty: VectorTy,
  depth: i32,
) -> Option<SwizzleEdit> {
  if prev_significant(tokens, start)
    .is_some_and(|prev| matches!(tokens[prev], Tok::Sym('.')))
  {
    return None;
  }
  let mut pos = start + 1;
  let dot = loop {
    let next = next_significant(tokens, pos)?;
    match &tokens[next] {
      Tok::Sym('[') => {
        pos = bracket_close(tokens, next)? + 1;
      }
      Tok::Sym('.') => break next,
      _ => return None,
    }
  };
  let name_at = next_significant(tokens, dot + 1)?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  let comps = swizzle_components(name)?;
  if !swizzle_is_lvalue(&comps, ty.size) {
    return None;
  }
  let open = next_significant(tokens, name_at + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('['))) {
    return None;
  }
  let close = bracket_close(tokens, open)?;
  if next_significant(tokens, open + 1)? == close {
    return None;
  }
  let eq = next_significant(tokens, close + 1)?;
  if !matches!(tokens.get(eq), Some(Tok::Sym('='))) {
    return None;
  }
  if next_significant(tokens, eq + 1)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('=')))
  {
    return None;
  }
  let name = vector_index_name(ty, &comps);
  let helper = vector_index_helper(ty, &comps);
  Some(SwizzleEdit {
    tokens: vector_index_call(tokens, start, dot, open, close, &name),
    next: eq + 1,
    rhs_depth: Some(depth),
    helper: Some((name, helper)),
  })
}

fn lookup_vector(
  scopes: &[HashMap<String, VectorTy>],
  name: &str,
) -> Option<VectorTy> {
  scopes
    .iter()
    .rev()
    .find_map(|scope| scope.get(name).copied())
}

fn note_vector_declarators(
  tokens: &[Tok],
  at: usize,
  depth: i32,
  scopes: &mut [HashMap<String, VectorTy>],
  pending: &mut HashMap<String, VectorTy>,
) {
  let Tok::Ident(type_name) = &tokens[at] else {
    return;
  };
  let Some(ty) = vector_ty(type_name) else {
    return;
  };
  let Some(next) = next_significant(tokens, at + 1) else {
    return;
  };
  if matches!(tokens.get(next), Some(Tok::Sym('('))) {
    return;
  }
  if depth == 0 {
    if let Some(scope) = scopes.last_mut() {
      let _ = collect_declarators(tokens, next, ty, scope);
    }
  } else {
    let _ = collect_declarators(tokens, next, ty, pending);
  }
}

/// Lowers `v.zyx[i] = value` to a helper that stores one component.
/// Declarations inside parentheses, such as parameters, apply to the next
/// block. A prototype's names are dropped at the semicolon.
fn lower_vector_swizzle_index_stores(tokens: &[Tok]) -> (Vec<Tok>, String) {
  let mut out = Vec::new();
  let mut pending_depth = Vec::new();
  let mut depth = 0i32;
  let mut macros = builtin_macros();
  let mut conds = Vec::new();
  let mut helpers = Vec::new();
  let mut seen = HashSet::new();
  let mut scopes = vec![HashMap::new()];
  let mut pending = HashMap::new();
  let mut i = 0;
  while i < tokens.len() {
    if let Tok::Line(text) = &tokens[i] {
      let _ = apply_directive(text, &mut macros, &mut conds);
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    if !cond_live(&conds) {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    }
    let terminator = matches!(tokens[i], Tok::Sym(',' | ')' | ';'));
    if terminator {
      while pending_depth.last().copied() == Some(depth) {
        out.push(Tok::Sym(')'));
        pending_depth.pop();
      }
    }
    note_vector_declarators(tokens, i, depth, &mut scopes, &mut pending);
    let edit = if let Tok::Ident(name) = &tokens[i]
      && let Some(ty) = lookup_vector(&scopes, name)
    {
      vector_index_store(tokens, i, ty, depth)
    } else {
      None
    };
    if let Some(edit) = edit {
      if let Some((name, helper)) = edit.helper
        && seen.insert(name)
      {
        helpers.push(helper);
      }
      if let Some(rhs_depth) = edit.rhs_depth {
        pending_depth.push(rhs_depth);
      }
      out.extend(edit.tokens);
      i = edit.next;
      continue;
    }
    match &tokens[i] {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => depth -= 1,
      Tok::Sym('{') => {
        scopes.push(std::mem::take(&mut pending));
      }
      Tok::Sym('}') => {
        if scopes.len() > 1 {
          scopes.pop();
        }
      }
      Tok::Sym(';') if depth == 0 => pending.clear(),
      _ => {}
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  helpers.sort();
  (out, helpers.join(""))
}

struct LogicalOp {
  start: usize,
  end: usize,
  and: bool,
}

enum OpKind {
  Bin(u8),
  IncDec,
}

/// A constructor at the start of a `for` condition is parsed as a
/// declaration. Parentheses make it an expression. A condition that
/// declares a variable is left as written.
fn lower_for_condition_constructors(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if for_keyword(tokens, index)
      && let Some(open) = next_significant(tokens, index + 1)
      && matches!(tokens.get(open), Some(Tok::Sym('(')))
      && let Some(close) = for_header_end(tokens, open)
      && let Some((start, end)) = for_header_semicolons(tokens, open, close)
      && condition_is_constructor(&tokens[start + 1..end], plan)
    {
      out.extend_from_slice(&tokens[index..=start]);
      out.push(Tok::Sym('('));
      out.extend_from_slice(&tokens[start + 1..end]);
      out.push(Tok::Sym(')'));
      out.extend_from_slice(&tokens[end..=close]);
      index = close + 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  out
}

fn for_keyword(tokens: &[Tok], index: usize) -> bool {
  matches!(&tokens[index], Tok::Ident(name) if name == "for")
    && !prev_significant(tokens, index)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
}

fn for_header_semicolons(
  tokens: &[Tok],
  open: usize,
  close: usize,
) -> Option<(usize, usize)> {
  let mut semis = Vec::new();
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().take(close).skip(open + 1) {
    match token {
      Tok::Sym('(') => depth += 1,
      Tok::Sym(')') => depth -= 1,
      Tok::Sym(';') if depth == 0 => semis.push(index),
      _ => {}
    }
  }
  if semis.len() == 2 {
    Some((semis[0], semis[1]))
  } else {
    None
  }
}

fn condition_is_constructor(tokens: &[Tok], plan: &Plan) -> bool {
  let Some(mut at) = next_significant(tokens, 0) else {
    return false;
  };
  while let Tok::Ident(name) = &tokens[at] {
    if !for_condition_qualifier(name) {
      break;
    }
    let Some(next) = next_significant(tokens, at + 1) else {
      return false;
    };
    at = next;
  }
  let Tok::Ident(name) = &tokens[at] else {
    return false;
  };
  if !constructor_type(name, plan) {
    return false;
  }
  let Some(mut next) = next_significant(tokens, at + 1) else {
    return false;
  };
  while matches!(tokens.get(next), Some(Tok::Sym('['))) {
    let Some(end) = closing_delimiter(tokens, next, '[', ']') else {
      return false;
    };
    let Some(after) = next_significant(tokens, end + 1) else {
      return false;
    };
    next = after;
  }
  matches!(tokens.get(next), Some(Tok::Sym('(')))
}

fn for_condition_qualifier(name: &str) -> bool {
  matches!(
    name,
    "highp"
      | "mediump"
      | "lowp"
      | "const"
      | "invariant"
      | "smooth"
      | "flat"
      | "centroid"
  )
}

fn constructor_type(name: &str, plan: &Plan) -> bool {
  match classify_type(name) {
    Some(TypeKind::Sampler(_)) => false,
    Some(_) => true,
    None => plan.structs.iter().any(|def| def.name == name),
  }
}

/// A one-argument `vec2`, `vec3`, or `vec4` of a scalar bool becomes
/// `vecN(float(...))`. A boolean uniform is already `(name != 0)`.
fn lower_int_from_bool(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let declared = resolve_declarations(tokens, &plan.structs);
  let types = ValueTypes::new(tokens, &declared, plan);
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if int_constructor_name(tokens, index)
      && let Some(open) = next_significant(tokens, index + 1)
      && matches!(tokens.get(open), Some(Tok::Sym('(')))
      && let Some(close) = closing_delimiter(tokens, open, '(', ')')
      && (scalar_bool_argument(&tokens[open + 1..close])
        || types.is_bool(open + 1, close))
    {
      out.push(Tok::Sym('('));
      out.extend_from_slice(&tokens[open + 1..close]);
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym('?'));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Num("1".to_string()));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Sym(':'));
      out.push(Tok::Space(" ".to_string()));
      out.push(Tok::Num("0".to_string()));
      out.push(Tok::Sym(')'));
      index = close + 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  out
}

fn int_constructor_name(tokens: &[Tok], index: usize) -> bool {
  let Tok::Ident(name) = &tokens[index] else {
    return false;
  };
  name == "int"
    && !prev_significant(tokens, index)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
}

fn lower_bool_vector_constructors(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let declared = resolve_declarations(tokens, &plan.structs);
  let types = ValueTypes::new(tokens, &declared, plan);
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if numeric_vector_name(tokens, index)
      && let Some(open) = next_significant(tokens, index + 1)
      && matches!(tokens.get(open), Some(Tok::Sym('(')))
      && let Some(close) = closing_delimiter(tokens, open, '(', ')')
      && (scalar_bool_argument(&tokens[open + 1..close])
        || types.is_bool(open + 1, close))
    {
      let scalar = match &tokens[index] {
        Tok::Ident(name) if name.starts_with('i') => "int",
        Tok::Ident(name) if name.starts_with('u') => "uint",
        _ => "float",
      };
      out.push(tokens[index].clone());
      out.extend_from_slice(&tokens[index + 1..open]);
      out.push(Tok::Sym('('));
      out.push(Tok::Ident(scalar.to_string()));
      out.push(Tok::Sym('('));
      out.extend_from_slice(&tokens[open + 1..close]);
      out.push(Tok::Sym(')'));
      out.push(Tok::Sym(')'));
      index = close + 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  out
}

fn numeric_vector_name(tokens: &[Tok], index: usize) -> bool {
  let Tok::Ident(name) = &tokens[index] else {
    return false;
  };
  matches!(
    name.as_str(),
    "vec2"
      | "vec3"
      | "vec4"
      | "ivec2"
      | "ivec3"
      | "ivec4"
      | "uvec2"
      | "uvec3"
      | "uvec4"
  ) && !prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
}

fn scalar_bool_argument(tokens: &[Tok]) -> bool {
  if depth_zero_comma(tokens) {
    return false;
  }
  let stripped = strip_wrapping_parens(tokens);
  bool_literal(stripped)
    || scalar_not_equal_zero(stripped)
    || negated_bool(stripped)
}

fn strip_wrapping_parens(mut tokens: &[Tok]) -> &[Tok] {
  loop {
    let Some(start) = next_significant(tokens, 0) else {
      return tokens;
    };
    if !matches!(tokens.get(start), Some(Tok::Sym('('))) {
      return &tokens[start..];
    }
    let Some(end) = closing_delimiter(tokens, start, '(', ')') else {
      return &tokens[start..];
    };
    if next_significant(tokens, end + 1).is_some() {
      return &tokens[start..];
    }
    tokens = &tokens[start + 1..end];
  }
}

fn bool_literal(tokens: &[Tok]) -> bool {
  let Some(at) = next_significant(tokens, 0) else {
    return false;
  };
  let Tok::Ident(name) = &tokens[at] else {
    return false;
  };
  matches!(name.as_str(), "true" | "false")
    && next_significant(tokens, at + 1).is_none()
}

fn negated_bool(tokens: &[Tok]) -> bool {
  let Some(at) = next_significant(tokens, 0) else {
    return false;
  };
  if !matches!(tokens[at], Tok::Sym('!')) {
    return false;
  }
  if next_significant(tokens, at + 1)
    .is_some_and(|eq| matches!(tokens[eq], Tok::Sym('=')))
  {
    return false;
  }
  let Some(next) = next_significant(tokens, at + 1) else {
    return false;
  };
  scalar_bool_argument(&tokens[next..])
}

/// `(name != 0)` or `(name[i].x != 0)` after a boolean uniform is stored
/// as an int. The right-hand side is the integer zero.
fn scalar_not_equal_zero(tokens: &[Tok]) -> bool {
  let Some(op_at) = depth_zero_not_equal(tokens) else {
    return false;
  };
  let rhs_from = match &tokens[op_at] {
    Tok::Ident(_) => op_at + 1,
    Tok::Sym('!') => {
      let Some(eq) = next_significant(tokens, op_at + 1) else {
        return false;
      };
      eq + 1
    }
    _ => return false,
  };
  let Some(rhs) = next_significant(tokens, rhs_from) else {
    return false;
  };
  let Tok::Num(text) = &tokens[rhs] else {
    return false;
  };
  if text != "0" {
    return false;
  }
  next_significant(tokens, rhs + 1).is_none()
    && scalar_compare_left(&tokens[..op_at])
}

fn depth_zero_not_equal(tokens: &[Tok]) -> Option<usize> {
  let mut depth = 0i32;
  let mut found = None;
  let mut index = 0;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      Tok::Ident(name) if depth == 0 && name == "!=" => {
        if found.is_some() {
          return None;
        }
        found = Some(index);
      }
      Tok::Sym('!') if depth == 0 => {
        if let Some(eq) = next_significant(tokens, index + 1)
          && matches!(tokens[eq], Tok::Sym('='))
        {
          if found.is_some() {
            return None;
          }
          found = Some(index);
          index = eq;
        }
      }
      _ => {}
    }
    index += 1;
  }
  found
}

fn scalar_compare_left(tokens: &[Tok]) -> bool {
  let Some(mut at) = next_significant(tokens, 0) else {
    return false;
  };
  if !matches!(tokens.get(at), Some(Tok::Ident(_))) {
    return false;
  }
  at += 1;
  if let Some(bracket) = next_significant(tokens, at)
    && matches!(tokens.get(bracket), Some(Tok::Sym('[')))
  {
    let Some(close) = closing_delimiter(tokens, bracket, '[', ']') else {
      return false;
    };
    at = close + 1;
  }
  if let Some(dot) = next_significant(tokens, at)
    && matches!(tokens.get(dot), Some(Tok::Sym('.')))
  {
    let Some(comp) = next_significant(tokens, dot + 1) else {
      return false;
    };
    let Tok::Ident(name) = &tokens[comp] else {
      return false;
    };
    if name.len() != 1 || !"xyzwrgbastpq".contains(name) {
      return false;
    }
    at = comp + 1;
  }
  next_significant(tokens, at).is_none()
}

fn depth_zero_comma(tokens: &[Tok]) -> bool {
  let mut depth = 0i32;
  for token in tokens {
    match token {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      Tok::Sym(',') if depth == 0 => return true,
      _ => {}
    }
  }
  false
}

struct Vec4Names {
  vars: HashSet<String>,
  fns: HashSet<String>,
}

fn collect_vec4_names(tokens: &[Tok]) -> Vec4Names {
  let mut names = Vec4Names {
    vars: HashSet::new(),
    fns: HashSet::new(),
  };
  let mut brace = 0i32;
  let mut struct_depth: Option<i32> = None;
  let mut index = 0;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Sym('{') => {
        brace += 1;
        if struct_depth.is_none() && opens_struct(tokens, index) {
          struct_depth = Some(brace);
        }
        index += 1;
      }
      Tok::Sym('}') => {
        if struct_depth == Some(brace) {
          struct_depth = None;
        }
        brace = brace.saturating_sub(1);
        index += 1;
      }
      Tok::Ident(name)
        if name == "vec4"
          && struct_depth.is_none()
          && !prev_code(tokens, index)
            .is_some_and(|at| matches!(tokens[at], Tok::Sym('.'))) =>
      {
        index = record_vec4(tokens, index, &mut names);
      }
      _ => index += 1,
    }
  }
  names
}

fn opens_struct(tokens: &[Tok], brace: usize) -> bool {
  let Some(prev) = prev_code(tokens, brace) else {
    return false;
  };
  if matches!(&tokens[prev], Tok::Ident(name) if name == "struct") {
    return true;
  }
  let Tok::Ident(_) = &tokens[prev] else {
    return false;
  };
  prev_code(tokens, prev).is_some_and(
    |before| matches!(&tokens[before], Tok::Ident(name) if name == "struct"),
  )
}

fn record_vec4(tokens: &[Tok], vec4_at: usize, names: &mut Vec4Names) -> usize {
  let Some(name_at) = next_significant(tokens, vec4_at + 1) else {
    return vec4_at + 1;
  };
  let Tok::Ident(name) = &tokens[name_at] else {
    return vec4_at + 1;
  };
  let Some(after) = next_significant(tokens, name_at + 1) else {
    names.vars.insert(name.clone());
    return name_at + 1;
  };
  if matches!(tokens[after], Tok::Sym('(')) {
    names.fns.insert(name.clone());
    return name_at + 1;
  }
  let mut name_at = name_at;
  loop {
    let Tok::Ident(name) = &tokens[name_at] else {
      return name_at;
    };
    let after = next_significant(tokens, name_at + 1);
    if !after.is_some_and(|at| matches!(tokens[at], Tok::Sym('['))) {
      names.vars.insert(name.clone());
    }
    let mut depth = 0i32;
    let mut cursor = name_at + 1;
    let mut comma = false;
    while cursor < tokens.len() {
      match &tokens[cursor] {
        Tok::Sym('(' | '[') => depth += 1,
        Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
        Tok::Sym(',') if depth == 0 => {
          comma = true;
          cursor += 1;
          break;
        }
        Tok::Sym(';' | '{' | '}') if depth == 0 => {
          return cursor;
        }
        _ => {}
      }
      cursor += 1;
    }
    if !comma {
      return cursor;
    }
    let Some(next) = next_significant(tokens, cursor) else {
      return cursor;
    };
    if !matches!(tokens[next], Tok::Ident(_)) {
      return next;
    }
    name_at = next;
  }
}

struct MatrixTake {
  type_name: &'static str,
  width: u8,
  take: u8,
}

fn lower_wide_matrix_constructors(
  tokens: &[Tok],
  language: &Language,
  plan: &Plan,
) -> Result<(Vec<Tok>, String), String> {
  let declared = resolve_declarations(tokens, &plan.structs);
  let types = ValueTypes::new(tokens, &declared, plan);
  let mut macros = syntax_macros(language.draw_buffers);
  if language.derivative_macro {
    macros.insert("GL_OES_standard_derivatives".to_string(), object_macro("1"));
  }
  if language.texture_lod_macro {
    macros.insert("GL_EXT_shader_texture_lod".to_string(), object_macro("1"));
  }
  if language.frag_depth_macro {
    macros.insert("GL_EXT_frag_depth".to_string(), object_macro("1"));
  }
  let mut conds = Vec::new();
  let mut scopes = vec![HashMap::<String, Bound>::new()];
  let mut loops = Vec::new();
  let struct_names = HashSet::new();
  let mut paren = 0i32;
  let mut helpers: HashMap<String, String> = HashMap::new();
  let mut helper_source = String::new();
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  while index < tokens.len() {
    if let Tok::Line(text) = &tokens[index] {
      apply_directive(text, &mut macros, &mut conds)?;
      out.push(tokens[index].clone());
      index += 1;
      continue;
    }
    let live = cond_live(&conds);
    if live {
      track_scope(
        tokens,
        index,
        &mut scopes,
        &mut loops,
        &struct_names,
        false,
      )?;
    }
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') if paren > 0 => paren -= 1,
      Tok::Ident(_)
        if live && paren == 0 && !previous_qualifier(tokens, index) =>
      {
        note_declaration(
          tokens,
          index,
          &mut scopes,
          false,
          false,
          &struct_names,
        )?;
      }
      _ => {}
    }
    if live
      && let Some(parts) = wide_matrix_parts(tokens, index, &scopes, &types)
    {
      let name = wide_matrix_helper(&mut helpers, &mut helper_source, &parts);
      out.push(Tok::Ident(name));
      index += 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  Ok((out, helper_source))
}

fn wide_matrix_parts(
  tokens: &[Tok],
  index: usize,
  scopes: &[HashMap<String, Bound>],
  types: &ValueTypes<'_>,
) -> Option<(String, Vec<MatrixTake>)> {
  if !matrix_type_name(tokens, index) {
    return None;
  }
  let Tok::Ident(matrix) = &tokens[index] else {
    return None;
  };
  let TypeKind::Matrix { columns, rows } = classify_type(matrix)? else {
    return None;
  };
  let open = next_significant(tokens, index + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  let args = constructor_args(tokens, open)?;
  if args.len() < 2 {
    return None;
  }
  let mut remaining = columns.saturating_mul(rows);
  let mut parts = Vec::new();
  let mut partial = false;
  for (start, end) in args {
    if remaining == 0 {
      return None;
    }
    let shape = arg_result_shape(tokens, start, end, scopes)
      .or_else(|| types.shape(start, end))?;
    let type_name = shape_type_name(shape)?;
    let take = shape.size.min(remaining);
    partial |= take < shape.size;
    remaining -= take;
    parts.push(MatrixTake {
      type_name,
      width: shape.size,
      take,
    });
  }
  if remaining != 0 || !partial {
    return None;
  }
  Some((matrix.clone(), parts))
}

/// `mat2`, or `mat2x3` for two columns of three rows.
fn matrix_name(columns: u8, rows: u8) -> String {
  if columns == rows {
    format!("mat{columns}")
  } else {
    format!("mat{columns}x{rows}")
  }
}

/// Types of expressions by declaration: a variable, a uniform, a call of a
/// constructor or a user function, an element, a field, a swizzle, and
/// arithmetic of scalars and vectors.
struct ValueTypes<'a> {
  tokens: &'a [Tok],
  declared: &'a Declarations,
  plan: &'a Plan,
  /// Declaration ids of arrays.
  arrays: HashSet<usize>,
}

impl<'a> ValueTypes<'a> {
  fn new(
    tokens: &'a [Tok],
    declared: &'a Declarations,
    plan: &'a Plan,
  ) -> Self {
    let mut seen = HashSet::new();
    let mut arrays = HashSet::new();
    for (at, found) in declared.uses.iter().enumerate() {
      let Some(found) = found else {
        continue;
      };
      // The first token of a declaration is its declarator.
      if seen.insert(found.id)
        && (next_significant(tokens, at + 1)
          .is_some_and(|next| matches!(tokens[next], Tok::Sym('[')))
          || prev_significant(tokens, at)
            .is_some_and(|prev| matches!(tokens[prev], Tok::Sym(']'))))
      {
        arrays.insert(found.id);
      }
    }
    Self {
      tokens,
      declared,
      plan,
      arrays,
    }
  }

  /// A scalar bool variable, field, element, or call.
  fn is_bool(&self, start: usize, end: usize) -> bool {
    !depth_zero_comma(&self.tokens[start..end])
      && self
        .value(start, end)
        .is_some_and(|(type_name, array)| type_name == "bool" && !array)
  }

  fn shape(&self, start: usize, end: usize) -> Option<ExprShape> {
    let (type_name, array) = self.value(start, end)?;
    if array {
      return None;
    }
    classify_type(&type_name).and_then(shape_of)
  }

  /// The type name of `tokens[start..end]`, and whether it is an array.
  fn value(&self, start: usize, end: usize) -> Option<(String, bool)> {
    let tokens = self.tokens;
    let first = next_significant(tokens, start).filter(|at| *at < end)?;
    let last = (start..end)
      .rev()
      .find(|at| !matches!(tokens[*at], Tok::Space(_) | Tok::Line(_)))?;
    if matches!(tokens[first], Tok::Sym('('))
      && matching_close(tokens, first) == Some(last)
    {
      return self.value(first + 1, last);
    }
    if let Some(op) = self.split_operator(first, last + 1) {
      let (left, left_array) = self.value(first, op)?;
      let (right, right_array) = self.value(op + 1, last + 1)?;
      if left_array || right_array {
        return None;
      }
      let left_kind = classify_type(&left)?;
      let right_kind = classify_type(&right)?;
      let multiply = matches!(tokens[op], Tok::Sym('*'));
      return match (left_kind, right_kind) {
        (
          TypeKind::Scalar(_),
          TypeKind::Vector { .. } | TypeKind::Matrix { .. },
        ) => Some((right, false)),
        (
          TypeKind::Vector { .. } | TypeKind::Matrix { .. },
          TypeKind::Scalar(_),
        ) => Some((left, false)),
        // A linear-algebra product: `m * m`, `m * v`, and `v * m`.
        (
          TypeKind::Matrix { columns, rows },
          TypeKind::Matrix {
            columns: right_columns,
            rows: right_rows,
          },
        ) if multiply && columns == right_rows => {
          Some((matrix_name(right_columns, rows), false))
        }
        (
          TypeKind::Matrix { columns, rows },
          TypeKind::Vector {
            scalar: Scalar::Float,
            size,
          },
        ) if multiply && columns == size => Some((format!("vec{rows}"), false)),
        (
          TypeKind::Vector {
            scalar: Scalar::Float,
            size,
          },
          TypeKind::Matrix { columns, rows },
        ) if multiply && rows == size => Some((format!("vec{columns}"), false)),
        _ if left == right => Some((left, false)),
        _ => None,
      };
    }
    if matches!(tokens[first], Tok::Sym('-' | '+'))
      && !same_adjacent(tokens, first)
    {
      return self.value(first + 1, last + 1);
    }
    let (mut type_name, mut array, mut cursor) = self.primary(first)?;
    while cursor <= last {
      let at = next_significant(tokens, cursor).filter(|at| *at <= last)?;
      match &tokens[at] {
        Tok::Sym('[') => {
          let close = matching_bracket(tokens, at)?;
          if array {
            array = false;
          } else {
            type_name = match classify_type(&type_name)? {
              TypeKind::Vector { scalar, .. } => {
                shape_type_name(ExprShape { scalar, size: 1 })?.to_string()
              }
              TypeKind::Matrix { rows, .. } => column_type(rows).to_string(),
              _ => return None,
            };
          }
          cursor = close + 1;
        }
        Tok::Sym('.') => {
          let field_at = next_significant(tokens, at + 1)?;
          let Tok::Ident(field) = &tokens[field_at] else {
            return None;
          };
          if array {
            return None;
          }
          if let Some(def) =
            self.plan.structs.iter().find(|def| def.name == type_name)
          {
            if def
              .fields
              .iter()
              .any(|stored| stored.name == *field && stored.columns > 0)
            {
              return None;
            }
            let found = struct_field_types(&def.source)
              .into_iter()
              .find(|candidate| candidate.name == *field)?;
            type_name = found.type_name;
            array = found.count.is_some();
          } else {
            let Some(TypeKind::Vector { scalar, .. }) =
              classify_type(&type_name)
            else {
              return None;
            };
            let size = swizzle_width(field)?;
            type_name =
              shape_type_name(ExprShape { scalar, size })?.to_string();
          }
          cursor = field_at + 1;
        }
        _ => return None,
      }
    }
    Some((type_name, array))
  }

  /// A variable, a uniform, a literal, or a call, and the token after it.
  fn primary(&self, at: usize) -> Option<(String, bool, usize)> {
    let tokens = self.tokens;
    match &tokens[at] {
      Tok::Num(text) => {
        let unsigned = matches!(
          tokens.get(at + 1),
          Some(Tok::Ident(suffix)) if suffix == "u" || suffix == "U"
        );
        let type_name = if unsigned {
          "uint"
        } else if is_float_literal(text) {
          "float"
        } else {
          "int"
        };
        Some((type_name.to_string(), false, at + 1 + usize::from(unsigned)))
      }
      Tok::Ident(name) => {
        if let Some(open) = next_significant(tokens, at + 1)
          && matches!(tokens[open], Tok::Sym('('))
        {
          let close = matching_close(tokens, open)?;
          let type_name = if classify_type(name).is_some()
            || self.plan.structs.iter().any(|def| def.name == *name)
          {
            name.clone()
          } else {
            self.declared.functions.get(name)?.clone()
          };
          return Some((type_name, false, close + 1));
        }
        if let Some(Some(found)) = self.declared.uses.get(at) {
          return Some((
            found.type_name.clone(),
            self.arrays.contains(&found.id),
            at + 1,
          ));
        }
        let member = self
          .plan
          .members
          .iter()
          .find(|member| member.name == *name)?;
        Some((member.type_name.clone(), member.array, at + 1))
      }
      _ => None,
    }
  }

  /// The last top-level `+` or `-`, else the last `*` or `/`.
  fn split_operator(&self, start: usize, end: usize) -> Option<usize> {
    let tokens = self.tokens;
    let mut depth = 0i32;
    let mut additive = None;
    let mut multiplicative = None;
    for at in start..end {
      match &tokens[at] {
        Tok::Sym('(' | '[') => depth += 1,
        Tok::Sym(')' | ']') => depth -= 1,
        Tok::Sym(
          '?' | ':' | ',' | '<' | '>' | '=' | '!' | '&' | '|' | '^' | '%',
        ) if depth == 0 => {
          return None;
        }
        Tok::Sym(op @ ('+' | '-' | '*' | '/'))
          if depth == 0
            && at > start
            && !same_adjacent(tokens, at)
            && follows_expression(tokens, at) =>
        {
          if matches!(op, '+' | '-') {
            additive = Some(at);
          } else {
            multiplicative = Some(at);
          }
        }
        _ => {}
      }
    }
    additive.or(multiplicative)
  }
}

fn wide_matrix_helper(
  helpers: &mut HashMap<String, String>,
  source: &mut String,
  call: &(String, Vec<MatrixTake>),
) -> String {
  let (matrix, parts) = call;
  let mut key = matrix.clone();
  for part in parts {
    key.push('|');
    key.push_str(part.type_name);
    key.push(':');
    key.push_str(&part.take.to_string());
  }
  if let Some(name) = helpers.get(&key) {
    return name.clone();
  }
  let name = format!("yz_mat_ctor_{}", helpers.len());
  source.push_str(matrix);
  source.push(' ');
  source.push_str(&name);
  source.push('(');
  for (index, part) in parts.iter().enumerate() {
    if index > 0 {
      source.push_str(", ");
    }
    source.push_str(part.type_name);
    source.push(' ');
    source.push('a');
    source.push_str(&index.to_string());
  }
  source.push_str(") { return ");
  source.push_str(matrix);
  source.push('(');
  for (index, part) in parts.iter().enumerate() {
    if index > 0 {
      source.push_str(", ");
    }
    source.push('a');
    source.push_str(&index.to_string());
    if part.take < part.width {
      source.push('.');
      for field in ["x", "y", "z", "w"].into_iter().take(part.take as usize) {
        source.push_str(field);
      }
    }
  }
  source.push_str("); }\n");
  helpers.insert(key, name.clone());
  name
}

fn lower_mat2_from_vec4(tokens: &[Tok]) -> (Vec<Tok>, bool) {
  let names = collect_vec4_names(tokens);
  let mut out = Vec::with_capacity(tokens.len());
  let mut used = false;
  let mut index = 0;
  while index < tokens.len() {
    if mat2_name(tokens, index)
      && let Some(open) = next_significant(tokens, index + 1)
      && matches!(tokens.get(open), Some(Tok::Sym('(')))
      && let Some(close) = closing_delimiter(tokens, open, '(', ')')
      && !depth_zero_comma(&tokens[open + 1..close])
      && expr_is_vec4(&tokens[open + 1..close], &names)
    {
      used = true;
      out.push(Tok::Ident("yz_mat2_from_vec4".to_string()));
      out.extend_from_slice(&tokens[index + 1..=close]);
      index = close + 1;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  (out, used)
}

fn mat2_name(tokens: &[Tok], index: usize) -> bool {
  let Tok::Ident(name) = &tokens[index] else {
    return false;
  };
  matches!(name.as_str(), "mat2" | "mat2x2")
    && !prev_significant(tokens, index)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
}

fn expr_is_vec4(tokens: &[Tok], names: &Vec4Names) -> bool {
  let tokens = strip_wrapping_parens(tokens);
  if call_covers(tokens, "vec4") {
    return true;
  }
  if whole_ident(tokens).is_some_and(|name| names.vars.contains(name)) {
    return true;
  }
  if whole_call(tokens).is_some_and(|name| names.fns.contains(name)) {
    return true;
  }
  if let Some(arg) = componentwise_arg(tokens) {
    return expr_is_vec4(arg, names);
  }
  if trailing_vec4_swizzle(tokens) {
    return true;
  }
  arithmetic_has_vec4(tokens, names)
}

fn whole_ident(tokens: &[Tok]) -> Option<&str> {
  let tokens = strip_wrapping_parens(tokens);
  let at = next_significant(tokens, 0)?;
  let Tok::Ident(name) = &tokens[at] else {
    return None;
  };
  next_significant(tokens, at + 1).is_none().then_some(name)
}

fn whole_call(tokens: &[Tok]) -> Option<&str> {
  let tokens = strip_wrapping_parens(tokens);
  let at = next_significant(tokens, 0)?;
  let Tok::Ident(name) = &tokens[at] else {
    return None;
  };
  let open = next_significant(tokens, at + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  let close = closing_delimiter(tokens, open, '(', ')')?;
  next_significant(tokens, close + 1)
    .is_none()
    .then_some(name)
}

fn call_covers(tokens: &[Tok], name: &str) -> bool {
  let tokens = strip_wrapping_parens(tokens);
  let Some(at) = next_significant(tokens, 0) else {
    return false;
  };
  let Tok::Ident(found) = &tokens[at] else {
    return false;
  };
  if found != name {
    return false;
  }
  let Some(open) = next_significant(tokens, at + 1) else {
    return false;
  };
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return false;
  }
  let Some(close) = closing_delimiter(tokens, open, '(', ')') else {
    return false;
  };
  next_significant(tokens, close + 1).is_none()
}

fn componentwise_arg(tokens: &[Tok]) -> Option<&[Tok]> {
  let tokens = strip_wrapping_parens(tokens);
  let at = next_significant(tokens, 0)?;
  let Tok::Ident(name) = &tokens[at] else {
    return None;
  };
  if !preserves_vector(name) {
    return None;
  }
  let open = next_significant(tokens, at + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  let close = closing_delimiter(tokens, open, '(', ')')?;
  if next_significant(tokens, close + 1).is_some()
    || depth_zero_comma(&tokens[open + 1..close])
  {
    return None;
  }
  Some(&tokens[open + 1..close])
}

fn preserves_vector(name: &str) -> bool {
  matches!(
    name,
    "cos"
      | "sin"
      | "tan"
      | "asin"
      | "acos"
      | "atan"
      | "radians"
      | "degrees"
      | "exp"
      | "log"
      | "exp2"
      | "log2"
      | "sqrt"
      | "inversesqrt"
      | "abs"
      | "sign"
      | "floor"
      | "ceil"
      | "fract"
      | "normalize"
  )
}

fn trailing_vec4_swizzle(tokens: &[Tok]) -> bool {
  let tokens = strip_wrapping_parens(tokens);
  let mut last = None;
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      _ if depth == 0 && !matches!(token, Tok::Space(_)) => {
        last = Some(index);
      }
      _ => {}
    }
  }
  let Some(field) = last else {
    return false;
  };
  let Tok::Ident(name) = &tokens[field] else {
    return false;
  };
  vec4_swizzle(name)
    && prev_significant(tokens, field)
      .is_some_and(|dot| matches!(tokens[dot], Tok::Sym('.')))
}

fn vec4_swizzle(name: &str) -> bool {
  name.len() == 4
    && (name.bytes().all(|byte| b"xyzw".contains(&byte))
      || name.bytes().all(|byte| b"rgba".contains(&byte))
      || name.bytes().all(|byte| b"stpq".contains(&byte)))
}

fn arithmetic_has_vec4(tokens: &[Tok], names: &Vec4Names) -> bool {
  let mut depth = 0i32;
  let mut splits = vec![0usize];
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      _ if depth == 0 && binary_arith_at(tokens, index) => {
        splits.push(index);
      }
      _ => {}
    }
  }
  if splits.len() == 1 {
    return false;
  }
  splits.push(tokens.len());
  splits.windows(2).any(|window| {
    let start = if window[0] == 0 { 0 } else { window[0] + 1 };
    expr_is_vec4(&tokens[start..window[1]], names)
  })
}

fn binary_arith_at(tokens: &[Tok], index: usize) -> bool {
  match tokens.get(index) {
    Some(Tok::Sym('*' | '/')) => {
      !matches!(tokens.get(index + 1), Some(Tok::Sym('=')))
    }
    Some(Tok::Sym('+' | '-')) => {
      if matches!(tokens.get(index + 1), Some(Tok::Sym('+' | '-' | '='))) {
        return false;
      }
      let Some(prev) = prev_significant(tokens, index) else {
        return false;
      };
      !matches!(
        tokens[prev],
        Tok::Sym(
          '('
            | ','
            | '='
            | '+'
            | '-'
            | '*'
            | '/'
            | '!'
            | '<'
            | '>'
            | '?'
            | ':'
            | '&'
            | '|'
            | '^'
            | '~'
            | '{'
        )
      )
    }
    _ => false,
  }
}

#[derive(Clone, Copy, Default)]
struct ScalarGeom {
  dot: bool,
  normalize: bool,
  faceforward: bool,
  reflect: bool,
  refract: bool,
}

impl ScalarGeom {
  fn merge(&mut self, other: Self) {
    self.dot |= other.dot;
    self.normalize |= other.normalize;
    self.faceforward |= other.faceforward;
    self.reflect |= other.reflect;
    self.refract |= other.refract;
  }

  fn source(self) -> String {
    let mut out = String::new();
    if self.dot {
      out.push_str(SCALAR_DOT);
    }
    if self.normalize {
      out.push_str(SCALAR_NORMALIZE);
    }
    if self.faceforward {
      out.push_str(SCALAR_FACEFORWARD);
    }
    if self.reflect {
      out.push_str(SCALAR_REFLECT);
    }
    if self.refract {
      out.push_str(SCALAR_REFRACT);
    }
    out
  }
}

fn lower_scalar_geometry(tokens: Vec<Tok>, plan: &Plan) -> (Vec<Tok>, String) {
  let (mut floats, mut vectors) = float_and_vector_names(&tokens);
  // A uniform is declared in the plan, not in the token stream.
  for member in plan.members.iter().filter(|member| !member.array) {
    match member.ty {
      TypeKind::Scalar(Scalar::Float) => {
        floats.insert(member.name.clone());
      }
      TypeKind::Vector {
        scalar: Scalar::Float,
        ..
      } => {
        vectors.insert(member.name.clone());
      }
      _ => {}
    }
  }
  let (out, used) = rewrite_scalar_geometry(&tokens, &floats, &vectors, false);
  (out, used.source())
}

/// `inline` is set inside a `const` declaration, where a helper call is
/// not a constant expression.
fn rewrite_scalar_geometry(
  tokens: &[Tok],
  floats: &HashSet<String>,
  vectors: &HashSet<String>,
  inline: bool,
) -> (Vec<Tok>, ScalarGeom) {
  let mut out = Vec::with_capacity(tokens.len());
  let mut used = ScalarGeom::default();
  let mut index = 0;
  // A `const` qualifier starts a declaration whose initializers end at
  // `;`. One on a parameter ends at the body's `{`.
  let mut in_const = inline;
  while index < tokens.len() {
    match &tokens[index] {
      Tok::Ident(word) if word == "const" => in_const = true,
      Tok::Sym(';' | '{') if !inline => in_const = false,
      _ => {}
    }
    if let Some((call, next, call_used)) =
      scalar_geometry_call(tokens, index, floats, vectors, in_const)
    {
      out.extend(call);
      used.merge(call_used);
      index = next;
      continue;
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  (out, used)
}

fn scalar_geometry_call(
  tokens: &[Tok],
  index: usize,
  floats: &HashSet<String>,
  vectors: &HashSet<String>,
  inline: bool,
) -> Option<(Vec<Tok>, usize, ScalarGeom)> {
  let Tok::Ident(name) = &tokens[index] else {
    return None;
  };
  let (kind, helper, arity) = geometry_kind(name)?;
  if prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
  {
    return None;
  }
  let open = next_significant(tokens, index + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  let (args, end) = split_call_args(tokens, open).ok()?;
  let mut used = ScalarGeom::default();
  let mut rewritten = Vec::with_capacity(args.len());
  for arg in &args {
    let (next, arg_used) =
      rewrite_scalar_geometry(arg, floats, vectors, inline);
    used.merge(arg_used);
    rewritten.push(next);
  }
  let scalar = args.len() == arity
    && rewritten
      .iter()
      .all(|arg| expr_is_scalar(arg, floats, vectors));
  if scalar && inline {
    let text = inline_geometry(kind, &rewritten);
    return Some((tokenize(&text).ok()?, end, used));
  }
  let mut call = Vec::new();
  if scalar {
    mark_geometry(&mut used, kind);
    call.push(Tok::Ident(helper.to_string()));
  } else {
    call.push(tokens[index].clone());
  }
  call.push(Tok::Sym('('));
  for (slot, arg) in rewritten.into_iter().enumerate() {
    if slot > 0 {
      call.push(Tok::Sym(','));
    }
    call.extend(arg);
  }
  call.push(Tok::Sym(')'));
  Some((call, end, used))
}

/// The scalar form as one constant expression. naga does not fold `?:`,
/// so a choice is a `step`. An argument may appear more than once, which a
/// constant expression allows.
fn inline_geometry(kind: GeomKind, args: &[Vec<Tok>]) -> String {
  let arg = |at: usize| format!("({})", emit_tokens(&args[at]).trim());
  match kind {
    GeomKind::Dot => format!("({} * {})", arg(0), arg(1)),
    GeomKind::Normalize => format!("({} / abs{})", arg(0), arg(0)),
    GeomKind::FaceForward => format!(
      "({} * (1.0 - 2.0 * step(0.0, {} * {})))",
      arg(0),
      arg(2),
      arg(1)
    ),
    GeomKind::Reflect => {
      format!("({i} - 2.0 * {n} * {i} * {n})", i = arg(0), n = arg(1))
    }
    GeomKind::Refract => {
      let (i, n, eta) = (arg(0), arg(1), arg(2));
      let d = format!("({n} * {i})");
      let k = format!("(1.0 - {eta} * {eta} * (1.0 - {d} * {d}))");
      format!(
        "(step(0.0, {k}) * ({eta} * {i} - ({eta} * {d} + sqrt(max({k}, 0.0))) * {n}))"
      )
    }
  }
}

#[derive(Clone, Copy)]
enum GeomKind {
  Dot,
  Normalize,
  FaceForward,
  Reflect,
  Refract,
}

fn geometry_kind(name: &str) -> Option<(GeomKind, &'static str, usize)> {
  match name {
    "dot" => Some((GeomKind::Dot, "yz_dot_scalar", 2)),
    "normalize" => Some((GeomKind::Normalize, "yz_normalize_scalar", 1)),
    "faceforward" => Some((GeomKind::FaceForward, "yz_faceforward_scalar", 3)),
    "reflect" => Some((GeomKind::Reflect, "yz_reflect_scalar", 2)),
    "refract" => Some((GeomKind::Refract, "yz_refract_scalar", 3)),
    _ => None,
  }
}

fn mark_geometry(used: &mut ScalarGeom, kind: GeomKind) {
  match kind {
    GeomKind::Dot => used.dot = true,
    GeomKind::Normalize => used.normalize = true,
    GeomKind::FaceForward => used.faceforward = true,
    GeomKind::Reflect => used.reflect = true,
    GeomKind::Refract => used.refract = true,
  }
}

fn expr_is_scalar(
  tokens: &[Tok],
  floats: &HashSet<String>,
  vectors: &HashSet<String>,
) -> bool {
  let tokens = strip_wrapping_parens(tokens);
  if tokens.is_empty() {
    return false;
  }
  if let Some(rest) = strip_unary_arith(tokens) {
    return expr_is_scalar(rest, floats, vectors);
  }
  if whole_float_literal(tokens) {
    return true;
  }
  if whole_ident(tokens).is_some_and(|name| floats.contains(name)) {
    return true;
  }
  if whole_scalar_swizzle(tokens, vectors) {
    return true;
  }
  if scalar_call(tokens, floats, vectors) {
    return true;
  }
  arithmetic_is_scalar(tokens, floats, vectors)
}

fn strip_unary_arith(tokens: &[Tok]) -> Option<&[Tok]> {
  let at = next_significant(tokens, 0)?;
  if matches!(tokens[at], Tok::Sym('+' | '-'))
    && !matches!(tokens.get(at + 1), Some(Tok::Sym('+' | '-' | '=')))
  {
    return Some(&tokens[at + 1..]);
  }
  None
}

fn whole_float_literal(tokens: &[Tok]) -> bool {
  let Some(at) = next_significant(tokens, 0) else {
    return false;
  };
  let Tok::Num(text) = &tokens[at] else {
    return false;
  };
  next_significant(tokens, at + 1).is_none() && is_float_literal(text)
}

fn whole_scalar_swizzle(tokens: &[Tok], vectors: &HashSet<String>) -> bool {
  let mut depth = 0i32;
  let mut dot = None;
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      Tok::Sym('.') if depth == 0 => dot = Some(index),
      _ => {}
    }
  }
  let Some(dot) = dot else {
    return false;
  };
  let Some(field) = next_significant(tokens, dot + 1) else {
    return false;
  };
  let Tok::Ident(name) = &tokens[field] else {
    return false;
  };
  name.len() == 1
    && name.bytes().all(|byte| b"xyzwrgbastpq".contains(&byte))
    && next_significant(tokens, field + 1).is_none()
    && vector_base(&tokens[..dot], vectors)
}

fn vector_base(tokens: &[Tok], vectors: &HashSet<String>) -> bool {
  let tokens = strip_wrapping_parens(tokens);
  if whole_ident(tokens).is_some_and(|name| vectors.contains(name)) {
    return true;
  }
  call_covers(tokens, "vec2")
    || call_covers(tokens, "vec3")
    || call_covers(tokens, "vec4")
}

fn scalar_call(
  tokens: &[Tok],
  floats: &HashSet<String>,
  vectors: &HashSet<String>,
) -> bool {
  let Some(name) = whole_call(tokens) else {
    return false;
  };
  if matches!(
    name,
    "yz_dot_scalar"
      | "yz_normalize_scalar"
      | "yz_faceforward_scalar"
      | "yz_reflect_scalar"
      | "yz_refract_scalar"
  ) {
    return true;
  }
  if name != "float" && !preserves_vector(name) {
    return false;
  }
  let Some(at) = next_significant(tokens, 0) else {
    return false;
  };
  let Some(open) = next_significant(tokens, at + 1) else {
    return false;
  };
  let Some(close) = closing_delimiter(tokens, open, '(', ')') else {
    return false;
  };
  !depth_zero_comma(&tokens[open + 1..close])
    && expr_is_scalar(&tokens[open + 1..close], floats, vectors)
}

fn arithmetic_is_scalar(
  tokens: &[Tok],
  floats: &HashSet<String>,
  vectors: &HashSet<String>,
) -> bool {
  let mut depth = 0i32;
  let mut splits = vec![0usize];
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('(' | '[') => depth += 1,
      Tok::Sym(')' | ']') if depth > 0 => depth -= 1,
      _ if depth == 0 && binary_arith_at(tokens, index) => {
        splits.push(index);
      }
      _ => {}
    }
  }
  if splits.len() == 1 {
    return false;
  }
  splits.push(tokens.len());
  splits.windows(2).all(|window| {
    let start = if window[0] == 0 { 0 } else { window[0] + 1 };
    expr_is_scalar(&tokens[start..window[1]], floats, vectors)
  })
}

fn float_and_vector_names(
  tokens: &[Tok],
) -> (HashSet<String>, HashSet<String>) {
  let mut floats = HashSet::new();
  let mut vectors = HashSet::new();
  let mut index = 0;
  while index < tokens.len() {
    let Tok::Ident(name) = &tokens[index] else {
      index += 1;
      continue;
    };
    if prev_significant(tokens, index)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
    {
      index += 1;
      continue;
    }
    let float_type = name == "float";
    let vector_type = matches!(name.as_str(), "vec2" | "vec3" | "vec4");
    if !float_type && !vector_type {
      index += 1;
      continue;
    }
    if next_significant(tokens, index + 1)
      .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      index += 1;
      continue;
    }
    record_float_declarators(
      tokens,
      index,
      float_type,
      &mut floats,
      &mut vectors,
    );
    index += 1;
  }
  floats.retain(|name| !vectors.contains(name));
  vectors.retain(|name| !floats.contains(name));
  (floats, vectors)
}

fn record_float_declarators(
  tokens: &[Tok],
  type_at: usize,
  float_type: bool,
  floats: &mut HashSet<String>,
  vectors: &mut HashSet<String>,
) {
  let mut cursor = type_at + 1;
  loop {
    let Some(at) = next_significant(tokens, cursor) else {
      return;
    };
    let Tok::Ident(var) = &tokens[at] else {
      return;
    };
    if next_significant(tokens, at + 1)
      .is_some_and(|next| matches!(tokens[next], Tok::Sym('(')))
    {
      return;
    }
    if float_type {
      floats.insert(var.clone());
    } else {
      vectors.insert(var.clone());
    }
    cursor = at + 1;
    let mut depth = 0i32;
    let mut comma = false;
    while cursor < tokens.len() {
      match tokens[cursor] {
        Tok::Sym('(' | '[') => depth += 1,
        Tok::Sym(')' | ']') => depth -= 1,
        Tok::Sym(',') if depth == 0 => {
          comma = true;
          cursor += 1;
          break;
        }
        Tok::Sym(';') if depth == 0 => return,
        _ => {}
      }
      cursor += 1;
    }
    if !comma {
      return;
    }
  }
}

struct ParamKey {
  name: String,
  declared: String,
  structural: String,
}

struct ParsedOverload {
  name: String,
  name_at: usize,
  declared: Vec<String>,
  structural: Vec<String>,
  params: Vec<(String, String)>,
  /// Index of the body `{`, or the token after a prototype's `;`.
  resume: usize,
  body: bool,
}

struct CallSite {
  name: String,
  name_at: usize,
  args: Option<Vec<String>>,
}

fn lower_identical_struct_overloads(tokens: &[Tok], plan: &Plan) -> Vec<Tok> {
  let layouts = struct_layouts(&plan.structs);
  let mut scopes = vec![HashMap::<String, String>::new()];
  let mut pending: Option<Vec<(String, String)>> = None;
  let mut depth = 0i32;
  let mut at_stmt = true;
  let mut overloads = Vec::new();
  let mut calls = Vec::new();
  let mut seen = HashSet::new();
  let mut index = 0;
  while index < tokens.len() {
    if matches!(tokens[index], Tok::Space(_) | Tok::Line(_)) {
      index += 1;
      continue;
    }
    if matches!(tokens[index], Tok::Sym('{')) {
      depth += 1;
      let mut scope = HashMap::new();
      if let Some(params) = pending.take() {
        scope.extend(params);
      }
      scopes.push(scope);
      at_stmt = true;
      index += 1;
      continue;
    }
    if matches!(tokens[index], Tok::Sym('}')) {
      if scopes.len() > 1 {
        scopes.pop();
      }
      depth -= 1;
      pending = None;
      at_stmt = true;
      index += 1;
      continue;
    }
    if matches!(tokens[index], Tok::Sym(';')) {
      at_stmt = true;
      index += 1;
      continue;
    }
    if matches!(&tokens[index], Tok::Ident(name) if name == "else" || name == "do")
    {
      at_stmt = true;
      index += 1;
      continue;
    }
    if at_stmt
      && depth == 0
      && let Some(parsed) = try_function(tokens, index, &layouts)
    {
      if parsed.resume <= index {
        index += 1;
        continue;
      }
      if parsed.body {
        pending = Some(parsed.params);
      }
      overloads.push(ParsedOverload {
        name: parsed.name,
        name_at: parsed.name_at,
        declared: parsed.declared,
        structural: parsed.structural,
        params: Vec::new(),
        resume: parsed.resume,
        body: parsed.body,
      });
      index = parsed.resume;
      at_stmt = !parsed.body;
      continue;
    }
    if at_stmt
      && let Some((after, vars)) = try_declaration(tokens, index, &layouts)
      && after > index
    {
      if let Some(scope) = scopes.last_mut() {
        scope.extend(vars);
      }
      let mut cursor = index;
      while cursor < after {
        if let Some(site) = call_site(tokens, cursor, &scopes, plan, &layouts)
          && seen.insert(site.name_at)
        {
          calls.push(site);
        }
        cursor += 1;
      }
      index = after;
      at_stmt = true;
      continue;
    }
    if let Some(site) = call_site(tokens, index, &scopes, plan, &layouts)
      && seen.insert(site.name_at)
    {
      calls.push(site);
    }
    at_stmt = false;
    index += 1;
  }
  let renames = struct_overload_renames(&overloads, &calls, tokens, &layouts);
  if renames.is_empty() {
    return tokens.to_vec();
  }
  tokens
    .iter()
    .enumerate()
    .map(|(at, token)| match renames.get(&at) {
      Some(name) => Tok::Ident(name.clone()),
      None => token.clone(),
    })
    .collect()
}

fn struct_layouts(structs: &[StructDef]) -> HashMap<String, String> {
  let mut layouts = HashMap::new();
  for def in structs {
    let Ok(tokens) = tokenize(&def.source) else {
      continue;
    };
    let Some(open) = tokens
      .iter()
      .position(|token| matches!(token, Tok::Sym('{')))
    else {
      continue;
    };
    let Some(close) = closing_delimiter(&tokens, open, '{', '}') else {
      continue;
    };
    let Some(layout) = struct_field_layout(&tokens, open + 1, close, &layouts)
    else {
      continue;
    };
    layouts.insert(def.name.clone(), layout);
  }
  layouts
}

fn struct_field_layout(
  tokens: &[Tok],
  mut index: usize,
  end: usize,
  layouts: &HashMap<String, String>,
) -> Option<String> {
  let mut fields = Vec::new();
  while index < end {
    let at = next_code(tokens, index)?;
    if at >= end {
      break;
    }
    let type_at = skip_decl_qualifiers(tokens, at);
    if type_at >= end {
      break;
    }
    let type_name = ident_text(tokens, type_at)?;
    let base = field_structural(type_name, layouts)?;
    let (type_suffix, mut cursor) = array_suffix(tokens, type_at + 1, end);
    loop {
      let name_at = next_code(tokens, cursor)?;
      if name_at >= end {
        return None;
      }
      let field = ident_text(tokens, name_at)?.to_string();
      let (name_suffix, after) = array_suffix(tokens, name_at + 1, end);
      let mut structural = base.clone();
      structural.push_str(&type_suffix);
      structural.push_str(&name_suffix);
      fields.push(format!("{field}:{structural}"));
      let sep = next_code(tokens, after)?;
      if sep >= end {
        return None;
      }
      match tokens.get(sep) {
        Some(Tok::Sym(',')) => cursor = sep + 1,
        Some(Tok::Sym(';')) => {
          index = sep + 1;
          break;
        }
        _ => return None,
      }
    }
  }
  Some(fields.join(","))
}

fn field_structural(
  type_name: &str,
  layouts: &HashMap<String, String>,
) -> Option<String> {
  if classify_type(type_name).is_some() {
    return Some(type_name.to_string());
  }
  layouts
    .get(type_name)
    .map(|layout| format!("#{{{layout}}}"))
}

fn try_function(
  tokens: &[Tok],
  index: usize,
  layouts: &HashMap<String, String>,
) -> Option<ParsedOverload> {
  let type_at = skip_decl_qualifiers(tokens, index);
  let type_name = ident_text(tokens, type_at)?;
  if type_name != "void" && type_keys(type_name, layouts).is_none() {
    return None;
  }
  let (_, after_type) = array_suffix(tokens, type_at + 1, tokens.len());
  let name_at = next_code(tokens, after_type)?;
  let name = ident_text(tokens, name_at)?.to_string();
  if is_known_type(&name, layouts) || is_leading_decl_word(&name) {
    return None;
  }
  let open = next_code(tokens, name_at + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  let params = overload_params(tokens, open, layouts)?;
  let close = closing_delimiter(tokens, open, '(', ')')?;
  let after = next_code(tokens, close + 1)?;
  let body = matches!(tokens.get(after), Some(Tok::Sym('{')));
  if !body && !matches!(tokens.get(after), Some(Tok::Sym(';'))) {
    return None;
  }
  Some(ParsedOverload {
    name,
    name_at,
    declared: params.iter().map(|param| param.declared.clone()).collect(),
    structural: params
      .iter()
      .map(|param| param.structural.clone())
      .collect(),
    params: params
      .into_iter()
      .filter(|param| !param.name.is_empty())
      .map(|param| (param.name, param.declared))
      .collect(),
    resume: if body { after } else { after + 1 },
    body,
  })
}

fn overload_params(
  tokens: &[Tok],
  open: usize,
  layouts: &HashMap<String, String>,
) -> Option<Vec<ParamKey>> {
  let close = closing_delimiter(tokens, open, '(', ')')?;
  let mut params = Vec::new();
  let mut cursor = open + 1;
  if next_code(tokens, cursor) == Some(close) {
    return Some(params);
  }
  if let Some(void_at) = next_code(tokens, cursor)
    && ident_text(tokens, void_at) == Some("void")
    && next_code(tokens, void_at + 1) == Some(close)
  {
    return Some(params);
  }
  while cursor < close {
    if next_code(tokens, cursor) == Some(close) {
      break;
    }
    let type_at = skip_decl_qualifiers(tokens, cursor);
    if type_at >= close {
      return None;
    }
    let type_name = ident_text(tokens, type_at)?;
    let mut keys = type_keys(type_name, layouts)?;
    let (type_suffix, after_type) = array_suffix(tokens, type_at + 1, close);
    keys.0.push_str(&type_suffix);
    keys.1.push_str(&type_suffix);
    let name_at = next_code(tokens, after_type)?;
    let (param_name, after_name) =
      if let Some(name) = ident_text(tokens, name_at) {
        if is_leading_decl_word(name) {
          return None;
        }
        (name.to_string(), name_at + 1)
      } else if matches!(tokens.get(name_at), Some(Tok::Sym(',' | ')'))) {
        (String::new(), name_at)
      } else {
        return None;
      };
    let (name_suffix, after_brackets) = array_suffix(tokens, after_name, close);
    keys.0.push_str(&name_suffix);
    keys.1.push_str(&name_suffix);
    params.push(ParamKey {
      name: param_name,
      declared: keys.0,
      structural: keys.1,
    });
    let sep = next_code(tokens, after_brackets)?;
    match tokens.get(sep) {
      Some(Tok::Sym(',')) => cursor = sep + 1,
      Some(Tok::Sym(')')) => break,
      _ => return None,
    }
  }
  Some(params)
}

fn try_declaration(
  tokens: &[Tok],
  index: usize,
  layouts: &HashMap<String, String>,
) -> Option<(usize, Vec<(String, String)>)> {
  let type_at = skip_decl_qualifiers(tokens, index);
  let type_name = ident_text(tokens, type_at)?;
  let (mut declared, _) = type_keys(type_name, layouts)?;
  let (type_suffix, mut cursor) =
    array_suffix(tokens, type_at + 1, tokens.len());
  declared.push_str(&type_suffix);
  let mut vars = Vec::new();
  loop {
    let name_at = next_code(tokens, cursor)?;
    let name = ident_text(tokens, name_at)?.to_string();
    if is_leading_decl_word(&name) || is_known_type(&name, layouts) {
      return None;
    }
    let after_name = name_at + 1;
    if next_code(tokens, after_name)
      .is_some_and(|at| matches!(tokens.get(at), Some(Tok::Sym('('))))
    {
      return None;
    }
    let (name_suffix, after_brackets) =
      array_suffix(tokens, after_name, tokens.len());
    let mut var_type = declared.clone();
    var_type.push_str(&name_suffix);
    vars.push((name, var_type));
    let sep = next_code(tokens, after_brackets)?;
    match tokens.get(sep) {
      Some(Tok::Sym('=')) => {
        let end = decl_separator(tokens, sep + 1)?;
        match tokens.get(end) {
          Some(Tok::Sym(',')) => cursor = end + 1,
          Some(Tok::Sym(';')) => return Some((end + 1, vars)),
          _ => return None,
        }
      }
      Some(Tok::Sym(',')) => cursor = sep + 1,
      Some(Tok::Sym(';')) => return Some((sep + 1, vars)),
      _ => return None,
    }
  }
}

fn decl_separator(tokens: &[Tok], start: usize) -> Option<usize> {
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().skip(start) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth > 0 => depth -= 1,
      Tok::Sym(',' | ';') if depth == 0 => return Some(index),
      Tok::Line(_) => return None,
      _ => {}
    }
  }
  None
}

fn call_site(
  tokens: &[Tok],
  index: usize,
  scopes: &[HashMap<String, String>],
  plan: &Plan,
  layouts: &HashMap<String, String>,
) -> Option<CallSite> {
  let name = ident_text(tokens, index)?;
  if is_known_type(name, layouts) {
    return None;
  }
  if prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('.')))
  {
    return None;
  }
  let open = next_code(tokens, index + 1)?;
  if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
    return None;
  }
  Some(CallSite {
    name: name.to_string(),
    name_at: index,
    args: arg_types(tokens, open, scopes, plan, layouts),
  })
}

fn arg_types(
  tokens: &[Tok],
  open: usize,
  scopes: &[HashMap<String, String>],
  plan: &Plan,
  layouts: &HashMap<String, String>,
) -> Option<Vec<String>> {
  let close = closing_delimiter(tokens, open, '(', ')')?;
  let mut parts = Vec::new();
  let mut part = open + 1;
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate().take(close).skip(open + 1) {
    match token {
      Tok::Sym('(' | '[' | '{') => depth += 1,
      Tok::Sym(')' | ']' | '}') if depth > 0 => depth -= 1,
      Tok::Sym(',') if depth == 0 => {
        parts.push((part, index));
        part = index + 1;
      }
      _ => {}
    }
  }
  if parts.is_empty() && next_bounded(tokens, open + 1, close).is_none() {
    return Some(Vec::new());
  }
  parts.push((part, close));
  parts
    .into_iter()
    .map(|(start, end)| expr_type(tokens, start, end, scopes, plan, layouts))
    .collect()
}

fn expr_type(
  tokens: &[Tok],
  mut start: usize,
  mut end: usize,
  scopes: &[HashMap<String, String>],
  plan: &Plan,
  layouts: &HashMap<String, String>,
) -> Option<String> {
  loop {
    let at = next_bounded(tokens, start, end)?;
    if !matches!(tokens.get(at), Some(Tok::Sym('('))) {
      break;
    }
    let close = closing_delimiter(tokens, at, '(', ')')?;
    if close >= end || next_bounded(tokens, close + 1, end).is_some() {
      break;
    }
    start = at + 1;
    end = close;
  }
  let at = next_bounded(tokens, start, end)?;
  let name = ident_text(tokens, at)?;
  if let Some(open) = next_bounded(tokens, at + 1, end)
    && matches!(tokens.get(open), Some(Tok::Sym('(')))
    && let Some((declared, _)) = type_keys(name, layouts)
  {
    let close = closing_delimiter(tokens, open, '(', ')')?;
    if close < end && next_bounded(tokens, close + 1, end).is_none() {
      return Some(declared);
    }
    return None;
  }
  if next_bounded(tokens, at + 1, end).is_some() {
    return None;
  }
  lookup_declared(scopes, name, plan)
}

fn lookup_declared(
  scopes: &[HashMap<String, String>],
  name: &str,
  plan: &Plan,
) -> Option<String> {
  for scope in scopes.iter().rev() {
    if let Some(ty) = scope.get(name) {
      return Some(ty.clone());
    }
  }
  let member = plan.members.iter().find(|member| member.name == name)?;
  if member.array {
    return None;
  }
  Some(member.type_name.clone())
}

fn struct_overload_renames(
  overloads: &[ParsedOverload],
  calls: &[CallSite],
  tokens: &[Tok],
  layouts: &HashMap<String, String>,
) -> HashMap<usize, String> {
  let mut used = HashSet::new();
  for token in tokens {
    if let Tok::Ident(name) = token {
      used.insert(name.clone());
    }
  }
  for name in layouts.keys() {
    used.insert(name.clone());
  }
  let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
  for (index, overload) in overloads.iter().enumerate() {
    by_name.entry(&overload.name).or_default().push(index);
  }
  let mut renames = HashMap::new();
  for (name, indexes) in by_name {
    if indexes.len() < 2 {
      continue;
    }
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for &index in &indexes {
      groups
        .entry(overloads[index].structural.join("|"))
        .or_default()
        .push(index);
    }
    let mut assigned: HashMap<usize, String> = HashMap::new();
    let mut colliding = false;
    for group in groups.values() {
      let distinct = group
        .iter()
        .map(|&index| overloads[index].declared.join("|"))
        .collect::<HashSet<_>>();
      if distinct.len() < 2 {
        continue;
      }
      colliding = true;
      let mut by_declared: HashMap<String, String> = HashMap::new();
      for &index in group {
        let key = overloads[index].declared.join("|");
        let new_name = by_declared.entry(key).or_insert_with(|| {
          overload_ident(name, &overloads[index].declared, &mut used)
        });
        assigned.insert(index, new_name.clone());
      }
    }
    if !colliding {
      continue;
    }
    let mut call_renames = HashMap::new();
    let mut ok = true;
    for call in calls.iter().filter(|call| call.name == name) {
      let Some(args) = &call.args else {
        ok = false;
        break;
      };
      let mut targets = HashSet::new();
      for &index in &indexes {
        if overloads[index].declared == *args {
          let target = assigned
            .get(&index)
            .cloned()
            .unwrap_or_else(|| name.to_string());
          targets.insert(target);
        }
      }
      let Some(target) = targets.iter().next() else {
        ok = false;
        break;
      };
      if targets.len() != 1 {
        ok = false;
        break;
      }
      if target != name {
        call_renames.insert(call.name_at, target.clone());
      }
    }
    if !ok {
      continue;
    }
    for (index, new_name) in assigned {
      renames.insert(overloads[index].name_at, new_name);
    }
    renames.extend(call_renames);
  }
  renames
}

fn overload_ident(
  function: &str,
  declared: &[String],
  used: &mut HashSet<String>,
) -> String {
  let suffix = declared
    .iter()
    .map(|part| {
      part
        .chars()
        .map(|ch| {
          if ch.is_ascii_alphanumeric() || ch == '_' {
            ch
          } else {
            '_'
          }
        })
        .collect::<String>()
    })
    .collect::<Vec<_>>()
    .join("_");
  let mut name = format!("{function}_{suffix}");
  if ident_unavailable(&name, used) {
    name = format!("yz_{name}");
  }
  while ident_unavailable(&name, used) {
    name.push('_');
  }
  used.insert(name.clone());
  name
}

fn ident_unavailable(name: &str, used: &HashSet<String>) -> bool {
  used.contains(name)
    || classify_type(name).is_some()
    || is_leading_decl_word(name)
    || matches!(
      name,
      "void"
        | "struct"
        | "if"
        | "else"
        | "for"
        | "while"
        | "do"
        | "switch"
        | "case"
        | "default"
        | "return"
        | "discard"
        | "break"
        | "continue"
        | "precision"
        | "layout"
        | "main"
    )
    || name.starts_with("gl_")
}

fn type_keys(
  type_name: &str,
  layouts: &HashMap<String, String>,
) -> Option<(String, String)> {
  if classify_type(type_name).is_some() {
    let name = type_name.to_string();
    return Some((name.clone(), name));
  }
  let layout = layouts.get(type_name)?;
  Some((type_name.to_string(), format!("#{{{layout}}}")))
}

fn is_known_type(name: &str, layouts: &HashMap<String, String>) -> bool {
  name == "void" || classify_type(name).is_some() || layouts.contains_key(name)
}

fn is_leading_decl_word(name: &str) -> bool {
  name == "layout"
    || precision_word(name).is_some()
    || is_type_qualifier(name)
    || is_decl_qualifier(name)
}

fn skip_decl_qualifiers(tokens: &[Tok], mut index: usize) -> usize {
  loop {
    let Some(at) = next_code(tokens, index) else {
      return index;
    };
    let Some(name) = ident_text(tokens, at) else {
      return at;
    };
    if name == "layout" {
      let Some(open) = next_code(tokens, at + 1) else {
        return at;
      };
      if !matches!(tokens.get(open), Some(Tok::Sym('('))) {
        return at;
      }
      let Some(close) = closing_delimiter(tokens, open, '(', ')') else {
        return at;
      };
      index = close + 1;
      continue;
    }
    if !is_leading_decl_word(name) {
      return at;
    }
    index = at + 1;
  }
}

fn array_suffix(
  tokens: &[Tok],
  mut index: usize,
  end: usize,
) -> (String, usize) {
  let mut suffix = String::new();
  while index < end {
    let Some(bracket) = next_code(tokens, index) else {
      break;
    };
    if bracket >= end || !matches!(tokens.get(bracket), Some(Tok::Sym('['))) {
      break;
    }
    let Some(close) = closing_delimiter(tokens, bracket, '[', ']') else {
      break;
    };
    if close >= end {
      break;
    }
    suffix.push('[');
    suffix.push_str(&bare_text(&tokens[bracket + 1..close]));
    suffix.push(']');
    index = close + 1;
  }
  (suffix, index)
}

fn bare_text(tokens: &[Tok]) -> String {
  let mut text = String::new();
  for token in tokens {
    match token {
      Tok::Ident(value) | Tok::Num(value) => text.push_str(value),
      Tok::Sym(ch) => text.push(*ch),
      Tok::Space(_) | Tok::Line(_) => {}
    }
  }
  text
}

fn ident_text(tokens: &[Tok], index: usize) -> Option<&str> {
  match tokens.get(index) {
    Some(Tok::Ident(name)) => Some(name),
    _ => None,
  }
}

fn next_bounded(tokens: &[Tok], mut index: usize, end: usize) -> Option<usize> {
  while index < end {
    if !matches!(tokens[index], Tok::Space(_) | Tok::Line(_)) {
      return Some(index);
    }
    index += 1;
  }
  None
}

const ARITHMETIC_CHAIN: usize = 16;
const ARITHMETIC_MAX: usize = 256;

struct ChainOp {
  start: usize,
  end: usize,
}

/// A left-associative `+`, `-`, `*`, `/`, or `%` chain longer than
/// [`ARITHMETIC_CHAIN`] becomes one assignment per operator. More than
/// [`ARITHMETIC_MAX`] operators fails to compile.
fn lower_long_arithmetic(
  tokens: Vec<Tok>,
  plan: &Plan,
) -> Result<Vec<Tok>, String> {
  let arithmetic = tokens
    .iter()
    .filter(|token| matches!(token, Tok::Sym('+' | '-' | '*' | '/' | '%')))
    .count();
  if arithmetic <= ARITHMETIC_CHAIN {
    return Ok(tokens);
  }
  let functions = user_function_names(&tokens);
  let declared = resolve_declarations(&tokens, &plan.structs);
  let types = ValueTypes::new(&tokens, &declared, plan);
  let mut out = Vec::with_capacity(tokens.len());
  let mut index = 0;
  let mut paren = 0i32;
  let mut temps = 0u32;
  while index < tokens.len() {
    if paren == 0
      && plain_assign(&tokens, index)
      && let Some(next) = split_arithmetic(
        &tokens, index, &functions, &types, &mut temps, &mut out,
      )?
    {
      index = next;
      continue;
    }
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      _ => {}
    }
    out.push(tokens[index].clone());
    index += 1;
  }
  Ok(out)
}

/// Names of functions the shader defines or declares at global scope.
fn user_function_names(tokens: &[Tok]) -> HashSet<String> {
  let mut names = HashSet::new();
  let mut depth = 0i32;
  for (index, token) in tokens.iter().enumerate() {
    match token {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(name) if depth == 0 => {
        let typed = prev_code(tokens, index)
          .is_some_and(|at| matches!(tokens[at], Tok::Ident(_)));
        let call = next_code(tokens, index + 1)
          .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')));
        if typed && call {
          names.insert(name.clone());
        }
      }
      _ => {}
    }
  }
  names
}

fn calls_user_function(
  tokens: &[Tok],
  start: usize,
  end: usize,
  functions: &HashSet<String>,
) -> bool {
  (start..end).any(|index| {
    matches!(&tokens[index], Tok::Ident(name) if functions.contains(name))
      && next_code(tokens, index + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
  })
}

/// Where the statement being written to `out` starts, when that statement
/// is the unbraced body of an `if`, `else`, `for`, `while`, or `do`.
fn unbraced_body_start(out: &[Tok]) -> Option<usize> {
  let mut parens = 0i32;
  let mut cut = out.len();
  while cut > 0 {
    match out[cut - 1] {
      Tok::Sym(')') => parens += 1,
      Tok::Sym('(') => parens -= 1,
      Tok::Sym(';' | '{' | '}') if parens == 0 => break,
      _ => {}
    }
    cut -= 1;
  }
  let mut at = cut;
  let mut controlled = false;
  while let Some(word_at) = (at..out.len())
    .find(|&index| !matches!(out[index], Tok::Space(_) | Tok::Line(_)))
  {
    match &out[word_at] {
      Tok::Ident(word) if word == "else" || word == "do" => at = word_at + 1,
      Tok::Ident(word) if matches!(word.as_str(), "if" | "for" | "while") => {
        let open = (word_at + 1..out.len())
          .find(|&index| !matches!(out[index], Tok::Space(_) | Tok::Line(_)))
          .filter(|&index| matches!(out[index], Tok::Sym('(')))?;
        let mut depth = 0i32;
        let close = (open..out.len()).find(|&index| {
          match out[index] {
            Tok::Sym('(') => depth += 1,
            Tok::Sym(')') => depth -= 1,
            _ => {}
          }
          depth == 0
        })?;
        at = close + 1;
      }
      _ => break,
    }
    controlled = true;
  }
  controlled.then_some(at)
}

fn assignment_before(tokens: &[Tok], name_at: usize) -> bool {
  prev_code(tokens, name_at).is_some_and(|at| {
    matches!(tokens[at], Tok::Sym('='))
      && prev_code(tokens, at).is_none_or(|before| {
        !matches!(tokens[before], Tok::Sym('=' | '!' | '<' | '>'))
      })
  })
}

fn split_arithmetic(
  tokens: &[Tok],
  eq: usize,
  functions: &HashSet<String>,
  types: &ValueTypes<'_>,
  temps: &mut u32,
  out: &mut Vec<Tok>,
) -> Result<Option<usize>, String> {
  let Some(rhs) = next_code(tokens, eq + 1) else {
    return Ok(None);
  };
  let Some(rhs_end) = parse_expr(tokens, rhs, 3) else {
    return Ok(None);
  };
  let Some(semi) = next_code(tokens, rhs_end) else {
    return Ok(None);
  };
  if !matches!(tokens.get(semi), Some(Tok::Sym(';'))) {
    return Ok(None);
  }
  let (start, end) = unwrap_expr(tokens, rhs, rhs_end);
  let spine = arithmetic_spine(tokens, start, end);
  if spine.is_empty() || spine.len() <= ARITHMETIC_CHAIN {
    return Ok(None);
  }
  if spine.len() > ARITHMETIC_MAX
    || term_is_too_deep(tokens, start, end, &spine)
  {
    return Err("an arithmetic expression is too long".to_string());
  }
  // `x`, or a swizzle or element of `x` that the chain writes term by term.
  let (name_at, name, target) = match assign_name(tokens, eq) {
    Some((name_at, name)) => (name_at, name.clone(), vec![Tok::Ident(name)]),
    None => {
      let Some(target) = assign_target(tokens, eq) else {
        return Err("an arithmetic expression is too long".to_string());
      };
      target
    }
  };
  let mentions = span_mentions(tokens, spine[0].end, end, &name);
  let is_const = const_before(tokens, name_at);
  // Writing the target term by term is visible to a later term that reads
  // it, to a function a later term calls, and to an outer assignment.
  // The type of each partial result, when every one is known. A chain
  // such as `m * m * v` changes type, so the target cannot hold each step.
  let steps: Option<Vec<String>> = spine
    .iter()
    .map(|op| op.start)
    .chain(std::iter::once(end))
    .map(|step_end| {
      types
        .value(start, step_end)
        .filter(|(_, array)| !array)
        .map(|(type_name, _)| type_name)
    })
    .collect();
  let mixed = steps
    .as_ref()
    .is_some_and(|steps| steps.windows(2).any(|pair| pair[0] != pair[1]));
  let through_temps = is_const
    || mentions
    || mixed
    || assignment_before(tokens, name_at)
    || calls_user_function(tokens, spine[0].end, end, functions);
  if through_temps && target.len() > 1 && steps.is_none() {
    return Err("an arithmetic expression is too long".to_string());
  }
  // The split is several statements. An unbraced body needs a block.
  let braced = match unbraced_body_start(out) {
    Some(at) => {
      out.insert(at, Tok::Sym('{'));
      true
    }
    None => false,
  };
  if through_temps {
    let steps = match steps {
      Some(steps) => steps,
      None => {
        let Some(ty) = value_type(tokens, name_at, &name) else {
          return Err("an arithmetic expression is too long".to_string());
        };
        vec![ty; spine.len() + 1]
      }
    };
    let temp = emit_const_or_temp(
      &ArithmeticChain {
        tokens,
        start,
        end,
        spine: &spine,
      },
      &steps,
      is_const,
      temps,
      out,
    );
    push_assign_temp(out, &temp);
    if braced {
      out.push(Tok::Sym('}'));
    }
    return Ok(Some(semi + 1));
  }
  emit_accumulator(tokens, start, end, &spine, &target, out);
  if braced {
    out.push(Tok::Sym('}'));
  }
  Ok(Some(semi + 1))
}

fn term_is_too_deep(
  tokens: &[Tok],
  start: usize,
  end: usize,
  spine: &[ChainOp],
) -> bool {
  let mut cursor = start;
  for op in spine {
    if range_arithmetic(tokens, cursor, op.start) > ARITHMETIC_CHAIN {
      return true;
    }
    cursor = op.end;
  }
  range_arithmetic(tokens, cursor, end) > ARITHMETIC_CHAIN
}

fn range_arithmetic(tokens: &[Tok], start: usize, end: usize) -> usize {
  tokens[start..end]
    .iter()
    .filter(|token| matches!(token, Tok::Sym('+' | '-' | '*' | '/' | '%')))
    .count()
}

fn emit_accumulator(
  tokens: &[Tok],
  start: usize,
  end: usize,
  spine: &[ChainOp],
  target: &[Tok],
  out: &mut Vec<Tok>,
) {
  out.push(Tok::Sym('='));
  out.push(Tok::Space(" ".to_string()));
  out.extend_from_slice(&tokens[start..spine[0].start]);
  out.push(Tok::Sym(';'));
  out.push(Tok::Space("\n".to_string()));
  for (index, op) in spine.iter().enumerate() {
    let term_end = spine.get(index + 1).map(|next| next.start).unwrap_or(end);
    push_target_assign(out, target);
    out.extend_from_slice(&tokens[op.start..op.end]);
    out.push(Tok::Space(" ".to_string()));
    out.extend_from_slice(&tokens[op.end..term_end]);
    out.push(Tok::Sym(';'));
    out.push(Tok::Space("\n".to_string()));
  }
}

struct ArithmeticChain<'a> {
  tokens: &'a [Tok],
  start: usize,
  end: usize,
  spine: &'a [ChainOp],
}

/// `steps[k]` is the type of the result before operator `k`, and the last
/// is the type of the whole chain.
fn emit_const_or_temp(
  chain: &ArithmeticChain<'_>,
  steps: &[String],
  is_const: bool,
  temps: &mut u32,
  out: &mut Vec<Tok>,
) -> String {
  let prefix = statement_prefix(out);
  let first = next_temp(temps);
  push_temp_decl(out, &steps[0], &first, is_const);
  out.extend_from_slice(&chain.tokens[chain.start..chain.spine[0].start]);
  out.push(Tok::Sym(';'));
  out.push(Tok::Space("\n".to_string()));
  let mut previous = first;
  for (index, op) in chain.spine.iter().enumerate() {
    let term_end = chain
      .spine
      .get(index + 1)
      .map(|next| next.start)
      .unwrap_or(chain.end);
    let temp = next_temp(temps);
    push_temp_decl(out, &steps[index + 1], &temp, is_const);
    out.push(Tok::Ident(previous));
    out.push(Tok::Space(" ".to_string()));
    out.extend_from_slice(&chain.tokens[op.start..op.end]);
    out.push(Tok::Space(" ".to_string()));
    out.extend_from_slice(&chain.tokens[op.end..term_end]);
    out.push(Tok::Sym(';'));
    out.push(Tok::Space("\n".to_string()));
    previous = temp;
  }
  out.extend(prefix);
  previous
}

fn next_temp(temps: &mut u32) -> String {
  let temp = format!("yz_arith_{temps}");
  *temps += 1;
  temp
}

fn push_temp_decl(out: &mut Vec<Tok>, ty: &str, temp: &str, is_const: bool) {
  if is_const {
    out.push(Tok::Ident("const".to_string()));
    out.push(Tok::Space(" ".to_string()));
  }
  out.push(Tok::Ident(ty.to_string()));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Ident(temp.to_string()));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Sym('='));
  out.push(Tok::Space(" ".to_string()));
}

fn push_assign_temp(out: &mut Vec<Tok>, temp: &str) {
  out.push(Tok::Sym('='));
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Ident(temp.to_string()));
  out.push(Tok::Sym(';'));
  out.push(Tok::Space("\n".to_string()));
}

fn push_target_assign(out: &mut Vec<Tok>, target: &[Tok]) {
  out.extend_from_slice(target);
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Sym('='));
  out.push(Tok::Space(" ".to_string()));
  out.extend_from_slice(target);
  out.push(Tok::Space(" ".to_string()));
}

/// `x.yz` or `x[i]` before `=`, with an index that has no side effect.
/// Returns the base name's position, the name, and the target's tokens.
fn assign_target(
  tokens: &[Tok],
  eq: usize,
) -> Option<(usize, String, Vec<Tok>)> {
  let last = prev_code(tokens, eq)?;
  let mut at = last;
  loop {
    match &tokens[at] {
      Tok::Sym(']') => {
        let open = matching_open_bracket(tokens, at)?;
        if !side_effect_free(&tokens[open + 1..at])
          || tokens[open + 1..at]
            .iter()
            .any(|token| matches!(token, Tok::Sym('(')))
        {
          return None;
        }
        at = prev_code(tokens, open)?;
      }
      Tok::Ident(field)
        if prev_code(tokens, at)
          .is_some_and(|dot| matches!(tokens[dot], Tok::Sym('.'))) =>
      {
        swizzle_components(field)?;
        let dot = prev_code(tokens, at)?;
        at = prev_code(tokens, dot)?;
      }
      Tok::Ident(name) => {
        if at == last
          || prev_code(tokens, at)
            .is_some_and(|before| matches!(tokens[before], Tok::Sym('.' | ']')))
        {
          return None;
        }
        return Some((at, name.clone(), tokens[at..=last].to_vec()));
      }
      _ => return None,
    }
  }
}

fn matching_open_bracket(tokens: &[Tok], close: usize) -> Option<usize> {
  let mut depth = 0i32;
  for at in (0..=close).rev() {
    match tokens[at] {
      Tok::Sym(']') => depth += 1,
      Tok::Sym('[') => {
        depth -= 1;
        if depth == 0 {
          return Some(at);
        }
      }
      _ => {}
    }
  }
  None
}

fn statement_prefix(out: &mut Vec<Tok>) -> Vec<Tok> {
  let mut cut = out.len();
  while cut > 0 {
    if matches!(out[cut - 1], Tok::Sym(';' | '{' | '}')) {
      break;
    }
    cut -= 1;
  }
  out.split_off(cut)
}

fn plain_assign(tokens: &[Tok], index: usize) -> bool {
  if !matches!(tokens.get(index), Some(Tok::Sym('='))) {
    return false;
  }
  if matches!(tokens.get(index + 1), Some(Tok::Sym('='))) {
    return false;
  }
  let Some(prev) = prev_significant(tokens, index) else {
    return false;
  };
  !matches!(
    tokens.get(prev),
    Some(Tok::Sym(
      '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^'
    ))
  )
}

fn assign_name(tokens: &[Tok], eq: usize) -> Option<(usize, String)> {
  let name_at = prev_code(tokens, eq)?;
  let Tok::Ident(name) = &tokens[name_at] else {
    return None;
  };
  let dotted = prev_code(tokens, name_at)
    .is_some_and(|at| matches!(tokens[at], Tok::Sym('.' | ']')));
  if dotted {
    return None;
  }
  Some((name_at, name.clone()))
}

fn const_before(tokens: &[Tok], name_at: usize) -> bool {
  let mut index = name_at;
  while let Some(prev) = prev_code(tokens, index) {
    match &tokens[prev] {
      Tok::Sym(';' | '{' | '}') => return false,
      Tok::Ident(name) if name == "const" => return true,
      Tok::Ident(_) | Tok::Sym(')') => index = prev,
      _ => return false,
    }
  }
  false
}

fn value_type(tokens: &[Tok], name_at: usize, name: &str) -> Option<String> {
  if let Some(prev) = prev_code(tokens, name_at)
    && let Tok::Ident(ty) = &tokens[prev]
    && classify_type(ty).is_some()
  {
    return Some(ty.clone());
  }
  if let Some(ty) = builtin_value_type(name) {
    return Some(ty.to_string());
  }
  let mut paren = 0i32;
  let mut index = 0;
  let mut found = None;
  while index < name_at {
    match &tokens[index] {
      Tok::Sym('(') => paren += 1,
      Tok::Sym(')') => paren -= 1,
      Tok::Ident(ty)
        if paren == 0
          && classify_type(ty).is_some()
          && next_code(tokens, index + 1).is_some_and(|at| {
            matches!(&tokens[at], Tok::Ident(found) if found == name)
              && next_code(tokens, at + 1)
                .is_none_or(|after| !matches!(tokens[after], Tok::Sym('(')))
          }) =>
      {
        found = Some(ty.clone());
      }
      _ => {}
    }
    index += 1;
  }
  found
}

fn builtin_value_type(name: &str) -> Option<&'static str> {
  match name {
    "gl_Position" | "gl_FragColor" | "gl_FragCoord" | "yz_frag_color" => {
      Some("vec4")
    }
    "gl_PointCoord" => Some("vec2"),
    "gl_FragDepth" | "gl_PointSize" => Some("float"),
    _ => None,
  }
}

fn span_mentions(tokens: &[Tok], start: usize, end: usize, name: &str) -> bool {
  tokens[start..end]
    .iter()
    .any(|token| matches!(token, Tok::Ident(found) if found == name))
}

fn arithmetic_spine(tokens: &[Tok], start: usize, end: usize) -> Vec<ChainOp> {
  let mut ops = Vec::new();
  let mut paren = 0i32;
  let mut bracket = 0i32;
  let mut index = start;
  while index < end {
    match tokens.get(index) {
      Some(Tok::Sym('(')) => paren += 1,
      Some(Tok::Sym(')')) => paren -= 1,
      Some(Tok::Sym('[')) => bracket += 1,
      Some(Tok::Sym(']')) => bracket -= 1,
      Some(Tok::Sym(_))
        if paren == 0 && bracket == 0 && binary_arithmetic(tokens, index) =>
      {
        let (op_end, prec) = binop_at(tokens, index).expect("arithmetic");
        ops.push((index, op_end, prec));
        index = op_end;
        continue;
      }
      // A shift, comparison, bitwise, logical, or ternary operator binds
      // more loosely, so the arithmetic is not the whole expression.
      Some(Tok::Sym('?' | ':' | ',')) if paren == 0 && bracket == 0 => {
        return Vec::new();
      }
      Some(Tok::Sym(_))
        if paren == 0
          && bracket == 0
          && binop_at(tokens, index).is_some_and(|(_, prec)| prec < 13) =>
      {
        return Vec::new();
      }
      _ => {}
    }
    index += 1;
  }
  let Some(min) = ops.iter().map(|(_, _, prec)| *prec).min() else {
    return Vec::new();
  };
  ops
    .into_iter()
    .filter(|(_, _, prec)| *prec == min)
    .map(|(start, end, _)| ChainOp { start, end })
    .collect()
}

fn binary_arithmetic(tokens: &[Tok], index: usize) -> bool {
  let Some((end, prec)) = binop_at(tokens, index) else {
    return false;
  };
  if prec < 13 {
    return false;
  }
  if end == index + 1 && matches!(tokens.get(index), Some(Tok::Sym('+' | '-')))
  {
    let Some(prev) = prev_significant(tokens, index) else {
      return false;
    };
    return matches!(
      tokens.get(prev),
      Some(Tok::Ident(_) | Tok::Num(_) | Tok::Sym(')' | ']'))
    );
  }
  true
}

fn unwrap_expr(
  tokens: &[Tok],
  mut start: usize,
  mut end: usize,
) -> (usize, usize) {
  while let Some(open) = next_code(tokens, start) {
    if open >= end || !matches!(tokens.get(open), Some(Tok::Sym('('))) {
      break;
    }
    let Some(close) = matching_forward(tokens, open, '(', ')') else {
      break;
    };
    if next_code(tokens, close + 1).is_some_and(|at| at < end) {
      break;
    }
    start = open + 1;
    end = close;
  }
  (start, end)
}

/// `&&` is 6 and `||` is 4. A higher number binds more tightly.
fn lower_short_circuit(mut tokens: Vec<Tok>) -> Vec<Tok> {
  if find_logical(&tokens, 0).is_none() {
    return tokens;
  }
  let mut from = 0;
  while let Some(op) = find_logical(&tokens, from) {
    let min_prec = if op.and { 7 } else { 5 };
    let Some(left) = expr_start(&tokens, op.start, min_prec) else {
      from = op.end;
      continue;
    };
    let Some(right) = parse_expr(&tokens, op.end, min_prec) else {
      from = op.end;
      continue;
    };
    if left >= op.start
      || right <= op.end
      || span_has_logical(&tokens, left, op.start)
      || span_has_logical(&tokens, op.end, right)
    {
      from = op.end;
      continue;
    }
    tokens = replace_logical(&tokens, left, &op, right);
    from = 0;
  }
  tokens
}

fn find_logical(tokens: &[Tok], mut index: usize) -> Option<LogicalOp> {
  while index + 1 < tokens.len() {
    match (&tokens[index], &tokens[index + 1]) {
      (Tok::Sym('&'), Tok::Sym('&')) => {
        return Some(LogicalOp {
          start: index,
          end: index + 2,
          and: true,
        });
      }
      (Tok::Sym('|'), Tok::Sym('|')) => {
        return Some(LogicalOp {
          start: index,
          end: index + 2,
          and: false,
        });
      }
      _ => index += 1,
    }
  }
  None
}

fn span_has_logical(tokens: &[Tok], start: usize, end: usize) -> bool {
  let mut index = start;
  while index + 1 < end {
    match (&tokens[index], &tokens[index + 1]) {
      (Tok::Sym('&'), Tok::Sym('&')) | (Tok::Sym('|'), Tok::Sym('|')) => {
        return true;
      }
      _ => index += 1,
    }
  }
  false
}

fn replace_logical(
  tokens: &[Tok],
  left: usize,
  op: &LogicalOp,
  right: usize,
) -> Vec<Tok> {
  let mut out = Vec::with_capacity(tokens.len() + 8);
  out.extend_from_slice(&tokens[..left]);
  out.push(Tok::Sym('('));
  out.extend_from_slice(&tokens[left..op.start]);
  out.push(Tok::Space(" ".to_string()));
  out.push(Tok::Sym('?'));
  out.push(Tok::Space(" ".to_string()));
  if op.and {
    out.extend_from_slice(&tokens[op.end..right]);
    out.push(Tok::Space(" ".to_string()));
    out.push(Tok::Sym(':'));
    out.push(Tok::Space(" ".to_string()));
    out.push(Tok::Ident("false".to_string()));
  } else {
    out.push(Tok::Ident("true".to_string()));
    out.push(Tok::Space(" ".to_string()));
    out.push(Tok::Sym(':'));
    out.push(Tok::Space(" ".to_string()));
    out.extend_from_slice(&tokens[op.end..right]);
  }
  out.push(Tok::Sym(')'));
  out.extend_from_slice(&tokens[right..]);
  out
}

fn expr_start(tokens: &[Tok], end: usize, min_prec: u8) -> Option<usize> {
  let mut start = consume_term_back(tokens, end)?;
  while let Some(op) = bin_op_ending_before(tokens, start) {
    if op.prec < min_prec {
      break;
    }
    match consume_term_back(tokens, op.start) {
      Some(earlier) => start = earlier,
      None if unary_plus_minus(tokens, &op) => start = op.start,
      None => return None,
    }
  }
  Some(start)
}

fn unary_plus_minus(tokens: &[Tok], op: &BinOp) -> bool {
  op.end == op.start + 1
    && matches!(tokens.get(op.start), Some(Tok::Sym('+' | '-')))
}

struct BinOp {
  start: usize,
  end: usize,
  prec: u8,
}

fn bin_op_ending_before(tokens: &[Tok], boundary: usize) -> Option<BinOp> {
  let last = prev_significant(tokens, boundary)?;
  for back in [2usize, 1, 0] {
    if last < back {
      continue;
    }
    let start = last - back;
    let Some((end, kind)) = classify_at(tokens, start) else {
      continue;
    };
    if end != last + 1 {
      continue;
    }
    return match kind {
      OpKind::IncDec => None,
      OpKind::Bin(prec) => Some(BinOp { start, end, prec }),
    };
  }
  None
}

fn parse_expr(tokens: &[Tok], start: usize, min_prec: u8) -> Option<usize> {
  let mut index = parse_unary(tokens, start)?;
  loop {
    let at = skip_space_index(tokens, index);
    let Some((end, prec)) = binop_at(tokens, at) else {
      break;
    };
    if prec < min_prec {
      break;
    }
    index = parse_expr(tokens, end, prec + 1)?;
  }
  Some(index)
}

fn parse_unary(tokens: &[Tok], start: usize) -> Option<usize> {
  let at = skip_space_index(tokens, start);
  if let Some(end) = prefix_op(tokens, at) {
    return parse_unary(tokens, end);
  }
  parse_postfix(tokens, at)
}

fn prefix_op(tokens: &[Tok], index: usize) -> Option<usize> {
  if let Some((end, OpKind::IncDec)) = classify_at(tokens, index) {
    return Some(end);
  }
  match sym_at(tokens, index) {
    Some('+' | '-') if sym_at(tokens, index + 1) != Some('=') => {
      Some(index + 1)
    }
    Some('!' | '~') if sym_at(tokens, index + 1) != Some('=') => {
      Some(index + 1)
    }
    _ => None,
  }
}

fn parse_postfix(tokens: &[Tok], start: usize) -> Option<usize> {
  let mut index = parse_primary(tokens, start)?;
  loop {
    let at = skip_space_index(tokens, index);
    if matches!(tokens.get(at), Some(Tok::Sym('('))) {
      index = matching_forward(tokens, at, '(', ')')? + 1;
      continue;
    }
    if matches!(tokens.get(at), Some(Tok::Sym('['))) {
      index = matching_forward(tokens, at, '[', ']')? + 1;
      continue;
    }
    if matches!(tokens.get(at), Some(Tok::Sym('.'))) {
      let name = skip_space_index(tokens, at + 1);
      if !matches!(tokens.get(name), Some(Tok::Ident(_))) {
        return None;
      }
      index = name + 1;
      continue;
    }
    if let Some((end, OpKind::IncDec)) = classify_at(tokens, at) {
      index = end;
      continue;
    }
    return Some(index);
  }
}

/// The tokenizer leaves the suffix of `5u` or `1.0f` as an identifier
/// right after the number. It belongs to the literal.
fn literal_suffix(tokens: &[Tok], number: usize) -> bool {
  matches!(tokens.get(number), Some(Tok::Num(_)))
    && matches!(
      tokens.get(number + 1),
      Some(Tok::Ident(suffix)) if matches!(suffix.as_str(), "u" | "U" | "f" | "F")
    )
}

fn parse_primary(tokens: &[Tok], start: usize) -> Option<usize> {
  let at = skip_space_index(tokens, start);
  match tokens.get(at) {
    Some(Tok::Num(_)) if literal_suffix(tokens, at) => Some(at + 2),
    Some(Tok::Ident(_) | Tok::Num(_)) => Some(at + 1),
    Some(Tok::Sym('(')) => Some(matching_forward(tokens, at, '(', ')')? + 1),
    _ => None,
  }
}

fn consume_term_back(tokens: &[Tok], end: usize) -> Option<usize> {
  let mut at = prev_significant(tokens, end)?;
  if let Some((start, OpKind::IncDec)) = classify_ending_at(tokens, at) {
    at = prev_significant(tokens, start)?;
  }
  loop {
    match tokens.get(at) {
      Some(Tok::Sym(']')) => {
        let open = matching_back(tokens, at, '[', ']')?;
        at = prev_significant(tokens, open)?;
      }
      Some(Tok::Sym(')')) => {
        let open = matching_back(tokens, at, '(', ')')?;
        if let Some(name) = prev_significant(tokens, open)
          && let Tok::Ident(ident) = &tokens[name]
          && is_call_name(ident)
        {
          // A method such as `a.length()` continues to its receiver.
          at = name;
          continue;
        }
        // An array constructor, `float[2](...)`, continues to its type.
        if let Some(size) = prev_significant(tokens, open)
          && matches!(tokens[size], Tok::Sym(']'))
        {
          at = size;
          continue;
        }
        at = open;
        break;
      }
      Some(Tok::Ident(_)) => {
        if at > 0 && literal_suffix(tokens, at - 1) {
          at -= 1;
          break;
        }
        if let Some(dot) = prev_significant(tokens, at)
          && matches!(tokens.get(dot), Some(Tok::Sym('.')))
        {
          at = prev_significant(tokens, dot)?;
          continue;
        }
        break;
      }
      Some(Tok::Num(_)) => break,
      _ => return None,
    }
  }
  while let Some(prev) = prev_significant(tokens, at) {
    if let Some((start, OpKind::IncDec)) = classify_ending_at(tokens, prev) {
      at = start;
      continue;
    }
    if matches!(sym_at(tokens, prev), Some('!' | '~'))
      && sym_at(tokens, prev + 1) != Some('=')
    {
      at = prev;
      continue;
    }
    break;
  }
  Some(at)
}

/// `return (` starts an expression. It is not a call, and neither is
/// `if (`, `while (`, `for (`, or `switch (`.
fn is_call_name(name: &str) -> bool {
  !matches!(
    name,
    "if"
      | "else"
      | "while"
      | "for"
      | "do"
      | "switch"
      | "case"
      | "default"
      | "return"
      | "discard"
      | "break"
      | "continue"
      | "layout"
      | "precision"
  )
}

fn prev_is_dot(tokens: &[Tok], index: usize) -> bool {
  prev_significant(tokens, index)
    .is_some_and(|at| matches!(tokens.get(at), Some(Tok::Sym('.'))))
}

fn classify_ending_at(tokens: &[Tok], last: usize) -> Option<(usize, OpKind)> {
  for back in [2usize, 1, 0] {
    if last < back {
      continue;
    }
    let start = last - back;
    let Some((end, kind)) = classify_at(tokens, start) else {
      continue;
    };
    if end == last + 1 {
      return Some((start, kind));
    }
  }
  None
}

fn binop_at(tokens: &[Tok], index: usize) -> Option<(usize, u8)> {
  match classify_at(tokens, index)? {
    (end, OpKind::Bin(prec)) => Some((end, prec)),
    (_, OpKind::IncDec) => None,
  }
}

fn classify_at(tokens: &[Tok], index: usize) -> Option<(usize, OpKind)> {
  let first = sym_at(tokens, index)?;
  let second = sym_at(tokens, index + 1);
  let third = second.and_then(|_| sym_at(tokens, index + 2));
  if let (Some(second), Some(third)) = (second, third)
    && let Some(prec) = prec3(first, second, third)
  {
    return Some((index + 3, OpKind::Bin(prec)));
  }
  if let Some(second) = second {
    if matches!((first, second), ('+', '+') | ('-', '-')) {
      return Some((index + 2, OpKind::IncDec));
    }
    if let Some(prec) = prec2(first, second) {
      return Some((index + 2, OpKind::Bin(prec)));
    }
  }
  prec1(first).map(|prec| (index + 1, OpKind::Bin(prec)))
}

fn prec3(first: char, second: char, third: char) -> Option<u8> {
  match (first, second, third) {
    ('<', '<', '=') | ('>', '>', '=') => Some(2),
    _ => None,
  }
}

fn prec2(first: char, second: char) -> Option<u8> {
  match (first, second) {
    ('&', '&') => Some(6),
    ('|', '|') => Some(4),
    ('^', '^') => Some(5),
    ('=', '=') | ('!', '=') => Some(10),
    ('<', '=') | ('>', '=') => Some(11),
    ('<', '<') | ('>', '>') => Some(12),
    ('+', '=')
    | ('-', '=')
    | ('*', '=')
    | ('/', '=')
    | ('%', '=')
    | ('&', '=')
    | ('|', '=')
    | ('^', '=') => Some(2),
    _ => None,
  }
}

fn prec1(symbol: char) -> Option<u8> {
  match symbol {
    '*' | '/' | '%' => Some(14),
    '+' | '-' => Some(13),
    '<' | '>' => Some(11),
    '&' => Some(9),
    '^' => Some(8),
    '|' => Some(7),
    '=' => Some(2),
    _ => None,
  }
}

fn sym_at(tokens: &[Tok], index: usize) -> Option<char> {
  match tokens.get(index) {
    Some(Tok::Sym(symbol)) => Some(*symbol),
    _ => None,
  }
}

fn skip_space_index(tokens: &[Tok], mut index: usize) -> usize {
  while matches!(tokens.get(index), Some(Tok::Space(_))) {
    index += 1;
  }
  index
}

fn matching_forward(
  tokens: &[Tok],
  open: usize,
  open_ch: char,
  close_ch: char,
) -> Option<usize> {
  let mut depth = 1i32;
  for (index, token) in tokens.iter().enumerate().skip(open + 1) {
    match token {
      Tok::Sym(symbol) if *symbol == open_ch => depth += 1,
      Tok::Sym(symbol) if *symbol == close_ch => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

fn matching_back(
  tokens: &[Tok],
  close: usize,
  open_ch: char,
  close_ch: char,
) -> Option<usize> {
  let mut depth = 1i32;
  let mut index = close;
  while index > 0 {
    index -= 1;
    match tokens.get(index) {
      Some(Tok::Sym(symbol)) if *symbol == close_ch => depth += 1,
      Some(Tok::Sym(symbol)) if *symbol == open_ch => {
        depth -= 1;
        if depth == 0 {
          return Some(index);
        }
      }
      _ => {}
    }
  }
  None
}

fn emit_tokens(tokens: &[Tok]) -> String {
  let mut source = String::new();
  for token in tokens {
    match token {
      Tok::Space(text)
      | Tok::Ident(text)
      | Tok::Num(text)
      | Tok::Line(text) => {
        source.push_str(text);
      }
      Tok::Sym(symbol) => source.push(*symbol),
    }
  }
  source
}

#[cfg(test)]
mod tests {
  use super::*;

  /// Removes the `yz_v{id}_` prefix that `rename_shadowed_locals` adds.
  fn strip_renames(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("yz_v") {
      let (head, tail) = rest.split_at(at);
      out.push_str(head);
      let digits = tail[4..].bytes().take_while(u8::is_ascii_digit).count();
      if digits > 0 && tail[4 + digits..].starts_with('_') {
        rest = &tail[4 + digits + 1..];
      } else {
        out.push_str("yz_v");
        rest = &tail[4..];
      }
    }
    out.push_str(rest);
    out
  }

  fn compile_pair(vertex: &str, fragment: &str) -> (Rewritten, Rewritten) {
    let (vertex, fragment, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    (vertex, fragment)
  }

  #[test]
  fn three_preamble_links() {
    let vertex = "#version 300 es\n#define attribute in\n#define varying out\nprecision highp float;\nuniform mat4 modelViewMatrix;\nuniform mat4 projectionMatrix;\nuniform mat3 normalMatrix;\nuniform bool isOrthographic;\n#ifdef USE_INSTANCING_MORPH\nuniform sampler2D morphTexture;\n#endif\nattribute vec3 position;\nattribute float scale;\nvoid main() {\n  vec3 shifted = position;\n  if (isOrthographic) { shifted = normalMatrix * position; }\n  vec4 mvPosition = modelViewMatrix * vec4( shifted, 1.0 );\n  gl_PointSize = scale * ( 300.0 / - mvPosition.z );\n  gl_Position = projectionMatrix * mvPosition;\n}\n";
    let fragment = "#version 300 es\n#define varying in\nlayout(location = 0) out highp vec4 pc_fragColor;\n#define gl_FragColor pc_fragColor\nprecision highp float;\nvec4 encode( in vec4 value ) { return value; }\nfloat luminance( const in vec3 rgb ) {\n  const vec3 weights = vec3( 0.2126, 0.7152, 0.0722 );\n  return dot( weights, rgb );\n}\nuniform vec3 color;\nvoid main() {\n  if ( length( gl_PointCoord - vec2( 0.5, 0.5 ) ) > 0.475 ) discard;\n  gl_FragColor = encode( vec4( color, 1.0 ) );\n}\n";
    let (vertex, fragment, plan) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(plan.samplers.is_empty());
    assert!(vertex.source.contains("mat3 normalMatrix"));
    assert!(vertex.source.contains("int isOrthographic"));
    assert!(vertex.source.contains("(isOrthographic != 0)"));
    assert!(!vertex.source.contains("bool isOrthographic"));
    assert!(!vertex.source.contains("morphTexture_yz_tex"));
    assert!(vertex.source.contains("#ifdef USE_INSTANCING_MORPH"));
    assert!(!fragment.source.contains("yz_frag_color"));
    assert!(fragment.source.contains("pc_fragColor"));
    assert!(
      fragment
        .source
        .contains("#define gl_FragColor pc_fragColor")
    );
  }

  #[test]
  fn loose_scalar_array_is_one_vec4_slot() {
    let vertex = "#version 300 es\nvoid main(){ gl_Position = vec4(0.0); }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nuniform float uColorMatrix[20];\nuniform vec2 u_pair[2];\nuniform bool u_flags[2];\nout vec4 o;\nvoid main(){ o = vec4(uColorMatrix[6], u_pair[1].x, u_flags[0] ? 1.0 : 0.0, 1.0); }\n";
    let (_, fragment, plan) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let active = |name: &str| {
      plan
        .members
        .iter()
        .find(|member| member.name == name)
        .map(|member| member.active)
    };
    assert!(fragment.source.contains("vec4 uColorMatrix[20]"));
    assert!(fragment.source.contains("uColorMatrix[6].x"));
    assert_eq!(active("uColorMatrix"), Some(7));
    assert_eq!(active("u_pair"), Some(2));
    assert_eq!(active("u_flags"), Some(1));
    assert!(fragment.source.contains("vec4 u_pair[2]"));
    assert!(fragment.source.contains("u_pair[1].x"));
    assert!(!fragment.source.contains("u_pair[1].xy"));
    assert!(fragment.source.contains("ivec4 u_flags[2]"));
    assert!(fragment.source.contains("u_flags[0].x"));
  }

  #[test]
  fn struct_ifdef_keeps_the_field_defined_above_it() {
    let vertex = "#version 300 es\nvoid main() { gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n";
    let fragment = "#version 300 es\nprecision highp float;\n#define USE_CLEARCOAT\nstruct PhysicalMaterial {\n  vec3 diffuseColor;\n  #ifdef USE_CLEARCOAT\n    vec3 clearcoatF0;\n  #endif\n  #ifdef USE_IRIDESCENCE\n    vec3 iridescenceFresnel;\n  #endif\n  #if defined(USE_CLEARCOAT)\n    float clearcoat;\n  #else\n    float noCoat;\n  #endif\n};\nout vec4 fragColor;\nvoid main() {\n  PhysicalMaterial material;\n  material.diffuseColor = vec3(1.0);\n  #ifdef USE_CLEARCOAT\n    material.clearcoatF0 = vec3(0.5);\n    material.clearcoat = 1.0;\n  #endif\n  fragColor = vec4(material.diffuseColor, material.clearcoat);\n}\n";
    let (_, fragment, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(fragment.source.contains("vec3 clearcoatF0"));
    assert!(fragment.source.contains("float clearcoat"));
    assert!(!fragment.source.contains("iridescenceFresnel"));
    assert!(!fragment.source.contains("noCoat"));
    assert!(fragment.source.contains("#ifdef USE_CLEARCOAT"));
    assert!(!fragment.source.contains("#ifdef USE_IRIDESCENCE"));
  }

  #[test]
  fn vertex_id_stays_an_int() {
    let vertex = "#version 300 es\nint pick(int id) { return id; }\nvoid main() {\n  gl_Position = vec4(float(pick(gl_VertexID)), float(pick(gl_InstanceID)), 0.0, 1.0);\n}\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let (vertex, _, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(vertex.source.contains("in int yz_vertex_id"));
    assert!(vertex.source.contains("pick(yz_vertex_id)"));
    assert!(!vertex.source.contains("gl_VertexIndex"));
    assert!(vertex.source.contains("int(gl_InstanceIndex)"));
    assert!(!vertex.source.contains("pick(gl_VertexIndex)"));
    assert!(vertex.vertex_id.is_some());
    assert!(vertex.instance_id);
    assert!(vertex.inputs.iter().all(|var| var.name != "yz_vertex_id"));
  }

  #[test]
  fn vertex_id_keeps_a_bound_attribute_location() {
    let vertex = "#version 300 es\nin vec3 position;\nvoid main() {\n  gl_Position = vec4(position, float(gl_VertexID));\n}\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let mut attribs = HashMap::new();
    attribs.insert("position".to_string(), 0);
    let (vertex, _, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &attribs,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
      vertex
        .inputs
        .iter()
        .find(|var| var.name == "position")
        .map(|var| var.location),
      Some(0)
    );
    assert_eq!(vertex.vertex_id, Some(1));
  }

  #[test]
  fn two_row_matrix_uniform_is_vec4_columns() {
    let vertex = "#version 300 es\nuniform mat2 uRotation;\nuniform mat3x2 uThin;\nuniform mat2 uArr[2];\nin vec2 position;\nvoid main() {\n  vec2 spun = uRotation * position + uThin * vec3(position, 1.0) + uArr[1] * position;\n  gl_Position = vec4(spun, 0.0, 1.0);\n}\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let (vertex, _, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(vertex.source.contains("vec4 uRotation[2]"));
    assert!(
      vertex
        .source
        .contains("mat2(uRotation[0].xy, uRotation[1].xy)")
    );
    assert!(vertex.source.contains("vec4 uThin[3]"));
    assert!(
      vertex
        .source
        .contains("mat3x2(uThin[0].xy, uThin[1].xy, uThin[2].xy)")
    );
    assert!(vertex.source.contains("vec4 uArr[4]"));
    assert!(vertex.source.contains("yz_load_uArr(int(1))"));
    assert!(
      vertex.source.contains(
        "mat2 yz_load_uArr(int i) { return mat2(uArr[i * 2 + 0].xy, uArr[i * 2 + 1].xy); }"
      )
    );
    assert!(!vertex.source.contains("uniform mat2"));
  }

  #[test]
  fn matrix_varying_links_as_columns() {
    let vertex = "attribute vec4 a;\nvarying mat4 v;\nvoid main(){ v = mat4(1.0); gl_Position = a + v[0]; }\n";
    let fragment = "precision mediump float;\nvarying mat4 v;\nvoid main(){ gl_FragColor = v[0]; }\n";
    let (vertex, fragment) = compile_pair(vertex, fragment);
    assert!(vertex.source.contains("out vec4 v_yz_c0"));
    assert!(vertex.source.contains("v_yz_c0 = v[0]"));
    assert!(
      fragment
        .source
        .contains("mat4(v_yz_c0, v_yz_c1, v_yz_c2, v_yz_c3)")
    );
  }

  #[test]
  fn matrix_array_varying_links_and_packing_is_enforced() {
    let caps = ShaderCaps::default();
    let link = |vertex: &str, fragment: &str| {
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
    };
    let (vertex, fragment, _) = link(
      "attribute vec4 a;\nvarying mat4 v[2];\nvoid main(){ v[0] = mat4(1.0); v[1] = mat4(2.0); gl_Position = a + v[0][0]; }\n",
      "precision mediump float;\nvarying mat4 v[2];\nvoid main(){ gl_FragColor = v[1][0]; }\n",
    )
    .expect("mat4 array of 2");
    assert!(vertex.source.contains("out vec4 v_yz_c0[2]"));
    assert!(vertex.source.contains("v_yz_c0[0] = v[0][0]"));
    assert!(vertex.source.contains("v_yz_c3[1] = v[1][3]"));
    assert!(
      fragment
        .source
        .contains("mat4(v_yz_c0[1], v_yz_c1[1], v_yz_c2[1], v_yz_c3[1])")
    );
    link(
      "attribute vec4 a;\nvarying mat2 v[4];\nvoid main(){ v[0] = mat2(1.0); v[3] = mat2(1.0); gl_Position = a; }\n",
      "precision mediump float;\nvarying mat2 v[4];\nvoid main(){ gl_FragColor = vec4(v[3], 0, 0); }\n",
    )
    .expect("mat2 array of 4");
    let over = link(
      "attribute vec4 a;\nvarying mat4 v[3];\nvoid main(){ v[0] = mat4(1.0); gl_Position = a; }\n",
      "precision mediump float;\nvarying mat4 v[3];\nvoid main(){ gl_FragColor = v[0][0]; }\n",
    )
    .expect_err("mat4 array of 3");
    assert!(over.contains("MAX_VARYING_VECTORS"), "{over}");
    let mut decl = String::new();
    let mut write = String::new();
    let mut read = String::new();
    for index in 0..9 {
      decl.push_str(&format!("varying vec4 v{index};\n"));
      write.push_str(&format!("v{index} = a;\n"));
      if index > 0 {
        read.push_str(" + ");
      }
      read.push_str(&format!("v{index}"));
    }
    let vertex = format!(
      "attribute vec4 a;\n{decl}void main(){{ {write} gl_Position = a; }}\n"
    );
    let fragment = format!(
      "precision mediump float;\n{decl}void main(){{ gl_FragColor = {read}; }}\n"
    );
    let over = link(&vertex, &fragment).expect_err("nine vec4 varyings");
    assert!(over.contains("MAX_VARYING_VECTORS"), "{over}");
    decl.clear();
    write.clear();
    read.clear();
    for index in 0..8 {
      decl.push_str(&format!("varying vec4 v{index};\n"));
      write.push_str(&format!("v{index} = a;\n"));
      if index > 0 {
        read.push_str(" + ");
      }
      read.push_str(&format!("v{index}"));
    }
    let vertex = format!(
      "attribute vec4 a;\n{decl}void main(){{ {write} gl_Position = a; }}\n"
    );
    let fragment = format!(
      "precision mediump float;\n{decl}void main(){{ gl_FragColor = {read}; }}\n"
    );
    link(&vertex, &fragment).expect("eight vec4 varyings");
    decl.clear();
    write.clear();
    read.clear();
    for index in 0..9 {
      decl.push_str(&format!("varying vec2 v{index};\n"));
      write.push_str(&format!("v{index} = a.xy;\n"));
      if index > 0 {
        read.push_str(" + ");
      }
      read.push_str(&format!("vec4(v{index}, 0, 0)"));
    }
    let vertex = format!(
      "attribute vec4 a;\n{decl}void main(){{ {write} gl_Position = a; }}\n"
    );
    let fragment = format!(
      "precision mediump float;\n{decl}void main(){{ gl_FragColor = {read}; }}\n"
    );
    link(&vertex, &fragment).expect("nine vec2 varyings");
    link(
      "attribute vec4 a;\nvarying mat2 v[1];\nvoid main(){ v[0] = mat2(1.0); gl_Position = a; }\n",
      "precision mediump float;\nvarying mat2 v[1];\nvoid main(){ gl_FragColor = vec4(v[0], 0, 0); }\n",
    )
    .expect("mat2 array of 1");
    let hidden = "attribute vec4 a;\n#if 0\nvarying vec4 hidden[9];\n#endif\nvarying vec4 v;\nvoid main(){ v = a; gl_Position = a; }\n";
    let hidden_fs = "precision mediump float;\n#if 0\nvarying vec4 hidden[9];\n#endif\nvarying vec4 v;\nvoid main(){ gl_FragColor = v; }\n";
    link(hidden, hidden_fs).expect("dead varying array");
  }

  #[test]
  fn uniform_packing_limit_rejects_the_overflow() {
    let caps = ShaderCaps::default();
    let plain = "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n";
    let vertex_plain =
      "attribute vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
    let varying_fragment = "precision mediump float;\nvarying vec4 v_varying;\nvoid main(){ gl_FragColor = v_varying; }\n";
    let link = |vertex: &str, fragment: &str| {
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
    };
    let vec4_shader = |count: u32, fragment: bool| {
      if fragment {
        format!(
          "precision mediump float;\nuniform vec4 u_color[{count}];\nvoid main() {{\n  vec4 v = vec4(0.0);\n  for (int i = 0; i < {count}; ++i) {{ v += u_color[i]; }}\n  gl_FragColor = v;\n}}\n"
        )
      } else {
        format!(
          "attribute vec4 a_position;\nuniform vec4 u_color[{count}];\nvoid main() {{\n  vec4 v = vec4(0.0);\n  for (int i = 0; i < {count}; ++i) {{ v += u_color[i]; }}\n  gl_Position = a_position + v;\n}}\n"
        )
      }
    };
    compile_shader(&vec4_shader(254, false), Stage::Vertex, false, caps)
      .expect("254 vec4 uniforms compile");
    link(&vec4_shader(254, false), plain).expect("254 vec4 uniforms link");
    compile_shader(&vec4_shader(257, false), Stage::Vertex, false, caps)
      .expect("257 vec4 uniforms compile");
    let over =
      link(&vec4_shader(257, false), plain).expect_err("257 vec4 uniforms");
    assert!(over.contains("MAX_UNIFORM_VECTORS"), "{over}");
    compile_shader(&vec4_shader(257, true), Stage::Fragment, false, caps)
      .expect("fragment 257 vec4 uniforms compile");
    let over =
      link(vertex_plain, &vec4_shader(257, true)).expect_err("fragment 257");
    assert!(over.contains("MAX_UNIFORM_VECTORS"), "{over}");
    link(
      "attribute vec4 a;\nuniform vec4 u[257];\nvoid main(){ gl_Position = a; }\n",
      plain,
    )
    .expect("an unread uniform array is not packed");
    let (_, _, plan) = link(
      vertex_plain,
      "precision mediump float;\nuniform vec4 colora[512];\nvoid main(){ gl_FragColor = colora[5]; }\n",
    )
    .expect("a constant index stays under the uniform limit");
    let colora = plan
      .members
      .iter()
      .find(|member| member.name == "colora")
      .expect("colora");
    assert_eq!(colora.count, 512);
    assert_eq!(colora.active, 6);

    let bool_array = "attribute vec4 a_position;\nvarying vec4 v_varying;\nuniform bool u_uniform[127];\nvoid main() {\n  v_varying = vec4(float(u_uniform[126]), 0.0, 0.0, 0.0);\n  gl_Position = a_position;\n}\n";
    link(bool_array, varying_fragment).expect("127 bool uniforms");
    let frag_bool = "precision mediump float;\nuniform bool u_uniform[15];\nvoid main() {\n  gl_FragColor = vec4(float(u_uniform[14]), 0.0, 0.0, 0.0);\n}\n";
    link(vertex_plain, frag_bool).expect("15 fragment bool uniforms");

    let mut decls = String::new();
    let mut terms = String::new();
    for index in 0..127 {
      decls.push_str(&format!("uniform bool u_uniform{index};\n"));
      if index > 0 {
        terms.push_str(" + ");
      }
      terms.push_str(&format!("float(u_uniform{index})"));
    }
    let separate = format!(
      "attribute vec4 a_position;\nvarying vec4 v_varying;\n{decls}void main() {{\n  float sum = {terms};\n  v_varying = vec4(sum, 0.0, 0.0, 0.0);\n  gl_Position = a_position;\n}}\n"
    );
    let fragment_for_thread = varying_fragment.to_string();
    // naga lowers each `+` with a large stack frame. A cargo test thread is
    // smaller than the process main thread, where the runtime compiles.
    let joined = std::thread::Builder::new()
      .stack_size(8 * 1024 * 1024)
      .spawn(move || {
        link_sources(
          &separate,
          &fragment_for_thread,
          false,
          caps,
          caps,
          &HashMap::new(),
        )
      })
      .expect("stack thread")
      .join()
      .expect("127 separate bool uniforms");
    joined.expect("127 separate bool uniforms");
    decls.clear();
    terms.clear();
    for index in 0..1025 {
      decls.push_str(&format!("uniform bool u_uniform{index};\n"));
      if index > 0 {
        terms.push_str(" + ");
      }
      terms.push_str(&format!("float(u_uniform{index})"));
    }
    let overflow = format!(
      "attribute vec4 a_position;\nvarying vec4 v_varying;\n{decls}void main() {{\n  float sum = {terms};\n  v_varying = vec4(sum, 0.0, 0.0, 0.0);\n  gl_Position = a_position;\n}}\n"
    );
    let over = compile_shader(&overflow, Stage::Vertex, false, caps)
      .expect_err("1025 bool uniforms");
    assert!(over.contains("MAX_UNIFORM_VECTORS"), "{over}");
  }

  #[test]
  fn long_arithmetic_chain_links() {
    let caps = ShaderCaps::default();
    let fragment = "precision mediump float;\nvarying vec4 v_varying;\nvoid main(){ gl_FragColor = v_varying; }\n";
    let link = |vertex: &str| {
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .map(|(vertex, _, _)| vertex.source)
    };
    let chain = |ops: usize, step: &str| {
      let mut expr = String::from("u");
      for _ in 0..ops {
        expr.push_str(step);
      }
      format!(
        "attribute vec4 a_position;\nvarying vec4 v_varying;\nuniform vec4 u;\nvoid main() {{\n  v_varying = {expr};\n  gl_Position = a_position;\n}}\n"
      )
    };
    let linked = link(&chain(100, " + u")).expect("100 additions");
    assert!(linked.contains("v_varying = v_varying +"), "{linked}");
    let mixed = link(&chain(40, " + u * u")).expect("mixed chain");
    let flat = mixed.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("v_varying = v_varying + u * u"), "{mixed}");
    let short = link(
      "attribute vec4 a_position;\nvarying vec4 v_varying;\nuniform vec4 u;\nvoid main() {\n  v_varying = u + u + u;\n  gl_Position = a_position;\n}\n",
    )
    .expect("three additions");
    assert!(!short.contains("v_varying = v_varying +"), "{short}");
    assert!(short.contains("u + u + u"), "{short}");
    let over = link(&chain(300, " + u")).expect_err("300 additions");
    assert!(over.contains("too long"), "{over}");
    let bool_array = "attribute vec4 a_position;\nvarying vec4 v_varying;\nuniform bool u_uniform[256];\nvoid main() {\n  v_varying = vec4(u_uniform[255], 0, 0, 0);\n  gl_Position = a_position;\n}\n";
    link(bool_array).expect("256 bool uniforms");
  }

  fn flat_logical(source: &str) -> String {
    let tokens = tokenize(source).expect("tokens");
    emit_tokens(&lower_short_circuit(tokens))
      .chars()
      .filter(|ch| !ch.is_whitespace())
      .collect()
  }

  #[test]
  fn short_circuit_skips_the_untaken_operand() {
    assert_eq!(flat_logical("a || b && c"), "(a?true:(b?c:false))");
    assert_eq!(flat_logical("a && b || c"), "((a?b:false)?true:c)");
    assert_eq!(flat_logical("a && b && c"), "((a?b:false)?c:false)");
    assert_eq!(flat_logical("true || (x = 0) == 1"), "(true?true:(x=0)==1)");
    assert_eq!(
      flat_logical("false && (x = 0) == 1"),
      "(false?(x=0)==1:false)"
    );
    assert_eq!(
      flat_logical(
        "j + 1 == 6 ? x == 1 || j > (x = 0) : (x = 0) == 1 && (x = 0) <= 1"
      ),
      "j+1==6?(x==1?true:j>(x=0)):((x=0)==1?(x=0)<=1:false)"
    );
    assert_eq!(flat_logical("a ^^ b && c"), "a^^(b?c:false)");
    assert_eq!(flat_logical("a & b | c"), "a&b|c");
    assert_eq!(flat_logical("while(u && foo())"), "while((u?foo():false))");
    assert_eq!(
      flat_logical("for(int i = 0; true; u && foo())"),
      "for(inti=0;true;(u?foo():false))"
    );
    assert_eq!(
      flat_logical("while(u, u && foo())"),
      "while(u,(u?foo():false))"
    );
    assert_eq!(
      flat_logical(
        "return v.x == 0.0 && v.y == 0.0 && v.z == 0.0 && v.w == 1.0;"
      ),
      "return(((v.x==0.0?v.y==0.0:false)?v.z==0.0:false)?v.w==1.0:false);"
    );
    assert_eq!(flat_logical("return (a) && b;"), "return((a)?b:false);");
    let caps = ShaderCaps::default();
    let operators = "\
precision mediump float;
void main() {
  int x = 1;
  if (true || (x = 0) == 1) {}
  if (false && (x = 0) == 1) {}
  gl_FragColor = (x == 1) ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
}
";
    let compiled = compile_shader(operators, Stage::Fragment, false, caps)
      .expect("short-circuit operators compile");
    assert!(!compiled.contains("&&"), "{compiled}");
    assert!(!compiled.contains("||"), "{compiled}");
    assert!(compiled.contains("? true :"), "{compiled}");
    assert!(compiled.contains(": false"), "{compiled}");
    let loop_shader = "\
#version 300 es
precision mediump float;
uniform bool u;
out vec4 result;
int sideEffectCounter;
bool foo() { ++sideEffectCounter; return true; }
void main() {
  sideEffectCounter = 0;
  int iterations = 0;
  while (u && foo()) {
    ++iterations;
    if (iterations >= 10) { break; }
  }
  for (int i = 0; true; u && foo()) {
    ++iterations;
    if (iterations > 10) { break; }
  }
  bool success = (u && sideEffectCounter == 10) || (!u && sideEffectCounter == 0);
  result = success ? vec4(0, 1.0, 0, 1.0) : vec4(0, 1.0, 0, 0);
}
";
    let compiled = compile_shader(loop_shader, Stage::Fragment, true, caps)
      .expect("short-circuit loop compiles");
    assert!(!compiled.contains("&&"), "{compiled}");
    assert!(!compiled.contains("||"), "{compiled}");
    assert!(compiled.contains("foo()"), "{compiled}");
    let color = "\
attribute vec4 a_position;
attribute vec4 a_color;
varying vec4 v_color;
bool isCorrectColor(vec4 v) {
  return v.x == 0.0 && v.y == 0.0 && v.z == 0.0 && v.w == 1.0;
}
void main() {
  gl_Position = a_position;
  v_color = isCorrectColor(a_color) ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
}
";
    let compiled = compile_shader(color, Stage::Vertex, false, caps)
      .expect("chained and in a return compiles");
    assert!(compiled.contains("return (((v.x == 0.0"), "{compiled}");
    assert!(compiled.contains(": false);"), "{compiled}");
    assert!(!compiled.contains("&&"), "{compiled}");
  }

  #[test]
  fn essl3_sequence_is_not_a_constant_expression() {
    let caps = ShaderCaps::default();
    let constant = "\
#version 300 es
precision mediump float;
void main() {
  const float a = (0.0, 1.0);
}
";
    let error = compile_shader(constant, Stage::Fragment, true, caps)
      .expect_err("const sequence");
    assert!(
      error.contains("a sequence operator is not a constant expression"),
      "{error}"
    );
    let array = "\
#version 300 es
precision mediump float;
void main() {
  float a[(2, 3)];
}
";
    let error = compile_shader(array, Stage::Fragment, true, caps)
      .expect_err("array sequence");
    assert!(
      error.contains("a sequence operator is not a constant expression"),
      "{error}"
    );
    let kept = "\
#version 300 es
precision mediump float;
out vec4 result;
void main() {
  const float a = vec2(0.0, 1.0).x;
  float b = (0.0, 1.0);
  result = vec4(a, b, 0.0, 1.0);
}
";
    compile_shader(kept, Stage::Fragment, true, caps)
      .expect("a call comma and a non-const sequence still compile");
    let essl1 = "\
precision mediump float;
void main() {
  const float a = (0.0, 1.0);
  float b[(2, 3)];
  gl_FragColor = vec4(a, b[0], 0.0, 1.0);
}
";
    compile_shader(essl1, Stage::Fragment, false, caps)
      .expect("GLSL ES 1.00 still folds a sequence");
  }

  #[test]
  fn essl_versions_must_match_to_link() {
    let caps = ShaderCaps::default();
    let es3_vertex = "\
#version 300 es
in vec4 aPosition;
void main() {
  gl_Position = aPosition;
}
";
    let es3_fragment = "\
#version 300 es
precision mediump float;
out vec4 my_FragColor;
void main() {
  my_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
";
    let es1_vertex = "\
precision mediump float;
attribute vec4 aPosition;
void main() {
  gl_Position = aPosition;
}
";
    let es1_fragment = "\
precision mediump float;
void main() {
  gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
";
    link_sources(es3_vertex, es3_fragment, true, caps, caps, &HashMap::new())
      .expect("GLSL ES 3.00 shaders link");
    link_sources(es1_vertex, es1_fragment, true, caps, caps, &HashMap::new())
      .expect("GLSL ES 1.00 shaders link");
    let mixed =
      link_sources(es3_vertex, es1_fragment, true, caps, caps, &HashMap::new())
        .expect_err("an ES 3.00 vertex shader with an ES 1.00 fragment shader");
    assert!(
      mixed.contains(
        "a GLSL ES 1.00 shader cannot link with a GLSL ES 3.00 shader"
      ),
      "{mixed}"
    );
    let mixed =
      link_sources(es1_vertex, es3_fragment, true, caps, caps, &HashMap::new())
        .expect_err("an ES 1.00 vertex shader with an ES 3.00 fragment shader");
    assert!(
      mixed.contains(
        "a GLSL ES 1.00 shader cannot link with a GLSL ES 3.00 shader"
      ),
      "{mixed}"
    );
  }

  #[test]
  fn essl3_rejects_packed_and_shared_uniform_blocks() {
    let caps = ShaderCaps::default();
    for layout in ["packed", "shared"] {
      let source = format!(
        "#version 300 es\nprecision mediump float;\nlayout({layout}) uniform foo {{ vec4 bar; }};\nout vec4 o;\nvoid main() {{ o = bar; }}\n"
      );
      let error =
        compile_shader(&source, Stage::Fragment, true, caps).expect_err(layout);
      assert!(
        error.contains("packed or shared layout"),
        "{layout}: {error}"
      );
    }
    let kept = "\
#version 300 es
precision mediump float;
#if 0
layout(packed) uniform hidden { vec4 bar; };
#endif
layout(std140) uniform foo { vec4 bar; };
out vec4 o;
void main() { o = bar; }
";
    compile_shader(kept, Stage::Fragment, true, caps)
      .expect("std140 compiles, and a deleted packed block does not");
  }

  #[test]
  fn essl3_rejects_array_ternary_and_sequence() {
    let caps = ShaderCaps::default();
    let reject = |source: &str| {
      let error =
        compile_shader(source, Stage::Fragment, true, caps).expect_err(source);
      assert!(
        error
          .contains("cannot be an operand of a ternary or sequence operator"),
        "{error}"
      );
    };
    reject(
      "\
#version 300 es
precision mediump float;
void main() {
  float a[3];
  float b[3];
  float c[3] = true ? a : b;
}
",
    );
    reject(
      "\
#version 300 es
precision mediump float;
struct MyStruct { bool a[3]; };
void main() {
  MyStruct b;
  MyStruct c;
  MyStruct d = true ? b : c;
}
",
    );
    reject(
      "\
#version 300 es
precision mediump float;
void main() {
  float a[3];
  float b[3] = (true, a);
}
",
    );
    reject(
      "\
#version 300 es
precision mediump float;
struct MyStruct { bool a[3]; };
void main() {
  MyStruct b;
  MyStruct c = (true, b);
}
",
    );
    let kept = "\
#version 300 es
precision mediump float;
struct Plain { float x; };
void main() {
  float a[3];
  float x = true ? a[0] : 1.0;
  float y = (1.0, 2.0);
  Plain p;
  Plain q;
  Plain r = true ? p : q;
  bool bit = true ? a[0] > 0.0 : false;
#if 0
  float hidden[2];
  float bad[2] = true ? hidden : hidden;
#endif
}
";
    compile_shader(kept, Stage::Fragment, true, caps).expect(
      "an element, a scalar sequence, and a struct without an array compile",
    );
  }

  #[test]
  fn unary_plus_on_a_struct_fails() {
    let caps = ShaderCaps::default();
    for ty in ["float", "vec2", "int", "ivec4", "bool", "bvec3"] {
      let error = fragment(
        &format!(
          "\
precision mediump float;
struct S {{ {ty} t; }};
void main() {{
  S a;
  S b = +a;
  gl_FragColor = vec4(0.0);
}}
"
        ),
        false,
        caps,
      )
      .expect_err(ty);
      assert!(
        error.contains("a struct cannot use a unary operator"),
        "{ty}: {error}"
      );
    }
    let essl3 = "\
#version 300 es
precision mediump float;
struct S { vec3 t; };
out vec4 o;
void main() {
  S a;
  S b = +a;
  o = vec4(0.0);
}
";
    let error = fragment(essl3, true, caps).expect_err("essl3");
    assert!(
      error.contains("a struct cannot use a unary operator"),
      "{error}"
    );
    let compiled = fragment(
      "\
precision mediump float;
struct S { float t; };
void main() {
  S a;
  a.t = 1.0;
  float x = +1.0;
  float y = +a.t;
  float z = a.t + a.t;
#if 0
  S hidden = +a;
#endif
  S c = a;
  gl_FragColor = vec4(x, y, z, c.t);
}
",
      false,
      caps,
    )
    .expect("float unary plus");
    assert!(compiled.contains("yz_frag_color"), "{compiled}");
  }

  #[test]
  fn essl1_rejects_array_ternary_and_sequence() {
    let caps = ShaderCaps::default();
    let reject = |source: &str| {
      let error = fragment(source, false, caps).expect_err(source);
      assert!(
        error
          .contains("cannot be an operand of a ternary or sequence operator"),
        "{error}"
      );
    };
    reject(
      "\
precision mediump float;
void main() {
  float a[3];
  float b[3];
  float c[3] = true ? a : b;
}
",
    );
    reject(
      "\
precision mediump float;
struct MyStruct { bool a[3]; };
void main() {
  MyStruct b;
  MyStruct c;
  MyStruct d = true ? b : c;
}
",
    );
    reject(
      "\
precision mediump float;
void main() {
  float a[3];
  float b[3] = (true, a);
}
",
    );
    let kept = "\
precision mediump float;
struct Plain { float x; };
void main() {
  float a[3];
  float x = true ? a[0] : 1.0;
  float y = (1.0, 2.0);
  Plain p;
  Plain q;
  Plain r = true ? p : q;
  gl_FragColor = vec4(x, y, r.x, 1.0);
}
";
    fragment(kept, false, caps)
      .expect("a scalar ternary and a plain struct compile");
  }

  #[test]
  fn varying_type_must_match_across_stages() {
    let caps = ShaderCaps::default();
    let read = |ty: &str| match ty {
      "float" => "vec4(v_varying, 0, 0, 0)",
      "vec2" => "vec4(v_varying, 0, 0)",
      "vec3" => "vec4(v_varying, 0)",
      "vec4" => "vec4(v_varying)",
      "mat2" | "mat3" | "mat4" => "vec4(v_varying[0][0], 0, 0, 0)",
      other => panic!("unexpected varying type {other}"),
    };
    let stage = |ty: &str, fragment: bool| {
      if fragment {
        format!(
          "precision mediump float;\nvarying {ty} v_varying;\nvoid main() {{ gl_FragColor = {}; }}\n",
          read(ty)
        )
      } else {
        format!(
          "attribute {ty} a_attribute;\nvarying {ty} v_varying;\nvoid main() {{\n  v_varying = a_attribute;\n  gl_Position = vec4(0,0,0,0);\n}}\n"
        )
      }
    };
    let links = |ty: &str| {
      link_sources(
        &stage(ty, false),
        &stage(ty, true),
        false,
        caps,
        caps,
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{ty} links: {error}"));
    };
    let mismatch = |vertex_ty: &str, fragment_ty: &str| {
      compile_shader(&stage(vertex_ty, false), Stage::Vertex, false, caps)
        .unwrap_or_else(|error| panic!("{vertex_ty} vertex compiles: {error}"));
      compile_shader(&stage(fragment_ty, true), Stage::Fragment, false, caps)
        .unwrap_or_else(|error| {
          panic!("{fragment_ty} fragment compiles: {error}")
        });
      let error = link_sources(
        &stage(vertex_ty, false),
        &stage(fragment_ty, true),
        false,
        caps,
        caps,
        &HashMap::new(),
      )
      .expect_err("type mismatch");
      assert!(
        error.contains("two types")
          || error.contains("no matching vertex output"),
        "{vertex_ty}/{fragment_ty}: {error}"
      );
    };
    links("float");
    links("vec4");
    links("mat4");
    mismatch("float", "vec2");
    mismatch("vec2", "vec3");
    mismatch("vec2", "vec4");
    mismatch("vec3", "vec4");
    mismatch("vec4", "mat4");
    mismatch("mat2", "mat3");
    mismatch("mat2", "mat4");
    mismatch("mat3", "mat4");
    let unread = |ty: &str, fragment: bool| {
      if fragment {
        format!(
          "precision mediump float;\nvarying {ty} v_varying;\nvoid main() {{ gl_FragColor = vec4(0.0); }}\n"
        )
      } else {
        format!(
          "attribute {ty} a_attribute;\nvarying {ty} v_varying;\nvoid main() {{\n  v_varying = a_attribute;\n  gl_Position = vec4(0.0);\n}}\n"
        )
      }
    };
    let error = link_sources(
      &unread("mat2", false),
      &unread("mat3", true),
      false,
      caps,
      caps,
      &HashMap::new(),
    )
    .expect_err("unread matrix types");
    assert!(
      error.contains("two types")
        || error.contains("no matching vertex output"),
      "{error}"
    );
    let error = link_sources(
      "attribute vec4 a;\nvarying vec4 v[2];\nvoid main() { v[0] = a; gl_Position = a; }\n",
      "precision mediump float;\nvarying vec4 v[4];\nvoid main() { gl_FragColor = v[0]; }\n",
      false,
      caps,
      caps,
      &HashMap::new(),
    )
    .expect_err("array size");
    assert!(error.contains("two types"), "{error}");
  }

  #[test]
  fn inactive_gl_fragcolor_does_not_add_an_output() {
    let vertex = "#version 300 es\nin vec4 position;\nvoid main() { gl_Position = position; }\n";
    let fragment = "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 pc_fragColor;\n#define gl_FragColor pc_fragColor\nvoid main() {\n  pc_fragColor = vec4(1.0);\n#if defined(TONE_MAPPING)\n  gl_FragColor.rgb = vec3(0.0);\n#endif\n}\n";
    let (_, fragment, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(!fragment.source.contains("yz_frag_color"));
    assert!(
      fragment
        .source
        .contains("layout(location = 0) out vec4 pc_fragColor")
        || fragment
          .source
          .contains("layout(location = 0) out  vec4 pc_fragColor")
    );
    assert!(fragment.source.contains("gl_FragColor"));
  }

  #[test]
  fn vertex_mat4_attribute_is_four_columns() {
    let vertex = "#version 300 es\nin mat4 instanceMatrix;\nin vec3 position;\nvoid main() {\n  gl_Position = instanceMatrix * vec4(position, 1.0);\n}\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let (vertex, _, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(vertex.source.contains("instanceMatrix_yz_c0"));
    assert!(vertex.source.contains("instanceMatrix_yz_c3"));
    assert!(vertex.source.contains(
      "mat4(instanceMatrix_yz_c0, instanceMatrix_yz_c1, instanceMatrix_yz_c2, instanceMatrix_yz_c3)"
    ));
    assert!(!vertex.source.contains("in mat4"));
    assert_eq!(vertex.inputs.len(), 2);
    assert_eq!(vertex.inputs[0].name, "instanceMatrix");
    assert_eq!(vertex.inputs[0].type_name, "mat4");
    assert_eq!(vertex.inputs[0].location, 0);
    assert_eq!(vertex.inputs[1].name, "position");
    assert_eq!(vertex.inputs[1].location, 4);
  }

  #[test]
  fn matrix_bind_location_overlaps_a_vector() {
    let vertex = "attribute mat2 matrix;\nattribute vec2 vector;\nvoid main() { gl_Position = vec4(vector * matrix, 0.0, 0.0); }\n";
    let fragment =
      "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    let mut overlap = HashMap::new();
    overlap.insert("matrix".to_string(), 0);
    overlap.insert("vector".to_string(), 1);
    let error = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &overlap,
    )
    .expect_err("overlap");
    assert!(error.contains("used twice"), "{error}");
    let mut room = HashMap::new();
    room.insert("matrix".to_string(), 0);
    room.insert("vector".to_string(), 2);
    let (vertex, _, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &room,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(vertex.inputs[0].name, "matrix");
    assert_eq!(vertex.inputs[0].location, 0);
    assert_eq!(vertex.inputs[1].name, "vector");
    assert_eq!(vertex.inputs[1].location, 2);
  }

  #[test]
  fn identifier_length_follows_the_webgl_version() {
    let caps = ShaderCaps::default();
    let vertex = |count: usize| {
      format!(
        "attribute float {};\nvoid main() {{ gl_Position = vec4(1.0); }}\n",
        "a".repeat(count)
      )
    };
    let fragment =
      "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    assert!(compile_shader(&vertex(256), Stage::Vertex, false, caps).is_ok());
    let over = compile_shader(&vertex(257), Stage::Vertex, false, caps);
    assert!(over.is_err(), "{over:?}");
    let defined = format!(
      "#define BAD {}\nvoid main() {{ gl_Position = vec4(1.0); }}\n",
      "X".repeat(257)
    );
    assert!(compile_shader(&defined, Stage::Vertex, false, caps).is_err());
    let es3 = |count: usize| {
      format!(
        "#version 300 es\nin float {};\nvoid main() {{ gl_Position = vec4(1.0); }}\n",
        "a".repeat(count)
      )
    };
    assert!(compile_shader(&es3(1024), Stage::Vertex, true, caps).is_ok());
    assert!(compile_shader(&es3(1025), Stage::Vertex, true, caps).is_err());
    assert!(
      link_sources(&vertex(256), fragment, false, caps, caps, &HashMap::new())
        .is_ok()
    );
    assert!(
      link_sources(&vertex(257), fragment, false, caps, caps, &HashMap::new())
        .is_err()
    );
  }

  #[test]
  fn sampler_array_of_one_accepts_index_zero() {
    let vertex = "attribute vec2 position;\nvoid main() { gl_Position = vec4(position, 0.0, 1.0); }\n";
    let fragment = "precision mediump float;\nuniform sampler2D directionalShadowMap[1];\nfloat texture2DCompare(sampler2D depths, vec2 uv, float compare) {\n  return texture2D(depths, uv).r + compare;\n}\nvoid main() {\n  gl_FragColor = vec4(texture2DCompare(directionalShadowMap[0], vec2(0.0), 0.5));\n}\n";
    let (_, fragment, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(
      fragment
        .source
        .contains("texture2D depths_yz_tex, sampler depths_yz_samp")
    );
    assert!(
      fragment
        .source
        .contains("sampler2D(depths_yz_tex, depths_yz_samp)")
    );
    assert!(
      fragment
        .source
        .contains("directionalShadowMap_yz_tex, directionalShadowMap_yz_samp")
    );
    assert!(!fragment.source.contains("sampler2D depths"));
  }

  #[test]
  fn shadow_and_integer_samplers_link() {
    let vertex = "#version 300 es\nvoid main() { gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n";
    let cases = [
      (
        "sampler2D",
        "texture(uniform0, vec2(0,0)).x",
        "sampler2D(uniform0_yz_tex, uniform0_yz_samp)",
        "uniform texture2D uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8B5E,
      ),
      (
        "sampler2DShadow",
        "texture(uniform0, vec3(0,1,0))",
        "sampler2DShadow(uniform0_yz_tex, uniform0_yz_samp)",
        "uniform texture2D uniform0_yz_tex",
        "uniform samplerShadow uniform0_yz_samp",
        0x8B62,
      ),
      (
        "samplerCubeShadow",
        "texture(uniform0, vec4(0,1,0,0))",
        "samplerCubeShadow(uniform0_yz_tex, uniform0_yz_samp)",
        "uniform textureCube uniform0_yz_tex",
        "uniform samplerShadow uniform0_yz_samp",
        0x8DC5,
      ),
      (
        "sampler2DArrayShadow",
        "texture(uniform0, vec4(0,1,0,0))",
        "sampler2DArrayShadow(uniform0_yz_tex, uniform0_yz_samp)",
        "uniform texture2DArray uniform0_yz_tex",
        "uniform samplerShadow uniform0_yz_samp",
        0x8DC4,
      ),
      (
        "isampler2D",
        "texture(uniform0, vec2(0,0)).x",
        "texelFetch(isampler2D(uniform0_yz_tex, uniform0_yz_samp), ivec2(",
        "uniform itexture2D uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DCA,
      ),
      (
        "isamplerCube",
        "texture(uniform0, vec3(0,1,0)).x",
        "ivec4(0)",
        "uniform itextureCube uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DCC,
      ),
      (
        "isampler3D",
        "texture(uniform0, vec3(0,1,0)).x",
        "texelFetch(isampler3D(uniform0_yz_tex, uniform0_yz_samp), ivec3(",
        "uniform itexture3D uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DCB,
      ),
      (
        "isampler2DArray",
        "texture(uniform0, vec3(0,1,0)).x",
        "texelFetch(isampler2DArray(uniform0_yz_tex, uniform0_yz_samp), ivec3(",
        "uniform itexture2DArray uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DCF,
      ),
      (
        "usampler2D",
        "texture(uniform0, vec2(0,0)).x",
        "texelFetch(usampler2D(uniform0_yz_tex, uniform0_yz_samp), ivec2(",
        "uniform utexture2D uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DD2,
      ),
      (
        "usamplerCube",
        "texture(uniform0, vec3(0,1,0)).x",
        "uvec4(0)",
        "uniform utextureCube uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DD4,
      ),
      (
        "usampler3D",
        "texture(uniform0, vec3(0,1,0)).x",
        "texelFetch(usampler3D(uniform0_yz_tex, uniform0_yz_samp), ivec3(",
        "uniform utexture3D uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DD3,
      ),
      (
        "usampler2DArray",
        "texture(uniform0, vec3(0,1,0)).x",
        "texelFetch(usampler2DArray(uniform0_yz_tex, uniform0_yz_samp), ivec3(",
        "uniform utexture2DArray uniform0_yz_tex",
        "uniform sampler uniform0_yz_samp",
        0x8DD7,
      ),
    ];
    for (ty, access, ctor, image, sampler_word, enum_) in cases {
      let fragment = format!(
        "#version 300 es\nprecision mediump float;\nuniform mediump {ty} uniform0;\nout vec4 myFragColor;\nvoid main() {{\n  myFragColor = vec4(0,{access},0,1);\n}}\n"
      );
      let (_, rewritten, plan) = link_sources(
        vertex,
        &fragment,
        true,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{ty}: {error}"));
      let rewritten = Rewritten {
        source: strip_renames(&rewritten.source),
        ..rewritten
      };
      assert!(
        rewritten.source.contains(ctor),
        "{ty} ctor missing from {}",
        rewritten.source
      );
      assert!(rewritten.source.contains(image), "{ty} image");
      assert!(
        rewritten.source.contains(sampler_word),
        "{ty} sampler word missing from {}",
        rewritten.source
      );
      assert_eq!(plan.samplers.len(), 1, "{ty}");
      assert_eq!(plan.samplers[0].kind.gl_enum(), enum_, "{ty}");
      assert_eq!(type_enum(ty), Some(enum_), "{ty}");
      if !ty.ends_with("Shadow") {
        assert!(
          !rewritten.source.contains("samplerShadow"),
          "{ty} must stay a filtering sampler"
        );
      }
      if ty.starts_with('i') || ty.starts_with('u') {
        assert!(
          !rewritten.source.contains(&format!("texture({ty}")),
          "{ty} still samples: {}",
          rewritten.source
        );
      }
    }
    let passed = "#version 300 es\nprecision mediump float;\nuniform mediump sampler2DShadow uniform0;\nfloat sampleShadow(mediump sampler2DShadow tex) {\n  return texture(tex, vec3(0.0, 1.0, 0.0));\n}\nout vec4 myFragColor;\nvoid main() {\n  myFragColor = vec4(0.0, sampleShadow(uniform0), 0.0, 1.0);\n}\n";
    let (_, rewritten, _) = link_sources(
      vertex,
      passed,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let rewritten = Rewritten {
      source: strip_renames(&rewritten.source),
      ..rewritten
    };
    assert!(
      rewritten
        .source
        .contains("texture2D tex_yz_tex, samplerShadow tex_yz_samp")
    );
    assert!(
      rewritten
        .source
        .contains("sampler2DShadow(tex_yz_tex, tex_yz_samp)")
    );
    assert!(
      rewritten
        .source
        .contains("sampleShadow(uniform0_yz_tex, uniform0_yz_samp)")
    );
    let passed_int = "#version 300 es\nprecision mediump float;\nuniform mediump isampler2D uniform0;\nuniform mediump isamplerCube cube0;\nint sampleTex(mediump isampler2D tex) {\n  return texture(tex, vec2(0.5, -0.25)).x;\n}\nint sampleCube(mediump isamplerCube tex) {\n  return texture(tex, vec3(0.0)).x;\n}\nout vec4 myFragColor;\nvoid main() {\n  myFragColor = vec4(float(sampleTex(uniform0) + sampleCube(cube0)));\n}\n";
    let (_, rewritten, _) = link_sources(
      vertex,
      passed_int,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let rewritten = Rewritten {
      source: strip_renames(&rewritten.source),
      ..rewritten
    };
    assert!(
      rewritten
        .source
        .contains("texelFetch(isampler2D(tex_yz_tex, tex_yz_samp), ivec2(")
    );
    assert!(rewritten.source.contains("ivec4(0)"));
    assert!(
      rewritten
        .source
        .contains("sampleTex(uniform0_yz_tex, uniform0_yz_samp)")
    );
    assert!(
      rewritten
        .source
        .contains("sampleCube(cube0_yz_tex, cube0_yz_samp)")
    );
    assert!(
      rewritten
        .source
        .contains("uniform itextureCube cube0_yz_tex")
    );
    assert!(!rewritten.source.contains("texture(isampler"));
  }

  #[test]
  fn ifdef_signature_keeps_one_live_brace() {
    let vertex =
      "attribute vec4 position;\nvoid main() { gl_Position = position; }\n";
    let fragment = "precision mediump float;\nuniform sampler2D map;\n#ifdef USE_IRIDESCENCE\nvec4 sampleMap(sampler2D tex, vec2 uv) {\n#else\nvec4 sampleMap(sampler2D tex, vec2 uv) {\n#endif\n  return texture2D(tex, uv);\n}\n#ifdef USE_ENVMAP\nvec4 textureCubeUV(sampler2D envMap, vec3 dir, float roughness) {\n  return texture2D(envMap, dir.xy);\n}\nvoid unused() { gl_FragColor = textureCubeUV(envMap, vec3(0.0), 0.0); }\n#endif\nvoid main() {\n  gl_FragColor = sampleMap(map, vec2(0.5));\n}\n";
    let (_, fragment, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(
      fragment
        .source
        .contains("texture2D tex_yz_tex, sampler tex_yz_samp")
    );
    assert!(fragment.source.contains("map_yz_tex, map_yz_samp"));
    assert!(fragment.source.contains("sampler2D envMap"));
  }

  #[test]
  fn ifdef_attributes_do_not_take_locations() {
    let vertex = "#version 300 es\n#ifdef USE_INSTANCING\nin mat4 instanceMatrix;\n#endif\n#ifdef USE_COLOR\nin vec3 color;\n#endif\nin vec3 position;\nin float scale;\nvoid main() {\n  gl_Position = vec4(position, 1.0);\n  gl_PointSize = scale;\n}\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let (vertex, _, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(
      vertex
        .inputs
        .iter()
        .any(|input| { input.name == "position" && input.location == 0 })
    );
    assert!(
      vertex
        .inputs
        .iter()
        .any(|input| input.name == "scale" && input.location == 1)
    );
    assert!(vertex.inputs.iter().all(|input| {
      input.name != "instanceMatrix" && input.name != "color"
    }));
    assert!(
      vertex
        .source
        .contains("layout(location = 0) in vec3 position")
    );
    assert!(!vertex.source.contains("layout(location = 0) in mat4"));
  }

  #[test]
  fn defined_branch_extracts_the_sampler() {
    let vertex = "#version 300 es\n#define USE_TEX\n#ifdef USE_TEX\nuniform sampler2D morphTexture;\n#endif\nin vec3 position;\nvoid main() { gl_Position = vec4(position, 1.0); }\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let (_, _, plan) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(
      plan
        .samplers
        .iter()
        .any(|sampler| sampler.name == "morphTexture")
    );
  }

  #[test]
  fn elif_keeps_the_taken_uniform() {
    let vertex = "#version 300 es\n#define USE_B\n#if defined(USE_A)\nuniform vec4 tint;\n#elif defined(USE_B)\nuniform vec4 tint;\n#else\nuniform vec4 tint;\n#endif\nin vec3 position;\nvoid main() { gl_Position = vec4(position, 1.0) + tint; }\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(1.0); }\n";
    let (vertex, _, plan) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
      plan
        .members
        .iter()
        .filter(|member| member.name == "tint")
        .count(),
      1
    );
    // The taken arm is hoisted. The other two declarations stay for naga
    // to delete with the failing conditions.
    assert_eq!(vertex.source.matches("uniform vec4 tint").count(), 2);
  }

  #[test]
  fn parameter_qualifier_is_not_a_shader_input() {
    let vertex = "#version 300 es\nfloat sized( const in float x ) { return x; }\nin vec3 position;\nin float scale;\nuniform mat4 modelViewMatrix;\nuniform mat4 projectionMatrix;\nvoid main() {\n  vec4 mvPosition = modelViewMatrix * vec4( position, 1.0 );\n  gl_PointSize = scale * ( 300.0 / - mvPosition.z );\n  gl_Position = projectionMatrix * mvPosition;\n  gl_Position.x += sized( scale );\n}\n";
    let fragment = "#version 300 es\nprecision highp float;\nuniform vec3 color;\nvec4 encode( in vec4 value ) { return value; }\nout vec4 fragColor;\nvoid main() {\n  if ( length( gl_PointCoord - vec2( 0.5, 0.5 ) ) > 0.475 ) discard;\n  fragColor = encode( vec4( color, 1.0 ) );\n}\n";
    let (vertex, fragment, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(vertex.inputs.iter().any(|input| input.name == "position"));
    assert!(vertex.inputs.iter().all(|input| input.name != "x"));
    assert!(fragment.inputs.iter().all(|input| input.name != "value"));
    assert!(vertex.source.contains("gl_PointSize"));
    assert!(fragment.source.contains("gl_PointCoord"));
    let lowered = lower_point_sprites(&vertex.source);
    assert!(!lowered.contains("gl_PointSize"));
    assert!(lowered.contains("gl_Position"));
    let lowered = lower_point_sprites(&fragment.source);
    assert!(!lowered.contains("gl_PointCoord"));
    assert!(lowered.contains("(vec2(0.5, 0.5))"));
    let commented =
      lower_point_sprites("// gl_PointSize stays\ngl_PointCoord;\n");
    assert!(commented.contains("// gl_PointSize stays"));
    assert!(commented.contains("(vec2(0.5, 0.5))"));
    assert!(!vertex.source.contains("layout(location = 0) in float x"));
    assert!(
      !fragment
        .source
        .contains("layout(location = 0) in vec4 value")
    );
  }

  #[test]
  fn es100_color_shader_compiles() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() {\n  gl_Position = a_pos;\n}\n";
    let fragment = "precision mediump float;\nuniform vec4 u_color;\nvoid main() {\n  gl_FragColor = u_color;\n}\n";
    let (vs, fs) = compile_pair(vertex, fragment);
    assert!(vs.source.starts_with("#version 450\n"));
    assert!(vs.source.contains("layout(location = 0) in vec4 a_pos"));
    assert!(vs.source.contains("gl_Position.y = -gl_Position.y;"));
    assert!(
      vs.source
        .contains("gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;")
    );
    assert!(!vs.source.contains("attribute"));
    assert!(fs.source.contains("yz_frag_color = u_color"));
    assert!(fs.source.contains(
      "layout(std140, set = 0, binding = 0) uniform yz_default_uniforms"
    ));
    assert!(fs.source.contains("vec4 u_color;"));
    assert!(!fs.source.contains("gl_FragColor"));
    assert!(!fs.source.contains("precision"));
  }

  #[test]
  fn frag_data_zero_is_the_color_output() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() {\n  gl_Position = a_pos;\n}\n";
    let fragment = "precision mediump float;\nuniform vec4 u_color;\nvoid main() {\n  gl_FragData[0] = u_color;\n}\n";
    let (_, fs) = compile_pair(vertex, fragment);
    assert!(fs.source.contains("yz_frag_color = u_color"));
    assert!(fs.source.contains("out vec4 yz_frag_color"));
    assert!(!fs.source.contains("gl_FragData"));
  }

  #[test]
  fn frag_data_one_is_draw_buffer_one() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() {\n  gl_Position = a_pos;\n}\n";
    let fragment = "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nvoid main() {\n  gl_FragData[0] = vec4(1.0);\n  gl_FragData[1] = vec4(0.0);\n}\n";
    let (_, fs, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      draw_caps(4),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(fs.source.contains("yz_frag_color = vec4(1.0)"));
    assert!(
      fs.source
        .contains("layout(location = 1) out vec4 yz_frag_data_1;")
    );
    assert!(fs.source.contains("yz_frag_data_1 = vec4(0.0)"));
    assert!(!fs.source.contains("gl_FragData"));
    assert_eq!(
      fs.outputs.iter().map(|output| output.location).max(),
      Some(1)
    );
  }

  #[test]
  fn assigning_frag_color_and_frag_data_fails() {
    let caps = ShaderCaps::default();
    let both = "precision mediump float;\nvoid main() {\n  gl_FragData[0] = vec4(1, 0, 0, 1);\n  gl_FragColor = vec4(0, 1, 0, 1);\n}\n";
    let error = fragment(both, false, caps).expect_err("both outputs");
    assert!(
      error
        .contains("a shader cannot assign both gl_FragColor and gl_FragData"),
      "{error}"
    );
    let swizzle = "precision mediump float;\nvoid main() {\n  gl_FragColor.xyz = vec3(1.0);\n  gl_FragData[1] += vec4(0.0);\n}\n";
    let error = fragment(swizzle, false, caps).expect_err("swizzle and index");
    assert!(
      error
        .contains("a shader cannot assign both gl_FragColor and gl_FragData"),
      "{error}"
    );
    let read = "precision mediump float;\nvoid main() {\n  gl_FragColor = gl_FragData[0];\n}\n";
    fragment(read, false, caps).expect("read of the other output");
    let hidden = "precision mediump float;\nvoid main() {\n#if 0\n  gl_FragData[0] = vec4(1.0);\n#endif\n  gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);\n}\n";
    let compiled = fragment(hidden, false, caps).expect("dead assignment");
    assert!(
      compiled.contains("yz_frag_color = vec4(0.0, 1.0, 0.0, 1.0)"),
      "{compiled}"
    );
  }

  #[test]
  fn webgl2_still_rewrites_es100_attributes() {
    let compiled = compile_shader(
      "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
      Stage::Vertex,
      true,
      ShaderCaps::default(),
    )
    .unwrap();
    assert!(compiled.contains("in vec4 a_pos"));
    assert!(!compiled.contains("attribute"));
  }

  #[test]
  fn comment_keeps_attribute_text() {
    let source = "// attribute stays here\nattribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
    let compiled =
      compile_shader(source, Stage::Vertex, false, ShaderCaps::default())
        .unwrap();
    assert!(compiled.contains("// attribute stays here"));
    assert!(compiled.contains("in vec4 a_pos"));
  }

  #[test]
  fn texture_call_splits_sampler() {
    let vertex = "attribute vec4 a_pos;\nvarying vec2 v_uv;\nvoid main() {\n  gl_Position = a_pos;\n  v_uv = a_pos.xy;\n}\n";
    let fragment = "precision mediump float;\nvarying vec2 v_uv;\nuniform sampler2D u_tex;\nvoid main() {\n  gl_FragColor = texture2D(u_tex, v_uv);\n}\n";
    let (_, fs) = compile_pair(vertex, fragment);
    assert!(
      fs.source
        .contains("texture(sampler2D(u_tex_yz_tex, u_tex_yz_samp), v_uv)")
    );
    assert!(fs.source.contains("uniform texture2D u_tex_yz_tex"));
    assert!(fs.source.contains("uniform sampler u_tex_yz_samp"));
  }

  #[test]
  fn unread_fragment_varying_is_dropped() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
    let fragment = "precision mediump float;\nvarying vec3 vNormal;\nvoid main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n";
    let (_, fs) = compile_pair(vertex, fragment);
    assert!(fs.inputs.iter().all(|input| input.name != "vNormal"));
    assert!(!fs.source.contains("vNormal"));
  }

  #[test]
  fn read_unmatched_varying_still_fails() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
    let fragment = "precision mediump float;\nvarying vec3 vNormal;\nvoid main() { gl_FragColor = vec4(vNormal, 1.0); }\n";
    let error = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .expect_err("unmatched varying");
    assert!(error.contains("vNormal"), "{error}");
    assert!(error.contains("no matching vertex output"), "{error}");
  }

  #[test]
  fn struct_uniform_is_emitted_once() {
    let vertex = "#version 300 es\nstruct Light { vec3 color; };\nuniform Light lights[1];\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos + vec4(lights[0].color, 0.0); }\n";
    let fragment = "#version 300 es\nprecision highp float;\nstruct Light { vec3 color; };\nuniform Light lights[1];\nout vec4 fragColor;\nvoid main() { fragColor = vec4(lights[0].color, 1.0); }\n";
    let (vertex, fragment, plan) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(plan.structs.len(), 1);
    assert_eq!(plan.members.len(), 1);
    assert_eq!(plan.members[0].name, "lights");
    assert_eq!(plan.members[0].count, 1);
    assert_eq!(vertex.source.matches("struct Light").count(), 1);
    assert_eq!(fragment.source.matches("struct Light").count(), 1);
    assert!(fragment.source.contains("Light lights[1]"));
    let struct_at = fragment.source.find("struct Light").unwrap();
    let block_at = fragment.source.find("yz_default_uniforms").unwrap();
    assert!(struct_at < block_at);
    let followed = "struct S { float a; };\nuniform S u;\nuniform float f;\nvoid main() { gl_Position = vec4(u.a + f); }\n";
    compile_shader(followed, Stage::Vertex, false, ShaderCaps::default())
      .expect("struct uniform followed by a float");
  }

  #[test]
  fn unnamed_struct_uniform_links() {
    let vertex = "uniform struct {\n  float f;\n  vec4 v;\n} u_struct;\nvoid main()\n{\n    gl_Position = u_struct.f * u_struct.v;\n}\n";
    let fragment = "void main()\n{\n    gl_FragColor = vec4(1.0);\n}\n";
    let (vertex, _, plan) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(plan.members.iter().any(|member| member.name == "u_struct"));
    assert!(
      plan
        .structs
        .iter()
        .any(|def| def.source.contains("float f"))
    );
    assert!(vertex.source.contains("u_struct.f * u_struct.v"));
    assert!(!vertex.source.contains("struct {"));
    let named = "uniform struct S {\n  vec4 v;\n} u;\nvoid main() { gl_Position = u.v; }\n";
    link_sources(
      named,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .expect("named struct uniform");
  }

  #[test]
  fn modf_links_as_a_helper() {
    let vertex = "attribute vec4 a;\nvoid main(){ gl_Position = a; }\n";
    let fragment = "precision mediump float;\nvoid main(){ float ip; float f = modf(1.5, ip); gl_FragColor = vec4(f); }\n";
    let (_, fs) = compile_pair(vertex, fragment);
    assert!(fs.source.contains("float yz_modf(float"));
    assert!(fs.source.contains("yz_modf(1.5, ip)"));
    assert!(!fs.source.contains(" modf("));
  }

  #[test]
  fn sampler_array_uses_a_constant_index() {
    let vertex = "attribute vec4 a;\nvarying vec2 v_uv;\nvoid main(){ gl_Position = a; v_uv = a.xy; }\n";
    let fragment = "precision mediump float;\nvarying vec2 v_uv;\nuniform sampler2D uTextures[2];\nvoid main(){\n  gl_FragColor = texture2D(uTextures[0], v_uv) + texture2D(uTextures[1], v_uv);\n}\n";
    let (_, fs, plan) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(plan.samplers.len(), 2);
    assert!(fs.source.contains("uTextures_0_yz_tex"));
    assert!(fs.source.contains("uTextures_1_yz_tex"));
    assert!(!fs.source.contains("uTextures_yz_tex"));
    assert!(fs.source.contains(
      "texture(sampler2D(uTextures_0_yz_tex, uTextures_0_yz_samp), v_uv)"
    ));
  }

  #[test]
  fn if_without_a_space_and_an_empty_macro_compile() {
    let fragment = "\
#ifdef GL_ES
precision mediump float;
#endif
#define t1 1
#if(t1==1)
#define t2 2
#endif
#define t8 8
#if defined t8
#define t9
#ifdef t9
#define t10 10
#endif
#elif
#define t11 11
#endif
void main() {
  int i = 0;
  i++;
  int sum = t1+t2+t8+t9+t10;
  gl_FragColor = vec4(float(sum), float(i), 0.0, 1.0);
}
";
    let (_, fragment) = compile_pair(
      "attribute vec4 a; void main(){ gl_Position = a; }\n",
      fragment,
    );
    assert!(fragment.source.contains("1+2+8+ +10"));
    assert!(fragment.source.contains("++"));
  }

  #[test]
  fn an_undefined_macro_in_if_fails_to_compile() {
    let caps = ShaderCaps::default();
    let illegal = "\
#if UNDEFINED_FOO
#else
precision mediump float;
void main() { gl_FragColor = vec4(0.0); }
#endif
";
    let error = fragment(illegal, false, caps).expect_err("undefined if");
    assert!(
      error.contains("an undefined macro UNDEFINED_FOO in #if"),
      "{error}"
    );
    let elif = "\
#if 0
#elif UNDEFINED_FOO
precision mediump float;
void main() { gl_FragColor = vec4(0.0); }
#endif
";
    let error = fragment(elif, false, caps).expect_err("undefined elif");
    assert!(
      error.contains("an undefined macro UNDEFINED_FOO in #if"),
      "{error}"
    );
    fragment(
      "\
#if defined(UNDEFINED_FOO)
#else
precision mediump float;
void main() { gl_FragColor = vec4(1.0); }
#endif
",
      false,
      caps,
    )
    .expect("defined");
    fragment(
      "\
#if 0
#if UNDEFINED_FOO
#endif
#endif
precision mediump float;
void main() { gl_FragColor = vec4(1.0); }
",
      false,
      caps,
    )
    .expect("dead if");
  }

  #[test]
  fn matrix_column_swizzle_assigns() {
    let vertex = "\
attribute vec4 a;
void main() {
  vec4 v1 = vec4(1.0);
  vec4 v2 = vec4(1.0);
  vec3 v3 = (v1 * v2).ywx;
  gl_Position = vec4(v3, v1.z);
}
";
    let fragment = "\
precision mediump float;
struct S { float x; };
void main() {
  float f, f1, f2;
  f = f1 = f2;
  f += f1 += f2;
  vec4 v, v1, v2;
  v = v1 = v2;
  v += v1 += v2;
  v.wx = v1.zx = v2.yx;
  v.wx += v1.zx += v2.yx;
  vec4 cols[2];
  cols[1].wx = vec4(1.0).yx;
  mat4 m, m1, m2;
  m = m1 = m2;
  m += m1 += m2;
  m[3].x = 1.0;
  m[3].wx = m1[2].zx = m2[1].yx;
  m[3].wx += m1[2].zx += m2[1].yx;
  mat4 am[4], am1[4], am2[4];
  am[3] = am1[2] = am2[1];
  am[3] += am1[2] += am2[1];
  am[3][3].wx = am1[2][2].zx = am2[1][1].yx;
  am[3][3].wx += am1[2][2].zx += am2[1][1].yx;
  am[3][3].wx += am1[2][2].zx += ++(am2[1][1].yx);
  am[3][3].wx += am1[2][2].zx += (am2[1][1].yx)++;
  S items[2];
  items[0].x = 1.0;
  gl_FragColor = vec4(am[3][3].z, m[3].w, v.w, f);
}
";
    let (vertex, fragment) = compile_pair(vertex, fragment);
    assert!(
      vertex.source.contains("(v1 * v2).ywx"),
      "a vector expression swizzle stays: {}",
      vertex.source
    );
    let source = &fragment.source;
    assert!(source.contains("v.wx"), "a vector swizzle stays: {source}");
    assert!(
      source.contains("v.wx +="),
      "a vector compound swizzle stays: {source}"
    );
    assert!(
      source.contains("cols[1].wx"),
      "a vector element swizzle stays: {source}"
    );
    assert!(
      source.contains("items[0].x"),
      "a struct field stays: {source}"
    );
    assert!(
      source.contains("am[3] ="),
      "a whole column assignment stays: {source}"
    );
    assert!(
      source.contains("am2[4];"),
      "each array name keeps its own size: {source}"
    );
    assert!(
      !source.contains("am[4],"),
      "a combined array declarator is split: {source}"
    );
    assert!(source.contains("yz_sw_set1_v4_x(m[3], 1.0)"), "{source}");
    assert!(
      source.contains(
        "yz_sw_set2_v4_wx(m[3], yz_sw_set2_v4_zx(m1[2], yz_sw_get2_v4_yx(m2[1])))"
      ),
      "{source}"
    );
    assert!(
      source.contains(
        "yz_sw_add2_v4_wx(m[3], yz_sw_add2_v4_zx(m1[2], yz_sw_get2_v4_yx(m2[1])))"
      ),
      "{source}"
    );
    assert!(
      source.contains(
        "yz_sw_set2_v4_wx(am[3][3], yz_sw_set2_v4_zx(am1[2][2], yz_sw_get2_v4_yx(am2[1][1])))"
      ),
      "{source}"
    );
    assert!(source.contains("yz_sw_pre2_v4_yx(am2[1][1])"), "{source}");
    assert!(source.contains("yz_sw_post2_v4_yx(am2[1][1])"), "{source}");
    assert!(
      source.contains(
        "vec4(yz_sw_get1_v4_z(am[3][3]), yz_sw_get1_v4_w(m[3]), v.w, f)"
      ),
      "{source}"
    );
    assert!(!source.contains("m[3].wx"), "{source}");
  }

  #[test]
  fn essl_rejects_gl_declarations_struct_varyings_and_a_late_version() {
    let error = fragment(
      "precision mediump float;\nvoid main(){ int gl_int; gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("declared gl_ name");
    assert!(error.contains("reserved identifier gl_int"), "{error}");
    let uniform = "precision mediump float;\nuniform float gl_foo;\nvoid main() { gl_FragColor = vec4(gl_foo, 0.0, 0.0, 1.0); }\n";
    let error =
      fragment(uniform, false, ShaderCaps::default()).expect_err("gl uniform");
    assert!(error.contains("reserved identifier gl_foo"), "{error}");
    fragment(
      "precision mediump float;\nvoid main(){ int a, gl_b; gl_FragColor = vec4(float(a)); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("second declarator");
    fragment(
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("built-in gl_ name");
    let error = fragment(
      "precision mediump float;\nvarying struct s { int i; } s1;\nvoid main(){}\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("varying struct");
    assert!(error.contains("a struct cannot be varying"), "{error}");
    fragment(
      "precision mediump float;\nvarying vec4 color;\nvoid main(){ gl_FragColor = color; }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("varying vector");
    let error = fragment(
      "#pragma debug(on)\n#version 100\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("pragma before version");
    assert!(error.contains("#version is not the first token"), "{error}");
    let error = fragment(
      "int i;\n#version 100\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("declaration before version");
    assert!(error.contains("#version is not the first token"), "{error}");
    fragment(
      "#version 100\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("version first");
  }

  #[test]
  fn essl3_version_directive_must_be_on_the_first_line() {
    let caps = ShaderCaps::default();
    let reject = |source: &str, stage: Stage| {
      let error = compile_shader(source, stage, true, caps).expect_err(source);
      assert!(error.contains("#version is not the first token"), "{error}");
    };
    reject(
      "\n#version 300 es\nprecision mediump float;\nin vec4 aPosition;\nvoid main() { gl_Position = aPosition; }\n",
      Stage::Vertex,
    );
    reject(
      "// This shader is wrong\n#version 300 es\nprecision mediump float;\nin vec4 aPosition;\nvoid main() { gl_Position = aPosition; }\n",
      Stage::Vertex,
    );
    reject(
      "\n#version 300 es\nprecision mediump float;\nout vec4 my_FragColor;\nvoid main() { my_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
      Stage::Fragment,
    );
    reject(
      "// This shader is wrong\n#version 300 es\nprecision mediump float;\nout vec4 my_FragColor;\nvoid main() { my_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }\n",
      Stage::Fragment,
    );
    reject(
      "/* note */#version 300 es\nvoid main() { gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
    );
    compile_shader(
      "#version 300 es\nprecision mediump float;\nin vec4 aPosition;\nvoid main() { gl_Position = aPosition; }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("version on the first line");
    compile_shader(
      " \t#version 300 es\nvoid main() { gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("spaces on the first line");
    compile_shader(
      "\n#version 100\nprecision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n",
      Stage::Fragment,
      true,
      caps,
    )
    .expect("es 1.00 allows a blank line");
    compile_shader(
      "// note\n#version 100\nprecision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n",
      Stage::Fragment,
      true,
      caps,
    )
    .expect("es 1.00 allows a comment");
  }

  #[test]
  fn invariant_fragment_builtins_compile() {
    let source = "\
precision mediump float;
invariant gl_FragColor;
invariant gl_FragData;
void main() {
  gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
}
";
    let compiled = fragment(source, false, ShaderCaps::default())
      .expect("invariant builtins");
    assert!(
      compiled.contains("yz_frag_color = vec4(0.0, 1.0, 0.0, 1.0)"),
      "{compiled}"
    );
    assert!(compiled.contains("out vec4 yz_frag_color"), "{compiled}");
    assert!(!compiled.contains("gl_FragData"), "{compiled}");
    assert!(!compiled.contains("invariant"), "{compiled}");
    fragment(
      "\
precision mediump float;
invariant varying vec4 color;
void main() { gl_FragColor = color; }
",
      false,
      ShaderCaps::default(),
    )
    .expect("invariant varying");
    fragment(
      "\
precision mediump float;
#if 1
invariant gl_FragColor;
#endif
void main() { gl_FragColor = vec4(1.0); }
",
      false,
      ShaderCaps::default(),
    )
    .expect("invariant in a live branch");
    fragment(
      "\
precision mediump float;
#if 0
invariant gl_FragColor;
#endif
void main() { gl_FragColor = vec4(1.0); }
",
      false,
      ShaderCaps::default(),
    )
    .expect("invariant in a dead branch");
    compile_shader(
      "invariant gl_Position;\nvoid main() { gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("invariant position");
  }

  #[test]
  fn varying_invariance_must_match_across_stages() {
    let caps = ShaderCaps::default();
    let links = |vertex: &str, fragment: &str, webgl2: bool| {
      compile_shader(vertex, Stage::Vertex, webgl2, caps)
        .unwrap_or_else(|error| panic!("vertex compiles: {error}"));
      compile_shader(fragment, Stage::Fragment, webgl2, caps)
        .unwrap_or_else(|error| panic!("fragment compiles: {error}"));
      link_sources(vertex, fragment, webgl2, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    };
    let mismatch = |vertex: &str, fragment: &str, text: &str| {
      compile_shader(vertex, Stage::Vertex, false, caps)
        .unwrap_or_else(|error| panic!("vertex compiles: {error}"));
      compile_shader(fragment, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("fragment compiles: {error}"));
      let error =
        link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
          .expect_err(text);
      assert!(error.contains(text), "{error}");
    };
    let vertex_variant = "\
varying vec4 v_varying;
void main() {
    gl_PointSize = 1.0;
    gl_Position = v_varying;
}
";
    let vertex_invariant = "\
invariant varying vec4 v_varying;
void main() {
    gl_Position = v_varying;
}
";
    let vertex_separate = "\
varying vec4 v_varying;
invariant v_varying;
void main() {
    gl_Position = v_varying;
}
";
    let vertex_pragma = "\
#pragma STDGL invariant(all)
varying vec4 v_varying;
void main() {
    gl_Position = v_varying;
}
";
    let fragment_variant = "\
precision mediump float;
varying vec4 v_varying;
void main() {
    gl_FragColor = v_varying;
}
";
    let fragment_invariant = "\
precision mediump float;
invariant varying vec4 v_varying;
void main() {
    gl_FragColor = v_varying;
}
";
    let fragment_separate = "\
precision mediump float;
varying vec4 v_varying;
invariant v_varying;
void main() {
    gl_FragColor = v_varying;
}
";
    let fragment_pragma = "\
#pragma STDGL invariant(all)
precision mediump float;
varying vec4 v_varying;
void main() {
    gl_FragColor = v_varying;
}
";
    mismatch(
      vertex_variant,
      fragment_invariant,
      "invariant in one shader",
    );
    mismatch(
      vertex_invariant,
      fragment_variant,
      "invariant in one shader",
    );
    mismatch(vertex_pragma, fragment_variant, "invariant in one shader");
    links(vertex_pragma, fragment_invariant, false);
    links(vertex_separate, fragment_invariant, false);
    links(vertex_invariant, fragment_separate, false);
    links(vertex_variant, fragment_pragma, false);
    mismatch(vertex_invariant, fragment_pragma, "invariant in one shader");
    let error = compile_shader(
      "\
invariant v_varying;
varying vec4 v_varying;
void main() { gl_Position = v_varying; }
",
      Stage::Vertex,
      false,
      caps,
    )
    .expect_err("invariant before the declaration");
    assert!(
      error.contains("must follow the varying declaration"),
      "{error}"
    );
    let error = fragment(
      "\
precision mediump float;
invariant v_varying;
varying vec4 v_varying;
void main() { gl_FragColor = v_varying; }
",
      false,
      caps,
    )
    .expect_err("fragment invariant before the declaration");
    assert!(
      error.contains("must follow the varying declaration"),
      "{error}"
    );
    links(
      "invariant gl_Position;\nvoid main() { gl_Position = vec4(0.0); }\n",
      "invariant gl_FragCoord;\nvoid main() { gl_FragColor = gl_FragCoord; }\n",
      false,
    );
    mismatch(
      "\
void main() {
    gl_PointSize = 1.0;
    gl_Position = vec4(0.0);
}
",
      "invariant gl_FragCoord;\nvoid main() { gl_FragColor = gl_FragCoord; }\n",
      "gl_FragCoord is invariant but gl_Position is not",
    );
    links(
      "invariant gl_Position;\nvoid main() { gl_Position = vec4(0.0); }\n",
      "void main() { gl_FragColor = gl_FragCoord; }\n",
      false,
    );
    links(
      "\
invariant gl_PointSize;
void main() {
    gl_PointSize = 1.0;
    gl_Position = vec4(0.0);
}
",
      "\
invariant gl_PointCoord;
void main() { gl_FragColor = vec4(gl_PointCoord, 0.0, 0.0); }
",
      false,
    );
    mismatch(
      "\
void main() {
    gl_PointSize = 1.0;
    gl_Position = vec4(0.0);
}
",
      "\
invariant gl_PointCoord;
void main() { gl_FragColor = vec4(gl_PointCoord, 0.0, 0.0); }
",
      "gl_PointCoord is invariant but gl_PointSize is not",
    );
    links(
      "\
invariant gl_PointSize;
void main() {
    gl_PointSize = 1.0;
    gl_Position = vec4(0.0);
}
",
      "void main() { gl_FragColor = vec4(gl_PointCoord, 0.0, 0.0); }\n",
      false,
    );
    links(
      vertex_variant,
      "\
void main() {
    gl_FragColor = gl_FrontFacing ? vec4(1.0) : vec4(0.0);
}
",
      false,
    );
    let error = fragment(
      "\
precision mediump float;
invariant gl_FrontFacing;
void main() {
    gl_FragColor = gl_FrontFacing ? vec4(1.0) : vec4(0.0);
}
",
      false,
      caps,
    )
    .expect_err("gl_FrontFacing");
    assert!(
      error.contains("gl_FrontFacing cannot be invariant"),
      "{error}"
    );
    links(
      "\
#pragma STDGL invariant(all)
void main() { gl_Position = vec4(1.0, 0.0, 0.0, 1.0); }
",
      "\
precision mediump float;
void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }
",
      false,
    );
    links(
      "\
#pragma STDGL invariant(all)
void main() {
    gl_PointSize = 1.0;
    gl_Position = vec4(0.0);
}
",
      "invariant gl_FragCoord;\nvoid main() { gl_FragColor = gl_FragCoord; }\n",
      false,
    );
    links(
      "void main() { gl_Position = vec4(0.0); }\n",
      "\
#pragma STDGL invariant(all)
void main() { gl_FragColor = gl_FragCoord; }
",
      false,
    );
    compile_shader(
      "\
varying vec4 v_varying;
#if 0
invariant not_yet;
#endif
void main() { gl_Position = v_varying; }
",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("deleted invariant");
    links(
      "\
#if 0
#pragma STDGL invariant(all)
#endif
varying vec4 v_varying;
void main() { gl_Position = v_varying; }
",
      fragment_variant,
      false,
    );
    links(
      "\
#if 0
invariant
#endif
varying vec4 v_varying;
void main() { gl_Position = v_varying; }
",
      fragment_variant,
      false,
    );
    let essl3_vertex = "\
#version 300 es
precision mediump float;
invariant out vec4 v_varying;
void main() {
    v_varying = vec4(0.0);
    gl_Position = v_varying;
}
";
    let essl3_separate = "\
#version 300 es
precision mediump float;
out vec4 v_varying;
invariant v_varying;
void main() {
    v_varying = vec4(0.0);
    gl_Position = v_varying;
}
";
    let essl3_pragma = "\
#version 300 es
#pragma STDGL invariant(all)
precision mediump float;
out vec4 v_varying;
void main() {
    v_varying = vec4(0.0);
    gl_Position = v_varying;
}
";
    let essl3_fragment = "\
#version 300 es
precision mediump float;
in vec4 v_varying;
out vec4 my_color;
void main() { my_color = v_varying; }
";
    links(essl3_vertex, essl3_fragment, true);
    links(essl3_separate, essl3_fragment, true);
    links(essl3_pragma, essl3_fragment, true);
    let error = fragment(
      "\
#version 300 es
precision mediump float;
#pragma STDGL invariant(all)
in vec4 v_varying;
out vec4 my_color;
void main() { my_color = v_varying; }
",
      true,
      caps,
    )
    .expect_err("essl3 fragment pragma");
    assert!(
      error.contains("not allowed in a fragment shader"),
      "{error}"
    );
    let error = fragment(
      "\
#version 300 es
precision mediump float;
invariant in vec4 v_varying;
out vec4 my_color;
void main() { my_color = v_varying; }
",
      true,
      caps,
    )
    .expect_err("essl3 invariant input");
    assert!(
      error.contains("not allowed in a fragment shader"),
      "{error}"
    );
  }

  #[test]
  fn a_recursive_function_fails_to_compile() {
    let mutual = "\
precision mediump float;
void a();
void b();
void main()
{
    a();
    gl_FragColor = vec4(0.0);
}
void a()
{
    b();
}
void b()
{
    a();
}
";
    let error = fragment(mutual, false, ShaderCaps::default())
      .expect_err("mutual recursion");
    assert!(
      error.contains("function a calls itself")
        || error.contains("function b calls itself"),
      "{error}"
    );
    let direct = "\
precision mediump float;
void a() { a(); }
void main() { gl_FragColor = vec4(1.0); }
";
    let error = fragment(direct, false, ShaderCaps::default())
      .expect_err("direct recursion");
    assert!(error.contains("function a calls itself"), "{error}");
    fragment(
      "\
precision mediump float;
void b() {}
void a() { b(); }
void main() { a(); gl_FragColor = vec4(1.0); }
",
      false,
      ShaderCaps::default(),
    )
    .expect("a call that does not recurse");
    fragment(
      "\
precision mediump float;
#if 0
void a() { a(); }
#endif
void main() { gl_FragColor = vec4(1.0); }
",
      false,
      ShaderCaps::default(),
    )
    .expect("recursion in a dead branch");
    let structured = "\
precision mediump float;
struct S { float x; };
S f() { return f(); }
void main() { gl_FragColor = vec4(f().x); }
";
    let error = fragment(structured, false, ShaderCaps::default())
      .expect_err("struct return recurses");
    assert!(error.contains("function f calls itself"), "{error}");
    let error = fragment(
      "\
#version 300 es
precision mediump float;
void a() { a(); }
void main() {}
",
      true,
      ShaderCaps::default(),
    )
    .expect_err("essl3 recursion");
    assert!(error.contains("function a calls itself"), "{error}");
  }

  #[test]
  fn essl_rejects_an_embedded_struct() {
    let embedded = "\
struct nesting1 {
  struct nesting2 {
    vec4 vector;
  } field2;
};
uniform nesting1 uniform1;
void main()
{
    gl_Position = uniform1.field2.vector;
}
";
    let error =
      compile_shader(embedded, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("embedded struct");
    assert!(
      error.contains("a struct cannot contain a struct definition"),
      "{error}"
    );
    compile_shader(
      "struct nesting1 { struct { vec4 vector; } field2; };\nvoid main(){ gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("anonymous embedded struct");
    compile_shader(
      "struct Inner { vec4 vector; };\nstruct Outer { Inner field; };\nuniform Outer u;\nvoid main(){ gl_Position = u.field.vector; }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("struct field");
    compile_shader(
      "struct Outer {\n#if 0\n  struct Inner { vec4 vector; } field;\n#endif\n  vec4 vector;\n};\nuniform Outer u;\nvoid main(){ gl_Position = u.vector; }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("deleted embedded struct");
    compile_shader(
      "#define FIELD struct Inner { vec4 vector; } field\nstruct Outer { FIELD; vec4 vector; };\nuniform Outer u;\nvoid main(){ gl_Position = u.vector; }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("macro embedded struct");
    let error = compile_shader(
      "#version 300 es\nstruct nesting1 { struct nesting2 { vec4 vector; } field2; };\nvoid main(){ gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      true,
      ShaderCaps::default(),
    )
    .expect_err("essl3 embedded struct");
    assert!(
      error.contains("a struct cannot contain a struct definition"),
      "{error}"
    );
    compile_shader(
      "void main(){ struct A { struct B { float x; } b; } a; gl_Position = vec4(a.b.x); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("local embedded struct");
    compile_shader(
      "void main(){\n  struct Outer {\n#if 0\n    struct Inner { float x; } f;\n#endif\n    float x;\n  } o;\n  o.x = 1.0;\n  gl_Position = vec4(o.x);\n}\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("deleted local embedded struct");
  }

  #[test]
  fn essl1_rejects_struct_nesting_past_four() {
    let caps = ShaderCaps::default();
    let exceeds = "\
struct nesting5 { vec4 vecfield; };
struct nesting4 { nesting5 field5; };
struct nesting3 { nesting4 field4; };
struct nesting2 { nesting3 field3; };
struct nesting1 { nesting2 field2; };
uniform nesting1 uniform1;
void main() {
  gl_Position = uniform1.field2.field3.field4.field5.vecfield;
}
";
    let error = compile_shader(exceeds, Stage::Vertex, false, caps)
      .expect_err("five levels");
    assert!(
      error.contains("a structure nested more than four levels deep"),
      "{error}"
    );
    let under = "\
struct nesting4 { vec4 vecfield; };
struct nesting3 { nesting4 field4; };
struct nesting2 { nesting3 field3; };
struct nesting1 { nesting2 field2; };
uniform nesting1 uniform1;
void main() {
  gl_Position = uniform1.field2.field3.field4.vecfield;
}
";
    compile_shader(under, Stage::Vertex, false, caps).expect("four levels");
    let hidden = "\
#if 0
struct nesting5 { vec4 vecfield; };
struct nesting4 { nesting5 field5; };
struct nesting3 { nesting4 field4; };
struct nesting2 { nesting3 field3; };
struct nesting1 { nesting2 field2; };
#endif
void main() { gl_Position = vec4(1.0); }
";
    compile_shader(hidden, Stage::Vertex, false, caps)
      .expect("nesting in a dead branch");
    let essl3 = format!("#version 300 es\n{exceeds}");
    compile_shader(&essl3, Stage::Vertex, true, caps)
      .expect("essl3 keeps five levels");
  }

  #[test]
  fn essl1_rejects_implicit_int_and_float() {
    let caps = ShaderCaps::default();
    let rejected = [
      "void main() { float f = 1.0 + 1; gl_Position = vec4(f); }\n",
      "void main() { mat2 f = mat2(1.0) + 1; gl_Position = vec4(0.0); }\n",
      "void main() { vec2 f = vec2(1.0, 2.0) + ivec2(1, 2); gl_Position = vec4(f, 0.0, 1.0); }\n",
      "void main() { float f = -123; gl_Position = vec4(f); }\n",
      "void main() { vec4 f = ivec4(1, 2, 3, 4); gl_Position = f; }\n",
      "struct Foo { float bar; }; void main() { Foo foo = Foo(1); gl_Position = vec4(foo.bar); }\n",
      "float foo(float f) { return f; } void main() { gl_Position = vec4(foo(1)); }\n",
      "vec2 foo(vec2 f) { return f; } void main() { gl_Position = vec4(foo(ivec2(1, 2)), 0.0, 1.0); }\n",
      "void main() { bool b = 1.0 == 1; gl_Position = vec4(float(b)); }\n",
      "void main() { bool b = 1.0 <= 1; gl_Position = vec4(float(b)); }\n",
      "void main() { bool b = vec2(1.0, 2.0) != ivec2(1, 2); gl_Position = vec4(float(b)); }\n",
      "void main() { float f = true ? 1.0 : 1; gl_Position = vec4(f); }\n",
      "void main() { vec2 f = true ? vec2(1.0, 2.0) : ivec2(1, 2); gl_Position = vec4(f, 0.0, 1.0); }\n",
    ];
    for source in rejected {
      let error =
        compile_shader(source, Stage::Vertex, false, caps).expect_err(source);
      assert!(
        error.contains("no implicit conversion")
          || error.contains("ternary branches have different types")
          || error.contains("an integer cannot initialize a float"),
        "{source} {error}"
      );
    }
    let accepted = [
      "void main() { float f = 1.0 + 1.0; gl_Position = vec4(f); }\n",
      "void main() { float f = float(1); gl_Position = vec4(f); }\n",
      "void main() { vec4 v = vec4(1); gl_Position = v; }\n",
      "void main() { mat2 m = mat2(1.0) * 1.0; gl_Position = vec4(m[0], 0.0, 1.0); }\n",
      "struct Foo { float bar; }; void main() { Foo foo = Foo(1.0); gl_Position = vec4(foo.bar); }\n",
      "float foo(float f) { return f; } void main() { gl_Position = vec4(foo(1.0)); }\n",
      "void main() { int i = 1 + 2; gl_Position = vec4(float(i)); }\n",
      "#if 0\nvoid hidden() { float f = 1.0 + 1; }\n#endif\nvoid main() { gl_Position = vec4(1.0); }\n",
    ];
    for source in accepted {
      compile_shader(source, Stage::Vertex, false, caps).expect(source);
    }
    compile_shader(
      "#version 300 es\nvoid main() { float f = 1.0 + 1; gl_Position = vec4(f); }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("essl3 converts an int literal");
    compile_shader(
      "#version 300 es\nvoid main() { float f = -123; gl_Position = vec4(f); }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("essl3 assigns an int");
  }

  #[test]
  fn macros_expand_before_lowering() {
    let vertex = "#version 300 es\n#define NUM 2\nin vec4 a_pos;\nout vec2 v_uv;\nvoid main(){ gl_Position = a_pos; v_uv = a_pos.xy; }\n";
    let fragment = "#version 300 es\nprecision highp float;\n#define NUM 2\n#define saturate(a) clamp(a, 0.0, 1.0)\n#ifdef GL_ES\n#define in varying\n#define finalColor gl_FragColor\n#define texture texture2D\n#endif\nuniform sampler2D u_tex;\nuniform vec4 tint[NUM];\nin vec2 v_uv;\nvoid main(){ finalColor = texture(u_tex, saturate(v_uv)) + tint[0]; }\n";
    let (_, fragment, plan) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(
      plan
        .members
        .iter()
        .any(|member| member.name == "tint" && member.count == 2)
    );
    assert!(fragment.source.contains("clamp("));
    assert!(fragment.source.contains("yz_frag_color"));
    assert!(fragment.source.contains("u_tex_yz_tex"));
    assert!(fragment.inputs.iter().any(|input| input.name == "v_uv"));
  }

  #[test]
  fn an_unclosed_macro_call_ends_after_the_replacement() {
    let source = "\
#define m(a)
#define a m((a)
a)
precision mediump float;
void main() { gl_FragColor = vec4(0.0); }
";
    let compiled =
      fragment(source, false, ShaderCaps::default()).expect("tricky macro");
    assert!(compiled.contains("yz_frag_color = vec4(0.0)"), "{compiled}");
    assert!(!compiled.contains("unbalanced"), "{compiled}");
  }

  #[test]
  fn gl_es_in_macro_links_a_varying() {
    let vertex = "attribute vec4 a_pos;\nvarying vec3 vColor;\nvoid main(){ gl_Position = a_pos; vColor = a_pos.xyz; }\n";
    let fragment = "#ifdef GL_ES\n#define in varying\n#endif\nprecision mediump float;\nin vec3 vColor;\nvoid main(){ gl_FragColor = vec4(vColor, 1.0); }\n";
    let (_, fragment) = compile_pair(vertex, fragment);
    assert!(fragment.inputs.iter().any(|input| input.name == "vColor"));
    assert!(fragment.source.contains("yz_frag_color"));
  }

  #[test]
  fn missing_version_and_rejected_source() {
    let compiled = compile_shader(
      "attribute vec4 a; void main() { gl_Position = a; }",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .unwrap();
    assert!(compiled.contains("#version 450"));
    let error = compile_shader(
      "this is not a shader",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("garbage must fail");
    assert!(!error.is_empty());
  }

  #[test]
  fn named_block_members_are_not_loose_uniforms() {
    let vertex = "#version 300 es\nlayout(std140) uniform Globals { mat4 view; vec4 tint; };\nuniform vec4 color;\nvoid main() { gl_Position = view * vec4(0.0) + tint + color; }\n";
    let fragment = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let plan = prepare(vertex, fragment, true).unwrap();
    assert!(plan.members.iter().any(|member| member.name == "color"));
    assert!(
      !plan
        .members
        .iter()
        .any(|member| member.name == "view" || member.name == "tint")
    );
    assert_eq!(plan.blocks.len(), 1);
    assert_eq!(plan.blocks[0].name, "Globals");
    assert!(plan.blocks[0].instance.is_none());
    let names: Vec<_> = plan.blocks[0]
      .members
      .iter()
      .map(|member| member.name.as_str())
      .collect();
    assert_eq!(names, ["view", "tint"]);
  }

  #[test]
  fn webgl2_texture_and_block() {
    let vertex =
      "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nlayout(std140) uniform Color { vec4 u_color; };\nout vec4 o;\nvoid main() { o = texture(u_tex, vec2(0.0)); }\n";
    let plan = prepare(vertex, fragment, true).unwrap();
    assert_eq!(plan.blocks.len(), 1);
    assert_eq!(plan.blocks[0].name, "Color");
    assert!(plan.blocks[0].instance.is_none());
    assert_eq!(plan.blocks[0].members.len(), 1);
    assert_eq!(plan.blocks[0].members[0].name, "u_color");
    let varyings = HashMap::new();
    let vs = rewrite(RewriteInput {
      source: vertex,
      stage: Stage::Vertex,
      webgl2: true,
      caps: ShaderCaps::default(),
      plan: &plan,
      attrib_locations: &HashMap::new(),
      varying_locations: &varyings,
      strip_unmatched: false,
    })
    .unwrap();
    let fs = rewrite(RewriteInput {
      source: fragment,
      stage: Stage::Fragment,
      webgl2: true,
      caps: ShaderCaps::default(),
      plan: &plan,
      attrib_locations: &HashMap::new(),
      varying_locations: &varyings,
      strip_unmatched: false,
    })
    .unwrap();
    parse_naga(&vs.source, Stage::Vertex).unwrap_or_else(|error| {
      panic!("{error}\n{}", vs.source);
    });
    parse_naga(&fs.source, Stage::Fragment).unwrap_or_else(|error| {
      panic!("{error}\n{}", fs.source);
    });
    assert!(fs.source.contains("binding = "));
    assert!(fs.source.contains("uniform Color"));
    assert!(!fs.source.contains("#version 300"));
  }

  #[test]
  fn bind_attrib_location_is_honored() {
    let mut locations = HashMap::new();
    locations.insert("a_pos".to_string(), 3);
    let source = "attribute vec4 a_pos; void main() { gl_Position = a_pos; }";
    let plan = prepare(source, "", false).unwrap();
    let rewritten = rewrite(RewriteInput {
      source,
      stage: Stage::Vertex,
      webgl2: false,
      caps: ShaderCaps::default(),
      plan: &plan,
      attrib_locations: &locations,
      varying_locations: &HashMap::new(),
      strip_unmatched: false,
    })
    .unwrap();
    assert!(
      rewritten
        .source
        .contains("layout(location = 3) in vec4 a_pos")
    );
    assert_eq!(rewritten.inputs[0].location, 3);
  }

  #[test]
  fn attribute_and_varying_locations_are_separate() {
    let vertex = "#version 300 es\nin vec2 aPosition;\nin vec2 aUV;\nout vec4 vColor;\nout vec2 vUV;\nin vec4 aColor;\nvoid main() {\n  gl_Position = vec4(aPosition, 0.0, 1.0);\n  vColor = aColor;\n  vUV = aUV;\n}\n";
    let fragment = "#version 300 es\nprecision mediump float;\nin vec4 vColor;\nin vec2 vUV;\nout vec4 finalColor;\nvoid main() { finalColor = vColor; }\n";
    let mut attribs = HashMap::new();
    attribs.insert("aColor".to_string(), 0);
    attribs.insert("aPosition".to_string(), 1);
    attribs.insert("aUV".to_string(), 2);
    let (vertex, fragment, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &attribs,
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let location = |vars: &[crate::glsl::IoVar], name: &str| {
      vars.iter().find(|var| var.name == name).unwrap().location
    };
    assert_eq!(location(&vertex.inputs, "aColor"), 0);
    assert_eq!(location(&vertex.inputs, "aPosition"), 1);
    assert_eq!(location(&vertex.outputs, "vColor"), 0);
    assert_eq!(location(&fragment.inputs, "vColor"), 0);
    assert_eq!(location(&fragment.outputs, "finalColor"), 0);
  }

  #[test]
  fn fragment_output_array_occupies_consecutive_locations() {
    let vertex = "#version 300 es\nvoid main() { gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nlayout(location = 2) out vec4 fragColor0;\nlayout(location = 0) out vec4 fragColor1;\nvoid main() {\n  fragColor0 = vec4(0.0);\n  fragColor1 = vec4(0.0);\n}\n";
    let (_, fragment, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let location = |name: &str| {
      fragment
        .outputs
        .iter()
        .find(|var| var.name == name)
        .unwrap()
    };
    assert_eq!(location("fragColor0").location, 2);
    assert_eq!(location("fragColor0").elements, 1);
    assert_eq!(location("fragColor1").location, 0);
    assert_eq!(location("fragColor1").elements, 1);

    let array = "#version 300 es\nprecision mediump float;\nout vec4 fragColor[2];\nout vec4 extra;\nvoid main() {\n  fragColor[0] = vec4(0.0);\n  fragColor[1] = vec4(0.0);\n  extra = vec4(0.0);\n}\n";
    let error = link_sources(
      vertex,
      array,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .expect_err("two outputs");
    assert!(
      error.contains("fragment outputs need explicit locations"),
      "{error}"
    );
  }

  #[test]
  fn fragment_outputs_need_explicit_locations() {
    let vertex = "#version 300 es\nvoid main() { gl_Position = vec4(0.0, 0.0, 0.0, 1.0); }\n";
    let link = |fragment: &str| {
      link_sources(
        vertex,
        fragment,
        true,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
    };
    let missing = "#version 300 es\nprecision mediump float;\nout mediump vec4 color0;\nout mediump vec4 color1;\nvoid main() {\n  color0 = vec4(1.0, 0.0, 0.0, 1.0);\n  color1 = vec4(0.0, 1.0, 0.0, 1.0);\n}\n";
    let error = link(missing).expect_err("precision outputs");
    assert!(
      error.contains("fragment outputs need explicit locations"),
      "{error}"
    );
    let comma = "#version 300 es\nprecision mediump float;\nout vec4 a, b;\nvoid main() { a = vec4(0.0); b = vec4(0.0); }\n";
    let error = link(comma).expect_err("two names");
    assert!(
      error.contains("fragment outputs need explicit locations"),
      "{error}"
    );
    let mixed = "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 a;\nout vec4 b;\nvoid main() { a = vec4(0.0); b = vec4(0.0); }\n";
    let error = link(mixed).expect_err("one location");
    assert!(
      error.contains("fragment outputs need explicit locations"),
      "{error}"
    );
    let single = "#version 300 es\nprecision mediump float;\nout mediump vec4 color0;\nvoid main() { color0 = vec4(1.0); }\n";
    let (_, fragment, _) = link(single).expect("one output");
    assert_eq!(fragment.outputs.len(), 1);
    assert_eq!(fragment.outputs[0].name, "color0");
    assert_eq!(fragment.outputs[0].location, 0);
    assert!(fragment.source.contains("layout(location = 0)"));
    assert!(fragment.source.contains("color0"));
    let array = "#version 300 es\nprecision mediump float;\nout vec4 fragColor[2];\nvoid main() {\n  fragColor[0] = vec4(0.0);\n  fragColor[1] = vec4(0.0);\n}\n";
    let (_, fragment, _) = link(array).expect("one array");
    let frag = fragment
      .outputs
      .iter()
      .find(|var| var.name == "fragColor")
      .unwrap();
    assert_eq!(frag.location, 0);
    assert_eq!(frag.elements, 2);
    assert!(
      fragment
        .source
        .contains("layout(location = 0) out vec4 fragColor[2]")
    );
    let located = "#version 300 es\nprecision mediump float;\nlayout(location = 1) out mediump vec4 color0;\nlayout(location = 0) out mediump vec4 color1;\nvoid main() {\n  color0 = vec4(0.0);\n  color1 = vec4(0.0);\n}\n";
    let (_, fragment, _) = link(located).expect("explicit locations");
    let at = |name: &str| {
      fragment
        .outputs
        .iter()
        .find(|var| var.name == name)
        .unwrap()
        .location
    };
    assert_eq!(at("color0"), 1);
    assert_eq!(at("color1"), 0);
    let pair = "#version 300 es\nprecision mediump float;\nlayout(location = 2) out vec4 a, b;\nvoid main() { a = vec4(0.0); b = vec4(0.0); }\n";
    let (_, fragment, _) = link(pair).expect("one explicit declaration");
    let at = |name: &str| {
      fragment
        .outputs
        .iter()
        .find(|var| var.name == name)
        .unwrap()
        .location
    };
    assert_eq!(at("a"), 2);
    assert_eq!(at("b"), 3);
  }

  #[test]
  fn early_return_also_remaps_clip_z() {
    let source = "attribute vec4 a; void main() { if (a.x < 0.0) return; gl_Position = a; }";
    let compiled =
      compile_shader(source, Stage::Vertex, false, ShaderCaps::default())
        .unwrap();
    assert_eq!(
      compiled
        .matches("gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;")
        .count(),
      2
    );
  }

  fn caps_on() -> ShaderCaps {
    ShaderCaps {
      derivatives: true,
      texture_lod: true,
      frag_depth: true,
      draw_buffers: false,
      max_draw_buffers: 0,
    }
  }

  fn draw_caps(max: u32) -> ShaderCaps {
    ShaderCaps {
      draw_buffers: true,
      max_draw_buffers: max,
      ..ShaderCaps::default()
    }
  }

  fn fragment(
    source: &str,
    webgl2: bool,
    caps: ShaderCaps,
  ) -> Result<String, String> {
    compile_shader(source, Stage::Fragment, webgl2, caps)
  }

  #[test]
  fn derivatives_stay_off_until_the_shader_enables_them() {
    let body = "precision mediump float;\nvoid main(){ gl_FragColor = vec4(dFdx(1.0)); }\n";
    let enabled =
      format!("#extension GL_OES_standard_derivatives : enable\n{body}");
    let error = fragment(body, false, caps_on()).expect_err("directive");
    assert!(
      error.contains("dFdx requires OES_standard_derivatives"),
      "{error}"
    );
    let error =
      fragment(&enabled, false, ShaderCaps::default()).expect_err("cap");
    assert!(
      error.contains("GL_OES_standard_derivatives is not enabled"),
      "{error}"
    );
    let compiled = fragment(&enabled, false, caps_on()).expect("both");
    assert!(compiled.contains("dFdx(1.0)"));
    let vertex = "#extension GL_OES_standard_derivatives : enable\nattribute vec4 a;\nvoid main(){ gl_Position = vec4(dFdx(a.x)); }\n";
    let error = compile_shader(vertex, Stage::Vertex, false, caps_on())
      .expect_err("vertex");
    assert!(
      error.contains("dFdx requires OES_standard_derivatives"),
      "{error}"
    );
    let warned =
      format!("#extension GL_OES_standard_derivatives : warn\n{body}");
    assert!(fragment(&warned, false, caps_on()).is_err());
    let disabled = format!(
      "#extension GL_OES_standard_derivatives : enable\n#extension GL_OES_standard_derivatives : disable\n{body}"
    );
    assert!(fragment(&disabled, false, caps_on()).is_err());
    let cleared = format!(
      "#extension GL_OES_standard_derivatives : enable\n#extension all : disable\n{body}"
    );
    assert!(fragment(&cleared, false, caps_on()).is_err());
    let warned_all = format!(
      "#extension GL_OES_standard_derivatives : enable\n#extension all : warn\n{body}"
    );
    assert!(fragment(&warned_all, false, caps_on()).is_ok());
    let error =
      fragment("#extension all : enable\nvoid main(){}\n", false, caps_on())
        .expect_err("all");
    assert!(
      error.contains("#extension all cannot be enabled"),
      "{error}"
    );
    let error = fragment(
      "#extension GL_OES_standard_derivatives : enable\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("enable without a call");
    assert!(error.contains("is not enabled"), "{error}");
  }

  #[test]
  fn texture_lod_keeps_vertex_calls_and_gates_the_ext_names() {
    let vertex = "attribute vec4 a_pos;\nuniform sampler2D u_tex;\nvoid main(){ gl_Position = texture2DLod(u_tex, a_pos.xy, 0.0); }\n";
    let compiled =
      compile_shader(vertex, Stage::Vertex, false, ShaderCaps::default())
        .expect("vertex lod");
    assert!(compiled.contains("textureLod(sampler2D("));
    let implicit = "attribute vec4 a_pos;\nuniform sampler2D u_tex;\nvoid main(){ gl_Position = texture2D(u_tex, a_pos.xy); }\n";
    let compiled =
      compile_shader(implicit, Stage::Vertex, false, ShaderCaps::default())
        .expect("vertex texture2D");
    assert!(
      compiled.contains("textureLod(sampler2D(") && compiled.contains(", 0.0)"),
      "{compiled}"
    );
    let cube = "attribute vec4 a_pos;\nuniform samplerCube u_tex;\nvoid main(){ gl_Position = textureCube(u_tex, a_pos.xyz); }\n";
    let compiled =
      compile_shader(cube, Stage::Vertex, false, ShaderCaps::default())
        .expect("vertex textureCube");
    assert!(compiled.contains("textureLod(samplerCube("), "{compiled}");
    assert!(compiled.contains(", 0.0)"), "{compiled}");
    let proj = "attribute vec4 a_pos;\nuniform sampler2D u_tex;\nvoid main(){ gl_Position = texture2DProj(u_tex, a_pos); }\n";
    let compiled =
      compile_shader(proj, Stage::Vertex, false, ShaderCaps::default())
        .expect("vertex texture2DProj");
    assert!(compiled.contains("textureProjLod(sampler2D("), "{compiled}");
    assert!(compiled.contains(", 0.0)"), "{compiled}");
    let biased = "attribute vec4 a_pos;\nuniform sampler2D u_tex;\nvoid main(){ gl_Position = texture2D(u_tex, a_pos.xy, 1.0); }\n";
    let error =
      compile_shader(biased, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("vertex bias");
    assert!(
      error.contains("texture2D bias is not available in a vertex shader"),
      "{error}"
    );
    let fragment_sample = "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2D(u_tex, vec2(0.0)); }\n";
    let compiled = compile_shader(
      fragment_sample,
      Stage::Fragment,
      false,
      ShaderCaps::default(),
    )
    .expect("fragment texture2D");
    assert!(compiled.contains("texture(sampler2D("), "{compiled}");
    assert!(!compiled.contains("textureLod("), "{compiled}");
    let unsuffixed = "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLod(u_tex, vec2(0.0), 0.0); }\n";
    let error = fragment(unsuffixed, false, caps_on()).expect_err("unsuffixed");
    assert!(
      error.contains("texture2DLod is not available in a fragment shader"),
      "{error}"
    );
    let ext = "#extension GL_EXT_shader_texture_lod : enable\nprecision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLodEXT(u_tex, vec2(0.0), 0.0); }\n";
    let error = fragment(ext, false, ShaderCaps::default()).expect_err("cap");
    assert!(
      error.contains("GL_EXT_shader_texture_lod is not enabled"),
      "{error}"
    );
    let error = fragment(
      "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLodEXT(u_tex, vec2(0.0), 0.0); }\n",
      false,
      caps_on(),
    )
    .expect_err("directive");
    assert!(
      error.contains("texture2DLodEXT requires EXT_shader_texture_lod"),
      "{error}"
    );
    let compiled = fragment(ext, false, caps_on()).expect("ext lod");
    assert!(compiled.contains("textureLod(sampler2D("));
    let grads = "#extension GL_EXT_shader_texture_lod : enable\nprecision mediump float;\nuniform sampler2D u_tex;\nuniform samplerCube u_cube;\nvarying vec2 v_uv;\nvarying vec3 v_dir;\nvoid main(){\n  gl_FragColor = texture2DGradEXT(u_tex, v_uv, v_uv, v_uv);\n  gl_FragColor += texture2DProjGradEXT(u_tex, vec3(v_uv, 1.0), v_uv, v_uv);\n  gl_FragColor += texture2DProjLodEXT(u_tex, vec3(v_uv, 1.0), 0.0);\n  gl_FragColor += textureCubeGradEXT(u_cube, v_dir, v_dir, v_dir);\n}\n";
    let compiled = fragment(grads, false, caps_on()).expect("grads");
    assert!(compiled.contains("textureGrad(sampler2D("));
    assert!(compiled.contains("textureProjGrad(sampler2D("));
    assert!(compiled.contains("textureProjLod(sampler2D("));
    assert!(compiled.contains("textureGrad(samplerCube("));
  }

  #[test]
  fn inactive_branch_does_not_require_the_extension() {
    let dead = "#version 300 es\nprecision mediump float;\nout vec4 color;\nvoid main(){\n#ifdef ENVMAP_TYPE_CUBE_UV\n  color = texture2DGradEXT(envMap, vec2(0.0), vec2(1.0), vec2(0.0));\n  color.x += dFdx(color.x);\n#else\n  color = vec4(1.0, 0.0, 0.0, 1.0);\n#endif\n}\n";
    let compiled =
      fragment(dead, true, ShaderCaps::default()).expect("deleted branch");
    assert!(compiled.contains("texture2DGradEXT"));
    assert!(compiled.contains("vec4(1.0, 0.0, 0.0, 1.0)"));
    let aliased = "#version 300 es\n#define texture2DGradEXT textureGrad\nprecision mediump float;\nuniform sampler2D u_tex;\nout vec4 color;\nvoid main(){ color = texture2DGradEXT(u_tex, vec2(0.0), vec2(1.0), vec2(0.0)); }\n";
    let compiled =
      fragment(aliased, true, ShaderCaps::default()).expect("aliased grad");
    assert!(compiled.contains("textureGrad(sampler2D("));
    assert!(!compiled.contains("color = texture2DGradEXT"));
    let error = fragment(
      "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nout vec4 color;\nvoid main(){ color = texture2DGradEXT(u_tex, vec2(0.0), vec2(1.0), vec2(0.0)); }\n",
      true,
      ShaderCaps::default(),
    )
    .expect_err("live ext");
    assert!(
      error.contains("texture2DGradEXT requires EXT_shader_texture_lod"),
      "{error}"
    );
    let webgl1 = "precision mediump float;\nvoid main(){\n#ifdef USE_BUMPMAP\n  gl_FragColor = vec4(dFdx(1.0));\n  gl_FragDepthEXT = 0.2;\n#else\n  gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);\n#endif\n}\n";
    fragment(webgl1, false, ShaderCaps::default()).expect("deleted derivative");
  }

  #[test]
  fn frag_depth_rewrites_the_ext_builtin() {
    let ext = "#extension GL_EXT_frag_depth : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); gl_FragDepthEXT = 0.2; }\n";
    let error = fragment(ext, false, ShaderCaps::default()).expect_err("cap");
    assert!(
      error.contains("GL_EXT_frag_depth is not enabled"),
      "{error}"
    );
    let error = fragment(
      "precision mediump float;\nvoid main(){ gl_FragDepthEXT = 0.2; }\n",
      false,
      caps_on(),
    )
    .expect_err("directive");
    assert!(
      error.contains("gl_FragDepthEXT requires EXT_frag_depth"),
      "{error}"
    );
    let compiled = fragment(ext, false, caps_on()).expect("depth");
    assert!(compiled.contains("gl_FragDepth = 0.2"));
    assert!(!compiled.contains("gl_FragDepthEXT"));
    let flat = discard_frag_depth(&compiled);
    assert!(flat.contains("float yz_frag_depth;"));
    assert!(flat.contains("yz_frag_depth = 0.2"));
    assert!(!flat.contains("gl_FragDepth"));
    parse_naga(&flat, Stage::Fragment).expect("flat depth");
    let error = compile_shader(
      "#extension GL_EXT_frag_depth : enable\nattribute vec4 a;\nvoid main(){ gl_Position = a; gl_FragDepthEXT = 0.2; }\n",
      Stage::Vertex,
      false,
      caps_on(),
    )
    .expect_err("vertex depth");
    assert!(
      error.contains("gl_FragDepthEXT requires EXT_frag_depth"),
      "{error}"
    );
    let error = fragment(
      "precision mediump float;\nvoid main(){ gl_FragDepth = 0.2; }\n",
      false,
      caps_on(),
    )
    .expect_err("unsuffixed");
    assert!(
      error.contains("gl_FragDepth requires GLSL ES 3.00"),
      "{error}"
    );
  }

  #[test]
  fn essl3_has_derivatives_lod_and_frag_depth_without_a_directive() {
    let source = "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nout vec4 o;\nvoid main(){\n  o = vec4(dFdx(1.0), dFdy(1.0), fwidth(1.0), 1.0);\n  o += textureLod(u_tex, vec2(0.0), 0.0);\n  o += textureGrad(u_tex, vec2(0.0), vec2(1.0), vec2(0.0));\n  gl_FragDepth = 0.25;\n}\n";
    let error = fragment(source, false, caps_on()).expect_err("webgl1 version");
    assert!(
      error.contains("#version 300 es requires WebGL 2"),
      "{error}"
    );
    let compiled =
      fragment(source, true, ShaderCaps::default()).expect("webgl2 core");
    assert!(compiled.contains("dFdx(1.0)"));
    assert!(compiled.contains("textureLod(sampler2D("));
    assert!(compiled.contains("textureGrad(sampler2D("));
    assert!(compiled.contains("gl_FragDepth = 0.25"));
    fragment(
      "#version 300 es\nvoid main(){}\n#extension GL_OES_standard_derivatives : require\n",
      true,
      caps_on(),
    )
    .expect("promoted directive");
  }

  #[test]
  fn essl1_rejects_int_initializers_uninitialized_consts_and_varying_initializers()
   {
    let error = fragment(
      "precision mediump float;\nvoid main(){ float f = 1; gl_FragColor = vec4(f); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("int initializer");
    assert!(
      error.contains("an integer cannot initialize a float"),
      "{error}"
    );
    let error = fragment(
      "precision mediump float;\nvoid main(){ float f = -1; gl_FragColor = vec4(f); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("signed int initializer");
    assert!(
      error.contains("an integer cannot initialize a float"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ float f = 1.0; gl_FragColor = vec4(f); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("float literal");
    fragment(
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1, 0, 0, 1); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("constructor converts");
    fragment(
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ float f = 1; o = vec4(f); }\n",
      true,
      ShaderCaps::default(),
    )
    .expect("essl3 implicit conversion");
    let error = fragment(
      "precision mediump float;\nvoid main(){ const float f; gl_FragColor = vec4(f); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("uninitialized const");
    assert!(error.contains("const must be initialized"), "{error}");
    fragment(
      "precision mediump float;\nvoid main(){ const float f = 1.0; gl_FragColor = vec4(f); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("initialized const");
    fragment(
      "precision mediump float;\nvoid f(const in int a);\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("const parameter");
    let error = compile_shader(
      "void f(int) {}\nvoid main(){ gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("unnamed definition");
    assert!(
      error.contains("a function definition needs a parameter name"),
      "{error}"
    );
    compile_shader(
      "struct S { float a; };\nvoid f(S);\nvoid f(S value) {}\nvoid main(){ gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("unnamed prototype");
    let error = fragment(
      "precision mediump float;\nvarying vec4 v = vec4(1.0);\nvoid main(){ gl_FragColor = v; }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("varying initializer");
    assert!(error.contains("varying cannot be initialized"), "{error}");
    fragment(
      "precision mediump float;\nvarying vec4 v;\nvoid main(){ gl_FragColor = v; }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("bare varying");
    let error = compile_shader(
      "attribute vec4 a = vec4(1.0);\nvoid main(){ gl_Position = a; }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("attribute initializer");
    assert!(error.contains("attribute cannot be initialized"), "{error}");
  }

  #[test]
  fn essl1_attributes_are_float_vectors_or_matrices() {
    let error = compile_shader(
      "attribute int i;\nvoid main(){ gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("int attribute");
    assert!(
      error.contains("an attribute must be a float, vector, or matrix"),
      "{error}"
    );
    let error = compile_shader(
      "attribute float f[2];\nvoid main(){ gl_Position = vec4(1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect_err("array attribute");
    assert!(error.contains("an attribute cannot be an array"), "{error}");
    compile_shader(
      "attribute vec4 a;\nvoid main(){ gl_Position = a; }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("vec4 attribute");
    compile_shader(
      "attribute mat2 m;\nvoid main(){ gl_Position = vec4(m[0], 0.0, 1.0); }\n",
      Stage::Vertex,
      false,
      ShaderCaps::default(),
    )
    .expect("matrix attribute");
  }

  #[test]
  fn essl_rejects_conversions_nonconstant_consts_and_extra_components() {
    let error = fragment(
      "#version 100\n#version 100\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("second version");
    assert!(
      error.contains("a shader has more than one #version"),
      "{error}"
    );
    fragment(
      "#version 100\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("one version");
    let error = fragment(
      "precision mediump float;\nvoid main(){\n  const vec4 v = vec4(normalize(vec4(1)));\n  const vec4 v1 = vec4(clamp(1.0, .20, 3.0));\n  float f = 1.0;\n  const vec4 v2 = vec4(float(vec4(1,2,3,f)));\n  gl_FragColor = v + v1 + v2;\n}\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("non-constant const");
    assert!(
      error.contains("a const cannot use a non-constant value"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){\n  const vec4 v = vec4(normalize(vec4(1)));\n  const vec4 v1 = vec4(clamp(1.0, .20, 3.0));\n  gl_FragColor = v + v1;\n}\n",
      false,
      ShaderCaps::default(),
    )
    .expect("builtin const");
    let error = fragment(
      "precision mediump float;\nvec2 func(){ return vec2(1.0); }\nvoid main(){ const vec3 v = vec3(1.0, func()); gl_FragColor = vec4(v, 1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("user function");
    assert!(
      error.contains("a const cannot call a user function"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvec2 func(){ return vec2(1.0); }\nvoid main(){ gl_FragColor = vec4(func(), 0.0, 1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("call outside const");
    let error = fragment(
      "precision mediump float;\nvoid main(){ int i = 1; float f = 1.2; float result = f * i; gl_FragColor = vec4(result); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("float times int");
    assert!(error.contains("no implicit conversion"), "{error}");
    fragment(
      "precision mediump float;\nvoid main(){ float f = 1.2; float result = f * 2.0; gl_FragColor = vec4(result); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("float times float");
    fragment(
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ int i = 1; float f = 1.2; float result = f * i; o = vec4(result); }\n",
      true,
      ShaderCaps::default(),
    )
    .expect("essl3 converts");
    let error = fragment(
      "precision mediump float;\nvoid main(){ float f1, f2; int i; bool b; float f3 = b ? i : f2; gl_FragColor = vec4(f3); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("mixed ternary");
    assert!(
      error.contains("ternary branches have different types"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ float f1, f2; bool b; gl_FragColor = vec4(b ? f1 : f2); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("matching ternary");
    let error = fragment(
      "precision mediump float;\nvoid main(){ vec3 v; gl_FragColor = vec4(v, v, v); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("extra components");
    assert!(
      error.contains("a constructor has too many arguments"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ vec3 v; gl_FragColor = vec4(v, 1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("vec3 plus scalar");
    fragment(
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(8, 9, vec4(1, 2, 3, 4)); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("truncate the last argument");
    fragment(
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("scalar constructor");
  }

  #[test]
  fn essl1_rejects_empty_brackets() {
    let error = fragment(
      "precision mediump float;\nvoid main(){ float f[5]; f[]; gl_FragColor = vec4(f[0]); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("empty index");
    assert!(
      error.contains("an array needs a size or an index"),
      "{error}"
    );
    let error = fragment(
      "precision mediump float;\nvoid main(){ float f[]; gl_FragColor = vec4(0.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("unsized array");
    assert!(
      error.contains("an array needs a size or an index"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ float f[2]; gl_FragColor = vec4(f[0]); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("sized array");
    let error = fragment(
      "precision mediump float;\nvoid main(){ int array[2][2]; gl_FragColor = vec4(float(array[0][0])); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("multidimensional array");
    assert!(
      error.contains("only one-dimensional arrays are allowed"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ int array[2]; gl_FragColor = vec4(float(array[0])); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("one dimension");
    fragment(
      "precision mediump float;\nvoid main(){ mat2 m = mat2(1.0, 0.0, 0.0, 1.0); gl_FragColor = vec4(m[0][1]); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("matrix index");
    let error = fragment(
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ float f[]; o = vec4(0.0); }\n",
      true,
      ShaderCaps::default(),
    )
    .expect_err("naga unsized local");
    assert!(
      !error.contains("an array needs a size or an index"),
      "{error}"
    );
  }

  #[test]
  fn unknown_extension_directives_are_ignored() {
    fragment(
      "#extension GL_OES_texture_float : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("unknown extension");
    let error = fragment(
      "#extension foo : require\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("unknown require");
    assert!(error.contains("foo is not supported"), "{error}");
    let error = fragment(
      "#extension foo behavior\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("missing colon");
    assert!(error.contains("invalid #extension"), "{error}");
    let error = fragment(
      "#extension foo behavior // see: enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("colon only in a comment");
    assert_eq!(error, "invalid #extension");
    let error = fragment(
      "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nvoid main(){ gl_FragData[0] = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect_err("draw buffers disabled");
    assert!(
      error.contains("GL_EXT_draw_buffers is not enabled"),
      "{error}"
    );
    fragment(
      "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nvoid main(){ gl_FragData[0] = vec4(1.0); }\n",
      false,
      draw_caps(4),
    )
    .expect("draw buffers enabled");
  }

  #[test]
  fn draw_buffer_macro_follows_the_context_cap() {
    let disabled = "#ifdef GL_EXT_draw_buffers\n  bad code here\n#endif\nprecision mediump float;\nvoid main() { gl_FragColor = vec4(0.0); }\n";
    let off =
      fragment(disabled, false, ShaderCaps::default()).expect("macro off");
    assert!(!off.contains("#define GL_EXT_draw_buffers 1"));
    assert!(off.contains("yz_frag_color"));
    let enabled = "#ifdef GL_EXT_draw_buffers\n#if GL_EXT_draw_buffers == 1\n#define CODE\n#else\n#define CODE this_code_is_bad_it_should_have_compiled\n#endif\n#else\n#define CODE this_code_is_bad_it_should_have_compiled\n#endif\nCODE\nprecision mediump float;\nvoid main() { gl_FragColor = vec4(0.0); }\n";
    let on = fragment(enabled, false, draw_caps(4)).expect("macro on");
    assert!(on.contains("#define GL_EXT_draw_buffers 1"));
    assert!(on.contains("yz_frag_color"));
  }

  #[test]
  fn derivative_macro_follows_the_context_cap() {
    let source = "precision mediump float;\nvoid main() {\n#ifdef GL_OES_standard_derivatives\n  gl_FragColor = vec4(0.0);\n#else\n#error no GL_OES_standard_derivatives;\n#endif\n}\n";
    let off =
      fragment(source, false, ShaderCaps::default()).expect_err("macro off");
    assert!(off.contains("#error"), "{off}");
    let on = fragment(source, false, caps_on()).expect("macro on");
    assert!(on.contains("#define GL_OES_standard_derivatives 1"));
    assert!(on.contains("yz_frag_color"));
    assert!(!on.contains("no GL_OES_standard_derivatives"));
  }

  #[test]
  fn texture_lod_macro_follows_the_context_cap() {
    let source = "precision mediump float;\nvoid main() {\n#ifdef GL_EXT_shader_texture_lod\n  gl_FragColor = vec4(0.0);\n#else\n#error no GL_EXT_shader_texture_lod;\n#endif\n}\n";
    let off =
      fragment(source, false, ShaderCaps::default()).expect_err("macro off");
    assert!(off.contains("#error"), "{off}");
    let caps = ShaderCaps {
      texture_lod: true,
      ..ShaderCaps::default()
    };
    let on = fragment(source, false, caps).expect("macro on");
    assert!(on.contains("#define GL_EXT_shader_texture_lod 1"));
    assert!(on.contains("yz_frag_color"));
    assert!(!on.contains("no GL_EXT_shader_texture_lod"));
    let bare = "precision mediump float;\nuniform sampler2D u_tex;\nvoid main(){ gl_FragColor = texture2DLodEXT(u_tex, vec2(0.0), 0.0); }\n";
    let error = fragment(bare, false, caps).expect_err("pragma");
    assert!(
      error.contains("texture2DLodEXT requires EXT_shader_texture_lod"),
      "{error}"
    );
  }

  #[test]
  fn frag_depth_macro_follows_the_context_cap() {
    let source = "precision mediump float;\nvoid main() {\n#ifdef GL_EXT_frag_depth\n  gl_FragColor = vec4(0.0);\n#else\n#error no GL_EXT_frag_depth;\n#endif\n}\n";
    let off =
      fragment(source, false, ShaderCaps::default()).expect_err("macro off");
    assert!(off.contains("#error"), "{off}");
    let caps = ShaderCaps {
      frag_depth: true,
      ..ShaderCaps::default()
    };
    let on = fragment(source, false, caps).expect("macro on");
    assert!(on.contains("#define GL_EXT_frag_depth 1"));
    assert!(on.contains("yz_frag_color"));
    assert!(!on.contains("no GL_EXT_frag_depth"));
    let bare = "precision mediump float;\nvoid main(){ gl_FragColor = vec4(0.0); gl_FragDepthEXT = 0.0; }\n";
    let error = fragment(bare, false, caps).expect_err("pragma");
    assert!(
      error.contains("gl_FragDepthEXT requires EXT_frag_depth"),
      "{error}"
    );
  }

  #[test]
  fn max_draw_buffers_is_baked_at_compile() {
    let source = "precision mediump float;\nvoid main() { gl_FragColor = vec4(float(gl_MaxDrawBuffers)); }\n";
    let off = fragment(source, false, ShaderCaps::default()).expect("one");
    assert!(off.contains("float(1)"));
    assert!(!off.contains("gl_MaxDrawBuffers"));
    let on = fragment(source, false, draw_caps(4)).expect("four");
    assert!(on.contains("float(4)"));
    assert!(!on.contains("gl_MaxDrawBuffers"));
  }

  #[test]
  fn dynamic_frag_data_flushes_a_local_array() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() {\n  gl_Position = a_pos;\n}\n";
    let fragment = "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nuniform vec4 u_colors[4];\nvoid main() {\n  for (int i = 0; i < 4; ++i) {\n    gl_FragData[i] = u_colors[i];\n  }\n}\n";
    let (_, fs, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      draw_caps(4),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(fs.source.contains("yz_frag_data_local"));
    assert!(fs.source.contains("yz_frag_data_0 = yz_frag_data_local[0]"));
    assert!(fs.source.contains("yz_frag_data_3 = yz_frag_data_local[3]"));
    assert!(!fs.source.contains("gl_FragData"));
    assert_eq!(fs.draw_mask, 0b1111);
  }

  #[test]
  fn frag_color_broadcasts_only_with_the_directive() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() {\n  gl_Position = a_pos;\n}\n";
    let plain = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n";
    let (_, fs, _) = link_sources(
      vertex,
      plain,
      false,
      ShaderCaps::default(),
      draw_caps(4),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(fs.source.contains("yz_frag_color"));
    assert!(!fs.source.contains("yz_frag_data_1"));
    assert_eq!(fs.draw_mask, 0b0001);
    let extended = "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nvoid main() { gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0); }\n";
    let (_, fs, _) = link_sources(
      vertex,
      extended,
      false,
      ShaderCaps::default(),
      draw_caps(4),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(fs.source.contains("yz_frag_data_1 = yz_frag_color"));
    assert!(fs.source.contains("yz_frag_data_3 = yz_frag_color"));
    assert_eq!(fs.draw_mask, 0b1111);
  }

  #[test]
  fn webgl_prefix_fails_to_compile() {
    let source = "void main() { vec4 webgl_foo; gl_Position = vec4(0.0); }\n";
    let error =
      compile_shader(source, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("webgl_");
    assert!(error.contains("reserved identifier"), "{error}");
    let hidden = "void main() { vec4 _webgl_bar; gl_Position = vec4(0.0); }\n";
    assert!(
      compile_shader(hidden, Stage::Vertex, false, ShaderCaps::default())
        .is_err()
    );
    let field = "struct Foo { int _webgl_bar; };\nvoid main() { gl_Position = vec4(0.0); }\n";
    let error =
      compile_shader(field, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("struct field");
    assert!(error.contains("reserved identifier _webgl_bar"), "{error}");
    let named = "struct webgl_Foo { int bar; };\nvoid main() { gl_Position = vec4(0.0); }\n";
    let error =
      compile_shader(named, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("struct name");
    assert!(error.contains("reserved identifier webgl_Foo"), "{error}");
  }

  #[test]
  fn sampler_without_default_precision_fails_to_compile() {
    let missing = "#version 300 es\nprecision highp float;\nuniform sampler3D u;\nout vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    let error =
      compile_shader(missing, Stage::Fragment, true, ShaderCaps::default())
        .expect_err("sampler3D");
    assert!(
      error.contains("sampler3D requires a precision qualifier"),
      "{error}"
    );
    let qualified = "#version 300 es\nprecision highp float;\nuniform mediump sampler3D u;\nout vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    compile_shader(qualified, Stage::Fragment, true, ShaderCaps::default())
      .expect("qualified sampler3D");
    let stated = "#version 300 es\nprecision highp float;\nprecision mediump sampler3D;\nuniform sampler3D u;\nout vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    compile_shader(stated, Stage::Fragment, true, ShaderCaps::default())
      .expect("precision statement");
    let scoped = "#version 300 es\nprecision highp float;\nvoid hide() {\n  precision mediump sampler3D;\n}\nuniform sampler3D u;\nout vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    let error =
      compile_shader(scoped, Stage::Fragment, true, ShaderCaps::default())
        .expect_err("scoped precision");
    assert!(
      error.contains("sampler3D requires a precision qualifier"),
      "{error}"
    );
    let defaults = "#version 300 es\nprecision highp float;\nuniform sampler2D a;\nuniform samplerCube b;\nout vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    compile_shader(defaults, Stage::Fragment, true, ShaderCaps::default())
      .expect("default sampler precision");
    let vertex = "#version 300 es\nuniform isampler2D u;\nvoid main() { gl_Position = vec4(0.0); }\n";
    let error =
      compile_shader(vertex, Stage::Vertex, true, ShaderCaps::default())
        .expect_err("vertex isampler");
    assert!(
      error.contains("isampler2D requires a precision qualifier"),
      "{error}"
    );
    let hidden = "#version 300 es\nprecision highp float;\n#if 0\nuniform sampler3D hidden;\n#endif\nuniform sampler2D u;\nout vec4 o;\nvoid main() { o = vec4(0.0); }\n";
    compile_shader(hidden, Stage::Fragment, true, ShaderCaps::default())
      .expect("dead sampler");
    let es100 = "precision mediump float;\nuniform sampler2D u;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    compile_shader(es100, Stage::Fragment, false, ShaderCaps::default())
      .expect("es100 sampler2D");
  }

  #[test]
  fn precision_on_a_literal_fails_to_compile() {
    let source = "void main() { mediump float zero = mediump 0.0; gl_Position = vec4(zero); }\n";
    let error =
      compile_shader(source, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("mediump literal");
    assert!(error.contains("precision qualifier"), "{error}");
    let declared =
      "void main() { mediump float zero = 0.0; gl_Position = vec4(zero); }\n";
    compile_shader(declared, Stage::Vertex, false, ShaderCaps::default())
      .expect("precision on a declaration");
  }

  #[test]
  fn default_precision_and_boolean_precision_are_limited() {
    let caps = ShaderCaps::default();
    let error = fragment(
      "precision mediump vec2;\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect_err("vec2 statement");
    assert!(
      error.contains("a default precision applies to int, float, or a sampler"),
      "{error}"
    );
    fragment(
      "precision mediump void;\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect_err("void statement");
    fragment(
      "precision mediump bool;\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect_err("bool statement");
    let error = fragment(
      "#version 300 es\nprecision mediump float;\nprecision mediump uint;\nout vec4 o;\nvoid main(){ o = vec4(1.0); }\n",
      true,
      caps,
    )
    .expect_err("uint statement");
    assert!(
      error.contains("a default precision applies to int, float, or a sampler"),
      "{error}"
    );
    fragment(
      "#define T vec2\nprecision mediump T;\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect_err("macro type");
    fragment(
      "#if 0\nprecision mediump vec2;\n#endif\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect("dead branch");
    fragment(
      "precision mediump float;\nprecision highp int;\nprecision lowp sampler2D;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect("legal statements");
    let error = compile_shader(
      "void main(){ mediump bool fail = true; gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect_err("bool variable");
    assert!(
      error.contains("a boolean cannot have a precision qualifier"),
      "{error}"
    );
    compile_shader(
      "void main(){ mediump bvec4 fail = bvec4(true); gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect_err("bvec4");
    compile_shader(
      "void main(){ mediump float ok = 1.0; gl_Position = vec4(ok); }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("float variable");
    fragment(
      "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main(){ mediump bool b = true; o = vec4(0.0); }\n",
      true,
      caps,
    )
    .expect_err("essl3 bool");
  }

  #[test]
  fn essl1_rejects_while_and_do_loops() {
    let caps = ShaderCaps::default();
    let error = fragment(
      "precision mediump float;\nvoid main(){ int k = 0; while (k < 5) { k++; } gl_FragColor = vec4(float(k)); }\n",
      false,
      caps,
    )
    .expect_err("while");
    assert!(
      error.contains("GLSL ES 1.00 has no while or do-while loop"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ int k = 0; do { k++; } while (k < 5); gl_FragColor = vec4(float(k)); }\n",
      false,
      caps,
    )
    .expect_err("do");
    fragment(
      "precision mediump float;\nvoid main(){ float k = 0.0; for (int i = 0; i < 2; i++) { k += 1.0; } gl_FragColor = vec4(k); }\n",
      false,
      caps,
    )
    .expect("for");
    fragment(
      "#if 0\nwhile (true) {}\ndo {} while (false);\n#endif\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect("dead loop");
    fragment(
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ int k = 0; while (k < 5) { k++; } do { k++; } while (k < 8); o = vec4(float(k)); }\n",
      true,
      caps,
    )
    .expect("essl3 loops");
  }

  #[test]
  fn essl1_for_condition_must_be_constant() {
    let caps = ShaderCaps::default();
    let uniform = "\
uniform int u_numIterations;
attribute vec4 a_position;
void main() {
  float count = 0.0;
  for (int i = 0; i < u_numIterations; i++) {
    count += 1.0;
  }
  gl_Position = a_position + vec4(count, count, count, count);
}
";
    let error = compile_shader(uniform, Stage::Vertex, false, caps)
      .expect_err("uniform bound");
    assert!(
      error.contains("a for-loop condition must be a constant expression"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main(){ for (int i = 0; i < 5 + 5; i++) {} gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect("literal bound");
    fragment(
      "precision mediump float;\nvoid main(){ const int constVar = 5; for (int i = 0; i < 5 + constVar; i++) {} gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect("const bound");
    let error = fragment(
      "precision mediump float;\nvoid main(){ int nonConstVar = 10; for (int i = 0; i < nonConstVar; i++) {} gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect_err("non-const bound");
    assert!(
      error.contains("a for-loop condition must be a constant expression"),
      "{error}"
    );
    fragment(
      "\
#if 0
void main(){ int nonConstVar = 10; for (int i = 0; i < nonConstVar; i++) {} }
#endif
precision mediump float;
void main(){ gl_FragColor = vec4(1.0); }
",
      false,
      caps,
    )
    .expect("dead non-const bound");
    compile_shader(
      "#version 300 es\nuniform int u;\nvoid main(){ for (int i = 0; i < u; i++) {} }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("essl3 uniform bound");
  }

  #[test]
  fn essl_version_is_100_or_300_es() {
    let caps = ShaderCaps::default();
    fragment(
      "\
#if __VERSION__ == 100
  precision mediump float;
  void main()
  {
      gl_FragColor = vec4(0.0,0.0,0.0,1.0);
  }
#else
  foo
#endif
",
      false,
      caps,
    )
    .expect("version 100");
    compile_shader(
      "\
#version 100
attribute vec4 vPosition;
void main()
{
    gl_Position = vPosition;
}
",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("explicit 100");
    compile_shader(
      "\
#if __VERSION__ == 100
attribute vec4 a;
void main(){ gl_Position = a; }
#else
foo
#endif
",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("webgl2 defaults to 100");
    fragment(
      "\
#if __VERSION__ == 450
foo
#else
precision mediump float;
void main(){ gl_FragColor = vec4(1.0); }
#endif
",
      false,
      caps,
    )
    .expect("desktop version is not visible");
    let value = fragment(
      "precision mediump float;\nvoid main(){ gl_FragColor = vec4(float(__VERSION__)); }\n",
      false,
      caps,
    )
    .expect("version value");
    assert!(value.contains("float(100)"), "{value}");
    assert!(!value.contains("__VERSION__"), "{value}");
    fragment(
      "\
#version 300 es
#if __VERSION__ == 300
precision mediump float;
out vec4 o;
void main(){ o = vec4(1.0); }
#else
foo
#endif
",
      true,
      caps,
    )
    .expect("version 300");
    let essl3 = fragment(
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(float(__VERSION__)); }\n",
      true,
      caps,
    )
    .expect("essl3 version value");
    assert!(essl3.contains("float(300)"), "{essl3}");
    let error = compile_shader(
      "\
#version 120
attribute vec4 vPosition;
void main()
{
    gl_Position = vPosition;
}
",
      Stage::Vertex,
      false,
      caps,
    )
    .expect_err("version 120");
    assert!(error.contains("#version must be 100 or 300 es"), "{error}");
    let error = compile_shader(
      "#version 300\nvoid main(){ gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect_err("300 without es");
    assert!(error.contains("#version must be 100 or 300 es"), "{error}");
    let error = compile_shader(
      "#version 100 es\nvoid main(){ gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect_err("100 es");
    assert!(error.contains("#version must be 100 or 300 es"), "{error}");
    compile_shader(
      "#version 100 // es\nvoid main(){ gl_Position = vec4(0.0); }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("comment after 100");
  }

  #[test]
  fn fragment_float_declaration_needs_a_precision() {
    let caps = ShaderCaps::default();
    let error = fragment(
      "\
uniform vec4 color;
void main()
{
    gl_FragColor = color;
}
",
      false,
      caps,
    )
    .expect_err("float uniform");
    assert!(
      error.contains("a fragment float declaration needs a precision"),
      "{error}"
    );
    fragment("void main(){ gl_FragColor = vec4(1.0); }\n", false, caps)
      .expect("no float declaration");
    fragment(
      "precision mediump float;\nuniform vec4 color;\nvoid main(){ gl_FragColor = color; }\n",
      false,
      caps,
    )
    .expect("default precision");
    fragment(
      "uniform mediump vec4 color;\nvoid main(){ gl_FragColor = color; }\n",
      false,
      caps,
    )
    .expect("qualified uniform");
    compile_shader(
      "uniform vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("vertex default precision");
    fragment(
      "\
#if 0
uniform vec4 color;
#endif
void main(){ gl_FragColor = vec4(1.0); }
",
      false,
      caps,
    )
    .expect("dead float declaration");
    let error = fragment(
      "\
void main(){
  float local = 1.0;
  gl_FragColor = vec4(local);
}
",
      false,
      caps,
    )
    .expect_err("local float");
    assert!(
      error.contains("a fragment float declaration needs a precision"),
      "{error}"
    );
    fragment(
      "\
void hide() {
  precision mediump float;
  float inner = 1.0;
}
void main(){ gl_FragColor = vec4(1.0); }
",
      false,
      caps,
    )
    .expect("scoped precision");
    let error = fragment(
      "\
void hide() {
  precision mediump float;
}
float outer;
void main(){ gl_FragColor = vec4(1.0); }
",
      false,
      caps,
    )
    .expect_err("precision does not escape");
    assert!(
      error.contains("a fragment float declaration needs a precision"),
      "{error}"
    );
  }

  #[test]
  fn uniform_precision_must_match_across_stages() {
    let caps = ShaderCaps::default();
    let mismatch = |vertex: &str, fragment: &str, name: &str| {
      compile_shader(vertex, Stage::Vertex, false, caps)
        .unwrap_or_else(|error| panic!("vertex compiles: {error}"));
      compile_shader(fragment, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("fragment compiles: {error}"));
      let error =
        link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
          .expect_err(name);
      assert!(error.contains("two precisions"), "{name}: {error}");
      assert!(error.contains(name), "{error}");
    };
    let links = |vertex: &str, fragment: &str| {
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    };
    mismatch(
      "\
uniform vec4 foo;
void main() {
    gl_Position = foo;
}
",
      "\
precision mediump float;
uniform vec4 foo;
void main()
{
    gl_FragColor = foo;
}
",
      "foo",
    );
    mismatch(
      "\
uniform int foo;
void main() {
    gl_Position = vec4(foo, 0, 0, 1);
}
",
      "\
uniform int foo;
void main()
{
    gl_FragColor = vec4(foo, 0, 0, 1);
}
",
      "foo",
    );
    mismatch(
      "\
struct foo
{
   vec4 bar;
};
uniform foo baz;
void main()
{
    gl_Position = baz.bar;
}
",
      "\
precision mediump float;
struct foo
{
   vec4 bar;
};
uniform foo baz;
void main()
{
    gl_FragColor = baz.bar;
}
",
      "baz",
    );
    mismatch(
      "uniform vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      "uniform mediump vec4 foo;\nvoid main(){ gl_FragColor = foo; }\n",
      "foo",
    );
    links(
      "uniform highp vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      "uniform highp vec4 foo;\nvoid main(){ gl_FragColor = foo; }\n",
    );
    links(
      "precision mediump float;\nuniform vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      "precision mediump float;\nuniform vec4 foo;\nvoid main(){ gl_FragColor = foo; }\n",
    );
    links(
      "\
struct foo { vec4 bar; };
uniform foo baz;
void main(){ gl_Position = baz.bar; }
",
      "\
precision highp float;
struct foo { vec4 bar; };
uniform foo baz;
void main(){ gl_FragColor = baz.bar; }
",
    );
    links(
      "uniform int foo;\nvoid main(){ gl_Position = vec4(0.0); }\n",
      "precision highp int;\nuniform int foo;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
    );
    links(
      "attribute vec4 a;\nvoid main(){ gl_Position = a; }\n",
      "precision mediump float;\nuniform vec4 only_fragment;\nvoid main(){ gl_FragColor = only_fragment; }\n",
    );
    links(
      "uniform sampler2D u;\nvoid main(){ gl_Position = vec4(0.0); }\n",
      "precision mediump float;\nuniform sampler2D u;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
    );
    links(
      "uniform vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      "\
precision highp float;
void hide() { precision mediump float; }
uniform vec4 foo;
void main(){ gl_FragColor = foo; }
",
    );
    mismatch(
      "uniform vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      "\
precision mediump float;
void hide() { precision highp float; }
uniform vec4 foo;
void main(){ gl_FragColor = foo; }
",
      "foo",
    );
    links(
      "uniform vec4 foo;\nvoid main(){ gl_Position = foo; }\n",
      "\
#if 0
precision lowp float;
uniform vec4 foo;
#endif
precision highp float;
uniform vec4 foo;
void main(){ gl_FragColor = foo; }
",
    );
  }

  #[test]
  fn uniform_block_precision_must_match_across_stages() {
    let caps = ShaderCaps::default();
    let vertex = "\
#version 300 es
uniform Block {
    mediump vec4 val;
};
void main() {
    gl_Position = val;
}
";
    let fragment = "\
#version 300 es
uniform Block {
    highp vec4 val;
};
out highp vec4 out_FragColor;
void main() {
    out_FragColor = val;
}
";
    compile_shader(vertex, Stage::Vertex, true, caps)
      .unwrap_or_else(|error| panic!("vertex compiles: {error}"));
    compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("fragment compiles: {error}"));
    let error =
      link_sources(vertex, fragment, true, caps, caps, &HashMap::new())
        .expect_err("mismatched block precision");
    assert!(error.contains("two precisions"), "{error}");
    assert!(error.contains("Block"), "{error}");
    let matched = "\
#version 300 es
uniform Block {
    mediump vec4 val;
};
out mediump vec4 out_FragColor;
void main() {
    out_FragColor = val;
}
";
    link_sources(vertex, matched, true, caps, caps, &HashMap::new())
      .unwrap_or_else(|error| panic!("matching precision links: {error}"));
    let absent = "\
#version 300 es
precision mediump float;
out vec4 out_FragColor;
void main() {
    out_FragColor = vec4(1.0);
}
";
    link_sources(vertex, absent, true, caps, caps, &HashMap::new())
      .unwrap_or_else(|error| panic!("a block in one shader links: {error}"));
    let instanced = "\
#version 300 es
layout(std140) uniform Block {
    highp vec4 val;
} block;
void main() {
    gl_Position = block.val;
}
";
    let instanced_fragment = "\
#version 300 es
layout(std140) uniform Block {
    mediump vec4 val;
} block;
out mediump vec4 out_FragColor;
void main() {
    out_FragColor = block.val;
}
";
    compile_shader(instanced, Stage::Vertex, true, caps)
      .unwrap_or_else(|error| panic!("instanced vertex compiles: {error}"));
    compile_shader(instanced_fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("instanced fragment compiles: {error}"));
    let error = link_sources(
      instanced,
      instanced_fragment,
      true,
      caps,
      caps,
      &HashMap::new(),
    )
    .expect_err("instanced block precision");
    assert!(error.contains("two precisions"), "{error}");
    assert!(error.contains("Block"), "{error}");
    assert!(!error.contains("block"), "{error}");
  }

  #[test]
  fn essl1_rejects_a_global_in_or_out() {
    let caps = ShaderCaps::default();
    let error = compile_shader(
      "precision mediump float;\nin vec4 aPosition;\nvoid main(){ gl_Position = aPosition; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect_err("global in");
    assert!(
      error.contains("GLSL ES 1.00 has no global in or out qualifier"),
      "{error}"
    );
    let error = fragment(
      "precision mediump float;\nout vec4 my_FragColor;\nvoid main(){ my_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect_err("global out");
    assert!(
      error.contains("GLSL ES 1.00 has no global in or out qualifier"),
      "{error}"
    );
    compile_shader(
      "void f(in vec4 a, out vec4 b){ b = a; }\nvoid main(){ vec4 b; f(vec4(1.0), b); gl_Position = b; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("parameter in and out");
    compile_shader(
      "attribute vec4 a;\nvoid main(){ gl_Position = a; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("attribute");
    compile_shader(
      "#if 0\nin vec4 a;\n#endif\nattribute vec4 b;\nvoid main(){ gl_Position = b; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("deleted in");
    compile_shader(
      "#define in attribute\nin vec4 a;\nvoid main(){ gl_Position = a; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect("in macro is an attribute");
    compile_shader(
      "#version 300 es\nin vec4 aPosition;\nvoid main(){ gl_Position = aPosition; }\n",
      Stage::Vertex,
      true,
      caps,
    )
    .expect("essl3 in");
    fragment(
      "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main(){ o = vec4(1.0); }\n",
      true,
      caps,
    )
    .expect("essl3 out");
    let error = compile_shader(
      "#version 300 es\nin vec4 aPosition;\nvoid main(){ gl_Position = aPosition; }\n",
      Stage::Vertex,
      false,
      caps,
    )
    .expect_err("version on webgl1");
    assert!(
      error.contains("#version 300 es requires WebGL 2"),
      "{error}"
    );
  }

  #[test]
  fn an_unbraced_if_declaration_is_scoped_to_that_statement() {
    let caps = ShaderCaps::default();
    let compiled = fragment(
      "precision mediump float;\nvoid main() {\n  int k = 3;\n  if (true) int g = k = 4;\n  else int q = k = 5;\n  if (true) int g = 4;\n  else int k = 10;\n  if (true) { int g = 10; }\n  else { int k = 20; }\n  gl_FragColor = vec4(float(k));\n}\n",
      false,
      caps,
    )
    .expect("statement scope");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("{ int g = k = 4; }"), "{compiled}");
    assert!(compiled.contains("{ int k = 10; }"), "{compiled}");
    fragment(
      "precision mediump float;\nvoid main() {\n  int k = 3;\n  if (true) int g = k = 4;\n  else int q = k = 5;\n  g = 3;\n  gl_FragColor = vec4(float(k));\n}\n",
      false,
      caps,
    )
    .expect_err("use after the statement");
    fragment(
      "precision mediump float;\nvoid main() {\n  int k = 3;\n  if (true) k = 4;\n  else k = 5;\n  gl_FragColor = vec4(float(k));\n}\n",
      false,
      caps,
    )
    .expect("assignment statement");
    fragment(
      "precision mediump float;\nvoid main() {\n  int k = 0;\n  if (true) if (false) int g = 1;\n  else int q = 2;\n  gl_FragColor = vec4(float(k));\n}\n",
      false,
      caps,
    )
    .expect("dangling else stays on the inner if");
  }

  #[test]
  fn essl1_global_initializers_reject_inputs_and_keep_their_value() {
    let caps = ShaderCaps::default();
    let texture = "uniform sampler2D s;\nfloat f = texture2DLod(s, vec2(0.5, 0.5), 0.0).x;\nvoid main() { gl_Position = vec4(f); }\n";
    let error =
      compile_shader(texture, Stage::Vertex, false, caps).expect_err("texture");
    assert!(
      error.contains("a global initializer cannot call a texture function"),
      "{error}"
    );
    let attribute = "attribute vec4 aPosition;\nfloat f = aPosition.x;\nvoid main() { gl_Position = aPosition; }\n";
    let error = compile_shader(attribute, Stage::Vertex, false, caps)
      .expect_err("attribute");
    assert!(
      error
        .contains("a global initializer cannot read an attribute or a varying"),
      "{error}"
    );
    let user = "precision mediump float;\nfloat foo() { return 1.0; }\nfloat f = foo();\nvoid main() { gl_FragColor = vec4(f); }\n";
    let error = fragment(user, false, caps).expect_err("user function");
    assert!(
      error.contains("a global initializer cannot call a user function"),
      "{error}"
    );
    let later = "precision mediump float;\nfloat f = foo();\nfloat foo() { return 1.0; }\nvoid main() { gl_FragColor = vec4(f); }\n";
    let error =
      fragment(later, false, caps).expect_err("function declared later");
    assert!(
      error.contains("a global initializer cannot call a user function"),
      "{error}"
    );
    let varying = "precision mediump float;\nvarying float v;\nfloat f = v;\nvoid main() { gl_FragColor = vec4(f); }\n";
    let error = fragment(varying, false, caps).expect_err("varying");
    assert!(
      error
        .contains("a global initializer cannot read an attribute or a varying"),
      "{error}"
    );
    let assign = "precision mediump float;\nfloat c = 1.0;\nfloat f = (c = 0.0);\nvoid main() { gl_FragColor = vec4(f); }\n";
    let error = fragment(assign, false, caps).expect_err("assignment");
    assert!(
      error.contains("a global initializer cannot assign a global"),
      "{error}"
    );
    let increment = "precision mediump float;\nfloat c = 1.0;\nfloat f = (c++);\nvoid main() { gl_FragColor = vec4(f); }\n";
    let error = fragment(increment, false, caps).expect_err("increment");
    assert!(
      error.contains("a global initializer cannot assign a global"),
      "{error}"
    );
    let builtin = "precision mediump float;\nvec4 v = gl_FragCoord;\nvoid main() { gl_FragColor = v; }\n";
    let error = fragment(builtin, false, caps).expect_err("gl_FragCoord");
    assert!(
      error.contains("a global initializer cannot read a built-in variable"),
      "{error}"
    );
    let ternary = "precision mediump float;\nfloat green = 1.0;\nfloat black = 0.0;\nfloat f = true ? green : black;\nvoid main() { gl_FragColor = vec4(0.0, f, 0.0, 1.0); }\n";
    let compiled = fragment(ternary, false, caps).expect("ternary");
    let main_at = compiled.find("void main").expect("main");
    let moved = compiled
      .find("f = true ? green : black")
      .expect("ternary moved");
    assert!(moved > main_at, "{compiled}");
    assert!(!compiled.contains("float f ="), "{compiled}");
    let uniform = "precision mediump float;\nuniform float u_zero;\nfloat green = 1.0 + u_zero;\nfloat f = true ? green : u_zero;\nvoid main() { gl_FragColor = vec4(0.0, f, 0.0, 1.0); }\n";
    let compiled = fragment(uniform, false, caps).expect("uniform ternary");
    let main_at = compiled.find("void main").expect("main");
    assert!(
      compiled[main_at..].contains("green = 1.0 + u_zero"),
      "{compiled}"
    );
    assert!(
      compiled[main_at..].contains("f = true ? green : u_zero"),
      "{compiled}"
    );
    let condition = "precision mediump float;\nuniform float u_zero;\nfloat green = 1.0;\nfloat f = (u_zero < 0.1) ? green : 0.0;\nvoid main() { gl_FragColor = vec4(0.0, f, 0.0, 1.0); }\n";
    fragment(condition, false, caps).expect("uniform condition");
    let copy = "precision mediump float;\nstruct S { float zero; int one; };\nuniform S us;\nS s = us;\nvoid main() { gl_FragColor = vec4(0.0, s.one == 1 ? 1.0 : 0.0, 0.0, 1.0); }\n";
    let compiled = fragment(copy, false, caps).expect("struct copy");
    let main_at = compiled.find("void main").expect("main");
    assert!(compiled[main_at..].contains("s = us"), "{compiled}");
    let constant = "precision mediump float;\nint i = gl_MaxFragmentUniformVectors;\nvoid main() { gl_FragColor = vec4(0.0, i > 0 ? 1.0 : 0.0, 0.0, 1.0); }\n";
    let compiled = fragment(constant, false, caps).expect("built-in constant");
    assert!(compiled.contains("i = 256"), "{compiled}");
    assert!(
      !compiled.contains("gl_MaxFragmentUniformVectors"),
      "{compiled}"
    );
    let limits = "precision mediump float;\nvoid main() {\n  gl_FragColor = vec4(float(gl_MaxVaryingVectors + gl_MaxVertexAttribs));\n}\n";
    let compiled = fragment(limits, false, caps).expect("varying and attribs");
    assert!(compiled.contains("float(8 + 8)"), "{compiled}");
    let units = "precision mediump float;\nvoid main() {\n  gl_FragColor = vec4(float(gl_MaxTextureImageUnits), float(gl_MaxVertexTextureImageUnits), float(gl_MaxCombinedTextureImageUnits), 1.0);\n}\n";
    let compiled = fragment(units, false, caps).expect("texture units");
    let (fragment_units, vertex_units, combined_units) = texture_unit_limits();
    assert!(
      compiled.contains(&format!(
        "float({fragment_units}), float({vertex_units}), float({combined_units})"
      )),
      "{compiled}"
    );
    let math = "precision mediump float;\nfloat c = 1.0;\nfloat f = sin(c);\nvoid main() { gl_FragColor = vec4(f); }\n";
    fragment(math, false, caps).expect("built-in math");
    let local = "attribute vec4 aPosition;\nvoid main() { float f = aPosition.x; gl_Position = vec4(f); }\n";
    compile_shader(local, Stage::Vertex, false, caps).expect("local attribute");
    let hidden = "precision mediump float;\nuniform sampler2D s;\n#if 0\nfloat f = texture2DLod(s, vec2(0.5), 0.0).x;\n#endif\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    fragment(hidden, false, caps).expect("dead initializer");
    let integer = "precision mediump float;\nfloat f = 1;\nvoid main() { gl_FragColor = vec4(f); }\n";
    let error = fragment(integer, false, caps).expect_err("int initializer");
    assert!(
      error.contains("an integer cannot initialize a float"),
      "{error}"
    );
  }

  #[test]
  fn a_function_parameter_cannot_be_redeclared_in_its_body() {
    let caps = ShaderCaps::default();
    let illegal = "precision mediump float;\nint f(int k) {\n  int k = k + 3;\n  return k;\n}\nvoid main() {\n  gl_FragColor = vec4(float(f(1)));\n}\n";
    let error = fragment(illegal, false, caps).expect_err("parameter scope");
    assert!(
      error.contains("a function parameter k is redeclared in its body"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nint f(int k) {\n  int m = k + 3;\n  return m;\n}\nvoid main() {\n  gl_FragColor = vec4(float(f(1)));\n}\n",
      false,
      caps,
    )
    .expect("other name");
    fragment(
      "precision mediump float;\nint f(int k) {\n  { int k = 3; }\n  return k;\n}\nvoid main() {\n  gl_FragColor = vec4(float(f(1)));\n}\n",
      false,
      caps,
    )
    .expect("nested block");
    fragment(
      "precision mediump float;\n#if 0\nint f(int k) {\n  int k = 1;\n  return k;\n}\n#endif\nvoid main() { gl_FragColor = vec4(1.0); }\n",
      false,
      caps,
    )
    .expect("dead parameter");
  }

  #[test]
  fn a_for_loop_variable_cannot_be_redeclared_in_its_body() {
    let caps = ShaderCaps::default();
    let illegal = "precision mediump float;\nvoid main() {\n  int k = 0;\n  for (int i = 0; i < 10; i++) { int i = k+i; }\n  gl_FragColor = vec4(float(k));\n}\n";
    let error = fragment(illegal, false, caps).expect_err("for scope");
    assert!(
      error.contains("a for-loop variable i is redeclared in its body"),
      "{error}"
    );
    let qualified = "precision mediump float;\nvoid main() {\n  for (int i = 0; i < 1; i++) { mediump int i = 1; }\n  gl_FragColor = vec4(1.0);\n}\n";
    let error =
      fragment(qualified, false, caps).expect_err("qualified for scope");
    assert!(
      error.contains("a for-loop variable i is redeclared in its body"),
      "{error}"
    );
    fragment(
      "precision mediump float;\nvoid main() {\n  for (int i = 0; i < 1; i++) { int j = i; }\n  gl_FragColor = vec4(1.0);\n}\n",
      false,
      caps,
    )
    .expect("other name");
    fragment(
      "precision mediump float;\nvoid main() {\n  for (int i = 0; i < 1; i++) { { int i = 1; } }\n  gl_FragColor = vec4(1.0);\n}\n",
      false,
      caps,
    )
    .expect("nested block");
    fragment(
      "precision mediump float;\n#if 0\nvoid main() {\n  for (int i = 0; i < 1; i++) { int i = 1; }\n}\n#else\nvoid main() { gl_FragColor = vec4(1.0); }\n#endif\n",
      false,
      caps,
    )
    .expect("dead for");
  }

  #[test]
  fn a_double_underscore_links_when_the_fragment_shader_uses_attribute() {
    let vertex =
      "attribute vec4 foo__bar;\nvoid main() { gl_Position = foo__bar; }\n";
    let fragment = "precision mediump float;\nattribute vec4 foo__bar;\nvoid main() { gl_FragColor = foo__bar; }\n";
    let (vs, fs, _) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .expect("double underscore");
    assert!(vs.inputs.iter().any(|var| var.name == "foo__bar"));
    assert!(fs.inputs.is_empty(), "{:?}", fs.inputs);
    assert!(fs.source.contains("vec4 foo__bar"));
    assert!(!fs.source.contains("in vec4 foo__bar"));
  }

  #[test]
  fn essl3_texture_size_and_fetch_compile() {
    let source = "#version 300 es\nprecision highp float;\nuniform sampler2D u;\nuniform highp sampler3D vol;\nuniform samplerCube cube;\nuniform highp sampler2DArray arr;\nout vec4 o;\nvoid main() {\n  o = texelFetch(u, ivec2(0), 0);\n  o += texelFetchOffset(u, ivec2(1), 0, ivec2(1, -1));\n  o += textureOffset(u, vec2(0.5), ivec2(1, 0));\n  o += textureLodOffset(u, vec2(0.5), 0.0, ivec2(1, 0));\n  o += textureGradOffset(u, vec2(0.5), vec2(0.1), vec2(0.2), ivec2(1, 0));\n  o += textureProjOffset(u, vec3(0.5, 0.5, 1.0), ivec2(1, 0));\n  o += textureProjLodOffset(u, vec4(0.5, 0.5, 0.0, 1.0), 0.0, ivec2(-1, 0));\n  o += textureProjGradOffset(u, vec3(0.5), vec2(0.1), vec2(0.1), ivec2(1));\n  o.x += float(textureSize(u, 0).x + textureSize(vol, 0).z);\n  o.y += float(textureSize(cube, 0).x + textureSize(arr, 0).z);\n  o += texture(vol, vec3(0.5)) + texture(cube, vec3(0.5));\n  o += texture(arr, vec3(0.5, 0.5, 0.0));\n}\n";
    let compiled =
      compile_shader(source, Stage::Fragment, true, ShaderCaps::default())
        .expect("essl3 texture builtins");
    assert!(compiled.contains("textureSize(sampler2D(u_yz_tex, u_yz_samp)"));
    assert!(compiled.contains("texelFetch(sampler2D(u_yz_tex, u_yz_samp)"));
    assert!(
      compiled.contains("texelFetchOffset(sampler2D(u_yz_tex, u_yz_samp)")
    );
    assert!(
      compiled.contains("textureGradOffset(sampler2D(u_yz_tex, u_yz_samp)")
    );
    assert!(compiled.contains("sampler3D(vol_yz_tex, vol_yz_samp)"));
    assert!(compiled.contains("samplerCube(cube_yz_tex, cube_yz_samp)"));
    assert!(compiled.contains("sampler2DArray(arr_yz_tex, arr_yz_samp)"));
  }

  #[test]
  fn essl3_fetch_indexes_a_sampler_array() {
    let source = "#version 300 es\nprecision highp float;\nuniform sampler2D u[2];\nout vec4 o;\nvoid main() {\n  o = texelFetch(u[0], ivec2(0), 0) + texelFetch(u[1], ivec2(1), 0);\n}\n";
    let compiled =
      compile_shader(source, Stage::Fragment, true, ShaderCaps::default())
        .expect("sampler array texelFetch");
    assert!(compiled.contains("texelFetch(sampler2D(u_0_yz_tex, u_0_yz_samp)"));
    assert!(compiled.contains("texelFetch(sampler2D(u_1_yz_tex, u_1_yz_samp)"));
  }

  #[test]
  fn essl3_vertex_can_fetch_and_reject_bias() {
    let vertex = "#version 300 es\nuniform sampler2D u;\nvoid main() {\n  ivec2 size = textureSize(u, 0);\n  vec4 t = texelFetch(u, ivec2(0), 0);\n  t += textureGrad(u, vec2(0.5), vec2(0.1), vec2(0.1));\n  gl_Position = vec4(float(size.x), t.x, 0.0, 1.0);\n}\n";
    compile_shader(vertex, Stage::Vertex, true, ShaderCaps::default())
      .expect("vertex textureSize");
    let bias = "#version 300 es\nuniform sampler2D u;\nvoid main() {\n  gl_Position = texture(u, vec2(0.5), 0.5);\n}\n";
    let error =
      compile_shader(bias, Stage::Vertex, true, ShaderCaps::default())
        .expect_err("vertex bias");
    assert!(
      error.contains("bias is not available in a vertex shader"),
      "{error}"
    );
    let fragment = "#version 300 es\nprecision highp float;\nuniform sampler2D u;\nin vec2 v;\nout vec4 o;\nvoid main() {\n  o = texture(u, v, 100.0);\n  o += texture(u, v);\n  o += textureProj(u, vec3(v, 1.0), -40.0);\n  o += textureOffset(u, v, ivec2(1), 3.0);\n  o += textureLod(u, v, 100.0);\n}\n";
    let compiled =
      compile_shader(fragment, Stage::Fragment, true, ShaderCaps::default())
        .expect("fragment bias");
    assert!(
      compiled.contains("clamp( 100.0, -16.0, 16.0)"),
      "{compiled}"
    );
    assert!(
      compiled.contains("clamp( -40.0, -16.0, 16.0)"),
      "{compiled}"
    );
    assert!(compiled.contains("clamp( 3.0, -16.0, 16.0)"), "{compiled}");
    assert_eq!(compiled.matches("clamp(").count(), 3, "{compiled}");
    let es100 = "precision mediump float;\nuniform sampler2D u;\nvoid main() { gl_FragColor = texture2D(u, vec2(0.5), 9.0); }\n";
    let compiled =
      compile_shader(es100, Stage::Fragment, false, ShaderCaps::default())
        .expect("es100 fragment bias");
    assert!(compiled.contains("clamp( 9.0, -16.0, 16.0)"), "{compiled}");
    let es100 = "attribute vec4 a;\nuniform sampler2D u;\nvoid main() { gl_Position = texture2D(u, a.xy, 0.0); }\n";
    let error =
      compile_shader(es100, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("es100 vertex bias");
    assert!(error.contains("bias is not available"), "{error}");
  }

  #[test]
  fn texture_size_requires_essl3() {
    let source = "precision mediump float;\nuniform sampler2D u;\nvoid main() { gl_FragColor = vec4(float(textureSize(u, 0).x)); }\n";
    let error =
      compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
        .expect_err("es100 textureSize");
    assert!(
      error.contains("textureSize requires GLSL ES 3.00"),
      "{error}"
    );
    let hidden = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n#ifndef FETCH\n  o = vec4(1.0);\n#else\n  o = vec4(float(textureSize(missing, 0).x));\n#endif\n}\n";
    compile_shader(hidden, Stage::Fragment, true, ShaderCaps::default())
      .expect("textureSize in a dead branch");
  }

  #[test]
  fn frexp_is_not_essl3_and_matrix_comp_mult_compiles() {
    let frexp = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n  int ex;\n  o = vec4(frexp(4.0, ex));\n}\n";
    let error =
      compile_shader(frexp, Stage::Fragment, true, ShaderCaps::default())
        .expect_err("frexp");
    assert!(error.contains("frexp"), "{error}");
    let hidden = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n#ifndef USE_FREXP\n  o = vec4(1.0);\n#else\n  int ex;\n  o = vec4(frexp(4.0, ex));\n#endif\n}\n";
    compile_shader(hidden, Stage::Fragment, true, ShaderCaps::default())
      .expect("frexp in a dead branch");
    let matrix = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n  mat3 m = mat3(1.0);\n  o = vec4(matrixCompMult(m, m)[0], 0.0);\n  o.w = determinant(mat4(1.0));\n  o.xyz += transpose(m)[1];\n  o.xy += outerProduct(vec2(1.0), vec2(2.0))[0];\n  o.xy += inverse(mat2(1.0))[0];\n}\n";
    let compiled =
      compile_shader(matrix, Stage::Fragment, true, ShaderCaps::default())
        .expect("matrixCompMult");
    assert!(compiled.contains("yz_matrixCompMult"));
  }

  #[test]
  fn pack_half_compiles() {
    let source = "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() {\n  uint packed = packHalf2x16(vec2(0.5, 0.25));\n  o = vec4(unpackHalf2x16(packed), 0.0, 1.0);\n  o.z = unpackUnorm2x16(packUnorm2x16(vec2(0.5))).x;\n}\n";
    compile_shader(source, Stage::Fragment, true, ShaderCaps::default())
      .expect("packHalf2x16");
  }

  #[test]
  fn an_infinite_float_literal_compiles() {
    let source =
      "void main() { float overflow = 1E100; gl_Position = vec4(overflow); }\n";
    let compiled =
      compile_shader(source, Stage::Vertex, false, ShaderCaps::default())
        .expect("1E100");
    assert!(compiled.contains("yz_overflow(1e37)"), "{compiled}");
    assert!(
      compiled.contains("float yz_overflow(float x) { return x * x; }"),
      "{compiled}"
    );
    assert!(!compiled.contains("1E100"));
    let negative = "void main() { float overflow = -1E100; gl_Position = vec4(overflow); }\n";
    let compiled =
      compile_shader(negative, Stage::Vertex, false, ShaderCaps::default())
        .expect("-1E100");
    assert!(compiled.contains("-yz_overflow(1e37)"), "{compiled}");
    assert!(!compiled.contains("yz_inf_sub"), "{compiled}");
    let arithmetic = "#version 300 es\nprecision highp float;\nuniform float u;\nuniform vec2 v;\nout vec4 o;\nvoid main() {\n  float f = 1.0e2048 - u;\n  float g = -1.0e2048 + u;\n  float h = 1.0e2048 + u;\n  float k = -1.0e2048 - u;\n  float n = 1.0e2048 - 1;\n  vec2 w = 1.0e2048 - v * 2.0;\n  o = vec4(f, g, h, k);\n  o.xy += w;\n}\n";
    let compiled =
      compile_shader(arithmetic, Stage::Fragment, true, ShaderCaps::default())
        .expect("1.0e2048 - u");
    assert!(compiled.contains("yz_inf_sub(u)"), "{compiled}");
    assert!(compiled.contains("yz_ninf_add(u)"), "{compiled}");
    assert!(compiled.contains("yz_inf_add(u)"), "{compiled}");
    assert!(compiled.contains("yz_ninf_sub(u)"), "{compiled}");
    assert!(compiled.contains("yz_inf_sub(1)"), "{compiled}");
    assert!(compiled.contains("yz_inf_sub(v * 2.0)"), "{compiled}");
    assert!(compiled.contains("if (b == b) return a;"), "{compiled}");
    assert!(
      compiled.contains("if (b.x == b.x && b.y == b.y) return a;"),
      "{compiled}"
    );
  }

  #[test]
  fn texel_fetch_offset_requires_a_constant() {
    let variable = "#version 300 es\nprecision highp float;\nuniform sampler2D u;\nout vec4 o;\nvoid main() {\n  ivec2 offset = ivec2(0);\n  o = texelFetchOffset(u, ivec2(0), 0, offset);\n}\n";
    let error =
      compile_shader(variable, Stage::Fragment, true, ShaderCaps::default())
        .expect_err("variable offset");
    assert!(
      error.contains("texelFetchOffset offset must be a constant expression"),
      "{error}"
    );
    let literal = "#version 300 es\nprecision highp float;\nuniform sampler2D u;\nout vec4 o;\nvoid main() {\n  o = texelFetchOffset(u, ivec2(0), 0, ivec2(1, -1));\n}\n";
    compile_shader(literal, Stage::Fragment, true, ShaderCaps::default())
      .expect("literal offset");
    let named = "#version 300 es\nprecision highp float;\nuniform sampler2D u;\nout vec4 o;\nvoid main() {\n  const ivec2 offset = ivec2(1, 0);\n  o = texelFetchOffset(u, ivec2(0), 0, offset);\n}\n";
    compile_shader(named, Stage::Fragment, true, ShaderCaps::default())
      .expect("const offset");
  }

  #[test]
  fn texel_offset_must_stay_inside_the_program_range() {
    let caps = ShaderCaps::default();
    let shader = |offset: &str| {
      format!(
        "#version 300 es\nprecision mediump float;\nuniform sampler2D u;\nout vec4 o;\nvoid main() {{\n  o = textureOffset(u, vec2(0.5), {offset});\n}}\n"
      )
    };
    for offset in [
      "ivec2(0, -8)",
      "ivec2(0, 7)",
      "ivec2(-8, 7)",
      "ivec2(gl_MinProgramTexelOffset, gl_MaxProgramTexelOffset)",
      "ivec2(4 + 3, 0)",
    ] {
      compile_shader(&shader(offset), Stage::Fragment, true, caps)
        .unwrap_or_else(|error| panic!("{offset} compiles: {error}"));
    }
    for offset in ["ivec2(0, -9)", "ivec2(0, 8)", "ivec2(4 + 4, 0)"] {
      let error = compile_shader(&shader(offset), Stage::Fragment, true, caps)
        .expect_err(offset);
      assert!(
        error.contains("outside the texel offset range"),
        "{offset}: {error}"
      );
    }
    let compiled = compile_shader(
      &shader("ivec2(gl_MinProgramTexelOffset, 0)"),
      Stage::Fragment,
      true,
      caps,
    )
    .expect("builtin offset");
    assert!(
      compiled.contains("ivec2(-8, 0)") || compiled.contains("ivec2(- 8, 0)"),
      "{compiled}"
    );
    assert!(!compiled.contains("gl_MinProgramTexelOffset"), "{compiled}");
  }

  #[test]
  fn dynamic_vector_swizzle_index_assigns() {
    let caps = ShaderCaps::default();
    let source = "\
#version 300 es
precision highp float;
out vec4 my_FragColor;
void main() {
  vec3 v = vec3(1.0, 2.0, 3.0);
  for (int i = 0; i < 3; i++) {
    v.zyx[i] = v[i];
  }
  my_FragColor = distance(v, vec3(1.0, 2.0, 1.0)) < 0.01 ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
}
";
    let compiled = compile_shader(source, Stage::Fragment, true, caps)
      .expect("swizzle index");
    assert!(
      compiled.contains("yz_vidx_setf_v3_zyx(v,(i), v[i])"),
      "{compiled}"
    );
    assert!(
      compiled.contains(
        "if (i == 0) v.z = x; else if (i == 1) v.y = x; else if (i == 2) v.x = x;"
      ),
      "{compiled}"
    );
    assert!(!compiled.contains("v.zyx["), "{compiled}");
    let scoped = "\
#version 300 es
precision highp float;
out vec4 o;
void main() {
  vec3 v = vec3(1.0, 2.0, 3.0);
  int i = 0;
  {
    vec2 v = vec2(4.0, 5.0);
    v.yx[i] = v[0];
  }
  v.zyx[i] = v[i];
  o = vec4(v, 1.0);
}
";
    let compiled =
      compile_shader(scoped, Stage::Fragment, true, caps).expect("scoped");
    assert!(compiled.contains("yz_vidx_setf_v2_yx"), "{compiled}");
    assert!(compiled.contains("yz_vidx_setf_v3_zyx"), "{compiled}");
    let stayed = "\
#version 300 es
precision highp float;
out vec4 o;
void main() {
  vec3 v = vec3(1.0);
  v.zy = v.xy;
  o = vec4(v, 1.0);
}
";
    let compiled =
      compile_shader(stayed, Stage::Fragment, true, caps).expect("static");
    assert!(compiled.contains("v.zy"), "{compiled}");
    assert!(!compiled.contains("yz_vidx_"), "{compiled}");
  }

  #[test]
  fn uniform_struct_bool_field_is_host_shareable() {
    let caps = ShaderCaps::default();
    let source = "\
#version 300 es
precision highp float;
out highp vec4 my_color;
struct S
{
    mat2x4 m;
    bool b;
};
uniform S uni;
void main()
{
    my_color = vec4(0, 1, 0, 1);
    if (!uni.b) { my_color.g = 0.0; }
}
";
    let compiled =
      compile_shader(source, Stage::Fragment, true, caps).expect("struct bool");
    assert!(compiled.contains("struct yz_std_S"), "{compiled}");
    assert!(compiled.contains(" int b;"), "{compiled}");
    assert!(compiled.contains("yz_std_S uni;"), "{compiled}");
    assert!(compiled.contains("uni.b != 0"), "{compiled}");
    let local = "\
#version 300 es
precision highp float;
out vec4 o;
struct T { bool b; };
void main() {
  T t;
  t.b = true;
  o = vec4(t.b ? 1.0 : 0.0, 0.0, 0.0, 1.0);
}
";
    let compiled =
      compile_shader(local, Stage::Fragment, true, caps).expect("local bool");
    assert!(compiled.contains("bool b"), "{compiled}");
    assert!(!compiled.contains("!= 0"), "{compiled}");
  }

  #[test]
  fn bool_vector_constructor_splats_a_float() {
    let caps = ShaderCaps::default();
    let vertex = "\
attribute vec4 aPosition;
uniform bool bvalue;
void main() {
  vec2 v2 = vec2(bvalue);
  vec3 v3 = vec3(bvalue);
  vec4 v4 = vec4(bvalue);
  gl_Position = vec4(aPosition.xy + v2, v3.z, v4.w);
}
";
    let compiled =
      compile_shader(vertex, Stage::Vertex, false, caps).expect("vec bool");
    assert!(compiled.contains("int bvalue"), "{compiled}");
    assert!(!compiled.contains("bool bvalue"), "{compiled}");
    assert!(
      compiled.contains("vec2(float((bvalue != 0)))"),
      "{compiled}"
    );
    assert!(
      compiled.contains("vec3(float((bvalue != 0)))"),
      "{compiled}"
    );
    assert!(
      compiled.contains("vec4(float((bvalue != 0)))"),
      "{compiled}"
    );
    assert!(!compiled.contains("vec2((bvalue"), "{compiled}");
    assert!(
      compiled.contains("aPosition.xy + v2, v3.z, v4.w"),
      "{compiled}"
    );
    let fragment = "\
precision mediump float;
uniform bool bvalue;
void main() {
  vec2 kept = vec2(1.0, 0.0);
  vec2 v2 = vec2(bvalue);
  vec3 v3 = vec3(!bvalue);
  vec4 v4 = vec4(bvalue);
  gl_FragColor = vec4(v2.x, v3.y, v4.z + kept.x, 1.0);
}
";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .expect("fragment vec bool");
    assert!(
      compiled.contains("vec2(float((bvalue != 0)))"),
      "{compiled}"
    );
    assert!(
      compiled.contains("vec3(float(!(bvalue != 0)))"),
      "{compiled}"
    );
    assert!(
      compiled.contains("vec4(float((bvalue != 0)))"),
      "{compiled}"
    );
    assert!(compiled.contains("vec2(1.0, 0.0)"), "{compiled}");
    assert!(!compiled.contains("vec2(float(1.0"), "{compiled}");
    let literal = "\
void main() {
  vec2 v = vec2(true);
  gl_Position = vec4(v, 0.0, 1.0);
}
";
    let compiled = compile_shader(literal, Stage::Vertex, false, caps)
      .expect("bool literal");
    assert!(compiled.contains("vec2(float(true))"), "{compiled}");
  }

  #[test]
  fn int_of_a_bool_is_zero_or_one() {
    let caps = ShaderCaps::default();
    let vertex = "\
attribute vec4 aPosition;
uniform bool bvalue;
varying float fvalue;
void main() {
  int ivalue = int(bvalue);
  if (ivalue == 0) {
    fvalue = 0.0;
  } else if (ivalue == 1) {
    fvalue = 1.0;
  } else {
    fvalue = -1.0;
  }
  gl_Position = aPosition;
}
";
    let compiled =
      compile_shader(vertex, Stage::Vertex, false, caps).expect("int of bool");
    assert!(compiled.contains("((bvalue != 0) ? 1 : 0)"), "{compiled}");
    assert!(!compiled.contains("int((bvalue"), "{compiled}");
    let fragment = "\
precision mediump float;
uniform bool bvalue;
void main() {
  float fvalue = float(bvalue);
  int ivalue = int(!bvalue);
  int literal = int(true);
  gl_FragColor = vec4(fvalue, float(ivalue + literal), 0.0, 1.0);
}
";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .expect("float and negated int");
    assert!(compiled.contains("float((bvalue != 0))"), "{compiled}");
    assert!(compiled.contains("(!(bvalue != 0) ? 1 : 0)"), "{compiled}");
    assert!(compiled.contains("(true ? 1 : 0)"), "{compiled}");
    assert!(!compiled.contains("int("), "{compiled}");
  }

  #[test]
  fn mat2_of_one_vec4_fills_both_columns() {
    let caps = ShaderCaps::default();
    let fragment = "\
precision mediump float;
varying vec2 vTexCoord;
float a = 0.;
#define A 0.
#define r(a) mat2( cos( a + vec4(0,-1.5708,1.5708,0) ) )
vec2 c;
#define f(U,a) ( c = (U) * r(a) , sin(10.*c.x) )
void main() {
  vec2 U = vTexCoord;
  gl_FragColor = U.y > .5
    ? vec4( f(U,a) , f(U*4.,a) , 0,1.0)
    : vec4( f(U,A) , f(U*4.,A) , 0,1.0);
}
";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .expect("mat2 vec4");
    assert!(compiled.contains("yz_mat2_from_vec4( cos("), "{compiled}");
    assert!(
      compiled.contains("mat2 yz_mat2_from_vec4(vec4 v)"),
      "{compiled}"
    );
    assert!(!compiled.contains(") * mat2("), "{compiled}");
    let difference = "\
precision mediump float;
void main() {
  vec4 v1 = vec4(1.0, 2.0, 3.0, 4.0);
  vec4 v2 = vec4(0);
  mat2 diff = mat2(v1 - v2);
  mat2 one = mat2(v1);
  gl_FragColor = vec4(diff[0], one[0]);
}
";
    let compiled = compile_shader(difference, Stage::Fragment, false, caps)
      .expect("mat2 of a vec4 difference");
    assert!(
      compiled.contains("yz_mat2_from_vec4(v1 - v2)"),
      "{compiled}"
    );
    assert!(compiled.contains("yz_mat2_from_vec4(v1)"), "{compiled}");
    let called = "\
precision mediump float;
vec4 f(vec4 a) { return a; }
float g(float a) { return a; }
void main() {
  vec4 v = vec4(1.0, 2.0, 3.0, 4.0);
  float s = 1.0;
  mat2 from_call = mat2(f(v));
  mat2 diagonal = mat2(s);
  mat2 from_float = mat2(g(s));
  gl_FragColor = vec4(from_call[0], diagonal[0] + from_float[0]);
}
";
    let compiled = compile_shader(called, Stage::Fragment, false, caps)
      .expect("mat2 of a vec4 function");
    assert!(compiled.contains("yz_mat2_from_vec4(f(v))"), "{compiled}");
    assert!(!compiled.contains("yz_mat2_from_vec4(s)"), "{compiled}");
    assert!(!compiled.contains("yz_mat2_from_vec4(g("), "{compiled}");
    let stayed = "\
precision mediump float;
void main() {
  vec4 v = vec4(1.0, 0.0, 0.0, 1.0);
  mat2 columns = mat2(v.xy, v.zw);
  mat2 diagonal = mat2(1.0);
  gl_FragColor = vec4(columns[0], diagonal[0]);
}
";
    let compiled =
      compile_shader(stayed, Stage::Fragment, false, caps).expect("other mat2");
    assert!(!compiled.contains("yz_mat2_from_vec4"), "{compiled}");
    assert!(compiled.contains("mat2(v.xy, v.zw)"), "{compiled}");
    assert!(compiled.contains("mat2(1.0)"), "{compiled}");
  }

  #[test]
  fn matrix_constructor_discards_extra_components() {
    let caps = ShaderCaps::default();
    let fragment = "\
precision mediump float;
bool equal(mat2 m1, mat2 m2)
{
    float EPSILON = 0.00001;
    for (int i = 0; i < 2; i++) {
        for (int j = 0; j < 2; j++) {
            if (abs(m1[i][j] - m2[i][j]) > EPSILON)
                return false;
        }
    }
    return true;
}
void main()
{
    int i = 0;
    mat2 m = mat2(i++, vec4(i++));
    if (equal(m, mat2(0, 1, 1, 1)))
        gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
    else
        gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);
}
";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .expect("mat2 consumes the vec4 up to the filled column");
    let compiled = strip_renames(&compiled);
    assert!(
      compiled.contains("yz_mat_ctor_0(i++, vec4(i++))"),
      "{compiled}"
    );
    assert!(
      compiled.contains(
        "mat2 yz_mat_ctor_0(int a0, vec4 a1) { return mat2(a0, a1.xyz); }"
      ),
      "{compiled}"
    );
    assert!(!compiled.contains("mat2(i++, vec4(i++))"), "{compiled}");
    let exact = "\
precision mediump float;
vec4 f(vec4 v) { return v; }
void main() {
  vec2 v2 = vec2(1.0, 2.0);
  vec3 v3 = vec3(3.0, 4.0, 5.0);
  vec4 v4 = vec4(6.0, 7.0, 8.0, 9.0);
  mat4 m = mat4(0.0, v2, 1.0, v3 + vec3(1.0), 2.0, vec4(0.0), f(v4));
  gl_FragColor = m[0];
}
";
    let compiled =
      compile_shader(exact, Stage::Fragment, false, caps).expect("exact mat4");
    let compiled = strip_renames(&compiled);
    assert!(!compiled.contains("yz_mat_ctor_"), "{compiled}");
    let extra = "\
precision mediump float;
void main() {
  mat2 m = mat2(1.0, 2.0, 3.0, 4.0, 5.0);
  gl_FragColor = m[0].xyyy;
}
";
    let error = compile_shader(extra, Stage::Fragment, false, caps)
      .expect_err("argument after the matrix is full");
    assert!(
      error.contains("a constructor has too many arguments"),
      "{error}"
    );
    let short = "\
precision mediump float;
void main() {
  mat2 m = mat2(1.0, 2.0, 3.0);
  gl_FragColor = m[0].xyyy;
}
";
    let error = compile_shader(short, Stage::Fragment, false, caps)
      .expect_err("matrix still has room");
    assert!(
      error.contains("a constructor has too few arguments"),
      "{error}"
    );
    let dead = "\
precision mediump float;
void main() {
#if 0
  mat2 m = mat2(1.0, 2.0, 3.0, 4.0, 5.0);
#endif
  gl_FragColor = vec4(0.0);
}
";
    compile_shader(dead, Stage::Fragment, false, caps)
      .expect("a dead branch does not reject the constructor");
  }

  #[test]
  fn bvec4_out_array_compiles() {
    let caps = ShaderCaps::default();
    let fragment = "\
precision mediump float;
bvec4 function(out bvec4 par[3]);
bool is_all(const in bvec4 par, const in bool value);
bool is_all(const in bvec4 array[3], const in bvec4 value);
void set_all(out bvec4 array[3], const in bvec4 value);
void main() {
  bvec4 par[3];
  set_all(par, bvec4(true, true, true, true));
  bvec4 ret = function(par);
  if (is_all(par, bvec4(false, false, false, false)) && is_all(ret, true))
    gl_FragColor = vec4(1.0, 1.0, 1.0, 1.0);
  else
    gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
}
bvec4 function(out bvec4 par[3]) {
  set_all(par, bvec4(false, false, false, false));
  return bvec4(true, true, true, true);
}
bool is_all(const in bvec4 par, const in bool value) {
  return par[0] == value && par[1] == value && par[2] == value && par[3] == value;
}
bool is_all(const in bvec4 array[3], const in bvec4 value) {
  return array[0] == value && array[1] == value && array[2] == value;
}
void set_all(out bvec4 array[3], const in bvec4 value) {
  array[0] = value;
  array[1] = value;
  array[2] = value;
}
";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .expect("bvec4 out array");
    let set_all = compiled.find("void set_all").expect("set_all");
    let function = compiled.find("bvec4 function").expect("function");
    assert!(set_all < function, "{compiled}");
  }

  #[test]
  fn scalar_geometry_compiles() {
    let caps = ShaderCaps::default();
    let vertex = "\
attribute vec4 aPosition;
varying vec4 vColor;
void main() {
  gl_Position = aPosition;
  vec4 color = vec4(0.25, 0.5, 0.75, 1.0);
  float a = color.x;
  float b = color.y;
  vColor = vec4(
    dot(color.x * 8.0 - 4.0, color.y * 8.0 - 4.0) / 8.0,
    dot(a, b),
    normalize(color.x * 8.0 - 4.1),
    dot(color.xy, color.zw));
}
";
    let compiled =
      compile_shader(vertex, Stage::Vertex, false, caps).expect("scalar dot");
    assert!(compiled.contains("yz_dot_scalar"), "{compiled}");
    assert!(compiled.contains("yz_normalize_scalar"), "{compiled}");
    assert!(compiled.contains("dot(color.xy, color.zw)"), "{compiled}");
    let forward = "\
attribute vec4 aPosition;
varying vec4 vColor;
void main() {
  gl_Position = aPosition;
  vec4 color = vec4(0.25, 0.5, 0.75, 1.0);
  vColor = vec4(
    faceforward(color.x * 2.0 - 1.0, color.y * 2.0 - 1.0, color.z * 2.0 - 1.0),
    reflect(color.x * 2.0 - 1.0, color.y * 2.0 - 1.0),
    refract(color.x * 2.0 - 1.0, color.y * 2.0 - 1.0, color.w),
    faceforward(color.xy, color.yz, color.zw).x);
}
";
    let compiled = compile_shader(forward, Stage::Vertex, false, caps)
      .expect("scalar faceforward");
    assert!(compiled.contains("yz_faceforward_scalar"), "{compiled}");
    assert!(compiled.contains("yz_reflect_scalar"), "{compiled}");
    assert!(compiled.contains("yz_refract_scalar"), "{compiled}");
    assert!(
      compiled.contains("faceforward(color.xy, color.yz, color.zw)"),
      "{compiled}"
    );
  }

  #[test]
  fn identical_struct_overloads_keep_distinct_functions() {
    let caps = ShaderCaps::default();
    let fragment = "\
precision mediump float;
uniform float u_zero;
struct S { float foo; };
struct S2 { float foo; };
float get(S s) { return s.foo + u_zero; }
float get(S2 s2) { return 0.25 + s2.foo + u_zero; }
void main()
{
    S s;
    s.foo = 0.5;
    S2 s2;
    s2.foo = 0.25;
    gl_FragColor = vec4(0.0, get(s) + get(s2), 0.0, 1.0);
}
";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .expect("struct overload");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("float get_S("), "{compiled}");
    assert!(compiled.contains("float get_S2("), "{compiled}");
    assert!(compiled.contains("get_S(s)"), "{compiled}");
    assert!(compiled.contains("get_S2(s2)"), "{compiled}");
    assert!(!compiled.contains("float get("), "{compiled}");
    let different = "\
precision mediump float;
struct S { float foo; };
struct S2 { float bar; };
float get(S s) { return s.foo; }
float get(S2 s2) { return s2.bar; }
void main() {
  S s;
  s.foo = 1.0;
  S2 s2;
  s2.bar = 0.0;
  gl_FragColor = vec4(get(s), get(s2), 0.0, 1.0);
}
";
    let compiled = compile_shader(different, Stage::Fragment, false, caps)
      .expect("different fields");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("float get("), "{compiled}");
    assert!(!compiled.contains("get_S"), "{compiled}");
    let stayed = "\
precision mediump float;
uniform vec4 uv;
uniform mat2 um;
vec4 foo(vec4 v) {
    return v;
}
vec4 foo(mat2 m) {
    return vec4(m);
}
void main()
{
    gl_FragColor = foo(uv) + foo(um);
}
";
    let compiled =
      compile_shader(stayed, Stage::Fragment, false, caps).expect("vec mat");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("vec4 foo(vec4"), "{compiled}");
    assert!(compiled.contains("vec4 foo(mat2"), "{compiled}");
    assert!(compiled.contains("foo(uv)"), "{compiled}");
    assert!(!compiled.contains("foo_"), "{compiled}");
    let redefined = "\
precision mediump float;
struct S { float foo; };
float get(S s) { return s.foo; }
float get(S s) { return s.foo + 1.0; }
void main() {
  S s;
  s.foo = 1.0;
  gl_FragColor = vec4(get(s), 0.0, 0.0, 1.0);
}
";
    assert!(compile_shader(redefined, Stage::Fragment, false, caps).is_err());
  }

  #[test]
  fn skipped_branch_accepts_out_of_charset_characters() {
    let caps = ShaderCaps::default();
    let compile = |body: &str| {
      let source = format!(
        "precision mediump float;\n{body}\nvoid main() {{\n  gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);\n}}\n"
      );
      compile_shader(&source, Stage::Fragment, false, caps)
    };
    let kept =
      compile("#if 0\n$\n#else\nfloat kept = 1.0;\n#endif").expect("else arm");
    assert!(kept.contains("kept"), "{kept}");
    assert!(!kept.contains('$'), "{kept}");
    for body in [
      "#if 0\n$\n#endif",
      "#if 0\n#$\n#endif",
      "#if 0\n\"\n#endif",
      "#if 0\n#\"\n#endif",
      "#if 0\n#line 42 \"foo.glsl\"\n#endif",
      "#if 0\n##line 42 \"foo.glsl\"\n#endif",
      "#if 0\n一些注释\n#endif",
    ] {
      let compiled = compile(body).expect(body);
      assert!(!compiled.contains('$'), "{body}\n{compiled}");
      assert!(!compiled.contains('"'), "{body}\n{compiled}");
    }
    for body in [
      "#define TEST // \"",
      "#define TEST // $",
      "// $\n// \"",
      "/* $\n\" */",
    ] {
      compile(body).expect(body);
    }
    for body in [
      "$",
      "\"",
      "#$",
      "#\"",
      "#line 42 \"foo.glsl\"",
      "##line 42 \"foo.glsl\"",
      "#if 1\n$\n#endif",
      "#if 0\n#else\n$\n#endif",
      "一些注释",
    ] {
      assert!(compile(body).is_err(), "{body}");
    }
  }

  #[test]
  fn sampler_field_of_a_struct_links() {
    let caps = ShaderCaps::default();
    let fragment = "\
precision mediump float;
struct SomeStruct {
  sampler2D source;
};
vec4 fun(SomeStruct s) {
  return texture2D(s.source, vec2(0.5));
}
uniform SomeStruct green;
void main() {
  gl_FragColor = fun(green);
}
";
    let plan = prepare("", fragment, false).expect("plan");
    assert!(
      plan
        .samplers
        .iter()
        .any(|sampler| sampler.name == "green.source" && !sampler.array)
    );
    assert!(
      plan
        .structs
        .iter()
        .any(|def| { def.sampler_only && !def.source.contains("sampler2D") })
    );
    let source = compile_shader(fragment, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(source.contains("texture(sampler2D("), "{source}");
    assert!(source.contains("green_d_source_yz_tex"), "{source}");
    assert!(!source.contains("sampler2D source"), "{source}");

    let array = "\
precision mediump float;
struct SomeStruct {
  sampler2D source;
};
vec4 fun(SomeStruct s[2]) {
  return texture2D(s[0].source, vec2(0.5));
}
uniform SomeStruct green[2];
void main() {
  gl_FragColor = fun(green);
}
";
    let plan = prepare("", array, false).expect("array plan");
    assert!(plan.samplers.iter().any(|sampler| {
      sampler.name == "green[0].source" && sampler.count == 1
    }));
    assert!(
      plan
        .samplers
        .iter()
        .any(|sampler| sampler.name == "green[1].source")
    );
    let source = compile_shader(array, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(source.contains("green_0_d_source_yz_tex"), "{source}");

    let field_array = "\
precision mediump float;
struct S {
  sampler2D sam[2];
};
uniform S uni;
vec4 useSampler(S arg) {
  return texture2D(arg.sam[0], vec2(0.0));
}
void main() {
  gl_FragColor = useSampler(uni);
}
";
    let plan = prepare("", field_array, false).expect("field array plan");
    assert!(plan.samplers.iter().any(|sampler| {
      sampler.name == "uni.sam" && sampler.count == 2 && sampler.array
    }));
    let source = compile_shader(field_array, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(source.contains("uni_d_sam_0_yz_tex"), "{source}");
    assert!(source.contains("texture(sampler2D("), "{source}");
  }

  #[test]
  fn struct_mat2_field_constructs_and_reads() {
    let caps = ShaderCaps::default();
    let vertex = "\
attribute vec4 vPosition;
void main() {
  gl_Position = vPosition;
}
";
    let construct = "\
precision mediump float;
struct S {
    mat2 rotation;
};
void main(void) {
    float angle = 1.0;
    S(mat2(1.0, angle, 1.0, 1.0));
}
";
    let (_, fragment, _) =
      link_sources(vertex, construct, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(fragment.source.contains("vec4 rotation[2]"), "{fragment:?}");
    assert!(fragment.source.contains("yz_pack_mat2"), "{fragment:?}");
    assert!(!fragment.source.contains("mat2 rotation"), "{fragment:?}");

    let read = "\
precision mediump float;
struct sabcd {
 mat2 a;
};
void main(void) {
  sabcd s = sabcd(mat2(12.0, 29.0, 13.0, 26.0));
  sabcd s2 = s;
  gl_FragColor = vec4(vec3((s2.a[0][0] + s2.a[0][1] + s2.a[1][0] + s2.a[1][1]) / 80.0), 1.0);
}
";
    let (_, fragment, _) =
      link_sources(vertex, read, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(fragment.source.contains("vec4 a[2]"), "{fragment:?}");
    assert!(fragment.source.contains("yz_unpack_mat2"), "{fragment:?}");
    assert!(fragment.source.contains("yz_pack_mat2"), "{fragment:?}");
  }

  #[test]
  fn for_condition_constructor_compiles() {
    let caps = ShaderCaps::default();
    let source = "\
#version 300 es
precision mediump float;
out vec4 color;
void main() {
  float a[2] = float[2](0.0, 0.0);
  float b[2] = float[2](2.0, 1.0);
  float c = 0.0;
  for (int i = 1; bool((c = (a = b)[0]) + 1.0); ++i) {
    b[0] += 1.0;
    if (i >= 3) { break; }
  }
  color = vec4(c, 0.0, 0.0, 1.0);
}
";
    let compiled = compile_shader(source, Stage::Fragment, true, caps)
      .expect("bool constructor");
    assert!(compiled.contains(";( bool("), "{compiled}");
    let stayed = "\
#version 300 es
precision mediump float;
out vec4 color;
void main() {
  float a[2] = float[2](0.0, 0.0);
  float b[2] = float[2](2.0, 1.0);
  float c = 0.0;
  int i = 0;
  while (bool((c = (a = b)[0]) + 1.0)) {
    b[0] += 1.0;
    ++i;
    if (i >= 3) { break; }
  }
  color = vec4(c, 0.0, 0.0, 1.0);
}
";
    let compiled =
      compile_shader(stayed, Stage::Fragment, true, caps).expect("while");
    assert!(compiled.contains("while (bool("), "{compiled}");
    assert!(!compiled.contains("while ((bool"), "{compiled}");
    let plain = "\
#version 300 es
precision mediump float;
out vec4 color;
void main() {
  float c = 0.0;
  for (int i = 0; i < 3; ++i) { c += 1.0; }
  color = vec4(c, 0.0, 0.0, 1.0);
}
";
    let compiled =
      compile_shader(plain, Stage::Fragment, true, caps).expect("plain for");
    assert!(compiled.contains("i < 3"), "{compiled}");
    assert!(!compiled.contains("(i < 3)"), "{compiled}");
    let declared = "\
#version 300 es
precision mediump float;
out vec4 color;
void main() {
  for (int i = 0; const bool b = true; ++i) {
    color = b ? vec4(0.0, 1.0, 0.0, 1.0) : vec4(1.0, 0.0, 0.0, 1.0);
    break;
  }
}
";
    let compiled = compile_shader(declared, Stage::Fragment, true, caps)
      .expect("declaration");
    assert!(compiled.contains("const bool b"), "{compiled}");
    assert!(!compiled.contains("(const bool"), "{compiled}");
    let precise = "\
#version 300 es
precision mediump float;
out vec4 color;
void main() {
  float x = 1.0;
  for (int i = 0; mediump float(x) > 0.0; ++i) {
    color = vec4(x, 0.0, 0.0, 1.0);
    break;
  }
}
";
    let compiled = compile_shader(precise, Stage::Fragment, true, caps)
      .expect("precision constructor");
    assert!(compiled.contains(";(  float("), "{compiled}");
    let array = "\
#version 300 es
precision mediump float;
out vec4 color;
void main() {
  for (int i = 0; float[2](1.0, 2.0)[0] > 0.0; ++i) {
    color = vec4(1.0, 0.0, 0.0, 1.0);
    break;
  }
}
";
    let compiled = compile_shader(array, Stage::Fragment, true, caps)
      .expect("array constructor");
    assert!(compiled.contains(";( float[2]("), "{compiled}");
    let structure = "\
#version 300 es
precision mediump float;
out vec4 color;
struct S { float x; };
void main() {
  for (int i = 0; S(1.0).x > 0.0; ++i) {
    color = vec4(1.0, 0.0, 0.0, 1.0);
    break;
  }
}
";
    let compiled = compile_shader(structure, Stage::Fragment, true, caps)
      .expect("struct constructor");
    assert!(compiled.contains(";( S("), "{compiled}");
    let essl1 = "\
precision mediump float;
void main() {
  for (int i = 0; bool(true); ++i) {
    gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);
    break;
  }
}
";
    let compiled =
      compile_shader(essl1, Stage::Fragment, false, caps).expect("es 1.00");
    assert!(compiled.contains(";( bool("), "{compiled}");
  }

  #[test]
  fn uint_negation_wraps_modulo_two_to_the_32() {
    let caps = ShaderCaps::default();
    let uint_vertex = "\
#version 300 es
in highp vec4 pos;
uniform uint u_one;
uniform uint u_two;
uniform uint u_three;
out mediump vec4 v_color;
void main() {
  uint array[3];
  array[0] = u_one;
  array[1] = -u_two;
  array[2] = u_three;
  uint result = 0u;
  for (uint i = 0u; i < u_three; i++) {
    result += array[i];
  }
  v_color = (result == 2u) ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
  gl_Position = pos;
}
";
    let compiled = compile_shader(uint_vertex, Stage::Vertex, true, caps)
      .expect("uint minus");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("(0u - u_two)"), "{compiled}");
    assert!(!compiled.contains("-u_two"), "{compiled}");
    let nested = "\
#version 300 es
in highp vec4 pos;
uniform uint u_one;
uniform uint u_two;
uniform uint u_three;
out mediump vec4 v_color;
void main() {
  uint array[3];
  array[0] = u_one;
  array[1] = -(-(-u_two + 1u) + 1u);
  array[2] = u_three;
  uint result = 0u;
  for (uint i = 0u; i < u_three; i++) {
    result += array[i];
  }
  v_color = (result == 2u) ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
  gl_Position = pos;
}
";
    let compiled =
      compile_shader(nested, Stage::Vertex, true, caps).expect("nested uint");
    let compiled = strip_renames(&compiled);
    assert!(
      compiled.contains("(0u - ((0u - ((0u - u_two) + 1u)) + 1u))"),
      "{compiled}"
    );
    let int_vertex = "\
#version 300 es
in highp vec4 pos;
uniform int u_one;
uniform int u_two;
uniform int u_three;
out mediump vec4 v_color;
void main() {
  int array[3];
  array[0] = u_one;
  array[1] = -(-(-u_two + 1) + 1);
  array[2] = u_three;
  int result = 0;
  for (int i = 0; i < u_three; i++) {
    result += array[i];
  }
  v_color = (result == 2) ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
  gl_Position = pos;
}
";
    let compiled =
      compile_shader(int_vertex, Stage::Vertex, true, caps).expect("int minus");
    let compiled = strip_renames(&compiled);
    let body = compiled
      .lines()
      .filter(|line| !line.contains(" yz_neg(") || !line.contains(" v)"))
      .collect::<Vec<_>>()
      .join("\n");
    assert!(body.contains("-u_two"), "{compiled}");
    assert!(!body.contains("0u -"), "{compiled}");
    let implicit = "\
#version 300 es
in highp vec4 pos;
uniform uint u_one;
uniform uint u_two;
uniform uint u_three;
out mediump vec4 v_color;
void main() {
  uint array[3];
  array[0] = u_one;
  array[1] = 1u - u_two;
  array[2] = u_three;
  uint result = 0u;
  array[1] -= 1u;
  for (uint i = 0u; i < u_three; i++) {
    result += array[i];
  }
  v_color = (result == 2u) ? vec4(0, 1, 0, 1) : vec4(1, 0, 0, 1);
  gl_Position = pos;
}
";
    let compiled = compile_shader(implicit, Stage::Vertex, true, caps)
      .expect("uint subtract");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("1u - u_two"), "{compiled}");
    assert!(
      compiled.contains("-= 1u") || compiled.contains("-=1u"),
      "{compiled}"
    );
    assert!(!compiled.contains("(0u -"), "{compiled}");
    let mixed = "\
#version 300 es
precision highp float;
uniform uint x;
uint neg(uint a, uint b) { return -a + -b; }
out vec4 o;
void main() {
  uvec4 v = uvec4(1u, 2u, 3u, 4u);
  uvec4 n = -v;
  uvec2 s = -v.xy;
  uint c = -v.x;
  uint e = -v[1];
  uint lit = -1u;
  uint u = 2u;
  uint bin = 0u - u;
  uint sum = 1u + -u;
  u--;
  u -= 1u;
  float x = 1.0;
  int i = -2;
  o = vec4(-x, float(-i), float(n.x + s.x + c + e + lit + bin + sum + neg(1u, 1u)), 1.0);
}
";
    let compiled =
      compile_shader(mixed, Stage::Fragment, true, caps).expect("mixed");
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("(uvec4(0u) - v)"), "{compiled}");
    assert!(compiled.contains("(uvec2(0u) - v.xy)"), "{compiled}");
    assert!(compiled.contains("(0u - v.x)"), "{compiled}");
    assert!(compiled.contains("(0u - v[1])"), "{compiled}");
    assert!(compiled.contains("(0u - 1u)"), "{compiled}");
    assert!(compiled.contains("= 0u - u"), "{compiled}");
    assert!(compiled.contains("+ (0u - u)"), "{compiled}");
    assert!(compiled.contains("(0u - a)"), "{compiled}");
    assert!(compiled.contains("(0u - b)"), "{compiled}");
    assert!(compiled.contains("u--"), "{compiled}");
    assert!(compiled.contains("-x"), "{compiled}");
    assert!(compiled.contains("-i"), "{compiled}");
    assert!(!compiled.contains("0u - x"), "{compiled}");
    assert!(!compiled.contains("0u - i"), "{compiled}");
  }

  #[test]
  fn scalar_bitwise_applies_to_an_integer_vector() {
    let caps = ShaderCaps::default();
    for width in 2..=4 {
      let name = format!("ivec{width}");
      let source = format!(
        "\
#version 300 es
out highp vec4 myFragColor;
void main() {{
  highp {name} t;
  t = 0 | ({name}(t == t) * 0x8000);
  t = 0 & ({name}(t == t) * 0x8000);
  t = 0 ^ ({name}(t == t) * 0x8000);
  myFragColor = (t == {name}(0x8000)) ? vec4(1.0, 0.0, 0.0, 1.0) : vec4(0.0, 0.0, 0.0, 1.0);
}}
"
      );
      let compiled = compile_shader(&source, Stage::Fragment, true, caps)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
      assert!(compiled.contains(&format!("{name}(0) |")), "{compiled}");
      assert!(compiled.contains(&format!("{name}(0) &")), "{compiled}");
      assert!(compiled.contains(&format!("{name}(0) ^")), "{compiled}");
      assert!(!compiled.contains("= 0 |"), "{compiled}");
    }
    let scalar = "\
#version 300 es
out highp vec4 myFragColor;
void main() {
  highp int t;
  t = 0 | (int(t == t) * 0x8000);
  myFragColor = vec4(float(t), 0.0, 0.0, 1.0);
}
";
    let compiled =
      compile_shader(scalar, Stage::Fragment, true, caps).expect("scalar or");
    assert!(compiled.contains("0 |"), "{compiled}");
    assert!(!compiled.contains("ivec"), "{compiled}");
    let unsigned = "\
#version 300 es
out highp vec4 myFragColor;
void main() {
  highp uvec2 t;
  t = 0u | (uvec2(t == t) * 1u);
  myFragColor = vec4(float(t.x), 0.0, 0.0, 1.0);
}
";
    let compiled = compile_shader(unsigned, Stage::Fragment, true, caps)
      .expect("unsigned or");
    assert!(compiled.contains("uvec2(0u) |"), "{compiled}");
    let logical = "\
#version 300 es
precision mediump float;
out vec4 o;
void main() {
  bool b = false || true;
  o = b ? vec4(1.0, 0.0, 0.0, 1.0) : vec4(0.0, 0.0, 0.0, 1.0);
}
";
    let compiled =
      compile_shader(logical, Stage::Fragment, true, caps).expect("logical");
    assert!(compiled.contains("false"), "{compiled}");
    assert!(!compiled.contains("ivec"), "{compiled}");
  }

  #[test]
  fn a_struct_name_is_unique_in_its_scope() {
    let bad = "void main() {\n  struct T { int v1; };\n  T x;\n  gl_Position = vec4(float(x.v1));\n  struct T { float v2; };\n  T y;\n  gl_Position.x += y.v2;\n}\n";
    let error =
      compile_shader(bad, Stage::Vertex, false, ShaderCaps::default())
        .expect_err("duplicate struct");
    assert!(
      error.contains("struct T is declared twice in the same scope"),
      "{error}"
    );
    let siblings = "void main() {\n  gl_Position = vec4(0.0);\n  {\n    struct T { int v1; };\n    T x;\n    gl_Position.x += float(x.v1);\n  }\n  {\n    struct T { float v2; };\n    T x;\n    gl_Position.x += x.v2;\n  }\n}\n";
    compile_shader(siblings, Stage::Vertex, false, ShaderCaps::default())
      .expect("sibling scopes");
    let shadow = "void main() {\n  gl_Position = vec4(0.0);\n  struct T { int v1; };\n  T x;\n  gl_Position.x += float(x.v1);\n  {\n    struct T { float v2; };\n    T x;\n    gl_Position.x += x.v2;\n  }\n}\n";
    compile_shader(shadow, Stage::Vertex, false, ShaderCaps::default())
      .expect("nested scope");
    let after = "void main() {\n  gl_Position = vec4(0.0);\n  {\n    struct T { int v1; };\n    T x;\n    gl_Position.x += float(x.v1);\n  }\n  struct T { float v2; };\n  T x;\n  gl_Position.x += x.v2;\n}\n";
    compile_shader(after, Stage::Vertex, false, ShaderCaps::default())
      .expect("name after the block");
    let masked = "struct T { float f; };\nvoid main() {\n  T a;\n  gl_Position = vec4(0.0);\n  struct T { float q; };\n  gl_Position.x += a.f;\n  T b;\n  gl_Position.x += b.q;\n}\n";
    compile_shader(masked, Stage::Vertex, false, ShaderCaps::default())
      .expect("masked outer struct");
    let anonymous = "void main() {\n  struct { float a; } value;\n  value.a = 1.0;\n  gl_Position = vec4(value.a);\n}\n";
    compile_shader(anonymous, Stage::Vertex, false, ShaderCaps::default())
      .expect("anonymous struct");
  }

  #[test]
  fn a_declarator_at_the_end_of_the_source_is_an_error() {
    for source in [
      "varying float colors[3",
      "precision mediump float;\nvoid main() {}\nfloat a[2]",
    ] {
      for stage in [Stage::Vertex, Stage::Fragment] {
        for webgl2 in [false, true] {
          compile_shader(source, stage, webgl2, ShaderCaps::default())
            .expect_err("truncated declarator");
        }
      }
    }
  }

  #[test]
  fn deep_nesting_is_a_compile_error() {
    let shader = |body: String| {
      format!(
        "precision mediump float;\nuniform float u;\nuniform bool c;\nvoid main() {{\n{body}\ngl_FragColor = vec4(0.0);\n}}\n"
      )
    };
    let compile = |source: &str| {
      compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
    };
    let cases = |depth: usize| {
      vec![
        shader(format!(
          "float x = {}u{};",
          "(".repeat(depth),
          ")".repeat(depth)
        )),
        shader(format!("float x = {}u;", "- ".repeat(depth))),
        shader(format!(
          "float x = 0.0; {} x = 1.0;",
          "if (c) ".repeat(depth)
        )),
        shader(format!(
          "float x = 0.0; {} x = 1.0; {}",
          "{ ".repeat(depth),
          "} ".repeat(depth)
        )),
        shader(format!("float x; {} u;", "x = ".repeat(depth))),
        shader(format!(
          "\n#if {}1{}\nfloat x = 1.0;\n#endif\n",
          "(".repeat(depth),
          ")".repeat(depth)
        )),
      ]
    };
    for source in cases(200) {
      compile(&source).unwrap_or_else(|error| panic!("{error}\n{source}"));
    }
    for source in cases(MAX_NESTING + 1) {
      let error = compile(&source).expect_err("deep nesting");
      assert!(error.contains("nests more than 256 levels"), "{error}");
    }
    // Each expansion adds two levels that the source text does not show.
    let mut macro_nest = String::from("\n#define W(x) ((x))\nfloat x = ");
    macro_nest.push_str(&"W(".repeat(150));
    macro_nest.push('u');
    macro_nest.push_str(&")".repeat(150));
    macro_nest.push(';');
    let error = compile(&shader(macro_nest)).expect_err("expanded nesting");
    assert!(error.contains("nests more than 256 levels"), "{error}");
    // A comparison is not an assignment, and an unbalanced macro body does
    // not carry into the next line.
    let mut flat = String::from("\n#define OPEN ((((\nbool b = ");
    for _ in 0..150 {
      flat.push_str("u <= u && u != u && ");
    }
    flat.push_str("true;");
    compile(&shader(flat)).expect("flat comparisons");
  }

  #[test]
  fn a_main_prototype_keeps_the_main_rewrites() {
    let vertex = "attribute vec4 p;\nuniform float u;\nvoid main();\nfloat g = u * 2.0;\nvoid main() {\n  gl_Position = p * g;\n}\n";
    let fragment = "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nvoid main();\nvoid main() {\n  gl_FragColor = vec4(1.0);\n}\n";
    let caps = ShaderCaps {
      draw_buffers: true,
      max_draw_buffers: 4,
      ..ShaderCaps::default()
    };
    let (vertex, fragment, _) =
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let body = vertex
      .source
      .rsplit("void main()")
      .next()
      .unwrap_or_default();
    assert!(body.contains("gl_Position.y = -gl_Position.y"), "{body}");
    assert!(body.contains("g = u * 2.0"), "{body}");
    assert!(
      !vertex.source.contains("float g = u * 2.0"),
      "{}",
      vertex.source
    );
    assert!(
      fragment.source.contains("yz_frag_data_3 = yz_frag_color"),
      "{}",
      fragment.source
    );
  }

  #[test]
  fn an_unbraced_return_keeps_its_condition() {
    let vertex = "attribute vec4 p;\nuniform bool c;\nvoid main() {\n  gl_Position = p;\n  if (c) return;\n  else if (p.x > 0.0) return ;\n  for (int i = 0; i < 2; i++) if (p.y > 0.0) return;\n  gl_Position = vec4(1.0);\n}\n";
    let compiled =
      compile_shader(vertex, Stage::Vertex, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let flip = "gl_Position.y = -gl_Position.y;";
    assert_eq!(compiled.matches(flip).count(), 4, "{compiled}");
    let compact: String =
      compiled.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
      compact.contains("if((c!=0)){gl_Position.y=-gl_Position.y;"),
      "{compiled}"
    );
    assert!(compact.contains("*0.5;return;}else"), "{compiled}");
    assert!(
      compact.contains("*0.5;return;}gl_Position=vec4"),
      "{compiled}"
    );
  }

  #[test]
  fn an_essl3_global_initializer_is_constant() {
    let shader = |globals: &str| {
      format!(
        "#version 300 es\nprecision mediump float;\nuniform float u;\n{globals}\nout vec4 o;\nvoid main() {{ o = vec4(x); }}\n"
      )
    };
    let compile = |source: &str| {
      compile_shader(source, Stage::Fragment, true, ShaderCaps::default())
    };
    for globals in [
      "float x = u;",
      "float a = 1.0;\nfloat x = a * 2.0;",
      "float f() { return 1.0; }\nfloat x = f();",
      "float y = 1.0, x = u;",
    ] {
      let error = compile(&shader(globals)).expect_err(globals);
      assert!(error.contains("a global initializer cannot"), "{error}");
    }
    for globals in [
      "float x = 2.0;",
      "const float a = 1.0;\nfloat x = sin(a) * 2.0;",
      "const float a = 1.0;\nconst float x = a;",
      "float x;",
    ] {
      compile(&shader(globals)).unwrap_or_else(|error| panic!("{error}"));
    }
    let local = "#version 300 es\nprecision mediump float;\nuniform float u;\nout vec4 o;\nvoid main() { float x = u; o = vec4(x); }\n";
    compile(local).unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn naga_does_not_preprocess_the_output_again() {
    let compile = |source: &str| {
      compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}\n{source}"))
    };
    let compact = |text: &str| -> String {
      text.chars().filter(|c| !c.is_whitespace()).collect()
    };
    // A macro that names itself is expanded once.
    let scale = compile(
      "precision mediump float;\nuniform float scale;\n#define scale (scale * 2.0)\nvoid main() { gl_FragColor = vec4(scale); }\n",
    );
    assert!(scale.contains("// #define scale"), "{scale}");
    let module = parse_naga(&scale, Stage::Fragment).expect("parse");
    let multiplies = module
      .functions
      .iter()
      .map(|(_, function)| function)
      .chain(module.entry_points.iter().map(|entry| &entry.function))
      .flat_map(|function| function.expressions.iter())
      .filter(|(_, expression)| {
        matches!(
          expression,
          naga::Expression::Binary {
            op: naga::BinaryOperator::Multiply,
            ..
          }
        )
      })
      .count();
    assert_eq!(multiplies, 1, "{scale}");
    // `GL_ES` is decided here, together with a user macro.
    let mixed = compile(
      "precision mediump float;\n#define FOO\n#if defined(GL_ES) && defined(FOO)\nconst float x = 1.0;\n#else\nconst float x = 2.0;\n#endif\nvoid main() { gl_FragColor = vec4(x); }\n",
    );
    assert!(
      compact(&mixed).contains("#if1//#ifdefined(GL_ES)"),
      "{mixed}"
    );
  }

  #[test]
  fn preprocessor_conditions_use_every_operator() {
    let taken = |condition: &str| {
      let source = format!(
        "precision mediump float;\n#if {condition}\nvoid main() {{ gl_FragColor = vec4(1.0); }}\n#else\nvoid main() {{ gl_FragColor = vec4(0.0); }}\n#endif\n"
      );
      let compiled =
        compile_shader(&source, Stage::Fragment, false, ShaderCaps::default())
          .unwrap_or_else(|error| panic!("{condition}: {error}"));
      compiled.contains("vec4(1.0)") && !compiled.contains("vec4(0.0)") || {
        let body = compiled.split("#else").next().unwrap_or_default();
        compiled.contains("#if 1") && body.contains("vec4(1.0)")
      }
    };
    for condition in [
      "010 == 8",
      "0x10 == 16",
      "5 % 2 == 1",
      "(1 << 2) == 4",
      "(12 >> 2) == 3",
      "(6 & 3) == 2 && (6 | 1) == 7 && (6 ^ 3) == 5",
      "~0 == -1",
      "1 /* comment */",
      "1 < 2 == 1",
      "0 || 1",
      "!defined(NOPE) && defined GL_ES",
      "__VERSION__ == 100",
      "1 || 1 / 0",
    ] {
      assert!(taken(condition), "{condition}");
    }
    for condition in [
      "010 == 10",
      "0 && 1",
      "2 - 1 - 1",
      "0 && (1 / 0)",
      "defined(NOPE) && NOPE > 1",
    ] {
      assert!(!taken(condition), "{condition}");
    }
    let function_like = "precision mediump float;\n#define TWICE(x) ((x) * 2)\n#if TWICE(3) == 6\nvoid main() { gl_FragColor = vec4(1.0); }\n#endif\n";
    compile_shader(
      function_like,
      Stage::Fragment,
      false,
      ShaderCaps::default(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    for condition in ["1 / 0", "NOPE", "1 +", "(1", "1.0"] {
      let source = format!(
        "precision mediump float;\n#if {condition}\n#endif\nvoid main() {{ gl_FragColor = vec4(1.0); }}\n"
      );
      compile_shader(&source, Stage::Fragment, false, ShaderCaps::default())
        .expect_err(condition);
    }
  }

  #[test]
  fn an_infinity_divisor_is_not_the_sum() {
    for expression in ["u / 1e40 + u", "u / -1e40 + u", "u * 1e40 - u"] {
      let source = format!(
        "precision mediump float;\nuniform float u;\nvoid main() {{ float x = {expression}; gl_FragColor = vec4(x); }}\n"
      );
      let compiled =
        compile_shader(&source, Stage::Fragment, false, ShaderCaps::default())
          .unwrap_or_else(|error| panic!("{error}"));
      let body = compiled.rsplit("void main()").next().unwrap_or_default();
      assert!(!body.contains("yz_inf_"), "{body}");
      assert!(!body.contains("yz_ninf_"), "{body}");
    }
    let sum = "precision mediump float;\nuniform float u;\nvoid main() { float x = u - 1e40 + u; gl_FragColor = vec4(x); }\n";
    let compiled =
      compile_shader(sum, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("yz_inf_add(u)"), "{compiled}");
  }

  #[test]
  fn fixed_locations_are_claimed_before_automatic_ones() {
    let fragment = "precision mediump float;\nvarying vec4 v;\nvoid main() { gl_FragColor = v; }\n";
    let link = |vertex: &str, webgl2: bool, bound: &[(&str, u32)]| {
      let fragment = if webgl2 {
        "#version 300 es\nprecision mediump float;\nin vec4 v;\nout vec4 o;\nvoid main() { o = v; }\n"
      } else {
        fragment
      };
      let bound = bound
        .iter()
        .map(|(name, location)| (name.to_string(), *location))
        .collect::<HashMap<_, _>>();
      let caps = ShaderCaps::default();
      let (vertex, _, _) =
        link_sources(vertex, fragment, webgl2, caps, caps, &bound)
          .unwrap_or_else(|error| panic!("{error}\n{vertex}"));
      vertex
    };
    let location = |shader: &Rewritten, name: &str| {
      shader
        .inputs
        .iter()
        .find(|input| input.name == name)
        .map(|input| input.location)
    };
    let later_bound = link(
      "attribute vec2 uv;\nattribute vec4 position;\nvarying vec4 v;\nvoid main() { v = vec4(uv, 0.0, 1.0); gl_Position = position; }\n",
      false,
      &[("position", 0)],
    );
    assert_eq!(location(&later_bound, "position"), Some(0));
    assert_eq!(location(&later_bound, "uv"), Some(1));
    let later_explicit = link(
      "#version 300 es\nin vec4 a;\nlayout(location = 0) in vec4 b;\nout vec4 v;\nvoid main() { v = a; gl_Position = b; }\n",
      true,
      &[],
    );
    assert_eq!(location(&later_explicit, "b"), Some(0));
    assert_eq!(location(&later_explicit, "a"), Some(1));
    let matrix = link(
      "#version 300 es\nlayout(location = 1) in vec4 a;\nin mat2 m;\nout vec4 v;\nvoid main() { v = a + vec4(m[0], m[1]); gl_Position = a; }\n",
      true,
      &[],
    );
    assert_eq!(location(&matrix, "m"), Some(2), "{}", matrix.source);
    assert!(
      matrix
        .source
        .contains("layout(location = 2) in vec2 m_yz_c0")
    );
    assert!(
      matrix
        .source
        .contains("layout(location = 3) in vec2 m_yz_c1")
    );
    let several = link(
      "attribute vec4 a, b;\nvarying vec4 v;\nvoid main() { v = a; gl_Position = b; }\n",
      false,
      &[("b", 5)],
    );
    assert_eq!(location(&several, "a"), Some(0));
    assert_eq!(location(&several, "b"), Some(5));
  }

  #[test]
  fn a_split_arithmetic_chain_keeps_its_meaning() {
    let terms = |base: &str| {
      (0..18)
        .map(|index| format!("{base}*{index}.0"))
        .collect::<Vec<_>>()
        .join(" + ")
    };
    let compile = |body: String| {
      let source = format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform float u;\nuniform int k;\nfloat g_value;\nfloat read() {{ return g_value; }}\nout vec4 o;\nvoid main() {{\n{body}\n}}\n"
      );
      let compiled =
        compile_shader(&source, Stage::Fragment, true, ShaderCaps::default())
          .unwrap_or_else(|error| panic!("{error}\n{source}"));
      compiled
        .rsplit("void main()")
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
    };
    // The split statements stay under the condition.
    let unbraced = compile(format!(
      "float x = 0.0;\nif (u > 1.0) x = {};\no = vec4(x);",
      terms("u")
    ));
    assert!(unbraced.contains("if(u>1.0){x=u*0.0;"), "{unbraced}");
    assert!(unbraced.contains("x=x+u*17.0;}o=vec4(x);"), "{unbraced}");
    let looped = compile(format!(
      "float x = 0.0;\nfor (int i = 0; i < 2; i++) x = {};\no = vec4(x);",
      terms("u")
    ));
    assert!(looped.contains("i++){x=u*0.0;"), "{looped}");
    // An outer assignment receives the whole sum.
    let chained = compile(format!(
      "float x;\nfloat y;\ny = x = {};\no = vec4(x, y, 0.0, 1.0);",
      terms("u")
    ));
    assert!(chained.contains("y=x=yz_arith_"), "{chained}");
    // A function that reads the target sees its old value.
    let called = compile(format!(
      "g_value = 5.0;\ng_value = u + read() + {};\no = vec4(g_value);",
      terms("u")
    ));
    assert!(called.contains("g_value=yz_arith_"), "{called}");
    assert!(!called.contains("g_value=g_value+"), "{called}");
    // A shift binds more loosely than the sum, so nothing is regrouped.
    let shifted = compile(format!(
      "int x;\nx = k + k << 1 + {};\no = vec4(float(x));",
      (0..17).map(|_| "k").collect::<Vec<_>>().join(" + ")
    ));
    assert!(!shifted.contains("x=x+"), "{shifted}");
  }

  #[test]
  fn a_yz_identifier_is_reserved() {
    for source in [
      "precision mediump float;\nvec4 yz_frag_color;\nvoid main() { gl_FragColor = vec4(1.0); }\n",
      "precision mediump float;\nvoid main() { float yz_arith_0 = 1.0; gl_FragColor = vec4(yz_arith_0); }\n",
      "precision mediump float;\n#define COLOR yz_frag_color\nvoid main() { vec4 COLOR = vec4(1.0); gl_FragColor = COLOR; }\n",
    ] {
      let error =
        compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
          .expect_err(source);
      assert!(error.contains("reserved identifier yz_"), "{error}");
    }
    let skipped = "precision mediump float;\n#if 0\nvec4 yz_frag_color;\n#endif\nvoid main() {\n  struct { float a; } anonymous;\n  anonymous.a = 1.0;\n  gl_FragColor = vec4(anonymous.a);\n}\n";
    compile_shader(skipped, Stage::Fragment, false, ShaderCaps::default())
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn the_compiler_thread_sees_the_device_limits() {
    COMPILER_LIMITS.with(|slot| {
      slot.set(Some(DeviceLimits {
        vertex_attribs: 5,
        texture_units: (6, 3, 9),
      }))
    });
    let vertex = "attribute vec4 p;\nvarying vec4 v;\nvoid main() {\n  v = vec4(float(gl_MaxVertexAttribs), float(gl_MaxTextureImageUnits), float(gl_MaxVertexTextureImageUnits), float(gl_MaxCombinedTextureImageUnits));\n  gl_Position = p;\n}\n";
    let compiled =
      compile_shader(vertex, Stage::Vertex, false, ShaderCaps::default());
    COMPILER_LIMITS.with(|slot| slot.set(None));
    let compiled = compiled.unwrap_or_else(|error| panic!("{error}"));
    assert!(
      compiled.contains("vec4(float(5), float(6), float(3), float(9))"),
      "{compiled}"
    );
  }

  #[test]
  fn a_two_row_matrix_index_runs_once() {
    let vertex = "#version 300 es\nuniform mat2 m[3];\nin vec4 p;\nout vec4 v;\nvoid main() {\n  int i = int(p.w);\n  mat2 a = m[i++];\n  v = vec4(a[0], a[1]) * float(i);\n  gl_Position = p;\n}\n";
    let compiled =
      compile_shader(vertex, Stage::Vertex, true, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(compiled.matches("i++").count(), 1, "{compiled}");
    assert!(compiled.contains("yz_load_m(int(i++))"), "{compiled}");
  }

  #[test]
  fn sampler_names_do_not_collide() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nuniform sampler2D u[2];\nuniform sampler2D u_1;\nuniform sampler2D u_1_yz2;\nvoid main() { gl_FragColor = texture2D(u[1], vec2(0.0)) + texture2D(u_1, vec2(0.0)) + texture2D(u_1_yz2, vec2(0.0)); }\n";
    let (_, fragment) = compile_pair(vertex, fragment);
    let declared = fragment
      .source
      .lines()
      .filter(|line| line.contains("uniform texture2D"))
      .collect::<Vec<_>>();
    let names = declared
      .iter()
      .filter_map(|line| line.split(' ').next_back())
      .collect::<HashSet<_>>();
    assert_eq!(names.len(), 4, "{}", fragment.source);
    assert!(
      !fragment
        .source
        .contains("sampler2D(u_1_yz_tex, u_1_yz_samp)"),
      "{}",
      fragment.source
    );
  }

  #[test]
  fn a_whole_array_use_keeps_every_element_active() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nuniform vec4 u[4];\nvec4 sum(vec4 a[4]) { return a[0] + a[3]; }\nvoid main() { gl_FragColor = sum(u) + u[0]; }\n";
    let (_, _, plan) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let member = plan
      .members
      .iter()
      .find(|member| member.name == "u")
      .unwrap_or_else(|| panic!("u is not a member"));
    assert_eq!(member.active, 4);
  }

  #[test]
  fn a_local_shadows_a_rewritten_uniform() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let cases = [
      (
        "precision mediump float;\nuniform float u[2];\nvoid main() { float u[2]; u[0] = 1.0; u[1] = 2.0; gl_FragColor = vec4(u[0] + u[1]); }\n",
        "u[0] = 1.0",
      ),
      (
        "precision mediump float;\nuniform bool b;\nfloat f(bool b) { return b ? 1.0 : 0.0; }\nvoid main() { gl_FragColor = vec4(f(!b)); }\n",
        "return b ? 1.0",
      ),
      (
        "precision mediump float;\nuniform mat2 m;\nvoid main() { mat2 m = mat2(2.0); m[0] = vec2(1.0); gl_FragColor = vec4(m[0], m[1]); }\n",
        "m[0] = vec2(1.0)",
      ),
      (
        "precision mediump float;\nuniform float u[2];\nvoid main() { float r = 0.0; for (int i = 0; i < 1; i++) { float u[2]; u[1] = 3.0; r += u[1]; } gl_FragColor = vec4(r + u[1]); }\n",
        "r + u[1].x",
      ),
      (
        "precision mediump float;\nuniform float u[2];\nvoid main() { float x = u[0]; { float u = x; x = u; } gl_FragColor = vec4(x + u[1]); }\n",
        "float x = u[0].x",
      ),
    ];
    for (fragment, expected) in cases {
      let (_, compiled, _) = link_sources(
        vertex,
        fragment,
        false,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{fragment}: {error}"));
      let compiled = Rewritten {
        source: strip_renames(&compiled.source),
        ..compiled
      };
      assert!(compiled.source.contains(expected), "{}", compiled.source);
    }
    let global = "precision mediump float;\nuniform bool b;\nvoid main() { bool c = b; gl_FragColor = vec4(c ? 1.0 : 0.0); }\n";
    let (_, compiled, _) = link_sources(
      vertex,
      global,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let compiled = Rewritten {
      source: strip_renames(&compiled.source),
      ..compiled
    };
    assert!(compiled.source.contains("(b != 0)"), "{}", compiled.source);
  }

  #[test]
  fn a_matrix_varying_keeps_its_interpolation() {
    let vertex = "#version 300 es\nin vec4 p;\nflat out mat2 m;\ncentroid out mat3 n;\nvoid main() { m = mat2(p.x); n = mat3(p.y); gl_Position = p; }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nflat in mat2 m;\ncentroid in mat3 n;\nout vec4 o;\nvoid main() { o = vec4(m[0], m[1]) + vec4(n[2], 1.0); }\n";
    let (vertex, fragment, _) = link_sources(
      vertex,
      fragment,
      true,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    for source in [&vertex.source, &fragment.source] {
      assert!(
        source.contains("flat out vec2 m_yz_c1")
          || source.contains("flat in vec2 m_yz_c1"),
        "{source}"
      );
      assert!(
        source.contains("centroid out vec3 n_yz_c2")
          || source.contains("centroid in vec3 n_yz_c2"),
        "{source}"
      );
    }
  }

  #[test]
  fn a_removed_point_size_keeps_the_next_statement() {
    let vertex = "#version 450\nlayout(location = 0) in vec4 p;\nvoid main() {\n  int i = 0;\n  if (p.x > 0.0) gl_PointSize = float(i++);\n  gl_Position = p;\n  gl_PointSize += 1.0;\n}\n";
    let lowered = lower_point_sprites(vertex);
    assert!(
      lowered.contains(
        "if (p.x > 0.0) yz_point_size = float(i++);\n  gl_Position = p;"
      ),
      "{lowered}"
    );
    assert!(
      lowered.starts_with("#version 450\nfloat yz_point_size = 1.0;\n"),
      "{lowered}"
    );
    parse_naga_stage(&lowered, naga::ShaderStage::Vertex)
      .unwrap_or_else(|error| panic!("{error}: {lowered}"));
  }

  #[test]
  fn an_octal_or_hex_array_length_is_its_value() {
    assert_eq!(int_literal("010"), Some(8));
    assert_eq!(int_literal("0x1F"), Some(31));
    assert_eq!(int_literal("12u"), Some(12));
    assert_eq!(int_literal("0"), Some(0));
    assert_eq!(int_literal("09"), None);
    assert_eq!(int_literal("1.0"), None);
    assert_eq!(int_literal("1e2"), None);
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nuniform vec4 u[010];\nuniform vec4 h[0x3];\nvoid main() { gl_FragColor = u[7] + u[0x6] + h[2]; }\n";
    let (_, compiled, plan) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let count = |name: &str| {
      plan
        .members
        .iter()
        .find(|member| member.name == name)
        .map(|member| (member.count, member.active))
    };
    assert_eq!(count("u"), Some((8, 8)), "{}", compiled.source);
    assert_eq!(count("h"), Some((3, 3)), "{}", compiled.source);
  }

  #[test]
  fn a_struct_matrix_field_is_written_and_read() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let cases = [
      (
        "precision mediump float;\nstruct A { mat2 m; };\nstruct B { vec4 m[2]; };\nvec4 f() { A s = A(mat2(1.0, 2.0, 3.0, 4.0)); return vec4(s.m * vec2(1.0), 0.0, 0.0); }\nvec4 g() { B s; s.m[0] = vec4(1.0); s.m[1] = vec4(2.0); return s.m[1].zwxy; }\nvoid main() { gl_FragColor = f() + g(); }\n",
        "s.m[1].zwxy",
      ),
      (
        "precision mediump float;\nstruct A { mat2 m; };\nvoid main() { A s = A(mat2(1.0)); s.m = mat2(2.0); gl_FragColor = vec4(s.m[0], s.m[1]); }\n",
        "s.m = yz_pack_mat2(mat2(2.0))",
      ),
      (
        "precision mediump float;\nstruct A { mat2 m; };\nvoid main() { A s = A(mat2(1.0)); s.m *= 2.0; gl_FragColor = vec4(s.m[0], s.m[1]); }\n",
        "s.m = yz_pack_mat2(yz_unpack_mat2(s.m) * ( 2.0))",
      ),
      (
        "precision mediump float;\nstruct A { mat2 m; };\nA make() { return A(mat2(3.0)); }\nvoid main() { gl_FragColor = vec4(make().m * vec2(1.0), 0.0, 1.0); }\n",
        "yz_unpack_mat2(make().m)",
      ),
      (
        "precision mediump float;\nstruct A { mat2 m; };\nvoid main() { A s = A(mat2(1.0)); s.m[1] = vec2(5.0); s.m[0].y += 1.0; gl_FragColor = vec4(s.m[0], s.m[1]); }\n",
        "s.m[1].xy = vec2(5.0)",
      ),
      (
        "precision mediump float;\nstruct A { mat2 m; };\nvec2 f(A a) { return a.m * vec2(1.0); }\nvoid main() { gl_FragColor = vec4(f(A(mat2(1.0))), 0.0, 1.0); }\n",
        "yz_unpack_mat2(a.m)",
      ),
    ];
    for (fragment, expected) in cases {
      let (_, compiled, _) = link_sources(
        vertex,
        fragment,
        false,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{fragment}: {error}"));
      let squeeze = |text: &str| text.replace([' ', '\n'], "");
      assert!(
        squeeze(&compiled.source).contains(&squeeze(expected)),
        "{}",
        compiled.source
      );
    }
  }

  #[test]
  fn an_array_length_is_a_constant_expression() {
    let vertex = "#define N 2\nconst int M = N + 1;\nattribute vec4 p;\nvarying vec4 v[ N ];\nvarying vec4 w[M];\nvoid main() { v[0] = p; v[1] = p; w[2] = p; gl_Position = p; }\n";
    let fragment = "precision mediump float;\n#define N 2\nconst int M = N + 1;\nstruct S { vec4 a[M]; };\nuniform S s;\nuniform vec4 u[M * 2 - 1];\nvarying vec4 v[N];\nvarying vec4 w[M];\nvoid main() { gl_FragColor = v[0] + v[1] + w[2] + s.a[2] + u[4]; }\n";
    let (_, compiled, plan) = link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let count = plan
      .members
      .iter()
      .find(|member| member.name == "u")
      .map(|member| member.count);
    assert_eq!(count, Some(5), "{}", compiled.source);
    assert!(compiled.source.contains("vec4 a[3]"), "{}", compiled.source);
    let float_length = "precision mediump float;\nuniform vec4 u[2.0];\nvoid main() { gl_FragColor = u[0]; }\n";
    assert!(
      compile_shader(
        float_length,
        Stage::Fragment,
        false,
        ShaderCaps::default()
      )
      .is_err()
    );
  }

  #[test]
  fn a_hex_literal_is_an_integer() {
    for body in [
      "int a = 0xE; int b = 0x1e + 1; gl_FragColor = vec4(float(a + b));",
      "gl_FragColor = vec4(f(0xE));",
      "int v = k > 0 ? 0xE : 1; gl_FragColor = vec4(float(v));",
    ] {
      let fragment = format!(
        "precision mediump float;\nuniform int k;\nfloat f(int x) {{ return float(x); }}\nvoid main() {{ {body} }}\n"
      );
      compile_shader(&fragment, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
    let mixed = "precision mediump float;\nvoid main() { float x = 0xE; gl_FragColor = vec4(x); }\n";
    assert!(
      compile_shader(mixed, Stage::Fragment, false, ShaderCaps::default())
        .is_err()
    );
  }

  #[test]
  fn a_name_has_the_type_of_its_own_scope() {
    let cases = [
      "float f(int x) { return float(x); } float f(float x) { return x; }\nvoid main() { gl_FragColor = vec4(f(1) + f(1.0)); }",
      "struct S { float a, b; int c; };\nvoid main() { S s = S(1.0, 2.0, 3); gl_FragColor = vec4(s.a + s.b + float(s.c)); }",
      "struct T { float q; }; struct S { T t; float x; int c; };\nvoid main() { S s = S(T(1.0), 2.0, 3); gl_FragColor = vec4(s.x + float(s.c)); }",
      "int x = 1;\nvoid main() { vec2 v; v.x = 1.0; gl_FragColor = vec4(v, float(x), 1.0); }",
      "int x = 1; float f(float x) { float y = x; return y * 2.0; }\nvoid main() { gl_FragColor = vec4(f(2.0) + float(x)); }",
      "int i = 3;\nvoid main() { float s = 0.0; for (float i = 0.0; i < 2.0; i += 1.0) { s = i; } gl_FragColor = vec4(s + float(i)); }",
      "vec4 x = vec4(1.0);\nvec2 f(float x) { return vec2(x, 1.0); }\nvoid main() { gl_FragColor = vec4(f(2.0), x.xy); }",
      "uniform float u;\nvec4 g() { vec4 a = vec4(u); return a; }\nvoid main() { float a = u; mat2 m = mat2(a); gl_FragColor = vec4(m[0], m[1]) + g(); }",
      "uniform float u;\nfloat h(vec3 n) { return n.x; }\nvoid main() { float n = u; gl_FragColor = vec4(dot(n, n) + h(vec3(u))); }",
    ];
    for body in cases {
      let fragment = format!("precision mediump float;\n{body}\n");
      compile_shader(&fragment, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
  }

  #[test]
  fn a_field_named_like_a_bool_uniform_is_not_rewritten() {
    let fragment = "precision mediump float;\nuniform bool x;\nstruct T { float x; };\nvoid main() {\n  T t = T(1.0);\n  vec2 p = vec2(2.0);\n  gl_FragColor = vec4(t.x, p.x, float(x), 1.0);\n}\n";
    let compiled =
      compile_shader(fragment, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("vec4(t.x, p.x,"), "{compiled}");
  }

  #[test]
  fn a_uniform_struct_with_a_bool_converts_to_the_user_struct() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragments = [
      "precision mediump float;\nstruct S { bool b; float x; };\nuniform S u;\nvoid main() { S l = S(true, 2.0); S m = u; float r = 0.0; if (l.b) r += 1.0; if (m.b) r += 2.0; if (u.b) r += 4.0; gl_FragColor = vec4(r, u.x, 0.0, 1.0); }\n",
      "precision mediump float;\nstruct S { bool b; float x; };\nuniform S u;\nS get() { return u; }\nvoid main() { float r = get().b ? 1.0 : 0.0; gl_FragColor = vec4(r, float(u.b), 0.0, 1.0); }\n",
      "precision mediump float;\nstruct S { bvec2 b; bool c[2]; };\nuniform S u[2];\nvoid main() { S m = u[1]; gl_FragColor = vec4(float(m.b.y), float(u[0].c[1]), float(any(u[0].b)), 1.0); }\n",
    ];
    for fragment in fragments {
      let (_, linked, _) = link_sources(
        vertex,
        fragment,
        false,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{fragment}: {error}"));
      assert!(linked.source.contains("yz_load_S("), "{}", linked.source);
    }
  }

  #[test]
  fn texture_arguments_take_the_other_rewrites() {
    let fragment = |body: &str| {
      format!(
        "precision mediump float;\nuniform sampler2D s;\nuniform sampler2D t;\nuniform bool b;\nvarying vec2 uv;\nvoid main() {{ {body} }}\n"
      )
    };
    for body in [
      "gl_FragColor = texture2D(s, texture2D(t, uv).xy);",
      "gl_FragColor = texture2D(s, uv, b ? 1.0 : 0.0);",
      "gl_FragColor = texture2D(s, b ? uv : uv.yx);",
    ] {
      compile_shader(
        &fragment(body),
        Stage::Fragment,
        false,
        ShaderCaps::default(),
      )
      .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
    let essl3 = [
      (
        Stage::Fragment,
        "#version 300 es\nprecision mediump float;\nuniform sampler2D s;\nin vec2 uv;\nout vec4 o;\nvoid main() { vec2 ip; o = texture(s, modf(uv, ip)); }\n",
      ),
      (
        Stage::Vertex,
        "#version 300 es\nuniform sampler2D s;\nin vec2 uv;\nvoid main() { gl_Position = texture(s, uv + float(gl_InstanceID)) + textureProj(s, vec3(uv, 1.0)) + textureOffset(s, uv, ivec2(1, 0)); }\n",
      ),
    ];
    for (stage, source) in essl3 {
      let compiled = compile_shader(source, stage, true, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{source}: {error}"));
      if stage == Stage::Vertex {
        assert!(compiled.contains("textureLodOffset("), "{compiled}");
        assert!(compiled.contains("0.0, ivec2(1, 0))"), "{compiled}");
      }
    }
  }

  #[test]
  fn a_sampler_overload_is_chosen_by_its_arguments() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragments = [
      "precision mediump float;\nuniform sampler2D t;\nvec4 f(sampler2D s) { return texture2D(s, vec2(0.5)); }\nvec4 f(float a) { return vec4(a); }\nvoid main() { gl_FragColor = f(t) + f(0.5); }\n",
      "precision mediump float;\nuniform sampler2D t;\nuniform samplerCube c;\nvec4 f(sampler2D s, vec2 a) { return texture2D(s, a); }\nvec4 f(vec3 a, samplerCube s) { return textureCube(s, a); }\nvoid main() { gl_FragColor = f(t, vec2(0.5)) + f(vec3(1.0), c); }\n",
      "precision mediump float;\nstruct S { sampler2D t; float x; };\nuniform S u;\nvec4 f(S s) { return texture2D(s.t, vec2(s.x)); }\nvec4 f(float a) { return vec4(a); }\nvoid main() { gl_FragColor = f(u) + f(0.5); }\n",
      "precision mediump float;\nuniform sampler2D u;\nvec4 f(sampler2D s) { return texture2D(s, vec2(0.5)); }\nvoid main() { gl_FragColor = f((u)); }\n",
    ];
    for fragment in fragments {
      link_sources(
        vertex,
        fragment,
        false,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{fragment}: {error}"));
    }
  }

  #[test]
  fn a_function_may_take_a_texture_name_of_the_other_language() {
    let cases = [
      (
        true,
        "#version 300 es\nprecision mediump float;\nuniform sampler2D s;\nin vec2 uv;\nout vec4 o;\nvec4 texture2D(sampler2D t, vec2 c) { return texture(t, c).bgra; }\nvoid main() { o = texture2D(s, uv); }\n",
      ),
      (
        false,
        "precision mediump float;\nuniform sampler2D s;\nvarying vec2 uv;\nvec4 texture(sampler2D t, vec2 c) { return texture2D(t, c).bgra; }\nvoid main() { gl_FragColor = texture(s, uv); }\n",
      ),
      (
        false,
        "precision mediump float;\nvarying vec2 uv;\nfloat textureLod(float x) { return x * 2.0; }\nvoid main() { gl_FragColor = vec4(textureLod(uv.x)); }\n",
      ),
    ];
    for (essl3, source) in cases {
      let compiled =
        compile_shader(source, Stage::Fragment, essl3, ShaderCaps::default())
          .unwrap_or_else(|error| panic!("{source}: {error}"));
      assert!(compiled.contains("yz_user_texture"), "{compiled}");
    }
  }

  #[test]
  fn a_sampler_array_parameter_takes_each_element() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragments = [
      "precision mediump float;\nuniform sampler2D u[2];\nvec4 f(sampler2D s[2]) { return texture2D(s[1], vec2(0.5)); }\nvoid main() { gl_FragColor = f(u); }\n",
      "precision mediump float;\nuniform sampler2D u[2];\nvec4 g(sampler2D t) { return texture2D(t, vec2(0.5)); }\nvec4 f(sampler2D s[2]) { return g(s[0]) + texture2D(s[1], vec2(0.5)); }\nvec4 h(sampler2D s[2]) { return f(s); }\nvoid main() { gl_FragColor = h(u); }\n",
    ];
    for fragment in fragments {
      link_sources(
        vertex,
        fragment,
        false,
        ShaderCaps::default(),
        ShaderCaps::default(),
        &HashMap::new(),
      )
      .unwrap_or_else(|error| panic!("{fragment}: {error}"));
    }
    let dynamic = "precision mediump float;\nuniform sampler2D u[2];\nuniform int i;\nvec4 f(sampler2D s[2]) { return texture2D(s[i], vec2(0.5)); }\nvoid main() { gl_FragColor = f(u); }\n";
    link_sources(
      vertex,
      dynamic,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .expect_err("a dynamic index");
  }

  #[test]
  fn a_uniform_struct_element_passes_its_samplers() {
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nstruct A { sampler2D t; float y; };\nuniform A arr[2];\nvec4 f(A s) { return texture2D(s.t, vec2(s.y)); }\nvoid main() { gl_FragColor = f(arr[1]) + f((arr[0])); }\n";
    link_sources(
      vertex,
      fragment,
      false,
      ShaderCaps::default(),
      ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn the_preprocessor_reads_comments_lines_and_continuations() {
    let caps = ShaderCaps::default();
    let comment = "precision mediump float;\n#define A 0.5 /* one\n two */\nvoid main() { gl_FragColor = vec4(A); }\n";
    compile_shader(comment, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let line = "precision mediump float;\n#if __LINE__ == 2\nconst float x = 1.0;\n#else\nconst float x = 2.0;\n#endif\nvoid main() { gl_FragColor = vec4(x); }\n";
    let compiled = compile_shader(line, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("x = 1.0"), "{compiled}");
    let moved = "precision mediump float;\n#line 10\n#if __LINE__ == 11\nconst float x = 1.0;\n#else\nconst float x = 2.0;\n#endif\nvoid main() { gl_FragColor = vec4(x); }\n";
    let compiled = compile_shader(moved, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("x = 1.0"), "{compiled}");
    let empty = "precision mediump float;\n#define F() 1.0\nvoid main() { gl_FragColor = vec4(F( )); }\n";
    compile_shader(empty, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let joined = "#version 300 es\nprecision mediump float;\nout vec4 o;\n#if 1 && \\\n 1\nin vec2 v;\nvoid main() { o = vec4(v, 1.0, 1.0) + vec4(float(__LINE__ == 8)); fl\\\noat y = 1.0; }\n#endif\n";
    compile_shader(joined, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let essl1 = "precision mediump float;\nvoid main() { gl_Frag\\\nColor = vec4(1.0); }\n";
    compile_shader(essl1, Stage::Fragment, false, caps)
      .expect_err("GLSL ES 1.00 has no line continuation");
  }

  #[test]
  fn an_unbraced_struct_or_loop_declaration_has_its_own_scope() {
    let caps = ShaderCaps::default();
    for source in [
      "precision mediump float;\nstruct S { float v; };\nuniform bool c;\nvoid main() { S x = S(1.0); if (c) S x = S(2.0); gl_FragColor = vec4(x.v); }\n",
      "precision mediump float;\nstruct S { float v; };\nuniform bool c;\nvoid main() { S x = S(1.0); if (c) x.v = 3.0; else highp S x = S(2.0); gl_FragColor = vec4(x.v); }\n",
    ] {
      compile_shader(source, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
    let essl3 = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { float x = 1.0; int i = 0; while (i++ < 2) float x = 2.0; do { i++; } while (i < 4); o = vec4(x); }\n";
    let compiled = compile_shader(essl3, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let compiled = strip_renames(&compiled);
    assert!(compiled.contains("{ float x = 2.0; }"), "{compiled}");
  }

  #[test]
  fn negation_of_an_untracked_unsigned_operand_wraps() {
    let caps = ShaderCaps::default();
    let fragment = |declarations: &str, body: &str| {
      format!(
        "#version 300 es\nprecision mediump float;\nout vec4 o;\n{declarations}\nvoid main() {{ {body} }}\n"
      )
    };
    for (declarations, body) in [
      (
        "uniform uint u;\nuint f(uint x) { return x; }",
        "o = vec4(float(-f(u)));",
      ),
      (
        "struct S { uint a; };\nuniform S s;",
        "o = vec4(float(-s.a));",
      ),
      ("uniform B { uvec2 v; };", "o = vec4(vec2(-v), 0.0, 0.0);"),
      (
        "uniform uvec2 a[2];",
        "uvec2 b[2]; b[0] = a[0]; o = vec4(vec2(-b[0]), 0.0, 0.0);",
      ),
      (
        "uniform uint u;\nuniform bool c;",
        "o = vec4(float(-(c ? u : 1u)));",
      ),
      (
        "uniform float f;",
        "const int k = -(3); switch (k) { case -(3): break; } mat2 m = mat2(f); o = vec4((-m)[0], -(f), 1.0);",
      ),
    ] {
      let source = fragment(declarations, body);
      compile_shader(&source, Stage::Fragment, true, caps)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
  }

  #[test]
  fn an_overload_call_is_not_recursion() {
    let caps = ShaderCaps::default();
    for source in [
      "precision mediump float;\nfloat f(float x) { return x; }\nfloat f(vec2 v) { return f(v.x); }\nvoid main() { gl_FragColor = vec4(f(vec2(1.0))); }\n",
      "precision mediump float;\nfloat f(vec2 v);\nfloat f(float x);\nvoid main() { gl_FragColor = vec4(f(vec2(1.0))); }\nfloat f(vec2 v) { return f(v.x); }\nfloat f(float x) { return x; }\n",
    ] {
      compile_shader(source, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
    }
    let recursive = "precision mediump float;\nfloat f(float x) { return x; }\nfloat f(vec2 v) { return f(v); }\nvoid main() { gl_FragColor = vec4(f(vec2(1.0))); }\n";
    compile_shader(recursive, Stage::Fragment, false, caps)
      .expect_err("f(vec2) calls itself");
  }

  #[test]
  fn structs_compare_and_select_by_field() {
    let caps = ShaderCaps::default();
    for source in [
      "precision mediump float;\nstruct S { vec2 m; float f; };\nvoid main() { S a = S(vec2(1.0), 1.0); S b = a; gl_FragColor = vec4(a == b ? 1.0 : 0.0, a != S(vec2(0.0), 1.0) ? 1.0 : 0.0, 0.0, 1.0); }\n",
      "precision mediump float;\nstruct T { int k; bool b; };\nstruct S { mat2 m; float f[2]; T t; };\nS make() { S s; s.m = mat2(1.0); s.f[0] = 1.0; s.f[1] = 2.0; s.t = T(1, true); return s; }\nvoid main() { S a = make(); gl_FragColor = vec4(a == make() ? 1.0 : 0.0); }\n",
      "precision mediump float;\nstruct S { mat2 m; float f; };\nuniform bool c;\nvoid main() { S a = S(mat2(1.0), 1.0); S b = S(mat2(2.0), 2.0); S r = c ? a : b; gl_FragColor = vec4(r.f); }\n",
    ] {
      let essl3 = source.contains("float f[2]");
      let source = if essl3 {
        format!(
          "#version 300 es\n{}",
          source.replace("gl_FragColor", "o").replace(
            "precision mediump float;\n",
            "precision mediump float;\nout vec4 o;\n"
          )
        )
      } else {
        source.to_string()
      };
      let compiled = compile_shader(&source, Stage::Fragment, essl3, caps)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
      if source.contains("==") {
        assert!(compiled.contains("yz_eq_S("), "{compiled}");
      }
    }
  }

  #[test]
  fn a_struct_matrix_field_steps_as_a_statement() {
    let source = "precision mediump float;\nstruct S { mat2 m; float f; };\nvoid main() { S s = S(mat2(1.0), 1.0); s.m++; --s.m; for (int i = 0; i < 2; i++) { ++s.m; } gl_FragColor = vec4(s.m[0], s.m[1]); }\n";
    let compiled =
      compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("+ 1.0"), "{compiled}");
    assert!(compiled.contains("- 1.0"), "{compiled}");
  }

  #[test]
  fn a_matrix_column_swizzle_reads_constants_and_takes_scalars() {
    let caps = ShaderCaps::default();
    for body in [
      "void main() { const mat2 m = mat2(1.0); gl_FragColor = vec4(m[1].x); }",
      "float f(const mat2 m) { return m[0].y; } void main() { gl_FragColor = vec4(f(mat2(u))); }",
      "const mat2 M = mat2(1.0, 2.0, 3.0, 4.0); void main() { gl_FragColor = vec4(M[1].y * u); }",
      "void main() { mat4 m = mat4(u); m[3].xyz *= 2.0; m[1].xy += u; gl_FragColor = m[3] + m[1]; }",
      "void main() { mat2 m = mat2(u); m[0].xy *= mat2(2.0); gl_FragColor = vec4(m[0], 0.0, 1.0); }",
    ] {
      let source =
        format!("precision mediump float;\nuniform float u;\n{body}\n");
      compile_shader(&source, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
  }

  #[test]
  fn a_long_chain_writes_a_swizzle_or_an_element() {
    let chain = (0..18)
      .map(|i| format!("u * {i}.0"))
      .collect::<Vec<_>>()
      .join(" + ");
    for body in [
      format!("vec4 c = vec4(0.0); c.x = {chain}; gl_FragColor = c;"),
      format!("float a[2]; a[0] = {chain}; gl_FragColor = vec4(a[0]);"),
      format!(
        "vec4 c = vec4(0.0); c.yz = vec2({chain}); c.w = {chain}; gl_FragColor = c;"
      ),
    ] {
      let source = format!(
        "precision mediump float;\nuniform float u;\nvoid main() {{ {body} }}\n"
      );
      compile_shader(&source, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
  }

  #[test]
  fn a_matrix_takes_part_of_a_typed_vector_argument() {
    let caps = ShaderCaps::default();
    for body in [
      "vec3 f(float x) { return vec3(x, 2.0, 3.0); } void main() { mat2 m = mat2(f(u), f(4.0)); gl_FragColor = vec4(m[0], m[1]); }",
      "struct S { vec3 v; }; void main() { S s = S(vec3(u, 2.0, 3.0)); mat2 m = mat2(s.v, s.v); gl_FragColor = vec4(m[0], m[1]); }",
      "void main() { vec3 a[2]; a[0] = vec3(u); a[1] = vec3(2.0); mat2 m = mat2(a[0], a[1]); gl_FragColor = vec4(m[0], m[1]); }",
      "void main() { vec3 a = vec3(u); mat2 m = mat2(a * 2.0, a + 1.0); gl_FragColor = vec4(m[0], m[1]); }",
    ] {
      let source =
        format!("precision mediump float;\nuniform float u;\n{body}\n");
      let compiled = compile_shader(&source, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("{body}: {error}"));
      assert!(compiled.contains("yz_mat_ctor_"), "{compiled}");
    }
  }

  #[test]
  fn a_vector_of_a_bool_variable_compiles() {
    let caps = ShaderCaps::default();
    for body in [
      "void main() { bool b = u > 0.5; gl_FragColor = vec4(b); }",
      "void main() { bool b = u > 0.5; ivec2 i = ivec2(b); gl_FragColor = vec4(float(i.x)); }",
      "struct S { bool b; }; void main() { S s = S(u > 0.5); gl_FragColor = vec4(s.b); }",
      "bool f() { return u > 0.5; } void main() { gl_FragColor = vec4(f()); }",
      "void main() { bool a[2]; a[0] = u > 0.5; a[1] = true; gl_FragColor = vec4(a[1]); }",
      "void main() { bool b = u > 0.5; gl_FragColor = vec4(float(int(b))); }",
    ] {
      let source =
        format!("precision mediump float;\nuniform float u;\n{body}\n");
      compile_shader(&source, Stage::Fragment, false, caps)
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
  }

  #[test]
  fn a_logical_operand_may_start_with_a_method_or_an_array_constructor() {
    let caps = ShaderCaps::default();
    for body in [
      "void main() { float a[3]; bool b = a.length() > 2 && u > 0.0; o = b ? vec4(1.0) : vec4(0.0); }",
      "void main() { bool b = float[2](u, 2.0)[0] > 0.5 && u < 0.7; o = b ? vec4(1.0) : vec4(0.0); }",
      "void main() { float a[3]; bool b = u > 0.0 || a.length() > 2; o = b ? vec4(1.0) : vec4(0.0); }",
    ] {
      let source = format!(
        "#version 300 es\nprecision mediump float;\nuniform float u;\nout vec4 o;\n{body}\n"
      );
      compile_shader(&source, Stage::Fragment, true, caps)
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    }
  }

  #[test]
  fn a_desktop_keyword_names_a_variable_or_a_function() {
    let caps = ShaderCaps::default();
    for (source, webgl2) in [
      (
        "precision mediump float;\nvarying vec2 uv;\nfloat layout(float smooth) { return smooth * 2.0; }\nvoid main() { float sample = uv.x; float buffer = uv.y; float uint = 1.0; gl_FragColor = vec4(layout(sample), buffer, uint, 1.0); }\n",
        false,
      ),
      (
        "#version 300 es\nprecision mediump float;\nin vec2 uv;\nout vec4 o;\nvoid main() { float buffer = uv.x; float shared = uv.y; float texture2D = 1.0; o = vec4(buffer, shared, texture2D, 1.0); }\n",
        true,
      ),
    ] {
      let compiled = compile_shader(source, Stage::Fragment, webgl2, caps)
        .unwrap_or_else(|error| panic!("{source}: {error}"));
      assert!(compiled.contains("yz_kw_buffer"), "{compiled}");
    }
    // The program reports a uniform by its name, which is kept.
    let uniform = "precision mediump float;\nuniform float sample;\nvoid main() { gl_FragColor = vec4(sample); }\n";
    assert!(compile_shader(uniform, Stage::Fragment, false, caps).is_err());
  }

  #[test]
  fn a_global_after_main_is_declared_before_its_initializer_runs() {
    let source = "precision mediump float;\nuniform float u;\nfloat g();\nvoid main() { gl_FragColor = vec4(g()); }\nfloat x = u * 2.0;\nfloat y = x + 1.0;\nfloat g() { return y; }\n";
    let compiled =
      compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    let declared = flat.find("float x").expect("x");
    let main = flat.find("void main").expect("main");
    assert!(declared < main, "{compiled}");
    assert!(
      flat.find("x = u * 2.0").expect("x")
        < flat.find("y = x + 1.0").expect("y"),
      "{compiled}"
    );
  }

  #[test]
  fn a_uniform_type_may_carry_the_array_size() {
    let source = "#version 300 es\nprecision mediump float;\nout vec4 o;\nuniform float[4] a, b;\nvoid main() { o = vec4(a[1], b[3], 0.0, 1.0); }\n";
    compile_shader(source, Stage::Fragment, true, ShaderCaps::default())
      .unwrap_or_else(|error| panic!("{error}"));
    let tokens = tokenize(source).expect("tokens");
    let type_at = tokens
      .iter()
      .position(|token| matches!(token, Tok::Ident(word) if word == "float"))
      .and_then(|at| {
        tokens[at + 1..]
          .iter()
          .position(
            |token| matches!(token, Tok::Ident(word) if word == "float"),
          )
          .map(|next| at + 1 + next)
      })
      .expect("uniform type");
    let parsed = parse_declarators(
      &tokens,
      type_at,
      "float",
      TypeKind::Scalar(Scalar::Float),
      &HashMap::new(),
    )
    .expect("declarators");
    let UniformKind::Loose(members) = parsed.kind else {
      panic!("loose uniforms");
    };
    assert_eq!(
      members
        .iter()
        .map(|member| (member.name.as_str(), member.count, member.array))
        .collect::<Vec<_>>(),
      [("a", 4, true), ("b", 4, true)]
    );
    let nested = "#version 300 es\nprecision mediump float;\nout vec4 o;\nuniform float[4] a[2];\nvoid main() { o = vec4(1.0); }\n";
    assert!(
      compile_shader(nested, Stage::Fragment, true, ShaderCaps::default())
        .is_err()
    );
  }

  #[test]
  fn a_for_init_array_list_is_declared_before_the_loop() {
    for body in [
      "float s = 0.0; for (float a[2] = float[2](1.0, 2.0), i = 0.0; i < u; i += 1.0) { s += a[1]; } o = vec4(s);",
      "float s = 0.0; for (float a[2] = float[2](1.0, 2.0), i = 0.0; i < u; i += 1.0) if (i > 0.5) s += a[0]; else s -= a[1]; o = vec4(s);",
    ] {
      let source = format!(
        "#version 300 es\nprecision mediump float;\nuniform float u;\nout vec4 o;\nvoid main() {{ {body} }}\n"
      );
      let compiled =
        compile_shader(&source, Stage::Fragment, true, ShaderCaps::default())
          .unwrap_or_else(|error| panic!("{body}: {error}"));
      let flat = normalize_ws(&compiled);
      assert!(flat.contains("for (; i < u;"), "{compiled}");
    }
  }

  #[test]
  fn a_whole_strided_array_uniform_is_built_from_its_elements() {
    let caps = ShaderCaps::default();
    let argument = "precision mediump float;\nuniform float a[4];\nfloat sum(float x[4]) { return x[0] + x[3]; }\nvoid main() { gl_FragColor = vec4(sum(a) + a[1]); }\n";
    let compiled = compile_shader(argument, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(
      compiled.contains("float[4](a[0].x, a[1].x, a[2].x, a[3].x)"),
      "{compiled}"
    );
    let copy = "#version 300 es\nprecision mediump float;\nout vec4 o;\nuniform vec2 a[3];\nvoid main() { vec2 b[3] = a; o = vec4(b[2], float(a.length()), 1.0); }\n";
    compile_shader(copy, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn scalar_geometry_takes_a_float_uniform() {
    let source = "precision mediump float;\nuniform float u;\nuniform vec3 v;\nvoid main() { gl_FragColor = vec4(dot(u, -u) + normalize(u) + faceforward(u, u, u) + reflect(u, u) + refract(u, u, 0.5), normalize(v).xy, 1.0); }\n";
    let compiled =
      compile_shader(source, Stage::Fragment, false, ShaderCaps::default())
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("yz_dot_scalar(u, -u)"), "{compiled}");
    assert!(compiled.contains("normalize(v)"), "{compiled}");
    assert!(!compiled.contains("yz_normalize_scalar(v)"), "{compiled}");
  }

  #[test]
  fn a_helper_writes_gl_frag_data_with_a_dynamic_index() {
    let caps = ShaderCaps {
      draw_buffers: true,
      ..ShaderCaps::default()
    };
    let source = "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nuniform int k;\nvoid f() { gl_FragData[k] = vec4(1.0); }\nvoid main() { f(); }\n";
    let compiled = compile_shader(source, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let global = compiled
      .find("vec4 yz_frag_data_local[4];")
      .expect("global");
    let main = compiled.find("void main").expect("main");
    assert!(global < main, "{compiled}");
    assert!(
      compiled.contains("yz_frag_data_3 = yz_frag_data_local[3]"),
      "{compiled}"
    );
  }

  #[test]
  fn a_struct_that_one_stage_uses_may_differ_between_stages() {
    let caps = ShaderCaps::default();
    let link = |vertex: &str, fragment: &str| {
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .map(|(vertex, fragment, _)| (vertex.source, fragment.source))
    };
    let vertex = "attribute vec4 p;\nstruct S { vec4 a; };\nvoid main() { S s = S(p); gl_Position = s.a; }\n";
    for fragment in [
      "precision mediump float;\nstruct S { float b; };\nvoid main() { S s = S(1.0); gl_FragColor = vec4(s.b); }\n",
      "precision mediump float;\nfloat S(float x) { return x * 2.0; }\nvoid main() { gl_FragColor = vec4(S(0.5)); }\n",
      "precision mediump float;\nvoid main() { float S = 0.5; gl_FragColor = vec4(S); }\n",
    ] {
      link(vertex, fragment)
        .unwrap_or_else(|error| panic!("{fragment}: {error}"));
    }
    // The shared uniform block stores a vertex uniform's struct, so the
    // fragment stage is written with that struct too.
    let uniform = "attribute vec4 p;\nstruct T { vec4 c; };\nstruct U { T t; float k; };\nuniform U u;\nvoid main() { gl_Position = p + u.t.c * u.k; }\n";
    let (_, fragment) = link(
      uniform,
      "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(normalize_ws(&fragment).contains("struct T"), "{fragment}");
    // A uniform's struct in one stage cannot be another type in the other.
    let clash = "precision mediump float;\nstruct T { float c; };\nvoid main() { T t = T(1.0); gl_FragColor = vec4(t.c); }\n";
    let error = link(uniform, clash).expect_err("two types");
    assert!(error.contains("two types"), "{error}");
  }

  #[test]
  fn arrays_compare_by_element() {
    let caps = ShaderCaps::default();
    for body in [
      "uniform int k; void main() { int a[3]; int b[3]; int c[3]; for (int i = 0; i < 3; ++i) { a[i] = i + k; b[i] = i; c[i] = i + 1; } bool s = (a == b) && (a != c); o = vec4(s ? 1.0 : 0.0); }",
      "struct S { int foo; }; void main() { S a[3]; S b[3]; for (int i = 0; i < 3; ++i) { a[i].foo = i; b[i].foo = i; } o = vec4(a == b ? 1.0 : 0.0); }",
      "uniform float a[3]; uniform float b[3]; void main() { o = vec4(0.0); if (a == b) { o.g = 1.0; } }",
      "uniform mat3 a[3]; uniform mat3 b[3]; void main() { o = vec4(0.0); if (a == b) { o.g = 1.0; } }",
      "uniform float u; void main() { float[2] a = float[2](u, 2.0); o = vec4(float[2](1.0, 2.0) != a ? 1.0 : 0.0); }",
    ] {
      let source = format!(
        "#version 300 es\nprecision mediump float;\nout vec4 o;\n{body}\n"
      );
      let compiled = compile_shader(&source, Stage::Fragment, true, caps)
        .unwrap_or_else(|error| panic!("{body}: {error}"));
      assert!(compiled.contains("yz_aeq_"), "{compiled}");
    }
  }

  #[test]
  fn a_long_chain_that_changes_type_goes_through_typed_temporaries() {
    let caps = ShaderCaps::default();
    let matrices = vec!["m"; 17].join(" * ");
    let vertex = format!(
      "attribute vec4 p;\nuniform mat4 m;\nvoid main() {{ gl_Position = {matrices} * p; }}\n"
    );
    let compiled = compile_shader(&vertex, Stage::Vertex, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    assert!(flat.contains("mat4 yz_arith_0 = m ;"), "{compiled}");
    assert!(
      flat.contains("vec4 yz_arith_17 = yz_arith_16 * p;"),
      "{compiled}"
    );
    let scalars = vec!["u"; 17].join(" * ");
    let fragment = format!(
      "precision mediump float;\nuniform float u;\nvoid main() {{ vec4 c; c = {scalars} * vec4(1.0); gl_FragColor = c; }}\n"
    );
    compile_shader(&fragment, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn a_long_chain_inside_a_call_counts_toward_the_output_depth() {
    let caps = ShaderCaps::default();
    let fragment = |terms: usize| {
      let chain = vec!["u"; terms].join(" + ");
      format!(
        "precision mediump float;\nuniform float u;\nvoid main() {{ gl_FragColor = vec4({chain}); }}\n"
      )
    };
    compile_shader(&fragment(200), Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let error = compile_shader(&fragment(3000), Stage::Fragment, false, caps)
      .expect_err("3000 terms");
    assert!(error.contains("nests more than"), "{error}");
  }

  #[test]
  fn a_struct_in_a_uniform_aligns_to_sixteen_bytes() {
    let caps = ShaderCaps::default();
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nstruct I { float a; };\nstruct S { I i; float x; I j[2]; float y; };\nuniform S u;\nvoid main() { gl_FragColor = vec4(u.i.a, u.x, u.j[1].a, u.y); }\n";
    let (_, linked, _) =
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let module = parse_naga(&linked.source, Stage::Fragment)
      .unwrap_or_else(|error| panic!("{error}"));
    let offsets = |name: &str| {
      module
        .types
        .iter()
        .find_map(|(_, ty)| match &ty.inner {
          naga::TypeInner::Struct { members, span }
            if ty.name.as_deref() == Some(name) =>
          {
            Some((
              members
                .iter()
                .map(|member| member.offset)
                .collect::<Vec<_>>(),
              *span,
            ))
          }
          _ => None,
        })
        .unwrap_or_else(|| panic!("{name}"))
    };
    assert_eq!(offsets("I"), (vec![0], 16));
    assert_eq!(offsets("S"), (vec![0, 16, 32, 64], 80));
    let block = "#version 300 es\nprecision mediump float;\nstruct I { float a; };\nlayout(std140) uniform B { I i; float x; };\nout vec4 o;\nvoid main() { o = vec4(i.a, x, 0.0, 1.0); }\n";
    let vertex3 =
      "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    link_sources(vertex3, block, true, caps, caps, &HashMap::new())
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn an_array_of_a_relaid_struct_takes_its_new_size_as_stride() {
    let caps = ShaderCaps::default();
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nstruct I { float a; };\nstruct B { I i; float k; };\nuniform B bs[2];\nvoid main() { gl_FragColor = vec4(bs[1].i.a, bs[1].k, 0.0, 1.0); }\n";
    let (_, linked, _) =
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let module = parse_naga(&linked.source, Stage::Fragment)
      .unwrap_or_else(|error| panic!("{error}"));
    let block = module
      .global_variables
      .iter()
      .find(|(_, global)| global.space == naga::AddressSpace::Uniform)
      .map(|(_, global)| global.ty)
      .expect("default uniforms");
    let naga::TypeInner::Struct { members, .. } = &module.types[block].inner
    else {
      panic!("block");
    };
    let naga::TypeInner::Array { base, stride, .. } =
      module.types[members[0].ty].inner
    else {
      panic!("bs");
    };
    assert_eq!(stride, 32);
    let naga::TypeInner::Struct { span, .. } = module.types[base].inner else {
      panic!("B");
    };
    assert_eq!(span, 32);
  }

  #[test]
  fn a_sampler_of_a_nested_struct_is_a_uniform_sampler() {
    let caps = ShaderCaps::default();
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nstruct A { sampler2D t; float k; };\nstruct B { A a; A list[2]; };\nuniform B b;\nuniform B bs[2];\nvec4 one(A x) { return texture2D(x.t, vec2(0.5)) * x.k; }\nvec4 all(B x) { return texture2D(x.list[1].t, vec2(0.5)) + one(x.a); }\nvoid main() { gl_FragColor = texture2D(b.a.t, vec2(0.5)) + texture2D(bs[1].list[0].t, vec2(0.5)) + one(b.list[1]) + one(bs[0].a) + all(bs[1]); }\n";
    let (_, _, plan) =
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let names: Vec<&str> = plan
      .samplers
      .iter()
      .map(|sampler| sampler.name.as_str())
      .collect();
    for name in [
      "b.a.t",
      "b.list[0].t",
      "b.list[1].t",
      "bs[0].a.t",
      "bs[1].list[1].t",
    ] {
      assert!(names.contains(&name), "{name} in {names:?}");
    }
  }

  #[test]
  fn an_array_field_is_built_read_and_assigned_by_element() {
    let caps = ShaderCaps::default();
    let vertex =
      "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nstruct I { float k; };\nstruct S { float a[2]; I list[2]; mat2 m; };\nuniform S u;\nout vec4 o;\nfloat second(float x[2]) { return x[1]; }\nvoid main() {\n  S s = S(float[2](0.0, 1.0), I[2](I(0.0), I(1.0)), mat2(1.0));\n  float v[2] = s.a;\n  s.a = v;\n  s.list = I[2](I(1.0), I(0.0));\n  bool same = s.a == float[2](0.0, 1.0) && u.a != v;\n  o = vec4(second(s.a), s.list[0].k, s.m[0][0], same ? 1.0 : 0.0);\n}\n";
    let (_, linked, _) =
      link_sources(vertex, fragment, true, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&linked.source);
    assert!(flat.contains("yz_make_S("), "{}", linked.source);
    assert!(flat.contains("yz_get_S_a(s)"), "{}", linked.source);
    assert!(flat.contains("yz_set_S_list(s,"), "{}", linked.source);
    // The uniform stores each float in a `vec4` slot.
    assert!(flat.contains("yz_slots_S_a(u.a)"), "{}", linked.source);
  }

  #[test]
  fn a_struct_uniform_holds_a_narrow_array_in_vec4_slots() {
    let caps = ShaderCaps::default();
    let vertex = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fragment = "precision mediump float;\nstruct S { float a[2]; vec2 b[2]; bool c[2]; };\nuniform S u;\nvoid main() { gl_FragColor = vec4(u.a[1], u.b[1].y, u.c[1] ? 1.0 : 0.0, 1.0); }\n";
    let (_, linked, _) =
      link_sources(vertex, fragment, false, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&linked.source);
    assert!(
      flat.contains("struct yz_std_S { vec4 a[2]; vec4 b[2]; ivec4 c[2]; }"),
      "{}",
      linked.source
    );
    assert!(flat.contains("u.a[1].x"), "{}", linked.source);
    assert!(flat.contains("u.b[1].xy.y"), "{}", linked.source);
    assert!(flat.contains("(u.c[1].x != 0)"), "{}", linked.source);
  }

  #[test]
  fn a_void_function_resolves_its_parameters() {
    let caps = ShaderCaps::default();
    let fragment = "precision mediump float;\nstruct S { mat2 m; };\nvoid h(S x, inout vec2 v) { mat2 t = x.m; v = t[0]; }\nvoid main() { S s = S(mat2(1.0)); vec2 v; h(s, v); gl_FragColor = vec4(v, 0.0, 1.0); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("yz_unpack_mat2(x.m)"), "{compiled}");
  }

  #[test]
  fn a_stored_field_passed_out_goes_through_a_wrapper() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nstruct S { mat2 m; float a[2]; };\nout vec4 o;\nfloat f(float k, out mat2 x, inout float y[2]) { x = mat2(k); y[1] = k; return k; }\nvoid main() { S s; float r = 2.0 * f(1.0, s.m, s.a); o = vec4(s.m[0][0], s.a[1], r, 1.0); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    assert!(
      flat.contains("float yz_out_0(float yz_a0, inout S yz_v1)"),
      "{compiled}"
    );
    assert!(flat.contains("yz_set_S_a(yz_v1, yz_t2);"), "{compiled}");
    assert!(flat.contains("2.0 * yz_out_0(1.0, s)"), "{compiled}");
  }

  #[test]
  fn a_struct_varying_becomes_one_varying_per_field() {
    let vertex = "#version 300 es\nin vec4 p;\nstruct S { mat2 m; float a[2]; };\nout S v;\nout vec4 w;\nvoid main() { v = S(mat2(1.0), float[2](0.0, 1.0)); w = p; gl_Position = p; }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nstruct S { mat2 m; float a[2]; };\nin S v;\nin vec4 w;\nout vec4 o;\nvoid main() { S s = v; o = vec4(s.m[0][0], v.a[1], w.x, 1.0); }\n";
    let caps = ShaderCaps::default();
    let (vs, fs, _) =
      link_sources(vertex, fragment, true, caps, caps, &HashMap::new())
        .unwrap_or_else(|error| panic!("{error}"));
    let names = |vars: &[IoVar]| {
      let mut names: Vec<_> = vars
        .iter()
        .map(|var| (var.name.clone(), var.location))
        .collect();
      names.sort();
      names
    };
    let outputs = names(&vs.outputs);
    let inputs = names(&fs.inputs);
    assert!(
      outputs.iter().any(|(name, _)| name == "yz_v_a"),
      "{outputs:?}"
    );
    assert_eq!(outputs, inputs);
    let mut locations: Vec<_> =
      vs.outputs.iter().map(|var| var.location).collect();
    locations.sort();
    locations.dedup();
    assert_eq!(locations.len(), vs.outputs.len(), "{outputs:?}");
  }

  #[test]
  fn essl1_rejects_an_array_type() {
    let caps = ShaderCaps::default();
    for body in [
      "void main() { float[4] a; gl_FragColor = vec4(a[0]); }",
      "float[2] f() { float a[2]; return a; } void main() { gl_FragColor = vec4(f()[0]); }",
      "void main() { gl_FragColor = vec4(float[2](1.0, 2.0)[0]); }",
      "struct S { float x; }; void main() { S[2] s; gl_FragColor = vec4(s[0].x); }",
    ] {
      let source = format!("precision mediump float;\n{body}\n");
      let error =
        compile_shader(&source, Stage::Fragment, false, caps).expect_err(body);
      assert!(error.contains("GLSL ES 3.00"), "{body}: {error}");
    }
    let plain = "precision mediump float;\nvoid main() { float a[4]; a[1] = 1.0; gl_FragColor = vec4(a[1]); }\n";
    compile_shader(plain, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn a_scalar_geometry_call_in_a_constant_is_inlined() {
    let caps = ShaderCaps::default();
    let fragment = "precision mediump float;\nconst float d = dot(2.0, 3.0);\nconst float n = normalize(-2.0), f = faceforward(1.0, 1.0, -1.0);\nconst float r = reflect(1.0, 1.0), t = refract(1.0, 1.0, 0.5);\nfloat g(const float x) { return dot(x, x); }\nvoid main() { const float l = dot(1.0, 1.0); gl_FragColor = vec4(d, n + f + r + t, g(l), 1.0); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("((2.0) * (3.0))"), "{compiled}");
    assert!(compiled.contains("yz_dot_scalar(x"), "{compiled}");
    assert!(compiled.contains("((1.0) * (1.0))"), "{compiled}");
  }

  #[test]
  fn a_constant_choice_becomes_a_mix() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nconst bool c = 2.0 > 1.0;\nconst float x = c ? 1.0 : 0.0, y = 2.0;\nconst vec2 v = (c ? vec2(1.0) : !c ? vec2(0.5) : vec2(0.0));\nconst bvec2 b = c ? bvec2(true, false) : bvec2(false);\nconst mat2 m = c ? mat2(1.0) : mat2(0.0);\nconst int i = c ? 1 : 0;\nout vec4 o;\nvoid main() { const float l = c ? 0.5 : 0.25; o = vec4(x + y + l, v + m[0], float(b.x) + float(i)); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("mix((0.0), (1.0), (c))"), "{compiled}");
    assert!(compiled.contains("(mat2(1.0)) * float(c)"), "{compiled}");
    assert!(!compiled.contains('?'), "{compiled}");
  }

  #[test]
  fn a_suffixed_literal_is_one_operand_of_a_logical_operator() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nuniform uint u;\nout vec4 o;\nvoid main() { bool a = u == 5u && true; bool b = false || u == 0x5U; o = vec4(a && b ? 1.0 : 0.0); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    assert!(compiled.contains("== 5u"), "{compiled}");
    assert!(compiled.contains("== 0x5U"), "{compiled}");
  }

  #[test]
  fn a_logical_operator_in_a_constant_is_all_or_any() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nconst bool t = true;\nconst bool a = t && !false || false;\nbool g = 1.0 > 0.0 && (t || a);\nfloat h = t && a ? 1.0 : 0.0;\nout vec4 o;\nvoid main() { const bool l = a && t; o = vec4(g && l ? h : 0.0); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    assert!(
      flat.contains("const bool a = any(bvec2(all(bvec2(t ,"),
      "{compiled}"
    );
    assert!(flat.contains("bool g = all(bvec2("), "{compiled}");
    assert!(flat.contains("float h = mix("), "{compiled}");
    let es1 = "precision mediump float;\nconst bool t = true;\nconst bool a = t && !false;\nvoid main() { gl_FragColor = vec4(a ? 1.0 : 0.0); }\n";
    compile_shader(es1, Stage::Fragment, false, caps)
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn a_constant_index_into_a_constant_is_a_swizzle() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nconst vec3 w = vec3(1.0, 2.0, 3.0);\nconst mat2x3 m = mat2x3(1.0, 2.0, 3.0, 4.0, 5.0, 6.0);\nconst float y = w[1];\nconst vec3 c = m[1];\nconst float e = m[1][2] + w[2];\nout vec4 o;\nvoid main() { o = vec4(y, c.x, e, w[0]); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    assert!(flat.contains("const float y = w.y;"), "{compiled}");
    assert!(flat.contains("(m * vec2(0.0, 1.0))"), "{compiled}");
    assert!(flat.contains("(m * vec2(0.0, 1.0)).z + w.z"), "{compiled}");
  }

  #[test]
  fn a_constant_array_is_built_with_an_array_constructor() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nconst float a[2] = float[2](1.0, 2.0);\nconst float[2] b = float[](3.0, 4.0);\nout vec4 o;\nvoid main() { o = vec4(a[1], b[0], 0.0, 1.0); }\n";
    compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let sequence = "#version 300 es\nprecision mediump float;\nconst float a = (1.0, 2.0);\nout vec4 o;\nvoid main() { o = vec4(a); }\n";
    let error = compile_shader(sequence, Stage::Fragment, true, caps)
      .expect_err("sequence");
    assert!(error.contains("sequence operator"), "{error}");
  }

  #[test]
  fn a_boolean_converted_to_int_in_a_constant_goes_through_float() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nconst bool c = true;\nconst int a = int(c), b = int(false) + int(1.0 > 0.0);\nconst int n = int(2.5);\nout vec4 o;\nvoid main() { o = vec4(float(a + b + n)); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    assert!(flat.contains("int(float(c))"), "{compiled}");
    assert!(flat.contains("int(float(1.0 > 0.0))"), "{compiled}");
    assert!(flat.contains("int(2.5)"), "{compiled}");
  }

  #[test]
  fn a_struct_varying_needs_the_same_struct_in_both_stages() {
    let caps = ShaderCaps::default();
    let vertex = "#version 300 es\nin vec4 p;\nstruct S { float a; };\nout S v;\nvoid main() { v.a = 1.0; gl_Position = p; }\n";
    let other = "#version 300 es\nprecision mediump float;\nstruct S { float b; };\nin S v;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let error = link_sources(vertex, other, true, caps, caps, &HashMap::new())
      .expect_err("mismatch");
    assert!(error.contains("declared with two types"), "{error}");
    let same = "#version 300 es\nprecision mediump float;\nstruct S { float a; };\nin S v;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    link_sources(vertex, same, true, caps, caps, &HashMap::new())
      .unwrap_or_else(|error| panic!("{error}"));
  }

  #[test]
  fn a_whole_narrow_array_field_reads_its_path_once() {
    let caps = ShaderCaps::default();
    let fragment = "#version 300 es\nprecision mediump float;\nstruct S { float a[2]; bool b[2]; };\nuniform S u[2];\nout vec4 o;\nint i = 0;\nint next() { i++; return i - 1; }\nvoid main() { float v[2] = u[next()].a; bool w[2] = u[1].b; o = vec4(v[0], float(i), w[1] ? 1.0 : 0.0, 1.0); }\n";
    let compiled = compile_shader(fragment, Stage::Fragment, true, caps)
      .unwrap_or_else(|error| panic!("{error}"));
    let flat = normalize_ws(&compiled);
    assert!(flat.contains("yz_slots_S_a(u[next()].a)"), "{compiled}");
    assert!(flat.matches("next()").count() == 1 + 1, "{compiled}");
    assert!(
      flat.contains("bool[2]((s[0].x != 0), (s[1].x != 0))"),
      "{compiled}"
    );
  }
}

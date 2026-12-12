//! GLSL ES 1.00 and 3.00 rewritten to desktop GLSL 450 for naga.
//!
//! naga's GLSL frontend accepts `#version 440`, `450`, and `460` only.
//! WebGL shaders are rewritten: version, `attribute` / `varying`,
//! `gl_FragColor`, combined samplers, loose uniforms, and clip Z.

use std::collections::{HashMap, HashSet};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
  Float,
  Int,
  Uint,
  Bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SamplerKind {
  D2,
  Cube,
  D3,
  D2Array,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
  Scalar(Scalar),
  Vector { scalar: Scalar, size: u8 },
  Matrix { columns: u8, rows: u8 },
  Sampler(SamplerKind),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
  pub name: String,
  pub type_name: String,
  pub ty: TypeKind,
  pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamplerUniform {
  pub name: String,
  pub kind: SamplerKind,
  pub texture_binding: u32,
  pub sampler_binding: u32,
  pub vertex: bool,
  pub fragment: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockUniform {
  pub name: String,
  pub wgpu_binding: u32,
  pub default_gl_binding: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
  pub members: Vec<Member>,
  pub samplers: Vec<SamplerUniform>,
  pub blocks: Vec<BlockUniform>,
  pub default_binding: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IoVar {
  pub name: String,
  pub location: u32,
  pub type_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewritten {
  pub source: String,
  pub inputs: Vec<IoVar>,
  pub outputs: Vec<IoVar>,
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
  samplers: Vec<(String, SamplerKind)>,
  blocks: Vec<(String, u32)>,
}

/// Extensions a shader may enable. WebGL 2 turns all three on at creation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShaderCaps {
  pub derivatives: bool,
  pub texture_lod: bool,
  pub frag_depth: bool,
}

pub struct RewriteInput<'a> {
  pub source: &'a str,
  pub stage: Stage,
  pub webgl2: bool,
  pub caps: ShaderCaps,
  pub plan: &'a Plan,
  pub attrib_locations: &'a HashMap<String, u32>,
  pub varying_locations: &'a HashMap<String, u32>,
}

#[derive(Clone, Copy, Debug)]
struct Language {
  essl3: bool,
  derivatives: bool,
  texture_lod: bool,
  frag_depth: bool,
}

/// Merges uniform declarations from a vertex and fragment shader.
pub fn prepare(
  vertex: &str,
  fragment: &str,
  _webgl2: bool,
) -> Result<Plan, String> {
  let vs = extract(vertex)?;
  let fs = extract(fragment)?;
  let mut members = vs.members;
  for member in fs.members {
    if let Some(existing) = members.iter().find(|item| item.name == member.name)
    {
      if existing.ty != member.ty || existing.count != member.count {
        return Err(format!(
          "uniform {} is declared with two types",
          member.name
        ));
      }
    } else {
      members.push(member);
    }
  }
  let mut samplers = Vec::new();
  for (name, kind) in vs.samplers {
    note_sampler(&mut samplers, name, kind, true)?;
  }
  for (name, kind) in fs.samplers {
    note_sampler(&mut samplers, name, kind, false)?;
  }
  let mut blocks = Vec::new();
  for (name, binding) in vs.blocks.into_iter().chain(fs.blocks) {
    if !blocks.iter().any(|(existing, _)| existing == &name) {
      blocks.push((name, binding));
    }
  }
  let mut next = 0u32;
  let default_binding = if members.is_empty() {
    None
  } else {
    let binding = next;
    next += 1;
    Some(binding)
  };
  let samplers = samplers
    .into_iter()
    .map(|(name, kind, vertex, fragment)| {
      let texture_binding = next;
      next += 1;
      let sampler_binding = next;
      next += 1;
      SamplerUniform {
        name,
        kind,
        texture_binding,
        sampler_binding,
        vertex,
        fragment,
      }
    })
    .collect();
  let blocks = blocks
    .into_iter()
    .map(|(name, default_gl_binding)| {
      let wgpu_binding = next;
      next += 1;
      BlockUniform {
        name,
        wgpu_binding,
        default_gl_binding,
      }
    })
    .collect();
  Ok(Plan {
    members,
    samplers,
    blocks,
    default_binding,
  })
}

fn note_sampler(
  listed: &mut Vec<(String, SamplerKind, bool, bool)>,
  name: String,
  kind: SamplerKind,
  vertex: bool,
) -> Result<(), String> {
  if let Some(existing) = listed.iter_mut().find(|item| item.0 == name) {
    if existing.1 != kind {
      return Err(format!("sampler {name} is declared with two types"));
    }
    if vertex {
      existing.2 = true;
    } else {
      existing.3 = true;
    }
    return Ok(());
  }
  listed.push((name, kind, vertex, !vertex));
  Ok(())
}

pub fn rewrite(input: RewriteInput<'_>) -> Result<Rewritten, String> {
  let language = shader_language(input.source, input.caps, input.webgl2)?;
  let extracted = extract(input.source)?;
  let (lowered, frag_color) =
    lower_syntax(extracted.tokens, input.stage, language, input.plan)?;
  let (mut tokens, inputs, outputs) = insert_locations(
    &lowered,
    input.stage,
    input.attrib_locations,
    input.varying_locations,
  )?;
  if input.stage == Stage::Vertex {
    inject_clip_z(&mut tokens);
  }
  inject_block_layouts(&mut tokens, input.plan)?;
  let mut source = String::from("#version 450\n");
  if input.stage == Stage::Fragment && frag_color {
    source.push_str("layout(location = 0) out vec4 yz_frag_color;\n");
  }
  if input.plan.default_binding.is_some() && !extracted.members.is_empty() {
    source.push_str(&emit_default_block(input.plan));
  }
  for (name, _) in &extracted.samplers {
    let Some(sampler) =
      input.plan.samplers.iter().find(|item| &item.name == name)
    else {
      return Err(format!("sampler {name} is missing from the link plan"));
    };
    source.push_str(&emit_sampler(sampler));
  }
  source.push_str(&emit_tokens(&tokens));
  Ok(Rewritten {
    source,
    inputs,
    outputs,
  })
}

/// Rewrites one shader and parses it. Used by `compileShader`.
pub fn compile_shader(
  source: &str,
  stage: Stage,
  webgl2: bool,
  caps: ShaderCaps,
) -> Result<String, String> {
  let (vertex, fragment) = match stage {
    Stage::Vertex => (source, ""),
    Stage::Fragment => ("", source),
  };
  let plan = prepare(vertex, fragment, webgl2)?;
  let rewritten = rewrite(RewriteInput {
    source,
    stage,
    webgl2,
    caps,
    plan: &plan,
    attrib_locations: &HashMap::new(),
    varying_locations: &HashMap::new(),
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
  let plan = prepare(vertex, fragment, webgl2)?;
  let vs = rewrite(RewriteInput {
    source: vertex,
    stage: Stage::Vertex,
    webgl2,
    caps: vertex_caps,
    plan: &plan,
    attrib_locations,
    varying_locations: &HashMap::new(),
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
    plan: &plan,
    attrib_locations,
    varying_locations: &varyings,
  })?;
  for input in &fs.inputs {
    if !varyings.contains_key(&input.name) {
      return Err(format!(
        "fragment input {} has no matching vertex output",
        input.name
      ));
    }
  }
  parse_naga(&vs.source, Stage::Vertex)?;
  parse_naga(&fs.source, Stage::Fragment)?;
  Ok((vs, fs, plan))
}

pub fn parse_naga(source: &str, stage: Stage) -> Result<naga::Module, String> {
  let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
    let mut frontend = naga::front::glsl::Frontend::default();
    let options = naga::front::glsl::Options {
      stage: stage.naga(),
      defines: Default::default(),
    };
    frontend.parse(&options, source)
  }));
  let module = match parsed {
    Ok(Ok(module)) => module,
    Ok(Err(errors)) => return Err(errors.to_string()),
    Err(_) => return Err("the shader compiler panicked".to_string()),
  };
  let mut validator = naga::valid::Validator::new(
    naga::valid::ValidationFlags::all(),
    naga::valid::Capabilities::default(),
  );
  validator
    .validate(&module)
    .map_err(|error| error.to_string())?;
  Ok(module)
}

pub fn type_enum(type_name: &str) -> Option<u32> {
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
    "sampler2D" => 0x8B5E,
    "sampler3D" => 0x8B5F,
    "samplerCube" => 0x8B60,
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
    "sampler2DArray" => 0x8DC1,
    _ => return None,
  })
}

fn emit_default_block(plan: &Plan) -> String {
  let binding = plan.default_binding.unwrap_or(0);
  let mut body = format!(
    "layout(std140, set = 0, binding = {binding}) uniform yz_default_uniforms {{\n"
  );
  for member in &plan.members {
    if member.count > 1 {
      body.push_str(&format!(
        "  {} {}[{}];\n",
        member.type_name, member.name, member.count
      ));
    } else {
      body.push_str(&format!("  {} {};\n", member.type_name, member.name));
    }
  }
  body.push_str("};\n");
  body
}

fn emit_sampler(sampler: &SamplerUniform) -> String {
  let image = match sampler.kind {
    SamplerKind::D2 => "texture2D",
    SamplerKind::Cube => "textureCube",
    SamplerKind::D3 => "texture3D",
    SamplerKind::D2Array => "texture2DArray",
  };
  let ctor = match sampler.kind {
    SamplerKind::D2 => "sampler2D",
    SamplerKind::Cube => "samplerCube",
    SamplerKind::D3 => "sampler3D",
    SamplerKind::D2Array => "sampler2DArray",
  };
  let _ = ctor;
  format!(
    "layout(set = 0, binding = {tex}) uniform {image} {name}_yz_tex;\nlayout(set = 0, binding = {samp}) uniform sampler {name}_yz_samp;\n",
    tex = sampler.texture_binding,
    samp = sampler.sampler_binding,
    name = sampler.name,
  )
}

fn sampler_ctor(kind: SamplerKind) -> &'static str {
  match kind {
    SamplerKind::D2 => "sampler2D",
    SamplerKind::Cube => "samplerCube",
    SamplerKind::D3 => "sampler3D",
    SamplerKind::D2Array => "sampler2DArray",
  }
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
    _ => return None,
  })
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
    "sampler2D" => TypeKind::Sampler(SamplerKind::D2),
    "samplerCube" => TypeKind::Sampler(SamplerKind::Cube),
    "sampler3D" => TypeKind::Sampler(SamplerKind::D3),
    "sampler2DArray" => TypeKind::Sampler(SamplerKind::D2Array),
    _ => return None,
  })
}

fn extract(source: &str) -> Result<Extracted, String> {
  let tokens = strip(tokenize(source)?)?;
  let mut out = Vec::new();
  let mut members = Vec::new();
  let mut samplers = Vec::new();
  let mut blocks = Vec::new();
  let mut i = 0;
  let mut depth = 0i32;
  while i < tokens.len() {
    if depth == 0 && matches!(&tokens[i], Tok::Ident(name) if name == "uniform")
    {
      let binding = layout_binding_at_end(&out);
      let parsed = parse_uniform(&tokens, i)?;
      match parsed.kind {
        UniformKind::Loose(decls) => {
          if let Some(start) = layout_start_at_end(&out) {
            out.truncate(start);
          }
          for decl in decls {
            match decl.ty {
              TypeKind::Sampler(kind) => samplers.push((decl.name, kind)),
              _ => members.push(decl),
            }
          }
          i = parsed.next;
          continue;
        }
        UniformKind::Block { name } => {
          blocks.push((name, binding.unwrap_or(0)));
          out.extend(tokens[i..parsed.next].iter().cloned());
          i = parsed.next;
          continue;
        }
      }
    }
    match &tokens[i] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => {
        depth -= 1;
        if depth < 0 {
          return Err("unbalanced '}'".to_string());
        }
      }
      _ => {}
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  if depth != 0 {
    return Err("unbalanced '{'".to_string());
  }
  Ok(Extracted {
    tokens: out,
    members,
    samplers,
    blocks,
  })
}

struct ParsedUniform {
  kind: UniformKind,
  next: usize,
}

enum UniformKind {
  Loose(Vec<Member>),
  Block { name: String },
}

fn parse_uniform(
  tokens: &[Tok],
  uniform_at: usize,
) -> Result<ParsedUniform, String> {
  let type_at = next_significant(tokens, uniform_at + 1)
    .ok_or_else(|| "expected a type after uniform".to_string())?;
  let Tok::Ident(type_name) = &tokens[type_at] else {
    return Err("expected a name after uniform".to_string());
  };
  if let Some(ty) = classify_type(type_name) {
    let mut decls = Vec::new();
    let mut cursor = type_at + 1;
    loop {
      let name_at = next_significant(tokens, cursor)
        .ok_or_else(|| "expected a uniform name".to_string())?;
      let Tok::Ident(name) = &tokens[name_at] else {
        return Err("expected a uniform name".to_string());
      };
      let name = name.clone();
      cursor = name_at + 1;
      let mut count = 1u32;
      if let Some(bracket) = next_significant(tokens, cursor)
        && matches!(tokens[bracket], Tok::Sym('['))
      {
        let number = next_significant(tokens, bracket + 1)
          .ok_or_else(|| "expected an array length".to_string())?;
        let Tok::Num(text) = &tokens[number] else {
          return Err("uniform array length must be an integer".to_string());
        };
        if text.contains('.') || text.contains('e') || text.contains('E') {
          return Err("uniform array length must be an integer".to_string());
        }
        count = text
          .parse::<u32>()
          .map_err(|_| "uniform array length is out of range".to_string())?;
        if count == 0 {
          return Err("uniform array length must be positive".to_string());
        }
        let close = next_significant(tokens, number + 1)
          .ok_or_else(|| "expected ']'".to_string())?;
        if !matches!(tokens[close], Tok::Sym(']')) {
          return Err("expected ']'".to_string());
        }
        cursor = close + 1;
      }
      decls.push(Member {
        name,
        type_name: type_name.clone(),
        ty,
        count,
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
  let name = type_name.clone();
  let open = next_significant(tokens, type_at + 1)
    .ok_or_else(|| "expected '{' in a uniform block".to_string())?;
  if !matches!(tokens[open], Tok::Sym('{')) {
    return Err(format!("unsupported uniform type {name}"));
  }
  let mut depth = 1i32;
  let mut cursor = open + 1;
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
  if let Some(instance) = next_significant(tokens, cursor)
    && matches!(tokens[instance], Tok::Ident(_))
  {
    cursor = instance + 1;
  }
  let end = next_significant(tokens, cursor)
    .ok_or_else(|| "expected ';' after a uniform block".to_string())?;
  if !matches!(tokens[end], Tok::Sym(';')) {
    return Err("expected ';' after a uniform block".to_string());
  }
  Ok(ParsedUniform {
    kind: UniformKind::Block { name },
    next: end + 1,
  })
}

fn lower_syntax(
  tokens: Vec<Tok>,
  stage: Stage,
  language: Language,
  plan: &Plan,
) -> Result<(Vec<Tok>, bool), String> {
  let mut out = Vec::new();
  let mut frag_color = false;
  let mut i = 0;
  while i < tokens.len() {
    let Tok::Ident(name) = &tokens[i] else {
      out.push(tokens[i].clone());
      i += 1;
      continue;
    };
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
      out.push(Tok::Ident("in".to_string()));
      i += 1;
      continue;
    }
    if name == "varying" {
      let keyword = if stage == Stage::Vertex { "out" } else { "in" };
      out.push(Tok::Ident(keyword.to_string()));
      i += 1;
      continue;
    }
    if name == "gl_FragColor" {
      frag_color = true;
      out.push(Tok::Ident("yz_frag_color".to_string()));
      i += 1;
      continue;
    }
    if name == "gl_FragData"
      && let Some(close) = frag_data_zero(&tokens, i)
    {
      frag_color = true;
      out.push(Tok::Ident("yz_frag_color".to_string()));
      i = close + 1;
      continue;
    }
    if name == "gl_VertexID" {
      out.push(Tok::Ident("gl_VertexIndex".to_string()));
      i += 1;
      continue;
    }
    if name == "gl_InstanceID" {
      out.push(Tok::Ident("gl_InstanceIndex".to_string()));
      i += 1;
      continue;
    }
    if let Some(kind) = texture_kind(name)
      && next_significant(&tokens, i + 1)
        .is_some_and(|at| matches!(tokens[at], Tok::Sym('(')))
    {
      let function = allowed_texture(name, kind, stage, language)?;
      let end = call_end(&tokens, i)?;
      out.extend(rewrite_call(&tokens[i..end], plan, function)?);
      i = end;
      continue;
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  Ok((out, frag_color))
}

/// `gl_FragData[0]` is the ES 1.00 draw buffer 0. Other indices stay
/// untouched so a later compile reports them.
fn frag_data_zero(tokens: &[Tok], index: usize) -> Option<usize> {
  let open = next_significant(tokens, index + 1)?;
  if !matches!(tokens[open], Tok::Sym('[')) {
    return None;
  }
  let number = next_significant(tokens, open + 1)?;
  let Tok::Num(text) = &tokens[number] else {
    return None;
  };
  if text != "0" {
    return None;
  }
  let close = next_significant(tokens, number + 1)?;
  if !matches!(tokens[close], Tok::Sym(']')) {
    return None;
  }
  Some(close)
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
  if let Some(sampler) = sole_sampler(arg, plan) {
    rewritten.push(Tok::Ident(sampler_ctor(sampler.kind).to_string()));
    rewritten.push(Tok::Sym('('));
    rewritten.push(Tok::Ident(format!("{}_yz_tex", sampler.name)));
    rewritten.push(Tok::Sym(','));
    rewritten.push(Tok::Space(" ".to_string()));
    rewritten.push(Tok::Ident(format!("{}_yz_samp", sampler.name)));
    rewritten.push(Tok::Sym(')'));
  } else {
    rewritten.extend(arg.iter().cloned());
  }
  rewritten.extend(call[arg_end..].iter().cloned());
  Ok(rewritten)
}

fn sole_sampler<'a>(arg: &[Tok], plan: &'a Plan) -> Option<&'a SamplerUniform> {
  let mut found = None;
  for token in arg {
    if matches!(token, Tok::Space(_)) {
      continue;
    }
    if found.is_some() {
      return None;
    }
    let Tok::Ident(name) = token else {
      return None;
    };
    found = Some(name);
  }
  let name = found?;
  plan.samplers.iter().find(|sampler| sampler.name == *name)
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

type LocatedShaders = Result<(Vec<Tok>, Vec<IoVar>, Vec<IoVar>), String>;

fn insert_locations(
  tokens: &[Tok],
  stage: Stage,
  attrib_locations: &HashMap<String, u32>,
  varying_locations: &HashMap<String, u32>,
) -> LocatedShaders {
  let mut inserts: HashMap<usize, u32> = HashMap::new();
  let mut inputs = Vec::new();
  let mut outputs = Vec::new();
  let mut used: HashSet<u32> = HashSet::new();
  let mut depth = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(name) if depth == 0 && (name == "in" || name == "out") => {
        let start = qualifier_start(tokens, i);
        let explicit = if start > 0 {
          explicit_location(tokens, start)
        } else {
          None
        };
        let type_at = next_significant(tokens, i + 1)
          .ok_or_else(|| "expected a type".to_string())?;
        let Tok::Ident(type_name) = &tokens[type_at] else {
          return Err("expected a type".to_string());
        };
        if classify_type(type_name).is_none() && type_name != "void" {
          i += 1;
          continue;
        }
        let type_name = type_name.clone();
        let mut cursor = type_at + 1;
        let mut ordinal = 0u32;
        let mut first_location = None;
        let base = if let Some(location) = explicit {
          if !used.insert(location) {
            return Err(format!("location {location} is used twice"));
          }
          Some(location)
        } else {
          None
        };
        while let Some(name_at) = next_significant(tokens, cursor) {
          let Tok::Ident(var_name) = &tokens[name_at] else {
            break;
          };
          if var_name == "main" {
            break;
          }
          let var_name = var_name.clone();
          cursor = name_at + 1;
          if let Some(bracket) = next_significant(tokens, cursor)
            && matches!(tokens[bracket], Tok::Sym('['))
          {
            let close = next_significant(tokens, bracket + 1);
            if let Some(close) = close {
              let after = next_significant(tokens, close + 1);
              if matches!(after, Some(at) if matches!(tokens[at], Tok::Sym(']')))
              {
                cursor = after.unwrap() + 1;
              }
            }
          }
          let preferred = if name == "in" && stage == Stage::Vertex {
            attrib_locations.get(&var_name).copied()
          } else if (name == "out" && stage == Stage::Vertex)
            || (name == "in" && stage == Stage::Fragment)
          {
            varying_locations.get(&var_name).copied()
          } else {
            None
          };
          let location = if let Some(base) = base {
            let location = base + ordinal;
            if ordinal > 0 && !used.insert(location) {
              return Err(format!("location {location} is used twice"));
            }
            location
          } else if let Some(location) = preferred {
            if !used.insert(location) {
              return Err(format!("location {location} is used twice"));
            }
            location
          } else {
            allocate_location(&mut used)
          };
          let var = IoVar {
            name: var_name,
            location,
            type_name: type_name.clone(),
          };
          if first_location.is_none() {
            first_location = Some(location);
          }
          if name == "in" {
            inputs.push(var);
          } else {
            outputs.push(var);
          }
          ordinal += 1;
          let Some(sep) = next_significant(tokens, cursor) else {
            break;
          };
          match &tokens[sep] {
            Tok::Sym(',') => cursor = sep + 1,
            _ => break,
          }
        }
        if explicit.is_none()
          && let Some(location) = first_location
        {
          inserts.insert(start, location);
        }
      }
      _ => {}
    }
    i += 1;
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

fn allocate_location(used: &mut HashSet<u32>) -> u32 {
  let mut location = 0;
  while used.contains(&location) {
    location += 1;
  }
  used.insert(location);
  location
}

fn qualifier_start(tokens: &[Tok], io_at: usize) -> usize {
  let mut start = io_at;
  while let Some(prev) = prev_significant(tokens, start) {
    match &tokens[prev] {
      Tok::Ident(name)
        if matches!(
          name.as_str(),
          "flat" | "smooth" | "centroid" | "noperspective" | "invariant"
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

fn inject_clip_z(tokens: &mut Vec<Tok>) {
  let Some(body) = main_body(tokens) else {
    return;
  };
  let statement = Tok::Space(
    "\n  gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;\n".to_string(),
  );
  let mut points = vec![body.end];
  let mut depth = 0i32;
  for (index, token) in
    tokens.iter().enumerate().take(body.end).skip(body.start)
  {
    match token {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(name) if name == "return" && depth >= 0 => points.push(index),
      _ => {}
    }
  }
  points.sort_unstable();
  points.dedup();
  for index in points.into_iter().rev() {
    tokens.insert(index, statement.clone());
  }
}

struct Span {
  start: usize,
  end: usize,
}

fn main_body(tokens: &[Tok]) -> Option<Span> {
  let mut depth = 0i32;
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      Tok::Ident(name) if depth == 0 && name == "main" => {
        let open = next_significant(tokens, i + 1)?;
        if !matches!(tokens[open], Tok::Sym('(')) {
          i += 1;
          continue;
        }
        let close = matching_close(tokens, open)?;
        let brace = next_significant(tokens, close + 1)?;
        if !matches!(tokens[brace], Tok::Sym('{')) {
          return None;
        }
        let end = matching_close(tokens, brace)?;
        return Some(Span {
          start: brace + 1,
          end,
        });
      }
      _ => {}
    }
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
  while i < tokens.len() {
    if depth == 0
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
    match &tokens[i] {
      Tok::Sym('{') => depth += 1,
      Tok::Sym('}') => depth -= 1,
      _ => {}
    }
    out.push(tokens[i].clone());
    i += 1;
  }
  *tokens = out;
  Ok(())
}

fn tokenize(source: &str) -> Result<Vec<Tok>, String> {
  let chars: Vec<char> = source.chars().collect();
  let mut tokens = Vec::new();
  let mut i = 0;
  let mut line_start = true;
  while i < chars.len() {
    let c = chars[i];
    if c == '\n' {
      tokens.push(Tok::Space("\n".to_string()));
      i += 1;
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
      tokens.push(Tok::Space(chars[start..i].iter().collect()));
      continue;
    }
    if line_start && c == '#' {
      let start = i;
      i += 1;
      while i < chars.len() && chars[i] != '\n' {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '\n' {
          i += 2;
          continue;
        }
        i += 1;
      }
      tokens.push(Tok::Line(chars[start..i].iter().collect()));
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

fn strip(tokens: Vec<Tok>) -> Result<Vec<Tok>, String> {
  let mut out = Vec::new();
  let mut i = 0;
  while i < tokens.len() {
    match &tokens[i] {
      Tok::Line(text) => {
        match directive_name(text).map(str::to_string).as_deref() {
          Some("version" | "extension" | "line" | "pragma") => {}
          Some("error") => return Err(text.clone()),
          _ => out.push(tokens[i].clone()),
        }
      }
      Tok::Ident(name) if name == "precision" => {
        while i < tokens.len() && !matches!(tokens[i], Tok::Sym(';')) {
          i += 1;
        }
      }
      Tok::Ident(name)
        if matches!(
          name.as_str(),
          "lowp" | "mediump" | "highp" | "invariant"
        ) => {}
      _ => out.push(tokens[i].clone()),
    }
    i += 1;
  }
  Ok(out)
}

fn directive_name(line: &str) -> Option<&str> {
  let rest = line.trim().strip_prefix('#')?.trim_start();
  rest.split_whitespace().next()
}

/// Reads `#version` and the shader extensions this runtime honors.
///
/// `enable` or `require` of `GL_OES_standard_derivatives`,
/// `GL_EXT_shader_texture_lod`, or `GL_EXT_frag_depth` fails unless that
/// extension is on. Other `#extension` directives are ignored.
fn shader_language(
  source: &str,
  caps: ShaderCaps,
  webgl2: bool,
) -> Result<Language, String> {
  let tokens = tokenize(source)?;
  let mut language = Language {
    essl3: false,
    derivatives: false,
    texture_lod: false,
    frag_depth: false,
  };
  for token in &tokens {
    let Tok::Line(text) = token else {
      continue;
    };
    match directive_name(text) {
      Some("version") if version_is_300(text) => {
        if !webgl2 {
          return Err("#version 300 es requires WebGL 2".to_string());
        }
        language.essl3 = true;
      }
      Some("extension") => apply_extension(text, caps, &mut language)?,
      _ => {}
    }
  }
  Ok(language)
}

fn version_is_300(line: &str) -> bool {
  let Some(rest) = line.trim().strip_prefix('#') else {
    return false;
  };
  let mut words = rest.split_whitespace();
  words.next() == Some("version") && words.next() == Some("300")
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
  let Some((name, behavior)) = rest.trim_start().split_once(':') else {
    return Ok(());
  };
  let name = name.trim();
  let Some(behavior) = behavior.split_whitespace().next() else {
    return Ok(());
  };
  let known = matches!(
    name,
    "all"
      | "GL_OES_standard_derivatives"
      | "GL_EXT_shader_texture_lod"
      | "GL_EXT_frag_depth"
  );
  if !known {
    return Ok(());
  }
  if !matches!(behavior, "enable" | "require" | "warn" | "disable") {
    return Err(format!("invalid #extension behavior {behavior}"));
  }
  if name == "all" {
    if matches!(behavior, "enable" | "require") {
      return Err("#extension all cannot be enabled".to_string());
    }
    if behavior == "disable" {
      language.derivatives = false;
      language.texture_lod = false;
      language.frag_depth = false;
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
      _ => {}
    }
    return Ok(());
  }
  let enabled = match name {
    "GL_OES_standard_derivatives" => caps.derivatives,
    "GL_EXT_shader_texture_lod" => caps.texture_lod,
    "GL_EXT_frag_depth" => caps.frag_depth,
    _ => false,
  };
  if !enabled {
    return Err(format!("{name} is not enabled"));
  }
  match name {
    "GL_OES_standard_derivatives" => language.derivatives = true,
    "GL_EXT_shader_texture_lod" => language.texture_lod = true,
    "GL_EXT_frag_depth" => language.frag_depth = true,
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
  fn es100_color_shader_compiles() {
    let vertex =
      "attribute vec4 a_pos;\nvoid main() {\n  gl_Position = a_pos;\n}\n";
    let fragment = "precision mediump float;\nuniform vec4 u_color;\nvoid main() {\n  gl_FragColor = u_color;\n}\n";
    let (vs, fs) = compile_pair(vertex, fragment);
    assert!(vs.source.starts_with("#version 450\n"));
    assert!(vs.source.contains("layout(location = 0) in vec4 a_pos"));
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
  fn webgl2_texture_and_block() {
    let vertex =
      "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n";
    let fragment = "#version 300 es\nprecision mediump float;\nuniform sampler2D u_tex;\nlayout(std140) uniform Color { vec4 u_color; };\nout vec4 o;\nvoid main() { o = texture(u_tex, vec2(0.0)); }\n";
    let plan = prepare(vertex, fragment, true).unwrap();
    assert_eq!(plan.blocks.len(), 1);
    assert_eq!(plan.blocks[0].name, "Color");
    let varyings = HashMap::new();
    let vs = rewrite(RewriteInput {
      source: vertex,
      stage: Stage::Vertex,
      webgl2: true,
      caps: ShaderCaps::default(),
      plan: &plan,
      attrib_locations: &HashMap::new(),
      varying_locations: &varyings,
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
      ShaderCaps {
        derivatives: true,
        texture_lod: true,
        frag_depth: true,
      },
    )
    .expect("promoted directive");
  }

  #[test]
  fn unknown_extension_directives_are_ignored() {
    fragment(
      "#extension GL_OES_texture_float : enable\nprecision mediump float;\nvoid main(){ gl_FragColor = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("unknown extension");
    fragment(
      "#extension GL_EXT_draw_buffers : require\nprecision mediump float;\nvoid main(){ gl_FragData[0] = vec4(1.0); }\n",
      false,
      ShaderCaps::default(),
    )
    .expect("draw buffers directive");
  }
}

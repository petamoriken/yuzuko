//! Transform feedback capture.
//!
//! wgpu has no transform-feedback primitive. The linked vertex shader runs
//! again as a compute shader, reading the same attributes and writing the
//! varyings into storage buffers before the clip-space adjustment.

use crate::glsl::{self, IoVar};

const INTERLEAVED_LIMIT: u32 = 64;
const SEPARATE_ATTRIBS: usize = 4;
const SEPARATE_COMPONENTS: u32 = 16;

#[derive(Clone, Debug)]
pub(crate) enum FeedbackSlot {
  /// `exprs` read each captured element in the vertex shader. A struct
  /// varying's field `v.k` is the output `_yzk_v_k`.
  Value {
    name: String,
    type_name: String,
    exprs: Vec<String>,
  },
  Skip(u32),
  Next,
}

#[derive(Clone, Debug)]
pub(crate) struct Resolved {
  pub slots: Vec<FeedbackSlot>,
  /// Components reserved in each buffer for one vertex, including skips.
  pub buffers: Vec<u32>,
}

pub(crate) struct CaptureAttr {
  pub location: u32,
  pub per_instance: bool,
  pub bytes: Vec<u8>,
}

pub(crate) struct CaptureJob<'a> {
  pub source: &'a str,
  pub attributes: &'a [CaptureAttr],
  pub resolved: &'a Resolved,
  pub assembled: u32,
  pub written: u32,
  pub capture_set: u32,
}

pub(crate) struct AttrBuffer {
  pub binding: u32,
  pub bytes: Vec<u8>,
}

pub(crate) struct OutputPlan {
  pub binding: u32,
  pub bytes: usize,
}

pub(crate) struct BuiltCapture {
  pub source: String,
  pub capture_set: u32,
  pub written: u32,
  pub attributes: Vec<AttrBuffer>,
  pub outputs: Vec<OutputPlan>,
}

impl Resolved {
  pub(crate) fn empty() -> Self {
    Self {
      slots: Vec::new(),
      buffers: vec![0],
    }
  }
}

pub(crate) fn resolve(
  names: &[String],
  interleaved: bool,
  outputs: &[IoVar],
) -> Result<Resolved, String> {
  let mut slots = Vec::new();
  let mut buffers: Vec<u32> = Vec::new();
  if interleaved {
    buffers.push(0);
  }
  for name in names {
    if let Some(skip) = skip_components(name) {
      if !interleaved {
        return Err(
          "gl_SkipComponents is only valid for interleaved varyings"
            .to_string(),
        );
      }
      let Some(used) = buffers.last_mut() else {
        return Err("transform feedback has no buffer".to_string());
      };
      *used = used.saturating_add(skip);
      slots.push(FeedbackSlot::Skip(skip));
      continue;
    }
    if name == "gl_NextBuffer" {
      if !interleaved {
        return Err(
          "gl_NextBuffer is only valid for interleaved varyings".to_string(),
        );
      }
      buffers.push(0);
      slots.push(FeedbackSlot::Next);
      continue;
    }
    let Captured {
      type_name,
      components,
      exprs,
    } = varying_type(name, outputs)?;
    if interleaved {
      let Some(total) =
        buffers.last().copied().unwrap_or(0).checked_add(components)
      else {
        return Err(
          "the interleaved varyings exceed 64 components".to_string(),
        );
      };
      if total > INTERLEAVED_LIMIT {
        return Err(
          "the interleaved varyings exceed 64 components".to_string(),
        );
      }
      let Some(used) = buffers.last_mut() else {
        return Err("transform feedback has no buffer".to_string());
      };
      *used = total;
    } else {
      if buffers.len() >= SEPARATE_ATTRIBS {
        return Err(
          "the program has too many separate transform feedback varyings"
            .to_string(),
        );
      }
      if components > SEPARATE_COMPONENTS {
        return Err(format!(
          "{name} has {components} components and the limit is {SEPARATE_COMPONENTS}"
        ));
      }
      buffers.push(components);
    }
    slots.push(FeedbackSlot::Value {
      name: name.clone(),
      type_name,
      exprs,
    });
  }
  if buffers.is_empty() {
    buffers.push(0);
  }
  if buffers.len() > SEPARATE_ATTRIBS {
    return Err(
      "the program uses too many transform feedback buffers".to_string(),
    );
  }
  Ok(Resolved { slots, buffers })
}

/// `None` when this draw captures nothing. The caller still counts primitives.
pub(crate) fn build_capture(
  job: CaptureJob<'_>,
) -> Result<BuiltCapture, String> {
  if job.assembled == 0 || job.written == 0 {
    return Err("the capture has no vertices".to_string());
  }
  let mut body = String::new();
  let mut inputs = Vec::new();
  let mut outputs = Vec::new();
  for line in job.source.lines().flat_map(split_io_declarations) {
    let trimmed = line.trim();
    // The capture header declares the point size.
    if trimmed.starts_with("#version")
      || trimmed == crate::glsl::POINT_SIZE_DECLARATION
    {
      continue;
    }
    if let Some(decl) = parse_io(trimmed) {
      if decl.input {
        inputs.push(decl);
      } else {
        outputs.push(decl);
      }
      continue;
    }
    body.push_str(line);
    body.push('\n');
  }
  let capture = capture_block(job.resolved)?;
  let marker = "gl_Position.y = -gl_Position.y;";
  if !body.contains(marker) {
    return Err("the vertex shader has no clip adjustment".to_string());
  }
  body = body.replace(marker, &format!("{capture}{marker}"));
  body = body.replace("gl_Position", "_yzk_position");
  body = body.replace("gl_PointSize", "_yzk_point_size");
  body = body.replace("gl_InstanceID", "_yzk_instance_id");
  let loads = load_block(&inputs, job.attributes, job.assembled)?;
  body = insert_main_prefix(
    &body,
    &format!(
      "uint _yzk_id = gl_GlobalInvocationID.x;\n  if (_yzk_id >= {}u) {{ return; }}\n  _yzk_vertex = _yzk_id % {}u;\n  _yzk_instance_id = int(_yzk_id / {}u);\n{loads}",
      job.written, job.assembled, job.assembled
    ),
  )?;
  let mut attributes = Vec::new();
  let mut header = String::from(
    "#version 450\nlayout(local_size_x = 64) in;\nvec4 _yzk_position;\nfloat _yzk_point_size;\nuint _yzk_vertex;\nint _yzk_instance_id;\n",
  );
  header.push_str(
    "float _yzk_f(uint bits) { return uintBitsToFloat(bits); }\nint _yzk_i(uint bits) { return floatBitsToInt(_yzk_f(bits)); }\n",
  );
  for decl in inputs.iter().chain(outputs.iter()) {
    header.push_str(&format!("{} {};\n", decl.type_name, decl.name));
  }
  let mut binding = 0u32;
  for decl in &inputs {
    let attr = job
      .attributes
      .iter()
      .find(|attr| attr.location == decl.location)
      .ok_or_else(|| format!("attribute {} has no data", decl.name))?;
    let padded = pad_std430(&attr.bytes, &decl.type_name)?;
    header.push_str(&format!(
      "layout(std430, set = {}, binding = {binding}) readonly buffer YzAttr{binding} {{ uint words[]; }} _yzk_attr_{binding};\n",
      job.capture_set
    ));
    attributes.push(AttrBuffer {
      binding,
      bytes: padded,
    });
    binding += 1;
  }
  let mut outputs_plan = Vec::new();
  for (index, components) in job.resolved.buffers.iter().copied().enumerate() {
    if components == 0 {
      continue;
    }
    let bytes = job.written as usize * components as usize * 4;
    header.push_str(&format!(
      "layout(std430, set = {}, binding = {binding}) buffer YzOut{index} {{ uint words[]; }} _yzk_out_{index};\n",
      job.capture_set
    ));
    outputs_plan.push(OutputPlan { binding, bytes });
    binding += 1;
  }
  header.push_str(&body);
  Ok(BuiltCapture {
    source: header,
    capture_set: job.capture_set,
    written: job.written,
    attributes,
    outputs: outputs_plan,
  })
}

pub(crate) fn execute(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  built: &BuiltCapture,
  uniforms: Option<(&wgpu::BindGroupLayout, &wgpu::BindGroup)>,
) -> Result<Vec<Vec<u8>>, String> {
  let module =
    glsl::parse_naga_stage(&built.source, naga::ShaderStage::Compute).map_err(
      |error| format!("the capture shader failed to compile: {error}"),
    )?;
  let shader = glsl::on_shader_stack(|| {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
      label: Some("yuzuko-webgl-feedback"),
      source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(module)),
    })
  });
  let mut entries = Vec::new();
  for attr in &built.attributes {
    entries.push(storage_entry(attr.binding, true));
  }
  for output in &built.outputs {
    entries.push(storage_entry(output.binding, false));
  }
  let capture_layout =
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
      label: Some("yuzuko-webgl-feedback"),
      entries: &entries,
    });
  let with_uniform;
  let capture_only;
  let layouts: &[Option<&wgpu::BindGroupLayout>] =
    if let Some((layout, _)) = uniforms {
      with_uniform = [Some(layout), Some(&capture_layout)];
      &with_uniform
    } else {
      capture_only = [Some(&capture_layout)];
      &capture_only
    };
  let pipeline_layout =
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
      label: Some("yuzuko-webgl-feedback"),
      bind_group_layouts: layouts,
      immediate_size: 0,
    });
  let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
  let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
  let pipeline = glsl::on_shader_stack(|| {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
      label: Some("yuzuko-webgl-feedback"),
      layout: Some(&pipeline_layout),
      module: &shader,
      entry_point: Some("main"),
      compilation_options: wgpu::PipelineCompilationOptions::default(),
      cache: None,
    })
  });
  let error = pollster::block_on(validation.pop());
  let internal = pollster::block_on(internal.pop());
  if let Some(error) = error.or(internal) {
    return Err(error.to_string());
  }
  let mut storage = Vec::new();
  for attr in &built.attributes {
    storage.push(upload_buffer(device, queue, &attr.bytes));
  }
  let mut output_buffers = Vec::new();
  for output in &built.outputs {
    output_buffers.push(device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-webgl-feedback-out"),
      size: align_size(output.bytes),
      usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
      mapped_at_creation: false,
    }));
  }
  let group = {
    let mut group_entries = Vec::new();
    for (attr, buffer) in built.attributes.iter().zip(storage.iter()) {
      group_entries.push(wgpu::BindGroupEntry {
        binding: attr.binding,
        resource: buffer.as_entire_binding(),
      });
    }
    for (output, buffer) in built.outputs.iter().zip(output_buffers.iter()) {
      group_entries.push(wgpu::BindGroupEntry {
        binding: output.binding,
        resource: buffer.as_entire_binding(),
      });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
      label: Some("yuzuko-webgl-feedback"),
      layout: &capture_layout,
      entries: &group_entries,
    })
  };
  let mut encoder =
    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("yuzuko-webgl-feedback"),
    });
  {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
      label: Some("yuzuko-webgl-feedback"),
      timestamp_writes: None,
    });
    pass.set_pipeline(&pipeline);
    if let Some((_, uniforms)) = uniforms {
      pass.set_bind_group(0, uniforms, &[]);
    }
    pass.set_bind_group(built.capture_set, &group, &[]);
    pass.dispatch_workgroups(built.written.div_ceil(64), 1, 1);
  }
  let mut reads = Vec::new();
  for (output, buffer) in built.outputs.iter().zip(output_buffers.iter()) {
    let read = device.create_buffer(&wgpu::BufferDescriptor {
      label: Some("yuzuko-webgl-feedback-read"),
      size: align_size(output.bytes),
      usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
      mapped_at_creation: false,
    });
    encoder.copy_buffer_to_buffer(
      buffer,
      0,
      &read,
      0,
      align_size(output.bytes),
    );
    reads.push(read);
  }
  queue.submit([encoder.finish()]);
  let mut captured = Vec::new();
  for (output, read) in built.outputs.iter().zip(reads.iter()) {
    captured.push(map_bytes(device, read, output.bytes)?);
  }
  drop(storage);
  Ok(captured)
}

struct IoDecl {
  location: u32,
  input: bool,
  type_name: String,
  name: String,
}

/// A source line can hold several `layout(location = n)` declarations and
/// other code. Each declaration becomes its own line.
fn split_io_declarations(line: &str) -> Vec<&str> {
  const MARK: &str = "layout(location";
  let mut parts = Vec::new();
  let mut rest = line;
  while let Some(at) = rest.find(MARK) {
    if !rest[..at].trim().is_empty() {
      parts.push(&rest[..at]);
    }
    let declaration = &rest[at..];
    let Some(end) = declaration.find(';') else {
      parts.push(declaration);
      return parts;
    };
    parts.push(&declaration[..=end]);
    rest = &declaration[end + 1..];
  }
  if parts.is_empty() || !rest.trim().is_empty() {
    parts.push(rest);
  }
  parts
}

fn parse_io(line: &str) -> Option<IoDecl> {
  let rest = line.trim().strip_prefix("layout(location")?;
  let rest = rest.trim_start().strip_prefix('=')?.trim_start();
  let split = rest.find(|ch: char| !ch.is_ascii_digit())?;
  let location = rest[..split].parse().ok()?;
  let rest = rest[split..].trim_start().strip_prefix(')')?.trim_start();
  let rest = rest
    .strip_prefix("flat ")
    .or_else(|| rest.strip_prefix("smooth "))
    .or_else(|| rest.strip_prefix("centroid "))
    .or_else(|| rest.strip_prefix("noperspective "))
    .unwrap_or(rest);
  let (input, rest) = if let Some(rest) = rest.strip_prefix("in ") {
    (true, rest)
  } else {
    let rest = rest.strip_prefix("out ")?;
    (false, rest)
  };
  let rest = rest.trim().trim_end_matches(';').trim();
  let mut parts = rest.split_whitespace();
  let type_name = parts.next()?.to_string();
  let name = parts.next()?.trim_end_matches(';').to_string();
  if name.is_empty() || parts.next().is_some() {
    return None;
  }
  Some(IoDecl {
    location,
    input,
    type_name,
    name,
  })
}

fn insert_main_prefix(source: &str, prefix: &str) -> Result<String, String> {
  let Some(main) = source.find("void main()") else {
    return Err("the capture shader has no main".to_string());
  };
  let Some(brace) = source[main..].find('{') else {
    return Err("the capture shader has no main body".to_string());
  };
  let at = main + brace + 1;
  let mut out = String::new();
  out.push_str(&source[..at]);
  out.push('\n');
  out.push_str(prefix);
  out.push_str(&source[at..]);
  Ok(out)
}

fn load_block(
  inputs: &[IoDecl],
  attributes: &[CaptureAttr],
  _assembled: u32,
) -> Result<String, String> {
  let mut body = String::new();
  for (binding, decl) in inputs.iter().enumerate() {
    let attr = attributes
      .iter()
      .find(|attr| attr.location == decl.location)
      .ok_or_else(|| format!("attribute {} has no data", decl.name))?;
    let index = if attr.per_instance {
      "uint(_yzk_instance_id)"
    } else {
      "_yzk_vertex"
    };
    body.push_str("  ");
    body.push_str(&decl.name);
    body.push_str(" = ");
    body.push_str(&load_expr(&decl.type_name, binding, index)?);
    body.push_str(";\n");
  }
  Ok(body)
}

fn load_expr(
  type_name: &str,
  binding: usize,
  index: &str,
) -> Result<String, String> {
  let words = std430_words(type_name)?;
  let buffer = format!("_yzk_attr_{binding}.words");
  let base = format!("{index} * {words}u");
  Ok(match type_name {
    "float" => format!("_yzk_f({buffer}[{base}])"),
    "int" => format!("_yzk_i({buffer}[{base}])"),
    "uint" => format!("{buffer}[{base}]"),
    "bool" => format!("_yzk_f({buffer}[{base}]) != 0.0"),
    "vec2" | "vec3" | "vec4" | "ivec2" | "ivec3" | "ivec4" | "uvec2"
    | "uvec3" | "uvec4" => vector_load(type_name, &buffer, &base, words)?,
    _ => {
      return Err(format!("the capture shader cannot load {type_name}"));
    }
  })
}

fn vector_load(
  type_name: &str,
  buffer: &str,
  base: &str,
  _words: u32,
) -> Result<String, String> {
  let scalar = if type_name.starts_with('i') {
    "_yzk_i"
  } else if type_name.starts_with('u') {
    ""
  } else {
    "_yzk_f"
  };
  let count = match type_name {
    "vec2" | "ivec2" | "uvec2" => 2,
    "vec3" | "ivec3" | "uvec3" => 3,
    _ => 4,
  };
  let mut parts = Vec::new();
  for component in 0..count {
    let expr = format!("{buffer}[{base} + {component}u]");
    if scalar.is_empty() {
      parts.push(expr);
    } else {
      parts.push(format!("{scalar}({expr})"));
    }
  }
  Ok(format!("{type_name}({})", parts.join(", ")))
}

fn capture_block(resolved: &Resolved) -> Result<String, String> {
  let mut lines = Vec::new();
  let mut buffer = 0usize;
  let mut component = 0u32;
  for slot in &resolved.slots {
    match slot {
      FeedbackSlot::Next => {
        buffer += 1;
        component = 0;
      }
      FeedbackSlot::Skip(count) => component += count,
      FeedbackSlot::Value {
        type_name, exprs, ..
      } => {
        let mut stores = Vec::new();
        for expr in exprs {
          stores.extend(store_exprs(type_name, expr)?);
        }
        let exprs = stores;
        let stride = resolved.buffers.get(buffer).copied().unwrap_or(0);
        for expr in exprs {
          lines.push(format!(
            "_yzk_out_{buffer}.words[_yzk_id * {stride}u + {component}u] = {expr};"
          ));
          component += 1;
        }
      }
    }
  }
  Ok(lines.join("\n  "))
}

fn store_exprs(type_name: &str, name: &str) -> Result<Vec<String>, String> {
  let scalar = store_scalar(type_name);
  if let Some(scalar) = scalar {
    return Ok(vec![bit_store(scalar, name)]);
  }
  if let Some((count, scalar)) = vector_shape(type_name) {
    let swizzle = ["x", "y", "z", "w"];
    return Ok(
      (0..count)
        .map(|index| bit_store(scalar, &format!("{name}.{}", swizzle[index])))
        .collect(),
    );
  }
  if let Some((columns, rows, scalar)) = matrix_shape(type_name) {
    let swizzle = ["x", "y", "z", "w"];
    let mut exprs = Vec::new();
    for column in 0..columns {
      for row in 0..rows {
        exprs.push(bit_store(
          scalar,
          &format!("{name}[{column}].{}", swizzle[row as usize]),
        ));
      }
    }
    return Ok(exprs);
  }
  Err(format!("the capture shader cannot store {type_name}"))
}

fn bit_store(scalar: Scalar, expr: &str) -> String {
  match scalar {
    Scalar::Float => format!("floatBitsToUint({expr})"),
    Scalar::Int => format!("floatBitsToUint(intBitsToFloat({expr}))"),
    Scalar::Uint => expr.to_string(),
    Scalar::Bool => format!("uint({expr})"),
  }
}

#[derive(Clone, Copy)]
enum Scalar {
  Float,
  Int,
  Uint,
  Bool,
}

fn store_scalar(type_name: &str) -> Option<Scalar> {
  Some(match type_name {
    "float" => Scalar::Float,
    "int" => Scalar::Int,
    "uint" => Scalar::Uint,
    "bool" => Scalar::Bool,
    _ => return None,
  })
}

fn vector_shape(type_name: &str) -> Option<(usize, Scalar)> {
  let (count, scalar) = match type_name {
    "vec2" => (2, Scalar::Float),
    "vec3" => (3, Scalar::Float),
    "vec4" => (4, Scalar::Float),
    "ivec2" => (2, Scalar::Int),
    "ivec3" => (3, Scalar::Int),
    "ivec4" => (4, Scalar::Int),
    "uvec2" => (2, Scalar::Uint),
    "uvec3" => (3, Scalar::Uint),
    "uvec4" => (4, Scalar::Uint),
    "bvec2" => (2, Scalar::Bool),
    "bvec3" => (3, Scalar::Bool),
    "bvec4" => (4, Scalar::Bool),
    _ => return None,
  };
  Some((count, scalar))
}

fn matrix_shape(type_name: &str) -> Option<(u32, u32, Scalar)> {
  let (columns, rows) = match type_name {
    "mat2" | "mat2x2" => (2, 2),
    "mat3" | "mat3x3" => (3, 3),
    "mat4" | "mat4x4" => (4, 4),
    "mat2x3" => (2, 3),
    "mat2x4" => (2, 4),
    "mat3x2" => (3, 2),
    "mat3x4" => (3, 4),
    "mat4x2" => (4, 2),
    "mat4x3" => (4, 3),
    _ => return None,
  };
  Some((columns, rows, Scalar::Float))
}

fn pad_std430(bytes: &[u8], type_name: &str) -> Result<Vec<u8>, String> {
  let tight = tight_bytes(type_name)?;
  let stride = std430_words(type_name)? as usize * 4;
  if tight == 0 || !bytes.len().is_multiple_of(tight) {
    return Err(format!("attribute {type_name} has a short upload"));
  }
  if tight == stride {
    return Ok(bytes.to_vec());
  }
  let mut out = Vec::with_capacity(bytes.len() / tight * stride);
  for chunk in bytes.chunks(tight) {
    out.extend_from_slice(chunk);
    out.resize(out.len() + stride - tight, 0);
  }
  Ok(out)
}

fn tight_bytes(type_name: &str) -> Result<usize, String> {
  Ok(component_count(type_name)? as usize * 4)
}

fn std430_words(type_name: &str) -> Result<u32, String> {
  let components = component_count(type_name)?;
  Ok(match components {
    1 => 1,
    2 => 2,
    _ => 4,
  })
}

fn component_count(type_name: &str) -> Result<u32, String> {
  varying_components(type_name)
    .ok_or_else(|| format!("unsupported attribute {type_name}"))
}

/// A captured varying: its element type, its total component count, and
/// the expression that reads each element.
struct Captured {
  type_name: String,
  components: u32,
  exprs: Vec<String>,
}

fn varying_type(name: &str, outputs: &[IoVar]) -> Result<Captured, String> {
  let missing = || format!("varying {name} is not a vertex output");
  if name == "gl_Position" || name == "gl_PointSize" {
    let (type_name, components) = if name == "gl_Position" {
      ("vec4", 4)
    } else {
      ("float", 1)
    };
    return Ok(Captured {
      type_name: type_name.to_string(),
      components,
      exprs: vec![name.to_string()],
    });
  }
  // `v.k` names a field of a struct varying, which is its own output.
  let path = match name.split_once('.') {
    Some((base, field)) if !field.contains('.') => {
      format!("_yzk_{base}_{field}")
    }
    Some(_) => return Err(missing()),
    None => name.to_string(),
  };
  // `a[1]` names one element of an array.
  let (root, index) =
    match path.strip_suffix(']').and_then(|head| head.split_once('[')) {
      Some((root, index)) => {
        let index: u32 = index.parse().map_err(|_| missing())?;
        (root.to_string(), Some(index))
      }
      None => (path.clone(), None),
    };
  let (type_name, elements) =
    if let Some(output) = outputs.iter().find(|output| output.name == root) {
      (output.type_name.clone(), output.elements.max(1))
    } else {
      // A matrix output is its columns, `m_yzk_c0` and on. The shader
      // keeps the matrix itself under its name.
      let columns: Vec<&IoVar> = (0..4)
        .map_while(|column| {
          let wanted = format!("{root}_yzk_c{column}");
          outputs.iter().find(|output| output.name == wanted)
        })
        .collect();
      let first = columns.first().ok_or_else(missing)?;
      let rows = match first.type_name.as_str() {
        "vec2" => 2,
        "vec3" => 3,
        "vec4" => 4,
        _ => return Err(missing()),
      };
      let type_name = if columns.len() == rows {
        format!("mat{rows}")
      } else {
        format!("mat{}x{rows}", columns.len())
      };
      (type_name, first.elements.max(1))
    };
  let exprs = match index {
    Some(index) if index >= elements => return Err(missing()),
    // A varying that is not an array is not named with an index.
    Some(0) if elements == 1 => vec![root],
    Some(index) => vec![format!("{root}[{index}]")],
    None if elements > 1 => {
      (0..elements).map(|at| format!("{root}[{at}]")).collect()
    }
    None => vec![root],
  };
  let each = varying_components(&type_name).ok_or_else(|| {
    format!("varying {name} has an unsupported type {type_name}")
  })?;
  Ok(Captured {
    type_name,
    components: each * exprs.len() as u32,
    exprs,
  })
}

pub(crate) fn varying_components(type_name: &str) -> Option<u32> {
  Some(match type_name {
    "float" | "int" | "uint" | "bool" => 1,
    "vec2" | "ivec2" | "uvec2" | "bvec2" => 2,
    "vec3" | "ivec3" | "uvec3" | "bvec3" => 3,
    "vec4" | "ivec4" | "uvec4" | "bvec4" => 4,
    "mat2" | "mat2x2" => 4,
    "mat2x3" | "mat3x2" => 6,
    "mat2x4" | "mat4x2" => 8,
    "mat3" | "mat3x3" => 9,
    "mat3x4" | "mat4x3" => 12,
    "mat4" | "mat4x4" => 16,
    _ => return None,
  })
}

fn skip_components(name: &str) -> Option<u32> {
  let rest = name.strip_prefix("gl_SkipComponents")?;
  match rest {
    "1" => Some(1),
    "2" => Some(2),
    "3" => Some(3),
    "4" => Some(4),
    _ => None,
  }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
  wgpu::BindGroupLayoutEntry {
    binding,
    visibility: wgpu::ShaderStages::COMPUTE,
    ty: wgpu::BindingType::Buffer {
      ty: wgpu::BufferBindingType::Storage { read_only },
      has_dynamic_offset: false,
      min_binding_size: None,
    },
    count: None,
  }
}

fn upload_buffer(
  device: &wgpu::Device,
  queue: &wgpu::Queue,
  bytes: &[u8],
) -> wgpu::Buffer {
  let mut padded = bytes.to_vec();
  padded.resize(padded.len().div_ceil(4) * 4, 0);
  let buffer = device.create_buffer(&wgpu::BufferDescriptor {
    label: Some("yuzuko-webgl-feedback-attr"),
    size: align_size(padded.len()),
    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    mapped_at_creation: false,
  });
  if !padded.is_empty() {
    queue.write_buffer(&buffer, 0, &padded);
  }
  buffer
}

fn align_size(len: usize) -> u64 {
  let len = len.max(4);
  len.div_ceil(16) as u64 * 16
}

fn map_bytes(
  device: &wgpu::Device,
  buffer: &wgpu::Buffer,
  len: usize,
) -> Result<Vec<u8>, String> {
  let slice = buffer.slice(..);
  let (sender, receiver) = std::sync::mpsc::channel();
  slice.map_async(wgpu::MapMode::Read, move |result| {
    let _ = sender.send(result);
  });
  if !crate::gpu::wait_mapped(device, &receiver) {
    return Err("the capture read did not map".to_string());
  }
  let view = slice
    .get_mapped_range()
    .map_err(|_| "the capture read is not mapped".to_string())?;
  let mut bytes = vec![0u8; len];
  let take = len.min(view.len());
  bytes[..take].copy_from_slice(&view[..take]);
  drop(view);
  buffer.unmap();
  Ok(bytes)
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::collections::HashMap;

  #[test]
  fn capture_shader_runs_before_the_clip_fix() {
    let vertex = "#version 300 es\nin vec2 a_pos;\nout float captured;\nvoid main() {\n  captured = a_pos.x;\n  gl_Position = vec4(a_pos, 0.0, 1.0);\n}\n";
    let fragment = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let (vertex, _, _) = glsl::link_sources(
      vertex,
      fragment,
      true,
      glsl::ShaderCaps::default(),
      glsl::ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let resolved = resolve(&["captured".to_string()], true, &vertex.outputs)
      .unwrap_or_else(|error| panic!("{error}"));
    let input = vertex
      .inputs
      .iter()
      .find(|input| input.name == "a_pos")
      .unwrap();
    let built = build_capture(CaptureJob {
      source: &vertex.source,
      attributes: &[CaptureAttr {
        location: input.location,
        per_instance: false,
        bytes: 0.25f32
          .to_le_bytes()
          .into_iter()
          .chain(0f32.to_le_bytes())
          .collect(),
      }],
      resolved: &resolved,
      assembled: 1,
      written: 1,
      capture_set: 0,
    })
    .unwrap_or_else(|error| panic!("{error}\n{}", vertex.source));
    let stored = built
      .source
      .find("floatBitsToUint(captured)")
      .unwrap_or_else(|| panic!("{}", built.source));
    let flipped = built
      .source
      .find("_yzk_position.y = -_yzk_position.y")
      .unwrap_or_else(|| panic!("{}", built.source));
    assert!(stored < flipped, "{}", built.source);
    glsl::parse_naga_stage(&built.source, naga::ShaderStage::Compute)
      .unwrap_or_else(|error| panic!("{error}\n{}", built.source));
  }

  #[test]
  fn capture_accepts_a_lowered_point_size() {
    let vertex = "#version 300 es\nin vec2 a_pos;\nout float captured;\nvoid main() {\n  captured = a_pos.x;\n  gl_PointSize = 4.0;\n  gl_Position = vec4(a_pos, 0.0, 1.0);\n}\n";
    let fragment = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let (vertex, _, _) = glsl::link_sources(
      vertex,
      fragment,
      true,
      glsl::ShaderCaps::default(),
      glsl::ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let lowered = glsl::lower_point_sprites(&vertex.source);
    let resolved = resolve(&["captured".to_string()], true, &vertex.outputs)
      .unwrap_or_else(|error| panic!("{error}"));
    let input = vertex
      .inputs
      .iter()
      .find(|input| input.name == "a_pos")
      .unwrap();
    let built = build_capture(CaptureJob {
      source: &lowered,
      attributes: &[CaptureAttr {
        location: input.location,
        per_instance: false,
        bytes: [0u8; 8].to_vec(),
      }],
      resolved: &resolved,
      assembled: 1,
      written: 1,
      capture_set: 0,
    })
    .unwrap_or_else(|error| panic!("{error}\n{lowered}"));
    assert_eq!(
      built.source.matches("float _yzk_point_size").count(),
      1,
      "{}",
      built.source
    );
    glsl::parse_naga_stage(&built.source, naga::ShaderStage::Compute)
      .unwrap_or_else(|error| panic!("{error}\n{}", built.source));
  }

  #[test]
  fn capture_keeps_a_frag_coord_w_varying() {
    let vertex = "#version 300 es\nin vec2 a_pos;\nout float captured;\nvoid main() {\n  captured = a_pos.x;\n  gl_Position = vec4(a_pos, 0.0, 1.0);\n}\n";
    let fragment = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(gl_FragCoord.w); }\n";
    let (vertex, fragment, _) = glsl::link_sources(
      vertex,
      fragment,
      true,
      glsl::ShaderCaps::default(),
      glsl::ShaderCaps::default(),
      &HashMap::new(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let vertex_lowered = glsl::lower_point_sprites(&vertex.source);
    let fragment_lowered = glsl::lower_point_sprites(&fragment.source);
    let (vertex_lowered, _) =
      glsl::lower_frag_coord_w(&vertex_lowered, &fragment_lowered);
    assert!(
      vertex_lowered.contains("noperspective out float _yzk_frag_coord_w;"),
      "{vertex_lowered}"
    );
    let resolved = resolve(&["captured".to_string()], true, &vertex.outputs)
      .unwrap_or_else(|error| panic!("{error}"));
    let input = vertex
      .inputs
      .iter()
      .find(|input| input.name == "a_pos")
      .unwrap();
    let built = build_capture(CaptureJob {
      source: &vertex_lowered,
      attributes: &[CaptureAttr {
        location: input.location,
        per_instance: false,
        bytes: [0u8; 8].to_vec(),
      }],
      resolved: &resolved,
      assembled: 1,
      written: 1,
      capture_set: 0,
    })
    .unwrap_or_else(|error| panic!("{error}\n{vertex_lowered}"));
    assert!(
      built.source.contains("float _yzk_frag_coord_w;"),
      "{}",
      built.source
    );
    assert!(
      built
        .source
        .contains("_yzk_frag_coord_w = 1.0 / _yzk_position.w;"),
      "{}",
      built.source
    );
    let stored = built
      .source
      .find("floatBitsToUint(captured)")
      .unwrap_or_else(|| panic!("{}", built.source));
    let reciprocal = built
      .source
      .find("_yzk_frag_coord_w = 1.0 / _yzk_position.w;")
      .unwrap_or_else(|| panic!("{}", built.source));
    assert!(stored < reciprocal, "{}", built.source);
    glsl::parse_naga_stage(&built.source, naga::ShaderStage::Compute)
      .unwrap_or_else(|error| panic!("{error}\n{}", built.source));
  }
}

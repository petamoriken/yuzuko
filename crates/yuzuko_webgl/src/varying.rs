//! Packs varyings into four-component carriers.
//!
//! The rewriter gives every varying, array element, and matrix column its
//! own location. GLSL ES counts varyings by its packing rules, so a program
//! within `MAX_VARYING_VECTORS` can still need more locations than the
//! device has. When it does, the varyings become private globals. The vertex
//! shader copies them into `_yzk_pack_N` outputs after `main` returns, and
//! the fragment shader copies them back before `main` runs.

#[derive(Clone, Debug, PartialEq, Eq)]
struct Decl {
  /// Byte range of the whole declaration, including the semicolon.
  start: usize,
  end: usize,
  location: u32,
  /// Interpolation and auxiliary qualifiers, in source order.
  qualifiers: Vec<String>,
  type_name: String,
  name: String,
  elements: u32,
}

impl Decl {
  fn shape(&self) -> Option<Shape> {
    shape(&self.type_name)
  }

  /// Locations this declaration occupies now.
  fn span(&self) -> Option<u32> {
    let shape = self.shape()?;
    Some(shape.columns * self.elements)
  }

  /// The qualifiers that must match for two rows to share a carrier.
  fn key(&self) -> Option<Key> {
    let mut qualifiers: Vec<String> = self
      .qualifiers
      .iter()
      .filter(|qualifier| {
        matches!(
          qualifier.as_str(),
          "flat" | "noperspective" | "centroid" | "sample"
        )
      })
      .cloned()
      .collect();
    qualifiers.sort();
    Some((qualifiers, self.shape()?.scalar))
  }
}

/// Qualifiers that change interpolation, and the scalar type.
type Key = (Vec<String>, Scalar);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Scalar {
  Float,
  Int,
  Uint,
}

impl Scalar {
  fn carrier(self) -> &'static str {
    match self {
      Self::Float => "vec4",
      Self::Int => "ivec4",
      Self::Uint => "uvec4",
    }
  }
}

#[derive(Clone, Copy, Debug)]
struct Shape {
  scalar: Scalar,
  /// Locations per element: the column count of a matrix, otherwise 1.
  columns: u32,
  /// Components in one location.
  rows: u32,
  matrix: bool,
}

fn shape(type_name: &str) -> Option<Shape> {
  let vector = |scalar, rows| Shape {
    scalar,
    columns: 1,
    rows,
    matrix: false,
  };
  let matrix = |columns, rows| Shape {
    scalar: Scalar::Float,
    columns,
    rows,
    matrix: true,
  };
  Some(match type_name {
    "float" => vector(Scalar::Float, 1),
    "vec2" => vector(Scalar::Float, 2),
    "vec3" => vector(Scalar::Float, 3),
    "vec4" => vector(Scalar::Float, 4),
    "int" => vector(Scalar::Int, 1),
    "ivec2" => vector(Scalar::Int, 2),
    "ivec3" => vector(Scalar::Int, 3),
    "ivec4" => vector(Scalar::Int, 4),
    "uint" => vector(Scalar::Uint, 1),
    "uvec2" => vector(Scalar::Uint, 2),
    "uvec3" => vector(Scalar::Uint, 3),
    "uvec4" => vector(Scalar::Uint, 4),
    "mat2" | "mat2x2" => matrix(2, 2),
    "mat3" | "mat3x3" => matrix(3, 3),
    "mat4" | "mat4x4" => matrix(4, 4),
    "mat2x3" => matrix(2, 3),
    "mat2x4" => matrix(2, 4),
    "mat3x2" => matrix(3, 2),
    "mat3x4" => matrix(3, 4),
    "mat4x2" => matrix(4, 2),
    "mat4x3" => matrix(4, 3),
    _ => return None,
  })
}

const QUALIFIERS: [&str; 9] = [
  "flat",
  "smooth",
  "noperspective",
  "centroid",
  "sample",
  "invariant",
  "highp",
  "mediump",
  "lowp",
];

/// Global `layout(location = N) ... in|out T name[K];` declarations for one
/// direction. A declaration this module cannot read makes the result `None`.
fn declarations(source: &str, direction: &str) -> Option<Vec<Decl>> {
  const MARK: &str = "layout(location";
  let mut found = Vec::new();
  let mut from = 0;
  while let Some(offset) = source[from..].find(MARK) {
    let start = from + offset;
    let end = start + source[start..].find(';')?;
    from = end + 1;
    let text = &source[start..end];
    let rest = text.strip_prefix(MARK)?.trim_start().strip_prefix('=')?;
    let close = rest.find(')')?;
    let Ok(location) = rest[..close].trim().parse::<u32>() else {
      // Another layout key, such as `component`, is not packed.
      return None;
    };
    let mut words = rest[close + 1..].split_whitespace().peekable();
    let mut qualifiers = Vec::new();
    while let Some(word) = words.peek()
      && QUALIFIERS.contains(word)
    {
      qualifiers.push((*word).to_string());
      words.next();
    }
    let word = words.next()?;
    if word != "in" && word != "out" {
      return None;
    }
    if word != direction {
      continue;
    }
    while let Some(word) = words.peek()
      && QUALIFIERS.contains(word)
    {
      qualifiers.push((*word).to_string());
      words.next();
    }
    let type_name = words.next()?.to_string();
    let declarator: String = words.collect::<Vec<_>>().join("");
    let (name, elements) = match declarator.split_once('[') {
      Some((name, size)) => {
        let size = size.strip_suffix(']')?.parse::<u32>().ok()?;
        (name.to_string(), size)
      }
      None => (declarator, 1),
    };
    if name.is_empty()
      || !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
      return None;
    }
    found.push(Decl {
      start,
      end: end + 1,
      location,
      qualifiers,
      type_name,
      name,
      elements,
    });
  }
  Some(found)
}

/// One location's worth of a varying: an element, or a matrix column of an
/// element.
struct Row {
  name: String,
  access: String,
  components: u32,
  key: Key,
  qualifiers: Vec<String>,
}

struct Slot {
  carrier: usize,
  offset: u32,
}

/// Packs the varyings of a linked pair when they need more than `budget`
/// locations. `Ok(None)` leaves both sources as they are. An error is a link
/// failure: the varyings do not fit even when packed.
pub(crate) fn pack(
  vertex: &str,
  fragment: &str,
  budget: u32,
) -> Result<Option<(String, String)>, String> {
  let (Some(outputs), Some(inputs)) =
    (declarations(vertex, "out"), declarations(fragment, "in"))
  else {
    return Ok(None);
  };
  let needed = outputs
    .iter()
    .map(|decl| decl.span().map(|span| decl.location + span))
    .try_fold(0u32, |most, end| end.map(|end| most.max(end)));
  let Some(needed) = needed else {
    // A struct varying keeps its locations.
    return Ok(None);
  };
  if needed <= budget {
    return Ok(None);
  }
  let mut rows = Vec::new();
  // An output the fragment shader does not read stays a private global and
  // takes no carrier.
  let read = inputs
    .iter()
    .map(|decl| decl.name.clone())
    .collect::<Vec<_>>();
  for decl in &outputs {
    let (Some(shape), Some(key)) = (decl.shape(), decl.key()) else {
      return Ok(None);
    };
    if !read.contains(&decl.name) {
      continue;
    }
    for element in 0..decl.elements {
      for column in 0..shape.columns {
        let mut access = String::new();
        if decl.elements > 1 {
          access.push_str(&format!("[{element}]"));
        }
        if shape.matrix {
          access.push_str(&format!("[{column}]"));
        }
        rows.push(Row {
          name: decl.name.clone(),
          access,
          components: shape.rows,
          key: key.clone(),
          qualifiers: decl
            .qualifiers
            .iter()
            .filter(|qualifier| {
              !matches!(qualifier.as_str(), "highp" | "mediump" | "lowp")
            })
            .cloned()
            .collect(),
        });
      }
    }
  }
  // Wider rows first, the order GLSL ES packing uses.
  let mut order: Vec<usize> = (0..rows.len()).collect();
  order.sort_by_key(|&index| std::cmp::Reverse(rows[index].components));
  // Key, qualifiers to declare, and components used.
  let mut carriers: Vec<(Key, Vec<String>, u32)> = Vec::new();
  let mut slots: Vec<Option<Slot>> = (0..rows.len()).map(|_| None).collect();
  for index in order {
    let row = &rows[index];
    let found = carriers
      .iter()
      .position(|(key, _, used)| *key == row.key && used + row.components <= 4);
    let carrier = match found {
      Some(carrier) => carrier,
      None => {
        carriers.push((row.key.clone(), row.qualifiers.clone(), 0));
        carriers.len() - 1
      }
    };
    let offset = carriers[carrier].2;
    carriers[carrier].2 += row.components;
    slots[index] = Some(Slot { carrier, offset });
  }
  if carriers.len() as u32 > budget {
    return Err("varyings exceed the locations of this device".to_string());
  }
  let swizzle = |slot: &Slot, components: u32| -> String {
    let start = slot.offset as usize;
    format!(
      "_yzk_pack_{}.{}",
      slot.carrier,
      &"xyzw"[start..start + components as usize]
    )
  };
  let carrier_decl = |direction: &str| -> String {
    carriers
      .iter()
      .enumerate()
      .map(|(index, (key, qualifiers, _))| {
        let mut words = qualifiers
          .iter()
          .filter(|qualifier| qualifier.as_str() != "invariant")
          .cloned()
          .collect::<Vec<_>>();
        // An integer carrier is flat, the way its varyings already are.
        if key.1 != Scalar::Float && !words.iter().any(|word| word == "flat") {
          words.push("flat".to_string());
        }
        let prefix = if words.is_empty() {
          String::new()
        } else {
          format!("{} ", words.join(" "))
        };
        format!(
          "layout(location = {index}) {prefix}{direction} {} _yzk_pack_{index};\n",
          key.1.carrier()
        )
      })
      .collect()
  };
  let stores: String = rows
    .iter()
    .zip(&slots)
    .filter_map(|(row, slot)| {
      let slot = slot.as_ref()?;
      Some(format!(
        "  {} = {}{};\n",
        swizzle(slot, row.components),
        row.name,
        row.access
      ))
    })
    .collect();
  let loads: String = rows
    .iter()
    .zip(&slots)
    .filter_map(|(row, slot)| {
      let slot = slot.as_ref()?;
      Some(format!(
        "  {}{} = {};\n",
        row.name,
        row.access,
        swizzle(slot, row.components)
      ))
    })
    .collect();
  // Every fragment input must come from a packed vertex output.
  if inputs
    .iter()
    .any(|decl| !outputs.iter().any(|output| output.name == decl.name))
  {
    return Ok(None);
  }
  let vertex = replace_declarations(vertex, &outputs, &carrier_decl("out"));
  let Some(vertex) = wrap_main(&vertex, "", &stores) else {
    return Ok(None);
  };
  let fragment = replace_declarations(fragment, &inputs, &carrier_decl("in"));
  let Some(fragment) = wrap_main(&fragment, &loads, "") else {
    return Ok(None);
  };
  Ok(Some((vertex, fragment)))
}

/// Each declaration becomes a private global. The carriers go where the
/// first declaration was.
fn replace_declarations(
  source: &str,
  decls: &[Decl],
  carriers: &str,
) -> String {
  let mut out = String::with_capacity(source.len() + carriers.len());
  let mut at = 0;
  for (index, decl) in decls.iter().enumerate() {
    out.push_str(&source[at..decl.start]);
    if index == 0 {
      out.push_str(carriers);
    }
    let size = if decl.elements > 1 {
      format!("[{}]", decl.elements)
    } else {
      String::new()
    };
    out.push_str(&format!("{} {}{size};", decl.type_name, decl.name));
    at = decl.end;
  }
  if decls.is_empty() {
    // Carriers still go before `main`.
    if let Some(main) = source.find("void main(") {
      out.push_str(&source[..main]);
      out.push_str(carriers);
      at = main;
    }
  }
  out.push_str(&source[at..]);
  out
}

/// Renames `main` and calls it from a new `main` between `before` and
/// `after`, so `after` runs at every exit. A shader cannot call `main`, so
/// every `main` identifier is its prototype or definition.
fn wrap_main(source: &str, before: &str, after: &str) -> Option<String> {
  let bytes = source.as_bytes();
  let ident = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
  let mut out =
    String::with_capacity(source.len() + before.len() + after.len());
  let mut at = 0;
  let mut found = false;
  for (index, _) in source.match_indices("main") {
    let start_ok = index == 0 || !ident(bytes[index - 1]);
    let end_ok = bytes.get(index + 4).is_none_or(|byte| !ident(*byte));
    if start_ok && end_ok {
      out.push_str(&source[at..index]);
      out.push_str("_yzk_packed_main");
      at = index + 4;
      found = true;
    }
  }
  if !found {
    return None;
  }
  out.push_str(&source[at..]);
  out.push_str(&format!(
    "\nvoid main() {{\n{before}  _yzk_packed_main();\n{after}}}\n"
  ));
  Some(out)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn reads_rewritten_declarations() {
    let source = "#version 450\nlayout(location = 3) flat out highp ivec2 v[2];\nlayout(location = 0) in vec4 a;\nlayout(location = 0) out float s;\n";
    let outputs = declarations(source, "out").expect("outputs");
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].location, 3);
    assert_eq!(outputs[0].type_name, "ivec2");
    assert_eq!(outputs[0].name, "v");
    assert_eq!(outputs[0].elements, 2);
    assert_eq!(outputs[0].qualifiers, ["flat", "highp"]);
    assert_eq!(outputs[1].name, "s");
  }

  #[test]
  fn leaves_a_pair_that_fits() {
    let vertex = "#version 450\nlayout(location = 0) out float a;\nvoid main() {\n  a = 1.0;\n  gl_Position.y = -gl_Position.y;\n}\n";
    let fragment =
      "#version 450\nlayout(location = 0) in float a;\nvoid main() {\n}\n";
    assert_eq!(pack(vertex, fragment, 4), Ok(None));
  }

  #[test]
  fn packs_scalars_into_carriers() {
    let mut vertex = String::from("#version 450\n");
    let mut fragment = String::from("#version 450\n");
    for index in 0..6 {
      vertex
        .push_str(&format!("layout(location = {index}) out float v{index};\n"));
      fragment
        .push_str(&format!("layout(location = {index}) in float v{index};\n"));
    }
    vertex.push_str(
      "void main() {\n  v0 = 1.0;\n  gl_Position.y = -gl_Position.y;\n}\n",
    );
    fragment.push_str("void main() {\n}\n");
    let (vertex, fragment) =
      pack(&vertex, &fragment, 4).expect("packs").expect("needed");
    assert!(
      vertex.contains("layout(location = 0) out vec4 _yzk_pack_0;"),
      "{vertex}"
    );
    assert!(
      vertex.contains("layout(location = 1) out vec4 _yzk_pack_1;"),
      "{vertex}"
    );
    assert!(!vertex.contains("_yzk_pack_2"), "{vertex}");
    assert!(vertex.contains("float v5;"), "{vertex}");
    assert!(vertex.contains("_yzk_pack_1.y = v5;"), "{vertex}");
    assert!(fragment.contains("v5 = _yzk_pack_1.y;"), "{fragment}");
    assert!(
      fragment.contains("layout(location = 1) in vec4 _yzk_pack_1;"),
      "{fragment}"
    );
  }

  #[test]
  fn keeps_interpolation_and_types_apart() {
    let vertex = "#version 450\nlayout(location = 0) flat out int i;\nlayout(location = 1) out float f;\nlayout(location = 2) flat out float g;\nlayout(location = 3) out mat2 m;\nvoid main() {\n  gl_Position.y = -gl_Position.y;\n}\n";
    let fragment = "#version 450\nlayout(location = 0) flat in int i;\nlayout(location = 1) in float f;\nlayout(location = 2) flat in float g;\nlayout(location = 3) in mat2 m;\nvoid main() {\n}\n";
    let (vertex, fragment) =
      pack(vertex, fragment, 4).expect("packs").expect("needed");
    assert!(vertex.contains("flat out ivec4"), "{vertex}");
    assert!(vertex.contains("flat out vec4"), "{vertex}");
    assert!(vertex.contains("_yzk_pack_0.xy = m[0];"), "{vertex}");
    assert!(vertex.contains("_yzk_pack_0.zw = m[1];"), "{vertex}");
    assert!(fragment.contains("m[1] = _yzk_pack_0.zw;"), "{fragment}");
    assert!(fragment.contains("i = _yzk_pack_1.x;"), "{fragment}");
  }

  #[test]
  fn too_many_rows_fail() {
    let mut vertex = String::from("#version 450\n");
    let mut fragment = String::from("#version 450\n");
    for index in 0..3 {
      vertex
        .push_str(&format!("layout(location = {index}) out vec4 v{index};\n"));
      fragment
        .push_str(&format!("layout(location = {index}) in vec4 v{index};\n"));
    }
    vertex.push_str("void main() {\n}\n");
    fragment.push_str("void main() {\n}\n");
    assert!(pack(&vertex, &fragment, 2).is_err());
  }

  #[test]
  fn unread_outputs_take_no_carrier() {
    let mut vertex = String::from("#version 450\n");
    for index in 0..6 {
      vertex
        .push_str(&format!("layout(location = {index}) out vec4 v{index};\n"));
    }
    vertex.push_str("void main() {\n}\n");
    let fragment =
      "#version 450\nlayout(location = 5) in vec4 v5;\nvoid main() {\n}\n";
    let (vertex, fragment) =
      pack(&vertex, fragment, 2).expect("packs").expect("needed");
    assert!(vertex.contains("vec4 v0;"), "{vertex}");
    assert!(!vertex.contains("_yzk_pack_1"), "{vertex}");
    assert!(vertex.contains("_yzk_pack_0.xyzw = v5;"), "{vertex}");
    assert!(fragment.contains("v5 = _yzk_pack_0.xyzw;"), "{fragment}");
  }
}

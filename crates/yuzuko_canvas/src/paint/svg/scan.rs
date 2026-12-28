//! External SVG resources reject the whole image. `data:` URLs are kept.

use yuzuko_image::SvgDecodeError;
use yuzuko_image::looks_like_svg;

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_DEPTH: u32 = 8;
const SVG_NS: &str = "http://www.w3.org/2000/svg";

pub(super) struct Scanned {
  pub fonts: Vec<(String, Vec<u8>)>,
  pub default_size: Option<usvg::Size>,
}

pub(super) fn scan(text: &str) -> Result<Scanned, SvgDecodeError> {
  let document = parse(text)?;
  let mut fonts = Vec::new();
  let mut budget = text.len();
  scan_children(document.root(), 0, &mut budget, &mut fonts)?;
  let root = document.root_element();
  check_root(root)?;
  let default_size = sizing(root)?;
  Ok(Scanned {
    fonts,
    default_size,
  })
}

/// The one place an SVG of the caller's is parsed: what walks the tree
/// recurses once for each level, so the depth is checked here.
#[allow(clippy::disallowed_methods)]
pub(super) fn parse(
  text: &str,
) -> Result<usvg::roxmltree::Document<'_>, SvgDecodeError> {
  let options = usvg::roxmltree::ParsingOptions {
    allow_dtd: true,
    ..usvg::roxmltree::ParsingOptions::default()
  };
  let document = usvg::roxmltree::Document::parse_with_options(text, options)
    .map_err(|_| SvgDecodeError::Corrupt)?;
  // The scan and usvg recurse once per level of elements.
  let mut pending = vec![(document.root(), 0usize)];
  while let Some((node, depth)) = pending.pop() {
    if depth > MAX_ELEMENT_DEPTH {
      return Err(SvgDecodeError::TooLarge);
    }
    pending.extend(node.children().map(|child| (child, depth + 1)));
  }
  Ok(document)
}

/// Deepest nesting of elements. `DECODE_STACK` holds this many levels.
const MAX_ELEMENT_DEPTH: usize = 1024;

fn check_root(
  root: usvg::roxmltree::Node<'_, '_>,
) -> Result<(), SvgDecodeError> {
  if !root.tag_name().name().eq_ignore_ascii_case("svg") {
    return Err(SvgDecodeError::Corrupt);
  }
  if let Some(namespace) = root.tag_name().namespace()
    && namespace != SVG_NS
  {
    return Err(SvgDecodeError::Corrupt);
  }
  Ok(())
}

fn sizing(
  root: usvg::roxmltree::Node<'_, '_>,
) -> Result<Option<usvg::Size>, SvgDecodeError> {
  let width_ok = specified(root.attribute("width"));
  let height_ok = specified(root.attribute("height"));
  let view_box = match root.attribute("viewBox") {
    Some(value) => match parse_view_box(value) {
      Some(size) => Some(size),
      None if width_ok && height_ok => None,
      None => return Err(SvgDecodeError::Corrupt),
    },
    None => None,
  };
  if view_box.is_none() && (!width_ok || !height_ok) {
    return Err(SvgDecodeError::Corrupt);
  }
  Ok(view_box.and_then(|(width, height)| usvg::Size::from_wh(width, height)))
}

fn specified(value: Option<&str>) -> bool {
  value.is_some_and(|value| {
    let value = value.trim();
    // `calc(50% - 10px)` is a percentage length even though it does not end
    // with `%`. Without a viewBox the root has no viewport to resolve it.
    !value.is_empty() && !value.contains('%')
  })
}

fn parse_view_box(value: &str) -> Option<(f32, f32)> {
  let mut numbers = Vec::new();
  for piece in value.split(|ch: char| ch.is_whitespace() || ch == ',') {
    if piece.is_empty() {
      continue;
    }
    numbers.push(piece.parse::<f32>().ok()?);
  }
  if numbers.len() != 4 {
    return None;
  }
  let width = numbers[2];
  let height = numbers[3];
  (width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0)
    .then_some((width, height))
}

fn scan_children(
  node: usvg::roxmltree::Node<'_, '_>,
  depth: u32,
  budget: &mut usize,
  fonts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), SvgDecodeError> {
  for child in node.children() {
    if child.is_element() {
      scan_element(child, depth, budget, fonts)?;
    } else if let Some(pi) = child.pi()
      && pi.target.eq_ignore_ascii_case("xml-stylesheet")
      && let Some(value) = pi.value
      && let Some(href) = pi_href(value)
    {
      accept(href, depth, budget, fonts)?;
    }
  }
  Ok(())
}

fn scan_element(
  node: usvg::roxmltree::Node<'_, '_>,
  depth: u32,
  budget: &mut usize,
  fonts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), SvgDecodeError> {
  let anchor = node.tag_name().name().eq_ignore_ascii_case("a");
  let style_element = node.tag_name().name().eq_ignore_ascii_case("style");
  for attribute in node.attributes() {
    let name = attribute.name();
    let value = attribute.value();
    if name.eq_ignore_ascii_case("style") || contains_url(value) {
      scan_css(value, depth, budget, fonts)?;
      continue;
    }
    if anchor {
      continue;
    }
    if name.eq_ignore_ascii_case("href") || name.eq_ignore_ascii_case("src") {
      accept(value, depth, budget, fonts)?;
    }
  }
  if style_element {
    let mut text = String::new();
    for child in node.children() {
      if let Some(value) = child.text() {
        text.push_str(value);
      }
    }
    scan_css(&text, depth, budget, fonts)?;
  }
  scan_children(node, depth, budget, fonts)
}

fn contains_url(value: &str) -> bool {
  value.to_ascii_lowercase().contains("url(")
}

fn accept(
  reference: &str,
  depth: u32,
  budget: &mut usize,
  fonts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), SvgDecodeError> {
  let value = reference.trim();
  if value.is_empty() || value.starts_with('#') {
    return Ok(());
  }
  if value.starts_with("//") {
    return Err(SvgDecodeError::External);
  }
  let Some(scheme) = scheme_of(value) else {
    return Err(SvgDecodeError::External);
  };
  if !scheme.eq_ignore_ascii_case("data") {
    return Err(SvgDecodeError::External);
  }
  accept_data(value, depth, budget, fonts)
}

fn scheme_of(value: &str) -> Option<&str> {
  let bytes = value.as_bytes();
  if !bytes.first()?.is_ascii_alphabetic() {
    return None;
  }
  let mut end = 1;
  while end < bytes.len()
    && (bytes[end].is_ascii_alphanumeric()
      || matches!(bytes[end], b'+' | b'-' | b'.'))
  {
    end += 1;
  }
  if bytes.get(end) != Some(&b':') {
    return None;
  }
  Some(&value[..end])
}

fn accept_data(
  value: &str,
  depth: u32,
  budget: &mut usize,
  fonts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), SvgDecodeError> {
  let processed =
    data_url::DataUrl::process(value).map_err(|_| SvgDecodeError::Corrupt)?;
  let (bytes, _) = processed
    .decode_to_vec()
    .map_err(|_| SvgDecodeError::Corrupt)?;
  *budget = budget
    .checked_add(bytes.len())
    .ok_or(SvgDecodeError::TooLarge)?;
  if *budget > MAX_BYTES {
    return Err(SvgDecodeError::TooLarge);
  }
  let mime = processed.mime_type();
  let svg = mime.matches("image", "svg+xml") || looks_like_svg(&bytes);
  let css = mime.matches("text", "css");
  if svg {
    if depth >= MAX_DEPTH {
      return Err(SvgDecodeError::TooLarge);
    }
    let text =
      std::str::from_utf8(&bytes).map_err(|_| SvgDecodeError::Corrupt)?;
    let document = parse(text)?;
    scan_children(document.root(), depth + 1, budget, fonts)?;
    return Ok(());
  }
  if css {
    if depth >= MAX_DEPTH {
      return Err(SvgDecodeError::TooLarge);
    }
    let text = String::from_utf8_lossy(&bytes);
    scan_css(&text, depth + 1, budget, fonts)?;
  }
  Ok(())
}

fn pi_href(value: &str) -> Option<&str> {
  let lower = value.to_ascii_lowercase();
  let index = lower.find("href=")?;
  let rest = value[index + 5..].trim_start();
  let quote = rest.chars().next()?;
  if quote != '"' && quote != '\'' {
    return None;
  }
  let rest = &rest[quote.len_utf8()..];
  let end = rest.find(quote)?;
  Some(&rest[..end])
}

fn scan_css(
  css: &str,
  depth: u32,
  budget: &mut usize,
  fonts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), SvgDecodeError> {
  let bytes = css.as_bytes();
  let mut index = 0;
  while index < bytes.len() {
    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
      index = skip_comment(bytes, index + 2);
      continue;
    }
    if starts_with_ignore(css, index, "url(") {
      index += 4;
      let (url, next) = read_url(css, index)?;
      accept(&url, depth, budget, fonts)?;
      index = next;
      continue;
    }
    if starts_with_ignore(css, index, "@import")
      && !ident_continue(bytes.get(index + 7).copied())
    {
      let next = skip_space(bytes, index + 7);
      if starts_with_ignore(css, next, "url(") {
        index = next;
        continue;
      }
      if let Some((url, after)) = read_quoted(css, next) {
        accept(&url, depth, budget, fonts)?;
        index = after;
        continue;
      }
      index += 7;
      continue;
    }
    index += 1;
  }
  collect_font_faces(css, fonts);
  Ok(())
}

fn collect_font_faces(css: &str, fonts: &mut Vec<(String, Vec<u8>)>) {
  let bytes = css.as_bytes();
  let mut index = 0;
  while index < bytes.len() {
    if bytes[index] == b'/' && bytes.get(index + 1) == Some(&b'*') {
      index = skip_comment(bytes, index + 2);
      continue;
    }
    if starts_with_ignore(css, index, "@font-face")
      && !ident_continue(bytes.get(index + 10).copied())
    {
      let next = skip_space(bytes, index + 10);
      if bytes.get(next) == Some(&b'{')
        && let Some((block, after)) = read_block(css, next + 1)
      {
        if let Some(face) = font_face(block) {
          fonts.push(face);
        }
        index = after;
        continue;
      }
      index = next;
      continue;
    }
    index += 1;
  }
}

fn font_face(block: &str) -> Option<(String, Vec<u8>)> {
  let family = declaration(block, "font-family")?;
  let family = first_family(&family)?;
  let src = declaration(block, "src")?;
  let bytes = first_data_url(&src)?;
  Some((family, bytes))
}

fn declaration(block: &str, name: &str) -> Option<String> {
  let bytes = block.as_bytes();
  let mut index = 0;
  let mut quote = 0u8;
  let mut depth = 0i32;
  while index < bytes.len() {
    let byte = bytes[index];
    if quote != 0 {
      index += 1;
      if byte == b'\\' && index < bytes.len() {
        index += 1;
      } else if byte == quote {
        quote = 0;
      }
      continue;
    }
    if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
      index = skip_comment(bytes, index + 2);
      continue;
    }
    match byte {
      b'"' | b'\'' => {
        quote = byte;
        index += 1;
        continue;
      }
      b'(' => {
        depth += 1;
        index += 1;
        continue;
      }
      b')' if depth > 0 => {
        depth -= 1;
        index += 1;
        continue;
      }
      _ => {}
    }
    if depth == 0
      && starts_with_ignore(block, index, name)
      && (index == 0 || !ident_continue(Some(bytes[index - 1])))
      && !ident_continue(bytes.get(index + name.len()).copied())
    {
      let mut next = skip_space(bytes, index + name.len());
      if bytes.get(next) == Some(&b':') {
        next = skip_space(bytes, next + 1);
        let end = declaration_end(bytes, next);
        return Some(block[next..end].trim().to_string());
      }
    }
    index += 1;
  }
  None
}

// A semicolon inside a string or function stays in the value, as in
// `url("data:font/ttf;base64,...")`.
fn declaration_end(bytes: &[u8], mut index: usize) -> usize {
  let mut quote = 0u8;
  let mut depth = 0i32;
  while index < bytes.len() {
    let byte = bytes[index];
    if quote != 0 {
      index += 1;
      if byte == b'\\' && index < bytes.len() {
        index += 1;
      } else if byte == quote {
        quote = 0;
      }
      continue;
    }
    if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
      index = skip_comment(bytes, index + 2);
      continue;
    }
    match byte {
      b'"' | b'\'' => {
        quote = byte;
        index += 1;
      }
      b'(' => {
        depth += 1;
        index += 1;
      }
      b')' if depth > 0 => {
        depth -= 1;
        index += 1;
      }
      b';' if depth == 0 => return index,
      _ => index += 1,
    }
  }
  index
}

fn first_family(value: &str) -> Option<String> {
  let mut piece = String::new();
  let mut quote = 0u8;
  for byte in value.bytes() {
    if quote != 0 {
      if byte == quote {
        quote = 0;
      } else {
        piece.push(byte as char);
      }
      continue;
    }
    match byte {
      b'"' | b'\'' => quote = byte,
      b',' => break,
      _ => piece.push(byte as char),
    }
  }
  let piece = piece.trim();
  if piece.is_empty() {
    None
  } else {
    Some(piece.to_string())
  }
}

fn first_data_url(src: &str) -> Option<Vec<u8>> {
  let bytes = src.as_bytes();
  let mut index = 0;
  while index < bytes.len() {
    if starts_with_ignore(src, index, "url(") {
      let (url, next) = read_url(src, index + 4).ok()?;
      if scheme_of(url.trim())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data"))
      {
        return data_url::DataUrl::process(url.trim())
          .ok()
          .and_then(|url| url.decode_to_vec().ok())
          .map(|(bytes, _)| bytes);
      }
      index = next;
      continue;
    }
    index += 1;
  }
  None
}

fn read_url(
  css: &str,
  mut index: usize,
) -> Result<(String, usize), SvgDecodeError> {
  let bytes = css.as_bytes();
  index = skip_space(bytes, index);
  if index >= bytes.len() {
    return Err(SvgDecodeError::Corrupt);
  }
  if bytes[index] == b'"' || bytes[index] == b'\'' {
    let (url, next) = read_quoted(css, index).ok_or(SvgDecodeError::Corrupt)?;
    let next = skip_space(bytes, next);
    if bytes.get(next) != Some(&b')') {
      return Err(SvgDecodeError::Corrupt);
    }
    return Ok((url, next + 1));
  }
  let start = index;
  while index < bytes.len() && bytes[index] != b')' {
    index += 1;
  }
  if index >= bytes.len() {
    return Err(SvgDecodeError::Corrupt);
  }
  Ok((css[start..index].trim().to_string(), index + 1))
}

fn read_quoted(css: &str, index: usize) -> Option<(String, usize)> {
  let bytes = css.as_bytes();
  let quote = *bytes.get(index)?;
  if quote != b'"' && quote != b'\'' {
    return None;
  }
  let mut next = index + 1;
  let mut value = String::new();
  while next < bytes.len() {
    let byte = bytes[next];
    next += 1;
    if byte == b'\\' && next < bytes.len() {
      value.push(bytes[next] as char);
      next += 1;
      continue;
    }
    if byte == quote {
      return Some((value, next));
    }
    value.push(byte as char);
  }
  None
}

fn read_block(css: &str, mut index: usize) -> Option<(&str, usize)> {
  let bytes = css.as_bytes();
  let start = index;
  let mut depth = 1i32;
  let mut quote = 0u8;
  while index < bytes.len() {
    let byte = bytes[index];
    if quote != 0 {
      index += 1;
      if byte == b'\\' {
        index += 1;
        continue;
      }
      if byte == quote {
        quote = 0;
      }
      continue;
    }
    if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
      index = skip_comment(bytes, index + 2);
      continue;
    }
    match byte {
      b'"' | b'\'' => {
        quote = byte;
        index += 1;
      }
      b'{' => {
        depth += 1;
        index += 1;
      }
      b'}' => {
        depth -= 1;
        index += 1;
        if depth == 0 {
          return Some((&css[start..index - 1], index));
        }
      }
      _ => index += 1,
    }
  }
  None
}

fn skip_comment(bytes: &[u8], mut index: usize) -> usize {
  while index + 1 < bytes.len() {
    if bytes[index] == b'*' && bytes[index + 1] == b'/' {
      return index + 2;
    }
    index += 1;
  }
  bytes.len()
}

fn skip_space(bytes: &[u8], mut index: usize) -> usize {
  while index < bytes.len() && bytes[index].is_ascii_whitespace() {
    index += 1;
  }
  index
}

fn starts_with_ignore(text: &str, index: usize, needle: &str) -> bool {
  let Some(slice) = text.get(index..index + needle.len()) else {
    return false;
  };
  slice.eq_ignore_ascii_case(needle)
}

fn ident_continue(byte: Option<u8>) -> bool {
  byte.is_some_and(|byte| {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
  })
}

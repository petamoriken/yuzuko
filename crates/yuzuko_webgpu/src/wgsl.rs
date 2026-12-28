//! The one place a shader of the caller's is parsed. naga and its writers
//! recurse along a chain, so the length of a chain is checked first.

/// Longest chain a shader may hold. `SHADER_STACK` holds this many levels, and
/// the parse alone runs on a script thread's stack.
const MAX_CHAIN: usize = 1024;

pub(crate) fn within_limit(source: &str) -> bool {
  longest_chain(source) <= MAX_CHAIN
}

#[allow(clippy::disallowed_methods)]
pub(crate) fn parse(source: &str) -> Option<naga::Module> {
  if !within_limit(source) {
    return None;
  }
  naga::front::wgsl::parse_str(source).ok()
}

fn is_line_break(c: char) -> bool {
  matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// WGSL also skips the two direction marks.
fn is_blank(c: char) -> bool {
  c.is_whitespace() || matches!(c, '\u{200e}' | '\u{200f}')
}

fn is_word(c: char) -> bool {
  c.is_alphanumeric() || c == '_'
}

/// The most binary operators, member accesses, and stacked unary operators
/// between two of `;{}`, plus the `else` arms of the `if` statements that are
/// open there. Comments are not read.
fn longest_chain(source: &str) -> usize {
  let mut longest = 0;
  let mut chain = 0;
  // `else` arms at each brace depth, and their sum.
  let mut arms = vec![0usize];
  let mut open_arms = 0;
  // Whether the last token ends a block, ends an operand (which makes `-`
  // binary), is part of a number, or is a unary operator.
  let mut closed = false;
  let mut operand = false;
  let mut number = false;
  let mut unary = false;
  let mut chars = source.chars().peekable();
  while let Some(c) = chars.next() {
    if is_blank(c) {
      number = false;
      continue;
    }
    if c == '/' && chars.next_if_eq(&'/').is_some() {
      while chars.next_if(|&c| !is_line_break(c)).is_some() {}
      continue;
    }
    if c == '/' && chars.next_if_eq(&'*').is_some() {
      // Block comments nest.
      let mut depth = 1;
      while depth > 0 {
        match chars.next() {
          Some('*') if chars.next_if_eq(&'/').is_some() => depth -= 1,
          Some('/') if chars.next_if_eq(&'*').is_some() => depth += 1,
          Some(_) => {}
          None => break,
        }
      }
      continue;
    }
    let after_block = std::mem::replace(&mut closed, false);
    let mut is_else = false;
    let was_unary = std::mem::replace(&mut unary, false);
    if is_word(c) {
      let mut word = String::from(c);
      while let Some(next) = chars.next_if(|&c| is_word(c)) {
        word.push(next);
      }
      is_else = word == "else";
      number = c.is_ascii_digit() && (number || !operand);
      operand = !is_else;
    }
    if is_else {
      if let Some(count) = arms.last_mut() {
        *count += 1;
        open_arms += 1;
      }
    } else if after_block && let Some(count) = arms.last_mut() {
      open_arms -= std::mem::take(count);
    }
    match c {
      ';' => {
        chain = 0;
        operand = false;
      }
      '{' => {
        chain = 0;
        operand = false;
        arms.push(0);
      }
      '}' => {
        chain = 0;
        operand = false;
        closed = true;
        if arms.len() > 1 {
          open_arms -= arms.pop().unwrap_or(0);
        }
      }
      '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '.' | '!' | '~' => {
        // The point of a number is not an access, and `!` after an operand
        // begins `!=`.
        let point = c == '.' && number;
        let binary = operand && !point && !matches!(c, '!' | '~');
        unary = !operand && matches!(c, '-' | '*' | '&' | '!' | '~');
        if binary || (unary && was_unary) {
          chain += 1;
        }
        operand = point;
      }
      c if is_word(c) => {}
      c => {
        number = false;
        operand = c == ')' || c == ']';
      }
    }
    longest = longest.max(chain + open_arms);
  }
  longest
}

#[cfg(test)]
mod tests {
  use super::*;

  fn refused(source: &str) -> bool {
    !within_limit(source)
  }

  #[test]
  fn counts_every_kind_of_chain() {
    let long = MAX_CHAIN + 2;
    for source in [
      format!("let x = a{};", " + a".repeat(long)),
      format!("let x = v{};", ".x".repeat(long)),
      format!("let x = {}a;", "- ".repeat(long)),
      format!("let x = {}a;", "!".repeat(long)),
      format!("let x = {}a;", "-\u{200e}".repeat(long)),
      format!("if a {{}} {}", "else if a { b(); } ".repeat(long)),
      format!("let x = a{};", " + /* ; */ a // {{\n".repeat(long)),
      format!("// c\u{2028}let x = a{};", "+a".repeat(long)),
    ] {
      assert!(refused(&source), "{}", &source[..40]);
    }
  }

  #[test]
  fn leaves_ordinary_shaders_alone() {
    let many = 4 * MAX_CHAIN;
    for source in [
      format!("//{}\n/* /* {} */ */", "-".repeat(many), ".".repeat(many)),
      format!("let x = array({});", "-1.5, ".repeat(many)),
      format!("let x = array({});", "vec2(-1.0, .5), ".repeat(many)),
      format!(
        "fn f() {{ {} }}",
        "if a { b(); } else { c(); } ".repeat(many)
      ),
      format!("fn f() {{ {} }}", "x = -a + !b; ".repeat(many)),
    ] {
      assert!(!refused(&source), "{}", &source[..40]);
    }
  }
}

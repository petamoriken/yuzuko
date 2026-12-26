//! TypeScript erasure. JavaScript syntax is left alone.
//!
//! Types are blanked in place, so positions do not move. `--transform-types`
//! also accepts the syntax blanking cannot remove, and only a source that
//! uses it is printed again.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer, TypeScriptOptions};

use crate::RuntimeError;
use crate::loader::strip::{StripError, strip};

static TRANSFORM_TYPES: AtomicBool = AtomicBool::new(false);

/// Accepts `enum` and the other TypeScript syntax that has runtime code, in
/// every realm of this process. Call it before a module loads.
pub fn set_transform_types(enabled: bool) {
  TRANSFORM_TYPES.store(enabled, Ordering::Relaxed);
}

/// Erases TypeScript syntax from one REPL chunk. The chunk is a script.
pub fn erase_repl(source: &str) -> Result<String, String> {
  // A module parse accepts top-level `await`. The chunk is still not
  // evaluated as a module.
  let source_type = SourceType::default()
    .with_typescript(true)
    .with_module(true);
  let transform = TRANSFORM_TYPES.load(Ordering::Relaxed);
  erase(Path::new("repl.ts"), source, source_type, transform).map_err(|error| {
    match error {
      StripError::Syntax(message) => message,
      StripError::Unsupported(error) => error.to_string(),
    }
  })
}

pub fn prepare_source(
  path: &Path,
  source: &str,
) -> Result<String, RuntimeError> {
  let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
  if matches!(extension, "tsx" | "jsx") {
    return Err(RuntimeError::message(format!(
      "{}: JSX is not supported",
      path.display()
    )));
  }
  if !matches!(extension, "ts" | "mts") {
    return Ok(source.to_string());
  }

  let source_type = SourceType::from_path(path).map_err(|err| {
    RuntimeError::message(format!("{}: {err}", path.display()))
  })?;
  let transform = TRANSFORM_TYPES.load(Ordering::Relaxed);
  erase(path, source, source_type, transform).map_err(|error| {
    RuntimeError::message(match error {
      StripError::Syntax(message) => format!("{}: {message}", path.display()),
      StripError::Unsupported(error) => format!("{}:{error}", path.display()),
    })
  })
}

fn erase(
  path: &Path,
  source: &str,
  source_type: SourceType,
  transform: bool,
) -> Result<String, StripError> {
  match strip(source, source_type) {
    Err(StripError::Unsupported(error)) if transform && error.transformable => {
      transform_types(path, source, source_type).map_err(StripError::Syntax)
    }
    result => result,
  }
}

fn transform_types(
  path: &Path,
  source: &str,
  source_type: SourceType,
) -> Result<String, String> {
  let allocator = Allocator::default();
  let parsed = Parser::new(&allocator, source, source_type).parse();
  if let Some(error) = parsed.diagnostics.first() {
    return Err(error.to_string());
  }
  let mut program = parsed.program;
  let scoping = SemanticBuilder::new()
    .with_check_syntax_error(true)
    // The transformer panics on an `enum` without these values.
    .with_enum_eval(true)
    .build(&program)
    .semantic
    .into_scoping();
  let options = TransformOptions {
    typescript: TypeScriptOptions {
      // Blanking keeps every import that is not marked `type`, and one more
      // `enum` in a file must not change which modules it loads.
      only_remove_type_imports: true,
      allow_namespaces: true,
      ..TypeScriptOptions::default()
    },
    ..TransformOptions::default()
  };
  let transformed = Transformer::new(&allocator, path, &options)
    .build_with_scoping(scoping, &mut program);
  if let Some(error) = transformed.diagnostics.first() {
    return Err(error.to_string());
  }
  Ok(Codegen::new().build(&program).code)
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use oxc_allocator::Allocator;
  use oxc_parser::Parser;
  use oxc_span::SourceType;

  use super::{StripError, erase};

  fn run(source: &str, transform: bool) -> Result<String, String> {
    erase(Path::new("a.ts"), source, SourceType::ts(), transform).map_err(
      |error| match error {
        StripError::Syntax(message) => format!("syntax: {message}"),
        StripError::Unsupported(error) => error.to_string(),
      },
    )
  }

  fn stripped(source: &str) -> String {
    let out = run(source, false).unwrap_or_else(|e| panic!("{source}\n{e}"));
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &out, SourceType::mjs()).parse();
    assert!(
      parsed.diagnostics.is_empty(),
      "{source}\n{out}\n{:?}",
      parsed.diagnostics
    );
    let widths = |text: &str| {
      text
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .map(|line| line.encode_utf16().count())
        .collect::<Vec<_>>()
    };
    assert_eq!(widths(source), widths(&out), "{source}\n{out}");
    out
  }

  /// Compares the code without the spaces that replaced the types.
  fn check(source: &str, expected: &str) {
    let out = stripped(source);
    let dense = |text: &str| {
      text
        .split([' ', '\n'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    };
    assert_eq!(dense(&out), expected, "{source}\n{out}");
  }

  #[test]
  fn blanks_keep_columns() {
    assert_eq!(
      stripped("const x: number = 1 as any; x!.y;"),
      "const x         = 1       ; x .y;"
    );
    assert_eq!(
      stripped("let a: '\u{1f600}é' = f();\r\nb;"),
      "let a        = f();\r\nb;"
    );
    // Untouched code is copied, including comments and formatting.
    let plain = "// c\nlet  a = {b:1,}\n\n;`${ a }`";
    assert_eq!(stripped(plain), plain);
  }

  #[test]
  fn blanks_declarations_and_annotations() {
    check("interface A { x: 1 }", ";");
    check("export type A<T> = T[]; a", "; a");
    check("declare const x: 1; declare enum E { A }", "; ;");
    check("declare global { var x: 1 }", ";");
    check("export declare class A { x: 1 }", ";");
    check("export default interface A {}", ";");
    check("namespace A { export type B = 1; namespace C {} }", ";");
    check(
      "function f(a: 1): void;\nfunction f(this: A, a?: 1, ...b: 2[]): void {}",
      "; function f( a , ...b ) {}",
    );
    check("function f(this: A) {}", "function f( ) {}");
    check("let x!: T, { y }: Y = z;", "let x , { y } = z;");
    check("try {} catch (e: unknown) {}", "try {} catch (e ) {}");
    check("for (const x of y as T[]) {}", "for (const x of y ) {}");
    check(
      "f<T>(1); new A<T>(); t<T>`x`; a?.b!.c; g?.<T>()",
      "f (1); new A (); t `x`; a?.b .c; g?. ()",
    );
    check("const f = g<string>;", "const f = g ;");
    check("(a as any) = 1; (b satisfies T);", "(a ) = 1; (b );");
    check("[a as any, b!] = c", "[a , b ] = c");
  }

  #[test]
  fn blanks_type_only_modules() {
    check("import type { A } from 'a';", ";");
    check(
      "import { type A, b, type C } from 'a';",
      "import { b, } from 'a';",
    );
    check("import { type A } from 'a';", "import { } from 'a';");
    check("export type { A } from 'a'; export type * from 'b';", "; ;");
    check("let b; export { type A, b };", "let b; export { b };");
    // An import without `type` is a value, even when nothing reads it.
    check("import { A } from 'a';", "import { A } from 'a';");
  }

  #[test]
  fn blanks_class_members() {
    check(
      "abstract class A<T> extends B<T> implements C, D<T> { }",
      "class A extends B { }",
    );
    check(
      "export default abstract class {}",
      "export default class {}",
    );
    check(
      "class A { private static readonly x?: 1 = 1; protected get y(): 1 { return 1 } }",
      "class A { ; static x = 1; ; get y() { return 1 } }",
    );
    check(
      "class A { [k: string]: 1; declare x: 1; f(): void; f() {} g?() {} [h]!: 1 }",
      "class A { ; ; ; f() {} g () {} [h] ; }",
    );
    check(
      "abstract class A { abstract x: 1; abstract f(): void; constructor(x: 1) {} }",
      "class A { ; ; constructor(x ) {} }",
    );
    check(
      "class A { readonly; private }",
      "class A { readonly; private }",
    );
  }

  /// Each erased part was what ended the previous line.
  #[test]
  fn blanks_do_not_join_lines() {
    check("let x = a\ntype T = 1\n(b)", "let x = a ; (b)");
    check("let x = a as T\n(b)", "let x = a ; (b)");
    check("let x = a satisfies T\n[b]", "let x = a ; [b]");
    check(
      "class A { x = 1 as T\n[y] = 2 }",
      "class A { x = 1 ; [y] = 2 }",
    );
    check(
      "class A { x = 1\nprivate [y] = 2 }",
      "class A { x = 1 ; [y] = 2 }",
    );
    check(
      "class A { x = 1\npublic *y() {} }",
      "class A { x = 1 ; *y() {} }",
    );
    check("class A { get: T\ny() {} }", "class A { get ; y() {} }");
    check("if (a) b as T\nelse c", "if (a) b ; else c");
  }

  #[test]
  fn arrows_keep_their_parentheses_on_the_line() {
    check(
      "const f = (a): {\n} => a",
      "const f = (a )=> a".replace(")=>", ") =>").as_str(),
    );
    check("const f = (a)\n: T => a", "const f = (a ) => a");
    check(
      "const f = async <\nT\n>(a: T) => a",
      "const f = async ( a ) => a",
    );
    check(
      "function f() { return <\nT,\n>(a) => a }",
      "function f() { return ( a) => a }",
    );
    check("const f = <T,>(a: T): a is 1 => a", "const f = (a ) => a");
  }

  #[test]
  fn runtime_syntax_needs_the_transform() {
    for (source, what) in [
      ("\n  enum E { A }", "enum"),
      ("\n  const enum E { A }", "enum"),
      ("\n  export enum E { A }", "enum"),
      (
        "\n  namespace N { export const a = 1 }",
        "namespace with runtime code",
      ),
      ("\n  import A = B.C;", "import alias"),
      ("\n  <T>a;", "angle-bracket type assertion"),
    ] {
      let error = run(source, false).expect_err(source);
      assert!(
        error.starts_with("2:3: ") || source.contains("export enum"),
        "{error}"
      );
      assert!(
        error.contains(&format!("TypeScript {what} is not supported")),
        "{error}"
      );
      assert!(error.contains("--transform-types"), "{error}");
      run(source, true).expect(source);
    }
    let source = "class A { constructor(private x: 1) {} }";
    let error = run(source, false).expect_err(source);
    assert!(error.starts_with("1:23: "), "{error}");
    assert!(error.contains("parameter property"), "{error}");
    let out = run(source, true).expect(source);
    assert!(out.contains("this.x = x"), "{out}");

    // The parser rejects an assertion whose erasure would regroup operands.
    assert!(run("a + b as T * c;", false).is_err());
    check("a * b as T + c;", "a * b + c;");
  }

  #[test]
  fn commonjs_syntax_has_no_flag() {
    for source in ["import a = require('a');", "export = a;"] {
      for transform in [false, true] {
        let error = run(source, transform).expect_err(source);
        assert!(error.contains("is not supported."), "{error}");
        assert!(!error.contains("--transform-types"), "{error}");
      }
    }
  }

  #[test]
  fn the_transform_leaves_erasable_sources_in_place() {
    let source = "import { A } from 'a';\nconst x: A = 1;\n";
    assert_eq!(run(source, true), run(source, false));
    // The same imports survive when the file is printed again.
    let out = run("import { A } from 'a'; enum E { B }", true).expect("enum");
    assert!(out.contains("import { A }"), "{out}");
  }
}

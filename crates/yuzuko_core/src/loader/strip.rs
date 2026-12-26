//! Blanks TypeScript syntax in place.
//!
//! Every erased UTF-16 code unit becomes one space and every line terminator
//! stays, so the output has the line and column of each remaining token.
//! V8 reports those positions, and no source map is needed.

use oxc_allocator::Allocator;
use oxc_ast::ast::{
  AccessorPropertyType, ArrowFunctionExpression, Class, ClassElement,
  Declaration, Decorator, ExportDefaultDeclarationKind, ExportSpecifier,
  FormalParameter, Function, ImportOrExportKind, ImportSpecifier,
  MethodDefinitionType, PropertyDefinitionType, PropertyKey, Statement,
  TSAsExpression, TSClassImplements, TSImportEqualsDeclaration,
  TSInstantiationExpression, TSModuleReference, TSNamespaceDeclaration,
  TSNamespaceDeclarationBody, TSNonNullExpression, TSSatisfiesExpression,
  TSThisParameter, TSTypeAnnotation, TSTypeAssertion,
  TSTypeParameterDeclaration, TSTypeParameterInstantiation, VariableDeclarator,
};
use oxc_ast_visit::{Visit, walk};
use oxc_parser::config::TokensParserConfig;
use oxc_parser::{Kind, Parser, Token};
use oxc_span::{GetSpan, SourceType, Span};

pub(super) enum StripError {
  Syntax(String),
  Unsupported(Unsupported),
}

/// Syntax that blanking cannot remove.
pub(super) struct Unsupported {
  what: &'static str,
  line: usize,
  column: usize,
  /// `--transform-types` accepts it.
  pub(super) transformable: bool,
}

impl std::fmt::Display for Unsupported {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let Self {
      what, line, column, ..
    } = self;
    if self.transformable {
      write!(
        f,
        "{line}:{column}: TypeScript {what} is not supported in strip-only mode. Pass --transform-types to transform it."
      )
    } else {
      write!(f, "{line}:{column}: TypeScript {what} is not supported.")
    }
  }
}

pub(super) fn strip(
  source: &str,
  source_type: SourceType,
) -> Result<String, StripError> {
  let allocator = Allocator::default();
  let parsed = Parser::new(&allocator, source, source_type)
    .with_config(TokensParserConfig)
    .parse();
  if let Some(error) = parsed.diagnostics.first() {
    return Err(StripError::Syntax(error.to_string()));
  }
  let mut stripper = Stripper {
    source,
    tokens: &parsed.tokens,
    blanks: Vec::new(),
    puts: Vec::new(),
    blanked_to: 0,
    unsupported: None,
  };
  stripper.visit_program(&parsed.program);
  match stripper.unsupported {
    Some((offset, what, transformable)) => {
      let (line, column) = position(source, offset);
      Err(StripError::Unsupported(Unsupported {
        what,
        line,
        column,
        transformable,
      }))
    }
    None => Ok(render(source, stripper.blanks, stripper.puts)),
  }
}

/// One-based line, and one-based column in UTF-16 code units.
fn position(source: &str, offset: u32) -> (usize, usize) {
  let mut line = 1;
  let mut column = 1;
  let mut previous = '\0';
  for ch in source[..offset as usize].chars() {
    if ch == '\n' && previous == '\r' {
      // The carriage return already started this line.
    } else if is_line_terminator(ch) {
      line += 1;
      column = 1;
    } else {
      column += ch.len_utf16();
    }
    previous = ch;
  }
  (line, column)
}

fn is_line_terminator(ch: char) -> bool {
  matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn render(
  source: &str,
  mut blanks: Vec<Span>,
  mut puts: Vec<(u32, char)>,
) -> String {
  blanks.sort_unstable_by_key(|span| span.start);
  puts.sort_unstable();
  let mut puts = puts.into_iter().peekable();
  let mut out = String::with_capacity(source.len());
  let mut copied = 0;
  for span in blanks {
    let start = (span.start as usize).max(copied);
    let end = span.end as usize;
    if end <= start {
      continue;
    }
    out.push_str(&source[copied..start]);
    for (index, ch) in source[start..end].char_indices() {
      // A replacement always lands on a blanked character.
      let at = start + index;
      let mut replacement = None;
      while let Some((_, put)) =
        puts.next_if(|(offset, _)| (*offset as usize) < at + ch.len_utf8())
      {
        replacement = Some(put);
      }
      if is_line_terminator(ch) {
        out.push(ch);
        continue;
      }
      out.push(replacement.unwrap_or(' '));
      if ch.len_utf16() == 2 {
        out.push(' ');
      }
    }
    copied = end;
  }
  out.push_str(&source[copied..]);
  out
}

struct Stripper<'s, 't> {
  source: &'s str,
  tokens: &'t [Token],
  blanks: Vec<Span>,
  /// Characters written over a blanked one, by source offset.
  puts: Vec<(u32, char)>,
  /// The furthest end of any blank.
  blanked_to: u32,
  unsupported: Option<(u32, &'static str, bool)>,
}

impl Stripper<'_, '_> {
  fn blank(&mut self, start: u32, end: u32) {
    if start < end {
      self.blanks.push(Span::new(start, end));
      self.blanked_to = self.blanked_to.max(end);
    }
  }

  /// Blanks a whole statement or class element. The semicolon keeps an
  /// unterminated predecessor from continuing into the code that follows.
  fn erase(&mut self, span: Span) {
    self.blank(span.start, span.end);
    self.puts.push((span.start, ';'));
  }

  /// Ends a statement or field whose own end was blanked. The erased type
  /// may be what kept the next line from continuing the expression.
  fn terminate(&mut self, end: u32) {
    if self.blanked_to == end {
      self.puts.push((end - 1, ';'));
    }
  }

  fn fail(&mut self, span: Span, what: &'static str, transformable: bool) {
    if self.unsupported.is_none() {
      self.unsupported = Some((span.start, what, transformable));
    }
  }

  fn token_index(&self, offset: u32) -> usize {
    self.tokens.partition_point(|token| token.start() < offset)
  }

  fn token_from(&self, offset: u32) -> Option<&Token> {
    self.tokens.get(self.token_index(offset))
  }

  fn token_before(&self, offset: u32) -> Option<&Token> {
    self.tokens.get(self.token_index(offset).checked_sub(1)?)
  }

  /// Blanks `?` or `!` when it is the first token from `offset`.
  fn blank_mark(&mut self, offset: u32) {
    if let Some(token) = self.token_from(offset)
      && matches!(token.kind(), Kind::Question | Kind::Bang)
    {
      let (start, end) = (token.start(), token.end());
      self.blank(start, end);
    }
  }

  /// Blanks a list item and the comma after it.
  fn blank_item(&mut self, span: Span) {
    let end = match self.token_from(span.end) {
      Some(token) if token.kind() == Kind::Comma => token.end(),
      _ => span.end,
    };
    self.blank(span.start, end);
  }

  fn has_line_terminator(&self, start: u32, end: u32) -> bool {
    self.source[start as usize..end as usize].contains(is_line_terminator)
  }

  /// Blanks the statement when it has no runtime meaning.
  fn erase_statement(&mut self, statement: &Statement<'_>) -> bool {
    let erased = match statement {
      Statement::ImportDeclaration(it) => {
        it.import_kind == ImportOrExportKind::Type
      }
      Statement::ExportAllDeclaration(it) => {
        it.export_kind == ImportOrExportKind::Type
      }
      Statement::ExportNamedDeclaration(it) => {
        it.export_kind == ImportOrExportKind::Type
      }
      Statement::ExportFromDeclaration(it) => {
        it.export_kind == ImportOrExportKind::Type
      }
      Statement::ExportDeclaration(it) => is_type_only(&it.declaration),
      Statement::ExportDefaultDeclaration(it) => match &it.declaration {
        ExportDefaultDeclarationKind::TSInterfaceDeclaration(_) => true,
        ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
          is_bodiless(function)
        }
        _ => false,
      },
      Statement::TSNamespaceExportDeclaration(_) => true,
      _ => statement.as_declaration().is_some_and(is_type_only),
    };
    if erased {
      self.erase(statement.span());
    }
    erased
  }

  /// Blanks modifiers that come before the name of a class element.
  fn blank_modifiers(
    &mut self,
    element: Span,
    key: &PropertyKey<'_>,
    decorators: &[Decorator<'_>],
  ) {
    let first = self.token_index(element.start);
    let last = self.token_index(key.span().start);
    let tokens = self.tokens;
    for (index, token) in tokens[first..last].iter().enumerate() {
      let decorated = decorators.iter().any(|decorator| {
        decorator.span.start <= token.start()
          && token.end() <= decorator.span.end
      });
      if decorated
        || !matches!(
          token.kind(),
          Kind::Public
            | Kind::Private
            | Kind::Protected
            | Kind::Readonly
            | Kind::Override
        )
      {
        continue;
      }
      self.blank(token.start(), token.end());
      if index == 0 {
        // The modifier may be what ended an unterminated field.
        self.puts.push((token.start(), ';'));
      }
    }
  }

  fn blank_member_mark(&mut self, key: &PropertyKey<'_>, computed: bool) {
    let mut offset = key.span().end;
    if computed
      && let Some(token) = self.token_from(offset)
      && token.kind() == Kind::RBrack
    {
      offset = token.end();
    }
    self.blank_mark(offset);
  }
}

fn is_bodiless(function: &Function<'_>) -> bool {
  function.declare || function.body.is_none()
}

fn is_type_only(declaration: &Declaration<'_>) -> bool {
  match declaration {
    Declaration::VariableDeclaration(it) => it.declare,
    Declaration::FunctionDeclaration(it) => is_bodiless(it),
    Declaration::ClassDeclaration(it) => it.declare,
    Declaration::TSTypeAliasDeclaration(_)
    | Declaration::TSInterfaceDeclaration(_)
    | Declaration::TSExternalModuleDeclaration(_)
    | Declaration::TSGlobalDeclaration(_) => true,
    Declaration::TSEnumDeclaration(it) => it.declare,
    Declaration::TSNamespaceDeclaration(it) => {
      it.declare || !is_instantiated(it)
    }
    Declaration::TSImportEqualsDeclaration(it) => {
      it.import_kind == ImportOrExportKind::Type
    }
  }
}

/// Whether the namespace creates an object at run time.
fn is_instantiated(namespace: &TSNamespaceDeclaration<'_>) -> bool {
  match &namespace.body {
    TSNamespaceDeclarationBody::TSNamespaceDeclaration(inner) => {
      is_instantiated(inner)
    }
    TSNamespaceDeclarationBody::TSModuleBlock(block) => {
      block.body.iter().any(|statement| {
        let declaration = match statement {
          Statement::ExportDeclaration(it) => Some(&it.declaration),
          _ => statement.as_declaration(),
        };
        match declaration {
          Some(
            Declaration::TSTypeAliasDeclaration(_)
            | Declaration::TSInterfaceDeclaration(_),
          ) => false,
          Some(Declaration::TSNamespaceDeclaration(inner)) => {
            is_instantiated(inner)
          }
          _ => true,
        }
      })
    }
  }
}

impl<'a> Visit<'a> for Stripper<'_, '_> {
  fn visit_statement(&mut self, statement: &Statement<'a>) {
    if self.unsupported.is_some() || self.erase_statement(statement) {
      return;
    }
    walk::walk_statement(self, statement);
    if matches!(
      statement,
      Statement::ExpressionStatement(_)
        | Statement::VariableDeclaration(_)
        | Statement::ReturnStatement(_)
        | Statement::ThrowStatement(_)
        | Statement::ExportDeclaration(_)
        | Statement::ExportDefaultDeclaration(_)
    ) {
      self.terminate(statement.span().end);
    }
  }

  fn visit_ts_enum_declaration(
    &mut self,
    it: &oxc_ast::ast::TSEnumDeclaration<'a>,
  ) {
    self.fail(it.span, "enum", true);
  }

  fn visit_ts_namespace_declaration(
    &mut self,
    it: &TSNamespaceDeclaration<'a>,
  ) {
    self.fail(it.span, "namespace with runtime code", true);
  }

  fn visit_ts_import_equals_declaration(
    &mut self,
    it: &TSImportEqualsDeclaration<'a>,
  ) {
    match it.module_reference {
      TSModuleReference::ExternalModuleReference(_) => {
        self.fail(it.span, "import = require()", false);
      }
      _ => self.fail(it.span, "import alias", true),
    }
  }

  fn visit_ts_export_assignment(
    &mut self,
    it: &oxc_ast::ast::TSExportAssignment<'a>,
  ) {
    self.fail(it.span, "export assignment", false);
  }

  fn visit_ts_type_assertion(&mut self, it: &TSTypeAssertion<'a>) {
    self.fail(it.span, "angle-bracket type assertion", true);
  }

  fn visit_import_specifier(&mut self, it: &ImportSpecifier<'a>) {
    if it.import_kind == ImportOrExportKind::Type {
      self.blank_item(it.span);
    }
  }

  fn visit_export_specifier(&mut self, it: &ExportSpecifier<'a>) {
    if it.export_kind == ImportOrExportKind::Type {
      self.blank_item(it.span);
    }
  }

  fn visit_ts_type_annotation(&mut self, it: &TSTypeAnnotation<'a>) {
    self.blank(it.span.start, it.span.end);
  }

  fn visit_ts_type_parameter_declaration(
    &mut self,
    it: &TSTypeParameterDeclaration<'a>,
  ) {
    self.blank(it.span.start, it.span.end);
  }

  fn visit_ts_type_parameter_instantiation(
    &mut self,
    it: &TSTypeParameterInstantiation<'a>,
  ) {
    self.blank(it.span.start, it.span.end);
  }

  fn visit_ts_this_parameter(&mut self, it: &TSThisParameter<'a>) {
    self.blank_item(it.span);
  }

  fn visit_ts_as_expression(&mut self, it: &TSAsExpression<'a>) {
    self.visit_expression(&it.expression);
    self.blank(it.expression.span().end, it.span.end);
  }

  fn visit_ts_satisfies_expression(&mut self, it: &TSSatisfiesExpression<'a>) {
    self.visit_expression(&it.expression);
    self.blank(it.expression.span().end, it.span.end);
  }

  fn visit_ts_non_null_expression(&mut self, it: &TSNonNullExpression<'a>) {
    self.visit_expression(&it.expression);
    self.blank(it.expression.span().end, it.span.end);
  }

  fn visit_ts_instantiation_expression(
    &mut self,
    it: &TSInstantiationExpression<'a>,
  ) {
    self.visit_expression(&it.expression);
    self.blank(it.expression.span().end, it.span.end);
  }

  fn visit_variable_declarator(&mut self, it: &VariableDeclarator<'a>) {
    if it.definite {
      self.blank_mark(it.id.span().end);
    }
    walk::walk_variable_declarator(self, it);
  }

  fn visit_formal_parameter(&mut self, it: &FormalParameter<'a>) {
    if it.accessibility.is_some() || it.readonly || it.r#override {
      self.fail(it.span, "parameter property", true);
      return;
    }
    if it.optional {
      self.blank_mark(it.pattern.span().end);
    }
    walk::walk_formal_parameter(self, it);
  }

  /// `=>` must stay on the line of `)`, and `(` on the line of a preceding
  /// `async` or `return`. A type that spans lines sits between them, so the
  /// parenthesis moves to the far side of it.
  fn visit_arrow_function_expression(
    &mut self,
    it: &ArrowFunctionExpression<'a>,
  ) {
    walk::walk_arrow_function_expression(self, it);
    if let Some(types) = &it.type_parameters
      && let Some(paren) = self.token_from(types.span.end)
    {
      let (start, end) = (paren.start(), paren.end());
      if self.has_line_terminator(types.span.start, start) {
        self.blank(start, end);
        self.puts.push((types.span.start, '('));
      }
    }
    if let Some(types) = &it.return_type
      && let Some(paren) = self.token_before(types.span.start)
    {
      let (start, end) = (paren.start(), paren.end());
      if self.has_line_terminator(end, types.span.end) {
        self.blank(start, end);
        self.puts.push((types.span.end - 1, ')'));
      }
    }
  }

  fn visit_class(&mut self, it: &Class<'a>) {
    if it.r#abstract {
      let start = it
        .decorators
        .last()
        .map_or(it.span.start, |decorator| decorator.span.end);
      let tokens = self.tokens;
      if let Some(token) = tokens[self.token_index(start)..]
        .iter()
        .take_while(|token| token.start() < it.body.span.start)
        .find(|token| token.kind() == Kind::Abstract)
      {
        self.blank(token.start(), token.end());
      }
    }
    if let (Some(first), Some(last)) =
      (it.implements.first(), it.implements.last())
      && let Some(keyword) = self.token_before(first.span.start)
    {
      let start = keyword.start();
      self.blank(start, last.span.end);
    }
    walk::walk_class(self, it);
  }

  fn visit_ts_class_implements(&mut self, _: &TSClassImplements<'a>) {}

  fn visit_class_element(&mut self, element: &ClassElement<'a>) {
    let span = element.span();
    let erased = match element {
      ClassElement::StaticBlock(_) => false,
      ClassElement::MethodDefinition(it) => {
        it.r#type == MethodDefinitionType::TSAbstractMethodDefinition
          || it.value.body.is_none()
      }
      ClassElement::PropertyDefinition(it) => {
        it.declare
          || it.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition
      }
      ClassElement::AccessorProperty(it) => {
        it.r#type == AccessorPropertyType::TSAbstractAccessorProperty
      }
      ClassElement::TSIndexSignature(_) => true,
    };
    if erased {
      self.erase(span);
      return;
    }
    match element {
      ClassElement::MethodDefinition(it) => {
        self.blank_modifiers(span, &it.key, &it.decorators);
        if it.optional {
          self.blank_member_mark(&it.key, it.key.is_computed());
        }
      }
      ClassElement::PropertyDefinition(it) => {
        self.blank_modifiers(span, &it.key, &it.decorators);
        if it.optional || it.definite {
          self.blank_member_mark(&it.key, it.key.is_computed());
        }
      }
      ClassElement::AccessorProperty(it) => {
        self.blank_modifiers(span, &it.key, &it.decorators);
        if it.definite {
          self.blank_member_mark(&it.key, it.key.is_computed());
        }
      }
      _ => {}
    }
    walk::walk_class_element(self, element);
    if matches!(
      element,
      ClassElement::PropertyDefinition(_) | ClassElement::AccessorProperty(_)
    ) {
      self.terminate(span.end);
    }
  }
}

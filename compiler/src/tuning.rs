//! What a function says to the optimiser: `@inline`, `@noinline`, `@removable`, `@idempotent` before it. They are annotations of the text
//! that Binaryen reads (`(@binaryen.inline "\7f")`); the instructions are the same with them or without.
//! `@inline` and `@noinline` are about speed and size alone. The other two are promises that nobody checks: where one is not true, the
//! program does something else after `wasm-opt` than before.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;

use crate::compiler::Compiler;
use crate::decorators::HINTS;
use crate::source::Res;

pub const HOW: &str = "stands before a function or a method: @inline function f(..) { .. }";

/// Where a function or a method begins, or the `export` before it; whether it has a body, and whether it gives something.
#[derive(Default)]
struct Functions {
    found: Vec<(u32, bool, bool)>,
    /// Where a `for` begins.
    loops: Vec<u32>,
}

impl Functions {
    fn add(&mut self, at: u32, f: &Function) {
        let gives = f.return_type.as_ref().is_some_and(|r| !matches!(r.type_annotation, TSType::TSVoidKeyword(_)));
        self.found.push((at, f.body.is_some(), gives));
    }
}

impl<'a> Visit<'a> for Functions {
    fn visit_export_declaration(&mut self, e: &ExportDeclaration<'a>) {
        if let Declaration::FunctionDeclaration(f) = &e.declaration {
            self.add(e.span.start, f);
        }
        walk::walk_export_declaration(self, e);
    }

    fn visit_function(&mut self, f: &Function<'a>, flags: oxc_syntax::scope::ScopeFlags) {
        self.add(f.span.start, f);
        walk::walk_function(self, f, flags);
    }

    fn visit_for_statement(&mut self, f: &ForStatement<'a>) {
        self.loops.push(f.span.start);
        walk::walk_for_statement(self, f);
    }

    fn visit_method_definition(&mut self, m: &MethodDefinition<'a>) {
        if m.kind != MethodDefinitionKind::Constructor {
            self.add(m.span.start, &m.value);
        }
        walk::walk_method_definition(self, m);
    }
}

impl<'a> Compiler<'a> {
    pub fn check_hints(&self, program: &'a Program<'a>) -> Res<()> {
        let Some(file) = self.files.iter().find(|f| std::ptr::eq(f.program, program)) else { return Ok(()) };
        let hints: Vec<_> = file.tags.iter().filter(|t| HINTS.contains(&t.name)).collect();
        if hints.is_empty() {
            return Ok(());
        }
        let mut functions = Functions::default();
        functions.visit_program(program);
        for t in &hints {
            let (at, name) = (Span::new(t.at.0, t.at.1), t.name);
            if name == "vectorize" {
                if !functions.loops.contains(&t.owner) {
                    return self.fail(at, "@vectorize stands before a loop: @vectorize for (let i = 0; i < n; i++) { .. }");
                }
                continue;
            }
            let Some(&(_, body, gives)) = functions.found.iter().find(|f| f.0 == t.owner) else { return self.fail(at, format!("@{name} {HOW}")) };
            if name.ends_with("inline") && !body {
                return self.fail(at, format!("@{name}: there is no body here that could be written in the place of a call"));
            }
            if name == "noinline" && hints.iter().any(|o| o.owner == t.owner && o.name == "inline") {
                return self.fail(at, "@inline and @noinline: one of the two");
            }
            if name == "removable" && !gives {
                return self.fail(at, "@removable says that a call may go when nobody uses what it gives: this one gives nothing");
            }
        }
        Ok(())
    }

    /// What stands before the function at [at], as annotations of the text.
    pub fn hints(&self, at: Span) -> String {
        let says = |name: &str, text: &str| if self.says(at, name) { format!("(@{text}) ") } else { String::new() };
        says("inline", "binaryen.inline \"\\7f\"") + &says("noinline", "binaryen.inline \"\\00\"") + &says("removable", "binaryen.removable.if.unused") + &says("idempotent", "binaryen.idempotent")
    }

    pub fn note_hints(&mut self, name: &str, at: Span) {
        let hints = self.hints(at);
        if !hints.is_empty() {
            self.hinted.insert(name.to_string(), hints);
        }
    }

    /// [text], the functions of the module, with the annotations before those that have some: last, for what looks for a function before
    /// finds it by how it begins.
    pub fn with_hints(&self, text: String) -> String {
        if self.hinted.is_empty() {
            return text;
        }
        let hinted = |line: &str| {
            let name = line.strip_prefix("(func ").and_then(|rest| rest.split([' ', '\n']).next());
            name.and_then(|n| self.hinted.get(n)).map_or("", String::as_str).to_string()
        };
        text.split_inclusive('\n').map(|line| hinted(line) + line).collect()
    }
}

//! `wtsc hints <file>`: what stands at each name of a file, for the editor: the declaration in words, with the type that the
//! compiler found and what it is in Wasm, and where it is declared. JSON on stdout: `[{ line, from, to, text, at? }]`, lines and
//! columns from 0, the columns in UTF-16 units; `at` is `{ file, line, column }`. A declaration has `symbol` (its name),
//! `kind` (a SymbolKind of the language server protocol) and `in` (its class). `wtsc lsp` asks for it (lsp.rs).
//!
//! The types are those of the translation itself (`expr` notes them); the names of a function are followed here, by the scopes. In a
//! generic the types are those of the copy that was written first. A file with refusals has hints for what was translated.
//!
//! Where the name [HERE] stands, there is a list instead: `items`, what could stand there. The server puts it where one types.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use serde_json::{Value, json};

use crate::compiler::Compiler;
use crate::files::ModuleTable;
use crate::fx::HashMap;
use crate::syntax::{Top, top};
use crate::types::{ClassId, Type};

/// A name that no source has: the place where the editor asks what could stand there.
pub const HERE: &str = "wts$here";

/// What a source may name besides its own, as lang/gc.d.ts declares it.
pub const DECLARATIONS: &str = include_str!("../../lang/gc.d.ts");

/// What the language gives, as gc.d.ts and its two companions declare it.
struct Given {
    /// `i32x4`, or none.
    space: Option<&'static str>,
    name: &'static str,
    line: &'static str,
}

fn given() -> &'static [Given] {
    static ALL: std::sync::OnceLock<Vec<Given>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let text: &'static str = Box::leak(format!("{}{}{}", DECLARATIONS, crate::simd::declarations(), crate::builtins::declarations()).into_boxed_str());
        let (mut out, mut space) = (Vec::new(), None);
        for line in text.lines().map(str::trim) {
            if let Some(rest) = line.strip_prefix("declare namespace ") {
                space = rest.split([' ', '{']).next();
            }
            for (at, word) in line.match_indices("function ") {
                let rest = &line[at + word.len()..];
                let name = rest.split(['(', '<']).next().unwrap_or_default();
                let is_name = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
                let whole = rest.split(';').next().unwrap_or(rest);
                if is_name && !line.starts_with(['*', '/']) {
                    out.push(Given { space, name, line: whole });
                }
            }
            if line.ends_with('}') {
                space = None;
            }
        }
        out
    })
}

/// What is said of a name, and where it is declared.
#[derive(Clone)]
struct Said {
    text: String,
    at: Span,
}

struct Walk<'c, 'a> {
    compiler: &'c mut Compiler<'a>,
    /// What stands at the top of the files, by its name in the module.
    tops: HashMap<Rc<str>, Said>,
    scopes: Vec<HashMap<&'a str, Said>>,
    /// The classes around, by their declaration.
    classes: Vec<ClassId>,
    out: Vec<(Span, Said)>,
    /// The declarations among those: the name, the kind, the class.
    symbols: HashMap<u32, (String, u32, Option<String>)>,
    /// In the name of a type: `i32` is no function there.
    in_type: bool,
    /// What could stand at [HERE].
    items: Option<(Span, Vec<Value>)>,
}

pub fn print(sources: &[PathBuf], modules: &ModuleTable, every: bool) -> Result<(), String> {
    println!("{}", Value::Array(of(sources, modules, every)));
    Ok(())
}

/// What `wtsc hints` prints, as a list.
pub fn of(sources: &[PathBuf], modules: &ModuleTable, every: bool) -> Vec<Value> {
    let mut out = Vec::new();
    // what is wrong with the file is for `build` to say
    let _ = crate::compiler::with_classes(sources, modules, false, |compiler| {
        if every {
            compiler.hints = Some(HashMap::default());
        } else {
            keep(compiler, sources);
        }
        let done = compiler.module("");
        out = of_files(compiler, sources, every);
        done
    });
    out
}

/// Before such a reading: the hints are kept, of [sources] alone.
pub fn keep(compiler: &mut Compiler, sources: &[PathBuf]) {
    compiler.hints = Some(HashMap::default());
    let ends: Vec<u32> = compiler.src.files.iter().skip(1).map(|f| f.1 as u32).chain([compiler.src.text.len() as u32]).collect();
    compiler.hinted_spans = compiler.files.iter().zip(compiler.src.files.iter().zip(ends)).filter(|(f, _)| sources.contains(&f.path)).map(|(_, ((_, from), to))| (*from as u32, to)).collect();
}

/// The hints of [sources], of a reading whose module is written with `compiler.hints` there.
pub fn of_files(compiler: &mut Compiler, sources: &[PathBuf], every: bool) -> Vec<Value> {
    let tops = tops(compiler);
    let programs: Vec<_> = compiler.files.iter().filter(|f| every || sources.contains(&f.path)).map(|f| f.program).collect();
    let mut walk = Walk { compiler, tops, scopes: Vec::new(), classes: Vec::new(), out: Vec::new(), symbols: HashMap::default(), in_type: false, items: None };
    for program in programs {
        walk.visit_program(program);
    }
    let out = std::mem::take(&mut walk.out);
    let items = walk.items.take().map(|(span, items)| {
        let (_, line, from) = place(walk.compiler, span);
        json!({ "line": line, "from": from, "to": from, "items": items })
    });
    out.into_iter()
        .map(|(span, said)| {
            let (of, line, from) = place(walk.compiler, span);
            let to = from + walk.compiler.src.text_of(span).encode_utf16().count();
            let (file, row, column) = place(walk.compiler, said.at);
            let mut one = json!({ "line": line, "from": from, "to": to, "text": said.text, "at": { "file": file, "line": row, "column": column } });
            if every {
                one["file"] = of.into();
            }
            if let Some((name, kind, class)) = walk.symbols.get(&span.start).filter(|_| span == said.at) {
                one["symbol"] = name.as_str().into();
                one["kind"] = (*kind).into();
                one["in"] = class.clone().into();
            }
            one
        })
        .chain(items)
        .collect()
}

/// The file, the line and the column, both from 0.
fn place(compiler: &Compiler, at: Span) -> (String, usize, usize) {
    let shown = compiler.src.place(at);
    let mut parts = shown.rsplitn(3, ':');
    let mut number = || parts.next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(1) - 1;
    let (column, line) = (number(), number());
    (compiler.files[compiler.src.file_at(at)].path.to_string_lossy().into_owned(), line, column)
}

/// A declaration up to its body, in one line.
fn head(compiler: &Compiler, from: u32, to: u32) -> String {
    let text = compiler.src.text_of(Span::new(from, to));
    text.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['{', ';', ' ', '=']).to_string()
}

/// The `/** .. */` right before a declaration, without its stars.
fn doc(compiler: &Compiler, at: u32) -> String {
    let start = compiler.src.files[compiler.src.file_at(Span::new(at, at))].1;
    let mut before = compiler.src.text[start..at as usize].trim_end();
    before = before.strip_suffix("export").unwrap_or(before).trim_end();
    let Some(from) = before.strip_suffix("*/").and_then(|b| b.rfind("/**")) else { return String::new() };
    let lines: Vec<_> = before[from + 3..before.len() - 2].lines().map(|l| l.trim().trim_start_matches('*').trim()).collect();
    lines.join("\n").trim().to_string()
}

fn code(compiler: &Compiler, text: &str, at: u32) -> String {
    let doc = doc(compiler, at);
    format!("```wts\n{text}\n```{}{doc}", if doc.is_empty() { "" } else { "\n\n" })
}

fn tops(compiler: &Compiler) -> HashMap<Rc<str>, Said> {
    let mut out = HashMap::default();
    let mut add = |id: &BindingIdentifier, from: u32, to: u32| {
        if let Some(name) = compiler.unique(id.name.as_str(), id.span) {
            out.insert(name, Said { text: code(compiler, &head(compiler, from, to), from), at: id.span });
        }
    };
    for s in compiler.files.iter().flat_map(|f| &f.program.body) {
        match top(s) {
            Top::Class { decl, .. } => decl.id.iter().for_each(|id| add(id, decl.span.start, decl.body.span.start)),
            Top::Interface { decl, .. } => add(&decl.id, decl.span.start, decl.span.end),
            Top::Function { decl, .. } => decl.id.iter().for_each(|id| add(id, decl.span.start, decl.body.as_ref().map_or(decl.span.end, |b| b.span.start))),
            Top::Enum { decl, .. } => add(&decl.id, decl.span.start, decl.span.end),
            Top::Alias { decl, .. } => add(&decl.id, decl.span.start, decl.span.end),
            Top::Variables { decl, .. } => {
                for d in &decl.declarations {
                    let to = d.init.as_ref().filter(|i| i.span().size() > 60).map_or(d.span.end, |i| i.span().start);
                    for id in d.id.get_binding_identifiers() {
                        add(id, decl.span.start.max(if decl.declarations.len() > 1 { d.span.start } else { 0 }), to);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The line of a declaration out of what a hover shows.
fn item(name: &str, kind: u32, said: Option<&Said>) -> Value {
    let detail = said.and_then(|s| s.text.strip_prefix("```wts\n")).and_then(|t| t.split("\n```").next()).unwrap_or_default();
    json!({ "label": name, "kind": kind, "detail": detail })
}

impl<'a> Walk<'_, 'a> {
    fn type_at(&self, at: Span) -> Option<Type> {
        self.compiler.hints.as_ref()?.get(&(at.start, at.end)).cloned()
    }

    /// `name: T`, and under it the type of Wasm.
    fn typed(&mut self, what: &str, ty: &Type) -> String {
        let shown = self.compiler.types.show(ty).replace("|null", " | null");
        let wasm = self.compiler.types.wasm(ty);
        format!("{what}: {shown}{}", if wasm == shown { String::new() } else { format!("  // {wasm}") })
    }

    fn note(&mut self, at: Span, said: Said) {
        self.out.push((at, said));
    }

    fn top_name(&mut self, id: &BindingIdentifier<'a>, kind: u32) {
        if let Some(said) = self.compiler.unique(id.name.as_str(), id.span).and_then(|n| self.tops.get(&n).cloned()) {
            self.note(id.span, said);
            self.symbol(id.span, kind, None);
        }
    }

    fn symbol(&mut self, at: Span, kind: u32, class: Option<ClassId>) {
        let name = self.compiler.src.text_of(at).to_string();
        let class = class.and_then(|c| self.compiler.classes[c].decl.id.as_ref()).map(|i| i.name.to_string());
        self.symbols.insert(at.start, (name, kind, class));
    }

    /// The members of a class with those of its bases, or of an interface: what may follow the dot.
    fn members(&mut self, class: Option<ClassId>, interface: Option<usize>, is_static: bool) -> Vec<Value> {
        let mut names: Vec<(&'a str, u32)> = Vec::new();
        for c in class.map(|c| self.compiler.bases(c).collect::<Vec<_>>()).unwrap_or_default() {
            for m in &self.compiler.classes[c].decl.body.body {
                match m {
                    ClassElement::MethodDefinition(m) if m.r#static == is_static && m.kind != MethodDefinitionKind::Constructor => {
                        names.push((self.compiler.src.text_of(m.key.span()), if m.kind == MethodDefinitionKind::Method { 2 } else { 10 }));
                    }
                    ClassElement::PropertyDefinition(p) if p.r#static == is_static => names.push((self.compiler.src.text_of(p.key.span()), 5)),
                    _ => {}
                }
            }
        }
        let mut waiting: Vec<usize> = interface.into_iter().collect();
        while let Some(i) = waiting.pop() {
            waiting.extend(self.compiler.interfaces[i].extends.iter().copied());
            for m in &self.compiler.interfaces[i].decl.body.body {
                match m {
                    TSSignature::TSMethodSignature(m) => names.push((self.compiler.src.text_of(m.key.span()), 2)),
                    TSSignature::TSPropertySignature(p) => names.push((self.compiler.src.text_of(p.key.span()), 5)),
                    _ => {}
                }
            }
        }
        let mut seen = crate::fx::HashSet::default();
        names.retain(|(n, _)| seen.insert(*n));
        names
            .into_iter()
            .map(|(name, kind)| {
                let said = class.and_then(|c| self.of_class(c, name, is_static)).or_else(|| interface.and_then(|i| self.of_interface(i, name)));
                item(name, kind, said.as_ref())
            })
            .collect()
    }

    fn declare(&mut self, id: &BindingIdentifier<'a>, text: &str) {
        let said = Said { text: code(self.compiler, text, id.span.start), at: id.span };
        self.note(id.span, said.clone());
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(id.name.as_str(), said);
        }
    }

    /// A member of the class, or of a base of it.
    fn of_class(&mut self, class: ClassId, name: &str, is_static: bool) -> Option<Said> {
        let bases: Vec<ClassId> = self.compiler.bases(class).collect();
        for c in bases {
            let decl = self.compiler.classes[c].decl;
            let shown = self.compiler.classes[c].me.name.clone();
            for m in &decl.body.body {
                match m {
                    ClassElement::MethodDefinition(m) if m.r#static == is_static && self.compiler.src.text_of(m.key.span()) == name => {
                        let to = m.value.body.as_ref().map_or(m.span.end, |b| b.span.start);
                        let text = format!("{shown}.{}", head(self.compiler, m.key.span().start, to));
                        return Some(Said { text: code(self.compiler, &text, m.span.start), at: m.key.span() });
                    }
                    ClassElement::PropertyDefinition(p) if p.r#static == is_static && self.compiler.src.text_of(p.key.span()) == name => {
                        let ty = self.compiler.classes[c].fields.iter().find(|f| f.name == name).map(|f| f.ty.clone());
                        let text = match ty {
                            Some(ty) if !is_static => self.typed(&format!("{shown}.{name}"), &ty),
                            _ => format!("{shown}.{}", head(self.compiler, p.key.span().start, p.span.end)),
                        };
                        return Some(Said { text: code(self.compiler, &text, p.span.start), at: p.key.span() });
                    }
                    _ => {}
                }
            }
        }
        None
    }

    fn of_interface(&mut self, id: usize, name: &str) -> Option<Said> {
        let (decl, extends) = (self.compiler.interfaces[id].decl, self.compiler.interfaces[id].extends.clone());
        for m in &decl.body.body {
            let key = match m {
                TSSignature::TSMethodSignature(m) => m.key.span(),
                TSSignature::TSPropertySignature(p) => p.key.span(),
                _ => continue,
            };
            if self.compiler.src.text_of(key) == name {
                let text = format!("{}.{}", self.compiler.interfaces[id].me.name, head(self.compiler, m.span().start, m.span().end));
                return Some(Said { text: code(self.compiler, &text, m.span().start), at: key });
            }
        }
        extends.into_iter().find_map(|up| self.of_interface(up, name))
    }

    /// What may follow `object.`.
    fn list_members(&mut self, object: &Expression<'a>) -> Vec<Value> {
        if let Expression::Identifier(id) = object
            && self.local(id.name.as_str()).is_none()
        {
            let Some(unique) = self.compiler.unique(id.name.as_str(), id.span) else {
                return given().iter().filter(|g| g.space == Some(id.name.as_str())).map(|g| json!({ "label": g.name, "kind": 3, "detail": g.line })).collect();
            };
            if let Some(&class) = self.compiler.class_ids.get(&unique) {
                return self.members(Some(class), None, true);
            }
            if self.compiler.enums.contains(&unique) {
                let all = self.compiler.files.iter().flat_map(|f| &f.program.body);
                let found = all.filter_map(|s| match top(s) {
                    Top::Enum { decl, .. } => Some(decl),
                    _ => None,
                });
                let one = found.filter(|d| self.compiler.unique(d.id.name.as_str(), d.id.span).as_ref() == Some(&unique)).flat_map(|d| &d.body.members);
                return one.map(|m| json!({ "label": self.compiler.src.text_of(m.id.span()), "kind": 20 })).collect();
            }
        }
        match (self.type_at(object.span()).map(|t| t.sure().clone()), object, self.classes.last().copied()) {
            (Some(Type::Ref(c) | Type::View(c)), _, _) => self.members(Some(c.id), None, false),
            (Some(Type::Interface(i)), _, _) => self.members(None, Some(i.id), false),
            (Some(Type::Array(_)), _, _) => vec![json!({ "label": "length", "kind": 10, "detail": "length: i32  // array.len" })],
            (Some(Type::Str), _, _) => vec![json!({ "label": "length", "kind": 10, "detail": "length: i32" })],
            (None, Expression::ThisExpression(_), Some(c)) => self.members(Some(c), None, false),
            _ => Vec::new(),
        }
    }

    /// What `object.name` is.
    fn member(&mut self, object: &Expression<'a>, name: &IdentifierName<'a>) {
        let object = object.without_parentheses();
        if name.name == HERE {
            let items = self.list_members(object);
            self.items = Some((name.span, items));
            return;
        }
        if let Expression::Identifier(id) = object
            && self.compiler.unique(id.name.as_str(), id.span).is_none()
            && self.local(id.name.as_str()).is_none()
            && let Some(g) = given().iter().find(|g| g.space == Some(id.name.as_str()) && g.name == name.name.as_str())
        {
            self.of_language(name.span, &format!("{}.{}", id.name, g.line));
            return;
        }
        let mut found = None;
        if let Expression::Identifier(id) = object
            && self.local(id.name.as_str()).is_none()
            && let Some(unique) = self.compiler.unique(id.name.as_str(), id.span)
        {
            if let Some(&class) = self.compiler.class_ids.get(&unique) {
                found = self.of_class(class, name.name.as_str(), true);
            } else if self.compiler.enums.contains(&unique) {
                found = self.tops.get(&unique).cloned();
            }
        }
        if found.is_none() {
            let ty = self.type_at(object.span()).map(|t| t.sure().clone());
            found = match (ty, object, self.classes.last().copied()) {
                (Some(Type::Ref(c) | Type::View(c)), _, _) => self.of_class(c.id, name.name.as_str(), false),
                (Some(Type::Interface(i)), _, _) => self.of_interface(i.id, name.name.as_str()),
                (None, Expression::ThisExpression(_), Some(c)) => self.of_class(c, name.name.as_str(), false),
                (_, Expression::Super(_), Some(c)) => self.compiler.classes[c].base.and_then(|b| self.of_class(b, name.name.as_str(), false)),
                _ => None,
            };
        }
        if let Some(said) = found {
            self.note(name.span, said);
        }
    }

    /// What the language gives has no place in a source: it is declared where it is used.
    fn of_language(&mut self, at: Span, line: &str) {
        self.note(at, Said { text: format!("```wts\n{line}\n```"), at });
    }

    /// What may stand where a name does.
    fn list_names(&mut self, at: Span) -> Vec<Value> {
        let mut seen = crate::fx::HashSet::default();
        let mut out = Vec::new();
        // the inner scopes first, and in each the names in their order, so that the list is the same in every build of the compiler
        for scope in self.scopes.iter().skip(1).rev() {
            let mut names: Vec<_> = scope.iter().collect();
            names.sort_unstable_by_key(|(name, _)| **name);
            for (name, said) in names {
                if seen.insert(name.to_string()) {
                    out.push(item(name, 6, Some(said)));
                }
            }
        }
        let file = self.compiler.src.file_at(at);
        let mut names: Vec<String> = self.compiler.files[file].names.keys().map(|n| n.to_string()).collect();
        names.sort_unstable();
        for name in names {
            let Some(unique) = self.compiler.unique(&name, at).filter(|_| seen.insert(name.clone())) else { continue };
            let is_class = self.compiler.class_ids.contains_key(&unique) || matches!(self.compiler.templates.get(&unique), Some(crate::generics::Template::Class(_)));
            let kind = if is_class { 7 } else if self.compiler.enums.contains(&unique) { 13 } else if self.compiler.global_ids.contains_key(&unique) { 6 } else { 3 };
            out.push(item(&name, kind, self.tops.get(&unique)));
        }
        let mut spaces = crate::fx::HashSet::default();
        for g in given() {
            match g.space {
                Some(space) if spaces.insert(space) && !seen.contains(space) => out.push(json!({ "label": space, "kind": 9 })),
                None if seen.insert(g.name.into()) => out.push(json!({ "label": g.name, "kind": 3, "detail": g.line })),
                _ => {}
            }
        }
        out
    }

    fn local(&self, name: &str) -> Option<&Said> {
        self.scopes.iter().skip(1).rev().find_map(|s| s.get(name))
    }
}

impl<'a> Visit<'a> for Walk<'_, 'a> {
    fn enter_scope(&mut self, _: ScopeFlags, _: &Cell<Option<ScopeId>>) {
        self.scopes.push(HashMap::default());
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_class(&mut self, c: &Class<'a>) {
        let id = (0..self.compiler.classes.len()).find(|&i| self.compiler.classes[i].decl.span == c.span);
        self.classes.extend(id);
        if let Some(name) = &c.id
            && let Some(said) = self.compiler.unique(name.name.as_str(), name.span).and_then(|n| self.tops.get(&n).cloned())
        {
            self.note(name.span, said);
            self.symbol(name.span, 5, None);
        }
        for m in &c.body.body {
            let kind = if matches!(m, ClassElement::PropertyDefinition(_)) { 8 } else { 6 };
            let (key, is_static) = match m {
                ClassElement::MethodDefinition(m) if m.kind != MethodDefinitionKind::Constructor => (m.key.span(), m.r#static),
                ClassElement::PropertyDefinition(p) => (p.key.span(), p.r#static),
                _ => continue,
            };
            let name = self.compiler.src.text_of(key);
            if let Some(said) = id.and_then(|id| self.of_class(id, name, is_static)) {
                self.note(key, said);
                self.symbol(key, kind, id);
            }
        }
        walk::walk_class(self, c);
        if id.is_some() {
            self.classes.pop();
        }
    }

    fn visit_function(&mut self, f: &Function<'a>, flags: ScopeFlags) {
        if let Some(id) = &f.id
            && let Some(said) = self.compiler.unique(id.name.as_str(), id.span).and_then(|n| self.tops.get(&n).cloned())
        {
            self.note(id.span, said);
            self.symbol(id.span, 12, None);
        }
        walk::walk_function(self, f, flags);
    }

    fn visit_variable_declaration(&mut self, list: &VariableDeclaration<'a>) {
        for d in &list.declarations {
            walk::walk_variable_declarator(self, d);
            for id in d.id.get_binding_identifiers() {
                let kind = list.kind.as_str();
                let known = d.init.as_ref().filter(|_| id.span == d.id.span() && d.type_annotation.is_none()).and_then(|i| self.type_at(i.span()));
                let text = match known {
                    Some(ty) => self.typed(&format!("{kind} {}", id.name), &ty),
                    None => match &d.type_annotation {
                        Some(t) => format!("{kind} {}: {}", id.name, self.compiler.src.text_of(t.type_annotation.span())),
                        None => format!("{kind} {}", id.name),
                    },
                };
                self.declare(id, &text);
                if self.scopes.len() == 1 {
                    self.symbol(id.span, 13, None);
                }
            }
        }
    }

    fn visit_formal_parameter(&mut self, p: &FormalParameter<'a>) {
        walk::walk_formal_parameter(self, p);
        for id in p.pattern.get_binding_identifiers() {
            let ty = p.type_annotation.as_ref().filter(|_| id.span == p.pattern.span()).map_or(String::new(), |t| format!(": {}", self.compiler.src.text_of(t.type_annotation.span())));
            self.declare(id, &format!("(parameter) {}{ty}", id.name));
        }
    }

    fn visit_catch_parameter(&mut self, p: &CatchParameter<'a>) {
        for id in p.pattern.get_binding_identifiers() {
            self.declare(id, &format!("(caught) {}: unknown", id.name));
        }
    }

    fn visit_identifier_reference(&mut self, i: &IdentifierReference<'a>) {
        let name = i.name.as_str();
        if name == HERE {
            let items = self.list_names(i.span);
            self.items = Some((i.span, items));
            return;
        }
        if let Some(mut said) = self.local(name).cloned() {
            // the type here: one that a test narrowed is another than the declared
            if let Some(ty) = self.type_at(i.span) {
                let text = self.typed(name, &ty);
                said.text = code(self.compiler, &text, i.span.start);
            }
            self.note(i.span, said);
            return;
        }
        let top = self.compiler.unique(name, i.span).and_then(|n| self.tops.get(&n).cloned());
        if let Some(said) = top {
            self.note(i.span, said);
        } else {
            // one that takes several lists of parameters: a line each
            let lines: Vec<_> = given().iter().filter(|g| g.space.is_none() && g.name == name).map(|g| g.line).collect();
            if !self.in_type && !lines.is_empty() {
                self.of_language(i.span, &lines.join("\n"));
            }
        }
    }

    fn visit_ts_interface_declaration(&mut self, i: &TSInterfaceDeclaration<'a>) {
        self.top_name(&i.id, 11);
        walk::walk_ts_interface_declaration(self, i);
    }

    fn visit_ts_enum_declaration(&mut self, e: &TSEnumDeclaration<'a>) {
        self.top_name(&e.id, 10);
        walk::walk_ts_enum_declaration(self, e);
    }

    fn visit_ts_type_alias_declaration(&mut self, a: &TSTypeAliasDeclaration<'a>) {
        self.top_name(&a.id, 26);
        walk::walk_ts_type_alias_declaration(self, a);
    }

    fn visit_ts_type_name(&mut self, n: &TSTypeName<'a>) {
        self.in_type = true;
        walk::walk_ts_type_name(self, n);
        self.in_type = false;
    }

    fn visit_import_specifier(&mut self, i: &ImportSpecifier<'a>) {
        if let Some(said) = self.compiler.unique(i.local.name.as_str(), i.local.span).and_then(|n| self.tops.get(&n).cloned()) {
            self.note(i.local.span, said);
        }
    }

    fn visit_static_member_expression(&mut self, m: &StaticMemberExpression<'a>) {
        walk::walk_static_member_expression(self, m);
        self.member(&m.object, &m.property);
    }
}

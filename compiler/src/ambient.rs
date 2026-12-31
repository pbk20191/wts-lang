//! What other Wasm modules give: functions and memories, declared as TypeScript declares a module that it has no file of.
//!
//! ```ts
//! // host.d.wts
//! declare module "ffi" {
//!   export function wk_step(dt: f64): i32;
//!   export const memory: Memory;
//!   function call_get(self: externref): i32;          // a name of the outside that is no word: exported under it
//!   export { call_get as "call .get" };
//! }
//! // a.wts
//! import './host.d';
//! import { wk_step, memory, "call .get" as get } from "ffi";
//! ```
//!
//! The name of the module is the module of the Wasm import, the name of the export its field. The declarations stand in a file of
//! their own, `.d.wts`, because TypeScript takes `declare module "name"` as a new module only in a file without imports and exports
//! (the check reads it as `.d.ts`); a file that uses them imports that file for its effect. What is not imported is not in the module.
//! One name with several lists of parameters (as TypeScript overloads) is one field with several types: a call picks by how many
//! arguments it gives.

use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::files::EXTENSION;
use crate::fx::{HashMap, HashSet};
use crate::source::Source;

const HOW: &str = "a file of declarations has these only: declare module \"name\" { export function f(x: i32): f64; export const memory: Memory; }";

/// `host.d.wts`
pub fn is_declarations(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&format!(".d.{EXTENSION}")))
}

/// What is declared of the outside, by all files of declarations read so far.
#[derive(Default)]
pub struct Outside {
    read: HashSet<PathBuf>,
    modules: HashSet<String>,
    /// (module, name): `(x: i32): f64` and how many parameters, once for each list of parameters.
    functions: HashMap<(String, String), Vec<(usize, String)>>,
    /// What stands before a function for the optimiser: `@removable `.
    hints: HashMap<(String, String), String>,
    memories: HashMap<(String, String), String>,
    /// What follows the name of a class: ` extends Q { x: i32; constructor(x: i32); }`.
    classes: HashMap<(String, String), String>,
    /// A function type of the module, `interface Area { (p: Shape): f64 }`: what follows the name.
    interfaces: HashMap<(String, String), String>,
    /// `const` or `let`, and the type.
    globals: HashMap<(String, String), (&'static str, String)>,
}

impl Outside {
    pub fn declares(&self, module: &str) -> bool {
        self.modules.contains(module)
    }

    /// The declarations that `import { name as local } from "module"` stands for, a line each; None: there is no such name.
    pub fn declarations(&self, module: &str, name: &str, local: &str) -> Option<Vec<String>> {
        let key = (module.to_string(), name.to_string());
        if let Some(said) = self.memories.get(&key) {
            return Some(vec![format!("declare const {local}: {said};\n")]);
        }
        // with the classes of the module that it names, each under its own name
        let with = |first: Vec<String>, skip: &str| {
            let (mut seen, mut waiting, mut lines) = ([skip.to_string()].into_iter().collect::<HashSet<_>>(), first.clone(), first);
            while let Some(text) = waiting.pop() {
                for word in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    if let Some(other) = self.classes.get(&(module.to_string(), word.to_string())).filter(|_| seen.insert(word.to_string())) {
                        lines.push(format!("declare class {word}{other}\n"));
                        waiting.push(other.clone());
                    } else if let Some(other) = self.interfaces.get(&(module.to_string(), word.to_string())).filter(|_| seen.insert(word.to_string())) {
                        lines.push(format!("interface {word}{other}\n"));
                        waiting.push(other.clone());
                    }
                }
            }
            lines
        };
        if let Some(rest) = self.classes.get(&key) {
            return Some(with(vec![format!("declare class {local}{rest}\n")], name));
        }
        if let Some(rest) = self.interfaces.get(&key) {
            return Some(with(vec![format!("interface {local}{rest}\n")], name));
        }
        if let Some((kind, ty)) = self.globals.get(&key) {
            return Some(with(vec![format!("declare {kind} {local}: {ty};\n")], ""));
        }
        let lists = self.functions.get(&key)?;
        let hints = self.hints.get(&key).map_or("", String::as_str);
        Some(with(match lists.as_slice() {
            [(_, one)] => vec![format!("{hints}declare function {local}{one};\n")],
            // the call says which: calls.rs
            many => many.iter().map(|(count, one)| format!("{hints}declare function {local}${count}{one};\n")).collect(),
        }, ""))
    }

    pub fn read(&mut self, path: &Path, text: &str) -> Result<(), String> {
        if !self.read.insert(path.to_path_buf()) {
            return Ok(());
        }
        let allocator = Allocator::default();
        // without the hints before a function (tuning.rs): they go with its declaration
        let blank = crate::decorators::without_hints(text);
        let hints: Vec<_> = crate::decorators::taken(text).0.into_iter().filter(|t| crate::decorators::HINTS.contains(&t.name)).collect();
        let mut functions = HashMap::default();
        let parsed = Parser::new(&allocator, &blank, SourceType::ts()).parse();
        let src = Source::new(vec![(path.display().to_string(), 0)], text);
        if parsed.fatal_error || parsed.diagnostics.has_errors() {
            let messages: Vec<_> = parsed.diagnostics.errors().map(|d| format!("{}: {}", src.place(Span::new(d.labels.first().map_or(0, |l| l.offset()) as u32, 0)), d.message)).collect();
            return Err(messages.join("\n"));
        }
        let of = |span: Span| text[span.start as usize..span.end as usize].trim_matches(['"', '\'']).to_string();
        for s in &parsed.program.body {
            let Statement::TSExternalModuleDeclaration(module) = s else { return src.fail(s.span(), HOW) };
            let Some(block) = &module.body else { return src.fail(module.span, HOW) };
            let name = module.id.value.as_str().unwrap_or_default().to_string();
            self.modules.insert(name.clone());
            let list = |f: &Function| (f.params.items.len(), text[f.params.span.start as usize..f.span.end as usize].trim_end().trim_end_matches(';').trim_end().to_string());
            // a class is named by its file there, import('./p').P: a file of declarations has no imports. Where it is imported, the name is P.
            let list = |f: &Function| { let (count, text) = list(f); (count, by_name(&text)) };
            let mut own: HashMap<String, Vec<(usize, String)>> = HashMap::default();
            let add = |lists: &mut Vec<(usize, String)>, f: &Function| {
                let (count, list) = list(f);
                // said again (by another file of declarations, as TypeScript merges them): the first stays
                if !lists.iter().any(|l| l.0 == count) {
                    lists.push((count, list));
                }
                Ok::<(), String>(())
            };
            for s in &block.body {
                match s {
                    Statement::FunctionDeclaration(f) if f.body.is_none() => {
                        let Some(id) = &f.id else { return src.fail(f.span, HOW) };
                        functions.insert(f.span.start, (name.clone(), id.name.to_string()));
                        add(own.entry(id.name.to_string()).or_default(), &**f)?;
                    }
                    Statement::ExportNamedDeclaration(_) => {}
                    Statement::ExportDeclaration(e) => match &e.declaration {
                        Declaration::FunctionDeclaration(f) if f.body.is_none() => {
                            let Some(id) = &f.id else { return src.fail(f.span, HOW) };
                            functions.insert(e.span.start, (name.clone(), id.name.to_string()));
                            add(self.functions.entry((name.clone(), id.name.to_string())).or_default(), &**f)?;
                        }
                        Declaration::VariableDeclaration(v) => {
                            for d in &v.declarations {
                                let said = d.type_annotation.as_ref().filter(|_| d.init.is_none()).map(|t| of(t.type_annotation.span()));
                                let (Some(id), Some(said)) = (d.id.get_binding_identifier(), said) else { return src.fail(d.span, HOW) };
                                if crate::outside::memory_said(&said).is_some() {
                                    self.memories.insert((name.clone(), id.name.to_string()), said.to_string());
                                } else {
                                    // a global of the module: its binary says what it is (foreign.rs)
                                    let kind = if v.kind == VariableDeclarationKind::Const { "const" } else { "let" };
                                    self.globals.insert((name.clone(), id.name.to_string()), (kind, said));
                                }
                            }
                        }
                        Declaration::ClassDeclaration(c) => {
                            let Some(id) = &c.id else { return src.fail(c.span, HOW) };
                            self.classes.insert((name.clone(), id.name.to_string()), text[id.span.end as usize..c.span.end as usize].to_string());
                        }
                        Declaration::TSInterfaceDeclaration(i) => {
                            self.interfaces.insert((name.clone(), i.id.name.to_string()), text[i.id.span.end as usize..i.span.end as usize].to_string());
                        }
                        _ => return src.fail(e.span, HOW),
                    },
                    _ => return src.fail(s.span(), HOW),
                }
            }
            for t in hints.iter().filter(|t| block.span.start < t.at.0 && t.at.0 < block.span.end) {
                let Some(of) = functions.get(&t.owner) else { return src.fail(Span::new(t.at.0, t.at.1), format!("@{} {}", t.name, crate::tuning::HOW)) };
                let said = self.hints.entry(of.clone()).or_default();
                let one = format!("@{} ", t.name);
                if !said.contains(&one) {
                    *said += &one;
                }
            }
            // export { call_get as "call .get" }
            for s in &block.body {
                let Statement::ExportNamedDeclaration(e) = s else { continue };
                for one in &e.specifiers {
                    let Some(lists) = own.get(&of(one.local.span())) else { return src.fail(one.span, "what is exported under another name is a function declared before it, without export") };
                    if let Some(hints) = self.hints.get(&(name.clone(), of(one.local.span()))).cloned() {
                        self.hints.insert((name.clone(), of(one.exported.span())), hints);
                    }
                    let to = self.functions.entry((name.clone(), of(one.exported.span()))).or_default();
                    for l in lists {
                        if !to.iter().any(|t| t.0 == l.0) {
                            to.push(l.clone());
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// `(p: import('./p').P): import("./q").Q` as the importing file says it: `(p: P): Q`.
fn by_name(list: &str) -> String {
    let (mut out, mut rest) = (String::new(), list);
    while let Some(at) = rest.find("import(") {
        let Some(end) = rest[at..].find(").") else { break };
        out += &rest[..at];
        rest = &rest[at + end + 2..];
    }
    out + rest
}

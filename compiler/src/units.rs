//! A build by modules (`wtsc build --modules`): each folder of the program is a module of its own, translated by itself, and the
//! modules are joined by `wasm-merge` into one.
//!
//! A file belongs to one module. The build of a module reads the files of the modules it imports, as any build does, for their
//! types; but it writes only what its own files have. A function, a method, a constructor, a table of methods or a variable of
//! another module's file is imported from that module, by a name that both builds give it alike: the file's place under the
//! folder of the program, `#`, and the name in the source (`lib/list.wts#List.push`). The module that has it exports it by that
//! name. A copy of a generic is written by every module that uses it, as Rust has a generic in the crate that uses it.
//!
//! What is one for all the modules (the tag that `throw` throws, the globals of `--debug-checks`) is in a module of its own,
//! [RUNTIME], which the build writes and puts first.
//!
//! Not yet: an interface of one module that a class of another implements, or that another calls through; `typeId<C>()`.
//! These are refused where they are written.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use oxc_span::Span;

use crate::compiler::Compiler;
use crate::source::Res;

/// The module of what is one for all.
pub const RUNTIME: &str = "wts:rt";

/// What the build of one module knows of the others.
#[derive(Clone, Debug, Default)]
pub struct Units {
    /// The folder of the program: the names that cross are the places of files under it.
    pub root: PathBuf,
    /// The files of the module that is built.
    pub own: HashSet<PathBuf>,
    /// The module of each file of the program.
    pub module_of: HashMap<PathBuf, String>,
    /// The files that the build was given: what their functions export is what the joined module exports.
    pub entries: HashSet<PathBuf>,
    /// Where the codes of its traps start (failure.rs): each module has numbers of its own.
    pub code_base: u32,
}

/// The units of the build of the module that is being built; None: a build of one module, as always.
pub static UNITS: std::sync::Mutex<Option<Units>> = std::sync::Mutex::new(None);

pub fn current() -> Option<Rc<Units>> {
    UNITS.lock().ok().and_then(|u| u.clone()).map(Rc::new)
}

/// The place of [path] under [root], with `/`; the whole path where it is not under it.
pub fn place(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) => rest.to_string_lossy().replace('\\', "/"),
        Err(_) => path.to_string_lossy().replace('\\', "/"),
    }
}

/// [name] without what made it unique in one build: `f@list` and `f@list.2` are `f` of the file `list`.
fn plain(name: &str, stem: &str) -> String {
    let mark = format!("@{stem}");
    let mut out = String::new();
    let mut rest = name;
    while let Some(at) = rest.find(&mark) {
        let after = &rest[at + mark.len()..];
        // the mark ends the name, or a member follows it; `.2` is a number that the mark was given
        let ends = after.is_empty() || after.starts_with(['.', ':']);
        if !ends {
            out.push_str(&rest[..at + mark.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..at]);
        let digits = after.strip_prefix('.').map_or(0, |d| d.chars().take_while(char::is_ascii_digit).count());
        let numbered = digits > 0 && after[1 + digits..].is_empty() || digits > 0 && after[1 + digits..].starts_with(['.', ':']);
        rest = if numbered { &after[1 + digits..] } else { after };
    }
    out.push_str(rest);
    out
}

/// What another module's build reads of a file: its text without the bodies of what is imported from it (units.rs). A function
/// or a method that is no generic and says what it gives is called in the module that has it; its body changes nothing in another.
/// A constructor, a field's first value, a generic, a variable, an enum: all of them are read there as written.
pub fn skeleton(text: &str) -> String {
    use oxc_ast::ast::{ClassElement, MethodDefinitionKind};
    let allocator = oxc_allocator::Allocator::default();
    let (_, blank) = crate::decorators::taken(text);
    let parsed = oxc_parser::Parser::new(&allocator, &blank, oxc_span::SourceType::ts()).parse();
    if parsed.fatal_error || parsed.diagnostics.has_errors() {
        return text.to_string();
    }
    let mut cut: Vec<Span> = Vec::new();
    let function = |f: &oxc_ast::ast::Function, cut: &mut Vec<Span>| {
        if let (None, Some(_), Some(body)) = (&f.type_parameters, &f.return_type, &f.body) {
            cut.push(body.span);
        }
    };
    let class = |c: &oxc_ast::ast::Class, cut: &mut Vec<Span>| {
        if c.type_parameters.is_some() {
            return;
        }
        for e in &c.body.body {
            if let ClassElement::MethodDefinition(m) = e
                && m.kind != MethodDefinitionKind::Constructor
            {
                function(&m.value, cut);
            }
        }
    };
    for s in &parsed.program.body {
        match crate::syntax::top(s) {
            crate::syntax::Top::Function { decl, .. } => function(decl, &mut cut),
            crate::syntax::Top::Class { decl, .. } => class(decl, &mut cut),
            _ => {}
        }
    }
    cut.sort_by_key(|s| s.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for span in cut {
        let (start, end) = (span.start as usize, span.end as usize);
        if start < at || end > text.len() {
            continue;
        }
        out.push_str(&text[at..start]);
        out.push_str("{}");
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// A part of the program: a folder, or folders that import each other.
#[derive(Clone, Debug)]
pub struct Unit {
    pub name: String,
    pub files: Vec<PathBuf>,
}

/// The units of the program whose files and imports are [graph] (files::graph), in an order where a unit comes after those it
/// imports. Each folder is one; folders that import each other, around, are one together.
pub fn units_of(root: &Path, graph: &[(PathBuf, Vec<PathBuf>)]) -> Vec<Unit> {
    let folder = |file: &Path| file.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut index: HashMap<PathBuf, usize> = HashMap::new();
    for (file, _) in graph {
        let f = folder(file);
        if !index.contains_key(&f) {
            index.insert(f.clone(), folders.len());
            folders.push(f);
        }
    }
    let mut edges: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); folders.len()];
    for (file, imports) in graph {
        let from = index[&folder(file)];
        for to in imports.iter().filter_map(|i| index.get(&folder(i))) {
            if *to != from {
                edges[from].insert(*to);
            }
        }
    }
    // the strongly connected components (Tarjan), each found after those it reaches: an order where what is imported is first
    let components = strongly_connected(&edges);
    components
        .iter()
        .map(|members| {
            let mut names: Vec<String> = members.iter().map(|&m| place(root, &folders[m])).map(|p| if p.is_empty() { ".".into() } else { p }).collect();
            names.sort();
            let mut files: Vec<PathBuf> = graph.iter().map(|(f, _)| f).filter(|f| members.contains(&index[&folder(f)])).cloned().collect();
            files.sort();
            Unit { name: format!("wts:{}", names.join("+")), files }
        })
        .collect()
}

fn strongly_connected(edges: &[BTreeSet<usize>]) -> Vec<Vec<usize>> {
    struct State<'e> {
        edges: &'e [BTreeSet<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    fn visit(s: &mut State, v: usize) {
        s.index[v] = Some(s.next);
        s.low[v] = s.next;
        s.next += 1;
        s.stack.push(v);
        s.on[v] = true;
        for &w in s.edges[v].iter() {
            match s.index[w] {
                None => {
                    visit(s, w);
                    s.low[v] = s.low[v].min(s.low[w]);
                }
                Some(i) if s.on[w] => s.low[v] = s.low[v].min(i),
                _ => {}
            }
        }
        if Some(s.low[v]) == s.index[v] {
            let mut members = Vec::new();
            while let Some(w) = s.stack.pop() {
                s.on[w] = false;
                members.push(w);
                if w == v {
                    break;
                }
            }
            members.sort();
            s.out.push(members);
        }
    }
    let n = edges.len();
    let mut s = State { edges, index: vec![None; n], low: vec![0; n], on: vec![false; n], stack: Vec::new(), next: 0, out: Vec::new() };
    for v in 0..n {
        if s.index[v].is_none() {
            visit(&mut s, v);
        }
    }
    s.out
}

/// The module that has what is one for all the modules.
pub fn runtime_module(throws: bool, looks: bool) -> String {
    let tag = if throws { format!("(tag $thrown (export \"{THROWN}\") (param anyref))\n") } else { String::new() };
    let globals =
        if looks { "(global $wts.index (export \"wts.index\") (mut i32) (i32.const 0))\n(global $wts.count (export \"wts.count\") (mut i32) (i32.const 0))\n" } else { "" };
    format!(";; Made by wtsc: what the modules of a build by modules share.\n(module\n{tag}{globals})\n")
}

pub const THROWN: &str = "wts:thrown";

impl<'a> Compiler<'a> {
    /// The file of what stands at [at].
    fn path_at(&self, at: Span) -> &Path {
        &self.files[self.src.file_at(at)].path
    }

    /// What is written at [at] is another module's: the module it is imported from, and the name it has there. None: of this one,
    /// or not a build by modules.
    pub fn imported_from(&self, at: Span, name: &str) -> Option<(String, String)> {
        let units = self.units.as_ref()?;
        let path = self.path_at(at);
        if units.own.contains(path) {
            return None;
        }
        let module = units.module_of.get(path)?.clone();
        Some((module, self.cross_name(at, name)))
    }

    /// The name by which what is written at [at] and named [name] in the text crosses between modules.
    pub fn cross_name(&self, at: Span, name: &str) -> String {
        let units = self.units.as_ref().expect("a build by modules");
        let path = self.path_at(at);
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        format!("{}#{}", place(&units.root, path), plain(name.trim_start_matches('$'), &stem))
    }

    /// The export of what this module has, that another may import: None where it is no build by modules.
    pub fn export_to_others(&self, at: Span, name: &str) -> Option<String> {
        let units = self.units.as_ref()?;
        units.own.contains(self.path_at(at)).then(|| self.cross_name(at, name))
    }

    /// A part of the class [me] named [name] (`$P.new`): where the class is another module's, it is imported, and its body read
    /// all the same, for what it leaves to the parts after it (a constructor that is cut); where it is this module's, the name
    /// other modules import it by.
    pub fn unit_member(&mut self, me: &crate::types::ClassRef, name: &str) -> Option<String> {
        self.units.as_ref()?;
        if !self.classes[me.id].env.is_empty() {
            return None;
        }
        let at = self.classes[me.id].decl.span;
        if let Some((module, key)) = self.imported_from(at, name) {
            self.importing = Some((module, key, true));
            return None;
        }
        self.export_to_others(at, name)
    }

    /// Whether the functions of the file at [at] export their names to the page: in a build by modules, only those of the files
    /// that the build was given.
    pub fn exports_to_page(&self, at: Span) -> bool {
        self.units.as_ref().is_none_or(|u| u.entries.contains(self.path_at(at)))
    }

    /// An interface of another module is used where [at] is: not yet.
    pub fn interface_of_this_module(&self, interface: crate::interfaces::InterfaceId, at: Span) -> Res<()> {
        if self.units.is_none() {
            return Ok(());
        }
        let decl = self.interfaces[interface].decl.span;
        if self.imported_from(decl, "").is_some() {
            return self.fail(
                at,
                format!(
                    "{} is an interface of another module: in a build by modules an interface is implemented and called in its own module (not yet across modules)",
                    self.interfaces[interface].me.name
                ),
            );
        }
        Ok(())
    }

    /// The names that a build by modules imports where nothing in the module names them are taken out.
    pub fn without_unused_imports(&self, out: &mut Vec<String>) {
        if self.units.is_none() {
            return;
        }
        let named = |line: &str| -> Option<String> {
            let rest = line.strip_prefix("(import \"").or_else(|| line.strip_prefix("(func $").filter(|_| line.contains("(import \"")).map(|_| line))?;
            let at = rest.find(" $")?;
            Some(rest[at + 1..].split([' ', ')']).next().unwrap_or_default().to_string())
        };
        let ours: Vec<(usize, String)> =
            out.iter().enumerate().filter(|(_, l)| l.contains("#") && l.contains("(import \"wts:")).filter_map(|(i, l)| named(l).map(|n| (i, n))).collect();
        if ours.is_empty() {
            return;
        }
        let mut used: HashSet<String> = HashSet::new();
        for (i, line) in out.iter().enumerate() {
            if ours.iter().any(|(j, _)| *j == i) {
                continue;
            }
            for (at, _) in line.match_indices('$') {
                used.insert(line[at..].split([' ', ')', '(', '\n']).next().unwrap_or_default().to_string());
            }
        }
        let drop: HashSet<usize> = ours.iter().filter(|(_, n)| !used.contains(n)).map(|(i, _)| *i).collect();
        let mut i = 0;
        out.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names() {
        assert_eq!(plain("f", "list"), "f");
        assert_eq!(plain("f@list", "list"), "f");
        assert_eq!(plain("f@list.2", "list"), "f");
        assert_eq!(plain("P@list.get", "list"), "P.get");
        assert_eq!(plain("P@list.2.new", "list"), "P.new");
        assert_eq!(plain("C::x", "list"), "C::x");
        assert_eq!(plain("P@listy.get", "list"), "P@listy.get");
    }

    #[test]
    fn a_body_is_not_in_the_skeleton() {
        let a = "export function f(x: i32): i32 { return x + 1; }\nexport function g<T>(x: T): T { return x; }\nclass P { x: i32 = 3; constructor() { this.x = 4; } get(): i32 { return this.x; } }\nconst N: i32 = 5;\n";
        let b = a.replace("x + 1", "x + 2").replace("return this.x;", "return this.x * 2;");
        assert_eq!(skeleton(a), skeleton(&b));
        for other in
            [a.replace("x: T): T { return x;", "x: T): T { return x!;"), a.replace("this.x = 4", "this.x = 5"), a.replace("= 5", "= 6"), a.replace("x: i32 = 3", "x: i32 = 2")]
        {
            assert_ne!(skeleton(a), skeleton(&other), "{other}");
        }
    }

    #[test]
    fn folders_that_import_each_other_are_one() {
        let r = PathBuf::from("/p");
        let g = vec![
            (r.join("main.wts"), vec![r.join("a/x.wts")]),
            (r.join("a/x.wts"), vec![r.join("b/y.wts")]),
            (r.join("b/y.wts"), vec![r.join("a/z.wts"), r.join("c/w.wts")]),
            (r.join("a/z.wts"), vec![]),
            (r.join("c/w.wts"), vec![]),
        ];
        let units = units_of(&r, &g);
        let names: Vec<_> = units.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(names, ["wts:c", "wts:a+b", "wts:."]);
        assert_eq!(units[1].files.len(), 3);
    }
}

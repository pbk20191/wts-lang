//! The files of a module: those given, and what they import from each other. All become one text, each at its own offset, so a place
//! in the text says the file. A file's names are its own: another sees what is exported, by `import { a } from './other'`; or by
//! `from 'lib'`, a name that the table of modules says the file of.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::VisitMut;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::compiler::Compiler;
use crate::fx::{HashMap, HashSet};
use crate::source::{Res, Source};
use crate::syntax::{Top, single_name, top};

/// The end of a source's name: WebAssembly TypeScript. The tests have the same in ../test/helpers.mjs.
pub const EXTENSION: &str = "wts";

#[derive(Clone)]
pub struct File<'a> {
    pub path: PathBuf,
    pub program: &'a Program<'a>,
    /// It was given, not found by an import: the functions it exports are exports of the module.
    pub is_entry: bool,
    /// Its decorators (decorators.rs), in their order.
    pub tags: Vec<crate::decorators::Tag>,
    /// The declarations that stand for what is imported of other Wasm modules (ambient.rs), by where each begins: module and name.
    pub outside: HashMap<u32, (&'a str, &'a str)>,
    /// The file each import and each `export .. from` names, in their order.
    imports: Vec<usize>,
    /// `export { a } from './other'`: the file that has it.
    handed: HashMap<&'a str, usize>,
    pub names: HashMap<&'a str, Name>,
}

/// What a name of a file stands for.
#[derive(Clone)]
pub struct Name {
    /// Its name in the module: the same, or `name@file` where another file has one of that name already.
    unique: Rc<str>,
    exported: bool,
    imported: bool,
}

/// Moves a parsed file to its place in the text of all.
struct Shift(u32);

impl VisitMut<'_> for Shift {
    fn visit_span(&mut self, span: &mut Span) {
        span.start += self.0;
        span.end += self.0;
    }
}

/// `a/b/../c`, without asking the disk.
pub fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            _ => out.push(part),
        }
    }
    out
}

/// What a build read, for the cache to keep its result by (cache.rs).
#[derive(Default)]
pub struct Record {
    /// Every file, and its text, in the order it was read.
    pub read: Vec<(PathBuf, String)>,
    /// What each file that the last reading read imports, the file itself first: the graph of the module.
    pub graph: Vec<(PathBuf, Vec<PathBuf>)>,
}

/// The texts that a build read, by their paths: what the readings of the same build in other threads read in place of the disk
/// (compiler.rs, check_unbuilt), so that each reads the very texts of the first. Of each thread.
pub type Texts = std::sync::Arc<HashMap<PathBuf, String>>;

thread_local! {
    static GIVEN: std::cell::RefCell<Option<Texts>> = const { std::cell::RefCell::new(None) };
    static TAKEN: std::cell::RefCell<Option<HashMap<PathBuf, String>>> = const { std::cell::RefCell::new(None) };
    static RECORD: std::cell::RefCell<Option<Record>> = const { std::cell::RefCell::new(None) };
}

/// From here on, what this thread reads is noted; what was noted before is forgotten.
pub fn record() {
    RECORD.set(Some(Record::default()));
}

/// What was noted since [record], and no more from here on.
pub fn recorded() -> Record {
    RECORD.take().unwrap_or_default()
}

/// The files of this thread are read from [texts]; None: from the disk again.
pub fn read_from(texts: Option<Texts>) {
    GIVEN.set(texts);
}

/// [then], and the text of every file that it read.
pub fn taking<T>(then: impl FnOnce() -> T) -> (T, Texts) {
    TAKEN.set(Some(HashMap::default()));
    let done = then();
    (done, std::sync::Arc::new(TAKEN.take().unwrap_or_default()))
}

/// Notes in the record of this thread, where there is one.
fn note(what: impl FnOnce(&mut Record)) {
    if GIVEN.with_borrow(Option::is_none) {
        RECORD.with_borrow_mut(|r| r.as_mut().map(what));
    }
}

/// The text of a source.
fn read_source(path: &Path) -> std::io::Result<String> {
    if let Some(text) = GIVEN.with_borrow(|given| given.as_ref().and_then(|g| g.get(path).cloned())) {
        return Ok(text);
    }
    let text = read_disk(path)?;
    TAKEN.with_borrow_mut(|taken| {
        if let Some(taken) = taken {
            taken.insert(path.to_path_buf(), text.clone());
        }
    });
    Ok(text)
}

fn read_disk(path: &Path) -> std::io::Result<String> {
    let unsaved = crate::setting::of(|s| s.unsaved.iter().find(|(file, _)| file == path).map(|(_, text)| text.clone()));
    let text = crate::vfs::read_to_string(unsaved.as_deref().unwrap_or(path))?;
    note(|r| r.read.push((path.to_path_buf(), text.clone())));
    Ok(text)
}

/// One and the same file, however it was written.
fn identity(path: &Path) -> PathBuf {
    if crate::vfs::disk() { std::fs::canonicalize(path).unwrap_or_else(|_| path.into()) } else { path.into() }
}

/// `lib` is a file; `lib/` is a folder, of what is written after it.
#[derive(Default, Clone)]
/// The second: the module has the reporter of its codes (--reporter), the function "fail" of the Wasm module "wts", without a
/// source that imports it: where `wts` is a name of the table, no file can.
/// The third: the files that the build says are shared with other modules (--shared, shared.rs).
pub struct ModuleTable(pub Vec<(String, PathBuf)>, pub bool, pub Vec<PathBuf>);

impl ModuleTable {
    /// The file of an import of [named] in [from]; None: the name is not known.
    fn find(&self, from: &Path, named: &str) -> Option<PathBuf> {
        let known = |(name, path): &(String, PathBuf)| match named.strip_prefix(name.as_str())? {
            "" => Some(path.clone()),
            rest if name.ends_with('/') && !rest.split('/').any(|part| matches!(part, "" | "." | "..")) => Some(path.join(rest)),
            _ => None,
        };
        let is_path = named.starts_with("./") || named.starts_with("../");
        let mut file = if is_path { normal(&from.with_file_name("").join(named)) } else { normal(&self.0.iter().find_map(known)?) };
        // an import is written without it; a file of the table has its whole name
        if is_path || file.extension().is_none_or(|e| e != EXTENSION) {
            file.as_mut_os_string().push(".");
            file.as_mut_os_string().push(EXTENSION);
        }
        Some(file)
    }
}

/// What `import .. from` and `export .. from` name.
fn source_of<'a>(s: &'a Statement<'a>) -> Option<&'a StringLiteral<'a>> {
    match s {
        Statement::ImportDeclaration(i) => Some(&i.source),
        Statement::ExportFromDeclaration(e) => Some(&e.source),
        _ => None,
    }
}

/// Reads and parses the files given and all they import.
pub fn load<'a>(allocator: &'a Allocator, entries: &[PathBuf], modules: &ModuleTable) -> Res<(Source<'a>, Vec<File<'a>>)> {
    let (mut files, mut text, mut places) = (Vec::new(), String::new(), Vec::new());
    let mut known: HashMap<PathBuf, usize> = HashMap::default();
    let mut waiting = VecDeque::new();
    let mut outside = crate::ambient::Outside::default();
    let mut reported = false;
    for path in entries {
        let path = normal(&crate::vfs::absolute(path).map_err(|e| format!("{}: {e}", path.display()))?);
        if known.insert(identity(&path), known.len()).is_none() {
            waiting.push_back((path, None::<String>));
        }
    }
    let given = waiting.len();
    while let Some((path, from)) = waiting.pop_front() {
        let read = read_source(&path).map_err(|e| format!("{}{}: {e}", from.map_or(String::new(), |place| format!("{place}: ")), path.display()))?;
        let read: &'a str = allocator.alloc_str(&read);
        let start = u32::try_from(text.len()).ok().filter(|s| s.checked_add(read.len() as u32 + 1).is_some()).ok_or("the sources are too long")?;
        // the parser reads it without the decorators; the places are the same
        let (tags, blank) = crate::decorators::taken(read);
        let mut tags: Vec<_> = tags.into_iter().map(|t| t.moved(start)).collect();
        let mut parsed = Parser::new(allocator, allocator.alloc_str(&blank), SourceType::ts()).parse();
        let alone = Source::new(vec![(path.display().to_string(), 0)], read);
        if parsed.fatal_error || parsed.diagnostics.has_errors() {
            let messages: Vec<_> = parsed
                .diagnostics
                .errors()
                .map(|d| {
                    let at = d.labels.first().map_or(0, |l| l.offset());
                    format!("{}: {}", alone.place(Span::new(at, at)), d.message)
                })
                .collect();
            return Err(messages.join("\n"));
        }
        if crate::ambient::is_declarations(&path) {
            // declare module "name" { .. }: what other modules give. Nothing of it is in this module until a file imports it.
            outside.read(&path, read)?;
            parsed.program.body.clear();
            places.push((path.display().to_string(), text.len()));
            text += read;
            text.push('\n');
            files.push(File { path, program: allocator.alloc(parsed.program), is_entry: false, tags: Vec::new(), outside: HashMap::default(), imports: Vec::new(), handed: HashMap::default(), names: HashMap::default() });
            continue;
        }
        let mut imports = Vec::new();
        // `import { now } from "ffi"`, where a file .d.EXT that this one imports declares the module "ffi": the declarations that
        // stand for it, after the end of the file's text, and the statements that they take the place of
        let (mut declared, mut taken, mut from_outside) = (String::new(), HashSet::default(), Vec::new());
        let mut classes_here: HashSet<String> = HashSet::default();
        for s in &parsed.program.body {
            let Some(source) = source_of(s) else { continue };
            let named = source.value.as_str().unwrap_or_default();
            let found = modules.find(&path, named);
            if let Some(other) = found.as_ref().filter(|o| crate::ambient::is_declarations(o)) {
                let text = read_source(other).map_err(|e| format!("{}: {}: {e}", alone.place(source.span), other.display()))?;
                outside.read(other, &text)?;
            }
            if outside.declares(named) {
                if found.is_some() {
                    return alone.fail(source.span, format!("{named} is a module that is declared (declare module \"{named}\") and a name of the table of files: one of the two"));
                }
                let Statement::ImportDeclaration(import) = s else {
                    return alone.fail(source.span, format!("{named} is a module of the outside: import {{ name }} from \"{named}\", and export {{ name }} after it"));
                };
                for one in import.specifiers.iter().flatten() {
                    let ImportDeclarationSpecifier::ImportSpecifier(one) = one else {
                        return alone.fail(one.span(), "an import names what it takes: import { a } from");
                    };
                    let name = read[one.imported.span().start as usize..one.imported.span().end as usize].trim_matches(['"', '\'']);
                    let Some(lines) = outside.declarations(named, name, one.local.name.as_str()) else {
                        return alone.fail(one.span, format!("the module \"{named}\" declares no {name}"));
                    };
                    for line in lines {
                        // a class comes with the classes that it names: each once in a file, under its own name
                        let class = line.strip_prefix("declare class ").or_else(|| line.strip_prefix("interface ")).map(|rest| rest[..rest.find([' ', '{']).unwrap_or(rest.len())].to_string());
                        if let Some(class) = &class {
                            if one.local.name.as_str() != name && class.as_str() == one.local.name.as_str() {
                                return alone.fail(one.span, "a class of another module is imported under its own name");
                            }
                            if !classes_here.insert(class.clone()) {
                                continue;
                            }
                        }
                        let name = class.as_deref().unwrap_or(name);
                        // the hints of a function stand before its declaration
                        let hints = if line.starts_with('@') { line.find("declare ").unwrap_or(0) } else { 0 };
                        from_outside.push((declared.len() + hints, allocator.alloc_str(named) as &'a str, allocator.alloc_str(name) as &'a str));
                        declared += &line;
                    }
                }
                taken.insert(s.span().start);
                continue;
            }
            let Some(other) = found else {
                let known: Vec<_> = modules.0.iter().map(|m| m.0.as_str()).collect();
                let known = if known.is_empty() { String::new() } else { format!(", or by a name of the table ({})", known.join(", ")) };
                return alone.fail(source.span, format!("{named}: an import is of a file of the module, by its path (./other){known}"));
            };
            if let Some(short) = [EXTENSION, "ts"].iter().find_map(|e| named.strip_suffix(e)?.strip_suffix('.')) {
                return alone.fail(source.span, format!("{named}: an import is written without the end of the file's name: {short}"));
            }
            let next = known.len();
            imports.push(*known.entry(identity(&other)).or_insert_with(|| {
                waiting.push_back((other, Some(alone.place(source.span))));
                next
            }));
        }
        if modules.1 && !std::mem::replace(&mut reported, true) {
            from_outside.push((declared.len(), "wts", "fail"));
            declared += "declare function fail$reporter(code: i32): void;\n";
        }
        parsed.program.body.retain(|s| !taken.contains(&s.span().start));
        Shift(start).visit_program(&mut parsed.program);
        places.push((path.display().to_string(), text.len()));
        text += read;
        text.push('\n');
        let mut outside_here = HashMap::default();
        if !declared.is_empty() {
            let after = u32::try_from(text.len()).ok().filter(|s| s.checked_add(declared.len() as u32 + 1).is_some()).ok_or("the sources are too long")?;
            let declared: &'a str = allocator.alloc_str(&declared);
            let (hints, blank) = crate::decorators::taken(declared);
            tags.extend(hints.into_iter().map(|t| t.moved(after)));
            let mut more = Parser::new(allocator, allocator.alloc_str(&blank), SourceType::ts()).parse();
            if more.fatal_error || more.diagnostics.has_errors() {
                let said: Vec<_> = more.diagnostics.errors().map(|d| d.message.to_string()).collect();
                return Err(format!("{}: what it imports of the outside is not declared as a function or a memory: {}", path.display(), said.join("; ")));
            }
            Shift(after).visit_program(&mut more.program);
            for s in more.program.body {
                parsed.program.body.push(s);
            }
            outside_here = from_outside.into_iter().map(|(at, module, name)| (after + at as u32, (module, name))).collect();
            text += declared;
            text.push('\n');
        }
        let is_entry = files.len() < given;
        files.push(File { path, program: allocator.alloc(parsed.program), is_entry, tags, outside: outside_here, imports, handed: HashMap::default(), names: HashMap::default() });
    }
    note(|r| r.graph = graph(&files));
    Ok((Source::new(places, allocator.alloc_str(&text)), files))
}

/// Each file, and the files that it imports and hands on from, in their order.
pub fn graph(files: &[File]) -> Vec<(PathBuf, Vec<PathBuf>)> {
    files.iter().map(|f| (f.path.clone(), f.imports.iter().map(|&i| files[i].path.clone()).collect())).collect()
}

impl<'a> Compiler<'a> {
    pub fn programs(&self) -> Vec<&'a Program<'a>> {
        self.files.iter().map(|f| f.program).collect()
    }

    /// Gives every name at the top of a file its name in the module, then joins the imports to them.
    pub fn name_all(&mut self) -> Res<()> {
        let mut taken = HashSet::default();
        for file in 0..self.files.len() {
            for s in &self.files[file].program.body {
                match top(s) {
                    Top::Class { decl, .. } if decl.declare && (0..=8).any(|back| self.files[file].outside.contains_key(&decl.span.start.wrapping_sub(back))) => {
                        // a class of another module: one name in the module for all files that import it (foreign.rs)
                        let (module, _) = (0..=8).find_map(|back| self.files[file].outside.get(&decl.span.start.wrapping_sub(back)).copied()).expect("found above");
                        let Some(id) = &decl.id else { return self.fail(decl.span, "a class has a name") };
                        let unique: Rc<str> = format!("{module}:{}", id.name).into();
                        taken.insert(unique.clone());
                        if self.files[file].names.insert(id.name.as_str(), Name { unique, exported: false, imported: false }).is_some() {
                            return self.fail(id.span, format!("{} is declared twice", id.name));
                        }
                    }
                    Top::Class { decl, exported } => self.name_one(file, decl.id.as_ref(), exported, &mut taken)?,
                    Top::Interface { decl, exported } => self.name_one(file, Some(&decl.id), exported, &mut taken)?,
                    Top::Alias { decl, exported } => self.name_one(file, Some(&decl.id), exported, &mut taken)?,
                    Top::Enum { decl, exported } => self.name_one(file, Some(&decl.id), exported, &mut taken)?,
                    Top::Function { decl, exported, .. } => self.name_one(file, decl.id.as_ref(), exported, &mut taken)?,
                    Top::Variables { decl, exported } => {
                        for d in &decl.declarations {
                            if single_name(&d.id).is_some() {
                                self.name_one(file, d.id.get_binding_identifier(), exported, &mut taken)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for file in 0..self.files.len() {
            let mut others = self.files[file].imports.clone().into_iter();
            for s in &self.files[file].program.body {
                let from = source_of(s).and_then(|_| others.next());
                match s {
                    Statement::ExportNamedDeclaration(e) => self.export_names(file, e)?,
                    Statement::ExportFromDeclaration(e) => self.hand_on(file, from.expect("one for each"), e)?,
                    _ => {}
                }
            }
        }
        for file in 0..self.files.len() {
            let mut others = self.files[file].imports.clone().into_iter();
            for s in &self.files[file].program.body {
                let from = source_of(s).and_then(|_| others.next());
                match (s, from) {
                    (Statement::ImportDeclaration(i), Some(from)) => self.import_names(file, from, i)?,
                    (Statement::ExportFromDeclaration(e), Some(from)) => {
                        for one in &e.specifiers {
                            self.exported(from, self.src.text_of(one.local.span()), one.span, e.source.value.as_str().unwrap_or_default())?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn name_one(&mut self, file: usize, id: Option<&BindingIdentifier<'a>>, exported: bool, taken: &mut HashSet<Rc<str>>) -> Res<()> {
        let Some(id) = id else { return Ok(()) };
        let name = id.name.as_str();
        let mut unique: Rc<str> = name.into();
        let stem = self.files[file].path.file_stem().unwrap_or_default().to_string_lossy().replace(|c: char| !c.is_ascii_alphanumeric(), "_");
        let mut n = 1;
        while !taken.insert(unique.clone()) {
            unique = if n == 1 { format!("{name}@{stem}") } else { format!("{name}@{stem}.{n}") }.into();
            n += 1;
        }
        if self.files[file].names.insert(name, Name { unique, exported, imported: false }).is_some() {
            return self.fail(id.span, format!("{name} is declared twice"));
        }
        Ok(())
    }

    fn export_names(&mut self, file: usize, e: &'a ExportNamedDeclaration<'a>) -> Res<()> {
        for one in &e.specifiers {
            let name = self.src.text_of(one.local.span());
            if self.src.text_of(one.exported.span()) != name {
                return self.fail(one.span, "an export has the name of what it exports");
            }
            match self.files[file].names.get_mut(name) {
                Some(n) => n.exported = true,
                None => {
                    // a function of the outside with several lists of parameters (ambient.rs) is a name for each
                    let many = several(name);
                    let mut any = false;
                    for n in self.files[file].names.iter_mut().filter(|n| many(n.0)) {
                        (n.1.exported, any) = (true, true);
                    }
                    if !any {
                        return self.fail(one.span, format!("{name} is not declared in this file"));
                    }
                }
            }
        }
        Ok(())
    }

    /// `export { a } from './other'`: a name of the other file, not of this one.
    fn hand_on(&mut self, file: usize, from: usize, e: &'a ExportFromDeclaration<'a>) -> Res<()> {
        for one in &e.specifiers {
            let name = self.src.text_of(one.local.span());
            if self.src.text_of(one.exported.span()) != name {
                return self.fail(one.span, "an export has the name of what it exports");
            }
            if self.files[file].handed.insert(name, from).is_some() {
                return self.fail(one.span, format!("{name} is exported twice"));
            }
        }
        Ok(())
    }

    /// What the file [from], written [named], exports as [name], itself or from another.
    fn exported(&self, from: usize, name: &str, at: Span, named: &str) -> Res<Name> {
        let mut file = from;
        for _ in 0..=self.files.len() {
            match (self.files[file].names.get(name), self.files[file].handed.get(name)) {
                (Some(n), _) if n.exported && !n.imported => return Ok(Name { imported: true, exported: false, ..n.clone() }),
                (_, Some(&next)) => file = next,
                (Some(n), _) if !n.imported => return self.fail(at, format!("{name} is not exported by {named}")),
                _ => return self.fail(at, format!("{named} has no {name}")),
            }
        }
        self.fail(at, format!("{name} is exported in a circle"))
    }

    fn import_names(&mut self, file: usize, from: usize, i: &'a ImportDeclaration<'a>) -> Res<()> {
        let named = i.source.value.as_str().unwrap_or_default();
        // a file of declarations is imported for what it declares, without names: import './host.d'
        if i.specifiers.is_none() && crate::ambient::is_declarations(&self.files[from].path) {
            return Ok(());
        }
        let Some(list) = i.specifiers.as_ref().filter(|l| !l.is_empty()) else { return self.fail(i.span, "an import names what it takes: import { a } from") };
        for one in list {
            let ImportDeclarationSpecifier::ImportSpecifier(one) = one else { return self.fail(one.span(), "an import names what it takes: import { a } from") };
            let name = self.src.text_of(one.imported.span());
            let theirs = match self.exported(from, name, one.span, named) {
                Ok(theirs) => theirs,
                Err(e) => {
                    let many = several(name);
                    let all: Vec<&'a str> = self.files.iter().flat_map(|f| f.names.keys().copied()).filter(|n| many(n)).collect::<HashSet<_>>().into_iter().collect();
                    let mut any = false;
                    for n in all {
                        if let Ok(theirs) = self.exported(from, n, one.span, named) {
                            if one.local.name.as_str() != name {
                                return self.fail(one.span, format!("{name} has several lists of parameters: it is imported under its own name"));
                            }
                            self.files[file].names.insert(n, theirs);
                            any = true;
                        }
                    }
                    if any {
                        continue;
                    }
                    return Err(e);
                }
            };
            if self.files[file].names.insert(one.local.name.as_str(), theirs).is_some() {
                return self.fail(one.span, format!("{} is declared twice", one.local.name));
            }
        }
        Ok(())
    }

    /// What [name] stands for where it is written, [at]: its name in the module.
    pub fn unique(&self, name: &str, at: Span) -> Option<Rc<str>> {
        self.name_at(name, at).map(|n| n.unique.clone())
    }

    pub fn is_imported(&self, name: &str, at: Span) -> bool {
        self.name_at(name, at).is_some_and(|n| n.imported)
    }

    fn name_at(&self, name: &str, at: Span) -> Option<&Name> {
        let file = &self.files[self.src.file_at(at)];
        // declarations without imports (what a kernel exports, for bind-rust) see the names of the files given with them
        let is_declarations = || file.path.as_os_str().as_encoded_bytes().ends_with(b".d.ts");
        file.names.get(name).or_else(|| if is_declarations() { self.files.iter().find_map(|f| f.names.get(name)) } else { None })
    }
}

/// Whether a name is `name$2`: [name] with one of several lists of parameters (ambient.rs).
fn several<'n>(name: &'n str) -> impl Fn(&&str) -> bool + 'n {
    move |n| n.strip_prefix(name).and_then(|r| r.strip_prefix('$')).is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
}

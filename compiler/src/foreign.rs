//! The types of another Wasm module, used here as they are there.
//!
//! The binary is what is true: `--wasm m=x.wasm` names it, and the definitions of the types that a program uses are copied out
//! of it, whole recursion groups, in its order, with the same finality, supertypes and mutability. The two modules then have the
//! same types, whether they are linked by the host or merged by wasm-merge: nothing is cast where a value goes from one to the
//! other. A source only names them, through a file of declarations that `bind` writes from the binary:
//!
//! ```ts
//! declare module "m" {
//!   export class P { x: i32; readonly y: f64; next: P | null; constructor(x: i32, y: f64, next: P | null); }
//!   export class Q extends P { z: i32; constructor(x: i32, y: f64, next: P | null, z: i32); }
//!   export function make(x: i32): P;
//!   export const origin: P;
//!   export let count: i32;
//! }
//! ```
//!
//! - a class of it is a struct with the fields of the binary and nothing else (plain, vobject.rs): a read is `struct.get`, a
//!   write `struct.set`, `new P(..)` with every field is `struct.new`. It has no methods of ours;
//! - a declaration that says another thing than the binary stops the build;
//! - a class of ours may extend one that is not final there: it adds fields and methods that are called by name;
//! - the name of a type: that of the name section, with what is no letter, digit or `_` as `_`; a type without a name is `t<index>`.
//!   The same for a field: its name, or `f<index>`. In the module that is written the types are `$m:Name`.

use std::collections::BTreeSet;
use std::rc::Rc;

use oxc_ast::ast::{ClassElement, VariableDeclaration, VariableDeclarationKind};
use oxc_span::{GetSpan, Span};
use wasmparser::{AbstractHeapType, CompositeInnerType, ExternalKind, FieldType, FuncType, HeapType, KnownCustom, Name, Parser, Payload, StorageType, StructType, SubType, TypeRef, ValType};

use crate::compiler::{Compiler, Field, Global, Param};
use crate::fx::HashMap;
use crate::named::Named;
use crate::source::Res;
use crate::syntax::single_name;
use crate::types::{ClassId, Type};

pub struct Binary {
    pub module: String,
    pub path: String,
    pub types: Vec<SubType>,
    /// The first type of each group, how many, and whether it is written with `rec`.
    groups: Vec<(u32, u32, bool)>,
    names: Vec<String>,
    by_name: HashMap<String, u32>,
    fields: HashMap<(u32, u32), String>,
    /// The type of each exported function.
    pub functions: Vec<(String, u32)>,
    pub globals: Vec<(String, ValType, bool)>,
}

fn word(name: &str) -> String {
    let mut out: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

/// The names of the fields in the section "name", those of a type in their order. wasmparser stops where they do not stand so, and Binaryen
/// 132 writes them as they lie in a hash map: in another order on Linux. What cannot be read is left out: they are names.
pub fn field_names(section: &[u8]) -> Vec<(u32, Vec<(u32, &str)>)> {
    fn number(bytes: &mut &[u8]) -> Option<u32> {
        let (mut value, mut shift) = (0, 0);
        loop {
            let (&byte, rest) = bytes.split_first()?;
            *bytes = rest;
            value |= u32::from(byte & 0x7f).checked_shl(shift)?;
            shift += 7;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
    }
    fn part<'b>(bytes: &mut &'b [u8]) -> Option<&'b [u8]> {
        let length = number(bytes)? as usize;
        let (part, rest) = bytes.split_at_checked(length)?;
        *bytes = rest;
        Some(part)
    }
    fn fields<'b>(bytes: &mut &'b [u8], out: &mut Vec<(u32, Vec<(u32, &'b str)>)>) -> Option<()> {
        for _ in 0..number(bytes)? {
            let ty = number(bytes)?;
            let mut names = Vec::new();
            for _ in 0..number(bytes)? {
                names.push((number(bytes)?, std::str::from_utf8(part(bytes)?).ok()?));
            }
            names.sort_unstable();
            out.push((ty, names));
        }
        Some(())
    }
    const FIELDS: u8 = 10;
    let (mut rest, mut out) = (section, Vec::new());
    while let Some((&id, after)) = rest.split_first() {
        rest = after;
        let Some(mut inside) = part(&mut rest) else { break };
        if id == FIELDS {
            fields(&mut inside, &mut out);
        }
    }
    out
}

fn abstract_name(ty: AbstractHeapType) -> &'static str {
    match ty {
        AbstractHeapType::Func => "func",
        AbstractHeapType::Extern => "extern",
        AbstractHeapType::Any => "any",
        AbstractHeapType::None => "none",
        AbstractHeapType::NoExtern => "noextern",
        AbstractHeapType::NoFunc => "nofunc",
        AbstractHeapType::Eq => "eq",
        AbstractHeapType::Struct => "struct",
        AbstractHeapType::Array => "array",
        AbstractHeapType::I31 => "i31",
        AbstractHeapType::Exn => "exn",
        AbstractHeapType::NoExn => "noexn",
        _ => "cont",
    }
}

impl Binary {
    pub fn read(module: &str, path: &std::path::Path) -> Result<Self, String> {
        Binary::of(module, path, &crate::vfs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
    }

    /// [bytes], which are shown as [path] where something is wrong with them.
    pub fn of(module: &str, path: &std::path::Path, bytes: &[u8]) -> Result<Self, String> {
        let text = |e: wasmparser::BinaryReaderError| format!("{}: {e}", path.display());
        let mut b = Binary { module: module.into(), path: path.display().to_string(), types: Vec::new(), groups: Vec::new(), names: Vec::new(), by_name: HashMap::default(), fields: HashMap::default(), functions: Vec::new(), globals: Vec::new() };
        let (mut functions, mut globals, mut exports, mut named) = (Vec::new(), Vec::new(), Vec::new(), HashMap::default());
        for payload in Parser::new(0).parse_all(bytes) {
            match payload.map_err(text)? {
                Payload::TypeSection(section) => {
                    for group in section {
                        let group = group.map_err(text)?;
                        let (first, explicit) = (b.types.len() as u32, group.is_explicit_rec_group());
                        b.types.extend(group.into_types());
                        b.groups.push((first, b.types.len() as u32 - first, explicit));
                    }
                }
                Payload::ImportSection(section) => {
                    for import in section.into_imports() {
                        match import.map_err(text)?.ty {
                            TypeRef::Func(ty) => functions.push(ty),
                            TypeRef::Global(g) => globals.push((g.content_type, g.mutable)),
                            _ => {}
                        }
                    }
                }
                Payload::FunctionSection(section) => {
                    for ty in section {
                        functions.push(ty.map_err(text)?);
                    }
                }
                Payload::GlobalSection(section) => {
                    for g in section {
                        let g = g.map_err(text)?.ty;
                        globals.push((g.content_type, g.mutable));
                    }
                }
                Payload::ExportSection(section) => {
                    for export in section {
                        let export = export.map_err(text)?;
                        exports.push((export.name.to_string(), export.kind, export.index as usize));
                    }
                }
                Payload::CustomSection(section) => {
                    if let KnownCustom::Name(names) = section.as_known() {
                        for name in names {
                            match name.map_err(text)? {
                                Name::Type(names) => {
                                    for n in names {
                                        let n = n.map_err(text)?;
                                        named.insert(n.index, word(n.name));
                                    }
                                }
                                _ => {}
                            }
                        }
                        for (ty, fields) in field_names(section.data()) {
                            for (field, name) in fields {
                                b.fields.insert((ty, field), word(name));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for i in 0..b.types.len() as u32 {
            let mut name = named.remove(&i).unwrap_or_else(|| format!("t{i}"));
            if b.by_name.contains_key(&name) {
                name = format!("{name}_{i}");
            }
            b.by_name.insert(name.clone(), i);
            b.names.push(name);
        }
        for (name, kind, index) in exports {
            match kind {
                ExternalKind::Func => b.functions.push((name, *functions.get(index).ok_or("an export of no function")?)),
                ExternalKind::Global => {
                    let &(ty, mutable) = globals.get(index).ok_or("an export of no global")?;
                    b.globals.push((name, ty, mutable));
                }
                _ => {}
            }
        }
        Ok(b)
    }

    pub fn name(&self, ty: u32) -> &str {
        &self.names[ty as usize]
    }

    pub fn named(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    fn id(&self, ty: u32) -> String {
        format!("${}:{}", self.module, self.names[ty as usize])
    }

    pub fn structure(&self, ty: u32) -> Option<&StructType> {
        match &self.types[ty as usize].composite_type.inner {
            CompositeInnerType::Struct(s) => Some(s),
            _ => None,
        }
    }

    pub fn function(&self, ty: u32) -> Option<&FuncType> {
        match &self.types[ty as usize].composite_type.inner {
            CompositeInnerType::Func(f) => Some(f),
            _ => None,
        }
    }

    pub fn supertype(&self, ty: u32) -> Option<u32> {
        self.types[ty as usize].supertype_idxs.first().and_then(|i| i.unpack().as_module_index())
    }

    pub fn field_name(&self, ty: u32, field: u32) -> String {
        self.fields.get(&(ty, field)).cloned().unwrap_or_else(|| format!("f{field}"))
    }

    /// The type that a reference is of, when it is one of the module's.
    pub fn concrete(ty: ValType) -> Option<(u32, bool)> {
        let ValType::Ref(r) = ty else { return None };
        match r.heap_type() {
            HeapType::Concrete(i) | HeapType::Exact(i) => i.as_module_index().map(|i| (i, r.is_nullable())),
            HeapType::Abstract { .. } => None,
        }
    }

    pub fn value(&self, ty: ValType) -> String {
        match ty {
            ValType::I32 => "i32".into(),
            ValType::I64 => "i64".into(),
            ValType::F32 => "f32".into(),
            ValType::F64 => "f64".into(),
            ValType::V128 => "v128".into(),
            ValType::Ref(r) => match r.heap_type() {
                HeapType::Abstract { ty, .. } if r.is_nullable() => match ty {
                    AbstractHeapType::None => "nullref".into(),
                    AbstractHeapType::NoExtern => "nullexternref".into(),
                    AbstractHeapType::NoFunc => "nullfuncref".into(),
                    AbstractHeapType::NoExn => "nullexnref".into(),
                    other => format!("{}ref", abstract_name(other)),
                },
                HeapType::Abstract { ty, .. } => format!("(ref {})", abstract_name(ty)),
                HeapType::Concrete(i) | HeapType::Exact(i) => format!("(ref {}{})", if r.is_nullable() { "null " } else { "" }, self.id(i.as_module_index().unwrap_or(0))),
            },
        }
    }

    fn storage(&self, f: &FieldType) -> String {
        let inside = match f.element_type {
            StorageType::I8 => "i8".into(),
            StorageType::I16 => "i16".into(),
            StorageType::Val(v) => self.value(v),
        };
        if f.mutable { format!("(mut {inside})") } else { inside }
    }

    /// `(field $x (mut i32))`, each field of a struct.
    pub fn struct_fields(&self, ty: u32) -> Vec<String> {
        let Some(s) = self.structure(ty) else { return Vec::new() };
        s.fields.iter().enumerate().map(|(i, f)| format!("(field ${} {})", self.field_name(ty, i as u32), self.storage(f))).collect()
    }

    fn line(&self, ty: u32) -> String {
        let sub = &self.types[ty as usize];
        let body = match &sub.composite_type.inner {
            CompositeInnerType::Struct(_) => format!("(struct {})", self.struct_fields(ty).join(" ")),
            CompositeInnerType::Array(a) => format!("(array {})", self.storage(&a.0)),
            CompositeInnerType::Func(f) => {
                let params: String = f.params().iter().map(|&p| format!("(param {}) ", self.value(p))).collect();
                let results: String = f.results().iter().map(|&p| format!("(result {}) ", self.value(p))).collect();
                format!("(func {})", format!("{params}{results}").trim_end())
            }
            CompositeInnerType::Cont(_) => "(func)".into(),
        };
        let (open, up) = (if sub.is_final { "final " } else { "" }, self.supertype(ty).map_or(String::new(), |s| self.id(s) + " "));
        format!("  (type {} (sub {open}{up}{body}))", self.id(ty))
    }

    fn mentioned(&self, ty: u32) -> Vec<u32> {
        let mut out: Vec<u32> = self.supertype(ty).into_iter().collect();
        let mut add = |v: ValType| out.extend(Self::concrete(v).map(|c| c.0));
        match &self.types[ty as usize].composite_type.inner {
            CompositeInnerType::Struct(s) => s.fields.iter().for_each(|f| if let StorageType::Val(v) = f.element_type { add(v) }),
            CompositeInnerType::Array(a) => {
                if let StorageType::Val(v) = a.0.element_type {
                    add(v);
                }
            }
            CompositeInnerType::Func(f) => f.params().iter().chain(f.results()).for_each(|&v| add(v)),
            CompositeInnerType::Cont(_) => {}
        }
        out
    }

    /// The definitions of [used] and of all that they need, as text: whole groups, in the order of the binary.
    pub fn print(&self, used: &BTreeSet<u32>) -> String {
        let group_of = |ty: u32| self.groups.iter().position(|g| g.0 <= ty && ty < g.0 + g.1).expect("a type is of a group");
        let (mut groups, mut waiting): (BTreeSet<usize>, Vec<u32>) = (BTreeSet::new(), used.iter().copied().collect());
        while let Some(ty) = waiting.pop() {
            let g = group_of(ty);
            if groups.insert(g) {
                for t in self.groups[g].0..self.groups[g].0 + self.groups[g].1 {
                    waiting.extend(self.mentioned(t));
                }
            }
        }
        let mut out = String::new();
        for g in groups {
            let (first, count, explicit) = self.groups[g];
            let lines: Vec<_> = (first..first + count).map(|t| self.line(t)).collect();
            out += &if explicit { format!("(rec\n{}\n)\n", lines.join("\n")) } else { format!("{}\n", lines.join("\n")) };
        }
        out
    }

    /// A type as a declaration says it; None: one that a declaration cannot say yet.
    fn said(&self, ty: ValType) -> Option<String> {
        Some(match ty {
            ValType::I32 => "i32".into(),
            ValType::I64 => "i64".into(),
            ValType::F32 => "f32".into(),
            ValType::F64 => "f64".into(),
            ValType::V128 => "v128".into(),
            ValType::Ref(r) => match r.heap_type() {
                HeapType::Abstract { ty: AbstractHeapType::Extern, .. } if r.is_nullable() => "externref".into(),
                HeapType::Abstract { .. } => return None,
                HeapType::Concrete(i) | HeapType::Exact(i) => {
                    let i = i.as_module_index()?;
                    if !self.declared(i) {
                        return None;
                    }
                    let name = match self.plain_array(i) {
                        Some(_) => format!("{}[]", self.place_said(self.array(i)?.element_type)),
                        None => self.names[i as usize].clone(),
                    };
                    format!("{name}{}", if r.is_nullable() { " | null" } else { "" })
                }
            },
        })
    }

    /// Whether a declaration can say the type by itself, whatever the types that it names are (`declarations` looks at those).
    fn declared(&self, ty: u32) -> bool {
        let plain = |v: ValType| match v {
            ValType::Ref(r) => match r.heap_type() {
                HeapType::Abstract { ty, .. } => ty == AbstractHeapType::Extern && r.is_nullable(),
                HeapType::Concrete(_) | HeapType::Exact(_) => Self::concrete(v).is_some(),
            },
            _ => true,
        };
        let place = |f: &FieldType| if let StorageType::Val(v) = f.element_type { plain(v) } else { true };
        match &self.types[ty as usize].composite_type.inner {
            CompositeInnerType::Struct(s) => s.fields.iter().all(place),
            // an array of arrays of itself has no name to begin with in TypeScript
            CompositeInnerType::Array(a) => place(&a.0) && !self.holds_itself(ty),
            // a function type: one result at most
            CompositeInnerType::Func(f) => f.results().len() <= 1 && f.params().iter().chain(f.results()).all(|&v| plain(v)),
            CompositeInnerType::Cont(_) => false,
        }
    }

    /// Whether an array type reaches itself through array types and function types alone.
    fn holds_itself(&self, ty: u32) -> bool {
        let (mut seen, mut waiting) = (BTreeSet::new(), self.mentioned(ty));
        while let Some(t) = waiting.pop() {
            if t == ty {
                return true;
            }
            if self.structure(t).is_none() && seen.insert(t) {
                waiting.extend(self.mentioned(t));
            }
        }
        false
    }

    pub fn array(&self, ty: u32) -> Option<&FieldType> {
        match &self.types[ty as usize].composite_type.inner {
            CompositeInnerType::Array(a) => Some(&a.0),
            _ => None,
        }
    }

    /// `(array (mut i8))` that stands in no group with others, final and under nothing: the same type in every module, so
    /// `u8[]` here. What it holds, as the text format says it: `i8`.
    pub fn plain_array(&self, ty: u32) -> Option<&'static str> {
        let place = self.array(ty).filter(|a| a.mutable)?;
        let alone = self.groups.iter().any(|g| g.0 == ty && g.1 == 1);
        if !alone || !self.types[ty as usize].is_final || self.supertype(ty).is_some() {
            return None;
        }
        Some(match place.element_type {
            StorageType::I8 => "i8",
            StorageType::I16 => "i16",
            StorageType::Val(ValType::I32) => "i32",
            StorageType::Val(ValType::I64) => "i64",
            StorageType::Val(ValType::F32) => "f32",
            StorageType::Val(ValType::F64) => "f64",
            StorageType::Val(_) => return None,
        })
    }

    /// A type that [declared] lets pass, as a declaration says it. The binary has no sign for a packed place: `u8`, and the
    /// declaration may be changed to `i8`.
    fn place_said(&self, place: StorageType) -> String {
        match place {
            StorageType::I8 => "u8".into(),
            StorageType::I16 => "u16".into(),
            StorageType::Val(v) => self.said(v).unwrap_or_default(),
        }
    }

    /// The file of declarations: `declare module "m" { .. }`.
    pub fn declarations(&self) -> String {
        let mut out = format!("// Written by `bind` from {}: the types, the exported functions and the exported globals.\n// The binary is what is read when a program is built (--wasm {}=<file>); this file names its types.\ndeclare module \"{}\" {{\n", std::path::Path::new(&self.path).file_name().unwrap_or_default().to_string_lossy(), self.module, self.module);
        // a type is declared when all that it names can be said: what it holds, takes or gives, and its base
        let mut can: Vec<bool> = (0..self.types.len() as u32).map(|t| self.declared(t)).collect();
        loop {
            let before = can.clone();
            for t in 0..self.types.len() as u32 {
                can[t as usize] = can[t as usize] && self.mentioned(t).iter().all(|&i| can[i as usize]);
            }
            if can == before {
                break;
            }
        }
        let field = |t: u32, i: usize, f: &FieldType| (self.field_name(t, i as u32), self.place_said(f.element_type), f.mutable);
        // the function types that something declared names: `interface Area { (p0: Shape): f64 }`
        let mut held: BTreeSet<u32> = BTreeSet::new();
        let mut waiting: Vec<u32> = (0..self.types.len() as u32).filter(|&t| can[t as usize] && self.function(t).is_none()).flat_map(|t| self.mentioned(t)).collect();
        waiting.extend(self.functions.iter().filter(|f| can[f.1 as usize]).flat_map(|f| self.mentioned(f.1)));
        waiting.extend(self.globals.iter().filter_map(|g| Self::concrete(g.1).map(|c| c.0)).filter(|&t| can[t as usize]));
        while let Some(t) = waiting.pop() {
            if self.function(t).is_some() && held.insert(t) {
                waiting.extend(self.mentioned(t));
            }
        }
        let type_said = |v: ValType| self.said(v).unwrap_or_default();
        for &t in &held {
            let f = self.function(t).expect("chosen as one");
            let params: Vec<_> = f.params().iter().enumerate().map(|(i, &p)| format!("p{i}: {}", type_said(p))).collect();
            let result = f.results().first().map_or("void".to_string(), |&r| type_said(r));
            out += &format!("  export interface {} {{ ({}): {result} }}\n", self.names[t as usize], params.join(", "));
        }
        for t in 0..self.types.len() as u32 {
            if self.function(t).is_some() || self.plain_array(t).is_some() {
                continue;
            }
            if !can[t as usize] {
                out += &format!("  // not here: {} (it holds, or extends, what a declaration does not say yet)\n", self.names[t as usize]);
                continue;
            }
            if let Some(place) = self.array(t) {
                out += &format!("  export interface {} extends {}Array<{}> {{}}\n", self.names[t as usize], if place.mutable { "" } else { "Readonly" }, self.place_said(place.element_type));
                continue;
            }
            let Some(s) = self.structure(t) else { continue };
            let inherited = self.supertype(t).and_then(|s| self.structure(s)).map_or(0, |s| s.fields.len());
            let all: Vec<_> = s.fields.iter().enumerate().map(|(i, f)| field(t, i, f)).collect();
            let own: String = all[inherited..].iter().map(|(n, ty, m)| format!("{}{n}: {ty}; ", if *m { "" } else { "readonly " })).collect();
            let given: Vec<_> = all.iter().map(|(n, ty, _)| format!("{n}: {ty}")).collect();
            let base = self.supertype(t).map_or(String::new(), |s| format!(" extends {}", self.names[s as usize]));
            let open = if self.types[t as usize].is_final { "" } else { " // open: a class may extend it" };
            out += &format!("  export class {}{base} {{ {own}constructor({}); }}{open}\n", self.names[t as usize], given.join(", "));
        }
        let ok = |v: ValType| Self::concrete(v).is_none_or(|(i, _)| can[i as usize]).then(|| self.said(v)).flatten();
        for (name, ty) in &self.functions {
            let Some(f) = self.function(*ty) else { continue };
            let params: Option<Vec<_>> = f.params().iter().enumerate().map(|(i, &p)| ok(p).map(|t| format!("p{i}: {t}"))).collect();
            let result = match f.results() {
                [] => Some("void".to_string()),
                [one] => ok(*one),
                _ => None,
            };
            match (params, result, word(name) == *name) {
                (Some(params), Some(result), true) => out += &format!("  export function {name}({}): {result};\n", params.join(", ")),
                (Some(params), Some(result), false) => out += &format!("  function {}({}): {result};\n  export {{ {} as \"{name}\" }};\n", word(name), params.join(", "), word(name)),
                _ => out += &format!("  // not here: {name} (it takes or gives what a declaration does not say yet)\n"),
            }
        }
        for (name, ty, mutable) in &self.globals {
            match ok(*ty).filter(|_| word(name) == *name) {
                Some(said) => out += &format!("  export {} {name}: {said};\n", if *mutable { "let" } else { "const" }),
                None => out += &format!("  // not here: {name} (a global of a type or a name that a declaration does not say yet)\n"),
            }
        }
        out + "}\n"
    }
}

/// A global of another module.
pub struct Outer<'a> {
    pub module: &'a str,
    pub name: &'a str,
    /// As the binary has it: `(mut i32)`.
    pub wasm: String,
}

#[derive(Default)]
pub struct Foreign<'a> {
    pub binaries: Vec<Binary>,
    pub classes: HashMap<ClassId, (usize, u32)>,
    /// A function of ours by its name: the binary and the type of the function there.
    pub functions: HashMap<Rc<str>, (usize, u32)>,
    pub globals: HashMap<Rc<str>, Outer<'a>>,
    /// The function types and the array types of other modules that are declared (`interface Area { (p: Shape): f64 }`,
    /// `interface Points extends Array<P> {}`), by their names here.
    pub fn_types: HashMap<Rc<str>, (&'a oxc_ast::ast::TSInterfaceDeclaration<'a>, &'a str, &'a str)>,
    fn_made: HashMap<Rc<str>, Type>,
    /// The array types that are being read: one that comes again here holds itself.
    open: Vec<Rc<str>>,
    used: Vec<BTreeSet<u32>>,
}

impl Foreign<'_> {
    pub fn load() -> Result<Self, String> {
        let mut out = Foreign::default();
        for (module, path) in &crate::setting::now().wasm {
            out.binaries.push(Binary::read(module, path)?);
            out.used.push(BTreeSet::new());
        }
        Ok(out)
    }

    pub fn binary(&self, module: &str) -> Option<usize> {
        self.binaries.iter().position(|b| b.module == module)
    }

    /// The types that were copied, before all others.
    pub fn types(&self) -> String {
        self.binaries.iter().zip(&self.used).map(|(b, used)| b.print(used)).collect()
    }
}

impl<'a> Compiler<'a> {
    /// `declare class P { .. }` that stands for a class of a declared module: the module and the name there.
    pub fn foreign_class(&self, class: ClassId) -> Option<(&'a str, &'a str)> {
        let decl = self.classes[class].decl;
        if !decl.declare {
            return None;
        }
        let file = &self.files[self.src.file_at(decl.span)];
        (0..=8).find_map(|back| file.outside.get(&decl.span.start.wrapping_sub(back)).copied())
    }

    fn binary_of(&self, module: &str, at: Span) -> Res<usize> {
        match self.foreign.binary(module) {
            Some(b) => Ok(b),
            None => self.fail(at, format!("the types of the module \"{module}\" are read from its binary: --wasm {module}=<file.wasm>")),
        }
    }

    /// Whether a declaration's type is what the binary has. Ours is `(ref null $T)` for both kinds of reference.
    fn same_type(&self, mine: &str, binary: usize, theirs: ValType) -> bool {
        let b = &self.foreign.binaries[binary];
        // an array of numbers that is the same type in every module has a name of its own in each
        if let Some((ty, null)) = Binary::concrete(theirs)
            && let Some(holds) = b.plain_array(ty)
            && let Some(n) = mine.strip_prefix("(ref ").map(|m| m.strip_prefix("null ").unwrap_or(m)).and_then(|m| m.strip_prefix("$arr.")?.strip_suffix(')')?.parse::<usize>().ok())
        {
            let elem = &self.types.arrays[n];
            let ours = match elem.pack {
                Some(p) => format!("i{}", p.bits),
                None => elem.ty.kind().to_string(),
            };
            return ours == holds && (!null || mine.starts_with("(ref null "));
        }
        let said = b.value(theirs);
        mine == said || mine.replacen("(ref null ", "(ref ", 1) == said
    }

    pub fn declare_foreign(&mut self, class: ClassId, module: &'a str, name: &'a str) -> Res<()> {
        let decl = self.classes[class].decl;
        let binary = self.binary_of(module, decl.span)?;
        let b = &self.foreign.binaries[binary];
        let Some(ty) = b.named(name).filter(|&t| b.structure(t).is_some()) else {
            return self.fail(decl.span, format!("{}: no struct type {name}", b.path));
        };
        self.foreign.classes.insert(class, (binary, ty));
        self.foreign.used[binary].insert(ty);
        if let Some(h) = &decl.heritage {
            let at = h.expression.span();
            let base = self.class_named(self.src.text_of(at), None, at)?;
            let Some(base) = base.filter(|b| self.foreign.classes.contains_key(b) || self.foreign_class(*b).is_some()) else {
                return self.fail(at, "a class of another module extends a class of that module");
            };
            self.classes[class].base = Some(base);
        }
        for member in &decl.body.body {
            match member {
                ClassElement::PropertyDefinition(p) if !p.r#static && p.value.is_none() => {
                    let (ty, pack) = self.field_type(p.type_annotation.as_deref(), p.span)?;
                    let field = Field { name: self.src.text_of(p.key.span()), ty, pack, init: None, owner: class, readonly: p.readonly, strict: false, at: p.span, slot: None };
                    self.classes[class].fields.push(field);
                }
                ClassElement::MethodDefinition(m) if m.value.body.is_none() && m.kind == oxc_ast::ast::MethodDefinitionKind::Constructor => {}
                other => return self.fail(other.span(), "a class of another module has its fields, and a constructor that takes each: no methods, no values"),
            }
        }
        Ok(())
    }

    /// A function type of another module: a bare reference of it has the type of the binary, by its name there.
    pub fn foreign_fn_type(&mut self, unique: &Rc<str>, at: Span) -> Res<Type> {
        if let Some(made) = self.foreign.fn_made.get(unique) {
            return Ok(made.clone());
        }
        let (decl, module, name) = self.foreign.fn_types[unique];
        if let [up] = decl.extends.as_slice() {
            return self.foreign_array_type(unique, up, at);
        }
        let [oxc_ast::ast::TSSignature::TSCallSignatureDeclaration(call)] = decl.body.body.as_slice() else {
            return self.fail(decl.span, format!("a type of another module that is no class is declared as interface {name} {{ (a: A): R }}, or as interface {name} extends Array<T> {{}}"));
        };
        let params: Vec<Type> = call.params.items.iter().map(|p| self.type_at(p.type_annotation.as_deref(), p.span)).collect::<Res<_>>()?;
        let ret = self.type_at(call.return_type.as_deref(), call.span)?;
        let binary = self.binary_of(module, at)?;
        let mine: Vec<String> = params.iter().map(|p| self.types.wasm(p)).collect();
        let gives = if ret.is_void() { String::new() } else { self.types.wasm(&ret) };
        let b = &self.foreign.binaries[binary];
        let Some((ty, f)) = b.named(name).and_then(|t| b.function(t).map(|f| (t, f))) else {
            return self.fail(decl.span, format!("{}: no function type {name}", b.path));
        };
        let result_fits = match f.results() {
            [] => ret.is_void(),
            [one] => self.same_type(&gives, binary, *one),
            _ => false,
        };
        if f.params().len() != mine.len() || !result_fits || !f.params().iter().zip(&mine).all(|(&theirs, mine)| self.same_type(mine, binary, theirs)) {
            return self.fail(decl.span, format!("{name} of {}: the declaration says another thing than the binary. Write it again: bind", b.path));
        }
        let outer = crate::types::OuterFn { id: format!("{module}:{name}"), params: f.params().iter().map(|&p| b.value(p)).collect(), result: f.results().first().map(|&r| b.value(r)) };
        self.foreign.used[binary].insert(ty);
        let made = Type::Bare(Rc::new(crate::types::Signature { params, ret, outer: Some(Rc::new(outer)) }));
        self.foreign.fn_made.insert(unique.clone(), made.clone());
        Ok(made)
    }

    /// `interface Points extends Array<P | null> {}`: an array type of another module, by its name there. `ReadonlyArray` for one
    /// whose places are not written.
    fn foreign_array_type(&mut self, unique: &Rc<str>, up: &'a oxc_ast::ast::TSInterfaceHeritage<'a>, at: Span) -> Res<Type> {
        let (decl, module, name) = self.foreign.fn_types[unique];
        let mutable = match self.src.text_of(up.type_name.span()) {
            "Array" => true,
            "ReadonlyArray" => false,
            _ => return self.fail(up.span, format!("an array type of another module is declared as interface {name} extends Array<T> {{}}, or ReadonlyArray<T>")),
        };
        let (Some([of]), []) = (up.type_arguments.as_ref().map(|t| t.params.as_slice()), decl.body.body.as_slice()) else {
            return self.fail(decl.span, format!("interface {name} extends Array<T> {{}}: what a place holds, and nothing more"));
        };
        if self.foreign.open.contains(unique) {
            return self.fail(decl.span, format!("{name} holds itself through arrays alone: this is not said yet"));
        }
        self.foreign.open.push(unique.clone());
        let held = self.element_type(of);
        self.foreign.open.pop();
        let (ty, pack) = held?;
        let binary = self.binary_of(module, at)?;
        let mine = pack.map_or_else(|| self.types.wasm(&ty), |p| format!("i{}", p.bits));
        let b = &self.foreign.binaries[binary];
        let Some((n, place)) = b.named(name).and_then(|t| b.array(t).map(|a| (t, *a))) else {
            return self.fail(decl.span, format!("{}: no array type {name}", b.path));
        };
        let theirs = match place.element_type {
            StorageType::I8 => "i8".into(),
            StorageType::I16 => "i16".into(),
            StorageType::Val(v) => b.value(v),
        };
        // null or not is held to the letter here: what is read is not tested
        let fits = match place.element_type {
            StorageType::Val(v) if pack.is_none() => self.same_type(&mine, binary, v) && Binary::concrete(v).is_none_or(|(_, null)| null == mine.starts_with("(ref null ")),
            _ => mine == theirs,
        };
        if !fits || mutable != place.mutable {
            return self.fail(decl.span, format!("{name} of {} is an array of {theirs}{}: the declaration says another thing than the binary. Write it again: bind", b.path, if place.mutable { "" } else { " that is not written" }));
        }
        let empty = !matches!(place.element_type, StorageType::Val(ValType::Ref(r)) if !r.is_nullable());
        let outer = crate::types::OuterArray { id: format!("{module}:{name}"), mutable, empty };
        self.foreign.used[binary].insert(n);
        let made = Type::Array(Rc::new(crate::types::Elem { ty, pack, outer: Some(Rc::new(outer)), readonly: false }));
        self.foreign.fn_made.insert(unique.clone(), made.clone());
        Ok(made)
    }

    /// The nearest class of another module that [class] is, or extends.
    pub fn foreign_base(&self, class: ClassId) -> Option<(ClassId, usize, u32)> {
        self.bases(class).find_map(|c| self.foreign.classes.get(&c).map(|&(b, t)| (c, b, t)))
    }

    /// Every declaration against its binary, and every class of ours that extends one of them.
    pub fn check_foreign(&mut self) -> Res<()> {
        for class in 0..self.classes.len() {
            let mine: Vec<String> = self.classes[class].all_fields.clone().iter().map(|f| self.types.wasm(&f.ty)).collect();
            let c = &self.classes[class];
            let Some(&(binary, ty)) = self.foreign.classes.get(&class) else {
                let Some((base, binary, ty)) = self.foreign_base(class) else { continue };
                let b = &self.foreign.binaries[binary];
                if b.types[ty as usize].is_final {
                    return self.fail(c.decl.span, format!("{} is final in {}: no class extends it", b.name(ty), b.path));
                }
                if c.constructor_owner.is_none_or(|o| self.foreign.classes.contains_key(&o)) {
                    return self.fail(c.decl.span, format!("{} extends a class of another module: it has a constructor, which calls super(..) with every field of {}", c.me.name, self.classes[base].me.name));
                }
                continue;
            };
            let b = &self.foreign.binaries[binary];
            let (s, at) = (b.structure(ty).expect("found as a struct"), c.decl.span);
            let no = |what: String| self.fail::<()>(at, format!("{}: {} of {}: the declaration says another thing than the binary. Write it again: bind", c.me.name, what, b.path));
            let up = c.base.and_then(|base| self.foreign.classes.get(&base)).map(|at| at.1);
            if up != b.supertype(ty) {
                return no(format!("it extends {}", b.supertype(ty).map_or("nothing", |s| b.name(s))));
            }
            if s.fields.len() != c.all_fields.len() {
                return no(format!("{} fields", s.fields.len()));
            }
            for (i, ((theirs, mine), wasm)) in s.fields.iter().zip(&c.all_fields).zip(&mine).enumerate() {
                let (same, shown) = match theirs.element_type {
                    StorageType::I8 => (mine.pack.is_some_and(|p| p.bits == 8), "i8 or u8".to_string()),
                    StorageType::I16 => (mine.pack.is_some_and(|p| p.bits == 16), "i16 or u16".to_string()),
                    StorageType::Val(v) => (mine.pack.is_none() && self.same_type(wasm, binary, v), b.value(v)),
                };
                if b.field_name(ty, i as u32) != mine.name || theirs.mutable == mine.readonly || !same {
                    return no(format!("field {i} is {}{}: {shown}", if theirs.mutable { "" } else { "readonly " }, b.field_name(ty, i as u32)));
                }
            }
        }
        Ok(())
    }

    /// `declare function f(..)` of a module with a binary: its type there, checked against what is declared.
    pub fn foreign_function(&mut self, name: &Rc<str>, module: &'a str, field: &'a str, params: &[Param<'a>], ret: &Type, at: Span) -> Res<()> {
        let Some(binary) = self.foreign.binary(module) else { return Ok(()) };
        let (mine, gives): (Vec<String>, String) = (params.iter().map(|p| self.types.wasm(&p.ty)).collect(), if matches!(ret, Type::Void) { String::new() } else { self.types.wasm(ret) });
        let b = &self.foreign.binaries[binary];
        let Some(ty) = b.functions.iter().find(|f| f.0 == field).map(|f| f.1) else {
            return self.fail(at, format!("{}: no exported function {field}", b.path));
        };
        let f = b.function(ty).expect("a function has a function type");
        let result_fits = match f.results() {
            [] => matches!(ret, Type::Void),
            [one] => self.same_type(&gives, binary, *one),
            _ => false,
        };
        if f.params().len() != params.len() || !result_fits || !f.params().iter().zip(&mine).all(|(&theirs, mine)| self.same_type(mine, binary, theirs)) {
            let said: Vec<_> = f.params().iter().map(|&p| b.value(p)).collect();
            let gives: Vec<_> = f.results().iter().map(|&p| b.value(p)).collect();
            return self.fail(at, format!("{field} of {} takes ({}) and gives ({}): the declaration says another thing. Write it again: bind", b.path, said.join(", "), gives.join(", ")));
        }
        self.foreign.functions.insert(name.clone(), (binary, ty));
        self.foreign.used[binary].insert(ty);
        Ok(())
    }

    /// `(type $m:t3)` of an imported function, in place of its parameters and result.
    pub fn foreign_import(&self, name: &str) -> Option<String> {
        let &(binary, ty) = self.foreign.functions.get(name)?;
        Some(format!("(type ${}:{})", self.foreign.binaries[binary].module, self.foreign.binaries[binary].name(ty)))
    }

    /// What is given to a function of the binary: a reference that is never null there is said to be none.
    pub fn foreign_args(&self, name: &str, args: &mut [String]) {
        let Some(&(binary, ty)) = self.foreign.functions.get(name) else { return };
        let f = self.foreign.binaries[binary].function(ty).expect("checked when declared");
        for (arg, &p) in args.iter_mut().zip(f.params()) {
            if matches!(p, ValType::Ref(r) if !r.is_nullable()) {
                *arg = format!("(ref.as_non_null {arg})");
            }
        }
    }

    /// `declare const g: P` and `declare let n: i32` of a module with a binary. Ok(false): it is no such global.
    pub fn foreign_global(&mut self, list: &'a VariableDeclaration<'a>, at: Span) -> Res<bool> {
        let [d] = list.declarations.as_slice() else { return Ok(false) };
        if d.type_annotation.as_ref().is_some_and(|t| crate::outside::memory_said(self.src.text_of(t.type_annotation.span())).is_some()) {
            return Ok(false);
        }
        let file = &self.files[self.src.file_at(at)];
        let Some((module, field)) = (0..=8).find_map(|back| file.outside.get(&at.start.wrapping_sub(back)).copied()) else { return Ok(false) };
        let Some(name) = single_name(&d.id) else { return self.fail(at, "one name a declaration") };
        let binary = self.binary_of(module, at)?;
        let ty = self.type_at(d.type_annotation.as_deref(), d.span)?;
        let mine = self.types.wasm(&ty);
        let b = &self.foreign.binaries[binary];
        let Some(&(_, theirs, mutable)) = b.globals.iter().find(|g| g.0 == field) else {
            return self.fail(at, format!("{}: no exported global {field}", b.path));
        };
        if !self.same_type(&mine, binary, theirs) || mutable != (list.kind != VariableDeclarationKind::Const) {
            return self.fail(at, format!("{field} of {} is {}{}: the declaration says another thing. Write it again: bind", b.path, if mutable { "let, " } else { "const, " }, b.value(theirs)));
        }
        let wasm = if mutable { format!("(mut {})", b.value(theirs)) } else { b.value(theirs) };
        if let Some((c, _)) = Binary::concrete(theirs) {
            self.foreign.used[binary].insert(c);
        }
        let name = self.unique(name, d.id.span()).expect("named before");
        if self.foreign.globals.insert(name.clone(), Outer { module, name: field, wasm }).is_none() {
            self.global_ids.insert(name.clone(), self.globals.len());
            self.globals.push(Global { name, ty, init: None, span: d.span, constant: !mutable });
        }
        Ok(true)
    }

    /// `new P(a, b)`: every field, in the order of the struct.
    pub fn new_foreign(&mut self, e: &'a oxc_ast::ast::NewExpression<'a>, class: ClassId) -> Res<crate::compiler::Value> {
        let (binary, ty) = self.foreign.classes[&class];
        let me = self.classes[class].me.clone();
        let params: Vec<Param<'a>> = self.classes[class].all_fields.iter().map(|f| Param { name: f.name, ty: f.ty.clone(), at: f.at, default: None, named: Named::No }).collect();
        let mut args = self.given(e.span, &params, &e.arguments)?;
        let s = self.foreign.binaries[binary].structure(ty).expect("a class is a struct");
        for (arg, f) in args.iter_mut().zip(&s.fields) {
            if matches!(f.element_type, StorageType::Val(ValType::Ref(r)) if !r.is_nullable()) {
                *arg = format!("(ref.as_non_null {arg})");
            }
        }
        Ok(crate::compiler::Value { code: format!("(struct.new ${} {})", me.name, args.join(" ")), ty: Type::Ref(me) })
    }

    /// `super(a, b)` of a class of ours that extends one of a binary: each field of it, in the order of the struct.
    pub fn super_foreign(&mut self, e: &'a oxc_ast::ast::CallExpression<'a>, base: ClassId) -> Res<String> {
        let me = self.classes[base].me.clone();
        let params: Vec<Param<'a>> = self.classes[base].all_fields.iter().map(|f| Param { name: f.name, ty: f.ty.clone(), at: f.at, default: None, named: Named::No }).collect();
        let args = self.given(e.span, &params, &e.arguments)?;
        let sets: Vec<_> = params.iter().zip(args).map(|(p, arg)| format!("(struct.set ${} ${} (local.get $this) {arg})", me.name, p.name)).collect();
        Ok(sets.join(" "))
    }

    /// The fields of a class of a binary as the parameters of its constructor.
    pub fn foreign_params(&self, class: ClassId) -> Rc<[Param<'a>]> {
        self.classes[class].all_fields.iter().map(|f| Param { name: f.name, ty: f.ty.clone(), at: f.at, default: None, named: Named::No }).collect()
    }

    /// Whether the field of the class of this name is a reference that is never null in a binary.
    pub fn foreign_never_null(&self, class: &str, field: &str) -> bool {
        let Some(&class) = self.class_ids.get(class) else { return false };
        let Some((_, binary, ty)) = self.foreign_base(class) else { return false };
        let b = &self.foreign.binaries[binary];
        let s = b.structure(ty).expect("a class is a struct");
        s.fields.iter().enumerate().any(|(i, f)| b.field_name(ty, i as u32) == field && matches!(f.element_type, StorageType::Val(ValType::Ref(r)) if !r.is_nullable()))
    }

    /// The fields that a class of ours has from the class of a binary that it extends, as they are written there.
    pub fn foreign_fields(&self, class: ClassId) -> Option<Vec<String>> {
        let (_, binary, ty) = self.foreign_base(class)?;
        Some(self.foreign.binaries[binary].struct_fields(ty))
    }
}

/// The end of the parenthesis that [text] begins with.
fn closed(text: &str) -> usize {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// `(func $f (param ..) ..)` with its type by name: `(func $f (type $bare.3) (param ..) ..)`. For a type of another module the
/// parameters are typed as that type has them (a reference that is never null there is none here either).
pub fn typed_function(text: &str, ty: &str, outer: Option<&crate::types::OuterFn>) -> String {
    let mut at = text[6..].find([' ', '\n']).map_or(text.len(), |i| i + 6);
    if text[at..].starts_with(" (export \"") {
        at += closed(&text[at + 1..]) + 1;
    }
    let mut out = format!("{} (type {ty})", &text[..at]);
    let mut rest = &text[at..];
    for theirs in outer.map(|o| o.params.as_slice()).unwrap_or_default() {
        let item = rest.trim_start();
        let Some(inner) = item.strip_prefix("(param $") else { break };
        let name = inner.split(' ').next().unwrap_or_default();
        out += &format!(" (param ${name} {theirs})");
        rest = &item[closed(item)..];
    }
    out + rest
}

/// `bind x.wasm [--module m] [-o m.d.EXT]`
pub fn bind(file: &str, module: Option<&str>, out: Option<&str>) -> Result<(), String> {
    let path = std::path::Path::new(file);
    let module = module.map_or_else(|| word(&path.file_stem().unwrap_or_default().to_string_lossy()), str::to_string);
    let text = Binary::read(&module, path)?.declarations();
    match out {
        Some(out) => std::fs::write(out, text).map_err(|e| format!("{out}: {e}")),
        None => {
            print!("{text}");
            Ok(())
        }
    }
}

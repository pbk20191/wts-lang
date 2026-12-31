//! What is outside the module: functions of other modules, and memories, imported from modules that a file of declarations
//! declares (ambient.rs: `declare module "ffi" { export function wk_step(dt: f64): i32; export const memory: Memory; }`, and
//! `import { wk_step, memory } from "ffi"`). A load or a store is one instruction of a memory; nothing is added to it.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Param, Value};
use crate::constants::Number;
use crate::source::Res;
use crate::syntax::{single_name, strip};
use crate::types::Type;

/// The module of a `declare function` that stands in no `declare module`.
pub const ENV: &str = "env";

pub const NO_MEMORY: &str = "no memory is imported: declare module \"env\" { export const memory: Memory; } in a file .d of declarations, and import { memory } from \"env\"";
const HOW_MEMORY: &str = "a memory is imported from a declared module: declare module \"env\" { export const memory: Memory; } in a file .d of declarations, and import { memory } from \"env\"";

/// The module and the name in it.
#[derive(Clone, PartialEq)]
pub struct From<'a> {
    pub module: &'a str,
    pub name: &'a str,
}

pub struct Memory<'a> {
    /// All names that it has in the files.
    names: Vec<Rc<str>>,
    pub from: From<'a>,
    /// `SharedMemory`: the import says `shared` (feature threads).
    pub shared: bool,
    /// `Memory64`: an address is an i64 (feature memory64).
    pub wide: bool,
}

/// The most pages that a memory may have: 4 GiB, and 2^64 bytes.
pub const MOST: [u64; 2] = [1 << 16, 1 << 48];

/// `SharedMemory64`: whether it is shared, whether its addresses are i64.
pub fn memory_kind(name: &str) -> Option<(bool, bool)> {
    Some(match name {
        "Memory" => (false, false),
        "SharedMemory" => (true, false),
        "Memory64" => (false, true),
        "SharedMemory64" => (true, true),
        _ => return None,
    })
}

/// What a declaration says a memory with: `Memory`, `SharedMemory`, `Memory64`, `SharedMemory64`, each also in `When<"feature", ..>`.
/// Whether in a When, whether shared, whether with addresses of 64 bits.
pub fn memory_said(said: &str) -> Option<(bool, bool, bool)> {
    let said: String = said.chars().filter(|c| !c.is_whitespace()).collect();
    let (when, inner) = match said.strip_prefix("When<").or_else(|| said.strip_prefix("Unless<")).and_then(|rest| rest.strip_suffix('>')).and_then(|rest| rest.split_once(',')) {
        Some((_, inner)) => (true, inner.to_string()),
        None => (false, said),
    };
    memory_kind(&inner).map(|(shared, wide)| (when, shared, wide))
}

impl<'a> Memory<'a> {
    pub fn new(name: Rc<str>, from: From<'a>, shared: bool, wide: bool) -> Self {
        Memory { names: vec![name], from, shared, wide }
    }

    /// What an address in it is, and a length, and a number of pages.
    pub fn address(&self) -> Type {
        if self.wide { Type::I64 } else { Type::I32 }
    }

    pub fn name(&self) -> &str {
        &self.names[0]
    }
}

/// `load_f32` and `store_f32`: the instruction, and the type of the value.
pub fn access(name: &str) -> Option<(String, Type, bool)> {
    let (verb, kind) = name.split_once('_')?;
    let (ty, bits, sign) = match kind {
        "i8" => (Type::I32, "8", "_s"),
        "u8" => (Type::I32, "8", "_u"),
        "i16" => (Type::I32, "16", "_s"),
        "u16" => (Type::I32, "16", "_u"),
        _ => (Type::number_named(kind)?, "", ""),
    };
    match verb {
        "load" => Some((format!("{}.load{bits}{sign}", ty.kind()), ty, false)),
        "store" => Some((format!("{}.store{bits}", ty.kind()), ty, true)),
        _ => None,
    }
}

impl<'a> Compiler<'a> {
    /// The decorator `@name(a, b)` before what begins at [at] (decorators.rs): where it is, and what is in the parentheses.
    /// A comment says nothing to the compiler: none is read.
    pub fn tag(&self, at: Span, name: &str) -> Res<Option<(Span, Vec<&'a str>)>> {
        let file = &self.files[self.src.file_at(at)];
        Ok(file.tags.iter().find(|t| t.owner == at.start && t.name == name).map(|tag| {
            let inside = self.src.text_of(Span::new(tag.arguments.0, tag.arguments.1));
            (Span::new(tag.at.0, tag.at.1), inside.split(',').map(str::trim).collect())
        }))
    }

    /// The module and the name of what was imported from a declared module, where the declaration at [at] stands for it.
    fn from_outside(&self, at: Span) -> Option<From<'a>> {
        self.files[self.src.file_at(at)].outside.get(&at.start).map(|&(module, name)| From { module, name })
    }

    /// Where `declare function` comes from. Written in a source itself, and in no `declare module`: "env", as other
    /// compilers to Wasm have it.
    pub fn function_from(&self, id: &'a BindingIdentifier<'a>, at: Span, params: &[Param<'a>], ret: &Type) -> Res<From<'a>> {
        let own = id.name.as_str();
        let Some(from) = self.from_outside(at) else { return Ok(From { module: crate::outside::ENV, name: own }) };
        let plain = |t: &Type| !t.is_pair() && (t.is_number() || matches!(t, Type::Bool | Type::Ref(_) | Type::View(_) | Type::Extern | Type::Exn | Type::Str | Type::Thrown | Type::Maybe(_) | Type::Void | Type::I31 | Type::Tuple(_)) || matches!(t, Type::Opt(o) if matches!(**o, Type::Ref(_) | Type::Str | Type::I31)) || crate::module::crossing_bare(t) || crate::module::crossing_type(t.sure()));
        if let Some(p) = params.iter().find(|p| !plain(&p.ty)) {
            return self.fail(p.at, "a function of another module takes numbers, bool, string, externref, classes, arrays of numbers and the types of its own binary");
        }
        if !plain(ret) {
            return self.fail(at, "a function of another module gives a number, a bool, a string, an externref, an object of a class, an array of numbers, a type of its own binary or nothing");
        }
        Ok(from)
    }

    /// `declare const memory: Memory`
    pub fn declare_memory(&mut self, list: &'a VariableDeclaration<'a>, at: Span) -> Res<()> {
        let [d] = list.declarations.as_slice() else { return self.fail(at, "one memory a declaration") };
        let said = d.type_annotation.as_ref().filter(|_| list.kind == VariableDeclarationKind::Const).and_then(|t| memory_said(self.src.text_of(t.type_annotation.span())));
        let (Some(name), Some((_, shared, wide))) = (single_name(&d.id), said) else {
            return self.fail(at, "what is declared outside is a function, or a memory: declare const memory: Memory");
        };
        let Some(from) = self.from_outside(at) else { return self.fail(at, HOW_MEMORY) };
        let name = self.unique(name, d.id.span()).expect("named before");
        // When<"f", Memory>: there with the feature only, and named under its guard only
        if let Some(feature) = self.when_of(d.type_annotation.as_deref())? {
            self.whens.globals.insert(name.clone(), feature);
            if !crate::features::on(feature) {
                return Ok(());
            }
        }
        self.memory_features(shared, wide, d.span)?;
        match self.memories.iter_mut().find(|m| m.from == from) {
            Some(same) => same.names.push(name),
            None => {
                if !self.memories.is_empty() {
                    self.needs_feature(&["multiMemory"], "a second memory", d.span)?;
                }
                self.memories.push(Memory::new(name, from, shared, wide))
            }
        }
        Ok(())
    }

    pub fn memory_features(&self, shared: bool, wide: bool, at: Span) -> Res<()> {
        if shared {
            self.needs_feature(&["threads"], if wide { "a SharedMemory64" } else { "a SharedMemory" }, at)?;
        }
        if wide {
            self.needs_feature(&["memory64"], if shared { "a SharedMemory64" } else { "a Memory64" }, at)?;
        }
        Ok(())
    }

    /// The offset that an instruction of the memory has itself: a constant number, as large as an address of it.
    pub fn memory_offset(&mut self, e: &'a Expression<'a>, memory: usize) -> Option<u64> {
        let wide = self.memories[memory].wide;
        if let Expression::NumericLiteral(n) = strip(e)
            && n.value >= 0.0
            && n.value.fract() == 0.0
            && n.value <= if wide { 9007199254740991.0 } else { f64::from(u32::MAX) }
        {
            return Some(n.value as u64);
        }
        match self.constant(e, Some(&self.memories[memory].address())) {
            Ok(Number::I32(n)) => u64::try_from(n).ok(),
            Ok(Number::I64(n)) if wide => u64::try_from(n).ok(),
            _ => None,
        }
    }

    /// A memory that is there with a feature only is named under the guard of the feature.
    pub fn when_memory(&self, e: &'a Expression<'a>) -> Res<()> {
        match strip(e) {
            Expression::Identifier(i) => self.when_global(i.name.as_str(), i.span),
            _ => Ok(()),
        }
    }

    fn memory_named(&self, e: &'a Expression<'a>) -> Option<usize> {
        let Expression::Identifier(i) = strip(e) else { return None };
        self.memory_by_name(i.name.as_str(), i.span)
    }

    pub fn memory_by_name(&self, name: &str, at: Span) -> Option<usize> {
        let name = self.unique(name, at)?;
        self.memories.iter().position(|m| m.names.contains(&name))
    }

    /// `load_f32(address, 8, memory)`: the offset and the memory may be left out, the memory where there is one only.
    pub fn memory_access(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let Some((instruction, ty, stores)) = access(name) else { return Ok(None) };
        let mut args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        let needed = if stores { 2 } else { 1 };
        if args.len() < needed {
            return self.fail(e.span, format!("{needed} arguments are needed"));
        }
        let mut more = args.split_off(needed);
        if let Some(last) = more.last() {
            self.when_memory(last)?;
        }
        let memory = more.last().and_then(|e| self.memory_named(e));
        if memory.is_some() {
            more.pop();
        }
        let (memory, index) = match (memory, self.memories.len()) {
            (_, 0) => return self.fail(e.span, NO_MEMORY),
            (None | Some(_), 1) => (0, String::new()),
            (Some(m), _) => (m, format!(" ${}", self.memories[m].name())),
            (None, _) => return self.fail(e.span, "there are several memories: the last argument says which"),
        };
        let offset = match more.as_slice() {
            [] => String::new(),
            [other, rest @ ..] => match self.memory_offset(other, memory) {
                Some(n) if rest.is_empty() => format!(" offset={n}"),
                _ => return self.fail(other.span(), "after the address and the value come an offset, a constant number, and a memory"),
            },
        };
        let mut code = format!("({instruction}{index}{offset}");
        for (arg, ty) in args.into_iter().zip([&self.memories[memory].address(), &ty]) {
            let v = self.expr(arg, Some(ty))?;
            self.check_fits(arg.span(), ty, &v.ty)?;
            code.push(' ');
            code.push_str(&v.code);
        }
        code.push(')');
        Ok(Some(Value { code, ty: if stores { Type::Void } else { ty } }))
    }

    /// `memory_copy(to, from, length)` and `memory_fill(at, byte, length)`. The memory after them, where there are several; two of a
    /// copy between memories: that of [to] first.
    pub fn memory_bulk(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let (instruction, most) = match name {
            "memory_copy" => ("memory.copy", 2),
            "memory_fill" => ("memory.fill", 1),
            _ => return Ok(None),
        };
        let mut args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        if args.len() < 3 {
            return self.fail(e.span, "3 arguments are needed");
        }
        let named = args.split_off(3);
        let mut memories = Vec::new();
        for m in &named {
            self.when_memory(m)?;
            match self.memory_named(m) {
                Some(i) if memories.len() < most => memories.push(i),
                _ => return self.fail(m.span(), format!("after the {name}'s three numbers come {most} memories at most")),
            }
        }
        match (memories.len(), self.memories.len()) {
            (_, 0) => return self.fail(e.span, NO_MEMORY),
            (0, 1) => memories.push(0),
            (0, _) => return self.fail(e.span, "there are several memories: the last argument says which"),
            _ => {}
        }
        memories.resize(most, memories[0]);
        let mut code = format!("({instruction}");
        if self.memories.len() > 1 {
            code.extend(memories.iter().map(|&m| format!(" ${}", self.memories[m].name())));
        }
        // the address in each memory, the byte of a fill, and the length: of a copy an i64 only where both memories are of 64 bits
        let to = self.memories[memories[0]].address();
        let types = if most == 2 {
            let from = self.memories[memories[1]].address();
            let length = if matches!((&to, &from), (Type::I64, Type::I64)) { Type::I64 } else { Type::I32 };
            [to, from, length]
        } else {
            [to.clone(), Type::I32, to]
        };
        for (arg, ty) in args.into_iter().zip(&types) {
            let v = self.expr(arg, Some(ty))?;
            self.check_fits(arg.span(), ty, &v.ty)?;
            code.push(' ');
            code.push_str(&v.code);
        }
        code.push(')');
        Ok(Some(Value { code, ty: Type::Void }))
    }
}

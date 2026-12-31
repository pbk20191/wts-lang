//! SIMD: the type `v128` and the calls `v128.x(..)`, `i8x16.x(..)` .. `f64x2.x(..)`, one instruction each. All of them are the lines
//! of simd.table; lang/simd.d.ts and docs/simd.md are written from it (`wtsc simd-dts`, `wtsc simd-doc`). Relaxed SIMD is in the same
//! table and refused unless `--features=relaxedSimd` is given.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::constants::Number;
use crate::source::Res;
use crate::syntax::strip;
use crate::types::Type;

/// The feature relaxedSimd is on (features.rs sets it).
pub static RELAXED: AtomicBool = AtomicBool::new(false);

const TABLE: &str = include_str!("simd.table");
pub const SPACES: [&str; 7] = ["v128", "i8x16", "i16x8", "i32x4", "i64x2", "f32x4", "f64x2"];

enum Param {
    Vector,
    Number(&'static str),
    Address,
    /// So many lanes, each below the limit.
    Lane(i32, usize),
    /// The lanes of a constant of this shape.
    Constant(&'static str),
}

struct Entry {
    space: &'static str,
    name: &'static str,
    params: Vec<Param>,
    result: &'static str,
    instruction: String,
    relaxed: bool,
}

/// How many lanes a shape has, and what one is.
fn shape(name: &str) -> (usize, &'static str) {
    match name {
        "i8x16" => (16, "i32"),
        "i16x8" => (8, "i32"),
        "i32x4" => (4, "i32"),
        "i64x2" => (2, "i64"),
        "f32x4" => (4, "f32"),
        _ => (2, "f64"),
    }
}

fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let mut out = Vec::new();
        for line in TABLE.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let parts: Vec<_> = line.split('|').map(str::trim).collect();
            let (params, result) = parts[1].split_once('>').expect("simd.table: parameters > result");
            for space in parts[0].split_whitespace() {
                for name in parts[2].split_whitespace() {
                    let (name, instruction) = name.split_once('=').map_or_else(|| (name, format!("{space}.{name}")), |(n, i)| (n, i.to_string()));
                    let params = params
                        .split_whitespace()
                        .map(|p| match p {
                            "v" => Param::Vector,
                            "M" => Param::Address,
                            _ if p.starts_with("K:") => Param::Constant(&p[2..]),
                            _ if p.starts_with('L') => {
                                let (limit, count) = p[1..].split_once('*').unwrap_or((&p[1..], "1"));
                                Param::Lane(limit.parse().expect("simd.table: L<n>"), count.parse().expect("simd.table: L<n>*<k>"))
                            }
                            _ => Param::Number(p),
                        })
                        .collect();
                    out.push(Entry { space, name, params, result: result.trim(), instruction, relaxed: parts.get(3) == Some(&"relaxed") });
                }
            }
        }
        out
    })
}

/// The arguments of a call as the source writes them: `(name, type)`.
fn written_params(e: &Entry) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    let mut vectors = 0;
    for p in &e.params {
        match p {
            Param::Vector => {
                out.push((((b'a' + vectors) as char).to_string(), "v128"));
                vectors += 1;
            }
            Param::Number(t) => out.push((if e.name.starts_with("sh") { "count" } else { "x" }.to_string(), *t)),
            Param::Address => out.push(("address".into(), "i32")),
            Param::Lane(_, 1) => out.push(("lane".into(), "i32")),
            Param::Lane(_, count) => out.extend((0..*count).map(|i| (format!("l{i}"), "i32"))),
            Param::Constant(s) => out.extend((0..shape(s).0).map(|i| (format!("l{i}"), shape(s).1))),
        }
    }
    out
}

fn has_address(e: &Entry) -> bool {
    e.params.iter().any(|p| matches!(p, Param::Address))
}

fn result_name(e: &Entry) -> &'static str {
    match e.result {
        "v" => "v128",
        "" => "void",
        other => other,
    }
}

/// lang/simd.d.ts.
pub fn declarations() -> String {
    let mut out = String::from(
        "// SIMD of WebAssembly TypeScript. Written by `wtsc simd-dts` from compiler/src/simd.table: not by hand. docs/simd.md says more.\n\
         /** 128 bits, read as lanes by the instruction: a local, a parameter, a result, a field, what an array holds, a variable at the top. Never null, never `unknown`. */\n\
         interface v128 { readonly __v128: unique symbol }\n",
    );
    for space in SPACES {
        out.push_str(&format!("declare namespace {space} {{\n"));
        for e in entries().iter().filter(|e| e.space == space) {
            let mut params: Vec<_> = written_params(e).iter().map(|(n, t)| format!("{n}: {t}")).collect();
            if has_address(e) {
                params.push("offset?: i32 | Memory".into());
                params.push("memory?: Memory".into());
            }
            let relaxed = if e.relaxed { " Relaxed SIMD: with --features=relaxedSimd only." } else { "" };
            out.push_str(&format!("  /** {}{relaxed} */\n  function {}({}): {};\n", e.instruction, e.name, params.join(", "), result_name(e)));
        }
        out.push_str("}\n");
    }
    out
}

/// docs/simd.md.
pub fn document() -> String {
    let fixed = entries().iter().filter(|e| !e.relaxed).count();
    let mut out = format!(
        "# SIMD\n\nWritten by `wtsc simd-doc` from `compiler/src/simd.table`: not by hand. {fixed} calls of fixed-width SIMD, always there, and {} of relaxed SIMD.\n\n\
         `v128` is a type of its own: 128 bits that an instruction reads as lanes. It is the type of a local, a parameter, a result, a field of a class, what an array holds \
         (`v128[]`) and a variable at the top (which starts as zero or as a constant, `v128.i32x4(1, 2, 3, 4)`). It is never null (`v128 | null` is refused), and it is no \
         `unknown`. No operator takes it: every instruction is a call, `namespace.name(..)`, named as the instruction is (and as AssemblyScript names it), and is that one \
         instruction.\n\n\
         - A lane (`lane`, `l0` ..) is an immediate of the instruction: a constant from 0 up to the count of lanes, checked when translated.\n\
         - `v128.i8x16(..)` .. `v128.f64x2(..)` are `v128.const`: every lane is a constant written out.\n\
         - What reads or writes a memory takes, after its own arguments, an offset (a constant) and a memory, as `load_f32` does: `v128.load(address, 16, memory)`.\n\
         - `all_true` and `any_true` give a bool.\n\
         - Relaxed SIMD gives results that differ between machines. It is refused unless the compiler is given `--features=relaxedSimd`, and the module then needs a browser \
         that has it.\n\
         - Binaryen: `--enable-simd` (and `--enable-relaxed-simd` for those), never `--all-features`.\n\n",
        entries().len() - fixed
    );
    for relaxed in [false, true] {
        out.push_str(if relaxed { "\n## Relaxed SIMD (`--features=relaxedSimd`)\n\n" } else { "## Fixed-width SIMD\n\n" });
        out.push_str("| Call | Result | Instruction |\n| --- | --- | --- |\n");
        for e in entries().iter().filter(|e| e.relaxed == relaxed) {
            let mut params: Vec<_> = written_params(e).iter().map(|(n, t)| format!("{n}: {t}")).collect();
            if has_address(e) {
                params.push("offset?, memory?".into());
            }
            out.push_str(&format!("| `{}.{}({})` | `{}` | `{}` |\n", e.space, e.name, params.join(", "), result_name(e), e.instruction));
        }
    }
    out
}

/// `wtsc simd-dts` and `wtsc simd-doc`: what is written of the table.
pub fn written(command: &str) -> Option<String> {
    match command {
        "simd-dts" => Some(declarations()),
        "simd-doc" => Some(document()),
        _ => None,
    }
}

impl<'a> Compiler<'a> {
    /// How a variable at the top of the type v128 starts: zero, or a constant.
    pub fn simd_global(&mut self, init: Option<&'a Expression<'a>>, at: Span) -> Res<String> {
        let Some(init) = init else { return Ok(self.types.zero_of(&Type::V128)) };
        let v = self.expr(init, Some(&Type::V128))?;
        if !matches!(v.ty, Type::V128) || !v.code.starts_with("(v128.const ") {
            return self.fail(at, "a v128 at the top starts as a constant: v128.i32x4(1, 2, 3, 4)");
        }
        Ok(v.code)
    }

    fn simd_lane(&mut self, e: &'a Expression<'a>, kind: &str, low: i64, high: i64) -> Res<String> {
        let ty = Type::number_named(kind).expect("a number");
        let n = self.constant(e, Some(&ty));
        let text = match (n, kind) {
            (Ok(Number::I32(n)), "i32") if i64::from(n) >= low && i64::from(n) <= high => Some(n.to_string()),
            (Ok(Number::I64(n)), "i64") => Some(n.to_string()),
            (Ok(n @ Number::F32(_)), "f32") | (Ok(n @ Number::F64(_)), "f64") => {
                let code = n.value().code;
                code.split_once(".const ").map(|(_, rest)| rest.trim_end_matches(')').to_string())
            }
            _ => None,
        };
        match text {
            Some(text) => Ok(text),
            None if kind == "i32" => self.fail(e.span(), format!("a constant from {low} to {high} is needed here")),
            None => self.fail(e.span(), format!("a constant {kind} is needed here")),
        }
    }

    /// `i32x4.add(a, b)`: one instruction of the table. None: [space] is no namespace of SIMD.
    pub fn call_simd(&mut self, e: &'a CallExpression<'a>, space: &str, name: &str) -> Res<Option<Value>> {
        if !SPACES.contains(&space) {
            return Ok(None);
        }
        let Some(entry) = entries().iter().find(|x| x.space == space && x.name == name) else {
            return self.fail(e.span, format!("{space}.{name} is no instruction of SIMD: docs/simd.md lists them"));
        };
        if entry.relaxed && !RELAXED.load(Ordering::Relaxed) {
            return self.fail(e.span, format!("{space}.{name} is relaxed SIMD, whose results differ between machines: --features=relaxedSimd allows it"));
        }
        let mut args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        let needed = written_params(entry).len();
        let mut head = entry.instruction.clone();
        let mut address = Type::I32;
        if has_address(entry) {
            let mut more = if args.len() > needed { args.split_off(needed) } else { Vec::new() };
            if let Some(last) = more.last() {
                self.when_memory(last)?;
            }
            let memory = more.last().and_then(|m| match strip(m) {
                Expression::Identifier(i) => self.memory_by_name(i.name.as_str(), i.span),
                _ => None,
            });
            if memory.is_some() {
                more.pop();
            }
            let memory = match (memory, self.memories.len()) {
                (_, 0) => return self.fail(e.span, crate::outside::NO_MEMORY),
                (_, 1) => 0,
                (Some(m), _) => {
                    head = format!("{head} ${}", self.memories[m].name());
                    m
                }
                (None, _) => return self.fail(e.span, "there are several memories: the last argument says which"),
            };
            address = self.memories[memory].address();
            match more.as_slice() {
                [] => {}
                [offset] => match self.memory_offset(offset, memory) {
                    Some(n) => head = format!("{head} offset={n}"),
                    _ => return self.fail(offset.span(), "after the arguments come an offset, a constant number, and a memory"),
                },
                [_, other, ..] => return self.fail(other.span(), "after the arguments come an offset, a constant number, and a memory"),
            }
        }
        if args.len() != needed {
            return self.fail(e.span, format!("{space}.{name}: {needed} arguments are needed"));
        }
        let mut args = args.into_iter();
        let mut operands = String::new();
        for p in &entry.params {
            let ty = match p {
                Param::Vector => Type::V128,
                Param::Address => address.clone(),
                Param::Number(kind) => Type::number_named(kind).expect("simd.table: a number"),
                Param::Lane(limit, count) => {
                    for arg in args.by_ref().take(*count) {
                        let lane = self.simd_lane(arg, "i32", 0, i64::from(*limit) - 1)?;
                        head = format!("{head} {lane}");
                    }
                    continue;
                }
                Param::Constant(s) => {
                    let (count, kind) = shape(s);
                    let (low, high) = match *s {
                        "i8x16" => (-128, 255),
                        "i16x8" => (-32768, 65535),
                        _ => (i64::from(i32::MIN), i64::from(i32::MAX)),
                    };
                    head = format!("{head} {s}");
                    for arg in args.by_ref().take(count) {
                        let lane = self.simd_lane(arg, kind, low, high)?;
                        head = format!("{head} {lane}");
                    }
                    continue;
                }
            };
            let arg = args.next().expect("counted above");
            let v = self.expr(arg, Some(&ty))?;
            self.check_fits(arg.span(), &ty, &v.ty)?;
            operands = format!("{operands} {}", v.code);
        }
        let ty = match entry.result {
            "v" => Type::V128,
            "bool" => Type::Bool,
            "" => Type::Void,
            kind => Type::number_named(kind).expect("simd.table: a result"),
        };
        Ok(Some(Value { code: format!("({head}{operands})"), ty }))
    }
}

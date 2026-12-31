//! What is built in besides SIMD, each call one instruction (docs/builtins.md): the atomic instructions (`atomic.x(..)`, the lines of
//! atomic.table), `i31`, the sign extensions, `memory_size` and `memory_grow`, and the branch hints `likely` and `unlikely`.

use std::sync::OnceLock;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::maybe::number;
use crate::source::Res;
use crate::syntax::strip;
use crate::types::Type;

const TABLE: &str = include_str!("atomic.table");
/// The end of a name, the type, the bits of a narrow one.
const WIDTHS: [(&str, &str, &str); 7] = [("i32", "i32", ""), ("i64", "i64", ""), ("u8", "i32", "8"), ("u16", "i32", "16"), ("i64_u8", "i64", "8"), ("i64_u16", "i64", "16"), ("i64_u32", "i64", "32")];
const AFTER: &str = "after the arguments come an offset, a constant number, and a memory";

struct Entry {
    name: String,
    /// The address is the first of them, where there is one.
    params: Vec<&'static str>,
    address: bool,
    result: &'static str,
    instruction: String,
}

fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let mut out = Vec::new();
        for line in TABLE.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let parts: Vec<_> = line.split('|').map(str::trim).collect();
            let (params, result) = parts[1].split_once('>').expect("atomic.table: parameters > result");
            let (params, result) = (params.trim(), result.trim());
            let widths: &[(&str, &str, &str)] = if params.contains('T') || result == "T" { &WIDTHS } else { &[("", "", "")] };
            for name in parts[0].split_whitespace() {
                for (end, ty, bits) in widths {
                    let of = |p: &'static str| if p == "T" { *ty } else if p == "M" { "i32" } else { p };
                    let unsigned = if bits.is_empty() { "" } else { "_u" };
                    out.push(Entry {
                        name: if end.is_empty() { name.to_string() } else { format!("{name}_{end}") },
                        params: params.split_whitespace().map(of).collect(),
                        address: params.starts_with('M'),
                        result: of(result),
                        instruction: parts[2].replace("{t}", ty).replace("{w}", bits).replace("{u}", unsigned).replace("{name}", name),
                    });
                }
            }
        }
        out
    })
}

/// lang/atomic.d.ts.
pub fn declarations() -> String {
    let mut out = String::from(
        "// The atomic instructions of WebAssembly TypeScript. Written by `wtsc atomic-dts` from compiler/src/atomic.table: not by hand. docs/builtins.md says more.\n\
         declare namespace atomic {\n",
    );
    for e in entries() {
        let names: &[&str] = match e.params.len() - usize::from(e.address) {
            0 => &[],
            1 if e.name == "notify" => &["count"],
            1 => &["value"],
            _ if e.name.starts_with("wait") => &["expected", "timeoutNs"],
            _ => &["expected", "replacement"],
        };
        let mut params: Vec<_> = e.params.iter().skip(usize::from(e.address)).zip(names).map(|(t, n)| format!("{n}: {t}")).collect();
        if e.address {
            params.insert(0, "address: i32".into());
            params.push("offset?: i32 | Memory".into());
            params.push("memory?: Memory".into());
        }
        let result = if e.result.is_empty() { "void" } else { e.result };
        out.push_str(&format!("  /** {} */\n  function {}({}): {result};\n", e.instruction, e.name, params.join(", ")));
    }
    out.push_str("}\n");
    out
}

/// `wtsc atomic-dts`: what is written of the table.
pub fn written(command: &str) -> Option<String> {
    (command == "atomic-dts").then(declarations)
}

impl<'a> Compiler<'a> {
    /// Whether the memory is declared shared (`SharedMemory`, outside.rs): `atomic.wait32` and `atomic.wait64`, which trap on a
    /// memory that is not shared, are refused on another.
    pub fn memory_is_shared(&self, memory: usize) -> bool {
        self.memories.get(memory).is_some_and(|m| m.shared)
    }

    /// What follows the own arguments of a call that names a memory, as of `load_f32`: an offset (where the instruction has one) and
    /// the memory. Which memory, and what the instruction is given after its name.
    fn memory_after(&mut self, at: Span, mut more: Vec<&'a Expression<'a>>, with_offset: bool) -> Res<(usize, String)> {
        let memory = more.last().and_then(|m| match strip(m) {
            Expression::Identifier(i) => self.memory_by_name(i.name.as_str(), i.span),
            _ => None,
        });
        if memory.is_some() {
            more.pop();
        }
        let (index, mut out) = match (memory, self.memories.len()) {
            (_, 0) => return self.fail(at, crate::outside::NO_MEMORY),
            (m, 1) => (m.unwrap_or(0), String::new()),
            (Some(m), _) => (m, format!(" ${}", self.memories[m].name())),
            (None, _) => return self.fail(at, "there are several memories: the last argument says which"),
        };
        match more.as_slice() {
            [] => {}
            [offset] if with_offset => match self.memory_offset(offset, index) {
                Some(n) => out = format!("{out} offset={n}"),
                _ => return self.fail(offset.span(), AFTER),
            },
            [other, ..] => return self.fail(other.span(), if with_offset { AFTER } else { "after the arguments comes a memory" }),
        }
        Ok((index, out))
    }

    fn operands(&mut self, args: &[&'a Expression<'a>], types: &[Type]) -> Res<String> {
        let mut out = String::new();
        for (arg, ty) in args.iter().zip(types) {
            let v = self.expr(arg, Some(ty))?;
            self.check_fits(arg.span(), ty, &v.ty)?;
            out = format!("{out} {}", v.code);
        }
        Ok(out)
    }

    /// `atomic.add_i32(address, 1)`, `i31.get_s(v)`: one instruction. None: [space] is no namespace of these.
    pub fn call_builtin_space(&mut self, e: &'a CallExpression<'a>, space: &str, name: &str) -> Res<Option<Value>> {
        if space == "i31" {
            let [x] = e.arguments.as_slice() else { return self.fail(e.span, "1 arguments are needed") };
            if name != "get_s" && name != "get_u" {
                return self.fail(e.span, format!("i31.{name}: i31.get_s(v) and i31.get_u(v) read an i31"));
            }
            let x = self.argument(x)?;
            let v = self.expr(x, Some(&Type::I31))?;
            self.check_fits(x.span(), &Type::I31, &v.ty)?;
            return Ok(Some(Value { code: format!("(i31.{name} {})", v.code), ty: Type::I32 }));
        }
        if space != "atomic" {
            return Ok(None);
        }
        let Some(entry) = entries().iter().find(|x| x.name == name) else {
            return self.fail(e.span, format!("atomic.{name} is no atomic instruction: docs/builtins.md lists them"));
        };
        let mut args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        let needed = entry.params.len();
        let mut head = entry.instruction.clone();
        let mut types: Vec<_> = entry.params.iter().map(|p| Type::number_named(p).expect("atomic.table: a number")).collect();
        if entry.address {
            let more = if args.len() > needed { args.split_off(needed) } else { Vec::new() };
            let (memory, after) = self.memory_after(e.span, more, true)?;
            if name.starts_with("wait") && !self.memory_is_shared(memory) {
                return self.fail(e.span, format!("atomic.{name} waits on a shared memory only (on another it traps): this memory is not declared shared"));
            }
            head += &after;
            types[0] = self.memories[memory].address();
        }
        if args.len() != needed {
            return self.fail(e.span, format!("atomic.{name}: {needed} arguments are needed"));
        }
        let operands = self.operands(&args, &types)?;
        let ty = if entry.result.is_empty() { Type::Void } else { Type::number_named(entry.result).expect("atomic.table: a result") };
        Ok(Some(Value { code: format!("({head}{operands})"), ty }))
    }

    /// `i31(x)`, `extend8_s(x)`, `memory_size()`, `memory_grow(pages)`, `likely(c)`: by a name alone.
    pub fn call_builtin(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let needed = match name {
            "memory_size" => 0,
            "i31" | "extend8_s" | "extend16_s" | "extend32_s" | "memory_grow" | "likely" | "unlikely" => 1,
            _ => return Ok(None),
        };
        let mut args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        if name.starts_with("memory_") {
            if args.len() < needed {
                return self.fail(e.span, format!("{needed} arguments are needed"));
            }
            let more = args.split_off(needed);
            let (index, memory) = self.memory_after(e.span, more, false)?;
            let address = self.memories[index].address();
            let pages = self.operands(&args, std::slice::from_ref(&address))?;
            return Ok(Some(Value { code: format!("(memory.{}{memory}{pages})", &name[7..]), ty: address }));
        }
        let [x] = args.as_slice() else { return self.fail(e.span, "1 arguments are needed") };
        Ok(Some(match name {
            "i31" => Value { code: format!("(ref.i31{})", self.operands(&args, &[Type::I32])?), ty: Type::I31 },
            // advisory: the value is the condition itself; where it is the test of an if or a loop, hint() says so before the branch
            "likely" | "unlikely" => Value { code: self.condition(x)?, ty: Type::Bool },
            _ => {
                let v = self.expr(x, None).map(number)?;
                if !v.ty.is_whole() || (name == "extend32_s" && !matches!(v.ty, Type::I64)) {
                    return self.fail(e.span, if name == "extend32_s" { "extend32_s(x) takes an i64".to_string() } else { format!("{name}(x) takes an i32 or an i64") });
                }
                Value { code: format!("({}.{name} {})", v.ty.kind(), v.code), ty: v.ty }
            }
        }))
    }

    /// What goes before the branch that [test] decides, where it is `likely(c)` or `unlikely(c)`: the annotation of branch hinting.
    /// [leaves]: the branch is taken when the test does not hold (the `br_if` that leaves a loop).
    pub fn hint(&mut self, test: &'a Expression<'a>, leaves: bool) -> &'static str {
        let Expression::CallExpression(c) = strip(test) else { return "" };
        let Expression::Identifier(f) = &c.callee else { return "" };
        let likely = match f.name.as_str() {
            "likely" => true,
            "unlikely" => false,
            _ => return "",
        };
        if self.unique(f.name.as_str(), f.span).is_some() || !matches!(self.find(f.name.as_str()), Ok(None)) {
            return "";
        }
        if likely != leaves { "(@metadata.code.branch_hint \"\\01\") " } else { "(@metadata.code.branch_hint \"\\00\") " }
    }
}

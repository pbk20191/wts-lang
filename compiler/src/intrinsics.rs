//! Calls that are one instruction: `Math.x` and the names of gc.d.ts for what TypeScript has no operator for (unsigned numbers, bits).
//! What Wasm has no instruction for (sin, pow ..) is refused: it would be a call of a library.

use oxc_ast::ast::*;
use oxc_span::GetSpan;

use crate::compiler::{Compiler, Value};
use crate::expressions::Operand;
use crate::source::Res;
use crate::types::Type;

enum Shape {
    /// Both of one kind of whole number; the result is a bool.
    Compares,
    /// Both of one kind of whole number, as the result is.
    Two,
    /// A whole number, as the result is.
    One,
    /// From the type, to the type.
    Changes(Type, Type),
    /// A number read as unsigned, to the type.
    Unsigned(Type),
}

fn intrinsic(name: &str) -> Option<(&'static str, Shape)> {
    Some(match name {
        "ltU" => ("lt_u", Shape::Compares),
        "leU" => ("le_u", Shape::Compares),
        "gtU" => ("gt_u", Shape::Compares),
        "geU" => ("ge_u", Shape::Compares),
        "divU" => ("div_u", Shape::Two),
        "remU" => ("rem_u", Shape::Two),
        "rotl" => ("rotl", Shape::Two),
        "rotr" => ("rotr", Shape::Two),
        "clz" => ("clz", Shape::One),
        "ctz" => ("ctz", Shape::One),
        "popcnt" => ("popcnt", Shape::One),
        "f32Bits" => ("i32.reinterpret_f32", Shape::Changes(Type::F32, Type::I32)),
        "f32OfBits" => ("f32.reinterpret_i32", Shape::Changes(Type::I32, Type::F32)),
        "f64Bits" => ("i64.reinterpret_f64", Shape::Changes(Type::F64, Type::I64)),
        "f64OfBits" => ("f64.reinterpret_i64", Shape::Changes(Type::I64, Type::F64)),
        "i32U" => ("", Shape::Unsigned(Type::I32)),
        "i64U" => ("", Shape::Unsigned(Type::I64)),
        "f32U" => ("", Shape::Unsigned(Type::F32)),
        "f64U" => ("", Shape::Unsigned(Type::F64)),
        _ => return None,
    })
}

impl<'a> Compiler<'a> {
    /// `array_copy(to, at, from, start, count)` and `array_fill(a, at, value, count)`: array.copy and array.fill.
    pub fn array_bulk(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let count = match name {
            "array_copy" => 5,
            "array_fill" => 4,
            // array_clear(a, at, count): the places are as a new array has them, 0 or empty. The one way to write "empty" into
            // a place of an array whose type says never null: what is read from it afterwards traps, as from a new one.
            "array_clear" => 3,
            _ => return Ok(None),
        };
        let args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        if args.len() != count {
            return self.fail(e.span, format!("{count} arguments are needed"));
        }
        let to = self.expr(args[0], None)?;
        let Type::Array(elem) = to.ty.clone() else { return self.fail(args[0].span(), format!("{name} is for an array")) };
        if let Some(outer) = elem.outer.as_ref().filter(|o| !o.mutable) {
            return self.fail(args[0].span(), format!("{} is not written: its places are what it was made with", outer.id));
        }
        if elem.readonly {
            return self.fail(args[0].span(), format!("{} is a readonly array: its places are not written through it", self.src.text_of(args[0].span())));
        }
        let mut from = self.types.array(&elem);
        let places = match count {
            5 => [Type::I32, to.ty, Type::I32, Type::I32].to_vec(),
            4 => [Type::I32, elem.ty.clone(), Type::I32].to_vec(),
            _ => [Type::I32, Type::I32].to_vec(),
        };
        let mut code = to.code;
        for (n, (arg, ty)) in args[1..].iter().zip(&places).enumerate() {
            if count == 3 && n == 1 {
                let empty = if elem.pack.is_some() { "(i32.const 0)".to_string() } else { self.types.zero_of(&elem.ty) };
                code = cat!(code, " ", empty);
            }
            let v = self.expr(arg, Some(ty))?;
            // array.copy goes from one array type to another where the places hold the same: out of one of another module, and
            // into one of it where its places take what ours may hold (a place of ours may be empty)
            let other = match &v.ty {
                Type::Array(a) if count == 5 && n == 1 => a.pack == elem.pack && a.ty.is_same(&elem.ty) && (a.outer.is_some() || !elem.ty.is_strict()),
                _ => false,
            };
            match &v.ty {
                Type::Array(a) if other => from = self.types.array(a),
                _ => self.check_fits(arg.span(), ty, &v.ty)?,
            }
            code = cat!(code, " ", v.code);
        }
        let n = self.types.array(&elem);
        let instruction = if count == 5 { cat!("array.copy ", n, " ", from) } else { cat!("array.fill ", n) };
        Ok(Some(Value { code: cat!("(", instruction, " ", code, ")"), ty: Type::Void }))
    }

    pub fn call_intrinsic(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let Some((op, shape)) = intrinsic(name) else { return Ok(None) };
        let args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        let needed = if matches!(shape, Shape::Compares | Shape::Two) { 2 } else { 1 };
        if args.len() != needed {
            return self.fail(e.span, format!("{needed} arguments are needed"));
        }
        if needed == 2 {
            let (a, b) = self.numbers(Operand::Expr(args[0]), args[1], None)?;
            if !a.ty.is_whole() || !a.ty.same_kind(&b.ty) {
                return self.fail(e.span, format!("{name}(a, b) takes two i32 or two i64"));
            }
            let ty = if matches!(shape, Shape::Compares) { Type::Bool } else { a.ty.clone() };
            return Ok(Some(Value { code: cat!("(", a.ty.kind(), ".", op, " ", a.code, " ", b.code, ")"), ty }));
        }
        let want = if let Shape::Changes(from, _) = &shape { Some(from) } else { None };
        let v = self.expr(args[0], want).map(crate::maybe::number)?;
        let (code, ty) = match shape {
            Shape::Changes(from, to) => {
                self.check_fits(args[0].span(), &from, &v.ty)?;
                (cat!("(", op, " ", v.code, ")"), to)
            }
            Shape::Unsigned(to) => {
                if !v.ty.is_number() {
                    return self.fail(e.span, format!("{name}(x) takes a number"));
                }
                let (t, f) = (to.kind(), v.ty.kind());
                let code = match (&to, &v.ty) {
                    _ if to.same_kind(&v.ty) => v.code,
                    (Type::I64, Type::I32) => cat!("(i64.extend_i32_u ", v.code, ")"),
                    (Type::I32, Type::I64) => cat!("(i32.wrap_i64 ", v.code, ")"),
                    _ if !to.is_whole() && !v.ty.is_whole() => return self.fail(e.span, format!("{name}(x) is for a whole number: {t}(x) changes this one")),
                    _ if to.is_whole() => cat!("(", t, ".trunc_sat_", f, "_u ", v.code, ")"),
                    _ => cat!("(", t, ".convert_", f, "_u ", v.code, ")"),
                };
                (code, to)
            }
            _ => {
                if !v.ty.is_whole() {
                    return self.fail(e.span, format!("{name}(x) takes an i32 or an i64"));
                }
                (cat!("(", v.ty.kind(), ".", op, " ", v.code, ")"), v.ty)
            }
        };
        Ok(Some(Value { code, ty }))
    }

    pub fn call_math(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Value> {
        let count = match name {
            "max" | "min" | "copysign" => 2,
            "sqrt" | "abs" | "floor" | "ceil" | "trunc" => 1,
            _ => return self.fail(e.span, format!("Math.{name} is not in the subset: Wasm has no instruction for it")),
        };
        if e.arguments.len() != count {
            return self.fail(e.span, format!("{count} arguments are needed"));
        }
        let args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        let (ty, args) = match args.as_slice() {
            [a, b] => {
                let (a, b) = self.pair(Operand::Expr(a), b, Some(&Type::F64))?;
                if !a.ty.same_kind(&b.ty) {
                    let (a, b) = (self.types.show(&a.ty), self.types.show(&b.ty));
                    return self.fail(e.span, format!("Math.{name} of {a} and {b}: both are f64 or both f32"));
                }
                (a.ty, cat!(a.code, " ", b.code))
            }
            [a, ..] => {
                let v = self.expr(a, Some(&Type::F64))?;
                (v.ty, v.code)
            }
            [] => unreachable!("counted above"),
        };
        if ty.is_whole() || !ty.is_number() {
            return self.fail(e.span, "Math takes f64 or f32");
        }
        Ok(Value { code: cat!("(", ty.kind(), ".", name, " ", args, ")"), ty })
    }
}

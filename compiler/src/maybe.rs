//! `i32 | null`, `f64 | null`, `bool | null` ..: a number that may be missing. Nothing is boxed, and null is all zeros, as a place that nothing
//! was written to has it. Every bit pattern of the number survives.
//!
//! - i32, bool, and the bits of an f32: one i64, the number in the lower half, with bit 32 set.
//! - f64 and i64: a pair in one v128, the number in lane 0 and 1 in lane 1. JavaScript cannot be given one.
//!
//! TypeScript says where it is no longer null (`if (x !== null) ..`), so there it is read as the number with no test. `x!` tests, and traps.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::GetSpan;

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::types::Type;

const THERE: i64 = 1 << 32;
const NULL: &str = "(i64.const 0)";
const NULL_PAIR: &str = "(v128.const i64x2 0 0)";

impl Type {
    /// This type with null; nothing for what has no room for it.
    pub fn or_null(&self) -> Option<Type> {
        match self {
            Type::I32 | Type::F32 | Type::F64 | Type::I64 | Type::Bool => Some(Type::Maybe(Rc::new(self.clone()))),
            Type::Maybe(_) => Some(self.clone()),
            Type::Opt(_) | Type::Thrown | Type::Extern | Type::Exn => Some(self.clone()),
            _ if self.is_reference() => Some(Type::Opt(Rc::new(self.clone()))),
            _ => None,
        }
    }

    /// The number of a `Maybe`, else the type itself.
    pub fn number_in(&self) -> &Type {
        if let Type::Maybe(t) = self { t } else { self }
    }

    pub fn is_maybe(&self) -> bool {
        matches!(self, Type::Maybe(_))
    }

    /// Whether it is a number of 64 bits or null: a v128.
    pub fn is_pair(&self) -> bool {
        matches!(self, Type::Maybe(t) if matches!(**t, Type::F64 | Type::I64))
    }

    /// The Wasm type of a `Maybe`.
    pub fn maybe_wasm(&self) -> &'static str {
        if self.is_pair() { "v128" } else { "i64" }
    }

    /// null as a `Maybe`.
    pub fn maybe_null(&self) -> &'static str {
        if self.is_pair() { NULL_PAIR } else { NULL }
    }

    /// Whether `code`, of this `Maybe`, is null.
    fn test_null(&self, code: &str) -> String {
        if self.is_pair() { cat!("(i32.eqz (v128.any_true ", code, "))") } else { cat!("(i64.eqz ", code, ")") }
    }

    /// A type that says for both sides of `c ? a : b` what they become.
    pub fn takes_null(&self) -> bool {
        self.is_reference() || self.is_maybe()
    }
}

fn written<T: std::str::FromStr>(code: &str, kind: &str) -> Option<T> {
    code.strip_prefix(kind)?.strip_prefix(".const ")?.strip_suffix(')')?.parse().ok()
}

fn wrapped(code: &str, of: &Type) -> String {
    match of {
        Type::F64 => match written::<f64>(code, "(f64") {
            Some(x) if !x.is_nan() => format!("(v128.const i64x2 {} 1)", x.to_bits() as i64),
            _ => cat!("(i64x2.replace_lane 1 (f64x2.splat ", code, ") (i64.const 1))"),
        },
        Type::I64 => match written::<i64>(code, "(i64") {
            Some(n) => format!("(v128.const i64x2 {n} 1)"),
            None => cat!("(i64x2.replace_lane 1 (i64x2.splat ", code, ") (i64.const 1))"),
        },
        Type::F32 => wrapped(&cat!("(i32.reinterpret_f32 ", code, ")"), &Type::I32),
        _ => match written::<i32>(code, "(i32") {
            Some(n) => format!("(i64.const {})", i64::from(n as u32) | THERE),
            None => format!("(i64.or (i64.extend_i32_u {code}) (i64.const {THERE}))"),
        },
    }
}

fn unwrapped(code: &str, of: &Type) -> String {
    match of {
        Type::F64 => cat!("(f64x2.extract_lane 0 ", code, ")"),
        Type::I64 => cat!("(i64x2.extract_lane 0 ", code, ")"),
        Type::F32 => cat!("(f32.reinterpret_i32 (i32.wrap_i64 ", code, "))"),
        _ => cat!("(i32.wrap_i64 ", code, ")"),
    }
}

/// [v] as the type [want], where only null is between them.
pub fn coerced(v: Value, want: &Type) -> Value {
    let code = match (want, &v.ty) {
        (Type::Maybe(_), Type::Null) => want.maybe_null().into(),
        (Type::Maybe(t), from) if t.is_same(from) => wrapped(&v.code, t),
        (to, Type::Maybe(t)) if t.is_same(to) => unwrapped(&v.code, t),
        _ => return v,
    };
    Value { code, ty: want.clone() }
}

/// The number, where TypeScript knows that there is one.
pub fn number(v: Value) -> Value {
    let ty = v.ty.number_in().clone();
    coerced(v, &ty)
}

impl<'a> Compiler<'a> {
    /// `x!`
    pub fn surely(&mut self, v: Value) -> Value {
        if !v.ty.is_maybe() {
            return v;
        }
        let t = self.temp(&v.ty);
        let test = v.ty.test_null(&cat!("(local.tee $", t, " ", v.code, ")"));
        number(Value { code: cat!("(if (result ", v.ty.maybe_wasm(), ") ", test, " (then (unreachable)) (else (local.get $", t, ")))"), ty: v.ty })
    }

    /// `a === b` where one side may be null.
    pub fn compare_maybe(&mut self, l: Value, r: Value, same: bool) -> Value {
        let of = if l.ty.is_maybe() { l.ty.clone() } else { r.ty.clone() };
        let (l_null, r_null) = (l.ty.is_null() || l.code == of.maybe_null(), r.ty.is_null() || r.code == of.maybe_null());
        let (l, r) = (coerced(l, &of), coerced(r, &of));
        let alike = |a: &str, b: &str| if of.is_pair() { cat!("(i64x2.all_true (i64x2.eq ", a, " ", b, "))") } else { cat!("(i64.eq ", a, " ", b, ")") };
        let code = if l_null || r_null {
            of.test_null(if l_null { &r.code } else { &l.code })
        } else if !matches!(of.number_in(), Type::F64 | Type::F32) {
            alike(&l.code, &r.code)
        } else {
            let (a, b) = (self.temp(&of), self.temp(&of));
            let (at_a, at_b) = (cat!("(local.get $", a, ")"), cat!("(local.get $", b, ")"));
            let number = of.number_in();
            format!(
                "(if (result i32) (i32.or {} {}) (then {}) (else ({}.eq {} {})))",
                of.test_null(&cat!("(local.tee $", a, " ", l.code, ")")),
                of.test_null(&cat!("(local.tee $", b, " ", r.code, ")")),
                alike(&at_a, &at_b),
                number.kind(),
                unwrapped(&at_a, number),
                unwrapped(&at_b, number)
            )
        };
        Value { code: if same { code } else { cat!("(i32.eqz ", code, ")") }, ty: Type::Bool }
    }

    /// `a ?? b` for a number; [end]: where the chain `a` goes when it ends early, [done]: the end of all.
    pub fn coalesce_number(&mut self, a: Value, end: Option<String>, done: &str, right: &'a Expression<'a>, want: Option<&Type>) -> Res<Value> {
        let of = a.ty.number_in().clone();
        let b = self.open(right, Some(want.filter(|w| w.is_maybe()).unwrap_or(&of)))?;
        let ty = match of.or_null() {
            Some(maybe) if b.ty.takes_null() || b.ty.is_null() => maybe,
            _ => of,
        };
        self.check_fits(right.span(), &ty, &b.ty)?;
        let b = coerced(b, &ty);
        let some = if a.ty.is_maybe() {
            let t = self.temp(&a.ty);
            let kept = coerced(Value { code: cat!("(local.get $", t, ")"), ty: a.ty.clone() }, &ty);
            cat!("(if ", a.ty.test_null(&format!("(local.tee ${t} {})", a.code)), " (then) (else (br ", done, " ", kept.code, ")))")
        } else {
            cat!("(br ", done, " ", coerced(a, &ty).code, ")")
        };
        let some = end.map_or(some.clone(), |end| cat!("(block ", end, " ", some, ")"));
        Ok(Value { code: cat!("(block ", done, " (result ", self.types.wasm(&ty), ") ", some, " ", b.code, ")"), ty })
    }
}

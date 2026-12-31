//! `a?.b` and `a ?? b`. Where `a` is null the code leaves for the end of the chain (br_on_null): nothing is kept, nothing is asked twice.
//!
//! In TypeScript `a?.b` is undefined then, which the subset does not have. So a chain says what it is instead, `a?.b ?? 0`, or stands
//! alone as a call, `a?.f();`.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::syntax::{member_of, strip};
use crate::types::Type;

impl<'a> Compiler<'a> {
    pub fn chain_alone(&self, c: &'a ChainExpression<'a>) -> Res<Value> {
        self.fail(c.span, "a?.b is undefined where a is null, and the subset has no undefined: a?.b ?? c says what it is then")
    }

    /// [v], what is before `?.`: where it is null, the chain ends.
    pub fn present(&mut self, v: Value, optional: bool, at: Span) -> Res<Value> {
        if !optional {
            return Ok(v);
        }
        if !v.ty.is_reference() {
            let ty = self.types.show(&v.ty);
            return self.fail(at, format!("?. is for what may be null, and this is {ty}"));
        }
        let end = self.frame().chains.last().expect("in a chain");
        Ok(Value { code: format!("(br_on_null {end} {})", v.code), ty: v.ty.sure().clone() })
    }

    /// The value of a chain, inside of the block that it returns: there it goes where something is null.
    fn chain(&mut self, c: &'a ChainExpression<'a>) -> Res<(String, Value)> {
        let end = format!("$none.{}", self.frame().next());
        self.frame().chains.push(end.clone());
        let v = match &c.expression {
            ChainElement::CallExpression(e) => self.call(e)?,
            ChainElement::ComputedMemberExpression(i) => self.index_value(i)?,
            other => match other.as_member_expression().and_then(member_of) {
                Some(m) => self.member_value(m)?,
                None => return self.fail(c.span, "this chain is not in the subset"),
            },
        };
        self.frame().chains.pop();
        Ok((end, v))
    }

    /// `a?.f();`
    pub fn chain_effect(&mut self, c: &'a ChainExpression<'a>) -> Res<String> {
        if !matches!(c.expression, ChainElement::CallExpression(_)) {
            return self.fail(c.span, "a statement is an assignment or a call");
        }
        let (end, v) = self.chain(c)?;
        let code = if matches!(v.ty, Type::Void | Type::Never) { v.code } else { format!("(drop {})", v.code) };
        Ok(format!("(block {end} {code})"))
    }

    pub fn coalesce(&mut self, l: &'a LogicalExpression<'a>, want: Option<&Type>) -> Res<Value> {
        let done = format!("$some.{}", self.frame().next());
        let (end, a) = match strip(&l.left) {
            Expression::ChainExpression(c) => {
                let (end, v) = self.chain(c)?;
                (Some(end), v)
            }
            e => (None, self.open(e, want)?),
        };
        let is_reference = a.ty.is_reference();
        if a.ty.is_maybe() || (end.is_some() && a.ty.number_in().or_null().is_some_and(|t| t.is_maybe())) {
            return self.coalesce_number(a, end, &done, &l.right, want);
        }
        if !is_reference && (end.is_none() || a.ty.is_null() || a.ty.is_void()) {
            let ty = self.types.show(&a.ty);
            return self.fail(l.left.span(), format!("?? is for what may be null, and this is {ty}"));
        }
        let b = self.expr(&l.right, want.filter(|w| w.is_reference()).or(Some(&a.ty)))?;
        // null on the left is gone after `??`: what is left may be null only if the right may
        let a = if b.ty.is_opt() || b.ty.is_null() { Value { ty: a.ty.or_null().unwrap_or(a.ty.clone()), code: a.code } } else { Value { ty: a.ty.sure().clone(), code: a.code } };
        let ty = match want {
            Some(w) if w.is_reference() && self.fits(w, &a.ty) && self.fits(w, &b.ty) => w,
            _ if self.fits(&a.ty, &b.ty) => &a.ty,
            _ => &b.ty,
        };
        if !self.fits(ty, &a.ty) || !self.fits(ty, &b.ty) {
            let (a, b) = (self.types.show(&a.ty), self.types.show(&b.ty));
            return self.fail(l.span, format!("{a} and {b} are not one type"));
        }
        let some = format!("({} {done} {})", if is_reference { "br_on_non_null" } else { "br" }, a.code);
        let some = end.map_or(some.clone(), |end| format!("(block {end} {some})"));
        Ok(Value { code: format!("(block {done} (result {}) {some} {})", self.types.wasm(ty), b.code), ty: ty.clone() })
    }
}

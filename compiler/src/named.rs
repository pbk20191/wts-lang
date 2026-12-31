//! Parameters by name: a pattern in the place of the last parameter, and at the call an object written out. The object is never made:
//! each of its values is an argument of its own. An array written out is made, in one instruction.
//!
//! ```ts
//! class Slider { constructor({ value, min = 0, max = 1 }: { value: f64; min?: f64; max?: f64 }) { .. } }
//! new Slider({ max: 10, value: 3 });   // call $Slider.new (3) (0) (10)
//! ```
//! The values are computed in the order they are written in; where that is not the order of the parameters, they wait in locals.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Param, Value};
use crate::source::Res;
use crate::syntax::{is_constant, single_name};
use crate::types::{Elem, Type};

const PATTERN: &str = "parameters by name are written { a, b = 0 }: { a: i32; b?: i32 }";

/// Whether a parameter is given by its name, and whether the whole `{ .. }` may be left out.
#[derive(Clone, Copy, PartialEq)]
pub enum Named {
    No,
    Yes,
    OrNothing,
}

impl<'a> Compiler<'a> {
    /// The parameters that the pattern of [p] stands for, in its order.
    pub fn named_params(&mut self, p: &'a FormalParameter<'a>, pattern: &'a ObjectPattern<'a>) -> Res<Vec<Param<'a>>> {
        let named = match p.initializer.as_deref() {
            None => Named::Yes,
            Some(Expression::ObjectExpression(o)) if o.properties.is_empty() => Named::OrNothing,
            Some(e) => return self.fail(e.span(), "what stands for no { .. } at all is = {}: each name has its own value"),
        };
        let Some(TSType::TSTypeLiteral(types)) = p.type_annotation.as_deref().map(|t| &t.type_annotation) else { return self.fail(p.span, PATTERN) };
        if let Some(rest) = &pattern.rest {
            return self.fail(rest.span, PATTERN);
        }
        let mut out = Vec::new();
        for property in &pattern.properties {
            let (id, default) = match &property.value {
                BindingPattern::AssignmentPattern(a) => (&a.left, Some(&a.right)),
                other => (other, None),
            };
            let Some(name) = single_name(id).filter(|_| property.shorthand) else { return self.fail(property.span, PATTERN) };
            let written = types.members.iter().find_map(|m| match m {
                TSSignature::TSPropertySignature(s) if self.src.text_of(s.key.span()) == name => Some(s),
                _ => None,
            });
            let Some(written) = written else { return self.fail(property.span, format!("{name}: its type is not in the braces after")) };
            if written.optional != default.is_some() {
                let (is, needs) = if written.optional { ("may be left out", format!("{name} = 0")) } else { ("has a value for when it is left out", format!("{name}?: type")) };
                return self.fail(written.span, format!("{name} {is}: {needs}"));
            }
            let ty = self.type_at(written.type_annotation.as_deref(), written.span)?;
            let param = Param { name, ty, at: id.span(), default, named };
            if let Some(default) = default {
                self.default_value(&param, default)?;
            } else if named == Named::OrNothing {
                return self.fail(property.span, format!("{name} is needed, so the {{ .. }} is: no = {{}} after it"));
            }
            out.push(param);
        }
        if let Some(more) = types.members.iter().find(|m| !matches!(m, TSSignature::TSPropertySignature(s) if out.iter().any(|p| p.name == self.src.text_of(s.key.span())))) {
            return self.fail(more.span(), "this is not in the braces before: what is given for it would be lost");
        }
        if out.is_empty() { self.fail(p.span, PATTERN) } else { Ok(out) }
    }

    /// The arguments for [params], all by name, from the object [written]; None: it was left out.
    pub fn named_args(&mut self, at: Span, params: &[Param<'a>], written: Option<&'a Expression<'a>>) -> Res<Vec<String>> {
        let mut out: Vec<Option<String>> = vec![None; params.len()];
        let properties: &[ObjectPropertyKind] = match written {
            Some(Expression::ObjectExpression(o)) => &o.properties,
            None if params[0].named == Named::OrNothing => &[],
            other => {
                let names: Vec<_> = params.iter().map(|p| p.name).collect();
                return self.fail(other.map_or(at, GetSpan::span), format!("by name, written out here: {{ {}: .. }}", names.join(": .., ")));
            }
        };
        let mut given = Vec::new();
        for property in properties {
            let ObjectPropertyKind::ObjectProperty(p) = property else { return self.fail(property.span(), "only name: value stands here") };
            let name = self.src.text_of(p.key.span());
            let Some(i) = params.iter().position(|p| p.name == name) else { return self.fail(p.span, format!("{name} is not one of its names")) };
            if given.iter().any(|(j, _)| *j == i) {
                return self.fail(p.span, format!("{name} is there twice"));
            }
            given.push((i, &p.value));
        }
        let in_order = given.is_sorted_by_key(|(i, _)| *i);
        let mut before = String::new();
        for (i, e) in given {
            let ty = &params[i].ty;
            let v = self.expr(e, Some(ty))?;
            self.check_fits(e.span(), ty, &v.ty)?;
            out[i] = Some(if in_order || is_constant(e) {
                v.code
            } else {
                let t = self.temp(ty);
                before += &format!("(local.set ${t} {}) ", v.code);
                format!("(local.get ${t})")
            });
        }
        let mut codes = Vec::new();
        for (code, p) in out.into_iter().zip(params) {
            codes.push(match (code, p.default) {
                (Some(code), _) => code,
                (None, Some(default)) => self.default_value(p, default)?.code,
                (None, None) => return self.fail(written.map_or(at, GetSpan::span), format!("{} is needed", p.name)),
            });
        }
        codes[0].insert_str(0, &before);
        Ok(codes)
    }

    /// `[a, b]`: array.new_fixed. What the places hold is said by what it is given to.
    pub fn array_literal(&mut self, a: &'a ArrayExpression<'a>, want: Option<&Type>) -> Res<Value> {
        let elem: Option<Rc<Elem>> = match want.map(Type::sure) {
            Some(Type::Array(elem)) => Some(elem.clone()),
            _ => None,
        };
        let Some(elem) = elem else { return self.fail(a.span, "what the array holds is not said here: const a: i32[] = [1, 2]") };
        if a.elements.len() > 10_000 {
            return self.fail(a.span, "an array written out has 10000 places at most");
        }
        let mut code = format!("(array.new_fixed {} {}", self.types.array(&elem), a.elements.len());
        for e in &a.elements {
            let Some(e) = e.as_expression() else { return self.fail(e.span(), "a value stands at each place: [...a] would make an array that is not seen. new Array<T>(n), and array_copy into it") };
            let v = self.expr(e, Some(&elem.ty))?;
            self.check_fits(e.span(), &elem.ty, &v.ty)?;
            code.push(' ');
            code += &v.code;
        }
        code.push(')');
        Ok(Value { code, ty: Type::Array(elem) })
    }
}

//! Expressions. Every one is written as one folded WAT expression, with its type beside it.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use std::rc::Rc;

use crate::compiler::{Compiler, Field, Method, Value};
use crate::constants::Number;
use crate::maybe::{coerced, number};
use crate::places::Keep;
use crate::source::Res;
use crate::syntax::{Member, expression_kind, is_literal, member, strip};
use crate::types::{ClassId, ClassRef, Pack, Type};

/// The left side of `a + b`, or what the place of `a += b` holds.
pub enum Operand<'a> {
    Expr(&'a Expression<'a>),
    Given(Value),
}

fn arithmetic(op: BinaryOperator) -> Option<&'static str> {
    Some(match op {
        BinaryOperator::Addition => "add",
        BinaryOperator::Subtraction => "sub",
        BinaryOperator::Multiplication => "mul",
        BinaryOperator::Division => "div",
        BinaryOperator::Remainder => "rem",
        BinaryOperator::BitwiseAnd => "and",
        BinaryOperator::BitwiseOR => "or",
        BinaryOperator::BitwiseXOR => "xor",
        BinaryOperator::ShiftLeft => "shl",
        BinaryOperator::ShiftRight => "shr_s",
        BinaryOperator::ShiftRightZeroFill => "shr_u",
        _ => return None,
    })
}

fn comparison(op: BinaryOperator) -> Option<&'static str> {
    Some(match op {
        BinaryOperator::LessThan => "lt",
        BinaryOperator::LessEqualThan => "le",
        BinaryOperator::GreaterThan => "gt",
        BinaryOperator::GreaterEqualThan => "ge",
        BinaryOperator::Equality | BinaryOperator::StrictEquality => "eq",
        BinaryOperator::Inequality | BinaryOperator::StrictInequality => "ne",
        _ => return None,
    })
}

/// `12` or `0xc`: the number without its sign.
struct Whole {
    magnitude: u128,
    hex: bool,
}

/// A number as a source has it, as WAT takes it: no `_`, and `0b11`, `0o17` as `0x3`, `0xf`.
fn digits_of(text: &str) -> String {
    let text = text.replace('_', "");
    let radix = match text.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("0b") => 2,
        Some("0o") => 8,
        _ => return text,
    };
    u128::from_str_radix(&text[2..], radix).map_or(text, |n| format!("{n:#x}"))
}

fn whole_number(text: &str) -> Option<Whole> {
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let (hex, digits, radix) = digits.map_or((false, text, 10), |d| (true, d, 16));
    if !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    Some(Whole { magnitude: u128::from_str_radix(digits, radix).unwrap_or(u128::MAX), hex })
}

impl Whole {
    /// Whether it is a signed number of so many bits. A hex number may use them all: `0xffffffff` is written for its bits.
    fn fits(&self, bits: u32, negative: bool) -> bool {
        let half = 1u128 << (bits - 1);
        match (negative, self.hex) {
            (true, _) => self.magnitude <= half,
            (false, true) => self.magnitude < half * 2,
            (false, false) => self.magnitude < half,
        }
    }
}

/// Whether [e], a number or null, may be null whatever was tested before: TypeScript narrows only what has a name (`x`, `a.b`).
fn may_give_null(e: &Expression) -> bool {
    match strip(e) {
        Expression::NullLiteral(_) | Expression::CallExpression(_) | Expression::ChainExpression(_) => true,
        Expression::ConditionalExpression(c) => may_give_null(&c.consequent) || may_give_null(&c.alternate),
        Expression::LogicalExpression(l) => l.operator == LogicalOperator::Coalesce && may_give_null(&l.right),
        _ => false,
    }
}

impl<'a> Compiler<'a> {
    /// [want]: the type that is needed here, for what has none of its own (a number written out, null, a closure).
    pub fn expr(&mut self, e: &'a Expression<'a>, want: Option<&Type>) -> Res<Value> {
        let v = self.open(e, want)?;
        if let Some(want) = want.filter(|w| v.ty.is_maybe() && w.is_same(v.ty.number_in()) && may_give_null(e)) {
            let (given, needed) = (self.types.show(&v.ty), self.types.show(want));
            return self.fail(e.span(), format!("{given} given where {needed} is needed"));
        }
        self.note_expression(e);
        let kept = self.hinted_spans.is_empty() || self.hinted_spans.iter().any(|&(from, to)| (from..to).contains(&e.span().start));
        if let Some(hints) = self.hints.as_mut().filter(|_| kept) {
            for at in [e.span(), strip(e).span()] {
                hints.entry((at.start, at.end)).or_insert_with(|| v.ty.clone());
            }
        }
        Ok(match want {
            Some(want) => coerced(v, want),
            None => v,
        })
    }

    /// [expr], where null may come though a number is asked for.
    pub fn open(&mut self, e: &'a Expression<'a>, want: Option<&Type>) -> Res<Value> {
        let e = strip(e);
        let has_sides = matches!(e, Expression::ConditionalExpression(_)) || matches!(e, Expression::LogicalExpression(l) if l.operator == LogicalOperator::Coalesce);
        let v = self.expression(e, if has_sides { want } else { want.map(|w| w.number_in().sure()) })?;
        // what may trap has a place of its own, beside its statement's
        let at = match e {
            Expression::CallExpression(c) => member(&c.callee).map_or(c.span, |m| m.name),
            Expression::NewExpression(_) | Expression::TSAsExpression(_) | Expression::ComputedMemberExpression(_) => e.span(),
            Expression::BinaryExpression(b) if matches!(b.operator, BinaryOperator::Division | BinaryOperator::Remainder) => b.span,
            _ => match member(e) {
                Some(m) => m.name,
                None => return Ok(v),
            },
        };
        Ok(Value { code: self.placed(at, v.code), ty: v.ty })
    }

    fn expression(&mut self, e: &'a Expression<'a>, want: Option<&Type>) -> Res<Value> {
        if let Some(v) = self.build_value(e)? {
            return Ok(v);
        }
        if let Expression::CallExpression(c) = e
            && let Some(n) = self.type_predicate(c)?
        {
            return Ok(n.value());
        }
        match e {
            Expression::NumericLiteral(n) => self.number(n, want, false),
            Expression::StringLiteral(s) => self.literal_text(s.value.as_str(), s.span),
            Expression::TemplateLiteral(t) => self.template_text(t),
            Expression::BooleanLiteral(b) => Ok(Value { code: format!("(i32.const {})", i32::from(b.value)), ty: Type::Bool }),
            Expression::NullLiteral(_) => Ok(Value { code: self.types.null_of(want), ty: Type::Null }),
            Expression::ThisExpression(t) => match self.find("this")? {
                Some(l) => Ok(Value { code: cat!("(local.get $", l.wat, ")"), ty: l.ty }),
                None if self.frames.iter().any(|f| f.building.is_some()) => self.fail(t.span, "this is used before all readonly fields are set: only its fields are set here"),
                None => self.fail(t.span, "no this here"),
            },
            Expression::ArrowFunctionExpression(f) => self.closure(f, want),
            Expression::ArrayExpression(a) => self.array_literal(a, want),
            Expression::ObjectExpression(_) => self.fail(e.span(), "{ .. } stands only where a call gives its arguments by name: an object is made by new, of a class"),
            Expression::Identifier(i) => match self.function_named(i, want)? {
                Some(f) => Ok(f),
                None => self.name(i),
            },
            // `null!`: never there, as TypeScript reads it (what stands after trap(..) in a function that gives something)
            Expression::TSNonNullExpression(n) if matches!(strip(&n.expression), Expression::NullLiteral(_)) => Ok(Value { code: "(unreachable)".into(), ty: Type::Never }),
            Expression::TSNonNullExpression(n) => {
                let v = self.open(&n.expression, want)?;
                let v = self.surely_there(v);
                Ok(self.surely(v))
            }
            Expression::TSAsExpression(a) => self.cast(a),
            Expression::ComputedMemberExpression(i) => self.index_value(i),
            Expression::UnaryExpression(u) => self.unary(u, want),
            Expression::UpdateExpression(u) => self.update(u, false),
            Expression::AssignmentExpression(a) => self.assignment(a, Keep::New),
            Expression::ConditionalExpression(c) => self.conditional(c, want),
            Expression::LogicalExpression(l) if l.operator == LogicalOperator::Coalesce => self.coalesce(l, want),
            Expression::LogicalExpression(l) => self.logical(l),
            Expression::BinaryExpression(b) => {
                if let Some(name) = comparison(b.operator) {
                    self.compare(b, name)
                } else if arithmetic(b.operator).is_some() {
                    self.arith(b.span, b.operator, Operand::Expr(&b.left), &b.right, want)
                } else if b.operator == BinaryOperator::Instanceof {
                    self.instance_of(b)
                } else {
                    self.fail(b.span, format!("{} is not in the subset", b.operator.as_str()))
                }
            }
            Expression::SequenceExpression(_) => self.fail(e.span(), "`a, b` stands in the head of a for only"),
            Expression::NewExpression(n) => self.new_object(n, want),
            Expression::CallExpression(c) => {
                let v = self.call(c)?;
                Ok(self.call_of_itself(c, v))
            }
            Expression::AwaitExpression(a) => self.await_call(a, want),
            Expression::ChainExpression(c) => self.chain_alone(c),
            _ => match member(e) {
                Some(m) => self.member_value(m),
                None => self.fail(e.span(), format!("this expression is not in the subset ({})", expression_kind(e))),
            },
        }
    }

    /// A number written out, with the minus signs before it.
    fn literal(&self, e: &'a Expression<'a>, want: Option<&Type>, negative: bool) -> Res<Value> {
        match strip(e) {
            Expression::NumericLiteral(n) => self.number(n, want, negative),
            Expression::UnaryExpression(u) => self.literal(&u.argument, want, !negative),
            other => self.fail(other.span(), "a number is written out here"),
        }
    }

    /// As it is written: 0.0 is an f64, 0 an i32 where nothing says more.
    fn number(&self, n: &'a NumericLiteral<'a>, want: Option<&Type>, negative: bool) -> Res<Value> {
        let text = digits_of(self.src.text_of(n.span));
        let hex = text.starts_with("0x") || text.starts_with("0X");
        let ty = match want {
            Some(t) if t.is_number() => t.clone(),
            _ if !hex && text.contains(['.', 'e', 'E']) => Type::F64,
            _ => Type::I32,
        };
        let minus = if negative { "-" } else { "" };
        if ty.is_whole() {
            let Some(whole) = whole_number(&text) else { return self.fail(n.span, format!("{text} is no i32")) };
            if !whole.fits(if matches!(ty, Type::I64) { 64 } else { 32 }, negative) {
                return self.fail(n.span, format!("{minus}{text} is no {}", ty.kind()));
            }
        }
        let lead = if text.starts_with('.') { "0" } else { "" }; // WAT has no `.5`
        Ok(Value { code: cat!("(", ty.kind(), ".const ", minus, lead, text, ")"), ty })
    }

    /// A whole number written out whose value is no i32: as the argument of a conversion it is an i64, or refused.
    pub fn is_beyond_i32(&self, e: &'a Expression<'a>) -> bool {
        let (mut e, mut negative) = (strip(e), false);
        while let Expression::UnaryExpression(u) = e {
            negative = !negative;
            e = strip(&u.argument);
        }
        let Expression::NumericLiteral(n) = e else { return false };
        let text = digits_of(self.src.text_of(n.span));
        whole_number(&text).is_some_and(|w| w.magnitude > (1 << 31) - u128::from(!negative))
    }

    /// The name of a function of the top of a file where a value stands: a bare reference to it. The function then has a type by
    /// name (`$bare.N`, or the type of another module that is asked for), which is written with it at the end (emit.rs).
    fn function_named(&mut self, i: &'a IdentifierReference<'a>, want: Option<&Type>) -> Res<Option<Value>> {
        let name = i.name.as_str();
        if self.find(name)?.is_some() {
            return Ok(None);
        }
        let Some(f) = self.unique(name, i.span).and_then(|n| self.function_ids.get(&n).copied()) else { return Ok(None) };
        self.check_handed(self.functions[f].decl, i.span)?;
        let f = &self.functions[f];
        if f.from.is_some() || f.generic {
            return self.fail(i.span, format!("{name} is a function of another module, or has type parameters: it is called, not handed on (an arrow function around the call is)"));
        }
        let (unique, params, ret) = (f.name.clone(), f.params.clone(), f.ret.clone());
        self.when_function(&unique, i.span)?;
        if params.iter().any(|p| p.default.is_some() || p.named != crate::named::Named::No) {
            return self.fail(i.span, format!("{name} has parameters that may be left out: a reference to it has every one"));
        }
        if matches!(want, Some(Type::Fn(_))) {
            // a Closure<..> is an object: the function has one, made when the module starts, whose function calls it
            let signature = Rc::new(crate::types::Signature { params: params.iter().map(|p| p.ty.clone()).collect(), ret, outer: None });
            let n = self.types.signature(&signature);
            if self.wrapped.insert(unique.to_string()) {
                let heads: Vec<_> = signature.params.iter().enumerate().map(|(i, p)| format!("(param $p{i} {})", self.types.wasm(p))).collect();
                let args: Vec<_> = (0..signature.params.len()).map(|i| format!("(local.get $p{i})")).collect();
                let result = self.types.result(&signature.ret);
                self.closures.push(format!("(func ${unique}.closure (type $fn.{n}.t) (param $env (ref null $clo.{n})) {}{result}\n  (call ${unique} {}))", heads.join(" "), args.join(" ")));
                self.closures.push(format!("(global ${unique}.closure (ref $clo.{n}) (struct.new $clo.{n} (ref.func ${unique}.closure)))"));
            }
            return Ok(Some(Value { code: cat!("(global.get $", unique, ".closure)"), ty: Type::Fn(signature) }));
        }
        // of another module's type where that is asked for and the function fits it
        let outer = match want {
            Some(Type::Bare(s)) => s.outer.clone().filter(|_| s.params.len() == params.len() && s.ret.is_same(&ret) && s.params.iter().zip(params.iter()).all(|(a, b)| a.is_same(&b.ty))),
            _ => None,
        };
        let signature = Rc::new(crate::types::Signature { params: params.iter().map(|p| p.ty.clone()).collect(), ret, outer });
        let ty = self.types.bare_type(&signature);
        if let Some(outer) = &signature.outer
            && outer.result.as_ref().is_some_and(|r| r.starts_with("(ref $"))
        {
            return self.fail(i.span, format!("{name} gives what may be null, and ${} gives what is never null: not yet", outer.id));
        }
        match self.function_types.get(&unique) {
            Some((other, _)) if *other != ty => {
                return self.fail(i.span, format!("{name} is handed on as {other} and as {ty}: a function has one type. Another function that calls it has the other"));
            }
            _ => {}
        }
        self.function_types.insert(unique.clone(), (ty, signature.outer.clone()));
        self.closure_names.push(cat!("$", unique));
        Ok(Some(Value { code: cat!("(ref.func $", unique, ")"), ty: Type::Bare(signature) }))
    }

    pub fn name(&mut self, i: &'a IdentifierReference<'a>) -> Res<Value> {
        let name = i.name.as_str();
        if let Some(l) = self.find(name)? {
            self.check_set(&l.wat, name, i.span)?;
            return Ok(self.read_variable(&l));
        }
        self.when_global(name, i.span)?;
        if let Some(g) = self.global(name, i.span) {
            let g = &self.globals[g];
            return Ok(Value { code: self.read_global(g), ty: g.ty.clone() });
        }
        if let Some(n) = self.constant_named(name, i.span)? {
            return Ok(n.value());
        }
        if name == "Infinity" || name == "NaN" {
            return Ok(Number::F64(if name == "NaN" { f64::NAN } else { f64::INFINITY }).value());
        }
        self.refuse_kept(name, i.span)?;
        self.fail(i.span, format!("{name} is not a variable of this file"))
    }

    /// `x as C`, `x as C | null`: null goes through a cast as it is, and `as C` says of a value that may be null that it is
    /// not, as TypeScript reads it (nothing is tested there: `x!` tests).
    fn cast(&mut self, a: &'a TSAsExpression<'a>) -> Res<Value> {
        let to = self.type_of(&a.type_annotation)?;
        if matches!(to, Type::Exn)
            && let Some(v) = self.caught_value(&a.expression)?
        {
            return Ok(v);
        }
        if !to.is_opt() {
            return self.cast_to(a, to, false);
        }
        let v = self.cast_to(a, to.sure().clone(), true)?;
        Ok(Value { code: v.code, ty: to })
    }

    /// [opt]: to `C | null`, so null goes through; else `as C` of null traps, as `!` does (the value is never null after it).
    fn cast_to(&mut self, a: &'a TSAsExpression<'a>, to: Type, opt: bool) -> Res<Value> {
        let v = self.expr(&a.expression, Some(&to))?;
        let strict = to.is_strict();
        let there = move |code: String, from_opt: bool| if from_opt && !opt && strict { cat!("(ref.as_non_null ", code, ")") } else { code };
        if v.ty.is_null() && to.is_reference() {
            return Ok(Value { code: there(v.code, true), ty: to });
        }
        let from_opt = v.ty.is_opt();
        let v = Value { ty: v.ty.sure().clone(), code: v.code };
        if (to.is_maybe() || v.ty.is_null()) && self.fits(&to, &v.ty) {
            let null = v.ty.is_null();
            let v = coerced(v, &to);
            return Ok(if null && !to.is_maybe() { Value { ty: to, ..v } } else { v });
        }
        let known = match (&to, &v.ty) {
            (Type::Ref(class), Type::Ref(from)) => self.is_subclass(from.id, class.id),
            (Type::Ref(_), Type::Thrown) => false,
            // what does not implement it traps at the first call: is<I>(x) asks
            (Type::Interface(_), Type::Thrown) => return Ok(Value { code: cat!("(ref.cast (ref ", if opt { "null " } else { "" }, "$VObject) ", v.code, ")"), ty: to }),
            (Type::Ref(class), Type::Interface(from)) => {
                if !self.may_be(&v.ty, class) {
                    return self.fail(a.span, format!("{} does not implement {}", class.name, from.name));
                }
                false
            }
            (Type::Interface(i), Type::Ref(_) | Type::Interface(_)) => {
                if !self.fits(&to, &v.ty) {
                    return self.fail(a.span, format!("whether it implements {} is not known here: `as` a class that does", i.name));
                }
                true
            }
            (Type::Array(_) | Type::I31, Type::Thrown) => {
                let wasm = if opt { self.types.loose(&to) } else { self.types.wasm(&to) };
                return Ok(Value { code: cat!("(ref.cast ", wasm, " ", v.code, ")"), ty: to });
            }
            (Type::Exn, from) if !matches!(from, Type::Exn | Type::Null) => return self.fail(a.span, crate::module::HOW_EXN),
            (Type::Thrown | Type::Array(_) | Type::Str | Type::Extern | Type::Exn | Type::Fn(_), from) if self.fits(&to, from) => return Ok(Value { code: there(v.code, from_opt), ty: to }),
            _ => return self.fail(a.span, "`as` is for a class: f64(x) and i32(x) change a number"),
        };
        let (Type::Ref(class) | Type::Interface(class)) = &to else { unreachable!("matched above") };
        if !known && matches!(to, Type::Ref(_)) {
            self.told_apart(a.span, &v.ty, class)?;
        }
        let name = if matches!(to, Type::Interface(_)) { "VObject".into() } else { class.name.clone() };
        let code = if known { there(v.code, from_opt) } else { cat!("(ref.cast (ref ", if opt { "null " } else { "" }, "$", name, ") ", v.code, ")") };
        Ok(Value { code, ty: to })
    }

    /// The field [name] of a value of the type [object].
    pub fn field_of(&self, object: &Type, name: Span) -> Option<(ClassRef, Field<'a>)> {
        let Type::Ref(class) = object else { return None };
        self.field(class.id, self.src.text_of(name)).map(|f| (class.clone(), f.clone()))
    }

    pub fn member_value(&mut self, m: Member<'a>) -> Res<Value> {
        let shadowed = matches!(strip(m.object), Expression::Identifier(i) if self.find(i.name.as_str())?.is_some());
        if !shadowed && let Some(n) = self.constant_member(m.object, m.name, m.span)? {
            return Ok(n.value());
        }
        let name = self.src.text_of(m.name);
        if let Some(whole) = self.static_named(m.object, name)? {
            let Some(g) = self.global_ids.get(&whole).map(|&g| &self.globals[g]) else {
                return self.fail(m.span, format!("{}: no static field of that name", self.src.text_of(m.span)));
            };
            return Ok(Value { code: self.read_global(g), ty: g.ty.clone() });
        }
        if let Expression::Super(_) = m.object {
            let base = self.frame().class.and_then(|c| self.classes[c].base);
            let Some(get) = base.and_then(|b| self.accessor(b, "get", name)) else { return self.fail(m.span, format!("super.{name}: no getter of that name")) };
            if get.is_abstract() {
                return self.fail(m.span, format!("super.{name} is abstract: there is no function to call"));
            }
            return Ok(Value { code: cat!("(call ", get.wat_name(), " (local.get $this))"), ty: get.ret });
        }
        let o = self.object(m.object, m.optional)?;
        if let Type::Ref(c) | Type::View(c) = o.ty.sure() {
            self.may_name(c.id, name, false, m.span)?;
        }
        self.when_field(o.ty.sure(), name, m.span)?;
        let o = self.present(o, m.optional, m.span)?;
        if matches!(o.ty, Type::Array(_)) && self.src.text_of(m.name) == "length" {
            return Ok(Value { code: cat!("(array.len ", Self::untested(&o.code), ")"), ty: Type::I32 });
        }
        if matches!(o.ty, Type::Str) && name == "length" {
            return Ok(self.text_length(&o));
        }
        if let Some(v) = self.view_member(&o, m.name)? {
            return Ok(v);
        }
        if let Some(v) = self.interface_get(&o, name) {
            return Ok(v);
        }
        match self.field_of(&o.ty, m.name) {
            Some((class, f)) => {
                let code = cat!("(struct.get", Pack::how(f.pack), " $", class.name, " $", f.name, " ", Self::untested(&o.code), ")");
                if let Type::Opt(there) = &f.ty
                    && f.readonly
                    && self.told_of(m.object, f.name)
                {
                    return Ok(Value { code: Self::checked(code, there), ty: (**there).clone() });
                }
                Ok(Value { code: if self.starts_empty(&f) { Self::checked(code, &f.ty) } else { code }, ty: f.ty })
            }
            None if matches!(o.ty, Type::Interface(_)) => self.fail(m.span, format!("{}: the interface has no getter of that name", self.src.text_of(m.span))),
            None => {
                if let Type::Ref(class) | Type::View(class) = &o.ty
                    && let Some(get) = self.accessor(class.id, "get", name)
                {
                    return Ok(self.method_call(&class.clone(), &get, &o, ""));
                }
                self.fail(m.span, format!("{}: no field of that name", self.src.text_of(m.span)))
            }
        }
    }

    /// The getter or the setter of [name], itself or of a base.
    pub fn accessor(&self, class: ClassId, kind: &str, name: &str) -> Option<Method<'a>> {
        // the method `kind:name`, without the name being made
        let is = |n: &str| n.len() == kind.len() + 1 + name.len() && n.starts_with(kind) && n.as_bytes()[kind.len()] == b':' && n.ends_with(name);
        self.bases(class).find_map(|c| self.classes[c].methods.iter().find(|m| is(m.name))).cloned()
    }

    /// What `C.name` is in the module when [object] is a class: whether there is one is not looked at.
    pub fn static_named(&mut self, object: &'a Expression<'a>, name: &str) -> Res<Option<Rc<str>>> {
        let Expression::Identifier(i) = strip(object) else { return Ok(None) };
        if self.find(i.name.as_str())?.is_some() {
            return Ok(None);
        }
        let class = self.unique(i.name.as_str(), i.span).filter(|n| self.class_ids.contains_key(n));
        if let Some(&id) = class.as_ref().and_then(|c| self.class_ids.get(c)) {
            self.may_name(id, name, true, i.span)?;
        }
        let whole: Option<Rc<str>> = class.map(|c| cat!(c, "::", name).into());
        if let Some(whole) = &whole {
            self.when_static(whole, i.span)?;
        }
        Ok(whole)
    }

    /// An array and its index; or an object of a class with `[i: i32]: T`.
    pub fn indexed(&mut self, i: &'a ComputedMemberExpression<'a>, list: Value) -> Res<(Value, Value)> {
        let index = self.expr(&i.expression, Some(&Type::I32))?;
        let is_list = match &list.ty {
            Type::Array(_) => true,
            Type::Ref(c) => self.index_signature(c.id).is_some(),
            _ => false,
        };
        if is_list && matches!(index.ty, Type::I32) { Ok((list, index)) } else { self.fail(i.span, "what is indexed is an array, by an i32") }
    }

    pub fn index_value(&mut self, i: &'a ComputedMemberExpression<'a>) -> Res<Value> {
        let list = self.object(&i.object, i.optional)?;
        let list = self.present(list, i.optional, i.span)?;
        if let Type::View(class) = list.ty.clone() {
            return self.view_element(&class, &list, i);
        }
        let (list, index) = self.indexed(i, list)?;
        match list.ty.clone() {
            Type::Ref(class) => {
                let at = self.method(class.id, "at").cloned().expect("a class with an index has it");
                Ok(self.method_call(&class, &at, &list, &index.code))
            }
            Type::Array(elem) => Ok(self.element(&elem, &list.code, &index.code)),
            _ => unreachable!("indexed() lets arrays and classes pass"),
        }
    }

    fn unary(&mut self, u: &'a UnaryExpression<'a>, want: Option<&Type>) -> Res<Value> {
        match u.operator {
            UnaryOperator::LogicalNot => {
                let v = self.expr(&u.argument, None).map(number)?;
                if !v.ty.is_bool() {
                    return self.fail(u.span, "! is for a bool (a reference is compared with null)");
                }
                Ok(Value { code: cat!("(i32.eqz ", v.code, ")"), ty: Type::Bool })
            }
            UnaryOperator::UnaryNegation => {
                if is_literal(&u.argument) {
                    return self.literal(&u.argument, want, true);
                }
                let v = self.expr(&u.argument, want).map(number)?;
                if !v.ty.is_number() {
                    return self.fail(u.span, "- is for a number");
                }
                let t = v.ty.kind();
                let code = if v.ty.is_whole() { cat!("(", t, ".sub (", t, ".const 0) ", v.code, ")") } else { cat!("(", t, ".neg ", v.code, ")") };
                Ok(Value { code, ty: v.ty })
            }
            UnaryOperator::BitwiseNot => {
                let v = self.expr(&u.argument, want).map(number)?;
                if !v.ty.is_whole() {
                    return self.fail(u.span, "~ is for i32 and i64");
                }
                let t = v.ty.kind();
                Ok(Value { code: cat!("(", t, ".xor ", v.code, " (", t, ".const -1))"), ty: v.ty })
            }
            UnaryOperator::UnaryPlus => self.fail(u.span, "this operator is not in the subset"),
            _ => self.fail(u.span, format!("this expression is not in the subset ({})", self.src.text_of(u.span))),
        }
    }

    fn conditional(&mut self, c: &'a ConditionalExpression<'a>, want: Option<&Type>) -> Res<Value> {
        if let Some(holds) = self.decided(&c.test) {
            return self.guarded(&c.test, holds, |me| me.expr(if holds { &c.consequent } else { &c.alternate }, want));
        }
        let test = self.condition(&c.test)?;
        // as pair(): a number written out takes the type of the other side
        let (a, b) = if is_literal(&c.consequent) && !is_literal(&c.alternate) {
            let b = self.expr_where(&c.test, false, &c.alternate, want)?;
            (self.expr_where(&c.test, true, &c.consequent, Some(&b.ty))?, b)
        } else {
            let a = self.expr_where(&c.test, true, &c.consequent, want)?;
            let b = self.expr_where(&c.test, false, &c.alternate, want.filter(|t| t.takes_null()).or(Some(&a.ty).filter(|t| !t.is_null())))?;
            (a, b)
        };
        let maybe = if a.ty.is_null() { b.ty.or_null() } else if b.ty.is_null() { a.ty.or_null() } else { None };
        let ty = if let Some(want) = want.filter(|w| w.takes_null() && self.fits(w, &a.ty) && self.fits(w, &b.ty)) {
            want
        } else if let Some(maybe) = maybe.as_ref().filter(|t| t.is_maybe() || t.is_opt()) {
            maybe
        } else if b.ty.is_maybe() {
            &b.ty
        } else if a.ty.is_null() || matches!(a.ty, Type::Never) {
            &b.ty
        } else if b.ty.is_null() || self.fits(&a.ty, &b.ty) {
            &a.ty
        } else {
            &b.ty
        };
        if !self.fits(ty, &a.ty) || !self.fits(ty, &b.ty) || ty.is_null() {
            let (a, b) = (self.types.show(&a.ty), self.types.show(&b.ty));
            return self.fail(c.span, format!("{a} and {b} are not one type"));
        }
        let ty = ty.clone();
        let (a, b) = (coerced(a, &ty), coerced(b, &ty));
        Ok(Value { code: cat!(self.hint(&c.test, false), "(if (result ", self.types.wasm(&ty), ") ", test, " (then ", a.code, ") (else ", b.code, "))"), ty })
    }

    fn logical(&mut self, l: &'a LogicalExpression<'a>) -> Res<Value> {
        if let Some(holds) = self.decided(&l.left) {
            return if holds == (l.operator == LogicalOperator::Or) {
                Ok(Number::Bool(holds).value())
            } else {
                self.guarded(&l.left, holds, |me| Ok(Value { code: me.condition(&l.right)?, ty: Type::Bool }))
            };
        }
        let a = self.condition(&l.left)?;
        let is_or = l.operator == LogicalOperator::Or;
        let b = self.scoped(|c| Ok(c.narrow(&l.left, !is_or)? + &c.condition(&l.right)?))?;
        let code =
            if is_or { cat!("(if (result i32) ", a, " (then (i32.const 1)) (else ", b, "))") } else { cat!("(if (result i32) ", a, " (then ", b, ") (else (i32.const 0)))") };
        Ok(Value { code, ty: Type::Bool })
    }

    fn compare(&mut self, e: &'a BinaryExpression<'a>, name: &str) -> Res<Value> {
        let (l, r) = self.pair(Operand::Expr(&e.left), &e.right, None)?;
        let equality = name == "eq" || name == "ne";
        if equality && (l.ty.is_maybe() || r.ty.is_maybe()) && self.fits(&l.ty, &r.ty) | self.fits(&r.ty, &l.ty) {
            return Ok(self.compare_maybe(l, r, name == "eq"));
        }
        let (l, r) = (number(l), number(r));
        // what may be null is compared as what it is
        let (l, r) = (Value { ty: l.ty.sure().clone(), code: l.code }, Value { ty: r.ty.sure().clone(), code: r.code });
        let is_reference = |t: &Type| t.is_reference() || t.is_null();
        let is_object = |t: &Type| matches!(t, Type::Ref(_) | Type::Interface(_) | Type::Array(_) | Type::Fn(_) | Type::Thrown | Type::I31);
        if let (Type::Str, Type::Str) = (&l.ty, &r.ty) {
            return Ok(self.compare_text(name, &l, &r));
        }
        if is_reference(&l.ty) || is_reference(&r.ty) {
            if !equality {
                return self.fail(e.span, "references are equal or not");
            }
            let one = match (&l.ty, &r.ty) {
                (l_ty, Type::Null) if is_reference(l_ty) => cat!("(ref.is_null ", l.code, ")"),
                (Type::Null, r_ty) if is_reference(r_ty) => cat!("(ref.is_null ", r.code, ")"),
                (Type::Array(a), Type::Array(b)) if !l.ty.is_same(&r.ty) => {
                    let _ = (a, b);
                    let (l, r) = (self.types.show(&l.ty), self.types.show(&r.ty));
                    return self.fail(e.span, format!("{l} compared with {r}: they are never the same array"));
                }
                (l_ty, r_ty) if is_object(l_ty) && is_object(r_ty) => {
                    // `unknown` is any reference: only those of GC have an identity. Another one (of the host) traps
                    let eq = |ty: &Type, code: &str| if matches!(ty, Type::Thrown) { cat!("(ref.cast (ref null eq) ", code, ")") } else { code.to_string() };
                    cat!("(ref.eq ", eq(l_ty, &l.code), " ", eq(r_ty, &r.code), ")")
                }
                _ => return self.fail(e.span, "an externref, an exnref and a function reference are compared with null only"),
            };
            let code = if name == "eq" { one } else { cat!("(i32.eqz ", one, ")") };
            return Ok(Value { code, ty: Type::Bool });
        }
        if !l.ty.is_same(&r.ty) {
            let (l, r) = (self.types.show(&l.ty), self.types.show(&r.ty));
            return self.fail(e.span, format!("{l} compared with {r}"));
        }
        if matches!(l.ty, Type::View(_)) && !equality {
            return self.fail(e.span, "views are equal or not: addressOf(v) is a number");
        }
        let wide = matches!(&l.ty, Type::View(c) if self.types.wide.contains(&c.id));
        let t = if l.ty.is_number() { l.ty.kind() } else if wide { "i64" } else { "i32" };
        let sign = if t.starts_with('i') && !equality { "_s" } else { "" };
        Ok(Value { code: cat!("(", t, ".", name, sign, " ", l.code, " ", r.code, ")"), ty: Type::Bool })
    }

    /// Two numbers.
    pub fn numbers(&mut self, l: Operand<'a>, r: &'a Expression<'a>, want: Option<&Type>) -> Res<(Value, Value)> {
        self.pair(l, r, want).map(|(l, r)| (number(l), number(r)))
    }

    /// Two operands of one type: a number written out takes the type of the other.
    pub fn pair(&mut self, l: Operand<'a>, r: &'a Expression<'a>, want: Option<&Type>) -> Res<(Value, Value)> {
        if let Operand::Expr(literal) = &l
            && is_literal(literal)
            && !is_literal(r)
        {
            let r = self.expr(r, want)?;
            let l = self.expr(literal, Some(&r.ty))?;
            return Ok((l, r));
        }
        let l = match l {
            Operand::Expr(e) => self.expr(e, want)?,
            Operand::Given(v) => v,
        };
        let r = self.open(r, want.filter(|t| t.is_reference()).or(Some(&l.ty).filter(|t| !t.is_null())))?;
        Ok((l, r))
    }

    pub fn arith(&mut self, at: Span, op: BinaryOperator, l: Operand<'a>, r: &'a Expression<'a>, want: Option<&Type>) -> Res<Value> {
        let (l, r) = self.numbers(l, r, want.map(Type::number_in).filter(|t| t.is_number()))?;
        let sign = op.as_str();
        if let (Type::Str, Type::Str, BinaryOperator::Addition) = (&l.ty, &r.ty, op) {
            return Ok(self.joined(&l, &r));
        }
        if !l.ty.is_number() || !l.ty.same_kind(&r.ty) {
            let sides = if matches!(l.ty, Type::I32 | Type::F64) { "i32 or both f64" } else { "of one kind of number" };
            let (l, r) = (self.types.show(&l.ty), self.types.show(&r.ty));
            return self.fail(at, format!("{l} {sign} {r}: both sides are {sides} (f64(x) and i32(x) change one)"));
        }
        let name = arithmetic(op).expect("the callers ask for arithmetic only");
        let (t, whole) = (l.ty.kind(), l.ty.is_whole());
        if !whole && !matches!(name, "add" | "sub" | "mul" | "div") {
            return self.fail(at, format!("{sign} is for i32 and i64"));
        }
        let signed = if whole && matches!(name, "div" | "rem") { "_s" } else { "" };
        Ok(Value { code: cat!("(", t, ".", name, signed, " ", l.code, " ", r.code, ")"), ty: l.ty })
    }

    pub fn condition(&mut self, e: &'a Expression<'a>) -> Res<String> {
        let v = self.expr(e, None).map(number)?;
        if !v.ty.is_bool() {
            let ty = self.types.show(&v.ty);
            return self.fail(strip(e).span(), format!("a condition is a bool, this is {ty} (compare a number, or a reference with null)"));
        }
        Ok(v.code)
    }
}

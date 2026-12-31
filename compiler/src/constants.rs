//! What is known when the module is made: `const` of a number at the top of a file, and the members of an enum. No global and no
//! memory: each use is the number itself. A constant is made of numbers written out, other constants and operators.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::syntax::{Top, is_literal, member, strip, top};
use crate::types::Type;

const NOT_KNOWN: &str = "a constant is made of numbers written out, other constants and operators";

thread_local! {
    /// In [Compiler::decided], where what is not known is no fault and its message is thrown away: none is written.
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Clone, Copy, PartialEq)]
pub enum Number {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    Bool(bool),
}

/// A constant by its name in the module: `X`, or `E.A` for a member of an enum.
pub struct Constant<'a> {
    init: Option<&'a Expression<'a>>,
    ty: Option<Type>,
    /// The member of an enum: whose, and the one before it.
    within: Option<(Rc<str>, Option<Rc<str>>)>,
    at: Span,
    state: State,
}

#[derive(Clone, Copy)]
enum State {
    Waiting,
    /// Being worked out: a constant that needs itself is met here.
    Busy,
    Known(Number),
}

fn text<T: std::fmt::Debug>(float: T) -> String {
    format!("{float:?}").replace("NaN", "nan")
}

impl Number {
    pub fn ty(self) -> Type {
        match self {
            Number::I32(_) => Type::I32,
            Number::I64(_) => Type::I64,
            Number::F32(_) => Type::F32,
            Number::F64(_) => Type::F64,
            Number::Bool(_) => Type::Bool,
        }
    }

    pub fn value(self) -> Value {
        let code = match self {
            Number::I32(v) => format!("(i32.const {v})"),
            Number::I64(v) => format!("(i64.const {v})"),
            Number::F32(v) => format!("(f32.const {})", text(v)),
            Number::F64(v) => format!("(f64.const {})", text(v)),
            Number::Bool(v) => format!("(i32.const {})", i32::from(v)),
        };
        Value { code, ty: self.ty() }
    }

    /// As the instruction for it does: `f64(x)`, `i32(x)` ..
    fn converted(self, to: &Type) -> Option<Number> {
        macro_rules! as_all {
            ($v:expr) => {
                match to {
                    Type::I32 => Number::I32($v as i32),
                    Type::I64 => Number::I64($v as i64),
                    Type::F32 => Number::F32($v as f32),
                    Type::F64 => Number::F64($v as f64),
                    _ => return None,
                }
            };
        }
        Some(match self {
            Number::I32(v) => as_all!(v),
            Number::I64(v) => as_all!(v),
            Number::F32(v) => as_all!(v),
            Number::F64(v) => as_all!(v),
            Number::Bool(_) => return None,
        })
    }

    fn negated(self) -> Option<Number> {
        Some(match self {
            Number::I32(v) => Number::I32(v.wrapping_neg()),
            Number::I64(v) => Number::I64(v.wrapping_neg()),
            Number::F32(v) => Number::F32(-v),
            Number::F64(v) => Number::F64(-v),
            Number::Bool(_) => return None,
        })
    }

    fn inverted(self) -> Option<Number> {
        Some(match self {
            Number::I32(v) => Number::I32(!v),
            Number::I64(v) => Number::I64(!v),
            _ => return None,
        })
    }
}

fn compared<T: PartialOrd>(op: BinaryOperator, a: T, b: T) -> Option<Number> {
    Some(Number::Bool(match op {
        BinaryOperator::LessThan => a < b,
        BinaryOperator::LessEqualThan => a <= b,
        BinaryOperator::GreaterThan => a > b,
        BinaryOperator::GreaterEqualThan => a >= b,
        BinaryOperator::Equality | BinaryOperator::StrictEquality => a == b,
        BinaryOperator::Inequality | BinaryOperator::StrictInequality => a != b,
        _ => return None,
    }))
}

/// What the instruction gives; nothing where it would trap or the types have no such operator.
fn combined(op: BinaryOperator, a: Number, b: Number) -> Option<Number> {
    macro_rules! whole {
        ($kind:ident, $unsigned:ty, $a:expr, $b:expr) => {{
            let (a, b) = ($a, $b);
            Some(Number::$kind(match op {
                BinaryOperator::Addition => a.wrapping_add(b),
                BinaryOperator::Subtraction => a.wrapping_sub(b),
                BinaryOperator::Multiplication => a.wrapping_mul(b),
                BinaryOperator::Division => a.checked_div(b)?,
                BinaryOperator::Remainder if b != 0 => a.wrapping_rem(b),
                BinaryOperator::BitwiseAnd => a & b,
                BinaryOperator::BitwiseOR => a | b,
                BinaryOperator::BitwiseXOR => a ^ b,
                BinaryOperator::ShiftLeft => a.wrapping_shl(b as u32),
                BinaryOperator::ShiftRight => a.wrapping_shr(b as u32),
                BinaryOperator::ShiftRightZeroFill => (a as $unsigned).wrapping_shr(b as u32) as _,
                _ => return compared(op, a, b),
            }))
        }};
    }
    macro_rules! float {
        ($kind:ident, $a:expr, $b:expr) => {{
            let (a, b) = ($a, $b);
            Some(Number::$kind(match op {
                BinaryOperator::Addition => a + b,
                BinaryOperator::Subtraction => a - b,
                BinaryOperator::Multiplication => a * b,
                BinaryOperator::Division => a / b,
                _ => return compared(op, a, b),
            }))
        }};
    }
    match (a, b) {
        (Number::I32(a), Number::I32(b)) => whole!(I32, u32, a, b),
        (Number::I64(a), Number::I64(b)) => whole!(I64, u64, a, b),
        (Number::F32(a), Number::F32(b)) => float!(F32, a, b),
        (Number::F64(a), Number::F64(b)) => float!(F64, a, b),
        (Number::Bool(a), Number::Bool(b)) => compared(op, a, b).filter(|_| op.is_equality()),
        _ => None,
    }
}

/// `Math.PI` and the others: f64.
pub fn of_math(name: &str) -> Option<Number> {
    use std::f64::consts as c;
    Some(Number::F64(match name {
        "PI" => c::PI,
        "E" => c::E,
        "LN2" => c::LN_2,
        "LN10" => c::LN_10,
        "LOG2E" => c::LOG2_E,
        "LOG10E" => c::LOG10_E,
        "SQRT2" => c::SQRT_2,
        "SQRT1_2" => c::FRAC_1_SQRT_2,
        _ => return None,
    }))
}

impl<'a> Compiler<'a> {
    /// Finds the constants of all files, then works each out, so that a wrong one is told of also where nothing uses it.
    pub fn declare_constants(&mut self) -> Res<()> {
        let mut found = Vec::new();
        for s in self.programs().into_iter().flat_map(|p| &p.body) {
            match top(s) {
                Top::Enum { decl, .. } => self.declare_enum(decl, &mut found)?,
                Top::Class { decl, .. } => self.declare_statics(decl, &mut found)?,
                Top::Variables { decl, .. } if decl.kind == VariableDeclarationKind::Const && !decl.declare => {
                    for d in &decl.declarations {
                        let Some(id) = d.id.get_binding_identifier() else { return self.fail(d.span, "one name a declaration") };
                        if self.is_module_thing(d) {
                            continue;
                        }
                        let ty = match &d.type_annotation {
                            Some(t) => Some(self.type_of(&t.type_annotation)?),
                            None => None,
                        };
                        if ty.as_ref().is_some_and(Type::is_reference) || matches!(&d.init, Some(Expression::StringLiteral(_))) {
                            continue; // a variable that is never assigned to
                        }
                        let name = self.unique(id.name.as_str(), id.span).expect("named before");
                        self.constants.insert(name.clone(), Constant { init: d.init.as_ref(), ty, within: None, at: d.span, state: State::Waiting });
                        found.push(name);
                    }
                }
                _ => {}
            }
        }
        for name in found {
            self.known(&name, Span::default())?;
        }
        Ok(())
    }

    /// `static readonly x = number`, by the name `C::x`.
    fn declare_statics(&mut self, decl: &'a Class<'a>, found: &mut Vec<Rc<str>>) -> Res<()> {
        let Some(id) = &decl.id else { return Ok(()) };
        for member in &decl.body.body {
            if decl.type_parameters.is_some() && member.r#static() {
                return self.fail(member.span(), "a class with type parameters has no static members: they stand beside it, at the top");
            }
            let ClassElement::PropertyDefinition(p) = member else { continue };
            if !p.r#static || !p.readonly {
                continue;
            }
            let ty = match &p.type_annotation {
                Some(t) => Some(self.type_of(&t.type_annotation)?),
                None => None,
            };
            if ty.as_ref().is_some_and(Type::is_reference) || matches!(&p.value, Some(Expression::StringLiteral(_))) {
                continue;
            }
            let name: Rc<str> = format!("{}::{}", self.unique(id.name.as_str(), id.span).expect("named before"), self.src.text_of(p.key.span())).into();
            self.constants.insert(name.clone(), Constant { init: p.value.as_ref(), ty, within: None, at: p.span, state: State::Waiting });
            found.push(name);
        }
        Ok(())
    }

    fn declare_enum(&mut self, decl: &'a TSEnumDeclaration<'a>, found: &mut Vec<Rc<str>>) -> Res<()> {
        if decl.declare {
            return self.fail(decl.span, "an enum is not declared outside");
        }
        let whose = self.unique(decl.id.name.as_str(), decl.id.span).expect("named before");
        let mut before = None;
        for m in &decl.body.members {
            let TSEnumMemberName::Identifier(id) = &m.id else { return self.fail(m.span, "a member of an enum has a plain name") };
            let name: Rc<str> = format!("{whose}.{}", id.name).into();
            let constant = Constant { init: m.initializer.as_ref(), ty: Some(Type::I32), within: Some((whose.clone(), before)), at: m.span, state: State::Waiting };
            if self.constants.insert(name.clone(), constant).is_some() {
                return self.fail(m.span, format!("{} is declared twice", id.name));
            }
            found.push(name.clone());
            before = Some(name);
        }
        Ok(())
    }

    /// The enum that [name] stands for where it is written.
    pub fn enum_named(&self, name: &str, at: Span) -> Option<Rc<str>> {
        self.unique(name, at).filter(|n| self.enums.contains(n))
    }

    /// The constant that [name] is where it is written, if it is one.
    pub fn constant_named(&mut self, name: &str, at: Span) -> Res<Option<Number>> {
        match self.unique(name, at) {
            Some(n) if self.constants.contains_key(&n) => self.known(&n, at).map(Some),
            _ => Ok(None),
        }
    }

    /// `E.A`, `C.x` of a class and `Math.PI`.
    pub fn constant_member(&mut self, object: &'a Expression<'a>, name: Span, at: Span) -> Res<Option<Number>> {
        let Expression::Identifier(i) = strip(object) else { return Ok(None) };
        let (object, name) = (i.name.as_str(), self.src.text_of(name));
        if let Some(whose) = self.enum_named(object, i.span) {
            let full: Rc<str> = format!("{whose}.{name}").into();
            if !self.constants.contains_key(&full) {
                return self.fail(at, format!("{object} has no member {name}"));
            }
            return self.known(&full, at).map(Some);
        }
        if let Some(class) = self.unique(object, i.span) {
            let full: Rc<str> = format!("{class}::{name}").into();
            return if self.constants.contains_key(&full) { self.known(&full, at).map(Some) } else { Ok(None) };
        }
        Ok(if object == "Math" && self.unique(object, i.span).is_none() { of_math(name) } else { None })
    }

    /// The number a constant is; [at]: where it is used.
    fn known(&mut self, name: &Rc<str>, at: Span) -> Res<Number> {
        let c = self.constants.get_mut(name).expect("a constant");
        match c.state {
            State::Known(n) => return Ok(n),
            State::Busy => return self.fail(at, format!("{name} is made of itself")),
            State::Waiting => c.state = State::Busy,
        }
        let (init, ty, within, place) = (c.init, c.ty.clone(), c.within.clone(), c.at);
        let number = match (init, &within) {
            (Some(e), _) => self.folded(e, ty.as_ref(), within.as_ref().map(|w| &w.0))?,
            (None, Some((_, None))) => Number::I32(0),
            (None, Some((_, Some(before)))) => match self.known(&before.clone(), place)? {
                Number::I32(n) if n < i32::MAX => Number::I32(n + 1),
                _ => return self.fail(place, "the member after the greatest i32 is given a number"),
            },
            (None, None) => return self.fail(place, "a const has a value"),
        };
        if let Some(ty) = ty.filter(|t| !t.is_same(&number.ty())) {
            if within.is_some() {
                return self.fail(place, "a member of an enum is an i32");
            }
            let (from, to) = (self.types.show(&number.ty()), self.types.show(&ty));
            return self.fail(place, format!("{from} given where {to} is needed"));
        }
        self.constants.get_mut(name).expect("a constant").state = State::Known(number);
        Ok(number)
    }

    /// An expression whose value is known here: of a `case`, of the first value of a variable at the top.
    pub fn constant(&mut self, e: &'a Expression<'a>, want: Option<&Type>) -> Res<Number> {
        self.folded(e, want, None)
    }

    /// A condition of constants alone, as `if (DEV)`: known here, and the side that is not taken is not translated. So a setting of the
    /// build is an `export const` of a file that the build writes, and what only the other setting calls is not in the module.
    pub fn decided(&mut self, test: &'a Expression<'a>) -> Option<bool> {
        if let Some(known) = Self::build_compares(test) {
            return Some(known);
        }
        let quiet = QUIET.replace(true);
        let folded = self.folded(test, None, None);
        QUIET.set(quiet);
        match folded {
            Ok(Number::Bool(b)) => Some(b),
            _ => None,
        }
    }

    /// [within]: the enum whose members are named without it.
    fn folded(&mut self, e: &'a Expression<'a>, want: Option<&Type>, within: Option<&Rc<str>>) -> Res<Number> {
        let e = strip(e);
        let number = match e {
            _ if is_literal(e) => Some(self.written_out(e, want)?),
            Expression::BooleanLiteral(b) => Some(Number::Bool(b.value)),
            Expression::Identifier(i) => {
                let name = i.name.as_str();
                let own = within.map(|w| Rc::from(format!("{w}.{name}"))).filter(|n| self.constants.contains_key(n));
                match own {
                    Some(own) => Some(self.known(&own, i.span)?),
                    None => match (self.constant_named(name, i.span)?, name) {
                        (None, "Infinity") => Some(Number::F64(f64::INFINITY)),
                        (None, "NaN") => Some(Number::F64(f64::NAN)),
                        (n, _) => n,
                    },
                }
            }
            Expression::UnaryExpression(u) => {
                let v = self.folded(&u.argument, want, within)?;
                match (u.operator, v) {
                    (UnaryOperator::UnaryNegation, v) => v.negated(),
                    (UnaryOperator::BitwiseNot, v) => v.inverted(),
                    (UnaryOperator::LogicalNot, Number::Bool(b)) => Some(Number::Bool(!b)),
                    _ => None,
                }
            }
            Expression::ConditionalExpression(c) => match self.folded(&c.test, None, within)? {
                Number::Bool(b) => {
                    // both sides are read: a wrong one is not hidden by the other
                    let (yes, no) = (self.folded(&c.consequent, want, within)?, self.folded(&c.alternate, want, within)?);
                    yes.ty().is_same(&no.ty()).then_some(if b { yes } else { no })
                }
                _ => None,
            },
            Expression::LogicalExpression(l) => match (self.folded(&l.left, None, within)?, self.folded(&l.right, None, within)?, l.operator) {
                (Number::Bool(a), Number::Bool(b), LogicalOperator::Or) => Some(Number::Bool(a || b)),
                (Number::Bool(a), Number::Bool(b), LogicalOperator::And) => Some(Number::Bool(a && b)),
                _ => None,
            },
            Expression::BinaryExpression(b) => {
                let want = want.filter(|t| t.is_number() && !op_compares(b.operator));
                let (l, r) = if is_literal(&b.left) && !is_literal(&b.right) {
                    let r = self.folded(&b.right, want, within)?;
                    (self.folded(&b.left, Some(&r.ty()), within)?, r)
                } else {
                    let l = self.folded(&b.left, want, within)?;
                    (l, self.folded(&b.right, Some(&l.ty()), within)?)
                };
                combined(b.operator, l, r)
            }
            Expression::StaticMemberExpression(_) if self.build_number(e)?.is_some() => self.build_number(e)?,
            Expression::CallExpression(c) if self.type_predicate(c)?.is_some() => self.type_predicate(c)?,
            Expression::CallExpression(c) => match (&c.callee, c.arguments.as_slice()) {
                (Expression::Identifier(f), [x]) if self.unique(f.name.as_str(), f.span).is_none() => match Type::number_named(f.name.as_str()) {
                    Some(to) => {
                        let x = self.argument(x)?;
                        let wide = (is_literal(x) && self.is_beyond_i32(x)).then_some(if to.is_whole() { Type::I64 } else { Type::F64 });
                        self.folded(x, wide.as_ref(), within)?.converted(&to)
                    }
                    None => None,
                },
                _ => None,
            },
            _ => match member(e) {
                Some(m) => self.constant_member(m.object, m.name, m.span)?,
                None => None,
            },
        };
        number.map_or_else(|| self.not_known(e), Ok)
    }

    fn not_known<T>(&self, e: &'a Expression<'a>) -> Res<T> {
        if QUIET.get() { Err(String::new()) } else { self.fail(e.span(), NOT_KNOWN) }
    }

    fn written_out(&mut self, e: &'a Expression<'a>, want: Option<&Type>) -> Res<Number> {
        let v = self.expr(e, want)?;
        let written = v.code.split_once(".const ").and_then(|(_, rest)| rest.strip_suffix(')')).expect("a number written out");
        let (negative, digits) = written.strip_prefix('-').map_or((false, written), |d| (true, d));
        let whole = || {
            let n = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")).map_or_else(|| digits.parse(), |hex| i128::from_str_radix(hex, 16));
            n.map(|n| if negative { -n } else { n })
        };
        let float = || whole().map_or_else(|_| written.parse::<f64>().ok(), |n| Some(if n == 0 && negative { -0.0 } else { n as f64 }));
        let number = match v.ty {
            Type::I32 => whole().ok().map(|n| Number::I32(n as i32)),
            Type::I64 => whole().ok().map(|n| Number::I64(n as i64)),
            Type::F32 => written.parse().ok().or_else(|| float().map(|v| v as f32)).map(Number::F32),
            _ => float().map(Number::F64),
        };
        number.map_or_else(|| self.not_known(e), Ok)
    }
}

fn op_compares(op: BinaryOperator) -> bool {
    op.is_equality() || op.is_compare()
}

//! What a module has besides functions and classes, and two kinds of call (docs/module.md):
//!
//! - several results: `function f(): [i32, f64]`, `return [a, b]`, `const [a, b] = f()`. The results of the Wasm function, no object.
//! - `return tailcall(f(x))`: `return_call`, `return_call_ref`, `return_call_indirect`. Without the word only where a function returns
//!   what it gives itself: `return f(n - 1)` in f.
//! - globals of a declared module (`export let n: i32;` there), and `Exported<T>` on a variable, a table, a tag or a memory of ours.
//! - tables: `const t: Table<(x: i32) => i32> = [f, g]`, `t[i](x)` is `call_indirect`; `ElemSegment<F>`; `table_get` ..
//! - tags: `const Oops = new Tag<[i32, f64]>()`, `throw Oops.with(1, 2.5)`, `catch (e) { const [a, b] = Oops.caught(e); .. }`.
//! - a memory of the module's own: `const heap = new Memory(1, 4)`; a function that runs at the start: `function boot(): Start`.
//! - active data: `const T: DataSegment<f32> = data_at(memory, 1024, [..])`.
//! - a global that starts as arithmetic of imported constants: a constant expression (extended const), no code.
//!
//! A module that has none of these is written as before: every line here is added for a thing that a source names.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Frame, Global, Value};
use crate::constants::Number;
use crate::fx::{HashMap, HashSet};
use crate::outside::From;
use crate::source::Res;
use crate::syntax::{member, strip};
use crate::types::{Elem, Type};

const EXCEPTIONS: &[&str] = &["exceptions", "exceptionsLegacy"];
/// The module that a memory of our own is "imported" from until the lines are written: no module of the outside has this name.
pub const OWN: &str = "$wts.own";
const PAGE: u64 = 65536;
const HOW_TABLE: &str = "a table: const t: Table<(x: i32) => i32> = [f, g]; (also Table<F, initial, maximum>, Table<externref, 4> = [], Table<P | null, 4> = [])";
const HOW_TAG: &str = "a tag: const Oops = new Tag<[i32, f64]>(); what it carries are numbers, bool and references";
const HOW_TUPLE: &str = "several values are the result of a function, taken apart where it is called: function f(): [i32, f64], const [a, b] = f(). They are not kept: no variable, field, array or parameter is one";
const HOW_TAIL: &str = "tailcall(f(x)) stands after return, around one call of a function, a method or a function value: return tailcall(f(x))";
pub const HOW_EXN: &str = "e as exnref: e is what a catch by tags names, in one of its arms or in its else; or it is the first statement of a catch, which then catches everything: catch (e) { const x = e as exnref; .. }. A catch of objects alone has the object, no exnref";
const HOW_ACTIVE: &str = "active data: const T: DataSegment<f32> = data_at(memory, 1024, [0.5, 1.5]); the address is a constant";

struct Table<'a> {
    name: Rc<str>,
    elem: Type,
    initial: u32,
    max: Option<u32>,
    init: Option<&'a ArrayExpression<'a>>,
    from: Option<From<'a>>,
    export: Option<String>,
}

struct Tag<'a> {
    name: Rc<str>,
    params: Vec<Type>,
    from: Option<From<'a>>,
    export: Option<String>,
}

/// What the arm of a catch by tags may do with what the catch names.
#[derive(Clone)]
pub struct Caught<'a> {
    name: &'a str,
    /// The function of the arm: a closure in it is another.
    depth: usize,
    /// `rethrow` of the legacy form; none where that cannot stand.
    legacy: Option<String>,
    /// The local that has the exnref, from the first use on.
    held: Option<String>,
}

struct Active<'a> {
    elem: Rc<Elem>,
    call: &'a CallExpression<'a>,
}

#[derive(Default)]
pub struct Module<'a> {
    /// The type that is read next may be a tuple: the result of a function, or what a tag carries.
    pub tuple_ok: bool,
    /// For each class the first by name of those that are the same Wasm type (groups.rs).
    pub same: Option<Rc<[usize]>>,
    /// Globals of declared modules that have no binary.
    pub imported: HashMap<Rc<str>, From<'a>>,
    imported_order: Vec<Rc<str>>,
    /// Globals of ours with `Exported<..>`: the name in the module, the name of the export.
    exported: Vec<(Rc<str>, String)>,
    exports: HashSet<String>,
    tables: Vec<Table<'a>>,
    table_ids: HashMap<Rc<str>, usize>,
    elems: Vec<(Rc<str>, Type, &'a ArrayExpression<'a>)>,
    tags: Vec<Tag<'a>>,
    tag_ids: HashMap<Rc<str>, usize>,
    /// The catches by tags whose arms are being written.
    pub caught: Vec<Caught<'a>>,
    /// The memories of our own by name: pages at first, at most, the export.
    own: Vec<(Rc<str>, u64, Option<u64>, Option<String>)>,
    active: Vec<Active<'a>>,
}

/// `Name<A, B>`: the name and what is in the brackets.
fn generic<'a>(t: &'a TSType<'a>) -> Option<(&'a str, &'a [TSType<'a>], Span)> {
    let TSType::TSTypeReference(r) = t else { return None };
    let TSTypeName::IdentifierReference(name) = &r.type_name else { return None };
    Some((name.name.as_str(), r.type_arguments.as_ref().map_or(&[][..], |a| a.params.as_slice()), r.span))
}

/// A type that names no other type of the module: it stands outside the recursion group, and is the same type in every module
/// that writes it (`(func (param i32) (result i32))`, `(array (mut f32))`).
pub fn stands_alone(text: &str) -> bool {
    !text.contains('$')
}

/// A bare function type that is the same in every module: numbers and references of the host in it, no class.
pub fn crossing_bare(t: &Type) -> bool {
    let plain = |t: &Type| t.is_number() || matches!(t, Type::Bool | Type::Extern | Type::Str | Type::Thrown | Type::I31 | Type::Void | Type::V128);
    matches!(t, Type::Bare(s) if s.outer.is_none() && s.params.iter().chain(std::iter::once(&s.ret)).all(plain))
}

/// An array of numbers, which is the same type in every module, or an array or function type of another module's binary.
pub fn crossing_type(t: &Type) -> bool {
    match t {
        Type::Array(e) => e.outer.is_some() || e.ty.is_number(),
        Type::Bare(s) => s.outer.is_some(),
        _ => false,
    }
}

/// Whether [code] is one instruction in parentheses and nothing after it.
fn is_one(code: &str) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for (i, c) in code.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth = depth.saturating_sub(1);
                if depth == 0 && i + 1 != code.len() {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0 && code.starts_with('(')
}

impl<'a> Compiler<'a> {
    /// Whether [name] is the compiler's here: no declaration of the file or of what it imports has the name.
    fn ours(&self, name: &str, at: Span) -> bool {
        self.unique(name, at).is_none()
    }

    fn of_module(&self, t: &'a TSType<'a>) -> Option<(&'a str, &'a [TSType<'a>])> {
        generic(self.through(t)).filter(|(name, _, at)| matches!(*name, "Table" | "ElemSegment" | "Tag" | "Exported") && self.ours(name, *at)).map(|(name, args, _)| (name, args))
    }

    /// `new Tag<..>()`, `new Memory(..)`, `data_at(..)`: what a const at the top starts as.
    fn made(&self, init: Option<&'a Expression<'a>>) -> Option<&'a str> {
        let (callee, names): (_, &[&str]) = match init.map(strip)? {
            Expression::NewExpression(n) => (&n.callee, &["Tag", "Memory", "SharedMemory", "Memory64", "SharedMemory64"]),
            Expression::CallExpression(c) => (&c.callee, &["data_at"]),
            _ => return None,
        };
        let Expression::Identifier(i) = callee else { return None };
        names.iter().copied().find(|n| *n == i.name.as_str() && self.ours(n, i.span))
    }

    /// A const at the top that is no number and no variable of the usual kind (constants.rs leaves it alone).
    pub fn is_module_thing(&self, d: &'a VariableDeclarator<'a>) -> bool {
        d.type_annotation.as_ref().is_some_and(|a| self.of_module(&a.type_annotation).is_some()) || self.made(d.init.as_ref()).is_some()
    }

    // ---- several results

    /// `[i32, f64]`, where it may stand.
    pub fn tuple_type(&mut self, t: &'a TSTupleType<'a>) -> Res<Type> {
        if !std::mem::take(&mut self.module.tuple_ok) {
            return self.fail(t.span, HOW_TUPLE);
        }
        let mut types = Vec::new();
        for e in &t.element_types {
            let Some(of) = e.as_ts_type() else { return self.fail(e.span(), "each value of a tuple is a type: [i32, f64]") };
            let ty = self.type_of(of)?;
            if !(ty.is_number() || ty.is_reference() || matches!(ty, Type::Bool | Type::V128)) {
                return self.fail(e.span(), "a value of a tuple is a number, a bool or a reference");
            }
            types.push(ty);
        }
        Ok(Type::Tuple(types.into()))
    }

    /// What a function gives: a type, several (`[i32, f64]`), or `Start` (nothing; the function runs when the module starts).
    pub fn result_type(&mut self, annotation: Option<&'a TSTypeAnnotation<'a>>, at: Span) -> Res<Type> {
        if let Some(a) = annotation {
            if self.is_start(a) {
                return Ok(Type::Void);
            }
            return self.ret_of(&a.type_annotation);
        }
        self.type_at(annotation, at)
    }

    /// What a function type or an arrow function says it gives.
    pub fn ret_of(&mut self, t: &'a TSType<'a>) -> Res<Type> {
        let TSType::TSTupleType(tuple) = self.through(t) else { return self.type_of(t) };
        self.module.tuple_ok = true;
        match self.tuple_type(tuple)? {
            Type::Tuple(types) if types.len() < 2 => self.fail(tuple.span, "a tuple of results has two values or more: one value is its type alone"),
            ty => Ok(ty),
        }
    }

    /// `[a, b] = f(x);`: to places that are there already.
    pub fn assign_values(&mut self, a: &'a AssignmentExpression<'a>) -> Res<String> {
        const HOW: &str = "[a, b] = f(x): the results of one call go to places that take a value (a variable, a field, a place of an array)";
        let (AssignmentTarget::ArrayAssignmentTarget(to), Expression::CallExpression(_) | Expression::AwaitExpression(_), AssignmentOperator::Assign) = (&a.left, strip(&a.right), a.operator) else { return self.fail(a.span, HOW) };
        let v = self.expr(&a.right, None)?;
        let Type::Tuple(types) = &v.ty else { return self.fail(a.right.span(), "the function that is called here gives one value: [a, b] is for one that gives several ([i32, f64])") };
        if to.rest.is_some() || to.elements.len() != types.len() {
            return self.fail(to.span, format!("{} values come here: a place for each (one left empty drops a value)", types.len()));
        }
        let temps: Vec<_> = types.iter().map(|t| self.temp(t)).collect();
        let mut code = v.code;
        for t in temps.iter().rev() {
            code += &cat!(" (local.set $", t, ")");
        }
        for ((e, ty), t) in to.elements.iter().zip(types.iter()).zip(&temps) {
            if matches!(e, ArrayAssignmentTargetElement::Elision(_)) {
                continue;
            }
            let Some(place) = e.as_assignment_target_maybe_default().and_then(|t| t.as_assignment_target()).and_then(|t| t.as_simple_assignment_target()) else { return self.fail(e.span(), HOW) };
            code.push(' ');
            code += &self.store_to(place, e.span(), Value { code: cat!("(local.get $", t, ")"), ty: ty.clone() })?;
        }
        Ok(code)
    }

    fn is_start(&self, a: &TSTypeAnnotation<'a>) -> bool {
        let at = a.type_annotation.span();
        self.src.text_of(at) == "Start" && self.ours("Start", at)
    }

    /// The values on the stack, the last on top, go into the names of [p].
    fn take_values(&mut self, p: &'a ArrayPattern<'a>, types: &[Type], constant: bool) -> Res<String> {
        if p.rest.is_some() || p.elements.len() != types.len() {
            return self.fail(p.span, format!("{} values come here: a name for each (a place left empty drops one)", types.len()));
        }
        let (mut sets, mut after) = (Vec::new(), Vec::new());
        for (e, ty) in p.elements.iter().zip(types) {
            match e {
                ArrayPatternElement::Elision(_) => sets.push("(drop)".to_string()),
                ArrayPatternElement::BindingIdentifier(i) => {
                    let l = self.declare(i.name.as_str(), ty.clone(), constant, i.span)?;
                    if l.cell {
                        let t = self.temp(ty);
                        sets.push(cat!("(local.set $", t, ")"));
                        after.push(self.start_local(&l, Some(&cat!("(local.get $", t, ")"))));
                    } else {
                        sets.push(cat!("(local.set $", l.wat, ")"));
                    }
                }
other => return self.fail(other.span(), "one name for each value"),
            }
        }
        sets.reverse();
        sets.extend(after);
        Ok(sets.join(" "))
    }

    /// `const [a, b] = f(x);`
    pub fn destructure(&mut self, p: &'a ArrayPattern<'a>, d: &'a VariableDeclarator<'a>, constant: bool) -> Res<String> {
        let Some(init @ (Expression::CallExpression(_) | Expression::AwaitExpression(_))) = d.init.as_ref().map(strip) else {
            return self.fail(d.span, "[a, b] takes the results of a call apart: const [a, b] = f(x)");
        };
        let v = self.expr(init, None)?;
        let Type::Tuple(types) = &v.ty else { return self.fail(init.span(), "the function that is called here gives one value: [a, b] is for one that gives several ([i32, f64])") };
        let sets = self.take_values(p, types, constant)?;
        Ok(cat!(v.code, " ", sets))
    }

    /// `return [a, b]`, `return f(x)` of several values, and `return tailcall(f(x))`. None: a return as before.
    pub fn module_return(&mut self, r: &'a ReturnStatement<'a>) -> Res<Option<String>> {
        let ret = self.frame().ret.clone().unwrap_or(Type::Void);
        let argument = r.argument.as_ref().map(strip);
        if let Some(Expression::CallExpression(c)) = argument
            && let Expression::Identifier(i) = &c.callee
            && i.name == "tailcall"
            && self.ours("tailcall", i.span)
        {
            return self.tail_call(c, &ret).map(Some);
        }
        let Type::Tuple(types) = &ret else { return Ok(None) };
        let Some(e) = argument else { return self.fail(r.span, "the function gives several values: return [a, b]") };
        if !self.frame().finals.is_empty() {
            // the values first, then every finally on the way out, then the return: as one value is returned from there
            let codes = match e {
                Expression::ArrayExpression(a) if a.elements.len() == types.len() => {
                    let mut codes = Vec::new();
                    for (x, ty) in a.elements.iter().zip(types.iter()) {
                        let Some(x) = x.as_expression() else { return self.fail(x.span(), "a value stands at each place") };
                        codes.push(self.operand(x, ty)?);
                    }
                    codes
                }
                Expression::ArrayExpression(a) => return self.fail(a.span, format!("{} values are returned here: the function gives {}", a.elements.len(), types.len())),
                _ => {
                    let v = self.expr(e, Some(&ret))?;
                    self.check_returned(r.span, &ret, &v.ty)?;
                    vec![v.code]
                }
            };
            let temps: Vec<_> = types.iter().map(|t| self.temp(t)).collect();
            let sets: String = if codes.len() == temps.len() {
                codes.iter().zip(&temps).map(|(c, t)| cat!("(local.set $", t, " ", c, ") ")).collect()
            } else {
                cat!(codes[0], " ", temps.iter().rev().map(|t| format!("(local.set ${t})")).collect::<Vec<_>>().join(" "), " ")
            };
            let gets: Vec<_> = temps.iter().map(|t| cat!("(local.get $", t, ")")).collect();
            return Ok(Some(cat!(sets, self.finals_outside(0)?, "(return ", gets.join(" "), ")")));
        }
        let Expression::ArrayExpression(a) = e else {
            let v = self.expr(e, Some(&ret))?;
            self.check_returned(r.span, &ret, &v.ty)?;
            return Ok(Some(cat!("(return ", v.code, ")")));
        };
        if a.elements.len() != types.len() {
            return self.fail(a.span, format!("{} values are returned here: the function gives {}", a.elements.len(), types.len()));
        }
        let mut codes = Vec::new();
        for (x, ty) in a.elements.iter().zip(types.iter()) {
            let Some(x) = x.as_expression() else { return self.fail(x.span(), "a value stands at each place") };
            codes.push(self.operand(x, ty)?);
        }
        Ok(Some(cat!("(return ", codes.join(" "), ")")))
    }

    fn tail_call(&mut self, c: &'a CallExpression<'a>, ret: &Type) -> Res<String> {
        let [Some(Expression::CallExpression(inner))] = [c.arguments.first().and_then(|a| a.as_expression()).map(strip)] else { return self.fail(c.span, HOW_TAIL) };
        if c.arguments.len() != 1 {
            return self.fail(c.span, HOW_TAIL);
        }
        if !self.frame().finals.is_empty() {
            return self.fail(c.span, "tailcall leaves the function at once: not inside try .. finally, whose finally would not run");
        }
        let v = self.call(inner)?;
        let same = match (ret, &v.ty) {
            (Type::Void, Type::Void | Type::Never) => true,
            (Type::Void, _) | (_, Type::Void) => false,
            (a, b) => self.fits(a, b) && self.types.wasm(a) == self.types.wasm(b),
        };
        if !same {
            let (theirs, mine) = (self.types.show(&v.ty), self.types.show(ret));
            return self.fail(inner.span, format!("tailcall: what is called gives {theirs} and this function gives {mine}: a tail call gives the very type of the function it leaves"));
        }
        let code = [("(call_ref ", "(return_call_ref "), ("(call_indirect ", "(return_call_indirect "), ("(call ", "(return_call ")]
            .iter()
            .find_map(|(from, to)| v.code.strip_prefix(from).map(|rest| cat!(to, rest)))
            .filter(|_| is_one(&v.code));
        match code {
            Some(code) => Ok(code),
            None => self.fail(inner.span, format!("this is no call of Wasm (it is written in place, or something is done with what it gives). {HOW_TAIL}")),
        }
    }

    /// The calls that are the last thing the function does: directly after `return`, or at an end of a `? :` there. Not inside a `try`, whose
    /// `catch` would not see what the callee throws and whose `finally` would not run.
    pub fn note_last(&mut self, r: &'a ReturnStatement<'a>) {
        fn go<'a>(e: &'a Expression<'a>, last: &mut HashSet<u32>) {
            match strip(e) {
                Expression::CallExpression(c) => {
                    last.insert(c.span.start);
                }
                Expression::ConditionalExpression(c) => {
                    go(&c.consequent, last);
                    go(&c.alternate, last);
                }
                _ => {}
            }
        }
        if let Some(e) = &r.argument
            && self.frame().tries == 0
        {
            go(e, &mut self.frame().last);
        }
    }

    /// [v], the call [c]: with `return_call` where the function returns what it gives itself. Its result is of the very type then, and what
    /// is lost of the stack are lines of the same function.
    pub fn call_of_itself(&mut self, c: &'a CallExpression<'a>, v: Value) -> Value {
        // at the top there is no function
        let Some(frame) = self.frames.last() else { return v };
        if frame.me.is_empty() || !frame.last.contains(&c.span.start) {
            return v;
        }
        match v.code.strip_prefix(&cat!("(call ", frame.me, " ")) {
            Some(rest) if is_one(&v.code) => Value { code: cat!("(return_call ", frame.me, " ", rest), ty: v.ty },
            _ => v,
        }
    }

    /// [e] as a value of [ty].
    fn operand(&mut self, e: &'a Expression<'a>, ty: &Type) -> Res<String> {
        let v = self.expr(e, Some(ty))?;
        self.check_fits(e.span(), ty, &v.ty)?;
        Ok(v.code)
    }

    // ---- what is declared

    fn export_name(&mut self, d: &'a VariableDeclarator<'a>) -> Res<String> {
        let name = self.src.text_of(d.id.span()).to_string();
        if !self.module.exports.insert(name.clone()) {
            return self.fail(d.span, format!("the module has an export {name} already"));
        }
        Ok(name)
    }

    fn type_number(&mut self, t: &'a TSType<'a>) -> Res<u32> {
        match t {
            TSType::TSLiteralType(l) => match &l.literal {
                TSLiteral::NumericLiteral(n) if n.value >= 0.0 && n.value.fract() == 0.0 && n.value <= f64::from(u32::MAX) => Ok(n.value as u32),
                _ => self.fail(t.span(), "a size is a whole number written out: Table<F, 8, 16>"),
            },
            _ => self.fail(t.span(), "a size is a whole number written out: Table<F, 8, 16>"),
        }
    }

    fn table_elem(&mut self, of: &'a TSType<'a>) -> Res<Type> {
        let elem = self.type_of(of)?;
        match elem.sure() {
            Type::Bare(s) if s.outer.is_some() => self.fail(of.span(), "a table of a function type of another module's binary is not there yet"),
            t if t.is_reference() => Ok(elem),
            _ => self.fail(of.span(), "a table holds references: functions ((x: i32) => i32), objects (P | null), arrays, strings, externref, unknown (anyref)"),
        }
    }

    fn new_table(&mut self, name: Rc<str>, args: &'a [TSType<'a>], init: Option<&'a ArrayExpression<'a>>, from: Option<From<'a>>, export: Option<String>, at: Span) -> Res<()> {
        let [of, sizes @ ..] = args else { return self.fail(at, HOW_TABLE) };
        if sizes.len() > 2 {
            return self.fail(at, HOW_TABLE);
        }
        let elem = self.table_elem(of)?;
        let function = matches!(elem.sure(), Type::Bare(_));
        if (from.is_some() || export.is_some()) && !function && !self.crosses(elem.sure()) && !crossing_type(elem.sure()) {
            return self.fail(of.span(), "a table that another module has too holds functions, strings, externref, unknown, i31 or arrays of numbers: a class is a type of one module");
        }
        let written = init.map_or(0, |a| a.elements.len() as u32);
        let initial = match sizes.first() {
            Some(t) => self.type_number(t)?,
            None => written,
        };
        let max = match sizes.get(1) {
            Some(t) => Some(self.type_number(t)?),
            None => None,
        };
        if initial < written || max.is_some_and(|m| m < initial) {
            return self.fail(at, format!("the table starts with {initial} places: {written} are written out, and the most is not less"));
        }
        if !function && written > 0 {
            return self.fail(at, "only a table of functions is written out: another starts empty (null at every place), = []");
        }
        self.module.table_ids.insert(name.clone(), self.module.tables.len());
        self.module.tables.push(Table { name, elem, initial, max, init, from, export });
        Ok(())
    }

    fn tag_params(&mut self, t: &'a TSType<'a>) -> Res<Vec<Type>> {
        self.module.tuple_ok = true;
        let ty = self.type_of(t);
        self.module.tuple_ok = false;
        match ty? {
            Type::Tuple(types) => Ok(types.to_vec()),
            _ => self.fail(t.span(), HOW_TAG),
        }
    }

    fn new_tag(&mut self, name: Rc<str>, params: Vec<Type>, from: Option<From<'a>>, export: Option<String>) {
        self.module.tag_ids.insert(name.clone(), self.module.tags.len());
        self.module.tags.push(Tag { name, params, from, export });
    }

    /// A variable at the top that is a table, a segment of elements, a tag, a memory, active data, or has `Exported<..>`.
    /// Ok(false): a variable as before.
    pub fn module_global(&mut self, list: &'a VariableDeclaration<'a>, d: &'a VariableDeclarator<'a>, name: &Rc<str>) -> Res<bool> {
        if !self.is_module_thing(d) {
            return Ok(false);
        }
        let constant = list.kind == VariableDeclarationKind::Const;
        let (mut ty, mut exported) = (d.type_annotation.as_ref().map(|a| &a.type_annotation), false);
        if let Some(("Exported", args)) = ty.and_then(|t| self.of_module(t)) {
            let [inner] = args else { return self.fail(d.span, "Exported<T>: T is the type of the variable") };
            (ty, exported) = (Some(inner), true);
        }
        let export = if exported { Some(self.export_name(d)?) } else { None };
        let init = d.init.as_ref().map(strip);
        let of = ty.and_then(|t| self.of_module(t));
        match (self.made(d.init.as_ref()), init) {
            (Some("Tag"), Some(Expression::NewExpression(n))) => {
                let said = match (of, n.type_arguments.as_ref().map(|t| t.params.as_slice())) {
                    (Some(("Tag", [t])), _) | (None, Some([t])) => t,
                    _ => return self.fail(d.span, HOW_TAG),
                };
                if !constant || !n.arguments.is_empty() {
                    return self.fail(d.span, HOW_TAG);
                }
                let params = self.tag_params(said)?;
                self.new_tag(name.clone(), params, None, export);
                return Ok(true);
            }
            (Some(made @ ("Memory" | "SharedMemory" | "Memory64" | "SharedMemory64")), Some(Expression::NewExpression(n))) => {
                let (shared, wide) = crate::outside::memory_kind(made).expect("one of the four");
                const HOW: &str = "a memory of the module's own: const heap = new Memory(1, 4); pages of 64 KiB at first, and at most (may be left out)";
                if !constant || n.arguments.is_empty() || n.arguments.len() > 2 || ty.is_some_and(|t| self.src.text_of(t.span()) != made) {
                    return self.fail(d.span, HOW);
                }
                self.memory_features(shared, wide, d.span)?;
                if shared && n.arguments.len() != 2 {
                    return self.fail(d.span, format!("a shared memory says how many pages it has at most: new {made}(1, 4)"));
                }
                let (of, most) = if wide { (Type::I64, crate::outside::MOST[1]) } else { (Type::I32, crate::outside::MOST[0]) };
                let mut pages = Vec::new();
                for a in &n.arguments {
                    let a = self.argument(a)?;
                    let n = match self.constant(a, Some(&of)) {
                        Ok(Number::I32(n)) => u64::try_from(n).ok(),
                        Ok(Number::I64(n)) => u64::try_from(n).ok(),
                        _ => None,
                    };
                    match n.filter(|&n| n <= most) {
                        Some(n) => pages.push(n),
                        None => return self.fail(a.span(), HOW),
                    }
                }
                if pages.get(1).is_some_and(|&most| most < pages[0]) {
                    return self.fail(d.span, HOW);
                }
                if !self.memories.is_empty() {
                    self.needs_feature(&["multiMemory"], "a second memory", d.span)?;
                }
                let field = self.arena.alloc_str(name);
                self.memories.push(crate::outside::Memory::new(name.clone(), From { module: OWN, name: field }, shared, wide));
                self.module.own.push((name.clone(), pages[0], pages.get(1).copied(), export));
                return Ok(true);
            }
            (Some("data_at"), Some(Expression::CallExpression(call))) => {
                let Some(elem) = self.segment_type(d.type_annotation.as_deref())? else { return self.fail(d.span, HOW_ACTIVE) };
                if !constant || call.arguments.len() != 3 {
                    return self.fail(d.span, HOW_ACTIVE);
                }
                self.module.active.push(Active { elem, call });
                return Ok(true);
            }
            _ => {}
        }
        match (of, init) {
            (Some(("Table", args)), Some(Expression::ArrayExpression(a))) if constant => self.new_table(name.clone(), args, Some(a), None, export, d.span)?,
            (Some(("Table", _)), _) => return self.fail(d.span, HOW_TABLE),
            (Some(("ElemSegment", [of])), Some(Expression::ArrayExpression(a))) if constant && !exported => {
                let elem = self.table_elem(of)?;
                if !matches!(elem.sure(), Type::Bare(_)) {
                    return self.fail(d.span, "a segment of elements holds functions: const S: ElemSegment<(x: i32) => i32> = [f, g]");
                }
                self.module.elems.push((name.clone(), elem, a));
            }
            (Some(("ElemSegment", _)), _) => return self.fail(d.span, "a segment of elements: const S: ElemSegment<(x: i32) => i32> = [f, g]"),
            (Some(("Tag", _)), _) => return self.fail(d.span, HOW_TAG),
            (_, _) if exported => {
                let Some(t) = ty else { return self.fail(d.span, "a type is needed here") };
                let ty = self.type_of(t)?;
                if !self.crosses(&ty) {
                    return self.fail(d.span, "a variable that the module exports is a number, a bool, a string, an externref, unknown or an i31");
                }
                self.global_ids.insert(name.clone(), self.globals.len());
                self.globals.push(Global { name: name.clone(), ty, init: d.init.as_ref(), span: d.span, constant });
                self.module.exported.push((name.clone(), export.unwrap_or_default()));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A global of this type is the same type in every module: no struct of ours is in it.
    fn crosses(&self, ty: &Type) -> bool {
        ty.is_number() || matches!(ty, Type::Bool | Type::Extern | Type::Str | Type::Thrown | Type::I31 | Type::V128)
    }

    /// `declare const t: Table<..>`, `declare const Oops: Tag<..>`, `declare let n: i32` of a declared module (without a binary: one
    /// with a binary has its globals read from it, foreign.rs). Ok(false): none of these.
    pub fn outside_thing(&mut self, list: &'a VariableDeclaration<'a>, at: Span) -> Res<bool> {
        let [d] = list.declarations.as_slice() else { return Ok(false) };
        let file = &self.files[self.src.file_at(at)];
        let Some((module, field)) = (0..=8).find_map(|back| file.outside.get(&at.start.wrapping_sub(back)).copied()) else { return Ok(false) };
        let (Some(a), Some(id)) = (&d.type_annotation, d.id.get_binding_identifier()) else { return Ok(false) };
        let t = &a.type_annotation;
        let from = From { module, name: field };
        let Some(name) = self.unique(id.name.as_str(), id.span) else { return Ok(false) };
        match self.of_module(t) {
            Some(("Table", args)) => {
                if !self.module.table_ids.contains_key(&name) {
                    self.new_table(name, args, None, Some(from), None, d.span)?;
                }
                return Ok(true);
            }
            Some(("Tag", [said])) => {
                if !self.module.tag_ids.contains_key(&name) {
                    let params = self.tag_params(said)?;
                    self.new_tag(name, params, Some(from), None);
                }
                return Ok(true);
            }
            Some(_) => return self.fail(d.span, "of a declared module: a function, a memory, a table (Table<F>), a tag (Tag<[i32]>), a variable of a number or a reference"),
            None => {}
        }
        if crate::outside::memory_said(self.src.text_of(t.span())).is_some() || self.foreign.binary(module).is_some() {
            return Ok(false);
        }
        let ty = self.type_of(t)?;
        if !self.crosses(&ty) {
            return self.fail(d.span, "a variable of another module is a number, a bool, a string, an externref, unknown or an i31 (a class: with the module's binary, --wasm)");
        }
        if self.module.imported.insert(name.clone(), from).is_none() {
            self.module.imported_order.push(name.clone());
            self.global_ids.insert(name.clone(), self.globals.len());
            self.globals.push(Global { name, ty, init: None, span: d.span, constant: list.kind == VariableDeclarationKind::Const });
        }
        Ok(true)
    }

    // ---- constant expressions

    /// [e] as a constant expression of Wasm: numbers, imported constants of the same type, and + - * of them. [global]: one is in it.
    fn const_code(&mut self, e: &'a Expression<'a>, ty: &Type, global: &mut bool) -> Option<String> {
        let e = strip(e);
        if let Ok(n) = self.constant(e, Some(ty)) {
            let v = n.value();
            return v.ty.is_same(ty).then_some(v.code);
        }
        match e {
            Expression::Identifier(i) => {
                let name = self.unique(i.name.as_str(), i.span)?;
                let g = &self.globals[*self.global_ids.get(&name)?];
                (self.module.imported.contains_key(&name) && g.constant && g.ty.is_same(ty)).then(|| {
                    *global = true;
                    cat!("(global.get $", name, ")")
                })
            }
            Expression::BinaryExpression(b) => {
                let op = match b.operator {
                    BinaryOperator::Addition => "add",
                    BinaryOperator::Subtraction => "sub",
                    BinaryOperator::Multiplication => "mul",
                    _ => return None,
                };
                let (left, right) = (self.const_code(&b.left, ty, global)?, self.const_code(&b.right, ty, global)?);
                Some(cat!("(", ty.kind(), ".", op, " ", left, " ", right, ")"))
            }
            _ => None,
        }
    }

    /// The line of a global that this file writes; `Some("")`: no line (it is imported). None: as before.
    pub fn module_global_line(&mut self, g: &Global<'a>) -> Res<Option<String>> {
        if self.module.imported.contains_key(&g.name) {
            return Ok(Some(String::new()));
        }
        let (Some(init), Type::I32 | Type::I64) = (g.init, &g.ty) else { return Ok(None) };
        if self.module.imported.is_empty() {
            return Ok(None);
        }
        let mut global = false;
        let Some(code) = self.const_code(init, &g.ty, &mut global).filter(|_| global) else { return Ok(None) };
        let ty = self.types.wasm(&g.ty);
        Ok(Some(if g.constant { cat!("(global $", g.name, " ", ty, " ", code, ")") } else { cat!("(global $", g.name, " (mut ", ty, ") ", code, ")") }))
    }

    // ---- calls

    fn table_named(&self, e: &'a Expression<'a>) -> Option<usize> {
        let Expression::Identifier(i) = strip(e) else { return None };
        self.module.table_ids.get(&self.unique(i.name.as_str(), i.span)?).copied()
    }

    fn tag_named(&self, e: &'a Expression<'a>) -> Option<usize> {
        let Expression::Identifier(i) = strip(e) else { return None };
        self.module.tag_ids.get(&self.unique(i.name.as_str(), i.span)?).copied()
    }

    /// `t[i](x)`: call_indirect. None: another call.
    pub fn table_call(&mut self, e: &'a CallExpression<'a>) -> Res<Option<Value>> {
        match &e.callee {
            Expression::ComputedMemberExpression(m) => {
                let Some(t) = self.table_named(&m.object) else { return Ok(None) };
                let (name, elem) = (self.module.tables[t].name.clone(), self.module.tables[t].elem.clone());
                let Type::Bare(signature) = elem.sure() else { return self.fail(e.span, format!("{name} holds no functions: what is called through a table is a function of its type")) };
                let ty = self.types.bare_type(signature);
                let args = self.arg_list(e.span, signature.params.iter(), &e.arguments)?;
                let index = self.operand(&m.expression, &Type::I32)?;
                Ok(Some(Value { code: cat!("(call_indirect $", name, " (type ", ty, ") ", args.join(" "), " ", index, ")"), ty: signature.ret.clone() }))
            }
            Expression::StaticMemberExpression(m) if self.tag_named(&m.object).is_some() => match m.property.name.as_str() {
                "with" => self.fail(e.span, "Oops.with(..) is what is thrown: throw Oops.with(1, 2.5)"),
                "caught" => self.fail(e.span, "Oops.caught(e) is the first statement of a catch: catch (e) { const [a, b] = Oops.caught(e); .. }"),
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// `table_get` .. `table_init`, `elem_drop`, by a name alone. None: another call.
    pub fn module_call(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        match name {
            "tailcall" => return self.fail(e.span, HOW_TAIL),
            "data_at" => return self.fail(e.span, HOW_ACTIVE),
            "global_set" => return self.global_set(e).map(Some),
            "elem_drop" | "table_get" | "table_set" | "table_size" | "table_grow" | "table_fill" | "table_copy" | "table_init" => {}
            _ => return Ok(None),
        }
        let args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        if name == "elem_drop" {
            let [segment] = args.as_slice() else { return self.fail(e.span, "elem_drop(S): one segment of elements") };
            let at = self.elem_named(segment)?;
            return Ok(Some(Value { code: format!("(elem.drop $elem.{at})"), ty: Type::Void }));
        }
        let Some(t) = args.first().and_then(|a| self.table_named(a)) else { return self.fail(e.span, format!("{name}: the first argument names a table")) };
        let (table, elem, loose) = (cat!("$", self.module.tables[t].name), self.module.tables[t].elem.clone(), self.is_loose(t));
        let i = Type::I32;
        let needed = match name {
            "table_size" => 1,
            "table_get" => 2,
            "table_set" => 3,
            "table_fill" => 4,
            "table_copy" | "table_init" => 5,
            _ => args.len(),
        };
        if args.len() != needed {
            return self.fail(e.span, format!("{name}: {needed} arguments are needed"));
        }
        Ok(Some(match name {
            "table_size" => Value { code: cat!("(table.size ", table, ")"), ty: i },
            "table_get" => {
                let code = cat!("(table.get ", table, " ", self.operand(args[1], &i)?, ")");
                // a table of another module is of funcref there: what is read is held to be of the type that is declared
                // a place of a table starts empty, as one of an array: what is read is tested where the type says never null
                let code = if loose { cat!("(ref.cast ", self.types.wasm(&elem), " ", code, ")") } else { Self::checked(code, &elem) };
                Value { code, ty: elem }
            }
            "table_set" => {
                Value { code: cat!("(table.set ", table, " ", self.operand(args[1], &i)?, " ", self.operand(args[2], &elem)?, ")"), ty: Type::Void }
            }
            "table_grow" => {
                if args.len() != 2 && args.len() != 3 {
                    return self.fail(e.span, "table_grow(t, places, value?): the value of the new places is null where none is given");
                }
                let value = match args.get(2) {
                    Some(v) => self.operand(v, &elem)?,
                    None if loose => "(ref.null func)".to_string(),
                    None => self.types.null_of(Some(&elem)),
                };
                Value { code: cat!("(table.grow ", table, " ", value, " ", self.operand(args[1], &i)?, ")"), ty: i }
            }
            "table_fill" => {
                Value { code: cat!("(table.fill ", table, " ", self.operand(args[1], &i)?, " ", self.operand(args[2], &elem)?, " ", self.operand(args[3], &i)?, ")"), ty: Type::Void }
            }
            "table_copy" => {
                let Some(from) = self.table_named(args[2]) else { return self.fail(args[2].span(), "table_copy(to, toIndex, from, fromIndex, count): the third argument names a table") };
                if !self.module.tables[from].elem.is_same(&elem) || self.is_loose(from) != loose {
                    return self.fail(e.span, "table_copy: the two tables hold the same type");
                }
                let from = cat!("$", self.module.tables[from].name);
                Value { code: cat!("(table.copy ", table, " ", from, " ", self.operand(args[1], &i)?, " ", self.operand(args[3], &i)?, " ", self.operand(args[4], &i)?, ")"), ty: Type::Void }
            }
            _ => {
                let segment = self.elem_named(args[1])?;
                if !self.module.elems[segment].1.is_same(&elem) {
                    return self.fail(e.span, "table_init: the segment holds the type of the table");
                }
                Value { code: format!("(table.init {table} $elem.{segment} {} {} {})", self.operand(args[2], &i)?, self.operand(args[3], &i)?, self.operand(args[4], &i)?), ty: Type::Void }
            }
        }))
    }

    /// `global_set(n, v)`: a variable of another module is written (TypeScript takes no assignment to what is imported).
    fn global_set(&mut self, e: &'a CallExpression<'a>) -> Res<Value> {
        const HOW: &str = "global_set(n, value): n is a variable of another module (export let n: i32; there). One of this module is assigned to: n = value";
        let [Some(Expression::Identifier(i)), Some(value)] = [0, 1].map(|n| e.arguments.get(n).and_then(|a| a.as_expression()).map(strip)) else { return self.fail(e.span, HOW) };
        let Some(name) = self.unique(i.name.as_str(), i.span).filter(|n| self.module.imported.contains_key(n) && e.arguments.len() == 2) else { return self.fail(e.span, HOW) };
        let g = &self.globals[self.global_ids[&name]];
        if g.constant {
            return self.fail(i.span, format!("{} is a const of its module: it is not written", i.name));
        }
        let ty = g.ty.clone();
        Ok(Value { code: cat!("(global.set $", name, " ", self.operand(value, &ty)?, ")"), ty: Type::Void })
    }

    /// A table of functions of another module: `funcref` in Wasm, whatever type is declared.
    fn is_loose(&self, t: usize) -> bool {
        let t = &self.module.tables[t];
        t.from.is_some() && matches!(t.elem.sure(), Type::Bare(_))
    }

    fn elem_named(&mut self, e: &'a Expression<'a>) -> Res<usize> {
        const HOW: &str = "a segment of elements is named here: const S: ElemSegment<(x: i32) => i32> = [f, g]";
        let Expression::Identifier(i) = strip(e) else { return self.fail(e.span(), HOW) };
        let Some(name) = self.unique(i.name.as_str(), i.span) else { return self.fail(e.span(), HOW) };
        match self.module.elems.iter().position(|s| s.0 == name) {
            Some(at) => Ok(at),
            None => self.fail(e.span(), HOW),
        }
    }

    // ---- tags

    /// The catch by tags that names [name] here.
    fn caught_named(&mut self, name: &'a str) -> Res<Option<usize>> {
        let depth = self.frames.len();
        let Some(at) = self.module.caught.iter().rposition(|c| c.name == name && c.depth == depth) else { return Ok(None) };
        Ok(self.find(name)?.is_none().then_some(at))
    }

    /// The local that has the exnref of the catch [at].
    fn exnref_of(&mut self, at: usize) -> String {
        if let Some(held) = &self.module.caught[at].held {
            return held.clone();
        }
        let held = self.typed_temp("exnref");
        self.module.caught[at].held = Some(held.clone());
        held
    }

    /// `e as exnref` in an arm of a catch by tags: what was caught. None: [e] is no such name.
    pub fn caught_value(&mut self, e: &'a Expression<'a>) -> Res<Option<Value>> {
        let Expression::Identifier(id) = strip(e) else { return Ok(None) };
        let Some(at) = self.caught_named(id.name.as_str())? else { return Ok(None) };
        Ok(Some(Value { code: cat!("(local.get $", self.exnref_of(at), ")"), ty: Type::Exn }))
    }

    /// [arm] is written where [name] is what was caught; and the local that has the exnref, if the arm uses it.
    fn arm<T>(&mut self, name: &'a str, legacy: Option<String>, arm: impl FnOnce(&mut Self) -> Res<T>) -> Res<(T, Option<String>)> {
        let depth = self.frames.len();
        self.module.caught.push(Caught { name, depth, legacy, held: None });
        let done = self.scoped(arm);
        let held = self.module.caught.pop().and_then(|c| c.held);
        Ok((done?, held))
    }

    /// Whether `e as exnref` is what the first statement of a catch keeps: `const x = e as exnref`, `x = e as exnref`, `return e as exnref`.
    fn keeps_all(&self, first: &'a Statement<'a>, caught: &str) -> bool {
        let value = match first {
            Statement::VariableDeclaration(v) => v.declarations.first().and_then(|d| d.init.as_ref()),
            Statement::ReturnStatement(r) => r.argument.as_ref(),
            Statement::ExpressionStatement(x) => match strip(&x.expression) {
                Expression::AssignmentExpression(a) => Some(&a.right),
                _ => None,
            },
            _ => None,
        };
        matches!(value.map(strip), Some(Expression::TSAsExpression(a)) if self.src.text_of(a.type_annotation.span()) == "exnref" && self.src.text_of(strip(&a.expression).span()) == caught)
    }

    /// A catch whose first statement keeps the exnref: it catches everything (not a trap).
    fn try_all(&mut self, s: &'a TryStatement<'a>, handler: &'a CatchClause<'a>, caught: &'a str) -> Res<String> {
        let i = self.frame().next();
        let before = self.unset();
        let body = self.statements(&s.block.body)?;
        let after_body = std::mem::replace(&mut self.frame().unset, before);
        let (handled, held) = self.arm(caught, None, |c| c.statements(&handler.body.body))?;
        self.past_try(s, handler, after_body);
        let Some(held) = held else { return self.fail(handler.body.span, HOW_EXN) };
        Ok(format!("(block $tried.{i} (local.set ${held} (block $all.{i} (result exnref) (try_table (catch_all_ref $all.{i}) {body}) (br $tried.{i})))\n{handled})"))
    }

    /// `throw Oops.with(1, 2.5)`. None: a throw of an object.
    pub fn throw_tag(&mut self, s: &'a ThrowStatement<'a>) -> Res<Option<String>> {
        if let Expression::Identifier(id) = strip(&s.argument)
            && let Some(at) = self.caught_named(id.name.as_str())?
        {
            if !crate::features::on("exceptionsLegacy") {
                return Ok(Some(cat!("(throw_ref (local.get $", self.exnref_of(at), "))")));
            }
            return match self.module.caught[at].legacy.clone() {
                Some(code) => Ok(Some(code)),
                None => self.fail(s.span, format!("with exceptionsLegacy throw {} stands in the last else of the chain only", id.name)),
            };
        }
        let Expression::CallExpression(c) = strip(&s.argument) else { return Ok(None) };
        let Some(m) = member(&c.callee) else { return Ok(None) };
        let Some(tag) = self.tag_named(m.object).filter(|_| self.src.text_of(m.name) == "with") else { return Ok(None) };
        self.needs_feature(EXCEPTIONS, "throw", s.span)?;
        let (name, params) = (self.module.tags[tag].name.clone(), self.module.tags[tag].params.clone());
        let args = self.arg_list(c.span, params.iter(), &c.arguments)?;
        Ok(Some(cat!("(throw $", name, " ", args.join(" "), ")")))
    }

    /// `try { .. } catch (e) { const [a, b] = Oops.caught(e); .. }`: the catch of the tag `Oops` alone. What else is thrown goes on.
    /// None: a catch of what `throw` of an object threw.
    pub fn try_tag(&mut self, s: &'a TryStatement<'a>, handler: &'a CatchClause<'a>) -> Res<Option<String>> {
        let Some(first) = handler.body.body.first() else { return Ok(None) };
        if let (Statement::IfStatement(chain), Some(caught)) = (first, handler.param.as_ref().and_then(|p| crate::syntax::single_name(&p.pattern)))
            && self.tag_test(&chain.test, caught).is_some()
        {
            return self.try_tags(s, handler, chain, caught).map(Some);
        }
        if let Some(caught) = handler.param.as_ref().and_then(|p| crate::syntax::single_name(&p.pattern))
            && self.keeps_all(first, caught)
        {
            return self.try_all(s, handler, caught).map(Some);
        }
        let (pattern, call) = match first {
            Statement::VariableDeclaration(v) => {
                let [d] = v.declarations.as_slice() else { return Ok(None) };
                let Some(Expression::CallExpression(c)) = d.init.as_ref().map(strip) else { return Ok(None) };
                (Some((&d.id, v.kind == VariableDeclarationKind::Const)), c)
            }
            Statement::ExpressionStatement(x) => {
                let Expression::CallExpression(c) = strip(&x.expression) else { return Ok(None) };
                (None, c)
            }
            _ => return Ok(None),
        };
        let Some(m) = member(&call.callee) else { return Ok(None) };
        let Some(tag) = self.tag_named(m.object).filter(|_| self.src.text_of(m.name) == "caught") else { return Ok(None) };
        let caught = handler.param.as_ref().and_then(|p| crate::syntax::single_name(&p.pattern));
        let given = match call.arguments.as_slice() {
            [a] => a.as_expression().map(|e| self.src.text_of(e.span())),
            _ => None,
        };
        let Some(caught) = caught.filter(|_| caught == given) else {
            return self.fail(call.span, "Oops.caught(e) takes what the catch names: catch (e) { const [a, b] = Oops.caught(e); .. }");
        };
        let (name, params) = (self.module.tags[tag].name.clone(), self.module.tags[tag].params.clone());
        let i = self.frame().next();
        let before = self.unset();
        let body = self.statements(&s.block.body)?;
        let after_body = std::mem::replace(&mut self.frame().unset, before);
        let ((sets, handled), held) = self.arm(caught, None, |c| {
            let sets = match pattern {
                Some((BindingPattern::ArrayPattern(p), constant)) => c.take_values(p, &params, constant)?,
                Some((other, _)) => return c.fail(other.span(), "what a tag carries is taken apart: const [a, b] = Oops.caught(e)"),
                None => "(drop)".repeat(params.len()),
            };
            Ok((sets, c.statements(&handler.body.body[1..])?))
        })?;
        self.past_try(s, handler, after_body);
        let (result, how, keep) = self.caught_block(&params, held);
        let tried = if crate::features::on("exceptionsLegacy") {
            format!("(try (do {body}) (catch ${name} (br $caught.{i})))")
        } else {
            format!("(try_table ({how} ${name} $caught.{i}) {body})")
        };
        Ok(Some(format!("(block $tried.{i} (block $caught.{i}{result} {tried} (br $tried.{i})) {keep}{sets}\n{handled})")))
    }

    /// The block that a clause of a tag leaves with what it carries: its result, the clause, and what keeps the exnref above the values.
    fn caught_block(&mut self, params: &[Type], held: Option<String>) -> (String, &'static str, String) {
        let mut wasm: Vec<_> = params.iter().map(|p| self.types.wasm(p)).collect();
        wasm.extend(held.is_some().then(|| "exnref".to_string()));
        let result = if wasm.is_empty() { String::new() } else { cat!(" (result ", wasm.join(" "), ")") };
        match held {
            Some(held) => (result, "catch_ref", cat!("(local.set $", held, ") ")),
            None => (result, "catch", String::new()),
        }
    }

    /// What has no value yet after a try: by the ways that come past it.
    fn past_try(&mut self, s: &'a TryStatement<'a>, handler: &'a CatchClause<'a>, after_body: HashSet<String>) {
        if s.block.body.last().is_some_and(|s| self.exits(s)) {
            // only the catch comes past
        } else if handler.body.body.last().is_some_and(|s| self.exits(s)) {
            self.frame().unset = after_body;
        } else {
            self.frame().unset.extend(after_body);
        }
    }

    /// `Oops.is(e)`: the tag.
    fn tag_test(&self, test: &'a Expression<'a>, caught: &str) -> Option<usize> {
        let Expression::CallExpression(c) = strip(test) else { return None };
        let m = member(&c.callee)?;
        let [a] = c.arguments.as_slice() else { return None };
        a.as_expression().filter(|e| self.src.text_of(e.span()) == caught && self.src.text_of(m.name) == "is")?;
        self.tag_named(m.object)
    }

    /// `const [a, b] = Oops.caught(e);` or `Oops.caught(e);` as the first statement of an arm: the names, if any.
    fn caught_first(&self, first: Option<&'a Statement<'a>>, tag: usize, caught: &str) -> Option<Option<(&'a BindingPattern<'a>, bool)>> {
        let (pattern, call) = match first? {
            Statement::VariableDeclaration(v) => {
                let [d] = v.declarations.as_slice() else { return None };
                let Some(Expression::CallExpression(c)) = d.init.as_ref().map(strip) else { return None };
                (Some((&d.id, v.kind == VariableDeclarationKind::Const)), c)
            }
            Statement::ExpressionStatement(x) => {
                let Expression::CallExpression(c) = strip(&x.expression) else { return None };
                (None, c)
            }
            _ => return None,
        };
        let m = member(&call.callee)?;
        let [a] = call.arguments.as_slice() else { return None };
        let fits = self.src.text_of(m.name) == "caught" && self.tag_named(m.object) == Some(tag) && a.as_expression().is_some_and(|e| self.src.text_of(e.span()) == caught);
        fits.then_some(pattern)
    }

    /// `catch (e) { if (A.is(e)) { const [x] = A.caught(e); .. } else if (B.is(e)) { .. } else { ..; throw e; } }`: each arm is a
    /// catch of its tag, the last else a catch of everything (`throw e` there throws the same thing again). Without the else what
    /// is no tag of the chain goes past.
    fn try_tags(&mut self, s: &'a TryStatement<'a>, handler: &'a CatchClause<'a>, chain: &'a IfStatement<'a>, caught: &'a str) -> Res<String> {
        const HOW: &str = "a catch by tags is one chain: if (A.is(e)) { .. } else if (B.is(e)) { .. } else { .. }; each if asks one tag of what the catch names, and nothing stands after the chain";
        if handler.body.body.len() != 1 {
            return self.fail(handler.body.span, HOW);
        }
        let (mut arms, mut other, mut next) = (Vec::new(), None, chain);
        loop {
            let Some(tag) = self.tag_test(&next.test, caught) else { return self.fail(next.test.span(), HOW) };
            arms.push((tag, &next.consequent));
            match &next.alternate {
                None => break,
                Some(Statement::IfStatement(more)) => next = more,
                Some(last) => {
                    other = Some(last);
                    break;
                }
            }
        }
        let legacy = crate::features::on("exceptionsLegacy");
        let i = self.frame().next();
        let before = self.unset();
        let body = self.statements(&s.block.body)?;
        let mut clauses = String::new();
        let mut handled = Vec::new();
        for (n, (tag, arm)) in arms.iter().enumerate() {
            let (name, params) = (self.module.tags[*tag].name.clone(), self.module.tags[*tag].params.clone());
            self.frame().unset = before.clone();
            let list: &'a [Statement<'a>] = match arm {
                Statement::BlockStatement(b) => &b.body,
                one => std::slice::from_ref(one),
            };
            let ((sets, code), held) = self.arm(caught, None, |c| {
                let (sets, rest) = match c.caught_first(list.first(), *tag, caught) {
                    Some(Some((BindingPattern::ArrayPattern(p), constant))) => (c.take_values(p, &params, constant)?, &list[1..]),
                    Some(Some((other, _))) => return c.fail(other.span(), "what a tag carries is taken apart: const [a, b] = Oops.caught(e)"),
                    Some(None) => ("(drop)".repeat(params.len()), &list[1..]),
                    None => ("(drop)".repeat(params.len()), list),
                };
                Ok((sets, c.statements(rest)?))
            })?;
            let (result, how, keep) = self.caught_block(&params, held);
            clauses += &if legacy { format!(" (catch ${name} (br $caught.{i}.{n}))") } else { format!(" ({how} ${name} $caught.{i}.{n})") };
            handled.push((result, cat!(keep, sets, "\n", code)));
        }
        let mut all = String::new();
        let mut held = None;
        if let Some(last) = other {
            self.frame().unset = before.clone();
            (all, held) = self.arm(caught, legacy.then(|| format!("(rethrow $try.{i})")), |c| c.statement(last))?;
        }
        // what has a value after it: only what had one before (the ways through it are not followed)
        self.frame().unset = before;
        let mut code = match (legacy, other.is_some()) {
            (true, true) => format!("(try $try.{i} (do {body}){clauses} (catch_all {all})) (br $tried.{i})"),
            (true, false) => format!("(try $try.{i} (do {body}){clauses}) (br $tried.{i})"),
            (false, true) => format!("(try_table{clauses} ({} $all.{i}) {body}) (br $tried.{i})", if held.is_some() { "catch_all_ref" } else { "catch_all" }),
            (false, false) => format!("(try_table{clauses} {body}) (br $tried.{i})"),
        };
        for (n, (result, arm)) in handled.iter().enumerate() {
            code = format!("(block $caught.{i}.{n}{result} {code}) {arm} (br $tried.{i})");
        }
        if other.is_some() && !legacy {
            code = match held {
                Some(held) => format!("(local.set ${held} (block $all.{i} (result exnref) {code}))\n{all}"),
                None => format!("(block $all.{i} {code})\n{all}"),
            };
        }
        Ok(format!("(block $tried.{i} {code})"))
    }

    /// `try .. finally` in a module that has tags: the finally runs for everything that is thrown through it (a tag, an object,
    /// an exception of JavaScript), which is then thrown again as it was. In every module, with tags or without (owner,
    /// 2026-12-30). None: a try without a finally.
    pub fn try_finally_all(&mut self, s: &'a TryStatement<'a>) -> Res<Option<String>> {
        let Some(finalizer) = s.finalizer.as_deref() else { return Ok(None) };
        self.needs_feature(EXCEPTIONS, "try", s.span)?;
        self.throws = true;
        let i = self.frame().next();
        let frame = self.frame();
        let (leaves, scopes) = (frame.leaves.len(), frame.scopes.len());
        frame.finals.push(crate::compiler::Final { body: finalizer, leaves, scopes });
        let inner = if s.handler.is_some() { self.try_catch(s)? } else { self.statements(&s.block.body)? };
        self.frame().finals.pop();
        let (thrown, done) = (self.statements(&finalizer.body)?, self.statements(&finalizer.body)?);
        if crate::features::on("exceptionsLegacy") {
            return Ok(Some(format!("(try $final.{i} (do {inner}) (catch_all {thrown} (rethrow $final.{i})))\n{done}")));
        }
        let t = self.typed_temp("exnref");
        Ok(Some(format!("(block $tried.{i} (local.set ${t} (block $caught.{i} (result exnref) (try_table (catch_all_ref $caught.{i}) {inner}) (br $tried.{i})))\n{thrown} (throw_ref (local.get ${t})))\n{done}")))
    }

    // ---- the lines

    /// The functions of [a], as items of a segment.
    fn items(&mut self, a: &'a ArrayExpression<'a>, elem: &Type) -> Res<String> {
        self.frames.push(Frame::new(&[], None, None));
        let mut items = Vec::new();
        for e in &a.elements {
            let Some(e) = e.as_expression() else { return self.fail(e.span(), "a value stands at each place") };
            if !matches!(strip(e), Expression::Identifier(_) | Expression::NullLiteral(_)) {
                return self.fail(e.span(), "a place of a table starts as a function of the top by its name, or null");
            }
            items.push(cat!(" (item ", self.operand(e, elem)?, ")"));
        }
        self.frames.pop();
        Ok(items.concat())
    }

    /// The memories, globals, tables and tags of the border, for `--meta` (meta.rs).
    pub fn module_meta(&mut self) -> Vec<(bool, String)> {
        use crate::meta::Border::{In, Out};
        let mut out = Vec::new();
        let kind = |m: &crate::outside::Memory| format!(", \"address\": \"{}\", \"shared\": {}", if m.wide { "i64" } else { "i32" }, m.shared);
        for m in &self.memories {
            if m.from.module != OWN {
                out.push(In(&m.from).line("memory", &kind(m)));
            }
        }
        for (name, first, most, export) in &self.module.own {
            let m = self.memories.iter().find(|m| m.from.module == OWN && m.name() == &**name).expect("made with it");
            if let Some(export) = export {
                out.push(Out(export).line("memory", &format!("{}, \"initial\": {first}{}", kind(m), most.map_or(String::new(), |m| format!(", \"maximum\": {m}")))));
            }
        }
        for n in 0..self.globals.len() {
            let g = self.globals[n].clone();
            let from = self.module.imported.get(&g.name).cloned().or_else(|| self.foreign.globals.get(&g.name).map(|f| From { module: f.module, name: f.name }));
            let own = self.module.exported.iter().find(|e| e.0 == g.name).map(|e| e.1.clone());
            let rest = format!(", {}, \"mutable\": {}", self.meta_typed(&g.ty), !g.constant);
            match (&from, &own) {
                (Some(from), _) => out.push(In(from).line("global", &rest)),
                (None, Some(name)) => out.push(Out(name).line("global", &rest)),
                (None, None) => {}
            }
        }
        for n in 0..self.module.tables.len() {
            let t = &self.module.tables[n];
            let (elem, from, own) = (t.elem.clone(), t.from.clone(), t.export.clone());
            let rest = format!("\"initial\": {}{}", t.initial, t.max.map_or(String::new(), |m| format!(", \"maximum\": {m}")));
            let rest = format!(", \"of\": {{ {} }}, {rest}", self.meta_typed(&elem));
            match (&from, &own) {
                (Some(from), _) => out.push(In(from).line("table", &rest)),
                (None, Some(name)) => out.push(Out(name).line("table", &rest)),
                (None, None) => {}
            }
        }
        for n in 0..self.module.tags.len() {
            let t = &self.module.tags[n];
            let (params, from, own) = (t.params.clone(), t.from.clone(), t.export.clone());
            let rest = cat!(", \"params\": [", params.iter().map(|p| format!("{{ {} }}", self.meta_typed(p))).collect::<Vec<_>>().join(", "), "]");
            match (&from, &own) {
                (Some(from), _) => out.push(In(from).line("tag", &rest)),
                (None, Some(name)) => out.push(Out(name).line("tag", &rest)),
                (None, None) => {}
            }
        }
        out
    }

    /// What this file adds to the module: imports before all else, the rest after the functions. The start functions join the
    /// start function of the data segments (segments.rs).
    pub fn module_lines(&mut self, out: &mut Vec<String>) -> Res<()> {
        let mut imports = Vec::new();
        for name in self.module.imported_order.clone() {
            let (from, g) = (self.module.imported[&name].clone(), &self.globals[self.global_ids[&name]]);
            let (ty, constant) = (g.ty.clone(), g.constant);
            let ty = self.types.wasm(&ty);
            imports.push(cat!("(import \"", from.module, "\" \"", from.name, "\" (global $", name, " ", if constant { ty } else { format!("(mut {ty})") }, "))"));
        }
        for (name, export) in &self.module.exported {
            let head = format!("(global ${name} ");
            if let Some(line) = out.iter_mut().find(|l| l.starts_with(&head)) {
                *line = format!("(global ${name} (export \"{export}\") {}", &line[head.len()..]);
            }
        }
        for t in 0..self.module.tables.len() {
            let table = &self.module.tables[t];
            let (name, elem, init) = (table.name.clone(), table.elem.clone(), table.init);
            let limits = format!("{}{}", table.initial, table.max.map_or(String::new(), |m| format!(" {m}")));
            let export = table.export.as_ref().map_or(String::new(), |e| cat!(" (export \"", e, "\")"));
            let wasm = self.types.loose(&elem);
            match self.module.tables[t].from.clone() {
                Some(from) => {
                    let wasm = if self.is_loose(t) { "funcref".to_string() } else { wasm };
                    imports.push(format!("(import \"{}\" \"{}\" (table ${name} {limits} {wasm}))", from.module, from.name));
                }
                None => {
                    out.push(format!("(table ${name}{export} {limits} {wasm})"));
                    if let Some(a) = init.filter(|a| !a.elements.is_empty()) {
                        let items = self.items(a, &elem)?;
                        out.push(format!("(elem (table ${name}) (offset (i32.const 0)) {wasm}{items})"));
                    }
                }
            }
        }
        for s in 0..self.module.elems.len() {
            let (elem, a) = (self.module.elems[s].1.clone(), self.module.elems[s].2);
            let (wasm, items) = (self.types.loose(&elem), self.items(a, &elem)?);
            out.push(format!("(elem $elem.{s} {wasm}{items})"));
        }
        for t in 0..self.module.tags.len() {
            let params: Vec<_> = self.module.tags[t].params.clone().iter().map(|p| self.types.wasm(p)).collect();
            let params = if params.is_empty() { String::new() } else { cat!(" (param ", params.join(" "), ")") };
            let tag = &self.module.tags[t];
            match (&tag.from, &tag.export) {
                (Some(from), _) => imports.push(cat!("(import \"", from.module, "\" \"", from.name, "\" (tag $", tag.name, params, "))")),
                (None, Some(e)) => out.push(format!("(tag ${} (export \"{e}\"){params})", tag.name)),
                (None, None) => out.push(format!("(tag ${}{params})", tag.name)),
            }
        }
        for (name, first, most, export) in &self.module.own {
            let kind = self.memories.iter().find(|m| m.from.module == OWN && m.name() == &**name).expect("made with it");
            let (index, shared) = (if kind.wide { "i64 " } else { "" }, if kind.shared { " shared" } else { "" });
            let export = export.as_ref().map_or(String::new(), |e| format!(" (export \"{e}\")"));
            out.push(format!("(memory ${name}{export} {index}{first}{}{shared})", most.map_or(String::new(), |m| format!(" {m}"))));
        }
        self.active_lines(out)?;
        out.splice(0..0, imports);
        let mut starts = Vec::new();
        for f in &self.functions {
            let Some(a) = f.decl.return_type.as_deref().filter(|a| self.is_start(a)) else { continue };
            if f.from.is_some() || f.generic || !f.params.is_empty() {
                return self.fail(a.span, "a function that runs at the start is one of this module, takes nothing and gives nothing: function boot(): Start { .. }");
            }
            starts.push(cat!("(call $", f.name, ")"));
        }
        self.segments.start.extend(starts);
        Ok(())
    }

    /// `(data (memory $m) (offset ..) "..")` for each `data_at`: written into the memory when the module is made, before the start
    /// function, with no code.
    fn active_lines(&mut self, out: &mut Vec<String>) -> Res<()> {
        // by memory: the bytes [from, to) of those whose address is known here
        let mut ranges: Vec<(usize, u64, u64)> = Vec::new();
        for n in 0..self.module.active.len() {
            let (elem, call) = (self.module.active[n].elem.clone(), self.module.active[n].call);
            let args = call.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
            let Expression::Identifier(m) = strip(args[0]) else { return self.fail(args[0].span(), HOW_ACTIVE) };
            let Some(memory) = self.memory_by_name(m.name.as_str(), m.span) else { return self.fail(args[0].span(), "data_at: the first argument names a memory") };
            let name = self.memories[memory].name().to_string();
            if self.memories[memory].shared {
                return self.fail(
                    call.span,
                    cat!(name, " is a shared memory: active data would be written again by every module made on it, over what another thread has changed. Write const S: DataSegment<..> = [..] and memory_init(S, ..) once, behind a flag of the memory"),
                );
            }
            let Expression::ArrayExpression(a) = strip(args[2]) else { return self.fail(args[2].span(), HOW_ACTIVE) };
            let bytes = self.segment_bytes(a, &elem)?;
            let mut global = false;
            let address = self.memories[memory].address();
            let Some(offset) = self.const_code(args[1], &address, &mut global) else {
                return self.fail(args[1].span(), format!("the address of active data is a constant: a number, a const, an imported const of {}, and + - * of them", address.kind()));
            };
            let at = match self.constant(args[1], Some(&address)) {
                Ok(Number::I32(at)) => Some(u64::from(at as u32)),
                Ok(Number::I64(at)) => Some(at as u64),
                _ => None,
            };
            if !global && let Some(from) = at {
                let to = from.saturating_add(bytes.len() as u64);
                if let Some((_, pages, ..)) = self.module.own.iter().find(|o| *o.0 == *name)
                    && to > pages.saturating_mul(PAGE)
                {
                    return self.fail(call.span, format!("the data ends at {to}: {name} starts with {pages} pages, {} bytes (the module would not start)", pages.saturating_mul(PAGE)));
                }
                if let Some(other) = ranges.iter().find(|r| r.0 == memory && from < r.2 && r.1 < to) {
                    return self.fail(call.span, format!("the bytes {from}..{to} of {name} are written by active data already ({}..{}): the later one would win", other.1, other.2));
                }
                ranges.push((memory, from, to));
            }
            let text: String = bytes.iter().map(|b| format!("\\{b:02x}")).collect();
            out.push(format!("(data $active.{n} (memory ${name}) (offset {offset}) \"{text}\")"));
        }
        Ok(())
    }
}

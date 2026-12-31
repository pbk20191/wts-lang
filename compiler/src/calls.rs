//! Calls: of functions, methods and function values; and `new`.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Method, Param, Value};
use crate::generics::{Instance, Template};
use crate::maybe::{coerced, number};
use crate::named::Named;
use crate::places::Twice;
use crate::source::Res;
use crate::syntax::{Member, is_literal, member, strip};
use crate::types::{ClassId, ClassRef, Type};

/// How a number of one kind becomes another: nothing when it is that already.
fn conversion(to: &Type, from: &Type) -> Option<String> {
    let (t, f) = (to.kind(), from.kind());
    Some(match (to, from) {
        _ if to.same_kind(from) => return None,
        (Type::I64, Type::I32) => "i64.extend_i32_s".into(),
        (Type::I32, Type::I64) => "i32.wrap_i64".into(),
        (Type::F64, Type::F32) => "f64.promote_f32".into(),
        (Type::F32, Type::F64) => "f32.demote_f64".into(),
        _ if to.is_whole() => cat!(t, ".trunc_sat_", f, "_s"),
        _ => cat!(t, ".convert_", f, "_s"),
    })
}

impl<'a> Compiler<'a> {
    pub fn argument(&self, a: &'a Argument<'a>) -> Res<&'a Expression<'a>> {
        match a.as_expression() {
            Some(e) => Ok(e),
            None => self.fail(a.span(), "f(...a) is not in the subset: how many are given is not known here. Write them out, or have the function take the array"),
        }
    }

    pub fn args<'t>(&mut self, at: Span, params: impl ExactSizeIterator<Item = &'t Type>, list: &'a [Argument<'a>]) -> Res<String> {
        Ok(self.arg_list(at, params, list)?.join(" "))
    }

    /// The arguments for [params]; those left out at the end are what the declaration gives them.
    pub fn given(&mut self, at: Span, params: &[Param<'a>], list: &'a [Argument<'a>]) -> Res<Vec<String>> {
        for a in list {
            self.argument(a)?; // f(...a): said before the count
        }
        let by_place = params.iter().position(|p| p.named != Named::No).unwrap_or(params.len());
        let (params, named) = params.split_at(by_place);
        if !named.is_empty() {
            let (list, written) = list.split_at(list.len().min(by_place));
            if written.len() > 1 {
                return self.fail(at, format!("{by_place} arguments and one {{ .. }} are needed"));
            }
            let mut out = self.given(at, params, list)?;
            let written = written.first().map(|a| self.argument(a)).transpose()?.map(strip);
            out.append(&mut self.named_args(at, named, written)?);
            return Ok(out);
        }
        let least = params.iter().rposition(|p| p.default.is_none()).map_or(0, |i| i + 1);
        if list.len() < least || list.len() > params.len() {
            let few = if least < params.len() { format!("{least} to ") } else { String::new() };
            return self.fail(at, format!("{few}{} arguments are needed", params.len()));
        }
        for (p, a) in params.iter().zip(list) {
            if let Some(a) = a.as_expression() {
                self.check_null(a, p.at.start, &p.ty)?;
            }
        }
        let mut out = self.arg_list(at, params[..list.len()].iter().map(|p| &p.ty), list)?;
        for p in &params[list.len()..] {
            let default = p.default.expect("those before are given");
            out.push(self.default_value(p, default)?.code);
        }
        Ok(out)
    }

    /// What [default] is for the parameter [p]: known when the module is made, so that nothing runs unseen.
    pub fn default_value(&mut self, p: &Param<'a>, default: &'a Expression<'a>) -> Res<Value> {
        let v = match strip(default) {
            Expression::NullLiteral(_) => Value { code: self.types.null_of(Some(&p.ty)), ty: Type::Null },
            Expression::StringLiteral(s) => self.literal_text(s.value.as_str(), s.span)?,
            e => self.constant(e, Some(p.ty.number_in()))?.value(),
        };
        self.check_fits(default.span(), &p.ty, &v.ty)?;
        Ok(coerced(v, &p.ty))
    }

    pub fn arg_list<'t>(&mut self, at: Span, params: impl ExactSizeIterator<Item = &'t Type>, list: &'a [Argument<'a>]) -> Res<Vec<String>> {
        if list.len() != params.len() {
            return self.fail(at, format!("{} arguments are needed", params.len()));
        }
        let mut out = Vec::new();
        for (a, ty) in list.iter().zip(params) {
            if matches!(ty, Type::Callee(_)) {
                out.push(self.callee_args.get(&a.span().start).cloned().unwrap_or_default());
                continue;
            }
            let v = self.argument(a)?;
            let v = self.expr(v, Some(ty))?;
            self.check_fits(a.span(), ty, &v.ty)?;
            out.push(v.code);
        }
        Ok(out)
    }

    pub fn new_object(&mut self, e: &'a NewExpression<'a>, want: Option<&Type>) -> Res<Value> {
        let name = self.src.text_of(e.callee.span());
        let types = e.type_arguments.as_deref();
        if name == "Array" {
            return self.new_array(e, want);
        }
        let inferred = if self.template(name, e.span).is_some() && types.is_none() { Some(self.inferred_class(e, name, want)?.id) } else { None };
        let Some(class) = (if inferred.is_some() { inferred } else { self.class_named(name, types, e.span)? }) else { return self.fail(e.span, "new is for a class of this file") };
        if self.classes[class].decl.r#abstract {
            return self.fail(e.span, format!("{name} is abstract: an object is made of a class that extends it"));
        }
        self.may_make(class, e.span)?;
        if self.foreign.classes.contains_key(&class) {
            return self.new_foreign(e, class);
        }
        let me = self.classes[class].me.clone();
        if self.classes[class].view.is_some() {
            return self.fail(e.span, format!("{name} is a view, an address: nothing is made. view<{name}>(address)"));
        }
        let params = self.constructor_params(self.classes[class].constructor_owner);
        let args = self.given(e.span, &params, &e.arguments)?.join(" ");
        Ok(Value { code: cat!("(call $", me.name, ".new ", args, ")"), ty: Type::Ref(me) })
    }

    fn new_array(&mut self, e: &'a NewExpression<'a>, want: Option<&Type>) -> Res<Value> {
        let types = e.type_arguments.as_ref().map_or(&[][..], |t| t.params.as_slice());
        let ([elem], [length]) = (types, e.arguments.as_slice()) else {
            return self.fail(e.span, "an array is made as new Array<T>(n): n places, each zero or null");
        };
        let mut ty = self.array_type(elem)?;
        // where an array type of another module is needed, and what it holds is what is written: one of that type
        if let (Type::Array(mine), Some(Type::Array(theirs))) = (&ty, want.map(Type::sure))
            && let Some(outer) = &theirs.outer
            && mine.pack == theirs.pack
            && mine.ty.is_same(&theirs.ty)
        {
            if !outer.empty {
                return self.fail(e.span, format!("{} holds references that are never null: it is written out, [a, b]", outer.id));
            }
            ty = Type::Array(theirs.clone());
        }
        let length = self.argument(length)?;
        let n = self.expr(length, Some(&Type::I32))?;
        match (&ty, &n.ty) {
            (Type::Array(elem), Type::I32) => Ok(Value { code: cat!("(array.new_default ", self.types.array(elem), " ", n.code, ")"), ty }),
            _ => self.fail(e.span, "the length of an array is an i32"),
        }
    }

    pub fn call(&mut self, e: &'a CallExpression<'a>) -> Res<Value> {
        if e.optional {
            let v = self.expr(&e.callee, None)?;
            let v = self.present(v, true, e.span)?;
            self.note_expression(&e.callee);
            return self.call_value(v, e);
        }
        if let Expression::Identifier(f) = &e.callee {
            return self.call_name(e, f);
        }
        if let Some(v) = self.table_call(e)? {
            return Ok(v);
        }
        let Some(m) = member(&e.callee) else {
            let v = self.object(&e.callee, false)?;
            return self.call_value(v, e);
        };
        let name = self.src.text_of(m.name);
        if let Expression::Identifier(space) = m.object
            && self.unique(space.name.as_str(), space.span).is_none()
            && let Some(v) = self.call_simd(e, space.name.as_str(), name)?
        {
            return Ok(v);
        }
        if let Expression::Identifier(space) = m.object
            && self.unique(space.name.as_str(), space.span).is_none()
            && let Some(v) = self.call_builtin_space(e, space.name.as_str(), name)?
        {
            return Ok(v);
        }
        if self.src.text_of(m.object.span()) == "Math" {
            return self.call_math(e, name);
        }
        if self.src.text_of(m.object.span()) == "String" && self.unique("String", m.span).is_none() {
            return self.call_string(e, name);
        }
        if let Some(whole) = self.static_named(m.object, name)? {
            if let Some(&Template::Function(f)) = self.templates.get(&*whole) {
                let f = self.generic_copy(e, name, &whole, f)?;
                return self.call_function(e, f);
            }
            let Some(&f) = self.function_ids.get(&whole) else { return self.fail(e.span, format!("{}: no static method of that name", self.src.text_of(m.span))) };
            return self.call_function(e, f);
        }
        if let Expression::Super(_) = m.object {
            let base = self.frame().class.and_then(|c| self.classes[c].base);
            let Some(method) = base.and_then(|b| self.method(b, name)).cloned() else {
                let is_generic = base.is_some_and(|b| self.generic_method(b, name).is_some());
                return self.fail(e.span, format!("super.{name}: {}", if is_generic { "one with type parameters is not overridden: this." } else { "no method of that name" }));
            };
            self.check_awaited(e, &method.decl.value)?;
            if method.is_abstract() {
                return self.fail(e.span, format!("super.{name} is abstract: there is no function to call"));
            }
            return Ok(Value { code: cat!("(call ", method.wat_name(), " (local.get $this) ", self.method_args(e, &method)?, ")"), ty: method.ret });
        }
        self.call_method(e, m, name)
    }

    fn call_name(&mut self, e: &'a CallExpression<'a>, f: &'a IdentifierReference<'a>) -> Res<Value> {
        let name = f.name.as_str();
        if let Some(v) = self.call_callee(e, name)? {
            return Ok(v);
        }
        let held = self.find(name)?;
        if let (Some(to), None) = (Type::number_named(name), &held) {
            let [x] = e.arguments.as_slice() else { return self.fail(e.span, "1 arguments are needed") };
            let x = self.argument(x)?;
            let beyond = is_literal(x) && self.is_beyond_i32(x);
            if beyond && !to.is_whole() {
                return self.fail(x.span(), format!("{} is no i32", self.src.text_of(x.span())));
            }
            let v = self.expr(x, (beyond && matches!(to, Type::I64)).then_some(&Type::I64)).map(number)?;
            if !v.ty.is_number() {
                return self.fail(e.span, format!("{name}(x) takes a number"));
            }
            let code = conversion(&to, &v.ty).map_or(v.code.clone(), |op| cat!("(", op, " ", v.code, ")"));
            return Ok(Value { code, ty: to });
        }
        if let Some(l) = &held
            && matches!(l.ty.sure(), Type::Fn(_) | Type::Bare(_))
        {
            let v = self.read_variable(l);
            return self.call_value(v, e);
        }
        if held.is_none() && self.unique(name, f.span).is_none() {
            if name == "is" {
                return self.is_copy_of(e);
            }
            if let Some(v) = self.call_view(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.memory_access(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.memory_bulk(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.segment_call(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.array_bulk(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.call_chars(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.call_failure(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.module_call(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.call_builtin(e, name)? {
                return Ok(v);
            }
            if let Some(v) = self.call_intrinsic(e, name)? {
                return Ok(v);
            }
        }
        let function = match (&e.type_arguments, self.template(name, f.span)) {
            (None, Some((base, Template::Function(f)))) => Some(self.inferred_function(e, name, &base, f)?),
            (None, Some(_)) => return self.fail(e.span, format!("{name} is not a function of this file")),
            (Some(types), Some((base, _))) => match self.instance(&base, &types.params, e.span)? {
                Instance::Function(f) => Some(f),
                _ => None,
            },
            // a function of the outside with several lists of parameters (ambient.rs): the one with as many as are given
            _ => self.unique(name, f.span).or_else(|| self.unique(&format!("{name}${}", e.arguments.len()), f.span)).and_then(|n| self.function_ids.get(&n).copied()),
        };
        match function {
            Some(f) => self.call_function(e, f),
            None => self.fail(e.span, format!("{name} is not a function of this file")),
        }
    }

    fn call_function(&mut self, e: &'a CallExpression<'a>, function: usize) -> Res<Value> {
        self.check_awaited(e, self.functions[function].decl)?;
        if self.shapes.contains(&function) {
            return match self.call_specialised(e, function)? {
                Some(v) => Ok(v),
                None => self.fail(e.span, "a function with `F extends (..) => ..` is given a function for F"),
            };
        }
        let f = &self.functions[function];
        let (name, params, ty) = (f.name.clone(), f.params.clone(), f.ret.clone());
        self.when_function(&name, e.span)?;
        // what gives never does not come back
        let after = if matches!(ty, Type::Never) { " (unreachable)" } else { "" };
        let mut args = self.given(e.span, &params, &e.arguments)?;
        self.foreign_args(&name, &mut args);
        Ok(Value { code: cat!("(call $", name, " ", args.join(" "), ")", after), ty })
    }

    /// The copy of the generic method [base] that [e] calls: for the types written there, or found from what is given.
    fn generic_copy(&mut self, e: &'a CallExpression<'a>, name: &str, base: &str, f: &'a Function<'a>) -> Res<usize> {
        let Some(types) = &e.type_arguments else { return self.inferred_function(e, name, base, f) };
        let before = self.functions.len();
        let made = self.instance(base, &types.params, e.span)?;
        self.declare_made(before)?;
        match made {
            Instance::Function(f) => Ok(f),
            _ => self.fail(e.span, format!("{name} is not a method")),
        }
    }

    /// `o.m<T>(..)`: a call of the copy by its name, the object first.
    fn call_generic(&mut self, e: &'a CallExpression<'a>, name: &str, base: &str, object: &str) -> Res<Value> {
        let Some(&Template::Function(f)) = self.templates.get(base) else { return self.fail(e.span, format!("{name} is not a method")) };
        let copy = self.generic_copy(e, name, base, f)?;
        let mut v = self.call_function(e, copy)?;
        let after = "(call ".len() + v.code["(call ".len()..].find(' ').expect("a call has a name");
        v.code.insert_str(after, &cat!(" ", object));
        Ok(v)
    }

    fn method_args(&mut self, e: &'a CallExpression<'a>, m: &Method<'a>) -> Res<String> {
        Ok(self.given(e.span, &m.params, &e.arguments)?.join(" "))
    }

    fn call_method(&mut self, e: &'a CallExpression<'a>, m: Member<'a>, name: &'a str) -> Res<Value> {
        let o = self.object(m.object, m.optional)?;
        let o = self.present(o, m.optional, m.span)?;
        let class = match &o.ty {
            Type::Interface(i) => {
                let i = i.id;
                return self.call_interface(e, o, i, name);
            }
            Type::Str => return self.text_method(e, &o, name),
            Type::Ref(c) | Type::View(c) => Some(c.clone()),
            _ => None,
        };
        if let Some(c) = &class {
            self.may_name(c.id, name, false, m.span)?;
        }
        if let Some(base) = class.as_ref().and_then(|c| self.generic_method(c.id, name)) {
            return self.call_generic(e, name, &base, &o.code);
        }
        if let Some(feature) = class.as_ref().and_then(|c| self.when_method(c.id, name)) {
            let shown = cat!(self.src.text_of(m.span), "()");
            self.when_guard(feature, &shown, e.span)?;
        }
        let method = class.as_ref().and_then(|c| self.method(c.id, name)).cloned();
        let (Some(class), Some(method)) = (class, method) else {
            if self.field_of(&o.ty, m.name).is_some_and(|(_, f)| matches!(f.ty, Type::Fn(_) | Type::Bare(_))) {
                let v = self.member_value(m)?;
                return self.call_value(v, e);
            }
            return self.fail(e.span, format!("{}: no method of that name", self.src.text_of(m.span)));
        };
        self.check_awaited(e, &method.decl.value)?;
        let args = self.method_args(e, &method)?;
        Ok(self.method_call(&class, &method, &o, &args))
    }

    /// Nothing below [class] overrides it: called by name. Else through the table.
    pub fn method_call(&mut self, class: &ClassRef, method: &Method<'a>, object: &Value, args: &str) -> Value {
        let (name, ty) = (method.name, method.said.clone().unwrap_or_else(|| method.ret.clone()));
        let said = |code: String| if method.said.is_some() { Self::checked(code, &ty) } else { code };
        // an object from another module may be of a class below that this one does not see (shared.rs): through the table
        if !self.is_slot(method) || !(method.is_abstract() || (self.classes[class.id].shared && self.is_open(class.id)) || self.is_overridden_below(class.id, name)) {
            return Value { code: said(cat!("(call ", method.wat_name(), " ", object.code, " ", args, ")")), ty };
        }
        let Twice { first, again } = self.twice(object, args);
        let table = &self.classes[self.classes[method.intro].table].me.name;
        let code = cat!("(call_ref $", self.slot_type(method), " ", first, " ", args, " (struct.get $", table, ".vt $", name, " (struct.get $", class.name, " $vt ", again, ")))");
        Value { code: said(code), ty }
    }

    fn is_overridden_below(&self, class: ClassId, name: &str) -> bool {
        self.classes[class].subclasses.iter().any(|&s| self.own_method(s, name).is_some() || self.is_overridden_below(s, name))
    }

    /// A call of a function value: the function is its first field, and it is handed itself.
    fn call_value(&mut self, v: Value, e: &'a CallExpression<'a>) -> Res<Value> {
        let v = self.sure(v, &e.callee, false)?;
        if let Type::Bare(signature) = &v.ty {
            // a bare reference: the call and nothing around it
            let ty = self.types.bare_type(signature);
            let mut args = self.arg_list(e.span, signature.params.iter(), &e.arguments)?;
            if let Some(outer) = &signature.outer {
                for (arg, theirs) in args.iter_mut().zip(&outer.params) {
                    if theirs.starts_with("(ref $") {
                        *arg = cat!("(ref.as_non_null ", arg, ")");
                    }
                }
            }
            return Ok(Value { code: cat!("(call_ref ", ty, " ", args.join(" "), " ", v.code, ")"), ty: signature.ret.clone() });
        }
        let Type::Fn(signature) = &v.ty else { return self.fail(e.span, "what is called is a function, a method or a function value") };
        let n = self.types.signature(signature);
        let t = self.temp(&v.ty);
        let args = self.args(e.span, signature.params.iter(), &e.arguments)?;
        Ok(Value { code: format!("(call_ref $fn.{n}.t (local.tee ${t} {}) {args} (struct.get $clo.{n} $f (local.get ${t})))", v.code), ty: signature.ret.clone() })
    }

    /// `super(..)`: nothing where no base has a constructor.
    pub fn call_super(&mut self, e: &'a CallExpression<'a>) -> Res<String> {
        let Some(base) = self.frame().class.and_then(|c| self.classes[c].base) else {
            // the base is VObject, which has nothing to set up: TypeScript asks for the call
            if self.frame().class.is_some_and(|c| self.classes[c].under_base) && e.arguments.is_empty() {
                return Ok(String::new());
            }
            return self.fail(e.span, "super() is for the constructor of a class with a base");
        };
        if self.foreign.classes.contains_key(&base) {
            return self.super_foreign(e, base);
        }
        let owner = self.classes[base].constructor_owner;
        let params = self.constructor_params(owner);
        let args = self.given(e.span, &params, &e.arguments)?.join(" ");
        Ok(owner.map_or(String::new(), |o| cat!("(call $", self.classes[o].me.name, ".constructor (local.get $this) ", args, ")")))
    }
}

//! `largest(a, b)` for `largest<f64>(a, b)`: the types of a generic, found from what is given. The same copy is called as when they
//! are written out. What is given is looked at once to have its type and then written as always; nothing of the look stays.
//!
//! A type is found from an argument whose parameter names it (`x: T`, `T[]`, `List<T>`, `(x: T) => U`), a number written out last
//! (it takes the type that another argument says, else i32 or f64 as anywhere). A copy of a class that is written nowhere is noted, and
//! the sources are read once more with it (`with_classes`).

use std::collections::HashMap;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Frame};
use crate::generics::{Env, Instance, Template};
use crate::source::Res;
use crate::syntax::{is_literal, strip};
use crate::types::{ClassRef, Signature, Type};

struct Wanted<'a> {
    names: Vec<&'a str>,
    found: HashMap<&'a str, Type>,
}

impl<'a> Compiler<'a> {
    /// The copy of the generic function [name] that [e] calls.
    pub fn inferred_function(&mut self, e: &'a CallExpression<'a>, name: &str, base: &str, f: &'a Function<'a>) -> Res<usize> {
        let callees: Vec<_> = self.callee_parameters(f);
        let parameters = f.type_parameters.as_ref().map_or(&[][..], |p| p.params.as_slice());
        let types = self.infer(e.span, name, base, parameters, &callees, &f.params, &e.arguments)?;
        let before = self.functions.len();
        let made = self.copy_for(base, types, e.span);
        let made = match made {
            Ok(Instance::Function(f)) => f,
            Ok(_) => return self.fail(e.span, format!("{name} is not a function")),
            Err(why) if why.contains(NOT_MADE) => return self.fail(e.span, format!("{name}<..>(): the copies of a class that it needs have no end ({})", why.rsplit(": ").nth(1).unwrap_or_default())),
            Err(why) => return Err(why),
        };
        self.declare_made(before)?;
        Ok(made)
    }

    /// The copies of functions from [before] on, made while another is translated, are declared as the others were (declare_all).
    pub fn declare_made(&mut self, before: usize) -> Res<()> {
        for f in before..self.functions.len() {
            let outer = std::mem::replace(&mut self.env, self.functions[f].env.clone());
            let decl = self.functions[f].decl;
            let params = self.params(&decl.params);
            let ret = self.function_result(decl, decl.span);
            self.env = outer;
            (self.functions[f].params, self.functions[f].ret) = (params?, ret?);
        }
        Ok(())
    }

    /// `new Box(3)`: the class that is needed here, else the copy that the arguments of the constructor say.
    pub fn inferred_class(&mut self, e: &'a NewExpression<'a>, name: &str, want: Option<&Type>) -> Res<ClassRef> {
        let Some((base, Template::Class(c))) = self.template(name, e.span) else { return self.fail(e.span, "new is for a class of this file") };
        if let Some(Type::Ref(wanted)) = want.map(Type::sure)
            && std::ptr::eq(self.classes[wanted.id].decl, c)
        {
            return Ok(wanted.clone());
        }
        let constructor = c.body.body.iter().find_map(|m| match m {
            ClassElement::MethodDefinition(m) if m.kind == MethodDefinitionKind::Constructor => Some(&m.value.params),
            _ => None,
        });
        let parameters = c.type_parameters.as_ref().map_or(&[][..], |p| p.params.as_slice());
        let Some(params) = constructor else { return self.fail(e.span, format!("new {name}<..>: the types are written out")) };
        let types = self.infer(e.span, name, &base, parameters, &[], params, &e.arguments)?;
        match self.copy_for(&base, types, e.span) {
            Ok(Instance::Class(c)) => Ok(c),
            Err(why) => Err(why),
            _ => self.fail(e.span, format!("new {name}<..>: the types are written out")),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "the parts of one call")]
    fn infer(&mut self, at: Span, name: &str, base: &str, parameters: &'a [TSTypeParameter<'a>], callees: &[&'a str], params: &'a FormalParameters<'a>, given: &'a [Argument<'a>]) -> Res<Vec<Option<Type>>> {
        // the same place in the same copy: a call inside another's arguments is looked at once
        let mut around: Vec<_> = self.env.clone().iter().map(|(n, t)| format!("{n}={}", self.types.show(t))).collect();
        around.sort();
        let key = (at.start, format!("{base} {}", around.join(" ")));
        if let Some(known) = self.inferred.get(&key) {
            return Ok(known.clone());
        }
        let names: Vec<_> = parameters.iter().map(|p| p.name.name.as_str()).filter(|n| !callees.contains(n)).collect();
        // of a generic method: what the types of its class are is known
        let mut wanted = Wanted { names, found: HashMap::new() };
        if let Some(Some(class)) = self.methods_of.get(base).copied() {
            let env = self.classes[class].env.clone();
            for (&name, ty) in env.iter().filter(|(n, _)| !parameters.iter().any(|p| p.name.name == **n)) {
                wanted.names.push(name);
                wanted.found.insert(name, ty.clone());
            }
        }
        let mut pairs: Vec<_> = params.items.iter().zip(given).filter_map(|(p, a)| Some((&p.type_annotation.as_ref()?.type_annotation, strip(a.as_expression()?)))).collect();
        // an array that is written out: each of its places
        let mut n = 0;
        while let Some(&(said, e)) = pairs.get(n) {
            if let (TSType::TSArrayType(of), Expression::ArrayExpression(a)) = (self.through(said), e) {
                pairs.extend(a.elements.iter().filter_map(|e| Some((&of.element_type, strip(e.as_expression()?)))));
                pairs.remove(n);
            } else {
                n += 1;
            }
        }
        let is_function = |e: &Expression| matches!(e, Expression::ArrowFunctionExpression(_));
        // what has a type of its own, then the functions written here, then the numbers written out
        for round in 0..3 {
            for &(said, e) in &pairs {
                if round != if is_function(e) { 1 } else if is_literal(e) { 2 } else { 0 } || matches!(e, Expression::NullLiteral(_)) {
                    continue;
                }
                // `f: F`, F a function type: what the function type says
                let said = match self.through(said) {
                    TSType::TSTypeReference(r) if r.type_arguments.is_none() => {
                        let of = self.src.text_of(r.span);
                        parameters.iter().find(|p| p.name.name.as_str() == of && callees.contains(&of)).and_then(|p| p.constraint.as_ref()).unwrap_or(said)
                    }
                    _ => said,
                };
                if !self.asks(said, &wanted) {
                    continue;
                }
                match e {
                    Expression::ArrowFunctionExpression(f) => self.from_function(said, f, &mut wanted)?,
                    _ => {
                        let ty = self.looked_at(|c| Ok(c.expr(e, None)?.ty))?;
                        self.unify(said, &ty, &mut wanted);
                    }
                }
            }
        }
        let mut out = Vec::new();
        for p in parameters {
            let one = p.name.name.as_str();
            let found = wanted.found.remove(one);
            if found.is_none() && p.default.is_none() && !callees.contains(&one) {
                return self.fail(at, format!("{name}<..>: {one} is not found from what is given: the types are written out"));
            }
            out.push(found);
        }
        self.inferred.insert(key, out.clone());
        Ok(out)
    }

    /// Whether [t] names a type that is not found yet.
    fn asks(&self, t: &'a TSType<'a>, wanted: &Wanted<'a>) -> bool {
        struct Names<'n, 'a>(&'n Wanted<'a>, bool);
        impl<'a> oxc_ast_visit::Visit<'a> for Names<'_, 'a> {
            fn visit_identifier_reference(&mut self, i: &IdentifierReference<'a>) {
                self.1 |= self.0.names.contains(&i.name.as_str()) && !self.0.found.contains_key(i.name.as_str());
            }
        }
        let mut names = Names(wanted, false);
        oxc_ast_visit::Visit::visit_ts_type(&mut names, t);
        names.1
    }

    /// Writes something to have its type, and forgets what was written.
    fn looked_at<T>(&mut self, look: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let frames = self.frames.clone();
        let (closures, types, names, sites, functions) = (self.closures.len(), self.closure_types.len(), self.closure_names.len(), self.sites.len(), self.functions.len());
        let (awaiting, wrapped, caught, throws) = (self.awaiting.clone(), self.wrapped.clone(), self.module.caught.clone(), self.throws);
        let done = look(self);
        self.frames = frames;
        self.closures.truncate(closures);
        self.closure_types.truncate(types);
        self.closure_names.truncate(names);
        self.sites.truncate(sites);
        self.functions.truncate(functions);
        self.function_ids.retain(|_, f| *f < functions);
        self.shapes.retain(|f| *f < functions);
        (self.awaiting, self.wrapped, self.module.caught, self.throws) = (awaiting, wrapped, caught, throws);
        done
    }

    /// An arrow function given for `(x: T) => U`: U is what it gives, once what it takes is known.
    fn from_function(&mut self, said: &'a TSType<'a>, f: &'a ArrowFunctionExpression<'a>, wanted: &mut Wanted<'a>) -> Res<()> {
        let mut said = self.through(said);
        if let TSType::TSTypeReference(r) = said
            && let Some([of]) = r.type_arguments.as_ref().map(|t| t.params.as_slice())
            && self.src.text_of(r.type_name.span()) == "Closure"
        {
            said = self.through(of);
        }
        let TSType::TSFunctionType(ty) = said else { return Ok(()) };
        for (p, mine) in ty.params.items.iter().zip(&f.params.items) {
            if let (Some(p), Some(mine)) = (&p.type_annotation, &mine.type_annotation) {
                let mine = self.type_of(&mine.type_annotation)?;
                self.unify(&p.type_annotation, &mine, wanted);
            }
        }
        if !self.asks(&ty.return_type.type_annotation, wanted) {
            return Ok(());
        }
        let ret = match &f.return_type {
            Some(t) => self.ret_of(&t.type_annotation)?,
            None => {
                let mut params = Vec::new();
                for p in &ty.params.items {
                    let Some(t) = &p.type_annotation else { return Ok(()) };
                    if self.asks(&t.type_annotation, wanted) {
                        return Ok(());
                    }
                    let mut env = (*self.env).clone();
                    env.extend(wanted.found.iter().map(|(n, t)| (*n, t.clone())));
                    let outer: Env = std::mem::replace(&mut self.env, Rc::new(env));
                    let ty = self.type_of(&t.type_annotation);
                    self.env = outer;
                    params.push(ty?);
                }
                let signature = Signature { params, ret: Type::Void, outer: None };
                self.looked_at(|c| {
                    let params = c.closure_params(f, Some(&signature))?;
                    let mut frame = Frame::new(&["env.in", "env"], None, None);
                    c.open_params(&mut frame, &params, true, &mut Vec::new());
                    c.frames.push(frame);
                    Ok(c.closure_body(f, None)?.1)
                })?
            }
        };
        self.unify(&ty.return_type.type_annotation, &ret, wanted);
        Ok(())
    }

    /// [said], a type of the generic, held against [given]: what its names stand for. What does not fit is told of by the call itself.
    fn unify(&mut self, said: &'a TSType<'a>, given: &Type, wanted: &mut Wanted<'a>) {
        match self.through(said) {
            TSType::TSParenthesizedType(p) => self.unify(&p.type_annotation, given, wanted),
            TSType::TSTypeOperatorType(o) => self.unify(&o.type_annotation, given, wanted),
            TSType::TSUnionType(u) => {
                if let [TSType::TSNullKeyword(_), other] | [other, TSType::TSNullKeyword(_)] = u.types.as_slice() {
                    self.unify(other, &given.sure().number_in().clone(), wanted);
                }
            }
            TSType::TSArrayType(a) => {
                if let Type::Array(e) = given.sure()
                    && e.pack.is_none()
                {
                    self.unify(&a.element_type, &e.ty, wanted);
                }
            }
            TSType::TSFunctionType(f) => {
                if let Type::Fn(s) | Type::Bare(s) = given.sure() {
                    for (p, ty) in f.params.items.iter().zip(&s.params) {
                        if let Some(p) = &p.type_annotation {
                            self.unify(&p.type_annotation, ty, wanted);
                        }
                    }
                    self.unify(&f.return_type.type_annotation, &s.ret, wanted);
                }
            }
            TSType::TSTypeReference(r) => {
                let name = self.src.text_of(r.type_name.span());
                let Some(types) = r.type_arguments.as_ref().map(|t| t.params.as_slice()) else {
                    if let Some(one) = wanted.names.iter().copied().find(|n| *n == name)
                        && !matches!(given, Type::Null | Type::Never | Type::Void)
                    {
                        wanted.found.entry(one).or_insert_with(|| given.clone());
                    }
                    return;
                };
                if let ("Closure" | "Array", [of]) = (name, types) {
                    match given.sure() {
                        Type::Array(e) if name == "Array" && e.pack.is_none() => self.unify(of, &e.ty.clone(), wanted),
                        Type::Fn(_) | Type::Bare(_) if name == "Closure" => self.unify(of, given, wanted),
                        _ => {}
                    }
                    return;
                }
                let Some((_, template)) = self.template(name, r.span) else { return };
                let Some((parameters, env)) = self.copy_of(template, given.sure()) else { return };
                for (p, said) in parameters.iter().zip(types) {
                    if let Some(ty) = env.get(p.name.name.as_str()) {
                        self.unify(said, ty, wanted);
                    }
                }
            }
            _ => {}
        }
    }

    /// The copy of [template] that a value of the type [given] is: the class itself, a base of it, or an interface that one implements.
    fn copy_of(&self, template: Template<'a>, given: &Type) -> Option<(&'a [TSTypeParameter<'a>], Env<'a>)> {
        fn list<'a>(p: &'a Option<oxc_allocator::Box<'a, TSTypeParameterDeclaration<'a>>>) -> &'a [TSTypeParameter<'a>] {
            p.as_ref().map_or(&[][..], |p| p.params.as_slice())
        }
        match (template, given) {
            (Template::Class(decl), Type::Ref(c)) => {
                let found = self.bases(c.id).find(|&b| std::ptr::eq(self.classes[b].decl, decl))?;
                Some((list(&decl.type_parameters), self.classes[found].env.clone()))
            }
            (Template::Interface(decl), Type::Ref(_) | Type::Interface(_)) => {
                let fits = |i: usize| match given {
                    Type::Ref(c) => self.implements(c.id, i),
                    Type::Interface(mine) => self.is_interface_under(mine.id, i),
                    _ => false,
                };
                let found = (0..self.interfaces.len()).find(|&i| std::ptr::eq(self.interfaces[i].decl, decl) && fits(i))?;
                Some((list(&decl.type_parameters), self.interfaces[found].env.clone()))
            }
            _ => None,
        }
    }
}

/// What `copy_for` says where no new class is made any more (generics.rs), and further readings brought no end.
pub const NOT_MADE: &str = "one copy asks for the next, and they have no end";

//! A generic function whose type parameter is a function type (`F extends (x: T) => void`): one copy for each function it is
//! given, as there is one for each type. In the copy a call of `f` is a call of that function by name: no object, no call_ref.
//! What an arrow function takes from around it is handed to the copy as parameters, which the copy hands to the function
//! (lambda lifting). A variable that the arrow function assigns is in a cell as for any closure (variables.rs): the function
//! around makes that cell once, and it is the cell that is handed on.
//!
//! A value of type `F` is called, or given to another such generic. It is not kept: a field, an array, a variable or a result
//! needs `Closure<..>`.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Frame, FunctionDecl, Value};
use crate::generics::{Env, Instance};
use crate::source::Res;
use crate::syntax::strip;
use crate::types::{Callee, Signature, Type};

const KEEP: &str = "it is called, or given to another function with `F extends (..) => ..`. Use Closure<…> to keep a function";

impl<'a> Compiler<'a> {
    pub fn callee_parameters(&self, f: &'a Function<'a>) -> Vec<&'a str> {
        let list = f.type_parameters.as_ref().map_or(&[][..], |p| p.params.as_slice());
        list.iter().filter(|p| self.is_callee(p)).map(|p| p.name.name.as_str()).collect()
    }

    pub fn is_callee(&self, p: &'a TSTypeParameter<'a>) -> bool {
        matches!(p.constraint.as_ref().map(|t| self.through(t)), Some(TSType::TSFunctionType(_)))
    }

    /// The function that [name] is in the copy being written, and the locals that hold what it takes.
    fn callee_named(&mut self, name: &str, at: Span) -> Res<Option<(Rc<Callee>, Vec<String>)>> {
        let depth = self.frames.len();
        for (i, frame) in self.frames.iter().enumerate().rev() {
            if frame.scopes.iter().any(|s| s.contains_key(name)) {
                return Ok(None);
            }
            if let Some(found) = frame.callees.get(name) {
                if i + 1 != depth {
                    return self.fail(at, format!("{name} is a function given as a type parameter, and a closure does not take it: {KEEP}"));
                }
                return Ok(Some(found.clone()));
            }
        }
        Ok(None)
    }

    /// `f(x)` where `f: F`: the call of the function this copy is for.
    pub fn call_callee(&mut self, e: &'a CallExpression<'a>, name: &'a str) -> Res<Option<Value>> {
        let Some((callee, held)) = self.callee_named(name, e.span)? else { return Ok(None) };
        let mut args = self.arg_list(e.span, callee.signature.params.iter(), &e.arguments)?;
        args.extend(held.iter().map(|l| format!("(local.get ${l})")));
        Ok(Some(Value { code: format!("(call ${} {})", callee.wat, args.join(" ")), ty: callee.signature.ret.clone() }))
    }

    /// `f` where a value is needed: there is none.
    pub fn refuse_kept(&mut self, name: &str, at: Span) -> Res<()> {
        if self.callee_named(name, at)?.is_some() {
            return self.fail(at, format!("{name} is a function given as a type parameter: {KEEP}"));
        }
        Ok(())
    }

    /// A call of a generic that has such parameters: the copy for what is given here.
    pub fn call_specialised(&mut self, e: &'a CallExpression<'a>, base: usize) -> Res<Option<Value>> {
        let decl = self.functions[base].decl;
        let names = self.callee_parameters(decl);
        if names.is_empty() {
            return Ok(None);
        }
        let (base_name, base_env, base_params) = (self.functions[base].name.clone(), self.functions[base].env.clone(), self.functions[base].params.clone());
        let this = self.functions[base].this.clone();
        let mut env = (*base_env).clone();
        let mut keys = Vec::new();
        for (i, p) in decl.params.items.iter().enumerate() {
            let said = p.type_annotation.as_ref().map(|a| &a.type_annotation);
            let Some(TSType::TSTypeReference(r)) = said else { continue };
            let TSTypeName::IdentifierReference(type_name) = &r.type_name else { continue };
            let Some(&parameter) = names.iter().find(|n| **n == type_name.name.as_str()) else { continue };
            let Some(Type::Bare(wanted) | Type::Fn(wanted)) = base_params.get(i).map(|p| p.ty.clone()) else { continue };
            let Some(given) = e.arguments.get(i) else { return self.fail(e.span, format!("{} arguments are needed", decl.params.items.len())) };
            let given = strip(self.argument(given)?);
            let (callee, code) = match given {
                Expression::ArrowFunctionExpression(arrow) => self.lifted(arrow, &wanted)?,
                Expression::Identifier(id) => match self.callee_named(id.name.as_str(), id.span)? {
                    Some((callee, held)) => (callee, held.iter().map(|l| format!("(local.get ${l})")).collect::<Vec<_>>().join(" ")),
                    None if self.find(id.name.as_str())?.is_none() && self.unique(id.name.as_str(), id.span).is_some_and(|n| self.function_ids.contains_key(&n)) => {
                        (self.callee_function(id, &wanted)?, String::new())
                    }
                    None => self.held_function(given, &wanted)?,
                },
                other => self.held_function(other, &wanted)?,
            };
            if env.get(parameter).is_some_and(|t| !matches!(t, Type::Bare(_) | Type::Fn(_)) &&!t.is_same(&Type::Callee(callee.clone()))) {
                return self.fail(given.span(), format!("{parameter} is one function in a call"));
            }
            keys.push(callee.wat.clone());
            env.insert(parameter, Type::Callee(callee));
            self.callee_args.insert(e.arguments[i].span().start, code);
        }
        if keys.is_empty() {
            return Ok(None);
        }
        let name: Rc<str> = format!("{base_name}@{}", keys.join("@")).into();
        let id = match self.function_ids.get(&name) {
            Some(&id) => id,
            None => {
                let env: Env = Rc::new(env);
                let outer = std::mem::replace(&mut self.env, env.clone());
                let params = self.params(&decl.params);
                let ret = self.function_result(decl, decl.span);
                self.env = outer;
                self.new_function(FunctionDecl { name: name.clone(), decl, env, generic: true, from: None, this, exported: None, params: params?, ret: ret? })
            }
        };
        let (params, ty) = (self.functions[id].params.clone(), self.functions[id].ret.clone());
        if matches!(ty, Type::Callee(_)) {
            return self.fail(e.span, format!("a function given as a type parameter is not the result: {KEEP}"));
        }
        let args = self.given(e.span, &params, &e.arguments)?;
        let after = if matches!(ty, Type::Never) { " (unreachable)" } else { "" };
        Ok(Some(Value { code: format!("(call ${name} {}){after}", args.join(" ")), ty }))
    }

    /// A function given as a type parameter is called by its name, or by its own type: so one that takes null too, or never
    /// gives it, goes where one is asked for that need not take it, or may give it. (A function VALUE has to be written alike.)
    fn check_called(&mut self, at: Span, wanted: &Rc<Signature>, given: &Rc<Signature>) -> Res<()> {
        let wider = wanted.params.len() == given.params.len()
            && wanted.outer.as_ref().map(|o| &o.id) == given.outer.as_ref().map(|o| &o.id)
            && wanted.params.iter().zip(given.params.iter()).all(|(to, from)| to.sure().is_same(from.sure()) && (from.is_opt() || !to.is_opt()))
            && wanted.ret.sure().is_same(given.ret.sure())
            && (wanted.ret.is_opt() || !given.ret.is_opt());
        if wider {
            return Ok(());
        }
        self.check_fits(at, &Type::Bare(wanted.clone()), &Type::Bare(given.clone()))
    }

    /// A function of the top of a file, given by its name.
    fn callee_function(&mut self, id: &'a IdentifierReference<'a>, wanted: &Rc<Signature>) -> Res<Rc<Callee>> {
        let name = id.name.as_str();
        let Some(f) = self.unique(name, id.span).and_then(|n| self.function_ids.get(&n).copied()) else {
            return self.fail(id.span, format!("{name} is no function of this file: a function that is kept is a Closure<…>, and the parameter then says Closure<…>"));
        };
        self.check_handed(self.functions[f].decl, id.span)?;
        let f = &self.functions[f];
        if f.from.is_some() || f.generic || f.params.iter().any(|p| p.default.is_some() || p.named != crate::named::Named::No) {
            return self.fail(id.span, format!("{name} is of another module, has type parameters, or parameters that may be left out: an arrow function around the call is given"));
        }
        let (unique, signature) = (f.name.clone(), Rc::new(Signature { params: f.params.iter().map(|p| p.ty.clone()).collect(), ret: f.ret.clone(), outer: None }));
        self.when_function(&unique, id.span)?;
        self.check_called(id.span, wanted, &signature)?;
        Ok(Rc::new(Callee { wat: unique.to_string(), signature, captures: Vec::new() }))
    }

    /// A function that is a value (a bare reference, a Closure<..>): as `(a) => value(a)` would be. The copy is handed the value,
    /// and the function it calls by name calls the value. Nothing is made.
    fn held_function(&mut self, given: &'a Expression<'a>, wanted: &Rc<Signature>) -> Res<(Rc<Callee>, String)> {
        let v = self.expr(given, None)?;
        let (signature, call) = match &v.ty {
            Type::Fn(s) => {
                let n = self.types.signature(s);
                (s.clone(), (format!("(call_ref $fn.{n}.t (local.get $held)"), format!("(struct.get $clo.{n} $f (local.get $held)))")))
            }
            Type::Bare(s) if s.outer.is_none() => (s.clone(), (format!("(call_ref {}", self.types.bare_type(s)), "(local.get $held))".to_string())),
            _ => return self.fail(given.span(), "a function is needed here: an arrow function, a function by its name, or a function value"),
        };
        self.check_called(given.span(), wanted, &signature)?;
        let id = self.closures.len();
        let wasm = self.types.wasm(&v.ty);
        let heads: Vec<_> = signature.params.iter().enumerate().map(|(i, p)| format!("(param $p{i} {})", self.types.wasm(p))).collect();
        let args: Vec<_> = (0..signature.params.len()).map(|i| format!("(local.get $p{i})")).collect();
        let result = self.types.result(&signature.ret);
        self.closures.push(format!("(func $lambda.{id} {} (param $held {wasm}){result}\n  {} {} {})", heads.join(" "), call.0, args.join(" "), call.1));
        Ok((Rc::new(Callee { wat: format!("lambda.{id}"), signature, captures: vec![wasm] }), v.code))
    }

    /// An arrow function as a function of the module that gets what it takes from around it as its last parameters; and the
    /// code that hands those over.
    fn lifted(&mut self, e: &'a ArrowFunctionExpression<'a>, wanted: &Rc<Signature>) -> Res<(Rc<Callee>, String)> {
        if e.type_parameters.is_some() || e.r#async {
            return self.fail(e.span, "a closure has no type parameters and is not async");
        }
        if e.params.items.len() != wanted.params.len() {
            return self.fail(e.span, format!("the function takes {} parameters here", wanted.params.len()));
        }
        let params = self.closure_params(e, Some(wanted))?;
        let ret = match &e.return_type {
            Some(t) => self.ret_of(&t.type_annotation)?,
            None => wanted.ret.clone(),
        };
        let id = self.closures.len();
        self.closures.push(String::new());
        let mut frame = Frame::new(&[], None, Some(ret.clone()));
        let mut heads = Vec::new();
        let start = self.open_params(&mut frame, &params, true, &mut heads);
        self.frames.push(frame);
        let body = self.closure_body(e, Some(ret));
        let mut me = self.frames.pop().expect("the function's own frame");
        let (code, ret) = body?;
        for c in &me.captures {
            heads.push(format!("(param ${} {})", c.wat, c.wasm));
            let local = format!("(local ${} {})", c.wat, c.wasm);
            me.locals.retain(|l| *l != local);
        }
        let signature = Rc::new(Signature { params: params.into_iter().map(|p| p.ty).collect(), ret, outer: None });
        self.check_called(e.span, wanted, &signature)?;
        self.closures[id] = format!(
            "(func $lambda.{id} {}{}\n  {}\n  {start}\n{code}\n  {})",
            heads.join(" "),
            self.types.result(&signature.ret),
            me.locals.join(" "),
            if signature.ret.is_void() { "" } else { "(unreachable)" },
        );
        let taken: Vec<_> = me.captures.iter().map(|c| format!("(local.get ${})", c.from)).collect();
        let callee = Callee { wat: format!("lambda.{id}"), signature, captures: me.captures.iter().map(|c| c.wasm.clone()).collect() };
        Ok((Rc::new(callee), taken.join(" ")))
    }

    /// The copy of a generic that is only a shape: its function parameters are bare references, and every call makes its own.
    pub fn note_shape(&mut self, made: &Instance, f: &'a Function<'a>) {
        let names = self.callee_parameters(f);
        let given = |p: &FormalParameter| match p.type_annotation.as_ref().map(|a| &a.type_annotation) {
            Some(TSType::TSTypeReference(r)) => matches!(&r.type_name, TSTypeName::IdentifierReference(n) if names.contains(&n.name.as_str())),
            _ => false,
        };
        if let Instance::Function(id) = made
            && f.params.items.iter().any(given)
        {
            self.shapes.insert(*id);
        }
    }
}

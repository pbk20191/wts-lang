//! `async` and `await`, with the feature `jspi` only (JavaScript Promise Integration). The engine stops and goes on: the module has no
//! instruction for it, no state machine, no object of a Promise. An async function is a plain function that gives T, and `await f(x)`
//! is `call $f`. What makes them async is outside: JavaScript puts `new WebAssembly.Suspending(load)` in the imports for a function that
//! is declared to give a `Promise<T>`, and calls `WebAssembly.promising(exports.run)` for an export that is async.
//!
//! So a Promise is no value here: `await` stands before the call itself, and a call of an async function without it is refused. An
//! await of an async function of ours is a call: nothing runs beside it.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::syntax::strip;
use crate::types::Type;

/// `Promise<T>`: T.
pub fn promised<'a>(t: &'a TSType<'a>) -> Option<&'a TSType<'a>> {
    let TSType::TSTypeReference(r) = t else { return None };
    match (&r.type_name, r.type_arguments.as_ref()?.params.as_slice()) {
        (TSTypeName::IdentifierReference(name), [of]) if name.name == "Promise" => Some(of),
        _ => None,
    }
}

/// Whether a call of it is awaited: `async`, or of another module and declared to give a Promise.
pub fn is_async(f: &Function) -> bool {
    f.r#async || (f.body.is_none() && f.return_type.as_ref().is_some_and(|t| promised(&t.type_annotation).is_some()))
}

impl<'a> Compiler<'a> {
    /// What a function gives: T of `Promise<T>` where it is async.
    pub fn function_result(&mut self, f: &'a Function<'a>, at: Span) -> Res<Type> {
        if !is_async(f) {
            return self.result_type(f.return_type.as_deref(), at);
        }
        self.needs_feature(&["jspi"], if f.r#async { "an async function" } else { "a Promise of another module" }, at)?;
        match f.return_type.as_ref().and_then(|t| promised(&t.type_annotation)) {
            Some(t) if !f.generator => self.ret_of(t),
            _ => self.fail(at, "an async function says that it gives a Promise<T>: async function f(): Promise<i32>"),
        }
    }

    /// `await f(x)`: the call.
    pub fn await_call(&mut self, a: &'a AwaitExpression<'a>, want: Option<&Type>) -> Res<Value> {
        const HOW: &str = "await stands before a call of an async function, or of one of another module that is declared to give a Promise: await load(3)";
        let Expression::CallExpression(c) = strip(&a.argument) else { return self.fail(a.span, HOW) };
        let open = self.awaiting.len();
        self.awaiting.push(c.span);
        let v = self.expr(&a.argument, want)?;
        if self.awaiting.len() > open {
            return self.fail(a.span, HOW);
        }
        Ok(v)
    }

    /// The call [e] of [f]: awaited where [f] is async.
    pub fn check_awaited(&mut self, e: &'a CallExpression<'a>, f: &Function<'a>) -> Res<()> {
        if !is_async(f) {
            return Ok(());
        }
        match self.awaiting.iter().rposition(|&at| at == e.span) {
            Some(at) => {
                self.awaiting.remove(at);
                Ok(())
            }
            None => self.fail(e.span, format!("{} is async: await stands before the call. A Promise is no value here", self.src.text_of(e.callee.span()))),
        }
    }

    /// An async function is called, not handed on: the type of a function does not say that it is one.
    pub fn check_handed(&self, f: &Function<'a>, at: Span) -> Res<()> {
        if is_async(f) { self.fail(at, format!("{} is async: it is called with await, not handed on", self.src.text_of(at))) } else { Ok(()) }
    }
}

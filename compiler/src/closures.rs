//! Names of the function being written, and closures: an arrow function is a struct with the function first; what it takes
//! from around it are the fields after, by value.

use std::collections::HashMap;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Capture, Compiler, Frame, Local, Param, Value};
use crate::named::Named;
use crate::source::Res;
use crate::syntax::single_name;
use crate::types::{Signature, Type};

/// `wtsc closures`: every function type is read as a closure (as all were once), and which of them hold something is noted.
pub static COLLECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What `fn_flows` names beside the address of a signature: a place in the text, the number of a signature.
pub const AT: u64 = 1 << 62;
pub const SIGNATURE: u64 = 1 << 61;

/// A value of the type [from] goes where [to] is: the two function types are of one kind, and so are those in them.
pub fn flow(flows: &mut Vec<(u64, u64)>, to: &Type, from: &Type) {
    match (to, from) {
        (Type::Fn(a), Type::Fn(b)) if !Rc::ptr_eq(a, b) => {
            flows.push((Rc::as_ptr(a) as u64, Rc::as_ptr(b) as u64));
            a.params.iter().zip(&b.params).for_each(|(a, b)| flow(flows, a, b));
            flow(flows, &a.ret, &b.ret);
        }
        (Type::Array(a), Type::Array(b)) => flow(flows, &a.ty, &b.ty),
        _ => {}
    }
}

pub fn collects() -> bool {
    COLLECT.load(std::sync::atomic::Ordering::Relaxed)
}

/// `wtsc closures <sources> [--write]`: the function types that are given a function which takes from around it, somewhere in the
/// program: `Closure<` and `>` are written around each. The others stay bare. By signature: all function types of one signature
/// are one Wasm type, so one closure among them makes them all closures.
pub fn fix(sources: &[std::path::PathBuf], modules: &crate::files::ModuleTable, write: bool) -> Result<(), String> {
    COLLECT.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::vobject::COLLECT.store(true, std::sync::atomic::Ordering::Relaxed);
    let (places, bare) = crate::compiler::with_classes(sources, modules, false, |compiler| {
        compiler.module("closures")?;
        // what is a closure: a function that takes from around it, a type that says Closure<..> already; and whatever such a
        // value goes to or comes from, since one variable holds one kind
        let flows = compiler.fn_flows.borrow().clone();
        let mut closed: std::collections::HashSet<u64> = compiler.fn_roots.clone();
        closed.extend(compiler.fn_spans.iter().filter(|s| s.2).map(|s| AT | u64::from(s.0.start)));
        loop {
            let before = closed.len();
            for (a, b) in &flows {
                if closed.contains(a) || closed.contains(b) {
                    closed.insert(*a);
                    closed.insert(*b);
                }
            }
            if closed.len() == before {
                break;
            }
        }
        let wrapped: std::collections::HashSet<u32> = compiler.fn_spans.iter().filter(|s| s.2).map(|s| s.0.start).collect();
        let mut spans: Vec<Span> = compiler.fn_spans.iter().filter(|s| !wrapped.contains(&s.0.start)).map(|s| s.0).collect();
        spans.sort_unstable_by_key(|s| (s.start, s.end));
        spans.dedup();
        let all = spans.len();
        spans.retain(|s| closed.contains(&(AT | u64::from(s.start))));
        let mut places = Vec::new();
        for span in &spans {
            let file = compiler.src.file_at(*span);
            let base = compiler.src.files[file].1;
            for (at, what) in [(span.start, "Closure<"), (span.end, ">")] {
                places.push((compiler.files[file].path.clone(), at as usize - base, compiler.src.place(Span::new(at, at)), what));
            }
        }
        Ok((places, all - spans.len()))
    })?;
    for (_, _, place, what) in places.iter().filter(|p| p.3 == "Closure<") {
        println!("{place}: {what}");
    }
    eprintln!("{} function types are closures now, {bare} stay bare", places.len() / 2);
    if write {
        // from the end of each file, so that the places before stay where they are
        let mut places = places;
        places.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        for (path, at, _, what) in places.iter().rev() {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            if *at > text.len() {
                continue; // of a declaration that was written into the file's text here, not in the file
            }
            std::fs::write(path, format!("{}{what}{}", &text[..*at], &text[*at..])).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

impl<'a> Frame<'a> {
    pub fn new(names: &[&str], class: Option<usize>, ret: Option<Type>) -> Self {
        Frame { scopes: vec![HashMap::new()], names: names.iter().map(|n| n.to_string()).collect(), class, ret, ..Frame::default() }
    }

    /// A name for a local that the function does not have yet: `x`, `x.1`, `x.2` ..
    pub fn unique(&mut self, name: &str) -> String {
        let mut wat = name.to_string();
        let mut i = 1;
        while !self.names.insert(wat.clone()) {
            wat = format!("{name}.{i}");
            i += 1;
        }
        wat
    }

    pub fn next(&mut self) -> usize {
        self.counter += 1;
        self.counter - 1
    }
}

impl<'a> Compiler<'a> {
    pub fn frame(&mut self) -> &mut Frame<'a> {
        self.frames.last_mut().expect("a function is being written")
    }

    /// A local of the function that is being written.
    pub fn add_to_function(&mut self, wat: &str, wasm: &str) {
        self.add_local(self.frames.len() - 1, wat, wasm);
    }

    pub fn new_name(&mut self, name: &str) -> String {
        self.frame().unique(name)
    }

    fn add_local(&mut self, depth: usize, wat: &str, wasm: &str) {
        self.frames[depth].locals.push(format!("(local ${wat} {wasm})"));
    }

    /// [at]: the name in the text.
    pub fn declare(&mut self, name: &'a str, ty: Type, constant: bool, at: Span) -> Res<Local> {
        if matches!(ty, Type::Tuple(_)) {
            return self.fail(at, format!("{name} would hold several values: take them apart, const [a, b] = f()"));
        }
        let cell = self.cells.has(at.start);
        if cell && self.cells.is_loop_head(at.start) {
            return self.fail(at, format!("{name} is counted by the loop and taken by a closure: the closure takes a const of the loop's body (const at = {name};)"));
        }
        let wat = self.frame().unique(name);
        let local = Local { wat, ty, constant, fixed: !self.cells.is_assigned(at.start), cell };
        let wasm = self.local_type(&local);
        self.add_local(self.frames.len() - 1, &local.wat, &wasm);
        let scope = self.frame().scopes.last_mut().expect("a scope is open");
        if scope.insert(name, local.clone()).is_some() {
            return self.fail(at, format!("{name} is declared twice"));
        }
        Ok(local)
    }

    /// A local of the tool's own.
    pub fn temp(&mut self, ty: &Type) -> String {
        let wasm = self.types.wasm(ty);
        self.typed_temp(&wasm)
    }

    pub fn typed_temp(&mut self, wasm: &str) -> String {
        let n = self.frame().next();
        let wat = self.frame().unique(&format!("t.{n}"));
        self.add_local(self.frames.len() - 1, &wat, wasm);
        wat
    }

    pub fn find(&mut self, name: &'a str) -> Res<Option<Local>> {
        self.find_from(name, self.frames.len() - 1)
    }

    /// A name of this function, or of one around it. Then it is taken into the closure: the value, or the cell of what changes.
    fn find_from(&mut self, name: &'a str, depth: usize) -> Res<Option<Local>> {
        if let Some(l) = self.frames[depth].scopes.iter().rev().find_map(|s| s.get(name)) {
            return Ok(Some(l.clone()));
        }
        if depth == 0 {
            return Ok(None);
        }
        let Some(up) = self.find_from(name, depth - 1)? else { return Ok(None) };
        let wat = self.frames[depth].unique(name);
        let wasm = self.local_type(&up);
        self.add_local(depth, &wat, &wasm);
        self.frames[depth].captures.push(Capture { wat: wat.clone(), wasm, from: up.wat.clone() });
        // a count goes with its view
        if let Some(count) = self.frames[depth - 1].counts.get(&up.wat).cloned() {
            let count = match count.strip_prefix("(local.get $").and_then(|c| c.strip_suffix(')')) {
                Some(from) => {
                    let own = self.frames[depth].unique(from);
                    self.add_local(depth, &own, "i32");
                    self.frames[depth].captures.push(Capture { wat: own.clone(), wasm: "i32".into(), from: from.into() });
                    format!("(local.get ${own})")
                }
                None => count,
            };
            self.frames[depth].counts.insert(wat.clone(), count);
        }
        let mine = Local { wat, ..up };
        self.frames[depth].scopes[0].insert(name, mine.clone());
        Ok(Some(mine))
    }

    pub fn closure(&mut self, e: &'a ArrowFunctionExpression<'a>, want: Option<&Type>) -> Res<Value> {
        if e.type_parameters.is_some() || e.r#async {
            return self.fail(e.span, "a closure has no type parameters and is not async");
        }
        // what is asked for: an object (Closure<..>), a bare reference, or nothing said: then bare where it takes nothing from around it
        let (want, closed) = match want {
            Some(Type::Fn(s)) => (Some(s.clone()), Some(true)),
            Some(Type::Bare(s)) => (Some(s.clone()), Some(false)),
            _ => (None, None),
        };
        let outer = want.as_ref().and_then(|s| s.outer.clone());
        let closed = if collects() { Some(true) } else { closed };
        let wanted = want.clone();
        let params = self.closure_params(e, want.as_deref())?;
        let ret = match &e.return_type {
            Some(t) => {
                let said = self.ret_of(&t.type_annotation)?;
                // `(): P => ..` given where `() => P | null` is asked for: its result is the wider one, as the function
                // type of Wasm has it (the two are not one type there)
                Some(match want.as_ref().map(|s| &s.ret) {
                    Some(wide @ Type::Opt(inner)) if inner.is_same(&said) => wide.clone(),
                    _ => said,
                })
            }
            None => want.map(|s| s.ret.clone()),
        };

        let id = self.closures.len();
        self.closures.push(String::new()); // its place: those inside it come after
        let mut frame = Frame::new(&["env.in", "env"], None, ret.clone());
        let mut heads = Vec::new();
        let start = self.open_params(&mut frame, &params, true, &mut heads);
        self.frames.push(frame);
        let (code, ret) = self.closure_body(e, ret)?;
        let me = self.frames.pop().expect("the closure's own frame");

        self.closure_names.push(format!("$lambda.{id}"));
        if closed != Some(true) && me.captures.is_empty() {
            // a function and no more: what a top-level function is
            let signature = Rc::new(Signature { params: params.into_iter().map(|p| p.ty).collect(), ret, outer });
            let ty = self.types.bare_type(&signature);
            let text = format!(
                "(func $lambda.{id} {}{}\n  {}\n  {start}\n{code}\n  {})",
                heads.join(" "),
                self.types.result(&signature.ret),
                me.locals.join(" "),
                if signature.ret.is_void() { "" } else { "(unreachable)" },
            );
            self.closures[id] = crate::foreign::typed_function(&text, &ty, signature.outer.as_deref());
            return Ok(Value { code: format!("(ref.func $lambda.{id})"), ty: Type::Bare(signature) });
        }
        if closed == Some(false) {
            let taken: Vec<_> = me.captures.iter().map(|c| c.from.as_str()).collect();
            return self.fail(e.span, format!("the function takes {} from around it: a bare function takes nothing. Its type is then Closure<(..) => ..>, an object that holds what is taken", taken.join(", ")));
        }
        let signature = Rc::new(Signature { params: params.into_iter().map(|p| p.ty).collect(), ret, outer: None });
        let n = self.types.signature(&signature);
        if collects() {
            let at = Rc::as_ptr(&signature) as u64;
            self.fn_keep.push(signature.clone());
            if let Some(wanted) = &wanted {
                self.fn_flows.borrow_mut().push((Rc::as_ptr(wanted) as u64, at));
            }
            if !me.captures.is_empty() {
                self.fn_roots.insert(at);
            }
        }
        let made = self.write_environment(id, n, &me.captures);
        let open = if me.captures.is_empty() {
            String::new()
        } else {
            let sets: Vec<_> = me.captures.iter().enumerate().map(|(i, c)| format!("(local.set ${} (struct.get $env.{id} $c{i} (local.get $env)))", c.wat)).collect();
            format!("(local.set $env (ref.cast (ref null $env.{id}) (local.get $env.in))) {}", sets.join(" "))
        };
        let env_local = if me.captures.is_empty() { String::new() } else { format!("(local $env (ref null $env.{id}))") };
        self.closures[id] = format!(
            "(func $lambda.{id} (type $fn.{n}.t) (param $env.in (ref null $clo.{n})) {}{}\n  {env_local} {}\n  {open}{start}\n{code}\n  {})",
            heads.join(" "),
            self.types.result(&signature.ret),
            me.locals.join(" "),
            if signature.ret.is_void() { "" } else { "(unreachable)" },
        );
        Ok(Value { code: made, ty: Type::Fn(signature) })
    }

    pub fn closure_params(&mut self, e: &'a ArrowFunctionExpression<'a>, want: Option<&Signature>) -> Res<Vec<Param<'a>>> {
        if let Some(rest) = &e.params.rest {
            return self.fail(rest.span, "a parameter with ... is not in the subset: each call would make an array that is not seen. Take the array: a: i32[]");
        }
        let mut params = Vec::new();
        for (i, p) in e.params.items.iter().enumerate() {
            let Some(name) = single_name(&p.pattern) else { return self.fail(p.span, "one name a declaration") };
            let ty = match (&p.type_annotation, want.and_then(|s| s.params.get(i))) {
                (None, Some(t)) => t.clone(),
                (written, _) => self.type_at(written.as_deref(), p.span)?,
            };
            if p.optional || p.initializer.is_some() {
                return self.fail(p.span, "a closure is given all its parameters");
            }
            params.push(Param { name, ty, at: p.pattern.span(), default: None, named: Named::No });
        }
        Ok(params)
    }

    /// The code of the body, and the type of the result: that of the expression where nothing says it.
    pub fn closure_body(&mut self, e: &'a ArrowFunctionExpression<'a>, ret: Option<Type>) -> Res<(String, Type)> {
        let body = match &e.body {
            ArrowFunctionBody::FunctionBody(body) => {
                let Some(ret) = ret else { return self.fail(e.span, "the type of the result is needed here") };
                return Ok((self.function_body(body)?, ret));
            }
            other => other.as_expression().expect("a body is a block or an expression"),
        };
        let v = self.expr(body, ret.as_ref().filter(|r| !r.is_void()))?;
        let ret = ret.unwrap_or_else(|| v.ty.clone());
        self.frame().ret = Some(ret.clone());
        if ret.is_void() {
            let code = if v.ty.is_void() { v.code } else { format!("(drop {})", v.code) };
            return Ok((code, ret));
        }
        self.check_returned(body.span(), &ret, &v.ty)?;
        Ok((format!("(return {})", v.code), ret))
    }

    /// The type that holds what the closure takes, when it takes something; and the code that makes the closure.
    fn write_environment(&mut self, id: usize, n: usize, captures: &[Capture]) -> String {
        if captures.is_empty() {
            // it holds nothing: one object, made when the module starts
            self.closures.push(format!("(global $lambda.{id}.closure (ref $clo.{n}) (struct.new $clo.{n} (ref.func $lambda.{id})))"));
            return format!("(global.get $lambda.{id}.closure)");
        }
        let fields: Vec<_> = captures.iter().enumerate().map(|(i, c)| format!("(field $c{i} {})", c.wasm)).collect();
        self.closure_types.push(format!("  (type $env.{id} (sub final $clo.{n} (struct (field $f (ref $fn.{n}.t)) {})))", fields.join(" ")));
        let taken: Vec<_> = captures.iter().map(|c| format!("(local.get ${})", c.from)).collect();
        format!("(struct.new $env.{id} (ref.func $lambda.{id}) {})", taken.join(" "))
    }

    pub fn check_returned(&mut self, at: Span, ret: &Type, ty: &Type) -> Res<()> {
        if ty.is_opt() && !ret.accepts_null() && self.fits(ret, ty.sure()) {
            return self.null_given(at, ret, ty);
        }
        if self.fits(ret, ty) {
            return Ok(());
        }
        let why = Self::why_not(ret, ty);
        let (ty, ret) = (self.types.show(ty), self.types.show(ret));
        self.fail(at, format!("{ty} returned where {ret} is needed{why}"))
    }
}

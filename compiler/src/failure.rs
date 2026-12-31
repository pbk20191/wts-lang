//! What stops: `trap` and `assert`, whose codes a table outside the module explains; and exceptions, one tag that carries the object.

use std::fmt::Write;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Final, Value};
use crate::constants::Number;
use crate::source::Res;
use crate::syntax::{single_name, strip};
use crate::types::Type;

/// throw and try need one of the two forms of exceptions.
const EXCEPTIONS: &[&str] = &["exceptions", "exceptionsLegacy"];

/// A place that stops with a code that is known when the module is made.
pub struct Site<'a> {
    at: Span,
    /// None: no number is written there, so it is given one that no other place has.
    code: Option<i32>,
    message: &'a str,
}

fn text<'a>(e: &'a Expression<'a>) -> Option<&'a str> {
    match strip(e) {
        Expression::StringLiteral(s) => s.value.as_str(),
        _ => None,
    }
}

/// Stands in the code for the number that the place at [at] gets when all are known.
fn placeholder(at: Span) -> String {
    format!("<code at {}>", at.start)
}

/// A text as JSON has it.
pub fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => write!(out, "\\u{:04x}", c as u32).expect("a String takes all"),
            c => out.push(c),
        }
    }
    out + "\""
}

impl<'a> Compiler<'a> {
    /// `trap(code, "why")`, `trap("why")`, `assert(condition, code, "why")`, `assert(condition, "why")`.
    pub fn call_failure(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let is_assert = match name {
            "trap" => false,
            "assert" => true,
            _ => return Ok(None),
        };
        let args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        let (condition, rest) = if is_assert { args.split_first().map_or((None, &args[..]), |(c, rest)| (Some(*c), rest)) } else { (None, &args[..]) };
        let (code, message) = match rest {
            [one] => (text(one).is_none().then_some(*one), text(one).unwrap_or_default()),
            [code, message] if text(code).is_none() => match text(message) {
                Some(m) => (Some(*code), m),
                None => return self.fail(message.span(), "the message is a text written out: it goes into the table of codes, not into the module"),
            },
            _ => {
                return self.fail(
                    e.span,
                    format!(
                        "{name} takes {}a code or a message or both: {name}({}3, \"why\")",
                        if is_assert { "a condition and " } else { "" },
                        if is_assert { "ok, " } else { "" }
                    ),
                );
            }
        };
        let test = condition.map(|c| self.condition(c)).transpose()?;
        let stop = self.stop(e.span, code, message)?;
        Ok(Some(match test {
            Some(test) => Value { code: format!("(if (i32.eqz {test}) (then {stop}))"), ty: Type::Void },
            None => Value { code: stop, ty: Type::Never },
        }))
    }

    /// Tells the code to the reporter, when the program declares one, and traps.
    pub fn stop(&mut self, at: Span, code: Option<&'a Expression<'a>>, message: &'a str) -> Res<String> {
        let (known, value) = match code {
            None => (Some(None), format!("(i32.const {})", placeholder(at))),
            Some(e) => match self.constant(e, Some(&Type::I32)) {
                Ok(Number::I32(n)) => (Some(Some(n)), format!("(i32.const {n})")),
                _ => {
                    let v = self.expr(e, Some(&Type::I32))?;
                    self.check_fits(e.span(), &Type::I32, &v.ty)?;
                    if !message.is_empty() {
                        return self.fail(e.span(), "a message is for a code that is known here: a constant");
                    }
                    (None, v.code)
                }
            },
        };
        // a copy of a generic is the same place
        if let Some(code) = known
            && !self.sites.iter().any(|s| s.at == at)
        {
            self.sites.push(Site { at, code, message });
        }
        let reporter = self.functions.iter().find(|f| f.from.as_ref().is_some_and(|f| f.module == "wts" && f.name == "fail"));
        Ok(match reporter {
            Some(f) if matches!(&f.params[..], [p] if matches!(p.ty, Type::I32)) && f.ret.is_void() => format!("(call ${} {value}) (unreachable)", f.name),
            Some(f) => return self.fail(f.decl.span, "the reporter takes the code: function fail(code: i32): void"),
            None if known.is_some() => "(unreachable)".into(),
            None => format!("(drop {value}) (unreachable)"),
        })
    }

    /// Gives the places without a number theirs, from 1 on in the order of the source; [module] with them in it.
    pub fn number_sites(&mut self, mut module: String) -> String {
        self.sites.sort_by_key(|s| s.at.start);
        let taken: Vec<_> = self.sites.iter().filter_map(|s| s.code).collect();
        // a build by modules: each module has numbers of its own (units.rs)
        let base = self.units.as_ref().map_or(0, |u| u.code_base as i32);
        let mut free = (base + 1..).filter(|n| !taken.contains(n));
        for s in self.sites.iter_mut().filter(|s| s.code.is_none()) {
            let n = free.next().expect("there are more numbers than places");
            s.code = Some(n);
            module = module.replace(&placeholder(s.at), &n.to_string());
        }
        module
    }

    /// The table: a list of `{ code, at, message }`, as JSON.
    pub fn table_of_codes(&self) -> String {
        let rows: Vec<_> = self
            .sites
            .iter()
            .map(|s| format!("  {{ \"code\": {}, \"at\": {}, \"message\": {} }}", s.code.unwrap_or_default(), quoted(&self.src.shown(s.at)), quoted(s.message)))
            .collect();
        format!("[\n{}\n]\n", rows.join(",\n"))
    }

    /// The names of the types, as JSON: `typeId<T>()` is the place in it. The types that are no class have the first places (features.rs).
    pub fn table_of_names(&self) -> String {
        let mut names: Vec<_> = crate::features::TYPES.iter().map(|n| quoted(n)).collect();
        names.extend(self.classes.iter().map(|c| quoted(&c.me.name)));
        format!("[{}]\n", names.join(", "))
    }

    /// `throw new E(..)`: the object goes with the tag, nothing is made for it.
    pub fn throw(&mut self, s: &'a ThrowStatement<'a>) -> Res<String> {
        if let Some(code) = self.throw_tag(s)? {
            return Ok(code);
        }
        let v = self.expr(&s.argument, None)?;
        if matches!(v.ty, Type::Exn) {
            return Ok(format!("(throw_ref {})", v.code));
        }
        if !matches!(v.ty, Type::Ref(_) | Type::Interface(_) | Type::Thrown) {
            return self.fail(s.argument.span(), "what is thrown is an object of a class");
        }
        self.needs_feature(EXCEPTIONS, "throw", s.span)?;
        self.throws = true;
        Ok(format!("(throw $thrown {})", v.code))
    }

    /// [body], and what it throws goes to `$caught.i` as an anyref. With `exceptionsLegacy` in the older form (try, catch), which the
    /// browsers before `try_table` have.
    fn tried(i: usize, body: &str) -> String {
        if crate::features::on("exceptionsLegacy") {
            format!("(try (do {body}) (catch $thrown (br $caught.{i})))")
        } else {
            format!("(try_table (catch $thrown $caught.{i}) {body})")
        }
    }

    /// `catch` gets what `throw` of this language threw: not a trap, and not an exception of JavaScript.
    pub fn try_statement(&mut self, s: &'a TryStatement<'a>) -> Res<String> {
        self.frame().tries += 1;
        let code = self.any_try(s);
        self.frame().tries -= 1;
        code
    }

    fn any_try(&mut self, s: &'a TryStatement<'a>) -> Res<String> {
        if let Some(code) = self.try_finally_all(s)? {
            return Ok(code);
        }
        self.needs_feature(EXCEPTIONS, "try", s.span)?;
        self.throws = true;
        let Some(finalizer) = s.finalizer.as_deref() else { return self.try_catch(s) };
        let i = self.frame().next();
        let frame = self.frame();
        let (leaves, scopes) = (frame.leaves.len(), frame.scopes.len());
        frame.finals.push(Final { body: finalizer, leaves, scopes });
        let inner = if s.handler.is_some() { self.try_catch(s)? } else { self.statements(&s.block.body)? };
        self.frame().finals.pop();
        let (thrown, done) = (self.statements(&finalizer.body)?, self.statements(&finalizer.body)?);
        let t = self.typed_temp("anyref");
        let inner = Self::tried(i, &inner);
        Ok(format!("(block $tried.{i} (local.set ${t} (block $caught.{i} (result anyref) {inner} (br $tried.{i})))\n{thrown} (throw $thrown (local.get ${t})))\n{done}"))
    }

    /// The `finally` of every try that is left on the way out to [leaves] of what may be left: the inner ones first. Each is written again
    /// where the way out is, so that nothing has to remember where to go on.
    pub fn finals_outside(&mut self, leaves: usize) -> Res<String> {
        let all = self.frame().finals.clone();
        let mut code = String::new();
        for (n, last) in all.iter().enumerate().rev().take_while(|(_, f)| f.leaves >= leaves) {
            let frame = self.frame();
            frame.finals.truncate(n);
            let inside = frame.scopes.split_off(last.scopes);
            code += &self.statements(&last.body.body)?;
            code.push(' ');
            self.frame().scopes.extend(inside);
        }
        self.frame().finals = all;
        Ok(code)
    }

    pub fn try_catch(&mut self, s: &'a TryStatement<'a>) -> Res<String> {
        let Some(handler) = &s.handler else { return self.fail(s.span, "try has a catch or a finally") };
        if let Some(code) = self.try_tag(s, handler)? {
            return Ok(code);
        }
        let i = self.frame().next();
        let before = self.unset();
        let body = self.statements(&s.block.body)?;
        let after_body = std::mem::replace(&mut self.frame().unset, before);
        let caught = self.scoped(|c| {
            let keep = match &handler.param {
                None => "(drop".to_string(),
                Some(p) => {
                    let Some(name) = single_name(&p.pattern) else { return c.fail(p.span, "one name a declaration") };
                    if p.type_annotation.as_ref().is_some_and(|t| !matches!(t.type_annotation, TSType::TSUnknownKeyword(_))) {
                        return c.fail(p.span, format!("{name} is unknown: instanceof says what it is"));
                    }
                    let l = c.declare(name, Type::Thrown, false, p.pattern.span())?;
                    if l.cell {
                        return c.fail(p.span, format!("{name} is taken by a closure and assigned to: take it into a const"));
                    }
                    format!("(local.set ${}", l.wat)
                }
            };
            Ok((keep, c.statements(&handler.body.body)?))
        })?;
        let (keep, handled) = caught;
        if s.block.body.last().is_some_and(|s| self.exits(s)) {
            // only the catch comes past
        } else if handler.body.body.last().is_some_and(|s| self.exits(s)) {
            self.frame().unset = after_body;
        } else {
            self.frame().unset.extend(after_body);
        }
        let body = Self::tried(i, &body);
        Ok(format!("(block $tried.{i} {keep} (block $caught.{i} (result anyref) {body} (br $tried.{i})))\n{handled})"))
    }
}

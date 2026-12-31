//! Statements.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;

use crate::compiler::{Compiler, Leave, Value};
use crate::constants::Number;
use crate::fx::{HashMap, HashSet};
use crate::maybe::number;
use crate::places::Keep;
use crate::source::Res;
use crate::syntax::{single_name, statement_kind, strip};
use crate::types::Type;

const NO_EFFECT: &str = "a statement is an assignment or a call";

impl<'a> Compiler<'a> {
    pub fn scoped<T>(&mut self, body: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        self.frame().scopes.push(HashMap::default());
        let out = body(self)?;
        let frame = self.frame();
        frame.scopes.pop();
        let open = frame.scopes.len();
        frame.ended = frame.there.keys().cloned().collect();
        frame.there.retain(|_, depth| *depth <= open);
        Ok(out)
    }

    pub fn statements(&mut self, list: &'a [Statement<'a>]) -> Res<String> {
        self.scoped(|c| Ok(list.iter().map(|s| c.statement(s)).collect::<Res<Vec<_>>>()?.join("\n")))
    }

    pub fn function_body(&mut self, body: &'a FunctionBody<'a>) -> Res<String> {
        if let Some(d) = body.directives.first() {
            return self.fail(d.span, NO_EFFECT);
        }
        if let Err(e) = self.check_end(body) {
            if self.hints.is_none() && !self.recovering {
                return Err(e);
            }
            self.errors.push(e);
        }
        self.statements(&body.statements)
    }

    /// A block, or the one statement that stands for it.
    fn block(&mut self, s: &'a Statement<'a>) -> Res<String> {
        match s {
            Statement::BlockStatement(b) => self.statements(&b.body),
            _ => self.scoped(|c| c.statement(s)),
        }
    }

    pub fn statement(&mut self, s: &'a Statement<'a>) -> Res<String> {
        let code = if self.hints.is_some() || self.recovering { self.statement_kept(s) } else { self.statement_code(s)? };
        Ok(if matches!(s, Statement::BlockStatement(_)) { code } else { self.placed(s.span(), code) })
    }

    /// A statement that is refused is told and the next is read as if it were not there: for the editor (hints.rs), which wants the
    /// types after it too, and for a function that is read again for all that is wrong in it (Compiler::unit). What the refused
    /// statement declares or assigns has no value that can be trusted: a later statement that reads it is not told of, as what is
    /// wrong with it may be no more than the first refusal again.
    fn statement_kept(&mut self, s: &'a Statement<'a>) -> String {
        let (frames, guards, awaiting) = (self.frames.clone(), self.guards.clone(), self.awaiting.len());
        let message = match self.statement_code(s) {
            Ok(code) => return code,
            Err(message) => message,
        };
        (self.frames, self.guards) = (frames, guards);
        self.awaiting.truncate(awaiting);
        let mut names = Names::default();
        names.visit_statement(s);
        let again = names.read.iter().chain(&names.written).any(|n| self.poisoned.contains(n))
            || (!self.broken.is_empty() && names.read.iter().chain(&names.members).any(|n| self.broken.contains(n)))
            || self.is_early(s.span());
        if !again && !self.errors.contains(&message) {
            self.errors.push(message);
        }
        self.poisoned.extend(names.written);
        // what its test would have known of a variable (not null, of a class) is not known after it: what reads that is not told
        let test = match s {
            Statement::IfStatement(s) => Some(&s.test),
            Statement::WhileStatement(s) => Some(&s.test),
            Statement::DoWhileStatement(s) => Some(&s.test),
            Statement::ForStatement(s) => s.test.as_ref(),
            _ => None,
        };
        if let Some(test) = test {
            let mut read = Names::default();
            read.visit_expression(test);
            self.poisoned.extend(read.read);
        }
        if self.hints.is_some()
            && let Statement::ExpressionStatement(e) = s
        {
            let _ = self.expr(&e.expression, None);
        }
        String::new()
    }

    fn statement_code(&mut self, s: &'a Statement<'a>) -> Res<String> {
        self.forget_in_loop(s);
        match s {
            Statement::BlockStatement(_) => self.block(s),
            Statement::EmptyStatement(_) => Ok(String::new()),
            Statement::VariableDeclaration(v) => self.variables(v),
            Statement::ExpressionStatement(e) => self.effect(&e.expression),
            Statement::ReturnStatement(r) => self.return_statement(r),
            Statement::IfStatement(i) => {
                if let Some(holds) = self.decided(&i.test) {
                    return match (holds, &i.alternate) {
                        (true, _) => self.guarded(&i.test, true, |c| c.block(&i.consequent)),
                        (false, Some(s)) => self.guarded(&i.test, false, |c| c.block(s)),
                        (false, None) => Ok(String::new()),
                    };
                }
                let test = self.condition(&i.test)?;
                let before = self.unset();
                let mut there_otherwise = self.there_where(&i.test, false)?;
                let then = self.block_where(&i.test, true, &i.consequent)?;
                let there_then = std::mem::take(&mut self.frame().ended);
                let after_then = std::mem::replace(&mut self.frame().unset, before);
                let otherwise = match &i.alternate {
                    Some(s) => {
                        let code = self.block_where(&i.test, false, s)?;
                        there_otherwise = std::mem::take(&mut self.frame().ended);
                        cat!(" (else ", code, ")")
                    }
                    None => String::new(),
                };
                // what is not null after it: on every way that comes past
                match (self.exits(&i.consequent), i.alternate.as_ref().is_some_and(|s| self.exits(s))) {
                    (true, true) => {}
                    (true, false) => self.there_after(there_otherwise),
                    (false, true) => self.there_after(there_then),
                    (false, false) => self.there_after(there_then.intersection(&there_otherwise).cloned().collect()),
                }
                // what has a value after it: on every way that comes past
                match (self.exits(&i.consequent), i.alternate.as_ref().is_some_and(|s| self.exits(s))) {
                    (true, false) => {}
                    (false, true) => self.frame().unset = after_then,
                    _ => self.frame().unset.extend(after_then),
                }
                // who comes past it, when one side does not
                let casts = match (self.exits(&i.consequent), i.alternate.as_ref().is_some_and(|s| self.exits(s))) {
                    (true, false) => self.narrow(&i.test, false)?,
                    (false, true) => self.narrow(&i.test, true)?,
                    _ => String::new(),
                };
                Ok(cat!(self.hint(&i.test, false), "(if ", test, " (then ", then, ")", otherwise, ") ", casts))
            }
            Statement::WhileStatement(w) => {
                let (i, label) = self.new_loop();
                let test = self.condition(&w.test)?;
                let body = self.loop_body(Some(&w.test), &w.body, label, format!("$brk.{i}"), format!("$loop.{i}"))?;
                self.after_loop(matches!(strip(&w.test), Expression::BooleanLiteral(b) if b.value), false);
                Ok(format!("(block $brk.{i} (loop $loop.{i} {}(br_if $brk.{i} (i32.eqz {test})) {body} (br $loop.{i})))", self.hint(&w.test, true)))
            }
            Statement::DoWhileStatement(w) => {
                let (i, label) = self.new_loop();
                let body = self.loop_body(None, &w.body, label, format!("$brk.{i}"), format!("$next.{i}"))?;
                self.after_loop(false, true);
                let test = self.condition(&w.test)?;
                Ok(format!("(block $brk.{i} (loop $loop.{i} (block $next.{i} {body}) {}(br_if $loop.{i} {test})))", self.hint(&w.test, false)))
            }
            Statement::LabeledStatement(l) => self.labelled(l),
            Statement::ThrowStatement(t) => self.throw(t),
            Statement::TryStatement(t) => self.try_statement(t),
            Statement::ForStatement(f) => self.scoped(|c| c.for_loop(f)),
            Statement::ForOfStatement(f) => self.scoped(|c| c.for_of(f)),
            Statement::SwitchStatement(w) => self.switch(w),
            Statement::BreakStatement(b) => self.jump(b.span, b.label.as_ref(), true, |l, named| (named || !l.by_name_only).then_some(&l.on_break)),
            Statement::ContinueStatement(b) => self.jump(b.span, b.label.as_ref(), false, |l, _| l.on_continue.as_ref()),
            _ => self.fail(s.span(), format!("this statement is not in the subset ({})", statement_kind(s))),
        }
    }

    fn return_statement(&mut self, r: &'a ReturnStatement<'a>) -> Res<String> {
        if self.frame().building.is_some() {
            return self.fail(r.span, "the constructor does not return before the readonly fields are set");
        }
        self.note_last(r);
        if let Some(code) = self.module_return(r)? {
            return Ok(code);
        }
        let ret = self.frame().ret.clone().unwrap_or(Type::Void);
        let Some(e) = &r.argument else {
            if !ret.is_void() {
                self.check_returned(r.span, &ret, &Type::Void)?;
            }
            return Ok(self.finals_outside(0)? + "(return)");
        };
        let v = self.expr(e, Some(&ret))?;
        self.check_returned(r.span, &ret, &v.ty)?;
        if self.frame().finals.is_empty() {
            return Ok(cat!("(return ", v.code, ")"));
        }
        if ret.is_void() {
            return Ok(cat!(v.code, " ", self.finals_outside(0)?, " (return)"));
        }
        let t = self.temp(&ret);
        Ok(cat!("(local.set $", t, " ", v.code, ") ", self.finals_outside(0)?, " (return (local.get $", t, "))"))
    }

    /// To the nearest place that [to] knows; or to that of the statement with the name [label].
    fn jump(&mut self, at: Span, label: Option<&LabelIdentifier<'a>>, is_break: bool, to: impl for<'l> Fn(&'l Leave<'a>, bool) -> Option<&'l String>) -> Res<String> {
        let mut around = self.frame().leaves.iter().enumerate().rev();
        let found = match label {
            Some(l) => around.find(|(_, a)| a.label == Some(l.name.as_str())).and_then(|(i, a)| Some((i, to(a, true)?.clone()))),
            None => around.find_map(|(i, a)| Some((i, to(a, false)?.clone()))),
        };
        if let (Some((i, _)), true) = (&found, is_break) {
            let unset = self.unset();
            self.frame().leaves[*i].breaks.get_or_insert_default().extend(unset);
        }
        match (found, label) {
            (Some((i, target)), _) => Ok(cat!(self.finals_outside(i + 1)?, "(br ", target, ")")),
            (None, Some(l)) => self.fail(at, format!("no loop around this has the name {}", l.name)),
            (None, None) => self.fail(at, "break and continue are for the loop they are in (break also for a switch)"),
        }
    }

    /// `name: for (..)`, or a block that `break name` leaves.
    fn labelled(&mut self, l: &'a LabeledStatement<'a>) -> Res<String> {
        let label = Some(l.label.name.as_str());
        match &l.body {
            Statement::ForStatement(_) | Statement::ForOfStatement(_) | Statement::WhileStatement(_) | Statement::DoWhileStatement(_) | Statement::SwitchStatement(_) => {
                self.frame().label = label;
                self.statement(&l.body)
            }
            Statement::BlockStatement(_) => {
                let i = self.frame().next();
                self.frame().leaves.push(Leave { on_break: format!("$brk.{i}"), on_continue: None, label, by_name_only: true, breaks: None });
                let body = self.block(&l.body)?;
                let left = self.frame().leaves.pop().and_then(|l| l.breaks).unwrap_or_default();
                self.frame().unset.extend(left);
                Ok(format!("(block $brk.{i} {body})"))
            }
            _ => self.fail(l.span, "a name is for a loop, a switch or a block"),
        }
    }

    /// The number of a loop, and the name before it.
    pub fn new_loop(&mut self) -> (usize, Option<&'a str>) {
        let frame = self.frame();
        (frame.next(), frame.label.take())
    }

    /// A block that runs where [test] holds, or does not.
    fn block_where(&mut self, test: &'a Expression<'a>, holds: bool, s: &'a Statement<'a>) -> Res<String> {
        let mut ended = HashSet::default();
        let code = self.scoped(|c| {
            let code = c.narrow(test, holds)? + &c.block(s)?;
            ended = std::mem::take(&mut c.frame().ended);
            Ok(code)
        })?;
        self.frame().ended = ended;
        Ok(code)
    }

    /// The bodies stand after each other, each behind the end of a block: to go to a case is to leave its block, and to run into the
    /// next one costs nothing.
    fn switch(&mut self, s: &'a SwitchStatement<'a>) -> Res<String> {
        let (i, name) = self.new_loop();
        if let Ok(Number::I32(known)) = self.constant(&s.discriminant, Some(&Type::I32))
            && Self::is_of_build(&s.discriminant)
        {
            return self.switch_known(s, known, i, name);
        }
        let value = self.expr(&s.discriminant, None).map(number)?;
        if !matches!(value.ty, Type::I32) {
            return self.fail(s.discriminant.span(), "switch is for an i32");
        }
        let (mut cases, mut other) = (Vec::new(), format!("$brk.{i}"));
        for (n, case) in s.cases.iter().enumerate() {
            let label = format!("$case.{i}.{n}");
            let Some(test) = &case.test else {
                other = label;
                continue;
            };
            let Number::I32(number) = self.constant(test, Some(&Type::I32))? else { return self.fail(test.span(), "a case is an i32") };
            if cases.iter().any(|(other, _)| *other == number) {
                return self.fail(test.span(), format!("the case {number} is there twice"));
            }
            cases.push((number, label));
        }
        let mut code = self.dispatch(value, &cases, &other);
        self.frame().leaves.push(Leave { on_break: format!("$brk.{i}"), on_continue: None, label: name, by_name_only: false, breaks: None });
        let before = self.unset();
        let mut falls = false;
        for (n, case) in s.cases.iter().enumerate() {
            if let Some(v) = case.consequent.iter().find(|s| matches!(s, Statement::VariableDeclaration(_))) {
                return self.fail(v.span(), "a variable of a case stands in braces: case 1: { .. }");
            }
            // a case is come to from the head, and from the case before where that one runs on
            if falls {
                self.frame().unset.extend(before.iter().cloned());
            } else {
                self.frame().unset = before.clone();
            }
            code = format!("(block $case.{i}.{n} {code})\n{}", self.statements(&case.consequent)?);
            falls = !case.consequent.last().is_some_and(|s| self.exits(s));
        }
        let left = self.frame().leaves.pop().and_then(|l| l.breaks).unwrap_or_default();
        if !falls {
            self.frame().unset.clear();
        }
        self.frame().unset.extend(left);
        if !s.cases.iter().any(|c| c.test.is_none()) {
            self.frame().unset.extend(before);
        }
        Ok(format!("(block $brk.{i} {code})"))
    }

    /// `switch ($wts.define.MODE)`: the case that is taken is known here, and the others are not translated (what runs on into the next
    /// case is).
    fn switch_known(&mut self, s: &'a SwitchStatement<'a>, known: i32, i: usize, name: Option<&'a str>) -> Res<String> {
        let mut first = None;
        for (n, case) in s.cases.iter().enumerate() {
            match &case.test {
                Some(test) => {
                    let Number::I32(number) = self.constant(test, Some(&Type::I32))? else { return self.fail(test.span(), "a case is an i32") };
                    if number == known {
                        first = Some(n);
                        break;
                    }
                }
                None => first = first.or(Some(n)),
            }
        }
        let Some(first) = first else { return Ok(String::new()) };
        self.frame().leaves.push(Leave { on_break: format!("$brk.{i}"), on_continue: None, label: name, by_name_only: false, breaks: None });
        let mut code = Vec::new();
        for case in &s.cases[first..] {
            if let Some(v) = case.consequent.iter().find(|s| matches!(s, Statement::VariableDeclaration(_))) {
                return self.fail(v.span(), "a variable of a case stands in braces: case 1: { .. }");
            }
            code.push(self.statements(&case.consequent)?);
            if case.consequent.last().is_some_and(|s| self.exits(s)) {
                break;
            }
        }
        let left = self.frame().leaves.pop().and_then(|l| l.breaks).unwrap_or_default();
        self.frame().unset.extend(left);
        let code = code.join("\n");
        // no break in it: the statements stand as they are
        Ok(if code.contains(&format!("(br $brk.{i})")) { format!("(block $brk.{i} {code})") } else { code })
    }

    /// After a loop: what has a value. [endless]: only a `break` leaves it. [once]: its body runs at least once.
    fn after_loop(&mut self, endless: bool, once: bool) {
        let (breaks, end) = std::mem::take(&mut self.frame().loop_out);
        if endless {
            self.frame().unset = breaks.unwrap_or_default();
        } else if once {
            self.frame().unset = end;
            self.frame().unset.extend(breaks.unwrap_or_default());
        }
    }

    /// To the case of [value]: by a table when at least half its places are used, else one comparison after the other.
    fn dispatch(&mut self, value: Value, cases: &[(i32, String)], other: &str) -> String {
        let first = cases.iter().map(|c| c.0).min().unwrap_or(0);
        let last = cases.iter().map(|c| c.0).max().unwrap_or(0);
        let places = i64::from(last) - i64::from(first) + 1;
        if cases.len() >= 4 && places <= 2 * cases.len() as i64 {
            let label = |n: i32| cases.iter().find(|c| c.0 == n).map_or(other, |c| c.1.as_str());
            let labels: Vec<_> = (first..=last).map(label).collect();
            let index = if first == 0 { value.code } else { format!("(i32.sub {} (i32.const {first}))", value.code) };
            return cat!("(br_table ", labels.join(" "), " ", other, " ", index, ")");
        }
        let t = self.temp(&Type::I32);
        let tests: Vec<_> = cases.iter().map(|(n, label)| format!("(br_if {label} (i32.eq (local.get ${t}) (i32.const {n})))")).collect();
        cat!("(local.set $", t, " ", value.code, ") ", tests.join(" "), " (br ", other, ")")
    }

    pub fn loop_body(&mut self, test: Option<&'a Expression<'a>>, body: &'a Statement<'a>, label: Option<&'a str>, on_break: String, on_continue: String) -> Res<String> {
        self.frame().leaves.push(Leave { on_break, on_continue: Some(on_continue), label, by_name_only: false, breaks: None });
        let before = self.unset();
        let code = match test {
            Some(test) => self.block_where(test, true, body)?,
            None => self.block(body)?,
        };
        // the body may not run at all: what had no value before has none after, unless the loop says more (after_loop)
        let breaks = self.frame().leaves.pop().and_then(|l| l.breaks);
        let end = std::mem::replace(&mut self.frame().unset, before);
        self.frame().loop_out = (breaks, end);
        Ok(code)
    }

    /// `i++, j--` in the head of a `for`.
    fn effects(&mut self, e: &'a Expression<'a>) -> Res<String> {
        match strip(e) {
            Expression::SequenceExpression(s) => Ok(s.expressions.iter().map(|e| self.effect(e)).collect::<Res<Vec<_>>>()?.join(" ")),
            e => self.effect(e),
        }
    }

    fn for_loop(&mut self, f: &'a ForStatement<'a>) -> Res<String> {
        let (i, label) = self.new_loop();
        let init = match &f.init {
            None => String::new(),
            Some(ForStatementInit::VariableDeclaration(v)) => self.variables(v)?,
            Some(other) => match other.as_expression() {
                Some(e) => self.effects(e)?,
                None => return self.fail(other.span(), NO_EFFECT),
            },
        };
        // several rows a turn, as far as they go (vectorize.rs); with the checks of a debug build each row is looked at
        let init = if self.says_vectorize(f) {
            let turns = self.vector_loop(f)?;
            if crate::views::checks() { init } else { cat!(init, " ", turns) }
        } else {
            init
        };
        // what the head gave a variable holds for the first round only
        self.forget_assigned(|a| oxc_ast_visit::Visit::visit_for_statement(a, f));
        let test = match &f.test {
            Some(t) => format!("{}(br_if $brk.{i} (i32.eqz {}))", self.hint(t, true), self.condition(t)?),
            None => String::new(),
        };
        let body = self.loop_body(f.test.as_ref(), &f.body, label, format!("$brk.{i}"), format!("$next.{i}"))?;
        self.after_loop(f.test.as_ref().is_none_or(|t| matches!(strip(t), Expression::BooleanLiteral(b) if b.value)), false);
        // the step comes after the body: what the test said still holds of what the body did not assign to
        let step = match &f.update {
            Some(e) => self.scoped(|c| {
                if let Some(test) = &f.test {
                    c.narrow_nulls_after(test, &f.body);
                }
                c.effects(e)
            })?,
            None => String::new(),
        };
        Ok(format!("{init} (block $brk.{i} (loop $loop.{i} {test} (block $next.{i} {body}) {step} (br $loop.{i})))"))
    }

    fn variables(&mut self, list: &'a VariableDeclaration<'a>) -> Res<String> {
        let constant = match list.kind {
            VariableDeclarationKind::Let => false,
            VariableDeclarationKind::Const => true,
            VariableDeclarationKind::Var => return self.fail(list.span, "`var` is not in the subset"),
            VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing => return self.fail(list.span, "`using` is not in the subset"),
        };
        let mut out = Vec::new();
        for d in &list.declarations {
            if let BindingPattern::ArrayPattern(p) = &d.id {
                out.push(self.destructure(p, d, constant)?);
                continue;
            }
            let Some(name) = single_name(&d.id) else { return self.fail(d.span, "one name a declaration") };
            if self.when_of(d.type_annotation.as_deref())?.is_some() {
                return self.fail(d.span, "When<..> is for a field, a variable at the top, a parameter or a result of a function at the top");
            }
            let ty = match &d.type_annotation {
                Some(t) => Some(self.type_of(&t.type_annotation)?),
                None => None,
            };
            let Some(init) = &d.init else {
                let Some(ty) = ty else { return self.fail(d.span, "a type or a value is needed") };
                let local = self.declare(name, ty, constant, d.id.span())?;
                if !local.cell {
                    self.frame().unset.insert(local.wat.clone());
                }
                out.push(self.start_local(&local, None));
                continue;
            };
            // const m = view<Motes>(p, n): only here a view has a count (views.rs)
            self.counted = constant.then(|| strip(init).span());
            let v = self.expr(init, ty.as_ref());
            self.counted = None;
            let v = v?;
            let count = self.count.take();
            let there = !v.ty.is_opt() && !v.ty.is_null();
            let ty = match ty {
                // `let f: Closure<..> = null; f = () => .. f() ..`: a function that calls itself waits for its value (sound.rs)
                Some(ty) if v.ty.is_null() && matches!(ty, Type::Fn(_)) => ty,
                Some(ty) => {
                    self.check_fits(d.span, &ty, &v.ty)?;
                    ty
                }
                None if v.ty.is_null() || v.ty.is_void() => return self.fail(d.span, "a type is needed here"),
                None => v.ty,
            };
            let local = self.declare(name, ty, constant, d.id.span())?;
            self.assigned_null(&local.wat, there, &local.ty, local.cell);
            out.push(self.start_local(&local, Some(&v.code)));
            if let Some(count) = count {
                out.extend(self.keep_count(&local.wat, count));
            }
        }
        Ok(out.join(" "))
    }

    /// An expression that stands alone: an assignment, `++`, `--` or a call.
    fn effect(&mut self, e: &'a Expression<'a>) -> Res<String> {
        let e = strip(e);
        match e {
            Expression::AssignmentExpression(a) if matches!(a.left, AssignmentTarget::ArrayAssignmentTarget(_)) => self.assign_values(a),
            Expression::AssignmentExpression(a) => Ok(self.assignment(a, Keep::Nothing)?.code),
            Expression::UpdateExpression(u) => Ok(self.update(u, true)?.code),
            Expression::CallExpression(c) if matches!(c.callee, Expression::Super(_)) => self.call_super(c),
            Expression::CallExpression(c) => {
                let v = self.call(c)?;
                if let Type::Tuple(all) = &v.ty {
                    return Ok(cat!(v.code, " (drop)".repeat(all.len())));
                }
                Ok(if matches!(v.ty, Type::Void | Type::Never) { v.code + &self.asserted(c)? } else { cat!("(drop ", v.code, ")") })
            }
            Expression::ChainExpression(c) => self.chain_effect(c),
            Expression::AwaitExpression(a) => {
                let v = self.await_call(a, None)?;
                Ok(match &v.ty {
                    Type::Tuple(all) => cat!(v.code, " (drop)".repeat(all.len())),
                    Type::Void | Type::Never => v.code,
                    _ => cat!("(drop ", v.code, ")"),
                })
            }
            _ => self.fail(e.span(), NO_EFFECT),
        }
    }
}

/// Of a statement that is refused: the names it declares or assigns to in its own function (not in one written inside it), and every
/// name it reads, also inside such a function.
#[derive(Default)]
struct Names<'a> {
    written: Vec<&'a str>,
    read: Vec<&'a str>,
    /// The members it names: `o.x`.
    members: Vec<&'a str>,
    /// How many functions are around what is visited, inside the statement.
    inside: usize,
}

impl<'a> Visit<'a> for Names<'a> {
    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        if self.inside == 0 {
            self.written.push(id.name.as_str());
        }
    }

    fn visit_identifier_reference(&mut self, id: &IdentifierReference<'a>) {
        self.read.push(id.name.as_str());
    }

    fn visit_static_member_expression(&mut self, m: &StaticMemberExpression<'a>) {
        self.members.push(m.property.name.as_str());
        walk::walk_static_member_expression(self, m);
    }

    fn visit_super(&mut self, _: &Super) {
        self.members.push("super");
    }

    fn visit_computed_member_expression(&mut self, m: &ComputedMemberExpression<'a>) {
        self.members.push("[]");
        walk::walk_computed_member_expression(self, m);
    }

    fn visit_simple_assignment_target(&mut self, t: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(id) = t
            && self.inside == 0
        {
            self.written.push(id.name.as_str());
        }
        walk::walk_simple_assignment_target(self, t);
    }

    fn visit_assignment_target_property_identifier(&mut self, p: &AssignmentTargetPropertyIdentifier<'a>) {
        if self.inside == 0 {
            self.written.push(p.binding.name.as_str());
        }
        walk::walk_assignment_target_property_identifier(self, p);
    }

    fn visit_function(&mut self, f: &Function<'a>, flags: ScopeFlags) {
        if let Some(id) = &f.id {
            self.visit_binding_identifier(id);
        }
        self.inside += 1;
        walk::walk_function(self, f, flags);
        self.inside -= 1;
    }

    fn visit_arrow_function_expression(&mut self, f: &ArrowFunctionExpression<'a>) {
        self.inside += 1;
        walk::walk_arrow_function_expression(self, f);
        self.inside -= 1;
    }

    fn visit_class(&mut self, c: &Class<'a>) {
        if let Some(id) = &c.id {
            self.visit_binding_identifier(id);
        }
        self.inside += 1;
        walk::walk_class(self, c);
        self.inside -= 1;
    }
}

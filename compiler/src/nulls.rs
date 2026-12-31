//! null in the types of references. A reference type that is written without `| null` is never null; `C | null` (`Type::Opt`) may
//! be. What may be null does not go where null is not taken, and nothing is read through it, until the source says that it is there:
//!
//! - `x!`: `ref.as_non_null`, a trap where it is null after all.
//! - a test: `if (x !== null) ..`, `if (x === null) return;` (also `throw`, `break`, `continue`), `x !== null && ..`,
//!   `x === null || ..`, `x !== null ? .. : ..`, `while (x !== null) ..`, `assert(x !== null)`. Of a variable or a parameter of the
//!   function itself, from the test to the next assignment to it; not of a variable that a closure assigns to. Of a field only where it
//!   is readonly, and all on the way to it from such a variable or `this`: `if (q.next !== null) { q.next.x }`. Nothing can change it.
//! - an assignment of what is not null: `x = new C()`, `let x: C | null = new C()`.
//! - `a?.b ?? c` and `a ?? c`.
//!
//! A loop forgets what was known of every variable that is assigned to somewhere in it.
//!
//! `wtsc nulls <sources> [--write]` reads a program that was written before this rule (TypeScript knows more of the flow than is
//! said above) and writes `!` where a value that may be null is given where null is not taken.

use std::collections::HashSet;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::syntax::{member, strip};
use crate::types::Type;

/// `wtsc nulls`: what may be null goes on where null is not taken, and each such place is noted.
pub static COLLECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn collects() -> bool {
    COLLECT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a fixer reads the sources (wtsc vobject, closures, nulls): the converter runs them before `wtsc nulls` has written its `!`.
pub fn passes() -> bool {
    collects() || crate::vobject::COLLECT.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Default)]
pub struct Nulls {
    /// The expression that was translated last: where it is, and whether `!` after it needs `( )` around it.
    pub last: Option<(Span, bool)>,
    /// `wtsc nulls`: the expressions that need `!`.
    pub sites: Vec<(Span, bool)>,
}

/// Whether `!` written after [e] would bind to a part of it only.
fn needs_parentheses(e: &Expression) -> bool {
    !matches!(
        e,
        Expression::Identifier(_)
            | Expression::ThisExpression(_)
            | Expression::ParenthesizedExpression(_)
            | Expression::CallExpression(_)
            | Expression::StaticMemberExpression(_)
            | Expression::ComputedMemberExpression(_)
            | Expression::PrivateFieldExpression(_)
            | Expression::TSNonNullExpression(_)
            | Expression::StringLiteral(_)
            | Expression::TemplateLiteral(_)
    )
}

fn is_null(e: &Expression) -> bool {
    matches!(strip(e), Expression::NullLiteral(_))
}

/// The names that are assigned to somewhere in a statement.
#[derive(Default)]
pub struct Assigned<'a> {
    names: HashSet<&'a str>,
}

impl<'a> Visit<'a> for Assigned<'a> {
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target {
            self.names.insert(name.name.as_str());
        }
        walk::walk_simple_assignment_target(self, target);
    }
}

/// The name of a variable in the source, from its name in the function (`x.2`).
fn source_name(wat: &str) -> &str {
    wat.split(['.', '#']).next().unwrap_or(wat)
}

impl<'a> Compiler<'a> {
    /// Notes [e] as the expression that was translated last.
    pub fn note_expression(&mut self, e: &'a Expression<'a>) {
        self.nulls.last = Some((e.span(), needs_parentheses(e)));
    }

    fn may_be_null<T>(&self, at: Span, what: &str) -> Res<T> {
        self.fail(at, format!("{what}: test it first (if (x !== null) ..), or write `!` after it, which traps where it is null"))
    }

    /// [v], the value of [e], where an object is needed: one that may be null is refused. [optional]: `?.` follows, which asks.
    pub fn sure(&mut self, v: Value, e: &'a Expression<'a>, optional: bool) -> Res<Value> {
        let Type::Opt(inner) = &v.ty else { return Ok(v) };
        let inner = (**inner).clone();
        if optional {
            return Ok(v);
        }
        if passes() {
            self.nulls.sites.push((e.span(), needs_parentheses(e)));
            return Ok(Value { code: v.code, ty: inner });
        }
        let shown = self.types.show(&v.ty);
        self.may_be_null(e.span(), &format!("{} may be null ({shown})", self.src.text_of(e.span())))
    }

    /// The value of [e], where something is read through it: a field, a method, a place of an array, a call of it.
    pub fn object(&mut self, e: &'a Expression<'a>, optional: bool) -> Res<Value> {
        let v = self.expr(e, None)?;
        self.sure(v, e, optional)
    }

    /// A value of [from], which may be null, given where [to] is needed, which is never null.
    pub fn null_given(&mut self, at: Span, to: &Type, from: &Type) -> Res<()> {
        if passes() && !collects() {
            return Ok(());
        }
        if collects() {
            // the expression that was translated last is the one that was given
            match self.nulls.last {
                Some(last) => self.nulls.sites.push(last),
                None => return self.fail(at, "wtsc nulls: no expression stands here"),
            }
            return Ok(());
        }
        let (from, to) = (self.types.show(from), self.types.show(to));
        self.may_be_null(at, &format!("{from} given where {to} is needed"))
    }

    /// `x!` of a reference: a trap where it is null.
    pub fn surely_there(&mut self, v: Value) -> Value {
        match &v.ty {
            Type::Opt(inner) => Value { code: format!("(ref.as_non_null {})", v.code), ty: (**inner).clone() },
            _ => v,
        }
    }

    /// The variables that [test] says are not null where it [holds] (or where it does not).
    fn told_there(test: &'a Expression<'a>, holds: bool, out: &mut Vec<&'a Expression<'a>>) {
        match strip(test) {
            Expression::BinaryExpression(b) => {
                let there = match b.operator {
                    BinaryOperator::StrictInequality | BinaryOperator::Inequality => holds,
                    BinaryOperator::StrictEquality | BinaryOperator::Equality => !holds,
                    _ => return,
                };
                let what = match (strip(&b.left), strip(&b.right)) {
                    (what, other) | (other, what) if is_null(other) => what,
                    _ => return,
                };
                if there {
                    out.push(what);
                }
            }
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => Self::told_there(&u.argument, !holds, out),
            Expression::LogicalExpression(l) if l.operator == if holds { LogicalOperator::And } else { LogicalOperator::Or } => {
                Self::told_there(&l.left, holds, out);
                Self::told_there(&l.right, holds, out);
            }
            _ => {}
        }
    }

    /// From here to the end of the scope that is open, or to the next assignment: the variable [name] is not null.
    pub fn now_there(&mut self, name: &str) {
        let frame = self.frame();
        let Some(l) = frame.scopes.iter().rev().find_map(|s| s.get(name)) else { return };
        if l.ty.is_opt() && !l.cell {
            let (wat, depth) = (l.wat.clone(), frame.scopes.len());
            // one that is known further out stays known there
            frame.there.entry(wat).or_insert(depth);
        }
    }

    /// [e] is not null from here on, where it is a variable or a readonly field.
    fn told_not_null(&mut self, e: &'a Expression<'a>) {
        if let Expression::Identifier(i) = e {
            self.now_there(i.name.as_str());
        } else if member(e).is_some()
            && let Some((path, Type::Opt(_))) = self.steady_path(e)
        {
            let depth = self.frame().scopes.len();
            self.frame().there.entry(path).or_insert(depth);
        }
    }

    /// `q.a.b` as `q#a#b`, with its type: from a variable or `this` through readonly fields alone, so that it is the same object
    /// until the variable is assigned to.
    fn steady_path(&mut self, e: &'a Expression<'a>) -> Option<(String, Type)> {
        let e = strip(e);
        let root = match e {
            Expression::Identifier(i) => Some(i.name.as_str()),
            Expression::ThisExpression(_) => Some("this"),
            Expression::TSNonNullExpression(n) => return self.steady_path(&n.expression),
            _ => None,
        };
        if let Some(name) = root {
            let l = self.find(name).ok()??;
            return (!l.cell).then_some((l.wat, l.ty));
        }
        let m = member(e)?;
        let (path, ty) = self.steady_path(m.object)?;
        let (_, f) = self.field_of(ty.sure(), m.name)?;
        f.readonly.then(|| (format!("{path}#{}", f.name), f.ty))
    }

    /// Whether a test told that the readonly field [name] of [object] is not null.
    pub fn told_of(&mut self, object: &'a Expression<'a>, name: &str) -> bool {
        if !self.frame().there.keys().any(|k| k.contains('#')) {
            return false;
        }
        self.steady_path(object).is_some_and(|(path, _)| self.frame().there.contains_key(&format!("{path}#{name}")))
    }

    /// What is known not to be null where [test] [holds]: what is known now, and what the test tells.
    pub fn there_where(&mut self, test: &'a Expression<'a>, holds: bool) -> Res<HashSet<String>> {
        self.scoped(|c| {
            c.narrow_nulls(test, holds);
            Ok(c.frame().there.keys().cloned().collect())
        })
    }

    /// After an `if`: [known] on every way that comes past it.
    pub fn there_after(&mut self, known: HashSet<String>) {
        let frame = self.frame();
        let depth = frame.scopes.len();
        for name in known {
            frame.there.entry(name).or_insert(depth);
        }
    }

    /// What [test] says of null, taken into the scope that is open.
    pub fn narrow_nulls(&mut self, test: &'a Expression<'a>, holds: bool) {
        let mut told = Vec::new();
        Self::told_there(test, holds, &mut told);
        for e in told {
            self.told_not_null(e);
        }
    }

    /// What was read from a place that starts empty in Wasm (types.rs, loose), where the source says that it is never null:
    /// tested there, so that null goes no further.
    pub fn checked(code: String, ty: &Type) -> String {
        if ty.is_strict() { format!("(ref.as_non_null {code})") } else { code }
    }

    /// [object] where an instruction follows that tests for null itself (struct.get, array.set ..): without the test that
    /// was written around it.
    pub fn untested(object: &str) -> &str {
        let Some(inner) = object.strip_prefix("(ref.as_non_null ").and_then(|o| o.strip_suffix(')')) else { return object };
        let mut depth = 0i32;
        for b in inner.bytes() {
            match b {
                b'(' => depth += 1,
                b')' if depth == 0 => return object,
                b')' => depth -= 1,
                _ => {}
            }
        }
        inner
    }

    /// Whether the struct is made without a value of the field, though its type says never null: a field that is not readonly,
    /// has no value where it is declared, and is set by the constructor when the object is there already.
    pub fn starts_empty(&self, f: &crate::compiler::Field<'a>) -> bool {
        f.ty.is_strict() && !f.readonly && f.init.is_none() && !f.strict
    }

    /// What [test] said where it held, after [body] has run: of the variables that [body] does not assign to.
    pub fn narrow_nulls_after(&mut self, test: &'a Expression<'a>, body: &'a Statement<'a>) {
        let mut told = Vec::new();
        Self::told_there(test, true, &mut told);
        if told.is_empty() {
            return;
        }
        let mut assigned = Assigned::default();
        assigned.visit_statement(body);
        for e in told {
            let root = self.steady_path(e).map(|(path, _)| source_name(&path).to_string());
            if root.is_some_and(|r| !assigned.names.contains(r.as_str())) {
                self.told_not_null(e);
            }
        }
    }

    /// An assignment to the variable [wat]: of what is never null, or of what may be.
    pub fn assigned_null(&mut self, wat: &str, name_is_there: bool, declared: &Type, cell: bool) {
        let frame = self.frame();
        // another object from here on: what was known of its fields is not of this one
        frame.there.retain(|k, _| k.strip_prefix(wat).is_none_or(|rest| !rest.starts_with('#')));
        if !declared.is_opt() {
            return;
        }
        frame.there.remove(wat);
        if name_is_there && !cell {
            let depth = frame.scopes.len();
            frame.there.insert(wat.to_string(), depth);
        }
    }

    /// A loop: what is assigned to in it is no longer known not to be null, at its start or after it.
    pub fn forget_in_loop(&mut self, s: &'a Statement<'a>) {
        if !matches!(s, Statement::WhileStatement(_) | Statement::DoWhileStatement(_) | Statement::ForStatement(_) | Statement::ForOfStatement(_)) {
            return;
        }
        self.forget_assigned(|a| a.visit_statement(s));
    }

    /// The variables that are assigned to in what [visit] goes through are no longer known not to be null.
    pub fn forget_assigned(&mut self, visit: impl FnOnce(&mut Assigned<'a>)) {
        if self.frame().there.is_empty() {
            return;
        }
        let mut assigned = Assigned::default();
        visit(&mut assigned);
        self.frame().there.retain(|wat, _| !assigned.names.contains(source_name(wat)));
    }

    /// The value of a variable of the function, where it is read: of a variable that may be null and is known to be there,
    /// with `ref.as_non_null` (Wasm does not follow the test).
    pub fn read_variable(&mut self, l: &crate::compiler::Local) -> Value {
        let ty = self.read_type(&l.wat, l.ty.clone());
        let code = self.read_local(l);
        Value { code: if l.ty.is_opt() && !ty.is_opt() { Self::checked(code, &ty) } else { code }, ty }
    }

    /// The type of the variable as it is read here.
    pub fn read_type(&mut self, wat: &str, ty: Type) -> Type {
        match &ty {
            Type::Opt(inner) if self.frame().there.contains_key(wat) => (**inner).clone(),
            _ => ty,
        }
    }
}

/// `wtsc nulls <sources> [--write]`: `!` after each expression that may be null and is given where null is not taken.
pub fn fix(sources: &[std::path::PathBuf], modules: &crate::files::ModuleTable, write: bool) -> Result<(), String> {
    COLLECT.store(true, std::sync::atomic::Ordering::Relaxed);
    // a program of many entries, as `wtsc vobject` reads one: their exports are not held against each other
    crate::vobject::COLLECT.store(true, std::sync::atomic::Ordering::Relaxed);
    let places = crate::compiler::with_classes(sources, modules, false, |compiler| {
        compiler.module("nulls")?;
        let mut sites = std::mem::take(&mut compiler.nulls.sites);
        sites.sort_unstable_by_key(|s| (s.0.start, s.0.end));
        sites.dedup_by_key(|s| (s.0.start, s.0.end));
        let mut places = Vec::new();
        for (span, parentheses) in sites {
            let file = compiler.src.file_at(span);
            let base = compiler.src.files[file].1;
            places.push((compiler.files[file].path.clone(), span.start as usize - base, span.end as usize - base, parentheses, compiler.src.place(span)));
        }
        Ok(places)
    })?;
    for place in &places {
        println!("{}: !", place.4);
    }
    eprintln!("{} expressions that may be null are given where null is not taken", places.len());
    if write {
        // from the end of each file, so that the places before stay where they are
        let mut places = places;
        places.sort_by(|a, b| (&a.0, a.2, std::cmp::Reverse(a.1)).cmp(&(&b.0, b.2, std::cmp::Reverse(b.1))));
        // one inside another: the outer one now, the inner one at the next run
        let mut before: Option<(&std::path::PathBuf, usize)> = None;
        for (path, start, end, parentheses, _) in places.iter().rev() {
            if before.is_some_and(|(p, s)| p == path && *end > s) {
                continue;
            }
            before = Some((path, *start));
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            if *end > text.len() {
                continue; // of a declaration that was written into the file's text here, not in the file
            }
            let new = if *parentheses { format!("{}({})!{}", &text[..*start], &text[*start..*end], &text[*end..]) } else { format!("{}!{}", &text[..*end], &text[*end..]) };
            std::fs::write(path, new).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

//! A field with no value of its own (`n: i32;`, `next: Node | null;`), and not readonly, is set by the constructor of its class on every way through
//! it, as TypeScript asks; `n!: i32` says that it is set elsewhere. Read off the text before anything is translated: an assignment
//! `this.n = ..` that stands as a statement, or in a chain `this.a = this.b = ..`, sets it. A way that ends in `throw` makes no
//! object and asks for nothing; one that ends in `return` has set what was set before it.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;

use crate::syntax::strip;

/// What is known after a statement, of one field.
#[derive(Clone, Copy)]
struct Flow {
    /// The statement can end so that what follows it runs.
    falls: bool,
    /// Where it falls: the field is set on every such way.
    set: bool,
    /// A way leaves the constructor (`return`) with the field not set.
    unset_exit: bool,
}

const OPEN: Flow = Flow { falls: true, set: false, unset_exit: false };

/// `this.name = ..`, also at the end of a chain of assignments, or of a list `a, b`.
fn sets(e: &Expression, name: &str) -> bool {
    match strip(e) {
        Expression::AssignmentExpression(a) => {
            let target = matches!(&a.left, AssignmentTarget::StaticMemberExpression(m)
                if matches!(strip(&m.object), Expression::ThisExpression(_)) && m.property.name == name);
            (target && a.operator == AssignmentOperator::Assign) || sets(&a.right, name)
        }
        Expression::SequenceExpression(s) => s.expressions.iter().any(|e| sets(e, name)),
        _ => false,
    }
}

fn block(statements: &[Statement], name: &str) -> Flow {
    let mut flow = OPEN;
    for s in statements {
        if flow.set {
            return flow;
        }
        let next = statement(s, name);
        flow = Flow { falls: next.falls, set: next.set, unset_exit: flow.unset_exit || next.unset_exit };
        if !flow.falls {
            return flow;
        }
    }
    flow
}

/// The two sides of a branch, one of which runs.
fn either(a: Flow, b: Flow) -> Flow {
    Flow { falls: a.falls || b.falls, set: (!a.falls || a.set) && (!b.falls || b.set), unset_exit: a.unset_exit || b.unset_exit }
}

fn statement(s: &Statement, name: &str) -> Flow {
    match s {
        Statement::ExpressionStatement(e) => Flow { set: sets(&e.expression, name), ..OPEN },
        Statement::BlockStatement(b) => block(&b.body, name),
        Statement::IfStatement(i) => either(statement(&i.consequent, name), i.alternate.as_ref().map_or(OPEN, |s| statement(s, name))),
        Statement::ReturnStatement(_) => Flow { falls: false, set: false, unset_exit: true },
        Statement::ThrowStatement(_) => Flow { falls: false, set: false, unset_exit: false },
        Statement::LabeledStatement(l) => statement(&l.body, name),
        // the body may not run at all: what it sets counts for nothing after it, a `return` in it does
        Statement::WhileStatement(w) => Flow { unset_exit: statement(&w.body, name).unset_exit, ..OPEN },
        Statement::ForStatement(f) => Flow { unset_exit: statement(&f.body, name).unset_exit, ..OPEN },
        Statement::ForOfStatement(f) => Flow { unset_exit: statement(&f.body, name).unset_exit, ..OPEN },
        Statement::ForInStatement(f) => Flow { unset_exit: statement(&f.body, name).unset_exit, ..OPEN },
        Statement::DoWhileStatement(d) => {
            let body = statement(&d.body, name);
            Flow { falls: true, set: body.falls && body.set, unset_exit: body.unset_exit }
        }
        Statement::TryStatement(t) => {
            let tried = block(&t.block.body, name);
            // the handler runs after any part of the block: what the block set is not known there
            let caught = t.handler.as_ref().map(|h| block(&h.body.body, name));
            let both = caught.map_or(tried, |c| either(tried, c));
            match t.finalizer.as_ref().map(|f| block(&f.body, name)) {
                Some(f) if f.set || !f.falls => Flow { falls: f.falls && both.falls, set: f.set || both.set, unset_exit: both.unset_exit || f.unset_exit },
                Some(f) => Flow { unset_exit: both.unset_exit || f.unset_exit, ..both },
                None => both,
            }
        }
        Statement::SwitchStatement(sw) => {
            // each case runs on into the next until it leaves: a case is the statements from it to the end
            let has_default = sw.cases.iter().any(|c| c.test.is_none());
            let mut all = Flow { falls: false, set: true, unset_exit: false };
            for (i, _) in sw.cases.iter().enumerate() {
                let mut flow = OPEN;
                for case in &sw.cases[i..] {
                    let breaks = case.consequent.iter().any(|s| matches!(s, Statement::BreakStatement(b) if b.label.is_none()));
                    let before_break: Vec<_> = case.consequent.iter().take_while(|s| !matches!(s, Statement::BreakStatement(_))).collect();
                    for s in before_break {
                        if flow.set || !flow.falls {
                            break;
                        }
                        let next = statement(s, name);
                        flow = Flow { falls: next.falls, set: next.set, unset_exit: flow.unset_exit || next.unset_exit };
                    }
                    if breaks || !flow.falls || flow.set {
                        break;
                    }
                }
                all = either(all, flow);
            }
            if has_default { all } else { either(all, OPEN) }
        }
        _ => OPEN,
    }
}

/// The constructor of [class], if it has one.
fn constructor<'a>(class: &'a Class<'a>) -> Option<&'a Function<'a>> {
    class.body.body.iter().find_map(|m| match m {
        ClassElement::MethodDefinition(m) if m.kind == MethodDefinitionKind::Constructor => Some(&*m.value),
        _ => None,
    })
}

#[derive(Default)]
struct Scan {
    errors: Vec<(Span, String)>,
}

impl<'a> Visit<'a> for Scan {
    fn visit_class(&mut self, class: &Class<'a>) {
        if !class.declare {
            let body = constructor(class).and_then(|f| f.body.as_ref());
            for member in &class.body.body {
                let ClassElement::PropertyDefinition(p) = member else { continue };
                // a readonly one is set by a statement of the constructor itself (construct.rs)
                if p.r#static || p.readonly || p.value.is_some() || p.definite || p.declare || p.optional || p.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition {
                    continue;
                }
                let Some(name) = p.key.static_name() else { continue };
                let Some(name) = name.as_str() else { continue };
                let flow = body.map_or(OPEN, |b| block(&b.statements, name));
                if flow.unset_exit || (flow.falls && !flow.set) {
                    let how = if body.is_some() { "the constructor does not set it on every way through it" } else { "there is no constructor to set it" };
                    self.errors.push((p.span, format!("{name} has no value: {how}. Give it one here (= ..), set it in the constructor, or write {name}! if it is set elsewhere")));
                }
            }
        }
        walk::walk_class(self, class);
    }
}

/// The fields with no value that their constructor does not set, by their place.
pub fn scan<'a>(programs: impl IntoIterator<Item = &'a Program<'a>>) -> Vec<(Span, String)> {
    let mut scan = Scan::default();
    for program in programs {
        scan.visit_program(program);
    }
    scan.errors.sort_by_key(|e| e.0.start);
    scan.errors
}

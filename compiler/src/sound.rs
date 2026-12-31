//! What TypeScript's checker says and the translation alone would let through: a function that ends without its `return`, a variable
//! read before it has a value, `null` given to what does not say `| null`, and a name that starts with `$` (those are the compiler's).
//! With these the compiler refuses such a source without TypeScript beside it.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};

use crate::compiler::Compiler;
use crate::source::Res;
use crate::syntax::strip;
use crate::types::Type;

/// What is read off the text before anything is translated.
#[derive(Default)]
pub struct Sound {
    /// Parameters, fields and variables whose type does not say `| null`: by the place of their name (a field: of its declaration).
    pub not_null: HashSet<u32>,
    pub errors: Vec<(Span, String)>,
}

#[derive(Default)]
struct Names<'a> {
    type_params: HashSet<&'a str>,
}

impl<'a> Visit<'a> for Names<'a> {
    // what an alias stands for is not read off the text: the types say later whether null goes there
    fn visit_ts_type_alias_declaration(&mut self, a: &TSTypeAliasDeclaration<'a>) {
        self.type_params.insert(a.id.name.as_str());
        walk::walk_ts_type_alias_declaration(self, a);
    }

    fn visit_ts_type_parameter(&mut self, p: &TSTypeParameter<'a>) {
        self.type_params.insert(p.name.name.as_str());
        walk::walk_ts_type_parameter(self, p);
    }
}

struct Scan<'a> {
    type_params: HashSet<&'a str>,
    scopes: Vec<HashMap<&'a str, u32>>,
    /// Of each function around: whether what it returns may be null (None: not said).
    returns: Vec<Option<bool>>,
    found: Sound,
}

/// What is said of a declaration with the compiler's own name: it is not read on.
pub const RESERVED: &str = "is the name of the compiler: no declaration has it";

const NOT_NULL: &str = "null given where the type does not say `| null`";

/// The one name that the compiler has itself: `$wts` (`$wts.feature.x`, `$wts.define.NAME`, and what comes later). Every other name
/// that starts with $ is free.
fn reserved(name: &str) -> bool {
    name == "\u{24}wts"
}

fn is_null(e: &Expression) -> bool {
    matches!(strip(e), Expression::NullLiteral(_))
}

impl<'a> Scan<'a> {
    fn says_null(&self, ty: &TSType<'a>) -> bool {
        match ty {
            TSType::TSNullKeyword(_) | TSType::TSUnknownKeyword(_) | TSType::TSAnyKeyword(_) | TSType::TSVoidKeyword(_) | TSType::TSUndefinedKeyword(_) => true,
            TSType::TSUnionType(u) => u.types.iter().any(|t| self.says_null(t)),
            TSType::TSParenthesizedType(p) => self.says_null(&p.type_annotation),
            TSType::TSTypeReference(r) => match &r.type_name {
                TSTypeName::IdentifierReference(name) if name.name == "When" || name.name == "Unless" => r.type_arguments.as_ref().and_then(|t| t.params.get(1)).is_none_or(|t| self.says_null(t)),
                TSTypeName::IdentifierReference(name) if name.name == "Exported" => r.type_arguments.as_ref().and_then(|t| t.params.first()).is_none_or(|t| self.says_null(t)),
                TSTypeName::IdentifierReference(name) => name.name == "externref" || name.name == "exnref" || self.type_params.contains(name.name.as_str()),
                _ => true,
            },
            _ => false,
        }
    }

    fn not_null(&self, annotation: Option<&TSTypeAnnotation<'a>>) -> bool {
        annotation.is_some_and(|a| !self.says_null(&a.type_annotation))
    }

    fn function(&mut self, return_type: Option<&'_ TSTypeAnnotation<'a>>) {
        self.returns.push(return_type.map(|t| self.says_null(crate::jspi::promised(&t.type_annotation).unwrap_or(&t.type_annotation))));
    }
}

impl<'a> Visit<'a> for Scan<'a> {
    fn enter_scope(&mut self, _: ScopeFlags, _: &Cell<Option<ScopeId>>) {
        self.scopes.push(HashMap::new());
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        if reserved(id.name.as_str()) {
            self.found.errors.push((id.span, format!("{} {RESERVED}", id.name)));
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(id.name.as_str(), id.span.start);
        }
    }

    fn visit_property_key(&mut self, key: &PropertyKey<'a>) {
        if let PropertyKey::StaticIdentifier(id) = key
            && reserved(id.name.as_str())
        {
            self.found.errors.push((id.span, format!("{} {RESERVED}", id.name)));
        }
        walk::walk_property_key(self, key);
    }

    fn visit_variable_declarator(&mut self, d: &VariableDeclarator<'a>) {
        // the one way through: `let f: (..) => T = null`, which the converter of Dart writes before a closure that names itself.
        // A parameter, a field and a result of a function type are held to the rule
        let waits = d.init.as_ref().is_some_and(is_null) && d.type_annotation.as_ref().is_some_and(|a| match &a.type_annotation {
            TSType::TSFunctionType(_) => true,
            TSType::TSTypeReference(r) => matches!(&r.type_name, TSTypeName::IdentifierReference(name) if name.name == "Closure"),
            _ => false,
        });
        if !waits && self.not_null(d.type_annotation.as_deref()) {
            self.found.not_null.insert(d.id.span().start);
            if d.init.as_ref().is_some_and(is_null) {
                self.found.errors.push((d.span, NOT_NULL.into()));
            }
        }
        walk::walk_variable_declarator(self, d);
    }

    fn visit_formal_parameter(&mut self, p: &FormalParameter<'a>) {
        if self.not_null(p.type_annotation.as_deref()) {
            self.found.not_null.insert(p.pattern.span().start);
            if p.initializer.as_ref().is_some_and(|e| is_null(e)) {
                self.found.errors.push((p.span, NOT_NULL.into()));
            }
        }
        walk::walk_formal_parameter(self, p);
    }

    fn visit_property_definition(&mut self, p: &PropertyDefinition<'a>) {
        if self.not_null(p.type_annotation.as_deref()) {
            self.found.not_null.insert(p.span.start);
            if p.value.as_ref().is_some_and(is_null) {
                self.found.errors.push((p.span, NOT_NULL.into()));
            }
        }
        walk::walk_property_definition(self, p);
    }

    fn visit_function(&mut self, f: &Function<'a>, flags: ScopeFlags) {
        self.function(f.return_type.as_deref());
        walk::walk_function(self, f, flags);
        self.returns.pop();
    }

    fn visit_arrow_function_expression(&mut self, f: &ArrowFunctionExpression<'a>) {
        self.function(f.return_type.as_deref());
        walk::walk_arrow_function_expression(self, f);
        self.returns.pop();
    }

    fn visit_return_statement(&mut self, r: &ReturnStatement<'a>) {
        if r.argument.as_ref().is_some_and(is_null) && self.returns.last() == Some(&Some(false)) {
            self.found.errors.push((r.span, "null returned where the type does not say `| null`".into()));
        }
        walk::walk_return_statement(self, r);
    }

    fn visit_assignment_expression(&mut self, a: &AssignmentExpression<'a>) {
        if a.operator == AssignmentOperator::Assign
            && is_null(&a.right)
            && let AssignmentTarget::AssignmentTargetIdentifier(name) = &a.left
            && let Some(at) = self.scopes.iter().rev().find_map(|s| s.get(name.name.as_str()))
            && self.found.not_null.contains(at)
        {
            self.found.errors.push((a.span, NOT_NULL.into()));
        }
        walk::walk_assignment_expression(self, a);
    }
}

pub fn scan<'a>(programs: impl IntoIterator<Item = &'a Program<'a>> + Clone) -> Sound {
    let mut names = Names::default();
    for program in programs.clone() {
        names.visit_program(program);
    }
    let mut scan = Scan { type_params: names.type_params, scopes: Vec::new(), returns: Vec::new(), found: Sound::default() };
    for program in programs {
        scan.visit_program(program);
    }
    scan.found.errors.sort_by_key(|e| e.0.start);
    scan.found
}

/// Whether a `break` in [s] leaves [s]'s own loop or switch ([label]: or the statement of that name).
fn breaks_out(s: &Statement, label: Option<&str>, own: bool) -> bool {
    match s {
        Statement::BreakStatement(b) => match (&b.label, label) {
            (Some(l), Some(name)) => l.name == name,
            (None, _) => own,
            _ => false,
        },
        Statement::BlockStatement(b) => b.body.iter().any(|s| breaks_out(s, label, own)),
        Statement::IfStatement(i) => breaks_out(&i.consequent, label, own) || i.alternate.as_ref().is_some_and(|s| breaks_out(s, label, own)),
        Statement::LabeledStatement(l) => breaks_out(&l.body, label, own),
        Statement::TryStatement(t) => {
            t.block.body.iter().any(|s| breaks_out(s, label, own))
                || t.handler.as_ref().is_some_and(|h| h.body.body.iter().any(|s| breaks_out(s, label, own)))
                || t.finalizer.as_ref().is_some_and(|f| f.body.iter().any(|s| breaks_out(s, label, own)))
        }
        Statement::WhileStatement(w) => breaks_out(&w.body, label, false),
        Statement::DoWhileStatement(w) => breaks_out(&w.body, label, false),
        Statement::ForStatement(f) => breaks_out(&f.body, label, false),
        Statement::ForOfStatement(f) => breaks_out(&f.body, label, false),
        Statement::SwitchStatement(w) => w.cases.iter().any(|c| c.consequent.iter().any(|s| breaks_out(s, label, false))),
        _ => false,
    }
}

fn always(test: &Expression) -> bool {
    matches!(strip(test), Expression::BooleanLiteral(b) if b.value)
}

impl<'a> Compiler<'a> {
    /// Whether what stands after [s] is never reached: as TypeScript reads it.
    pub fn ends(&mut self, s: &'a Statement<'a>) -> bool {
        match s {
            Statement::ReturnStatement(_) | Statement::ThrowStatement(_) => true,
            Statement::BlockStatement(b) => self.end(&b.body),
            Statement::IfStatement(i) => match self.decided(&i.test) {
                Some(true) => self.ends(&i.consequent),
                Some(false) => i.alternate.as_ref().is_some_and(|s| self.ends(s)),
                None => self.ends(&i.consequent) && i.alternate.as_ref().is_some_and(|s| self.ends(s)),
            },
            Statement::WhileStatement(w) => always(&w.test) && !breaks_out(&w.body, None, true),
            Statement::DoWhileStatement(w) => (always(&w.test) || self.ends(&w.body)) && !breaks_out(&w.body, None, true),
            Statement::ForStatement(f) => f.test.as_ref().is_none_or(always) && !breaks_out(&f.body, None, true),
            Statement::SwitchStatement(w) => {
                w.cases.iter().any(|c| c.test.is_none())
                    && !w.cases.iter().any(|c| c.consequent.iter().any(|s| breaks_out(s, None, true)))
                    && w.cases.last().is_some_and(|c| self.end(&c.consequent))
            }
            Statement::TryStatement(t) => {
                t.finalizer.as_ref().is_some_and(|f| self.end(&f.body)) || (self.end(&t.block.body) && t.handler.as_ref().is_none_or(|h| self.end(&h.body.body)))
            }
            Statement::LabeledStatement(l) => self.ends(&l.body) && !breaks_out(&l.body, Some(l.label.name.as_str()), false),
            Statement::ExpressionStatement(e) => match strip(&e.expression) {
                Expression::CallExpression(c) => match &c.callee {
                    Expression::Identifier(f) => match self.unique(f.name.as_str(), f.span) {
                        Some(name) => self.function_ids.get(&name).is_some_and(|&f| matches!(self.functions[f].ret, Type::Never)),
                        None => matches!(f.name.as_str(), "trap" | "unreachable"),
                    },
                    _ => false,
                },
                _ => false,
            },
            _ => false,
        }
    }

    pub fn end(&mut self, list: &'a [Statement<'a>]) -> bool {
        list.iter().any(|s| self.ends(s))
    }

    /// A function that gives something gives it on every way to its end.
    pub fn check_end(&mut self, body: &'a FunctionBody<'a>) -> Res<()> {
        let Some(ret) = self.frame().ret.clone().filter(|r| !matches!(r, Type::Void | Type::Never)) else { return Ok(()) };
        // `wtsc closures` reads every source for its function types, also one that a build would refuse here
        if self.end(&body.statements) || crate::closures::collects() || crate::nulls::collects() {
            return Ok(());
        }
        let shown = self.types.show(&ret);
        self.fail(Span::new(body.span.end.saturating_sub(1), body.span.end), format!("the function gives {shown}, and its end is reached without a return"))
    }

    /// `null` written where the parameter, field or variable declared at [at] is given its value.
    pub fn check_null(&mut self, value: &'a Expression<'a>, declared: u32, ty: &Type) -> Res<()> {
        if is_null(value) && self.sound.not_null.contains(&declared) {
            let shown = self.types.show(ty);
            return self.fail(value.span(), format!("null given where {shown} is needed: the type does not say `| null`"));
        }
        Ok(())
    }

    /// The variables of the function that have no value yet.
    pub fn unset(&mut self) -> HashSet<String> {
        self.frame().unset.clone()
    }

    pub fn check_set(&mut self, wat: &str, name: &str, at: Span) -> Res<()> {
        if !self.frame().unset.is_empty() && self.frame().unset.contains(wat) {
            return self.fail(at, format!("{name} is read before it has a value"));
        }
        Ok(())
    }
}

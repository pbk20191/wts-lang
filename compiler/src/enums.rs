//! Members of two enums are not compared: `a === F.B` where `a` is an `E`, `switch (e) { case F.B: }`, as TypeScript refuses them.
//! An enum is a number in the module (`i32`), so the types do not say it: what enum a value is of is read off the text before
//! anything is translated. `E.A`; a variable or a parameter that says `: E`, or a `const` whose value is of `E`; a call of a function
//! that gives an `E`; and a field, getter or method `x` of an object, where every class that has an `x` says that it is the one enum.
//! A number written out goes with any enum, as in TypeScript. What is not known to be of an enum is not held against one.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::{ScopeFlags, ScopeId};

use crate::syntax::strip;

/// What a member of a class is: of the one enum, or not (None: of none, or of two).
type Members = HashMap<String, Option<String>>;

#[derive(Default)]
struct Known {
    /// The enums by the names they go by, also as they are imported (`import { E as K }`).
    enums: HashMap<String, String>,
    /// The names that an enum declaration has.
    declared: HashSet<String>,
    /// Fields, getters and methods of the classes, by their names.
    members: Members,
    /// The functions of the top of the files, by their names: the enum they give.
    functions: HashMap<String, Option<String>>,
}

impl Known {
    /// The enum that [ty] names.
    fn named(&self, ty: Option<&TSTypeAnnotation>) -> Option<String> {
        let TSType::TSTypeReference(r) = &ty?.type_annotation else { return None };
        let TSTypeName::IdentifierReference(n) = &r.type_name else { return None };
        if r.type_arguments.is_some() {
            return None;
        }
        self.enums.get(n.name.as_str()).cloned()
    }

    fn member(&mut self, name: &str, of: Option<String>) {
        let was = self.members.entry(name.to_string()).or_insert_with(|| of.clone());
        if *was != of {
            *was = None;
        }
    }
}

impl<'a> Visit<'a> for Known {
    fn visit_ts_enum_declaration(&mut self, e: &TSEnumDeclaration<'a>) {
        self.enums.insert(e.id.name.to_string(), e.id.name.to_string());
        self.declared.insert(e.id.name.to_string());
    }

    fn visit_import_specifier(&mut self, s: &ImportSpecifier<'a>) {
        if let ModuleExportName::IdentifierName(i) = &s.imported {
            self.enums.entry(s.local.name.to_string()).or_insert_with(|| i.name.to_string());
        }
    }
}

/// The name of a member: `x`, `"x"`.
fn key_name(key: &PropertyKey) -> Option<String> {
    match key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.to_string()),
        PropertyKey::StringLiteral(s) => s.value.as_str().map(String::from),
        _ => None,
    }
}

/// The members and functions, once the enums are known.
struct Shapes<'k>(&'k mut Known);

impl<'a> Visit<'a> for Shapes<'_> {
    fn visit_property_definition(&mut self, p: &PropertyDefinition<'a>) {
        if let Some(name) = key_name(&p.key) {
            let of = self.0.named(p.type_annotation.as_deref());
            self.0.member(&name, of);
        }
    }

    fn visit_method_definition(&mut self, m: &MethodDefinition<'a>) {
        if m.kind != MethodDefinitionKind::Constructor
            && let Some(name) = key_name(&m.key)
        {
            let of = if m.kind == MethodDefinitionKind::Set {
                m.value.params.items.first().and_then(|p| self.0.named(p.type_annotation.as_deref()))
            } else {
                self.0.named(m.value.return_type.as_deref())
            };
            self.0.member(&name, of);
        }
    }

    fn visit_program(&mut self, p: &Program<'a>) {
        for s in &p.body {
            let f = match s {
                Statement::FunctionDeclaration(f) => Some(&**f),
                Statement::ExportDeclaration(e) => match &e.declaration {
                    Declaration::FunctionDeclaration(f) => Some(&**f),
                    _ => None,
                },
                _ => None,
            };
            if let Some((id, f)) = f.and_then(|f| f.id.as_ref().map(|id| (id, f))) {
                let of = self.0.named(f.return_type.as_deref());
                self.0.functions.insert(id.name.to_string(), of);
            }
        }
        walk::walk_program(self, p);
    }
}

struct Scan<'k> {
    known: &'k Known,
    /// The names of each scope: the enum that each is of, or None.
    scopes: Vec<HashMap<String, Option<String>>>,
    errors: Vec<(Span, String)>,
}

impl Scan<'_> {
    fn name(&self, name: &str) -> Option<Option<String>> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    /// The enum that the value of [e] is of, where the text says it.
    fn of(&self, e: &Expression) -> Option<String> {
        match strip(e) {
            Expression::Identifier(i) => self.name(i.name.as_str()).flatten(),
            Expression::StaticMemberExpression(m) => match strip(&m.object) {
                Expression::Identifier(i) if self.name(i.name.as_str()).is_none() && self.known.enums.contains_key(i.name.as_str()) => {
                    self.known.enums.get(i.name.as_str()).cloned()
                }
                _ => self.known.members.get(m.property.name.as_str()).cloned().flatten(),
            },
            Expression::CallExpression(c) => match strip(&c.callee) {
                Expression::Identifier(i) if self.name(i.name.as_str()).is_none() => self.known.functions.get(i.name.as_str()).cloned().flatten(),
                Expression::StaticMemberExpression(m) if !matches!(strip(&m.object), Expression::Identifier(i) if self.known.enums.contains_key(i.name.as_str())) => {
                    self.known.members.get(m.property.name.as_str()).cloned().flatten()
                }
                _ => None,
            },
            Expression::TSAsExpression(a) => match &a.type_annotation {
                TSType::TSTypeReference(r) => match &r.type_name {
                    TSTypeName::IdentifierReference(n) => self.known.enums.get(n.name.as_str()).cloned(),
                    _ => None,
                },
                _ => None,
            },
            Expression::TSNonNullExpression(n) => self.of(&n.expression),
            Expression::ConditionalExpression(c) => self.of(&c.consequent).filter(|a| self.of(&c.alternate).as_ref() == Some(a)),
            _ => None,
        }
    }

    fn compared(&mut self, a: &Expression, b: &Expression, at: Span) {
        if let (Some(x), Some(y)) = (self.of(a), self.of(b))
            && x != y
        {
            self.errors.push((at, format!("{} is of the enum {x} and {} of {y}: members of two enums are never the same", text(a), text(b))));
        }
    }

    fn declare(&mut self, name: &str, of: Option<String>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), of);
        }
    }
}

/// How [e] is shown in a message: its name, or what it is.
fn text(e: &Expression) -> String {
    match strip(e) {
        Expression::Identifier(i) => i.name.to_string(),
        Expression::StaticMemberExpression(m) => match strip(&m.object) {
            Expression::Identifier(i) => format!("{}.{}", i.name, m.property.name),
            Expression::ThisExpression(_) => format!("this.{}", m.property.name),
            _ => format!("..{}", m.property.name),
        },
        _ => "one side".into(),
    }
}

impl<'a> Visit<'a> for Scan<'_> {
    fn enter_scope(&mut self, _: ScopeFlags, _: &Cell<Option<ScopeId>>) {
        self.scopes.push(HashMap::new());
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        // a name of no enum, unless its declaration says one (below, after this)
        self.declare(id.name.as_str(), None);
    }

    fn visit_formal_parameter(&mut self, p: &FormalParameter<'a>) {
        walk::walk_formal_parameter(self, p);
        if let BindingPattern::BindingIdentifier(id) = &p.pattern {
            let of = self.known.named(p.type_annotation.as_deref());
            self.declare(id.name.as_str(), of);
        }
    }

    fn visit_variable_declarator(&mut self, d: &VariableDeclarator<'a>) {
        walk::walk_variable_declarator(self, d);
        if let BindingPattern::BindingIdentifier(id) = &d.id {
            let of = match d.type_annotation.as_deref() {
                Some(t) => self.known.named(Some(t)),
                None => d.init.as_ref().and_then(|e| self.of(e)),
            };
            self.declare(id.name.as_str(), of);
        }
    }

    fn visit_ts_enum_declaration(&mut self, _: &TSEnumDeclaration<'a>) {}

    // an import names what another file has: an enum stays one
    fn visit_import_declaration(&mut self, _: &ImportDeclaration<'a>) {}

    fn visit_binary_expression(&mut self, e: &BinaryExpression<'a>) {
        if e.operator.is_equality() {
            self.compared(&e.left, &e.right, e.span);
        }
        walk::walk_binary_expression(self, e);
    }

    fn visit_switch_statement(&mut self, s: &SwitchStatement<'a>) {
        for case in &s.cases {
            if let Some(test) = &case.test {
                self.compared(&s.discriminant, test, test.span());
            }
        }
        walk::walk_switch_statement(self, s);
    }
}

/// Where members of two enums are compared, by the place.
pub fn scan<'a>(programs: impl IntoIterator<Item = &'a Program<'a>> + Clone) -> Vec<(Span, String)> {
    let mut known = Known::default();
    for p in programs.clone() {
        known.visit_program(p);
    }
    // an import of a name that is no enum (another file's class) is not one
    let declared = std::mem::take(&mut known.declared);
    known.enums.retain(|_, v| declared.contains(v.as_str()));
    // no enum: no value is of one
    if known.enums.is_empty() {
        return Vec::new();
    }
    for p in programs.clone() {
        Shapes(&mut known).visit_program(p);
    }
    let mut scan = Scan { known: &known, scopes: Vec::new(), errors: Vec::new() };
    for p in programs {
        scan.visit_program(p);
    }
    scan.errors.sort_by_key(|e| e.0.start);
    scan.errors
}

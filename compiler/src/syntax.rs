//! Small questions to oxc's syntax tree.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

/// A statement at the top of the file; `export` is taken off.
pub enum Top<'a> {
    Class {
        decl: &'a Class<'a>,
        exported: bool,
    },
    Interface {
        decl: &'a TSInterfaceDeclaration<'a>,
        exported: bool,
    },
    Function {
        decl: &'a Function<'a>,
        span: Span,
        exported: bool,
    },
    Variables {
        decl: &'a VariableDeclaration<'a>,
        exported: bool,
    },
    Enum {
        decl: &'a TSEnumDeclaration<'a>,
        exported: bool,
    },
    Alias {
        decl: &'a TSTypeAliasDeclaration<'a>,
        exported: bool,
    },
    /// Read by `files`: an import, or `export { a }`.
    Names,
    Empty,
    Other(Span),
}

pub fn top<'a>(s: &'a Statement<'a>) -> Top<'a> {
    let span = s.span();
    match s {
        Statement::ClassDeclaration(decl) => Top::Class { decl, exported: false },
        Statement::TSInterfaceDeclaration(decl) => Top::Interface { decl, exported: false },
        Statement::FunctionDeclaration(f) => Top::Function { decl: f, span, exported: false },
        Statement::VariableDeclaration(decl) => Top::Variables { decl, exported: false },
        Statement::TSEnumDeclaration(decl) => Top::Enum { decl, exported: false },
        Statement::TSTypeAliasDeclaration(decl) => Top::Alias { decl, exported: false },
        Statement::ImportDeclaration(_) | Statement::ExportNamedDeclaration(_) | Statement::ExportFromDeclaration(_) => Top::Names,
        Statement::EmptyStatement(_) => Top::Empty,
        Statement::ExportDeclaration(e) => match &e.declaration {
            Declaration::ClassDeclaration(decl) => Top::Class { decl, exported: true },
            Declaration::TSInterfaceDeclaration(decl) => Top::Interface { decl, exported: true },
            Declaration::FunctionDeclaration(f) => Top::Function { decl: f, span, exported: true },
            Declaration::VariableDeclaration(decl) => Top::Variables { decl, exported: true },
            Declaration::TSEnumDeclaration(decl) => Top::Enum { decl, exported: true },
            Declaration::TSTypeAliasDeclaration(decl) => Top::Alias { decl, exported: true },
            _ => Top::Other(span),
        },
        _ => Top::Other(span),
    }
}

/// `a.b` and `a.#b`.
#[derive(Clone, Copy)]
pub struct Member<'a> {
    pub object: &'a Expression<'a>,
    pub name: Span,
    pub span: Span,
    /// `a?.b`
    pub optional: bool,
}

pub fn member<'a>(e: &'a Expression<'a>) -> Option<Member<'a>> {
    e.as_member_expression().and_then(member_of)
}

pub fn member_of<'a>(e: &'a MemberExpression<'a>) -> Option<Member<'a>> {
    match e {
        MemberExpression::StaticMemberExpression(m) => Some(Member { object: &m.object, name: m.property.span, span: m.span, optional: m.optional }),
        MemberExpression::PrivateFieldExpression(m) => Some(Member { object: &m.object, name: m.field.span, span: m.span, optional: m.optional }),
        MemberExpression::ComputedMemberExpression(_) => None,
    }
}

/// What is assigned to.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    Name(&'a IdentifierReference<'a>),
    Member(Member<'a>),
    Index(&'a ComputedMemberExpression<'a>),
    Other(Span),
}

impl<'a> Place<'a> {
    pub fn of(target: &'a SimpleAssignmentTarget<'a>) -> Self {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target {
            return Place::Name(name);
        }
        match target.as_member_expression() {
            Some(MemberExpression::ComputedMemberExpression(i)) => Place::Index(i),
            Some(m) => member_of(m).map_or(Place::Other(target.span()), Place::Member),
            None => Place::Other(target.span()),
        }
    }

    pub fn of_assignment(target: &'a AssignmentTarget<'a>) -> Self {
        target.as_simple_assignment_target().map_or(Place::Other(target.span()), Place::of)
    }
}

/// Without the parentheses around it.
pub fn strip<'a>(e: &'a Expression<'a>) -> &'a Expression<'a> {
    e.without_parentheses()
}

/// A number written out, with or without a minus.
pub fn is_literal(e: &Expression) -> bool {
    match e.without_parentheses() {
        Expression::NumericLiteral(_) => true,
        Expression::UnaryExpression(u) => u.operator == UnaryOperator::UnaryNegation && is_literal(&u.argument),
        _ => false,
    }
}

/// A value written out: a number, true, false or null.
pub fn is_constant(e: &Expression) -> bool {
    matches!(e.without_parentheses(), Expression::BooleanLiteral(_) | Expression::NullLiteral(_)) || is_literal(e)
}

/// The one name of a parameter or a variable.
pub fn single_name<'a>(p: &'a BindingPattern<'a>) -> Option<&'a str> {
    match p {
        BindingPattern::BindingIdentifier(i) => Some(i.name.as_str()),
        _ => None,
    }
}

/// The kinds that are refused, by the name TypeScript has for them.
pub fn expression_kind(e: &Expression) -> &'static str {
    match e {
        Expression::BigIntLiteral(_) => "BigIntLiteral",
        Expression::RegExpLiteral(_) => "RegularExpressionLiteral",
        Expression::TaggedTemplateExpression(_) => "TaggedTemplateExpression",
        Expression::FunctionExpression(_) => "FunctionExpression",
        Expression::ClassExpression(_) => "ClassExpression",
        Expression::AwaitExpression(_) => "AwaitExpression",
        Expression::YieldExpression(_) => "YieldExpression",
        Expression::Super(_) => "SuperKeyword",
        Expression::UnaryExpression(u) => match u.operator {
            UnaryOperator::Typeof => "TypeOfExpression",
            UnaryOperator::Void => "VoidExpression",
            _ => "DeleteExpression",
        },
        Expression::TSSatisfiesExpression(_) => "SatisfiesExpression",
        Expression::TSTypeAssertion(_) => "TypeAssertionExpression",
        Expression::TSInstantiationExpression(_) => "ExpressionWithTypeArguments",
        Expression::ImportExpression(_) => "ImportKeyword",
        _ => "of another kind",
    }
}

pub fn statement_kind(s: &Statement) -> &'static str {
    match s {
        Statement::ForInStatement(_) => "ForInStatement",
        Statement::WithStatement(_) => "WithStatement",
        Statement::DebuggerStatement(_) => "DebuggerStatement",
        Statement::FunctionDeclaration(_) => "FunctionDeclaration",
        Statement::ClassDeclaration(_) => "ClassDeclaration",
        Statement::TSTypeAliasDeclaration(_) => "TypeAliasDeclaration",
        Statement::TSInterfaceDeclaration(_) => "InterfaceDeclaration",
        Statement::TSEnumDeclaration(_) => "EnumDeclaration",
        _ => "of another kind",
    }
}

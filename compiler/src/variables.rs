//! Variables of a function: how one is kept, read and written; and which must be kept in a cell. A closure takes a variable by
//! value. One that a closure takes and that is assigned to is kept in a struct of one field, which both sides hold.

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_syntax::scope::{ScopeFlags, ScopeId};
use std::cell::Cell;

use crate::compiler::{Compiler, Local};
use crate::fx::{HashMap, HashSet};
use crate::types::Type;

/// Variables by the place of their name in the text.
#[derive(Default)]
pub struct Cells {
    captured: HashSet<u32>,
    assigned: HashSet<u32>,
    /// Declared in the head of a `for`: JavaScript has a new one for each turn.
    loop_heads: HashSet<u32>,
}

impl Cells {
    pub fn has(&self, variable: u32) -> bool {
        self.captured.contains(&variable) && self.assigned.contains(&variable)
    }

    pub fn is_assigned(&self, variable: u32) -> bool {
        self.assigned.contains(&variable)
    }

    pub fn is_loop_head(&self, variable: u32) -> bool {
        self.loop_heads.contains(&variable)
    }
}

struct Scope<'a> {
    /// How many functions it is in.
    depth: usize,
    names: HashMap<&'a str, u32>,
}

#[derive(Default)]
struct Scan<'a> {
    scopes: Vec<Scope<'a>>,
    found: Cells,
}

impl<'a> Scan<'a> {
    fn depth(&self) -> usize {
        self.scopes.last().map_or(0, |s| s.depth)
    }

    fn resolve(&self, name: &str) -> Option<(usize, u32)> {
        self.scopes.iter().rev().find_map(|s| s.names.get(name).map(|&v| (s.depth, v)))
    }
}

impl<'a> Visit<'a> for Scan<'a> {
    fn enter_scope(&mut self, flags: ScopeFlags, _: &Cell<Option<ScopeId>>) {
        self.scopes.push(Scope { depth: self.depth() + usize::from(flags.is_function()), names: HashMap::default() });
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_binding_identifier(&mut self, id: &BindingIdentifier<'a>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.names.insert(id.name.as_str(), id.span.start);
        }
    }

    /// The name is there after its value, not before.
    fn visit_variable_declarator(&mut self, d: &VariableDeclarator<'a>) {
        if let Some(init) = &d.init {
            self.visit_expression(init);
        }
        self.visit_binding_pattern(&d.id);
    }

    fn visit_for_statement_init(&mut self, init: &ForStatementInit<'a>) {
        if let ForStatementInit::VariableDeclaration(v) = init {
            self.found.loop_heads.extend(v.declarations.iter().filter_map(|d| d.id.get_binding_identifier()).map(|id| id.span.start));
        }
        walk::walk_for_statement_init(self, init);
    }

    fn visit_identifier_reference(&mut self, name: &IdentifierReference<'a>) {
        if let Some((depth, variable)) = self.resolve(name.name.as_str())
            && depth < self.depth()
        {
            self.found.captured.insert(variable);
        }
    }

    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target
            && let Some((_, variable)) = self.resolve(name.name.as_str())
        {
            self.found.assigned.insert(variable);
        }
        walk::walk_simple_assignment_target(self, target);
    }
}

pub fn find_cells<'a>(programs: impl IntoIterator<Item = &'a Program<'a>>) -> Cells {
    let mut scan = Scan::default();
    for program in programs {
        scan.visit_program(program);
    }
    scan.found
}

impl<'a> Compiler<'a> {
    /// The Wasm type of the local itself.
    pub fn local_type(&mut self, l: &Local) -> String {
        if l.cell { format!("(ref null $cell.{})", self.types.cell(&l.ty)) } else { self.types.wasm(&l.ty) }
    }

    pub fn read_local(&mut self, l: &Local) -> String {
        if l.cell { Self::checked(format!("(struct.get $cell.{} $v (local.get ${}))", self.types.cell(&l.ty), l.wat), &l.ty) } else { cat!("(local.get $", l.wat, ")") }
    }

    pub fn write_local(&mut self, l: &Local, value: &str) -> String {
        if l.cell { format!("(struct.set $cell.{} $v (local.get ${}) {value})", self.types.cell(&l.ty), l.wat) } else { cat!("(local.set $", l.wat, " ", value, ")") }
    }

    /// The first value of a variable: a cell is made at each declaration, so each turn of a loop has its own.
    pub fn start_local(&mut self, l: &Local, value: Option<&str>) -> String {
        match (l.cell, value) {
            (true, Some(value)) => cat!("(local.set $", l.wat, " ", self.new_cell(&l.ty, value), ")"),
            (true, None) => format!("(local.set ${} (struct.new_default $cell.{}))", l.wat, self.types.cell(&l.ty)),
            (false, Some(value)) => cat!("(local.set $", l.wat, " ", value, ")"),
            (false, None) => String::new(),
        }
    }

    pub fn new_cell(&mut self, ty: &Type, value: &str) -> String {
        format!("(struct.new $cell.{} {value})", self.types.cell(ty))
    }
}

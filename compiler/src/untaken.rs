//! What is named only on a side that the build does not take (`if ($wts.feature.x) { f(); }` without the feature): a function or a class
//! of the top of a file that nothing else names is not written. Decided from the sources, before anything is translated: a name counts
//! as taken wherever it stands outside such a side, also in a function that itself is not written.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::Span;

use crate::compiler::Compiler;
use crate::features::known_bool;
use crate::fx::HashSet;

#[derive(Default)]
struct Scan<'a> {
    /// How many sides that are not taken are around.
    depth: u32,
    taken: Vec<(&'a str, Span)>,
    untaken: Vec<(&'a str, Span)>,
}

impl<'a> Scan<'a> {
    fn side(&mut self, taken: bool, visit: impl FnOnce(&mut Self)) {
        self.depth += u32::from(!taken);
        visit(self);
        self.depth -= u32::from(!taken);
    }
}

impl<'a> Visit<'a> for Scan<'a> {
    fn visit_identifier_reference(&mut self, i: &IdentifierReference<'a>) {
        let list = if self.depth == 0 { &mut self.taken } else { &mut self.untaken };
        list.push((i.name.as_str(), i.span));
    }

    fn visit_if_statement(&mut self, s: &IfStatement<'a>) {
        let Some(holds) = known_bool(&s.test) else { return walk::walk_if_statement(self, s) };
        self.side(holds, |v| v.visit_statement(&s.consequent));
        if let Some(other) = &s.alternate {
            self.side(!holds, |v| v.visit_statement(other));
        }
    }

    fn visit_conditional_expression(&mut self, c: &ConditionalExpression<'a>) {
        let Some(holds) = known_bool(&c.test) else { return walk::walk_conditional_expression(self, c) };
        self.side(holds, |v| v.visit_expression(&c.consequent));
        self.side(!holds, |v| v.visit_expression(&c.alternate));
    }

    fn visit_logical_expression(&mut self, l: &LogicalExpression<'a>) {
        // `a && b` with a false, `a || b` with a true: b is not reached
        let right = match (l.operator, known_bool(&l.left)) {
            (LogicalOperator::And, Some(left)) => left,
            (LogicalOperator::Or, Some(left)) => !left,
            _ => return walk::walk_logical_expression(self, l),
        };
        self.side(right, |v| v.visit_expression(&l.right));
    }
}

impl<'a> Compiler<'a> {
    /// The functions and classes that are named, and only where the build does not go.
    pub fn mark_untaken(&mut self) {
        let mut scan = Scan::default();
        // the names, and after each statement of the top of a file, how many there were and the function or class it declares
        let mut ends = Vec::new();
        for file in &self.files {
            for s in &file.program.body {
                let declared = match s {
                    Statement::ExportDeclaration(e) => Some(&e.declaration),
                    _ => s.as_declaration(),
                };
                let owner = match declared {
                    Some(Declaration::FunctionDeclaration(f)) => f.id.as_ref(),
                    Some(Declaration::ClassDeclaration(c)) => c.id.as_ref(),
                    _ => None,
                };
                scan.visit_statement(s);
                ends.push((scan.taken.len(), owner));
            }
        }
        if scan.untaken.is_empty() || self.export_all {
            return;
        }
        // what names what: by the function or class of the top of a file that the name stands in (None: outside of them)
        // each pair once: a name is named many times in one function
        let mut taken: HashSet<(Rc<str>, Option<Rc<str>>)> = HashSet::default();
        let mut from = 0;
        for (end, owner) in ends {
            let owner = owner.and_then(|id| self.unique(id.name.as_str(), id.span));
            taken.extend(scan.taken[from..end].iter().filter_map(|&(name, at)| self.unique(name, at)).map(|name| (name, owner.clone())));
            from = end;
        }
        let kept: HashSet<Rc<str>> = self.functions.iter().filter(|f| f.exported.is_some()).map(|f| f.name.clone()).collect();
        let named: HashSet<Rc<str>> = scan.untaken.iter().filter_map(|(name, at)| self.unique(name, *at)).filter(|name| !kept.contains(name)).collect();
        // what is named from something that is not written itself does not count: until nothing changes
        loop {
            let reached: HashSet<&Rc<str>> = taken.iter().filter(|(name, owner)| owner.as_ref().is_none_or(|o| o != name && !self.unwritten.contains(o))).map(|(name, _)| name).collect();
            // and what such a thing names is looked at in its turn
            let below = taken.iter().filter(|(_, owner)| owner.as_ref().is_some_and(|o| self.unwritten.contains(o))).map(|(name, _)| name);
            let next: HashSet<Rc<str>> = named.iter().chain(below).filter(|name| !reached.contains(name) && !kept.contains(*name)).cloned().collect();
            if next.len() == self.unwritten.len() {
                break;
            }
            self.unwritten = next;
        }
    }

    /// Whether the class is left out of the module (untaken.rs): never one that another module knows, that has subclasses, or that has statics.
    pub fn is_unwritten(&self, class: usize) -> bool {
        let c = &self.classes[class];
        !self.unwritten.is_empty() && self.unwritten.contains(&c.me.name) && !c.shared && c.subclasses.is_empty() && !self.foreign.classes.contains_key(&class) && !c.decl.body.body.iter().any(|m| m.r#static())
    }
}

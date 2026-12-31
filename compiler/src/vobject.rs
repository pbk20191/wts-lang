//! `VObject`: the class that every class with a table of methods is under. A rule of the language, seen in the source:
//!
//! - a class that does not say `extends VObject` (itself or through its bases) is a *plain* struct: its fields and nothing else. Its
//!   methods are functions that are called by name. A subclass adds fields and methods, and does not override; it implements no
//!   interface;
//! - a class under `VObject` has the table: `$vt` is the first field of `$VObject`, the type that all of them are under, and the table
//!   of each is under `$VObject.vt` (which has the places of the interfaces' methods). Overriding and `implements` are for these.
//!
//! `instanceof`, `as`, `unknown` and `typeId` go by the Wasm type and need no table: they are the same for both kinds.
//! `wtsc vobject` says where `extends VObject` is missing, and writes it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use oxc_span::Span;

use crate::compiler::Compiler;
use crate::files::ModuleTable;
use crate::source::Res;
use crate::types::ClassId;

/// The name in a source. One place, so that it can be another.
pub const BASE: &str = "VObject";
const EXTENDS: &str = " extends VObject";
const SUPER: &str = " super();";
const OVERRIDE: &str = "override ";

/// `wtsc vobject`: every place is found, none is refused.
pub static COLLECT: AtomicBool = AtomicBool::new(false);

fn calls_super(body: &oxc_ast::ast::FunctionBody) -> bool {
    use oxc_ast::ast::{Expression, Statement};
    body.statements.iter().any(|s| matches!(s, Statement::ExpressionStatement(e) if matches!(&e.expression, Expression::CallExpression(k) if matches!(k.callee, Expression::Super(_)))))
}

impl<'a> Compiler<'a> {
    /// Which classes are plain: none of their bases says `extends VObject`.
    pub fn mark_plain(&mut self) {
        for class in 0..self.classes.len() {
            let mut next = Some(class);
            let mut steps = 0;
            let mut under = false;
            while let Some(c) = next.filter(|_| steps <= self.classes.len()) {
                under |= self.classes[c].under_base;
                next = self.classes[c].base;
                steps += 1;
            }
            self.classes[class].plain = !under;
            self.classes[class].is_reached = under;
        }
    }

    /// [class] is plain and does [what], which needs the table.
    pub fn needs_base(&mut self, class: ClassId, at: Span, what: String) -> Res<()> {
        let mut root = class;
        let mut steps = 0;
        while let Some(base) = self.classes[root].base.filter(|_| steps <= self.classes.len()) {
            root = base;
            steps += 1;
        }
        if let Some((theirs, _, _)) = self.foreign_base(class) {
            return self.fail(at, format!("{what}: {} is a type of another module, with no table of methods. Nothing of it is overridden, and no class under it implements an interface", self.classes[theirs].me.name));
        }
        let decl = self.classes[root].decl;
        let name = self.classes[root].me.name.split('<').next().unwrap_or_default().to_string();
        let Some(found) = &mut self.needs_base else {
            return self.fail(at, format!("{what}: that needs the table of methods. Extend {BASE} to do it: class {name} extends {BASE}"));
        };
        // after the name and its type parameters
        let after = decl.type_parameters.as_ref().map(|t| t.span.end).or(decl.id.as_ref().map(|i| i.span.end));
        if let Some(after) = after
            && !found.contains(&(after, EXTENDS))
        {
            found.push((after, EXTENDS));
            // and with it, what TypeScript asks of a class that extends
            let body = self.classes[root].constructor.as_ref().and_then(|k| k.decl.value.body.as_deref());
            if let Some(body) = body.filter(|b| !calls_super(b)) {
                found.push((body.span.start + 1, SUPER));
            }
        }
        Ok(())
    }

    /// `override` is written on every method that a base has too, and on no other.
    pub fn needs_override(&mut self, class: ClassId, m: &crate::compiler::Method<'a>, has: bool) -> Res<()> {
        let (mine, name) = (self.classes[class].me.name.clone(), m.name);
        if !has {
            return self.fail(m.decl.span, format!("{mine}.{name} says override, and no base of {mine} has a {name}"));
        }
        // after `static` there is none: a method of the class itself is not overridden
        let at = m.decl.span.start;
        match &mut self.needs_base {
            Some(found) => {
                if !found.contains(&(at, OVERRIDE)) {
                    found.push((at, OVERRIDE));
                }
                Ok(())
            }
            None => self.fail(m.decl.span, format!("{mine}.{name} is a method of a base too: it says override")),
        }
    }

    /// TypeScript asks the constructor of a class that extends anything for super(): where it is missing.
    pub fn check_supers(&mut self) -> Res<()> {
        for class in 0..self.classes.len() {
            let c = &self.classes[class];
            let Some(body) = c.constructor.as_ref().filter(|_| c.under_base).and_then(|k| k.decl.value.body.as_deref()) else { continue };
            if calls_super(body) {
                continue;
            }
            let at = body.span.start + 1;
            match &mut self.needs_base {
                Some(found) => {
                    if !found.contains(&(at, SUPER)) {
                        found.push((at, SUPER));
                    }
                }
                None => {
                    let (refused, decl) = (self.fail(body.span, format!("{} extends {BASE}: its constructor calls super() first", c.me.name)), c.decl);
                    self.declared(refused, decl.id.as_ref().map(|id| id.name.as_str()).as_slice(), body.span)?;
                }
            }
        }
        Ok(())
    }
}

/// The places where ` extends VObject` is to be written; [write]: written.
pub fn fix(sources: &[PathBuf], modules: &ModuleTable, write: bool) -> Result<(), String> {
    COLLECT.store(true, Ordering::Relaxed);
    let places = crate::compiler::with_classes(sources, modules, false, |compiler| {
        let mut found = compiler.needs_base.take().unwrap_or_default();
        found.sort_unstable();
        Ok(found
            .into_iter()
            .map(|(at, what)| {
                let span = Span::new(at, at);
                let file = compiler.src.file_at(span);
                let name_start = compiler.src.text[..at as usize].rfind("class ").map_or(at as usize, |i| i + 6);
                (compiler.files[file].path.clone(), at as usize - compiler.src.files[file].1, compiler.src.place(span), if what == OVERRIDE { "override".to_string() } else if what == SUPER { "super()".to_string() } else { compiler.src.text[name_start..at as usize].to_string() }, what)
            })
            .collect::<Vec<_>>())
    })?;
    for (_, _, place, name, _) in &places {
        println!("{place}: {name}");
    }
    if write {
        // from the end of each file, so that the places before stay where they are
        for (path, at, _, _, what) in places.iter().rev() {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let text = format!("{}{what}{}", &text[..*at], &text[*at..]);
            std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

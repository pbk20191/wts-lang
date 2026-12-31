//! `type Op = (x: i32) => i32;`, `type Row<T> = T[] | null;`: another name for a type. Nothing is made of it: where the name stands
//! the type is read, in the place and with the names of its declaration.

use std::collections::HashMap;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::GetSpan;

use crate::compiler::Compiler;
use crate::source::Res;
use crate::types::Type;

/// One that names itself has no end; TypeScript says so too.
const DEEPEST: usize = 32;

#[derive(Default)]
pub struct Aliases<'a> {
    pub declared: HashMap<Rc<str>, &'a TSTypeAliasDeclaration<'a>>,
    depth: usize,
}

impl<'a> Compiler<'a> {
    fn alias_named(&self, r: &'a TSTypeReference<'a>) -> Option<&'a TSTypeAliasDeclaration<'a>> {
        let TSTypeName::IdentifierReference(name) = &r.type_name else { return None };
        if self.aliases.declared.is_empty() || self.env.contains_key(name.name.as_str()) {
            return None;
        }
        self.aliases.declared.get(&self.unique(name.name.as_str(), r.span)?).copied()
    }

    /// What [t] is written as behind the names that stand for it: for what is read off the text of a type (`u8`, `Table<..>`, `[i32, f64]`).
    pub fn through(&self, t: &'a TSType<'a>) -> &'a TSType<'a> {
        let mut t = t;
        for _ in 0..DEEPEST {
            let TSType::TSTypeReference(r) = t else { break };
            let Some(alias) = self.alias_named(r).filter(|a| a.type_parameters.is_none()) else { break };
            t = &alias.type_annotation;
        }
        t
    }

    /// The type that an alias stands for. None: [r] names none.
    pub fn alias_type(&mut self, r: &'a TSTypeReference<'a>) -> Res<Option<Type>> {
        let Some(alias) = self.alias_named(r) else { return Ok(None) };
        let name = alias.id.name.as_str();
        let parameters = alias.type_parameters.as_ref().map_or(&[][..], |p| p.params.as_slice());
        let given = r.type_arguments.as_ref().map_or(&[][..], |t| t.params.as_slice());
        if given.len() > parameters.len() {
            return self.fail(r.span, format!("{name} takes {} types", parameters.len()));
        }
        if self.aliases.depth == DEEPEST {
            return self.fail(alias.span, format!("the type {name} names itself: a class can, an alias has no end"));
        }
        let mut env: HashMap<&'a str, Type> = HashMap::new();
        for (i, p) in parameters.iter().enumerate() {
            let ty = match (given.get(i), &p.default) {
                (Some(t), _) => self.type_of(t)?,
                (None, Some(t)) => {
                    let outer = std::mem::replace(&mut self.env, Rc::new(env.clone()));
                    let ty = self.type_of(t);
                    self.env = outer;
                    ty?
                }
                (None, None) => return self.fail(r.type_name.span(), format!("{name} takes {} types", parameters.len())),
            };
            env.insert(p.name.name.as_str(), ty);
        }
        let outer = std::mem::replace(&mut self.env, Rc::new(env));
        self.aliases.depth += 1;
        let ty = self.type_of(&alias.type_annotation);
        self.aliases.depth -= 1;
        self.env = outer;
        ty.map(Some)
    }
}

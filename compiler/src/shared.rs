//! Classes that cross the border of the module.
//!
//! A class is the same Wasm type in every module that declares it alike: its fields, its base, the methods that say `@open` or
//! `abstract`, in their order (groups.rs, interfaces.rs). Nothing of it is found from the rest of a program, so there is nothing to
//! say at the build. What is left to know here is where an *object* may come from another module: it may be of a class below that
//! this module does not see, so a call of an open method goes through the table there, and by name only where nothing crosses.
//!
//! What may cross: numbers, strings, `unknown`, plain classes, classes under `VObject`, arrays and copies of generic classes. Not a
//! class that implements an interface (its places are of one module), and no function value (what it is made as is found from the
//! program). `--shared <file>` says of a file that its classes cross where no signature does, and has them checked for that.

use std::collections::HashSet;

use crate::compiler::Compiler;
use crate::source::Res;
use crate::types::{ClassId, Type};

/// The classes that a type leads to; `any`: `unknown` or an interface does, which may be any.
#[derive(Default)]
struct Reached {
    classes: Vec<ClassId>,
    any: bool,
}

impl<'a> Compiler<'a> {
    /// The classes that [ty] names; Err: what does not cross.
    fn named(ty: &Type, out: &mut Vec<ClassId>) -> Result<(), &'static str> {
        match ty {
            Type::Ref(c) => out.push(c.id),
            Type::Maybe(inner) | Type::Opt(inner) => Self::named(inner, out)?,
            Type::Interface(_) => return Err("an interface"),
            // an array or a function type of another module's binary is that module's, by name (foreign.rs)
            t if crate::module::crossing_type(t) => {}
            Type::Array(e) => Self::named(&e.ty, out)?,
            Type::Fn(_) | Type::Bare(_) => return Err("a function value"),
            _ => {}
        }
        Ok(())
    }

    fn leads_to(ty: &Type, out: &mut Reached) {
        match ty {
            Type::Ref(c) => out.classes.push(c.id),
            Type::Maybe(inner) | Type::Opt(inner) => Self::leads_to(inner, out),
            Type::Interface(_) | Type::Thrown => out.any = true,
            Type::Array(e) => Self::leads_to(&e.ty, out),
            Type::Fn(s) | Type::Bare(s) => s.params.iter().chain([&s.ret]).for_each(|t| Self::leads_to(t, out)),
            Type::Tuple(all) => all.iter().for_each(|t| Self::leads_to(t, out)),
            _ => {}
        }
    }

    /// The types of the fields and the methods of [class], and where they are said.
    fn types_in(&self, class: ClassId) -> Vec<(Type, oxc_span::Span)> {
        let c = &self.classes[class];
        c.fields.iter().map(|f| (f.ty.clone(), f.at)).chain(c.methods.iter().flat_map(|m| m.params.iter().map(|p| (p.ty.clone(), p.at)).chain([(m.ret.clone(), m.decl.span)]))).collect()
    }

    /// Before the classes are linked: what a declared module takes and gives may cross, and which classes have objects that do.
    pub fn mark_shared(&mut self, given: &[std::path::PathBuf]) -> Res<()> {
        let mut said: Vec<ClassId> = Vec::new();
        for path in given {
            let Some(at) = self.files.iter().position(|f| f.path == *path) else { return Err(format!("--shared {}: no file of the module", path.display())) };
            said.extend((0..self.classes.len()).filter(|&c| self.src.file_at(self.classes[c].decl.span) == at));
        }
        let mut from = Reached::default();
        for f in &self.functions {
            let types = || f.params.iter().map(|p| &p.ty).chain([&f.ret]);
            if f.from.as_ref().is_some_and(|from| from.module != crate::outside::ENV) {
                // a function type of numbers alone is the same type in every module (module.rs)
                for ty in types().filter(|t| !crate::module::crossing_bare(t)) {
                    if let Err(what) = Self::named(ty, &mut said) {
                        return self.fail(f.decl.span, format!("a function of another module takes and gives numbers, bool, string, externref, classes, arrays and the types of its own binary: not {what}"));
                    }
                }
            }
            if f.from.is_some() || f.exported.is_some() {
                types().for_each(|t| Self::leads_to(t, &mut from));
            }
        }
        // what is said to cross, and all that hangs on it, can
        let mut checked = HashSet::new();
        while let Some(class) = said.pop() {
            from.classes.push(class);
            if self.classes[class].view.is_some() || self.foreign.classes.contains_key(&class) || !checked.insert(class) {
                continue;
            }
            let c = &self.classes[class];
            if !c.implements.is_empty() {
                return self.fail(c.decl.span, format!("{} crosses to another module: it implements no interface (an interface is of one module)", c.me.name));
            }
            said.extend(c.base);
            for (ty, at) in self.types_in(class) {
                if let Err(what) = Self::named(&ty, &mut said) {
                    return self.fail(at, format!("{} crosses to another module: {what} is of one module", self.classes[class].me.name));
                }
            }
        }
        // where an object of another module may stand: the classes above, those below, and what they hold
        let mut done = HashSet::new();
        while let Some(class) = from.classes.pop().filter(|_| !from.any) {
            if !done.insert(class) {
                continue;
            }
            from.classes.extend(self.classes[class].base);
            from.classes.extend((0..self.classes.len()).filter(|&c| self.classes[c].base == Some(class)));
            for (ty, _) in self.types_in(class) {
                Self::leads_to(&ty, &mut from);
            }
        }
        for class in 0..self.classes.len() {
            // a build by modules: an object of any class may come from another module of the program (units.rs)
            self.classes[class].shared = self.units.is_some() || from.any || done.contains(&class);
        }
        Ok(())
    }
}

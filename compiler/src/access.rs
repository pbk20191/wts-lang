//! `private` and `protected`: who may name a member. Nothing is made of them in the module; a source that names a member where it
//! says it may not be named is refused, as TypeScript refuses it. `private`: inside the class that declares it, of whatever copy of a
//! generic. `protected`: inside that class and those below it; and a member of the object is named through an object of the class
//! the code stands in, or of one below it. Where the code stands is where it is written: a static method and a closure in a
//! method are code of the class.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::Compiler;
use crate::source::Res;
use crate::types::ClassId;

impl<'a> Compiler<'a> {
    /// The class, itself or a base going up, whose declaration has a member [name], and what it says of who names it.
    fn declared_access(&self, class: ClassId, name: &str, is_static: bool) -> Option<(ClassId, TSAccessibility)> {
        let mut at = Some(class);
        while let Some(c) = at {
            for member in &self.classes[c].decl.body.body {
                let (key, static_, said) = match member {
                    ClassElement::PropertyDefinition(p) => (&p.key, p.r#static, p.accessibility),
                    ClassElement::MethodDefinition(m) if m.kind != MethodDefinitionKind::Constructor => (&m.key, m.r#static, m.accessibility),
                    _ => continue,
                };
                // a plain name is held against [name] as it is, without the name being made
                let same = match key {
                    PropertyKey::StaticIdentifier(id) => id.name == name,
                    _ => key.static_name().is_some_and(|n| n == name),
                };
                if static_ == is_static && same {
                    return Some((c, said.unwrap_or(TSAccessibility::Public)));
                }
            }
            at = self.classes[c].base;
        }
        None
    }

    /// The class whose code [at] stands in: the innermost class around it in the text, also in a static method or a closure.
    fn class_around(&self, at: Span) -> Option<ClassId> {
        let around = |c: &&crate::compiler::Class<'a>| c.decl.span.start <= at.start && at.end <= c.decl.span.end;
        self.classes.iter().filter(around).min_by_key(|c| c.decl.span.size()).map(|c| c.me.id)
    }

    /// The two are one class, perhaps two copies of one generic.
    fn same_class(&self, a: ClassId, b: ClassId) -> bool {
        std::ptr::eq(self.classes[a].decl, self.classes[b].decl)
    }

    /// [class] is [above], or below it.
    fn is_under(&self, class: ClassId, above: ClassId) -> bool {
        let mut at = Some(class);
        while let Some(c) = at {
            if self.same_class(c, above) {
                return true;
            }
            at = self.classes[c].base;
        }
        false
    }

    /// [name] of [class] (of its objects, or `static`) is named at [at]: by code of the class it says, or `Err`.
    pub fn may_name(&self, class: ClassId, name: &str, is_static: bool, at: Span) -> Res<()> {
        let Some((owner, said)) = self.declared_access(class, name, is_static) else { return Ok(()) };
        if said == TSAccessibility::Public {
            return Ok(());
        }
        let here = self.class_around(at);
        let owner_name = &self.classes[owner].me.name;
        match said {
            TSAccessibility::Public => Ok(()),
            TSAccessibility::Private if here.is_some_and(|h| self.same_class(h, owner)) => Ok(()),
            TSAccessibility::Private => self.fail(at, format!("{name} is private: only the code of {owner_name} names it")),
            TSAccessibility::Protected => match here {
                Some(h) if self.is_under(h, owner) && (is_static || self.is_under(class, h)) => Ok(()),
                Some(h) if self.is_under(h, owner) => {
                    self.fail(at, format!("{name} is protected: the code of {} names it through an object of {0} or of a class below it", self.classes[h].me.name))
                }
                _ => self.fail(at, format!("{name} is protected: only the code of {owner_name} and of the classes below it names it")),
            },
        }
    }

    /// `new C(..)` at [at]: a constructor that says `private` makes objects in the code of its class, `protected` in that of the
    /// classes below it too.
    pub fn may_make(&self, class: ClassId, at: Span) -> Res<()> {
        let Some(owner) = self.classes[class].constructor_owner else { return Ok(()) };
        let said = self.classes[owner].constructor.as_ref().and_then(|k| k.decl.accessibility).unwrap_or(TSAccessibility::Public);
        // where the code stands is looked for only when it matters (it goes over every class)
        if said == TSAccessibility::Public {
            return Ok(());
        }
        let here = self.class_around(at);
        let name = &self.classes[owner].me.name;
        match said {
            TSAccessibility::Public => Ok(()),
            TSAccessibility::Private if here.is_some_and(|h| self.same_class(h, owner)) => Ok(()),
            TSAccessibility::Protected if here.is_some_and(|h| self.is_under(h, owner)) => Ok(()),
            TSAccessibility::Private => self.fail(at, format!("the constructor of {name} is private: only the code of {name} makes an object of it")),
            TSAccessibility::Protected => {
                self.fail(at, format!("the constructor of {name} is protected: only the code of {name} and of the classes below it makes an object of it"))
            }
        }
    }

    /// A class says of a member of a base no less than the base says: no member over one that is private, none less open than the
    /// one it is over; and none extends a class whose constructor is private.
    pub fn check_access_below(&mut self) -> Res<()> {
        let rank = |a: TSAccessibility| match a {
            TSAccessibility::Public => 2,
            TSAccessibility::Protected => 1,
            TSAccessibility::Private => 0,
        };
        // each one that is refused is told (Compiler::declared)
        let mut refused = Vec::new();
        for class in &self.classes {
            let Some(base) = class.base else { continue };
            if let Some(h) = class.decl.heritage.as_ref()
                && let Some(owner) = self.classes[base].constructor_owner
                && self.classes[owner].constructor.as_ref().and_then(|k| k.decl.accessibility) == Some(TSAccessibility::Private)
            {
                refused.push((
                    self.fail(h.expression.span(), format!("the constructor of {} is private: no class extends it", self.classes[owner].me.name)),
                    class.decl.id.as_ref().map(|id| id.name.as_str()),
                    class.decl.span,
                ));
            }
            for member in &class.decl.body.body {
                let (key, is_static, said, at) = match member {
                    ClassElement::PropertyDefinition(p) => (&p.key, p.r#static, p.accessibility, p.key.span()),
                    ClassElement::MethodDefinition(m) if m.kind != MethodDefinitionKind::Constructor => (&m.key, m.r#static, m.accessibility, m.key.span()),
                    _ => continue,
                };
                let Some(name) = key.static_name() else { continue };
                let Some(name) = name.as_str() else { continue };
                let Some((above, was)) = self.declared_access(base, name, is_static) else { continue };
                let said = said.unwrap_or(TSAccessibility::Public);
                let above = &self.classes[above].me.name;
                if was == TSAccessibility::Private {
                    refused.push((self.fail(at, format!("{name} is private in {above}: a class below it has no member of that name")), key_name(key), member.span()));
                } else if rank(said) < rank(was) {
                    refused.push((
                        self.fail(at, format!("{name} is {} in {above}: here it is no less", if was == TSAccessibility::Public { "public" } else { "protected" })),
                        key_name(key),
                        member.span(),
                    ));
                }
            }
        }
        for (done, name, at) in refused {
            self.declared(done, name.as_slice(), at)?;
        }
        Ok(())
    }
}

/// The name of a member, as it is written.
fn key_name<'a>(key: &'a PropertyKey<'a>) -> Option<&'a str> {
    match key {
        PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
        _ => None,
    }
}

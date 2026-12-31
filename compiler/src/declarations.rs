//! What the file declares: classes with their members, functions, variables; and how the classes hang together.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{self, Compiler, Constructor, Field, FunctionDecl, Global, Method, Param};
use crate::fx::HashMap;
use crate::generics::Env;
use crate::named::Named;
use crate::source::Res;
use crate::syntax::{Top, single_name, top};
use crate::types::{ClassId, ClassRef, Type};

const MODIFIERS: &str = "of the modifiers there are private, protected, public, static, readonly, override, and abstract on a class and a method";
const MEMBER: &str = "this member is not in the subset";

impl<'a> Compiler<'a> {
    pub fn new_class(&mut self, name: Rc<str>, decl: &'a Class<'a>, env: Env<'a>) -> ClassId {
        let id = self.classes.len();
        self.class_ids.insert(name.clone(), id);
        // m<T>(): a generic function that takes `this`; its copies are made where it is called
        for m in &decl.body.body {
            if let ClassElement::MethodDefinition(m) = m
                && m.value.type_parameters.is_some()
                && m.kind == MethodDefinitionKind::Method
                && m.value.body.is_some()
            {
                let own = self.src.text_of(m.key.span());
                let whole: Rc<str> = if m.r#static { cat!(name, "::", own) } else { cat!(name, ".", own) }.into();
                self.methods_of.insert(whole.clone(), (!m.r#static).then_some(id));
                self.templates.insert(whole, crate::generics::Template::Function(&m.value));
            }
        }
        self.classes.push(compiler::Class {
            me: ClassRef { id, name },
            decl,
            env,
            base: None,
            implements: Vec::new(),
            is_reached: false,
            under_base: false,
            plain: true,
            fields: Vec::new(),
            all_fields: Vec::new(),
            methods: Vec::new(),
            index: None,
            is_iterated: false,
            view: None,
            element: None,
            constructor: None,
            constructor_owner: None,
            rest: false,
            subclasses: Vec::new(),
            shared: false,
            slots: Vec::new(),
            table: id,
        });
        id
    }

    pub fn new_function(&mut self, f: FunctionDecl<'a>) -> usize {
        let id = self.functions.len();
        self.function_ids.insert(f.name.clone(), id);
        self.functions.push(f);
        id
    }

    pub fn declare_all(&mut self) -> Res<()> {
        self.declare_constants()?;
        let mut by_decl = ClassesByDecl::default();
        for program in self.programs() {
            self.declare_file(program, &mut by_decl)?;
        }
        for f in 0..self.functions.len() {
            if self.functions[f].generic {
                self.env = self.functions[f].env.clone();
                let decl = self.functions[f].decl;
                let done = self.params(&decl.params).and_then(|params| Ok((params, self.function_result(decl, decl.span)?)));
                match done {
                    Ok((params, ret)) => (self.functions[f].params, self.functions[f].ret) = (params, ret),
                    Err(e) => {
                        let name = decl.id.as_ref().map(|id| id.name.as_str());
                        self.declared(Err(e), name.as_slice(), decl.span)?;
                    }
                }
            }
        }
        self.env = Env::default();
        self.break_below();
        self.check_exports()
    }

    /// A class below one that was refused (its base, its constructor, an interface it does not stand for) is not what it says either:
    /// what names it is not told again.
    pub fn break_below(&mut self) {
        if self.broken.is_empty() {
            return;
        }
        for class in 0..self.classes.len() {
            let named = |c: ClassId| self.classes[c].decl.id.as_ref().map(|id| id.name.as_str());
            if named(class).is_some_and(|n| !self.broken.contains(n)) && self.bases(class).skip(1).any(|b| named(b).is_some_and(|n| self.broken.contains(n))) {
                let (name, at) = (named(class).expect("named"), self.classes[class].decl.span);
                self.broken.insert(name);
                self.broken_at.push(at);
            }
        }
    }

    fn check_exports(&self) -> Res<()> {
        if self.needs_base.is_some() || crate::groups::COLLECT.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(());
        }
        let mut seen = HashMap::default();
        for f in &self.functions {
            // a build by modules: only the files that the build was given export to the page (units.rs)
            if let Some(name) = f.exported.filter(|_| self.exports_to_page(f.decl.span))
                && let Some(other) = seen.insert(name, f.decl.span)
            {
                return self.fail(f.decl.span, format!("the module has an export {name} already: {}", self.src.place(other)));
            }
        }
        Ok(())
    }

    fn declare_file(&mut self, program: &'a Program<'a>, by_decl: &mut ClassesByDecl) -> Res<()> {
        const TOP: &str = "at the top: classes, interfaces, functions, enums, `let name: type = value`, `const name = number`, import { a } and export { a }";
        if let Some(d) = program.directives.first() {
            return self.fail(d.span, TOP);
        }
        self.check_distinct(program)?;
        self.check_hints(program)?;
        // each declaration on its own: one that is refused is told, and the next is read (Compiler::declared)
        for s in &program.body {
            match top(s) {
                Top::Class { decl, .. } => {
                    for class in by_decl.of(&self.classes, decl) {
                        self.env = self.classes[class].env.clone();
                        self.declare_class(class)?;
                    }
                    self.env = Env::default();
                }
                Top::Interface { decl, .. } => {
                    for id in 0..self.interfaces.len() {
                        if std::ptr::eq(self.interfaces[id].decl, decl) {
                            let done = self.declare_interface(id);
                            self.declared(done, &[decl.id.name.as_str()], decl.span)?;
                        }
                    }
                }
                Top::Function { decl, span, exported } => {
                    if decl.type_parameters.is_none() {
                        let done = self.declare_function(decl, span, exported);
                        self.declared(done, decl.id.as_ref().map(|id| id.name.as_str()).as_slice(), span)?;
                    }
                }
                Top::Variables { decl, .. } if decl.declare => {
                    let done = (|| {
                        if !self.outside_thing(decl, s.span())? && !self.foreign_global(decl, s.span())? {
                            self.declare_memory(decl, s.span())?;
                        }
                        Ok(())
                    })();
                    self.declared(done, &bound(decl), s.span())?;
                }
                Top::Variables { decl, .. } => {
                    let done = self.declare_globals(decl);
                    self.declared(done, &bound(decl), s.span())?;
                }
                Top::Alias { .. } | Top::Enum { .. } | Top::Names | Top::Empty => {}
                Top::Other(span) => self.declared(self.fail(span, TOP), &[], span)?,
            }
        }
        Ok(())
    }

    pub fn params(&mut self, list: &'a FormalParameters<'a>) -> Res<Rc<[Param<'a>]>> {
        if let Some(rest) = &list.rest {
            return self.fail(rest.span, "a parameter with ... is not in the subset: each call would make an array that is not seen. Take the array: a: i32[]");
        }
        let mut out: Vec<Param<'a>> = Vec::new();
        for (i, p) in list.items.iter().enumerate() {
            if let BindingPattern::ObjectPattern(pattern) = &p.pattern {
                if i + 1 < list.items.len() {
                    return self.fail(p.span, "the parameters by name are the last");
                }
                let named = self.named_params(p, pattern)?;
                if let Some(twice) = named.iter().find(|n| out.iter().any(|p| p.name == n.name)) {
                    return self.fail(twice.at, format!("{} is declared twice", twice.name));
                }
                out.extend(named);
                continue;
            }
            let Some(name) = single_name(&p.pattern) else { return self.fail(p.span, "one name a declaration") };
            if p.optional {
                return self.fail(p.span, format!("a parameter that may be left out says what it is then: {name}: i32 = 0"));
            }
            let ty = self.type_at(p.type_annotation.as_deref(), p.span)?;
            let param = Param { name, ty, at: p.pattern.span(), default: p.initializer.as_deref(), named: Named::No };
            if let Some(default) = param.default {
                self.default_value(&param, default)?;
            }
            out.push(param);
        }
        Ok(out.into())
    }

    fn declare_function(&mut self, decl: &'a Function<'a>, span: Span, exported: bool) -> Res<()> {
        let imported = decl.body.is_none() && decl.declare;
        if decl.body.is_none() && !imported {
            return self.fail(span, "a function has a body");
        }
        let Some(id) = &decl.id else { return self.fail(span, "a function has a name") };
        if decl.generator {
            return self.fail(id.span, "function* and yield are not in the subset: each call would make an object that keeps its place. Write a class with a method that gives the next one");
        }
        let params = self.params(&decl.params)?;
        let ret = self.function_result(decl, span)?;
        let from = if imported { Some(self.function_from(id, span, &params, &ret)?) } else { None };
        let name = self.unique(id.name.as_str(), id.span).expect("named before");
        if let Some(from) = &from {
            self.foreign_function(&name, from.module, from.name, &params, &ret, span)?;
        }
        if let Some(feature) = self.when_of_function(decl)? {
            self.whens.functions.insert(name.clone(), feature);
        }
        let exported = (exported && !imported && self.files[self.src.file_at(span)].is_entry).then(|| id.name.as_str());
        self.new_function(FunctionDecl { name, decl, env: Env::default(), generic: false, from, this: None, exported, params, ret });
        Ok(())
    }

    fn declare_globals(&mut self, list: &'a VariableDeclaration<'a>) -> Res<()> {
        for d in &list.declarations {
            let Some(name) = single_name(&d.id) else { return self.fail(d.span, "one name a declaration") };
            let name = self.unique(name, d.id.span()).expect("named before");
            if self.constants.contains_key(&name) {
                continue;
            }
            let constant = list.kind == VariableDeclarationKind::Const;
            if let Some(feature) = self.when_of(d.type_annotation.as_deref())? {
                self.whens.globals.insert(name.clone(), feature);
                if !crate::features::on(feature) {
                    continue;
                }
            }
            if self.module_global(list, d, &name)? {
                continue;
            }
            // const S: DataSegment<f32> = [..]: the bytes alone, no variable (segments.rs)
            if let Some(elem) = self.segment_type(d.type_annotation.as_deref())? {
                match d.init.as_ref().map(crate::syntax::strip) {
                    Some(Expression::ArrayExpression(a)) if constant => self.segments.alone.insert(name, (elem, &**a, None)),
                    _ => return self.fail(d.span, "a data segment is a const of numbers written out: const S: DataSegment<f32> = [0.5, 1.5]"),
                };
                continue;
            }
            let ty = self.global_type(d.type_annotation.as_deref(), d.init.as_ref(), constant, d.span)?;
            self.global_ids.insert(name.clone(), self.globals.len());
            self.globals.push(Global { name, ty, init: d.init.as_ref(), span: d.span, constant });
        }
        Ok(())
    }

    /// The type of a variable at the top: written, but for a `const` that is a text.
    fn global_type(&mut self, annotation: Option<&'a TSTypeAnnotation<'a>>, init: Option<&'a Expression<'a>>, constant: bool, at: Span) -> Res<Type> {
        match (annotation, init) {
            (None, Some(Expression::StringLiteral(_))) if constant => Ok(Type::Str),
            _ => self.type_at(annotation, at),
        }
    }

    fn declare_class(&mut self, class: ClassId) -> Res<()> {
        if let Some((module, name)) = self.foreign_class(class) {
            return self.declare_foreign(class, module, name);
        }
        let decl = self.classes[class].decl;
        if let Some(h) = decl.heritage.as_ref().filter(|_| self.classes[class].view.is_none()) {
            let at = h.expression.span();
            let name = self.src.text_of(at);
            if name == crate::vobject::BASE && self.unique(name, at).is_none() {
                self.classes[class].under_base = true;
                return self.declare_members(class);
            }
            let base = (|| {
                let base = self.class_named(name, h.type_arguments.as_deref(), at)?;
                let Some(id) = base else { return self.fail(at, format!("{name} is not a class of this file")) };
                if self.classes[id].view.is_some() {
                    return self.fail(at, format!("{name} is a view, an address: it is no base"));
                }
                self.extends_open(id, at)?;
                Ok(base)
            })();
            match base {
                Ok(base) => self.classes[class].base = base,
                // a class whose base is refused: nothing of it is told after this, nor what names it
                Err(e) => {
                    let me = decl.id.as_ref().map(|id| id.name.as_str());
                    return self.declared(Err(e), me.as_slice(), decl.span);
                }
            }
        }
        self.declare_members(class)
    }

    fn declare_members(&mut self, class: ClassId) -> Res<()> {
        let decl = self.classes[class].decl;
        let me = decl.id.as_ref().map(|id| id.name.as_str());
        let done = self.declare_implements(class);
        self.declared(done, me.as_slice(), decl.span)?;
        // each member on its own: one that is refused is told, and what names it later is not (Compiler::declared)
        for member in &decl.body.body {
            let name = match (member, member.property_key()) {
                // what is made with it: `new C(..)`, and super(..) of a class below
                (ClassElement::MethodDefinition(m), _) if m.kind == MethodDefinitionKind::Constructor => {
                    let done = self.declare_member(class, member);
                    let names: Vec<_> = me.into_iter().chain(["super"]).collect();
                    self.declared(done, &names, member.span())?;
                    continue;
                }
                (_, Some(PropertyKey::StaticIdentifier(id))) => Some(id.name.as_str()),
                // what is indexed by it: `o[i]` (statements.rs, Names)
                (ClassElement::TSIndexSignature(_), _) => Some("[]"),
                _ => None,
            };
            let done = self.declare_member(class, member);
            self.declared(done, name.as_slice(), member.span())?;
        }
        if self.classes[class].view.is_some() {
            let done = self.check_view(class);
            self.declared(done, me.as_slice(), decl.span)?;
        }
        Ok(())
    }

    fn declare_member(&mut self, class: ClassId, member: &'a ClassElement<'a>) -> Res<()> {
        if let Some(PropertyKey::PrivateIdentifier(id)) = member.property_key() {
            return self.fail(id.span, format!("#{0}: a field of a struct is there for whoever holds the object. Write private {0}: TypeScript keeps others from it", id.name));
        }
        match member {
            ClassElement::PropertyDefinition(p) => self.declare_field(class, p),
            ClassElement::MethodDefinition(m) => self.declare_method(class, m),
            ClassElement::TSIndexSignature(s) if !s.r#static && self.classes[class].index.is_none() => {
                if self.src.text_of(s.parameter.type_annotation.type_annotation.span()) != "i32" {
                    return self.fail(s.span, "a class is indexed by an i32: [i: i32]: T");
                }
                self.classes[class].index = Some(s);
                if self.classes[class].view.is_some() {
                    self.view_index(class, s)?;
                }
                Ok(())
            }
            _ => self.fail(member.span(), MEMBER),
        }
    }

    /// The name `C::x` of a static member.
    fn static_member(&self, class: ClassId, name: &str) -> Rc<str> {
        cat!(self.classes[class].me.name, "::", name).into()
    }

    fn declare_field(&mut self, class: ClassId, p: &'a PropertyDefinition<'a>) -> Res<()> {
        if p.declare && self.is_by_index(p) {
            self.classes[class].is_iterated = true;
            return Ok(());
        }
        if self.says_open(p.span) {
            return self.fail(p.span, "@open is for a class and a method: a field is not overridden");
        }
        if p.r#type == PropertyDefinitionType::TSAbstractPropertyDefinition {
            let (name, ty) = (self.src.text_of(p.key.span()), p.type_annotation.as_ref().map_or("T", |t| self.src.text_of(t.type_annotation.span())));
            return self.fail(p.span, format!("a field has its place in the struct of the class that declares it, none below fills it in: abstract get {name}(): {ty}, or a field that the constructor is given"));
        }
        if p.declare || !p.decorators.is_empty() {
            return self.fail(p.span, MODIFIERS);
        }
        let name = self.src.text_of(p.key.span());
        if p.r#static {
            let name = self.static_member(class, name);
            if self.constants.contains_key(&name) {
                return Ok(());
            }
            if let Some(feature) = self.when_of(p.type_annotation.as_deref())? {
                self.whens.globals.insert(name.clone(), feature);
                if !crate::features::on(feature) {
                    return Ok(());
                }
            }
            let ty = self.global_type(p.type_annotation.as_deref(), p.value.as_ref(), p.readonly, p.span)?;
            self.global_ids.insert(name.clone(), self.globals.len());
            self.globals.push(Global { name, ty, init: p.value.as_ref(), span: p.span, constant: p.readonly });
            return Ok(());
        }
        if self.classes[class].view.is_some() {
            return self.view_field(class, p);
        }
        if let Some(feature) = self.when_of(p.type_annotation.as_deref())? {
            self.whens.fields.insert((class, name.to_string()), feature);
            if !crate::features::on(feature) {
                return Ok(());
            }
        }
        let (ty, pack) = self.field_type(p.type_annotation.as_deref(), p.span)?;
        let field = Field { name, ty, pack, init: p.value.as_ref(), owner: class, readonly: p.readonly, strict: false, at: p.span, slot: None };
        self.classes[class].fields.push(field);
        Ok(())
    }

    fn declare_method(&mut self, class: ClassId, m: &'a MethodDefinition<'a>) -> Res<()> {
        let f = &m.value;
        // private and protected: who names a member is TypeScript's to say, as with `readonly T[]`. Nothing is made of them
        if !m.decorators.is_empty() {
            return self.fail(m.span, MODIFIERS);
        }
        let is_abstract = m.r#type == MethodDefinitionType::TSAbstractMethodDefinition;
        if is_abstract && !self.classes[class].decl.r#abstract {
            return self.fail(m.span, format!("an abstract method is one of an abstract class: abstract class {}", self.classes[class].me.name));
        }
        match m.kind {
            _ if self.says_open(m.span) && (m.r#static || is_abstract || m.r#override || m.kind == MethodDefinitionKind::Constructor) => {
                return self.fail(m.span, "@open is for the method that a class has first and that a class below may override: not for a static, an override (open already), an abstract method (open by itself) or a constructor");
            }
            _ if f.type_parameters.is_some() => {
                let name = self.src.text_of(m.key.span());
                if self.says_open(m.span) || is_abstract || m.r#override || m.kind != MethodDefinitionKind::Method || f.body.is_none() || f.generator {
                    return self.fail(m.span, format!("{name}<..>: a method with type parameters is a function for each list of types, called by name: it is not @open, abstract or an override, no getter, and no table has a place for it"));
                }
                if self.own_method(class, name).is_some() || self.classes[class].decl.body.body.iter().filter(|o| matches!(o, ClassElement::MethodDefinition(o) if o.r#static == m.r#static && self.src.text_of(o.key.span()) == name)).count() > 1 {
                    return self.fail(m.span, format!("{name} is declared twice"));
                }
            }
            _ if (f.body.is_none() && !is_abstract) || f.generator => return self.fail(m.span, "a method has a body"),
            MethodDefinitionKind::Constructor => {
                if let Some(p) = f.params.items.iter().find(|p| p.accessibility.is_some() || p.readonly || p.r#override) {
                    let name = p.pattern.get_identifier_name().map_or("x".into(), |n| n.to_string());
                    return self.fail(p.span, format!("a field is declared in the class, and what is kept is seen: {name}: T; constructor({name}: T) {{ this.{name} = {name}; }}"));
                }
                let params = self.params(&f.params)?;
                self.classes[class].constructor = Some(Constructor { decl: m, params });
            }
            MethodDefinitionKind::Method if m.r#static => {
                let name = self.static_member(class, self.src.text_of(m.key.span()));
                let params = self.params(&f.params)?;
                let ret = self.function_result(f, m.span)?;
                if let Some(feature) = self.when_of_function(f)? {
                    self.whens.functions.insert(name.clone(), feature);
                }
                self.new_function(FunctionDecl { name, decl: f, env: Env::default(), generic: false, from: None, this: None, exported: None, params, ret });
            }
            MethodDefinitionKind::Get | MethodDefinitionKind::Set if m.r#static => return self.fail(m.span, "a static getter or setter is not in the subset"),
            _ => {
                let mut name = self.src.text_of(m.key.span());
                if name == "new" {
                    return self.fail(m.span, "a method is not named new: the function that makes the object is");
                }
                let written = name;
                match m.kind {
                    MethodDefinitionKind::Get => name = self.arena.alloc_str(&cat!("get:", name)),
                    MethodDefinitionKind::Set => name = self.arena.alloc_str(&cat!("set:", name)),
                    _ => {}
                }
                if name != written && f.params.items.iter().any(|p| p.initializer.is_some()) {
                    return self.fail(m.span, "a setter is given its value");
                }
                if self.own_method(class, name).is_some() {
                    return self.fail(m.span, format!("{name} is declared twice"));
                }
                // When<"f", ..> in what it takes or gives: the method is there with the feature only
                if let Some(feature) = self.when_of_function(f)? {
                    if name != written {
                        return self.fail(m.span, "a getter or a setter is not there with a feature only: a method is");
                    }
                    self.whens.methods.insert((class, name.to_string()), feature);
                    if !crate::features::on(feature) {
                        return Ok(());
                    }
                }
                let params = self.params(&f.params)?;
                let ret = if m.kind == MethodDefinitionKind::Set { Type::Void } else { self.function_result(f, m.span)? };
                let me = self.classes[class].me.clone();
                let is_virtual = is_abstract || self.says_open(m.span);
                self.classes[class].methods.push(Method { name, class: me, decl: m, params, ret, intro: class, is_virtual, asked: None, said: None });
            }
        }
        Ok(())
    }

    /// The bases before their subclasses; who introduces a method, and which are slots of the table.
    pub fn link_classes(&mut self) -> Res<()> {
        let mut placed = vec![false; self.classes.len()];
        for class in 0..self.classes.len() {
            let mut chain = Vec::new();
            let mut next = Some(class);
            while let Some(c) = next.filter(|&c| !placed[c]) {
                placed[c] = true;
                chain.push(c);
                next = self.classes[c].base;
            }
            if next.is_some_and(|c| chain.contains(&c)) {
                return self.fail(self.classes[class].decl.span, format!("{} extends itself", self.classes[class].me.name));
            }
            self.order.extend(chain.into_iter().rev());
        }
        // each class, field and method on its own: what is refused is told (Compiler::declared), and the classes are linked as if it
        // were written as it has to be, so that what comes after reads them as it reads any
        for class in self.order.clone() {
            self.link_fields(class)?;
            self.check_generic(class)?;
            for m in 0..self.classes[class].methods.len() {
                self.link_method(class, m)?;
            }
        }
        self.link_interfaces()?;
        self.break_below();
        self.check_abstract()?;
        self.link_slots()?;
        for class in self.order.clone() {
            self.link_table(class);
        }
        Ok(())
    }

    /// What a base only says is written by every class of which objects are made; and it goes through the table.
    fn check_abstract(&mut self) -> Res<()> {
        for class in self.order.clone() {
            let decl = self.classes[class].decl;
            let mine = self.classes[class].me.name.clone();
            if self.classes[class].plain && let Some(m) = self.classes[class].methods.iter().find(|m| m.is_abstract()) {
                let (at, name) = (m.decl.span, m.name);
                let done = self.needs_base(class, at, format!("{mine}.{name} is abstract: a class below overrides it"));
                self.declared(done, &[name], at)?;
            }
            if decl.r#abstract {
                continue;
            }
            let said: Vec<_> = self.bases(class).flat_map(|c| self.classes[c].methods.iter().map(|m| (m.name, m.class.name.clone()))).collect();
            if let Some((name, theirs)) = said.into_iter().find(|(name, _)| self.method(class, name).is_some_and(Method::is_abstract)) {
                // nothing of it is made: what makes one is not told again
                let refused = self.fail(decl.span, format!("{mine} has no method {name}, which the abstract class {theirs} asks for"));
                let me = decl.id.as_ref().map(|id| id.name.as_str());
                self.declared(refused, me.as_slice(), decl.span)?;
            }
        }
        Ok(())
    }

    /// The function type of each slot, from the declaration of the method alone; and a final class has none of its own.
    fn link_slots(&mut self) -> Res<()> {
        for class in 0..self.classes.len() {
            for at in 0..self.classes[class].methods.len() {
                let m = &self.classes[class].methods[at];
                if m.intro != class || !m.is_virtual {
                    continue;
                }
                let (params, ret, span, name) = (m.params.clone(), m.ret.clone(), m.decl.span, m.name);
                if self.classes[class].plain {
                    let done = self.needs_base(class, span, format!("{}.{name} is open", self.classes[class].me.name));
                    self.declared(done, &[name], span)?;
                }
                if !self.is_open(class) && self.needs_base.is_none() && !crate::groups::COLLECT.load(std::sync::atomic::Ordering::Relaxed) {
                    let mine = &self.classes[class].me.name;
                    let refused = self.fail(span, format!("{mine}.{name} is open and {mine} is not: write @open class {mine}, or take the mark away"));
                    self.declared(refused, &[name], span)?;
                }
                let kind = self.types.method(params.iter().map(|p| &p.ty), &ret);
                self.classes[class].methods[at].asked = Some(kind);
            }
        }
        Ok(())
    }

    fn link_fields(&mut self, class: ClassId) -> Res<()> {
        self.promote(class);
        let mut all = Vec::new();
        if let Some(base) = self.classes[class].base {
            self.classes[base].subclasses.push(class);
            all.clone_from(&self.classes[base].all_fields);
        }
        for f in self.classes[class].fields.clone() {
            if let Some(same) = all.iter().find(|g| g.name == f.name) {
                let owner = self.classes[same.owner].me.name.clone();
                let refused = self.fail(self.classes[class].decl.span, format!("{}: {} is a field of {owner} already", self.classes[class].me.name, f.name));
                // the one of the base stays
                self.declared(refused, &[f.name], f.at)?;
                continue;
            }
            all.push(f);
        }
        for kind in ["get", "set"] {
            if let Some(f) = all.iter().find(|f| self.accessor(class, kind, f.name).is_some()) {
                let (name, at) = (f.name, f.at);
                let refused = self.fail(self.classes[class].decl.span, format!("{}: {name} is a field and a {kind}ter", self.classes[class].me.name));
                self.declared(refused, &[name], at)?;
            }
        }
        self.classes[class].all_fields = all;
        let done = self.check_index(class);
        let at = self.classes[class].index.map_or(self.classes[class].decl.span, |s| s.span);
        self.declared(done, &["[]"], at)
    }

    /// The `[i: i32]: T` that holds for [class].
    pub fn index_signature(&self, class: ClassId) -> Option<&'a TSIndexSignature<'a>> {
        self.bases(class).find_map(|c| self.classes[c].index)
    }

    /// `[i: i32]: T` stands for `at(i: i32): T` and, when it is not readonly, `set(i: i32, v: T): void`.
    fn check_index(&mut self, class: ClassId) -> Res<()> {
        let Some(s) = self.classes[class].index.filter(|_| self.classes[class].view.is_none()) else { return Ok(()) };
        self.env = self.classes[class].env.clone();
        let elem = self.type_of(&s.type_annotation.type_annotation)?;
        self.env = Env::default();
        let is = |m: Option<&Method<'a>>, params: &[&Type], ret: &Type| {
            m.is_some_and(|m| m.params.len() == params.len() && m.params.iter().zip(params).all(|(p, t)| p.ty.is_same(t)) && m.ret.is_same(ret))
        };
        if !is(self.method(class, "at"), &[&Type::I32], &elem) {
            return self.fail(s.span, "a class with an index has the method at(i: i32): T");
        }
        if !s.readonly && !is(self.method(class, "set"), &[&Type::I32, &elem], &Type::Void) {
            return self.fail(s.span, "a class with an index that is not readonly has the method set(i: i32, v: T): void");
        }
        Ok(())
    }

    /// A generic method is called by its name alone, by the class that is known: one above or below with that name would be another.
    fn check_generic(&mut self, class: ClassId) -> Res<()> {
        for m in &self.classes[class].decl.body.body {
            let ClassElement::MethodDefinition(m) = m else { continue };
            if m.r#static || m.kind == MethodDefinitionKind::Constructor {
                continue;
            }
            let (name, generic) = (self.src.text_of(m.key.span()), m.value.type_parameters.is_some());
            // a generic method above is looked for by its name among the templates: none when there is none
            let generic_above = |b: ClassId| !self.methods_of.is_empty() && self.methods_of.contains_key(cat!(self.classes[b].me.name, ".", name).as_str());
            let other = self.bases(class).skip(1).find(|&b| generic_above(b) || (generic && self.own_method(b, name).is_some()));
            if let Some(b) = other {
                let refused = self.fail(
                    m.span,
                    format!(
                        "{}.{name}: {} has a method of that name, and one with type parameters is not overridden: another name",
                        self.classes[class].me.name, self.classes[b].me.name
                    ),
                );
                self.declared(refused, &[name], m.span)?;
            }
        }
        Ok(())
    }

    /// The generic method [name] of [class] or a base, by its name among the templates.
    pub fn generic_method(&self, class: ClassId, name: &str) -> Option<Rc<str>> {
        if self.methods_of.is_empty() {
            return None;
        }
        self.bases(class).find_map(|c| self.methods_of.get_key_value(cat!(self.classes[c].me.name, ".", name).as_str())).map(|(n, _)| n.clone())
    }

    fn link_method(&mut self, class: ClassId, index: usize) -> Res<()> {
        let m = self.classes[class].methods[index].clone();
        // what is refused is told, and the method is linked as an override is where there is one above, a method of its own where not
        let (names, at) = ([m.name.split_once(':').map_or(m.name, |(_, n)| n)], m.decl.span);
        let up = self.classes[class].base.and_then(|b| self.method(b, m.name).cloned());
        if up.is_some() != m.decl.r#override {
            let done = self.needs_override(class, &m, up.is_some());
            self.declared(done, &names, at)?;
        }
        let Some(base) = self.classes[class].base else { return Ok(()) };
        if let Some((kind, name)) = m.name.split_once(':')
            && let other = if kind == "get" { "set" } else { "get" }
            && self.accessor(base, other, name).is_some()
            && self.accessor(class, other, name).is_some_and(|o| o.class.id != class)
        {
            let refused = self.fail(m.decl.span, format!("{}.{name} hides the {other}ter of its base in JavaScript: it is written here too", self.classes[class].me.name));
            self.declared(refused, &names, at)?;
        }
        let Some(up) = self.method(base, m.name).cloned() else { return Ok(()) };
        if self.classes[class].plain {
            let (mine, theirs, name) = (self.classes[class].me.name.clone(), up.class.name.clone(), m.name);
            let done = self.needs_base(class, m.decl.span, format!("{mine}.{name} overrides {theirs}.{name}"));
            self.declared(done, &names, at)?;
        }
        if m.decl.value.r#async != up.decl.value.r#async {
            let refused = self.fail(m.decl.span, format!("{} is async in one class and not in the other: an override is as the method above", m.name));
            self.declared(refused, &names, at)?;
        }
        self.classes[class].methods[index].intro = up.intro;
        let done = self.overrides_open(up.intro, m.name, m.decl.span);
        self.declared(done, &names, at)?;
        let mut m = m;
        if matches!(&up.ret, Type::Opt(inner) if inner.is_same(&m.ret)) && m.ret.is_strict() {
            m.said = Some(std::mem::replace(&mut m.ret, up.ret.clone()));
            let stored = &mut self.classes[class].methods[index];
            (stored.ret, stored.said) = (m.ret.clone(), m.said.clone());
        }
        if self.same_types(&up.params, &up.ret, &m) {
            let done = self.check_defaults(&up, &m);
            return self.declared(done, &names, at);
        }
        let (mine, theirs, name) = (&self.classes[class].me.name, &up.class.name, m.name);
        let refused = self.fail(m.decl.span, format!("{mine}.{name} has other types than {theirs}.{name}: an override has the same"));
        self.declared(refused, &names, at)
    }

    /// A call fills in what the class it knows says; an override that says something else would not be asked.
    fn check_defaults(&mut self, up: &Method<'a>, m: &Method<'a>) -> Res<()> {
        for (theirs, mine) in up.params.iter().zip(m.params.iter()) {
            if theirs.named != mine.named || theirs.named != Named::No && theirs.name != mine.name {
                return self.fail(mine.at, format!("{} is {} in {}: an override has the same names in the same order", mine.name, theirs.name, up.class.name));
            }
            let Some(default) = theirs.default else { continue };
            let needed = self.default_value(theirs, default)?.code;
            let same = match mine.default {
                Some(d) => self.default_value(mine, d)?.code == needed,
                None => false,
            };
            if !same {
                return self.fail(mine.at, format!("{} is given another value here than in {}: an override has the same", mine.name, up.class.name));
            }
        }
        Ok(())
    }

    pub fn same_types(&self, params: &[Param<'a>], ret: &Type, m: &Method<'a>) -> bool {
        if crate::closures::collects() {
            // `wtsc closures`: a function type of an override is of the kind that the one above has
            params.iter().zip(m.params.iter()).for_each(|(p, mine)| _ = self.fits(&p.ty, &mine.ty));
            _ = self.fits(ret, &m.ret);
        }
        // null: as the one above says it, in each parameter and in the result. `(ref $T)` and `(ref null $T)` are two types of
        // Wasm, and the two functions are of one type of functions (the slot of the table). TypeScript would let the one below
        // take null where the one above does not: here it is written as above. (The fixers read sources that are not there yet.)
        let lenient = crate::nulls::passes();
        params.len() == m.params.len()
            && params.iter().zip(m.params.iter()).all(|(p, mine)| p.ty.sure().is_same(mine.ty.sure()) && (lenient || mine.ty.is_opt() == p.ty.is_opt()))
            && ret.sure().is_same(m.ret.sure())
            && (lenient || ret.is_opt() == m.ret.is_opt())
    }

    fn link_table(&mut self, class: ClassId) {
        let own: Vec<_> = self.classes[class].methods.iter().filter(|m| m.intro == class && m.is_virtual).map(|m| m.name).collect();
        let base = self.classes[class].base;
        let (mut slots, table, owner) = match base.map(|b| &self.classes[b]) {
            Some(b) => (b.slots.clone(), if own.is_empty() { b.table } else { class }, b.constructor_owner),
            None => (Vec::new(), class, None),
        };
        slots.extend(own);
        let c = &mut self.classes[class];
        c.slots = slots;
        c.table = table;
        c.constructor_owner = if c.constructor.is_some() { Some(class) } else { owner };
    }
}

/// The classes of each declaration (a generic has one for each copy), in their order: found once, not by going over every class for
/// each declaration.
#[derive(Default)]
struct ClassesByDecl {
    of: crate::fx::HashMap<usize, Vec<ClassId>>,
    /// The classes looked at so far: those made after are added when asked.
    seen: usize,
}

impl ClassesByDecl {
    /// The classes there are now whose declaration is [decl].
    fn of(&mut self, classes: &[crate::compiler::Class], decl: &oxc_ast::ast::Class) -> Vec<ClassId> {
        for (id, c) in classes.iter().enumerate().skip(self.seen) {
            self.of.entry(std::ptr::from_ref(c.decl) as usize).or_default().push(id);
        }
        self.seen = classes.len();
        self.of.get(&(std::ptr::from_ref(decl) as usize)).cloned().unwrap_or_default()
    }
}

/// The names that a declaration of variables binds.
fn bound<'a>(list: &'a VariableDeclaration<'a>) -> Vec<&'a str> {
    list.declarations.iter().filter_map(|d| single_name(&d.id)).collect()
}

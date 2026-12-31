//! Types as they are written in the source, and generics: one copy of a class or a function for each list of types it is
//! used with, under the name `List<f64>`. All copies are found before anything is written, so that what overrides what is
//! known at once.

use std::collections::HashMap;
use std::rc::Rc;

use oxc_ast::AstKind;
use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};
use oxc_syntax::scope::ScopeFlags;

use crate::compiler::{Compiler, FunctionDecl};
use crate::source::Res;
use crate::syntax::{Top, top};
use crate::types::{ClassId, ClassRef, Elem, Pack, Signature, Type};

pub type Env<'a> = Rc<HashMap<&'a str, Type>>;

/// A copy whose types need another copy, and so on this many times, has no end (`class A<T> { x: A<A<T>> .. }`).
const DEEPEST_COPY: usize = 64;

/// `T extends C` of a copy, to be checked.
pub struct Constraint<'a> {
    base: Rc<str>,
    name: &'a str,
    said: &'a TSType<'a>,
    ty: Type,
    env: Env<'a>,
    at: Span,
}

#[derive(Clone, Copy)]
pub enum Template<'a> {
    Class(&'a Class<'a>),
    Function(&'a Function<'a>),
    Interface(&'a TSInterfaceDeclaration<'a>),
}

impl<'a> Template<'a> {
    pub fn parameters(&self) -> &'a [TSTypeParameter<'a>] {
        let p = match self {
            Template::Interface(i) => &i.type_parameters,
            Template::Class(c) => &c.type_parameters,
            Template::Function(f) => &f.type_parameters,
        };
        p.as_ref().map_or(&[][..], |p| p.params.as_slice())
    }

    pub fn span(&self) -> Span {
        match self {
            Template::Interface(i) => i.span,
            Template::Class(c) => c.span,
            Template::Function(f) => f.span,
        }
    }
}

#[derive(Clone)]
pub enum Instance {
    Class(ClassRef),
    Function(usize),
    Interface(ClassRef),
}

/// A place where a name is used with types.
enum Use<'a> {
    Type(&'a TSTypeReference<'a>),
    Value(&'a str, &'a [TSType<'a>], Span),
}

#[derive(Default)]
struct Uses<'a>(Vec<Use<'a>>);

impl<'a> Uses<'a> {
    fn named(&mut self, name: &'a TSTypeName<'a>, types: &'a Option<oxc_allocator::Box<'a, TSTypeParameterInstantiation<'a>>>, span: Span) {
        if let (TSTypeName::IdentifierReference(name), Some(types)) = (name, types) {
            self.0.push(Use::Value(name.name.as_str(), &types.params, span));
        }
    }

    fn value(&mut self, name: &'a Expression<'a>, types: &'a Option<oxc_allocator::Box<'a, TSTypeParameterInstantiation<'a>>>, span: Span) {
        if let (Expression::Identifier(name), Some(types)) = (name, types) {
            self.0.push(Use::Value(name.name.as_str(), &types.params, span));
        }
    }
}

impl<'a> Visit<'a> for Uses<'a> {
    /// A generic method is looked through when a copy of it is made: its types are known then.
    fn visit_method_definition(&mut self, m: &MethodDefinition<'a>) {
        if m.value.type_parameters.is_none() {
            oxc_ast_visit::walk::walk_method_definition(self, m);
        }
    }

    fn enter_node(&mut self, kind: AstKind<'a>) {
        match kind {
            AstKind::TSTypeReference(t) if t.type_arguments.is_some() => self.0.push(Use::Type(t)),
            AstKind::NewExpression(n) => self.value(&n.callee, &n.type_arguments, n.span),
            AstKind::CallExpression(c) => self.value(&c.callee, &c.type_arguments, c.span),
            AstKind::TSClassImplements(i) => self.named(&i.expression, &i.type_arguments, i.span),
            AstKind::TSInterfaceHeritage(i) => self.named(&i.type_name, &i.type_arguments, i.span),
            AstKind::Class(c) => {
                if let Some(h) = &c.heritage {
                    self.value(&h.expression, &h.type_arguments, h.expression.span());
                }
            }
            _ => {}
        }
    }
}

impl<'a> Compiler<'a> {
    /// A type that must be written here.
    pub fn type_at(&mut self, annotation: Option<&'a TSTypeAnnotation<'a>>, at: Span) -> Res<Type> {
        match annotation {
            Some(a) => self.type_of(&a.type_annotation),
            None => self.fail(at, "a type is needed here"),
        }
    }

    pub fn type_of(&mut self, n: &'a TSType<'a>) -> Res<Type> {
        match n {
            TSType::TSVoidKeyword(_) => return Ok(Type::Void),
            TSType::TSNeverKeyword(_) => return Ok(Type::Never),
            TSType::TSBooleanKeyword(_) => return Ok(Type::Bool),
            TSType::TSStringKeyword(s) => {
                self.strings.at.get_or_insert(s.span);
                return Ok(Type::Str);
            }
            TSType::TSUnknownKeyword(_) => return Ok(Type::Thrown),
            TSType::TSNumberKeyword(_) => return self.fail(n.span(), "`number` is not in the subset: i32 or f64"),
            TSType::TSArrayType(a) => return self.array_type(&a.element_type),
            // readonly T[]: the same array, not written through this type
            TSType::TSTypeOperatorType(o) if o.operator == TSTypeOperatorOperator::Readonly => {
                return Ok(match self.type_of(&o.type_annotation)? {
                    Type::Array(e) => Type::Array(Rc::new(Elem { readonly: true, ..(*e).clone() })),
                    other => other,
                });
            }
            TSType::TSParenthesizedType(p) => return self.type_of(&p.type_annotation),
            TSType::TSTupleType(t) => return self.tuple_type(t),
            TSType::TSTypeReference(r) => {
                if let Some(t) = self.named_type(r)? {
                    return Ok(t);
                }
            }
            TSType::TSFunctionType(f) if f.type_parameters.is_none() && f.params.rest.is_none() => {
                let params = f.params.items.iter().map(|p| self.type_at(p.type_annotation.as_deref(), p.span)).collect::<Res<_>>()?;
                let ret = self.ret_of(&f.return_type.type_annotation)?;
                let signature = Rc::new(Signature { params, ret, outer: None });
                if crate::closures::collects() {
                    let n = self.types.signature(&signature);
                    self.fn_spans.push((f.span, n, false));
                    let at = Rc::as_ptr(&signature) as u64;
                    self.fn_keep.push(signature.clone());
                    let mut flows = self.fn_flows.borrow_mut();
                    flows.push((at, crate::closures::AT | u64::from(f.span.start)));
                    if self.type_depth > 0 {
                        flows.push((at, crate::closures::SIGNATURE | n as u64));
                    }
                    drop(flows);
                    return Ok(Type::Fn(signature));
                }
                return Ok(Type::Bare(signature));
            }
            TSType::TSUnionType(u) => {
                let other = match u.types.as_slice() {
                    [TSType::TSNullKeyword(_), other] | [other, TSType::TSNullKeyword(_)] => Some(other),
                    _ => None,
                };
                if let Some(other) = other {
                    let t = self.type_of(other)?;
                    if let Some(t) = t.or_null() {
                        return Ok(t);
                    }
                    if let Type::View(c) = &t {
                        return self.fail(n.span(), format!("{} is a view, an address: it is never null (addressOf(v) == 0 asks for the address 0)", c.name));
                    }
                }
            }
            _ => {}
        }
        let text = self.src.text_of(n.span());
        if text.starts_with("Promise<") {
            return self.fail(n.span(), "a Promise is no value here: it is what an async function gives, and one of another module; await stands before the call");
        }
        if Pack::named(text).is_some() {
            return self.fail(n.span(), format!("{text} is how a field or a place of an array is kept: a value is an i32"));
        }
        if let TSType::TSUnionType(u) = n {
            if u.types.iter().all(|t| matches!(t, TSType::TSLiteralType(_))) {
                return self.fail(n.span(), format!("the type {text} is not in the subset: no type of Wasm is one of a few values. An enum is: enum Side {{ Left, Right }}, whose members are i32"));
            }
            return self.fail(n.span(), format!("the type {text} is not in the subset: of the unions there is T | null. Several classes: a base of them, an interface, or unknown and instanceof"));
        }
        self.fail(n.span(), format!("the type {text} is not in the subset"))
    }

    pub fn array_type(&mut self, elem: &'a TSType<'a>) -> Res<Type> {
        let (ty, pack) = self.element_type(elem)?;
        Ok(Type::Array(Rc::new(Elem { ty, pack, outer: None, readonly: false })))
    }

    /// What a place of an array holds, and how it is kept.
    pub fn element_type(&mut self, elem: &'a TSType<'a>) -> Res<(Type, Option<Pack>)> {
        if let Some(pack) = Pack::named(self.src.text_of(self.through(elem).span())) {
            return Ok((Type::I32, Some(pack)));
        }
        self.type_depth += 1;
        let ty = self.type_of(elem);
        self.type_depth -= 1;
        Ok((ty?, None))
    }

    /// The type of a field, and how it is kept: `x: u8` is an i32 that the struct holds in a byte.
    pub fn field_type(&mut self, annotation: Option<&'a TSTypeAnnotation<'a>>, at: Span) -> Res<(Type, Option<Pack>)> {
        match annotation.and_then(|a| Pack::named(self.src.text_of(self.through(&a.type_annotation).span()))) {
            Some(pack) => Ok((Type::I32, Some(pack))),
            None => Ok((self.type_at(annotation, at)?, None)),
        }
    }

    fn named_type(&mut self, r: &'a TSTypeReference<'a>) -> Res<Option<Type>> {
        let TSTypeName::IdentifierReference(name) = &r.type_name else { return Ok(None) };
        // DataSegment<T>: read as the numbers it is written with; what bears the name is no variable (segments.rs)
        if name.name == "DataSegment"
            && self.unique("DataSegment", r.span).is_none()
            && let Some([of]) = r.type_arguments.as_ref().map(|t| t.params.as_slice())
        {
            return self.array_type(of).map(Some);
        }
        let name = name.name.as_str();
        if let Some(t) = self.alias_type(r)? {
            return Ok(Some(t));
        }
        if self.when_in_reference(r)? {
            return self.type_of(&r.type_arguments.as_ref().expect("checked").params[1]).map(Some);
        }
        if let Some(types) = &r.type_arguments {
            if name == "Array" && types.params.len() == 1 {
                return self.array_type(&types.params[0]).map(Some);
            }
            // Closure<(a: A) => R>: the function as an object, which may hold what it takes from around it
            if name == "Closure" && types.params.len() == 1 && self.unique(name, r.span).is_none() {
                return match self.type_of(&types.params[0])? {
                    Type::Fn(s) if crate::closures::collects() => {
                        let inner = types.params[0].span();
                        self.fn_spans.iter_mut().filter(|s| s.0 == inner).for_each(|s| s.2 = true);
                        Ok(Some(Type::Fn(s)))
                    }
                    Type::Bare(s) if s.outer.is_none() => Ok(Some(Type::Fn(s))),
                    _ => self.fail(r.span, "Closure<(a: A) => R>: a function type of this module"),
                };
            }
            return Ok(match self.template(name, r.span) {
                Some((base, Template::Class(_) | Template::Interface(_))) => match self.instance(&base, &types.params, r.span)? {
                    Instance::Class(c) => Some(Type::Ref(c)),
                    Instance::Interface(i) => Some(Type::Interface(i)),
                    Instance::Function(_) => None,
                },
                _ => None,
            });
        }
        if let Some(t) = self.env.get(name) {
            return Ok(Some(t.clone()));
        }
        if let Some(unique) = self.unique(name, r.span).filter(|u| self.foreign.fn_types.contains_key(u)) {
            return self.foreign_fn_type(&unique, r.span).map(Some);
        }
        Ok(match name {
            "bool" => Some(Type::Bool),
            "externref" => Some(Type::Extern),
            "exnref" if self.unique(name, r.span).is_none() => {
                self.needs_feature(&["exceptions"], "exnref (the legacy form of exceptions has no such value)", r.span)?;
                Some(Type::Exn)
            }
            "v128" if self.unique(name, r.span).is_none() => Some(Type::V128),
            "i31" if self.unique(name, r.span).is_none() => Some(Type::I31),
            _ => Type::number_named(name).or_else(|| {
                let name = self.unique(name, r.span)?;
                if self.enums.contains(&name) {
                    return Some(Type::I32);
                }
                let class = self.class_ids.get(&name).map(|&c| &self.classes[c]).map(|c| if c.view.is_some() { Type::View(c.me.clone()) } else { Type::Ref(c.me.clone()) });
                class.or_else(|| self.interface_ids.get(&name).map(|&i| Type::Interface(self.interfaces[i].me.clone())))
            }),
        })
    }

    /// The generic that [name] stands for where it is written, and its name in the module.
    pub fn template(&self, name: &str, at: Span) -> Option<(Rc<str>, Template<'a>)> {
        let name = self.unique(name, at)?;
        self.templates.get(&name).map(|&t| (name.clone(), t))
    }

    /// The copy of a generic for these types: made at the first use. [base]: its name in the module.
    pub fn instance(&mut self, base: &str, types: &'a [TSType<'a>], at: Span) -> Res<Instance> {
        self.type_depth += 1;
        let written = types.iter().map(|t| self.type_of(t)).collect::<Res<Vec<_>>>();
        self.type_depth -= 1;
        self.copy_for(base, written?.into_iter().map(Some).collect(), at)
    }

    /// `T extends C`: [ty], what T is in a copy, is a C. `number` is every number type, as TypeScript has them all as one; a
    /// constraint that the subset has no type for is TypeScript's own and says nothing here. A class or an interface is checked
    /// once the classes are linked.
    fn check_constraint(&mut self, base: &str, p: &'a TSTypeParameter<'a>, ty: &Type, all: &HashMap<&'a str, Type>, at: Span) -> Res<()> {
        let Some(said) = p.constraint.as_ref() else { return Ok(()) };
        let c = Constraint { base: base.into(), name: p.name.name.as_str(), said, ty: ty.clone(), env: Rc::new(all.clone()), at };
        if self.linked || matches!(said, TSType::TSNumberKeyword(_) | TSType::TSBooleanKeyword(_)) {
            self.check_constraint_now(&c)
        } else {
            self.constraints.push(c);
            Ok(())
        }
    }

    pub fn check_constraint_now(&mut self, c: &Constraint<'a>) -> Res<()> {
        let holds = match c.said {
            TSType::TSNumberKeyword(_) => matches!(c.ty, Type::I32 | Type::I64 | Type::F32 | Type::F64),
            TSType::TSBooleanKeyword(_) => matches!(c.ty, Type::Bool),
            _ => {
                let outer = std::mem::replace(&mut self.env, c.env.clone());
                let said = self.type_of(c.said);
                self.env = outer;
                said.map_or(true, |said| self.fits(&said, &c.ty))
            }
        };
        if holds {
            return Ok(());
        }
        let shown = self.types.show(&c.ty);
        self.fail(c.at, format!("{}: {shown} is given for {}, which extends {}", c.base, c.name, self.src.text_of(c.said.span())))
    }

    /// The same, the types known; None: one that is left out.
    pub fn copy_for(&mut self, base: &str, written: Vec<Option<Type>>, at: Span) -> Res<Instance> {
        let template = self.templates[base];
        let parameters = match template {
            Template::Interface(i) => &i.type_parameters,
            Template::Class(c) => &c.type_parameters,
            Template::Function(f) => &f.type_parameters,
        };
        let parameters = parameters.as_ref().map_or(&[][..], |p| p.params.as_slice());
        if parameters.len() < written.len() {
            return self.fail(at, format!("{base} takes {} types", parameters.len()));
        }
        // a type that is left out is what the declaration says (`= T`); a function type parameter of a function is what it
        // extends, whatever is written: the copy for the function that is given is made at the call (callee.rs)
        let this = self.methods_of.get(base).copied().flatten().map(|c| self.classes[c].me.clone());
        // a generic method sees the types of its class
        let mut all: HashMap<&'a str, Type> = this.as_ref().map_or_else(HashMap::new, |c| (*self.classes[c.id].env).clone());
        let mut types = Vec::new();
        for (i, p) in parameters.iter().enumerate() {
            let said = match template {
                Template::Function(_) if self.is_callee(p) => p.constraint.as_ref(),
                _ if written.get(i).is_some_and(Option::is_some) => None,
                _ => p.default.as_ref(),
            };
            let ty = match (said, written.get(i).and_then(Option::as_ref)) {
                (Some(t), _) => {
                    let outer = std::mem::replace(&mut self.env, Rc::new(all.clone()));
                    let ty = self.type_of(t);
                    self.env = outer;
                    ty?
                }
                (None, Some(t)) => t.clone(),
                (None, None) => return self.fail(at, format!("{base} takes {} types", parameters.len())),
            };
            if !matches!(template, Template::Function(_) if self.is_callee(p)) {
                self.check_constraint(base, p, &ty, &all, at)?;
            }
            all.insert(p.name.name.as_str(), ty.clone());
            types.push(ty);
        }
        let shown: Vec<_> = types.iter().map(|t| self.types.show(t)).collect();
        // a name of the text format has no brackets
        let name = format!("{base}<{}>", shown.join("|").replace("[]", ".array"));
        if let Some(&c) = self.class_ids.get(name.as_str()) {
            return Ok(Instance::Class(self.classes[c].me.clone()));
        }
        if let Some(&i) = self.interface_ids.get(name.as_str()) {
            return Ok(Instance::Interface(self.interfaces[i].me.clone()));
        }
        if let Some(&f) = self.function_ids.get(name.as_str()) {
            return Ok(Instance::Function(f));
        }
        if self.sealed && !matches!(template, Template::Function(_)) {
            self.missing.push(crate::compiler::Missing { base: base.into(), name: name.as_str().into(), types, round: 0 });
            return self.fail(at, format!("{name}: {}", crate::infer::NOT_MADE));
        }
        if self.depth == DEEPEST_COPY {
            return self.fail(at, format!("the copies of {base} have no end"));
        }
        let env: Env = Rc::new(all);
        let mut uses = Uses::default();
        let made = match template {
            Template::Class(c) => {
                uses.visit_class(c);
                let id = self.new_class(name.into(), c, env.clone());
                Instance::Class(self.classes[id].me.clone())
            }
            Template::Interface(i) => {
                uses.visit_ts_interface_declaration(i);
                Instance::Interface(self.new_interface(name.into(), i, env.clone()))
            }
            Template::Function(f) => {
                uses.visit_function(f, ScopeFlags::Function);
                let name: Rc<str> = name.into();
                let copy = FunctionDecl { name, decl: f, env: env.clone(), generic: true, from: None, this, exported: None, params: Rc::new([]), ret: Type::Void };
                let made = Instance::Function(self.new_function(copy));
                self.note_shape(&made, f);
                made
            }
        };
        let outer = std::mem::replace(&mut self.env, env);
        self.depth += 1;
        self.make_copies(uses)?;
        self.depth -= 1;
        self.env = outer;
        Ok(made)
    }

    fn make_copies(&mut self, uses: Uses<'a>) -> Res<()> {
        for one in uses.0 {
            match one {
                Use::Type(t) => {
                    if matches!(&t.type_name, TSTypeName::IdentifierReference(n) if self.template(n.name.as_str(), n.span).is_some() || self.unique(n.name.as_str(), n.span).is_some_and(|n| self.aliases.declared.contains_key(&n))) {
                        self.named_type(t)?;
                    }
                }
                Use::Value(name, types, at) => {
                    if let Some((base, _)) = self.template(name, at) {
                        self.instance(&base, types, at)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Names the classes and the generics, then finds every copy that is used.
    pub fn find_copies(&mut self) -> Res<()> {
        let statements = || self.files.iter().map(|f| f.program).flat_map(|p| &p.body);
        let statements: Vec<&'a Statement<'a>> = statements().collect();
        for s in &statements {
            match top(s) {
                Top::Class { decl: c, .. } => {
                    let Some(id) = &c.id else { return self.fail(c.span, "a class has a name") };
                    let name = self.unique(id.name.as_str(), id.span).expect("named before");
                    let view = self.view_layout(s.span())?;
                    if c.type_parameters.is_some() {
                        if view.is_some() {
                            return self.fail(c.span, format!("{name} is a view: it has no type parameters"));
                        }
                        self.templates.insert(name, Template::Class(c));
                    } else if !self.class_ids.contains_key(&name) {
                        // a class of another module is one class, in however many files it is imported (foreign.rs)
                        let class = self.new_class(name, c, Env::default());
                        self.classes[class].view = view;
                    }
                }
                Top::Interface { decl, .. } => {
                    // of another module: a function type of it (foreign.rs)
                    let from = self.files[self.src.file_at(decl.span)].outside.get(&decl.span.start).copied();
                    match from {
                        Some((module, name)) => {
                            let unique = self.unique(decl.id.name.as_str(), decl.id.span).expect("named before");
                            self.foreign.fn_types.insert(unique, (decl, module, name));
                        }
                        None => {
                            let name = self.unique(decl.id.name.as_str(), decl.id.span).expect("named before");
                            if decl.type_parameters.is_some() {
                                self.templates.insert(name, Template::Interface(decl));
                            } else {
                                self.new_interface(name, decl, Env::default());
                            }
                        }
                    }
                }
                Top::Alias { decl, .. } => {
                    self.aliases.declared.insert(self.unique(decl.id.name.as_str(), decl.id.span).expect("named before"), decl);
                }
                Top::Enum { decl, .. } => {
                    self.enums.insert(self.unique(decl.id.name.as_str(), decl.id.span).expect("named before"));
                }
                Top::Function { decl, .. } if decl.type_parameters.is_some() => {
                    if let Some(id) = &decl.id {
                        let name = self.unique(id.name.as_str(), id.span).expect("named before");
                        self.templates.insert(name, Template::Function(decl));
                    }
                }
                _ => {}
            }
        }
        for s in &statements {
            let mut uses = Uses::default();
            match top(s) {
                Top::Interface { decl, .. } if decl.type_parameters.is_none() => uses.visit_ts_interface_declaration(decl),
                Top::Alias { decl, .. } if decl.type_parameters.is_none() => uses.visit_ts_type_alias_declaration(decl),
                Top::Class { decl: c, .. } if c.type_parameters.is_none() => uses.visit_class(c),
                Top::Function { decl, .. } if decl.type_parameters.is_none() => uses.visit_function(decl, ScopeFlags::Function),
                Top::Variables { decl, .. } => uses.visit_variable_declaration(decl),
                _ => {}
            }
            self.make_copies(uses)?;
        }
        if crate::compiler::CHECK_COPIES.load(std::sync::atomic::Ordering::Relaxed) {
            self.check_copies()?;
        }
        // what an earlier reading needed (compiler.rs, with_classes)
        for one in std::mem::take(&mut self.copies) {
            let types: Option<Vec<Type>> = one.types.iter().map(|t| self.here(t)).collect();
            if let Some(types) = types.filter(|_| self.templates.contains_key(&one.base)) {
                self.copy_for(&one.base, types.into_iter().map(Some).collect(), Span::default())?;
            }
        }
        self.sealed = true;
        Ok(())
    }

    /// For the check of what is not built (compiler.rs, check_unbuilt): a copy of each generic of the top of a file, its types what
    /// its parameters extend, or what they are when left out, or `unknown`. Where a parameter extends what has no one type here (a
    /// number, which is i32 and f64 and more; a function type, whose copy is made for the function given), the generic has none.
    fn check_copies(&mut self) -> Res<()> {
        let mut bases: Vec<(Rc<str>, Template<'a>)> = self.templates.iter().filter(|(b, _)| !self.methods_of.contains_key(*b)).map(|(b, t)| (b.clone(), *t)).collect();
        bases.sort_by_key(|(_, t)| t.span().start);
        'bases: for (base, template) in bases {
            let parameters = template.parameters();
            let mut env: HashMap<&'a str, Type> = HashMap::new();
            let mut types = Vec::new();
            for p in parameters {
                let ty = match (p.constraint.as_ref(), p.default.as_ref()) {
                    (Some(TSType::TSBooleanKeyword(_)), _) => Type::Bool,
                    (Some(TSType::TSNumberKeyword(_) | TSType::TSFunctionType(_)), _) => continue 'bases,
                    (Some(t), _) | (None, Some(t)) => {
                        let outer = std::mem::replace(&mut self.env, Rc::new(env.clone()));
                        let ty = self.type_of(t);
                        self.env = outer;
                        match ty {
                            Ok(Type::Bare(_) | Type::Fn(_) | Type::Callee(_)) | Err(_) => continue 'bases,
                            Ok(ty) => ty,
                        }
                    }
                    (None, None) => Type::Thrown,
                };
                env.insert(p.name.name.as_str(), ty.clone());
                types.push(Some(ty));
            }
            let name = match self.copy_for(&base, types, template.span())? {
                Instance::Class(c) | Instance::Interface(c) => c.name,
                Instance::Function(f) => self.functions[f].name.clone(),
            };
            self.check_names.insert(name);
        }
        Ok(())
    }

    /// A type of an earlier reading in this one: its classes by their names.
    fn here(&self, t: &Type) -> Option<Type> {
        let class = |c: &ClassRef| self.class_ids.get(&c.name).map(|&id| self.classes[id].me.clone());
        let signature = |s: &Signature| {
            let params = s.params.iter().map(|p| self.here(p)).collect::<Option<Vec<_>>>()?;
            (s.outer.is_none()).then_some(Rc::new(Signature { params, ret: self.here(&s.ret)?, outer: None }))
        };
        Some(match t {
            Type::Ref(c) => Type::Ref(class(c)?),
            Type::View(c) => Type::View(class(c)?),
            Type::Interface(c) => Type::Interface(self.interface_ids.get(&c.name).map(|&id| self.interfaces[id].me.clone())?),
            Type::Opt(t) => Type::Opt(Rc::new(self.here(t)?)),
            Type::Maybe(t) => Type::Maybe(Rc::new(self.here(t)?)),
            Type::Array(e) if e.outer.is_none() => Type::Array(Rc::new(Elem { ty: self.here(&e.ty)?, pack: e.pack, outer: None, readonly: e.readonly })),
            Type::Fn(s) => Type::Fn(signature(s)?),
            Type::Bare(s) => Type::Bare(signature(s)?),
            Type::Array(_) | Type::Callee(_) | Type::Tuple(_) => return None,
            _ => t.clone(),
        })
    }

    /// The class an `extends` or a `new` names.
    pub fn class_named(&mut self, name: &'a str, types: Option<&'a TSTypeParameterInstantiation<'a>>, at: Span) -> Res<Option<ClassId>> {
        match (types, self.template(name, at)) {
            (Some(types), Some((base, _))) => match self.instance(&base, &types.params, at)? {
                Instance::Class(c) => Ok(Some(c.id)),
                Instance::Function(_) | Instance::Interface(_) => Ok(None),
            },
            _ => Ok(self.unique(name, at).and_then(|n| self.class_ids.get(&n).copied())),
        }
    }
}

//! Interfaces. A value of one is the object itself, under the type `$VObject` that the root classes concerned extend. The table of
//! every class begins with `$it`: null, or for a class that implements an interface a `$VObject.it`, the struct with a place for every
//! method of every interface of this module (null where the class does not implement it). So the table's own type says nothing of
//! the interfaces, and is the same in every module; an interface is of one module. A call:
//! - one function answers in this module: `call` of it;
//! - several: the table, `$it`, a cast to `$VObject.it` (final: one comparison), the place, `call_ref`;
//! - none (no class implements it): a `call_ref` of null, which traps after what is given was evaluated. No object gets there.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::GetSpan;

use crate::compiler::{Compiler, Method, Param, Value};
use crate::generics::{Env, Instance, Template};
use crate::places::Twice;
use crate::source::Res;
use crate::types::{ClassId, ClassRef, Type};

pub type InterfaceId = usize;

/// A call through an interface that one function answers.
pub struct AskedSite {
    /// The classes that implement it.
    classes: Vec<String>,
    function: String,
    kind: usize,
}

/// [out]: the functions, variables and the rest of the module, each in WAT. A call that one function answers is of that function only
/// where a table of such a class is reached from what the module exports: else no object gets there, and naming the function would
/// keep it, and all that it calls, in the module for nothing.
pub fn answered(out: &mut [String], sites: &[AskedSite]) {
    use crate::fx::{HashMap, HashSet};
    if sites.is_empty() {
        return;
    }
    let named = |text: &str, at: usize| text[at..].split([' ', ')', '(', '\n']).next().unwrap_or_default().to_string();
    let site = |text: &str, at: usize| text[at..].split(';').next().and_then(|n| n.parse::<usize>().ok());
    // what each names, but for the one function of a site; and the sites in it
    let mut of: HashMap<String, usize> = HashMap::default();
    let (mut names, mut asks, mut work) = (Vec::new(), Vec::new(), Vec::new());
    for (i, text) in out.iter().enumerate() {
        let (mut mine, mut here): (Vec<String>, Vec<usize>) = (Vec::new(), Vec::new());
        for (at, _) in text.match_indices('$') {
            if !text[..at].ends_with(";)") || !text[..at].rfind("(;").is_some_and(|b| text[b..].starts_with("(;one:")) {
                mine.push(named(text, at));
            }
        }
        here.extend(text.match_indices("(;one:").filter_map(|(at, m)| site(text, at + m.len())));
        // a function or a variable is reached by its name; an export, the start and the segments are there by themselves
        let mut start = false;
        for (at, what) in text.match_indices("(func $").chain(text.match_indices("(global $")) {
            if text[..at].is_empty() || text[..at].ends_with('\n') || text[..at].trim_end().ends_with(";)") {
                of.insert(named(text, at + what.len() - 1), i);
                start = true;
            }
        }
        if (!start && !text.starts_with("(elem declare")) || text.contains("(export ") {
            work.push(i);
        }
        names.push(mine);
        asks.push(here);
    }
    let (mut seen, mut live, mut waits) = (HashSet::default(), HashSet::default(), Vec::new());
    loop {
        while let Some(i) = work.pop() {
            if seen.insert(i) {
                work.extend(names[i].iter().filter_map(|n| of.get(n).copied()));
                waits.extend(asks[i].iter().copied());
            }
        }
        waits.retain(|&k: &usize| {
            let made = sites[k].classes.iter().any(|c| of.get(&format!("${c}.vtable")).is_some_and(|i| seen.contains(i)));
            if made {
                live.insert(k);
                work.extend(of.get(&sites[k].function));
            }
            !made
        });
        if work.is_empty() {
            break;
        }
    }
    for text in out.iter_mut().filter(|t| t.contains("(;one:")) {
        for k in text.match_indices("(;one:").filter_map(|(at, m)| site(text, at + m.len())).collect::<Vec<_>>() {
            let (head, tail) = (format!("(call (;one:{k};){}", sites[k].function), format!("(;end:{k};)"));
            let (now, end) = if live.contains(&k) { (format!("(call {}", sites[k].function), String::new()) } else { (format!("(call_ref $method.{}.t", sites[k].kind), " (ref.null nofunc)".to_string()) };
            *text = text.replace(&head, &now).replace(&tail, &end);
        }
    }
}

/// The first field of every table.
pub const IT: &str = "(field $it (ref null struct))";

pub struct Interface<'a> {
    pub me: ClassRef,
    pub decl: &'a TSInterfaceDeclaration<'a>,
    /// What its type parameters stand for in this copy.
    pub env: Env<'a>,
    pub extends: Vec<InterfaceId>,
    pub methods: Vec<Asked<'a>>,
}

/// A method that an interface asks for.
#[derive(Clone)]
pub struct Asked<'a> {
    pub name: &'a str,
    pub params: Rc<[Param<'a>]>,
    pub ret: Type,
    /// Its function type is `$method.N.t`.
    pub kind: usize,
}

impl<'a> Compiler<'a> {
    pub fn new_interface(&mut self, name: Rc<str>, decl: &'a TSInterfaceDeclaration<'a>, env: Env<'a>) -> ClassRef {
        let id = self.interfaces.len();
        self.interface_ids.insert(name.clone(), id);
        let me = ClassRef { id, name };
        self.interfaces.push(Interface { me: me.clone(), decl, env, extends: Vec::new(), methods: Vec::new() });
        me
    }

    /// The interface that `extends` or `implements` names.
    fn interface_named(&mut self, name: &TSTypeName<'a>, types: Option<&'a TSTypeParameterInstantiation<'a>>) -> Res<InterfaceId> {
        let at = name.span();
        if let (Some(types), Some((base, Template::Interface(_)))) = (types, self.template(self.src.text_of(at), at))
            && let Instance::Interface(i) = self.instance(&base, &types.params, at)?
        {
            return Ok(i.id);
        }
        match self.unique(self.src.text_of(at), at).and_then(|n| self.interface_ids.get(&n).copied()) {
            Some(i) if types.is_none() => Ok(i),
            _ => self.fail(at, format!("{} is not an interface of this file", self.src.text_of(at))),
        }
    }

    pub fn declare_interface(&mut self, id: InterfaceId) -> Res<()> {
        let decl = self.interfaces[id].decl;
        self.env = self.interfaces[id].env.clone();
        for e in &decl.extends {
            let up = self.interface_named(&e.type_name, e.type_arguments.as_deref())?;
            self.interfaces[id].extends.push(up);
        }
        for s in &decl.body.body {
            let m = match s {
                TSSignature::TSMethodSignature(m)
                    if !m.optional && m.type_parameters.is_none() && matches!(m.key, PropertyKey::StaticIdentifier(_)) =>
                {
                    m
                }
                TSSignature::TSPropertySignature(_) => return self.fail(s.span(), "an interface has methods only, and getters: a field has another place in each class"),
                _ => return self.fail(s.span(), "an interface has plain methods only"),
            };
            let mut name = self.src.text_of(m.key.span());
            match m.kind {
                TSMethodSignatureKind::Method => {}
                TSMethodSignatureKind::Get => name = self.arena.alloc_str(&format!("get:{name}")),
                TSMethodSignatureKind::Set => name = self.arena.alloc_str(&format!("set:{name}")),
            }
            if self.interfaces[id].methods.iter().any(|a| a.name == name) {
                return self.fail(m.span, format!("{name} is declared twice"));
            }
            let params = self.params(&m.params)?;
            let ret = if m.kind == TSMethodSignatureKind::Set { Type::Void } else { self.result_type(m.return_type.as_deref(), m.span)? };
            let kind = self.types.method(params.iter().map(|p| &p.ty), &ret);
            self.interfaces[id].methods.push(Asked { name, params, ret, kind });
        }
        self.env = Env::default();
        Ok(())
    }

    pub fn declare_implements(&mut self, class: ClassId) -> Res<()> {
        for i in &self.classes[class].decl.implements {
            let id = self.interface_named(&i.expression, i.type_arguments.as_deref())?;
            if self.imported_from(self.classes[class].decl.span, "").is_none() {
                self.interface_of_this_module(id, i.span)?;
            }
            self.classes[class].implements.push(id);
        }
        Ok(())
    }

    /// Whether a value of the interface [id] is one of the interface [of].
    pub fn is_interface_under(&self, id: InterfaceId, of: InterfaceId) -> bool {
        id == of || self.interfaces[id].extends.iter().any(|&up| self.is_interface_under(up, of))
    }

    pub fn implements(&self, class: ClassId, interface: InterfaceId) -> bool {
        self.bases(class).any(|c| self.classes[c].implements.iter().any(|&i| self.is_interface_under(i, interface)))
    }

    /// Every class has what its interfaces ask for; the methods that do go by the interface's function type.
    pub fn link_interfaces(&mut self) -> Res<()> {
        for i in 0..self.interfaces.len() {
            if self.interfaces[i].extends.iter().any(|&up| self.is_circular(up, i, 0)) {
                return self.fail(self.interfaces[i].decl.span, format!("{} extends itself", self.interfaces[i].me.name));
            }
        }
        for class in self.order.clone() {
            for i in 0..self.interfaces.len() {
                let named = self.classes[class].implements.iter().any(|&own| self.is_interface_under(own, i));
                if named {
                    // what is refused is told (Compiler::declared): the class does not stand for the interface where it is refused
                    let (decl, me) = (self.classes[class].decl, self.classes[class].decl.id.as_ref().map(|id| id.name.as_str()));
                    if self.classes[class].plain {
                        let (mine, theirs) = (self.classes[class].me.name.clone(), self.interfaces[i].me.name.clone());
                        let done = self.needs_base(class, self.classes[class].decl.span, format!("{mine} implements {theirs}"));
                        self.declared(done, me.as_slice(), decl.span)?;
                    }
                    let mut refused = false;
                    for asked in self.interfaces[i].methods.clone() {
                        let done = self.link_asked(class, i, &asked);
                        refused |= done.is_err();
                        let names: Vec<_> = me.into_iter().chain([asked.name]).collect();
                        self.declared(done, &names, decl.span)?;
                    }
                    // a class that does not have what the interface asks for does not stand for it
                    if refused {
                        let under: Vec<_> = self.classes[class].implements.iter().copied().filter(|&own| self.is_interface_under(own, i)).collect();
                        self.classes[class].implements.retain(|own| !under.contains(own));
                    }
                }
            }
        }
        Ok(())
    }

    fn is_circular(&self, from: InterfaceId, to: InterfaceId, depth: usize) -> bool {
        from == to || depth > self.interfaces.len() || self.interfaces[from].extends.iter().any(|&up| self.is_circular(up, to, depth + 1))
    }

    fn widen(&mut self, class: ClassId, name: &str, wide: &Type, down: bool) {
        if let Some(own) = self.classes[class].methods.iter_mut().find(|f| f.name == name && f.said.is_none() && !f.ret.is_opt()) {
            own.said = Some(std::mem::replace(&mut own.ret, wide.clone()));
        }
        if down {
            for s in self.classes[class].subclasses.clone() {
                self.widen(s, name, wide, true);
            }
        }
    }

    fn link_asked(&mut self, class: ClassId, interface: InterfaceId, asked: &Asked<'a>) -> Res<()> {
        let (mine, theirs, name) = (self.classes[class].me.name.clone(), self.interfaces[interface].me.name.clone(), asked.name);
        let Some(m) = self.method(class, name).cloned() else {
            return self.fail(self.classes[class].decl.span, format!("{mine} has no method {name}, which {theirs} asks for"));
        };
        if m.decl.value.r#async {
            return self.fail(m.decl.span, format!("{mine}.{name} is async: a method that an interface asks for is not"));
        }
        let mut m = m;
        if matches!(&asked.ret, Type::Opt(inner) if inner.is_same(&m.ret)) && m.ret.is_strict() {
            // the interface gives `T | null`, the class says `T`: one function type of Wasm, and a call by the class is of `T`
            if m.intro != class && !self.implements(m.intro, interface) && self.own_method(m.intro, name).is_some_and(|f| f.is_virtual) {
                let above = self.classes[m.intro].me.name.clone();
                return self.fail(m.decl.span, format!("{above}.{name} is open and never gives null, {theirs}.{name} may: they are one function here. Write `| null` in {above} too, or let {above} implement {theirs}"));
            }
            let all: Vec<ClassId> = self.bases(class).collect();
            for c in all {
                self.widen(c, name, &asked.ret, true);
            }
            m.said = Some(std::mem::replace(&mut m.ret, asked.ret.clone()));
        }
        if !self.same_types(&asked.params, &asked.ret, &m) {
            return self.fail(m.decl.span, format!("{}.{name} has other types than {theirs}.{name}: it has the same", m.class.name));
        }
        if let Some(first) = self.classes[m.intro].methods.iter_mut().find(|f| f.name == name) {
            first.asked = Some(asked.kind);
        }
        Ok(())
    }

    /// Set where the function of [m] stands in the slot of an interface: it has the type `$method.N.t`, and is handed `$VObject`.
    pub fn asked_kind(&self, m: &Method<'a>) -> Option<usize> {
        self.own_method(m.intro, m.name).and_then(|first| first.asked)
    }

    /// The function type of the slot that [m] stands in: what it takes and gives, and the object as `$VObject`.
    pub fn slot_type(&self, m: &Method<'a>) -> String {
        format!("method.{}.t", self.asked_kind(m).expect("a slot has its type (link_slots)"))
    }

    pub fn interface_types(&self) -> Vec<String> {
        if !self.classes.iter().any(|c| !c.plain && c.view.is_none()) {
            return Vec::new();
        }
        let slots: Vec<_> = self.interface_slots().map(|(name, m)| format!("(field ${name} (ref null $method.{}.t))", m.kind)).collect();
        let mut out = vec![format!("  (type $VObject.vt (sub (struct {IT})))"), "  (type $VObject (sub (struct (field $vt (ref $VObject.vt)))))".into()];
        if self.units.is_some() {
            out.extend(self.unit_interface_types());
            return out;
        }
        if !slots.is_empty() {
            out.push(format!("  (type $VObject.it (struct {}))", slots.join(" ")));
        }
        out
    }

    pub fn interface_slots(&self) -> impl Iterator<Item = (String, &Asked<'a>)> {
        self.interfaces.iter().flat_map(|i| i.methods.iter().map(move |m| (format!("{}.{}", i.me.name, m.name), m)))
    }

    /// What the table of [class] has in the slots of the interfaces: a function's name, or the type of the null.
    pub fn interface_entries(&self, class: ClassId) -> Vec<Result<String, usize>> {
        let mut out = Vec::new();
        for (i, interface) in self.interfaces.iter().enumerate() {
            let has = self.implements(class, i);
            out.extend(interface.methods.iter().map(|a| if has { Ok(self.method(class, a.name).expect("linked").wat_name()) } else { Err(a.kind) }));
        }
        out
    }

    /// The method [name] of an interface or of one it extends, and the slot it has.
    fn asked(&self, interface: InterfaceId, name: &str) -> Option<(String, Asked<'a>)> {
        let i = &self.interfaces[interface];
        match i.methods.iter().find(|m| m.name == name) {
            Some(m) => Some((format!("{}.{name}", i.me.name), m.clone())),
            None => i.extends.iter().find_map(|&up| self.asked(up, name)),
        }
    }

    pub fn first_slot(&self, interface: InterfaceId) -> Option<String> {
        let i = &self.interfaces[interface];
        match i.methods.first() {
            Some(m) => Some(format!("{}.{}", i.me.name, m.name)),
            None => i.extends.iter().find_map(|&up| self.first_slot(up)),
        }
    }

    pub fn call_interface(&mut self, e: &'a CallExpression<'a>, object: Value, interface: InterfaceId, name: &str) -> Res<Value> {
        let Some((slot, m)) = self.asked(interface, name) else {
            return self.fail(e.span, format!("{name} is not a method of {}", self.interfaces[interface].me.name));
        };
        self.interface_of_this_module(interface, e.span)?;
        let args = self.given(e.span, &m.params, &e.arguments)?.join(" ");
        Ok(self.call_slot(interface, &slot, &m, &object, &args))
    }

    /// The functions that may answer [name] of an [interface]: those of the classes of this module that implement it.
    fn answers(&self, interface: InterfaceId, name: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for class in (0..self.classes.len()).filter(|&c| !self.classes[c].decl.r#abstract && self.implements(c, interface) && !self.is_unwritten(c)) {
            let f = self.method(class, name).expect("linked").wat_name();
            if !out.contains(&f) {
                out.push(f);
            }
        }
        out
    }

    fn call_slot(&mut self, interface: InterfaceId, slot: &str, m: &Asked<'a>, object: &Value, args: &str) -> Value {
        // a getter or a setter of another module's interface (units.rs): told where the interface is
        if let Err(e) = self.interface_of_this_module(interface, self.interfaces[interface].decl.span)
            && !self.errors.contains(&e)
        {
            self.errors.push(e);
        }
        let code = match self.answers(interface, m.name).as_slice() {
            // a build by modules: a class of another module may answer it (units.rs)
            _ if self.units.is_some() => self.unit_interface_call(slot, m, object, args),
            [] => format!("(call_ref $method.{}.t {} {args} (ref.null nofunc))", m.kind, object.code),
            // settled when the module is whole: where no object of such a class is made, nothing answers (answered)
            [one] => {
                let classes = (0..self.classes.len()).filter(|&c| !self.classes[c].decl.r#abstract && self.implements(c, interface)).map(|c| self.classes[c].me.name.to_string()).collect();
                let k = self.asked_sites.len();
                self.asked_sites.push(AskedSite { classes, function: one.clone(), kind: m.kind });
                format!("(call (;one:{k};){one} {} {args}(;end:{k};))", object.code)
            }
            _ => {
                let Twice { first, again } = self.twice(object, args);
                format!("(call_ref $method.{}.t {first} {args} (struct.get $VObject.it ${slot} (ref.cast (ref $VObject.it) (struct.get $VObject.vt $it (struct.get $VObject $vt {again})))))", m.kind)
            }
        };
        Value { code, ty: m.ret.clone() }
    }

    /// `i.x`, where the interface says `get x(): T`.
    pub fn interface_get(&mut self, object: &Value, name: &str) -> Option<Value> {
        let Type::Interface(i) = &object.ty else { return None };
        let (slot, m) = self.asked(i.id, &format!("get:{name}"))?;
        Some(self.call_slot(i.id, &slot, &m, object, ""))
    }

    /// What `i.x = v` takes.
    pub fn interface_sets(&self, object: &Type, name: &str) -> Option<Type> {
        let Type::Interface(i) = object else { return None };
        self.asked(i.id, &format!("set:{name}")).map(|(_, m)| m.params[0].ty.clone())
    }

    pub fn interface_set(&mut self, interface: &ClassRef, object: &str, name: &str, v: &str) -> String {
        let (slot, m) = self.asked(interface.id, &format!("set:{name}")).expect("found before");
        self.call_slot(interface.id, &slot, &m, &Value { code: object.into(), ty: Type::Interface(interface.clone()) }, v).code
    }
}

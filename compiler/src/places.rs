//! Assignments, as statements and as parts of expressions; and what is assigned to: a variable, a field, a place of an array, a setter.
//! What finds the place runs once, before the value does, as in JavaScript.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Local, Method, Value};
use crate::expressions::Operand;
use crate::maybe::{coerced, number};
use crate::source::Res;
use crate::syntax::{Member, Place, strip};
use crate::types::{ClassId, ClassRef, Elem, Pack, Type};
use crate::views::Slot;

const NO_PLACE: &str = "what is assigned to is a variable, a field or a place of an array";

/// What an assignment leaves for the expression it is part of.
#[derive(Clone, Copy, PartialEq)]
pub enum Keep {
    /// It is a statement.
    Nothing,
    /// The value that was given: `a = b`, `a += b`, `++a`.
    New,
    /// The value from before: `a++`.
    Old,
}

/// The code of a value, and that which reads it once more.
pub struct Twice {
    pub first: String,
    pub again: String,
}

pub enum Where<'a> {
    Local(Local),
    Global(Rc<str>),
    Field {
        class: Rc<str>,
        name: &'a str,
        pack: Option<Pack>,
        object: Twice,
    },
    Element {
        elem: Rc<Elem>,
        array: Twice,
        index: Twice,
    },
    /// `set x(v)`, or `set(i, v)` of a class with `[i: i32]: T`.
    Setter {
        class: ClassRef,
        set: Box<Method<'a>>,
        get: Option<Box<Method<'a>>>,
        object: Twice,
        index: Option<Twice>,
    },
    /// `set x(v)` of an interface.
    Asked {
        interface: ClassRef,
        name: String,
        object: Twice,
    },
    /// Of a view.
    Memory {
        class: ClassId,
        slot: Slot,
        address: Twice,
    },
}

pub struct Target<'a> {
    pub ty: Type,
    pub place: Where<'a>,
}

fn operator(op: AssignmentOperator) -> Option<BinaryOperator> {
    Some(match op {
        AssignmentOperator::Addition => BinaryOperator::Addition,
        AssignmentOperator::Subtraction => BinaryOperator::Subtraction,
        AssignmentOperator::Multiplication => BinaryOperator::Multiplication,
        AssignmentOperator::Division => BinaryOperator::Division,
        AssignmentOperator::Remainder => BinaryOperator::Remainder,
        AssignmentOperator::BitwiseAnd => BinaryOperator::BitwiseAnd,
        AssignmentOperator::BitwiseOR => BinaryOperator::BitwiseOR,
        AssignmentOperator::BitwiseXOR => BinaryOperator::BitwiseXOR,
        AssignmentOperator::ShiftLeft => BinaryOperator::ShiftLeft,
        AssignmentOperator::ShiftRight => BinaryOperator::ShiftRight,
        AssignmentOperator::ShiftRightZeroFill => BinaryOperator::ShiftRightZeroFill,
        _ => return None,
    })
}

/// The name in `(local.get $x)`.
fn local_read(code: &str) -> Option<&str> {
    code.strip_prefix("(local.get $").and_then(|c| c.strip_suffix(')')).filter(|name| !name.contains([' ', ')']))
}

/// Whether [code] may be written a second time after [between] ran: a local that is not set there, or a number.
fn is_repeatable(code: &str, between: &str) -> bool {
    match local_read(code) {
        Some(name) => !between.contains(&cat!("(local.set $", name, " ")) && !between.contains(&cat!("(local.tee $", name, " ")),
        None => code.starts_with("(i32.const ") && code.matches('(').count() == 1,
    }
}

impl<'a> Compiler<'a> {
    /// The variable at the top of a file that [name] stands for.
    pub fn global(&self, name: &str, at: Span) -> Option<usize> {
        self.unique(name, at).and_then(|n| self.global_ids.get(&n).copied())
    }

    /// [between]: what runs before it is read again.
    pub fn twice(&mut self, v: &Value, between: &str) -> Twice {
        if is_repeatable(&v.code, between) {
            return Twice { first: v.code.clone(), again: v.code.clone() };
        }
        let t = self.temp(&v.ty);
        Twice { first: cat!("(local.tee $", t, " ", v.code, ")"), again: cat!("(local.get $", t, ")") }
    }

    fn held(&mut self, v: Value, reads: bool, between: &str) -> Twice {
        if reads { self.twice(&v, between) } else { Twice { first: v.code, again: String::new() } }
    }

    /// A value that is there already goes to [target] (module.rs: `[a, b] = f()`).
    pub fn store_to(&mut self, target: &'a SimpleAssignmentTarget<'a>, at: Span, v: Value) -> Res<String> {
        let target = self.target(Place::of(target), at, false)?;
        if let Where::Local(l) = &target.place {
            let wat = l.wat.clone();
            self.frame().unset.remove(&wat);
        }
        Ok(self.store(target, at, v, Keep::Nothing)?.code)
    }

    pub fn assignment(&mut self, a: &'a AssignmentExpression<'a>, keep: Keep) -> Res<Value> {
        let place = Place::of_assignment(&a.left);
        if a.operator == AssignmentOperator::Assign {
            self.assigned = matches!(a.left, AssignmentTarget::StaticMemberExpression(_)).then_some(&a.right);
            let target = self.target(place, a.span, false);
            self.assigned = None;
            let target = target?;
            let v = self.expr(&a.right, Some(&target.ty))?;
            if let Where::Local(l) = &target.place {
                let wat = l.wat.clone();
                self.frame().unset.remove(&wat);
            }
            return self.store(target, a.span, v, keep);
        }
        let Some(op) = operator(a.operator) else { return self.fail(a.span, format!("{} is not in the subset", a.operator.as_str())) };
        let target = self.target(place, a.span, true)?;
        let now = number(self.load(&target, a.span)?);
        let v = self.arith(a.span, op, Operand::Given(now), &a.right, Some(target.ty.number_in()))?;
        self.store(target, a.span, v, keep)
    }

    /// `++` and `--`.
    pub fn update(&mut self, u: &'a UpdateExpression<'a>, stands_alone: bool) -> Res<Value> {
        let keep = match (stands_alone, u.prefix) {
            (true, _) => Keep::Nothing,
            (_, true) => Keep::New,
            _ => Keep::Old,
        };
        let target = self.target(Place::of(&u.argument), u.span, true)?;
        let now = number(self.load(&target, u.span)?);
        if !now.ty.is_whole() {
            return self.fail(u.span, "++ and -- are for i32 and i64");
        }
        let op = if u.operator == UpdateOperator::Increment { "add" } else { "sub" };
        let old = (keep == Keep::Old).then(|| self.temp(&now.ty));
        let read = old.as_ref().map_or(now.code.clone(), |t| cat!("(local.tee $", t, " ", now.code, ")"));
        let v = Value { code: format!("({t}.{op} {read} ({t}.const 1))", t = now.ty.kind()), ty: now.ty.clone() };
        let Some(old) = old else { return self.store(target, u.span, v, keep) };
        let set = self.store(target, u.span, v, Keep::Nothing)?;
        Ok(Value { code: cat!("(block (result ", now.ty.kind(), ") ", set.code, " (local.get $", old, "))"), ty: now.ty })
    }

    /// Finds a place. [reads]: it is read too, before it is set.
    fn target(&mut self, place: Place<'a>, at: Span, reads: bool) -> Res<Target<'a>> {
        match place {
            Place::Name(n) => self.name_target(n),
            Place::Member(m) => self.member_target(m, at, reads),
            Place::Index(i) => self.index_target(i, reads),
            Place::Other(span) => self.fail(span, NO_PLACE),
        }
    }

    fn name_target(&mut self, n: &'a IdentifierReference<'a>) -> Res<Target<'a>> {
        let name = n.name.as_str();
        let is_const = cat!(name, " is a const: it is not assigned to");
        if let Some(l) = self.find(name)? {
            if l.constant {
                return self.fail(n.span, is_const);
            }
            return Ok(Target { ty: l.ty.clone(), place: Where::Local(l) });
        }
        if self.constant_named(name, n.span)?.is_some() {
            return self.fail(n.span, is_const);
        }
        self.when_global(name, n.span)?;
        let Some(g) = self.global(name, n.span) else { return self.fail(n.span, format!("{name} is not a variable of this file")) };
        if self.is_imported(name, n.span) {
            return self.fail(n.span, format!("{name} is imported: the file that has it assigns to it"));
        }
        let g = &self.globals[g];
        if g.constant {
            return self.fail(n.span, is_const);
        }
        Ok(Target { ty: g.ty.clone(), place: Where::Global(g.name.clone()) })
    }

    fn member_target(&mut self, m: Member<'a>, at: Span, reads: bool) -> Res<Target<'a>> {
        let name = self.src.text_of(m.name);
        let assigned = self.assigned.take();
        if let Some(whole) = self.static_named(m.object, name)? {
            return match self.global_ids.get(&whole).map(|&g| &self.globals[g]) {
                Some(g) if !g.constant => Ok(Target { ty: g.ty.clone(), place: Where::Global(g.name.clone()) }),
                None if !self.constants.contains_key(&whole) => self.fail(m.span, format!("{}: no static field of that name", self.src.text_of(m.span))),
                _ => self.fail(at, format!("{} is readonly", self.src.text_of(m.span))),
            };
        }
        let object = self.object(m.object, false)?;
        if let Type::Ref(c) | Type::View(c) = &object.ty {
            self.may_name(c.id, name, false, m.span)?;
        }
        self.when_field(&object.ty, name, m.span)?;
        if let Some((class, field)) = self.field_of(&object.ty, m.name) {
            if let Some(value) = assigned {
                self.check_null(value, field.at.start, &field.ty)?;
            }
            if field.readonly {
                let owner = &self.classes[field.owner].me;
                let inside = self.frames.last().is_some_and(|f| f.constructs == Some(owner.id)) && self.src.text_of(strip(m.object).span()) == "this";
                let place = if inside { "by a statement of the constructor itself (not inside an if or a loop)".into() } else { cat!("in the constructor of ", owner.name) };
                return self.fail(at, format!("{} is readonly: it is set {place}", field.name));
            }
            let object = self.held(object, reads, "");
            return Ok(Target { ty: field.ty, place: Where::Field { class: class.name, name: field.name, pack: field.pack, object } });
        }
        if let Type::View(class) = object.ty.clone()
            && let Some(target) = self.view_member_target(&class, &object, m.name, at, reads)?
        {
            return Ok(target);
        }
        if let Type::Ref(class) | Type::View(class) = &object.ty
            && let (get, set) = (self.accessor(class.id, "get", name).map(Box::new), self.accessor(class.id, "set", name).map(Box::new))
            && (get.is_some() || set.is_some())
        {
            let class = class.clone();
            let Some(set) = set else { return self.fail(at, format!("{name} has a getter only: it is not assigned to")) };
            let object = self.held(object, reads, "");
            return Ok(Target { ty: set.params[0].ty.clone(), place: Where::Setter { class, set, get, object, index: None } });
        }
        if let (Some(ty), Type::Interface(i)) = (self.interface_sets(&object.ty, name), &object.ty) {
            let interface = i.clone();
            let object = self.held(object, reads, "");
            return Ok(Target { ty, place: Where::Asked { interface, name: name.to_string(), object } });
        }
        self.fail(m.span, format!("{}: no field of that name", self.src.text_of(m.span)))
    }

    fn index_target(&mut self, i: &'a ComputedMemberExpression<'a>, reads: bool) -> Res<Target<'a>> {
        let list = self.object(&i.object, false)?;
        if let Type::View(class) = list.ty.clone() {
            return self.view_element_target(&class, &list, i, reads);
        }
        let (list, index) = self.indexed(i, list)?;
        if let Type::Array(elem) = &list.ty {
            let elem = elem.clone();
            if let Some(outer) = elem.outer.as_ref().filter(|o| !o.mutable) {
                return self.fail(i.span, format!("{} is not written: its places are what it was made with", outer.id));
            }
            if elem.readonly {
                return self.fail(i.span, format!("{} is a readonly array: its places are not written through it", self.src.text_of(i.object.span())));
            }
            let array = self.held(list, reads, &index.code);
            let index = self.held(index, reads, "");
            return Ok(Target { ty: elem.ty.clone(), place: Where::Element { elem, array, index } });
        }
        let Type::Ref(class) = list.ty.clone() else { unreachable!("indexed() lets arrays and classes pass") };
        let Some(set) = self.method(class.id, "set").filter(|_| self.index_signature(class.id).is_some_and(|s| !s.readonly)).cloned() else {
            return self.fail(i.span, format!("{}[i] is readonly", class.name));
        };
        let (set, get) = (Box::new(set), self.method(class.id, "at").cloned().map(Box::new));
        let object = self.held(list, reads, &index.code);
        let index = Some(self.held(index, reads, ""));
        Ok(Target { ty: set.params[1].ty.clone(), place: Where::Setter { class, set, get, object, index } })
    }

    /// Reads a place that was found for being read.
    fn load(&mut self, t: &Target<'a>, at: Span) -> Res<Value> {
        let code = match &t.place {
            Where::Local(l) => {
                self.check_set(&l.wat, "the variable", at)?;
                self.read_local(l)
            }
            Where::Global(name) => self.read_global(&self.globals[self.global_ids[name]]),
            // a field may be one that the struct is made with: the test is then of what is never null, and costs a compare
            Where::Field { class, name, pack, object } => Self::checked(cat!("(struct.get", Pack::how(*pack), " $", class, " $", name, " ", object.again, ")"), &t.ty),
            Where::Element { elem, array, index } => return Ok(self.element(elem, &array.again, &index.again)),
            Where::Asked { interface, name, object } => {
                let object = Value { code: object.again.clone(), ty: Type::Interface(interface.clone()) };
                return match self.interface_get(&object, name) {
                    Some(v) => Ok(v),
                    None => self.fail(at, "this has a setter only: it is not read"),
                };
            }
            Where::Memory { class, slot, address } => return self.load_slot(*class, slot, &t.ty, &address.again, at),
            Where::Setter { class, get, object, index, .. } => {
                let Some(get) = get else { return self.fail(at, "this has a setter only: it is not read") };
                let object = Value { code: object.again.clone(), ty: Type::Ref(class.clone()) };
                return Ok(self.method_call(class, get, &object, index.as_ref().map_or("", |i| &i.again)));
            }
        };
        Ok(Value { code, ty: t.ty.clone() })
    }

    /// `array.get`, with the sign that a packed place has.
    pub fn element(&mut self, elem: &Rc<Elem>, array: &str, index: &str) -> Value {
        let (how, array) = (Pack::how(elem.pack), Self::untested(array));
        let code = cat!("(array.get", how, " ", self.types.array(elem), " ", array, " ", index, ")");
        // a place of an array of another module is as its type says: never empty where that says never null
        Value { code: if elem.outer.is_some() { code } else { Self::checked(code, &elem.ty) }, ty: elem.ty.clone() }
    }

    /// Sets a place, and gives the value where it is asked for.
    fn store(&mut self, t: Target<'a>, at: Span, v: Value, keep: Keep) -> Res<Value> {
        self.check_fits(at, &t.ty, &v.ty)?;
        if let Where::Local(l) = &t.place {
            self.assigned_null(&l.wat.clone(), !v.ty.is_opt() && !v.ty.is_null(), &t.ty, l.cell);
        }
        // the value of `a = b` is that of b: never null where b is not, though a may be
        let given = if t.ty.is_opt() && !v.ty.is_opt() && !v.ty.is_null() { t.ty.sure().clone() } else { t.ty.clone() };
        let v = coerced(v, &t.ty);
        if let (Where::Local(l), Keep::New) = (&t.place, keep)
            && !l.cell
        {
            let code = cat!("(local.tee $", l.wat, " ", v.code, ")");
            return Ok(Value { code: if t.ty.is_opt() && !given.is_opt() { Self::checked(code, &given) } else { code }, ty: given });
        }
        let kept = (keep == Keep::New).then(|| self.temp(&given));
        let v = kept.as_ref().map_or(v.code.clone(), |t| cat!("(local.tee $", t, " ", v.code, ")"));
        let set = match &t.place {
            Where::Local(l) => self.write_local(l, &v),
            Where::Global(name) => cat!("(global.set $", name, " ", v, ")"),
            Where::Field { class, name, object, .. } if self.foreign_never_null(class, name) => {
                cat!("(struct.set $", class, " $", name, " ", object.first, " (ref.as_non_null ", v, "))")
            }
            Where::Field { class, name, object, .. } => cat!("(struct.set $", class, " $", name, " ", Self::untested(&object.first), " ", v, ")"),
            Where::Element { elem, array, index } => cat!("(array.set ", self.types.array(elem), " ", Self::untested(&array.first), " ", index.first, " ", v, ")"),
            Where::Asked { interface, name, object } => self.interface_set(interface, &object.first, name, &v),
            Where::Memory { class, slot, address } => self.store_slot(*class, slot, &address.first, &v, at)?,
            Where::Setter { class, set, object, index, .. } => {
                let args = index.as_ref().map_or(v.clone(), |i| cat!(i.first, " ", v));
                self.method_call(class, set, &Value { code: object.first.clone(), ty: Type::Ref(class.clone()) }, &args).code
            }
        };
        let Some(kept) = kept else { return Ok(Value { code: set, ty: Type::Void }) };
        Ok(Value { code: cat!("(block (result ", self.types.wasm(&given), ") ", set, " (local.get $", kept, "))"), ty: given })
    }
}

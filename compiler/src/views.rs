//! Views of linear memory: a class whose values are addresses, an i32 each (an i64 where its memory has
//! addresses of 64 bits). A field is a load or a store at a fixed offset from it;
//! there is no object, and nothing is made or kept anywhere.
//!
//! ```ts
//! @view(32)
//! class Mote {
//!   @at(0) readonly position!: Vec3f;   // a view inside it: an address again
//!   @at(12, "f32") size!: f64;          // kept as an f32, read as an f64
//!   @at(16) kind!: u8;
//!   readonly [i: i32]: Mote;                   // m[i] is i times the bytes of a Mote further
//! }
//! const m = view<Mote>(address);
//! ```

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Field, Value};
use crate::outside::access;
use crate::places::{Target, Twice, Where};
use crate::source::Res;
use crate::types::{ClassId, ClassRef, Type};

/// `--debug-checks`: an index of a view whose count was said is looked at.
pub static CHECKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn checks() -> bool {
    CHECKS.load(std::sync::atomic::Ordering::Relaxed)
}

const HOW: &str = "@view(bytes) is how it is written: the bytes from one to the next, and a memory where there are several: @view(16, memory); how the rows of its index are kept, in quotes: @view(4, \"f32\")";
const AT: &str = "a field of a view says where it is: @at(8) x!: i32, or @at(8, \"f32\") x!: f64";
/// Marks the additions that are made here: the next offset is added to theirs instead of to the address.
const ADDED: &str = "(i32.add (;view;) ";
/// The same in a memory with addresses of 64 bits.
const ADDED_64: &str = "(i64.add (;view;) ";

/// `@view(32)`, `@view(32, memory)`, `@view(4, "f32")`, `@view(4, memory, "f32")`
#[derive(Clone, Copy)]
pub struct ViewLayout<'a> {
    pub stride: u32,
    memory: Option<&'a str>,
    /// How the rows of its index are kept, where that is not their type: `@view(4, "f32") class Floats { [i: i32]: f64 }`.
    kept: Option<&'a str>,
}

/// A place in a view, and how it is kept there. `convert`: from what is loaded, and to what is stored.
#[derive(Clone)]
pub struct Slot {
    pub offset: u32,
    /// Of what is there: an index goes on by them.
    pub bytes: u32,
    pub kept: Kept,
}

#[derive(Clone)]
pub enum Kept {
    /// Another view: its address.
    Inside,
    Number {
        kind: &'static str,
        convert: Convert,
    },
}

#[derive(Clone, Copy)]
pub enum Convert {
    Nothing,
    /// An f32 there, an f64 here.
    Promote,
    /// Any number but 0 is true.
    Truth,
}

fn number_of(text: &str) -> Option<u32> {
    text.parse().ok().filter(|&n: &u32| i32::try_from(n).is_ok())
}

fn quoted(text: &str) -> Option<&str> {
    text.strip_prefix('"').and_then(|t| t.strip_suffix('"'))
}

/// The number in `(i32.const 4)`.
fn constant_of(code: &str) -> Option<u32> {
    code.strip_prefix("(i32.const ").or_else(|| code.strip_prefix("(i64.const ")).and_then(|c| c.strip_suffix(')')).and_then(number_of)
}

/// [address] and what was added to it here.
pub fn parts(address: &str) -> (&str, u32) {
    let inner = address.strip_prefix(ADDED).or_else(|| address.strip_prefix(ADDED_64)).and_then(|a| a.strip_suffix(')'));
    let split = inner.and_then(|a| a.rfind(" (i32.const ").or_else(|| a.rfind(" (i64.const ")).map(|i| (&a[..i], constant_of(&a[i + 1..]))));
    match split {
        Some((base, Some(offset))) => (base, offset),
        _ => (address, 0),
    }
}

fn further(address: &str, by: u32, wide: bool) -> String {
    let (t, added) = if wide { ("i64", ADDED_64) } else { ("i32", ADDED) };
    let (base, offset) = parts(address);
    match offset.checked_add(by) {
        Some(0) => base.into(),
        Some(sum) => format!("{added}{base} ({t}.const {sum}))"),
        None => format!("({t}.add {address} ({t}.const {by}))"),
    }
}

/// How a place whose type is written [text] is kept: `u8` and `f64` say it themselves, [how] says it for others.
fn kept(text: &str, ty: Option<&Type>, how: Option<&str>) -> Option<(&'static str, Convert, Type)> {
    let small = |name: &str| ["i8", "u8", "i16", "u16"].into_iter().find(|&k| k == name);
    if let Some(kind) = small(text) {
        return how.is_none().then_some((kind, Convert::Nothing, Type::I32));
    }
    let (kind, convert) = match (ty?, how) {
        (t, None) if t.is_number() => (t.kind(), Convert::Nothing),
        (Type::F64, Some("f32")) => ("f32", Convert::Promote),
        (Type::I32, Some(how)) => (small(how)?, Convert::Nothing),
        (Type::Bool, Some("u8")) => ("u8", Convert::Truth),
        (Type::Bool, Some("i32")) => ("i32", Convert::Truth),
        _ => return None,
    };
    Some((kind, convert, ty?.clone()))
}

fn bytes_of(kind: &str) -> u32 {
    kind.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().map_or(4, |bits| bits / 8)
}

impl<'a> Compiler<'a> {
    /// What stands before the class at [at]; None: it is no view.
    pub fn view_layout(&self, at: Span) -> Res<Option<ViewLayout<'a>>> {
        let Some((span, parts)) = self.tag(at, "view")? else { return Ok(None) };
        // after the bytes: a memory by its name, and in quotes how the rows of the index are kept
        let (kept, memory): (Vec<_>, Vec<_>) = parts.iter().skip(1).copied().partition(|p| p.starts_with('"'));
        match (parts.first().and_then(|p| number_of(p)), memory.as_slice(), kept.as_slice()) {
            (Some(stride), [] | [_], [] | [_]) if stride > 0 && memory.iter().all(|m| !m.is_empty()) && kept.iter().all(|k| quoted(k).is_some()) => {
                Ok(Some(ViewLayout { stride, memory: memory.first().copied(), kept: kept.first().and_then(|k| quoted(k)) }))
            }
            _ => self.fail(span, HOW),
        }
    }

    /// What a view is not: an object.
    pub fn check_view(&self, class: ClassId) -> Res<()> {
        let c = &self.classes[class];
        let name = &c.me.name;
        if let Some(h) = &c.decl.heritage {
            return self.fail(h.expression.span(), format!("{name} is a view: it has no base"));
        }
        if let Some(i) = c.decl.implements.first() {
            return self.fail(i.span, format!("{name} is a view: it goes through no interface"));
        }
        if let Some(c) = &c.constructor {
            return self.fail(c.decl.span, format!("{name} is a view, an address: nothing is made, so it has no constructor"));
        }
        if let Some(s) = c.index.filter(|s| !s.readonly) {
            let is_inside = matches!(self.classes[class].element, Some((_, Slot { kept: Kept::Inside, .. })));
            if is_inside {
                return self.fail(s.span, "what is inside a view stays where it is: readonly [i: i32]");
            }
        }
        Ok(())
    }

    /// The place that the decorator before [at] gives. [needed]: without one it is refused, else it is the start.
    fn slot(&mut self, class: ClassId, at: Span, annotation: &'a TSTypeAnnotation<'a>, needed: bool) -> Res<(Type, Slot)> {
        let tag = self.tag(at, "at")?;
        if tag.is_none() && needed {
            return self.fail(at, AT);
        }
        let (span, parts) = tag.unwrap_or((at, vec!["0"]));
        let (Some(offset), how) = (parts.first().and_then(|p| number_of(p)), parts.get(1).map(|p| quoted(p))) else { return self.fail(span, AT) };
        if parts.len() > 2 || how == Some(None) {
            return self.fail(span, AT);
        }
        // an index is the rows from the address on: it has no place of its own, and the class says how they are kept
        let how = how.flatten().or(if needed { None } else { self.classes[class].view.and_then(|v| v.kept) });
        let text = self.src.text_of(self.through(&annotation.type_annotation).span());
        let ty = if ["i8", "u8", "i16", "u16"].contains(&text) { None } else { Some(self.type_of(&annotation.type_annotation)?) };
        let stride = self.classes[class].view.expect("a view").stride;
        let (bytes, ty, kept) = match (&ty, how) {
            (Some(Type::View(inner)), None) => (self.classes[inner.id].view.expect("a view").stride, Type::View(inner.clone()), Kept::Inside),
            _ => match kept(text, ty.as_ref(), how) {
                Some((kind, convert, ty)) => (bytes_of(kind), ty, Kept::Number { kind, convert }),
                None if matches!(ty, Some(Type::Bool)) => return self.fail(at, "a bool in a memory says its bytes: @at(8, \"u8\") or @at(8, \"i32\")"),
                None => {
                    return self.fail(at, format!("{text} is not kept in a memory{}: a view has numbers, bool and other views", how.map_or(String::new(), |h| format!(" as {h}"))));
                }
            },
        };
        if offset.checked_add(bytes).is_none_or(|end| end > stride) {
            return self.fail(span, format!("it ends at {}, and the view has {stride} bytes", u64::from(offset) + u64::from(bytes)));
        }
        Ok((ty, Slot { offset, bytes, kept }))
    }

    pub fn view_field(&mut self, class: ClassId, p: &'a PropertyDefinition<'a>) -> Res<()> {
        let name = self.src.text_of(p.key.span());
        if let Some(value) = &p.value {
            return self.fail(value.span(), "a field of a view has the value that is in the memory");
        }
        let Some(annotation) = p.type_annotation.as_deref() else { return self.fail(p.span, "a type is needed here") };
        let (ty, slot) = self.slot(class, p.span, annotation, true)?;
        if matches!(slot.kept, Kept::Inside) && !p.readonly {
            return self.fail(p.span, format!("{name} is a view inside this one, it stays where it is: readonly {name}"));
        }
        if self.classes[class].fields.iter().any(|f| f.name == name) {
            return self.fail(p.span, format!("{name} is declared twice"));
        }
        self.classes[class].fields.push(Field { name, ty, pack: None, init: None, owner: class, readonly: p.readonly, strict: false, at: p.span, slot: Some(slot) });
        Ok(())
    }

    /// `[i: i32]: T`: i times the bytes of a T further.
    pub fn view_index(&mut self, class: ClassId, s: &'a TSIndexSignature<'a>) -> Res<()> {
        self.classes[class].element = Some(self.slot(class, s.span, &s.type_annotation, false)?);
        Ok(())
    }

    /// Which views are addresses of 64 bits: those of a memory that has such. Known once the memories are.
    pub fn mark_wide(&mut self) -> Res<()> {
        for class in 0..self.classes.len() {
            let Some(view) = self.classes[class].view else { continue };
            let index = match view.memory {
                Some(name) => self.memory_by_name(name, self.classes[class].decl.span),
                None => (self.memories.len() == 1).then_some(0),
            };
            if index.is_some_and(|i| self.memories[i].wide) {
                self.types.wide.insert(class);
            }
        }
        // a view inside a view is an address of the same memory
        for (class, c) in self.classes.iter().enumerate().filter(|(_, c)| c.view.is_some()) {
            for (ty, at) in c.fields.iter().map(|f| (&f.ty, f.at)).chain(c.element.iter().map(|e| (&e.0, c.decl.span))) {
                if let Type::View(inner) = ty
                    && self.types.wide.contains(&inner.id) != self.types.wide.contains(&class)
                {
                    return self.fail(at, format!("{} is a view of a memory with other addresses than that of {}: a view inside a view is in the same memory", inner.name, c.me.name));
                }
            }
        }
        // what the interfaces ask for was written before the memories were known
        for i in 0..self.interfaces.len() {
            for m in 0..self.interfaces[i].methods.len() {
                let asked = self.interfaces[i].methods[m].clone();
                self.interfaces[i].methods[m].kind = self.types.method(asked.params.iter().map(|p| &p.ty), &asked.ret);
            }
        }
        Ok(())
    }

    pub fn is_wide(&self, class: ClassId) -> bool {
        self.types.wide.contains(&class)
    }

    /// The type of the address of a view.
    fn address_type(&self, class: ClassId) -> Type {
        if self.is_wide(class) { Type::I64 } else { Type::I32 }
    }

    /// The memory of a view, as an instruction names it.
    pub fn memory_of(&self, class: ClassId, at: Span) -> Res<String> {
        let c = &self.classes[class];
        let named = c.view.and_then(|v| v.memory);
        let index = match named {
            Some(name) => self.memory_by_name(name, c.decl.span),
            None => (self.memories.len() == 1).then_some(0),
        };
        match (index, self.memories.len()) {
            (Some(_), 1) => Ok(String::new()),
            (Some(i), _) => Ok(cat!(" $", self.memories[i].name())),
            (None, 0) => self.fail(at, crate::outside::NO_MEMORY),
            (None, _) => self.fail(c.decl.span, "there are several memories: @view(16, memory) says which, by its name in this file"),
        }
    }

    pub fn load_slot(&self, class: ClassId, slot: &Slot, ty: &Type, address: &str, at: Span) -> Res<Value> {
        let Kept::Number { kind, convert } = &slot.kept else { return Ok(Value { code: further(address, slot.offset, self.is_wide(class)), ty: ty.clone() }) };
        let (address, offset) = match parts(address) {
            (base, more) if more.checked_add(slot.offset).is_some() => (base, more + slot.offset),
            _ => (address, slot.offset),
        };
        let (instruction, _, _) = access(&cat!("load_", kind)).expect("a kind that is loaded");
        let load = cat!("(", instruction, self.memory_of(class, at)?, if offset == 0 { String::new() } else { format!(" offset={offset}") }, " ", address, ")");
        let code = match convert {
            Convert::Nothing => load,
            Convert::Promote => cat!("(f64.promote_f32 ", load, ")"),
            Convert::Truth => cat!("(i32.ne ", load, " (i32.const 0))"),
        };
        Ok(Value { code, ty: ty.clone() })
    }

    pub fn store_slot(&self, class: ClassId, slot: &Slot, address: &str, value: &str, at: Span) -> Res<String> {
        let Kept::Number { kind, convert } = &slot.kept else { unreachable!("a view inside a view is readonly") };
        let (address, offset) = match parts(address) {
            (base, more) if more.checked_add(slot.offset).is_some() => (base, more + slot.offset),
            _ => (address, slot.offset),
        };
        let (instruction, _, _) = access(&cat!("store_", kind)).expect("a kind that is stored");
        let value = if matches!(convert, Convert::Promote) { cat!("(f32.demote_f64 ", value, ")") } else { value.into() };
        Ok(cat!("(", instruction, self.memory_of(class, at)?, if offset == 0 { String::new() } else { format!(" offset={offset}") }, " ", address, " ", value, ")"))
    }

    /// `v.x`, a field.
    pub fn view_member(&self, v: &Value, name: Span) -> Res<Option<Value>> {
        let Type::View(class) = &v.ty else { return Ok(None) };
        let Some(field) = self.classes[class.id].fields.iter().find(|f| f.name == self.src.text_of(name)) else { return Ok(None) };
        self.load_slot(class.id, field.slot.as_ref().expect("a field of a view"), &field.ty, &v.code, name).map(Some)
    }

    /// The address of `v[i]` less the offset that the index has itself, with what it holds.
    pub fn view_place(&mut self, class: &ClassRef, v: &Value, i: &'a ComputedMemberExpression<'a>) -> Res<(Type, Slot, String)> {
        let Some((ty, slot)) = self.classes[class.id].element.clone() else { return self.fail(i.span, format!("{} has no index: readonly [i: i32]: {}", class.name, class.name)) };
        let index = self.expr(&i.expression, Some(&Type::I32))?;
        self.check_fits(i.expression.span(), &Type::I32, &index.ty)?;
        let index = Value { code: self.checked_row(&v.code, index.code, i)?, ty: Type::I32 };
        let stride = slot.bytes;
        let wide = self.is_wide(class.id);
        let t = if wide { "i64" } else { "i32" };
        let address = match constant_of(&index.code).and_then(|n| n.checked_mul(stride)).filter(|&n| i32::try_from(n).is_ok()) {
            Some(by) => further(&v.code, by, wide),
            None => {
                // the row is an i32 in both; in a memory of 64 bits it is widened before it is multiplied
                let row = if wide { cat!("(i64.extend_i32_s ", index.code, ")") } else { index.code };
                let by = if stride == 1 { row } else { format!("({t}.mul {row} ({t}.const {stride}))") };
                let (base, offset) = parts(&v.code);
                further(&cat!("(", t, ".add ", base, " ", by, ")"), offset, wide)
            }
        };
        Ok((ty, slot, address))
    }

    pub fn view_element(&mut self, class: &ClassRef, v: &Value, i: &'a ComputedMemberExpression<'a>) -> Res<Value> {
        let (ty, slot, address) = self.view_place(class, v, i)?;
        self.load_slot(class.id, &slot, &ty, &address, i.span)
    }

    pub fn view_element_target(&mut self, class: &ClassRef, v: &Value, i: &'a ComputedMemberExpression<'a>, reads: bool) -> Res<Target<'a>> {
        if self.classes[class.id].index.is_some_and(|s| s.readonly) {
            return self.fail(i.span, format!("{}[i] is readonly", class.name));
        }
        let (ty, slot, address) = self.view_place(class, v, i)?;
        Ok(self.slot_target(class.id, slot, ty, address, reads))
    }

    pub fn view_member_target(&mut self, class: &ClassRef, v: &Value, name: Span, at: Span, reads: bool) -> Res<Option<Target<'a>>> {
        let Some(field) = self.classes[class.id].fields.iter().find(|f| f.name == self.src.text_of(name)).cloned() else { return Ok(None) };
        if field.readonly {
            return self.fail(at, format!("{} is readonly", field.name));
        }
        Ok(Some(self.slot_target(class.id, field.slot.expect("a field of a view"), field.ty, v.code.clone(), reads)))
    }

    /// The address is kept without the offset: that stays in the instruction.
    fn slot_target(&mut self, class: ClassId, slot: Slot, ty: Type, address: String, reads: bool) -> Target<'a> {
        let (base, offset) = parts(&address);
        let base = if reads { self.twice(&Value { code: base.into(), ty: self.address_type(class) }, "") } else { Twice { first: base.into(), again: String::new() } };
        let address = Twice { first: further(&base.first, offset, self.is_wide(class)), again: further(&base.again, offset, self.is_wide(class)) };
        Target { ty, place: Where::Memory { class, slot, address } }
    }

    /// `view<Mote>(address)` and `addressOf(mote)`: the same number, by another name: an i32, or an i64 in a memory of 64 bits.
    pub fn call_view(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let makes = match name {
            "view" => true,
            "addressOf" => false,
            _ => return Ok(None),
        };
        let (arg, count) = match e.arguments.as_slice() {
            [arg] => (arg, None),
            [arg, count] if makes => (arg, Some(count)),
            _ => return self.fail(e.span, "1 arguments are needed"),
        };
        let arg = self.argument(arg)?;
        if !makes {
            let v = self.expr(arg, None)?;
            let Type::View(class) = &v.ty else { return self.fail(arg.span(), "addressOf(v) is for a view: an object has no address") };
            return Ok(Some(Value { code: v.code, ty: self.address_type(class.id) }));
        }
        let ty = match e.type_arguments.as_ref().map(|t| t.params.as_slice()) {
            Some([t]) => self.type_of(t)?,
            _ => return self.fail(e.span, "view<Mote>(address): the view is written out"),
        };
        let Type::View(class) = &ty else { return self.fail(e.span, "view<T>(address) is for a class with @view(bytes) before it") };
        let address = self.address_type(class.id);
        let v = self.expr(arg, Some(&address))?;
        self.check_fits(arg.span(), &address, &v.ty)?;
        if let Some(count) = count {
            if self.counted != Some(e.span) {
                return self.fail(e.span, "how many rows a view has is said where a const holds it: const m = view<Motes>(p, n)");
            }
            if self.classes[class.id].element.is_none() {
                return self.fail(e.span, format!("{} has no index, so it has no count of rows", class.name));
            }
            let count = self.argument(count)?;
            let n = self.expr(count, Some(&Type::I32))?;
            self.check_fits(count.span(), &Type::I32, &n.ty)?;
            // without the checks it is not in the module: it has to be something that may be left out
            if ["(call", ".set", ".tee", ".div", ".rem", ".load", "ref.", "(array.", ".new"].iter().any(|w| n.code.contains(w)) {
                return self.fail(count.span(), "the count is only read with --debug-checks: a number, a variable, or a sum or product of them");
            }
            self.count = Some(n.code);
        }
        Ok(Some(Value { code: v.code, ty }))
    }

    /// Keeps what `view<V>(p, count)` said of the view in the local [view]. A number written out costs nothing, and is known without the
    /// checks too.
    pub fn keep_count(&mut self, view: &str, count: String) -> Option<String> {
        if constant_of(&count).is_some() {
            self.frame().counts.insert(view.into(), count);
            return None;
        }
        if !checks() {
            return None;
        }
        let local = self.new_name(&cat!(view, ".count"));
        self.add_to_function(&local, "i32");
        self.frame().counts.insert(view.into(), cat!("(local.get $", local, ")"));
        Some(cat!("(local.set $", local, " ", count, ")"))
    }

    /// [index], of a row of [view]: with --debug-checks it stops the module when there is no such row, and leaves index and count in two
    /// globals. One that is written out is refused here.
    fn checked_row(&mut self, view: &str, index: String, at: &'a ComputedMemberExpression<'a>) -> Res<String> {
        let Some(count) = view.strip_prefix("(local.get $").and_then(|v| v.strip_suffix(')')).and_then(|v| self.frames.last()?.counts.get(v).cloned()) else { return Ok(index) };
        let written = index.strip_prefix("(i32.const ").and_then(|c| c.strip_suffix(')')).and_then(|c| c.parse::<i64>().ok());
        if let (Some(i), Some(n)) = (written, constant_of(&count)) {
            if i < 0 || i >= i64::from(n) {
                return self.fail(at.span, format!("{} has {n} rows: there is no row {i}", self.src.text_of(at.object.span())));
            }
            return Ok(index);
        }
        if !checks() {
            return Ok(index);
        }
        self.looks = true;
        let t = self.temp(&Type::I32);
        let stop = self.stop(at.span, None, "a row that the view does not have")?;
        Ok(format!(
            "(block (result i32) (local.set ${t} {index}) (if (i32.ge_u (local.get ${t}) {count}) (then (global.set $wts.index (local.get ${t})) (global.set $wts.count {count}) {stop})) (local.get ${t}))"
        ))
    }
}

//! The types of the subset and how they are written in WAT. Function types and array types get a number when first written.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub type ClassId = usize;

#[derive(Clone)]
pub struct ClassRef {
    pub id: ClassId,
    pub name: Rc<str>,
}

/// What a place of an array holds: a packed one is kept in 1 or 2 bytes and read as an i32.
#[derive(Clone)]
pub struct Elem {
    pub ty: Type,
    pub pack: Option<Pack>,
    /// An array type of another module (foreign.rs), by its name there.
    pub outer: Option<Rc<OuterArray>>,
    /// `readonly T[]`: the same array, whose places this type does not write. It goes where `T[]` is taken, not the other way.
    pub readonly: bool,
}

/// An array type as the binary of another module has it.
pub struct OuterArray {
    /// Its name in the WAT, without the `$`: `m:Points`.
    pub id: String,
    /// Whether its places are written.
    pub mutable: bool,
    /// Whether an array of it can be made empty: its places are no reference that is never null.
    pub empty: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Pack {
    pub bits: u8,
    pub signed: bool,
}

impl Pack {
    /// `u8`, as it is written.
    pub fn named(name: &str) -> Option<Pack> {
        let (bits, signed) = match name {
            "i8" => (8, true),
            "u8" => (8, false),
            "i16" => (16, true),
            "u16" => (16, false),
            _ => return None,
        };
        Some(Pack { bits, signed })
    }

    /// What `struct.get` and `array.get` end with for a place that is kept so.
    pub fn how(pack: Option<Pack>) -> &'static str {
        match pack {
            Some(p) if p.signed => "_s",
            Some(_) => "_u",
            None => "",
        }
    }
}

pub struct Signature {
    pub params: Vec<Type>,
    pub ret: Type,
    /// A function type of another module (foreign.rs): what a bare reference of it is typed with.
    pub outer: Option<Rc<OuterFn>>,
}

/// A function type as the binary of another module has it.
pub struct OuterFn {
    /// Its name in the WAT, without the `$`: `m:Area`.
    pub id: String,
    /// Each parameter and the result as written there: `(ref $m:Shape)`.
    pub params: Vec<String>,
    pub result: Option<String>,
}

/// The function that a copy of a generic is made for.
pub struct Callee {
    /// Its name in the WAT, without the `$`.
    pub wat: String,
    pub signature: Rc<Signature>,
    /// The Wasm types of what it takes from around it: its last parameters.
    pub captures: Vec<String>,
}

#[derive(Clone)]
pub enum Type {
    I32,
    I64,
    F32,
    F64,
    Bool,
    Void,
    /// The type of `null` itself.
    Null,
    /// Of what does not come back: `trap(1)`.
    Never,
    /// A number or null (`maybe`).
    Maybe(Rc<Type>),
    /// A reference or null: `C | null`, `string | null`, `i32[] | null`. A reference type that is written without `| null` is
    /// never null (nulls.rs). `unknown` and `externref` have null in them and are never in one of these.
    Opt(Rc<Type>),
    /// `unknown`, also what a `catch` gets: an object before `instanceof` says what it is; `anyref`, as Dart has it at its border.
    Thrown,
    Extern,
    /// `exnref`: what was thrown, as Wasm has it: any tag with its values. null is in it, as in an externref (module.rs).
    Exn,
    /// A string of JavaScript.
    Str,
    Ref(ClassRef),
    /// An address, by the class that says what is there (`views`).
    View(ClassRef),
    /// An object by an interface it implements.
    Interface(ClassRef),
    Array(Rc<Elem>),
    /// `Closure<(a: A) => R>`: an object, the function first and then what it takes from around it.
    Fn(Rc<Signature>),
    /// `(a: A) => R`: a reference to a function and nothing else. No object, no hidden argument.
    Bare(Rc<Signature>),
    /// `F extends (a: A) => R`, in the copy of a generic for one function that is given: no value, the call is of that function.
    /// What the function takes from around it is handed on as parameters of the copy (callee.rs).
    Callee(Rc<Callee>),
    /// 128 bits of SIMD (simd.rs).
    V128,
    /// 31 bits in a reference, no object behind it (builtins.rs).
    I31,
    /// `[i32, f64]`: the several results of a function, or what a tag carries. Never the type of a place (module.rs).
    Tuple(Rc<[Type]>),
}

impl Type {
    pub fn is_number(&self) -> bool {
        matches!(self, Type::I32 | Type::I64 | Type::F32 | Type::F64)
    }

    pub fn is_whole(&self) -> bool {
        matches!(self, Type::I32 | Type::I64)
    }

    pub fn is_reference(&self) -> bool {
        matches!(self, Type::Ref(_) | Type::Interface(_) | Type::Fn(_) | Type::Bare(_) | Type::Extern | Type::Exn | Type::Str | Type::Array(_) | Type::Thrown | Type::I31 | Type::Opt(_))
    }

    /// A reference that may be null by what is written: `C | null`.
    pub fn is_opt(&self) -> bool {
        matches!(self, Type::Opt(_))
    }

    /// A reference that is never null in Wasm either: `(ref $T)`. Strings and externref stay nullable there.
    pub fn is_strict(&self) -> bool {
        matches!(self, Type::Ref(_) | Type::Interface(_) | Type::Fn(_) | Type::Bare(_) | Type::Array(_) | Type::I31)
    }

    /// The type without `| null` of a reference.
    pub fn sure(&self) -> &Type {
        if let Type::Opt(t) = self { t } else { self }
    }

    /// Whether null is one of its values, as it is written: `C | null`, `i32 | null`, `unknown`, `externref`.
    pub fn accepts_null(&self) -> bool {
        matches!(self, Type::Opt(_) | Type::Maybe(_) | Type::Thrown | Type::Extern | Type::Exn)
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Type::Null)
    }

    pub fn is_void(&self) -> bool {
        matches!(self, Type::Void)
    }

    pub fn is_bool(&self) -> bool {
        matches!(self, Type::Bool)
    }

    pub fn same_kind(&self, other: &Type) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// One and the same type, down to what an array holds: `u8[]` is no `i8[]`, though both are kept as bytes.
    pub fn is_same(&self, other: &Type) -> bool {
        match (self, other) {
            (Type::Ref(a), Type::Ref(b)) | (Type::Interface(a), Type::Interface(b)) | (Type::View(a), Type::View(b)) => a.id == b.id,
            (Type::Array(a), Type::Array(b)) => a.pack == b.pack && a.outer.as_ref().map(|o| &o.id) == b.outer.as_ref().map(|o| &o.id) && a.ty.is_same(&b.ty),
            (Type::Fn(a), Type::Fn(b)) | (Type::Bare(a), Type::Bare(b)) => {
                a.params.len() == b.params.len()
                    && a.ret.is_same(&b.ret)
                    && a.params.iter().zip(&b.params).all(|(a, b)| a.is_same(b))
                    && a.outer.as_ref().map(|o| &o.id) == b.outer.as_ref().map(|o| &o.id)
            }
            (Type::Maybe(a), Type::Maybe(b)) | (Type::Opt(a), Type::Opt(b)) => a.is_same(b),
            (Type::Callee(a), Type::Callee(b)) => a.wat == b.wat,
            (Type::Tuple(a), Type::Tuple(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.is_same(b)),
            _ => self.same_kind(other),
        }
    }

    /// The name of a type that has no parts.
    pub fn kind(&self) -> &'static str {
        match self {
            Type::I32 => "i32",
            Type::I64 => "i64",
            Type::F32 => "f32",
            Type::F64 => "f64",
            Type::Bool => "bool",
            Type::Void => "void",
            Type::Null => "null",
            Type::Maybe(_) => "maybe",
            Type::Opt(_) => "opt",
            Type::Never => "never",
            Type::Thrown => "unknown",
            Type::Extern => "extern",
            Type::Exn => "exnref",
            Type::Str => "string",
            Type::Ref(_) | Type::Interface(_) => "ref",
            Type::View(_) => "view",
            Type::Array(_) => "arr",
            Type::Fn(_) => "fn",
            Type::Bare(_) => "bare",
            Type::Callee(_) => "callee",
            Type::V128 => "v128",
            Type::I31 => "i31",
            Type::Tuple(_) => "tuple",
        }
    }

    pub fn number_named(name: &str) -> Option<Type> {
        Some(match name {
            "i32" => Type::I32,
            "i64" => Type::I64,
            "f32" => Type::F32,
            "f64" => Type::F64,
            _ => return None,
        })
    }
}

/// The function and array types met so far. A function value is a struct `$clo.N` whose first field is the function.
#[derive(Default)]
pub struct TypeTables {
    /// The views whose addresses are an i64 (views.rs).
    pub wide: std::collections::HashSet<ClassId>,
    signature_ids: HashMap<String, usize>,
    pub signatures: Vec<Rc<Signature>>,
    array_ids: HashMap<String, usize>,
    pub arrays: Vec<Rc<Elem>>,
    method_ids: HashMap<String, usize>,
    /// The function types of the interfaces' methods, without `this`: parameters and result.
    pub methods: Vec<String>,
    cell_ids: HashMap<String, usize>,
    pub cells: Vec<Type>,
    /// The signatures that a closure has, and those that a bare reference has: each kind of type is written for its own only.
    pub closed: HashSet<usize>,
    pub bare: HashSet<usize>,
}

impl TypeTables {
    /// The number of a closure's signature: `$clo.N` and `$fn.N.t`.
    pub fn signature(&mut self, t: &Rc<Signature>) -> usize {
        let n = self.signature_id(t);
        self.closed.insert(n);
        n
    }

    /// The type of a bare reference: `$bare.N`, or the type of the other module.
    pub fn bare_type(&mut self, t: &Rc<Signature>) -> String {
        if let Some(outer) = &t.outer {
            return format!("${}", outer.id);
        }
        let n = self.signature_id(t);
        self.bare.insert(n);
        format!("$bare.{n}")
    }

    fn signature_id(&mut self, t: &Rc<Signature>) -> usize {
        let params: Vec<_> = t.params.iter().map(|p| self.wasm(p)).collect();
        let ret = if t.ret.is_void() { String::new() } else { self.wasm(&t.ret) };
        let key = format!("{} > {ret}", params.join(" "));
        *self.signature_ids.entry(key).or_insert_with(|| {
            self.signatures.push(t.clone());
            self.signatures.len() - 1
        })
    }

    /// The type of an array: `$arr.N`, or that of the other module.
    pub fn array(&mut self, t: &Rc<Elem>) -> String {
        if let Some(outer) = &t.outer {
            return format!("${}", outer.id);
        }
        let key = self.storage(t);
        let n = *self.array_ids.entry(key).or_insert_with(|| {
            self.arrays.push(t.clone());
            self.arrays.len() - 1
        });
        format!("$arr.{n}")
    }

    pub fn method<'t>(&mut self, params: impl IntoIterator<Item = &'t Type>, ret: &Type) -> usize {
        let key = format!("{}{}", self.params(params), self.result(ret));
        *self.method_ids.entry(key.clone()).or_insert_with(|| {
            self.methods.push(key);
            self.methods.len() - 1
        })
    }

    /// The struct of one field that a variable of this type is kept in.
    pub fn cell(&mut self, t: &Type) -> usize {
        let key = self.loose(t);
        *self.cell_ids.entry(key).or_insert_with(|| {
            self.cells.push(t.clone());
            self.cells.len() - 1
        })
    }

    pub fn storage(&mut self, t: &Elem) -> String {
        match t.pack {
            Some(pack) => format!("i{}", pack.bits),
            None => self.loose(&t.ty),
        }
    }

    /// The type of a place that starts empty (a place of an array, a variable at the top, a cell, a field that the struct is
    /// made without): null is in it, whatever the source says, and what is read from it is tested where the source says never null.
    pub fn loose(&mut self, t: &Type) -> String {
        let wasm = self.wasm(t);
        if t.is_strict() { wasm.replacen("(ref ", "(ref null ", 1) } else { wasm }
    }

    /// The type of a local, a field, a parameter: `(ref $T)` for `T`, `(ref null $T)` for `T | null`.
    pub fn wasm(&mut self, t: &Type) -> String {
        match t {
            Type::Array(e) => format!("(ref {})", self.array(e)),
            Type::Ref(c) => format!("(ref ${})", c.name),
            Type::Interface(_) => "(ref $VObject)".into(),
            Type::Fn(s) => format!("(ref $clo.{})", self.signature(s)),
            Type::Bare(s) => format!("(ref {})", self.bare_type(s)),
            Type::Extern | Type::Str => "externref".into(),
            Type::Exn => "exnref".into(),
            Type::Thrown => "anyref".into(),
            Type::I31 => "(ref i31)".into(),
            Type::Opt(t) => self.loose(t),
            Type::Tuple(all) => all.iter().map(|t| self.wasm(t)).collect::<Vec<_>>().join(" "),
            Type::Maybe(_) => t.maybe_wasm().into(),
            Type::F64 | Type::I64 | Type::F32 | Type::V128 => t.kind().into(),
            Type::View(c) if self.wide.contains(&c.id) => "i64".into(),
            _ => "i32".into(),
        }
    }

    pub fn null_of(&mut self, t: Option<&Type>) -> String {
        match t {
            Some(Type::Array(e)) => format!("(ref.null {})", self.array(e)),
            Some(Type::Ref(c)) => format!("(ref.null ${})", c.name),
            Some(Type::Interface(_)) => "(ref.null $VObject)".into(),
            Some(Type::Fn(s)) => format!("(ref.null $clo.{})", self.signature(s)),
            Some(Type::Bare(s)) => format!("(ref.null {})", self.bare_type(s)),
            Some(Type::Extern | Type::Str) => "(ref.null extern)".into(),
            Some(Type::Exn) => "(ref.null exn)".into(),
            Some(Type::Thrown) => "(ref.null any)".into(),
            Some(Type::I31) => "(ref.null i31)".into(),
            Some(Type::Opt(t)) => self.null_of(Some(t)),
            Some(t @ Type::Maybe(_)) => t.maybe_null().into(),
            _ => "(ref.null none)".into(),
        }
    }

    pub fn zero_of(&mut self, t: &Type) -> String {
        if matches!(t, Type::V128) {
            return "(v128.const i64x2 0 0)".into();
        }
        if t.takes_null() { self.null_of(Some(t)) } else { format!("({}.const 0)", self.wasm(t)) }
    }

    /// A type as a message and the name of a generic's copy show it.
    pub fn show(&mut self, t: &Type) -> String {
        match t {
            Type::Ref(c) | Type::Interface(c) | Type::View(c) => c.name.to_string(),
            Type::Fn(s) => format!("fn.{}", self.signature(s)),
            Type::Bare(s) => self.bare_type(s)[1..].to_string(),
            Type::Callee(c) => format!("@{}", c.wat),
            Type::Array(e) => match e.pack {
                _ if e.outer.is_some() => self.array(e)[1..].to_string(),
                Some(p) => format!("{}{}[]", if p.signed { 'i' } else { 'u' }, p.bits),
                None => format!("{}[]", self.show(&e.ty)),
            },
            Type::Maybe(t) => format!("{}|null", t.kind()),
            Type::Opt(t) => format!("{}|null", self.show(t)),
            _ => t.kind().into(),
        }
    }

    /// `(param T) (param U)`: the parameters of a type or an import.
    pub fn params<'t>(&mut self, types: impl IntoIterator<Item = &'t Type>) -> String {
        types.into_iter().map(|t| format!("(param {})", self.wasm(t))).collect::<Vec<_>>().join(" ")
    }

    /// ` (result T)`, or nothing for void.
    pub fn result(&mut self, t: &Type) -> String {
        if matches!(t, Type::Void | Type::Never) { String::new() } else { format!(" (result {})", self.wasm(t)) }
    }
}

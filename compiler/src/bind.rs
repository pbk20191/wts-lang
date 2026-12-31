//! `wtsc bind-rust`: what Rust sees of the classes of a source. The names of the imports are those `link-rust` understands.

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::compiler::{Class, Compiler, Method, Param};
use crate::source::Res;
use crate::types::{ClassId, Type};

const HEAD: &str = "\
// A `Ref<T>` is a number to rustc and LLVM. `wtsc link-rust` makes it the reference it stands for, and every call of an import of
// \"gc\" the instruction it names. A `Ref` may be a local, an argument and a result, nothing more: one that is stored in memory,
// counted with or compared as a number does not build. Any `Ref` may be null; reading a field of null traps.
#![allow(dead_code, improper_ctypes, non_camel_case_types, non_snake_case, clippy::too_many_arguments)]

#[repr(transparent)]
pub struct Ref<T>(u32, core::marker::PhantomData<T>);
impl<T> core::clone::Clone for Ref<T> { fn clone(&self) -> Self { *self } }
impl<T> core::marker::Copy for Ref<T> {}
";

const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "static", "struct", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// The Rust names of one scope.
struct Names(HashSet<String>);

impl Names {
    fn new(taken: &[&str]) -> Self {
        Names(taken.iter().map(|&n| n.into()).collect())
    }

    /// [wanted] as an identifier that nothing in the scope has yet.
    fn take(&mut self, wanted: &str) -> String {
        let mut name = String::new();
        for c in wanted.chars() {
            match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '_' => name.push(c),
                _ if name.ends_with('_') => {} // `Map<i32,Node>` is Map_i32_Node
                _ => name.push('_'),
            }
        }
        if !name.bytes().all(|b| b == b'_') && wanted.ends_with('>') {
            name.truncate(name.trim_end_matches('_').len());
        }
        if matches!(name.as_str(), "" | "_" | "self" | "Self" | "super" | "crate") || name.starts_with(|c: char| c.is_ascii_digit()) {
            name.push('_');
        }
        while self.0.contains(&name) {
            name.push('_');
        }
        self.0.insert(name.clone());
        if KEYWORDS.contains(&name.as_str()) { format!("r#{name}") } else { name }
    }
}

/// `minW` as Rust writes it: `min_w`.
fn snake(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let after_small = i > 0 && !chars[i - 1].is_uppercase() && chars[i - 1] != '_';
        let word_begins = i > 0 && chars[i - 1].is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        if c.is_uppercase() && (after_small || word_begins) {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// A function's parameters and result in Rust.
struct Shape {
    params: Vec<(String, String)>,
    ret: String,
}

impl Shape {
    /// `this: Ref<Node>, x: f64`
    fn declared(&self, this: Option<&str>) -> String {
        let this = this.map(|t| format!("this: {t}"));
        this.into_iter().chain(self.params.iter().map(|(n, t)| format!("{n}: {t}"))).collect::<Vec<_>>().join(", ")
    }

    /// `self, x`
    fn given(&self, this: Option<&str>) -> String {
        this.into_iter().chain(self.params.iter().map(|(n, _)| n.as_str())).collect::<Vec<_>>().join(", ")
    }
}

fn arrow(ret: &str) -> String {
    if ret.is_empty() { String::new() } else { format!(" -> {ret}") }
}

struct Binding<'c, 'a> {
    compiler: &'c Compiler<'a>,
    /// The Rust name of each class.
    classes: Vec<String>,
    /// The names at the top of the file, and in its extern blocks.
    top: Names,
    markers: Vec<String>,
    /// The Rust name of `$interface`, once a method is handed its object as that.
    interface: Option<String>,
    /// Imports of "gc": instructions.
    gc: Vec<String>,
    /// Imports of the module: its constructors and methods.
    functions: Vec<String>,
    impls: String,
}

impl<'a> Binding<'_, 'a> {
    /// `None`: a type that Rust cannot hold (yet): arrays, function values, values of the host.
    fn ty(&self, t: &Type) -> Option<String> {
        Some(match t {
            Type::Void => String::new(),
            Type::Ref(c) => format!("Ref<{}>", self.classes[c.id]),
            Type::I32 | Type::I64 | Type::F32 | Type::F64 | Type::Bool => t.kind().into(),
            Type::View(c) => if self.compiler.types.wide.contains(&c.id) { "i64" } else { "i32" }.into(),
            Type::Opt(t) => return self.ty(t),
            Type::V128 | Type::I31 | Type::Null | Type::Maybe(_) | Type::Never | Type::Thrown | Type::Extern | Type::Exn | Type::Str | Type::Interface(_) | Type::Array(_) | Type::Fn(_) | Type::Bare(_) | Type::Callee(_) | Type::Tuple(_) => return None,
        })
    }

    fn shape(&self, params: &[Param<'a>], ret: &Type) -> Option<Shape> {
        let mut names = Names::new(&["this"]);
        let params = params.iter().map(|p| Some((names.take(&snake(p.name)), self.ty(&p.ty)?))).collect::<Option<_>>()?;
        Some(Shape { params, ret: self.ty(ret)? })
    }

    /// Declares an import of "gc"; its Rust name.
    fn instruction(&mut self, link_name: &str, params: &str, ret: &str) -> String {
        let (op, rest) = link_name.split_once(':').expect("an instruction and what it is of");
        let name = self.top.take(&format!("{rest}_{op}"));
        self.gc.push(format!("    #[link_name = \"{link_name}\"] safe fn {name}({params}){};", arrow(ret)));
        name
    }

    /// The `call_ref` of a slot. Two slots may be of one function type: that of an interface's methods.
    fn slot_call(&mut self, class: &str, m: &Method<'a>, params: &str, ret: &str) -> String {
        let name = self.top.take(&format!("{class}.{}_callref", m.name));
        self.gc.push(format!("    #[link_name = \"callref:{}\"] safe fn {name}({params}){};", self.compiler.slot_type(m), arrow(ret)));
        name
    }

    /// Declares a function of the module; its Rust name.
    fn function(&mut self, link_name: &str, params: &str, ret: &str) -> String {
        let name = self.top.take(link_name);
        self.functions.push(format!("    #[link_name = \"{link_name}\"] safe fn {name}({params}){};", arrow(ret)));
        name
    }

    fn line(&mut self, text: &str) {
        writeln!(self.impls, "    {text}").expect("a String takes all");
    }

    fn not_bound(&mut self, what: &str) {
        self.line(&format!("// not here: {what} (an array, an interface, a function value or a value of the host)"));
    }

    fn class(&mut self, id: ClassId) {
        let compiler = self.compiler;
        let Class { me, base, fields, methods, constructor_owner, .. } = &compiler.classes[id];
        let name = &me.name;
        let me = &format!("Ref<{}>", self.classes[id]);
        let mut names = Names::new(&["null", "is_null", "is", "new", "up"]);
        writeln!(self.impls, "\nimpl {me} {{").expect("a String takes all");

        let null = self.instruction(&format!("null:{name}"), "", me);
        let is_null = self.instruction(&format!("isnull:{name}"), &format!("this: {me}"), "bool");
        let eq = self.instruction(&format!("eq:{name}"), &format!("a: {me}, b: {me}"), "bool");
        self.line(&format!("pub fn null() -> Self {{ {null}() }}"));
        self.line(&format!("pub fn is_null(self) -> bool {{ {is_null}(self) }}"));
        self.line("/// One and the same object.");
        self.line(&format!("pub fn is(self, other: Self) -> bool {{ {eq}(self, other) }}"));

        let params = compiler.constructor_params(*constructor_owner);
        match self.shape(&params, &Type::Void) {
            Some(s) => {
                let new = self.function(&format!("{name}.new"), &s.declared(None), me);
                self.line(&format!("pub fn new({}) -> Self {{ {new}({}) }}", s.declared(None), s.given(None)));
            }
            None => self.not_bound("new"),
        }

        if let Some(base) = *base {
            let (link, to) = (format!("up:{name}.{}", compiler.classes[base].me.name), format!("Ref<{}>", self.classes[base]));
            let up = self.instruction(&link, &format!("this: {me}"), &to);
            self.line(&format!("pub fn up(self) -> {to} {{ {up}(self) }}"));
        }
        for below in compiler.order.iter().copied().filter(|&c| c != id && compiler.is_subclass(c, id)) {
            let (link, to) = (format!("{name}.{}", compiler.classes[below].me.name), format!("Ref<{}>", self.classes[below]));
            let test = self.instruction(&format!("test:{link}"), &format!("this: {me}"), "bool");
            let cast = self.instruction(&format!("cast:{link}"), &format!("this: {me}"), &to);
            let method = names.take(&format!("as_{}", snake(&self.classes[below])));
            self.line(&format!(
                "pub fn {method}(self) -> core::option::Option<{to}> {{ if {test}(self) {{ core::option::Option::Some({cast}(self)) }} else {{ core::option::Option::None }} }}"
            ));
        }

        for f in fields {
            if f.pack.is_some() {
                self.line(&format!("// not here: {} (a field of one or two bytes)", f.name));
                continue;
            }
            let Some(ty) = self.ty(&f.ty) else {
                self.not_bound(f.name);
                continue;
            };
            let place = format!("{name}.{}", f.name);
            let get = self.instruction(&format!("get:{place}"), &format!("this: {me}"), &ty);
            let getter = names.take(&snake(f.name));
            self.line(&format!("pub fn {getter}(self) -> {ty} {{ {get}(self) }}"));
            if f.readonly {
                continue;
            }
            let set = self.instruction(&format!("set:{place}"), &format!("this: {me}, v: {ty}"), "");
            let setter = names.take(&format!("set_{}", snake(f.name)));
            self.line(&format!("pub fn {setter}(self, v: {ty}) {{ {set}(self, v) }}"));
        }
        let mut table = None;
        for m in methods.iter().filter(|m| m.intro == id || !compiler.is_slot(m)) {
            self.method(me, name, m, &mut names, &mut table);
        }
        self.impls.push_str("}\n");
    }

    /// The type of `$interface`, and `self` as one.
    fn as_interface(&mut self, me: &str, class: &str) -> (String, String) {
        let marker = self.interface.clone().unwrap_or_else(|| {
            let marker = self.top.take("AnyInterface");
            self.markers.push(marker.clone());
            marker
        });
        let to = format!("Ref<{marker}>");
        self.interface = Some(marker);
        let up = self.instruction(&format!("up:{class}.VObject"), &format!("this: {me}"), &to);
        (to, format!("{up}(self)"))
    }

    /// One that a subclass overrides goes through the table, as its call in the source does. [table]: the getter of it and its type.
    fn method(&mut self, me: &str, class: &str, m: &Method<'a>, names: &mut Names, table: &mut Option<(String, String)>) {
        let Some(s) = self.shape(&m.params, &m.ret) else {
            self.not_bound(m.name);
            return;
        };
        let mut head = format!("pub fn {}(self", names.take(&snake(m.name)));
        for (n, t) in &s.params {
            write!(head, ", {n}: {t}").expect("a String takes all");
        }
        head = format!("{head}){}", arrow(&s.ret));
        // a method that an interface asks for is handed its object as `$interface`
        let (this, given) = if self.compiler.asked_kind(m).is_some() { self.as_interface(me, class) } else { (me.to_string(), "self".to_string()) };
        if !self.compiler.is_slot(m) {
            let f = self.function(&format!("{class}.{}", m.name), &s.declared(Some(&this)), &s.ret);
            self.line(&format!("{head} {{ {f}({}) }}", s.given(Some(&given))));
            return;
        }
        if table.is_none() {
            let vt = self.top.take(&format!("{class}Vt"));
            self.markers.push(vt.clone());
            let get = self.instruction(&format!("get:{class}.vt"), &format!("this: {me}"), &format!("Ref<{vt}>"));
            *table = Some((get, vt));
        }
        let (get_table, vt) = table.clone().expect("made above");
        let marker = self.top.take(&format!("{class}_{}Fn", m.name));
        self.markers.push(marker.clone());
        let slot = self.instruction(&format!("get:{class}.vt.{}", m.name), &format!("table: Ref<{vt}>"), &format!("Ref<{marker}>"));
        // a parameter `table` or `f` of the method is another scope's: the declaration has its own names
        let mut declared = s.declared(Some(&this));
        write!(declared, ", {}: Ref<{marker}>", Names(s.params.iter().map(|(n, _)| n.clone()).collect()).take("function")).expect("a String takes all");
        let call = self.slot_call(class, m, &declared, &s.ret);
        self.line(&format!("{head} {{ {call}({}, {slot}({get_table}(self))) }}", s.given(Some(&given))));
    }
}

/// The Rust file for the classes of a source that was read. [module]: the name the kernel imports the module by.
pub fn rust(compiler: &Compiler, from: &str, module: &str) -> String {
    let mut top = Names::new(&["Ref"]);
    let classes: Vec<_> = compiler.classes.iter().map(|c| top.take(&c.me.name)).collect();
    let mut b = Binding { compiler, markers: classes.clone(), interface: None, classes, top, gc: Vec::new(), functions: Vec::new(), impls: String::new() };
    for &class in &compiler.order {
        b.class(class);
    }
    let mut out = format!("// Made by `wtsc bind-rust` from {from}. Not to be changed by hand.\n{HEAD}\n");
    for marker in &b.markers {
        writeln!(out, "pub enum {marker} {{}}").expect("a String takes all");
    }
    for (name, imports) in [("gc", &b.gc), (module, &b.functions)] {
        if !imports.is_empty() {
            write!(out, "\n#[link(wasm_import_module = \"{name}\")]\nunsafe extern \"C\" {{\n{}\n}}\n", imports.join("\n")).expect("a String takes all");
        }
    }
    out + &b.impls
}

/// The lines for `link-rust --sig`: the types of the kernel's exports, as the source declares them (`declare function`). [only]: those
/// names, each of which must be declared; without it, all.
pub fn signatures(compiler: &mut Compiler, only: Option<&[&str]>) -> Res<String> {
    let mut out = String::new();
    let declared: Vec<_> = compiler.functions.iter().filter(|f| f.from.is_some()).map(|f| (f.name.clone(), f.params.clone(), f.ret.clone(), f.decl.span)).collect();
    if let Some(missing) = only.and_then(|names| names.iter().find(|&&n| !declared.iter().any(|d| *d.0 == *n))) {
        return Err(format!("{missing}: no `declare function {missing}(…)` in the sources says its types"));
    }
    for (name, params, ret, span) in declared.into_iter().filter(|d| only.is_none_or(|names| names.contains(&&*d.0))) {
        let mut shown = Vec::new();
        for t in params.iter().map(|p| &p.ty).chain([&ret]) {
            if matches!(t, Type::Array(_) | Type::Interface(_) | Type::Fn(_) | Type::Bare(_) | Type::Extern | Type::Exn | Type::Str) {
                return compiler.fail(span, format!("{name}: Rust cannot hold an array, an interface, a function value or a value of the host"));
            }
            shown.push(compiler.types.show(t));
        }
        let ret = shown.pop().expect("the result is the last");
        let ret = if ret == "void" { String::new() } else { format!(" -> {ret}") };
        writeln!(out, "{name}: ({}){ret}", shown.join(", ")).expect("a String takes all");
    }
    Ok(out)
}

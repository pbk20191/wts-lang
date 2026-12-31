//! The module: types, imports, globals, functions, in the order the JavaScript tool writes them.

use std::rc::Rc;

use oxc_ast::ast::Expression;
use oxc_span::Span;

use crate::compiler::{Compiler, Frame, Local, Param};
use crate::fx::HashSet;
use crate::generics::Env;
use crate::source::Res;
use crate::types::{ClassId, ClassRef, Type};

/// What a function is around its body.
#[derive(Default, Clone)]
struct Shape<'a> {
    /// The class of `this`.
    class: Option<ClassRef>,
    /// The type the table hands `this` as, when that is another.
    this_in: Option<Rc<str>>,
    exported: Option<&'a str>,
    /// The constructor of its class.
    constructs: bool,
    /// Parameters that closures take and that change go into cells: not where they are only handed on.
    hands_on: bool,
    /// Its type, when it stands in a table.
    table_type: Option<String>,
    /// A build by modules: the name another module imports it by (units.rs).
    cross: Option<String>,
}

impl<'a> Compiler<'a> {
    pub fn module(&mut self, file_name: &str) -> Res<String> {
        let written: Vec<_> = self.order.iter().copied().filter(|&c| !self.is_unwritten(c)).collect();
        let mut types = self.interface_types();
        self.class_types(&written, &mut types);
        let mut out = Vec::new();
        self.imports(&mut out);
        let after_imports = out.len();
        self.global_variables(&mut out)?;
        let mut in_table = Vec::new();
        // the reading for the check of generics translates their copies alone (compiler.rs, check_unbuilt)
        let checking = crate::compiler::checking_copies();
        for class in self.order.clone() {
            if self.foreign.classes.contains_key(&class) || self.is_unwritten(class) || (checking && !self.check_names.contains(&self.classes[class].me.name)) {
                continue;
            }
            self.env = self.classes[class].env.clone();
            let done = self.class(class, &mut out, &mut in_table);
            self.keep(done);
        }
        self.env = Env::default();
        self.full_globals(&mut out)?;
        // a copy for a function that is given (callee.rs) is found while another is written: it comes after
        let mut next = 0;
        while next < self.functions.len() {
            next += 1;
            if self.shapes.contains(&(next - 1)) {
                continue;
            }
            let f = &self.functions[next - 1];
            let Some(body) = f.decl.body.as_deref() else { continue };
            let when = self.whens.functions.get(&f.name).copied();
            if when.is_some_and(|w| !crate::features::on(w)) || (f.exported.is_none() && self.unwritten.contains(&f.name)) || (checking && !self.check_names.contains(&f.name)) {
                continue;
            }
            let (name, params, ret) = (cat!("$", f.name), f.params.clone(), f.ret.clone());
            // a build by modules: another module's function is imported, a copy of a generic is every module's own
            let (theirs, cross) = if f.generic { (None, None) } else { (self.imported_from(f.decl.span, &f.name), self.export_to_others(f.decl.span, &f.name)) };
            let exported = f.exported.filter(|_| self.exports_to_page(f.decl.span));
            self.importing = theirs.map(|(m, k)| (m, k, false));
            let (shape, at) = (Shape { exported, class: f.this.clone(), cross, ..Shape::default() }, f.decl.span);
            self.env = f.env.clone();
            self.guards.extend(when.into_iter().flat_map(|w| w.split('&')));
            self.note_hints(&name, at);
            out.extend(self.unit(at, |c| c.function(&name, &params, &ret, shape.clone(), |c| c.function_body(body))));
            self.guards.clear();
        }
        self.env = Env::default();
        self.all_told()?;
        // a build by modules: what is imported from the other modules stands before what is defined (units.rs)
        if self.units.is_some() {
            let (theirs, ours): (Vec<String>, Vec<String>) = out.split_off(after_imports).into_iter().partition(|l| l.starts_with("(import \"wts:") || (l.starts_with("(func $") && l.contains(" (import \"wts:")));
            out.extend(theirs);
            out.extend(ours);
            self.without_unused_imports(&mut out);
        }
        self.module_lines(&mut out)?;
        // a function that is handed on as a value has its type by name: a reference to it is of that type
        if !self.function_types.is_empty() {
            for text in out.iter_mut().filter(|t| t.starts_with("(func $")) {
                let name = text[7..].split([' ', '\n']).next().unwrap_or_default();
                if let Some((ty, outer)) = self.function_types.get(name) {
                    *text = crate::foreign::typed_function(text, ty, outer.as_deref());
                }
            }
        }
        out.append(&mut self.closures);
        out.extend(self.unit_interface_finds());
        in_table.append(&mut self.closure_names);
        if self.throws && self.units.is_some() {
            // one tag for all the modules, or a throw of one is not caught by another
            out.insert(after_imports, cat!("(import \"", crate::units::RUNTIME, "\" \"", crate::units::THROWN, "\" (tag $thrown (param anyref)))"));
        } else if self.throws {
            out.push("(tag $thrown (param anyref))".into());
        }
        if self.looks && self.units.is_some() {
            out.insert(after_imports, cat!("(import \"", crate::units::RUNTIME, "\" \"wts.index\" (global $wts.index (mut i32)))"));
            out.insert(after_imports, cat!("(import \"", crate::units::RUNTIME, "\" \"wts.count\" (global $wts.count (mut i32)))"));
        } else if self.looks {
            // what the index was, and how many rows there are, when a check of --debug-checks stops the module
            out.push("(global $wts.index (export \"wts.index\") (mut i32) (i32.const 0))".into());
            out.push("(global $wts.count (export \"wts.count\") (mut i32) (i32.const 0))".into());
        }
        let mut seen = HashSet::default();
        in_table.retain(|name| seen.insert(name.clone()));
        if !in_table.is_empty() {
            out.push(cat!("(elem declare func ", in_table.join(" "), ")"));
        }
        out.extend(self.i32_text());
        out.extend(self.text_same().map(String::from));
        out.extend(self.segment_lines(oxc_span::Span::default())?);
        let strings = self.string_imports();
        if !strings.is_empty() {
            let at = self.strings.at.unwrap_or_default();
            self.needs_feature(&["jsString", "jsStringImports"], "a string of JavaScript (a text, or what is done with one)", at)?;
        }
        // nothing after this refuses: of a reading that is thrown away, what is wrong is known (compiler.rs, check_unbuilt)
        if crate::compiler::thrown_away() {
            return Ok(String::new());
        }
        out.splice(after_imports..after_imports, strings);
        let mut alone = Vec::new();
        self.numbered_types(&mut types, &mut alone);
        types.append(&mut self.closure_types);
        crate::interfaces::answered(&mut out, &self.asked_sites);
        // a local that is never null, where Wasm does not see that it is set before it is read (locals.rs)
        let (functions, tests) = crate::locals::settle(&out.join("\n"));
        let functions = self.with_hints(functions);
        if crate::setting::environment("WTSC_NULL_COUNTS").is_some() {
            // what is left of null where the source says never null: the fields that a struct is made without, and the reads
            // of locals that Wasm does not see set
            let fields = || self.classes.iter().filter(|c| c.view.is_none()).flat_map(|c| c.fields.iter()).filter(|f| f.ty.is_strict());
            let empty: Vec<_> = self.classes.iter().filter(|c| c.fields.iter().any(|f| self.starts_empty(f))).map(|c| c.me.name.to_string()).collect();
            eprintln!("never-null fields: {}, made empty: {} in {} classes; reads of locals tested: {tests}", fields().count(), fields().filter(|f| self.starts_empty(f)).count(), empty.len());
            eprintln!("classes: {}", empty.join(" "));
        }
        let section = self.type_section(&alone, &types);
        Ok(cat!(";; Made by wtsc from ", file_name, ". Not to be changed by hand.\n(module\n", self.foreign.types(), section, functions, "\n)\n"))
    }

    pub fn class_types(&mut self, classes: &[ClassId], out: &mut Vec<String>) {
        for class in classes.iter().copied().filter(|&c| self.classes[c].view.is_none() && !self.foreign.classes.contains_key(&c)) {
            let c = &self.classes[class];
            let name = &c.me.name;
            let base = c.base.map(|b| &self.classes[b]);
            let root = if c.is_reached { "$VObject " } else { "" };
            if c.table == class && !c.plain {
                let base = base.map_or_else(|| if c.is_reached { "$VObject.vt ".into() } else { String::new() }, |b| cat!("$", self.classes[b.table].me.name, ".vt "));
                let mut slots: Vec<_> = if c.is_reached { vec![crate::interfaces::IT.to_string()] } else { Vec::new() };
                slots.extend(c.slots.iter().map(|s| cat!("(field $", s, " (ref $", self.slot_type(self.method(class, s).expect("a slot has a method")), "))")));
                out.push(cat!("  (type $", name, ".vt (sub ", base, "(struct ", slots.join(" "), ")))"));
            }
            let open = if self.is_open(class) { "" } else { "final " };
            let base = base.map_or_else(|| root.to_string(), |b| cat!("$", b.me.name, " "));
            let table = &self.classes[c.table].me.name;
            // the fields of a class of another module that it extends: as they are written there
            let theirs = self.foreign_fields(class).unwrap_or_default();
            let fields: Vec<_> = c
                .all_fields
                .iter()
                .skip(theirs.len())
                .map(|f| {
                    let loose = f.ty.is_strict() && !f.readonly && f.init.is_none() && !f.strict;
                    let ty = match f.pack {
                        Some(pack) => format!("i{}", pack.bits),
                        None if loose => self.types.loose(&f.ty),
                        None => self.types.wasm(&f.ty),
                    };
                    if f.readonly { cat!("(field $", f.name, " ", ty, ")") } else { cat!("(field $", f.name, " (mut ", ty, "))") }
                })
                .collect();
            let vt = if c.plain { String::new() } else { cat!("(field $vt (ref $", table, ".vt)) ") };
            let fields: Vec<_> = theirs.into_iter().chain(fields).collect();
            out.push(cat!("  (type $", name, " (sub ", open, base, "(struct ", vt, fields.join(" "), ")))"));
            out.extend(self.mark(class));
        }
    }

    fn imports(&mut self, out: &mut Vec<String>) {
        for m in &self.memories {
            // one of our own is written in module.rs
            if m.from.module == crate::module::OWN {
                continue;
            }
            // what is declared is at least what the memory that comes has. V8 takes no more than 16 GiB of a memory64
            let most = if m.wide { 262_144 } else { crate::outside::MOST[0] };
            let limits = cat!(if m.wide { "i64 " } else { "" }, "0", if m.shared { format!(" {most} shared") } else { String::new() });
            out.push(cat!("(import \"", m.from.module, "\" \"", m.from.name, "\" (memory $", m.name(), " ", limits, "))"));
        }
        for f in &self.functions {
            let Some(from) = &f.from else { continue };
            if self.whens.functions.get(&f.name).is_some_and(|w| !crate::features::on(w)) {
                continue;
            }
            let params = self.types.params(f.params.iter().map(|p| &p.ty));
            let result = self.types.result(&f.ret);
            // of a module with a binary: by its type there, the same type
            let ty = self.foreign_import(&f.name).unwrap_or_else(|| cat!(params, result));
            let hints = self.hints(f.decl.span);
            // Binaryen reads what stands before a function, and not what stands before it inside an import
            out.push(match hints.as_str() {
                "" => cat!("(import \"", from.module, "\" \"", from.name, "\" (func $", f.name, " ", ty, "))"),
                _ => cat!(hints, "(func $", f.name, " (import \"", from.module, "\" \"", from.name, "\") ", ty, ")"),
            });
        }
        for g in &self.globals {
            if let Some(from) = self.foreign.globals.get(&g.name) {
                out.push(cat!("(import \"", from.module, "\" \"", from.name, "\" (global $", g.name, " ", from.wasm, "))"));
            }
        }
    }

    /// Each variable at the top: what is wrong with one is kept, and the next is written.
    fn global_variables(&mut self, out: &mut Vec<String>) -> Res<()> {
        for g in self.globals.clone() {
            if let Some(line) = self.global_of_another_module(&g) {
                out.push(line);
                continue;
            }
            // an object of constants comes after the tables of methods (top.rs)
            if self.foreign.globals.contains_key(&g.name) || self.starts_full(&g) {
                continue;
            }
            let missing = self.missing.len();
            let done = self.global_variable(&g, out);
            if done.is_err() && self.missing.len() > missing {
                // a copy of a class that was missing: the files are read again with it (compiler.rs, with_loaded), and in the same order
                return done;
            }
            self.keep(done);
        }
        Ok(())
    }

    /// A build by modules: the import of a variable of another module's file, with its type and mutability as that module writes
    /// it (units.rs). None: this module's, or one that each module imports itself.
    fn global_of_another_module(&mut self, g: &crate::compiler::Global<'a>) -> Option<String> {
        if self.foreign.globals.contains_key(&g.name) || self.module.imported.contains_key(&g.name) {
            return None;
        }
        let (module, key) = self.imported_from(g.span, &g.name)?;
        let full = self.starts_full(g);
        let segment = g.constant
            && !full
            && matches!((&g.ty, g.init.map(crate::syntax::strip)), (Type::Array(e), Some(Expression::ArrayExpression(_))) if crate::segments::width(e).is_some());
        let ty = if full { self.types.wasm(&g.ty) } else { self.types.loose(&g.ty) };
        if full {
            self.full.insert(g.name.clone());
        }
        let ty = if g.constant && !segment { ty } else { cat!("(mut ", ty, ")") };
        Some(cat!("(import \"", module, "\" \"", key, "\" (global $", g.name, " ", ty, "))"))
    }

    fn global_variable(&mut self, g: &crate::compiler::Global<'a>, out: &mut Vec<String>) -> Res<()> {
        let export = self.export_to_others(g.span, &g.name).map_or(String::new(), |k| cat!(" (export \"", k, "\")"));
        if let Some(line) = self.module_global_line(g)? {
            let line = if export.is_empty() || line.is_empty() { line } else { line.replacen(&cat!("(global $", g.name, " "), &cat!("(global $", g.name, export, " "), 1) };
            out.extend(Some(line).filter(|l| !l.is_empty()));
            return Ok(());
        }
        // an array of numbers written out: a data segment, made an array once when the module starts (segments.rs)
        if g.constant && self.global_of_segment(&g.name, &g.ty, g.init)? {
            let (ty, zero) = (self.types.loose(&g.ty), self.types.zero_of(&g.ty));
            out.push(cat!("(global $", g.name, export, " (mut ", ty, ") ", zero, ")"));
            return Ok(());
        }
        let start = match (g.init, g.ty.is_reference()) {
            (Some(Expression::StringLiteral(s)), true) => {
                let v = self.literal_text(s.value.as_str(), s.span)?;
                self.check_fits(g.span, &g.ty, &v.ty)?;
                v.code
            }
            (None | Some(Expression::NullLiteral(_)), true) => self.types.zero_of(&g.ty),
            // i31(7): ref.i31 of a constant is a constant
            (Some(Expression::CallExpression(c)), _) if matches!(&g.ty, Type::I31) || matches!(&g.ty, Type::Opt(t) if matches!(**t, Type::I31)) => {
                let named = matches!(&c.callee, Expression::Identifier(i) if i.name == "i31" && self.unique("i31", i.span).is_none());
                let [Some(of)] = [c.arguments.first().and_then(|a| a.as_expression())] else { return self.fail(g.span, "i31(x): one number") };
                if !named || c.arguments.len() != 1 {
                    return self.fail(g.span, "an i31 at the top starts as i31(a constant number), or null");
                }
                let n = self.constant(of, Some(&Type::I32))?.value();
                self.check_fits(g.span, &Type::I32, &n.ty)?;
                cat!("(ref.i31 ", n.code, ")")
            }
            (None | Some(Expression::NullLiteral(_)), false) if g.ty.is_maybe() => self.types.zero_of(&g.ty),
            (None, false) if matches!(g.ty, Type::View(_)) => self.types.zero_of(&g.ty),
            (init, false) if matches!(g.ty, Type::V128) => self.simd_global(init, g.span)?,
            (Some(init), false) => {
                let v = self.constant(init, Some(g.ty.number_in()))?.value();
                self.check_fits(g.span, &g.ty, &v.ty)?;
                crate::maybe::coerced(v, &g.ty).code
            }
            _ => return self.fail(g.span, "a variable at the top starts as a constant: a number, a text, null, or new C(..) and [..] of constants"),
        };
        let ty = self.types.loose(&g.ty);
        out.push(if g.constant { cat!("(global $", g.name, export, " ", ty, " ", start, ")") } else { cat!("(global $", g.name, export, " (mut ", ty, ") ", start, ")") });
        Ok(())
    }

    fn class(&mut self, class: ClassId, out: &mut Vec<String>, in_table: &mut Vec<String>) -> Res<()> {
        let me = self.classes[class].me.clone();
        if self.classes[class].view.is_some() {
            return self.view_methods(class, out);
        }
        let c = &self.classes[class];
        let slots: Vec<_> = c.slots.iter().filter_map(|s| self.method(class, s)).map(|m| m.wat_name()).collect();
        let table = &self.classes[c.table].me.name;
        let asked = if c.is_reached { self.interface_entries(class) } else { Vec::new() };
        // of the interfaces' methods: a struct of their own where the class implements one
        let theirs: Vec<_> = asked.iter().map(|a| a.as_ref().map_or_else(|n| format!("(ref.null $method.{n}.t)"), |f| cat!("(ref.func ", f, ")"))).collect();
        let of_interfaces = if self.units.is_some() {
            self.unit_interface_tables(class)
        } else if asked.iter().any(Result::is_ok) {
            cat!("(struct.new $VObject.it ", theirs.join(" "), ")")
        } else {
            "(ref.null none)".to_string()
        };
        let entries: Vec<_> = c.is_reached.then_some(of_interfaces).into_iter().chain(slots.iter().map(|s| cat!("(ref.func ", s, ")"))).collect();
        if !c.decl.r#abstract {
            in_table.extend(asked.into_iter().flatten());
        }
        // no object is made of an abstract class: it has no table of its own, only the type of one
        let slots = if c.decl.r#abstract { Vec::new() } else { slots };
        // a build by modules: a class of another module's file is that module's, with its table and its functions (units.rs);
        // a copy of a generic is every module's own
        let generic = !c.env.is_empty();
        let theirs = |this: &Self, name: &str| if generic { None } else { this.imported_from(this.classes[class].decl.span, name) };
        let cross = |this: &Self, name: &str| if generic { None } else { this.export_to_others(this.classes[class].decl.span, name) };
        if !c.plain && !c.decl.r#abstract {
            let vtable = cat!(me.name, ".vtable");
            out.push(match theirs(self, &vtable) {
                Some((module, key)) => cat!("(import \"", module, "\" \"", key, "\" (global $", vtable, " (ref $", table, ".vt)))"),
                None => {
                    let export = cross(self, &vtable).map_or(String::new(), |k| cat!(" (export \"", k, "\")"));
                    cat!("(global $", vtable, export, " (ref $", table, ".vt) (struct.new $", table, ".vt ", entries.join(" "), "))")
                }
            });
        }
        in_table.extend(slots);

        for m in c.methods.clone() {
            let Some(body) = m.decl.value.body.as_deref() else { continue };
            let intro = self.classes[m.intro].me.name.clone();
            let asked = self.asked_kind(&m).is_some();
            let slot = self.is_slot(&m);
            let whole = m.wat_name();
            self.importing = theirs(self, &whole).map(|(module, key)| (module, key, false));
            let shape = Shape {
                class: Some(me.clone()),
                table_type: (slot || asked).then(|| cat!("$", self.slot_type(&m))),
                this_in: if asked { Some("VObject".into()) } else { (slot && m.intro != class).then_some(intro) },
                cross: cross(self, &whole),
                ..Shape::default()
            };
            self.guards.extend(self.whens.methods.get(&(class, m.name.to_string())).copied().into_iter().flat_map(|w| w.split('&')));
            self.env = self.classes[class].env.clone();
            self.note_hints(&m.wat_name(), m.decl.span);
            out.extend(self.unit(m.decl.span, |c| c.function(&m.wat_name(), &m.params, &m.ret, shape.clone(), |c| c.function_body(body))));
            self.guards.clear();
        }
        let at = self.classes[class].constructor.as_ref().map_or(Span::default(), |c| c.decl.span);
        self.unit(at, |c| c.constructor(&me, out));
        Ok(())
    }

    /// A view has its methods only: functions that take the address.
    fn view_methods(&mut self, class: ClassId, out: &mut Vec<String>) -> Res<()> {
        for m in self.classes[class].methods.clone() {
            let Some(body) = m.decl.value.body.as_deref() else { continue };
            let decl = self.classes[class].decl.span;
            let generic = !self.classes[class].env.is_empty();
            let name = m.wat_name();
            self.importing = if generic { None } else { self.imported_from(decl, &name).map(|(module, key)| (module, key, false)) };
            let cross = if generic { None } else { self.export_to_others(decl, &name) };
            let shape = Shape { class: Some(m.class.clone()), cross, ..Shape::default() };
            self.note_hints(&name, m.decl.span);
            let (missing, errors) = (self.missing.len(), self.errors.len());
            out.extend(self.unit(m.decl.span, |c| c.function(&name, &m.params, &m.ret, shape.clone(), |c| c.function_body(body))));
            if self.missing.len() > missing && self.errors.len() > errors {
                // a copy of a class that was missing: the files are read again with it (compiler.rs, with_loaded), and in the same order
                break;
            }
        }
        Ok(())
    }

    /// `$C.new`.
    pub fn maker(&mut self, me: &ClassRef, params: &[Param<'a>], body: impl FnOnce(&mut Self) -> Res<String>) -> Res<String> {
        let name = cat!("$", me.name, ".new");
        let cross = self.unit_member(me, &name);
        self.function(&name, params, &Type::Ref(me.clone()), Shape { hands_on: true, cross, ..Shape::default() }, body)
    }

    /// `$C.constructor`.
    pub fn whole_constructor(&mut self, me: &ClassRef, params: &[Param<'a>], body: impl FnOnce(&mut Self) -> Res<String>) -> Res<String> {
        let name = cat!("$", me.name, ".constructor");
        let cross = self.unit_member(me, &name);
        self.function(&name, params, &Type::Void, Shape { class: Some(me.clone()), constructs: true, cross, ..Shape::default() }, body)
    }

    fn function(&mut self, name: &str, params: &[Param<'a>], ret: &Type, shape: Shape<'a>, body: impl FnOnce(&mut Self) -> Res<String>) -> Res<String> {
        if self.frames.is_empty() {
            self.poisoned.clear();
        }
        let mut frame = Frame::new(&["this", "this.in"], shape.class.as_ref().map(|c| c.id), Some(ret.clone()));
        let mut head = Vec::new();
        if let Some(class) = &shape.class {
            let ty = if self.classes[class.id].view.is_some() { Type::View(class.clone()) } else { Type::Ref(class.clone()) };
            let wasm = self.types.wasm(&ty);
            frame.scopes[0].insert("this", Local { wat: "this".into(), ty, constant: true, fixed: true, cell: false });
            head.push(match &shape.this_in {
                Some(handed) => cat!("(param $this.in (ref $", handed, "))"),
                None => cat!("(param $this ", wasm, ")"),
            });
        }
        frame.constructs = frame.class.filter(|_| shape.constructs);
        let mut wats = Vec::new();
        let start = self.open_params(&mut frame, params, !shape.hands_on, &mut wats);
        head.append(&mut wats);
        self.finish_function(name, frame, head, start, ret, shape, body)
    }

    /// `$C.constructor` of one that was cut: it takes the parameters and the variables of the first part as they are kept.
    pub fn rest_of_constructor(&mut self, me: &ClassRef, given: Vec<(&'a str, Local)>, body: impl FnOnce(&mut Self) -> Res<String>) -> Res<String> {
        let mut frame = Frame::new(&["this"], Some(me.id), Some(Type::Void));
        frame.constructs = Some(me.id);
        frame.scopes[0].insert("this", Local { wat: "this".into(), ty: Type::Ref(me.clone()), constant: true, fixed: true, cell: false });
        let mut head = vec![cat!("(param $this (ref $", me.name, "))")];
        for (name, local) in given {
            let local = Local { wat: frame.unique(name), ..local };
            head.push(cat!("(param $", local.wat, " ", self.local_type(&local), ")"));
            frame.scopes[0].insert(name, local);
        }
        let name = cat!("$", me.name, ".constructor");
        let cross = self.unit_member(me, &name);
        self.finish_function(&name, frame, head, String::new(), &Type::Void, Shape { cross, ..Shape::default() }, body)
    }

    /// The parameters as variables of the function; the code that puts those into cells that are kept in one.
    pub fn open_params(&mut self, frame: &mut Frame<'a>, params: &[Param<'a>], cells: bool, heads: &mut Vec<String>) -> String {
        let mut start = Vec::new();
        for p in params {
            if let Type::Callee(callee) = &p.ty {
                // no value: what the function takes from around it, as it was handed to this copy
                let held: Vec<String> = callee.captures.iter().map(|_| frame.unique(p.name)).collect();
                heads.extend(held.iter().zip(&callee.captures).map(|(name, wasm)| cat!("(param $", name, " ", wasm, ")")));
                frame.callees.insert(p.name, (callee.clone(), held));
                continue;
            }
            let given = Local { wat: frame.unique(p.name), ty: p.ty.clone(), constant: false, fixed: !self.cells.is_assigned(p.at.start), cell: false };
            heads.push(cat!("(param $", given.wat, " ", self.types.wasm(&p.ty), ")"));
            let kept = if cells && self.cells.has(p.at.start) {
                let cell = Local { wat: frame.unique(p.name), cell: true, ..given.clone() };
                frame.locals.push(cat!("(local $", cell.wat, " ", self.local_type(&cell), ")"));
                let value = self.read_local(&given);
                start.push(self.start_local(&cell, Some(&value)));
                cell
            } else {
                given
            };
            frame.scopes[0].insert(p.name, kept);
        }
        start.join(" ")
    }

    #[expect(clippy::too_many_arguments, reason = "the parts of one function")]
    fn finish_function(
        &mut self,
        name: &str,
        mut frame: Frame<'a>,
        head: Vec<String>,
        start: String,
        ret: &Type,
        shape: Shape<'a>,
        body: impl FnOnce(&mut Self) -> Res<String>,
    ) -> Res<String> {
        frame.me = name.to_string();
        let importing = self.importing.take();
        self.frames.push(frame);
        // another module's (units.rs): its body is read only where what it leaves behind is needed (a constructor that is cut)
        let code = match &importing {
            Some((_, _, false)) => String::new(),
            _ => body(self)?,
        };
        let mut locals = self.frames.pop().expect("the function's own frame").locals;
        if let Some((module, key, _)) = importing {
            let table_type = shape.table_type.map_or(String::new(), |t| cat!(" (type ", t, ")"));
            return Ok(cat!("(func ", name, " (import \"", module, "\" \"", key, "\")", table_type, " ", head.join(" "), self.types.result(ret), ")"));
        }
        let mut cast = String::new();
        if let (Some(_), Some(class)) = (&shape.this_in, &shape.class) {
            cast = cat!("(local.set $this (ref.cast (ref $", class.name, ") (local.get $this.in)))");
            locals.insert(0, cat!("(local $this (ref $", class.name, "))"));
        }
        let whole = self.export_all && self.units.is_none();
        let mut export = shape.exported.or(whole.then_some(&name[1..])).map_or(String::new(), |e| cat!(" (export \"", e, "\")"));
        // --export-all in a build by modules: the name that the program gives it is chosen when the modules are together (units.rs)
        if self.export_all && self.units.is_some() && shape.exported.is_none() {
            export += &format!(" (export \"{}\")", crate::units::export_all_key(shape.cross.as_deref(), &name[1..]));
        }
        if let Some(cross) = &shape.cross {
            export += &cat!(" (export \"", cross, "\")");
        }
        let table_type = shape.table_type.map_or(String::new(), |t| cat!(" (type ", t, ")"));
        Ok(format!(
            "(func {name}{export}{table_type} {}{}\n  {}\n  {cast}{start}\n{code}\n  {})",
            head.join(" "),
            self.types.result(ret),
            locals.join(" "),
            if ret.is_void() { "" } else { "(unreachable)" },
        ))
    }

    /// The array types, the cells and the function values' types. Writing one may name another, which then comes after.
    /// [alone]: those that the string builtins know, which stand in no group.
    pub fn numbered_types(&mut self, out: &mut Vec<String>, alone: &mut Vec<String>) {
        out.extend(self.types.methods.iter().enumerate().map(|(n, m)| format!("  (type $method.{n}.t (func (param (ref $VObject)) {m}))")));
        let (mut signatures, mut arrays, mut cells) = (0, 0, 0);
        let mut functions = Vec::new();
        loop {
            if let Some(elem) = self.types.arrays.get(arrays).cloned() {
                let storage = self.types.storage(&elem);
                if storage == "i16" {
                    alone.push(format!("(type $arr.{arrays} (array (mut i16)))\n"));
                } else if crate::module::stands_alone(&storage) {
                    alone.push(format!("(type $arr.{arrays} (array (mut {storage})))\n"));
                } else {
                    out.push(format!("  (type $arr.{arrays} (array (mut {storage})))"));
                }
                arrays += 1;
            } else if let Some(t) = self.types.cells.get(cells).cloned() {
                out.push(format!("  (type $cell.{cells} (struct (field $v (mut {}))))", self.types.loose(&t)));
                cells += 1;
            } else if let Some(s) = self.types.signatures.get(signatures).cloned() {
                let n = signatures;
                let params = self.types.params(&s.params);
                let result = self.types.result(&s.ret);
                functions.push((n, params, result));
                signatures += 1;
            } else {
                break;
            }
        }
        // a signature has the types of what it is used as: a closure (the function takes the object first), a bare reference
        for (n, params, result) in functions {
            if self.types.closed.contains(&n) {
                out.push(format!("  (type $fn.{n}.t (func (param (ref null $clo.{n})) {params}{result}))"));
                out.push(format!("  (type $clo.{n} (sub (struct (field $f (ref $fn.{n}.t)))))"));
            }
            if self.types.bare.contains(&n) && crate::module::stands_alone(&cat!(params, result)) {
                alone.push(format!("(type $bare.{n} (func {params}{result}))\n"));
            } else if self.types.bare.contains(&n) {
                out.push(format!("  (type $bare.{n} (func {params}{result}))"));
            }
        }
    }
}

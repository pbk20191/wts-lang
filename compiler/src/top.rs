//! An object at the top of a file: `const G: P = new P(3);` is `(global $G (ref $P) (struct.new $P (i32.const 3)))`, a constant
//! expression of Wasm, which the engine makes when the module is made. There is no start function and no first use that makes it.
//!
//! Only constants go into one: numbers, texts, null, further objects and arrays, and a `const` object written before it. So the
//! constructor is read here and not called: it sets fields to its parameters and to constants (`this.x = x`, `super(x)`), and does
//! nothing else. For more, a variable of `P | null` is set by a function that runs at the start (`function boot(): Start`).

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Global};
use crate::construct::{field_set, super_call};
use crate::fx::HashMap;
use crate::source::Res;
use crate::syntax::strip;
use crate::types::{ClassId, Type};

type Given<'a> = HashMap<&'a str, (String, Type)>;

impl<'a> Compiler<'a> {
    /// Whether the variable holds an object from the start: `(ref $T)` where its type is never null, and read without a test.
    pub fn starts_full(&self, g: &Global<'a>) -> bool {
        match g.init.map(strip) {
            Some(Expression::NewExpression(_)) => g.ty.is_reference(),
            // a const of numbers is a data segment (segments.rs)
            Some(Expression::ArrayExpression(_)) => matches!(g.ty.sure(), Type::Array(e) if !(g.constant && !g.ty.is_opt() && crate::segments::width(e).is_some())),
            _ => false,
        }
    }

    pub fn read_global(&self, g: &Global<'a>) -> String {
        let code = format!("(global.get ${})", g.name);
        if self.starts_full(g) { code } else { Self::checked(code, &g.ty) }
    }

    /// The lines of such variables. They come after the tables of methods, which they name.
    /// What is wrong with one is kept, and the next is written; one that is refused is taken as written, so that what names it is
    /// not refused for that again.
    pub fn full_globals(&mut self, out: &mut Vec<String>) -> Res<()> {
        let mut refused = false;
        for g in self.globals.clone() {
            if !self.starts_full(&g) || self.foreign.globals.contains_key(&g.name) || self.imported_from(g.span, &g.name).is_some() {
                continue;
            }
            let (init, missing) = (g.init.expect("starts full"), self.missing.len());
            let export = self.export_to_others(g.span, &g.name).map_or(String::new(), |k| format!(" (export \"{k}\")"));
            let line = self.at_the_top(init, &g.ty, &HashMap::default()).map(|v| {
                let ty = self.types.wasm(&g.ty);
                if g.constant { format!("(global ${}{export} {ty} {})", g.name, v.0) } else { format!("(global ${}{export} (mut {ty}) {})", g.name, v.0) }
            });
            if line.is_err() && self.missing.len() > missing {
                // a copy of a class that was missing: the files are read again with it (compiler.rs, with_loaded), and in the same order
                return line.map(|_| ());
            }
            let told = self.errors.len();
            out.extend(self.keep(line));
            // the first of these that is refused is told before what the classes said (after what was read off the text before them):
            // so the build has always told it
            if self.errors.len() > told && !std::mem::replace(&mut refused, true) {
                let first = self.errors.pop().expect("one was told");
                self.errors.insert(self.early.len().min(self.errors.len()), first);
            }
            self.full.insert(g.name.clone());
        }
        Ok(())
    }

    fn no_constant<T>(&self, at: Span, why: &str) -> Res<T> {
        self.fail(at, format!("an object at the top is made of constants: {why}. For more, start it as null and set it in a function boot(): Start"))
    }

    fn at_the_top(&mut self, e: &'a Expression<'a>, want: &Type, given: &Given<'a>) -> Res<(String, Type)> {
        let (code, ty) = match strip(e) {
            Expression::Identifier(i) if given.contains_key(i.name.as_str()) => given[i.name.as_str()].clone(),
            Expression::Identifier(i) if want.is_reference() => {
                let g = self.global(i.name.as_str(), i.span).map(|g| self.globals[g].clone());
                match g {
                    Some(g) if g.constant && self.full.contains(&g.name) => (format!("(global.get ${})", g.name), g.ty),
                    _ => return self.no_constant(i.span, &format!("{} is no const object written before this", i.name)),
                }
            }
            Expression::NullLiteral(_) if want.accepts_null() => (self.types.zero_of(want), want.clone()),
            Expression::StringLiteral(s) => {
                let v = self.literal_text(s.value.as_str(), s.span)?;
                (v.code, v.ty)
            }
            Expression::NewExpression(n) if self.src.text_of(n.callee.span()) == "Array" => {
                let (Some([of]), [length]) = (n.type_arguments.as_ref().map(|t| t.params.as_slice()), n.arguments.as_slice()) else {
                    return self.fail(n.span, "an array is made as new Array<T>(n): n places, each zero or null");
                };
                let ty = self.array_type(of)?;
                let Type::Array(elem) = &ty else { unreachable!("array_type gives one") };
                let length = self.argument(length)?;
                let (count, count_ty) = self.at_the_top(length, &Type::I32, given)?;
                self.check_fits(length.span(), &Type::I32, &count_ty)?;
                (format!("(array.new_default {} {count})", self.types.array(elem)), ty)
            }
            Expression::ArrayExpression(a) => {
                let Type::Array(elem) = want.sure().clone() else { return self.no_constant(a.span, "an array stands where none is needed") };
                let mut items = String::new();
                for item in &a.elements {
                    let Some(item) = item.as_expression() else { return self.fail(item.span(), "each place of an array is written out") };
                    items = format!("{items} {}", self.at_the_top(item, &elem.ty, given)?.0);
                }
                (format!("(array.new_fixed {} {}{items})", self.types.array(&elem), a.elements.len()), Type::Array(elem))
            }
            Expression::NewExpression(n) => self.object_at_the_top(n, want, given)?,
            _ => match self.constant(e, Some(want.number_in())) {
                Ok(n) => {
                    let v = n.value();
                    let v = if self.fits(want, &v.ty) { crate::maybe::coerced(v, want) } else { v };
                    (v.code, v.ty)
                }
                Err(_) => return self.no_constant(e.span(), &format!("{} is none", self.src.text_of(e.span()))),
            },
        };
        self.check_fits(e.span(), want, &ty)?;
        Ok((code, ty))
    }

    fn object_at_the_top(&mut self, n: &'a NewExpression<'a>, want: &Type, given: &Given<'a>) -> Res<(String, Type)> {
        let name = self.src.text_of(n.callee.span());
        let types = n.type_arguments.as_deref();
        let found = if self.template(name, n.span).is_some() && types.is_none() {
            // what is given is looked at as in a function, for its type alone
            self.frames.push(crate::compiler::Frame::new(&[], None, None));
            let class = self.inferred_class(n, name, Some(want));
            self.frames.pop();
            Some(class?.id)
        } else {
            self.class_named(name, types, n.span)?
        };
        let Some(class) = found else { return self.fail(n.span, "new is for a class of this file") };
        if self.classes[class].view.is_some() || self.foreign.classes.contains_key(&class) || self.foreign_base(class).is_some() {
            return self.no_constant(n.span, &format!("{name} is a view, or of another module"));
        }
        let mut values = HashMap::default();
        let args = n.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        self.constructed(class, n.span, &args, given, &mut values)?;
        let me = self.classes[class].me.clone();
        let mut code = format!("(struct.new ${}", me.name);
        if !self.classes[class].plain {
            code += &format!(" (global.get ${}.vtable)", me.name);
        }
        for f in self.classes[class].all_fields.clone() {
            let value = match (values.remove(f.name), f.init) {
                (Some(value), _) => value,
                (None, Some(init)) => {
                    let env = std::mem::replace(&mut self.env, self.classes[f.owner].env.clone());
                    let value = self.at_the_top(init, &f.ty, &HashMap::default());
                    self.env = env;
                    value?.0
                }
                (None, None) => self.types.zero_of(&f.ty),
            };
            code = format!("{code} {value}");
        }
        Ok((code + ")", Type::Ref(me)))
    }

    /// What the constructor that [class] has (its own, or that of a base) sets the fields to.
    fn constructed(&mut self, class: ClassId, at: Span, args: &[&'a Expression<'a>], given: &Given<'a>, values: &mut HashMap<&'a str, String>) -> Res<()> {
        let params = self.constructor_params(self.classes[class].constructor_owner);
        if args.len() > params.len() {
            return self.fail(at, format!("{} arguments are needed", params.len()));
        }
        let mut mine = Given::default();
        for (i, p) in params.iter().enumerate() {
            let v = match (args.get(i), p.default) {
                (Some(arg), _) => self.at_the_top(arg, &p.ty, given)?,
                (None, Some(default)) => self.at_the_top(default, &p.ty, &HashMap::default())?,
                (None, None) => return self.fail(at, format!("{} arguments are needed", params.len())),
            };
            mine.insert(p.name, (v.0, p.ty.clone()));
        }
        let Some(owner) = self.classes[class].constructor_owner else { return Ok(()) };
        let c = self.classes[owner].constructor.clone().expect("it owns one");
        let env = std::mem::replace(&mut self.env, self.classes[owner].env.clone());
        for s in c.decl.value.body.as_deref().map_or(&[][..], |b| b.statements.as_slice()) {
            if let Some(call) = super_call(s) {
                if let Some(base) = self.classes[owner].base {
                    let args = call.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
                    self.constructed(base, call.span, &args, &mine, values)?;
                }
                continue;
            }
            let field = field_set(s).and_then(|(m, a)| self.classes[owner].all_fields.iter().find(|f| f.name == self.src.text_of(m.name)).map(|f| (f.name, f.ty.clone(), a)));
            let Some((name, ty, a)) = field else {
                return self.no_constant(at, &format!("the constructor of {} does more than set its fields", self.classes[owner].me.name));
            };
            let v = self.at_the_top(&a.right, &ty, &mine)?;
            values.insert(name, v.0);
        }
        self.env = env;
        Ok(())
    }
}

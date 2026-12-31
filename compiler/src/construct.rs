//! `new`: `$C.new` makes the struct with its fields as they start and calls the constructor, `$C.constructor`.
//!
//! A readonly field is an immutable field of the struct, so its value is there before the struct is. The constructor of a class that
//! has one is cut in two after the statement that sets the last: the part before is written into `$C.new`, ahead of `struct.new`;
//! the rest is `$C.constructor`. Of `this` the first part may only set fields.

use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::GetSpan;

use crate::compiler::{Compiler, Local, Param, Value};
use crate::fx::HashMap;
use crate::source::Res;
use crate::syntax::{Member, Place, is_constant, member, single_name, strip};
use crate::types::{ClassId, ClassRef, Type};

/// What `$C.new` knows until the struct is made.
#[derive(Default, Clone)]
pub struct Building<'a> {
    /// The local that holds the value of a field.
    values: HashMap<&'a str, String>,
    /// The calls that follow `struct.new`, a base's last.
    rest: Vec<String>,
}

/// `super(..)` as a statement.
pub fn super_call<'a>(s: &'a Statement<'a>) -> Option<&'a CallExpression<'a>> {
    match s {
        Statement::ExpressionStatement(s) => match &s.expression {
            Expression::CallExpression(c) if matches!(c.callee, Expression::Super(_)) => Some(c),
            _ => None,
        },
        _ => None,
    }
}

/// `this.f = value` as a statement.
pub fn field_set<'a>(s: &'a Statement<'a>) -> Option<(Member<'a>, &'a AssignmentExpression<'a>)> {
    let Statement::ExpressionStatement(s) = s else { return None };
    let Expression::AssignmentExpression(a) = strip(&s.expression) else { return None };
    match Place::of_assignment(&a.left) {
        Place::Member(m) if a.operator == AssignmentOperator::Assign && matches!(strip(m.object), Expression::ThisExpression(_)) => Some((m, a)),
        _ => None,
    }
}

/// Whether `this` or `super` stands somewhere in what is visited.
#[derive(Default)]
struct NamesThis(bool);

impl<'a> oxc_ast_visit::Visit<'a> for NamesThis {
    fn visit_this_expression(&mut self, _: &ThisExpression) {
        self.0 = true;
    }

    fn visit_super(&mut self, _: &Super) {
        self.0 = true;
    }
}

fn names_this<'a>(e: &Expression<'a>) -> bool {
    let mut found = NamesThis::default();
    oxc_ast_visit::Visit::visit_expression(&mut found, e);
    found.0
}

impl<'a> Compiler<'a> {
    /// The fields of [class] that are never null and that the struct is made with (`strict`), and whether a part of a
    /// constructor runs when the object is there (`rest`). The bases were done before.
    ///
    /// The rule: the constructor sets each such field by a statement of its own, `this.f = value` (not inside an if or a loop);
    /// up to the last of those statements nothing else names `this`: not the values, not the statements between; and where
    /// a base has a part that runs when the object is there, they stand before nothing of it (TypeScript wants `super(..)`
    /// first, so such a class is not one of these). Where that does not hold, the fields of the class stay places that start
    /// empty: null in Wasm, and tested where they are read.
    pub fn promote(&mut self, class: ClassId) {
        let c = &self.classes[class];
        if c.view.is_some() || self.foreign.classes.contains_key(&class) {
            return;
        }
        let base_rest = c.base.is_some_and(|b| self.classes[b].rest);
        let body = c.constructor.as_ref().and_then(|c| c.decl.value.body.as_deref());
        let wanted: Vec<&'a str> = c.fields.iter().filter(|f| f.ty.is_strict() && !f.readonly && f.init.is_none()).map(|f| f.name).collect();
        let own = |m: &Member<'a>| c.fields.iter().find(|f| f.name == self.src.text_of(m.name));
        let cut_with = |strict: bool| {
            body.map_or(0, |b| {
                let is_last = |s: &'a Statement<'a>| super_call(s).is_some() || field_set(s).is_some_and(|(m, _)| own(&m).is_some_and(|f| f.readonly || (strict && wanted.contains(&f.name))));
                b.statements.iter().rposition(is_last).map_or(0, |i| i + 1)
            })
        };
        let holds = !wanted.is_empty()
            && body.is_some_and(|b| {
                let (mut after_super, mut set) = (false, Vec::new());
                for s in &b.statements[..cut_with(true)] {
                    if super_call(s).is_some() {
                        after_super = true;
                    } else if let Some((m, a)) = field_set(s) {
                        let Some(f) = own(&m) else { return false };
                        if names_this(&a.right) || (after_super && base_rest) {
                            return false;
                        }
                        set.push(f.name);
                    } else {
                        let mut found = NamesThis::default();
                        oxc_ast_visit::Visit::visit_statement(&mut found, s);
                        if found.0 || (after_super && base_rest) {
                            return false;
                        }
                    }
                }
                wanted.iter().all(|f| set.contains(f))
            });
        let cut = cut_with(holds);
        let split = holds || c.fields.iter().any(|f| f.readonly) || self.bases(class).skip(1).any(|b| self.classes[b].fields.iter().any(|f| f.readonly || f.strict)) || self.foreign_base(class).is_some();
        let rest = match body {
            Some(b) => !split || cut < b.statements.len() || base_rest,
            None => base_rest,
        };
        let c = &mut self.classes[class];
        c.rest = rest;
        if holds {
            c.fields.iter_mut().filter(|f| wanted.contains(&f.name)).for_each(|f| f.strict = true);
        }
    }

    pub fn constructor_params(&self, owner: Option<ClassId>) -> Rc<[Param<'a>]> {
        owner.and_then(|o| self.classes[o].constructor.as_ref()).map_or_else(|| Rc::new([]) as Rc<[Param]>, |c| c.params.clone())
    }

    /// Whether the constructor is cut in two.
    fn is_split(&self, class: ClassId) -> bool {
        // under a class of another module too: super(..) gives the fields that the struct starts with (foreign.rs)
        self.classes[class].constructor_owner.is_some() && (self.classes[class].all_fields.iter().any(|f| f.readonly || f.strict) || self.foreign_base(class).is_some())
    }

    /// `$C.constructor` and `$C.new`.
    pub fn constructor(&mut self, me: &ClassRef, out: &mut Vec<String>) -> Res<()> {
        let constructor = self.classes[me.id].constructor.clone();
        let body = constructor.as_ref().and_then(|c| c.decl.value.body.as_deref());
        if let (Some(c), Some(body)) = (&constructor, body) {
            if (self.classes[me.id].base.is_some() || self.classes[me.id].under_base) && !body.statements.iter().any(|s| super_call(s).is_some()) {
                return self.fail(c.decl.span, "super() is called");
            }
            if !self.is_split(me.id) {
                out.push(self.whole_constructor(me, &c.params, |c| c.function_body(body))?);
            }
        }
        let params = self.constructor_params(self.classes[me.id].constructor_owner);
        let made = self.maker(me, &params, |c| c.make_object(me, &params))?;
        // of an abstract class nothing is made (what is written there says what the rest of its constructor is handed)
        if !self.classes[me.id].decl.r#abstract {
            out.push(made);
        }
        if let Some(body) = body.filter(|_| self.is_split(me.id)) {
            let rest = &body.statements[self.cut(me.id, body)..];
            if !rest.is_empty() {
                let given = self.splits.remove(&me.id).expect("$C.new was written before");
                out.push(self.rest_of_constructor(me, given, |c| c.statements(rest))?);
            }
        }
        Ok(())
    }

    /// How many statements of the constructor come before the struct.
    fn cut(&self, class: ClassId, body: &FunctionBody<'a>) -> usize {
        let is_last = |s: &Statement<'a>| {
            super_call(s).is_some() || field_set(s).is_some_and(|(m, _)| self.classes[class].fields.iter().any(|f| (f.readonly || f.strict) && f.name == self.src.text_of(m.name)))
        };
        body.statements.iter().rposition(is_last).map_or(0, |i| i + 1)
    }

    /// The body of `$C.new`.
    fn make_object(&mut self, me: &ClassRef, params: &[Param<'a>]) -> Res<String> {
        let split = self.is_split(me.id);
        // a field starts without the constructor's parameters in sight, and with the types of the class that declares it
        let given = std::mem::take(&mut self.frame().scopes[0]);
        let (mut code, mut start, mut building) = (Vec::new(), Vec::new(), Building::default());
        for f in self.classes[me.id].all_fields.clone() {
            let Some(init) = f.init else {
                start.push((f.name, self.types.zero_of(&f.ty)));
                continue;
            };
            self.env = self.classes[f.owner].env.clone();
            let Value { code: value, ty } = self.expr(init, Some(&f.ty))?;
            self.check_fits(init.span(), &f.ty, &ty)?;
            if split && !is_constant(init) {
                // before the constructor, as it is written
                let t = self.temp(&f.ty);
                code.push(cat!("(local.set $", t, " ", value, ")"));
                building.values.insert(f.name, t);
            }
            start.push((f.name, value));
        }
        self.env = self.classes[me.id].env.clone();
        self.frame().scopes[0] = given;
        if !split {
            self.check_all_set(me.id)?;
        }
        let owner = self.classes[me.id].constructor_owner;
        let t = self.temp(&Type::Ref(me.clone()));
        let args: Vec<_> = params.iter().map(|p| self.frame().scopes[0][p.name].clone()).collect();
        if split {
            let args = args.into_iter().zip(params).map(|(l, p)| self.kept(p, &cat!("(local.get $", l.wat, ")"), &mut code)).collect();
            self.frame().ret = Some(Type::Void);
            self.frame().building = Some(building);
            self.before_object(me.id, args, &mut code)?;
            building = self.frame().building.take().expect("set above");
        } else if let Some(o) = owner {
            // no readonly field: the constructor is whole
            let args: Vec<_> = args.iter().map(|l| self.read_local(l)).collect();
            building.rest.push(cat!("(call $", self.classes[o].me.name, ".constructor (local.get $this) ", args.join(" "), ")"));
        }
        let never_null = |name: &str| self.foreign_never_null(&me.name, name);
        let start: Vec<_> = start
            .into_iter()
            .map(|(name, value)| building.values.get(name).map_or(value, |t| if never_null(name) { cat!("(ref.as_non_null (local.get $", t, "))") } else { cat!("(local.get $", t, ")") }))
            .collect();
        let table = if self.classes[me.id].plain { String::new() } else { cat!("(global.get $", me.name, ".vtable) ") };
        code.push(cat!("(local.set $", t, " (struct.new $", me.name, " ", table, start.join(" "), "))"));
        code.extend(building.rest.iter().rev().map(|call| call.replacen("(local.get $this)", &cat!("(local.get $", t, ")"), 1)));
        code.push(cat!("(return (local.get $", t, "))"));
        Ok(code.join("\n"))
    }

    /// The first part of the constructor of [class], then that of its base, where `super(..)` stands. [args]: its parameters.
    fn before_object(&mut self, class: ClassId, args: Vec<Local>, code: &mut Vec<String>) -> Res<()> {
        let c = &self.classes[class];
        let (me, base) = (c.me.clone(), c.base);
        let body = c.constructor.as_ref().and_then(|c| c.decl.value.body.as_deref());
        let Some(body) = body else {
            self.check_all_set(class)?;
            return base.map_or(Ok(()), |b| self.base_before_object(b, args, code));
        };
        let params = self.constructor_params(Some(class));
        let cut = self.cut(class, body);
        // the calls so far are of what is below: this class's comes before them, and its base's before that
        if cut < body.statements.len() {
            self.building().rest.push(String::new());
        }
        let mine = self.building().rest.len();
        let env = std::mem::replace(&mut self.env, self.classes[class].env.clone());
        let mut names: Vec<_> = params.iter().map(|p| p.name).collect();
        let scope = names.iter().copied().zip(args).collect();
        let around = std::mem::replace(&mut self.frame().scopes, vec![scope]);
        for s in &body.statements[..cut] {
            if let Some(call) = super_call(s) {
                if base.is_none() && self.classes[class].under_base && call.arguments.is_empty() {
                    continue;
                }
                let Some(base) = base else { return self.fail(call.span, "super() is for the constructor of a class with a base") };
                let args = self.kept_args(call, base, code)?;
                self.base_before_object(base, args, code)?;
                continue;
            }
            let runs_later = self.building().rest.len() > mine;
            if let Some((m, a)) = field_set(s) {
                self.check_before_base(runs_later, &a.right)?;
                self.start_field(class, m, a, runs_later, code)?;
                continue;
            }
            if runs_later {
                return self.fail(s.span(), "the constructor of the base runs after this: it goes before super()");
            }
            if let Statement::VariableDeclaration(v) = s {
                names.extend(v.declarations.iter().filter_map(|d| single_name(&d.id)));
            }
            code.push(self.statement(s)?);
        }
        self.check_all_set(class)?;
        if cut < body.statements.len() {
            let scope = &self.frame().scopes[0];
            let given: Vec<_> = names.iter().map(|&n| (n, scope[n].clone())).collect();
            let args: Vec<_> = given.iter().map(|(_, l)| cat!("(local.get $", l.wat, ")")).collect();
            self.building().rest[mine - 1] = cat!("(call $", me.name, ".constructor (local.get $this) ", args.join(" "), ")");
            self.splits.insert(class, given);
        }
        self.frame().scopes = around;
        self.env = env;
        Ok(())
    }

    /// A base without readonly fields has its constructor whole, to be called when the object is there.
    fn base_before_object(&mut self, base: ClassId, args: Vec<Local>, code: &mut Vec<String>) -> Res<()> {
        if self.foreign.classes.contains_key(&base) {
            for (f, l) in self.classes[base].all_fields.clone().iter().zip(&args) {
                let value = self.read_local(l);
                let t = self.temp(&f.ty);
                code.push(cat!("(local.set $", t, " ", value, ")"));
                self.building().values.insert(f.name, t);
            }
            return Ok(());
        }
        if self.is_split(base) {
            return self.before_object(base, args, code);
        }
        if let Some(owner) = self.classes[base].constructor_owner {
            let args: Vec<_> = args.iter().map(|l| self.read_local(l)).collect();
            let call = cat!("(call $", self.classes[owner].me.name, ".constructor (local.get $this) ", args.join(" "), ")");
            self.building().rest.push(call);
        }
        Ok(())
    }

    fn building(&mut self) -> &mut Building<'a> {
        self.frame().building.as_mut().expect("$C.new is being written")
    }

    /// What `super(..)` is given, each in a local.
    fn kept_args(&mut self, call: &'a CallExpression<'a>, base: ClassId, code: &mut Vec<String>) -> Res<Vec<Local>> {
        let params = if self.foreign.classes.contains_key(&base) { self.foreign_params(base) } else { self.constructor_params(self.classes[base].constructor_owner) };
        let values = self.given(call.span, &params, &call.arguments)?;
        Ok(params.iter().zip(values).map(|(p, value)| self.kept(p, &value, code)).collect())
    }

    fn kept(&mut self, p: &Param<'a>, value: &str, code: &mut Vec<String>) -> Local {
        let l = Local { wat: String::new(), ty: p.ty.clone(), constant: false, fixed: !self.cells.is_assigned(p.at.start), cell: self.cells.has(p.at.start) };
        let ty = self.local_type(&l);
        let l = Local { wat: self.typed_temp(&ty), ..l };
        code.push(self.start_local(&l, Some(value)));
        l
    }

    /// `this.f = value` before the struct is there: the value waits in a local.
    fn start_field(&mut self, class: ClassId, m: Member<'a>, a: &'a AssignmentExpression<'a>, runs_later: bool, code: &mut Vec<String>) -> Res<()> {
        let name = self.src.text_of(m.name);
        let Some(field) = self.classes[class].fields.iter().find(|f| f.name == name).cloned() else {
            return self.fail(a.span, format!("this.{name} is not a field of {}: it is set after the readonly fields", self.classes[class].me.name));
        };
        if runs_later && !field.readonly && !field.strict {
            return self.fail(a.span, format!("the constructor of the base runs after this: this.{name} is set after the readonly fields"));
        }
        let v = self.expr(&a.right, Some(&field.ty))?;
        self.check_fits(a.span, &field.ty, &v.ty)?;
        let t = match self.building().values.get(name) {
            Some(t) => t.clone(),
            None => self.temp(&field.ty),
        };
        code.push(cat!("(local.set $", t, " ", v.code, ")"));
        self.building().values.insert(field.name, t);
        Ok(())
    }

    fn check_all_set(&mut self, class: ClassId) -> Res<()> {
        let unset = self.classes[class]
            .fields
            .iter()
            .find(|f| (f.readonly || f.strict) && f.init.is_none() && !self.frames.last().and_then(|f| f.building.as_ref()).is_some_and(|b| b.values.contains_key(f.name)));
        match unset {
            Some(f) => {
                self.fail(f.at, format!("{} is readonly and has no value: it is set here, or by a statement of the constructor itself (not inside an if or a loop)", f.name))
            }
            None => Ok(()),
        }
    }

    /// TypeScript has the base's constructor run before [e]. Here it runs after, so [e] is what gives the same then.
    fn check_before_base(&self, runs_later: bool, e: &'a Expression<'a>) -> Res<()> {
        if !runs_later || self.is_steady(e) {
            return Ok(());
        }
        self.fail(e.span(), "the constructor of the base runs after this: a call, or what may change, is taken into a const before super()")
    }

    /// Numbers, variables of the constructor, and what is counted from them.
    fn is_steady(&self, e: &'a Expression<'a>) -> bool {
        match strip(e) {
            Expression::NumericLiteral(_) | Expression::BooleanLiteral(_) | Expression::NullLiteral(_) => true,
            Expression::Identifier(i) => self.frames.last().is_some_and(|f| f.scopes.iter().any(|s| s.get(i.name.as_str()).is_some_and(|l| !l.cell))) || i.name == "Infinity",
            Expression::UnaryExpression(u) => self.is_steady(&u.argument),
            Expression::BinaryExpression(b) => self.is_steady(&b.left) && self.is_steady(&b.right),
            Expression::LogicalExpression(b) => self.is_steady(&b.left) && self.is_steady(&b.right),
            Expression::ConditionalExpression(c) => [&c.test, &c.consequent, &c.alternate].into_iter().all(|e| self.is_steady(e)),
            Expression::TSNonNullExpression(n) => self.is_steady(&n.expression),
            Expression::TSAsExpression(a) => self.is_steady(&a.expression),
            // an array is made of zeros, and nobody else has it
            Expression::NewExpression(n) => self.src.text_of(n.callee.span()) == "Array" && n.arguments.iter().all(|a| a.as_expression().is_some_and(|e| self.is_steady(e))),
            Expression::CallExpression(c) => {
                let computes = match &c.callee {
                    Expression::Identifier(f) => Type::number_named(f.name.as_str()).is_some(),
                    f => member(f).is_some_and(|m| self.src.text_of(m.object.span()) == "Math"),
                };
                computes && c.arguments.iter().all(|a| a.as_expression().is_some_and(|e| self.is_steady(e)))
            }
            _ => false,
        }
    }
}

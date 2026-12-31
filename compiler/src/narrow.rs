//! `x instanceof C`, and what it says of x afterwards: where it holds, x is a local of the type C that was cast once. Only a variable that
//! is never assigned to: of another it may no longer be true.

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Local, Value};
use crate::places::Twice;
use crate::source::Res;
use crate::syntax::strip;
use crate::types::{ClassRef, Type};

impl<'a> Compiler<'a> {
    /// Whether what follows [s] is never reached from it.
    pub fn exits(&self, s: &'a Statement<'a>) -> bool {
        match s {
            Statement::ReturnStatement(_) | Statement::BreakStatement(_) | Statement::ContinueStatement(_) | Statement::ThrowStatement(_) => true,
            Statement::BlockStatement(b) => b.body.last().is_some_and(|s| self.exits(s)),
            Statement::IfStatement(i) => self.exits(&i.consequent) && i.alternate.as_ref().is_some_and(|s| self.exits(s)),
            Statement::ExpressionStatement(e) => matches!(&e.expression, Expression::CallExpression(c) if self.is_failure(c, "trap")),
            _ => false,
        }
    }

    fn is_failure(&self, c: &'a CallExpression<'a>, name: &str) -> bool {
        matches!(&c.callee, Expression::Identifier(f) if f.name == name && self.unique(name, f.span).is_none())
    }

    /// What holds after `assert(..)`.
    pub fn asserted(&mut self, c: &'a CallExpression<'a>) -> Res<String> {
        match c.arguments.first().and_then(|a| a.as_expression()) {
            Some(test) if self.is_failure(c, "assert") => self.narrow(test, true),
            _ => Ok(String::new()),
        }
    }

    /// Whether a value of the type [from] can be a [class] below it.
    pub fn may_be(&self, from: &Type, class: &ClassRef) -> bool {
        match from {
            Type::Ref(from) => self.is_subclass(class.id, from.id),
            Type::Thrown => true,
            Type::Interface(from) => (0..self.classes.len()).any(|c| self.is_subclass(c, class.id) && self.implements(c, from.id)),
            _ => false,
        }
    }

    fn tested(&mut self, right: &'a Expression<'a>) -> Res<ClassRef> {
        let at = right.span();
        let name = self.src.text_of(at);
        if self.template(name, at).is_some() {
            return self.fail(at, format!("instanceof {name}: which copy of it is not said"));
        }
        match self.class_named(name, None, at)? {
            Some(c) if self.classes[c].view.is_some() => self.fail(at, format!("{name} is a view, an address: nothing says of an address what is there")),
            Some(c) => Ok(self.classes[c].me.clone()),
            None => self.fail(at, "instanceof is for a class of this file"),
        }
    }

    pub fn instance_of(&mut self, b: &'a BinaryExpression<'a>) -> Res<Value> {
        let class = self.tested(&b.right)?;
        let v = self.expr(&b.left, None)?;
        // null is an instance of nothing
        let v = Value { ty: v.ty.sure().clone(), code: v.code };
        if matches!(&v.ty, Type::Ref(from) if self.is_subclass(from.id, class.id)) {
            return Ok(Value { code: cat!("(i32.eqz (ref.is_null ", v.code, "))"), ty: Type::Bool });
        }
        if !self.may_be(&v.ty, &class) {
            let from = self.types.show(&v.ty);
            return self.fail(b.span, format!("{from} is never a {}", class.name));
        }
        self.told_apart(b.span, &v.ty, &class)?;
        Ok(Value { code: cat!("(ref.test (ref $", class.name, ") ", v.code, ")"), ty: Type::Bool })
    }

    /// `is<List<i32>>(x)`: `instanceof` for a copy of a generic, or an array.
    pub fn is_copy_of(&mut self, e: &'a CallExpression<'a>) -> Res<Value> {
        let ([x], Some([t])) = (e.arguments.as_slice(), e.type_arguments.as_ref().map(|t| t.params.as_slice())) else { return self.fail(e.span, "is<C>(x): the class is written out") };
        let (ty, x) = (self.type_of(t)?, self.argument(x)?);
        let v = self.expr(x, None)?;
        let v = Value { ty: v.ty.sure().clone(), code: v.code };
        if let (Type::Interface(i), Type::Ref(_) | Type::Interface(_) | Type::Thrown) = (&ty, &v.ty) {
            return self.is_implementer(e, i.id, &v);
        }
        if !matches!((&ty, &v.ty), (Type::Ref(_) | Type::Array(_) | Type::I31, Type::Ref(_) | Type::Interface(_) | Type::Thrown)) {
            return self.fail(e.span, "is<C>(x) is for an object and a class");
        }
        if let Type::Ref(class) = &ty {
            self.told_apart(e.span, &v.ty, class)?;
        }
        let to = self.types.wasm(&ty).replace("(ref null ", "(ref ");
        Ok(Value { code: cat!("(ref.test ", to, " ", v.code, ")"), ty: Type::Bool })
    }

    /// `is<I>(x)` of an interface: the table of a class that implements it has a function in the first of its places in `$it`.
    fn is_implementer(&mut self, e: &'a CallExpression<'a>, interface: usize, v: &Value) -> Res<Value> {
        let Some(slot) = self.first_slot(interface) else { return self.fail(e.span, "is<I>(x): an interface without methods says nothing") };
        let Twice { first, again } = self.twice(v, "");
        let it = cat!("(struct.get $VObject.vt $it (struct.get $VObject $vt (ref.cast (ref $VObject) ", again, ")))");
        if self.units.is_some() {
            // a build by modules: the table of the interface among those of the class (units.rs)
            let found = self.unit_interface_find(&slot, &it);
            return Ok(Value { code: cat!("(if (result i32) (ref.test (ref $VObject) ", first, ") (then (i32.eqz (ref.is_null ", found, "))) (else (i32.const 0)))"), ty: Type::Bool });
        }
        let filled = cat!("(if (result i32) (ref.test (ref $VObject.it) ", it, ") (then (i32.eqz (ref.is_null (struct.get $VObject.it $", slot, " (ref.cast (ref $VObject.it) ", it, "))))) (else (i32.const 0)))");
        Ok(Value { code: cat!("(if (result i32) (ref.test (ref $VObject) ", first, ") (then ", filled, ") (else (i32.const 0)))"), ty: Type::Bool })
    }

    /// The variables that [test] tells the class of when it [holds], or when it does not.
    fn told(&mut self, test: &'a Expression<'a>, holds: bool, out: &mut Vec<(&'a str, Span, ClassRef)>) -> Res<()> {
        match strip(test) {
            Expression::BinaryExpression(b) if holds && b.operator == BinaryOperator::Instanceof => {
                if let Expression::Identifier(i) = strip(&b.left) {
                    out.push((i.name.as_str(), i.span, self.tested(&b.right)?));
                }
            }
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => self.told(&u.argument, !holds, out)?,
            Expression::LogicalExpression(l) if l.operator == if holds { LogicalOperator::And } else { LogicalOperator::Or } => {
                self.told(&l.left, holds, out)?;
                self.told(&l.right, holds, out)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Takes what [test] says into the scope that is open; the code that makes the casts.
    pub fn narrow(&mut self, test: &'a Expression<'a>, holds: bool) -> Res<String> {
        self.narrow_nulls(test, holds);
        let mut told = Vec::new();
        self.told(test, holds, &mut told)?;
        let mut code = String::new();
        for (name, at, class) in told {
            let Some(l) = self.find(name)?.filter(|l| l.fixed) else { continue };
            if matches!(l.ty.sure(), Type::Ref(c) if self.is_subclass(c.id, class.id)) {
                // it says nothing new of the class: only that it is not null
                self.now_there(name);
                continue;
            }
            let value = cat!("(ref.cast (ref $", class.name, ") (local.get $", l.wat, "))");
            let narrowed = Local { wat: self.new_name(name), ty: Type::Ref(class), ..l };
            let wasm = self.local_type(&narrowed);
            self.add_to_function(&narrowed.wat, &wasm);
            code += &self.placed(at, cat!("(local.set $", narrowed.wat, " ", value, ") "));
            self.frame().scopes.last_mut().expect("a scope is open").insert(name, narrowed);
        }
        Ok(code)
    }

    /// An expression that runs only where [test] holds, or does not.
    pub fn expr_where(&mut self, test: &'a Expression<'a>, holds: bool, e: &'a Expression<'a>, want: Option<&Type>) -> Res<Value> {
        self.scoped(|c| {
            let casts = c.narrow(test, holds)?;
            let v = c.expr(e, want)?;
            Ok(Value { code: casts + &v.code, ty: v.ty })
        })
    }
}

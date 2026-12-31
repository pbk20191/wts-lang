//! `for (const x of list)`: an index from 0 up to the length, which is asked at every turn, as JavaScript does. No iterator is made.
//! Over an array, or a class that says so:
//!
//! ```ts
//! declare readonly [Symbol.iterator]: ByIndex<T>;   // with length, and at(i: i32): T
//! ```

use oxc_ast::ast::*;
use oxc_span::GetSpan;

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::syntax::single_name;
use crate::types::{ClassRef, Pack, Type};

const HEAD: &str = "for (const x of list) is how it is written";

impl<'a> Compiler<'a> {
    /// `[Symbol.iterator]: ByIndex<T>`
    pub fn is_by_index(&self, p: &'a PropertyDefinition<'a>) -> bool {
        let is_named = |t: &TSTypeAnnotation| self.src.text_of(t.type_annotation.span()).starts_with("ByIndex<");
        self.src.text_of(p.key.span()) == "Symbol.iterator" && p.type_annotation.as_deref().is_some_and(is_named)
    }

    pub fn for_of(&mut self, f: &'a ForOfStatement<'a>) -> Res<String> {
        let ForStatementLeft::VariableDeclaration(head) = &f.left else { return self.fail(f.left.span(), HEAD) };
        let ([d], VariableDeclarationKind::Const | VariableDeclarationKind::Let, false) = (head.declarations.as_slice(), head.kind, f.r#await) else {
            return self.fail(head.span, HEAD);
        };
        let Some(name) = single_name(&d.id) else { return self.fail(d.span, HEAD) };
        let (n, label) = self.new_loop();
        let list = self.object(&f.right, false)?;
        let (held, i) = (self.temp(&list.ty), self.temp(&Type::I32));
        let all = Value { code: cat!("(local.get $", held, ")"), ty: list.ty.clone() };
        let index = cat!("(local.get $", i, ")");
        let (length, item) = match &list.ty {
            Type::Array(elem) => (cat!("(array.len ", all.code, ")"), self.element(elem, &all.code, &index)),
            Type::Ref(class) if self.bases(class.id).any(|c| self.classes[c].is_iterated) => self.item(class, &all, &index, f)?,
            other => {
                let ty = self.types.show(other);
                return self.fail(f.right.span(), format!("for..of goes over an array, or a class with [Symbol.iterator]: ByIndex<T>; this is {ty}"));
            }
        };
        let item_ty = item.ty.clone();
        let x = self.declare(name, item_ty, head.kind == VariableDeclarationKind::Const, d.id.span())?;
        let start = self.start_local(&x, Some(&item.code));
        let body = self.loop_body(None, &f.body, label, format!("$brk.{n}"), format!("$next.{n}"))?;
        Ok(format!(
            "(local.set ${held} {}) (local.set ${i} (i32.const 0)) (block $brk.{n} (loop $loop.{n} (br_if $brk.{n} (i32.ge_s {index} {length})) {start} (block $next.{n} {body}) (local.set ${i} (i32.add {index} (i32.const 1))) (br $loop.{n})))",
            list.code
        ))
    }

    fn item(&mut self, class: &ClassRef, all: &Value, index: &str, f: &'a ForOfStatement<'a>) -> Res<(String, Value)> {
        let length = match (self.accessor(class.id, "get", "length"), self.field(class.id, "length").cloned()) {
            (Some(get), _) => Some(self.method_call(class, &get, all, "")),
            (None, Some(field)) => Some(Value { code: cat!("(struct.get", Pack::how(field.pack), " $", class.name, " $length ", all.code, ")"), ty: field.ty }),
            _ => None,
        };
        let at = self.method(class.id, "at").filter(|m| matches!(&m.params[..], [p] if matches!(p.ty, Type::I32)) && !m.ret.is_void()).cloned();
        match (length, at) {
            (Some(Value { code, ty: Type::I32 }), Some(at)) => Ok((code, self.method_call(class, &at, all, index))),
            _ => self.fail(f.right.span(), format!("{} is gone over by its length: i32 and at(i: i32): T, and has not both", class.name)),
        }
    }
}

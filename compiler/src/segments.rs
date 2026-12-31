//! Data segments: numbers that the module carries as bytes.
//!
//! - A `const` at the top that is an array of numbers written out (`const T: readonly f32[] = [0.5, 1.5]`) is a passive segment and
//!   one `array.new_data`, done once when the module starts (the start function `$wts.start`), before anything of the module runs.
//!   Reading it is a `global.get`: nothing is made where it is used.
//! - `const S: DataSegment<f32> = [0.5, 1.5]` is the segment alone: no array, no variable. `memory_init(S, to, from, length)` copies
//!   bytes of it into a memory, `data_drop(S)` gives its bytes back. One that nothing uses is not in the module.
//!
//! Every segment is passive. The module writes into a memory only where a source says `memory_init`: an active segment would write
//! when the module is made, into a memory that another thread may be using (a shared one), or that the page handed over with
//! something in it.

use std::collections::HashMap;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::constants::Number;
use crate::syntax::strip;
use crate::types::{Elem, Type};

#[derive(Default)]
pub struct Segments<'a> {
    /// The bytes of each segment that is in the module: `$data.N`.
    pub data: Vec<Vec<u8>>,
    /// What the start function does: the arrays made of segments.
    pub start: Vec<String>,
    /// `const S: DataSegment<T> = [..]` by its name: what a place holds, the numbers, and its segment once something used it.
    pub alone: HashMap<Rc<str>, (Rc<Elem>, &'a ArrayExpression<'a>, Option<usize>)>,
}

/// How many bytes a place of [elem] is; None: no number.
pub fn width(elem: &Elem) -> Option<usize> {
    match (&elem.pack, &elem.ty) {
        (Some(p), _) => Some(p.bits as usize / 8),
        (None, Type::I32 | Type::F32) => Some(4),
        (None, Type::I64 | Type::F64) => Some(8),
        _ => None,
    }
}

impl<'a> Compiler<'a> {
    /// `DataSegment<T>` as the type of a `const` at the top: what a place holds.
    pub fn segment_type(&mut self, annotation: Option<&'a TSTypeAnnotation<'a>>) -> Res<Option<Rc<Elem>>> {
        let Some(TSType::TSTypeReference(r)) = annotation.map(|a| self.through(&a.type_annotation)) else { return Ok(None) };
        let TSTypeName::IdentifierReference(name) = &r.type_name else { return Ok(None) };
        if name.name != "DataSegment" || self.unique("DataSegment", r.span).is_some() {
            return Ok(None);
        }
        let Some([of]) = r.type_arguments.as_ref().map(|t| t.params.as_slice()) else { return self.fail(r.span, "DataSegment<T>: T is the number of each place") };
        match self.array_type(of)? {
            Type::Array(elem) if width(&elem).is_some() => Ok(Some(elem)),
            _ => self.fail(r.span, "a data segment holds numbers: i8 u8 i16 u16 i32 i64 f32 f64"),
        }
    }

    /// The bytes of [a], each place a constant number of [elem], as a memory holds them (the low byte first).
    pub fn segment_bytes(&mut self, a: &'a ArrayExpression<'a>, elem: &Elem) -> Res<Vec<u8>> {
        let Some(width) = width(elem) else { return self.fail(a.span, "a data segment holds numbers: i8 u8 i16 u16 i32 i64 f32 f64") };
        let mut bytes = Vec::with_capacity(a.elements.len() * width);
        for e in &a.elements {
            let Some(e) = e.as_expression() else { return self.fail(e.span(), "a value stands at each place") };
            let n = self.constant(e, Some(&elem.ty))?;
            let v = n.value();
            self.check_fits(e.span(), &elem.ty, &v.ty)?;
            match (n, &elem.ty) {
                (Number::I32(x), Type::I32) => bytes.extend_from_slice(&x.to_le_bytes()[..width]),
                (Number::I64(x), Type::I64) => bytes.extend_from_slice(&x.to_le_bytes()),
                (Number::F32(x), Type::F32) => bytes.extend_from_slice(&x.to_le_bytes()),
                (Number::F64(x), Type::F64) => bytes.extend_from_slice(&x.to_le_bytes()),
                (Number::F64(x), Type::F32) => bytes.extend_from_slice(&(x as f32).to_le_bytes()),
                (Number::I32(x), Type::F64) => bytes.extend_from_slice(&f64::from(x).to_le_bytes()),
                (Number::I32(x), Type::F32) => bytes.extend_from_slice(&(x as f32).to_le_bytes()),
                (Number::I32(x), Type::I64) => bytes.extend_from_slice(&i64::from(x).to_le_bytes()),
                _ => return self.fail(e.span(), "a constant number of the type of the places stands here"),
            }
        }
        Ok(bytes)
    }

    /// A `const` at the top that is an array of numbers written out: its segment, and what the start function does with it.
    /// Ok(false): not such a one.
    pub fn global_of_segment(&mut self, name: &str, ty: &Type, init: Option<&'a Expression<'a>>) -> Res<bool> {
        let (Type::Array(elem), Some(Expression::ArrayExpression(a))) = (ty, init.map(strip)) else { return Ok(false) };
        if width(elem).is_none() {
            return Ok(false);
        }
        let bytes = self.segment_bytes(a, elem)?;
        let array = self.types.array(elem);
        self.segments.start.push(format!("(global.set ${name} (array.new_data {array} $data.{} (i32.const 0) (i32.const {})))", self.segments.data.len(), a.elements.len()));
        self.segments.data.push(bytes);
        Ok(true)
    }

    /// The segment that [e] names (`const S: DataSegment<T>`), put into the module at its first use.
    fn segment_named(&mut self, e: &'a Expression<'a>) -> Res<usize> {
        const HOW: &str = "a data segment is named here: const S: DataSegment<f32> = [0.5, 1.5]";
        let Expression::Identifier(i) = strip(e) else { return self.fail(e.span(), HOW) };
        let Some(name) = self.unique(i.name.as_str(), i.span) else { return self.fail(e.span(), HOW) };
        let Some((elem, a, at)) = self.segments.alone.get(&name).cloned() else { return self.fail(e.span(), HOW) };
        if let Some(at) = at {
            return Ok(at);
        }
        let bytes = self.segment_bytes(a, &elem)?;
        let at = self.segments.data.len();
        self.segments.data.push(bytes);
        self.segments.alone.get_mut(&name).expect("found above").2 = Some(at);
        Ok(at)
    }

    /// `memory_init(S, to, from, length, memory?)`: bytes [from, from + length) of the segment to the address [to]. `data_drop(S)`.
    pub fn segment_call(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        if name != "memory_init" && name != "data_drop" {
            return Ok(None);
        }
        let args = e.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
        if name == "data_drop" {
            let [segment] = args.as_slice() else { return self.fail(e.span, "data_drop(S): one data segment") };
            let at = self.segment_named(segment)?;
            return Ok(Some(Value { code: format!("(data.drop $data.{at})"), ty: Type::Void }));
        }
        if args.len() != 4 && args.len() != 5 {
            return self.fail(e.span, "memory_init(S, to, from, length): a data segment and three numbers, then the memory where there are several");
        }
        let at = self.segment_named(args[0])?;
        let memory = match (args.get(4), self.memories.len()) {
            (_, 0) => return self.fail(e.span, "no memory is imported: memory_init writes into one"),
            (Some(m), _) => {
                self.when_memory(m)?;
                let Expression::Identifier(i) = strip(m) else { return self.fail(m.span(), "the last argument names a memory") };
                match self.memory_by_name(i.name.as_str(), i.span) {
                    Some(memory) => memory,
                    None => return self.fail(m.span(), "the last argument names a memory"),
                }
            }
            (None, 1) => 0,
            (None, _) => return self.fail(e.span, "there are several memories: the last argument says which"),
        };
        let mut code = "(memory.init".to_string();
        if self.memories.len() > 1 {
            code += &format!(" ${}", self.memories[memory].name());
        }
        code += &format!(" $data.{at}");
        for (arg, ty) in args[1..4].iter().zip([self.memories[memory].address(), Type::I32, Type::I32]) {
            let v = self.expr(arg, Some(&ty))?;
            self.check_fits(arg.span(), &ty, &v.ty)?;
            code.push(' ');
            code.push_str(&v.code);
        }
        code.push(')');
        Ok(Some(Value { code, ty: Type::Void }))
    }

    /// The segments and the start function, as lines of the module.
    pub fn segment_lines(&self, at: Span) -> Res<Vec<String>> {
        let _ = at;
        let mut out: Vec<String> = self
            .segments
            .data
            .iter()
            .enumerate()
            .map(|(i, bytes)| format!("(data $data.{i} \"{}\")", bytes.iter().map(|b| format!("\\{b:02x}")).collect::<String>()))
            .collect();
        if !self.segments.start.is_empty() {
            out.push(format!("(func $wts.start\n  {}\n)\n(start $wts.start)", self.segments.start.join("\n  ")));
        }
        Ok(out)
    }
}

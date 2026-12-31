//! Strings: those of JavaScript, held as `externref`. What is done with one is a call of a JS string builtin (the imports of
//! "wasm:js-string"), a literal is an import of its own text from "" (the compile option importedStringConstants: ''), as dart2wasm
//! has them. Where a browser has no builtins, the same imports are given by JavaScript (shell/src/js_string.ts).

use std::fmt::Write;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

use crate::compiler::{Compiler, Value};
use crate::source::Res;
use crate::types::{Elem, Pack, Type};

/// What the module takes of strings: only what it uses.
#[derive(Default)]
pub struct Strings {
    literals: Vec<String>,
    /// The name of each builtin, and its type.
    builtins: Vec<(&'static str, String)>,
    /// `${n}` of an i32 is somewhere.
    pub writes_i32: bool,
    /// Two texts are compared with `===` or `!==` somewhere.
    compares: bool,
    /// Where the first text or the first type string is: said when the build has no strings of JavaScript.
    pub at: Option<Span>,
}

/// `$i32.text`: the digits go into an array from its end, and the array becomes the string.
const I32_TEXT: &str = "\
(func $i32.text (param $n i32) (result (ref extern))
  (local $a (ref null $ARR)) (local $i i32) (local $u i32)
  (local.set $a (array.new_default $ARR (i32.const 11)))
  (local.set $i (i32.const 11))
  (local.set $u (select (i32.sub (i32.const 0) (local.get $n)) (local.get $n) (i32.lt_s (local.get $n) (i32.const 0))))
  (loop $digit
    (local.set $i (i32.sub (local.get $i) (i32.const 1)))
    (array.set $ARR (local.get $a) (local.get $i) (i32.add (i32.const 48) (i32.rem_u (local.get $u) (i32.const 10))))
    (br_if $digit (local.tee $u (i32.div_u (local.get $u) (i32.const 10)))))
  (if (i32.lt_s (local.get $n) (i32.const 0)) (then
    (local.set $i (i32.sub (local.get $i) (i32.const 1)))
    (array.set $ARR (local.get $a) (local.get $i) (i32.const 45))))
  (call $js-string.fromCharCodeArray (local.get $a) (local.get $i) (i32.const 11)))";

/// `$text.same`: `===` of two texts, either of which may be null. The builtin is not asked about a null: beside a string it is
/// 0 in V8 and SpiderMonkey, and a trap in JavaScriptCore (Safari 27.4, Bun 1.5.0).
const TEXT_SAME: &str = "\
(func $text.same (param $a externref) (param $b externref) (result i32)
  (if (result i32) (i32.or (ref.is_null (local.get $a)) (ref.is_null (local.get $b)))
    (then (i32.and (ref.is_null (local.get $a)) (ref.is_null (local.get $b))))
    (else (call $js-string.equals (local.get $a) (local.get $b)))))";

/// A text between quotes in WAT.
fn quoted(s: &str) -> String {
    s.bytes().fold(String::new(), |mut out, b| {
        match b {
            b' '..=b'~' if b != b'"' && b != b'\\' => out.push(b as char),
            _ => write!(out, "\\{b:02x}").expect("a String takes all"),
        }
        out
    })
}

impl<'a> Compiler<'a> {
    /// The array type that the builtins read and write: `(array (mut i16))`.
    fn chars(&mut self) -> String {
        self.types.array(&Rc::new(Elem { ty: Type::I32, pack: Some(Pack { bits: 16, signed: false }), outer: None, readonly: false }))
    }

    /// The call of a builtin; the import is there when something calls it.
    fn builtin(&mut self, name: &'static str, args: &str) -> String {
        if !self.strings.builtins.iter().any(|b| b.0 == name) {
            let (string, made) = ("externref", "(result (ref extern))");
            let ty = match name {
                "length" => cat!("(param ", string, ") (result i32)"),
                "charCodeAt" => cat!("(param ", string, " i32) (result i32)"),
                "concat" => cat!("(param ", string, " ", string, ") ", made),
                "substring" => cat!("(param ", string, " i32 i32) ", made),
                "equals" | "compare" => cat!("(param ", string, " ", string, ") (result i32)"),
                "fromCharCode" => cat!("(param i32) ", made),
                "fromCharCodeArray" => cat!("(param (ref null ", self.chars(), ") i32 i32) ", made),
                "intoCharCodeArray" => cat!("(param ", string, " (ref null ", self.chars(), ") i32) (result i32)"),
                _ => unreachable!("the callers name builtins"),
            };
            self.strings.builtins.push((name, ty));
        }
        cat!("(call $js-string.", name, " ", args, ")")
    }

    pub fn literal_text(&mut self, text: Option<&str>, at: Span) -> Res<Value> {
        let Some(text) = text else { return self.fail(at, "half a surrogate pair cannot be written out: String.fromCharCode") };
        self.strings.at.get_or_insert(at);
        let n = self.strings.literals.iter().position(|l| l == text).unwrap_or_else(|| {
            self.strings.literals.push(text.into());
            self.strings.literals.len() - 1
        });
        Ok(Value { code: format!("(global.get $text.{n})"), ty: Type::Str })
    }

    /// `` `a ${b} c` ``: the parts joined from left to right.
    pub fn template_text(&mut self, t: &'a TemplateLiteral<'a>) -> Res<Value> {
        let mut out: Option<String> = None;
        for (i, quasi) in t.quasis.iter().enumerate() {
            let text = quasi.value.cooked.as_ref().and_then(|c| c.as_str());
            let mut parts = Vec::new();
            if text != Some("") {
                parts.push(self.literal_text(text, quasi.span)?.code);
            }
            if let Some(e) = t.expressions.get(i) {
                let v = self.expr(e, None).map(crate::maybe::number)?;
                parts.push(match v.ty {
                    Type::Str => v.code,
                    Type::I32 => {
                        self.strings.writes_i32 = true;
                        self.builtin("fromCharCodeArray", "");
                        cat!("(call $i32.text ", v.code, ")")
                    }
                    _ => {
                        let ty = self.types.show(&v.ty);
                        return self.fail(e.span(), format!("${{..}} is for a string and an i32, this is {ty}: nothing in Wasm writes one as text. Write a function for it, or import one of the host: `${{text(x)}}`"));
                    }
                });
            }
            for part in parts {
                out = Some(match out {
                    Some(before) => self.builtin("concat", &cat!(before, " ", part)),
                    None => part,
                });
            }
        }
        match out {
            Some(code) => Ok(Value { code, ty: Type::Str }),
            None => self.literal_text(Some(""), t.span),
        }
    }

    pub fn joined(&mut self, a: &Value, b: &Value) -> Value {
        Value { code: self.builtin("concat", &cat!(a.code, " ", b.code)), ty: Type::Str }
    }

    /// `===` by what they say; `<` by their UTF-16 units, as JavaScript does.
    pub fn compare_text(&mut self, name: &str, a: &Value, b: &Value) -> Value {
        let args = cat!(a.code, " ", b.code);
        let code = match name {
            "eq" => self.same_text(&args),
            "ne" => cat!("(i32.eqz ", self.same_text(&args), ")"),
            _ => cat!("(i32.", name, "_s ", self.builtin("compare", &args), " (i32.const 0))"),
        };
        Value { code, ty: Type::Bool }
    }

    fn same_text(&mut self, args: &str) -> String {
        self.strings.compares = true;
        self.builtin("equals", "");
        cat!("(call $text.same ", args, ")")
    }

    pub fn text_length(&mut self, s: &Value) -> Value {
        Value { code: self.builtin("length", &s.code), ty: Type::I32 }
    }

    /// `s.charCodeAt(i)` and `s.substring(from, to)`.
    pub fn text_method(&mut self, e: &'a CallExpression<'a>, s: &Value, name: &str) -> Res<Value> {
        let (builtin, count, ty) = match name {
            "charCodeAt" => ("charCodeAt", 1, Type::I32),
            "substring" => ("substring", 2, Type::Str),
            _ => return self.fail(e.span, format!("{name} of a string is not in the subset: length, charCodeAt and substring are")),
        };
        let mut args = vec![s.code.clone()];
        // to the end, which is where the builtin stops
        let to_end = name == "substring" && e.arguments.len() == 1;
        args.extend(self.arg_list(e.span, std::iter::repeat_n(&Type::I32, if to_end { 1 } else { count }), &e.arguments)?);
        if to_end {
            // no string is longer; -1, the largest without a sign, is read with one by JavaScriptCore (Safari 27.4, Bun 1.5.0), which then gives ""
            args.push("(i32.const 0x7fffffff)".into());
        }
        Ok(Value { code: self.builtin(builtin, &args.join(" ")), ty })
    }

    /// `String.fromCharCode(c)`.
    pub fn call_string(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Value> {
        if name != "fromCharCode" {
            return self.fail(e.span, format!("String.{name} is not in the subset"));
        }
        let args = self.args(e.span, [&Type::I32].into_iter(), &e.arguments)?;
        Ok(Value { code: self.builtin("fromCharCode", &args), ty: Type::Str })
    }

    /// `fromCharCodeArray(a, from, to)` and `intoCharCodeArray(s, a, at)`, of a `u16[]`.
    pub fn call_chars(&mut self, e: &'a CallExpression<'a>, name: &str) -> Res<Option<Value>> {
        let chars = Type::Array(Rc::new(Elem { ty: Type::I32, pack: Some(Pack { bits: 16, signed: false }), outer: None, readonly: false }));
        let (builtin, params, ty) = match name {
            "fromCharCodeArray" => ("fromCharCodeArray", [&chars, &Type::I32, &Type::I32], Type::Str),
            "intoCharCodeArray" => ("intoCharCodeArray", [&Type::Str, &chars, &Type::I32], Type::I32),
            _ => return Ok(None),
        };
        let args = self.args(e.span, params.into_iter(), &e.arguments)?;
        Ok(Some(Value { code: self.builtin(builtin, &args), ty }))
    }

    pub fn string_imports(&self) -> Vec<String> {
        let builtins = self.strings.builtins.iter().map(|(name, ty)| cat!("(import \"wasm:js-string\" \"", name, "\" (func $js-string.", name, " ", ty, "))"));
        builtins.chain(self.strings.literals.iter().enumerate().map(|(n, l)| format!("(import \"\" \"{}\" (global $text.{n} (ref extern)))", quoted(l)))).collect()
    }

    /// For `--meta`: the module and the functions that a page without the builtins gives, and the module of the texts.
    pub fn strings_meta(&self) -> String {
        if self.strings.builtins.is_empty() && self.strings.literals.is_empty() {
            return "null".into();
        }
        let names: Vec<_> = self.strings.builtins.iter().map(|b| cat!("\"", b.0, "\"")).collect();
        format!("{{ \"builtins\": \"js-string\", \"functions\": [{}], \"constants\": \"\" }}", names.join(", "))
    }

    pub fn text_same(&self) -> Option<&'static str> {
        self.strings.compares.then_some(TEXT_SAME)
    }

    pub fn i32_text(&mut self) -> Option<String> {
        let array = if self.strings.writes_i32 { self.chars() } else { return None };
        Some(I32_TEXT.replace("ARR", &array[1..]))
    }
}

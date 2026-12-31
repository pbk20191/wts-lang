//! `--meta <file>`: what the one who loads the module has to know and the binary does not say, as JSON (docs/language.md, section 22).
//! A Wasm function that waits looks like any other; a `bool` is an i32, a class a struct among others; a default is given by the
//! callers in the module, so that JavaScript which leaves the argument out gives 0. Nothing of this changes the module.

use oxc_ast::ast::Expression;

use crate::compiler::Compiler;
use crate::constants::Number;
use crate::failure::quoted;
use crate::jspi::is_async;
use crate::outside::From;
use crate::source::Res;
use crate::syntax::strip;
use crate::types::{Signature, Type};

/// Of the form of the file: one more where what was there means something else.
const VERSION: u32 = 1;

/// The names under which something comes in or goes out.
pub enum Border<'b> {
    In(&'b From<'b>),
    Out(&'b str),
}

impl Border<'_> {
    pub fn line(&self, kind: &str, rest: &str) -> (bool, String) {
        let name = match self {
            Border::In(from) => format!("\"module\": {}, \"name\": {}", quoted(from.module), quoted(from.name)),
            Border::Out(name) => format!("\"name\": {}", quoted(name)),
        };
        (matches!(self, Border::In(_)), format!("{{ {name}, \"kind\": \"{kind}\"{rest} }}"))
    }
}

impl<'a> Compiler<'a> {
    /// The file. Asked for when the module is written.
    pub fn meta(&mut self) -> Res<String> {
        let mut lines = Vec::new();
        for n in 0..self.functions.len() {
            let f = &self.functions[n];
            let (name, from, decl) = (f.name.clone(), f.from.clone(), f.decl);
            if self.whens.functions.get(&name).is_some_and(|w| !crate::features::on(w)) {
                continue;
            }
            let own = f.exported.map(str::to_string).or((self.export_all && !f.generic && f.from.is_none()).then(|| name.to_string()));
            let border = match (&from, &own) {
                (Some(from), _) => Border::In(from),
                (None, Some(name)) => Border::Out(name),
                (None, None) => continue,
            };
            let waits = if is_async(decl) { ", \"async\": true" } else { "" };
            let rest = format!("{}{waits}", self.meta_function(n)?);
            lines.push(border.line("function", &rest));
        }
        lines.extend(self.module_meta());
        let (come, go): (Vec<_>, Vec<_>) = lines.into_iter().partition(|l| l.0);
        let list = |lines: Vec<(bool, String)>| if lines.is_empty() { "[]".to_string() } else { format!("[\n    {}\n  ]", lines.into_iter().map(|l| l.1).collect::<Vec<_>>().join(",\n    ")) };
        let features: Vec<_> = crate::features::named().iter().map(|f| quoted(f)).collect();
        Ok(format!(
            "{{\n  \"version\": {VERSION},\n  \"features\": [{}],\n  \"strings\": {},\n  \"imports\": {},\n  \"exports\": {}\n}}\n",
            features.join(", "),
            self.strings_meta(),
            list(come),
            list(go)
        ))
    }

    fn meta_function(&mut self, f: usize) -> Res<String> {
        let (params, ret) = (self.functions[f].params.clone(), self.functions[f].ret.clone());
        let mut out = Vec::new();
        for p in params.iter() {
            let default = match p.default {
                Some(d) => format!(", \"default\": {}", self.meta_constant(d, &p.ty)?),
                None => String::new(),
            };
            out.push(format!("{{ \"name\": {}, {}{default} }}", quoted(p.name), self.meta_typed(&p.ty)));
        }
        Ok(format!(", \"params\": [{}], \"result\": {{ {} }}", out.join(", "), self.meta_typed(&ret)))
    }

    /// `"type": "bool", "wasm": "i32"`: as the source has it, and as the binary does.
    pub fn meta_typed(&mut self, ty: &Type) -> String {
        let shown = quoted(&self.meta_type(ty));
        let wasm = match ty {
            Type::Void | Type::Never => return format!("\"type\": {shown}"),
            Type::Tuple(of) => of.iter().map(|t| self.types.wasm(t)).collect::<Vec<_>>().join(" "),
            t => self.types.wasm(t).to_string(),
        };
        format!("\"type\": {shown}, \"wasm\": {}", quoted(&wasm))
    }

    fn meta_type(&mut self, ty: &Type) -> String {
        match ty {
            Type::Maybe(t) | Type::Opt(t) => match &**t {
                Type::Bare(_) => format!("({}) | null", self.meta_type(t)),
                _ => format!("{} | null", self.meta_type(t)),
            },
            Type::Fn(s) => format!("Closure<{}>", self.meta_signature(s)),
            Type::Bare(s) => self.meta_signature(s),
            Type::Array(e) => match e.pack {
                Some(p) => format!("{}{}[]", if p.signed { 'i' } else { 'u' }, p.bits),
                None if matches!(e.ty, Type::Maybe(_) | Type::Opt(_) | Type::Bare(_)) => format!("({})[]", self.meta_type(&e.ty)),
                None => format!("{}[]", self.meta_type(&e.ty)),
            },
            Type::Tuple(of) => format!("[{}]", of.iter().map(|t| self.meta_type(t)).collect::<Vec<_>>().join(", ")),
            Type::Extern => "externref".into(),
            t => self.types.show(t),
        }
    }

    fn meta_signature(&mut self, s: &Signature) -> String {
        let params: Vec<_> = s.params.iter().enumerate().map(|(n, p)| format!("p{n}: {}", self.meta_type(p))).collect();
        format!("({}) => {}", params.join(", "), self.meta_type(&s.ret))
    }

    /// The value of a default. What JSON has no number for (an i64, NaN, Infinity) is a text of it.
    fn meta_constant(&mut self, e: &'a Expression<'a>, ty: &Type) -> Res<String> {
        let real = |v: f64| if v.is_finite() { format!("{v:?}") } else { quoted(&v.to_string().replace("inf", "Infinity")) };
        Ok(match strip(e) {
            Expression::NullLiteral(_) => "null".into(),
            Expression::StringLiteral(s) => match s.value.as_str() {
                Some(text) => quoted(text),
                None => return self.fail(s.span, "a default with half of a pair of UTF-16 has no place in the file of --meta"),
            },
            _ => match self.constant(e, Some(ty))? {
                Number::I32(n) => n.to_string(),
                Number::I64(n) => quoted(&n.to_string()),
                Number::F32(n) => real(f64::from(n)),
                Number::F64(n) => real(n),
                Number::Bool(b) => b.to_string(),
            },
        })
    }
}

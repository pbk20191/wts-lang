//! What the build says: the features of Wasm that the module may use (`--features=threads,multiMemory`) and its own settings
//! (`--define NAME=value`). A source reads them as `$wts.feature.threads` and `$wts.define.NAME`: constants, so that `if ($wts.feature.x)` keeps
//! one side and the other is not translated. `When<"x", T>` is a thing that is there with the feature only (rules: docs/language.md).
//!
//! What every engine that has Wasm GC also has is no feature: it is always there (the table in docs/language.md).

use std::collections::BTreeSet;
use std::rc::Rc;

use oxc_ast::ast::*;
use oxc_span::Span;

use crate::compiler::{Compiler, Value};
use crate::constants::Number;
use crate::fx::HashMap;
use crate::setting;
use crate::source::Res;
use crate::types::{ClassId, Type};

/// Name, how Binaryen is told, whether it needs a host that is JavaScript.
pub const ALL: &[(&str, &str, bool)] = &[
    ("exceptions", "--enable-exception-handling", false),
    ("exceptionsLegacy", "--enable-exception-handling", false),
    ("jsString", "--enable-strings", true),
    ("jsStringImports", "", true),
    ("jspi", "", true),
    ("memory64", "--enable-memory64", false),
    ("multiMemory", "--enable-multimemory", false),
    ("relaxedSimd", "--enable-relaxed-simd", false),
    ("threads", "", false),
];

/// Always given to Binaryen: what is built in. `--enable-threads` is among them for the atomic instructions, which take any memory.
pub const BUILT_IN: &[&str] = &[
    "--enable-gc",
    "--enable-reference-types",
    "--enable-bulk-memory",
    "--enable-nontrapping-float-to-int",
    "--enable-sign-ext",
    "--enable-mutable-globals",
    "--enable-multivalue",
    "--enable-simd",
    "--enable-tail-call",
    "--enable-extended-const",
    "--enable-threads",
];

const NOT_TOGETHER: &[(&str, &str)] = &[("exceptions", "exceptionsLegacy"), ("jsString", "jsStringImports")];

/// What `$wts.define.NAME` is.
#[derive(Clone, Debug, PartialEq)]
pub enum Define {
    Bool(bool),
    I32(i32),
    F64(f64),
    Text(String),
}

impl From<bool> for Define {
    fn from(value: bool) -> Define {
        Define::Bool(value)
    }
}

impl From<i32> for Define {
    fn from(value: i32) -> Define {
        Define::I32(value)
    }
}

impl From<f64> for Define {
    fn from(value: f64) -> Define {
        Define::F64(value)
    }
}

impl From<&str> for Define {
    fn from(value: &str) -> Define {
        Define::Text(value.into())
    }
}

/// The features and the bools of `--define` that a reading of the sides the build does not take has in place of the build's
/// (compiler.rs, check_unbuilt): the build's with one of them the other way. None: the build's own.
/// Of each thread: the readings of [check_unbuilt] may run side by side, each in a thread of its own.
type Other = Option<(Vec<&'static str>, Vec<String>)>;
thread_local! {
    static OTHER: std::cell::RefCell<Other> = const { std::cell::RefCell::new(None) };
    /// The features and the bools of the build that the sources ask about (`$wts.feature.x`, `When<"define.NAME", T>`): `x`,
    /// `define.NAME`. Of each thread, as [OTHER].
    static ASKED: std::cell::RefCell<BTreeSet<String>> = const { std::cell::RefCell::new(BTreeSet::new()) };
}

fn asked(part: &str) {
    ASKED.with_borrow_mut(|all| {
        if !all.contains(part) {
            all.insert(part.to_string());
        }
    });
}

/// Forgets what earlier builds asked about: the next build of the same process (wtsc lsp-worker) asks anew.
pub fn forget_asked() {
    ASKED.with_borrow_mut(BTreeSet::clear);
}

/// What the sources have asked about so far, in any reading of this thread.
pub fn all_asked() -> Vec<String> {
    ASKED.with_borrow(|all| all.iter().cloned().collect())
}

/// The build with [part] the other way: the features (one that cannot be with it goes), the bools of --define that are turned, and
/// how it is said. None: [part] is a value of --define that is no bool, or none.
pub fn turned(part: &str) -> Option<(Vec<&'static str>, Vec<String>, String)> {
    if let Some(name) = part.strip_prefix("define.") {
        let Some(Define::Bool(b)) = define(name) else { return None };
        return Some((named(), vec![name.to_string()], format!("--define {name}={}", !b)));
    }
    let feature = known(part)?;
    let mut features = named();
    if features.contains(&feature) {
        features.retain(|f| *f != feature);
        return Some((features, Vec::new(), format!("--features=-{feature}")));
    }
    for (a, b) in NOT_TOGETHER {
        let other = if *a == feature {
            b
        } else if *b == feature {
            a
        } else {
            continue;
        };
        features.retain(|f| f != other);
    }
    features.push(feature);
    Some((features, Vec::new(), format!("--features=+{feature}")))
}

/// Reads with [other] in place of the build's features and bools (see [turned]); None: the build's again.
pub fn read_as(other: Option<(Vec<&'static str>, Vec<String>)>) {
    OTHER.set(other);
}

/// Whether the reading of this thread has [feature]: the build's features, or those of [read_as].
pub fn has(feature: &str) -> bool {
    OTHER.with_borrow(|other| match other {
        Some((features, _)) => features.contains(&feature),
        None => setting::of(|s| s.features.contains(&feature)),
    })
}

/// `multi-memory` and `multiMemory` are one name.
pub fn known(name: &str) -> Option<&'static str> {
    let mut camel = String::new();
    let mut up = false;
    for c in name.chars() {
        match c {
            '-' => up = true,
            c if up => {
                camel.push(c.to_ascii_uppercase());
                up = false;
            }
            c => camel.push(c),
        }
    }
    ALL.iter().map(|f| f.0).find(|f| *f == camel)
}

pub fn names() -> String {
    ALL.iter().map(|f| f.0).collect::<Vec<_>>().join(", ")
}

/// Whether a condition holds in this build. A condition is the name of a feature (`threads`), `define.NAME` (a bool of the
/// build), either with `!` before it (`Unless`), or several joined by `&` (a `When` in a `When`).
pub fn on(condition: &str) -> bool {
    condition.split('&').all(|part| {
        let (not, part) = part.strip_prefix('!').map_or((false, part), |p| (true, p));
        let holds = match part.strip_prefix("define.") {
            Some(name) => matches!(define(name), Some(Define::Bool(true))),
            None => has(part),
        };
        holds != not
    })
}

/// A condition as a text that lives as long as the program: there are few, and each is kept once.
fn kept(condition: String) -> &'static str {
    static KEPT: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut all = KEPT.lock().expect("no other thread fails with it");
    if let Some(found) = all.iter().find(|k| **k == condition) {
        return found;
    }
    let made: &'static str = Box::leak(condition.into_boxed_str());
    all.push(made);
    made
}

/// How a source asks for one part of a condition: `$wts.feature.x`, `!$wts.define.NAME`.
fn guard_text(part: &str) -> String {
    let (not, part) = part.strip_prefix('!').map_or(("", part), |p| ("!", p));
    match part.strip_prefix("define.") {
        Some(name) => format!("{not}$wts.define.{name}"),
        None => format!("{not}$wts.feature.{part}"),
    }
}

/// What the build says of [name]: --define, turned where this reading has it so ([read_as]).
pub fn define(name: &str) -> Option<Define> {
    let said = setting::of(|s| s.defines.iter().find(|d| d.0 == name).map(|d| d.1.clone()));
    let turned = OTHER.with_borrow(|other| other.as_ref().is_some_and(|(_, bools)| bools.iter().any(|b| b == name)));
    match said {
        Some(Define::Bool(b)) if turned => Some(Define::Bool(!b)),
        _ => said,
    }
}

/// `a,b`: these and no others. `+a,-b`: the ones before, with a and without b.
pub fn read_features(into: &mut Vec<&'static str>, list: &str) -> Result<(), String> {
    let parts: Vec<_> = list.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
    if !parts.iter().any(|p| p.starts_with(['+', '-'])) {
        into.clear();
    }
    for part in parts {
        let (add, name) = match part.strip_prefix('-') {
            Some(name) => (false, name),
            None => (true, part.strip_prefix('+').unwrap_or(part)),
        };
        let Some(feature) = known(name) else { return Err(format!("--features: no feature {name} (there are: {})", names())) };
        into.retain(|f| *f != feature);
        if add {
            into.push(feature);
        }
    }
    Ok(())
}

pub fn read_define(into: &mut Vec<(String, Define)>, text: &str) -> Result<(), String> {
    let (name, value) = text.split_once('=').unwrap_or((text, "true"));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(format!("--define {text}: NAME=value, the name of letters, digits and _"));
    }
    let value = match value {
        "true" => Define::Bool(true),
        "false" => Define::Bool(false),
        v => match (v.parse::<i32>(), v.parse::<f64>()) {
            (Ok(n), _) => Define::I32(n),
            (_, Ok(n)) if v.contains(['.', 'e', 'E']) || v.ends_with("inity") || v == "NaN" => Define::F64(n),
            _ => Define::Text(v.trim_matches(|c| c == '"' || c == '\'').to_string()),
        },
    };
    into.retain(|d| d.0 != name);
    into.push((name.to_string(), value));
    Ok(())
}

/// Whether `features` may be named together.
pub fn together(features: &[&str]) -> Result<(), String> {
    for (a, b) in NOT_TOGETHER {
        if features.contains(a) && features.contains(b) {
            return Err(format!("--features: {a} and {b} are two forms of one thing: one of them"));
        }
    }
    Ok(())
}

/// The features and settings of the builds of this thread from here on.
pub fn set(mut features: Vec<&'static str>, defines: Vec<(String, Define)>) -> Result<(), String> {
    together(&features)?;
    features.sort_unstable();
    setting::change(|s| (s.features, s.defines) = (features, defines));
    Ok(())
}

/// The features that the build names.
pub fn named() -> Vec<&'static str> {
    setting::of(|s| s.features.clone())
}

/// What Binaryen is given for a module of this build: the list written out, never `--all-features`.
pub fn binaryen() -> String {
    let mut flags: Vec<&str> = BUILT_IN.to_vec();
    for (name, flag, _) in ALL {
        if on(name) && !flag.is_empty() && !flags.contains(flag) {
            flags.push(flag);
        }
    }
    flags.join(" ")
}

/// The things that are there with a feature only (`When<"f", T>`), by what they are.
#[derive(Default)]
pub struct Whens {
    pub fields: HashMap<(ClassId, String), &'static str>,
    pub globals: HashMap<Rc<str>, &'static str>,
    pub functions: HashMap<Rc<str>, &'static str>,
    /// Methods, by the class that declares them.
    pub methods: HashMap<(ClassId, String), &'static str>,
}

const PREDICATES: &[&str] = &["isInteger", "isFloat", "isReference", "isNullable", "sizeof", "typeId"];

fn dollar<'a>(e: &'a Expression<'a>) -> Option<(&'a str, &'a str, Span)> {
    let Expression::StaticMemberExpression(m) = e else { return None };
    // $wts.feature.x and $wts.define.NAME: all that the compiler gives is under the one name $wts
    let Expression::StaticMemberExpression(of) = &m.object else { return None };
    let Expression::Identifier(object) = &of.object else { return None };
    if object.name != "$wts" {
        return None;
    }
    let kind = match of.property.name.as_str() {
        "feature" => "$feature",
        "define" => "$define",
        _ => return None,
    };
    Some((kind, m.property.name.as_str(), m.span))
}

/// What the build alone says of [test]: `$wts.feature.x`, a `$wts.define.NAME` that is a bool or compared with a text, with `!`, `&&`, `||`.
pub fn known_bool<'a>(test: &'a Expression<'a>) -> Option<bool> {
    match crate::syntax::strip(test) {
        Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => known_bool(&u.argument).map(|b| !b),
        Expression::LogicalExpression(l) => match (l.operator, known_bool(&l.left), known_bool(&l.right)) {
            (LogicalOperator::And, Some(false), _) | (LogicalOperator::And, _, Some(false)) => Some(false),
            (LogicalOperator::And, Some(true), Some(true)) => Some(true),
            (LogicalOperator::Or, Some(true), _) | (LogicalOperator::Or, _, Some(true)) => Some(true),
            (LogicalOperator::Or, Some(false), Some(false)) => Some(false),
            _ => None,
        },
        e => match dollar(e) {
            Some(("$feature", name, _)) => known(name).filter(|f| *f == name).inspect(|f| asked(f)).map(on),
            Some((_, name, _)) => match define(name).inspect(|_| asked(&format!("define.{name}"))) {
                Some(Define::Bool(b)) => Some(b),
                _ => None,
            },
            None => Compiler::build_compares(e),
        },
    }
}

/// What `typeId` numbers beside the classes, each at its number; the classes come after them.
pub const TYPES: [&str; 16] = ["", "i32", "i64", "f32", "f64", "bool", "string", "externref", "unknown", "v128", "i31", "exnref", "", "", "", ""];

impl<'a> Compiler<'a> {
    /// `When<"threads", T>` at the top of [annotation]: the feature.
    pub fn when_of(&self, annotation: Option<&'a TSTypeAnnotation<'a>>) -> Res<Option<&'static str>> {
        match annotation {
            Some(a) => self.when_in(&a.type_annotation),
            None => Ok(None),
        }
    }

    pub fn when_in_reference(&self, r: &'a TSTypeReference<'a>) -> Res<bool> {
        Ok(self.when_reference(r)?.is_some())
    }

    pub fn when_in(&self, ty: &'a TSType<'a>) -> Res<Option<&'static str>> {
        let TSType::TSTypeReference(r) = ty else { return Ok(None) };
        self.when_reference(r)
    }

    fn when_reference(&self, r: &'a TSTypeReference<'a>) -> Res<Option<&'static str>> {
        let TSTypeName::IdentifierReference(name) = &r.type_name else { return Ok(None) };
        let word = name.name.as_str();
        if (word != "When" && word != "Unless") || self.unique(word, r.span).is_some() {
            return Ok(None);
        }
        const HOW: &str = "<\"feature.x\", T> or <\"define.NAME\", T>: a feature or a bool of the build (--define NAME=true), and a type";
        let (key, inner) = match r.type_arguments.as_ref().map(|t| t.params.as_slice()) {
            Some([TSType::TSLiteralType(l), inner]) => match &l.literal {
                TSLiteral::StringLiteral(s) => match s.value.as_str() {
                    Some(key) => (key, inner),
                    None => return self.fail(r.span, format!("{word}{HOW}")),
                },
                _ => return self.fail(r.span, format!("{word}{HOW}")),
            },
            _ => return self.fail(r.span, format!("{word}{HOW}")),
        };
        let part = if let Some(feature) = key.strip_prefix("feature.") {
            match known(feature) {
                Some(f) => f.to_string(),
                None => return self.fail(r.span, format!("no feature {feature} (there are: {})", names())),
            }
        } else if let Some(name) = key.strip_prefix("define.") {
            match define(name) {
                Some(Define::Bool(_)) => key.to_string(),
                Some(_) => return self.fail(r.span, format!("{name} of the build is no bool: a condition is true or false (in a source: if ($wts.define.{name} == ..))")),
                None => return self.fail(r.span, format!("the build says nothing of {name}: --define {name}=true or {name}=false")),
            }
        } else {
            return self.fail(r.span, format!("{word}{HOW}"));
        };
        asked(&part);
        let part = if word == "Unless" { format!("!{part}") } else { part };
        // a condition in a condition: both
        Ok(Some(kept(match self.when_in(inner)? {
            Some(more) => format!("{part}&{more}"),
            None => part,
        })))
    }

    /// The feature that a function is there with: one of its parameters or its result is a `When`.
    pub fn when_of_function(&self, f: &'a Function<'a>) -> Res<Option<&'static str>> {
        let mut found = self.when_of(f.return_type.as_deref())?;
        for p in &f.params.items {
            let own = self.when_of(p.type_annotation.as_deref())?;
            if let (Some(a), Some(b)) = (found, own)
                && a != b
            {
                return self.fail(p.span, format!("the function is there with {a} and with {b}: one feature a function"));
            }
            found = found.or(own);
        }
        Ok(found)
    }

    /// [what] is in the build only with one of `features`.
    pub fn needs_feature(&self, features: &[&str], what: &str, at: Span) -> Res<()> {
        if features.iter().any(|f| on(f)) {
            return Ok(());
        }
        self.fail(at, format!("{what} needs the feature {}: --features=+{}", features.join(" or "), features[0]))
    }

    pub fn when_guard(&self, feature: &'static str, what: &str, at: Span) -> Res<()> {
        self.check_guard(feature, what, at)
    }

    fn check_guard(&self, feature: &'static str, what: &str, at: Span) -> Res<()> {
        let Some(missing) = feature.split('&').find(|part| !self.guards.contains(part)) else { return Ok(()) };
        if missing != feature || missing.starts_with('!') || missing.starts_with("define.") {
            let all: Vec<_> = feature.split('&').map(guard_text).collect();
            return self.fail(at, format!("{what} is there only where {} holds: it is used inside `if ({})`, or the other side of its opposite", guard_text(missing), all.join(" && ")));
        }
        self.fail(at, format!("{what} is there with the feature {feature} only: it is used inside `if ($wts.feature.{feature})`, or in a function that has a When<\"feature.{feature}\", ..> itself"))
    }

    pub fn when_field(&self, object: &Type, name: &str, at: Span) -> Res<()> {
        let Type::Ref(class) = object else { return Ok(()) };
        if self.whens.fields.is_empty() {
            return Ok(());
        }
        match self.bases(class.id).find_map(|c| self.whens.fields.get(&(c, name.to_string()))) {
            Some(f) => self.check_guard(f, &format!("{}.{name}", class.name), at),
            None => Ok(()),
        }
    }

    pub fn when_global(&self, name: &str, at: Span) -> Res<()> {
        if self.whens.globals.is_empty() {
            return Ok(());
        }
        match self.unique(name, at).and_then(|n| self.whens.globals.get(&n)) {
            Some(f) => self.check_guard(f, name, at),
            None => Ok(()),
        }
    }

    /// The method [name] of [class] or of one of its bases, where it is there with a feature only.
    pub fn when_method(&self, class: ClassId, name: &str) -> Option<&'static str> {
        if self.whens.methods.is_empty() {
            return None;
        }
        self.bases(class).find_map(|c| self.whens.methods.get(&(c, name.to_string())).copied())
    }

    /// `C.x` and `C.f()` of statics that are there with a feature only.
    pub fn when_static(&self, whole: &str, at: Span) -> Res<()> {
        match self.whens.globals.get(whole).or_else(|| self.whens.functions.get(whole)) {
            Some(f) => self.check_guard(f, &whole.replace("::", "."), at),
            None => Ok(()),
        }
    }

    pub fn when_function(&self, name: &str, at: Span) -> Res<()> {
        match self.whens.functions.get(name) {
            Some(f) => self.check_guard(f, &format!("{name}()"), at),
            None => Ok(()),
        }
    }

    /// The features that hold where [test] does (or does not): `$wts.feature.a && $wts.feature.b`, `!$wts.feature.a`.
    fn asserted_features(test: &'a Expression<'a>, holds: bool, out: &mut Vec<&'static str>) {
        match crate::syntax::strip(test) {
            Expression::UnaryExpression(u) if u.operator == UnaryOperator::LogicalNot => Self::asserted_features(&u.argument, !holds, out),
            Expression::LogicalExpression(l) if (l.operator == LogicalOperator::And) == holds && l.operator != LogicalOperator::Coalesce => {
                Self::asserted_features(&l.left, holds, out);
                Self::asserted_features(&l.right, holds, out);
            }
            e => {
                let part = match dollar(e) {
                    Some(("$feature", name, _)) => known(name).map(str::to_string),
                    Some((_, name, _)) => Some(format!("define.{name}")),
                    None => None,
                };
                if let Some(part) = part {
                    out.push(kept(if holds { part } else { format!("!{part}") }));
                }
            }
        }
    }

    /// [body], where [test] is known to hold (or not): what is there with a feature that the test names may be used in it.
    pub fn guarded<T>(&mut self, test: &'a Expression<'a>, holds: bool, body: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        let before = self.guards.len();
        let mut found = Vec::new();
        Self::asserted_features(test, holds, &mut found);
        self.guards.extend(found);
        let out = body(self);
        self.guards.truncate(before);
        out
    }

    /// `$wts.feature.x` and `$wts.define.NAME` that are a number or a bool; `Ok(None)`: something else.
    pub fn build_number(&mut self, e: &'a Expression<'a>) -> Res<Option<Number>> {
        let Some((object, name, at)) = dollar(e) else { return Ok(None) };
        if object == "$feature" {
            return match known(name) {
                Some(f) if f == name => Ok(Some(Number::Bool(on(f)))),
                _ => self.fail(at, format!("no feature {name} (there are: {})", names())),
            };
        }
        match define(name) {
            Some(Define::Bool(b)) => Ok(Some(Number::Bool(b))),
            Some(Define::I32(n)) => Ok(Some(Number::I32(n))),
            Some(Define::F64(n)) => Ok(Some(Number::F64(n))),
            Some(Define::Text(_)) => Ok(None),
            None => self.fail(at, format!("$wts.define.{name}: the build does not say it (--define {name}=value)")),
        }
    }

    /// The text of `$wts.define.NAME`.
    pub fn build_text(e: &'a Expression<'a>) -> Option<String> {
        match dollar(crate::syntax::strip(e)) {
            Some(("$define", name, _)) => match define(name) {
                Some(Define::Text(t)) => Some(t),
                _ => None,
            },
            _ => None,
        }
    }

    /// `$wts.define.MODE === "fast"`: known here.
    pub fn build_compares(test: &'a Expression<'a>) -> Option<bool> {
        let Expression::BinaryExpression(b) = crate::syntax::strip(test) else { return None };
        let equal = match b.operator {
            BinaryOperator::StrictEquality => true,
            BinaryOperator::StrictInequality => false,
            _ => return None,
        };
        let text = |e: &'a Expression<'a>| match crate::syntax::strip(e) {
            Expression::StringLiteral(s) => s.value.as_str().map(String::from),
            e => Self::build_text(e),
        };
        if Self::build_text(&b.left).is_none() && Self::build_text(&b.right).is_none() {
            return None;
        }
        Some((text(&b.left)? == text(&b.right)?) == equal)
    }

    /// Whether [e] is of the build alone: `$wts.define.MODE`, `$wts.feature.x`, a type predicate.
    pub fn is_of_build(e: &'a Expression<'a>) -> bool {
        let e = crate::syntax::strip(e);
        dollar(e).is_some() || matches!(e, Expression::CallExpression(c) if matches!(&c.callee, Expression::Identifier(f) if PREDICATES.contains(&f.name.as_str())))
    }

    /// `$wts.define.NAME` where a value stands.
    pub fn build_value(&mut self, e: &'a Expression<'a>) -> Res<Option<Value>> {
        let Some((_, _, at)) = dollar(e) else { return Ok(None) };
        if let Some(text) = Self::build_text(e) {
            return self.literal_text(Some(&text), at).map(Some);
        }
        Ok(self.build_number(e)?.map(Number::value))
    }

    /// `isInteger<T>()`, `sizeof<T>()` ..: what is known of a type, in a generic function of each of its copies.
    pub fn type_predicate(&mut self, c: &'a CallExpression<'a>) -> Res<Option<Number>> {
        let Expression::Identifier(f) = &c.callee else { return Ok(None) };
        let name = f.name.as_str();
        if !PREDICATES.contains(&name) || self.unique(name, f.span).is_some() {
            return Ok(None);
        }
        let ty = match (c.type_arguments.as_ref().map(|t| t.params.as_slice()), c.arguments.is_empty()) {
            (Some([ty]), true) => ty,
            _ => return self.fail(c.span, format!("{name}<T>(): one type and no argument")),
        };
        let ty = self.type_of(ty)?;
        Ok(Some(match name {
            "isInteger" => Number::Bool(ty.is_whole()),
            "isFloat" => Number::Bool(matches!(ty, Type::F32 | Type::F64)),
            "isReference" => Number::Bool(ty.is_reference()),
            "isNullable" => Number::Bool(ty.is_reference() || ty.is_maybe()),
            "sizeof" => Number::I32(match ty {
                Type::I32 | Type::F32 | Type::Bool => 4,
                Type::I64 | Type::F64 => 8,
                Type::V128 => 16,
                _ => {
                    let shown = self.types.show(&ty);
                    return self.fail(c.span, format!("sizeof<{shown}>(): a number, a bool or a v128 has a size in bytes"));
                }
            }),
            // within one module: a class has the number that this build gives it, also one that is one Wasm type with another (it goes by
            // the name that is written, not by an object); `--names` has the name at that place
            _ => Number::I32(match &ty {
                Type::I32 => 1,
                Type::I64 => 2,
                Type::F32 => 3,
                Type::F64 => 4,
                Type::Bool => 5,
                Type::Str => 6,
                Type::Extern => 7,
                Type::Thrown => 8,
                Type::V128 => 9,
                Type::I31 => 10,
                Type::Exn => 11,
                // the number is the place of the class in this module; in a build by modules, one made from its file and name, as each
                // module would number the classes its own way (units.rs)
                Type::Ref(class) | Type::Interface(class) | Type::View(class) if self.units.is_some() => self.unit_type_id(class),
                Type::Ref(class) | Type::Interface(class) | Type::View(class) => (TYPES.len() + class.id) as i32,
                _ => {
                    let shown = self.types.show(&ty);
                    return self.fail(c.span, format!("typeId<{shown}>(): a number, bool, string, externref, unknown, v128, i31, exnref or a class has one"));
                }
            }),
        }))
    }
}

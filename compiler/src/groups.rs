//! The type section: minimal recursion groups, in a canonical order (docs/module.md, "Which types are the same in every module").
//!
//! Wasm compares types by structure, a recursion group at a time. Every type of the module is therefore written in the smallest
//! group that can hold it: the strongly connected component of the graph of references (fields, elements, parameters, results,
//! declared supertypes). A type that reaches itself by no way stands alone, without `rec`. Groups come dependencies first.
//!
//! Inside a group the order is found from the structure alone, so that two modules that declare the same classes under other
//! names, or in another order, write the same group:
//!
//! 1. Each member gets a key: its text with the names of fields taken out, the members of the group written `@`, and what is
//!    outside the group written as the canonical name of that type (a hash of its own group and its place there). The keys are
//!    refined by the keys of what a member refers to, in the order of the references, until nothing changes.
//! 2. From each member with the smallest key the group is walked breadth first, references in the order they are written
//!    (the supertype first, then the fields), a subtype never before its supertype.
//! 3. Each walk gives the text of the whole group with its members numbered by that walk. The smallest text is the group.
//!
//! Two walks that give the same text give the same Wasm types, so a tie changes nothing. Names of types and fields are in no key.
//!
//! Two classes of one module that have the same canonical name are one Wasm type. Both are written (two equal definitions are one
//! type), and a test that would have to tell them apart is refused where it is written (`told_apart`).
//!
//! `@distinct class Text` is one that is told apart: a second type stands in its group, a struct that nothing makes, whose fields are
//! drawn from the name of the class (`mark_of`). The group is another than that of any class without it, so the type is; an object has
//! not a byte more, and a module that declares a class of that name and composition `@distinct` too has the same type.

use std::collections::HashMap;
use std::rc::Rc;

use oxc_span::Span;

use crate::compiler::Compiler;
use crate::source::Res;
use crate::types::{ClassId, ClassRef, Type};

struct Def {
    name: String,
    /// After the name, without the last `)`: `(sub final $A (struct (field $x (mut i32))))`.
    body: String,
    line: String,
}

/// A name in a body: where, and whether it is the name of a field (which is no part of the type).
struct Token {
    from: usize,
    to: usize,
    field: bool,
}

fn parse(line: &str) -> Option<Def> {
    let text = line.trim();
    let rest = text.strip_prefix("(type ")?;
    let (name, body) = rest.split_once(' ')?;
    Some(Def { name: name.to_string(), body: body.strip_suffix(')')?.to_string(), line: text.to_string() })
}

fn tokens(body: &str) -> Vec<Token> {
    let bytes = body.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let from = i;
            while i < bytes.len() && !matches!(bytes[i], b' ' | b'(' | b')' | b'\n') {
                i += 1;
            }
            out.push(Token { from, to: i, field: body[..from].ends_with("(field ") });
        } else {
            i += 1;
        }
    }
    out
}

fn hash(text: &str) -> String {
    let (mut a, mut b) = (0xcbf2_9ce4_8422_2325_u64, 0x8422_2325_cbf2_9ce4_u64);
    for &byte in text.as_bytes() {
        a = (a ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        b = (b ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(29) ^ a;
    }
    format!("{a:016x}{b:016x}")
}

/// The end of the name of the type beside a `@distinct` class.
const MARK: &str = ".is";

/// The struct that stands beside the `@distinct` class [name]: ten fields, each one of twelve, 35 bits of the name. Should two names
/// ever give one, the classes are one type as without it, and what would tell them apart is refused.
pub fn mark_of(name: &str) -> String {
    let mut n = u64::from_str_radix(&hash(name)[..16], 16).expect("sixteen digits");
    let mut fields = String::new();
    for _ in 0..10 {
        let ty = ["i8", "i16", "i32", "i64", "f32", "f64"][(n % 6) as usize];
        n /= 6;
        fields += &if n % 2 == 0 { format!(" (field {ty})") } else { format!(" (field (mut {ty}))") };
        n /= 2;
    }
    format!("(struct{fields})")
}

/// [body] with the names of fields taken out and each name of a type as [name] says.
fn render(body: &str, toks: &[Token], mut name: impl FnMut(&str) -> String) -> String {
    let (mut out, mut at) = (String::with_capacity(body.len()), 0);
    for t in toks {
        out += &body[at..t.from];
        if t.field {
            at = (t.to + 1).min(body.len());
        } else {
            out += &name(&body[t.from..t.to]);
            at = t.to;
        }
    }
    out + &body[at..]
}

/// The components of the graph, each after those it refers to.
fn components(refs: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = refs.len();
    let (mut index, mut low, mut on) = (vec![usize::MAX; n], vec![0; n], vec![false; n]);
    let (mut stack, mut out, mut next) = (Vec::new(), Vec::new(), 0);
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work = vec![(root, 0usize)];
        while let Some(&(v, edge)) = work.last() {
            if edge == 0 {
                index[v] = next;
                low[v] = next;
                next += 1;
                stack.push(v);
                on[v] = true;
            }
            if let Some(&w) = refs[v].get(edge) {
                work.last_mut().expect("it was there").1 += 1;
                if index[w] == usize::MAX {
                    work.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(up, _)) = work.last() {
                low[up] = low[up].min(low[v]);
            }
            if low[v] == index[v] {
                let mut group = Vec::new();
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    group.push(w);
                    if w == v {
                        break;
                    }
                }
                group.sort_unstable();
                out.push(group);
            }
        }
    }
    out
}

/// The section, and the canonical name of each type by its name in the text.
pub fn arrange(alone: &[String], lines: &[String]) -> (String, HashMap<String, String>) {
    let defs: Vec<Def> = lines.iter().filter_map(|l| parse(l)).collect();
    let toks: Vec<Vec<Token>> = defs.iter().map(|d| tokens(&d.body)).collect();
    let ids: HashMap<&str, usize> = defs.iter().enumerate().map(|(i, d)| (d.name.as_str(), i)).collect();
    // what stands alone refers to nothing: its text is its name
    let mut canon: HashMap<String, String> = alone.iter().filter_map(|l| parse(l)).map(|d| (d.name.clone(), format!("#{}.0", hash(&d.body)))).collect();
    let inner = |i: usize| -> Vec<usize> { toks[i].iter().filter(|t| !t.field).filter_map(|t| ids.get(&defs[i].body[t.from..t.to]).copied()).collect() };
    let mut refs: Vec<Vec<usize>> = (0..defs.len()).map(inner).collect();
    // a class and its mark refer to each other in no field, and stand in one group
    for mark in 0..defs.len() {
        if let Some(&class) = defs[mark].name.strip_suffix(MARK).and_then(|n| ids.get(n)) {
            refs[class].push(mark);
            refs[mark].push(class);
        }
    }
    let mut section: String = alone.concat();
    for group in components(&refs) {
        let single = group.len() == 1 && !refs[group[0]].contains(&group[0]);
        let place: HashMap<usize, usize> = group.iter().enumerate().map(|(k, &m)| (m, k)).collect();
        // a name outside the group: its canonical name; one that this text does not define (another module's): itself
        let outside = |canon: &HashMap<String, String>, name: &str| canon.get(name).cloned().unwrap_or_else(|| name.to_string());
        if single {
            let m = group[0];
            let text = render(&defs[m].body, &toks[m], |n| outside(&canon, n));
            canon.insert(defs[m].name.clone(), format!("#{}.0", hash(&text)));
            section += &format!("{}\n", defs[m].line);
            continue;
        }
        // 1. keys, refined by what each refers to inside the group
        let local: Vec<Vec<usize>> = group.iter().map(|&m| refs[m].iter().filter_map(|r| place.get(r).copied()).collect()).collect();
        let mut keys: Vec<String> = group.iter().map(|&m| hash(&render(&defs[m].body, &toks[m], |n| if ids.get(n).is_some_and(|i| place.contains_key(i)) { "@".into() } else { outside(&canon, n) }))).collect();
        let mut kinds = 0;
        for _ in 0..group.len().min(64) {
            let next: Vec<String> = (0..group.len()).map(|k| hash(&format!("{} {}", keys[k], local[k].iter().map(|&r| keys[r].as_str()).collect::<Vec<_>>().join(" ")))).collect();
            let mut distinct: Vec<&String> = next.iter().collect();
            distinct.sort();
            distinct.dedup();
            let count = distinct.len();
            keys = next;
            if count == kinds {
                break;
            }
            kinds = count;
        }
        let least = keys.iter().min().expect("a group has a member").clone();
        // the supertype of each member, where it is in the group
        let above: Vec<Option<usize>> = group
            .iter()
            .map(|&m| {
                let body = &defs[m].body;
                let from = body.strip_prefix("(sub final ").or_else(|| body.strip_prefix("(sub "))?;
                let name = from.split([' ', '(']).next().filter(|n| n.starts_with('$'))?;
                ids.get(name).and_then(|i| place.get(i)).copied()
            })
            .collect();
        // 2. and 3. the walk from each of the least, and the smallest text
        let mut best: Option<(String, Vec<usize>)> = None;
        for root in (0..group.len()).filter(|&k| keys[k] == least) {
            let (mut walk, mut seen) = (vec![root], vec![false; group.len()]);
            seen[root] = true;
            let mut at = 0;
            while at < walk.len() {
                for &r in &local[walk[at]] {
                    if !std::mem::replace(&mut seen[r], true) {
                        walk.push(r);
                    }
                }
                at += 1;
            }
            let (mut order, mut placed) = (Vec::with_capacity(walk.len()), vec![false; group.len()]);
            while order.len() < walk.len() {
                let before = order.len();
                for &k in &walk {
                    if !placed[k] && above[k].is_none_or(|a| placed[a] || a == k) {
                        placed[k] = true;
                        order.push(k);
                    }
                }
                if order.len() == before {
                    break; // supertypes in a ring: the validator says so
                }
            }
            let number: HashMap<usize, usize> = order.iter().enumerate().map(|(at, &k)| (group[k], at)).collect();
            let text: String = order
                .iter()
                .map(|&k| render(&defs[group[k]].body, &toks[group[k]], |n| match ids.get(n).and_then(|i| number.get(i)) {
                    Some(at) => format!("@{at}"),
                    None => outside(&canon, n),
                }) + "\n")
                .collect();
            if best.as_ref().is_none_or(|b| text < b.0) {
                best = Some((text, order));
            }
        }
        let (text, order) = best.expect("a group has a member");
        let id = hash(&text);
        section += "(rec\n";
        for (at, &k) in order.iter().enumerate() {
            canon.insert(defs[group[k]].name.clone(), format!("#{id}.{at}"));
            section += &format!("  {}\n", defs[group[k]].line);
        }
        section += ")\n";
    }
    (section, canon)
}

impl<'a> Compiler<'a> {
    /// The types of the module as they are written: [alone] as they are, the rest in minimal groups.
    pub fn type_section(&mut self, alone: &[String], types: &[String]) -> String {
        let lines: Vec<String> = types.iter().map(String::as_str).filter(|l| l.trim_start().starts_with("(type ")).map(str::to_string).collect();
        arrange(alone, &lines).0
    }

    /// For each class the first by name of those that are the same Wasm type as it. Before the classes hang together: itself.
    pub fn twins(&mut self) -> Rc<[ClassId]> {
        if let Some(known) = &self.module.same {
            return known.clone();
        }
        if self.order.is_empty() {
            return (0..self.classes.len()).collect();
        }
        let all = self.order.clone();
        let mut lines = self.interface_types();
        self.class_types(&all, &mut lines);
        let mut alone = Vec::new();
        self.numbered_types(&mut lines, &mut alone);
        let canon = arrange(&alone, &lines).1;
        let mut first: HashMap<&str, ClassId> = HashMap::new();
        let mut by_name: Vec<ClassId> = (0..self.classes.len()).collect();
        by_name.sort_by(|&a, &b| self.classes[a].me.name.cmp(&self.classes[b].me.name));
        let mut same: Vec<ClassId> = (0..self.classes.len()).collect();
        for class in by_name {
            if let Some(id) = canon.get(&format!("${}", self.classes[class].me.name)) {
                same[class] = *first.entry(id.as_str()).or_insert(class);
            }
        }
        let same: Rc<[ClassId]> = same.into();
        self.module.same = Some(same.clone());
        same
    }

    /// A test for [class] of a value of the type [from]: refused where another class that the value may be is the same Wasm type.
    pub fn told_apart(&mut self, at: Span, from: &Type, class: &ClassRef) -> Res<()> {
        // `wtsc closures` and `nulls` write their own marks, over files that no build has together: this is for the build to say
        if self.needs_base.is_some() {
            return Ok(());
        }
        let same = self.twins();
        for other in (0..self.classes.len()).filter(|&o| o != class.id && same[o] == same[class.id]) {
            let may = match from {
                Type::Thrown => true,
                Type::Ref(known) => self.is_subclass(other, known.id) && !self.is_subclass(known.id, class.id),
                Type::Interface(i) => self.implements(other, i.id),
                _ => false,
            };
            // of one name, and both say it: the same type in two files, as it is in two modules
            let named = |c: ClassId| self.classes[c].decl.id.as_ref().map(|i| i.name.as_str());
            let meant = named(other) == named(class.id) && self.class_says(other, "distinct") && self.class_says(class.id, "distinct");
            if may && !meant && !self.is_unwritten(other) {
                let (a, b) = (&class.name, &self.classes[other].me.name);
                return self.fail(at, format!("{a} and {b} have the same composition and are one type: they cannot be told apart at run time; write @distinct class {a}, or use a tag field"));
            }
        }
        Ok(())
    }
}

/// `wtsc open`: the classes that are extended and the methods that are overridden, and do not say `@open`, are gathered, not refused.
pub static COLLECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
type Found = (std::path::PathBuf, usize, String, String);
static FOUND: std::sync::Mutex<Vec<Found>> = std::sync::Mutex::new(Vec::new());

impl<'a> Compiler<'a> {
    /// Whether the class says `@open`: only then may another extend it, and only then is its Wasm type not final. Said by the
    /// declaration alone, never found from the rest of the program: a type is the same in every module that declares it.
    pub fn is_open(&self, class: ClassId) -> bool {
        // an abstract class is there to be extended
        self.classes[class].decl.r#abstract || self.class_says(class, "open")
    }

    /// The type that stands beside a `@distinct` class.
    pub fn mark(&self, class: ClassId) -> Option<String> {
        let c = &self.classes[class];
        let name = c.decl.id.as_ref()?.name.as_str();
        self.class_says(class, "distinct").then(|| format!("  (type ${}{MARK} {})", c.me.name, mark_of(name)))
    }

    /// `@distinct` stands before a class with objects, and before nothing else.
    pub fn check_distinct(&self, program: &'a oxc_ast::ast::Program<'a>) -> Res<()> {
        let classes: Vec<(u32, &oxc_ast::ast::Class)> = program.body.iter().filter_map(|s| match crate::syntax::top(s) {
            crate::syntax::Top::Class { decl, .. } => Some((oxc_span::GetSpan::span(s).start, decl)),
            _ => None,
        }).collect();
        let Some(file) = self.files.iter().find(|f| std::ptr::eq(f.program, program)) else { return Ok(()) };
        for t in file.tags.iter().filter(|t| t.name == "distinct") {
            let at = Span::new(t.at.0, t.at.1);
            if !classes.iter().any(|(from, c)| t.owner == *from || t.owner == c.span.start) {
                return self.fail(at, "@distinct is for a class: @distinct class Text { .. }");
            }
            if file.tags.iter().any(|v| v.name == "view" && v.owner == t.owner) {
                return self.fail(at, "a view is an address: it has no type at run time that could be told apart");
            }
        }
        Ok(())
    }

    /// Whether [name] stands before the class.
    fn class_says(&self, class: ClassId, name: &str) -> bool {
        self.says(self.classes[class].decl.span, name)
    }

    /// Whether `@name` stands before the declaration at [at], or before its `export`.
    pub fn says(&self, at: Span, name: &str) -> bool {
        let between = |owner: u32| self.src.text[owner as usize..at.start as usize].split_whitespace().all(|word| matches!(word, "export" | "declare") || word.starts_with('@'));
        self.files[self.src.file_at(at)].tags.iter().any(|t| t.name == name && t.owner <= at.start && t.at.1 <= at.start && between(t.owner.min(t.at.0)))
    }

    /// Whether the method (or whatever stands at [at]) says `@open`.
    pub fn says_open(&self, at: Span) -> bool {
        self.files[self.src.file_at(at)].tags.iter().any(|t| t.name == "open" && t.owner == at.start)
    }

    /// The method [name] of [class] is overridden at [at]: only one that says `@open`, or `abstract`.
    pub fn overrides_open(&mut self, class: ClassId, name: &str, at: Span) -> Res<()> {
        let Some(place) = self.classes[class].methods.iter().position(|m| m.name == name && !m.is_virtual) else { return Ok(()) };
        let shown = name.replace(':', " ");
        if COLLECT.load(std::sync::atomic::Ordering::Relaxed) {
            self.found_closed(self.classes[class].methods[place].decl.span, &format!("{}.{shown}", self.classes[class].me.name));
        } else if self.needs_base.is_none() {
            return self.fail(at, format!("{}.{shown} is not open: write @open {shown}(..) there", self.classes[class].me.name));
        }
        self.classes[class].methods[place].is_virtual = true;
        Ok(())
    }

    fn found_closed(&self, span: Span, name: &str) {
        let file = self.src.file_at(span);
        let found = (self.files[file].path.clone(), span.start as usize - self.src.files[file].1, self.src.place(span), name.to_string());
        let mut all = FOUND.lock().expect("one thread");
        if !all.iter().any(|f| f.0 == found.0 && f.1 == found.1) {
            all.push(found);
        }
    }

    /// `class C extends Base`, [at] the name of the base there.
    pub fn extends_open(&mut self, base: ClassId, at: Span) -> Res<()> {
        // `wtsc vobject` goes before `wtsc open`: a base that is not open yet is for that one to say
        if self.needs_base.is_some() || self.is_open(base) || self.foreign.classes.contains_key(&base) || self.foreign_class(base).is_some() {
            return Ok(());
        }
        let name = self.classes[base].decl.id.as_ref().map_or("the base", |i| i.name.as_str());
        if COLLECT.load(std::sync::atomic::Ordering::Relaxed) {
            self.found_closed(self.classes[base].decl.span, name);
            return Ok(());
        }
        self.fail(at, format!("{name} is not open: write @open class {name}"))
    }
}

/// `wtsc open`: the classes that another extends and the methods that another overrides, and that do not say `@open`; [write]: `@open ` is written before each.
pub fn fix(sources: &[std::path::PathBuf], modules: &crate::files::ModuleTable, write: bool) -> Result<(), String> {
    COLLECT.store(true, std::sync::atomic::Ordering::Relaxed);
    // what else is wrong with the sources is for the build to say: the classes are known before it
    let seen = crate::compiler::with_classes(sources, modules, false, |_| Ok(()));
    let mut found = std::mem::take(&mut *FOUND.lock().expect("one thread"));
    if found.is_empty() {
        return seen;
    }
    found.sort();
    for (_, _, place, name) in &found {
        println!("{place}: {name}");
    }
    if write {
        // from the end of each file, so that the places before stay where they are
        for (path, at, _, _) in found.iter().rev() {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            std::fs::write(path, format!("{}@open {}", &text[..*at], &text[*at..])).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

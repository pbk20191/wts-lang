//! `@vectorize for (let i = a; i < n; i++) { y[i] = y[i] + k * x[i]; }`: a loop over the rows of views, several rows a turn. Before the loop
//! as it is written stands one with the instructions of `v128`, 16 bytes a turn; the loop as it is written does the rest. The result is the
//! same bit for bit: what would make it another is refused, and where two views may overlap the module looks before it begins.
//! The word is kept: a loop that cannot be written so is an error, with the reason.

use oxc_ast::ast::*;
use oxc_ast_visit::Visit;
use oxc_span::{GetSpan, Span};

use crate::compiler::Compiler;
use crate::fx::{HashMap, HashSet};
use crate::source::Res;
use crate::syntax::{single_name, strip};
use crate::types::Type;
use crate::views::{Convert, Kept, parts};

const HEAD: &str = "@vectorize: the head is for (let i = a; i < n; i++), and the body assigns to neither i nor n";

/// What a lane is: `f32` in `f32x4`.
#[derive(Clone)]
struct Lane {
    ty: Type,
    bytes: u32,
}

impl Lane {
    fn of(ty: Type) -> Option<Self> {
        let bytes = match ty {
            Type::I32 | Type::F32 => 4,
            Type::I64 | Type::F64 => 8,
            _ => return None,
        };
        Some(Lane { ty, bytes })
    }

    fn count(&self) -> u32 {
        16 / self.bytes
    }

    fn is_float(&self) -> bool {
        matches!(self.ty, Type::F32 | Type::F64)
    }

    /// `f32x4`
    fn shape(&self) -> String {
        format!("{}x{}", self.ty.kind(), self.count())
    }
}

/// A row that is read or written: the address of its lane 0 at the turn's `i`.
struct Access {
    stores: bool,
    /// The view, and how many bytes from it the row of `i = 0` is: two rows of one view are told apart here, others when the loop begins.
    view: String,
    by: i64,
    address: String,
    at: Span,
}

struct Loop<'a> {
    counter: &'a str,
    /// The names that are not the same in every turn.
    changing: HashSet<&'a str>,
    /// The constants of the body, and the locals with all their lanes.
    vectors: HashMap<&'a str, (String, Lane)>,
    /// `s += ..`: the variable, the local with the lanes, what a lane is.
    sums: Vec<(&'a str, String, Lane)>,
    accesses: Vec<Access>,
    /// How many bytes a lane has, once one is known: the same in the whole loop.
    bytes: Option<u32>,
}

/// The names that are read or written in something, each time.
#[derive(Default)]
struct Names<'a>(Vec<&'a str>);

impl<'a> Visit<'a> for Names<'a> {
    fn visit_identifier_reference(&mut self, i: &IdentifierReference<'a>) {
        self.0.push(i.name.as_str());
    }
}

fn names<'a>(e: &Expression<'a>) -> Vec<&'a str> {
    let mut found = Names::default();
    found.visit_expression(e);
    found.0
}

impl<'a> Compiler<'a> {
    /// Whether `@vectorize` stands before the loop.
    pub fn says_vectorize(&self, f: &ForStatement<'a>) -> bool {
        self.files[self.src.file_at(f.span)].tags.iter().any(|t| t.name == "vectorize" && t.owner == f.span.start)
    }

    /// The loop with `v128`, which stands after the start of `i` and before the loop as it is written.
    pub fn vector_loop(&mut self, f: &'a ForStatement<'a>) -> Res<String> {
        let (counter, end) = self.vector_head(f)?;
        let body: Vec<&'a Statement<'a>> = match &f.body {
            Statement::BlockStatement(b) => b.body.iter().collect(),
            one => vec![one],
        };
        let mut l = Loop { counter, changing: [counter].into_iter().collect(), vectors: HashMap::default(), sums: Vec::new(), accesses: Vec::new(), bytes: None };
        // what changes is known before anything is written: a statement may read what a later one sets
        for s in &body {
            match s {
                Statement::VariableDeclaration(v) => l.changing.extend(v.declarations.iter().filter_map(|d| single_name(&d.id))),
                Statement::ExpressionStatement(e) => {
                    if let Expression::AssignmentExpression(a) = strip(&e.expression)
                        && let AssignmentTarget::AssignmentTargetIdentifier(i) = &a.left
                    {
                        l.changing.insert(i.name.as_str());
                    }
                }
                _ => {}
            }
        }
        if names(end).iter().any(|n| l.changing.contains(n)) {
            return self.fail(end.span(), HEAD);
        }
        let n = self.expr(end, Some(&Type::I32))?;
        self.check_fits(end.span(), &Type::I32, &n.ty)?;
        self.same_each_turn(&n.code, end.span())?;
        let mut all = Names::default();
        all.visit_statement(&f.body);
        let mut code = String::new();
        for s in &body {
            code += &self.vector_statement(s, &mut l, &all.0)?;
            code += "\n";
        }
        if l.accesses.iter().all(|a| !a.stores) && l.sums.is_empty() {
            return self.fail(f.span, "@vectorize: the loop writes no row of a view and adds nothing up");
        }
        let i = self.find(counter)?.expect("the head declares it").wat;
        let lanes = 16 / l.bytes.unwrap_or(4);
        let k = self.frame().next();
        let start: String = l.sums.iter().map(|(_, v, _)| cat!("(local.set $", v, " (v128.const i32x4 0 0 0 0))")).collect();
        let mut after = String::new();
        for (name, v, lane) in &l.sums {
            let s = self.find(name)?.expect("found before").wat;
            let (t, shape) = (lane.ty.kind(), lane.shape());
            for n in 0..lane.count() {
                after += &format!("(local.set ${s} ({t}.add (local.get ${s}) ({shape}.extract_lane {n} (local.get ${v}))))");
            }
        }
        let turns = format!(
            "{start}(block $vec.brk.{k} (loop $vec.{k} (br_if $vec.brk.{k} (i32.or (i32.ge_s (local.get ${i}) {n}) (i32.lt_u (i32.sub {n} (local.get ${i})) (i32.const {lanes})))) {code} (local.set ${i} (i32.add (local.get ${i}) (i32.const {lanes}))) (br $vec.{k}))) {after}",
            n = n.code
        );
        let apart = self.apart(&l)?;
        Ok(if apart.is_empty() { turns } else { cat!("(if ", apart, " (then ", turns, "))") })
    }

    /// The name of the counter, and where it ends.
    fn vector_head(&mut self, f: &'a ForStatement<'a>) -> Res<(&'a str, &'a Expression<'a>)> {
        let head = || {
            let Some(ForStatementInit::VariableDeclaration(v)) = &f.init else { return None };
            let [d] = v.declarations.as_slice() else { return None };
            let name = single_name(&d.id)?;
            let is_counter = |e: &Expression| matches!(strip(e), Expression::Identifier(i) if i.name == name);
            let Some(Expression::BinaryExpression(test)) = f.test.as_ref().map(strip) else { return None };
            if test.operator != BinaryOperator::LessThan || !is_counter(&test.left) {
                return None;
            }
            let steps = match f.update.as_ref().map(strip) {
                Some(Expression::UpdateExpression(u)) => u.operator == UpdateOperator::Increment && matches!(&u.argument, SimpleAssignmentTarget::AssignmentTargetIdentifier(i) if i.name == name),
                Some(Expression::AssignmentExpression(a)) => {
                    a.operator == AssignmentOperator::Addition
                        && matches!(&a.left, AssignmentTarget::AssignmentTargetIdentifier(i) if i.name == name)
                        && matches!(strip(&a.right), Expression::NumericLiteral(n) if n.value == 1.0)
                }
                _ => false,
            };
            steps.then_some((name, &test.right))
        };
        let Some((name, end)) = head() else { return self.fail(f.span, HEAD) };
        let counter = self.find(name)?.expect("the head declares it");
        if !matches!(counter.ty, Type::I32) || counter.cell {
            return self.fail(f.span, "@vectorize: the counter is an i32 that no closure takes");
        }
        Ok((name, end))
    }

    /// [code] is written once a turn of 16 bytes and not once a row: it reads no memory that the loop may write, and does nothing.
    fn same_each_turn(&self, code: &str, at: Span) -> Res<()> {
        if [".load", "(call", ".set", ".tee", "struct.new", "array.new", "memory."].iter().any(|w| code.contains(w)) {
            return self.fail(at, format!("@vectorize: {} may not be the same in every turn, or does something: a const before the loop holds it", self.src.text_of(at)));
        }
        Ok(())
    }

    fn vector_statement(&mut self, s: &'a Statement<'a>, l: &mut Loop<'a>, all: &[&str]) -> Res<String> {
        const WHAT: &str = "@vectorize: the body has `view[i] = ..` (also `+=`, `-=`, `*=`, `/=`), `const x = ..` and `sum += ..`, and nothing else";
        match s {
            Statement::EmptyStatement(_) => Ok(String::new()),
            Statement::VariableDeclaration(v) if v.kind == VariableDeclarationKind::Const => {
                let mut code = String::new();
                for d in &v.declarations {
                    let (Some(name), Some(init)) = (single_name(&d.id), &d.init) else { return self.fail(d.span, WHAT) };
                    let lane = match &d.type_annotation {
                        Some(t) => Lane::of(self.type_of(&t.type_annotation)?),
                        None => self.lane_of(init, l)?,
                    };
                    let Some(lane) = lane else { return self.fail(d.span, format!("@vectorize: {name} is an i32, i64, f32 or f64, and says so: const {name}: f32 = ..")) };
                    let value = self.vector(init, &lane, l)?;
                    let wat = self.typed_temp("v128");
                    code += &cat!("(local.set $", wat, " ", value, ")");
                    l.vectors.insert(name, (wat, lane));
                }
                Ok(code)
            }
            Statement::ExpressionStatement(e) => {
                let Expression::AssignmentExpression(a) = strip(&e.expression) else { return self.fail(s.span(), WHAT) };
                let op = match a.operator {
                    AssignmentOperator::Assign => None,
                    AssignmentOperator::Addition => Some(BinaryOperator::Addition),
                    AssignmentOperator::Subtraction => Some(BinaryOperator::Subtraction),
                    AssignmentOperator::Multiplication => Some(BinaryOperator::Multiplication),
                    AssignmentOperator::Division => Some(BinaryOperator::Division),
                    _ => return self.fail(a.span, WHAT),
                };
                match &a.left {
                    AssignmentTarget::ComputedMemberExpression(m) => {
                        let (lane, memory, address) = self.vector_row(m, l, true)?;
                        let mut value = self.vector(&a.right, &lane, l)?;
                        if let Some(op) = op {
                            value = self.lanes(op, &lane, &cat!("(v128.load", memory, " ", address, ")"), &value, a.span)?;
                        }
                        Ok(cat!("(v128.store", memory, " ", address, " ", value, ")"))
                    }
                    AssignmentTarget::AssignmentTargetIdentifier(i) if op == Some(BinaryOperator::Addition) => {
                        let name = i.name.as_str();
                        let Some(sum) = self.find(name)?.filter(|s| !s.cell && name != l.counter && !l.vectors.contains_key(name)) else { return self.fail(a.span, WHAT) };
                        if all.iter().filter(|n| **n == name).count() != 1 {
                            return self.fail(a.span, format!("@vectorize: {name} is added to in one place, and read after the loop"));
                        }
                        let Some(lane) = Lane::of(sum.ty.clone()) else { return self.fail(a.span, WHAT) };
                        if lane.is_float() {
                            return self.fail(a.span, format!("@vectorize: {name} is a sum of {}, which depends on the order: four sums at once would give another. Write it with v128, or add up whole numbers", lane.ty.kind()));
                        }
                        self.one_width(&lane, l, a.span)?;
                        let value = self.vector(&a.right, &lane, l)?;
                        let wat = self.typed_temp("v128");
                        l.sums.push((name, wat.clone(), lane.clone()));
                        Ok(cat!("(local.set $", wat, " (", lane.shape(), ".add (local.get $", wat, ") ", value, "))"))
                    }
                    _ => self.fail(a.span, WHAT),
                }
            }
            _ => self.fail(s.span(), WHAT),
        }
    }

    fn one_width(&self, lane: &Lane, l: &mut Loop<'a>, at: Span) -> Res<()> {
        if *l.bytes.get_or_insert(lane.bytes) != lane.bytes {
            return self.fail(at, "@vectorize: numbers of 4 bytes and of 8 in one loop: a turn has as many rows of each");
        }
        Ok(())
    }

    /// `v[i]`, `v[i + 1]`: what a row is, the memory as an instruction names it, and the address with its offset.
    fn vector_row(&mut self, m: &'a ComputedMemberExpression<'a>, l: &mut Loop<'a>, stores: bool) -> Res<(Lane, String, String)> {
        let is_counter = |e: &Expression| matches!(strip(e), Expression::Identifier(i) if i.name == l.counter);
        let known = |e: &Expression| match strip(e) {
            Expression::NumericLiteral(n) if n.value.fract() == 0.0 => Some(n.value as i64),
            _ => None,
        };
        let steps = match strip(&m.expression) {
            Expression::BinaryExpression(b) => match b.operator {
                BinaryOperator::Addition if is_counter(&b.left) => known(&b.right),
                BinaryOperator::Addition if is_counter(&b.right) => known(&b.left),
                BinaryOperator::Subtraction if is_counter(&b.left) => known(&b.right).map(|n| -n),
                _ => None,
            },
            e => is_counter(e).then_some(0),
        };
        let Some(steps) = steps else {
            return self.fail(m.span, format!("@vectorize: a row is v[{0}], v[{0} + 1] or v[{0} - 1]", l.counter));
        };
        if names(&m.object).iter().any(|n| l.changing.contains(n)) {
            return self.fail(m.object.span(), "@vectorize: the view is the same in every turn");
        }
        let view = self.expr(&m.object, None)?;
        let Type::View(class) = view.ty.clone() else {
            return self.fail(m.span, "@vectorize is for the rows of a view: Wasm has no instruction that reads or writes several places of an array at once");
        };
        self.same_each_turn(&view.code, m.object.span())?;
        if self.is_wide(class.id) {
            return self.fail(m.span, "@vectorize: a view of a memory of 64 bits is not taken yet");
        }
        let (ty, slot, address) = self.view_place(&class, &view, m)?;
        let plain = matches!(&slot.kept, Kept::Number { kind, convert: Convert::Nothing } if *kind == ty.kind());
        let Some(lane) = Lane::of(ty).filter(|lane| plain && slot.bytes == lane.bytes) else {
            return self.fail(m.span, "@vectorize: the rows are i32, i64, f32 or f64, one after the other, and kept as they are read: @view(4) class Floats { [i: i32]: f32 }");
        };
        self.one_width(&lane, l, m.span)?;
        let (base, more) = parts(&address);
        let offset = more + slot.offset;
        let (at, first) = parts(&view.code);
        l.accesses.push(Access { stores, view: at.into(), by: i64::from(first) + i64::from(slot.offset) + steps * i64::from(lane.bytes), address: if offset == 0 { base.into() } else { format!("(i32.add {base} (i32.const {offset}))") }, at: m.span });
        let address = format!("{}align={} {base}", if offset == 0 { String::new() } else { format!("offset={offset} ") }, lane.bytes);
        Ok((lane, self.memory_of(class.id, m.span)?, address))
    }

    /// What the lanes of [e] are, where a row or a constant of the body says it.
    fn lane_of(&mut self, e: &'a Expression<'a>, l: &Loop<'a>) -> Res<Option<Lane>> {
        Ok(match strip(e) {
            Expression::ComputedMemberExpression(m) => {
                let Type::View(class) = self.expr(&m.object, None)?.ty else { return Ok(None) };
                self.classes[class.id].element.clone().and_then(|(ty, _)| Lane::of(ty))
            }
            Expression::Identifier(i) => l.vectors.get(i.name.as_str()).map(|v| v.1.clone()),
            Expression::UnaryExpression(u) => self.lane_of(&u.argument, l)?,
            Expression::BinaryExpression(b) => match self.lane_of(&b.left, l)? {
                None => self.lane_of(&b.right, l)?,
                known => known,
            },
            Expression::CallExpression(c) => {
                for a in &c.arguments {
                    if let Some(lane) = a.as_expression().map(|a| self.lane_of(a, l)).transpose()?.flatten() {
                        return Ok(Some(lane));
                    }
                }
                None
            }
            _ => None,
        })
    }

    /// [e] of as many rows as a turn has: a `v128`.
    fn vector(&mut self, e: &'a Expression<'a>, lane: &Lane, l: &mut Loop<'a>) -> Res<String> {
        let (e, shape) = (strip(e), lane.shape());
        if !names(e).iter().any(|n| l.changing.contains(n)) && !matches!(e, Expression::ComputedMemberExpression(_)) {
            let v = self.expr(e, Some(&lane.ty))?;
            self.check_fits(e.span(), &lane.ty, &v.ty)?;
            self.same_each_turn(&v.code, e.span())?;
            return Ok(cat!("(", shape, ".splat ", v.code, ")"));
        }
        match e {
            Expression::Identifier(i) if i.name == l.counter => {
                if !matches!(lane.ty, Type::I32) {
                    return self.fail(i.span, format!("@vectorize: {} is an i32, and here is a lane of {}", l.counter, lane.ty.kind()));
                }
                let i = self.find(l.counter)?.expect("the head declares it").wat;
                Ok(cat!("(i32x4.add (i32x4.splat (local.get $", i, ")) (v128.const i32x4 0 1 2 3))"))
            }
            Expression::Identifier(i) => match l.vectors.get(i.name.as_str()) {
                Some((wat, of)) if of.ty.kind() == lane.ty.kind() => Ok(cat!("(local.get $", wat, ")")),
                Some((_, of)) => self.fail(i.span, format!("@vectorize: {} is of {} and here is a lane of {}", i.name, of.ty.kind(), lane.ty.kind())),
                None => self.fail(i.span, format!("@vectorize: {} changes in the loop and is read in it", i.name)),
            },
            Expression::ComputedMemberExpression(m) => {
                let (of, memory, address) = self.vector_row(m, l, false)?;
                if of.ty.kind() != lane.ty.kind() {
                    return self.fail(m.span, format!("@vectorize: a row of {} where a lane is {}: numbers are not converted here", of.ty.kind(), lane.ty.kind()));
                }
                Ok(cat!("(v128.load", memory, " ", address, ")"))
            }
            Expression::UnaryExpression(u) => {
                let v = self.vector(&u.argument, lane, l)?;
                match u.operator {
                    UnaryOperator::UnaryNegation => Ok(cat!("(", shape, ".neg ", v, ")")),
                    UnaryOperator::BitwiseNot if !lane.is_float() => Ok(cat!("(v128.not ", v, ")")),
                    _ => self.fail(u.span, format!("@vectorize: {} is no instruction of {shape}", u.operator.as_str())),
                }
            }
            Expression::BinaryExpression(b) => {
                let shift = match b.operator {
                    BinaryOperator::ShiftLeft => Some("shl"),
                    BinaryOperator::ShiftRight => Some("shr_s"),
                    BinaryOperator::ShiftRightZeroFill => Some("shr_u"),
                    _ => None,
                };
                let left = self.vector(&b.left, lane, l)?;
                if let Some(shift) = shift.filter(|_| !lane.is_float()) {
                    let Expression::NumericLiteral(n) = strip(&b.right) else { return self.fail(b.right.span(), "@vectorize: all lanes are shifted by one number, written out") };
                    return Ok(format!("({shape}.{shift} {left} (i32.const {}))", n.value as i64 & 63));
                }
                let right = self.vector(&b.right, lane, l)?;
                self.lanes(b.operator, lane, &left, &right, b.span)
            }
            Expression::CallExpression(c) => {
                let math = match strip(&c.callee) {
                    Expression::StaticMemberExpression(m) if self.src.text_of(m.object.span()) == "Math" => Some(m.property.name.as_str()),
                    _ => None,
                };
                let args = c.arguments.iter().map(|a| self.argument(a)).collect::<Res<Vec<_>>>()?;
                match (math, args.as_slice()) {
                    (Some(name @ ("sqrt" | "abs" | "floor" | "ceil" | "trunc")), [a]) if lane.is_float() => Ok(cat!("(", shape, ".", name, " ", self.vector(a, lane, l)?, ")")),
                    (Some(name @ ("min" | "max")), [a, b]) if lane.is_float() => Ok(cat!("(", shape, ".", name, " ", self.vector(a, lane, l)?, " ", self.vector(b, lane, l)?, ")")),
                    _ => self.fail(c.span, "@vectorize: the calls are Math.sqrt, abs, floor, ceil, trunc, min and max of f32 or f64"),
                }
            }
            _ => self.fail(e.span(), format!("@vectorize: {} is not written with v128 here ({})", self.src.text_of(e.span()), crate::syntax::expression_kind(e))),
        }
    }

    fn lanes(&self, op: BinaryOperator, lane: &Lane, a: &str, b: &str, at: Span) -> Res<String> {
        let shape = lane.shape();
        let instruction = match op {
            BinaryOperator::Addition => cat!(shape, ".add"),
            BinaryOperator::Subtraction => cat!(shape, ".sub"),
            BinaryOperator::Multiplication => cat!(shape, ".mul"),
            BinaryOperator::Division if lane.is_float() => cat!(shape, ".div"),
            BinaryOperator::BitwiseAnd if !lane.is_float() => "v128.and".into(),
            BinaryOperator::BitwiseOR if !lane.is_float() => "v128.or".into(),
            BinaryOperator::BitwiseXOR if !lane.is_float() => "v128.xor".into(),
            _ => return self.fail(at, format!("@vectorize: {} is no instruction of {shape}", op.as_str())),
        };
        Ok(cat!("(", instruction, " ", a, " ", b, ")"))
    }

    /// What has to hold before the first turn: no row that is written lies within 16 bytes of another that the same turn reads or writes,
    /// but for the very same row. All go on by the same bytes a turn, so it holds for all turns or for none.
    fn apart(&self, l: &Loop<'a>) -> Res<String> {
        let mut tests: Vec<String> = Vec::new();
        for (n, a) in l.accesses.iter().enumerate() {
            for b in l.accesses[n + 1..].iter().filter(|b| a.stores || b.stores) {
                if a.view == b.view {
                    if a.by != b.by && (a.by - b.by).abs() < 16 {
                        return self.fail(b.at, format!("@vectorize: {} and {} are of turns that are done at once, and one of them is written", self.src.text_of(a.at), self.src.text_of(b.at)));
                    }
                    continue;
                }
                let d = cat!("(i32.sub ", a.address, " ", b.address, ")");
                let test = cat!("(i32.or (i32.eqz ", d, ") (i32.ge_u (i32.add ", d, " (i32.const 15)) (i32.const 31)))");
                if !tests.contains(&test) {
                    tests.push(test);
                }
            }
        }
        Ok(tests.into_iter().reduce(|a, b| cat!("(i32.and ", a, " ", b, ")")).unwrap_or_default())
    }
}

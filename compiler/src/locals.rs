//! Locals that are never null: `(local $x (ref $T))`, and what Wasm asks of one.
//!
//! Wasm takes a `local.get` of such a local only where a `local.set` or `local.tee` of it stands before, in the same block or
//! in one around it (at the end of a block, what was set inside it counts no longer). The source may be fine where that
//! does not hold: a variable that is declared before a loop and set in it, one that is set in both arms of an if, one that
//! a switch sets in a case. So the text of each function is read once more, as Wasm will read it: a local that is read
//! where Wasm would not take it becomes `(ref null $T)`, and each read of it gets one `ref.as_non_null`. Every other
//! local stays as it is, and its reads cost nothing.
//!
//! What is read here is the text that wtsc wrote itself: folded, `(then ..)` and `(else ..)` written out.

use crate::fx::HashMap;

enum Open {
    /// A block: what is set inside counts until its end. The number of sets before it.
    Scope(usize),
    Set(usize),
    /// A read of a local, or a tee (its value is read where it stands): where its `(` is.
    Read(usize, usize),
    Tee(usize, usize),
    Other,
}

#[derive(Default)]
struct Function<'t> {
    /// How many `(` were open where it began.
    depth: usize,
    names: HashMap<&'t str, usize>,
    /// Where the `(ref` of the declaration is.
    declared: Vec<usize>,
    set: Vec<bool>,
    /// The locals that were set, in the order of it: a block takes back those after its start.
    order: Vec<usize>,
    loose: Vec<bool>,
    reads: Vec<Vec<(usize, usize)>>,
}

fn word(text: &str, from: usize) -> (&str, usize) {
    let b = text.as_bytes();
    let mut start = from;
    while start < b.len() && b[start].is_ascii_whitespace() {
        start += 1;
    }
    let mut end = start;
    while end < b.len() && !b[end].is_ascii_whitespace() && b[end] != b'(' && b[end] != b')' {
        end += 1;
    }
    (&text[start..end], end)
}

/// The first of `(`, `)`, `"` and `;` at [i] or after it (the length: none): eight bytes at a time.
fn next_mark(b: &[u8], mut i: usize) -> usize {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    // a byte of [x] that is [c] has its high bit set; the lowest that is set is one for certain
    let has = |x: u64, c: u8| {
        let v = x ^ (ONES * u64::from(c));
        v.wrapping_sub(ONES) & !v & HIGH
    };
    while i + 8 <= b.len() {
        let x = u64::from_le_bytes(b[i..i + 8].try_into().expect("eight bytes"));
        let marks = has(x, b'(') | has(x, b')') | has(x, b'"') | has(x, b';');
        if marks != 0 {
            return i + (marks.trailing_zeros() / 8) as usize;
        }
        i += 8;
    }
    while i < b.len() && !matches!(b[i], b'(' | b')' | b'"' | b';') {
        i += 1;
    }
    i
}

/// The module with the locals settled, and how many reads were given a test.
pub fn settle(module: &str) -> (String, usize) {
    let b = module.as_bytes();
    let mut inserts: Vec<(usize, &'static str)> = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut function: Option<Function> = None;
    let mut tests = 0;
    let mut i = 0;
    loop {
        i = next_mark(b, i);
        if i >= b.len() {
            break;
        }
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b';' if b.get(i + 1) == Some(&b';') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' if b.get(i + 1) == Some(&b';') => {
                while i + 1 < b.len() && !(b[i] == b';' && b[i + 1] == b')') {
                    i += 1;
                }
                i += 1;
            }
            b'(' => {
                let (head, after) = word(module, i + 1);
                let mut open = Open::Other;
                match &mut function {
                    None if head == "func" => function = Some(Function { depth: stack.len(), ..Function::default() }),
                    None => {}
                    // the body of a function that has no such local: nothing in it is changed, so it is gone over to its end
                    Some(f) if f.names.is_empty() && !matches!(head, "local" | "param" | "result" | "type" | "export" | "import") => {
                        let mut open = stack.len() - f.depth;
                        while open > 0 {
                            i = next_mark(b, i + 1);
                            match b.get(i) {
                                None => break,
                                Some(b'"') => {
                                    i += 1;
                                    while i < b.len() && b[i] != b'"' {
                                        i += if b[i] == b'\\' { 2 } else { 1 };
                                    }
                                }
                                Some(b';') if b.get(i + 1) == Some(&b';') => {
                                    while i < b.len() && b[i] != b'\n' {
                                        i += 1;
                                    }
                                }
                                Some(b'(') if b.get(i + 1) == Some(&b';') => {
                                    while i + 1 < b.len() && !(b[i] == b';' && b[i + 1] == b')') {
                                        i += 1;
                                    }
                                    i += 1;
                                }
                                Some(b'(') => open += 1,
                                Some(b')') => open -= 1,
                                Some(_) => {}
                            }
                        }
                        // at the `)` of the function, or the end
                        stack.truncate(f.depth);
                        function = None;
                        i += 1;
                        continue;
                    }
                    Some(f) => match head {
                        "local" => {
                            let (name, after) = word(module, after);
                            let (_, at) = word(module, after);
                            let rest = &module[at..];
                            if rest.starts_with("(ref ") && !rest.starts_with("(ref null ") {
                                f.names.insert(name, f.declared.len());
                                f.declared.push(at);
                                f.set.push(false);
                                f.loose.push(false);
                                f.reads.push(Vec::new());
                            }
                        }
                        "local.get" | "local.set" | "local.tee" => {
                            if let Some(&n) = f.names.get(word(module, after).0) {
                                open = match head {
                                    "local.get" => {
                                        f.loose[n] |= !f.set[n];
                                        Open::Read(n, i)
                                    }
                                    "local.set" => Open::Set(n),
                                    _ => Open::Tee(n, i),
                                };
                            }
                        }
                        "block" | "loop" | "if" | "then" | "else" | "try_table" | "try" | "do" | "catch" | "catch_all" => open = Open::Scope(f.order.len()),
                        _ => {}
                    },
                }
                stack.push(open);
            }
            b')' => {
                let open = stack.pop().unwrap_or(Open::Other);
                if let Some(f) = &mut function {
                    match open {
                        Open::Scope(before) => f.order.drain(before..).for_each(|n| f.set[n] = false),
                        Open::Set(n) | Open::Tee(n, _) if !f.set[n] => {
                            f.set[n] = true;
                            f.order.push(n);
                        }
                        _ => {}
                    }
                    if let Open::Read(n, start) | Open::Tee(n, start) = open {
                        f.reads[n].push((start, i + 1));
                    }
                    if stack.len() == f.depth {
                        for n in (0..f.declared.len()).filter(|&n| f.loose[n]) {
                            inserts.push((f.declared[n] + 4, " null"));
                            tests += f.reads[n].len();
                            for &(start, end) in &f.reads[n] {
                                inserts.push((start, "(ref.as_non_null "));
                                inserts.push((end, ")"));
                            }
                        }
                        function = None;
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    if inserts.is_empty() {
        return (module.to_string(), 0);
    }
    // where one ends and another begins at the same place, the end comes first
    inserts.sort_by_key(|&(at, text)| (at, text != ")"));
    let mut out = String::with_capacity(module.len() + inserts.len() * 18);
    let mut from = 0;
    for (at, text) in inserts {
        out.push_str(&module[from..at]);
        out.push_str(text);
        from = at;
    }
    out.push_str(&module[from..]);
    (out, tests)
}

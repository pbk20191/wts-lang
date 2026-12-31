//! The decorators of the language, before a class and its fields, where TypeScript takes decorators too:
//!
//!   @view(16) class Mote { @at(4) x!: i32; @at(8, "f32") y!: f64 }       a view and the places of its fields
//!
//! gc.d.ts declares them, so TypeScript's check reads the source as it is. Here they are found in the text before the parser, which
//! is given spaces in their place: every place after them stays where it was, and what the parser sees is the class without them.
//! Before a function TypeScript takes none: it is given a copy without those (`HINTS`).

/// The names that are known; another decorator is left to the parser, and refused after it.
/// All but `@view` and `@at` take nothing, and have no parentheses (groups.rs, tuning.rs).
pub const NAMES: [&str; 9] = ["view", "at", "open", "distinct", "inline", "noinline", "removable", "idempotent", "vectorize"];

/// Those before a function, for the optimiser (tuning.rs), and the one before a loop (vectorize.rs). TypeScript has no decorators there: the copy that it checks is without them.
pub const HINTS: [&str; 5] = ["inline", "noinline", "removable", "idempotent", "vectorize"];

/// [text] with spaces in the place of the hints: what TypeScript is given.
pub fn without_hints(text: &str) -> String {
    let mut out = text.to_string();
    for tag in found(text).iter().filter(|t| HINTS.contains(&t.name)) {
        let (start, end) = (tag.at.0 as usize, tag.at.1 as usize);
        out.replace_range(start..end, &" ".repeat(end - start));
    }
    out
}

/// One decorator: places in the text of its file (of all files, once that is one text).
#[derive(Clone, Copy)]
pub struct Tag {
    pub name: &'static str,
    /// From the `@` to after the `)`.
    pub at: (u32, u32),
    /// What is in the parentheses.
    pub arguments: (u32, u32),
    /// Where what it stands before begins: the first word after it, or the `export` before it.
    pub owner: u32,
}

impl Tag {
    pub fn moved(mut self, by: u32) -> Self {
        for place in [&mut self.at.0, &mut self.at.1, &mut self.arguments.0, &mut self.arguments.1, &mut self.owner] {
            *place += by;
        }
        self
    }
}

/// After the text that begins at [from] with the quote [quote]. A `'` or `"` ends with its line at the latest.
fn after_text(bytes: &[u8], from: usize, quote: u8) -> usize {
    let mut i = from + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'\n' if quote != b'`' => return i,
            b if b == quote => return i + 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// The decorators of [text] that are known, outside comments and texts, in their order. `owner` is not set yet.
fn found(text: &str) -> Vec<Tag> {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    // inside `${ .. }` of a template: how many braces are open in each
    let mut templates: Vec<u32> = Vec::new();
    let template = |from: usize, templates: &mut Vec<u32>| {
        let mut i = from;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 1,
                b'`' => return i + 1,
                b'$' if bytes.get(i + 1) == Some(&b'{') => {
                    templates.push(0);
                    return i + 2;
                }
                _ => {}
            }
            i += 1;
        }
        bytes.len()
    };
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => i = text[i..].find('\n').map_or(bytes.len(), |n| i + n),
            b'/' if bytes.get(i + 1) == Some(&b'*') => i = text[i + 2..].find("*/").map_or(bytes.len(), |n| i + 2 + n + 2),
            b'\'' | b'"' => i = after_text(bytes, i, bytes[i]),
            b'`' => i = template(i + 1, &mut templates),
            b'{' => {
                if let Some(open) = templates.last_mut() {
                    *open += 1;
                }
                i += 1;
            }
            b'}' => {
                match templates.last_mut() {
                    Some(0) => {
                        templates.pop();
                        i = template(i + 1, &mut templates);
                        continue;
                    }
                    Some(open) => *open -= 1,
                    None => {}
                }
                i += 1;
            }
            b'@' => {
                let rest = &text[i + 1..];
                let bare = |n: &str, r: &str| !matches!(n, "view" | "at") && !r.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$' || c == '(');
                let known = NAMES.iter().find(|n| rest.strip_prefix(**n).is_some_and(|r| r.starts_with('(') || bare(n, r)));
                let Some(name) = known else {
                    i += 1;
                    continue;
                };
                let open = i + 1 + name.len();
                if bytes.get(open) != Some(&b'(') {
                    out.push(Tag { name, at: (i as u32, open as u32), arguments: (open as u32, open as u32), owner: 0 });
                    i = open;
                    continue;
                }
                let mut end = open + 1;
                while end < bytes.len() && bytes[end] != b')' && bytes[end] != b'\n' {
                    end = if matches!(bytes[end], b'\'' | b'"') { after_text(bytes, end, bytes[end]) } else { end + 1 };
                }
                if bytes.get(end) != Some(&b')') {
                    // no end: the parser says what is wrong there
                    i += 1;
                    continue;
                }
                out.push(Tag { name, at: (i as u32, end as u32 + 1), arguments: (open as u32 + 1, end as u32), owner: 0 });
                i = end + 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// The decorators of a file, and its text with spaces in their place (a text of the same length): what the parser is given.
pub fn taken(text: &str) -> (Vec<Tag>, String) {
    let mut tags = found(text);
    let mut blank = String::with_capacity(text.len());
    let mut from = 0;
    for tag in &tags {
        let (start, end) = (tag.at.0 as usize, tag.at.1 as usize);
        blank.push_str(&text[from..start]);
        blank.extend(std::iter::repeat_n(' ', end - start));
        from = end;
    }
    blank.push_str(&text[from..]);
    for tag in &mut tags {
        let before = blank[..tag.at.0 as usize].trim_end();
        let exported = before.strip_suffix("export").filter(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '$'));
        let after = tag.at.1 as usize;
        tag.owner = exported.map_or_else(|| after + (blank[after..].len() - blank[after..].trim_start().len()), str::len) as u32;
    }
    (tags, blank)
}

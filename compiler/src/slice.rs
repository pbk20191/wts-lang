//! `wtsc split-debug` and `wtsc join-debug`: what only a debugger reads, cut out of a module and put back.
//!
//! The names (of functions, locals, types and fields), the address of the source map and any DWARF are custom sections. They are
//! moved into a file of their own, which is a module too: the eight bytes of the head, and those sections. So the whole again is the
//! small module and after it the other file without its first eight bytes, which a page can do as well as this:
//!
//! ```js
//! new Blob([small, debug.slice(8)])
//! ```
//!
//! No byte before them moves: a place of the code is the same in the small module, in the whole, in a source map and in the stack
//! of an error that a reader of the small module sends.

const HEAD: usize = 8;

/// A number of the binary, and where it ends.
fn number(bytes: &[u8], mut at: usize) -> Option<(usize, usize)> {
    let (mut n, mut shift) = (0u64, 0);
    loop {
        let byte = *bytes.get(at)?;
        at += 1;
        n |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some((usize::try_from(n).ok()?, at));
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
}

/// The sections: the number, the name of a custom one, from where to where.
fn sections(bytes: &[u8]) -> Option<Vec<(u8, String, usize, usize)>> {
    if bytes.get(..HEAD)? != b"\0asm\x01\0\0\0" {
        return None;
    }
    let (mut out, mut at) = (Vec::new(), HEAD);
    while at < bytes.len() {
        let id = bytes[at];
        let (size, body) = number(bytes, at + 1)?;
        let end = body.checked_add(size).filter(|&e| e <= bytes.len())?;
        let mut name = String::new();
        if id == 0 {
            let (length, from) = number(bytes, body)?;
            name = String::from_utf8_lossy(bytes.get(from..from.checked_add(length).filter(|&e| e <= end)?)?).into_owned();
        }
        out.push((id, name, at, end));
        at = end;
    }
    Some(out)
}

fn is_debug(name: &str) -> bool {
    ["name", "sourceMappingURL", "external_debug_info", "build_id"].contains(&name) || name.starts_with(".debug_")
}

/// The module without what a debugger reads, and that.
pub fn split(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let all = sections(bytes).ok_or("not a module of WebAssembly")?;
    let (mut small, mut debug) = (bytes[..HEAD].to_vec(), bytes[..HEAD].to_vec());
    let last = all.iter().filter(|s| s.0 != 0).map(|s| s.2).max().unwrap_or(0);
    for (id, name, from, end) in &all {
        let is_debug = *id == 0 && is_debug(name);
        if is_debug && *from < last {
            return Err(format!("the section {name} stands before the end of the code: cut out, the places in a source map would be others. Write the module again with wasm-opt -g"));
        }
        if is_debug { &mut debug } else { &mut small }.extend(&bytes[*from..*end]);
    }
    if debug.len() == HEAD {
        return Err("nothing in it is for a debugger: build with -g, and give -g to wasm-opt too".into());
    }
    Ok((small, debug))
}

pub fn join(small: &[u8], debug: &[u8]) -> Result<Vec<u8>, String> {
    let (Some(first), Some(second)) = (sections(small), sections(debug)) else { return Err("not a module of WebAssembly".into()) };
    if let Some(s) = first.iter().find(|s| s.0 == 0 && is_debug(&s.1)) {
        return Err(format!("the module has a section {} already", s.1));
    }
    if second.iter().any(|s| s.0 != 0 || !is_debug(&s.1)) {
        return Err("the second file is what split-debug --debug wrote".into());
    }
    Ok([small, &debug[HEAD..]].concat())
}

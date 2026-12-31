//! The declaration of what the kernel exports: `name: (Node, f64) -> Node`, one a line; `//` and `#` begin a remark.

use wasm_encoder::{RefType, ValType};

use super::gc_module::GcModule;

pub struct Signature {
    pub name: String,
    pub params: Vec<ValType>,
    pub result: Option<ValType>,
}

fn value_type(text: &str, gc: &GcModule) -> Option<ValType> {
    let name = text.trim();
    let name = name.strip_suffix("null").map_or(name, |n| n.trim_end().strip_suffix('|').unwrap_or(name)).trim();
    Some(match name {
        "i32" | "bool" => ValType::I32,
        "i64" => ValType::I64,
        "f32" => ValType::F32,
        "f64" => ValType::F64,
        _ => ValType::Ref(RefType { nullable: true, heap_type: gc.heap_type(name)? }),
    })
}

fn signature(line: &str, gc: &GcModule) -> Result<Signature, String> {
    let form = || format!("`{line}` is not of the form name: (Node, f64) -> Node");
    let (name, rest) = line.split_once(':').ok_or_else(form)?;
    let (params, result) = rest.trim().strip_prefix('(').and_then(|r| r.split_once(')')).ok_or_else(form)?;
    let ty = |text: &str| value_type(text, gc).ok_or_else(|| format!("{}: {} is no type of the other module", name.trim(), text.trim()));
    let params = if params.trim().is_empty() { Vec::new() } else { params.split(',').map(ty).collect::<Result<_, _>>()? };
    let result = match result.trim() {
        "" => None,
        arrow => match arrow.strip_prefix("->").ok_or_else(form)?.trim() {
            "void" | "()" => None,
            result => Some(ty(result)?),
        },
    };
    Ok(Signature { name: name.trim().into(), params, result })
}

pub fn parse(text: &str, gc: &GcModule) -> Result<Vec<Signature>, String> {
    let mut out: Vec<Signature> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.split("//").next().unwrap_or_default().split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let s = signature(line, gc).map_err(|e| format!("signatures, line {}: {e}", i + 1))?;
        if out.iter().any(|o| o.name == s.name) {
            return Err(format!("signatures, line {}: {} is declared twice", i + 1, s.name));
        }
        out.push(s);
    }
    Ok(out)
}

//! The imports of the kernel: those of "gc" stand for an instruction, those of "ui" are functions of the other module.

use wasm_encoder::{HeapType, Instruction, RefType, ValType};

use super::gc_module::{GcModule, value_type};
use super::kernel::{Import, Kernel};
use super::values::Kind;

/// What an imported function is.
pub enum Imported {
    /// Neither: it stays as it is.
    Other,
    /// A function of the other module, of this type of its types.
    Function { ty: u32, needs: Needs },
    /// The instruction in its place; none where a subtype goes for its base.
    Instruction { code: Option<Instruction<'static>>, needs: Needs },
}

/// The types of the other side.
pub struct Needs {
    pub params: Vec<ValType>,
    pub result: Option<ValType>,
}

pub fn kind(ty: ValType) -> Kind {
    match ty {
        ValType::Ref(r) => Kind::Reference(r.heap_type),
        _ => Kind::Number,
    }
}

fn reference(heap_type: HeapType) -> ValType {
    ValType::Ref(RefType { nullable: true, heap_type })
}

pub fn imported(kernel: &Kernel, function: u32, gc: &GcModule) -> Result<Imported, String> {
    let import = &kernel.imports[function as usize];
    let out = match import.module {
        "gc" => {
            let (code, params, result) = instruction(import.name, gc).map_err(|e| format!("gc import {}: {e}", import.name))?;
            Imported::Instruction { code, needs: Needs { params, result } }
        }
        name if name == gc.name => {
            let (ty, f) = gc.export(import.name).ok_or_else(|| format!("import {name}.{}: the other module has no such function", import.name))?;
            Imported::Function { ty, needs: needs_of(f)? }
        }
        _ => return Ok(Imported::Other),
    };
    if let Imported::Function { needs, .. } | Imported::Instruction { needs, .. } = &out {
        check_declaration(kernel, function, import, needs)?;
    }
    Ok(out)
}

fn needs_of(f: &wasmparser::FuncType) -> Result<Needs, String> {
    let params = f.params().iter().map(|&t| value_type(t)).collect::<Result<_, _>>()?;
    match f.results() {
        [] => Ok(Needs { params, result: None }),
        [one] => Ok(Needs { params, result: Some(value_type(*one)?) }),
        _ => Err("a function with more than one result is not called from here".into()),
    }
}

/// The Rust declaration of an import against what is needed: a reference is an i32 there.
fn check_declaration(kernel: &Kernel, function: u32, import: &Import, needs: &Needs) -> Result<(), String> {
    let declared = needs_of(kernel.function_type(kernel.functions[function as usize])?)?;
    let at = format!("import {}.{}", import.module, import.name);
    if declared.params.len() != needs.params.len() {
        return Err(format!("{at}: {} parameters in the Rust declaration, {} are needed", declared.params.len(), needs.params.len()));
    }
    let in_rust = |ty: ValType| if let ValType::Ref(_) = ty { ValType::I32 } else { ty };
    for (i, (&has, &need)) in declared.params.iter().zip(&needs.params).enumerate() {
        if has != in_rust(need) {
            return Err(format!("{at}: argument {} is {has:?} in the Rust declaration, {:?} is needed", i + 1, in_rust(need)));
        }
    }
    if declared.result != needs.result.map(in_rust) {
        return Err(format!("{at}: the result is another in the Rust declaration"));
    }
    Ok(())
}

type Meaning = (Option<Instruction<'static>>, Vec<ValType>, Option<ValType>);

/// `get:Node.width`: the instruction it names, with its types.
fn instruction(name: &str, gc: &GcModule) -> Result<Meaning, String> {
    let (op, rest) = name.split_once(':').ok_or("not known")?;
    let heap = |name: &str| gc.heap_type(name).ok_or_else(|| format!("no type {name}"));
    let id = |name: &str| gc.type_id(name).ok_or_else(|| format!("no type {name}"));
    // a type may have a dot in its name, a field has none
    let parts = || rest.rsplit_once('.').ok_or("not known");
    let field = || -> Result<_, String> {
        let (class, name) = parts()?;
        let id = id(class)?;
        let field = gc.field(id, name)?.ok_or_else(|| format!("no field {name} in {class}"))?;
        Ok((id, field))
    };
    // two types of one line, the first under the second
    let under = |a: &str, b: &str| -> Result<(), String> { if gc.is_under(id(a)?, id(b)?) { Ok(()) } else { Err(format!("{a} is no kind of {b}")) } };
    let of = |name: &str| heap(name).map(reference);
    Ok(match op {
        "isnull" => (Some(Instruction::RefIsNull), vec![of(rest)?], Some(ValType::I32)),
        "null" => (Some(Instruction::RefNull(heap(rest)?)), vec![], Some(of(rest)?)),
        "eq" => (Some(Instruction::RefEq), vec![of(rest)?; 2], Some(ValType::I32)),
        "get" => {
            let (id, f) = field()?;
            (Some(Instruction::StructGet { struct_type_index: id, field_index: f.index }), vec![reference(HeapType::Concrete(id))], Some(f.ty))
        }
        "set" => {
            let (id, f) = field()?;
            if !f.mutable {
                return Err("this field is not written".into());
            }
            (Some(Instruction::StructSet { struct_type_index: id, field_index: f.index }), vec![reference(HeapType::Concrete(id)), f.ty], None)
        }
        "callref" => {
            let id = id(rest)?;
            let mut needs = needs_of(gc.function(id).ok_or("no function type")?)?;
            needs.params.push(reference(HeapType::Concrete(id)));
            (Some(Instruction::CallRef(id)), needs.params, needs.result)
        }
        "test" => {
            let (from, to) = parts()?;
            under(to, from)?;
            (Some(Instruction::RefTestNonNull(heap(to)?)), vec![of(from)?], Some(ValType::I32))
        }
        "cast" => {
            let (from, to) = parts()?;
            under(to, from)?;
            (Some(Instruction::RefCastNullable(heap(to)?)), vec![of(from)?], Some(of(to)?))
        }
        "up" => {
            let (from, to) = parts()?;
            under(from, to)?;
            (None, vec![of(from)?], Some(of(to)?))
        }
        _ => return Err("not known".into()),
    })
}

//! What is read of the module made from TypeScript: its types with their names, and the functions it exports.

use std::collections::HashMap;

use wasm_encoder::reencode::{Reencode, RoundtripReencoder};
use wasm_encoder::{HeapType, IndirectNameMap, NameMap, TypeSection, ValType};
use wasmparser::{CompositeInnerType, ExternalKind, FuncType, KnownCustom, Name, Parser, Payload, StorageType, StructType, SubType, TypeRef};

#[derive(Default)]
pub struct GcModule<'a> {
    /// The name the kernel imports its functions by.
    pub name: &'a str,
    pub types: Vec<SubType>,
    /// The type section, to be written again as it is: the same definitions in the same order are the same types.
    pub type_section: TypeSection,
    ids: HashMap<&'a str, u32>,
    names: HashMap<u32, &'a str>,
    fields: HashMap<(u32, &'a str), u32>,
    pub type_names: NameMap,
    pub field_names: IndirectNameMap,
    /// The type of each exported function.
    exports: HashMap<&'a str, u32>,
}

/// A field: its place, what it holds, and whether it is written.
pub struct Field {
    pub index: u32,
    pub ty: ValType,
    pub mutable: bool,
}

pub fn value_type(ty: wasmparser::ValType) -> Result<ValType, String> {
    RoundtripReencoder.val_type(ty).map_err(|e| e.to_string())
}

impl<'a> GcModule<'a> {
    pub fn read(bytes: &'a [u8], name: &'a str) -> Result<Self, String> {
        let mut m = GcModule { name, ..GcModule::default() };
        let mut functions = Vec::new(); // the type of each function, the imported ones first
        let text = |e: wasmparser::Error| e.to_string();
        for payload in Parser::new(0).parse_all(bytes) {
            match payload.map_err(text)? {
                Payload::TypeSection(section) => {
                    for group in section.clone() {
                        m.types.extend(group.map_err(text)?.into_types());
                    }
                    RoundtripReencoder.parse_type_section(&mut m.type_section, section).map_err(|e| e.to_string())?;
                }
                Payload::ImportSection(section) => {
                    for import in section.into_imports() {
                        if let TypeRef::Func(ty) = import.map_err(text)?.ty {
                            functions.push(ty);
                        }
                    }
                }
                Payload::FunctionSection(section) => {
                    for ty in section {
                        functions.push(ty.map_err(text)?);
                    }
                }
                Payload::ExportSection(section) => {
                    for export in section {
                        let export = export.map_err(text)?;
                        if export.kind == ExternalKind::Func {
                            m.exports.insert(export.name, functions[export.index as usize]);
                        }
                    }
                }
                Payload::CustomSection(section) => {
                    if let KnownCustom::Name(names) = section.as_known() {
                        for name in names {
                            m.read_names(name.map_err(text)?).map_err(text)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(m)
    }

    fn read_names(&mut self, name: Name<'a>) -> wasmparser::Result<()> {
        match name {
            Name::Type(names) => {
                for n in names {
                    let n = n?;
                    self.ids.insert(n.name, n.index);
                    self.names.insert(n.index, n.name);
                    self.type_names.append(n.index, n.name);
                }
            }
            Name::Field(types) => {
                for ty in types {
                    let ty = ty?;
                    let mut fields = NameMap::new();
                    for n in ty.names {
                        let n = n?;
                        self.fields.insert((ty.index, n.name), n.index);
                        fields.append(n.index, n.name);
                    }
                    self.field_names.append(ty.index, &fields);
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn type_id(&self, name: &str) -> Option<u32> {
        self.ids.get(name).copied()
    }

    pub fn heap_type(&self, name: &str) -> Option<HeapType> {
        if name == "externref" { Some(HeapType::EXTERN) } else { self.type_id(name).map(HeapType::Concrete) }
    }

    pub fn show(&self, ty: HeapType) -> String {
        match ty {
            HeapType::Concrete(id) | HeapType::Exact(id) => self.names.get(&id).map_or_else(|| format!("type {id}"), |n| n.to_string()),
            HeapType::EXTERN => "externref".into(),
            HeapType::Abstract { ty, .. } => format!("{ty:?}"),
        }
    }

    fn structure(&self, id: u32) -> Option<&StructType> {
        match &self.types[id as usize].composite_type.inner {
            CompositeInnerType::Struct(s) => Some(s),
            _ => None,
        }
    }

    pub fn function(&self, id: u32) -> Option<&FuncType> {
        match &self.types[id as usize].composite_type.inner {
            CompositeInnerType::Func(f) => Some(f),
            _ => None,
        }
    }

    pub fn field(&self, id: u32, name: &str) -> Result<Option<Field>, String> {
        let (Some(&index), Some(s)) = (self.fields.get(&(id, name)), self.structure(id)) else { return Ok(None) };
        let field = &s.fields[index as usize];
        let ty = match field.element_type {
            StorageType::Val(ty) => value_type(ty)?,
            StorageType::I8 | StorageType::I16 => return Err(format!("{name}: a packed field is not read here")),
        };
        Ok(Some(Field { index, ty, mutable: field.mutable }))
    }

    /// Whether [a] is [b] or one of its subtypes.
    pub fn is_under(&self, a: u32, b: u32) -> bool {
        let up = |&t: &u32| self.types[t as usize].supertype_idxs.first().and_then(|i| i.unpack().as_module_index());
        std::iter::successors(Some(a), up).any(|t| t == b)
    }

    /// The type of an exported function.
    pub fn export(&self, name: &str) -> Option<(u32, &FuncType)> {
        let &id = self.exports.get(name)?;
        self.function(id).map(|f| (id, f))
    }
}

//! What is read of the module rustc made.

use std::collections::{HashMap, HashSet};

use wasmparser::{
    BinaryReader, CompositeInnerType, ElementItems, ExternalKind, FuncType, FunctionBody, KnownCustom, Name, Operator, OperatorsReader, Parser, Payload, SubType, TypeRef,
};

pub struct Import<'a> {
    pub module: &'a str,
    pub name: &'a str,
}

#[derive(Default)]
pub struct Kernel<'a> {
    pub bytes: &'a [u8],
    pub types: Vec<SubType>,
    /// The functions that are imported: the first of all functions.
    pub imports: Vec<Import<'a>>,
    /// The type of every function, imported or not.
    pub functions: Vec<u32>,
    pub bodies: Vec<FunctionBody<'a>>,
    pub exports: Vec<(&'a str, u32)>,
    /// The functions whose reference is taken: in a table, or by `ref.func`.
    pub in_table: HashSet<u32>,
    pub names: HashMap<u32, &'a str>,
}

impl<'a> Kernel<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self, String> {
        let mut k = Kernel { bytes, ..Kernel::default() };
        for payload in Parser::new(0).parse_all(bytes) {
            payload.and_then(|p| k.section(p)).map_err(|e| e.to_string())?;
        }
        Ok(k)
    }

    fn section(&mut self, payload: Payload<'a>) -> wasmparser::Result<()> {
        match payload {
            Payload::TypeSection(section) => {
                for group in section {
                    self.types.extend(group?.into_types());
                }
            }
            Payload::ImportSection(section) => {
                for import in section.into_imports() {
                    let import = import?;
                    if let TypeRef::Func(ty) = import.ty {
                        self.functions.push(ty);
                        self.imports.push(Import { module: import.module, name: import.name });
                    }
                }
            }
            Payload::FunctionSection(section) => {
                for ty in section {
                    self.functions.push(ty?);
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export?;
                    if export.kind == ExternalKind::Func {
                        self.exports.push((export.name, export.index));
                    }
                }
            }
            Payload::ElementSection(section) => {
                for element in section {
                    match element?.items {
                        ElementItems::Functions(functions) => {
                            for f in functions {
                                self.in_table.insert(f?);
                            }
                        }
                        ElementItems::Expressions(_, expressions) => {
                            for e in expressions {
                                self.references(e?.get_operators_reader())?;
                            }
                        }
                    }
                }
            }
            Payload::GlobalSection(section) => {
                for global in section {
                    self.references(global?.init_expr.get_operators_reader())?;
                }
            }
            Payload::CodeSectionEntry(body) => {
                self.references(body.get_operators_reader()?)?;
                self.bodies.push(body);
            }
            Payload::CustomSection(section) => {
                if let KnownCustom::Name(names) = section.as_known() {
                    for name in names {
                        if let Name::Function(names) = name? {
                            for n in names {
                                let n = n?;
                                self.names.insert(n.index, n.name);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn references(&mut self, operators: OperatorsReader<'a>) -> wasmparser::Result<()> {
        for op in operators {
            if let Operator::RefFunc { function_index } = op? {
                self.in_table.insert(function_index);
            }
        }
        Ok(())
    }

    pub fn function_type(&self, id: u32) -> Result<&FuncType, String> {
        match self.types.get(id as usize).map(|t| &t.composite_type.inner) {
            Some(CompositeInnerType::Func(f)) => Ok(f),
            _ => Err(format!("type {id} is no function type")),
        }
    }

    pub fn function_name(&self, function: u32) -> String {
        self.names.get(&function).map_or_else(|| format!("function {function}"), |n| format!("${n}"))
    }

    /// The instruction at a place of the module, as the text has it: `i32.add`.
    pub fn instruction_name(&self, offset: usize) -> String {
        let reader = BinaryReader::new(&self.bytes[offset..], offset as u64);
        let shown = OperatorsReader::new(reader).read().map_or_else(|_| "an instruction".into(), |op| format!("{op:?}"));
        let camel = shown.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
        let mut words = String::new();
        for c in camel.chars() {
            if c.is_ascii_uppercase() && !words.is_empty() {
                words.push('_');
            }
            words.push(c.to_ascii_lowercase());
        }
        match words.split_once('_') {
            Some((ty @ ("i32" | "i64" | "f32" | "f64" | "v128" | "memory" | "global" | "local" | "table" | "ref"), rest)) => format!("{ty}.{rest}"),
            _ => words,
        }
    }
}

//! The kernel written again: the other module's types first, references where they were found, instructions for the calls.

use wasm_encoder::reencode::{Error, Reencode, utils};
use wasm_encoder::{
    BlockType, CodeSection, EntityType, FuncType, Function, FunctionSection, ImportSection, Instruction, Module, NameMap, NameSection, RefType, TypeSection, ValType,
};
use wasmparser::{FunctionBody, KnownCustom, Operator, Validator, WasmFeatures};

use super::Linked;
use super::calls::Imported;
use super::gc_module::GcModule;
use super::infer::{Block, Found};
use super::kernel::Kernel;
use super::values::Value;

struct Rewriter<'k> {
    kernel: &'k Kernel<'k>,
    gc: &'k GcModule<'k>,
    found: &'k Found<'k>,
    /// The new index of each function; none of an import that became an instruction.
    functions: Vec<Option<u32>>,
    /// The function types that are new, after those of the kernel.
    made: Vec<FuncType>,
    /// The type of each function that has a body, and the types of the blocks in it.
    function_types: Vec<u32>,
    block_types: Vec<Vec<BlockType>>,
    next_body: usize,
    calls: usize,
}

type Res<T> = Result<T, Error<String>>;

fn refuse<T>(message: impl Into<String>) -> Res<T> {
    Err(Error::UserError(message.into()))
}

pub fn rewrite<'k>(kernel: &'k Kernel<'k>, gc: &'k GcModule<'k>, found: &'k Found<'k>) -> Result<Linked, String> {
    let mut next = 0..;
    let gone = |f: usize| matches!(found.imports.get(f), Some(Imported::Instruction { .. }));
    let functions = (0..kernel.functions.len()).map(|f| if gone(f) { None } else { next.next() }).collect();
    let mut r = Rewriter { kernel, gc, found, functions, made: Vec::new(), function_types: Vec::new(), block_types: Vec::new(), next_body: 0, calls: 0 };
    r.find_types().map_err(|e| e.to_string())?;
    let mut module = Module::new();
    r.parse_core_module(&mut module, wasmparser::Parser::new(0), kernel.bytes).map_err(|e| match e {
        Error::ParseError(e) => e.to_string(),
        e => e.to_string(),
    })?;
    let wasm = module.finish();
    let features = WasmFeatures::default() | WasmFeatures::GC | WasmFeatures::FUNCTION_REFERENCES;
    Validator::new_with_features(features).validate_all(&wasm).map_err(|e| format!("what was written is not valid: {e}"))?;
    let locals = found.functions.iter().flat_map(|f| &f.locals);
    Ok(Linked { references: locals.filter(|&&v| found.values.reference(v).is_some()).count(), wasm, calls: r.calls })
}

impl Rewriter<'_> {
    fn type_of(&self, v: Value) -> Option<ValType> {
        self.found.values.reference(v).map(|heap_type| ValType::Ref(RefType { nullable: true, heap_type }))
    }

    /// The types with the references that were found in them; none where there is none.
    fn with_references(&mut self, types: &[wasmparser::ValType], values: &[Value]) -> Res<Option<Vec<ValType>>> {
        if values.iter().all(|&v| self.type_of(v).is_none()) {
            return Ok(None);
        }
        types.iter().zip(values).map(|(&ty, &v)| self.type_of(v).map_or_else(|| self.val_type(ty), Ok)).collect::<Res<_>>().map(Some)
    }

    fn function_type(&mut self, was: u32, params: &[Value], results: &[Value]) -> Res<u32> {
        let kernel = self.kernel;
        let ty = kernel.function_type(was).map_err(Error::UserError)?;
        let types = [ty.params(), ty.results()].concat();
        let Some(types) = self.with_references(&types, &[params, results].concat())? else { return self.type_index(was) };
        let (params, results) = types.split_at(params.len());
        let ty = FuncType::new(params.iter().copied(), results.iter().copied());
        let at = self.made.iter().position(|m| *m == ty).unwrap_or_else(|| {
            self.made.push(ty);
            self.made.len() - 1
        });
        Ok((self.gc.types.len() + self.kernel.types.len() + at) as u32)
    }

    /// All types that are new, before anything is written.
    fn find_types(&mut self) -> Res<()> {
        let (kernel, found) = (self.kernel, self.found);
        for (i, body) in kernel.bodies.iter().enumerate() {
            let function = kernel.imports.len() + i;
            let f = &found.functions[function];
            let ty = self.function_type(kernel.functions[function], &f.params, &f.results)?;
            self.function_types.push(ty);
            let mut blocks = f.blocks.iter();
            let mut types = Vec::new();
            for op in body.get_operators_reader()? {
                if let Operator::Block { blockty } | Operator::Loop { blockty } | Operator::If { blockty } = op?
                    && let Some(block) = blocks.next()
                {
                    types.push(self.typed_block(blockty, block)?);
                }
            }
            self.block_types.push(types);
        }
        Ok(())
    }

    fn typed_block(&mut self, was: wasmparser::BlockType, block: &Block) -> Res<BlockType> {
        match was {
            wasmparser::BlockType::Type(_) => match self.type_of(block.results[0]) {
                Some(ty) => Ok(BlockType::Result(ty)),
                None => self.block_type(was),
            },
            wasmparser::BlockType::FuncType(id) => self.function_type(id, &block.params, &block.results).map(BlockType::FunctionType),
            wasmparser::BlockType::Empty => Ok(BlockType::Empty),
        }
    }

    fn names(&self) -> NameSection {
        let mut functions = NameMap::new();
        for (was, now) in self.functions.iter().enumerate() {
            if let (Some(now), Some(name)) = (now, self.kernel.names.get(&(was as u32))) {
                functions.append(*now, name);
            }
        }
        let mut names = NameSection::new();
        names.functions(&functions);
        names.types(&self.gc.type_names);
        names.fields(&self.gc.field_names);
        names
    }
}

impl Reencode for Rewriter<'_> {
    type Error = String;

    /// The types of the kernel come after those of the other module.
    fn type_index(&mut self, ty: u32) -> Res<u32> {
        Ok(self.gc.types.len() as u32 + ty)
    }

    fn function_index(&mut self, function: u32) -> Res<u32> {
        match self.functions[function as usize] {
            Some(now) => Ok(now),
            None => refuse(format!("{} is an instruction: it is called, nothing more", self.kernel.imports[function as usize].name)),
        }
    }

    fn parse_type_section(&mut self, types: &mut TypeSection, section: wasmparser::TypeSectionReader<'_>) -> Res<()> {
        *types = self.gc.type_section.clone();
        utils::parse_type_section(self, types, section)?;
        for ty in &self.made {
            types.ty().func_type(ty);
        }
        Ok(())
    }

    fn parse_import_section(&mut self, imports: &mut ImportSection, section: wasmparser::ImportSectionReader<'_>) -> Res<()> {
        let mut function = 0;
        for import in section.into_imports() {
            let import = import?;
            let ty = if let wasmparser::TypeRef::Func(_) = import.ty {
                function += 1;
                match &self.found.imports[function - 1] {
                    Imported::Instruction { .. } => continue,
                    Imported::Function { ty, .. } => EntityType::Function(*ty),
                    Imported::Other => self.entity_type(import.ty)?,
                }
            } else {
                self.entity_type(import.ty)?
            };
            imports.import(import.module, import.name, ty);
        }
        Ok(())
    }

    fn parse_function_section(&mut self, functions: &mut FunctionSection, _: wasmparser::FunctionSectionReader<'_>) -> Res<()> {
        for &ty in &self.function_types {
            functions.function(ty);
        }
        Ok(())
    }

    fn parse_function_body(&mut self, code: &mut CodeSection, body: FunctionBody<'_>) -> Res<()> {
        let index = self.next_body;
        self.next_body += 1;
        let found = self.found;
        let me = &found.functions[self.kernel.imports.len() + index];
        let mut locals = Vec::new();
        for (&v, &ty) in me.locals.iter().zip(&me.local_types).skip(me.params.len()) {
            locals.push(self.type_of(v).map_or_else(|| self.val_type(ty), Ok)?);
        }
        // What the other module takes as never null (`(ref $T)`): a reference of the kernel may be null (Ref::null()), so the
        // arguments of such a call go through locals, and each of those is tested where it is handed over.
        let strict = |function: u32| match found.imports.get(function as usize) {
            Some(Imported::Function { needs, .. } | Imported::Instruction { needs, .. }) => {
                Some(needs).filter(|n| n.params.iter().any(|p| matches!(p, ValType::Ref(r) if !r.nullable)))
            }
            _ => None,
        };
        let mut spills = Vec::new();
        for op in body.get_operators_reader()? {
            if let Operator::Call { function_index } = op?
                && let Some(needs) = strict(function_index)
            {
                spills.push((me.locals.len() + locals.len() - (me.locals.len() - me.params.len())) as u32);
                locals.extend(needs.params.iter().map(|&p| match p {
                    ValType::Ref(r) => ValType::Ref(RefType { nullable: true, heap_type: r.heap_type }),
                    other => other,
                }));
            }
        }
        let mut spills = spills.into_iter();
        let mut blocks = std::mem::take(&mut self.block_types[index]).into_iter();
        let mut selects = me.selects.iter();
        let mut out = Function::new_with_locals_types(locals);
        for op in body.get_operators_reader()? {
            let op = op?;
            if let Operator::Call { function_index } = &op
                && let Some(needs) = strict(*function_index)
            {
                let first = spills.next().expect("counted above");
                for i in (0..needs.params.len() as u32).rev() {
                    out.instruction(&Instruction::LocalSet(first + i));
                }
                for (i, p) in needs.params.iter().enumerate() {
                    out.instruction(&Instruction::LocalGet(first + i as u32));
                    if matches!(p, ValType::Ref(r) if !r.nullable) {
                        out.instruction(&Instruction::RefAsNonNull);
                    }
                }
            }
            let written = match &op {
                Operator::Block { .. } => blocks.next().map(Instruction::Block),
                Operator::Loop { .. } => blocks.next().map(Instruction::Loop),
                Operator::If { .. } => blocks.next().map(Instruction::If),
                Operator::Select | Operator::TypedSelect { .. } => selects.next().copied().flatten().and_then(|v| self.type_of(v)).map(Instruction::TypedSelect),
                Operator::Call { function_index } => match found.imports.get(*function_index as usize) {
                    Some(Imported::Instruction { code, .. }) => {
                        self.calls += 1;
                        let Some(code) = code else { continue };
                        Some(code.clone())
                    }
                    _ => None,
                },
                _ => None,
            };
            match written {
                Some(written) => out.instruction(&written),
                None => out.instruction(&self.instruction(op)?),
            };
        }
        code.function(&out);
        Ok(())
    }

    /// The names are written anew; what rustc says of itself is left out.
    fn parse_custom_section(&mut self, module: &mut Module, section: wasmparser::CustomSectionReader<'_>) -> Res<()> {
        if let KnownCustom::Name(_) = section.as_known() {
            module.section(&self.names());
        }
        Ok(())
    }
}

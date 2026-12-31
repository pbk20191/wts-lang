//! Which values of the kernel hold a reference: every function is walked with the values on its operand stack.

use wasm_encoder::ValType;
use wasmparser::{BlockType, FrameKind, FuncType, ModuleArity, Operator, RefType, SubType};

use super::calls::{Imported, imported, kind};
use super::gc_module::{GcModule, value_type};
use super::kernel::Kernel;
use super::signatures::Signature;
use super::values::{Kind, Value, Values, What};

/// The values a function takes and gives; of one with a body, those inside too, in the order they are met.
#[derive(Default)]
pub struct Function {
    pub params: Vec<Value>,
    pub results: Vec<Value>,
    /// The params and the locals.
    pub locals: Vec<Value>,
    pub local_types: Vec<wasmparser::ValType>,
    pub blocks: Vec<Block>,
    /// Of each `select`; none where it is never reached.
    pub selects: Vec<Option<Value>>,
}

#[derive(Clone, Default)]
pub struct Block {
    pub params: Vec<Value>,
    pub results: Vec<Value>,
}

pub struct Found<'k> {
    pub values: Values<'k>,
    pub imports: Vec<Imported>,
    pub functions: Vec<Function>,
}

pub fn infer<'k>(kernel: &'k Kernel<'k>, gc: &'k GcModule<'k>, declared: Option<&[Signature]>) -> Result<Found<'k>, String> {
    let mut found = Found { values: Values::new(kernel, gc), imports: Vec::new(), functions: Vec::new() };
    for f in 0..kernel.imports.len() as u32 {
        found.add_import(kernel, gc, f)?;
    }
    for f in kernel.imports.len()..kernel.functions.len() {
        found.add_function(kernel, f as u32)?;
    }
    if let Some(declared) = declared {
        found.declare(kernel, declared)?;
    }
    for &function in &kernel.in_table {
        // it is called through the table, where all is numbers
        let f = &found.functions[function as usize];
        for v in [f.params.clone(), f.results.clone()].concat() {
            found.values.decide(v, Kind::Number, What::InTable { function }, function)?;
        }
    }
    for function in kernel.imports.len()..kernel.functions.len() {
        Walk::new(kernel, &mut found, function as u32)?.run()?;
    }
    Ok(found)
}

impl Found<'_> {
    fn add_import(&mut self, kernel: &Kernel, gc: &GcModule, function: u32) -> Result<(), String> {
        let import = imported(kernel, function, gc)?;
        let mut f = Function::default();
        let argument = |i: usize| What::ImportArgument { function, index: i as u32 };
        if let Imported::Function { needs, .. } | Imported::Instruction { needs, .. } = &import {
            f.params = needs.params.iter().enumerate().map(|(i, &ty)| self.values.add(argument(i), Some(kind(ty)))).collect();
            f.results = needs.result.iter().map(|&ty| self.values.add(What::Result { function }, Some(kind(ty)))).collect();
        } else {
            let ty = kernel.function_type(kernel.functions[function as usize])?;
            f.params = (0..ty.params().len()).map(|i| self.values.add(argument(i), Some(Kind::Number))).collect();
            f.results = ty.results().iter().map(|_| self.values.add(What::Result { function }, Some(Kind::Number))).collect();
        }
        self.imports.push(import);
        self.functions.push(f);
        Ok(())
    }

    fn add_function(&mut self, kernel: &Kernel, function: u32) -> Result<(), String> {
        let ty = kernel.function_type(kernel.functions[function as usize])?;
        let mut f = Function { local_types: ty.params().to_vec(), ..Function::default() };
        let body = &kernel.bodies[function as usize - kernel.imports.len()];
        for group in body.get_locals_reader().map_err(|e| e.to_string())? {
            let (count, ty) = group.map_err(|e| e.to_string())?;
            f.local_types.extend(std::iter::repeat_n(ty, count as usize));
        }
        f.locals = f.local_types.iter().enumerate().map(|(i, &ty)| self.values.of_type(What::Local { function, index: i as u32 }, ty)).collect();
        f.params = f.locals[..ty.params().len()].to_vec();
        f.results = ty.results().iter().map(|&ty| self.values.of_type(What::Result { function }, ty)).collect();
        self.functions.push(f);
        Ok(())
    }

    /// The types of the exports, as they are declared: all of them, and nothing else.
    fn declare(&mut self, kernel: &Kernel, declared: &[Signature]) -> Result<(), String> {
        for s in declared {
            if !kernel.exports.iter().any(|(name, _)| *name == s.name) {
                return Err(format!("signatures: the kernel exports no function {}", s.name));
            }
        }
        for (export, &(name, function)) in kernel.exports.iter().enumerate() {
            let Some(s) = declared.iter().find(|s| s.name == name) else { return Err(format!("signatures: {name} is exported and not declared")) };
            let ty = kernel.function_type(kernel.functions[function as usize])?;
            let in_kernel = (ty.params(), ty.results());
            if in_kernel.0.len() != s.params.len() || in_kernel.1.len() != usize::from(s.result.is_some()) {
                return Err(format!("signatures: {name} has {} parameters and {} results in the kernel", in_kernel.0.len(), in_kernel.1.len()));
            }
            let f = &self.functions[function as usize];
            let values = [f.params.clone(), f.results.clone()].concat();
            let types = in_kernel.0.iter().chain(in_kernel.1);
            for (i, ((v, &has), &says)) in values.into_iter().zip(types).zip(s.params.iter().chain(&s.result)).enumerate() {
                let argument = (i < s.params.len()).then_some(i as u32);
                let in_rust = if let ValType::Ref(_) = says { ValType::I32 } else { says };
                if value_type(has)? != in_rust {
                    let place = argument.map_or("its result".to_string(), |i| format!("argument {}", i + 1));
                    return Err(format!("signatures: {name}: {place} is {has} in the kernel"));
                }
                self.values.decide(v, kind(says), What::Declared { export: export as u32, argument }, function)?;
            }
        }
        Ok(())
    }
}

/// A block that is open.
struct Open {
    block: Block,
    ty: BlockType,
    kind: FrameKind,
    /// How many values lay on the stack before it.
    height: usize,
    /// What follows a jump is never reached: any value may be taken from the stack.
    unreachable: bool,
}

struct Walk<'w, 'k> {
    kernel: &'k Kernel<'k>,
    found: &'w mut Found<'k>,
    function: u32,
    stack: Vec<Option<Value>>,
    open: Vec<Open>,
    blocks: Vec<Block>,
    selects: Vec<Option<Value>>,
}

impl<'w, 'k> Walk<'w, 'k> {
    fn new(kernel: &'k Kernel<'k>, found: &'w mut Found<'k>, function: u32) -> Result<Self, String> {
        let me = &found.functions[function as usize];
        let block = Block { params: Vec::new(), results: me.results.clone() };
        let ty = BlockType::FuncType(kernel.functions[function as usize]);
        let open = vec![Open { block, ty, kind: FrameKind::Block, height: 0, unreachable: false }];
        Ok(Walk { kernel, found, function, stack: Vec::new(), open, blocks: Vec::new(), selects: Vec::new() })
    }

    fn run(mut self) -> Result<(), String> {
        let body = &self.kernel.bodies[self.function as usize - self.kernel.imports.len()];
        let operators = body.get_operators_reader().map_err(|e| e.to_string())?;
        for op in operators.into_iter_with_offsets() {
            let (op, at) = op.map_err(|e| e.to_string())?;
            self.step(&op, at as usize)?;
        }
        let me = &mut self.found.functions[self.function as usize];
        me.blocks = self.blocks;
        me.selects = self.selects;
        Ok(())
    }

    fn top(&mut self) -> &mut Open {
        self.open.last_mut().expect("the function's own block is open")
    }

    fn pop(&mut self) -> Result<Option<Value>, String> {
        let (height, unreachable) = (self.top().height, self.top().unreachable);
        if self.stack.len() > height {
            return Ok(self.stack.pop().flatten());
        }
        if unreachable { Ok(None) } else { Err(format!("{}: a value is missing on the stack", self.kernel.function_name(self.function))) }
    }

    fn push(&mut self, values: &[Value]) {
        self.stack.extend(values.iter().map(|&v| Some(v)));
    }

    fn join(&mut self, a: Option<Value>, b: Option<Value>) -> Result<(), String> {
        match (a, b) {
            (Some(a), Some(b)) => self.found.values.join(a, b, self.function),
            _ => Ok(()),
        }
    }

    /// Takes as many values as [to] has from the stack: each is the one it goes to.
    fn pop_into(&mut self, to: &[Value]) -> Result<Vec<Option<Value>>, String> {
        let mut taken = vec![None; to.len()];
        for (i, &v) in to.iter().enumerate().rev() {
            taken[i] = self.pop()?;
            self.join(Some(v), taken[i])?;
        }
        Ok(taken)
    }

    fn pop_number(&mut self, at: usize) -> Result<(), String> {
        match self.pop()? {
            Some(v) => self.found.values.decide(v, Kind::Number, What::Operand { of: at }, self.function),
            None => Ok(()),
        }
    }

    /// The rest of the block is never reached.
    fn leave(&mut self) {
        let height = self.top().height;
        self.stack.truncate(height);
        self.top().unreachable = true;
    }

    /// What a jump to a label carries.
    fn label(&self, depth: u32) -> Result<Vec<Value>, String> {
        let open = self.open.len().checked_sub(1 + depth as usize).map(|i| &self.open[i]).ok_or("a jump to no block")?;
        Ok(if open.kind == FrameKind::Loop { open.block.params.clone() } else { open.block.results.clone() })
    }

    fn enter(&mut self, ty: BlockType, kind: FrameKind) -> Result<(), String> {
        let (params, results) = match ty {
            BlockType::Empty => (vec![], vec![]),
            BlockType::Type(t) => (vec![], vec![t]),
            BlockType::FuncType(id) => {
                let f = self.kernel.function_type(id)?;
                (f.params().to_vec(), f.results().to_vec())
            }
        };
        let what = What::Block { function: self.function };
        let mut values = |types: Vec<_>| types.into_iter().map(|t| self.found.values.of_type(what, t)).collect::<Vec<_>>();
        let block = Block { params: values(params), results: values(results) };
        self.pop_into(&block.params)?;
        self.open.push(Open { block: block.clone(), ty, kind, height: self.stack.len(), unreachable: false });
        self.push(&block.params);
        self.blocks.push(block);
        Ok(())
    }

    fn end(&mut self) -> Result<(), String> {
        let results = self.top().block.results.clone();
        self.pop_into(&results)?;
        let closed = self.open.pop().ok_or("an end of no block")?;
        self.stack.truncate(closed.height);
        if closed.kind == FrameKind::If {
            // no else: what was given goes through
            for (&p, &r) in closed.block.params.iter().zip(&closed.block.results) {
                self.join(Some(p), Some(r))?;
            }
        }
        self.push(&results);
        Ok(())
    }

    fn select(&mut self, at: usize) -> Result<(), String> {
        self.pop_number(at)?;
        let (b, a) = (self.pop()?, self.pop()?);
        self.join(a, b)?;
        self.selects.push(a.or(b));
        self.stack.push(a.or(b));
        Ok(())
    }

    fn local(&self, index: u32) -> Value {
        self.found.functions[self.function as usize].locals[index as usize]
    }

    fn step(&mut self, op: &Operator, at: usize) -> Result<(), String> {
        match op {
            Operator::LocalGet { local_index } => self.stack.push(Some(self.local(*local_index))),
            Operator::LocalSet { local_index } => {
                self.pop_into(&[self.local(*local_index)])?;
            }
            Operator::LocalTee { local_index } => {
                let local = self.local(*local_index);
                self.pop_into(&[local])?;
                self.push(&[local]);
            }
            Operator::Call { function_index } => {
                let f = &self.found.functions[*function_index as usize];
                let (params, results) = (f.params.clone(), f.results.clone());
                self.pop_into(&params)?;
                self.push(&results);
            }
            Operator::Drop => {
                self.pop()?;
            }
            Operator::Select | Operator::TypedSelect { .. } => self.select(at)?,
            Operator::Block { blockty } => self.enter(*blockty, FrameKind::Block)?,
            Operator::Loop { blockty } => self.enter(*blockty, FrameKind::Loop)?,
            Operator::If { blockty } => {
                self.pop_number(at)?;
                self.enter(*blockty, FrameKind::If)?;
            }
            Operator::Else => {
                let block = self.top().block.clone();
                self.pop_into(&block.results)?;
                let height = self.top().height;
                self.stack.truncate(height);
                self.top().unreachable = false;
                self.top().kind = FrameKind::Else;
                self.push(&block.params);
            }
            Operator::End => self.end()?,
            Operator::Br { relative_depth } => {
                self.pop_into(&self.label(*relative_depth)?)?;
                self.leave();
            }
            Operator::BrIf { relative_depth } => {
                self.pop_number(at)?;
                let taken = self.pop_into(&self.label(*relative_depth)?)?;
                self.stack.extend(taken);
            }
            Operator::BrTable { targets } => {
                self.pop_number(at)?;
                let taken = self.pop_into(&self.label(targets.default())?)?;
                for depth in targets.targets() {
                    for (v, to) in taken.iter().zip(self.label(depth.map_err(|e| e.to_string())?)?) {
                        self.join(Some(to), *v)?;
                    }
                }
                self.leave();
            }
            Operator::Return => {
                let results = self.open[0].block.results.clone();
                self.pop_into(&results)?;
                self.leave();
            }
            Operator::Unreachable => self.leave(),
            _ => self.other(op, at)?,
        }
        Ok(())
    }

    /// Every other instruction works on numbers.
    fn other(&mut self, op: &Operator, at: usize) -> Result<(), String> {
        let jumps = matches!(
            op,
            Operator::ReturnCall { .. }
                | Operator::ReturnCallIndirect { .. }
                | Operator::ReturnCallRef { .. }
                | Operator::Try { .. }
                | Operator::TryTable { .. }
                | Operator::Catch { .. }
                | Operator::CatchAll
                | Operator::Delegate { .. }
                | Operator::Throw { .. }
                | Operator::ThrowRef
                | Operator::Rethrow { .. }
                | Operator::BrOnNull { .. }
                | Operator::BrOnNonNull { .. }
                | Operator::BrOnCast { .. }
                | Operator::BrOnCastFail { .. }
        );
        let arity = if jumps { None } else { op.operator_arity(self) };
        let Some((takes, gives)) = arity else {
            return Err(format!("{}: {} is not known here", self.kernel.function_name(self.function), self.kernel.instruction_name(at)));
        };
        for _ in 0..takes {
            self.pop_number(at)?;
        }
        for _ in 0..gives {
            let v = self.found.values.add(What::Made { by: at }, Some(Kind::Number));
            self.stack.push(Some(v));
        }
        Ok(())
    }
}

impl ModuleArity for Walk<'_, '_> {
    fn sub_type_at(&self, type_idx: u32) -> Option<&SubType> {
        self.kernel.types.get(type_idx as usize)
    }

    fn tag_type_arity(&self, _: u32) -> Option<(u32, u32)> {
        None
    }

    fn type_index_of_function(&self, function_idx: u32) -> Option<u32> {
        self.kernel.functions.get(function_idx as usize).copied()
    }

    fn func_type_of_cont_type(&self, _: &wasmparser::ContType) -> Option<&FuncType> {
        None
    }

    fn sub_type_of_ref_type(&self, _: &RefType) -> Option<&SubType> {
        None
    }

    fn control_stack_height(&self) -> u32 {
        self.open.len() as u32
    }

    fn label_block(&self, depth: u32) -> Option<(BlockType, FrameKind)> {
        let i = self.open.len().checked_sub(1 + depth as usize)?;
        Some((self.open[i].ty, self.open[i].kind))
    }
}

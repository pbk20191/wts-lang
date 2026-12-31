//! What holds what: values that are one value are joined, and each set is undecided, a number, or a reference to one type.

use wasm_encoder::HeapType;

use super::gc_module::GcModule;
use super::kernel::Kernel;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Number,
    Reference(HeapType),
}

/// Which value it is, for a message. A function is its index in the kernel, an instruction its place in the file.
#[derive(Clone, Copy)]
pub enum What {
    Local { function: u32, index: u32 },
    Result { function: u32 },
    ImportArgument { function: u32, index: u32 },
    Declared { export: u32, argument: Option<u32> },
    Block { function: u32 },
    InTable { function: u32 },
    Operand { of: usize },
    Made { by: usize },
}

pub type Value = u32;

struct Entry {
    up: Option<Value>,
    kind: Option<Kind>,
    what: What,
}

pub struct Values<'k> {
    entries: Vec<Entry>,
    kernel: &'k Kernel<'k>,
    gc: &'k GcModule<'k>,
}

impl<'k> Values<'k> {
    pub fn new(kernel: &'k Kernel<'k>, gc: &'k GcModule<'k>) -> Self {
        Values { entries: Vec::new(), kernel, gc }
    }

    pub fn add(&mut self, what: What, kind: Option<Kind>) -> Value {
        self.entries.push(Entry { up: None, kind, what });
        (self.entries.len() - 1) as Value
    }

    /// A value of the kernel: only an i32 may turn out to be a reference.
    pub fn of_type(&mut self, what: What, ty: wasmparser::ValType) -> Value {
        self.add(what, if ty == wasmparser::ValType::I32 { None } else { Some(Kind::Number) })
    }

    fn root(&self, mut v: Value) -> Value {
        while let Some(up) = self.entries[v as usize].up {
            v = up;
        }
        v
    }

    fn root_short(&mut self, v: Value) -> Value {
        let root = self.root(v);
        if v != root {
            self.entries[v as usize].up = Some(root);
        }
        root
    }

    /// The type it is a reference to, when it is one. What nothing says anything of is a number.
    pub fn reference(&self, v: Value) -> Option<HeapType> {
        match self.entries[self.root(v) as usize].kind {
            Some(Kind::Reference(ty)) => Some(ty),
            _ => None,
        }
    }

    /// [function]: where they meet.
    pub fn join(&mut self, a: Value, b: Value, function: u32) -> Result<(), String> {
        let (a, b) = (self.root_short(a), self.root_short(b));
        if a == b {
            return Ok(());
        }
        match (self.entries[a as usize].kind, self.entries[b as usize].kind) {
            (Some(x), Some(y)) if x == y => {} // both are decided: nothing more can come of it
            (Some(x), Some(y)) => return Err(self.conflict((a, x), (b, y), function)),
            (None, Some(_)) => self.entries[a as usize].up = Some(b),
            (_, None) => self.entries[b as usize].up = Some(a),
        }
        Ok(())
    }

    /// It is used as [kind] by [what].
    pub fn decide(&mut self, v: Value, kind: Kind, what: What, function: u32) -> Result<(), String> {
        let other = self.add(what, Some(kind));
        self.join(v, other, function)
    }

    fn conflict(&self, a: (Value, Kind), b: (Value, Kind), function: u32) -> String {
        let say = |(v, kind): (Value, Kind)| {
            let kind = match kind {
                Kind::Number => "a number".into(),
                Kind::Reference(ty) => format!("a reference to {}", self.gc.show(ty)),
            };
            format!("{} is {kind}", self.show(self.entries[v as usize].what))
        };
        // the reference first, whichever way they met
        let (a, b) = if a.1 == Kind::Number { (b, a) } else { (a, b) };
        format!("{}: {} and {}, and they are one value. A reference is a local, an argument or a result, nothing more.", self.kernel.function_name(function), say(a), say(b))
    }

    fn show(&self, what: What) -> String {
        let name = |f| self.kernel.function_name(f);
        let import = |f: u32| self.kernel.imports.get(f as usize).map_or_else(|| name(f), |i| i.name.to_string());
        match what {
            What::Local { function, index } => format!("local {index} of {}", name(function)),
            What::Result { function } => format!("the result of {}", import(function)),
            What::ImportArgument { function, index } => format!("argument {} of {}", index + 1, import(function)),
            What::Declared { export, argument: Some(i) } => format!("argument {} of {} in the signatures", i + 1, self.kernel.exports[export as usize].0),
            What::Declared { export, argument: None } => format!("the result of {} in the signatures", self.kernel.exports[export as usize].0),
            What::Block { function } => format!("a value of a block in {}", name(function)),
            What::InTable { function } => format!("{}, a function in a table,", name(function)),
            What::Operand { of } => format!("an operand of {}", self.kernel.instruction_name(of)),
            What::Made { by } => format!("the result of {}", self.kernel.instruction_name(by)),
        }
    }
}

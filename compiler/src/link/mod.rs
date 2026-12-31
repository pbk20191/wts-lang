//! `wtsc link-rust`: Rust (LLVM) that works on the objects of the module made from TypeScript.
//!
//! rustc and LLVM hold a reference as an i32 and work on it by imports of the module "gc", whose names say the instruction
//! (`get:Node.width`). This finds which params, locals, results and blocks hold a reference (what is given to or comes from
//! such an import, and all that meets it), gives them the type of the reference, and puts the instruction in the place of each
//! call. A value that is a reference and a number at once (stored in memory, counted with, given to the outside as a number)
//! stops the build: nothing is repaired.

mod calls;
mod gc_module;
mod infer;
mod kernel;
mod rewrite;
mod signatures;
mod values;

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::temporary::TemporaryFolder;

/// Never `--all-features`: only what the browsers have.
const FEATURES: [&str; 7] =
    ["--enable-gc", "--enable-simd", "--enable-reference-types", "--enable-nontrapping-float-to-int", "--enable-bulk-memory", "--enable-mutable-globals", "--enable-sign-ext"];

pub struct Linked {
    pub wasm: Vec<u8>,
    /// Params and locals that hold a reference.
    pub references: usize,
    /// Calls that became instructions.
    pub calls: usize,
}

/// Binaryen, binary out.
fn binaryen(wasm_opt: &str, from: &Path, pass: Option<&str>, to: PathBuf) -> Result<Vec<u8>, String> {
    let out = Command::new(wasm_opt).arg(from).args(FEATURES).arg("-g").args(pass).arg("-o").arg(&to).output().map_err(|e| format!("{wasm_opt}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{wasm_opt} {}: {}", from.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    read(&to)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// [signatures]: the text of a declaration of the exports, one `name: (Node, f64) -> Node` a line.
/// [module]: the name the kernel imports the functions of the other module by.
pub fn link(wasm_opt: &str, kernel: &Path, gc: &Path, module: &str, signatures: Option<&str>) -> Result<Linked, String> {
    let folder = TemporaryFolder::new()?;
    // one local a value: LLVM keeps a number and then a reference in the same local
    let kernel_bytes = binaryen(wasm_opt, kernel, Some("--ssa"), folder.path().join("kernel.wasm"))?;
    let gc_bytes = if gc.extension().is_some_and(|e| e == "wat") { binaryen(wasm_opt, gc, None, folder.path().join("gc.wasm"))? } else { read(gc)? };

    let gc = gc_module::GcModule::read(&gc_bytes, module).map_err(|e| format!("{}: {e}", gc.display()))?;
    let kernel = kernel::Kernel::read(&kernel_bytes).map_err(|e| format!("{}: {e}", kernel.display()))?;
    let declared = signatures.map(|text| signatures::parse(text, &gc)).transpose()?;
    let found = infer::infer(&kernel, &gc, declared.as_deref())?;
    rewrite::rewrite(&kernel, &gc, &found)
}

//! PROBE: the core of wtsc (texts of the sources and flags in, WAT or what is wrong out) for wasm32-unknown-unknown.
//! Left out: main.rs (arguments, stdout), temporary.rs (a folder on the disk), link/ (wasm-opt, a process; wasm-encoder),
//! lsp.rs (lsp-server, threads, stdio), bind.rs (only bind-rust uses it).
#![allow(dead_code)]

macro_rules! core {
    ($($m:ident = $p:literal)*) => { $( #[path = $p] mod $m; )* }
}
core!(meta = "../../compiler/src/meta.rs" access = "../../compiler/src/access.rs" absent = "../../compiler/src/absent.rs" alias = "../../compiler/src/alias.rs" infer = "../../compiler/src/infer.rs" ambient = "../../compiler/src/ambient.rs" calls = "../../compiler/src/calls.rs" callee = "../../compiler/src/callee.rs" segments = "../../compiler/src/segments.rs"
    closures = "../../compiler/src/closures.rs" compiler = "../../compiler/src/compiler.rs" constants = "../../compiler/src/constants.rs"
    construct = "../../compiler/src/construct.rs" declarations = "../../compiler/src/declarations.rs"
    decorators = "../../compiler/src/decorators.rs" emit = "../../compiler/src/emit.rs" enums = "../../compiler/src/enums.rs" expressions = "../../compiler/src/expressions.rs"
    failure = "../../compiler/src/failure.rs" generics = "../../compiler/src/generics.rs" interfaces = "../../compiler/src/interfaces.rs"
    intrinsics = "../../compiler/src/intrinsics.rs" iteration = "../../compiler/src/iteration.rs" maybe = "../../compiler/src/maybe.rs" module = "../../compiler/src/module.rs" groups = "../../compiler/src/groups.rs" builtins = "../../compiler/src/builtins.rs"
    named = "../../compiler/src/named.rs" narrow = "../../compiler/src/narrow.rs" top = "../../compiler/src/top.rs" jspi = "../../compiler/src/jspi.rs" nulls = "../../compiler/src/nulls.rs" locals = "../../compiler/src/locals.rs" outside = "../../compiler/src/outside.rs"
    places = "../../compiler/src/places.rs" source = "../../compiler/src/source.rs" statements = "../../compiler/src/statements.rs"
    strings = "../../compiler/src/strings.rs" syntax = "../../compiler/src/syntax.rs" types = "../../compiler/src/types.rs"
    tuning = "../../compiler/src/tuning.rs" vectorize = "../../compiler/src/vectorize.rs" variables = "../../compiler/src/variables.rs" views = "../../compiler/src/views.rs"
    features = "../../compiler/src/features.rs" fields = "../../compiler/src/fields.rs" sound = "../../compiler/src/sound.rs" shared = "../../compiler/src/shared.rs"
    simd = "../../compiler/src/simd.rs" untaken = "../../compiler/src/untaken.rs" vobject = "../../compiler/src/vobject.rs" foreign = "../../compiler/src/foreign.rs");
mod files {
    include!(concat!(env!("OUT_DIR"), "/files.rs"));
}

mod vfs {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::Path;
    thread_local! { pub static FILES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()); }
    pub fn absolute(path: impl AsRef<Path>) -> std::io::Result<std::path::PathBuf> {
        Ok(path.as_ref().to_path_buf())
    }
    pub fn read_to_string(path: impl AsRef<Path>) -> std::io::Result<String> {
        let key = path.as_ref().to_string_lossy().replace('\\', "/");
        FILES.with(|f| f.borrow().get(&key).cloned()).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "not in the map of sources"))
    }
}

use std::cell::RefCell;
use std::path::PathBuf;

#[derive(Default)]
struct State {
    entries: Vec<PathBuf>,
    modules: Vec<(String, PathBuf)>,
    out: Vec<u8>,
}
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

unsafe fn text(ptr: *const u8, len: usize) -> String {
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned()
}

#[unsafe(no_mangle)]
pub extern "C" fn wtsc_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// A source: its path (with `/`, from the root) and its text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_file(path: *const u8, path_len: usize, body: *const u8, body_len: usize) {
    let (path, body) = unsafe { (text(path, path_len), text(body, body_len)) };
    vfs::FILES.with(|f| f.borrow_mut().insert(path, body));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_entry(path: *const u8, len: usize) {
    let path = unsafe { text(path, len) };
    STATE.with(|s| s.borrow_mut().entries.push(path.into()));
}

/// --import name=path
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_import(name: *const u8, name_len: usize, path: *const u8, path_len: usize) {
    let (name, path) = unsafe { (text(name, name_len), text(path, path_len)) };
    STATE.with(|s| s.borrow_mut().modules.push((name, path.into())));
}

/// flags: 1 --export-all, 2 -g, 4 --reporter. 0: the WAT is the output; 1: what is wrong is.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_compile(flags: u32) -> u32 {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let table = files::ModuleTable(s.modules.clone(), flags & 4 != 0, Vec::new());
        let (code, out) = match compiler::compile(&s.entries, &table, flags & 1 != 0, flags & 2 != 0) {
            Ok(made) => (0, made.wat),
            Err(said) => (1, said),
        };
        s.out = out.into_bytes();
        code
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn wtsc_out_ptr() -> *const u8 {
    STATE.with(|s| s.borrow().out.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn wtsc_out_len() -> usize {
    STATE.with(|s| s.borrow().out.len())
}

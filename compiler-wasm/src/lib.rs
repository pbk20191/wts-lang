//! The language server and the compiler of WebAssembly TypeScript as a Wasm module (wasm32-unknown-unknown), for the browser: the
//! library of ../compiler, its files given by the one who holds it (server.mjs) rather than read from a disk.
//!
//! Texts go in and out through the module's memory: [wtsc_alloc] a place, the bytes written there, their place and length given to a
//! function; what a function answers is at [wtsc_out_ptr], [wtsc_out_len] bytes long, until the next call.
//!
//! The server (lsp_core.rs of the compiler) is that of `wtsc lsp`: [wtsc_lsp] takes a message of the editor and answers the messages
//! to send; [wtsc_lsp_waiting] says that a run waits for the moment after the last key, and [wtsc_lsp_tick] makes it. A build reads
//! the files given ([wtsc_file]); one that it looked for and that was not given is in [wtsc_missing], and once it is given,
//! [wtsc_lsp_again] runs the open files again at the next tick. A fault of the compiler stops the instance (panic = "abort"): the one
//! who holds it makes another and gives it the files and the open documents again.
//!
//! [wtsc_compile] is the build of `wtsc` itself: the files given, [wtsc_entry] and [wtsc_import], WAT or what is wrong out; [wtsc_wat]
//! makes the binary of a WAT, with no pass of wasm-opt.

use std::cell::RefCell;
use std::path::PathBuf;

use serde_json::Value;
use wtsc::{Build, LanguageServer};

thread_local! {
    /// The server, which holds the files as they lie (given by [wtsc_file]) and the texts that the editor has not saved.
    static SERVER: RefCell<LanguageServer> = RefCell::new(LanguageServer::new(Build::default().disk(false)));
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// What [wtsc_compile] builds.
    static ENTRIES: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static MODULES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

fn answer(out: impl Into<Vec<u8>>) {
    OUT.with(|o| *o.borrow_mut() = out.into());
}

unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(ptr, len) } }
}

unsafe fn text(ptr: *const u8, len: usize) -> String {
    String::from_utf8_lossy(unsafe { bytes(ptr, len) }).into_owned()
}

/// A place of [len] bytes, to write a text to; it is the callee's after the call it is given to.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Gives back a place of [wtsc_alloc] (every function below gives back those it is given).
unsafe fn free(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len.max(1)) });
}

#[unsafe(no_mangle)]
pub extern "C" fn wtsc_out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn wtsc_out_len() -> usize {
    OUT.with(|o| o.borrow().len())
}

/// A file: its path (with `/`, from the root) and its bytes, as it lies; given again, it is the new one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_file(path: *mut u8, path_len: usize, body: *mut u8, body_len: usize) {
    let path_text = unsafe { text(path, path_len) };
    SERVER.with(|s| s.borrow_mut().file(&path_text, Some(unsafe { bytes(body, body_len) })));
    unsafe { (free(path, path_len), free(body, body_len)) };
}

/// A file is not there any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_file_gone(path: *mut u8, path_len: usize) {
    let file = unsafe { text(path, path_len) };
    unsafe { free(path, path_len) };
    SERVER.with(|s| s.borrow_mut().file(&file, None));
}

/// The paths that a build looked for and that were not given, since this was last asked: a JSON list in the answer.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_missing() -> usize {
    let all: Vec<Value> = SERVER.with(|s| s.borrow_mut().missing()).iter().filter(|p| p.extension().is_some()).map(|p| p.to_string_lossy().into()).collect();
    let n = all.len();
    answer(Value::Array(all).to_string());
    n
}

/// One message of the editor (JSON-RPC, as JSON); the answer is a JSON list of the messages to send.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_lsp(ptr: *mut u8, len: usize) {
    let out = SERVER.with(|s| s.borrow_mut().text(unsafe { bytes(ptr, len) }));
    unsafe { free(ptr, len) };
    answer(Value::Array(out).to_string());
}

/// 1: a run waits for the moment after the last key.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_lsp_waiting() -> u32 {
    SERVER.with(|s| s.borrow().waiting()) as u32
}

/// The runs that waited, made: the answer is a JSON list of the messages to send.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_lsp_tick() {
    let out = SERVER.with(|s| s.borrow_mut().tick());
    answer(Value::Array(out).to_string());
}

/// The open files are run again at the next tick.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_lsp_again() {
    SERVER.with(|s| s.borrow_mut().again());
}

/// `wtsc <entry..> [--import ..]`: an entry of [wtsc_compile].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_entry(ptr: *mut u8, len: usize) {
    let path = unsafe { text(ptr, len) };
    unsafe { free(ptr, len) };
    ENTRIES.with(|e| e.borrow_mut().push(path.into()));
}

/// --import name=path, of [wtsc_compile].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_import(name: *mut u8, name_len: usize, path: *mut u8, path_len: usize) {
    let said = unsafe { (text(name, name_len), text(path, path_len)) };
    unsafe { (free(name, name_len), free(path, path_len)) };
    MODULES.with(|m| m.borrow_mut().push(said));
}

/// The build of the entries and imports said since the last: flags 1 --export-all, 2 -g, 4 --reporter. 0: the WAT is the answer; 1:
/// what is wrong is. The features are those of the server's `initialize`, none without it; std is at /std unless an import says.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_compile(flags: u32) -> u32 {
    // what was said for this build, and for no other
    let entries = ENTRIES.with(|e| std::mem::take(&mut *e.borrow_mut()));
    let mut build = SERVER.with(|s| s.borrow().build(entries)).no_imports();
    for (name, path) in MODULES.with(|m| std::mem::take(&mut *m.borrow_mut())) {
        build = build.import(name, path);
    }
    let (code, out) = match build.export_all(flags & 1 != 0).places(flags & 2 != 0).reporter(flags & 4 != 0).run() {
        Ok(made) => (0, made.wat),
        Err(said) => {
            // [wtsc_missing] has what this build looked for too
            SERVER.with(|s| s.borrow_mut().looked_for(said.missing));
            (1, said.text)
        }
    };
    answer(out);
    code
}

/// The binary of a WAT (the `wat` crate): 0, the bytes are the answer; 1, what is wrong is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_wat(ptr: *mut u8, len: usize) -> u32 {
    let text = unsafe { text(ptr, len) };
    unsafe { free(ptr, len) };
    match wat::parse_str(&text) {
        Ok(bytes) => {
            answer(bytes);
            0
        }
        Err(e) => {
            answer(e.to_string());
            1
        }
    }
}

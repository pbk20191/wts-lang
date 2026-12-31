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
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wtsc::files::{ModuleTable, normal};
use wtsc::lsp_core::{Core, Runner, capabilities, key};
use wtsc::{compiler, features, setting, vfs, worker};

mod standard {
    include!(concat!(env!("OUT_DIR"), "/std.rs"));
}

/// Where the folder std of the language is.
const STD: &str = "/std";

/// The runs of the browser: the build of worker.rs in this instance, with the files given.
struct Given {
    build: worker::Build,
}

thread_local! {
    /// The files as they lie (given by [wtsc_file]), by their key: a text that is not saved stands above one of them in vfs.rs.
    static LYING: RefCell<HashMap<String, (PathBuf, Vec<u8>)>> = RefCell::new(HashMap::new());
    static UNSAVED: RefCell<HashMap<String, PathBuf>> = RefCell::new(HashMap::new());
    static SERVER: RefCell<Option<Core<Given>>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// What [wtsc_compile] builds.
    static ENTRIES: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static MODULES: RefCell<Vec<(String, PathBuf)>> = const { RefCell::new(Vec::new()) };
}

impl Runner for Given {
    fn typed(&mut self, file: &Path, text: &str) -> Result<(), String> {
        vfs::give(file, text.as_bytes());
        UNSAVED.with(|u| u.borrow_mut().insert(key(file), file.to_path_buf()));
        Ok(())
    }

    fn forgot(&mut self, file: &Path) {
        UNSAVED.with(|u| u.borrow_mut().remove(&key(file)));
        match LYING.with(|l| l.borrow().get(&key(file)).map(|(_, bytes)| bytes.clone())) {
            Some(bytes) => vfs::give(file, &bytes),
            None => vfs::take_back(file),
        }
    }

    fn ask(&mut self, asked: Value, _folder: &Path) -> Option<Value> {
        Some(worker::answer(&self.build, &asked))
    }

    fn build_alone(&mut self, _file: &Path, _folder: &Path) -> Option<String> {
        None
    }

    fn hints_alone(&mut self, _files: &[PathBuf], _every: bool, _folder: &Path) -> Vec<Value> {
        Vec::new()
    }

    fn read(&self, file: &Path) -> Option<String> {
        LYING.with(|l| l.borrow().get(&key(file)).and_then(|(_, bytes)| String::from_utf8(bytes.clone()).ok()))
    }
}

/// The arguments of a build that the server's runs take (`--import`, `--features`, ..), as `wtsc lsp` passes them to its worker.
fn build_of(arguments: &[String]) -> Result<worker::Build, String> {
    let (mut modules, mut wasm) = (ModuleTable::default(), Vec::new());
    let (mut export_all, mut places, mut wanted, mut defines) = (false, false, Vec::new(), Vec::new());
    let mut all = arguments.iter().cloned();
    let path = |p: &str| normal(&vfs::absolute(Path::new(p)).unwrap_or_else(|_| p.into()));
    while let Some(arg) = all.next() {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name.to_string(), Some(value.to_string())),
            _ => (arg.clone(), None),
        };
        let mut value = || value.clone().or_else(|| all.next()).ok_or_else(|| format!("{name} needs a value"));
        match name.as_str() {
            "--import" => {
                let value = value()?;
                let (module, file) = value.split_once('=').ok_or_else(|| format!("--import {value}: a name and a file"))?;
                modules.0.push((module.into(), path(file)));
            }
            "--shared" => modules.2.push(path(&value()?)),
            "--wasm" => {
                let value = value()?;
                let (module, file) = value.split_once('=').ok_or_else(|| format!("--wasm {value}: module=file.wasm"))?;
                wasm.push((module.to_string(), path(file)));
            }
            "--features" => features::read_features(&mut wanted, &value()?)?,
            "--define" => features::read_define(&mut defines, &value()?)?,
            "--reporter" => modules.1 = true,
            "--export-all" => export_all = true,
            "-g" => places = true,
            other => return Err(format!("{other}: not an argument of the server's builds")),
        }
    }
    features::set(wanted, defines)?;
    setting::change(|s| s.wasm = wasm);
    with_std(&mut modules);
    Ok(worker::Build { modules, export_all, places })
}

/// `from 'std/list'`, where the table does not say it: the folder std of the module.
fn with_std(modules: &mut ModuleTable) {
    if !modules.0.iter().any(|(name, _)| name == "std/") {
        for (name, text) in standard::STD {
            give(&format!("{STD}/{name}"), text.as_bytes());
        }
        modules.0.push(("std/".into(), PathBuf::from(STD)));
    }
}

fn give(path: &str, bytes: &[u8]) {
    let file = normal(Path::new(path));
    let k = key(&file);
    if !UNSAVED.with(|u| u.borrow().contains_key(&k)) {
        vfs::give(&file, bytes);
    }
    LYING.with(|l| l.borrow_mut().insert(k, (file, bytes.to_vec())));
}

fn answer(out: impl Into<Vec<u8>>) {
    OUT.with(|o| *o.borrow_mut() = out.into());
}

fn notify(all: Vec<Value>) -> Vec<Value> {
    all.into_iter().map(|params| json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params })).collect()
}

/// The messages to send for one of the editor's.
fn message(message: &Value) -> Vec<Value> {
    let method = message["method"].as_str().unwrap_or_default();
    let params = &message["params"];
    let Some(id) = message.get("id").filter(|_| !method.is_empty()) else {
        // a notification
        let told = SERVER.with(|s| s.borrow_mut().as_mut().map(|core| core.notification(method, params)));
        return match told {
            Some(Ok(all)) => notify(all),
            Some(Err(e)) => vec![json!({ "jsonrpc": "2.0", "method": "window/logMessage", "params": { "type": 1, "message": format!("lsp: {e}") } })],
            None => Vec::new(),
        };
    };
    let result = match method {
        "initialize" => {
            let arguments: Vec<String> = params["initializationOptions"]["arguments"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
            match build_of(&arguments) {
                Ok(build) => {
                    SERVER.with(|s| *s.borrow_mut() = Some(Core::new(Given { build })));
                    Ok(json!({ "capabilities": capabilities() }))
                }
                Err(e) => Err((-32602, format!("lsp: {e}"))),
            }
        }
        "shutdown" => Ok(Value::Null),
        _ => SERVER.with(|s| match s.borrow_mut().as_mut() {
            Some(core) => core.request(method, params),
            None => Err((-32002, "lsp: not initialized".to_string())),
        }),
    };
    vec![match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, text)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text } }),
    }]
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
    give(&path_text, unsafe { bytes(body, body_len) });
    unsafe { (free(path, path_len), free(body, body_len)) };
}

/// A file is not there any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_file_gone(path: *mut u8, path_len: usize) {
    let file = normal(Path::new(&unsafe { text(path, path_len) }));
    unsafe { free(path, path_len) };
    LYING.with(|l| l.borrow_mut().remove(&key(&file)));
    if !UNSAVED.with(|u| u.borrow().contains_key(&key(&file))) {
        vfs::take_back(&file);
    }
}

/// The paths that a build looked for and that were not given, since this was last asked: a JSON list in the answer.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_missing() -> usize {
    let all: Vec<Value> = vfs::missing().iter().filter(|p| p.extension().is_some()).map(|p| json!(p)).collect();
    let n = all.len();
    answer(Value::Array(all).to_string());
    n
}

/// One message of the editor (JSON-RPC, as JSON); the answer is a JSON list of the messages to send.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_lsp(ptr: *mut u8, len: usize) {
    let said = unsafe { text(ptr, len) };
    unsafe { free(ptr, len) };
    let out = match serde_json::from_str::<Value>(&said) {
        Ok(one) => message(&one),
        Err(e) => vec![json!({ "jsonrpc": "2.0", "method": "window/logMessage", "params": { "type": 1, "message": format!("lsp: {e}") } })],
    };
    answer(Value::Array(out).to_string());
}

/// 1: a run waits for the moment after the last key.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_lsp_waiting() -> u32 {
    SERVER.with(|s| s.borrow().as_ref().is_some_and(Core::waiting)) as u32
}

/// The runs that waited, made: the answer is a JSON list of the messages to send.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_lsp_tick() {
    let out = SERVER.with(|s| s.borrow_mut().as_mut().map(Core::tick).unwrap_or_default());
    answer(Value::Array(notify(out)).to_string());
}

/// The open files are run again at the next tick.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_lsp_again() {
    SERVER.with(|s| s.borrow_mut().as_mut().map(Core::again));
}

/// `wtsc <entry..> [--import ..]`: an entry of [wtsc_compile].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_entry(ptr: *mut u8, len: usize) {
    let path = unsafe { text(ptr, len) };
    unsafe { free(ptr, len) };
    ENTRIES.with(|e| e.borrow_mut().push(normal(Path::new(&path))));
}

/// --import name=path, of [wtsc_compile].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wtsc_import(name: *mut u8, name_len: usize, path: *mut u8, path_len: usize) {
    let (name_text, path_text) = unsafe { (text(name, name_len), text(path, path_len)) };
    unsafe { (free(name, name_len), free(path, path_len)) };
    let (name, path) = (name_text, path_text);
    MODULES.with(|m| m.borrow_mut().push((name, normal(Path::new(&path)))));
}

/// The build of the entries and imports said since the last: flags 1 --export-all, 2 -g, 4 --reporter. 0: the WAT is the answer; 1:
/// what is wrong is. The features are those of the server's `initialize`, none without it; std is at /std unless an import says.
#[unsafe(no_mangle)]
pub extern "C" fn wtsc_compile(flags: u32) -> u32 {
    // what was said for this build, and for no other
    let entries = ENTRIES.with(|e| std::mem::take(&mut *e.borrow_mut()));
    let mut table = ModuleTable(MODULES.with(|m| std::mem::take(&mut *m.borrow_mut())), flags & 4 != 0, Vec::new());
    with_std(&mut table);
    let (code, out) = match compiler::compile(&entries, &table, flags & 1 != 0, flags & 2 != 0) {
        Ok(made) => (0, made.wat),
        Err(said) => (1, said),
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

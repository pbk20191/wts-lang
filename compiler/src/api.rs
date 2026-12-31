//! What a program that has wtsc as a library asks of it (../../docs/library.md). All that is said of a build is in a [Build], which
//! the caller holds; a build knows nothing of another, in whatever thread it runs, and reads no variable of the environment, prints
//! nothing, moves no working folder and does not end the process. A fault of the compiler is a [Failure] like any other, where the
//! program is built with `panic = "unwind"`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::compiler::STACK;
use crate::features::{self, Define};
use crate::files::{ModuleTable, normal};
use crate::setting::{self, Setting};
use crate::source::Res;
use crate::{compiler, standard, vfs, worker};

/// How the module is written.
#[derive(Clone, Copy, Default)]
struct Written {
    export_all: bool,
    places: bool,
}

/// A build: the files, and all that is said of it. Making one does nothing; [Build::run] builds, as often as it is asked, and what is
/// said stays for the next. A path that is not from the root is from [Build::folder].
///
/// ```
/// let made = wtsc::Build::new(["/main.wts"]).disk(false).text("/main.wts", "export function two(): i32 { return 2; }").run().unwrap();
/// assert!(made.wat.contains("(export \"two\")"));
/// ```
#[derive(Clone)]
pub struct Build {
    files: Vec<PathBuf>,
    table: ModuleTable,
    std: Option<PathBuf>,
    setting: Setting,
    way: Written,
}

impl Default for Build {
    fn default() -> Build {
        Build { files: Vec::new(), table: ModuleTable::default(), std: None, setting: Setting { embedded: true, ..Setting::default() }, way: Written::default() }
    }
}

/// A module, and what is said beside it.
#[derive(Clone, Debug)]
pub struct Module {
    /// The module as text, for wasm-opt or the `wat` crate to make a binary of.
    pub wat: String,
    /// What each code of `trap()` and `assert()` means, JSON: `[{ code, at, message }]`.
    pub codes: String,
    /// The names of the classes, a line each: `typeId<C>()` is the place in it.
    pub names: String,
    /// What the one who loads the module has to know, JSON: the features, imports, exports and memories.
    pub meta: String,
    /// It was read back from the cache ([Build::cache]).
    pub cached: bool,
}

/// One thing that is wrong, where it is: the line and the column from 1, the column in UTF-16 units, as an editor counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// None: it has no place (a file that is not there, two settings that go not together).
    pub place: Option<Place>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
}

/// Why nothing was made.
#[derive(Clone, Debug, Default)]
pub struct Failure {
    /// What `wtsc` prints: a line for each, `file:line:column: what is wrong`.
    pub text: String,
    /// The same, taken apart.
    pub diagnostics: Vec<Diagnostic>,
    /// The files that were looked for and not given, where there is no disk ([Build::disk]): given them, the build may go on.
    pub missing: Vec<PathBuf>,
    /// It is a fault of the compiler, not of the sources.
    pub fault: bool,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Failure {}

impl From<String> for Failure {
    fn from(text: String) -> Failure {
        Failure { diagnostics: diagnostics(&text), text, ..Failure::default() }
    }
}

/// What the compiler refused with, taken apart: a line without a place belongs to the one before it.
fn diagnostics(text: &str) -> Vec<Diagnostic> {
    let mut all: Vec<Diagnostic> = Vec::new();
    for line in text.lines() {
        match (crate::lsp_core::refusal(line), all.last_mut()) {
            (Some((file, at, message)), _) => all.push(Diagnostic { place: Some(Place { file, line: at.start.line + 1, column: at.start.character + 1 }), message: message.into() }),
            (None, Some(last)) => last.message += &format!("\n{line}"),
            (None, None) => all.push(Diagnostic { place: None, message: line.into() }),
        }
    }
    all
}

/// `then` with `setting`, in a thread of its own: as deep as the compiler needs it, and with nothing left of what a build before it
/// did there. Err: the fault that it stopped at. Without threads (wasm32-unknown-unknown) in this one.
pub(crate) fn apart<T: Send>(setting: Setting, then: impl FnOnce() -> T + Send) -> Result<T, Failure> {
    let run = move || setting::within(Arc::new(setting), then);
    if cfg!(target_family = "wasm") {
        return Ok(run());
    }
    let fault = |said: &str| Failure { fault: true, ..Failure::from(format!("wtsc: a fault of the compiler: {said}")) };
    std::thread::scope(|scope| match std::thread::Builder::new().name("wtsc".into()).stack_size(STACK).spawn_scoped(scope, run) {
        Ok(thread) => thread.join().map_err(|said| fault(said.downcast_ref::<String>().map(String::as_str).or(said.downcast_ref::<&str>().copied()).unwrap_or("it says no more"))),
        Err(e) => Err(fault(&format!("no thread for it: {e}"))),
    })
}

/// The module, from the cache where there is one.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn make(sources: &[PathBuf], table: &ModuleTable, way: Written) -> Res<(compiler::Made, bool)> {
    crate::kept::build(sources, table, crate::kept::Way { export_all: way.export_all, places: way.places, codes: true })
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn make(sources: &[PathBuf], table: &ModuleTable, way: Written) -> Res<(compiler::Made, bool)> {
    compiler::compile(sources, table, way.export_all, way.places).map(|made| (made, false))
}

impl Build {
    /// A build of `files`: each is an entry, whose exported functions the module exports. What they import comes with them.
    pub fn new<P: Into<PathBuf>>(files: impl IntoIterator<Item = P>) -> Build {
        Build { files: files.into_iter().map(Into::into).collect(), ..Build::default() }
    }

    /// The same, of other files.
    pub fn of<P: Into<PathBuf>>(&self, files: impl IntoIterator<Item = P>) -> Build {
        Build { files: files.into_iter().map(Into::into).collect(), ..self.clone() }
    }

    /// The folder that paths are from; the working folder of the process, where nothing is said.
    pub fn folder(mut self, folder: impl Into<PathBuf>) -> Build {
        self.setting.folder = Some(folder.into());
        self
    }

    /// The file `path` is `text`, whatever lies there: an editor's text that is not saved, or a file that is nowhere.
    pub fn text(self, path: impl AsRef<Path>, text: &str) -> Build {
        self.bytes(path, text.as_bytes())
    }

    /// [Build::text], for a binary ([Build::wasm]).
    pub fn bytes(mut self, path: impl AsRef<Path>, bytes: &[u8]) -> Build {
        self.give(path.as_ref(), Some(bytes.into()));
        self
    }

    /// `path` is `bytes`; None: as it lies again. A path from the root, or from the folder said by now.
    pub(crate) fn give(&mut self, path: &Path, bytes: Option<Arc<[u8]>>) {
        let path = self.whole(path);
        let given = Arc::make_mut(&mut self.setting.given);
        match bytes {
            Some(bytes) => given.insert(path, bytes),
            None => given.remove(&path),
        };
    }

    /// The text of `path` as it lies: given, or on the disk.
    pub(crate) fn read(&self, path: &Path) -> Option<String> {
        setting::within(Arc::new(self.setting.clone()), || vfs::read_to_string(path)).ok()
    }

    fn whole(&self, path: &Path) -> PathBuf {
        let path = self.setting.folder.as_ref().map_or_else(|| path.to_path_buf(), |f| f.join(path));
        normal(&if vfs::DISK { std::path::absolute(&path).unwrap_or(path) } else { path })
    }

    /// Whether what is not given is read from the disk (it is, where nothing is said). Without it a file that was looked for is in
    /// [Failure::missing].
    pub fn disk(mut self, read: bool) -> Build {
        self.setting.no_disk = !read;
        self
    }

    /// `--import`: what `from 'name'` is; with `/` at the end of both, a folder: what `from 'name/other'` is.
    pub fn import(mut self, name: impl Into<String>, path: impl Into<PathBuf>) -> Build {
        self.table.0.push((name.into(), path.into()));
        self
    }

    /// The names that were said with [Build::import] are said no more.
    pub fn no_imports(mut self) -> Build {
        self.table.0.clear();
        self
    }

    /// The folder std of the language, for `from 'std/list'`; where nothing is said, the one that this library holds.
    pub fn std(mut self, folder: impl Into<PathBuf>) -> Build {
        self.std = Some(folder.into());
        self
    }

    /// `--features`: the features of Wasm that the module may use. `threads,multiMemory`: these and no others; `+a,-b`: with a and
    /// without b of what was said before.
    pub fn features(mut self, list: &str) -> Result<Build, String> {
        features::read_features(&mut self.setting.features, list)?;
        self.setting.features.sort_unstable();
        Ok(self)
    }

    /// `--define`: `$wts.define.NAME` in a source.
    pub fn define(mut self, name: &str, value: impl Into<Define>) -> Result<Build, String> {
        // the name is held to the rules of the command line
        features::read_define(&mut self.setting.defines, name)?;
        self.setting.defines.last_mut().expect("read just now").1 = value.into();
        Ok(self)
    }

    /// `--wasm`: the binary of a module that a source declares.
    pub fn wasm(mut self, module: impl Into<String>, path: impl Into<PathBuf>) -> Build {
        self.setting.wasm.push((module.into(), path.into()));
        self
    }

    /// `--shared`: the classes of this file are the same Wasm types in every module that is built with it.
    pub fn shared(mut self, path: impl Into<PathBuf>) -> Build {
        self.table.2.push(path.into());
        self
    }

    /// `--export-all`: every function is exported, not only those of the files given that say it.
    pub fn export_all(mut self, all: bool) -> Build {
        self.way.export_all = all;
        self
    }

    /// `-g`: each statement with its place in the source.
    pub fn places(mut self, written: bool) -> Build {
        self.way.places = written;
        self
    }

    /// `--debug-checks`: an index outside the count of a view stops the module.
    pub fn debug_checks(mut self, checked: bool) -> Build {
        self.setting.debug_checks = checked;
        self
    }

    /// `--reporter`: the module tells the function "fail" of the Wasm module "wts" its codes.
    pub fn reporter(mut self, told: bool) -> Build {
        self.table.1 = told;
        self
    }

    /// How many threads the build may take; the cores, where nothing is said.
    pub fn threads(mut self, most: usize) -> Build {
        self.setting.threads = Some(most.max(1));
        self
    }

    /// Builds are kept in this folder, and the same build again is read back; none is kept where nothing is said. `wtsc` keeps its own
    /// in `.wts-cache/` beside the first file, and a build that both make alike is kept once.
    pub fn cache(mut self, folder: impl Into<PathBuf>) -> Build {
        self.setting.cache = Some(folder.into());
        self
    }

    /// How many bytes the cache may hold (1 GiB): past it, the builds used longest ago go.
    pub fn cache_size(mut self, bytes: u64) -> Build {
        self.setting.cache_size = Some(bytes);
        self
    }

    /// The options of a build as `wtsc` takes them on its line, `--import std2/=lib --features=threads -g`: for what an editor says in
    /// `initializationOptions.arguments`, or a program that hands its own line on. A file, or an option of what `wtsc` writes, is refused.
    pub fn arguments(mut self, arguments: &[String]) -> Result<Build, String> {
        let mut all = arguments.iter();
        while let Some(arg) = all.next() {
            let (name, value) = match arg.split_once('=') {
                Some((name, value)) if name.starts_with("--") => (name, Some(value)),
                _ => (arg.as_str(), None),
            };
            let mut value = || value.or_else(|| all.next().map(String::as_str)).ok_or_else(|| format!("{name} needs a value"));
            self = match name {
                "--import" => {
                    let value = value()?;
                    let (module, file) = value.split_once('=').ok_or_else(|| format!("--import {value}: a name and a file"))?;
                    self.import(module, file)
                }
                "--shared" => {
                    let file = value()?;
                    self.shared(file)
                }
                "--wasm" => {
                    let value = value()?;
                    let (module, file) = value.split_once('=').ok_or_else(|| format!("--wasm {value}: module=file.wasm"))?;
                    self.wasm(module, file)
                }
                "--features" => {
                    let list = value()?;
                    self.features(list)?
                }
                "--define" => {
                    features::read_define(&mut self.setting.defines, value()?)?;
                    self
                }
                "--debug-checks" => self.debug_checks(true),
                "--reporter" => self.reporter(true),
                "--export-all" => self.export_all(true),
                "-g" => self.places(true),
                other => return Err(format!("{other}: not an argument of a build here")),
            };
        }
        Ok(self)
    }

    /// The setting, and the table of names with std in it, each path from the root.
    pub(crate) fn told(&self) -> Result<(Setting, ModuleTable), String> {
        features::together(&self.setting.features)?;
        let mut setting = self.setting.clone();
        let mut table = ModuleTable(Vec::new(), self.table.1, self.table.2.iter().map(|p| self.whole(p)).collect());
        table.0.extend(self.table.0.iter().map(|(name, path)| (name.clone(), self.whole(path))));
        if !table.0.iter().any(|(name, _)| name == "std/") {
            let folder = match &self.std {
                Some(folder) => self.whole(folder),
                None => {
                    // from the root, whatever the folder: the files are this library's
                    let folder = if vfs::DISK { std::path::absolute(standard::FOLDER).unwrap_or_else(|_| standard::FOLDER.into()) } else { standard::FOLDER.into() };
                    let given = Arc::make_mut(&mut setting.given);
                    for (name, text) in standard::FILES {
                        given.entry(folder.join(name)).or_insert_with(|| text.as_bytes().into());
                    }
                    folder
                }
            };
            table.0.push(("std/".into(), folder));
        }
        Ok((setting, table))
    }

    /// The build that the runs of a language server make (worker.rs).
    pub(crate) fn worker(&self, modules: ModuleTable) -> worker::Build {
        worker::Build { modules, export_all: self.way.export_all, places: self.way.places }
    }

    fn ask<T: Send>(&self, then: impl FnOnce(&[PathBuf], &ModuleTable) -> Res<T> + Send) -> Result<T, Failure> {
        let (setting, table) = self.told()?;
        if self.files.is_empty() {
            return Err("no file is given".to_string().into());
        }
        let (done, missing) = apart(setting, || {
            let done = worker::sources(&self.files).and_then(|sources| then(&sources, &table));
            (done, vfs::missing())
        })?;
        done.map_err(|text| Failure { missing, ..text.into() })
    }

    /// Builds: the module, or all that is wrong.
    pub fn run(&self) -> Result<Module, Failure> {
        let (made, cached) = self.ask(|sources, table| make(sources, table, self.way))?;
        Ok(Module { wat: made.wat, codes: made.codes, names: made.names, meta: made.meta, cached })
    }

    /// `wtsc files --graph`: every file that goes into the module, and what each imports.
    pub fn imports(&self) -> Result<Vec<(PathBuf, Vec<PathBuf>)>, Failure> {
        self.ask(compiler::import_graph)
    }

    /// `wtsc binaryen-flags`: what a tool of Binaryen is told of the features of this build.
    pub fn binaryen_flags(&self) -> Vec<String> {
        setting::within(Arc::new(self.setting.clone()), features::binaryen).split_whitespace().map(String::from).collect()
    }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use machine::*;

/// What needs a disk and processes.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
mod machine {
    use super::*;
    use crate::by_modules::{self, Tools};
    use crate::opt::{self, Said};
    use crate::{bind, cache, foreign, kept, link, slice};

    /// Binaryen's tools: where they are. They run as processes.
    #[derive(Clone)]
    pub struct Binaryen(Tools);

    /// The passes of wasm-opt that `wtsc` has a name for.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Preset {
        /// `-O1`: little work, and the binary soon.
        Dev,
        /// The line for a program that is whole (docs/language.md, 22).
        Release,
    }

    impl Preset {
        pub fn passes(self) -> &'static [&'static str] {
            match self {
                Preset::Dev => opt::DEV,
                Preset::Release => opt::RELEASE,
            }
        }
    }

    impl Binaryen {
        /// The tools in the folder `bin` of Binaryen.
        pub fn in_folder(bin: impl AsRef<Path>) -> Binaryen {
            let of = |name: &str| bin.as_ref().join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            Binaryen(Tools { wasm_merge: of("wasm-merge"), wasm_opt: of("wasm-opt").to_string_lossy().into() })
        }

        /// Those that the PATH leads to.
        pub fn of_path() -> Binaryen {
            Binaryen::in_folder("")
        }

        /// `wtsc opt`: wasm-opt with `arguments`, the module and `-o` among them. `kept`: the folder of the cache, from which a run with
        /// the same module and flags is read back. What wasm-opt said on stdout, or how it failed.
        pub fn opt(&self, arguments: &[String], kept: Option<&Path>) -> Result<String, Failure> {
            let setting = Setting { embedded: true, ..Setting::default() };
            apart(setting, || {
                let mut said = Said::Held(Vec::new(), Vec::new());
                let done = opt::through(&self.0.wasm_opt, arguments, kept, &mut said);
                let Said::Held(stdout, stderr) = said else { unreachable!("held above") };
                match done {
                    Ok(()) => Ok(String::from_utf8_lossy(&stdout).into_owned()),
                    Err(code) => Err(format!("wasm-opt ended with {code}: {}", String::from_utf8_lossy(&stderr).trim())),
                }
            })?
            .map_err(Failure::from)
        }
    }

    /// A program in modules, one for each of its folders ([Build::run_by_modules]).
    pub struct Modules {
        /// The name of each and its binary, in the order to load them in.
        pub modules: Vec<(String, Vec<u8>)>,
        /// As [Module::codes], [Module::names] and [Module::meta], of the whole.
        pub codes: String,
        pub names: String,
        pub meta: String,
        joining: by_modules::Joining,
        setting: Setting,
    }

    impl Modules {
        /// The modules joined into one binary; [Preset::Release] sees the program whole here.
        pub fn joined(&self, preset: Option<Preset>, tools: &Binaryen) -> Result<Vec<u8>, Failure> {
            apart(self.setting.clone(), || self.joining.join(&self.modules, preset.map(Preset::passes), &tools.0))?.map_err(Failure::from)
        }
    }

    /// The classes of a build as Rust sees them ([Build::bind_rust]).
    #[derive(Clone, Debug)]
    pub struct RustBinding {
        /// A file of Rust.
        pub rust: String,
        /// The types of the kernel's exports, for [link_rust].
        pub signatures: String,
    }

    impl Build {
        /// `wtsc build --modules`: each folder of the program a module of its own, built by itself, so that with [Build::cache] a change
        /// builds only its own again. `preset`: wasm-opt runs on each by itself; [Preset::Release] is for [Modules::joined].
        pub fn run_by_modules(&self, preset: Option<Preset>, tools: &Binaryen) -> Result<Modules, Failure> {
            if preset == Some(Preset::Release) {
                return Err("Preset::Release: the program has to be whole for it: Modules::joined".to_string().into());
            }
            let way = kept::Way { export_all: self.way.export_all, places: self.way.places, codes: true };
            let made = self.ask(|sources, table| by_modules::build(sources, table, way, preset.map(Preset::passes), &tools.0))?;
            Ok(Modules { modules: made.modules, codes: made.codes, names: made.names, meta: made.meta, joining: made.joining, setting: self.setting.clone() })
        }

        /// `wtsc bind-rust`: the classes for a kernel written in Rust. `module`: the name that the kernel imports the functions of this
        /// module by ("main" at the command line); `exports`: of which `declare function` the signatures are, all where None.
        pub fn bind_rust(&self, module: &str, exports: Option<&[&str]>) -> Result<RustBinding, Failure> {
            if module == "gc" {
                return Err("gc: the instructions have that name".to_string().into());
            }
            self.ask(|sources, table| {
                compiler::with_classes(sources, table, true, |compiler| {
                    let signatures = bind::signatures(compiler, exports)?;
                    Ok(RustBinding { rust: bind::rust(compiler, &compiler::shown(sources), module), signatures })
                })
            })
        }
    }

    /// `wtsc link-rust`: the binary of a kernel in Rust, with references in place of numbers. `gc`: the module of the sources, `.wat` or
    /// `.wasm`; `module` and `signatures` as in [Build::bind_rust].
    pub fn link_rust(kernel: &Path, gc: &Path, module: &str, signatures: Option<&str>, tools: &Binaryen) -> Result<Vec<u8>, Failure> {
        let setting = Setting { embedded: true, ..Setting::default() };
        apart(setting, || link::link(&tools.0.wasm_opt, kernel, gc, module, signatures))?.map(|linked| linked.wasm).map_err(Failure::from)
    }

    /// `wtsc bind`: the file of declarations (`.d.wts`) of the binary of a Wasm module, which sources name `module`.
    pub fn declarations_of(module: &str, wasm: &[u8]) -> Result<String, Failure> {
        let setting = Setting { embedded: true, ..Setting::default() };
        apart(setting, || foreign::Binary::of(module, Path::new(module), wasm).map(|b| b.declarations()))?.map_err(Failure::from)
    }

    /// `wtsc split-debug`: a binary without its names and the address of its source map, and those. No place in the code moves.
    pub fn split_debug(wasm: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
        slice::split(wasm)
    }

    /// `wtsc join-debug`: what [split_debug] took apart, together.
    pub fn join_debug(small: &[u8], debug: &[u8]) -> Result<Vec<u8>, String> {
        slice::join(small, debug)
    }

    /// `wtsc cache clean`: the builds kept in `folder` ([Build::cache]) are taken away, and nothing else that lies there.
    pub fn clean_cache(folder: &Path) -> Result<(), String> {
        cache::clean_in(folder).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LanguageServer;
    use serde_json::json;

    const FILE: &str = if cfg!(windows) { "C:/a.wts" } else { "/a.wts" };

    /// It has a generic: its check is a reading in a thread beside the build.
    const TEXT: &str = "export class Box<T> { v: T; constructor(v: T) { this.v = v; } }\nexport function f(): i32 { if ($wts.feature.threads) { return 2; } return new Box<i32>(1).v; }\n";

    fn failing(place: Option<&'static str>, threads: usize) -> Build {
        let mut build = Build::new([FILE]).disk(false).text(FILE, TEXT).threads(threads);
        build.setting.fault = place;
        build
    }

    #[test]
    fn a_fault_is_a_failure() {
        for threads in [1, 4] {
            for place in ["build", "reading"] {
                // with one thread there are no readings beside the build
                if (threads, place) == (1, "reading") {
                    continue;
                }
                let refused = failing(Some(place), threads).run().unwrap_err();
                assert!(refused.fault && refused.text.ends_with(&format!("a fault in the {place}")), "{refused}");
            }
            assert!(failing(None, threads).run().is_ok());
        }
    }

    #[test]
    fn a_server_goes_on_after_a_fault() {
        let mut server = LanguageServer::new(failing(Some("build"), 4));
        let uri = format!("file:///{}", FILE.trim_start_matches('/'));
        let said = |id: u32, method: &str, params| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        server.message(&said(1, "initialize", json!({})));
        let open = json!({ "method": "textDocument/didOpen", "params": { "textDocument": { "uri": uri, "text": TEXT } } });
        let told = server.message(&open);
        assert!(told[0]["params"]["diagnostics"][0]["message"].as_str().unwrap().contains("a fault in the build"), "{told:?}");
        let hover = said(2, "textDocument/hover", json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 16 } }));
        assert!(server.message(&hover)[0]["error"].is_null());
        let mut server = LanguageServer::new(failing(None, 4));
        server.message(&said(1, "initialize", json!({})));
        assert_eq!(server.message(&open)[0]["params"]["diagnostics"], json!([]));
        assert!(server.message(&hover)[0]["result"]["contents"]["value"].as_str().unwrap().contains("function f(): i32"));
    }
}

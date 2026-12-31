//! `wtsc`, the compiler of WebAssembly TypeScript (.wts; ../docs/language.md): a strict subset of TypeScript to WAT (Wasm GC); a small
//! language server (lsp.rs); and the linker of Rust kernels with it. What it is made of is the library (lib.rs); this is its line of
//! commands.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use wtsc::*;

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// What `wtsc --version` says.
const VERSION: &str = concat!("wtsc ", env!("CARGO_PKG_VERSION"));

const USAGE: &str = "\
wtsc <source.EXT..> [-o out.wat] [--export-all]                             translate the files and what they import, to one module
wtsc build <source.EXT..> [-o out.wat] [--export-all] [--reporter]       the same
    --features=<a,b>: the features of Wasm that the module may use, each off unless named (docs/language.md has the table):
        exceptions exceptionsLegacy jsString jsStringImports jspi memory64 multiMemory relaxedSimd threads; also as multi-memory.
        +a,-b: with a and without b of what was said before (env WTSC_FEATURES is said first). A source reads them as $wts.feature.a
    --define NAME=value: a setting of the build, a bool, an i32, an f64 (1.0) or a text: $wts.define.NAME in a source
    -g: each statement, and what may trap, with its place in the source (wasm-opt -osm makes the source map)
    --import <name>=<file.EXT>: what `from 'name'` is; <name>/=<folder>: what `from 'name/other'` is; as many as are needed, also of `files`
    wtsc vobject <source.EXT..> [--import ..] [--write]: where `extends VObject` is missing (a class that is overridden or
        implements an interface), one `file:line:column: Class` a line; with --write the files are changed
    wtsc closures <source.EXT..> [--import ..] [--write]: the function types that are given a function which takes from around it
        somewhere in the program: Closure<..> is written around each; the others stay bare references
    wtsc open <source.EXT..> [--import ..] [--write]: the classes that another extends and the methods that another overrides, and that do not say @open; --write: written
    wtsc nulls <source.EXT..> [--import ..] [--write]: where a value that may be null (`C | null`) is given where null is not
        taken and no test before says that it is there: `!` is written after each
    wtsc bind <x.wasm> [--module m] [-o m.d.EXT]: the file of declarations of a Wasm module: its struct types as classes, its
        exported functions and globals
    --wasm m=<x.wasm>: the binary of the declared module m. Its types are copied from it, and what is declared is held against it
    --shared <file.EXT>: its classes are the same Wasm types in every module that is built with it (also: a class that a function
        of a declared module takes or gives); as many as are needed
    --codes <file>: written, what each code of trap() and assert() means: [{ code, at, message }]
    --debug-checks: an index outside the count of a view, view<V>(p, count), stops the module, which then says which it was
    --meta <file>: written, what the one who loads the module has to know and the binary does not say, as JSON: the features, the
        imports and exports with the types of the source, which of them are async (JSPI), the defaults, the memories
    --names <file>: written, the names of the classes: a list, typeId<C>() is the place in it
wtsc build --modules <source.EXT..> -o <out/ | a.wasm | a.wat>               each folder of the program a module of its own, built and kept by
                                                                           itself: to a folder, the binaries and modules.json (the order to
                                                                           load them in); else joined by wasm-merge (env WASM_MERGE)
    [--export-all]: what each module writes, by the names of a build of the whole; [--preset dev]: each module through wasm-opt and the
    cache of wtsc opt; [--preset release]: the modules joined, then through wasm-opt
wtsc files <source.EXT..> [--graph]                                        every file that goes into it, a line each; --graph: and under
                                                                           each, what it imports
wtsc cache clean [folder]                                                  the builds that were kept, taken away: .wts-cache/ of the folder
                                                                           (the working one), or env WTSC_CACHE
A build is kept in .wts-cache/ beside the first file given, by the texts of all its files and its arguments, and the same build again
is read back from there (env WTSC_CACHE=<folder> or off; WTSC_CACHE_SIZE, 1G; WTSC_CACHE_LOG=1 says whether it was found).
What the build does not translate (generics, the other side of $wts.feature.x) is read in threads side by side: env WTSC_THREADS, the cores.
wtsc opt <module.wat|.wasm> [--preset dev|release] [flags of wasm-opt..]   Binaryen's wasm-opt, through the cache: the same module with the
                                                                           same flags and wasm-opt is read back, to the byte. --preset dev:
                                                                           the features and -O1; release: and the line for a whole module
                                                                           (--closed-world ..). --wasm-opt=<path>, env WASM_OPT, or the PATH
wtsc binaryen-flags [--features=..] [--preset dev|release]                 what wasm-opt is told of the features; with --preset, its passes too
wtsc bind-rust <source.EXT..> -o <gc.rs> [--module main] [--sig <file>] [--exports a,b]
                                                                           the classes as Rust sees them; --sig: written, the types of the
                                                                           kernel's exports, from their `declare function`
wtsc link-rust <kernel.wasm> <gc module.wat|.wasm> -o <out.wasm> [--module main] [--sig <file>] [--wasm-opt=<path>]
                                                                           Rust's module with references in place of numbers
                                                                           (Binaryen: --wasm-opt, env WASM_OPT, or the PATH)
wtsc lsp [--import ..]                                                      a language server on stdin and stdout: what `build` refuses, hover,
                                                                           definition, references, completion, the outline of a file
wtsc split-debug <x.wasm> -o <small.wasm> --debug <x.debug.wasm>            the names and the address of the source map in a file of their own
wtsc join-debug <small.wasm> <x.debug.wasm> -o <x.wasm>                     and back: no place in the code moves
wtsc hints <source.EXT>                                                     what each name of the file is, and where it is declared: JSON for
                                                                           an editor (lsp asks for it: hover, go to definition)
`from 'std/list'`: the folder std of the language (--import std/=<folder>, env WTSC_STD, or the one beside the compiler).
wtsc --version, wtsc --help: which compiler this is, and this text. docs/language.md says more of each.
A source is TypeScript of the strict subset in a file .EXT (WebAssembly TypeScript); an import is written without it.";

fn usage() -> String {
    USAGE.replace("EXT", files::EXTENSION)
}

/// The arguments: those that stand alone, and `--name`, `--name value`, `--name=value`.
#[derive(Default)]
struct Arguments {
    files: Vec<String>,
    modules: files::ModuleTable,
    out: Option<String>,
    export_all: bool,
    places: bool,
    signatures: Option<String>,
    exports: Option<String>,
    module: Option<String>,
    wasm_opt: Option<String>,
    preset: Option<String>,
    codes: Option<String>,
    names: Option<String>,
    meta: Option<String>,
    write: bool,
    every: bool,
    graph: bool,
    /// `--modules`: each folder a module of its own, built by itself, and the modules joined (units.rs).
    by_modules: bool,
    debug: Option<String>,
    wasm: Vec<(String, PathBuf)>,
    features: Vec<&'static str>,
    defines: Vec<(String, features::Define)>,
}

fn arguments(args: impl Iterator<Item = String>) -> Result<Arguments, String> {
    let mut out = Arguments::default();
    // what a tool around the compiler gives all its builds; --features on the line goes on from it
    if let Some(list) = from_environment("WTSC_FEATURES") {
        features::read_features(&mut out.features, &list).map_err(|e| format!("WTSC_FEATURES: {e}"))?;
    }
    let mut args = args;
    while let Some(arg) = args.next() {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name.to_string(), Some(value.to_string())),
            _ => (arg.clone(), None),
        };
        if name == "--import" {
            let value = value.or_else(|| args.next()).unwrap_or_default();
            let Some((module, path)) = value.split_once('=').filter(|(m, p)| !m.is_empty() && !m.starts_with('.') && !p.is_empty()) else {
                return Err(format!("--import {value}: a name and a file, --import lib=src/lib.{}\n{}", files::EXTENSION, usage()));
            };
            let path = std::path::absolute(path).map_err(|e| format!("{path}: {e}"))?;
            out.modules.0.push((module.into(), path));
            continue;
        }
        let place = match name.as_str() {
            "--export-all" => {
                out.export_all = true;
                continue;
            }
            "--write" => {
                out.write = true;
                continue;
            }
            "--wasm" => {
                let value = value.or_else(|| args.next()).unwrap_or_default();
                let Some((module, path)) = value.split_once('=') else { return Err(format!("--wasm: module=file.wasm\n{}", usage())) };
                out.wasm.push((module.to_string(), PathBuf::from(path)));
                continue;
            }
            "--every" => {
                out.every = true;
                continue;
            }
            "--graph" => {
                out.graph = true;
                continue;
            }
            "--modules" => {
                out.by_modules = true;
                continue;
            }
            "--unsaved" => {
                let (Some(file), Some(text)) = (value.or_else(|| args.next()), args.next()) else { return Err(format!("--unsaved: a file, and where its text lies\n{}", usage())) };
                let file = files::normal(&std::path::absolute(&file).map_err(|e| format!("{file}: {e}"))?);
                setting::change(|s| s.unsaved.push((file, text.into())));
                continue;
            }
            "--shared" => {
                let Some(path) = value.or_else(|| args.next()) else { return Err(format!("--shared: a file\n{}", usage())) };
                out.modules.2.push(files::normal(&std::path::absolute(&path).map_err(|e| format!("{path}: {e}"))?));
                continue;
            }
            "--reporter" => {
                out.modules.1 = true;
                continue;
            }
            "--features" => {
                let Some(list) = value.or_else(|| args.next()) else { return Err(format!("--features: a list\n{}", usage())) };
                features::read_features(&mut out.features, &list)?;
                continue;
            }
            "--define" => {
                let Some(text) = value.or_else(|| args.next()) else { return Err(format!("--define NAME=value\n{}", usage())) };
                features::read_define(&mut out.defines, &text)?;
                continue;
            }
            "--debug-checks" => {
                setting::change(|s| s.debug_checks = true);
                continue;
            }
            "-g" => {
                out.places = true;
                continue;
            }
            "-o" => &mut out.out,
            "--check" | "--mirror" => return Err(format!("{name}: TypeScript is not run any more: the compiler checks the sources alone")),
            "--sig" => &mut out.signatures,
            "--exports" => &mut out.exports,
            "--module" => &mut out.module,
            "--wasm-opt" => &mut out.wasm_opt,
            "--preset" => &mut out.preset,
            "--codes" => &mut out.codes,
            "--names" => &mut out.names,
            "--meta" => &mut out.meta,
            "--debug" => &mut out.debug,
            _ if arg.starts_with('-') => return Err(format!("{arg} is not known here\n{}", usage())),
            _ => {
                out.files.push(arg);
                continue;
            }
        };
        *place = Some(value.or_else(|| args.next()).ok_or_else(|| format!("{name} needs a value\n{}", usage()))?);
    }
    Ok(out)
}

fn read<T>(path: &Path, how: impl FnOnce(&Path) -> std::io::Result<T>) -> Result<T, String> {
    how(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &str, bytes: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}"))
}

fn from_environment(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The files given. That each is there is said here: TypeScript would say it in more words.
fn sources(args: &Arguments) -> Result<Vec<PathBuf>, String> {
    sources_of(&args.files)
}

fn sources_of(files: &[String]) -> Result<Vec<PathBuf>, String> {
    if files.is_empty() {
        return Err(usage());
    }
    worker::sources(files)
}

/// `wtsc lsp-worker [arguments of a build]`, which the language server starts and keeps (lsp.rs): one question a line on stdin, one
/// answer a line on stdout, as JSON (worker.rs). The arguments, and so the features and the table of modules, are those of the worker
/// for its whole life.
fn work(args: Arguments) -> Result<(), String> {
    let build = worker::Build { modules: args.modules, export_all: args.export_all, places: args.places };
    use std::io::{BufRead, Write};
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| format!("lsp-worker: {e}"))?;
        let asked: serde_json::Value = serde_json::from_str(&line).map_err(|e| format!("lsp-worker: {e}"))?;
        let answer = worker::answer(&build, &asked);
        writeln!(out, "{answer}").and_then(|()| out.flush()).map_err(|e| format!("lsp-worker: {e}"))?;
    }
    Ok(())
}

fn files(args: &Arguments) -> Result<(), String> {
    if args.graph {
        for (file, imports) in compiler::import_graph(&sources(args)?, &args.modules)? {
            println!("{}", file.display());
            for one in imports {
                println!("  {}", one.display());
            }
        }
        return Ok(());
    }
    for file in compiler::all_files(&sources(args)?, &args.modules)? {
        println!("{}", file.display());
    }
    Ok(())
}

fn way(args: &Arguments) -> kept::Way {
    kept::Way { export_all: args.export_all, places: args.places, codes: args.codes.is_some() }
}

fn translate(args: Arguments) -> Result<(), String> {
    if args.by_modules {
        return by_modules(args);
    }
    let (made, _) = kept::build(&sources(&args)?, &args.modules, way(&args))?;
    for (file, text) in [(&args.codes, made.codes), (&args.names, made.names), (&args.meta, made.meta)] {
        if let Some(file) = file {
            write(file, text)?;
        }
    }
    match args.out {
        Some(out) => write(&out, made.wat),
        None => {
            print!("{}", made.wat);
            Ok(())
        }
    }
}

/// `wtsc build --modules <a.wts> -o a.wasm`: each folder of the program a module (by_modules.rs).
fn by_modules(args: Arguments) -> Result<(), String> {
    let Some(out) = args.out.clone() else { return Err(format!("--modules writes a binary: -o a.wasm (or a.wat)\n{}", usage())) };
    let to_folder = out.ends_with('/') || out.ends_with('\\') || Path::new(&out).is_dir();
    // --preset dev: each module by itself, through the cache of wtsc opt; release: the program joined, which it has to see whole
    let (mut each, mut whole) = (None, None);
    match args.preset.as_deref().map(|name| opt::preset(name).map(|passes| (name, passes))).transpose()? {
        Some(("release", _)) if to_folder => return Err("--preset release: the program has to be whole for it; -o a.wasm (or a.wat), or --preset dev for each module".into()),
        Some(("release", passes)) => whole = Some(passes),
        Some((_, passes)) => each = Some(passes),
        None => {}
    }
    let tools = by_modules::Tools::found(args.wasm_opt.clone());
    let made = by_modules::build(&sources(&args)?, &args.modules, way(&args), each, &tools)?;
    for (file, text) in [(&args.names, &made.names), (&args.meta, &made.meta), (&args.codes, &made.codes)] {
        if let Some(file) = file {
            write(file, text)?;
        }
    }
    // -o a folder: the modules as they are, each a binary, and the order to load them in; nothing is joined
    if to_folder {
        let to = PathBuf::from(&out);
        std::fs::create_dir_all(&to).map_err(|e| format!("{out}: {e}"))?;
        let mut listed = Vec::new();
        for (i, (name, bytes)) in made.modules.iter().enumerate() {
            let file = format!("{i}.wasm");
            write(&to.join(&file).to_string_lossy(), bytes)?;
            listed.push(serde_json::json!({ "name": name, "file": file }));
        }
        return write(&to.join("modules.json").to_string_lossy(), serde_json::json!({ "version": 1, "modules": listed }).to_string() + "\n");
    }
    let bytes = made.joining.join(&made.modules, whole, &tools)?;
    if out.ends_with(".wat") { by_modules::text_of(&bytes, &out, &tools) } else { write(&out, bytes) }
}

fn bind_rust(args: Arguments) -> Result<(), String> {
    let sources = sources(&args)?;
    let Some(out) = &args.out else { return Err(usage()) };
    let exports: Option<Vec<_>> = args.exports.as_ref().map(|e| e.split(',').map(str::trim).filter(|n| !n.is_empty()).collect());
    let module = args.module.as_deref().unwrap_or("main");
    if module == "gc" {
        return Err("--module gc: the instructions have that name".into());
    }
    if exports.is_some() && args.signatures.is_none() {
        return Err(format!("--exports needs --sig <file> to write to\n{}", usage()));
    }
    let (rust, signatures) = compiler::with_classes(&sources, &args.modules, true, |compiler| {
        let signatures = args.signatures.as_ref().map(|_| bind::signatures(compiler, exports.as_deref())).transpose()?;
        Ok((bind::rust(compiler, &compiler::shown(&sources), module), signatures))
    })?;
    write(out, rust)?;
    match (args.signatures, signatures) {
        (Some(file), Some(text)) => write(&file, text),
        _ => Ok(()),
    }
}

fn split_debug(args: &Arguments) -> Result<(), String> {
    let ([file], Some(out), Some(debug)) = (args.files.as_slice(), &args.out, &args.debug) else { return Err(usage()) };
    let (small, cut) = slice::split(&read(Path::new(file), |p| std::fs::read(p))?)?;
    write(debug, &cut)?;
    write(out, &small)?;
    println!("split-debug: {} bytes in {out}, {} in {debug}", small.len(), cut.len());
    Ok(())
}

fn join_debug(args: &Arguments) -> Result<(), String> {
    let ([small, debug], Some(out)) = (args.files.as_slice(), &args.out) else { return Err(usage()) };
    write(out, slice::join(&read(Path::new(small), |p| std::fs::read(p))?, &read(Path::new(debug), |p| std::fs::read(p))?)?)
}

fn link_rust(args: Arguments) -> Result<(), String> {
    let ([kernel, gc], Some(out)) = (args.files.as_slice(), &args.out) else { return Err(usage()) };
    let wasm_opt = args.wasm_opt.or_else(|| from_environment("WASM_OPT")).unwrap_or_else(|| "wasm-opt".into());
    let signatures = match &args.signatures {
        Some(file) => Some(read(Path::new(file), |p| std::fs::read_to_string(p))?),
        None => None,
    };
    let linked = link::link(&wasm_opt, Path::new(kernel), Path::new(gc), args.module.as_deref().unwrap_or("main"), signatures.as_deref())?;
    write(out, &linked.wasm)?;
    println!("link-rust: {} params and locals hold a reference, {} calls became instructions", linked.references, linked.calls);
    Ok(())
}

/// `from 'std/list'`, where the arguments do not say it: env WTSC_STD, else the folder beside the compiler (`std`, as it is handed
/// out; `lang/std` of the checkout it was built in). Where the compiler is called by a link to it, beside what the link leads to:
/// Linux says that itself, macOS says the link.
fn standard(modules: &mut files::ModuleTable) {
    if modules.0.iter().any(|(name, _)| name == "std/") {
        return;
    }
    let beside = || {
        let exe = std::env::current_exe().ok()?;
        let near = |exe: &Path| ["std", "../../../lang/std"].iter().map(|way| files::normal(&exe.with_file_name("").join(way))).find(|folder| folder.is_dir());
        near(&exe).or_else(|| near(&std::fs::canonicalize(&exe).ok()?))
    };
    if let Some(folder) = from_environment("WTSC_STD").map(PathBuf::from).or_else(beside) {
        modules.0.push(("std/".into(), folder));
    }
}

/// The first argument, where it is no file.
const COMMANDS: &[&str] = &["build", "cache", "opt", "lsp-worker", "files", "bind-rust", "link-rust", "lsp", "binaryen-flags", "vobject", "closures", "nulls", "open", "bind", "hints", "split-debug", "join-debug"];

fn run() -> Result<(), String> {
    if let Some(text) = std::env::args().nth(1).and_then(|a| simd::written(&a).or_else(|| builtins::written(&a))) {
        print!("{text}");
        return Ok(());
    }
    // `wtsc --help`, and `wtsc <command> --help` but for opt, whose flags are those of wasm-opt
    let said: Vec<String> = std::env::args().skip(1).take(2).collect();
    match said.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--version" | "-V", ..] => {
            println!("{VERSION}");
            return Ok(());
        }
        ["--help" | "-h", ..] => {
            println!("{}", usage());
            return Ok(());
        }
        [command, "--help" | "-h"] if COMMANDS.contains(command) && *command != "opt" => {
            println!("{}", usage());
            return Ok(());
        }
        _ => {}
    }
    let mut args = std::env::args().skip(1).peekable();
    let command = args.next_if(|a| COMMANDS.contains(&a.as_str()));
    if command.as_deref() == Some("lsp") {
        return lsp::serve(args.collect());
    }
    if command.as_deref() == Some("cache") {
        let rest: Vec<String> = args.collect();
        return match rest.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["clean"] => cache::clean(None).map(|said| println!("{said}")),
            ["clean", folder] => cache::clean(Some(folder)).map(|said| println!("{said}")),
            _ => Err(usage()),
        };
    }
    if command.as_deref() == Some("opt") {
        return match opt::run(args.collect())? {
            0 => Ok(()),
            // as wasm-opt ended
            code => std::process::exit(code),
        };
    }
    if command.as_deref() == Some("binaryen-flags") {
        let args = arguments(args)?;
        let passes = args.preset.as_deref().map(opt::preset).transpose()?.unwrap_or_default();
        features::set(args.features, args.defines)?;
        println!("{}", std::iter::once(features::binaryen()).chain(passes.iter().map(|p| p.to_string())).collect::<Vec<_>>().join(" "));
        return Ok(());
    }
    let mut args = arguments(args)?;
    features::set(std::mem::take(&mut args.features), std::mem::take(&mut args.defines))?;
    standard(&mut args.modules);
    setting::change(|s| s.wasm = std::mem::take(&mut args.wasm));
    match command.as_deref() {
        Some("bind-rust") => bind_rust(args).map_err(|e| format!("bind-rust: {e}")),
        Some("files") => files(&args),
        Some("bind") => match args.files.as_slice() {
            [file] => foreign::bind(file, args.module.as_deref(), args.out.as_deref()).map_err(|e| format!("bind: {e}")),
            _ => Err(usage()),
        },
        Some("vobject") => vobject::fix(&sources(&args)?, &args.modules, args.write),
        Some("closures") => closures::fix(&sources(&args)?, &args.modules, args.write),
        Some("nulls") => nulls::fix(&sources(&args)?, &args.modules, args.write),
        Some("open") => groups::fix(&sources(&args)?, &args.modules, args.write),
        Some("hints") => hints::print(&sources(&args)?, &args.modules, args.every),
        Some("split-debug") => split_debug(&args).map_err(|e| format!("split-debug: {e}")),
        Some("join-debug") => join_debug(&args).map_err(|e| format!("join-debug: {e}")),
        Some("link-rust") => link_rust(args).map_err(|e| format!("link-rust: {e}")),
        Some("lsp-worker") => work(args),
        Some(_) | None => translate(args),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

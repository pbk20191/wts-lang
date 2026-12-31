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
    /// What the build is made of besides its files and the table of modules, for the key of the cache (cache.rs).
    said: Vec<String>,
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
                files::UNSAVED.lock().expect("one thread").push((file, text.into()));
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
                views::CHECKS.store(true, std::sync::atomic::Ordering::Relaxed);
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

/// The binaries of `--wasm`, each with the hash of its bytes, for the key of the cache.
fn binaries(base: &Path) -> Vec<String> {
    let all = foreign::WASM.get().map(Vec::as_slice).unwrap_or_default();
    all.iter()
        .map(|(module, path)| {
            let path = files::normal(&std::path::absolute(path).unwrap_or_else(|_| path.clone()));
            format!("wasm {module} {} {}", cache::file_hash(&path).unwrap_or_default(), cache::relative(base, &path))
        })
        .collect()
}

/// The build of [sources] in the cache: by all that it is made of but the texts of its files. None: it is not kept.
fn kept(args: &Arguments, sources: &[PathBuf]) -> Option<cache::Build> {
    let base = files::normal(sources.first()?.parent()?);
    let place = |path: &Path| cache::relative(&base, &files::normal(path));
    let mut said = args.said.clone();
    said.extend(sources.iter().map(|f| format!("file {}", place(f))));
    said.push(format!("export-all {} places {} codes {}", args.export_all, args.places, args.codes.is_some()));
    said.extend(args.modules.0.iter().map(|(name, path)| format!("import {name} {}", place(path))));
    said.push(format!("reporter {}", args.modules.1));
    said.extend(args.modules.2.iter().map(|path| format!("shared {}", place(path))));
    said.extend(binaries(&base));
    // where the module names a file (-g, and what each code means), it names it from the working folder
    if args.places || args.codes.is_some() {
        let here = files::normal(&std::env::current_dir().ok()?);
        said.push(match here.strip_prefix(&base) {
            Ok(_) => format!("here {}", place(&here)),
            Err(_) => format!("here {} from {}", here.display(), base.display()),
        });
    }
    cache::Build::new(&base, &said)
}

fn translate(args: Arguments) -> Result<(), String> {
    if args.by_modules {
        return by_modules(args);
    }
    let sources = sources(&args)?;
    let cache = kept(&args, &sources);
    let made = match cache.as_ref().and_then(cache::Build::find) {
        Some(made) => made,
        None => {
            let base = sources.first().and_then(|f| f.parent()).map(files::normal).unwrap_or_default();
            let before = binaries(&base);
            if let Some(cache) = &cache {
                cache.watch();
            }
            let made = compiler::compile(&sources, &args.modules, args.export_all, args.places)?;
            if let Some(cache) = &cache {
                cache.keep(&made, binaries(&base) == before);
            }
            made
        }
    };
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

/// `wasm-merge`: env WASM_MERGE, beside the wasm-opt of env WASM_OPT, or that of the PATH.
fn wasm_merge() -> PathBuf {
    let exe = if cfg!(windows) { "wasm-merge.exe" } else { "wasm-merge" };
    from_environment("WASM_MERGE")
        .map(PathBuf::from)
        .or_else(|| from_environment("WASM_OPT").map(|o| PathBuf::from(o).with_file_name(exe)).filter(|p| p.exists()))
        .unwrap_or_else(|| PathBuf::from(exe))
}

/// `wtsc build --modules <a.wts> -o a.wasm`: each folder of the program is a module, translated by itself and kept in the cache by
/// itself; the modules are joined by wasm-merge (units.rs). A module that is found in the cache is not translated again.
fn by_modules(args: Arguments) -> Result<(), String> {
    use std::collections::{HashMap, HashSet};
    let Some(out) = args.out.clone() else { return Err(format!("--modules writes a binary: -o a.wasm (or a.wat)\n{}", usage())) };
    let to_folder = out.ends_with('/') || out.ends_with('\\') || Path::new(&out).is_dir();
    // --preset dev: each module by itself, through the cache of wtsc opt; release: the program joined, which it has to see whole
    let preset = args.preset.as_deref().map(|name| opt::preset(name).map(|passes| (name, passes))).transpose()?;
    if matches!(preset, Some(("release", _))) && to_folder {
        return Err("--preset release: the program has to be whole for it; -o a.wasm (or a.wat), or --preset dev for each module".into());
    }
    let sources = sources(&args)?;
    let root = files::normal(sources.first().and_then(|f| f.parent()).ok_or_else(usage)?);
    let graph = compiler::import_graph(&sources, &args.modules)?;
    let parts = units::units_of(&root, &graph);
    let module_of: HashMap<PathBuf, String> = parts.iter().flat_map(|u| u.files.iter().map(|f| (f.clone(), u.name.clone()))).collect();
    let entries: HashSet<PathBuf> = sources.iter().map(|s| files::normal(s)).collect();
    // where the modules are written: beside the cache, or a folder of their own where there is none
    let folder = cache::folder(&root).map_or_else(|| std::env::temp_dir().join(format!("wtsc-modules-{}", std::process::id())), |c| c.join("modules"));
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut merge: Vec<std::ffi::OsString> = Vec::new();
    let runtime = folder.join("runtime.wat");
    merge.extend([runtime.clone().into_os_string(), units::RUNTIME.into()]);
    let (mut throws, mut looks) = (false, false);
    let mut codes = Vec::new();
    let mut found = 0;
    for (i, unit) in parts.iter().enumerate() {
        *units::UNITS.lock().expect("one thread") = Some(units::Units {
            root: root.clone(),
            own: unit.files.iter().cloned().collect(),
            module_of: module_of.clone(),
            entries: entries.clone(),
            code_base: (i as u32) << 16,
        });
        let mut said = args.said.clone();
        said.push(format!("unit {} base {}", unit.name, i << 16));
        said.extend(parts.iter().map(|u| format!("module {} {}", u.name, u.files.iter().map(|f| cache::relative(&root, f)).collect::<Vec<_>>().join(" "))));
        said.extend(sources.iter().map(|f| format!("entry {}", cache::relative(&root, f))));
        let place = |path: &Path| cache::relative(&root, &files::normal(path));
        said.push(format!("places {} codes {} export-all {}", args.places, args.codes.is_some(), args.export_all));
        said.extend(args.modules.0.iter().map(|(name, path)| format!("import {name} {}", place(path))));
        said.push(format!("reporter {}", args.modules.1));
        said.extend(args.modules.2.iter().map(|path| format!("shared {}", place(path))));
        said.extend(binaries(&root));
        let cache = cache::Build::new(&root, &said);
        let made = match cache.as_ref().and_then(cache::Build::find) {
            Some(made) => {
                found += 1;
                made
            }
            None => {
                let before = binaries(&root);
                if let Some(cache) = &cache {
                    cache.watch();
                }
                let made = compiler::compile(&unit.files, &args.modules, args.export_all, args.places).map_err(|e| format!("{e}\n(in the module {})", unit.name));
                let made = match made {
                    Ok(made) => made,
                    Err(e) => {
                        *units::UNITS.lock().expect("one thread") = None;
                        return Err(e);
                    }
                };
                if let Some(cache) = &cache {
                    cache.keep(&made, binaries(&root) == before);
                }
                made
            }
        };
        throws |= made.wat.contains(units::THROWN);
        looks |= made.wat.contains("\"wts.index\"");
        let file = folder.join(format!("{i}.wat"));
        write(&file.to_string_lossy(), &made.wat)?;
        merge.extend([file.into_os_string(), unit.name.clone().into()]);
        if parts.len() - 1 == i {
            for (file, text) in [(&args.names, &made.names), (&args.meta, &made.meta)] {
                if let Some(file) = file {
                    write(file, text)?;
                }
            }
        }
        codes.push(made.codes.trim().trim_start_matches('[').trim_end_matches(']').trim().to_string());
    }
    *units::UNITS.lock().expect("one thread") = None;
    write(&runtime.to_string_lossy(), units::runtime_module(throws, looks))?;
    if let Some(file) = &args.codes {
        let rows: Vec<_> = codes.into_iter().filter(|c| !c.is_empty()).collect();
        write(file, format!("[\n{}\n]\n", rows.join(",\n")))?;
    }
    if from_environment("WTSC_CACHE_LOG").is_some() {
        eprintln!("wtsc: {} modules, {found} found in the cache", parts.len());
    }
    let tool = wasm_merge();
    // each module as a binary, made once for each text: wasm-merge reads a binary in a third of the time
    let binary = |text: &Path| -> Result<std::ffi::OsString, String> {
        let wat = read(text, |p| std::fs::read(p))?;
        let made = folder.join("bin").join(format!("{}.wasm", cache::hex(&cache::sha256(&wat))));
        if !made.exists() {
            std::fs::create_dir_all(made.parent().expect("in bin/")).map_err(|e| format!("{}: {e}", folder.display()))?;
            let aside = made.with_extension(format!("{}.tmp", std::process::id()));
            run_tool(&tool.with_file_name(if cfg!(windows) { "wasm-as.exe" } else { "wasm-as" }), |c| {
                c.arg(text).arg("-o").arg(&aside).args(features::binaryen().split_whitespace());
                if args.places {
                    c.arg("-g");
                }
            })?;
            let _ = std::fs::rename(&aside, &made);
        }
        Ok(made.into_os_string())
    };
    let wasm_opt = args.wasm_opt.clone().or_else(|| from_environment("WASM_OPT")).unwrap_or_else(|| {
        let beside = tool.with_file_name(if cfg!(windows) { "wasm-opt.exe" } else { "wasm-opt" });
        if beside.exists() { beside.to_string_lossy().into() } else { "wasm-opt".into() }
    });
    let kept = cache::folder(&root);
    // wasm-opt through the cache of wtsc opt (opt.rs): the same module with the same flags is read back
    let optimised = |input: &Path, passes: &[&str], output: &Path| -> Result<(), String> {
        let mut line: Vec<String> = features::binaryen().split_whitespace().map(String::from).collect();
        line.extend(passes.iter().map(|p| p.to_string()));
        if args.places {
            line.push("-g".into());
        }
        line.extend([input.to_string_lossy().into(), "-o".into(), output.to_string_lossy().into()]);
        opt::cached(&wasm_opt, &line, kept.as_deref()).map_err(|code| format!("wasm-opt ended with {code} (on {})", input.display()))
    };
    let mut modules: Vec<(Vec<u8>, std::ffi::OsString)> = Vec::new();
    for (i, pair) in merge.chunks(2).enumerate() {
        let made = PathBuf::from(binary(Path::new(&pair[0]))?);
        let bytes = match preset {
            Some(("dev", passes)) => {
                let aside = folder.join(format!("opt-{}-{i}.wasm", std::process::id()));
                let done = optimised(&made, passes, &aside).and_then(|()| read(&aside, |p| std::fs::read(p)));
                let _ = std::fs::remove_file(&aside);
                done?
            }
            _ => read(&made, |p| std::fs::read(p))?,
        };
        modules.push((bytes, pair[1].clone()));
    }
    // --export-all: what each module offers is given the program's name, now that all are known (units.rs)
    if args.export_all {
        let exports = modules.iter().map(|(bytes, _)| export_names(bytes)).collect::<Result<Vec<_>, _>>()?;
        let names = units::export_all_names(&exports);
        for ((bytes, _), names) in modules.iter_mut().zip(names) {
            *bytes = renamed_exports(bytes, |e| match names.get(e) {
                Some(name) => Some(name.clone()),
                None if units::is_export_all_key(e) => None,
                None => Some(e.to_string()),
            })?;
        }
    }
    // -o a folder: the modules as they are, each a binary, and the order to load them in; nothing is joined
    if to_folder {
        let to = PathBuf::from(&out);
        std::fs::create_dir_all(&to).map_err(|e| format!("{out}: {e}"))?;
        let mut listed = Vec::new();
        for (i, (bytes, name)) in modules.iter().enumerate() {
            let file = format!("{i}.wasm");
            write(&to.join(&file).to_string_lossy(), bytes)?;
            listed.push(serde_json::json!({ "name": name.to_string_lossy(), "file": file }));
        }
        return write(&to.join("modules.json").to_string_lossy(), serde_json::json!({ "version": 1, "modules": listed }).to_string() + "\n");
    }
    let mut joined_from = Vec::new();
    for (i, (bytes, name)) in modules.iter().enumerate() {
        let file = folder.join(format!("in-{}-{i}.wasm", std::process::id()));
        write(&file.to_string_lossy(), bytes)?;
        joined_from.extend([file.into_os_string(), name.clone()]);
    }
    let joined = folder.join(format!("joined-{}.wasm", std::process::id()));
    let done = run_tool(&tool, |c| {
        c.args(&joined_from).arg("-o").arg(&joined).args(features::binaryen().split_whitespace());
        if args.places {
            c.arg("-g");
        }
    });
    for file in joined_from.iter().step_by(2) {
        let _ = std::fs::remove_file(file);
    }
    let bytes = done.and_then(|()| read(&joined, |p| std::fs::read(p)));
    let _ = std::fs::remove_file(&joined);
    // the names by which the modules reached each other are not exports of the program; nothing else is changed
    let mut bytes = without_cross_exports(&bytes?)?;
    if let Some(("release", passes)) = preset {
        let (whole, done) = (folder.join(format!("whole-{}.wasm", std::process::id())), folder.join(format!("release-{}.wasm", std::process::id())));
        write(&whole.to_string_lossy(), &bytes)?;
        let made = optimised(&whole, passes, &done).and_then(|()| read(&done, |p| std::fs::read(p)));
        let _ = std::fs::remove_file(&whole);
        let _ = std::fs::remove_file(&done);
        bytes = made?;
    }
    if !out.ends_with(".wat") {
        return write(&out, bytes);
    }
    write(&format!("{out}.wasm"), &bytes)?;
    let done = run_tool(&tool.with_file_name(if cfg!(windows) { "wasm-dis.exe" } else { "wasm-dis" }), |c| {
        c.arg(format!("{out}.wasm")).arg("-o").arg(&out).args(features::binaryen().split_whitespace());
    });
    let _ = std::fs::remove_file(format!("{out}.wasm"));
    done
}

/// The joined module without the exports by which its modules reached each other (`file#name`): those are no exports of the program.
/// Nothing else of the binary changes, and no index moves.
pub fn without_cross_exports(wasm: &[u8]) -> Result<Vec<u8>, String> {
    renamed_exports(wasm, |e| (!e.contains('#')).then(|| e.to_string()))
}

/// The names of the exports of [wasm].
fn export_names(wasm: &[u8]) -> Result<Vec<String>, String> {
    use wasmparser::{Parser, Payload};
    let mut out = Vec::new();
    for payload in Parser::new(0).parse_all(wasm) {
        if let Payload::ExportSection(reader) = payload.map_err(|e| format!("a module: {e}"))? {
            for e in reader {
                out.push(e.map_err(|e| format!("a module: {e}"))?.name.to_string());
            }
        }
    }
    Ok(out)
}

/// [wasm] with each export by the name that [name] gives it, or without it (None). Nothing else of the binary changes, and no
/// index moves.
fn renamed_exports(wasm: &[u8], name: impl Fn(&str) -> Option<String>) -> Result<Vec<u8>, String> {
    use wasmparser::{Parser, Payload};
    let mut out = wasm_encoder::Module::new();
    for payload in Parser::new(0).parse_all(wasm) {
        match payload.map_err(|e| format!("the joined module: {e}"))? {
            Payload::ExportSection(reader) => {
                let mut exports = wasm_encoder::ExportSection::new();
                for e in reader {
                    let e = e.map_err(|e| format!("the joined module: {e}"))?;
                    if let Some(to) = name(e.name) {
                        exports.export(&to, wasm_encoder::ExportKind::from(e.kind), e.index);
                    }
                }
                out.section(&exports);
            }
            other => {
                if let Some((id, range)) = other.as_section() {
                    out.section(&wasm_encoder::RawSection { id, data: &wasm[range.start as usize..range.end as usize] });
                }
            }
        }
    }
    Ok(out.finish())
}

/// Runs a tool of Binaryen.
fn run_tool(tool: &Path, args: impl FnOnce(&mut std::process::Command)) -> Result<(), String> {
    let mut command = std::process::Command::new(tool);
    args(&mut command);
    let done = command.output().map_err(|e| format!("{}: {e} (Binaryen's tools: env WASM_MERGE says where wasm-merge is, and the others are beside it)", tool.display()))?;
    if !done.status.success() {
        return Err(format!("{}: {}", tool.file_name().unwrap_or_default().to_string_lossy(), String::from_utf8_lossy(&done.stderr)));
    }
    Ok(())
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
        return opt::run(args.collect());
    }
    if command.as_deref() == Some("binaryen-flags") {
        let args = arguments(args)?;
        let passes = args.preset.as_deref().map(opt::preset).transpose()?.unwrap_or_default();
        features::set(args.features, args.defines)?;
        println!("{}", std::iter::once(features::binaryen()).chain(passes.iter().map(|p| p.to_string())).collect::<Vec<_>>().join(" "));
        return Ok(());
    }
    let mut args = arguments(args)?;
    let mut sorted = args.features.clone();
    sorted.sort_unstable();
    args.said = vec![format!("features {sorted:?}"), format!("defines {:?}", args.defines), format!("debug-checks {}", views::CHECKS.load(std::sync::atomic::Ordering::Relaxed))];
    features::set(std::mem::take(&mut args.features), std::mem::take(&mut args.defines))?;
    standard(&mut args.modules);
    let _ = foreign::WASM.set(std::mem::take(&mut args.wasm));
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

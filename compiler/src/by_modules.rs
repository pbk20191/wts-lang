//! `wtsc build --modules`: each folder of the program is a module, translated by itself and kept in the cache by itself (units.rs says
//! what crosses between them); the modules are binaries, to be loaded one after the other or joined by wasm-merge. A module that is
//! found in the cache is not translated again.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use crate::files::{ModuleTable, normal};
use crate::kept::{self, Way};
use crate::opt::{self, Said};
use crate::setting::{self, environment};
use crate::{cache, compiler, units};

/// The tools of Binaryen: where they are.
#[derive(Clone)]
pub struct Tools {
    /// `wasm-merge`; `wasm-as` and `wasm-dis` are beside it.
    pub wasm_merge: PathBuf,
    pub wasm_opt: String,
}

impl Tools {
    /// `wasm-merge`: env WASM_MERGE, beside the wasm-opt of env WASM_OPT, or that of the PATH. `wasm-opt`: [wasm_opt], env WASM_OPT,
    /// beside wasm-merge, or that of the PATH.
    pub fn found(wasm_opt: Option<String>) -> Tools {
        let wasm_merge = environment("WASM_MERGE")
            .map(PathBuf::from)
            .or_else(|| environment("WASM_OPT").map(|o| PathBuf::from(o).with_file_name(exe("wasm-merge"))).filter(|p| p.exists()))
            .unwrap_or_else(|| PathBuf::from(exe("wasm-merge")));
        let wasm_opt = wasm_opt.or_else(|| environment("WASM_OPT")).unwrap_or_else(|| {
            let beside = wasm_merge.with_file_name(exe("wasm-opt"));
            if beside.exists() { beside.to_string_lossy().into() } else { "wasm-opt".into() }
        });
        Tools { wasm_merge, wasm_opt }
    }

    fn beside(&self, name: &str) -> PathBuf {
        self.wasm_merge.with_file_name(exe(name))
    }
}

fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.into() }
}

/// The program in modules: each its name and its binary, in the order to load them in; and what is said of the whole.
pub struct Modules {
    pub modules: Vec<(String, Vec<u8>)>,
    pub codes: String,
    pub names: String,
    pub meta: String,
    pub joining: Joining,
}

/// What joining the modules has to know of the build that made them.
pub struct Joining {
    places: bool,
    /// Where the runs of wasm-opt are kept, and the binaries.
    kept: Option<PathBuf>,
}

/// Where the modules lie while they are made: a folder of this build's own, gone after it.
struct Aside(PathBuf);

impl Aside {
    fn new(root: Option<&Path>) -> Result<Aside, String> {
        // beside the cache, or where there is none among the temporary ones
        let folder = root.map_or_else(std::env::temp_dir, |c| c.join("modules")).join(format!("wtsc-{}", cache::unique()));
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(Aside(folder))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs a tool of Binaryen.
pub fn run_tool(tool: &Path, args: impl FnOnce(&mut Command)) -> Result<(), String> {
    let mut command = Command::new(tool);
    args(&mut command);
    let done = command.output().map_err(|e| format!("{}: {e} (Binaryen's tools: env WASM_MERGE says where wasm-merge is, and the others are beside it)", tool.display()))?;
    if !done.status.success() {
        return Err(format!("{}: {}", tool.file_name().unwrap_or_default().to_string_lossy(), String::from_utf8_lossy(&done.stderr)));
    }
    Ok(())
}

/// wasm-opt with [passes] through the cache of `wtsc opt` (opt.rs): the same module with the same flags is read back.
fn optimised(tools: &Tools, input: &Path, passes: &[&str], places: bool, output: &Path, kept: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut line = kept::binaryen();
    line.extend(passes.iter().map(|p| p.to_string()));
    if places {
        line.push("-g".into());
    }
    line.extend([input.to_string_lossy().into(), "-o".into(), output.to_string_lossy().into()]);
    let mut said = if setting::of(|s| s.embedded) { Said::Held(Vec::new(), Vec::new()) } else { Said::Ours };
    opt::through(&tools.wasm_opt, &line, kept, &mut said).map_err(|code| {
        let why = match &said {
            Said::Held(_, err) => format!(": {}", String::from_utf8_lossy(err).trim()),
            Said::Ours => String::new(),
        };
        format!("wasm-opt ended with {code} (on {}){why}", input.display())
    })?;
    read(output)
}

/// The modules of the program of [sources]. [passes]: what wasm-opt does to each by itself; None: nothing.
pub fn build(sources: &[PathBuf], table: &ModuleTable, way: Way, passes: Option<&[&str]>, tools: &Tools) -> Result<Modules, String> {
    let root = normal(sources.first().and_then(|f| f.parent()).ok_or("no file is given")?);
    let graph = compiler::import_graph(sources, table)?;
    let parts = units::units_of(&root, &graph);
    let module_of: HashMap<PathBuf, String> = parts.iter().flat_map(|u| u.files.iter().map(|f| (f.clone(), u.name.clone()))).collect();
    let entries: HashSet<PathBuf> = sources.iter().map(|s| normal(s)).collect();
    let kept = cache::folder(&root);
    let aside = Aside::new(kept.as_deref())?;
    // each module as a binary, made once for each text where there is a cache: wasm-merge reads a binary in a third of the time
    let bin = kept.as_ref().map_or_else(|| aside.file("bin"), |c| c.join("modules").join("bin"));
    std::fs::create_dir_all(&bin).map_err(|e| format!("{}: {e}", bin.display()))?;
    let binary = |i: usize, wat: &str| -> Result<PathBuf, String> {
        let made = bin.join(format!("{}.wasm", cache::hex(&cache::sha256(wat.as_bytes()))));
        if !made.exists() {
            let (text, new) = (aside.file(&format!("{i}.wat")), made.with_extension(format!("{}.tmp", cache::unique())));
            write(&text, wat)?;
            run_tool(&tools.beside("wasm-as"), |c| {
                c.arg(&text).arg("-o").arg(&new).args(kept::binaryen());
                if way.places {
                    c.arg("-g");
                }
            })?;
            let _ = std::fs::rename(&new, &made);
        }
        Ok(made)
    };
    let place = |path: &Path| cache::relative(&root, path);
    let mut wats: Vec<(String, String)> = Vec::new();
    let (mut throws, mut looks, mut found) = (false, false, 0);
    let (mut codes, mut names, mut meta) = (Vec::new(), String::new(), String::new());
    for (i, unit) in parts.iter().enumerate() {
        let own = units::Units { root: root.clone(), own: unit.files.iter().cloned().collect(), module_of: module_of.clone(), entries: entries.clone(), code_base: (i as u32) << 16 };
        let mut said = kept::said();
        said.push(format!("unit {} base {}", unit.name, i << 16));
        said.extend(parts.iter().map(|u| format!("module {} {}", u.name, u.files.iter().map(|f| place(f)).collect::<Vec<_>>().join(" "))));
        said.extend(sources.iter().map(|f| format!("entry {}", place(f))));
        said.push(format!("places {} codes {} export-all {}", way.places, way.codes, way.export_all));
        said.extend(kept::said_of_table(table, &root));
        let (made, was) = setting::with(
            |s| s.units = Some(Arc::new(own)),
            || kept::found_or(cache::Build::new(&root, &said), &root, || compiler::compile(&unit.files, table, way.export_all, way.places).map_err(|e| format!("{e}\n(in the module {})", unit.name))),
        )?;
        found += usize::from(was);
        throws |= made.wat.contains(units::THROWN);
        looks |= made.wat.contains("\"wts.index\"");
        codes.push(made.codes.trim().trim_start_matches('[').trim_end_matches(']').trim().to_string());
        (names, meta) = (made.names, made.meta);
        wats.push((unit.name.clone(), made.wat));
    }
    if environment("WTSC_CACHE_LOG").is_some() {
        eprintln!("wtsc: {} modules, {found} found in the cache", parts.len());
    }
    wats.insert(0, (units::RUNTIME.into(), units::runtime_module(throws, looks)));
    let mut modules: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, (name, wat)) in wats.into_iter().enumerate() {
        let made = binary(i, &wat)?;
        let bytes = match passes {
            Some(passes) => optimised(tools, &made, passes, way.places, &aside.file(&format!("opt-{i}.wasm")), kept.as_deref())?,
            None => read(&made)?,
        };
        modules.push((name, bytes));
    }
    // --export-all: what each module offers is given the program's name, now that all are known (units.rs)
    if way.export_all {
        let exports = modules.iter().map(|(_, bytes)| export_names(bytes)).collect::<Result<Vec<_>, _>>()?;
        for ((_, bytes), names) in modules.iter_mut().zip(units::export_all_names(&exports)) {
            *bytes = renamed_exports(bytes, |e| match names.get(e) {
                Some(name) => Some(name.clone()),
                None if units::is_export_all_key(e) => None,
                None => Some(e.to_string()),
            })?;
        }
    }
    codes.retain(|c| !c.is_empty());
    Ok(Modules { modules, codes: format!("[\n{}\n]\n", codes.join(",\n")), names, meta, joining: Joining { places: way.places, kept } })
}

impl Joining {
    /// The modules joined into one by wasm-merge; [passes]: what wasm-opt does to it, which sees the program whole.
    pub fn join(&self, modules: &[(String, Vec<u8>)], passes: Option<&[&str]>, tools: &Tools) -> Result<Vec<u8>, String> {
        let aside = Aside::new(self.kept.as_deref())?;
        let mut from: Vec<OsString> = Vec::new();
        for (i, (name, bytes)) in modules.iter().enumerate() {
            let file = aside.file(&format!("in-{i}.wasm"));
            write(&file, bytes)?;
            from.extend([file.into_os_string(), name.into()]);
        }
        let joined = aside.file("joined.wasm");
        run_tool(&tools.wasm_merge, |c| {
            c.args(&from).arg("-o").arg(&joined).args(kept::binaryen());
            if self.places {
                c.arg("-g");
            }
        })?;
        // the names by which the modules reached each other are not exports of the program; nothing else is changed
        let bytes = renamed_exports(&read(&joined)?, |e| (!e.contains('#')).then(|| e.to_string()))?;
        let Some(passes) = passes else { return Ok(bytes) };
        let whole = aside.file("whole.wasm");
        write(&whole, &bytes)?;
        optimised(tools, &whole, passes, self.places, &aside.file("release.wasm"), self.kept.as_deref())
    }
}

/// The text of a binary, by wasm-dis, written to [out].
pub fn text_of(bytes: &[u8], out: &str, tools: &Tools) -> Result<(), String> {
    let binary = PathBuf::from(format!("{out}.wasm"));
    write(&binary, bytes)?;
    let done = run_tool(&tools.beside("wasm-dis"), |c| {
        c.arg(&binary).arg("-o").arg(out).args(kept::binaryen());
    });
    let _ = std::fs::remove_file(&binary);
    done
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

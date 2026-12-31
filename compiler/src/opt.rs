//! `wtsc opt`: Binaryen's wasm-opt, run through the cache of builds (cache.rs). The same module, with the same flags, to the same
//! wasm-opt is read back and not optimised again; what is written is what wasm-opt writes, to the byte, and what it says on stdout and
//! stderr is said again.
//!
//! The key is what goes into the run and nothing else: the bytes of the module given (and of a source map given with `-ism`), every
//! flag in its order, and the wasm-opt (what `--version` says of it, and the size of its file). Where the module is, and where the
//! output goes, are not in it: wasm-opt writes the same there. A run is kept under `.wts-cache/v1/opt/` of the folder of the module
//! given, or where env WTSC_CACHE says; WTSC_CACHE_SIZE and `wtsc cache clean` count it with the builds.
//!
//! A run is not kept where a flag reads or writes a file of which the key knows nothing (`--symbolmap=file`, the wrappers of
//! `--emit-*-wrapper`, `--initial-fuzz`, a list `@@file` of a pass): it is run as it is. So is one whose arguments are not understood:
//! a second file where one module is given, most likely the value of an option that is not known here.
//!
//! `--preset dev`: `-O1`, little work and the binary soon; `--preset release`: the line for a module that is whole (docs/language.md,
//! 22). Either puts the features of the build first (`wtsc binaryen-flags`, from --features and env WTSC_FEATURES).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::cache;

/// What `--preset dev` adds after the features.
pub const DEV: &[&str] = &["-O1"];
/// What `--preset release` adds: the line of docs/language.md 22 for a module that is whole.
pub const RELEASE: &[&str] = &["--closed-world", "--type-unfinalizing", "-O2", "--type-ssa", "--gufa", "-O2", "--type-merging", "-O2", "--type-finalizing", "--reorder-types"];

pub fn preset(name: &str) -> Result<&'static [&'static str], String> {
    match name {
        "dev" => Ok(DEV),
        "release" => Ok(RELEASE),
        other => Err(format!("--preset {other}: dev or release")),
    }
}

/// The options of wasm-opt that take the argument after them (or after `=`).
const VALUED: &[&str] = &[
    "-o",
    "--output",
    "-osm",
    "--output-source-map",
    "-osu",
    "--output-source-map-url",
    "-ism",
    "--input-source-map",
    "-ol",
    "--optimize-level",
    "-s",
    "--shrink-level",
    "-pa",
    "--pass-arg",
    "-sp",
    "--skip-pass",
    "-aimfs",
    "--always-inline-max-function-size",
    "-fimfs",
    "--flexible-inline-max-function-size",
    "-oimfs",
    "--one-caller-inline-max-function-size",
    "-pii",
    "--partial-inlining-ifs",
    "-if",
    "--initial-fuzz",
    "-esw",
    "--emit-spec-wrapper",
    "-ejs",
    "--emit-js-wrapper",
    "--emit-wasm2c-wrapper",
];

/// Whether [name] (with [value]) reads or writes a file that the key does not know of.
fn elsewhere(name: &str, value: Option<&str>) -> bool {
    matches!(name, "-if" | "--initial-fuzz" | "-ttf" | "--translate-to-fuzz" | "-esw" | "--emit-spec-wrapper" | "-ejs" | "--emit-js-wrapper" | "--emit-wasm2c-wrapper")
        || (matches!(name, "--symbolmap" | "--print-function-map") && value.is_some())
        || value.is_some_and(|v| v.contains("@@"))
        || name.contains("@@")
}

/// What one run reads and writes, as the cache sees it.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub input: String,
    pub out: Option<String>,
    pub map: Option<String>,
    pub map_in: Option<String>,
    /// The flags, in their order, with the files that they write and read put as `<out>`, `<map>`, `<map-in>`; the module given is not
    /// among them.
    pub key: Vec<String>,
}

/// What [args] (all that wasm-opt is given) read and write; None: they are not understood, or read or write another file.
pub fn plan(args: &[String]) -> Option<Plan> {
    let mut plan = Plan { input: String::new(), out: None, map: None, map_in: None, key: Vec::new() };
    let mut input = None;
    let mut all = args.iter();
    while let Some(arg) = all.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg.as_str(), None),
        };
        if VALUED.contains(&name) {
            let value = match inline {
                Some(v) => v.to_string(),
                None => all.next()?.clone(),
            };
            if elsewhere(name, Some(&value)) {
                return None;
            }
            let shown = match name {
                "-o" | "--output" => {
                    plan.out = Some(value);
                    "<out>".to_string()
                }
                "-osm" | "--output-source-map" => {
                    plan.map = Some(value);
                    "<map>".to_string()
                }
                "-ism" | "--input-source-map" => {
                    plan.map_in = Some(value);
                    "<map-in>".to_string()
                }
                _ => value,
            };
            plan.key.push(format!("{name} {shown}"));
        } else if arg.starts_with('-') && arg != "-" {
            if elsewhere(name, inline) {
                return None;
            }
            plan.key.push(arg.clone());
        } else {
            // one module; a second one is most likely the value of an option that is not known here
            if input.is_some() {
                return None;
            }
            // where it stands among the flags says nothing to wasm-opt
            input = Some(arg.clone());
        }
    }
    plan.input = input?;
    Some(plan)
}

/// The file of [exe]: a path, or the first of the PATH.
fn locate(exe: &str) -> Option<PathBuf> {
    let ends: &[&str] = if cfg!(windows) { &["", ".exe"] } else { &[""] };
    let with = |p: &Path| ends.iter().map(|e| PathBuf::from(format!("{}{e}", p.display()))).find(|c| c.is_file());
    let path = Path::new(exe);
    if path.components().count() > 1 {
        return with(path);
    }
    std::env::split_paths(&std::env::var_os("PATH")?).find_map(|dir| with(&dir.join(exe)))
}

/// What the key says of the wasm-opt: its version and the size of its file. `--version` is asked once for each file of it (by
/// where it is, its size and when it was written), and kept beside the runs.
fn tool(exe: &str, root: &Path) -> Option<String> {
    let file = locate(exe)?;
    let meta = std::fs::metadata(&file).ok()?;
    let written = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let memo = root.join("tools").join(&cache::hex(&cache::sha256(format!("{} {} {written}", file.display(), meta.len()).as_bytes()))[..32]);
    let version = match std::fs::read_to_string(&memo) {
        Ok(v) => v,
        Err(_) => {
            let said = Command::new(&file).arg("--version").output().ok().filter(|o| o.status.success())?;
            let version = String::from_utf8_lossy(&said.stdout).trim().to_string();
            let aside = root.join("tmp").join(cache::unique());
            let _ = std::fs::create_dir_all(root.join("tmp")).and_then(|_| std::fs::create_dir_all(root.join("tools")));
            if std::fs::write(&aside, &version).is_ok() && std::fs::rename(&aside, &memo).is_err() {
                let _ = std::fs::remove_file(&aside);
            }
            version
        }
    };
    Some(format!("{version}\nsize {}", meta.len()))
}

/// The key of a run: the same text as test/helpers.mjs makes.
pub fn key(tool: &str, plan: &Plan, input: &[u8], map_in: Option<&[u8]>) -> String {
    let mut text = format!("wasm-opt {tool}\nin {}\n", cache::hex(&cache::sha256(input)));
    if let Some(bytes) = map_in {
        text += &format!("map-in {}\n", cache::hex(&cache::sha256(bytes)));
    }
    for arg in &plan.key {
        text += &format!("arg {arg}\n");
    }
    cache::hex(&cache::sha256(text.as_bytes()))
}

/// wasm-opt with [args], as it is: how it ends is how this ends.
fn as_it_is(exe: &str, args: &[String], said: &mut Said) -> Result<(), i32> {
    let mut command = Command::new(exe);
    command.args(args);
    let status = match said {
        Said::Ours => command.status(),
        Said::Held(..) => command.output().map(|made| {
            said.add(&made.stdout, &made.stderr);
            made.status
        }),
    };
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(status.code().unwrap_or(1)),
        Err(e) => said.not_run(exe, &e),
    }
}

/// The parts of a run that is kept, each a file of its entry, and the one written last: an entry with it is whole.
const OUT: &str = "out";
const MAP: &str = "map";
const STDOUT: &str = "stdout";
const STDERR: &str = "stderr";
const USED: &str = "used";

fn replay(entry: &Path, plan: &Plan, said: &mut Said) -> Option<()> {
    if !entry.join(USED).exists() {
        return None;
    }
    let read = |part: &str| std::fs::read(entry.join(part)).ok();
    let out = match &plan.out {
        Some(_) => Some(read(OUT)?),
        None => None,
    };
    let map = match &plan.map {
        Some(_) => Some(read(MAP)?),
        None => None,
    };
    let (stdout, stderr) = (read(STDOUT)?, read(STDERR)?);
    for (file, bytes) in [(&plan.out, out), (&plan.map, map)] {
        if let (Some(file), Some(bytes)) = (file, bytes) {
            std::fs::write(file, bytes).ok()?;
        }
    }
    said.add(&stdout, &stderr);
    let _ = std::fs::File::options().write(true).open(entry.join(USED)).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Some(())
}

fn keep(root: &Path, entry: &Path, plan: &Plan, stdout: &[u8], stderr: &[u8]) -> std::io::Result<()> {
    let aside = root.join("tmp").join(cache::unique());
    std::fs::create_dir_all(&aside)?;
    let done = (|| {
        let mut size = stdout.len() + stderr.len();
        for (file, part) in [(&plan.out, OUT), (&plan.map, MAP)] {
            if let Some(file) = file {
                let bytes = std::fs::read(file)?;
                size += bytes.len();
                std::fs::write(aside.join(part), bytes)?;
            }
        }
        std::fs::write(aside.join(STDOUT), stdout)?;
        std::fs::write(aside.join(STDERR), stderr)?;
        std::fs::write(aside.join(USED), size.to_string())?;
        std::fs::create_dir_all(entry.parent().expect("in opt/"))?;
        // another run may have put the same there first: it is the same
        if std::fs::rename(&aside, entry).is_err() && !entry.join(USED).exists() {
            return Err(std::io::Error::other("the entry could not be put in place"));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&aside);
    done
}

/// `wtsc opt <module.wat|.wasm> [--preset dev|release] [--features=..] [--wasm-opt=<path>] [flags of wasm-opt..]`.
/// Ok: how wasm-opt ended, 0 where it went well.
pub fn run(given: Vec<String>) -> Result<i32, String> {
    let mut passed = Vec::new();
    let (mut preset_name, mut exe, mut features) = (None, None, Vec::new());
    if let Some(list) = crate::setting::environment("WTSC_FEATURES") {
        crate::features::read_features(&mut features, &list).map_err(|e| format!("WTSC_FEATURES: {e}"))?;
    }
    let mut all = given.into_iter();
    while let Some(arg) = all.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name.to_string(), Some(value.to_string())),
            _ => (arg.clone(), None),
        };
        let mut value = || inline.clone().or_else(|| all.next()).ok_or_else(|| format!("{name} needs a value"));
        match name.as_str() {
            "--preset" => preset_name = Some(value()?),
            "--wasm-opt" => exe = Some(value()?),
            "--features" => crate::features::read_features(&mut features, &value()?)?,
            _ => passed.push(arg),
        }
    }
    let mut args: Vec<String> = Vec::new();
    if let Some(name) = &preset_name {
        let passes = preset(name)?;
        crate::features::set(features, Vec::new())?;
        args.extend(crate::features::binaryen().split(' ').map(String::from));
        args.extend(passes.iter().map(|p| p.to_string()));
    }
    args.extend(passed);
    let exe = exe.or_else(|| crate::setting::environment("WASM_OPT")).unwrap_or_else(|| "wasm-opt".into());

    let input = plan(&args).map(|p| std::path::absolute(&p.input).unwrap_or_else(|_| PathBuf::from(&p.input)));
    let folder = input.as_ref().and_then(|i| i.parent().and_then(cache::folder));
    Ok(cached(&exe, &args, folder.as_deref()).err().unwrap_or(0))
}

/// Where what wasm-opt says goes.
pub enum Said {
    /// To the stdout and stderr of the process.
    Ours,
    /// Here: of stdout, of stderr.
    Held(Vec<u8>, Vec<u8>),
}

impl Said {
    fn add(&mut self, stdout: &[u8], stderr: &[u8]) {
        match self {
            Said::Ours => {
                let _ = std::io::stdout().write_all(stdout);
                let _ = std::io::stderr().write_all(stderr);
            }
            Said::Held(out, err) => {
                out.extend_from_slice(stdout);
                err.extend_from_slice(stderr);
            }
        }
    }

    /// wasm-opt could not be started.
    fn not_run(&mut self, exe: &str, e: &std::io::Error) -> Result<(), i32> {
        self.add(&[], format!("{exe}: {e} (Binaryen's wasm-opt: --wasm-opt=<path>, env WASM_OPT, or the PATH)\n").as_bytes());
        Err(1)
    }
}

/// wasm-opt with [args], through the cache under [folder] (a `.wts-cache/`; None: no cache), as `wtsc opt` runs it: what it says
/// on stdout and stderr is said again. Err: how it ended where it failed; it has said why.
pub fn cached(exe: &str, args: &[String], folder: Option<&Path>) -> Result<(), i32> {
    through(exe, args, folder, &mut Said::Ours)
}

/// [cached], what it says going to [said].
pub fn through(exe: &str, args: &[String], folder: Option<&Path>, said: &mut Said) -> Result<(), i32> {
    let Some(plan) = plan(args) else {
        cache::log("opt not kept: a flag reads or writes a file that the key does not know of, or is not known here");
        return as_it_is(exe, args, said);
    };
    let input_path = std::path::absolute(&plan.input).unwrap_or_else(|_| PathBuf::from(&plan.input));
    let (Some(root), Ok(input)) = (folder, std::fs::read(&input_path)) else {
        return as_it_is(exe, args, said);
    };
    let root = root.join(cache::FORM);
    let map_in = match &plan.map_in {
        Some(file) => match std::fs::read(file) {
            Ok(bytes) => Some(bytes),
            Err(_) => return as_it_is(exe, args, said),
        },
        None => None,
    };
    let Some(tool) = tool(exe, &root) else { return as_it_is(exe, args, said) };
    let key = key(&tool, &plan, &input, map_in.as_deref());
    let entry = root.join("opt").join(&key);
    if replay(&entry, &plan, said).is_some() {
        cache::log(format!("found opt {}", &key[..12]));
        return Ok(());
    }
    cache::log(format!("opt anew {}", &key[..12]));
    let made = match Command::new(exe).args(args).output() {
        Ok(made) => made,
        Err(e) => return said.not_run(exe, &e),
    };
    said.add(&made.stdout, &made.stderr);
    if !made.status.success() {
        return Err(made.status.code().unwrap_or(1));
    }
    // the module given may be the one written: then what was read is what the key says, and what is there now is the output
    match keep(&root, &entry, &plan, &made.stdout, &made.stderr) {
        Ok(()) => cache::log(format!("kept opt {}", &key[..12])),
        Err(e) => cache::log(format!("opt not kept: {e}")),
    }
    cache::trim(&root, cache::most(), &entry);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(all: &[&str]) -> Vec<String> {
        all.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn what_a_run_reads_and_writes() {
        let p = plan(&s(&["a.wat", "--enable-gc", "-O2", "-g", "-osm", "a.map", "--output=a.wasm", "-osu", "a.map"])).unwrap();
        assert_eq!((p.input.as_str(), p.out.as_deref(), p.map.as_deref()), ("a.wat", Some("a.wasm"), Some("a.map")));
        assert_eq!(p.key, s(&["--enable-gc", "-O2", "-g", "-osm <map>", "--output <out>", "-osu a.map"]));
        // where the files are is not in the key
        let q = plan(&s(&["x/b.wat", "--enable-gc", "-O2", "-g", "-osm", "y.map", "--output=z.wasm", "-osu", "a.map"])).unwrap();
        assert_eq!(p.key, q.key);
        // nor where the module stands among the flags
        assert_eq!(plan(&s(&["--enable-gc", "-O2", "-g", "-osm", "a.map", "a.wat", "--output=a.wasm", "-osu", "a.map"])).unwrap().key, p.key);
        assert_eq!(plan(&s(&["a.wasm", "-ism", "a.map", "-o", "b.wasm"])).unwrap().map_in.as_deref(), Some("a.map"));
        assert_eq!(plan(&s(&["a.wasm", "--pass-arg=string-constants-module@", "-O1"])).unwrap().key, s(&["--pass-arg string-constants-module@", "-O1"]));
    }

    #[test]
    fn what_is_run_as_it_is() {
        assert!(plan(&s(&["a.wasm", "--symbolmap=a.sym"])).is_none());
        assert!(plan(&s(&["a.wasm", "--asyncify", "--pass-arg=asyncify-imports@@list.txt"])).is_none());
        assert!(plan(&s(&["a.wasm", "-ttf"])).is_none());
        assert!(plan(&s(&["a.wasm", "--unknown-with-value", "10"])).is_none(), "a second file: not understood");
        assert!(plan(&s(&["-O2"])).is_none(), "no module");
        assert!(plan(&s(&["a.wasm", "-o"])).is_none(), "-o without its file");
        assert!(plan(&s(&["a.wasm", "--symbolmap"])).is_some(), "the map of functions on stdout");
    }
}

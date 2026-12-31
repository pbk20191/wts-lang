//! The build that the language server asks for: one question, as JSON, and its answer. `wtsc lsp-worker` (main.rs) answers them a
//! line each, in a process that the server keeps (lsp.rs); the server of the browser (../../compiler-wasm) answers them in its own
//! instance, with the texts it was given (vfs.rs).
//!
//! A question names a file; `unsaved`, the texts of an editor as `--unsaved` gives them; `check`: built as `wtsc <file>` builds it,
//! and `error` is what that build would print where it fails; `hints`: the files whose hints are wanted, as `wtsc hints` gives them
//! (`every` as `--every`), of that same build where it is checked; `folder`, the working folder of the run.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::files::ModuleTable;
use crate::{compiler, features, files, hints, vfs};

/// What every build of a worker is made with, for its whole life: the table of modules and two flags of the arguments.
pub struct Build {
    pub modules: ModuleTable,
    pub export_all: bool,
    pub places: bool,
}

/// The files given, from the root. That each is there is said here: TypeScript would say it in more words.
pub fn sources(files: &[impl AsRef<Path>]) -> Result<Vec<PathBuf>, String> {
    let told = |path: &Path, e: std::io::Error| format!("{}: {e}", path.display());
    files.iter().map(AsRef::as_ref).map(|f| vfs::check(f).map_err(|e| told(f, e)).and_then(|()| vfs::absolute(f).map_err(|e| told(f, e)))).collect()
}

/// The answer to [asked].
pub fn answer(build: &Build, asked: &Value) -> Value {
    let paths = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect() };
    let unsaved = asked["unsaved"]
        .as_array()
        .into_iter()
        .flatten()
        .map(&paths)
        .filter(|pair| pair.len() == 2)
        .map(|pair| (files::normal(&vfs::absolute(Path::new(&pair[0])).unwrap_or_else(|_| pair[0].clone().into())), pair[1].clone().into()))
        .collect();
    features::forget_asked();
    let folder = asked["folder"].as_str().filter(|_| vfs::DISK).map(PathBuf::from);
    crate::setting::change(|s| {
        s.unsaved = unsaved;
        // not the working folder of the process, which others may be in
        s.folder = folder.or(s.folder.take());
    });
    let (hinted, every) = (paths(&asked["hints"]).iter().map(PathBuf::from).collect::<Vec<_>>(), asked["every"].as_bool().unwrap_or(false));
    if !asked["check"].as_bool().unwrap_or(false) {
        return json!({ "error": null, "hints": hints::of(&hinted, &build.modules, every) });
    }
    let mut found = Vec::new();
    let built = sources(&paths(&asked["file"].as_str().map(|f| json!([f])).unwrap_or_default())).and_then(|sources| {
        let wanted = !hinted.is_empty();
        let before = |compiler: &mut compiler::Compiler| {
            if wanted && !every {
                hints::keep(compiler, &hinted);
            } else if wanted {
                compiler.hints = Some(Default::default());
            }
        };
        compiler::compile_with(&sources, &build.modules, build.export_all, build.places, before, |compiler| {
            if wanted {
                found = hints::of_files(compiler, &hinted, every);
            }
        })
    });
    json!({ "error": built.err(), "hints": found })
}

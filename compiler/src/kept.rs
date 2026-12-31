//! A build through the cache (cache.rs): what it is made of beside the texts of its files, in words, for the key; and the build, where
//! the cache has none of that key. What the arguments of main.rs and [crate::Build] ask for goes through here alike.

use std::path::{Path, PathBuf};

use crate::compiler::Made;
use crate::files::{ModuleTable, normal};
use crate::source::Res;
use crate::{cache, compiler, features, setting};

/// How the module is written.
#[derive(Clone, Copy, Default)]
pub struct Way {
    pub export_all: bool,
    /// `-g`: each statement with its place in the source.
    pub places: bool,
    /// The table of what each code means is asked for: it names places, from the working folder.
    pub codes: bool,
}

/// The binaries of `--wasm`, each with the hash of its bytes.
fn binaries(base: &Path) -> Vec<String> {
    let all = &setting::now().wasm;
    all.iter()
        .map(|(module, path)| {
            let path = normal(&crate::vfs::absolute(path).unwrap_or_else(|_| path.clone()));
            format!("wasm {module} {} {}", cache::file_hash(&path).unwrap_or_default(), cache::relative(base, &path))
        })
        .collect()
}

/// The features and settings of the build.
pub fn said() -> Vec<String> {
    setting::of(|s| vec![format!("features {:?}", s.features), format!("defines {:?}", s.defines), format!("debug-checks {}", s.debug_checks)])
}

/// The table of names, the shared files and the binaries, each by its place from [base].
pub fn said_of_table(modules: &ModuleTable, base: &Path) -> Vec<String> {
    let place = |path: &Path| cache::relative(base, &normal(path));
    let mut said: Vec<String> = modules.0.iter().map(|(name, path)| format!("import {name} {}", place(path))).collect();
    said.push(format!("reporter {}", modules.1));
    said.extend(modules.2.iter().map(|path| format!("shared {}", place(path))));
    said.extend(binaries(base));
    said
}

/// The build of [sources] in the cache: by all that it is made of but the texts of its files. None: it is not kept.
fn key(sources: &[PathBuf], modules: &ModuleTable, way: Way) -> Option<cache::Build> {
    let base = normal(sources.first()?.parent()?);
    let mut all = said();
    all.extend(sources.iter().map(|f| format!("file {}", cache::relative(&base, &normal(f)))));
    all.push(format!("export-all {} places {} codes {}", way.export_all, way.places, way.codes));
    all.extend(said_of_table(modules, &base));
    // where the module names a file (-g, and what each code means), it names it from the working folder
    if way.places || way.codes {
        let here = normal(&setting::folder().ok()?);
        all.push(match here.strip_prefix(&base) {
            Ok(_) => format!("here {}", cache::relative(&base, &here)),
            Err(_) => format!("here {} from {}", here.display(), base.display()),
        });
    }
    cache::Build::new(&base, &all)
}

/// What [cache] has, or what [then] makes, which is kept there. The second: it was found.
pub fn found_or(cache: Option<cache::Build>, base: &Path, then: impl FnOnce() -> Res<Made>) -> Res<(Made, bool)> {
    let Some(cache) = cache else { return Ok((then()?, false)) };
    if let Some(made) = cache.find() {
        return Ok((made, true));
    }
    let before = binaries(base);
    cache.watch();
    let made = then().inspect_err(|_| drop(crate::files::recorded()))?;
    cache.keep(&made, binaries(base) == before);
    Ok((made, false))
}

/// The module of [sources], from the cache where it is kept there.
pub fn build(sources: &[PathBuf], modules: &ModuleTable, way: Way) -> Res<(Made, bool)> {
    let base = sources.first().and_then(|f| f.parent()).map(normal).unwrap_or_default();
    found_or(key(sources, modules, way), &base, || compiler::compile(sources, modules, way.export_all, way.places))
}

/// The feature flags of Binaryen, one a piece.
pub fn binaryen() -> Vec<String> {
    features::binaryen().split_whitespace().map(String::from).collect()
}

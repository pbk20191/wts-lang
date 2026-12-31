//! What a build is told beside its files: the features and settings it is built with, the folder that paths are from, the texts it is
//! given in place of the disk's, and what a tool that reads the sources for something else (`wtsc nulls`, `open` ..) wants of it.
//!
//! None of it is of the process. The one who asks for a build holds it in a value (lib.rs, [crate::Build]; the arguments of main.rs),
//! and it is the setting of the thread that builds for as long as it does. The threads that a build starts for its readings
//! (compiler.rs, check_unbuilt) are given the same one. So builds in several threads of one process know nothing of each other.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::features::Define;
use crate::fx::HashMap;

/// Files by their path, as [crate::files::normal] writes it.
pub type Given = HashMap<PathBuf, Arc<[u8]>>;

#[derive(Clone, Default)]
pub struct Setting {
    /// The features of Wasm that the module may use, sorted, and the settings of `--define` (features.rs).
    pub features: Vec<&'static str>,
    pub defines: Vec<(String, Define)>,
    /// `--debug-checks`: an index of a view whose count was said is looked at (views.rs).
    pub debug_checks: bool,
    /// `--wasm m=x.wasm`, each (foreign.rs).
    pub wasm: Vec<(String, PathBuf)>,
    /// Texts that an editor has and has not saved, and where each lies: `--unsaved <file> <where its text lies>` (files.rs).
    pub unsaved: Vec<(PathBuf, PathBuf)>,
    /// A build by modules: the module that is built; None: a build of one module, as always (units.rs).
    pub units: Option<Arc<crate::units::Units>>,
    /// The folder that a path is from where it is not from the root, and that places are shown from; None: the working folder.
    pub folder: Option<PathBuf>,
    /// The files given (vfs.rs): they stand before those of the disk.
    pub given: Arc<Given>,
    /// The disk is not read: what is not given is not there.
    pub no_disk: bool,
    /// How many threads a build may take; None: env WTSC_THREADS, or the cores.
    pub threads: Option<usize>,
    /// How much the cache may hold; None: env WTSC_CACHE_SIZE, or 1G (cache.rs).
    pub cache_size: Option<u64>,
    /// The build is one of a program that wtsc is a library of: no variable of the environment is looked at, and nothing is printed.
    pub embedded: bool,
    /// A build (not a tool that reads a source for something else): all that is wrong is told (compiler.rs).
    pub tell_all: bool,
    /// `wtsc vobject`: where `extends VObject` is missing is gathered, not refused (vobject.rs).
    pub collect_vobject: bool,
    /// `wtsc closures`: every function type is read as a closure, and which of them hold something is noted (closures.rs).
    pub collect_closures: bool,
    /// `wtsc nulls`: what may be null goes on where null is not taken, and each such place is noted (nulls.rs).
    pub collect_nulls: bool,
    /// `wtsc open`: the classes that are extended and the methods that are overridden, and do not say `@open`, are gathered (groups.rs).
    pub collect_open: bool,
    /// Where the tests have the compiler fail.
    #[cfg(test)]
    pub fault: Option<&'static str>,
    /// Where the builds that are kept lie (cache.rs), of a program that wtsc is a library of; None: none is kept.
    pub cache: Option<PathBuf>,
}

/// A fault of the compiler, where a test asks for it.
#[cfg(test)]
pub fn fault_at(place: &str) {
    if of(|s| s.fault == Some(place)) {
        panic!("a fault in the {place}");
    }
}

thread_local! {
    static NOW: RefCell<Arc<Setting>> = RefCell::new(Arc::new(Setting::default()));
}

/// The setting of this thread.
pub fn now() -> Arc<Setting> {
    NOW.with_borrow(Arc::clone)
}

/// [ask] of the setting of this thread.
pub fn of<T>(ask: impl FnOnce(&Setting) -> T) -> T {
    NOW.with_borrow(|now| ask(now))
}

/// The setting of this thread is another from now on.
pub fn change(how: impl FnOnce(&mut Setting)) {
    NOW.with_borrow_mut(|now| how(Arc::make_mut(now)));
}

/// [then], in this thread, with [setting]; after it, also where it panics, the thread has the one it had.
pub fn within<T>(setting: Arc<Setting>, then: impl FnOnce() -> T) -> T {
    struct Before(Arc<Setting>);
    impl Drop for Before {
        fn drop(&mut self) {
            NOW.set(std::mem::take(&mut self.0));
        }
    }
    let _before = Before(NOW.replace(setting));
    then()
}

/// [then] with the setting changed by [how], as [within].
pub fn with<T>(how: impl FnOnce(&mut Setting), then: impl FnOnce() -> T) -> T {
    let mut setting = (*now()).clone();
    how(&mut setting);
    within(Arc::new(setting), then)
}

/// A variable of the environment that says something; None in a program that wtsc is a library of.
pub fn environment(name: &str) -> Option<String> {
    if of(|s| s.embedded) { None } else { std::env::var(name).ok().filter(|v| !v.is_empty()) }
}

/// The folder that paths are from.
pub fn folder() -> std::io::Result<PathBuf> {
    match of(|s| s.folder.clone()) {
        Some(folder) => Ok(folder),
        None => std::env::current_dir(),
    }
}

/// [path] from the setting's folder, where it says one.
pub fn from_folder(path: &Path) -> PathBuf {
    of(|s| match &s.folder {
        Some(folder) => folder.join(path),
        None => path.to_path_buf(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_each_thread() {
        change(|s| s.threads = Some(3));
        assert_eq!(std::thread::spawn(|| of(|s| s.threads)).join().unwrap(), None);
        let inside = with(|s| s.debug_checks = true, || of(|s| (s.threads, s.debug_checks)));
        assert_eq!((inside, of(|s| s.debug_checks)), ((Some(3), true), false));
        let failed = std::panic::catch_unwind(|| with(|s| s.threads = Some(9), || panic!("a fault")));
        assert!(failed.is_err() && of(|s| s.threads) == Some(3), "as it was, after a fault too");
    }
}

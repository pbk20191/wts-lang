//! Where the compiler reads its files: the disk, or texts it was given. The language server of the browser (../../compiler-wasm) has
//! no disk: the editor gives it every file, and what a build looked for and did not find is noted, for the editor to give it and
//! build again. On a machine with a disk the texts given come first and the disk after (none are given there today).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Whether there is a disk to read: not in wasm32-unknown-unknown.
pub const DISK: bool = !cfg!(all(target_arch = "wasm32", target_os = "unknown"));

thread_local! {
    /// The files given, by their path as [crate::files::normal] writes it.
    static GIVEN: RefCell<HashMap<PathBuf, Rc<[u8]>>> = RefCell::new(HashMap::new());
    /// What was looked for and was not there, since [missing] was last asked.
    static MISSING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// [path] is [bytes] from now on.
pub fn give(path: &Path, bytes: &[u8]) {
    GIVEN.with(|g| g.borrow_mut().insert(crate::files::normal(path), bytes.into()));
}

/// [path] is not given any more (on a disk, the disk's file is read again).
pub fn take_back(path: &Path) {
    GIVEN.with(|g| g.borrow_mut().remove(&crate::files::normal(path)));
}

/// Whether [path] was given.
pub fn is_given(path: &Path) -> bool {
    GIVEN.with(|g| g.borrow().contains_key(&crate::files::normal(path)))
}

/// What was looked for and not found since the last time this was asked, each once.
pub fn missing() -> Vec<PathBuf> {
    let mut all = MISSING.with(|m| std::mem::take(&mut *m.borrow_mut()));
    all.dedup();
    all
}

fn given(path: &Path) -> Option<Rc<[u8]>> {
    GIVEN.with(|g| g.borrow().get(&crate::files::normal(path)).cloned())
}

fn not_there(path: &Path) -> std::io::Error {
    MISSING.with(|m| m.borrow_mut().push(crate::files::normal(path)));
    std::io::Error::new(std::io::ErrorKind::NotFound, "not given to the compiler")
}

/// The bytes of a file.
pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    match given(path) {
        Some(bytes) => Ok(bytes.to_vec()),
        None if DISK => std::fs::read(path),
        None => Err(not_there(path)),
    }
}

/// The text of a file.
pub fn read_to_string(path: &Path) -> std::io::Result<String> {
    match given(path) {
        Some(bytes) => String::from_utf8(bytes.to_vec()).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        None if DISK => std::fs::read_to_string(path),
        None => Err(not_there(path)),
    }
}

/// Whether a file is there.
pub fn exists(path: &Path) -> bool {
    given(path).is_some() || (DISK && std::fs::metadata(path).is_ok())
}

/// The path from the root: without a disk there is no working folder, and a path is from the root already, or is made so.
pub fn absolute(path: &Path) -> std::io::Result<PathBuf> {
    if DISK {
        return std::path::absolute(path);
    }
    Ok(if path.has_root() { path.to_path_buf() } else { Path::new("/").join(path) })
}

/// Whether a file is there, with what the disk says where it is not.
pub fn check(path: &Path) -> std::io::Result<()> {
    match given(path) {
        Some(_) => Ok(()),
        None if DISK => std::fs::metadata(path).map(|_| ()),
        None => Err(not_there(path)),
    }
}

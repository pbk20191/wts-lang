//! Where the compiler reads its files: the disk, or texts it was given. The language server of the browser (../../compiler-wasm) has
//! no disk: the editor gives it every file, and what a build looked for and did not find is noted, for the editor to give it and
//! build again. On a machine with a disk the texts given come first and the disk after (none are given there today).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::setting;

/// Whether there is a disk to read: not in wasm32-unknown-unknown.
pub const DISK: bool = !cfg!(all(target_arch = "wasm32", target_os = "unknown"));

/// Whether the files of this thread's build may be read from a disk.
pub fn disk() -> bool {
    DISK && !setting::of(|s| s.no_disk)
}

thread_local! {
    /// What was looked for and was not there, since [missing] was last asked.
    static MISSING: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// [path] is [bytes] from now on.
pub fn give(path: &Path, bytes: &[u8]) {
    setting::change(|s| drop(Arc::make_mut(&mut s.given).insert(key(path), bytes.into())));
}

/// [path] is not given any more (on a disk, the disk's file is read again).
pub fn take_back(path: &Path) {
    setting::change(|s| drop(Arc::make_mut(&mut s.given).remove(&key(path))));
}

/// Whether [path] was given.
pub fn is_given(path: &Path) -> bool {
    given(path).is_some()
}

/// What was looked for and not found since the last time this was asked, each once.
pub fn missing() -> Vec<PathBuf> {
    let mut all = MISSING.with(|m| std::mem::take(&mut *m.borrow_mut()));
    all.dedup();
    all
}

/// The name of a file among those given: its path from the root (on Windows with the drive), however it was said.
fn key(path: &Path) -> PathBuf {
    if path.is_absolute() || (path.has_root() && !cfg!(windows)) { crate::files::normal(path) } else { crate::files::normal(&absolute(path).unwrap_or_else(|_| path.into())) }
}

fn given(path: &Path) -> Option<Arc<[u8]>> {
    setting::of(|s| if s.given.is_empty() { None } else { s.given.get(&key(path)).cloned() })
}

fn not_there(path: &Path) -> std::io::Error {
    MISSING.with(|m| m.borrow_mut().push(key(path)));
    std::io::Error::new(std::io::ErrorKind::NotFound, "not given to the compiler")
}

/// The bytes of a file.
pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    match given(path) {
        Some(bytes) => Ok(bytes.to_vec()),
        None if disk() => std::fs::read(setting::from_folder(path)),
        None => Err(not_there(path)),
    }
}

/// The text of a file.
pub fn read_to_string(path: &Path) -> std::io::Result<String> {
    match given(path) {
        Some(bytes) => String::from_utf8(bytes.to_vec()).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        None if disk() => std::fs::read_to_string(setting::from_folder(path)),
        None => Err(not_there(path)),
    }
}

/// Whether a file is there.
pub fn exists(path: &Path) -> bool {
    given(path).is_some() || (disk() && std::fs::metadata(setting::from_folder(path)).is_ok())
}

/// The path from the root: without a disk there is no working folder, and a path is from the root already, or is made so.
pub fn absolute(path: &Path) -> std::io::Result<PathBuf> {
    if DISK {
        return std::path::absolute(setting::from_folder(path));
    }
    Ok(if path.has_root() { path.to_path_buf() } else { Path::new("/").join(path) })
}

/// Whether a file is there, with what the disk says where it is not.
pub fn check(path: &Path) -> std::io::Result<()> {
    match given(path) {
        Some(_) => Ok(()),
        None if disk() => std::fs::metadata(setting::from_folder(path)).map(|_| ()),
        None => Err(not_there(path)),
    }
}

//! The cache of builds: what `wtsc build` made, kept by what it was made of, so that the same build again is read back and not done
//! anew. The module is the same to the byte as the one that a build without the cache writes.
//!
//! A build is kept under two keys. The first is of what is known before a file is read: this compiler (build.rs), the arguments,
//! the files given, the table of modules, the binaries of `--wasm`, and the working folder where the output names files by it. Under
//! it lies the graph of the module that was built last with those arguments: each file it read, the hash of its text, and what it
//! imports. A file's meaning is its text and that of what it imports (docs/language.md, 1), so the files of the module are the
//! same as long as their texts are: the second key is the first and the hash of each of them, and under it lies the module. To
//! find a build again, the files of the graph are read and hashed, nothing is parsed; one that changed is a build anew.
//!
//! Where it is: `.wts-cache/` in the folder of the first file given; env WTSC_CACHE says another folder, or `off`. A path in a key is
//! one from that folder, so a folder that is moved with its cache finds it again. What is written is written aside and renamed into
//! place: several builds at once read whole entries or none. A build that fails is not kept, nor one of an editor's unsaved texts.
//! Past WTSC_CACHE_SIZE (1G unless it says other) the builds used longest ago go. `wtsc cache clean` takes it all away.
//! WTSC_CACHE_LOG=1: whether a build was found, and why not, on stderr.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::compiler::Made;
use crate::source::Res;

/// What changes when what is kept changes its form.
pub(crate) const FORM: &str = "v1";
const FOLDER: &str = ".wts-cache";

/// The hash of [bytes], SHA-256 (FIPS 180-4).
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut tail = bytes[bytes.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&(bytes.len() as u64 * 8).to_be_bytes());
    for block in bytes[..bytes.len() / 64 * 64].chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            (hh, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (one, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *one = one.wrapping_add(add);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_hex(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

/// The hash by which the cache knows a file's text (cache.rs): in the build of a module, a file of another module by its
/// [skeleton], so that what only changes a body there does not build this one again.
pub fn text_hash(path: &Path, text: &str) -> String {
    let theirs = crate::units::UNITS.lock().ok().and_then(|u| u.as_ref().map(|u| !u.own.contains(path))).unwrap_or(false);
    let bytes = if theirs { format!("skeleton\n{}", crate::units::skeleton(text)) } else { text.to_string() };
    hex(&sha256(bytes.as_bytes()))
}

/// The hash of a file's bytes; None where it cannot be read.
pub fn file_hash(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| hash_hex(&b))
}

/// [path] from the folder [base], `/` between the parts: `../std/list.wts`. The whole path where the two have nothing in common
/// (another drive).
pub fn relative(base: &Path, path: &Path) -> String {
    let common = base.components().zip(path.components()).take_while(|(a, b)| a == b).count();
    let way: PathBuf = if common == 0 { path.to_path_buf() } else { base.components().skip(common).map(|_| Component::ParentDir).chain(path.components().skip(common)).collect() };
    way.to_string_lossy().replace('\\', "/")
}

fn from_environment(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The folder of the cache for builds whose first file is in [base]; None: it is off.
pub fn folder(base: &Path) -> Option<PathBuf> {
    match from_environment("WTSC_CACHE").as_deref() {
        Some("off" | "0" | "false" | "no") => None,
        Some(other) => Some(std::path::absolute(other).unwrap_or_else(|_| other.into())),
        None => Some(base.join(FOLDER)),
    }
}

fn logs() -> bool {
    from_environment("WTSC_CACHE_LOG").is_some()
}

pub(crate) fn log(what: impl AsRef<str>) {
    if logs() {
        eprintln!("cache: {}", what.as_ref());
    }
}

/// How much the cache may hold: WTSC_CACHE_SIZE, bytes or with K, M, G after them.
pub(crate) fn most() -> u64 {
    let said = from_environment("WTSC_CACHE_SIZE").and_then(|text| {
        let text = text.trim().to_ascii_uppercase();
        let (number, times) = match text.chars().last()? {
            'K' => (&text[..text.len() - 1], 1u64 << 10),
            'M' => (&text[..text.len() - 1], 1 << 20),
            'G' => (&text[..text.len() - 1], 1 << 30),
            _ => (&text[..], 1),
        };
        number.trim().parse::<u64>().ok().map(|n| n.saturating_mul(times))
    });
    said.unwrap_or(1 << 30)
}

/// One build, by the first key.
pub struct Build {
    root: PathBuf,
    base: PathBuf,
    key: String,
}

/// The parts of the module and what is beside it, each a file of an entry.
const PARTS: [&str; 4] = ["module.wat", "codes.json", "names.txt", "meta.json"];

fn parts(made: &Made) -> [&str; 4] {
    [&made.wat, &made.codes, &made.names, &made.meta]
}

impl Build {
    /// [said]: all that the build is made of other than the texts of its files, one thing a line, with each path from [base].
    pub fn new(base: &Path, said: &[String]) -> Option<Build> {
        if !crate::files::UNSAVED.lock().map(|u| u.is_empty()).unwrap_or(false) || from_environment("WTSC_NULL_COUNTS").is_some() {
            return None;
        }
        let root = folder(base)?.join(FORM);
        let mut text = format!("wtsc {} {}\n", env!("CARGO_PKG_VERSION"), env!("WTSC_BUILD_HASH"));
        for line in said {
            text += line;
            text.push('\n');
        }
        Some(Build { root, base: base.to_path_buf(), key: hash_hex(text.as_bytes()) })
    }

    fn index(&self) -> PathBuf {
        self.root.join("index").join(&self.key)
    }

    fn entry(&self, second: &str) -> PathBuf {
        self.root.join("build").join(second)
    }

    /// The second key, of the first and the files with the hashes of their texts.
    fn second(&self, files: &[(String, String)]) -> String {
        let mut text = self.key.clone();
        for (path, hash) in files {
            text += &format!("\n{hash} {path}");
        }
        hash_hex(text.as_bytes())
    }

    /// What was made the last time that these files were built so, where the texts are the same.
    pub fn find(&self) -> Option<Made> {
        let Ok(index) = std::fs::read_to_string(self.index()) else {
            log("built anew: not built with these arguments before");
            return None;
        };
        let graph: serde_json::Value = serde_json::from_str(&index).ok()?;
        let listed = graph["files"].as_array()?;
        // the files as they are now: the same texts as the last build, or as one before it that is kept still
        let mut files = Vec::new();
        let mut changed = None;
        for one in listed {
            let path = one["path"].as_str()?;
            let file = crate::files::normal(&self.base.join(path));
            let Some(now) = std::fs::read_to_string(&file).ok().map(|text| text_hash(&file, &text)) else {
                log(format!("built anew: {path} is not there"));
                return None;
            };
            if changed.is_none() && Some(now.as_str()) != one["hash"].as_str() {
                changed = Some(path);
            }
            files.push((path.to_string(), now));
        }
        let entry = self.entry(&self.second(&files));
        if !entry.join(PARTS[0]).exists() {
            match changed {
                Some(path) => {
                    let by: Vec<_> = listed.iter().filter(|f| f["imports"].as_array().is_some_and(|i| i.iter().any(|i| i.as_str() == Some(path)))).filter_map(|f| f["path"].as_str()).collect();
                    let by = if by.is_empty() { String::new() } else { format!(", which {} imports", by.join(", ")) };
                    log(format!("built anew: {path} changed{by}"));
                }
                None => log("built anew: the build is not kept any more"),
            }
            return None;
        }
        let mut texts = Vec::new();
        for part in PARTS {
            match std::fs::read_to_string(entry.join(part)) {
                Ok(text) => texts.push(text),
                Err(_) => {
                    log("built anew: the build is not kept any more");
                    return None;
                }
            }
        }
        // when it was used last: the ones used longest ago go first
        let _ = std::fs::File::options().write(true).open(entry.join("used")).and_then(|f| f.set_modified(SystemTime::now()));
        log(format!("found {}", &entry.file_name()?.to_string_lossy()[..12]));
        let [wat, codes, names, meta] = <[String; 4]>::try_from(texts).ok()?;
        Some(Made { wat, codes, names, meta })
    }

    /// From here on, each file that is read is noted with its text.
    pub fn watch(&self) {
        crate::files::READ.lock().expect("one thread").clear();
        crate::files::RECORD.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Keeps what was made, by the files that the build read. [same]: what the build was made of other than the files is as it was
    /// when it began. Nothing that goes wrong here makes the build fail: it is only not kept.
    pub fn keep(&self, made: &Made, same: bool) {
        crate::files::RECORD.store(false, std::sync::atomic::Ordering::Relaxed);
        let read = std::mem::take(&mut *crate::files::READ.lock().expect("one thread"));
        let graph = std::mem::take(&mut *crate::files::GRAPH.lock().expect("one thread"));
        if !same {
            return log("not kept: a binary that it reads changed while it was built");
        }
        let mut texts: HashMap<PathBuf, String> = HashMap::new();
        let mut files = Vec::new();
        for (path, text) in read {
            match texts.get(&path) {
                Some(before) if *before != text => return log(format!("not kept: {} changed while it was built", path.display())),
                Some(_) => {}
                None => {
                    files.push((relative(&self.base, &path), text_hash(&path, &text)));
                    texts.insert(path, text);
                }
            }
        }
        let place = |path: &Path| relative(&self.base, path);
        let imports: HashMap<String, Vec<String>> = graph.iter().map(|(file, imports)| (place(file), imports.iter().map(|i| place(i)).collect())).collect();
        let listed: Vec<_> = files.iter().map(|(path, hash)| serde_json::json!({ "path": path, "hash": hash, "imports": imports.get(path).cloned().unwrap_or_default() })).collect();
        let second = self.second(&files);
        match self.write(&second, made, &serde_json::json!({ "files": listed }).to_string()) {
            Ok(()) => log(format!("kept {}", &second[..12])),
            Err(e) => log(format!("not kept: {e}")),
        }
        trim(&self.root, most(), &self.entry(&second));
    }

    fn write(&self, second: &str, made: &Made, index: &str) -> std::io::Result<()> {
        let aside = self.root.join("tmp").join(unique());
        std::fs::create_dir_all(&aside)?;
        let entry = self.entry(second);
        let done = (|| {
            if !entry.join(PARTS[0]).exists() {
                let mut size = 0;
                for (part, text) in PARTS.iter().zip(parts(made)) {
                    std::fs::write(aside.join(part), text)?;
                    size += text.len();
                }
                std::fs::write(aside.join("used"), size.to_string())?;
                std::fs::create_dir_all(entry.parent().expect("in build/"))?;
                // another build may have put the same there first: it is the same
                if std::fs::rename(&aside, &entry).is_err() && !entry.join(PARTS[0]).exists() {
                    return Err(std::io::Error::other("the entry could not be put in place"));
                }
            }
            let file = self.root.join("tmp").join(unique());
            std::fs::File::create(&file)?.write_all(index.as_bytes())?;
            std::fs::create_dir_all(self.root.join("index"))?;
            std::fs::rename(&file, self.index()).inspect_err(|_| {
                let _ = std::fs::remove_file(&file);
            })
        })();
        let _ = std::fs::remove_dir_all(&aside);
        done
    }
}

/// A name that no other process, nor this one, gives a file of tmp/.
pub(crate) fn unique() -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("{}-{now}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// The builds of [root], and the runs of wasm-opt (opt.rs), and how much each holds, the one used longest ago first.
fn builds(root: &Path) -> Vec<(PathBuf, SystemTime, u64)> {
    let mut all: Vec<_> = ["build", "opt"]
        .iter()
        .flat_map(|part| std::fs::read_dir(root.join(part)).into_iter().flatten().flatten())
        .map(|e| {
            let used = e.path().join("used");
            let when = std::fs::metadata(&used).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            let size = std::fs::read_to_string(&used).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            (e.path(), when, size)
        })
        .collect();
    all.sort_by_key(|(path, when, _)| (*when, path.clone()));
    all
}

/// Takes away the builds used longest ago, but [newest], until what is left holds no more than [most]; and what writers that
/// stopped left in tmp/.
pub(crate) fn trim(root: &Path, most: u64, newest: &Path) {
    let all = builds(root);
    let mut held: u64 = all.iter().map(|b| b.2).sum();
    for (path, _, size) in all {
        if held <= most {
            break;
        }
        if path == newest {
            continue;
        }
        if std::fs::remove_dir_all(&path).is_ok() {
            held -= size;
            log(format!("took away {}, used longest ago", path.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    for e in std::fs::read_dir(root.join("tmp")).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < hour_ago) {
            let _ = std::fs::remove_dir_all(e.path()).or_else(|_| std::fs::remove_file(e.path()));
        }
    }
}

/// `wtsc cache clean [folder]`: the cache of the builds whose first file is in [folder] (the working folder), or that of
/// WTSC_CACHE, taken away.
pub fn clean(folder_given: Option<&str>) -> Res<String> {
    let base = std::path::absolute(folder_given.unwrap_or(".")).map_err(|e| e.to_string())?;
    let Some(root) = folder(&base) else { return Ok("the cache is off (WTSC_CACHE=off): nothing to take away".into()) };
    // a folder of its own is taken away; one that WTSC_CACHE says may hold other things: only what is ours
    let gone = if root.file_name().is_some_and(|n| n == FOLDER) { root.clone() } else { root.join(FORM) };
    if !gone.exists() {
        return Ok(format!("{}: no cache", gone.display()));
    }
    let all = builds(&root.join(FORM));
    let size: u64 = all.iter().map(|b| b.2).sum();
    let runs = all.iter().filter(|b| b.0.parent().is_some_and(|p| p.ends_with("opt"))).count();
    std::fs::remove_dir_all(&gone).map_err(|e| format!("{}: {e}", gone.display()))?;
    Ok(format!("{}: taken away, {} builds, {runs} runs of wasm-opt, {} bytes", gone.display(), all.len() - runs, size))
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha256_of_known_texts() {
        assert_eq!(super::hex(&super::sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(super::hex(&super::sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(super::hex(&super::sha256(long)), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        let million = vec![b'a'; 1_000_000];
        assert_eq!(super::hex(&super::sha256(&million)), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
}

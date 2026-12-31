//! What this build of wtsc is, for the keys of its cache of builds (src/cache.rs): a hash of its sources, of the crates it is made of
//! and of how it is built. A compiler that differs in any of these finds none of what another one kept. And the folder std of the
//! language (../lang/std), as texts, for a program that has the library and no folder (src/standard.rs).

use std::hash::{Hash, Hasher};
use std::path::Path;

fn add(hasher: &mut std::hash::DefaultHasher, path: &Path) {
    let mut all: Vec<_> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    for one in all {
        if one.is_dir() {
            add(hasher, &one);
        } else if let Ok(bytes) = std::fs::read(&one) {
            one.strip_prefix(".").unwrap_or(&one).to_string_lossy().replace('\\', "/").hash(hasher);
            bytes.hash(hasher);
        }
    }
}

fn standard() {
    let folder = Path::new("../lang/std");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut all: Vec<_> = std::fs::read_dir(folder).expect("../lang/std").flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    all.sort();
    let mut out = String::from("pub const FILES: &[(&str, &str)] = &[\n");
    for path in all {
        let name = path.file_name().expect("a file").to_string_lossy();
        out += &format!("    ({name:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../lang/std/{name}\"))),\n");
    }
    out += "];\n";
    std::fs::write(Path::new(&std::env::var("OUT_DIR").expect("cargo says it")).join("standard.rs"), out).expect("OUT_DIR");
}

fn main() {
    standard();
    let mut hasher = std::hash::DefaultHasher::new();
    add(&mut hasher, Path::new("src"));
    for file in ["Cargo.toml", "Cargo.lock", "build.rs"] {
        println!("cargo:rerun-if-changed={file}");
        std::fs::read(file).unwrap_or_default().hash(&mut hasher);
    }
    println!("cargo:rerun-if-changed=src");
    for name in ["PROFILE", "OPT_LEVEL", "DEBUG", "TARGET", "CARGO_CFG_PANIC"] {
        std::env::var(name).unwrap_or_default().hash(&mut hasher);
    }
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = std::process::Command::new(rustc).arg("-vV").output().map(|o| o.stdout).unwrap_or_default();
    version.hash(&mut hasher);
    println!("cargo:rustc-env=WTSC_BUILD_HASH={:016x}", hasher.finish());
}

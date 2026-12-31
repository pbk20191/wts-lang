//! The compiler of WebAssembly TypeScript (.wts; ../docs/language.md) as a library: what `wtsc` (main.rs) is made of, and what the
//! language server of the browser (../../compiler-wasm) builds to WebAssembly. Where the files are read is vfs.rs; the build that the
//! language server asks for is worker.rs, and the server itself, without the way its messages come and go, is lsp_core.rs.
//!
//! oxc parses the source. The compiler checks it alone: null flow, members, definite assignment and the rest that TypeScript would say
//! (sound.rs, nulls.rs, fields.rs, access.rs), also of what the build does not translate (compiler.rs, check_unbuilt).

/// Texts joined, in one allocation of the length of all of them: what `format!` does for pieces that are texts already, without
/// growing the string as it goes (translation joins many such pieces).
macro_rules! cat {
    ($($piece:expr),+ $(,)?) => {
        $crate::joined(&[$(::core::convert::AsRef::<str>::as_ref(&$piece)),+])
    };
}

/// [cat]: the pieces in one string, made once at its length.
pub fn joined(pieces: &[&str]) -> String {
    let mut text = String::with_capacity(pieces.iter().map(|p| p.len()).sum());
    for piece in pieces {
        text.push_str(piece);
    }
    text
}

pub mod absent;
pub mod access;
pub mod alias;
pub mod ambient;
pub mod bind;
pub mod builtins;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod by_modules;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod cache;
pub mod callee;
pub mod calls;
pub mod closures;
pub mod compiler;
pub mod constants;
pub mod construct;
pub mod declarations;
pub mod decorators;
pub mod emit;
pub mod enums;
pub mod expressions;
pub mod failure;
pub mod features;
pub mod fields;
pub mod files;
pub mod foreign;
pub mod fx;
pub mod generics;
pub mod groups;
pub mod hints;
pub mod infer;
pub mod interfaces;
pub mod intrinsics;
pub mod iteration;
pub mod jspi;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod kept;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod link;
pub mod locals;
pub mod lsp_core;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod lsp;
pub mod maybe;
pub mod meta;
pub mod module;
pub mod named;
pub mod narrow;
pub mod nulls;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod opt;
pub mod outside;
pub mod places;
pub mod segments;
pub mod setting;
pub mod shared;
pub mod simd;
pub mod slice;
pub mod sound;
pub mod source;
pub mod statements;
pub mod strings;
pub mod syntax;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub mod temporary;
pub mod top;
pub mod tuning;
pub mod types;
pub mod units;
pub mod untaken;
pub mod variables;
pub mod vectorize;
pub mod vfs;
pub mod views;
pub mod vobject;
pub mod worker;

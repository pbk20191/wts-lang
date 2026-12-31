//! The compiler of WebAssembly TypeScript (.wts; ../docs/language.md) as a library.
//!
//! What a program asks of it stands here (../docs/library.md): a [Build], which makes a [Module] or says all that is wrong, and a
//! [LanguageServer]; and what goes with them: modules by folders ([Build::run_by_modules]), the tools of [Binaryen], kernels in Rust
//! ([link_rust]), declarations of other modules ([declarations_of]). State is in these values alone: builds and servers in several
//! threads of one process know nothing of each other.
//!
//! The modules below that are not shown in the documentation are what `wtsc` (main.rs) and the compiler of the browser
//! (../../compiler-wasm) are made of. They are no part of the library's interface: any version may change them.
//!
//! oxc parses the source. The compiler checks it alone: null flow, members, definite assignment and the rest that TypeScript would say
//! (sound.rs, nulls.rs, fields.rs, access.rs), also of what the build does not translate (compiler.rs, check_unbuilt). Where the files
//! are read is vfs.rs; what a build is told, setting.rs; the build that the language server asks for, worker.rs; and the server itself,
//! without the way its messages come and go, lsp_core.rs.

pub use api::*;
pub use features::Define;
pub use language_server::LanguageServer;

/// Texts joined, in one allocation of the length of all of them: what `format!` does for pieces that are texts already, without
/// growing the string as it goes (translation joins many such pieces).
macro_rules! cat {
    ($($piece:expr),+ $(,)?) => {
        $crate::joined(&[$(::core::convert::AsRef::<str>::as_ref(&$piece)),+])
    };
}

/// `cat!`: the pieces in one string, made once at its length.
#[doc(hidden)]
pub fn joined(pieces: &[&str]) -> String {
    let mut text = String::with_capacity(pieces.iter().map(|p| p.len()).sum());
    for piece in pieces {
        text.push_str(piece);
    }
    text
}

#[doc(hidden)]
pub mod absent;
#[doc(hidden)]
pub mod access;
#[doc(hidden)]
pub mod alias;
#[doc(hidden)]
pub mod ambient;
mod api;
#[doc(hidden)]
pub mod bind;
#[doc(hidden)]
pub mod builtins;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod by_modules;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod cache;
#[doc(hidden)]
pub mod callee;
#[doc(hidden)]
pub mod calls;
#[doc(hidden)]
pub mod closures;
#[doc(hidden)]
pub mod compiler;
#[doc(hidden)]
pub mod constants;
#[doc(hidden)]
pub mod construct;
#[doc(hidden)]
pub mod declarations;
#[doc(hidden)]
pub mod decorators;
#[doc(hidden)]
pub mod emit;
#[doc(hidden)]
pub mod enums;
#[doc(hidden)]
pub mod expressions;
#[doc(hidden)]
pub mod failure;
#[doc(hidden)]
pub mod features;
#[doc(hidden)]
pub mod fields;
#[doc(hidden)]
pub mod files;
#[doc(hidden)]
pub mod foreign;
#[doc(hidden)]
pub mod fx;
#[doc(hidden)]
pub mod generics;
#[doc(hidden)]
pub mod groups;
#[doc(hidden)]
pub mod hints;
#[doc(hidden)]
pub mod infer;
#[doc(hidden)]
pub mod interfaces;
#[doc(hidden)]
pub mod intrinsics;
#[doc(hidden)]
pub mod iteration;
#[doc(hidden)]
pub mod jspi;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod kept;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod link;
mod language_server;
#[doc(hidden)]
pub mod locals;
#[doc(hidden)]
pub mod lsp_core;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod lsp;
#[doc(hidden)]
pub mod maybe;
#[doc(hidden)]
pub mod meta;
#[doc(hidden)]
pub mod module;
#[doc(hidden)]
pub mod named;
#[doc(hidden)]
pub mod narrow;
#[doc(hidden)]
pub mod nulls;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod opt;
#[doc(hidden)]
pub mod outside;
#[doc(hidden)]
pub mod places;
#[doc(hidden)]
pub mod segments;
#[doc(hidden)]
pub mod setting;
#[doc(hidden)]
pub mod shared;
#[doc(hidden)]
pub mod simd;
#[doc(hidden)]
pub mod slice;
#[doc(hidden)]
pub mod sound;
#[doc(hidden)]
pub mod source;
mod standard;
#[doc(hidden)]
pub mod statements;
#[doc(hidden)]
pub mod strings;
#[doc(hidden)]
pub mod syntax;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[doc(hidden)]
pub mod temporary;
#[doc(hidden)]
pub mod top;
#[doc(hidden)]
pub mod tuning;
#[doc(hidden)]
pub mod types;
#[doc(hidden)]
pub mod units;
#[doc(hidden)]
pub mod untaken;
#[doc(hidden)]
pub mod variables;
#[doc(hidden)]
pub mod vectorize;
#[doc(hidden)]
pub mod vfs;
#[doc(hidden)]
pub mod views;
#[doc(hidden)]
pub mod vobject;
#[doc(hidden)]
pub mod worker;

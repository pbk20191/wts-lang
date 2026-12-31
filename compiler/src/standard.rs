//! The folder std of the language (../../lang/std) as texts, for a program that has the compiler as a library and no folder beside it:
//! `from 'std/list'` is read from them, at [FOLDER]. `wtsc` itself reads the folder (main.rs).

include!(concat!(env!("OUT_DIR"), "/standard.rs"));

/// Where they are, as files given (vfs.rs).
pub const FOLDER: &str = "/std";

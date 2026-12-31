// The folder std of the language (../lang/std), in the module: `from 'std/list'` is read from it at /std/.
fn main() {
    let folder = std::path::Path::new("../lang/std");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut all: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    all.sort();
    let mut out = String::from("pub const STD: &[(&str, &str)] = &[\n");
    for path in all {
        let name = path.file_name().unwrap().to_string_lossy();
        out += &format!("    ({name:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../lang/std/{name}\"))),\n");
    }
    out += "];\n";
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("std.rs"), out).unwrap();
}

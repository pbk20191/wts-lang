// files.rs of the compiler, with the read of the disk turned to a read of the map (src/lib.rs: vfs).
fn main() {
    let from = "../compiler/src/files.rs";
    println!("cargo:rerun-if-changed={from}");
    let text = std::fs::read_to_string(from).unwrap();
    let reads = text.matches("std::fs::read_to_string(").count();
    assert_eq!(reads, 1, "files.rs changed: look at the reads again");
    let body: String = text.lines().filter(|l| !l.starts_with("//!")).map(|l| format!("{l}\n")).collect();
    let body = body.replace("std::fs::read_to_string(", "crate::vfs::read_to_string(");
    // std::path::absolute is "not supported on this platform" for wasm32-unknown-unknown
    assert_eq!(body.matches("std::path::absolute(").count(), 1);
    let body = body.replace("std::path::absolute(", "crate::vfs::absolute(");
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("files.rs"), body).unwrap();
}

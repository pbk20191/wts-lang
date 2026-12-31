//! wtsc as a library, used as another crate uses it: several builds and language servers at once in one process, each held against the
//! same one alone; and the library against the command line.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Barrier;

use serde_json::{Value, json};
use wtsc::{Build, Failure, LanguageServer, Module};

const FEATURES: &str = "exceptions,jsStringImports,multiMemory";

/// [path] as it is on the disk: without links (the temporary folder of macOS is one), and as Windows writes it by itself.
fn whole(path: &Path) -> PathBuf {
    let path = path.canonicalize().unwrap();
    match path.to_string_lossy().strip_prefix("\\\\?\\") {
        Some(plain) => plain.into(),
        None => path,
    }
}

fn repository(path: &str) -> PathBuf {
    whole(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path))
}

/// A folder that is gone after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("wtsc-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(whole(&path))
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shown(made: Result<Module, Failure>) -> String {
    match made {
        Ok(m) => format!("{}\n--\n{}\n--\n{}\n--\n{}", m.wat, m.codes, m.names, m.meta),
        Err(e) => format!("refused: {e}\n{:?}\n{:?}", e.diagnostics, e.missing),
    }
}

/// What asks for features and settings, and has a generic: a build of it starts readings in threads of their own.
const ASKS: &str = "\
import { List } from 'std/list';
import { word } from './word';
export class Pair<T> { a: T; b: T; constructor(a: T, b: T) { this.a = a; this.b = b; } }
export function which(): i32 {
  const p = new Pair<i32>(1, $wts.define.N);
  let n: i32 = p.a + p.b + word();
  if ($wts.feature.threads) { n += 100; }
  if ($wts.feature.memory64) { n += 200; }
  if ($wts.define.LOUD) { n += 400; }
  const l = new List<i32>(); l.push(n); return l[0];
}
";

/// Builds that differ in all that a build is told: features, defines, files, the texts given, the folder, places.
fn builds(folder: &Folder) -> Vec<(String, Build)> {
    let mut all = Vec::new();
    for (i, features) in ["", "threads", "memory64", "threads,memory64"].into_iter().enumerate() {
        for loud in [false, true] {
            let n = i as i32 * 10 + i32::from(loud);
            let build = Build::new(["/p/main.wts"]).disk(false).text("/p/main.wts", ASKS).text("/p/word.wts", &format!("export function word(): i32 {{ return {n}; }}"));
            all.push((format!("asks {features:?} {loud}"), build.features(features).unwrap().define("N", n).unwrap().define("LOUD", loud).unwrap().places(loud)));
        }
    }
    // the same names with other texts, wrong in each its own way
    for n in 0..4 {
        let text = format!("export function f(): i32 {{ return \"{n}\"; }}\n{}export function g(): i32 {{ return true + {n}; }}\n", "\n".repeat(n));
        all.push((format!("wrong {n}"), Build::new(["/p/main.wts"]).disk(false).text("/p/main.wts", &text)));
        all.push((format!("not there {n}"), Build::new(["/p/main.wts"]).disk(false).text("/p/main.wts", &format!("import {{ a }} from './no{n}';"))));
    }
    // from the disk, one of them with a text above it, each from a folder of its own
    let on_disk = folder.file("a/main.wts", "import { twice } from './lib';\nexport function run(x: i32): i32 { return twice(x); }\n");
    folder.file("a/lib.wts", "export function twice(x: i32): i32 { assert(x > 0, \"small\"); return x * 2; }\n");
    let build = Build::new(["a/main.wts"]).folder(&folder.0).places(true);
    all.push(("disk".into(), build.clone()));
    all.push(("unsaved".into(), build.text("a/lib.wts", "export function twice(x: i32): i32 { assert(x > 1, \"small\"); return x + x; }\n")));
    all.push(("disk, from its folder".into(), Build::new([on_disk]).folder(folder.0.join("a")).places(true).debug_checks(true)));
    for name in ["ui", "generics"] {
        let file = repository(&format!("test/fixtures/{name}.wts"));
        all.push((name.into(), Build::new([&file]).features(FEATURES).unwrap()));
        all.push((format!("{name}, all exported"), Build::new([&file]).features(FEATURES).unwrap().export_all(true).threads(2)));
    }
    all
}

#[test]
fn builds_at_once_are_those_alone() {
    let folder = Folder::new("builds");
    let here = std::env::current_dir().unwrap();
    let all = builds(&folder);
    let alone: Vec<String> = all.iter().map(|(_, b)| shown(b.run())).collect();
    // that they differ at all, and are what they should be
    let distinct: std::collections::HashSet<&String> = alone.iter().collect();
    let names = |t: &String| all.iter().zip(&alone).filter(|(_, a)| *a == t).map(|(b, _)| b.0.as_str()).collect::<Vec<_>>().join(" = ");
    let same: Vec<_> = distinct.iter().map(|t| (names(t), *t)).filter(|(n, _)| n.contains(" = ")).collect();
    assert!(same.is_empty(), "{same:?}");
    let of = |name: &str| &alone[all.iter().position(|(n, _)| n == name).unwrap()];
    assert!(of("asks \"threads\" true").contains("(i32.const 100)") && !of("asks \"\" true").contains("(i32.const 100)"));
    assert!(of("unsaved").contains("i32.const 1") && of("wrong 2").contains("main.wts:4:"), "{}", of("wrong 2"));
    let start = Barrier::new(all.len());
    std::thread::scope(|scope| {
        for (i, (name, build)) in all.iter().enumerate() {
            let (start, alone) = (&start, &alone);
            scope.spawn(move || {
                start.wait();
                for round in 0..6 {
                    assert!(shown(build.run()) == alone[i], "{name}, round {round}: not as alone");
                }
            });
        }
    });
    assert_eq!(std::env::current_dir().unwrap(), here, "the working folder of the process is as it was");
}

fn uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    format!("file://{}{text}", if text.starts_with('/') { "" } else { "/" })
}

fn note(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

fn request(id: u32, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// What an editor says that opens [main], types [texts] in [lib] one after the other, and asks what `twice` is after each.
fn session(server: &mut LanguageServer, main: &Path, lib: &Path, texts: &[String], arguments: &[&str]) -> Vec<Value> {
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let mut out = server.message(&request(1, "initialize", json!({ "initializationOptions": { "arguments": arguments } })));
    out.extend(server.message(&note("initialized", json!({}))));
    for file in [main, lib] {
        out.extend(server.message(&note("textDocument/didOpen", json!({ "textDocument": { "uri": uri(file), "text": read(file) } }))));
    }
    for (i, text) in texts.iter().enumerate() {
        out.extend(server.message(&note("textDocument/didChange", json!({ "textDocument": { "uri": uri(lib) }, "contentChanges": [{ "text": text }] }))));
        assert!(server.waiting());
        out.extend(server.tick());
        let at = json!({ "textDocument": { "uri": uri(main) }, "position": { "line": 1, "character": 43 } });
        out.extend(server.message(&request(10 + i as u32, "textDocument/hover", at.clone())));
        out.extend(server.message(&request(100 + i as u32, "textDocument/definition", at)));
        out.push(json!(shown(server.build([main]).run())));
    }
    out
}

#[test]
fn servers_at_once_know_their_own_texts() {
    let folder = Folder::new("servers");
    let main = folder.file("main.wts", "import { twice } from './lib';\nexport function run(x: i32): i32 { return twice(x); }\n");
    let lib = folder.file("lib.wts", "export function twice(x: i32): i32 { return x * 2; }\n");
    // each types something else into the same file: one says another comment, one takes the function away, one gives it another type
    let typed = |n: usize| -> Vec<String> {
        (0..4)
            .map(|round| match (n + round) % 4 {
                0 => format!("/** Of server {n}, {round}. */\nexport function twice(x: i32): i32 {{ return x * {n}; }}\n"),
                1 => format!("export function thrice{n}(x: i32): i32 {{ return x * 3; }}\n"),
                2 => format!("export function twice(x: f64): f64 {{ return x * {n}.5; }}\n"),
                _ => format!("{}export function twice(x: i32): i32 {{ return $wts.feature.threads ? {n} : x + ; }}\n", "\n".repeat(n)),
            })
            .collect()
    };
    let arguments = |n: usize| if n % 2 == 0 { vec!["--features=threads", "-g"] } else { vec![] };
    let run = |n: usize| session(&mut LanguageServer::new(Build::default()), &main, &lib, &typed(n), &arguments(n));
    let alone: Vec<_> = (0..8).map(run).collect();
    for (n, said) in alone.iter().enumerate() {
        let text = Value::Array(said.clone()).to_string();
        assert!(text.contains(&format!("Of server {n},")), "its own text in what a hover shows: {text}");
        assert!(text.contains(&format!("thrice{n}")) || text.contains("has no twice") || text.contains("twice"), "{text}");
    }
    let start = Barrier::new(alone.len() + 1);
    std::thread::scope(|scope| {
        for (n, alone) in alone.iter().enumerate() {
            let (start, run) = (&start, &run);
            scope.spawn(move || {
                start.wait();
                for round in 0..3 {
                    assert!(run(n) == *alone, "server {n}, round {round}: not as alone");
                }
            });
        }
        // and builds of what is saved, meanwhile
        start.wait();
        let saved = shown(Build::new([&main]).run());
        assert!(saved.contains("i32.const 2"));
        for _ in 0..20 {
            assert!(shown(Build::new([&main]).run()) == saved);
        }
    });
}

#[test]
fn a_server_over_streams() {
    use std::io::{BufRead, BufReader, Read, Write};
    let folder = Folder::new("streams");
    let file = folder.file("a.wts", "export function f(): i32 { return 1; }\n");
    let (from_editor, mut to_server) = std::io::pipe().unwrap();
    let (from_server, to_editor) = std::io::pipe().unwrap();
    let served = std::thread::spawn(move || LanguageServer::new(Build::default()).serve(BufReader::new(from_editor), to_editor));
    let mut said = BufReader::new(from_server);
    let mut next = || {
        let mut line = String::new();
        said.read_line(&mut line).unwrap();
        let length: usize = line.trim().strip_prefix("Content-Length: ").unwrap().parse().unwrap();
        said.read_line(&mut line).unwrap();
        let mut body = vec![0; length];
        said.read_exact(&mut body).unwrap();
        serde_json::from_slice::<Value>(&body).unwrap()
    };
    let mut send = |one: Value| {
        let text = one.to_string();
        write!(to_server, "Content-Length: {}\r\n\r\n{text}", text.len()).unwrap();
    };
    send(request(1, "initialize", json!({})));
    assert!(next()["result"]["capabilities"]["hoverProvider"].as_bool().unwrap());
    send(note("textDocument/didOpen", json!({ "textDocument": { "uri": uri(&file), "text": "" } })));
    assert_eq!(next()["params"]["diagnostics"], json!([]));
    // nothing is said after this one: what is wrong with it comes by itself
    send(note("textDocument/didChange", json!({ "textDocument": { "uri": uri(&file) }, "contentChanges": [{ "text": "export function f(): i32 { return true; }" }] })));
    assert_eq!(next()["params"]["diagnostics"].as_array().unwrap().len(), 1);
    send(request(2, "shutdown", Value::Null));
    assert_eq!(next()["result"], Value::Null);
    send(note("exit", Value::Null));
    served.join().unwrap().unwrap();
}

fn wtsc(folder: &Path, arguments: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wtsc"));
    command.current_dir(folder).args(arguments).env("WTSC_FEATURES", FEATURES).env("WTSC_STD", repository("lang/std")).env_remove("WTSC_CACHE");
    command.output().unwrap()
}

#[test]
fn as_the_command_line() {
    let folder = Folder::new("line");
    for name in ["ui", "generics"] {
        let file = folder.file(&format!("{name}.wts"), &std::fs::read_to_string(repository(&format!("test/fixtures/{name}.wts"))).unwrap());
        let build = Build::new([&file]).folder(&folder.0).std(repository("lang/std")).features(FEATURES).unwrap().places(true);
        let made = build.run().unwrap();
        let out = wtsc(&folder.0, &["build", &format!("{name}.wts"), "-g", "--codes", "codes", "--names", "names", "--meta", "meta"]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let read = |f: &str| std::fs::read_to_string(folder.0.join(f)).unwrap();
        assert!(String::from_utf8(out.stdout).unwrap() == made.wat);
        assert_eq!((read("codes"), read("names"), read("meta")), (made.codes, made.names, made.meta));
        // one cache for both: what the line kept is found here
        let again = build.cache(folder.0.join(".wts-cache")).run().unwrap();
        assert!(again.cached && again.wat == made.wat);
    }
    let wrong = folder.file("wrong.wts", "export function f(): i32 { return true; }\nexport function g(): i32 { return x; }\n");
    let refused = Build::new([&wrong]).run().unwrap_err();
    assert_eq!(String::from_utf8(wtsc(&folder.0, &["build", "wrong.wts"]).stderr).unwrap().trim_end(), refused.text);
    let places: Vec<_> = refused.diagnostics.iter().map(|d| d.place.as_ref().map(|p| (p.line, p.file == wrong)).unwrap()).collect();
    assert_eq!(places, [(1, true), (2, true)]);
    assert!(!refused.fault);
}

#[test]
fn without_a_disk_it_says_what_is_missing() {
    let mut build = Build::new(["/app/main.wts"]).disk(false).text("/app/main.wts", "import { a } from './a';\nimport { List } from 'std/list';\nexport function f(l: List<i32>): i32 { return a() + l.length; }");
    let refused = build.run().unwrap_err();
    assert_eq!(refused.missing.len(), 1, "{refused:?}");
    assert!(refused.missing[0].ends_with("app/a.wts"));
    build = build.text(&refused.missing[0], "export function a(): i32 { return 1; }");
    assert!(build.run().unwrap().wat.contains("(export \"f\")"));
    // paths from the folder that is said, which is nowhere
    let build_there = |text: &str| Build::new(["src/main.wts"]).folder("/nowhere").disk(false).text("src/main.wts", text);
    assert!(build_there("export function f(): i32 { return 7; }").run().unwrap().wat.contains("i32.const 7"));
    assert!(build_there("import { a } from './a';").run().unwrap_err().missing[0].ends_with("nowhere/src/a.wts"));
    // the cache is for these too: by their texts
    let folder = Folder::new("given");
    let kept = build.cache(&folder.0);
    assert!(!kept.run().unwrap().cached && kept.run().unwrap().cached);
    assert!(!kept.clone().text("/app/a.wts", "export function a(): i32 { return 2; }").run().unwrap().cached);
    wtsc::clean_cache(&folder.0).unwrap();
    assert!(!kept.run().unwrap().cached);
}

#[test]
fn what_cannot_be_said_is_refused() {
    assert!(Build::default().features("threds").is_err());
    assert!(Build::default().define("a-b", 1).is_err());
    assert!(Build::default().arguments(&["-o".into()]).is_err());
    let text = |b: Build| b.run().unwrap_err().text;
    assert_eq!(text(Build::default()), "no file is given");
    assert!(text(Build::new(["/a.wts"]).disk(false)).contains("not given"));
    assert!(text(Build::new(["/a.wts"]).features("exceptions,exceptionsLegacy").unwrap()).contains("two forms of one thing"));
    let flags = Build::default().features("memory64").unwrap().binaryen_flags();
    assert!(flags.contains(&"--enable-memory64".into()) && !Build::default().binaryen_flags().contains(&"--enable-memory64".into()));
}

/// The process that [the_environment_says_nothing] starts.
#[test]
#[ignore = "of the_environment_says_nothing"]
fn in_an_environment() {
    let made = Build::new(["/a.wts"]).disk(false).text("/a.wts", "export function f(): i32 { if ($wts.feature.threads) { return 1; } return 2; }").run().unwrap();
    assert!(!made.wat.contains("i32.const 1") && !made.cached);
}

#[test]
fn the_environment_says_nothing() {
    let folder = Folder::new("environment");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--ignored", "--exact", "in_an_environment"]).current_dir(&folder.0);
    let done = command.env("WTSC_FEATURES", "threads").env("WTSC_CACHE", folder.0.join("kept")).env("WTSC_CACHE_LOG", "1").output().unwrap();
    let said = String::from_utf8_lossy(&done.stdout).to_string() + &String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success() && said.contains("1 passed") && !said.contains("cache:"), "{said}");
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 0, "nothing is written");
}

/// Binaryen, where env WASM_MERGE says where it is, as for the tests of the command line.
fn binaryen() -> Option<wtsc::Binaryen> {
    let merge = std::env::var_os("WASM_MERGE")?;
    Some(wtsc::Binaryen::in_folder(Path::new(&merge).parent()?))
}

#[test]
fn modules_at_once() {
    let Some(tools) = binaryen() else { return eprintln!("not run: env WASM_MERGE says no Binaryen") };
    let folder = Folder::new("modules");
    let main = folder.file("main.wts", "import { word } from './b/word';\nexport function run(): i32 { return word() + 1; }\n");
    let word = folder.file("b/word.wts", "export function word(): i32 { return 0; }\n");
    let build = |n: usize| Build::new([&main]).cache(folder.0.join("kept")).text(&word, &format!("export function word(): i32 {{ return {}; }}\n", 1000 + n));
    let run = |n: usize| {
        let made = build(n).run_by_modules((n % 2 == 1).then_some(wtsc::Preset::Dev), &tools).unwrap();
        let names: Vec<_> = made.modules.iter().map(|m| m.0.as_str()).collect();
        assert_eq!(names, ["wts:rt", "wts:b", "wts:."]);
        (made.modules.clone(), made.joined((n == 0).then_some(wtsc::Preset::Release), &tools).unwrap())
    };
    let alone: Vec<_> = (0..4).map(run).collect();
    assert_ne!(alone[0].1, alone[2].1);
    wtsc::clean_cache(&folder.0.join("kept")).unwrap();
    std::thread::scope(|scope| {
        for (n, alone) in alone.iter().enumerate() {
            let run = &run;
            scope.spawn(move || assert!(run(n) == *alone, "{n}: not as alone"));
        }
    });
    let failed = tools.opt(&["no.wat".into(), "-o".into(), "a.wasm".into()], None).unwrap_err();
    assert!(failed.text.contains("wasm-opt ended with"), "{failed}");
}

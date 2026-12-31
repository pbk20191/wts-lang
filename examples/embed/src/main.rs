//! wtsc as a library: two builds at once, of texts that lie nowhere, and what is wrong with a third. `embed lsp`: the language server
//! on stdin and stdout, as a program that holds other things too would carry it.

use wtsc::{Build, LanguageServer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("lsp") {
        LanguageServer::new(Build::default()).serve(std::io::BufReader::new(std::io::stdin()), std::io::stdout().lock())?;
        return Ok(());
    }

    let source = "
        import { List } from 'std/list';
        export function many(): i32 { return $wts.feature.threads ? 2 : 1; }
        export function sum(): f64 { const l = new List<f64>(); l.push($wts.define.RATE); return l[0]; }";
    // all that is said of a build is in it; nothing is of the process
    let build = Build::new(["/app/main.wts"]).disk(false).text("/app/main.wts", source);
    let fast = build.clone().features("threads")?.define("RATE", 2.5)?;
    let plain = build.define("RATE", 1.5)?;
    std::thread::scope(|scope| {
        let both = [("fast", scope.spawn(|| fast.run())), ("plain", scope.spawn(|| plain.run()))];
        for (name, made) in both {
            let made = made.join().expect("the library does not panic").unwrap_or_else(|e| panic!("{e}"));
            println!("{name}: {} bytes of WAT, {}", made.wat.len(), if made.wat.contains("f64.const 2.5") { "RATE 2.5" } else { "RATE 1.5" });
        }
    });

    let refused = plain.text("/app/main.wts", "export function f(): i32 {\n  return true;\n}").run().expect_err("a bool is no i32");
    for one in &refused.diagnostics {
        let place = one.place.as_ref().map(|p| format!("line {}, column {}", p.line, p.column)).unwrap_or_default();
        println!("{place}: {}", one.message);
    }
    Ok(())
}

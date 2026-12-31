//! TypeScript's own checks (null flow, members, definite assignment), by its native compiler, before the translation.
//! It takes files that end in `.ts`: the sources lie under such names in a folder of their own, the mirror, and what it says of them
//! names the real files.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::files::{EXTENSION, ModuleTable, normal, reachable};
use crate::source::from_here;
use crate::temporary::TemporaryFolder;

/// What a source may name besides its own: used where no `gc.d.ts` lies beside the first source.
pub const DECLARATIONS: &str = include_str!("../../lang/gc.d.ts");

/// `node_modules/.bin/tsc` is a shell script; on Windows the one that starts is `tsc.cmd` beside it.
fn program(tsc: &str) -> PathBuf {
    // it runs in the mirror: a path is from here, a bare name from PATH
    let path = if tsc.contains(['/', '\\']) { std::path::absolute(tsc).unwrap_or_else(|_| tsc.into()) } else { tsc.into() };
    let cmd = path.with_extension("cmd");
    if cfg!(windows) && path.extension().is_none() && cmd.is_file() { cmd } else { path }
}

/// A text of JSON: a path has no control characters.
fn json(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "/").replace('"', "\\\""))
}

/// The settings: a file, because the table of modules has no option of its own.
fn settings(sources: &[PathBuf], declarations: &Path, modules: &ModuleTable, mirror: &Path) -> String {
    let files: Vec<_> = std::iter::once(declarations).chain(sources.iter().map(PathBuf::as_path)).map(|f| json(&f.to_string_lossy())).collect();
    let paths: Vec<_> = modules
        .0
        .iter()
        .map(|(name, path)| {
            let path = mirrored(mirror, path);
            let all = if name.ends_with('/') { "*" } else { "" };
            format!("{}: [{}]", json(&format!("{name}{all}")), json(&if all.is_empty() { path.display().to_string() } else { format!("{}/*", path.display()) }))
        })
        .collect();
    // each file has names of its own, also one that exports nothing
    format!(
        r#"{{ "compilerOptions": {{ "strict": true, "noImplicitOverride": true, "noEmit": true, "target": "esnext", "skipLibCheck": true, "types": [],
"module": "esnext", "moduleResolution": "bundler", "moduleDetection": "force", "paths": {{ {} }} }}, "files": [{}] }}"#,
        paths.join(", "),
        files.join(", ")
    )
}

/// Where [file] lies in the mirror: its whole path in there, so that what one file says of another still leads to it.
fn mirrored(mirror: &Path, file: &Path) -> PathBuf {
    let whole = file.to_string_lossy().replace('\\', "/").replace(':', "");
    let whole = whole.trim_start_matches('/');
    mirror.join(match whole.strip_suffix(EXTENSION).and_then(|w| w.strip_suffix('.')) {
        // a file of declarations too: host.d.wts is host.d.ts, where TypeScript takes declare module "name"
        Some(stem) => format!("{stem}.ts"),
        _ => whole.into(),
    })
}

/// Copies: a hard link would keep the old text where an editor or git puts a new file in the place of the old one.
fn write_mirror(mirror: &Path, files: &[(PathBuf, String)]) -> Result<(), String> {
    for (file, text) in files {
        let (to, text) = (mirrored(mirror, file), crate::decorators::without_hints(text));
        if std::fs::read_to_string(&to).is_ok_and(|old| old == text) {
            continue;
        }
        std::fs::create_dir_all(to.with_file_name("")).and_then(|()| std::fs::write(&to, text)).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

/// What TypeScript said in the folder [mirror], with the real files in it.
fn told(said: &str, mirror: &Path, files: &[(PathBuf, String)]) -> String {
    let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let inside: Vec<_> = files.iter().map(|(f, _)| (slashes(&mirrored(mirror, f).with_extension("")), slashes(&f.with_extension("")))).collect();
    let line = |line: &str| {
        let mut line = line.to_string();
        // `file(line,column): error`, the file from the mirror
        if let Some((file, rest)) = line.split_once('(').filter(|(_, rest)| rest.starts_with(|c: char| c.is_ascii_digit())) {
            let at = normal(&mirror.join(file));
            let real = files.iter().find(|(f, _)| mirrored(mirror, f) == at).map_or(at.as_path(), |(f, _)| f.as_path());
            line = format!("{}({rest}", from_here(real));
        }
        for (from, to) in &inside {
            line = line.replace(&format!("{from}\""), &format!("{to}\"")).replace(&format!("{from}'"), &format!("{to}'"));
        }
        line
    };
    said.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// `Err` holds the diagnostics as TypeScript prints them. [mirror]: a folder that stays, of which only what changed is written.
pub fn check(tsc: &str, sources: &[PathBuf], modules: &ModuleTable, mirror: Option<&Path>) -> Result<(), String> {
    let folder = TemporaryFolder::new()?;
    let mirror = std::path::absolute(mirror.unwrap_or(&folder.path().join("sources"))).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&mirror).map_err(|e| format!("{}: {e}", mirror.display()))?;
    let files = reachable(sources, modules);
    write_mirror(&mirror, &files)?;
    let beside = sources[0].with_file_name("gc.d.ts");
    let declarations = if beside.is_file() {
        beside
    } else {
        let made = folder.path().join("gc.d.ts");
        std::fs::write(&made, format!("{DECLARATIONS}{}{}", crate::simd::declarations(), crate::builtins::declarations())).map_err(|e| format!("{}: {e}", made.display()))?;
        made
    };
    // what $define has is of this build: a file of its own beside the declarations
    let defines = folder.path().join("define.d.ts");
    std::fs::write(&defines, crate::features::define_declarations()).map_err(|e| format!("{}: {e}", defines.display()))?;
    let config = folder.path().join("tsconfig.json");
    std::fs::write(&config, settings(&std::iter::once(defines).chain(sources.iter().map(|s| mirrored(&mirror, s))).collect::<Vec<_>>(), &declarations, modules, &mirror)).map_err(|e| format!("{}: {e}", config.display()))?;
    let out = Command::new(program(tsc)).current_dir(&mirror).arg("-p").arg(&config).args(["--pretty", "false"]).output().map_err(|e| format!("{tsc}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = [out.stdout, out.stderr].map(|s| String::from_utf8_lossy(&s).trim().to_string());
    let said = said.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    Err(if said.is_empty() { format!("{tsc}: stopped with {}", out.status) } else { told(&said, &mirror, &files) })
}

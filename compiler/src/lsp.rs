//! `wtsc lsp`: a language server on stdin and stdout that says what is wrong with a file, what a name in it is (hover)
//! and where that is declared (definition). When a file is opened or saved,
//! the compiler runs on it as it lies on the disk, and what it refuses is shown at its place.
//!
//! Hover, definition, references, completion and the outline come from `wtsc hints <file>` (hints.rs), run at the first question after
//! something changed. A text that is not saved is given to each run beside the real file (`--unsaved`). While one types, the
//! compiler's refusals follow, a moment after the last key.
//!
//! References are those in the files that are open and in all they import: a file that nothing open leads to is not looked at, and
//! there is no rename for that reason.
//!
//! The runs are made by a process that the server starts once and keeps, `wtsc lsp-worker` (main.rs): it builds a file as `wtsc
//! <file>` does and gives what that build would print, and with it the hints of the file, so that a question after a change has its
//! answer already. A fault of the compiler ends the worker, not the server: that run is made again as a process of its own
//! (`wtsc <file>`, `wtsc hints`), whose words are shown, and the next run starts another worker.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use lsp_server::{Connection, Message, Notification, Response};
use lsp_types::{
    Diagnostic, DiagnosticSeverity, Position, Range, ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions,
    TextDocumentSyncSaveOptions,
};
use serde_json::{Value, json};

use crate::files::{EXTENSION, normal};

/// What the runs are given: the arguments of a build (`--import ..`).
struct Settings {
    exe: PathBuf,
    arguments: Vec<String>,
    /// The files that are open, by their key, and the text of those that are not saved: as it is, and where it lies for the runs.
    open: BTreeMap<String, PathBuf>,
    unsaved: BTreeMap<String, (PathBuf, String, PathBuf)>,
    texts: crate::temporary::TemporaryFolder,
    /// What the runs since the last change said, by what they were given.
    known: HashMap<String, Vec<Value>>,
    /// `wtsc lsp-worker`, once it is started, and what it answers; None after it failed, until the next run.
    worker: Option<(Child, std::io::BufReader<std::process::ChildStdout>)>,
}

impl Settings {
    /// What the worker answers to [asked] (main.rs, answer); None where it cannot: the run is then a process of its own.
    fn ask(&mut self, mut asked: Value, folder: &Path) -> Option<Value> {
        asked["unsaved"] = self.unsaved.values().map(|(file, _, text)| json!([file, text])).collect();
        asked["folder"] = json!(folder);
        if self.worker.is_none() {
            let mut child = Command::new(&self.exe).arg("lsp-worker").args(&self.arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
            let out = std::io::BufReader::new(child.stdout.take()?);
            self.worker = Some((child, out));
        }
        let (child, out) = self.worker.as_mut()?;
        let mut line = String::new();
        let answered = child.stdin.as_mut().and_then(|input| writeln!(input, "{asked}").and_then(|()| input.flush()).ok()).and_then(|()| out.read_line(&mut line).ok()).filter(|n| *n > 0);
        match answered.and_then(|_| serde_json::from_str::<Value>(&line).ok()) {
            Some(answer) => Some(answer),
            None => {
                // it stopped (a fault of the compiler): this run goes the old way, the next starts another
                if let Some((mut child, _)) = self.worker.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                None
            }
        }
    }

    /// `--unsaved file text` for each.
    fn beside(&self) -> Vec<PathBuf> {
        self.unsaved.values().flat_map(|(file, _, text)| ["--unsaved".into(), file.clone(), text.clone()]).collect()
    }

    fn typed(&mut self, file: PathBuf, text: String) -> Result<(), String> {
        let at = self.unsaved.get(&key(&file)).map_or_else(|| self.texts.path().join(format!("{}.{EXTENSION}", self.unsaved.len())), |u| u.2.clone());
        std::fs::write(&at, &text).map_err(|e| format!("{}: {e}", at.display()))?;
        self.unsaved.insert(key(&file), (file, text, at));
        self.known.clear();
        Ok(())
    }

    fn text(&self, file: &Path) -> Option<String> {
        self.unsaved.get(&key(file)).map(|u| u.1.clone()).or_else(|| std::fs::read_to_string(file).ok())
    }

    /// The hints of [files], by a run of its own; none where they cannot be read.
    fn hints(&mut self, files: &[PathBuf], every: bool) -> &[Value] {
        let of = format!("{every}{}", files.iter().map(|f| key(f)).collect::<Vec<_>>().join("|"));
        if !self.known.contains_key(&of) {
            let folder = files.first().and_then(|f| f.parent()).unwrap_or(Path::new(".")).to_path_buf();
            if let Some(answer) = self.ask(json!({ "check": false, "hints": files, "every": every }), &folder) {
                self.known.insert(of.clone(), answer["hints"].as_array().cloned().unwrap_or_default());
                return &self.known[&of];
            }
            let folder = folder.as_path();
            let run = Command::new(&self.exe).current_dir(folder).arg("hints").args(files).args(&self.arguments).args(self.beside()).args(every.then_some("--every")).output();
            let found = run.ok().and_then(|out| serde_json::from_slice(&out.stdout).ok()).unwrap_or_default();
            self.known.insert(of.clone(), found);
        }
        &self.known[&of]
    }
}

/// One file under one name, however its path was written: the client says `file:///d%3A/a`, the compiler `D:\a`.
fn key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { text.to_lowercase() } else { text }
}

fn uri_of(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?.as_bytes();
    let (mut bytes, mut at) = (Vec::new(), 0);
    while at < rest.len() {
        let hex = rest.get(at + 1..at + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (rest[at], hex) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                at += 3;
            }
            (byte, _) => {
                bytes.push(byte);
                at += 1;
            }
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    // `/D:/a` is `D:/a`
    let text = match text.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &text[1..],
        _ => &text,
    };
    Some(normal(Path::new(text)))
}

/// A place of a message, both counted from 1 (the column in UTF-16 units, as the client counts).
fn at(line: &str, column: &str) -> Option<Range> {
    let place = Position::new(line.trim().parse::<u32>().ok()?.checked_sub(1)?, column.trim().parse::<u32>().ok()?.checked_sub(1)?);
    Some(Range::new(place, place))
}

/// `file:line:col: what is wrong`, as the compiler refuses (source.rs).
fn refusal(line: &str) -> Option<(PathBuf, Range, &str)> {
    line.match_indices(": ").find_map(|(end, _)| {
        let mut parts = line[..end].rsplitn(3, ':');
        let (column, row, file) = (parts.next()?, parts.next()?, parts.next()?);
        Some((PathBuf::from(file), at(row, column)?, &line[end + 2..]))
    })
}

/// What a run printed when it failed; None when it went well.
fn said(settings: &Settings, folder: &Path, arguments: &[&str]) -> Option<String> {
    let run = Command::new(&settings.exe).current_dir(folder).args(arguments).args(&settings.arguments).args(settings.beside()).output();
    match run {
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(e) => Some(format!("{}: {e}", settings.exe.display())),
    }
}

/// What the build of [file] printed when it failed; None when it went well. The worker's build gives the hints of the file too.
fn built(settings: &mut Settings, file: &Path, folder: &Path) -> Option<String> {
    match settings.ask(json!({ "check": true, "file": file, "hints": [file], "every": false }), folder) {
        Some(answer) => {
            settings.known.insert(format!("false{}", key(file)), answer["hints"].as_array().cloned().unwrap_or_default());
            answer["error"].as_str().map(|e| e.trim().to_string())
        }
        None => said(settings, folder, &[&file.to_string_lossy()]),
    }
}

/// Everything wrong with [file] and with what it imports, by the file it is in.
fn diagnostics(settings: &mut Settings, file: &Path) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
    let folder = file.parent().unwrap_or(Path::new("."));
    let failed = built(settings, file, folder);
    let mut out: BTreeMap<PathBuf, Vec<Diagnostic>> = BTreeMap::new();
    let mut tell = |path: PathBuf, range: Range, message: &str| {
        let path = if path.is_absolute() { normal(&path) } else { normal(&folder.join(path)) };
        out.entry(path).or_default().push(Diagnostic {
            range,
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some("wtsc".into()),
            message: message.into(),
            ..Diagnostic::default()
        });
    };
    if let Some(text) = failed {
        // a refusal has its place at the front, and what follows without one belongs to it; one without a place is of the file as a whole
        let mut found: Vec<(PathBuf, Range, String)> = Vec::new();
        for line in text.lines() {
            match (refusal(line), found.last_mut()) {
                (Some((path, range, message)), _) => found.push((path, range, message.into())),
                (None, Some(last)) => last.2 += &format!("\n{line}"),
                (None, None) => found.push((file.into(), Range::default(), line.into())),
            }
        }
        for (path, range, message) in found {
            tell(path, range, &message);
        }
    }
    out
}

/// The text with [HERE] for the word that is being typed at a place, and whether there is one.
fn with_place(text: &str, line: usize, column: usize) -> Option<String> {
    let start = text.split_inclusive('\n').take(line).map(str::len).sum::<usize>();
    let row = text.get(start..)?.split('\n').next()?;
    let mut units = 0;
    let at = start + row.char_indices().find(|(_, c)| { let here = units >= column; units += c.len_utf16(); here }).map_or(row.len(), |(i, _)| i);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let from = text[..at].trim_end_matches(is_word).len();
    let to = at + text[at..].find(|c| !is_word(c)).unwrap_or(text.len() - at);
    Some(format!("{}{}{}", &text[..from], crate::hints::HERE, &text[to..]))
}

fn location(at: &Value, from: &Value, to: &Value) -> Value {
    json!({ "uri": uri_of(Path::new(at["file"].as_str().unwrap_or_default())), "range": { "start": { "line": at["line"], "character": from }, "end": { "line": at["line"], "character": to } } })
}

/// The answer to a question of the editor, null where there is none.
fn answer(method: &str, params: &Value, settings: &mut Settings) -> Value {
    let Some(file) = params["textDocument"]["uri"].as_str().and_then(path_of) else { return Value::Null };
    if method == "textDocument/documentSymbol" {
        let all = settings.hints(std::slice::from_ref(&file), false).iter().filter(|h| h["symbol"].is_string());
        return all.map(|h| json!({ "name": h["symbol"], "kind": h["kind"], "containerName": h["in"], "location": location(&h["at"], &h["from"], &h["to"]) })).collect();
    }
    let (Some(line), Some(column)) = (params["position"]["line"].as_u64(), params["position"]["character"].as_u64()) else { return Value::Null };
    let number = |v: &Value| v.as_u64().unwrap_or(0);
    if method == "textDocument/completion" {
        let Some(text) = settings.text(&file).and_then(|t| with_place(&t, line as usize, column as usize)) else { return Value::Null };
        let (before, known) = (settings.unsaved.get(&key(&file)).cloned(), std::mem::take(&mut settings.known));
        if settings.typed(file.clone(), text).is_err() {
            return Value::Null;
        }
        let items = settings.hints(std::slice::from_ref(&file), false).iter().find(|h| h["items"].is_array()).map(|h| h["items"].clone());
        // the text as it was
        match before {
            Some((file, text, _)) => drop(settings.typed(file, text)),
            None => drop(settings.unsaved.remove(&key(&file))),
        }
        settings.known = known;
        return items.unwrap_or(Value::Null);
    }
    let all = settings.hints(std::slice::from_ref(&file), false);
    let Some(one) = all.iter().find(|h| h["at"].is_object() && number(&h["line"]) == line && (number(&h["from"])..=number(&h["to"])).contains(&column)).cloned() else { return Value::Null };
    match method {
        "textDocument/hover" => json!({ "contents": { "kind": "markdown", "value": one["text"] },
            "range": { "start": { "line": line, "character": one["from"] }, "end": { "line": line, "character": one["to"] } } }),
        "textDocument/references" => {
            let mut files: Vec<PathBuf> = settings.open.values().cloned().collect();
            if !settings.open.contains_key(&key(&file)) {
                files.push(file);
            }
            let declared = params["context"]["includeDeclaration"].as_bool().unwrap_or(true);
            let mut seen = std::collections::HashSet::new();
            let uses = settings.hints(&files, true).iter().filter(|h| h["at"] == one["at"]);
            uses.filter(|h| declared || h["file"] != h["at"]["file"] || h["line"] != h["at"]["line"] || h["from"] != h["at"]["column"])
                .filter(|h| seen.insert(format!("{}{}:{}", h["file"], h["line"], h["from"])))
                .map(|h| location(&json!({ "file": h["file"], "line": h["line"] }), &h["from"], &h["to"]))
                .collect()
        }
        _ => {
            let to = json!(number(&one["at"]["column"]));
            location(&one["at"], &to, &to)
        }
    }
}

fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Options(TextDocumentSyncOptions {
            open_close: Some(true),
            change: Some(TextDocumentSyncKind::FULL),
            save: Some(TextDocumentSyncSaveOptions::Supported(true)),
            ..TextDocumentSyncOptions::default()
        })),
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        definition_provider: Some(lsp_types::OneOf::Left(true)),
        references_provider: Some(lsp_types::OneOf::Left(true)),
        document_symbol_provider: Some(lsp_types::OneOf::Left(true)),
        completion_provider: Some(lsp_types::CompletionOptions { trigger_characters: Some(vec![".".into()]), ..lsp_types::CompletionOptions::default() }),
        ..ServerCapabilities::default()
    }
}

const ANSWERED: [&str; 5] = ["textDocument/hover", "textDocument/definition", "textDocument/references", "textDocument/completion", "textDocument/documentSymbol"];

type Shown = HashMap<String, BTreeMap<String, String>>;

/// Runs the compiler on [file] and shows what it said, in each file it said it of; what it said before and says no more is taken away.
fn tell(connection: &Connection, settings: &mut Settings, shown: &mut Shown, file: &Path, uri: &str) -> Result<(), String> {
    // the file itself under the name the client gave it
    let mut now: BTreeMap<String, (String, Vec<Diagnostic>)> = BTreeMap::from([(key(file), (uri.to_string(), Vec::new()))]);
    for (path, list) in diagnostics(settings, file) {
        now.entry(key(&path)).or_insert_with(|| (uri_of(&path), Vec::new())).1.extend(list);
    }
    for (_, uri) in shown.remove(&key(file)).unwrap_or_default().iter().filter(|(k, _)| !now.contains_key(*k)) {
        publish(connection, uri, &[])?;
    }
    for (uri, list) in now.values() {
        publish(connection, uri, list)?;
    }
    shown.insert(key(file), now.into_iter().filter(|(_, (_, list))| !list.is_empty()).map(|(k, (uri, _))| (k, uri)).collect());
    Ok(())
}

/// [arguments]: those of a build that the runs are given too (`--import name=file`).
pub fn serve(arguments: Vec<String>) -> Result<(), String> {
    let told = |e: &dyn std::fmt::Display| format!("lsp: {e}");
    let (connection, threads) = Connection::stdio();
    let started = connection.initialize(serde_json::to_value(capabilities()).map_err(|e| told(&e))?).map_err(|e| told(&e))?;
    let options = &started["initializationOptions"];
    let mut rest = arguments;
    rest.extend(options["arguments"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)));
    let mut settings = Settings {
        exe: std::env::current_exe().map_err(|e| told(&e))?,
        arguments: rest,
        open: BTreeMap::new(),
        unsaved: BTreeMap::new(),
        texts: crate::temporary::TemporaryFolder::new()?,
        known: HashMap::new(),
        worker: None,
    };
    // the files that have something shown, by the file whose run said it: what is said no more is taken away
    let mut shown = Shown::new();
    // what was typed in and not looked at yet: a moment after the last key it is
    let mut waiting: BTreeMap<String, (PathBuf, String)> = BTreeMap::new();
    loop {
        let message = if waiting.is_empty() { connection.receiver.recv().ok() } else {
            match connection.receiver.recv_timeout(std::time::Duration::from_millis(300)) {
                Ok(message) => Some(message),
                Err(e) if e.is_timeout() => {
                    for (file, uri) in std::mem::take(&mut waiting).into_values() {
                        tell(&connection, &mut settings, &mut shown, &file, &uri).map_err(|e| told(&e))?;
                    }
                    continue;
                }
                Err(_) => None,
            }
        };
        let Some(message) = message else { break };
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request).map_err(|e| told(&e))? {
                    break;
                }
                let answer = if ANSWERED.contains(&request.method.as_str()) {
                    Response::new_ok(request.id, answer(&request.method, &request.params, &mut settings))
                } else {
                    Response::new_err(request.id, -32601, format!("{}: wtsc lsp has diagnostics, hover, definition, references, completion and documentSymbol", request.method))
                };
                connection.sender.send(Message::Response(answer)).map_err(|e| told(&e))?;
            }
            Message::Notification(note) => {
                let Some(uri) = note.params["textDocument"]["uri"].as_str() else { continue };
                let Some(file) = path_of(uri).filter(|f| f.extension().is_some_and(|e| e == EXTENSION)) else { continue };
                match note.method.as_str() {
                    "textDocument/didOpen" => {
                        settings.open.insert(key(&file), file.clone());
                        settings.known.clear();
                        // a text that was typed in before the server started, or none (a client that sends only the name)
                        if let Some(text) = note.params["textDocument"]["text"].as_str().filter(|t| !t.is_empty() && std::fs::read_to_string(&file).is_ok_and(|disk| disk != *t)) {
                            settings.typed(file.clone(), text.into())?;
                        }
                        tell(&connection, &mut settings, &mut shown, &file, uri).map_err(|e| told(&e))?;
                    }
                    "textDocument/didChange" => {
                        let Some(text) = note.params["contentChanges"].as_array().and_then(|c| c.last()).and_then(|c| c["text"].as_str()) else { continue };
                        settings.typed(file.clone(), text.into())?;
                        waiting.insert(key(&file), (file, uri.into()));
                    }
                    "textDocument/didSave" => {
                        settings.unsaved.remove(&key(&file));
                        settings.known.clear();
                        waiting.remove(&key(&file));
                        tell(&connection, &mut settings, &mut shown, &file, uri).map_err(|e| told(&e))?;
                    }
                    "textDocument/didClose" => {
                        settings.open.remove(&key(&file));
                        settings.unsaved.remove(&key(&file));
                        settings.known.clear();
                        waiting.remove(&key(&file));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    drop(connection);
    threads.join().map_err(|e| told(&e))
}

fn publish(connection: &Connection, uri: &str, list: &[Diagnostic]) -> Result<(), String> {
    let params: Value = json!({ "uri": uri, "diagnostics": list });
    connection.sender.send(Message::Notification(Notification::new("textDocument/publishDiagnostics".into(), params))).map_err(|e| e.to_string())
}

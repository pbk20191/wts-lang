//! The language server of `wtsc lsp`, without the way its messages come and go: what is wrong with a file, what a name in it is
//! (hover), where that is declared (definition), its uses (references), what may be typed (completion) and its outline. lsp.rs gives
//! it the messages of stdin and sends what it answers to stdout; the server of the browser (../../compiler-wasm) gives it those of a
//! web worker. Both answer with this one piece, so what they say is the same.
//!
//! What it asks the compiler goes to a [Runner]: on a machine, a process that the server keeps (`wtsc lsp-worker`), or a process of
//! its own where that one failed; in the browser, the same build in the same instance (worker.rs).
//!
//! When a file is opened or saved, the compiler runs on it, and what it refuses is shown at its place. While one types, the
//! compiler's refusals follow, a moment after the last key: [Core::waiting] says that a run waits, and the one who carries the
//! messages calls [Core::tick] when the moment has passed. Hover, definition, references, completion and the outline come from the
//! hints of a file (hints.rs), of the run after something changed.
//!
//! References are those in the files that are open and in all they import: a file that nothing open leads to is not looked at, and
//! there is no rename for that reason.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use lsp_types::{
    Diagnostic, DiagnosticSeverity, Position, Range, ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind, TextDocumentSyncOptions,
    TextDocumentSyncSaveOptions,
};
use serde_json::{Value, json};

use crate::files::{EXTENSION, normal};

/// Where the server's questions to the compiler go.
pub trait Runner {
    /// [file] is [text] in the editor, and not saved: the runs read that.
    fn typed(&mut self, file: &Path, text: &str) -> Result<(), String>;
    /// [file] is read as it lies again.
    fn forgot(&mut self, file: &Path);
    /// The answer of the build to [asked] (worker.rs); None where it cannot be had so, and the run is made the other way.
    fn ask(&mut self, asked: Value, folder: &Path) -> Option<Value>;
    /// What the build of [file] printed where it failed (None: it went well), where [Runner::ask] could not say.
    fn build_alone(&mut self, file: &Path, folder: &Path) -> Option<String>;
    /// The hints of [files], where [Runner::ask] could not give them.
    fn hints_alone(&mut self, files: &[PathBuf], every: bool, folder: &Path) -> Vec<Value>;
    /// The text of [file] as it lies (on the disk, or as it was given).
    fn read(&self, file: &Path) -> Option<String>;
}

/// What the server knows of the editor and of the runs.
pub struct Core<R> {
    pub runner: R,
    /// The files that are open, by their key, and the text of those that are not saved.
    open: BTreeMap<String, PathBuf>,
    unsaved: BTreeMap<String, (PathBuf, String)>,
    /// What the runs since the last change said, by what they were given.
    known: HashMap<String, Vec<Value>>,
    /// The files that have something shown, by the file whose run said it: what is said no more is taken away.
    shown: HashMap<String, BTreeMap<String, String>>,
    /// What was typed in and not looked at yet: a moment after the last key it is.
    waiting: BTreeMap<String, (PathBuf, String)>,
}

/// One file under one name, however its path was written: the client says `file:///d%3A/a`, the compiler `D:\a`.
pub fn key(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if cfg!(windows) { text.to_lowercase() } else { text }
}

pub fn uri_of(path: &Path) -> String {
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

pub fn path_of(uri: &str) -> Option<PathBuf> {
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
pub(crate) fn refusal(line: &str) -> Option<(PathBuf, Range, &str)> {
    line.match_indices(": ").find_map(|(end, _)| {
        let mut parts = line[..end].rsplitn(3, ':');
        let (column, row, file) = (parts.next()?, parts.next()?, parts.next()?);
        Some((PathBuf::from(file), at(row, column)?, &line[end + 2..]))
    })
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

pub fn capabilities() -> ServerCapabilities {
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

/// The params of a `textDocument/publishDiagnostics`.
fn published(uri: &str, list: &[Diagnostic]) -> Value {
    json!({ "uri": uri, "diagnostics": list })
}

impl<R: Runner> Core<R> {
    pub fn new(runner: R) -> Core<R> {
        Core { runner, open: BTreeMap::new(), unsaved: BTreeMap::new(), known: HashMap::new(), shown: HashMap::new(), waiting: BTreeMap::new() }
    }

    fn typed(&mut self, file: PathBuf, text: String) -> Result<(), String> {
        self.runner.typed(&file, &text)?;
        self.unsaved.insert(key(&file), (file, text));
        self.known.clear();
        Ok(())
    }

    fn forget(&mut self, file: &Path) {
        if self.unsaved.remove(&key(file)).is_some() {
            self.runner.forgot(file);
        }
    }

    fn text(&self, file: &Path) -> Option<String> {
        self.unsaved.get(&key(file)).map(|u| u.1.clone()).or_else(|| self.runner.read(file))
    }

    /// The hints of [files], of the last run that gave them, or of a run of their own.
    fn hints(&mut self, files: &[PathBuf], every: bool) -> &[Value] {
        let of = format!("{every}{}", files.iter().map(|f| key(f)).collect::<Vec<_>>().join("|"));
        if !self.known.contains_key(&of) {
            let folder = files.first().and_then(|f| f.parent()).unwrap_or(Path::new(".")).to_path_buf();
            let found = match self.runner.ask(json!({ "check": false, "hints": files, "every": every }), &folder) {
                Some(answer) => answer["hints"].as_array().cloned().unwrap_or_default(),
                None => self.runner.hints_alone(files, every, &folder),
            };
            self.known.insert(of.clone(), found);
        }
        &self.known[&of]
    }

    /// What the build of [file] printed when it failed; None when it went well. The run gives the hints of the file too.
    fn built(&mut self, file: &Path, folder: &Path) -> Option<String> {
        match self.runner.ask(json!({ "check": true, "file": file, "hints": [file], "every": false }), folder) {
            Some(answer) => {
                self.known.insert(format!("false{}", key(file)), answer["hints"].as_array().cloned().unwrap_or_default());
                answer["error"].as_str().map(|e| e.trim().to_string())
            }
            None => self.runner.build_alone(file, folder),
        }
    }

    /// Everything wrong with [file] and with what it imports, by the file it is in.
    fn diagnostics(&mut self, file: &Path) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
        let folder = file.parent().unwrap_or(Path::new("."));
        let failed = self.built(file, folder);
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

    /// Runs the compiler on [file]: what it said, in each file it said it of, and what it said before and says no more taken away.
    fn tell(&mut self, file: &Path, uri: &str) -> Vec<Value> {
        // the file itself under the name the client gave it
        let mut now: BTreeMap<String, (String, Vec<Diagnostic>)> = BTreeMap::from([(key(file), (uri.to_string(), Vec::new()))]);
        for (path, list) in self.diagnostics(file) {
            now.entry(key(&path)).or_insert_with(|| (uri_of(&path), Vec::new())).1.extend(list);
        }
        let mut out = Vec::new();
        for (_, uri) in self.shown.remove(&key(file)).unwrap_or_default().iter().filter(|(k, _)| !now.contains_key(*k)) {
            out.push(published(uri, &[]));
        }
        for (uri, list) in now.values() {
            out.push(published(uri, list));
        }
        self.shown.insert(key(file), now.into_iter().filter(|(_, (_, list))| !list.is_empty()).map(|(k, (uri, _))| (k, uri)).collect());
        out
    }

    /// Whether a run waits for the moment after the last key.
    pub fn waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The runs that waited, made now: the params of each `textDocument/publishDiagnostics` to send.
    pub fn tick(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        for (file, uri) in std::mem::take(&mut self.waiting).into_values() {
            out.extend(self.tell(&file, &uri));
        }
        out
    }

    /// Every open file is run again at the next [Core::tick]: a file that a run looked for and did not find is there now.
    pub fn again(&mut self) {
        for (k, file) in &self.open {
            self.waiting.insert(k.clone(), (file.clone(), uri_of(file)));
        }
    }

    /// The answer to a request of the editor; Err: its code and what is wrong.
    pub fn request(&mut self, method: &str, params: &Value) -> Result<Value, (i32, String)> {
        if !ANSWERED.contains(&method) {
            return Err((-32601, format!("{method}: wtsc lsp has diagnostics, hover, definition, references, completion and documentSymbol")));
        }
        Ok(self.answer(method, params))
    }

    /// What a notification of the editor changes: the params of each `textDocument/publishDiagnostics` to send.
    pub fn notification(&mut self, method: &str, params: &Value) -> Result<Vec<Value>, String> {
        let Some(uri) = params["textDocument"]["uri"].as_str() else { return Ok(Vec::new()) };
        let Some(file) = path_of(uri).filter(|f| f.extension().is_some_and(|e| e == EXTENSION)) else { return Ok(Vec::new()) };
        match method {
            "textDocument/didOpen" => {
                self.open.insert(key(&file), file.clone());
                self.known.clear();
                // a text that was typed in before the server started, or none (a client that sends only the name)
                if let Some(text) = params["textDocument"]["text"].as_str().filter(|t| !t.is_empty() && self.runner.read(&file).is_some_and(|disk| disk != *t)) {
                    self.typed(file.clone(), text.into())?;
                }
                Ok(self.tell(&file, uri))
            }
            "textDocument/didChange" => {
                let Some(text) = params["contentChanges"].as_array().and_then(|c| c.last()).and_then(|c| c["text"].as_str()) else { return Ok(Vec::new()) };
                self.typed(file.clone(), text.into())?;
                self.waiting.insert(key(&file), (file, uri.into()));
                Ok(Vec::new())
            }
            "textDocument/didSave" => {
                self.forget(&file);
                self.known.clear();
                self.waiting.remove(&key(&file));
                Ok(self.tell(&file, uri))
            }
            "textDocument/didClose" => {
                self.open.remove(&key(&file));
                self.forget(&file);
                self.known.clear();
                self.waiting.remove(&key(&file));
                Ok(Vec::new())
            }
            _ => Ok(Vec::new()),
        }
    }

    /// The answer to a question of the editor, null where there is none.
    fn answer(&mut self, method: &str, params: &Value) -> Value {
        let Some(file) = params["textDocument"]["uri"].as_str().and_then(path_of) else { return Value::Null };
        if method == "textDocument/documentSymbol" {
            let all = self.hints(std::slice::from_ref(&file), false).iter().filter(|h| h["symbol"].is_string());
            return all.map(|h| json!({ "name": h["symbol"], "kind": h["kind"], "containerName": h["in"], "location": location(&h["at"], &h["from"], &h["to"]) })).collect();
        }
        let (Some(line), Some(column)) = (params["position"]["line"].as_u64(), params["position"]["character"].as_u64()) else { return Value::Null };
        let number = |v: &Value| v.as_u64().unwrap_or(0);
        if method == "textDocument/completion" {
            let Some(text) = self.text(&file).and_then(|t| with_place(&t, line as usize, column as usize)) else { return Value::Null };
            let (before, known) = (self.unsaved.get(&key(&file)).cloned(), std::mem::take(&mut self.known));
            if self.typed(file.clone(), text).is_err() {
                return Value::Null;
            }
            let items = self.hints(std::slice::from_ref(&file), false).iter().find(|h| h["items"].is_array()).map(|h| h["items"].clone());
            // the text as it was
            match before {
                Some((file, text)) => drop(self.typed(file, text)),
                None => self.forget(&file),
            }
            self.known = known;
            return items.unwrap_or(Value::Null);
        }
        let all = self.hints(std::slice::from_ref(&file), false);
        let Some(one) = all.iter().find(|h| h["at"].is_object() && number(&h["line"]) == line && (number(&h["from"])..=number(&h["to"])).contains(&column)).cloned() else { return Value::Null };
        match method {
            "textDocument/hover" => json!({ "contents": { "kind": "markdown", "value": one["text"] },
                "range": { "start": { "line": line, "character": one["from"] }, "end": { "line": line, "character": one["to"] } } }),
            "textDocument/references" => {
                let mut files: Vec<PathBuf> = self.open.values().cloned().collect();
                if !self.open.contains_key(&key(&file)) {
                    files.push(file);
                }
                let declared = params["context"]["includeDeclaration"].as_bool().unwrap_or(true);
                let mut seen = std::collections::HashSet::new();
                let uses = self.hints(&files, true).iter().filter(|h| h["at"] == one["at"]);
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
}

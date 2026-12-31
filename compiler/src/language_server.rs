//! The language server for a program that has wtsc as a library: messages of the editor in, messages to send out, over whatever
//! carries them. It is that of `wtsc lsp` (lsp_core.rs); its runs are made in this process (worker.rs), each in a thread of its own,
//! and a fault of the compiler in one is told as a diagnostic of the file and the server goes on. One server is one editor: what that
//! has not saved is this server's alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use crate::api::{Build, apart};
use crate::lsp_core::{Core, Runner, capabilities, key};
use crate::{vfs, worker};

/// A language server, held by the one who carries its messages.
///
/// Give each message of the editor to [LanguageServer::message], and send what it answers. While [LanguageServer::waiting], a run
/// waits for the moment after the last key: some 300 ms after the last message, send what [LanguageServer::tick] gives.
/// [LanguageServer::serve] does all that over two streams.
pub struct LanguageServer {
    core: Core<Within>,
    /// `initialize` was answered.
    begun: bool,
    ended: bool,
}

/// The runs in this process.
struct Within {
    /// What the runs are told, and the files given, as they lie.
    build: Build,
    /// The texts that are not saved, by the key of their file: above what lies there.
    unsaved: BTreeMap<String, (PathBuf, Arc<[u8]>)>,
    missing: Vec<PathBuf>,
    /// The fault that the last run stopped at.
    fault: String,
}

impl Within {
    /// The build, with the texts that are not saved.
    fn now(&self) -> Build {
        let mut build = self.build.clone();
        for (path, text) in self.unsaved.values() {
            build.give(path, Some(text.clone()));
        }
        build
    }
}

impl Runner for Within {
    fn typed(&mut self, file: &Path, text: &str) -> Result<(), String> {
        self.unsaved.insert(key(file), (file.to_path_buf(), text.as_bytes().into()));
        Ok(())
    }

    fn forgot(&mut self, file: &Path) {
        self.unsaved.remove(&key(file));
    }

    fn ask(&mut self, mut asked: Value, folder: &Path) -> Option<Value> {
        let build = self.now();
        asked["folder"] = json!(folder);
        let done = build.told().map_err(|e| e.into()).and_then(|(setting, table)| {
            let build = build.worker(table);
            apart(setting, move || (worker::answer(&build, &asked), vfs::missing()))
        });
        match done {
            Ok((answer, missing)) => {
                self.missing.extend(missing);
                Some(answer)
            }
            Err(e) => {
                self.fault = e.text;
                None
            }
        }
    }

    fn build_alone(&mut self, _file: &Path, _folder: &Path) -> Option<String> {
        Some(std::mem::take(&mut self.fault))
    }

    fn hints_alone(&mut self, _files: &[PathBuf], _every: bool, _folder: &Path) -> Vec<Value> {
        Vec::new()
    }

    fn read(&self, file: &Path) -> Option<String> {
        self.build.read(file)
    }
}

fn notes(all: Vec<Value>) -> Vec<Value> {
    all.into_iter().map(|params| json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params })).collect()
}

fn log(message: impl std::fmt::Display) -> Vec<Value> {
    vec![json!({ "jsonrpc": "2.0", "method": "window/logMessage", "params": { "type": 1, "message": format!("lsp: {message}") } })]
}

impl LanguageServer {
    /// A server whose runs are told what `build` says (its files are not looked at: a run is of the file that the editor opened).
    /// What the editor says in `initializationOptions.arguments` is added to it ([Build::arguments]).
    pub fn new(build: Build) -> LanguageServer {
        LanguageServer { core: Core::new(Within { build, unsaved: BTreeMap::new(), missing: Vec::new(), fault: String::new() }), begun: false, ended: false }
    }

    /// One message of the editor (JSON-RPC, as the language server protocol has it), and the messages to send for it, in their order.
    pub fn message(&mut self, message: &Value) -> Vec<Value> {
        let method = message["method"].as_str().unwrap_or_default();
        let params = &message["params"];
        let Some(id) = message.get("id").filter(|_| !method.is_empty()) else {
            // a notification
            return match method {
                "exit" => {
                    self.ended = true;
                    Vec::new()
                }
                _ if !self.begun => Vec::new(),
                _ => self.core.notification(method, params).map_or_else(log, notes),
            };
        };
        let result = match method {
            "initialize" => {
                let arguments: Vec<String> = params["initializationOptions"]["arguments"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
                match self.core.runner.build.clone().arguments(&arguments).and_then(|build| build.told().map(|_| build)) {
                    Ok(build) => {
                        self.core.runner.build = build;
                        self.begun = true;
                        Ok(json!({ "capabilities": capabilities() }))
                    }
                    Err(e) => Err((-32602, format!("lsp: {e}"))),
                }
            }
            "shutdown" => Ok(Value::Null),
            _ if !self.begun => Err((-32002, "lsp: not initialized".to_string())),
            _ => self.core.request(method, params),
        };
        vec![match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, text)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": text } }),
        }]
    }

    /// [LanguageServer::message], of the message as it came; one that is no JSON is answered with a line for the editor's log.
    pub fn text(&mut self, message: &[u8]) -> Vec<Value> {
        match serde_json::from_slice::<Value>(message) {
            Ok(one) => self.message(&one),
            Err(e) => log(e),
        }
    }

    /// Whether a run waits for the moment after the last key.
    pub fn waiting(&self) -> bool {
        self.core.waiting()
    }

    /// The runs that waited, made now: the messages to send.
    pub fn tick(&mut self) -> Vec<Value> {
        notes(self.core.tick())
    }

    /// The editor said `exit`.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// A build of `files` as this server sees them: with what it was told, and with the texts that its editor has not saved.
    pub fn build<P: Into<PathBuf>>(&self, files: impl IntoIterator<Item = P>) -> Build {
        self.core.runner.now().of(files)
    }

    /// The file `path` is `bytes` from now on, as if it lay on the disk; None: it is not given any more. For a server without a disk
    /// ([Build::disk]): [LanguageServer::again] then has the open files looked at again.
    pub fn file(&mut self, path: impl AsRef<Path>, bytes: Option<&[u8]>) {
        self.core.runner.build.give(path.as_ref(), bytes.map(Arc::from));
    }

    /// The files that a run looked for and that were not given, since this was last asked ([Build::disk]).
    pub fn missing(&mut self) -> Vec<PathBuf> {
        let mut all = std::mem::take(&mut self.core.runner.missing);
        all.sort();
        all.dedup();
        all
    }

    /// `files` are among what [LanguageServer::missing] says: a build of this server ([LanguageServer::build]) looked for them.
    pub fn looked_for(&mut self, files: Vec<PathBuf>) {
        self.core.runner.missing.extend(files);
    }

    /// Every open file is looked at again at the next [LanguageServer::tick]: another file that they read is another now.
    pub fn again(&mut self) {
        self.core.again();
    }

    /// Serves an editor over two streams, as `wtsc lsp` does over stdin and stdout, until it says `exit` or `read` ends. `read` is
    /// read in a thread of its own, which ends with it.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn serve(&mut self, read: impl std::io::BufRead + Send + 'static, mut write: impl std::io::Write) -> std::io::Result<()> {
        use std::sync::mpsc::{RecvTimeoutError, channel};
        /// The moment after the last key.
        const MOMENT: std::time::Duration = std::time::Duration::from_millis(300);
        let (sender, receiver) = channel();
        std::thread::Builder::new().name("wtsc-lsp-read".into()).spawn(move || {
            let mut read = read;
            loop {
                let one = frame(&mut read).transpose();
                let Some(one) = one else { break };
                let last = one.is_err();
                if sender.send(one).is_err() || last {
                    break;
                }
            }
        })?;
        while !self.ended {
            let got = if self.waiting() { receiver.recv_timeout(MOMENT) } else { receiver.recv().map_err(|_| RecvTimeoutError::Disconnected) };
            let out = match got {
                Ok(one) => self.text(&one?),
                Err(RecvTimeoutError::Timeout) => self.tick(),
                Err(RecvTimeoutError::Disconnected) => break,
            };
            for one in out {
                let text = one.to_string();
                write!(write, "Content-Length: {}\r\n\r\n{text}", text.len())?;
            }
            write.flush()?;
        }
        Ok(())
    }
}

/// The next message of `read`, after its `Content-Length`; None: it ended.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn frame(read: &mut impl std::io::BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let wrong = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("lsp: {what}"));
    let mut length = None;
    loop {
        let mut line = String::new();
        if read.read_line(&mut line)? == 0 {
            return if length.is_none() { Ok(None) } else { Err(wrong("it ends in a header")) };
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = Some(value.trim().parse::<usize>().map_err(|_| wrong("a Content-Length that is no number"))?);
        }
    }
    let length = length.ok_or_else(|| wrong("a message without its Content-Length"))?;
    // as it comes, not all at once: a length that lies takes no memory
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(&mut *read, length as u64), &mut body)?;
    if body.len() < length { Err(wrong("it ends in a message")) } else { Ok(Some(body)) }
}

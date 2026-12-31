//! `wtsc lsp`: the language server (lsp_core.rs) on stdin and stdout.
//!
//! Its runs are made by a process that the server starts once and keeps, `wtsc lsp-worker` (main.rs, worker.rs): it builds a file as
//! `wtsc <file>` does and gives what that build would print, and with it the hints of the file, so that a question after a change has
//! its answer already. A fault of the compiler ends the worker, not the server: that run is made again as a process of its own
//! (`wtsc <file>`, `wtsc hints`), whose words are shown, and the next run starts another worker. A text that is not saved lies in a
//! folder of the server's own, and is given to each run beside the real file (`--unsaved`).

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use lsp_server::{Connection, Message, Notification, Response};
use serde_json::{Value, json};

use crate::files::EXTENSION;
use crate::lsp_core::{Core, Runner, capabilities, key};

/// The runs of a machine: processes of `wtsc`, with the arguments of a build (`--import ..`).
struct Processes {
    exe: PathBuf,
    arguments: Vec<String>,
    /// Where the text of each file that is not saved lies, by its key; those that are not saved now.
    texts: crate::temporary::TemporaryFolder,
    lies: HashMap<String, PathBuf>,
    unsaved: BTreeMap<String, PathBuf>,
    /// `wtsc lsp-worker`, once it is started, and what it answers; None after it failed, until the next run.
    worker: Option<(Child, std::io::BufReader<std::process::ChildStdout>)>,
}

impl Processes {
    /// `--unsaved file text` for each.
    fn beside(&self) -> Vec<PathBuf> {
        self.unsaved.iter().flat_map(|(k, file)| ["--unsaved".into(), file.clone(), self.lies[k].clone()]).collect()
    }
}

impl Runner for Processes {
    fn typed(&mut self, file: &Path, text: &str) -> Result<(), String> {
        let count = self.lies.len();
        let at = self.lies.entry(key(file)).or_insert_with(|| self.texts.path().join(format!("{count}.{EXTENSION}"))).clone();
        std::fs::write(&at, text).map_err(|e| format!("{}: {e}", at.display()))?;
        self.unsaved.insert(key(file), file.to_path_buf());
        Ok(())
    }

    fn forgot(&mut self, file: &Path) {
        self.unsaved.remove(&key(file));
    }

    fn ask(&mut self, mut asked: Value, folder: &Path) -> Option<Value> {
        asked["unsaved"] = self.unsaved.iter().map(|(k, file)| json!([file, self.lies[k]])).collect();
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

    fn build_alone(&mut self, file: &Path, folder: &Path) -> Option<String> {
        let run = Command::new(&self.exe).current_dir(folder).arg(file).args(&self.arguments).args(self.beside()).output();
        match run {
            Ok(out) if out.status.success() => None,
            Ok(out) => Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(e) => Some(format!("{}: {e}", self.exe.display())),
        }
    }

    fn hints_alone(&mut self, files: &[PathBuf], every: bool, folder: &Path) -> Vec<Value> {
        let run = Command::new(&self.exe).current_dir(folder).arg("hints").args(files).args(&self.arguments).args(self.beside()).args(every.then_some("--every")).output();
        run.ok().and_then(|out| serde_json::from_slice(&out.stdout).ok()).unwrap_or_default()
    }

    fn read(&self, file: &Path) -> Option<String> {
        std::fs::read_to_string(file).ok()
    }
}

fn publish(connection: &Connection, params: Value) -> Result<(), String> {
    connection.sender.send(Message::Notification(Notification::new("textDocument/publishDiagnostics".into(), params))).map_err(|e| e.to_string())
}

/// [arguments]: those of a build that the runs are given too (`--import name=file`).
pub fn serve(arguments: Vec<String>) -> Result<(), String> {
    let told = |e: &dyn std::fmt::Display| format!("lsp: {e}");
    let (connection, threads) = Connection::stdio();
    let started = connection.initialize(serde_json::to_value(capabilities()).map_err(|e| told(&e))?).map_err(|e| told(&e))?;
    let options = &started["initializationOptions"];
    let mut rest = arguments;
    rest.extend(options["arguments"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)));
    let runner = Processes {
        exe: std::env::current_exe().map_err(|e| told(&e))?,
        arguments: rest,
        texts: crate::temporary::TemporaryFolder::new()?,
        lies: HashMap::new(),
        unsaved: BTreeMap::new(),
        worker: None,
    };
    let mut core = Core::new(runner);
    loop {
        let message = if !core.waiting() { connection.receiver.recv().ok() } else {
            match connection.receiver.recv_timeout(std::time::Duration::from_millis(300)) {
                Ok(message) => Some(message),
                Err(e) if e.is_timeout() => {
                    for params in core.tick() {
                        publish(&connection, params).map_err(|e| told(&e))?;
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
                let answer = match core.request(&request.method, &request.params) {
                    Ok(value) => Response::new_ok(request.id, value),
                    Err((code, message)) => Response::new_err(request.id, code, message),
                };
                connection.sender.send(Message::Response(answer)).map_err(|e| told(&e))?;
            }
            Message::Notification(note) => {
                for params in core.notification(&note.method, &note.params)? {
                    publish(&connection, params).map_err(|e| told(&e))?;
                }
            }
            _ => {}
        }
    }
    drop(connection);
    threads.join().map_err(|e| told(&e))
}

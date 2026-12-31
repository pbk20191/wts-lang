// WebAssembly TypeScript in VS Code: starts `wtsc lsp` and shows what it says of each .wts file that is opened or saved.
// Written by hand, with no package: the server answers few questions, so the client is the few messages below and not
// vscode-languageclient. Settings: wts.wtsc (the compiler; default `wtsc` of the PATH), wts.tsc (TypeScript 7 for the check, optional),
// wts.arguments (those of a build that the server passes on: ["--import", "lib/=src/lib"]; ${workspaceFolder} is filled in).
const vscode = require('vscode');
const { spawn } = require('node:child_process');

/** @type {import('node:child_process').ChildProcess | undefined} */
let server;
/** @type {import('vscode').DiagnosticCollection} */
let shown;
let output;
/** The questions that wait for an answer, by their number. 0 and 1 are the start and the end. */
const waiting = new Map();
let asked = 1;

function ask(method, document, position, more = {}) {
  if (!server || !isWts(document)) return Promise.resolve(null);
  const id = ++asked;
  return new Promise((done) => {
    waiting.set(id, done);
    send({ id, method, params: { textDocument: { uri: document.uri.toString() }, ...(position ? { position: { line: position.line, character: position.character } } : {}), ...more } });
  });
}
const rangeOf = (r) => new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character);

const isWts = (document) => document.languageId === 'wts' && document.uri.scheme === 'file';

function send(message) {
  if (!server || server.stdin.destroyed) return;
  const text = JSON.stringify({ jsonrpc: '2.0', ...message });
  server.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
}

const opened = (document) => send({ method: 'textDocument/didOpen', params: { textDocument: { uri: document.uri.toString(), languageId: 'wts', version: document.version, text: document.getText() } } });
const changed = (document) => send({ method: 'textDocument/didChange', params: { textDocument: { uri: document.uri.toString(), version: document.version }, contentChanges: [{ text: document.getText() }] } });
const saved = (document) => send({ method: 'textDocument/didSave', params: { textDocument: { uri: document.uri.toString() } } });

function received(message) {
  if (message.id === 0 && message.result) {
    send({ method: 'initialized', params: {} });
    for (const document of vscode.workspace.textDocuments) if (isWts(document)) opened(document);
    return;
  }
  if (waiting.has(message.id)) {
    waiting.get(message.id)(message.result ?? null);
    waiting.delete(message.id);
    return;
  }
  if (message.method !== 'textDocument/publishDiagnostics') return;
  const { uri, diagnostics } = message.params;
  shown.set(vscode.Uri.parse(uri), diagnostics.map((d) => {
    const at = new vscode.Position(d.range.start.line, d.range.start.character);
    // the server names a place, not a stretch: the word there, or the rest of the line
    const document = vscode.workspace.textDocuments.find((t) => t.uri.toString() === vscode.Uri.parse(uri).toString());
    const range = document?.getWordRangeAtPosition(at) ?? new vscode.Range(at, document ? document.lineAt(Math.min(at.line, document.lineCount - 1)).range.end : at);
    const out = new vscode.Diagnostic(range, d.message, vscode.DiagnosticSeverity.Error);
    out.source = d.source;
    if (d.code !== undefined) out.code = d.code;
    return out;
  }));
}

function start() {
  const settings = vscode.workspace.getConfiguration('wts');
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? '';
  const fill = (text) => text.replaceAll('${workspaceFolder}', folder);
  const tsc = fill(settings.get('tsc') ?? '');
  server = spawn(fill(settings.get('wtsc') || 'wtsc'), ['lsp'], { cwd: folder || undefined, stdio: ['pipe', 'pipe', 'pipe'] });
  server.on('error', (e) => { output.appendLine(`wtsc lsp did not start: ${e.message}. Set wts.wtsc to the compiler.`); server = undefined; });
  server.on('exit', (code) => { output.appendLine(`wtsc lsp stopped (${code})`); server = undefined; });
  server.stderr.on('data', (chunk) => output.append(chunk.toString()));
  let bytes = Buffer.alloc(0);
  server.stdout.on('data', (chunk) => {
    bytes = Buffer.concat([bytes, chunk]);
    for (;;) {
      const head = bytes.indexOf('\r\n\r\n');
      if (head < 0) return;
      const length = Number(/Content-Length: (\d+)/i.exec(bytes.subarray(0, head).toString())?.[1]);
      if (!Number.isFinite(length) || bytes.length < head + 4 + length) return;
      const text = bytes.subarray(head + 4, head + 4 + length).toString();
      bytes = bytes.subarray(head + 4 + length);
      try { received(JSON.parse(text)); } catch (e) { output.appendLine(`wtsc lsp: ${e}`); }
    }
  });
  send({ id: 0, method: 'initialize', params: {
    processId: process.pid, rootUri: folder ? vscode.Uri.file(folder).toString() : null, capabilities: {},
    initializationOptions: { ...(tsc ? { tsc } : {}), arguments: (settings.get('arguments') ?? []).map(fill) },
  } });
}

function stop() {
  for (const done of waiting.values()) done(null);
  waiting.clear();
  if (!server) return;
  send({ id: 1, method: 'shutdown' });
  send({ method: 'exit' });
  const old = server;
  setTimeout(() => old.kill(), 2000).unref();
  server = undefined;
}

exports.activate = (context) => {
  shown = vscode.languages.createDiagnosticCollection('wts');
  output = vscode.window.createOutputChannel('WebAssembly TypeScript');
  start();
  context.subscriptions.push(
    shown, output,
    vscode.languages.registerHoverProvider('wts', { provideHover: async (d, p) => { const r = await ask('textDocument/hover', d, p); return r && new vscode.Hover(new vscode.MarkdownString(r.contents.value), rangeOf(r.range)); } }),
    vscode.languages.registerDefinitionProvider('wts', { provideDefinition: async (d, p) => { const r = await ask('textDocument/definition', d, p); return r && new vscode.Location(vscode.Uri.parse(r.uri), rangeOf(r.range)); } }),
    vscode.languages.registerReferenceProvider('wts', { provideReferences: async (d, p, context) => (await ask('textDocument/references', d, p, { context }))?.map((l) => new vscode.Location(vscode.Uri.parse(l.uri), rangeOf(l.range))) }),
    // the kinds of the protocol are counted from 1, those of VS Code from 0
    vscode.languages.registerCompletionItemProvider('wts', { provideCompletionItems: async (d, p) => (await ask('textDocument/completion', d, p))?.map((i) => Object.assign(new vscode.CompletionItem(i.label, i.kind - 1), { detail: i.detail })) }, '.'),
    vscode.languages.registerDocumentSymbolProvider('wts', { provideDocumentSymbols: async (d) => (await ask('textDocument/documentSymbol', d))?.map((s) => new vscode.SymbolInformation(s.name, s.kind - 1, s.containerName ?? '', new vscode.Location(vscode.Uri.parse(s.location.uri), rangeOf(s.location.range)))) }),
    vscode.workspace.onDidChangeTextDocument((e) => { if (isWts(e.document) && e.contentChanges.length) changed(e.document); }),
    vscode.workspace.onDidOpenTextDocument((d) => { if (isWts(d)) opened(d); }),
    vscode.workspace.onDidSaveTextDocument((d) => { if (isWts(d)) saved(d); }),
    vscode.workspace.onDidCloseTextDocument((d) => { if (isWts(d)) { shown.delete(d.uri); send({ method: 'textDocument/didClose', params: { textDocument: { uri: d.uri.toString() } } }); } }),
    vscode.workspace.onDidChangeConfiguration((e) => { if (e.affectsConfiguration('wts')) { stop(); shown.clear(); start(); } }),
    vscode.commands.registerCommand('wts.restart', () => { stop(); shown.clear(); start(); }),
  );
};

exports.deactivate = stop;

// The extension of VS Code (../editors/vscode) in a VS Code of its own, made of the few parts of the API that it uses: on a machine
// (extension.js, which starts wtsc lsp, or the server of compiler-wasm in a worker of Node where there is no wtsc) and in the browser (dist/web.js of pack-web.mjs, whose web worker runs the server of
// compiler-wasm; the worker runs here in a context of its own, with what a web worker has). What the compiler refuses is shown in the
// file it is in, hover answers, a change is looked at a moment after, and the browser's server asks for a file it was not given.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import test from 'node:test';
import vm from 'node:vm';
import { BIN, OUT, skip } from './helpers.mjs';

const EDITOR = resolve(import.meta.dirname, '../editors/vscode');
const HERE = resolve(import.meta.dirname, '../compiler-wasm/target/wasm32-unknown-unknown');
const WASM = process.env.WTSC_WASM ? resolve(process.env.WTSC_WASM) : ['small', 'release'].map((p) => join(HERE, p, 'wtsc_wasm.wasm')).find((f) => existsSync(f));

class Uri {
  constructor(scheme, authority, path) { Object.assign(this, { scheme, authority, path }); }
  static from({ scheme, authority = '', path = '/' }) { return new Uri(scheme, authority, path); }
  static parse(text) { const m = /^([\w-]+):\/\/([^/]*)(\/.*)?$/.exec(text); return new Uri(m[1], m[2], decodeURIComponent(m[3] ?? '/')); }
  static file(path) { const p = path.replaceAll('\\', '/'); return new Uri('file', '', p.startsWith('/') ? p : `/${p}`); }
  static joinPath(base, ...parts) { return new Uri(base.scheme, base.authority, [base.path.replace(/\/$/, ''), ...parts].join('/')); }
  get fsPath() { return /^\/[A-Za-z]:/.test(this.path) ? this.path.slice(1) : this.path; }
  toString() { return `${this.scheme}://${this.authority}${this.path}`; }
}
class Position { constructor(line, character) { Object.assign(this, { line, character }); } }
class Range { constructor(a, b, c, d) { if (a instanceof Position) Object.assign(this, { start: a, end: b }); else Object.assign(this, { start: new Position(a, b), end: new Position(c, d) }); } }

/** A VS Code with [documents] open, the folder [folder] and the files of [disk] (a uri's text: its bytes), and what it was shown. */
function editor({ folder, documents, disk, settings = {}, listed = () => true }) {
  const events = {}, providers = {}, shown = new Map(), log = [];
  const on = (name) => (f) => { (events[name] ??= []).push(f); return { dispose() {} }; };
  const fire = (name, value) => { for (const f of events[name] ?? []) f(value); };
  const document = (uri, text, version = 1) => ({
    uri, version, languageId: 'wts', getText: () => text, lineCount: text.split('\n').length,
    lineAt: (n) => ({ range: { end: new Position(n, text.split('\n')[n].length) } }), getWordRangeAtPosition: () => undefined,
  });
  const vscode = {
    Uri, Position, Range,
    Location: class { constructor(uri, range) { Object.assign(this, { uri, range }); } },
    Hover: class { constructor(contents, range) { Object.assign(this, { contents, range }); } },
    MarkdownString: class { constructor(value) { this.value = value; } },
    Diagnostic: class { constructor(range, message, severity) { Object.assign(this, { range, message, severity }); } },
    DiagnosticSeverity: { Error: 0 },
    CompletionItem: class { constructor(label, kind) { Object.assign(this, { label, kind }); } },
    SymbolInformation: class { constructor(name, kind, containerName, location) { Object.assign(this, { name, kind, containerName, location }); } },
    languages: {
      createDiagnosticCollection: () => ({ set: (uri, list) => shown.set(uri.toString(), list), delete: (uri) => shown.delete(uri.toString()), clear: () => shown.clear(), dispose() {} }),
      ...Object.fromEntries(['Hover', 'Definition', 'Reference', 'CompletionItem', 'DocumentSymbol'].map((k) => [`register${k}Provider`, (_, p) => { providers[k] = p; return { dispose() {} }; }])),
    },
    window: { createOutputChannel: () => ({ append: (t) => log.push(t), appendLine: (t) => log.push(t), dispose() {} }) },
    commands: { registerCommand: () => ({ dispose() {} }) },
    workspace: {
      workspaceFolders: [{ uri: folder }],
      textDocuments: documents.map(([uri, text]) => document(uri, text)),
      getConfiguration: () => ({ get: (name) => settings[name] }),
      findFiles: async () => [...disk.keys()].filter((k) => k.endsWith('.wts') && listed(k)).map((k) => Uri.parse(k)),
      fs: { readFile: async (uri) => { const bytes = disk.get(uri.toString()); if (!bytes) throw new Error(`no ${uri}`); return new Uint8Array(bytes); } },
      createFileSystemWatcher: () => ({ onDidCreate: on('create'), onDidChange: on('change'), onDidDelete: on('delete'), dispose() {} }),
      onDidChangeTextDocument: on('changed'), onDidOpenTextDocument: on('opened'), onDidSaveTextDocument: on('saved'), onDidCloseTextDocument: on('closed'), onDidChangeConfiguration: on('settings'),
    },
  };
  const change = (uri, text, version) => {
    const d = document(uri, text, version);
    vscode.workspace.textDocuments = vscode.workspace.textDocuments.map((t) => (t.uri.toString() === uri.toString() ? d : t));
    fire('changed', { document: d, contentChanges: [{ text }] });
  };
  const until = async (look, what) => {
    for (let i = 0; i < 600; i++) { const found = look(); if (found) return found; await new Promise((done) => setTimeout(done, 50)); }
    throw new Error(`${what}: nothing came; shown ${JSON.stringify([...shown])}; said ${log.join('')}`);
  };
  return { vscode, shown, providers, log, fire, change, until, document };
}

/** A web worker: [file] in a context of its own, with its messages passed as a browser passes them. */
function workers(made) {
  return class Worker {
    constructor(url) {
      const file = Uri.parse(url).fsPath;
      const self = { postMessage: (data) => setImmediate(() => this.onmessage?.({ data: structuredClone(data) })) };
      const context = vm.createContext({ self, WebAssembly, TextEncoder, TextDecoder, setTimeout, clearTimeout, console, structuredClone, Promise, Uint8Array });
      vm.runInContext(readFileSync(file, 'utf8'), context, { filename: file });
      Object.assign(this, { self, context });
      made.push(this);
    }
    postMessage(data) { setImmediate(() => this.self.onmessage?.({ data: structuredClone(data) })); }
    terminate() { this.terminated = true; }
  };
}

/** extension.js, as VS Code loads it. */
function machine(vscode) {
  const file = join(EDITOR, 'extension.js'), require = createRequire(file), module = { exports: {} };
  new Function('require', 'exports', 'module', '__dirname', readFileSync(file, 'utf8'))((name) => (name === 'vscode' ? vscode : require(name)), module.exports, module, EDITOR);
  return module.exports;
}
/** What was shown for a file of the disk, whose drive one writes C: and another c:. */
const shownIn = (e) => {
  const key = (u) => decodeURIComponent(u.toString()).toLowerCase();
  return (u) => [...e.shown].find(([k]) => key(k) === key(u))?.[1];
};

const lines = { a: "import { h } from './b';\nimport { k } from './c';\nexport function run(): f64 { return h(1) + k(); }\n", b: 'export function h(x: i32): f64 { return x + 1.5; }\n', c: 'export function k(): f64 { return 2.0; }\n' };

test('VS Code for the Web: the server in a web worker shows what is wrong in the file it is in, hovers, follows a change, asks for a missed file', { skip: skip || (!WASM && 'the Wasm module is not built') }, async () => {
  const packed = spawnSync(process.execPath, [join(EDITOR, 'pack-web.mjs'), WASM], { encoding: 'utf8' });
  assert.equal(packed.status, 0, packed.stderr);
  const folder = Uri.parse('vscode-vfs://github/owner/repo');
  const uri = (name) => Uri.parse(`vscode-vfs://github/owner/repo/${name}.wts`);
  const disk = new Map(Object.entries(lines).map(([n, t]) => [uri(n).toString(), Buffer.from(t)]));
  disk.set(Uri.file(join(EDITOR, 'dist/wtsc_wasm.wasm')).toString(), readFileSync(join(EDITOR, 'dist/wtsc_wasm.wasm')));
  // c.wts is not among the files found at the start: the server asks for it
  const e = editor({ folder, documents: [[uri('a'), lines.a]], disk, listed: (k) => !k.endsWith('/c.wts') });
  const made = [];
  globalThis.Worker = workers(made);
  const module = { exports: {} };
  new Function('require', 'exports', 'module', readFileSync(join(EDITOR, 'dist/web.js'), 'utf8'))((name) => { assert.equal(name, 'vscode'); return e.vscode; }, module.exports, module);
  module.exports.activate({ extensionUri: Uri.file(EDITOR), subscriptions: [] });
  const there = await e.until(() => e.shown.get(uri('b').toString())?.length && e.shown.get(uri('b').toString()), 'what is wrong in b.wts');
  assert.match(there[0].message, /1\.5 is no i32/);
  assert.equal(there[0].range.start.line, 0);
  assert.deepEqual(e.shown.get(uri('a').toString()), [], 'a.wts: c.wts was given when it was asked for');
  const hover = await e.providers.Hover.provideHover(e.vscode.workspace.textDocuments[0], new Position(2, 36));
  assert.match(hover.contents.value, /function h\(x: i32\): f64/);
  const to = await e.providers.Definition.provideDefinition(e.vscode.workspace.textDocuments[0], new Position(2, 36));
  assert.equal(to.uri.toString(), uri('b').toString());
  e.change(uri('a'), lines.a.replace('h(1)', 'h(true)'), 2);
  const now = await e.until(() => e.shown.get(uri('a').toString())?.length && e.shown.get(uri('a').toString()), 'what is wrong after the change');
  assert.equal(now[0].range.start.line, 2);
  // a fault of the compiler stops the instance: here a real trap (a read outside its memory) in the next call. The question that met
  // it is answered with an error, the server starts again with the files and the documents as they are, and answers the next one.
  vm.runInContext('{ const broken = server; server.message = () => broken.x.wtsc_file(0xfffffff0, 64, 0, 0); }', made[0].context);
  e.shown.clear();
  assert.equal(await e.providers.Hover.provideHover(e.vscode.workspace.textDocuments[0], new Position(2, 36)), null);
  assert.ok(e.log.some((t) => /the compiler failed \(.*out of bounds.*\); the server starts again/i.test(t)), e.log.join(''));
  const again = await e.until(() => e.shown.get(uri('a').toString())?.length && e.shown.get(uri('a').toString()), 'what is wrong, told again after the start');
  assert.equal(again[0].range.start.line, 2, 'of the text as it was changed, not as it lies');
  assert.ok(e.shown.get(uri('b').toString())?.length, 'and in b.wts');
  e.change(uri('a'), lines.a, 3);
  await e.until(() => e.shown.get(uri('a').toString())?.length === 0, 'the change after the start is looked at');
  assert.match((await e.providers.Hover.provideHover(e.vscode.workspace.textDocuments[0], new Position(2, 36))).contents.value, /function h\(x: i32\): f64/);
  module.exports.deactivate();
  delete globalThis.Worker;
  assert.equal(made.length, 1);
});

test('VS Code on a machine: extension.js starts wtsc lsp and shows what is wrong in the file it is in, and hovers', { skip }, async () => {
  const folder = resolve(OUT, 'vscode_desktop');
  mkdirSync(folder, { recursive: true });
  for (const [n, t] of Object.entries(lines)) writeFileSync(join(folder, `${n}.wts`), t);
  const uri = (name) => Uri.file(join(folder, `${name}.wts`));
  const e = editor({ folder: Uri.file(folder), documents: [[uri('a'), lines.a]], disk: new Map(), settings: { wtsc: BIN } });
  const extension = machine(e.vscode);
  assert.equal(extension.activate({ extensionUri: Uri.file(EDITOR), subscriptions: [] }).server, 'wtsc');
  // a file that is opened, and a question, while the server starts: it takes nothing before `initialized`, and ended at this once
  e.fire('opened', e.vscode.workspace.textDocuments[0]);
  const early = e.providers.Hover.provideHover(e.vscode.workspace.textDocuments[0], new Position(2, 36));
  const find = shownIn(e);
  const there = await e.until(() => find(uri('b'))?.length && find(uri('b')), 'what is wrong in b.wts');
  assert.match(there[0].message, /1\.5 is no i32/);
  const hover = await e.providers.Hover.provideHover(e.vscode.workspace.textDocuments[0], new Position(2, 36));
  assert.match(hover.contents.value, /function h\(x: i32\): f64/);
  assert.match((await early).contents.value, /function h\(x: i32\): f64/, 'what was asked while it started');
  extension.deactivate();
});

test('VS Code on a machine without wtsc: the Wasm server of the extension answers, for files of the disk', { skip: !WASM && 'the Wasm module is not built' }, async () => {
  const packed = spawnSync(process.execPath, [join(EDITOR, 'pack-web.mjs'), WASM], { encoding: 'utf8' });
  assert.equal(packed.status, 0, packed.stderr);
  const folder = resolve(OUT, 'vscode_alone');
  mkdirSync(folder, { recursive: true });
  for (const [n, t] of Object.entries(lines)) writeFileSync(join(folder, `${n}.wts`), t);
  const uri = (name) => Uri.file(join(folder, `${name}.wts`));
  // the files as VS Code reads them; c.wts is not among those found at the start
  const disk = { get: (k) => { try { return readFileSync(Uri.parse(k).fsPath); } catch { return undefined; } }, keys: () => ['a', 'b'].map((n) => uri(n).toString()) };
  const e = editor({ folder: Uri.file(folder), documents: [[uri('a'), lines.a]], disk, settings: { wtsc: 'wtsc' } });
  const PATH = process.env.PATH;
  process.env.PATH = folder;
  const extension = machine(e.vscode);
  try {
    assert.equal(extension.activate({ extensionUri: Uri.file(EDITOR), subscriptions: [] }).server, 'wasm');
    assert.match(e.log.join(''), /wtsc is not on the PATH: the server that comes with the extension answers/);
    const find = shownIn(e);
    const there = await e.until(() => find(uri('b'))?.length && find(uri('b')), 'what is wrong in b.wts');
    assert.match(there[0].message, /1\.5 is no i32/);
    assert.deepEqual(find(uri('a')), [], 'a.wts: c.wts was given when it was asked for');
    const hover = await e.providers.Hover.provideHover(e.vscode.workspace.textDocuments[0], new Position(2, 36));
    assert.match(hover.contents.value, /function h\(x: i32\): f64/);
    const to = await e.providers.Definition.provideDefinition(e.vscode.workspace.textDocuments[0], new Position(2, 36));
    assert.equal(resolve(to.uri.fsPath).toLowerCase(), join(folder, 'b.wts').toLowerCase());
  } finally {
    process.env.PATH = PATH;
    extension.deactivate();
  }
});

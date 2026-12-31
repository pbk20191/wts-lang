// The language server of the browser (../compiler-wasm: the compiler's lsp_core.rs in a Wasm module) says what `wtsc lsp` says: the
// same conversation is held with both, and each message of the one is the message of the other, the folder of the files aside
// (the Wasm module has paths of its own: /D/a for D:\a, and std at /std). Without the module built (cargo build --profile small
// --target wasm32-unknown-unknown in compiler-wasm, or env WTSC_WASM) it is skipped.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import { BIN, OUT, STD, SUBSET_EXT, skip } from './helpers.mjs';
import { WtsServer, virtual } from '../compiler-wasm/server.mjs';

const HERE = resolve(import.meta.dirname, '../compiler-wasm/target/wasm32-unknown-unknown');
const WASM = process.env.WTSC_WASM ? resolve(process.env.WTSC_WASM) : ['small', 'release'].map((p) => join(HERE, p, 'wtsc_wasm.wasm')).find((f) => existsSync(f));
const absent = skip || (!WASM && 'the Wasm module is not built: cargo build --profile small --target wasm32-unknown-unknown in compiler-wasm');

/** `wtsc lsp` and what it has sent. */
function native() {
  const child = spawn(BIN, ['lsp'], { stdio: ['pipe', 'pipe', 'inherit'] });
  let bytes = Buffer.alloc(0), waiting = [];
  const got = [];
  child.stdout.on('data', (chunk) => {
    bytes = Buffer.concat([bytes, chunk]);
    for (;;) {
      const head = bytes.indexOf('\r\n\r\n');
      if (head < 0) return;
      const length = Number(/Content-Length: (\d+)/i.exec(bytes.subarray(0, head).toString())[1]);
      if (bytes.length < head + 4 + length) return;
      got.push(JSON.parse(bytes.subarray(head + 4, head + 4 + length).toString()));
      bytes = bytes.subarray(head + 4 + length);
      waiting = waiting.filter((look) => !look());
    }
  });
  const send = (message) => { const text = JSON.stringify({ jsonrpc: '2.0', ...message }); child.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`); };
  const next = (is) => new Promise((done, failed) => {
    const timer = setTimeout(() => failed(new Error(`nothing came: ${JSON.stringify(got)}`)), 60000);
    const look = () => { const i = got.findIndex(is); if (i < 0) return false; clearTimeout(timer); done(got.splice(i, 1)[0]); return true; };
    if (!look()) waiting.push(look);
  });
  return { send, next, left: got, kill: () => child.kill() };
}

/** Every string in [value] with the folders of [forms] written as their names. */
function plain(value, forms) {
  if (typeof value === 'string') {
    // a uri as the path it names: the servers write theirs each in its own way (file:///D:/a, file:///D/a, %XX)
    let s = value.startsWith('file://') ? decodeURIComponent(value.slice('file://'.length)).replace(/^\/([A-Za-z]:)/, '$1') : value;
    for (const [from, to] of forms) s = s.split(from).join(to);
    return s.replaceAll('%5C', '/').replaceAll('\\', '/');
  }
  if (Array.isArray(value)) return value.map((v) => plain(v, forms));
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, plain(v, forms)]));
  return value;
}

/** What a message is, to find the other server's: the answer to a question by its number, what is shown by the file. */
const what = (m) => (m.id !== undefined ? `id ${m.id}` : `${m.method} ${(m.params?.uri ?? '').toLowerCase()}`);

test('lsp of the browser: each message is that of wtsc lsp, in a conversation with refusals, hover, completion, references, the outline', { skip: absent }, async (t) => {
  const folder = resolve(OUT, 'wasm_lsp');
  mkdirSync(folder, { recursive: true });
  const file = (name, text) => { const path = join(folder, `${name}${SUBSET_EXT}`); writeFileSync(path, text); return path; };
  const part = file('lib', 'export enum Side { Left, Right }\nexport @open class Unit extends VObject { x: f64 = 0.0; @open name(): i32 { return 1; } static made: i32 = 0; }\nexport class Tank extends Unit { fuel: f64 = 9.0; override name(): i32 { return 2; } }\nexport function drive(t: Tank, far: f64): f64 { t.fuel -= far; return t.fuel; }\n');
  const text = (line) => `import { Tank, Side, drive } from './lib';\nexport function run(count: i32): f64 {\n  const tank = new Tank();\n  ${line}\n  return drive(tank, 1.0) + tank.fuel;\n}\n`;
  const main = file('typed', text(''));
  file('broken', 'export function h(x: i32): f64 { return x + 1.5; }\n');
  const whole = file('whole', "import { h } from './broken';\nimport { List } from 'std/list';\nexport function k(): f64 { const l = new List<i32>(); l.push(1); return h(l.length); }\n");
  const nul = file('null', 'class A { next: A | null = null; v: i32 = 0; }\nexport function f(a: A): i32 { return a.next.v; }\n');

  // the native server's uris are those of the files; the Wasm module's, those of its paths
  const uri = { native: (p) => pathToFileURL(p).href, wasm: (p) => `file://${virtual(p)}` };
  let id = 10;
  const open = (p) => (side) => ({ method: 'textDocument/didOpen', params: { textDocument: { uri: uri[side](p), languageId: 'wts', version: 1, text: readFileSync(p, 'utf8') } } });
  const change = (line) => (side) => ({ method: 'textDocument/didChange', params: { textDocument: { uri: uri[side](main), version: ++id }, contentChanges: [{ text: text(line) }] } });
  const ask = (method, params, p = main) => { const mine = ++id; return (side) => ({ id: mine, method: `textDocument/${method}`, params: { textDocument: { uri: uri[side](p) }, ...params } }); };
  const at = (line, column) => ({ position: { line, character: column } });
  const fuel = text('').split('\n')[4].lastIndexOf('fuel');
  /** Each step: what is sent, and whether a run waits after it, for the moment after the last key. */
  const steps = [
    [[() => ({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } })]],
    [[() => ({ method: 'initialized', params: {} }), open(main)]],
    [[change('const a: i32 = 1;'), change('const b: i32 = 1.'), change('const c: i32 = 1.5;')], true],
    [[change('tank.'), ask('completion', at(3, 7))], true],
    [[change('const s = Side.;'), ask('completion', at(3, 2 + 'const s = Side.'.length))], true],
    [[change('co'), ask('completion', at(3, 4))], true],
    [[change('const mine = tank.name();'), ask('hover', at(3, 9)), ask('hover', at(3, 21)), ask('definition', at(3, 21))], true],
    [[ask('references', { ...at(4, fuel), context: { includeDeclaration: true } }), ask('references', { ...at(4, fuel), context: { includeDeclaration: false } })]],
    [[ask('documentSymbol', {}, part)]],
    [[() => ({ method: 'textDocument/didSave', params: { textDocument: { uri: uri.native(main) } } })]],
    [[open(whole), ask('hover', at(2, 'export function k(): f64 { const l = new '.length), whole)]],
    [[open(nul)]],
    [[() => ({ id: 3, method: 'textDocument/rename', params: {} })]],
    [[(side) => ({ method: 'textDocument/didClose', params: { textDocument: { uri: uri[side](main) } } }), ask('hover', at(4, fuel))]],
  ];
  // didSave: the uri of the side
  steps[9][0] = [(side) => ({ method: 'textDocument/didSave', params: { textDocument: { uri: uri[side](main) } } })];

  const server = await WtsServer.start(readFileSync(WASM));
  for (const name of readdirSync(folder)) server.file(virtual(join(folder, name)), readFileSync(join(folder, name)));
  const s = native();
  t.after(() => s.kill());
  const forms = {
    native: [[folder, '<here>'], [folder.replaceAll('\\', '/'), '<here>'], [STD, '<std>'], [STD.replaceAll('\\', '/'), '<std>']],
    wasm: [[virtual(folder), '<here>'], ['/std/', '<std>/']],
  };
  let compared = 0;
  for (const [messages, waits] of steps) {
    const said = [];
    for (const make of messages) {
      said.push(...server.message(make('wasm')));
      s.send(make('native'));
    }
    assert.equal(server.waiting, Boolean(waits), 'a run waits after a change, and only then');
    if (waits) said.push(...server.tick());
    assert.deepEqual(server.missing(), [], 'every file a build read was given');
    for (const one of said) {
      const key = what(plain(one, forms.wasm));
      const other = await s.next((m) => what(plain(m, forms.native)) === key);
      const [a, b] = [plain(other, forms.native), plain(one, forms.wasm)];
      delete a.jsonrpc;
      delete b.jsonrpc;
      assert.deepEqual(b, a, key);
      compared++;
    }
  }
  assert.ok(compared >= 20, `${compared} messages`);
  await new Promise((done) => setTimeout(done, 500));
  assert.deepEqual(s.left, [], 'the native server said no more');
});

test('compiler of the browser: the module is that of wtsc, byte for byte', { skip: absent }, async () => {
  const fixture = resolve(import.meta.dirname, 'fixtures/ui.wts');
  const server = await WtsServer.start(readFileSync(WASM));
  server.file(virtual(fixture), readFileSync(fixture));
  const made = server.compile([virtual(fixture)]);
  assert.ok(made.ok, made.text.slice(0, 400));
  const { spawnSync } = await import('node:child_process');
  const wtsc = spawnSync(BIN, [fixture], { encoding: 'utf8', maxBuffer: 1 << 28, cwd: dirname(fixture) });
  assert.equal(wtsc.status, 0, wtsc.stderr);
  assert.equal(made.text, wtsc.stdout);
});

// wtsc lsp (../compiler/src/lsp.rs): over stdin and stdout, a file that is opened or saved gets what the compiler refuses in it, at
// its place in the .wts file.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { BIN, OUT, SUBSET_EXT, lang } from './helpers.mjs';

/** A server and what it has sent: the messages are `Content-Length: n\r\n\r\n` and n bytes of JSON. */
function server(args = []) {
  const child = spawn(BIN, ['lsp', ...args], { stdio: ['pipe', 'pipe', 'inherit'] });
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
  /** The first message, of those not taken yet, that [is] holds of. */
  const next = (is) => new Promise((done, failed) => {
    const timer = setTimeout(() => failed(new Error(`nothing came: ${JSON.stringify(got)}`)), 60000);
    const look = () => { const i = got.findIndex(is); if (i < 0) return false; clearTimeout(timer); done(got.splice(i, 1)[0]); return true; };
    if (!look()) waiting.push(look);
  });
  const told = (uri) => next((m) => m.method === 'textDocument/publishDiagnostics' && decodeURIComponent(m.params.uri) === decodeURIComponent(uri)).then((m) => m.params.diagnostics);
  const closed = new Promise((done) => child.on('exit', done));
  return { send, next, told, closed, kill: () => child.kill() };
}

const file = (name, text) => { const path = resolve(OUT, `${name}${SUBSET_EXT}`); writeFileSync(path, text); return { path, uri: pathToFileURL(path).href }; };
const open = (s, f) => s.send({ method: 'textDocument/didOpen', params: { textDocument: { uri: f.uri, languageId: 'wts', version: 1, text: readFileSync(f.path, 'utf8') } } });

lang('lsp: a refusal is shown at its place when the file is opened, and taken away when it is saved without it', async (t) => {
  const s = server();
  t.after(() => s.kill());
  s.send({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } });
  const started = await s.next((m) => m.id === 1);
  assert.deepEqual(started.result.capabilities.textDocumentSync, { openClose: true, change: 1, save: true });
  s.send({ method: 'initialized', params: {} });
  const bad = file('lsp_bad', 'export function f(a: i32): i32 { return a; }\nexport function g(x: number): void {}\n');
  open(s, bad);
  const [one, ...more] = await s.told(bad.uri);
  assert.equal(more.length, 0);
  assert.equal(one.source, 'wtsc');
  assert.equal(one.severity, 1);
  assert.match(one.message, /^`number` is not in the subset: i32 or f64/);
  assert.equal(one.range.start.line, 1);
  assert.equal(one.range.start.character, 'export function g(x: '.length);
  writeFileSync(bad.path, 'export function g(x: i32): void {}\n');
  s.send({ method: 'textDocument/didSave', params: { textDocument: { uri: bad.uri } } });
  assert.deepEqual(await s.told(bad.uri), []);
  // what is wrong in a file that it imports is shown there
  file('lsp_part', 'export function h(x: i32): f64 { return x + 1.5; }\n');
  const whole = file('lsp_whole', "import { h } from './lsp_part';\nexport function k(): f64 { return h(1); }\n");
  open(s, whole);
  assert.deepEqual(await s.told(whole.uri), []);
  const there = await s.told(pathToFileURL(resolve(OUT, `lsp_part${SUBSET_EXT}`)).href.replace(/^file:\/\/\/([A-Za-z]):/, (_, d) => `file:///${d}:`));
  assert.match(there[0].message, /1\.5 is no i32/);
  s.send({ id: 2, method: 'textDocument/rename', params: {} });
  assert.equal((await s.next((m) => m.id === 2)).error.code, -32601);
  s.send({ id: 3, method: 'shutdown' });
  await s.next((m) => m.id === 3);
  s.send({ method: 'exit' });
  assert.equal(await s.closed, 0);
});

lang('lsp: what the null flow refuses is shown at its place in the .wts file', async (t) => {
  const s = server();
  t.after(() => s.kill());
  s.send({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } });
  await s.next((m) => m.id === 1);
  s.send({ method: 'initialized', params: {} });
  const f = file('lsp_null', 'class A { next: A | null = null; v: i32 = 0; }\nexport function f(a: A): i32 { return a.next.v; }\n');
  open(s, f);
  const list = await s.told(f.uri);
  assert.equal(list.length, 1, JSON.stringify(list));
  assert.equal(list[0].source, 'wtsc');
  assert.match(list[0].message, /a\.next may be null/);
  assert.deepEqual(list[0].range.start, { line: 1, character: 'export function f(a: A): i32 { return '.length });
  s.send({ id: 2, method: 'shutdown' });
  await s.next((m) => m.id === 2);
  s.send({ method: 'exit' });
  assert.equal(await s.closed, 0);
});

lang('lsp: hover says what a name is, with its type here and in Wasm; definition says where it is declared, in another file too', async (t) => {
  const s = server();
  t.after(() => s.kill());
  s.send({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } });
  const { capabilities } = (await s.next((m) => m.id === 1)).result;
  assert.deepEqual([capabilities.hoverProvider, capabilities.definitionProvider], [true, true]);
  s.send({ method: 'initialized', params: {} });
  const part = file('lsp_mote', '/** A speck of dust. */\nexport class Mote {\n  size: f64 = 1.5;\n  next: Mote | null = null;\n  grow<T>(by: f64, x: T): T { this.size += by; return x; }\n}\n');
  const lines = ["import { Mote } from './lsp_mote';", 'export function run(speed: i32): f64 {', '  const mote = new Mote();', '  const n = mote.next;', '  if (n !== null) { const speed = n.size; return speed; }', '  return mote.size + mote.grow(1.0, 2.0) + f64(speed);', '}'];
  const main = file('lsp_main', lines.join('\n'));
  open(s, main);
  let id = 10;
  const ask = async (method, line, word, nth = 0) => {
    let character = -1; for (let i = 0; i <= nth; i++) character = lines[line].indexOf(word, character + 1);
    const mine = ++id;
    s.send({ id: mine, method: `textDocument/${method}`, params: { textDocument: { uri: main.uri }, position: { line, character } } });
    return (await s.next((m) => m.id === mine)).result;
  };
  const hover = async (...at) => (await ask('hover', ...at))?.contents.value ?? null;
  assert.match(await hover(2, 'Mote'), /class Mote\n```\n\nA speck of dust\./);
  assert.match(await hover(2, 'mote'), /const mote: Mote {2}\/\/ \(ref \$Mote\)/);
  assert.match(await hover(3, 'n '), /const n: Mote \| null {2}\/\/ \(ref null \$Mote\)/);
  assert.match(await hover(4, 'n.'), /\bn: Mote\b(?! \|)/, 'known not to be null here');
  assert.match(await hover(5, 'size'), /Mote\.size: f64/);
  assert.match(await hover(5, 'grow'), /Mote\.grow<T>\(by: f64, x: T\): T/);
  assert.match(await hover(1, 'speed'), /\(parameter\) speed: i32/);
  assert.equal(await hover(6, '}'), null);
  // the inner of two of one name, and the outer
  assert.deepEqual((await ask('definition', 4, 'speed', 1)).range.start, { line: 4, character: lines[4].indexOf('speed') });
  assert.deepEqual((await ask('definition', 5, 'speed')).range.start, { line: 1, character: lines[1].indexOf('speed') });
  const there = await ask('definition', 5, 'size');
  assert.deepEqual([there.uri.toLowerCase().endsWith(`lsp_mote${SUBSET_EXT}`), there.range.start], [true, { line: 2, character: 2 }]);
  // after a save it is asked anew
  lines[3] = '  const n: Mote | null = null;';
  writeFileSync(main.path, lines.join('\n'));
  s.send({ method: 'textDocument/didSave', params: { textDocument: { uri: main.uri } } });
  assert.match(await hover(3, 'n:'), /const n/);
  s.send({ id: 3, method: 'shutdown' });
  await s.next((m) => m.id === 3);
  s.send({ method: 'exit' });
});

lang('lsp: while one types, before anything is saved: refusals, hover, completion, references, the outline', async (t) => {
  const s = server();
  t.after(() => s.kill());
  s.send({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } });
  await s.next((m) => m.id === 1);
  s.send({ method: 'initialized', params: {} });
  const part = file('lsp_lib', 'export enum Side { Left, Right }\n@open export class Unit extends VObject { x: f64 = 0.0; @open name(): i32 { return 1; } static made: i32 = 0; }\nexport class Tank extends Unit { fuel: f64 = 9.0; override name(): i32 { return 2; } }\nexport function drive(t: Tank, far: f64): f64 { t.fuel -= far; return t.fuel; }\n'.replace('@open export class', 'export @open class'));
  const text = (line) => `import { Tank, Side, drive } from './lsp_lib';\nexport function run(count: i32): f64 {\n  const tank = new Tank();\n  ${line}\n  return drive(tank, 1.0) + tank.fuel;\n}\n`;
  const main = file('lsp_typed', text(''));
  open(s, main);
  assert.deepEqual(await s.told(main.uri), []);
  let id = 10;
  const change = (line) => s.send({ method: 'textDocument/didChange', params: { textDocument: { uri: main.uri, version: ++id }, contentChanges: [{ text: text(line) }] } });
  const ask = async (method, params) => { const mine = ++id; s.send({ id: mine, method: `textDocument/${method}`, params: { textDocument: { uri: main.uri }, ...params } }); return (await s.next((m) => m.id === mine)).result; };
  const list = async (line, column = line.length) => { change(line); return Object.fromEntries((await ask('completion', { position: { line: 3, character: 2 + column } }) ?? []).map((i) => [i.label, i.detail])); };
  // three changes one after another are looked at once, a moment after the last
  change('const a: i32 = 1;'); change('const b: i32 = 1.'); change('const c: i32 = 1.5;');
  const [bad, ...more] = await s.told(main.uri);
  assert.equal(more.length, 0);
  assert.match(bad.message, /1\.5/);
  assert.equal(bad.range.start.line, 3);
  assert.equal(readFileSync(main.path, 'utf8'), text(''), 'the file on the disk is not touched');
  const tank = await list('tank.');
  assert.deepEqual(Object.keys(tank).sort(), ['fuel', 'name', 'x'], 'its own and those of its base, no static');
  assert.match(tank.fuel, /Tank\.fuel: f64/);
  assert.deepEqual(Object.keys(await list('tank.fu')).sort(), ['fuel', 'name', 'x']);
  assert.deepEqual(Object.keys(await list('const s = Side.;', 'const s = Side.'.length)).sort(), ['Left', 'Right']);
  const names = await list('co');
  for (const n of ['count', 'tank', 'Tank', 'drive', 'load_i32', 'i32x4']) assert.ok(n in names, n);
  assert.match(names.count, /count: i32/);
  assert.ok(!('Unit' in names), 'not imported here');
  assert.match((await list('i32x4.')).splat, /splat\(.*\): v128/);
  // hover is of what is typed
  change('const mine = tank.name();');
  assert.match((await ask('hover', { position: { line: 3, character: 9 } })).contents.value, /const mine: i32/);
  assert.match((await ask('hover', { position: { line: 3, character: 21 } })).contents.value, /Tank\.name\(\): i32/);
  const uses = await ask('references', { position: { line: 4, character: text('').split('\n')[4].lastIndexOf('fuel') }, context: { includeDeclaration: true } });
  const at = uses.map((u) => `${/lsp_\w+/.exec(u.uri)[0]}:${u.range.start.line}`).sort();
  assert.deepEqual(at, ['lsp_lib:2', 'lsp_lib:3', 'lsp_lib:3', 'lsp_typed:4']);
  assert.equal((await ask('references', { position: { line: 4, character: text('').split('\n')[4].lastIndexOf('fuel') }, context: { includeDeclaration: false } })).length, 3);
  const outline = await ask('documentSymbol', { textDocument: { uri: part.uri } });
  assert.deepEqual(outline.map((o) => `${o.kind} ${o.containerName ?? ''} ${o.name}`), ['10  Side', '5  Unit', '8 Unit x', '6 Unit name', '8 Unit made', '5  Tank', '8 Tank fuel', '6 Tank name', '12  drive']);
  s.send({ id: 3, method: 'shutdown' });
  await s.next((m) => m.id === 3);
  s.send({ method: 'exit' });
});

// wtsc lsp-worker, which the server keeps (main.rs, work): each build says word for word what `wtsc <file>` prints, and its hints are
// those of `wtsc hints`; what one build asked about (a feature) is not asked of the next.
lang('lsp-worker: what each build says is what wtsc prints, and its hints are those of wtsc hints', () => {
  const typo = file('worker_typo', 'export function f(): i32 { const x: i32 = "a"; return x; }\n');
  const side = file('worker_side', 'export function f(): i32 { if ($wts.feature.threads) { const y: i32 = true; return y; } return 1; }\n');
  const good = file('worker_good', 'class Box<T> { v: T; constructor(v: T) { this.v = v; } get(): T { return this.v; } }\nexport function f(): i32 { const b = new Box<i32>(4); return b.get(); }\n');
  const plain = file('worker_plain', 'export function g(): i32 { return 2; }\n');
  // the text of an editor, not saved: wrong where the file is right
  const typed = resolve(OUT, 'worker_typed.txt');
  writeFileSync(typed, 'export function g(): i32 { return "two"; }\n');
  const asks = [
    { check: true, file: typo.path },
    { check: true, file: side.path, hints: [side.path] },
    { check: true, file: plain.path },
    { check: true, file: good.path, hints: [good.path] },
    { check: true, file: plain.path, unsaved: [[plain.path, typed]] },
    { check: false, hints: [good.path, plain.path], every: true },
  ];
  const r = spawnSync(BIN, ['lsp-worker'], { input: asks.map((a) => JSON.stringify(a)).join('\n') + '\n', encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const answers = r.stdout.trim().split('\n').map((l) => JSON.parse(l));
  assert.equal(answers.length, asks.length);
  const cli = (args) => { const c = spawnSync(BIN, args, { encoding: 'utf8' }); return c.status === 0 ? null : c.stderr.trim(); };
  assert.match(answers[0].error, /string given where i32 is needed/);
  assert.equal(answers[0].error.trim(), cli([typo.path]));
  assert.match(answers[1].error, /with --features=\+threads: a side that this build does not take/);
  assert.equal(answers[1].error.trim(), cli([side.path]));
  assert.equal(answers[2].error, null, 'what the build before asked about is not read the other way here');
  assert.equal(answers[3].error, null);
  assert.deepEqual(answers[3].hints, JSON.parse(spawnSync(BIN, ['hints', good.path], { encoding: 'utf8' }).stdout));
  assert.ok(answers[3].hints.some((h) => /Box/.test(h.text ?? '')), 'hints of the build itself');
  assert.equal(answers[4].error.trim(), cli([plain.path, '--unsaved', plain.path, typed]));
  assert.deepEqual(answers[5].hints, JSON.parse(spawnSync(BIN, ['hints', good.path, plain.path, '--every'], { encoding: 'utf8' }).stdout));
});

lang('lsp: hover right after a change is answered from the build of that change', async (t) => {
  const s = server();
  t.after(() => s.kill());
  s.send({ id: 1, method: 'initialize', params: { processId: process.pid, rootUri: null, capabilities: {} } });
  await s.next((m) => m.id === 1);
  s.send({ method: 'initialized', params: {} });
  const f = file('lsp_after', 'export function f(): i32 { return 1; }\n');
  open(s, f);
  assert.deepEqual(await s.told(f.uri), []);
  s.send({ method: 'textDocument/didChange', params: { textDocument: { uri: f.uri, version: 2 }, contentChanges: [{ text: 'export function f(): f64 { const total = 1.5; return total; }\n' }] } });
  assert.deepEqual(await s.told(f.uri), []);
  s.send({ id: 2, method: 'textDocument/hover', params: { textDocument: { uri: f.uri }, position: { line: 0, character: 'export function f(): f64 { const to'.length } } });
  const hover = await s.next((m) => m.id === 2);
  assert.match(hover.result.contents.value, /total: f64/);
  s.send({ id: 3, method: 'shutdown' });
  await s.next((m) => m.id === 3);
  s.send({ method: 'exit' });
});

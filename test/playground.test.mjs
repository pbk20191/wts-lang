// The playground (../playground): its worker (the one of VS Code for the Web, ../editors/vscode/worker.js) builds the files of the
// page to a binary that runs (wtsc_compile, then wtsc_wat), and run.mjs runs it with imports made from its own list. The page
// itself, with Monaco, is tried in a browser by hand.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import vm from 'node:vm';
import { skip } from './helpers.mjs';
import { run } from '../playground/run.mjs';
import { SAMPLE } from '../playground/sample.mjs';

const HERE = resolve(import.meta.dirname, '../compiler-wasm/target/wasm32-unknown-unknown');
const WASM = process.env.WTSC_WASM ? resolve(process.env.WTSC_WASM) : ['small', 'release'].map((p) => join(HERE, p, 'wtsc_wasm.wasm')).find((f) => existsSync(f));

/** The worker in a context of its own, as the page holds it: what it posts, and a way to post to it. */
function worker() {
  const said = [], waiting = [];
  const self = { postMessage: (data) => { said.push(structuredClone(data)); for (const w of waiting.splice(0)) w(); } };
  const context = vm.createContext({ self, WebAssembly, TextEncoder, TextDecoder, setTimeout, clearTimeout, console, structuredClone, Promise, Uint8Array });
  const server = readFileSync(resolve(import.meta.dirname, '../compiler-wasm/server.mjs'), 'utf8').replace(/^export /gm, '');
  vm.runInContext(`${server}\n${readFileSync(resolve(import.meta.dirname, '../editors/vscode/worker.js'), 'utf8')}`, context);
  const post = (data) => self.onmessage({ data: structuredClone(data) });
  const next = async (is) => {
    for (;;) {
      const i = said.findIndex(is);
      if (i >= 0) return said.splice(i, 1)[0];
      await new Promise((done) => { waiting.push(done); setTimeout(done, 50); });
    }
  };
  return { post, next, said };
}

test('playground: the page\'s files are built in the worker and run, strings and std and a function of the page', { skip: skip || (!WASM && 'the Wasm module is not built') }, async () => {
  const w = worker();
  w.post({ type: 'start', wasm: readFileSync(WASM) });
  for (const [name, text] of Object.entries(SAMPLE)) w.post({ type: 'file', path: `/play/${name}`, bytes: text });
  const uri = (name) => `file:///play/${name}`;
  w.post({ type: 'lsp', message: { jsonrpc: '2.0', id: 0, method: 'initialize', params: { capabilities: {}, initializationOptions: { arguments: ['--features=jsStringImports'] } } } });
  for (const [name, text] of Object.entries(SAMPLE)) w.post({ type: 'lsp', message: { jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: { uri: uri(name), languageId: 'wts', version: 1, text } } } });
  const told = await w.next((m) => m.type === 'lsp' && m.messages.some((x) => x.params?.uri === uri('main.wts')));
  assert.deepEqual(told.messages.find((x) => x.params?.uri === uri('main.wts')).params.diagnostics, [], 'the sample has nothing wrong');
  w.post({ type: 'build', id: 7, entries: ['/play/main.wts'] });
  const built = await w.next((m) => m.type === 'built');
  assert.equal(built.id, 7);
  assert.ok(built.ok, built.error);
  assert.match(built.wat, /\(func \$fib/);
  const lines = [];
  const { result } = run(built.bytes, (line) => lines.push(line));
  assert.deepEqual(lines, ['Hello, world!', 'Hello, Wasm GC!', 'greeted 2']);
  assert.equal(result, 6765);
  // what is typed and not saved is what is built; what is wrong is said, not run
  w.post({ type: 'lsp', message: { jsonrpc: '2.0', method: 'textDocument/didChange', params: { textDocument: { uri: uri('math.wts'), version: 2 }, contentChanges: [{ text: 'export function fib(n: i32): i32 { return "no"; }\n' }] } } });
  w.post({ type: 'build', id: 8, entries: ['/play/main.wts'] });
  const failed = await w.next((m) => m.type === 'built' && m.id === 8);
  assert.equal(failed.ok, false);
  assert.match(failed.error, /math\.wts:1:/);
});

test('playground: run makes `wasm:js-string` itself where the engine does not give it', { skip: skip || (!WASM && 'the Wasm module is not built') }, async () => {
  const { WtsServer } = await import('../compiler-wasm/server.mjs');
  const server = await WtsServer.start(readFileSync(WASM));
  server.message({ jsonrpc: '2.0', id: 0, method: 'initialize', params: { initializationOptions: { arguments: ['--features=jsStringImports'] } } });
  server.file('/p/a.wts', 'export function main(): i32 { const s = `ab${"c"}`; return s.length; }\n');
  const made = server.compile(['/p/a.wts']);
  assert.ok(made.ok, made.text);
  const binary = server.wat(made.text);
  assert.ok(binary.ok, binary.text);
  // an engine of no builtins: the options are left out, so the module imports wasm:js-string as any other module
  const Module = WebAssembly.Module;
  try {
    WebAssembly.Module = function (bytes) { return new Module(bytes); };
    Object.assign(WebAssembly.Module, { imports: Module.imports, exports: Module.exports });
    assert.equal(run(binary.bytes, () => {}).result, 3);
  } finally {
    WebAssembly.Module = Module;
  }
  assert.equal(run(binary.bytes, () => {}).result, 3);
});

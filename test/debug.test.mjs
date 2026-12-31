// What a debugger sees of a module built with -g: the lines of the source, and the variables and fields by their names in it.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { Session } from 'node:inspector';
import { BIN, G, OUT, SUBSET_EXT, lang, opt } from './helpers.mjs';

/** The places of a source map: [byte of the module, line, column], the last two from 0. */
function places(map) {
  const digits = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  let byte = 0, line = 0, column = 0;
  return map.mappings.split(',').flatMap((one) => {
    const v = [];
    let n = 0, shift = 0;
    for (const c of one) { const d = digits.indexOf(c); n |= (d & 31) << shift; if (d & 32) shift += 5; else { v.push(n & 1 ? -(n >> 1) : n >> 1); n = shift = 0; } }
    byte += v[0];
    if (v.length === 1) return [];
    line += v[2]; column += v[3];
    return [[byte, line, column]];
  });
}

/** A debugger in this thread: it holds the module at [byte] and says what it saw there. The session is of this thread
 *  (Session.connect), so its answers and events come at once, inside the pause too; a session of another thread
 *  (connectToMainThread in a Worker) can bring Node down when that thread ends while this one is still paused (an abort in
 *  node::inspector::MainThreadInterface::Post, about one run in twelve on a busy machine). */
function debuggerAt(byte) {
  const s = new Session();
  s.connect();
  const post = (method, params) => { let out, error; s.post(method, params, (e, v) => { error = e; out = v; }); if (error) throw error; return out; };
  const fields = (id) => post('Runtime.getProperties', { objectId: id, ownProperties: true }).result;
  const seen = [];
  s.on('Debugger.scriptParsed', ({ params: p }) => { if (p.url.startsWith('wasm:') && p.sourceMapURL) post('Debugger.setBreakpoint', { location: { scriptId: p.scriptId, lineNumber: 0, columnNumber: byte } }); });
  s.on('Debugger.paused', ({ params: p }) => {
    const { functionName, scopeChain } = p.callFrames[0], out = {};
    for (const v of fields(scopeChain.find((c) => c.type === 'local').object.objectId)) {
      const value = fields(v.value.objectId).find((f) => f.name === 'value').value;
      out[v.name] = value.objectId ? fields(value.objectId).map((f) => f.name) : value.value;
    }
    seen.push({ functionName, out });
    post('Debugger.resume');
  });
  post('Debugger.enable');
  return { seen, end: () => { post('Debugger.disable'); s.disconnect(); } };
}

lang('-g and a source map: a debugger stops at a line of the source, and shows the variables and the fields by their names', () => {
  const at = (name) => resolve(OUT, name);
  writeFileSync(at(`debug${SUBSET_EXT}`), `class Mote { size: f64 = 1.5; count: i32 = 0; }
export function run(speed: i32): i32 {
  const mote = new Mote();
  const total = speed * 2;
  mote.count = total;
  return total + mote.count;
}`);
  const r = spawnSync(BIN, ['build', at(`debug${SUBSET_EXT}`), '-g', '-o', at('debug.wat')], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  opt([at('debug.wat'), ...G, '-g', '-osm', at('debug.map'), '-osu', 'debug.map', '-o', at('debug.wasm')]);
  const [byte] = places(JSON.parse(readFileSync(at('debug.map'), 'utf8'))).find(([, line]) => line === 5);
  // the names cut out: a small module that works, and whole again with the other file behind it, byte for byte
  const cut = spawnSync(BIN, ['split-debug', at('debug.wasm'), '-o', at('small.wasm'), '--debug', at('debug.debug.wasm')], { encoding: 'utf8' });
  assert.equal(cut.status, 0, cut.stderr);
  const [whole, small, debug] = ['debug.wasm', 'small.wasm', 'debug.debug.wasm'].map((n) => readFileSync(at(n)));
  assert.deepEqual(WebAssembly.Module.customSections(new WebAssembly.Module(small), 'name'), []);
  assert.deepEqual(WebAssembly.Module.customSections(new WebAssembly.Module(small), 'sourceMappingURL'), []);
  assert.equal(new WebAssembly.Instance(new WebAssembly.Module(small)).exports.run(3), 12);
  assert.equal(WebAssembly.validate(debug), true, 'a module too, of these sections alone');
  assert.ok(Buffer.concat([small, debug.subarray(8)]).equals(whole));
  assert.equal(spawnSync(BIN, ['join-debug', at('small.wasm'), at('debug.debug.wasm'), '-o', at('again.wasm')]).status, 0);
  assert.ok(readFileSync(at('again.wasm')).equals(whole));
  assert.match(spawnSync(BIN, ['split-debug', at('small.wasm'), '-o', at('x.wasm'), '--debug', at('y.wasm')], { encoding: 'utf8' }).stderr, /nothing in it is for a debugger/);
  assert.match(spawnSync(BIN, ['join-debug', at('debug.wasm'), at('debug.debug.wasm'), '-o', at('x.wasm')], { encoding: 'utf8' }).stderr, /has a section (name|sourceMappingURL) already/);
  // the debugger is given the whole that was put together
  const looker = debuggerAt(byte);
  try {
    const g = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('again.wasm')))).exports;
    assert.equal(g.run(3), 12);
  } finally { looker.end(); }
  assert.deepEqual(looker.seen, [{ functionName: '$run', out: { $speed: 3, $mote: ['$size', '$count'], $total: 6 } }]);
});

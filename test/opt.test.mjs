// wtsc opt (compiler/src/opt.rs): wasm-opt through the cache. The same module with the same flags is read back, to the byte, with what
// wasm-opt said; a change of the module, of a flag or of a source map given runs it anew; where the files are is not in the key; a
// flag that reads or writes a file of its own is run as it is; the presets are the features and the passes of docs/language.md 22.
// And the cache of the tests (helpers.mjs opt()) is the same: what a test kept, wtsc opt finds.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { BIN, FIXTURES, G, OPT, OPT_CACHE, OUT, compile, lang, opt, skip } from './helpers.mjs';

let folders = 0;
const folder = () => { const dir = resolve(OUT, `opt-${folders++}`); mkdirSync(dir, { recursive: true }); return dir; };
/** wtsc opt with [args], its cache in [cache]: what it said, and whether the run was found. */
function wtscOpt(args, cache, env = {}) {
  const r = spawnSync(BIN, ['opt', ...args], { maxBuffer: 1 << 28, env: { ...process.env, WASM_OPT: OPT, WTSC_CACHE: cache, WTSC_CACHE_LOG: '1', ...env } });
  if (r.error) throw r.error;
  const stderr = String(r.stderr);
  return { status: r.status, stdout: String(r.stdout), stderr, said: stderr.replace(/^cache: .*\n/gm, ''), found: /^cache: found opt/m.test(stderr), kept: /^cache: kept opt/m.test(stderr) };
}
const plain = (args) => { const r = spawnSync(OPT, args, { maxBuffer: 1 << 28 }); assert.equal(r.status, 0, String(r.stderr)); return String(r.stderr); };
/** The text of ui.wts, built with -g, in [dir]. */
function ui(dir) {
  const source = resolve(dir, 'ui.wts');
  writeFileSync(source, readFileSync(resolve(FIXTURES, 'ui.wts')));
  const r = spawnSync(BIN, ['build', source, '-g', '-o', resolve(dir, 'ui.wat')], { encoding: 'utf8', env: { ...process.env, WTSC_CACHE: 'off' } });
  assert.equal(r.status, 0, r.stderr);
  return resolve(dir, 'ui.wat');
}
const entries = (cache) => (existsSync(resolve(cache, 'v1/opt')) ? readdirSync(resolve(cache, 'v1/opt')) : []);

lang('the same run again is read back: the module and its source map, to the byte, and what wasm-opt said', () => {
  const dir = folder(), cache = resolve(dir, 'cache'), wat = ui(dir);
  const at = (f) => resolve(dir, f);
  const flags = [...G, '-O2', '-g', '-osu', 'ui.map'];
  const warned = plain([wat, ...flags, '-osm', at('plain.map'), '-o', at('plain.wasm')]);
  const first = wtscOpt([wat, ...flags, '-osm', at('a.map'), '-o', at('a.wasm')], cache);
  assert.equal(first.status, 0, first.stderr);
  assert.ok(first.kept && !first.found, first.stderr);
  // elsewhere, under other names: the same entry
  mkdirSync(at('other'));
  const again = wtscOpt([wat, ...flags, '-osm', at('other/b.map'), '-o', at('other/b.wasm')], cache);
  assert.ok(again.found, again.stderr);
  for (const [a, b] of [['plain.wasm', 'a.wasm'], ['plain.wasm', 'other/b.wasm'], ['plain.map', 'a.map'], ['plain.map', 'other/b.map']]) assert.deepEqual(readFileSync(at(b)), readFileSync(at(a)), `${b} is ${a}`);
  assert.equal(again.said, warned, 'what wasm-opt says on stderr is said again');
  assert.equal(entries(cache).length, 1);
  // text out (-S) and what goes to stdout (--metrics)
  plain([wat, ...G, '-O1', '-S', '-o', at('plain.txt')]);
  for (let i = 0; i < 2; i++) {
    const r = wtscOpt([wat, ...G, '-O1', '-S', '--metrics', '-o', at(`t${i}.txt`)], cache);
    assert.equal(r.found, i === 1, r.stderr);
    assert.match(r.stdout, /total/);
    assert.equal(readFileSync(at(`t${i}.txt`), 'utf8'), readFileSync(at('plain.txt'), 'utf8'));
  }
});

lang('a change of the module, of a flag, of their order or of a source map given runs anew', () => {
  const dir = folder(), cache = resolve(dir, 'cache'), wat = ui(dir);
  const at = (f) => resolve(dir, f);
  const run = (args) => { const r = wtscOpt(args, cache); assert.equal(r.status, 0, r.stderr); return r; };
  run([wat, ...G, '-O1', '-o', at('a.wasm')]);
  assert.ok(!run([wat, ...G, '-O2', '-o', at('a.wasm')]).found, 'another level');
  assert.ok(!run([wat, ...G, '-O1', '-O2', '-o', at('a.wasm')]).found, 'one more pass');
  assert.ok(!run([wat, ...G, '-O2', '-O1', '-o', at('a.wasm')]).found, 'the same passes in another order');
  assert.ok(!run([wat, ...G, '-O1', '-S', '-o', at('a.wasm')]).found, 'text, not a binary');
  writeFileSync(wat, readFileSync(wat, 'utf8') + '\n;; one more line\n');
  assert.ok(!run([wat, ...G, '-O1', '-o', at('a.wasm')]).found, 'the module changed');
  assert.ok(run([wat, ...G, '-O1', '-o', at('a.wasm')]).found);
  // a source map given is read: its bytes are in the key
  plain([wat, ...G, '-g', '-osm', at('in.map'), '-o', at('in.wasm')]);
  run([at('in.wasm'), ...G, '-ism', at('in.map'), '-O1', '-osm', at('out.map'), '-o', at('out.wasm')]);
  assert.ok(run([at('in.wasm'), ...G, '-ism', at('in.map'), '-O1', '-osm', at('out.map'), '-o', at('out.wasm')]).found);
  writeFileSync(at('in.map'), readFileSync(at('in.map'), 'utf8').replace('"names":[]', '"names":[ ]'));
  assert.ok(!run([at('in.wasm'), ...G, '-ism', at('in.map'), '-O1', '-osm', at('out.map'), '-o', at('out.wasm')]).found, 'the source map given changed');
});

lang('what wasm-opt refuses is refused, with its words and its end, and nothing is kept', () => {
  const dir = folder(), cache = resolve(dir, 'cache');
  writeFileSync(resolve(dir, 'bad.wat'), '(module (func (result i32)))');
  const r = wtscOpt([resolve(dir, 'bad.wat'), ...G, '-o', resolve(dir, 'bad.wasm')], cache);
  assert.notEqual(r.status, 0);
  assert.match(r.said, /error|Fatal/i);
  assert.equal(entries(cache).length, 0);
  assert.ok(!existsSync(resolve(dir, 'bad.wasm')));
});

lang('a flag that reads or writes a file of its own is run as it is, and kept nowhere', () => {
  const dir = folder(), cache = resolve(dir, 'cache'), wat = ui(dir);
  for (let i = 0; i < 2; i++) {
    const r = wtscOpt([wat, ...G, `--symbolmap=${resolve(dir, `ui${i}.sym`)}`, '-o', resolve(dir, 'ui.wasm')], cache);
    assert.equal(r.status, 0, r.stderr);
    assert.ok(!r.found && !r.kept, r.stderr);
    assert.match(readFileSync(resolve(dir, `ui${i}.sym`), 'utf8'), /^\d+:/m, 'the file is written each time');
  }
  assert.equal(entries(cache).length, 0);
});

lang('--preset dev and release: the features of the build and the passes, the same as wasm-opt with what binaryen-flags prints', () => {
  const dir = folder(), cache = resolve(dir, 'cache'), wat = ui(dir);
  const flags = (preset) => { const r = spawnSync(BIN, ['binaryen-flags', '--features=exceptions', '--preset', preset], { encoding: 'utf8', env: { ...process.env, WTSC_FEATURES: '' } }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim().split(' '); };
  assert.deepEqual(flags('dev').slice(-1), ['-O1']);
  assert.deepEqual(flags('release').slice(-10), ['--closed-world', '--type-unfinalizing', '-O2', '--type-ssa', '--gufa', '-O2', '--type-merging', '-O2', '--type-finalizing', '--reorder-types']);
  assert.ok(flags('release').includes('--enable-exception-handling'), 'the features first');
  assert.match(spawnSync(BIN, ['binaryen-flags', '--preset', 'fast'], { encoding: 'utf8' }).stderr, /dev or release/);
  for (const preset of ['dev', 'release']) {
    plain([wat, ...flags(preset), '-o', resolve(dir, `${preset}.plain.wasm`)]);
    for (let i = 0; i < 2; i++) {
      const r = wtscOpt([wat, '--preset', preset, '--features=exceptions', '-o', resolve(dir, `${preset}.${i}.wasm`)], cache, { WTSC_FEATURES: '' });
      assert.equal(r.status, 0, r.stderr);
      assert.equal(r.found, i === 1, r.stderr);
      assert.deepEqual(readFileSync(resolve(dir, `${preset}.${i}.wasm`)), readFileSync(resolve(dir, `${preset}.plain.wasm`)), preset);
    }
  }
  // the preset written out is the same run as the preset
  assert.ok(wtscOpt([wat, ...flags('dev'), '-o', resolve(dir, 'again.wasm')], cache, { WTSC_FEATURES: '' }).found);
});

lang('several runs of the same at once: each is right, and one whole entry is left; WTSC_CACHE_SIZE and cache clean count the runs', async () => {
  const dir = folder(), cache = resolve(dir, 'cache'), wat = ui(dir);
  plain([wat, ...G, '-O2', '-o', resolve(dir, 'plain.wasm')]);
  const one = (i) => new Promise((done) => {
    const p = spawn(BIN, ['opt', wat, ...G, '-O2', '-o', resolve(dir, `at${i}.wasm`)], { env: { ...process.env, WASM_OPT: OPT, WTSC_CACHE: cache } });
    p.on('close', done);
  });
  assert.deepEqual(await Promise.all([0, 1, 2, 3].map(one)), [0, 0, 0, 0]);
  for (let i = 0; i < 4; i++) assert.deepEqual(readFileSync(resolve(dir, `at${i}.wasm`)), readFileSync(resolve(dir, 'plain.wasm')));
  assert.equal(entries(cache).length, 1);
  assert.deepEqual(readdirSync(resolve(cache, 'v1/tmp')).filter((f) => !/^\d+-\d+-\d+$/.test(f) || existsSync(resolve(cache, 'v1/tmp', f, 'used'))), [], 'nothing half written is left');
  // past the size only the newest stays
  wtscOpt([wat, ...G, '-O1', '-o', resolve(dir, 'b.wasm')], cache, { WTSC_CACHE_SIZE: '1' });
  assert.equal(entries(cache).length, 1);
  const cleaned = spawnSync(BIN, ['cache', 'clean'], { encoding: 'utf8', env: { ...process.env, WTSC_CACHE: cache } });
  assert.match(cleaned.stdout, /taken away, 0 builds, 1 runs of wasm-opt/);
});

test('what opt() of the tests keeps, wtsc opt finds: the two make one key', { skip: skip || (!OPT_CACHE && 'the cache of the tests is off (WTSC_CACHE=off)') }, () => {
  const dir = folder(), source = resolve(dir, 'shared.wts');
  // a module of its own, made of the time, so that it is kept here first
  writeFileSync(source, `export function now(): f64 { return ${Date.now()}.0 + ${process.pid}.0; }\n`);
  writeFileSync(resolve(dir, 'shared.wat'), compile(source));
  const flags = [...G, '-O2', '--pass-arg=string-constants-module@', '-osu', 'x.map'];
  opt([resolve(dir, 'shared.wat'), ...flags, '-o', resolve(dir, 'a.wasm')]);
  const r = wtscOpt([resolve(dir, 'shared.wat'), ...flags, '-o', resolve(dir, 'b.wasm')], resolve(OPT_CACHE, '..'));
  assert.ok(r.found, r.stderr);
  assert.deepEqual(readFileSync(resolve(dir, 'b.wasm')), readFileSync(resolve(dir, 'a.wasm')));
});

// The cache of builds (compiler/src/cache.rs): the same build again is read back, to the byte; a change of any file it reads, of its
// arguments, of the standard library or of a binary of --wasm builds it anew; a build that fails leaves nothing; several at once
// leave one whole entry.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, FIXTURES, G, OUT, STD, SUBSET_EXT, lang, opt } from './helpers.mjs';

const HERE = resolve(import.meta.dirname, '..');
let folders = 0;
/** A folder of its own, with [files] in it. */
function folder(files = {}) {
  const dir = resolve(OUT, `cache-${folders++}`);
  mkdirSync(dir, { recursive: true });
  for (const [name, text] of Object.entries(files)) writeFileSync(resolve(dir, name), text);
  return dir;
}
/** wtsc with [args]: its output, and whether the build was found in the cache. */
// what each test says of the cache, and not what npm test was run with (WTSC_CACHE=off: the runs of wasm-opt of the tests kept nowhere)
const { WTSC_CACHE: _, WTSC_CACHE_SIZE: __, ...outside } = process.env;
function wtsc(args, env = {}, cwd = undefined) {
  const r = spawnSync(BIN, args, { encoding: 'utf8', maxBuffer: 1 << 28, cwd, env: { ...outside, WTSC_CACHE_LOG: '1', ...env } });
  if (r.error) throw r.error;
  return { status: r.status, stdout: r.stdout, stderr: r.stderr, found: /^cache: found/m.test(r.stderr), kept: /^cache: kept/m.test(r.stderr) };
}
/** Builds [entry] with [args] to [name].wat and what is beside it: all of them, as text. */
function build(entry, name, args = [], env = {}) {
  const out = (end) => resolve(OUT, `${name}.${end}`);
  const r = wtsc(['build', entry, ...args, '--codes', out('codes'), '--meta', out('meta'), '--names', out('names'), '-o', out('wat')], env);
  assert.equal(r.status, 0, r.stderr);
  return { found: r.found, kept: r.kept, stderr: r.stderr, all: ['wat', 'codes', 'meta', 'names'].map((e) => readFileSync(out(e), 'utf8')) };
}
const off = { WTSC_CACHE: 'off' };
const entries = (dir, part = 'build') => (existsSync(resolve(dir, '.wts-cache/v1', part)) ? readdirSync(resolve(dir, '.wts-cache/v1', part)) : []);

lang('the same build again is read back, and what it writes is that of a build without the cache, to the byte', () => {
  const sources = readdirSync(FIXTURES).filter((f) => f.endsWith(SUBSET_EXT) && !f.endsWith(`.d${SUBSET_EXT}`));
  const examples = resolve(HERE, 'examples');
  const all = [...sources.map((f) => [FIXTURES, f]), ...readdirSync(examples).map((d) => [resolve(examples, d), `${d}${SUBSET_EXT}`])].filter(([d, f]) => existsSync(resolve(d, f)));
  assert.ok(all.length >= 4, 'the fixtures and the examples');
  for (const [from, file] of all) {
    const dir = folder();
    cpSync(from, dir, { recursive: true, filter: (f) => !f.includes('.wts-cache') });
    const entry = resolve(dir, file);
    for (const args of [[], ['-g', '--export-all']]) {
      const plain = build(entry, 'plain', args, off), again = build(entry, 'again', args, off);
      assert.deepEqual(again.all, plain.all, `${file} ${args}: two builds without the cache write the same`);
      const first = build(entry, 'first', args), second = build(entry, 'second', args);
      assert.ok(!first.found && first.kept, `${file} ${args}: built, and kept\n${first.stderr}`);
      assert.ok(second.found, `${file} ${args}: found the second time\n${second.stderr}`);
      assert.deepEqual(first.all, plain.all, `${file} ${args}: the cache changes nothing of a build`);
      assert.deepEqual(second.all, plain.all, `${file} ${args}: what is read back is what was built`);
    }
  }
});

lang('a change of a file, or of a file that it imports, builds anew; the text as it was before is found again', () => {
  const dir = folder({
    [`main${SUBSET_EXT}`]: `import { a } from './a';\nexport function run(): i32 { return a(); }\n`,
    [`a${SUBSET_EXT}`]: `import { b } from './b';\nexport function a(): i32 { return b() + 1; }\n`,
    [`b${SUBSET_EXT}`]: `export function b(): i32 { return 40; }\n`,
  });
  const main = resolve(dir, `main${SUBSET_EXT}`), b = resolve(dir, `b${SUBSET_EXT}`);
  const before = build(main, 'imp1');
  assert.ok(build(main, 'imp2').found);
  writeFileSync(b, `export function b(): i32 { return 41; }\n`);
  const changed = build(main, 'imp3');
  assert.ok(!changed.found, 'a file two imports away changed');
  assert.match(changed.stderr, /b\.wts changed, which a\.wts imports/);
  assert.notEqual(changed.all[0], before.all[0]);
  assert.deepEqual(changed.all, build(main, 'imp4', [], off).all);
  writeFileSync(b, `export function b(): i32 { return 40; }\n`);
  const back = build(main, 'imp5');
  assert.ok(back.found, 'the build of the texts as they were is kept still');
  assert.deepEqual(back.all, before.all);
  // a file that it now imports and did not before
  writeFileSync(resolve(dir, `c${SUBSET_EXT}`), `export function c(): i32 { return 2; }\n`);
  writeFileSync(b, `import { c } from './c';\nexport function b(): i32 { return 40 + c(); }\n`);
  assert.ok(!build(main, 'imp6').found);
  writeFileSync(resolve(dir, `c${SUBSET_EXT}`), `export function c(): i32 { return 3; }\n`);
  const third = build(main, 'imp7');
  assert.ok(!third.found, 'the new import is a file of the build');
  assert.deepEqual(third.all, build(main, 'imp8', [], off).all);
});

lang('another feature, another value of --define, another working folder where the module names files: built anew', () => {
  const dir = folder({ [`main${SUBSET_EXT}`]: `export function n(): i32 { if ($wts.feature.threads) { return 1; } return $wts.define.N; }\n` });
  const main = resolve(dir, `main${SUBSET_EXT}`);
  const runs = [['--define', 'N=1'], ['--define', 'N=2'], ['--define', 'N=2', '--features=+threads'], ['--define', 'N=2', '-g']];
  const made = runs.map((args, i) => {
    const first = build(main, `flag${i}`, args);
    assert.ok(!first.found, `${args}: not built so before`);
    assert.deepEqual(first.all, build(main, `flagoff${i}`, args, off).all);
    assert.ok(build(main, `flagagain${i}`, args).found, `${args}: found the second time`);
    return first.all[0];
  });
  assert.notEqual(made[0], made[1]);
  assert.ok(build(main, 'flagenv', ['--define', 'N=2'], { WTSC_FEATURES: `${process.env.WTSC_FEATURES},threads` }).found, 'threads in WTSC_FEATURES is --features=+threads');
  // -g names the files from the working folder: another one is another module
  const placed = ['build', main, '--define', 'N=2', '-g', '-o', resolve(OUT, 'flagcwd.wat')];
  const read = () => readFileSync(resolve(OUT, 'flagcwd.wat'), 'utf8');
  assert.equal(wtsc(placed).status, 0);
  assert.ok(wtsc(placed).found, 'from this working folder, the second time');
  const elsewhere = wtsc(placed, {}, dir);
  assert.equal(elsewhere.status, 0, elsewhere.stderr);
  assert.ok(!elsewhere.found, 'from the folder of the file');
  const there = read();
  assert.equal(wtsc(placed, off, dir).status, 0);
  assert.equal(there, read(), 'as a build without the cache from that folder');
});

lang('a change in the standard library, or another folder for it, builds anew', () => {
  const dir = folder({ [`main${SUBSET_EXT}`]: `import { seven } from 'std/mine';\nexport function run(): i32 { return seven(); }\n` });
  const std = resolve(dir, 'std'), other = resolve(dir, 'other');
  for (const to of [std, other]) {
    cpSync(STD, to, { recursive: true });
    writeFileSync(resolve(to, `mine${SUBSET_EXT}`), `export function seven(): i32 { return 7; }\n`);
  }
  const main = resolve(dir, `main${SUBSET_EXT}`);
  const first = build(main, 'std1', [], { WTSC_STD: std });
  assert.ok(build(main, 'std2', [], { WTSC_STD: std }).found);
  assert.ok(!build(main, 'std3', [], { WTSC_STD: other }).found, 'another folder of the library');
  writeFileSync(resolve(std, `mine${SUBSET_EXT}`), `export function seven(): i32 { return 8; }\n`);
  const changed = build(main, 'std4', [], { WTSC_STD: std });
  assert.ok(!changed.found);
  assert.match(changed.stderr, /std\/mine\.wts changed, which main\.wts imports/);
  assert.notEqual(changed.all[0], first.all[0]);
  assert.deepEqual(changed.all, build(main, 'std5', [], { WTSC_STD: std, ...off }).all);
});

lang('another binary of --wasm builds anew', () => {
  const dir = folder();
  const at = (f) => resolve(dir, f);
  const binary = (n) => {
    writeFileSync(at('s.wat'), `(module (func (export "seven") (result i32) (i32.const ${n})))\n`);
    opt([at('s.wat'), ...G, '-o', at('s.wasm')]);
  };
  binary(7);
  const bound = spawnSync(BIN, ['bind', at('s.wasm'), '--module', 's', '-o', at(`s.d${SUBSET_EXT}`)], { encoding: 'utf8' });
  assert.equal(bound.status, 0, bound.stderr);
  writeFileSync(at(`main${SUBSET_EXT}`), `import './s.d';\nimport { seven } from "s";\nexport function run(): i32 { return seven(); }\n`);
  const args = [`--wasm=s=${at('s.wasm')}`];
  build(at(`main${SUBSET_EXT}`), 'wasm1', args);
  assert.ok(build(at(`main${SUBSET_EXT}`), 'wasm2', args).found);
  binary(8);
  const changed = build(at(`main${SUBSET_EXT}`), 'wasm3', args);
  assert.ok(!changed.found, 'the binary is another');
  assert.deepEqual(changed.all, build(at(`main${SUBSET_EXT}`), 'wasm4', args, off).all);
});

lang('a build that fails is not kept, and the one after it is built', () => {
  const dir = folder({ [`main${SUBSET_EXT}`]: `export function f(): i32 { const x: i32 = "a"; return x; }\n` });
  const main = resolve(dir, `main${SUBSET_EXT}`);
  for (let i = 0; i < 2; i++) {
    const r = wtsc(['build', main, '-o', resolve(OUT, 'failed.wat')]);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /string given where i32 is needed/, 'the second time too: the error, not a build');
  }
  assert.deepEqual(entries(dir), []);
  assert.deepEqual(entries(dir, 'index'), []);
  writeFileSync(main, `export function f(): i32 { const x: i32 = 1; return x; }\n`);
  assert.ok(!build(main, 'fixed').found);
  assert.equal(entries(dir).length, 1);
});

lang('several builds of the same at once: each is right, and one whole entry is left', async () => {
  const dir = folder();
  cpSync(resolve(FIXTURES, `generics${SUBSET_EXT}`), resolve(dir, `main${SUBSET_EXT}`));
  const main = resolve(dir, `main${SUBSET_EXT}`);
  const plain = build(main, 'many-plain', [], off).all[0];
  const one = (i) => new Promise((done, failed) => {
    const p = spawn(BIN, ['build', main, '-o', resolve(OUT, `many${i}.wat`)], { env: { ...outside } });
    let err = '';
    p.stderr.on('data', (d) => { err += d; });
    p.on('error', failed);
    p.on('close', (code) => (code === 0 ? done() : failed(new Error(err))));
  });
  await Promise.all([...Array(8).keys()].map(one));
  for (let i = 0; i < 8; i++) assert.equal(readFileSync(resolve(OUT, `many${i}.wat`), 'utf8'), plain, `build ${i}`);
  assert.equal(entries(dir).length, 1);
  assert.deepEqual(entries(dir, 'tmp'), [], 'nothing left aside');
  const after = wtsc(['build', main, '-o', resolve(OUT, 'many-after.wat')]);
  assert.ok(after.found, after.stderr);
  assert.equal(readFileSync(resolve(OUT, 'many-after.wat'), 'utf8'), plain);
});

lang('WTSC_CACHE says where the cache is, or off; WTSC_CACHE_SIZE, how much it holds; wtsc cache clean takes it away', () => {
  const dir = folder({ [`main${SUBSET_EXT}`]: `export function f(): i32 { return 1; }\n` });
  const main = resolve(dir, `main${SUBSET_EXT}`);
  build(main, 'where1', [], off);
  assert.ok(!existsSync(resolve(dir, '.wts-cache')), 'off: nothing written');
  const elsewhere = resolve(dir, 'kept');
  build(main, 'where2', [], { WTSC_CACHE: elsewhere });
  assert.ok(build(main, 'where3', [], { WTSC_CACHE: elsewhere }).found);
  assert.equal(readdirSync(resolve(elsewhere, 'v1/build')).length, 1);
  assert.ok(!existsSync(resolve(dir, '.wts-cache')));
  // what holds more than it may: the build used longest ago goes, never the one just made
  const small = { WTSC_CACHE_SIZE: '1' };
  build(main, 'size1', [], small);
  build(main, 'size2', ['--export-all'], small);
  assert.equal(entries(dir).length, 1);
  assert.ok(!build(main, 'size3', [], small).found, 'the first went');
  // taken away
  const cleaned = wtsc(['cache', 'clean', dir]);
  assert.equal(cleaned.status, 0, cleaned.stderr);
  assert.match(cleaned.stdout, /taken away, 1 builds/);
  assert.ok(!existsSync(resolve(dir, '.wts-cache')));
  assert.match(wtsc(['cache', 'clean', dir]).stdout, /no cache/);
  const there = wtsc(['cache', 'clean'], { WTSC_CACHE: elsewhere });
  assert.equal(there.status, 0, there.stderr);
  assert.ok(existsSync(elsewhere) && !existsSync(resolve(elsewhere, 'v1')), 'a folder of WTSC_CACHE stays, what is ours in it goes');
});

lang('wtsc files --graph: each file and what it imports', () => {
  const dir = folder({
    [`main${SUBSET_EXT}`]: `import { a } from './a';\nimport { b } from './b';\nexport function run(): i32 { return a() + b(); }\n`,
    [`a${SUBSET_EXT}`]: `import { b } from './b';\nexport function a(): i32 { return b(); }\n`,
    [`b${SUBSET_EXT}`]: `export function b(): i32 { return 1; }\n`,
  });
  const r = wtsc(['files', resolve(dir, `main${SUBSET_EXT}`), '--graph']);
  assert.equal(r.status, 0, r.stderr);
  const at = (f) => resolve(dir, `${f}${SUBSET_EXT}`);
  assert.equal(r.stdout.replaceAll('\r', ''), [at('main'), `  ${at('a')}`, `  ${at('b')}`, at('a'), `  ${at('b')}`, at('b'), ''].join('\n'));
});

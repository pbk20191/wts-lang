// The same input makes the same output. Each example and fixture, and a program of 40 files, is built twice by wtsc and made to a binary twice by wasm-opt in both
// presets (once on all cores, once on one, BINARYEN_CORES=1), each time in a process of its own and without the cache; then once more
// through the cache, the first time and from it. All of each are held against each other, byte for byte: the module, what is beside it
// (--codes, --meta, --names) and the source map. Two that differ are named, and it ends with 1.
//
// node test/tools/determinism.mjs [folder for what it writes]
// wtsc: env WTSC, or compiler/target/release/wtsc; wasm-opt: env WASM_OPT, a .toolchain/ as the tests find it, or the PATH.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';

const HERE = resolve(import.meta.dirname, '../..'), EXE = process.platform === 'win32' ? '.exe' : '';
const WTSC = process.env.WTSC ? resolve(process.env.WTSC) : resolve(HERE, `compiler/target/release/wtsc${EXE}`);
// wasm-opt as the tests find it (helpers.mjs): env WASM_OPT, one in a .toolchain/ here or beside this folder, or that of the PATH
const toolchain = [resolve(HERE, '.toolchain'), resolve(HERE, '../.toolchain')].find((p) => existsSync(p));
const binaryen = toolchain && readdirSync(toolchain).filter((n) => n.startsWith('binaryen-version_')).sort().at(-1);
process.env.WASM_OPT ??= binaryen ? resolve(toolchain, binaryen, `bin/wasm-opt${EXE}`) : 'wasm-opt';
// the features of the tests (helpers.mjs), where nothing says other
process.env.WTSC_FEATURES ??= 'exceptions,jsStringImports,multiMemory';
const OUT = process.argv[2] ? resolve(process.argv[2]) : mkdtempSync(resolve(tmpdir(), 'wts-same-'));
mkdirSync(OUT, { recursive: true });
const examples = resolve(HERE, 'examples'), fixtures = resolve(HERE, 'test/fixtures');
const programs = [
  ...readdirSync(examples).map((d) => [d, resolve(examples, d, `${d}.wts`)]),
  ...readdirSync(fixtures).filter((f) => f.endsWith('.wts') && !f.endsWith('.d.wts')).map((f) => [f.replace(/\.wts$/, ''), resolve(fixtures, f)]),
].filter(([, f]) => existsSync(f));
// and one of many files, where an order that is not kept would show: 40 copies of ui.wts, each its own module
{
  const dir = resolve(OUT, 'many'), ui = readFileSync(resolve(fixtures, 'ui.wts'));
  mkdirSync(dir, { recursive: true });
  const n = 40, main = [];
  for (let i = 0; i < n; i++) {
    writeFileSync(resolve(dir, `u${i}.wts`), ui);
    main.push(`import { build as b${i}, checksum as c${i} } from './u${i}';`);
  }
  main.push(`export function run(): f64 { let s = 0.0; ${Array.from({ length: n }, (_, i) => `b${i}(${1 + (i % 4)}, ${i % 2 === 0}); s += c${i}();`).join(' ')} return s; }`);
  writeFileSync(resolve(dir, 'main.wts'), main.join('\n') + '\n');
  programs.push(['many', resolve(dir, 'main.wts')]);
}

const sha = (file) => (existsSync(file) ? createHash('sha256').update(readFileSync(file)).digest('hex').slice(0, 16) : 'none');
function run(args, env) {
  const r = spawnSync(WTSC, args, { encoding: 'utf8', maxBuffer: 1 << 28, env: { ...process.env, ...env } });
  if (r.error) throw r.error;
  return r;
}
const off = { WTSC_CACHE: 'off' };
let differ = 0, checked = 0;
/** Holds the hashes of [files] made each way against those made the first way. */
function same(what, ways) {
  const [first, ...rest] = ways;
  for (const way of rest) for (const [part, hash] of Object.entries(way.hashes)) {
    checked++;
    if (hash !== first.hashes[part]) {
      differ++;
      console.log(`DIFFER ${what}: ${part} ${first.name} ${first.hashes[part]}, ${way.name} ${hash}`);
    }
  }
  return first.hashes;
}

for (const [name, source] of programs) for (const g of [false, true]) {
  const what = `${name}${g ? ' -g' : ''}`, at = (way, end) => resolve(OUT, `${name}${g ? '.g' : ''}.${way}.${end}`);
  const cache = resolve(OUT, `cache-${name}${g ? '-g' : ''}`);
  rmSync(cache, { recursive: true, force: true });
  // wtsc: twice without the cache, then the first time with it and from it
  const builds = [['plain', off], ['again', off], ['kept', { WTSC_CACHE: cache }], ['found', { WTSC_CACHE: cache }]].map(([way, env]) => {
    const r = run(['build', source, ...(g ? ['-g'] : []), '--codes', at(way, 'codes'), '--meta', at(way, 'meta'), '--names', at(way, 'names'), '-o', at(way, 'wat')], env);
    if (r.status !== 0) throw new Error(`${what}: wtsc build (${way}) failed:\n${r.stderr}`);
    return { name: way, hashes: Object.fromEntries(['wat', 'codes', 'meta', 'names'].map((e) => [e, sha(at(way, e))])) };
  });
  const built = same(`${what}, wtsc build`, builds);
  // wasm-opt, each preset: all cores, one core, then the first time with the cache and from it
  const shown = [`wat ${built.wat}`];
  for (const preset of ['dev', 'release']) {
    const runs = [['plain', off], ['one-core', { ...off, BINARYEN_CORES: '1' }], ['kept', { WTSC_CACHE: cache }], ['found', { WTSC_CACHE: cache }]].map(([way, env]) => {
      const map = g ? ['-g', '-osm', at(`${preset}.${way}`, 'map'), '-osu', `${name}.map`] : [];
      const r = run(['opt', at('plain', 'wat'), '--preset', preset, ...map, '-o', at(`${preset}.${way}`, 'wasm')], env);
      if (r.status !== 0) throw new Error(`${what}: wtsc opt --preset ${preset} (${way}) failed:\n${r.stderr}`);
      return { name: way, hashes: { wasm: sha(at(`${preset}.${way}`, 'wasm')), ...(g ? { map: sha(at(`${preset}.${way}`, 'map')) } : {}) } };
    });
    shown.push(`${preset} ${same(`${what}, wasm-opt --preset ${preset}`, runs).wasm}`);
  }
  console.log(`${what.padEnd(22)} ${shown.join('  ')}`);
}
console.log(`${programs.length} programs, ${checked} outputs held against the first of their kind: ${differ ? `${differ} differ` : 'all the same'}`);
if (!process.argv[2]) rmSync(OUT, { recursive: true, force: true });
process.exit(differ ? 1 : 0);

// What the tests of the subset share: each source is translated, optimised and run.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import * as nodeModule from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { readdirSync } from 'node:fs';

/** The end of a source's name (the compiler's own: EXTENSION in ../compiler/src/files.rs). */
export const SUBSET_EXT = '.wts';
// Nothing outside this folder is needed: the compiler is env WTSC or the one built here (cargo build --release in ../compiler), Binaryen's wasm-opt
// env WASM_OPT, one in a .toolchain/ here or beside this folder, or that of the PATH; TypeScript 7 env WTS_TSC or an installed one nearby.
const HERE = resolve(import.meta.dirname, '..'), EXE = process.platform === 'win32' ? '.exe' : '';
const built = resolve(HERE, `compiler/target/release/wtsc${EXE}`);
const WTSC = process.env.WTSC ? resolve(process.env.WTSC) : existsSync(built) ? built : undefined;
const NO_WTSC = !WTSC && 'wtsc is not built: npm run build';
const toolchain = [resolve(HERE, '.toolchain'), resolve(HERE, '../.toolchain')].find((p) => existsSync(p)) ?? '', binaryen = existsSync(toolchain) ? readdirSync(toolchain).filter((n) => n.startsWith('binaryen-version_')).sort().at(-1) : undefined;
const WASM_OPT = process.env.WASM_OPT ?? (binaryen ? resolve(toolchain, binaryen, `bin/wasm-opt${EXE}`) : 'wasm-opt');

export const FIXTURES = resolve(import.meta.dirname, 'fixtures'), STD = resolve(HERE, 'lang/std');
export const OUT = mkdtempSync(join(tmpdir(), 'wts-lang-'));
process.on('exit', () => rmSync(OUT, { recursive: true, force: true }));
export const OPT = WASM_OPT, BIN = WTSC, skip = NO_WTSC;
/** TypeScript looks first, as in a build; GC_NOCHECK=1 leaves it out, and the compiler alone has to refuse. */
const tsc = process.env.WTS_TSC ?? [resolve(HERE, 'node_modules/.bin/tsc'), resolve(HERE, '../tools/node_modules/.bin/tsc')].find((p) => existsSync(p)) ?? '';
export const CHECKED = !process.env.GC_NOCHECK && existsSync(tsc);
// what the tests are built with where a test says nothing else (--features=.. on the line says all of it anew)
process.env.WTSC_FEATURES = 'exceptions,jsStringImports,multiMemory';
delete process.env.WTSC_CHECK;
if (CHECKED) process.env.WTSC_CHECK = tsc;
export const G = ['--enable-gc', '--enable-simd', '--enable-reference-types', '--enable-nontrapping-float-to-int', '--enable-bulk-memory', '--enable-mutable-globals', '--enable-exception-handling', '--enable-tail-call'];
export const CLOSED = ['--closed-world', '--traps-never-happen', '--type-unfinalizing', '-O3', '--type-ssa', '--gufa', '-O3', '--type-merging', '-O3', '--type-finalizing'];
export const compile = (file) => { const r = spawnSync(BIN, ['build', file], { encoding: 'utf8', maxBuffer: 1 << 28 }); if (r.error) throw r.error; if (r.status !== 0) throw new Error(r.stderr); return r.stdout; };
export const opt = (args) => { const r = spawnSync(OPT, args, { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); };
export function build(name, source, passes = []) {
  const file = resolve(OUT, `${name}${SUBSET_EXT}`);
  writeFileSync(file, source);
  writeFileSync(resolve(OUT, `${name}.wat`), compile(file));
  opt([resolve(OUT, `${name}.wat`), ...G, ...passes, '-o', resolve(OUT, `${name}.wasm`)]);
  const seen = [];
  const g = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, `${name}.wasm`)), STRINGS), { env: { log: (what, n) => { seen.push([what, n]); return what; }, memory: new WebAssembly.Memory({ initial: 1 }) } }).exports;
  return Object.assign(Object.create(null), g, { seen });
}
let declared = 0;
/** For a source of one file: the line that imports [names] from the module [module] of the outside, whose exports are [what]
 *  (`export const memory: Memory;`), written to a file of declarations beside it. One line: the places after it stay.
 *  [up]: '../' for a file of buildFiles, which is a folder further in. */
export function outside(module, what, names, up = './') {
  const name = `outside_${process.pid}_${declared++}`;
  writeFileSync(resolve(OUT, `${name}.d${SUBSET_EXT}`), `declare module "${module}" { ${what} }\n`);
  return `import '${up}${name}.d'; import { ${names} } from "${module}";`;
}
export const refuses = (name, source, re) => assert.throws(() => { const f = resolve(OUT, `${name}${SUBSET_EXT}`); writeFileSync(f, source); compile(f); }, re);
/** The strings of JavaScript as the engine's loader asks for them. */
export const STRINGS = { builtins: ['js-string'], importedStringConstants: '' };
/** A test that needs the compiler. */
export const lang = (name, body) => test(name, { skip }, body);
export const watOf = (name) => readFileSync(resolve(OUT, `${name}.wat`), 'utf8');

/** Several files, in a folder of their own; the first is given to the tool, or those of [entries]. */
export function buildFiles(name, files, { entries = [Object.keys(files)[0]], passes = [], imports = {}, args = [] } = {}) {
  const dir = resolve(OUT, name);
  for (const [f, text] of Object.entries(files)) { mkdirSync(dirname(resolve(dir, f)), { recursive: true }); writeFileSync(resolve(dir, f), text); }
  // what outside() wrote for a source of one file: beside these too
  for (const f of readdirSync(OUT)) if (/^outside_\d+_\d+\.d\./.test(f)) copyFileSync(resolve(OUT, f), resolve(dir, f));
  const r = spawnSync(BIN, ['build', ...entries.map((f) => resolve(dir, f)), ...args, '-o', resolve(OUT, `${name}.wat`)], { encoding: 'utf8' });
  if (r.status !== 0) throw new Error(r.stderr);
  opt([resolve(OUT, `${name}.wat`), ...G, '--enable-multimemory', ...passes, '-o', resolve(OUT, `${name}.wasm`)]);
  return new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, `${name}.wasm`)), STRINGS), imports).exports;
}

/** Bun has a way of its own to take the types out. */
const stripTypeScriptTypes = nodeModule.stripTypeScriptTypes ?? ((text) => new globalThis.Bun.Transpiler({ loader: 'ts' }).transformSync(text));

/** The exports of a source as JavaScript runs it, its types taken out: what the Wasm is held against. Numbers of it are all f64. */
export function asJs(source, scope = {}) {
  const js = 'class VObject {}\n' + stripTypeScriptTypes(source.replace(/@(open|distinct)\s+/g, '')).replace(/^\s*export function (\w+)/gm, (_, n) => `out.${n} = ${n}; function ${n}`);
  const out = {}, all = { out, i32: (x) => x | 0, f64: (x) => x, ...scope };
  new Function(...Object.keys(all), js)(...Object.values(all));
  return out;
}

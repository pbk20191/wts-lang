// What the tests of the subset share: each source is translated, optimised and run.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import * as nodeModule from 'node:module';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { readdirSync } from 'node:fs';

/** The end of a source's name (the compiler's own: EXTENSION in ../compiler/src/files.rs). */
export const SUBSET_EXT = '.wts';
// Nothing outside this folder is needed: the compiler is env WTSC or the one built here (cargo build --release in ../compiler), Binaryen's wasm-opt
// env WASM_OPT, one in a .toolchain/ here or beside this folder, or that of the PATH.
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
// what the tests are built with where a test says nothing else (--features=.. on the line says all of it anew)
process.env.WTSC_FEATURES = 'exceptions,jsStringImports,multiMemory';
export const G = ['--enable-gc', '--enable-simd', '--enable-reference-types', '--enable-nontrapping-float-to-int', '--enable-bulk-memory', '--enable-mutable-globals', '--enable-exception-handling', '--enable-tail-call'];
export const CLOSED = ['--closed-world', '--traps-never-happen', '--type-unfinalizing', '-O3', '--type-ssa', '--gufa', '-O3', '--type-merging', '-O3', '--type-finalizing'];
export const compile = (file) => { const r = spawnSync(BIN, ['build', file], { encoding: 'utf8', maxBuffer: 1 << 28 }); if (r.error) throw r.error; if (r.status !== 0) throw new Error(r.stderr); return r.stdout; };
/** wasm-opt with [args]. A run is kept as `wtsc opt` keeps it, under the same key (compiler/src/opt.rs), so that a module that a test
 *  made before is not optimised again: in env WTSC_CACHE, or in .wts-cache/ of this folder (off: none). */
export const opt = (args) => {
  const kept = keptRun(args);
  if (kept?.replay()) return;
  const r = spawnSync(OPT, args, { maxBuffer: 1 << 28 });
  assert.equal(r.status, 0, String(r.stderr));
  kept?.keep(r.stdout, r.stderr);
};
/** Where the runs of wasm-opt are kept (the folder of FORM v1 in it); undefined: the cache is off, or this is a page (tools/browser.mjs). */
export const OPT_CACHE = ((c) => (/^(off|0|false|no)$/.test(c ?? '') || !process.versions?.node ? undefined : resolve(c || resolve(HERE, '.wts-cache'), 'v1')))(process.env.WTSC_CACHE);
// what opt.rs knows of the arguments of wasm-opt: VALUED, elsewhere(), plan()
const VALUED = new Set(['-o', '--output', '-osm', '--output-source-map', '-osu', '--output-source-map-url', '-ism', '--input-source-map', '-ol', '--optimize-level', '-s', '--shrink-level', '-pa', '--pass-arg', '-sp', '--skip-pass', '-aimfs', '--always-inline-max-function-size', '-fimfs', '--flexible-inline-max-function-size', '-oimfs', '--one-caller-inline-max-function-size', '-pii', '--partial-inlining-ifs', '-if', '--initial-fuzz', '-esw', '--emit-spec-wrapper', '-ejs', '--emit-js-wrapper', '--emit-wasm2c-wrapper']);
const ELSEWHERE = new Set(['-if', '--initial-fuzz', '-ttf', '--translate-to-fuzz', '-esw', '--emit-spec-wrapper', '-ejs', '--emit-js-wrapper', '--emit-wasm2c-wrapper']);
const elsewhere = (name, value) => ELSEWHERE.has(name) || (['--symbolmap', '--print-function-map'].includes(name) && value !== undefined) || (value ?? '').includes('@@') || name.includes('@@');
/** What [args] read and write; undefined: they are not understood, or read or write another file. */
export function plan(args) {
  const p = { key: [] };
  for (let i = 0; i < args.length; i++) {
    const arg = args[i], at = arg.indexOf('='), [name, inline] = arg.startsWith('--') && at > 0 ? [arg.slice(0, at), arg.slice(at + 1)] : [arg, undefined];
    if (VALUED.has(name)) {
      const value = inline ?? args[++i];
      if (value === undefined || elsewhere(name, value)) return undefined;
      const part = { '-o': 'out', '--output': 'out', '-osm': 'map', '--output-source-map': 'map', '-ism': 'mapIn', '--input-source-map': 'mapIn' }[name];
      if (part) p[part] = value;
      p.key.push(`${name} ${part ? `<${part === 'mapIn' ? 'map-in' : part}>` : value}`);
    } else if (arg.startsWith('-') && arg !== '-') {
      if (elsewhere(name, inline)) return undefined;
      p.key.push(arg);
    } else {
      if (p.input !== undefined) return undefined;
      p.input = arg;
    }
  }
  return p.input === undefined ? undefined : p;
}
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');
let tool;
/** What the key says of the wasm-opt: its version and the size of its file. */
function toolOf() {
  if (tool !== undefined) return tool;
  const file = /[\\/]/.test(OPT) ? OPT : (process.env.PATH ?? '').split(process.platform === 'win32' ? ';' : ':').map((d) => resolve(d, `${OPT}${EXE}`)).find((f) => existsSync(f));
  const r = spawnSync(OPT, ['--version'], { encoding: 'utf8' });
  return (tool = file && existsSync(file) && r.status === 0 ? `${r.stdout.trim()}\nsize ${statSync(file).size}` : null);
}
let unique = 0;
/** The run of [args] in the cache, or undefined. A module that names this run's folder of tests (`;;@` of -g) is never made again,
 *  so it is not kept. */
function keptRun(args) {
  const p = OPT_CACHE && plan(args);
  if (!p || !toolOf()) return undefined;
  let input, mapIn;
  try { input = readFileSync(p.input); mapIn = p.mapIn && readFileSync(p.mapIn); } catch { return undefined; }
  if (input.includes(basename(OUT))) return undefined;
  const text = `wasm-opt ${tool}\nin ${sha(input)}\n${mapIn ? `map-in ${sha(mapIn)}\n` : ''}${p.key.map((a) => `arg ${a}\n`).join('')}`;
  const entry = resolve(OPT_CACHE, 'opt', sha(text));
  return {
    replay() {
      if (!existsSync(resolve(entry, 'used'))) return false;
      try {
        const parts = [[p.out, 'out'], [p.map, 'map']].filter(([f]) => f).map(([f, part]) => [f, readFileSync(resolve(entry, part))]);
        for (const [f, bytes] of parts) writeFileSync(f, bytes);
        const now = new Date();
        utimesSync(resolve(entry, 'used'), now, now);
        return true;
      } catch { return false; }
    },
    keep(stdout, stderr) {
      const aside = resolve(OPT_CACHE, 'tmp', `${process.pid}-${Date.now()}-${unique++}`);
      try {
        mkdirSync(aside, { recursive: true });
        let size = stdout.length + stderr.length;
        for (const [f, part] of [[p.out, 'out'], [p.map, 'map']]) if (f) { const bytes = readFileSync(f); size += bytes.length; writeFileSync(resolve(aside, part), bytes); }
        writeFileSync(resolve(aside, 'stdout'), stdout);
        writeFileSync(resolve(aside, 'stderr'), stderr);
        writeFileSync(resolve(aside, 'used'), String(size));
        mkdirSync(resolve(OPT_CACHE, 'opt'), { recursive: true });
        renameSync(aside, entry);
      } catch { /* another test kept the same first, or it cannot be written: it is only not kept */ }
      rmSync(aside, { recursive: true, force: true });
    },
  };
}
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

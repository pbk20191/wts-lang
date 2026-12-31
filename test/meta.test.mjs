// `wtsc --meta <file>`: what the one who loads a module has to know and the binary does not say. The last test loads by that file alone.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { OUT, SUBSET_EXT, buildFiles, lang, outside, skip, STRINGS } from './helpers.mjs';

const HAS = typeof WebAssembly.Suspending === 'function' && typeof WebAssembly.promising === 'function';
const metaOf = (name) => JSON.parse(readFileSync(resolve(OUT, `${name}.json`), 'utf8'));
const by = (list, name) => list.find((e) => e.name === name);

lang('--meta: the types of the source beside those of Wasm, defaults, null, classes, function values', () => {
  buildFiles('meta_types', { [`m${SUBSET_EXT}`]: `export class Box { v: i32 = 0; }
export enum Kind { a, b }
const SIZE: i32 = 4;
export function f(on: bool, n: i32 = SIZE * 2, x: f64 = 0.5, far: i64 = 9007199254740993, k: Kind = Kind.b): bool { return on && n > 0 && x > 0.0 && far > 0 && k == Kind.b; }
export function g(b: Box | null, a: u8[], h: (x: i32) => f64): Box { return b === null ? new Box() : b; }
export function s(t: string = "a \\"b\\""): i32 { return t.length; }
function hidden(): void {}` }, { args: ['--meta', resolve(OUT, 'meta_types.json')] });
  const m = metaOf('meta_types');
  assert.equal(m.version, 1);
  assert.deepEqual(m.imports, []);
  assert.deepEqual(m.exports.map((e) => e.name), ['f', 'g', 's']);
  const f = by(m.exports, 'f');
  assert.deepEqual(f.params, [{ name: 'on', type: 'bool', wasm: 'i32' }, { name: 'n', type: 'i32', wasm: 'i32', default: 8 }, { name: 'x', type: 'f64', wasm: 'f64', default: 0.5 },
    { name: 'far', type: 'i64', wasm: 'i64', default: '9007199254740993' }, { name: 'k', type: 'i32', wasm: 'i32', default: 1 }]);
  assert.deepEqual([f.result, f.async], [{ type: 'bool', wasm: 'i32' }, undefined]);
  const g = by(m.exports, 'g');
  assert.deepEqual(g.params.map((p) => p.type), ['Box | null', 'u8[]', '(p0: i32) => f64']);
  assert.deepEqual(g.params[0].wasm, '(ref null $Box)');
  assert.deepEqual(by(m.exports, 's'), { name: 's', kind: 'function', params: [{ name: 't', type: 'string', wasm: 'externref', default: 'a "b"' }], result: { type: 'i32', wasm: 'i32' } });
  assert.equal(m.strings.builtins, 'js-string');
  assert.ok(m.strings.functions.includes('length'));
});

lang('--meta: memories, globals, tables and tags of the border; what is not in the build is not in the file', () => {
  const host = 'export const memory: Memory; export let level: i32; export function log(x: i32): void; export function trace(x: i32): When<"define.TRACE", void>;';
  const source = `${outside('env', host, 'memory, level, log', '../')}
export const LIMIT: Exported<i32> = 7;
export const spare: Exported<Table<(x: i32) => i32, 1, 3>> = [twice];
function twice(x: i32): i32 { return x * 2; }
export function f(): void { log(load_i32(0) + level + LIMIT); }`;
  buildFiles('meta_border', { [`m${SUBSET_EXT}`]: source }, { args: ['--features=+multiMemory', '--meta', resolve(OUT, 'meta_border.json')], imports: { env: { memory: new WebAssembly.Memory({ initial: 1 }), level: new WebAssembly.Global({ value: 'i32', mutable: true }, 3), log() {} } } });
  const m = metaOf('meta_border');
  assert.ok(m.features.includes('multiMemory'));
  assert.deepEqual(by(m.imports, 'memory'), { module: 'env', name: 'memory', kind: 'memory', address: 'i32', shared: false });
  assert.deepEqual(by(m.imports, 'level'), { module: 'env', name: 'level', kind: 'global', type: 'i32', wasm: 'i32', mutable: true });
  assert.deepEqual(by(m.imports, 'log').result, { type: 'void' });
  assert.equal(by(m.imports, 'trace'), undefined);
  assert.deepEqual(m.exports.map((e) => [e.name, e.kind]), [['f', 'function'], ['LIMIT', 'global'], ['spare', 'table']]);
  assert.deepEqual([by(m.exports, 'LIMIT').mutable, by(m.exports, 'spare').initial, by(m.exports, 'spare').maximum, by(m.exports, 'spare').of.type], [false, 1, 3, '(p0: i32) => i32']);
  assert.equal(m.strings, null);
});

/** All that a page needs: no name of a function is written here. */
async function load(bytes, meta, host) {
  const imports = {};
  for (const i of meta.imports) (imports[i.module] ??= {})[i.name] = i.async ? new WebAssembly.Suspending(host[i.module][i.name]) : host[i.module][i.name];
  const { exports } = await WebAssembly.instantiate(await WebAssembly.compile(bytes, STRINGS), imports), out = {};
  for (const e of meta.exports) {
    if (e.kind !== 'function') { out[e.name] = exports[e.name]; continue; }
    const call = e.async ? WebAssembly.promising(exports[e.name]) : exports[e.name], of = (v) => (e.result.type === 'bool' ? v !== 0 : v);
    const given = (args) => e.params.map((p, n) => args[n] ?? (p.type === 'i64' && p.default !== undefined ? BigInt(p.default) : p.default));
    out[e.name] = e.async ? async (...args) => of(await call(...given(args))) : (...args) => of(call(...given(args)));
  }
  return out;
}

test('a module with JSPI is loaded by its file alone: what waits, what a default is, what is a bool', { skip: skip || (!HAS && 'no JSPI in this engine') }, async () => {
  const host = 'export function load(id: i32): Promise<i32>; export function plain(x: i32): i32;';
  const later = { net: { load: (id) => new Promise((done) => setTimeout(done, 5, id * 10)), plain: (x) => x + 1 } };
  buildFiles('meta_jspi', { [`m${SUBSET_EXT}`]: `${outside('net', host, 'load, plain', '../')}
export async function run(id: i32 = 3): Promise<i32> { return plain(await load(id)); }
export async function big(id: i32): Promise<bool> { return await load(id) > 50; }
export function add(a: i64, b: i64 = 5): i64 { return a + b; }` }, { args: ['--features=+jspi', '--meta', resolve(OUT, 'meta_jspi.json')], imports: later });
  const meta = metaOf('meta_jspi');
  assert.deepEqual(meta.imports.map((i) => [i.name, i.async ?? false]), [['load', true], ['plain', false]]);
  const m = await load(readFileSync(resolve(OUT, 'meta_jspi.wasm')), meta, later);
  assert.deepEqual(await Promise.all([m.run(), m.run(1), m.big(6), m.big(2)]), [31, 11, true, false]);
  assert.equal(m.add(2n), 7n);
});

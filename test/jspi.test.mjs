// async and await are JavaScript Promise Integration (feature jspi): plain functions and plain calls, and the engine stops and goes on.
import assert from 'node:assert/strict';
import test from 'node:test';
import { SUBSET_EXT, buildFiles, lang, outside, refuses, skip, watOf } from './helpers.mjs';

const HAS = typeof WebAssembly.Suspending === 'function' && typeof WebAssembly.promising === 'function';
const ON = ['--features=+jspi'];
const HOST = 'export function load(id: i32): Promise<i32>; export function pause(): Promise<void>; export function plain(x: i32): i32;';
const later = (v) => new Promise((done) => setTimeout(done, 5, v));

test('await stops the module and goes on: functions, methods, loops, finally, two calls at once', { skip: skip || (!HAS && 'no JSPI in this Node') }, async () => {
  const source = `${outside('net', HOST, 'load, pause, plain', '../')}
@open class Loader extends VObject { sum: i32 = 0;
  @open async add(id: i32): Promise<i32> { this.sum += await load(id); return this.sum; }
  static async twice(id: i32): Promise<i32> { return await load(id) + await load(id); } }
class Double extends Loader { override async add(id: i32): Promise<i32> { this.sum += 2 * await load(id); return await super.add(id); } }
let ended: i32 = 0;
async function pair(a: i32): Promise<[i32, i32]> { const x = await load(a); return [x, plain(x)]; }
async function maybe(a: i32): Promise<Loader | null> { await pause(); if (a == 0) return null; return new Double(); }
export async function run(n: i32): Promise<i32> {
  const l: Loader | null = await maybe(n);
  if (l === null) return -1;
  for (let i = 1; i <= n; i++) { await l.add(i); }
  const [a, b] = await pair(n);
  await load(1);
  return l.sum * 1000 + a + b + await Loader.twice(await load(1));
}
export async function guarded(id: i32): Promise<i32> { try { return await load(id); } finally { ended++; } }
export function ends(): i32 { return ended; }`;
  const load = (id) => (id < 0 ? Promise.reject(new Error('no such')) : later(id * 10));
  const g = buildFiles('jspi_run', { [`m${SUBSET_EXT}`]: source }, { args: ON, passes: ['--enable-multivalue'], imports: { net: { load: new WebAssembly.Suspending(load), pause: new WebAssembly.Suspending(() => later()), plain: (x) => x + 1 } } });
  const run = WebAssembly.promising(g.run), guarded = WebAssembly.promising(g.guarded);
  // 3 rounds, each 2 * 10i and once more 10i: 180; pair(3): 30 + 31; twice(10): 200
  assert.deepEqual(await Promise.all([run(3), run(0), run(1)]), [180 * 1000 + 61 + 200, -1, 30 * 1000 + 21 + 200]);
  assert.equal(await guarded(4), 40);
  await assert.rejects(guarded(-1), /no such/);
  assert.equal(g.ends(), 2, 'finally ran for the rejected one too');
  assert.throws(() => g.guarded(1), WebAssembly.SuspendError ?? Error);
  const wat = watOf('jspi_run');
  assert.match(wat, /\(import "net" "load" \(func \$load\s+\(param i32\)\s*\(result i32\)\)\)/);
  assert.match(wat, /\(local\.set \$x \(call \$load \(local\.get \$a\)\)\)/);
});

lang('refused: async without jspi, a call without await, await of what is not async, a Promise as a value', () => {
  const one = (up) => outside('net', HOST, 'load, plain', up);
  const before = process.env.WTSC_FEATURES;
  refuses('js1', 'export async function f(): Promise<i32> { return 1; }', /an async function needs the feature jspi/);
  refuses('js2', `${one()}\nexport function f(): i32 { return 1; }`, /a Promise of another module needs the feature jspi/);
  try {
    process.env.WTSC_FEATURES = `${before},jspi`;
    const F = `${one()}\nasync function g(): Promise<i32> { return await load(1); }\n`;
    // where TypeScript looks first it may say the same in its own words
    const said = (re) => new RegExp(`${re.source}|TS\\d+`);
    refuses('js3', `${F}export async function f(): Promise<void> { g(); }`, /g is async: await stands before the call/);
    refuses('js4', `${F}export async function f(): Promise<i32> { return g(); }`, /g is async: await stands before the call/);
    refuses('js5', `${F}export async function f(): Promise<i32> { const p = g(); return await p; }`, /g is async|await stands before a call/);
    refuses('js6', `${F}export async function f(): Promise<i32> { return await plain(1); }`, /await stands before a call of an async function/);
    refuses('js7', `${F}export async function f(p: Promise<i32>): Promise<i32> { return await p; }`, /a Promise is no value here/);
    refuses('js8', `${F}export function f(): Promise<i32> { return g(); }`, /a Promise is no value here/);
    refuses('js9', `${F}const h: () => i32 = g; export function f(): i32 { return h(); }`, said(/g is async|a variable at the top starts as a constant/));
    refuses('js10', '@open class A extends VObject { m(): i32 { return 1; } }\nclass B extends A { override async m(): Promise<i32> { return 2; } }\nexport function f(a: A): i32 { return a.m(); }', said(/async in one class/));
    refuses('js11', `${F}export async function f(): i32 { return await g(); }`, said(/gives a Promise<T>/));
  } finally {
    process.env.WTSC_FEATURES = before;
  }
});

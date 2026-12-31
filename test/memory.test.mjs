// A shared memory of the module's own, and memories with addresses of 64 bits (memory64): of the module's own and of another.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { Worker } from 'node:worker_threads';
import { BIN, OUT, SUBSET_EXT, buildFiles, lang, outside, refuses, watOf } from './helpers.mjs';

const E = SUBSET_EXT;
const one = (name, source, features, more = {}) => buildFiles(name, { [`m${E}`]: source }, { args: [`--features=${features}`], passes: ['--enable-threads', '--enable-memory64', '--enable-multimemory'], ...more });

const compiled = (name, source, features) => { const f = resolve(OUT, `${name}${E}`); writeFileSync(f, source); const r = spawnSync(BIN, ['build', f, `--features=${features}`], { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); return r.stdout; };

lang('new SharedMemory(first, most): the memory of the module is shared, a Worker sees what it writes', async () => {
  const g = one('own_shared', `export const heap: Exported<SharedMemory> = new SharedMemory(1, 4);
const START: DataSegment<i32> = [5, 6];
function boot(): Start { memory_init(START, 64, 0, 8); }
export function read(at: i32): i32 { return atomic.load_i32(at); }
export function wait(): i32 { return atomic.wait32(0, 0, i64(10000000000), heap); }
export function grow(): i32 { return memory_grow(1) * 10 + memory_size(); }`, 'threads');
  assert.match(watOf('own_shared'), /\(memory \$heap \(export "heap"\) 1 4 shared\)/);
  assert.ok(g.heap.buffer instanceof SharedArrayBuffer);
  assert.deepEqual([g.read(64), g.read(68)], [5, 6]);
  const worker = new Worker(`const { workerData: b, parentPort } = require('node:worker_threads'); const a = new Int32Array(b);
    Atomics.store(a, 1, 42); parentPort.postMessage('up'); while (Atomics.notify(a, 0) === 0);`, { eval: true, workerData: g.heap.buffer });
  await new Promise((up) => worker.once('message', up));   // a browser may hand nothing over while this thread waits
  assert.equal(g.wait(), 0, 'woken by the other thread');
  assert.equal(g.read(4), 42);
  await worker.terminate();
  assert.equal(g.grow(), 12);
});

lang('new Memory64(..): an address is an i64, in every instruction of a memory', () => {
  const g = one('own_64', `const heap: Exported<Memory64> = new Memory64(1, 4);
const HEAD: i32 = 8, FAR: i64 = 1000;
const START: DataSegment<i32> = data_at(heap, FAR, [70, 80]);
const LATER: DataSegment<u8> = [1, 2, 3, 4];
export function put(p: i64, v: i32): i32 { store_i32(p, v); store_i32(p + 8, v + 1, HEAD); return load_i32(p) * 100 + load_i32(p, 16); }
export function start(): i32 { return load_i32(FAR) + load_i32(1000, 4, heap); }
export function bulk(): i32 { memory_init(LATER, 200, 0, 4); memory_copy(300, 200, 4); memory_fill(301, 9, 1); return load_i32(300); }
export function size(): i64 { const before = memory_grow(2); return before * 10 + memory_size(); }
export function wide(p: i64): i32 { v128.store(p, i32x4.splat(7)); return i32x4.extract_lane(v128.load(p, 0), 3) + atomic.add_i32(p, 1) + load_i32(p); }
export function past(p: i64): i32 { return load_i32(p, 5000000000); }`, 'memory64');
  const wat = watOf('own_64');
  assert.match(wat, /\(memory \$heap \(export "heap"\) i64 1 4\)/);
  assert.match(wat, /\(data \$active\.0 \(memory \$heap\) \(offset \(i64\.const 1000\)\)/);
  assert.match(wat, /\(i32\.load \(i64\.const 1000\)\)/);
  assert.match(wat, /\(i32\.load offset=5000000000 \(local\.get \$p\)\)/);
  assert.match(wat, /\(memory\.init \$data\.0 \(i64\.const 200\) \(i32\.const 0\) \(i32\.const 4\)\)/);
  assert.match(wat, /\(memory\.copy \(i64\.const 300\) \(i64\.const 200\) \(i64\.const 4\)\)/);
  assert.match(wat, /\(memory\.fill \(i64\.const 301\) \(i32\.const 9\) \(i64\.const 1\)\)/);
  assert.doesNotMatch(wat, /i32\.wrap_i64|i64\.extend_i32/, 'no conversion is put in');
  assert.equal(g.put(400n, 3), 304);
  assert.equal(g.start(), 150);
  assert.equal(g.bulk(), 0x04030901);
  assert.equal(g.wide(512n), 7 + 7 + 8);
  assert.throws(() => g.past(0n), WebAssembly.RuntimeError);
  assert.equal(g.size(), 13n);
});

lang('a memory64 of another module, a shared one, and one beside a memory of 32 bits: each access is of the memory that it names', () => {
  const env = { big: new WebAssembly.Memory({ address: 'i64', initial: 1n, maximum: 4n, shared: true }), small: new WebAssembly.Memory({ initial: 1 }) };
  const g = one('two_kinds', `${outside('env', 'export const big: SharedMemory64; export const small: Memory;', 'big, small', '../')}
export function f(p: i64): i32 {
  store_i32(p, 11, big); store_i32(4, 22, small);
  memory_copy(p + 4, p, 4, big); memory_copy(100, 4, 4, small, small);
  return load_i32(100, small) * 100 + atomic.load_i32(p, 4, big);
}`, 'threads,memory64,multiMemory', { imports: { env } });
  assert.match(watOf('two_kinds'), /\(import "env" "big" \(memory \$big i64 0 \d+ shared\)\)/);
  assert.match(watOf('two_kinds'), /\(memory\.copy \$big \$big \(i64\.add \(local\.get \$p\) \(i64\.const 4\)\) \(local\.get \$p\) \(i64\.const 4\)\)/);
  assert.equal(g.f(64n), 2211);
  const own = one('own_shared_64', `const heap = new SharedMemory64(1, 2);
export function f(p: i64): i32 { atomic.store_i32(p, 9); return atomic.notify(p, 1) + load_i32(p); }`, 'threads,memory64');
  assert.match(watOf('own_shared_64'), /\(memory \$heap i64 1 2 shared\)/);
  assert.equal(own.f(8n), 9);
});

lang('refused: an i32 as an address of 64 bits and the other way round, no maximum, no feature, a view on it', () => {
  // the features of the helpers are without threads and memory64: they are added by the environment here
  const before = process.env.WTSC_FEATURES;
  try {
    refuses('mm1', 'const heap = new SharedMemory(1, 4);', /a SharedMemory needs the feature threads/);
    refuses('mm2', 'const heap = new Memory64(1);', /a Memory64 needs the feature memory64/);
    refuses('mm3', `${outside('env', 'export const memory: Memory64;', 'memory')}`, /a Memory64 needs the feature memory64/);
    process.env.WTSC_FEATURES = `${before},threads,memory64`;
    refuses('mm4', 'const heap = new SharedMemory(1);', /a shared memory says how many pages it has at most: new SharedMemory\(1, 4\)|Expected 2 arguments/);
    refuses('mm5', 'const heap = new Memory64(1); export function f(p: i32): i32 { return load_i32(p); }', /i32 given where i64 is needed/);
    refuses('mm6', 'const heap = new Memory(1); export function f(p: i64): i32 { return load_i32(p); }', /i64 given where i32 is needed/);
    refuses('mm7', 'const heap = new Memory64(1); @view(4) class V { @at(0) x!: i32; } export function f(p: i32): i32 { return view<V>(p).x; }', /i32 given where i64 is needed/);
    refuses('mm10', 'const a = new Memory(1); const b = new Memory64(1); export function f(p: i64, n: i64): void { memory_copy(p, 0, n, b, a); }', /i64 given where i32 is needed/);
    refuses('mm12', 'const a = new Memory(1); const b = new Memory64(1); @view(4, a) class A { @at(0) x!: i32; } @view(8, b) class B { @at(0) readonly a!: A; }', /A is a view of a memory with other addresses than that of B/);
    refuses('mm8', 'const heap: Memory = new Memory64(1);', /a memory of the module's own/);
    refuses('mm11', 'const heap = new SharedMemory(1, 1); const A: DataSegment<i32> = data_at(heap, 0, [1]);', /heap is a shared memory: active data would be written again/);
    refuses('mm9', 'const heap = new Memory(1); const A: DataSegment<i32> = data_at(heap, 65536, [1]);', /the data ends at 65540/);
  } finally {
    process.env.WTSC_FEATURES = before;
  }
});

lang('a view of a memory of 64 bits is an i64: fields, rows, a view inside, in a class, an array, an interface', () => {
  const g = one('view_64', `const heap: Exported<Memory64> = new Memory64(1, 4);
@view(8) class Vec { @at(0, "f32") x!: f64; @at(4, "f32") y!: f64; }
@view(24) class Mote { @at(0) kind!: i32; @at(8) readonly at!: Vec; @at(16) n!: u8; @at(20, "i32") on!: bool; readonly [i: i32]: Mote; }
@view(4) class Ints { [i: i32]: i32; }
interface Moves { move(m: Mote, by: f64): Mote; }
class Mover extends VObject implements Moves { last: Mote; constructor(m: Mote) { super(); this.last = m; } move(m: Mote, by: f64): Mote { m.at.x += by; this.last = m; return m[1]; } }
class Still extends VObject implements Moves { move(m: Mote, by: f64): Mote { return m; } }
export function f(p: i64, i: i32): f64 { const m = view<Mote>(p); m[i].at.y = 2.5; m[i].kind = 7; m[i].n += 3; m[i].on = true; return m[i].at.y + f64(m[i].kind + m[i].n) + (m[i].on ? 100.0 : 0.0); }
export function moved(p: i64, k: i32): i64 { const all: Mote[] = [view<Mote>(p)]; const o: Moves = k == 0 ? new Mover(all[0]) : new Still(); return addressOf(o.move(all[0], 1.5)); }
export function same(p: i64, q: i64): bool { return view<Mote>(p) === view<Mote>(q); }
export function sum(p: i64, n: i32): i32 { const a = view<Ints>(p); let s = 0; for (let i = 0; i < n; i++) { a[i] = i; s += a[i]; } return s; }`, 'memory64');
  assert.equal(g.f(64n, 2), 2.5 + 7 + 3 + 100);
  const v = new DataView(g.heap.buffer);
  assert.deepEqual([v.getInt32(64 + 48, true), v.getFloat32(64 + 48 + 12, true)], [7, 2.5]);
  assert.deepEqual([g.moved(64n, 0), g.moved(64n, 1), v.getFloat32(64 + 8, true)], [88n, 64n, 1.5]);
  assert.deepEqual([g.same(8n, 8n), g.same(8n, 8n + (1n << 32n))], [1, 0], 'all 64 bits are compared');
  assert.equal(g.sum(1000n, 5), 10);
  assert.match(watOf('view_64'), /\(i64\.mul \(i64\.extend_i32_s \(local\.get \$i\)\) \(i64\.const 24\)\)/);
});

lang('a copy between a memory of 32 bits and one of 64: what Wasm says, an address of each and an i32 as the length', () => {
  // read as text: Binaryen up to 134 stops on this instruction (its main branch has it), the engines take it
  const wat = compiled('mixed_copy', 'const a = new Memory(1); const b = new Memory64(1); export function f(p: i64, q: i32, n: i32): void { memory_copy(p, q, n, b, a); memory_copy(q, p, n, a, b); }', 'memory64,multiMemory');
  assert.match(wat, /\(memory\.copy \$b \$a \(local\.get \$p\) \(local\.get \$q\) \(local\.get \$n\)\)/);
  assert.match(wat, /\(memory\.copy \$a \$b \(local\.get \$q\) \(local\.get \$p\) \(local\.get \$n\)\)/);
  // that instruction by hand, between two instances: 32 -> 64
  const text = (s) => [s.length, ...new TextEncoder().encode(s)], part = (id, b) => [id, b.length, ...b];
  const module = new WebAssembly.Module(new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, ...part(1, [1, 0x60, 3, 0x7e, 0x7f, 0x7f, 0]), ...part(2, [2, ...text('e'), ...text('a'), 2, 0, 1, ...text('e'), ...text('b'), 2, 4, 1]),
    ...part(3, [1, 0]), ...part(7, [1, ...text('f'), 0, 0]), ...part(10, [1, 12, 0, 0x20, 0, 0x20, 1, 0x20, 2, 0xfc, 10, 1, 0, 0x0b])]));
  const a = new WebAssembly.Memory({ initial: 1 }), b = new WebAssembly.Memory({ address: 'i64', initial: 1n });
  new Uint8Array(a.buffer).set([1, 2, 3], 8);
  new WebAssembly.Instance(module, { e: { a, b } }).exports.f(100n, 8, 3);
  assert.deepEqual([...new Uint8Array(b.buffer, 100, 3)], [1, 2, 3]);
});

// What is built in besides SIMD (docs/builtins.md): atomic instructions, i31, sign extension, memory_size and memory_grow, branch hints, i64 as BigInt.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { BIN, OUT, build, buildFiles, lang, outside, refuses, watOf } from './helpers.mjs';

const HERE = resolve(import.meta.dirname, '..');
const ALONE = outside('env', 'export const memory: Memory;', 'memory');
const TWO = outside('env', 'export const memory: Memory; export const other: Memory;', 'memory, other', '../');
/** Binaryen is told of the atomic instructions only where a module has them. */
const THREADS = ['--enable-threads'];

const WIDTHS = [['i32', 'i32', ''], ['i64', 'i64', ''], ['u8', 'i32', '8'], ['u16', 'i32', '16'], ['i64_u8', 'i64', '8'], ['i64_u16', 'i64', '16'], ['i64_u32', 'i64', '32']];
/** The table, as the compiler reads it: one entry a call. */
const TABLE = readFileSync(resolve(HERE, 'compiler/src/atomic.table'), 'utf8').split('\n').map((l) => l.trim()).filter((l) => l && !l.startsWith('#')).flatMap((line) => {
  const [names, signature, instruction] = line.split('|').map((p) => p.trim());
  const [params, result] = signature.split('>').map((p) => p.trim());
  const widths = /T/.test(signature) ? WIDTHS : [['', '', '']];
  return names.split(/\s+/).flatMap((name) => widths.map(([end, t, w]) => {
    const of = (p) => (p === 'T' ? t : p === 'M' ? 'i32' : p);
    return { name: end ? `${name}_${end}` : name, params: params ? params.split(/\s+/).map(of) : [], result: of(result) || 'void', instruction: instruction.replace('{t}', t).replace('{w}', w).replace('{u}', w ? '_u' : '').replace('{name}', name) };
  }));
});

lang('atomic: every call of the table is its instruction, and Binaryen takes each', () => {
  assert.equal(TABLE.length, 67, '9 kinds of 7 widths, notify, wait32, wait64, fence');
  const entries = TABLE.filter((e) => !e.name.startsWith('wait')).map((e, i) => {
    const takes = e.params.map((p, at) => `p${at}: ${p}`), gives = e.params.map((_, at) => `p${at}`);
    return { source: `export function t${i}(${takes.join(', ')}): ${e.result} { ${e.result === 'void' ? '' : 'return '}atomic.${e.name}(${gives.join(', ')}); }`, wat: `(${e.instruction}${gives.length ? ' (local.get $p0)' : ')'}` };
  });
  build('atomic_table', `${ALONE}\n${entries.map((e) => e.source).join('\n')}`, THREADS);
  const wat = watOf('atomic_table');
  for (const e of entries) assert.ok(wat.includes(e.wat), `${e.source}: ${e.wat}`);
  const r = spawnSync(BIN, ['atomic-dts'], { encoding: 'utf8' });
  assert.equal(r.stdout, readFileSync(resolve(HERE, 'lang/atomic.d.ts'), 'utf8'), 'wtsc atomic-dts > lang/atomic.d.ts');
});

lang('atomic: on a memory that is not shared they read and write as the plain ones do', () => {
  const g = build('atomic_run', `${ALONE}
export function counter(at: i32, times: i32): i32 {
  atomic.store_i32(at, 0);
  for (let i = 0; i < times; i++) atomic.add_i32(at, 2);
  atomic.sub_i32(at, 1);
  return atomic.load_i32(at);
}
export function swap(at: i32, expected: i32, replacement: i32): i32 { return atomic.cmpxchg_i32(at, expected, replacement); }
export function bits(at: i32): i32 {
  store_i32(at, 0x0f0f);
  atomic.and_i32(at, 0x00ff); atomic.or_i32(at, 0x1000); atomic.xor_i32(at, 1);
  return atomic.xchg_i32(at, 7) + load_i32(at);
}
export function narrow(at: i32): i32 {
  atomic.store_u8(at, 0x1ff);
  const before = atomic.add_u8(at, 1);
  atomic.store_u16(at, -1, 2);
  return before * 0x1000000 + atomic.load_u8(at) + atomic.load_u16(at, 2);
}
export function wide(at: i32, x: i64): i64 {
  atomic.store_i64(at, x);
  atomic.add_i64_u32(at, 1);
  atomic.store_i64_u8(at, 0x7f, 7);
  return atomic.cmpxchg_i64(at, 0, 5) + atomic.load_i64_u16(at, 6);
}
export function wake(at: i32): i32 { atomic.fence(); return atomic.notify(at, 1); }
`, THREADS);
  const wat = watOf('atomic_run');
  assert.match(wat, /\(i32\.atomic\.store16 offset=2 /);
  assert.match(wat, /\(i64\.atomic\.load16_u offset=6 /);
  assert.equal(g.counter(64, 10), 19);
  assert.equal(g.swap(64, 19, 5), 19);
  assert.equal(g.swap(64, 19, 6), 5, 'not what was expected: nothing is written');
  assert.equal(g.bits(128), 0x100e + 7);
  assert.equal(g.narrow(256), (0xff * 0x1000000 + 0xffff) | 0);
  assert.equal(g.wide(512, 0xffffffffn), 0x7f00_0000_0000_0000n + 0x7f00n, 'the low 32 bits wrap alone');
  assert.equal(g.wake(64), 0, 'nobody waits');
});

lang('atomic: the memory is named after the arguments, as of load_i32; wait is for a shared memory', () => {
  const memory = new WebAssembly.Memory({ initial: 1 }), other = new WebAssembly.Memory({ initial: 1 });
  const g = buildFiles('atomic_two', { 'a.wts': `${TWO}
export function put(at: i32, x: i32): i32 { atomic.store_i32(at, x, 4, other); return atomic.add_i32(at, 1, 4, other) + atomic.load_i32(at, memory); }
export function wake(at: i32): i32 { return atomic.notify(at, 1, other); }
` }, { passes: THREADS, imports: { env: { memory, other } } });
  assert.match(watOf('atomic_two'), /\(i32\.atomic\.store \$other offset=4 /);
  assert.match(watOf('atomic_two'), /\(memory\.atomic\.notify \$other /);
  assert.equal(g.put(8, 41), 41);
  assert.equal(new Int32Array(other.buffer)[3], 42);
  assert.equal(new Int32Array(memory.buffer)[2], 0);
  assert.equal(g.wake(8), 0);
  refuses('atomic_wait32', `${ALONE}\nexport function f(at: i32): i32 { return atomic.wait32(at, 0, i64(-1)); }`, /atomic\.wait32 waits on a shared memory only/);
  refuses('atomic_wait64', `${ALONE}\nexport function f(at: i32, x: i64): i32 { return atomic.wait64(at, x, i64(1000)); }`, /atomic\.wait64 waits on a shared memory only/);
  refuses('atomic_none', 'export function f(at: i32): i32 { return atomic.load_i32(at); }', /no memory is imported/);
  refuses('atomic_offset', `${ALONE}\nexport function f(at: i32): i32 { return atomic.load_i32(at, at); }`, /an offset, a constant number, and a memory/);
  refuses('atomic_name', `${ALONE}\nexport function f(at: i32): i32 { return (atomic as any).load_f32(at); }`, /no atomic instruction|not in the subset/);
});

lang('a module without them names none of them', () => {
  build('plain_module', `${ALONE}\nexport function f(at: i32): i32 { store_i32(at, 3); return load_i32(at) + (at > 0 ? 1 : 2); }`);
  assert.doesNotMatch(watOf('plain_module'), /atomic|i31|extend\d|metadata|memory\.(size|grow)/);
});

lang('i31: a local, a parameter, a result, a field, what an array holds; unknown and back', () => {
  const g = build('i31', `
class Box { v: i31; w: i31 | null = null; constructor(v: i31) { this.v = v; } }
export function make(x: i32): i31 { return i31(x); }
export function signed(v: i31): i32 { return i31.get_s(v); }
export function unsigned(v: i31): i32 { return i31.get_u(v); }
export function kept(x: i32): i32 {
  const b = new Box(i31(x));
  const a = new Array<i31 | null>(2);
  a[1] = b.v;
  const none: i31 | null = b.w;
  const v: i31 = a[1]!;
  return (none == null && a[0] == null ? 1000 : 0) + i31.get_s(v);
}
export function around(x: i32): i32 {
  const u: unknown = i31(x);
  const b: unknown = new Box(i31(1));
  return (is<i31>(u) ? 100 : 0) + (is<i31>(b) ? 10 : 0) + i31.get_s(u as i31);
}
export function same(a: i32, b: i32): bool { return i31(a) == i31(b); }
`);
  const wat = watOf('i31');
  assert.match(wat, /\(ref\.i31 \(local\.get \$x\)\)/);
  assert.match(wat, /\(i31\.get_s \(local\.get \$v\)\)/);
  assert.match(wat, /\(i31\.get_u \(local\.get \$v\)\)/);
  assert.match(wat, /\(field \$v \(mut \(ref i31\)\)\) \(field \$w \(mut \(ref null i31\)\)\)/); // i31, and i31 | null
  assert.match(wat, /\(ref\.test \(ref i31\) /);
  assert.equal(g.make(-5), -5, 'JavaScript sees a number');
  assert.equal(g.signed(-5), -5);
  assert.equal(g.unsigned(-1), 0x7fffffff);
  assert.equal(g.signed(g.make(0x40000000)), -0x40000000, 'bit 30 is the sign');
  assert.equal(g.kept(7), 1007);
  assert.equal(g.around(-3), 97);
  assert.equal(g.same(4, 4), 1);
  assert.equal(g.same(4, 5), 0);
  refuses('i31_number', 'export function f(x: i32): i32 { const v: i31 = i31(x); return i31.get_s(x as any); }', /i32 given where i31 is needed|not in the subset/);
});

lang('sign extension: extend8_s, extend16_s and extend32_s are the instructions', () => {
  const g = build('extend', `
export function b(x: i32): i32 { return extend8_s(x); }
export function h(x: i32): i32 { return extend16_s(x); }
export function wb(x: i64): i64 { return extend8_s(x); }
export function wh(x: i64): i64 { return extend16_s(x); }
export function ww(x: i64): i64 { return extend32_s(x); }
`);
  const wat = watOf('extend');
  for (const op of ['i32.extend8_s', 'i32.extend16_s', 'i64.extend8_s', 'i64.extend16_s', 'i64.extend32_s']) assert.ok(wat.includes(`(${op} (local.get $x))`), op);
  assert.equal(g.b(0x180), -128);
  assert.equal(g.h(0x1ffff), -1);
  assert.equal(g.wb(0xffn), -1n);
  assert.equal(g.wh(0x7fffn), 0x7fffn);
  assert.equal(g.ww(0x1_8000_0000n), -0x8000_0000n);
  refuses('extend_i32', 'export function f(x: i32): i32 { return i32(extend32_s(x as any)); }', /extend32_s\(x\) takes an i64|not in the subset/);
});

lang('memory_size and memory_grow', () => {
  const g = build('memory_pages', `${ALONE}
export function pages(): i32 { return memory_size(); }
export function more(n: i32): i32 { return memory_grow(n); }
`);
  assert.match(watOf('memory_pages'), /\(memory\.size\)/);
  assert.match(watOf('memory_pages'), /\(memory\.grow \(local\.get \$n\)\)/);
  assert.equal(g.pages(), 1);
  assert.equal(g.more(2), 1);
  assert.equal(g.pages(), 3);
  const memory = new WebAssembly.Memory({ initial: 1, maximum: 1 }), other = new WebAssembly.Memory({ initial: 2, maximum: 4 });
  const two = buildFiles('memory_pages_two', { 'a.wts': `${TWO}
export function pages(): i32 { return memory_size(other) * 10 + memory_size(memory); }
export function more(n: i32): i32 { return memory_grow(n, other); }
export function full(): i32 { return memory_grow(1, memory); }
` }, { imports: { env: { memory, other } } });
  assert.match(watOf('memory_pages_two'), /\(memory\.grow \$other /);
  assert.equal(two.pages(), 21);
  assert.equal(two.more(1), 2);
  assert.equal(two.full(), -1);
  assert.equal(other.buffer.byteLength, 3 * 65536);
  refuses('memory_pages_which', `${TWO.replace('../', './')}\nexport function f(): i32 { return memory_size(); }`, /several memories/);
});

const HINTED = (likely, unlikely) => `
export function sum(n: i32): i32 {
  let s = 0;
  for (let i = 0; ${likely}(i < n); i++) { if (${unlikely}(i % 7 == 0)) s += 100; else s += i; }
  let k = n;
  while (${likely}(k > 0)) { s += ${unlikely}(k == 3) ? 1000 : 1; k--; }
  do { s++; k++; } while (${unlikely}(k < 2));
  const usual: bool = ${likely}(s > 0);
  return usual ? s : -s;
}`;

lang('likely and unlikely: an annotation before the branch, and the same result with and without', () => {
  const g = build('hints', HINTED('likely', 'unlikely'), ['-O1']);
  const plain = build('hints_none', HINTED('', ''), ['-O1']);
  const wat = watOf('hints');
  assert.match(wat, /\(@metadata\.code\.branch_hint "\\00"\) \(br_if \$brk\.\d+ \(i32\.eqz \(i32\.lt_s /, 'likely to go on: unlikely to leave');
  assert.match(wat, /\(@metadata\.code\.branch_hint "\\00"\) \(if \(i32\.eq /);
  assert.match(wat, /\(@metadata\.code\.branch_hint "\\00"\) \(if \(result i32\) \(i32\.eq /);
  assert.match(wat, /\(@metadata\.code\.branch_hint "\\00"\) \(br_if \$loop\.\d+ \(i32\.lt_s /);
  assert.equal((wat.match(/branch_hint "\\00"/g) ?? []).length, 5, 'four that are unlikely, and the while that is likely to go on');
  assert.equal((wat.match(/branch_hint/g) ?? []).length, 5, 'a value that is no test has none');
  assert.doesNotMatch(watOf('hints_none'), /branch_hint/);
  for (const n of [0, 1, 3, 4, 50]) assert.equal(g.sum(n), plain.sum(n), `sum(${n})`);
  assert.ok(readFileSync(resolve(OUT, 'hints.wasm'), 'latin1').includes('metadata.code.branch_hint'), 'Binaryen 132 keeps the section, with no flag for it');
  assert.ok(!readFileSync(resolve(OUT, 'hints_none.wasm'), 'latin1').includes('metadata.code.branch_hint'));
  const mine = build('hints_own', 'function likely(x: i32): bool { return x > 2; }\nexport function f(x: i32): i32 { if (likely(x)) return 1; return 0; }');
  assert.doesNotMatch(watOf('hints_own'), /branch_hint/, 'a function of the source with that name is that function');
  assert.equal(mine.f(3), 1);
});

lang('an exported function takes and gives an i64 as a BigInt', () => {
  const g = build('bigint', 'export function mix(a: i64, b: i64, n: i32): i64 { return a * b + i64(n); }\nexport function low(a: i64): i32 { return i32(a); }');
  assert.equal(g.mix(0x1_0000_0000n, 3n, -1), 0x2_ffff_ffffn);
  assert.equal(g.mix(-(2n ** 63n), 1n, 0), -(2n ** 63n));
  assert.equal(typeof g.mix(1n, 1n, 1), 'bigint');
  assert.equal(g.low(0x1_0000_0005n), 5);
  assert.throws(() => g.mix(1, 2n, 0), TypeError, 'a number is no BigInt');
});

lang('i31: a variable at the top starts as i31(a constant); typeId<i31>(); a function of a declared module takes and gives one', () => {
  const g = buildFiles('i31_top', { 'a.wts': `${outside('env', 'export function next(x: i31): i31;', 'next', '../')}
const K: i32 = 6;
let a: i31 = i31(K + 1);
let b: i31 | null = null;
const c: i31 = i31(-2);
export function top(): i32 { return i31.get_s(a) * 10 + i31.get_s(c) + (b === null ? 100 : 0); }
export function id(): i32 { return typeId<i31>(); }
export function far(x: i32): i32 { b = next(i31(x)); return i31.get_s(b!); }
` }, { imports: { env: { next: (x) => x + 1 } } });
  assert.equal(g.top(), 168);
  assert.equal(g.id(), 10);
  assert.equal(g.far(41), 42);
  const wat = watOf('i31_top');
  assert.match(wat, /\(global \$a \(mut \(ref null i31\)\) \(ref\.i31 \(i32\.const 7\)\)\)/);
  assert.match(wat, /\(import "env" "next" \(func \$next \(param \(ref i31\)\) \(result \(ref i31\)\)\)\)/);
  refuses('i31_top_call', 'function k(): i32 { return 1; }\nlet a: i31 = i31(k());', /./);
});

lang('atomic.wait on a declared SharedMemory, beside a memory that is not shared: it says why it did not sleep, and a notify of another thread wakes it', async () => {
  const source = `${outside('env', 'export const memory: Memory; export const shared: SharedMemory;', 'memory, shared', '../')}
export function put(at: i32, x: i32): i32 { atomic.store_i32(at, x, shared); store_i32(at, x + 1, memory); return load_i32(at, memory); }
export function nap(at: i32, expected: i32): i32 { return atomic.wait32(at, expected, i64(0), shared); }
export function sleep(at: i32): i32 { return atomic.wait32(at, 0, i64(-1), shared); }
export function wake(at: i32): i32 { return atomic.notify(at, 1, shared); }
`;
  const shared = new WebAssembly.Memory({ initial: 1, maximum: 65536, shared: true });
  const g = buildFiles('atomic_shared', { 'a.wts': source }, { args: ['--features=+threads'], passes: THREADS, imports: { env: { memory: new WebAssembly.Memory({ initial: 1 }), shared } } });
  assert.match(watOf('atomic_shared'), /\(memory\.atomic\.wait32 \$shared /);
  assert.equal(g.put(16, 5), 6);
  assert.equal(new Int32Array(shared.buffer)[4], 5);
  assert.equal(g.nap(16, 5), 2, 'timed out');
  assert.equal(g.nap(16, 4), 1, 'not the value that was expected');
  refuses('atomic_wait_plain', `${ALONE}\nexport function f(at: i32): i32 { return atomic.wait32(at, 0, i64(0)); }`, /this memory is not declared shared/);
  // another thread sleeps on the word at 32; this one wakes it
  const { Worker } = await import('node:worker_threads');
  const worker = new Worker(`const { workerData: d, parentPort } = require('node:worker_threads');
    const g = new WebAssembly.Instance(new WebAssembly.Module(d.bytes), { env: { memory: new WebAssembly.Memory({ initial: 1 }), shared: d.shared } }).exports;
    parentPort.postMessage(g.sleep(32));`, { eval: true, workerData: { bytes: readFileSync(resolve(OUT, 'atomic_shared.wasm')), shared } });
  const slept = new Promise((done, fail) => { worker.once('message', done); worker.once('error', fail); });
  let woken = 0;
  for (let i = 0; i < 2000 && woken === 0; i++) { woken = g.wake(32); if (woken === 0) await new Promise((r) => setTimeout(r, 5)); }
  assert.equal(woken, 1, 'one thread was waiting');
  assert.equal(await slept, 0, 'woken by the notify');
  await worker.terminate();
});

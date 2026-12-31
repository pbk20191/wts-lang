// SIMD: the type v128 and the instructions of compiler/src/simd.table, each a call that is that instruction.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { BIN, FIXTURES, G, OPT, OUT, STRINGS, buildFiles, lang, opt, outside, refuses } from './helpers.mjs';

const HERE = resolve(import.meta.dirname, '..');
const MEMORY = outside('env', 'export const memory: Memory;', 'memory', '../');
const ALONE = outside('env', 'export const memory: Memory;', 'memory');

/** The table, as the compiler reads it: one entry a call. */
const TABLE = readFileSync(resolve(HERE, 'compiler/src/simd.table'), 'utf8').split('\n').map((l) => l.trim()).filter((l) => l && !l.startsWith('#')).flatMap((line) => {
  const [spaces, signature, names, relaxed] = line.split('|').map((p) => p.trim());
  const [params, result] = signature.split('>').map((p) => p.trim());
  return spaces.split(/\s+/).flatMap((space) => names.split(/\s+/).map((n) => {
    const [name, instruction = `${space}.${name}`] = n.split('=');
    return { space, name, instruction, params: params ? params.split(/\s+/) : [], result, relaxed: relaxed === 'relaxed' };
  }));
});
const LANES = { i8x16: 16, i16x8: 8, i32x4: 4, i64x2: 2, f32x4: 4, f64x2: 2 };
const TYPES = { v: 'v128', M: 'i32', '': 'void' };

/** A function that is the one call, and what the WAT of it holds. */
function shaped(e, i) {
  const takes = [], gives = [];
  let immediates = '';
  e.params.forEach((p, at) => {
    if (p.startsWith('L')) { const [, count = '1'] = p.slice(1).split('*'); for (let k = 0; k < +count; k++) gives.push('1'); immediates += ' 1'.repeat(+count); }
    else if (p.startsWith('K:')) { const n = LANES[p.slice(2)], one = p[2] === 'f' ? '1.5' : '1'; for (let k = 0; k < n; k++) gives.push(one); immediates += ` ${p.slice(2)}${` ${one}`.repeat(n)}`; }
    else { takes.push(`p${at}: ${TYPES[p] ?? p}`); gives.push(`p${at}`); }
  });
  const call = `${e.space}.${e.name}(${gives.join(', ')})`, result = TYPES[e.result] ?? e.result;
  return { source: `export function t${i}(${takes.join(', ')}): ${result} { ${result === 'void' ? '' : 'return '}${call}; }`, wat: `(${e.instruction}${immediates}${takes.length ? ' (local.get $p' : ')'}` };
}

lang('the table: every call is its instruction, and Binaryen takes each', () => {
  assert.equal(TABLE.filter((e) => !e.relaxed).length, 241, 'the 236 instructions of fixed-width SIMD, v128.const once for each of the six shapes');
  assert.equal(TABLE.filter((e) => e.relaxed).length, 20, 'the 20 instructions of relaxed SIMD');
  assert.equal(new Set(TABLE.map((e) => `${e.space}.${e.name}`)).size, TABLE.length);
  for (const relaxed of [false, true]) {
    const entries = TABLE.filter((e) => e.relaxed === relaxed).map(shaped);
    const name = relaxed ? 'simd_table_relaxed' : 'simd_table';
    buildFiles(name, { [`a.wts`]: `${MEMORY}\n${entries.map((e) => e.source).join('\n')}` }, { args: relaxed ? ['--features=relaxedSimd'] : [], passes: relaxed ? ['--enable-relaxed-simd'] : [], imports: { env: { memory: new WebAssembly.Memory({ initial: 1 }) } } });
    const wat = readFileSync(resolve(OUT, `${name}.wat`), 'utf8');
    for (const e of entries) assert.ok(wat.includes(e.wat), `${e.source}: ${e.wat}`);
  }
});

lang('what is written of the table is what lies there: lang/simd.d.ts, docs/simd.md', () => {
  for (const [command, file] of [['simd-dts', 'lang/simd.d.ts'], ['simd-doc', 'docs/simd.md']]) {
    const r = spawnSync(BIN, [command], { encoding: 'utf8' });
    assert.equal(r.stdout, readFileSync(resolve(HERE, file), 'utf8'), `wtsc ${command} > ${file}`);
  }
});

const SOURCE = `${MEMORY}
class Box { v: v128 = v128.i32x4(1, 2, 3, 4); w: v128; constructor() { this.w = i32x4.splat(9); } }
let kept: v128 = v128.i32x4(10, 20, 30, 40);
let empty: v128 = v128.i64x2(0, 0);
function twice(a: v128): v128 { return i32x4.add(a, a); }
export function add_i32(a: i32, b: i32, to: i32): void { v128.store(to, i32x4.add(v128.load(a), v128.load(b))); }
export function mul_i32(a: i32, b: i32, to: i32): void { v128.store(to, i32x4.mul(v128.load(a), v128.load(b))); }
export function madd_f32(a: i32, b: i32, c: i32, to: i32): void { v128.store(to, f32x4.add(f32x4.mul(v128.load(a), v128.load(b)), v128.load(c))); }
export function sqrt_min(a: i32, b: i32, to: i32): void { v128.store(to, f32x4.min(f32x4.sqrt(v128.load(a)), v128.load(b))); }
export function sat_u8(a: i32, b: i32, to: i32): void { v128.store(to, i8x16.add_sat_u(v128.load(a), v128.load(b))); }
export function q15(a: i32, b: i32, to: i32): void { v128.store(to, i16x8.q15mulr_sat_s(v128.load(a), v128.load(b))); }
export function dot(a: i32, b: i32, to: i32): void { v128.store(to, i32x4.dot_i16x8_s(v128.load(a), v128.load(b))); }
export function narrow(a: i32, b: i32, to: i32): void { v128.store(to, i16x8.narrow_i32x4_s(v128.load(a), v128.load(b))); }
export function trunc(a: i32, to: i32): void { v128.store(to, i32x4.trunc_sat_f32x4_s(v128.load(a))); }
export function promote(a: i32, to: i32): void { v128.store(to, f64x2.promote_low_f32x4(v128.load(a))); }
export function shifts(a: i32, by: i32, to: i32): void { const v = v128.load(a); v128.store(to, i32x4.shl(v, by)); v128.store(to, i32x4.shr_s(v, by), 16); v128.store(to + 32, i32x4.shr_u(v, by)); }
export function reversed(a: i32, to: i32): void { const v = v128.load(a); v128.store(to, i8x16.shuffle(v, v, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0)); }
export function swizzled(a: i32, by: i32, to: i32): void { v128.store(to, i8x16.swizzle(v128.load(a), v128.load(by))); }
export function chosen(a: i32, b: i32, to: i32): void { v128.store(to, v128.bitselect(v128.load(a), v128.load(b), v128.i32x4(-1, 0, 0xFFFF, 0))); }
export function lanes(x: i32): i32 { let v = i32x4.splat(x); v = i32x4.replace_lane(v, 2, x * 3); return i32x4.extract_lane(v, 0) + i32x4.extract_lane(v, 2) * 10; }
export function bytes(x: i32): i32 { const v = i8x16.splat(x); return i8x16.extract_lane_s(v, 15) * 1000 + i8x16.extract_lane_u(v, 0); }
export function wide(x: f64): f64 { return f64x2.extract_lane(f64x2.mul(f64x2.splat(x), v128.f64x2(2, 0.5)), 1) + f64(i32(i64x2.extract_lane(v128.i64x2(7, 5000000000), 1) / i64(1000000000))); }
export function mask(a: i32): i32 { return i32x4.bitmask(v128.load(a)); }
export function tests(a: i32): i32 { const v = v128.load(a); return (i32x4.all_true(v) ? 1 : 0) + (v128.any_true(v) ? 2 : 0); }
export function splats(a: i32, to: i32): void { v128.store(to, v128.load32_splat(a, 4)); v128.store(to, v128.load32_zero(a), 16); v128.store(to, v128.load16x4_u(a), 32); }
export function lane_of_memory(a: i32, to: i32): void { v128.store(to, v128.load32_lane(a, i32x4.splat(-1), 3)); v128.store16_lane(to + 16, v128.i16x8(1, 2, 3, 4, 5, 6, 7, 8), 6); }
export function constants(to: i32): void { v128.store(to, v128.f32x4(1.5, -2, 0, 1e10)); v128.store(to, v128.i8x16(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 255, -1), 16); }
export function held(to: i32): i32 {
  const b = new Box(), list: v128[] = [b.v, b.w, kept, empty];
  list[3] = twice(list[0]);
  b.v = i32x4.add(b.v, list[2]);
  kept = i32x4.add(kept, i32x4.splat(1));
  v128.store(to, b.v); v128.store(to, list[3], 16); v128.store(to, kept, 32); v128.store(to, list[1], 48);
  return list.length;
}`;

lang('v128 in locals, fields, arrays, variables at the top; instructions against what JavaScript computes', () => {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const g = buildFiles('simd_run', { 'a.wts': SOURCE }, { imports: { env: { memory } } });
  const i32s = new Int32Array(memory.buffer), f32s = new Float32Array(memory.buffer), u8s = new Uint8Array(memory.buffer), i16s = new Int16Array(memory.buffer), f64s = new Float64Array(memory.buffer);
  const A = 64, B = 128, C = 192, TO = 256, at = (view, address, n) => [...view.subarray(address / view.BYTES_PER_ELEMENT, address / view.BYTES_PER_ELEMENT + n)];
  const a = [7, -3, 0x7fffffff, 123456], b = [5, 9, 1, -1000];
  i32s.set(a, A / 4); i32s.set(b, B / 4);
  g.add_i32(A, B, TO); assert.deepEqual(at(i32s, TO, 4), a.map((x, i) => (x + b[i]) | 0));
  g.mul_i32(A, B, TO); assert.deepEqual(at(i32s, TO, 4), a.map((x, i) => Math.imul(x, b[i])));
  g.shifts(A, 3, TO); assert.deepEqual(at(i32s, TO, 12), [...a.map((x) => x << 3), ...a.map((x) => x >> 3), ...a.map((x) => (x >>> 3) | 0)]);
  assert.equal(g.mask(A), 0b0010);
  assert.equal(g.tests(A), 3);
  i32s.set([1, 0, 1, 1], A / 4); assert.equal(g.tests(A), 2);
  i32s.set([0, 0, 0, 0], A / 4); assert.equal(g.tests(A), 0);
  i32s.set([70000, -70000, 5, -5], A / 4); i32s.set([1, 2, 3, 4], B / 4);
  g.narrow(A, B, TO); assert.deepEqual(at(i16s, TO, 8), [32767, -32768, 5, -5, 1, 2, 3, 4]);
  i32s.set([0x11223344, 0x55667788, 0, 0], A / 4);
  g.splats(A, TO); assert.deepEqual(at(i32s, TO, 12), [0x55667788, 0x55667788, 0x55667788, 0x55667788, 0x11223344, 0, 0, 0, 0x3344, 0x1122, 0x7788, 0x5566]);
  g.lane_of_memory(A, TO); assert.deepEqual(at(i32s, TO, 4), [-1, -1, -1, 0x11223344]); assert.equal(i16s[(TO + 16) / 2], 7);
  const x = [1.5, -2.25, 100, 0.125], y = [4, 0.5, -3, 8], z = [0.25, 1, 2, -1];
  f32s.set(x, A / 4); f32s.set(y, B / 4); f32s.set(z, C / 4);
  g.madd_f32(A, B, C, TO); assert.deepEqual(at(f32s, TO, 4), x.map((v, i) => Math.fround(Math.fround(v * y[i]) + z[i])));
  g.trunc(A, TO); assert.deepEqual(at(i32s, TO, 4), x.map(Math.trunc));
  g.promote(A, TO); assert.deepEqual(at(f64s, TO, 2), [1.5, -2.25]);
  f32s.set([4, 2, 9, 0.25], A / 4); f32s.set([1, 9, 9, 9], B / 4);
  g.sqrt_min(A, B, TO); assert.deepEqual(at(f32s, TO, 4), [1, Math.fround(Math.sqrt(2)), 3, 0.5]);
  const p = Array.from({ length: 16 }, (_, i) => i * 17), q = Array.from({ length: 16 }, (_, i) => 255 - i * 13);
  u8s.set(p, A); u8s.set(q, B);
  g.sat_u8(A, B, TO); assert.deepEqual(at(u8s, TO, 16), p.map((v, i) => Math.min(255, v + q[i])));
  g.reversed(A, TO); assert.deepEqual(at(u8s, TO, 16), p.toReversed());
  const by = [3, 0, 15, 16, 200, 1, 1, 2, 7, 7, 9, 31, 4, 5, 6, 0];
  u8s.set(by, B); g.swizzled(A, B, TO); assert.deepEqual(at(u8s, TO, 16), by.map((k) => (k < 16 ? p[k] : 0)));
  const s = [16384, -16384, 32767, -32768, 100, 200, 300, 400], t = [16384, 16384, 32767, -32768, -5, 6, -7, 8];
  i16s.set(s, A / 2); i16s.set(t, B / 2);
  g.q15(A, B, TO); assert.deepEqual(at(i16s, TO, 8), s.map((v, i) => Math.max(-32768, Math.min(32767, (v * t[i] + 0x4000) >> 15))));
  g.dot(A, B, TO); assert.deepEqual(at(i32s, TO, 4), [0, 2, 4, 6].map((i) => s[i] * t[i] + s[i + 1] * t[i + 1]));
  i32s.set([0x12345678, 1, 0x12345678, 3], A / 4); i32s.set([-1, 2, 0x0FEDCBA9, 4], B / 4);
  g.chosen(A, B, TO); assert.deepEqual(at(i32s, TO, 4), [0x12345678, 2, 0x0FED5678, 4]);
  assert.equal(g.lanes(4), 4 + 120);
  assert.equal(g.bytes(200), -56 * 1000 + 200);
  assert.equal(g.wide(3), 1.5 + 5);
  g.constants(TO); assert.deepEqual(at(f32s, TO, 4), [1.5, -2, 0, 1e10].map(Math.fround)); assert.deepEqual(at(u8s, TO + 16, 16), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 255, 255]);
  assert.equal(g.held(TO), 4);
  assert.deepEqual(at(i32s, TO, 16), [11, 22, 33, 44, 2, 4, 6, 8, 11, 21, 31, 41, 9, 9, 9, 9]);
  g.held(TO); assert.deepEqual(at(i32s, TO + 32, 4), [12, 22, 32, 42]);
});

lang('relaxed SIMD: refused without --features=relaxedSimd, an instruction with it', () => {
  const source = `${MEMORY}\nexport function madd(a: i32, b: i32, c: i32, to: i32): void { v128.store(to, f32x4.relaxed_madd(v128.load(a), v128.load(b), v128.load(c))); }`;
  assert.throws(() => buildFiles('simd_relaxed_off', { 'a.wts': source }), /f32x4\.relaxed_madd is relaxed SIMD.*--features=relaxedSimd allows it/);
  const memory = new WebAssembly.Memory({ initial: 1 });
  const g = buildFiles('simd_relaxed_on', { 'a.wts': source }, { args: ['--features=relaxedSimd'], passes: ['--enable-relaxed-simd'], imports: { env: { memory } } });
  assert.match(readFileSync(resolve(OUT, 'simd_relaxed_on.wat'), 'utf8'), /\(f32x4\.relaxed_madd \(v128\.load/);
  const f32s = new Float32Array(memory.buffer);
  f32s.set([1, 2, 3, 4, 5, 6, 7, 8, 0.5, 0.25, -1, 100], 16);
  g.madd(64, 80, 96, 128);
  assert.deepEqual([...f32s.subarray(32, 36)], [5.5, 12.25, 20, 132]);
});

lang('what is refused: a lane that is no constant or outside, null, unknown, an operator, a name that is none', () => {
  refuses('simd_lane_out', `export function f(v: v128): i32 { return i32x4.extract_lane(v, 4); }`, /a constant from 0 to 3 is needed here/);
  refuses('simd_lane_var', `export function f(v: v128, i: i32): i32 { return i32x4.extract_lane(v, i); }`, /a constant from 0 to 3 is needed here/);
  refuses('simd_shuffle_out', `export function f(v: v128): v128 { return i8x16.shuffle(v, v, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 32); }`, /a constant from 0 to 31 is needed here/);
  refuses('simd_const_out', `export function f(): v128 { return v128.i8x16(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 256); }`, /a constant from -128 to 255 is needed here/);
  refuses('simd_count', `export function f(v: v128): v128 { return i32x4.add(v); }`, /i32x4\.add: 2 arguments are needed|TS2554/);
  refuses('simd_kind', `export function f(v: v128): v128 { return i32x4.add(v, 1); }`, /i32 given where v128 is needed|TS2345/);
  refuses('simd_null', `export function f(v: v128 | null): void {}`, /the type v128 \| null is not in the subset/);
  refuses('simd_unknown', `export function f(v: v128): unknown { return v; }`, /v128 returned where unknown is needed/);
  refuses('simd_operator', `export function f(a: v128, b: v128): v128 { return a + b; }`, /./);
  refuses('simd_name', `export function f(a: v128): v128 { return i32x4.sqrt(a); }`, /i32x4\.sqrt is no instruction of SIMD|TS2339/);
  refuses('simd_global', `let g: v128 = i32x4.splat(1 + 2);\nexport function f(): v128 { return g; }`, /a v128 at the top starts as a constant/);
  refuses('simd_no_memory', `export function f(): v128 { return v128.load(0); }`, /no memory is imported/);
  refuses('simd_offset', `${ALONE}\nexport function f(a: i32): v128 { return v128.load(a, a); }`, /an offset, a constant number, and a memory/);
});

lang('a kernel of kernels/, written in the subset, gives what the WAT gives', (t) => {
  const kernel = resolve(HERE, '../kernels/core.simd.wat');
  let original;
  try { original = readFileSync(kernel); } catch { return t.skip('kernels/core.simd.wat is of the host project: not here'); }
  assert.ok(original.length > 0);
  opt([kernel, '--enable-simd', '--enable-bulk-memory', '--enable-nontrapping-float-to-int', '-o', resolve(OUT, 'core.simd.wasm')]);
  const r = spawnSync(BIN, ['build', resolve(FIXTURES, 'xform_vec4.wts'), '-o', resolve(OUT, 'xform_vec4.wat')], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const wat = readFileSync(resolve(OUT, 'xform_vec4.wat'), 'utf8');
  assert.match(wat, /\(v128\.load offset=48 \(local\.get \$m\)\)/);
  assert.match(wat, /\(i8x16\.shuffle 12 13 14 15 12 13 14 15 12 13 14 15 12 13 14 15 \(local\.get \$v\) \(local\.get \$v\)\)/);
  opt([resolve(OUT, 'xform_vec4.wat'), ...G, '-O3', '-o', resolve(OUT, 'xform_vec4.wasm')]);
  const run = (file, fill) => {
    const memory = new WebAssembly.Memory({ initial: 256, maximum: 1024 });
    const f32s = new Float32Array(memory.buffer);
    fill(f32s);
    const g = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, file)), STRINGS), { env: { memory } }).exports;
    return (m, src, dst, n) => { g.wk_xform_vec4(m, src, dst, n); return [...new Uint32Array(memory.buffer, dst, n * 4)]; };
  };
  let seed = 12345;
  const random = () => { seed = (Math.imul(seed, 1103515245) + 12345) | 0; return (seed >> 8) / 65536; };
  const values = Array.from({ length: 16 + 4 * 9 }, random);
  values[16 + 4] = Infinity; values[16 + 9] = -0; values[16 + 14] = 1e-40; values[16 + 19] = NaN;
  const fill = (f32s) => f32s.set(values, 1024 / 4);
  for (const [n, dst] of [[0, 4096], [1, 4096], [9, 4096], [9, 1024 + 64]]) {
    assert.deepEqual(run('xform_vec4.wasm', fill)(1024, 1024 + 64, dst, n), run('core.simd.wasm', fill)(1024, 1024 + 64, dst, n), `n = ${n}, to ${dst}`);
  }
  assert.ok(OPT);
});

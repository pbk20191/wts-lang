// Data segments (compiler/src/segments.rs): a const array of numbers written out is a passive segment and one array.new_data when the
// module starts; a DataSegment is the bytes alone, for memory_init and data_drop. No segment is active.
import assert from 'node:assert/strict';
import { buildFiles, lang, outside, refuses, watOf } from './helpers.mjs';

const THREADS = ['--enable-threads'];

lang('a const array of numbers at the top: one segment, made an array once at the start; a read makes nothing', () => {
  const g = buildFiles('segment_array', { 'a.wts': `
const SCALE: readonly f32[] = [0.5, 1.5, -2.25, 4.0];
const BYTES: u8[] = [1, 2, 255, 0x80];
const SHORT: i16[] = [-2, 300];
const WIDE: i64[] = [1, -1];
const N: i32 = 3;
const INTS: i32[] = [N, N + 1, -7];
const DOUBLE: f64[] = [0.1, 1e300];
export function scale(i: i32): f32 { return SCALE[i]; }
export function same(): bool { return SCALE === SCALE; }
export function bytes(): i32 { return BYTES[2] + BYTES[3] + BYTES.length; }
export function short(): i32 { return SHORT[0] + SHORT[1]; }
export function wide(): i64 { return WIDE[0] + WIDE[1] * i64(4); }
export function ints(): i32 { return INTS[0] * 100 + INTS[1] * 10 + INTS[2]; }
export function double(i: i32): f64 { return DOUBLE[i]; }
` });
  assert.equal(g.scale(0), 0.5);
  assert.equal(g.scale(2), -2.25);
  assert.equal(g.same(), 1, 'the one array, at every read');
  assert.equal(g.bytes(), 255 + 128 + 4);
  assert.equal(g.short(), 298);
  assert.equal(g.wide(), -3n);
  assert.equal(g.ints(), 333);
  assert.equal(g.double(0), 0.1);
  assert.equal(g.double(1), 1e300);
  const wat = watOf('segment_array');
  assert.match(wat, /\(data \$data\.0 "\\00\\00\\00\\3f\\00\\00\\c0\\3f\\00\\00\\10\\c0\\00\\00\\80\\40"\)/);
  assert.match(wat, /\(data \$data\.1 "\\01\\02\\ff\\80"\)/);
  assert.match(wat, /\(global \$SCALE \(mut \(ref null \$arr\.\d+\)\) \(ref\.null \$arr\.\d+\)\)/);
  assert.match(wat, /\(func \$wts\.start\n  \(global\.set \$SCALE \(array\.new_data \$arr\.\d+ \$data\.0 \(i32\.const 0\) \(i32\.const 4\)\)\)/);
  assert.match(wat, /\(start \$wts\.start\)/);
  assert.equal(wat.match(/array\.new_data/g).length, 6, 'made in the start function and nowhere else');
  assert.doesNotMatch(wat, /array\.new_fixed|\(data [^$]|\(data \$data\.\d+ \(/, 'no active segment');
});

lang('a DataSegment is bytes alone: memory_init copies them into a memory that is named, a shared one too; data_drop; one that nothing uses is not there', () => {
  const source = `${outside('env', 'export const memory: Memory; export const shared: SharedMemory;', 'memory, shared', '../')}
const TABLE: DataSegment<f32> = [0.5, 1.5, 2.5];
const WORDS: DataSegment<u16> = [0x1234, 0xabcd];
const UNUSED: DataSegment<i32> = [1, 2, 3];
export function fill(to: i32): f32 { memory_init(TABLE, to, 4, 8, memory); return load_f32(to, memory) + load_f32(to + 4, memory); }
export function words(to: i32): i32 { memory_init(WORDS, to, 0, 4, shared); return load_i32(to, shared); }
export function drop(): void { data_drop(TABLE); }
`;
  const memory = new WebAssembly.Memory({ initial: 1 });
  const shared = new WebAssembly.Memory({ initial: 1, maximum: 16, shared: true });
  const g = buildFiles('segment_memory', { 'a.wts': source }, { args: ['--features=+threads,+multiMemory'], passes: THREADS, imports: { env: { memory, shared } } });
  assert.equal(new Uint8Array(memory.buffer).some((b) => b !== 0) || new Uint8Array(shared.buffer).some((b) => b !== 0), false, 'nothing is written when the module is made');
  assert.equal(g.fill(64), 4);
  assert.equal(g.words(32), 0xabcd1234 | 0);
  g.drop();
  assert.throws(() => g.fill(64), WebAssembly.RuntimeError, 'after data_drop');
  const wat = watOf('segment_memory');
  assert.match(wat, /\(memory\.init \$memory \$data\.0 /);
  assert.match(wat, /\(memory\.init \$shared \$data\.1 /);
  assert.match(wat, /\(data\.drop \$data\.0\)/);
  assert.equal(wat.match(/\(data \$/g).length, 2, 'the one that nothing uses is not in the module');
  assert.doesNotMatch(wat, /\(start|\$TABLE|\$UNUSED/);
  const ALONE = outside('env', 'export const memory: Memory;', 'memory');
  refuses('segment_value', `${ALONE}\nconst S: DataSegment<i32> = [1];\nexport function f(): i32 { return S[0]; }`, /S|not/);
  refuses('segment_let', 'let S: DataSegment<i32> = [1];', /a data segment is a const of numbers written out/);
  refuses('segment_text', 'const S: DataSegment<string> = ["a"];', /a data segment holds numbers/);
  refuses('segment_array_given', `${ALONE}\nconst A: i32[] = [1];\nexport function f(): void { memory_init(A, 0, 0, 4); }`, /a data segment is named here/);
  refuses('segment_none', 'const S: DataSegment<i32> = [1];\nexport function f(): void { memory_init(S, 0, 0, 4); }', /no memory is imported/);
});

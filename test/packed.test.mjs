// Fields of one or two bytes (`x: u8` is `(field $x (mut i8))`), of classes of ours and of another Wasm module; and the array
// types of another module: those of plain numbers are `u8[]`, every other has a name.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, G, OUT, STRINGS, SUBSET_EXT, build, buildFiles, lang, opt, refuses, watOf } from './helpers.mjs';

const MERGE = process.env.WASM_MERGE;
const at = (f) => resolve(OUT, f);

lang('a field of i8, u8, i16 or u16 is kept in one or two bytes and read as an i32 with its sign', () => {
  const g = build('packed', `
class Voxel {
  readonly kind: u8; light: i8 = -3; height: u16 = 65535; low: i16;
  constructor(kind: i32, low: i32) { this.kind = kind; this.low = low; }
}
@open class Base { a: u8 = 250; }
class Sub extends Base { b: i8 = 1; }
export function start(): i32 { const v = new Voxel(200, -5); return v.kind * 1000 + v.light * 10 + v.low; }
export function height(): i32 { return new Voxel(0, 0).height; }
export function kept(n: i32): i32 { const v = new Voxel(0, 0); v.light = n; v.low = n; return v.light * 100000 + v.low; }
export function added(): i32 { const s = new Sub(); s.a += 10; s.b -= 2; s.a++; return s.a * 100 + s.b; }
`);
  assert.equal(g.start(), 200000 - 30 - 5);
  assert.equal(g.height(), 65535);
  assert.equal(g.kept(255), -100000 + 255, 'the low bits are kept, as in a place of an array');
  assert.equal(g.added(), 5 * 100 - 1);
  const wat = watOf('packed');
  assert.match(wat, /\(type \$Voxel \(sub final \(struct \(field \$kind i8\) \(field \$light \(mut i8\)\) \(field \$height \(mut i16\)\) \(field \$low \(mut i16\)\)\)\)\)/);
  assert.match(wat, /struct\.get_u \$Voxel \$kind/);
  assert.match(wat, /struct\.get_s \$Voxel \$light/);
  assert.match(wat, /struct\.get_u \$Voxel \$height/);
  refuses('packed-b1', 'export function f(a: u8): i32 { return a; }', /u8 is how a field or a place of an array is kept: a value is an i32/);
});

const M = `(module
  (type $Bytes (array (mut i8)))
  (rec
    (type $P (sub (struct (field $tag i8) (field $n (mut i16)) (field $data (ref $Bytes)) (field $kids (mut (ref null $Kids))))))
    (type $Kids (array (mut (ref null $P))))
  )
  (type $Sure (array (mut (ref $P))))
  (type $Words (array i32))
  (type $Rows (array (ref $Words)))
  (type $Loop (array (mut (ref null $Loop))))
  (func (export "make") (param $n i32) (result (ref $P))
    (struct.new $P (i32.const 200) (local.get $n) (array.new_fixed $Bytes 3 (i32.const 1) (i32.const 255) (i32.const 3)) (ref.null $Kids)))
  (func (export "tag") (param $p (ref $P)) (result i32) (struct.get_u $P $tag (local.get $p)))
  (func (export "count") (param $k (ref null $Kids)) (result i32) (array.len (local.get $k)))
  (func (export "sum") (param $b (ref $Bytes)) (result i32) (local $i i32) (local $s i32)
    (loop $l (if (i32.lt_u (local.get $i) (array.len (local.get $b))) (then
      (local.set $s (i32.add (local.get $s) (array.get_u $Bytes (local.get $b) (local.get $i))))
      (local.set $i (i32.add (local.get $i) (i32.const 1))) (br $l))))
    (local.get $s))
  (func (export "words") (result (ref $Words)) (array.new_fixed $Words 3 (i32.const 10) (i32.const 20) (i32.const 30)))
  (func (export "rows") (param $w (ref $Words)) (result (ref $Rows)) (array.new_fixed $Rows 2 (local.get $w) (local.get $w)))
  (func (export "first") (param $s (ref $Sure)) (result (ref $P)) (array.get $Sure (local.get $s) (i32.const 0)))
  (func (export "loop") (param $l (ref null $Loop)))
)
`;
const MAIN = `import './a.d';
import { P, Kids, Sure, Words, Rows, make, tag, count, sum, words, rows, first } from "a";
export function fields(): i32 { const p = make(-2); p.n += 1; return p.tag * 1000000 + p.n; }
export function bytes(): i32 { const d = make(0).data; d[0] = 7; return sum(d) * 1000 + d[1]; }
export function own(): i32 { const b: u8[] = [5, 6]; return sum(b) + tag(new P(201, 0, b, null)); }
export function kids(): i32 {
  const k = new Array<P | null>(4) as Kids; return count(k);
}
export function family(): i32 {
  const a = make(1); const b = make(2);
  const k: Kids = [a, null, b];
  a.kids = k; k[1] = make(40);
  let s = 0;
  for (const c of k) { if (c !== null) s += c.n; }
  return s * 10 + count(a.kids);
}
export function sure(): i32 { const s: Sure = [make(9)]; s[0] = make(8); return first(s).n + s[0].n + s.length; }
export function read(): i32 { const w = words(); const r: Rows = rows(w); let s = 0; for (const x of r[1]) s += x; return s + w[2] + r.length; }
export function mine(): i32 { const w: Words = [4, 5]; return rows(w)[0][1]; }
export function copied(): i32 { const to = new Array<i32>(3); array_copy(to, 1, words(), 0, 2); return to[0] + to[1] * 10 + to[2]; }
`;
let declared = '';

lang('bind: arrays of plain numbers as T[], every other array type by its name; packed fields', () => {
  writeFileSync(at('a.wat'), M);
  opt([at('a.wat'), ...G, '-g', '-o', at('a.wasm')]);
  const r = spawnSync(BIN, ['bind', at('a.wasm'), '--module', 'a', '-o', at(`a.d${SUBSET_EXT}`)], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  declared = readFileSync(at(`a.d${SUBSET_EXT}`), 'utf8');
  assert.match(declared, /export class P \{ readonly tag: u8; n: u16; readonly data: u8\[\]; kids: Kids \| null; constructor\(tag: u8, n: u16, data: u8\[\], kids: Kids \| null\); \}/);
  assert.match(declared, /export interface Kids extends Array<P \| null> \{\}/);
  assert.match(declared, /export interface Sure extends Array<P> \{\}/);
  assert.match(declared, /export interface Words extends ReadonlyArray<i32> \{\}/);
  assert.match(declared, /export interface Rows extends ReadonlyArray<Words> \{\}/);
  assert.match(declared, /export function sum\(p0: u8\[\]\): i32;/);
  assert.match(declared, /not here: Loop /);
  assert.match(declared, /not here: loop /);
  assert.doesNotMatch(declared, /Bytes/);
  // the binary has no sign: the declaration may say the other one
  declared = declared.replaceAll('n: u16', 'n: i16');
});

lang('the arrays and the packed fields of another module: read, written, made here, given back, with no cast', () => {
  const a = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('a.wasm')), STRINGS)).exports;
  const g = buildFiles('packedforeign', { [`main${SUBSET_EXT}`]: MAIN, [`a.d${SUBSET_EXT}`]: declared }, { args: [`--wasm=a=${at('a.wasm')}`], imports: { a } });
  const check = (g) => {
    assert.equal(g.fields(), 200 * 1000000 - 1);
    assert.equal(g.bytes(), (7 + 255 + 3) * 1000 + 255);
    assert.equal(g.own(), 11 + 201, 'our u8[] is their array type');
    assert.equal(g.kids(), 4);
    assert.equal(g.family(), 43 * 10 + 3);
    assert.equal(g.sure(), 8 + 8 + 1);
    assert.equal(g.read(), 60 + 30 + 2);
    assert.equal(g.mine(), 5);
    assert.equal(g.copied(), 100 + 20);
  };
  check(g);
  const wat = watOf('packedforeign');
  assert.match(wat, /struct\.get_u \$a:P \$tag/);
  assert.match(wat, /struct\.get_s \$a:P \$n/);
  assert.match(wat, /array\.new_fixed \$a:Kids 3/);
  assert.match(wat, /array\.new_default \$a:Kids/);
  assert.match(wat, /array\.copy \$arr\.\d+ \$a:Words/);
  assert.doesNotMatch(wat, /ref\.cast/);
  if (!MERGE) return;
  const m = spawnSync(MERGE, [at('a.wasm'), 'a', at('packedforeign.wasm'), 'main', ...G, '--enable-multimemory', '-o', at('packedforeign.merged.wasm')], { encoding: 'utf8' });
  assert.equal(m.status, 0, m.stderr);
  check(new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('packedforeign.merged.wasm')), STRINGS)).exports);
});

lang('refused: a write to an array that is not written, another element than the binary has, two array types for one another', () => {
  const env = { ...process.env, WTSC_CHECK: '' };
  const bad = (name, body, text, re) => {
    writeFileSync(at(`${name}${SUBSET_EXT}`), `import './${name}.d';\nimport { P, Kids, Sure, Words, make, words } from "a";\n${body}\n`);
    writeFileSync(at(`${name}.d${SUBSET_EXT}`), text);
    const r = spawnSync(BIN, ['build', at(`${name}${SUBSET_EXT}`), `--wasm=a=${at('a.wasm')}`], { encoding: 'utf8', env });
    assert.notEqual(r.status, 0, name);
    assert.match(r.stderr, re);
  };
  bad('pf-b1', 'export function f(): void { words()[0] = 1; }', declared, /a:Words is not written/);
  bad('pf-b2', 'export function f(): void { array_fill(words(), 0, 1, 1); }', declared, /a:Words is not written/);
  bad('pf-b3', 'export function f(): i32 { return words()[0]; }', declared.replace('Words extends ReadonlyArray<i32>', 'Words extends Array<i32>'), /Words of .*a\.wasm is an array of i32 that is not written: the declaration says another thing/);
  bad('pf-b4', 'export function f(w: Words): i32 { return w.length; }', declared.replace('Words extends ReadonlyArray<i32>', 'Words extends ReadonlyArray<f32>'), /the declaration says another thing than the binary/);
  bad('pf-b5', 'export function f(k: Kids): Sure { return k; }', declared, /a:Kids .*a:Sure|a:Sure .*a:Kids/);
  bad('pf-b6', 'export function f(): Kids { const p: (P | null)[] = [null]; return p; }', declared, /a:Kids/);
  bad('pf-b7', 'export function f(): Sure { return new Array<P>(3) as Sure; }', declared, /a:Sure holds references that are never null: it is written out, \[a, b\]/);
  bad('pf-b8', 'export function f(p: P): i32 { return p.tag; }', declared.replace('readonly tag: u8', 'readonly tag: u16').replace('(tag: u8', '(tag: u16'), /the declaration says another thing than the binary/);
  bad('pf-b9', 'export function f(p: P): i32 { return p.tag; }', declared.replace('readonly tag: u8', 'readonly tag: i32').replace('(tag: u8', '(tag: i32'), /the declaration says another thing than the binary/);
});

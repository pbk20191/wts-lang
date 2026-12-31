// @vectorize before a loop over the rows of views (compiler/src/vectorize.rs); how many rows a view has, and --debug-checks (views.rs).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { OUT, buildFiles, lang, refuses, watOf } from './helpers.mjs';

const VIEWS = `const heap = new Memory(1, 1);
@view(4) class Floats { [i: i32]: f32; }
@view(4) class Ints { [i: i32]: i32; }
@view(8) class Doubles { [i: i32]: f64; }
@view(8) class Longs { [i: i32]: i64; }
@view(4, "f32") class Kept { [i: i32]: f64; }
export function put(p: i32, x: f32): void { store_f32(p, x); }
export function get(p: i32): f32 { return load_f32(p); }
export function puti(p: i32, x: i32): void { store_i32(p, x); }
export function geti(p: i32): i32 { return load_i32(p); }
`;
const LOOPS = `
export function saxpy(y: Floats, x: Floats, k: f32, a: i32, n: i32): void { @vectorize for (let i = a; i < n; i++) { y[i] += k * x[i]; } }
export function blur(y: Floats, x: Floats, n: i32): void { @vectorize for (let i = 1; i < n - 1; i++) { const m = (x[i - 1] + x[i + 1]) / 2.0; y[i] = Math.max(Math.sqrt(Math.abs(m)), -x[i]) - f32(n); } }
export function sum(x: Ints, n: i32): i32 { let s = 5; @vectorize for (let i: i32 = 0; i < n; i += 1) s += (x[i] ^ i) * 3 + (x[i] >> 2); return s; }
export function longs(y: Longs, x: Longs, n: i32): i64 { let s: i64 = 0; @vectorize for (let i = 0; i < n; i++) { const t = x[i] * 7 - 1; y[i] = -t; s += t; } return s; }
export function halves(y: Doubles, n: i32): void { @vectorize for (let i = 0; i < n; i++) y[i] = y[i] * 0.5 + 1.25; }
export function two(y: Ints, z: Ints, x: Ints, n: i32): void { @vectorize for (let i = 0; i < n; i++) { y[i] = x[i] + 1; z[i] = y[i] * 2; } }
`;

lang('@vectorize: the same bytes as the loop without it, for every length, start and overlap', () => {
  const plain = LOOPS.replaceAll('@vectorize ', '');
  const make = (name, text, passes = []) => buildFiles(name, { 'a.wts': VIEWS + text }, { passes });

  const a = make("vec", LOOPS), b = make("vec_plain", plain);
  const c = buildFiles('vec_opt', { 'a.wts': VIEWS + LOOPS }, { passes: ['-O3'] });
  const run = (g, name, ...args) => {
    for (let i = 0; i < 160; i++) g.puti(i * 4, name === 'saxpy' || name === 'blur' ? new Int32Array(new Float32Array([(i * 7919 % 101) / 3 - 9]).buffer)[0] : Math.imul(i + 3, 0x9e3779b1));
    const gives = g[name](...args), all = [];
    for (let i = 0; i < 160; i++) all.push(g.geti(i * 4));
    return [gives, all];
  };
  const calls = [];
  for (let n = 0; n <= 13; n++) {
    for (const by of [0, 4, 8, 12, 16, 20, 200, -4, -12, -16]) {
      calls.push(['saxpy', 80 + by, 80, 1.7, 0, n], ['blur', 80 + by, 80, n], ['two', 240, 80 + by, 80, n], ['two', 80 + by, 240, 80, n]);
      if (by % 8 === 0) calls.push(['longs', 80 + by, 80, n]);
    }
    calls.push(['saxpy', 200, 80, 0.1, 3, n], ['sum', 80, n], ['halves', 80, n], ['saxpy', 200, 80, 0.1, -3, n]);
  }
  for (const [name, ...args] of calls) {
    const right = run(b, name, ...args);
    assert.deepEqual(run(a, name, ...args), right, `${name}(${args})`);
    assert.deepEqual(run(c, name, ...args), right, `${name}(${args}) after -O3`);
  }
  assert.match(watOf('vec'), /f32x4\.mul/);
  assert.doesNotMatch(watOf('vec_plain'), /v128/);
});

lang('@vectorize is refused, with the reason, where the loop cannot be written so or would give something else', () => {
  const no = (name, body, re) => refuses(`vec_no_${name}`, `${VIEWS}export function f(y: Floats, x: Floats, z: Ints, d: Doubles, k: Kept, n: i32): f32 { let s: f32 = 0.0; let c = 0; ${body} return s + f32(c); }`, re);
  no('sum', '@vectorize for (let i = 0; i < n; i++) s += x[i];', /depends on the order/);
  no('before', '@vectorize for (let i = 1; i < n; i++) x[i] = x[i - 1] + 1.0;', /turns that are done at once/);
  no('step', '@vectorize for (let i = 0; i < n; i += 2) x[i] = 1.0;', /the head is for/);
  no('end', '@vectorize for (let i = 0; i <= n; i++) x[i] = 1.0;', /the head is for/);
  no('if', '@vectorize for (let i = 0; i < n; i++) { if (x[i] > 0.0) y[i] = 1.0; }', /and nothing else/);
  no('call', '@vectorize for (let i = 0; i < n; i++) y[i] = get(i);', /the calls are Math\.sqrt/);
  no('far', '@vectorize for (let i = 0; i < n; i++) y[i] = x[i * 2];', /a row is v\[i\]/);
  no('widths', '@vectorize for (let i = 0; i < n; i++) { y[i] = 1.0; d[i] = 1.0; }', /4 bytes and of 8/);
  no('kept', '@vectorize for (let i = 0; i < n; i++) k[i] = 1.0;', /kept as they are read/);
  no('read', '@vectorize for (let i = 0; i < n; i++) { c += z[i]; z[i] = c; }', /added to in one place/);
  no('invariant', '@vectorize for (let i = 0; i < n; i++) y[i] = load_f32(0) * 2.0;', /a const before the loop holds it/);
  no('nothing', '@vectorize for (let i = 0; i < n; i++) { const t = x[i]; }', /writes no row/);
  no('while', '@vectorize while (c < n) c++;', /stands before a loop/);
  refuses('vec_no_array', 'export function f(a: f32[], n: i32): void { @vectorize for (let i = 0; i < n; i++) a[i] = 1.0; }', /several places of an array at once/);
});

const COUNTED = `${VIEWS}
@view(8) class Mote { @at(0) x!: i32; @at(4) y!: i32; }
@view(8) class Motes { readonly [i: i32]: Mote; }
export function read(i: i32, n: i32): i32 { const m = view<Motes>(64, n); return m[i].y; }
export function write(i: i32): void { const m = view<Ints>(64, 4); m[i] = 7; }
export function add(i: i32): void { const m = view<Ints>(64, 4); m[i] += 7; }
export function taken(i: i32, n: i32): i32 { const m = view<Ints>(64, n * 2); const f: Closure<() => i32> = () => m[i]; return f(); }
export function open(i: i32): i32 { const m = view<Ints>(64); return m[i]; }
export function each(n: i32): void { const m = view<Ints>(64, 4); @vectorize for (let i = 0; i < n; i++) m[i] = i; }
`;

lang('--debug-checks: an index outside the count stops the module and says which; without it nothing of the count is there', () => {
  const g = buildFiles('checks', { 'a.wts': COUNTED }, { args: ['--debug-checks', '--codes', resolve(OUT, 'checks.json')] });
  const stops = (f, index, count) => { assert.throws(f, WebAssembly.RuntimeError); assert.deepEqual([g['wts.index'].value, g['wts.count'].value], [index, count]); };
  g.write(3); assert.equal(g.open(3), 7);
  assert.equal(g.read(1, 2), 7);
  stops(() => g.read(2, 2), 2, 2);
  stops(() => g.read(-1, 2), -1, 2);
  stops(() => g.write(4), 4, 4);
  stops(() => g.add(9), 9, 4);
  assert.equal(g.taken(3, 2), 7);
  stops(() => g.taken(4, 2), 4, 4);
  g.each(4);
  stops(() => g.each(6), 4, 4);
  assert.equal(g.open(100), 0, 'no count was said');
  const codes = JSON.parse(readFileSync(resolve(OUT, 'checks.json'), 'utf8'));
  assert.ok(codes.length >= 5 && codes.every((c) => c.message === 'a row that the view does not have' && /a\.wts:\d+:\d+/.test(c.at)), JSON.stringify(codes));
  buildFiles('checks_off', { 'a.wts': COUNTED });
  buildFiles('checks_none', { 'a.wts': COUNTED.replace(/, (n|4|n \* 2)\);/g, ');') });
  assert.equal(watOf('checks_off'), watOf('checks_none'), 'without the checks a count is as if it were not written');
});

lang('a count: where it stands, what it is, and an index that is known to be outside', () => {
  const no = (name, body, re) => refuses(`count_${name}`, `${VIEWS}@view(8) class One { @at(0) x!: i32; }\nfunction n(): i32 { return 1; }\nexport function f(k: i32): i32 { ${body} }`, re);
  no('let', 'let m = view<Ints>(0, 4); return m[k];', /where a const holds it/);
  no('there', 'return view<Ints>(0, 4)[k];', /where a const holds it/);
  no('row', 'const m = view<Ints>(0, 4); return m[4];', /has 4 rows: there is no row 4/);
  no('negative', 'const m = view<Ints>(0, 4); return m[-1];', /there is no row -1/);
  no('call', 'const m = view<Ints>(0, n()); return m[k];', /only read with --debug-checks/);
  no('noindex', 'const m = view<One>(0, 4); return m.x;', /has no index/);
});

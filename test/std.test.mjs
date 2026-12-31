// ../lang/std: the collections of std/, against those of JavaScript, over long runs of any calls.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { CLOSED, OUT, STD, buildFiles, lang, watOf, SUBSET_EXT } from './helpers.mjs';

const std = (...names) => Object.fromEntries(names.map((n) => [`std/${n}${SUBSET_EXT}`, readFileSync(resolve(STD, `${n}${SUBSET_EXT}`), 'utf8')]));
/** The same numbers each time. */
const dice = (seed) => (n) => { seed = Math.imul(seed ^ (seed >>> 15), 0x2c1b3c6d) + 0x9e3779b9 | 0; return ((seed ^ (seed >>> 13)) >>> 0) % n; };
const both = (name, files, body) => { for (const passes of [[], CLOSED]) body(buildFiles(name, files, { passes })); };

lang('std List: push, pop, removeAt, truncate; indexed; of numbers, bytes and objects', () => {
  both('list', { [`list${SUBSET_EXT}`]: `import { List } from './std/list';
    export function make(room: i32): List<i32> { return new List<i32>(room); }
    export function push(l: List<i32>, v: i32): void { l.push(v); }
    export function pop(l: List<i32>): i32 { return l.pop(); }
    export function at(l: List<i32>, i: i32): i32 { return l[i]; }
    export function set(l: List<i32>, i: i32, v: i32): i32 { return l[i] = v; }
    export function removeAt(l: List<i32>, i: i32): i32 { return l.removeAt(i); }
    export function truncate(l: List<i32>, n: i32): void { l.truncate(n); }
    export function length(l: List<i32>): i32 { return l.length; }
    class P { x: f64; constructor(x: f64) { this.x = x; } }
    export function others(n: i32): f64 { const p = new List<P>(0), d = new List<f64>(), s = new List<string>(1); for (let i = 0; i < n; i++) { p.push(new P(f64(i))); d.push(0.5); s.push("ab"); } let sum = 0.0; for (let i = 0; i < p.length; i++) sum += p[i].x * d[i] + f64(s[i].length); p.free(); return sum + f64(p.length); }
    export function arrays(): i32 { const l = new List<i32[]>(1), b = new List<u8[]>(1); l.push([1, 2]); l.push([40]); b.push(new Array<u8>(3)); let sum = 0; for (const a of l) for (const v of a) sum += v; return sum + b[0].length; }`, ...std('list') }, (g) => {
    const roll = dice(1), want = [], l = g.make(0);
    for (let k = 0; k < 20000; k++) {
      const op = roll(12), v = roll(1000), i = roll(Math.max(1, want.length));
      if (op < 6 || !want.length) { want.push(v); g.push(l, v); }
      else if (op === 6) assert.equal(g.pop(l), want.pop());
      else if (op === 7) assert.equal(g.removeAt(l, i), want.splice(i, 1)[0]);
      else if (op === 8) { want[i] = v; assert.equal(g.set(l, i, v), v); }
      else if (op === 9 && v < 20) { want.length = i; g.truncate(l, i); }
      else assert.equal(g.at(l, i), want[i]);
      assert.equal(g.length(l), want.length);
    }
    assert.deepEqual(want.map((_, i) => g.at(l, i)), want);
    assert.equal(g.others(9), 36 / 2 + 18);
    assert.equal(g.arrays(), 46);
  });
  const g = buildFiles('list', { [`list${SUBSET_EXT}`]: readFileSync(resolve(OUT, `list/list${SUBSET_EXT}`), 'utf8') });
  const l = g.make(8); g.push(l, 1);
  assert.throws(() => g.at(l, 1), WebAssembly.RuntimeError, 'past its length, though the array has the place');
});

/** The same calls on a map of the module and on Map; [key]: any of a few hundred. */
function drive(g, key, seed) {
  const roll = dice(seed), want = new Map(), m = g.make();
  for (let k = 0; k < 30000; k++) {
    const op = roll(10), at = key(roll(k < 15000 ? 60 : 700)), v = roll(1e6);
    if (op < 4) { want.set(at, v); g.set(m, at, v); }
    else if (op < 7) assert.equal(g.remove(m, at), Number(want.delete(at)));
    else if (op === 7 && v < 3000) { want.clear(); g.clear(m); }
    else assert.equal(g.get(m, at), want.get(at) ?? -1);
    assert.equal(g.length(m), want.size);
  }
  const all = []; for (let s = g.next(m, 0); s >= 0; s = g.next(m, s + 1)) all.push([g.keyAt(m, s), g.valueAt(m, s)]);
  assert.deepEqual(new Map(all), want); assert.equal(all.length, want.size);
}
const mapSource = (C, K, file) => `import { ${C} } from './std/${file}';
  export function make(): ${C}<i32> { return new ${C}<i32>(); }
  export function set(m: ${C}<i32>, k: ${K}, v: i32): void { m.set(k, v); }
  export function get(m: ${C}<i32>, k: ${K}): i32 { return m.get(k, -1); }
  export function remove(m: ${C}<i32>, k: ${K}): bool { return m.remove(k); }
  export function clear(m: ${C}<i32>): void { m.clear(); }
  export function length(m: ${C}<i32>): i32 { return m.length; }
  export function next(m: ${C}<i32>, s: i32): i32 { return m.next(s); }
  export function keyAt(m: ${C}<i32>, s: i32): ${K} { return m.keyAt(s); }
  export function valueAt(m: ${C}<i32>, s: i32): i32 { return m.valueAt(s); }
  class P { x: i32 = 5; }
  export function objects(): i32 { const m = new ${C}<P | null>(100), p = new P(); m.set(${K === 'i32' ? '3' : '"3"'}, p); const q = m.get(${K === 'i32' ? '3' : '"3"'}, null); m.remove(${K === 'i32' ? '3' : '"3"'}); return (q === p ? 1 : 0) + m.length * 10; }`;

lang('std IntMap: as Map, also where keys are far apart or meet', () => {
  both('imap', { [`imap${SUBSET_EXT}`]: mapSource('IntMap', 'i32', 'int_map'), ...std('int_map') }, (g) => {
    drive(g, (n) => n, 1); drive(g, (n) => Math.imul(n, 0x10000), 2); drive(g, (n) => n * 7919 - 2147483648 | 0, 3);
    assert.equal(g.objects(), 1);
  });
});

lang('std StrMap: as Map', () => {
  both('smap', { [`smap${SUBSET_EXT}`]: mapSource('StrMap', 'string', 'str_map'), ...std('str_map') }, (g) => {
    drive(g, (n) => (n ? `key ${n}` : ''), 4); drive(g, (n) => '끝'.repeat(n % 7) + n, 5);
    assert.equal(g.objects(), 1);
  });
});

lang('std StrMap: with the hash kept beside the key, the same places', () => {
  both('kept', { [`kept${SUBSET_EXT}`]: `import { StrMap, hashOf } from './std/str_map';
    export function run(): i32 {
      const m = new StrMap<i32>(); let wrong = 0;
      for (let i = 0; i < 500; i++) { const k = \`a/\${i}\`; m.setOf(k, hashOf(k), i); m.set(k, i + 1); }
      for (let i = 0; i < 510; i++) { const k = \`a/\${i}\`, s = m.slotOf(k, hashOf(k)); if (s != m.slot(k) || (i < 500 ? m.valueAt(s) != i + 1 : s != -1)) wrong++; }
      return m.length == 500 ? wrong : -1;
    }`, ...std('str_map') }, (g) => assert.equal(g.run(), 0));
});

lang('std BitSet: as Set', () => {
  both('bits', { [`bits${SUBSET_EXT}`]: `import { BitSet } from './std/bit_set';
    export function make(n: i32): BitSet { return new BitSet(n); }
    export function has(b: BitSet, i: i32): bool { return b.has(i); } export function add(b: BitSet, i: i32): void { b.add(i); } export function remove(b: BitSet, i: i32): void { b.remove(i); }
    export function count(b: BitSet): i32 { return b.count(); } export function next(b: BitSet, i: i32): i32 { return b.next(i); } export function addAll(a: BitSet, b: BitSet): void { a.addAll(b); }`, ...std('bit_set') }, (g) => {
    for (const n of [1, 31, 32, 33, 200]) {
      const roll = dice(n), want = new Set(), b = g.make(n);
      for (let k = 0; k < 2000; k++) { const i = roll(n), op = roll(3); if (op === 0) { want.add(i); g.add(b, i); } else if (op === 1) { want.delete(i); g.remove(b, i); } else assert.equal(g.has(b, i), Number(want.has(i))); assert.equal(g.count(b), want.size); }
      const all = (s) => { const out = []; for (let i = g.next(s, 0); i >= 0; i = g.next(s, i + 1)) out.push(i); return out; };
      assert.deepEqual(all(b), [...want].sort((x, y) => x - y));
      const c = g.make(n); g.addAll(c, b); assert.deepEqual(all(c), all(b));
    }
  });
});

lang('std: what a program imports and does not use is not in it', () => {
  buildFiles('unused', { [`unused${SUBSET_EXT}`]: "import { List } from './std/list';\nimport { StrMap, hashOf } from './std/str_map';\nexport function f(a: i32): i32 { return a; }", ...std('list', 'str_map') }, { passes: ['--remove-unused-module-elements'] });
  assert.ok(!/List|StrMap/.test(watOf('unused')), 'a generic has no copy that nobody asks for');
  assert.ok(readFileSync(resolve(OUT, 'unused.wasm')).length < 60);
});

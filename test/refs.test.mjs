// Tables of references (objects, arrays, strings) and `exnref` as a value. docs/module.md.
import assert from 'node:assert/strict';
import { buildFiles, lang, outside, refuses, watOf } from './helpers.mjs';

const EXN = ['--features=exceptions,jsStringImports,multiMemory'];
const make = (name, source, imports = {}, args = EXN) => buildFiles(name, { 'main.wts': source }, { imports, args, passes: ['--enable-multivalue'] });

const TABLES = `
@open class P { x: i32; constructor(x: i32) { this.x = x; } }
class Q extends P { y: i32 = 5; }
interface Named { id(): i32; }
class A extends VObject implements Named { id(): i32 { return 11; } }
class Box<T> { v: T; constructor(v: T) { this.v = v; } }
const things: Table<P | null, 4, 8> = [];
const sure: Table<P, 2> = [];
const named: Table<Named | null, 1> = [];
const rows: Table<f64[] | null, 2> = [];
const texts: Table<string | null, 1> = [];
const boxes: Table<Box<i64> | null, 1> = [];
const calls: Table<Closure<(x: i32) => i32> | null, 1> = [];
const never: Table<u8[] | null, 1> = [];
const maybe: Table<((x: i32) => i32) | null, 2> = [twice];
function twice(x: i32): i32 { return x * 2; }
export function put(i: i32, x: i32): void { table_set(things, i, new P(x)); }
export function clear(i: i32): void { table_set(things, i, null); }
export function get(i: i32): i32 { const p = table_get(things, i); return p === null ? -1 : p.x; }
export function sub(): i32 { table_set(things, 0, new Q(3)); const p = table_get(things, 0); return p instanceof Q ? p.x + p.y : 0; }
export function grow(n: i32): i32 { return table_grow(things, n); }
export function size(): i32 { return table_size(things); }
export function fill(x: i32): void { table_fill(things, 0, new P(x), 4); }
export function copy(): void { table_copy(things, 1, things, 0, 1); }
export function setSure(x: i32): void { table_set(sure, 0, new P(x)); }
export function getSure(i: i32): i32 { return table_get(sure, i).x; }
export function iface(): i32 { table_set(named, 0, new A()); const n = table_get(named, 0); return n === null ? 0 : n.id(); }
export function row(): f64 { table_set(rows, 1, [1.5, 2.5]); const r = table_get(rows, 1); return r === null ? 0.0 : r[1]; }
export function text(): string | null { table_set(texts, 0, 'hey'); return table_get(texts, 0); }
export function box(): i64 { table_set(boxes, 0, new Box<i64>(9)); const b = table_get(boxes, 0); return b === null ? 0 : b.v; }
export function fn(i: i32): i32 { const f = table_get(maybe, i); return f === null ? -1 : f(4); }
`;

lang('tables of objects, interfaces, arrays, strings and copies of generics: table.get and table.set with no cast', () => {
  for (const [name, passes] of [['ref_tables', []], ['ref_tables_o', ['-O2']]]) {
    const g = buildFiles(name, { 'main.wts': TABLES }, { args: EXN, passes });
    assert.equal(g.get(0), -1);
    g.put(0, 7);
    assert.equal(g.get(0), 7);
    g.copy();
    assert.equal(g.get(1), 7);
    g.clear(0);
    assert.equal(g.get(0), -1);
    assert.equal(g.sub(), 8);
    assert.deepEqual([g.grow(2), g.size(), g.get(5), g.grow(3)], [4, 6, -1, -1]);
    g.fill(4);
    assert.equal(g.get(3), 4);
    g.setSure(6);
    assert.equal(g.getSure(0), 6);
    assert.throws(() => g.getSure(1), WebAssembly.RuntimeError, 'a place that was never set');
    assert.throws(() => g.get(99), WebAssembly.RuntimeError, 'past the end');
    assert.equal(g.iface(), 11);
    assert.equal(g.row(), 2.5);
    assert.equal(g.text(), 'hey');
    assert.equal(g.box(), 9n);
    assert.deepEqual([g.fn(0), g.fn(1)], [8, -1]);
  }
  const wat = watOf('ref_tables');
  assert.match(wat, /\(table \$things 4 8 \(ref null \$P\)\)/);
  assert.match(wat, /\(table \$sure 2 \(ref null \$P\)\)/);
  assert.match(wat, /\(table\.set \$things \(local\.get \$i\) \(call \$P\.new /);
  assert.match(wat, /\(struct\.get \$P \$x \(table\.get \$sure /);
  assert.doesNotMatch(wat, /ref\.cast \(ref (null )?\$P\) \(table\.get/);
});

lang('tables of references: what is refused', () => {
  const p = 'class P { x: i32 = 0; }\n', end = 'export function g(): i32 { return 1; }';
  refuses('rt_number', `const t: Table<i32, 2> = [];\n${end}`, /a table holds references/);
  refuses('rt_export', `${p}export const t: Exported<Table<P | null, 2>> = [];\n${end}`, /a class is a type of one module/);
  refuses('rt_written', `${p}const a: P = new P();\nconst t: Table<P | null> = [a];\n${end}`, /only a table of functions is written out/);
  refuses('rt_other', `${p}class R { y: f64 = 0.0; }\nconst t: Table<P | null, 2> = [];\nexport function g(): void { table_set(t, 0, new R()); }`, /R given where P|not assignable|is missing in type/);
});

const VALUES = `${outside('host', 'export function raise(n: i32): void;', 'raise', '../')}
const Oops: Tag<[i32, f64]> = new Tag<[i32, f64]>();
const Quiet = new Tag<[]>();
class E { code: i32 = 7; }
class Held { x: exnref = null; }
let last: exnref = null;
function fail(n: i32): void { if (n === 1) throw Oops.with(40, 2.0); if (n === 2) throw Quiet.with(); if (n === 3) throw new E(); if (n === 4) raise(5); }
function keep(n: i32): exnref { try { fail(n); } catch (e) { const x = e as exnref; return x; } return null; }
function give(n: i32): exnref { try { fail(n); return null; } catch (e) { return e as exnref; } }
export function nothing(): bool { return keep(0) === null; }
export function what(n: i32): i32 {
  const x = keep(n);
  if (x === null) return 0;
  try { throw x; } catch (e) { if (Oops.is(e)) { const [a, b] = Oops.caught(e); return a + i32(b); } else if (Quiet.is(e)) { return 2; } else { return 9; } }
}
export function object(): i32 { try { throw give(3); } catch (e) { return (e as E).code; } }
export function out(n: i32): void { throw keep(n); }
export function store(n: i32): void { try { fail(n); } catch (e) { last = e as exnref; } }
export function again(): void { throw last; }
export function single(): i32 {
  const h = new Held();
  let r = 0;
  try { fail(1); } catch (e) { const [a, b] = Oops.caught(e); h.x = e as exnref; r = a; }
  try { throw h.x; } catch (e) { const [a, b] = Oops.caught(e); return r + a + i32(b); }
}
export function arm(n: i32): i32 {
  try {
    try { fail(n); return 0; } catch (e) { if (Oops.is(e)) { const [a, b] = Oops.caught(e); if (a === 40) throw e; return a; } else { const x = e as exnref; throw x; } }
  } catch (e) { if (Oops.is(e)) { return 1; } else if (Quiet.is(e)) { return 2; } else { return 3; } }
}
export function inner(): i32 {
  try { fail(1); } catch (e) {
    Oops.caught(e);
    try { fail(2); } catch (e) { Quiet.caught(e); try { throw e; } catch (e) { if (Quiet.is(e)) { return 22; } else { return 33; } } }
  }
  return 0;
}
`;

lang('exnref: what was caught is a value: kept in a local, a field and a global, given back, thrown again as it was', () => {
  const Fault = new Error('from the host');
  for (const [name, passes] of [['exn', ['--enable-multivalue']], ['exn_o', ['--enable-multivalue', '-O2']]]) {
    const g = buildFiles(name, { 'main.wts': VALUES }, { args: EXN, passes, imports: { host: { raise: () => { throw Fault; } } } });
    assert.equal(g.nothing(), 1);
    assert.deepEqual([0, 1, 2, 3, 4].map((n) => g.what(n)), [0, 42, 2, 9, 9]);
    assert.equal(g.object(), 7, 'the object that was thrown, through the plain catch');
    assert.throws(() => g.out(4), (e) => e === Fault, 'the very exception of JavaScript');
    assert.throws(() => g.out(0), WebAssembly.RuntimeError, 'null: throw_ref traps');
    g.store(4);
    assert.throws(() => g.again(), (e) => e === Fault);
    assert.equal(g.single(), 82);
    assert.deepEqual([0, 1, 2, 3].map((n) => g.arm(n)), [0, 1, 2, 3]);
    assert.equal(g.inner(), 22, 'each catch has its own e');
  }
  const wat = watOf('exn');
  assert.match(wat, /\(catch_all_ref \$all\.\d+\)/);
  assert.match(wat, /\(catch_ref \$Oops \$caught\.\d+\)/);
  assert.match(wat, /\(throw_ref \(global\.get \$last\)\)/);
  assert.match(wat, /\(field \$x \(mut exnref\)\)/);
});

lang('an else that does not use e catches without the reference', () => {
  make('exn_plain', `const Oops = new Tag<[i32]>();
export function f(n: i32): i32 { try { throw Oops.with(n); } catch (e) { if (Oops.is(e)) { const [a] = Oops.caught(e); return a; } else { return -1; } } }`);
  assert.doesNotMatch(watOf('exn_plain'), /exnref|catch_ref|catch_all_ref/);
});

lang('exnref: what is refused', () => {
  const tag = 'const Oops = new Tag<[i32]>();\nfunction f(): void { throw Oops.with(1); }\n';
  refuses('exn_object', `${tag}export function g(): i32 { try { f(); } catch (e) { let n = 1; const x = e as exnref; return x === null ? 0 : n; } return 0; }`, /e as exnref: e is what a catch by tags names/);
  refuses('exn_same', `${tag}export function g(a: exnref, b: exnref): bool { return a === b; }`, /compared with null only/);
  refuses('exn_unknown', `${tag}export function g(a: exnref): unknown { return a; }`, /exnref returned where unknown/);
  refuses('exn_closure', `${tag}export function g(): i32 { try { f(); } catch (e) { Oops.caught(e); const h: Closure<() => bool> = () => (e as exnref) === null; return h() ? 1 : 0; } return 0; }`, /e /);
  assert.throws(() => make('exn_legacy', `export function g(a: exnref): bool { return a === null; }`, {}, ['--features=exceptionsLegacy']), /exceptions/);
  assert.throws(() => make('exn_legacy_arm', `${tag}export function g(): void { try { f(); } catch (e) { Oops.caught(e); throw e; } }`, {}, ['--features=exceptionsLegacy']), /stands in the last else/);
});

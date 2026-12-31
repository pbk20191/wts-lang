// What a module has besides functions and classes (compiler/src/module.rs, docs/module.md): several results, tail calls, globals of
// the border, tables and segments of elements, tags, a memory of its own, a start function, active data, constant expressions.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { G, OUT, buildFiles, compile, lang, opt, outside, refuses, watOf } from './helpers.mjs';

// what Binaryen is told besides the list of the helpers: all three are built in (wtsc binaryen-flags)
const MORE = ['--enable-tail-call', '--enable-multivalue', '--enable-extended-const'];
const make = (name, source, imports = {}, args = []) => buildFiles(name, { 'a.wts': source }, { passes: MORE, imports, args });

lang('several results: [i32, f64] is the results of the Wasm function, taken apart where it is called; nothing is made', () => {
  const g = make('multi', `${outside('host', 'export function two(x: i32): [i32, f64];', 'two', '../')}
function pair(a: i32, b: i32): [i32, i32] { return [a + b, a - b]; }
function pass(a: i32, b: i32): [i32, i32] { return pair(a, b); }
export function both(a: i32, b: i32): [i32, i32] { return pass(a, b); }
export function sum(a: i32, b: i32): i32 { const [s, d] = pass(a, b); return s * 100 + d; }
export function second(a: i32, b: i32): i32 { const [, d] = pair(a, b); return d; }
export function mixed(x: f64): [i32, f64, bool] { return [i32(x), x * 2.0, x > 1.0]; }
export function dropped(): i32 { pair(7, 2); return 1; }
export function host(x: i32): f64 { let [n, half] = two(x); n = n + 1; return f64(n) + half; }
export function kept(a: i32): i32 { const [s, d] = pair(a, 1); const f = (): i32 => s + d; return f(); }
class Box { v: i32 = 3; both(): [i32, i32] { return [this.v, this.v * 2]; } }
export function method(): i32 { const [a, b] = new Box().both(); return a + b; }
`, { host: { two: (x) => [x, x / 2] } });
  assert.deepEqual(g.both(5, 3), [8, 2]);
  assert.equal(g.sum(5, 3), 802);
  assert.equal(g.second(5, 3), 2);
  assert.deepEqual(g.mixed(2.5), [2, 5, 1]);
  assert.equal(g.dropped(), 1);
  assert.equal(g.host(9), 14.5);
  assert.equal(g.kept(4), 8);
  assert.equal(g.method(), 9);
  const wat = watOf('multi');
  assert.match(wat, /\(func \$pair \(param \$a i32\) \(param \$b i32\) \(result i32 i32\)/);
  assert.match(wat, /\(import "host" "two" \(func \$two \(param i32\) \(result i32 f64\)\)\)/);
  assert.match(wat, /\(return \(call \$pair \(local\.get \$a\) \(local\.get \$b\)\)\)/, 'handed on as it is');
  assert.match(wat, /\(call \$pass \(local\.get \$a\) \(local\.get \$b\)\) \(local\.set \$d\) \(local\.set \$s\)/);
  assert.doesNotMatch(wat.slice(wat.indexOf('(func $pair'), wat.indexOf('(func $mixed')), /struct\.new|array\.new/, 'no object for the values');
});

lang('several results are not kept: a variable, a field, a parameter, an array of them is refused', () => {
  const pair = 'function pair(): [i32, i32] { return [1, 2]; }\n';
  refuses('multi_var', `${pair}export function f(): i32 { const t = pair(); return 1; }`, /t would hold several values: take them apart/);
  refuses('multi_field', 'export function f(): i32 { let t: [i32, i32]; return 1; }', /several values are the result of a function/);
  refuses('multi_param', 'export function f(p: [i32, i32]): i32 { return 1; }', /several values are the result of a function/);
  refuses('multi_count', `${pair}export function f(): i32 { const [a, b, c] = pair(); return a; }`, /2 values come here|no element at index/);
  refuses('multi_return', 'export function f(): [i32, i32] { return [1, 2, 3]; }', /3 values are returned here: the function gives 2|is not assignable to type/);
  refuses('multi_type', 'export function f(): [i32, f64] { return [1.5, 2.0]; }', /1\.5 is no i32/);
  refuses('multi_one', 'export function f(): [i32] { return [1]; }', /two values or more/);
});

lang('return tailcall(f(x)): return_call, return_call_ref, return_call_indirect; a million deep without a stack', () => {
  const g = make('tail', `
function count(n: i32, acc: i64): i64 { if (n == 0) return acc; return tailcall(count(n - 1, acc + i64(n))); }
export function run(n: i32): i64 { return count(n, i64(0)); }
function even(n: i32): bool { if (n == 0) return true; return tailcall(odd(n - 1)); }
function odd(n: i32): bool { if (n == 0) return false; return tailcall(even(n - 1)); }
export function isEven(n: i32): bool { return even(n); }
function twice(x: i32): i32 { return x * 2; }
function through(f: (x: i32) => i32, x: i32): i32 { return tailcall(f(x)); }
export function byRef(x: i32): i32 { return through(twice, x); }
const table: Table<(x: i32) => i32> = [twice];
export function byTable(x: i32): i32 { return tailcall(table[0](x)); }
function pair(a: i32): [i32, i32] { return [a, a + 1]; }
export function both(a: i32): [i32, i32] { return tailcall(pair(a)); }
let hits: i32 = 0;
function note(): void { hits = hits + 1; }
export function nothing(): void { return tailcall(note()); }
export function seen(): i32 { return hits; }
`);
  assert.equal(g.run(1000000), 500000500000n);
  assert.equal(g.isEven(1000001), 0);
  assert.equal(g.byRef(21), 42);
  assert.equal(g.byTable(4), 8);
  assert.deepEqual(g.both(3), [3, 4]);
  g.nothing();
  assert.equal(g.seen(), 1);
  const wat = watOf('tail');
  assert.match(wat, /\(return_call \$count /);
  assert.match(wat, /\(return_call_ref \$bare\.\d+ \(local\.get \$x\) \(local\.get \$f\)\)/);
  assert.match(wat, /\(return_call_indirect \$table \(type \$bare\.\d+\) \(local\.get \$x\) \(i32\.const 0\)\)/);
  assert.equal(wat.match(/return_call/g).length, 7, 'only where the word stands');
});

lang('a function that returns what it gives itself does so without a stack: after return, at an end of ? :, not inside try, and no other call', () => {
  const g = make('tail_self', `class Bad { n: i32; constructor(n: i32) { this.n = n; } }
export function sum(n: i32, a: i64 = 0): i64 { return n == 0 ? a : sum(n - 1, a + i64(n)); }
export function gcd(a: i32, b: i32): i32 { if (b == 0) return a; return gcd(b, a % b); }
export function down(n: i32): void { if (n > 0) return down(n - 1); }
function last<T>(n: i32, x: T): T { if (n == 0) return x; return (last<T>(n - 1, x)); }
export function copy(n: i32): i32 { return last<i32>(n, 7) + i32(last<f64>(n, 1.5) * 2.0); }
export function pick(n: i32): i32 | null { return n < 0 ? null : n == 0 ? 5 : pick(n - 1); }
export function picked(n: i32): i32 { return pick(n) ?? -1; }
class Walk { s: i32 = 0; go(n: i32): i32 { this.s += n & 1; if (n == 0) return this.s; return this.go(n - 1); } }
export function walk(n: i32): i32 { return new Walk().go(n); }
export function apart(n: i32): [i32, i32] { if (n == 0) return [1, 2]; return apart(n - 1); }
export function held(n: i32): i32 { const f = (): i32 => n; if (n == 0) return f(); n = n - 1; return held(f()); }
export function caught(n: i32): i32 { if (n == 0) throw new Bad(3); try { return caught(n - 1); } catch (e) { return n * 10; } }
export function plus(n: i32): i32 { if (n == 0) return 0; return plus(n - 1) + 1; }
export function even(n: i32): bool { if (n == 0) return true; return odd(n - 1); }
function odd(n: i32): bool { if (n == 0) return false; return even(n - 1); }`.replace('export function pick(', 'function pick('));
  const deep = 2000000;
  assert.deepEqual([g.sum(deep, 0n), g.gcd(1071, 462), g.down(deep), g.copy(deep), g.picked(deep), g.picked(-1), g.walk(deep), g.apart(deep), g.held(300000)], [2000001000000n, 21, undefined, 10, 5, -1, 1000000, [1, 2], 0]);
  assert.equal(g.caught(5), 10, 'the innermost catch is the one that takes it');
  const text = watOf('tail_self'), of = (n) => text.slice(text.indexOf(`(func $${n} `)).split('\n(func ')[0];
  for (const n of ['sum', 'gcd', 'down', 'pick', 'Walk.go', 'apart', 'held']) assert.match(of(n), new RegExp(`\\(return_call \\$${n.replace('.', '\\.')} `), n);
  for (const n of ['caught', 'plus', 'even', 'odd']) assert.doesNotMatch(of(n), /return_call/, n);
});

lang('tailcall is refused where it is no call in the place of what is returned, or gives another type', () => {
  const f = 'function g(x: i32): i32 { return x; }\nfunction h(x: i32): f64 { return 1.5; }\n';
  refuses('tail_var', `${f}export function f(x: i32): i32 { const y = tailcall(g(x)); return y; }`, /tailcall\(f\(x\)\) stands after return/);
  refuses('tail_sum', `${f}export function f(x: i32): i32 { return tailcall(1 + g(x)); }`, /tailcall\(f\(x\)\) stands after return/);
  refuses('tail_inner', `${f}export function f(x: i32): i32 { return 1 + tailcall(g(x)); }`, /tailcall\(f\(x\)\) stands after return/);
  refuses('tail_type', `${f}export function f(x: i32): i32 { return tailcall(h(x)); }`, /what is called gives f64 and this function gives i32/);
  refuses('tail_void', `${f}export function f(x: i32): void { return tailcall(g(x)); }`, /what is called gives i32 and this function gives void|not assignable to type 'void'/);
  refuses('tail_convert', `${f}export function f(x: i32): i32 { return tailcall(i32(1.5)); }`, /this is no call of Wasm/);
  refuses('tail_finally', `${f}export function f(x: i32): i32 { try { return tailcall(g(x)); } finally { g(1); } }`, /not inside try \.\. finally/);
});

lang('globals across the border: let and const of a declared module are imported globals; Exported<T> exports ours', () => {
  const counter = new WebAssembly.Global({ value: 'i32', mutable: true }, 3);
  const base = new WebAssembly.Global({ value: 'i32', mutable: false }, 10);
  const wide = new WebAssembly.Global({ value: 'i64', mutable: false }, 7n);
  const held = new WebAssembly.Global({ value: 'externref', mutable: true }, 'first');
  const g = make('globals', `${outside('host', 'export let counter: i32; export const base: i32; export const wide: i64; export let held: externref;', 'counter, base, wide, held', '../')}
export let total: Exported<i32> = 5;
export const LIMIT: Exported<f64> = 2.5;
export let label: Exported<externref> = null;
const STEP: i32 = 4;
export const derived: Exported<i32> = base * 2 + STEP;
export let far: Exported<i64> = wide - i64(1);
let folded: i32 = STEP * 3 + 1;
export function bump(): i32 { global_set(counter, counter + base); total = total + 1; return counter + folded; }
export function swap(x: externref): externref { const was = held; global_set(held, x); label = x; return was; }
export function limit(): f64 { return LIMIT; }
`, { host: { counter, base, wide, held } });
  assert.equal(g.bump(), 13 + 13);
  assert.equal(counter.value, 13, 'the page sees what the module wrote');
  counter.value = 100;
  assert.equal(g.bump(), 110 + 13);
  assert.equal(g.total.value, 7);
  g.total.value = 40;
  g.bump();
  assert.equal(g.total.value, 41, 'the module sees what the page wrote');
  assert.equal(g.LIMIT.value, 2.5);
  assert.throws(() => { g.LIMIT.value = 1; }, TypeError, 'a const is immutable');
  assert.equal(g.swap('second'), 'first');
  assert.equal(held.value, 'second');
  assert.equal(g.label.value, 'second');
  assert.equal(g.derived.value, 24);
  assert.equal(g.far.value, 6n);
  const wat = watOf('globals');
  assert.match(wat, /\(import "host" "counter" \(global \$counter \(mut i32\)\)\)/);
  assert.match(wat, /\(import "host" "base" \(global \$base i32\)\)/);
  assert.match(wat, /\(import "host" "held" \(global \$held \(mut externref\)\)\)/);
  assert.match(wat, /\(global \$total \(export "total"\) \(mut i32\) \(i32\.const 5\)\)/);
  assert.match(wat, /\(global \$LIMIT \(export "LIMIT"\) f64 \(f64\.const 2\.5\)\)/);
  // extended constant expressions: arithmetic of imported constants is the global's own expression, no start code
  assert.match(wat, /\(global \$derived \(export "derived"\) i32 \(i32\.add \(i32\.mul \(global\.get \$base\) \(i32\.const 2\)\) \(i32\.const 4\)\)\)/);
  assert.match(wat, /\(global \$far \(export "far"\) \(mut i64\) \(i64\.sub \(global\.get \$wide\) \(i64\.const 1\)\)\)/);
  assert.match(wat, /\(global \$folded \(mut i32\) \(i32\.const 13\)\)/, 'constants of the source alone are folded as before');
  assert.doesNotMatch(wat, /\(start /);
});

lang('globals: a const of another module is not assigned to; only what is the same type everywhere crosses', () => {
  const host = (what, names) => outside('host', what, names);
  refuses('global_const', `${host('export const base: i32;', 'base')}\nexport function f(): void { base = 1; }`, /base is a const|because it is an import/);
  refuses('global_set', `${host('export const base: i32;', 'base')}\nexport function f(): void { global_set(base, 1); }`, /base is a const of its module/);
  refuses('global_class', 'class P { x: i32 = 0; }\nexport let p: Exported<P | null> = null;\nexport function f(): i32 { return 1; }', /a variable that the module exports is a number/);
});

lang('tables: a table of the module, call_indirect, table.get .. table.init, a passive segment of elements; tables of a declared module', () => {
  const shared = new WebAssembly.Table({ element: 'anyfunc', initial: 2 });
  const refs = new WebAssembly.Table({ element: 'externref', initial: 1 }, null);
  const g = make('tables', `${outside('host', 'export const shared: Table<(x: i32) => i32, 2>; export const refs: Table<externref, 1>;', 'shared, refs', '../')}
function double(x: i32): i32 { return x * 2; }
function square(x: i32): i32 { return x * x; }
function negate(x: i32): i32 { return 0 - x; }
export const ops: Exported<Table<(x: i32) => i32, 4, 8>> = [double, square];
const LATER: ElemSegment<(x: i32) => i32> = [negate, double];
const things: Table<unknown, 2> = [];
export function call(i: i32, x: i32): i32 { return ops[i](x); }
export function size(): i32 { return table_size(ops); }
export function grow(n: i32): i32 { return table_grow(ops, n); }
export function put(i: i32): void { table_set(ops, i, negate); }
export function viaGet(i: i32, x: i32): i32 { const f = table_get(ops, i); return f(x); }
export function init(): void { table_init(ops, LATER, 2, 0, 2); }
export function drop(): void { elem_drop(LATER); }
export function fill(): void { table_fill(ops, 0, square, 2); }
export function copy(): void { table_copy(ops, 0, ops, 2, 2); }
export function share(): void { table_set(shared, 0, double); table_set(shared, 1, square); }
export function callShared(i: i32, x: i32): i32 { return shared[i](x); }
export function getShared(i: i32, x: i32): i32 { const f = table_get(shared, i); return f(x); }
export function keep(x: externref): externref { const was = table_get(refs, 0); table_set(refs, 0, x); return was; }
export function thing(x: i32): bool { table_set(things, 1, i31(x)); return table_get(things, 0) === null && table_get(things, 1) !== null; }
`, { host: { shared, refs } });
  assert.equal(g.call(0, 5), 10);
  assert.equal(g.call(1, 5), 25);
  assert.throws(() => g.call(2, 5), WebAssembly.RuntimeError, 'a place that holds null');
  assert.throws(() => g.call(9, 5), WebAssembly.RuntimeError, 'past the end');
  assert.equal(g.size(), 4);
  g.init();
  assert.equal(g.call(2, 5), -5);
  assert.equal(g.call(3, 5), 10);
  g.drop();
  assert.throws(() => g.init(), WebAssembly.RuntimeError, 'after elem_drop');
  g.put(1);
  assert.equal(g.viaGet(1, 5), -5);
  g.fill();
  assert.equal(g.call(0, 3) + g.call(1, 3), 18);
  g.copy();
  assert.equal(g.call(0, 3), -3);
  assert.equal(g.grow(2), 4);
  assert.equal(g.size(), 6);
  assert.equal(g.grow(100), -1, 'the most is 8');
  assert.ok(g.ops instanceof WebAssembly.Table);
  assert.equal(g.ops.get(1)(4), 8, 'the page calls what the table holds');
  g.share();
  assert.equal(shared.get(1)(3), 9);
  assert.equal(g.callShared(0, 7), 14);
  assert.equal(g.getShared(1, 7), 49);
  assert.equal(g.keep('a'), null);
  assert.equal(g.keep('b'), 'a');
  assert.equal(g.thing(3), 1);
  const wat = watOf('tables');
  assert.match(wat, /\(table \$ops \(export "ops"\) 4 8 \(ref null \$bare\.(\d+)\)\)/);
  assert.match(wat, /\(elem \(table \$ops\) \(offset \(i32\.const 0\)\) \(ref null \$bare\.\d+\) \(item \(ref\.func \$double\)\) \(item \(ref\.func \$square\)\)\)/);
  assert.match(wat, /\(elem \$elem\.0 \(ref null \$bare\.\d+\) \(item \(ref\.func \$negate\)\) \(item \(ref\.func \$double\)\)\)/);
  assert.match(wat, /\(call_indirect \$ops \(type \$bare\.\d+\) \(local\.get \$x\) \(local\.get \$i\)\)/);
  assert.match(wat, /\(import "host" "shared" \(table \$shared 2 funcref\)\)/);
  assert.match(wat, /\(import "host" "refs" \(table \$refs 1 externref\)\)/);
  assert.match(wat, /\(table \$things 2 anyref\)/);
  assert.match(wat, /\(table\.init \$ops \$elem\.0 /);
  assert.match(wat, /\(table\.copy \$ops \$ops /);
});

lang('tables: what is refused', () => {
  const f = 'function f(x: i32): i32 { return x; }\nfunction h(x: f64): f64 { return x; }\n';
  refuses('table_type', `${f}const t: Table<(x: i32) => i32> = [f, h];\nexport function g(): i32 { return t[0](1); }`, /handed on as|given where|not assignable/);
  refuses('table_small', `${f}const t: Table<(x: i32) => i32, 1> = [f, f];\nexport function g(): i32 { return t[0](1); }`, /the table starts with 1 places: 2 are written out/);
  refuses('table_args', `${f}const t: Table<(x: i32) => i32> = [f];\nexport function g(): i32 { return table_get(t); }`, /table_get: 2 arguments are needed|Expected 2 arguments/);
});

const TAGS = `${outside('host', 'export const Fault: Tag<[i32]>; export function raise(n: i32): void;', 'Fault, raise', '../')}
export const Oops: Exported<Tag<[i32, f64]>> = new Tag<[i32, f64]>();
const Quiet = new Tag<[]>();
class E { code: i32 = 7; }
export function fail(a: i32, b: f64): void { throw Oops.with(a, b); }
export function sum(a: i32, b: f64): f64 { try { fail(a, b); return 0.0; } catch (e) { const [code, x] = Oops.caught(e); return f64(code) + x; } }
export function quiet(n: i32): i32 { try { if (n > 0) throw Quiet.with(); return 1; } catch (e) { Quiet.caught(e); return 2; } }
export function fromHost(n: i32): i32 { try { raise(n); return -1; } catch (e) { const [code] = Fault.caught(e); return code + 1; } }
export function toHost(n: i32): void { throw Fault.with(n); }
export function passes(): i32 { try { try { throw new E(); } catch (e) { const [a, b] = Oops.caught(e); return a + i32(b); } } catch (e) { return 99; } }
export function last(n: i32): i32 { let r = 0; try { if (n > 0) throw Oops.with(n, 1.0); r = 1; } catch (e) { const [code, x] = Oops.caught(e); r = code + i32(x); } finally { r = r + 100; } return r; }
`;

for (const [name, features, shape] of [['tags', 'exceptions', /\(try_table \(catch \$Oops \$caught\.\d+\)/], ['tags_legacy', 'exceptionsLegacy', /\(try \(do .*\(catch \$Oops \(br \$caught\.\d+\)\)\)/s]]) {
  lang(`tags with values (${features}): throw Oops.with(..), catch by the tag gives the values; JavaScript catches ours and we catch one of JavaScript`, () => {
    const Fault = new WebAssembly.Tag({ parameters: ['i32'] });
    const raise = (n) => { throw new WebAssembly.Exception(Fault, [n]); };
    const g = make(name, TAGS, { host: { Fault, raise } }, [`--features=${features},jsStringImports,multiMemory`]);
    assert.equal(g.sum(2, 0.5), 2.5);
    assert.equal(g.quiet(1), 2);
    assert.equal(g.quiet(0), 1);
    assert.equal(g.fromHost(41), 42, 'a tag that JavaScript threw');
    assert.equal(g.passes(), 99, 'another thing that is thrown goes past the catch of a tag');
    assert.equal(g.last(5), 106);
    assert.equal(g.last(0), 101);
    assert.ok(g.Oops instanceof WebAssembly.Tag);
    let caught;
    try { g.fail(3, 1.5); } catch (e) { caught = e; }
    assert.ok(caught instanceof WebAssembly.Exception && caught.is(g.Oops));
    assert.deepEqual([caught.getArg(g.Oops, 0), caught.getArg(g.Oops, 1)], [3, 1.5]);
    try { g.toHost(5); } catch (e) { caught = e; }
    assert.ok(caught.is(Fault));
    assert.equal(caught.getArg(Fault, 0), 5);
    const wat = watOf(name);
    assert.match(wat, /\(tag \$Oops \(export "Oops"\) \(param i32 f64\)\)/);
    assert.match(wat, /\(tag \$Quiet\)/);
    assert.match(wat, /\(import "host" "Fault" \(tag \$Fault \(param i32\)\)\)/);
    assert.match(wat, /\(throw \$Oops \(local\.get \$a\) \(local\.get \$b\)\)/);
    assert.match(wat, shape);
  });
}

lang('tags: what is refused', () => {
  const tag = 'const Oops = new Tag<[i32]>();\n';
  refuses('tag_call', `${tag}export function f(): void { Oops.with(1); }`, /Oops\.with\(\.\.\) is what is thrown/);
  refuses('tag_late', `${tag}export function f(): i32 { try { throw Oops.with(1); } catch (e) { let n = 0; const [a] = Oops.caught(e); return a + n; } }`, /is the first statement of a catch/);
  refuses('tag_values', `${tag}export function f(): void { throw Oops.with(1.5); }`, /1\.5 is no i32|given where i32/);
  refuses('tag_class', 'class P { x: i32 = 0; }\nconst Oops = new Tag<[void]>();\nexport function f(): i32 { return 1; }', /a value of a tuple is a number, a bool or a reference/);
});

lang('a memory of the module, start functions, active data: in the memory when the module is made, before the start function', () => {
  const g = make('own_memory', `
export const heap: Exported<Memory> = new Memory(1, 4);
const BASE: i32 = 1024;
const TABLE: DataSegment<f32> = data_at(heap, BASE, [0.5, 1.5, 2.5]);
const BYTES: DataSegment<u8> = data_at(heap, 16, [1, 2, 3]);
let seen: f32 = 0.0;
let order: i32 = 0;
function boot(): Start { seen = load_f32(BASE + 4); order = order * 10 + 1; }
function later(): Start { order = order * 10 + 2; store_i32(0, 77); }
export function read(i: i32): f32 { return load_f32(BASE + i * 4); }
export function atStart(): f32 { return seen; }
export function ran(): i32 { return order; }
export function grow(): i32 { return memory_grow(1); }
`);
  assert.ok(g.heap instanceof WebAssembly.Memory);
  assert.equal(g.heap.buffer.byteLength, 65536);
  assert.equal(g.read(2), 2.5);
  assert.equal(g.atStart(), 1.5, 'the active data was there when the start function ran');
  assert.equal(g.ran(), 12, 'the start functions in the order of the source');
  assert.equal(new Int32Array(g.heap.buffer)[0], 77);
  assert.deepEqual([...new Uint8Array(g.heap.buffer, 16, 4)], [1, 2, 3, 0]);
  assert.equal(g.grow(), 1);
  const wat = watOf('own_memory');
  assert.match(wat, /\(memory \$heap \(export "heap"\) 1 4\)/);
  assert.match(wat, /\(data \$active\.0 \(memory \$heap\) \(offset \(i32\.const 1024\)\) "\\00\\00\\00\\3f\\00\\00\\c0\\3f\\00\\00\\20\\40"\)/);
  assert.match(wat, /\(func \$wts\.start\n  \(call \$boot\)\n  \(call \$later\)\n\)\n\(start \$wts\.start\)/);
  assert.doesNotMatch(wat, /\(import /);
  assert.doesNotMatch(wat, /memory\.init|array\.new_data/, 'no code for active data');
});

lang('active data on an imported memory at an imported constant: a constant expression; past the end the module does not start', () => {
  const source = `${outside('env', 'export const memory: Memory; export const base: i32;', 'memory, base', '../')}
const T: DataSegment<i32> = data_at(memory, base + 8, [7, 9]);
export function at(p: i32): i32 { return load_i32(p); }
`;
  const memory = new WebAssembly.Memory({ initial: 1 });
  const g = make('active_import', source, { env: { memory, base: new WebAssembly.Global({ value: 'i32' }, 100) } });
  assert.equal(g.at(108) * 10 + g.at(112), 79);
  assert.match(watOf('active_import'), /\(data \$active\.0 \(memory \$memory\) \(offset \(i32\.add \(global\.get \$base\) \(i32\.const 8\)\)\) "\\07\\00\\00\\00\\09\\00\\00\\00"\)/);
  const module = new WebAssembly.Module(readFileSync(resolve(OUT, 'active_import.wasm')));
  assert.throws(() => new WebAssembly.Instance(module, { env: { memory, base: new WebAssembly.Global({ value: 'i32' }, 65532) } }), WebAssembly.RuntimeError, 'an instantiation trap');
});

lang('active data: refused on a shared memory, past the first pages of our own memory, over other active data, at an address that is not constant', () => {
  const shared = `${outside('env', 'export const memory: SharedMemory;', 'memory', '../')}
const T: DataSegment<i32> = data_at(memory, 8, [7, 9]);
export function at(p: i32): i32 { return load_i32(p); }
`;
  assert.throws(() => make('active_shared', shared, {}, ['--features=+threads']), /memory is a shared memory: active data would be written again by every module made on it/);
  const own = 'const heap = new Memory(1);\n', f = 'export function f(): i32 { return load_i32(0); }\n';
  refuses('active_far', `${own}const T: DataSegment<i32> = data_at(heap, 65534, [1]);\n${f}`, /the data ends at 65538: heap starts with 1 pages, 65536 bytes/);
  refuses('active_over', `${own}const A: DataSegment<i32> = data_at(heap, 8, [1, 2]);\nconst B: DataSegment<u8> = data_at(heap, 15, [1]);\n${f}`, /the bytes 15\.\.16 of heap are written by active data already \(8\.\.16\)/);
  refuses('active_address', `${own}let at: i32 = 8;\nconst A: DataSegment<i32> = data_at(heap, at, [1, 2]);\n${f}`, /the address of active data is a constant/);
  refuses('start_takes', 'function boot(x: i32): Start { }\nexport function f(): i32 { return 1; }', /a function that runs at the start is one of this module, takes nothing/);
});

lang('a shared memory is filled once by a passive segment behind a flag of the memory: the second module made on it does not write again', () => {
  const source = `${outside('env', 'export const memory: SharedMemory;', 'memory', '../')}
const INIT: DataSegment<i32> = [11, 22, 33];
const FLAG: i32 = 0;
const DATA: i32 = 16;
function boot(): Start {
  if (atomic.cmpxchg_i32(FLAG, 0, 1) == 0) {
    memory_init(INIT, DATA, 0, 12);
    atomic.store_i32(FLAG, 2);
    atomic.notify(FLAG, -1);
  } else {
    while (atomic.load_i32(FLAG) != 2) { atomic.wait32(FLAG, 1, i64(-1)); }
  }
}
export function get(i: i32): i32 { return load_i32(DATA + i * 4); }
export function set(i: i32, v: i32): void { store_i32(DATA + i * 4, v); }
`;
  const memory = new WebAssembly.Memory({ initial: 1, maximum: 16, shared: true });
  const first = buildFiles('shared_once', { 'a.wts': source }, { passes: [...MORE, '--enable-threads'], imports: { env: { memory } }, args: ['--features=+threads'] });
  assert.equal(first.get(1), 22);
  first.set(1, 500);
  const second = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, 'shared_once.wasm'))), { env: { memory } }).exports;
  assert.equal(second.get(1), 500, 'what the first changed is still there');
  assert.equal(second.get(2), 33);
  assert.equal(new Int32Array(memory.buffer)[0], 2);
});

lang('a plain function type is the same type in every module: another module\'s function through an imported table and as a reference, both ways', () => {
  writeFileSync(resolve(OUT, 'other.wat'), `(module
  (type $f (func (param i32) (result i32)))
  (import "env" "table" (table $t 4 funcref))
  (func $inc (export "inc") (type $f) (param i32) (result i32) (i32.add (local.get 0) (i32.const 1)))
  (func (export "apply") (param (ref $f)) (param i32) (result i32) (call_ref $f (local.get 1) (local.get 0)))
  (func (export "pick") (result (ref $f)) (ref.func $inc))
  (func (export "callTable") (param i32 i32) (result i32) (call_indirect $t (type $f) (local.get 1) (local.get 0)))
  (func (export "put") (param i32) (table.set $t (local.get 0) (ref.func $inc)))
  (elem declare func $inc))
`);
  opt([resolve(OUT, 'other.wat'), ...G, '-o', resolve(OUT, 'other.wasm')]);
  const source = `${outside('env', 'export const table: Table<(x: i32) => i32, 4>;', 'table', '../')}
${outside('other', 'export function apply(f: (x: i32) => i32, x: i32): i32; export function pick(): (x: i32) => i32;', 'apply, pick', '../')}
function double(x: i32): i32 { return x * 2; }
const SCALE: readonly f32[] = [0.5];
export function ours(): void { table_set(table, 0, double); }
export function theirs(i: i32, x: i32): i32 { return table[i](x); }
export function viaGet(i: i32, x: i32): i32 { const f = table_get(table, i); return f(x); }
export function give(x: i32): i32 { return apply(double, x); }
export function take(x: i32): i32 { const f = pick(); return f(x) + i32(SCALE[0]); }
`;
  for (const [name, passes] of [['cross', MORE], ['cross_o2', [...MORE, '-O2']]]) {
    const table = new WebAssembly.Table({ element: 'anyfunc', initial: 4 });
    const other = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, 'other.wasm'))), { env: { table } }).exports;
    const g = buildFiles(name, { 'a.wts': source }, { passes, imports: { env: { table }, other } });
    other.put(1);
    assert.equal(g.theirs(1, 5), 6, 'their function through the table: call_indirect with our type');
    assert.equal(g.viaGet(1, 5), 6, 'their function read from the table: ref.cast to our type');
    g.ours();
    assert.equal(other.callTable(0, 5), 10, 'our function through the table, called by them');
    assert.equal(g.give(5), 10, 'our function handed to them as a reference');
    assert.equal(g.take(5), 6, 'their function handed to us as a reference');
  }
  const wat = watOf('cross');
  assert.match(wat, /^\(type \$bare\.0 \(func \(param i32\) \(result i32\)\)\)$/m, 'outside every recursion group');
  assert.match(wat, /^\(type \$arr\.\d+ \(array \(mut f32\)\)\)/m, 'an array of numbers too');
});

lang('several results of arrow functions, function types, Closure<..>, F extends and generics; [a, b] = f() to places; return [..] inside try .. finally', () => {
  const g = make('multi_more', `
function pair(a: i32): [i32, i32] { return [a, a + 1]; }
function gen<T>(x: T, n: i32): [T, i32] { return [x, n]; }
function use(f: (a: i32) => [i32, i32], a: i32): i32 { const [x, y] = f(a); return x * 10 + y; }
function useC(f: Closure<(a: i32) => [i32, i32]>, a: i32): i32 { const [x, y] = f(a); return x * 10 + y; }
function each<T, F extends (a: i32) => [i32, i32] = (a: i32) => [i32, i32]>(f: F, a: i32, more: T): i32 { const [x, y] = f(a); return x + y; }
export function bare(a: i32): i32 { return use(pair, a) + use((b: i32): [i32, i32] => { return [b, b]; }, a); }
export function closed(a: i32, k: i32): i32 { return useC((b: i32): [i32, i32] => { return [b + k, k]; }, a); }
export function copy(a: i32, k: i32): i32 { return each<i32>((b: i32): [i32, i32] => { return [b, k]; }, a, 0); }
export function generic(x: f64): f64 { const [v, n] = gen<f64>(x, 2); return v * f64(n); }
export function assign(a: i32): i32 { let x = 0; let y = 0; [x, y] = pair(a); [y, x] = pair(x + y); return x * 100 + y; }
let top: i32 = 0;
class P { v: i32 = 0; }
export function places(a: i32): i32 { const p = new P(); const arr: i32[] = [0, 0]; [p.v, arr[1]] = pair(a); [, top] = pair(9); return p.v + arr[1] + top; }
let fin: i32 = 0;
export function finallyPair(a: i32): [i32, i32] { try { return [a, fin]; } finally { fin = fin + 1; } }
export function finallyCall(a: i32): [i32, i32] { try { return pair(a); } finally { fin = fin + 1; } }
export function finSeen(): i32 { return fin; }
`);
  assert.equal(g.bare(3), 67);
  assert.equal(g.closed(3, 2), 52);
  assert.equal(g.copy(3, 2), 5);
  assert.equal(g.generic(1.5), 3);
  assert.equal(g.assign(3), 807);
  assert.equal(g.places(3), 17);
  assert.deepEqual(g.finallyPair(5), [5, 0]);
  assert.deepEqual(g.finallyCall(5), [5, 6]);
  assert.equal(g.finSeen(), 2);
  const wat = watOf('multi_more');
  assert.match(wat, /\(type \$bare\.\d+ \(func \(param i32\) \(result i32 i32\)\)\)/);
  assert.match(wat, /\(type \$fn\.\d+\.t \(func \(param \(ref null \$clo\.\d+\)\) \(param i32\) \(result i32 i32\)\)\)/);
  refuses('multi_argument', 'function gen<T>(x: T): T { return x; }\nfunction pair(): [i32, i32] { return [1, 2]; }\nexport function f(): i32 { const [a, b] = gen<[i32, i32]>(pair()); return a + b; }', /several values are the result of a function|not assignable/);
});

const CHAIN = `${outside('host', 'export const Fault: Tag<[i32]>; export function raise(n: i32): void;', 'Fault, raise', '../')}
export const Oops: Exported<Tag<[i32, f64]>> = new Tag<[i32, f64]>();
const Quiet = new Tag<[]>();
let cleanups: i32 = 0;
function act(n: i32): void { if (n == 1) throw Oops.with(7, 0.5); if (n == 2) throw Quiet.with(); if (n == 3) throw Fault.with(3); raise(n); }
export function all(n: i32): i32 {
  try { act(n); return 0; }
  catch (e) {
    if (Oops.is(e)) { const [a, b] = Oops.caught(e); return a + i32(b * 2.0); }
    else if (Quiet.is(e)) { return 20; }
    else { cleanups = cleanups + 1; if (n == 3) return 30; throw e; }
  }
}
export function some(n: i32): i32 {
  let r = -1;
  try { act(n); r = 0; }
  catch (e) { if (Quiet.is(e)) { r = 20; } else if (Fault.is(e)) { const [c] = Fault.caught(e); r = c; } }
  return r;
}
export function both(n: i32): i32 {
  let r = 0;
  try { act(n); } catch (e) { if (Quiet.is(e)) { r = 20; } else { r = 40; } } finally { cleanups = cleanups + 1000; }
  return r;
}
export function fin(n: i32): i32 { try { act(n); } finally { cleanups = cleanups + 100; } return 1; }
export function count(): i32 { return cleanups; }
`;

for (const [name, features, shapes] of [
  ['chain', 'exceptions', [/\(try_table \(catch \$Oops \$caught\.\d+\.0\) \(catch \$Quiet \$caught\.\d+\.1\) \(catch_all_ref \$all\.\d+\)/, /\(throw_ref \(local\.get \$t\.\d+\)\)/]],
  ['chain_legacy', 'exceptionsLegacy', [/\(catch \$Oops \(br \$caught\.\d+\.0\)\) \(catch \$Quiet \(br \$caught\.\d+\.1\)\) \(catch_all /, /\(rethrow \$try\.\d+\)/]],
]) {
  lang(`several tags and everything else in one try (${features}): each arm of the chain is a catch, the else is catch_all, throw e throws it again; finally runs for all`, () => {
    const Fault = new WebAssembly.Tag({ parameters: ['i32'] });
    const error = new Error('of the page');
    const raise = (n) => { if (n === 5) throw error; if (n === 6) throw new WebAssembly.Exception(Fault, [60]); };
    const g = make(name, CHAIN, { host: { Fault, raise } }, [`--features=${features},jsStringImports,multiMemory`]);
    const thrown = (f) => { try { f(); } catch (e) { return e; } return undefined; };
    assert.equal(g.all(0), 0);
    assert.equal(g.all(1), 8);
    assert.equal(g.all(2), 20);
    assert.equal(g.all(3), 30, 'a tag that the chain does not name lands in the else');
    assert.equal(thrown(() => g.all(5)), error, 'an exception of JavaScript lands in the else, and throw e hands the very same on');
    const again = thrown(() => g.all(6));
    assert.ok(again instanceof WebAssembly.Exception && again.is(Fault) && again.getArg(Fault, 0) === 60, 'a tag thrown again keeps its values');
    assert.equal(g.count(), 3);
    assert.equal(g.some(0), 0);
    assert.equal(g.some(2), 20);
    assert.equal(g.some(3), 3);
    assert.equal(g.some(6), 60);
    assert.ok(thrown(() => g.some(1)).is(g.Oops), 'without an else what the chain does not name goes past');
    assert.equal(thrown(() => g.some(5)), error);
    assert.equal(g.both(2) + g.both(1) + g.both(5), 100);
    assert.equal(g.count(), 3003);
    assert.equal(g.fin(0), 1);
    assert.ok(thrown(() => g.fin(1)).is(g.Oops));
    assert.equal(thrown(() => g.fin(5)), error);
    assert.equal(g.count(), 3303, 'finally ran each time: for nothing thrown, for a tag, for an exception of JavaScript');
    for (const shape of shapes) assert.match(watOf(name), shape);
  });
}

for (const [name, features, shape] of [['fin_plain', 'exceptions', /catch_all_ref/], ['fin_plain_legacy', 'exceptionsLegacy', /\(catch_all /]]) {
  lang(`try .. finally in a module without a tag (${features}): the finally runs for an exception of JavaScript too, which goes on unchanged`, () => {
    const error = new Error('of the page');
    const source = `${outside('host', 'export function raise(n: i32): void;', 'raise', '../')}
class Bad { n: i32; constructor(n: i32) { this.n = n; } }
let cleanups: i32 = 0;
export function fin(n: i32): i32 { try { if (n == 2) throw new Bad(n); raise(n); } finally { cleanups = cleanups + 100; } return 1; }
export function both(n: i32): i32 { try { raise(n); if (n == 2) throw new Bad(n); return 1; } catch (e) { return e instanceof Bad ? -e.n : -1; } finally { cleanups = cleanups + 1; } }
export function count(): i32 { return cleanups; }
`;
    const g = make(name, source, { host: { raise: (n) => { if (n === 5) throw error; } } }, [`--features=${features},jsStringImports,multiMemory`]);
    const thrown = (f) => { try { f(); } catch (e) { return e; } return undefined; };
    assert.match(watOf(name), shape);
    assert.doesNotMatch(watOf(name), /\(tag \$(?!thrown)/, 'the module has no tag of its own');
    assert.equal(g.fin(0), 1);
    assert.equal(thrown(() => g.fin(5)), error, 'the very same error');
    assert.ok(thrown(() => g.fin(2)) instanceof WebAssembly.Exception);
    assert.equal(g.count(), 300);
    assert.deepEqual([g.both(0), g.both(2)], [1, -2]);
    assert.equal(thrown(() => g.both(5)), error, 'a catch of objects does not take it, the finally still runs');
    assert.equal(g.count(), 303);
  });
}

lang('a catch by tags: what is refused', () => {
  const tag = 'const Oops = new Tag<[i32]>();\nfunction act(): void { throw Oops.with(1); }\n';
  refuses('chain_after', `${tag}export function f(): i32 { let r = 0; try { act(); } catch (e) { if (Oops.is(e)) { r = 1; } r = r + 1; } return r; }`, /nothing stands after the chain/);
  refuses('chain_mixed', `${tag}export function f(n: i32): i32 { let r = 0; try { act(); } catch (e) { if (Oops.is(e)) { r = 1; } else if (n > 0) { r = 2; } } return r; }`, /each if asks one tag/);
});

const compiled = (name, source) => { const f = resolve(OUT, name + '.wts'); writeFileSync(f, source); return compile(f); };
lang('@inline, @noinline, @removable, @idempotent: annotations that Binaryen reads, before functions, methods and imports; the program is the same', () => {
  const source = `${outside('m', '@removable @idempotent export function look(n: i32): i32;', 'look')}
@removable declare function here(n: i32): i32;
@noinline export function small(n: i32): i32 { return n + 1; }
@inline
function big(n: i32): i32 { let s = 0; for (let i = 0; i < n; i++) { s += i * n; s ^= i; s += s >> 3; } return s; }
@noinline function same<T>(x: T): T { return x; }
class Box { n: i32 = 4; @noinline twice(): i32 { return this.n * 2; } }
export function run(n: i32): i32 { return small(n) + big(n) + same<i32>(n) + new Box().twice(); }
export function idle(n: i32): void { look(n); here(n); }
export function twice(n: i32): i32 { return look(n) + look(n); }`;
  const wat = compiled('hints', source);
  assert.match(wat, /\(@binaryen\.inline "\\00"\) \(func \$small /);
  assert.match(wat, /\(@binaryen\.inline "\\7f"\) \(func \$big /);
  assert.match(wat, /\(@binaryen\.inline "\\00"\) \(func \$Box\.twice /);
  assert.match(wat, /\(@binaryen\.removable\.if\.unused\) \(@binaryen\.idempotent\) \(func \$look \(import "m" "look"\)/);
  assert.equal(wat.match(/\(@binaryen/g).length, 7, 'the copy of the generic too');
  const plain = compiled('hints_none', source.replace('@removable declare', 'declare').replace(/@(noinline|inline) ?/g, ''));
  // the declarations of "m" are the same file in both
  const bare = (text) => text.replace(/\(@binaryen[^)]*\) /g, '');
  const shape = (text) => bare(text).replace(/\(import "env" "here" \(func \$here (.*)\)\)/, '(func $here (import "env" "here") $1)');
  assert.equal(shape(wat), shape(plain).replaceAll('hints_none', 'hints'));
  // what wasm-opt makes of the promises: a call that nobody needs goes
  writeFileSync(resolve(OUT, 'hints.wat'), wat);
  opt([resolve(OUT, 'hints.wat'), ...G, ...MORE, '-O3', '-S', '-o', resolve(OUT, 'hints.opt.wat')]);
  const made = readFileSync(resolve(OUT, 'hints.opt.wat'), 'utf8');
  assert.doesNotMatch(made, /call \$here/, '@removable');
  assert.equal(made.match(/call \$look/g).length, 1, '@idempotent');
  assert.match(made, /call \$small/, '@noinline');
  assert.doesNotMatch(made, /call \$big/, '@inline');
});

lang('a hint that says nothing where it stands is refused', () => {
  refuses('hint_class', '@inline class A { n: i32 = 0; } export function f(): i32 { return new A().n; }', /@inline stands before a function or a method/);
  refuses('hint_let', '@removable let n: i32 = 0; export function f(): i32 { return n; }', /@removable stands before a function or a method/);
  refuses('hint_both', '@inline @noinline export function f(): i32 { return 1; }', /one of the two/);
  refuses('hint_void', '@removable export function f(): void {}', /this one gives nothing/);
  refuses('hint_body', '@inline declare function g(): i32; export function f(): i32 { return g(); }', /no body here/);
});

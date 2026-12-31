// `F extends (x: T) => R`: a copy of the generic for each function it is given. No closure object, no call_ref.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { build, refuses, watOf } from './helpers.mjs';

const each = (f) => `
  function forEach<T, F extends (x: T) => void>(a: T[], f: ${f}): void { for (let i = 0; i < a.length; i++) f(a[i]); }
  function fold<T, F extends (acc: T, x: T) => T = (acc: T, x: T) => T>(a: T[], zero: T, f: ${f === 'F' ? 'F' : 'Closure<(acc: T, x: T) => T>'}): T { let acc = zero; for (let i = 0; i < a.length; i++) acc = f(acc, a[i]); return acc; }
  function twice<F extends (x: i32) => i32>(x: i32, f: ${f === 'F' ? 'F' : 'Closure<(x: i32) => i32>'}): i32 { return inner<F>(inner<F>(x, f), f); }
  function inner<F extends (x: i32) => i32>(x: i32, f: ${f === 'F' ? 'F' : 'Closure<(x: i32) => i32>'}): i32 { return f(x); }
  function down<F extends (x: i32) => void>(n: i32, f: ${f === 'F' ? 'F' : 'Closure<(x: i32) => void>'}): void { if (n == 0) return; f(n); down<F>(n - 1, f); }
  function numbers(n: i32): i32[] { const a = new Array<i32>(n); for (let i = 0; i < n; i++) a[i] = i + 1; return a; }
  function triple(x: i32): i32 { return x * 3; }
  export function sum(n: i32, k: i32): i32 { const a = numbers(n); let s = 0; forEach<i32, ${f === 'F' ? '(x: i32) => void' : 'Closure<(x: i32) => void>'}>(a, (x: i32): void => { s += x * k; }); return s; }
  export function most(n: i32): i32 { return fold<i32>(numbers(n), 0, (acc: i32, x: i32): i32 => acc > x ? acc : x); }
  export function scaled(n: i32, k: i32): i32 { return fold<i32>(numbers(n), 0, (acc: i32, x: i32): i32 => acc + x * k); }
  export function named(x: i32): i32 { return twice<(x: i32) => i32>(x, triple); }
  export function added(x: i32, k: i32): i32 { return twice<(x: i32) => i32>(x, (v: i32): i32 => v + k); }
  export function counted(n: i32): i32 { let s = 0; down<(x: i32) => void>(n, (x: i32): void => { s = s * 10 + x; }); return s; }`;

test('a function given for F is called by name: no object and no call_ref; the results are those of Closure<..>', () => {
  const direct = build('callee', each('F'));
  const closed = build('calleeclosed', each('Closure<(x: T) => void>'));
  for (const g of [direct, closed]) {
    assert.equal(g.sum(4, 3), 30);
    assert.equal(g.most(5), 5);
    assert.equal(g.scaled(3, 2), 12);
    assert.equal(g.named(2), 18);
    assert.equal(g.added(1, 5), 11);
    assert.equal(g.counted(3), 321);
  }
  const text = watOf('callee');
  assert.doesNotMatch(text, /call_ref/);
  assert.doesNotMatch(text, /\$clo\.|\$env\./);
  // the one object: the cell of a variable that the function assigns, made once by the function that has the variable
  assert.deepEqual([...new Set(text.match(/struct\.new \$[\w.]+/g))], ['struct.new $cell.0']);
  // a copy for each function, and the same copy where the function is the same (down calls itself)
  assert.equal(text.match(/^\(func \$down<[^ ]*@lambda\.\d+ /gm).length, 1);
  assert.match(text, /\(func \$twice<[^ ]*@triple /);
  assert.match(text, /\(call \$triple /);
});

test('a function given for F is not kept', () => {
  const head = 'class Box { f: Closure<(x: i32) => i32> | null = null; }\n';
  refuses('keep1', `${head}function keep<F extends (x: i32) => i32>(b: Box, f: F): void { b.f = f; }\nexport function run(): void { keep<(x: i32) => i32>(new Box(), (x: i32): i32 => x); }`, /Use Closure<…> to keep a function/);
  refuses('keep2', 'function keep<F extends (x: i32) => i32>(f: F): i32 { const g = (): i32 => f(1); return g(); }\nexport function run(): i32 { return keep<(x: i32) => i32>((x: i32): i32 => x); }', /a closure does not take it/);
});

test('a function value given for F: the copy is handed the value and calls it; nothing is made', () => {
  const source = `
    function call<F extends (x: i32) => i32>(f: F, x: i32): i32 { return f(x) + f(x + 1); }
    function triple(x: i32): i32 { return x * 3; }
    function pick(k: i32): Closure<(x: i32) => i32> { return (x: i32): i32 => x + k; }
    export function bare(x: i32): i32 { const g: (x: i32) => i32 = triple; return call<(x: i32) => i32>(g, x); }
    export function closed(x: i32, k: i32): i32 { return call<(x: i32) => i32>(pick(k), x); }`;
  const g = build('heldvalue', source);
  assert.equal(g.bare(1), 9);
  assert.equal(g.closed(1, 10), 23);
  assert.equal(watOf('heldvalue').match(/struct\.new/g).length, 1); // pick's closure
});

test('a function by its name where Closure<..> is needed: one object for the function, made with the module', () => {
  const source = `
    function apply(f: Closure<(x: i32) => i32>, x: i32): i32 { return f(x); }
    function triple(x: i32): i32 { return x * 3; }
    export function run(x: i32): i32 { return apply(triple, x) + apply(triple, 1) + apply((v: i32): i32 => v + 1, x); }`;
  assert.equal(build('wrapper', source).run(2), 12);
  const text = watOf('wrapper');
  assert.equal(text.match(/\(global \$triple\.closure /g).length, 1);
  assert.doesNotMatch(text.replace(/^\(global .*$/gm, ''), /struct\.new/);
});

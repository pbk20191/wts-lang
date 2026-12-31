// A function type `(a: A) => R` is a bare reference to a function (ref.func, call_ref): no object, no hidden argument. A function
// that takes something from around it is a `Closure<(a: A) => R>`, an object, and nothing else is.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, OUT, buildFiles, lang, watOf, SUBSET_EXT } from './helpers.mjs';

lang('a closure that takes several things: its environment is a final struct, cast once where the function starts, and each thing read once into a local', () => {
  const g = buildFiles('closure_env', { [`m${SUBSET_EXT}`]: `export function f(a: i32, b: i32): i32 {
  let s = 0;
  const g: Closure<(x: i32) => i32> = (x: i32): i32 => { s += a; if (x > 1) { s += b; } return x + a + b + s; };
  return g(1) + g(2);
}` });
  assert.equal(g.f(3, 4), (1 + 3 + 4 + 3) + (2 + 3 + 4 + 10));
  const wat = watOf('closure_env');
  assert.match(wat, /\(type \$env\.0 \(sub final \$clo\.0 \(struct /, 'final: the cast is one comparison of types');
  const body = wat.slice(wat.indexOf('(func $lambda.0'));
  assert.equal(body.match(/ref\.cast/g).length, 1, 'one cast');
  assert.match(body, /\(func \$lambda\.0 [^\n]*\n[^\n]*\n\s*\(local\.set \$env \(ref\.cast \(ref null \$env\.0\) \(local\.get \$env\.in\)\)\)/, 'at the start, into a local');
  assert.equal(body.match(/struct\.get \$env\.0/g).length, 3, 'each of the three read once, however often it is used');
});

const E = SUBSET_EXT;
const alone = (name, source, args = []) => {
  const f = resolve(OUT, `${name}${E}`);
  writeFileSync(f, source);
  const r = spawnSync(BIN, [f, '-o', resolve(OUT, `${name}.alone.wat`), ...args], { encoding: 'utf8' });
  return r.status === 0 ? '' : r.stderr;
};

lang('a bare function reference: a top-level function and an arrow that takes nothing; called by call_ref, nothing allocated', () => {
  const source = `function double(x: i32): i32 { return x * 2; }
    function apply(f: (x: i32) => i32, x: i32): i32 { return f(x); }
    class Ops { run: (x: i32) => i32; constructor(run: (x: i32) => i32) { this.run = run; } }
    function pick(i: i32): (x: i32) => i32 { const table: ((x: i32) => i32)[] = [double, (x: i32): i32 => x + 1]; return table[i]; }
    let last: ((x: i32) => i32) | null = null;
    export function a(x: i32): i32 { return apply(double, x); }
    export function b(x: i32): i32 { return apply((y: i32): i32 => y - 1, x); }
    export function c(x: i32): i32 { const o = new Ops(double); const p = pick(1); return o.run(x) + p(x); }
    export function d(x: i32): i32 { const f = (y: i32): i32 => y * 3; last = f; return f(x); }
    export function e(): bool { return last === null; }`;
  const g = buildFiles('bare', { [`m${E}`]: source });
  assert.equal(g.e(), 1);
  assert.deepEqual([g.a(4), g.b(4), g.c(4), g.d(4), g.e()], [8, 3, 13, 12, 0]);
  const wat = watOf('bare');
  assert.match(wat, /\(type \$bare\.0 \(func \(param i32\) \(result i32\)\)\)/);
  assert.match(wat, /\(func \$double \(type \$bare\.0\) \(param \$x i32\)/);
  assert.match(wat, /\(call_ref \$bare\.0 /);
  assert.ok(!wat.includes('$clo.') && !wat.includes('$env.'), 'no closure object in the module');
  const made = wat.match(/struct\.new \$\S+/g) ?? [];
  assert.deepEqual([...new Set(made)], ['struct.new $Ops'], 'the only struct made is the Ops');
});

lang('a function that takes from around it is a Closure<..>; the bare type refuses it, and a Closure refuses a bare function', () => {
  const source = `function apply(f: Closure<(x: i32) => i32>, x: i32): i32 { return f(x); }
    export function a(x: i32, k: i32): i32 { return apply((y: i32): i32 => y + k, x); }
    export function b(x: i32): i32 { return apply((y: i32): i32 => y + 1, x); }
    export function c(x: i32, k: i32): i32 { const f = (y: i32): i32 => y * k; return f(x); }`;
  const g = buildFiles('closed', { [`m${E}`]: source });
  assert.deepEqual([g.a(4, 2), g.b(4), g.c(4, 5)], [6, 5, 20]);
  assert.match(watOf('closed'), /\(type \$clo\.0 /);
  for (const [text, said] of [
    ['function apply(f: (x: i32) => i32, x: i32): i32 { return f(x); } export function a(x: i32, k: i32): i32 { return apply((y: i32): i32 => y + k, x); }', /the function takes k from around it: a bare function takes nothing\. Its type is then Closure</],
    ['function apply(f: Closure<(x: i32) => i32>, x: i32): i32 { return f(x); } export function a(g: (x: i32) => i32, x: i32): i32 { return apply(g, x); }', /bare\.\d+ given where fn\.\d+ is needed/],
    ['function apply(f: (x: i32) => i32, x: i32): i32 { return f(x); } export function a(x: i32, k: i32): i32 { const f = (y: i32): i32 => y + k; return apply(f, x); }', /given where bare\.\d+ is needed/],
    ['function add(a: i32, b: i32 = 1): i32 { return a + b; } export function a(): i32 { const f = add; return f(1, 2); }', /add has parameters that may be left out/],
  ]) assert.match(alone('bare_bad', text), said);
});

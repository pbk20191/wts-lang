// All that is wrong with a source, told at once: each declaration, each function, each statement in it, each variable at the top, what
// is read off the text before anything is translated, a generic with no copy and the side of a condition the build does not take. What is met first
// is told first, as when the compiler stopped there; what a refusal brings after it (a variable that was not declared, the same null
// said twice) is not told; at most 20 are, and how many more there are.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { BIN, OUT, lang, skip, SUBSET_EXT } from './helpers.mjs';

/** The lines that a build of [source] prints where it fails, with the file's name taken out. */
const told = (name, source, args = []) => {
  const f = resolve(OUT, `${name}${SUBSET_EXT}`);
  writeFileSync(f, source);
  const r = spawnSync(BIN, ['build', f, ...args, '-o', resolve(OUT, `${name}.wat`)], { encoding: 'utf8', env: { ...process.env, WTSC_CACHE: 'off' } });
  assert.notEqual(r.status, 0, `${name} was built`);
  return r.stderr.trim().split('\n').map((l) => l.replace(`${f}:`, ''));
};

lang('errors: every function, and every statement in one, at once; the first as before', () => {
  assert.deepEqual(told('many_functions', [
    'export function one(x: i32): i32 {',
    '  let a: i32 = "text";',
    '  let b: i32 = nothing;',
    '  return x;',
    '}',
    'export function two(): i32 { return y; }',
    'export function three(): i32 { return 1 + "s"; }',
  ].join('\n')), [
    '2:7: string given where i32 is needed',
    '3:16: nothing is not a variable of this file',
    '6:37: y is not a variable of this file',
    '7:39: i32 + string: both sides are i32 or both f64 (f64(x) and i32(x) change one)',
  ]);
  // in a method, a constructor, a block, a loop, a closure
  assert.deepEqual(told('many_members', [
    'class P extends VObject {',
    '  n: i32 = 0;',
    '  constructor() { super(); this.n = "a"; this.m = 1; }',
    '  get(): i32 { if (this.n > 0) { return q; } for (let i = 0; i < 3; i++) { this.n += "b"; } return this.n; }',
    '}',
    'export function f(): i32 { const g = (): i32 => { return r; }; return g(); }',
  ].join('\n')), [
    '4:41: q is not a variable of this file',
    '4:76: i32 + string: both sides are i32 or both f64 (f64(x) and i32(x) change one)',
    '3:28: string given where i32 is needed',
    '3:42: this.m: no field of that name',
    '6:58: r is not a variable of this file',
  ]);
});

lang('errors: what a refused statement leaves is not refused again', () => {
  // a is declared by the statement that is refused: what reads it is not told of, what does not read it is
  assert.deepEqual(told('cascade', [
    'export function f(x: i32): i32 {',
    '  let a: i32 = "text";',
    '  let c: i32 = a + 1;',
    '  a = 2;',
    '  return x + q;',
    '}',
    'export function g(): i32 { return a; }',
  ].join('\n')), [
    '2:7: string given where i32 is needed',
    '5:14: q is not a variable of this file',
    '7:35: a is not a variable of this file',
  ]);
});

lang('errors: what is read off the text before the translation is all told, and not again by the translation', () => {
  assert.deepEqual(told('early', [
    'class Q extends VObject {}',
    'class P extends VObject {',
    '  x: i32;',
    '  next: Q = null;',
    '  constructor() { super(); }',
    '}',
    'enum A { a, b }',
    'enum B { c, d }',
    'export function one(x: i32): i32 {',
    '  let q: Q = null;',
    '  if (A.a == B.c) return 1;',
    '  return x + "s";',
    '}',
    'export function two(): Q { return null; }',
    'export function three(): i32 { return zz; }',
  ].join('\n')), [
    '4:3: null given where the type does not say `| null`',
    '10:7: null given where the type does not say `| null`',
    '14:28: null returned where the type does not say `| null`',
    '3:3: x has no value: the constructor does not set it on every way through it. Give it one here (= ..), set it in the constructor, or write x! if it is set elsewhere',
    '11:7: A.a is of the enum A and B.c of B: members of two enums are never the same',
    '12:10: i32 + string: both sides are i32 or both f64 (f64(x) and i32(x) change one)',
    '15:39: zz is not a variable of this file',
  ]);
  // a parameter whose default is null: once, not again where the declaration is read
  assert.deepEqual(told('early_default', 'class P {} function g(p: P = null): void {}\nexport function f(): i32 { return "s"; }'), [
    '1:23: null given where the type does not say `| null`',
    '2:28: string returned where i32 is needed',
  ]);
});

lang('errors: a declaration that is refused does not stop the build; what names it is not refused again', () => {
  assert.deepEqual(told('declarations', [
    '@open class A extends VObject { n: i32 = 1; }',
    'class B extends Nope { w: i32 = 2; }',
    'class C extends B { x: i32 = 3; }',
    'class D extends VObject {',
    '  v: number = 0;',
    '  [k: string]: i32;',
    '  constructor(a: number) { super(); }',
    '  get(i: i32): i32 { return this.v + i; }',
    '  at(i: i32): i32 { return i; }',
    '}',
    'function g(s: number): i32 { return 1; }',
    'interface S { area(): number; }',
    'export function f(a: A | null, d: D): i32 {',
    '  if (!(a instanceof C)) return -1;',
    '  const e = new D(1);',
    '  let x = g(2) + d[0] + d.get(1);',
    '  return a.x;',
    '}',
    'export function h(): i32 { return "t"; }',
  ].join('\n')), [
    '2:17: Nope is not a class of this file',
    '3:17: B is not open: write @open class B',
    '5:6: `number` is not in the subset: i32 or f64',
    '6:3: a class is indexed by an i32: [i: i32]: T',
    '7:18: `number` is not in the subset: i32 or f64',
    '11:15: `number` is not in the subset: i32 or f64',
    '12:23: `number` is not in the subset: i32 or f64',
    '19:28: string returned where i32 is needed',
  ]);
  // a field whose type is refused is not told again as one that has no value
  assert.deepEqual(told('declarations_field', 'class P extends VObject { x: number; constructor() { super(); } }\nexport function f(): i32 { return "s"; }'), [
    '1:30: `number` is not in the subset: i32 or f64',
    '2:28: string returned where i32 is needed',
  ]);
});

lang('errors: what is wrong with how the classes go together does not stop the build either', () => {
  assert.deepEqual(told('linking', [
    '@open class A extends VObject {',
    '  n: i32 = 1;',
    '  @open m(): i32 { return 1; }',
    '  @open k(x: i32): i32 { return x; }',
    '}',
    'class B extends A {',
    '  n: i32 = 2;',
    '  p: i32 = 1;',
    '  m(): i32 { return 2; }',
    '  override k(x: f64): i32 { return 1; }',
    '  override z(): i32 { return 3; }',
    '}',
    'abstract class S extends VObject { abstract area(): f64; }',
    'class Q extends S { }',
    'interface I { size(): i32; }',
    '@open class R extends VObject implements I { size(): f64 { return 1.0; } }',
    'class R2 extends R { }',
    'export function f(b: B): i32 { return b.m() + b.k(1) + b.n; }',
    'export function g(): i32 { const q = new Q(); const i: I = new R2(); return "s"; }',
    'export function h(): i32 { return "t"; }',
  ].join('\n')), [
    '6:1: B: n is a field of A already',
    '9:3: B.m is a method of a base too: it says override',
    '10:3: B.k has other types than A.k: an override has the same',
    '11:3: B.z says override, and no base of B has a z',
    '16:46: R.size has other types than I.size: it has the same',
    '14:1: Q has no method area, which the abstract class S asks for',
    '19:70: string returned where i32 is needed',
    '20:28: string returned where i32 is needed',
  ]);
  // a class that extends one whose constructor is refused: its super(..) is not refused again
  assert.deepEqual(told('linking_super', '@open class M extends VObject { constructor(private z: i32) { super(); } }\nclass L extends M { constructor(n: i32) { super(n); } }\nexport function f(): i32 { return "s"; }'), [
    '1:45: a field is declared in the class, and what is kept is seen: z: T; constructor(z: T) { this.z = z; }',
    '3:28: string returned where i32 is needed',
  ]);
});

lang('errors: each variable at the top', () => {
  assert.deepEqual(told('globals', 'let g: i32 = "no";\nlet h: i32 = 1 + "x";\nexport function f(): i32 { return g + h + "z"; }'), [
    '1:14: a constant is made of numbers written out, other constants and operators',
    '2:18: a constant is made of numbers written out, other constants and operators',
    '3:35: i32 + string: both sides are i32 or both f64 (f64(x) and i32(x) change one)',
  ]);
});

lang('errors: what the build does not translate is told with what it does', () => {
  assert.deepEqual(told('unbuilt', [
    'function g<T>(x: T): i32 { return x.nope; }',
    'export function f(): i32 { if ($wts.feature.threads) { return nope(); } return 1; }',
    'export function h(): i32 { return zz; }',
  ].join('\n')), [
    '3:35: zz is not a variable of this file',
    '1:35: x.nope: no field of that name',
    '2:63: nope is not a function of this file (with --features=+threads: a side that this build does not take)',
  ]);
  // two sides that are not taken: each says which
  assert.deepEqual(told('unbuilt_two', [
    'export function f(): i32 { if ($wts.feature.threads) { return one(); } if ($wts.define.FAST) { return two; } return 1; }',
  ].join('\n'), ['--define', 'FAST=false']).map((l) => l.replace(/^\S+ /, '')).sort(), [
    'one is not a function of this file (with --features=+threads: a side that this build does not take)',
    'two is not a variable of this file (with --define FAST=true: a side that this build does not take)',
  ]);
});

lang('errors: at most 20, and how many more', () => {
  const lines = told('most', Array.from({ length: 25 }, (_, i) => `export function f${i}(): i32 { return n${i}; }`).join('\n'));
  assert.equal(lines.length, 21);
  assert.equal(lines[0], `1:${'export function f0(): i32 { return '.length + 1}: n0 is not a variable of this file`);
  assert.equal(lines[20], 'and 5 more');
});

// the editor's server is for Node alone (as test/lsp.test.mjs: not in Bun, not in a browser)
test('errors: the language server is told what wtsc prints, all of it', { skip: skip || ((globalThis.Bun || !process.versions?.node) && 'Node alone') }, () => {
  const f = resolve(OUT, `worker_many${SUBSET_EXT}`);
  writeFileSync(f, 'export function f(x: i32): i32 {\n  let a: i32 = "text";\n  let c: i32 = a + 1;\n  return x + q;\n}\nexport function g(): i32 { return 1 + "s"; }\n');
  const cli = spawnSync(BIN, ['build', f, '-o', resolve(OUT, 'worker_many.wat')], { encoding: 'utf8', env: { ...process.env, WTSC_CACHE: 'off' } });
  const ask = JSON.stringify({ check: true, file: f, hints: [f], every: false });
  const worker = spawnSync(BIN, ['lsp-worker'], { input: `${ask}\n`, encoding: 'utf8' });
  const answer = JSON.parse(worker.stdout.trim());
  assert.equal(answer.error, cli.stderr.trim());
  assert.equal(answer.error.split('\n').length, 3);
  assert.ok(answer.hints.length > 0);
});

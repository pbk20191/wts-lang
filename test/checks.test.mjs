// What TypeScript refused beside the compiler, and the compiler now refuses alone: who may name a member (private, protected), a
// field that the constructor leaves without a value, an array that is readonly, what a type parameter extends, members of two
// enums compared; and what the build
// does not translate, read all the same: a generic of which no copy is made, the other side of a condition of the build.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, OUT, buildFiles, lang, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
const alone = (name, source, args = []) => {
  const f = resolve(OUT, `${name}${E}`);
  writeFileSync(f, source);
  const r = spawnSync(BIN, [f, ...args, '-o', resolve(OUT, `${name}.alone.wat`)], { encoding: 'utf8' });
  return r.status === 0 ? '' : r.stderr;
};
const each = (name, cases, re, args) => { for (const [n, source] of cases.entries()) assert.match(alone(`${name}_${n}`, source, args), re, source); };
const taken = (name, cases, args) => { for (const [n, source] of cases.entries()) assert.equal(alone(`${name}_${n}`, source, args), '', source); };

lang('private and protected: a member is named where its class says it may be', () => {
  each('private_no', [
    '@open class A extends VObject { private x: i32 = 0; }\nexport function f(a: A): i32 { return a.x; }',
    '@open class A extends VObject { private x: i32 = 0; }\nexport function f(a: A): void { a.x = 1; }',
    '@open class A extends VObject { private m(): i32 { return 1; } }\nexport function f(a: A): i32 { return a.m(); }',
    '@open class A extends VObject { private static n: i32 = 1; }\nexport function f(): i32 { return A.n; }',
    '@open class A extends VObject { private x: i32 = 0; }\n@open class B extends A { g(): i32 { return this.x; } }\nexport function f(b: B): i32 { return b.g(); }',
  ], /x is private|m is private|n is private/);
  each('protected_no', [
    '@open class A extends VObject { protected x: i32 = 0; }\nexport function f(a: A): i32 { return a.x; }',
    '@open class A extends VObject { protected static n: i32 = 1; }\nexport function f(): i32 { return A.n; }',
    '@open class A extends VObject { protected x: i32 = 0; }\n@open class B extends A { g(a: A): i32 { return a.x; } }\nexport function f(b: B): i32 { return b.g(b); }',
  ], /is protected/);
  each('made_no', [
    '@open class A extends VObject { private constructor() { super(); } }\nexport function f(): i32 { const a = new A(); return 1; }',
    '@open class A extends VObject { protected constructor() { super(); } }\nexport function f(): i32 { const a = new A(); return 1; }',
  ], /the constructor of A is (private|protected)/);
  each('below_no', [
    '@open class A extends VObject { @open private m(): i32 { return 1; } }\nclass B extends A { override m(): i32 { return 2; } }\nexport function f(): i32 { return 1; }',
    '@open class A extends VObject { @open m(): i32 { return 1; } }\nclass B extends A { protected override m(): i32 { return 2; } }\nexport function f(): i32 { return 1; }',
    '@open class A extends VObject { private constructor() { super(); } }\nclass B extends A {}\nexport function f(): i32 { return 1; }',
  ], /m is private in A|m is public in A|the constructor of A is private: no class extends it/);
  taken('access_yes', [
    '@open class A extends VObject { private constructor() { super(); } static make(): A { return new A(); } }\nexport function f(): i32 { const a = A.make(); return 1; }',
    '@open class A extends VObject { @open protected m(): i32 { return 1; } }\nclass B extends A { override m(): i32 { return 2; } }\nexport function f(): i32 { return new B().m(); }',
    '@open class A extends VObject { private x: i32 = 1; get(): i32 { return this.x; } same(o: A): i32 { return o.x; } }\nexport function f(a: A): i32 { return a.get() + a.same(a); }',
    '@open class A extends VObject { protected x: i32 = 1; }\n@open class B extends A { g(): i32 { return this.x; } h(o: B): i32 { return o.x; } }\nexport function f(b: B): i32 { return b.g() + b.h(b); }',
    '@open class A extends VObject { private static n: i32 = 1; static get(): i32 { return A.n; } }\nexport function f(): i32 { return A.get(); }',
    '@open class A extends VObject { private x: i32 = 1; m(): i32 { const g = (): i32 => this.x; return g(); } }\nexport function f(a: A): i32 { return a.m(); }',
    'class Box<T> { private v: T; constructor(v: T) { this.v = v; } same(o: Box<T>): T { return o.v; } }\nexport function f(): i32 { const b = new Box<i32>(2); return b.same(b); }',
  ]);
});

lang('a field with no value of its own is set by the constructor on every way through it', () => {
  each('field_no', [
    '@open class A extends VObject { x: i32; }\nexport function f(): i32 { return new A().x; }',
    '@open class A extends VObject { next: A | null; }\nexport function f(): i32 { return 1; }',
    '@open class A extends VObject { x: i32; constructor(k: bool) { super(); if (k) { this.x = 1; } } }\nexport function f(): i32 { return new A(true).x; }',
    '@open class A extends VObject { x: i32; constructor(k: bool) { super(); if (k) { return; } this.x = 1; } }\nexport function f(): i32 { return new A(true).x; }',
    '@open class A extends VObject { x: i32; constructor(n: i32) { super(); while (n > 0) { this.x = n; n--; } } }\nexport function f(): i32 { return new A(1).x; }',
    '@open class A extends VObject { x: i32; constructor(n: i32) { super(); switch (n) { case 1: this.x = 1; break; } } }\nexport function f(): i32 { return new A(1).x; }',
  ], /x has no value|next has no value/);
  taken('field_yes', [
    '@open class A extends VObject { x: i32; constructor(k: bool) { super(); if (k) { this.x = 1; } else { this.x = 2; } } }\nexport function f(): i32 { return new A(true).x; }',
    '@open class A extends VObject { x: i32; constructor(k: bool) { super(); if (!k) { throw new A(true); } this.x = 1; } }\nexport function f(): i32 { return new A(true).x; }',
    '@open class A extends VObject { x: i32; y: i32; constructor() { super(); this.x = this.y = 3; } }\nexport function f(): i32 { return new A().x; }',
    '@open class A extends VObject { x: i32; constructor(n: i32) { super(); switch (n) { case 1: this.x = 1; break; default: this.x = 2; } } }\nexport function f(): i32 { return new A(1).x; }',
    '@open class A extends VObject { x!: i32; }\nexport function f(): i32 { return new A().x; }',
    'class P { x: i32; constructor(x: i32) { this.x = x; } }\nexport function f(): i32 { return new P(2).x; }',
  ]);
});

lang('readonly T[]: the places are not written through it, and it does not go where T[] is written', () => {
  each('readonly_no', [
    'export function f(a: readonly i32[]): void { a[0] = 1; }',
    'export function f(a: readonly i32[]): void { a[0] += 1; }',
    'export function f(a: readonly i32[]): void { array_fill(a, 0, 1, 1); }',
  ], /a is a readonly array/);
  each('readonly_given', [
    'function g(a: i32[]): void {}\nexport function f(a: readonly i32[]): void { g(a); }',
    'export function f(a: readonly i32[]): i32[] { return a; }',
  ], /the one given is readonly, the one needed is written/);
  taken('readonly_yes', [
    'function g(a: readonly i32[]): i32 { return a[0] + a.length; }\nexport function f(a: i32[]): i32 { return g(a); }',
    'export function f(a: readonly f64[]): f64 { let s = 0.0; for (const x of a) { s += x; } return s; }',
  ]);
});

lang('T extends C: a copy is made only for a type that is a C', () => {
  each('extends_no', [
    'function g<T extends number>(x: T): T { return x; }\nexport function f(): bool { return g<bool>(true); }',
    '@open class A extends VObject {}\nfunction g<T extends i32>(x: T): T { return x; }\nexport function f(): void { g<A>(new A()); }',
    'interface S { area(): f64; }\n@open class B extends VObject {}\nclass Box<T extends S> { v: T; constructor(v: T) { this.v = v; } }\nexport function f(): void { const b = new Box<B>(new B()); }',
  ], /is given for T, which extends/);
  taken('extends_yes', [
    'function g<T extends number>(x: T): T { return x; }\nexport function f(): f64 { return g<f64>(1.0) + f64(g<i32>(2)); }',
    'interface S { area(): f64; }\n@open class A extends VObject implements S { area(): f64 { return 1.0; } }\nclass Box<T extends S> { v: T; constructor(v: T) { this.v = v; } }\nexport function f(): f64 { return new Box<A>(new A()).v.area(); }',
  ]);
});

lang('what the build does not translate is read: a generic with no copy, the other side of a condition of the build', () => {
  each('unbuilt_no', [
    'function g<T>(x: T): i32 { return x.nope; }\nexport function f(): i32 { return 1; }',
    'class Box<T> { v: T; constructor(v: T) { this.v = v; } bad(): i32 { return this.w; } }\nexport function f(): i32 { return 1; }',
    'interface S { area(): f64; }\nfunction g<T extends S>(x: T): f64 { return x.volume(); }\nexport function f(): i32 { return 1; }',
  ], /no field of that name|no method of that name|is not a method of S/);
  assert.match(alone('unbuilt_side', 'export function f(): i32 { if ($wts.feature.threads) { return nope(); } return 1; }'), /nope.*\(with --features=\+threads: a side that this build does not take\)/);
  assert.match(alone('unbuilt_else', 'export function f(): i32 { if ($wts.feature.threads) { return 1; } else { return nope(); } }', ['--features=+threads']), /\(with --features=-threads: a side that this build does not take\)/);
  assert.match(alone('unbuilt_define', 'export function f(): i32 { if ($wts.define.FAST) { return nope; } return 1; }', ['--define', 'FAST=false']), /\(with --define FAST=true: a side that this build does not take\)/);
  // the readings of the sides run side by side (WTSC_THREADS: how many at most); what they find is told in the order of one reading
  // after another, the generic first, then the names asked about in their order: the same with any number of threads
  const several = 'function g<T>(x: T): i32 { return x.nope; }\nexport function f(x: i32): i32 {\n  if ($wts.feature.threads) { x = x + noA; }\n  if ($wts.feature.relaxedSimd) { x = x + noB; }\n  if ($wts.define.TRACE) { x = x + noC; }\n  return x;\n}';
  const told = (threads, source) => {
    const f = resolve(OUT, `unbuilt_order${E}`);
    writeFileSync(f, source);
    return spawnSync(BIN, [f, '--define', 'TRACE=false', '-o', resolve(OUT, 'unbuilt_order.wat')], { encoding: 'utf8', env: { ...process.env, WTSC_THREADS: threads } }).stderr;
  };
  for (const source of [several, several.replace('x.nope', '0'), several.replace('x.nope', '0').replace(' + noC', '')]) {
    const one = told('1', source);
    for (const threads of ['2', '8']) assert.equal(told(threads, source), one, `${threads} threads`);
  }
  assert.match(told('4', several), /x\.nope: no field of that name\n.*noC .*\(with --define TRACE=true.*\n.*noB .*\(with --features=\+relaxedSimd.*\n.*noA .*\(with --features=\+threads/);
  taken('unbuilt_yes', [
    'function g<T>(a: T, b: T): bool { return a === b; }\nclass Box<T> { v: T; constructor(v: T) { this.v = v; } get(): T { return this.v; } }\nexport function f(): i32 { return 1; }',
    'export function f(): i32 { if ($wts.feature.threads) { return 2; } return 1; }',
  ]);
});

lang('members of two enums are not compared: E.A, a variable or a field of E, a result of E, a case', () => {
  const two = 'enum E { A, C }\nenum F { B }\n';
  each('enums_no', [
    `${two}export function f(): bool { return E.A === F.B; }`,
    `${two}export function f(e: E): bool { return e !== F.B; }`,
    `${two}export function f(e: E): i32 { switch (e) { case F.B: return 1; default: return 0; } }`,
    `${two}class N { kind: E = E.A; }\nexport function f(n: N): bool { return n.kind == F.B; }`,
    `${two}function g(): F { return F.B; }\nexport function f(e: E): bool { const k = g(); return e === k; }`,
    `${two}export function f(e: E, x: F): bool { return (e as E) === x; }`,
  ], /of the enum E and .* of F: members of two enums are never the same/);
  taken('enums_yes', [
    `${two}export function f(e: E): bool { return e === E.C || e === 1 || e != E.A; }`,
    `${two}export function f(e: E): i32 { switch (e) { case E.A: return 1; case E.C: return 2; } return 0; }`,
    `${two}class N { kind: E = E.A; }\nexport function f(n: N, k: i32): bool { return n.kind === k; }`,
  ]);
  assert.throws(() => buildFiles('enums_files', { [`m${E}`]: "import { E as K } from './kinds';\nimport { F } from './kinds';\nexport function f(k: K): bool { return k === F.B; }", [`kinds${E}`]: 'export enum E { A }\nexport enum F { B }' }), /k is of the enum E and F\.B of F/);
});

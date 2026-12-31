// What wtsc refuses alone, with no TypeScript beside it (compiler/src/sound.rs): a function that ends without its return, a variable
// read before it has a value, null where the type does not say `| null`, arrays of two types compared.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, OUT, build, buildFiles, lang, watOf, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
const alone = (name, source) => {
  const f = resolve(OUT, `${name}${E}`);
  writeFileSync(f, source);
  const r = spawnSync(BIN, [f, '-o', resolve(OUT, `${name}.alone.wat`)], { encoding: 'utf8' });
  return r.status === 0 ? '' : r.stderr;
};
const each = (name, cases, re) => { for (const [n, source] of cases.entries()) assert.match(alone(`${name}_${n}`, source), re, source); };
const taken = (name, cases) => { for (const [n, source] of cases.entries()) assert.equal(alone(`${name}_${n}`, source), '', source); };

lang('a function that gives something gives it on every way to its end', () => {
  each('end_no', [
    'export function f(a: i32): i32 { }',
    'export function f(a: i32): i32 { if (a > 1) { return 1; } }',
    'export function f(a: i32): i32 { if (a > 1) { return 1; } else if (a > 0) { return 2; } }',
    'export function f(a: i32): i32 { while (a > 1) { return 1; } }',
    'export function f(a: i32): i32 { while (true) { if (a > 1) { break; } return 1; } }',
    'export function f(a: i32): i32 { switch (a) { case 1: return 1; } }',
    'export function f(a: i32): i32 { switch (a) { case 1: return 1; default: break; } }',
    'export function f(a: i32): i32 { try { return 1; } catch (e) { } }',
    'export function f(a: i32): i32 { out: { if (a > 1) { break out; } return 1; } }',
    'class C { get v(): i32 { } } export function f(): i32 { return new C().v; }',
    'class C { m(a: i32): f64 { if (a > 0) { return 1.0; } } } export function f(): f64 { return new C().m(1); }',
    'export function f(a: i32): i32 { const g = (x: i32): i32 => { if (x > 0) { return 1; } }; return g(a); }',
  ], /the function gives (i32|f64), and its end is reached without a return/);
  taken('end_yes', [
    'export function f(a: i32): i32 { if (a > 1) { return 1; } else { return 2; } }',
    'export function f(a: i32): i32 { while (true) { if (a > 1) { return 1; } a++; } }',
    'export function f(a: i32): i32 { for (;;) { a++; if (a > 9) { return a; } } }',
    'export function f(a: i32): i32 { do { a++; if (a > 9) { return a; } } while (true); }',
    'export function f(a: i32): i32 { while (true) { for (let i: i32 = 0; i < 3; i++) { if (i == a) { break; } } return 1; } }',
    'export function f(a: i32): i32 { switch (a) { case 1: return 1; case 2: default: return 3; } }',
    'export function f(a: i32): i32 { try { return 1; } catch (e) { return 2; } }',
    'export function f(a: i32): i32 { try { a++; } finally { return a; } }',
    'export function f(a: i32): i32 { if (a > 1) { return 1; } trap(3); }',
    'export function f(a: i32): i32 { if (a > 1) { return 1; } throw new E(); } class E {}',
    'function no(): never { trap(1); } export function f(a: i32): i32 { if (a > 1) { return 1; } no(); }',
    'const DEV = true; export function f(a: i32): i32 { if (DEV) { return 1; } }',
    'export function f(a: i32): void { if (a > 1) { return; } }',
  ]);
});

lang('a variable is read after it has a value on every way that comes there', () => {
  each('set_no', [
    'export function f(a: i32): i32 { let x: i32; return x; }',
    'export function f(a: i32): i32 { let x: i32; if (a > 1) { x = 1; } return x; }',
    'export function f(a: i32): i32 { let x: i32; while (a > 1) { x = 1; a--; } return x; }',
    'export function f(a: i32): i32 { let x: i32; for (let i: i32 = 0; i < a; i++) { if (i > 0) { a += x; } x = i; } return a; }',
    'export function f(a: i32): i32 { let x: i32; switch (a) { case 1: x = 1; break; case 2: x = 2; break; } return x; }',
    'export function f(a: i32): i32 { let x: i32; switch (a) { case 1: x = 1; break; default: break; } return x; }',
    'export function f(a: i32): i32 { let x: i32; x += 1; return x; }',
    'export function f(a: i32): i32 { let x: i32; x++; return x; }',
    'export function f(a: i32): i32 { let x: i32; try { x = g(a); } catch (e) { } return x; } function g(a: i32): i32 { return a; }',
    'export function f(a: i32): i32 { let x: i32; while (true) { if (a > 1) { break; } x = 1; break; } return x; }',
    'class P {} export function f(): P | null { let p: P | null; return p; }',
  ], /(x|p|the variable) is read before it has a value/);
  taken('set_yes', [
    'export function f(a: i32): i32 { let x: i32; x = a; return x; }',
    'export function f(a: i32): i32 { let x: i32; if (a > 1) { x = 1; } else { x = 2; } return x; }',
    'export function f(a: i32): i32 { let x: i32; if (a > 1) { x = 1; } else { return 0; } return x; }',
    'export function f(a: i32): i32 { let x: i32; if (a > 1) { return 0; } else { x = 2; } return x; }',
    'export function f(a: i32): i32 { let x: i32; switch (a) { case 1: x = 1; break; case 2: x = 2; break; default: x = 3; } return x; }',
    'export function f(a: i32): i32 { let x: i32; switch (a) { case 1: x = 1; break; default: return 0; } return x; }',
    'export function f(a: i32): i32 { let x: i32; while (true) { x = a; if (a > 1) { break; } a++; } return x; }',
    'export function f(a: i32): i32 { let x: i32; do { x = a; a++; } while (a < 3); return x; }',
    'export function f(a: i32): i32 { let x: i32; try { x = 1; } catch (e) { x = 2; } return x; }',
    'export function f(a: i32): i32 { let x: i32; try { x = 1; } catch (e) { return 0; } return x; }',
    'export function f(a: i32): i32 { let x: i32; out: { if (a > 1) { x = 1; break out; } x = 2; } return x; }',
    'export function f(a: i32): i32 { let x: i32; for (let i: i32 = 0; i < a; i++) { x = i; a += x; } return a; }',
  ]);
  const g = buildFiles('set_runs', { [`m${E}`]: 'export function f(a: i32): i32 { let x: i32; if (a > 1) { x = 10; } else { x = 20; } return x + a; }' });
  assert.deepEqual([g.f(1), g.f(2)], [21, 12]);
});

lang('null is given only where the type says `| null`', () => {
  each('null_no', [
    'class P {} function g(p: P): void {} export function f(): void { g(null); }',
    'function g(s: string): void {} export function f(): void { g(null); }',
    'function g(a: i32[]): void {} export function f(): void { g(null); }',
    'function g(a: i32, f: (x: i32) => i32): void {} export function f(): void { g(1, null); }',
    'class P { constructor(q: P) {} } export function f(): void { const p = new P(null); }',
    'class P { m(q: P): void {} } export function f(p: P): void { p.m(null); }',
    'class P {} export function f(): void { let p: P = null; }',
    'class P {} export function f(q: P): void { let p: P = q; p = null; }',
    'class P {} export function f(): P { return null; }',
    'class P { m(): string { return null; } }',
    'class P { next: P = null; }',
    'class P { next: P; constructor(q: P) { this.next = q; } } export function f(p: P): void { p.next = null; }',
    'class P {} function g(p: P = null): void {}',
  ], /null (given|returned) where /);
  taken('null_yes', [
    'class P {} function g(p: P | null): void {} export function f(): void { g(null); }',
    'function g(s: string | null, u: unknown): void {} export function f(): void { g(null, null); }',
    'class P {} export function f(): P | null { let p: P | null = null; p = null; return null; }',
    'class P { next: P | null = null; } export function f(p: P): void { p.next = null; }',
    'class Box<T> { v: T; constructor(v: T) { this.v = v; } } class P {} export function f(): void { const b = new Box<P | null>(null); }',
    'function g(a: i32 | null): void {} export function f(): void { g(null); }',
    'class P { n: i32 = 0; m: (P | null)[] = [null]; } export function f(a: P): void { a.m[--a.n] = null; }',
  ]);
});

lang('what may be null is not given where null is not taken, nor read through, before a test or `!`', () => {
  const P = 'class P { v: i32 = 0; next: P | null = null; m(): i32 { return 1; } } function g(p: P): void {} function make(): P | null { return null; } let top: P | null = null; function keep(p: P): void { top = p; } ';
  each('opt_no', [
    'export function f(): void { g(make()); }',
    'export function f(): void { const q = make(); keep(q); }',
    'export function f(): P { return make(); }',
    'export function f(p: P): void { p.next = make(); const q: P = p.next; }',
    'export function f(a: P[]): void { a[0] = make(); }',
    'export function f(): i32 { return make().v; }',
    'export function f(): i32 { return make().m(); }',
    'export function f(a: P[] | null): i32 { return a[0].v; }',
    'export function f(a: P[] | null): i32 { let n = 0; for (const p of a) n += p.v; return n; }',
    'export function f(h: (() => i32) | null): i32 { return h(); }',
    // a field is not narrowed by a test: something else may have written it since
    'export function f(p: P): i32 { if (p.next !== null) return p.next.v; return 0; }',
    // nor a variable after the loop that assigns null to it, nor one that a function inside assigns to
    'export function f(): i32 { let q: P | null = new P(); for (let i = 0; i < 2; i++) { g(q); q = make(); } return 0; }',
    'export function f(): i32 { let q: P | null = make(); if (q === null) return 0; while (q.v < 3) { q = q.next; } return 1; }',
    'export function f(): i32 { let q: P | null = new P(); const h = (): void => { q = null; }; h(); return q.v; }',
    'export function f(q: P | null): i32 { if (q !== null || q.v == 1) return 1; return 0; }',
  ].map((s) => P + s), /may be null|\|null (given|returned) where/);
  taken('opt_yes', [
    'export function f(): void { const q = make(); if (q !== null) g(q); }',
    'export function f(): i32 { const q = make(); if (q === null) return 0; return q.v + q.m(); }',
    'export function f(): i32 { let n = 0; for (let i = 0; i < 3; i++) { const q = make(); if (q == null) continue; n += q.v; } return n; }',
    'export function f(q: P | null): i32 { if (q === null) throw new P(); return q.v; }',
    'export function f(q: P | null): i32 { return q !== null && q.v == 1 ? q.v : 0; }',
    'export function f(q: P | null): i32 { if (q === null || q.v == 1) return 1; return q.v; }',
    'export function f(q: P | null): i32 { return q === null ? 0 : q.v; }',
    'export function f(q: P | null): i32 { let n = 0; for (let a = q; a !== null; a = a.next) n += a.v; return n; }',
    'export function f(q: P | null): i32 { let n = 0; while (q !== null) { n += q.v; q = q.next; } return n; }',
    'export function f(q: P | null): P { return q ?? new P(); }',
    'export function f(q: P | null): i32 { return q?.v ?? 0; }',
    'export function f(): i32 { return make()!.v; }',
    'export function f(): void { g(make()!); keep(make() as P); }',
    'export function f(): i32 { let q: P | null = null; q = new P(); return q.v; }',
    'export function f(p: P): i32 { const n = p.next; return n !== null ? n.v : 0; }',
    'export function f(q: P | null): i32 { if (q instanceof P) return q.v; return 0; }',
    'export function f(q: P | null): void { const r: P | null = q; top = q; }',
  ].map((s) => P + s));
  const f = resolve(OUT, `opt_wat${E}`), wat = resolve(OUT, 'opt_wat.wat');
  writeFileSync(f, P + 'export function f(): void { g(make()!); } export function h(q: P | null): i32 { if (q === null) return 0; return q.v; }');
  assert.equal(spawnSync(BIN, [f, '-o', wat], { encoding: 'utf8' }).stderr, '');
  // `!` is the one place that traps where it is null; a field read through a variable that a test told of has no check
  // (struct.get tests itself). Elsewhere a variable that a test told of is read with one: Wasm does not follow the test.
  assert.equal(readFileSync(wat, 'utf8').split('ref.as_non_null').length - 1, 1);
});

lang('`wtsc nulls` says where `!` is needed, and writes it', () => {
  const f = resolve(OUT, `fix_nulls${E}`);
  writeFileSync(f, 'class P { v: i32 = 0; next: P | null = null; }\nfunction g(p: P): void {}\nexport function f(p: P): i32 { if (p.next !== null) { g(p.next); return p.next.v; } return 0; }\n');
  const dry = spawnSync(BIN, ['nulls', f], { encoding: 'utf8' });
  assert.equal(dry.stdout.split('\n').filter(Boolean).length, 2, dry.stdout + dry.stderr);
  assert.equal(spawnSync(BIN, ['nulls', '--write', f], { encoding: 'utf8' }).status, 0);
  assert.match(readFileSync(f, 'utf8'), /g\(p\.next!\); return p\.next!\.v;/);
  assert.equal(spawnSync(BIN, ['nulls', f], { encoding: 'utf8' }).stdout.trim(), '');
  assert.equal(spawnSync(BIN, [f, '-o', resolve(OUT, 'fix_nulls.wat')], { encoding: 'utf8' }).stderr, '');
});

lang('never null in Wasm too: (ref $T) for T, (ref null $T) for T | null; a struct is made with its fields; an empty place traps', () => {
  const g = build('strict', `
class P { v: i32; constructor(v: i32) { this.v = v; } }
// the constructor sets them before the object is there: one struct.new with the values
@open class Pair { a: P; b: P | null = null; c: P; constructor(a: P, n: i32) { const made = new P(n); this.a = a; this.c = made; this.a.v += 1; } }
// a method is called first: the field starts empty, and is tested where it is read
class Late { a: P; constructor(a: P) { this.touch(); this.a = a; } touch(): void {} }
class Under extends Pair { d: P; constructor(a: P) { super(a, 5); this.d = a; } }
function pick(c: bool, p: P, q: P | null): P { return c || q === null ? p : q; }
export function fields(): i32 { const p = new Pair(new P(1), 30), l = new Late(new P(400)), u = new Under(new P(7000)); return p.a.v + p.c.v + l.a.v + u.d.v + u.c.v; }
// set in both arms: fine in the source, not seen by Wasm: this local is (ref null $P), read with a test
export function arms(c: bool): i32 { let p: P; if (c) { p = new P(1); } else { p = new P(2); } const q: P = new P(10); return pick(c, p, null).v + q.v; }
export function empty(): i32 { const a = new Array<P>(2); a[0] = new P(3); return a[0].v + a[1].v; }
export function opt(): i32 { const a = new Array<P | null>(2); a[0] = new P(3); return a[0]!.v + (a[1] === null ? 10 : 0); }
export function cleared(): i32 { const a: P[] = [new P(1), new P(2)]; array_clear(a, 1, 1); return a[0].v + a[1].v; }
export function numbers(): i32 { const a: i32[] = [5, 6, 7]; array_clear(a, 1, 1); return a[0] * 100 + a[1] * 10 + a[2]; }
export function pair(p: P): [P, P | null] { return [p, null]; }
export function both(): i32 { const [a, b] = pair(new P(8)); return a.v + (b === null ? 100 : 0); }
`, ['--enable-multivalue']);
  assert.equal(g.fields(), 2 + 30 + 400 + 7001 + 5);
  assert.deepEqual([g.arms(1), g.arms(0), g.opt(), g.numbers(), g.both()], [11, 12, 13, 507, 108]);
  assert.throws(() => g.empty(), WebAssembly.RuntimeError, 'a place that nothing was put into');
  assert.throws(() => g.cleared(), WebAssembly.RuntimeError);
  const wat = watOf('strict');
  assert.match(wat, /\(type \$Pair \(sub \(struct \(field \$a \(mut \(ref \$P\)\)\) \(field \$b \(mut \(ref null \$P\)\)\) \(field \$c \(mut \(ref \$P\)\)\)\)\)\)/);
  assert.match(wat, /\(type \$Late \(sub final \(struct \(field \$a \(mut \(ref null \$P\)\)\)\)\)\)/);
  // Pair's constructor has a part that runs when the object is there, and super(..) comes first: d cannot be set before it
  assert.match(wat, /\(type \$Under \(sub final \$Pair \(struct .*\(field \$d \(mut \(ref null \$P\)\)\)\)\)\)/);
  assert.match(wat, /\(func \$pick \(param \$c i32\) \(param \$p \(ref \$P\)\) \(param \$q \(ref null \$P\)\) \(result \(ref \$P\)\)/);
  assert.match(wat, /\(func \$pair \(export "pair"\) \(param \$p \(ref \$P\)\) \(result \(ref \$P\) \(ref null \$P\)\)/);
  const arms = /\(func \$arms [^]*?\n\(func /.exec(wat)[0];
  assert.match(arms, /\(local \$p \(ref null \$P\)\)/);
  assert.match(arms, /\(local \$q \(ref \$P\)\)/);
  assert.equal(arms.split('ref.as_non_null').length - 1, 1, 'the one read of p');
  // no Pair is made with a null where the type says never null (b is P | null); Under has one more, for d
  for (const made of wat.match(/\(struct\.new \$Pair [^\n]*/g)) assert.equal(made.split('(ref.null').length - 1, 1, made);
  for (const made of wat.match(/\(struct\.new \$Under [^\n]*/g)) assert.equal(made.split('(ref.null').length - 1, 2, made);
});

lang('what a variable was told is forgotten where it may be null again: the head of a for, a branch that may not run, a case, a try', () => {
  const g = build('told', `
class N { v: i32; next: N | null = null; constructor(v: i32) { this.v = v; } }
function none(): N | null { return null; }
function chain(): N { const a = new N(1), b = new N(2); a.next = b; return a; }
export function declared(): i32 { let s = 0; for (let a: N | null = chain(); a !== null; a = a.next) { s += a.v; } return s; }
export function set(): i32 { let s = 0; let a: N | null = null; for (a = chain(); a !== null; a = a.next) s += a.v; return s + (a === null ? 10 : 0); }
export function inner(): i32 { let s = 0; for (let i = 0; i < 2; i++) { for (let a: N | null = chain(); a !== null; ) { s += a.v; a = a.next; } } return s; }
export function named(): i32 { let s = 0; out: for (let a: N | null = chain(); a !== null; a = a!.next) { for (;;) { s += a.v; continue out; } } return s; }
export function whiles(): i32 { let s = 0; let a: N | null = chain(); while (a !== null) { s += a.v; a = a.next; } do { a = a === null ? chain() : a.next; s += 10; } while (a !== null); return s; }
export function and(c: bool): i32 { let a: N | null = none(); if (c && (a = chain()) !== null) return a!.v; return a === null ? 5 : 6; }
export function either(c: bool): i32 { let a: N | null = none(); const b: N | null = c ? (a = chain()) : null; return (a === null ? 5 : 6) + (b === null ? 10 : 20); }
export function bare(c: bool): i32 { let a: N | null = null; if (c) a = chain(); return a === null ? 5 : 6; }
export function cases(n: i32): i32 { let a: N | null = null; switch (n) { case 0: a = chain(); break; case 1: break; default: a = null; } return a === null ? 5 : 6; }
export function through(n: i32): i32 { let a: N | null = none(); switch (n) { case 0: a = chain(); case 1: return a === null ? 5 : 6; } return 7; }
export function tried(c: bool): i32 { let a: N | null = chain(); try { a = none(); if (c) throw new N(3); a = chain(); } catch (e) { return a === null ? 5 : 6; } return a === null ? 7 : 8; }
`);
  assert.deepEqual([g.declared(), g.set(), g.inner(), g.named(), g.whiles()], [3, 13, 6, 3, 33 + 0]);
  assert.deepEqual([g.and(1), g.and(0), g.either(1), g.either(0), g.bare(1), g.bare(0)], [1, 5, 26, 15, 6, 5]);
  assert.deepEqual([g.cases(0), g.cases(1), g.cases(2), g.through(0), g.through(1), g.through(2), g.tried(1), g.tried(0)], [6, 5, 5, 6, 5, 7, 5, 8]);
});

lang('a result that is never null where T | null is asked for: an override, a method of an interface, an arrow function, a type parameter', () => {
  const g = build('narrower', `
class P { v: i32 = 1; }
interface Gives { give(): P | null; }
@open class A extends VObject { @open m(p: P): P | null { return null; } }
class B extends A implements Gives { override m(p: P): P { return p; } give(): P { return new P(); } }
function run(f: Closure<(p: P) => P | null>, p: P): i32 { const r = f(p); return r === null ? 0 : r.v; }
function each<F extends (p: P) => P | null = (p: P) => P | null>(f: F): i32 { const r = f(new P()); return r === null ? 0 : r.v; }
function same(p: P | null): P { return new P(); }
export function f(): i32 {
  const b = new B(), a: A = b, i: Gives = b, k = 5;
  const r = a.m(new P()), s = i.give();
  return (r === null ? 0 : r.v) + b.m(new P()).v + b.give().v + (s === null ? 0 : s.v) + run((p: P): P => p.v > k ? new P() : p, new P()) + each<(p: P) => P | null>(same) + each<(p: P) => P | null>((p: P): P => p);
}
export function base(): i32 { const a = new A(); return a.m(new P()) === null ? 1 : 0; }`);
  assert.equal(g.f(), 7);
  assert.equal(g.base(), 1);
  // one function type for the place of the table: B.m gives (ref null $P) in Wasm
  assert.match(watOf('narrower'), /\(func \$B\.m \(type \$method\.\d+\.t\)[^\n]*\(result \(ref null \$P\)\)/);
  // a function VALUE is written alike
  assert.match(alone('narrower_value', 'class P {}\nfunction g(p: P): P { return p; }\nexport function f(): void { const h: (p: P) => P | null = g; }'), /given where .* is needed/);
});

lang('arrays of two types are never the same array: comparing them is refused', () => {
  assert.match(alone('arrays', 'export function f(): bool { const a = new Array<i32>(1), b = new Array<string>(1); return a === b; }'), /i32\[\] compared with string\[\]: they are never the same array/);
  assert.equal(alone('arrays_same', 'export function f(): bool { const a = new Array<i32>(1), b = new Array<i32>(1); return a === b; }'), '');
});

lang('null: after an if both ways are joined: what is given a value where it was null, is there', () => {
  const HEAD = 'class N { v: i32 = 7; readonly next: N | null = null; }\n';
  const g = build('null_join', `${HEAD}
export function a(n: i32, x: N | null = null): i32 { if (x === null) x = new N(); return x.v + n; }
export function b(k: i32): i32 { let x: N | null = null; if (k == 0) { x = new N(); } else { x = new N(); x.v = 9; } return x.v; }
export function c(k: i32): i32 { let x: N | null = null; if (k == 0) { return -1; } else if (k == 1) { x = new N(); } else { x = new N(); x.v = 1; } return x.v; }
export function d(n: i32): i32 { let x: N | null = null; let s = 0; for (let i = 0; i < n; i++) { if (x === null) x = new N(); s += x.v; if (i == 1) x = null; } return s; }
function made(x: N | null): N { if (x === null) { x = new N(); } return x; }
export function e(): i32 { return made(null).v; }`);
  assert.deepEqual([g.a(1, null), g.b(0), g.b(1), g.c(0), g.c(1), g.c(2), g.d(4), g.e()], [8, 7, 9, -1, 7, 1, 28, 7]);
  const no = (name, body, re = /x may be null/) => assert.match(alone(name, `${HEAD}function maybe(k: i32): N | null { return k == 0 ? null : new N(); }\n${body}`), re);
  no('nj1', 'export function f(x: N | null, k: i32): i32 { if (k == 0) x = new N(); return x.v; }');
  no('nj2', 'export function f(x: N | null, k: i32): i32 { if (x === null) x = maybe(k); return x.v; }');
  no('nj3', 'export function f(x: N | null, k: i32): i32 { if (x === null) { x = new N(); if (k == 0) x = null; } return x.v; }');
  no('nj4', 'export function f(x: N | null, k: i32): i32 { if (x !== null) { k++; } else { k--; } return x.v; }');
  no('nj5', 'export function f(x: N | null, k: i32): i32 { if (x === null) { while (k > 0) { x = new N(); k--; } } return x.v; }');
  no('nj6', 'export function f(x: N | null, k: i32): i32 { if (x === null) { at: { if (k == 0) break at; x = new N(); } } return x.v; }');
  no('nj7', 'export function f(x: N | null, k: i32): N { if (k == 0) x = new N(); return x; }', /N\|null given where N is needed: test it first/);
});

lang('@distinct: two files with a class of one name and one shape have one type, as two modules do; another name is another type', () => {
  const one = (extra = '') => `export @distinct class P { v: i32 = 1; }\n${extra}`;
  const g = buildFiles('distinct_twice', {
    [`m${SUBSET_EXT}`]: "import { P, Q } from './a';\nimport { P as Other } from './b';\nfunction is(x: unknown): i32 { return (x instanceof P ? 1 : 0) + (x instanceof Q ? 10 : 0); }\nexport function f(): i32 { return is(new P()) * 10000 + is(new Other()) * 100 + is(new Q()); }",
    [`a${SUBSET_EXT}`]: one('export @distinct class Q { v: i32 = 1; }'), [`b${SUBSET_EXT}`]: one(),
  });
  assert.equal(g.f(), 10110);
});

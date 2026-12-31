// What costs nothing: names for types, private, abstract, generic interfaces, types found from the arguments; and all errors of the
// functions told at once. docs/language.md, section 11.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { build, buildFiles, lang, refuses, watOf } from './helpers.mjs';

lang('type aliases: another name for a type, and the very same module', () => {
  const written = `
class P { x: i32; constructor(x: i32) { this.x = x; } }
class Bytes { n: u8 = 0; }
const ops: Table<(x: i32) => i32> = [twice];
let last: P | null = null;
function twice(x: i32): i32 { return x * 2; }
function both(a: i32): [i32, f64] { return [a, 0.5]; }
function each<F extends (x: i32) => i32>(n: i32, f: F): i32 { return f(n); }
export function f(n: i32): f64 { const rows: f64[][] = [[1.5], [2.5]]; const [a, b] = both(n); last = new P(a); return rows[1][0] + b + f64(last!.x); }
export function g(n: i32): i32 { const c: Closure<(x: i32) => i32> = (x) => x + n; return ops[0](n) + c(1) + each(n, (x) => x * 3); }
export function h(n: i32): i32 { const b: u8[] = new Array<u8>(2); b[0] = n; const o = new Bytes(); o.n = b[0]; return o.n; }
`;
  const named = `
type Op = (x: i32) => i32;
type Row<T> = T[];
type Maybe<T> = T | null;
type Byte = u8;
type Pair = [i32, f64];
type Ops = Table<Op>;
type Id = i32;
class P { x: Id; constructor(x: Id) { this.x = x; } }
class Bytes { n: Byte = 0; }
const ops: Ops = [twice];
let last: Maybe<P> = null;
function twice(x: Id): Id { return x * 2; }
function both(a: i32): Pair { return [a, 0.5]; }
function each<F extends Op>(n: i32, f: F): i32 { return f(n); }
export function f(n: i32): f64 { const rows: Row<Row<f64>> = [[1.5], [2.5]]; const [a, b] = both(n); last = new P(a); return rows[1][0] + b + f64(last!.x); }
export function g(n: i32): i32 { const c: Closure<Op> = (x) => x + n; return ops[0](n) + c(1) + each(n, (x) => x * 3); }
export function h(n: i32): i32 { const b: Byte[] = new Array<Byte>(2); b[0] = n; const o = new Bytes(); o.n = b[0]; return o.n; }
`;
  const strip = (name) => watOf(name).split('\n').slice(1).join('\n');
  const a = build('al_written', written, ['--enable-multivalue']), b = build('al_named', named, ['--enable-multivalue']);
  for (const g of [a, b]) assert.deepEqual([g.f(4), g.g(5), g.h(300)], [7, 31, 44]);
  assert.equal(strip('al_named'), strip('al_written'));
});

lang('type aliases cross files, and are refused where they have no end', () => {
  const g = buildFiles('al_files', {
    'main.wts': `import { Op, List2 } from './names';\nimport { P } from './p';\nfunction run(f: Op, x: i32): i32 { return f(x); }\nfunction neg(x: i32): i32 { return -x; }\nexport function f(x: i32): i32 { const l: List2<P> = [new P()]; return run(neg, x) + l[0].x; }`,
    'names.wts': `export type Op = (x: i32) => i32;\nexport type List2<T> = T[];`,
    'p.wts': `export class P { x: i32 = 10; }`,
  });
  assert.equal(g.f(3), 7);
  refuses('al_self', 'type A = A[];\nexport function f(a: A): i32 { return 1; }', /names itself|circularly references itself/);
  refuses('al_union', 'type A = i32 | string;\nexport function f(a: A): i32 { return 1; }', /is not in the subset/);
  refuses('al_null', 'class P { x: i32 = 0; }\ntype A = P;\nexport function f(): A { const a: A = null; return a; }', /null given where P|not assignable/);
});

lang('private and protected: nothing is made of them', () => {
  const g = build('priv', `
@open class A { private n: i32 = 3; protected m: i32 = 4; private step(): i32 { return this.n; } public both(): i32 { return this.step() + this.m; } }
class B extends A { private static k: i32 = 5; more(): i32 { return this.m + B.k; } }
export function f(): i32 { return new B().both() * 10 + new B().more(); }`);
  assert.equal(g.f(), 79);
  assert.match(watOf('priv'), /\(type \$A \(sub \(struct \(field \$n \(mut i32\)\) \(field \$m \(mut i32\)\)\)\)\)/);
});

const SHAPES = `
interface Named { name(): i32; }
abstract class Shape extends VObject implements Named {
  readonly id: i32;
  private seen: i32 = 0;
  constructor(id: i32) { super(); this.id = id; this.seen = 1; }
  abstract area(): f64;
  abstract get sides(): i32;
  name(): i32 { return this.id * 100 + this.sides + this.seen; }
  twice(): f64 { return this.area() * 2.0; }
}
class Square extends Shape { w: f64; constructor(w: f64) { super(4); this.w = w; } override area(): f64 { return this.w * this.w; } override get sides(): i32 { return 4; } }
abstract class Round extends Shape { override get sides(): i32 { return 0; } }
class Circle extends Round { r: f64 = 2.0; constructor() { super(9); } override area(): f64 { return 3.0 * this.r * this.r; } }
export function f(n: i32): f64 { const s: Shape = n === 0 ? new Square(3.0) : new Circle(); return s.twice(); }
export function g(n: i32): i32 { const s: Named = n === 0 ? new Square(3.0) : new Circle(); return s.name(); }
`;
lang('abstract classes: a place of the table that those below fill; no object, no table and no function of their own', () => {
  for (const [name, passes] of [['abs', []], ['abs_o', ['-O2']]]) {
    const g = build(name, SHAPES, passes);
    assert.deepEqual([g.f(0), g.f(1), g.g(0), g.g(1)], [18, 24, 405, 901]);
  }
  const wat = watOf('abs');
  assert.doesNotMatch(wat, /\(func \$Shape\.(new|area)|\(global \$(Shape|Round)\.vtable/);
  assert.match(wat, /\(type \$Shape \(sub \$VObject /);
  assert.match(wat, /\(call_ref \$method\.\d+\.t [^\n]*\(struct\.get \$Shape\.vt \$area /);
  const a = 'abstract class A extends VObject { abstract m(): i32; }\n';
  refuses('abs_new', `${a}export function f(): i32 { return new A().m(); }`, /A is abstract|Cannot create an instance of an abstract class/);
  refuses('abs_not', `${a}class B extends A { }\nexport function f(): i32 { return new B().m(); }`, /B has no method m, which the abstract class A asks for|does not implement inherited abstract member/);
  refuses('abs_plain', 'abstract class A { abstract m(): i32; }\nexport function f(): i32 { return 1; }', /A\.m is abstract/);
  refuses('abs_super', `${a}class B extends A { override m(): i32 { return super.m(); } }\nexport function f(): i32 { return new B().m(); }`, /super\.m is abstract|cannot be accessed via super/);
});

lang('interfaces with type parameters: a copy for each list of types', () => {
  const g = build('gi', `
interface Source<T> { next(): T; more(): bool; }
interface Peek<T> extends Source<T> { peek(): T; }
class Ints extends VObject implements Peek<i32> { n: i32 = 0; next(): i32 { this.n += 1; return this.n; } more(): bool { return this.n < 4; } peek(): i32 { return this.n; } }
class Halves<T> extends VObject implements Source<f64> { of: T; left: i32 = 2; constructor(of: T) { super(); this.of = of; } next(): f64 { this.left -= 1; return 0.5; } more(): bool { return this.left > 0; } }
function count<T>(s: Source<T>): i32 { let n = 0; while (s.more()) { s.next(); n += 1; } return n; }
function sum(s: Source<f64>): f64 { let r = 0.0; while (s.more()) r += s.next(); return r; }
export function a(): i32 { const p: Peek<i32> = new Ints(); return count<i32>(p) * 10 + p.peek(); }
export function b(): f64 { return sum(new Halves<string>('x')); }
export function c(): i32 { return count(new Ints()) + count(new Halves<i32>(1)); }
`);
  assert.deepEqual([g.a(), g.b(), g.c()], [44, 1, 6]);
  assert.match(watOf('gi'), /\$Source<i32>\.next/);
  assert.match(watOf('gi'), /\$Source<f64>\.next/);
  refuses('gi_other', 'interface S<T> { next(): T; }\nclass A extends VObject implements S<i32> { next(): i32 { return 1; } }\nfunction f(s: S<string>): void { }\nexport function g(): void { f(new A()); }', /given where S<string>|not assignable/);
});

lang('type arguments are found from what is given: the copy that would be written out', () => {
  const g = build('inf', `
@open class Box<T> { v: T; constructor(v: T) { this.v = v; } }
class Named extends Box<f64> { n: i32 = 1; }
function pick<T>(first: bool, a: T, b: T): T { return first ? a : b; }
function first<T>(list: T[]): T { return list[0]; }
function unbox<T>(b: Box<T>): T { return b.v; }
function or<T>(v: T | null, other: T): T { return v === null ? other : v; }
function map<T, U, F extends (x: T) => U>(list: T[], into: U[], f: F): U[] { for (let i = 0; i < list.length; i++) into[i] = f(list[i]); return into; }
function apply<T, U>(x: T, f: Closure<(x: T) => U>): U { return f(x); }
function call<T, U>(f: (x: T) => U, x: T): U { return f(x); }
function half(x: i32): f64 { return f64(x) / 2.0; }
function inner<T>(a: T, b: T): T { return pick(false, a, pick(true, b, a)); }
let made: i32 = 0;
function make(): f64 { made += 1; return 7.0; }
export function a(x: f64): f64 { return pick(true, x, 1.0) + pick(false, 2, x); }
export function b(): i32 { return pick(false, 1, 2) + first([5, 6]); }
export function c(): f64 { return unbox(new Named(1.5)) + unbox(new Box<f64>(2.0)); }
export function d(p: bool): i32 { const s: string | null = p ? 'abc' : null; return or(s, 'z').length; }
export function e(): f64 { const r = map([1, 2, 3], new Array<f64>(3), (x) => f64(x) * 1.5); return r[2]; }
export function f(k: i32): f64 { return apply(k, (x) => f64(x) + 0.25) + call(half, k); }
export function g(): f64 { return inner(1.5, 2.5) + f64(inner(3, 4)); }
export function h(): f64 { const r = pick(true, pick(true, make(), 1.0), pick(false, 2.0, make())); return r * 10.0 + f64(made); }
export function i(): i32 { const l: Box<i32> = new Box(4); const m = new Box(5); return l.v + m.v; }
`);
  assert.equal(g.a(4), 8);
  assert.equal(g.b(), 7);
  assert.equal(g.c(), 3.5);
  assert.deepEqual([g.d(1), g.d(0)], [3, 1]);
  assert.equal(g.e(), 4.5);
  assert.equal(g.f(4), 6.25);
  assert.equal(g.g(), 6.5);
  assert.equal(g.h(), 72, 'what is given is evaluated once');
  assert.equal(g.i(), 9);
  const wat = watOf('inf');
  assert.match(wat, /\(call \$pick<f64> \(i32\.const 1\) \(local\.get \$x\) \(f64\.const 1[^)]*\)\)/);
  assert.equal(wat.match(/\(func \$pick<f64> /g).length, 1);
  refuses('inf_none', 'function f<T>(): i32 { return 1; }\nexport function g(): i32 { return f(); }', /T is not found from what is given/);
  refuses('inf_two', 'function f<T>(a: T, b: T): T { return a; }\nexport function g(x: i32, y: f64): i32 { return f(x, y); }', /f64 given where i32 is needed/);
  assert.equal(build('inf_class', 'class Box<T> { v: T; constructor(v: T) { this.v = v; } }\nfunction f<T>(a: T): T { return new Box<T>(a).v; }\nexport function g(): i32 { return f(1); }').g(), 1, 'a copy of a class that no source writes');
});

lang('errors: those of every function are told at once, one a line', () => {
  assert.throws(() => build('many', `
class A { m(): i32 { return 1.5; } n(): i32 { return 2.5; } }
export function f(): i32 { return 'a'; }
export function g(): i32 { return 1; }
export function h(x: f64): i32 { return x; }
`.replace("'a'", '0.5')), (e) => {
    const lines = e.message.trim().split('\n');
    assert.ok(lines.length === 4 && [2, 2, 3, 5].every((n, i) => lines[i].includes(`.wts:${n}:`)), e.message);
    return true;
  });
});

lang('what is left out says what to write in its place', () => {
  refuses('alt_text', 'type Side = "l" | "r";\nexport function f(s: Side): i32 { return 1; }', /An enum is: enum Side \{ Left, Right \}/);
  refuses('alt_union', 'export function f(s: i32 | string): i32 { return 1; }', /of the unions there is T \| null/);
  refuses('alt_float', 'export function f(x: f64): string { return `v ${x}`; }', /Write a function for it, or import one of the host: `\$\{text\(x\)\}`/);
  refuses('alt_spread', 'export function f(a: i32[]): i32 { const b: i32[] = [...a, 1]; return b[0]; }', /array_copy into it/);
  refuses('alt_rest', 'export function f(...a: i32[]): i32 { return a[0]; }', /Take the array: a: i32\[\]/);
  refuses('alt_given', 'function g(a: i32, b: i32): i32 { return a + b; }\nexport function f(a: i32[]): i32 { return g(...a); }', /f\(\.\.\.a\) is not in the subset|A spread argument must/);
});

lang('the example of the README', () => {
  const text = readFileSync(resolve(import.meta.dirname, '../README.md'), 'utf8').replaceAll('\r\n', '\n').match(/```ts\n([^]*?)```/)[1];
  assert.equal(build('readme', text).run(3), 13);
});

// GC modules: the forms of TypeScript that the first engine code had to write around. What JavaScript itself runs is the measure.
import assert from 'node:assert/strict';
import { CHECKED, CLOSED, asJs, build, refuses, lang, watOf } from './helpers.mjs';

/** Runs [calls] on the Wasm as it is written, on the optimised one and on the source as JavaScript. */
function same(name, source, calls) {
  const run = (g) => calls.map(([f, ...args]) => Number(g[f](...args)));
  const js = run(asJs(source));
  assert.deepEqual(run(build(name, source)), js, 'as written');
  assert.deepEqual(run(build(`${name}.closed`, source, CLOSED)), js, 'after the closed-world round');
}

lang('an assignment is an expression: its value, and what finds its place runs once', () => {
  same('assign', `
    @open class P extends VObject { x: i32 = 0; next: P | null = null; }
    let calls: i32 = 0;
    const g: P | null = null;
    function one(p: P): P { calls++; return p; }
    export function chain(n: i32): i32 { let a = 0, b = 0; const p = new P(); a = b = p.x = n; return a * 100 + b * 10 + p.x; }
    export function post(n: i32): i32 { let i = n; const a = i++, b = ++i, c = i--, d = --i; return a * 1000 + b * 100 + c * 10 + d + i; }
    export function array(): i32 {
      const a = new Array<i32>(4); let o = 0, i = 0;
      a[o++] = 7; a[o++] = 8; a[o++] = a[i++]; a[o++] = a[i++] + (a[i] += 5);
      return a[0] * 1000000 + a[1] * 10000 + a[2] * 100 + a[3] + o + i;
    }
    export function once(): i32 { calls = 0; const p = new P(); one(p).x += 5; one(p).x++; const v = (one(p).x *= 3) + one(p).x--; return v * 1000 + p.x * 10 + calls; }
    export function order(): i32 { let i = 1; const v = i + (i = 5) * i + i++; return v * 10 + i; }
    export function element(): i32 { const a = new Array<i32>(3); a[0] = 0; a[1] = 0; a[2] = 0; let i = 0; a[i++] += 3; a[i++] -= 2; a[i] ^= i; return a[0] * 100 + a[1] * 10 + a[2] + i; }
    export function loop(n: i32): i32 { let s = 0, k = n; while (k-- > 0) s += k; return s; }
    export function closure(): i32 { let n = 1; const f = (): i32 => n++ + (n += 10); return f() * 100 + n; }
    export function narrow(v: i32): i32 { const a = new Array<i32>(1); const w = a[0] = v; return w + a[0]; }
    export function list(): i32 { let head: P | null = null; const first = new P(); let last: P = head = first; for (let i = 1; i < 4; i++) { const p = new P(); p.x = i; last = last.next = p; } let s = 0; while (head !== null) { s = s * 10 + head.x; head = head.next; } return s; }`,
  [['chain', 4], ['post', 5], ['array'], ['once'], ['order'], ['element'], ['loop', 5], ['closure'], ['narrow', 9], ['list']]);
  const g = build('packed', 'export function f(v: i32): i32 { const b = new Array<u8>(1); const w = b[0] = v; return w * 1000 + b[0]; }');
  assert.equal(g.f(300), 300 * 1000 + 44, 'the value is what was given, not what a byte keeps');
  // the object is read before the arguments change the variable that holds it
  same('object', `
    @open class A extends VObject { v: i32 = 1; @open get(n: i32): i32 { return this.v * n; } }
    @open class B extends A { override get(n: i32): i32 { return -this.v * n; } }
    function id(a: A): i32 { return a.v; }
    export function f(): i32 { let a = new A(); const b: A = new B(); b.v = 3; return a.get(id(a = b)) * 100 + a.get(1); }`, [['f']]);
  refuses('a1', 'export function f(x: f64): f64 { return x++; }', /\+\+ and -- are for i32 and i64/);
  refuses('a2', 'export function f(a: i32): i32 { return a ||= 1; }', CHECKED ? /./ : /\|\|= is not in the subset/);
  refuses('a3', 'export function f(a: i32): i32 { return (a = 1, a); }', /stands in the head of a for only/);
  refuses('a4', 'export function f(): i32 { const a = 1; return a++; }', CHECKED ? /./ : /a is a const/);
});

lang('for with several steps, do, and names of loops', () => {
  same('loops', `
    export function two(n: i32): i32 { let s = 0; for (let i = 0, o = n; i < o; i++, o -= 2) s = s * 10 + o - i; return s; }
    export function init(n: i32): i32 { let i: i32, j: i32; for (i = 1, j = n; j > 0; i *= 2, j--); return i; }
    export function once(n: i32): i32 { let k = 0; do { k++; if (k == 3) continue; if (k > 6) break; } while (k < n); return k; }
    export function outer(n: i32): i32 {
      let s = 0;
      rows: for (let y = 0; y < n; y++) {
        for (let x = 0; x < n; x++) { if (x == 3) continue rows; if (y == 4) break rows; switch (x) { case 1: continue rows; case 9: break rows; } s += y * 10 + x; }
        s += 100000;
      }
      return s;
    }
    export function block(n: i32): i32 { let s = 0; for (let i = 0; i < n; i++) { check: { if (i == 2) break check; if (i == 3) continue; if (i == 5) break; s += 1; } s += 100; } return s; }
    export function which(n: i32): i32 { let s = 0; pick: switch (n) { case 1: for (;;) { s++; if (s > 3) break pick; } default: s = 50; } return s; }`,
  [['two', 9], ['init', 5], ['once', 0], ['once', 5], ['once', 50], ['outer', 7], ['block', 9], ['which', 1], ['which', 2]]);
  refuses('n1', 'export function f(): void { for (;;) { break far; } }', CHECKED ? /./ : /no loop around this has the name far/);
  refuses('n2', 'export function f(): void { a: { continue a; } }', CHECKED ? /./ : /no loop around this has the name a/);
});

lang('static: a field is a global, a readonly number is the number, a method is a function', () => {
  const source = `
    class Pool {
      static readonly SIZE = 1 << 4; static readonly SIZE_F = 16.0; static readonly half: f64 = Pool.SIZE_F / 2.0;
      static made: i32 = 0; static last: Pool | null = null;
      v: i32 = Pool.SIZE;
      made(): i32 { return 7; }
      static make(v: i32, twice: bool = false): Pool { const p = new Pool(); p.v = twice ? v * 2 : v; Pool.made++; Pool.last = p; return p; }
      static made2(): i32 { return Pool.made * 2; }
    }
    export function f(): i32 { Pool.made = 0; Pool.make(5); const p = Pool.make(6, true); return p.v * 10000 + Pool.made2() * 100 + p.made() + (Pool.last === p ? 1000000 : 0); }
    export function size(): i32 { return Pool.SIZE + new Pool().v; }`;
  const g = build('static', source + '\nexport function half(): f64 { return Pool.half; }');
  assert.deepEqual([g.f(), g.size(), g.half()], [1120407, 32, 8]);
  const wat = watOf('static');
  assert.match(wat, /\(global \$Pool::made \(mut i32\) \(i32\.const 0\)\)/);
  assert.ok(!/SIZE/.test(wat), 'a constant is no global');
  assert.match(wat, /\(call \$Pool::make \(i32\.const 5\) \(i32\.const 0\)\)/);
  assert.match(build('static.closed', source, CLOSED).f.toString(), /native/);
  refuses('t1', 'class L<T> { static n: i32 = 0; }', /has no static members/);
  refuses('t2', '@open class A extends VObject { static readonly n: i32 = 1; }\nexport function f(): void { A.n = 2; }', CHECKED ? /./ : /A\.n is readonly/);
  refuses('t3', '@open class A extends VObject { static n: i32 = 1; }\nexport function f(): i32 { return A.m; }', CHECKED ? /./ : /A\.m: no static field/);
  refuses('t4', '@open class A extends VObject { static f(): i32 { return this.g(); } static g(): i32 { return 1; } }', /no this here/);
  refuses('t5', '@open class A extends VObject { static get x(): i32 { return 1; } }', /static getter/);
});

lang('getters and setters are methods: by name, or through the table where one is overridden', () => {
  same('accessor', `
    let reads: i32 = 0;
    @open class A extends VObject {
      _v: i32 = 1; changes: i32 = 0;
      get v(): i32 { reads++; return this._v; } set v(n: i32) { this._v = n; this.changes++; }
      @open get twice(): i32 { return this.v * 2; }
    }
    @open class B extends A { override get twice(): i32 { return super.twice + 1000; } }
    export function f(n: i32): i32 { const a = new A(); a.v = n; a.v += 5; a.v++; const w = a.v = a.v * 2; return w * 1000 + a.changes * 10 + a.twice; }
    export function g(b: i32): i32 { reads = 0; const a: A = b == 1 ? new B() : new A(); a.v--; return a.twice * 10 + reads; }`,
  [['f', 3], ['g', 0], ['g', 1]]);
  const wat = watOf('accessor');
  assert.match(wat, /\(call \$A\.set:v /);
  assert.equal(wat.match(/call_ref/g).length, 2, 'only what is overridden: twice');
  refuses('g1', '@open class A extends VObject { get x(): i32 { return 1; } }\nexport function f(a: A): void { a.x = 2; }', CHECKED ? /./ : /x has a getter only/);
  refuses('g2', '@open class A extends VObject { set x(v: i32) {} }\nexport function f(a: A): void { a.x += 2; }', CHECKED ? /./ : /has a setter only/);
  refuses('g3', '@open class A extends VObject { get x(): i32 { return 1; } set x(v: i32) {} }\n@open class B extends A { override get x(): i32 { return 2; } }', /B\.x hides the setter of its base/);
  refuses('g4', '@open class A extends VObject { x: i32 = 0; }\n@open class B extends A { get x(): i32 { return 2; } }', CHECKED ? /./ : /x is a field and a getter/);
});

lang('instanceof is ref.test; where it holds the variable has the class, cast once', () => {
  same('narrow', `
    @open class A extends VObject { v: i32 = 1; } @open class B extends A { w: i32 = 20; } class C extends B { x: i32 = 300; } class D extends A { y: i32 = 4000; }
    function make(k: i32): A | null { return k == 0 ? null : k == 1 ? new A() : k == 2 ? new B() : k == 3 ? new C() : new D(); }
    export function plain(k: i32): i32 { const a = make(k); if (a instanceof C) return a.x; else if (a instanceof B) return a.w; return a instanceof D ? a.y : 5; }
    export function guard(k: i32): i32 { const a = make(k); if (!(a instanceof B)) return -1; return a.w + a.v; }
    export function and(k: i32): i32 { const a = make(k); if (a instanceof B && a.w == 20 && !(a instanceof C)) return a.w; if (!(a instanceof D) || a.y == 0) return 0; return a.y; }
    export function loop(k: i32): i32 { let n = 0; for (let i = 0; i < 5; i++) { const a = make(i); if (!(a instanceof B)) continue; n += a.w; } return n + k; }
    export function known(k: i32): i32 { const c = k == 1 ? new C() : null; return c instanceof A ? c.x : 0; }`,
  [0, 1, 2, 3, 4].flatMap((k) => ['plain', 'guard', 'and', 'loop', 'known'].map((f) => [f, k])));
  const g = build('itest', `
    interface Shape { area(): i32 } class Q extends VObject implements Shape { s: i32 = 3; area(): i32 { return 9; } } class R extends VObject implements Shape { area(): i32 { return 1; } }
    export function f(k: i32): i32 { const s: Shape = k == 0 ? new Q() : new R(); return s instanceof Q ? s.s : s.area(); }`);
  assert.deepEqual([g.f(0), g.f(1)], [3, 1]);
  // a variable that is assigned to may be another object by then: its type stays
  if (!CHECKED) refuses('o1', '@open class A extends VObject {} @open class B extends A { w: i32 = 1; }\nexport function f(a: A): i32 { if (a instanceof B) { a = new A(); return a.w; } return 0; }', /a\.w: no field/);
  refuses('o2', '@open class A extends VObject { p: i32 = 0; } @open class B { q: i32 = 0; }\nexport function f(a: A): bool { return a instanceof B; }', /A is never a B/);
  refuses('o3', 'class L<T> { v: T | null = null; }\n@open class A {}\nexport function f(a: A): bool { return a instanceof L; }', /which copy of it is not said/);
});

lang('unknown: an object whose class is not said, as Dart holds ours; `as` and instanceof tell', () => {
  const g = build('unknown', `
    @open class A extends VObject { n: i32; constructor(n: i32) { super(); this.n = n; } } @open class B {}
    export function make(n: i32): unknown { return new A(n); }
    export function other(): unknown { return new B(); }
    export function n(a: unknown): i32 { return (a as A).n; }
    export function is(a: unknown): bool { return a instanceof A; }
    export function none(a: unknown): bool { return a === null; }`);
  assert.match(watOf('unknown'), /\(func \$n [^\n]*\(param \$a anyref\) \(result i32\)/); // what dart2wasm writes for a WasmStructRef
  assert.deepEqual([g.n(g.make(5)), g.is(g.make(1)), g.is(g.other()), g.is(null), g.none(null)], [5, 1, 0, 0, 1]);
  assert.throws(() => g.n(g.other()), WebAssembly.RuntimeError);
  refuses('u1', '@open class A extends VObject { n: i32 = 0; }\nexport function f(a: unknown): i32 { return a.n; }', /./);
});

lang('a parameter with a value: the call fills it in', () => {
  same('defaults', `
    const FAR = 9;
    @open class P extends VObject { x: i32; constructor(x: i32 = 7, on: bool = true) { super(); this.x = on ? x : -x; } @open at(k: i32 = FAR * 2, p: P | null = null): i32 { return p === null ? this.x * k : p.x; } }
    class Q extends P { constructor() { super(2); } override at(k: i32 = 18, p: P | null = null): i32 { return super.at(k) + 1; } }
    function sum(a: i32, b: i32 = 10, c: f64 = 0.5): f64 { return f64(a + b) + c; }
    export function f(): f64 { return sum(1) + sum(1, 2) * 100.0 + sum(1, 2, 3.0) * 10000.0; }
    export function g(): i32 { const p = new P(), q: P = new Q(); return p.at() + p.at(1) * 1000 + q.at() * 100000 + new P(3, false).at(2, q); }`, [['f'], ['g']]);
  refuses('d1', 'function f(a: i32, b: i32 = a): void {}', /a constant is made of/);
  refuses('d2', 'function f(a: i32 = 1.5): void {}', CHECKED ? /./ : /1\.5 is no i32|./);
  refuses('d3', 'function f(a: i32, b: i32 = 1): void {}\nexport function g(): void { f(); }', CHECKED ? /./ : /1 to 2 arguments are needed/);
  refuses('d4', '@open class A extends VObject { @open m(a: i32 = 1): void {} }\n@open class B extends A { override m(a: i32 = 2): void {} }', /an override has the same/);
  refuses('d5', 'function f(a?: i32): void {}', /says what it is then/);
});

lang('a class with [i: i32]: T is indexed: at(i) and set(i, v)', () => {
  const g = build('index', `
    class Grid<T> { readonly a: T[]; constructor(n: i32) { this.a = new Array<T>(n); } [i: i32]: T; at(i: i32): T { return this.a[i * 2]; } set(i: i32, v: T): void { this.a[i * 2] = v; } }
    class Fixed { readonly [i: i32]: i32; at(i: i32): i32 { return i * i; } }
    export function f(): f64 { const g = new Grid<f64>(8); let i = 0; g[i++] = 1.5; g[i] = 2.0; g[i] += 0.25; const v = g[i] *= 2.0; return v * 100.0 + g[0] + f64(i); }
    export function sq(): i32 { return new Fixed()[7]; }`);
  assert.deepEqual([g.f(), g.sq()], [452.5, 49]);
  refuses('x1', '@open class A extends VObject { [i: i32]: i32; at(i: i32): i32 { return 0; } }', /has the method set/);
  refuses('x2', '@open class A extends VObject { readonly [i: i32]: i32; at(i: i32): i32 { return 0; } }\nexport function f(a: A): void { a[0] = 1; }', CHECKED ? /./ : /A\[i\] is readonly/);
});

lang('parameters by name: an object written out is only a way to write the arguments', () => {
  const source = `
    let trace: i32 = 0;
    function t(n: i32): i32 { trace = trace * 10 + n; return n; }
    @open class W extends VObject { id: i32; constructor(id: i32) { super(); this.id = id; } }
    @open class Slider extends W {
      readonly value: f64; readonly min: f64; readonly max: f64; readonly on: ((v: f64) => f64) | null;
      constructor(id: i32, { value, min = 0, max = 1, on = null }: { value: f64; min?: f64; max?: f64; on?: ((v: f64) => f64) | null }) { super(id); this.value = value; this.min = min; this.max = max; this.on = on; }
      get at(): f64 { const f = this.on; return f === null ? this.value - this.min : f(this.value) + this.max; }
      @open scaled({ by = 2, plus = 0 }: { by?: f64; plus?: f64 } = {}): f64 { return this.at * by + plus; }
    }
    class Fine extends Slider { constructor(v: f64) { super(7, { max: v + 1.0, value: v }); } override scaled({ by = 2, plus = 0 }: { by?: f64; plus?: f64 } = {}): f64 { return by * 1000 + plus; } }
    function mix({ a, b, c = 5 }: { a: i32; b: i32; c?: i32 }): i32 { const f = (): i32 => a++ + b; return f() * 100 + a * 10 + c; }
    export function plain(): f64 { return new Slider(1, { value: 3 }).at + new Slider(1, { value: 3, min: 1, max: 9 }).at * 10; }
    export function turned(): f64 { const s = new Slider(t(1), { max: f64(t(2)), on: (v: f64): f64 => v * 2, value: f64(t(3)) }); return s.at * 10000 + f64(trace); }
    export function order(): i32 { trace = 0; return mix({ c: t(3), b: t(2), a: t(1) }) * 1000 + trace; }
    export function shorthand(): i32 { const a = 4, b = 2; return mix({ b, a }); }
    export function nothing(): f64 { const s = new Slider(0, { value: 2 }), f: Slider = new Fine(3); return s.scaled() + s.scaled({ plus: 1 }) * 10 + f.scaled({ plus: 5 }) + f.scaled() + f.max; }`;
  const names = [['plain'], ['turned'], ['order'], ['shorthand'], ['nothing']];
  same('named', source, names);
  const f = 'function f({ a, b = 2 }: { a: i32; b?: i32 }): i32 { return a + b; }\n';
  refuses('n0', `${f}export function g(): i32 { return f({ b: 1 }); }`, CHECKED ? /Property 'a' is missing/ : /n0\.\w+:2:\d+: a is needed/);
  refuses('n1', `${f}export function g(): i32 { return f({ a: 1, c: 1 }); }`, CHECKED ? /'c' does not exist/ : /c is not one of its names/);
  refuses('n2', `${f}export function g(): i32 { return f({ a: 1.5 }); }`, /1\.5 is no i32|f64 given/);
  refuses('n3', '@open class P extends VObject { a: i32 = 0; b: i32 = 0; }\n' + `${f}export function g(p: P): i32 { return f(p); }`, /n3\.\w+:3:\d+: by name, written out here: \{ a: \.\., b: \.\. \}/);
  refuses('n4', 'function f({ a }: { a?: i32 }): void {}', /a may be left out: a = 0/);
  refuses('n5', 'function f({ a = 1 }: { a: i32 }): void {}', /a\?: type/);
  refuses('n6', 'function f({ a }: { a: i32; b: i32 }): void {}', /would be lost/);
  refuses('n7', 'export function g(): void { const p = { a: 1 }; }', /an object is made by new, of a class/);
  refuses('n8', '@open class A extends VObject { @open m({ a, b }: { a: i32; b: i32 }): void {} }\n@open class B extends A { override m({ b, a }: { a: i32; b: i32 }): void {} }', /the same names in the same order/);
});

lang('an array written out is made in one instruction', () => {
  same('arrays', `
    @open class A extends VObject { v: i32; constructor(v: i32) { super(); this.v = v; } }
    function sum(all: A[]): i32 { let s = 0; for (const a of all) s = s * 10 + a.v; return s; }
    export function objects(): i32 { return sum([new A(1), new A(2), new A(3)]) * 10 + sum([]); }
    export function numbers(n: i32): f64 { const a: f64[] = [1, 2.5, f64(n)]; a[0] += 1; return a[0] + a[1] * 10 + a[2] * 100 + f64(a.length) * 1000; }
    export function nested(): i32 { const g: i32[][] = [[1, 2], [3]]; return g[0][1] * 10 + g[1][0] + g.length; }`, [['objects'], ['numbers', 4], ['nested']]);
  assert.match(watOf('arrays'), /array\.new_fixed \$arr\.\d+ 3 /);
  const g = build('bytes', 'export function f(): i32 { const b: u8[] = [255, 1]; return b[0] * 2 + b[1]; }');
  assert.equal(g.f(), 511);
  refuses('l0', 'export function f(): i32 { const a = [1, 2]; return a[0]; }', /what the array holds is not said here/);
  refuses('l1', 'export function f(): i32 { const a: i32[] = [1, 2.5]; return a[0]; }', /2\.5 is no i32|f64 given/);
});

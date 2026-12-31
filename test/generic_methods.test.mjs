// Methods with type parameters, and copies of generic classes that no source writes out (compiler/src/infer.rs, generics.rs, calls.rs).
import assert from 'node:assert/strict';
import { build, lang, refuses, watOf } from './helpers.mjs';

lang('new Box(5): the copy of the class is found from what is given, also where no source writes it', () => {
  const g = build('found_class', `class Box<T> { v: T; constructor(v: T) { this.v = v; } twice(): Box<Box<T>> { return new Box(new Box(this.v)); } }
    class Pair<A, B> { a: A; b: B; constructor(a: A, b: B) { this.a = a; this.b = b; } }
    class P { x: i32 = 4; }
    function wrap<T>(x: T): Box<T> { return new Box(x); }
    let top: Box<f64> = new Box(2.5); let inner: unknown = new Box(new Box(7));
    export function run(): i32 { const b = new Box(5); return b.v; }
    export function deep(): f64 { return new Box(new Box(new Box(1.5))).v.v.v + top.v; }
    export function pairs(): i32 { const three: i32[] = [1, 2, 3]; const p = new Pair(new P(), new Pair(three, true)); return p.a.x + p.b.a[2] + (p.b.b ? 100 : 0); }
    export function through(): i32 { return wrap(wrap(new P())).v.v.x; }
    export function lists(): i32 { const f: (x: i32) => i32 = (x: i32): i32 => x * 2; const b = new Box(f); const n: P | null = null; const m = new Box(n); return b.v(21) + (m.v === null ? 1 : 0); }`.replace('twice(): Box<Box<T>> { return new Box(new Box(this.v)); } ', ''));
  assert.deepEqual([g.run(), g.deep(), g.pairs(), g.through(), g.lists()], [5, 4, 107, 4, 43]);
  assert.match(watOf('found_class'), /\(type \$Box<i32> \(sub final \(struct \(field \$v \(mut i32\)\)\)\)\)/);
  refuses('no_end', 'class Box<T> { v: T; constructor(v: T) { this.v = v; } }\nfunction f<T>(x: T, n: i32): i32 { return n == 0 ? 0 : f(new Box(x), n - 1); }\nexport function g(): i32 { return f(1, 3); }', /no end/);
  refuses('no_arg', 'class Box<T> { n: i32 = 0; }\nexport function g(): i32 { return new Box().n; }', /the types are written out|Box/);
});

lang('m<T>(..): a function for each list of types, called by its name, that sees the types of its class', () => {
  const g = build('gen_method', `
    @open class Base { k: i32 = 10; id<T>(x: T): T { return x; } add<T>(x: T, n: i32): Two<T> { return new Two(x, n + this.k); } }
    class Two<T> { a: T; n: i32; constructor(a: T, n: i32) { this.a = a; this.n = n; }
      map<U>(f: Closure<(x: T) => U>): Two<U> { return new Two(f(this.a), this.n); }
      with<U, F extends (x: T, u: U) => T>(u: U, f: F): T { return f(this.a, u); }
      both<U>(o: Two<U>): Two<Two<U>> { return new Two(o, this.n + o.n); } }
    class Kinds { static of<V>(v: V, w: V): V { return w; } }
    class Below extends Base { private inner<T>(x: T): i32 { return this.add(x, this.k).n; } go(): i32 { return this.inner(1.5) + this.inner<i32>(3); } }
    export function ids(): f64 { const b = new Base(); return b.id(2.5) + f64(b.id<i32>(4)); }
    export function map(): f64 { const t = new Two(3, 1); let more = 0.25; const r = t.map((x) => f64(x) + more).map((x: f64): f64 => x * 2.0); return r.a + f64(r.n); }
    export function given(): i32 { const t = new Two(3, 1); const by = 5; return t.with(2.5, (x: i32, u: f64): i32 => x * by + i32(u)); }
    export function both(): i32 { return new Two(true, 1).both(new Two(7, 2)).a.a * 10 + new Two(1, 1).both<f64>(new Two(1.0, 2)).n; }
    export function fixed(): f64 { return Kinds.of(1.5, 2.5) + f64(Kinds.of<i32>(1, 2)); }
    export function below(): i32 { return new Below().go(); }
    let made: i32 = 0;
    function next(): Base { made++; return new Base(); }
    export function once(): i32 { next().add<i32>(1, 1); return made; }`);
  assert.deepEqual([g.ids(), g.map(), g.given(), g.both(), g.below(), g.once(), g.fixed()], [6.5, 7.5, 17, 73, 40, 1, 4.5]);
  const wat = watOf('gen_method');
  assert.match(wat, /\(func \$Base\.id<f64> +\(param \$this \(ref \$Base\)\) \(param \$x f64\) \(result f64\)/);
  assert.match(wat, /\(call \$Base\.id<i32> \(local\.get \$b\) \(i32\.const 4\)\)/);
  assert.doesNotMatch(wat, /call_ref \$method/);
  const under = '@open class A extends VObject { m<T>(x: T): T { return x; } }\n';
  refuses('gm1', '@open class A extends VObject { @open m<T>(x: T): T { return x; } }', /not @open, abstract or an override/);
  refuses('gm2', `${under}class B extends A { m(x: i32): i32 { return x; } }`, /m/);
  refuses('gm3', `${under}class B extends A { m<T>(x: T): T { return x; } }`, /is not overridden: another name|override/);
  refuses('gm4', 'class A { m<T>(x: i32): i32 { return x; } }\nexport function f(): i32 { return new A().m(1); }', /T is not found from what is given/);
  refuses('gm5', 'interface I { m<T>(x: T): T; }', /./);
});

lang('a field that is abstract or stands in the constructor is refused with what is written instead', () => {
  refuses('af1', 'abstract class A extends VObject { abstract size: f64; }', /abstract get size\(\): f64/);
  refuses('af2', 'class A { constructor(private x: i32) { } }', /x: T; constructor\(x: T\) \{ this\.x = x; \}/);
});

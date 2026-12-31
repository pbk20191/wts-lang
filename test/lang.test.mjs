// The compiler of WebAssembly TypeScript (../compiler, ../docs/language.md): classes, numbers, closures, generics, arrays, interfaces, files,
// memory. What each thing of a source becomes, what is refused and where, and that it runs. GC_NOCHECK=1: without TypeScript's own check.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { SourceMap } from 'node:module';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, CHECKED, CLOSED, G, FIXTURES, OUT, build, buildFiles, opt, refuses, lang, outside, watOf, STD, SUBSET_EXT } from './helpers.mjs';

const UI = readFileSync(resolve(FIXTURES, `ui${SUBSET_EXT}`), 'utf8');

lang('the layout core gives what the Dart and the Wax of S64 give, as written and after a closed-world round', () => {
  for (const passes of [[], CLOSED]) for (const custom of [0, 1]) {
    const g = build(`ui${passes.length ? '.closed' : ''}`, UI, passes);
    g.build(300, custom);
    g.full(2);
    assert.equal(g.checksum(), 11407007); // S64: Dart 11407007, Wax 11407007 (the same list, after two frames)
    assert.deepEqual([g.hitAt(10, 10), g.hitAt(400, 20), g.hitAt(795, 30), g.hitAt(900, 10)], [4, 4, 2, 0]);
    assert.deepEqual([g.scrollHit(0, 10), g.scrollHit(100, 10), g.scrollHit(100, 60)], [2, 3, 0]);
    const c0 = g.layouts();
    g.full(2);
    assert.equal((g.layouts() - c0) / 2, 901);
  }
});

lang('a class is a subtype of its base, and only what is overridden goes through the table', () => {
  const wat = readFileSync(resolve(OUT, 'ui.wat'), 'utf8');
  assert.match(wat, /\(type \$Flex \(sub \$Node \(struct \(field \$vt \(ref \$Node\.vt\)\)/);
  assert.match(wat, /\(type \$Scroll \(sub final \$Flex /);
  assert.match(wat, /\(type \$Node\.vt \(sub \$VObject\.vt \(struct \(field \$it \(ref null struct\)\) \(field \$performLayout \(ref \$method\.\d+\.t\)\) \(field \$hit \(ref \$method\.\d+\.t\)\)\)\)\)/);
  assert.equal(wat.match(/\(type \$(?!VObject)\w+\.vt /g).length, 1, 'no subclass adds a slot: one table type');
  // layout, place, add, mark, checksum are overridden nowhere: called by name
  assert.ok(!/\$Node\.vt \$(layout|place|add|mark|checksum) /.test(wat));
  assert.match(wat, /\(call \$Node\.layout /);
  // an override takes `this` as the table hands it and casts it once
  assert.match(wat, /\(func \$Inset\.performLayout \(type \$method\.\d+\.t\) \(param \$this\.in \(ref \$VObject\)\)/);
  opt([resolve(OUT, 'ui.closed.wasm'), ...G, '-S', '-o', resolve(OUT, 'ui.closed.wat')]);
  const closed = readFileSync(resolve(OUT, 'ui.closed.wat'), 'utf8');
  assert.equal(closed.match(/call_ref/g).length, 3, 'what is left through the table: performLayout, and hit twice');
  assert.ok(!closed.includes('(import '));
});

lang('a subclass with a method of its own that is overridden below gets its own table type; super calls by name', () => {
  const g = build('own', `
    @open class A extends VObject { v: i32 = 1; @open get(): i32 { return this.v; } }
    @open class B extends A { @open more(): i32 { return 10; } override get(): i32 { return super.get() + this.more(); } }
    class C extends B { override more(): i32 { return 100; } }
    function of(a: A): i32 { return a.get(); }
    export function run(): i32 { return of(new A()) + of(new B()) * 10 + of(new C()) * 1000; }
    export function cast(which: i32): i32 { let a: A = new A(); if (which == 1) a = new C(); return (a as B).more(); }`);
  assert.equal(g.run(), 1 + 11 * 10 + 101 * 1000);
  assert.equal(g.cast(1), 100);
  assert.throws(() => g.cast(0), WebAssembly.RuntimeError); // a cast that does not hold traps
  assert.match(readFileSync(resolve(OUT, 'own.wat'), 'utf8'), /\(type \$B\.vt \(sub \$A\.vt \(struct \(field \$it \(ref null struct\)\) \(field \$get \(ref \$method\.\d+\.t\)\) \(field \$more \(ref \$method\.\d+\.t\)\)\)\)\)/);
});

lang('numbers, loops and conditions', () => {
  const g = build('num', `
    let calls: i32 = 0;
    function fib(n: i32): i32 { calls += 1; return n < 2 ? n : fib(n - 1) + fib(n - 2); }
    export function f(n: i32): i32 { return fib(n); }
    export function count(): i32 { return calls; }
    export function sum(n: i32): f64 { let s = 0.0; for (let i = 0; i < n; i++) { if (i % 3 == 0) continue; if (i > 100) break; s += f64(i) * 0.5; } return s; }
    export function mix(a: f64, b: i32): i32 { return i32(Math.max(a, -2.5) * f64(b << 1)) & 0xff; }
    export function both(a: i32, b: i32): bool { return a > 0 && b / a > 2 || a == -1; }`);
  assert.equal(g.f(15), 610);
  assert.equal(g.count(), 1973);
  let s = 0; for (let i = 0; i < 200; i++) { if (i % 3 === 0) continue; if (i > 100) break; s += i * 0.5; }
  assert.equal(g.sum(200), s);
  assert.equal(g.mix(3.5, 5), 35);
  assert.equal(g.mix(-9, 3), (-15) & 0xff);
  assert.deepEqual([g.both(2, 7), g.both(0, 7), g.both(-1, 0), g.both(2, 3)], [1, 0, 1, 0]); // b / a is not reached when a is 0
});

lang('what is outside the subset is refused with its line; what TypeScript itself refuses stays refused', () => {
  const src = (body) => `@open class A extends VObject { v: i32 = 0; next: A | null = null; }\n${body}\n`;
  refuses('r1', src('function f(x: number): void {}'), /r1\.\w+:2:\d+: `number` is not in the subset: i32 or f64/);
  refuses('r2', src('function f(a: i32, b: f64): f64 { return a + b; }'), /r2\.\w+:2:\d+: i32 \+ f64: both sides are i32 or both f64/);
  // without the check: TypeScript's null flow analysis is not in wtsc
  if (CHECKED) refuses('r3', src('function f(a: A): i32 { return a.next.v; }'), /is possibly 'null'/);
  refuses('r12', src('function f(a: i64, b: i32): i64 { return a + b; }'), /i64 \+ i32/);
  refuses('r13', src('function f(a: externref, b: externref): bool { return a === b; }'), /compared with null only/);
  refuses('r5', src('function f(a: A): void { if (a.next) {} }'), /a condition is a bool/);
  refuses('r6', src('function f<T>(a: i32): i32 { return a; }\nfunction g(): i32 { return f(1); }'), /f<\.\.>: T is not found from what is given: the types are written out/);
  refuses('r14', src('function f(a: f64[]): f64 { return a[0.5]; }'), /0.5 is no i32/);
  refuses('r15', src('function f(a: f64[]): void { a.push(1.0); }'), /no method of that name/);
  refuses('r7', src('function f(a: any): void {}'), /the type any is not in the subset/);
  refuses('r8', src('function f(a: A): i32 { return a.nope; }'), !CHECKED ? /r8\.\w+:2:\d+: a\.nope: no field of that name/ : /does not exist on type 'A'/);
  refuses('r9', src('function f(): void { let s = /x/; }'), /not in the subset/);
  refuses('r10', src('abstract class B { abstract n: i32; }'), /abstract get n\(\): i32/);
});

lang('=== of unknown and of arrays: the same object', () => {
  const g = build('same', `
    @open class A extends VObject { v: i32 = 0; }
    function same(a: unknown, b: unknown): bool { return a === b; }
    export function f(): i32 {
      const a = new A(), b = new A(), x = new Array<i32>(1), y = new Array<i32>(1);
      return (same(a, a) ? 1 : 0) | (same(a, b) ? 2 : 0) | (x === x ? 4 : 0) | (x === y ? 8 : 0);
    }`);
  assert.equal(g.f(), 5);
});

lang('closures: a function value is a struct with the function first; what it takes is taken by value', () => {
  const g = build('clo', `
    class Counter { n: i32 = 0; step: Closure<(by: i32) => void> | null = null; onDone: Closure<() => i32> | null = null; }
    function apply(f: Closure<(x: f64) => f64>, x: f64): f64 { return f(x); }
    function twice(f: Closure<(x: f64) => f64>): Closure<(x: f64) => f64> { return (x: f64): f64 => f(f(x)); }
    function adder(k: f64): Closure<(x: f64) => f64> { return (x) => x + k; }
    export function plain(x: f64): f64 { return apply((v) => v * 2.0, x); }
    export function taken(x: f64, k: f64): f64 { return twice(adder(k))(x) + apply(adder(1.0), 0.0); }
    export function onObject(by: i32, times: i32): i32 {
      const c = new Counter();
      c.step = (d: i32): void => { c.n += d; };
      c.onDone = () => c.n * 10;
      for (let i = 0; i < times; i++) c.step!(by);
      return c.onDone!();
    }
    class Button { hits: i32 = 0; handler(): Closure<() => void> { return (): void => { this.hits += 1; }; } }
    export function method(n: i32): i32 { const b = new Button(), h = b.handler(); for (let i = 0; i < n; i++) h(); return b.hits; }
    export function none(): bool { const c = new Counter(); return c.step === null; }`, CLOSED);
  assert.equal(g.plain(4), 8);
  assert.equal(g.taken(1, 5), 1 + 5 + 5 + 1);
  assert.equal(g.onObject(3, 4), 120);
  assert.equal(g.method(7), 7);
  assert.equal(g.none(), 1);
  const wat = readFileSync(resolve(OUT, 'clo.wat'), 'utf8');
  assert.match(wat, /\(type \$clo\.\d+ \(sub \(struct \(field \$f \(ref \$fn\.\d+\.t\)\)\)\)\)/);
  assert.match(wat, /\(type \$env\.\d+ \(sub final \$clo\.\d+ \(struct \(field \$f [^)]*\)\) \(field \$c0 f64\)\)\)\)/);
  assert.ok(!wat.includes('(table'), 'no table: a function value is called by call_ref');
});

lang('i64, f32, externref, and the operators for whole numbers', () => {
  const g = build('more', `
    declare function log(what: externref, n: i32): externref;
    let kept: externref = null;
    export function big(a: i64, b: i64): i64 { return (a * b + 1) >> 2; }
    export function mixed(a: i32, x: f32): f64 { return f64(i64(a) * 4000000000) + f64(x * 0.5); }
    export function bits(a: i32): i32 { return (~a >>> 28) ^ (a & 0xf0) | (a % 7); }
    export function single(x: f64): f32 { return f32(x) / 3; }
    export function keep(v: externref): bool { const was = kept; kept = log(v, 7); return was === null; }
    export function give(): externref { return kept; }`);
  assert.equal(g.big(3000000000n, 4n), (3000000000n * 4n + 1n) >> 2n);
  assert.equal(g.mixed(3, 1.5), 3 * 4000000000 + 0.75);
  assert.equal(g.bits(0x12345678), ((~0x12345678 >>> 28) ^ (0x12345678 & 0xf0)) | (0x12345678 % 7));
  assert.equal(g.single(1), Math.fround(Math.fround(1) / 3));
});

lang('an externref is the value of the host, held and handed back as it is', () => {
  const g = build('ext', `
    declare function log(what: externref, n: i32): externref;
    let kept: externref = null;
    export function keep(v: externref): bool { const was = kept; kept = log(v, 7); return was === null; }
    export function give(): externref { return kept; }`);
  const thing = { any: 'object of JS' };
  assert.equal(g.keep(thing), 1);
  assert.equal(g.give(), thing);
  assert.equal(g.keep('a string'), 0);
  assert.deepEqual(g.seen, [[thing, 7], ['a string', 7]]);
});

lang('arrays, and generics as one copy a type', () => {
  for (const passes of [[], CLOSED]) {
    const g = build('gen', readFileSync(resolve(FIXTURES, `generics${SUBSET_EXT}`), 'utf8'), passes);
    g.fill(1000);
    let sum = 0, half = 0; for (let i = 0; i < 1000; i++) { sum += i % 97; half += (i % 97) * 0.5; }
    assert.deepEqual([g.sumCopy(1), g.sumCast(1), g.sumNum(1), g.sumBoxed(1)], [half, half, sum, sum]);
    assert.equal(g.big(3, 9, 2.5, -1), 11.5);
  }
  const wat = readFileSync(resolve(OUT, 'gen.wat'), 'utf8');
  assert.match(wat, /\(type \$List<Wide> \(sub final \(struct \(field \$items \(mut \(ref \$arr\.\d+\)\)\)/); // never null: the constructor sets it before the object is there
  assert.match(wat, /\(type \$List<f64> /);
  assert.match(wat, /\(type \$arr\.\d+ \(array \(mut f64\)\)\)/);
  assert.match(wat, /\(func \$largest<i32> /);
  assert.ok(!/ref\.cast[^\n]*\n?[^\n]*\$List<Wide>\.get/.test(wat));
});

lang('packed arrays: u8[] and i16[] are kept as bytes and read as an i32; an array type is of one element type', () => {
  const g = build('pack', `
    let bytes: u8[] | null = null;
    export function fill(n: i32): void { const b = new Array<u8>(n); for (let i = 0; i < n; i++) b[i] = i * 7; bytes = b; }
    export function at(i: i32): i32 { return bytes![i]; }
    export function signed(v: i32): i32 { const s = new Array<i16>(1); s[0] = v; const t: i8[] = new Array<i8>(1); t[0] = v; return s[0] * 1000 + t[0]; }`);
  g.fill(100);
  assert.equal(g.at(40), (40 * 7) & 0xff);
  assert.equal(g.signed(-2), -2002);
  assert.equal(g.signed(40000), (40000 << 16 >> 16) * 1000 + (40000 << 24 >> 24));
  assert.throws(() => g.at(100), WebAssembly.RuntimeError);
  const wat = readFileSync(resolve(OUT, 'pack.wat'), 'utf8');
  assert.match(wat, /\(array \(mut i8\)\)/);
  assert.match(wat, /array\.get_u/);
  refuses('p1', 'function f(a: u8[]): i32[] { return a; }', /not assignable|u8\[\] returned where i32\[\] is needed/);
  refuses('p2', '@open class A extends VObject {}\n@open class B extends A {}\nfunction f(a: B[]): A[] { return a; }', /B\[\] returned where A\[\] is needed/);
  refuses('p3', 'function f(a: u8): void {}', /u8 is how a field or a place of an array is kept: a value is an i32/);
});

// what the JS tool lets by: mended in the Rust port only
lang('a number that does not fit an i32 is an i64 where one is expected or made, and else refused', () => {
  const g = build('wide', `
    export function made(): i64 { return i64(4000000000); }
    export function less(): i64 { return i64(-4000000000); }
    export function hex(): i64 { return i64(0xffffffff); }
    export function said(): i64 { const a: i64 = 4000000000; return a; }
    export function beside(a: i64): bool { return a < 4000000000; }
    export function lowest(): i32 { return -2147483648; }
    export function bits(a: i32): i32 { return a & 0xffff0000; }
    export function small(): i64 { return i64(7); }`);
  assert.deepEqual([g.made(), g.less(), g.hex(), g.said(), g.small()], [4000000000n, -4000000000n, 0xffffffffn, 4000000000n, 7n]);
  assert.deepEqual([g.beside(3999999999n), g.beside(4000000000n), g.lowest(), g.bits(-1)], [1, 0, -2147483648, -65536]);
  assert.match(readFileSync(resolve(OUT, 'wide.wat'), 'utf8'), /\(i64\.const 4000000000\)/);
  refuses('w1', 'export function f(): i32 { return 4000000000; }', /w1\.\w+:1:\d+: 4000000000 is no i32/);
  refuses('w2', 'export function f(): void { let a = 2147483648; }', /2147483648 is no i32/);
  refuses('w3', 'export function f(): i32 { return -2147483649; }', /-2147483649 is no i32/);
  refuses('w4', 'export function f(): f64 { return f64(4000000000); }', /4000000000 is no i32/);
  refuses('w5', 'export function f(): i64 { return 9223372036854775808; }', /9223372036854775808 is no i64/);
  assert.equal(build('radix', 'const A = 0b1010;\nexport function f(): i32 { return A + 0o17 + 0B1 + 0xff + 1_000; }\nexport function g(): f64 { const x: f64 = 0b11; return x + 0.5; }\nexport function h(): i32 { return 0b11111111111111111111111111111111; }').f(), 10 + 15 + 1 + 255 + 1000);
  refuses('w6', 'export function f(): i32 { return 0b111111111111111111111111111111111; }', /is no i32/);
  refuses('w7', 'class A { #x: i32 = 0; }', /#x: .*Write private x/);
  refuses('w8', 'function* g(): i32 { yield 1; }', CHECKED ? /./ : /function\* and yield/);
});

lang('a number that may be null is refused where one is needed, also without tsc', () => {
  const g = build('null_side', `
    function f(a: i32): i32 { return a; }
    export function named(c: bool, x: i32 | null): i32 { return x !== null ? f(c ? x : 7) : -1; }
    export function other(c: bool, x: i32 | null): i32 { return f(x ?? (c ? 1 : 2)); }`);
  assert.deepEqual([g.named(1, 0x100000005n), g.named(0, 0x100000005n), g.named(1, 0n), g.other(1, 0n), g.other(0, 0x100000009n)], [5, 7, -1, 1, 9]);
  const f = 'function f(a: i32): i32 { return a; } function g(): i32 | null { return null; } ';
  // wtsc alone: TypeScript would say it first
  const alone = (name, source, re) => {
    const at = resolve(OUT, `${name}${SUBSET_EXT}`);
    writeFileSync(at, source);
    const r = spawnSync(BIN, ['build', at, '-o', resolve(OUT, `${name}.wat`)], { encoding: 'utf8', env: { ...process.env, WTSC_CHECK: '' } });
    assert.notEqual(r.status, 0, name);
    assert.match(r.stderr, re);
  };
  const no = /i32\|null (given|returned) where i32 is needed/;
  alone('ns1', f + 'export function h(c: bool): i32 { return f(c ? null : 3); }', no);
  alone('ns2', f + 'export function h(c: bool): i32 { return f(c ? 3 : null); }', no);
  alone('ns3', f + 'export function h(): i32 { return f(g()); }', no);
  alone('ns4', f + 'export function h(x: i32 | null): i32 { return f(x ?? null); }', no);
  alone('ns5', f + 'export function h(c: bool): i32 { const a: i32 = c ? null : 3; return a; }', no);
  alone('ns6', f + 'export function h(c: bool): i32 { return c ? null : 3; }', no);
  alone('ns7', 'function f(a: f64): f64 { return a; } export function h(c: bool): f64 { return f(c ? null : 3.0); }', /f64\|null given where f64 is needed/);
});

lang('a function of never ends where it is called: it stands for any value, and what follows does not run', () => {
  const g = build('never', `
    class Fault { readonly code: i32; constructor(code: i32) { this.code = code; } }
    function raise(code: i32): never { throw new Fault(code); }
    function part(x: i32): i32 { return x > 0 ? x : raise(7); }
    export function f(x: i32): i32 { try { return part(x); } catch (e) { return e instanceof Fault ? -e.code : 0; } }`);
  assert.deepEqual([g.f(3), g.f(0)], [3, -7]);
});

lang('an array type is of one element type, also where two are kept alike', () => {
  refuses('e1', 'export function f(a: u8[]): i8[] { return a; }', /e1\.\w+:1:\d+: u8\[\] returned where i8\[\] is needed/);
  refuses('e2', 'export function f(a: u16[]): void { const b: i16[] = a; }', /u16\[\] given where i16\[\] is needed/);
  refuses('e3', 'function g(a: i32[]): void {}\nexport function f(a: bool[]): void { g(a); }', CHECKED ? /'boolean\[\]' is not assignable to parameter of type 'number\[\]'/ : /bool\[\] given where i32\[\] is needed/);
  refuses('e4', 'export function f(a: bool[]): i32[] { return a; }', CHECKED ? /'boolean\[\]' is not assignable to type 'number\[\]'/ : /bool\[\] returned where i32\[\] is needed/);
  refuses('e5', 'export function f(a: u8[][]): i8[][] { return a; }', /u8\[\]\[\] returned where i8\[\]\[\] is needed/);
  const g = build('same', 'export function f(v: i32): i32 { const a: u8[] = new Array<u8>(1); const b = a; b[0] = v; return a[0]; }');
  assert.equal(g.f(200), 200);
});


lang('readonly is an immutable field: the constructor is cut in two, and the first part runs before struct.new', () => {
  for (const passes of [[], CLOSED]) {
    const g = build('ro', `
      let trace: i32 = 0;
      function note(n: i32): i32 { trace = trace * 10 + n; return n; }
      @open class Base extends VObject { readonly a: i32; n: i32 = note(1); constructor(a: i32) { super(); const twice = a * 2; this.a = twice; note(2); this.n += twice; this.setup(); } @open setup(): void { note(3); } }
      @open class Mid extends Base { readonly b: f64; m: i32 = 5; constructor(b: f64) { const c = note(4); super(c); this.b = Math.max(b, 1.0) * 0.5; this.m = c + this.a; } }
      class Leaf extends Mid { readonly fixed: i32 = 77; override setup(): void { note(6); this.n += this.fixed; } }
      class Lone { readonly next: Lone | null; readonly v: i32; w: i32; constructor(next: Lone | null, v: i32) { this.w = v + 1; this.next = next; this.v = v; if (v > 5) return; this.w = 0; } }
      export function mid(b: f64): f64 { const m = new Mid(b); return m.b * 1000.0 + f64(m.a * 100 + m.n * 10 + m.m); }
      export function leaf(): i32 { trace = 0; const l = new Leaf(8.0); return l.n; }
      export function traced(): i32 { return trace; }
      export function lone(v: i32): i32 { const l = new Lone(new Lone(null, 1), v); return l.next!.v * 100 + l.w * 10 + l.v; }`, passes);
    assert.equal(g.mid(6), 3000 + 800 + (1 + 8) * 10 + 12);
    assert.equal(g.leaf(), 1 + 8 + 77);
    assert.equal(g.traced(), 1426); // the fields' values, then before super(), then the base's constructor
    assert.deepEqual([g.lone(3), g.lone(7)], [103, 100 + 87]);
  }
  const wat = watOf('ro');
  assert.match(wat, /\(type \$Base \(sub \$VObject \(struct \(field \$vt [^)]*\)\) \(field \$a i32\) \(field \$n \(mut i32\)\)\)\)\)/);
  assert.match(wat, /\(type \$Mid \(sub \$Base \(struct .*\(field \$a i32\) \(field \$n \(mut i32\)\) \(field \$b f64\) \(field \$m \(mut i32\)\)/);
  assert.ok(!/struct\.set \$\w+ \$(a|b|fixed|next|v) /.test(wat));
});

lang('what readonly cannot be is refused', () => {
  const cls = (ctor, more = '') => `function f(): i32 { return 1; }\n@open class B { n: i32 = 0; constructor() { this.n = f(); } }\n@open class A extends B { readonly v: i32; m: i32 = 0; constructor(k: i32) { ${ctor} } ${more} }\nexport function make(): A { return new A(1); }`;
  refuses('ro1', cls('super(); this.v = this.n;'), /ro1\.\w+:3:\d+: the constructor of the base runs after this/);
  refuses('ro2', '@open class A extends VObject { readonly v: i32; n: i32 = 0; constructor() { super(); this.n = 1; this.v = this.n; } }', /ro2\.\w+:1:\d+: this is used before all readonly fields are set/);
  refuses('ro3', cls('super(); this.v = f();'), /a call, or what may change, is taken into a const before super\(\)/);
  refuses('ro4', cls('super(); this.m = k; this.v = k;'), /this\.m is set after the readonly fields/);
  refuses('ro5', cls('super(); if (k > 0) this.v = 1; else this.v = 2;'), CHECKED ? /./ : /v is readonly/);
  refuses('ro6', cls('super(); this.v = k;', 'set(): void { this.v = 2; }'), CHECKED ? /read-only property/ : /v is readonly: it is set in the constructor of A/);
  refuses('ro7', '@open class A extends VObject { readonly v: i32; }', CHECKED ? /no initializer/ : /v is readonly and has no value/);
  refuses('ro8', '@open class A extends VObject { readonly v: i32; constructor(k: i32) { super(); if (k > 0) { return; } this.v = k; } }', CHECKED ? /./ : /does not return before the readonly fields are set/);
});

lang('a variable that a closure takes and that changes is kept in a cell of both; another is copied', () => {
  for (const passes of [[], CLOSED]) {
    const g = build('cell', `
      export function count(n: i32): i32 { let c = 0; const up = (by: i32): void => { c += by; }; for (let i = 0; i < n; i++) up(i); c = c * 10; up(1); return c; }
      class Pair { get: Closure<() => i32>; set: Closure<(v: i32) => void>; constructor(start: i32) { this.get = () => start; this.set = (v: i32): void => { start = v; }; } }
      export function param(a: i32, b: i32): i32 { const p = new Pair(a), q = new Pair(b); p.set(p.get() + 5); return p.get() * 100 + q.get(); }
      export function turns(n: i32): i32 {
        const all = new Array<Closure<() => i32>>(n);
        for (let i = 0; i < n; i++) { let at = i; const k = i; all[i] = () => at * 10 + k; at += 1; }
        let sum = 0; for (let i = 0; i < n; i++) sum = sum * 100 + all[i](); return sum;
      }
      export function deep(): i32 { let x = 1; const outer = (): Closure<() => void> => { x += 1; return (): void => { x *= 10; }; }; outer()(); outer()(); return x; }
      export function late(): f64 { let f: Closure<(x: f64) => f64> | null = null; const run = (x: f64): f64 => f!(x); f = (x) => x * 2.0; return run(4.0); }
      class Ro { init(): void {} readonly bump: Closure<() => i32>; readonly k: i32; last: i32; constructor(k: i32) { let n = k; this.bump = () => { n += 1; return n; }; this.k = k; n = n * 2; this.last = n; } }
      export function cut(k: i32): i32 { const r = new Ro(k); return r.bump() * 100 + r.bump() + r.last; }
      export function plain(n: i32): i32 { let never = n; const f = (): i32 => never; let moved = 1; moved += 1; return f() + moved; }`, passes);
    assert.equal(g.count(4), 61);
    assert.equal(g.param(1, 2), 602);
    assert.equal(g.turns(3), 10 * 10000 + 21 * 100 + 32);
    assert.equal(g.deep(), 210);
    assert.equal(g.late(), 8);
    assert.equal(g.cut(4), 900 + 10 + 8);
    assert.equal(g.plain(5), 7);
  }
  const wat = watOf('cell'), plain = wat.slice(wat.indexOf('(func $plain '), wat.indexOf('(func ', wat.indexOf('(func $plain ') + 5));
  assert.match(wat, /\(type \$cell\.\d+ \(struct \(field \$v \(mut i32\)\)\)\)/);
  assert.ok(!plain.includes('$cell.'), 'no cell for what does not change, nor for what no closure takes');
  refuses('cell1', 'export function f(n: i32): void { const all = new Array<() => i32>(n); for (let i = 0; i < n; i++) all[i] = () => i; }', /cell1\.\w+:1:\d+: i is counted by the loop and taken by a closure/);
  refuses('cell2', 'export function f(): void { const k = 1; const g = (): void => { k = 2; }; g(); }', CHECKED ? /because it is a constant/ : /k is a const/);
});

lang('interfaces: the value is the object, a call reads the table and the slot, and what needs no interface has none of it', () => {
  const source = `
    interface Shape { area(): f64; grow(by: f64): void }
    interface Named { id(): i32 }
    interface Both extends Shape, Named { twice(): f64 }
    @open class Circle extends VObject implements Shape, Named { r: f64; constructor(r: f64) { super(); this.r = r; } @open area(): f64 { return this.r * this.r * 3.0; } grow(by: f64): void { this.r += by; } @open id(): i32 { return 1; } }
    class Ring extends Circle { hole: f64 = 1.0; override area(): f64 { return super.area() - this.hole * this.hole * 3.0; } override id(): i32 { return 2; } }
    @open class Sized extends VObject { w: f64 = 2.0; area(): f64 { return this.w * this.w; } grow(by: f64): void { this.w += by; } }
    class Square extends Sized implements Both { id(): i32 { return 3; } twice(): f64 { return this.area() * 2.0; } }
    class Alone { n: i32 = 4; id(): i32 { return this.n; } }
    let last: Shape | null = null;
    class Holder { shape: Shape | null = null; readonly all: Shape[]; constructor(n: i32) { this.all = new Array<Shape>(n); } }
    function make(k: i32): Shape { return k == 0 ? new Circle(2.0) : k == 1 ? new Ring(2.0) : new Square(); }
    function areaOf(s: Shape): f64 { s.grow(1.0); return s.area(); }
    export function run(k: i32): f64 { const h = new Holder(3); for (let i = 0; i < 3; i++) h.all[i] = make(i); h.shape = h.all[k]; last = h.shape; return areaOf(h.shape!); }
    export function ids(): i32 { const n: Named = new Ring(1.0), b: Both = new Square(); const m: Named = b; return n.id() * 100 + m.id() * 10 + new Alone().id(); }
    export function both(): f64 { const b: Both = new Square(); return b.twice() + b.area(); }
    export function direct(): f64 { const s = new Sized(); s.grow(2.0); const c = new Circle(1.0); return s.area() + c.area(); }
    export function back(k: i32): f64 { const s = make(k); return (s as Circle).r; }
    export function same(): bool { const c = new Circle(1.0); const s: Shape = c; return s === c && s !== make(0) && last !== null; }
    export function pick(k: i32): i32 { const n: Named = k > 0 ? new Circle(1.0) : new Square(); return n.id(); }`;
  for (const passes of [[], CLOSED]) {
    const g = build('iface', source, passes);
    assert.deepEqual([g.run(0), g.run(1), g.run(2)], [27, 24, 9]);
    assert.equal(g.ids(), 234);
    assert.equal(g.both(), 12);
    assert.equal(g.direct(), 19);
    assert.deepEqual([g.back(0), g.back(1)], [2, 2]);
    if (!passes.length) assert.throws(() => g.back(2), WebAssembly.RuntimeError); // the cast does not hold (a release says that no trap happens)
    assert.equal(g.same(), 1);
    assert.deepEqual([g.pick(1), g.pick(0)], [1, 3]);
  }
  const wat = watOf('iface');
  assert.match(wat, /\(type \$Circle \(sub \$VObject \(struct \(field \$vt \(ref \$Circle\.vt\)\)/);
  assert.match(wat, /\(type \$Alone \(sub final +\(struct /);
  assert.match(wat, /\(call_ref \$method\.\d+\.t \(local\.get \$s\)  \(struct\.get \$VObject\.it \$Shape\.area \(ref\.cast \(ref \$VObject\.it\) \(struct\.get \$VObject\.vt \$it \(struct\.get \$VObject \$vt \(local\.get \$s\)\)\)\)\)\)/);
  assert.match(wat, /\(global \$Circle\.vtable \(ref \$Circle\.vt\) \(struct\.new \$Circle\.vt \(struct\.new \$VObject\.it \(ref\.func \$Circle\.area\) \(ref\.func \$Circle\.grow\) \(ref\.func \$Circle\.id\) \(ref\.null \$method\.\d+\.t\)/);
  // a module whose classes are all plain has no VObject, no table and no $vt
  build('plainonly', '@open class A { x: i32 = 1; get(): i32 { return this.x; } } class B extends A { y: i32 = 2; sum(): i32 { return this.get() + this.y; } } export function f(): i32 { return new B().sum(); }');
  assert.ok(!/VObject|\$vt|vtable/.test(watOf('plainonly')));
  assert.match(watOf('plainonly'), /\(type \$B \(sub final \$A \(struct \(field \$x \(mut i32\)\) \(field \$y \(mut i32\)\)\)\)\)/);
});

lang('what is wrong with an interface is refused', () => {
  const s = 'interface Shape { area(): f64 }\n';
  refuses('i1', `${s}@open class A extends VObject implements Shape { a: i32 = 0; }`, CHECKED ? /incorrectly implements/ : /i1\.\w+:2:\d+: A has no method area, which Shape asks for/);
  refuses('i2', `${s}@open class A extends VObject { area(): f64 { return 1.0; } }\nexport function f(): Shape { return new A(); }`, /i2\.\w+:3:\d+: A returned where Shape is needed/);
  refuses('i3', `${s}@open class A extends VObject { area(): f64 { return 1.0; } }\nfunction g(s: Shape): void {}\nexport function f(): void { g(new A()); }`, /A given where Shape is needed: A does not say `implements Shape`/);
  refuses('i4', 'interface P { x: f64 }', /i4\.\w+:1:\d+: an interface has methods only/);
  refuses('i5', `${s}@open class A extends VObject implements Shape { area(): i32 { return 1; } }`, /A\.area has other types than Shape\.area/);
  refuses('i6', `${s}@open class A extends VObject { area(): f64 { return 1.0; } }\nexport function f(s: Shape): A { return s as A; }`, /A does not implement Shape/);
  refuses('i7', `${s}@open class A extends VObject { area(): f64 { return 1.0; } }\nexport function f(a: A): Shape { return a as Shape; }`, /whether it implements Shape is not known here/);
  refuses('i8', 'interface List<T> { at(i: i32): T }\nclass A extends VObject implements List { at(i: i32): i32 { return i; } }\nexport function f(): i32 { return new A().at(1); }', /is not an interface of this file|requires 1 type argument/);
});


lang('several files are one module: a name is of its file unless exported; types may go around in a circle', () => {
  const files = {
    [`main${SUBSET_EXT}`]: `import { Node, make as build, type Visitor } from './tree/node';
import { List } from './list';
class Sum extends VObject implements Visitor { n: i32 = 0; see(n: Node): void { this.n += n.v; } }
function helper(): i32 { return 1; }
export function run(k: i32): i32 { const l = new List<Node>(k); for (let i = 0; i < k; i++) l.set(i, build(i)); const s = new Sum(); for (let i = 0; i < k; i++) l.get(i).walk(s); return s.n * 10 + helper(); }`,
    [`tree/node${SUBSET_EXT}`]: `import { Leaf, made } from './leaf';
export interface Visitor { see(n: Node): void }
export @open class Node { v: i32; leaf: Leaf | null = null; constructor(v: i32) { this.v = v; } walk(by: Visitor): void { by.see(this); const leaf = this.leaf; if (leaf !== null) leaf.walk(by); } }
function helper(v: i32): Leaf { return new Leaf(v * 100); }
export function make(v: i32): Node { const n = new Node(v); n.leaf = helper(v); if (made > 0) n.v += 0; return n; }`,
    [`tree/leaf${SUBSET_EXT}`]: `import { Node } from './node';
let made: i32 = 0;
export { made };
class Hidden { n: i32 = 7; }
export class Leaf extends Node { constructor(v: i32) { super(v); made += 1; this.v += new Hidden().n - 7; } }`,
    [`list${SUBSET_EXT}`]: `class Hidden { n: i32 = 1; }
export class List<T> { items: (T | null)[]; constructor(n: i32) { this.items = new Array<T | null>(n * new Hidden().n); } set(i: i32, v: T): void { this.items[i] = v; } get(i: i32): T { return this.items[i]!; } }`,
  };
  for (const passes of [[], CLOSED]) assert.equal(buildFiles('multi', files, { passes }).run(4), (0 + 1 + 2 + 3) * 101 * 10 + 1);
  const wat = watOf('multi');
  assert.match(wat, /\(func \$helper /); assert.match(wat, /\(func \$helper@node /);
  assert.match(wat, /\(type \$Hidden /); assert.match(wat, /\(type \$Hidden@(leaf|list) /);
  assert.deepEqual(wat.match(/\(export "\w+"\)/g), ['(export "run")'], 'only what the file given exports');
  assert.match(wat, /^\(rec\n(  \(type \$[^\n]*\n)*  \(type \$Node [^\n]*\n(  \(type \$[^\n]*\n)*  \(type \$Leaf /m, 'the ring of Node and Leaf is one group');
  const listed = spawnSync(BIN, ['files', resolve(OUT, `multi/main${SUBSET_EXT}`)], { encoding: 'utf8' }).stdout.trim().split(/\r?\n/);
  assert.deepEqual(listed, [`main${SUBSET_EXT}`, `tree/node${SUBSET_EXT}`, `list${SUBSET_EXT}`, `tree/leaf${SUBSET_EXT}`].map((f) => resolve(OUT, 'multi', f)));
  const two = buildFiles('two', { [`a${SUBSET_EXT}`]: 'function own(): i32 { return 1; }\nexport function a(): i32 { return own(); }', [`b${SUBSET_EXT}`]: "import { a } from './a';\nfunction own(): i32 { return 20; }\nexport function b(): i32 { return own() + a(); }" }, { entries: [`a${SUBSET_EXT}`, `b${SUBSET_EXT}`] });
  assert.deepEqual([two.a(), two.b()], [1, 21]);
});

lang('what an import cannot be is refused, at its place in its file', () => {
  const bad = (name, main, other, re, entries) => assert.throws(() => buildFiles(name, { [`main${SUBSET_EXT}`]: main, [`other${SUBSET_EXT}`]: other }, { entries }), re);
  bad('f1', "import { b } from './other';", 'export function a(): void {}\nfunction b(): void {}', CHECKED ? /'b' locally, but it is not exported/ : /main\.\w+:1:10: b is not exported by \.\/other/);
  bad('f2', "import { a } from './none';", '', CHECKED ? /Cannot find module/ : /main\.\w+:1:19: .*none\.\w+/);
  bad('f3', "import * as o from './other';", 'export function a(): void {}', /main\.\w+:1:8: an import names what it takes/);
  bad('f4', "import { a } from './other';\nexport function f(): void { a(); }", 'export function a(): void {\n  let x = /s/;\n}', /other\.\w+:2:11: .*RegularExpressionLiteral/);
  bad('f5', "import { n } from './other';\nexport function f(): void { n = 1; }", 'export let n: i32 = 0;', CHECKED ? /it is an import/ : /n is imported: the file that has it assigns to it/);
  bad('f6', 'export function a(): void {}', 'export function a(): void {}', /other\.\w+:1:\d+: the module has an export a already: .*main\.\w+:1/, [`main${SUBSET_EXT}`, `other${SUBSET_EXT}`]);
  bad('f7', "import { a } from 'other';", 'export function a(): void {}', CHECKED ? /Cannot find module/ : /by its path \(\.\/other\)/);
});

lang('functions and memories of other modules, by name; a load or a store is one instruction', () => {
  const files = {
    [`main${SUBSET_EXT}`]: `import { heap, log } from './outside';
// The second one.
import './host.d';
import { slots } from "env";
export function sum(at: i32, n: i32): f64 { let s = 0.0; for (let i = 0; i < n; i++) s += f64(load_f32(at + (i << 2), heap)); return s; }
export function each(p: i32): i64 {
  store_i8(p, -2, heap); store_u16(p, 65534, 2, heap); store_i32(p, 7, 4, heap); store_f64(p, 1.5, 8, heap); store_i64(p, 5000000000, 16, heap); store_f32(p, 0.25, 24, heap);
  log(null, f64(load_i8(p, heap)) + f64(load_u8(p, heap)) * 1000.0); log(null, f64(load_i16(p, 2, heap)) + f64(load_u16(p, 2, heap)) * 10.0); log(null, load_f64(p, 8, heap) + f64(load_f32(p, 24, heap)) + f64(load_i32(p, 4, heap)));
  store_i32(p, 99, slots); return load_i64(p, 16, heap);
}`,
    [`outside${SUBSET_EXT}`]: `import './host.d';
import { note as log } from "host";
import { memory as heap } from "env";
export { log, heap };`,
    [`host.d${SUBSET_EXT}`]: 'declare module "host" { export function note(what: externref, x: f64): void; }\ndeclare module "env" { export const memory: Memory; export const slots: Memory; }\n',
  };
  const memory = new WebAssembly.Memory({ initial: 1 }), slots = new WebAssembly.Memory({ initial: 1 }), seen = [];
  const g = buildFiles('memory', files, { imports: { env: { memory, slots }, host: { note: (_, x) => { seen.push(x); } } } });
  new Float32Array(memory.buffer, 64, 4).set([1, 2, 3, 4.5]);
  assert.equal(g.sum(64, 4), 10.5);
  assert.equal(g.each(256), 5000000000n);
  assert.deepEqual(seen, [-2 + 254000, -2 + 655340, 1.5 + 0.25 + 7]);
  assert.equal(new Int32Array(slots.buffer)[64], 99);
  assert.throws(() => g.sum(65536, 1), WebAssembly.RuntimeError);
  const wat = watOf('memory');
  assert.match(wat, /\(import "env" "memory" \(memory \$heap 0\)\)/);
  assert.match(wat, /\(f32\.load \$heap \(i32\.add \(local\.get \$at\) \(i32\.shl \(local\.get \$i\) \(i32\.const 2\)\)\)\)/);
  assert.match(wat, /\(f64\.store \$heap offset=8 \(local\.get \$p\) \(f64\.const 1\.5\)\)/);
  const one = `${outside('env', 'export const memory: Memory;', 'memory')}\n`;
  assert.equal(build('onemem', `${one}export function f(p: i32): i32 { return load_u8(p + 1, 4); }`).f(3), 0);
  assert.match(watOf('onemem'), /\(i32\.load8_u offset=4 \(i32\.add/);
  refuses('m1', 'export function f(p: i32): i32 { return load_i32(p); }', /m1\.\w+:1:\d+: no memory is imported/);
  refuses('m2', `${one}export function f(p: i32): i32 { return load_i32(p, p); }`, /m2\.\w+:2:\d+: after the address .* a constant number/);
  refuses('m3', 'declare const memory: Memory;', /a memory is imported from a declared module/);
  // a class may cross (modules.test.mjs), and an array of numbers (packed.test.mjs); an array of references is of the module's own types
  refuses('m4', `${outside('ffi', 'export function x(a: string[]): void;', 'x')}\nexport function f(a: string[]): void { x(a); }`, /a function of another module takes numbers/);
  refuses('m5', `${outside('ffi', 'export function x(a: i32): void;', 'y')}\nexport function f(): void {}`, /the module "ffi" declares no y|has no exported member .y./);
  // a comment says nothing: what was an annotation once is a declaration of the kernel now, and a memory without a module is refused
  refuses('m7', '/** @memory("env", "memory") */ declare const memory: Memory;', /a memory is imported from a declared module/);
  refuses('m6', `${one}export function f(p: i32): void { store_f32(p, 1); store_f64(p, i32(1.0)); }`, /i32 given where f64 is needed/);
});

lang('-g: the source map says the line of a trap, in the file it is in', () => {
  const main = `import { Row } from './rows';
export function run(at: i32): i32 {
  const r = new Row(4);
  let sum = 0;
  sum += r.at(1) +
    r.at(at);
  return sum;
}
export function none(): i32 { const r = new Row(1); return r.next!.
  size; }`;
  const rows = `export class Row {
  cells: i32[]; next: Row | null = null; size: i32 = 0;
  constructor(n: i32) { this.cells = new Array<i32>(n); }
  at(i: i32): i32 {
    const c = this.cells;
    return c[i];
  }
}`;
  buildFiles('map', { [`main${SUBSET_EXT}`]: main, [`rows${SUBSET_EXT}`]: rows }, { args: ['-g'] });
  const at = (f) => resolve(OUT, f);
  opt([at('map.wat'), ...G, '-g', '-o', at('map.wasm'), '-osm', at('map.wasm.map')]);
  const map = new SourceMap(JSON.parse(readFileSync(at('map.wasm.map'), 'utf8')));
  const g = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('map.wasm')))).exports;
  // V8 writes a frame as wasm://wasm/<id>:wasm-function[3]:0x5d: the last number is the place in the file, which is the map's column
  const trace = (f) => { try { f(); } catch (e) { return [...e.stack.matchAll(/wasm-function\[\d+\]:0x([0-9a-f]+)/g)].map((m) => { const p = map.findEntry(0, parseInt(m[1], 16)); return `${p.originalSource.split('/').at(-1)}:${p.originalLine + 1}:${p.originalColumn + 1}`; }); } return 'no trap'; };
  // JavaScriptCore writes no place in the file
  const has = (() => { try { g.none(); } catch (e) { return /wasm-function\[\d+\]:0x/.test(e.stack); } })();
  if (has) assert.deepEqual(trace(() => g.run(9)), [`rows${SUBSET_EXT}:6:12`, `main${SUBSET_EXT}:6:7`]);
  if (has) assert.deepEqual(trace(() => g.none()), [`main${SUBSET_EXT}:10:3`]);
  assert.ok(!watOf('multi').includes(';;@'), 'only when asked for');
});

lang('the features together: generics, interfaces, closures, readonly', () => {
  for (const passes of [[], CLOSED]) {
    const g = build('mixed', `
      interface Reads { read(i: i32): f64; fold(by: Closure<(a: f64, b: f64) => f64>): f64; room(): List<f64> | null }
      class List<T> { readonly items: T[]; n: i32 = 0; constructor(n: i32) { this.items = new Array<T>(n); } push(v: T): void { this.items[this.n] = v; this.n += 1; } }
      @open class Named<T> extends VObject { readonly tag: T; seen: i32 = 0; constructor(tag: T) { super(); this.tag = tag; this.seen = 1; } }
      @open class Plain { log: i32 = 0; constructor(k: i32) { this.log = k; } }
      @open class Floats extends Named<i32> implements Reads {
        readonly list: List<f64>;
        readonly spare: i32[]; constructor(n: i32) { const list = new List<f64>(n); super(n * 3); this.list = list; this.spare = new Array<i32>(n + 1); }
        read(i: i32): f64 { return this.list.items[i]; }
        @open fold(by: Closure<(a: f64, b: f64) => f64>): f64 { let s = 0.0; for (let i = 0; i < this.list.n; i++) s = by(s, this.list.items[i]); return s; }
        @open room(): List<f64> | null { return this.list; }
      }
      class More extends Floats { override fold(by: Closure<(a: f64, b: f64) => f64>): f64 { return super.fold(by) + 1000.0; } override room(): List<f64> | null { return null; } }
      class OnPlain extends Plain { readonly k: i32; constructor(k: i32) { super(k + 1); this.k = k * 2; } }
      class Boxed<T> { get: Closure<() => T>; constructor(v: T) { let kept = v; this.get = () => { const was = kept; kept = v; return was; }; } }
      function counted(r: Reads | null): f64 { if (r === null) return -1.0; let calls = 0; const s = r.fold((a, b) => { calls += 1; return a + b; }); return s * 10.0 + f64(calls); }
      export function run(more: bool): f64 {
        const f = more ? new More(3) : new Floats(3); f.list.push(1.0); f.list.push(2.5);
        let r: Reads | null = null; const swap = (): void => { r = f; }; const before = counted(r); swap();
        return counted(r) + before + f64(f.tag) * 0.5 + r!.read(1);
      }
      export function plain(k: i32): i32 { const p = new OnPlain(k); return p.k * 100 + p.log; }
      export function boxed(): f64 { return new Boxed<f64>(2.5).get() + f64(new Boxed<i32>(7).get()); }
      export function room(more: bool): bool { const r: Reads = more ? new More(1) : new Floats(1); return r.room() === null; }`, passes);
    assert.equal(g.run(0), 37 - 1 + 4.5 + 2.5);
    assert.equal(g.run(1), 10037 - 1 + 4.5 + 2.5);
    assert.equal(g.plain(4), 805);
    assert.equal(g.boxed(), 9.5);
    assert.deepEqual([g.room(0), g.room(1)], [0, 1]);
  }
});

lang('unsigned numbers and bits: one instruction each', () => {
  const g = build('unsigned', `
    export function lt(a: i32, b: i32): bool { return ltU(a, b); }
    export function cmp(a: i32): i32 { let n = 0; if (leU(a, 7)) n |= 1; if (gtU(a, 7)) n |= 2; if (geU(7, a)) n |= 4; return n; }
    export function div(a: i32, b: i32): i32 { return divU(a, b); }
    export function rem(a: i64, b: i64): i64 { return remU(a, b); }
    export function lt64(a: i64): bool { return ltU(a, 5); }
    export function bits(a: i32): i32 { return clz(a) * 10000 + ctz(a) * 100 + popcnt(a); }
    export function bits64(a: i64): i64 { return clz(a) * 10000 + ctz(a) * 100 + popcnt(a); }
    export function turn(a: i32, n: i32): i32 { return rotl(a, n) ^ rotr(a, 32 - n); }
    export function left(a: i32, n: i32): i32 { return rotl(a, n); }
    export function toF(a: i32): f64 { return f64U(a); }
    export function toF32(a: i64): f32 { return f32U(a); }
    export function toI(a: f64): i32 { return i32U(a); }
    export function wide(a: i32): i64 { return i64U(a); }
    export function low(a: i64): i32 { return i32U(a); }
    export function b32(a: f32): i32 { return f32Bits(a); }
    export function b64(a: f64): i64 { return f64Bits(a); }
    export function o32(a: i32): f32 { return f32OfBits(a); }
    export function o64(a: i64): f64 { return f64OfBits(a); }
    export function lit(): i32 { return f32Bits(1.5); }`);
  assert.deepEqual([g.lt(1, -1), g.lt(-1, 1), g.cmp(7), g.cmp(-1), g.cmp(3)], [1, 0, 5, 2, 5]);
  assert.equal(g.div(-2, 2), 0x7fffffff);
  assert.equal(BigInt.asUintN(64, g.rem(-1n, 10n)), 0xffffffffffffffffn % 10n);
  assert.equal(g.lt64(-1n), 0);
  assert.equal(g.bits(0x00f0), 24 * 10000 + 4 * 100 + 4);
  assert.equal(g.bits64(0x00f0n), 56n * 10000n + 404n);
  assert.deepEqual([g.turn(0x12345678, 8), g.left(0x12345678, 8)], [0, 0x34567812]);
  assert.deepEqual([g.toF(-1), g.toF32(-1n), g.toI(4294967295.5) >>> 0, g.toI(-3), g.wide(-1), g.low(-1n)], [4294967295, 2 ** 64, 4294967295, 0, 4294967295n, -1]);
  const v = new DataView(new ArrayBuffer(8));
  v.setFloat32(0, 0.1); assert.equal(g.b32(0.1), v.getInt32(0)); assert.equal(g.o32(g.b32(0.1)), Math.fround(0.1));
  v.setFloat64(0, -0.1); assert.equal(g.b64(-0.1), v.getBigInt64(0)); assert.equal(g.o64(g.b64(-0.1)), -0.1);
  assert.equal(g.lit(), 0x3fc00000);
  const wat = watOf('unsigned');
  for (const op of ['i32.lt_u', 'i64.rem_u', 'i64.lt_u', 'i64.clz', 'i32.rotr', 'f64.convert_i32_u', 'f32.convert_i64_u', 'i32.trunc_sat_f64_u', 'i64.extend_i32_u', 'i64.reinterpret_f64']) assert.ok(wat.includes(`(${op} `), op);
  refuses('u1', 'export function f(a: i32, b: i64): bool { return ltU(a, b); }', /u1\.\w+:1:\d+: ltU\(a, b\) takes two i32 or two i64/);
  refuses('u2', 'export function f(a: f64): f64 { return clz(a); }', /clz\(x\) takes an i32 or an i64/);
  refuses('u3', 'export function f(a: i32): i32 { return f32Bits(a); }', /i32 given where f32 is needed/);
  refuses('u4', 'export function f(a: f64): f32 { return f32U(a); }', /f32U\(x\) is for a whole number/);
  // a function of the file with such a name is that function
  assert.equal(build('own_clz', 'function clz(a: i32): i32 { return a + 1; }\nexport function f(a: i32): i32 { return clz(a); }').f(4), 5);
});

lang('Math is one instruction of f64 or f32; what needs a library is refused', () => {
  const g = build('math', `
    export function f(x: f64, y: f64): f64 { return Math.trunc(x) * 1000.0 + Math.ceil(y) * 100.0 + Math.copysign(3.0, x) + Math.max(x, 0); }
    export function s(x: f32, y: f32): f32 { return Math.sqrt(x) + Math.min(x, y) * 2 + Math.abs(Math.floor(y)); }
    export function third(x: f32): f32 { return x / 3; }
    export function nan(x: f64): bool { const n = NaN; return n != n && x < Infinity; }
    export function turn(): f64 { return 2.0 * Math.PI; }`);
  assert.equal(g.f(-2.7, 1.2), -2000 + 200 - 3 + 0);
  assert.equal(g.s(4, -1.5), 2 - 3 + 2);
  assert.equal(g.third(1), Math.fround(1 / 3));
  assert.deepEqual([g.nan(1), g.turn()], [1, 2 * Math.PI]);
  const wat = watOf('math');
  for (const op of ['f64.trunc', 'f64.copysign', 'f32.sqrt', 'f32.min', 'f32.abs', 'f32.floor']) assert.ok(wat.includes(`(${op} `), op);
  refuses('m1', 'export function f(x: f64): f64 { return Math.sin(x); }', /m1\.\w+:1:\d+: Math\.sin is not in the subset: Wasm has no instruction/);
  refuses('m2', 'export function f(x: f64, y: f32): f64 { return Math.max(x, y); }', /Math\.max of f64 and f32/);
  refuses('m3', 'export function f(x: i32): f64 { return Math.sqrt(x); }', /Math takes f64 or f32/);
});

lang('constants at the top and enums are folded at each use', () => {
  const { g } = { g: buildFiles('const', {
    [`const${SUBSET_EXT}`]: `import { WIDTH, Kind, table } from './const2';
      const HALF = WIDTH / 2, SEED = 0x9E3779B1, SIXTH: f64 = 1.0 / 6.0, BIG: i64 = 0x9E3779B1, NARROW: f32 = 0.1;
      const pages: i32 = 512, OFFSET = pages == 256 ? 0x100 : pages == 512 ? 0x140 : 0x1c0;
      const on = pages > 256 && !(HALF == 3);
      let start: f64 = SIXTH * 3.0; let bad: f64 = NaN;
      export function half(): i32 { return HALF + OFFSET; }
      export function seed(): i32 { return SEED; }
      export function big(): i64 { return BIG * 2; }
      export function sixth(): f64 { return SIXTH + start; }
      export function narrow(): f32 { return NARROW; }
      export function isBad(): bool { return bad != bad; }
      export function kind(k: Kind): i32 { return k == Kind.Blend ? Kind.All : table(k); }
      export function local(Kind: i32): i32 { const WIDTH = Kind; return WIDTH; }
      export function flag(): bool { return on; }`,
    [`const2${SUBSET_EXT}`]: `export const WIDTH = 32;
      export enum Kind { None, Mask, Blend = 1 << 4, After, All = Mask | Blend | WIDTH, Less = -1 }
      export function table(k: Kind): i32 { return k + Kind.After * 100 + Kind.Less; }` }, { entries: [`const${SUBSET_EXT}`] }) };
  assert.deepEqual([g.half(), g.seed(), g.big(), g.sixth(), g.narrow(), g.isBad()], [16 + 0x140, 0x9E3779B1 | 0, 0x9E3779B1n * 2n, 1 / 6 + (1 / 6) * 3, Math.fround(0.1), 1]);
  assert.deepEqual([g.kind(16), g.kind(1), g.local(9), g.flag()], [49, 1 + 1700 - 1, 9, 1]);
  assert.equal(watOf('const').match(/\(global /g).length, 2, 'only the two variables');
  refuses('c1', 'const A = B + 1;\nconst B = A;', CHECKED ? /./ : /is made of itself/);
  refuses('c2', 'function f(): i32 { return 1; }\nconst A: i32 = f();', /c2\.\w+:2:\d+: a constant is made of numbers written out, other constants and operators/);
  refuses('c3', 'enum E { A = 0.5 }', /0.5 is no i32/);
  refuses('c4', 'enum E { A = "a" }', /a constant is made of/);
  refuses('c5', 'const A: f64 = 1;\nconst B: i32 = A;', /f64 given where i32 is needed/);
  refuses('c6', 'const A = 1 / 0;', /a constant is made of/);
  refuses('c7', 'const A: i32 = 1;\nexport function f(): void { A = 2; }', CHECKED ? /./ : /A is a const/);
  refuses('c8', 'enum E { A }\nexport function f(): i32 { return E.B; }', CHECKED ? /does not exist/ : /E has no member B/);
});

lang('switch: a table when the cases lie close, else comparisons; cases run on into the next', () => {
  const g = build('switch', `
    const enum Op { Add, Sub, Mul, Neg = 5 }
    export function dense(op: i32, a: i32, b: i32): i32 {
      switch (op) { case Op.Add: return a + b; case Op.Sub: return a - b; case Op.Mul: { const c = a * b; return c; } case Op.Neg: return -a; default: return 99; }
    }
    export function sparse(x: i32): i32 {
      let n = 0;
      switch (x) { case 1000: n += 1; case -5: n += 10; break; default: n += 100; case 70000: n += 1000; }
      return n;
    }
    export function loop(n: i32): i32 {
      let s = 0;
      for (let i = 0; i < n; i++) { switch (i % 4) { case 0: continue; case 1: s += 1; break; case 2: if (i > 8) { s += 100; break; } s += 10; } s += 1000; }
      return s;
    }
    export function none(x: i32): i32 { let n = 0; switch (x) { case 7: n = 1; } switch (x) {} return n; }`);
  assert.deepEqual([0, 1, 2, 3, 5, 6, -1].map((op) => g.dense(op, 7, 3)), [10, 4, 21, 99, -7, 99, 99]);
  assert.deepEqual([1000, -5, 3, 70000].map(g.sparse), [11, 10, 1100, 1000]);
  let s = 0; for (let i = 0; i < 12; i++) { switch (i % 4) { case 0: continue; case 1: s += 1; break; case 2: if (i > 8) { s += 100; break; } s += 10; } s += 1000; }
  assert.equal(g.loop(12), s);
  assert.deepEqual([g.none(7), g.none(8)], [1, 0]);
  assert.equal(watOf('switch').match(/br_table/g).length, 1);
  refuses('s1', 'export function f(x: f64): void { switch (x) { case 1: } }', /switch is for an i32/);
  refuses('s2', 'export function f(x: i32, y: i32): void { switch (x) { case y: } }', /a constant is made of/);
  refuses('s3', 'export function f(x: i32): void { switch (x) { case 1: let a = 1; } }', /stands in braces/);
  refuses('s4', 'export function f(x: i32): void { switch (x) { case 1: break; case 1: } }', /the case 1 is there twice/);
  refuses('s5', 'export function f(x: i32): void { switch (x) { case 1: continue; } }', CHECKED ? /./ : /break and continue are for/);
});

lang('memory.copy and memory.fill; an offset may be a constant', () => {
  const memory = new WebAssembly.Memory({ initial: 1 }), other = new WebAssembly.Memory({ initial: 1 });
  const g = buildFiles('bulk', { [`bulk${SUBSET_EXT}`]: `
    ${outside('env', 'export const memory: Memory;', 'memory')}
    const AT = 8;
    export function fill(p: i32, v: i32, n: i32): void { memory_fill(p, v, n); }
    export function copy(to: i32, from: i32, n: i32): void { memory_copy(to, from, n); }
    export function at(p: i32): i32 { return load_u8(p, AT + 1); }` }, { imports: { env: { memory } } });
  const b = new Uint8Array(memory.buffer);
  g.fill(100, 0x1ff, 5); assert.deepEqual([...b.subarray(99, 106)], [0, 255, 255, 255, 255, 255, 0]);
  b[104] = 7; g.copy(102, 100, 5); assert.deepEqual([...b.subarray(100, 107)], [255, 255, 255, 255, 255, 255, 7]);
  assert.equal(g.at(97), 7);
  assert.match(watOf('bulk'), /\(i32\.load8_u offset=9 /);
  assert.throws(() => g.fill(65535, 0, 2), WebAssembly.RuntimeError);
  const two = buildFiles('bulk2', { [`bulk2${SUBSET_EXT}`]: `
    ${outside('env', 'export const memory: Memory; export const other: Memory;', 'memory, other')}

    export function out(to: i32, from: i32, n: i32): void { memory_copy(to, from, n, other, memory); }
    export function fill(): void { memory_fill(0, 3, 2, other); }` }, { imports: { env: { memory, other } }, passes: ['--enable-multimemory'] });
  two.out(10, 100, 7); two.fill();
  assert.deepEqual([...new Uint8Array(other.buffer).subarray(0, 18)], [3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 7, 0]);
  refuses('b1', 'export function f(): void { memory_fill(0, 0, 1); }', /no memory is imported/);
});

lang('a number or null: one i64, or a pair in one v128 for 64 bits, never boxed', () => {
  const g = buildFiles('maybe', { [`maybe${SUBSET_EXT}`]: `
    class Box<T> { held: T | null = null; readonly all: (T | null)[]; constructor(all: (T | null)[]) { this.all = all; } first(): T | null { return this.all[0]; } }
    class P { x: f64 | null = null; n: i32 | null = 3; readonly next: P | null; constructor(next: P | null) { this.next = next; } size(): i32 { return 5; } }
    let last: f64 | null = null;
    let seen: bool | null = true;
    function half(n: i32): i32 | null { return n % 2 === 0 ? n / 2 : null; }
    function or(a: i32 | null, b: i32 = 7): i32 { return a ?? b; }
    function same(a: f64 | null, b: f64 | null): bool { return a === b; }
    export function halves(n: i32): i32 { const h = half(n); if (h === null) return -1; const k = h; return h + k * 10; }
    export function zero(): i32 { return or(half(0)) * 100 + or(half(1)) * 10 + or(null, 2); }
    export function equal(): i32 { return (same(null, null) ? 1 : 0) + (same(0, null) ? 2 : 0) + (same(-0, 0) ? 4 : 0) + (same(NaN, NaN) ? 8 : 0) + (half(0) === 0 ? 16 : 0) + (half(1) === 0 ? 32 : 0); }
    export function fields(x: f64): f64 {
      const p = new P(new P(null)); let sum: f64 = 0;
      if (p.x === null) { sum += 1; p.x = x; }
      if (p.x !== null) { sum += p.x; p.x += 1; sum += p.x; }
      last = p.x; if (last !== null) sum += last;
      p.n = null; return sum * 1000 + f64(p.n ?? 4) + f64(p.next?.n ?? 9) + f64(p.next?.next?.n ?? 9) + f64(p.next?.next?.size() ?? 100);
    }
    export function boxes(): i32 { const b = new Box<i32>([null, 4]); const c = new Box<f64>(new Array<f64 | null>(2)); c.held = 2.5;
      return (b.first() === null ? 1 : 0) + b.all[1]! * 10 + (c.first() === null ? 100 : 0) + i32(c.held! * 2000); }
    export function sure(n: i32): i32 { return half(n)!; }
    export function flag(): i32 { let r = 0; if (seen !== null && seen) r = 1; seen = null; if (seen === null) r += 2; return r; }
    export function taken(n: i32): i32 { let m: i32 | null = null; const set = (v: i32 | null): void => { m = v; }; set(n); const got = m as i32 | null; return got === null ? -1 : got; }` }, { passes: ['--enable-simd'] });
  assert.deepEqual([g.halves(3), g.halves(6), g.zero(), g.equal(), g.flag(), g.taken(4)], [-1, 33, 72, 21, 3, 4]);
  assert.equal(g.fields(2), (1 + 2 + 3 + 3) * 1000 + 4 + 3 + 9 + 100);
  assert.equal(g.boxes(), 1 + 40 + 100 + 5000);
  assert.equal(g.sure(8), 4); assert.throws(() => g.sure(3), WebAssembly.RuntimeError);
  assert.doesNotMatch(watOf('maybe'), /struct \(field i64\)\)|i31/);
  // no number of 64 bits is taken for null, and none changes: also the NaN that an encoding in 64 bits would need
  const memory = new WebAssembly.Memory({ initial: 1 });
  const w = buildFiles('maybe64', { [`maybe64${SUBSET_EXT}`]: `
    ${outside('env', 'export const memory: Memory;', 'memory')}
    class P { a: f64 | null = null; b: i64 | null = null; }
    function f(at: i32): f64 | null { return at < 0 ? null : load_f64(at); }
    function n(at: i32): i64 | null { return at < 0 ? null : load_i64(at); }
    export function through(from: i32, to: i32): i32 {
      const p = new P(); p.a = f(from); p.b = n(from);
      if (p.a === null || p.b === null) return 0;
      store_f64(to, p.a); store_i64(to + 8, p.b); return p.b === n(from) ? 1 : 2; }
    export function nulls(): i32 { return (f(-1) === null ? 1 : 0) + (n(-1) === null ? 2 : 0) + (n(0) === null ? 4 : 0) + (n(-1) === n(0) ? 8 : 0) + (i32(n(-1) ?? i64(5)) === 5 ? 16 : 0); }` }, { imports: { env: { memory } }, passes: ['--enable-simd'] });
  const bits = new BigUint64Array(memory.buffer);
  for (const v of [0n, 0x7ffc6e756c6c0001n, 0xffffffffffffffffn, 0x7ff0000000000001n, 0x8000000000000000n, 1n]) {
    bits[0] = v;
    assert.deepEqual([w.through(0, 16), bits[2], bits[3]], [1, v, v]);
  }
  bits[0] = 0n;
  assert.equal(w.nulls(), 1 + 2 + 16);
  refuses('mb1', `${outside('js', 'export function f(x: f64 | null): void;', 'f')} export function g(): void { f(1); }`, /takes numbers/);
});

lang('typeId<T>(): the number of a class, one for each copy of a generic', () => {
  const g = buildFiles('ids', { [`ids${SUBSET_EXT}`]: `
    @open class A extends VObject { } @open class B extends A { } class Box<T> { v: T; constructor(v: T) { this.v = v; } }
    export function ids(): i32 { return (typeId<A>() === typeId<A>() ? 1 : 0) + (typeId<A>() === typeId<B>() ? 2 : 0) + (typeId<Box<i32>>() === typeId<Box<f64>>() ? 4 : 0) + (typeId<Box<i32>>() === typeId<Box<i32>>() ? 8 : 0); }
    export function used(): i32 { return new Box<i32>(1).v + i32(new Box<f64>(2).v) + (new B() instanceof A ? 1 : 0); }` });
  assert.deepEqual([g.ids(), g.used()], [9, 4]);
});

lang('--names: typeId<T>() is the place of the name of T in the list, also of two classes that are one Wasm type', () => {
  const g = buildFiles('id-names', { [`id-names${SUBSET_EXT}`]: `
    class A { v: i32 = 0; } class B { v: i32 = 0; } class Box<T> { v: T; constructor(v: T) { this.v = v; } }
    export function id(n: i32): i32 { return n == 0 ? typeId<A>() : n == 1 ? typeId<B>() : n == 2 ? typeId<Box<i32>>() : n == 3 ? typeId<f64>() : typeId<unknown>(); }
    export function used(): i32 { return new A().v + new B().v + new Box<i32>(1).v; }` }, { args: ['--names', resolve(OUT, 'id-names.json')] });
  const names = JSON.parse(readFileSync(resolve(OUT, 'id-names.json'), 'utf8'));
  assert.deepEqual([0, 1, 2, 3, 4].map((n) => names[g.id(n)]), ['A', 'B', 'Box<i32>', 'f64', 'unknown']);
});

lang('finally runs on every way out; is<C>(x) asks for a copy of a generic', () => {
  const g = buildFiles('final', { [`final${SUBSET_EXT}`]: `
    class Bad { readonly n: i32; constructor(n: i32) { this.n = n; } }
    class Box<T> { v: T; constructor(v: T) { this.v = v; } }
    let log: i32 = 0;
    function inner(n: i32): i32 {
      const x = 1;
      for (let i = 0; i < 3; i++) {
        try {
          const x = 7;
          if (n == 0) return x + log * 0;
          if (n == 1 && i == 0) continue;
          if (n == 2) break;
          if (n == 3) throw new Bad(i);
        } catch (e) {
          if (e instanceof Bad && i == 1) return 50;
          if (e instanceof Bad) log += 100;
        } finally { log = log * 2 + x; }
      }
      return log;
    }
    function only(n: i32): i32 { try { if (n > 0) throw new Bad(n); return 1; } finally { log += 5; } }
    export function run(n: i32): i32 { log = 0; const r = inner(n); return r * 1000 + log; }
    export function out(n: i32): i32 { log = 0; let r = 0; try { r = only(n); } catch (e) { r = e instanceof Bad ? e.n : -1; } return r * 1000 + log; }
    function kind(x: unknown): i32 { return is<Box<i32>>(x) ? (x as Box<i32>).v : is<Box<f64>>(x) ? 2 : is<i32[]>(x) ? (x as i32[]).length : 0; }
    export function kinds(): i32 { return kind(new Box<i32>(6)) * 1000 + kind(new Box<f64>(1)) * 100 + kind(new Array<i32>(4)) * 10 + kind(null); }` });
  assert.deepEqual([0, 1, 2, 3].map((n) => g.run(n)), [7001, 7007, 1001, 50403]);
  assert.deepEqual([g.out(0), g.out(9), g.kinds()], [1005, 9005, 6240]);
});

lang('getters and setters of an interface', () => {
  const g = buildFiles('faces', { [`faces${SUBSET_EXT}`]: `
    interface Row { get next(): Row | null; set next(r: Row | null); get bytes(): i32; fill(n: i32): void; }
    interface Named extends Row { get name(): string; }
    @open class A extends VObject implements Row { next$: Row | null = null; n: i32; constructor(n: i32) { super(); this.n = n; } get next(): Row | null { return this.next$; } set next(r: Row | null) { this.next$ = r; } @open get bytes(): i32 { return this.n; } fill(n: i32): void { this.n += n; } }
    @open class B extends A implements Named { get name(): string { return "abc"; } override get bytes(): i32 { return this.n * 2; } }
    function sum(r: Row | null): i32 { let n = 0; for (let a = r; a !== null; a = a.next) n = n * 100 + a.bytes; return n; }
    function named(n: Named): i32 { return n.name.length + n.bytes; }
    export function run(): i32 { const a: Row = new A(3), b: Row = new B(4); a.next = b; b.fill(1); return sum(a) * 100 + named(b as B); }` });
  assert.equal(g.run(), 31013);
});

lang('is<I>(x): whether an object implements an interface', () => {
  const g = buildFiles('isface', { [`isface${SUBSET_EXT}`]: `
    interface Tick { tick(): i32; }
    interface Other { other(): i32; }
    @open class Base extends VObject { n: i32 = 1; }
    @open class A extends Base implements Tick { tick(): i32 { return 7; } }
    @open class B extends Base implements Other { other(): i32 { return 9; } }
    class C extends Base { }
    class Free { x: f64 = 0; }
    function ask(b: Base): i32 { return is<Tick>(b) ? (b as unknown as Tick).tick() : b.n; }
    function any(x: unknown): i32 { return is<Tick>(x) ? 1 : 0; }
    export function run(): i32 { return ask(new A()) * 1000 + ask(new B()) * 100 + ask(new C()) * 10 + any(new Free()) + any(new A()); }` });
  assert.equal(g.run(), 7111);
});

lang('a generic of two types, ObjMap of the std', () => {
  const g = buildFiles('pairs', { [`pairs${SUBSET_EXT}`]: `
    import { ObjMap } from './lang/std/obj_map';
    class Key { n: i32; constructor(n: i32) { this.n = n; } }
    class Pair<A, B> { a: A; b: B; constructor(a: A, b: B) { this.a = a; this.b = b; } }
    export function run(): i32 {
      const m = new ObjMap<Key, i32>(), a = new Key(1), b = new Key(1), p = new Pair<Key, i32>(a, 5);
      m.set(a, 10); m.set(b, 20); m.set(a, 30);
      const was = m.length; m.remove(b);
      return m.get(p.a, -1) * 100 + was * 10 + (m.has(b) ? 9 : m.length) + p.b * 10000;
    }`, [`lang/std/obj_map${SUBSET_EXT}`]: readFileSync(resolve(STD, `obj_map${SUBSET_EXT}`), 'utf8') });
  assert.equal(g.run(), 53021);
});

lang('a condition of constants: the side that is not taken is not in the module', () => {
  const files = (dev) => ({ [`setting${SUBSET_EXT}`]: `
    import { DEV } from './settings';
    ${outside('env', 'export function said(n: i32): void;', 'said')}
    const LOUD: bool = DEV && true;
    function told(n: i32): i32 { said(n); return n; }
    export function run(x: i32): i32 {
      if (LOUD) { return told(x); }
      const y: i32 = DEV ? told(1) : 2;
      if (!DEV && x > 5 || DEV) return y * 100;
      if (DEV || x > 3) return 7; else return y;
    }`, [`settings${SUBSET_EXT}`]: `export const DEV: bool = ${dev};` });
  const g = buildFiles('setting', files(false), { imports: { env: { said() {} } } });
  assert.deepEqual([g.run(6), g.run(4), g.run(1)], [200, 7, 2]);
  assert.ok(!/call \$told/.test(readFileSync(resolve(OUT, 'setting.wat'), 'utf8')));
});

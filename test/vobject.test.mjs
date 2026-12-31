// VObject (../compiler/src/vobject.rs, ../docs/language.md): a class has a table of methods only when it says so.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, CHECKED, OUT, SUBSET_EXT, build, lang, refuses, watOf } from './helpers.mjs';

lang('a class that does not extend VObject is a struct of its fields: no table, methods by name, a subclass adds fields', () => {
  const g = build('vo-plain', `@open class A { x: i32 = 1; get(): i32 { return this.x; } }
    class B extends A { y: i32 = 2; sum(): i32 { return this.get() + this.y; } }
    export function f(): i32 { const a: A = new B(); return (a instanceof B ? a.sum() : 0) + a.get(); }`);
  assert.equal(g.f(), 4);
  const wat = watOf('vo-plain');
  assert.ok(!/VObject|\$vt|vtable|call_ref/.test(wat));
  assert.match(wat, /\(type \$A \(sub \(struct \(field \$x \(mut i32\)\)\)\)\)/);
  assert.match(wat, /\(type \$B \(sub final \$A \(struct \(field \$x \(mut i32\)\) \(field \$y \(mut i32\)\)\)\)\)/);
});

lang('under VObject: $vt is the first field of $VObject; a method that nothing overrides is called by name', () => {
  const g = build('vo-under', `@open class A extends VObject { x: i32 = 1; @open get(): i32 { return this.x; } own(): i32 { return 5; } }
    class B extends A { override get(): i32 { return 40; } }
    function of(a: A): i32 { return a.get() + a.own(); }
    export function f(): i32 { return of(new A()) + of(new B()); }`);
  assert.equal(g.f(), 51);
  const wat = watOf('vo-under');
  assert.match(wat, /\(type \$VObject \(sub \(struct \(field \$vt \(ref \$VObject\.vt\)\)\)\)\)/);
  assert.match(wat, /\(type \$A \(sub \$VObject \(struct \(field \$vt \(ref \$A\.vt\)\) \(field \$x/);
  const of = /\(func \$of [^]*?(?=\n\(func|\n\)\s*$)/.exec(wat)[0];
  assert.match(of, /call_ref \$method\.\d+\.t .*\(struct\.get \$A\.vt \$get /);
  assert.match(of, /\(call \$A\.own /);
});

lang('what needs the table is refused on a plain class, and override is said where a base has the method, and only there', () => {
  const tsc = (re) => (CHECKED ? /./ : re);
  refuses('vo1', '@open class A { m(): i32 { return 1; } }\nclass B extends A { override m(): i32 { return 2; } }', /B\.m overrides A\.m: that needs the table of methods\. Extend VObject to do it: class A extends VObject/);
  refuses('vo2', 'interface I { m(): i32 }\n@open class A implements I { m(): i32 { return 1; } }', /A implements I: .*class A extends VObject/);
  refuses('vo3', '@open class A extends VObject { m(): i32 { return 1; } }\nclass B extends A { m(): i32 { return 2; } }', tsc(/B\.m is a method of a base too: it says override/));
  refuses('vo4', '@open class A extends VObject { override m(): i32 { return 1; } }', tsc(/A\.m says override, and no base of A has a m/));
  refuses('vo5', '@open class A extends VObject { x: i32; constructor() { this.x = 1; } }', tsc(/its constructor calls super\(\) first/));
});

lang('wtsc vobject --write: extends VObject, override and super() where they are missing, and nowhere else', () => {
  const at = resolve(OUT, `vo-fix${SUBSET_EXT}`);
  writeFileSync(at, `interface I { m(): i32 }
@open class Plain { x: i32 = 0; get(): i32 { return this.x; } }
class More extends Plain { y: i32 = 0; }
@open class A<T> { v: T; constructor(v: T) { this.v = v; } m(): i32 { return 1; } }
class B extends A<i32> { m(): i32 { return 2; } }
class C implements I { m(): i32 { return 3; } }
export function f(): i32 { return new B(1).m() + new C().m() + new More().get(); }
`);
  const r = spawnSync(BIN, ['vobject', '--write', at], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const now = readFileSync(at, 'utf8');
  assert.match(now, /@open class Plain \{/);
  assert.match(now, /class More extends Plain \{/);
  assert.match(now, /@open class A<T> extends VObject \{ v: T; constructor\(v: T\) \{ super\(\); this\.v = v; \}/);
  assert.match(now, /class B extends A<i32> \{ override m\(\)/);
  assert.match(now, /class C extends VObject implements I \{ m\(\)/);
  assert.equal(spawnSync(BIN, ['vobject', at], { encoding: 'utf8' }).stdout, '', 'nothing is left');
  // the method that B overrides: wtsc open writes its mark
  assert.equal(spawnSync(BIN, ['open', '--write', at], { encoding: 'utf8' }).status, 0);
  assert.match(readFileSync(at, 'utf8'), /this\.v = v; \} @open m\(\)/);
  assert.equal(spawnSync(BIN, ['open', at], { encoding: 'utf8' }).stdout, '');
  assert.equal(spawnSync(BIN, ['build', at, '-o', resolve(OUT, 'vo-fix.wat')], { encoding: 'utf8' }).status, 0);
});

lang('wtsc vobject, then wtsc open: sources that say none of it (what a converter writes) end as sources that build', () => {
  const at = resolve(OUT, `vo-bare${SUBSET_EXT}`);
  writeFileSync(at, `class A { m(): i32 { return 1; } }
class B extends A { m(): i32 { return 2; } }
export function f(): i32 { return new B().m(); }
`);
  for (const command of ['vobject', 'open']) { const r = spawnSync(BIN, [command, '--write', at], { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); }
  assert.match(readFileSync(at, 'utf8'), /@open class A extends VObject \{ @open m\(\).*\nclass B extends A \{ override m\(\)/);
  assert.equal(spawnSync(BIN, ['build', at, '-o', resolve(OUT, 'vo-bare.wat')], { encoding: 'utf8' }).status, 0);
});

lang('a method is a place of the table where it says @open, and only there', () => {
  const g = build('vo-open', `@open class A extends VObject { @open a(): i32 { return 1; } b(): i32 { return 2; } @open get c(): i32 { return 3; } }
    @open class B extends A { override a(): i32 { return 10; } }
    class C extends B { override a(): i32 { return super.a() + 1; } override get c(): i32 { return 30; } }
    function all(o: A): i32 { return o.a() * 100 + o.b() * 10 + o.c; }
    export function f(k: i32): i32 { return all(k == 0 ? new A() : k == 1 ? new B() : new C()); }`);
  assert.deepEqual([g.f(0), g.f(1), g.f(2)], [123, 1023, 1150]);
  const wat = watOf('vo-open');
  assert.match(wat, /\(type \$A\.vt \(sub \$VObject\.vt \(struct \(field \$it \(ref null struct\)\) \(field \$a [^\n]*\(field \$get:c /);
  assert.match(wat, /\(call \$A\.b /);
  const last = CHECKED ? /./ : undefined;
  refuses('vo-o1', '@open class A extends VObject { m(): i32 { return 1; } }\nclass B extends A { override m(): i32 { return 2; } }', /2:\d+: A\.m is not open: write @open m\(\.\.\) there/);
  refuses('vo-o2', 'class A extends VObject { @open m(): i32 { return 1; } }', /A\.m is open and A is not: write @open class A/);
  refuses('vo-o3', '@open class A { @open m(): i32 { return 1; } }', /A\.m is open: that needs the table of methods/);
  refuses('vo-o4', '@open class A extends VObject { @open m(): i32 { return 1; } }\n@open class B extends A { @open override m(): i32 { return 2; } }', /an override \(open already\)/);
  refuses('vo-o5', '@open class A extends VObject { @open static m(): i32 { return 1; } }', last ?? /not for a static/);
  refuses('vo-o6', '@open class A extends VObject { @open x: i32 = 1; }', last ?? /a field is not overridden/);
  refuses('vo-o7', 'class P { }\ninterface I { m(): P | null }\n@open class A extends VObject { @open m(): P { return new P(); } }\nclass B extends A implements I { }', /A\.m is open and never gives null, I\.m may/);
});

lang('a call through an interface: by name where one function answers, a trap where none does, else through $it', () => {
  const source = `interface One { one(x: i32): i32; }
    interface Two { two(): i32; get size(): i32; }
    interface None { none(x: i32): i32; }
    let n: i32 = 0;
    function count(): i32 { n += 1; return n; }
    @open class A extends VObject implements One, Two { one(x: i32): i32 { return x + 1; } @open two(): i32 { return 2; } get size(): i32 { return 7; } }
    class B extends A { override two(): i32 { return 20; } }
    class Bare extends VObject { v: i32 = 5; }
    let none: None | null = null;
    export function one(k: i32): i32 { const o: One = k == 0 ? new A() : new B(); return o.one(k); }
    export function two(k: i32): i32 { const o: Two = k == 0 ? new A() : new B(); return o.two() + o.size; }
    export function never(): i32 { const o = none; return o === null ? -1 : o.none(count()); }
    export function tests(k: i32): i32 { const o: unknown = k == 0 ? new A() : k == 1 ? new Bare() : null; return (is<Two>(o) ? 1 : 0) + (is<None>(o) ? 2 : 0); }`;
  for (const [name, passes] of [['it', []], ['it-o', ['-O2']]]) {
    const g = build(name, source, passes);
    assert.deepEqual([g.one(0), g.one(1), g.two(0), g.two(1), g.never(), g.tests(0), g.tests(1), g.tests(2)], [1, 2, 9, 27, -1, 1, 0, 0]);
  }
  const wat = watOf('it'), of = (f) => new RegExp(`\\(func \\$${f} [^]*?(?=\\n\\(func|$)`).exec(wat)[0];
  assert.match(of('one'), /\(call \$A\.one /);
  assert.doesNotMatch(of('one'), /call_ref/);
  assert.match(of('two'), /call_ref[^]*\$VObject\.it \$Two\.two [^]*\(call \$A\.get:size /);
  assert.match(of('never'), /\(call_ref \$method\.\d+\.t [^]*\(ref\.null nofunc\)\)/);
  // no object is made of the one class that answers: its functions are not named
  const gone = watOf((build('it-gone', 'interface I { m(): i32 }\nclass A extends VObject implements I { m(): i32 { return 1; } }\nclass Kept { i: I | null = null; }\nfunction never(): I { return new A(); }\nexport function f(): i32 { const i = new Kept().i; return i === null ? 5 : i.m(); }'), 'it-gone'));
  assert.match(gone, /\(ref\.null nofunc\)/);
  assert.doesNotMatch(gone, /\(call \$A\.m |;one:|;end:/);
  assert.match(wat, /\(global \$Bare\.vtable \(ref \$Bare\.vt\) \(struct\.new \$Bare\.vt \(ref\.null none\)\)\)/, 'a class without an interface holds one null');
});

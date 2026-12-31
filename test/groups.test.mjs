// The type section: minimal recursion groups in a canonical order, so that classes of the same composition are one Wasm type in
// every module, whatever their names (compiler/src/groups.rs, docs/module.md "Which types are the same in every module").
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { G, OPT, OUT, STRINGS, build, buildFiles, opt, refuses, lang, watOf, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
const groups = (wat) => [...wat.matchAll(/^\(rec\n([^]*?)\n\)$/gm)].map((m) => m[1].match(/\(type (\$\S+)/g).map((t) => t.slice(6)));

lang('a type that does not reach itself stands without rec; a ring of types is one group, after what it refers to', () => {
  const g = build('minimal', `
    class Leaf { v: i32 = 3; }
    class Pair { a: Leaf = new Leaf(); b: f64 = 0.5; }
    class Node { v: i32 = 0; next: Node | null = null; leaf: Leaf = new Leaf(); }
    class Odd { n: f64 = 0; even: Even | null = null; }
    class Even { n: i32 = 0; odd: Odd | null = null; }
    @open class A { x: i32 = 1; } class B extends A { }
    export function run(): i32 { const n = new Node(); n.next = new Node(); const e = new Even(); e.odd = new Odd(); const p = new Pair();
      const a: A = new B(); return n.next!.leaf.v + p.a.v + (e.odd!.even === null ? 10 : 0) + (a instanceof B ? 100 : 0) + (new A() instanceof B ? 1000 : 0); }`);
  assert.equal(g.run(), 116);
  const wat = watOf('minimal');
  assert.deepEqual(groups(wat).map((m) => m.sort()), [['$Node'], ['$Even', '$Odd']]);
  for (const alone of ['Leaf', 'Pair', 'A', 'B']) assert.match(wat, new RegExp(`^\\(type \\$${alone} `, 'm'), alone);
  assert.ok(wat.indexOf('(type $Leaf ') < wat.indexOf('(type $Pair ') && wat.indexOf('(type $Leaf ') < wat.indexOf('(type $Node '), 'what is referred to comes first');
  assert.match(wat, /\(type \$A \(sub \(struct \(field \$x \(mut i32\)\)\)\)\)\n\(type \$B \(sub final \$A \(struct \(field \$x \(mut i32\)\)\)\)\)/, 'B extends A with no field of its own: another type, by its supertype');
});

lang('the order in a group is from the structure: the same classes under other names, declared in another order, give the same group', () => {
  const one = `class Odd { n: f64 = 0; even: Even | null = null; }\nclass Even { n: i32 = 0; odd: Odd | null = null; mid: Mid | null = null; }\nclass Mid { e: Even | null = null; o: Odd | null = null; }\n`;
  const two = `class M { first: P | null = null; second: Q | null = null; }\nclass P { count: i32 = 0; q: Q | null = null; m: M | null = null; }\nclass Q { count: f64 = 0; p: P | null = null; }\n`;
  build('order1', `${one}export function run(): i32 { const e = new Even(); e.mid = new Mid(); e.odd = new Odd(); return 1; }`);
  build('order2', `${two}export function run(): i32 { const e = new P(); e.m = new M(); e.q = new Q(); return 1; }`);
  const shape = (name) => /^\(rec\n([^]*?)\n\)$/m.exec(watOf(name))[1].split('\n').map((l) => /\(struct (.*)\)\)\)$/.exec(l)[1].replace(/\(field \$\w+ /g, '(field ').replace(/\$\w+/g, '$'));
  assert.deepEqual(shape('order1'), shape('order2'));
  const names = (name) => groups(watOf(name))[0];
  const to = { $Even: '$P', $Odd: '$Q', $Mid: '$M' };
  assert.deepEqual(names('order1').map((n) => to[n]), names('order2'));
});

lang('two classes of the same composition are one Wasm type: typeId is not the same, and a test that would have to tell them apart is refused', () => {
  const two = 'class Meters { v: f64 = 0; }\nclass Seconds { v: f64 = 0; }\nclass Other { v: f64 = 0; w: i32 = 0; }\n';
  const g = build('twins', `${two}
    export function ids(): i32 { return (typeId<Meters>() === typeId<Seconds>() ? 1 : 0) + (typeId<Meters>() === typeId<Other>() ? 2 : 0); }
    function known(m: Meters): bool { return m instanceof Meters; }
    function other(x: unknown): bool { return x instanceof Other; }
    export function run(): i32 { return (known(new Meters()) ? 1 : 0) + (other(new Seconds()) ? 2 : 0) + (other(new Other()) ? 4 : 0); }`);
  assert.deepEqual([g.ids(), g.run()], [0, 5]);
  const apart = /Meters and Seconds have the same composition and are one type: they cannot be told apart at run time; write @distinct class Meters, or use a tag field/;
  refuses('twins1', `${two}export function f(x: unknown): bool { return x instanceof Meters; }`, apart);
  refuses('twins2', `${two}export function f(x: unknown): f64 { return (x as Meters).v; }`, apart);
  refuses('twins3', `${two}export function f(x: unknown): bool { return is<Meters>(x); }`, apart);
  refuses('twins4', `${two}export function f(): i32 { try { throw new Seconds(); } catch (e) { if (e instanceof Meters) return 1; } return 0; }`, apart);
  // under a base both extend, and by an interface both implement
  const based = '@open class Unit extends VObject { }\nclass Meters extends Unit { v: f64 = 0; }\nclass Seconds extends Unit { v: f64 = 0; }\n';
  refuses('twins5', `${based}export function f(u: Unit): bool { return u instanceof Meters; }`, apart);
  refuses('twins6', `${based}export function f(u: Unit): f64 { return (u as Meters).v; }`, apart);
  const faced = 'interface Has { get(): f64; }\nclass Meters extends VObject implements Has { v: f64 = 0; get(): f64 { return this.v; } }\nclass Seconds extends VObject implements Has { v: f64 = 0; get(): f64 { return this.v; } }\n';
  refuses('twins7', `${faced}export function f(h: Has): bool { return h instanceof Meters; }`, apart);
  // a tag field tells them apart: the types differ no more
  const tagged = based.replace('class Seconds extends Unit { v: f64 = 0; }', 'class Seconds extends Unit { v: f64 = 0; readonly seconds: bool = true; }');
  assert.equal(build('twins8', `${tagged}function f(u: Unit): bool { return u instanceof Meters; }\nexport function run(): i32 { return (f(new Meters()) ? 1 : 0) + (f(new Seconds()) ? 2 : 0); }`).run(), 1);
  // in the source they stay two types
  refuses('twins9', `${two}export function f(): Meters { return new Seconds(); }`, /Seconds|Meters/);
});

lang('@distinct class: a type of its own beside a class of the same composition, in objects that are no larger, and the same in another module', () => {
  const two = '@distinct class Meters { v: f64 = 0; }\nclass Seconds { v: f64 = 0; }\n@open @distinct class Node { next: Node | null = null; }\n@open class Knot { next: Knot | null = null; }\n@distinct class Up extends Node { }\nclass Down extends Node { }\nclass Box<T> { v: T; constructor(v: T) { this.v = v; } }\n';
  const run = `function m(x: unknown): i32 { return x instanceof Meters ? 1 : 0; }
function n(x: unknown): i32 { return (x instanceof Node ? 1 : 0) + (x instanceof Knot ? 2 : 0) + (x instanceof Up ? 4 : 0) + (x instanceof Down ? 8 : 0); }
export function run(): i32 { return m(new Meters()) + m(new Seconds()) * 10; }
export function rings(): i32 { return n(new Node()) + n(new Knot()) * 16 + n(new Up()) * 256 + n(new Down()) * 4096; }
export function ids(): bool { return typeId<Meters>() === typeId<Seconds>(); }
export function boxed(): i32 { const b: unknown = new Box<Meters>(new Meters()); const c: unknown = new Box<Seconds>(new Seconds()); return (is<Box<Meters>>(b) ? 1 : 0) + (is<Box<Meters>>(c) ? 2 : 0); }`;
  for (const passes of [[], ['-O2']]) {
    const g = build('distinct', two + run, passes);
    assert.deepEqual([g.run(), g.rings(), g.ids(), g.boxed()], [1, 1 + 2 * 16 + 5 * 256 + 9 * 4096, 0, 1]);
  }
  assert.match(watOf('distinct'), /\(type \$Meters \(sub final \(struct \(field \$v \(mut f64\)\)\)\)\)/, 'no field more');
  // another module that says the same: one type; one that says it of another name, or not at all: another
  const a = buildFiles('di-a', { [`a${E}`]: 'export @distinct class Meters { v: f64 = 7.0; }\nexport function make(): unknown { return new Meters(); }' });
  const b = (name, source) => buildFiles(name, { [`b${E}`]: `${source}\nimport './a.d';\nimport { make } from 'a';\nexport function run(): f64 { const x = make(); return x instanceof M ? x.v : -1.0; }`.replace(/\bM\b/g, /class (\w+)/.exec(source)[1]), [`a.d${E}`]: 'declare module "a" { export function make(): unknown; }' }, { imports: { a } }).run();
  assert.deepEqual([b('di-b', '@distinct class Meters { v: f64 = 0; }'), b('di-c', '@distinct class Feet { v: f64 = 0; }'), b('di-d', 'class Meters { v: f64 = 0; }')], [7, -1, -1]);
  refuses('distinct1', '@distinct function f(): i32 { return 1; }', /@distinct is for a class|Decorators are not valid here/);
  refuses('distinct2', 'class A { @distinct m(): i32 { return 1; } }\nexport function f(): i32 { return new A().m(); }', /@distinct is for a class/);
  refuses('distinct3', 'const heap = new Memory(1);\n@distinct @view(4) class V { @at(0) x!: i32; }\nexport function f(p: i32): i32 { return view<V>(p).x; }', /a view is an address/);
});

// Two modules built one by one. Each has its own classes, under its own names; no --wasm, and no file that both read.
const A = {
  [`a${E}`]: `import { Node, Even, Odd } from './na';
export function cons(v: i32, next: Node | null): Node { const n = new Node(); n.v = v; n.next = next; return n; }
export function sum(n: Node | null): i32 { let s = 0; while (n !== null) { s += n.v; n = n.next; } return s; }
export function even(n: i32): Even { const e = new Even(); e.n = n; const o = new Odd(); o.n = 0.5; o.even = e; e.odd = o; return e; }
export function half(e: Even): f64 { return e.odd === null ? 0.0 : e.odd!.n; }
`,
  [`na${E}`]: `export class Node { v: i32 = 0; next: Node | null = null; }
export class Even { n: i32 = 0; odd: Odd | null = null; }
export class Odd { n: f64 = 0; even: Even | null = null; }
`,
};
const DECLARED = `declare module "a" {
  export function cons(v: i32, next: import('./nb').Link | null): import('./nb').Link;
  export function sum(n: import('./nb').Link | null): i32;
  export function even(n: i32): import('./nb').Level;
  export function half(e: import('./nb').Level): f64;
}
`;
const B = {
  [`b${E}`]: `import { Link, Level, Uneven } from './nb';
import './a.d';
import { cons, sum, even, half } from 'a';
export function run(): i32 { const mine = new Link(); mine.value = 5; const l = cons(1, cons(2, mine)); return sum(l) * 10 + l.tail!.value; }
export function two(): i32 { const e = even(4); const mine = new Level(); const u = new Uneven(); u.count = 2.5; mine.other = u;
  return e.count * 1000 + i32(e.other!.count * 20.0) + i32(half(mine) * 2.0) + (e.other!.pair === e ? 100000 : 0); }
`,
  // the same classes: other names, other names of fields, the ring declared the other way round
  [`nb${E}`]: `export class Uneven { count: f64 = 0; pair: Level | null = null; }
export class Link { value: i32 = 0; tail: Link | null = null; }
export class Level { count: i32 = 0; other: Uneven | null = null; }
`,
  [`a.d${E}`]: DECLARED,
};
const shared = (name) => ['--shared', resolve(OUT, name, `na${E}`)];
const merged = (name, first, second) => {
  const merge = resolve(dirname(OPT), `wasm-merge${OPT.endsWith('.exe') ? '.exe' : ''}`), to = resolve(OUT, `${name}.wasm`);
  const r = spawnSync(merge, [resolve(OUT, `${first}.wasm`), 'a', resolve(OUT, `${second}.wasm`), 'b', '-o', to, ...G, '--enable-multimemory'], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const module = new WebAssembly.Module(readFileSync(to), STRINGS);
  assert.deepEqual(WebAssembly.Module.imports(module).filter((i) => i.module === 'a'), []);
  opt([to, ...G, '--enable-multimemory', '-S', '-o', resolve(OUT, `${name}.wat`)]);
  return new WebAssembly.Instance(module, {}).exports;
};

lang('two modules that declare the same classes under other names exchange their objects, with no --wasm and no cast', () => {
  for (const passes of [[], ['-O2']]) {
    const a = buildFiles('gr-a', A, { args: shared('gr-a'), passes });
    const b = buildFiles('gr-b', B, { imports: { a }, passes });
    assert.deepEqual([b.run(), b.two()], [82, 104015]);
  }
  buildFiles('gr-a', A, { args: shared('gr-a') }); buildFiles('gr-b', B, { imports: { a: buildFiles('gr-a0', A, { args: shared('gr-a0') }) } });
  assert.doesNotMatch(/\(func \$run [^]*?(?=\n\(func |$)/.exec(watOf('gr-b'))[0], /ref\.cast|ref\.test/);
  const m = merged('gr-merged', 'gr-a', 'gr-b');
  assert.deepEqual([m.run(), m.two()], [82, 104015]);
  // merged: one list node, one ring of two
  const structs = watOf('gr-merged').match(/\(type \$\S+ (?:\(sub (?:final )?)?\(struct/g) ?? [];
  assert.equal(structs.length, 3, structs.join(''));
});

lang('a type written by hand in WAT is the same type as the class of that composition', () => {
  writeFileSync(resolve(OUT, 'hand.wat'), `(module
  (rec (type $cell (struct (field (mut i32)) (field (mut (ref null $cell))))))
  (func (export "cons") (param i32 (ref null $cell)) (result (ref $cell)) (struct.new $cell (local.get 0) (local.get 1)))
  (func (export "sum") (param $n (ref null $cell)) (result i32) (local $s i32)
    (block $out (loop $next (br_if $out (ref.is_null (local.get $n)))
      (local.set $s (i32.add (local.get $s) (struct.get $cell 0 (local.get $n)))) (local.set $n (struct.get $cell 1 (local.get $n))) (br $next)))
    (local.get $s))
  (func (export "even") (param i32) (result i32) (local.get 0))
  (func (export "half") (param i32) (result i32) (local.get 0)))\n`);
  opt([resolve(OUT, 'hand.wat'), ...G, '-o', resolve(OUT, 'hand.wasm')]);
  const a = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, 'hand.wasm')))).exports;
  const files = { [`b${E}`]: B[`b${E}`].replace(', even, half', '').replace(/export function two[^]*$/, ''), [`nb${E}`]: B[`nb${E}`], [`a.d${E}`]: DECLARED.replace(/  export function (even|half).*\n/g, '') };
  assert.equal(buildFiles('gr-hand', files, { imports: { a } }).run(), 82);
});

lang('open or final is part of the type: a module that keeps its class final does not link with one that has it open', () => {
  // a says nothing: final. b says @open of its list node: another type, and the import of cons does not fit
  const open = (files, n, name) => ({ ...files, [`${n}${E}`]: files[`${n}${E}`].replace(`export class ${name} `, `export @open class ${name} `) });
  const a = buildFiles('gr-final', A);
  assert.match(watOf('gr-final'), /\(type \$Node \(sub final \(struct/);
  assert.throws(() => buildFiles('gr-open', open(B, 'nb', 'Link'), { imports: { a } }), WebAssembly.LinkError);
  // both say @open: one type again
  const a2 = buildFiles('gr-open-a', open(A, 'na', 'Node'));
  assert.match(watOf('gr-open-a'), /\(type \$Node \(sub \(struct/);
  assert.equal(buildFiles('gr-open-b', open(B, 'nb', 'Link'), { imports: { a: a2 } }).run(), 82);
  assert.throws(() => buildFiles('gr-open-c', B, { imports: { a: a2 } }), WebAssembly.LinkError);
  refuses('gr-shut', 'class Base { x: i32 = 0; }\nclass More extends Base { y: i32 = 0; }\nexport function f(): i32 { return new More().y; }', /Base is not open: write @open class Base/);
});

lang('a ring whose members cannot be told apart by structure: their order is the order they are declared in, and the other order does not link', () => {
  const ring = (first, second) => `export class ${first} { n: i32 = 0; to: ${second} | null = null; }\nexport class ${second} { n: i32 = 0; to: ${first} | null = null; }\n`;
  const a = { [`a${E}`]: "import { Ping, Pong } from './na';\nexport function ping(): Ping { const p = new Ping(); p.n = 7; return p; }\nexport function pong(p: Pong): i32 { return p.n; }\n", [`na${E}`]: ring('Ping', 'Pong') };
  const b = (nb) => ({ [`b${E}`]: "import { Tick, Tock } from './nb';\nimport './a.d';\nimport { ping, pong } from 'a';\nexport function run(): i32 { const t = new Tock(); t.n = 2; return ping().n * 10 + pong(t); }\n",
    [`nb${E}`]: nb, [`a.d${E}`]: "declare module \"a\" {\n  export function ping(): import('./nb').Tick;\n  export function pong(p: import('./nb').Tock): i32;\n}\n" });
  const made = buildFiles('ring-a', a, { args: shared('ring-a') });
  assert.equal(buildFiles('ring-b', b(ring('Tick', 'Tock')), { imports: { a: made } }).run(), 72);
  assert.throws(() => buildFiles('ring-c', b(ring('Tock', 'Tick')), { imports: { a: made } }), WebAssembly.LinkError);
});

// Two modules that are built one by one, with the same class from the same file in both: the class is one Wasm type, an object of
// one module is an object of the other with no cast, and a class of one extends a class of the other (compiler/src/shared.rs).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import test from 'node:test';
import { G, OPT, OUT, STRINGS, buildFiles, opt, skip, watOf, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
const P = `export @open class P extends VObject { x: i32 = 7; next: P | null = null; @open get(): i32 { return this.x; } twice(): i32 { return this.get() * 2; } }
export class Pair { a: P; b: P; constructor(a: P, b: P) { this.a = a; this.b = b; } }
`;
// `--shared` is not needed for what follows: a class is the same type by what its declaration says
const A = {
  [`a${E}`]: `import { P, Pair } from './p';
export function make(): P { return new P(); }
export function is(p: unknown): bool { return p instanceof P; }
export function ask(p: P): i32 { return p.twice(); }
export function pair(a: P, b: P): Pair { return new Pair(a, b); }
let kept: P | null = null;
export function keep(p: P): void { kept = p; }
export function kept_get(): i32 { return kept!.get(); }
`,
  [`p${E}`]: P,
};
const B = {
  [`b${E}`]: `import { P, Pair } from './p';
import './a.d';
import { ask, is, keep, kept_get, make, pair } from 'a';
class Q extends P { y: i32 = 2; override get(): i32 { return this.x + this.y; } }
export function read(): i32 { const p = make(); return p.get() + p.x; }
export function back(): bool { return is(new Q()); }
export function whole(): i32 { return ask(new Q()); }
export function both(): i32 { const two: Pair = pair(make(), new Q()); two.a.next = two.b; return two.a.next!.get() + (two.b instanceof Q ? 100 : 0); }
export function stays(): i32 { keep(new Q()); return kept_get(); }
`,
  [`p${E}`]: P,
  [`a.d${E}`]: `declare module "a" {
  export function make(): import('./p').P;
  export function is(p: unknown): bool;
  export function ask(p: import('./p').P): i32;
  export function pair(a: import('./p').P, b: import('./p').P): import('./p').Pair;
  export function keep(p: import('./p').P): void;
  export function kept_get(): i32;
}
`,
};
const shared = (name) => ['--shared', resolve(OUT, name, `p${E}`)];
const border = (name, f) => new RegExp(`\\(func \\$${f} [^]*?(?=\\n\\(func |$)`).exec(watOf(name))[0];

test('in one module a class of another file is one type, and a class that extends it is its subtype', { skip }, () => {
  const all = { ...B, [`a${E}`]: A[`a${E}`], [`b${E}`]: B[`b${E}`].replace("import './a.d';\n", '').replace("from 'a';", "from './a';") };
  delete all[`a.d${E}`];
  const b = buildFiles('one', all);
  assert.deepEqual([b.read(), b.back(), b.whole(), b.both(), b.stays()], [14, 1, 18, 109, 9]);
  const wat = watOf('one');
  assert.equal(wat.match(/\(type \$P /g).length, 1);
  assert.match(wat, /\(type \$Q \(sub final \$P /);
});

test('two modules built one by one share the objects of a class that both have, with no cast at the border', { skip }, () => {
  const a = buildFiles('mod-a', A);
  const b = buildFiles('mod-b', B, { imports: { a } });
  assert.equal(b.read(), 14, "b reads the fields and calls the method of a's object");
  assert.equal(b.back(), 1, "a takes b's Q as its P");
  assert.equal(b.whole(), 18, "a calls the method that b's Q overrides, through the table");
  assert.equal(b.both(), 109, 'an object of a holds objects of both, and b sees its Q in it');
  assert.equal(b.stays(), 9);
  for (const f of ['read', 'back', 'whole', 'stays']) assert.doesNotMatch(border('mod-b', f), /ref\.cast|ref\.test|extern\.convert|any\.convert/, f);
  for (const f of ['make', 'ask', 'keep', 'pair']) assert.doesNotMatch(border('mod-a', f), /ref\.cast|ref\.test|extern\.convert|any\.convert/, f);
  // the types of P are the same text in both: from the class alone
  const types = (name) => watOf(name).match(/^\s*\(type \$(P|P\.vt|Pair|VObject|VObject\.vt) .*$/gm).map((l) => l.trim()).sort().join('\n').replace(/\$method\.\d+/g, '$method');
  assert.equal(types('mod-a'), types('mod-b'));
  assert.match(types('mod-a'), /\(type \$P\.vt \(sub \$VObject\.vt \(struct \(field \$it \(ref null struct\)\) \(field \$get \(ref \$method\.t\)\)\)\)\)/, 'get says @open, twice does not');
  assert.match(watOf('mod-b'), /\(type \$Q \(sub final \$P /);
  assert.match(watOf('mod-b'), /\(import "a" "make" \(func \$make\s+\(result \(ref \$P\)\)\)\)/);
  assert.match(border('mod-b', 'read'), /call_ref \$method\.\d+\.t .*\$P\.vt \$get /);
});

test('the two modules merged by wasm-merge: one type of the class, and the same answers', { skip }, () => {
  buildFiles('merge-a', A);
  buildFiles('merge-b', B, { imports: { a: buildFiles('merge-a2', A) } });
  const merge = resolve(dirname(OPT), `wasm-merge${OPT.endsWith('.exe') ? '.exe' : ''}`), to = resolve(OUT, 'merged.wasm');
  const r = spawnSync(merge, [resolve(OUT, 'merge-a.wasm'), 'a', resolve(OUT, 'merge-b.wasm'), 'b', '-o', to, ...G, '--enable-multimemory'], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const module = new WebAssembly.Module(readFileSync(to), STRINGS), m = new WebAssembly.Instance(module, {}).exports;
  assert.deepEqual(WebAssembly.Module.imports(module).filter((i) => i.module === 'a'), []);
  assert.deepEqual([m.read(), m.back(), m.whole(), m.both(), m.stays()], [14, 1, 18, 109, 9]);
  opt([to, ...G, '--enable-multimemory', '-S', '-o', resolve(OUT, 'merged.wat')]);
  const wat = watOf('merged');
  // P: a table and an i32 that changes, and a P or null; Q the same and one more. One struct of each shape.
  const structs = wat.match(/\(type \$\S+ \(sub (?:final )?(?:\$\S+ )?\(struct [^\n]*\n/g) ?? [];
  const withNext = structs.filter((s) => /\(mut i32\)\) \(field[^(]*\(mut \(ref null \$/.test(s));
  assert.equal(withNext.filter((s) => !/\(mut i32\)\)\s*\)\)\)/.test(s) && (s.match(/\(mut i32\)/g) ?? []).length === 1).length, 1, structs.join(''));
  assert.doesNotMatch(/\(func \$read[^]*?\n \)/.exec(wat)?.[0] ?? wat.slice(0, 0), /ref\.cast/);
});

const two = (name, p, a, b, d, more = {}) => {
  const one = buildFiles(`${name}-a`, { [`a${E}`]: a, [`p${E}`]: p, ...more.a });
  return [one, buildFiles(`${name}-b`, { [`b${E}`]: "import './a.d';\n" + b, [`p${E}`]: more.p ?? p, [`a.d${E}`]: `declare module "a" { ${d} }\n` }, { imports: { a: one } })];
};

test('a mark that differs is another type: the two do not link', { skip }, () => {
  const p = (mark) => `export @open class P extends VObject { x: i32 = 7; ${mark}get(): i32 { return this.x; } }\n`;
  const a = "import { P } from './p';\nexport function make(): P { return new P(); }\n", b = "import { P } from './p';\nimport { make } from 'a';\nexport function f(): i32 { const p: P = make(); return p.get(); }\n", d = "export function make(): import('./p').P;";
  assert.equal(two('mark', p('@open '), a, b, d)[1].f(), 7);
  assert.throws(() => two('mark2', p('@open '), a, b, d, { p: p('') }), WebAssembly.LinkError);
});

test('what the rest of a program does changes nothing of the type: interfaces, overrides and other classes on one side only', { skip }, () => {
  const p = `export abstract class Shape extends VObject { name: i32 = 1; abstract area(): f64; @open twice(): f64 { return this.area() * 2.0; } plain(): i32 { return this.name; } }
export @open class Box<T> extends VObject { v: T; constructor(v: T) { super(); this.v = v; } @open get(): T { return this.v; } }
export class Bag { all: Shape[] = new Array<Shape>(2); box: Box<i32> = new Box<i32>(5); }\n`;
  const a = `import { Shape, Bag } from './p';
interface Sized { size(): i32; area(): f64; }
interface Other { other(): string; }
class Square extends Shape implements Sized, Other { w: f64 = 3.0; override area(): f64 { return this.w * this.w; } override twice(): f64 { return 100.0; } size(): i32 { return 9; } other(): string { return 'x'; } }
class Dot extends Shape implements Sized { override area(): f64 { return 0.5; } size(): i32 { return 1; } }
function sizes(s: Sized): f64 { return f64(s.size()) + s.area(); }
export function bag(): Bag { const b = new Bag(); b.all[0] = new Square(); b.all[1] = new Dot(); return b; }
export function own(): f64 { return sizes(new Square()) + sizes(new Dot()); }
export function ask(s: Shape): f64 { return s.twice() + s.area() + f64(s.plain()); }
`;
  const b = `import { Shape, Bag, Box } from './p';
import { bag, ask } from 'a';
class Line extends Shape { override area(): f64 { return 0.25; } }
class Big extends Box<i32> { override get(): i32 { return this.v * 10; } }
export function f(): f64 { const g: Bag = bag(); return g.all[0].twice() + g.all[1].twice() + g.all[0].area() + f64(g.box.get()); }
export function back(): f64 { return ask(new Line()); }
export function big(): i32 { const g: Bag = bag(); g.box = new Big(4); return g.box.get(); }
`;
  const [one, other] = two('rest', p, a, b, "export function bag(): import('./p').Bag; export function ask(s: import('./p').Shape): f64;");
  assert.equal(one.own(), 9 + 9 + 1 + 0.5);
  assert.equal(other.f(), 100 + 1 + 9 + 5);
  assert.equal(other.back(), 0.5 + 0.25 + 1);
  assert.equal(other.big(), 40);
});

test('a shared class holds arrays of numbers and packed fields, and such an array crosses by itself: the same types in both modules', { skip }, () => {
  const p = 'export class P { bytes: u8[]; readonly tag: i8; n: u16 = 7; constructor(b: u8[], tag: i32) { this.bytes = b; this.tag = tag; } }\n';
  const a = buildFiles('num-a', { [`a${E}`]: `import { P } from './p';
export function make(): P { return new P([1, 200], -4); }
export function numbers(n: i32): f64[] { const a = new Array<f64>(n); a[0] = 2.5; return a; }
export function sum(a: f64[]): f64 { let s = 0.0; for (const x of a) s += x; return s; }
`, [`p${E}`]: p });
  const b = buildFiles('num-b', { [`b${E}`]: `import { P } from './p';
import './a.d';
import { make, numbers, sum } from 'a';
export function read(): i32 { const p: P = make(); p.n -= 1; return p.bytes[1] * 100 + p.tag * 10 + p.n; }
export function there(): f64 { const a = numbers(3); a[2] = 4.0; return sum(a) + sum([1.0, 1.0]); }
`, [`p${E}`]: p, [`a.d${E}`]: `declare module "a" { export function make(): import('./p').P; export function numbers(n: i32): f64[]; export function sum(a: f64[]): f64; }\n` }, { imports: { a } });
  assert.equal(b.read(), 20000 - 40 + 6);
  assert.equal(b.there(), 8.5);
  assert.doesNotMatch(border('num-b', 'read') + border('num-b', 'there'), /ref\.cast/);
});

test('what a shared class cannot have is refused, by name', { skip }, () => {
  const bad = (name, p, re) => assert.throws(() => buildFiles(name, { [`a${E}`]: "import { P } from './p';\nexport function make(): P { return new P(); }\n", [`p${E}`]: p }, { args: shared(name) }), re);
  bad('sh1', 'interface I { f(): i32; }\nexport @open class P extends VObject { l: I | null = null; }\n', /P crosses to another module: an interface is of one module/);
  bad('sh2', 'interface I { f(): i32; }\nexport @open class P extends VObject implements I { f(): i32 { return 1; } }\n', /implements no interface/);
  bad('sh3', 'export @open class P extends VObject { f: (() => i32) | null = null; }\n', /a function value/);
});

// A build by modules (`wtsc build --modules`, compiler/src/units.rs): each folder of a program is a module of its own, translated by
// itself and kept in the cache by itself, and the modules are joined by wasm-merge, or loaded one by one. What the program answers is
// what the same program answers built whole.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { BIN, G, OPT, OUT, STD, STRINGS, skip, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
const EXE = process.platform === 'win32' ? '.exe' : '';
const MERGE = process.env.WASM_MERGE ?? resolve(dirname(OPT), `wasm-merge${EXE}`);
const skipMerge = skip || (!existsSync(MERGE) && 'wasm-merge is not there');
const lang = (name, body) => test(name, { skip: skipMerge }, body);

function write(name, files) {
  const dir = resolve(OUT, 'units', name);
  rmSync(dir, { recursive: true, force: true });
  for (const [f, text] of Object.entries(files)) {
    mkdirSync(dirname(resolve(dir, f)), { recursive: true });
    writeFileSync(resolve(dir, f), text);
  }
  return dir;
}

function wtsc(args, env = {}) {
  const r = spawnSync(BIN, args, { encoding: 'utf8', env: { ...process.env, WASM_MERGE: MERGE, ...env } });
  if (r.status !== 0) throw new Error(r.stderr);
  return r.stderr;
}

const instance = (bytes, imports = {}) => new WebAssembly.Instance(new WebAssembly.Module(bytes, STRINGS), imports).exports;

/** The program of [files] built whole, built by modules and joined, and built by modules and loaded one by one: the exports of each. */
function three(name, files, { entry = `main${E}`, imports = {}, args = [] } = {}) {
  const dir = write(name, files);
  const main = resolve(dir, entry);
  wtsc(['build', main, ...args, '-o', resolve(dir, 'whole.wat')], { WTSC_CACHE: 'off' });
  const opt = spawnSync(OPT, [resolve(dir, 'whole.wat'), ...G, '--enable-multimemory', '-o', resolve(dir, 'whole.wasm')], { encoding: 'utf8' });
  assert.equal(opt.status, 0, opt.stderr);
  const whole = instance(readFileSync(resolve(dir, 'whole.wasm')), imports);
  wtsc(['build', '--modules', main, ...args, '-o', resolve(dir, 'joined.wasm')]);
  const joined = instance(readFileSync(resolve(dir, 'joined.wasm')), imports);
  wtsc(['build', '--modules', main, ...args, '-o', resolve(dir, 'apart') + '/']);
  return { dir, whole, joined, apart: loadApart(resolve(dir, 'apart'), imports) };
}

/** The modules of a folder that --modules wrote, each instantiated with the exports of those before it. */
export function loadApart(folder, host = {}) {
  const { modules } = JSON.parse(readFileSync(join(folder, 'modules.json'), 'utf8'));
  const imports = { ...host }, program = {};
  for (const m of modules) {
    const exports = instance(readFileSync(join(folder, m.file)), imports);
    imports[m.name] = exports;
    for (const [k, v] of Object.entries(exports)) if (!k.includes('#')) program[k] = v;
  }
  return program;
}

/** Each of [calls] gives the same in the three. */
function same(built, calls) {
  for (const [f, args] of calls) {
    const want = built.whole[f](...args);
    assert.deepEqual(built.joined[f](...args), want, `${f} joined`);
    assert.deepEqual(built.apart[f](...args), want, `${f} loaded one by one`);
  }
}

const P = `export @open class P extends VObject { x: i32 = 7; next: P | null = null; @open get(): i32 { return this.x; } twice(): i32 { return this.get() * 2; } }
export class Pair { a: P; b: P; constructor(a: P, b: P) { this.a = a; this.b = b; } }
export let counter: i32 = 0;
export function bump(): i32 { counter += 1; return counter; }
export const ORIGIN: Pair = new Pair(new P(), new P());
export class Box<T> { v: T; constructor(v: T) { this.v = v; } get(): T { return this.v; } }
export function largest<T extends number>(a: T, b: T): T { return a > b ? a : b; }
export class Counter { static made: i32 = 0; static make(): i32 { Counter.made += 1; return Counter.made; } }
`;
const A = `import { P, Pair, bump, Box } from '../p/p';
export function make(): P { return new P(); }
export function is(p: unknown): bool { return p instanceof P; }
export function ask(p: P): i32 { return p.twice(); }
export function pair(a: P, b: P): Pair { return new Pair(a, b); }
let kept: P | null = null;
export function keep(p: P): void { kept = p; }
export function kept_get(): i32 { return kept!.get(); }
export function boxed(n: i32): i32 { const b = new Box(n); bump(); return b.get(); }
`;
const MAIN = `import { P, Pair, counter, bump, ORIGIN, Box, largest, Counter } from './p/p';
import { ask, is, keep, kept_get, make, pair, boxed } from './a/a';
class Q extends P { y: i32 = 2; override get(): i32 { return this.x + this.y; } }
export function read(): i32 { const p = make(); return p.get() + p.x; }
export function back(): bool { return is(new Q()); }
export function whole(): i32 { return ask(new Q()); }
export function both(): i32 { const two: Pair = pair(make(), new Q()); two.a.next = two.b; return two.a.next!.get() + (two.b instanceof Q ? 100 : 0); }
export function stays(): i32 { keep(new Q()); return kept_get(); }
export function count(): i32 { bump(); boxed(3); return counter + new Box(5).get(); }
export function origin(): i32 { return ORIGIN.a.get(); }
export function big(a: i32, x: f64): f64 { return f64(largest<i32>(a, 4)) + largest<f64>(x, 1.5); }
export function statics(): i32 { Counter.make(); return Counter.make() + Counter.made; }
`;

lang('objects, tables of methods, variables, constants, statics and generics of one folder are used by another, as in the program built whole', () => {
  const built = three('classes', { [`main${E}`]: MAIN, [`p/p${E}`]: P, [`a/a${E}`]: A });
  same(built, [['read', []], ['back', []], ['whole', []], ['both', []], ['stays', []], ['count', []], ['origin', []], ['big', [2, 3.5]], ['statics', []]]);
  // a method that another module's class overrides is called through the table, also in the module that has it
  assert.equal(built.joined.whole(), 18);
  // the names by which the modules reached each other are not exports of the program
  assert.deepEqual(Object.keys(built.joined).sort(), Object.keys(built.whole).sort());
});

lang('what one module throws another catches, and texts go between them', () => {
  const built = three('throws', {
    [`main${E}`]: `import { Fault, raise, greet } from './lib/fault';
export function f(x: i32): i32 { try { return raise(x); } catch (e) { return e instanceof Fault ? -e.code : 0; } }
export function g(n: i32): i32 { return greet(n).length; }
`,
    [`lib/fault${E}`]: `export class Fault { readonly code: i32; constructor(code: i32) { this.code = code; } }
export function raise(x: i32): i32 { if (x > 0) return x; throw new Fault(7); }
export function greet(n: i32): string { return "hello " + \`\${n}\`; }
`,
  });
  same(built, [['f', [3]], ['f', [0]], ['g', [12]]]);
});

lang('a function and a closure are handed from one module to another; an abstract class of one is finished in another', () => {
  const built = three('functions', {
    [`main${E}`]: `import { twice, around, Shape, sum } from './lib/f';
class Square extends Shape { w: f64; constructor(w: f64) { super(); this.w = w; } override area(): f64 { return this.w * this.w; } }
function inc(x: i32): i32 { return x + 1; }
export function f(x: i32): i32 { return twice(inc, x); }
export function g(x: i32): i32 { let s = 10; return around((y: i32): i32 => { s += y; return s; }, x); }
export function h(): f64 { return sum([new Square(2.0), new Square(3.0)]); }
`,
    [`lib/f${E}`]: `export function twice(f: (x: i32) => i32, x: i32): i32 { return f(f(x)); }
export function around(f: Closure<(x: i32) => i32>, x: i32): i32 { return f(x) + f(x); }
export abstract class Shape extends VObject { abstract area(): f64; }
export function sum(all: Shape[]): f64 { let s = 0.0; for (const a of all) s += a.area(); return s; }
`,
  });
  same(built, [['f', [3]], ['g', [2]], ['h', []]]);
});

lang('the standard library is a module of its own', () => {
  const built = three('std', {
    [`main${E}`]: `import { List } from 'std/list';
import { total } from './lib/sum';
export function f(n: i32): i32 { const l = new List<i32>(); for (let i = 0; i < n; i++) l.push(i); return total(l); }
`,
    [`lib/sum${E}`]: `import { List } from 'std/list';
export function total(l: List<i32>): i32 { let s = 0; for (let i = 0; i < l.length; i++) s += l[i]; return s; }
`,
  }, { args: ['--import', `std/=${STD}/`] });
  same(built, [['f', [10]]]);
});

lang('folders that import each other are one module', () => {
  const built = three('ring', {
    [`main${E}`]: `import { a } from './x/a';\nexport function f(n: i32): i32 { return a(n); }\n`,
    [`x/a${E}`]: `import { b } from '../y/b';\nexport function a(n: i32): i32 { return n > 0 ? b(n - 1) + 1 : 0; }\n`,
    [`y/b${E}`]: `import { a } from '../x/a';\nexport function b(n: i32): i32 { return a(n) * 2; }\n`,
  });
  same(built, [['f', [4]]]);
  const { modules } = JSON.parse(readFileSync(resolve(built.dir, 'apart/modules.json'), 'utf8'));
  assert.deepEqual(modules.map((m) => m.name), ['wts:rt', 'wts:x+y', 'wts:.']);
});

lang('a body that changes builds its module again, and not those that import it; what they see of it does', () => {
  const dir = write('cache', { [`main${E}`]: MAIN, [`p/p${E}`]: P, [`a/a${E}`]: A });
  const main = resolve(dir, `main${E}`), log = { WTSC_CACHE_LOG: '1' };
  const run = () => wtsc(['build', '--modules', main, '-o', resolve(dir, 'out') + '/'], log).match(/(\d+) modules, (\d+) found/).slice(1).map(Number);
  assert.deepEqual(run(), [3, 0]);
  assert.deepEqual(run(), [3, 3]);
  const a = resolve(dir, `a/a${E}`);
  writeFileSync(a, A.replace('return p.twice();', 'return p.twice() + 1;'));
  assert.deepEqual(run(), [3, 2], 'only the module of a: what main reads of it is the same');
  assert.equal(loadApart(resolve(dir, 'out')).whole(), 19);
  writeFileSync(a, A.replace('export function keep(p: P): void', 'export function keep(p: P, n: i32 = 0): void'));
  assert.deepEqual(run(), [3, 1], 'a signature: a and main');
  assert.equal(loadApart(resolve(dir, 'out')).stays(), 9);
});

lang('a class of one module implements an interface of another, and each calls through it; typeId<C>() is one number in all', () => {
  const built = three('interfaces', {
    [`main${E}`]: `import { Sized, Named, Both, S, N, total, names, both, Getter, read, readP, P, idOfS } from './lib/i';
class T extends VObject implements Sized { size(): f64 { return 1.0; } }
class U extends VObject implements Named, Both { name(): i32 { return 5; } size(): f64 { return 4.0; } twice(): f64 { return 8.0; } }
class G extends VObject implements Getter<i32> { get(): i32 { return 21; } }
class H extends VObject implements Getter<P> { get(): P { return new P(); } }
export function f(): f64 { const a: Sized[] = [new T(), new S(), new N(), new U()]; let s = 0.0; for (const x of a) s += x.size(); return s + total(a); }
export function g(): i32 { return names(new T()) + names(new N()) * 10 + names(new U()) * 100; }
export function h(): i32 { const n: Named = new U(); const m: Named = new N(); return n.name() * 10 + m.name(); }
export function k(): f64 { return both(new U()); }
export function r(): i32 { return read(new G()) + readP(new H()) * 100; }
export function ids(): bool { return typeId<S>() == idOfS() && typeId<T>() != idOfS(); }
`,
    [`lib/i${E}`]: `export interface Sized { size(): f64; }
export interface Named { name(): i32; }
export interface Both extends Sized { twice(): f64; }
export class S extends VObject implements Sized { size(): f64 { return 2.0; } }
export class N extends VObject implements Sized, Named { size(): f64 { return 3.0; } name(): i32 { return 7; } }
export function total(all: Sized[]): f64 { let s = 0.0; for (const a of all) s += a.size(); return s; }
export function names(x: unknown): i32 { return is<Named>(x) ? 1 : 0; }
export function both(b: Both): f64 { return b.twice() + b.size(); }
export class P { x: i32 = 3; }
export interface Getter<T> { get(): T; }
export function read(g: Getter<i32>): i32 { return g.get() * 2; }
export function readP(g: Getter<P>): i32 { return g.get().x; }
export function idOfS(): i32 { return typeId<S>(); }
`,
  });
  same(built, [['f', []], ['g', []], ['h', []], ['k', []], ['r', []]]);
  assert.equal(built.joined.ids(), 1);
  assert.equal(built.apart.ids(), 1);
});

lang('--export-all: every function that a module writes is an export of the program, by the name a build of the whole gives it', () => {
  const built = three('export-all', { [`main${E}`]: MAIN, [`p/p${E}`]: P, [`a/a${E}`]: A }, { args: ['--export-all'] });
  same(built, [['read', []], ['whole', []], ['count', []], ['big', [2, 3.5]], ['make', []], ['bump', []], ['boxed', [4]], ['Counter::make', []]]);
  const names = (exports) => Object.keys(exports).filter((k) => typeof exports[k] === 'function').sort();
  assert.deepEqual(names(built.joined), names(built.whole));
  assert.deepEqual(names(built.apart), names(built.whole));
  // a name that two files have: the second has the mark of its file, as a build of the whole marks it
  const twice = three('export-all-twice', {
    [`main${E}`]: `import { make as other } from './lib/b';\nexport function make(): i32 { return 1; }\nexport function both(): i32 { return make() + other(); }\n`,
    [`lib/b${E}`]: `export function make(): i32 { return 2; }\n`,
  }, { args: ['--export-all'] });
  same(twice, [['make', []], ['make@b', []], ['both', []]]);
});

lang('--preset dev optimises each module by itself, through the cache of wtsc opt; release, the program joined', () => {
  const dir = write('opt', { [`main${E}`]: MAIN, [`p/p${E}`]: P, [`a/a${E}`]: A });
  const main = resolve(dir, `main${E}`), log = { WTSC_CACHE_LOG: '1' };
  const run = (preset, out) => wtsc(['build', '--modules', main, '--preset', preset, '-o', resolve(dir, out) + (out.endsWith('/') ? '/' : '')], log);
  const anew = (said) => (said.match(/opt anew/g) ?? []).length, found = (said) => (said.match(/found opt/g) ?? []).length;
  const first = run('dev', 'dev.wasm');
  assert.equal(anew(first), 4, 'the runtime and three modules');
  const again = run('dev', 'dev.wasm');
  assert.deepEqual([anew(again), found(again)], [0, 4]);
  const a = resolve(dir, `a/a${E}`);
  writeFileSync(a, A.replace('return p.twice();', 'return p.twice() + 1;'));
  const changed = run('dev', 'dev.wasm');
  assert.deepEqual([anew(changed), found(changed)], [1, 3], 'only the module that changed');
  const dev = instance(readFileSync(resolve(dir, 'dev.wasm')));
  assert.equal(dev.whole(), 19);
  run('dev', 'devapart/');
  assert.equal(loadApart(resolve(dir, 'devapart')).whole(), 19);
  const release = run('release', 'release.wasm');
  assert.equal(anew(release), 1);
  assert.equal(found(run('release', 'release.wasm')), 1);
  const r = instance(readFileSync(resolve(dir, 'release.wasm')));
  for (const f of ['read', 'whole', 'both', 'stays', 'count', 'origin', 'statics']) assert.deepEqual(r[f](), dev[f](), f);
  assert.throws(() => run('release', 'releaseapart/'), /whole/);
});

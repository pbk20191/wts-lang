// GC modules: views of linear memory (an address with a type), `for..of`, `?.` with `??`, and imports by the name of a module.
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, resolve } from 'node:path';
import { BIN, CHECKED, CLOSED, OUT, STD, build, buildFiles, lang, outside, refuses, watOf, SUBSET_EXT } from './helpers.mjs';

const MEMORY = `${outside('env', 'export const memory: Memory;', 'memory')}\n`;
const MOTE = `${MEMORY}
enum Kind { none, dust = 7 }
@view(12, "f32")
class V3 {
  [i: i32]: f64;
  @at(0, "f32") x!: f64;
  @at(4, "f32") y!: f64;
  @at(8, "f32") z!: f64;
  get sum(): f64 { return this.x + this.y + this.z; }
}
@view(4, "f32")
class Floats { [i: i32]: f64; }
@view(48)
export class Mote {
  @at(0) readonly position!: V3;
  @at(0) readonly lanes!: Floats;
  @at(12) size!: f32;
  @at(16) id!: i32;
  @at(20, "u8") kind!: Kind;
  @at(21, "u8") on!: bool;
  @at(22) low!: i16;
  @at(24) mass!: f64;
  @at(32) key!: i64;
  @at(40) byte!: i8;
  readonly [i: i32]: Mote;
  get twice(): f32 { return this.size * f32(2); }
  set twice(v: f32) { this.size = v / f32(2); }
  grow(by: f32): f32 { this.size += by; return this.size; }
  next(): Mote { return this[1]; }
}
`;
/** The source on a memory of its own, as written and after the closed-world round. */
function each(name, source, body) {
  for (const passes of [[], CLOSED]) {
    const memory = new WebAssembly.Memory({ initial: 1 });
    body(buildFiles(name, { [`a${SUBSET_EXT}`]: source }, { passes, imports: { env: { memory } } }), new DataView(memory.buffer), passes);
  }
}

lang('a view: its fields are loads and stores at their offsets, and it is an i32', () => {
  each('view', `${MOTE}
    export function write(p: Mote, i: i32): void {
      const m = p[i];
      m.position.x = 1.5; m.position.y = 2.5; m.lanes[2] = 3.5;
      m.size = f32(4); m.id = -5; m.kind = Kind.dust; m.on = true; m.low = -6; m.mass = 0.1; m.key = i64(1) << i64(40); m.byte = 200;
    }
    export function read(p: Mote): f64 { return p.position.sum + p.position[1] + f64(p.size) + f64(p.id) + f64(p.kind) + f64(p.low) + p.mass + f64(p.byte) + (p.on ? 1000 : 0) + (p.key == i64(1) << i64(40) ? 10000 : 0); }
    export function change(p: Mote): i32 { p.id += 10; const old = p.id++; p.position.x *= 2; p.lanes[p.id - 5] -= 1; p.on = !p.on; return old * 10 + p.id; }
    export function methods(p: Mote): f32 { p.next().size = f32(3); p.next().twice += f32(1); return p[1].grow(f32(0.5)); }
    export function walk(p: Mote, n: i32): i32 { let s = 0; for (const end = p[n]; p !== end; p = p.next()) s += p.id; return s; }
    export function pass(a: i32): i32 { let m: Mote = view<Mote>(a); m = m[2]; const f = (): i32 => addressOf(m[1]); return f(); }`, (g, d) => {
    g.write(96, 1);
    const at = 96 + 48;
    assert.deepEqual([0, 4, 8, 12].map((o) => d.getFloat32(at + o, true)), [1.5, 2.5, 3.5, 4]);
    assert.deepEqual([d.getInt32(at + 16, true), d.getUint8(at + 20), d.getUint8(at + 21), d.getInt16(at + 22, true), d.getFloat64(at + 24, true), d.getBigInt64(at + 32, true), d.getInt8(at + 40)], [-5, 7, 1, -6, 0.1, 1n << 40n, -56]);
    assert.equal(g.read(at), 7.5 + 2.5 + 4 - 5 + 7 - 6 + 0.1 - 56 + 1000 + 10000);
    assert.equal(g.change(at), 5 * 10 + 6);
    assert.deepEqual([d.getFloat32(at, true), d.getFloat32(at + 4, true), d.getUint8(at + 21)], [3, 1.5, 0]);
    d.setUint8(at + 21, 2);
    assert.ok(g.read(at) > 10000 + 900, 'any number but 0 is true');
    assert.equal(g.methods(0), 4);
    for (let i = 0; i < 5; i++) d.setInt32(1024 + 48 * i + 16, i + 1, true);
    assert.equal(g.walk(1024, 5), 15);
    assert.equal(g.pass(100), 100 + 3 * 48);
  });
  const wat = watOf('view');
  assert.ok(!/struct\.new \$(Mote|V3|Floats)|type \$(Mote|V3|Floats)\b/.test(wat), 'no object, and no type of one');
  assert.match(wat, /\(func \$Mote\.grow (\(export "[^"]*"\) )?\(param \$this i32\)/);
  assert.match(wat, /\(f32\.store offset=8 \(local\.get \$m\)/, 'a constant index and a view inside go into the offset');
});

lang('a view goes where a value goes: fields, arrays, copies of generics', () => {
  each('views', `${MOTE}
    class Box<T> { v: T; constructor(v: T) { this.v = v; } }
    let last: Mote;
    export function f(a: i32): i32 {
      const all = new Array<Mote>(3), b = new Box<Mote>(view<Mote>(a));
      for (let i = 0; i < 3; i++) all[i] = b.v[i];
      all[2].id = 40; last = all[2]; last.id += 2;
      return all[2] === b.v[2] && all[1] !== b.v ? view<Mote>(a)[2].id : 0;
    }`, (g) => assert.equal(g.f(480), 42));
});

lang('a view of one of several memories says which', () => {
  const memories = { a: new WebAssembly.Memory({ initial: 1 }), b: new WebAssembly.Memory({ initial: 1 }) };
  const two = `${outside('env', 'export const a: Memory; export const b: Memory;', 'a, b')}\n\n`;
  const g = buildFiles('two', { [`a${SUBSET_EXT}`]: `${two}@view(4, a) class A { @at(0) v!: i32; }\n@view(4, b) class B { @at(0) v!: i32; }\nexport function f(p: i32): void { view<A>(p).v = 1; view<B>(p).v = 2; }` }, { imports: { env: memories } });
  g.f(8);
  assert.deepEqual([memories.a, memories.b].map((m) => new Int32Array(m.buffer)[2]), [1, 2]);
  refuses('w0', `${two}@view(4) class A { @at(0) v!: i32; }\nexport function f(p: A): i32 { return p.v; }`, /w0\.\w+:3:10: there are several memories/);
});

lang('what a view is not is refused', () => {
  const v = (body, more = '') => `${MEMORY}@view(16) class P { ${body} }\n${more}`, p = '@at(0) x!: i32;';
  refuses('v0', v(p, 'export function f(): P { return new P(); }'), /v0\.\w+:3:33: P is a view, an address: nothing is made\. view<P>\(address\)/);
  refuses('v1', v('x!: i32;'), /v1\.\w+:2:21: a field of a view says where it is/);
  refuses('v2', v('@at(14) x!: i32;'), /v2\.\w+:2:21: it ends at 18, and the view has 16 bytes/);
  refuses('v3', v('@at(0) x!: string;'), /string is not kept in a memory/);
  refuses('v4', v(p, 'export function f(p: P): i32 { return p; }'), /not assignable to type 'number'|P (given|returned) where i32 is needed/);
  refuses('v5', v(p, 'export function f(p: i32): P { return p; }'), /not assignable to type 'P'|i32 (given|returned) where P is needed/);
  refuses('v6', v(p, '@view(16) class Q { @at(0) x!: i32; }\nexport function f(p: P): Q { return p; }'), /v6\.\w+:4:\d+: P returned where Q is needed/);
  refuses('v7', v(p, 'class C extends P {}\nexport function f(): void {}'), /P is a view, an address: it is no base/);
  refuses('v21', v(p, 'export function f(a: unknown): bool { return a instanceof P; }'), /nothing says of an address what is there/);
  refuses('v8', v(p, 'class C {}\n@view(4) class D extends C {}\nexport function f(): void {}'), /D is a view: it has no base/);
  refuses('v9', v(`${p} constructor(x: i32) {}`), /it has no constructor/);
  refuses('v10', v('@at(0) x!: P;'), /it stays where it is: readonly x/);
  refuses('v11', v(p, 'export function f(p: P | null): void {}'), /P is a view, an address: it is never null/);
  refuses('v12', v(p, 'export function f(p: P): bool { return p < p; }'), /views are equal or not/);
  refuses('v13', v(p, 'export function f(p: P): P { return p[1]; }'), /not assignable|implicitly has an 'any' type|P has no index: readonly \[i: i32\]: P/);
  refuses('v14', v('@at(0) x!: bool;'), /a bool in a memory says its bytes/);
  refuses('v15', '@view(4) class P { @at(0) x!: i32; }\nexport function f(p: P): i32 { return p.x; }', /no memory is imported/);
  refuses('v16', '@view(x) class P {}', /@view\(bytes\) is how it is written|Cannot find name 'x'/);
  refuses('v17', '@view(4) class P<T> {}\nexport function f(): void {}', /it has no type parameters/);
  refuses('v18', v('@at(0) readonly x!: i32;', 'export function f(p: P): void { p.x = 1; }'), /read-only|x is readonly/);
  refuses('v19', v('@at(0) x: i32 = 3;'), /the value that is in the memory/);
  refuses('v20', 'class A {}\nexport function f(a: A): i32 { return addressOf(a); }', /an object has no address/);
});

lang('for..of goes over arrays and lists by index, with a new variable each turn', () => {
  for (const passes of [[], CLOSED]) {
    const g = buildFiles('forof', { [`a${SUBSET_EXT}`]: `import { List } from './list';
      let made: i32 = 0;
      function numbers(n: i32): i32[] { made++; const a = new Array<i32>(n); for (let i = 0; i < n; i++) a[i] = i + 1; return a; }
      export function array(n: i32): i32 { let s = 0; for (const x of numbers(n)) { if (x == 3) continue; if (x == 6) break; s = s * 10 + x; } return s * 10 + made; }
      export function list(n: i32): i32 { const l = new List<f64>(); for (const x of numbers(n)) l.push(f64(x)); let s = 0.0; for (let x of l) { x *= 2; s += x; if (l.length < 6) l.push(100); } return i32(s); }
      export function closures(): i32 { const all = new List<Closure<() => i32>>(); for (let x of numbers(3)) { all.push((): i32 => x); x *= 10; } let s = 0; for (const f of all) s = s * 100 + f(); return s; }
      export function nested(): i32 { let s = 0; outer: for (const a of numbers(4)) for (const b of numbers(4)) { if (b > a) continue outer; if (a == 4) break outer; s += a * b; } return s; }`,
    [`list${SUBSET_EXT}`]: readFileSync(resolve(STD, `list${SUBSET_EXT}`), 'utf8') }, { passes });
    assert.equal(g.array(9), 12451);
    assert.equal(g.list(3), 12 + 3 * 200, 'the length is asked at every turn');
    assert.equal(g.closures(), 102030);
    assert.equal(g.nested(), 1 + 2 + 4 + 3 + 6 + 9);
  }
  refuses('o0', 'class A { length: i32 = 0; }\nexport function f(a: A): void { for (const x of a) {} }', /Symbol\.iterator/);
  refuses('o1', 'class A { declare readonly [Symbol.iterator]: ByIndex<i32>; }\nexport function f(a: A): void { for (const x of a) {} }', /length: i32 and at\(i: i32\): T/);
  refuses('o2', 'export function f(s: string): void { for (const x of s) {} }', /for\.\.of goes over an array/);
});

lang('a?.b ?? c and a?.f(): nothing is asked twice, nothing is kept', () => {
  const source = `
    let asked: i32 = 0;
    @open class N extends VObject { v: i32; next: N | null = null; w: f64 = 0.5; constructor(v: i32) { super(); this.v = v; } @open get double(): i32 { return this.v * 2; } self(): N { return this; } hit(n: i32): void { this.v += n; } maybe(b: bool): N | null { return b ? this : null; } }
    class M extends N { override get double(): i32 { return -1; } }
    function ask(a: N | null): N | null { asked++; return a; }
    function side(n: i32): i32 { asked += 100; return n; }
    export function run(k: i32): i32 {
      asked = 0;
      const a = k == 0 ? null : k == 3 ? new M(1) : new N(k); if (a !== null && k == 2) a.next = new N(20);
      let r = ask(a)?.v ?? 7;
      r = r * 10 + (ask(a)?.next?.self().double ?? -1);
      r = r * 10 + (a?.double ?? 3);
      const n: N = a?.next ?? a ?? new N(9);
      r = r * 10 + n.v;
      ask(a)?.hit(side(1));
      const o: N | null = a?.maybe(k == 1) ?? null;
      const list: i32[] | null = k == 1 ? new Array<i32>(2) : null;
      return (r * 10 + (o === null ? 0 : o.v)) * 10 + (list?.[1] ?? 5) + i32((a?.w ?? 0.0) * 4) + (list?.length ?? 0) + asked * 100000;
    }
    export function call(f: (() => i32) | null): i32 { return f?.() ?? 4; }
    export function none(): i32 { return call(null) * 10 + call((): i32 => 6); }`;
  const run = (k) => { // what the lines above do, in JavaScript of its own
    let asked = 0; const n = (v) => ({ v, next: null, w: 0.5 }), a = k === 0 ? null : n(k === 3 ? 1 : k); if (k === 2) a.next = n(20);
    const double = (x) => (k === 3 && x === a ? -1 : x.v * 2);
    let r = a ? a.v : 7; asked++;
    r = r * 10 + (a?.next ? double(a.next) : -1); asked++;
    r = r * 10 + (a ? double(a) : 3);
    r = r * 10 + (a?.next ?? a ?? n(9)).v;
    asked++; if (a) { asked += 100; a.v += 1; }
    const o = k === 1 ? a : null, list = k === 1 ? [0, 0] : null;
    return (r * 10 + (o === null ? 0 : o.v)) * 10 + (list?.[1] ?? 5) + (a?.w ?? 0) * 4 + (list?.length ?? 0) + asked * 100000;
  };
  for (const passes of [[], CLOSED]) {
    const g = build('chains', source, passes);
    for (const k of [0, 1, 2, 3]) assert.equal(g.run(k), run(k), `run(${k})`);
    assert.equal(g.none(), 46);
  }
  const at = 'class A { n: A | null = null; v: i32 = 0; }\n';
  refuses('q0', `${at}export function f(a: A | null): void { const x = a?.n; }`, /q0\.\w+:2:\d+: a\?\.b is undefined where a is null/);
  refuses('q1', `${at}export function f(a: A): i32 { return a.v ?? 1; }`, /right operand of \?\? is unreachable|\?\? is for what may be null, and this is i32/);
  refuses('q2', `${at}export function f(a: A | null): f64 { return a?.v ?? 0.5; }`, /0\.5 is no i32|not one type|i32 given/);
  refuses('q3', `${at}export function f(a: A | null): bool { return (a?.v ?? 1) ?? 2; }`, /\?\?/);
});

lang('an import by the name of a module, and what a module hands on', () => {
  const dir = resolve(OUT, 'named');
  const files = {
    [`game/a${SUBSET_EXT}`]: "import { List, twice } from 'lib0';\nimport { three } from 'lib0/more/three';\nexport function f(): i32 { const l = new List<i32>(); l.push(twice(three())); return l[0]; }",
    [`lib/index${SUBSET_EXT}`]: "export { List } from './list';\nexport { twice } from './more/second';\n",
    [`lib/list${SUBSET_EXT}`]: readFileSync(resolve(STD, `list${SUBSET_EXT}`), 'utf8'),
    [`lib/more/second${SUBSET_EXT}`]: "export { twice } from './twice';",
    [`lib/more/twice${SUBSET_EXT}`]: 'export function twice(n: i32): i32 { return n * 2; }\nfunction own(): void {}',
    [`lib/more/three${SUBSET_EXT}`]: 'export function three(): i32 { return 3; }',
  };
  for (const [f, text] of Object.entries(files)) { mkdirSync(dirname(resolve(dir, f)), { recursive: true }); writeFileSync(resolve(dir, f), text); }
  const table = [`--import=lib0=${resolve(dir, `lib/index${SUBSET_EXT}`)}`, '--import', `lib0/=${resolve(dir, 'lib')}`];
  const g = buildFiles('named', files, { args: table });
  assert.equal(g.f(), 6);
  assert.deepEqual(Object.keys(g), ['f'], 'what is imported is no export of the module');
  const listed = spawnSync(BIN, ['files', resolve(dir, `game/a${SUBSET_EXT}`), ...table], { encoding: 'utf8' });
  assert.equal(listed.stdout.trim().split(/\r?\n/).length, 6, listed.stderr);
  const says = (text, re, args = table) => { assert.throws(() => buildFiles('named', { [`game/b${SUBSET_EXT}`]: text }, { args }), re); };
  says("import { List } from 'other';\nexport function f(): void {}", CHECKED ? /Cannot find module 'other'/ : /b\.\w+:1:22: other: an import is of a file of the module, by its path \(\.\/other\), or by a name of the table \(lib0, lib0\/(, std\/)?\)/);
  says("import { own } from 'lib0/more/twice';\nexport function f(): void {}", CHECKED ? /'own'/ : /own is not exported by lib0\/more\/twice/);
  says("import { nothing } from 'lib0';\nexport function f(): void {}", CHECKED ? /nothing/ : /lib0 has no nothing/);
  says('export function f(): void {}', /--import lib0: a name and a file/, ['--import', 'lib0']);
});

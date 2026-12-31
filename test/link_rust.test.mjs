// wtsc bind-rust and link-rust: a Rust kernel that works on the objects of a GC module. bind-rust makes gc.rs from the
// classes, rustc its module, link-rust writes the references in it again; what it refuses is here. Needs rustc 1.100.1 with the wasm32
// target.
import assert from 'node:assert/strict';
import { before, test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, FIXTURES, OPT, OUT, skip as noWtsc, SUBSET_EXT } from './helpers.mjs';

const RUSTC = ['+1.100.1', '--edition', '2024', '--target', 'wasm32-unknown-unknown', '--crate-type', 'cdylib'];
const target = spawnSync('rustc', ['+1.100.1', '--print', 'target-libdir', '--target', 'wasm32-unknown-unknown'], { encoding: 'utf8' });
const skip = noWtsc || ((target.error || target.status !== 0) && 'no rustc 1.100.1 (rustup toolchain install 1.100.1 --target wasm32-unknown-unknown)');
const run = (cmd, args) => { const r = spawnSync(cmd, args, { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); };
const HEAD = `#![no_std]\n#![allow(improper_ctypes, improper_ctypes_definitions, dead_code)]\n#[path = "gc.rs"] mod gc;\nuse gc::{Node, Ref};\n#[panic_handler] fn panic(_: &core::panic::PanicInfo) -> ! { core::arch::wasm32::unreachable() }\n`;
const GC = ['--enable-gc', '--enable-simd', '--enable-reference-types', '--enable-bulk-memory', '--enable-nontrapping-float-to-int', '--enable-sign-ext'];
/** The Rust command on the module as rustc made it; what it wrote, as text. [sig]: the lines of a declaration. */
function linkRust(name, sig) {
  const out = resolve(OUT, `${name}.gc.wasm`), args = ['link-rust', resolve(OUT, `${name}.wasm`), resolve(OUT, 'ui.wat'), '-o', out, `--wasm-opt=${OPT}`];
  if (sig) { writeFileSync(resolve(OUT, `${name}.sig`), sig); args.push('--sig', resolve(OUT, `${name}.sig`)); }
  const r = spawnSync(BIN, args, { encoding: 'utf8' });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(r.stderr);
  run(OPT, [out, ...GC, '-S', '-o', resolve(OUT, `${name}.gc.wat`)]);
  return { wat: readFileSync(resolve(OUT, `${name}.gc.wat`), 'utf8').replace(/(\(func \S+) \(type \S+\)/g, '$1') }; // without the type's number
}
function kernel(name, body, sig) {
  writeFileSync(resolve(OUT, `${name}.rs`), HEAD + body);
  run('rustc', [...RUSTC, '-C', 'opt-level=3', '-C', 'panic=abort', '-C', 'link-arg=--no-entry', '-C', 'link-arg=-zstack-size=0', resolve(OUT, `${name}.rs`), '-o', resolve(OUT, `${name}.wasm`)]);
  return linkRust(name, sig);
}
const bind = (...args) => { const r = spawnSync(BIN, ['bind-rust', ...args], { encoding: 'utf8' }); if (r.status !== 0) throw new Error(r.stderr); };
before(() => {
  if (skip) return;
  copyFileSync(resolve(FIXTURES, `ui${SUBSET_EXT}`), resolve(OUT, `ui${SUBSET_EXT}`));
  run(BIN, ['build', resolve(OUT, `ui${SUBSET_EXT}`), '--export-all', '-o', resolve(OUT, 'ui.wat')]);
  bind(resolve(OUT, `ui${SUBSET_EXT}`), '-o', resolve(OUT, 'gc.rs'));
});

test('a reference as a local, an argument and a result is written again', { skip }, () => {
  const r = kernel('ok', `#[unsafe(no_mangle)] pub extern "C" fn second(n: Ref<Node>) -> Ref<Node> { let f = n.first(); if f.is_null() { n } else { f.next() } }`);
  assert.match(r.wat, /\(func \$second \(param \$0 \(ref null \$Node\)\) \(result \(ref null \$Node\)\)/);
  assert.ok(!r.wat.includes('"gc"'));
});
test('a reference kept in memory stops the build', { skip }, () => {
  assert.throws(() => kernel('mem', `static mut KEPT: Option<Ref<Node>> = None;\n#[unsafe(no_mangle)] pub extern "C" fn keep(n: Ref<Node>) { unsafe { KEPT = Some(n.first()) } }\n#[unsafe(no_mangle)] pub extern "C" fn kept() -> f64 { unsafe { KEPT }.map_or(0.0, |n| n.width()) }`), /is a reference to Node and .* is a number, and they are one value/);
});
test('a reference in an array that is indexed stops the build', { skip }, () => {
  assert.throws(() => kernel('arr', `#[unsafe(no_mangle)] pub extern "C" fn pick(n: Ref<Node>, i: usize) -> Ref<Node> { let all = [n, n.first(), n.next(), n.first().next()]; all[i & 3] }`), /pick: .*a number/);
});
test('a reference counted with stops the build', { skip }, () => {
  assert.throws(() => kernel('num', `#[unsafe(no_mangle)] pub extern "C" fn sum(n: Ref<Node>) -> u32 { let a: u32 = unsafe { core::mem::transmute(n.first()) }; a + 1 }`), /sum: .*a number/);
});

const PASS = `#[link(wasm_import_module = "out")] unsafe extern "C" { safe fn seen(n: Ref<Node>); }\n`;
const ONLY = `#[unsafe(no_mangle)] pub extern "C" fn same(n: Ref<Node>, k: u32) -> Ref<Node> { if k == 3 { n } else { Ref::<Node>::null() } }\n#[unsafe(no_mangle)] pub extern "C" fn back(n: Ref<Node>) -> Ref<Node> { n }`;
test('wtsc link-rust: the types of the exports come from the declaration', { skip }, () => {
  const back = /\(func \$back \(param \$0 (.*?)\) \(result (.*?)\)\s/;
  assert.equal(kernel('sig0', ONLY).wat.match(back)[1], 'i32'); // nothing inside says what it is
  const { wat } = kernel('sig1', ONLY, '// the exports\nsame: (Node, i32) -> Node\nback: (Sized) -> Sized # any type of the other module\n');
  assert.equal(wat.match(back)[1], '(ref null $Sized)');
  assert.match(wat, /\(func \$same \(param \$0 \(ref null \$Node\)\) \(param \$1 i32\) \(result \(ref null \$Node\)\)/);
});
test('wtsc link-rust: an export that is not as it is declared stops the build', { skip }, () => {
  const first = `#[unsafe(no_mangle)] pub extern "C" fn first(n: Ref<Node>) -> Ref<Node> { n.first() }`;
  assert.throws(() => kernel('sig2', first, 'first: (i32) -> Node'), /first: .*a reference to Node.*argument 1 of first in the signatures is a number/);
  assert.throws(() => kernel('sig3', first, 'first: (Node) -> Sized'), /first: .*a reference to Node.*a reference to Sized|first: .*a reference to Sized.*a reference to Node/);
  assert.throws(() => kernel('sig4', first, 'first: (Node, f64) -> Node'), /first has 1 parameters and 1 results/);
  assert.throws(() => kernel('sig5', first, 'first: (f64) -> Node'), /first: argument 1 is i32 in the kernel/);
  assert.throws(() => kernel('sig6', first, '# none'), /first is exported and not declared/);
  assert.throws(() => kernel('sig7', first, 'first: (Node) -> Node\nlast: () -> Node'), /exports no function last/);
  assert.throws(() => kernel('sig8', first, 'first: (Nod) -> Node'), /line 1: first: Nod is no type/);
});
test('wtsc link-rust: a reference given to a function outside, or kept in a table, stops the build', { skip }, () => {
  assert.throws(() => kernel('out', `${PASS}#[unsafe(no_mangle)] pub extern "C" fn give(n: Ref<Node>) { seen(n.first()) }`), /give: the result of get:Node\.first is a reference to Node and argument 1 of seen is a number/);
  assert.throws(() => kernel('tab', `fn a(n: Ref<Node>) -> f64 { n.width() }\nfn b(n: Ref<Node>) -> f64 { n.height() }\n#[unsafe(no_mangle)] pub extern "C" fn by(n: Ref<Node>, k: usize) -> f64 { let f: [fn(Ref<Node>) -> f64; 2] = [a, b]; f[k & 1](n) }`), /a reference to Node and .* is a number/);
});

// wtsc bind-rust: gc.rs made from the classes. Every wrapper of a source with the hard cases is used once: all of the imports must link.
const HARD = `interface Moves { move(x: f64): f64; sort(k: i32): i32 }
@open class Base extends VObject { type: i32 = 1; minW: f64 = 2.0; self: Base | null = null; ok: bool = true; big: i64 = i64(5); list: i32[]; constructor(n: i32) { super(); this.list = new Array<i32>(n); }
  @open move(x: f64): f64 { return x; } same(): f64 { return this.minW; } @open get area(): f64 { return this.minW; } @open set area(v: f64) { this.minW = v; } items(): i32[] { return this.list; } }
@open class Mid extends Base { extra: Base | null = null; constructor(n: i32) { super(n); } override move(x: f64): f64 { return x + 1.0; } override get area(): f64 { return 9.0; } override set area(v: f64) {} @open deep(function_: i32): i32 { return function_; } }
class Leaf extends Mid implements Moves { is: i32 = 3; readonly tag: i32; by: Moves | null = null; constructor(n: i32) { super(n); this.tag = n; } sort(k: i32): i32 { return k + this.tag; } override move(x: f64): f64 { return x + 2.0; } override deep(function_: i32): i32 { return function_ * 2; } }
class Pair<A> { a: A; constructor(a: A) { this.a = a; } }
export function pair(b: Base): f64 { return new Pair<Base>(b).a.minW + new Pair<f64>(1.0).a; }
`;
const DECLARED = 'declare function all(n: i32): f64;\ndeclare function other(b: Base | null): void;\n';
test('wtsc bind-rust: every import of the file it makes links, under another module name too', { skip }, () => {
  const at = (f) => resolve(OUT, f);
  writeFileSync(at(`hard${SUBSET_EXT}`), HARD); writeFileSync(at('hard.d.ts'), DECLARED);
  run(BIN, [at(`hard${SUBSET_EXT}`), '--export-all', '-o', at('hard.wat')]);
  bind(at(`hard${SUBSET_EXT}`), at('hard.d.ts'), '-o', at('hard_gc.rs'), '--module', 'hud', '--sig', at('hard.sig'), '--exports', 'all');
  assert.equal(readFileSync(at('hard.sig'), 'utf8'), 'all: (i32) -> f64\n');
  const made = readFileSync(at('hard_gc.rs'), 'utf8');
  assert.equal(made.match(/\/\/ not here: (list|items|by) /g).length, 3, 'arrays and interfaces are left out, and said');
  assert.ok(made.includes('fn tag(self)') && !made.includes('fn set_tag('), 'a readonly field is not written');
  // a call of every import: `extern` functions that nothing uses are not in the module
  const calls = [...made.matchAll(/^impl Ref<(\w+)> \{\n([^]*?)^\}/gm)].flatMap(([, c, body]) => [...body.matchAll(/pub fn ((?:r#)?\w+)\(([^)]*)\)( -> )?(\S+)?/g)].map(([, f, params, , ret]) => {
    const args = params.split(', ').filter((p) => p && p !== 'self').map((p) => p.split(': ')[1]).map((t) => ({ i32: 'n', i64: 'n as i64', f64: 'n as f64', bool: 'n > 2', Self: `Ref::<${c}>::null()` })[t] ?? `${t.replace('Ref<', 'Ref::<')}::null()`);
    const call = f === 'null' || f === 'new' ? `Ref::<${c}>::${f}(${args.join(', ')})` : `make::<${c}>(n, Ref::<${c}>::new(${c.startsWith('Pair') ? (c === 'Pair_f64' ? '1.0' : 'Ref::<Base>::null()') : 'n'})).${f}(${args.join(', ')})`;
    const keep = { f64: (x) => `s += ${x};`, i32: (x) => `s += ${x} as f64;`, i64: (x) => `s += ${x} as f64;`, bool: (x) => `if ${x} { s += 1.0; }` }[ret] ?? (ret === undefined || ret === '{' ? (x) => `${x};` : ret.startsWith('core::option') ? (x) => `if let Some(r) = ${x} { if r.is_null() { s += 1.0; } }` : (x) => `if ${x}.is_null() { s += 1.0; }`);
    return keep(call);
  }));
  assert.ok(calls.length > 40, `${calls.length} wrappers`);
  writeFileSync(at('hard.rs'), `#![no_std]\n#![allow(improper_ctypes, improper_ctypes_definitions)]\n#[path = "hard_gc.rs"] mod gc;\nuse gc::*;\n#[panic_handler] fn panic(_: &core::panic::PanicInfo) -> ! { core::arch::wasm32::unreachable() }
#[inline(always)] fn make<T>(_: i32, r: Ref<T>) -> Ref<T> { r }
#[unsafe(no_mangle)] pub extern "C" fn all(n: i32) -> f64 { let mut s = 0.0;\n${calls.join('\n')}\ns }\n`);
  run('rustc', [...RUSTC, '-C', 'opt-level=0', '-C', 'panic=abort', '-C', 'link-arg=--no-entry', at('hard.rs'), '-o', at('hard.wasm')]);
  const raw = WebAssembly.Module.imports(new WebAssembly.Module(readFileSync(at('hard.wasm')))).map((i) => `${i.module} ${i.name}`), declared = [...made.matchAll(/link_name = "([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(declared.filter((n) => !raw.includes(`gc ${n}`) && !raw.includes(`hud ${n}`)), [], 'all that is declared is called');
  const optimized = at('hard.o3.wasm'); // rustc -O0 keeps references in its stack in memory; -O3 is what a kernel is built with
  run('rustc', [...RUSTC, '-C', 'opt-level=3', '-C', 'panic=abort', '-C', 'link-arg=--no-entry', at('hard.rs'), '-o', optimized]);
  const r = spawnSync(BIN, ['link-rust', optimized, at('hard.wat'), '--module', 'hud', '--sig', at('hard.sig'), '-o', at('hard.gc.wasm'), `--wasm-opt=${OPT}`], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual([...new Set(WebAssembly.Module.imports(new WebAssembly.Module(readFileSync(at('hard.gc.wasm')))).map((i) => i.module))], ['hud'], 'no instruction is left as an import');
});
test('wtsc bind-rust: a place in the second source; an export that no source declares', { skip }, () => {
  writeFileSync(resolve(OUT, `one${SUBSET_EXT}`), 'class A { x: i32 = 1; }\n'); writeFileSync(resolve(OUT, `two${SUBSET_EXT}`), '\nclass B { y: Nothing; }\n');
  const [one, two, gc] = [`one${SUBSET_EXT}`, `two${SUBSET_EXT}`, 'one_gc.rs'].map((f) => resolve(OUT, f));
  assert.throws(() => bind(one, two, '-o', gc), /two\.\w+:2:14: /);
  assert.throws(() => bind(one, '-o', gc, '--sig', resolve(OUT, 'one.sig'), '--exports', 'run'), /run: no `declare function run/);
  assert.throws(() => bind(one, '-o', gc, '--module', 'gc'), /the instructions have that name/);
});

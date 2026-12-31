// The types of another Wasm module (../compiler/src/foreign.rs): copied from its binary, named by a file of declarations that
// `bind` writes. The other module here is written by hand, in WAT.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, G, OUT, STRINGS, SUBSET_EXT, buildFiles, lang, opt, watOf } from './helpers.mjs';

const MERGE = process.env.WASM_MERGE;
const M = `(module
  (rec
    (type $P (sub (struct (field $x (mut i32)) (field $next (mut (ref null $P))))))
    (type $Q (sub final $P (struct (field $x (mut i32)) (field $next (mut (ref null $P))) (field $z (mut f64)))))
  )
  (type $Box (sub (struct (field $p (ref $P)))))
  (global $origin (export "origin") (ref $P) (struct.new $P (i32.const 7) (ref.null $P)))
  (global $count (export "count") (mut i32) (i32.const 0))
  (func (export "make") (param $x i32) (result (ref $P))
    (global.set $count (i32.add (global.get $count) (i32.const 1)))
    (struct.new $P (local.get $x) (ref.null $P)))
  (func $sum (export "sum") (param $p (ref null $P)) (result i32)
    (if (result i32) (ref.is_null (local.get $p)) (then (i32.const 0))
      (else (i32.add (struct.get $P $x (local.get $p)) (call $sum (struct.get $P $next (local.get $p)))))))
  (func (export "box") (param $p (ref $P)) (result (ref $Box)) (struct.new $Box (local.get $p)))
  (func (export "isQ") (param $p (ref null $P)) (result i32) (ref.test (ref $Q) (local.get $p)))
  (func (export "z") (param $q (ref null $Q)) (result f64) (struct.get $Q $z (local.get $q)))
)
`;
const MAIN = `import './m.d';
import { P, Q, Box, make, sum, box, isQ, z, origin, count } from "m";
class R extends P { w: i32 = 5; constructor(x: i32) { super(x, null); } both(): i32 { return this.x + this.w; } }
export function run(): i32 {
  const a = make(3);
  const b = new P(4, a);
  b.x = b.x + 1;
  const r = new R(10); r.next = b;
  return sum(r) + r.both() + origin.x + count;
}
export function give(): P { return new Q(1, null, 2.5); }
export function q(p: P): i32 { return isQ(p) + (p instanceof Q ? 10 : 0) + (p instanceof R ? 100 : 0); }
export function half(p: P): f64 { return p instanceof Q ? z(p) + p.z : 0.0; }
export function boxed(): i32 { const b: Box = box(origin); return b.p.x + new Box(make(30)).p.x; }
export function mine(): P { return new R(0); }
class S extends Box { readonly n: i32; constructor(p: P, n: i32) { super(p); this.n = n; } }
export function sbox(): i32 { const s = new S(make(8), 2); const b: Box = s; return b.p.x + s.n; }
`;
const at = (f) => resolve(OUT, f);
let declared = '';

lang('bind writes the declarations of a Wasm module: its structs as classes, its exported functions and globals', () => {
  writeFileSync(at('m.wat'), M);
  opt([at('m.wat'), ...G, '-g', '-o', at('m.wasm')]);
  const r = spawnSync(BIN, ['bind', at('m.wasm'), '--module', 'm', '-o', at(`m.d${SUBSET_EXT}`)], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  declared = readFileSync(at(`m.d${SUBSET_EXT}`), 'utf8');
  assert.match(declared, /declare module "m" \{/);
  assert.match(declared, /export class P \{ x: i32; next: P \| null; constructor\(x: i32, next: P \| null\); \} \/\/ open/);
  assert.match(declared, /export class Q extends P \{ z: f64; constructor\(x: i32, next: P \| null, z: f64\); \}\n/);
  assert.match(declared, /export class Box \{ readonly p: P; constructor\(p: P\); \}/);
  assert.match(declared, /export function make\(p0: i32\): P;/);
  assert.match(declared, /export const origin: P;/);
  assert.match(declared, /export let count: i32;/);
});

/** [bytes] with the names of the fields of each type the other way round, as Binaryen 132 may write them (on Linux). */
function namesReversed(bytes) {
  const out = Uint8Array.from(bytes); let i = 8, turned = 0;
  const number = () => { let v = 0, s = 0, b; do { b = out[i++]; v |= (b & 127) << s; s += 7; } while (b & 128); return v; };
  while (i < out.length) {
    const id = out[i++], end = number() + i;
    if (id === 0) {
      const length = number(), name = new TextDecoder().decode(out.subarray(i, i += length));
      while (name === 'name' && i < end) {
        const part = out[i++], stop = number() + i;
        if (part === 10) for (let types = number(); types > 0; types--) {
          number(); const count = number(), from = i, all = [];
          for (let n = 0; n < count; n++) { const start = i; number(); const length = number(); i += length; all.push(out.slice(start, i)); }
          let to = from; for (const one of all.reverse()) { out.set(one, to); to += one.length; } turned += count > 1;
        }
        i = stop;
      }
    }
    i = end;
  }
  assert.ok(turned > 0, 'there is a type with two names');
  return out;
}

lang('bind: the names of the fields may stand in any order', () => {
  writeFileSync(at('turned.wasm'), namesReversed(readFileSync(at('m.wasm'))));
  const r = spawnSync(BIN, ['bind', at('turned.wasm'), '--module', 'm', '-o', at(`turned.d${SUBSET_EXT}`)], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(readFileSync(at(`turned.d${SUBSET_EXT}`), 'utf8').replaceAll('turned.wasm', 'm.wasm'), declared);
});

lang('the types are those of the binary: the two modules linked by the host, and merged, with no cast between them', () => {
  const m = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('m.wasm')), STRINGS)).exports;
  const args = [`--wasm=m=${at('m.wasm')}`];
  const g = buildFiles('foreign', { [`main${SUBSET_EXT}`]: MAIN, [`m.d${SUBSET_EXT}`]: declared }, { args, imports: { m } });
  assert.equal(g.run(), 18 + 15 + 7 + 1);
  assert.equal(m.isQ(g.give()), 1, 'a Q made here is a Q there');
  assert.equal(g.q(g.give()), 11);
  assert.equal(g.q(m.make(1)), 0);
  assert.equal(g.q(g.mine()), 100);
  assert.equal(g.half(g.give()), 5);
  assert.equal(m.sum(g.mine()), 0, 'a class of ours that extends P is a P there');
  assert.equal(g.boxed(), 37);
  assert.equal(g.sbox(), 10, 'a base with a field that is never written and never null: super() gives what the struct starts with');
  const wat = watOf('foreign');
  assert.match(wat, /\(type \$S \(sub (final )?\$m:Box \(struct \(field \$p \(ref \$m:P\)\) \(field \$n i32\)\)\)\)/);
  // copied as they are, the group whole, before the types of this module; a class of them has no table and nothing hidden
  assert.match(wat, /\(module\n\(rec\n  \(type \$m:P \(sub \(struct \(field \$x \(mut i32\)\) \(field \$next \(mut \(ref null \$m:P\)\)\)\)\)\)\n  \(type \$m:Q \(sub final \$m:P \(struct [^\n]*\(field \$z \(mut f64\)\)\)\)\)\n\)\n/);
  assert.match(wat, /\(type \$R \(sub (final )?\$m:P \(struct \(field \$x \(mut i32\)\) \(field \$next \(mut \(ref null \$m:P\)\)\) \(field \$w \(mut i32\)\)\)\)\)/);
  assert.match(wat, /\(import "m" "make" \(func \$make \(type \$m:\w+\)\)\)/);
  assert.match(wat, /\(import "m" "origin" \(global \$origin \(ref \$m:P\)\)\)/);
  assert.match(wat, /\(import "m" "count" \(global \$count \(mut i32\)\)\)/);
  assert.match(wat, /\(struct\.new \$m:P /);
  assert.ok(!/ref\.cast[^\n]*\$m:/.test(wat.replace(/\(func \$(q|half)[^]*?\n\)/g, '')), 'no cast where a value comes from the other module');
  assert.ok(!/\$m:P\.(new|vtable|constructor)|VObject/.test(wat));
  if (!MERGE) return;
  const r = spawnSync(MERGE, [at('m.wasm'), 'm', at('foreign.wasm'), 'main', ...G, '--enable-multimemory', '-o', at('foreign.merged.wasm')], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const one = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('foreign.merged.wasm')), STRINGS)).exports;
  assert.equal(one.run(), 41);
  assert.equal(one.isQ(one.give()), 1);
  assert.equal(one.boxed(), 37);
});

lang('a declaration that says another thing than the binary, a final type that is extended, a module without its binary: refused', () => {
  const args = [`--wasm=m=${at('m.wasm')}`];
  const bad = (name, main, text, re, with_ = args) => assert.throws(() => buildFiles(name, { [`main${SUBSET_EXT}`]: main, [`m.d${SUBSET_EXT}`]: text }, { args: with_, imports: {} }), re);
  const use = 'import \'./m.d\';\nimport { P } from "m";\nexport function f(p: P): i32 { return p.x; }\n';
  bad('foreign-b1', use, declared.replace('{ x: i32; next', '{ x: i64; next').replace('constructor(x: i32, next: P | null);', 'constructor(x: i64, next: P | null);'), /P: field 0 is x: i32 of .*m\.wasm: the declaration says another thing than the binary/);
  bad('foreign-b2', use, declared.replace('{ x: i32; next', '{ readonly x: i32; next'), /the declaration says another thing than the binary/);
  bad('foreign-b3', use, declared.replace(/ {2}export class Q [^\n]*\n/, '').replace('export class P {', 'export class P { extra: i32;'), /P: 2 fields of/);
  bad('foreign-b4', 'import \'./m.d\';\nimport { make } from "m";\nexport function f(): void { make(1); }\n', declared.replace('make(p0: i32): P', 'make(p0: f64): P'), /make of .* takes \(i32\) and gives \(\(ref \$m:P\)\)/);
  bad('foreign-b5', 'import \'./m.d\';\nimport { Q } from "m";\nclass S extends Q { n: i32 = 0; constructor() { super(0, null, 0.0); } }\nexport function f(): i32 { return new S().n; }\n', declared, /Q is final in .*m\.wasm: no class extends it/);
  bad('foreign-b6', 'import \'./m.d\';\nimport { P } from "m";\nclass S extends P { n: i32 = 0; }\nexport function f(s: S): i32 { return s.n; }\n', declared, /S extends a class of another module: it has a constructor, which calls super\(\.\.\) with every field of m:P/);
  bad('foreign-b7', use, declared, /the types of the module "m" are read from its binary: --wasm m=<file\.wasm>/, []);
  bad('foreign-b8', 'import \'./m.d\';\nimport { P } from "m";\ninterface I { f(): i32 }\nclass S extends P implements I { constructor() { super(0, null); } f(): i32 { return 1; } }\nexport function f(): i32 { return new S().f(); }\n', declared, /P is a type of another module, with no table of methods/);
});

// A function type of another Wasm module, and a struct of it that holds functions (a table of functions written by hand there):
// read, called, and made here with functions of this module. No object around the function, no cast. Linked by the host, and merged.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, G, OUT, STRINGS, SUBSET_EXT, buildFiles, lang, opt, watOf } from './helpers.mjs';

const MERGE = process.env.WASM_MERGE;
const S = `(module
  (rec
    (type $Shape (sub (struct (field $table (ref $Table)) (field $w f64))))
    (type $Area (func (param (ref null $Shape)) (result f64)))
    (type $Table (sub (struct (field $area (ref $Area)) (field $sides i32))))
  )
  (elem declare func $square)
  (func $square (type $Area) (param $s (ref null $Shape)) (result f64)
    (f64.mul (struct.get $Shape $w (local.get $s)) (struct.get $Shape $w (local.get $s))))
  (func (export "square") (param $w f64) (result (ref $Shape))
    (struct.new $Shape (struct.new $Table (ref.func $square) (i32.const 4)) (local.get $w)))
  (func (export "measure") (param $s (ref null $Shape)) (result f64)
    (call_ref $Area (local.get $s) (struct.get $Table $area (struct.get $Shape $table (local.get $s)))))
)
`;
const MAIN = `import './s.d';
import { Shape, Table, Area, square, measure } from "s";
function circle(s: Shape | null): f64 { return s!.w * s!.w * 3.0; }
export function own(w: f64): f64 { const s = new Shape(new Table(circle, 0), w); return measure(s) + s.table.area(s); }
export function theirs(w: f64): f64 { const s = square(w); return s.table.area(s) + f64(s.table.sides); }
export function arrow(w: f64): f64 { const t = new Table((s: Shape | null): f64 => s!.w + 1.0, 1); return measure(new Shape(t, w)); }
export function held(w: f64): f64 { const f: Area = square(w).table.area; return f(new Shape(new Table(f, 4), w + 1.0)); }
`;
const at = (f) => resolve(OUT, f);

lang('a struct of another module that holds functions: bound, read, called, and made with functions of this module', () => {
  writeFileSync(at('s.wat'), S);
  opt([at('s.wat'), ...G, '-g', '-o', at('s.wasm')]);
  const r = spawnSync(BIN, ['bind', at('s.wasm'), '--module', 's', '-o', at(`s.d${SUBSET_EXT}`)], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  const declared = readFileSync(at(`s.d${SUBSET_EXT}`), 'utf8');
  assert.match(declared, /export interface Area \{ \(p0: Shape \| null\): f64 \}/);
  assert.match(declared, /export class Table \{ readonly area: Area; readonly sides: i32; constructor\(area: Area, sides: i32\); \}/);
  assert.match(declared, /export class Shape \{ readonly table: Table; readonly w: f64; constructor\(table: Table, w: f64\); \}/);

  const s = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('s.wasm')), STRINGS)).exports;
  const g = buildFiles('foreignfn', { [`main${SUBSET_EXT}`]: MAIN, [`s.d${SUBSET_EXT}`]: declared }, { args: [`--wasm=s=${at('s.wasm')}`], imports: { s } });
  const check = (g) => {
    assert.equal(g.own(2), 24, 'their measure calls our function, and so do we through the field');
    assert.equal(g.theirs(3), 13, 'their function through the field of their table');
    assert.equal(g.arrow(5), 6, 'an arrow function that takes nothing, in their table');
    assert.equal(g.held(3), 16, 'their function as a value, into a table made here');
  };
  check(g);
  const wat = watOf('foreignfn');
  assert.match(wat, /\(func \$circle \(type \$s:Area\) \(param \$s \(ref null \$s:Shape\)\)/);
  assert.match(wat, /call_ref \$s:Area/);
  assert.match(wat, /\(struct\.new \$s:Table \(ref\.as_non_null \(ref\.func \$circle\)\)/);
  assert.doesNotMatch(wat, /\$bare\.|\$clo\.|ref\.cast/);
  if (!MERGE) return;
  const m = spawnSync(MERGE, [at('s.wasm'), 's', at('foreignfn.wasm'), 'main', ...G, '--enable-multimemory', '-o', at('foreignfn.merged.wasm')], { encoding: 'utf8' });
  assert.equal(m.status, 0, m.stderr);
  check(new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('foreignfn.merged.wasm')), STRINGS)).exports);
});

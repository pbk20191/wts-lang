// What stands at the top of a file as an object: a constant expression of Wasm (struct.new, array.new_fixed). And a readonly field
// that a test told of: not null, as a variable is.
import assert from 'node:assert/strict';
import { build, lang, refuses, watOf } from './helpers.mjs';

lang('an object at the top is struct.new of constants: (ref $T), no start function, no test where it is read', () => {
  const g = build('top_objects', `class P { x: i32; y: f64 = 1.5; readonly tag: u8; constructor(x: i32, tag: i32) { this.x = x; this.tag = tag; } }
@open class Base { readonly a: i32; b: i64 = 9; constructor(a: i32) { this.a = a; } }
class Sub extends Base { p: P; next: Sub | null = null; constructor(a: i32, p: P) { super(a); this.p = p; } }
class V extends VObject { n: i32 = 3; get(): i32 { return this.n; } }
class W extends VObject { v: V = new V(); }
class Box<T> { v: T; constructor(v: T) { this.v = v; } }
const G: P = new P(3, 200);
const S: Sub = new Sub(5, new P(6, 7));
const T: Sub = new Sub(1, G);
let m: P = new P(10, 1);
let maybe: P | null = new P(20, 1);
const B: Box<f64> = new Box<f64>(2.5);
const A: P[] = [G, new P(8, 1)];
const Z: i32[] = new Array<i32>(4);
let nums: u8[] = [1, 255];
const O: W = new W();
class K { static readonly one: P = new P(77, 1); }
export function f(): i32 { return G.x + G.tag + S.a + S.p.x + O.v.get() + K.one.x; }
export function same(): bool { return T.p == G && A[0] == G; }
export function change(): i32 { const before = m.x; m = new P(11, 1); m.x += 1; return before * 100 + m.x; }
export function rest(): f64 { return B.v + G.y + f64(A[1].x + Z.length + nums[1]) + f64(maybe!.x); }`);
  const wat = watOf('top_objects');
  assert.match(wat, /\(global \$G \(ref \$P\) \(struct\.new \$P \(i32\.const 3\) \(f64\.const 1\.5\) \(i32\.const 200\)\)\)/);
  assert.match(wat, /\(global \$m \(mut \(ref \$P\)\) \(struct\.new \$P /);
  assert.match(wat, /\(global \$S \(ref \$Sub\) \(struct\.new \$Sub \(i32\.const 5\) \(i64\.const 9\) \(struct\.new \$P /);
  assert.match(wat, /\(global \$T \(ref \$Sub\) .*\(global\.get \$G\)/);
  assert.doesNotMatch(wat, /ref\.as_non_null \(global\.get|\(start /);
  assert.equal(g.f(), 3 + 200 + 5 + 6 + 3 + 77);
  assert.equal(g.same(), 1);
  assert.equal(g.change(), 1012);
  assert.equal(g.rest(), 2.5 + 1.5 + 8 + 4 + 255 + 20);
});

lang('refused at the top: a constructor that does more than set fields, a call, what is not there yet', () => {
  const P = 'class P { x: i32; constructor(x: i32) { this.x = x; } }\n';
  refuses('top1', 'let n: i32 = 0; class C { x: i32 = 0; constructor() { n = 1; } }\nconst G: C = new C();', /top1\.wts:2:\d+: .*constant.*the constructor of C does more than set its fields/);
  refuses('top2', `${P}function two(): i32 { return 2; }\nconst G: P = new P(two());`, /top2\.wts:3:\d+: .*at the top .*constant/);
  refuses('top3', `class L { next: L; constructor(n: L) { this.next = n; } }\nconst A: L = new L(B); const B: L = new L(A);`, /at the top .*constant|used before/);
  refuses('top4', `${P}const G: P = new P(1.5);`, /top4\.wts:2:/);
});

lang('a readonly field that was tested is not null, through readonly fields from a variable or this', () => {
  const g = build('readonly_told', `class N { readonly v: i32; constructor(v: i32) { this.v = v; } }
class Q { readonly n: N | null; readonly q: Q | null; constructor(n: N | null, q: Q | null) { this.n = n; this.q = q; }
  mine(): i32 { if (this.n === null) return -1; return this.n.v; } }
function take(n: N): i32 { return n.v; }
export function one(k: i32): i32 { const q = new Q(k > 0 ? new N(k) : null, null); if (q.n !== null) { return q.n.v + take(q.n); } return q.mine(); }
export function deep(k: i32): i32 {
  const q: Q | null = k == 0 ? null : new Q(null, new Q(k > 1 ? new N(k) : null, null));
  return q !== null && q.q !== null && q.q.n !== null ? q.q.n.v + q.q.mine() : -5;
}
export function early(k: i32): i32 { const q = new Q(new N(k), null); if (q.n === null) return 0; let s = 0; while (s < 10) { s += q.n.v; } return s; }`);
  assert.deepEqual([g.one(4), g.one(0), g.deep(0), g.deep(1), g.deep(3), g.early(4)], [8, -1, -5, -5, 6, 12]);
  const C = 'class N { v: i32 = 1; } class Q { readonly n: N | null = null; m: N | null = null; }\n';
  const no = /may be null|possibly 'null'/;
  refuses('told1', `${C}export function f(q: Q, r: Q): i32 { if (q.n !== null) { q = r; return q.n.v; } return 0; }`, no);
  refuses('told2', `${C}export function f(q: Q, r: Q): i32 { if (q.n !== null) { return r.n.v; } return 0; }`, no);
  refuses('told3', `${C}export function f(q: Q): i32 { if (q.m !== null) { return q.m.v; } return 0; }`, /q\.m may be null/);
  refuses('told4', `${C}export function f(q: Q, r: Q): i32 { let s = 0; if (q.n !== null) { while (s < 9) { s += q.n.v; q = r; } } return s; }`, no);
});

// GC modules: what stops. trap and assert with codes that a table explains, and exceptions.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { CHECKED, CLOSED, OUT, build, buildFiles, refuses, lang, outside as declared, watOf, SUBSET_EXT } from './helpers.mjs';

const REPORTER = `${declared('wts', 'export function fail(code: i32): void;', 'fail')}\n`;
class Failure extends Error { constructor(code) { super(`code ${code}`); this.code = code; } }
const thrower = { wts: { fail: (code) => { throw new Failure(code); } } };
const codeOf = (f) => { try { f(); } catch (e) { if (e instanceof Failure) return e.code; throw e; } return 0; };

lang('trap and assert tell their code to the reporter; the table has the place and the text, the module has not', () => {
  const file = resolve(OUT, 'codes.json');
  const source = `${REPORTER}const enum Code { full = 1, index = 40 }
    @open class A { v: i32 = 3; } class B extends A { w: i32 = 8; }
    function pick<T>(a: T[], i: i32): T { assert(i >= 0 && i < a.length, Code.index, "no such \\"place\\""); return a[i]; }
    export function at(i: i32): i32 { const a = new Array<i32>(2), b = new Array<f64>(2); pick<f64>(b, 0); a[1] = 7; return pick<i32>(a, i); }
    export function full(n: i32): i32 { if (n > 3) trap(Code.full); return n; }
    export function own(n: i32): i32 { assert(n != 1, "one"); if (n == 2) trap("two"); return n == 3 ? trap("three") : n; }
    export function given(n: i32): void { trap(n * 2); }
    export function known(k: i32): i32 { const a: A = k == 0 ? new A() : new B(); assert(a instanceof B, "a B"); return a.w; }`;
  for (const passes of [[], CLOSED]) {
    const g = buildFiles('codes', { [`codes${SUBSET_EXT}`]: source }, { passes, imports: thrower, args: ['--codes', file] });
    assert.deepEqual([g.at(1), g.full(3), g.own(0), g.known(1)], [7, 3, 0, 8]);
    assert.deepEqual([() => g.at(2), () => g.full(4), () => g.own(1), () => g.own(2), () => g.own(3), () => g.given(35), () => g.known(0)].map(codeOf), [40, 1, 2, 3, 4, 70, 5]);
  }
  const rows = JSON.parse(readFileSync(file, 'utf8'));
  assert.deepEqual(rows.map((r) => [r.code, r.message]), [[40, 'no such "place"'], [1, ''], [2, 'one'], [3, 'two'], [4, 'three'], [5, 'a B']]);
  assert.match(rows[0].at, /codes\/codes\.\w+:4:43$/);
  assert.ok(!/place|three/.test(readFileSync(resolve(OUT, 'codes.wasm'), 'latin1')));
});

lang('without a reporter there is no import and no code: unreachable alone', () => {
  const g = build('silent', 'export function f(n: i32): i32 { assert(n > 0, "more than none"); return 10 / n; }');
  assert.equal(g.f(5), 2);
  assert.throws(() => g.f(-1), WebAssembly.RuntimeError);
  assert.ok(!/import|i32\.const 1\b/.test(watOf('silent')));
  refuses('w1', 'export function f(s: i32): void { trap(s, "why"); }', /a message is for a code that is known here/);
  refuses('w2', 'export function f(): void { trap(); }', CHECKED ? /./ : /trap takes a code or a message/);
  refuses('w3', `${declared('wts', 'export function fail(code: f64): void;', 'fail')}\nexport function f(): void { trap(1); }`, /the reporter takes the code/);
});

lang('throw, try and catch: one tag that carries the object; what is caught is asked with instanceof', () => {
  const source = `
    @open class Fault { code: i32; constructor(code: i32) { this.code = code; } }
    class Deep extends Fault { more: i32 = 100; }
    class Other { n: i32 = 7; }
    let left: i32 = 0;
    function may(k: i32): i32 { if (k == 1) throw new Fault(11); if (k == 2) throw new Deep(12); if (k == 3) throw new Other(); if (k == 4) trap(9); return k; }
    export function f(k: i32): i32 {
      let r = 0;
      try { r = may(k); r += 1000; } catch (e) { if (e instanceof Deep) r = e.code + e.more; else if (e instanceof Fault) r = e.code; else throw e; }
      return r;
    }
    export function outer(k: i32): i32 { try { return f(k); } catch (e) { return e instanceof Other ? e.n : -1; } }
    export function loop(): i32 { let s = 0; for (let i = 0; i < 4; i++) { try { if (i == 0) continue; may(i); if (i == 3) break; } catch { s += 10; continue; } s += 1; } return s; }
    export function nested(): i32 { try { try { throw new Fault(1); } catch (e) { throw new Fault(2); } } catch (e) { return (e as Fault).code; } }
    export function call(k: i32): i32 { try { outside(k); return 1; } catch (e) { return 2; } }
    ${declared('env', 'export function outside(k: i32): void;', 'outside')}`;
  const outside = (k) => { if (k) throw new RangeError('of JavaScript'); };
  for (const passes of [[], CLOSED]) {
    const g = buildFiles('thrown', { [`thrown${SUBSET_EXT}`]: source }, { passes, imports: { env: { outside } } });
    assert.deepEqual([0, 1, 2].map(g.f), [1000, 11, 112]);
    assert.throws(() => g.f(3), WebAssembly.Exception);
    assert.deepEqual([g.outer(3), g.outer(1), g.loop(), g.nested(), g.call(0)], [7, 11, 30, 2, 1]);
    assert.throws(() => g.call(1), RangeError, 'an exception of JavaScript goes past it');
    if (!passes.length) assert.throws(() => g.outer(4), WebAssembly.RuntimeError, 'so does a trap');
  }
  assert.equal(watOf('thrown').match(/\(tag /g).length, 1);
  assert.ok(!/\(tag /.test(watOf('silent')), 'no tag where nothing is thrown');
  refuses('h1', 'export function f(): void { throw 1; }', /what is thrown is an object of a class/);
  assert.ok(buildFiles('h2', { [`h2${SUBSET_EXT}`]: 'export function f(): void { try { } finally { } }' }).f);
  refuses('h3', '@open class A { n: i32 = 0; }\nexport function f(): i32 { try { return 1; } catch (e) { return e.n; } }', CHECKED ? /./ : /e\.n: no field/);
});

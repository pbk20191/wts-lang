// GC modules: strings are those of JavaScript, by the JS string builtins, or by the same imports from the shell's polyfill.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
// The polyfill of the strings is the host project's (shell/src/js_string.ts), not the language's: held against it only inside that checkout.
import { existsSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
const POLYFILL = resolve(import.meta.dirname, '../../shell/src/js_string.ts');
const { jsStringPolyfill } = existsSync(POLYFILL) ? await import(pathToFileURL(POLYFILL).href) : {};
import { CLOSED, G, OUT, STRINGS, asJs, build, opt, refuses, lang, watOf } from './helpers.mjs';

const SOURCE = `
  const TITLE = "Warp \\"é\\" \\\\ 끝 \\u{1F642}\\n";
  class Label { static readonly NONE = "none"; text: string = Label.NONE; note: string | null = null; }
  let last: string = "";
  function name(k: i32, or: string = "?"): string { return k == 0 ? TITLE : k == 1 ? "one" : or; }
  export function text(k: i32): string { return name(k) + "!" + name(k, "x"); }
  export function same(a: string, b: string): i32 { return (a === b ? 1 : 0) + (a !== b ? 10 : 0) + (a < b ? 100 : 0) + (a >= b ? 1000 : 0); }
  export function part(s: string, a: i32, b: i32): string { return s.substring(a, b) + "|" + s.substring(a); }
  export function hash(s: string): i32 { let h = 7; for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) & 0xffffff; return h; }
  export function shown(n: i32, who: string): string { return \`\${who}: \${n} of \${n * 2}\`; }
  export function bare(n: i32): string { return \`\${n}\`; }
  export function none(): string { return \`\`; }
  export function label(): string { const l = new Label(); const before = l.text; l.text += "+"; l.note = l.text; last = l.text; return before + last + (l.note === null ? "null" : l.note!); }
  export function made(c: i32): string { return String.fromCharCode(c) + "a"; }
  export function later(s: string): i32 { const f = (): i32 => s.length; const a = new Array<string>(2); a[0] = s; return f() * 10 + a[0].length; }`;
const CHARS = `
  export function upper(s: string): string { const a = new Array<u16>(s.length + 1); const n = intoCharCodeArray(s, a, 1); a[0] = 95; for (let i = 1; i <= n; i++) if (a[i] >= 97 && a[i] <= 122) a[i] -= 32; return fromCharCodeArray(a, 0, n + 1); }
  export function $wasmI16ArrayGet(a: u16[], i: i32): i32 { return a[i]; }
  export function $wasmI16ArraySet(a: u16[], i: i32, v: i32): void { a[i] = v; }`;
const CALLS = [['text', 0], ['text', 1], ['text', 2], ['same', 'a', 'b'], ['same', 'b', 'a'], ['same', 'é', 'é'], ['same', 'a', 'ab'], ['part', 'loom and warp', 5, 8], ['part', 'loom', 2, 99], ['hash', 'loom \u{1F642}'], ['hash', ''],
  ...[0, 7, -7, 10, 1234567890, 2147483647, -2147483648].map((n) => ['bare', n]), ['shown', 21, 'warp'], ['none'], ['label'], ['made', 0xac00], ['later', 'four']];

/** The same module where the browser has no builtins: every import is a function, every literal a global. */
function polyfilled(name) {
  let exports;
  const imports = { 'wasm:js-string': jsStringPolyfill(() => exports), '': new Proxy({}, { get: (_, text) => text }) };
  return exports = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(resolve(OUT, `${name}.wasm`))), imports).exports;
}

lang('strings: what JavaScript gives, by the builtins and by the polyfill, as written and closed', () => {
  const want = CALLS.map(([f, ...a]) => asJs(SOURCE)[f](...a));
  for (const [name, passes] of [['text', []], ['text.closed', CLOSED]]) {
    for (const g of [build(name, SOURCE + CHARS, passes), ...(jsStringPolyfill ? [polyfilled(name)] : [])]) {
      assert.deepEqual(CALLS.map(([f, ...a]) => g[f](...a)), want);
      assert.equal(g.upper('warp \u00e9z'), '_WARP \u00e9Z');
      assert.throws(() => g.part(null, 0, 1), WebAssembly.RuntimeError);
    }
  }
  assert.throws(() => build('text.out', 'export function f(s: string): i32 { return s.charCodeAt(3); }').f('abc'), WebAssembly.RuntimeError, 'outside it traps, as an array does');
});

lang('strings: the passes by which dart2wasm lifts and lowers its own strings take ours along', () => {
  const at = (f) => resolve(OUT, f);
  opt([at('text.wat'), ...G, '--enable-strings', '--closed-world', '--traps-never-happen', '--string-lifting', '--pass-arg=string-constants-module@', '-Os', '--gufa', '-Os', '--string-lowering-magic-imports-assert', '-Os', '-o', at('text.lifted.wasm')]);
  const g = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(at('text.lifted.wasm')), STRINGS), {}).exports;
  assert.deepEqual(CALLS.map(([f, ...a]) => g[f](...a)), CALLS.map(([f, ...a]) => asJs(SOURCE)[f](...a)));
});

lang('strings: null is a value of === and !==, equal to itself alone, and each side is read once', () => {
  // the builtin "equals" traps on a null beside a string in JavaScriptCore (Safari 27.4, Bun 1.5.0)
  const source = `
    let reads: i32 = 0;
    function read(s: string | null): string | null { reads++; return s; }
    export function same(a: string | null, b: string | null): i32 { reads = 0; return (read(a) === read(b) ? 1 : 0) + (read(a) !== read(b) ? 10 : 0) + reads * 100; }
    export function one(a: string | null): i32 { return (a === "a" ? 1 : 0) + ("a" !== a ? 10 : 0); }
    export function unset(s: string): i32 { const a = new Array<string>(1); return (a[0] === s ? 1 : 0) + (a[0] !== s ? 10 : 0); }`;
  for (const [name, passes] of [['text.null', []], ['text.null.closed', CLOSED]]) {
    const g = build(name, source, passes);
    for (const [a, b] of [[null, null], [null, 'a'], ['a', null], [null, ''], ['', null], ['a', 'a'], ['a', 'b']]) {
      assert.equal(g.same(a, b), 400 + (a === b ? 1 : 10), `${a} === ${b}`);
    }
    assert.deepEqual([g.one(null), g.one('a'), g.one('b'), g.unset('a'), g.unset('')], [10, 1, 10, 10, 10]);
  }
});

lang('strings: only what is used is imported, and nothing where none is', () => {
  build('text.few', 'export function f(s: string): i32 { return s.length; }');
  assert.deepEqual(watOf('text.few').match(/\(import .*/g), ['(import "wasm:js-string" "length" (func $js-string.length (param externref) (result i32)))']);
  assert.ok(!/i32\.text/.test(watOf('text.few')));
  build('text.not', 'export function f(a: i32): i32 { return a + 1; }');
  assert.ok(!/string|import/.test(watOf('text.not')));
  refuses('q1', 'export function f(a: string, n: i32): string { return a + n; }', /string \+ i32: both sides/);
  refuses('q2', 'export function f(n: f64): string { return `${n}`; }', /this is f64: nothing in Wasm writes one as text/);
  refuses('q3', 'export function f(s: string): string { return s.trim(); }', /trim of a string is not in the subset/);
  refuses('q4', 'export function f(s: string): string { return s[0]; }', /what is indexed is an array/);
  refuses('q5', 'export function f(): string { return "\\ud800"; }', /half a surrogate pair/);
  refuses('q6', 'export function f(s: string): bool { return s === 1; }', /string compared with|references are equal|compared with null only/);
});

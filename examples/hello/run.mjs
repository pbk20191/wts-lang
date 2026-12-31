// Builds hello.wts and runs it in Node (24 or later: Wasm GC and the string builtins). Needed: the compiler (env WTSC, the one of
// the archive this came in, or `cargo build --release` in ../../compiler) and Binaryen's wasm-opt, which makes the binary of the text (env WASM_OPT, or on the PATH).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const here = import.meta.dirname, exe = process.platform === 'win32' ? '.exe' : '';
const handedOut = resolve(here, `../../wtsc${exe}`);
const wtsc = process.env.WTSC ?? (existsSync(handedOut) ? handedOut : resolve(here, `../../compiler/target/release/wtsc${exe}`));
if (!existsSync(wtsc)) { console.error(`no compiler at ${wtsc}: cargo build --release in compiler/, or set WTSC`); process.exit(2); }
const wasmOpt = process.env.WASM_OPT ?? 'wasm-opt';
const out = mkdtempSync(join(tmpdir(), 'wts-hello-'));
const run = (tool, args) => { const r = spawnSync(tool, args, { encoding: 'utf8' }); if (r.error) throw r.error; if (r.status !== 0) { console.error(r.stderr); process.exit(1); } };
try {
  // text first (WAT), then the binary: wtsc adds nothing, wasm-opt is told the features and no pass
  run(wtsc, [join(here, 'hello.wts'), '--features=jsStringImports', '-o', join(out, 'hello.wat')]);
  run(wasmOpt, [join(out, 'hello.wat'), '--enable-gc', '--enable-simd', '--enable-reference-types', '--enable-nontrapping-float-to-int', '--enable-bulk-memory', '--enable-mutable-globals', '--enable-exception-handling', '-o', join(out, 'hello.wasm')]);
  const said = [];
  // a string is one of JavaScript: its operations are the builtins, a text of the source an imported constant (module '')
  const module = new WebAssembly.Module(readFileSync(join(out, 'hello.wasm')), { builtins: ['js-string'], importedStringConstants: '' });
  const { make, add, greet, fib } = new WebAssembly.Instance(module, { host: { print: (text) => { said.push(text); console.log(text); } } }).exports;
  const greeter = make();
  add(greeter, 'world');
  add(greeter, 'Wasm GC');
  assert.equal(greet(greeter), 2);
  assert.deepEqual(said, ['Hello, world!', 'Hello, Wasm GC!']);
  assert.equal(fib(20), 6765);
  console.log(`fib(20) = ${fib(20)}`);
} finally { rmSync(out, { recursive: true, force: true }); }

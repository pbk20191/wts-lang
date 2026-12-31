// PROBE: the core of wtsc as Wasm, in Node, held against the native binary byte for byte.
// node run.mjs <wtsc.wasm> <entry.wts> [--export-all] [--import name=path ..]
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { brotliCompressSync, constants } from 'node:zlib';

const [wasmFile, entry, ...rest] = process.argv.slice(2);
const HERE = import.meta.dirname, EXE = process.platform === 'win32' ? '.exe' : '';
const WTSC = process.env.WTSC ?? resolve(HERE, `../compiler/target/release/wtsc${EXE}`);
const exportAll = rest.includes('--export-all');
const imports = rest.filter((a) => a.startsWith('--import=')).map((a) => a.slice(9).split('=')).map(([n, p]) => [n, resolve(p)]);
const table = imports.map(([n, p]) => `--import=${n}=${p}`), flagsNative = exportAll ? ['--export-all'] : [];
/** D:\a\b -> /D/a/b: the target has paths of Unix. */
const virtual = (p) => '/' + resolve(p).replaceAll('\\', '/').replace(':', '');

const listed = spawnSync(WTSC, ['files', resolve(entry), ...table], { encoding: 'utf8' });
if (listed.status !== 0) throw new Error(listed.stderr);
const files = listed.stdout.split(/\r?\n/).filter(Boolean);
const texts = files.map((f) => [virtual(f), readFileSync(f)]);
const bytesIn = texts.reduce((n, [, t]) => n + t.length, 0);

const t0 = performance.now();
const native = spawnSync(WTSC, [resolve(entry), ...table, ...flagsNative], { maxBuffer: 2 ** 30 });
const nativeMs = performance.now() - t0;
if (native.status !== 0) throw new Error(String(native.stderr));

const bytes = readFileSync(wasmFile);
const t1 = performance.now();
const module = new WebAssembly.Module(bytes);
const t2 = performance.now();
function once() {
  const x = new WebAssembly.Instance(module, {}).exports, enc = new TextEncoder();
  const put = (b) => { const p = x.wtsc_alloc(b.length); new Uint8Array(x.memory.buffer, p, b.length).set(b); return [p, b.length]; };
  const s = (t) => put(enc.encode(t));
  const start = performance.now(), before = x.memory.buffer.byteLength;
  for (const [path, text] of texts) x.wtsc_file(...s(path), ...put(text));
  for (const [n, p] of imports) x.wtsc_import(...s(n), ...s(virtual(p)));
  x.wtsc_entry(...s(virtual(entry)));
  const loaded = x.memory.buffer.byteLength;
  const code = x.wtsc_compile(exportAll ? 1 : 0);
  const out = Buffer.from(new Uint8Array(x.memory.buffer, x.wtsc_out_ptr(), x.wtsc_out_len()));
  return { code, out, ms: performance.now() - start, before, loaded, peak: x.memory.buffer.byteLength };
}
const first = once(), runs = [first, once(), once(), once(), once()];
const best = Math.min(...runs.map((r) => r.ms));
if (first.code !== 0) { console.log('wasm refused:', first.out.toString().slice(0, 600)); process.exit(1); }
const same = Buffer.compare(first.out, native.stdout) === 0;
const MiB = (n) => (n / 2 ** 20).toFixed(1) + ' MiB';
console.log(JSON.stringify({
  entry, files: files.length, sourceBytes: bytesIn, watBytes: native.stdout.length, sameAsNative: same,
  wasm: { raw: bytes.length, brotli: brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length } }).length },
  memory: { fresh: MiB(first.before), sourcesIn: MiB(first.loaded), peak: MiB(first.peak) },
  ms: { nativeProcess: +nativeMs.toFixed(0), wasmModuleCompile: +(t2 - t1).toFixed(0), wasmFirst: +first.ms.toFixed(0), wasmBestOf5: +best.toFixed(0) },
}, null, 1));
if (!same) {
  const a = first.out, b = native.stdout; let i = 0; while (i < a.length && a[i] === b[i]) i++;
  console.log('first difference at byte', i, '\nwasm:  ', JSON.stringify(a.subarray(i - 60, i + 100).toString()), '\nnative:', JSON.stringify(b.subarray(i - 60, i + 100).toString()));
}

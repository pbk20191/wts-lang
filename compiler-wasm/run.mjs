// The compiler of the browser (src/lib.rs, server.mjs) in Node, held against the native binary byte for byte, with its size and time.
// node run.mjs <wtsc_wasm.wasm> <entry.wts> [--export-all] [--import=name=path ..]
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { brotliCompressSync, constants } from 'node:zlib';
import { WtsServer, virtual } from './server.mjs';

const [wasmFile, entry, ...rest] = process.argv.slice(2);
const HERE = import.meta.dirname, EXE = process.platform === 'win32' ? '.exe' : '';
const WTSC = process.env.WTSC ?? resolve(HERE, `../compiler/target/release/wtsc${EXE}`);
const exportAll = rest.includes('--export-all');
const imports = rest.filter((a) => a.startsWith('--import=')).map((a) => a.slice(9).split('=')).map(([n, p]) => [n, resolve(p)]);
const table = imports.map(([n, p]) => `--import=${n}=${p}`), flagsNative = exportAll ? ['--export-all'] : [];

const listed = spawnSync(WTSC, ['files', resolve(entry), ...table], { encoding: 'utf8' });
if (listed.status !== 0) throw new Error(listed.stderr);
const files = listed.stdout.split(/\r?\n/).filter(Boolean);
const texts = files.map((f) => [virtual(f), readFileSync(f)]);
const bytesIn = texts.reduce((n, [, t]) => n + t.length, 0);

const t0 = performance.now();
const native = spawnSync(WTSC, [resolve(entry), ...table, ...flagsNative], { maxBuffer: 2 ** 30, env: { ...process.env, WTSC_CACHE: 'off' } });
const nativeMs = performance.now() - t0;
if (native.status !== 0) throw new Error(String(native.stderr));

const bytes = readFileSync(wasmFile);
const t1 = performance.now();
const module = new WebAssembly.Module(bytes);
const t2 = performance.now();
async function once() {
  const server = await WtsServer.start(module);
  const start = performance.now(), before = server.x.memory.buffer.byteLength;
  for (const [path, text] of texts) server.file(path, text);
  const loaded = server.x.memory.buffer.byteLength;
  const made = server.compile([virtual(resolve(entry))], imports.map(([n, p]) => [n, virtual(p)]), exportAll ? 1 : 0);
  return { made, ms: performance.now() - start, before, loaded, peak: server.x.memory.buffer.byteLength };
}
const runs = [];
for (let i = 0; i < 5; i++) runs.push(await once());
const first = runs[0], best = Math.min(...runs.map((r) => r.ms));
if (!first.made.ok) { console.log('wasm refused:', first.made.text.slice(0, 600)); process.exit(1); }
const out = Buffer.from(first.made.text), same = Buffer.compare(out, native.stdout) === 0;
const MiB = (n) => (n / 2 ** 20).toFixed(1) + ' MiB';
console.log(JSON.stringify({
  entry, files: files.length, sourceBytes: bytesIn, watBytes: native.stdout.length, sameAsNative: same,
  wasm: { raw: bytes.length, brotli: brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length } }).length },
  memory: { fresh: MiB(first.before), sourcesIn: MiB(first.loaded), peak: MiB(first.peak) },
  ms: { nativeProcess: +nativeMs.toFixed(0), wasmModuleCompile: +(t2 - t1).toFixed(0), wasmFirst: +first.ms.toFixed(0), wasmBestOf5: +best.toFixed(0) },
}, null, 1));
if (!same) {
  let i = 0; while (i < out.length && out[i] === native.stdout[i]) i++;
  console.log('first difference at byte', i, '\nwasm:  ', JSON.stringify(out.subarray(i - 60, i + 100).toString()), '\nnative:', JSON.stringify(native.stdout.subarray(i - 60, i + 100).toString()));
  process.exit(1);
}

// What the tests take from Node, in a Worker of a browser: files and programs are asked of the server of ../browser.mjs, one after another
// (a request that is waited for, as spawnSync is); what is Wasm runs here.
const root = new URL('..', import.meta.url).href;
function ask(what, bytes = false) {
  const r = new XMLHttpRequest();
  r.open('POST', `${root}do`, false);
  if (bytes) r.responseType = 'arraybuffer';
  r.send(JSON.stringify(what));
  if (r.status !== 200) throw new Error(bytes ? new TextDecoder().decode(r.response) : r.responseText);
  return bytes ? new Uint8Array(r.response) : JSON.parse(r.responseText);
}

const start = ask({ do: 'start' }), atEnd = [];
export const process = { env: start.env, platform: start.platform, pid: start.pid, execPath: 'node', cwd: () => start.cwd, on: (what, f) => { if (what === 'exit') atEnd.push(f); } };
globalThis.process = process;

// node:child_process, node:fs, node:os, node:module, node:url
export const spawnSync = (command, args = [], options = {}) => ask({ do: 'run', command, args, env: options.env ?? process.env, cwd: options.cwd });
/** A program that runs while this thread goes on: what it said comes when it ends (several at once are several requests). */
export function spawn(command, args = [], options = {}) {
  const on = { data: [[], []], error: [], close: [] };
  const stream = (i) => ({ on: (what, f) => { if (what === 'data') on.data[i].push(f); } });
  const child = { stdout: stream(0), stderr: stream(1), on: (what, f) => { on[what]?.push(f); return child; } };
  fetch(`${root}do`, { method: 'POST', body: JSON.stringify({ do: 'run', command, args, env: options.env ?? process.env, cwd: options.cwd }) })
    .then((r) => (r.ok ? r.json() : r.text().then((t) => { throw new Error(t); })))
    .then((r) => {
      if (r.error) return on.error.forEach((f) => f(new Error(r.error.message)));
      [r.stdout, r.stderr].forEach((text, i) => { if (text) on.data[i].forEach((f) => f(text)); });
      on.close.forEach((f) => f(r.status));
    }, (e) => on.error.forEach((f) => f(e)));
  return child;
}
const inText = (bytes, as) => (as === 'latin1' ? Array.from(bytes, (b) => String.fromCharCode(b)).join('') : new TextDecoder().decode(bytes));
export function readFileSync(path, options) {
  const bytes = ask({ do: 'read', path }, true), as = options?.encoding ?? options;
  return as ? inText(bytes, as) : bytes;
}
export const writeFileSync = (path, data) => ask({ do: 'write', path, ...(typeof data === 'string' ? { text: data } : { bytes: Array.from(new Uint8Array(data.buffer ?? data, data.byteOffset ?? 0, data.byteLength)) }) });
export const existsSync = (path) => ask({ do: 'exists', path });
export const readdirSync = (path) => ask({ do: 'list', path });
export const mkdirSync = (path) => ask({ do: 'mkdir', path });
export const mkdtempSync = (path) => ask({ do: 'mkdtemp', path });
export const rmSync = (path) => ask({ do: 'rm', path });
export const copyFileSync = (from, to) => ask({ do: 'copy', from, to });
export const cpSync = (from, to) => ask({ do: 'copyAll', from, to });
export const tmpdir = () => start.tmp;
export const stripTypeScriptTypes = (text) => ask({ do: 'strip', text });
export class SourceMap { constructor(map) { this.map = map; } findEntry(line, column) { return ask({ do: 'place', map: this.map, line, column }); } }
export const pathToFileURL = (path) => ({ href: `${root}file?${encodeURIComponent(path)}` });
export const fileURLToPath = (url) => decodeURIComponent(new URL(url).search.slice(1));

// node:path, as much as is used
const windows = start.platform === 'win32', isWhole = (p) => (windows ? /^([a-z]:)?[\\/]/i : /^\//).test(p);
export function resolve(...parts) {
  let path = '';
  for (const p of [start.cwd, ...parts]) path = isWhole(p) ? p : `${path}/${p}`;
  const out = [];
  for (const p of path.split(windows ? /[\\/]+/ : /\/+/)) if (p === '..') out.pop(); else if (p !== '.' && p !== '') out.push(p);
  return windows ? out.join('\\') : `/${out.join('/')}`;
}
export const join = (...parts) => resolve(...parts);
export const dirname = (path) => resolve(path, '..');
export const basename = (path) => path.split(windows ? /[\\/]/ : /\//).pop();
// the cache of wasm-opt of the tests (helpers.mjs) is Node's alone: a page keeps nothing, and these are only named
const none = (name) => () => { throw new Error(`${name}: not in a page`); };
export const renameSync = none('renameSync'), statSync = none('statSync'), utimesSync = none('utimesSync'), createHash = none('createHash');

// node:worker_threads: a thread that runs a text. One stands ready, since a browser may start one only when this thread rests, which a test that waits on a memory does not.
const BODY = `onmessage = ({ data: { code, workerData } }) => { onmessage = null; new Function('require', code)(() => ({ workerData, parentPort: { postMessage: (m) => postMessage(m) } })); }; postMessage('ready');`;
const spare = [];
async function prepare() {
  const w = new globalThis.Worker(URL.createObjectURL(new Blob([BODY], { type: 'text/javascript' })));
  await new Promise((done, fail) => { w.onmessage = done; w.onerror = fail; });
  spare.push(w);
}
export class Worker {
  constructor(code, { workerData }) { this.it = spare.pop(); if (!this.it) throw new Error('no thread stands ready'); this.it.postMessage({ code, workerData }); }
  once(what, f) { this.it.addEventListener(what, (e) => f(what === 'message' ? e.data : new Error(e.message)), { once: true }); }
  async terminate() { this.it.terminate(); }
}

// node:assert/strict
const shown = (v) => { try { return typeof v === 'string' ? v.slice(0, 600) : JSON.stringify(v, (_, x) => (typeof x === 'bigint' ? `${x}n` : Object.is(x, -0) ? '-0' : typeof x === 'number' && !Number.isFinite(x) ? String(x) : x))?.slice(0, 600) ?? String(v); } catch { return String(v); } };
const fail = (message, otherwise) => { throw message instanceof Error ? message : new Error(`${message ? `${message}: ` : ''}${otherwise}`); };
function same(a, b) {
  if (Object.is(a, b)) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b) || ArrayBuffer.isView(a) !== ArrayBuffer.isView(b)) return false;
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((k) => Object.hasOwn(b, k) && same(a[k], b[k]));
}
function fits(error, want) {
  if (want === undefined) return true;
  if (want instanceof RegExp) return want.test(String(error));
  if (typeof want === 'function') return (want.prototype !== undefined && error instanceof want) || (want !== Error && !Error.isPrototypeOf(want) && !want.prototype && want(error) === true);
  return Object.entries(want).every(([k, v]) => (v instanceof RegExp ? v.test(error[k]) : same(error[k], v)));
}
const caught = (error, want, message) => { if (!fits(error, want)) fail(message, `another error than ${want}: ${error}`); };
export const assert = Object.assign((v, m) => assert.ok(v, m), {
  ok: (v, m) => { if (!v) fail(m, `${shown(v)} is not true`); },
  equal: (a, b, m) => { if (!Object.is(a, b)) fail(m, `${shown(a)} !== ${shown(b)}`); },
  notEqual: (a, b, m) => { if (Object.is(a, b)) fail(m, `${shown(a)} is both`); },
  deepEqual: (a, b, m) => { if (!same(a, b)) fail(m, `${shown(a)} !== ${shown(b)}`); },
  match: (s, re, m) => { if (!re.test(s)) fail(m, `${re} is not in ${shown(s)}`); },
  doesNotMatch: (s, re, m) => { if (re.test(s)) fail(m, `${re} is in ${shown(s)}`); },
  throws: (f, want, m) => { let error, threw = false; try { f(); } catch (e) { error = e; threw = true; } if (!threw) fail(typeof want === 'string' ? want : m, 'nothing was thrown'); if (typeof want !== 'string') caught(error, want, m); },
  rejects: async (p, want, m) => { let error, threw = false; try { await (typeof p === 'function' ? p() : p); } catch (e) { error = e; threw = true; } if (!threw) fail(m, 'it was not rejected'); caught(error, want, m); },
});

// node:test
const tests = [], first = [];
export const test = (name, options, body) => { if (typeof options === 'function') { body = options; options = {}; } tests.push({ name, skip: options.skip, body }); };
export const before = (f) => { first.push(f); };
/** Runs what the file asked for; one result for each test. */
export async function runAll(tell) {
  const end = [];
  try {
    for (const f of first) await f();
    for (const { name, skip, body } of tests) {
      const out = { name, ms: performance.now() };
      if (skip) out.skipped = String(skip);
      else try { if (!spare.length) await prepare(); await body({ after: (f) => end.push(f), skip: (why) => { out.skipped = String(why ?? 'left out'); } }); } catch (e) { out.failed = `${e}\n${e?.stack ?? ''}`; }
      out.ms = Math.round(performance.now() - out.ms);
      tell(out);
    }
  } finally { for (const f of [...end, ...atEnd]) f(); }
}

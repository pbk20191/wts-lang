// The tests in a browser: node test/tools/browser.mjs <chrome | firefox | safari | path of one> [test/lang.test.mjs ..] [--parts=3] [--limit=100]
// The files of ../ run as they are, each in a Worker of a page. What they take from Node is browser/node.mjs, which asks this program for files and for
// the compiler. Nothing is drawn: no GPU is called, neither a card nor one in software.
import { spawn } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { randomBytes } from 'node:crypto';
import { SourceMap, stripTypeScriptTypes } from 'node:module';
import { tmpdir } from 'node:os';
import { basename, join, resolve, sep } from 'node:path';

const WTS = resolve(import.meta.dirname, '../..'), args = process.argv.slice(2), option = (n) => args.find((a) => a.startsWith(`--${n}=`))?.slice(n.length + 3);
const [which = 'chrome', ...asked] = args.filter((a) => !a.startsWith('--'));
const FOUND = {
  chrome: [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/google-chrome', '/usr/bin/chromium', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'],
  firefox: [process.env.FIREFOX, 'C:/Program Files/Mozilla Firefox/firefox.exe', '/usr/bin/firefox', '/Applications/Firefox.app/Contents/MacOS/firefox'],
};
// Safari takes no folder of its own and is not closed again: a window of the one that the user has (macOS)
const isSafari = which === 'safari';
const browser = isSafari ? 'open' : (FOUND[which] ?? [which]).find((p) => p && existsSync(p));
if (!browser) { console.error(`${which} is not found: its path as the first argument, or env ${which.toUpperCase()}`); process.exit(2); }
const isFirefox = /firefox/i.test(basename(browser));
// the editor's server and the debugger of Node run no Wasm of a page, nor does the script that makes a draft of a release
const NOT_HERE = ['lsp.test.mjs', 'wasm_lsp.test.mjs', 'vscode.test.mjs', 'playground.test.mjs', 'debug.test.mjs', 'draft.test.mjs'];
const files = (asked.length ? asked.map((f) => basename(f)) : readdirSync(resolve(WTS, 'test')).filter((f) => f.endsWith('.test.mjs'))).filter((f) => !NOT_HERE.includes(f));

const TOKEN = randomBytes(16).toString('hex'), TMP = tmpdir(), PROGRAMS = /^(wtsc|wasm-opt|wasm-merge|rustc)(\.exe)?$/;
const env = { ...Object.fromEntries(['WTSC', 'WASM_OPT', 'WASM_MERGE'].filter((k) => process.env[k]).map((k) => [k, process.env[k]])) };
/** Only what the tests make for themselves is written. */
const ours = (path) => { const p = resolve(path); if (!p.startsWith(join(TMP, 'wts-lang-'))) throw new Error(`${path}: not a folder of the tests`); return p; };
const run = ({ command, args, env: more, cwd }) => new Promise((done) => {
  if (!PROGRAMS.test(basename(command))) throw new Error(`${command}: not run for a page`);
  const child = spawn(command, args, { env: { ...process.env, ...Object.fromEntries(Object.entries(more).filter(([k]) => /^(WTSC|WTS|WASM)_?/.test(k))) }, cwd: cwd && ours(cwd), windowsHide: true }), out = [[], []];
  child.stdout.on('data', (d) => out[0].push(d)); child.stderr.on('data', (d) => out[1].push(d));
  child.on('error', (e) => done({ status: null, error: { message: e.message }, stdout: '', stderr: '' }));
  child.on('close', (status) => done({ status, stdout: Buffer.concat(out[0]).toString(), stderr: Buffer.concat(out[1]).toString() }));
});
const DO = {
  start: () => ({ env, platform: process.platform, pid: process.pid, cwd: process.cwd(), tmp: TMP }),
  run, read: ({ path }) => readFileSync(path), exists: ({ path }) => existsSync(path), list: ({ path }) => readdirSync(path), strip: ({ text }) => stripTypeScriptTypes(text),
  write: ({ path, text, bytes }) => { writeFileSync(ours(path), text ?? Uint8Array.from(bytes)); return null; },
  mkdir: ({ path }) => { mkdirSync(ours(path), { recursive: true }); return null; },
  mkdtemp: ({ path }) => { ours(path); return mkdtempSync(path); },
  rm: ({ path }) => { rmSync(ours(path), { recursive: true, force: true }); return null; },
  copyAll: ({ from, to }) => { cpSync(from, ours(to), { recursive: true }); return null; },
  place: ({ map, line, column }) => new SourceMap(map).findEntry(line, column),
  copy: ({ from, to }) => { copyFileSync(from, ours(to)); return null; },
};
const SHIM = { 'assert/strict': 'export { assert as default } from "./node.mjs";', test: 'export { test as default, test, before } from "./node.mjs";' };
const PAGE = `<!doctype html><title>wts</title><script type="module">
import { probe } from './probe.mjs';
const list = LIST, tell = (x) => fetch('told', { method: 'POST', body: JSON.stringify(x) });
const one = (file) => new Promise((done) => { const w = new Worker('worker.mjs?' + file, { type: 'module' }), all = [];
  const end = async (more) => { w.terminate(); await tell({ file, results: all, ...more }); done(); };
  w.onmessage = ({ data }) => data.end ? end(data) : all.push(data); w.onerror = (e) => end({ broken: e.message || 'the file is not loaded' }); });
await tell({ agent: navigator.userAgent, isolated: crossOriginIsolated, probe: await probe() });
await Promise.all(Array.from({ length: 5 }, async () => { while (list.length) await one(list.shift()); }));
await tell({ over: true });
</script>`;
const WORKER = `import { runAll } from './shim/node.mjs';
try { await import('./test/' + location.search.slice(1)); await runAll((r) => postMessage(r)); postMessage({ end: true }); } catch (e) { postMessage({ end: true, broken: e + '\\n' + (e?.stack ?? '') }); }`;
/** A module of the tests, with what it takes from Node taken from the shim. */
const served = (path) => readFileSync(path, 'utf8').replace(/(from|import\()\s*'node:([\w/]+)'/g, (_, word, name) => `${word} '/${TOKEN}/shim/${name}.mjs'`).replaceAll('import.meta.dirname', JSON.stringify(resolve(path, '..')));

async function part(list) {
  let over, sawAgent = '';
  const results = [], finished = new Promise((done) => { over = done; });
  const server = createServer(async (request, response) => {
    const send = (body, type) => { response.writeHead(200, { 'content-type': type, 'cache-control': 'no-store', 'cross-origin-opener-policy': 'same-origin', 'cross-origin-embedder-policy': 'require-corp', 'cross-origin-resource-policy': 'same-origin' }); response.end(body); };
    try {
      const url = new URL(request.url, 'http://x');
      if (!url.pathname.startsWith(`/${TOKEN}/`)) { response.writeHead(404); response.end(); return; }
      const name = url.pathname.slice(TOKEN.length + 2), JS = 'text/javascript';
      if (request.method === 'POST') {
        const chunks = [];
        for await (const c of request) chunks.push(c);
        const what = JSON.parse(Buffer.concat(chunks).toString());
        if (name === 'told') { if (what.agent) sawAgent = `${what.agent}${what.isolated ? '' : ' (not isolated: no memory is shared)'}\n${Object.entries(what.probe).map(([k, v]) => `  ${k}: ${v}`).join('\n')}`; else if (what.over) over(); else results.push(what); send('{}', 'application/json'); return; }
        const answer = await DO[what.do](what);
        if (Buffer.isBuffer(answer)) send(answer, 'application/octet-stream'); else send(JSON.stringify(answer), 'application/json');
      } else if (name === '') send(PAGE.replace('LIST', JSON.stringify(list)), 'text/html');
      else if (name === 'probe.mjs') send(readFileSync(resolve(import.meta.dirname, 'browser/probe.mjs')), JS);
      else if (name === 'worker.mjs') send(WORKER, JS);
      else if (name === 'shim/node.mjs') send(readFileSync(resolve(import.meta.dirname, 'browser/node.mjs')), JS);
      else if (name.startsWith('shim/')) send(SHIM[name.slice(5, -4)] ?? `export * from '/${TOKEN}/shim/node.mjs';`, JS);
      else if (name === 'file') {
        const path = resolve(decodeURIComponent(url.search.slice(1)));
        if (!path.startsWith(resolve(WTS, '..') + sep)) throw new Error('not here');
        send(path.endsWith('.ts') ? stripTypeScriptTypes(readFileSync(path, 'utf8')) : readFileSync(path), JS);
      } else if (/^test\/[\w.]+\.mjs$/.test(name)) send(served(resolve(WTS, name)), JS);
      else { response.writeHead(404); response.end(); }
    } catch (e) { response.writeHead(500); response.end(String(e.message)); }
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const profile = mkdtempSync(join(TMP, 'wts-browser-')), url = `http://127.0.0.1:${server.address().port}/${TOKEN}/`;
  if (isFirefox) writeFileSync(join(profile, 'user.js'), [['webgl.disabled', true], ['dom.webgpu.enabled', false], ['layers.acceleration.disabled', true], ['layers.gpu-process.enabled', false], ['media.hardware-video-decoding.enabled', false], ['datareporting.policy.dataSubmissionEnabled', false], ['app.update.enabled', false], ['browser.shell.checkDefaultBrowser', false]].map(([k, v]) => `user_pref("${k}", ${v});`).join('\n'));
  const child = spawn(browser, isSafari ? ['-a', 'Safari', url] : isFirefox ? ['-headless', '-no-remote', '-profile', profile, url]
    : ['--headless=new', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-background-networking', '--disable-gpu', '--disable-gpu-compositing', '--disable-software-rasterizer', '--disable-3d-apis', url], { stdio: 'ignore' });
  const limit = setTimeout(() => over('late'), Number(option('limit') ?? (isSafari ? 300 : 100)) * 1000);
  const how = await Promise.race([finished, new Promise((done) => !isSafari && child.on('exit', (code) => setTimeout(done, 500, `the browser ended (${code})`)))]);
  clearTimeout(limit);
  // the browser that was started here, with its children
  if (process.platform === 'win32') await new Promise((done) => spawn('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' }).on('close', done)); else child.kill();
  server.closeAllConnections(); server.close();
  for (let i = 0; i < 20; i++) try { rmSync(profile, { recursive: true, force: true }); break; } catch { await new Promise((r) => setTimeout(r, 250)); }
  const missing = list.filter((f) => !results.some((r) => r.file === f));
  return { sawAgent, results: [...results, ...missing.map((file) => ({ file, results: [], broken: `no answer (${how ?? 'over'})` }))] };
}

const parts = Math.min(files.length, Number(option('parts') ?? (isSafari ? 1 : 3))), all = await Promise.all(Array.from({ length: parts }, (_, n) => part(files.filter((_, i) => i % parts === n))));
let [passed, failed, skipped] = [0, 0, 0];
for (const { file, results, broken } of all.flatMap((p) => p.results)) {
  for (const r of results) {
    if (r.skipped) { skipped++; console.log(`- ${file}: ${r.name} (${r.skipped})`); } else if (r.failed) { failed++; console.log(`✖ ${file}: ${r.name}\n  ${r.failed.slice(0, 900).replaceAll('\n', '\n  ')}`); } else passed++;
  }
  if (broken) { failed++; console.log(`✖ ${file}: ${broken.slice(0, 900)}`); }
}
console.log(all[0].sawAgent);
console.log(`pass ${passed}, fail ${failed}, skipped ${skipped}; not run in a browser: ${NOT_HERE.join(', ')}`);
process.exit(failed ? 1 : 0);

// The playground (../../playground) in a browser: node test/tools/playground.mjs <chrome | firefox | path of one>. The folder of the
// repository is served as it is, the page opened with ?check, and it tells what it found: what is wrong is shown and taken away as one
// types, hover, definition in another file, completion, and Run, which builds the module in the page and runs it. Monaco comes from
// jsDelivr, so the browser needs the network. Needs compiler-wasm built (profile small).
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { basename, extname, join, resolve, sep } from 'node:path';

const WTS = resolve(import.meta.dirname, '../..'), [which = 'chrome'] = process.argv.slice(2);
const FOUND = {
  chrome: [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/google-chrome', '/usr/bin/chromium', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'],
  firefox: [process.env.FIREFOX, 'C:/Program Files/Mozilla Firefox/firefox.exe', '/usr/bin/firefox', '/Applications/Firefox.app/Contents/MacOS/firefox'],
};
const browser = (FOUND[which] ?? [which]).find((p) => p && existsSync(p));
if (!browser) { console.error(`${which} is not found: its path as the first argument, or env ${which.toUpperCase()}`); process.exit(2); }
const isFirefox = /firefox/i.test(basename(browser));
const TYPES = { '.html': 'text/html', '.mjs': 'text/javascript', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json' };
// what the page may read: the playground and what it takes from the repository
const SERVED = ['playground', 'compiler-wasm/server.mjs', 'compiler-wasm/target/wasm32-unknown-unknown', 'editors/vscode/worker.js'].map((p) => resolve(WTS, p));

let told;
const answered = new Promise((done) => { told = done; });
const server = createServer(async (request, response) => {
  const url = new URL(request.url, 'http://x');
  if (request.method === 'POST' && url.pathname === '/told') {
    const chunks = [];
    for await (const c of request) chunks.push(c);
    response.end('{}');
    told(JSON.parse(Buffer.concat(chunks).toString()));
    return;
  }
  const path = resolve(WTS, `.${decodeURIComponent(url.pathname)}`);
  if (!SERVED.some((p) => path === p || path.startsWith(p + sep)) || !existsSync(path)) { response.writeHead(404); response.end(); return; }
  response.writeHead(200, { 'content-type': TYPES[extname(path)] ?? 'application/octet-stream', 'cache-control': 'no-store' });
  response.end(readFileSync(path));
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
const profile = mkdtempSync(join(tmpdir(), 'wts-playground-')), page = `http://127.0.0.1:${server.address().port}/playground/index.html?check`;
const child = spawn(browser, isFirefox ? ['-headless', '-no-remote', '-profile', profile, page]
  : ['--headless=new', `--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--disable-extensions', '--disable-gpu', page], { stdio: 'ignore' });
const result = await Promise.race([answered, new Promise((done) => setTimeout(done, 180000, { ok: false, error: 'no answer in 180 s' })), new Promise((done) => child.on('exit', (code) => setTimeout(done, 1000, { ok: false, error: `the browser ended (${code})` })))]);
if (process.platform === 'win32') await new Promise((done) => spawn('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' }).on('close', done)); else child.kill();
server.closeAllConnections(); server.close();
for (let i = 0; i < 20; i++) try { rmSync(profile, { recursive: true, force: true }); break; } catch { await new Promise((r) => setTimeout(r, 250)); }
console.log(`playground in ${result.agent ?? which}`);
for (const step of result.steps ?? []) console.log(`  ✔ ${step}`);
if (!result.ok) console.log(`  ✖ ${result.error}`);
// the timers of the race above would keep Node for minutes
process.exit(result.ok ? 0 : 1);

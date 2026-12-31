// WebAssembly TypeScript in VS Code on a machine: starts `wtsc lsp` and shows what it says of each .wts file that is opened or saved
// (client.js). Settings: wts.wtsc (the compiler; default `wtsc` of the PATH), wts.arguments (those of a build that the server passes
// on: ["--import", "lib/=src/lib"]; ${workspaceFolder} is filled in). Where no compiler is named and the PATH has none, the server that
// comes with the extension answers, as in the browser: the Wasm module of compiler-wasm in a worker (wasm.js; dist/ of pack-web.mjs).
// In the browser, web.js is the extension instead.
const vscode = require('vscode');
const { spawn } = require('node:child_process');
const { existsSync } = require('node:fs');
const { delimiter, join } = require('node:path');
const { Worker } = require('node:worker_threads');
const { client } = require('./client.js');
const { wasm } = require('./wasm.js');

/** `wtsc lsp`: messages of `Content-Length: n\r\n\r\n` and n bytes of JSON on its stdin and stdout. */
function connect(received, log, { settings, fill, folder }, gone) {
  const server = spawn(fill(settings.get('wtsc') || 'wtsc'), ['lsp'], { cwd: folder || undefined, stdio: ['pipe', 'pipe', 'pipe'] });
  server.on('error', (e) => { log(`wtsc lsp did not start: ${e.message}. Set wts.wtsc to the compiler.\n`); gone(); });
  server.on('exit', (code) => { log(`wtsc lsp stopped (${code})\n`); gone(); });
  server.stderr.on('data', (chunk) => log(chunk.toString()));
  let bytes = Buffer.alloc(0);
  server.stdout.on('data', (chunk) => {
    bytes = Buffer.concat([bytes, chunk]);
    for (;;) {
      const head = bytes.indexOf('\r\n\r\n');
      if (head < 0) return;
      const length = Number(/Content-Length: (\d+)/i.exec(bytes.subarray(0, head).toString())?.[1]);
      if (!Number.isFinite(length) || bytes.length < head + 4 + length) return;
      const text = bytes.subarray(head + 4, head + 4 + length).toString();
      bytes = bytes.subarray(head + 4 + length);
      try { received(JSON.parse(text)); } catch (e) { log(`wtsc lsp: ${e}\n`); }
    }
  });
  return {
    send(message) {
      if (server.stdin.destroyed) return;
      const text = JSON.stringify(message);
      server.stdin.write(`Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}`);
    },
    stop() { setTimeout(() => server.kill(), 2000).unref(); },
  };
}

const native = {
  name: 'wtsc',
  connect,
  accept: (document) => document.languageId === 'wts' && document.uri.scheme === 'file',
  toServer: (uri) => uri.toString(),
  fromServer: (text) => vscode.Uri.parse(text),
  folder: () => vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? '',
};

/** The worker of the server that comes with the extension, held as a web worker is. */
function made() {
  const worker = new Worker(join(__dirname, 'worker-node.js'));
  const held = { postMessage: (data) => worker.postMessage(data), terminate: () => worker.terminate() };
  worker.on('message', (data) => held.onmessage?.({ data }));
  worker.on('error', (e) => held.onerror?.(e));
  return held;
}
let extension;
const bundled = wasm(vscode, made, () => extension);
// the files of the machine alone, as wtsc sees them: not those of a comparison with git
bundled.accept = native.accept;

const onPath = (name) => (process.env.PATH ?? '').split(delimiter).some((folder) => folder && existsSync(join(folder, process.platform === 'win32' ? `${name}.exe` : name)));
function pick(settings, log) {
  const named = settings.get('wtsc') || 'wtsc';
  if (named !== 'wtsc' || onPath('wtsc') || !existsSync(join(__dirname, 'dist/worker.js'))) return native;
  log('wtsc is not on the PATH: the server that comes with the extension answers. To build, get wtsc, or name it in wts.wtsc.\n');
  return bundled;
}

const { activate, deactivate } = client(vscode, pick);
exports.activate = (context) => { extension = context.extensionUri; return activate(context); };
exports.deactivate = deactivate;

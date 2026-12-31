// WebAssembly TypeScript in VS Code on a machine: starts `wtsc lsp` and shows what it says of each .wts file that is opened or saved
// (client.js). Settings: wts.wtsc (the compiler; default `wtsc` of the PATH), wts.arguments (those of a build that the server passes
// on: ["--import", "lib/=src/lib"]; ${workspaceFolder} is filled in). In the browser, web.js is the extension instead.
const vscode = require('vscode');
const { spawn } = require('node:child_process');
const { client } = require('./client.js');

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

const { activate, deactivate } = client(vscode, {
  connect,
  accept: (document) => document.languageId === 'wts' && document.uri.scheme === 'file',
  toServer: (uri) => uri.toString(),
  fromServer: (text) => vscode.Uri.parse(text),
  folder: () => vscode.workspace.workspaceFolders?.[0]?.uri.fsPath ?? '',
});
exports.activate = activate;
exports.deactivate = deactivate;

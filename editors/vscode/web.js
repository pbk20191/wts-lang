// WebAssembly TypeScript in VS Code for the Web (vscode.dev, github.dev): the language server of compiler-wasm in a web worker
// (worker.js), with the client of client.js. pack-web.mjs writes dist/web.js from this file and client.js (an extension of the web
// is one file), and dist/worker.js and the Wasm module beside it.
//
// The worker has no disk: the .wts files of the workspace are read here (workspace.fs) and given to it, and given again as they
// change; a file that a build looked for and was not given (outside the workspace, the binary of a --wasm) is read when it asks.
// The server knows a file by a path of its own: /<scheme>/<authority>/<path> of the uri, e.g. /vscode-vfs/github/owner/repo/a.wts.
const vscode = require('vscode');

let extension;

const pathOf = (uri) => `/${uri.scheme}/${encodeURIComponent(uri.authority) || '_'}${uri.path}`;
function uriOf(path) {
  const [, scheme, authority, ...rest] = path.split('/');
  return vscode.Uri.from({ scheme, authority: authority === '_' ? '' : decodeURIComponent(authority), path: `/${rest.join('/')}` });
}
const toServer = (uri) => `file://${pathOf(uri).split('/').map(encodeURIComponent).join('/')}`;
const fromServer = (text) => uriOf(text.replace(/^file:\/\//, '').split('/').map(decodeURIComponent).join('/'));

function connect(received, log, _, gone) {
  const worker = new Worker(vscode.Uri.joinPath(extension, 'dist/worker.js').toString(true));
  const queue = [];
  let ready = false, stopped = false;
  const post = (message, transfer) => worker.postMessage(message, transfer ?? []);
  const give = async (uri) => {
    try {
      const bytes = await vscode.workspace.fs.readFile(uri);
      post({ type: 'file', path: pathOf(uri), bytes });
    } catch {
      post({ type: 'gone', path: pathOf(uri) });
    }
  };
  worker.onmessage = async ({ data }) => {
    if (data.type === 'lsp') for (const message of data.messages) received(message);
    else if (data.type === 'log') log(`${data.text}\n`);
    else if (data.type === 'missing') {
      await Promise.all(data.paths.map((p) => give(uriOf(p))));
      post({ type: 'again' });
    }
  };
  worker.onerror = (e) => { log(`the server's worker failed: ${e.message ?? e}\n`); gone(); };
  const watcher = vscode.workspace.createFileSystemWatcher('**/*.wts');
  watcher.onDidCreate(give);
  watcher.onDidChange(give);
  watcher.onDidDelete((uri) => post({ type: 'gone', path: pathOf(uri) }));
  (async () => {
    const wasm = await vscode.workspace.fs.readFile(vscode.Uri.joinPath(extension, 'dist/wtsc_wasm.wasm'));
    post({ type: 'start', wasm }, [wasm.buffer]);
    const found = await vscode.workspace.findFiles('**/*.wts', '**/node_modules/**');
    await Promise.all(found.map(give));
    ready = true;
    for (const message of queue.splice(0)) post({ type: 'lsp', message });
  })().catch((e) => { log(`the server did not start: ${e.message ?? e}\n`); gone(); });
  return {
    send(message) {
      if (stopped) return;
      if (ready) post({ type: 'lsp', message });
      else queue.push(message);
    },
    stop() {
      stopped = true;
      watcher.dispose();
      setTimeout(() => worker.terminate(), 2000);
    },
  };
}

const { activate, deactivate } = client(vscode, {
  connect,
  accept: (document) => document.languageId === 'wts',
  toServer,
  fromServer,
  folder: () => { const f = vscode.workspace.workspaceFolders?.[0]; return f ? pathOf(f.uri) : ''; },
});
exports.activate = (context) => { extension = context.extensionUri; return activate(context); };
exports.deactivate = deactivate;

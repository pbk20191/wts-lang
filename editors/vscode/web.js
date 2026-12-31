// WebAssembly TypeScript in VS Code for the Web (vscode.dev, github.dev): the language server of compiler-wasm in a web worker
// (wasm.js, worker.js), with the client of client.js. pack-web.mjs writes dist/web.js from this file and those two (an extension of the
// web is one file), and dist/worker.js and the Wasm module beside it.
const vscode = require('vscode');

let extension;
const way = wasm(vscode, () => new Worker(vscode.Uri.joinPath(extension, 'dist/worker.js').toString(true)), () => extension);
const { activate, deactivate } = client(vscode, () => way);
exports.activate = (context) => { extension = context.extensionUri; return activate(context); };
exports.deactivate = deactivate;

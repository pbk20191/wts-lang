// The web worker of VS Code for the Web that holds the language server (compiler-wasm, WtsServer of server.mjs, which pack-web.mjs
// puts before this file in dist/worker.js). web.js sends { type: 'start', wasm }, the files as { type: 'file', path, bytes } and
// { type: 'gone', path }, and each message of the editor as { type: 'lsp', message }; what the server sends comes back as
// { type: 'lsp', messages }, and the files it missed as { type: 'missing', paths }, answered by the files and { type: 'again' }.
// The playground (../../playground) asks for { type: 'build', id, entries, imports } and gets { type: 'built', id, ok, wat, bytes, error }.
//
// A fault of the compiler stops the instance (panic = "abort"): another is made, given the files, and told of the open documents as
// they are now; the question that met the fault is answered with an error.
/* global WtsServer */
let module, server, timer;
let start;
const files = new Map(), documents = new Map();
const post = (message) => self.postMessage(message);
const log = (text) => post({ type: 'log', text });

async function again() {
  server = await WtsServer.start(module);
  for (const [path, bytes] of files) server.file(path, bytes);
  if (start) server.message(start);
  const said = [];
  for (const [uri, { version, text }] of documents) said.push(...server.message({ jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: { uri, languageId: 'wts', version, text } } }));
  return said;
}

/** [run] of the server, and what it said; after a fault, the server made anew. */
async function guarded(run, message) {
  try {
    return run();
  } catch (e) {
    log(`the compiler failed (${e.message ?? e}); the server starts again`);
    const said = await again();
    if (message?.id !== undefined) said.push({ jsonrpc: '2.0', id: message.id, error: { code: -32603, message: `the compiler failed: ${e.message ?? e}` } });
    return said;
  }
}

function told(messages) {
  if (messages.length) post({ type: 'lsp', messages });
  const paths = server.missing();
  if (paths.length) post({ type: 'missing', paths });
  clearTimeout(timer);
  if (server.waiting) timer = setTimeout(() => queue(async () => told(await guarded(() => server.tick()))), 300);
}

function remember(message) {
  const params = message.params ?? {}, uri = params.textDocument?.uri;
  if (message.method === 'initialize') start = message;
  else if (message.method === 'textDocument/didOpen') documents.set(uri, { version: params.textDocument.version, text: params.textDocument.text });
  else if (message.method === 'textDocument/didChange') documents.set(uri, { version: params.textDocument.version, text: params.contentChanges.at(-1).text });
  else if (message.method === 'textDocument/didClose') documents.delete(uri);
}

async function handle(data) {
  if (data.type === 'start') {
    module = await WebAssembly.compile(data.wasm);
    server = await WtsServer.start(module);
  } else if (data.type === 'file') {
    files.set(data.path, data.bytes);
    await guarded(() => server.file(data.path, data.bytes));
  } else if (data.type === 'gone') {
    files.delete(data.path);
    await guarded(() => server.gone(data.path));
  } else if (data.type === 'again') {
    server.again();
    told([]);
  } else if (data.type === 'build') {
    // the module of [entries], to run (the playground): its WAT, and the binary of it
    const made = await guarded(() => server.compile(data.entries, data.imports ?? []));
    const binary = made?.ok ? server.wat(made.text) : undefined;
    post({ type: 'built', id: data.id, ok: Boolean(binary?.ok), wat: made?.ok ? made.text : undefined, error: made?.ok ? binary?.text : made?.text ?? 'the compiler failed', bytes: binary?.bytes });
  } else if (data.type === 'lsp') {
    remember(data.message);
    told(await guarded(() => server.message(data.message), data.message));
  }
}

// one at a time, in the order they came
let last = Promise.resolve();
const queue = (job) => { last = last.then(job).catch((e) => log(`wts worker: ${e.stack ?? e}`)); };
self.onmessage = ({ data }) => queue(() => handle(data));

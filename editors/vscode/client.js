// The client of the language server of WebAssembly TypeScript, as both kinds of VS Code hold it: extension.js on a machine, which
// starts `wtsc lsp`, and web.js in the browser (vscode.dev, github.dev), which runs the server of compiler-wasm in a web worker.
// Written by hand, with no package: the server answers few questions, so the client is the few messages below and not
// vscode-languageclient. Nothing here needs Node.
//
// client(vscode, pick) -> { activate(context), deactivate() }; pick(settings, log) is asked at each start and gives the way to the server:
//   name: what activate(..).server says, for a test
//   connect(received, log, { settings, fill, folder }, gone) -> { send(message), stop() }: starts it; [received] takes each of its
//     messages, [log] what it writes besides, [gone] is called when it stopped by itself
//   accept(document): whether the server is told of it
//   toServer(uri) / fromServer(text): a uri of VS Code as the server names it, and back
//   folder(): the path of the first folder of the workspace, as the server knows it (`${workspaceFolder}` of the settings)

exports.client = (vscode, pick) => {
  let way;
  let server;
  let shown;
  let output;
  /** The questions that wait for an answer, by their number. 0 and 1 are the start and the end. */
  const waiting = new Map();
  let asked = 1;
  /** Whether the server answered `initialize`. Until then it takes nothing else, and ends at it: what changes in the documents is not
   *  sent, since each is opened as it is once the server is ready, and the questions of that time are in [early]. */
  let ready = false, early = [];

  const post = (message) => server?.send({ jsonrpc: '2.0', ...message });
  function send(message) {
    if (ready) post(message);
    else if (message.id !== undefined) early.push(message);
  }
  const doc = (document) => ({ uri: way.toServer(document.uri) });
  const rangeOf = (r) => new vscode.Range(r.start.line, r.start.character, r.end.line, r.end.character);
  const locationOf = (l) => new vscode.Location(way.fromServer(l.uri), rangeOf(l.range));

  function ask(method, document, position, more = {}) {
    if (!server || !way.accept(document)) return Promise.resolve(null);
    const id = ++asked;
    return new Promise((done) => {
      waiting.set(id, done);
      send({ id, method, params: { textDocument: doc(document), ...(position ? { position: { line: position.line, character: position.character } } : {}), ...more } });
    });
  }

  const opened = (document) => send({ method: 'textDocument/didOpen', params: { textDocument: { ...doc(document), languageId: 'wts', version: document.version, text: document.getText() } } });
  const changed = (document) => send({ method: 'textDocument/didChange', params: { textDocument: { ...doc(document), version: document.version }, contentChanges: [{ text: document.getText() }] } });
  const saved = (document) => send({ method: 'textDocument/didSave', params: { textDocument: doc(document) } });
  const closed = (document) => send({ method: 'textDocument/didClose', params: { textDocument: doc(document) } });

  function received(message) {
    if (message.id === 0 && message.result) {
      ready = true;
      send({ method: 'initialized', params: {} });
      for (const document of vscode.workspace.textDocuments) if (way.accept(document)) opened(document);
      early.splice(0).forEach(send);
      return;
    }
    if (message.id === 0 && message.error) output.appendLine(`the server did not start: ${message.error.message}`);
    if (waiting.has(message.id)) {
      waiting.get(message.id)(message.result ?? null);
      waiting.delete(message.id);
      return;
    }
    if (message.method === 'window/logMessage') output.appendLine(message.params.message);
    if (message.method !== 'textDocument/publishDiagnostics') return;
    const uri = way.fromServer(message.params.uri);
    shown.set(uri, message.params.diagnostics.map((d) => {
      const at = new vscode.Position(d.range.start.line, d.range.start.character);
      // the server names a place, not a stretch: the word there, or the rest of the line
      const document = vscode.workspace.textDocuments.find((t) => t.uri.toString() === uri.toString());
      const range = document?.getWordRangeAtPosition(at) ?? new vscode.Range(at, document ? document.lineAt(Math.min(at.line, document.lineCount - 1)).range.end : at);
      const out = new vscode.Diagnostic(range, d.message, vscode.DiagnosticSeverity.Error);
      out.source = d.source;
      if (d.code !== undefined) out.code = d.code;
      return out;
    }));
  }

  function start() {
    const settings = vscode.workspace.getConfiguration('wts');
    way = pick(settings, (text) => output.append(text));
    const folder = way.folder();
    const fill = (text) => text.replaceAll('${workspaceFolder}', folder);
    const args = (settings.get('arguments') ?? []).map(fill);
    const mine = way.connect((message) => { if (server !== mine) return; try { received(message); } catch (e) { output.appendLine(`wts: ${e}`); } }, (text) => output.append(text), { settings, fill, folder }, () => { if (server === mine) server = undefined; });
    server = mine;
    ready = false;
    post({ id: 0, method: 'initialize', params: { processId: null, rootUri: null, capabilities: {}, initializationOptions: { arguments: args } } });
  }

  function stop() {
    for (const done of waiting.values()) done(null);
    waiting.clear();
    early = [];
    ready = false;
    if (!server) return;
    post({ id: 1, method: 'shutdown' });
    post({ method: 'exit' });
    const old = server;
    server = undefined;
    old.stop();
  }

  const restart = () => { stop(); shown.clear(); start(); };

  return {
    activate(context) {
      shown = vscode.languages.createDiagnosticCollection('wts');
      output = vscode.window.createOutputChannel('WebAssembly TypeScript');
      start();
      context.subscriptions.push(
        shown, output,
        vscode.languages.registerHoverProvider('wts', { provideHover: async (d, p) => { const r = await ask('textDocument/hover', d, p); return r && new vscode.Hover(new vscode.MarkdownString(r.contents.value), rangeOf(r.range)); } }),
        vscode.languages.registerDefinitionProvider('wts', { provideDefinition: async (d, p) => { const r = await ask('textDocument/definition', d, p); return r && locationOf(r); } }),
        vscode.languages.registerReferenceProvider('wts', { provideReferences: async (d, p, context) => (await ask('textDocument/references', d, p, { context }))?.map(locationOf) }),
        // the kinds of the protocol are counted from 1, those of VS Code from 0
        vscode.languages.registerCompletionItemProvider('wts', { provideCompletionItems: async (d, p) => (await ask('textDocument/completion', d, p))?.map((i) => Object.assign(new vscode.CompletionItem(i.label, i.kind - 1), { detail: i.detail })) }, '.'),
        vscode.languages.registerDocumentSymbolProvider('wts', { provideDocumentSymbols: async (d) => (await ask('textDocument/documentSymbol', d))?.map((s) => new vscode.SymbolInformation(s.name, s.kind - 1, s.containerName ?? '', locationOf(s.location))) }),
        vscode.workspace.onDidChangeTextDocument((e) => { if (way.accept(e.document) && e.contentChanges.length) changed(e.document); }),
        vscode.workspace.onDidOpenTextDocument((d) => { if (way.accept(d)) opened(d); }),
        vscode.workspace.onDidSaveTextDocument((d) => { if (way.accept(d)) saved(d); }),
        vscode.workspace.onDidCloseTextDocument((d) => { if (way.accept(d)) { shown.delete(d.uri); closed(d); } }),
        vscode.workspace.onDidChangeConfiguration((e) => { if (e.affectsConfiguration('wts')) restart(); }),
        vscode.commands.registerCommand('wts.restart', restart),
      );
      return { get server() { return way.name; } };
    },
    deactivate: stop,
  };
};

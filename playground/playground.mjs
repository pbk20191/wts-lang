// The playground of WebAssembly TypeScript: Monaco (from jsDelivr), and the compiler and language server of compiler-wasm in a web
// worker (worker.mjs). Serve the folder above this one (`python3 -m http.server` at the root of the repository) and open
// /playground/; the Wasm module is ./wtsc_wasm.wasm where it was copied, else the one that cargo built:
//   cargo build --profile small --target wasm32-unknown-unknown --manifest-path compiler-wasm/Cargo.toml
import { run } from './run.mjs';
import { SAMPLE } from './sample.mjs';

// ?check (test/tools/playground.mjs): a failure before the check starts is told too
if (new URLSearchParams(location.search).has('check')) {
  const fail = (e) => fetch('/told', { method: 'POST', body: JSON.stringify({ ok: false, agent: navigator.userAgent, error: `${e}\n${e?.stack ?? ''}` }) });
  addEventListener('error', (e) => fail(e.error ?? e.message));
  addEventListener('unhandledrejection', (e) => fail(e.reason));
}

const MONACO = 'https://cdn.jsdelivr.net/npm/monaco-editor@0.52.2/min';
const WASM = ['./wtsc_wasm.wasm', '../compiler-wasm/target/wasm32-unknown-unknown/small/wtsc_wasm.wasm', '../compiler-wasm/target/wasm32-unknown-unknown/release/wtsc_wasm.wasm'];
const ROOT = '/play/';
const $ = (id) => document.getElementById(id);
const state = (text) => { $('state').textContent = text; };

// Monaco's own workers come from another origin: each is a script made here that loads it
self.MonacoEnvironment = { getWorkerUrl: () => URL.createObjectURL(new Blob([`self.MonacoEnvironment = { baseUrl: '${MONACO}/' }; importScripts('${MONACO}/vs/base/worker/workerMain.js');`], { type: 'text/javascript' })) };
self.require.config({ paths: { vs: `${MONACO}/vs` } });
await new Promise((done, failed) => self.require(['vs/editor/editor.main'], done, failed));
const monaco = self.monaco;
monaco.languages.register({ id: 'wts', extensions: ['.wts'] });
// the colours of TypeScript, written here: Monaco's own grammar of TypeScript cannot be loaded for another language
monaco.languages.setMonarchTokensProvider('wts', {
  keywords: ['abstract', 'as', 'break', 'case', 'catch', 'class', 'const', 'continue', 'declare', 'default', 'do', 'else', 'enum', 'export', 'extends', 'false', 'finally', 'for', 'from', 'function', 'get', 'if', 'implements', 'import', 'in', 'instanceof', 'interface', 'let', 'module', 'new', 'null', 'of', 'override', 'private', 'protected', 'public', 'readonly', 'return', 'set', 'static', 'super', 'switch', 'this', 'throw', 'true', 'try', 'type', 'typeof', 'undefined', 'var', 'void', 'while'],
  types: ['i32', 'i64', 'f32', 'f64', 'bool', 'string', 'unknown', 'never', 'v128', 'u8', 'u16', 'u32', 'i8', 'i16'],
  tokenizer: {
    root: [
      [/@[a-zA-Z_]\w*/, 'annotation'],
      [/[a-zA-Z_$][\w$]*/, { cases: { '@keywords': 'keyword', '@types': 'type', '@default': 'identifier' } }],
      [/\/\*/, 'comment', '@comment'],
      [/\/\/.*$/, 'comment'],
      [/\d+(\.\d+)?([eE][-+]?\d+)?/, 'number'],
      [/"([^"\\]|\\.)*"/, 'string'],
      [/'([^'\\]|\\.)*'/, 'string'],
      [/`/, 'string', '@template'],
    ],
    comment: [[/\*\//, 'comment', '@pop'], [/./, 'comment']],
    template: [[/\$\{/, 'delimiter', '@code'], [/`/, 'string', '@pop'], [/./, 'string']],
    code: [[/\}/, 'delimiter', '@pop'], { include: 'root' }],
  },
});
monaco.languages.setLanguageConfiguration('wts', {
  comments: { lineComment: '//', blockComment: ['/*', '*/'] },
  brackets: [['{', '}'], ['[', ']'], ['(', ')']],
  autoClosingPairs: [{ open: '{', close: '}' }, { open: '[', close: ']' }, { open: '(', close: ')' }, { open: '"', close: '"' }, { open: "'", close: "'" }, { open: '`', close: '`' }],
});

// the server
const worker = new Worker(new URL('./worker.mjs', import.meta.url), { type: 'module' });
const waiting = new Map(), builds = new Map();
/** The files that the server has said something of, and how many times. */
const heard = new Map();
let asked = 1;
const send = (message) => worker.postMessage({ type: 'lsp', message: { jsonrpc: '2.0', ...message } });
const ask = (method, params) => new Promise((done) => { const id = ++asked; waiting.set(id, done); send({ id, method, params }); });
const ready = new Promise((done) => {
  worker.onmessage = ({ data }) => {
    if (data.type === 'ready') done();
    else if (data.type === 'log') console.log(`wts: ${data.text}`);
    else if (data.type === 'built') { builds.get(data.id)?.(data); builds.delete(data.id); }
    else if (data.type === 'lsp') for (const m of data.messages) received(m);
  };
});

const models = new Map(Object.entries(SAMPLE).map(([name, text]) => [name, monaco.editor.createModel(text, 'wts', monaco.Uri.parse(`file://${ROOT}${name}`))]));
const modelOf = (uri) => monaco.editor.getModel(monaco.Uri.parse(uri));
const editor = monaco.editor.create($('editor'), { model: models.get('main.wts'), automaticLayout: true, minimap: { enabled: false }, fontSize: 13, theme: matchMedia('(prefers-color-scheme: dark)').matches ? 'vs-dark' : 'vs' });

function received(message) {
  if (waiting.has(message.id)) { waiting.get(message.id)(message.result ?? null); waiting.delete(message.id); return; }
  if (message.method !== 'textDocument/publishDiagnostics') return;
  const model = modelOf(message.params.uri);
  if (!model) return;
  heard.set(model, (heard.get(model) ?? 0) + 1);
  // the server names a place, not a stretch: the word there, or the rest of the line
  monaco.editor.setModelMarkers(model, 'wtsc', message.params.diagnostics.map((d) => {
    const line = d.range.start.line + 1, column = d.range.start.character + 1;
    const word = model.getWordAtPosition({ lineNumber: Math.min(line, model.getLineCount()), column });
    const end = word ? word.endColumn : model.getLineMaxColumn(Math.min(line, model.getLineCount()));
    return { severity: monaco.MarkerSeverity.Error, message: d.message, source: d.source, startLineNumber: line, startColumn: word ? word.startColumn : column, endLineNumber: line, endColumn: Math.max(end, column + 1) };
  }));
  showTabs();
}

const at = (model, position) => ({ textDocument: { uri: model.uri.toString() }, position: { line: position.lineNumber - 1, character: position.column - 1 } });
const rangeOf = (r) => new monaco.Range(r.start.line + 1, r.start.character + 1, r.end.line + 1, r.end.character + 1);
monaco.languages.registerHoverProvider('wts', { provideHover: async (model, position) => { const r = await ask('textDocument/hover', at(model, position)); return r && { contents: [{ value: r.contents.value }], range: rangeOf(r.range) }; } });
monaco.languages.registerDefinitionProvider('wts', { provideDefinition: async (model, position) => { const r = await ask('textDocument/definition', at(model, position)); return r && { uri: monaco.Uri.parse(r.uri), range: rangeOf(r.range) }; } });
monaco.languages.registerReferenceProvider('wts', { provideReferences: async (model, position, context) => (await ask('textDocument/references', { ...at(model, position), context }))?.map((l) => ({ uri: monaco.Uri.parse(l.uri), range: rangeOf(l.range) })) });
monaco.languages.registerDocumentSymbolProvider('wts', { provideDocumentSymbols: async (model) => (await ask('textDocument/documentSymbol', { textDocument: { uri: model.uri.toString() } }))?.map((s) => ({ name: s.name, detail: s.containerName ?? '', kind: s.kind - 1, range: rangeOf(s.location.range), selectionRange: rangeOf(s.location.range), tags: [] })) });
monaco.languages.registerCompletionItemProvider('wts', {
  triggerCharacters: ['.'],
  provideCompletionItems: async (model, position) => {
    const word = model.getWordUntilPosition(position);
    const range = new monaco.Range(position.lineNumber, word.startColumn, position.lineNumber, word.endColumn);
    // the kinds of the protocol and Monaco's differ: a function, a field, a class, the rest as words
    const kind = { 3: monaco.languages.CompletionItemKind.Function, 2: monaco.languages.CompletionItemKind.Method, 5: monaco.languages.CompletionItemKind.Field, 6: monaco.languages.CompletionItemKind.Variable, 7: monaco.languages.CompletionItemKind.Class, 9: monaco.languages.CompletionItemKind.Module, 10: monaco.languages.CompletionItemKind.Property, 13: monaco.languages.CompletionItemKind.Enum, 20: monaco.languages.CompletionItemKind.EnumMember };
    const items = (await ask('textDocument/completion', at(model, position))) ?? [];
    return { suggestions: items.map((i) => ({ label: i.label, kind: kind[i.kind] ?? monaco.languages.CompletionItemKind.Text, detail: i.detail, insertText: i.label, range })) };
  },
});
// a definition in another file opens its tab
monaco.editor.registerEditorOpener({
  openCodeEditor(_, resource, selection) {
    const name = [...models].find(([, m]) => m.uri.toString() === resource.toString())?.[0];
    if (!name) return false;
    show(name);
    if (selection) { const r = monaco.Range.isIRange(selection) ? selection : new monaco.Range(selection.lineNumber, selection.column, selection.lineNumber, selection.column); editor.setSelection(r); editor.revealRangeInCenter(r); }
    return true;
  },
});

function show(name) {
  editor.setModel(models.get(name));
  showTabs();
}
function showTabs() {
  $('tabs').replaceChildren(...[...models].map(([name, model]) => {
    const b = document.createElement('button');
    const wrong = monaco.editor.getModelMarkers({ resource: model.uri }).length;
    b.textContent = wrong ? `${name} (${wrong})` : name;
    b.className = editor.getModel() === model ? 'on' : '';
    b.onclick = () => show(name);
    return b;
  }));
}

// the output and the WAT of the last run
let output = '', wat = '', showing = 'output';
const paint = () => { $('output').textContent = showing === 'output' ? output : wat; $('show-output').className = showing === 'output' ? 'on' : ''; $('show-wat').className = showing === 'wat' ? 'on' : ''; };
$('show-output').onclick = () => { showing = 'output'; paint(); };
$('show-wat').onclick = () => { showing = 'wat'; paint(); };
let builds_made = 0;
let finished;
const ran = new Promise((done) => { finished = done; });
$('run').onclick = async () => {
  const id = ++builds_made;
  state('building…');
  const built = await new Promise((done) => { builds.set(id, done); worker.postMessage({ type: 'build', id, entries: [`${ROOT}main.wts`] }); });
  wat = built.wat ?? '';
  if (!built.ok) { output = built.error; state('the build failed'); showing = 'output'; paint(); return; }
  const lines = [];
  try {
    const { result, exports } = run(built.bytes, (line) => lines.push(line));
    lines.push(result === undefined ? `exports: ${exports.join(', ')} (no main)` : `main() = ${result}`);
    state(`built: ${built.bytes.length} bytes`);
  } catch (e) {
    lines.push(`${e.name}: ${e.message}`);
    state('the module stopped');
  }
  output = lines.join('\n');
  showing = 'output';
  paint();
  finished(output);
};

// start: the module, the files, the server
let wasm;
for (const url of WASM) { const r = await fetch(url).catch(() => null); if (r?.ok) { wasm = new Uint8Array(await r.arrayBuffer()); break; } }
if (!wasm) { state('no compiler: build compiler-wasm (see playground.mjs)'); throw new Error('no wtsc_wasm.wasm'); }
await ready;
worker.postMessage({ type: 'start', wasm }, [wasm.buffer]);
for (const [name, model] of models) worker.postMessage({ type: 'file', path: `${ROOT}${name}`, bytes: model.getValue() });
send({ id: 0, method: 'initialize', params: { capabilities: {}, initializationOptions: { arguments: ['--features=jsStringImports'] } } });
send({ method: 'initialized', params: {} });
let version = 1;
for (const model of models.values()) {
  send({ method: 'textDocument/didOpen', params: { textDocument: { uri: model.uri.toString(), languageId: 'wts', version, text: model.getValue() } } });
  model.onDidChangeContent(() => send({ method: 'textDocument/didChange', params: { textDocument: { uri: model.uri.toString(), version: ++version }, contentChanges: [{ text: model.getValue() }] } }));
}
showTabs();
state('ready');
$('run').disabled = false;

// ?check: what test/tools/playground.mjs asks of a browser, told back to it
async function check() {
  const until = async (what, look, seconds = 60) => {
    for (let i = 0; i < seconds * 10; i++) { const found = look(); if (found) return found; await new Promise((done) => setTimeout(done, 100)); }
    throw new Error(`${what}: not in ${seconds} s`);
  };
  const main = models.get('main.wts'), math = models.get('math.wts'), wrong = (m) => monaco.editor.getModelMarkers({ resource: m.uri });
  const steps = [];
  await until('what the server says of main.wts', () => heard.get(main));
  if (wrong(main).length) throw new Error(`the sample: ${wrong(main).map((m) => m.message).join('; ')}`);
  steps.push('main.wts: nothing wrong');
  const line = main.getLinesContent().findIndex((l) => l.includes('return fib(20)'));
  const position = { lineNumber: line + 1, column: main.getLineContent(line + 1).indexOf('fib') + 2 };
  const hover = await ask('textDocument/hover', at(main, position));
  if (!/function fib\(n: i32\): i32/.test(hover?.contents.value)) throw new Error(`hover: ${JSON.stringify(hover)}`);
  steps.push('hover');
  const there = await ask('textDocument/definition', at(main, position));
  if (!there?.uri.endsWith('/math.wts')) throw new Error(`definition: ${JSON.stringify(there)}`);
  steps.push('definition in math.wts');
  // what may stand where fib stands
  const items = await ask('textDocument/completion', at(main, position));
  if (!items?.some((i) => i.label === 'Greeter')) throw new Error('completion has no Greeter');
  steps.push('completion');
  const text = math.getValue();
  math.setValue(text.replace('return n < 2', 'return "no" < 2'));
  await until('what is wrong in math.wts, a moment after the change', () => wrong(math).length, 20);
  steps.push(`math.wts after a change: ${wrong(math)[0].message.split('\n')[0]}`);
  math.setValue(text);
  await until('nothing wrong again', () => !wrong(math).length, 20);
  $('run').click();
  const out = await Promise.race([ran, until('the run', () => false, 60)]);
  if (!/Hello, world!\nHello, Wasm GC!\ngreeted 2\nmain\(\) = 6765/.test(out)) throw new Error(`run: ${out}`);
  steps.push('run: main() = 6765');
  return { ok: true, agent: navigator.userAgent, steps };
}
if (new URLSearchParams(location.search).has('check')) {
  const tell = (what) => fetch('/told', { method: 'POST', body: JSON.stringify(what) });
  check().then(tell, (e) => tell({ ok: false, agent: navigator.userAgent, error: `${e}\n${e?.stack ?? ''}` }));
}

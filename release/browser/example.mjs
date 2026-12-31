// The compiler as a Wasm module, used from Node (24 or later): two files are given, the module made of them is run, and then the
// language server is asked what is wrong in a third. In a page it is the same, with fetch('wtsc_wasm.wasm') for the bytes.
//   node example.mjs
import { readFileSync } from 'node:fs';
import { WtsServer } from './server.mjs';

const server = await WtsServer.start(readFileSync(new URL('./wtsc_wasm.wasm', import.meta.url)));
// first of all, before a build too: it says the features (here none beyond Wasm GC)
server.message({ jsonrpc: '2.0', id: 0, method: 'initialize', params: { capabilities: {}, initializationOptions: { arguments: [] } } });
// the files, by paths of one's own; the standard library is in the module
server.file('/app/main.wts', `import { List } from 'std/list';
import { twice } from './math';
export function run(n: i32): i32 {
  const l = new List<i32>();
  for (let i = 0; i < n; i++) l.push(twice(i));
  let sum = 0;
  for (const x of l) sum += x;
  return sum;
}
`);
server.file('/app/math.wts', 'export function twice(x: i32): i32 { return x * 2; }\n');
const made = server.compile(['/app/main.wts']);
if (!made.ok) throw new Error(made.text);
// the binary, with no pass of wasm-opt
const binary = server.wat(made.text);
if (!binary.ok) throw new Error(binary.text);
const { instance } = await WebAssembly.instantiate(binary.bytes);
console.log(`run(10) = ${instance.exports.run(10)}`);

// the language server: messages of the protocol in, and those to send out
const text = 'export function f(): i32 { return 1.5; }\n';
server.file('/app/wrong.wts', text);
const said = server.message({ jsonrpc: '2.0', method: 'textDocument/didOpen', params: { textDocument: { uri: 'file:///app/wrong.wts', languageId: 'wts', version: 1, text } } });
while (server.waiting) said.push(...server.tick());
for (const { method, params } of said) if (method === 'textDocument/publishDiagnostics') for (const d of params.diagnostics) console.log(`wrong.wts:${d.range.start.line + 1}: ${d.message}`);

# The compiler of WebAssembly TypeScript, as a Wasm module

`wtsc` and its language server for a page, a web worker or Node, with nothing to install: `wtsc_wasm.wasm` (3.5 MB; 0.7 MB with brotli) and
`server.mjs`, the class `WtsServer` that holds it. An alpha: names and messages may change with each release.

```js
import { WtsServer } from './server.mjs';

const server = await WtsServer.start(await (await fetch('wtsc_wasm.wasm')).arrayBuffer());
server.file('/app/main.wts', 'export function run(n: i32): i32 { return n * 2; }');
const made = server.compile(['/app/main.wts']);           // { ok, text }: the WAT, or what is wrong
const binary = server.wat(made.text);                      // { ok, bytes }: with no pass of wasm-opt
const { instance } = await WebAssembly.instantiate(binary.bytes);
instance.exports.run(21);                                  // 42
```

`node example.mjs` does that with the standard library, and asks the language server what is wrong in a file.

- **Files:** the module has no disk. `file(path, text)` gives it each file that a build may read; `missing()` says which it looked for and was not
  given. The standard library is in it: `import { List } from 'std/list'`.
- **An editor:** `message(json)` takes a message of the Language Server Protocol and gives those to send. `initialize` says the
  features, `initializationOptions: { arguments: ['--features=exceptions,jsStringImports'] }`, for `compile` too: send it before the first build, or
  not at all. A file is given with `file` before it is opened.
- **A fault** of the compiler stops the instance: make another, and give it the files again.

A whole editor made with it is the playground of <https://github.com/pbk20191/wts-lang>; the extension of VS Code has the same module in it.
The licence is in `LICENSE` (MIT + No Capture, MITNC-1.1); those of what others wrote in `THIRD-PARTY-NOTICES.txt` and `RUST-STANDARD-LIBRARY.html`.

# WebAssembly TypeScript for VS Code

Registers `.wts`, colours it with the TypeScript grammar that VS Code has built in (`source.ts`, included by `syntaxes/wts.tmLanguage.json`), and
starts `wtsc lsp`: what the compiler refuses is shown as one types. Hover, go to
definition, references (in the open files and what they import), completion, the outline of a file.

No `npm install`: `client.js` speaks the few messages of the server itself, so `vscode-languageclient` is not needed. `extension.js` is
the extension on a machine (it starts `wtsc lsp`); `web.js` the one of VS Code for the Web (vscode.dev, github.dev), whose server is that of
`../../compiler-wasm` in a web worker (`worker.js`): the same answers, with no program to install. The workspace's `.wts` files are read with
`workspace.fs` and given to it, also in a repository opened on github.dev; a file it looks for and was not given is read when it asks.

For the web the extension is written to `dist/` (one file of the extension, one of the worker, the Wasm module):

    cargo build --profile small --target wasm32-unknown-unknown --manifest-path ../../compiler-wasm/Cargo.toml
    node pack-web.mjs

and tried with `npx @vscode/test-web --extensionDevelopmentPath=. <folder>` (a package of Microsoft, not installed here). CI does that
with each change: `../../test/tools/vscode-web.js` in VS Code for the Web, in Chromium. `../../test/vscode.test.mjs`
runs both extensions in a VS Code made of the parts of the API they use, the worker in a context of its own.

To try it: open this folder in VS Code and press F5 (an Extension Development Host), or link the folder into `~/.vscode/extensions/wts`.
Set `wts.wtsc` to the compiler if `wtsc` is not on the PATH: the one of a release, or `${workspaceFolder}/compiler/target/release/wtsc`.

Not there: a packaged `.vsix` (that needs `vsce`, a package), rename (a file that nothing open leads to would be missed). The extension of a machine
(`extension.js`) is not run in VS Code by a test: the server side is tested by `../../test/lsp.test.mjs` and `../../test/wasm_lsp.test.mjs`, the client by
`../../test/vscode.test.mjs` against a stand-in for VS Code.

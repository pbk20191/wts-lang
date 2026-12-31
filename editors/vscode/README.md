# WebAssembly TypeScript for VS Code

The files `.wts` of [WebAssembly TypeScript](https://github.com/pbk20191/wts-lang): their colours, what the compiler refuses, as it is typed, hover, go
to definition, references (in the open files and what they import), completion, the outline of a file.

**Nothing else is needed to edit.** The language server is in the extension, as a Wasm module, and runs on a machine and in VS Code for the Web
(vscode.dev, github.dev). Where the compiler `wtsc` is on the PATH, or `wts.wtsc` names it, its own server (`wtsc lsp`) answers instead: faster in a
large program, and of the version that builds it. To build, `wtsc` is needed: the [releases](https://github.com/pbk20191/wts-lang/releases) have it.

- **To install:** in the view Extensions, the menu `...`, **Install from VSIX**; or `code --install-extension wts-vscode-<version>.vsix`.
- **`wts.wtsc`:** the compiler, a path or a name of the PATH.
- **`wts.arguments`:** arguments of a build that the server passes on, such as `["--import", "name/=${workspaceFolder}/lib"]`.
- **What the server says of itself** is in the view Output, `WebAssembly TypeScript`: which one answers, and why one did not start.

There is no rename: a file that nothing open leads to would be missed.

## How it is made

No `npm install`: `client.js` speaks the few messages of the server itself, so `vscode-languageclient` is not needed. `extension.js` is
the extension on a machine: it starts `wtsc lsp`, or where there is none the server of `compiler-wasm` in a worker of Node (`worker-node.js`).
`web.js` is the one of VS Code for the Web, which has that server in a web worker. Both reach it by `wasm.js`: the workspace's `.wts` files are read
with `workspace.fs` and given to it, also in a repository opened on github.dev; a file it looks for and was not given is read when it asks.
The colours are the TypeScript grammar that VS Code has built in (`source.ts`, included by `syntaxes/wts.tmLanguage.json`).

The Wasm module, its worker and the extension of the web are written to `dist/`:

    cargo build --profile small --target wasm32-unknown-unknown --manifest-path ../../compiler-wasm/Cargo.toml
    node pack-web.mjs

Then open this folder in VS Code and press F5 (an Extension Development Host). Without `dist/` the extension on a machine needs `wtsc`.
`release/pack-extension.mjs` of the repository makes the `.vsix`.

What tries it: `test/vscode.test.mjs`, both extensions in a VS Code made of the parts of the API they use; and in CI `test/tools/vscode.mjs`, the
`.vsix` installed in VS Code on Linux, Windows and macOS, with `wtsc` and without; `test/tools/vscode-web.js` in VS Code for the Web, in Chromium
(`npx @vscode/test-web --extensionDevelopmentPath=. <folder>` opens that one to look at).

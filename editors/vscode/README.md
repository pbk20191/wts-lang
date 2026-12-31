# WebAssembly TypeScript for VS Code

Registers `.wts`, colours it with the TypeScript grammar that VS Code has built in (`source.ts`, included by `syntaxes/wts.tmLanguage.json`), and
starts `wtsc lsp`: what the compiler refuses is shown as one types, and with `wts.tsc` what TypeScript says when a file is opened or saved. Hover, go to
definition, references (in the open files and what they import), completion, the outline of a file.

No `npm install`: `extension.js` speaks the few messages of the server itself, so `vscode-languageclient` is not needed.

To try it: open this folder in VS Code and press F5 (an Extension Development Host), or link the folder into `~/.vscode/extensions/wts`.
Set `wts.wtsc` to the compiler if `wtsc` is not on the PATH (`${workspaceFolder}/compiler/target/release/wtsc`).

Not there: a packaged `.vsix` (that needs `vsce`, a package), rename (a file that nothing open leads to would be missed). Not run in VS Code yet: the server side is tested by `../../test/lsp.test.mjs`, this client was written and
checked with `node --check` only.

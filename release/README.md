# wtsc, the compiler of WebAssembly TypeScript

A language with the syntax of TypeScript and the machine of WebAssembly GC. This is an alpha: the language, the options and what the
compiler writes may change with each release.

## Start

1. Leave `wtsc` and the folder `std` beside each other, wherever you put them: `import { List } from 'std/list'` is read from there.
   To call it as `wtsc`, put this folder on the PATH, or on Linux and macOS a link to it (`ln -s "$PWD/wtsc" ~/.local/bin/wtsc`).
2. Get `wasm-opt` of [Binaryen](https://github.com/WebAssembly/binaryen/releases/tag/version_134.a) 134, which makes the binary of the text that
   `wtsc` writes: on the PATH, or env `WASM_OPT`.
3. With Node 24 or later, build and run the first program:

```sh
wtsc --version
node examples/hello/run.mjs
```

A program of your own, `main.wts`:

```ts
import { List } from 'std/list';
export function run(n: i32): i32 {
  const l = new List<i32>();
  for (let i = 0; i < n; i++) l.push(i);
  let sum = 0;
  for (const x of l) sum += x;
  return sum;
}
```

```sh
wtsc build main.wts -o main.wat
wtsc opt main.wat --preset dev -o main.wasm
```

`wtsc --help` lists every command and option. A feature beyond Wasm GC is named at the build: `--features=exceptions,jsStringImports`.

- **macOS** (Apple silicon): the compiler is not signed by a known developer. If macOS stops it after a download with a browser, run
  `xattr -dr com.apple.quarantine .` in this folder.
- **Windows** (x64): it is not signed there either; SmartScreen may ask before it runs.
- **Linux** (x64): glibc 2.34 or later (Ubuntu 22.04, Debian 12, Fedora 35, RHEL 9, and what came after). Not Alpine, whose C library is musl.

## What is here

| | |
| --- | --- |
| `wtsc` | the compiler, with the language server (`wtsc lsp`) |
| `std/` | the standard library, as source |
| `examples/hello/` | a first program and what runs it in Node |
| `docs/language.md` | the language, by topic; `docs/module.md`, `docs/simd.md`, `docs/builtins.md` go on from it |
| `LICENSE` | the licence of WebAssembly TypeScript: MIT + No Capture (MITNC-1.1), source-available, not an OSI open source licence |
| `THIRD-PARTY-NOTICES.txt`, `RUST-STANDARD-LIBRARY.html` | the licences of what others wrote that is in the compiler |

The extension for VS Code is a file of its own beside this one in the release, `wts-vscode-….vsix`: **Install from VSIX** in the view Extensions. It
uses this `wtsc` where it is on the PATH. The source, the tests and the playground: <https://github.com/pbk20191/wts-lang>. Faults: its issues.

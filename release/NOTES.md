The first release of WebAssembly TypeScript, an alpha: a language with the syntax of TypeScript and the machine of WebAssembly GC, and its
compiler `wtsc`. The language, the options and what the compiler writes may change with each release.

**To start:** take the archive of your machine, unpack it and read its `README.md`. It needs `wasm-opt` of
[Binaryen](https://github.com/WebAssembly/binaryen/releases/tag/version_134.a) 134; Node 24 or later runs the first program.

| Machine | Archive |
| --- | --- |
| Linux, x64 (glibc 2.34 or later: Ubuntu 22.04, Debian 12, RHEL 9 ..) | `wtsc-…-x86_64-linux.tar.gz` |
| Windows, x64 | `wtsc-…-x86_64-windows.zip` |
| macOS, Apple silicon | `wtsc-…-arm64-macos.tar.gz` |

| Beside them | |
| --- | --- |
| VS Code, on a machine or for the Web | `wts-vscode-….vsix`: **Install from VSIX**. The language server is in it, so it needs no `wtsc`; where there is one on the PATH, it uses that |
| A page, a web worker or Node | `wtsc-…-browser.zip`: the compiler and the language server as a Wasm module |

- **In it:** the compiler with its language server, the standard library, a first program and the docs.
- **In a program of your own, in Rust:** the compiler and the language server are a library too, from the source: [docs/library.md](https://github.com/pbk20191/wts-lang/blob/main/docs/library.md).
- **Not in it:** Binaryen.
- **Not signed:** on macOS, `xattr -dr com.apple.quarantine .` in the unpacked folder; on Windows, SmartScreen may ask.
- **Known limits:** [README, State](https://github.com/pbk20191/wts-lang#state) and section 24 of `docs/language.md`.

`SHA256SUMS` has the hash of each file. The licence is MIT + No Capture (MITNC-1.1): source-available, not an OSI open source licence.

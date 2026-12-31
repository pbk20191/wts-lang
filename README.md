# WebAssembly TypeScript (wts)

A language with the syntax of TypeScript and the machine of WebAssembly. A source is TypeScript; the compiler `wtsc` checks it and
translates it to a Wasm GC module and adds nothing: no runtime, no collector of its own, no hidden boxes. The browser's collector has
the objects, and every construct of the source is Wasm instructions that [docs/language.md](docs/language.md) names.

```ts
@open class Shape extends VObject {      // a struct type, with a table of methods
  @open area(): f64 { return 0.0; }      // a place of the table
}
class Square extends Shape {             // a subtype of it
  readonly w: f64;                       // an immutable field
  constructor(w: f64) { super(); this.w = w; }
  override area(): f64 { return this.w * this.w; }
}
function total(shapes: Shape[]): f64 {
  let sum = 0.0;
  for (const s of shapes) sum += s.area();   // call_ref
  return sum;
}
export function run(n: i32): f64 { return total([new Square(f64(n)), new Square(2.0)]); }
```

| Written | Made |
| --- | --- |
| `class P { x: i32 = 0; }` | `(type $P (sub final (struct (field $x (mut i32)))))` |
| `T`, `T \| null` | `(ref $T)`, `(ref null $T)` |
| `f(x)`, `o.m(x)`, an overridden method | `call`, `call`, `call_ref` |
| `load_f32(p)`, `f32x4.add(a, b)`, `atomic.add_i32(p, 1)` | the instruction of that name |
| `throw new E()`, `try` / `catch` / `finally` | `throw`, `try_table` |
| `List<f64>`, `pick(a, b)` | one copy of the class or function for each list of types |
| `await load(3)` (feature `jspi`) | `call $load` |

What is no plain form in Wasm is refused, with what to write in its place: `number` and `any`, unions but `T | null`, object literals as
values, spread, a hidden conversion of a number. The list is in [docs/language.md](docs/language.md), section 20.

## Start

**From a release.** The [releases](https://github.com/pbk20191/wts-lang/releases) have an archive for each of Linux (x64), Windows (x64) and macOS (Apple
silicon): the compiler, the standard library beside it, a first program and the docs. Unpack it, put its folder on the PATH, and get `wasm-opt` of
[Binaryen](https://github.com/WebAssembly/binaryen) 134, which makes the binary of the text that `wtsc` writes; its README goes on from there
([release/README.md](release/README.md)). Rust is not needed. Beside them are the extension for VS Code (`.vsix`), which has the language server in it, and the
compiler as a Wasm module for a page.

```sh
wtsc --version
wtsc build main.wts -o main.wat
wtsc opt main.wat --preset dev -o main.wasm
```

**From the source.** Needed: Rust 1.100 or later (the compiler), Node 24 or later, and that `wasm-opt`
(on the PATH, or env `WASM_OPT`). TypeScript is not needed: `wtsc` checks the sources itself.

```sh
(cd compiler && cargo build --release)
node examples/hello/run.mjs
compiler/target/release/wtsc build main.wts --features=exceptions,jsStringImports -o main.wat
npm test
```

`cargo build --release` is the build of every day: about a minute from nothing, seconds after a change. What is handed out is
`cargo build --profile dist` (`npm run build:dist`, `compiler/target/dist/wtsc`): LTO and one unit of code, two minutes, a binary a
fifth smaller. `release/` makes the archives of it and tries them; how a release is made: [release/RELEASING.md](release/RELEASING.md).

`wtsc build` keeps each build in `.wts-cache/` beside the first file given, and reads the same build back from there (env `WTSC_CACHE=off`
turns it off; `wtsc cache clean` empties it; docs/language.md, section 22). `wtsc opt a.wat --preset dev -o a.wasm` runs `wasm-opt` through the
same cache (`--preset release` for what is handed out); so do the tests, which find in a second `npm test` nearly every module they optimised before.
`wtsc build --modules main.wts -o out/` builds each folder of the program as a module of its own, keeps each in the cache by itself, and
writes the modules with the order to load them in (or `-o a.wasm`: joined by wasm-merge). A change inside a body builds that folder's module
again and no other; `--export-all` exports what the whole build would, and `--preset dev` optimises each module by itself through
the cache of `wtsc opt` (docs/language.md, section 22, "A build by modules").

A module runs where Wasm GC does; each feature beyond that is named at the build and is off unless it is: `exceptions`, `jsString`,
`threads`, `memory64`, `multiMemory`, `relaxedSimd`, `jspi` .. (docs/language.md has the table with the browsers).

What a page has to do for a module, the binary does not say whole: which imports wait (`WebAssembly.Suspending`), which exports do
(`WebAssembly.promising`), what is a `bool`, what a parameter that is left out would be. `wtsc build .. --meta main.json` writes it
as JSON beside the module (docs/language.md, section 22).

## What is here

| Folder | What |
| --- | --- |
| `compiler/` | `wtsc`, Rust (oxc parses): check and translate, list files, read the types of another `.wasm` (`bind`), link Rust kernels, `wtsc lsp` |
| `compiler-wasm/` | the language server and the translation for the browser: the library of `compiler/` as a Wasm module (`server.mjs`) |
| `playground/` | a page to write and run WebAssembly TypeScript in the browser: Monaco and `compiler-wasm` |
| `lang/*.d.ts` | what a source may name besides its own: `i32`, `load_f32`, `trap` .. Also inside the compiler |
| `lang/std/` | `List`, `IntMap`, `StrMap`, `ObjMap`, `BitSet`, views of a memory: `import { List } from 'std/list'` |
| `docs/language.md` | the language, by topic; its examples are tests |
| `docs/module.md` | the module itself: results, tables, tags, memories, data, and which types are the same in every module |
| `docs/library.md` | the compiler as a library of Rust: builds and language servers in a program of your own |
| `docs/simd.md`, `docs/builtins.md` | SIMD; atomics, `i31`, hints |
| `examples/hello/` | a first program and a runner for Node |
| `examples/embed/` | a program in Rust that has the compiler as a library |
| `release/` | what is handed out: the archives, how they are tried, the notices of others ([THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)) |
| `editors/vscode/` | `.wts` in VS Code, with `wtsc` or without: colours, errors as one types, hover, definition, references, completion |
| `test/` | the tests; one file: `node --test test/lang.test.mjs`; in a browser: `node test/tools/browser.mjs firefox`; in Bun: `bun test ./test/lang.test.mjs`; all of it on a Mac, with a report: `bash test/tools/mac.sh` |

## State

Version 0, an alpha: the language and the options may still change. Known limits:

- Two modules that are built one by one share classes as they are, also those under `VObject`. An interface is of one module there; in a build by modules
  (`wtsc build --modules`) a class of one module implements an interface of another.
- Two classes with the same fields and base are one Wasm type: a test that would have to tell them apart is refused, unless they say `@distinct`.
- A `declare function` that stands in a source and in no `declare module` is imported from the module `"env"`; `bind-rust` and `link-rust` call the module
  `main` unless `--module` names it. (Until 2026-12-31 these were `"kernel"` and `ui`: a kernel built for those names says `--module ui`.)
- `wasm-opt` up to version 134 cannot read a copy between a memory of 32 and one of 64 bits; the release after it can.
- Two tests hold wts against files of the project that it was first written in, and are left out where those are not there.

Licence: MIT + No Capture (MITNC-1.1, [LICENSE](LICENSE)): the source is available; it is not an OSI open source licence. SPDX: `LicenseRef-MITNC-1.1`.
What others wrote that is in the programs made of it, and under which licences: [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

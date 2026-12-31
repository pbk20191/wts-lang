# wtsc as a library

The compiler is a crate of Rust, `compiler/`, and `wtsc` is one program that has it. Another program has it by its path, or by the
address of the repository (it is not on crates.io); the folders beside it, `lang/` above all, have to be there:

```toml
[dependencies]
wtsc = { path = "../wts-lang/compiler" }
```

`examples/embed/` is such a program. `cargo doc --open --no-deps` in `compiler/` shows every function of what follows.

## A build

```rust
let build = wtsc::Build::new(["src/main.wts"])
    .folder("/home/me/app")                 // where paths are from
    .import("lib/", "vendor/lib")           // --import lib/=vendor/lib
    .features("threads,multiMemory")?       // --features
    .define("RATE", 2.5)?                   // --define RATE=2.5
    .places(true);                          // -g
match build.run() {
    Ok(made) => write(made.wat, made.meta),
    Err(refused) => for one in refused.diagnostics { show(one.place, one.message) },
}
```

A `Build` holds all that is said of it, and `run` builds, as often as it is asked. `Module` has the WAT and what `--codes`, `--names`
and `--meta` write. `Failure` has the text that `wtsc` prints and the same taken apart: file, line, column, message.

- **Texts in place of files**: `text(path, text)` puts a text at a path, above what lies there. With `disk(false)` nothing is read from
  the disk at all, and a file that was looked for is in `Failure::missing`: give it with `text` and run again.
- **std**: `from 'std/list'` is read from texts in the library, at `/std/`; `std(folder)` says a folder instead. An editor that is to
  open the declaration of a name of std needs the folder.
- **The cache**: `cache(folder)` keeps builds as `wtsc build` does, and finds those that it kept in the same folder where all that was
  said is the same. Nothing is kept unless it is asked for.
- **Modules**: `run_by_modules` is `wtsc build --modules`, and `Modules::joined` joins them. They run tools of `Binaryen`, whose folder
  is said.
- `imports` (`wtsc files --graph`), `binaryen_flags`, `bind_rust`, `Binaryen::opt` (`wtsc opt`), `link_rust`, `declarations_of`
  (`wtsc bind`), `split_debug`, `join_debug`, `clean_cache`: the commands of these names.

## The language server

`LanguageServer::new(build)` is one editor's server; what the build says holds for its runs. `message` takes a message of the editor, as
JSON, and gives those to send; `waiting` says that a run waits for the moment after the last key, and `tick` makes it. `serve` does all
that over any two streams, a socket or a pipe:

```rust
let (read, write) = (stream.try_clone()?, stream);
std::thread::spawn(move || wtsc::LanguageServer::new(build).serve(BufReader::new(read), write));
```

What an editor has not saved is its own server's alone. `server.build(files)` is a build of files as that editor sees them.

## Several at once

State is in these values and nowhere else. Builds and servers may run in any number of threads of one process and know nothing of each
other, whatever their features, settings, files and texts; `compiler/tests/library.rs` runs many at once and holds each against the same
one alone. The library reads no variable of the environment (but the PATH, for a
tool of Binaryen that is said without its folder), prints nothing, does not move the working folder, and does not end the
process. (`wtsc` reads `WTSC_FEATURES`, `WTSC_CACHE` and the others, and passes them on.)

Each run is made in a thread of its own with a stack of 16 MiB, and reads what it does not translate in threads beside it: as many as
there are cores, or `threads(n)`.

## When the compiler fails

A fault of the compiler (a panic) is a `Failure` with `fault`, and in a language server a diagnostic of the file; the server goes on. This
needs `panic = "unwind"`, which Cargo has unless the profile of your program says `abort`. The panic hook of your program is called
first, as for any panic.

One thing is not caught: a source nested many thousands deep overflows the stack, which ends a process in Rust whatever is around it.
Where sources come from people you do not know, run `wtsc` as a process.

The allocator is your program's. `wtsc` has mimalloc, with which a build of 37,000 lines takes a third less time.

## What is not there

What this page names is the interface. The other modules of the crate are what `wtsc` is made of: hidden in its documentation, and free to
change in any version. Until 1.0 the interface may change with a minor version too, and a change is in the notes of the release.

- **The syntax tree and the types**: they are those of the compiler's inside, and of the version of oxc that it has.
- **`wtsc vobject`, `closures`, `nulls`, `open`**: they rewrite old sources once; run the command.
- **Hints** (`wtsc hints`): the language server answers hover, definition, references, completion and the outline from them.
- **A binary of the WAT**: `Binaryen::opt` or the `wat` crate makes it.

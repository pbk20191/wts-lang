# How a release is made

What is handed out, each with the licence and the notices of others:

| File | Made by | Tried by |
| --- | --- | --- |
| an archive for each machine: `wtsc` with `std` beside it, the first program, the docs | `pack.mjs` | `try.mjs`: unpacked to an empty folder and used as by one who has nothing else; the tests, with its compiler |
| `wts-vscode-<version>.vsix`, the extension with the Wasm module in it | `pack-extension.mjs` | `../test/tools/vscode.mjs`: installed in VS Code, with `wtsc` and without |
| `wtsc-<version>-browser.zip`, the Wasm module with `server.mjs` | `pack-browser.mjs` | `try-browser.mjs`: its example, and what its README shows |

`.github/workflows/release.yml` does all of it; the first and the second are tried on Linux, Windows and macOS.

1. **The version.** It stands in `package.json`, `compiler/Cargo.toml` and `compiler-wasm/Cargo.toml`, with their two `Cargo.lock`
   (`cargo update --workspace --manifest-path ..`); `editors/vscode/package.json` has it without `-alpha.1`, which VS Code does not take.
   Its `publisher`, `wts-lang`, and its name are what VS Code knows it by: with another publisher it is another extension, installed beside the old one.
   `test/release.test.mjs` holds them against each other.
2. **The notices.** After a change of a `Cargo.lock`: `node release/notices.mjs`.
3. **The words.** `NOTES.md` is what the page of the release says.
4. **The draft**: on the page of the repository, Actions, `release`, **Run workflow**, with main as the branch and the box for a draft ticked.
   The workflow makes and tries the files, and then a draft of the release `v<version>` with them, marked as a prerelease where the version
   has a `-`. Nobody else sees a draft, and there is no tag yet. Run again before it is published, it puts the files of the new main in the same draft
   and leaves its words.
5. **To publish it**: read the draft on the page of the releases, try an archive, and press Publish there. GitHub makes the tag then, at the
   commit the files were made of. The tag starts the workflow once more; it finds the release published and does nothing (`draft.mjs`).

A tag that is pushed (`git tag v0.1.0-alpha.1 && git push origin v0.1.0-alpha.1`) makes the draft as well. The archives of a pull request that
touches any of this, or of a run by hand without the box, are with that run.

On one's own machine: `npm run build:dist`, then `node release/pack.mjs compiler/target/dist/wtsc x86_64-linux` and
`node release/try.mjs release/out/<archive>`; the heads of the other scripts say what they need. On Linux `try.mjs` also looks at the glibc
that the compiler asks for (2.34; the workflow builds it in AlmaLinux 9 for that, and one built on a newer system may ask for more). A static compiler (`x86_64-unknown-linux-musl`) would run anywhere, but takes 0.23 s for what this one does
in 0.14 s: the `memcpy` of musl (measured 2026-12-31).

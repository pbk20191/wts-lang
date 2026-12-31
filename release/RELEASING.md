# How a release is made

What is handed out is an archive for each machine: `wtsc` with `std` beside it, the first program, the docs, the licence and the notices of
others. `pack.mjs` makes it, `try.mjs` unpacks it to an empty folder and uses it as one who has nothing else, and
`.github/workflows/release.yml` does both on Linux, Windows and macOS, and runs the tests with the compiler of the archive.

1. **The version.** It stands in `package.json`, `compiler/Cargo.toml` and `compiler-wasm/Cargo.toml`, with their two `Cargo.lock`
   (`cargo update --workspace --manifest-path ..`); `editors/vscode/package.json` has it without `-alpha.1`, which VS Code does not take.
   `test/release.test.mjs` holds them against each other.
2. **The notices.** After a change of a `Cargo.lock`: `node release/notices.mjs`.
3. **The words.** `NOTES.md` is what the page of the release says.
4. **The tag**, on main: `git tag v0.1.0-alpha.1 && git push origin v0.1.0-alpha.1`. The workflow makes the archives and a draft of the
   release, marked as a prerelease. Nobody else sees a draft.
5. **To publish it**: read the draft on the page of the releases, try an archive, and press Publish there.

The archives of a pull request that touches any of this, or of a run by hand (Actions, `release`, Run workflow), are with that run.

On one's own machine: `npm run build:dist`, then `node release/pack.mjs compiler/target/dist/wtsc x86_64-linux` and
`node release/try.mjs release/out/<archive>`. On Linux `try.mjs` also looks at the glibc
that the compiler asks for (2.34; the workflow builds it in AlmaLinux 9 for that, and one built on a newer system may ask for more). A static compiler (`x86_64-unknown-linux-musl`) would run anywhere, but takes 0.23 s for what this one does
in 0.14 s: the `memcpy` of musl (measured 2026-12-31).

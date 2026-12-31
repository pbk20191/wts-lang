// What pack.mjs, pack-browser.mjs and pack-extension.mjs share.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

export const ROOT = resolve(import.meta.dirname, '..'), OUT = join(import.meta.dirname, 'out');
export const run = (tool, args, more = {}) => {
  const r = spawnSync(tool, args, { encoding: 'utf8', ...more });
  if (r.status !== 0) throw r.error ?? new Error(`${tool} ${args.join(' ')}: ${r.stderr}${r.stdout}`);
  return r.stdout.trim();
};

/** The version of what is handed out. Env WTS_TAG, where it is made for a tag: that has to be v and the version. */
export function version() {
  const { version } = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8'));
  if (process.env.WTS_TAG && process.env.WTS_TAG !== `v${version}`) throw new Error(`the tag ${process.env.WTS_TAG} is not v${version}`);
  return version;
}

/** The licence and the notices of others, into [folder]. The standard library of Rust is in the compiler and in the Wasm module: its
 *  notices, as the toolchain that is used has them. */
export function licences(folder) {
  for (const file of ['LICENSE', 'THIRD-PARTY-NOTICES.txt']) copyFileSync(join(ROOT, file), join(folder, file));
  const rust = join(run('rustc', ['--print', 'sysroot']), 'share/doc/rust/COPYRIGHT-library.html');
  if (!existsSync(rust)) throw new Error(`the notices of the standard library of Rust are not at ${rust}`);
  copyFileSync(rust, join(folder, 'RUST-STANDARD-LIBRARY.html'));
}

/** [fill] fills the folder [name]; [archive] makes one file of it, given the folder it is in. The file is said, by its path. */
export function made(name, fill, archive) {
  const aside = mkdtempSync(join(tmpdir(), 'wts-pack-')), folder = join(aside, name);
  try {
    mkdirSync(folder, { recursive: true });
    fill(folder);
    const file = archive(aside);
    console.log(file);
  } finally { rmSync(aside, { recursive: true, force: true }); }
}

/** A place for [file] in [to], with none of that name there. */
export function place(to, file) {
  const at = resolve(to, file);
  mkdirSync(to, { recursive: true });
  rmSync(at, { force: true });
  return at;
}

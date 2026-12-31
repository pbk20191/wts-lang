// Writes ../THIRD-PARTY-NOTICES.txt: what others wrote that is in the compiler that is handed out, and in the Wasm module of
// compiler-wasm, with the licence texts of each. They are read from the crates themselves, as Cargo has them for the two Cargo.lock;
// a crate that has no text with it, or a licence that is not known here, stops this.
//
//   node release/notices.mjs            write it (after a change of a Cargo.lock)
//   node release/notices.mjs --check    end with 1 where it is not what would be written
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';

const HERE = import.meta.dirname, ROOT = resolve(HERE, '..'), FILE = join(ROOT, 'THIRD-PARTY-NOTICES.txt');
const PROGRAMS = [
  { name: 'wtsc', crate: 'compiler', targets: ['x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc', 'aarch64-apple-darwin'] },
  { name: 'browser', crate: 'compiler-wasm', targets: ['wasm32-unknown-unknown'] },
];
// The crates of oxc come without the text of their licence: it is that of their repository at the commit they were made of
// (.cargo_vcs_info.json: 244b7e9c5284e92882db919706cb9ab7bbe4c2ba), copied here. Another version: copy it anew, and say it here.
const KEPT = { 'https://github.com/oxc-project/oxc': { version: '0.165.1', files: ['oxc.LICENSE', 'oxc.THIRD-PARTY-LICENSE'] } };
const KNOWN = new Set(['MIT', 'Apache-2.0', 'Apache-2.0 WITH LLVM-exception', 'Unicode-3.0', 'Zlib', 'Unlicense', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause']);

const cargo = (args) => {
  const r = spawnSync('cargo', args, { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.status !== 0) throw r.error ?? new Error(r.stderr);
  return r.stdout;
};
/** The texts of a crate: LICENSE, COPYING, NOTICE .. of its folder, and of the C that it brings (mimalloc). */
const texts = (folder, at = folder) => readdirSync(at, { withFileTypes: true }).flatMap((e) => {
  if (e.isDirectory()) return /^(tests?|examples|benches|target)$/.test(e.name) ? [] : texts(folder, join(at, e.name));
  return /^(licen[cs]e|copying|copyright|notice|unlicense)([-._]|$)/i.test(e.name) && !/\.(rs|c|h|py)$/.test(e.name) ? [join(at, e.name)] : [];
}).sort();
const plain = (text) => text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').replace(/[ \t\f]+$/gm, '').replace(/^\n+|\n+$/g, '');

const crates = new Map();
for (const { name, crate, targets } of PROGRAMS) {
  const manifest = ['--locked', '--manifest-path', `${crate}/Cargo.toml`];
  const packages = new Map(JSON.parse(cargo(['metadata', '--format-version', '1', ...manifest])).packages.map((p) => [`${p.name} ${p.version}`, p]));
  for (const target of targets) {
    // what is linked: not what builds it, nor the macros
    for (const line of cargo(['tree', ...manifest, '--target', target, '-e', 'normal,no-proc-macro', '--prefix', 'none', '--format', '{p}']).split('\n')) {
      const [, id, version] = /^(\S+) v(\S+)/.exec(line) ?? [], key = `${id} ${version}`;
      if (!id || id === 'wtsc' || id === 'wtsc-wasm') continue;
      if (!crates.has(key)) crates.set(key, { key, package: packages.get(key), in: new Set() });
      crates.get(key).in.add(name);
    }
  }
}

const found = [], numbers = new Map();
/** The number of a text; the same text, whoever has it, stands once. */
const number = (text) => { if (!numbers.has(text)) { found.push(text); numbers.set(text, found.length); } return numbers.get(text); };
const rows = [...crates.values()].sort((a, b) => (a.key < b.key ? -1 : 1)).map(({ key, package: p, in: programs }) => {
  const folder = dirname(p.manifest_path), kept = KEPT[p.repository];
  const licence = p.license.replaceAll('/', ' OR ');
  for (const one of licence.replace(/[()]/g, '').split(/ (?:OR|AND) /)) if (!KNOWN.has(one)) throw new Error(`${key}: the licence ${one} is not known to notices.mjs`);
  let files = texts(folder);
  if (!files.length && kept) {
    if (p.version !== kept.version) throw new Error(`${key}: release/licenses/ has the texts of ${kept.version}: copy those of this version, and say so in notices.mjs`);
    files = kept.files.map((f) => join(HERE, 'licenses', f));
  }
  if (!files.length) throw new Error(`${key}: no text of its licence in ${relative(ROOT, folder)}`);
  const all = [...new Set(files.map((f) => number(plain(readFileSync(f, 'utf8')))))].sort((a, b) => a - b);
  return `${key}\n    ${licence}; in: ${[...programs].join(', ')}; texts: ${all.join(', ')}\n    ${p.repository ?? `https://crates.io/crates/${p.name}`}\n`;
});
const RULE = '='.repeat(80);
const text = `Third-party notices of WebAssembly TypeScript (wts-lang)

wts-lang itself has the licence in the file LICENSE. The programs made of it hold the work of others, under the licences below:

  wtsc       the compiler, as it is handed out for Linux, Windows and macOS
  browser    the Wasm module of compiler-wasm/, for the playground and VS Code for the Web

Each crate is listed with its licence as its authors write it (SPDX), the programs it is in, and the numbers of its texts, which
follow the list. Written by release/notices.mjs from the crates of the two Cargo.lock: not by hand.

The standard library of Rust is in both. Its notices are the file RUST-STANDARD-LIBRARY.html beside the compiler that is handed
out (share/doc/rust/COPYRIGHT-library.html of the toolchain).

${rows.join('\n')}
${found.map((t, i) => `${RULE}\nText ${i + 1}\n${RULE}\n\n${t}\n`).join('\n')}`;

if (process.argv.includes('--check')) {
  let now = '';
  try { now = readFileSync(FILE, 'utf8').replace(/\r\n/g, '\n'); } catch { /* not there */ }
  if (now !== text) { console.error('THIRD-PARTY-NOTICES.txt is not that of the crates: node release/notices.mjs'); process.exit(1); }
  console.log(`THIRD-PARTY-NOTICES.txt: ${rows.length} crates, ${found.length} texts, as it has to be`);
} else {
  writeFileSync(FILE, text);
  console.log(`THIRD-PARTY-NOTICES.txt: ${rows.length} crates, ${found.length} texts, ${text.length} characters`);
}

// Tries an archive of pack.mjs as one who has only that: unpacked to an empty folder, with no checkout around it and no setting of wtsc.
//
//   node release/try.mjs <archive> [an empty folder to unpack it to, which is then kept]
//   wasm-opt of Binaryen: env WASM_OPT, or the PATH
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

const archive = resolve(process.argv[2]), kept = process.argv[3] && resolve(process.argv[3]);
/** The oldest glibc that the archive for Linux is for, 2.x: README.md and NOTES.md name it. */
const GLIBC = 34;
const windows = process.platform === 'win32', name = basename(archive).replace(/\.(zip|tar\.gz)$/, '');
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^WTSC?(_|$)/.test(k)));
const run = (tool, args, cwd) => {
  const r = spawnSync(tool, args, { encoding: 'utf8', cwd, env });
  if (r.status !== 0) throw r.error ?? new Error(`${tool} ${args.join(' ')} ended with ${r.status}: ${r.stderr}${r.stdout}`);
  return r.stdout;
};
const aside = mkdtempSync(join(tmpdir(), 'wts-try-')), to = kept ?? join(aside, 'unpacked');
try {
  mkdirSync(to, { recursive: true });
  assert.deepEqual(readdirSync(to), [], `${to} is not empty`);
  run(windows ? join(process.env.SystemRoot, 'System32/tar.exe') : 'tar', ['-x', '-f', archive, '-C', to]);
  assert.deepEqual(readdirSync(to), [name], 'one folder, called as the archive is');
  const folder = join(to, name), wtsc = join(folder, windows ? 'wtsc.exe' : 'wtsc');
  for (const file of ['LICENSE', 'THIRD-PARTY-NOTICES.txt', 'RUST-STANDARD-LIBRARY.html', 'README.md', 'docs/language.md', 'std/list.wts']) assert.ok(existsSync(join(folder, file)), `${file} is not in it`);

  const version = /^wtsc-(.*)-[^-]+-[^-]+$/.exec(name)[1];
  assert.equal(run(wtsc, ['--version']), `wtsc ${version}\n`);
  assert.match(run(wtsc, ['--help']), /^wtsc <source\.wts/);

  // it needs nothing that a machine may not have: a newer C library than the README says, the runtime of Visual C++
  const bytes = readFileSync(wtsc);
  if (process.platform === 'linux') {
    // the versions of glibc that it cannot do without; one that is marked WEAK it asks for and goes on where it is not there
    const asked = [...run('readelf', ['-V', '-W', wtsc]).matchAll(/Name: GLIBC_2\.(\d+)(?:\.\d+)?\s+Flags: (\S+)/g)].filter((m) => m[2] !== 'WEAK').map((m) => Number(m[1]));
    assert.ok(asked.length && Math.max(...asked) <= GLIBC, `the compiler needs glibc 2.${Math.max(...asked)}, and the README says 2.${GLIBC}`);
  } else if (windows) assert.ok(!/vcruntime|msvcp|api-ms-win-crt/i.test(bytes.toString('latin1')), 'the compiler asks for the runtime of Visual C++');
  else for (const line of run('otool', ['-L', wtsc]).trim().split('\n').slice(1)) assert.match(line, /^\s*\/(usr\/lib|System)\//, 'a library that is not of macOS');

  // a program of one's own, in a folder that knows nothing of the compiler, with each file of the standard library
  const own = join(aside, 'own');
  mkdirSync(own);
  const all = readdirSync(join(folder, 'std')).filter((f) => f.endsWith('.wts') && !f.endsWith('.d.wts')).map((f) => f.replace(/\.wts$/, ''));
  for (const one of all) {
    const names = [...readFileSync(join(folder, 'std', `${one}.wts`), 'utf8').matchAll(/^export (?:@\w+ |abstract )*(?:class|function|interface|const) (\w+)/gm)].map((m) => m[1]);
    assert.ok(names.length, `std/${one} exports nothing`);
    writeFileSync(join(own, `${one}.wts`), `import { ${names.join(', ')} } from 'std/${one}';\nexport function run(): i32 { return 1; }\n`);
    run(wtsc, ['build', `${one}.wts`, '--features=exceptions,jsStringImports', '-o', `${one}.wat`], own);
  }
  writeFileSync(join(own, 'main.wts'), `import { List } from 'std/list';\nexport function run(): i32 { const l = new List<i32>(); l.push(40); l.push(2); return l[0] + l[1]; }\n`);
  const make = (compiler, out) => {
    run(compiler, ['build', 'main.wts', '-o', `${out}.wat`], own);
    run(compiler, ['opt', `${out}.wat`, '--preset', 'dev', '-o', `${out}.wasm`], own);
    assert.equal(new WebAssembly.Instance(new WebAssembly.Module(readFileSync(join(own, `${out}.wasm`)))).exports.run(), 42);
  };
  make(wtsc, 'main');
  if (!windows) {
    // called by a link in a folder of the PATH, it still finds its std
    mkdirSync(join(aside, 'bin'));
    symlinkSync(wtsc, join(aside, 'bin/wtsc'));
    make(join(aside, 'bin/wtsc'), 'linked');
  }
  // the first program, as the README of the archive says
  assert.match(run(process.execPath, ['examples/hello/run.mjs'], folder), /^Hello, world!\nHello, Wasm GC!\nfib\(20\) = 6765\n$/);
  if (kept) rmSync(join(folder, 'examples/hello/.wts-cache'), { recursive: true, force: true });
  console.log(`${basename(archive)}: ${(readFileSync(archive).length / 1e6).toFixed(1)} MB, the compiler ${(bytes.length / 1e6).toFixed(1)} MB; std (${all.join(', ')}) and the first program built and ran`);
} finally { rmSync(aside, { recursive: true, force: true }); }

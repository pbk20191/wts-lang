// Makes the archive that is handed out for one machine: the compiler, the standard library beside it (where wtsc looks for it), the
// first program, the docs, the licence and the notices of others. Nothing is published by it (../.github/workflows/release.yml).
//
//   node release/pack.mjs <wtsc> <machine> [folder for the archive: release/out]
//   <machine>: x86_64-linux, x86_64-windows, arm64-macos: the end of its name, as those of Binaryen are called
//   env WTS_TAG: the tag it is made for; it has to be v and the version
import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

const ROOT = resolve(import.meta.dirname, '..'), [binary, machine, to = join(import.meta.dirname, 'out')] = process.argv.slice(2);
if (!binary || !machine) { console.error('node release/pack.mjs <wtsc> <machine> [folder]'); process.exit(2); }
const run = (tool, args, more = {}) => {
  const r = spawnSync(tool, args, { encoding: 'utf8', ...more });
  if (r.status !== 0) throw r.error ?? new Error(`${tool} ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
};
const { version } = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8'));
const said = run(resolve(binary), ['--version']);
if (said !== `wtsc ${version}`) throw new Error(`the compiler says ${said}, package.json ${version}`);
if (process.env.WTS_TAG && process.env.WTS_TAG !== `v${version}`) throw new Error(`the tag ${process.env.WTS_TAG} is not v${version}`);

const name = `wtsc-${version}-${machine}`, windows = machine.endsWith('windows'), aside = mkdtempSync(join(tmpdir(), 'wts-pack-')), folder = join(aside, name);
try {
  mkdirSync(join(folder, 'examples'), { recursive: true });
  const exe = join(folder, windows ? 'wtsc.exe' : 'wtsc');
  copyFileSync(binary, exe);
  chmodSync(exe, 0o755);
  cpSync(join(ROOT, 'lang/std'), join(folder, 'std'), { recursive: true });
  cpSync(join(ROOT, 'examples/hello'), join(folder, 'examples/hello'), { recursive: true, filter: (f) => basename(f) !== '.wts-cache' });
  cpSync(join(ROOT, 'docs'), join(folder, 'docs'), { recursive: true });
  for (const file of ['LICENSE', 'THIRD-PARTY-NOTICES.txt']) copyFileSync(join(ROOT, file), join(folder, file));
  copyFileSync(join(import.meta.dirname, 'README.md'), join(folder, 'README.md'));
  // the standard library of Rust is in the compiler: its notices, as the toolchain that built it has them
  const rust = join(run('rustc', ['--print', 'sysroot']), 'share/doc/rust/COPYRIGHT-library.html');
  if (!existsSync(rust)) throw new Error(`the notices of the standard library of Rust are not at ${rust}`);
  copyFileSync(rust, join(folder, 'RUST-STANDARD-LIBRARY.html'));

  mkdirSync(to, { recursive: true });
  const archive = resolve(to, `${name}.${windows ? 'zip' : 'tar.gz'}`);
  rmSync(archive, { force: true });
  // the tar of Windows writes a .zip; the one of Git, which may stand first on the PATH, does not
  if (windows) run(join(process.env.SystemRoot, 'System32/tar.exe'), ['-a', '-c', '-f', archive, '-C', aside, name]);
  else {
    const nobody = process.platform === 'darwin' ? ['--uid', '0', '--gid', '0', '--uname', '', '--gname', ''] : ['--owner=0', '--group=0', '--numeric-owner'];
    run('tar', ['-c', '-z', '-f', archive, ...nobody, '-C', aside, name], { env: { ...process.env, COPYFILE_DISABLE: '1' } });
  }
  console.log(archive);
} finally { rmSync(aside, { recursive: true, force: true }); }

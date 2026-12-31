// Makes the archive that is handed out for one machine: the compiler, the standard library beside it (where wtsc looks for it), the
// first program, the docs, the licence and the notices of others. Nothing is published by it (../.github/workflows/release.yml).
//
//   node release/pack.mjs <wtsc> <machine> [folder for the archive: release/out]
//   <machine>: x86_64-linux, x86_64-windows, arm64-macos: the end of its name, as those of Binaryen are called
//   env WTS_TAG: the tag it is made for; it has to be v and the version
import { chmodSync, copyFileSync, cpSync, mkdirSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { OUT, ROOT, licences, made, place, run, version } from './archive.mjs';

const [binary, machine, to = OUT] = process.argv.slice(2);
if (!binary || !machine) { console.error('node release/pack.mjs <wtsc> <machine> [folder]'); process.exit(2); }
const name = `wtsc-${version()}-${machine}`, windows = machine.endsWith('windows');
const said = run(resolve(binary), ['--version']);
if (said !== `wtsc ${version()}`) throw new Error(`the compiler says ${said}, package.json ${version()}`);

made(name, (folder) => {
  const exe = join(folder, windows ? 'wtsc.exe' : 'wtsc');
  copyFileSync(binary, exe);
  chmodSync(exe, 0o755);
  mkdirSync(join(folder, 'examples'));
  cpSync(join(ROOT, 'lang/std'), join(folder, 'std'), { recursive: true });
  cpSync(join(ROOT, 'examples/hello'), join(folder, 'examples/hello'), { recursive: true, filter: (f) => basename(f) !== '.wts-cache' });
  cpSync(join(ROOT, 'docs'), join(folder, 'docs'), { recursive: true });
  copyFileSync(join(import.meta.dirname, 'README.md'), join(folder, 'README.md'));
  licences(folder);
}, (aside) => {
  const archive = place(to, `${name}.${windows ? 'zip' : 'tar.gz'}`);
  // the tar of Windows writes a .zip; the one of Git, which may stand first on the PATH, does not
  if (windows) run(join(process.env.SystemRoot, 'System32/tar.exe'), ['-a', '-c', '-f', archive, '-C', aside, name]);
  else {
    const nobody = process.platform === 'darwin' ? ['--uid', '0', '--gid', '0', '--uname', '', '--gname', ''] : ['--owner=0', '--group=0', '--numeric-owner'];
    run('tar', ['-c', '-z', '-f', archive, ...nobody, '-C', aside, name], { env: { ...process.env, COPYFILE_DISABLE: '1' } });
  }
  return archive;
});

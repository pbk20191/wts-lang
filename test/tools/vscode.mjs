// The extension as it is handed out, in VS Code itself: a VS Code of its own is downloaded (@vscode/test-electron, which is not a part of
// this repository), the .vsix is installed in it as a user does, and vscode-web.js looks at ../fixtures/vscode-web in it, twice: with no
// wtsc on the PATH, where the Wasm server of the extension has to answer, and with one, where that has to.
//
//   npm install --prefix <folder> @vscode/test-electron@4.0.0
//   node test/tools/vscode.mjs <the .vsix> <folder> [the folder with a wtsc]        (Linux without a screen: xvfb-run -a node ..)
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { delimiter, join, resolve } from 'node:path';

const HERE = import.meta.dirname, [vsix, tools, compiler] = process.argv.slice(2).map((p) => resolve(p));
const { downloadAndUnzipVSCode, runTests, runVSCodeCommand } = createRequire(join(tools, 'x.js'))('@vscode/test-electron');
// short: the socket of VS Code is in it, whose path macOS wants under 104 characters
const aside = mkdtempSync(join(process.platform === 'darwin' ? '/tmp' : tmpdir(), 'wv-'));
const EXE = process.platform === 'win32' ? '.exe' : '';
let failed = false;
try {
  const vscodeExecutablePath = await downloadAndUnzipVSCode({ version: 'stable', cachePath: join(tools, '.vscode-test') });
  const profile = [`--user-data-dir=${join(aside, 'user')}`, `--extensions-dir=${join(aside, 'extensions')}`];
  const { stdout } = await runVSCodeCommand(['--install-extension', vsix, ...profile], { vscodeExecutablePath, version: 'stable', cachePath: join(tools, '.vscode-test'), reuseMachineInstall: true });
  console.log(stdout.trim());
  // the host of tests wants an extension that is being written: one that does nothing
  const host = join(aside, 'host');
  mkdirSync(host);
  writeFileSync(join(host, 'package.json'), JSON.stringify({ name: 'host', publisher: 'test', version: '0.0.1', engines: { vscode: '^1.90.0' } }));
  // beside it, and not in the repository, whose package.json makes a .js a module
  copyFileSync(join(HERE, 'vscode-web.js'), join(host, 'test.js'));
  const bare = process.env.PATH.split(delimiter).filter((folder) => !existsSync(join(folder, `wtsc${EXE}`)));
  for (const [server, path] of [['wasm', bare], ...(compiler ? [['wtsc', [compiler, ...bare]]] : [])]) {
    const workspace = join(aside, `workspace-${server}`);
    cpSync(resolve(HERE, '../fixtures/vscode-web'), workspace, { recursive: true });
    process.env.PATH = path.join(delimiter);
    console.log(`the server ${server}:`);
    await runTests({
      vscodeExecutablePath, extensionDevelopmentPath: host, extensionTestsPath: join(host, 'test.js'),
      launchArgs: [workspace, ...profile, '--skip-welcome', '--skip-release-notes'], extensionTestsEnv: { WTS_SERVER: server },
    });
  }
} catch (e) {
  console.error(e);
  failed = true;
} finally {
  try { rmSync(aside, { recursive: true, force: true, maxRetries: 5 }); } catch { /* Windows: a process of VS Code still holds a file */ }
}
process.exit(failed ? 1 : 0);

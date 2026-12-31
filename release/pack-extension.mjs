// Makes the extension of VS Code as one file, a .vsix: that of ../editors/vscode with the Wasm module of ../compiler-wasm in it, so that
// it needs nothing else. The file is written by vsce, the tool of VS Code for that, which is not a part of this repository:
//
//   npm install --prefix <folder> @vscode/vsce@4.1.1
//   node release/pack-extension.mjs <wtsc_wasm.wasm> <folder> [folder for the .vsix: release/out]
//
// To publish it on the Marketplace is another step, which nothing here takes.
import { cpSync, copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { OUT, ROOT, licences, made, place, run, version } from './archive.mjs';

const [wasm, tools, to = OUT] = process.argv.slice(2);
if (!wasm || !tools) { console.error('node release/pack-extension.mjs <wtsc_wasm.wasm> <folder with @vscode/vsce> [folder]'); process.exit(2); }
const EDITOR = join(ROOT, 'editors/vscode'), vsce = resolve(tools, 'node_modules/@vscode/vsce/vsce');
run(process.execPath, [join(EDITOR, 'pack-web.mjs'), resolve(wasm)]);

made('extension', (folder) => {
  for (const file of ['extension.js', 'client.js', 'wasm.js', 'worker-node.js', 'language-configuration.json', 'README.md']) copyFileSync(join(EDITOR, file), join(folder, file));
  cpSync(join(EDITOR, 'syntaxes'), join(folder, 'syntaxes'), { recursive: true });
  // not all of dist/: CI puts a test there
  for (const file of ['web.js', 'worker.js', 'wtsc_wasm.wasm']) cpSync(join(EDITOR, 'dist', file), join(folder, 'dist', file));
  const manifest = JSON.parse(readFileSync(join(EDITOR, 'package.json'), 'utf8'));
  writeFileSync(join(folder, 'package.json'), `${JSON.stringify({ ...manifest, license: 'SEE LICENSE IN LICENSE' }, null, 2)}\n`);
  licences(folder);
}, (aside) => {
  const file = place(to, `wts-vscode-${version()}.vsix`);
  run(process.execPath, [vsce, 'package', '--no-dependencies', '--out', file], { cwd: join(aside, 'extension') });
  return file;
});

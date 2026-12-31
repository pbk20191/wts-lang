// Makes the archive of the compiler and the language server as a Wasm module, for a page: that of ../compiler-wasm with server.mjs,
// which holds it, and a first use of both. Needs `zip`.
//
//   node release/pack-browser.mjs <wtsc_wasm.wasm> [folder for the archive: release/out]
import { copyFileSync } from 'node:fs';
import { join } from 'node:path';
import { OUT, ROOT, licences, made, place, run, version } from './archive.mjs';

const [wasm, to = OUT] = process.argv.slice(2);
if (!wasm) { console.error('node release/pack-browser.mjs <wtsc_wasm.wasm> [folder]'); process.exit(2); }
const name = `wtsc-${version()}-browser`;
made(name, (folder) => {
  copyFileSync(wasm, join(folder, 'wtsc_wasm.wasm'));
  copyFileSync(join(ROOT, 'compiler-wasm/server.mjs'), join(folder, 'server.mjs'));
  for (const file of ['README.md', 'example.mjs']) copyFileSync(join(import.meta.dirname, 'browser', file), join(folder, file));
  licences(folder);
}, (aside) => {
  const archive = place(to, `${name}.zip`);
  run('zip', ['-q', '-r', '-X', archive, name], { cwd: aside });
  return archive;
});

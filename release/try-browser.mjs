// Tries the archive of pack-browser.mjs as one who has only that: its example, and what its README shows of a page. Needs `unzip`.
//   node release/try-browser.mjs <archive>
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';
import { run } from './archive.mjs';

const archive = resolve(process.argv[2]), aside = mkdtempSync(join(tmpdir(), 'wts-try-'));
try {
  run('unzip', ['-q', archive, '-d', aside]);
  const folder = join(aside, basename(archive, '.zip')), node = (file) => run(process.execPath, [file], { cwd: folder });
  for (const file of ['LICENSE', 'THIRD-PARTY-NOTICES.txt', 'RUST-STANDARD-LIBRARY.html']) assert.ok(existsSync(join(folder, file)), `${file} is not in it`);
  assert.equal(node('example.mjs'), 'run(10) = 90\nwrong.wts:1: 1.5 is no i32');
  // the page of the README, with the bytes from the disk
  const FETCH = "await (await fetch('wtsc_wasm.wasm')).arrayBuffer()", shown = /```js\n([^]*?)```/.exec(readFileSync(join(folder, 'README.md'), 'utf8'))[1];
  assert.ok(shown.includes(FETCH));
  writeFileSync(join(folder, 'page.mjs'), `import { readFileSync } from 'node:fs';\n${shown.replace(FETCH, "readFileSync('wtsc_wasm.wasm')")}console.log(instance.exports.run(21));\n`);
  assert.equal(node('page.mjs'), '42');
  console.log(`${basename(archive)}: ${(readFileSync(archive).length / 1e6).toFixed(1)} MB; its example and what its README shows ran`);
} finally { rmSync(aside, { recursive: true, force: true }); }

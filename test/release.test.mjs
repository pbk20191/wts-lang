// What is handed out says one version everywhere, and the compiler says it: wtsc --version, wtsc --help. How a release is made:
// ../release/RELEASING.md; its archives are tried by ../release/try.mjs.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, skip } from './helpers.mjs';

const read = (file) => readFileSync(resolve(import.meta.dirname, '..', file), 'utf8');
const said = (...args) => { const r = spawnSync(BIN, args, { encoding: 'utf8' }); return [r.status, r.stdout, r.stderr]; };

test('one version: package.json, the two crates and their Cargo.lock; the extension has it without what stands after -', () => {
  const { version } = JSON.parse(read('package.json'));
  for (const crate of ['compiler', 'compiler-wasm']) assert.equal(/^version = "(.*)"$/m.exec(read(`${crate}/Cargo.toml`))[1], version, crate);
  const locked = (file, name) => new RegExp(`name = "${name}"\\r?\\nversion = "(.*)"`).exec(read(file))[1];
  assert.deepEqual([locked('compiler/Cargo.lock', 'wtsc'), locked('compiler-wasm/Cargo.lock', 'wtsc'), locked('compiler-wasm/Cargo.lock', 'wtsc-wasm')], [version, version, version]);
  assert.equal(JSON.parse(read('editors/vscode/package.json')).version, version.replace(/-.*/, ''));
});

test('wtsc --version and --help answer on stdout and end with 0', { skip }, () => {
  const { version } = JSON.parse(read('package.json'));
  for (const flag of ['--version', '-V']) assert.deepEqual(said(flag), [0, `wtsc ${version}\n`, '']);
  const [status, help, wrong] = said('--help');
  assert.deepEqual([status, wrong], [0, '']);
  assert.match(help, /^wtsc <source\.wts/);
  assert.match(help, /wtsc --version, wtsc --help/);
  for (const args of [['-h'], ['build', '--help'], ['lsp', '--help'], ['cache', '-h']]) assert.deepEqual(said(...args), [0, help, ''], args.join(' '));
  // with nothing said it is still a mistake
  assert.deepEqual(said(), [1, '', help]);
});

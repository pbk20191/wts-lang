// What is handed out says one version everywhere, and the compiler says it: wtsc --version, wtsc --help. How a release is made:
// ../release/RELEASING.md; its archives are tried by ../release/try.mjs.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, skip } from './helpers.mjs';
import { make, plan } from '../release/draft.mjs';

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

/** `gh` for a repository with these releases and tags; [done] is what was asked of it that changes something. */
function github(releases, tags = []) {
  const done = [];
  const gh = (args) => {
    if (args[0] === 'api' && /\/releases\?/.test(args[1])) return JSON.stringify(/&page=1$/.test(args[1]) ? releases : []);
    if (args[0] === 'api' && /\/matching-refs\/tags\//.test(args[1])) return JSON.stringify(tags.map((t) => ({ ref: `refs/tags/${t}` })));
    done.push(args.slice(0, 3).concat(args.includes('--target') ? args[args.indexOf('--target') + 1] : []).join(' '));
    return 'https://github.com/o/r/releases/tag/untagged-1\n';
  };
  return { gh, done };
}
const published = { tag_name: 'v0.1.0-alpha.1', draft: false }, draft = { tag_name: 'v0.1.0-alpha.1', draft: true, html_url: 'u' };

test('release: what a run has to do', () => {
  const of = (more, releases = [], tags = []) => {
    const { make, draft } = plan(github(releases, tags).gh, { repo: 'o/r', version: '0.1.0-alpha.1', event: 'workflow_dispatch', ref: 'main', refType: 'branch', wanted: true, main: 'main', ...more });
    return [make, draft];
  };
  const tag = { event: 'push', ref: 'v0.1.0-alpha.1', refType: 'tag', wanted: false };
  assert.deepEqual(of({}), [true, true], 'the button');
  assert.deepEqual(of({}, [draft]), [true, true], 'the button, again');
  assert.deepEqual(of({ wanted: false }, [published]), [true, false], 'the button without the box');
  assert.deepEqual(of({ event: 'pull_request', ref: '24/merge', wanted: false }, [published]), [true, false]);
  assert.deepEqual(of(tag), [true, true], 'a tag that is pushed');
  assert.deepEqual(of(tag, [published], ['v0.1.0-alpha.1']), [false, false], 'the tag that GitHub makes as the draft is published');
  assert.throws(() => of({}, [published]), /is there already: a new release needs a new version/);
  assert.throws(() => of({}, [], ['v0.1.0-alpha.1']), /is there already/);
  assert.deepEqual(of({}, [], ['v0.1.0-alpha.10']), [true, true], 'another tag that begins so');
  assert.throws(() => of({ ref: 'claude/x' }), /a draft is made of main, not of claude\/x/);
  assert.throws(() => of({ ...tag, ref: 'v9.9.9' }), /the tag v9\.9\.9 is not v0\.1\.0-alpha\.1/);
});

test('release: a draft is made, or given new files; what is published is left alone', () => {
  const of = (releases, version = '0.1.0-alpha.1') => { const { gh, done } = github(releases); return [make(gh, { repo: 'o/r', version, commit: 'abc', files: ['out/a'], notes: 'n' }), done]; };
  assert.deepEqual(of([])[1], ['release create v0.1.0-alpha.1 abc']);
  assert.match(of([])[0], /^a draft of v0\.1\.0-alpha\.1, of abc: https:/);
  assert.deepEqual(of([draft])[1], ['release upload v0.1.0-alpha.1', 'release edit v0.1.0-alpha.1 abc']);
  assert.deepEqual(of([published]), ['v0.1.0-alpha.1 is published: it is left as it is', []]);
  const { gh, done } = github([]), all = [];
  make((args) => { all.push(args); return gh(args); }, { repo: 'o/r', version: '1.0.0', commit: 'abc', files: ['out/a'], notes: 'n' });
  assert.ok(all.at(-1).includes('--draft') && !all.at(-1).includes('--prerelease') && done.length === 1);
});

// The draft of a release that the workflow makes (../release/draft.mjs): what a run has to do, and what it asks of GitHub, whose `gh` is a
// stand-in here. For Node alone: it is a script of the workflow, and no part of the compiler or of what it writes.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { make, plan } from '../release/draft.mjs';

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

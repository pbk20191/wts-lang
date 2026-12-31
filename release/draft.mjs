// What the workflow ../.github/workflows/release.yml does about the release on GitHub: a draft, which nobody else sees until a person
// publishes it. Nothing here publishes one, makes a tag or takes a file from a release that is published.
//
//   node release/draft.mjs plan           what the run has to do, as outputs of a step: make=, whether the files are made; draft=, whether
//                                         a draft is made of them
//   node release/draft.mjs make <folder>  the draft, with the files of the folder
//
// A draft is made by the button Run workflow, or by a tag v<version> that is pushed. The button needs no tag: the draft names the commit,
// and GitHub makes the tag there when the draft is published. That tag starts the workflow again, which then finds the release published
// and leaves it alone. Where there is a draft of the version already, its files are replaced and it names the new commit; its words stay.
// env: those of a run, GITHUB_*; DRAFT, `true` where the button asks for a draft; DEFAULT_BRANCH; GH_TOKEN, for `gh`.
import { spawnSync } from 'node:child_process';
import { appendFileSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

const ask = (gh, path) => JSON.parse(gh(['api', path]));
/** The release of [tag]: published, a draft (seen by a token that may write alone), or none. */
const releaseOf = (gh, repo, tag) => {
  for (let page = 1; ; page++) {
    const all = ask(gh, `repos/${repo}/releases?per_page=100&page=${page}`), found = all.find((r) => r.tag_name === tag);
    if (found || all.length < 100) return found;
  }
};

/** What a run has to do: { make, draft, why }. [event] is that of GitHub, [ref] the branch or tag it runs on. */
export function plan(gh, { repo, version, event, ref, refType, wanted, main }) {
  const tag = `v${version}`, pushed = event === 'push' && refType === 'tag';
  if (pushed && ref !== tag) throw new Error(`the tag ${ref} is not ${tag}, the version of package.json`);
  if (!pushed && !(event === 'workflow_dispatch' && wanted)) return { make: true, draft: false, why: 'the files are made and tried, and left with the run' };
  const published = releaseOf(gh, repo, tag)?.draft === false;
  if (pushed) return published ? { make: false, draft: false, why: `${tag} is published: it is left as it is` } : { make: true, draft: true, why: `a draft of ${tag}` };
  if (ref !== main) throw new Error(`a draft is made of ${main}, not of ${ref}`);
  if (published || ask(gh, `repos/${repo}/git/matching-refs/tags/${tag}`).some((r) => r.ref === `refs/tags/${tag}`)) throw new Error(`${tag} is there already: a new release needs a new version (release/RELEASING.md)`);
  return { make: true, draft: true, why: `a draft of ${tag}` };
}

/** The draft of [version] at [commit] with [files]: what was done, in a line. */
export function make(gh, { repo, version, commit, files, notes }) {
  const tag = `v${version}`, there = releaseOf(gh, repo, tag);
  if (there && !there.draft) return `${tag} is published: it is left as it is`;
  if (there) {
    gh(['release', 'upload', tag, ...files, '--clobber', '--repo', repo]);
    gh(['release', 'edit', tag, '--draft', '--target', commit, '--repo', repo]);
    return `the draft of ${tag} has the files of ${commit} now: ${there.html_url}`;
  }
  const url = gh(['release', 'create', tag, ...files, '--draft', ...(version.includes('-') ? ['--prerelease'] : []), '--target', commit, '--title', `wtsc ${version}`, '--notes-file', notes, '--repo', repo]).trim();
  return `a draft of ${tag}, of ${commit}: ${url}`;
}

if (process.argv?.[1] && resolve(process.argv[1]) === import.meta.filename) {
  const gh = (args) => {
    const r = spawnSync('gh', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
    if (r.status !== 0) throw r.error ?? new Error(`gh ${args.slice(0, 3).join(' ')}: ${r.stderr}`);
    return r.stdout;
  };
  const { env } = process, { version } = JSON.parse(readFileSync(join(import.meta.dirname, '../package.json'), 'utf8'));
  const tell = (line) => { console.log(line); if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, `${line}\n`); };
  const [, , command, folder] = process.argv, repo = env.GITHUB_REPOSITORY;
  try {
    if (command === 'plan') {
      const { make, draft, why } = plan(gh, { repo, version, event: env.GITHUB_EVENT_NAME, ref: env.GITHUB_REF_NAME, refType: env.GITHUB_REF_TYPE, wanted: env.DRAFT === 'true', main: env.DEFAULT_BRANCH });
      if (env.GITHUB_OUTPUT) appendFileSync(env.GITHUB_OUTPUT, `make=${make}\ndraft=${draft}\n`);
      tell(why);
    } else if (command === 'make' && folder) {
      const files = readdirSync(folder).sort().map((f) => join(folder, f));
      tell(make(gh, { repo, version, commit: env.GITHUB_SHA, files, notes: join(import.meta.dirname, 'NOTES.md') }));
    } else throw new Error('node release/draft.mjs plan | make <folder>');
  } catch (e) {
    tell(e.message);
    process.exit(1);
  }
}

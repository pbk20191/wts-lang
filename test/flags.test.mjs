// The features that the build has to name (--features): throw and try, the strings of JavaScript, a second memory, a shared memory.
// Without the feature the source is refused, and nothing stands in for it. When<"x", T> on a method, a static and a memory;
// a function or a class that is named only where the build does not go is not in the module.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, OUT, buildFiles, lang, outside, watOf, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
/** wtsc alone, without TypeScript beside it: what it says, or '' when it takes the source. */
const alone = (name, source, args = []) => {
  const f = resolve(OUT, `${name}${E}`);
  writeFileSync(f, source);
  const r = spawnSync(BIN, [f, '-o', resolve(OUT, `${name}.alone.wat`), ...args], { encoding: 'utf8' });
  return r.status === 0 ? '' : r.stderr;
};
const NONE = ['--features='];

lang('throw and try need exceptions or exceptionsLegacy; the legacy form is try and catch, and does the same', () => {
  const source = `class Bad { code: i32; constructor(code: i32) { this.code = code; } }
    let closed: i32 = 0;
    function risky(k: i32): i32 { if (k > 2) { throw new Bad(k); } return k; }
    export function run(k: i32): i32 {
      try { return risky(k); } catch (e) { if (e instanceof Bad) { return -e.code; } return -1; } finally { closed = closed + 1; }
    }
    export function done(): i32 { return closed; }`;
  assert.match(alone('throw_none', source, NONE), /throw needs the feature exceptions or exceptionsLegacy: --features=\+exceptions/);
  assert.match(alone('try_none', 'export function f(): i32 { try { return 1; } finally { } }', NONE), /try needs the feature exceptions or exceptionsLegacy/);
  const now = buildFiles('throw_now', { [`m${E}`]: source }, { args: ['--features=exceptions'] });
  const legacy = buildFiles('throw_legacy', { [`m${E}`]: source }, { args: ['--features=exceptionsLegacy'] });
  assert.match(watOf('throw_now'), /\(try_table \(catch \$thrown/);
  assert.doesNotMatch(watOf('throw_legacy'), /try_table/);
  assert.match(watOf('throw_legacy'), /\(try \(do .*\(catch \$thrown \(br \$caught\.\d+\)\)\)/s);
  for (const g of [now, legacy]) assert.deepEqual([g.run(1), g.run(5), g.run(2), g.done()], [1, -5, 2, 3]);
  assert.match(alone('both', source, ['--features=exceptions,exceptionsLegacy']), /exceptions and exceptionsLegacy are two forms of one thing/);
});

lang('a text needs jsString or jsStringImports; a second memory multiMemory; a SharedMemory threads', () => {
  assert.match(alone('text_none', 'export function f(): string { return "a"; }', NONE), /a string of JavaScript .* needs the feature jsString or jsStringImports/);
  assert.equal(alone('text_free', 'export function f(a: i32): i32 { return a; }', NONE), '');
  const two = `${outside('env', 'export const memory: Memory; export const other: Memory;', 'memory, other')}
    export function f(a: i32): i32 { return load_i32(a, 0, memory) + load_i32(a, 0, other); }`;
  assert.match(alone('memory_two', two, NONE), /a second memory needs the feature multiMemory/);
  assert.equal(alone('memory_two_on', two, ['--features=multiMemory']), '');
  const shared = `${outside('env', 'export const memory: SharedMemory;', 'memory')}
    export function f(a: i32): i32 { store_i32(a, 7); return load_i32(a); }`;
  assert.match(alone('shared_none', shared, NONE), /a SharedMemory needs the feature threads/);
  const g = buildFiles('shared_on', { [`m${E}`]: shared.replace("import './", "import '../") }, {
    args: ['--features=threads'], passes: ['--enable-threads'], imports: { env: { memory: new WebAssembly.Memory({ initial: 1, maximum: 65536, shared: true }) } },
  });
  assert.match(watOf('shared_on'), /\(import "env" "memory" \(memory \$memory 0 65536 shared\)\)/);
  assert.equal(g.f(16), 7);
});

lang('When<"x", T> on a method, a static and a memory: there with the feature only, and used under its guard only', () => {
  const source = (guarded) => `${outside('env', 'export const memory: Memory; export const wide: When<"feature.multiMemory", Memory>;', 'memory, wide', '../')}
    class Job {
      id: i32 = 3;
      static waits: When<"feature.threads",i32> = 5;
      static count(by: When<"feature.threads",i32>): i32 { return Job.waits + by; }
      lock(by: When<"feature.threads",i32>): i32 { return this.id + by; }
      plain(): i32 { return this.id; }
    }
    export function f(a: i32): i32 {
      const j = new Job();
      let n = j.plain() + load_i32(a, 0, memory);
      ${guarded}
      return n;
    }`;
  const uses = 'if ($wts.feature.threads) { n = n + j.lock(1) + Job.count(2) + Job.waits; } if ($wts.feature.multiMemory) { n = n + load_i32(a, 0, wide); }';
  const memory = () => new WebAssembly.Memory({ initial: 1 });
  const on = buildFiles('when_more_on', { [`m${E}`]: source(uses) }, { args: ['--features=threads,multiMemory'], imports: { env: { memory: memory(), wide: memory() } } });
  assert.equal(on.f(0), 3 + 4 + 7 + 5);
  const off = buildFiles('when_more_off', { [`m${E}`]: source(uses) }, { args: NONE, imports: { env: { memory: memory() } } });
  assert.equal(off.f(0), 3);
  const wat = watOf('when_more_off');
  for (const gone of ['$Job.lock', '$Job::count', '$Job::waits', '$wide']) assert.ok(!wat.includes(gone), `${gone} is not in the module without its feature`);
  assert.ok(wat.includes('$Job.plain'));
  // outside the guard: refused, and the same whether the feature is on or not
  for (const [use, said] of [
    ['n = n + j.lock(1);', /j\.lock\(\) is there with the feature threads only/],
    ['n = n + Job.count(2);', /Job\.count is there with the feature threads only/],
    ['n = n + Job.waits;', /Job\.waits is there with the feature threads only/],
    ['n = n + load_i32(a, 0, wide);', /wide is there with the feature multiMemory only/],
  ]) {
    const text = source(use).replace("import '../", "import './");
    for (const args of [NONE, ['--features=threads,multiMemory']]) assert.match(alone('when_more_bad', text, args), said, `${use} ${args}`);
  }
});

lang('a function and a class that are named only where the build does not go are not written', () => {
  const source = `class Big { v: i32 = 1; } class Small { v: i32 = 2; }
    function deep(): i32 { return new Big().v; }
    function big(): i32 { return deep() + 40; }
    function small(): i32 { return new Small().v; }
    function again(n: i32): i32 { return n > 0 ? again(n - 1) : 0; }
    export function pick(): i32 { if ($wts.feature.threads) { return big() + again(2); } else { return small(); } }
    export function also(): i32 { return $wts.feature.threads ? big() : 7; }`;
  const off = buildFiles('untaken_off', { [`m${E}`]: source }, { args: NONE });
  assert.deepEqual([off.pick(), off.also()], [2, 7]);
  const wat = watOf('untaken_off');
  for (const gone of ['$big', '$deep', '$again', '$Big']) assert.ok(!wat.includes(`${gone} `) && !wat.includes(`${gone}.`), `${gone} is not written`);
  assert.ok(wat.includes('(func $small') && wat.includes('(type $Small'));
  const on = buildFiles('untaken_on', { [`m${E}`]: source }, { args: ['--features=threads'] });
  assert.deepEqual([on.pick(), on.also()], [41, 41]);
  assert.ok(!watOf('untaken_on').includes('(func $small'), 'small is named on the other side only');
  // what something else names stays
  const kept = buildFiles('untaken_kept', { [`m${E}`]: `${source}\nexport function other(): i32 { return big(); }` }, { args: NONE });
  assert.equal(kept.other(), 41);
});

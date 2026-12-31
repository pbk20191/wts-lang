// What the build says: --features and --define, read in a source as $wts.feature.x and $wts.define.NAME; When<"x", T>; the predicates of types.
// The side that is not taken leaves nothing: the module is the one of a source that has the taken side alone.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, OUT, buildFiles, lang, watOf, SUBSET_EXT } from './helpers.mjs';

const E = SUBSET_EXT;
/** wtsc alone, without TypeScript beside it: what it says, or '' when it takes the source. */
const alone = (name, source, args = []) => {
  const f = resolve(OUT, `${name}${E}`);
  writeFileSync(f, source);
  const r = spawnSync(BIN, [f, '-o', resolve(OUT, `${name}.alone.wat`), ...args], { encoding: 'utf8' });
  return r.status === 0 ? '' : r.stderr;
};
const same = (name, source, args, plain) => {
  const a = buildFiles(`${name}_a`, { [`m${E}`]: source }, { args });
  const b = buildFiles(`${name}_b`, { [`m${E}`]: plain });
  const lines = (n) => watOf(n).split('\n').filter((l) => l.trim() !== '').join('\n');
  assert.equal(lines(`${name}_a`), lines(`${name}_b`), `${name}: the same module, line for line`);
  return [a, b];
};

lang('$wts.feature and $wts.define decide if, ?:, && and switch when the module is made: the other side is not in it', () => {
  const source = `class Big { v: i32 = 1; } class Small { v: i32 = 2; }
    function big(): i32 { return new Big().v + 40; }
    function small(): i32 { return new Small().v; }
    export function pick(): i32 { if ($wts.feature.threads) { return big(); } else { return small(); } }
    export function count(): i32 { return $wts.define.COUNT * 2; }
    export function scale(x: f64): f64 { return $wts.define.FAST ? x * $wts.define.SCALE : x / 3.0; }
    export function both(x: i32): bool { return $wts.define.FAST && x > 1; }
    export function mode(): i32 { switch ($wts.define.COUNT) { case 1: return 10; case 7: return 70; default: return 0; } }
    export function named(): i32 { if ($wts.define.NAME === "release") { return 1; } return 2; }`;
  // what is named on the other side only is not written: the plain source has the taken one alone
  const plain = (pick, fast) => `${pick === 'big' ? 'class Big { v: i32 = 1; }' : 'class Small { v: i32 = 2; }'}
    ${pick === 'big' ? 'function big(): i32 { return new Big().v + 40; }' : 'function small(): i32 { return new Small().v; }'}
    export function pick(): i32 { { return ${pick}(); } }
    export function count(): i32 { return 7 * 2; }
    export function scale(x: f64): f64 { return ${fast ? 'x * 1.5' : 'x / 3.0'}; }
    export function both(x: i32): bool { return ${fast ? 'x > 1' : 'false'}; }
    export function mode(): i32 { { return 70; } }
    export function named(): i32 { ${fast ? '{ return 1; }' : ''} return 2; }`;
  const [on] = same('branch_on', source, ['--features=threads', '--define', 'COUNT=7', '--define=FAST', '--define', 'SCALE=1.5', '--define', 'NAME=release'], plain('big', true));
  assert.deepEqual([on.pick(), on.count(), on.scale(2), on.both(2), on.mode(), on.named()], [41, 14, 3, 1, 70, 1]);
  const [off] = same('branch_off', source, ['--define', 'COUNT=7', '--define', 'FAST=false', '--define', 'SCALE=1.5', '--define', 'NAME=dev'], plain('small', false));
  assert.deepEqual([off.pick(), off.count(), off.scale(3), off.both(2), off.named()], [2, 14, 1, 0, 2]);
  assert.match(alone('define_none', 'export function f(): i32 { return $wts.define.COUNT; }'), /\$wts\.define\.COUNT: the build does not say it \(--define COUNT=value\)/);
  assert.match(alone('feature_none', 'export function f(): bool { return $wts.feature.thread; }'), /no feature thread \(there are: /);
});

lang('a text of --define is a string of the module', () => {
  const g = buildFiles('define_text', { [`m${E}`]: 'export function name(): string { return $wts.define.NAME; }' }, { args: ['--define', 'NAME=vale'] });
  assert.equal(g.name(), 'vale');
});

lang('isInteger<T>() and the others are known in each copy of a generic function: the side for another type need not fit this one', () => {
  const source = `function half<T extends number>(x: T): f64 {
      if (isInteger<T>()) { return f64(i32(x) >> 1); } else { return x / 2.0; }
    }
    function ref<T>(x: T): bool { return isReference<T>(); }
    class P { v: i32 = 5; }
    export function a(): f64 { return half<i32>(9); }
    export function b(): f64 { return half<f64>(9.0); }
    export function c(): bool { return ref<P>(new P()) && !ref<i32>(1); }
    export function sizes(): i32 { return sizeof<i32>() * 1000 + sizeof<f64>() * 100 + sizeof<i64>() * 10 + sizeof<f32>(); }
    export function kinds(): i32 { return (isReference<P>() ? 1 : 0) + (isReference<i32>() ? 10 : 0) + (isNullable<P | null>() ? 100 : 0) + (isNullable<f64>() ? 1000 : 0); }
    export function ids(): bool { return typeId<i32>() != typeId<f64>() && typeId<P>() == typeId<P>(); }`;
  const g = buildFiles('predicates', { [`m${E}`]: source });
  assert.deepEqual([g.a(), g.b(), g.c(), g.sizes(), g.kinds(), g.ids()], [4, 4.5, 1, 4884, 101, 1]);
  assert.match(alone('sizeof_ref', 'class P {} export function f(): i32 { return sizeof<P>(); }'), /sizeof<P>\(\): a number, a bool or a v128 has a size in bytes/);
});

lang('--features: the names, both spellings, with and without; two forms of one thing are not taken together', () => {
  const source = 'export function f(): i32 { return ($wts.feature.multiMemory ? 1 : 0) + ($wts.feature.threads ? 10 : 0) + ($wts.feature.exceptionsLegacy ? 100 : 0); }';
  const f = (name, ...args) => buildFiles(name, { [`m${E}`]: source }, { args }).f();
  assert.equal(f('ft0', '--features='), 0);
  assert.equal(f('ft7'), 1, 'env WTSC_FEATURES (helpers.mjs) is what a build without the argument has');
  assert.equal(f('ft8', '--features=+threads'), 11, 'and what +a goes on from');
  assert.equal(f('ft1', '--features=multi-memory,threads'), 11);
  assert.equal(f('ft2', '--features=multiMemory,threads', '--features=-threads,+exceptions-legacy'), 101);
  assert.equal(f('ft3', '--features=multiMemory', '--features=threads'), 10);
  assert.match(alone('ft4', source, ['--features=treads']), /--features: no feature treads \(there are: exceptions, exceptionsLegacy, jsString, jsStringImports, jspi, memory64, multiMemory, relaxedSimd, threads\)/);
  assert.match(alone('ft5', source, ['--features=exceptions,exceptionsLegacy']), /exceptions and exceptionsLegacy are two forms of one thing/);
  assert.match(alone('ft6', source, ['--features=jsString,jsStringImports']), /jsString and jsStringImports are two forms of one thing/);
});

lang('wtsc binaryen-flags: the list for wasm-opt, written out; a feature adds its own', () => {
  const flags = (...args) => spawnSync(BIN, ['binaryen-flags', ...args], { encoding: 'utf8' }).stdout.trim().split(' ');
  const base = flags('--features=');
  assert.ok(!base.includes('--all-features') && base.includes('--enable-gc') && base.includes('--enable-simd') && base.includes('--enable-tail-call') && base.includes('--enable-threads'));
  assert.ok(!base.includes('--enable-relaxed-simd') && !base.includes('--enable-multimemory'));
  assert.deepEqual(flags('--features=relaxedSimd,multiMemory').filter((f) => !base.includes(f)), ['--enable-multimemory', '--enable-relaxed-simd']);
});

lang('When<"x", T>: a field, a variable and a function that are there with the feature only; each build is the module of its own source', () => {
  const source = `class Job { id: i32 = 3; lock: When<"feature.threads",i32> = 9; }
    let waits: When<"feature.threads",i32> = 5;
    function locked(j: Job, by: When<"feature.threads",i32>): i32 { j.lock = j.lock + by + waits; return j.lock; }
    export function run(): i32 {
      const j = new Job();
      if ($wts.feature.threads) { waits++; return locked(j, 1) + j.id; }
      return $wts.feature.threads ? j.lock : j.id;
    }`;
  const on = `class Job { id: i32 = 3; lock: i32 = 9; }
    let waits: i32 = 5;
    function locked(j: Job, by: i32): i32 { j.lock = j.lock + by + waits; return j.lock; }
    export function run(): i32 {
      const j = new Job();
      { waits++; return locked(j, 1) + j.id; }
      return j.lock;
    }`;
  const off = `class Job { id: i32 = 3; }
    export function run(): i32 {
      const j = new Job();
      return j.id;
    }`;
  assert.equal(same('when_on', source, ['--features=threads'], on)[0].run(), 19);
  assert.equal(same('when_off', source, [], off)[0].run(), 3);
  assert.doesNotMatch(watOf('when_off_a'), /lock|waits|locked/);
});

lang('what is there with a feature is used inside if ($wts.feature.x): elsewhere it is refused, the same with the feature on and off', () => {
  const cases = [
    ['class Job { lock: When<"feature.threads",i32> = 9; } export function f(): i32 { return new Job().lock; }', /Job\.lock is there with the feature threads only: it is used inside `if \(\$wts\.feature\.threads\)`/],
    ['class Job { lock: When<"feature.threads",i32> = 9; } export function f(): void { new Job().lock = 1; }', /Job\.lock is there with the feature threads only/],
    ['let waits: When<"feature.threads",i32> = 5; export function f(): i32 { return waits; }', /waits is there with the feature threads only/],
    ['let waits: When<"feature.threads",i32> = 5; export function f(): void { waits = 2; }', /waits is there with the feature threads only/],
    ['function g(a: When<"feature.threads",i32>): i32 { return a; } export function f(): i32 { return g(1); }', /g\(\) is there with the feature threads only/],
    ['let waits: When<"feature.threads",i32> = 5; export function f(): i32 { if ($wts.feature.multiMemory) { return waits; } return 0; }', /waits is there with the feature threads only/, '--features=multiMemory'],
    ['let waits: When<"feature.threads",i32> = 5; export function f(): i32 { if (!$wts.feature.threads) { return waits; } return 0; }', /waits is there with the feature threads only/, null, 'off'],
  ];
  for (const [n, [source, re, more, only]] of cases.entries()) {
    const said = ['on', 'off'].filter((k) => !only || k === only).map((k) => alone(`guard_${n}_${k}`, source, [...(k === 'on' ? ['--features=+threads'] : []), ...(more ? [more.replace('=', '=+')] : [])]));
    for (const s of said) assert.match(s, re, source);
    assert.equal(new Set(said.map((s) => s.replace(/guard_\d+_\w+/g, ''))).size, 1, 'the same words in both builds');
  }
  assert.equal(alone('guard_else', 'let waits: When<"feature.threads",i32> = 5; export function f(): i32 { if (!$wts.feature.threads) { return 0; } else { return waits; } }'), '');
  assert.equal(alone('guard_and', 'let waits: When<"feature.threads",i32> = 5; export function f(): bool { return $wts.feature.threads && waits > 1; }', ['--features=threads']), '');
  assert.match(alone('when_local', 'export function f(): i32 { let a: When<"feature.threads",i32> = 1; return a; }'), /When<\.\.> is for a field, a variable at the top, a parameter or a result/);
  assert.match(alone('when_name', 'let a: When<"feature.thread", i32> = 1;'), /no feature thread/);
  assert.match(alone('when_bare', 'let a: When<"threads", i32> = 1;'), /When<"feature\.x", T> or <"define\.NAME", T>/, 'the bare name of before is no key');
});

lang('When and Unless, by a feature and by a bool of the build: each build is the module of the source written for it; a touch outside its guard is refused in every build', () => {
  const source = `class Job { id: i32 = 3; lock: When<"feature.threads", i32> = 9; spin: Unless<"feature.threads", i32> = 4; trace: When<"define.TRACE", i32> = 100; both: When<"feature.threads", Unless<"define.TRACE", i32>> = 1000; }
    let single: Unless<"feature.threads", i32> = 5;
    function alone(j: Job, by: Unless<"feature.threads", i32>): i32 { return j.spin + by + single; }
    export function run(): i32 {
      const j = new Job();
      let n = j.id;
      if ($wts.feature.threads) { n += j.lock; } else { n += alone(j, 1); }
      if (!$wts.feature.threads) { n += j.spin; }
      n += $wts.feature.threads ? 0 : single;
      if ($wts.define.TRACE) { n += j.trace; }
      if ($wts.feature.threads && !$wts.define.TRACE) { n += j.both; }
      return n;
    }`;
  const threads = `class Job { id: i32 = 3; lock: i32 = 9; both: i32 = 1000; }
    export function run(): i32 {
      const j = new Job();
      let n = j.id;
      { n += j.lock; }
      n += 0;
      { n += j.both; }
      return n;
    }`;
  const plain = `class Job { id: i32 = 3; spin: i32 = 4; trace: i32 = 100; }
    let single: i32 = 5;
    function alone(j: Job, by: i32): i32 { return j.spin + by + single; }
    export function run(): i32 {
      const j = new Job();
      let n = j.id;
      { n += alone(j, 1); }
      { n += j.spin; }
      n += single;
      { n += j.trace; }
      return n;
    }`;
  assert.equal(same('unless_on', source, ['--features=threads', '--define', 'TRACE=false'], threads)[0].run(), 3 + 9 + 1000);
  assert.equal(same('unless_off', source, ['--define', 'TRACE=true'], plain)[0].run(), 3 + 10 + 4 + 5 + 100);
  // the right of `||`: reached only where the left does not hold
  const right = 'let single: Unless<"feature.threads", i32> = 5; export function f(): bool { return $wts.feature.threads || single > 1; }';
  assert.equal(alone('unless_or_on', right, ['--features=+threads']), '');
  assert.equal(alone('unless_or_off', right), '');
  const cases = [
    ['class Job { spin: Unless<"feature.threads", i32> = 4; } export function f(): i32 { return new Job().spin; }', /Job\.spin is there only where !\$wts\.feature\.threads holds/],
    ['class Job { spin: Unless<"feature.threads", i32> = 4; } export function f(): i32 { if ($wts.feature.threads) { return new Job().spin; } return 0; }', /Job\.spin is there only where !\$wts\.feature\.threads holds/],
    ['let t: When<"define.TRACE", i32> = 1; export function f(): i32 { return t; }', /t is there only where \$wts\.define\.TRACE holds/],
    ['let t: Unless<"define.TRACE", i32> = 1; export function f(): i32 { if ($wts.define.TRACE) { return t; } return 0; }', /t is there only where !\$wts\.define\.TRACE holds/],
    ['let b: When<"feature.threads", Unless<"define.TRACE", i32>> = 1; export function f(): i32 { if ($wts.feature.threads) { return b; } return 0; }', /b is there only where !\$wts\.define\.TRACE holds: it is used inside `if \(\$wts\.feature\.threads && !\$wts\.define\.TRACE\)`/],
  ];
  // a use under a guard of the build is read only in the build that takes that side: those are held in that build (the first)
  for (const [n, [text, re]] of cases.entries()) {
    const builds = [['--features=+threads', '--define', 'TRACE=true'], ['--define', 'TRACE=false']].slice(0, /if \(/.test(text) ? 1 : 2);
    const said = builds.map((args, k) => alone(`unless_${n}_${k}`, text, args));
    for (const s of said) assert.match(s, re, text);
    assert.equal(new Set(said.map((s) => s.replace(/unless_\d+_\d+/g, ''))).size, 1, 'the same words in both builds');
  }
  assert.match(alone('when_number', 'let a: When<"define.COUNT", i32> = 1;', ['--define', 'COUNT=3']), /COUNT of the build is no bool/);
  assert.match(alone('when_text', 'let a: Unless<"define.MODE", i32> = 1;', ['--define', 'MODE=fast']), /MODE of the build is no bool/);
  assert.match(alone('when_unsaid', 'let a: When<"define.NONE", i32> = 1;'), /the build says nothing of NONE/);
});

lang('$wts is the compiler\'s one name: no declaration has it, and every other name with $ is free', () => {
  for (const source of ['let $wts: i32 = 1;', 'function $wts(): void {}', 'class $wts {}', 'class C { $wts: i32 = 0; }', 'export function f($wts: i32): i32 { return 1; }']) {
    assert.match(alone('dollar', source), /\$wts is the name of the compiler: no declaration has it/, source);
  }
  assert.equal(alone('dollar_free', 'class C { static readonly $id: i32 = 3; $1: i32 = 4; } let $feature: i32 = 1; function $define($x: i32): i32 { return $x + $feature; } export function f(): i32 { return $define(C.$id) + new C().$1; }'), '');
});

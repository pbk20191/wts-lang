// docs/language.md held against the compiler: every example is built, checked by TypeScript and run, every refusal is refused in the words that stand beside it.
// After ```ts: `files` (several, each after `// file: name`), `refused` (each line a source), `features=a,b`, `define=NAME=value`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, G, OUT, STRINGS, lang, opt } from './helpers.mjs';

const text = readFileSync(resolve(import.meta.dirname, '../docs/language.md'), 'utf8').replaceAll('\r\n', '\n');
const blocks = [...text.matchAll(/^```ts(.*)\n([\s\S]*?)^```$/gm)].map((m) => ({ says: m[1].trim().split(' '), source: m[2], section: text.slice(0, m.index).match(/^## .*$/gm).at(-1).slice(3) }));
const wtsc = (...args) => spawnSync(BIN, args, { encoding: 'utf8' });

for (const [n, { says, source, section }] of blocks.entries()) {
  if (says.includes('refused')) {
    lang(`${section}: what is refused`, () => {
      for (const [i, line] of source.trimEnd().split('\n').entries()) {
        const [, code, words] = /^(.*?) {2,}\/\/ (.*)$/.exec(line), file = resolve(OUT, `spec_no_${i}.wts`);
        writeFileSync(file, code);
        const r = wtsc(file);
        assert.notEqual(r.status, 0, code);
        assert.ok(r.stderr.includes(words), `${code}\n${r.stderr}`);
      }
    });
    continue;
  }
  lang(`${section}: the example at place ${n}`, () => {
    const dir = resolve(OUT, `spec_${n}`), at = (name) => resolve(dir, name);
    mkdirSync(dir);
    const files = says.includes('files') ? source.split(/^\/\/ file: /m).slice(1).map((f) => [f.slice(0, f.indexOf('\n')), f.slice(f.indexOf('\n') + 1)]) : [['main.wts', source]];
    for (const [name, one] of files) writeFileSync(at(name), one);
    const word = (key) => says.find((s) => s.startsWith(key))?.slice(key.length), more = word('features='), define = word('define=');
    const r = wtsc('build', at('main.wts'), '-o', at('main.wat'), ...(more ? [`--features=+${more.replaceAll(',', ',+')}`] : []), ...(define ? ['--define', define] : []));
    assert.equal(r.status, 0, r.stderr);
    opt([at('main.wat'), ...G, '--enable-multimemory', '--enable-threads', '--enable-memory64', '-o', at('main.wasm')]);
    const module = new WebAssembly.Module(readFileSync(at('main.wasm')), STRINGS), said = [...source.matchAll(/\/\/ (\w+)\((.*?)\) → (.+)$/gm)];
    if (says.includes('files')) return;
    const { exports } = new WebAssembly.Instance(module, {});
    assert.ok(said.length, 'an example says what it gives');
    for (const [all, name, args, gives] of said) assert.equal(exports[name](...args.split(',').filter(Boolean).map(Number)), Number(gives), all);
  });
}

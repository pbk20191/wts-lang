// A comment is only a comment: the compiler takes nothing from one. The same sources without their comments give the same module.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { BIN, FIXTURES, G, OUT, lang, opt, SUBSET_EXT } from './helpers.mjs';

const HELLO = resolve(import.meta.dirname, '../examples/hello');

/** [text] without its comments: a block is a space, a line ends where its comment began. Texts and templates stay as they are. */
function bare(text) {
  let out = '', i = 0, taken = 0;
  while (i < text.length) {
    const c = text[i], two = text.slice(i, i + 2);
    if (c === '"' || c === "'" || c === '`') {
      let j = i + 1;
      while (j < text.length && text[j] !== c) j += text[j] === '\\' ? 2 : 1;
      out += text.slice(i, j + 1);
      i = j + 1;
    } else if (two === '//') {
      while (i < text.length && text[i] !== '\n') i++;
      taken++;
    } else if (two === '/*') {
      i = text.indexOf('*/', i + 2) + 2;
      out += ' ';
      taken++;
    } else {
      out += c;
      i++;
    }
  }
  return { text: out, taken };
}

lang('the sources without their comments are the same module, byte for byte', () => {
  for (const [name, from, entry] of [['ui', FIXTURES, `ui${SUBSET_EXT}`], ['generics', FIXTURES, `generics${SUBSET_EXT}`], ['hello', HELLO, `hello${SUBSET_EXT}`]]) {
    const made = ['with', 'bare'].map((how) => {
      const dir = resolve(OUT, `comments-${name}`, how);
      cpSync(from, dir, { recursive: true });
      let taken = 0;
      if (how === 'bare') {
        for (const f of readdirSync(dir, { recursive: true }).filter((f) => f.endsWith(SUBSET_EXT))) {
          const b = bare(readFileSync(resolve(dir, f), 'utf8'));
          writeFileSync(resolve(dir, f), b.text);
          taken += b.taken;
        }
        assert.ok(taken > 0, `${name} has comments to take out`);
      }
      const wat = resolve(dir, 'out.wat'), wasm = resolve(dir, 'out.wasm');
      const r = spawnSync(BIN, [resolve(dir, entry), '-o', wat], { encoding: 'utf8' });
      assert.equal(r.status, 0, r.stderr);
      opt([wat, ...G, '-o', wasm]);
      // the first line names the file that it was made from
      return { wat: readFileSync(wat, 'utf8').split('\n').slice(1).join('\n'), wasm: readFileSync(wasm) };
    });
    assert.equal(made[1].wat, made[0].wat, name);
    assert.deepEqual(made[0].wasm, made[1].wasm, name);
  }
});

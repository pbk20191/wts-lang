// Writes the extension of VS Code for the Web: dist/web.js (client.js, wasm.js and web.js, as one file), dist/worker.js (server.mjs of
// compiler-wasm and worker.js) and dist/wtsc_wasm.wasm; the last two are also what the extension on a machine runs where there is no
// wtsc. Build the Wasm module first:
//   cargo build --profile small --target wasm32-unknown-unknown --manifest-path ../../compiler-wasm/Cargo.toml
//   node pack-web.mjs [the .wasm]
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const HERE = import.meta.dirname, WASM_CRATE = resolve(HERE, '../../compiler-wasm');
const wasm = process.argv[2] ?? ['small', 'release'].map((p) => join(WASM_CRATE, 'target/wasm32-unknown-unknown', p, 'wtsc_wasm.wasm')).find((f) => existsSync(f));
if (!wasm || !existsSync(wasm)) throw new Error('the Wasm module is not built: cargo build --profile small --target wasm32-unknown-unknown in compiler-wasm');
const read = (file) => readFileSync(file, 'utf8');
const dist = join(HERE, 'dist');
mkdirSync(dist, { recursive: true });
// client.js and wasm.js, each a module of its own, whose one name web.js uses
const [client, wasmWay] = ['client', 'wasm'].map((name) => `const { ${name} } = (() => { const module = { exports: {} }; ((exports, module) => {\n${read(join(HERE, `${name}.js`))}\n})(module.exports, module); return module.exports; })();\n`);
writeFileSync(join(dist, 'web.js'), `// written by pack-web.mjs from client.js, wasm.js and web.js\n${client}${wasmWay}${read(join(HERE, 'web.js'))}`);
// server.mjs without its exports: a worker of a classic script
const server = read(join(WASM_CRATE, 'server.mjs')).replace(/^export /gm, '');
writeFileSync(join(dist, 'worker.js'), `// written by pack-web.mjs from ../../compiler-wasm/server.mjs and worker.js\n${server}\n${read(join(HERE, 'worker.js'))}`);
copyFileSync(wasm, join(dist, 'wtsc_wasm.wasm'));
console.log(`dist/web.js, dist/worker.js, dist/wtsc_wasm.wasm (${readFileSync(wasm).length} bytes, from ${wasm})`);

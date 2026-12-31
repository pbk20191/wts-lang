// Runs a module that the playground built: what it imports is made from its own list of imports. Strings are those of JavaScript,
// as wtsc --features=jsStringImports writes them: the builtins of `wasm:js-string` where the engine has them (and below where it has
// not), a text of the source an imported constant of module ''. Each other function it imports writes what it is given: `print`
// a line of its own, any other `module.name(args)`.
//   run(bytes, write) -> { exports, result }: calls `main` where it is exported, and says what came back.

/** What `wasm:js-string` gives, for an engine that does not give it itself. */
const strings = {
  cast: (s) => { if (typeof s !== 'string') throw new WebAssembly.RuntimeError('not a string'); return s; },
  test: (s) => (typeof s === 'string' ? 1 : 0),
  fromCharCodeArray: (array, start, end) => { let s = ''; for (let i = start; i < end; i++) s += String.fromCharCode(array[i]); return s; },
  intoCharCodeArray: (s, array, start) => { for (let i = 0; i < s.length; i++) array[start + i] = s.charCodeAt(i); return s.length; },
  fromCharCode: (c) => String.fromCharCode(c),
  fromCodePoint: (c) => String.fromCodePoint(c),
  charCodeAt: (s, i) => s.charCodeAt(i),
  codePointAt: (s, i) => s.codePointAt(i),
  length: (s) => s.length,
  concat: (a, b) => a + b,
  substring: (s, a, b) => s.substring(a, b),
  equals: (a, b) => (a === b ? 1 : 0),
  compare: (a, b) => (a < b ? -1 : a > b ? 1 : 0),
};

export function run(bytes, write) {
  const module = new WebAssembly.Module(bytes, { builtins: ['js-string'], importedStringConstants: '' });
  const imports = {};
  for (const { module: from, name, kind } of WebAssembly.Module.imports(module)) {
    const into = (imports[from] ??= {});
    if (kind === 'function') into[name] = from === 'wasm:js-string' ? strings[name] : name === 'print' ? (text) => write(String(text)) : (...args) => { write(`${from}.${name}(${args.map((a) => JSON.stringify(a)).join(', ')})`); };
    else if (kind === 'global' && from === '') into[name] = name;
  }
  const { exports } = new WebAssembly.Instance(module, imports);
  const result = typeof exports.main === 'function' ? exports.main() : undefined;
  return { exports: Object.keys(exports), result };
}

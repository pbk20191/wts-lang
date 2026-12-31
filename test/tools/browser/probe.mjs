// What an engine has, asked of the engine: modules of a few bytes that it takes or not. For ../browser.mjs, and alone: node probe.mjs, bun probe.mjs
const m = (...b) => new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, ...b]);
/** (func (param externref i32 i32) (result externref)): "wasm:js-string" "substring" */
const SUB = 'AGFzbQEAAAABFgNgA29/fwFkb2ACb38Bf2ADb39/AW8COAIOd2FzbTpqcy1zdHJpbmcJc3Vic3RyaW5nAAAOd2FzbTpqcy1zdHJpbmcKY2hhckNvZGVBdAABAwIBAgcHAQNzdWIAAgoMAQoAIAAgASACEAAL';
export async function probe() {
  const has = (...b) => WebAssembly.validate(m(...b)), out = {
    'GC (struct)': has(1, 5, 1, 0x5f, 1, 0x7f, 0),
    'exnref': has(1, 5, 1, 0x60, 1, 0x69, 0),
    'several memories': has(5, 5, 2, 0, 1, 0, 1),
    'memory64': has(5, 3, 1, 4, 1),
    'shared memory': has(5, 4, 1, 3, 1, 1),
    'relaxed SIMD': has(1, 5, 1, 0x60, 0, 1, 0x7b, 3, 2, 1, 0, 10, 15, 1, 13, 0, ...Array(4).fill([0x41, 0, 0xfd, 0x0f]).flat().slice(0, 8), 0xfd, 0x80, 0x02, 0x0b),
    'JSPI': typeof WebAssembly.Suspending === 'function' && typeof WebAssembly.promising === 'function',
  };
  try {
    const { sub } = new WebAssembly.Instance(new WebAssembly.Module(Uint8Array.from(atob(SUB), (c) => c.charCodeAt(0)), { builtins: ['js-string'] }), {}).exports;
    out['JS string builtins'] = true;
    out['substring reads its numbers without a sign, as it should'] = sub('abcd', 1, -1) === 'bcd';
  } catch (e) { out['JS string builtins'] = `no (${e.message})`; }
  try { new WebAssembly.Instance(new WebAssembly.Module(Uint8Array.from(atob(SUB), (c) => c.charCodeAt(0)), { builtins: ['js-string'] })); out['an instance without an object of imports'] = true; } catch { out['an instance without an object of imports'] = 'refused'; }
  return out;
}
if (globalThis.process?.argv?.[1]?.endsWith('probe.mjs')) for (const [k, v] of Object.entries(await probe())) console.log(`  ${k}: ${v}`);

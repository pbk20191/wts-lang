// The language server of WebAssembly TypeScript in a Wasm module (src/lib.rs), as JavaScript holds it: in a web worker of VS Code
// for the Web or of a page, and in Node for the tests. Nothing here reads a disk: the one who holds the server gives it the files.
//
//   const server = await WtsServer.start(bytesOrModule);
//   server.file('/workspace/a.wts', text);            // every file a build may read, as it lies
//   for (const m of server.message(json)) send(m);    // a message of the editor, and what to send back
//   if (server.waiting) setTimeout(() => { for (const m of server.tick()) send(m); }, 300);
//
// Paths are those of the server: from the root, with `/`. The editor's URIs are made such paths by the one who holds it.

const encoder = new TextEncoder(), decoder = new TextDecoder();

export class WtsServer {
  /** @param {WebAssembly.Module | BufferSource} wasm */
  static async start(wasm) {
    const module = wasm instanceof WebAssembly.Module ? wasm : await WebAssembly.compile(wasm);
    return new WtsServer(await WebAssembly.instantiate(module, {}), module);
  }

  constructor(instance, module) {
    this.module = module;
    this.x = instance.exports;
  }

  /** Writes [bytes] to a place of the module's: [place, length]. */
  put(bytes) {
    const b = typeof bytes === 'string' ? encoder.encode(bytes) : bytes;
    const p = this.x.wtsc_alloc(b.length);
    new Uint8Array(this.x.memory.buffer, p, b.length).set(b);
    return [p, b.length];
  }

  /** What the last call answered. */
  out() {
    return decoder.decode(new Uint8Array(this.x.memory.buffer, this.x.wtsc_out_ptr(), this.x.wtsc_out_len()));
  }

  /** A file as it lies: text or bytes (the binary of `--wasm`). */
  file(path, body) {
    this.x.wtsc_file(...this.put(path), ...this.put(body));
  }

  /** A file that is gone. */
  gone(path) {
    this.x.wtsc_file_gone(...this.put(path));
  }

  /** A message of the editor, as an object or JSON: the messages to send. */
  message(message) {
    this.x.wtsc_lsp(...this.put(typeof message === 'string' ? message : JSON.stringify(message)));
    return JSON.parse(this.out());
  }

  /** Whether a run waits for the moment after the last key: tick() then. */
  get waiting() {
    return this.x.wtsc_lsp_waiting() !== 0;
  }

  tick() {
    this.x.wtsc_lsp_tick();
    return JSON.parse(this.out());
  }

  /** The paths a build looked for and was not given, since this was last asked. Once they are given: again(), then tick(). */
  missing() {
    this.x.wtsc_missing();
    return JSON.parse(this.out());
  }

  again() {
    this.x.wtsc_lsp_again();
  }

  /** The binary of a WAT, with no pass of wasm-opt: { ok, bytes } or { ok: false, text }. */
  wat(text) {
    const code = this.x.wtsc_wat(...this.put(text));
    if (code !== 0) return { ok: false, text: this.out() };
    return { ok: true, bytes: new Uint8Array(this.x.memory.buffer, this.x.wtsc_out_ptr(), this.x.wtsc_out_len()).slice() };
  }

  /** `wtsc <entries> [--import name=path ..]`: { ok, text }, the WAT or what is wrong. Flags: 1 --export-all, 2 -g, 4 --reporter. */
  compile(entries, imports = [], flags = 0) {
    for (const [name, path] of imports) this.x.wtsc_import(...this.put(name), ...this.put(path));
    for (const entry of entries) this.x.wtsc_entry(...this.put(entry));
    const code = this.x.wtsc_compile(flags);
    return { ok: code === 0, text: this.out() };
  }
}

/** A path of the server for a path of this machine: D:\a\b is /D/a/b. */
export const virtual = (path) => (path.startsWith('/') ? path : '/' + path.replaceAll('\\', '/').replace(':', ''));

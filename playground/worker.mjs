// The web worker of the playground: the server of compiler-wasm (server.mjs), held as VS Code for the Web holds it
// (../editors/vscode/worker.js, which answers { type: 'build' } too).
import { WtsServer } from '../compiler-wasm/server.mjs';

self.WtsServer = WtsServer;
await import('../editors/vscode/worker.js');
self.postMessage({ type: 'ready' });

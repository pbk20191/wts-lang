// dist/worker.js in a worker of Node (extension.js, where there is no `wtsc`): the few names of a web worker that it uses.
const { parentPort } = require('node:worker_threads');

globalThis.self = { postMessage: (data) => parentPort.postMessage(data) };
require('./dist/worker.js');
parentPort.on('message', (data) => self.onmessage({ data }));

// The extension in VS Code for the Web itself (@vscode/test-web: VS Code's build for the browser, in Chromium), its server of
// compiler-wasm in a web worker; the folder ../fixtures/vscode-web is the workspace. CI runs it (Linux):
//   node editors/vscode/pack-web.mjs
//   cp test/tools/vscode-web.js editors/vscode/dist/test.js      (tests are served from the folder of the extension)
//   vscode-test-web --browser=chromium --headless --quality=stable --extensionDevelopmentPath=editors/vscode \
//     --extensionTestsPath=editors/vscode/dist/test.js test/fixtures/vscode-web
// It runs in VS Code's host of extensions of the web: `vscode` is all it may ask for. vscode.mjs runs it in VS Code on a machine too, with the
// extension installed from its .vsix; env WTS_SERVER says there which server has to answer.
const vscode = require('vscode');

exports.run = async () => {
  const root = vscode.workspace.workspaceFolders[0].uri, uri = (name) => vscode.Uri.joinPath(root, name);
  const until = async (what, look, seconds = 90) => {
    for (let i = 0; i < seconds * 10; i++) { const found = await look(); if (found) return found; await new Promise((done) => setTimeout(done, 100)); }
    throw new Error(`${what}: not in ${seconds} s`);
  };
  const document = await vscode.workspace.openTextDocument(uri('a.wts'));
  if (document.languageId !== 'wts') throw new Error(`a.wts is ${document.languageId}`);
  const editor = await vscode.window.showTextDocument(document);
  const wrong = await until('what is wrong in b.wts (opened a.wts imports it)', () => vscode.languages.getDiagnostics(uri('b.wts')).find((d) => /1\.5 is no i32/.test(d.message)));
  console.log(`  ✔ b.wts: ${wrong.message} (line ${wrong.range.start.line + 1})`);
  if (vscode.languages.getDiagnostics(uri('a.wts')).length) throw new Error('a.wts has refusals: c.wts was not given to the server');
  const { server } = vscode.extensions.getExtension('wts-lang.wts').exports, wanted = globalThis.process?.env?.WTS_SERVER ?? 'wasm';
  if (server !== wanted) throw new Error(`the server is ${server}, not ${wanted}`);
  console.log(`  ✔ the server: ${server}`);
  const hovers = await until('hover', async () => { const all = await vscode.commands.executeCommand('vscode.executeHoverProvider', document.uri, new vscode.Position(2, 36)); return all?.length && all; });
  const said = hovers.flatMap((h) => h.contents.map((c) => c.value ?? c)).join('\n');
  if (!/function h\(x: i32\): f64/.test(said)) throw new Error(`hover: ${said}`);
  console.log('  ✔ hover: function h(x: i32): f64');
  const to = await vscode.commands.executeCommand('vscode.executeDefinitionProvider', document.uri, new vscode.Position(2, 36));
  if (!to?.some((l) => (l.uri ?? l.targetUri).path.endsWith('/b.wts'))) throw new Error(`definition: ${JSON.stringify(to)}`);
  console.log('  ✔ definition: b.wts');
  const line = document.lineAt(2).text, at = line.indexOf('h(1)');
  await editor.edit((e) => e.replace(new vscode.Range(2, at, 2, at + 4), 'h(true)'));
  const now = await until('what is wrong after a change, before it is saved', () => vscode.languages.getDiagnostics(document.uri)[0], 30);
  console.log(`  ✔ a.wts as typed: ${now.message.split('\n')[0]} (line ${now.range.start.line + 1})`);
};

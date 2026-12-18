import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { preview } from "./preview_server.mjs";
import { pathToFileURL } from "node:url";
import { nativeMessages } from "./native_lsp_test_client.mjs";

function checkNative(cli, directory, files) {
  const uri = name => pathToFileURL(join(directory, name)).href;
  const messages = [{ jsonrpc: "2.0", id: 1, method: "initialize", params: {} },
    { jsonrpc: "2.0", method: "initialized", params: {} }];
  for (const [name, text] of Object.entries(files)) {
    if (!name.endsWith(".prpl")) continue;
    messages.push({ jsonrpc: "2.0", method: "textDocument/didOpen",
      params: { textDocument: { uri: uri(name), languageId: "prpl", version: 1, text } } });
  }
  const main = files["main.prpl"];
  const cursor = main.indexOf("greet(");
  assert.ok(cursor >= 0);
  const lines = main.slice(0, cursor + 3).split("\n");
  messages.push({ jsonrpc: "2.0", id: 2, method: "textDocument/completion", params: {
    textDocument: { uri: uri("main.prpl") }, position: { line: lines.length - 1, character: lines.at(-1).length },
  } }, { jsonrpc: "2.0", id: 3, method: "shutdown", params: null }, { jsonrpc: "2.0", method: "exit" });
  const result = nativeMessages(cli, messages);
  const diagnostics = result.filter(r => r.method === "textDocument/publishDiagnostics" && r.params.uri === uri("main.prpl"));
  assert.ok(diagnostics.length);
  assert.deepEqual(diagnostics.at(-1).params.diagnostics.filter(d => d.severity === 1), []);
  assert.ok(result.find(r => r.id === 2)?.result.some(item => item.label === "greet" && item.kind === 3));
}

export async function checkStarterEditors(page, baseUrl, cli, directory) {
  const files = Object.fromEntries(readdirSync(directory, { withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => [entry.name, readFileSync(join(directory, entry.name), "utf8")]));
  checkNative(cli, directory, files);
  const project = { id: "starter", name: "Generated starter", default_file: "main.prpl", files };
  await page.route("**/ide/projects.json", route => route.fulfill({ json: [project] }));
  await page.goto(baseUrl + "/ide/#project=starter");
  await page.waitForFunction(() => window.monaco?.editor.getEditors()[0]?.getModel()?.uri.path.endsWith("/main.prpl"));
  await page.evaluate(() => {
    const editor = window.monaco.editor.getEditors()[0];
    const model = editor.getModel();
    const cursor = model.getValue().indexOf("greet(");
    editor.executeEdits("keyboard", [{ range: monaco.Range.fromPositions(model.getPositionAt(cursor + 3),
      model.getPositionAt(cursor + 5)), text: "" }]);
    editor.setPosition(model.getPositionAt(cursor + 3));
    editor.focus();
    editor.trigger("keyboard", "editor.action.triggerSuggest", {});
  });
  const row = page.locator(".suggest-widget.visible .monaco-list-row")
    .filter({ has: page.locator(".codicon-symbol-function") })
    .filter({ has: page.getByText("greet", {exact: true}) });
  await row.first().click();
  await page.waitForFunction(source => window.monaco.editor.getEditors()[0].getValue() === source, files["main.prpl"]);
}

if (import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [cli, project] = process.argv.slice(2);
  assert.ok(cli && project, "Pass the candidate CLI and its initialized project.");
  const { browser, server, baseUrl } = await preview();
  try {
    await checkStarterEditors(await browser.newPage(), baseUrl, resolve(cli), project);
    console.log("Generated starter completed in the native language server and browser IDE.");
  } finally {
    await browser.close();
    server.close();
  }
}

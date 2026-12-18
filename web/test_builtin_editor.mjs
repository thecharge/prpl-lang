import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { nativeMessages } from "./native_lsp_test_client.mjs";
import { preview } from "./preview_server.mjs";

const guide = readFileSync(new URL("../docs/guides/stdlib-reference.md", import.meta.url), "utf8");
const catalog = [...guide.matchAll(/^### `(\w+)`\n\n[^\n]+\n\nSignature `([^`]+)`/gm)];
assert.ok(catalog.length > 0);
assert.equal(catalog.length, guide.match(/^### /gm).length);
const text = catalog.map(([, name]) => name + "()").join("\n");
const textDocument = { uri: "file:///builtins.prpl" };
const messages = [
  { id: 1, method: "initialize", params: {} },
  { method: "initialized", params: {} },
  { method: "textDocument/didOpen", params: { textDocument: { ...textDocument, version: 1, languageId: "prpl", text } } },
  { id: 2, method: "textDocument/completion", params: { textDocument, position: { line: 0, character: 0 } } },
  ...catalog.map((_, line) => ({ id: line + 3, method: "textDocument/hover",
    params: { textDocument, position: { line, character: 1 } } })),
  { id: catalog.length + 3, method: "shutdown", params: null },
  { method: "exit", params: null },
].map(request => ({ jsonrpc: "2.0", ...request }));
const replies = nativeMessages(process.argv[2], messages);
const result = id => replies.find(reply => reply.id === id)?.result;
for (const [line, [, name, signature]] of catalog.entries()) {
  const matches = result(2).filter(item => item.label === name && item.kind === 3);
  assert.deepEqual(matches.map(item => item.detail), ["builtin " + signature], name);
  assert.ok(result(line + 3)?.contents.value.includes(signature), name);
}

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  await page.goto(baseUrl + "/ide/#project=csv_rows");
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("North: 42"), null, {timeout: 30000});
  for (const [, name, signature] of catalog) {
    await page.evaluate(name => {
      const editor = window.monaco.editor.getEditors()[0];
      editor.setValue(name);
      editor.setPosition({ lineNumber: 1, column: name.length + 1 });
      editor.focus();
      editor.trigger("keyboard", "editor.action.triggerSuggest", {});
    }, name);
    await page.locator(".suggest-widget.visible .monaco-list-row .label-name")
      .filter({ hasText: new RegExp("^" + name + "$") }).first().waitFor();
    await page.keyboard.press("Escape");
    await page.evaluate(() => {
      const editor = window.monaco.editor.getEditors()[0];
      editor.setPosition({lineNumber: 1, column: 2});
      return editor.getAction("editor.action.showHover").run();
    });
    await page.locator(".monaco-hover:visible").filter({ hasText: signature }).first().waitFor()
      .catch(async cause => { throw new Error(name + " hover: " + await page.locator(".monaco-hover:visible").allTextContents(), {cause}); });
    await page.keyboard.press("Escape");
  }
  console.log(catalog.length + " builtin signatures passed native LSP and browser completion and hover checks.");
} finally {
  await browser.close();
  server.close();
}

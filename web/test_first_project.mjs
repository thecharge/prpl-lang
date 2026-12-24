import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(10000);
  await page.goto(baseUrl + "/guides/language-comparison.html");
  await page.waitForURL("**/guides/typed-csv.html");
  await page.goto(baseUrl + "/README.html");
  const link = await page.getByRole("link", { name: "the greeting project" }).getAttribute("href");
  const { pathname, hash } = new URL(link);
  assert.equal(hash, "#project=greeting");
  await page.goto(baseUrl + pathname + hash);
  await page.waitForFunction(() => document.querySelector("#project")?.value === "greeting"
    && window.monaco?.editor.getEditors().some(editor => editor.getValue().includes("print(greet(")));
  async function check(command, hasText) {
    await page.locator('[data-cmd="' + command + '"]').first().click();
    await page.locator("#output").filter({ hasText }).waitFor();
  }
  await check("run", "Hello, PRPL!");
  await check("test", "1 passed, 0 failed, in both memory backends");
  await page.evaluate(() => {
    const editor = window.monaco.editor.getEditors().find(e => e.getValue().includes("print(greet("));
    editor.setValue(editor.getValue().replace("print(greet(`PRPL`))", "print(greet(`Ada`))"));
  });
  await check("run", "Hello, Ada!");
  await check("test", "1 passed, 0 failed, in both memory backends");
  const operators = await page.evaluate(() => {
    const code = "let xor = 5\nlet n = ~xor & 3 | (4 xor 5) << 1 >> 2 >>> 3\nprint(bits.xor(1, 2))";
    const lines = code.split("\n");
    return window.monaco.editor.tokenize(code, "prpl").flatMap((tokens, i) =>
      tokens.flatMap(({ type, offset }, j) =>
        type.startsWith("operator") ? [lines[i].slice(offset, tokens[j + 1]?.offset).trim()] : []));
  });
  assert.deepEqual(operators, ["=", "=", "~", "&", "|", "xor", "<<", ">>", ">>>"]);
  const renamed = await page.evaluate(async () => {
    const bridge = await import("./wasm-bridge.js");
    const lsp = new bridge.WasmLspClient("", 2, () => {});
    const uri = "file:///workspace/flags.prpl";
    const textDocument = { uri };
    const position = { line: 1, character: 7 };
    const lines = ["use `std/bits` as mask", "print(mask.xor(7, 3)) // mask"];
    lsp.didOpen(uri, lines.join("\n"));
    const edit = lsp.request("textDocument/rename", { textDocument, position, newName: "flags" });
    for (const { range: { start, end }, newText } of edit.changes[uri]) {
      const line = lines[start.line];
      lines[start.line] = line.slice(0, start.character) + newText + line.slice(end.character);
    }
    const source = lines.join("\n");
    lsp.didChange(uri, source);
    const definition = lsp.request("textDocument/definition", { textDocument, position });
    return { lines, definition, run: bridge.runPrplVm(source, { level: 2 }) };
  });
  assert.deepEqual(renamed.lines, ["use `std/bits` as flags", "print(flags.xor(7, 3)) // mask"]);
  assert.equal(renamed.definition.uri, "file:///workspace/flags.prpl");
  assert.deepEqual(renamed.definition.range.start, { line: 0, character: 18 });
  assert.equal(renamed.run.exit_code, 0, renamed.run.stderr);
  assert.equal(renamed.run.stdout, "4\n");
  console.log("Renamed an import and navigated back from its new receiver in Chromium.");
  console.log("Checked the CSV redirect, starter edits, tests and contextual operators in Chromium.");
} finally {
  await browser.close();
  server.close();
}

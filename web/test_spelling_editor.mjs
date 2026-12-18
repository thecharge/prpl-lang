import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/#project=csv_rows");
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("North: 42, online=true"));
  await page.click('[data-panel="problems"]');
  await page.evaluate(() => {
    const editor = window.monaco.editor.getEditors()[0];
    editor.focus();
    editor.trigger("keyboard", "editor.action.selectAll", {});
  });
  await page.keyboard.insertText("// 🌍 performace");
  const problem = page.locator("#problems li.warn").filter({hasText: "performace"});
  await problem.click({timeout: 10000})
    .catch(cause => { throw new Error("Missing W010 for the edited typo", {cause}); });
  const actual = await page.evaluate(() => {
    const editor = window.monaco.editor.getEditors()[0];
    const model = editor.getModel();
    const markers = window.monaco.editor.getModelMarkers({owner: "prpl", resource: model.uri});
    const marker = markers.find(m => m.code === "W010");
    return { selected: model.getValueInRange(editor.getSelection()), start: marker.startColumn, end: marker.endColumn };
  });
  assert.deepEqual(actual, {selected: "performace", start: 7, end: 17});
  await page.keyboard.press("Control+.");
  await page.getByText("PRPL Spell (W010): Replace 'performace' with 'performance'", {exact: true}).first().click();
  await page.waitForFunction(() => {
    const model = window.monaco.editor.getEditors()[0].getModel();
    return model.getValue() === "// 🌍 performance" && !document.querySelector("#problems li.warn") &&
      window.monaco.editor.getModelMarkers({owner: "prpl", resource: model.uri}).every(marker => marker.code !== "W010");
  });
  async function replaceEditor(text) {
    await page.evaluate(() => {
      const editor = window.monaco.editor.getEditors()[0];
      editor.focus();
      editor.trigger("keyboard", "editor.action.selectAll", {});
    });
    if (text) await page.keyboard.insertText(text);
    else await page.keyboard.press("Backspace");
  }
  async function newFile(name, text) {
    page.once("dialog", dialog => dialog.accept(name));
    await page.click("#new-file");
    await replaceEditor(text);
  }
  const mainMarker = () => window.monaco.editor.getModelMarkers({owner: "prpl"}).some(marker =>
    marker.resource.path.endsWith("/main.prpl") && marker.code === "W010" && marker.message.includes("performace"));
  await replaceEditor("// 🌍 performace");
  await page.waitForFunction(mainMarker);
  await newFile("pkg.toml", '[spell]\ndictionary_file = "words.txt"\n');
  await newFile("words.txt", "performace");
  await page.waitForFunction(() => window.monaco.editor.getModelMarkers({owner: "prpl"}).every(marker => marker.code !== "W010"));
  await replaceEditor("");
  await page.waitForFunction(mainMarker);
  console.log("The open document updated when its dictionary changed and when the word was removed.");
  console.log("The editor selected the underlined typo and cleared the warning after the quick fix.");
} finally {
  await browser.close();
  server.close();
}

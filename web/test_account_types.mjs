import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { preview } from "./preview_server.mjs";

const source = await readFile(new URL("../examples/account_types/main.prpl", import.meta.url), "utf8");
const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(30000);
  const url = process.env.PRPL_ACCOUNT_PREVIEW_URL || baseUrl;
  await page.goto(url + "/ide/#project=account_types");
  const latest = () => document.querySelector("#output").textContent.split("$ prpl").pop();
  async function expectRun(text) {
    try {
      await page.waitForFunction(text => document.querySelector("#output").textContent.split("$ prpl").pop().includes(text), text);
    } catch (cause) {
      throw new Error(`Expected Account output "${text}". Received: ${await page.locator("#output").innerText()}`, {cause});
    }
  }
  async function replaceSource(code) {
    await page.locator(".monaco-editor .monaco-scrollable-element.editor-scrollable").first().click({position:{x:45,y:36}});
    await page.keyboard.press("Control+a");
    await page.keyboard.insertText(code);
  }
  async function edit(code) {
    await replaceSource(code);
    await page.click('[data-cmd="run"]');
  }
  await expectRun("hello@example.org verified=false");
  assert.match(await page.evaluate(latest), /Sofia verified=true/);
  await expectRun("Sam #10");
  await expectRun("Rejected [0].window: finish must follow start");
  const test = () => page.locator('[data-cmd="test"]').first().click();
  // Observe both user-visible diagnostic surfaces after typing, before any command.
  const valid = source + "\nlet reserved: SeatCount = 100";
  const line = valid.split("\n").length;
  for (const value of ["101", '"wrong"']) {
    await replaceSource(source + "\nlet reserved: SeatCount = " + value);
    await page.waitForFunction(line => {
      const row = [...document.querySelectorAll("#problems li.err")].find(
        item => item.querySelector("b")?.textContent === "E005" &&
          item.querySelector("span")?.textContent.startsWith(`line ${line}:`),
      );
      const model = window.monaco.editor.getEditors()[0].getModel();
      return row && window.monaco.editor.getModelMarkers({ owner: "prpl", resource: model.uri })
        .some(marker => marker.code === "E005" && marker.startLineNumber === line);
    }, line);
    await replaceSource(valid);
    await page.waitForFunction(() => {
      const model = window.monaco.editor.getEditors()[0].getModel();
      return !document.querySelector("#problems li.err") &&
        window.monaco.editor.getModelMarkers({ owner: "prpl", resource: model.uri })
          .every(marker => marker.severity !== window.monaco.MarkerSeverity.Error);
    });
  }
  const mailLine = source.split("\n").findIndex(line => line.startsWith("let mail:")) + 1;
  for (const [email, message] of [
    ["a@b.c", "email must have 6 to 254 characters"],
    ["broken.example", "use an address such as name@example.org"],
    ["a".repeat(250) + "@b.co", "email must have 6 to 254 characters"],
  ]) {
    await replaceSource(source.replace('"hello@example.org"', JSON.stringify(email)));
    await page.waitForFunction(({ mailLine, message }) => {
      const model = window.monaco.editor.getEditors()[0].getModel();
      return window.monaco.editor.getModelMarkers({ owner: "prpl", resource: model.uri })
        .some(m => m.code === "E005" && m.startLineNumber === mailLine && m.message.includes(message)) &&
        [...document.querySelectorAll("#problems li.err")].some(row => row.textContent.includes(message));
    }, { mailLine, message });
  }
  await replaceSource(source);
  await page.waitForFunction(() => !document.querySelector("#problems li.err"));
  // Ask the real Monaco provider for members while the latest edit is pending.
  await page.evaluate(() => {
    const editor = window.monaco.editor.getEditors()[0];
    const text = "type Address = { city: text }\nfn place(a: Address): text { return a. }";
    editor.getModel().setValue(text);
    editor.setPosition({ lineNumber: 2, column: text.split("\n")[1].indexOf("a.") + 3 });
    editor.focus();
    editor.trigger("keyboard", "editor.action.triggerSuggest", {});
  });
  await page.locator('.suggest-widget.visible .monaco-list-row').filter({ hasText: "city" }).first().waitFor();
  await page.keyboard.press("Escape");
  await replaceSource(source);
  await test();
  await expectRun("7 passed, 0 failed");
  await edit(source.replace("type SeatCount = int(1, 100)", "type SeatCount = int(1, 101)"));
  await expectRun("Imported jose:");
  await test();
  await expectRun("FAIL seat limits include both endpoints and reject outside values");
  const combined = source.replace("type Account = {\n    ...UserAccount,", "type Account = UserAccount & {");
  await edit(combined.replaceAll("Sofia", "Plovdiv"));
  await expectRun("Plovdiv verified=true");
  await edit(source.replace("id | phone>", "id | typo>"));
  await expectRun("unknown Omit field typo");
  await edit(source.replace("id: 9, name: null", 'id: 9, name: "hidden"'));
  await expectRun("E005");
  await edit(source.replace("if entry is Address { return entry.city }", "return entry.city"));
  await expectRun("requires narrowing");
  await edit(source.replaceAll("Sofia", "Varna"));
  await expectRun("Varna verified=true");
  await test();
  await expectRun("7 passed, 0 failed");
  // Two edits in the same event loop must publish diagnostics for both documents.
  page.once("dialog", dialog => dialog.accept("limits.prpl"));
  await page.click("#new-file");
  const files = ["main.prpl", "limits.prpl"];
  await page.evaluate(names => {
    for (const name of names) {
      const model = window.monaco.editor.getModels().find(m => m.uri.path.endsWith("/" + name));
      model.setValue('type Seats = int(1, 100)\nlet count: Seats = "wrong"');
    }
  }, files);
  await page.waitForFunction(names => names.every(name => {
    const model = window.monaco.editor.getModels().find(m => m.uri.path.endsWith("/" + name));
    return window.monaco.editor.getModelMarkers({ owner: "prpl", resource: model.uri })
      .some(marker => marker.code === "E005" && marker.startLineNumber === 2);
  }), files);
  console.log("Account preview ran in WASM, rejected invalid composition and narrowing edits, and recovered.");
} finally {
  await browser.close();
  server.close();
}

import assert from "node:assert/strict";
import { alias, corrected, expectedBindings, fields, prefix, renamed, repaired, source } from "./csv_edit_cases.mjs";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  const url = process.env.PRPL_CSV_CONTAINER_URL || baseUrl;
  await page.goto(url + "/ide/#project=csv_rows");
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("North: 42, online=true"));
  if (process.env.PRPL_CSV_CONTAINER_URL) assert.equal(await page.inputValue("#engine"), "native");

  async function edit(text, cursor) {
    await page.evaluate(({ text, cursor }) => {
      const editor = window.monaco.editor.getEditors()[0];
      const model = editor.getModel();
      model.setValue(text);
      const position = model.getPositionAt(cursor);
      editor.setPosition(position);
      editor.revealPositionInCenter(position, window.monaco.editor.ScrollType.Immediate);
      editor.focus();
    }, { text, cursor });
  }
  async function fieldMenu(schema, expected, receiver = "row") {
    const probe = schema + "\nprint(" + receiver + ")";
    await edit(probe, probe.lastIndexOf(")"));
    await page.keyboard.type(".");
    if (receiver !== "row") await page.keyboard.type(prefix);
    await page.locator(".suggest-widget.visible .monaco-list-row .label-name")
      .filter({ hasText: new RegExp("^" + expected + "$") }).first()
      .waitFor({timeout: 10000}).catch(async cause => {
        const shown = await page.locator(".suggest-widget.visible .label-name").allTextContents();
        throw new Error(`Missing field completion for ${expected} on ${receiver}. Visible: ${shown}`, {cause});
      });
    await page.keyboard.press("Escape");
  }
  for (const [field, type] of fields) {
    await fieldMenu(source, field);
    const use = source.indexOf("= " + field + "\n") + 2;
    await edit(source, use + 1);
    await page.evaluate(() => window.monaco.editor.getEditors()[0].getAction("editor.action.showHover").run());
    await page.locator(".monaco-hover:visible").filter({ hasText: field + ": " + type }).first()
      .waitFor({timeout: 10000}).catch(async cause => {
        const detail = await page.evaluate(() => {
          const edit = window.monaco.editor.getEditors()[0];
          return {position: edit.getPosition(), word: edit.getModel().getWordAtPosition(edit.getPosition()),
            hovers: [...document.querySelectorAll(".monaco-hover")].map(node => node.textContent)};
        });
        throw new Error("Missing " + field + " hover " + JSON.stringify(detail), {cause});
      });
    await page.keyboard.press("Escape");
  }

  await fieldMenu(renamed, "city");
  const stale = renamed + "\nprint(row.station)";
  await edit(stale, stale.length);
  await page.click('[data-panel="problems"]');
  const errors = page.locator("#problems li.err");
  await errors.filter({ hasText: /no field '?station/ }).first().waitFor();
  await edit(stale.replaceAll("station", "city"), 0);
  await page.waitForFunction(() => !document.querySelector("#problems li.err"), null, {timeout: 10000})
    .catch(cause => { throw new Error("Corrected field still has a diagnostic", {cause}); });

  for (const [text, receiver] of [[repaired, "city"], [corrected, "label"], [source, "station"]]) {
    await fieldMenu(text, "upper", receiver);
  }
  await fieldMenu(source, "station");
  const binding = source.indexOf("station, count");
  await edit(source, binding + "station".length);
  await page.click('[data-panel="ast"]');
  async function expectBinding(text, name) {
    const expected = expectedBindings(text, name);
    await page.waitForFunction(expected => {
      try {
        const tree = JSON.parse(document.querySelector("#ast").textContent);
        return tree.bindings.length === expected.length && expected.every(({ name, span }, index) => {
          const entry = tree.bindings[index];
          return entry.name === name && entry.span.start === span.start && entry.span.end === span.end;
        });
      } catch { return false; }
    }, expected, {timeout: 10000}).catch(async error => {
      const current = await page.evaluate(() => window.monaco.editor.getEditors()[0].getValue().split("\n").find(line => line.startsWith("let {")));
      throw new Error(`Expected AST binding ${name}. Source: ${current}. AST: ${await page.locator("#ast").textContent()}`, {cause: error});
    });
  }
  await expectBinding(source, "station");
  await page.evaluate(() => window.monaco.editor.getEditors()[0].focus());
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"], { origin: new URL(url).origin });
  await page.evaluate(() => navigator.clipboard.writeText(": label"));
  await page.keyboard.press("Control+v");
  await expectBinding(alias, "label");
  await page.keyboard.press("Control+z");
  await expectBinding(source, "station");
  for (const [text, local] of [[renamed, "station"], [repaired, "city"], [corrected, "label"],
    ["// Café 😀\n" + corrected, "label"], [source, "station"]]) {
    await edit(text, 0);
    await expectBinding(text, local);
  }
  assert.ok(!(await page.locator("#ast").textContent()).includes('"label"'));
  await page.goto(url + "/docs.html");
  const starter = page.locator('[data-lesson="starter"]');
  await starter.locator("[data-run]").click();
  await starter.locator("output").filter({ hasText: "Hello, PRPL!" }).waitFor();
  await starter.locator("textarea").fill('print(greet(`Ada`))');
  await starter.locator("[data-run]").click();
  await starter.locator("output").filter({ hasText: "Hello, Ada!" }).waitFor();
  const links = await page.locator("main a[href*='stdlib-reference.html#']").evaluateAll(nodes => nodes.map(a => a.hash.slice(1)));
  await page.goto(url + "/guides/stdlib-reference.html");
  const entries = await page.locator("main h3[id]").evaluateAll(nodes => nodes.map(h => h.id));
  assert.ok(entries.includes("print"));
  const modules = await page.locator("main h4[id]").evaluateAll(nodes => nodes.map(h => h.id));
  assert.ok(modules.includes("std-csv") && modules.includes("std-math"));
  assert.equal(new Set(links).size, links.length);
  assert.deepEqual(links, [...entries, ...modules]);
  await page.goto(url + "/docs.html");
  await page.locator('main a[href="ide/#project=starter"]').click();
  await page.waitForFunction(
    () =>
      document.querySelector("#output")?.textContent.includes("Hello, PRPL!") &&
      document.querySelector("#files .file.on")?.textContent.includes("main.prpl") &&
      window.monaco?.editor?.getEditors()?.[0]?.getValue().includes("greet"),
  );
  const greetingActive = page.locator("#files .file.on").filter({ hasText: "greeting.prpl" });
  for (let attempt = 0; attempt < 4; attempt++) {
    await page.evaluate(() => {
      const editor = window.monaco.editor.getEditors()[0];
      editor.setPosition(editor.getModel().getPositionAt(editor.getValue().indexOf("greet") + 2));
      editor.focus();
    });
    await page.keyboard.press("F12");
    try {
      await greetingActive.waitFor({ timeout: 2500 });
      break;
    } catch (err) {
      if (attempt === 3) {
        const snap = await page.evaluate(() => ({
          url: location.href,
          active: [...document.querySelectorAll("#files .file.on")].map(e => e.textContent),
          allFiles: [...document.querySelectorAll("#files .file")].map(e => e.textContent),
          modelUri: window.monaco?.editor?.getEditors()?.[0]?.getModel()?.uri?.toString(),
          pos: window.monaco?.editor?.getEditors()?.[0]?.getPosition(),
          focused: document.activeElement?.tagName + "." + document.activeElement?.className,
        }));
        throw new Error(`F12 did not open greeting.prpl: ${JSON.stringify(snap)}`, { cause: err });
      }
    }
  }
  await page.locator("#files .file").filter({ hasText: "main.prpl" }).click();
  await page.evaluate(() => {
    const models = window.monaco.editor.getModels();
    const library = models.find(m => m.uri.path.endsWith("/greeting.prpl"));
    library.setValue("type Person = { name: text }\ntype Team = { lead: Person }");
  });
  const snippet = 'let team: Team = { lead: { name: `Ada` } }\nprint(team.lead)';
  await edit(snippet, snippet.lastIndexOf(")"));
  await page.keyboard.type(".");
  await page.locator(".suggest-widget.visible .label-name").filter({ hasText: /^name$/ }).first().waitFor({ timeout: 10000 });
  await page.keyboard.press("Escape");
  await edit(snippet.replace("lead)", "lead.name)"), 0);
  await page.click('[data-panel="ast"]');
  await page.waitForFunction(() => document.querySelector("#ast").textContent.includes('"Person"'));
  await edit(snippet, snippet.indexOf("Team") + 1);
  await page.keyboard.press("F12");
  await page.waitForFunction(() => {
    const editor = window.monaco.editor.getEditors()[0];
    return editor.getModel().uri.path.endsWith("/greeting.prpl") &&
      editor.getPosition().lineNumber === 2 && editor.getPosition().column === 6;
  }, null, { timeout: 5000 });
  assert.equal(await page.locator(".file.on").textContent(), "greeting.prpl");
  await page.goto(url + "/docs.html");
  const refToggle = page.locator("details.ref-collapse > summary");
  if (await refToggle.count()) {
    await refToggle.first().click();
  }
  await page.locator('main a[href="ide/#project=payments_workspace"]').click();
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("net=124737"));
  const app = await page.evaluate(() => window.monaco.editor.getEditors()[0].getValue());
  const call = app.indexOf("to_minor_units");
  assert.ok(call > 0);
  await edit(app.replace("to_minor_units", ""), call);
  await page.keyboard.press("Control+Space");
  await page.locator(".suggest-widget.visible .label-name").filter({ hasText: /^to_minor_units$/ }).first().waitFor({ timeout: 10000 });
  await page.keyboard.press("Escape");
  await edit(app, call);
  console.log("The editor completed typed CSV fields, showed inferred types, cleared diagnostics, and refreshed AST spans after undo.");
} finally {
  await browser.close();
  server.close();
}

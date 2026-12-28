import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const STOP_LOOP = readFileSync(new URL("../assets/prpl/web/stop_loop.prpl", import.meta.url), "utf8");

const {browser, server, baseUrl} = await preview();
const page = await browser.newPage({viewport:{width:1440,height:900}});
page.setDefaultTimeout(7500);
const errors = [];
page.on("pageerror", e => errors.push(e.message));
const run = () => page.click('#toolbar button[data-cmd="run"]');
const panel = name => page.locator('#bottom button[data-panel="' + name + '"]');
const finish = () => page.locator("body:not(.busy)").waitFor();
const output = text => page.waitForFunction(t => document.querySelector("#output").textContent.includes(t), text);

async function panes() {
  for (const [pane, key] of [["side", "ArrowRight"], ["docs","ArrowLeft"], ["bottom","ArrowUp"]]) {
    const handle = page.locator('[role="separator"][aria-controls="' + pane + '"]');
    const size = async () => (await page.locator("#" + pane).boundingBox())[pane === "bottom" ? "height" : "width"];
    const start = await size();
    await handle.press(key);
    assert.equal(await size(), start + 16, pane);
    const box = await handle.boundingBox();
    const x = box.x + box.width/2;
    const y = box.y + box.height/2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + (pane === "side" ? 22 : -22), y - 22, {steps: 3});
    await page.mouse.up();
    assert.equal(await size(), start + 38, pane);
    for (const [edge, attr] of [["Home","min"],["End","max"]]) {
      await handle.press(edge);
      assert.equal(await size(), Number(await handle.getAttribute("aria-value" + attr)));
    }
    await handle.dblclick();
    assert.equal(await size(), start);
  }
  await page.click("#toggle-docs");
  assert.ok(!await page.isVisible('[role=separator][aria-controls=docs]'));
  await page.click("#toggle-docs");
  assert.ok(await page.isVisible("#docs"));
}

async function panels() {
  for (const [project, name, engine, expected] of [
    ["jq_streaming", "otel", "vm", "jq_streaming_hits=3"],
    ["wasm_jit","wat","jit","fib_fast(40) =  102334155"],
  ]) {
    await page.selectOption("#project", project);
    await page.selectOption("#engine", engine);
    await panel(name).click();
    await run();
    await output(expected);
    await finish();
    assert.ok(await page.isVisible("#panel-" + name));
    const text = await page.textContent("#" + name + "-view");
    assert.match(text, name === "otel" ? /scan_ndjson_batch|bounded_14mb_pipeline/ : /export "main"/);
  }
  await panel("output").click();
}

async function stop() {
  await page.selectOption("#project", "examples");
  await page.selectOption("#engine", "vm");
  const edit = text => page.evaluate(s => window.__PRPL_IDE__.state.editor.setValue(s), text);
  await edit(STOP_LOOP);
  await run();
  await page.locator("body.busy #stop-btn").click();
  await output("Execution stopped by user.");
  await finish();
  assert.ok(!await page.isVisible("#stop-btn"));
  await edit("print(12345678)\n");
  await run();
  await output("12345678");
  await finish();
}

async function workerRecovery() {
  await page.selectOption("#project", "examples");
  await page.evaluate(async () => {
    const bridge = await import("./wasm-bridge.js");
    bridge.stopPrplWorker();
    window.__PRPL_IDE__.state.editor.setValue("print(903172)\n");
  });
  await page.route("**/prpl_wasm_web_bg.wasm", route => route.abort(), {times: 1});
  await run();
  await output("Command failed.");
  await finish();
  await run();
  await output("903172");
  await finish();
}

async function draftsAndSharing() {
  const source = "print(`Καλημέρα`)\n";
  const restored = await page.evaluate(async text => {
    const {state, loadProject, runCommand} = window.__PRPL_IDE__;
    state.editor.setValue("print(  96  )");
    const format = runCommand("fmt");
    state.editor.setValue(text);
    await format;
    const edited = state.editor.getValue();
    const run = runCommand("run");
    loadProject("shop");
    await run;
    const stale = document.querySelector("#output").textContent.includes("Καλημέρα");
    loadProject("examples");
    return {edited, stale, restored: state.editor.getValue()};
  }, source);
  assert.deepEqual(restored, {edited: source, stale: false, restored: source});
  await page.evaluate(() => {
    document.querySelector("#level").value = "3";
    Object.defineProperty(navigator, "clipboard", {value: undefined, configurable: true});
  });
  await page.click("#share-btn");
  await output("Updated address bar hash");
  assert.equal(new URLSearchParams(new URL(page.url()).hash.slice(1)).get("level"), "3");
  await page.reload({waitUntil:"networkidle"});
  await output("Καλημέρα");
  assert.equal(await page.inputValue("#level"), "3");
  assert.equal(await page.evaluate(() => window.__PRPL_IDE__.state.editor.getValue()), source);
}

async function mobile(width) {
  await page.setViewportSize({width,height:800});
  await page.click("#toggle-side");
  assert.equal(await page.getAttribute("#toggle-side", "aria-expanded"), "true");
  await page.keyboard.press("Escape");
  assert.equal(await page.isVisible("#side"), false);
  await page.click("#toggle-side");
  const name = "measure_" + width + ".prpl";
  page.once("dialog", dialog => dialog.accept(name));
  await page.click("#new-file");
  assert.equal(await page.isVisible("#side"), false);
  const model = () => page.evaluate(() => window.monaco.editor.getEditors()[0].getValue());
  const source = "print(" + width + ")\n";
  await page.keyboard.press("Control+a");
  await page.keyboard.insertText(source);
  assert.equal(await model(), source);
  await run();
  await output(name);
  await finish();
  assert.match(await page.textContent("#output"), /exit 0/);
  assert.match(await page.textContent("#output"), new RegExp("\\b" + width + "\\b"));
  await page.click("#toggle-side");
  await page.locator("#files .file").filter({hasText:"01_adults.prpl"}).click();
  await page.click("#toggle-side");
  await page.locator("#files .file").filter({hasText:name}).click();
  assert.equal(await model(), source);
}

try {
  await page.goto(baseUrl + "/ide/", {waitUntil:"networkidle"});
  await page.waitForFunction(() => window.__PRPL_IDE__?.state?.editor?.getModel());
  await panes();
  await panels();
  await workerRecovery();
  await draftsAndSharing();
  await stop();
  await mobile(320);
  await mobile(390);
  assert.deepEqual(errors, []);
  console.log("IDE pane pointer and keyboard sizing, OTel and WAT retention, cancellation, recovery and mobile editing passed");
} finally {
  await browser.close();
  server.close();
}

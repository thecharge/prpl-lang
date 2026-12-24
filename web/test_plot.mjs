import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const fixture = file => readFileSync(new URL("../tests/language/" + file, import.meta.url), "utf8");
const { prefix, errors } = JSON.parse(fixture("plot.json"));
const invalid = Object.entries(errors).flatMap(([code, exprs]) => exprs.map(expr => ({
  source: prefix + "print(" + expr + ")\n", code,
})));
async function verifyViewer(browser, content) {
  const page = await browser.newPage({ viewport: {width: 1080,height: 800} });
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.setContent(content);
  assert.deepEqual(errors, []);
  const rows = await page.locator("tbody tr").evaluateAll(items =>
    items.map(tr => [...tr.cells].map(c => c.textContent)));
  assert.equal(rows.length, 7);
  assert.deepEqual(await page.locator("th").allTextContents(), ["Series","Time (s)","Height (m)"]);
  assert.deepEqual(rows[2], ["Sensor","3","Missing"]);
  const samples = await page.locator("circle[data-x]").evaluateAll(points =>
    points.map(p => [p.parentNode.getAttribute("aria-label"), Number(p.dataset.x), Number(p.dataset.y)]));
  const table = rows.filter(r => r[2] !== "Missing").map(r =>
    [r[0], Number(r[1]), Number(r[2])]);
  assert.deepEqual(samples,table);
  assert.equal(samples.length,6);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  const modal = page.locator("dialog[open]");
  assert.equal(await modal.count(),1);
  assert.equal(await page.evaluate(() => document.activeElement.id),"close");
  const before = await modal.locator("svg").boundingBox();
  await page.setViewportSize({width:390,height:844});
  const after = await modal.locator("svg").boundingBox();
  assert.ok(after.width < before.width && after.width <= 390 && after.height > 100);
  assert.equal(await modal.locator("svg").getAttribute("viewBox"),"0 0 700 300");
  assert.deepEqual(await modal.locator("circle[data-x]").evaluateAll(points =>
    points.map(p => [p.parentNode.getAttribute("aria-label"), Number(p.dataset.x), Number(p.dataset.y)])),samples);
  await page.keyboard.press("Escape");
  await page.waitForSelector("#home svg");
  assert.equal(await modal.count(),0);
  assert.equal(await page.evaluate(() => document.activeElement.id),"open");
  assert.equal(await page.locator("svg").count(),1);
  await page.close();
}

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const results = await page.evaluate(async programs => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return programs.map(code => bridge.runPrplVm(code, {level: 2}));
  }, [...invalid.map(t => t.source), fixture("plot_view.prpl"), fixture("modules/plot.prpl"), fixture("plot.prpl")]);
  for (const [i, {code,source}] of invalid.entries()) {
    const result = results[i];
    assert.notEqual(result.exit_code, 0, source);
    assert.equal(result.stdout, "", source);
    assert.match(result.stderr, new RegExp(code + ".*line 4"), source + result.stderr);
  }
  assert.equal(results.at(-2).stdout, "800 400 2 true\n30.0 3.0\n50.0\ntrue true true true\n2 2 true\n137 80 78 71\n");
  const result = results.at(-1);
  assert.equal(result.exit_code, 0, result.stderr);
  const lines = result.stdout.split("\n");
  const checks = await page.evaluate(async ([svg, layout]) => {
    const image = new Image();
    image.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = 200;
    canvas.height = 100;
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0);
    const red = [];
    for (let x = 0; x < 200; x++) {
      const [r, g] = context.getImageData(x, 50, 1, 1).data;
      if (r > g) red.push(x);
    }
    const root = new DOMParser().parseFromString(layout, "image/svg+xml").documentElement;
    document.body.replaceChildren(document.importNode(root, true));
    await document.fonts.ready;
    const drawing = document.querySelector("svg");
    const box = drawing.getBoundingClientRect();
    const labels = Array.from(drawing.querySelectorAll("text"), n => n.getBoundingClientRect());
    const inside = labels.every(r => r.left >= box.left && r.right <= box.right &&
      r.top >= box.top && r.bottom <= box.bottom);
    const separated = labels.every((r, i) => labels.slice(i + 1).every(q =>
      r.right <= q.left || r.left >= q.right || r.top >= q.bottom || r.bottom <= q.top));
    return { red, inside, separated, count: labels.length };
  }, [lines[2], lines[9]]);
  assert.deepEqual(checks.red, Array.from({length: 100}, (_, i) => 50 + i));
  assert.equal(checks.count, 9);
  assert.ok(checks.inside && checks.separated, JSON.stringify(checks));
  await verifyViewer(browser, results.at(-3).stdout);
  for (const file of process.argv.slice(2)) await verifyViewer(browser, readFileSync(file, "utf8"));
  process.stdout.write(result.stdout);
} finally {
  await browser.close();
  server.close();
}

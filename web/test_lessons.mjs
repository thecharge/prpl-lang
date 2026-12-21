import assert from "node:assert/strict";
import {mkdirSync, mkdtempSync} from "node:fs";
import {fileURLToPath} from "node:url";
import {preview} from "./preview_server.mjs";

const root = fileURLToPath(new URL("../target/delivery/", import.meta.url));
mkdirSync(root, {recursive: true});
const evidence = mkdtempSync(root + "lesson-layout-");
const {browser, server, baseUrl} = await preview();

async function focused(locator) {
  assert.ok(await locator.evaluate(node => node.matches(":focus-visible") &&
    getComputedStyle(node).outlineStyle !== "none"), "Expected visible keyboard focus");
}

async function run(page, section, state, text) {
  await page.keyboard.press("Tab");
  await focused(section.getByRole("button", {name: "Run"}));
  await page.keyboard.press("Enter");
  await section.locator("output").filter({hasText: text}).waitFor();
  assert.equal(await section.locator("output").textContent(), text);
  assert.equal(await section.getAttribute("data-state"), state);
}

async function replaceInput(page, value) {
  await page.keyboard.press("Control+a");
  await page.keyboard.insertText(value);
}

async function exercise(page, width) {
  await page.goto(baseUrl + "/README.html#starter-heading");
  const starter = page.locator('[data-lesson="starter"]');
  const csv = page.locator('[data-lesson="csv"]');
  await page.keyboard.press("Tab");
  await focused(starter.locator("textarea"));
  await replaceInput(page, 'print(greet(`Ada`))');
  await run(page, starter, "success", "Hello, Ada!");
  await page.keyboard.press("Tab");
  await focused(starter.getByRole("button", {name: "Reset"}));
  await page.keyboard.press("Tab");
  await focused(starter.locator("output"));
  await page.keyboard.press("Tab");
  await focused(csv.locator("textarea"));
  const original = await csv.locator("textarea").inputValue();
  const invalid = original.replace(",42,", ",bad,");
  assert.notEqual(invalid, original);
  await csv.screenshot({path: evidence + "/" + width + "-ready.png"});
  await replaceInput(page, original.replace("North", '"North, ""A"""'));
  await run(page, csv, "success", 'North, "A": 42, online=true');
  await page.keyboard.press("Shift+Tab");
  await replaceInput(page, invalid);
  await run(page, csv, "error", "[0].count: expected int");
  await csv.screenshot({path: evidence + "/" + width + "-error.png"});
  await page.keyboard.press("Shift+Tab");
  await focused(csv.locator("textarea"));
  await replaceInput(page, original);
  await run(page, csv, "success", "North: 42, online=true");
  await csv.screenshot({path: evidence + "/" + width + "-recovered.png"});
  await page.keyboard.press("Shift+Tab");
  await replaceInput(page, invalid);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await focused(csv.getByRole("button", {name: "Reset"}));
  await page.keyboard.press("Enter");
  await focused(csv.locator("textarea"));
  assert.equal(await csv.locator("textarea").inputValue(), original);
  assert.equal(await csv.locator("output").textContent(), "");
  await run(page, csv, "success", "North: 42, online=true");
  assert.equal(await starter.locator("output").textContent(), "Hello, Ada!");
  assert.ok(await csv.evaluate(node => node.scrollWidth <= node.clientWidth));
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
}

try {
  for (const width of [320, 390, 1440]) {
    const page = await browser.newPage({viewport: {width, height: 900}, reducedMotion: "reduce"});
    await page.addInitScript(() => {
      window.policyErrors = [];
      document.addEventListener("securitypolicyviolation", event => window.policyErrors.push(event.violatedDirective));
    });
    await exercise(page, width);
    assert.deepEqual(await page.evaluate(() => window.policyErrors), []);
    await page.goto(baseUrl + "/guides/typed-csv.html#csv-heading");
    const csv = page.locator('[data-lesson="csv"]');
    await page.keyboard.press("Tab");
    await focused(csv.locator("textarea"));
    await run(page, csv, "success", "North: 42, online=true");
    assert.deepEqual(await page.evaluate(() => window.policyErrors), []);
    await page.close();
  }
  console.log("Both lessons passed keyboard, validation, recovery, layout, and CSP checks.", evidence);
} finally {
  await browser.close();
  server.close();
}

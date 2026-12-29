import assert from "node:assert/strict";
import fs from "node:fs";
import {SITE_DIR} from "./preview_server.mjs";

export async function verifyExplore(browser, baseUrl) {
  const page = await browser.newPage({reducedMotion: "reduce"});
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.setDefaultTimeout(6000);
  try {
    await page.goto(baseUrl + "/examples/README.html");
    const files = fs.readdirSync(SITE_DIR + "/examples", {recursive:true}).filter(s => s.endsWith(".prpl"));
    const sources = await page.locator(".library li a").evaluateAll(links => links.map(a => a.getAttribute("href")));
    assert.deepEqual(sources.sort(), files.sort());
    const search = page.locator(".library input");
    await page.locator('.library a[href="01_hello.prpl"]').click();
    const viewer = page.getByRole("dialog");
    await viewer.locator("code:has-text('fn greet')").waitFor();
    assert.equal(await viewer.locator("code").textContent(), fs.readFileSync(SITE_DIR + "/examples/01_hello.prpl", "utf8"));
    assert.match(await viewer.locator(".open-ide").getAttribute("href"), /#code=/);
    await page.keyboard.press("Escape");
    assert.equal(await viewer.count(), 0);
    await search.fill("hopf_loom main");
    assert.equal(await page.locator(".library li:visible a").textContent(), "hopf_loom/main.prpl");
    await page.locator(".library select").selectOption("Tests");
    assert.equal(await page.locator(".library output").textContent(), "No files found");
    await search.clear();
    assert.ok(await page.locator(".library li:visible").count() > 0);
    const tabs = page.locator(".ex-select button");
    assert.equal(await tabs.count(), 5);
    for (const tab of await tabs.all()) {
      await tab.click();
      const slug = (await tab.getAttribute("aria-controls")).slice(5);
      assert.equal(await page.locator(".ex-slide:visible .btn-primary").getAttribute("href"), "../" + slug + ".html");
    }
    await page.goto(baseUrl + "/language/index.html");
    const numbers = "01 02 02a 03 04 04a 05 05a 06 07 07a 08 09 10 11 12 13 14 15 16".split(" ");
    assert.deepEqual(await page.locator(".chapter-grid small").allTextContents(), numbers);
    await page.locator('.chapter-grid a[href="02a-permission-flags.html"]').click();
    assert.deepEqual(await page.locator(".chapter-steps a").allTextContents(), numbers);
    assert.equal(await page.locator(".chapter-steps [aria-current]").textContent(), "02a");
    await page.locator('.chapter-steps a[href="03-strings-and-text.html"]').click();
    assert.equal(await page.locator(".chapter-steps [aria-current]").textContent(), "03");
    const block = page.locator(".code-block").first();
    await block.getByText("Wrap", {exact:true}).click();
    assert.equal(await block.locator("pre").evaluate(el => getComputedStyle(el).whiteSpace), "pre-wrap");
    await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
    await block.getByText("Copy", {exact:true}).click();
    await block.getByText("Copied", {exact:true}).waitFor();
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), await block.locator("code").textContent());

    await page.goto(baseUrl + "/benchmarks.html");
    const chart = page.locator(".lens");
    const series = JSON.parse(await chart.getAttribute("data-results"));
    for (const clients of [1,100]) {
      await chart.locator("select").last().selectOption(String(clients));
      for (const [metric, factor] of [["p95_time",1000],["recall",100],["rps",1]]) {
        await chart.locator("select").first().selectOption(metric);
        for (const [engine, values] of Object.entries(series)) {
          const expected = values.filter(v => v.parallel === clients).sort((a,b) => a.ef-b.ef)
            .map(v => (v[metric] * factor).toFixed(metric === "rps" ? 0 : 2));
          assert.deepEqual(await chart.locator("tr." + engine + " td").allTextContents(), expected);
        }
      }
    }
    const suites = JSON.parse(await page.locator("#gauntlet-story-data").textContent());
    assert.equal(suites.length, 17);
    const selected = page.getByRole("tab", {selected:true});
    for (const suite of suites) {
      assert.equal(await selected.getAttribute("data-suite"), suite.id);
      assert.equal(await page.locator("#story-title").textContent(), suite.title);
      const widths = await page.locator("#story-bars .story-bar-fill").evaluateAll(els => els.map(el => parseFloat(el.style.width)));
      const expected = [...new Set(suite.bars.map(b => b.unit))].flatMap(unit => {
        const values = suite.bars.filter(b => b.unit === unit).map(b => b.value);
        return values.length === 1 ? [] : values.map(value => Number((value * 100 / Math.max(...values)).toFixed(1)));
      });
      assert.deepEqual(widths, expected, suite.id);
      await selected.press("ArrowRight");
    }
    await selected.press("End");
    await page.reload();
    assert.equal(await selected.getAttribute("data-suite"), suites.at(-1).id);
    await page.locator('.lab-links a[href="#vector-comparison"]').click();
    assert.ok(await page.locator("#vector-comparison").isVisible());
    assert.deepEqual(errors, []);
    console.log("Gallery, source library, chapters, copy, wrap, vector plots and 15 workload scales passed");
  } finally { await page.close(); }
}

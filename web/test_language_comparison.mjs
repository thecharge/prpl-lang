import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { preview } from "./preview_server.mjs";

const data = JSON.parse(await readFile("lang-bench-360/results.json", "utf8"));
const tools = Object.keys(data.toolchains);
const version = data.toolchains.prpl.compiler.split(" ")[1];
const { browser, server, baseUrl } = await preview();
try {
  for (const width of [320, 390, 768, 1024, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(baseUrl + "/benchmarks/lang-bench-360/VISUALIZATIONS/report.html");
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    const plots = page.locator(".plot");
    assert.equal(await plots.count(), 8);
    for (const plot of await plots.all()) {
      const headers = await plot.locator("thead th").allTextContents();
      assert.match(headers[2], /^Baseline \((ms|MiB)\)$/);
      assert.equal(headers[3], headers[2].replace("Baseline", "Optimized"));
      assert.equal(await plot.locator("tbody tr").count(), tools.length);
      assert.ok(await plot.evaluate(el => el.scrollWidth <= el.clientWidth + 1), await plot.innerText());
    }
    await page.locator('a[href="#builds"]').click();
    const groups = page.locator("#builds details");
    assert.equal(await groups.count(), Object.keys(data.workloads).length);
    for (const group of await groups.all()) {
      const summary = group.locator("summary");
      if (await group.getAttribute("open") === null) {
        await summary.focus();
        await page.keyboard.press("Enter");
      }
      assert.ok(await group.locator("table").isVisible());
      assert.equal(await group.locator("tbody tr").count(), 2 * tools.length);
      assert.equal(await group.locator("td[style]").count(), 10 * tools.length);
      const region = group.locator(".build-scroll");
      await region.focus();
      await region.evaluate(el => { el.scrollLeft = el.scrollWidth; });
      const edge = await region.evaluate(el => el.querySelector("th:last-child").getBoundingClientRect().right -
        el.getBoundingClientRect().right);
      assert.ok(edge < 2);
    }
    const source = page.locator("#method a").first();
    assert.equal(await source.getAttribute("href"),
      "https://github.com/thecharge/prpl-lang/tree/v" + version + "/lang-bench-360");
    await page.close();
  }
  console.log("Verified comparison headers, build tables, keyboard access and source at 320, 390, 768, 1024 and 1440.");
} finally {
  await browser.close();
  server.close();
}

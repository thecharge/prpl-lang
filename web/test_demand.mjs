import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";
import { readFile } from "node:fs/promises";

const data = JSON.parse(await readFile("benchmarks/taxi_demand/runs.json", "utf8"));
const { browser, server, baseUrl } = await preview();
try {
  for (const width of [320, 390, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(baseUrl + "/examples/README.html#measurements");
    await page.locator("main a[href$='benchmarks.html#taxi-demand']").click();
    await page.waitForURL("**/benchmarks.html#taxi-demand");
    const panel = page.locator("#taxi-demand");
    const rows = panel.locator("details");
    assert.equal(await rows.count(), 9);
    assert.equal(await panel.getByText("Weekly wins").count(), 2);
    for (const [i, sample] of data.runs.entries()) {
      const row = rows.nth(i);
      const summary = row.locator("summary");
      await summary.focus();
      await page.keyboard.press("Enter");
      assert.equal(await row.evaluate(node => node.open), true);
      const details = await row.innerText();
      assert.ok(details.includes(sample.local));
      const peak = sample.peak_kib.toLocaleString("en-US");
      assert.ok(details.includes(`${sample.seconds.toFixed(2)} s and peaked at ${peak} KiB RSS`));
      const bars = await row.locator("i").evaluateAll(nodes =>
        nodes.map(n => n.getBoundingClientRect().width/n.parentElement.getBoundingClientRect().width*100));
      assert.ok(Math.abs(sample.weekly-bars[0]) < 0.02);
      assert.ok(Math.abs(sample.ridge-bars[1]) < 0.02);
      assert.ok(await row.evaluate(node => node.scrollWidth <= node.clientWidth+1));
      await page.keyboard.press("Space");
      assert.equal(await row.evaluate(node => node.open), false);
    }
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await panel.locator("a[href$='#measurements']").click();
    await page.waitForURL("**/examples/README.html#measurements");
    await page.close();
  }
  console.log("Verified navigation, 18 bars, 9 miss traces and keyboard at 320, 390 and 1440.");
} finally {
  await browser.close();
  server.close();
}

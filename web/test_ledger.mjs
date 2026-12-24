import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
try {
  for (const width of [320, 390, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(baseUrl + "/examples/README.html#generated-payments");
    await page.locator("main a[href$='benchmarks.html#ledger-scale']").click();
    await page.waitForURL("**/benchmarks.html#ledger-scale");
    const panel = page.locator("#ledger-scale");
    assert.equal(await panel.locator("circle").count(), 60);
    assert.deepEqual(await panel.locator(".ledger-fast b").allTextContents(), ["106.1 ms", "105.6 ms", "108.1 ms"]);
    const trigger = panel.locator("summary");
    await trigger.focus();
    await page.keyboard.press("Enter");
    assert.equal(await panel.locator("details").evaluate(el => el.open), true);
    assert.deepEqual(await panel.locator("td:last-child").allTextContents(), ["−16.61", "16.61", "0.00"]);
    const metrics = await panel.evaluate(el => Array.from(el.querySelectorAll(".table-scroll, td, th[scope]"),
      n => [n.scrollWidth, n.clientWidth]));
    assert.ok(metrics.every(([a,b]) => a <= b + 1), JSON.stringify(metrics));
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await trigger.focus();
    await page.keyboard.press("Space");
    assert.equal(await panel.locator("details").evaluate(el => el.open), false);
    await panel.locator("a[href$='#generated-payments']").click();
    await page.waitForURL("**/examples/README.html#generated-payments");
    await page.close();
  }
  console.log("Generated payment navigation, 60 points, keyboard and account comparison passed at 320, 390 and 1440.");
} finally {
  await browser.close();
  server.close();
}

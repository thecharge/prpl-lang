import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";
import { readFile } from "node:fs/promises";

const data = JSON.parse(await readFile("benchmarks/agent_workspace/runs.json", "utf8"));
const { browser, server, baseUrl } = await preview();
try {
  for (const width of [320, 390, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(baseUrl + "/examples/README.html#agent-workspace");
    await page.locator("main a[href$='benchmarks.html#agent-terminal']").click();
    await page.waitForURL("**/benchmarks.html#agent-terminal");
    const panel = page.locator("#agent-terminal");
    const rows = panel.locator("details");
    assert.equal(await rows.count(), 4);
    for (const [i, sample] of data.runs.entries()) {
      const row = rows.nth(i);
      await row.locator("summary").focus();
      await page.keyboard.press("Enter");
      assert.ok(await row.evaluate(node => node.open));
      assert.ok((await row.innerText()).includes(sample.p99_ms.toFixed(2) + " ms p99"));
      const ms = await row.locator("i").evaluate(n =>
        n.getBoundingClientRect().width / n.parentElement.getBoundingClientRect().width * 25);
      assert.ok(Math.abs(ms - sample.p99_ms) < 0.02);
      assert.ok(await row.evaluate(node => node.scrollWidth <= node.clientWidth + 1));
      await page.keyboard.press("Space");
      assert.ok(await row.evaluate(node => !node.open));
    }
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await panel.locator("a[href$='#agent-workspace']").click();
    await page.waitForURL("**/examples/README.html#agent-workspace");
    await page.close();
  }
  console.log("Verified terminal timings, keyboard and return navigation at 320, 390 and 1440.");
} finally {
  await browser.close();
  server.close();
}

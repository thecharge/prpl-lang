import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";
import { readFile } from "node:fs/promises";

const data = JSON.parse(await readFile("benchmarks/scalar_math/qualified.json", "utf8"));
const { browser, server, baseUrl } = await preview();
try {
  for (const width of [320, 390, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    await page.goto(baseUrl + "/guides/stdlib-reference.html#choosing-a-precision");
    await page.locator("main a[href$='benchmarks.html#scalar-math']").click();
    await page.waitForURL("**/benchmarks.html#scalar-math");
    const panel = page.locator("#scalar-math");
    const summary = panel.locator("summary");
    await summary.focus();
    await page.keyboard.press("Enter");
    assert.ok(await panel.locator("table").isVisible());
    const rows = await panel.locator("tbody tr").evaluateAll(elements => elements.map(row =>
      Array.from(row.cells, cell => [cell.textContent, cell.scrollWidth - cell.clientWidth])));
    assert.equal(rows.length, 38);
    for (const [[op], [single, a], [double, b]] of rows) {
      for (const cells of Object.values(data.cells)) {
        assert.equal(parseInt(single), cells["math." + op + "_f32"]);
        assert.equal(parseInt(double), cells["math." + op]);
      }
      assert.ok(a <= 1 && b <= 1, op);
    }
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    const gpu = data.webgpu;
    assert.equal(gpu.methods.length, 8);
    assert.equal(gpu.precision, "binary32");
    assert.equal(gpu.adapter[1], "swiftshader");
    assert.equal(gpu.fallback, true);
    assert.ok(gpu.methods.every(row => row.count === 8193 && row.frozen === 10));
    assert.match(await panel.innerText(), /8,193 cases each on Google SwiftShader/);
    await panel.locator("a[href$='#check-binary32-math']").click();
    await page.waitForURL("**/guides/gpu-and-embedded.html#check-binary32-math");
    assert.ok(await page.locator("#check-binary32-math").isVisible());
    await page.goBack();
    await page.waitForURL("**/benchmarks.html#scalar-math");
    await panel.locator("a[href$='#choosing-a-precision']").click();
    await page.waitForURL("**/guides/stdlib-reference.html#choosing-a-precision");
    await page.close();
  }
  console.log("Verified scalar method counts, comparison links and table at 320, 390 and 1440.");
} finally {
  await browser.close();
  server.close();
}

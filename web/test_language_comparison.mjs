import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { preview } from "./preview_server.mjs";

const data = JSON.parse(await readFile("lang-bench-360/results.json", "utf8"));
const tools = Object.keys(data.toolchains);
const version = data.toolchains.prpl.compiler.split(" ")[1];
const { browser, server, baseUrl } = await preview();
async function checkGraph(width) {
  const page = await browser.newPage({ viewport: { width, height: 900 } });
  await page.goto(baseUrl + "/");
  const nav = page.getByRole("navigation", { name: "Language tools" });
  assert.equal(await nav.getByText("360° language benchmarks").getAttribute("href"),
    "benchmarks.html#language-comparison");
  await nav.getByText("Explore the hypergraph").click();
  const graph = page.locator("#hypergraph");
  await graph.locator("li").first().waitFor();
  assert.match(await graph.locator("output").innerText(), /43 nodes · 19 of 19 hyperedges/);
  assert.equal(await graph.locator("li").count(), 19);
  await graph.locator("select").selectOption("idx:branch");
  const branches = graph.locator("li");
  assert.equal(await branches.count(), 3);
  for (const row of await branches.all()) {
    assert.equal(await row.locator("code").first().innerText(), "idx:branch");
    assert.match(await row.innerText(), /risk_score/);
    assert.ok(await row.evaluate(node => node.scrollWidth <= node.clientWidth + 1));
  }
  await graph.locator("textarea").fill("fn broken(");
  assert.equal(await branches.count(), 0);
  await graph.getByText("Build index", { exact: true }).click();
  assert.equal(await graph.getAttribute("data-state"), "error");
  await graph.locator("textarea").fill("print(1)");
  await graph.getByText("Build index", { exact: true }).click();
  assert.equal(await graph.getAttribute("data-state"), "ready");
  assert.doesNotMatch(await graph.innerText(), /decl_raw:file_ast:risk.prpl::risk_score/);
  await graph.locator("[data-reset]").click();
  assert.equal(await branches.count(), 19);
  await page.close();
}

try {
  for (const width of [320, 390, 768, 1024, 1440]) {
    await checkGraph(width);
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

import {inspectTables} from "./test_vector_tables.mjs";
import {replay} from "./test_vector_replay.mjs";
import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(12000);
  await page.route("**/reference.json", async route => {
    await page.locator("#graph-map circle").first().waitFor({state:"attached"});
    await route.continue();
  });
  await page.goto(baseUrl + "/benchmarks.html#vector-search");
  const section = page.locator("#vector-search");
  await replay(page, section);
  const trace = section.locator("#lock-trace");
  await trace.locator("summary").click();
  assert.equal(await trace.locator("tbody tr").count(), 7);
  const receipt = await page.request.get(baseUrl + "/benchmarks/lock-wall.txt");
  assert.equal(receipt.status(), 200);
  const locks = (await receipt.text()).split("condition_sleep_and_reacquire_ns\n")[1].split("batch recv")[0];
  for (const line of locks.trim().split("\n")) {
    const [name, calls, ...times] = line.split(" ");
    const row = trace.getByRole("row").filter({hasText: name});
    assert.equal(await row.locator("td").first().innerText(), Number(calls).toLocaleString("en-US"));
    const titles = await row.locator("td[title]").evaluateAll(items => items.map(item => item.title));
    assert.deepEqual(titles, times.map(t => Number(t).toLocaleString("en-US") + " ns"));
  }
  await trace.locator("summary").click();
  const concurrency = section.locator("#index-overlap");
  await concurrency.locator("summary").click();
  await inspectTables(page, section);
  const current = section.locator("#alpha8-comparison");
  assert.deepEqual(await current.locator("caption").allTextContents(),
    ["Import time", "Peak resident memory", "Tail latency", "Throughput", "Recall at ten"]);
  const alphaTables = current.locator("table");
  assert.equal(await current.locator("meter").count(), 30);
  for (const engine of ["PRPL", "Qdrant"]) {
    const data = await page.request.get(baseUrl + "/benchmarks/alpha8-" + engine.toLowerCase() + ".json");
    assert.equal(data.status(), 200);
    const rows = await data.json();
    assert.equal(rows.length, 4);
    const check = async (index, label, expected) => {
      const meter = alphaTables.nth(index).getByLabel(label, {exact:true});
      assert.equal(await meter.evaluate(el => el.value), expected);
      assert.equal(await meter.locator("..").locator(".perf-bar-val").innerText(),
        expected.toLocaleString("en-US", {minimumFractionDigits:3, maximumFractionDigits:3}));
    };
    await check(0, engine + " · upload", rows[0].upload);
    await check(0, engine + " · upload and index", rows[0].uploadAndIndex);
    await check(1, engine, rows[0].peakKiB / 1024);
    for (const row of rows) {
      const label = engine + " · " + (row.parallel === 1 ? "1 client" : "100 clients") + " · ef " + row.ef;
      await check(2, label, row.p99_time * 1000);
      await check(3, label, row.rps);
      await check(4, label, row.recall * 100);
    }
  }
  const lab = section.locator("table:not(#alpha8-comparison table)").filter({has: page.locator("meter")});
  assert.equal(await lab.count(), 9);
  const measurements = await lab.locator("meter").evaluateAll(items =>
    items.map(item => [item.getAttribute("aria-label"),item.value,item.max]));
  assert.equal(measurements.length, 40);
  const stages = await (await page.request.get(baseUrl + "/benchmarks/stages.txt")).text();
  const pipeline = lab.filter({hasText: "100K · inclusive worker time"});
  for (const [, stage, ns] of stages.matchAll(/^((?:ingest|index|search)\.[a-z_]+) \d+ (\d+) /gm)) {
    assert.equal(await pipeline.getByLabel(stage,{exact:true}).evaluate(node=>node.value), Number(ns)/1e6);
  }
  await page.evaluate(() => {
    document.querySelectorAll("details:has(#router-lab)").forEach(el => { el.open = true; });
  });
  const router = page.locator("#router-lab");
  const receiptRows = await (await page.request.get(baseUrl + "/benchmarks/routers.json")).json();
  assert.equal(receiptRows.results.length, 5);
  for (const [i, row] of receiptRows.results.entries()) {
    const result = router.locator("tbody tr").nth(i);
    assert.equal(await result.locator("meter").evaluate(node=>node.value), row.rps);
    assert.equal(await result.locator("td").nth(3).innerText(), row.p99_ms.toFixed(3));
  }
  await inspectTables(page, router, 1);
  assert.ok(measurements.every(([name,value,max]) => name && value > 0 && value <= max));
  for (const name of ["native", "vm", "prefix"]) {
    const data = await page.request.get(baseUrl + "/benchmarks/" + name + ".txt");
    assert.equal(data.status(), 200);
    const raw = await data.text();
    if (name === "prefix") {
      const spans = [...raw.matchAll(/concurrent_index_spans (\d+) elapsed_ns (\d+)/g)];
      assert.equal(spans.length, 4);
      for (const [, width, ns] of spans) {
        const bar = concurrency.getByLabel(width + " active", {exact:true});
        assert.equal(await bar.evaluate(node => node.value), Number(ns) / 1e9);
      }
      const overlap = Number(raw.match(/index_handler_overlap_ns (\d+)/)[1]) / 1e9;
      assert.ok((await section.textContent()).includes("overlapped indexing for " + overlap.toFixed(6)));
      const elapsed = Number(raw.match(/index.plan_neighbors \d+ (\d+)/)[1]);
      assert.equal(measurements.find(([stage]) => stage === "index.plan_neighbors")[1], elapsed/1e6);
    } else {
      const values = Array.from(raw.matchAll(/peak: (\d+)/g), m => Number(m[1]));
      assert.equal(values.length, 10);
      const label = name === "vm" ? "Tier-0 VM" : "Native C11";
      assert.equal(measurements.find(([engine]) => engine === label)[1], Math.max(...values)/1024);
    }
  }
  const archive = await page.request.get(new URL(await section.locator("a[href$='.zip']").getAttribute("href"),page.url()).href);
  assert.equal(archive.status(),200);
  assert.equal((await archive.body()).subarray(0,2).toString(),"PK");
  await section.locator(".btn-primary").click();
  async function checkRows(rows) {
    try {
      await page.waitForFunction(rows => {
        const output = document.querySelector("#output").textContent.split("$ prpl").pop();
        return ["Dot","Cosine","Manhattan","Euclid"].every(metric => output.includes(metric + " rows=[" + rows));
      },rows);
    } catch (cause) {
      throw new Error(await page.locator("#output").innerText(),{cause});
    }
  }
  await checkRows("4, 3, 1]");
  await page.evaluate(() => {
    const model = window.monaco.editor.getModels().find(model => model.getValue().includes("let query = [1.0,"));
    model.setValue(model.getValue().replace("let query = [1.0,", "let query = [-1.0,"));
  });
  await page.click('[data-cmd="run"]');
  await checkRows("0,");
  // Switching during indexing must cancel queued work from the previous project.
  await page.evaluate(() => {
    const {loadProject} = window.__PRPL_IDE__;
    loadProject("vector_db");
    loadProject("shop");
  });
  await page.waitForFunction(() => {
    const {state} = window.__PRPL_IDE__;
    const files = Object.keys(state.files).filter(name => name.endsWith(".prpl"));
    return state.currentProject.id === "shop" && files.length > 0 &&
      state.models.size === files.length && files.every(name =>
        state.models.get("file:///workspace/" + name)?.getValue() === state.files[name]);
  });
  console.log("The benchmark link, archive and editable WASM graph search passed.");
} finally {
  await browser.close();
  server.close();
}

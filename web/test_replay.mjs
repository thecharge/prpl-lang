import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const pages = [["language/04a-repair-readings.html", 3], ["guides/distributed-stages.html", 5],
  ["guides/memory-and-cluster.html", 8], ["guides/http-services.html", 7],
  ["guides/observability-otel.html", 3], ["guides/distributed-stages.html", 2, "stage-replay"]];
const { browser, server, baseUrl } = await preview();

async function steps(page, root, key) {
  const panel = root.locator("article:visible");
  assert.equal(await panel.count(), 1);
  assert.equal(await panel.getAttribute("data-case"), key);
  const rows = await panel.locator("tbody tr").evaluateAll(items =>
    items.map(row => [...row.cells].map(cell => cell.textContent)));
  const next = root.locator("[data-next]");
  const back = root.locator("[data-back]");
  assert.ok(await back.isDisabled());
  for (const [i, row] of rows.entries()) {
    if (i) await next.press("Enter");
    const line = await panel.locator("code [aria-current]").getAttribute("data-line");
    assert.equal(line, row[0]);
    const visible = await panel.evaluate(block => {
      const current = block.querySelector("code [aria-current]").getBoundingClientRect();
      const window = block.querySelector("pre").getBoundingClientRect();
      return current.bottom > window.top && current.top < window.bottom;
    });
    assert.ok(visible, "Selected line is outside the source window in " + key + " at " + line);
    assert.equal(await panel.locator("tbody [aria-current] th").textContent(), row[1]);
    const status = await root.locator("output").textContent();
    assert.ok(status.includes(row[1]) && status.includes(row[2]), status);
  }
  assert.ok(await next.isDisabled());
  await back.press("Space");
  assert.ok((await root.locator("output").textContent()).startsWith("Step " + (rows.length-1) + " "));
  return rows;
}

async function test(page, staticPage, path, count, id = "replay") {
  const url = baseUrl + "/" + path + "#" + id;
  await Promise.all([page.goto(url), staticPage.goto(url)]);
  const root = page.locator("#" + id);
  const tables = staticPage.locator("#" + id + " table:visible");
  assert.equal(await tables.count(), count);
  const select = root.locator("select");
  await root.locator(".lesson-actions:visible, [data-missing]:visible").first().waitFor({ timeout: 5000 });
  assert.equal(await root.locator("[data-missing]").isVisible(), false);
  assert.equal(await select.locator("option").count(), count);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth+1), path);
  for (let i = 0; i < count; ++i) {
    if (i) await select.press("ArrowDown");
    const key = await select.inputValue();
    const rows = await steps(page, root, key);
    const plain = await tables.nth(i).locator("tbody tr").evaluateAll(items =>
      items.map(row => [...row.cells].map(cell => cell.textContent)));
    assert.deepEqual(rows, plain);
    checkRows(path, count, key, rows);
  }
}

function checkRows(path, count, key, rows) {
    if (count === 2) {
      const hits = key === "two" ? 2 : 1;
      assert.ok(rows[1][2].includes("Sent " + (26+hits) + " bytes"));
      assert.ok(rows[2][2].endsWith("parent " + rows[1][2].split(" ").at(-1)));
      assert.equal(rows[6][2], "stage_checkpoint_total=" + (10+hits));
      assert.ok(rows[7][2].endsWith("run_job(" + (10+hits) + ") returns " + (10+2*hits) + "."));
    } else if (path.includes("observability")) {
      const spans = rows.slice(1, 5).map(row => row[2].match(/span (\w+) · parent (\w+)/).slice(1));
      assert.deepEqual(spans.map(row => row[1]), [spans[2][0], spans[2][0], spans[3][0], "0".repeat(16)]);
      assert.equal(rows.at(-1)[2], "otel_traced_sum=" + (1275 + Number(key) * (Number(key) + 1) / 2));
    } else if (path.includes("http-services")) {
      const status = { encoded: 200, default: 200, valid: 201 }[key] || 400;
      assert.equal(rows.at(-1)[1], "HTTP " + status);
      const body = JSON.parse(rows.at(-1)[2]);
      if (key === "valid") assert.deepEqual(body, { id: 4, note: "unset" });
      if (status === 400) assert.ok(body.error && !rows.some(row => row[1] === "Logged"));
      if (status === 200) assert.equal(body.limit, key === "encoded" ? 2 : 10);
    } else {
      checkLocal(count, key, rows);
    }
}

function checkLocal(count, key, rows) {
    if (key.match(/^(tree|slab|fixed_slab|heap)[23]$/)) {
      const short = key.endsWith("2");
      assert.deepEqual(JSON.parse(rows[4][2]), short ? [20, 30] : [10, 20, 30]);
      assert.ok(rows[5][2].includes(short ? "releases 20." : "releases 10."));
      assert.ok(rows[6][2].includes("still returns 10."));
      assert.equal(rows[8][2], "0");
      assert.ok(rows[9][2].endsWith("0 live"));
    } else if (count === 3) {
      const expected = [10, 20, 300, 40, 50];
      assert.deepEqual(JSON.parse(rows[3][2]), expected);
      expected[Number(key)] = 30;
      assert.deepEqual(JSON.parse(rows[2][2]), expected);
    } else if (key === "fault") {
      assert.equal(rows.at(-1)[1], "Stopped");
      assert.ok(rows.at(-1)[2].includes("F001"));
    } else {
      assert.deepEqual(JSON.parse(rows.at(-1)[2]), [30883, 15362, 65362, 49841, 34320, 18799]);
      const peak = Math.max(...rows.slice(0, -1).map(r => Number(r[2].match(/(\d+) active/)[1])));
      assert.equal(peak, key === "0" ? 3 : key === "1" ? 1 : 2);
    }
}

async function corruption(page) {
  const address = baseUrl + "/" + pages[1][0];
  await page.route(address, async route => {
    const response = await route.fetch();
    const body = (await response.text()).replace('data-step="12"', 'data-step="7"');
    await route.fulfill({ response, body });
  });
  await page.goto(address);
  await page.locator("[data-missing]:visible").waitFor({ timeout: 5000 });
  assert.equal(await page.locator("#replay article:visible").count(), 0);
  assert.equal(await page.locator("#stage-replay article:visible").count(), 1);
  await page.unroute(address);
  await page.reload();
  await page.locator("#replay select:visible").waitFor({ timeout: 5000 });
}

try {
  for (const width of [320, 390, 1440]) {
    const page = await browser.newPage({ viewport: { width, height: 900 },
      reducedMotion: width === 1440 ? "no-preference" : "reduce" });
    const staticPage = await browser.newPage({ javaScriptEnabled: false, viewport: { width, height: 900 } });
    for (const entry of pages) await test(page, staticPage, ...entry);
    await staticPage.close();
    await page.close();
  }
  await corruption(await browser.newPage());
  console.log("Checked all recordings, keyboard steps, static tables, corruption and recovery.");
} finally {
  await browser.close();
  server.close();
}

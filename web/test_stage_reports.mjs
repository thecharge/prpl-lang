import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
const path = baseUrl + "/benchmarks.html";
const scanFile = "benchmark_report.json";
const grepFile = "grep_report.json";

function report(name) {
  const raw = readFileSync(new URL("../site/benchmarks/" + name, import.meta.url), "utf8");
  return JSON.parse(raw.replace(/(\d{19})\b/g, '"$1"'));
}

async function checkRows(page, prefix, expected) {
  const rows = page.locator("#" + prefix + "otel-waterfall .wf-row");
  const detail = page.locator("#" + prefix + "otel-detail pre");
  assert.equal(await rows.count(), expected.length);
  const start = BigInt(expected[0].start_time_unix_nano);
  const length = Number(BigInt(expected.at(-2).end_time_unix_nano) - start);
  for (const [i, span] of expected.entries()) {
    const row = rows.nth(i);
    await row.press("Enter");
    assert.deepEqual(JSON.parse(await detail.textContent()), span);
    const [left, width] = await row.locator(".wf-bar").evaluate(el =>
      [parseFloat(el.style.left), parseFloat(el.style.width)]);
    const begin = BigInt(span.start_time_unix_nano);
    const end = BigInt(span.end_time_unix_nano);
    assert.ok(Math.abs(left - Number(begin-start)/length*100) < 0.0001);
    assert.ok(Math.abs(width - Number(end-begin)/length*100) < 0.0001);
    if (!prefix) {
      const pair = expected.slice(i-i%2, i-i%2+2);
      const chart = page.locator("#chart-topology svg");
      assert.equal(await chart.locator("animate").count(), 0);
      const text = await chart.getAttribute("aria-label");
      assert.ok(text.includes("Chunk " + span.chunk_index + " · " + span.attributes.bytes_in + " bytes"));
      for (const part of pair) assert.ok(text.includes(part.duration_ns + " ns"));
    }
  }
}

async function checkMissing(page) {
  const scan = baseUrl + "/benchmarks/" + scanFile;
  const grep = baseUrl + "/benchmarks/" + grepFile;
  await page.route(scan, async route => {
    const response = await route.fetch();
    const body = (await response.text()).replace("stage.scan.exec", "stage.scan.fake");
    await route.fulfill({ response, body });
  });
  await page.route(grep, route => route.fulfill({ status: 404, body: "" }));
  await page.goto(path, { waitUntil: "networkidle" });
  await page.locator("#dossier-streams summary").first().click();
  for (const id of ["#otel-meta-header", "#grep-otel-meta"]) {
    await page.locator(id).filter({ hasText: /unavailable/ }).waitFor({ timeout: 10000 });
    assert.match(await page.locator(id).textContent(), /unavailable/);
  }
  assert.equal(await page.locator("#chart-topology svg, #otel-waterfall .wf-row, #grep-otel-waterfall .wf-row").count(), 0);
  await page.unroute(scan);
  await page.unroute(grep);
}

try {
  const page = await browser.newPage({ reducedMotion: "reduce" });
  await checkMissing(page);
  await page.reload({ waitUntil: "networkidle" });
  await page.locator("#dossier-streams summary").first().click();
  await page.locator("#chart-topology svg").waitFor({ timeout: 10000 });
  assert.equal(await page.locator("#chart-topology svg").count(), 1);
  await checkRows(page, "", report(scanFile).otel_trace.sampled_waterfall.slice(4));
  await checkRows(page, "grep-", report(grepFile).distributed.otel_spans);
  console.log("Verified 24 scan pairs, ten grep pairs, exact timestamps, missing and corrupt evidence, and recovery.");
} finally {
  await browser.close();
  server.close();
}

import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";

async function verifySoak(section) {
  const log = await readFile("benchmarks/vector_db/results/soak.txt","utf8");
  const lines = log.trim().split("\n");
  assert.match(lines.at(-1),/^Mixed soak passed:/);
  const last = lines.at(-2).split(" ").filter((_,i)=>i%2).map(Number);
  const warm = lines.find(line=>line.includes(" queries 10000 "));
  const [seconds,queries,writes,updates,backups,retained] = last;
  assert.ok(seconds>=900 && queries>=50000 && writes===updates && backups>=15);
  assert.ok(retained <= Number(warm.split(" ").at(-1))*1.05);
  const text = await section.innerText();
  for (const number of [...last, Number(warm.split(" ").at(-1))]) {
    assert.ok(text.includes(number.toLocaleString("en-US")));
  }
}

async function verifyScaling(section) {
  const log = await readFile("benchmarks/vector_db/results/scaling.txt", "utf8");
  const lines = log.split("\n");
  const rows = section.locator("#graph-throughput tr");
  await rows.nth(1).waitFor({state:"attached"});
  assert.equal(await rows.count(),2);
  for (const [index,clients] of [16,100].entries()) {
    const rates = [1,4].map(cores => {
      const start = `cores=${cores} parallel=${clients} RPS=`;
      const records = lines.filter(line => line.startsWith(start));
      assert.equal(records.length,1);
      return assertRate(records[0].slice(start.length));
    });
    assert.ok(Number(rates[1]) > Number(rates[0]));
    assert.deepEqual(await rows.nth(index).locator("td").allTextContents(),[String(clients),...rates]);
  }
}

function assertRate(record) {
  assert.match(record,/^\d+\.\d+ Recall@10=1\.0$/);
  return record.split(" ")[0];
}

export async function replay(page, section) {
  await verifySoak(section);
  const seek = section.locator("#graph-seek");
  const next = section.locator("#graph-next");
  await section.locator("#graph-map circle").first().waitFor();
  const root = "benchmarks/vector_db/results/dbpedia-100k/scaled/";
  const reference = [];
  for (const name of ["qdrant","prpl"]) {
    reference.push(...JSON.parse(await readFile(root+name+"-rest-sq8-m64-ef512.json")));
  }
  const rows = section.locator("#graph-reference tr");
  // Rendering the graph precedes two independent data fetches. Wait for the table too.
  await rows.nth(reference.length - 1).waitFor({state:"attached"});
  assert.equal(await rows.count(),8);
  for (const [index,run] of reference.entries()) {
    const latency = ["mean_time","p95_time","p99_time"].map(key => (1000*run[key]).toFixed(2));
    assert.deepEqual(await rows.nth(index).locator("td").allTextContents(),[
      index<4 ? "Qdrant" : "PRPL",String(run.parallel),String(run.ef),run.rps.toFixed(2),
      ...latency,(run.peakKiB/1024).toFixed(2),run.recall.toFixed(5)
    ]);
  }
  const log = await readFile(root+"progress.txt","utf8");
  const uploads = [...log.matchAll(/^Upload time: ([0-9.]+)$/gm)];
  assert.equal(uploads.length,2);
  const text = await section.innerText();
  for (const upload of uploads) assert.ok(text.includes(Number(upload[1]).toFixed(3)+" seconds"));
  const totals = [...log.matchAll(/^Total import time: ([0-9.]+)$/gm)];
  assert.equal(totals.length,2);
  for (const total of totals) assert.ok(text.includes(Number(total[1]).toFixed(2)+" seconds"));
  const best = Math.max(...reference.slice(4).map(row => row.recall)).toFixed(5);
  assert.ok(text.includes("highest recall was " + best));
  assert.doesNotMatch(text,/timed out during upload|stopped during graph construction|missed the 0\.99 target/);
  assert.equal(await seek.getAttribute("max"), "22");
  await verifyScaling(section);
  assert.match(await section.locator("#graph-step").innerText(), /Layer 2 · Score row 7/);
  await next.click();
  assert.match(await section.locator("#graph-step").innerText(), /Score row 30/);
  await section.locator("#graph-back").click();
  assert.equal(await seek.inputValue(), "0");
  await section.locator("#graph-play").click();
  await page.waitForFunction(() => document.getElementById("graph-seek").value !== "0");
  await section.locator("#graph-play").click();
  await seek.press("End");
  assert.match(await section.locator("#graph-result").innerText(), /Nearest 32 · 31 · 33/);
  await section.locator("#graph-reset").click();
  assert.equal(await seek.inputValue(), "0");
  const video = section.locator('a[href$=".mp4"]');
  const url = new URL(await video.getAttribute("href"),page.url()).href;
  const response = await page.request.get(url);
  assert.equal(response.status(),200);
  assert.deepEqual(await response.body(), await readFile("benchmarks/vector_db/media/hnsw.mp4"));
  await page.emulateMedia({reducedMotion:"reduce"});
  await page.setViewportSize({width:390,height:844});
  await page.reload();
  await page.evaluate(() => {
    document.querySelectorAll("details:has(#vector-search)").forEach(el => { el.open = true; });
  });
  await section.locator("#graph-map circle").first().waitFor();
  await page.waitForTimeout(800);
  assert.equal(await seek.inputValue(), "0");
  assert.ok(await section.evaluate(el => el.scrollWidth <= el.clientWidth));
  await page.setViewportSize({width:1280,height:900});
  console.log("Three HNSW layers, recorded ranking, video, playback controls and mobile layout passed.");
}

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const figures = JSON.parse(readFileSync(new URL("../scripts/guide_figures.json", import.meta.url)));
const { browser, server, baseUrl } = await preview();

async function guides(page) {
  for (const [slug, item] of Object.entries(figures)) {
    await page.goto(baseUrl + "/guides/" + slug + ".html");
    const figure = page.locator("main .guide-figure");
    await figure.locator("svg").waitFor({ timeout: 5000 });
    assert.equal(await figure.locator("figcaption").textContent(), item.question);
    assert.deepEqual((await figure.locator("li code").allTextContents()).sort(), Object.keys(item.sources).sort());
    assert.equal(await page.locator(".prpl-anim-lab").count(), 0);
  }
  const route = baseUrl + "/guides/cli-reference.html";
  await page.route(route, async handler => {
    const response = await handler.fetch();
    const body = (await response.text()).replaceAll("stage_checkpoint_total=12", "stage_checkpoint_total=99");
    await handler.fulfill({ response, body });
  });
  await page.goto(route);
  await page.locator(".guide-figure [role=alert]").waitFor({ timeout: 5000 });
  assert.equal(await page.locator(".guide-figure svg").count(), 0);
  await page.unroute(route);
  await page.reload();
  await page.locator(".guide-figure svg").waitFor({ timeout: 5000 });
}

async function hardware(page) {
  await page.goto(baseUrl + "/guides/gpu-and-embedded.html");
  const rows = page.locator("main table").first().locator("tbody tr");
  assert.equal(await rows.count(), 5);
  for (const row of await rows.all()) assert.match(await row.locator("td").last().innerText(), /^Unavailable/);
  const links = await page.locator('main a[href*="mcu-"]').evaluateAll(list => [...new Set(list.map(a => a.href))]);
  assert.equal(links.length, 8);
  for (const link of links) {
    await page.goto(link);
    const text = await page.locator("main").innerText();
    assert.match(text, /Physical board results unavailable/);
    assert.match(text, /VM and a host executable/);
    assert.match(text, /relocatable object/);
  }
  await page.goto(baseUrl + "/language/07-memory-ring-and-board.html");
  const href = await page.locator('main a[href$="memory-and-cluster.html#replay"]').getAttribute("href");
  await page.goto(new URL(href, page.url()).href);
  assert.equal(await page.locator("#replay article table:visible").count(), 8);
}

try {
  await guides(await browser.newPage({ reducedMotion: "reduce" }));
  await hardware(await browser.newPage({ javaScriptEnabled: false, viewport: { width: 320, height: 900 } }));
  console.log("Verified guide sources, rejection and recovery, five unavailable device results, eight processor lessons and memory tables.");
} finally {
  await browser.close();
  server.close();
}

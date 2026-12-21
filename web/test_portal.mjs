import assert from "node:assert/strict";
import fs from "node:fs";
import {preview, SITE_DIR} from "./preview_server.mjs";
import {verifyExplore} from "./explore_journeys.mjs";

const {server, baseUrl, browser} = await preview();
const pages = fs.readdirSync(SITE_DIR, {recursive:true}).filter(file => file.endsWith(".html"));
const failures = [];
try {
  assert.ok(pages.length >= 45);
  const firstVisit = await browser.newPage();
  await firstVisit.goto(baseUrl);
  const intro = firstVisit.locator(".home-intro");
  assert.equal(await intro.locator("a, button").count(), 2);
  assert.equal(await firstVisit.locator(".home-intro + .lab-feature a :is(img, svg)").count(), 5);
  const sample = await intro.locator("code").textContent();
  const launch = intro.locator(".btn-primary");
  const encoded = new URL(await launch.getAttribute("href"), baseUrl).hash;
  assert.equal(Buffer.from(encoded.slice("#code=".length), "base64url").toString(), sample);
  const examples = firstVisit.locator(".home-samples");
  assert.equal(await examples.locator(".code-poster").isVisible(), false);
  await examples.locator("summary").click();
  const projects = JSON.parse(fs.readFileSync(SITE_DIR + "/ide/projects.json", "utf8"));
  const ide = await browser.newPage();
  for (const tab of ["Web API", "Math", "JSONL"]) {
    await examples.getByText(tab, {exact: true}).click();
    const pane = examples.locator(".poster-pane:visible");
    const link = await pane.locator(".poster-link").getAttribute("href");
    const project = projects.find(item => link === "ide/index.html#project=" + item.id);
    assert.equal(project.files[project.default_file].trim(), await pane.locator("code").textContent());
    await ide.goto(new URL(link, baseUrl).href);
    await ide.waitForFunction(id => document.querySelector("#project")?.value === id, project.id);
    await ide.locator('[data-cmd="test"]').first().click();
    await ide.locator("#output").filter({hasText: "test " + project.default_file})
      .filter({hasText: "1 passed, 0 failed, in both memory backends"}).waitFor();
  }
  await ide.close();
  await launch.click();
  await firstVisit.waitForSelector(".monaco-editor .view-line");
  await firstVisit.locator('[data-cmd="run"]').click();
  await firstVisit.locator("#output").filter({hasText: "Hello, PRPL!"}).waitFor();
  await firstVisit.goto(baseUrl);
  await firstVisit.locator('a[href="README.html#install-and-hello-world"]').first().click();
  assert.equal(new URL(firstVisit.url()).hash, "#install-and-hello-world");
  await firstVisit.locator("#install-and-hello-world").waitFor();
  await firstVisit.getByText("prpl run --vm hello/main.prpl", {exact: true}).first().waitFor();
  await firstVisit.getByText("Hello, PRPL!", {exact: true}).first().waitFor();
  await firstVisit.close();
  await verifyExplore(browser, baseUrl);
  for (const zoom of [1, 2]) {
    const page = await browser.newPage({deviceScaleFactor:zoom, reducedMotion:"reduce"});
    page.setDefaultTimeout(12000);
    page.on("pageerror", e => failures.push([page.url(), e.message]));
    for (const file of pages) {
      // Browser zoom halves the CSS viewport and doubles the device pixel ratio.
      for (const width of [320,390,1440]) {
        await page.setViewportSize({width:width/zoom, height:900/zoom});
        await page.goto(baseUrl + "/" + file);
        if (file === "ide/index.html") await page.waitForSelector(".monaco-editor .view-line");
        if (file === "benchmarks.html") {
          await page.evaluate(() => {
            document.querySelectorAll("details:has(#ping-bars), details:has(#lev-play)").forEach(el => { el.open = true; });
          });
          await page.waitForSelector("#ping-bars i");
          await page.waitForFunction(() => document.querySelector("#lev-play").textContent === "Play");
          assert.equal(await page.textContent("#ping-race-play"), "Play");
          assert.equal(await page.inputValue("#ping-time"), "0");
          const overflow = await page.locator("#ping-race, #ping-race *").evaluateAll(nodes =>
            nodes.filter(node => node.scrollWidth > node.clientWidth + 1).map(node => node.id || node.className));
          assert.deepEqual(overflow, [], "Race overflow " + width + " at " + zoom + "×");
          assert.equal(await page.locator("svg animate").count(), 0);
        }
        if (await page.locator(".mermaid").count()) {
          await page.waitForFunction(() => !document.querySelector(".mermaid:not([data-processed])"));
        }
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
        const layout = await page.evaluate(() => {
          const doc = document.documentElement;
          const h = document.querySelectorAll("h1");
          return [doc.scrollWidth-doc.clientWidth, h.length, h[0]?.getBoundingClientRect().top,
            document.querySelector(".nav-drawer")?.open];
        });
        if (layout[0] > 0 || layout[1] !== 1 || !(layout[2] >= 0 && layout[2] <= 240) ||
            (layout[3] != null && layout[3] !== (width/zoom > 780))) failures.push([file, width, zoom, layout]);
        await page.keyboard.press("Tab");
        await page.keyboard.press("Enter");
        if (!await page.evaluate(() => document.activeElement.matches("main"))) failures.push([file,width,zoom,"skip"]);
      }
    }
    await page.close();
    console.log(pages.length, "pages at", zoom*100, "%, 320/390/1440, reduced motion");
  }
  console.log("Failures",failures.length,JSON.stringify(failures.slice(0,24)));
  assert.equal(failures.length, 0);
} finally {
  await browser.close();
  server.close();
}

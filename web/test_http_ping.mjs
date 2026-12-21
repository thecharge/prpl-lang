import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {pathToFileURL} from "node:url";
import fs from "node:fs";
import path from "node:path";
import {preview,SITE_DIR} from "./preview_server.mjs";

const data = JSON.parse(fs.readFileSync(path.join(SITE_DIR,"benchmarks/http_ping.json")));
const example = fs.readFileSync(path.join(SITE_DIR,"examples/http_ping/main.prpl"),"utf8");
async function verifyLocalRecordings(browser) {
  const root = path.resolve(SITE_DIR, "../benchmarks/http_ping");
  const hashes = JSON.parse(fs.readFileSync(path.join(root, "media/media.json")));
  const page = await browser.newPage();
  for (const name of ["report.json", "http-ping.png", "http-ping.mp4", "http-ping-vertical.mp4"]) {
    const file = path.join(root, name === "report.json" ? "" : "media", name);
    assert.equal(fs.realpathSync(file), file);
    assert.equal(createHash("sha256").update(fs.readFileSync(file)).digest("hex"), hashes[name]);
    assert.ok(!fs.existsSync(path.join(SITE_DIR, "benchmarks", name)));
    if (!name.endsWith(".mp4")) continue;
    await page.goto(pathToFileURL(file).href);
    const dims = await page.locator("video").evaluate(async v => {
      v.muted = true;
      await v.play();
      await new Promise((resolve, reject) => {
        const limit = setTimeout(() => reject(new Error("No decoded frame")), 5000);
        v.requestVideoFrameCallback(() => { clearTimeout(limit); resolve(); });
      });
      v.pause();
      return [v.videoWidth, v.videoHeight, v.duration];
    });
    assert.deepEqual(dims, name.includes("vertical") ? [720,1280,17.5] : [1280,720,17.5]);
  }
  await page.close();
  console.log("Both local recordings decoded and all four hashes matched");
}

async function verifyRace(page, width) {
  const play = page.locator("#ping-race-play");
  const time = page.locator("#ping-time");
  const markers = page.locator(".ping-track i");
  assert.equal(await page.locator("video").count(), 0);
  const downloads = page.locator('a[href$=".mp4"]');
  assert.equal(await downloads.count(), 1);
  assert.equal(await downloads.getAttribute("href"), "benchmarks/hnsw.mp4");
  assert.equal(await page.locator('#vector-search a[download][href="benchmarks/hnsw.mp4"]').count(), 1);
  assert.equal(await page.locator('#http-ping a[href$=".mp4"]').count(), 0);
  assert.equal(await play.textContent(), "Play");
  await play.scrollIntoViewIfNeeded();
  const box = await play.boundingBox();
  assert.ok(box && box.width > 0 && box.height > 0, "Play must be visible and interactive");
  assert.equal(await time.inputValue(), "0");
  assert.equal(await page.locator("#lev-clock").textContent(), "0.00 s");
  assert.equal(await page.locator("#lev-play").textContent(), "Play");
  assert.equal(await page.inputValue("#ping-seek"), "1");
  await play.press("Space");
  await page.waitForFunction(() => Number(document.querySelector("#ping-time").value) > 0.1);
  await play.press("Space");
  const paused = await time.inputValue();
  assert.equal(await play.textContent(), "Play");
  await page.waitForTimeout(100);
  assert.equal(await time.inputValue(), paused);

  for (const depth of [1,32]) {
    if (depth === 32) {
      await play.click();
      await page.click("[data-depth='32']");
      assert.equal(await time.inputValue(), "0");
      assert.equal(await play.textContent(), "Play");
    }
    const rates = ["prpl-ping", "reference"].map(engine => data.summary[engine + "/" + depth].median_rps);
    assert.ok((await page.textContent("#ping-ratio")).includes((rates[0] / rates[1]).toFixed(2) + "×"));
    for (const seconds of [0,0.5,0.75,12]) {
      await time.evaluate((e, value) => {
        e.value = value;
        e.dispatchEvent(new Event("input"));
      }, seconds);
      const lanes = await markers.evaluateAll(balls => balls.map(ball => {
        const track = ball.parentElement.getBoundingClientRect();
        const {left,right} = ball.getBoundingClientRect();
        return {left, right, position: ((left + right) / 2 - track.left - 1) / (track.width - 2)};
      }));
      assert.equal(lanes.length, rates.length);
      for (const [i, lane] of lanes.entries()) {
        const distance = seconds * 2 * rates[i] / Math.max(...rates);
        const crossings = Math.floor(distance);
        const expected = crossings % 2 ? crossings + 1 - distance : distance - crossings;
        assert.ok(Math.abs(lane.position - expected) < 0.001, JSON.stringify(lane));
        assert.ok(lane.left >= 0 && lane.right <= width);
        assert.equal(parseInt(await page.locator(".ping-lane small").nth(i).textContent()), crossings);
      }
    }
    assert.equal(await play.textContent(), "Replay");
  }
  await play.click();
  await page.waitForFunction(() => document.querySelector("#ping-time").value < 1);
  await page.click("#ping-reset");
  assert.equal(await time.inputValue(), "0");
  assert.equal(await play.textContent(), "Play");
  await time.press("End");
  await time.press("ArrowLeft");
  await play.click();
  await page.waitForFunction(() => document.querySelector("#ping-race-play").textContent === "Replay");
  assert.equal(await time.inputValue(), "12");
  await page.click("#lev-play");
  await page.waitForFunction(() => parseFloat(document.querySelector("#lev-clock").textContent) > 0);
  await page.click("#lev-play");
  await page.click('[data-lev-filter="1t"]');
  assert.equal(await page.textContent("#lev-clock"), "0.00 s");
  assert.equal(await page.textContent("#lev-play"), "Play");
}

const {browser, server, baseUrl} = await preview();
try {
  await verifyLocalRecordings(browser);
  for (const width of [320,390,1440]) {
    const page = await browser.newPage({viewport:{width,height:width === 320 ? 568 : 850},
      reducedMotion:width === 390 ? "reduce" : "no-preference"});
    const errors = [];
    page.on("request", r => { if (r.url().includes(".mp4")) errors.push(r.url()); });
    page.on("pageerror", e => errors.push(e.message));
    page.on("console", m => { if (m.type()==="error") errors.push(m.text()); });
    page.setDefaultTimeout(15000);
    await page.goto(baseUrl+"/benchmarks.html" + (width === 320 ? "" : "#http-ping"));
    await page.evaluate(() => {
      document.querySelectorAll("details:has(#ping-bars), details:has(#lev-play)").forEach(el => { el.open = true; });
    });
    await page.waitForSelector("#ping-bars i");
    const text = sel => page.locator(sel).textContent();
    assert.equal(await text("#ping-avg"),data.soak.rps.toLocaleString("en-US"));
    assert.equal(await page.locator("#ping-bars i").count(),30);
    assert.ok((await text("#ping-results")).includes(data.summary["prpl-ping/1"].median_rps.toLocaleString("en-US")));
    await verifyRace(page, width);
    await page.locator("#ping-bars i").nth(7).click();
    assert.equal(await page.inputValue("#ping-seek"), "8");
    assert.ok((await text("#ping-results")).includes(data.summary["reference/32"].median_rps.toLocaleString("en-US")));
    await page.getByText("What the tests and proofs cover", {exact:true}).click();
    assert.ok(await page.getByText("PRPL checks port bounds", {exact:false}).isVisible());
    await page.getByText("Inspect all trials and the test conditions", {exact:true}).click();
    assert.equal(await page.locator("#ping-trials tr").count(),10);
    await page.locator("#ping-seek").press("Home");
    assert.ok((await text("#ping-readout")).includes(data.soak.cumulative[0].toLocaleString("en-US")));
    await page.click("#ping-play");
    await page.waitForFunction(() => Number(document.querySelector("#ping-seek").value)>1);
    await page.click("#ping-play");
    assert.equal(await text("#ping-play"),"Play");
    await page.locator("#ping-seek").press("End");
    assert.equal(await text("#ping-play"),"Replay");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth),width);
    await page.click('#http-ping a[href*="example=http_ping"]');
    const pong = () => page.waitForFunction(() => /pong\s+not found/.test(document.querySelector("#output")?.textContent));
    await pong();
    assert.equal(await page.inputValue("#project"),"http_ping");
    for (const selector of ["#editor","#panel-output","#project",'[data-cmd="run"]']) {
      const box = await page.locator(selector).boundingBox();
      assert.ok(box && box.width>45 && box.height>12 && box.x>=0 && box.x+box.width<=width, selector+JSON.stringify(box));
    }
    const edit = async code => {
      await page.locator(".monaco-editor .monaco-scrollable-element.editor-scrollable").first().click({position:{x:35,y:36}});
      await page.keyboard.press("Control+a");
      await page.keyboard.insertText(code);
      await page.click('[data-cmd="run"]');
    };
    await edit(example.replace('payload: `pong`', 'payload: 42'));
    await page.waitForFunction(() => /E005/.test(document.querySelector("#output")?.textContent));
    await edit(example.replace("return route.payload", "return 42"));
    await page.waitForFunction(() => /expected generic return/.test(document.querySelector("#output")?.textContent));
    await edit("export fn main( {");
    await page.waitForFunction(() => {
      const current = document.querySelector("#output")?.textContent.split("$ prpl").pop();
      return /E\d+|error/i.test(current) && !current.includes("E005");
    });
    await edit(example);
    await pong();
    assert.deepEqual(errors,[]);
    console.log("Replay, table, PRPL route, Monaco error and recovery passed at",width);
    await page.close();
  }
  const missing = await browser.newPage();
  await missing.route("**/benchmarks/http_ping.json", route => route.fulfill({status:404}));
  await missing.goto(baseUrl + "/benchmarks.html#http-ping");
  await missing.getByText("Replay unavailable.", {exact:false}).waitFor();
  assert.ok(await missing.locator("#ping-race").isHidden());
  await missing.unroute("**/benchmarks/http_ping.json");
  await missing.reload();
  await missing.evaluate(() => {
    document.querySelectorAll("details:has(#ping-race-play)").forEach(el => { el.open = true; });
  });
  await missing.locator("#ping-race-play").waitFor();
  assert.equal(await missing.inputValue("#ping-time"), "0");
  await missing.close();
  console.log("Missing report and recovery passed");
} finally {
  await browser.close();
  server.close();
}

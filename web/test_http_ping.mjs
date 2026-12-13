import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {preview,SITE_DIR} from "./preview_server.mjs";

const data = JSON.parse(fs.readFileSync(path.join(SITE_DIR,"benchmarks/http_ping.json")));
const example = fs.readFileSync(path.join(SITE_DIR,"examples/http_ping/main.prpl"),"utf8");
const {browser, server, baseUrl} = await preview();
try {
  for (const width of [320,390,1440]) {
    const page = await browser.newPage({viewport:{width,height:850}, reducedMotion:"reduce"});
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    page.on("console", m => { if (m.type()==="error") errors.push(m.text()); });
    page.setDefaultTimeout(15000);
    await page.goto(baseUrl+"/benchmarks.html#http-ping");
    await page.waitForSelector("#ping-bars i");
    const text = sel => page.locator(sel).textContent();
    assert.equal(await text("#ping-avg"),data.soak.rps.toLocaleString("en-US"));
    assert.equal(await page.locator("#ping-bars i").count(),30);
    assert.ok((await text("#ping-results")).includes(data.summary["prpl-ping/1"].median_rps.toLocaleString("en-US")));
    await page.locator("#ping-bars i").nth(7).click();
    assert.equal(await page.inputValue("#ping-seek"), "8");
    const film = page.locator("#ping-film video");
    assert.equal(await film.evaluate(v => v.paused && !v.autoplay), true);
    for (const [file, w, h] of [["http-ping",1280,720], ["http-ping-vertical",720,1280]]) {
      const url = await page.locator(`#ping-film a[href$="/${file}.mp4"]`).getAttribute("href");
      const dims = await film.evaluate(async (v, src) => {
        if (v.getAttribute("src") !== src) v.src = src;
        await v.play();
        await new Promise((resolve, reject) => {
          const limit = setTimeout(() => reject(new Error("No decoded frame")), 5000);
          v.requestVideoFrameCallback(() => { clearTimeout(limit); resolve(); });
        });
        v.pause();
        return [v.videoWidth, v.videoHeight, v.duration];
      }, url);
      assert.deepEqual(dims, [w, h, 17.5]);
    }
    await page.click("[data-depth='32']");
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
    await edit(example.replace('payload: "pong"', 'payload: 42'));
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
} finally {
  await browser.close();
  server.close();
}

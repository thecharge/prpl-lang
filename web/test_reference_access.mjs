import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const reading = readFileSync("docs/language/04a-repair-readings.md", "utf8")
  .split("```prpl\n")[1].split("\n```")[0];

async function scroll(page, box) {
  await box.focus();
  assert.ok(await box.evaluate(node => document.activeElement === node && node.tabIndex === 0));
  await box.evaluate(node => {
    node.dataset.scrolled = "no";
    node.addEventListener("scrollend", () => { node.dataset.scrolled = "yes"; }, {once: true});
  });
  await page.keyboard.press("ArrowRight");
  await page.waitForFunction(() => document.activeElement.dataset.scrolled === "yes");
  assert.ok(await box.evaluate(node => node.scrollLeft > 0));
  await box.evaluate(node => { node.scrollLeft = node.scrollWidth; });
  assert.ok(await box.evaluate(node => node.scrollWidth - node.clientWidth - node.scrollLeft <= 1));
  await page.keyboard.press("ArrowLeft");
  await page.waitForFunction(() => {
    const node = document.activeElement;
    return node.scrollLeft < node.scrollWidth - node.clientWidth - 1;
  });
}

async function tables(page, root) {
  const regions = root.locator(".table-scroll:has(table)");
  const count = await regions.count();
  assert.ok(count > 3);
  assert.equal(await root.locator("table").count(), count);
  const cells = await regions.evaluateAll(nodes => nodes.map(node => {
    const table = node.querySelector("table");
    const headers = [...table.tHead.rows[0].cells];
    return {
      reachable: node.tabIndex === 0 && node.getAttribute("role") === "region",
      wide: node.scrollWidth > node.clientWidth + 1,
      columns: headers.length,
      valid: headers.every(h => h.tagName === "TH" && h.textContent.trim()) &&
        [...table.tBodies[0].rows].every(row => row.cells.length === headers.length &&
          [...row.cells].every(c => c.scrollWidth <= c.clientWidth + 1)),
    };
  }));
  assert.equal(await root.getByRole("columnheader").count(), cells.reduce((n, c) => n + c.columns, 0));
  for (const [i, info] of cells.entries()) {
    assert.ok(info.reachable && info.valid, JSON.stringify({i, info}));
    if (info.wide) await scroll(page, regions.nth(i));
  }
  return cells.filter(c => c.wide).length;
}

async function copy(page, code) {
  const pre = code.locator("..");
  const wide = await pre.evaluate(node => node.scrollWidth > node.clientWidth + 1);
  if (wide) await scroll(page, pre);
  await code.evaluate(node => {
    window.getSelection().selectAllChildren(node);
    return navigator.clipboard.writeText("before copy");
  });
  await page.keyboard.press("Control+c");
  const result = await page.evaluate(() => navigator.clipboard.readText());
  assert.equal(result.trimEnd(), reading);
  return wide;
}

const {browser, server, baseUrl} = await preview();
try {
  for (const zoom of [1, 2]) {
    const page = await browser.newPage({deviceScaleFactor: zoom, reducedMotion: "reduce"});
    await page.context().grantPermissions(["clipboard-read", "clipboard-write"], {origin: baseUrl});
    page.setDefaultTimeout(5000);
    for (const width of [320, 390, 1440]) {
      await page.setViewportSize({width: width / zoom, height: 900 / zoom});
      await page.goto(baseUrl + "/PRPL-Syntax.html");
      const wide = await tables(page, page.locator("main"));
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      await page.goto(baseUrl + "/language/04a-repair-readings.html");
      const scrolled = await copy(page, page.locator("main pre code.lang-prpl"));
      if (width <= 390) assert.ok(scrolled);
      console.log(width, zoom, "scrollable tables", wide, "code scroll", scrolled);
    }
    await page.close();
  }
  const ide = await browser.newPage({viewport: {width: 1440, height: 900}});
  await ide.context().grantPermissions(["clipboard-read", "clipboard-write"], {origin: baseUrl});
  await ide.goto(baseUrl + "/ide/index.html");
  if (!await ide.isVisible("#docs")) await ide.click("#toggle-docs");
  await ide.click('[data-doc="syntax"]');
  const help = ide.locator("#doc-view");
  console.log("IDE scrollable tables", await tables(ide, help));
  await copy(ide, help.locator("pre code.language-prpl").filter({hasText: "test `Repair one bad reading`"}));
} finally {
  await browser.close();
  server.close();
}

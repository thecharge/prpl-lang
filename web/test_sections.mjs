import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const {browser, server, baseUrl} = await preview();
const names = ["Start", "Learn", "Reference", "Guides", "Examples", "Performance"];

async function inspectIndex(page) {
  const rows = await page.evaluate(async () => {
    const index = await (await fetch("/assets/search_index.json")).json();
    const results = [];
    for (const {href, section} of index) {
      const url = new URL(href, location.origin);
      const html = await (await fetch(url)).text();
      const doc = new DOMParser().parseFromString(html, "text/html");
      const links = selector => [...doc.querySelectorAll(selector)].map(a =>
        new URL(a.getAttribute("href"), url).pathname.slice(1));
      results.push({
        href, section, actual:doc.body.dataset.section,
        sections:[...doc.querySelectorAll('.top nav[aria-label="Sections"] a:not(.gh-link,.cta)')].map(a=>a.textContent),
        current:doc.querySelector(".top [aria-current]")?.textContent,
        active:links(".nav-group[open] [aria-current=page]"),
        crumbs:links(".breadcrumbs a"), peers:links("nav.pager a"),
      });
    }
    return results;
  });
  const targets = new Map(rows.map(row => [row.href,row]));
  assert.equal(targets.size, rows.length);
  assert.deepEqual(new Set(rows.map(r => r.section)), new Set(names));
  for (const row of rows) {
    assert.deepEqual(row.sections,names,row.href);
    assert.deepEqual(row.active,[row.href],row.href);
    assert.equal(row.current,row.section,row.href);
    assert.equal(row.actual,row.section,row.href);
    assert.equal(targets.get(row.crumbs[1])?.section,row.section,row.href);
    for (const next of row.peers) {
      const dest = targets.get(next);
      assert.equal(dest?.section,row.section,row.href);
      assert.ok(dest.peers.includes(row.href),next);
      assert.equal(dest.crumbs.length,row.crumbs.length,next);
    }
  }
  assert.equal(rows.filter(row => row.crumbs.length === 3).length,9);
  console.log("Search, section, active link, breadcrumbs and scoped paging",rows.length,"pages");
}

async function inspectLessons(page) {
  const pattern = "**/assets/search_index.json";
  await page.route(pattern, route => route.fulfill({status:404}));
  await page.reload();
  const lessons = await page.evaluate(async () => (await fetch("/docs/kb.json")).json());
  assert.ok(lessons.some(entry => entry.id === "syntax/replace-reading"));
  for (const {title, id} of lessons) {
    await page.locator("#doc-search-input").fill(title);
    const link = page.locator(".search-hit").filter({hasText:title});
    const result = await link.evaluate(async hit => {
      const url = new URL(hit.href);
      const response = await fetch(url);
      const doc = new DOMParser().parseFromString(await response.text(), "text/html");
      return {ok:response.ok, anchor:!url.hash || !!doc.getElementById(url.hash.slice(1))};
    });
    assert.deepEqual(result, {ok:true, anchor:true}, id);
    if (id === "syntax/replace-reading") {
      assert.equal(await link.getAttribute("href"), "PRPL-Syntax.html#replace-one-reading");
    }
  }
  await page.unroute(pattern);
  await page.reload();
  console.log("Verified fallback search destinations for", lessons.length, "lessons");
}

async function journey(width) {
  const page = await browser.newPage({viewport:{width,height:900},reducedMotion:"reduce"});
  page.setDefaultTimeout(7500);
  await page.goto(baseUrl + "/docs.html");
  if (width > 780) {
    await inspectLessons(page);
    await inspectIndex(page);
  }
  await page.getByRole("link",{name:/^Web Send/}).click();
  await page.waitForURL("**/guides/http-services.html");
  await page.locator('header.top nav a[href="../examples/README.html"]').click();
  await page.getByRole("link",{name:"Web",exact:true}).click();
  await page.waitForURL("**/guides/http-services.html");
  if (width <= 780) await page.locator(".nav-drawer > summary").click();
  const search = page.locator("#doc-search-input");
  await search.fill("thermostat");
  const hit = page.locator('.search-hit[href="../design-system.html"]');
  assert.match(await hit.innerText(),/Examples · design-system.html/);
  await hit.click();
  await page.locator('.breadcrumbs a[href="examples/README.html#lab"]').click();
  await page.waitForURL("**/examples/README.html#lab");
  assert.equal(await page.textContent("#lab"),"Interactive lab");
  await page.locator('main a[href="../pulse.html"]').first().click();
  await page.waitForURL("**/pulse.html");
  await page.locator(".breadcrumbs").getByRole("link",{name:"Lab"}).click();
  await page.waitForURL("**/examples/README.html#lab");

  const chapter = "/language/05-schemas-and-validation.html#verified-schema-and-recovery-example";
  await page.goto(baseUrl + chapter);
  assert.ok(await page.locator(".breadcrumbs").isVisible());
  await page.locator("main .code-bar a").first().click();
  await page.locator("#output").filter({hasText:"adults=2 err=id must be between 1 and 9999 recovered=1"}).waitFor();
  await page.locator("#lesson-return").click();
  await page.waitForURL(baseUrl + chapter);
  const title = page.locator("#verified-schema-and-recovery-example");
  await title.waitFor();
  assert.ok(await title.evaluate(h => h.getBoundingClientRect().top < innerHeight));
  await page.close();
  console.log(width,"pixel Web routes, search, lab return and Chapter 5 CSV round trip passed");
}

try {
  await journey(1440);
  await journey(320);
} finally {
  await browser.close();
  server.close();
}

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

// All heading bookmarks from the released alpha.7 reference.
const bookmarks = [
  "prpl-language-reference",
  "1-reserved-keywords",
  "2-operators-and-precedence",
  "3-progressive-levels",
  "4-variables-functions-ternary-and-checked-math",
  "5-exhaustive-type-system",
  "primitive-and-numeric-types",
  "exact-temporal-types-std-time",
  "exact-standard-iso-network-types-std-iso",
  "6-unified-backtick-strings",
  "7-lists-slices-destructuring-spreads-and-records",
  "8-schemas-multi-type-spreads-and-custom-validation",
  "9-enums-enum-keyed-structures-and-error-recovery",
  "10-zero-gc-memory-backends-mem-limit-ring-and-board",
  "11-structured-concurrency-cap-distributed-stage-gpu-and-embedded",
  "12-lazy-streams-pipelines-and-streaming-writers",
  "13-physical-units-and-native-decimal-math",
  "14-decorators-reference",
  "15-testing-property-tests-fuzzing-smt-proofs-and-targets",
  "16-http-services-validation-tls-auth-and-openapi",
  "17-packages-and-pkg-toml-configuration",
  "18-standard-library-diagnostics-and-interop",
];
const lessons = JSON.parse(readFileSync("docs/kb.json", "utf8"));
const {browser, server, baseUrl} = await preview();
const url = baseUrl + "/PRPL-Syntax.html";
const page = await browser.newPage({reducedMotion:"reduce"});
page.setDefaultTimeout(25000);

async function checkBookmarks() {
  for (const id of bookmarks) {
    await page.goto(url + "#" + id);
    const target = page.locator(":target");
    assert.equal(await target.getAttribute("id"), id);
    const heading = await target.evaluate(el => el.closest("h1,h2,h3")?.textContent);
    assert.ok(heading, id);
    if (id.startsWith("exact-temporal")) assert.match(heading,/std\/time/);
    if (id.startsWith("exact-standard")) assert.match(heading,/std\/iso/);
  }
  const links = await page.locator("#construct-results a").evaluateAll(items =>
    items.map(a => [a.hash, document.querySelectorAll("#" + CSS.escape(a.hash.slice(1))).length]));
  assert.ok(links.length >= 200);
  assert.equal(new Set(links.map(([href]) => href)).size, links.length);
  assert.deepEqual(links.filter(([, count]) => count !== 1), []);
  console.log("Resolved", bookmarks.length, "old bookmarks and", links.length, "index entries");
}

async function search(width) {
  await page.setViewportSize({width,height:800});
  const field = page.locator("#construct-search");
  await field.fill("missing symbol");
  assert.match(await page.textContent(".syntax-finder summary"), /No matches/);
  for (const [term, expected] of [["||","Logical OR"], ["|>","Pipeline"], ["@get","route"],
    ["iso.country","Bulgaria"], ["i128","integer"], ["cap","workers"]]) {
    await field.fill(term);
    assert.ok(await page.locator("#construct-results a:visible").count());
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await field.press("Enter");
    await page.waitForFunction(t => document.querySelector(":target")?.closest("tr")?.textContent.includes(t), expected);
    await page.waitForFunction(() => {
      const row = document.querySelector(":target").closest("tr").getBoundingClientRect();
      return row.top >= document.querySelector("header.top").getBoundingClientRect().bottom && row.top < innerHeight;
    });
  }
}

async function checkEditor(lesson, level, code) {
  await page.waitForFunction(text => document.querySelector("#output")?.textContent.includes(text),
    level === 1 ? "[20, 30, 40]" : "1 passed, 0 failed");
  const actual = await page.evaluate(() => {
    const {files,activeFile} = window.__PRPL_IDE__.state;
    return {source:files[activeFile], people:files["data/people.csv"], events:files["data/events.jsonl"]};
  });
  assert.equal(await page.inputValue("#level"), String(level));
  assert.equal(actual.source.trimEnd(), code.trimEnd());
  const output = await page.textContent("#output");
  assert.ok(output.includes(level === 1 ? "prpl run --vm --level 1 scratch.prpl" : "prpl test scratch.prpl"));
  assert.ok(output.includes(lesson.output.trimEnd()), output);
  for (const [name, content] of [["people.csv", actual.people], ["events.jsonl", actual.events]]) {
    if (code.includes(name)) assert.equal(content, readFileSync("docs/data/" + name, "utf8"));
  }
}

async function programs() {
  await page.setViewportSize({width:1440,height:950});
  await page.goto(url);
  const items = await page.locator("main .code-block:has(code.lang-prpl)").evaluateAll(blocks =>
    blocks.map(el => ({code:el.querySelector("code").textContent, link:el.querySelector("a").textContent,
      href:el.querySelector("a").href})));
  assert.equal(items.length,16);
  for (const [i,{code,link,href}] of items.entries()) {
    const level = i ? 2 : 1;
    const lesson = lessons.find(entry => i ? entry.code.trimEnd() === code.trimEnd() : entry.id === "syntax/replace-reading");
    assert.ok(lesson,code);
    assert.equal(link,(i ? "Test" : "Run") + " in Browser IDE · Level " + level + " →");
    await page.goto(href);
    await checkEditor(lesson,level,code);
    await page.goto(baseUrl + "/ide/index.html");
    if (!await page.isVisible("#docs")) await page.click("#toggle-docs");
    await page.click('[data-doc="syntax"]');
    await page.click("#more-tools summary");
    await page.selectOption("#level","3");
    await page.selectOption("#tier","integration");
    await page.click("#more-tools summary");
    const block = page.locator("#doc-view pre:has(code.language-prpl)").nth(i);
    await block.locator("button").click();
    await checkEditor(lesson,level,code);
  }
  console.log("Verified Run and Test source, levels, fixtures and output for 16 programs in both views");
}

try {
  await page.goto(url);
  await checkBookmarks();
  for (const width of [320,390,1440]) await search(width);
  await programs();
} finally {
  await browser.close();
  server.close();
}

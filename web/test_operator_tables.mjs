import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { preview } from "./preview_server.mjs";

const fixture = fileURLToPath(new URL("../tests/hooks/test_operator_tables.py", import.meta.url));
const mixed = execFileSync("python3", ["-B", fixture, "--fixture"], { encoding: "utf8" });

async function readRows(container) {
  return container.locator("table").evaluateAll((tables) => tables.flatMap((table) => {
    const headers = table.tHead.rows[0].cells.length;
    return Array.from(table.tBodies[0].rows, (row) => {
      const selection = window.getSelection();
      const tokens = Array.from(row.querySelectorAll("code"), (code) => {
        selection.selectAllChildren(code);
        return selection.toString();
      });
      selection.removeAllRanges();
      return { headers, cells: Array.from(row.cells, (cell) => cell.textContent), tokens };
    });
  }));
}

function check(rows) {
  assert.ok(rows.length > 0);
  for (const { cells, headers } of rows) assert.equal(cells.length, headers, cells.join(" "));
  const selected = ["Logical OR", "Pipeline", "Systems and concurrency"].map((label) => {
    const found = rows.filter(({ cells }) => cells[1] === label);
    assert.equal(found.length, 1, label);
    return found[0];
  });
  assert.deepEqual(selected.map(({ headers }) => headers), [4, 4, 3]);
  assert.deepEqual(selected[0].tokens, ["||", "or"]);
  assert.deepEqual(rows.find(({ cells }) => cells[1] === "Bitwise OR").tokens, ["|", "5 | 3"]);
  assert.deepEqual(selected[1].tokens, ["|>", "xs |> filter(f)"]);
  assert.deepEqual(selected[2].tokens, ["cap", "defer", "yield", "|>", "mem.limit", "Ring", "Board", "prove"]);
}

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.goto(baseUrl + "/PRPL-Syntax.html");
  const portal = await readRows(page.locator("body"));
  check(portal);
  await page.goto(baseUrl + "/ide/index.html");
  await page.waitForFunction(() => window.__PRPL_IDE__?.state.docs.syntax);
  if (!(await page.locator("#docs").isVisible())) await page.locator("#toggle-docs").click();
  const tab = page.locator('[data-doc="syntax"]');
  await tab.click();
  const help = page.locator("#doc-view");
  const embedded = await readRows(help);
  check(embedded);
  assert.deepEqual(embedded, portal);
  await page.evaluate((source) => { window.__PRPL_IDE__.state.docs.syntax = source; }, mixed);
  await tab.click();
  const rows = await readRows(help);
  assert.equal(rows.length, 2);
  assert.deepEqual(rows[0].cells, ["left | right", "row[`a|b`] || fallback", "x |> f"]);
  assert.deepEqual(rows[1].tokens, ["a``b|c"]);
  assert.equal(rows[1].cells[1], "");
  console.log(`Matched ${portal.length} syntax rows in Chromium and checked escaped bars and nested code.`);
} finally {
  await browser.close();
  server.close();
}

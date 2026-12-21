import assert from "node:assert/strict";
import { preview } from "./preview_server.mjs";

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/#project=typed_files");
  const output = page.locator("#output");
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("yaml north, west|east 42"));
  await page.locator("summary").filter({ hasText: "Tools & Options" }).click();
  await page.check("#tree-shake");
  await page.click('[data-cmd="run"]');
  await page.waitForFunction(() => !document.body.classList.contains("busy") && document.querySelector("#output").textContent.includes("yaml north, west|east 42"));
  for (const format of ["csv", "psv", "tsv", "jsonl", "json", "yaml"]) {
    assert.ok((await output.textContent()).includes(format + " north, west|east 42"));
    const file = page.locator("#files li").filter({ hasText: new RegExp("^readings\\." + format + "out$") });
    await file.click();
    assert.match(await page.locator("#tabs .tab.on").textContent(), new RegExp("readings\\." + format));
    await page.waitForFunction(() => document.querySelector(".monaco-editor .view-lines")?.textContent.includes("42"));
  }
  await page.selectOption("#project", "wasm_jit");
  if (!await page.locator("#optimize").isVisible()) {
    await page.locator("summary").filter({ hasText: "Tools & Options" }).click();
  }
  await page.check("#optimize");
  await page.click('[data-cmd="run"]');
  await page.waitForFunction(() => document.querySelector("#output").textContent.includes("fib_fast(40) =  102334155"));
  assert.match(await page.locator("#wat-view").textContent(), /\(module/);
  console.log("The Web IDE ran the six-format example and exposed all six virtual output files.");
} finally {
  await browser.close();
  server.close();
}

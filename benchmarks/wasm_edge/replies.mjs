import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { preview } from "../../web/preview_server.mjs";

function checkPages(pages) {
  assert.equal(pages.length, 100);
  assert.ok(pages.every(n => Number.isSafeInteger(n) && n > 0));
  assert.ok(pages.slice(9).every(n => n === pages[9]), "WASM memory grew after reply ten");
}

const lateGrowth = Array(100).fill(100);
lateGrowth[99]++;
assert.throws(() => checkPages(lateGrowth), /grew/);

const source = readFileSync("benchmarks/wasm_edge/replies.prpl", "utf8");
const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const pages = await page.evaluate(async program => {
    const pkg = await import("./pkg/prpl_wasm_web.js");
    const wasm = await pkg.default();
    const padding = ".".repeat(1048572) + "\n";
    const samples = [];
    for (let i = 1; i <= 100; ++i) {
      const ticket = String(i).padStart(3, "0");
      const result = JSON.parse(pkg.prpl_run_vm(
        program, "replies.prpl", 2, "{}", JSON.stringify([ticket]), "", false,
      ));
      if (result.exit_code !== 0 || result.stdout !== ticket + padding) {
        throw Error("Incorrect reply " + ticket + " " + result.stderr);
      }
      samples.push(wasm.memory.buffer.byteLength / 65536);
    }
    return samples;
  }, source);
  checkPages(pages);
  const chromium = browser.version();
  writeFileSync(join(process.argv[2], "browser.json"), JSON.stringify({ chromium, pages }) + "\n");
  console.log(`Chromium ${chromium} matched 100 MiB, stable at ${pages[9]} pages from reply ten.`);
} finally {
  await browser.close();
  server.close();
}

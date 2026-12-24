import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const moduleName=process.argv[2];
assert.match(moduleName, /^[a-z_]+$/);
const fixture = file => readFileSync(new URL("../tests/language/" + file, import.meta.url), "utf8");
const invalid = Object.entries(JSON.parse(fixture(moduleName + ".json"))).flatMap(([code, exprs]) =>
  exprs.map(expr => ({code, source: "use `std/" + moduleName + "`\nuse `std/math`\nprint(" + expr + ")\n"})));
const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const results = await page.evaluate(async programs => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return programs.map(code => bridge.runPrplVm(code, {level: 2}));
  }, [...invalid.map(t => t.source), fixture(moduleName + ".prpl")]);
  for (const [i, {code}] of invalid.entries()) {
    assert.notEqual(results[i].exit_code, 0, invalid[i].source);
    assert.equal(results[i].stdout, "");
    assert.match(results[i].stderr, new RegExp(code + ".*line 3"));
  }
  const last = results.at(-1);
  assert.equal(last.exit_code, 0, last.stderr);
  process.stdout.write(last.stdout);
} finally {
  await browser.close();
  server.close();
}

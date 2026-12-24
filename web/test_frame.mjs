import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const fixture = file => readFileSync(new URL("../tests/language/" + file, import.meta.url), "utf8");
const { prefix, errors, lesson, operations, order, groups, join, csv, convert, reshape, profile, rolling, cases, parquet } = JSON.parse(fixture("frame.json"));
const invalid = Object.entries(errors).flatMap(([code, exprs]) => exprs.map(expr => ({
  source: prefix + "print(" + expr + ")\n", code, line: 5,
})));
invalid.push({ source: "let mut x = {rows: [[1,2]]}\nx.rows[0][-3] = 4\nprint(x)\n", code: "F003", line: 2 });
const sources = [...invalid.map(t => t.source), fixture("modules/frame.prpl"), fixture("frame.prpl"), fixture("frame_order.prpl"), fixture("frame_groups.prpl"), fixture("frame_join.prpl"), fixture("frame_csv.prpl"), fixture("frame_convert.prpl"), fixture("frame_reshape.prpl"), fixture("frame_profile.prpl"), fixture("frame_rolling.prpl"), fixture("frame_cases.prpl"), fixture("frame_parquet.prpl")];
const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const results = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return programs.map(code => bridge.runPrplVm(code, { level: 2 }));
  }, sources);
  for (const [i, { code, line, source }] of invalid.entries()) {
    const result = results[i];
    assert.notEqual(result.exit_code, 0, source);
    assert.equal(result.stdout, "", source);
    assert.match(result.stderr, new RegExp(code + ".*line " + line), source + result.stderr);
  }
  for (const [i, answer] of [lesson, operations, order, groups, join, csv, convert, reshape, profile, rolling, cases, parquet].entries()) {
    const result = results[invalid.length + i];
    assert.equal(result.exit_code, 0, result.stderr);
    assert.equal(result.stdout, answer.join("\n") + "\n");
  }
  console.log("Chromium checked %d failures and %d frame outputs.", invalid.length, lesson.length + operations.length + order.length + groups.length + join.length + csv.length + convert.length + reshape.length + profile.length + rolling.length + cases.length + parquet.length);
} finally {
  await browser.close();
  server.close();
}

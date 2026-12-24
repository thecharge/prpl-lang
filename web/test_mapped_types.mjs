import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { preview } from "./preview_server.mjs";

const compiler = resolve(process.argv[2] ?? "target/debug/prpl");
const cases = JSON.parse(readFileSync(new URL("../tests/language/type_contract.json", import.meta.url), "utf8"));
const source = (id) => cases.find((row) => row.id === id).prpl.join("\n") + "\n";
const mapped = source("mapped");
const folder = mkdtempSync(join(tmpdir(), "prpl-projections-"));
const { browser, server, baseUrl } = await preview();

function nativeCheck(text) {
  writeFileSync(join(folder, "main.prpl"), text);
  const check = spawnSync(compiler, ["check", "--level", "2", "--json", "main.prpl"],
    { cwd: folder, encoding: "utf8" });
  assert.ok([0, 3].includes(check.status), check.stderr);
  return { exit_code: check.status, diagnostics: JSON.parse(check.stdout) };
}

try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const samples = [
    source("mixed_members"),
    mapped.replace("waiting: 2", "waiting: null"),
    mapped.replace("label_waiting: `W`", "label_waiting: 0"),
    mapped,
  ];
  const { checks, run } = await page.evaluate(async (programs) => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return {
      checks: programs.map((code) => bridge.runPrplTool("check", code, { level: 2 })),
      run: bridge.runPrplVm(programs.at(-1), { level: 2 }),
    };
  }, samples);
  assert.deepEqual(checks.map((check) => check.exit_code), [3, 3, 3, 0]);
  for (const [i, text] of samples.entries()) {
    const { exit_code, diagnostics } = checks[i];
    assert.deepEqual({ exit_code, diagnostics }, nativeCheck(text));
  }
  assert.equal(run.exit_code, 0, run.stderr);
  assert.equal(run.stdout, "W 2\n");
  const logic = [
    "let b: bool? = false\nprint(b or true)\nprint(false or true)\n",
    "print(true or 7)\n",
  ];
  const [values, invalid] = await page.evaluate(async ([good, bad]) => {
    const bridge = await import("./wasm-bridge.js");
    return [bridge.runPrplVm(good, { level: 2 }), bridge.runPrplTool("check", bad, { level: 2 })];
  }, logic);
  assert.equal(values.exit_code, 0, values.stderr);
  assert.equal(values.stdout, "false\ntrue\n");
  assert.equal(invalid.exit_code, 3);
  assert.deepEqual(invalid.diagnostics, nativeCheck(logic[1]).diagnostics);
  console.log("Chromium preserved optional false and short-circuit typing.");
  console.log("Chromium and CLI agree on three rejected projections and the corrected program.");
} finally {
  await browser.close();
  server.close();
  rmSync(folder, { recursive: true, force: true });
}

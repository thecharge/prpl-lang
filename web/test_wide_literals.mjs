import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { initPrplWasm, runPrplVm } from "./wasm-bridge.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const CLI_ASSETS = path.join(HERE, "..", "assets", "prpl", "crates", "prpl-cli");
const WASM_BYTES = fs.readFileSync(path.join(HERE, "pkg", "prpl_wasm_web_bg.wasm"));

await initPrplWasm(WASM_BYTES);

const CASES = [
  [
    "alpha88_wide_max_hex.prpl",
    "13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095\n",
  ],
  [
    "alpha88_wide_max_decimal.prpl",
    "13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095\n",
  ],
  [
    "alpha88_wide_negative.prpl",
    "-6703903964971298549787012499102923063739682910296196688861780721860882015036773488400937149083451713845015929093243025426876941405973284973216824503042048\n",
  ],
  [
    "alpha88_u512_literal.prpl",
    "340282366920938463463374607431768211457\n",
  ],
];

test("Browser WASM VM executes 512-bit hex, decimal, negative, and u512 literals identically", () => {
  for (const [fileName, expected] of CASES) {
    const source = fs.readFileSync(path.join(CLI_ASSETS, fileName), "utf8");
    const result = runPrplVm(source, { fileName, level: 2 });
    assert.equal(result.exit_code, 0, `${fileName}: ${result.stderr}`);
    assert.equal(result.stderr, "", `${fileName} stderr`);
    assert.equal(result.stdout, expected, `${fileName} stdout`);
  }
});

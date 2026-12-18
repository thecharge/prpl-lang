import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { prpl_ast } from "./pkg/prpl_wasm_web.js";
import { alias, corrected, expectedBindings, renamed, repaired, source } from "./csv_edit_cases.mjs";

export function checkEdits(cli) {
  const work = mkdtempSync(join(tmpdir(), "prpl-csv-ast-"));
  const file = join(work, "main.prpl");
  try {
    for (const [text, name] of [
      [source, "station"], [renamed, "station"], [repaired, "city"], [source, "station"],
      [alias, "label"], [corrected, "label"], ['// Café 😀\n' + corrected, "label"], [source, "station"],
    ]) {
      writeFileSync(file, text);
      const result = spawnSync(cli, ["ast", "--json", file], { encoding: "utf8", timeout: 10000 });
      assert.equal(result.status, 0, result.stderr);
      const native = JSON.parse(result.stdout);
      const wasm = JSON.parse(prpl_ast(text, file, 1));
      assert.equal(wasm.exit_code, 0, wasm.output);
      assert.deepEqual(native.bindings, expectedBindings(text, name));
      assert.deepEqual(native.types, ["Reading"]);
      assert.deepEqual(wasm.meta, native);
      assert.deepEqual(JSON.parse(wasm.output), native);
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

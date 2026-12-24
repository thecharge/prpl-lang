import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { preview } from "./preview_server.mjs";

const cli = process.argv[2];
const work = mkdtempSync(join(tmpdir(), "prpl-arrays-"));
const { browser, server } = await preview();
const failures = [];
const run = args => execFileSync(cli, args, { encoding: "utf8", timeout: 90000, stdio: "pipe" });

async function replay(page, file) {
  const output = join(work, "example.wasm");
  const expected = run(["run", "--level", "2", "--vm", file]);
  run(["build", "--level", "2", "--target", "wasm32-unknown-unknown", file, "-o", output]);
  const result = await page.evaluate(async (source) => {
    const bytes = Uint8Array.from(atob(source), ch => ch.charCodeAt(0));
    const { instance, module } = await WebAssembly.instantiate(bytes, {});
    const e = instance.exports;
    const read = stream => {
      const ptr = e["prpl_" + stream + "_ptr"]();
      const len = e["prpl_" + stream + "_len"]();
      return new TextDecoder().decode(new Uint8Array(e.memory.buffer, ptr, len));
    };
    const call = () => ({ status: e.prpl_main(), out: read("stdout"), error: read("stderr") });
    return { imports: WebAssembly.Module.imports(module), first: call(), second: call() };
  }, readFileSync(output, "base64"));
  assert.deepEqual(result.imports, []);
  assert.equal(result.first.status, 0, result.first.error);
  assert.deepEqual(result.second, result.first);
  assert.equal(result.first.out, expected);
  console.log(file, "passed");
}

try {
  const page = await browser.newPage();
  const inputs = readdirSync("tests/language").filter(p => /^array_.*\.prpl$/.test(p));
  assert.ok(inputs.includes("array_simd.prpl") && inputs.length >= 14);
  for (const name of inputs) {
    try {
      await replay(page, "tests/language/" + name);
    } catch (error) {
      failures.push(name);
      console.error(name, (error.stderr || error.message).slice(0, 620));
    }
  }
  assert.deepEqual(failures, []);
} finally {
  await browser.close();
  server.close();
  rmSync(work, { recursive: true, force: true });
}

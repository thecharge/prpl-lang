// Real headless Chromium Playwright verification of LLVM-compiled zero-import
// `wasm32-unknown-unknown` binaries (`Task 10.1`, `R-BLD-2`).
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(path.resolve(HERE, "..", "web", "package.json"));
const { chromium } = require("playwright-core");

const manifestPath = process.argv[2];
if (!manifestPath) {
  throw new Error("Usage: node scripts/verify_wasm_browser.mjs <manifest.json>");
}
const cases = JSON.parse(fs.readFileSync(manifestPath, "utf8"));

const chromePath =
  process.env.CHROME_PATH ||
  ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find((p) =>
    fs.existsSync(p),
  );
if (!chromePath) {
  throw new Error("No Chrome/Chromium binary found for real Playwright WASM verification.");
}

const browser = await chromium.launch({
  executablePath: chromePath,
  headless: true,
  args: ["--no-sandbox", "--disable-gpu"],
});

try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.setContent("<!doctype html><html><body>PRPL Browser WASM Runner</body></html>");

  let passed = 0;
  for (const item of cases) {
    const b64 = fs.readFileSync(item.wasm).toString("base64");
    const res = await page.evaluate(async (encoded) => {
      const raw = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0));
      const mod = await WebAssembly.compile(raw);
      const imports = WebAssembly.Module.imports(mod);
      const instance = await WebAssembly.instantiate(mod, {});
      let rc = 0;
      try {
        rc = instance.exports.prpl_main();
      } catch (error) {
        if (!(error instanceof WebAssembly.RuntimeError) || !instance.exports.prpl_exit_code()) throw error;
        rc = instance.exports.prpl_exit_code();
      }
      const readStream = (name) => {
        const ptr = instance.exports["prpl_" + name + "_ptr"]();
        const len = instance.exports["prpl_" + name + "_len"]();
        return new TextDecoder("utf-8", { fatal: true }).decode(new Uint8Array(instance.exports.memory.buffer, ptr, len));
      };
      return { rc, stdout: readStream("stdout"), stderr: readStream("stderr"), importCount: imports.length };
    }, b64);

    assert.equal(res.importCount, 0, `${item.name}: browser wasm must have 0 imports`);
    assert.equal(
      res.rc,
      item.expected_exit,
      `${item.name}: exit mismatch (browser=${res.rc}, vm=${item.expected_exit})`,
    );
    assert.equal(res.stderr, item.expected_stderr ?? "", `${item.name}: stderr mismatch`);
    assert.equal(res.stdout, item.expected_stdout, `${item.name}: stdout mismatch`);
    passed += 1;
  }

  assert.deepEqual(errors, [], `Browser errors: ${errors.join("; ")}`);
  console.log(`Playwright Chromium verified ${passed}/${cases.length} LLVM wasm32-unknown-unknown binaries (0 imports, 100% VM parity).`);
} finally {
  await browser.close();
}

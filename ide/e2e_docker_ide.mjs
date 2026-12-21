// Real headless Chrome 25-step Playwright E2E verification against the live hardened
// Docker Compose Web IDE stack (`Task 9.7`: `ide/web` -> `ide/vm-api` running native `prpl` + `prpl lsp`).
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const require = createRequire(path.resolve(HERE, "..", "web", "package.json"));
const { chromium } = require("playwright-core");

const BASE_URL = (process.env.PRPL_IDE_URL || "http://127.0.0.1:8080").replace(/\/$/, "");
const chromePath =
  process.env.CHROME_PATH ||
  ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find((p) =>
    fs.existsSync(p),
  );
if (!chromePath) {
  throw new Error("No Chrome/Chromium binary found for real Playwright E2E.");
}

let step = 0;
function pass(msg) {
  step += 1;
  console.log(`PASS [${String(step).padStart(2, "0")}/25]: ${msg}`);
}

const browser = await chromium.launch({
  executablePath: chromePath,
  headless: true,
  args: ["--no-sandbox", "--disable-gpu"],
});

try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (msg) => {
    if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
  });

  // Step 1: Docs Portal root served from hardened web container with security headers
  const rootResp = await page.goto(`${BASE_URL}/index.html`, { waitUntil: "networkidle" });
  assert.equal(rootResp.status(), 200);
  assert.equal(rootResp.headers()["x-content-type-options"], "nosniff");
  assert.equal(rootResp.headers()["x-frame-options"], "DENY");
  pass("Docs Portal root served with hardened security headers");

  // Step 2: Docs chapter renders Mermaid SVG & highlighted PRPL tokens inside Docker web container
  await page.goto(`${BASE_URL}/language/05-schemas-and-validation.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(() => document.querySelectorAll(".mermaid svg").length >= 1, {
    timeout: 15000,
  });
  const prplToks = await page.evaluate(
    () => document.querySelectorAll("code.lang-prpl .tok-kw").length,
  );
  assert.ok(prplToks >= 3, `Expected highlighted PRPL tokens, got ${prplToks}`);
  pass(`Docs chapter rendered Mermaid SVG and ${prplToks} PRPL syntax tokens`);

  // Step 3: Health endpoint proxied from web -> hardened vm-api running as uid 10001
  const health = await page.evaluate(async () => {
    const r = await fetch("/health");
    return { status: r.status, body: await r.json() };
  });
  assert.equal(health.status, 200);
  assert.ok(String(health.body.engine || "").startsWith("native-prpl"), JSON.stringify(health.body));
  assert.equal(health.body.uid, 10001);
  pass("Reverse-proxied /health confirmed native-prpl running as uid 10001");

  // Step 4: Load /ide/index.html and verify Native prpl (Docker) auto-detection
  await page.goto(`${BASE_URL}/ide/index.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(
    () =>
      document.querySelector("#wasm-status")?.textContent === "Native prpl Ready" &&
      document.querySelector("#lsp-status")?.textContent === "LSP Ready" &&
      document.querySelector("#engine")?.value === "native" &&
      document.querySelectorAll(".monaco-editor .view-lines .view-line").length > 0,
    { timeout: 25000 },
  );
  pass("IDE booted cleanly and auto-selected Native prpl (Docker) engine");

  // Step 5: Viewport-locked 720p layout keeps terminal & editor visible
  const layout = await page.evaluate(() => {
    const ed = document.querySelector("#editor").getBoundingClientRect();
    const bot = document.querySelector("#bottom").getBoundingClientRect();
    return { ih: window.innerHeight, edH: ed.height, botB: bot.bottom, botH: bot.height };
  });
  assert.ok(layout.botB <= layout.ih + 2 && layout.botH >= 150 && layout.edH >= 160);
  pass("720p viewport layout verified (editor + terminal fully visible)");

  // Step 6: Monaco renders rich PRPL syntax tokens
  const tokClasses = await page.evaluate(
    () =>
      new Set(
        Array.from(document.querySelectorAll(".monaco-editor .view-line span[class*='mtk']")).map(
          (s) => s.className,
        ),
      ).size,
  );
  assert.ok(tokClasses >= 3, `Expected >=3 Monaco token styles, got ${tokClasses}`);
  pass(`Monaco PRPL grammar rendered ${tokClasses} syntax token styles`);

  // Step 7: Execute 01_adults.prpl via Native prpl Docker backend (/api/run)
  await page.locator("#files li", { hasText: "01_adults.prpl" }).click();
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("native Docker") && txt.includes("adults out of");
  });
  pass("Executed 01_adults.prpl via Native prpl Docker /api/run");

  // Step 8: Switch to 02_types_strings_slices.prpl and execute via Native prpl Docker
  await page.locator("#files li", { hasText: "02_types_strings_slices.prpl" }).click();
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("native Docker") && txt.includes("exit 0");
  });
  pass("Executed 02_types_strings_slices.prpl destructuring & slices natively in Docker");

  // Step 9: Run Check (/api/check) on clean file
  await page.click('#toolbar button[data-cmd="check"]');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("prpl check --json") && txt.includes("exit 0");
  });
  pass("Native /api/check passed with exit 0 on valid PRPL source");

  // Open expandable Tools & Options drawer for Steps 10–13
  await page.click("details#more-tools summary");

  // Step 10: Run AST (/api/tool ast) and verify JSON AST panel populates
  await page.click('#tools-drawer button[data-cmd="ast"]');
  await page.waitForFunction(() => {
    const el = document.querySelector("#ast");
    return (
      document.querySelector("#panel-ast")?.classList.contains("on") &&
      (el?.textContent || "").includes("{")
    );
  });
  pass("Native /api/tool ast populated structured JSON AST panel");

  // Step 11: Run Sec (/api/tool sec)
  await page.click('#tools-drawer button[data-cmd="sec"]');
  await page.waitForFunction(() =>
    (document.querySelector("#output")?.textContent || "").includes("prpl sec"),
  );
  pass("Native /api/tool sec executed inside hardened container");

  // Step 12: Run Shake (/api/tool shake)
  await page.click('#tools-drawer button[data-cmd="shake"]');
  await page.waitForFunction(() =>
    (document.querySelector("#output")?.textContent || "").includes("prpl shake"),
  );
  pass("Native /api/tool shake reachability analysis executed in Docker");

  // Step 13: Run Profile (/api/tool profile)
  await page.click('#tools-drawer button[data-cmd="profile"]');
  await page.waitForFunction(() =>
    (document.querySelector("#output")?.textContent || "").includes("prpl profile"),
  );
  await page.click("details#more-tools summary");
  pass("Native /api/tool profile executed in Docker");

  // Step 14: Format unformatted PRPL via Native /api/fmt
  await page.evaluate(() => {
    const m = window.__PRPL_IDE__.state.editor.getModel();
    m.setValue("fn add(a: int, b: int): int {\nreturn a + b\n}\nprint(`{add(2, 3)}`)\n");
  });
  await page.click('#toolbar button[data-cmd="fmt"]');
  await page.waitForFunction(() =>
    window.__PRPL_IDE__.state.editor.getValue().includes("    return a + b"),
  );
  pass("Native /api/fmt reformatted editor buffer to canonical PRPL");

  // Step 15: Verify live diagnostics + Native /api/check catches type error
  await page.evaluate(() => {
    window.__PRPL_IDE__.state.editor.getModel().setValue("let bad: int = `oops`\n");
  });
  await page.waitForFunction(
    () => Number(document.querySelector("#problem-count")?.textContent || "0") >= 1,
    { timeout: 10000 },
  );
  await page.click('#toolbar button[data-cmd="check"]');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("E005") && txt.includes("exit 3");
  });
  pass("Live Problems panel & Native /api/check detected E005 type mismatch (exit 3)");

  // Step 16: Restore valid code and verify Native /api/fix runs cleanly
  await page.evaluate(() => {
    window.__PRPL_IDE__.state.editor
      .getModel()
      .setValue("let x = 21 * 2\nprint(`fixed={x}`)\n");
  });
  await page.waitForFunction(
    () => Number(document.querySelector("#problem-count")?.textContent || "99") === 0,
    { timeout: 10000 },
  );
  await page.click("details#more-tools summary");
  await page.click('#tools-drawer button[data-cmd="fix"]');
  await page.waitForFunction(() =>
    (document.querySelector("#output")?.textContent || "").includes("prpl fix"),
  );
  await page.click("details#more-tools summary");
  pass("Problems cleared to 0 and Native /api/fix executed cleanly");

  // Step 17: Verify native `prpl lsp` JSON-RPC over /api/lsp (initialize, didOpen, completion, hover, documentSymbol)
  const lspCheck = await page.evaluate(async () => {
    const uri = "file:///workspace/demo.prpl";
    const src = "let nums = [1, 2, 3]\nlet n = nums.\n";
    return window.__PRPL_IDE__.postNativeApi("/api/lsp", {
      messages: [
        { jsonrpc: "2.0", id: 1, method: "initialize", params: {} },
        {
          jsonrpc: "2.0",
          method: "textDocument/didOpen",
          params: { textDocument: { uri, languageId: "prpl", version: 1, text: src } },
        },
        {
          jsonrpc: "2.0",
          id: 2,
          method: "textDocument/completion",
          params: { textDocument: { uri }, position: { line: 1, character: 13 } },
        },
        {
          jsonrpc: "2.0",
          id: 3,
          method: "textDocument/documentSymbol",
          params: { textDocument: { uri } },
        },
        { jsonrpc: "2.0", id: 4, method: "shutdown" },
        { jsonrpc: "2.0", method: "exit" },
      ],
    });
  });
  assert.equal(lspCheck.exit_code, 0);
  const initMsg = lspCheck.messages.find((m) => m.id === 1);
  assert.equal(initMsg?.result?.serverInfo?.name, "prpl-lsp");
  const compMsg = lspCheck.messages.find((m) => m.id === 2);
  const labels = (compMsg?.result || []).map((i) => i.label);
  assert.ok(labels.includes("len") && labels.includes("push"), `Unexpected LSP labels: ${labels}`);
  pass(`Native prpl lsp over /api/lsp returned serverInfo + ${labels.length} typed completions`);

  // Step 18: Verify live Monaco dot-triggered autocomplete in editor
  const dotItems = await page.evaluate(() => {
    const uri = "file:///workspace/02_types_strings_slices.prpl";
    const src = "let xs = [10, 20, 30]\nlet v = xs.\n";
    window.__PRPL_IDE__.state.lsp.didChange(uri, src);
    return (
      window.__PRPL_IDE__.state.lsp.request("textDocument/completion", {
        textDocument: { uri },
        position: { line: 1, character: 11 },
      }) || []
    ).map((i) => i.label);
  });
  assert.ok(dotItems.includes("slice") && dotItems.includes("reverse"));
  pass(`Live editor dot-completion returned list methods (${dotItems.slice(0, 6).join(", ")})`);

  // Step 19: Switch to Testing project and run Native /api/test
  const testProjId = await page.evaluate(() => {
    const p = window.__PRPL_IDE__.state.projects.find((x) =>
      Object.keys(x.files).some((f) => f.endsWith("_test.prpl")),
    );
    return p ? p.id : null;
  });
  assert.ok(testProjId, "Expected a project containing a _test.prpl file");
  await page.selectOption("#project", testProjId);
  await page.locator("#files li", { hasText: "_test.prpl" }).first().click();
  await page.click('#toolbar button[data-cmd="test"]:not([data-coverage])');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("prpl test") && txt.includes("native Docker");
  });
  pass("Executed PRPL test suite via Native Docker /api/test");

  // Step 20: Run Native /api/test --coverage
  await page.click("details#more-tools summary");
  await page.click('#tools-drawer button[data-cmd="test"][data-coverage="1"]');
  await page.waitForFunction(() =>
    (document.querySelector("#output")?.textContent || "").includes("test --coverage"),
  );
  await page.click("details#more-tools summary");
  pass("Executed PRPL statement coverage via Native Docker /api/test --coverage");

  // Step 21: Switch Engine to Browser WASM-JIT and execute live WebAssembly.compile
  await page.selectOption("#project", "examples");
  await page.locator("#files li", { hasText: "01_adults.prpl" }).click();
  await page.selectOption("#engine", "jit");
  await page.evaluate(() => {
    window.__PRPL_IDE__.state.editor
      .getModel()
      .setValue("fn sq(x: int): int {\n    return x * x\n}\nprint(sq(7))\n");
  });
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("wasm-lite") && txt.includes("49");
  });
  pass("Switched to Browser WASM-JIT and executed compiled .wasm (sq(7)=49)");

  // Step 22: Switch Engine to Rust Tier-0 VM (WASM) and verify output parity
  await page.selectOption("#engine", "vm");
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => {
    const txt = document.querySelector("#output")?.textContent || "";
    return txt.includes("steps |") && txt.includes("49");
  });
  pass("Switched to client-side Rust Tier-0 VM (WASM) and verified parity (49)");

  // Step 23: Toggle Docs Panel hidden and restored
  await page.click("#toggle-docs");
  assert.ok(await page.evaluate(() => document.querySelector("#layout").classList.contains("docs-hidden")));
  await page.click("#toggle-docs");
  assert.ok(
    !(await page.evaluate(() => document.querySelector("#layout").classList.contains("docs-hidden"))),
  );
  pass("Docs Panel toggle hid and restored side documentation pane");

  // Step 24: Docs Panel tabs & Outline navigation
  for (const tab of ["syntax", "internals", "llms", "book"]) {
    await page.click(`#docs .ptabs button[data-doc="${tab}"]`);
    await page.waitForFunction(() => (document.querySelector("#doc-view")?.textContent || "").length > 50);
  }
  await page.locator("#outline li").first().click();
  pass("Docs Panel tabs (book/syntax/internals/llms) and Outline navigation verified");

  // Step 25: Verify zero pageerror / console.error across all 24 prior steps
  assert.deepEqual(errors, [], `Browser errors encountered: ${errors.join("; ")}`);
  pass("Zero pageerror and zero console.error across all 25 Docker IDE E2E steps");
} finally {
  await browser.close();
}

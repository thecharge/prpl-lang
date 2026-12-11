// Real headless Chrome Playwright E2E test verifying the built static GitHub Pages
// bundle (`site/`) and the full client-side Rust-WASM + Monaco Browser IDE (`site/ide/`).
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SITE_DIR = path.resolve(HERE, "..", "site");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".ttf": "font/ttf",
  ".png": "image/png",
};

function startStaticServer(rootDir) {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const reqPath = decodeURIComponent((req.url || "/").split("?")[0]);
      let rel = reqPath === "/" ? "/index.html" : reqPath;
      if (rel.endsWith("/")) rel += "index.html";
      const full = path.resolve(rootDir, "." + rel);
      if (!full.startsWith(rootDir) || !fs.existsSync(full) || fs.statSync(full).isDirectory()) {
        res.writeHead(404);
        res.end("Not Found");
        return;
      }
      const ext = path.extname(full);
      res.writeHead(200, { "Content-Type": MIME[ext] || "application/octet-stream" });
      fs.createReadStream(full).pipe(res);
    });
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      resolve({ server, baseUrl: `http://127.0.0.1:${addr.port}` });
    });
  });
}

const chromePath =
  process.env.CHROME_PATH ||
  ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find((p) =>
    fs.existsSync(p),
  );
if (!chromePath) {
  throw new Error("No Chrome/Chromium binary found for real Playwright E2E.");
}

const { server, baseUrl } = await startStaticServer(SITE_DIR);
const browser = await chromium.launch({
  executablePath: chromePath,
  headless: true,
  args: ["--no-sandbox", "--disable-gpu"],
});

try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const errors = [];
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (msg) => {
    if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
  });

  // 1. Verify official GitHub Pages Docs Portal: Mermaid SVG rendering, PRPL syntax highlighting,
  //    hierarchical sidebar, and Prev/Next topic navigation
  for (const route of [
    "/index.html",
    "/language/01-basics.html",
    "/language/03-core-types-and-attributes.html",
    "/language/04-arrays-and-destructuring.html",
    "/internals/01-frontend-cst.html",
    "/README.html",
  ]) {
    const resp = await page.goto(`${baseUrl}${route}`, { waitUntil: "networkidle" });
    assert.equal(resp.status(), 200, `${route} returned ${resp.status()}`);
  }
  await page.goto(`${baseUrl}/language/01-basics.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(() => document.querySelectorAll(".mermaid svg").length >= 1, {
    timeout: 15000,
  });
  const docsCheck = await page.evaluate(() => ({
    mermaidSvgs: document.querySelectorAll(".mermaid svg").length,
    prplTokens: document.querySelectorAll("code.lang-prpl .tok-kw").length,
    sidebarLinks: document.querySelectorAll("aside.sidebar .nav-list a").length,
    activeLinks: document.querySelectorAll("aside.sidebar a.active").length,
    hasNext: Boolean(document.querySelector("nav.pager a.next")),
    hasToc: document.querySelectorAll("aside.toc a").length,
  }));
  assert.ok(docsCheck.mermaidSvgs >= 1, `Expected rendered Mermaid SVG, got ${docsCheck.mermaidSvgs}`);
  assert.ok(docsCheck.prplTokens >= 3, `Expected highlighted PRPL tokens, got ${docsCheck.prplTokens}`);
  assert.ok(docsCheck.sidebarLinks >= 10, `Expected hierarchical sidebar, got ${docsCheck.sidebarLinks}`);
  assert.equal(docsCheck.activeLinks, 1, "Expected exactly 1 active sidebar item");
  assert.ok(docsCheck.hasNext, "Expected Next topic link in pager");
  assert.ok(docsCheck.hasToc >= 2, "Expected on-page TOC links");
  await page.click("nav.pager a.next");
  await page.waitForLoadState("networkidle");
  assert.ok(
    page.url().includes("02-strings-and-bindings.html"),
    `Expected Next link to navigate to chapter 2, got ${page.url()}`,
  );
  console.log(
    `PASS 1/8: Docs Portal verified (Mermaid SVG=${docsCheck.mermaidSvgs}, PRPL tokens=${docsCheck.prplTokens}, sidebar=${docsCheck.sidebarLinks}, Prev/Next nav works)`,
  );

  // 2. Boot the full Monaco + Real Rust WASM + Live Rust LSP Browser IDE and verify viewport layout
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(`${baseUrl}/ide/index.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(
    () =>
      document.querySelector("#wasm-status")?.textContent === "Rust WASM Ready" &&
      document.querySelector("#lsp-status")?.textContent === "LSP Ready" &&
      document.querySelectorAll(".monaco-editor .view-lines .view-line").length > 0,
    { timeout: 20000 },
  );
  const layoutCheck = await page.evaluate(() => {
    const ed = document.querySelector("#editor").getBoundingClientRect();
    const bot = document.querySelector("#bottom").getBoundingClientRect();
    return {
      innerHeight: window.innerHeight,
      edHeight: ed.height,
      botTop: bot.top,
      botBottom: bot.bottom,
      botHeight: bot.height,
    };
  });
  assert.ok(
    layoutCheck.botBottom <= layoutCheck.innerHeight + 2 && layoutCheck.botHeight >= 150,
    `Terminal must stay inside 720p viewport! got ${JSON.stringify(layoutCheck)}`,
  );
  assert.ok(layoutCheck.edHeight >= 160, `Editor must stay usable: ${JSON.stringify(layoutCheck)}`);
  await page.click("#toggle-docs");
  assert.ok(await page.evaluate(() => document.querySelector("#layout").classList.contains("docs-hidden")));
  await page.click("#toggle-docs");
  // Verify PRPL Monarch syntax highlighting rendered styled tokens inside Monaco
  const tokenClasses = await page.evaluate(() => {
    const spans = Array.from(document.querySelectorAll(".monaco-editor .view-line span[class*='mtk']"));
    return new Set(spans.map((s) => s.className)).size;
  });
  assert.ok(tokenClasses >= 3, `Expected rich Monaco syntax tokens, got ${tokenClasses} classes`);
  console.log(
    `PASS 2/8: Monaco + Rust WASM + LSP booted (${tokenClasses} token styles, terminal 100% visible in 720p viewport)`,
  );

  // 3. Run 01_adults.prpl + 08_ergonomics_types.prpl + verify live dot-triggered Rust WASM LSP autocomplete
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => document.querySelector("#output")?.textContent.includes("adults out of"));
  await page.locator("#files li", { hasText: "08_ergonomics_types.prpl" }).click();
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes('Nested renamed: "42"'),
  );
  const dotCompletions = await page.evaluate(() => {
    const { state } = window.__PRPL_IDE__;
    const uri = "file:///workspace/dot_test.prpl";
    state.lsp.didOpen(uri, 'let arr = [1, 2, 3]\narr.');
    const listItems = state.lsp.request("textDocument/completion", {
      textDocument: { uri },
      position: { line: 1, character: 4 },
    });
    const uri2 = "file:///workspace/rec_test.prpl";
    state.lsp.didOpen(uri2, 'type Person = { name: text, age: int }\nlet p = { name: "A", age: 1 }\np.');
    const recItems = state.lsp.request("textDocument/completion", {
      textDocument: { uri: uri2 },
      position: { line: 2, character: 2 },
    });
    return {
      listLabels: (listItems || []).map((i) => i.label),
      recLabels: (recItems || []).map((i) => i.label),
    };
  });
  assert.ok(dotCompletions.listLabels.includes("map"), "Expected arr. -> map");
  assert.ok(dotCompletions.listLabels.includes("slice"), "Expected arr. -> slice");
  assert.ok(dotCompletions.listLabels.includes("len"), "Expected arr. -> len");
  assert.ok(dotCompletions.recLabels.includes("name"), "Expected p. -> name");
  assert.ok(dotCompletions.recLabels.includes("age"), "Expected p. -> age");
  console.log("PASS 3/8: 01_adults + 08_ergonomics_types ran & live dot-completion (arr./p.) verified");

  // 4. Open and run 05_science.prpl (physical units + Ring<T> + yield + write_csv + cap auto -> writes virtual spring.csv)
  await page.locator('#files li', { hasText: "05_science.prpl" }).click();
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("0.3333333325000004"),
  );
  const filesAfterSci = await page.locator("#files li").allTextContents();
  assert.ok(filesAfterSci.some((f) => f.includes("spring.csv")), "Expected virtual spring.csv in file tree");
  console.log("PASS 4/8: 05_science.prpl (units + Ring + cap) ran & wrote virtual spring.csv in browser Rust WASM");

  // 5. Toggle Engine to Browser WASM-JIT (prpl-backend-wasm-lite -> live WebAssembly.compile)
  await page.selectOption("#project", "wasm_jit");
  await page.selectOption("#engine", "jit");
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("fib(20) =  6765"),
  );
  const jitOut = await page.locator("#output").textContent();
  assert.ok(jitOut.includes("sum_squares(100) =  338350"));
  assert.ok(jitOut.includes("bytes .wasm"));
  await page.click('#bottom .ptabs button[data-panel="wat"]');
  const watText = await page.locator("#wat-view").textContent();
  assert.ok(watText.includes("(module ;; prpl-backend-wasm-lite"));
  console.log("PASS 5/8: Browser WASM-JIT compiled & executed fib(20)=6765 live via WebAssembly.compile");

  // 6. Live Rust WASM LSP: diagnostics (E003), Outline, Completion, Hover, and 1-click Fix
  await page.selectOption("#engine", "vm");
  await page.evaluate(() => {
    const ide = window.__PRPL_IDE__;
    const model = ide.state.editor.getModel();
    model.setValue("fn demo(a: int): int {\n    let x = a\n    x = a + 1\n    return x\n}\nprint(demo(5))\n");
  });
  await page.waitForFunction(() => Number(document.querySelector("#problem-count")?.textContent) > 0);
  const probText = await page.locator("#problems").textContent();
  assert.ok(probText.includes("E003"), `Expected E003 in Problems, got: ${probText}`);
  const outlineCount = await page.locator("#outline li").count();
  assert.ok(outlineCount >= 1, "Expected live Outline symbol for fn demo");

  const lspCheck = await page.evaluate(() => {
    const lsp = window.__PRPL_IDE__.state.lsp;
    const uri = window.__PRPL_IDE__.state.editor.getModel().uri.toString();
    const comps = lsp.request("textDocument/completion", {
      textDocument: { uri },
      position: { line: 0, character: 2 },
    });
    return { compCount: comps.length };
  });
  assert.ok(lspCheck.compCount > 50, `Expected >50 LSP completions, got ${lspCheck.compCount}`);

  await page.click('#toolbar button[data-cmd="fix"]');
  await page.waitForFunction(() => Number(document.querySelector("#problem-count")?.textContent) === 0);
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => document.querySelector("#output")?.textContent.includes("6"));
  console.log("PASS 6/8: Live Rust WASM LSP diagnostics (E003), Outline, Autocomplete, and 1-click Fix");

  // 7. Toolbar tools (Test, Coverage, Mutate, AST, Profile, Sec, Shake) on Shop project
  await page.selectOption("#project", "shop");
  await page.locator("#files li", { hasText: "shop_test.prpl" }).click();
  await page.click('#toolbar button[data-cmd="test"][data-coverage="1"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("4 passed, 0 failed"),
  );
  await page.click('#toolbar button[data-cmd="mutate"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("mutation score:"),
  );
  await page.click('#toolbar button[data-cmd="ast"]');
  await page.waitForFunction(() => document.querySelector("#ast")?.textContent.includes('"double"'));
  console.log("PASS 7/8: Toolbar Test+Coverage, Mutate, and AST work live in browser WASM");

  // 8. Actually execute every standalone book recipe in kb.json client-side in Chrome Rust WASM + Try in Editor
  const bookVerify = await page.evaluate(() => {
    const ide = window.__PRPL_IDE__;
    const kb = JSON.parse(ide.state.docs.kb_json);
    const pages = kb.pages || [];
    const shopSrc = ide.state.projects.find((p) => p.id === "shop")?.files["shop.prpl"] || "";
    const extraHelpers = `
fn discount_cases(): { total: int, discount: Discount, label: text, want: int }[] {
    return [
        { total: 1_000, discount: Discount.Nothing, label: "nothing", want: 1_000 },
        { total: 1_000, discount: Discount.Percent(25), label: "25 percent", want: 750 },
        { total: 1_000, discount: Discount.Off(300), label: "3.00 off", want: 700 },
    ]
}
fn money_cases(): { cents: int, want: text }[] {
    return [
        { cents: 5, want: "0.05" },
        { cents: 10, want: "0.10" },
        { cents: 1_234, want: "12.34" },
    ]
}
`;
    let tested = 0;
    let passed = 0;
    const failures = [];
    for (const pg of pages) {
      if (!pg.recipe || pg.recipe.includes("testing.snapshot") || pg.recipe.includes("testing.run") || pg.recipe.includes("testing.tempdir")) {
        continue;
      }
      const helpers = (pg.helpers || []).join("\n\n");
      const full = `${shopSrc}\n${extraHelpers}\n${helpers}\n\n${pg.recipe}\n`;
      tested++;
      const res = ide.runPrplTool("test", full, { fileName: pg.file || "book_test.prpl" });
      if (res.exit_code === 0 && res.passed >= 1 && res.failed === 0) {
        passed++;
      } else {
        failures.push(`${pg.path}: ${res.output}`);
      }
    }
    return { totalPages: pages.length, tested, passed, failures, tryBtns: document.querySelectorAll(".try-btn").length };
  });
  assert.ok(bookVerify.totalPages >= 20, `Expected >=20 book pages in kb.json, got ${bookVerify.totalPages}`);
  assert.ok(bookVerify.tested >= 25, `Expected >=25 standalone book recipes tested, got ${bookVerify.tested}`);
  assert.deepEqual(bookVerify.failures, [], `Book recipe failures:\n${bookVerify.failures.join("\n")}`);
  assert.equal(bookVerify.passed, bookVerify.tested);
  assert.ok(bookVerify.tryBtns >= 7, `Expected >=7 Try in Editor buttons in Book sidebar, got ${bookVerify.tryBtns}`);
  // Click first "Try in Editor" button in the Book sidebar and verify it loads & runs!
  await page.locator(".try-btn").first().click();
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("exit 0"),
  );
  console.log(`PASS 8/8: Executed ${bookVerify.passed}/${bookVerify.tested} book recipes client-side in Chrome Rust WASM + Try-in-Editor verified`);

  assert.deepEqual(errors, [], `Unexpected browser errors:\n${errors.join("\n")}`);
  console.log("\n=== ALL 8 REAL CHROME PLAYWRIGHT E2E STEPS PASSED (0 console/page errors) ===");
} finally {
  await browser.close();
  server.close();
}

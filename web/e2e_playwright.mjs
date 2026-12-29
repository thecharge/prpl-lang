import {verifyExampleRuns} from "./example_runs.mjs";
// Real headless Chrome Playwright E2E test verifying the built static GitHub Pages
// bundle (`site/`), Interactive 1 GB Benchmark & OTel Explorer (`site/benchmarks.html`),
// XSS/CSP security hardening, and the Rust-WASM + Monaco Browser IDE (`site/ide/`).
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { preview, SITE_DIR } from "./preview_server.mjs";
import { verifyBookJourneys } from "./book_journeys.mjs";

const { server, baseUrl, browser } = await preview();

async function checkWorkerRecovery(page) {
  const [failure, recovery, emptyMut] = await page.evaluate(async () => {
    const worker = new Worker("./prpl-worker.js", { type: "module" });
    const request = (data) => new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("Worker response timed out")), 15000);
      worker.onmessage = ({ data: reply }) => { clearTimeout(timer); resolve(reply); };
      worker.onerror = (error) => { clearTimeout(timer); reject(new Error(error.message)); };
      worker.postMessage(data);
    });
    try {
      return [
        await request({ id: 1, kind: "lint" }),
        await request({ id: 2, kind: "vm", payload: { source: "print(42)" } }),
        await request({ id: 3, kind: "tool", payload: { cmd: "mutate", source: "test `t` {\n    assert(true)\n}\n", options: { fileName: "empty.prpl" } } }),
      ];
    } finally {
      worker.terminate();
    }
  });
  assert.deepEqual(failure, { id: 1, ok: false, error: "Unknown worker request kind: lint" });
  assert.equal(recovery.id, 2);
  assert.equal(recovery.ok, true);
  assert.equal(recovery.result.stdout, "42\n");
  assert.equal(emptyMut.ok, true);
  assert.equal(emptyMut.result.total, 0);
  assert.ok(!emptyMut.result.output.includes("100%"), `Empty mutation must never report 100%: ${emptyMut.result.output}`);
}

try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const errors = [];
  let expectCspTestBlock = false;
  let sawCspBlock = false;
  page.on("pageerror", (e) => errors.push(`pageerror: ${e.message}`));
  page.on("console", (msg) => {
    if (msg.type() === "error") {
      const txt = msg.text();
      if (expectCspTestBlock && txt.includes("Content Security Policy")) {
        sawCspBlock = true;
        return;
      }
      errors.push(`console.error: ${txt}`);
    }
  });

  // 1. Verify official GitHub Pages Docs Portal: Mermaid SVG, PRPL syntax highlighting,
  //    CSP meta, book.html h1 TOC, client-side kb.json search, #code= links, Prev/Next nav
  assert.ok(fs.existsSync(path.join(SITE_DIR, ".nojekyll")), "site/.nojekyll must exist");
  for (const route of [
    "/index.html",
    "/README.html",
    "/PRPL-Syntax.html",
    "/benchmarks.html",
    "/language/01-hello-and-install.html",
    "/language/03-strings-and-text.html",
    "/language/04-slices-and-destructuring.html",
    "/language/07-memory-ring-and-board.html",
    "/language/book.html",
    "/guides/cli-reference.html",
    "/guides/memory-and-cluster.html",
    "/guides/observability-otel.html",
    "/guides/distributed-stages.html",
    "/guides/packaging-install.html",
    "/guides/ffi-and-interop.html",
    "/guides/gpu-and-embedded.html",
    "/guides/logging-and-observability.html",
    "/internals/01-frontend-cst.html",
    "/internals/04-smt-and-wasm.html",
  ]) {
    const resp = await page.goto(`${baseUrl}${route}`, { waitUntil: "networkidle" });
    assert.equal(resp.status(), 200, `${route} returned ${resp.status()}`);
  }

  // The book uses executable examples. Exercise the diagram renderer on the CLI reference.
  await page.goto(`${baseUrl}/guides/cli-reference.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(() => document.querySelectorAll(".mermaid svg").length >= 1, null, {
    timeout: 15000,
  });
  const mermaidSvgs = await page.locator(".mermaid svg").count();
  await page.goto(`${baseUrl}/language/05-schemas-and-validation.html`, { waitUntil: "networkidle" });
  assert.match(await page.textContent("main code.lang-prpl"), /data\/people\.csv/);
  const docsCheck = await page.evaluate(() => ({
    prplTokens: document.querySelectorAll("code.lang-prpl .tok-kw").length,
    sidebarLinks: document.querySelectorAll("aside.sidebar .nav-list a").length,
    activeLinks: document.querySelectorAll("aside.sidebar a.active").length,
    hasNext: Boolean(document.querySelector("nav.pager a.next")),
    hasToc: document.querySelectorAll("aside.toc a").length,
    hasCsp: Boolean(document.querySelector('meta[http-equiv="Content-Security-Policy"]')),
    tryHref: document.querySelector(".code-bar a")?.getAttribute("href") || "",
  }));
  assert.ok(mermaidSvgs >= 1, `Expected rendered Mermaid SVG, got ${mermaidSvgs}`);
  assert.ok(docsCheck.prplTokens >= 3, `Expected highlighted PRPL tokens, got ${docsCheck.prplTokens}`);
  assert.ok(docsCheck.sidebarLinks >= 20, `Expected full hierarchical sidebar, got ${docsCheck.sidebarLinks}`);
  assert.equal(docsCheck.activeLinks, 1, "Expected exactly 1 active sidebar item");
  assert.ok(docsCheck.hasNext, "Expected Next topic link in pager");
  assert.ok(docsCheck.hasToc >= 2, "Expected on-page TOC links");
  assert.ok(docsCheck.hasCsp, "Expected strict CSP meta tag on docs page");
  assert.ok(docsCheck.tryHref.includes("#code="), `Expected #code= link on Try in IDE, got ${docsCheck.tryHref}`);

  // Verify client-side kb.json search returns live hits
  await page.fill("#doc-search-input", "stream");
  await page.waitForFunction(() => document.querySelectorAll("#doc-search-results .search-hit").length >= 1);

  // Verify single-page book.html TOC lists all 11 chapters without raw backticks and has pager
  await page.goto(`${baseUrl}/language/book.html`, { waitUntil: "networkidle" });
  const bookToc = await page.evaluate(() => ({
    h1Links: document.querySelectorAll("aside.toc li.lvl1 a").length,
    tocText: document.querySelector("aside.toc")?.textContent || "",
    hasPager: Boolean(document.querySelector("nav.pager a")),
  }));
  assert.ok(bookToc.h1Links >= 11, `Expected >=11 chapter TOC links in book.html, got ${bookToc.h1Links}`);
  assert.ok(!bookToc.tocText.includes("`"), "TOC labels must strip raw markdown backticks");
  assert.ok(bookToc.hasPager, "book.html must include Prev/Next pager");
  console.log(
    `PASS 1/10: Docs Portal verified (Mermaid SVG=${mermaidSvgs}, sidebar=${docsCheck.sidebarLinks}, book TOC=${bookToc.h1Links}, search + #code= + CSP OK)`,
  );

  // 2. Verify Interactive 1.00 GiB Benchmark & OTel Trace Explorer (`site/benchmarks.html`)
  await page.goto(`${baseUrl}/benchmarks.html`, { waitUntil: "networkidle" });
  const streamsSummary = page.locator("#dossier-streams summary").first();
  if (await streamsSummary.count()) {
    await streamsSummary.click();
  }
  await page.waitForFunction(
    () =>
      document.querySelectorAll("#chart-rss svg").length === 1 &&
      document.querySelectorAll("#chart-throughput svg").length === 1 &&
      document.querySelectorAll("#chart-timeline svg").length === 1 &&
      document.querySelectorAll("#chart-topology svg").length === 1 &&
      document.querySelectorAll("#otel-waterfall .wf-row").length >= 20,
    { timeout: 15000 },
  );
  const benchCheck = await page.evaluate(() => ({
    rssText: document.querySelector("#chart-rss")?.textContent || "",
    tpText: document.querySelector("#chart-throughput")?.textContent || "",
    hudBefore: document.querySelector("#timeline-hud")?.textContent || "",
    wfRows: document.querySelectorAll("#otel-waterfall .wf-row").length,
    detailBefore: document.querySelector("#otel-detail")?.textContent || "",
  }));
  assert.ok(benchCheck.rssText.includes("14.0 MB Hard Cap"), "RSS chart must render 14 MB threshold line");
  assert.ok(benchCheck.rssText.includes("OOM"), "RSS chart must show jq DOM OOM kill");
  assert.ok(benchCheck.tpText.includes("MB/s"), "Throughput chart must render real MB/s");
  assert.ok(benchCheck.detailBefore.includes("c838c8e3c0b6d701ddd3a167f02beec8"), "OTel detail must show real unified trace_id");

  // Scrub timeline slider to index 5 and verify HUD updates live
  await page.evaluate(() => {
    const sl = document.querySelector("#timeline-slider");
    sl.value = "5";
    sl.dispatchEvent(new Event("input", { bubbles: true }));
  });
  const hudAfter = await page.locator("#timeline-hud").textContent();
  assert.notEqual(hudAfter, benchCheck.hudBefore, "Timeline scrubber must update live HUD");

  // Click Play Timeline and verify smooth rAF progression + Zoom 0-2.5 MB toggle
  await page.evaluate(() => {
    document.querySelectorAll("details:has(#timeline-play), details:has(#otel-waterfall)").forEach(el => { el.open = true; });
  });
  await page.click("#timeline-play");
  await page.waitForTimeout(450);
  const hudPlaying = await page.locator("#timeline-hud").textContent();
  assert.notEqual(hudPlaying, hudAfter, "Play Timeline must progressively animate the timeline");
  await page.click("#timeline-play"); // Pause
  await page.click("#timeline-zoom");
  const zoomText = await page.locator("#chart-timeline").textContent();
  assert.ok(zoomText.includes("2.5 MB"), "Zoom toggle must switch Y-axis to 0–2.5 MB");

  // Click a worker span row in waterfall and verify detail inspector updates
  await page.locator("#otel-waterfall .wf-row", { hasText: "prpl-worker-2" }).first().click();
  const detailAfter = await page.locator("#otel-detail").textContent();
  assert.ok(detailAfter.includes("prpl-worker-2"), "Clicking worker span must inspect worker attributes");
  console.log(
    `PASS 2/10: Interactive site/benchmarks.html verified (4 live SVGs, scrubber HUD, ${benchCheck.wfRows} clickable OTel spans)`,
  );

  // 3. Boot Browser IDE (`site/ide/index.html`) with 00_hello.prpl default starter, CSP & 720p viewport check
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(`${baseUrl}/ide/index.html`, { waitUntil: "networkidle" });
  await checkWorkerRecovery(page);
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
      botBottom: bot.bottom,
      botHeight: bot.height,
      activeFile: window.__PRPL_IDE__?.state?.activeFile,
      hasCsp: Boolean(document.querySelector('meta[http-equiv="Content-Security-Policy"]')),
      hasDrawer: Boolean(document.querySelector("details#more-tools")),
    };
  });
  assert.equal(layoutCheck.activeFile, "00_hello.prpl", "Default beginner starter must be 00_hello.prpl");
  assert.ok(layoutCheck.hasCsp, "Browser IDE must enforce strict CSP meta");
  assert.ok(layoutCheck.hasDrawer, "Advanced tools must live in expandable Tools & Options drawer");
  assert.ok(
    layoutCheck.botBottom <= layoutCheck.innerHeight + 2 && layoutCheck.botHeight >= 150,
    `Terminal must stay inside 720p viewport: ${JSON.stringify(layoutCheck)}`,
  );
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => document.querySelector("#output")?.textContent.includes("orders=3 first_total="));
  console.log("PASS 3/10: Browser IDE booted with 00_hello.prpl starter, strict CSP, drawer, and 720p viewport");

  // 4. Verify XSS sanitizer AND browser CSP block hostile <script>, onerror, and javascript: hrefs
  expectCspTestBlock = true;
  const xssCheck = await page.evaluate(() => {
    const doc = new DOMParser().parseFromString(
      '<img src="data:image/gif;base64,R0lGODlhAQABAAD/ACwAAAAAAQABAAACADs=" onerror="window.__XSS_PWN=1"><script>window.__XSS_PWN=2</script><a id="evil-a" href="javascript:alert(1)">bad</a><p>safe</p>',
      "text/html",
    );
    window.__PRPL_IDE__.sanitizeDomTree(doc.body);
    return {
      hasScript: doc.body.querySelectorAll("script").length,
      imgOnerror: doc.body.querySelector("img")?.getAttribute("onerror"),
      imgSrc: doc.body.querySelector("img")?.getAttribute("src"),
      linkHref: doc.body.querySelector("#evil-a")?.getAttribute("href"),
      safeText: doc.body.querySelector("p")?.textContent,
      pwned: Boolean(window.__XSS_PWN),
    };
  });
  expectCspTestBlock = false;
  assert.equal(xssCheck.hasScript, 0);
  assert.equal(xssCheck.imgOnerror, null);
  assert.equal(xssCheck.imgSrc, null);
  assert.equal(xssCheck.linkHref, null);
  assert.equal(xssCheck.safeText, "safe");
  assert.equal(xssCheck.pwned, false);
  assert.ok(sawCspBlock, "Browser CSP must actively block inline event handler attempts");
  console.log("PASS 4/10: DOM XSS sanitizer + active browser CSP enforcement verified");

  // 5. Run 01_adults.prpl + verify live dot-triggered Rust WASM LSP autocomplete
  await page.locator("#files li", { hasText: "01_adults.prpl" }).click();
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() => document.querySelector("#output")?.textContent.includes("adults_count=2 written=adults.jsonl"));
  const dotCompletions = await page.evaluate(() => {
    const { state } = window.__PRPL_IDE__;
    const uri = "file:///workspace/dot_test.prpl";
    state.lsp.didOpen(uri, "let arr = [1, 2, 3]\narr.");
    const listItems = state.lsp.request("textDocument/completion", {
      textDocument: { uri },
      position: { line: 1, character: 4 },
    });
    return (listItems || []).map((i) => i.label);
  });
  assert.ok(dotCompletions.includes("map") && dotCompletions.includes("slice") && dotCompletions.includes("len"));
  console.log("PASS 5/10: 01_adults.prpl ran & live Rust WASM LSP dot-completion verified");

  // 6. Verify 1 GB Streaming jq preset + live OTel Spans tab
  await page.selectOption("#project", "jq_streaming");
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("jq_streaming_hits=3"),
  );
  const otelCount = Number(await page.locator("#otel-count").textContent());
  assert.ok(otelCount >= 2, `Expected live OTel spans on jq_streaming, got ${otelCount}`);
  await page.click('#bottom .ptabs button[data-panel="otel"]');
  const otelText = await page.locator("#otel-view").textContent();
  assert.ok(otelText.includes("scan_ndjson_batch") || otelText.includes("bounded_14mb_pipeline"), `Expected @span names in OTel tab, got: ${otelText}`);
  console.log(`PASS 6/10: jq_streaming ran & live OTel Spans tab rendered ${otelCount} real spans`);

  // 7. Verify Prove button on 12_prove_smt.prpl AND web_multi_session
  await page.selectOption("#project", "examples");
  await page.locator("#files li", { hasText: "12_prove_smt.prpl" }).click();
  await page.click('#toolbar button[data-cmd="prove"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("BOUNDED_PASS clamp_unit"),
  );
  await page.selectOption("#project", "web_multi_session");
  await page.click('#toolbar button[data-cmd="prove"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("3 bounded pass (0 proved), 0 failed"),
  );
  console.log("PASS 7/10: Prove button verified 12_prove_smt.prpl and web_multi_session in browser WASM");

  // 8. Browser WASM-JIT (prpl-backend-wasm-lite -> WebAssembly.compile)
  await page.selectOption("#project", "wasm_jit");
  await page.selectOption("#engine", "jit");
  await page.click('#toolbar button[data-cmd="run"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("fib_fast(40) =  102334155"),
  );
  await page.click('#bottom .ptabs button[data-panel="wat"]');
  const watText = await page.locator("#wat-view").textContent();
  assert.ok(watText.includes("(module ;; prpl-backend-wasm-lite"));
  console.log("PASS 8/10: Browser WASM-JIT compiled & executed fib_fast(40)=102334155 live via WebAssembly.compile");

  // 9. Expand Tools & Options drawer: verify Fix, Coverage, Mutate, AST
  await page.selectOption("#engine", "vm");
  await page.selectOption("#project", "shop");
  await page.click("details#more-tools summary");
  await page.click('#tools-drawer button[data-cmd="test"][data-coverage="1"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("6 passed, 0 failed"),
  );
  await page.click('#tools-drawer button[data-cmd="mutate"]');
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("mutation score:"),
  );
  await page.click('#tools-drawer button[data-cmd="ast"]');
  await page.waitForFunction(() => document.querySelector("#ast")?.textContent.includes('"invoice_total"'));
  await page.click("details#more-tools summary");
  console.log("PASS 9/10: Tools & Options drawer (Coverage, Mutate, AST) verified");

  await verifyExampleRuns(page);
  // 10. Book "Try in Editor" invokes `test` cleanly (zero `(no output)`) + `#code=` URL hash works!
  const tryBtns = await verifyBookJourneys(browser, baseUrl);

  // Also test `#code=` URL deep-link directly
  const b64 = Buffer.from("print(`deeplink_ok=123`)\n").toString("base64url");
  await page.goto(`${baseUrl}/ide/index.html#code=${b64}`, { waitUntil: "networkidle" });
  await page.waitForFunction(() =>
    document.querySelector("#output")?.textContent.includes("deeplink_ok=123"),
  );

  // 11. Verify live PRPL-in-WASM interactive pages (Design System, PRPL Pulse, OpenTUI+Rune)
  await page.goto(`${baseUrl}/design-system.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(
    () => (document.querySelector("#ds-target-preview")?.textContent || "").includes("Climate Control"),
    { timeout: 15000 },
  );
  assert.ok(await page.locator("#ds-target-preview span").count() >= 15, "Design System must render TrueColor ANSI spans");
  await page.locator("#ds-temp").press("ArrowRight");
  assert.match(await page.textContent("#ds-target-preview"), /22 °C/);
  assert.match(await page.textContent("#ds-binding"), /@layer tokens/);
  await page.selectOption("#ds-source", "desktop");
  assert.match(await page.textContent("#ds-binding"), /target-c: 22;/);

  await page.goto(`${baseUrl}/pulse.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(
    () => (document.querySelector("#pulse-tui-view")?.textContent || "").includes("PRPL Pulse"),
    { timeout: 15000 },
  );
  assert.ok(await page.locator("#pulse-tui-view span").count() >= 15, "Pulse must render TrueColor ANSI spans");
  await page.keyboard.press(" ");
  await page.waitForFunction(() => (document.querySelector("#pulse-semantics")?.textContent || "").includes('"paused": true'));

  await page.goto(`${baseUrl}/opentui-rune.html`, { waitUntil: "networkidle" });
  await page.waitForFunction(
    () => (document.querySelector("#otui-tui-view")?.textContent || "").includes("OpenTUI + Rune"),
    { timeout: 15000 },
  );
  assert.ok(await page.locator("#otui-tui-view span").count() >= 15, "OpenTUI+Rune must render TrueColor ANSI spans");
  await page.keyboard.press("2");
  await page.waitForFunction(() => (document.querySelector("#otui-tui-view")?.textContent || "").includes("Unified Diff"));
  console.log(`PASS 10/10: Book Try-in-Editor (${tryBtns} buttons, 0 "(no output)"), #code= deep-link, and 3 live WASM studios verified`);

  assert.deepEqual(errors, [], `Unexpected browser errors:\n${errors.join("\n")}`);
  console.log("\n=== ALL 10 REAL CHROME PLAYWRIGHT E2E STEPS PASSED (0 console/page errors) ===");
} finally {
  await browser.close();
  server.close();
}

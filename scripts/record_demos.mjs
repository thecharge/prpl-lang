#!/usr/bin/env node
// Deterministic Playwright + Chromium VP9 .webm interactive demo recorder for PRPL v1.0.0-alpha.4.
import fs from "node:fs";
import { tmpdir } from "node:os";
import http from "node:http";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const { chromium } = require("../web/node_modules/playwright-core");

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");
const SITE_DIR = path.join(ROOT, "site");
const DEMOS_DIR = path.join(ROOT, "demos");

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

function startServer(rootDir) {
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

async function recordScenario(browser, name, fn) {
  const tmpDir = fs.mkdtempSync(path.join(tmpdir(), "prpl_demo_vid_"));
  try {
    await recordInDirectory(browser, name, fn, tmpDir);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

async function recordInDirectory(browser, name, fn, tmpDir) {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 720 },
    recordVideo: { dir: tmpDir, size: { width: 1280, height: 720 } },
  });
  const page = await context.newPage();
  const posterPath = path.join(DEMOS_DIR, `${name}.png`);
  try {
    await fn(page, posterPath);
  } finally {
    const video = page.video();
    await context.close();
    if (video) {
      const src = await video.path();
      const dst = path.join(DEMOS_DIR, `${name}.webm`);
      fs.copyFileSync(src, dst);
      const kb = (fs.statSync(dst).size / 1024).toFixed(1);
      console.log(`Recorded ${dst} (${kb} KiB) + poster ${posterPath}`);
    }
  }
}

async function main() {
  fs.mkdirSync(DEMOS_DIR, { recursive: true });
  const { server, baseUrl } = await startServer(SITE_DIR);
  const chromePath = "/usr/bin/google-chrome";
  const browser = await chromium.launch({
    headless: true,
    executablePath: fs.existsSync(chromePath) ? chromePath : undefined,
    args: ["--no-sandbox", "--disable-gpu"],
  });

  try {
    // 1. Docs Portal + Mermaid + Live Search + Guides
    await recordScenario(browser, "01_docs_portal", async (page, poster) => {
      await page.goto(`${baseUrl}/index.html`, { waitUntil: "networkidle" });
      await page.waitForTimeout(900);
      await page.screenshot({ path: poster });
      await page.fill("#doc-search-input", "mcu");
      await page.waitForTimeout(700);
      await page.click("#doc-search-results a.search-hit");
      await page.waitForLoadState("networkidle");
      await page.waitForTimeout(900);
      await page.goto(`${baseUrl}/guides/language-comparison.html`, { waitUntil: "networkidle" });
      await page.waitForTimeout(900);
    });

    // 2. Browser WASM-JIT IDE + Live LSP + OTel Spans
    await recordScenario(browser, "02_browser_ide", async (page, poster) => {
      await page.goto(`${baseUrl}/ide/index.html`, { waitUntil: "networkidle" });
      await page.waitForSelector("#wasm-status.pill.on", { timeout: 25000 });
      await page.waitForTimeout(700);
      await page.click('button[data-cmd="run"]');
      await page.waitForTimeout(900);
      await page.screenshot({ path: poster });
      await page.selectOption("#project", "wasm_jit");
      await page.waitForTimeout(600);
      await page.click('button[data-cmd="run"]');
      await page.waitForTimeout(1000);
      await page.click('button[data-panel="wat"]');
      await page.waitForTimeout(800);
      await page.selectOption("#project", "jq_streaming");
      await page.waitForTimeout(500);
      await page.click('button[data-cmd="run"]');
      await page.waitForTimeout(900);
      await page.click('button[data-panel="otel"]');
      await page.waitForTimeout(900);
    });

    // 3. 1.00 GiB Streaming JSON Benchmark & 2-Container OTel Explorer
    await recordScenario(browser, "03_benchmarks_otel", async (page, poster) => {
      await page.goto(`${baseUrl}/benchmarks.html`, { waitUntil: "networkidle" });
      await page.waitForSelector("#bench-kpis .kpi-card", { timeout: 15000 });
      await page.waitForTimeout(800);
      await page.screenshot({ path: poster });
      await page.locator("#watermark-timeline").scrollIntoViewIfNeeded();
      await page.waitForTimeout(600);
      await page.click("#timeline-play");
      await page.waitForTimeout(1400);
      await page.locator("#distributed-otel").scrollIntoViewIfNeeded();
      await page.waitForTimeout(700);
      const rows = page.locator("#otel-waterfall .wf-row");
      if ((await rows.count()) > 1) {
        await rows.nth(1).click();
        await page.waitForTimeout(800);
      }
    });

    // 4. prpl-grep vs ripgrep Interactive Charts + Live Browser IDE Regex NFA Demo
    await recordScenario(browser, "04_prpl_grep_vs_rg", async (page, poster) => {
      await page.goto(`${baseUrl}/benchmarks.html#prpl-grep-vs-ripgrep`, { waitUntil: "networkidle" });
      await page.waitForSelector("#grep-kpis .kpi-card", { timeout: 15000 });
      await page.locator("#prpl-grep-vs-ripgrep").scrollIntoViewIfNeeded();
      await page.waitForTimeout(900);
      await page.screenshot({ path: poster });
      const gRows = page.locator("#grep-otel-waterfall .wf-row");
      if ((await gRows.count()) > 1) {
        await gRows.nth(1).click();
        await page.waitForTimeout(700);
      }
      await page.goto(`${baseUrl}/ide/index.html#example=prpl_grep`, { waitUntil: "networkidle" });
      await page.waitForSelector("#wasm-status.pill.on", { timeout: 25000 });
      await page.waitForTimeout(600);
      await page.click('button[data-cmd="run"]');
      await page.waitForTimeout(1000);
      await page.click('button[data-panel="otel"]');
      await page.waitForTimeout(900);
    });

    // 5. All 23 GoF Patterns, prpl-jq Tests, and Cluster/OTel Topology + Pino std/log
    await recordScenario(browser, "05_patterns_cluster_jq", async (page, poster) => {
      await page.goto(`${baseUrl}/guides/design-patterns.html`, { waitUntil: "networkidle" });
      await page.waitForTimeout(800);
      await page.goto(`${baseUrl}/ide/index.html`, { waitUntil: "networkidle" });
      await page.waitForSelector("#wasm-status.pill.on", { timeout: 25000 });
      await page.selectOption("#project", "patterns_creational");
      await page.waitForTimeout(500);
      await page.click('button[data-cmd="test"]');
      await page.waitForTimeout(900);
      await page.selectOption("#project", "prpl_jq");
      await page.waitForTimeout(500);
      await page.click('button[data-cmd="test"]');
      await page.waitForTimeout(900);
      await page.selectOption("#project", "cluster_pipeline");
      await page.waitForTimeout(500);
      await page.click('button[data-cmd="run"]');
      await page.waitForTimeout(900);
      await page.click('button[data-panel="otel"]');
      await page.waitForTimeout(1000);
      await page.screenshot({ path: poster });
    });
  } finally {
    await browser.close();
    server.close();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});

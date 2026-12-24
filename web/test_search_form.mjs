import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { preview } from "./preview_server.mjs";

const cli = process.argv[2];
const main = "tests/language/http_fields/main.prpl";
const source = await readFile(main, "utf8");
const manifest = await readFile("tests/language/http_fields/pkg.toml", "utf8");
const folder = await mkdtemp(join(tmpdir(), "prpl-web-form-"));
const { browser, server, baseUrl } = await preview();

async function open(page, url, child) {
  for (let n = 0; n < 100; n++) {
    try {
      return await page.goto(url);
    } catch (error) {
      if (!error.message.includes("ERR_CONNECTION_REFUSED") || child.exitCode !== null) throw error;
      await delay(30);
    }
  }
  throw Error("Listener did not start");
}

async function submit(page, limit, code, message) {
  await page.getByLabel("Page size").fill(limit);
  const response = page.waitForResponse(r => r.url().includes("/search?"));
  await page.getByRole("button", {name: "Search"}).click();
  const reply = await response;
  assert.equal(reply.status(), code);
  const query = new URL(reply.url()).searchParams;
  assert.equal(query.get("name"), "Eve + Я");
  assert.equal(query.get("limit"), limit);
  await page.locator("output").filter({hasText: message}).waitFor();
  assert.equal(await page.textContent("output"), message);
}

async function exercise(binary, args) {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const port = probe.address().port;
  await new Promise(resolve => probe.close(resolve));
  const child = spawn(binary, [...args, String(port), "3"]);
  const done = once(child, "exit");
  const page = await browser.newPage({viewport: {width: 390, height: 800}});
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.setDefaultTimeout(5000);
  try {
    const response = await open(page, "http://127.0.0.1:" + port, child);
    assert.equal(response.status(), 200);
    assert.match(response.headers()["content-type"], /^text\/html/);
    await submit(page, "101", 400, "400 · invalid query");
    await submit(page, "2", 200, "200 · Eve + Я · page size 2");
    await Promise.race([done, delay(3000, null, {ref:false})]);
    assert.equal(child.exitCode, 0);
    assert.deepEqual(errors, []);
  } finally {
    if (child.exitCode === null) child.kill();
    await page.close();
  }
}

try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const result = await page.evaluate(async ({source, manifest}) => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return bridge.runPrplVm(source, {level:2, args:["8097", "3"], files:{"pkg.toml":manifest}});
  }, {source, manifest});
  assert.equal(result.exit_code, 1, result.stderr);
  assert.match(result.stderr, /Cannot listen/);
  const binary = join(folder, "search");
  execFileSync(cli, ["build", main, "-o", binary]);
  await exercise(binary, []);
  await exercise(cli, ["run", "--vm", main, "--"]);
  console.log("The browser VM refused a listener. Chromium rendered 400 and 200 with both native and local VM servers.");
} finally {
  await browser.close();
  server.close();
  await rm(folder, {recursive:true, force:true});
}

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const source = readFileSync(new URL("../tests/language/modules/iso.prpl", import.meta.url), "utf8");
const parts = readFileSync(new URL("../tests/language/iso_parts.prpl", import.meta.url), "utf8");
const clock = readFileSync(new URL("../tests/language/time_boundaries.prpl", import.meta.url), "utf8");
const local = readFileSync(new URL("../tests/language/temporal.prpl", import.meta.url), "utf8");
const expected = (program) => program.split("\n").filter((line) => line.startsWith("// expect: "))
  .map((line) => line.slice(11)).join("\n") + "\n";
const { browser, server, baseUrl } = await preview();

try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const [rejected, replay, parsed, dates, zones] = await page.evaluate(async ([program, structured, time, civil]) => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return [
      bridge.runPrplTool("check", program.replace("CountryCode.BG", "CountryCode.ZZ"), { level: 2 }),
      bridge.runPrplVm(program, { level: 2 }),
      bridge.runPrplVm(structured, { level: 2 }),
      bridge.runPrplVm(time, { level: 2 }),
      bridge.runPrplVm(civil, { level: 2 }),
    ];
  }, [source, parts, clock, local]);
  assert.equal(rejected.exit_code, 3);
  assert.match(JSON.stringify(rejected.diagnostics), /E002/);
  assert.equal(replay.exit_code, 0, replay.stderr);
  assert.equal(replay.stdout, expected(source));
  assert.equal(parsed.exit_code, 0, parsed.stderr);
  assert.equal(parsed.stdout, expected(parts));
  assert.equal(dates.exit_code, 0, dates.stderr);
  assert.equal(dates.stdout, expected(clock));
  assert.equal(zones.exit_code, 0, zones.stderr);
  assert.equal(zones.stdout, expected(local));
  const sample = await page.evaluate(async () => {
    const bridge = await import("./wasm-bridge.js");
    const program = "use `std/time`\nlet reading = time.sample()\n" +
      "print(reading.source, reading.quality, reading.attempts)\n" +
      "print(reading.host_ms, reading.epoch_ms)\nprint(reading.reason)\n";
    const files = { "pkg.toml": "[capabilities]\nnet = true\n[ntp]\nhost = '127.0.0.1'\n" };
    const before = Date.now();
    const result = bridge.runPrplVm(program, { level: 2, files });
    return { before, result, after: Date.now() };
  });
  assert.equal(sample.result.exit_code, 0, sample.result.stderr);
  const [status, stamps, reason] = sample.result.stdout.split("\n");
  assert.equal(status, "host fallback 0");
  const [host, selected] = stamps.split(" ").map(Number);
  assert.equal(host, selected);
  assert.ok(host >= sample.before && host <= sample.after);
  assert.equal(reason, "network time is unavailable on this target");
  console.log("Chromium checked unknown codes, both std/iso fixtures and UTC and zoned time fixtures.");
} finally {
  await browser.close();
  server.close();
}

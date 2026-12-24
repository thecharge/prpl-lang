import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const fixture = file => readFileSync(new URL("../tests/language/" + file, import.meta.url), "utf8");
const invalid = Object.entries(JSON.parse(fixture("fft.json"))).flatMap(([code, exprs]) =>
  exprs.map(expr => ({code, source: "use `std/fft`\nuse `std/math`\nprint(" + expr + ")\n"})));
const sizes = [1, 2, 3, 4, 5, 6, 9, 16, 29, 64, 97, 257, 1024, 1440];

function check(n, lines) {
  const [r, i, backR, backI, hr, hi, back] = lines;
  const a = Array.from({length: n}, (_, j) => ((17 * j + 1) % 31 - 15) / 8);
  const b = Array.from({length: n}, (_, j) => ((23 * j + 3) % 13 - 6) / 4);
  const m = Math.floor(n / 2) + 1;
  assert.deepEqual(lines.map(v => v.length), [n, n, n, n, m, m, n]);
  for (let k = 0; k < n; k++) {
    assert.ok(Math.hypot(backR[k] - a[k], backI[k] - b[k]) <= 2e-10);
    assert.ok(Math.abs(back[k] - a[k]) <= 2e-10);
    let real = 0, imag = 0, first = 0, second = 0;
    for (let j = 0; j < n; j++) {
      const t = -2 * Math.PI * ((k * j) % n) / n;
      const c = Math.cos(t), s = Math.sin(t);
      real += a[j] * c - b[j] * s;
      imag += a[j] * s + b[j] * c;
      first += a[j] * c;
      second += a[j] * s;
    }
    assert.ok(Math.hypot(real - r[k], imag - i[k]) < 2e-10);
    if (k < m) assert.ok(Math.hypot(first - hr[k], second - hi[k]) < 2e-10);
  }
  assert.equal(hi[0], 0);
  if (!(n % 2)) assert.equal(hi[m - 1], 0);
}

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const results = await page.evaluate(async programs => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    return programs.map(code => bridge.runPrplVm(code, {level: 2}));
  }, [...invalid.map(t => t.source), fixture("fft.prpl")]);
  for (const [i, {code}] of invalid.entries()) {
    assert.notEqual(results[i].exit_code, 0);
    assert.equal(results[i].stdout, "");
    assert.match(results[i].stderr, new RegExp(code + ".*line 3"));
  }
  const last = results.at(-1);
  assert.equal(last.exit_code, 0, last.stderr);
  const lines = last.stdout.trim().split("\n").map(line => JSON.parse(line));
  assert.equal(lines.length, 7 * sizes.length);
  sizes.forEach((n, k) => check(n, lines.slice(7 * k, 7 * k + 7)));
  console.log("Chromium verified", invalid.length, "FFT diagnostics and", sizes.length, "direct DFT comparisons.");
} finally {
  await browser.close();
  server.close();
}

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { preview } from "./preview_server.mjs";

const rows = readFileSync(new URL("../tests/language/math/scalar.txt", import.meta.url), "utf8")
  .trim().split("\n").map(line => line.split(" "));

function decode(bits) {
  const b = Buffer.from(bits, "hex");
  return b.length === 4 ? b.readFloatBE() : b.readDoubleBE();
}

// Pass the exact significand and exponent separately, including subnormal inputs.
function literal(bits) {
  const n = decode(bits);
  if (Number.isNaN(n)) return "math.sqrt(-1.0)";
  if (!Number.isFinite(n)) return (n < 0 ? "" : "-") + "math.log(0.0)";
  if (n === 0) return Object.is(n, -0) ? "-0.0" : "0.0";
  if (Number.isSafeInteger(n)) return n + ".0";
  const exponent = Math.max(-1074, Math.floor(Math.log2(Math.abs(n))) - 52);
  const fraction = n / 2 ** exponent;
  assert.equal(fraction * 2 ** exponent, n);
  return `math.ldexp(${fraction}.0, ${exponent})`;
}

function program(batch) {
  const lines = ["use `std/math`"];
  batch.forEach(([name, width, , , , ...input], i) => {
    const args = input.map((v, j) => name === "ldexp" && j === 1 ? decode(v) : literal(v));
    const method = name + (width === "32" ? "_f32" : "");
    const split = name === "frexp";
    const value = "r" + i + (split ? ".fraction" : "");
    lines.push(`let r${i} = math.${method}(${args.join(", ")})`);
    // VM output canonicalizes signed zero. Read its sign before formatting.
    lines.push(`print(${value}, math.copysign(1.0, ${value}), ${split ? "r" + i + ".exponent" : 0})`);
  });
  return lines.join("\n") + "\n";
}

function check(row, output) {
  const [, width, budget, bits, power] = row;
  const [value, sign, exponent] = output.split(" ");
  const actual = value === "inf" ? Infinity : value === "-inf" ? -Infinity : Number(value);
  const expected = decode(bits);
  assert.equal(exponent, power, row.join(" "));
  if (Number.isNaN(expected)) return assert.equal(value, "NaN");
  assert.equal(Number(sign), Object.is(expected, -0) || expected < 0 ? -1 : 1, row.join(" "));
  if (!Number.isFinite(expected) || expected === 0) return assert.ok(actual === expected);
  assert.ok(Number.isFinite(actual) && actual !== 0);
  const bytes = Buffer.alloc(+width / 8);
  if (width === "32") {
    assert.equal(Math.fround(actual), actual);
    bytes.writeFloatBE(actual);
  } else bytes.writeDoubleBE(actual);
  const delta = BigInt("0x" + bytes.toString("hex")) - BigInt("0x" + bits);
  assert.ok(delta >= -BigInt(budget) && delta <= BigInt(budget), row.join(" ") + " got " + output);
}

function checkCli(compiler, flags, name) {
  const work = mkdtempSync(join(tmpdir(), "prpl-math-"));
  try {
    const source = join(work, "scalar.prpl");
    const errors = [];
    for (let i = 0; i < rows.length; i += 408) {
      const batch = rows.slice(i, i + 408);
      writeFileSync(source, program(batch));
      const output = execFileSync(compiler, ["run", "--level", "2", ...flags, source],
        { encoding: "utf8", timeout: 180000 });
      const lines = output.trim().split("\n");
      assert.equal(lines.length, batch.length);
      batch.forEach((row, j) => {
        try {
          check(row, lines[j]);
        } catch (error) {
          errors.push(error.message);
        }
      });
    }
    assert.equal(errors.length, 0, errors.join("\n"));
    console.log(`${name} passed ${rows.length} binary32/64 scalar cases.`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[2]) {
  checkCli(process.argv[2], ["--vm"], "Linux VM");
  checkCli(process.argv[2], ["--backend", "c11"], "Linux C11");
  checkCli(process.argv[2], ["--backend", "c11", "--optimize"], "Linux optimized C11");
  checkCli(process.argv[2], ["--backend", "llvm"], "Linux LLVM");
}

const { browser, server, baseUrl } = await preview();
try {
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const imports = await page.evaluate(async () => {
    const bridge = await import("./wasm-bridge.js");
    await bridge.initPrplWasm();
    const module = await WebAssembly.compileStreaming(fetch("./pkg/prpl_wasm_web_bg.wasm"));
    return WebAssembly.Module.imports(module).map(item => item.name);
  });
  assert.deepEqual(imports.filter(s => /(?:^|_)(?:sqrt|sin|tan|cos|log|pow|exp|fma)(?:_|$)/.test(s)), []);
  assert.equal(rows.length, 816);
  for (let i = 0; i < rows.length; i += 16) {
    const batch = rows.slice(i, i + 16);
    const result = await page.evaluate(async source =>
      (await import("./wasm-bridge.js")).runPrplVm(source, { level: 2 }), program(batch));
    assert.equal(result.exit_code, 0, result.stderr);
    const lines = result.stdout.trim().split("\n");
    assert.equal(lines.length, batch.length);
    batch.forEach((row, j) => check(row, lines[j]));
  }
  console.log(`Chromium ${browser.version()} passed ${rows.length} binary32/64 scalar cases on the WASM VM.`);
} finally {
  await browser.close();
  server.close();
}

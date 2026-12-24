import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { preview } from "./preview_server.mjs";

const work = mkdtempSync(join(tmpdir(), "prpl-webmath-"));
const source = "tests/language/math/";
const operations = ["abs", "copysign", "floor", "ceil", "trunc", "round_even", "nextafter", "sqrt"];
const scalar = readFileSync(source + "scalar.txt", "utf8").trim().split("\n").map(row => row.split(" "));
const words = new Uint32Array(1);
const values = new Float32Array(words.buffer);
function decode(bits) { words[0] = bits; return values[0]; }
function encode(number) { values[0] = number; return words[0]; }

function next(a, b) {
  const x = decode(a), y = decode(b);
  if (Number.isNaN(x) || Number.isNaN(y)) return encode(NaN);
  if (x === y) return b;
  if (x === 0) return y < 0 ? 0x80000001 : 1;
  return (a + ((x < y) === (x > 0) ? 1 : -1)) >>> 0;
}

function reference(op, a, b) {
  const x = decode(a);
  if (op === "nextafter") return next(a, b);
  if (op === "copysign") return encode(b >= 2 ** 31 ? -Math.abs(x) : Math.abs(x));
  if (op === "round_even") {
    const near = Math.round(x);
    return encode(near - x === 0.5 && near % 2 !== 0 ? near - 1 : near);
  }
  return encode(Math[op](x));
}

function corpus(op) {
  const inputs = scalar.filter(row => row[0] === op && row[1] === "32")
    .map(([, , , expected, , x, y]) => [parseInt(x, 16), parseInt(y ?? "0", 16), parseInt(expected, 16)]);
  const frozen = inputs.length;
  assert.ok(frozen > 0);
  const special = [-0, 0, -0.5, 0.5, -1.5, 1.5, 2.5, 3.5, 2 ** 23 - 0.5, 2 ** -149, 2 ** -126,
    -(2 ** -149), Infinity, -Infinity, NaN].map(encode);
  let seed = 8917;
  const word = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0);
  const append = (a, b) => inputs.push([a, b, reference(op, a, b)]);
  for (const a of special) for (const b of special) append(a, b);
  while (inputs.length < 8193) append(word(), word());
  return { inputs, frozen };
}

function compile(cli) {
  const args = ["build", "--level", "3", "--backend", "gpu"];
  for (const format of ["hip", "ptx", "spv"]) {
    const result = spawnSync(cli, [...args, source + "webgpu.prpl", "-o", join(work, "test." + format)], { encoding: "utf8" });
    assert.equal(result.status, 3);
    assert.match(result.stderr, /E022.*WebGPU.*wgsl.*line 5/);
  }
  const bad = join(work, "bad.prpl");
  const valid = readFileSync(source + "webgpu.prpl", "utf8");
  for (const change of ["math.abs(x[i])", "math.abs_f32(x[i+1])"]) {
    writeFileSync(bad, valid.replace("math.abs_f32(x[i])", change));
    const result = spawnSync(cli, [...args, bad, "-o", join(work, "bad.wgsl")], { encoding: "utf8" });
    assert.equal(result.status, 3);
    assert.match(result.stderr, /E022/);
  }
  for (const suffix of ["", "1", "2"]) {
    execFileSync(cli, [...args, source + "webgpu" + suffix + ".prpl", "-o", join(work, "test.wgsl")]);
  }
}

async function shader({ code, entryPoint, inputs }) {
  const device = window.compute;
  const module = device.createShaderModule({ code });
  const errors = (await module.getCompilationInfo()).messages.filter(m => m.type === "error");
  if (errors.length) throw Error(errors.map(e => e.message).join("\n"));
  const pipeline = await device.createComputePipelineAsync({ layout: "auto", compute: { module, entryPoint } });
  const bytes = 4 * (inputs.length + 64);
  const owned = [];
  function allocate(size, usage) {
    const buffer = device.createBuffer({ size, usage });
    owned.push(buffer);
    return buffer;
  }
  try {
    const usage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC;
    const pair = [allocate(bytes, usage), allocate(bytes, usage)];
    const read = allocate(2 * bytes, GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST);
    const entries = pair.map((buffer, binding) => {
      const data = new Uint32Array(bytes / 4).fill(0xdeadbeef);
      inputs.forEach((row, i) => { data[i] = row[binding]; });
      device.queue.writeBuffer(buffer, 0, data);
      return { binding, resource: { buffer, size: inputs.length * 4 } };
    });
    const group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries });
    const encoder = device.createCommandEncoder();
    const pass = encoder.beginComputePass();
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, group);
    pass.dispatchWorkgroups(Math.ceil(inputs.length / 64));
    pass.end();
    pair.forEach((buffer, i) => encoder.copyBufferToBuffer(buffer, 0, read, i * bytes, bytes));
    device.queue.submit([encoder.finish()]);
    await read.mapAsync(GPUMapMode.READ);
    const results = Array.from(new Uint32Array(read.getMappedRange()));
    read.unmap();
    return results;
  } finally {
    for (const b of owned) b.destroy();
  }
}

async function compare(page, op) {
  const { inputs, frozen } = corpus(op);
  const entryPoint = "map_" + op;
  const code = readFileSync(join(work, "test_" + entryPoint + ".wgsl"), "utf8");
  const out = await page.evaluate(shader, { code, entryPoint, inputs });
  const n = inputs.length + 64;
  assert.equal(out.length, n * 2);
  for (let i = 0; i < inputs.length; i++) {
    const [a, b, expected] = inputs[i];
    assert.equal(out[i], a);
    const actual = out[n + i];
    const label = [op, i, a.toString(16), b.toString(16)].join(" ");
    if (Number.isNaN(decode(expected))) assert.ok(Number.isNaN(decode(actual)), label);
    else assert.equal(actual, expected, label);
  }
  for (let i = inputs.length; i < n; i++) {
    assert.equal(out[i], 0xdeadbeef);
    assert.equal(out[n + i], 0xdeadbeef);
  }
  console.log(op, "binary32", inputs.length, "passed including", frozen, "frozen cases");
  return { op, count: inputs.length, frozen };
}

const { browser, server, baseUrl } = await preview({ softwareWebGpu: true });
try {
  compile(process.argv[2]);
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const adapter = await page.evaluate(async () => {
    const gpu = await navigator.gpu?.requestAdapter({ forceFallbackAdapter: true });
    if (!gpu?.info.isFallbackAdapter) throw Error("No WebGPU fallback adapter");
    window.compute = await gpu.requestDevice();
    return [gpu.info.vendor, gpu.info.architecture, gpu.info.description];
  });
  console.log("Chromium", browser.version(), "software WebGPU", adapter);
  const methods = [];
  for (const op of operations) methods.push(await compare(page, op));
  await page.evaluate(() => window.compute.destroy());
  if (process.argv[3] === "--report") {
    console.log(JSON.stringify({ chromium: browser.version(), adapter, methods, precision: "binary32", fallback: true }));
  }
} finally {
  await browser.close();
  server.close();
  rmSync(work, { recursive: true, force: true });
}

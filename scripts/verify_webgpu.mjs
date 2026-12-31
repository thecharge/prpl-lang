#!/usr/bin/env node
// Headless Chromium WebGPU (Dawn/SwiftShader) compute execution harness (`Task 9.1b`).
// Usage: node scripts/verify_webgpu.mjs --wgsl <shader.wgsl> --entry <name> --spec <json>

import fs from "node:fs";

function parseArgs(argv) {
  const opts = {};
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i].startsWith("--") && i + 1 < argv.length) {
      opts[argv[i].slice(2)] = argv[i + 1];
      i += 1;
    }
  }
  return opts;
}

async function runDispatch(wgsl, entry, spec) {
  let playwright;
  try {
    playwright = await import("playwright");
  } catch (err) {
    return {
      status: "skipped",
      reason: `playwright unavailable: ${err.message}`,
    };
  }
  const browser = await playwright.chromium.launch({
    headless: true,
    args: [
      "--enable-unsafe-webgpu",
      "--use-vulkan=swiftshader",
      "--use-webgpu-adapter=swiftshader",
      "--no-sandbox",
    ],
  });
  try {
    const page = await browser.newPage();
    const result = await page.evaluate(
      async ({ code, entryPoint, inputSpec }) => {
        if (!navigator.gpu) {
          return { status: "error", reason: "navigator.gpu unavailable" };
        }
        const adapter = await navigator.gpu.requestAdapter({ forceFallbackAdapter: true })
          || await navigator.gpu.requestAdapter();
        if (!adapter) {
          return { status: "error", reason: "no WebGPU adapter available" };
        }
        const device = await adapter.requestDevice();
        const module = device.createShaderModule({ code });
        const info = await module.getCompilationInfo();
        const errors = info.messages.filter((m) => m.type === "error");
        if (errors.length > 0) {
          return { status: "compile_error", errors: errors.map((e) => e.message) };
        }
        const pipeline = device.createComputePipeline({
          layout: "auto",
          compute: { module, entryPoint },
        });
        const entries = [];
        let binding = 0;
        if (typeof inputSpec.uniform_a === "number") {
          const uBuf = device.createBuffer({
            size: 16,
            usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
          });
          device.queue.writeBuffer(uBuf, 0, new Float32Array([inputSpec.uniform_a, 0, 0, 0]));
          entries.push({ binding, resource: { buffer: uBuf } });
          binding += 1;
        }
        const xData = new Float32Array(inputSpec.x);
        const yData = new Float32Array(inputSpec.y);
        const xBuf = device.createBuffer({
          size: Math.max(xData.byteLength, 4),
          usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
        });
        device.queue.writeBuffer(xBuf, 0, xData);
        entries.push({ binding, resource: { buffer: xBuf } });
        binding += 1;

        const yBuf = device.createBuffer({
          size: Math.max(yData.byteLength, 4),
          usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC,
        });
        device.queue.writeBuffer(yBuf, 0, yData);
        entries.push({ binding, resource: { buffer: yBuf } });

        const readBuf = device.createBuffer({
          size: Math.max(yData.byteLength, 4),
          usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
        });
        const bindGroup = device.createBindGroup({
          layout: pipeline.getBindGroupLayout(0),
          entries,
        });
        const enc = device.createCommandEncoder();
        const pass = enc.beginComputePass();
        pass.setPipeline(pipeline);
        pass.setBindGroup(0, bindGroup);
        pass.dispatchWorkgroups(Math.max(1, Math.ceil(yData.length / 64)));
        pass.end();
        enc.copyBufferToBuffer(yBuf, 0, readBuf, 0, yData.byteLength);
        device.queue.submit([enc.finish()]);
        await readBuf.mapAsync(GPUMapMode.READ);
        const out = Array.from(new Float32Array(readBuf.getMappedRange()));
        readBuf.unmap();
        return { status: "ok", output: out };
      },
      { code: wgsl, entryPoint: entry, inputSpec: spec },
    );
    return result;
  } finally {
    await browser.close();
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (!opts.wgsl || !opts.entry || !opts.spec) {
    console.error("Usage: verify_webgpu.mjs --wgsl <file> --entry <fn> --spec <json>");
    process.exit(2);
  }
  const wgsl = fs.readFileSync(opts.wgsl, "utf8");
  const spec = JSON.parse(opts.spec);
  const res = await runDispatch(wgsl, opts.entry, spec);
  console.log(JSON.stringify(res));
  if (res.status === "error" || res.status === "compile_error") {
    process.exit(1);
  }
}

main().catch((err) => {
  console.error(JSON.stringify({ status: "error", reason: String(err) }));
  process.exit(1);
});

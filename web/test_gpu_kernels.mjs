import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { preview } from "./preview_server.mjs";

const work = mkdtempSync(join(tmpdir(), "prpl-webgpu-"));
const { browser, server, baseUrl } = await preview({ softwareWebGpu: true });
try {
  execFileSync(process.argv[2], ["build", "--level", "3", "--backend", "gpu",
    "examples/27_gpu_multi_kernel.prpl", "-o", join(work, "test.wgsl")]);
  const page = await browser.newPage();
  await page.goto(baseUrl + "/ide/");
  const adapter = await page.evaluate(async () => {
    const gpu = await navigator.gpu?.requestAdapter({ forceFallbackAdapter: true });
    if (!gpu) throw Error("No WebGPU fallback adapter");
    window.compute = await gpu.requestDevice();
    return [gpu.info.vendor, gpu.info.architecture, gpu.info.description, gpu.info.isFallbackAdapter];
  });
  assert.equal(adapter[3], true);
  console.log("WebGPU software adapter", adapter);

  for (const entry of ["saxpy", "vec_mul"]) {
    const code = readFileSync(join(work, "test_" + entry + ".wgsl"), "utf8");
    // The test chooses the buffers independently from the generated shader.
    for (const length of [0, 1, 63, 64, 65, 127, 128, 129]) {
      const result = await page.evaluate(async ({ code, entry, length }) => {
        const device = window.compute;
        device.pushErrorScope("validation");
        const shader = device.createShaderModule({ code });
        const pipeline = await device.createComputePipelineAsync({
          layout: "auto", compute: { module: shader, entryPoint: entry },
        });
        const allocated = [];
        const buffer = (size, usage) => {
          const b = device.createBuffer({ size, usage });
          allocated.push(b);
          return b;
        };
        try {
          // A full extra workgroup is visible in readback but outside each binding.
          const width = Math.max(1, length);
          const bytes = 4 * (width + 64);
          const storage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC;
          const x = buffer(bytes, storage);
          const y = buffer(bytes, storage);
          const read = buffer(bytes * 2, GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST);
          device.queue.writeBuffer(x, 0, Float32Array.from({ length: bytes / 4 }, (_, i) => i + 1));
          device.queue.writeBuffer(y, 0, Float32Array.from({ length: bytes / 4 }, (_, i) => i < length ? 4 - i : -711));
          const bindings = [];
          if (entry === "saxpy") {
            const scale = buffer(4, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
            device.queue.writeBuffer(scale, 0, new Float32Array([2.5]));
            bindings.push({ binding: 0, resource: { buffer: scale } });
          }
          for (const b of [x, y]) {
            bindings.push({ binding: bindings.length, resource: { buffer: b, size: width * 4 } });
          }
          const group = device.createBindGroup({ layout: pipeline.getBindGroupLayout(0), entries: bindings });
          const encoder = device.createCommandEncoder();
          const pass = encoder.beginComputePass();
          pass.setPipeline(pipeline);
          pass.setBindGroup(0, group);
          pass.dispatchWorkgroups(Math.ceil(length / 64));
          pass.end();
          encoder.copyBufferToBuffer(x, 0, read, 0, bytes);
          encoder.copyBufferToBuffer(y, 0, read, bytes, bytes);
          device.queue.submit([encoder.finish()]);
          const failure = await device.popErrorScope();
          if (failure) throw Error(failure.message);
          await read.mapAsync(GPUMapMode.READ);
          const values = Array.from(new Float32Array(read.getMappedRange()));
          read.unmap();
          return values;
        } finally {
          for (const b of allocated) b.destroy();
        }
      }, { code, entry, length });
      const cap = Math.max(1, length) + 64;
      assert.equal(result.length, cap * 2);
      for (let i = 0; i < cap; i++) {
        assert.equal(result[i], i + 1);
        const value = entry === "saxpy" ? 2.5 * (i + 1) + 4 - i : (4 - i) * (i + 1);
        assert.equal(result[i + cap], i < length ? value : -711, `${entry} n=${length} i=${i}`);
      }
    }
    console.log(entry, "8 lengths passed including zero dispatch, tail guards and input preservation");
  }
  await page.evaluate(() => window.compute.destroy());
} finally {
  await browser.close();
  server.close();
  rmSync(work, { recursive: true, force: true });
}

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { preview } from "./preview_server.mjs";

const { browser, server } = await preview();
try {
  const page = await browser.newPage();
  const inputs = process.argv.slice(2).map(file => [...readFileSync(file)]);
  assert.equal(inputs.length, 3);
  const report = await page.evaluate(async (sources) => {
    const hosts = [];
    for (const source of sources) {
      const { instance, module } = await WebAssembly.instantiate(new Uint8Array(source), {});
      const e = instance.exports;
      if (WebAssembly.Module.imports(module).length || e.prpl_main()) throw Error("program failed");
      const bytes = new Uint8Array(e.memory.buffer, e.prpl_stdout_ptr(), e.prpl_stdout_len());
      if (new TextDecoder().decode(bytes) !== "3820 658889\n") throw Error("incorrect PRPL program");
      if (!e.dot) continue;
      const base = e.memory.grow(6) * 65536;
      hosts.push({ call: e.dot, data: new Int8Array(e.memory.buffer), x: base+1, y: base+196611 });
    }
    if (hosts.length !== 2) throw Error("missing comparison kernel");
    function checkInputs() {
      const sizes = [...Array(130).keys(), 65535, 65536, 65537, 131071, 131072, 131073];
      for (let mode = 0; mode < 3; mode++) {
        let sum = 0, pos = 0;
        for (const n of sizes) {
          while (pos < n) {
            const a = mode ? (mode === 1 ? -128 : 127) : (pos * 37) % 256 - 128;
            const b = mode ? -128 : (pos * 79) % 256 - 128;
            for (const {data, x, y} of hosts) {
              data[x+pos] = a;
              data[y+pos] = b;
            }
            sum += a * b;
            ++pos;
          }
          for (const {call, x, y} of hosts) {
            if (call(x, y, BigInt(n)) !== BigInt(sum)) throw Error("mismatch at " + n);
          }
        }
      }
      return sizes.length * 3;
    }
    const cases = checkInputs();
    function measure({ call, x, y }, count, repetitions) {
      const expected = BigInt(count * -128 * 127);
      const n = BigInt(count);
      let value;
      const start = performance.now();
      for (let i = 0; i < repetitions; ++i) value = call(x, y, n);
      const elapsed = performance.now() - start;
      if (value !== expected || elapsed <= 0) throw Error("bad timing sample");
      return elapsed * 1e6 / repetitions;
    }
    const pairs = [];
    for (const n of [4096, 4097, 65537]) {
      const reps = Math.ceil(32e6 / n);
      for (const host of hosts) measure(host, n, reps);
      for (let i = 0; i < 10; ++i) {
        const first = Math.random() < 0.5 ? 0 : 1;
        const ns = [];
        for (const j of [first, 1-first]) ns[j] = measure(hosts[j], n, reps);
        pairs.push({ n, reps, first, ns });
      }
    }
    return { cases, threads: 1, pairs };
  }, inputs);
  assert.equal(report.cases, 408);
  assert.equal(report.pairs.length, 30);
  console.log(JSON.stringify({ chromium: browser.version(), ...report }));
} finally {
  await browser.close();
  server.close();
}

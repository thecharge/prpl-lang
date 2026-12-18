// Retain the complete last upload. Vary its final component and read it back in a new request.
import {server, send} from "./socket.mjs";
import {readFileSync} from "node:fs";
import assert from "node:assert/strict";

const row = "[" + Array(1536).fill("0.12500000000000").join(",") + "]";
const prefix = '{"batch":{"vectors":[' + Array(1023).fill(row).join(",") + "," + row.slice(0, -17);
function sample(pid) {
  const status = readFileSync("/proc/" + pid + "/status", "utf8");
  return Number(status.match(/VmRSS:\s+(\d+)/)[1]);
}
await server(process.argv.slice(2), async (port, pid) => {
  let first;
  const batch = {vectors:[[0.5, 0.25]]};
  const put = (samples, code) => send(port, "PUT", "/matrix", JSON.stringify({batch, samples}), code);
  await put([{vector:[1.25], label:""}], 400);
  await put([{vector:[1.25], label:"value", unused: {more:[1, 2]}}], 200);
  for (let i = 1; i <= 10; ++i) {
    const last = i / 16;
    const body = prefix + last.toFixed(14) + "]]}}";
    assert.equal(body.length, 26740759);
    let peak = sample(pid);
    const timer = setInterval(() => { peak = Math.max(peak, sample(pid)); }, 2);
    try {
      const result = await send(port, "PUT", "/matrix", body, 200);
      assert.deepEqual(result, {count:1024, width:1536, checksum:255.875 + last});
      const saved = await send(port, "GET", "/matrix", '{"batch":{"vectors":[]}}', 200);
      assert.deepEqual(saved, {count:1024, width:1536, last});
    } finally {
      clearInterval(timer);
    }
    const retained = sample(pid);
    peak = Math.max(peak, retained);
    console.log("Upload", i, "VmRSS KiB", {peak, retained});
    first ??= retained;
    assert.ok(peak < 45 * 1024);
    if (i === 10) assert.ok(Math.abs(retained - first) < first * 0.05);
  }
});

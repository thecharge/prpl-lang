import {server, send} from "./socket.mjs";
import {readFile} from "node:fs/promises";
import assert from "node:assert/strict";

function largeBatch() {
  const row = "[" + Array(1536).fill("0.12500000000000").join(",") + "]";
  return '{"batch":{"vectors":[' + Array(1024).fill(row).join(",") + ']}}';
}
async function check(port, pid) {
  const post = (body, status, framing) => send(port, "POST", "/ingest", body, status, framing);
  await send(port,"POST","/"+"x".repeat(2047),"",400);
  await send(port,"POST","/space here","",400);
  await send(port,"X".repeat(32),"/","",400);
  for (const [framing, status] of [
    ["Content-Length: 33554433", 413],
    ["Content-Length: 4\r\nContent-Length: 4", 400],
    ["Content-Length: 1x", 400],
    ["Transfer-Encoding: chunked", 400],
    ["Content-Length: 100", 400],
  ]) await post("", status, framing);
  for (const malformed of ['{"a":1,"a":2}', '{"batch":', '{"batch":{"vectors":[[1.0],[2.0,3.0]]}}']) {
    await post(malformed, 400);
  }
  await post(JSON.stringify({label:"x".repeat(262145)}),413);
  const small = '{"batch":{"vectors":[[0.5,0.5]]}}';
  assert.deepEqual(await post(small, 200), {rows:1, dimensions:2, checksum:1});
  const mixed = '{"batch":{"vectors":[[1.25,2,3.75],[1.0,0.5,2.0]]}}';
  assert.deepEqual(await post(mixed,200),{rows:2,dimensions:3,checksum:8});
  await post('{"batch":{"vectors":[[1.25,false,3.75]]}}',400);
  if (process.argv[2] === "--large") {
    const body = largeBatch();
    const peaks = [];
    const live = [];
    for (let trial = 0; trial < 3; trial++) {
      let peak = 0;
      const timer = setInterval(async () => {
        const sample = await readFile("/proc/" + pid + "/status","utf8");
        peak = Math.max(peak,Number(sample.match(/VmRSS:\s+(\d+)/)[1]));
      },2);
      try {
        assert.deepEqual(await post(body, 200), {rows:1024, dimensions:1536, checksum:256});
      } finally {
        clearInterval(timer);
      }
      assert.ok(peak > 0 && peak < 64*1024, "Live ingestion peak KiB: "+peak);
      console.log("Sampled ingestion peak KiB",peak);
      const stats = await readFile("/proc/" + pid + "/status", "utf8");
      live.push(Number(stats.match(/VmRSS:\s+(\d+)/)[1]));
      peaks.push(Number(stats.match(/VmHWM:\s+(\d+)/)[1]));
    }
    console.log("Live KiB after each request", live);
    assert.ok(live[2] < live[0] * 1.15, "Live request memory");
    console.log("Peak KiB after each request", peaks);
    assert.ok(peaks[2] < peaks[0] * 1.15, "Retained request memory");
    const status = await readFile("/proc/" + pid + "/status", "utf8");
    console.log("Typed upload", body.length, "bytes", status.match(/VmHWM:.+/)[0]);
  }
  assert.deepEqual(await post(small, 200), {rows:1, dimensions:2, checksum:1});
}
await server(process.argv.slice(process.argv[2] === "--large" ? 3 : 2), check);
console.log("HTTP rejection, typed validation and recovery passed.");
const command = process.argv.slice(process.argv[2] === "--large" ? 3 : 2);
await server([...command,"--tight"],async port => {
  const post = (body,status,header) => send(port,"POST","/ingest",body,status,header);
  await post("",413,"Content-Length: 1048577");
  await post(JSON.stringify({batch:{vectors:[Array(2000).fill(0.5)]}}),413);
  await post(JSON.stringify({batch:{vectors:[Array(2000).fill(0.5)]}}, null, 2),413);
  await post('{"batch":{"vectors":[[' + Array(2000).fill("5e-1").join(",") + ']]}}',413);
  const split = '{"label":"🌍\\u00df","batch":{"vectors":[[1.25e-1,0.875]]}}';
  assert.deepEqual(await post(split,200),{rows:1,dimensions:2,checksum:1});
});
console.log("Nested memory limits and one-byte windows passed.");

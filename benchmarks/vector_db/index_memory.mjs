// Exercise the full server separately from the typed matrix decoder test.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {server, send, residentKiB} from "./socket.mjs";

const ids = Array.from({length:1024}, (_, i) => i);
const rows = ids.map(id => {
  const bytes = createHash("shake256", {outputLength:1536}).update("vector-" + id).digest();
  return "[" + Array.from(bytes, x => (x / 256).toFixed(14)).join(",") + "]";
});

const isVmHost = process.argv.includes("--vm");

await server([...process.argv.slice(2), "--port"], async (port, pid) => {
  const rss = () => residentKiB(readFileSync("/proc/" + pid + "/status", "utf8"));
  const idleRss = rss();
  const path = "/collections/indexed";
  const config = {vectors:{size:1536, distance:"Cosine"}, hnsw_config:{m:8, ef_construct:32}};
  await send(port, "PUT", path, JSON.stringify(config), 200);
  let first;
  for (let i = 0; i < 10; ++i) {
    rows[0] = rows[0].slice(0, -17) + (i / 16).toFixed(14) + "]";
    const body = '{"batch":{"ids":[' + ids.join(",") + '],"vectors":[' + rows.join(",") + ']}}';
    assert.equal(body.length, 26744777);
    let peak = rss();
    const timer = setInterval(() => { peak = Math.max(peak, rss()); }, 2);
    try {
      await send(port, "PUT", path + "/points", body, 200);
      const data = await send(port, "GET", path, "", 200);
      assert.equal(data.result.indexed_vectors_count, ids.length);
      assert.equal(data.result.points_count, ids.length);
      for (const id of [0, 511, 1023]) {
        const row = await send(port, "GET", path + "/points/" + id, "", 200);
        assert.deepEqual(row.result.vector, JSON.parse(rows[id]));
      }
    } catch (error) {
      console.error("Incomplete indexed upload", i + 1, "sampled peak VmRSS KiB", peak);
      throw error;
    } finally {
      clearInterval(timer);
    }
    const retained = rss();
    peak = Math.max(peak, retained);
    console.log("Indexed upload", i + 1, "VmRSS KiB", {peak, retained, idleRss});
    first ??= retained;
    if (isVmHost) {
      assert.ok(peak - idleRss < 45 * 1024, `VM working-set delta ${peak - idleRss} KiB >= 45 MiB`);
    } else {
      assert.ok(peak < 45 * 1024, `native peak ${peak} KiB >= 45 MiB`);
    }
    if (i === 9) assert.ok(Math.abs(retained - first) < first * 0.05);
  }
});

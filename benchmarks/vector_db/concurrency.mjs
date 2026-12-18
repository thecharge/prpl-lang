// Saturate all HTTP workers while graph owners publish immutable batches.
import assert from "node:assert/strict";
import {server, send} from "./socket.mjs";

const log = await server([...process.argv.slice(2), "--port"], async port => {
  const request = async (method, path, body) => (await send(port, method,
    "/collections/flood" + path, body ? JSON.stringify(body) : "", 200)).result;
  const point = id => ({id, vector: [id, id % 3, id % 7, id % 11, 1]});
  await request("PUT", "", {vectors: {size: 5, distance: "Euclid"},
    hnsw_config: {m: 8, ef_construct: 32}});
  await request("PUT", "/points?wait=false", {points: [point(0)]});
  async function observe() {
    let count = 0;
    for (let i = 0; i < 16; ++i) {
      const info = await request("GET", "");
      assert.ok(info.points_count >= count);
      assert.ok(info.indexed_vectors_count <= info.points_count);
      count = info.points_count;
      const [hit] = await request("POST", "/points/search",
        {vector: point(0).vector, limit: 1, params: {exact: true}});
      assert.equal(hit.id, 0);
    }
  }
  async function upload(batch) {
    const points = Array.from({length: 32}, (_, i) => point(1 + batch * 32 + i));
    await request("PUT", batch % 2 ? "/points?wait=false" : "/points", {points});
  }
  await Promise.all([...Array.from({length: 32}, (_, i) => upload(i)),
    ...Array.from({length: 4}, observe)]);
  const deadline = Date.now() + 60000;
  for (;;) {
    const info = await request("GET", "");
    assert.equal(info.points_count, 1025);
    if (info.indexed_vectors_count === 1025) break;
    assert.ok(Date.now() < deadline, "index backlog stalled");
  }
  for (let i = 1; i <= 1024; i += 32)
    assert.equal((await request("GET", "/points/" + i)).id, i);
});
assert.doesNotMatch(log, /ThreadSanitizer/);
console.log("32 concurrent uploads, 64 paired reads and searches, 1025 indexed points.");

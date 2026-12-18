import {spawnSync} from "node:child_process";
import assert from "node:assert/strict";
import {mkdtemp, writeFile, rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {server, send} from "./socket.mjs";

const work = await mkdtemp(join(tmpdir(), "prpl-segments-"));
const config = join(work, "server.json");
const command = [...process.argv.slice(2), "--port"];
const options = port => [String(port), "--config", config];
try {
  for (const settings of [{segment_count:0}, {body_bytes:33554433}, {memory_bytes:0}, {rows_per_segment:65}, {queue_depth:0}, {queue_depth:9}]) {
    await writeFile(config, JSON.stringify(settings));
    const rejected = spawnSync(command[0], [...command.slice(1), ...options(0)],
      {timeout:5000, encoding:"utf8"});
    assert.equal(rejected.signal, null);
    assert.ok(rejected.status > 0);
    assert.match(rejected.stderr + rejected.stdout, /invalid server limits/);
  }
  for (const count of [1, 3, 4, 8]) {
    await writeFile(config, JSON.stringify({segment_count:count}));
    await server(command, async port => {
      const call = async (method, path, body) => (await send(port, method, "/collections/segments"+path,
        body ? JSON.stringify(body) : "", 200)).result;
      await call("PUT", "", {vectors:{size:5, distance:"Dot"}, hnsw_config:{m:4, ef_construct:8}});
      const points = Array.from({length:25}, (_, id) => ({id, vector:[id%5, 0, 0, 0, 1]}));
      await call("PUT", "/points", {points});
      assert.equal((await call("GET", "")).segments_count, count);
      const search = async () => (await call("POST", "/points/search", {
        vector:[1, 0, 0, 0, 0], limit:5, params:{hnsw_ef:64}
      })).map(hit => hit.id);
      assert.deepEqual(await search(), [4,9,14,19,24]);
      await call("POST", "/points/delete", {points:[9,19]});
      await call("PUT", "/points", {points:[{id:1, vector:[7,0,0,0,1]}]});
      assert.deepEqual(await search(), [1,4,14,24,3]);
    }, options);
  }
  console.log("Segment settings, global ties, deletion and replacement passed on 1, 3, 4 and 8 segments.");
} finally {
  await rm(work, {recursive:true, force:true});
}

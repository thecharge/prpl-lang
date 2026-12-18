// Fixed 5D regression workload. Rank all points independently of the server.
import {setTimeout as delay} from "node:timers/promises";
import {createHash} from "node:crypto";
import {readFile} from "node:fs/promises";
import assert from "node:assert/strict";
import {Agent, request} from "node:http";
import {server, send} from "./socket.mjs";

function vector(kind, index) {
  const digest = createHash("sha256").update(`5/${kind}/${index}`).digest();
  return Array.from({length:5}, (_, i) => digest.readInt32LE(i * 4) / 2147483648);
}

function nearest(points, query) {
  const scores = points.map(({id, vector}) => ({
    id, score:vector.reduce((sum, x, i) => sum + x * query[i], 0) / Math.hypot(...vector)
  }));
  return scores.sort((a, b) => b.score - a.score).slice(0, 10).map(row => row.id);
}

async function live(pid) {
  const stats = await readFile("/proc/" + pid + "/status", "utf8");
  return Number(stats.match(/VmRSS:\s+(\d+)/)[1]);
}

function persistent(agent, port, method, path, body) {
  return new Promise((resolve, reject) => {
    const req = request({host:"127.0.0.1", port, method, path, agent,
      headers:{"Content-Length":Buffer.byteLength(body)}}, async res => {
      try {
        assert.equal(res.statusCode, 200);
        let text = "";
        for await (const chunk of res) text += chunk;
        resolve(JSON.parse(text));
      } catch (error) {
        reject(error);
      }
    });
    req.on("error", reject);
    req.setTimeout(5000, () => req.destroy(new Error("request timed out")));
    req.end(body);
  });
}

const binary = process.argv.slice(2);
async function exercise(reuse) {
  const agent = new Agent({keepAlive:true, maxSockets:1});
  let connections = 0;
  agent.on("free", socket => {
    if (!socket.counted) {
      socket.counted = true;
      connections++;
    }
  });
  const transmit = reuse ? persistent.bind(null,agent) : send;
  const count = reuse ? 1000 : 200;
  await server([...binary, "--port"], async (port, pid) => {
    const workers = async () => (await readFile("/proc/" + pid + "/status","utf8")).match(/Threads:\s+(\d+)/)[1];
    const call = async (method, path, body) => {
      const response = await transmit(port, method, "/collections/a" + path, JSON.stringify(body), 200);
      assert.equal(response.status, "ok");
      return response.result;
    };
    await call("PUT", "", {vectors:{size:5, distance:"Cosine"},
      hnsw_config:{m:8, ef_construct:32, full_scan_threshold:10}});
    const points = Array.from({length:128}, (_, id) => ({id, vector:vector("point", id)}));
    await call("PUT", "/points?wait=false", {points});
    const deadline = Date.now()+60000;
    let info = await call("GET","",{});
    while (info.status !== "green") {
      assert.ok(Date.now()<deadline,"Incomplete index before live memory measurements");
      await delay(10);
      info = await call("GET","",{});
    }
    assert.equal(info.indexed_vectors_count,points.length);
    const queries = Array.from({length:32}, (_, i) => vector("query", i));
    const truth = queries.map(q => nearest(points, q));
    const before = await workers();
    let initial;
    for (let i = 0; i < count; i++) {
      const index = i % queries.length;
      const result = await call("POST", "/points/query", {
        query:{nearest:queries[index]}, limit:10, params:{exact:false, hnsw_ef:64}
      });
      assert.equal(result.points.length, 10);
      assert.deepEqual(new Set(result.points.map(row => row.id)), new Set(truth[index]));
      if (i === 49) initial = await live(pid);
    }
    const final = await live(pid);
    console.log(`128 x 5D, ${count} queries, Recall@10 = 1, VmRSS KiB`, {initial, final, delta:final - initial});
    assert.ok(final < 25 * 1024);
    assert.ok(final - initial < 2 * 1024);
    if (reuse) {
      assert.equal(connections, 1);
      assert.ok(Number(before) > 1);
      assert.equal(await workers(),before);
      console.log("Connections",connections,"threads before and after searches",before);
    }
  }).finally(() => agent.destroy());
}

await exercise(false);
await exercise(true);

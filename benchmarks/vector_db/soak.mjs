// Fixed cardinality keeps growth from new points separate from allocator retention.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {mkdir,mkdtemp,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {readFileSync} from "node:fs";
import {setTimeout as delay} from "node:timers/promises";
import {server, confirmListener} from "./socket.mjs";

const points = Array.from({length:2048},(_,id)=>{
  const bytes = createHash("sha256").update("soak/"+id).digest();
  return {id,vector:Array.from({length:7},(_,i)=>bytes.readInt32LE(i*4)/2147483648)};
});

const folder = await mkdtemp(join(tmpdir(),"prpl-soak-"));
const storage = join(folder,"data");
const secret = join(folder,"key");
const token = "private-test-key";
async function exercise(port,pid) {
  await confirmListener(pid,port);
  const base = "http://127.0.0.1:"+port+"/collections/soak";
  async function request(method,path,data) {
    const response = await fetch(base+path,{method,headers:{"api-key":token,"Content-Type":"application/json"},
      body:JSON.stringify(data),signal:AbortSignal.timeout(30000)});
    const reply = await response.json();
    assert.equal(response.status,200,JSON.stringify(reply.status));
    assert.equal(reply.status,"ok");
    return reply.result;
  }
  await request("PUT","",{vectors:{size:7,distance:"Cosine"},hnsw_config:{m:8,ef_construct:64}});
  for (let i=0;i<points.length;i+=512) {
    await request("PUT","/points",{points:points.slice(i,i+512)});
  }
  const start = performance.now();
  let searches = 0;
  let writes = 0;
  let running = true;
  let snapshots = 0;
  let updates = 0;
  function sample() {
    const status = readFileSync("/proc/"+pid+"/status","utf8");
    const rss = Number(status.match(/VmRSS:\s+(\d+)/)[1]);
    console.log("elapsed_s",Math.round((performance.now()-start)/1000),"queries",searches,"upserts",writes,"payloads",updates,"snapshots",snapshots,"VmRSS_KiB",rss);
    return rss;
  }
  async function search(worker) {
    for (let i=worker;i<5000;i+=16) {
      const row = points[(i+searches)%points.length];
      const hits = await request("POST","/points/search",{vector:row.vector,limit:10,params:{hnsw_ef:128}});
      assert.equal(hits.length,10);
      assert.equal(new Set(hits.map(hit=>hit.id)).size,10);
      assert.equal(hits[0].id,row.id);
      assert.ok(Math.abs(hits[0].score-1)<1e-6);
      searches++;
    }
  }
  async function update() {
    while (running) {
      const row = points[writes%points.length];
      const reply = await request("PUT","/points?wait=true",{points:[{...row,payload:{revision:writes+1}}]});
      assert.equal(reply.status,"completed");
      writes++;
      const changed = await request("POST","/points/payload?wait=true",{points:[row.id],payload:{revision:writes,updated:true}});
      assert.equal(changed.status,"completed");
      updates++;
      await delay(500);
    }
  }
  async function snapshot() {
    const meta = await request("POST","/snapshots",{});
    const route = "/snapshots/"+meta.name;
    const response = await fetch(base+route,{headers:{"api-key":token},signal:AbortSignal.timeout(30000)});
    assert.equal(response.status,200);
    const hash = createHash("sha256");
    for await (const chunk of response.body) hash.update(chunk);
    assert.equal(hash.digest("hex"),meta.checksum);
    assert.equal(await request("DELETE",route),true);
    snapshots++;
  }
  await snapshot();
  sample();
  const live = [];
  const clock = setInterval(()=>live.push(sample()),60000);
  const retained = [];
  try {
    let nextSnapshot = start+60000;
    while (performance.now()-start < 900000 || searches < 50000) {
      running = true;
      const writer = update().catch(error=>error);
      let result;
      try {
        const operations = Array.from({length:16},(_,i)=>search(i));
        if (performance.now() >= nextSnapshot) {
          operations.push(snapshot());
          nextSnapshot += 60000;
        }
        await Promise.all(operations);
      } finally {
        running = false;
        result = await writer;
      }
      if (result) throw result;
      retained.push(sample());
    }
  } finally {
    clearInterval(clock);
  }
  assert.ok(live.length>=15 && snapshots>=15 && searches>=50000);
  assert.equal(updates,writes);
  assert.ok(writes>=10);
  assert.equal((await request("GET","")).points_count,points.length);
  const last = points[(writes-1)%points.length];
  const hits = await request("POST","/points/search",{vector:last.vector,limit:1,with_payload:true});
  assert.equal(hits[0].payload.revision,writes);
  assert.equal(hits[0].payload.updated,true);
  assert.ok(retained.at(-1)<=retained[1]*1.05,"RSS grew over 5% after warmup");
  console.log("Mixed soak passed: 900 seconds, verified backups, payloads, upserts and searches.");
}
try {
  await mkdir(storage);
  await writeFile(secret,token,{mode:0o600});
  await writeFile(join(storage,"head"),"0");
  const args = port => [String(port),"--storage",storage,"--api-key-file",secret];
  await server([...process.argv.slice(2),"--port"],exercise,args);
} finally {
  await rm(folder,{recursive:true,force:true});
}

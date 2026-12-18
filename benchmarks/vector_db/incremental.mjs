import {server, send} from "./socket.mjs";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import assert from "node:assert/strict";

function point(id) {
  const bytes = createHash("sha256").update(String(id)).digest();
  return {id, vector:Array.from({length:7}, (_,i) => bytes.readInt32LE(i*4) / 2147483648)};
}

await server([...process.argv.slice(2),"--port"],async (port,pid) => {
  const base = "/collections/incremental";
  async function call(method,path,body,status=200) {
    const reply = await send(port,method,base+path,body ? JSON.stringify(body) : "",status);
    return reply.result;
  }
  await call("PUT","",{vectors:{size:7,distance:"Cosine"},hnsw_config:{m:8,ef_construct:32}});
  const rss = () => Number((readFileSync("/proc/"+pid+"/status","utf8")).match(/VmRSS:\s+(\d+)/)[1]);
  let peak = rss();
  const timer = setInterval(() => {peak = Math.max(peak,rss());},5);
  try {
    for (let batch=0;batch<3;batch++) {
      const points = Array.from({length:512},(_,i) => point(batch*512+i));
      await call("PUT","/points",{points});
      const count = (await call("GET","")).points_count;
      assert.equal(count,(batch+1)*512);
      const live = rss();
      peak = Math.max(peak,live);
      console.log("Indexed",count,"live KiB",live,"sampled peak KiB",peak);
    }
    const original = point(10);
    const query = {vector:original.vector,limit:10,with_payload:true,params:{hnsw_ef:128}};
    const rank = async () => (await call("POST","/points/search",query)).map(({id,score})=>[id,score]);
    const before = await rank();
    const repeated = Array.from({length:512},(_,i)=>point(i));
    await call("PUT","/points?wait=false",{points:repeated});
    assert.deepEqual(await rank(),before);
    assert.equal((await call("GET","")).points_count,1536);
    await call("PUT","/points",{points:[{...original,payload:{revision:1}}]});
    assert.equal((await call("GET","/points/10")).payload.revision,1);
    console.log("Repeated batch retained ranking and cardinality. A payload-only replacement was visible.");
    const replacement = {...point(5000),id:10,payload:{revision:2}};
    await call("PUT","/points",{points:[replacement,{id:5,vector:[1]}]},400);
    const nearest = vector => call("POST","/points/search",{vector,limit:10,with_payload:true,params:{hnsw_ef:128}});
    assert.equal((await nearest(point(10).vector))[0].id,10);
    await call("PUT","/points",{points:[replacement]});
    assert.equal((await call("GET","")).points_count,1536);
    const hits = await nearest(replacement.vector);
    assert.equal(hits[0].id,10);
    assert.equal(hits[0].payload.revision,2);
    assert.equal(new Set(hits.map(hit => hit.id)).size,10);
    assert.notEqual((await nearest(point(10).vector))[0].id,10);
    for (const id of [0,511,512,1023,1024,1535]) assert.equal((await nearest(point(id).vector))[0].id,id);
    console.log("Incremental search, replacement and rejected batch isolation passed.");
  } finally {
    clearInterval(timer);
  }
});

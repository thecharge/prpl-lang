// Assert visibility before and after the background worker publishes a complete graph.
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";
import {server,send} from "./socket.mjs";

const args = process.argv.slice(2);
const vm = args.includes("--vm");
const size = vm ? 24 : 512;
const points = Array.from({length:size}, (_,id)=>({
  id,vector:[id, id%3, id%5, id%7, id%11],payload:{batch:1}
}));
await server([...args,"--port"],async port=>{
  const call = async (method,path,data) => (await send(port,method,"/collections/work"+path,
    data ? JSON.stringify(data) : "",200)).result;
  await call("PUT","",{vectors:{size:5,distance:"Euclid"},hnsw_config:{m:8,ef_construct:32}});
  await call("PUT","/points?wait=false",{points});
  let info = await call("GET","");
  assert.equal(info.points_count,size);
  if (!vm) assert.equal(info.status,"yellow");
  const last = points.at(-1);
  const search = async vector => (await call("POST","/points/search",
    {vector,params:{hnsw_ef:128},limit:1}))[0];
  assert.equal((await search(last.vector)).id,last.id);
  const replacement = {...last,vector:[-0.8,0.2,0.1,0.1,0.2]};
  await call("PUT","/points?wait=false",{points:[replacement]});
  await call("PUT","/points?wait=false",{points:[replacement]});
  assert.equal((await call("GET","/points/"+last.id)).id,last.id);
  const timeout = Date.now()+60000;
  while (info.status !== "green") {
    assert.equal(info.status,"yellow");
    assert.ok(info.indexed_vectors_count < size);
    assert.ok(Date.now()<timeout,"index did not finish");
    await delay(10);
    const next = await call("GET","");
    assert.ok(next.indexed_vectors_count >= info.indexed_vectors_count);
    info = next;
  }
  assert.equal(info.indexed_vectors_count,size);
  assert.equal((await search(replacement.vector)).id,last.id);
  await call("PUT","/points?wait=false",{points:points.map(p=>({...p,id:p.id+size}))});
  await call("POST","/points/delete",{points:[size*2-1]});
  info=await call("GET","");
  assert.equal(info.points_count,2*size-1);
  assert.equal(info.indexed_vectors_count,2*size-1);
  console.log("Background indexing, query visibility, retry, replacement and deletion passed.",info.points_count);
});

// Restart from the durable point log while graph construction is still in flight.
if (!vm) await restartDuringBuild();

async function restartDuringBuild() {
  const {mkdtemp,writeFile,rm} = await import("node:fs/promises");
  const {join} = await import("node:path");
  const {tmpdir} = await import("node:os");
  const root = await mkdtemp(join(tmpdir(),"prpl-indexing-"));
  const file = join(root,"key");
  const address = port => [String(port),"--storage",root,"--api-key-file",file];
  const base = "/collections/replay";
  try {
    await writeFile(file,"private-test-key",{mode:0o600});
    await writeFile(join(root,"head"),"0");
    await server([...args,"--port"],async (port,pid)=>{
      await send(port,"PUT",base,JSON.stringify({vectors:{size:5,distance:"Euclid"}}),200);
      await send(port,"PUT",base+"/points?wait=false",JSON.stringify({points}),200);
      const info = (await send(port,"GET",base,"",200)).result;
      assert.equal(info.status,"yellow");
      process.kill(pid,"SIGKILL");
      await delay(50);
    },address,0,"SIGKILL");
    await server([...args,"--port"],async port=>{
      const info = (await send(port,"GET",base,"",200)).result;
      assert.equal(info.status,"green");
      assert.equal(info.indexed_vectors_count,size);
      const request = {ids:points.map(p=>p.id),with_payload:true,with_vector:true};
      const rows = (await send(port,"POST",base+"/points",JSON.stringify(request),200)).result;
      assert.deepEqual(rows.map(({id,vector,payload})=>({id,vector,payload})),points);
      console.log("SIGKILL during indexing. Restored all",size,"points, payloads and vectors.");
    },address);
  } finally {
    await rm(root,{recursive:true});
  }
}

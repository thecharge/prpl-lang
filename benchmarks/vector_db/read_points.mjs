import assert from "node:assert/strict";
import {server, send, sendRaw} from "./socket.mjs";

await server([...process.argv.slice(2),"--port"],async port=>{
  const base = "/collections/pages";
  async function call(method,path,data,status=200) {
    const reply = await send(port,method,base+path,data?JSON.stringify(data):"",status);
    if (status===200) assert.equal(reply.status,"ok");
    return reply.result;
  }
  const ids = [31,4,0,9,121,20,7,5];
  const points = generation=>ids.map(id=>({id,vector:[1,id,0,0,0],payload:{generation}}));
  await call("PUT","",{vectors:{size:5,distance:"Cosine"},hnsw_config:{m:4,ef_construct:8}});
  await call("PUT","/points",{points:points(0)});
  await call("GET","/points/100",null,404);
  await call("POST","/points/scroll",{limit:0},400);
  await call("POST","/points/count",{filter:{must:[{key:"unknown",match:{value:1}}]}},400);
  const first = await call("POST","/points/scroll",{limit:3,with_vector:true});
  assert.deepEqual(first.points.map(p=>p.id),[0,4,5]);
  assert.equal(first.next_page_offset,7);
  assert.deepEqual(first.points[2].vector,[1,5,0,0,0]);
  const second = await call("POST","/points/scroll",{offset:6,limit:10,with_payload:false});
  assert.deepEqual(second.points.map(p=>p.id),[7,9,20,31,121]);
  assert.equal(second.next_page_offset,null);
  assert.ok(second.points.every(p=>p.payload===null && p.vector===null));
  const read = async i=>{
    if (i%4===0) return assert.equal((await call("POST","/points/count",{})).count,ids.length);
    if (i%4===1) return assert.equal((await call("GET","/points/31")).id,31);
    const rows = i%4===2 ? await call("POST","/points",{ids}) : (await call("POST","/points/scroll",{})).points;
    assert.equal(rows.length,ids.length);
    assert.equal(new Set(rows.map(row=>row.payload.generation)).size,1);
  };
  for (let revision=1;revision<=4;revision++) {
    await Promise.all([call("PUT","/points",{points:points(revision)}),...Array.from({length:16},(_,i)=>read(i))]);
    assert.equal((await call("GET","/points/0")).payload.generation,revision);
  }
  const large = ["9223372036854775808","18446744073709551614","18446744073709551615"];
  const path = base+"/points";
  const record = id => '{"points":[{"id":'+id+',"vector":[1,2,3,4,5]}]}';
  for (const id of large) await send(port,"PUT",path,record(id),200);
  for (const id of ["-1","18446744073709551616","1.5",'"42"']) await send(port,"PUT",path,record(id),400);
  const page = await sendRaw(port,"POST",path+"/scroll",'{"offset":'+large[0]+'}',200);
  assert.deepEqual([...page.matchAll(/"id"\s*:\s*(\d+)/g)].map(match=>match[1]),large);
  console.log("Unsigned ID boundaries: three distinct integers preserved, four invalid IDs rejected.");
  console.log("Concurrent retrieve, scroll and count: 64 reads, four writes, no torn batches.");
});

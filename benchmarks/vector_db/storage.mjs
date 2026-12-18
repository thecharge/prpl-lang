import {server, send, sendRaw} from "./socket.mjs";
import {mkdtemp, mkdir, writeFile, readFile, readdir, rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import assert from "node:assert/strict";

const folder = await mkdtemp(join(tmpdir(),"prpl-drop-"));
const storage = join(folder,"data");
const key = join(folder,"key");
const head = join(storage,"head");
const churn = process.argv[2] === "--churn";
const repeats = churn ? 100 : 12;
const launch = test => server([...process.argv.slice(churn ? 3 : 2),"--port"],test,
  port => [String(port),"--storage",storage,"--api-key-file",key]);
const base = "/collections/records";
const other = base+"_keep";
const config = JSON.stringify({vectors:{size:5,distance:"Cosine"}});
const row = '{"points":[{"id":18446744073709551615,"vector":[1,2,3,4,5],"payload":{"tag":"keep"}}]}';
const lookup = other+"/points/18446744073709551615";

async function populate(port,processId) {
  await send(port,"PUT",base,config,200);
  await send(port,"PUT",other,config,200);
  await send(port,"PUT",other+"/points?wait=true",row,200);
  const uuid = "689a59c7-8ba3-4ee3-a113-cc93f1747d45";
  const batch = '{"batch":{"ids":["'+uuid+'",9223372036854775808],"vectors":[[1,2,3,4,5],[5,4,3,2,1]]}}';
  for (let retry=0;retry<2;retry++) await send(port,"PUT",other+"/points?wait=true",batch,200);
  const samples = [];
  for (let i=0;i<repeats;i++) {
    if (i) await send(port,"PUT",base,config,200);
    const empty = await send(port,"GET",base,"",200);
    assert.equal(empty.result.points_count,0);
    assert.deepEqual(empty.result.payload_schema,{});
    const rows = Array.from({length:64},(_,id)=>({id,vector:[1,2,3,4,id],payload:{tag:"retire",data:"x".repeat(4096)}}));
    await send(port,"PUT",base+"/points?wait=true",JSON.stringify({points:rows}),200);
    await send(port,"PUT",base+"/index",JSON.stringify({field_name:"tag",field_schema:"keyword"}),200);
    await send(port,"DELETE",base,"",200);
    const files = await readdir(storage);
    assert.equal(files.length,5);
    for (const file of files) assert.doesNotMatch(await readFile(join(storage,file),"utf8"),/"retire"/);
    const rss = (await readFile("/proc/"+processId+"/status","utf8")).match(/VmRSS:\s+(\d+)/);
    samples.push(Number(rss[1]));
  }
  console.log("Live VmRSS KiB after collection drops:",samples.join(" "));
  if (churn) {
    const average = rows => rows.reduce((a,b)=>a+b,0)/rows.length;
    const warm = average(samples.slice(20,40));
    const final = average(samples.slice(-20));
    console.log("Collection drop window averages KiB", {warm,final});
    assert.ok(final < warm + 2048,"Retained table memory grew by 2 MiB after warmup");
  }
}
try {
  await mkdir(storage);
  await writeFile(head,"0");
  await writeFile(key,"private-test-key",{mode:0o600});
  await launch(populate);
  const state = JSON.parse(await readFile(head,"utf8"));
  assert.deepEqual(state.live,[2,3,4,5]);
  // Simulate interruption between two unlinks after the durable head replacement.
  await writeFile(join(storage,"1.json"),"retired data");
  await writeFile(head,JSON.stringify({...state,retired:[1,6]}));
  await launch(async port=>{
    await send(port,"GET",base,"",404);
    assert.match(await sendRaw(port,"GET",lookup,"",200),/"id"\s*:\s*18446744073709551615[,}]/);
    assert.deepEqual((await readdir(storage)).sort(),["2.json","3.json","4.json","5.json","head"]);
    const recovered = await sendRaw(port,"POST",other+"/points/scroll","{}",200);
    assert.match(recovered,/"id"\s*:\s*9223372036854775808[,}]/);
    assert.match(recovered,/689a59c7-8ba3-4ee3-a113-cc93f1747d45/);
    assert.equal(JSON.parse(recovered).result.points.length,3);
    await send(port,"DELETE",other,"",200);
    assert.deepEqual(await readdir(storage),["head"]);
  });
  console.log(repeats,"drops, interrupted cleanup and restart preserved the adjacent collection and unsigned ID.");
} finally {
  await rm(folder,{recursive:true});
}

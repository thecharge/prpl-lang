import {server, send, sendRaw, dial} from "./socket.mjs";
import {createHash} from "node:crypto";
import {mkdir,mkdtemp, writeFile, readFile, readdir, rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {setTimeout as delay} from "node:timers/promises";
import assert from "node:assert/strict";

const folder = await mkdtemp(join(tmpdir(),"prpl-journal-"));
const root = join(folder,"storage");
const secret = join(folder,"key");
const command = [...process.argv.slice(2),"--port"];
const address = port => [String(port),"--storage",root,"--api-key-file",secret];
const base = "/collections/recovery";
const points = base + "/points";
const acknowledged = [];
function point(id) {
  const bytes = createHash("sha256").update("recovery/" + id).digest();
  return {id,payload:{group:id%2 ? "odd" : "even"},vector:Array.from({length:7},(_,i) => bytes.readInt32LE(i*4) / 2147483648)};
}
async function write(port, path, body, method="PUT") {
  const reply = await send(port,method,path,JSON.stringify(body),200);
  assert.equal(reply.status,"ok");
  if (path !== base) assert.equal(reply.result.status,"completed");
}
async function interrupt(port, pid) {
  await write(port,base,{vectors:{size:7,distance:"Cosine"},hnsw_config:{m:8,ef_construct:32}});
  await write(port,base+"/index?wait=true",{field_name:"group",field_schema:"keyword"});
  for (let batch=0;batch<8;batch++) {
    const rows = Array.from({length:64},(_,i) => point(batch*64+i));
    await write(port,points+"?wait=true",{points:rows});
    acknowledged.push(...rows);
  }
  await write(port,points+"/payload?wait=true",{filter:{must:[{key:"group",match:{value:"even"}}]},payload:{verified:true}},"POST");
  await write(port,base+"/index?wait=true",{field_name:"obsolete",field_schema:"integer"});
  await write(port,base+"/index/obsolete?wait=true",{},"DELETE");
  await send(port,"POST",points+"/payload?wait=true",'{"points":[1],"payload":{"serial":18446744073709551615}}',200);
  const removed = acknowledged.pop();
  await write(port,points+"/delete?wait=true",{points:[removed.id]},"POST");
  // Give the interrupted transaction enough distinct payload data to exceed the
  // scratch threshold even when the decoder shares lists and reuses old pages.
  const pending = JSON.stringify({points:Array.from({length:1024},(_,i) => {
    const row = point(512+i);
    row.payload.content = createHash("shake256", {outputLength:4096})
      .update("pending/" + row.id).digest("hex");
    return row;
  })});
  const socket = await dial(port);
  let answered = false;
  socket.on("data", () => {answered = true;});
  socket.on("error", error => assert.equal(error.code,"ECONNRESET"));
  const head = ["PUT "+points+"?wait=true HTTP/1.1","Host: localhost","api-key: private-test-key",
    "Content-Length: "+Buffer.byteLength(pending),"",""].join("\r\n");
  // The write callback can run after the server allocates the entire request.
  const stats = async () => Number((await readFile("/proc/"+pid+"/status","utf8")).match(/VmRSS:\s+(\d+)/)[1]);
  const before = await stats();
  await new Promise(resolve => socket.write(head+pending,resolve));
  let live = await stats();
  for (let i=0;i<200 && live<before+4096 && !answered;i++) {
    await delay(1);
    live = await stats();
  }
  assert.ok(live>=before+4096,"pending write did not allocate scratch: "+before+" to "+live+" KiB");
  assert.equal(answered,false);
  const closed = new Promise(resolve => socket.once("close",resolve));
  socket.setTimeout(5000,()=>assert.fail("pending socket stayed open after SIGKILL"));
  process.kill(pid,"SIGKILL");
  await closed;
  assert.equal(answered,false,"the pending write replied before shutdown");
}
function truth(query) {
  const scores = acknowledged.map(({id,vector}) => ({id,score:
    vector.reduce((sum,x,i) => sum+x*query[i],0)/Math.hypot(...vector)}));
  return scores.sort((a,b) => b.score-a.score || a.id-b.id).slice(0,10).map(p=>p.id);
}
async function verify(port) {
  const info = await send(port,"GET",base,"",200);
  assert.equal(info.result.points_count,acknowledged.length);
  assert.equal(info.result.payload_schema.group.points,acknowledged.length);
  assert.ok(!Object.hasOwn(info.result.payload_schema,"obsolete"));
  const restored = await send(port,"POST",points,JSON.stringify({ids:acknowledged.map(p=>p.id),with_payload:true,with_vector:true}),200);
  assert.equal(restored.result.length,acknowledged.length);
  assert.deepEqual(restored.result.map(row=>row.id).sort((a,b)=>a-b),acknowledged.map(row=>row.id));
  for (const row of restored.result) {
    assert.deepEqual(row.vector,acknowledged[row.id].vector);
    assert.equal(row.payload.group,acknowledged[row.id].payload.group);
    assert.equal(row.payload.verified,row.id%2===0 ? true : undefined);
  }
  assert.match(await sendRaw(port,"GET",points+"/1","",200),/"serial"\s*:\s*18446744073709551615[,}]/);
  const filtered = {query:point(10).vector,filter:{must:[{key:"group",match:{value:"even"}}]}};
  const subset = (await send(port,"POST",points+"/query",JSON.stringify(filtered),200)).result.points;
  assert.equal(subset.length,10);
  assert.ok(subset.every(hit=>hit.id%2===0));
  for (const {id,vector} of acknowledged) {
    const body = JSON.stringify({vector,limit:10,params:{exact:true}});
    const reply = await send(port,"POST",points+"/search",body,200);
    const ids = reply.result.map(hit=>hit.id);
    assert.equal(ids[0],id);
    assert.deepEqual(ids,truth(vector));
  }
  const query = JSON.stringify({query:point(511).vector,limit:10,params:{hnsw_ef:128}});
  const hits = (await send(port,"POST",points+"/query",query,200)).result.points;
  assert.ok(!hits.some(hit=>hit.id===511));
}
try {
  await mkdir(root);
  await writeFile(secret,"private-test-key",{mode:0o600});
  await writeFile(join(root,"head"),"0");
  await server(command,interrupt,address,0,"SIGKILL");
  await server(command,verify,address);
  for (const file of await readdir(root)) {
    assert.doesNotMatch(await readFile(join(root,file),"utf8"),/api-key|private-test-key/i);
  }
  console.log("SIGKILL during upsert: 512 acknowledged, 1 deleted, 511/511 recovered. Exact Recall@10=1.0. No API key in logs or journal.");
} finally {
  await rm(folder,{recursive:true});
}

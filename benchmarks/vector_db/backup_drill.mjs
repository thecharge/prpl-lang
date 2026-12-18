// Exercise public APIs against a disposable, authenticated server. Verify against original rows.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {mkdir, mkdtemp, readFile, rm, writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {server,send,confirmListener} from "./socket.mjs";

const workspace = await mkdtemp(join(tmpdir(),"prpl-backup-drill-"));
const storage = join(workspace,"data");
const backup = join(workspace,"node.snapshot");
const key = join(workspace,"key");
const command = [...process.argv.slice(2),"--port"];
const options = port => [String(port),"--storage",storage,"--api-key-file",key];
const path = "/collections/drill";
const points = path + "/points";
const endpoint = path + "/snapshots";
const headers = {"api-key":"private-test-key"};
const ids = (start,count) => Array.from({length:count},(_,i) => start+i);
const rows = ids(0,10500).map(id => {
  const bytes = createHash("sha256").update("archive/" + id).digest();
  const vector = ids(0,7).map(i => bytes.readInt32LE(i*4) / 2147483648);
  return {id,vector,payload:{group:id%10,original:"point-"+id}};
});
const call = async (port,method,route,body={}) =>
  (await send(port,method,route,JSON.stringify(body),200)).result;
const url = (port,route) => "http://127.0.0.1:" + port + route;
async function rss(pid) {
  const status = await readFile("/proc/"+pid+"/status","utf8");
  return Number(status.match(/^VmRSS:\s+(\d+)/m)[1]);
}
async function download(port,route,meta,pid) {
  const baseline = await rss(pid);
  let peak = baseline;
  const response = await fetch(url(port,route+"/"+meta.name),{headers});
  assert.equal(response.status,200);
  const chunks = [];
  for await (const chunk of response.body) {
    chunks.push(chunk);
    peak = Math.max(peak,await rss(pid));
  }
  const bytes = Buffer.concat(chunks);
  const retained = await rss(pid);
  console.log("Snapshot download bytes="+bytes.length+" VmRSS KiB baseline="+baseline+" peak="+peak+" retained="+retained);
  assert.ok(Math.max(peak,retained)-baseline < 2048);
  assert.equal(bytes.length,meta.size);
  assert.equal(createHash("sha256").update(bytes).digest("hex"),meta.checksum);
  assert.ok(!bytes.includes(headers["api-key"]));
  return bytes;
}
async function upload(port,meta,bytes,status) {
  const body = new FormData();
  body.append("snapshot",new Blob([bytes]),meta.name);
  const route = endpoint+"/upload?priority=snapshot&checksum="+meta.checksum;
  const response = await fetch(url(port,route),{headers,method:"POST",body});
  const reply = await response.text();
  assert.equal(response.status,status,reply);
  if (status===200) assert.equal(JSON.parse(reply).result,true);
}
async function exactRecall(port) {
  for (const id of [0,999,1000,1499,5000,9999]) {
    const vector = rows[id].vector;
    const score = row => row.vector.reduce((sum,v,i) => sum+v*vector[i],0)/Math.hypot(...row.vector);
    const expected = rows.slice(0,10000).map(row => [score(row),row.id]).sort((a,b)=>b[0]-a[0]).slice(0,10);
    const hits = await call(port,"POST",points+"/search",{vector,limit:10,params:{exact:true}});
    assert.deepEqual(hits.map(hit=>hit.id),expected.map(pair=>pair[1]));
  }
}
async function verify(port) {
  const info = await call(port,"GET",path);
  assert.equal(info.points_count,10000);
  assert.equal(info.payload_schema.group.data_type,"integer");
  const filter = {must:[{key:"group",match:{value:3}}]};
  assert.equal((await call(port,"POST",points+"/count",{filter})).count,1000);
  for (let i=0;i<10500;i+=250) {
    const result = await call(port,"POST",points,{ids:ids(i,250),with_vector:true,with_payload:true});
    assert.deepEqual(result,rows.slice(i,Math.min(i+250,10000)));
  }
  await exactRecall(port);
}
async function prepare(port,pid) {
  const config = {vectors:{size:7,distance:"Cosine"},hnsw_config:{m:8,ef_construct:32}};
  await call(port,"PUT",path,config);
  await call(port,"PUT",path+"/index?wait=true",{field_name:"group",field_schema:"integer"});
  for (let i=0;i<10000;i+=500) {
    await call(port,"PUT",points+"?wait=true",{points:rows.slice(i,i+500)});
    if ((i+500)%2500===0) console.log("Durable upserts:",i+500);
  }
  const meta = await call(port,"POST",endpoint);
  console.log("Snapshot #1 SHA-256:",meta.checksum);
  await call(port,"POST",points+"/delete?wait=true",{points:ids(0,1000)});
  await call(port,"PUT",points+"/payload?wait=true",{points:ids(1000,500),payload:{changed:true}});
  await call(port,"PUT",points+"?wait=true",{points:rows.slice(10000)});
  assert.equal((await call(port,"GET",path)).points_count,9500);
  assert.deepEqual((await call(port,"POST",points,{ids:ids(0,1000)})),[]);
  const changes = await call(port,"POST",points,{ids:ids(1000,500)});
  assert.equal(changes.filter(p=>p.payload.changed).length,500);
  assert.equal((await call(port,"POST",points,{ids:ids(10000,500)})).length,500);
  const bytes = await download(port,endpoint,meta,pid);
  await call(port,"DELETE",path);
  await send(port,"GET",path,"",404);
  await upload(port,meta,bytes,200);
  await verify(port);
  console.log("Restored 10000 vectors and payloads, reversed 1000 deletes and 500 overwrites, removed 500 additions. Exact Recall@10=1.0 (60/60).");
  bytes[Math.floor(bytes.length/2)] ^= 1;
  await upload(port,meta,bytes,400);
  await verify(port);
  console.log("One-byte corruption: HTTP 400. All 10000 rows and index unchanged.");
  await call(port,"PUT",path+"_other",config);
  await call(port,"PUT",path+"_other/points?wait=true",{points:[rows[3]]});
  const full = await call(port,"POST","/snapshots");
  await writeFile(backup,await download(port,"/snapshots",full,pid));
}
try {
  await mkdir(storage);
  await writeFile(join(storage,"head"),"0");
  await writeFile(key,headers["api-key"],{mode:0o600});
  await server(command,prepare,options);
  await rm(storage,{recursive:true});
  await mkdir(storage);
  await server(command,async (port,pid)=>{
    await confirmListener(pid,port,4000);
    await verify(port);
    assert.deepEqual(await call(port,"GET",path+"_other/points/3"),rows[3]);
  },port=>[String(port),"--storage",storage,"--storage-snapshot",backup,"--api-key-file",key]);
  console.log("Cold restore after data directory removal: both collections, 10001 points and integer index recovered.");
} finally {
  await rm(workspace,{recursive:true,force:true});
}

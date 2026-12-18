// A growing journal with fixed live cardinality isolates recovery scratch memory.
import assert from "node:assert/strict";
import {mkdtemp, mkdir, writeFile, rm, readFile} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {server, send} from "./socket.mjs";

const folder = await mkdtemp(join(tmpdir(),"prpl-large-archive-"));
const root = join(folder,"storage");
const key = join(folder,"secret");
const path = "/collections/large";
const other = "/collections/neighbor";
const args = port => [String(port),"--storage",root,"--api-key-file",key];
const call = async (port,method,endpoint,body={}) =>
  (await send(port,method,endpoint,JSON.stringify(body),200)).result;
const data = "s".repeat(120000);
const payload = Object.fromEntries(Array.from({length:8},(_,i)=>["part"+i,data]));
async function rss(pid) {
  const status = await readFile("/proc/"+pid+"/status","utf8");
  return Number(status.match(/^VmRSS:\s+(\d+)/m)[1]);
}
async function run(port,pid) {
  const vectors={size:5,distance:"Cosine"};
  for (const base of [path,other]) {
    await call(port,"PUT",base,{vectors});
    await call(port,"PUT",base+"/points?wait=true",{points:[{id:7,vector:[1,2,3,4,5]}]});
  }
  for (let n=0;n<40;n++) {
    await call(port,"PUT",path+"/points/payload?wait=true",{points:[7],payload:{...payload,n}});
  }
  const meta = await call(port,"POST",path+"/snapshots");
  assert.ok(meta.size>32*1024*1024);
  await call(port,"DELETE",path);
  const baseline = await rss(pid);
  let peak = baseline;
  const timer = setInterval(async()=>{peak=Math.max(peak,await rss(pid));},5);
  try {
    const location = "file://"+join(root,meta.name);
    assert.equal(await call(port,"PUT",path+"/snapshots/recover",{location,priority:"snapshot",checksum:meta.checksum}),true);
  } finally {
    clearInterval(timer);
  }
  const retained = await rss(pid);
  console.log("File restore bytes="+meta.size+" VmRSS KiB baseline="+baseline+" peak="+peak+" retained="+retained);
  assert.ok(peak-baseline < meta.size/1024,"Restore used a full archive of additional memory");
  assert.deepEqual((await call(port,"GET",path+"/points/7")).payload,{...payload,n:39});
  assert.deepEqual((await call(port,"GET",other+"/points/7")).vector,[1,2,3,4,5]);
}
try {
  await mkdir(root);
  await writeFile(join(root,"head"),"0");
  await writeFile(key,"private-test-key",{mode:0o600});
  await server([...process.argv.slice(2),"--port"],run,args);
} finally {
  await rm(folder,{recursive:true,force:true});
}

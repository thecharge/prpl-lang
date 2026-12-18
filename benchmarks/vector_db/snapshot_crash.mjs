// SIGKILL at every native snapshot publication barrier. Each trial owns its storage.
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
import {cp, readdir, mkdir, mkdtemp, readFile, rm, writeFile} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import {send,server} from "./socket.mjs";

const workspace = await mkdtemp(join(tmpdir(),"prpl-snapshot-interrupt-"));
const source = join(workspace,"original");
const key = join(workspace,"key");
const trace = join(workspace,"trace");
const command = [process.argv[2],"--port"];
const args = dir => port => [String(port),"--storage",dir,"--api-key-file",key];
const path = "/collections/initial";
const call = async (port,method,endpoint,body={}) =>
  (await send(port,method,endpoint,JSON.stringify(body),200)).result;
async function seed(port) {
  await call(port,"PUT",path,{vectors:{size:5,distance:"Cosine"}});
  await call(port,"PUT",path+"/points?wait=true",{points:[{id:7,vector:[1,2,3,4,5]}]});
  await call(port,"POST","/snapshots");
}
async function recover(port) {
  assert.equal((await call(port,"GET",path)).points_count,1);
  const list = await call(port,"GET","/snapshots");
  assert.ok(list.length === 1 || list.length === 2);
  for (const meta of list) {
    const response = await fetch("http://127.0.0.1:"+port+"/snapshots/"+meta.name,
      {headers:{"api-key":"private-test-key"}});
    assert.equal(response.status,200);
    const bytes = Buffer.from(await response.arrayBuffer());
    assert.equal(bytes.length,meta.size);
    assert.equal(createHash("sha256").update(bytes).digest("hex"),meta.checksum);
  }
  await call(port,"POST","/snapshots");
  assert.equal((await call(port,"GET","/snapshots")).length,list.length+1);
}
async function interrupt(syscall,number) {
  const dir = join(workspace,syscall+number);
  await cp(source,dir,{recursive:true});
  const traced = ["strace","-f","-qq","-o",trace,"-e","trace="+syscall,
    "-e","inject="+syscall+":signal=SIGKILL:when="+number,...command];
  await server(traced,async port=>{
    await assert.rejects(call(port,"POST","/snapshots"),error=>
      error.code==="ECONNRESET" || error.code==="ERR_ASSERTION");
  },args(dir),0,"SIGKILL");
  const log = await readFile(trace,"utf8");
  assert.doesNotMatch(log,/private-test-key/);
  assert.equal(log.split(syscall+"(").length-1,number);
  await server(command,recover,args(dir));
  const names = await readdir(dir);
  const archives = names.filter(name=>/^backup-\d+\.snapshot$/.test(name));
  assert.deepEqual(archives.map(name=>name+".json").sort(),names.filter(name=>name.endsWith(".snapshot.json")).sort());
  assert.deepEqual(names.filter(name=>!name.startsWith("backup-")).sort(),
    ["1.json","2.json","head","import.snapshot","user.tmp.1.1"]);
  for (const leaf of ["import.snapshot","user.tmp.1.1"]) assert.equal(await readFile(join(dir,leaf),"utf8"),"keep");
}
try {
  await mkdir(source);
  await writeFile(join(source,"head"),"0");
  await writeFile(key,"private-test-key",{mode:0o600});
  await server(command,seed,args(source));
  for (const leaf of ["import.snapshot","user.tmp.1.1"]) await writeFile(join(source,leaf),"keep");
  // Five atomic writes use three syncs each. Three removals sync the directory.
  for (const [syscall,count] of [["fsync",18],["linkat",5],["rename",5]]) {
    for (let i=1;i<=count;i++) await interrupt(syscall,i);
    console.log("Snapshot SIGKILL: "+count+"/"+count+" "+syscall+" boundaries recovered with verified downloads and a new backup.");
  }
} finally {
  await rm(workspace,{recursive:true,force:true});
}

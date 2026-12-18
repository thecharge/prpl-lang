// Exercise the directory lock across engines. A second process must never reach replay.
import assert from "node:assert/strict";
import {spawnSync} from "node:child_process";
import {mkdtemp, mkdir, writeFile, readFile, readdir, rm, symlink} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {server, send} from "./socket.mjs";

const [native, compiler, source] = process.argv.slice(2);
const engines = [[native,"--port"], [compiler,"run","--vm",source,"--","--port"]];
const temp = await mkdtemp(join(tmpdir(),"prpl-writer-"));
const storage = join(temp,"data");
const key = join(temp,"key");
const settings = (port, directory = storage) => [String(port),"--storage",directory,"--api-key-file",key];
const path = "/collections/locked";

async function files() {
  const names = (await readdir(storage)).sort();
  return Promise.all(names.map(async name=>[name,await readFile(join(storage,name))]));
}

function refuse(command, directory = storage, diagnostic = /storage lock unavailable/) {
  const [bin,...args] = command;
  const env = {...process.env, ASAN_OPTIONS: [process.env.ASAN_OPTIONS, "detect_leaks=0"].filter(Boolean).join(":")};
  const result = spawnSync(bin,[...args,...settings(0,directory)],{encoding:"utf8",timeout:5000,env});
  assert.ifError(result.error);
  assert.equal(result.signal,null);
  assert.ok(result.status>0);
  const logs = result.stdout+result.stderr;
  assert.doesNotMatch(logs,/private-test-key|AddressSanitizer|runtime error:/);
  assert.match(logs,diagnostic);
}

async function verify(port,id) {
  const row = (await send(port,"GET",path+"/points/"+id,"",200)).result;
  assert.equal(row.id,id);
  assert.deepEqual(row.vector,[1,2,3,4,5]);
}

async function rejectCorruption() {
  const segment = join(storage,"2.json");
  const original = await readFile(segment,"utf8");
  const row = JSON.parse(original);
  assert.match(row.checksum,/^[a-f0-9]{64}$/);
  const body = JSON.parse(row.document);
  body.points[0].vector[0] = 9;
  const changed = {...row,document:JSON.stringify(body)};
  const missing = {...row};
  delete missing.checksum;
  for (const invalid of [changed,missing,null]) {
    if (invalid) await writeFile(segment,JSON.stringify(invalid));
    else await rm(segment);
    const before = await files();
    for (const engine of engines) {
      refuse(engine,storage,invalid ? /invalid operation checksum/ : /missing operation/);
      assert.deepEqual(await files(),before);
    }
  }
  await writeFile(segment,original);
  console.log("Both engines rejected altered JSON, a removed checksum and a missing segment before serving.");
}

async function upgradeLegacy() {
  const head = join(storage,"head");
  const metadata = JSON.parse(await readFile(head,"utf8"));
  delete metadata.verified_from;
  await writeFile(head,JSON.stringify(metadata));
  for (let i=1;i<=metadata.sequence;i++) {
    const file = join(storage,i+".json");
    const op = JSON.parse(await readFile(file,"utf8"));
    delete op.checksum;
    await writeFile(file,JSON.stringify(op));
  }
  await server(engines[1],async port=>{
    await verify(port,1);
    const points = [{id:2,vector:[1,2,3,4,5]}];
    await send(port,"PUT",path+"/points?wait=true",JSON.stringify({points}),200);
  },settings);
  const updated = JSON.parse(await readFile(head,"utf8"));
  assert.equal(updated.verified_from,metadata.sequence+1);
  await server(engines[0],async port=>{
    for (const id of [0,1,2]) await verify(port,id);
  },settings);
  console.log("Legacy journal: VM upgraded the first new operation. Native recovered all three IDs.");
}

try {
  await mkdir(storage);
  await writeFile(join(storage,"head"),"0");
  await writeFile(key,"private-test-key",{mode:0o600});
  for (const [id,owner] of engines.entries()) {
    await server(owner,async(port,pid)=>{
      if (!id) await send(port,"PUT",path,JSON.stringify({vectors:{size:5,distance:"Cosine"}}),200);
      else await verify(port,0);
      const points = [{id,vector:[1,2,3,4,5]}];
      await send(port,"PUT",path+"/points?wait=true",JSON.stringify({points}),200);
      const before = await files();
      for (const other of engines) refuse(other);
      assert.deepEqual(await files(),before);
      await verify(port,id);
      process.kill(pid,"SIGKILL");
    },settings,0,"SIGKILL");
  }
  await rejectCorruption();
  await server(engines[0],async port=>{
    await verify(port,0);
    await verify(port,1);
  },settings);
  await upgradeLegacy();
  const alias = join(temp,"alias");
  await symlink(storage,alias);
  for (const other of engines) refuse(other,alias);
  console.log("Exclusive storage: four competing writers rejected. Both engines recovered after SIGKILL. Symlinks rejected.");
} finally {
  await rm(temp,{recursive:true,force:true});
}

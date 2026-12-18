// The upstream adapter deletes collections. Only run it against a process we own.
import assert from "node:assert/strict";
import {mkdir,mkdtemp, writeFile, rm, readdir} from "node:fs/promises";
import {tmpdir} from "node:os";
import {spawn} from "node:child_process";
import {once} from "node:events";
import {resolve} from "node:path";
import {server,confirmListener} from "./socket.mjs";
const [binary, directory] = process.argv.slice(2);
const root = resolve(directory);
const name = "prpl-graph-small";
async function run(command, args) {
  const env = {PATH:process.env.PATH,QDRANT_COLLECTION_NAME:"prpl_local_review"};
  const child = spawn(command,args,{cwd:root,env,stdio:"inherit"});
  const [code] = await once(child,"exit");
  if (code !== 0) throw new Error("benchmark command failed");
}
const script = file => new URL(file,import.meta.url).pathname;
await run("python3",["-B",script("runner_integrity.py"),root]);
await run(process.execPath,[script("fixtures.mjs"),root]);
const folder = await mkdtemp(resolve(tmpdir(),"prpl-client-"));
const storage = resolve(folder,"storage");
const secret = resolve(folder,"key");
try {
  await mkdir(storage);
  await writeFile(secret,"private-test-key",{mode:0o600});
  await writeFile(resolve(storage,"head"),"0");
  await server([resolve(binary),"--port"],async (port,pid) => {
    await confirmListener(pid,port);
    await run(".venv/bin/python",["-I",script("client_lifecycle.py")]);
    assert.deepEqual(await readdir(storage),["head"]);
    console.log("Collection drop removed all journal segments.");
  }, port => [String(port),"--storage",storage,"--api-key-file",secret],6333);
} finally {
  await rm(folder,{recursive:true});
}
await server([resolve(binary),"--port"],async (port, pid) => {
  await confirmListener(pid,port);
  const since = Date.now();
  await run(".venv/bin/python",["run.py","--host","127.0.0.1",
    "--engines",name,"--datasets","prpl-cosine-*"]);
  await run(process.execPath,[script("verify_results.mjs"),root,name,String(since)]);
}, String, 6333);

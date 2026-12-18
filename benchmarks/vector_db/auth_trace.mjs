import {server, send} from "./socket.mjs";
import {mkdtemp, writeFile, rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import assert from "node:assert/strict";

const directory = await mkdtemp(join(tmpdir(),"prpl-traces-"));
const file = join(directory,"key");
try {
  await writeFile(file,"private-test-key",{mode:0o600});
  process.env.PRPL_OTEL_MODE = "stream";
  process.env.PRPL_LOG_LEVEL = "debug";
  const output = await server(process.argv.slice(2),async port=>{
    const response = await send(port,"POST","/trace","sample",200);
    assert.equal(response.path,"/trace");
    assert.equal(response.body,"sample");
    assert.doesNotMatch(JSON.stringify(response),/api-key|private-test-key/i);
  },port=>[String(port),file],0,null);
  assert.doesNotMatch(output,/api-key|private-test-key/i);
  const spans = output.trim().split("\n").map(line=>JSON.parse(line));
  assert.ok(spans.some(span=>span.name==="program"));
  console.log("Authenticated handler, debug output and emitted program span contain no API key.");
} finally {
  await rm(directory,{recursive:true});
}

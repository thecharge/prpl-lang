import {server,dial} from "./socket.mjs";
import {mkdtemp,writeFile,rm} from "node:fs/promises";
import {join} from "node:path";
import {tmpdir} from "node:os";
import assert from "node:assert/strict";

const directory = await mkdtemp(join(tmpdir(),"prpl-credential-"));
const file = join(directory,"key");
try {
  await writeFile(file,"private-test-key\n",{mode:0o600});
  await server([...process.argv.slice(2),"--port"],async port=>{
    async function check(headers,status,method="GET") {
      const client = await dial(port);
      client.setTimeout(3000,()=>client.destroy(new Error("authentication did not finish before body")));
      const length = method==="GET" ? 0 : 8000000;
      const lines = [method+" /collections HTTP/1.1","Host: localhost","Connection: close",
        "Content-Length: "+length,...headers,"",""];
      client.write(lines.join("\r\n"));
      let output = "";
      for await (const chunk of client) output+=chunk.toString();
      assert.equal(Number(output.split(" ")[1]),status);
      assert.doesNotMatch(output,/private-test|api-key/i);
    }
    await check([],401);
    await check(["API-KEY: private-test-bad"],401,"POST");
    await check(["api-key: private-test-key","Api-Key: private-test-key"],401);
    await check(["Api-Key: private-test-key"],200);
    console.log("Missing, invalid and duplicate keys rejected. Body not required. Valid key recovered.");
  },port=>[String(port),"--api-key-file",file]);
} finally {
  await rm(directory,{recursive:true});
}

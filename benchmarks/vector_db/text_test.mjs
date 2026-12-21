import {server, send} from "./socket.mjs";
import assert from "node:assert/strict";

await server(process.argv.slice(2), async port => {
  const post = (body,status,header) => send(port,"POST","/echo?v=1",body,status,header);
  await post("",413,"Content-Length: 1048577");
  assert.deepEqual(await post("{",400),{error:"invalid_json"});
  const message = "hello 🌍";
  const {mem_used,...echo} = await post(JSON.stringify({message}),200);
  assert.ok(Number.isSafeInteger(mem_used) && mem_used >= 0);
  assert.deepEqual(echo,{method:"POST",path:"/echo",query:"v=1",message});
},port => "127.0.0.1:" + port);
console.log("Default HTTP text limit and UTF-8 echo passed.");

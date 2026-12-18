import {server, send} from "./socket.mjs";
import assert from "node:assert/strict";

await server(process.argv.slice(2), async port => {
  const post = (body,status,header) => send(port,"POST","/echo?v=1",body,status,header);
  await post("",413,"Content-Length: 1048577");
  const body = "hello 🌍";
  assert.deepEqual(await post(body,200),{method:"POST",path:"/echo",query:"v=1",body});
},port => "127.0.0.1:" + port);
console.log("Default HTTP text limit and UTF-8 echo passed.");

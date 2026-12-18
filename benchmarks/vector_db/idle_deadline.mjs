// Use raw sockets so client pool policies cannot shorten the server's idle interval.
import assert from "node:assert/strict";
import {once} from "node:events";
import {setTimeout as delay} from "node:timers/promises";
import {server,dial} from "./socket.mjs";

async function get(socket) {
  const signal = AbortSignal.timeout(3000);
  socket.write("GET /collections HTTP/1.1\r\nHost: localhost\r\n\r\n");
  let raw = "";
  for (;;) {
    const [chunk] = await once(socket,"data",{signal});
    raw += chunk.toString("latin1");
    const split = raw.indexOf("\r\n\r\n");
    if (split < 0) continue;
    const header = raw.slice(0,split);
    assert.match(header,/^HTTP\/1\.1 200 /);
    assert.match(header,/^Connection: keep-alive$/mi);
    assert.match(header,/^Keep-Alive: timeout=4$/mi);
    const length = Number(header.match(/Content-Length: (\d+)/i)[1]);
    const body = raw.slice(split+4);
    if (body.length < length) continue;
    assert.equal(body.length,length);
    assert.deepEqual(JSON.parse(body).result.collections,[]);
    return;
  }
}

await server([...process.argv.slice(2),"--port"],async port=>{
  const first = await dial(port);
  try {
    await get(first);
    await delay(4500);
    await get(first);
    const start = performance.now();
    await once(first,"close",{signal:AbortSignal.timeout(7000)});
    const idle = performance.now()-start;
    assert.ok(idle>=4980,"early close after "+idle+" ms");
    const second = await dial(port);
    try { await get(second); } finally { second.destroy(); }
    console.log("Reused the same socket after 4.5s, idle close after",Math.round(idle),"ms. Reconnected.");
  } finally {
    first.destroy();
  }
});

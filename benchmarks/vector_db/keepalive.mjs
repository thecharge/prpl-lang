// Exercise normal HTTP/1.1 connections, including unread data after a complete frame.
import assert from "node:assert/strict";
import {dial, send, server} from "./socket.mjs";

function frame(message, connection) {
  const body = JSON.stringify({message});
  return ["POST /echo HTTP/1.1", "Host: localhost", "Connection: " + connection,
    "Content-Length: " + Buffer.byteLength(body), "", body].join("\r\n");
}

await server(process.argv.slice(2), async port => {
  const slow = await dial(port);
  slow.write(frame("unfinished", "keep-alive").slice(0, -4));
  try {
    const fast = await dial(port);
    fast.setTimeout(2000, () => fast.destroy(new Error("blocked behind unfinished upload")));
    fast.write(frame("first", "keep-alive") + frame("second", "keep-alive, Close"));
    let data = "";
    for await (const chunk of fast) data += chunk;
    for (const [body, policy] of [["first", "keep-alive"], ["second", "close"]]) {
      const split = data.indexOf("\r\n\r\n");
      const head = data.slice(0, split);
      assert.match(head, /^HTTP\/1.1 200 OK/);
      assert.ok(head.includes("Connection: " + policy));
      const size = Number(head.match(/Content-Length: (\d+)/)[1]);
      const start = split + 4;
      assert.equal(JSON.parse(data.slice(start, start + size)).message, body);
      data = data.slice(start + size);
    }
    assert.equal(data, "");
  } finally {
    slow.destroy();
  }
  assert.equal((await send(port, "POST", "/echo", JSON.stringify({message:"recovered"}), 200)).message, "recovered");
}, port => "127.0.0.1:" + port);
console.log("Concurrent upload, pipelined keep-alive, explicit close and recovery passed.");

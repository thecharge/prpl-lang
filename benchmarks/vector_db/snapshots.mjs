// Prove overlap from handler timestamps and check the same snapshot at both ends.
import assert from "node:assert/strict";
import {dial, server, send} from "./socket.mjs";

async function rejected(port, path) {
  const socket = await dial(port);
  socket.end("GET " + path + " HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
  let reply = "";
  for await (const chunk of socket) reply += chunk;
  assert.match(reply, /^HTTP\/1.1 500 /);
}

await server(process.argv.slice(2), async port => {
  const idle = await Promise.all(Array.from({length: 16}, () => dial(port)));
  const expired = Promise.all(idle.map(socket => new Promise((resolve, reject) => {
    socket.setTimeout(7500, () => socket.destroy(new Error("idle client did not expire")));
    socket.on("error", reject).on("end", resolve).resume();
  })));
  const read = () => send(port, "GET", "/read/hold", "", 200);
  const write = () => send(port, "PUT", "/write", "", 200);
  assert.equal((await write()).after, 1);
  await rejected(port, "/read/write");
  await rejected(port, "/read/push");
  const original = await read();
  assert.equal(original.before, 1);
  assert.equal(original.count, 0);
  const readers = Array.from({length: 16}, read);
  const writers = Array.from({length: 4}, write);
  const [results, updates] = await Promise.all([Promise.all(readers), Promise.all(writers)]);
  const overlap = (a, b) => a !== b && a.start < b.finish && b.start < a.finish;
  assert.ok(results.some(a => results.some(b => overlap(a,b))));
  for (const result of results) {
    assert.equal(result.before, result.after);
    assert.ok(!updates.some(update => overlap(result, update)));
  }
  assert.equal((await read()).after, 5);
  await expired;
  console.log("Concurrent snapshots, exclusive writes, Board and Ring rejection and recovery passed.");
});

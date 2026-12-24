// Independent loopback process. Record arrivals before replying, including the held request.
import {openSync, writeSync} from "node:fs";
import {createServer} from "node:http";
const [label, port, log, mode] = process.argv.slice(2);
const journal = openSync(log, "a");
const server = createServer((req, res) => {
  const path = req.url;
  const id = path.split("?")[0].split("/").at(-1);
  const {traceparent, authorization, cookie} = req.headers;
  writeSync(journal, JSON.stringify({path, label, traceparent,
    privateHeaders: Boolean(authorization || cookie), at: process.hrtime.bigint().toString()}) + "\n");
  if (mode === "hold" && path === "/items/2000") {
    process.send({held: path});
    return;
  }
  const status = label === "primary" && path === "/assets/bad" ? 502 : 200;
  const payload = JSON.stringify({upstream: label, path});
  res.writeHead(status, {"Content-Type": "application/json; charset=utf-8",
    "Content-Length": Buffer.byteLength(payload), "X-Request-Id": id, "X-Private": "local"});
  res.end(payload);
});
server.keepAliveTimeout = 30000;
server.listen(Number(port), "127.0.0.1", () => process.send({port: server.address().port}));
process.on("disconnect", () => process.exit(0));

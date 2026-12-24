// Independent origin. Keep the connection and request counts separate.
import {createServer} from "node:http";
const body = Buffer.from(Array.from({length: 8192}, (_, i) => i % 256));
let accepted = 0, requests = 0, closed = 0, finished = 0;
const server = createServer((request, response) => {
  if (request.method !== "GET" || request.url !== "/v1/reports/daily" ||
      request.httpVersion !== "1.1") throw new Error("Unexpected report request");
  ++requests;
  response.once("finish", () => { ++finished; });
  response.writeHead(200, {
    "Content-Type": "application/octet-stream", "Content-Length": body.length, "Connection": "close"
  });
  response.end(body);
});
server.on("connection", socket => {
  ++accepted;
  socket.once("close", () => { ++closed; });
});
server.listen(0, "127.0.0.1", () => console.log(server.address().port));
process.on("SIGTERM", () => {
  server.close(() => console.log(JSON.stringify({accepted, requests, finished, closed})));
});

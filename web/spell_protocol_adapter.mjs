// Send the same framed protocol as the installed language server through WASM.
import { readFileSync } from "node:fs";
import { initSync, PrplWasmLsp } from "./pkg/prpl_wasm_web.js";

initSync({module: readFileSync(new URL("./pkg/prpl_wasm_web_bg.wasm", import.meta.url))});
const server = new PrplWasmLsp("");
let input = Buffer.alloc(0);
for await (const chunk of process.stdin) {
  input = Buffer.concat([input, chunk]);
  while (input.length) {
    const header = input.indexOf("\r\n\r\n");
    if (header < 0) break;
    const length = Number(input.subarray(0, header).toString().match(/Content-Length: (\d+)/i)[1]);
    const end = header + 4 + length;
    if (input.length < end) break;
    const frame = input.subarray(header + 4, end).toString("utf8");
    input = input.subarray(end);
    for (const response of JSON.parse(server.handle_jsonrpc(frame))) {
      const body = JSON.stringify(response);
      process.stdout.write("Content-Length: " + Buffer.byteLength(body) + "\r\n\r\n" + body);
    }
  }
}
server.free();

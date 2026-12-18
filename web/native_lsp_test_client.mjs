import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";

export function nativeMessages(cli, messages) {
  const input = messages.map(message => {
    const body = JSON.stringify(message);
    return "Content-Length: " + Buffer.byteLength(body) + "\r\n\r\n" + body;
  }).join("");
  const child = spawnSync(cli, ["lsp"], { input, timeout: 15000 });
  assert.equal(child.status, 0, child.stderr?.toString() ?? String(child.error));
  let output = child.stdout;
  const replies = [];
  while (output.length) {
    const split = output.indexOf("\r\n\r\n");
    assert.ok(split >= 0);
    const length = Number(output.subarray(0, split).toString().match(/Content-Length: (\d+)/i)[1]);
    replies.push(JSON.parse(output.subarray(split + 4, split + 4 + length)));
    output = output.subarray(split + 4 + length);
  }
  return replies;
}

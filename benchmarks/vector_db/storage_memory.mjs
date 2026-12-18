import {spawn} from "node:child_process";
import {createInterface} from "node:readline";
import {readFileSync} from "node:fs";
import assert from "node:assert/strict";
import {once} from "node:events";

const child = spawn("stdbuf", ["-oL", process.argv[2]], {stdio:["ignore","pipe","inherit"]});
const done = once(child, "exit");
const readings = [];
for await (const line of createInterface({input:child.stdout})) {
  if (!/^\d+$/.test(line)) {
    console.log(line);
    continue;
  }
  const status = readFileSync("/proc/" + child.pid + "/status", "utf8");
  const rss = Number(status.match(/VmRSS:\s+(\d+)/)[1]);
  readings.push({pushes:Number(line), rss});
  console.log("Ring(16)", line, "pushes, VmRSS", rss, "KiB");
}
assert.deepEqual(await done, [0, null]);
assert.deepEqual(readings.map(row => row.pushes), [100000, 1000000]);
assert.ok(readings.every(row => row.rss > 0 && row.rss < 5 * 1024));
assert.ok(readings[1].rss - readings[0].rss < 512);

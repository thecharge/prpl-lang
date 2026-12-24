// Randomize trace order within each pair. A failed trial leaves the plan and all receipts.
import assert from "node:assert/strict";
import {createHash, randomInt} from "node:crypto";
import {mkdirSync, mkdtempSync, writeFileSync, readFileSync} from "node:fs";
import {cpus, release, arch} from "node:os";
import {execFileSync} from "node:child_process";

const binary = process.argv[2];
assert.ok(binary, "usage: node benchmarks/gateway/sweep.mjs <gateway>");
const root = mkdtempSync("target/gateway-sweep.");
console.log(root);
const digest = data => createHash("sha256").update(data).digest("hex");
const binaryHash = digest(readFileSync(binary));
const plan = [];
for (let pair = 1; pair <= 10; pair++) {
  for (const workers of [1, 4, 8, 16]) {
    const order = randomInt(2) ? ["off", "stream"] : ["stream", "off"];
    for (const tracing of order) plan.push({workers, pair, tracing});
  }
}
function record(name, data) {
  writeFileSync(root + "/" + name + ".json", JSON.stringify(data, null, 2) + "\n", {flag: "wx"});
}
record("plan", {binaryHash, model: cpus()[0].model, kernel: release(), arch: arch(),
  node: process.version, plan});
const trials = [];
for (const {workers, pair, tracing} of plan) {
  const dir = [root, [workers, pair, tracing].join("-")].join("/");
  mkdirSync(dir);
  assert.equal(digest(readFileSync(binary)), binaryHash);
  execFileSync(process.execPath, ["benchmarks/gateway/measure.mjs", dir, binary, tracing],
    {env: {...process.env, PRPL_THREADS: String(workers)}, timeout: 90000});
  const data = JSON.parse(readFileSync(dir + "/gateway.json"));
  const lines = name => readFileSync(dir + "/" + name + ".jsonl", "utf8").trim().split("\n").map(JSON.parse);
  const input = digest(JSON.stringify(lines("issued").map(row => row.path)));
  const output = digest(JSON.stringify(lines("results").map(row => JSON.parse(row.body).path).sort()));
  trials.push({workers, tracing, pair, dir, input, output, rps: data.rps,
    outage: data.failoverLoadRps, p99: data.healthyLatencyMs.p99,
    outageP99: data.latencyMs.outage.p99, peakKiB: data.peakKiB, spans: data.spans});
  console.log(dir, Math.round(data.rps), data.droppedDuringFailover);
}
assert.equal(new Set(trials.map(t => t.input)).size, 1);
assert.equal(new Set(trials.map(t => t.output)).size, 1);
record("trials", trials);

function range(values) {
  assert.equal(values.length, 10);
  values.sort((a,b) => a-b);
  return {min: values[0], median: (values[4] + values[5])/2, max: values[9]};
}
const summary = [];
for (const workers of [1, 4, 8, 16]) {
  for (const tracing of ["off", "stream"]) {
    const sample = trials.filter(t => t.workers === workers && t.tracing === tracing);
    const row = {workers, tracing};
    for (const key of ["rps", "outage", "p99", "outageP99", "peakKiB"])
      row[key] = range(sample.map(t => t[key]));
    summary.push(row);
  }
}
record("summary", summary);

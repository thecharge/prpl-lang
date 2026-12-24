// Fixed route mix, one persistent connection per client, full response verification.
import assert from "node:assert/strict";
import {Agent, get} from "node:http";
import {readFile, writeFile, stat} from "node:fs/promises";
import {cpus, release, arch} from "node:os";
import {resolve} from "node:path";
import {server, confirmListener, residentKiB} from "../vector_db/socket.mjs";

const [directory] = process.argv.slice(2);
const work = resolve(directory);
const clients = 16;
const count = 10000;
const warmup = 1000;
const trace = resolve(work, "dispatch.jsonl");
const cases = [
  ["/items/new", 0], ["/items/123", 1], ["/items/name", 2], ["/healthz", 3], ["/missing", -1]
];
function request(port, agent, index) {
  const [path, route] = cases[index % cases.length];
  const started = performance.now();
  return new Promise((resolve, reject) => {
    get({host:"127.0.0.1", port, path, agent, timeout:5000}, response => {
      let body = "";
      response.setEncoding("utf8");
      response.on("data", chunk => { body += chunk; });
      response.on("error", reject);
      response.on("end", () => resolve({status:response.statusCode, body, path, route, ms:performance.now()-started}));
    }).on("timeout", function () { this.destroy(new Error("route timeout")); }).on("error", reject);
  });
}

async function load(port, total) {
  const times = [];
  const start = performance.now();
  await Promise.all(Array.from({length:clients}, async (_, client) => {
    const agent = new Agent({keepAlive:true, maxSockets:1});
    try {
      for (let i=client; i<total; i+=clients) {
        const {status, body, path, route, ms} = await request(port, agent, i);
        assert.equal(status, route < 0 ? 404 : 200);
        assert.equal(body, route < 0 ? path : route + " " + path);
        times.push(ms);
      }
    } finally { agent.destroy(); }
  }));
  const seconds = (performance.now()-start)/1000;
  assert.equal(times.length,total);
  times.sort((a,b) => a-b);
  const percentile = p => times[Math.ceil(p*total)-1];
  return {rps: total/seconds, p50_ms:percentile(.5), p95_ms:percentile(.95), p99_ms:percentile(.99)};
}

const results = [];
const engine = resolve(work, "prpl-router");
for (const [name, command] of [
  ["Go ServeMux", [resolve(work,"go-router")]],
  ["Express", [process.execPath, "benchmarks/router/reference.mjs", "express"]],
  ["Hono", [process.execPath, "benchmarks/router/reference.mjs", "hono"]],
  ["PRPL off", [engine]], ["PRPL stream", [engine]]
]) {
  const tracing = name === "PRPL stream";
  process.env.PRPL_OTEL_MODE = tracing ? "stream" : "off";
  const log = await server(command, async (port, pid) => {
    await confirmListener(pid,port);
    const rss = async () => residentKiB(await readFile("/proc/"+pid+"/status","utf8"));
    await load(port, warmup);
    const warmKiB = await rss();
    let peakKiB = warmKiB;
    let sampling = true;
    const sampler = (async () => {
      while (sampling) {
        peakKiB = Math.max(peakKiB, await rss());
        await new Promise(resolve => setTimeout(resolve, 10));
      }
    })();
    let stats;
    try { stats = await load(port,count); }
    finally { sampling = false; await sampler; }
    const finalKiB = await rss();
    const binary = command[0] === process.execPath ? null : (await stat(command[0])).size;
    const row = {name, clients, count, ...stats, warmKiB, finalKiB,
      peakKiB:Math.max(peakKiB, finalKiB), binary_bytes:binary};
    results.push(row);
  }, port => "127.0.0.1:"+port, 0, command[0] === engine ? undefined : "SIGTERM");
  const records = log.split("\n").filter(line => line.startsWith("{")).map(line => JSON.parse(line));
  const spans = records.filter(record => record.name === "router.dispatch");
  assert.equal(spans.length, tracing ? warmup + count : 0);
  assert.equal(new Set(spans.map(span => span.span_id)).size, spans.length);
  for (const span of spans) {
    assert.match(span.trace_id, /^[0-9a-f]{32}$/);
    assert.match(span.span_id, /^[0-9a-f]{16}$/);
    assert.ok(Number.isFinite(span.duration_ns) && span.duration_ns >= 0);
  }
  if (tracing) await writeFile(trace, log, {flag:"wx"});
  results.at(-1).dispatch_spans = spans.length;
  console.log(JSON.stringify(results.at(-1)));
}
await writeFile(resolve(work,"routers.json"), JSON.stringify({
  host:{cpu:cpus()[0].model, threads:cpus().length, arch:arch(), kernel:release(), node:process.version},
  warmup, sample_interval_ms:10, results
},null,2), {flag:"wx"});

import assert from "node:assert/strict";
import { once } from "node:events";
import { fork, spawn } from "node:child_process";
import { writeFileSync, readFileSync, openSync, closeSync, mkdirSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, resolve } from "node:path";
import http from "node:http";
import { performance } from "node:perf_hooks";
import { outage, latency } from "./traffic.mjs";

const positional = [];
let outFlag = null;
for (let i = 2; i < process.argv.length; i++) {
  if (process.argv[i] === "--out") {
    outFlag = process.argv[++i];
    assert.ok(outFlag, "--out requires a path");
  } else {
    positional.push(process.argv[i]);
  }
}
const workDir = positional[0];
const binary = positional[1];
const tracing = positional[2] ?? "off";
assert.ok(workDir && binary && ["off", "stream"].includes(tracing),
  "usage: node measure.mjs <workDir> <binary> [off|stream] [--out <path>]");

function resolveGauntletOut() {
  if (outFlag) return resolve(outFlag);
  if (tracing !== "off") return null;
  if (process.env.PRPL_GAUNTLET_GATEWAY_OUT) return resolve(process.env.PRPL_GAUNTLET_GATEWAY_OUT);
  if (process.env.PRPL_GAUNTLET_RUN_DIR) return resolve(process.env.PRPL_GAUNTLET_RUN_DIR, "gateway.json");
  return null;
}

function resolveCompilerSha256() {
  if (process.env.PRPL && existsSync(process.env.PRPL)) {
    return createHash("sha256").update(readFileSync(process.env.PRPL)).digest("hex");
  }
  return process.env.PRPL_GAUNTLET_COMPILER_SHA256 ?? null;
}

writeFileSync(workDir + "/upstreams.jsonl", "", {flag: "wx"});

async function startUpstream(label, port, mode = "serve") {
  const proc = fork(new URL("upstream.mjs", import.meta.url),
    [label, String(port), workDir + "/upstreams.jsonl", mode]);
  const startup = new Promise((resolve, reject) => {
    proc.once("error", reject);
    proc.once("exit", code => reject(new Error(label + " exited before readiness: " + code)));
    proc.once("message", msg => resolve(msg.port));
  });
  const held = new Promise(resolve => proc.on("message", msg => {
    if (msg.held) resolve(msg.held);
  }));
  const boundPort = await startup;
  return {port: boundPort, held, async closeHard() {
    if (proc.exitCode !== null || proc.signalCode) return;
    const exited = once(proc, "exit");
    proc.kill("SIGKILL");
    await exited;
  }};
}

const agent = new http.Agent({ keepAlive: true, maxSockets: 64 });

function httpGetJson(url, headers) {
  return new Promise((resolve, reject) => {
    const req = http.get(url, { agent, headers }, (res) => {
      let data = "";
      res.setEncoding("utf8");
      res.on("error", reject);
      res.on("data", (chunk) => {
        data += chunk;
      });
      res.on("end", () => {
        resolve({ status: res.statusCode, body: data, headers: res.headers });
      });
    });
    req.setTimeout(8000, () => req.destroy(new Error("reply deadline")));
    req.on("error", reject);
  });
}

async function waitReady(url, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const r = await httpGetJson(url);
      if (r.status === 200) return;
    } catch {}
    await new Promise((r) => setTimeout(r, 40));
  }
  throw new Error("gateway did not become ready at " + url);
}

async function getJson(url) {
  const r = await httpGetJson(url);
  assert.equal(r.status, 200, "unexpected status " + r.status + " for " + url);
  return JSON.parse(r.body);
}

function readRssKiB(pid) {
  try {
    const status = readFileSync(`/proc/${pid}/status`, "utf8");
    const m = status.match(/^VmHWM:\s+(\d+)\s+kB/m) || status.match(/^VmRSS:\s+(\d+)\s+kB/m);
    return m ? Number(m[1]) : 0;
  } catch {
    return 0;
  }
}

let primary = await startUpstream("primary", 0, "hold");
const primaryPort = primary.port;
let backup = await startUpstream("backup", 0);
const backupPort = backup.port;

const probe = await startUpstream("probe", 0);
const gwPort = probe.port;
await probe.closeHard();

const gwUrl = `http://127.0.0.1:${gwPort}`;
const log = workDir + "/stderr.log";
const output = openSync(log, "wx");
const child = spawn(binary, [], {
  env: {
    ...process.env,
    GATEWAY_LISTEN: `127.0.0.1:${gwPort}`,
    GATEWAY_PRIMARY: `127.0.0.1:${primaryPort}`,
    GATEWAY_BACKUP: `127.0.0.1:${backupPort}`,
    GATEWAY_MAX_REQUESTS: "0",
    PRPL_OTEL_MODE: tracing,
  },
  stdio: ["ignore", "ignore", output],
});
closeSync(output);

const stopped = once(child, "exit");
const get = (path, headers) => httpGetJson(gwUrl + path, headers);
const canary = "test-only-private-field-732";
const parent = "0123456789abcdef";
const traceId = id => (id + 1).toString(16).padStart(32, "0");

function context(id) {
  const valid = "00-" + traceId(id) + "-" + parent + "-01";
  const invalid = [valid.replace(traceId(id), "0".repeat(32)), valid.replace(parent, "0".repeat(16)),
    valid.toUpperCase(), valid.slice(1), valid + "0", [valid, valid]];
  return {traceparent: invalid[id] ?? valid, authorization: "Bearer " + canary, cookie: "token=" + canary};
}

function verifyContexts(spans) {
  const entries = readFileSync(workDir + "/upstreams.jsonl", "utf8").trim().split("\n").map(JSON.parse);
  const transactions = entries.filter(row => row.path.startsWith("/v1/transactions/"));
  assert.equal(transactions.length, 100);
  assert.ok(entries.every(row => !row.privateHeaders));
  const index = new Map(spans.map(span => [span.span_id, span]));
  for (const {path, traceparent} of entries) {
    if (!path.startsWith("/items/") || tracing === "off") continue;
    const [, trace, client] = traceparent.split("-");
    const forward = index.get(client);
    const route = index.get(forward.parent_span_id);
    const handler = index.get(route.parent_span_id);
    assert.equal(handler.name, "http.GET /items/:int");
    for (const span of [forward, route, handler]) assert.equal(span.trace_id, trace);
    const id = Number(path.slice(7));
    if (id < 10000) assert.equal(trace, traceId(1000 + id));
  }
  const seen = new Set();
  for (const {path, traceparent} of transactions) {
    if (tracing === "off") {
      assert.equal(traceparent, undefined);
      continue;
    }
    assert.match(traceparent ?? "", /^00-[a-f0-9]{32}-[a-f0-9]{16}-01$/);
    const [, trace, client] = traceparent.split("-");
    const id = Number(path.split("?")[0].split("/").at(-1));
    const forward = index.get(client);
    const route = index.get(forward.parent_span_id);
    const handler = index.get(route.parent_span_id);
    assert.deepEqual([forward.name, route.name, handler.name],
      ["gateway.forward", "gateway.failover", "http.GET /v1/transactions/:int"]);
    for (const span of [forward, route, handler]) assert.equal(span.trace_id, trace);
    if (id < 6) {
      assert.notEqual(trace, traceId(id));
      assert.equal(handler.parent_span_id, "0".repeat(16));
    } else {
      assert.equal(trace, traceId(id));
      assert.equal(handler.parent_span_id, parent);
    }
    seen.add(trace);
  }
  assert.equal(seen.size, tracing === "off" ? 0 : 100);
}
const restart = async () => { primary = await startUpstream("primary", primaryPort); };
const concurrency = 50;
async function weighted() {
  let primaryCount = 0;
  for (let id = 0; id < 100; ++id) {
    const path = "/v1/transactions/" + id + "?unit=EUR&tag=a%2Bb&tag=b";
    const {status, body, headers} = await get(path, context(id));
    const upstream = id % 10 < 7 ? "primary" : "backup";
    assert.equal(status, 200);
    assert.deepEqual(JSON.parse(body), {path, upstream});
    assert.equal(headers["x-request-id"], String(id));
    assert.equal(headers["content-type"], "application/json; charset=utf-8");
    assert.equal(headers["x-gateway-upstream"], upstream);
    assert.equal(headers["x-gateway-attempts"], "1");
    assert.equal(headers["x-private"], undefined);
    primaryCount += Number(upstream === "primary");
  }
  assert.equal(primaryCount, 70);
  return {primary: primaryCount, backup: 100 - primaryCount};
}

async function healthy() {
  const times = [];
  const count = 5000;
  let next = 0;
  const start = performance.now();
  await Promise.all(Array.from({length: concurrency}, async () => {
    while (next < count) {
      const path = "/items/" + (10000 + next++);
      const sent = performance.now();
      const reply = await getJson(gwUrl + path);
      times.push({path, start: sent, end: performance.now(), status: 200});
      assert.deepEqual(reply, {path, upstream: "primary"});
    }
  }));
  const seconds = (performance.now() - start) / 1000;
  writeFileSync(workDir + "/healthy.json", JSON.stringify({start, seconds, times}), {flag: "wx"});
  return {requests: count, seconds, rps: count / seconds, primaryHits: times.length,
    healthyLatencyMs: latency(times)};
}

try {
  await waitReady(gwUrl + "/health");
  const threads = Number(readFileSync(`/proc/${child.pid}/status`, "utf8").match(/^Threads:\s+(\d+)/m)[1]);
  const workers = threads - 1;
  if (process.env.PRPL_THREADS) assert.equal(workers, Number(process.env.PRPL_THREADS));
  assert.equal((await get("/missing")).status, 404);
  const weights = await weighted();
  assert.equal((await get("/v1/transactions/missing")).status, 404);
  const bad = await get("/assets/bad");
  assert.equal(bad.status, 200);
  assert.equal(bad.headers["x-gateway-attempts"], "2");
  assert.equal(JSON.parse(bad.body).upstream, "backup");
  const failedPaths = readFileSync(workDir + "/upstreams.jsonl", "utf8").trim()
    .split("\n").map(JSON.parse).filter(row => row.path === "/assets/bad");
  assert.deepEqual(failedPaths.map(row => row.label), ["primary", "backup"]);
  const baseline = await healthy();
  const lookup = path => get(path, {traceparent: "00-" + traceId(1000 + Number(path.slice(7))) + "-" + parent + "-01"});
  const load = await outage({get: lookup, primary, restart, root: workDir, concurrency});
  await Promise.all([primary.closeHard(), backup.closeHard()]);
  assert.equal((await get("/assets/offline")).status, 503);
  assert.equal((await getJson(gwUrl + "/health")).status, "ok");
  backup = await startUpstream("backup", backupPort);
  const refused = await get("/assets/one");
  assert.equal(JSON.parse(refused.body).upstream, "backup");
  assert.equal(refused.headers["x-gateway-attempts"], "2");
  await restart();
  assert.equal((await getJson(gwUrl + "/assets/both")).upstream, "primary");
  const peakKiB = readRssKiB(child.pid);
  assert.ok(peakKiB > 0);
  const report = {suite: "gateway", concurrency, weights, ...baseline, ...load,
    failovers: 1, peakKiB};
  agent.destroy();
  assert.ok(child.kill("SIGTERM"));
  const [code, signal] = await stopped;
  const diagnostics = readFileSync(log, "utf8");
  assert.ok(!diagnostics.includes(canary));
  assert.equal(signal, null);
  assert.equal(code, 0, diagnostics.slice(-500));
  assert.doesNotMatch(diagnostics, /Sanitizer|runtime error:|^F\d{3}:/m);
  const spans = diagnostics.split("\n").filter(line => line.startsWith("{")).map(JSON.parse);
  const routes = spans.filter(s => s.name === "gateway.failover");
  assert.equal(routes.length, tracing === "stream" ? 15104 : 0);
  assert.equal(new Set(spans.map(s => s.span_id)).size, spans.length);
  verifyContexts(spans);
  report.tracing = tracing;
  report.spans = spans.length;
  report.workers = workers;
  const summary = JSON.stringify(report, null, 2) + "\n";
  writeFileSync(workDir + "/gateway.json", summary);
  const gauntletOut = resolveGauntletOut();
  if (gauntletOut) {
    mkdirSync(dirname(gauntletOut), { recursive: true });
    const receipt = {
      ...report,
      run_id: process.env.PRPL_GAUNTLET_RUN_ID ?? null,
      compiler_sha256: resolveCompilerSha256(),
    };
    writeFileSync(gauntletOut, JSON.stringify(receipt, null, 2) + "\n");
  }
  console.log("Gateway failover & benchmark passed:", JSON.stringify(report));
} finally {
  agent.destroy();
  if (child.exitCode === null && !child.signalCode) child.kill("SIGTERM");
  await Promise.all([primary.closeHard(), backup.closeHard()]);
  await stopped;
}

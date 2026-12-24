// Keep the issuer, gateway observations and upstream arrivals independently countable.
import assert from "node:assert/strict";
import {readFileSync, writeFileSync} from "node:fs";
import {performance} from "node:perf_hooks";

export function reconcile(issued, results, admissions, arrivals) {
  const expected = new Set(issued.map(row => row.path));
  assert.equal(expected.size, issued.length, "duplicate issue");
  const missing = new Set(expected);
  const routes = new Map(admissions.map(row => [row.path, row]));
  assert.equal(routes.size, expected.size, "missing gateway record");
  assert.equal(admissions.length, routes.size, "duplicate gateway record");
  const hits = new Map();
  for (const {path, label} of arrivals) {
    if (!expected.has(path)) continue;
    const visited = hits.get(path) ?? [];
    visited.push(label);
    hits.set(path, visited);
  }
  let repeated = 0;
  let retries = 0;
  for (const {path, upstream, status, body} of results) {
    assert.ok(missing.delete(path), "unexpected or duplicate reply " + path);
    assert.equal(status, 200, path);
    assert.equal(body, JSON.stringify({upstream, path}), path);
    const route = routes.get(path);
    assert.equal(route?.upstream, upstream, path);
    assert.equal(route.id, path.split("/").at(-1), path);
    assert.equal(route.attempts, upstream === "primary" ? 1 : 2);
    const visited = hits.get(path) ?? [];
    assert.ok(visited.includes(upstream), "no matching arrival " + path);
    assert.ok(visited.length <= route.attempts, "unbounded retries " + path);
    repeated += visited.length - 1;
    retries += route.attempts - 1;
  }
  assert.equal(missing.size, 0, "missing client replies");
  return {retries, repeatedArrivals: repeated, missing: missing.size};
}

export function latency(rows) {
  assert.ok(rows.length, "empty phase");
  const times = rows.map(r => r.end - r.start).sort((a,b) => a-b);
  const percentile = p => Number(times[Math.ceil(times.length * p) - 1].toFixed(3));
  return {count: rows.length, failures: rows.filter(r => r.status !== 200).length,
    p50: percentile(.5), p95: percentile(.95), p99: percentile(.99), worst: percentile(1)};
}

export async function outage({get, primary, restart, root, concurrency}) {
  const issued = [], results = [], admissions = [];
  let stop, down, restarting, ready, recovered, firstBackup;
  let next = 0;
  const total = 10000;
  const failure = primary.held.then(async path => {
    assert.equal(path, "/items/2000");
    assert.ok(next > 2000 && next < total, "trigger outside workload");
    stop = performance.now();
    await primary.closeHard();
    down = performance.now();
  });
  let recovery;
  async function recover() {
    let timer;
    try {
      await Promise.race([failure, new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error("no confirmed in-flight request")), 5000);
      })]);
    } finally { clearTimeout(timer); }
    restarting = performance.now();
    await restart();
    ready = performance.now();
  }
  async function client() {
    for (;;) {
      if (next === 7000) recovery = recover();
      // Leave at least 1,000 requests after the listener has returned.
      if (next >= 9000 && recovery) await recovery;
      if (next >= total) return;
      const path = "/items/" + next++;
      const start = performance.now();
      issued.push({path, start});
      try {
        const {status, body, headers} = await get(path);
        const end = performance.now();
        const upstream = JSON.parse(body).upstream;
        admissions.push({path, id: headers["x-request-id"], upstream: headers["x-gateway-upstream"],
          attempts: Number(headers["x-gateway-attempts"])});
        results.push({path, start, end, status, body, upstream});
        if (upstream === "backup" && stop) firstBackup ??= end;
        if (upstream === "primary" && start >= ready) recovered ??= end;
      } catch (error) {
        results.push({path, start, end: performance.now(), status: 0, error: error.message});
      }
    }
  }
  await Promise.all(Array.from({length: concurrency}, client));
  const arrivals = readFileSync(root + "/upstreams.jsonl", "utf8").trim().split("\n").map(JSON.parse);
  const phases = {before: results.filter(r => r.end < stop),
    loss: results.filter(r => r.end >= stop && r.start < down),
    outage: results.filter(r => r.start >= down && r.end <= restarting),
    restart: results.filter(r => r.start >= down && r.end > restarting && r.start < ready),
    recovery: results.filter(r => r.start >= ready)};
  for (const [file, data] of Object.entries({issued, results, admissions})) {
    writeFileSync(root + "/" + file + ".jsonl", data.map(r => JSON.stringify(r)).join("\n") + "\n");
  }
  const latencies = Object.fromEntries(Object.entries(phases).map(([k,v]) => [k, latency(v)]));
  writeFileSync(root + "/phases.json", JSON.stringify({stop, down, restarting, ready, recovered, latencies}));
  assert.equal(Object.values(latencies).reduce((sum, row) => sum + row.count, 0), total);
  assert.equal(issued.length, total);
  const counts = reconcile(issued, results, admissions, arrivals);
  assert.equal(results.find(r => r.path === "/items/2000").upstream, "backup");
  assert.ok(firstBackup >= stop && recovered >= ready);
  assert.ok(phases.outage.every(r => r.upstream === "backup"));
  assert.ok(phases.recovery.every(r => r.upstream === "primary"));
  const outageMs = restarting - down;
  const successful = phases.outage.filter(r => r.status === 200).length;
  return {outageWorkload: total, ...counts, latencyMs: latencies,
    outageMs, outageSuccesses: successful, failoverLoadRps: successful * 1000 / outageMs,
    failoverMs: firstBackup - stop, recoveryMs: recovered - ready,
    droppedDuringFailover: results.filter(r => r.status !== 200).length,
    backupHits: results.filter(r => r.upstream === "backup").length,
    recoveredToPrimary: true};
}

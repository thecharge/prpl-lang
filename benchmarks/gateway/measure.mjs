import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { writeFileSync, readFileSync } from "node:fs";
import http from "node:http";
import { performance } from "node:perf_hooks";

const workDir = process.argv[2];
const binary = process.argv[3];
const saveFlag = process.argv[4] === "--save";
assert.ok(workDir && binary, "usage: node measure.mjs <workDir> <binary> [--save]");

const UPSTREAM_SCRIPT = `
const http = require("node:http");
const label = process.argv[1];
const port = Number(process.argv[2]);
const srv = http.createServer((req, res) => {
  const payload = JSON.stringify({ upstream: label, path: req.url });
  res.writeHead(200, {
    "Content-Type": "application/json",
    "Content-Length": Buffer.byteLength(payload),
    Connection: "keep-alive",
  });
  res.end(payload);
});
srv.keepAliveTimeout = 30000;
srv.on("connection", (s) => s.setNoDelay(true));
srv.listen(port, "127.0.0.1", () => {
  process.stdout.write(String(srv.address().port) + "\\n");
});
`;

function startUpstream(label, port) {
  return new Promise((resolve, reject) => {
    const proc = spawn(process.execPath, ["-e", UPSTREAM_SCRIPT, label, String(port)], {
      stdio: ["ignore", "pipe", "pipe"],
    });
    proc.on("error", reject);
    let out = "";
    proc.stdout.setEncoding("utf8");
    proc.stdout.on("data", (chunk) => {
      out += chunk;
      const nl = out.indexOf("\n");
      if (nl >= 0) {
        const boundPort = Number(out.slice(0, nl).trim());
        resolve({
          port: boundPort,
          closeHard: () =>
            new Promise((done) => {
              if (proc.exitCode !== null || proc.killed) return done();
              proc.once("exit", () => done());
              proc.kill("SIGKILL");
            }),
        });
      }
    });
  });
}

const agent = new http.Agent({ keepAlive: true, maxSockets: 64 });

function httpGetJson(url) {
  return new Promise((resolve, reject) => {
    const req = http.get(url, { agent }, (res) => {
      let data = "";
      res.setEncoding("utf8");
      res.on("data", (chunk) => {
        data += chunk;
      });
      res.on("end", () => {
        resolve({ status: res.statusCode, body: data });
      });
    });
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

let primary = await startUpstream("primary", 0);
const primaryPort = primary.port;
const backup = await startUpstream("backup", 0);
const backupPort = backup.port;

const probe = await startUpstream("probe", 0);
const gwPort = probe.port;
await probe.closeHard();

const gwUrl = `http://127.0.0.1:${gwPort}`;
const child = spawn(binary, [], {
  env: {
    ...process.env,
    GATEWAY_LISTEN: `127.0.0.1:${gwPort}`,
    GATEWAY_PRIMARY: `127.0.0.1:${primaryPort}`,
    GATEWAY_BACKUP: `127.0.0.1:${backupPort}`,
    GATEWAY_MAX_REQUESTS: "0",
    PRPL_OTEL_MODE: "file",
    PRPL_OTEL_OUT: `${workDir}/otel.jsonl`,
  },
  stdio: ["ignore", "pipe", "pipe"],
});

try {
  await waitReady(`${gwUrl}/health`);

  // Phase 1: Primary healthy — verify routing & 404 rejection
  const missing = await httpGetJson(`${gwUrl}/missing`);
  assert.equal(missing.status, 404);
  for (let i = 0; i < 10; i++) {
    const body = await getJson(`${gwUrl}/items/${i}`);
    assert.equal(body.upstream, "primary");
  }

  // Phase 2: Kill primary under load — verify automatic failover with zero dropped requests
  const tKill = performance.now();
  await primary.closeHard();
  let failedRequests = 0;
  let backupServed = 0;
  for (let i = 0; i < 12; i++) {
    const body = await getJson(`${gwUrl}/items/${100 + i}`);
    if (body.upstream === "backup") backupServed++;
    else failedRequests++;
  }
  const failoverMs = performance.now() - tKill;
  assert.equal(failedRequests, 0, "expected zero failed requests during primary outage");
  assert.equal(backupServed, 12, "expected all 12 requests to fail over to backup");

  // Phase 3: Bring primary back — verify automatic recovery
  primary = await startUpstream("primary", primaryPort);
  let recovered = false;
  for (let i = 0; i < 8; i++) {
    const body = await getJson(`${gwUrl}/assets/logo-${i}`);
    if (body.upstream === "primary") {
      recovered = true;
      break;
    }
  }
  assert.ok(recovered, "gateway did not recover back to primary");

  // Phase 4: Concurrent keep-alive throughput benchmark (5,000 requests @ c=50)
  const concurrency = 50;
  const totalBench = 5000;
  let nextId = 0;
  let primaryHits = 0;
  const t0 = performance.now();
  await Promise.all(
    Array.from({ length: concurrency }, async () => {
      while (true) {
        const id = nextId++;
        if (id >= totalBench) break;
        const r = await getJson(`${gwUrl}/items/${id}`);
        assert.equal(r.upstream, "primary");
        primaryHits++;
      }
    }),
  );
  const benchSeconds = (performance.now() - t0) / 1000;
  const rps = totalBench / benchSeconds;

  const health = await getJson(`${gwUrl}/health`);
  assert.equal(health.status, "ok");

  const peakKiB = readRssKiB(child.pid);
  const report = {
    suite: "gateway",
    concurrency,
    requests: totalBench,
    seconds: Number(benchSeconds.toFixed(4)),
    rps: Number(rps.toFixed(2)),
    failoverMs: Number(failoverMs.toFixed(2)),
    droppedDuringFailover: 0,
    recoveredToPrimary: recovered,
    primaryHits,
    backupHits: backupServed,
    failovers: 1,
    peakKiB,
  };
  writeFileSync(`${workDir}/gateway.json`, JSON.stringify(report, null, 2) + "\n");
  if (saveFlag) {
    writeFileSync("benchmarks/gateway/gateway.json", JSON.stringify(report, null, 2) + "\n");
  }
  console.log("Gateway failover & benchmark passed:", JSON.stringify(report));
} finally {
  agent.destroy();
  child.kill("SIGTERM");
  await new Promise((r) => child.once("exit", r));
  await primary.closeHard().catch(() => {});
  await backup.closeHard().catch(() => {});
}

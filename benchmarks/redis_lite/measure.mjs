import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { writeFileSync, readFileSync, mkdirSync, existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, resolve } from "node:path";
import net from "node:net";
import { performance } from "node:perf_hooks";

const positional = [];
let saveFlag = false;
let fullFlag = false;
let outFlag = null;
let compilerPath = null;
for (let i = 2; i < process.argv.length; i++) {
  const arg = process.argv[i];
  if (arg === "--save") {
    saveFlag = true;
  } else if (arg === "--full") {
    fullFlag = true;
  } else if (arg === "--out") {
    outFlag = process.argv[++i];
    assert.ok(outFlag, "--out requires a path");
  } else if (arg === "--compiler") {
    compilerPath = process.argv[++i];
    assert.ok(compilerPath, "--compiler requires a path");
  } else {
    positional.push(arg);
  }
}
const workDir = positional[0];
const binary = positional[1];
assert.ok(
  workDir && binary,
  "usage: node measure.mjs <workDir> <binary> [--full] [--out <path>] [--compiler <path>] [--save]",
);
const fullWorkload = saveFlag || fullFlag || Boolean(outFlag);
const receiptOut = outFlag
  ? resolve(outFlag)
  : (fullWorkload && process.env.PRPL_GAUNTLET_REDIS_OUT
      ? resolve(process.env.PRPL_GAUNTLET_REDIS_OUT)
      : (fullWorkload && process.env.PRPL_GAUNTLET_RUN_DIR
          ? resolve(process.env.PRPL_GAUNTLET_RUN_DIR, "redis_lite.json")
          : null));

function resolveCompilerSha256() {
  const candidate = compilerPath ?? process.env.PRPL;
  if (candidate && existsSync(candidate)) {
    return createHash("sha256").update(readFileSync(candidate)).digest("hex");
  }
  return process.env.PRPL_GAUNTLET_COMPILER_SHA256 ?? null;
}

function encodeResp(words) {
  let out = `*${words.length}\r\n`;
  for (const w of words) {
    const s = String(w);
    out += `$${Buffer.byteLength(s)}\r\n${s}\r\n`;
  }
  return out;
}

class RespClient {
  constructor(port) {
    this.port = port;
    this.buf = "";
    this.waiters = [];
  }
  connect() {
    return new Promise((resolve, reject) => {
      this.sock = net.createConnection({ host: "127.0.0.1", port: this.port }, resolve);
      this.sock.setNoDelay(true);
      this.sock.on("error", reject);
      this.sock.on("data", (chunk) => {
        this.buf += chunk.toString("utf8");
        this._drain();
      });
    });
  }
  _tryReadOne() {
    if (!this.buf.length) return undefined;
    const prefix = this.buf[0];
    const crlf = this.buf.indexOf("\r\n");
    if (crlf < 0) return undefined;
    if (prefix === "+" || prefix === "-" || prefix === ":") {
      const line = this.buf.slice(0, crlf);
      this.buf = this.buf.slice(crlf + 2);
      return line;
    }
    if (prefix === "$") {
      const len = Number(this.buf.slice(1, crlf));
      if (len === -1) {
        this.buf = this.buf.slice(crlf + 2);
        return null;
      }
      const end = crlf + 2 + len + 2;
      if (this.buf.length < end) return undefined;
      const val = this.buf.slice(crlf + 2, crlf + 2 + len);
      this.buf = this.buf.slice(end);
      return val;
    }
    if (prefix === "*") {
      const count = Number(this.buf.slice(1, crlf));
      const saved = this.buf;
      this.buf = this.buf.slice(crlf + 2);
      const items = [];
      for (let i = 0; i < count; i++) {
        const item = this._tryReadOne();
        if (item === undefined) {
          this.buf = saved;
          return undefined;
        }
        items.push(item);
      }
      return items;
    }
    throw new Error("unexpected RESP prefix: " + JSON.stringify(this.buf.slice(0, 16)));
  }
  _drain() {
    while (this.waiters.length) {
      const val = this._tryReadOne();
      if (val === undefined) break;
      const w = this.waiters.shift();
      w.resolve(val);
    }
  }
  nextReply(timeoutMs = 5000) {
    const val = this._tryReadOne();
    if (val !== undefined) return Promise.resolve(val);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error("RESP reply timeout")), timeoutMs);
      this.waiters.push({
        resolve: (v) => {
          clearTimeout(timer);
          resolve(v);
        },
      });
    });
  }
  async cmd(...words) {
    this.sock.write(encodeResp(words));
    return await this.nextReply();
  }
  close() {
    this.sock?.end();
  }
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.on("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const port = s.address().port;
      s.close(() => resolve(port));
    });
  });
}

async function waitPort(port, timeoutMs = 5000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const c = new RespClient(port);
      await c.connect();
      const r = await c.cmd("PING");
      c.close();
      if (r === "+PONG") return;
    } catch {}
    await new Promise((r) => setTimeout(r, 40));
  }
  throw new Error("redis_lite did not listen on port " + port);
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

const port = await getFreePort();
const child = spawn(binary, [], {
  env: {
    ...process.env,
    REDIS_LISTEN: `127.0.0.1:${port}`,
    REDIS_MAX_REQUESTS: "0",
  },
  stdio: ["ignore", "pipe", "pipe"],
});

try {
  await waitPort(port);

  // 1. Core RESP2 commands over TCP
  const c1 = new RespClient(port);
  await c1.connect();
  assert.equal(await c1.cmd("PING"), "+PONG");
  assert.equal(await c1.cmd("SET", "hits", "40"), "+OK");
  assert.equal(await c1.cmd("INCR", "hits"), ":41");
  assert.equal(await c1.cmd("INCR", "hits"), ":42");
  assert.equal(await c1.cmd("GET", "hits"), "42");
  assert.equal(await c1.cmd("EXISTS", "hits"), ":1");
  assert.equal(await c1.cmd("DBSIZE"), ":1");
  assert.equal(await c1.cmd("DEL", "hits"), ":1");
  assert.equal(await c1.cmd("GET", "hits"), null);
  assert.equal(await c1.cmd("SET", "bad", "abc"), "+OK");
  assert.match(await c1.cmd("INCR", "bad"), /^-ERR/);
  assert.equal(await c1.cmd("DEL", "bad"), ":1");
  c1.close();

  // 2. Multi-client PUB/SUB fanout over TCP (10 concurrent subscribers)
  const subCount = 10;
  const subs = [];
  for (let i = 0; i < subCount; i++) {
    const s = new RespClient(port);
    await s.connect();
    assert.deepEqual(await s.cmd("SUBSCRIBE", "alerts"), ["subscribe", "alerts", ":1"]);
    subs.push(s);
  }
  const pub = new RespClient(port);
  await pub.connect();

  const pendingMsgs = subs.map((s) => s.nextReply());
  assert.equal(await pub.cmd("PUBLISH", "alerts", "node-down"), `:${subCount}`);
  for (const m of await Promise.all(pendingMsgs)) {
    assert.deepEqual(m, ["message", "alerts", "node-down"]);
  }

  assert.deepEqual(await subs[subCount - 1].cmd("UNSUBSCRIBE", "alerts"), [
    "unsubscribe",
    "alerts",
    ":0",
  ]);
  const pending2 = subs.slice(0, subCount - 1).map((s) => s.nextReply());
  assert.equal(await pub.cmd("PUBLISH", "alerts", "recovered"), `:${subCount - 1}`);
  for (const m of await Promise.all(pending2)) {
    assert.deepEqual(m, ["message", "alerts", "recovered"]);
  }

  for (const s of subs) s.close();
  pub.close();

  // 3. High-concurrency pipelined TCP throughput benchmark (50 clients, pipeline p=16)
  const clientsCount = fullWorkload ? 50 : 10;
  const pipeline = 16;
  const roundsPerClient = fullWorkload ? 125 : 40;
  const cmdsPerClient = pipeline * roundsPerClient;
  const totalCmds = clientsCount * cmdsPerClient;
  const workers = [];
  for (let i = 0; i < clientsCount; i++) {
    const w = new RespClient(port);
    await w.connect();
    workers.push(w);
  }
  const t0 = performance.now();
  await Promise.all(
    workers.map(async (w, idx) => {
      for (let b = 0; b < roundsPerClient; b++) {
        let payload = "";
        for (let j = 0; j < pipeline; j++) {
          const k = `k${idx}_${(b * pipeline + j) % 64}`;
          payload += j % 2 === 0 ? encodeResp(["SET", k, String(j)]) : encodeResp(["GET", k]);
        }
        w.sock.write(payload);
        for (let j = 0; j < pipeline; j++) {
          const reply = await w.nextReply();
          assert.ok(reply !== undefined);
        }
      }
    }),
  );
  const seconds = (performance.now() - t0) / 1000;
  for (const w of workers) w.close();

  const rps = totalCmds / seconds;
  const peakKiB = readRssKiB(child.pid);
  const report = {
    suite: "redis_lite",
    clients: clientsCount,
    pipeline,
    subscribers: subCount,
    commands: totalCmds,
    seconds: Number(seconds.toFixed(4)),
    rps: Number(rps.toFixed(2)),
    pubsubVerified: true,
    peakKiB,
  };
  writeFileSync(`${workDir}/redis_lite.json`, JSON.stringify(report, null, 2) + "\n");
  if (receiptOut) {
    mkdirSync(dirname(receiptOut), { recursive: true });
    const receipt = {
      ...report,
      run_id: process.env.PRPL_GAUNTLET_RUN_ID ?? null,
      compiler_sha256: resolveCompilerSha256(),
    };
    writeFileSync(receiptOut, JSON.stringify(receipt, null, 2) + "\n");
  }
  if (saveFlag) {
    assert.ok(
      !process.env.PRPL_GAUNTLET_RUN_DIR,
      "refusing to mutate tracked benchmarks/redis_lite/redis_lite.json during a gauntlet run",
    );
    writeFileSync("benchmarks/redis_lite/redis_lite.json", JSON.stringify(report, null, 2) + "\n");
  }
  console.log("Redis-Lite TCP RESP & PUB/SUB passed:", JSON.stringify(report));
} finally {
  child.kill("SIGTERM");
  await new Promise((r) => child.once("exit", r));
}

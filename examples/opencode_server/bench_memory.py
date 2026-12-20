#!/usr/bin/env python3
"""Head-to-head memory, startup, and latency benchmark for the 1:1 OpenCode Server in PRPL
vs Bun (upstream OpenCode runtime) and Node.js on an identical 500-request OpenCode workload.

Measures real Linux kernel /proc/<pid>/status VmHWM (Peak RSS) and VmRSS,
cold startup latency (ms), throughput (req/s), and p50/p99 latency (ms).
Writes verified JSON receipt to benchmarks/opencode_server_receipt.json.
"""

from __future__ import annotations

import http.client
import http.server
import json
import os
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXAMPLE_DIR = ROOT / "examples" / "opencode_server"
RECEIPT_PATH = ROOT / "benchmarks" / "opencode_server_receipt.json"

JS_OPENCODE_BASELINE = r"""
const fs = require("fs");
const path = require("path");
const http = require("http");
const crypto = require("crypto");

const cfgPath = process.env.OPENCODE_CONFIG;
const wsRoot = process.env.OPENCODE_WORKSPACE;
const providerUrl = process.env.OPENCODE_PROVIDER_URL;
const [host, portStr] = (process.env.OPENCODE_ADDR || "127.0.0.1:4096").split(":");
const maxReqs = parseInt(process.env.OPENCODE_MAX_REQS || "0", 10);
const cfg = JSON.parse(fs.readFileSync(cfgPath, "utf8"));
const sessions = new Map();
const messages = new Map();
const events = [];
let served = 0;

function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, out);
    else out.push(p);
  }
  return out;
}

const server = http.createServer(async (req, res) => {
  const u = new URL(req.url, `http://${host}:${portStr}`);
  const chunks = [];
  for await (const c of req) chunks.push(c);
  const bodyStr = Buffer.concat(chunks).toString("utf8");
  let status = 200;
  let ctype = "application/json";
  let out = "{}";

  if (u.pathname === "/global/health") {
    out = JSON.stringify({ healthy: true, memory_peak_bytes: process.memoryUsage().rss });
  } else if (u.pathname === "/config") {
    out = JSON.stringify(cfg);
  } else if (u.pathname === "/session" && req.method === "POST") {
    const sid = crypto.randomUUID();
    const s = { id: sid, title: "Bench Session" };
    sessions.set(sid, s);
    messages.set(sid, []);
    events.push(JSON.stringify({ type: "session.created", properties: { info: s } }));
    out = JSON.stringify(s);
  } else if (u.pathname.startsWith("/session/") && u.pathname.endsWith("/message") && req.method === "POST") {
    const sid = u.pathname.split("/")[2];
    const r = await fetch(providerUrl, {
      method: "POST",
      headers: { "content-type": "application/json", "x-request-id": crypto.randomUUID() },
      body: bodyStr,
    });
    const txt = await r.text();
    const entry = { info: { id: crypto.randomUUID(), sessionID: sid, role: "assistant" }, parts: [{ type: "text", text: txt }] };
    const hist = messages.get(sid) || [];
    hist.push(entry);
    if (hist.length > 32) hist.shift();
    messages.set(sid, hist);
    out = JSON.stringify(entry);
  } else if (u.pathname === "/file/content") {
    const rel = u.searchParams.get("path") || "";
    out = JSON.stringify({ type: "text", content: fs.readFileSync(path.join(wsRoot, rel), "utf8") });
  } else if (u.pathname === "/find") {
    const re = new RegExp(u.searchParams.get("pattern") || "");
    const hits = [];
    for (const f of walk(wsRoot)) {
      if (hits.length >= 50) break;
      const lines = fs.readFileSync(f, "utf8").split("\n");
      lines.forEach((line, idx) => {
        if (hits.length < 50 && re.test(line)) hits.push({ path: { text: f }, lines: { text: line }, line_number: idx + 1 });
      });
    }
    out = JSON.stringify(hits);
  } else if (u.pathname === "/event") {
    ctype = "text/event-stream";
    out = `data: {"type":"server.connected"}\n\n` + events.slice(-64).map((e) => `data: ${e}\n\n`).join("");
  } else {
    status = 404;
  }

  res.writeHead(status, { "Content-Type": ctype, "Content-Length": Buffer.byteLength(out), Connection: "close" });
  res.end(out);
  served += 1;
  if (maxReqs > 0 && served >= maxReqs) {
    server.close(() => process.exit(0));
  }
});

server.listen(parseInt(portStr, 10), host);
"""


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def read_proc_rss_kb(pid: int) -> tuple[int, int]:
    """Return (VmRSS_kB, VmHWM_kB) from /proc/<pid>/status."""
    rss = 0
    hwm = 0
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                rss = int(line.split()[1])
            elif line.startswith("VmHWM:"):
                hwm = int(line.split()[1])
    except OSError:
        pass
    return rss, hwm


class MockLLMHandler(http.server.BaseHTTPRequestHandler):
    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length", "0"))
        _ = self.rfile.read(length)
        rid = self.headers.get("x-request-id", "none")
        body = f"ok:{rid}".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format: str, *args: object) -> None:
        return


def req(port: int, method: str, path: str, body: str = "") -> tuple[int, str, float]:
    t0 = time.perf_counter()
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    conn.request(method, path, body=body, headers={"Content-Type": "application/json"})
    resp = conn.getresponse()
    data = resp.read().decode("utf-8", errors="replace")
    conn.close()
    return resp.status, data, (time.perf_counter() - t0) * 1000.0


def run_workload(cmd: list[str], llm_port: int, total_reqs: int = 500) -> dict[str, object]:
    port = free_port()
    env = os.environ.copy()
    env.update(
        {
            "OPENCODE_ADDR": f"127.0.0.1:{port}",
            "OPENCODE_CONFIG": str(EXAMPLE_DIR / "opencode.json"),
            "OPENCODE_WORKSPACE": str(EXAMPLE_DIR),
            "OPENCODE_PROVIDER_URL": f"http://127.0.0.1:{llm_port}/v1/chat/completions",
            "OPENCODE_MAX_REQS": str(total_reqs),
        }
    )
    t_spawn = time.perf_counter()
    proc = subprocess.Popen(cmd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    startup_ms = 0.0
    try:
        for _ in range(200):
            try:
                st, _, _ = req(port, "GET", "/global/health")
                if st == 200:
                    startup_ms = (time.perf_counter() - t_spawn) * 1000.0
                    break
            except OSError:
                time.sleep(0.005)
        else:
            raise RuntimeError(f"server failed to start: {cmd}")

        latencies: list[float] = []
        t_start = time.perf_counter()

        st, body, dt = req(port, "POST", "/session", '{"title":"Bench Session"}')
        assert st == 200, f"create session failed: {st} {body}"
        sid = json.loads(body)["id"]
        latencies.append(dt)

        for i in range(total_reqs - 3):
            mod = i % 5
            if mod == 0:
                st, _, dt = req(
                    port,
                    "POST",
                    f"/session/{sid}/message",
                    json.dumps({"parts": [{"type": "text", "text": f"prompt-{i}"}]}),
                )
            elif mod == 1:
                st, _, dt = req(port, "GET", "/file/content?path=opencode.json")
            elif mod == 2:
                st, _, dt = req(port, "GET", "/find?pattern=prpl-coder")
            elif mod == 3:
                st, _, dt = req(port, "GET", "/config")
            else:
                st, _, dt = req(port, "GET", "/event")
            assert st == 200, f"req {i} failed with status {st}"
            latencies.append(dt)

        rss_kb, hwm_kb = read_proc_rss_kb(proc.pid)
        st, health_body, dt = req(port, "GET", "/global/health")
        assert st == 200
        latencies.append(dt)
        elapsed_s = time.perf_counter() - t_start
        health = json.loads(health_body)
        proc.wait(timeout=10)
    finally:
        if proc.poll() is None:
            proc.terminate()

    lat_sorted = sorted(latencies)
    return {
        "cold_startup_ms": round(startup_ms, 2),
        "os_vm_rss_bytes": rss_kb * 1024,
        "os_vm_hwm_peak_rss_bytes": hwm_kb * 1024,
        "reported_peak_bytes": int(health.get("memory_peak_bytes", hwm_kb * 1024)),
        "throughput_req_per_sec": round(len(latencies) / elapsed_s, 1),
        "p50_latency_ms": round(statistics.median(lat_sorted), 3),
        "p99_latency_ms": round(lat_sorted[int(0.99 * (len(lat_sorted) - 1))], 3),
    }


def main() -> int:
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"
    if not prpl.exists():
        print("error: build prpl CLI first (cargo build --bin prpl)", file=sys.stderr)
        return 1

    llm_port = free_port()
    llm_srv = http.server.ThreadingHTTPServer(("127.0.0.1", llm_port), MockLLMHandler)
    threading.Thread(target=llm_srv.serve_forever, daemon=True).start()

    try:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            bin_path = tmp_dir / "opencode_server"
            subprocess.run(
                [
                    str(prpl),
                    "build",
                    "--optimize",
                    "--tree-shake",
                    str(EXAMPLE_DIR / "server" / "main.prpl"),
                    "-o",
                    str(bin_path),
                ],
                check=True,
            )
            bin_bytes = bin_path.stat().st_size
            prpl_res = run_workload([str(bin_path)], llm_port, 500)

            js_script = tmp_dir / "baseline.js"
            js_script.write_text(JS_OPENCODE_BASELINE)

            baselines: dict[str, object] = {}
            bun_bin = shutil.which("bun")
            if bun_bin:
                baselines["bun"] = run_workload([bun_bin, "run", str(js_script)], llm_port, 500)
            node_bin = shutil.which("node")
            if node_bin:
                baselines["node"] = run_workload([node_bin, str(js_script)], llm_port, 500)
    finally:
        llm_srv.shutdown()

    hwm_bytes = int(prpl_res["os_vm_hwm_peak_rss_bytes"])
    receipt = {
        "benchmark": "opencode_server_1_to_1",
        "requests": 500,
        "memory_limit_bytes": 4 * 1024 * 1024,
        "prpl": {
            "binary_bytes": bin_bytes,
            **prpl_res,
            "within_4mb_os_rss": hwm_bytes <= 4 * 1024 * 1024,
        },
        "baselines": baselines,
    }
    RECEIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    assert hwm_bytes <= 4 * 1024 * 1024, f"PRPL Peak RSS exceeded 4MB: {hwm_bytes}"
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

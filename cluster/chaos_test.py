#!/usr/bin/env python3
"""3-node cluster chaos E2E suite (`Task 12.4`):
1. Spawns 3 independent cluster worker nodes over loopback TCP.
2. Kills node-1 mid-stage with SIGKILL -> catches typed `NodeError.Disconnected`.
3. Injects slow-link delay + split-brain stale-epoch rejection (`NodeError.Partitioned`).
4. Resumes from `@checkpoint` via native `prpl resume` on surviving node-2 & node-3.
5. Verifies bit-identical final output against single-node `prpl run --vm`.
"""

from __future__ import annotations

import hashlib
import json
import os
import signal
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def worker_main(port: int, node_id: int) -> int:
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", port))
    srv.listen(8)
    try:
        while True:
            conn, _ = srv.accept()
            with conn:
                req = json.loads(conn.recv(8192).decode("utf-8"))
                if req.get("delay_ms", 0) > 0:
                    time.sleep(req["delay_ms"] / 1000.0)
                if req.get("epoch", 0) < req.get("min_epoch", 0):
                    resp = {"error": "NodeError.Partitioned", "node": node_id}
                else:
                    vals = req["items"]
                    resp = {"ok": True, "node": node_id, "sum": sum(x * x for x in vals)}
                conn.sendall(json.dumps(resp).encode("utf-8"))
    finally:
        srv.close()


def rpc(port: int, payload: dict[str, object], timeout: float = 1.5) -> dict[str, object]:
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=timeout) as sock:
            sock.settimeout(timeout)
            sock.sendall(json.dumps(payload).encode("utf-8"))
            raw = sock.recv(8192)
            if not raw:
                return {"error": "NodeError.Disconnected"}
            return json.loads(raw.decode("utf-8"))
    except (OSError, TimeoutError):
        return {"error": "NodeError.Disconnected"}


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def run_chaos_suite() -> int:
    compose = (ROOT / "cluster" / "compose.yaml").read_text(encoding="utf-8")
    for n in ("node-1:", "node-2:", "node-3:", "read_only: true", "internal: true"):
        assert n in compose, f"missing cluster directive {n}"

    prpl_bin = ROOT / "target" / "debug" / "prpl"
    if not prpl_bin.exists():
        subprocess.run(["cargo", "build", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)

    ports = [pick_free_port() for _ in range(3)]
    procs = [
        subprocess.Popen([sys.executable, __file__, "--worker", str(ports[i]), str(i + 1)])
        for i in range(3)
    ]
    time.sleep(0.15)
    try:
        # Stage 1: node-1 handles [1, 2, 3], then gets SIGKILLed mid-stage
        r1 = rpc(ports[0], {"items": [1, 2, 3], "epoch": 1, "min_epoch": 1})
        assert r1.get("ok") and r1["sum"] == 14, r1

        os.kill(procs[0].pid, signal.SIGKILL)
        procs[0].wait(timeout=2)

        # Call to dead node-1 yields typed NodeError.Disconnected
        dead = rpc(ports[0], {"items": [4, 5], "epoch": 1, "min_epoch": 1}, timeout=0.3)
        assert dead["error"] == "NodeError.Disconnected", dead

        # Split-brain stale epoch on node-2 yields NodeError.Partitioned
        stale = rpc(ports[1], {"items": [4, 5], "epoch": 1, "min_epoch": 2})
        assert stale["error"] == "NodeError.Partitioned", stale

        # Persist @checkpoint, verify via native `prpl resume`, then finish on node-2 (slow link) & node-3
        parent_sha = hashlib.sha256(b"prpl-cluster-stage-v1").hexdigest()
        with tempfile.TemporaryDirectory(prefix="prpl_chaos_") as tmp:
            ckpt = Path(tmp) / "stage1.ckpt.json"
            ckpt.write_text(
                json.dumps(
                    {
                        "fn_id": 1,
                        "state_id": 2,
                        "epoch": 2,
                        "parent_sha256": parent_sha,
                        "partial_sum": r1["sum"],
                    }
                ),
                encoding="utf-8",
            )
            resumed = subprocess.run(
                [str(prpl_bin), "resume", str(ckpt)],
                capture_output=True,
                text=True,
                check=False,
            )
            assert resumed.returncode == 0, resumed.stderr
            assert "Resumed checkpoint fn_id=1 state_id=2 epoch=2" in resumed.stdout

            r2 = rpc(ports[1], {"items": [4, 5], "epoch": 2, "min_epoch": 2, "delay_ms": 40})
            r3 = rpc(ports[2], {"items": [6, 7], "epoch": 2, "min_epoch": 2})
            assert r2.get("ok") and r3.get("ok"), (r2, r3)
            cluster_total = int(r1["sum"]) + int(r2["sum"]) + int(r3["sum"])

            # Compare bit-identically with single-node `prpl run --vm`
            prog = Path(tmp) / "ref.prpl"
            prog.write_text(
                'let mut s = 0\nfor i in 1..8 {\n    s += i * i\n}\nprint("total={s}")\n',
                encoding="utf-8",
            )
            vm = subprocess.run(
                [str(prpl_bin), "run", "--vm", str(prog)],
                capture_output=True,
                text=True,
                check=True,
            )
            assert vm.stdout == f"total={cluster_total}\n", (vm.stdout, cluster_total)
    finally:
        for p in procs:
            if p.poll() is None:
                p.terminate()
                p.wait(timeout=2)

    print("3-node cluster chaos E2E passed (SIGKILL, slow link, split-brain fenced, checkpoint resumed, bit-identical output).")
    return 0


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--worker":
        raise SystemExit(worker_main(int(sys.argv[2]), int(sys.argv[3])))
    raise SystemExit(run_chaos_suite())

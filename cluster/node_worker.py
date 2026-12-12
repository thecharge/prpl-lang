#!/usr/bin/env python3
"""PRPL cluster node worker daemon (`Task 12.4`, hardened in `Task 16.5`):
executes authenticated PRPL stage chunks and verified `prpl resume` inside
hardened rootless Docker Compose containers (`node-1..3`)."""

from __future__ import annotations

import hashlib
import hmac
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def _verify_auth(req: dict[str, object], token: str) -> bool:
    if not token:
        return True
    provided = str(req.get("auth_hmac", ""))
    canonical = json.dumps(
        {k: v for k, v in req.items() if k != "auth_hmac"},
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    expected = hmac.new(token.encode("utf-8"), canonical, hashlib.sha256).hexdigest()
    return hmac.compare_digest(provided, expected)


def run_prpl_stage(prpl_bin: str, items: list[int]) -> int:
    if len(items) > 100_000:
        raise ValueError("stage batch exceeds 100,000 items")
    clean = [int(x) for x in items]
    arr = ", ".join(str(x) for x in clean)
    src = (
        f"let xs = [{arr}]\n"
        "let mut s = 0\n"
        "for x in xs {\n"
        "    s += x * x\n"
        "}\n"
        "print(s)\n"
    )
    with tempfile.NamedTemporaryFile("w", suffix=".prpl", dir="/tmp", delete=False) as tf:
        tf.write(src)
        tmp_path = tf.name
    try:
        proc = subprocess.run(
            [prpl_bin, "run", "--vm", "--sandbox", tmp_path],
            capture_output=True,
            text=True,
            check=True,
            timeout=15,
        )
        return int(proc.stdout.strip())
    finally:
        Path(tmp_path).unlink(missing_ok=True)


def run_prpl_resume(prpl_bin: str, ckpt: dict[str, object], min_epoch: int) -> tuple[int, str]:
    if not isinstance(ckpt, dict):
        return 3, "NodeError.CorruptCheckpoint: checkpoint must be an object"
    if "program_path" in ckpt:
        # Never allow remote requests to point at arbitrary filesystem files.
        return 3, "NodeError.CorruptCheckpoint: remote program_path execution forbidden"
    with tempfile.NamedTemporaryFile("w", suffix=".ckpt.json", dir="/tmp", delete=False) as tf:
        json.dump(ckpt, tf)
        tmp_path = tf.name
    try:
        proc = subprocess.run(
            [prpl_bin, "resume", tmp_path, "--min-epoch", str(min_epoch)],
            capture_output=True,
            text=True,
            check=False,
            timeout=15,
        )
        return proc.returncode, (proc.stdout + proc.stderr).strip()
    finally:
        Path(tmp_path).unlink(missing_ok=True)


def main() -> int:
    node_id = int(os.environ.get("PRPL_NODE_ID", "1"))
    port = int(os.environ.get("PRPL_PORT", "9101"))
    prpl_bin = os.environ.get("PRPL_BIN", "/opt/prpl/prpl")
    auth_token = os.environ.get("PRPL_CLUSTER_TOKEN", "")

    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("0.0.0.0", port))
    srv.listen(16)
    sys.stdout.write(f"node-{node_id} listening on 0.0.0.0:{port}\n")
    sys.stdout.flush()

    try:
        while True:
            conn, _ = srv.accept()
            with conn:
                conn.settimeout(10.0)
                raw = conn.recv(65536)
                if not raw:
                    continue
                req = json.loads(raw.decode("utf-8"))
                op = req.get("op", "stage")
                if op == "ping":
                    resp: dict[str, object] = {"ok": True, "node": node_id}
                elif not _verify_auth(req, auth_token):
                    resp = {"ok": False, "error": "NodeError.Unauthorized", "node": node_id}
                elif op == "resume":
                    rc, out = run_prpl_resume(
                        prpl_bin,
                        req["checkpoint"],
                        int(req.get("min_epoch", 0)),
                    )
                    resp = {"ok": rc == 0, "exit_code": rc, "output": out, "node": node_id}
                else:
                    delay_ms = min(max(int(req.get("delay_ms", 0)), 0), 5000)
                    if delay_ms > 0:
                        time.sleep(delay_ms / 1000.0)
                    if int(req.get("epoch", 0)) < int(req.get("min_epoch", 0)):
                        resp = {"error": "NodeError.Partitioned", "node": node_id}
                    else:
                        total = run_prpl_stage(prpl_bin, list(req["items"]))
                        resp = {
                            "ok": True,
                            "node": node_id,
                            "sum": total,
                            "traceparent": req.get("traceparent", ""),
                        }
                conn.sendall(json.dumps(resp).encode("utf-8"))
    finally:
        srv.close()


if __name__ == "__main__":
    raise SystemExit(main())

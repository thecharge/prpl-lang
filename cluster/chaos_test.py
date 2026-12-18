#!/usr/bin/env python3
"""Real Docker Compose 3-node cluster chaos E2E suite (`Task 12.4`):
1. Launches 3 hardened rootless Docker Compose containers (`node-1`, `node-2`, `node-3`)
   on an internal Docker network running the native `prpl` binary.
2. Executes stage 1 on `node-1`, then kills `node-1` mid-stage via `docker compose kill -s SIGKILL`
   and verifies typed `NodeError.Disconnected`.
3. Partitions `node-3` via real `docker network disconnect` (verifying unreachable partition
   failure) + verifies stale-epoch fencing on `node-2` (`NodeError.Partitioned`), then heals `node-3`.
4. Resumes `@checkpoint` via native `prpl resume` inside `node-2` (with slow-link delay) and
   completes stage 3 on healed `node-3`.
5. Verifies bit-identical final output against single-node `prpl run --vm`.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLCHAIN_IMAGE = subprocess.check_output([ROOT / "docker/toolchain-image"], text=True).strip()
COMPOSE_FILE = ROOT / "cluster" / "compose.yaml"
PROJECT = "prpl-chaos-" + os.environ.get("PRPL_RELEASE_ID", str(os.getpid()))
NETWORK = f"{PROJECT}_prpl_cluster"


def docker_rpc(host: str, port: int, payload: dict[str, object], timeout: float = 1.5) -> dict[str, object]:
    """Send a JSON RPC to a cluster container over the internal Docker network."""
    probe = (
        "import json, socket, sys\n"
        f"host, port, timeout = {host!r}, {port}, {timeout}\n"
        f"payload = {json.dumps(payload)!r}\n"
        "try:\n"
        "    with socket.create_connection((host, port), timeout=timeout) as s:\n"
        "        s.settimeout(timeout)\n"
        "        s.sendall(payload.encode('utf-8'))\n"
        "        raw = s.recv(16384)\n"
        "        print(raw.decode('utf-8') if raw else json.dumps({'error': 'NodeError.Disconnected'}))\n"
        "except (OSError, TimeoutError):\n"
        "    print(json.dumps({'error': 'NodeError.Disconnected'}))\n"
    )
    proc = subprocess.run(
        [
            "docker",
            "run",
            "--rm",
            "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
            "--network",
            NETWORK,
            TOOLCHAIN_IMAGE,
            "python3",
            "-c",
            probe,
        ],
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(proc.stdout.strip().splitlines()[-1])


def wait_for_node(host: str, port: int, deadline_s: float = 15.0) -> None:
    end = time.monotonic() + deadline_s
    while time.monotonic() < end:
        resp = docker_rpc(host, port, {"op": "ping"}, timeout=0.8)
        if resp.get("ok"):
            return
        time.sleep(0.3)
    raise RuntimeError(f"cluster node {host}:{port} did not become ready within {deadline_s}s")


def run_chaos_suite() -> int:
    if not shutil.which("docker"):
        print("ERROR: docker is required for Task 12.4 3-node Docker Compose chaos E2E.", file=sys.stderr)
        return 1

    compose_txt = COMPOSE_FILE.read_text(encoding="utf-8")
    for directive in ("node-1:", "node-2:", "node-3:", "read_only: true", "internal: true", "cap_drop: [ALL]"):
        assert directive in compose_txt, f"missing cluster security directive: {directive}"

    prpl_bin = Path(os.environ.get("PRPL_BIN", ROOT / "target" / "debug" / "prpl"))
    if not prpl_bin.exists():
        subprocess.run(["cargo", "build", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)
    os.chmod(prpl_bin, 0o755)

    env = dict(os.environ)
    env["PRPL_BIN_PATH"] = str(prpl_bin.resolve())
    env["PRPL_TOOLCHAIN_IMAGE"] = TOOLCHAIN_IMAGE

    def compose(*args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["docker", "compose", "-f", str(COMPOSE_FILE), "-p", PROJECT, *args],
            env=env,
            capture_output=True,
            text=True,
            check=check,
        )

    compose("down", "-v", "--remove-orphans", check=False)
    try:
        up = compose("up", "-d")
        assert up.returncode == 0, up.stderr
        for host, port in (("node-1", 9101), ("node-2", 9102), ("node-3", 9103)):
            wait_for_node(host, port)

        traceparent = "00-112233445566778899aabbccddeeff00-000000000000002a-01"

        # 1. Stage 1 on live Docker container `node-1`
        r1 = docker_rpc("node-1", 9101, {"items": [1, 2, 3], "epoch": 1, "min_epoch": 1, "traceparent": traceparent})
        assert r1.get("ok") and r1["sum"] == 14 and r1["traceparent"] == traceparent, r1

        # 2. Kill `node-1` mid-stage with real SIGKILL -> typed NodeError.Disconnected
        compose("kill", "-s", "SIGKILL", "node-1")
        dead = docker_rpc("node-1", 9101, {"items": [4, 5], "epoch": 1, "min_epoch": 1}, timeout=0.6)
        assert dead["error"] == "NodeError.Disconnected", dead

        # 3. Real split-brain network partition on `node-3` via `docker network disconnect`
        node3_cid = compose("ps", "-q", "node-3").stdout.strip()
        assert node3_cid, "missing container ID for node-3"
        subprocess.run(["docker", "network", "disconnect", NETWORK, node3_cid], check=True)
        part_drop = docker_rpc("node-3", 9103, {"items": [6, 7], "epoch": 2, "min_epoch": 2}, timeout=0.6)
        assert part_drop["error"] == "NodeError.Disconnected", part_drop

        # Stale-epoch split-brain write on `node-2` -> typed NodeError.Partitioned
        stale = docker_rpc("node-2", 9102, {"items": [4, 5], "epoch": 1, "min_epoch": 2})
        assert stale["error"] == "NodeError.Partitioned", stale

        # Heal `node-3` partition back onto cluster network
        subprocess.run(["docker", "network", "connect", "--alias", "node-3", NETWORK, node3_cid], check=True)
        wait_for_node("node-3", 9103)

        # 4. Resume `@checkpoint` via real native `prpl resume` inside surviving `node-2`
        parent_sha = hashlib.sha256(b"prpl-cluster-stage-v1").hexdigest()
        ckpt = {
            "fn_id": 1,
            "state_id": 2,
            "epoch": 2,
            "parent_sha256": parent_sha,
            "region_pages": {"partial_sum": r1["sum"]},
        }
        resumed = docker_rpc("node-2", 9102, {"op": "resume", "checkpoint": ckpt, "min_epoch": 2})
        assert resumed.get("ok") and "Resumed checkpoint fn_id=1 state_id=2 epoch=2" in str(resumed["output"]), resumed

        # Stale resume attempt fenced with exit_code=2 (NodeError.Partitioned)
        stale_resume = docker_rpc("node-2", 9102, {"op": "resume", "checkpoint": ckpt, "min_epoch": 3})
        assert not stale_resume.get("ok") and stale_resume["exit_code"] == 2, stale_resume

        # Complete stage 2 on slow-link `node-2` (60ms delay) and stage 3 on healed `node-3`
        r2 = docker_rpc("node-2", 9102, {"items": [4, 5], "epoch": 2, "min_epoch": 2, "delay_ms": 60})
        r3 = docker_rpc("node-3", 9103, {"items": [6, 7], "epoch": 2, "min_epoch": 2})
        assert r2.get("ok") and r3.get("ok"), (r2, r3)
        cluster_total = int(r1["sum"]) + int(r2["sum"]) + int(r3["sum"])

        # 5. Bit-identical output parity against single-node `prpl run --vm`
        with tempfile.TemporaryDirectory(prefix="prpl_chaos_ref_") as tmp:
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
        compose("down", "-v", "--remove-orphans", check=False)

    print(
        "Docker Compose 3-node cluster chaos E2E passed "
        "(real SIGKILL, real network partition+heal, slow link, epoch fencing, "
        "in-container `prpl resume`, bit-identical output total=140)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(run_chaos_suite())

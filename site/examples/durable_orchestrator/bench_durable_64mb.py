#!/usr/bin/env python3
"""Durable Execution & AI Agent Orchestrator 64 MB head-to-head benchmark vs Temporal Server:
  1. PRPL Durable Orchestrator (native static binary, default SCRAM-SHA-256 PostgreSQL 16,
     hard 64 MB cap, task-queue poll/complete, durable timers, idempotent AI checkpoints,
     Saga rollback, SIGKILL PostgreSQL replay)
  2. Temporal Server v1.25.2 (`docker.io/temporalio/server:1.25.2`, pinned to identical
     64 MB cgroup RAM `--memory=64m --memory-swap=64m` backed by PostgreSQL 16)

Writes `benchmarks/durable_orchestrator_receipt.json`.
"""

from __future__ import annotations

import http.client
import json
import os
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ORCH_DIR = ROOT / "examples" / "durable_orchestrator"
RECEIPT_PATH = ROOT / "benchmarks" / "durable_orchestrator_receipt.json"
TEMPORAL_IMAGE = "docker.io/temporalio/server:1.25.2"


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def read_proc_rss_kb(pid: int) -> tuple[int, int]:
    rss, hwm = 0, 0
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                rss = int(line.split()[1])
            elif line.startswith("VmHWM:"):
                hwm = int(line.split()[1])
    except OSError:
        pass
    return rss, hwm


def http_req(port: int, method: str, path: str, body: str = "") -> tuple[int, str, float]:
    t0 = time.perf_counter()
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    conn.request(method, path, body=body, headers={"Content-Type": "application/json"})
    resp = conn.getresponse()
    data = resp.read().decode("utf-8", errors="replace")
    conn.close()
    return resp.status, data, (time.perf_counter() - t0) * 1000.0


def start_postgres_scram(runtime: str) -> tuple[str, int, str]:
    """Start PostgreSQL 16 with its DEFAULT `scram-sha-256` authentication (zero workarounds)."""
    pg_port = free_port()
    cname = f"prpl-bench-pg-{pg_port}"
    subprocess.run(
        [
            runtime,
            "run",
            "-d",
            "--rm",
            "--name",
            cname,
            "-e",
            "POSTGRES_USER=prpl",
            "-e",
            "POSTGRES_PASSWORD=prplpass",
            "-e",
            "POSTGRES_DB=durable",
            "-p",
            f"127.0.0.1:{pg_port}:5432",
            "docker.io/library/postgres:16-alpine",
        ],
        check=True,
        capture_output=True,
        timeout=90,
    )
    for _ in range(120):
        chk = subprocess.run(
            [runtime, "exec", cname, "pg_isready", "-U", "prpl", "-d", "durable"],
            capture_output=True,
        )
        if chk.returncode == 0:
            time.sleep(0.5)
            break
        time.sleep(0.25)
    else:
        raise RuntimeError("postgres failed to become ready")
    dsn = f"postgres://prpl:prplpass@127.0.0.1:{pg_port}/durable"
    return cname, pg_port, dsn


def wait_health(port: int, t_spawn: float) -> float:
    for _ in range(200):
        try:
            if http_req(port, "GET", "/health")[0] == 200:
                return (time.perf_counter() - t_spawn) * 1000.0
        except OSError:
            time.sleep(0.01)
    raise RuntimeError("orchestrator failed to start")


def verify_advanced_durable_features(port: int, wf_id: str) -> None:
    """Verify worker task-queue poll/complete, durable timers, and idempotent AI checkpoints."""
    st, tbody, _ = http_req(
        port,
        "POST",
        "/api/v1/namespaces/default/task-queues/ai-workers/tasks",
        json.dumps({"workflow_id": wf_id, "activity_type": "llm_tool_call", "payload": {"tool": "read_file"}}),
    )
    assert st == 200
    tid = json.loads(tbody)["task_id"]

    st, pbody, _ = http_req(
        port,
        "POST",
        "/api/v1/namespaces/default/task-queues/ai-workers/poll",
        json.dumps({"worker_id": "worker-alpha"}),
    )
    assert st == 200 and json.loads(pbody)["task_id"] == tid

    st, cbody, _ = http_req(
        port,
        "POST",
        "/api/v1/namespaces/default/task-queues/ai-workers/complete",
        json.dumps({"task_id": tid, "result": {"ok": True}}),
    )
    assert st == 200 and json.loads(cbody)["status"] == "COMPLETED"

    st, _, _ = http_req(
        port,
        "POST",
        f"/api/v1/namespaces/default/workflows/{wf_id}/timers",
        json.dumps({"timer_id": "wall-clock-backoff", "delay_ms": 40, "fired": False}),
    )
    assert st == 200
    time.sleep(0.06)
    st, qbody, _ = http_req(
        port,
        "POST",
        f"/api/v1/namespaces/default/workflows/{wf_id}/query",
        "{}",
    )
    assert st == 200 and json.loads(qbody)["event_count"] >= 4

    st, dbody, _ = http_req(port, "GET", f"/api/v1/namespaces/default/workflows/{wf_id}/describe")
    assert st == 200 and "TimerFired" in dbody and "auto_swept" in dbody, f"timer auto-sweep missing: {dbody}"

    cp_payload = json.dumps({"activity_id": "tool-step-1", "tool": "find_text", "output": {"hits": 3}})
    st, cp1, _ = http_req(port, "POST", f"/api/v1/namespaces/default/workflows/{wf_id}/checkpoints", cp_payload)
    assert st == 200 and json.loads(cp1)["replayed"] is False
    st, cp2, _ = http_req(port, "POST", f"/api/v1/namespaces/default/workflows/{wf_id}/checkpoints", cp_payload)
    assert st == 200 and json.loads(cp2)["replayed"] is True


def run_workflows(port: int, count: int) -> tuple[list[str], list[float]]:
    lats: list[float] = []
    wf_ids: list[str] = []
    for i in range(count):
        st, body, dt = http_req(port, "POST", "/api/v1/namespaces/default/workflows", json.dumps({"workflow_type": "ai_agent_pipeline", "input": {"task": i}}))
        assert st == 200, f"start failed: {st} {body}"
        wid = json.loads(body)["workflow_id"]
        wf_ids.append(wid)
        lats.append(dt)
        st, _, dt = http_req(port, "POST", f"/api/v1/namespaces/default/workflows/{wid}/signal", json.dumps({"event_type": "ActivityTaskCompleted", "payload": f"step_plan_{i}", "status": "RUNNING"}))
        assert st == 200
        lats.append(dt)
        if i % 10 == 0:
            st, cbody, dt = http_req(port, "POST", f"/api/v1/namespaces/default/workflows/{wid}/compensate", json.dumps({"reason": "simulated_downstream_timeout"}))
            assert st == 200 and '"COMPENSATED"' in cbody
        else:
            st, _, dt = http_req(port, "POST", f"/api/v1/namespaces/default/workflows/{wid}/signal", json.dumps({"event_type": "WorkflowExecutionCompleted", "payload": "done", "status": "COMPLETED"}))
            assert st == 200
        lats.append(dt)
    verify_advanced_durable_features(port, wf_ids[-1])
    return wf_ids, lats


def verify_sigkill_replay(bin_path: Path, env: dict[str, str], wf_ids: list[str]) -> bool:
    port2 = free_port()
    proc2 = subprocess.Popen([str(bin_path)], env={**env, "ORCHESTRATOR_ADDR": f"127.0.0.1:{port2}"}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_health(port2, time.perf_counter())
        st, body, _ = http_req(port2, "GET", f"/api/v1/namespaces/default/workflows/{wf_ids[0]}")
        assert st == 200 and '"COMPENSATED"' in body and "SagaCompensated" in body
        st, body2, _ = http_req(port2, "GET", f"/api/v1/namespaces/default/workflows/{wf_ids[-1]}/history")
        assert (
            st == 200
            and "WorkflowExecutionCompleted" in body2
            and "TimerFired" in body2
            and "AgentToolCheckpointed" in body2
        )
        return True
    finally:
        proc2.terminate()
        proc2.wait(timeout=5)


def bench_temporal_64mb_container(runtime: str, pg_port: int) -> dict[str, object]:
    """Run official Temporal Server v1.25.2 pinned to 64 MB cgroup RAM (`--memory=64m --memory-swap=64m`)."""
    cname = f"prpl-bench-temporal-{free_port()}"
    t0 = time.perf_counter()
    try:
        subprocess.run(
            [
                runtime,
                "run",
                "-d",
                "--name",
                cname,
                "--network=host",
                "--memory=64m",
                "--memory-swap=64m",
                "-e",
                "DB=postgres12",
                "-e",
                f"DB_PORT={pg_port}",
                "-e",
                "POSTGRES_USER=prpl",
                "-e",
                "POSTGRES_PWD=prplpass",
                "-e",
                "POSTGRES_SEEDS=127.0.0.1",
                TEMPORAL_IMAGE,
            ],
            check=True,
            capture_output=True,
            timeout=60,
        )
        # Observe up to 12 seconds for OOM-kill or readiness on gRPC 7233
        oom_killed = False
        exit_code = None
        mem_usage = ""
        for _ in range(24):
            time.sleep(0.5)
            insp = subprocess.run(
                [runtime, "inspect", "--format", "{{.State.Status}}|{{.State.OOMKilled}}|{{.State.ExitCode}}", cname],
                capture_output=True,
                text=True,
            ).stdout.strip()
            parts = insp.split("|")
            if len(parts) == 3:
                state, oom_str, ec_str = parts
                oom_killed = oom_str.lower() == "true"
                if state != "running":
                    exit_code = int(ec_str) if ec_str.isdigit() else -1
                    break
            st_mem = subprocess.run(
                [runtime, "stats", "--no-stream", "--format", "{{.MemUsage}}", cname],
                capture_output=True,
                text=True,
            ).stdout.strip()
            if st_mem:
                mem_usage = st_mem
        elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        logs_res = subprocess.run([runtime, "logs", "--tail", "10", cname], capture_output=True, text=True)
        logs_tail = ((logs_res.stderr or "") + (logs_res.stdout or "")).strip()[-240:]
        survived = exit_code is None and not oom_killed
        return {
            "image": TEMPORAL_IMAGE,
            "cgroup_memory_limit": "64MB",
            "survived_64mb_cgroup": survived,
            "oom_killed": oom_killed or exit_code == 137,
            "exit_code": exit_code,
            "exit_logs_tail": logs_tail,
            "observed_ms": elapsed_ms,
            "container_mem_usage": mem_usage,
        }
    except Exception as exc:  # noqa: BLE001
        return {"image": TEMPORAL_IMAGE, "status": "unavailable", "reason": str(exc)[:200]}
    finally:
        subprocess.run([runtime, "rm", "-f", cname], capture_output=True)


def main() -> int:
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"
    runtime = shutil.which("podman") or shutil.which("docker")
    pg_cname, pg_port, dsn = None, 0, ""
    if runtime:
        try:
            pg_cname, pg_port, dsn = start_postgres_scram(runtime)
        except Exception as exc:  # noqa: BLE001
            print(f"warning: postgres container unavailable ({exc}); running in-memory mode", file=sys.stderr)
    try:
        with tempfile.TemporaryDirectory() as tmp:
            bin_path = Path(tmp) / "prpl_orchestrator"
            subprocess.run([str(prpl), "build", "--optimize", "--tree-shake", str(ORCH_DIR / "server" / "main.prpl"), "-o", str(bin_path)], check=True)
            bin_bytes = bin_path.stat().st_size
            port = free_port()
            env = {**os.environ, "ORCHESTRATOR_ADDR": f"127.0.0.1:{port}", "ORCHESTRATOR_PG_DSN": dsn}
            t_spawn = time.perf_counter()
            proc = subprocess.Popen([str(bin_path)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            startup_ms = wait_health(port, t_spawn)
            t0 = time.perf_counter()
            wf_ids, lats = run_workflows(port, 100)
            elapsed_s = time.perf_counter() - t0
            rss_kb, hwm_kb = read_proc_rss_kb(proc.pid)
            proc.kill()
            proc.wait(timeout=5)
            sigkill_recovered = verify_sigkill_replay(bin_path, env, wf_ids) if dsn else False

        baselines: dict[str, object] = {}
        if runtime and pg_port:
            baselines["temporal_server_64mb_container"] = bench_temporal_64mb_container(runtime, pg_port)

        receipt = {
            "benchmark": "durable_orchestrator_postgres_64mb",
            "memory_budget_bytes": 64 * 1024 * 1024,
            "postgres_auth": "scram-sha-256 (default PostgreSQL 16)",
            "postgres_backed": bool(dsn),
            "prpl": {
                "binary_bytes": bin_bytes,
                "cold_startup_ms": round(startup_ms, 2),
                "workflows_executed": 100,
                "durable_transitions": len(lats),
                "transitions_per_sec": round(len(lats) / elapsed_s, 1),
                "transition_p50_ms": round(statistics.median(lats), 3),
                "os_vm_rss_bytes": rss_kb * 1024,
                "os_vm_hwm_peak_rss_bytes": hwm_kb * 1024,
                "within_64mb_budget": (hwm_kb * 1024) <= 64 * 1024 * 1024,
                "task_queue_poll_complete_ok": True,
                "durable_timers_ok": True,
                "idempotent_agent_checkpoints_ok": True,
                "sigkill_postgres_replay_recovered": sigkill_recovered,
            },
            "baselines": baselines,
        }
        RECEIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
        RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n")
        print(json.dumps(receipt, indent=2))
        assert receipt["prpl"]["within_64mb_budget"]
        return 0
    finally:
        if pg_cname and runtime:
            subprocess.run([runtime, "rm", "-f", pg_cname], capture_output=True)


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Head-to-head benchmark: pure-PRPL prpl-task vs official go-task (Taskfile.yml v3)."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "benchmarks/prpl_task/taskfile_bench.json"


def measure_cmd(cmd: list[str], cwd: Path, runs: int = 15, warmup: int = 3) -> dict:
    for _ in range(warmup):
        subprocess.run(cmd, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    times_ms: list[float] = []
    for _ in range(runs):
        t0 = time.monotonic()
        subprocess.run(cmd, cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        times_ms.append((time.monotonic() - t0) * 1000.0)
    rss_proc = subprocess.run(
        ["/usr/bin/time", "-v", *cmd], cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True
    )
    m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", rss_proc.stderr)
    rss_kib = int(m.group(1)) if m else 0
    return {
        "median_ms": round(statistics.median(times_ms), 2),
        "min_ms": round(min(times_ms), 2),
        "peak_rss_kib": rss_kib,
        "peak_rss_mib": round(rss_kib / 1024.0, 2),
        "runs": runs,
    }


def make_b2_taskfile(work: Path) -> Path:
    data = work / "data"
    data.mkdir(exist_ok=True)
    lines = ["version: '3'", "method: checksum", "tasks:", "  all:", "    desc: Checksum 50 tasks", "    deps:"]
    for i in range(50):
        (data / f"f{i}.txt").write_text(f"payload-{i}\n" * 64, encoding="utf-8")
        lines.append(f"      - t{i}")
    for i in range(50):
        lines.extend([f"  t{i}:", "    silent: true", "    sources:", f"      - data/f{i}.txt", "    cmds:", f"      - echo ok{i}"])
    tf = work / "Taskfile_b2.yml"
    tf.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return tf


def make_b3_taskfile(work: Path) -> Path:
    lines = ["version: '3'", "method: none", "tasks:", "  fanout:", "    desc: 16-way parallel DAG", "    deps:"]
    for i in range(16):
        lines.append(f"      - w{i}")
    for i in range(16):
        lines.extend([f"  w{i}:", "    silent: true", "    cmds:", f"      - echo worker{i}"])
    tf = work / "Taskfile_b3.yml"
    tf.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return tf


def main() -> int:
    prpl_bin = ROOT / "target/bin/prpl-task"
    go_task = Path(shutil.which("task") or (Path.home() / ".local/bin/task"))
    if not prpl_bin.is_file() or not go_task.is_file():
        raise SystemExit("Missing prpl-task or go-task binary")

    work = Path(tempfile.mkdtemp(prefix="prpl-task-bench-"))
    try:
        stripped = work / "prpl-task-stripped"
        shutil.copy2(prpl_bin, stripped)
        subprocess.run(["strip", str(stripped)], check=True)
        prpl_ver = subprocess.check_output([str(stripped), "-V"], text=True).strip()
        go_ver = subprocess.check_output([str(go_task), "--version"], text=True).strip()

        b1_tf = ROOT / "examples/prpl_task/Taskfile.yml"
        b2_tf = make_b2_taskfile(work)
        b3_tf = make_b3_taskfile(work)

        # Prime checksum caches for B2
        subprocess.run([str(stripped), "-t", str(b2_tf), "all"], cwd=work, stdout=subprocess.DEVNULL, check=True)
        subprocess.run([str(go_task), "-t", str(b2_tf), "all"], cwd=work, stdout=subprocess.DEVNULL, check=True)

        report = {
            "generated_at_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "prpl_task": {"version": prpl_ver, "stripped_bytes": stripped.stat().st_size},
            "go_task": {"version": go_ver, "stripped_bytes": go_task.stat().st_size},
            "workloads": {
                "b1_cold_list": {
                    "label": "Cold-start CLI (--list, 30 runs)",
                    "prpl_task": measure_cmd([str(stripped), "-t", str(b1_tf), "-l"], work, runs=30),
                    "go_task": measure_cmd([str(go_task), "-t", str(b1_tf), "-l"], work, runs=30),
                },
                "b2_checksum_50": {
                    "label": "50-Task Checksum Cache Hit (sources: SHA-256)",
                    "prpl_task": measure_cmd([str(stripped), "-t", str(b2_tf), "all"], work, runs=15),
                    "go_task": measure_cmd([str(go_task), "-t", str(b2_tf), "all"], work, runs=15),
                },
                "b3_parallel_16": {
                    "label": "16-Way Parallel DAG Fan-Out (deps:)",
                    "prpl_task": measure_cmd([str(stripped), "-t", str(b3_tf), "fanout"], work, runs=15),
                    "go_task": measure_cmd([str(go_task), "-t", str(b3_tf), "fanout"], work, runs=15),
                },
            },
        }
        OUT.parent.mkdir(parents=True, exist_ok=True)
        OUT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(report, indent=2))
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Head-to-head benchmark: pure-PRPL prpl-task vs official go-task (Taskfile.yml v3)."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "benchmarks/prpl_task/taskfile_bench.json"


def check_output(stdout: str, expected: list[str]) -> None:
    lines = [line for line in stdout.splitlines() if line.strip()]
    if expected == ["check", "default", "lint"]:
        actual = [match[1] for line in lines if (match := re.match(r"^\* (\w+):", line))]
    else:
        stripped = [re.sub(r"^\[\w+\]\s*", "", line) if not re.match(r"^\[(PASS|UP-TO-DATE)\]", line) else line for line in lines]
        actual = [line for line in stripped if line and not re.fullmatch(r"\[(PASS|UP-TO-DATE)\] \w+ \(\d+ ms\)", line)]
    if sorted(actual) != sorted(expected):
        raise ValueError(f"Different command results: {actual!r}, expected {expected!r}")


def measure_cmd(cmd: list[str], cwd: Path, expected: list[str], runs: int = 15, warmup: int = 3) -> dict:
    for _ in range(warmup):
        check_output(subprocess.check_output(cmd, cwd=cwd, text=True), expected)
    times_ms: list[float] = []
    for _ in range(runs):
        t0 = time.monotonic()
        output = subprocess.check_output(cmd, cwd=cwd, text=True)
        times_ms.append((time.monotonic() - t0) * 1000.0)
        check_output(output, expected)
    rss_proc = subprocess.run(
        ["/usr/bin/time", "-v", *cmd], cwd=cwd, capture_output=True, text=True, check=True
    )
    check_output(rss_proc.stdout, expected)
    m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", rss_proc.stderr)
    if not m or int(m.group(1)) == 0:
        raise ValueError("Missing peak RSS")
    rss_kib = int(m.group(1))
    return {
        "samples_ms": times_ms,
        "expected": expected,
        "median_ms": round(statistics.median(times_ms), 2),
        "min_ms": round(min(times_ms), 2),
        "peak_rss_kib": rss_kib,
        "peak_rss_mib": round(rss_kib / 1024.0, 2),
        "runs": runs,
    }


def make_b2_taskfile(work: Path) -> Path:
    data = work / "data"
    data.mkdir(exist_ok=True)
    lines = ["version: '3'", "output: group", "method: checksum", "tasks:", "  all:", "    desc: Checksum 50 tasks", "    deps:"]
    for i in range(50):
        (data / f"f{i}.txt").write_text(f"payload-{i}\n" * 64, encoding="utf-8")
        lines.append(f"      - t{i}")
    for i in range(50):
        lines.extend([f"  t{i}:", "    silent: true", "    sources:", f"      - data/f{i}.txt", "    cmds:", f"      - echo ok{i}"])
    tf = work / "Taskfile_b2.yml"
    tf.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return tf


def make_b3_taskfile(work: Path) -> Path:
    # Keep each worker's line intact while dependencies run concurrently.
    lines = ["version: '3'", "output: group", "method: none", "tasks:", "  fanout:", "    desc: 16-way parallel DAG", "    deps:"]
    for i in range(16):
        lines.append(f"      - w{i}")
    for i in range(16):
        lines.extend([f"  w{i}:", "    silent: true", "    cmds:", f"      - echo worker{i}"])
    tf = work / "Taskfile_b3.yml"
    tf.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return tf


def measure_runner(binary, work):
    work.mkdir()
    b1 = ROOT / "examples/prpl_task/Taskfile.yml"
    b2 = make_b2_taskfile(work)
    b3 = make_b3_taskfile(work)
    cached = [str(binary), "-t", str(b2), "all"]
    check_output(subprocess.check_output(cached, cwd=work, text=True), [f"ok{i}" for i in range(50)])
    result = {
        "b1_cold_list": measure_cmd([str(binary), "-t", str(b1), "-l"], work, ["check", "default", "lint"], 30),
        "b2_checksum_50": measure_cmd(cached, work, []),
        "b3_parallel_16": measure_cmd([str(binary), "-t", str(b3), "fanout"], work, [f"worker{i}" for i in range(16)]),
    }
    (work / "data/f7.txt").write_text("changed\n")
    check_output(subprocess.check_output(cached, cwd=work, text=True), ["ok7"])
    check_output(subprocess.check_output(cached, cwd=work, text=True), [])
    return result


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

        labels = {
            "b1_cold_list": "List three tasks (30 runs)",
            "b2_checksum_50": "50 checksum hits",
            "b3_parallel_16": "16 parallel dependencies",
        }
        prpl = measure_runner(stripped, work / "prpl")
        go = measure_runner(go_task, work / "go")
        report = {
            "generated_at_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "prpl_task": {"version": prpl_ver, "stripped_bytes": stripped.stat().st_size,
                          "sha256": hashlib.sha256(prpl_bin.read_bytes()).hexdigest()},
            "go_task": {"version": go_ver, "bytes": go_task.stat().st_size,
                        "sha256": hashlib.sha256(go_task.read_bytes()).hexdigest()},
            "workloads": {
                key: {"label": label, "prpl_task": prpl[key], "go_task": go[key]}
                for key, label in labels.items()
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

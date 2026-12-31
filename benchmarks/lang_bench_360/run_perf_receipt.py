#!/usr/bin/env python3
"""Measure and record W1 cold compile, W5 peak RSS (PERF-2), and W4 shared-table (PERF-3)."""
from __future__ import annotations

from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
PRPL_BIN = ROOT / "target/release/prpl"
W1_SRC = ROOT / "lang-bench-360/workloads/w1_ingest/prpl/baseline.prpl"
W5_SRC = ROOT / "lang-bench-360/workloads/w5_edge/prpl/baseline.prpl"
W4_SHARED_SRC = ROOT / "benchmarks/lang_bench_360/w4_shared_table/main.prpl"
OUT_PATH = ROOT / "benchmarks/lang_bench_360/perf_receipt.json"


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def measure_build(src: Path, out_bin: Path) -> float:
    t0 = time.perf_counter()
    subprocess.run([str(PRPL_BIN), "build", str(src), "-o", str(out_bin)], check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    return round((time.perf_counter() - t0) * 1000.0, 2)


def measure_rss_kib(cmd: list[str]) -> tuple[int, float, str]:
    t0 = time.perf_counter()
    proc = subprocess.run(
        ["/usr/bin/time", "-v", *cmd],
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
    match = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", proc.stderr)
    rss_kib = int(match.group(1)) if match else 0
    return rss_kib, elapsed_ms, proc.stdout.strip()


def main() -> int:
    if not PRPL_BIN.is_file():
        raise SystemExit(f"Missing release binary: {PRPL_BIN}")
    version = subprocess.run([str(PRPL_BIN), "--version"], check=True, stdout=subprocess.PIPE, text=True).stdout.strip()
    with tempfile.TemporaryDirectory(prefix="prpl_lb360_") as tmp:
        tmp_dir = Path(tmp)
        w1_bin = tmp_dir / "w1_ingest"
        w5_bin = tmp_dir / "w5_edge"
        w4_bin = tmp_dir / "w4_shared"

        w1_cold_ms = measure_build(W1_SRC, w1_bin)
        w5_cold_ms = measure_build(W5_SRC, w5_bin)
        w4_cold_ms = measure_build(W4_SHARED_SRC, w4_bin)

        w5_rss_kib, w5_run_ms, w5_out = measure_rss_kib([str(w5_bin)])
        w4_rss_kib, w4_run_ms, w4_out = measure_rss_kib([str(w4_bin)])

        receipt = {
            "schema": "prpl.lang_bench_360.perf_receipt.v1",
            "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "compiler_version": version,
            "compiler_sha256": sha256_file(PRPL_BIN),
            "perf_2": {
                "w1_cold_compile_ms": w1_cold_ms,
                "w1_cold_budget_ms": 3000.0,
                "w1_within_budget": w1_cold_ms < 3000.0,
                "w5_cold_compile_ms": w5_cold_ms,
                "w5_binary_bytes": w5_bin.stat().st_size,
                "w5_peak_rss_kib": w5_rss_kib,
                "w5_run_ms": w5_run_ms,
                "w5_stdout": w5_out,
            },
            "perf_3": {
                "variant": "w4_shared_table",
                "threads": 8,
                "compile_ms": w4_cold_ms,
                "run_ms": w4_run_ms,
                "peak_rss_kib": w4_rss_kib,
                "stdout": w4_out,
                "verified": w4_out.startswith("W4_SHARED threads=8 ops=400000 "),
            },
        }
    OUT_PATH.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))
    return 0 if receipt["perf_3"]["verified"] else 1


if __name__ == "__main__":
    raise SystemExit(main())

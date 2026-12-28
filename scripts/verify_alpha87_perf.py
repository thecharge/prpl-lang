#!/usr/bin/env python3
"""Candidate-bound zero-performance-regression benchmark protocol (Task 9.7)."""

import hashlib
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PRPL = Path(os.environ.get("PRPL_BIN", ROOT / "target/release/prpl")).resolve()
OUT = ROOT / "target/delivery/alpha87-perf-protocol.json"

WORKLOADS = {
    "vm_list_lookup_100k": {
        "mode": "vm",
        "max_median_ms": 250.0,
        "expected": "49950000",
        "code": """
let xs = for i in 0..1000 { yield i }
let mut total = 0
for i in 0..100000 {
    total = total + xs[i % 1000]
}
print(`{total}`)
""",
    },
    "c11_packed_search_8k": {
        "mode": "c11",
        "max_median_ms": 120.0,
        "expected": "20000",
        "code": """
use `std/search`
let xs = for i in 0..8000 { yield i * 2 }
let mut found = 0
for i in 0..20000 {
    let idx = search.binary(xs, (i % 8000) * 2) or -1
    if idx >= 0 {
        found = found + 1
    }
}
print(`{found}`)
""",
    },
    "c11_map_set_100k_flat_mem": {
        "mode": "c11",
        "max_median_ms": 300.0,
        "expected": "64",
        "code": """
use `std/map`
let mut m = map.new()
for i in 0..100000 {
    m = map.set(m, `k{i % 64}`, i)
}
print(`{map.len(m)}`)
""",
    },
}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def run_timed(cmd: list[str], expected: str, samples: int = 5) -> dict:
    # Warmup
    w = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    assert w.returncode == 0 and w.stdout.strip() == expected, (w.returncode, w.stdout, w.stderr)
    times_ms = []
    for _ in range(samples):
        t0 = time.perf_counter_ns()
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        dt = (time.perf_counter_ns() - t0) / 1e6
        assert r.returncode == 0 and r.stdout.strip() == expected, (r.returncode, r.stdout, r.stderr)
        times_ms.append(round(dt, 3))
    ordered = sorted(times_ms)
    return {
        "samples_ms": times_ms,
        "p50_ms": round(statistics.median(ordered), 3),
        "p95_ms": ordered[min(len(ordered) - 1, int(0.95 * len(ordered)))],
        "p99_ms": ordered[-1],
    }


def main() -> int:
    assert PRPL.is_file(), f"Missing PRPL binary at {PRPL}"
    report = {
        "candidate": str(PRPL),
        "candidate_sha256": sha256_file(PRPL),
        "platform": platform.platform(),
        "cpu": platform.processor() or platform.machine(),
        "workloads": {},
    }
    with tempfile.TemporaryDirectory(prefix="prpl-perf-") as tmp:
        td = Path(tmp)
        for name, spec in WORKLOADS.items():
            src = td / f"{name}.prpl"
            src.write_text(spec["code"], encoding="utf-8")
            if spec["mode"] == "vm":
                cmd = [str(PRPL), "run", "--vm", "--level", "2", str(src)]
                bin_size = None
            else:
                out_bin = td / name
                b = subprocess.run(
                    [str(PRPL), "build", "--level", "2", str(src), "-o", str(out_bin)],
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
                assert b.returncode == 0, b.stderr
                cmd = [str(out_bin)]
                bin_size = out_bin.stat().st_size
            stats = run_timed(cmd, spec["expected"])
            stats["binary_bytes"] = bin_size
            stats["max_median_ms"] = spec["max_median_ms"]
            assert stats["p50_ms"] <= spec["max_median_ms"], (name, stats)
            report["workloads"][name] = stats
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    summary = ", ".join(f"{k}={v['p50_ms']}ms" for k, v in report["workloads"].items())
    print(f"PASS [9.7] Candidate-bound perf protocol ({summary}) -> {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

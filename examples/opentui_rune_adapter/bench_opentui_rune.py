#!/usr/bin/env python3
"""Benchmark Suite 15: 1:1 OpenTUI + Rune Pure-PRPL Adapter (Zero Core Changes)."""

from __future__ import annotations

import json
import resource
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PRPL_BIN = ROOT / "target" / "debug" / "prpl"
EXAMPLE = ROOT / "examples" / "opentui_rune_adapter" / "main.prpl"
RECEIPT = ROOT / "benchmarks" / "opentui_rune_receipt.json"


def run_checked(cmd: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, cwd=ROOT, check=True, text=True, capture_output=True)


def main() -> None:
    prove_res = run_checked([str(PRPL_BIN), "prove", str(EXAMPLE)])
    test_res = run_checked([str(PRPL_BIN), "test", str(EXAMPLE)])
    with tempfile.TemporaryDirectory() as td:
        bin_path = Path(td) / "opentui_rune_release"
        run_checked([str(PRPL_BIN), "build", "--release", str(EXAMPLE), "-o", str(bin_path)])

        frames = 2000
        t0 = time.perf_counter()
        res = subprocess.run([str(bin_path), "--bench", str(frames)], check=True, text=True, capture_output=True)
        elapsed_s = time.perf_counter() - t0
        rss_kb = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        payload = json.loads(res.stdout.strip())

        fps = round(frames / elapsed_s, 1)
        us_per_frame = round((elapsed_s * 1_000_000.0) / frames, 2)
        receipt = {
            "suite": "opentui_rune_adapter",
            "title": "OpenTUI + Rune Pure-PRPL Adapter (Yoga/Taffy + Dirty Diff + Virtual Rows)",
            "core_changes": 0,
            "proofs_proved": prove_res.stdout.count("PROVED "),
            "tests_passed": test_res.stdout.count("PASS "),
            "frames_benchmarked": frames,
            "elapsed_ms": round(elapsed_s * 1000.0, 2),
            "frames_per_sec": fps,
            "us_per_frame": us_per_frame,
            "dirty_diff_saved_pct": payload["saved_pct"],
            "total_cells": payload["total_cells"],
            "dirty_cells": payload["dirty_cells"],
            "peak_rss_kb": rss_kb,
            "post_arena_bytes": payload["mem_used"],
            "reference_budget_120hz_us": 8333.3,
            "headroom_vs_120hz_x": round(8333.3 / max(us_per_frame, 0.01), 1),
        }
        RECEIPT.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()

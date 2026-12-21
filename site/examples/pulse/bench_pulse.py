#!/usr/bin/env python3
"""Measure PRPL Pulse Z3 proofs, native C11 build, and 3-workload Lab throughput."""

from __future__ import annotations

import json
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent


def main() -> None:
    src = ROOT / "examples/pulse/main.prpl"
    t0 = time.perf_counter()
    prove = subprocess.run(
        ["cargo", "run", "--locked", "-q", "-p", "prpl-cli", "--", "prove", str(src)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    prove_ms = round((time.perf_counter() - t0) * 1000.0, 2)
    assert "3 proved, 0 not proved" in prove.stdout, prove.stdout

    with tempfile.TemporaryDirectory(prefix="prpl_pulse_bench_") as td:
        bin_path = Path(td) / "pulse_bin"
        subprocess.run(
            ["cargo", "run", "--locked", "-q", "-p", "prpl-cli", "--", "build", "--backend", "c11", "--release", "-o", str(bin_path), str(src)],
            cwd=ROOT,
            check=True,
        )
        bin_bytes = bin_path.stat().st_size

        results = {}
        for wl in ("particles", "image_filter", "csv_pipeline"):
            t_wl = time.perf_counter()
            out = subprocess.run(
                [str(bin_path), "--json", "lab", "desktop", wl, "200000", "dark", "standard", "full", "en", "false"],
                capture_output=True,
                text=True,
                check=True,
            )
            wall_ms = round((time.perf_counter() - t_wl) * 1000.0, 3)
            payload = json.loads(out.stdout.strip())
            snap = payload["snapshot"]
            assert snap["lab"]["checksum_agreed"] is True
            results[wl] = {
                "wall_ms": wall_ms,
                "median_us": snap["lab"]["median_us"],
                "items_per_sec": snap["lab"]["items_per_sec"],
                "checksum": snap["lab"]["scalar_checksum"],
                "prpl_counted_bytes": snap["monitor"]["prpl_counted_bytes"],
                "os_rss_bytes": snap["monitor"]["os_memory_bytes"],
            }

    receipt = {
        "suite": "prpl_pulse_monitor_lab",
        "z3_obligations_proved": 3,
        "targets": ["web", "desktop", "mobile", "terminal", "esp32c3", "ch32v003"],
        "prpl": {
            "binary_bytes": bin_bytes,
            "z3_prove_ms": prove_ms,
            "workloads": results,
        },
    }
    out_path = ROOT / "benchmarks/pulse_receipt.json"
    out_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()

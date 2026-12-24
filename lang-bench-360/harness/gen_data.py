#!/usr/bin/env python3
"""Deterministic 512+ MiB NDJSON telemetry dataset generator for Workload 1."""
import os
import sys
import time
from pathlib import Path

OUT_DIR = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("/tmp/bench_data")
OUT_DIR.mkdir(parents=True, exist_ok=True)

SERVICES = ["checkout", "billing", "search", "auth", "ingest"]
LEVELS = ["debug", "info", "warn", "error"]
REGIONS = ["us-east", "us-west", "eu-west", "ap-south"]


def generate(path: Path, target_lines: int) -> None:
    if path.exists() and path.stat().st_size > (target_lines * 90):
        print(f"[gen_data] Using cached {path} ({path.stat().st_size / (1024*1024):.1f} MiB)")
        return
    t0 = time.monotonic()
    # Deterministic LCG matching C/Rust/Zig/PRPL/etc.
    state = 0x9E3779B97F4A7C15
    mask64 = (1 << 64) - 1
    chunk = []
    chunk_size = 50000
    with path.open("wb") as f:
        for i in range(target_lines):
            state = (state * 6364136223846793005 + 1442695040888963407) & mask64
            r1 = (state >> 32) & 0xFFFFFFFF
            state = (state * 6364136223846793005 + 1442695040888963407) & mask64
            r2 = (state >> 32) & 0xFFFFFFFF
            ts = 1700000000 + i
            svc = SERVICES[r1 % 5]
            lvl = LEVELS[(r1 >> 8) % 4]
            reg = REGIONS[(r1 >> 16) % 4]
            lat = (r2 % 1200) + 1
            b = ((r2 >> 12) % 65536) + 64
            ok = "true" if (lvl == "info" or lvl == "debug") else "false"
            line = (
                f'{{"ts":{ts},"svc":"{svc}","lvl":"{lvl}","lat":{lat},'
                f'"bytes":{b},"region":"{reg}","ok":{ok},"msg":"req_{i}_payload_telemetry_event_stream"}}\n'
            )
            chunk.append(line)
            if len(chunk) >= chunk_size:
                f.write("".join(chunk).encode("ascii"))
                chunk.clear()
        if chunk:
            f.write("".join(chunk).encode("ascii"))
    dt = time.monotonic() - t0
    sz_mb = path.stat().st_size / (1024 * 1024)
    print(f"[gen_data] Generated {path}: {target_lines:,} lines, {sz_mb:.2f} MiB in {dt:.2f}s")


if __name__ == "__main__":
    # Small test fixture (10,000 lines, ~1.3 MiB)
    generate(OUT_DIR / "telemetry_test.ndjson", 10_000)
    # Full 512+ MiB production benchmark dataset (4,200,000 lines, ~550 MiB)
    generate(OUT_DIR / "telemetry_512mb.ndjson", 4_200_000)

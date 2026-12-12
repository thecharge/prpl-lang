#!/usr/bin/env python3
"""Deterministic 1.00 GiB NDJSON microservice log generator for the PRPL vs jq benchmark.

Generates realistic NDJSON records with nested unreferenced payloads (`meta`, `tags`, `trace`)
designed to expose classic DOM-parsing memory bottlenecks while keeping ground-truth counts
100% deterministic and reproducible across runs.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path


def generate_dataset(out_path: Path, target_bytes: int) -> dict[str, int]:
    out_path.parent.mkdir(parents=True, exist_ok=True)
    services = ("checkout", "search", "catalog", "payments", "inventory")
    regions = ("eu-west-1", "us-east-1", "ap-south-1", "eu-central-1")
    levels = ("info", "info", "info", "warn", "info", "info", "info", "info", "info", "error")
    # Pre-built 100-line deterministic template cycle (~23.3 KiB per cycle -> ultra-fast 1 GiB generation)
    cycle_lines: list[bytes] = []
    cycle_matches = 0
    cycle_lat_sum = 0
    for j in range(100):
        svc = services[j % 5]
        lvl = "error" if (j % 25 == 0) else levels[j % 10]
        reg = regions[j % 4]
        lat = 40 + ((j * 37) % 580)
        if lvl == "error" and svc == "checkout" and lat > 250:
            cycle_matches += 1
            cycle_lat_sum += lat
        rec = (
            f'{{"ts":1734000{j:03d},"service":"{svc}","level":"{lvl}","latency_ms":{lat},'
            f'"region":"{reg}","req_id":"req-{j:04d}-abcdef0123456789",'
            f'"meta":{{"host":"pod-{j % 16}","retries":{j % 3},"tags":["prod","v1","api","k8s"],'
            f'"payload":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}}}}\n'
        ).encode("utf-8")
        cycle_lines.append(rec)

    cycle_blob = b"".join(cycle_lines)
    cycle_len = len(cycle_blob)
    # Write in ~2 MiB mega-blocks for fast disk I/O
    repeats_per_block = max(1, (2 * 1024 * 1024) // cycle_len)
    mega_blob = cycle_blob * repeats_per_block
    mega_bytes = len(mega_blob)
    mega_lines = 100 * repeats_per_block
    mega_matches = cycle_matches * repeats_per_block
    mega_lat_sum = cycle_lat_sum * repeats_per_block

    written = 0
    total_lines = 0
    total_matches = 0
    total_lat_sum = 0

    t0 = time.monotonic()
    with out_path.open("wb", buffering=4 * 1024 * 1024) as f:
        while written + mega_bytes <= target_bytes:
            f.write(mega_blob)
            written += mega_bytes
            total_lines += mega_lines
            total_matches += mega_matches
            total_lat_sum += mega_lat_sum
        while written + cycle_len <= target_bytes:
            f.write(cycle_blob)
            written += cycle_len
            total_lines += 100
            total_matches += cycle_matches
            total_lat_sum += cycle_lat_sum
        for idx, line in enumerate(cycle_lines):
            if written >= target_bytes:
                break
            f.write(line)
            written += len(line)
            total_lines += 1
            svc = services[idx % 5]
            lvl = "error" if (idx % 25 == 0) else levels[idx % 10]
            lat = 40 + ((idx * 37) % 580)
            if lvl == "error" and svc == "checkout" and lat > 250:
                total_matches += 1
                total_lat_sum += lat

    elapsed = time.monotonic() - t0
    meta = {
        "bytes": written,
        "lines": total_lines,
        "expected_matches": total_matches,
        "expected_latency_sum": total_lat_sum,
        "gen_seconds": round(elapsed, 3),
    }
    return meta


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate deterministic 1 GiB NDJSON benchmark dataset")
    parser.add_argument("--out", required=True, help="Output NDJSON path")
    parser.add_argument("--size-mb", type=int, default=1024, help="Target size in MiB (default: 1024 = 1.00 GiB)")
    parser.add_argument("--meta-out", help="Optional JSON metadata output path")
    args = parser.parse_args()

    target_bytes = args.size_mb * 1024 * 1024
    meta = generate_dataset(Path(args.out), target_bytes)
    if args.meta_out:
        Path(args.meta_out).write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    sys.stdout.write(json.dumps(meta) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

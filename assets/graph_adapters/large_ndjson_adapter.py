#!/usr/bin/env python3
"""Fixture adapter emitting > 128 KB NDJSON to test pipe deadlock immunity."""

import json
import sys

rel = sys.argv[1] if len(sys.argv) > 1 else "src/large.go"
sys.stderr.write("starting large ndjson emission\n" * 16)
sys.stderr.flush()

for idx in range(1800):
    edge = {
        "edge": "idx:fn",
        "nodes": [
            f"file:{rel}",
            f"fn:{rel}::generated_symbol_{idx:04d}_padding_for_pipe_buffer_test",
            "lines:10",
        ],
        "samples": 1,
        "total_ns": 10,
    }
    sys.stdout.write(json.dumps(edge, separators=(",", ":")) + "\n")
sys.stdout.flush()

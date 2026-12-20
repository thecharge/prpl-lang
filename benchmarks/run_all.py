#!/usr/bin/env python3
"""Unified PRPL Alpha.6 benchmark runner.

Usage:
  python3 benchmarks/run_all.py --suite=all
  python3 benchmarks/run_all.py --suite=opencode,otlp,durable,bpe
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

SUITES: dict[str, list[str]] = {
    "opencode": [sys.executable, str(ROOT / "examples/opencode_server/bench_memory.py")],
    "otlp": [sys.executable, str(ROOT / "examples/observability_otlp/bench_64mb.py")],
    "durable": [sys.executable, str(ROOT / "examples/durable_orchestrator/bench_durable_64mb.py")],
    "bpe": [
        shutil.which("uv") or "/home/thecharge/.local/bin/uv",
        "run",
        "--with",
        "tokenizers<1",
        "--with",
        "tiktoken",
        "python3",
        str(ROOT / "examples/bpe_tokenizer/bench_bpe.py"),
    ],
    "finance": [sys.executable, str(ROOT / "examples/finance_ledger/bench_finance.py")],
    "mechanics": [sys.executable, str(ROOT / "examples/classical_mechanics/bench_mechanics.py")],
}


def main() -> int:
    parser = argparse.ArgumentParser(description="Run unified PRPL Alpha.6 benchmarks.")
    parser.add_argument(
        "--suite",
        default="all",
        help="Comma-separated suites (all, opencode, otlp, durable, bpe, finance, mechanics).",
    )
    args = parser.parse_args()
    selected = list(SUITES.keys()) if args.suite == "all" else [s.strip() for s in args.suite.split(",") if s.strip()]
    for name in selected:
        if name not in SUITES:
            print(f"unknown suite: {name} (valid: {', '.join(SUITES)})", file=sys.stderr)
            return 2
        print(f"=== Running benchmark suite: {name} ===")
        subprocess.run(SUITES[name], cwd=ROOT, check=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

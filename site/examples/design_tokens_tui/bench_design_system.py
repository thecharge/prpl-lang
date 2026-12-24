#!/usr/bin/env python3
"""Measure PRPL Day-0 Kit Experience Contract compile, Z3 prove, and multi-target emission speed."""

from __future__ import annotations

import json
import re
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent


def main() -> None:
    src = ROOT / "examples/design_tokens_tui/main.prpl"
    t_prove0 = time.perf_counter()
    prove = subprocess.run(
        ["cargo", "run", "--locked", "-q", "-p", "prpl-cli", "--", "prove", str(src)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    prove_ms = round((time.perf_counter() - t_prove0) * 1000.0, 2)
    assert "2 proved, 0 not proved" in prove.stdout, prove.stdout
    obligations = sum(map(int, re.findall(r"(\d+) obligation\(s\)", prove.stdout)))
    assert obligations == 5, prove.stdout

    with tempfile.TemporaryDirectory(prefix="prpl_design_bench_") as td:
        bin_path = Path(td) / "design_tui_bin"
        t_build0 = time.perf_counter()
        subprocess.run(
            ["cargo", "run", "--locked", "-q", "-p", "prpl-cli", "--", "build", "--backend", "c11", "-o", str(bin_path), str(src)],
            cwd=ROOT,
            check=True,
        )
        build_ms = round((time.perf_counter() - t_build0) * 1000.0, 2)
        bin_bytes = bin_path.stat().st_size

        runs = 100
        t_run0 = time.perf_counter()
        for _ in range(runs):
            out = subprocess.run([str(bin_path)], capture_output=True, text=True, check=True)
            assert "experience_tui_ok=true" in out.stdout and "mem_used=0" in out.stdout
        avg_run_ms = round(((time.perf_counter() - t_run0) * 1000.0) / runs, 3)

    receipt = {
        "suite": "experience_contract_day0_kit",
        "z3_obligations_proved": obligations,
        "runs": runs,
        "rendered": ["tui"],
        "source_previews": ["web_css", "desktop_slint", "mobile_swift_compose", "embedded_lvgl", "micro_ch32v003"],
        "prpl": {
            "binary_bytes": bin_bytes,
            "z3_prove_ms": prove_ms,
            "c11_build_ms": build_ms,
            "avg_render_emit_ms": avg_run_ms,
            "post_arena_bytes": 0,
            "waivers": 0,
        },
    }
    out_path = ROOT / "benchmarks/design_tokens_receipt.json"
    out_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()

"""Alpha 8.8 audit, hotfix, and bug-repro regression benchmark harness."""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
import pathlib
import resource
import subprocess
import sys
import tempfile
import time

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
CASES_DIR = BENCH_DIR / "cases"
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"

SMOKE_CASES = [
    ("loop_starts_once", "loop_starts_once/main.prpl", "loop_starts_once", "9 9", False),
    ("fill_minus_one", "fill_minus_one/main.prpl", "fill_minus_one", "[3, 4, 5]", True),
    ("chip_wide_bytes", "chip_wide_bytes/main.prpl", "chip_wide_bytes", "1500", False),
    ("audit_scalar", "audit_scalar/main.prpl", "audit_scalar", "56095", False),
    ("audit_u512", "audit_u512/main.prpl", "audit_u512", "340282366920938463463374607431768211457", False),
    ("audit_map_bounded", "audit_map_bounded/main.prpl", "audit_map_bounded", "64", False),
]

FULL_EXTRA_CASES = [
    ("slow_matmul", "slow_matmul/main.prpl", "slow_matmul", "1024", False),
    ("slow_helpers", "slow_helpers/main.prpl", "slow_helpers", "", False),
    ("slow_path_surprises", "slow_path_surprises/main.prpl", "slow_path_surprises", "", False),
    ("chip_limit_keeps", "chip_limit_keeps/main.prpl", "chip_limit_keeps", "", False),
]


def classify_case(
    returncode: int,
    stdout: str,
    stderr: str,
    expect_substr: str,
    is_known_e005_repro: bool,
) -> dict[str, object]:
    """Classify a single regression case into fixed, known_repro, or unexpected_fail.

    Qualification requires fixed (exit == 0 and expected output); a non-zero
    known_repro E005 failure is NEVER marked passed=True.
    """
    fixed = returncode == 0 and (not expect_substr or expect_substr in stdout)
    known_repro = (not fixed) and is_known_e005_repro and returncode != 0 and "E005" in stderr
    unexpected_fail = (not fixed) and (not known_repro)
    status = "fixed" if fixed else ("known_repro" if known_repro else "unexpected_fail")
    return {
        "status": status,
        "passed": fixed,
        "fixed": fixed,
        "known_repro": known_repro,
        "unexpected_fail": unexpected_fail,
    }


def run_case(
    prpl_bin: pathlib.Path,
    name: str,
    rel_src: str,
    rel_cwd: str,
    expect_substr: str,
    is_known_e005_repro: bool,
    tmp_dir: pathlib.Path,
) -> dict[str, object]:
    src = CASES_DIR / rel_src
    cwd = CASES_DIR / rel_cwd
    env = dict(os.environ, TMPDIR=str(tmp_dir))
    start = time.perf_counter_ns()
    proc = subprocess.run(
        [str(prpl_bin), "run", "--backend", "c11", str(src)],
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
    )
    elapsed_ms = round((time.perf_counter_ns() - start) / 1e6, 3)
    stdout = proc.stdout.strip()
    stderr = proc.stderr.strip()
    verdict = classify_case(proc.returncode, stdout, stderr, expect_substr, is_known_e005_repro)
    return {
        "case": name,
        "exit": proc.returncode,
        **verdict,
        "elapsed_ms": elapsed_ms,
        "stdout_head": stdout.splitlines()[0] if stdout else "",
    }


def summarize_results(
    results: list[dict[str, object]],
    *,
    smoke: bool,
    allow_known_repros: bool,
    compiler_sha256: str,
    total_ms: float,
    peak_rss_kib: int,
) -> tuple[dict[str, object], int]:
    fixed_count = sum(1 for r in results if r["fixed"])
    known_repro_count = sum(1 for r in results if r["known_repro"])
    unexpected_fail_count = sum(1 for r in results if r["unexpected_fail"])
    passed = fixed_count

    receipt = {
        "benchmark": "alpha_8_8_regression_repros",
        "mode": "smoke" if smoke else "full",
        "reporting_mode": "repro_only" if allow_known_repros else "qualification",
        "allow_known_repros": allow_known_repros,
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": compiler_sha256,
        "latency_ms": {
            "total_ms": total_ms,
            "mean_case_ms": round(total_ms / max(len(results), 1), 3),
        },
        "throughput": {
            "cases_per_sec": round(len(results) / max(total_ms / 1000.0, 1e-9), 2),
        },
        "peak_rss_kib": peak_rss_kib,
        "passed": passed,
        "fixed": fixed_count,
        "known_repro": known_repro_count,
        "unexpected_fail": unexpected_fail_count,
        "total": len(results),
        "cases": results,
    }
    if allow_known_repros:
        exit_code = 0 if unexpected_fail_count == 0 else 1
    else:
        exit_code = 0 if fixed_count == len(results) else 1
    return receipt, exit_code


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="PRPL alpha.8.8 regression repro benchmark.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke regression suite.")
    parser.add_argument(
        "--allow-known-repros",
        action="store_true",
        help="Reproduction-only reporting mode: exit 0 when only known E005 repros fail (still reported with passed=false).",
    )
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    parser.add_argument("--out", type=pathlib.Path, default=None, help="Optional JSON receipt output path.")
    args = parser.parse_args(argv)

    prpl_bin = args.prpl.resolve()
    if not prpl_bin.is_file():
        raise FileNotFoundError(f"PRPL binary not found: {prpl_bin}")

    selected = list(SMOKE_CASES) if args.smoke else list(SMOKE_CASES) + list(FULL_EXTRA_CASES)
    results: list[dict[str, object]] = []
    t_total_start = time.perf_counter_ns()
    with tempfile.TemporaryDirectory(prefix="prpl_repro_bench_") as tmp:
        tmp_path = pathlib.Path(tmp)
        for name, rel_src, rel_cwd, expect, is_known_repro in selected:
            results.append(run_case(prpl_bin, name, rel_src, rel_cwd, expect, is_known_repro, tmp_path))
    total_ms = round((time.perf_counter_ns() - t_total_start) / 1e6, 3)
    peak_rss_kib = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    compiler_sha256 = hashlib.sha256(prpl_bin.read_bytes()).hexdigest()

    receipt, exit_code = summarize_results(
        results,
        smoke=args.smoke,
        allow_known_repros=args.allow_known_repros,
        compiler_sha256=compiler_sha256,
        total_ms=total_ms,
        peak_rss_kib=peak_rss_kib,
    )
    payload = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(payload, encoding="utf-8")
    sys.stdout.write(payload)
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())

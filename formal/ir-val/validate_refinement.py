#!/usr/bin/env python3
"""Alive2 v19.0 + Dual-Solver (Z3 + cvc5) Translation Validation Suite (`Task 11.2`).

Checks the listed rewrite models and requires counterexamples for unsound rewrites.
These checks cover the supplied input pairs. They cannot establish correctness for all compiler output.
"""

from __future__ import annotations

import shutil
import os
import subprocess
import sys
import time
from pathlib import Path

DIR = Path(__file__).resolve().parent
TOOLCHAIN_IMAGE = subprocess.check_output([DIR.parents[1] / "docker/toolchain-image"], text=True).strip()


def has_local_tools() -> bool:
    return bool(shutil.which("alive") and shutil.which("z3") and shutil.which("cvc5"))


def run_in_toolchain(script: str) -> subprocess.CompletedProcess[str]:
    if has_local_tools():
        return subprocess.run(
            ["bash", "-c", script],
            cwd=DIR,
            capture_output=True,
            text=True,
            check=False,
        )
    return subprocess.run(
        [
            "docker",
            "run",
            "--rm",
            "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
            "-v",
            f"{DIR}:/work:ro",
            TOOLCHAIN_IMAGE,
            "bash",
            "-c",
            script,
        ],
        capture_output=True,
        text=True,
        check=False,
    )


def main() -> int:
    t0 = time.monotonic()
    opt_files = sorted(DIR.glob("*.opt"))
    smt_files = sorted(DIR.glob("*.smt2"))
    assert len(opt_files) >= 4, f"expected >=4 Alive2 .opt files, got {len(opt_files)}"
    assert len(smt_files) >= 8, f"expected >=8 SMT-LIB2 files, got {len(smt_files)}"

    workdir = str(DIR) if has_local_tools() else "/work"
    inner = f"""
set -euo pipefail
opt_ok=0
opt_neg=0
for f in {workdir}/*.opt; do
    base="$(basename "$f")"
    set +e
    out="$(alive -disable-undef-input "$f" 2>&1)"
    rc=$?
    set -e
    if [[ "$base" == neg_* ]]; then
        if [[ $rc -ne 0 ]] || ! grep -Eq '^ERROR: (Value mismatch|Target is more poisonous than source) for i64 %res' <<<"$out" ||
            ! grep -q '^Example:' <<<"$out" || ! grep -q '^Source value:' <<<"$out" ||
            ! grep -q '^Target value:' <<<"$out"; then
            echo "FAIL: missing Alive2 counterexample for $base" >&2
            echo "$out" >&2
            exit 1
        fi
        opt_neg=$((opt_neg + 1))
    else
        if [[ $rc -ne 0 ]] || echo "$out" | grep -q "ERROR:"; then
            echo "FAIL: Alive2 proof $base failed!" >&2
            echo "$out" >&2
            exit 1
        fi
        cnt="$(echo "$out" | grep -c "Transformation seems to be correct!")"
        expected="$(grep -c '^Name:' "$f")"
        if [[ "$cnt" -lt 1 || "$cnt" -ne "$expected" ]]; then
            echo "FAIL: Alive2 proof $base verified $cnt of $expected transformations!" >&2
            exit 1
        fi
        opt_ok=$((opt_ok + cnt))
    fi
done

smt_ok=0
for f in {workdir}/*.smt2; do
    base="$(basename "$f")"
    want="unsat"
    if [[ "$base" == neg_* ]]; then want="sat"; fi
    for solver in z3 cvc5; do
        got="$("$solver" "$f")"
        if [[ "$got" != "$want" ]]; then
            echo "FAIL: $solver on $base returned '$got', expected '$want'" >&2
            exit 1
        fi
    done
    smt_ok=$((smt_ok + 1))
done
echo "ALIVE2_POS=$opt_ok ALIVE2_NEG=$opt_neg SMT_DUAL=$smt_ok"
"""
    proc = run_in_toolchain(inner)
    if proc.returncode != 0:
        print(proc.stdout, end="")
        print(proc.stderr, end="", file=sys.stderr)
        return 1

    summary = proc.stdout.strip().splitlines()[-1] if proc.stdout.strip() else ""
    elapsed = time.monotonic() - t0
    print(
        f"Alive2 v19.0 + Z3 + cvc5 IR translation validation passed: {summary} "
        f"(0 refinement counterexamples) in {elapsed:.2f}s."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

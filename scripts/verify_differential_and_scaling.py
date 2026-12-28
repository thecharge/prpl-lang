#!/usr/bin/env python3
"""Differential Python integer oracle (Task 9.1) + isolated-RSS scaling gate (Task 9.3)."""

from __future__ import annotations

import os
from pathlib import Path
import resource
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
PRPL_BIN = Path(os.environ.get("PRPL_BIN", ROOT / "target/debug/prpl")).resolve()


def trunc_div(a: int, b: int) -> int:
    q = abs(a) // abs(b)
    return -q if (a < 0) ^ (b < 0) else q


def trunc_rem(a: int, b: int) -> int:
    return a - trunc_div(a, b) * b


def oracle_program() -> tuple[str, list[str]]:
    vals = [-1024, -7, -1, 0, 1, 7, 1024, 65537]
    expected: list[str] = []
    for a in vals:
        for b in vals:
            expected.append(f"{a + b} {a - b} {a * b}")
            if b != 0:
                expected.append(f"{trunc_div(a, b)} {trunc_rem(a, b)}")
    vals_lit = ", ".join(str(v) for v in vals)
    src = f"""fn main() {{
    let vals = [{vals_lit}]
    for a in vals {{
        for b in vals {{
            print(a + b, a - b, a * b)
            if b != 0 {{
                print(div(a, b), a % b)
            }}
        }}
    }}
}}
"""
    return src, expected


def run_prpl(src_path: Path, backend_args: list[str]) -> tuple[str, int]:
    proc = subprocess.run(
        [str(PRPL_BIN), "run", "--level", "2", *backend_args, str(src_path)],
        capture_output=True,
        text=True,
        timeout=90,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"prpl {' '.join(backend_args)} failed ({proc.returncode}): {proc.stderr}")
    return proc.stdout, proc.returncode


def check_integer_oracle(work: Path) -> None:
    src, expected = oracle_program()
    path = work / "oracle.prpl"
    path.write_text(src, encoding="utf-8")
    for label, flags in (("vm", ["--vm"]), ("c11", [])):
        out, _ = run_prpl(path, flags)
        got = out.rstrip("\n").splitlines()
        if got != expected:
            raise AssertionError(f"Oracle mismatch on {label}: got {len(got)} lines, want {len(expected)}")
    print(f"PASS [9.1] Differential integer oracle: {len(expected)} expressions exact-matched on VM & C11")


def measure_child_rss_kb(cmd: list[str]) -> tuple[str, int]:
    before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    if proc.returncode != 0:
        raise RuntimeError(f"scaling run failed: {proc.stderr}")
    after = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    return proc.stdout.strip(), max(0, after - before)


def check_rss_scaling(work: Path) -> None:
    prog = """use `std/mem`
fn nums(n: int): yield int {
    for i in 0..n { yield i }
}
fn main() {
    let total = mem.limit(64<KB>) {
        let mut s = 0
        for x in nums(N_VAL) { s += x }
        return s
    } or -1
    print(total)
}
"""
    for n in (1_000, 50_000):
        expected = str(n * (n - 1) // 2)
        src_path = work / f"scale_{n}.prpl"
        src_path.write_text(prog.replace("N_VAL", str(n)), encoding="utf-8")
        out_vm, _ = measure_child_rss_kb([str(PRPL_BIN), "run", "--vm", "--level", "3", str(src_path)])
        if out_vm != expected:
            raise AssertionError(f"VM scaling mismatch n={n}: got {out_vm}, want {expected}")
        bin_path = work / f"scale_{n}"
        subprocess.run(
            [str(PRPL_BIN), "build", "--level", "3", str(src_path), "-o", str(bin_path)],
            check=True,
            capture_output=True,
            text=True,
            timeout=90,
        )
        out_c11, delta_kb = measure_child_rss_kb([str(bin_path)])
        if out_c11 != expected:
            raise AssertionError(f"C11 scaling mismatch n={n}: got {out_c11}, want {expected}")
        if delta_kb > 65_536:
            raise AssertionError(f"C11 RSS growth exceeded 64 MiB at n={n}: {delta_kb} KiB")
    print("PASS [9.3] Isolated-RSS & 64KB managed-memory scaling gate passed on VM & C11")


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="prpl-diff-scale-") as tmp:
        work = Path(tmp)
        check_integer_oracle(work)
        check_rss_scaling(work)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Differential Python integer oracle (Task 9.1) + isolated-RSS scaling gate (Task 9.3)."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets/prpl/scripts"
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
    src = (ASSETS / "integer_oracle.prpl").read_text(encoding="utf-8").replace("VALS_LIT", vals_lit)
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
    for label, flags in (
        ("vm", ["--vm"]),
        ("c11", ["--backend", "c11"]),
        ("llvm", ["--backend", "llvm"]),
    ):
        out, _ = run_prpl(path, flags)
        got = out.rstrip("\n").splitlines()
        if got != expected:
            raise AssertionError(f"Oracle mismatch on {label}: got {len(got)} lines, want {len(expected)}")
    print(f"PASS [9.1] Differential integer oracle: {len(expected)} expressions exact-matched on VM, C11 & LLVM")


def measure_child_rss_kb(cmd: list[str]) -> tuple[str, int]:
    with (
        tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as out_f,
        tempfile.TemporaryFile(mode="w+t", encoding="utf-8") as err_f,
    ):
        proc = subprocess.Popen(cmd, stdout=out_f, stderr=err_f)
        _, status, rusage = os.wait4(proc.pid, 0)
        exit_code = os.waitstatus_to_exitcode(status)
        proc.returncode = exit_code
        out_f.seek(0)
        err_f.seek(0)
        stdout = out_f.read()
        stderr = err_f.read()
    if exit_code != 0:
        raise RuntimeError(f"scaling run failed ({exit_code}): {stderr}")
    rss_kb = int(rusage.ru_maxrss)
    if sys.platform == "darwin":
        rss_kb //= 1024
    if rss_kb <= 0:
        raise AssertionError(f"expected positive per-process peak RSS for {cmd}, got {rss_kb} KiB")
    return stdout.strip(), rss_kb


def check_rss_scaling(work: Path) -> None:
    prog = (ASSETS / "rss_scaling.prpl").read_text(encoding="utf-8")
    last_rss: dict[str, int] = {}
    for n in (1_000, 50_000):
        expected = str(n * (n - 1) // 2)
        src_path = work / f"scale_{n}.prpl"
        src_path.write_text(prog.replace("N_VAL", str(n)), encoding="utf-8")
        out_vm, vm_rss_kb = measure_child_rss_kb([str(PRPL_BIN), "run", "--vm", "--level", "3", str(src_path)])
        if out_vm != expected:
            raise AssertionError(f"VM scaling mismatch n={n}: got {out_vm}, want {expected}")
        last_rss["vm"] = vm_rss_kb
        for backend in ("c11", "llvm"):
            bin_path = work / f"scale_{backend}_{n}"
            subprocess.run(
                [str(PRPL_BIN), "build", "--level", "3", "--backend", backend, str(src_path), "-o", str(bin_path)],
                check=True,
                capture_output=True,
                text=True,
                timeout=90,
            )
            out_native, rss_kb = measure_child_rss_kb([str(bin_path)])
            if out_native != expected:
                raise AssertionError(f"{backend.upper()} scaling mismatch n={n}: got {out_native}, want {expected}")
            if rss_kb > 65_536:
                raise AssertionError(f"{backend.upper()} peak RSS exceeded 64 MiB at n={n}: {rss_kb} KiB")
            last_rss[backend] = rss_kb
    print(
        "PASS [9.3] Isolated-RSS & 64KB managed-memory scaling gate passed on VM, C11 & LLVM "
        f"(peak RSS @ n=50000: vm={last_rss['vm']} KiB, c11={last_rss['c11']} KiB, llvm={last_rss['llvm']} KiB)"
    )


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="prpl-diff-scale-") as tmp:
        work = Path(tmp)
        check_integer_oracle(work)
        check_rss_scaling(work)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

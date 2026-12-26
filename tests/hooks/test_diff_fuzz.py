#!/usr/bin/env python3
"""Stage 5 grammar-aware differential fuzzer (VM -O0 vs Native vs Native --optimize, 46.15)."""

from pathlib import Path
import os
import random
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PRPL = Path(os.environ.get("PRPL_BIN", ROOT / "target" / "debug" / "prpl")).resolve()


def gen_expr(rng: random.Random, vars_pool: list[str], depth: int) -> str:
    if depth <= 0 or rng.random() < 0.35:
        if vars_pool and rng.random() < 0.65:
            return rng.choice(vars_pool)
        return str(rng.randint(-12, 12))
    op = rng.choice(["+", "-", "*"])
    left = gen_expr(rng, vars_pool, depth - 1)
    right = gen_expr(rng, vars_pool, depth - 1)
    return f"({left} {op} {right})"


def gen_program(seed: int) -> str:
    rng = random.Random(seed)
    a = rng.randint(-10, 10)
    b = rng.randint(-10, 10)
    limit = rng.randint(1, 8)
    e1 = gen_expr(rng, ["x", "y"], 2)
    e2 = gen_expr(rng, ["acc", "i"], 2)
    return (
        "@pure @hot\n"
        f"fn helper(x: int, y: int): int {{\n"
        f"    let t = {e1}\n"
        f"    if t < 0 {{ return -t }}\n"
        f"    return t\n"
        f"}}\n"
        f"fn main() {{\n"
        f"    let mut acc = helper({a}, {b})\n"
        f"    let xs = [1, 2, 3, 4, 5]\n"
        f"    for i in 0..{limit} {{\n"
        f"        let inv = helper({a}, {b})\n"
        f"        acc = acc + inv + xs[i % 5] + ({e2}) % 17\n"
        f"    }}\n"
        f"    print(acc)\n"
        f"}}\n"
        f"main()\n"
    )


def run_mode(path: Path, flags: list[str]) -> tuple[int, str]:
    proc = subprocess.run(
        [str(PRPL), "run", *flags, str(path)],
        capture_output=True,
        text=True,
        timeout=30,
    )
    return proc.returncode, proc.stdout.strip()


def test_differential_fuzz_vm_vs_native_and_optimize() -> None:
    with tempfile.TemporaryDirectory(prefix="prpl_diff_fuzz_") as tmp:
        for seed in range(1, 13):
            src = gen_program(seed)
            file = Path(tmp) / f"fuzz_{seed}.prpl"
            file.write_text(src)
            vm_rc, vm_out = run_mode(file, ["--vm"])
            nat_rc, nat_out = run_mode(file, ["--no-optimize"])
            opt_rc, opt_out = run_mode(file, ["--optimize"])
            assert vm_rc == 0, f"seed {seed} VM failed: {vm_rc}"
            assert (nat_rc, nat_out) == (vm_rc, vm_out), (
                f"seed {seed} native diverged: {(nat_rc, nat_out)} != {(vm_rc, vm_out)}"
            )
            assert (opt_rc, opt_out) == (vm_rc, vm_out), (
                f"seed {seed} --optimize diverged: {(opt_rc, opt_out)} != {(vm_rc, vm_out)}"
            )


def test_polyhedral_gemm_vm_vs_optimize() -> None:
    src = (
        "fn gemm(): int {\n"
        "    let n = 8\n"
        "    let mut a: int[] = []\n"
        "    let mut b: int[] = []\n"
        "    let mut c: int[] = []\n"
        "    for idx in 0..(n * n) {\n"
        "        a = a.push((idx % 5) + 1)\n"
        "        b = b.push((idx % 7) + 1)\n"
        "        c = c.push(0)\n"
        "    }\n"
        "    for i in 0..n {\n"
        "        for j in 0..n {\n"
        "            for k in 0..n {\n"
        "                c[i * n + j] = c[i * n + j] + a[i * n + k] * b[k * n + j]\n"
        "            }\n"
        "        }\n"
        "    }\n"
        "    let mut total = 0\n"
        "    for v in c { total = total + v }\n"
        "    return total\n"
        "}\n"
        "print(gemm())\n"
    )
    with tempfile.TemporaryDirectory(prefix="prpl_poly_") as tmp:
        file = Path(tmp) / "gemm.prpl"
        file.write_text(src)
        vm_rc, vm_out = run_mode(file, ["--vm"])
        opt_rc, opt_out = run_mode(file, ["--optimize"])
        assert vm_rc == 0 and opt_rc == 0
        assert vm_out == opt_out, f"polyhedral gemm mismatch: vm={vm_out} opt={opt_out}"


if __name__ == "__main__":
    test_differential_fuzz_vm_vs_native_and_optimize()
    test_polyhedral_gemm_vm_vs_optimize()
    print("Stage 5 differential fuzzer & polyhedral parity: PASS (12/12 seeds + GEMM)")
    sys.exit(0)

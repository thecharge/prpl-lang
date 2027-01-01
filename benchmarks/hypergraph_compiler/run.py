"""Reproducible, interleaved same-host native C ABI benchmark for Annex H kernels."""
from __future__ import annotations

import argparse
import ctypes as C
from datetime import datetime, timezone
import hashlib
import json
import math
import os
import pathlib
import random
import shutil
import statistics
import subprocess
import sys
import tempfile

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"

SMOKE_CASES = {
    "stream_eager": (4096, 1, 2),
    "stream_fused": (4096, 1, 4),
    "graph_scan": (512, 16, 1),
    "graph_csr": (512, 16, 2),
}
FULL_CASES = {
    "stream_eager": (131072, 1, 3),
    "stream_fused": (131072, 1, 32),
    "graph_scan": (8192, 256, 1),
    "graph_csr": (8192, 256, 6),
}

PRPL_BUILD_FLAGS = ["build", "--shared", "--level", "3", "--optimize"]


def compiler_sha256(prpl_bin: pathlib.Path) -> str:
    return hashlib.sha256(prpl_bin.read_bytes()).hexdigest()


def percentile(values: list[float], pct: float) -> float:
    if not values:
        raise ValueError("percentile requires at least one sample")
    ordered = sorted(values)
    if len(ordered) == 1:
        return ordered[0]
    rank = (pct / 100.0) * (len(ordered) - 1)
    low = math.floor(rank)
    high = math.ceil(rank)
    if low == high:
        return ordered[low]
    return ordered[low] + (ordered[high] - ordered[low]) * (rank - low)


def oracle(kind: str, n: int, seed: int, q: int) -> int:
    if not (1 <= n <= 262144 and 0 <= seed <= 1000000 and 1 <= q <= 4096):
        return -1
    if kind.startswith("stream"):
        return sum(x % 1024 + 1 for x in range(seed, seed + n) if x % 4 != 0)
    total = 0
    for k in range(q):
        start = (k * 73 + seed) % n
        end = min((start // 32 + 1) * 32, n)
        total += (start + 1 + end) * (end - start) // 2
    return total


def build_artifacts(
    build_dir: pathlib.Path, prpl_bin: pathlib.Path
) -> tuple[pathlib.Path, dict[str, pathlib.Path], dict[str, list[str]]]:
    driver = build_dir / "driver"
    driver_cmd = ["gcc", "-O3", str(BENCH_DIR / "driver.c"), "-ldl", "-o", str(driver)]
    subprocess.run(driver_cmd, check=True, capture_output=True)

    variants: dict[str, pathlib.Path] = {}
    variant_flags: dict[str, list[str]] = {"driver": ["gcc", "-O3", "-ldl"]}

    c_lib = build_dir / "libc_bench.so"
    subprocess.run(
        ["gcc", "-O3", "-shared", "-fPIC", str(BENCH_DIR / "kernels.c"), "-o", str(c_lib)],
        check=True,
        capture_output=True,
    )
    variants["C O3"] = c_lib
    variant_flags["C O3"] = ["gcc", "-O3", "-shared", "-fPIC"]

    if shutil.which("rustc"):
        rs_lib = build_dir / "librust_bench.so"
        subprocess.run(
            ["rustc", "-O", "--crate-type", "cdylib", str(BENCH_DIR / "kernels.rs"), "-o", str(rs_lib)],
            check=True,
            capture_output=True,
        )
        variants["Rust checked"] = rs_lib
        variant_flags["Rust checked"] = ["rustc", "-O", "--crate-type", "cdylib"]

    if shutil.which("zig"):
        zig_lib = build_dir / "libzig_safe.so"
        subprocess.run(
            ["zig", "build-lib", "-dynamic", "-lc", "-OReleaseSafe",
             str(BENCH_DIR / "kernels.zig"), f"-femit-bin={zig_lib}"],
            cwd=build_dir,
            check=True,
            capture_output=True,
        )
        variants["Zig ReleaseSafe"] = zig_lib
        variant_flags["Zig ReleaseSafe"] = ["zig", "build-lib", "-dynamic", "-lc", "-OReleaseSafe"]

    prpl_lib = build_dir / "libprpl.so"
    env = dict(os.environ, TMPDIR=str(build_dir))
    subprocess.run(
        [str(prpl_bin), *PRPL_BUILD_FLAGS, str(BENCH_DIR / "prpl" / "kernels.prpl"), "-o", str(prpl_lib)],
        cwd=BENCH_DIR / "prpl",
        env=env,
        check=True,
        capture_output=True,
    )
    variants["PRPL C11 PCO"] = prpl_lib
    variant_flags["PRPL C11 PCO"] = ["prpl", *PRPL_BUILD_FLAGS]
    return driver, variants, variant_flags


def check_parity(
    variants: dict[str, pathlib.Path], cases: dict[str, tuple[int, int, int]], smoke: bool
) -> dict[str, object]:
    rng = random.Random(31022026)
    samples = [
        (1, 0, 1), (2, 0, 1), (31, 31, 9), (32, 5, 33),
        (33, 29, 55), (64, 1000000, 7), (0, 0, 1), (33, -1, 1),
    ]
    extra = 12 if smoke else 120
    samples += [(rng.randint(1, 256), rng.randint(0, 10000), rng.randint(1, 16)) for _ in range(extra)]
    checks = 0
    for name, lib_path in variants.items():
        lib = C.CDLL(str(lib_path))
        init = getattr(lib, "prpl_init", None)
        if init:
            init()
        for fn_name in cases:
            fn = getattr(lib, fn_name)
            fn.argtypes = [C.c_int64, C.c_int64, C.c_int64]
            fn.restype = C.c_int64
            for n, seed, q in samples:
                got = fn(n, seed, q)
                want = oracle(fn_name, n, seed, q)
                if got != want:
                    raise AssertionError(f"Parity mismatch {name}.{fn_name}({n},{seed},{q}): got {got}, want {want}")
                checks += 1
    return {
        "cases_per_function": len(samples),
        "implementations": len(variants),
        "functions": len(cases),
        "checks": checks,
        "parity": True,
    }


def run_rounds(
    driver: pathlib.Path,
    variants: dict[str, pathlib.Path],
    cases: dict[str, tuple[int, int, int]],
    rounds: int,
) -> list[dict[str, object]]:
    samples: list[dict[str, object]] = []
    rng = random.Random(1192)
    for round_idx in range(rounds):
        tasks = [(variant, fn) for variant in variants for fn in cases]
        rng.shuffle(tasks)
        for variant, fn in tasks:
            n, q, reps = cases[fn]
            seed = (round_idx * 137 + 199) % 10000
            cmd = [str(driver), str(variants[variant]), fn, str(n), str(seed), str(q), str(reps)]
            out = subprocess.check_output(cmd, text=True, timeout=60)
            got = json.loads(out)
            expected = sum(oracle(fn, n, seed + r, q) for r in range(reps))
            if got["checksum"] != expected or got["warm"] != oracle(fn, n, seed, q):
                raise AssertionError(f"Checksum mismatch for {variant}.{fn}: {got} != {expected}")
            samples.append({
                "round": round_idx,
                "variant": variant,
                "kernel": fn,
                "n": n,
                "q": q,
                "seed": seed,
                **got,
                "ns_per_call": got["ns"] / reps,
            })
    return samples


def summarize(
    samples: list[dict[str, object]],
    variants: dict[str, pathlib.Path],
    cases: dict[str, tuple[int, int, int]],
) -> dict[str, object]:
    summary: list[dict[str, object]] = []
    latency_ms: dict[str, dict[str, float]] = {}
    dispersion_ms: dict[str, dict[str, dict[str, object]]] = {}
    vmhwm_kib: dict[str, dict[str, float]] = {}
    for fn in cases:
        latency_ms[fn] = {}
        dispersion_ms[fn] = {}
        vmhwm_kib[fn] = {}
        for variant in variants:
            rows = [r for r in samples if r["variant"] == variant and r["kernel"] == fn]
            times = [float(r["ns_per_call"]) / 1e6 for r in rows]
            med_ms = round(statistics.median(times), 4)
            p95_ms = round(percentile(times, 95.0), 4)
            min_ms = round(min(times), 4)
            max_ms = round(max(times), 4)
            rounded_samples = [round(t, 4) for t in times]
            med_hwm = round(statistics.median(float(r["vmhwm_kib"]) for r in rows), 1)
            latency_ms[fn][variant] = med_ms
            vmhwm_kib[fn][variant] = med_hwm
            dispersion = {
                "samples": len(rows),
                "samples_ms": rounded_samples,
                "median_ms": med_ms,
                "p95_ms": p95_ms,
                "min_ms": min_ms,
                "max_ms": max_ms,
            }
            dispersion_ms[fn][variant] = dispersion
            summary.append({
                "kernel": fn,
                "variant": variant,
                **dispersion,
                "median_vmhwm_kib": med_hwm,
            })
    prpl_key = "PRPL C11 PCO"
    stream_speedup = round(
        latency_ms["stream_eager"][prpl_key] / max(latency_ms["stream_fused"][prpl_key], 1e-6), 2
    )
    graph_speedup = round(
        latency_ms["graph_scan"][prpl_key] / max(latency_ms["graph_csr"][prpl_key], 1e-6), 2
    )
    prpl_vs_c = {
        fn: round(latency_ms[fn][prpl_key] / max(latency_ms[fn]["C O3"], 1e-6), 2)
        for fn in cases
    }
    return {
        "summary": summary,
        "latency_ms": latency_ms,
        "dispersion_ms": dispersion_ms,
        "VmHWM_kib": vmhwm_kib,
        "PCO": {
            "enabled": True,
            "stream_fused_vs_eager_speedup": stream_speedup,
            "graph_csr_vs_scan_speedup": graph_speedup,
        },
        "diagnosis": {
            "harness_in_process_timing": True,
            "prpl_optimize_flag": True,
            "prpl_vs_c_ratio": prpl_vs_c,
            "notes": (
                "driver.c measures in-process CLOCK_MONOTONIC_RAW after dlopen + prpl_init + warmup. "
                "All four Annex H kernels (stream_eager, stream_fused, graph_scan, graph_csr) "
                "lower to unboxed native prpl_ufn_* functions via hypergraph-fed eager fusion "
                "and unboxed comprehension fill lowering."
            ),
        },
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Annex H matched compiler kernel benchmark.")
    parser.add_argument("--smoke", action="store_true", help="Run fast multi-sample smoke benchmark.")
    parser.add_argument("--rounds", type=int, default=None, help="Override interleaved sample rounds (>= 2).")
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    parser.add_argument("--out", type=pathlib.Path, default=None, help="Optional JSON receipt output path.")
    args = parser.parse_args(argv)

    prpl_bin = args.prpl.resolve()
    if not prpl_bin.is_file():
        raise FileNotFoundError(f"PRPL binary not found: {prpl_bin}")

    cases = SMOKE_CASES if args.smoke else FULL_CASES
    rounds = args.rounds if args.rounds is not None else (5 if args.smoke else 9)
    if rounds < 2:
        raise ValueError("--rounds must be >= 2 to report multi-sample dispersion")

    sha256 = compiler_sha256(prpl_bin)
    with tempfile.TemporaryDirectory(prefix="prpl_hypergraph_bench_") as tmp:
        driver, variants, variant_flags = build_artifacts(pathlib.Path(tmp), prpl_bin)
        parity = check_parity(variants, cases, args.smoke)
        samples = run_rounds(driver, variants, cases, rounds)

    agg = summarize(samples, variants, cases)
    receipt = {
        "benchmark": "hypergraph_compiler_matched_kernels",
        "mode": "smoke" if args.smoke else "full",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": sha256,
        "provenance": {
            "compiler_path": str(prpl_bin),
            "compiler_sha256": sha256,
            "prpl_flags": list(PRPL_BUILD_FLAGS),
            "variant_flags": variant_flags,
            "timing_methodology": "in-process CLOCK_MONOTONIC_RAW around reps loop after dlopen + prpl_init + 1 warmup call",
            "rounds": rounds,
        },
        "parity": parity,
        "PCO": agg["PCO"],
        "diagnosis": agg["diagnosis"],
        "latency_ms": agg["latency_ms"],
        "dispersion_ms": agg["dispersion_ms"],
        "VmHWM_kib": agg["VmHWM_kib"],
        "summary": agg["summary"],
    }
    payload = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(payload, encoding="utf-8")
    sys.stdout.write(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

"""Verified Systems Primitives FFI & kernel benchmark harness."""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"

sys.path.insert(0, str(BENCH_DIR))
import bench_ffi  # noqa: E402
import test as ref_test  # noqa: E402


def compile_targets(build_dir: pathlib.Path, prpl_bin: pathlib.Path) -> dict[str, pathlib.Path]:
    ref_dir = BENCH_DIR / "reference"
    native_lib = build_dir / "libprimitive.so"
    subprocess.run(
        ["gcc", "-O3", "-shared", "-fPIC", str(ref_dir / "view.c"), "-o", str(native_lib)],
        check=True,
        capture_output=True,
    )
    c_test = build_dir / "test_c"
    subprocess.run(
        ["gcc", "-O2", "-I", str(ref_dir), str(BENCH_DIR / "test.c"), str(ref_dir / "view.c"), "-o", str(c_test)],
        check=True,
        capture_output=True,
    )
    cpp_test = build_dir / "test_cpp"
    subprocess.run(
        ["g++", "-O2", "-std=c++20", "-I", str(ref_dir), str(BENCH_DIR / "test_cpp.cpp"),
         str(ref_dir / "view.c"), "-o", str(cpp_test)],
        check=True,
        capture_output=True,
    )
    prpl_lib = build_dir / "libhdbingest.so"
    ingest_dir = BENCH_DIR / "baseline" / "ingest"
    env = dict(os.environ, TMPDIR=str(build_dir))
    subprocess.run(
        [str(prpl_bin), "build", "--shared", "--level", "3", "--optimize",
         str(ingest_dir / "lib.prpl"), "-o", str(prpl_lib)],
        cwd=ingest_dir,
        env=env,
        check=True,
        capture_output=True,
    )
    return {
        "native_lib": native_lib,
        "c_test": c_test,
        "cpp_test": cpp_test,
        "prpl_lib": prpl_lib,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Systems primitives FFI & kernel benchmark.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke benchmark.")
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    parser.add_argument("--out", type=pathlib.Path, default=None, help="Optional JSON receipt output path.")
    args = parser.parse_args()

    prpl_bin = args.prpl.resolve()
    if not prpl_bin.is_file():
        raise FileNotFoundError(f"PRPL binary not found: {prpl_bin}")

    t_start = time.perf_counter_ns()
    with tempfile.TemporaryDirectory(prefix="prpl_sysprim_ffi_") as tmp:
        targets = compile_targets(pathlib.Path(tmp), prpl_bin)
        c_out = subprocess.check_output([str(targets["c_test"])], text=True, timeout=30).strip()
        cpp_out = subprocess.check_output([str(targets["cpp_test"])], text=True, timeout=30).strip()
        py_suite = ref_test.run_suite(targets["native_lib"], layout_cases=2000 if args.smoke else 100000)
        ffi = bench_ffi.run_ffi_comparison(
            targets["native_lib"],
            targets["prpl_lib"],
            count=20000 if args.smoke else 100000,
            rounds=4 if args.smoke else 12,
            warmup=1 if args.smoke else 2,
        )
    total_ms = round((time.perf_counter_ns() - t_start) / 1e6, 2)

    receipt = {
        "benchmark": "systems_primitives_ffi",
        "mode": "smoke" if args.smoke else "full",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": hashlib.sha256(prpl_bin.read_bytes()).hexdigest(),
        "latency_ms": {
            "prpl_p50_ms": ffi["prpl_p50_ms"],
            "reference_p50_ms": ffi["reference_p50_ms"],
            "total_harness_ms": total_ms,
        },
        "throughput": {
            "prpl_m_elems_per_sec": ffi["prpl_m_elems_per_sec"],
            "reference_m_elems_per_sec": ffi["reference_m_elems_per_sec"],
        },
        "ffi_comparison": ffi,
        "reference_checks": {
            "c": c_out,
            "cpp": cpp_out,
            "python": py_suite,
        },
    }
    payload = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(payload, encoding="utf-8")
    sys.stdout.write(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

"""Verified Systems Primitives FFI & kernel benchmark harness across C, C++, Python/NumPy, and WASM."""
from __future__ import annotations

import argparse
import ctypes as C
from datetime import datetime, timezone
import hashlib
import json
import math
import os
import pathlib
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import numpy as np

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"

sys.path.insert(0, str(BENCH_DIR))
import bench_ffi  # noqa: E402
import test as ref_test  # noqa: E402

C_BENCH_SRC = """
#define _POSIX_C_SOURCE 199309L
#include "view.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static uint64_t now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

int main(int argc, char **argv) {
    size_t count = (size_t)strtoull(argv[1], NULL, 10);
    int rounds = atoi(argv[2]);
    int warmup = atoi(argv[3]);
    int64_t *in = malloc(count * sizeof(int64_t));
    int64_t *out = malloc(count * sizeof(int64_t));
    if (!in || !out) return 2;
    int64_t expected_sum = 0;
    size_t expected_len = 0;
    for (size_t i = 0; i < count; i++) {
        in[i] = (int64_t)i;
        if (in[i] % 4 != 0) {
            expected_sum += (in[i] % 1024) + 1;
            expected_len++;
        }
    }
    p_view src = {2, P_I64, P_READONLY, 0, count * sizeof(int64_t), 0, count, 8, in};
    p_view dst = {2, P_I64, 0, 0, count * sizeof(int64_t), 0, count, 8, out};
    printf("{\\"samples_ms\\":[");
    int first = 1;
    int parity_ok = 1;
    for (int r = 0; r < rounds; r++) {
        uint64_t written = 0;
        uint64_t t0 = now_ns();
        uint32_t st = p_transform_weights(&src, &dst, &written);
        uint64_t dt = now_ns() - t0;
        int64_t sum = 0;
        for (uint64_t i = 0; i < written; i++) sum += out[i];
        if (st != P_OK || written != expected_len || sum != expected_sum) parity_ok = 0;
        if (r >= warmup) {
            if (!first) printf(",");
            first = 0;
            printf("%.6f", (double)dt / 1e6);
        }
    }
    printf("],\\"parity_ok\\":%s,\\"elements\\":%zu}\\n", parity_ok ? "true" : "false", count);
    free(out);
    free(in);
    return parity_ok ? 0 : 1;
}
"""

CPP_BENCH_SRC = """
#include "view.h"
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <iostream>
#include <vector>

int main(int argc, char **argv) {
    size_t count = static_cast<size_t>(std::strtoull(argv[1], nullptr, 10));
    int rounds = std::atoi(argv[2]);
    int warmup = std::atoi(argv[3]);
    std::vector<int64_t> in(count), out(count);
    int64_t expected_sum = 0;
    size_t expected_len = 0;
    for (size_t i = 0; i < count; ++i) {
        in[i] = static_cast<int64_t>(i);
        if (in[i] % 4 != 0) {
            expected_sum += (in[i] % 1024) + 1;
            ++expected_len;
        }
    }
    p_view src{2, P_I64, P_READONLY, 0, count * sizeof(int64_t), 0, count, 8, in.data()};
    p_view dst{2, P_I64, 0, 0, count * sizeof(int64_t), 0, count, 8, out.data()};
    std::cout << "{\\"samples_ms\\":[";
    bool first = true;
    bool parity_ok = true;
    for (int r = 0; r < rounds; ++r) {
        uint64_t written = 0;
        auto t0 = std::chrono::steady_clock::now();
        uint32_t st = p_transform_weights(&src, &dst, &written);
        auto t1 = std::chrono::steady_clock::now();
        double ms = std::chrono::duration<double, std::milli>(t1 - t0).count();
        int64_t sum = 0;
        for (uint64_t i = 0; i < written; ++i) sum += out[i];
        if (st != P_OK || written != expected_len || sum != expected_sum) parity_ok = false;
        if (r >= warmup) {
            if (!first) std::cout << ",";
            first = false;
            std::cout << ms;
        }
    }
    std::cout << "],\\"parity_ok\\":" << (parity_ok ? "true" : "false")
              << ",\\"elements\\":" << count << "}\\n";
    return parity_ok ? 0 : 1;
}
"""

WASM_PRPL_PATH = pathlib.Path(__file__).resolve().parent / "wasm_bulk.prpl"

REQUIRED_INTERFACES = ("c", "cpp", "python_numpy", "wasm")


def all_interfaces_valid(interfaces: dict[str, dict[str, object]]) -> bool:
    """Return True only when every required interface is measured with parity_ok=True."""
    for name in REQUIRED_INTERFACES:
        entry = interfaces.get(name)
        if not isinstance(entry, dict):
            return False
        if entry.get("status") != "measured" or entry.get("parity_ok") is not True:
            return False
    return True


def percentile(values: list[float], pct: float) -> float:
    ordered = sorted(values)
    if len(ordered) == 1:
        return ordered[0]
    rank = (pct / 100.0) * (len(ordered) - 1)
    low = math.floor(rank)
    high = math.ceil(rank)
    if low == high:
        return ordered[low]
    return ordered[low] + (ordered[high] - ordered[low]) * (rank - low)


def format_latency_stats(samples_ms: list[float]) -> dict[str, object]:
    if not samples_ms:
        return {"median_ms": None, "p95_ms": None, "min_ms": None, "max_ms": None, "samples_ms": [], "samples": 0}
    return {
        "median_ms": round(statistics.median(samples_ms), 4),
        "p95_ms": round(percentile(samples_ms, 95.0), 4),
        "min_ms": round(min(samples_ms), 4),
        "max_ms": round(max(samples_ms), 4),
        "samples_ms": [round(s, 4) for s in samples_ms],
        "samples": len(samples_ms),
    }


def make_interface_record(
    *,
    status: str,
    samples_ms: list[float],
    elements: int,
    parity_ok: bool,
    provenance: dict[str, object],
) -> dict[str, object]:
    stats = format_latency_stats(samples_ms)
    med = stats["median_ms"]
    throughput = None
    if status == "measured" and isinstance(med, (int, float)) and med > 0:
        throughput = round((elements / 1e6) / (med / 1e3), 2)
    return {
        "status": status,
        "latency_ms": stats,
        "throughput": throughput,
        "units": "M elems/s",
        "parity_ok": parity_ok,
        "provenance": provenance,
    }


def compile_targets(build_dir: pathlib.Path, prpl_bin: pathlib.Path) -> dict[str, pathlib.Path]:
    ref_dir = BENCH_DIR / "reference"
    native_lib = build_dir / "libprimitive.so"
    subprocess.run(
        ["gcc", "-O3", "-shared", "-fPIC", str(ref_dir / "view.c"), "-o", str(native_lib)],
        check=True, capture_output=True,
    )
    c_test = build_dir / "test_c"
    subprocess.run(
        ["gcc", "-O2", "-I", str(ref_dir), str(BENCH_DIR / "test.c"), str(ref_dir / "view.c"), "-o", str(c_test)],
        check=True, capture_output=True,
    )
    cpp_test = build_dir / "test_cpp"
    subprocess.run(
        ["g++", "-O2", "-std=c++20", "-I", str(ref_dir), str(BENCH_DIR / "test_cpp.cpp"),
         str(ref_dir / "view.c"), "-o", str(cpp_test)],
        check=True, capture_output=True,
    )
    c_bench_src = build_dir / "bench_c.c"
    c_bench_src.write_text(C_BENCH_SRC, encoding="utf-8")
    c_bench = build_dir / "bench_c"
    subprocess.run(
        ["gcc", "-O3", "-I", str(ref_dir), str(c_bench_src), str(ref_dir / "view.c"), "-o", str(c_bench)],
        check=True, capture_output=True,
    )
    cpp_bench_src = build_dir / "bench_cpp.cpp"
    cpp_bench_src.write_text(CPP_BENCH_SRC, encoding="utf-8")
    cpp_bench = build_dir / "bench_cpp"
    subprocess.run(
        ["g++", "-O3", "-std=c++20", "-I", str(ref_dir), str(cpp_bench_src), str(ref_dir / "view.c"), "-o", str(cpp_bench)],
        check=True, capture_output=True,
    )
    prpl_lib = build_dir / "libhdbingest.so"
    ingest_dir = BENCH_DIR / "baseline" / "ingest"
    env = dict(os.environ, TMPDIR=str(build_dir))
    subprocess.run(
        [str(prpl_bin), "build", "--shared", "--level", "3", "--optimize",
         str(ingest_dir / "lib.prpl"), "-o", str(prpl_lib)],
        cwd=ingest_dir, env=env, check=True, capture_output=True,
    )
    return {
        "native_lib": native_lib, "c_test": c_test, "cpp_test": cpp_test,
        "c_bench": c_bench, "cpp_bench": cpp_bench, "prpl_lib": prpl_lib,
    }


def measure_python_numpy_interface(
    prpl_path: pathlib.Path,
    count: int,
    rounds: int,
    warmup: int,
    compiler_sha256: str,
) -> dict[str, object]:
    prpl = C.CDLL(str(prpl_path))
    prpl.prpl_buffer_import_v1.argtypes = [
        C.POINTER(bench_ffi.Layout), C.c_void_p, bench_ffi.Drop, C.c_uint32, C.POINTER(bench_ffi.Buffer),
    ]
    prpl.prpl_buffer_import_v1.restype = C.c_uint32
    prpl.prpl_v1_array_weights.argtypes = [C.POINTER(bench_ffi.Buffer), C.POINTER(bench_ffi.Buffer)]
    prpl.prpl_v1_array_weights.restype = C.c_uint32
    prpl.prpl_buffer_release_v1.argtypes = [C.POINTER(bench_ffi.Buffer)]
    prpl.prpl_buffer_release_v1.restype = C.c_uint32
    prpl.prpl_init()

    x = np.arange(count, dtype=np.int64)
    expected = x[x % 4 != 0] % 1024 + 1
    source = bench_ffi.Layout(1, 1, 1, 0, x.nbytes, 0, len(x), 8, x.ctypes.data)
    buf = bench_ffi.Buffer()
    if prpl.prpl_buffer_import_v1(C.byref(source), None, bench_ffi._noop_drop, 0, C.byref(buf)) != 0:
        raise RuntimeError("prpl_buffer_import_v1 failed")

    samples_ms: list[float] = []
    parity_ok = True
    for i in range(rounds):
        ob = bench_ffi.Buffer()
        t0 = time.perf_counter_ns()
        status = prpl.prpl_v1_array_weights(C.byref(buf), C.byref(ob))
        dt_ms = (time.perf_counter_ns() - t0) / 1e6
        vals = np.ctypeslib.as_array(C.cast(ob.layout.base, C.POINTER(C.c_int64)), shape=(ob.layout.count,))
        if status != 1 or ob.layout.count != len(expected) or not np.array_equal(vals, expected):
            parity_ok = False
        del vals
        prpl.prpl_buffer_release_v1(C.byref(ob))
        if i >= warmup:
            samples_ms.append(dt_ms)
    prpl.prpl_buffer_release_v1(C.byref(buf))
    return make_interface_record(
        status="measured",
        samples_ms=samples_ms,
        elements=count,
        parity_ok=parity_ok,
        provenance={
            "interface": "python_numpy",
            "binding": "ctypes + numpy.ndarray -> prpl_v1_array_weights",
            "numpy_version": np.__version__,
            "compiler_sha256": compiler_sha256,
            "flags": ["build", "--shared", "--level", "3", "--optimize"],
        },
    )


def measure_wasm_interface(
    build_dir: pathlib.Path,
    prpl_bin: pathlib.Path,
    count: int,
    rounds: int,
    warmup: int,
    compiler_sha256: str,
    *,
    node_bin: str | None = None,
) -> dict[str, object]:
    resolved_node = node_bin if node_bin is not None else shutil.which("node")
    if not resolved_node or not pathlib.Path(resolved_node).is_file():
        return make_interface_record(
            status="unavailable",
            samples_ms=[],
            elements=count,
            parity_ok=False,
            provenance={
                "interface": "wasm",
                "backend": "wasm-lite",
                "compiler_sha256": compiler_sha256,
                "reason": "No supported WASM host runtime (node / wasmtime) found on PATH",
            },
        )
    wasm_out = build_dir / "bulk_ingest.wasm"
    subprocess.run(
        [str(prpl_bin), "build", "--level", "2", "--backend", "wasm-lite", str(WASM_PRPL_PATH), "-o", str(wasm_out)],
        check=True, capture_output=True,
    )
    wasm_bytes = wasm_out.read_bytes()
    expected_sum = sum(i % 1024 + 1 for i in range(count) if i % 4 != 0)
    js_path = build_dir / "bench_wasm.mjs"
    js_path.write_text(
        f"""import fs from "node:fs";
const bytes = fs.readFileSync({str(wasm_out)!r});
const mod = new WebAssembly.Module(bytes);
const inst = new WebAssembly.Instance(mod, {{env: {{print_i64: () => {{}}, print_str: () => {{}}, print_nl: () => {{}}}}}});
const {{ transform_weights_bulk, fuel }} = inst.exports;
const count = {count}n, rounds = {rounds}, warmup = {warmup}, want = {expected_sum}n;
const fuelBudget = count * 4n + 4096n;
const samples = [];
let parityOk = WebAssembly.validate(bytes) && typeof transform_weights_bulk === "function";
for (let r = 0; r < rounds; r++) {{
  if (fuel) fuel.value = fuelBudget;
  const t0 = process.hrtime.bigint();
  const sum = transform_weights_bulk(count);
  const ms = Number(process.hrtime.bigint() - t0) / 1e6;
  if (sum !== want) parityOk = false;
  if (r >= warmup) samples.push(ms);
}}
console.log(JSON.stringify({{samples_ms: samples, parity_ok: parityOk, host_version: process.version}}));
""",
        encoding="utf-8",
    )
    got = json.loads(subprocess.check_output([resolved_node, str(js_path)], text=True, timeout=60))
    return make_interface_record(
        status="measured",
        samples_ms=[float(x) for x in got["samples_ms"]],
        elements=count,
        parity_ok=bool(got["parity_ok"]),
        provenance={
            "interface": "wasm",
            "backend": "wasm-lite",
            "abi": "bulk_wasm_call transform_weights_bulk(count)",
            "runtime": f"node {got['host_version']}",
            "compiler_sha256": compiler_sha256,
            "flags": ["build", "--level", "2", "--backend", "wasm-lite"],
            "wasm_bytes": len(wasm_bytes),
            "wasm_sha256": hashlib.sha256(wasm_bytes).hexdigest(),
        },
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Systems primitives FFI & kernel benchmark.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke benchmark.")
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    parser.add_argument("--out", type=pathlib.Path, default=None, help="Optional JSON receipt output path.")
    args = parser.parse_args(argv)

    prpl_bin = args.prpl.resolve()
    if not prpl_bin.is_file():
        raise FileNotFoundError(f"PRPL binary not found: {prpl_bin}")

    compiler_sha256 = hashlib.sha256(prpl_bin.read_bytes()).hexdigest()
    count = 20000 if args.smoke else 100000
    rounds = 5 if args.smoke else 12
    warmup = 1 if args.smoke else 2
    t_start = time.perf_counter_ns()

    with tempfile.TemporaryDirectory(prefix="prpl_sysprim_ffi_") as tmp:
        tmp_path = pathlib.Path(tmp)
        targets = compile_targets(tmp_path, prpl_bin)
        c_out = subprocess.check_output([str(targets["c_test"])], text=True, timeout=30).strip()
        cpp_out = subprocess.check_output([str(targets["cpp_test"])], text=True, timeout=30).strip()
        c_bench = json.loads(
            subprocess.check_output([str(targets["c_bench"]), str(count), str(rounds), str(warmup)], text=True, timeout=30)
        )
        cpp_bench = json.loads(
            subprocess.check_output([str(targets["cpp_bench"]), str(count), str(rounds), str(warmup)], text=True, timeout=30)
        )
        py_suite = ref_test.run_suite(targets["native_lib"], layout_cases=2000 if args.smoke else 100000)
        ffi = bench_ffi.run_ffi_comparison(
            targets["native_lib"], targets["prpl_lib"], count=count, rounds=rounds, warmup=warmup
        )
        py_iface = measure_python_numpy_interface(targets["prpl_lib"], count, rounds, warmup, compiler_sha256)
        wasm_iface = measure_wasm_interface(tmp_path, prpl_bin, count, rounds, warmup, compiler_sha256)

    total_ms = round((time.perf_counter_ns() - t_start) / 1e6, 2)
    interfaces = {
        "c": make_interface_record(
            status="measured",
            samples_ms=[float(x) for x in c_bench["samples_ms"]],
            elements=count,
            parity_ok=bool(c_bench["parity_ok"]) and "PASS" in c_out,
            provenance={"interface": "c", "compiler": "gcc -O3", "abi": "p_view p_transform_weights"},
        ),
        "cpp": make_interface_record(
            status="measured",
            samples_ms=[float(x) for x in cpp_bench["samples_ms"]],
            elements=count,
            parity_ok=bool(cpp_bench["parity_ok"]) and "PASS" in cpp_out,
            provenance={"interface": "cpp", "compiler": "g++ -O3 -std=c++20", "abi": "p_view p_transform_weights"},
        ),
        "python_numpy": py_iface,
        "wasm": wasm_iface,
    }
    all_ok = all_interfaces_valid(interfaces)
    receipt = {
        "benchmark": "systems_primitives_ffi",
        "mode": "smoke" if args.smoke else "full",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": compiler_sha256,
        "all_interfaces_ok": all_ok,
        "provenance": {
            "compiler_path": str(prpl_bin),
            "compiler_sha256": compiler_sha256,
            "count": count,
            "rounds": rounds,
            "warmup": warmup,
        },
        "interfaces": interfaces,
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
        "reference_checks": {"c": c_out, "cpp": cpp_out, "python": py_suite},
    }
    payload = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(payload, encoding="utf-8")
    sys.stdout.write(payload)
    return 0 if all_ok else 1


if __name__ == "__main__":
    raise SystemExit(main())

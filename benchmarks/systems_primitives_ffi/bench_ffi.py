"""Compare filter+map across PRPL C11 shared library ABI and borrowed C view ABI."""
from __future__ import annotations

import ctypes as C
import json
import os
import pathlib
import statistics
import sys
import time
import numpy as np


class Layout(C.Structure):
    _fields_ = [
        ("version", C.c_uint32),
        ("kind", C.c_uint32),
        ("flags", C.c_uint32),
        ("reserved", C.c_uint32),
        ("bytes", C.c_uint64),
        ("offset", C.c_uint64),
        ("count", C.c_uint64),
        ("stride", C.c_int64),
        ("base", C.c_void_p),
    ]


class Buffer(C.Structure):
    _fields_ = [("layout", Layout), ("owner", C.c_void_p)]


class Drop(C._CFuncPtr):
    _argtypes_ = [C.c_void_p]
    _restype_ = None
    _flags_ = C._FUNCFLAG_CDECL


@Drop
def _noop_drop(_ptr: int) -> None:
    pass


def bind_libraries(native_path: pathlib.Path, prpl_path: pathlib.Path) -> tuple[C.CDLL, C.CDLL]:
    native = C.CDLL(str(native_path))
    prpl = C.CDLL(str(prpl_path))
    prpl.prpl_buffer_import_v1.argtypes = [
        C.POINTER(Layout), C.c_void_p, Drop, C.c_uint32, C.POINTER(Buffer),
    ]
    prpl.prpl_buffer_import_v1.restype = C.c_uint32
    prpl.prpl_v1_array_weights.argtypes = [C.POINTER(Buffer), C.POINTER(Buffer)]
    prpl.prpl_v1_array_weights.restype = C.c_uint32
    prpl.prpl_buffer_release_v1.argtypes = [C.POINTER(Buffer)]
    prpl.prpl_buffer_release_v1.restype = C.c_uint32
    native.p_transform_weights.argtypes = [
        C.POINTER(Layout), C.POINTER(Layout), C.POINTER(C.c_uint64),
    ]
    native.p_transform_weights.restype = C.c_uint32
    prpl.prpl_init()
    return native, prpl


def run_ffi_comparison(
    native_path: pathlib.Path,
    prpl_path: pathlib.Path,
    count: int = 100000,
    rounds: int = 12,
    warmup: int = 2,
) -> dict[str, object]:
    native, prpl = bind_libraries(native_path, prpl_path)
    x = np.arange(count, dtype=np.int64)
    out = np.empty_like(x)
    expected = x[x % 4 != 0] % 1024 + 1
    source = Layout(1, 1, 1, 0, x.nbytes, 0, len(x), 8, x.ctypes.data)
    buf = Buffer()
    if prpl.prpl_buffer_import_v1(C.byref(source), None, _noop_drop, 0, C.byref(buf)) != 0:
        raise RuntimeError("prpl_buffer_import_v1 failed")

    src = Layout(2, 5, 1, 0, x.nbytes, 0, len(x), 8, x.ctypes.data)
    dst = Layout(2, 5, 0, 0, out.nbytes, 0, len(out), 8, out.ctypes.data)
    prpl_ns: list[int] = []
    ref_ns: list[int] = []
    for i in range(rounds):
        for mode in ([0, 1] if i % 2 == 0 else [1, 0]):
            if mode == 0:
                ob = Buffer()
                t0 = time.perf_counter_ns()
                status = prpl.prpl_v1_array_weights(C.byref(buf), C.byref(ob))
                dt = time.perf_counter_ns() - t0
                if status != 1 or ob.layout.count != len(expected):
                    raise AssertionError(f"PRPL FFI status={status} count={ob.layout.count}")
                vals = np.ctypeslib.as_array(
                    C.cast(ob.layout.base, C.POINTER(C.c_int64)), shape=(ob.layout.count,)
                )
                if not np.array_equal(vals, expected):
                    raise AssertionError("PRPL FFI parity mismatch")
                del vals
                prpl.prpl_buffer_release_v1(C.byref(ob))
                if i >= warmup:
                    prpl_ns.append(dt)
            else:
                written = C.c_uint64()
                t0 = time.perf_counter_ns()
                status = native.p_transform_weights(C.byref(src), C.byref(dst), C.byref(written))
                dt = time.perf_counter_ns() - t0
                if status != 0 or written.value != len(expected) or not np.array_equal(out[: written.value], expected):
                    raise AssertionError("Reference FFI parity mismatch")
                if i >= warmup:
                    ref_ns.append(dt)
    prpl.prpl_buffer_release_v1(C.byref(buf))

    prpl_p50_ms = statistics.median(prpl_ns) / 1e6
    ref_p50_ms = statistics.median(ref_ns) / 1e6
    return {
        "input_elements": len(x),
        "output_elements": len(expected),
        "samples": len(prpl_ns),
        "prpl_p50_ms": round(prpl_p50_ms, 4),
        "reference_p50_ms": round(ref_p50_ms, 4),
        "prpl_m_elems_per_sec": round((len(x) / 1e6) / max(prpl_p50_ms / 1e3, 1e-9), 2),
        "reference_m_elems_per_sec": round((len(x) / 1e6) / max(ref_p50_ms / 1e3, 1e-9), 2),
        "speedup": round(prpl_p50_ms / max(ref_p50_ms, 1e-9), 3),
        "parity": True,
    }


def main() -> int:
    native_path = pathlib.Path(os.environ.get("PRPL_NATIVE_VIEW_LIB", sys.argv[1]))
    prpl_path = pathlib.Path(os.environ.get("PRPL_INGEST_LIB", sys.argv[2]))
    result = run_ffi_comparison(native_path, prpl_path)
    sys.stdout.write(json.dumps(result, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

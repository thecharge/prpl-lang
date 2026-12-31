"""Randomized layout validation and exhaustive i8 dot product parity tests."""
from __future__ import annotations

import ctypes as C
import json
import pathlib
import random
import sys
import numpy as np


class View(C.Structure):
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


class Range(C.Structure):
    _fields_ = [("low", C.c_uint64), ("high", C.c_uint64)]


def load_view_lib(lib_path: pathlib.Path) -> C.CDLL:
    lib = C.CDLL(str(lib_path))
    lib.p_validate.argtypes = [C.POINTER(View), C.POINTER(Range)]
    lib.p_validate.restype = C.c_uint32
    lib.p_dot_i8.argtypes = [C.POINTER(View), C.POINTER(View), C.POINTER(C.c_int32)]
    lib.p_dot_i8.restype = C.c_uint32
    lib.p_filter_positive.argtypes = [C.POINTER(View), C.POINTER(View), C.POINTER(C.c_uint64)]
    lib.p_filter_positive.restype = C.c_uint32
    lib.p_admit_body.argtypes = [C.c_uint64, C.c_uint64, C.c_uint64, C.c_uint64, C.POINTER(C.c_uint64)]
    lib.p_admit_body.restype = C.c_uint32
    return lib


def check_layout_fuzz(lib: C.CDLL, cases: int) -> None:
    rng = random.Random(310126)
    backing = (C.c_uint8 * 256)()
    addr = C.addressof(backing)
    for _ in range(cases):
        length = rng.randrange(257)
        off = rng.randrange(270)
        count = rng.randrange(40)
        stride = rng.randrange(-32, 33)
        kind = rng.choice([1, 2, 3, 4])
        width = 1 if kind == 1 else 4
        v = View(2, kind, 1, 0, length, off, count, stride, addr)
        r = Range()
        expect = off <= length and (
            count == 0
            or abs(stride) >= width
            and addr % width == off % width == stride % width == 0
            and off + min(0, (count - 1) * stride) >= 0
            and off + max(0, (count - 1) * stride) + width <= length
        )
        status = lib.p_validate(C.byref(v), C.byref(r))
        if (status == 0) != expect:
            raise AssertionError(f"p_validate mismatch: {(off, count, stride, width, length, status, expect)}")
        if expect and count:
            want_range = (off + min(0, (count - 1) * stride), off + max(0, (count - 1) * stride) + width)
            if (r.low, r.high) != want_range:
                raise AssertionError(f"range mismatch: {(r.low, r.high)} != {want_range}")


def check_dot_and_guards(lib: C.CDLL) -> int:
    a, b = np.meshgrid(np.arange(-128, 128, dtype=np.int8), np.arange(-128, 128, dtype=np.int8))
    a = a.flatten()
    b = b.flatten()
    positions = 0
    for start in range(0, len(a), 4096):
        x, y = a[start : start + 4096], b[start : start + 4096]
        for reverse in (False, True):
            off = (len(x) - 1) if reverse else 0
            stride = -1 if reverse else 1
            va = View(2, 1, 1, 0, x.nbytes, off, len(x), stride, x.ctypes.data)
            vb = View(2, 1, 1, 0, y.nbytes, off, len(y), stride, y.ctypes.data)
            val = C.c_int32()
            if lib.p_dot_i8(C.byref(va), C.byref(vb), C.byref(val)) != 0:
                raise AssertionError("p_dot_i8 failed")
            if val.value != int((x.astype(np.int64) * y.astype(np.int64)).sum()):
                raise AssertionError("p_dot_i8 value mismatch")
            positions += len(x)

    data = np.array([0, 5, -2, 7, 0, 9], dtype=np.int32)
    v = View(2, 2, 0, 0, data.nbytes, 0, len(data), 4, data.ctypes.data)
    written = C.c_uint64()
    if lib.p_filter_positive(C.byref(v), C.byref(v), C.byref(written)) != 0:
        raise AssertionError("in-place filter failed")
    if written.value != 3 or data[:3].tolist() != [5, 7, 9]:
        raise AssertionError("in-place filter wrong output")

    next_val = C.c_uint64(77)
    if lib.p_admit_body(2**64 - 2, 1, 2**64 - 1, 2**64 - 1, C.byref(next_val)) != 0:
        raise AssertionError("p_admit_body boundary failed")
    if lib.p_admit_body(2**64 - 2, 2, 2**64 - 1, 2**64 - 1, C.byref(next_val)) == 0:
        raise AssertionError("p_admit_body overflow should fail")
    return positions


def run_suite(lib_path: pathlib.Path, layout_cases: int = 100000) -> dict[str, object]:
    lib = load_view_lib(lib_path)
    check_layout_fuzz(lib, layout_cases)
    positions = check_dot_and_guards(lib)
    return {
        "layout_random_cases": layout_cases,
        "signed_pair_positions": positions,
        "unique_signed_pairs": 65536,
        "inplace_and_alias_guard": "PASS",
        "overflow_and_body_quota": "PASS",
        "platform_abi_size": C.sizeof(View),
    }


def main() -> int:
    lib_path = pathlib.Path(sys.argv[1])
    cases = int(sys.argv[2]) if len(sys.argv) > 2 else 100000
    sys.stdout.write(json.dumps(run_suite(lib_path, cases), indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

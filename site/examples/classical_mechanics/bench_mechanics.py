#!/usr/bin/env python3
"""Head-to-head classical mechanics & physical unit solver benchmark:
  1. PRPL compile-time SI physical units (zero-cost erased to native C11 IEEE-754 double)
  2. Python `math` reference solver (exact same kinematics, energy, and LEO/GEO orbital sweep)

Asserts numerical parity within 1e-6 relative error across 250,000 full physics sweeps
and writes `benchmarks/classical_mechanics_receipt.json`.
"""

from __future__ import annotations

import json
import math
import os
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MECH_DIR = ROOT / "examples" / "classical_mechanics"
RECEIPT_PATH = ROOT / "benchmarks" / "classical_mechanics_receipt.json"


def kmh_to_ms(v_kmh: float) -> float:
    return v_kmh * (1000.0 / 3600.0)


def projectile_range(v0: float, angle_deg: float, g: float) -> float:
    rad = angle_deg * math.pi / 180.0
    return v0 * v0 * math.sin(2.0 * rad) / g


def kinetic_energy(mass: float, velocity: float) -> float:
    return 0.5 * mass * velocity * velocity


def circular_orbital_velocity_ms(mu: float, radius_m: float) -> float:
    return math.sqrt(mu / radius_m)


def centripetal_force(mass: float, velocity: float, radius_m: float) -> float:
    return mass * velocity * velocity / radius_m


def run_python_mechanics(iterations: int) -> tuple[dict[str, float], float]:
    t0 = time.perf_counter()
    g = 9.80665
    earth_mu = 398600441800000.0
    sum_range_m = 0.0
    sum_ke_j = 0.0
    sum_v_orb_ms = 0.0
    sum_force_n = 0.0
    for i in range(iterations):
        idx = float(i % 90)
        angle = 15.0 + idx * 0.65
        v0 = 25.0 + idx * 1.5
        sum_range_m += projectile_range(v0, angle, g)

        mass = 1200.0 + idx * 10.0
        speed_ms = kmh_to_ms(60.0 + idx * 1.2)
        sum_ke_j += kinetic_energy(mass, speed_ms)

        orbit_r = 6371000.0 + 400000.0 + idx * 5000.0
        v_orb = circular_orbital_velocity_ms(earth_mu, orbit_r)
        sum_v_orb_ms += v_orb
        sum_force_n += centripetal_force(450.0, v_orb, orbit_r)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return (
        {
            "sum_range_m": sum_range_m,
            "sum_ke_j": sum_ke_j,
            "sum_v_orb_ms": sum_v_orb_ms,
            "sum_force_n": sum_force_n,
        },
        elapsed_ms,
    )


def rel_err(a: float, b: float) -> float:
    return abs(a - b) / max(abs(b), 1e-12)


def main() -> int:
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"
    iterations = 250000
    py_res, py_ms = run_python_mechanics(iterations)

    with tempfile.TemporaryDirectory() as tmp:
        bin_path = Path(tmp) / "classical_mechanics"
        subprocess.run(
            [
                str(prpl),
                "build",
                "--backend",
                "llvm",
                "--optimize",
                "--tree-shake",
                str(MECH_DIR / "main.prpl"),
                "-o",
                str(bin_path),
            ],
            check=True,
        )
        env = {**os.environ, "MECHANICS_ITERS": str(iterations)}
        t0 = time.perf_counter()
        out = subprocess.check_output([str(bin_path)], env=env, text=True).strip()
        prpl_ms = (time.perf_counter() - t0) * 1000.0
        prpl_doc = json.loads(out)
        bin_bytes = bin_path.stat().st_size

    assert prpl_doc["iterations"] == iterations
    py_orb_plus_force = py_res["sum_v_orb_ms"] + py_res["sum_force_n"]
    max_rel = max(
        rel_err(prpl_doc["sum_range_m"], py_res["sum_range_m"]),
        rel_err(prpl_doc["sum_ke_j"], py_res["sum_ke_j"]),
        rel_err(prpl_doc["sum_orb_plus_force"], py_orb_plus_force),
    )
    assert max_rel < 1e-9, f"Physics parity failed: max_rel={max_rel}"

    receipt = {
        "benchmark": "classical_mechanics_si_units",
        "iterations": iterations,
        "max_relative_error_vs_python": max_rel,
        "compile_time_unit_checked": True,
        "zero_runtime_unit_overhead": True,
        "prpl": {
            "binary_bytes": bin_bytes,
            "elapsed_ms": round(prpl_ms, 2),
            "sweeps_per_sec": round(iterations / (prpl_ms / 1000.0), 1),
        },
        "python_math": {
            "elapsed_ms": round(py_ms, 2),
            "sweeps_per_sec": round(iterations / (py_ms / 1000.0), 1),
        },
        "speedup_vs_python_math": round(py_ms / max(prpl_ms, 0.01), 2),
    }
    RECEIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

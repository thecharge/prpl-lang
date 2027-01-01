"""Contract tests for hypergraph_compiler and systems_primitives_ffi benchmark receipts (X29, X31)."""
from __future__ import annotations

import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
PRPL_BIN = REPO_ROOT / "target" / "release" / "prpl"
HYPERGRAPH_SCRIPT = REPO_ROOT / "benchmarks" / "hypergraph_compiler" / "run.py"
SYSPRIM_SCRIPT = REPO_ROOT / "benchmarks" / "systems_primitives_ffi" / "run.py"


def _load_module(name: str, path: pathlib.Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class BenchmarkReceiptsContractTest(unittest.TestCase):
    def test_hypergraph_compiler_smoke_receipt_has_dispersion_and_provenance(self) -> None:
        self.assertTrue(PRPL_BIN.is_file(), f"Missing release binary: {PRPL_BIN}")
        proc = subprocess.run(
            [sys.executable, str(HYPERGRAPH_SCRIPT), "--smoke", "--prpl", str(PRPL_BIN)],
            check=True,
            capture_output=True,
            text=True,
            timeout=120,
        )
        receipt = json.loads(proc.stdout)
        self.assertEqual(receipt["benchmark"], "hypergraph_compiler_matched_kernels")
        self.assertEqual(receipt["mode"], "smoke")
        self.assertEqual(len(receipt["compiler_sha256"]), 64)
        self.assertTrue(receipt["parity"]["parity"])

        prov = receipt["provenance"]
        self.assertEqual(prov["compiler_sha256"], receipt["compiler_sha256"])
        self.assertIn("--optimize", prov["prpl_flags"])
        self.assertGreaterEqual(prov["rounds"], 2)
        self.assertIn("C O3", prov["variant_flags"])
        self.assertIn("PRPL C11 PCO", prov["variant_flags"])

        diag = receipt["diagnosis"]
        self.assertTrue(diag["harness_in_process_timing"])
        self.assertTrue(diag["prpl_optimize_flag"])
        self.assertIn("stream_fused", diag["prpl_vs_c_ratio"])
        self.assertIn("graph_csr", diag["prpl_vs_c_ratio"])

        for row in receipt["summary"]:
            self.assertGreaterEqual(row["samples"], 2)
            self.assertEqual(len(row["samples_ms"]), row["samples"])
            self.assertLessEqual(row["min_ms"], row["median_ms"])
            self.assertLessEqual(row["median_ms"], row["p95_ms"])
            self.assertLessEqual(row["p95_ms"], row["max_ms"])
            disp = receipt["dispersion_ms"][row["kernel"]][row["variant"]]
            self.assertEqual(disp["median_ms"], row["median_ms"])
            self.assertEqual(disp["p95_ms"], row["p95_ms"])

    def test_systems_primitives_ffi_smoke_receipt_records_all_four_interfaces(self) -> None:
        self.assertTrue(PRPL_BIN.is_file(), f"Missing release binary: {PRPL_BIN}")
        proc = subprocess.run(
            [sys.executable, str(SYSPRIM_SCRIPT), "--smoke", "--prpl", str(PRPL_BIN)],
            check=True,
            capture_output=True,
            text=True,
            timeout=120,
        )
        receipt = json.loads(proc.stdout)
        self.assertEqual(receipt["benchmark"], "systems_primitives_ffi")
        self.assertEqual(len(receipt["compiler_sha256"]), 64)

        interfaces = receipt["interfaces"]
        self.assertEqual(set(interfaces.keys()), {"c", "cpp", "python_numpy", "wasm"})
        for iface_name, entry in interfaces.items():
            self.assertIn(entry["status"], {"measured", "unavailable"}, iface_name)
            self.assertEqual(entry["units"], "M elems/s")
            self.assertIn("provenance", entry)
            self.assertIn("parity_ok", entry)
            lat = entry["latency_ms"]
            for key in ("median_ms", "p95_ms", "min_ms", "max_ms", "samples_ms", "samples"):
                self.assertIn(key, lat, f"{iface_name}.latency_ms missing {key}")
            if entry["status"] == "measured":
                self.assertTrue(entry["parity_ok"], iface_name)
                self.assertGreaterEqual(lat["samples"], 2, iface_name)
                self.assertEqual(len(lat["samples_ms"]), lat["samples"], iface_name)
                self.assertIsNotNone(entry["throughput"], iface_name)
                self.assertGreater(entry["throughput"], 0.0, iface_name)
        for native_name in ("c", "cpp", "python_numpy"):
            self.assertEqual(interfaces[native_name]["status"], "measured", native_name)

    def test_systems_primitives_wasm_marks_unavailable_when_runtime_absent(self) -> None:
        mod = _load_module("sysprim_run", SYSPRIM_SCRIPT)
        with tempfile.TemporaryDirectory(prefix="prpl_wasm_unavail_") as tmp:
            entry = mod.measure_wasm_interface(
                pathlib.Path(tmp),
                PRPL_BIN,
                count=1000,
                rounds=3,
                warmup=1,
                compiler_sha256="0" * 64,
                node_bin="",
            )
        self.assertEqual(entry["status"], "unavailable")
        self.assertFalse(entry["parity_ok"])
        self.assertIsNone(entry["throughput"])
        self.assertEqual(entry["units"], "M elems/s")
        self.assertEqual(entry["latency_ms"]["samples"], 0)
        self.assertEqual(entry["latency_ms"]["samples_ms"], [])
        self.assertIsNone(entry["latency_ms"]["median_ms"])
        self.assertIn("reason", entry["provenance"])


if __name__ == "__main__":
    unittest.main()

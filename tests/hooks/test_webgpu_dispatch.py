"""Validate PRPL WGSL emission with naga-cli and headless Chromium WebGPU (`Task 9.1b`)."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(sys.argv.pop(1)).resolve() if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else (ROOT / "target/debug/prpl")
SAXPY = ROOT / "examples/13_gpu_kernel.prpl"
MULTIPLE = ROOT / "examples/27_gpu_multi_kernel.prpl"
HARNESS = ROOT / "scripts/verify_webgpu.mjs"


class WebGpuDispatch(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)

    def emit_wgsl(self, source: Path, out: Path) -> str:
        res = subprocess.run(
            [CLI, "build", "--level", "3", "--backend", "gpu", "--gpu-format", "wgsl", source, "-o", out],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        return out.read_text()

    def test_wgsl_emission_and_naga_negative_control(self):
        saxpy_wgsl = self.work / "saxpy.wgsl"
        code = self.emit_wgsl(SAXPY, saxpy_wgsl)
        self.assertIn("@compute @workgroup_size(64)", code)
        self.assertIn("fn saxpy(", code)

        multi_out = self.work / "multi.wgsl"
        res = subprocess.run(
            [CLI, "build", "--level", "3", "--backend", "gpu", "--gpu-format", "wgsl", MULTIPLE, "-o", multi_out],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(res.returncode, 0, res.stdout + res.stderr)
        self.assertTrue((self.work / "multi_saxpy.wgsl").is_file())
        self.assertTrue((self.work / "multi_vec_mul.wgsl").is_file())

        naga = shutil.which("naga")
        if naga:
            subprocess.run([naga, str(saxpy_wgsl)], check=True, timeout=30)
            subprocess.run([naga, str(self.work / "multi_vec_mul.wgsl")], check=True, timeout=30)
            corrupt = self.work / "corrupt.wgsl"
            corrupt.write_text(code.replace("@compute", "@broken_stage"))
            bad = subprocess.run([naga, str(corrupt)], capture_output=True, text=True, timeout=30)
            self.assertNotEqual(bad.returncode, 0, "naga must reject corrupted WGSL")

    def test_headless_chromium_webgpu_vm_parity(self):
        saxpy_wgsl = self.work / "saxpy.wgsl"
        self.emit_wgsl(SAXPY, saxpy_wgsl)
        node = shutil.which("node")
        if not node:
            self.skipTest("node not installed; WGSL emission validated")
        spec = json.dumps({"uniform_a": 2.0, "x": [1.0, 2.0, 3.0, 4.0], "y": [10.0, 20.0, 30.0, 40.0]})
        proc = subprocess.run(
            [node, str(HARNESS), "--wgsl", str(saxpy_wgsl), "--entry", "saxpy", "--spec", spec],
            capture_output=True,
            text=True,
            timeout=60,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        payload = json.loads(proc.stdout.strip().splitlines()[-1])
        if payload.get("status") == "skipped":
            self.skipTest(payload.get("reason", "playwright unavailable"))
        self.assertEqual(payload.get("status"), "ok", payload)
        self.assertEqual(payload.get("output"), [12.0, 24.0, 36.0, 48.0])


if __name__ == "__main__":
    unittest.main()

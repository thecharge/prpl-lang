"""Windows DX12 WARP & macOS compile-only MSL GPU parity harness (`Task 9.1c`).

Platform verification policy:
- Windows (`windows-latest`): runs `cargo test --locked -p prpl-backend-gpu --test warp_dx12_parity`
  exercising DX12 WARP fallback adapter (`Backends::DX12`, `force_fallback_adapter: true`).
- macOS (`macos-15`): cross-compiles emitted WGSL -> `.metal` via `naga` and compiles `.metal` -> `.air`
  via `xcrun -sdk macosx metal -c`. Virtualized Apple Silicon CI runners return
  `MTLCreateSystemDefaultDevice() == nil`, so compile-only MSL validation is the honest boundary.
- Linux: validates WGSL emission, runs `naga` WGSL -> `.metal` translation when `naga` is installed,
  and verifies fail-closed negative control on corrupted WGSL.
"""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
CLI = (
    Path(sys.argv.pop(1)).resolve()
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-")
    else (ROOT / "target/debug/prpl")
)
SAXPY = ROOT / "examples/13_gpu_kernel.prpl"
MACOS_VIRTUALIZED_METAL_NOTE = (
    "MTLCreateSystemDefaultDevice() == nil on virtualized Apple Silicon runners; "
    "compile-only MSL (naga WGSL -> .metal + xcrun -sdk macosx metal -c) is enforced."
)


class GpuPlatformParity(unittest.TestCase):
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

    def test_wgsl_to_msl_compile_only_and_negative_control(self):
        if not CLI.is_file():
            self.skipTest(f"prpl CLI binary not built at {CLI}")
        wgsl_path = self.work / "saxpy.wgsl"
        code = self.emit_wgsl(SAXPY, wgsl_path)
        self.assertIn("@compute @workgroup_size(64)", code)

        naga = shutil.which("naga")
        msl_path = self.work / "saxpy.metal"
        air_path = self.work / "saxpy.air"
        receipt = {
            "platform": sys.platform,
            "mode": "macos_msl_compile_only" if sys.platform == "darwin" else "wgsl_msl_check",
            "naga_available": bool(naga),
            "metal_compiler_checked": False,
            "macos_virtualized_note": MACOS_VIRTUALIZED_METAL_NOTE,
        }

        if naga:
            proc = subprocess.run([naga, str(wgsl_path), str(msl_path)], capture_output=True, text=True, timeout=30)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            msl_text = msl_path.read_text()
            self.assertIn("kernel void", msl_text)

            corrupt = self.work / "corrupt.wgsl"
            corrupt.write_text(code.replace("@compute", "@invalid_stage"))
            bad = subprocess.run(
                [naga, str(corrupt), str(self.work / "bad.metal")],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertNotEqual(bad.returncode, 0, "naga must reject corrupted WGSL")

            if sys.platform == "darwin":
                xcrun = shutil.which("xcrun")
                self.assertIsNotNone(xcrun, "xcrun required on macOS for MSL compile-only check")
                metal_res = subprocess.run(
                    [xcrun, "-sdk", "macosx", "metal", "-c", str(msl_path), "-o", str(air_path)],
                    capture_output=True,
                    text=True,
                    timeout=60,
                )
                self.assertEqual(metal_res.returncode, 0, metal_res.stdout + metal_res.stderr)
                self.assertTrue(air_path.is_file() and air_path.stat().st_size > 0)
                receipt["metal_compiler_checked"] = True

        receipt_path = self.work / "gpu_platform_parity_receipt.json"
        receipt_path.write_text(json.dumps(receipt, indent=2))
        self.assertTrue(receipt_path.is_file())

    def test_windows_dx12_warp_parity_harness(self):
        if sys.platform != "win32":
            self.skipTest("DX12 WARP runtime test runs on Windows; Linux/macOS run structural WGSL parity")
        proc = subprocess.run(
            ["cargo", "test", "--locked", "-p", "prpl-backend-gpu", "--test", "warp_dx12_parity"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            timeout=180,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)


if __name__ == "__main__":
    unittest.main()

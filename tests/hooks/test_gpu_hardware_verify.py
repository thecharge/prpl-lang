"""Unit tests for `scripts/verify_gpu_hardware.py` fail-closed GPU/VM parity verification."""

import hashlib
import importlib.util
import json
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT_PATH = ROOT / "scripts/verify_gpu_hardware.py"
DEFAULT_PRPL = ROOT / "target/debug/prpl"
WORKLOAD = ROOT / "examples/13_gpu_kernel.prpl"


def load_module():
    spec = importlib.util.spec_from_file_location("verify_gpu_hardware", SCRIPT_PATH)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def make_stub_prpl(work_dir: Path, vm_stdout: str) -> Path:
    stub = work_dir / "prpl_stub.py"
    stub.write_text(
        "#!/usr/bin/env python3\n"
        "import pathlib, sys\n"
        "args = sys.argv[1:]\n"
        "if args and args[0] == 'run':\n"
        f"    sys.stdout.write({vm_stdout!r})\n"
        "    raise SystemExit(0)\n"
        "if args and args[0] == 'build':\n"
        "    out_idx = args.index('-o') + 1\n"
        "    pathlib.Path(args[out_idx]).write_text('.version 7.0\\n.entry saxpy\\n', encoding='utf-8')\n"
        "    raise SystemExit(0)\n"
        "raise SystemExit(2)\n",
        encoding="utf-8",
    )
    stub.chmod(stub.stat().st_mode | stat.S_IXUSR)
    return stub


class GpuHardwareVerifyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.mod = load_module()

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)

    def prpl_binary(self) -> Path:
        if DEFAULT_PRPL.is_file():
            return DEFAULT_PRPL
        return make_stub_prpl(self.work, "gpu_saxpy=[12.0, 24.0, 36.0, 48.0]\n")

    def test_dry_run_reports_pending_and_parity_verified_false(self):
        proc = subprocess.run(
            [sys.executable, "-B", str(SCRIPT_PATH), "--dry-run"],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        receipt = json.loads(proc.stdout)
        self.assertTrue(receipt["dry_run"])
        self.assertEqual(receipt["status"], "dry_run_validated")
        self.assertIn("pending", receipt["vm_parity"])
        self.assertIs(receipt["parity_verified"], False)
        self.assertIsNone(receipt["output_digest"])

    def test_unavailable_provider_fails_closed(self):
        out_path = self.work / "unavailable_receipt.json"
        code, receipt = self.mod.verify_gpu_hardware(
            requested_provider="cuda",
            dry_run=False,
            prpl_bin=self.prpl_binary(),
            workload=WORKLOAD,
            provider_resolver=lambda _req: ("cuda", False, "simulated missing libcuda.so.1"),
        )
        self.assertNotEqual(code, 0)
        self.assertEqual(receipt["status"], "unavailable")
        self.assertEqual(receipt["vm_parity"], "unverified")
        self.assertIs(receipt["parity_verified"], False)
        self.assertIsNone(receipt["output_digest"])

        proc = subprocess.run(
            [
                sys.executable,
                "-B",
                str(SCRIPT_PATH),
                "--provider",
                "modal",
                "--prpl",
                str(self.prpl_binary()),
                "--out",
                str(out_path),
            ],
            capture_output=True,
            text=True,
            timeout=30,
            env={"PATH": "", "HOME": str(self.work)},
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertTrue(out_path.is_file())
        written = json.loads(out_path.read_text(encoding="utf-8"))
        self.assertIs(written["parity_verified"], False)
        self.assertEqual(written["status"], "unavailable")

    def test_mismatched_gpu_vs_vm_output_fails_closed(self):
        prpl_bin = self.prpl_binary()
        code, receipt = self.mod.verify_gpu_hardware(
            requested_provider="cuda",
            dry_run=False,
            prpl_bin=prpl_bin,
            workload=WORKLOAD,
            provider_resolver=lambda _req: ("cuda", True, "mock-cuda-gpu"),
            gpu_executor=lambda _p, _b, _w, artifact, _d: (
                self.assertTrue(artifact.is_file() and artifact.stat().st_size > 0)
                or b"gpu_saxpy=[99.0, 99.0, 99.0, 99.0]\n"
            ),
        )
        self.assertNotEqual(code, 0)
        self.assertEqual(receipt["status"], "parity_mismatch")
        self.assertEqual(receipt["vm_parity"], "unverified")
        self.assertIs(receipt["parity_verified"], False)
        self.assertIsNone(receipt["output_digest"])
        self.assertIsNotNone(receipt["vm_output_sha256"])
        self.assertIsNotNone(receipt["gpu_output_sha256"])
        self.assertNotEqual(receipt["vm_output_sha256"], receipt["gpu_output_sha256"])
        self.assertIsNotNone(receipt["gpu_artifact_sha256"])

    def test_matching_gpu_and_vm_output_sets_parity_verified_with_digest(self):
        prpl_bin = self.prpl_binary()
        expected = b"gpu_saxpy=[12.0, 24.0, 36.0, 48.0]\n"
        expected_digest = hashlib.sha256(expected).hexdigest()
        compiled_artifacts = []

        def matching_executor(provider, _bin, _workload, artifact, _work_dir):
            self.assertEqual(provider, "cuda")
            self.assertTrue(artifact.is_file())
            self.assertGreater(artifact.stat().st_size, 0)
            compiled_artifacts.append(artifact.name)
            return expected

        code, receipt = self.mod.verify_gpu_hardware(
            requested_provider="cuda",
            dry_run=False,
            prpl_bin=prpl_bin,
            workload=WORKLOAD,
            provider_resolver=lambda _req: ("cuda", True, "mock-cuda-gpu"),
            gpu_executor=matching_executor,
        )
        self.assertEqual(code, 0, receipt)
        self.assertEqual(compiled_artifacts, ["13_gpu_kernel.ptx"])
        self.assertEqual(receipt["status"], "passed")
        self.assertEqual(receipt["vm_parity"], "verified")
        self.assertIs(receipt["parity_verified"], True)
        self.assertEqual(receipt["output_digest"], expected_digest)
        self.assertEqual(receipt["vm_output_sha256"], expected_digest)
        self.assertEqual(receipt["gpu_output_sha256"], expected_digest)
        self.assertEqual(len(receipt["gpu_artifact_sha256"]), 64)


if __name__ == "__main__":
    unittest.main()

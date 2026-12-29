"""Verify AMD code objects with an independent Clang + LLD toolchain. No GPU is assumed."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

CLI = Path(sys.argv.pop(1) if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else "target/debug/prpl").resolve()
SOURCE = Path("examples/27_gpu_multi_kernel.prpl")
FLAGS = ["clang++", "-x", "hip", "--offload-device-only", "--no-gpu-bundle-output",
         "-nogpuinc", "-nogpulib", "-O2", "-Werror"]


def run(*args, status=0):
    p = subprocess.run(args, text=True, capture_output=True, timeout=60)
    if p.returncode != status:
        raise AssertionError((p.returncode, p.stdout, p.stderr))
    return p.stdout if status == 0 else p.stderr


def emit(source, output, *opts, status=0):
    return run(CLI, "build", "--level", "3", "--backend", "gpu", *opts, source, "-o", output, status=status)


class Hip(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)

    def verify(self, name, arch, offsets, sizes):
        src = self.work / f"{name}.hip"
        binary = src.with_suffix(".hsaco")
        run(*FLAGS, f"--offload-arch={arch}", src, "-o", binary)
        info = run("llvm-readobj", "--file-headers", "--notes", binary)
        self.assertIn("Format: elf64-amdgpu", info)
        self.assertIn("OS/ABI: AMDGPU_HSA", info)
        self.assertIn("Type: SharedObject", info)
        self.assertIn(f"EF_AMDGPU_MACH_AMDGCN_{arch.upper()}", info)
        self.assertRegex(info, rf"amdhsa.target:\s+amdgcn-amd-amdhsa--{arch}\b")
        self.assertRegex(info, rf"\.symbol:\s+prpl_{name}\.kd\b")
        self.assertRegex(info, r"\.max_flat_workgroup_size:\s+64\b")
        self.assertRegex(info, r"\.kernarg_segment_align:\s+8\b")
        length = offsets[-1] + sizes[-1]
        self.assertRegex(info, rf"\.kernarg_segment_size:\s+{length}\b")
        self.assertEqual(list(map(int, re.findall(r"\.offset:\s+(\d+)", info))), offsets)
        self.assertEqual(list(map(int, re.findall(r"\.size:\s+(\d+)", info))), sizes)
        return run("llvm-objdump", "-d", binary)

    def test_device_code(self):
        source = self.work / "affine.prpl"
        source.write_text("@gpu\nfn step(x: int): int { return x * 3 + 5 }\n")
        report = emit(source, self.work / "step.hip", "--gpu-format", "hip")
        self.assertIn("entry=prpl_step", report)
        report = emit(SOURCE, self.work / "pair.hip")
        for name in ("saxpy", "vec_mul"):
            self.assertIn(f"entry=prpl_{name}", report)
            (self.work / f"pair_{name}.hip").rename(self.work / f"{name}.hip")
        for arch in ("gfx90a", "gfx942", "gfx1100"):
            with self.subTest(target=arch):
                saxpy = self.verify("saxpy", arch, [0, 4, 8, 16], [4, 4, 8, 8])
                self.assertIn("v_mul_f32", saxpy)
                self.assertIn("v_add_f32", saxpy)
                binary = self.verify("vec_mul", arch, [0, 8, 16], [4, 8, 8])
                self.assertIn("v_mul_f32", binary)
                affine = self.verify("step", arch, [0, 8, 16], [8, 8, 4])
                self.assertIn("s_trap", affine)

    def test_reject_and_repair(self):
        output = self.work / "original.hip"
        source = self.work / "job.prpl"
        source.write_text(asset_text("hooks/test_hip_artifacts/bad_print.prpl"))
        self.assertIn("E022", emit(source, output, status=3))
        self.assertFalse(output.exists())
        source.write_text("@gpu\nfn step(i: int): int { return i * 2 + 3 }\n")
        emit(source, output)
        saved = output.read_bytes()
        self.assertIn("--arch", emit(source, output, "--arch", "sm_80", status=3))
        self.assertEqual(output.read_bytes(), saved)
        result = self.work / "wrong.hsaco"
        self.assertIn("gfx9999", run(*FLAGS, "--offload-arch=gfx9999", output, "-o", result, status=1))
        self.assertFalse(result.exists())
        run(*FLAGS, "--offload-arch=gfx90a", output, "-o", result)
        self.assertGreater(result.stat().st_size, 0)


if __name__ == "__main__":
    unittest.main()

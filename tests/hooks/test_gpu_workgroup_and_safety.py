"""GPU workgroup boundary parity (N=0,1,63,64,65,127,129) and safety negative tests (Tasks 10.4-10.5)."""
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
BACKENDS = (("--vm",), (), ("--backend", "llvm"))
BOUNDARY_NS = (0, 1, 63, 64, 65, 127, 129)


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


class GpuWorkgroupAndSafetyTests(unittest.TestCase):
    def test_workgroup_boundary_parity_and_shader_emission(self):
        tmpl = asset_text("hooks/test_gpu_workgroup_and_safety/boundary_dispatch.prpl")
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            # 1. Verify WGSL, SPIR-V, PTX, HIP shader emission on the SAXPY kernel.
            shader_src = work_p / "saxpy.prpl"
            shader_src.write_text(tmpl.replace("__N__", "65"), encoding="utf-8")
            for fmt, ext in (("wgsl", ".wgsl"), ("spirv", ".spv"), ("ptx", ".ptx"), ("hip", ".hip")):
                out = work_p / f"kernel{ext}"
                res = subprocess.run(
                    [str(CLI), "build", "--level", "3", "--backend", "gpu", "--gpu-format", fmt, str(shader_src), "-o", str(out)],
                    capture_output=True,
                    text=True,
                    timeout=30,
                )
                self.assertEqual(res.returncode, 0, f"{fmt}: {res.stderr}")
                raw = out.read_bytes()
                self.assertGreater(len(raw), 0)
                if fmt == "spirv":
                    magic, _ver, _gen, bound, _schema = struct.unpack("<5I", raw[:20])
                    self.assertEqual(magic, 0x07230203)
                    self.assertGreater(bound, 0)
                    spirv_val = shutil.which("spirv-val")
                    if spirv_val:
                        subprocess.run([spirv_val, str(out)], check=True, timeout=30)

            # 2. Verify host execution parity at N = 0, 1, 63, 64, 65, 127, 129 across VM, C11, LLVM.
            for n in BOUNDARY_NS:
                prog = work_p / f"bound_{n}.prpl"
                prog.write_text(tmpl.replace("__N__", str(n)), encoding="utf-8")
                expected_sum = sum(2.0 * (i + 1) + (i * 2.0) for i in range(n))
                expected = f"cpu {n} {expected_sum:.1f}\n"
                for flags in BACKENDS:
                    with self.subTest(n=n, backend=flags):
                        res = subprocess.run(
                            [str(CLI), "run", "--level", "3", *flags, str(prog)],
                            capture_output=True,
                            text=True,
                            timeout=60,
                        )
                        self.assertEqual(res.returncode, 0, res.stderr)
                        self.assertEqual(res.stdout, expected)

    def test_gpu_safety_negative_controls(self):
        neg_assets = (
            "hooks/test_gpu_workgroup_and_safety/bad_race_side_effect.prpl",
            "hooks/test_gpu_workgroup_and_safety/bad_non_affine.prpl",
            "hooks/test_gpu_workgroup_and_safety/bad_aliasing.prpl",
        )
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            for idx, rel in enumerate(neg_assets):
                src = work_p / f"neg_{idx}.prpl"
                src.write_text(asset_text(rel), encoding="utf-8")
                out = work_p / f"neg_{idx}.wgsl"
                res = subprocess.run(
                    [str(CLI), "build", "--level", "3", "--backend", "gpu", "--gpu-format", "wgsl", str(src), "-o", str(out)],
                    capture_output=True,
                    text=True,
                    timeout=30,
                )
                self.assertEqual(res.returncode, 3, f"{rel}: {res.stdout}{res.stderr}")
                self.assertIn("E022", res.stderr)

            # Shorter-input OOB dispatch must fault cleanly at runtime across VM, C11, LLVM.
            oob = work_p / "oob.prpl"
            oob.write_text(
                asset_text("hooks/test_gpu_workgroup_and_safety/bad_oob_dispatch.prpl"),
                encoding="utf-8",
            )
            for flags in BACKENDS:
                with self.subTest(oob_backend=flags):
                    res = subprocess.run(
                        [str(CLI), "run", "--level", "3", *flags, str(oob)],
                        capture_output=True,
                        text=True,
                        timeout=60,
                    )
                    self.assertEqual(res.returncode, 2, res.stdout + res.stderr)


if __name__ == "__main__":
    unittest.main()

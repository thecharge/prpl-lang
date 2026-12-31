"""Verify PRPL shader claims against emitted files and independent assembly tools."""

import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
FORCE_DOCKER = "--docker" in sys.argv or os.environ.get("PRPL_GPU_DOCKER") == "1"
if "--docker" in sys.argv:
    sys.argv.remove("--docker")
CLI = Path(sys.argv.pop(1)).resolve() if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else (ROOT / "target/debug/prpl")
SAXPY = ROOT / "examples/13_gpu_kernel.prpl"
MULTIPLE = ROOT / "examples/27_gpu_multi_kernel.prpl"
PTX_ARCHES = [("sm_52", "7.0"), ("sm_80", "8.0"), ("sm_89", "8.1"), ("sm_90", "8.3")]


def ptxas():
    on_path = shutil.which("ptxas")
    if on_path:
        return Path(on_path)
    for location in sys.path:
        compiler = Path(location) / "nvidia/cuda_nvcc/bin/ptxas"
        if compiler.is_file():
            return compiler
    raise FileNotFoundError("Run with nvidia-cuda-nvcc-cu12 12.6.85 or ptxas in PATH")


def spirv_val_cmd(work_dir: Path, filename: str):
    host_tool = None if FORCE_DOCKER else shutil.which("spirv-val")
    if host_tool:
        return [host_tool, "--target-env", "vulkan1.1", str(work_dir / filename)]
    image = subprocess.check_output([ROOT / "docker/toolchain-image"], text=True).strip()
    return [
        "docker",
        "run",
        "--rm",
        "--network",
        "none",
        "-v",
        f"{work_dir}:/shaders:ro",
        image,
        "spirv-val",
        "--target-env",
        "vulkan1.1",
        f"/shaders/{filename}",
    ]


class Shaders(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.affine = self.work / "affine.prpl"
        self.affine.write_text("@gpu\nfn step(x: int): int { return x * 3 + 5 }\n")

    def build(self, source, output, *options, status=0):
        result = subprocess.run(
            [CLI, "build", "--level", "3", "--backend", "gpu", *options, source, "-o", output],
            capture_output=True,
            text=True,
            timeout=30,
        )
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout if status == 0 else result.stderr

    def test_artifacts(self):
        compiler = ptxas()
        subprocess.run([compiler, "--version"], check=True)
        code = b""
        for arch, rev in PTX_ARCHES:
            for src, names in [(MULTIPLE, ["saxpy", "vec_mul"]), (self.affine, ["step"])]:
                report = self.build(src, self.work / "shaders.ptx", "--arch", arch)
                for name in names:
                    file = self.work / (f"shaders_{name}.ptx" if len(names) > 1 else "shaders.ptx")
                    code = file.read_bytes()
                    self.assertTrue(
                        code.startswith(f".version {rev}\n.target {arch}\n.address_size 64\n".encode())
                    )
                    self.assertIn(f".visible .entry {name}(".encode(), code)
                    self.assertIn(
                        f"PTX {rev} kernel {file} (target={arch}, entry={name}, "
                        f"{len(code)} bytes, reqntid=64)",
                        report,
                    )
                    cubin = file.with_suffix(".cubin")
                    subprocess.run([compiler, f"-arch={arch}", file, "-o", cubin], check=True, timeout=30)
                    binary = cubin.read_bytes()
                    self.assertEqual(binary[:4], b"\x7fELF")
                    self.assertEqual(binary[48], int(arch[3:]))
        self.assertIn(b"setp.lt.s64 %ovf, %res, %product", code)

    def test_recover(self):
        out = self.work / "kernel.ptx"
        self.build(SAXPY, out)
        previous = out.read_bytes()
        for opts in [("--arch", "sm_70"), ("--arch", "sm_80", "--gpu-format", "wgsl")]:
            error = self.build(SAXPY, out, *opts, status=3)
            self.assertRegex(error, "architecture|--arch")
            self.assertEqual(out.read_bytes(), previous)
        self.build(SAXPY, out, "--arch", "sm_52")
        self.assertEqual(out.read_bytes(), previous)

    def test_dispatch(self):
        source = self.work / "dispatch.prpl"
        fixture = (ROOT / "tests/language/gpu_dispatch.prpl").read_text()
        poison = asset_text("hooks/test_gpu_artifacts/poison.prpl")
        for flags in (["--vm"], [], ["--optimize"], ["--backend", "llvm"]):
            for name in ("cuda", "hip", "webgpu", "vulkan", "other", "auto", "cpu"):
                with self.subTest(engine=flags, provider=name):
                    program = fixture.replace("`auto`", f"`{name}`")
                    if name not in {"auto", "cpu"}:
                        program = program.replace("2.0, x, y", "poison(), x, y")
                        program += poison
                    source.write_text(program)
                    result = subprocess.run(
                        [CLI, "run", "--level", "3", *flags, source],
                        text=True,
                        capture_output=True,
                        timeout=60,
                    )
                    if name in {"auto", "cpu"}:
                        reason = "no device runtime linked" if name == "auto" else ""
                        self.assertEqual(result.returncode, 0, result.stderr)
                        self.assertEqual(result.stdout, f"{name} cpu 3 {reason}\n[12.0, 24.0, 36.0]\n")
                    else:
                        self.assertEqual(result.returncode, 2, result.stderr)
                        self.assertIn("F002", result.stderr)
                        self.assertIn("(line 12)", result.stderr)
                        self.assertIn("unknown GPU provider" if name == "other" else "unavailable", result.stderr)
                        self.assertEqual(result.stdout, "")
            invalid_count = fixture.replace("3, 2.0, x, y", "-1, poison(), x, y")
            invalid_count += poison
            source.write_text(invalid_count)
            result = subprocess.run(
                [CLI, "run", "--level", "3", *flags, source],
                text=True,
                capture_output=True,
                timeout=60,
            )
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertIn("F002", result.stderr)
            self.assertIn("(line 12)", result.stderr)
            self.assertEqual(result.stdout, "")
        for bad, code in [
            (fixture.replace("3, 2.0, x", "3, x"), "E005"),
            (fixture.replace("@gpu", ""), "E022"),
            (fixture.replace("`auto`", "3"), "E005"),
        ]:
            source.write_text(bad)
            result = subprocess.run([CLI, "check", "--level", "3", source], capture_output=True, text=True)
            self.assertEqual(result.returncode, 3)
            self.assertIn(code, result.stderr)

    def test_source_lines(self):
        out = self.work / "kernel.wgsl"
        for code, line in [
            (asset_text("hooks/test_gpu_artifacts/bad_print.prpl"), 3),
            ("@gpu\nfn bad(i: int, j: int): int { return j * 2 + 1 }\n", 2),
            (asset_text("hooks/test_gpu_artifacts/bad_int_mul.prpl"), 3),
            (asset_text("hooks/test_gpu_artifacts/bad_three_arrays.prpl"), 3),
            ("@gpu\nfn bad(i: int): int { return i * i }\n", 2),
            (asset_text("hooks/test_gpu_artifacts/bad_const_scale.prpl"), 3),
        ]:
            self.affine.write_text(code)
            error = self.build(self.affine, out, status=3)
            self.assertIn("E022", error)
            self.assertIn(f"(line {line})", error)
            self.assertFalse(out.exists())
        self.build(SAXPY, out)
        self.assertTrue(out.is_file())

    def test_external_spirv(self):
        path = self.work / "step.spv"
        self.build(self.affine, path)
        good = path.read_bytes()
        self.assertEqual(struct.unpack_from("<II", good), (0x07230203, 0x00010300))
        self.work.chmod(0o755)
        cmd = spirv_val_cmd(self.work, "step.spv")
        # Independent validator must reject corruption, then accept the repaired module.
        path.write_bytes(good[:-4])
        bad = subprocess.run(cmd, capture_output=True, timeout=40)
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn(b"error:", bad.stderr)
        self.build(self.affine, path)
        self.assertEqual(path.read_bytes(), good)
        subprocess.run(cmd, check=True, timeout=40)


if __name__ == "__main__":
    unittest.main()

"""Execute CLI-generated dispatch on Mesa software Vulkan in the offline toolchain."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

FIXTURE = Path("tests/language/gpu_dispatch.prpl").read_text().replace("`auto`", "`vulkan`")
DRIVER = "/usr/share/vulkan/icd.d/lvp_icd.json"
COMPILE = """
set -eu
cd "$(mktemp -d)"
clang-16 -std=c11 -O1 -g -DPRPL_ENABLE_VULKAN -DPRPL_ENABLE_CUDA -I/vk \
    -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie /src/dispatch.c \
    /vk/prpl_vk.c -lm -pthread -ldl -lvulkan -o ./dispatch
exec ./dispatch
"""


class Vulkan(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.image = subprocess.check_output(["docker/toolchain-image"], text=True).strip()

    def dispatch(self, source, status=0, driver=DRIVER):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            folder.chmod(0o755)
            path = folder / "dispatch.prpl"
            path.write_text(source)
            subprocess.run([self.cli, "build", "--level", "3", "--emit-c", path,
                            "-o", folder / "dispatch.c"], check=True, capture_output=True)
            result = subprocess.run([
                "docker", "run", "--rm", "--network=none", "--pull=never",
                "-v", f"{folder}:/src:ro", "-v", f"{Path('runtime/vulkan').resolve()}:/vk:ro",
                "-e", f"VK_ICD_FILENAMES={driver}", self.image, "bash", "-c", COMPILE,
            ], capture_output=True, text=True, timeout=90)
            self.assertEqual(result.returncode, status, result.stderr[:1000])
            self.assertNotIn("Sanitizer", result.stderr)
            if status:
                self.assertIn("F002", result.stderr)
                self.assertEqual(result.stdout, "")
                return result.stderr
            return result.stdout

    def test_driver_and_recovery(self):
        message = self.dispatch(FIXTURE, 2, "/missing.json")
        self.assertIn("unavailable", message)
        receipt = "print(dispatch.device, dispatch.device_type, dispatch.upload_bytes, dispatch.download_bytes)\n"
        lines = self.dispatch(FIXTURE + receipt).splitlines()
        self.assertEqual(lines[:2], ["vulkan vulkan 3 ", "[12.0, 24.0, 36.0]"])
        self.assertRegex(lines[2], r"^llvmpipe .* 4 24 12$")

    def test_zero_and_auto(self):
        empty = FIXTURE.replace("scale, 3", "scale, 0")
        self.assertEqual(self.dispatch(empty), "vulkan vulkan 0 \n[10.0, 20.0, 30.0]\n")
        auto = FIXTURE.replace("`vulkan`", "`auto`")
        self.assertEqual(self.dispatch(auto, driver="/missing.json"),
                         "auto cpu 3 device dispatch requires an explicit provider\n[12.0, 24.0, 36.0]\n")

    def test_two_kernels_and_guard(self):
        src = Path("examples/27_gpu_multi_kernel.prpl").read_text()
        values = str([float(i) for i in range(1, 67)])
        src = src.replace("[1.0, 2.0, 3.0, 4.0]", values).replace("[10.0, 20.0, 30.0, 40.0]", values)
        src = src.replace("gpu.run(", "gpu.dispatch(`vulkan`, ").replace(", 4,", ", 65,")
        expected = [float(3*i*i) for i in range(1, 66)] + [66.0]
        self.assertEqual(self.dispatch(src), f"multi_gpu={expected}\n")
        alias = src.replace("vec_mul, 65, x, y", "vec_mul, 65, y, y")
        self.assertIn("separate float arrays", self.dispatch(alias, 2))


if __name__ == "__main__":
    Vulkan.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()

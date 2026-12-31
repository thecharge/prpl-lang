"""Execute CLI-generated dispatch on Mesa Lavapipe (host-native on Linux, Docker fallback)."""

import glob
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

FIXTURE = Path("tests/language/gpu_dispatch.prpl").read_text().replace("`auto`", "`vulkan`")
DOCKER_DRIVER = "/usr/share/vulkan/icd.d/lvp_icd.json"
BOUNDARY_SIZES = (0, 1, 63, 64, 65, 127, 129)
DOCKER_COMPILE = """
set -eu
cd "$(mktemp -d)"
clang-16 -std=c11 -O1 -g -DPRPL_ENABLE_VULKAN -DPRPL_ENABLE_CUDA -I/vk \
    -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie /src/dispatch.c \
    /vk/prpl_vk.c -lm -pthread -ldl -lvulkan -o ./dispatch
exec ./dispatch
"""


def detect_host_lavapipe():
    """Return (icd_path, cc_path) if host Lavapipe + C compiler + libvulkan are available."""
    if os.environ.get("PRPL_VULKAN_DOCKER") == "1" or "--docker" in sys.argv:
        return None, None
    icds = sorted(glob.glob("/usr/share/vulkan/icd.d/lvp_icd*.json"))
    if not icds:
        return None, None
    cc = shutil.which("clang") or shutil.which("clang-16") or shutil.which("gcc") or shutil.which("cc")
    if not cc:
        return None, None
    probe = subprocess.run(
        [cc, "-x", "c", "-", "-lvulkan", "-o", os.devnull],
        input="int main(void){return 0;}\n",
        text=True,
        capture_output=True,
    )
    if probe.returncode != 0:
        return None, None
    return icds[0], cc


class Vulkan(unittest.TestCase):
    use_docker = False
    host_icd = None
    host_cc = None
    image = None

    @classmethod
    def setUpClass(cls):
        icd, cc = detect_host_lavapipe()
        if icd and cc:
            cls.use_docker = False
            cls.host_icd = icd
            cls.host_cc = cc
        else:
            cls.use_docker = True
            cls.image = subprocess.check_output(["docker/toolchain-image"], text=True).strip()

    def dispatch(self, source, status=0, driver=None):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            folder.chmod(0o755)
            path = folder / "dispatch.prpl"
            path.write_text(source)
            subprocess.run(
                [self.cli, "build", "--level", "3", "--emit-c", path, "-o", folder / "dispatch.c"],
                check=True,
                capture_output=True,
            )
            if not self.use_docker:
                icd = driver if driver is not None else self.host_icd
                bin_path = folder / "dispatch"
                vk_dir = Path("runtime/vulkan").resolve()
                subprocess.run(
                    [
                        self.host_cc,
                        "-std=c11",
                        "-O1",
                        "-g",
                        "-DPRPL_ENABLE_VULKAN",
                        "-DPRPL_ENABLE_CUDA",
                        f"-I{vk_dir}",
                        str(folder / "dispatch.c"),
                        str(vk_dir / "prpl_vk.c"),
                        "-lm",
                        "-pthread",
                        "-ldl",
                        "-lvulkan",
                        "-o",
                        str(bin_path),
                    ],
                    check=True,
                    capture_output=True,
                    text=True,
                )
                env = os.environ.copy()
                env["VK_ICD_FILENAMES"] = icd
                result = subprocess.run([str(bin_path)], capture_output=True, text=True, env=env, timeout=90)
            else:
                icd = driver if driver is not None else DOCKER_DRIVER
                result = subprocess.run(
                    [
                        "docker",
                        "run",
                        "--rm",
                        "--network=none",
                        "--pull=never",
                        "-v",
                        f"{folder}:/src:ro",
                        "-v",
                        f"{Path('runtime/vulkan').resolve()}:/vk:ro",
                        "-e",
                        f"VK_ICD_FILENAMES={icd}",
                        self.image,
                        "bash",
                        "-c",
                        DOCKER_COMPILE,
                    ],
                    capture_output=True,
                    text=True,
                    timeout=90,
                )
            self.assertEqual(result.returncode, status, result.stderr[:1000])
            self.assertNotIn("Sanitizer", result.stderr)
            if status:
                self.assertIn("F002", result.stderr)
                self.assertEqual(result.stdout, "")
                return result.stderr
            return result.stdout

    def run_vm(self, source):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "vm_ref.prpl"
            path.write_text(source)
            res = subprocess.run(
                [self.cli, "run", "--level", "3", "--vm", path],
                check=True,
                capture_output=True,
                text=True,
                timeout=60,
            )
            return res.stdout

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
        self.assertEqual(
            self.dispatch(auto, driver="/missing.json"),
            "auto cpu 3 device dispatch requires an explicit provider\n[12.0, 24.0, 36.0]\n",
        )

    def test_boundary_sizes_vm_parity(self):
        base_src = Path("examples/27_gpu_multi_kernel.prpl").read_text()
        for n in BOUNDARY_SIZES:
            with self.subTest(n=n):
                length = max(n, 1)
                vals = str([float(i) for i in range(1, length + 1)])
                vm_src = (
                    base_src.replace("[1.0, 2.0, 3.0, 4.0]", vals)
                    .replace("[10.0, 20.0, 30.0, 40.0]", vals)
                    .replace(", 4,", f", {n},")
                )
                vk_src = vm_src.replace("gpu.run(", "gpu.dispatch(`vulkan`, ")
                self.assertEqual(self.dispatch(vk_src), self.run_vm(vm_src))

    def test_two_kernels_and_guard(self):
        src = Path("examples/27_gpu_multi_kernel.prpl").read_text()
        values = str([float(i) for i in range(1, 67)])
        src = src.replace("[1.0, 2.0, 3.0, 4.0]", values).replace("[10.0, 20.0, 30.0, 40.0]", values)
        src = src.replace("gpu.run(", "gpu.dispatch(`vulkan`, ").replace(", 4,", ", 65,")
        expected = [float(3 * i * i) for i in range(1, 66)] + [66.0]
        self.assertEqual(self.dispatch(src), f"multi_gpu={expected}\n")
        alias = src.replace("vec_mul, 65, x, y", "vec_mul, 65, y, y")
        self.assertIn("separate float arrays", self.dispatch(alias, 2))


if __name__ == "__main__":
    if "--docker" in sys.argv:
        sys.argv.remove("--docker")
        os.environ["PRPL_VULKAN_DOCKER"] = "1"
    Vulkan.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()

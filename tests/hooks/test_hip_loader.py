"""Exercise the real PRPL ROCm HIP loader against a process-local driver double. Never call a GPU."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(sys.argv.pop(1)).resolve()
FIXTURE = Path("tests/language/gpu_dispatch.prpl").read_text().replace("`auto`", "`hip`")
DRIVER = Path("tests/hooks/hip_driver.c").resolve()
REPORT = (
    "print(dispatch.driver, dispatch.wavefront_size, dispatch.upload_bytes, "
    "dispatch.download_bytes, dispatch.event_ms)\n"
)


class HipLoader(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.folder = Path(temp.name)
        cls.library = cls.folder / "libamdhip64.so"
        subprocess.run(["cc", "-O2", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared", DRIVER,
                        "-o", cls.library], check=True)
        cls.executable = cls.compile_program("hip", FIXTURE + REPORT)

    @classmethod
    def compile_program(cls, name, source):
        path = cls.folder / (name + ".prpl")
        path.write_text(source)
        c = path.with_suffix(".c")
        subprocess.run([CLI, "build", "--level", "3", "--emit-c", path, "-o", c], check=True)
        return cls.compile_native(c)

    @classmethod
    def compile_native(cls, c):
        result = c.with_suffix("")
        subprocess.run(["cc", "-O1", "-g", "-std=c11", "-DPRPL_ENABLE_HIP",
                        "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-no-pie",
                        c, "-lm", "-pthread", "-ldl", "-o", result], check=True)
        return result

    def execute(self, exe, failure="", code=0, library=None, extra_env=None):
        env = dict(os.environ, LD_LIBRARY_PATH=str(library or self.folder),
                   PRPL_TEST_HIP_FAILURE=failure)
        if extra_env:
            env.update(extra_env)
        result = subprocess.run([exe], capture_output=True, text=True, timeout=10, env=env)
        self.assertEqual(result.returncode, code, result.stderr)
        self.assertNotIn("Sanitizer", result.stderr)
        if code:
            self.assertIn("F002", result.stderr)
            self.assertEqual(result.stdout, "")
        return result

    def test_driver_rejection_and_wavefront_query(self):
        with tempfile.TemporaryDirectory() as work:
            library = Path(work) / "libamdhip64.so"
            library.write_bytes(b"not a library")
            self.assertIn("unavailable", self.execute(self.executable, code=2, library=work).stderr)
            subprocess.run(["cc", "-x", "c", "-shared", "-fPIC", "-", "-o", library],
                           input=b"int hipInit(unsigned f) {return 0;}", check=True)
            self.assertIn("unavailable", self.execute(self.executable, code=2, library=work).stderr)
        for failure in ("initialize", "version", "empty", "wavefront"):
            with self.subTest(failure=failure):
                failure_log = self.execute(self.executable, failure, 2).stderr
                self.assertIn("unavailable", failure_log)
                self.assertEqual(failure_log.count("hip driver resources released"), 1)
        # Default wave64 (CDNA2/CDNA3 gfx90a/gfx942)
        self.assertIn("60241133 64 24 12 0.25", self.execute(self.executable).stdout)
        # Wave32 (RDNA3 gfx1100)
        wave32 = self.execute(self.executable, extra_env={"PRPL_TEST_HIP_WAVEFRONT": "32"})
        self.assertIn("60241133 32 24 12 0.25", wave32.stdout)

    def test_cleanup(self):
        for failure in ("stream", "module", "entry", "host_alloc", "allocation", "upload", "event",
                        "record", "launch", "download", "sync", "elapsed"):
            with self.subTest(failure=failure):
                failure_log = self.execute(self.executable, failure, 2).stderr
                self.assertIn("No device output was committed. (line 12)", failure_log)
                self.assertEqual(failure_log.count("hip driver resources released"), 2)
                result = self.execute(self.executable)
                self.assertEqual(
                    result.stdout,
                    "hip hip 3 \n[12.0, 24.0, 36.0]\n60241133 64 24 12 0.25\n",
                )
                self.assertEqual(result.stderr.count("hip driver resources released"), 2)

    def test_persistent_reuse_and_device_ordinal(self):
        src = (
            FIXTURE
            + "let d2 = gpu.dispatch(`hip`, scale, 3, 2.0, x, y)\n"
            + "print(dispatch.device, dispatch.reused, d2.device, d2.reused)\n"
            + "print(y)\n"
        )
        exe = self.compile_program("reuse", src)
        res = self.execute(
            exe, extra_env={"PRPL_TEST_HIP_DEVICE_COUNT": "2", "PRPL_HIP_DEVICE": "1"}
        )
        self.assertIn("1 false 1 true\n", res.stdout)
        self.assertIn("[14.0, 28.0, 42.0]\n", res.stdout)
        self.assertEqual(res.stderr.count("hip driver resources released"), 2)
        bad = self.execute(
            exe, code=2, extra_env={"PRPL_TEST_HIP_DEVICE_COUNT": "2", "PRPL_HIP_DEVICE": "2"}
        )
        self.assertIn("unavailable", bad.stderr)

    def test_auto_and_tail(self):
        auto = self.compile_program("auto", FIXTURE.replace("`hip`", "`auto`"))
        result = self.execute(auto, "initialize")
        self.assertIn("auto cpu 3 device dispatch requires an explicit provider", result.stdout)
        self.assertEqual(result.stderr, "")
        values = ", ".join(f"{i}.0" for i in range(1, 67))
        src = FIXTURE.replace("[1.0, 2.0, 3.0]", f"[{values}]").replace("[10.0, 20.0, 30.0]", f"[{values}]")
        src = src.replace("scale, 3, 2.0, x, y", "scale, 65, x, y").replace("i: int, a: float,", "i: int,")
        src = src.replace("a * x[i] + y[i]", "y[i] * x[i]")
        output = self.execute(self.compile_program("tail", src)).stdout
        expected = [float(i * i) for i in range(1, 66)] + [66.0]
        self.assertEqual(output, f"hip hip 65 \n{expected}\n")


if __name__ == "__main__":
    unittest.main()

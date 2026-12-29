"""Exercise the real PRPL loader against a process-local driver double. Never call a physical device."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CLI = Path(sys.argv.pop(1)).resolve()
FIXTURE = Path("tests/language/gpu_dispatch.prpl").read_text().replace("`auto`", "`cuda`")
DRIVER = Path("tests/hooks/cuda_driver.c").resolve()
REPORT = "print(dispatch.driver, dispatch.upload_bytes, dispatch.download_bytes, dispatch.event_ms)\n"


class Cuda(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.folder = Path(temp.name)
        cls.library = cls.folder / "libcuda.so.1"
        subprocess.run(["cc", "-O2", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared", DRIVER,
                        "-o", cls.library], check=True)
        cls.executable = cls.compile_program("cuda", FIXTURE + REPORT)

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
        subprocess.run(["cc", "-O1", "-g", "-std=c11", "-DPRPL_ENABLE_CUDA",
                        "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-no-pie",
                        c, "-lm", "-pthread", "-ldl", "-o", result], check=True)
        return result

    def execute(self, exe, failure="", code=0, library=None, extra_env=None):
        env = dict(os.environ, LD_LIBRARY_PATH=str(library or self.folder),
                   PRPL_TEST_DRIVER_FAILURE=failure)
        if extra_env:
            env.update(extra_env)
        result = subprocess.run([exe], capture_output=True, text=True, timeout=10, env=env)
        self.assertEqual(result.returncode, code, result.stderr)
        self.assertNotIn("Sanitizer", result.stderr)
        if code:
            self.assertIn("F002", result.stderr)
            self.assertEqual(result.stdout, "")
        return result

    def test_driver_rejection(self):
        with tempfile.TemporaryDirectory() as work:
            # An unloadable stub prevents discovery from reaching any installed system driver.
            library = Path(work) / "libcuda.so.1"
            library.write_bytes(b"not a library")
            self.assertIn("unavailable", self.execute(self.executable, code=2, library=work).stderr)
            subprocess.run(["cc", "-x", "c", "-shared", "-fPIC", "-", "-o", library],
                           input=b"int cuInit(unsigned f) {return 0;}", check=True)
            self.assertIn("unavailable", self.execute(self.executable, code=2, library=work).stderr)
        for failure in ("initialize", "version", "empty", "compute"):
            with self.subTest(failure=failure):
                failure_log = self.execute(self.executable, failure, 2).stderr
                self.assertIn("unavailable", failure_log)
                self.assertEqual(failure_log.count("driver resources released"), 1)
        self.assertIn("12060 24 12 0.125", self.execute(self.executable).stdout)

    def test_cleanup(self):
        for failure in ("stream", "module", "entry", "host_alloc", "allocation", "upload", "event",
                        "record", "launch", "download", "sync", "elapsed"):
            with self.subTest(failure=failure):
                failure_log = self.execute(self.executable, failure, 2).stderr
                self.assertIn("No device output was committed. (line 12)", failure_log)
                self.assertEqual(failure_log.count("driver resources released"), 2)
                result = self.execute(self.executable)
                self.assertEqual(result.stdout, "cuda cuda 3 \n[12.0, 24.0, 36.0]\n12060 24 12 0.125\n")
                self.assertEqual(result.stderr.count("driver resources released"), 2)

    def test_persistent_reuse_and_device_ordinal(self):
        src = (
            FIXTURE
            + "let d2 = gpu.dispatch(`cuda`, scale, 3, 2.0, x, y)\n"
            + "print(dispatch.device, dispatch.reused, d2.device, d2.reused)\n"
            + "print(y)\n"
        )
        exe = self.compile_program("reuse", src)
        res = self.execute(exe, extra_env={"PRPL_TEST_DEVICE_COUNT": "2", "PRPL_CUDA_DEVICE": "1"})
        self.assertIn("1 false 1 true\n", res.stdout)
        self.assertIn("[14.0, 28.0, 42.0]\n", res.stdout)
        # Only 2 driver releases: 1 from initial pv_cuda_ready() and 1 at process exit (atexit).
        self.assertEqual(res.stderr.count("driver resources released"), 2)
        # Out-of-range device ordinal fails closed.
        bad = self.execute(exe, code=2, extra_env={"PRPL_TEST_DEVICE_COUNT": "2", "PRPL_CUDA_DEVICE": "2"})
        self.assertIn("unavailable", bad.stderr)

    def test_retry_in_process(self):
        test = self.folder / "retry.c"
        test.write_text(Path("tests/hooks/cuda_retry.c").read_text())
        result = self.execute(self.compile_native(test))
        self.assertEqual(result.stderr.count("driver resources released"), 1)
        self.assertEqual(result.stdout, "retry passed\n")

    def test_auto(self):
        auto = self.compile_program("auto", FIXTURE.replace("`cuda`", "`auto`"))
        result = self.execute(auto, "initialize")
        self.assertIn("auto cpu 3 device dispatch requires an explicit provider", result.stdout)
        self.assertEqual(result.stderr, "")

    def test_tail_and_alias(self):
        values = ", ".join(f"{i}.0" for i in range(1, 67))
        src = FIXTURE.replace("[1.0, 2.0, 3.0]", f"[{values}]").replace("[10.0, 20.0, 30.0]", f"[{values}]")
        src = src.replace("scale, 3, 2.0, x, y", "scale, 65, x, y").replace("i: int, a: float,", "i: int,")
        src = src.replace("a * x[i] + y[i]", "y[i] * x[i]")
        output = self.execute(self.compile_program("tail", src)).stdout
        expected = [float(i * i) for i in range(1, 66)] + [66.0]
        self.assertEqual(output, f"cuda cuda 65 \n{expected}\n")
        alias = self.compile_program("alias", src.replace("scale, 65, x, y", "scale, 65, y, y"))
        self.assertIn("separate float arrays", self.execute(alias, code=2).stderr)


if __name__ == "__main__":
    unittest.main()

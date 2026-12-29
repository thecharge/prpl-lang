"""Restart the freestanding program with a private file and a process-local timer."""

from pathlib import Path
import signal
import struct
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
DEMO = ROOT / "examples/embedded_mcu/restart"


def build(cli, work, profile="esp32c61"):
    source = DEMO / "main.prpl"
    for mcu, stem in [("rp2040", "arm"), ("esp32c61", "restart")]:
        subprocess.run([cli, "build", "--mcu", mcu, source, "-o", stem + ".o"],
                       cwd=work, check=True)
    with (work / "restart.c").open("wb") as file:
        subprocess.run([cli, "build", "--mcu", profile, "--emit-c", source],
                       cwd=work, check=True, stdout=file)
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Wconversion", "-Werror",
                    "-I.", "-c", DEMO / "host.c"], cwd=work, check=True)
    subprocess.run(["cc", "-std=c11", "-O1", "restart.c", "host.o", "-lm",
                    "-lrt", "-o", "restart"], cwd=work, check=True)
    return work / "restart"


def record(generation, value):
    return struct.pack("<6I", 0x50525001, generation, value,
                       generation ^ 0xffffffff, value ^ 0xffffffff, 0)


class RestartTests(unittest.TestCase):
    profile = "esp32c61"

    @classmethod
    def setUpClass(cls):
        work = tempfile.TemporaryDirectory()
        cls.addClassCleanup(work.cleanup)
        cls.binary = build(cls.cli, Path(work.name), cls.profile)

    def setUp(self):
        self.medium = tempfile.TemporaryFile()
        self.addCleanup(self.medium.close)
        self.seed(b"\xff" * 96)

    def seed(self, image):
        self.medium.seek(0)
        self.medium.write(image)
        self.medium.flush()

    def image(self):
        self.medium.seek(0)
        return self.medium.read()

    def invoke(self, command, argument=0, cut=-1, expected=0):
        child = subprocess.run([self.binary, str(command), str(argument), str(cut)],
                               stdin=self.medium, capture_output=True, timeout=4)
        self.assertEqual(child.returncode, expected, child)
        self.assertEqual(child.stderr, b"")
        return child.stdout

    def test_settings(self):
        self.assertEqual(self.invoke(0), b"empty\n")
        self.assertEqual(self.invoke(1, 1000), b"generation=0 value=1000 previous=-1\n")
        self.assertEqual(self.invoke(1, 250), b"generation=1 value=250 previous=1000\n")
        expected = record(0, 1000) + record(1, 250) + b"\xff" * 48
        for invalid in [9, 60001]:
            self.invoke(1, invalid, expected=7)
            self.assertEqual(self.image(), expected)
        self.assertEqual(self.invoke(1, 10), b"generation=2 value=10 previous=250\n")
        self.assertEqual(self.invoke(1, 60000), b"generation=3 value=60000 previous=10\n")

    def test_driver_header(self):
        work = self.binary.parent
        arm_hdr = (work / "arm.h").read_text(encoding="utf-8")
        rv_hdr = (work / "restart.h").read_text(encoding="utf-8")
        self.assertIn("#define PRPL_WORST_CASE_STACK_BYTES ", arm_hdr)
        self.assertIn("#define PRPL_WORST_CASE_STACK_BYTES ", rv_hdr)
        strip_wcet = lambda s: [ln for ln in s.splitlines() if not ln.startswith("#define PRPL_WORST_CASE_STACK_BYTES ")]
        self.assertEqual(strip_wcet(arm_hdr), strip_wcet(rv_hdr))
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Wconversion", "-Werror",
                        "-DPRPL_TEST_GENERATED_HEADER", "-I.",
                        ROOT / "formal/cbmc/harness_embedded_dma.c", "-o", "dma"],
                       cwd=work, check=True)
        subprocess.run([work / "dma"], check=True, timeout=4)

    def test_first_commit_at_every_byte_boundary(self):
        for cut in range(49):
            with self.subTest(cut=cut):
                self.seed(b"\xff" * 96)
                self.invoke(1, 200, cut=cut, expected=75)
                ready = cut == 48
                self.assertEqual(self.invoke(0), b"generation=0 value=200 previous=-1\n" if ready else b"empty\n")
                self.assertEqual(self.invoke(1, 100), b"generation=%d value=100 previous=%d\n"
                                 % (int(ready), 200 if ready else -1))
                self.assertEqual(self.image()[48:], b"\xff" * 48)

    def test_restart_at_every_byte_boundary(self):
        for generation in [1, 2]:
            last = record(generation, 250)
            old = record(generation - 1, 1000)
            slots = old + last if generation == 1 else last + old
            keep = 24 * (generation % 2)
            for cut in range(49):
                with self.subTest(generation=generation, cut=cut):
                    self.seed(slots + b"\xff" * 48)
                    self.invoke(1, 125, cut=cut, expected=75)
                    image = self.image()
                    self.assertEqual(image[keep:keep + 24], last)
                    self.assertEqual(image[48:], b"\xff" * 48)
                    if cut == 48:
                        expected = (generation + 1, 125, 250)
                    else:
                        expected = (generation, 250, 1000 if cut == 0 else -1)
                    self.assertEqual(self.invoke(0), b"generation=%d value=%d previous=%d\n" % expected)
                    self.assertEqual(self.invoke(1, 500), b"generation=%d value=500 previous=%d\n"
                                     % (expected[0] + 1, expected[1]))

    def test_nonconsecutive_or_damaged_records(self):
        image = record(8, 25) + record(10, 30) + b"\xff" * 48
        self.seed(image)
        self.invoke(0, expected=2)
        self.invoke(1, 100, expected=8)
        self.assertEqual(self.image(), image)
        self.seed(record(0xffffffff, 40) + record(0, 60) + b"\xff" * 48)
        self.assertEqual(self.invoke(0), b"generation=0 value=60 previous=40\n")
        bad = bytearray(self.image())
        bad[32] ^= 1
        self.seed(bad)
        self.assertEqual(self.invoke(0), b"generation=4294967295 value=40 previous=-1\n")
        self.assertEqual(self.invoke(1, 200), b"generation=0 value=200 previous=40\n")

    def test_watchdog_and_boot_history(self):
        self.invoke(1, 200)
        self.assertEqual(self.invoke(3, 1), b"generation=0 value=1 previous=-1\n")
        self.assertEqual(self.invoke(5), b"watchdog stopped timeout=500\n")
        start = time.monotonic()
        self.invoke(6, expected=-signal.SIGALRM)
        self.assertGreaterEqual(time.monotonic() - start, 0.49)
        # Supply the cause only after observing watchdog termination.
        self.assertEqual(self.invoke(3, 3), b"generation=1 value=3 previous=1\n")
        self.invoke(3, 4, cut=47, expected=75)
        self.assertEqual(self.invoke(2), b"generation=1 value=3 previous=-1\n")
        self.assertEqual(self.invoke(3, 4), b"generation=2 value=4 previous=3\n")
        self.assertEqual(self.invoke(2), b"generation=2 value=4 previous=3\n")
        self.assertEqual(self.invoke(0), b"generation=0 value=200 previous=-1\n")

    def test_unknown_boot_codes(self):
        self.assertEqual(self.invoke(3, 0), b"generation=0 value=0 previous=-1\n")
        self.assertEqual(self.invoke(3, 65535), b"generation=1 value=65535 previous=0\n")
        expected = b"\xff" * 48 + record(0, 0) + record(1, 65535)
        for invalid in [-1, 65536]:
            self.invoke(3, invalid, expected=9)
            self.assertEqual(self.image(), expected)
        self.assertEqual(self.invoke(3, 65535), b"generation=2 value=65535 previous=65535\n")

    def test_timed_wake(self):
        before = time.monotonic_ns()
        response = self.invoke(4)
        wall_ms = (time.monotonic_ns() - before) // 1_000_000
        self.assertRegex(response, rb"^elapsed_ms=[0-9]+ retained=16909060 intact=true\n$")
        elapsed = int(response.split()[0].split(b"=")[1])
        self.assertGreaterEqual(elapsed, 20)
        self.assertLessEqual(elapsed, wall_ms + 1)
        self.assertEqual(self.image(), b"\xff" * 96)

    def test_reject_named_file(self):
        with tempfile.NamedTemporaryFile() as medium:
            medium.write(b"\xff" * 96)
            medium.flush()
            result = subprocess.run([self.binary, "1", "20", "-1"], stdin=medium, timeout=4)
            self.assertEqual(result.returncode, 65)
            medium.seek(0)
            self.assertEqual(medium.read(), b"\xff" * 96)


class SmallSlabRestartTests(RestartTests):
    profile = "rp2040"


if __name__ == "__main__":
    RestartTests.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()

"""Compare host executions of generated C with independent byte slices."""

from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
DEMO = ROOT / "examples/embedded_mcu/media"
ERASED = b"\xff" * 2048
SOURCE = random.Random(45044).randbytes(2048)
CARD = random.Random(45045).randbytes(2048)
GUARD = b"\xaa" * 2048


def build(cli, work, mcu):
    cmd = [cli, "build", "--mcu", mcu, "--slab-bytes", "16384"]
    source = DEMO / "main.prpl"
    subprocess.run([*cmd, source, "-o", "media.o"], cwd=work, check=True)
    with (work / "media.c").open("wb") as file:
        subprocess.run([*cmd, "--emit-c", source], cwd=work, stdout=file, check=True)
    cc = ["cc", "-std=c11", "-O1", "-fsanitize=address,undefined",
          "-fno-sanitize-recover=all", "-fno-pie"]
    subprocess.run([*cc, "-Wall", "-Wextra", "-Wconversion", "-Werror",
                    "-I.", "-c", DEMO / "host.c"], cwd=work, check=True)
    subprocess.run([*cc, "-no-pie", "media.c", "host.o", "-lm", "-o", mcu], cwd=work, check=True)
    return work / mcu


class MediaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.binaries = [build(cls.cli, Path(temp.name), mcu) for mcu in ("rp2040", "esp32c61")]

    def compare(self, write, start, length, counts, status=0, done=None, fault=0, unit=0, initial=None):
        image = initial if initial is not None else (ERASED if write else CARD)
        data = SOURCE if write else GUARD
        header = struct.pack("<4BHH", write, fault, unit, 0, start, length)
        request = header + image + data
        if done is None:
            done = length
        if write:
            image = image[:start] + data[:done] + image[start + done:]
        else:
            data = image[start:start + done] + data[done:]
        expected = b"completed=%d\n" % done + bytes(counts) + image + data
        for binary in self.binaries:
            with self.subTest(target=binary.name, start=start, length=length, fault=fault, unit=unit):
                child = subprocess.run([binary], input=request, capture_output=True, timeout=5)
                self.assertEqual(child.returncode, status, child.stderr[:500])
                self.assertEqual(child.stderr, b"")
                self.assertEqual(child.stdout, expected)

    def test_program(self):
        for start, length, pages in [(0, 256, 1), (255, 1, 1), (255, 2, 2), (256, 256, 1),
                                     (255, 258, 3), (2047, 1, 1), (0, 2048, 8)]:
            self.compare(True, start, length, [0, pages, pages])

    def test_protection(self):
        for unit, done in enumerate([0, 1, 257]):
            self.compare(True, 255, 258, [0, unit + 1, 0], 1, 0, 1, unit)
            self.compare(True, 255, 258, [0, 3, unit + 1], 1, done, 2, unit)
        dirty = ERASED[:512] + b"\x00" + ERASED[513:]
        self.compare(True, 255, 258, [0, 3, 0], 4, 0, initial=dirty)
        self.compare(True, 255, 258, [0, 3, 3])

    def test_card(self):
        for start, length, sectors in [(0, 512, 1), (1, 511, 1), (511, 2, 2), (512, 1, 1),
                                       (511, 514, 3), (2047, 1, 1), (0, 2048, 4)]:
            self.compare(False, start, length, [sectors, 0, 0])

    def test_card_failure(self):
        for unit, done in enumerate([0, 1, 513]):
            self.compare(False, 511, 514, [unit + 1, 0, 0], 4, done, 3, unit)
        self.compare(False, 511, 514, [3, 0, 0])

    def test_bounds(self):
        for write in [False, True]:
            self.compare(write, 2048, 0, [0, 0, 0])
            self.compare(write, 2047, 2, [0, 0, 0], 2, 0)
            self.compare(write, 0, 2049, [0, 0, 0], 2, 0)


if __name__ == "__main__":
    MediaTests.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()

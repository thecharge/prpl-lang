"""Exercise the camera adapter against the generated header and PRPL panel driver."""

from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import unittest

from test_embedded_streams import build, DEMO


def camera(cli, work, mcu):
    build(cli, work, mcu)
    cc = ["cc", "-std=c11", "-O1", "-fsanitize=address,undefined",
          "-fno-sanitize-recover=all", "-fno-pie"]
    subprocess.run([*cc, "-Wall", "-Wextra", "-Wconversion", "-Werror",
                    "-I.", "-c", DEMO.parent / "camera/replay.c"], cwd=work, check=True)
    name = f"camera-{mcu}"
    subprocess.run([*cc, "-no-pie", "streams.c", "replay.o", "-lm", "-o", name],
                   cwd=work, check=True)
    return work / name


class Capture(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.targets = [camera(cls.cli, Path(temp.name), mcu) for mcu in ("rp2040", "esp32c61")]

    def replay(self, dimensions, data, status, expected=b""):
        command = struct.pack("<3H", *dimensions) + data
        for binary in self.targets:
            with self.subTest(target=binary.name, dimensions=dimensions, size=len(data)):
                run = subprocess.run([binary], input=command, capture_output=True, timeout=10)
                self.assertEqual(run.returncode, status, run.stderr[:350])
                self.assertEqual(run.stderr, b"")
                self.assertEqual(run.stdout, expected)

    def test_padding_and_capacity(self):
        random_bytes = random.Random(418)
        for width, height, pitch in [(1, 1, 1), (7, 9, 8), (31, 4, 97),
                                     (127, 128, 128), (16384, 1, 16384)]:
            rows = [random_bytes.randbytes(2 * width) for _ in range(height)]
            packed = b"".join(row + b"\xad\xde" * (pitch - width) for row in rows)
            self.replay((width, height, pitch), packed, 0, b"".join(rows))

    def test_invalid_layout(self):
        for dims in [(0, 1, 1), (1, 0, 1), (2, 1, 1),
                     (1, 1, 16385), (1, 65535, 65535), (128, 129, 128)]:
            self.replay(dims, b"", 2)

    def test_length_and_recovery(self):
        data = bytes(range(24))
        for bad in (b"", data[:-1], data + b"x"):
            self.replay((3, 3, 4), bad, 3)
        self.replay((3, 3, 4), data, 0, data[:6] + data[8:14] + data[16:22])


if __name__ == "__main__":
    Capture.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()

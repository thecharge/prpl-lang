"""Check packed microphone samples and panel bus words with independent host references."""
from itertools import chain
import math
from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import unittest

DEMO = Path(__file__).resolve().parents[2]/"examples/embedded_mcu/streams"


def build(cli, work, mcu):
    cmd = [cli, "build", "--mcu", mcu, "--slab-bytes", "16384"]
    source = DEMO/"main.prpl"
    subprocess.run([*cmd, source, "-o", "streams.o"], cwd=work, check=True)
    with (work/"streams.c").open("wb") as file:
        subprocess.run([*cmd, "--emit-c", source], cwd=work, stdout=file, check=True)
    cc = ["cc", "-std=c11", "-O1", "-fsanitize=address,undefined",
          "-fno-sanitize-recover=all", "-fno-pie"]
    subprocess.run([*cc, "-Wall", "-Wextra", "-Wconversion", "-Werror",
                    "-I.", "-c", DEMO/"host.c"], cwd=work, check=True)
    subprocess.run([*cc, "-no-pie", "streams.c", "host.o", "-lm", "-o", mcu], cwd=work, check=True)
    return work/mcu


def reference(data, rate, reverse):
    # Direct convolution with a triangular impulse, independent of the two block sums.
    order = range(8) if reverse else range(7, -1, -1)
    bits = [1 if (byte >> i) & 1 else -1 for byte in data for i in order]
    weights = [rate - abs(k) for k in range(1-rate, rate)]
    for end in range(rate, len(bits)+1, rate):
        signed = sum(w*bits[end-i-1] for i, w in enumerate(weights) if i < end)
        magnitude = math.floor(abs(signed)*32767/(rate*rate)+.5)
        yield -magnitude if signed < 0 else magnitude


def tone(rate, samples):
    # A one-bit feedback modulator with a 32-sample period and 75% amplitude.
    residual = 0.0
    data = bytearray(samples*rate//8)
    for i in range(samples*rate):
        residual += .75 * math.sin(math.tau*i/(32*rate))
        if residual >= 0:
            data[i//8] |= 128 >> (i%8)
            residual -= 1
        else:
            residual += 1
    return data


def pack(values):
    return b"".join(struct.pack("<HHH", x, y, value & 65535) for x, y, value in values)


class Streams(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.binaries = [build(cls.cli, Path(temp.name), mcu) for mcu in ("rp2040", "esp32c61")]

    def compare(self, header, data, expected, status=0, limit=65536):
        request = struct.pack("<11I", *header, limit)+data
        output = pack(expected)
        for binary in self.binaries:
            with self.subTest(target=binary.name, header=header):
                proc = subprocess.run([binary], input=request, capture_output=True, timeout=10)
                self.assertEqual(proc.returncode, status, proc.stderr[:350])
                self.assertEqual(proc.stderr, b"")
                self.assertEqual(len(proc.stdout), len(output))
                for i in range(0, len(output), 6):
                    self.assertEqual(proc.stdout[i:i+6], output[i:i+6], f"bus position {i//6}")

    def audio(self, data, rate, reverse=False, extra=0, limit=65536, status=0):
        samples = list(reference(data, rate, reverse))
        entries = [(i*(rate//8), 0, v) for i, v in enumerate(samples[:limit])]
        header = [0, len(samples)+extra, rate, int(reverse)] + [0]*6
        self.compare(header, data, entries, status, limit)
        return samples

    def test_microphone(self):
        for rate in (8, 24, 64, 128, 256):
            data = random.Random(rate).randbytes(32*rate//8)
            for low in (False, True):
                self.audio(data, rate, low)
        for byte in (0, 0x55, 0xff):
            self.audio(bytes([byte])*256, 64)

    def test_tone(self):
        values = self.audio(tone(64, 1024), 64)
        error = [abs(values[i]-32767*.75*math.sin(math.tau*i/32)) for i in range(1, len(values))]
        self.assertLess(max(error), 200)
        print("1024 samples, maximum tone error after startup", round(max(error), 2))

    def test_recovery(self):
        self.audio(bytes(15), 64, extra=1, status=2)
        self.audio(bytes(16), 64, limit=1, status=2)
        self.audio(bytes(16), 64)

    def test_panel(self):
        colors = (0xf800, 0x07e0, 0x001f, 0xffff, 0x0000, 0x07ff, 0xf81f, 0xffe0)
        data = struct.pack("<10H", *colors[:4], 0xdead, 0xbeef, *colors[4:])
        words = [(3+i%4, 5+i//4, pixel) for i, pixel in enumerate(colors)]
        for bus in (8, 16):
            panel = [1, 3, 5, 7, 7, bus, 4, 2, 6, 10]
            trace = words if bus == 16 else list(chain.from_iterable(
                [(x, y, b) for b in struct.pack(">H", pixel)] for x, y, pixel in words))
            self.compare(panel, data, trace)
            for end in range(len(trace)):
                self.compare(panel, data, trace[:end], 2, end)
            self.compare(panel, data[:-1], trace[:-16//bus], 2)
            for index, value in ((1, 4), (2, 6), (5, 9), (8, 3), (9, 9)):
                bad = panel.copy()
                bad[index] = value
                self.compare(bad, data, [], 1)
            self.compare(panel, data, trace)


if __name__ == "__main__":
    Streams.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()

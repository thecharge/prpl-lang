"""Independent window and spectral checks on synthetic and optional full meter input."""

from collections import deque
from decimal import Decimal
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

import numpy as np


CLI = Path(sys.argv.pop(1)).resolve()
UCI = Path(sys.argv.pop(1)).resolve() if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else None
SOURCE = Path("examples/household_power/main.prpl").resolve()
HEADER = ("Date;Time;Global_active_power;Global_reactive_power;Voltage;"
          "Global_intensity;Sub_metering_1;Sub_metering_2;Sub_metering_3")


def array(line):
    return np.asarray(json.loads(line[line.index("["):]))


def alarm_times(values):
    high = []
    for i in range(19, len(values)):
        # Integer cross multiplication keeps the exact threshold inclusive.
        if 3 * sum(values[i-4:i+1]) - sum(values[i-19:i-4]) >= 15 * 600:
            high.append(i)
    return {i for i in high if i - 1 not in high}


def delays(values):
    original = alarm_times(values)
    result = []
    for step in (300, 600, 1200, 2400):
        injected = values[:180] + [v + step for v in values[180:]]
        hits = (alarm_times(injected) - original).intersection(range(180, 195))
        result.append(min(hits) - 180 if hits else -1)
    return len(original), result


class Signal(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        shutil.copyfile(SOURCE, self.root / "main.prpl")
        self.binary = self.root / "meter"
        self.run_ok(CLI, "build", "--level", "3", "--optimize", "main.prpl", "-o", self.binary)

    def run_ok(self, *args):
        p = subprocess.run(args, cwd=self.root, capture_output=True, text=True, timeout=180)
        self.assertEqual((p.returncode, p.stderr), (0, ""), p.stderr[:300])
        return p.stdout.splitlines()

    def compare(self, lines, mean, width):
        self.assertIn(len(lines), (19, 20))
        self.assertTrue(lines[4].startswith(f"live {width} "))
        radius = width // 2
        live = [np.mean(mean[max(0, i-width+1):i+1]) for i in range(len(mean))]
        centered = [np.mean(mean[max(0, i-radius):i+radius+1]) for i in range(len(mean))]
        np.testing.assert_allclose(array(lines[4]), live, atol=1e-10, rtol=0)
        np.testing.assert_allclose(array(lines[5]), centered, atol=1e-10, rtol=0)
        dc = np.mean(mean)
        spectrum = np.fft.rfft(mean - dc)
        energy = abs(spectrum)**2 / len(mean)
        energy[1:-1] *= 2
        total = mean @ mean
        np.testing.assert_allclose(list(map(float, lines[6].split()[1:])),
                                   [dc, total, dc**2 * len(mean) + energy[1:].sum()], rtol=2e-10, atol=1e-10)
        ranking = array(lines[7])
        np.testing.assert_array_equal(np.sort(ranking), np.arange(1, 721))
        np.testing.assert_allclose(energy[ranking], np.sort(energy[1:])[::-1], atol=1e-8, rtol=2e-10)
        for line, k in zip(lines[8:19], [0, 1, 2, 5, 10, 25, 50, 100, 250, 500, 720], strict=True):
            bins = np.zeros_like(spectrum)
            bins[ranking[:k]] = spectrum[ranking[:k]]
            reference = dc + np.fft.irfft(bins, n=len(mean))
            np.testing.assert_allclose(array(line), reference, atol=1e-6, rtol=0)
            tag, count, residual, peak = line.split()[:4]
            self.assertEqual((tag, int(count)), ("model", k))
            np.testing.assert_allclose(float(residual), energy[ranking[k:]].sum(), rtol=2e-10, atol=1e-10)
            np.testing.assert_allclose(float(peak), max(abs(mean - reference)), rtol=0, atol=1e-6)

    def synthetic(self, readings):
        lines = [HEADER]
        for minute, value in enumerate(readings):
            lines.append(f"25/11/2010;{minute//60:02}:{minute%60:02}:00;{value / 1000:.3f};0.000;"
                         "230.000;5.000;0.000;0.000;0.000")
        (self.root / "test.txt").write_text("\n".join(lines))

    def test_windows(self):
        minutes = np.arange(1440)
        # Exercise DC and Nyquist independently of the nonperiodic part.
        values = 1100 + 300 * (-1)**minutes + ((17 * minutes**2 + minutes) % 97)
        self.synthetic(values)
        for width in (1, 15, 1439):
            original = self.run_ok(self.binary, "test.txt", "4093", "0", str(width))
            self.compare(original, values, width)
        changed = values.copy()
        changed[750:] += 2000
        self.synthetic(changed)
        updated = self.run_ok(self.binary, "test.txt", "1024", "0", "1439")
        self.compare(updated, changed, 1439)
        np.testing.assert_array_equal(array(original[4])[:750], array(updated[4])[:750])
        self.assertNotEqual(array(original[5])[749], array(updated[5])[749])
        for width in ("0", "4", "1441"):
            result = subprocess.run([self.binary, "test.txt", "1024", "0", width],
                                    cwd=self.root, text=True, capture_output=True, timeout=10)
            self.assertEqual((result.returncode, result.stdout), (2, ""))
            self.assertIn("odd window", result.stderr)
        self.compare(self.run_ok(self.binary, "test.txt", "4093", "0", "15"), changed, 15)

    def test_detection(self):
        complete = [500 + i % 23 for i in range(1440)]
        self.synthetic(complete)
        partial = [400 + i % 47 + (1500 if 59 < i < 100 else 0) for i in range(1263)]
        with (self.root / "test.txt").open("a") as out:
            for i, w in enumerate(partial):
                out.write(f"\n26/11/2010;{i//60:02}:{i%60:02}:00;{w/1000:.3f};0.000;230.000;5.000;0.000;0.000;0.000")
        lines = self.run_ok(self.binary, "test.txt", "4093", "0", "15")
        self.compare(lines, np.array(complete), 15)
        alarms, latencies = delays(partial[:360])
        self.assertGreater(alarms, 0)
        self.assertEqual(lines[-1], f"detector {alarms} {latencies}")

    if UCI:
        def test_archive(self):
            shutil.copyfile(UCI, self.root / "input.txt")
            with UCI.open() as stream:
                final = list(deque(stream, maxlen=1263))
            segment = [int(Decimal(row.split(";")[2]) * 1000) for row in final[:360]]
            alarms, latencies = delays(segment)
            self.assertEqual((alarms, latencies), (0, [-1, 4, 2, 1]))
            first = self.run_ok(self.binary, "input.txt", "4093", "0", "15")
            self.assertEqual(first, self.run_ok(self.binary, "input.txt", "65536", "0", "15"))
            self.assertEqual(first[0], "rows 2075259 25979 2049280 1358")
            self.assertEqual(first[-1], f"detector {alarms} {latencies}")
            np.testing.assert_array_equal(array(first[7])[:5], [2, 1, 4, 3, 5])
            self.compare(first, array(first[3])/1358.0, 15)


if __name__ == "__main__":
    unittest.main()

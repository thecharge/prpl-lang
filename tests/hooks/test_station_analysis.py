"""Independent station inputs, SQLite window oracle and spectral and plot comparisons."""

import cmath
import csv
import io
import json
from pathlib import Path
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import unittest
from xml.etree import ElementTree

import pyarrow.parquet as pq


CLI = Path(sys.argv.pop(1)).resolve()
ARCHIVE = Path(sys.argv.pop(1)).resolve()
PROJECT = Path("examples/etl_1brc/analysis").resolve()
METADATA = [("Port, East", 8), ("Hill", 422), ("Ridge", 701)]
REJECTED = {7: "missing", 9: "unknown", 10: "order", 11: "temperature",
            12: "minute", 13: "range", 21: "order"}


def generate():
    for minute in range(16):
        swing = 8 if minute % 4 in (0, 3) else -8
        yield "Port, East", minute, 120 + 2 * minute + swing
        if minute in (0, 1, 2, 4, 5, 8, 10):
            yield "Hill", minute, None if minute == 2 else 40 - minute
        if minute == 2:
            yield "Ridge", 2, -8
            yield "Valley", 3, 111
            yield "Hill", 1, 98
            yield "Hill", 3, "bad"
            yield "Hill", -1, 85
            yield "Hill", 3, 9999
        if minute == 7:
            yield "Port, East", 7, 143


def table(columns, rows):
    output = io.StringIO()
    writer = csv.writer(output, lineterminator="\n")
    writer.writerow(columns.split(","))
    writer.writerows(rows)
    return output.getvalue()


def reference():
    yield from (f"reject {line} {reason}" for line, reason in REJECTED.items())
    db = sqlite3.connect(":memory:")
    try:
        db.execute("create table stations (name text primary key, height integer)")
        db.execute("create table readings (name text, t integer, v integer)")
        db.executemany("insert into stations values (?, ?)", METADATA)
        db.executemany("insert into readings values (?, ?, ?)",
                       (row for i, row in enumerate(generate(), 2) if i not in REJECTED))
        query = """
            select name, height, t, v, sum(v) over w, count(*) over w
            from readings join stations using(name) where name = ?
            window w as (partition by name order by t rows 2 preceding) order by t
        """
        for station, _ in sorted(METADATA):
            rows = db.execute(query, (station,)).fetchall()
            yield from ("row " + "|".join(map(str, row)) for row in rows)
            if len(rows) < 2:
                yield f"fit {station}|insufficient"
                continue
            times, values = zip(*[row[2:4] for row in rows])
            slope, offset = statistics.linear_regression(times, values)
            yield f"fit {station}|{offset}|{slope}"
            if any(b != a + 1 for a, b in zip(times, times[1:])):
                yield f"peak {station}|gap"
                continue
            residual = [y - slope * x - offset for x, y in zip(times, values)]
            n = len(residual)
            spectrum = {k: abs(sum(v * cmath.exp(-2j * cmath.pi * k * i / n)
                                   for i, v in enumerate(residual))) for k in range(1, n // 2 + 1)}
            yield f"peak {station}|{max(spectrum, key=spectrum.get)}|{n}"
    finally:
        db.close()


class Stations(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.work = Path(temp.name)
        for file in ("main.prpl", "pkg.toml", "stations.csv", "temperatures.csv"):
            shutil.copyfile(PROJECT / file, cls.work / file)
        cls.commands = [[CLI, "run", "--level", "3", "--vm", "main.prpl", "--"]]
        for name, flags in [("default", []), ("optimized", ["--optimize"]), ("llvm", ["--backend", "llvm"])]:
            binary = cls.work / name
            subprocess.run([CLI, "build", "--level", "3", *flags, "main.prpl", "-o", binary],
                           cwd=cls.work, check=True, timeout=120)
            cls.commands.append([binary])

    def invoke(self, command, *args, metadata="stations.csv", readings="temperatures.csv", failure=""):
        result = subprocess.run([*command, metadata, readings, *args], cwd=self.work,
                                text=True, capture_output=True, timeout=30)
        if failure:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(failure, result.stderr)
            self.assertEqual(result.stdout, "")
        else:
            self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def test_records(self):
        self.assertEqual((self.work / "stations.csv").read_text(), table("station,altitude", METADATA))
        self.assertEqual((self.work / "temperatures.csv").read_text(),
                         table("station,minute,tenths", generate()))
        expected = list(reference())
        self.assertIn("peak Port, East|4|16", expected)
        for command in self.commands:
            with self.subTest(command=command):
                self.assertEqual(self.invoke(command).splitlines(), expected)

    def test_repair(self):
        broken = self.work / "duplicate.csv"
        broken.write_text(table("station,altitude", [*METADATA, METADATA[0]]))
        for command in self.commands:
            with self.subTest(command=command):
                self.invoke(command, metadata=broken.name, failure="duplicate station name")
                self.invoke(command, "Unknown", failure="unknown station")
                self.invoke(command, "Ridge", failure="trend needs two or more samples")
                self.assertEqual(self.invoke(command).splitlines(), list(reference()))

    def test_archive(self):
        destination = self.work / "observations.parquet"
        expected = []
        for i, (name, minute, value) in enumerate(generate(), 2):
            expected.append(dict(record_id=i, station=name, minute=str(minute),
                                 raw="" if value is None else str(value),
                                 tenths=None if i in REJECTED else value, reason=REJECTED.get(i, "")))
        for command in self.commands:
            with self.subTest(command=command):
                source = self.invoke(command, "--rows")
                rows = [json.loads(line) for line in source.splitlines()]
                self.assertEqual(rows.pop(), {"records": 30})
                self.assertEqual([row["record_id"] for row in rows], list(range(2, 32)))
                destination.write_bytes(b"prior")
                partial = "\n".join(source.splitlines()[:-1]) + "\n"
                for bad in ["", source + source, source + "{", partial, partial + '{"records":29}',
                            partial.replace('"record_id":7', '"record_id":9') + '{"records":30}']:
                    result = subprocess.run([ARCHIVE, destination], input=bad, capture_output=True,
                                            text=True, timeout=30)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertEqual(destination.read_bytes(), b"prior")
                output = subprocess.check_output([ARCHIVE, destination], input=source, text=True, timeout=30)
                self.assertEqual(output, "records=30 accepted=23 rejected=7 tenths=2364\n")
                self.assertEqual(pq.read_table(destination).to_pylist(), expected)
                projected = pq.read_table(destination, columns=["tenths", "record_id"])
                self.assertEqual(projected["tenths"].null_count, 7)
                valid = projected.drop_null()
                self.assertEqual(valid["record_id"].to_pylist(), [i for i in range(2, 32) if i not in REJECTED])
                self.assertEqual(valid["tenths"].chunk(0).buffers()[1].address % 8, 0)

    def test_geometry(self):
        for command in self.commands:
            with self.subTest(command=command):
                svg = ElementTree.fromstring(self.invoke(command, "Port, East"))
                labels = [tag.text for tag in svg.iterfind(".//{*}text")]
                self.assertIn("Temperature and fitted trend (0.1 °C)", labels)
                self.assertIn("Residual (0.1 °C)", labels)
                self.assertIn("Minute", labels)
                hill = ElementTree.fromstring(self.invoke(command, "Hill"))
                track = hill.find(".//{*}path[@id='samples']").get("d")
                self.assertEqual("".join(c for c in track if c.isalpha()), "MLMLMM")
                self.assertIn("M342 ", track)
                line = svg.find(".//{*}line")
                self.assertEqual([int(line.get(k)) for k in ("x1", "y1", "x2", "y2")], [92, 262, 716, 140])
                dots = svg.findall(".//{*}circle")
                self.assertEqual(len(dots), 32)
                for i, (name, minute, value) in enumerate(generate(), 2):
                    if name != "Port, East" or i in REJECTED:
                        continue
                    sample, residual = dots[minute * 2:minute * 2 + 2]
                    error = value - 120 - 2 * minute
                    for dot, y in [(sample, round(104 + 186 * (159 - value) / 46)),
                                   (residual, 406 - error * 50 // 8)]:
                        self.assertEqual(int(dot.get("cx")), round(92 + 624 * minute / 15))
                        self.assertEqual(int(dot.get("cy")), y)
                        self.assertIn(f"Minute {minute},", dot.find("{*}title").text)


if __name__ == "__main__":
    unittest.main()

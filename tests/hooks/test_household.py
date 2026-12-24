"""Offline checks for meter ingestion, file lifetimes and resumable loop jumps."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

CLI = Path(sys.argv.pop(1)).resolve()
PROJECT = Path("examples/household_power").resolve()
JUMPS = Path("tests/language/generator_jumps.prpl").resolve()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])
HEADER = ("Date;Time;Global_active_power;Global_reactive_power;Voltage;Global_intensity;"
          "Sub_metering_1;Sub_metering_2;Sub_metering_3")
JUMP_RESULT = "[0, 2, 99, 20, 22, 99] [1, 3, 6, 100]\n" * 2


def row(day, minute, missing=None):
    fields = [day, f"{minute // 60:02}:{minute % 60:02}:00", "1.200", "0.001", "230.000",
              "5.000", "1.000", "2.000", "3.000"]
    if missing is not None:
        fields[missing] = "?" if minute < 7 else ""
    return ";".join(fields)


class Meter(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        shutil.copyfile(PROJECT / "main.prpl", self.root / "meter.prpl")
        self.data = self.root / "input.txt"

    def run_case(self, *args, timeout=90):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True, timeout=timeout)

    def good(self, *args, timeout=90):
        result = self.run_case(*args, timeout=timeout)
        self.assertEqual((result.returncode, result.stderr), (0, ""), result.stderr[:1000])
        return result.stdout

    def emit(self, source):
        self.good(CLI, "build", "--level", "3", "--emit-c", source, "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        return (self.root / "main.c").read_text()

    def test_jumps(self):
        for engine in ENGINES:
            self.assertEqual(self.good(CLI, "run", "--level", "2", *engine, JUMPS, timeout=30), JUMP_RESULT)
        self.emit(JUMPS)
        self.assertEqual(self.good("./main", timeout=4), JUMP_RESULT)

    def test_file_owners(self):
        self.data.write_text("A" * 1023 + "\n" + ("B" * 1023 + "\n") * 45 + "end\n")
        source = self.root / "retain.prpl"
        source.write_text("""@allow_mutation(`retain snapshots and count file windows`)
fn main() {
    let mut nums = fill(2, 0)
    let before = nums
    let mut names = [``, ``]
    for chunk in read_chunks(`input.txt`, 1024) or exit `read` {
        nums[0] += 1
        if nums[0] == 1 {
            names[0] = chunk.trim()
            skip
        }
        if chunk.trim() == `end` {
            names[1] = chunk
            stop
        }
    }
    print(before, nums, names[0], names[1].trim())
}
""")
        expected = "[0, 0] [47, 0] " + "A" * 1023 + " end\n"
        self.assertGreater(self.emit(source).count("pv_set_index_scoped("), 1)
        self.assertEqual(self.good("./main"), expected)
        self.assertEqual(self.good(CLI, "run", "--level", "3", "--vm", source), expected)

    def test_exclusions(self):
        day = "29/2/2024"
        records = [row(day, i, 2 + i % 7) for i in range(14)] + [row(day, 14)]
        self.data.write_bytes("\r\n".join([HEADER, *records]).encode())
        expected = "".join(f"missing {i + 1} {i}\n" for i in range(14))
        expected += "reading 15 14 1200 60 120 180 840\nrows 15 14 1 0\nwatt_minutes 1200 60 120 180 840\n"
        for engine in ENGINES:
            result = self.good(CLI, "run", "--level", "3", *engine, "meter.prpl", "--",
                               "input.txt", "1024", "20240229")
            self.assertEqual(result, expected)

    def test_recover(self):
        self.good(CLI, "build", "--level", "3", "--optimize", "meter.prpl", "-o", "meter")
        valid = row("1/1/2024", 1)
        for malformed in [valid, row("1/1/2024", 0), row("29/2/2023", 5), row("1/1/2024", 1440),
                          row("1/1/2024", 2).replace("1.200", "1.2q0"),
                          row("1/1/2024", 2).replace("1.000", "1.005"), "bad"]:
            self.data.write_text("\n".join([HEADER, valid, malformed]))
            result = self.run_case("./meter", "input.txt", "1024", "0")
            self.assertEqual((result.returncode, result.stdout), (2, ""))
            self.assertIn("F001", result.stderr)
        rows = [row(f"{day}/1/2024", i) for day in (1, 2, 3) for i in range(1440) if (day, i) != (2, 1)]
        self.data.write_text("\n".join([HEADER, *rows]))
        expected = ("rows 4319 0 4319 2\nwatt_minutes 5182800 259140 518280 777420 3627960\n"
                    f"profile 2 0 0 2400\nsums {[2400] * 1440}\n")
        for size in (1024, 4093, 65536):
            self.assertEqual(self.good("./meter", "input.txt", str(size), "0"), expected)
        self.assertGreater(self.emit("meter.prpl").count("pv_set_index_scoped("), 1)
        self.assertEqual(self.good("./main", "input.txt", "1024", "0"), expected)

    def test_unverified_zip(self):
        with self.data.open("wb") as stream:
            stream.truncate(20640916)
        result = self.run_case(sys.executable, "-B", PROJECT / "verify.py", "input.txt", "./absent", "--keep", "out")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("SHA-256 mismatch", result.stderr)
        self.assertFalse((self.root / "out").exists())


if __name__ == "__main__":
    unittest.main()

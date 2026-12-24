"""Verify fixed-point station windows, error handling and key lifetimes."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

CLI = Path(sys.argv.pop(1)).resolve()
APP = Path("examples/etl_1brc")


class Stations(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.root = Path(temp.name)
        for name in ("main.prpl", "pkg.toml", "log.csv"):
            shutil.copyfile(APP / name, cls.root / name)
        cls.engines = [("vm", [CLI, "run", "--vm", "main.prpl", "--"])]
        for backend in ("c11", "llvm"):
            program = cls.root / backend
            subprocess.run([CLI, "build", "--backend", backend, "main.prpl", "-o", program],
                           cwd=cls.root, check=True, timeout=120)
            cls.engines.append((backend, [program]))

    def run_rows(self, engine, rows, lanes):
        (self.root / "rows").write_bytes(rows.encode())
        return subprocess.run([*engine, "rows", "log.csv"], cwd=self.root, timeout=30,
                              capture_output=True, text=True,
                              env=dict(os.environ, PRPL_THREADS=str(lanes)))

    def test_bad_rows_then_recovery(self):
        for name, engine in self.engines:
            for bad in (";1.0", "x;1", "x;1.20", "x;1.2;", "x;1.2;3", "x;wrong", "",
                        "x;922337203685477580.8", "x;-922337203685477580.9"):
                with self.subTest(engine=name, bad=bad):
                    rows = "a;0.1\n" * 13000 + bad + "\nb;1.2\n"
                    p = self.run_rows(engine, rows, 8)
                    self.assertEqual((p.returncode, p.stdout), (2, ""))
                    self.assertRegex(p.stderr, r"F001: (assert failed: )?invalid station or temperature \(line \d+\)")
            for key in ("x" * 65536, "π" * 32768):
                p = self.run_rows(engine, key + ";0.0\n", 8)
                self.assertIn("station row exceeds input window", p.stderr)
                self.assertEqual((p.returncode, p.stdout), (2, ""))
            key = "x" * 65532
            p = self.run_rows(engine, key + ";0.1", 8)
            self.assertEqual((p.returncode, p.stderr), (0, ""))
            self.assertEqual(p.stdout, key + ";1;1;1;1;1\nwarning Port, East\n")
            p = self.run_rows(engine, "π;-0.1\r\nπ;0.4", 8)
            self.assertEqual((p.returncode, p.stdout, p.stderr),
                             (0, "π;-1;1;4;3;2\nwarning Port, East\n", ""))

    def test_original_keys_survive_later_windows(self):
        rows = "First;9.0\n" + "A;0.1\nB;-0.1\n" * 30000 + "A;1.1"
        expected = ("A;1;1;11;30011;30001\nB;-1;-1;-1;-30000;30000\n"
                    "First;90;90;90;90;1\nwarning Port, East\n")
        for name, engine in self.engines:
            for lanes in ([1] if name == "vm" else [1, 8, 16]):
                with self.subTest(engine=name, lanes=lanes):
                    p = self.run_rows(engine, rows, lanes)
                    self.assertEqual((p.returncode, p.stdout, p.stderr), (0, expected, ""))


if __name__ == "__main__":
    unittest.main()

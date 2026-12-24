"""Exercise sale correction, quarantine, rollback and restart using synthetic IDs only."""
from contextlib import closing
import csv
from hashlib import sha256
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from uuid import UUID

CLI = Path(sys.argv.pop(1)).resolve()
ROOT = Path(__file__).resolve().parents[2] / "examples/finance_ledger/sales"
sys.path.insert(0, str(ROOT))
import replay


def key(index):
    return "{" + str(UUID(int=index)).upper() + "}"


def edition(root, name, rows, expected):
    path = root / (name + ".csv")
    with path.open("w", newline="") as stream:
        writer = csv.writer(stream)
        for index, price, category, status in rows:
            writer.writerow([key(index), price, "2024-01-01 00:00", *(["private,address"]*11), category, status])
    pin = dict(edition=name, sha256=sha256(path.read_bytes()).hexdigest(),
               bytes=path.stat().st_size, totals=expected)
    return path, pin


class Sales(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.binary = Path(temp.name) / "sales"
        subprocess.run([CLI, "build", "--optimize", "--level", "3", "main.prpl", "-o", cls.binary],
                       cwd=ROOT, check=True)

    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.db = self.root / "accounts.db"
        self.start = edition(self.root, "2026-08", [(1,100,"A","A"),(2,200,"B","A"),(3,400,"A","A")],
                             {"A":[3,700],"C":[0,0],"D":[0,0]})
        self.update = edition(self.root, "2026-09", [
            (1,125,"A","C"), (2,222,"B","D"), (3,400,"A","D"), (4,400,"B","A"),
            (5,900,"A","D"), (6,111,"A","C"), (7,55,"B","A")],
            {"A":[2,455],"C":[2,236],"D":[3,1522]})

    def run_edition(self, source, cmd=None):
        path, pin = source
        return replay.replay(path, self.db, pin, cmd or [self.binary])

    def query(self, sql):
        with closing(sqlite3.connect(self.db)) as db:
            return db.execute(sql).fetchall()

    def check_corrections(self, cmd):
        first = self.run_edition(self.start, cmd)
        self.assertEqual(first["closing"], (3,700))
        report = self.run_edition(self.update, cmd)
        self.assertEqual(report["opening"], (3,700))
        self.assertEqual(report["closing"], (3,580))
        self.assertEqual(report["net"], -120)
        self.assertEqual(report["actions"], {"add":2,"replace":1,"remove":2,"missing-id":2})
        self.assertEqual(self.query("SELECT id,pounds,category FROM sale ORDER BY id"),
                         [(key(1),125,"A"),(key(4),400,"B"),(key(7),55,"B")])
        self.assertEqual(self.query("SELECT delta FROM journal WHERE edition='2026-09' ORDER BY position"),
                         [(25,),(-200,),(-400,),(400,),(0,),(0,),(55,)])
        self.assertNotIn(b"private,address", self.db.read_bytes())
        again = self.run_edition(self.update, [self.root / "must-never-run"])
        self.assertTrue(again["replay"])
        self.assertEqual(self.query("SELECT COUNT(*) FROM journal"), [(10,)])
        self.assertEqual(self.query("SELECT digest FROM revision ORDER BY edition"),
                         [(self.start[1]["sha256"],),(self.update[1]["sha256"],)])

    def test_native(self):
        self.check_corrections([self.binary])

    def test_vm(self):
        self.check_corrections([CLI, "run", "--vm", "--level", "3", ROOT/"main.prpl", "--"])

    def test_pin(self):
        official = json.loads(replay.PIN.read_text())
        self.assertIn("© Crown copyright and database right 2021", official["attribution"])
        self.assertEqual(official["license"], "https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/")
        self.assertEqual(sum(pair[0] for pair in official["totals"].values()), 95542)
        path, pin = self.start
        path.write_bytes(path.read_bytes().replace(b"100", b"109"))
        with self.assertRaisesRegex(ValueError, "different edition digest"):
            self.run_edition(self.start)
        self.assertFalse(self.db.exists())
        path.write_bytes(path.read_bytes() + b"x")
        with self.assertRaisesRegex(ValueError, "edition size"):
            self.run_edition((path,pin))

    def test_rollback(self):
        self.run_edition(self.start)
        bad = [sys.executable, "-c", "print('1 replace 25'); print('2 remove -222')"]
        with self.assertRaisesRegex(ValueError, "disagrees at row 2"):
            self.run_edition(self.update, bad)
        self.assertEqual(self.query("SELECT pounds FROM sale ORDER BY id"), [(100,),(200,),(400,)])
        self.assertEqual(self.query("SELECT COUNT(*) FROM revision"), [(1,)])
        self.assertEqual(self.run_edition(self.update)["closing"], (3,580))

    def test_duplicate_and_category(self):
        self.run_edition(self.start)
        alternative = self.root / "other"
        alternative.mkdir()
        other = edition(alternative, "2026-09", [(1,10,"A","A"),(2,20,"A","C")],
                        {"A":[1,10],"C":[1,20],"D":[0,0]})
        report = self.run_edition(other)
        self.assertEqual(report["actions"], {"duplicate-id":1,"category-mismatch":1})
        self.assertEqual(report["net"], 0)
        with self.assertRaisesRegex(ValueError, "different input"):
            self.run_edition(self.update)


if __name__ == "__main__":
    unittest.main()

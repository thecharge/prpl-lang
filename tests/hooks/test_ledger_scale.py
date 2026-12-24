"""Validate generated PRPL posting batches against Decimal, DuckDB and checked C."""
from contextlib import closing
from decimal import Decimal
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

import duckdb

CLI = Path(sys.argv.pop(1)).resolve()
ROOT = Path(__file__).resolve().parents[2] / "examples/finance_ledger/scale"
sys.path.insert(0, str(ROOT))
import run

CENT = Decimal(".01")


def decimal_truth(seed, mixed, start=0, stop=400):
    accounts = [[Decimal(0)]*3 for _ in range(16)]
    postings = {}
    counts = [0]*5
    for first in range(start,stop,100):
        for slot in range(100):
            key = first+slot
            gross = 100+(key*7919+seed)%99991
            if mixed and slot >= 90:
                key = first+[2,89,92,93,5,21,1,3,44,80][slot-90]
                original = postings.get(key)
                if slot in (90,91):
                    if original is None:
                        raise ValueError("missing prior payment")
                    counts[1] += 1
                    continue
                if slot in (92,93):
                    counts[2] += 1
                    continue
                if slot in (94,95):
                    del postings[key]
                    counts[3] += 1
                    continue
                gross = original+37
                counts[4] += 1
            else:
                counts[0] += 1
            postings[key] = gross
    for key,cents in postings.items():
        gross = Decimal(cents)*CENT
        fee = Decimal(cents%97+1)*CENT
        row = accounts[key%16]
        row[0] += gross-fee
        row[1] += fee
        row[2] -= gross
    return counts+[int(n/CENT) for row in accounts for n in row]


def sql_truth(seed, mixed, stop):
    sql = """
        WITH ids AS (
          SELECT i, i%100 AS slot FROM range(?) t(i)
        ), posted AS (
          SELECT i, (i*7919+?)%99991+100+
              CASE WHEN ? AND slot IN (1,3,44,80) THEN 37 ELSE 0 END AS amount
          FROM ids WHERE NOT ? OR (slot < 90 AND slot NOT IN (5,21))
        ), amounts AS (
          SELECT i%16 AS account, amount * 0.01::DECIMAL(3,2) AS gross,
                 (1 + amount%97) * 0.01::DECIMAL(3,2) AS fee FROM posted
        )
        SELECT account, SUM(gross-fee), SUM(fee), -SUM(gross) FROM amounts
        GROUP BY account ORDER BY account
    """
    with duckdb.connect(":memory:") as db:
        db.execute("SET threads=1")
        rows = db.execute(sql, [stop,seed,mixed,mixed]).fetchall()
    if any(not isinstance(n, Decimal) for row in rows for n in row[1:]):
        raise TypeError("inexact account type")
    return [int(n/CENT) for row in rows for n in row[1:]]


class Scale(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.work = Path(temp.name)
        cls.worker = cls.work / "prpl-scale"
        cls.truth = cls.work / "truth"
        subprocess.run(["gcc","-O3","-std=c11","-Werror","-Wall","-Wextra",ROOT/"truth.c","-o",cls.truth],check=True)
        subprocess.run([CLI,"build","--optimize","--tree-shake","--level","3","main.prpl","-o",cls.worker],
                       check=True,cwd=ROOT)

    def test_checked_amounts(self):
        for mode in ("mixed","unique"):
            for seed in (0,1729,2147483647):
                for start in (0,1_999_999_600):
                    args = list(map(str,[start,start+400,seed,mode]))
                    answers = decimal_truth(seed, mode=="mixed", start, start+400)
                    for cmd in ([self.truth],[self.worker],[CLI,"run","--vm","--level","3","main.prpl","--"]):
                        out = subprocess.check_output([*cmd,*args], cwd=ROOT)
                        self.assertEqual(run.decode(out,start,start+400),answers)

    def test_decimal_sql(self):
        for mode in ("mixed","unique"):
            raw = subprocess.check_output([self.worker,"0","1000000","1729",mode])
            self.assertEqual(run.decode(raw,0,1000000)[5:],sql_truth(1729,mode=="mixed",1_000_000))

    def test_invalid_ranges(self):
        for args in [(-100,100,0,"mixed"),(0,2000000100,0,"mixed"),(50,100,0,"mixed"),
                     (0,100,-1,"mixed"),(0,100,0,"other")]:
            result = subprocess.run([self.worker,*map(str,args)],capture_output=True)
            self.assertNotEqual(result.returncode,0)
            self.assertEqual(result.stdout,b"")

    def test_recovery(self):
        path = self.work/"failed.db"
        raw = subprocess.check_output([sys.executable,"-B",ROOT/"restart.py",self.worker,self.truth,path,"4000"])
        recovered = json.loads(raw)
        self.assertEqual(recovered["resumed_at"],3000)
        spec = dict(events=4000,batch=1000,seed=1729,mode="mixed",budget_mib=64)
        with closing(sqlite3.connect(self.work/"reference.db")) as db:
            clean = run.execute(db,spec,self.worker,self.truth)
            self.assertEqual(clean["sha256"],recovered["sha256"])
            self.assertEqual(clean["totals"],recovered["totals"])
            with self.assertRaisesRegex(ValueError,"specification changed"):
                run.execute(db,dict(spec,seed=1730),self.worker,self.truth)
            with db:
                db.execute("UPDATE job SET cursor=2000")
            with self.assertRaisesRegex(ValueError,"cursor disagrees"):
                run.execute(db,spec,self.worker,self.truth)

    def test_sanitized(self):
        source, binary = self.work/"worker.c", self.work/"sanitized"
        subprocess.run([CLI,"build","--emit-c","--level","3","main.prpl","-o",source],check=True,cwd=ROOT)
        subprocess.run(["gcc","-O1","-fsanitize=address,undefined","-fno-sanitize-recover=all",
                        "-no-pie",source,"-lm","-pthread","-o",binary],check=True)
        raw = subprocess.check_output([binary,"1999999600","2000000000","1729","mixed"])
        self.assertEqual(run.decode(raw,1999999600,2000000000),decimal_truth(1729,True,1999999600,2000000000))


if __name__ == "__main__":
    unittest.main()

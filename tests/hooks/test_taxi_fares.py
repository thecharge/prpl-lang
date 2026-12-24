"""Cross-check every fare category and pickup hour using independent DuckDB decimal SQL."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import duckdb

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT/"examples/finance_ledger/taxi"
PINS = json.loads((SRC/"partitions.json").read_text())
CLI = Path(sys.argv.pop(1)).resolve()
DATA = Path(sys.argv.pop(1)).resolve()
PROJECTION = Path(sys.argv.pop(1)).resolve()
AMOUNTS = "fare_amount extra mta_tax tip_amount tolls_amount improvement_surcharge congestion_surcharge Airport_fee"


def query(path, pin):
    fields = AMOUNTS.split()
    if pin["schema"] == "yellow-20-cbd":
        fields.append("cbd_congestion_fee")
    due = " + ".join(f"{key}::DECIMAL(20,2)" for key in fields)
    sql = f"""
        WITH rows AS (
            SELECT floor(epoch(tpep_pickup_datetime)/3600)::BIGINT AS h,
                   total_amount::DECIMAL(20,2) AS total, {due} AS due
            FROM read_parquet(?)
        )
        SELECT count(*), sum(total), countif(total<0), countif(due IS NULL),
               countif(total<due),countif(total>due),countif(total=due),
               sum(total-due),countif(h<? OR h>=?) FROM rows
    """
    times = """
        SELECT floor(epoch(tpep_pickup_datetime)/3600)::BIGINT AS h, count(*),
               countif(PULocationID=132), countif(PULocationID=138), countif(PULocationID=161)
        FROM read_parquet(?) GROUP BY h
    """
    with duckdb.connect(":memory:") as db:
        raw = list(db.execute(sql, [str(path),pin["start"],pin["end"]]).fetchone())
        hours = {h:(n,x,y,z) for h,n,x,y,z in db.execute(times,[str(path)]).fetchall()}
    for column in (1,7):
        raw[column] = int(raw[column]*100)
    lines = ["fares " + " ".join(map(str,[pin["start"],*raw]))]
    for h in range(pin["start"],pin["end"]):
        lines.append(f"hour {h} " + " ".join(map(str,hours[h])) if h in hours else f"missing {h}")
    return lines


class Taxi(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)

    def test_partitions(self):
        lines, paths = [], []
        for pin in PINS:
            path = DATA / pin["url"].split("/")[-1]
            self.assertEqual(sha256(path.read_bytes()).hexdigest(),pin["sha256"])
            expected = query(path,pin)
            self.assertEqual(int(expected[0].split()[2]),pin["rows"])
            print(expected[0],flush=True)
            lines.extend(expected)
            paths.append(PROJECTION / (pin["month"]+".psv"))
        actual = subprocess.check_output(["prlimit","--as=33554432","--",DATA/"fares",*paths],text=True,timeout=240)
        self.assertEqual(actual.splitlines(),lines)
        print("hourly file SHA-256",sha256(actual.encode()).hexdigest())

    def test_rotation(self):
        projection = Path(os.environ.get("CARGO_TARGET_DIR", ROOT/"target"))/"debug/examples/yellow_taxi"
        out = self.work/"must-not-exist"
        for pin in PINS:
            dest = self.work/pin["url"].split("/")[-1]
            result = subprocess.run([projection,self.work,out],capture_output=True)
            self.assertNotEqual(result.returncode,0)
            self.assertFalse(out.exists())
            dest.symlink_to(DATA/dest.name)
        other = self.work/"repeated"
        other.mkdir()
        for pin in PINS:
            (other/pin["url"].split("/")[-1]).symlink_to(DATA/PINS[0]["url"].split("/")[-1])
        result = subprocess.run([projection,other,out],capture_output=True)
        self.assertNotEqual(result.returncode,0)
        self.assertIn(b"pinned edition",result.stderr)
        self.assertFalse(out.exists())

    def test_gap_and_zero(self):
        dec,jan = self.work/"dec",self.work/"jan"
        dec.write_text("481392|132|725|500|50|25|50|0|100|0|0\n481393|138|725|500|50|25|50|0|100|?|?\n"
                       "481393|161|1|0|0|0|0|0|0|0|0\n")
        jan.write_text("482136|132|800|500|50|25|50|0|100|0|0|75\n")
        for cmd in ([DATA/"fares"],[CLI,"run","--level","3","--vm",SRC/"main.prpl","--"]):
            error = subprocess.run([*cmd,jan,dec],text=True,capture_output=True)
            self.assertNotEqual(error.returncode,0)
            self.assertIn("Wrong fare schema",error.stderr)
            lines = subprocess.check_output([*cmd,dec,jan],text=True).splitlines()
            self.assertEqual(lines[:4],["fares 481392 3 1451 0 1 0 1 1 1 0","hour 481392 1 1 0 0",
                                        "hour 481393 2 0 1 1","missing 481394"])
            self.assertEqual(lines[745:747], ["fares 482136 1 800 0 0 0 0 1 0 0","hour 482136 1 1 0 0"])


if __name__ == "__main__":
    unittest.main()

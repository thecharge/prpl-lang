"""Audit generated checkpoints before exporting measurements for the local site."""
from contextlib import closing
import csv
import json
from pathlib import Path
import sqlite3
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT / "examples/finance_ledger/scale"))
import run

JOBS = ["mixed1000000-64","mixed10000000-64","mixed100000000-64","mixed1000000000-64",
        "restart","unique1000000000-64","mixed2000000000-64"]


def audit(work, job, writer):
    path = work / (job+".db")
    with closing(sqlite3.connect(path.resolve().as_uri()+"?mode=ro",uri=True)) as db:
        cursor, actual, journal = run.snapshot(db)
        spec = json.loads(db.execute("SELECT specification FROM job").fetchone()[0])
        if cursor != spec["events"] or actual != spec["expected"]:
            raise ValueError(f"{job} unfinished")
        if run.digest((run.ROOT/"main.prpl").read_bytes()) != spec["generator"]:
            raise ValueError("generator changed")
        if run.digest((work/"scale").read_bytes()) != spec["worker"]:
            raise ValueError("compiler output changed")
        for first,end,body,*stats in db.execute("SELECT * FROM journal ORDER BY start"):
            if run.expected(work/"oracle",first,end,spec) != json.loads(body):
                raise ValueError("reference mismatch")
            writer.writerow([job,first,end,*stats,run.digest(body.encode())])
        elapsed,peak = db.execute("SELECT SUM(elapsed_ns),MAX(rss_kib) FROM journal").fetchone()
        return dict(**spec,sha256=journal,worker_ns=elapsed,peak_kib=peak,db_bytes=path.stat().st_size)


def main(work, dest):
    dest.mkdir(exist_ok=True,parents=True)
    with (dest/"batches.csv").open("x",newline="") as out:
        writer = csv.writer(out,lineterminator="\n")
        writer.writerow("job first stop worker_ns user_s system_s rss_kib input_blocks output_blocks postings_sha256".split())
        jobs = {job:audit(work,job,writer) for job in JOBS}
    if jobs["restart"]["sha256"] != jobs["mixed1000000000-64"]["sha256"]:
        raise ValueError("restart changed journal")
    (dest/"pairs.csv").write_text((work/"pairs.csv").read_text())
    hashes = {name:run.digest((work/name).read_bytes()) for name in ["default","scale","oracle"]}
    receipts = {name:run.digest((dest/name).read_bytes()) for name in ["pairs.csv","batches.csv"]}
    report = dict(jobs=jobs,binaries=hashes,files=receipts)
    (dest/"runs.json").write_text(json.dumps(report,indent=2,sort_keys=True)+"\n")


if __name__ == "__main__":
    main(Path(sys.argv[1]),Path(sys.argv[2]))

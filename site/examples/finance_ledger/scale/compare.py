"""Randomized paired comparisons with a fresh synchronous journal for each worker."""
import argparse
from contextlib import closing
import csv
import json
from pathlib import Path
import random
import resource
import sqlite3
import tempfile
import time

import run


def trial(worker, name, reference, spec, work):
    with tempfile.TemporaryDirectory(dir=work) as folder:
        path = Path(folder)/"trial.db"
        with closing(sqlite3.connect(path)) as db:
            db.execute("PRAGMA journal_mode=DELETE")
            db.execute("PRAGMA synchronous=FULL")
            db.executescript(run.SCHEMA)
            with db:
                db.execute("INSERT INTO job VALUES (1,?,0)", (json.dumps(spec,sort_keys=True),))
            before = resource.getrusage(resource.RUSAGE_SELF)
            start = time.monotonic_ns()
            values, stats = run.measured(worker, 0, spec["events"], spec)
            if values != reference:
                raise ValueError(f"{name} disagrees with checked reference")
            posted = time.monotonic_ns()
            run.checkpoint(db,0,spec["events"],values,stats,None)
            end = time.monotonic_ns()
            after = resource.getrusage(resource.RUSAGE_SELF)
            cursor, answers, journal = run.snapshot(db)
            if cursor != spec["events"] or answers != reference:
                raise ValueError("durable journal mismatch")
            return dict(worker=name, worker_ns=stats[0], commit_ns=end-posted, elapsed_ns=end-start,
                        user_s=stats[1], system_s=stats[2], rss_kib=stats[3], input_blocks=stats[4],
                        output_blocks=stats[5], controller_blocks=after.ru_oublock-before.ru_oublock,
                        db_bytes=path.stat().st_size, spill_bytes=0, sha256=journal)


def samples(root, directory):
    rng = random.Random(1729)
    spec = dict(seed=1729,mode="mixed",events=1_000_000)
    reference = run.expected(root/"oracle",0,spec["events"],spec)
    for pair in range(1,11):
        for limit in rng.sample([64,128,256],3):
            spec["budget_mib"] = limit
            for order,name in enumerate(rng.sample(["default","scale"],2)):
                row = trial(root/name,name,reference,spec,directory)
                yield dict(pair=pair,order=order,**spec,**row)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries",type=Path)
    parser.add_argument("output",type=Path)
    args = parser.parse_args()
    with args.output.open("x",newline="") as out:
        writer = None
        for row in samples(args.binaries,args.output.parent):
            if writer is None:
                writer = csv.DictWriter(out,fieldnames=row)
                writer.writeheader()
            writer.writerow(row)
            out.flush()

"""Interrupt only a disposable generated journal in a child process."""
from contextlib import closing
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import json

import run


def fail(phase, end):
    if phase == sys.argv[5] and end == int(sys.argv[6]):
        os._exit(79)


def crash(worker, truth, path, spec, phase, stop, cursor):
    proc = subprocess.run([sys.executable, "-B", __file__, worker, truth, path,
                           str(spec["events"]), phase, str(stop)])
    if proc.returncode != 79:
        raise RuntimeError("child did not reach the interruption")
    with closing(sqlite3.connect(path)) as db:
        if run.snapshot(db)[0] != cursor:
            raise RuntimeError("wrong restart cursor")
        if db.execute("PRAGMA integrity_check").fetchone() != ("ok",):
            raise RuntimeError("damaged journal")


def main():
    worker, truth, path = map(Path, sys.argv[1:4])
    total = int(sys.argv[4])
    batch = min(10_000_000, total // 4)
    spec = dict(events=total, seed=1729, batch=batch, mode="mixed", budget_mib=64)
    if len(sys.argv) == 7:
        with closing(sqlite3.connect(path)) as db:
            run.execute(db, spec, worker, truth, fail)
        raise RuntimeError("missing interruption")
    if len(sys.argv) != 5 or path.exists() or batch % 100:
        raise ValueError("use a new journal and a multiple of 400 events")
    crash(worker, truth, path, spec, "before", 2*batch, batch)
    crash(worker, truth, path, spec, "after", 3*batch, 3*batch)
    with closing(sqlite3.connect(path)) as db:
        print(json.dumps(run.execute(db, spec, worker, truth), sort_keys=True))


if __name__ == "__main__":
    main()

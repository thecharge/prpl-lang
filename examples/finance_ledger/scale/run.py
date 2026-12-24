"""Run a deterministic generated journal in bounded PRPL processes on Linux."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent
SCHEMA = """
CREATE TABLE IF NOT EXISTS job (
    id INTEGER PRIMARY KEY CHECK(id=1), specification TEXT NOT NULL, cursor INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS journal (
    start INTEGER PRIMARY KEY, stop INTEGER UNIQUE NOT NULL, postings TEXT NOT NULL,
    elapsed_ns INTEGER NOT NULL, user_s REAL, system_s REAL, rss_kib INTEGER,
    read_blocks INTEGER, written_blocks INTEGER
);
"""


def digest(data):
    return hashlib.sha256(data).hexdigest()


def decode(raw, first, end):
    rows = [list(map(int, line.split())) for line in raw.splitlines()]
    header, *accounts = rows
    if len(header) != 7 or header[:2] != [first, end] or sum(header[2:]) != end-first:
        raise ValueError("unexpected cursor or event count")
    if len(accounts) != 16 or any(len(r) != 4 or r[0] != i or sum(r[1:]) for i,r in enumerate(accounts)):
        raise ValueError("unbalanced journal")
    return header[2:] + [v for row in accounts for v in row[1:]]


def command(path, first, end, spec):
    return [path.resolve(), str(first), str(end), str(spec["seed"]), spec["mode"]]


def expected(truth, first, end, spec):
    return decode(subprocess.check_output(command(truth, first, end, spec)), first, end)


def measured(worker, first, end, spec):
    with tempfile.TemporaryDirectory() as work:
        metrics = Path(work) / "usage"
        limit = spec["budget_mib"] * (1 << 20)
        wrapper = ["/usr/bin/time", "-o", metrics, "-f", "%U %S %M %I %O", "prlimit", f"--as={limit}", "--"]
        begin = time.monotonic_ns()
        raw = subprocess.check_output(wrapper + command(worker, first, end, spec), timeout=90)
        elapsed = time.monotonic_ns() - begin
        user, system, rss, reads, writes = metrics.read_text().split()
        if int(rss) * 1024 > limit:
            raise ValueError("worker resident budget exceeded")
        stats = (elapsed, float(user), float(system), int(rss), int(reads), int(writes))
        return decode(raw, first, end), stats


def snapshot(db):
    result = [0]*53
    cursor = 0
    chain = hashlib.sha256()
    for start, end, body in db.execute("SELECT start,stop,postings FROM journal ORDER BY start"):
        if start != cursor or end <= start:
            raise ValueError("missing or reordered batch")
        cursor = end
        chain.update(f"{start} {end} {body}\n".encode())
        result = [a+b for a,b in zip(result, json.loads(body), strict=True)]
    if cursor != db.execute("SELECT cursor FROM job").fetchone()[0]:
        raise ValueError("cursor disagrees with journal")
    return cursor, result, chain.hexdigest()


def checkpoint(db, first, end, delta, stats, interrupt):
    with db:
        updated = db.execute("UPDATE job SET cursor=? WHERE cursor=?", (end, first))
        if updated.rowcount != 1:
            raise ValueError("another worker advanced the cursor")
        db.execute("INSERT INTO journal VALUES (?,?,?,?,?,?,?,?,?)", (first, end, json.dumps(delta), *stats))
        if interrupt:
            interrupt("before", end)
    if interrupt:
        interrupt("after", end)


def execute(db, spec, worker, truth, interrupt=None):
    spec = dict(spec, worker=digest(worker.read_bytes()), oracle=digest(truth.read_bytes()),
                generator=digest((ROOT/"main.prpl").read_bytes()))
    stop, batch = spec["events"], spec["batch"]
    if not (0 < stop <= 2_000_000_000 and 0 < batch <= 10_000_000 and stop%100 == batch%100 == 0):
        raise ValueError("invalid batch or range")
    reference = expected(truth, 0, stop, spec)
    spec["expected"] = reference
    encoded = json.dumps(spec, sort_keys=True)
    db.execute("PRAGMA synchronous=FULL")
    db.executescript(SCHEMA)
    with db:
        db.execute("INSERT OR IGNORE INTO job VALUES (1,?,0)", (encoded,))
    if db.execute("SELECT specification FROM job").fetchone()[0] != encoded:
        raise ValueError("job specification changed")
    first, opening, _ = snapshot(db)
    if first and opening != expected(truth, 0, first, spec):
        raise ValueError("checkpoint disagrees with reference")
    for start in range(first, stop, batch):
        end = min(start+batch,stop)
        oracle = expected(truth, start, end, spec)
        delta, stats = measured(worker, start, end, spec)
        if delta != oracle:
            raise ValueError(f"mismatch in batch starting at {start}")
        checkpoint(db, start, end, delta, stats, interrupt)
    cursor, actual, journal = snapshot(db)
    if cursor != stop or actual != reference:
        raise ValueError("closing journal disagrees with reference")
    timing = db.execute("SELECT SUM(elapsed_ns),MAX(rss_kib),SUM(read_blocks),SUM(written_blocks) FROM journal").fetchone()
    return dict(events=cursor, resumed_at=first, mode=spec["mode"], seed=spec["seed"],
                counts=actual[:5], sha256=journal, totals=digest(json.dumps(actual).encode()),
                worker_ns=timing[0], peak_kib=timing[1], reads=timing[2], writes=timing[3],
                budget_mib=spec["budget_mib"], batch=batch)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("worker", type=Path)
    parser.add_argument("truth", type=Path)
    parser.add_argument("database", type=Path)
    parser.add_argument("events", type=int)
    parser.add_argument("--batch", type=int, default=10_000_000)
    parser.add_argument("--seed", type=int, default=1729)
    parser.add_argument("--mode", choices=["mixed","unique"], default="mixed")
    parser.add_argument("--budget", type=int, choices=[64,128,256], default=64)
    args = parser.parse_args()
    spec = dict(events=args.events,batch=args.batch,seed=args.seed,mode=args.mode,budget_mib=args.budget)
    with closing(sqlite3.connect(args.database)) as db:
        print(json.dumps(execute(db, spec, args.worker, args.truth), sort_keys=True))


if __name__ == "__main__":
    main()

"""Verify the edition before projecting it. Apply PRPL's decisions in one SQLite transaction."""
import argparse
from collections import Counter
import csv
from datetime import datetime
import hashlib
import io
import json
from pathlib import Path
import sqlite3
import subprocess
import tempfile
from uuid import UUID

PIN = Path(__file__).with_name("october.json")
SCHEMA = """
CREATE TABLE IF NOT EXISTS revision (
    edition TEXT PRIMARY KEY, digest TEXT UNIQUE NOT NULL, manifest TEXT NOT NULL, report TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sale (
    id TEXT PRIMARY KEY, day TEXT NOT NULL, pounds INTEGER NOT NULL, category TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS journal (
    edition TEXT NOT NULL, position INTEGER NOT NULL, id TEXT NOT NULL, day TEXT NOT NULL,
    pounds INTEGER NOT NULL, category TEXT NOT NULL, status TEXT NOT NULL,
    prior INTEGER NOT NULL, old_category TEXT NOT NULL, action TEXT NOT NULL, delta INTEGER NOT NULL,
    PRIMARY KEY (edition, position), UNIQUE (edition, id)
);
"""


def project(line, index):
    if len(line) != 16:
        raise ValueError(f"invalid column count at row {index}")
    key, price, when = line[:3]
    category, status = line[-2:]
    try:
        valid_id = "{" + str(UUID(key)).upper() + "}" == key
        day = datetime.strptime(when, "%Y-%m-%d %H:%M").date().isoformat()
        amount = int(price)
    except ValueError:
        raise ValueError(f"invalid sale at row {index}") from None
    if not valid_id or not 1 <= amount <= 10**12 or str(amount) != price:
        raise ValueError(f"invalid ID or price at row {index}")
    if category not in ("A", "B") or status not in ("A", "C", "D"):
        raise ValueError(f"invalid sales code at row {index}")
    return key, day, amount, category, status


def prepare(db, source, pin, joined):
    counts, totals = Counter(), Counter()
    seen = set()
    with joined.open("w", encoding="ascii", newline="\n") as out:
        for index, row in enumerate(csv.reader(source, strict=True), 1):
            key, day, price, category, status = project(row, index)
            if key in seen or index > 1_000_000:
                raise ValueError(f"duplicate ID or oversized edition at row {index}")
            seen.add(key)
            counts[status] += 1
            totals[status] += price
            prior = db.execute("SELECT pounds,category FROM sale WHERE id=?", (key,)).fetchone()
            original, old = prior or (0, "-")
            print(key, day, price, category, status, original, old, file=out, sep="|")
    raw = {s: [counts[s], totals[s]] for s in "ACD"}
    if not seen or raw != pin["totals"]:
        raise ValueError("unexpected record counts or prices")
    return raw


def verify_action(status, price, category, prior, old, action):
    if status == "A":
        expected = "duplicate-id" if prior else "add"
    elif not prior:
        expected = "missing-id"
    elif category != old:
        expected = "category-mismatch"
    else:
        expected = "replace" if status == "C" else "remove"
    if expected != action:
        raise ValueError("incorrect posting action")
    if action in ("add", "replace"):
        return price - prior
    return -prior if action == "remove" else 0


def post(db, revision, index, line, result):
    key, day, amount, category, status, original, old = line.rstrip().split("|")
    position, action, change = result.split()
    price, prior, delta = int(amount), int(original), int(change)
    if int(position) != index or delta != verify_action(status, price, category, prior, old, action):
        raise ValueError(f"posting disagrees at row {index}")
    if action == "remove":
        db.execute("DELETE FROM sale WHERE id=?", (key,))
    elif action in ("add", "replace"):
        db.execute("INSERT OR REPLACE INTO sale VALUES (?,?,?,?)", (key, day, price, category))
    db.execute("INSERT INTO journal VALUES (?,?,?,?,?,?,?,?,?,?,?)",
               (revision, index, key, day, price, category, status, prior, old, action, delta))
    return action, delta


def apply(db, edition, raw, joined, decisions):
    actions = Counter()
    net = 0
    with joined.open(encoding="ascii") as rows, decisions.open(encoding="ascii") as output:
        for index, line in enumerate(rows, 1):
            action, delta = post(db, edition, index, line, output.readline())
            actions[action] += 1
            net += delta
        expected = ["summary", *(str(n) for code in "ACD" for n in raw[code]), str(net)]
        if output.readline().split() != expected or output.read(1):
            raise ValueError("summary disagrees")
    return actions, net


def balance(db):
    return db.execute("SELECT COUNT(*),COALESCE(SUM(pounds),0) FROM sale").fetchone()


def reconcile(db, pin, data, engine):
    edition, digest = pin["edition"], pin["sha256"]
    prior = db.execute("SELECT digest,report FROM revision WHERE edition=?", (edition,)).fetchone()
    if prior:
        if prior[0] != digest:
            raise ValueError("different input for a committed revision")
        return dict(json.loads(prior[1]), replay=True)
    latest = db.execute("SELECT MAX(edition) FROM revision").fetchone()[0]
    if latest and edition <= latest:
        raise ValueError("out of order revision")
    opening = balance(db)
    with tempfile.TemporaryDirectory() as work:
        joined, decisions = Path(work) / "joined", Path(work) / "decisions"
        source = io.TextIOWrapper(io.BytesIO(data), encoding="utf-8-sig", newline="")
        raw = prepare(db, source, pin, joined)
        with decisions.open("wb") as out:
            subprocess.run([*engine, joined], stdout=out, check=True, timeout=180)
        actions, net = apply(db, edition, raw, joined, decisions)
    closing = balance(db)
    if closing != (opening[0] + actions["add"] - actions["remove"], opening[1] + net):
        raise ValueError("closing balance disagrees")
    report = dict(edition=edition, sha256=digest, raw=raw, actions=actions, net=net,
                  opening=opening, closing=closing, replay=False)
    db.execute("INSERT INTO revision VALUES (?,?,?,?)",
               (edition, digest, json.dumps(pin), json.dumps(report)))
    return report


def replay(source, database, pin, engine):
    if source.stat().st_size != pin["bytes"]:
        raise ValueError("unexpected edition size")
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != pin["sha256"]:
        raise ValueError("different edition digest")
    db = sqlite3.connect(database)
    try:
        db.execute("PRAGMA synchronous=FULL")
        db.executescript(SCHEMA)
        with db:
            db.execute("BEGIN IMMEDIATE")
            return reconcile(db, pin, data, engine)
    finally:
        db.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("database", type=Path)
    parser.add_argument("program", type=Path)
    args = parser.parse_args()
    result = replay(args.source, args.database, json.loads(PIN.read_text()), [args.program.resolve()])
    print(json.dumps(result, sort_keys=True))

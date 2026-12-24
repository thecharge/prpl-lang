"""Paired station runs, with only the regex storage and lookup implementation exchanged."""
from hashlib import sha256
import json
import os
from pathlib import Path
import random
from statistics import median
import subprocess
import sys
import time

from compare import BASELINE, EXECUTOR, RELEASE, digest, identity, output

STATIONS = "6850facfa410314481dd6da8c85b61dd0c13effceb5b6287764a6a039ad10486"
EXPECTED = "a4438684c4d0c405cb9190618d4b547c29e9be66dead5a0027003f4ebffd030a"


def build(work, compiler):
    for name in ("main.prpl", "pkg.toml", "log.csv"):
        text = output("git", "show", f"{RELEASE}:examples/etl_1brc/{name}")
        # The current reader returns Data and the original passes that value to csv.parse.
        text = text.replace("fn selected_logs(raw: text)", "fn selected_logs(raw: Data)")
        (work / name).write_text(text)
    app = work / "candidate.c"
    output(compiler, "build", "--emit-c", work / "main.prpl", "-o", app)
    source = app.read_text()
    old = output("git", "show", f"{RELEASE}:{EXECUTOR}")
    new = EXECUTOR.read_text()
    if sha256(old.encode()).hexdigest() != BASELINE or source.count(new) != 1:
        raise ValueError("Unexpected executor")
    if "int64_t workers = 8;" not in source or "prpl_cap_submit(&_capw" not in source:
        raise ValueError("Missing eight-lane dispatch")
    begin = new.index("/* Match scratch stays local")
    end = "static prpl_val_t pv_std_regex_mem("
    if not old.startswith(new[:begin]) or old[old.index(end):] != new[new.index(end):]:
        raise ValueError("Unrelated changes")
    (work / "alpha7.c").write_text(source.replace(new, old))
    for label in ["alpha7", "candidate"]:
        output("cc", "-O3", "-std=c11", work / (label + ".c"), "-lm", "-pthread", "-o", work / label)


def trial(work, stations, label, pair):
    record = work / "memory"
    env = dict(os.environ, PRPL_THREADS="8", PRPL_TRACE_WORKERS="0")
    start = time.perf_counter()
    actual = subprocess.check_output(["/usr/bin/time", "-f", "%M", "-o", record, work / label,
                                      stations, work / "log.csv"], env=env, timeout=240)
    seconds = time.perf_counter() - start
    if sha256(actual).hexdigest() != EXPECTED:
        raise ValueError("Station result changed")
    result = dict(pair=pair, implementation=label, seconds=seconds, peak_kib=int(record.read_text()))
    print(result, flush=True)
    return result


def main(compiler, stations, work):
    if digest(stations) != STATIONS:
        raise ValueError("Different station data")
    build(work, compiler)
    data = {p: digest(work / p) for p in ("main.prpl", "pkg.toml", "log.csv", "candidate.c", "alpha7.c")}
    data.update(stations=STATIONS, baseline=BASELINE, script=digest(Path(__file__)))
    report = identity(compiler, data)
    report.update(rows=10000000, lanes=8, expected=EXPECTED, samples=[], seed=810)
    rng = random.Random(report["seed"])
    for pair in range(10):
        for label in rng.sample(["alpha7", "candidate"], 2):
            report["samples"].append(trial(work, stations, label, pair))
            (work / "etl.json").write_text(json.dumps(report, indent=2) + "\n")
    for label in ("alpha7", "candidate"):
        for key in ("seconds", "peak_kib"):
            values = [r[key] for r in report["samples"] if r["implementation"] == label]
            print(label, key, min(values), median(values), max(values))


if __name__ == "__main__":
    main(*(Path(p).resolve() for p in sys.argv[1:]))

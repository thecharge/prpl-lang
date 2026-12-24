"""Verify every reply before comparing live samples with post-batch Linux memory."""
from collections import Counter
import csv
import json
from pathlib import Path
import sys

from verify import HERE, digest, load, require, sources, verify_batch


def read(folder, name):
    with (folder/name).open() as stream:
        return [list(map(int, row)) for row in csv.reader(stream)]


def check_mapping(rss, anon, dirty, fds):
    # Private dirty pages can also belong to a file-backed mapping.
    require(0 < anon <= rss and 0 < dirty <= rss and fds > 0, "missing mapping statistics")


def check_run(folder, rounds):
    samples = read(folder, "rss.csv")
    rollup = read(folder, "rollup.csv")
    require(len(rollup) == rounds+1, "wrong sample count")
    visits = [Counter(map(int, (folder/f"{name}.log").read_text().splitlines())) for name in ("primary", "backup")]
    schedule = [(1000000, 100, 10000), *((i*10000, 50, 10000) for i in range(rounds))]
    verified = []
    end = 0
    for plan, (base, at, rss, anon, dirty, fds) in zip(schedule, rollup, strict=True):
        batch = json.loads(load(folder, f"{base}.json"))
        require(base == plan[0] and end < batch["Begin"] < batch["End"] < at, "wrong measurement interval")
        check_mapping(rss, anon, dirty, fds)
        end = at
        verified.append(verify_batch(batch, plan, visits, samples))
    require(not any(visits), "unrequested upstream arrival")
    return dict(batches=verified, post_batch=rollup, live=samples,
                hashes={p.name: digest(p) for p in sorted(folder.iterdir()) if p.is_file()})


def plateau(result):
    tail = result["post_batch"][-20:]
    require(len({tuple(row[2:]) for row in tail}) == 1, "resident pages or descriptors still changing")
    require(max(kib for _, kib in result["live"]) < 32768, "live RSS")
    require(len({row["live_median_kib"] for row in result["batches"][-6:]}) == 1, "live medians")


def main():
    directory, binary = map(Path, sys.argv[1:3])
    rounds = int(sys.argv[3])
    require(20 <= rounds <= 100, "rounds")
    runs = {n: check_run(directory/n, rounds) for n in ("4", "8")}
    extra = {name: digest(HERE/name) for name in ("soak.py", "soak_test.go", "soak.sh")}
    report = dict(sources=sources(), test_files=extra, harness=digest(directory/"soak"),
                  binary=digest(binary), runs=runs)
    with (directory/"soak.json").open("x") as stream:
        json.dump(report, stream, separators=(",", ":"))
        stream.write("\n")
    for workers, result in runs.items():
        print(workers, "workers, final snapshot", result["post_batch"][-1], "replies", (rounds+1)*10000)
        plateau(result)


if __name__ == "__main__":
    main()

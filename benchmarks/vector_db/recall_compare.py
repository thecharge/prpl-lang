"""Compare paired recall diagnostics against the official per-query neighbor IDs."""

from collections import Counter
from pathlib import Path
import sys

import orjson


def validate(record, query, truth):
    if record["query"] != query:
        raise ValueError("Mismatched query order")
    stages = ("unvisited", "outside_beam", "outside_shortlist", "rerank", "hits")
    points = [point for stage in stages for point in record[stage]]
    if len(points) != 10 or len(truth) != 10 or set(points) != truth:
        raise ValueError("Incomplete or overlapping recall partition")
    return set(record["hits"])


def compare(tests, baseline, candidate):
    totals = Counter()
    with tests.open("rb") as cases, baseline.open("rb") as previous, candidate.open("rb") as current:
        for index, lines in enumerate(zip(cases, previous, current, strict=True), 1):
            test, old, new = map(orjson.loads, lines)
            truth = set(test["closest_ids"])
            before = validate(old, index, truth)
            after = validate(new, index, truth)
            totals.update(recovered=len(after-before), lost=len(before-after),
                          missed_both=len(truth-before-after), hit_both=len(before & after))
    if sum(totals.values()) != 50000:
        raise ValueError("Expected 5000 complete queries")
    print(dict(totals))
    if totals["lost"] + totals["missed_both"] > 500:
        raise SystemExit("Recall@10 below 99%")


if __name__ == "__main__":
    compare(*map(Path, sys.argv[1:]))

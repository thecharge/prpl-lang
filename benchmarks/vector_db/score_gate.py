"""Compare both server search paths with independent exhaustive and scalar cosine scores."""
from math import fsum, isfinite
from operator import mul
import os
from pathlib import Path
import sys

import numpy as np

from filtered_inputs import normalize
from prefix_gate import dataset, index, PARAMS, request, serving


def compare(hits, expected, points, query, exact):
    ids = [row["id"] for row in hits]
    if len(ids) != 10 or len(set(ids)) != 10 or min(ids) < 0 or max(ids) >= len(points):
        raise ValueError("Invalid top ten")
    if exact and ids != list(expected):
        raise ValueError(f"Exact search differs from exhaustive neighbors: {ids} vs {expected}")
    previous, worst = float("inf"), 0
    for hit in hits:
        score = hit["score"]
        reference = fsum(map(mul, points[hit["id"]].tolist(), query))
        error = abs(reference - score)
        if not isfinite(score) or score > previous or error > 1e-6:
            raise ValueError(f"Invalid cosine score {score} vs {reference}")
        worst = max(worst, error)
        previous = score
    return len(set(ids).intersection(expected)), worst


def check_controls():
    points = np.eye(11)
    query = points[0].tolist()
    expected = list(range(10))
    good = [dict(id=i, score=query[i]) for i in expected]
    for bad in (good[:-1], good[:-1] + [good[0]], good[:-1] + [dict(id=10, score=0)],
                [dict(id=0, score=float("nan")), *good[1:]], [dict(id=0, score=0.99999), *good[1:]],
                [good[0], good[2], good[1], *good[3:]]):
        try:
            compare(bad, expected, points, query, True)
        except ValueError:
            continue
        raise ValueError("Invalid reference accepted")
    if compare(good, expected, points, query, True) != (10, 0):
        raise ValueError("Valid reference rejected")


def check(binary, runner):
    check_controls()
    vectors, queries = dataset(runner)
    points = normalize(vectors.astype(np.float64))
    sample = queries[np.linspace(0, len(queries) - 1, 128, dtype=int)]
    unit = normalize(sample)
    truth = np.argsort(-(unit @ points.T), kind="stable")[:, :10]
    with serving(binary, os.environ.copy()) as (client, process):
        index(client, process, vectors)
        for exact in (True, False):
            matches, worst = 0, 0
            for raw, query, expected in zip(sample, unit, truth, strict=True):
                hits = request(client, "POST", "/points/search",
                               dict(vector=raw, limit=10, params=dict(PARAMS, exact=exact)))
                count, error = compare(hits, expected, points, query.tolist(), exact)
                matches += count
                worst = max(worst, error)
            recall = matches / (len(sample) * 10)
            print(f"exact={exact} matches={matches} recall={recall:.8f} max_score_error={worst:.9g}")
            if recall < 0.99:
                raise ValueError("Prefix recall below 99%")


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))

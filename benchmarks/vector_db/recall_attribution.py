"""Measure whether missed IDs would survive exhaustive scoring with the same SQ8 codes."""

from collections import Counter
from pathlib import Path
import sys

import numpy as np
import orjson

from prefix_gate import BATCH, SETTINGS


def calibration(batch):
    # Recreate the decimal coordinates received on the HTTP wire.
    flat = batch.ravel()
    count = min(len(flat), 4096)
    i = np.arange(count, dtype=np.int64)
    start = i * len(flat) // count
    end = (i + 1) * len(flat) // count
    offsets = start + ((i + 1) * 48271**2 % 2147483647) % (end - start)
    quantile = SETTINGS["quantization_config"]["scalar"]["quantile"]
    return np.sort(np.abs(flat[offsets]))[int(quantile * (count - 1))]


def wire(rows):
    encoded = orjson.dumps(np.ascontiguousarray(rows, dtype=np.float32), option=orjson.OPT_SERIALIZE_NUMPY)
    return np.array(orjson.loads(encoded), dtype=np.float64)


def quantize(rows, radius):
    return np.floor((np.clip(rows / radius, -1, 1) + 1) * 127 + 0.5) - 127


def encoded_rows(source, radius):
    codes = np.empty(source.shape, dtype=np.float64)
    for i in range(0, len(source), BATCH):
        codes[i:i+BATCH] = quantize(wire(source[i:i+BATCH]), radius)
    return codes


def failures(tests, misses):
    with tests.open("rb") as cases, misses.open("rb") as evidence:
        for index, (case, line) in enumerate(zip(cases, evidence, strict=True), 1):
            row = orjson.loads(line)
            if row["query"] != index:
                raise ValueError("Mismatched query order")
            if len(row["hits"]) < 10:
                yield orjson.loads(case)["query"], row


def analyze(base, misses):
    source = np.load(base/"vectors.npy", mmap_mode="r")
    radius = calibration(wire(source[:BATCH]))
    codes = encoded_rows(source, radius)
    norms = np.einsum("ij,ij->i", codes, codes)
    ids = np.arange(len(codes))
    samples = list(failures(base/"tests.jsonl", misses))
    counts = Counter()
    for start in range(0, len(samples), 32):
        batch = samples[start:start+32]
        queries = quantize(np.array([q for q, _ in batch]), radius)
        scores = queries @ codes.T
        scores /= np.sqrt(np.outer(np.einsum("ij,ij->i", queries, queries), norms))
        for (_, row), values in zip(batch, scores, strict=True):
            for stage in ("unvisited", "outside_beam", "outside_shortlist", "rerank"):
                for point in row[stage]:
                    ahead = (values > values[point]) | ((values == values[point]) & (ids < point))
                    rank = 1 + np.count_nonzero(ahead)
                    group = "top40" if rank <= 40 else "41-64" if rank <= 64 else "65+"
                    counts[stage, group] += 1
    print("radius", radius, "queries with misses", len(samples), "misses", sum(counts.values()))
    for key, count in sorted(counts.items()):
        print(*key, count)


if __name__ == "__main__":
    analyze(Path(sys.argv[1])/"datasets/dbpedia-openai-100K-1536-angular/dbpedia_openai_100K", Path(sys.argv[2]))

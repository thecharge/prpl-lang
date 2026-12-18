"""Derive exact filtered ground truth from every official DBpedia query."""

import hashlib
from itertools import islice
import json
from pathlib import Path
import sys
import tempfile

import numpy as np


def normalize(matrix):
    norms = np.linalg.norm(matrix, axis=1)
    if not np.all(np.isfinite(norms) & (norms > 0)):
        raise ValueError("Invalid cosine vector")
    return matrix / norms[:, None]


def write_queries(source, dest, vectors, threshold):
    chosen = np.flatnonzero(np.arange(len(vectors)) % 1000 < threshold)
    assert len(chosen) == threshold * 100
    corpus = normalize(vectors[chosen].astype(np.float64))
    conditions = {"and": [{"bucket": {"range": {"lt": threshold}}}]}
    count = 0
    with source.open() as queries, dest.open("w") as out:
        while batch := [json.loads(line) for line in islice(queries, 100)]:
            matrix = normalize(np.asarray([row["query"] for row in batch], dtype=np.float64))
            for row, scores in zip(batch, matrix @ corpus.T, strict=True):
                top = np.argsort(-scores, kind="stable")[:10]
                row.update(conditions=conditions, closest_ids=chosen[top].tolist(),
                           closest_scores=scores[top].tolist())
                print(json.dumps(row, separators=(",", ":"), allow_nan=False), file=out)
                count += 1
    assert count == 5000
    with dest.open("rb") as data:
        checksum = hashlib.file_digest(data, "sha256").hexdigest()
    print(f"{threshold/10:g}%: {len(chosen)} eligible points, {count} queries, SHA-256 {checksum}")


def prepare(root):
    datasets = root / "datasets"
    registry = datasets / "datasets.json"
    configs = json.loads(registry.read_text())
    source = datasets / "dbpedia-openai-100K-1536-angular/dbpedia_openai_100K"
    vectors = np.load(source / "vectors.npy", mmap_mode="r", allow_pickle=False)
    assert vectors.shape == (100000, 1536)
    for threshold in (100, 10, 1):
        name = f"prpl-dbpedia-100k-{threshold}-per-1000"
        dest = datasets / name
        dest.mkdir(exist_ok=True)
        if dest.is_symlink():
            raise ValueError("Unexpected dataset symlink")
        with tempfile.TemporaryDirectory(dir=dest) as folder:
            stage = Path(folder)
            (stage / "vectors.npy").symlink_to((source / "vectors.npy").resolve())
            with (stage / "payloads.jsonl").open("w") as payload:
                for i in range(len(vectors)):
                    print(json.dumps({"bucket": i % 1000}), file=payload)
            write_queries(source / "tests.jsonl", stage / "tests.jsonl", vectors, threshold)
            for path in stage.iterdir():
                path.replace(dest / path.name)
        configs = [config for config in configs if config["name"] != name]
        configs.append(dict(name=name, path=name, type="tar", vector_size=1536,
                            distance="cosine", schema={"bucket": "int"}))
    with tempfile.NamedTemporaryFile(mode="w", dir=datasets, delete=False) as out:
        json.dump(configs, out, indent=2)
    Path(out.name).replace(registry)


if __name__ == "__main__":
    prepare(Path(sys.argv[1]).resolve())

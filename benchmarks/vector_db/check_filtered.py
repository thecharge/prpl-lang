"""Check the upstream reader and REST adapter against the derived filter corpus."""

import json
import math
from pathlib import Path
import sys

from dataset_reader.ann_compound_reader import AnnCompoundReader
from engine.clients.qdrant_native.parser import QdrantNativeConditionParser
import numpy as np


def check(root, threshold):
    directory = root / "datasets" / f"prpl-dbpedia-100k-{threshold}-per-1000"
    reader = AnnCompoundReader(directory)
    with (directory / "payloads.jsonl").open() as source:
        buckets = [json.loads(row)["bucket"] for row in source]
    assert buckets == [i % 1000 for i in range(100000)]
    eligible = [i for i, bucket in enumerate(buckets) if bucket < threshold]
    assert len(eligible) == 100 * threshold
    vectors = np.load(directory / "vectors.npy", mmap_mode="r")
    parser = QdrantNativeConditionParser()
    count = 0
    for query in reader.read_queries():
        assert parser.parse(query.meta_conditions) == {"must": [{"key":"bucket", "range":{"lt": threshold}}]}
        assert len(set(query.expected_result)) == 10
        assert all(0 <= i < len(buckets) and buckets[i] < threshold for i in query.expected_result)
        if count == 0:
            direction = np.array(query.vector)
            data = vectors[eligible].astype(np.float64)
            scores = (data @ direction) / np.linalg.norm(data, axis=1) / math.hypot(*query.vector)
            expected = sorted(zip(scores.tolist(), eligible, strict=True), key=lambda pair: -pair[0])[:10]
            assert [pair[1] for pair in expected] == query.expected_result
        count += 1
    assert count == 5000
    print(f"Official reader: {count} queries, {len(eligible)} eligible points. First exact ranking independently verified.")


if __name__ == "__main__":
    for group in (100,10,1):
        check(Path(sys.argv[1]),group)

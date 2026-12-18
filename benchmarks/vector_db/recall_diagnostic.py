"""Partition missing ground-truth IDs on one graph, without changing production responses."""

from collections import Counter
from contextlib import closing
from hashlib import file_digest
from http.client import HTTPConnection
from pathlib import Path
import socket
import subprocess
import sys
import time

import numpy as np
import orjson

from prefix_gate import BATCH, DIMENSIONS, PARAMS, SETTINGS, request


def ingest(client, rows):
    request(client, "PUT", data=SETTINGS)
    started = time.monotonic()
    for i in range(0, len(rows), BATCH):
        batch = np.ascontiguousarray(rows[i:i + BATCH], dtype=np.float32)
        ids = list(range(i, i + len(batch)))
        request(client, "PUT", "/points?wait=false", {"batch": {"ids": ids, "vectors": batch}})
        client.close()
    progress = -1
    while True:
        state = request(client, "GET")
        count = state["indexed_vectors_count"]
        if state["points_count"] != len(rows) or not 0 <= count <= len(rows):
            raise ValueError("Invalid collection counts")
        if count // 10000 != progress:
            progress = count // 10000
            print(f"indexed={count} elapsed={time.monotonic()-started:.3f}", flush=True)
        if count == len(rows):
            return
        client.close()
        time.sleep(0.5)


def classify(expected, trace, ids):
    visited, beam, shortlist = (set(trace[key]) for key in ("visited", "beam", "shortlist"))
    hits = set(ids)
    if len(expected) != 10 or len(hits) != 10 or len(ids) != 10:
        raise ValueError("Missing or repeated neighbors")
    if not hits <= shortlist <= beam <= visited or len(beam) != 64 or len(shortlist) != 40:
        raise ValueError("Inconsistent traversal evidence")
    return dict(unvisited=expected-visited, outside_beam=(expected & visited)-beam,
                outside_shortlist=(expected & beam)-shortlist, rerank=(expected & shortlist)-hits,
                hits=expected & hits)


def diagnose(client, tests, output):
    totals = Counter()
    with tests.open("rb") as stream, output.open("xb") as evidence:
        for index, line in enumerate(stream, 1):
            case = orjson.loads(line)
            body = dict(vector=case["query"], limit=10, params=PARAMS)
            result = request(client, "POST", "/points/search", body)
            ids = [row["id"] for row in result]
            trace = request(client, "POST", "/trace", body)
            parts = classify(set(case["closest_ids"]), trace, ids)
            totals.update({name: len(values) for name, values in parts.items()})
            record = {key: sorted(values) for key, values in parts.items()}
            evidence.write(orjson.dumps(dict(query=index, visits=len(trace["visited"]), **record))+b"\n")
            if index % 500 == 0:
                print(index, dict(totals), flush=True)
    if sum(totals.values()) != 50000:
        raise ValueError("Expected 50000 classified neighbors")
    print("Recall@10", totals["hits"]/50000, "misses", 50000-totals["hits"])


def run(binary, runner, output):
    base = runner / "datasets/dbpedia-openai-100K-1536-angular/dbpedia_openai_100K"
    vectors = np.load(base/"vectors.npy", mmap_mode="r", allow_pickle=False)
    if vectors.shape != (100000, DIMENSIONS) or output.exists():
        raise ValueError("Expected the complete dataset and a new output path")
    with binary.open("rb") as stream:
        print("SHA256", file_digest(stream, "sha256").hexdigest())
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with subprocess.Popen([binary, "--port", str(port)]) as process:
        try:
            with closing(HTTPConnection("127.0.0.1", port, timeout=30)) as client:
                for _ in range(100):
                    if process.poll() is not None:
                        raise RuntimeError("Server exited during startup")
                    try:
                        client.connect()
                        break
                    except ConnectionRefusedError:
                        time.sleep(0.01)
                ingest(client, vectors)
                diagnose(client, base/"tests.jsonl", output)
        finally:
            process.terminate()
            process.wait(timeout=10)


if __name__ == "__main__":
    run(*[Path(arg).resolve() for arg in sys.argv[1:]])

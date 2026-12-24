"""Measure the 10K prefix against exact cosine rankings before the full DBpedia comparison."""

from contextlib import closing, contextmanager
from hashlib import file_digest
from http.client import HTTPConnection
from pathlib import Path
import os
import socket
import subprocess
import sys
import time
import uuid

import numpy as np
import orjson

from filtered_inputs import normalize
from stage_times import summary

SIZE = 10_000
DIMENSIONS = 1536
BATCH = 1024
ROOT = "/collections/prefix"
SETTINGS = {
    "vectors": {"size": DIMENSIONS, "distance": "Cosine"},
    "hnsw_config": {"m": 64, "ef_construct": 512},
    "quantization_config": {"scalar": {"type": "int8", "quantile": 0.99, "always_ram": True}},
}
PARAMS = {"exact": False, "hnsw_ef": 64, "quantization": {"rescore": True, "oversampling": 4}}


def request(client, method, path="", data=None, encoding=None):
    start = time.perf_counter_ns() if encoding is not None else 0
    raw = None if data is None else orjson.dumps(data, option=orjson.OPT_SERIALIZE_NUMPY)
    if encoding is not None:
        encoding.append(time.perf_counter_ns() - start)
    client.request(method, ROOT + path, raw, {"Content-Type": "application/json"})
    response = client.getresponse()
    body = orjson.loads(response.read())
    if response.status != 200 or body["status"] != "ok":
        raise RuntimeError(f"Bad response to {method} {path}, HTTP {response.status}")
    return body["result"]


def dataset(runner):
    root = runner / "datasets/dbpedia-openai-100K-1536-angular/dbpedia_openai_100K"
    source = np.load(root / "vectors.npy", mmap_mode="r", allow_pickle=False)
    if source.shape != (100_000, DIMENSIONS):
        raise ValueError("Unexpected DBpedia dimensions")
    rows = np.ascontiguousarray(source[:SIZE], dtype=np.float32)
    with (root / "tests.jsonl").open("rb") as stream:
        queries = np.array([orjson.loads(line)["query"] for line in stream], dtype=np.float64)
    if queries.shape != (5000, DIMENSIONS):
        raise ValueError("Expected the complete DBpedia query set")
    return rows, queries


def index(client, process, rows):
    request(client, "PUT", data=SETTINGS)
    start = time.monotonic()
    encoding = []
    for i in range(0, SIZE, BATCH):
        batch = rows[i:i + BATCH]
        request(client, "PUT", "/points?wait=false",
                {"batch": {"ids": list(range(i, i + len(batch))), "vectors": batch}}, encoding)
        client.close()
    uploaded = time.monotonic() - start
    while True:
        state = request(client, "GET")
        if state["points_count"] != SIZE:
            raise RuntimeError("Upload incomplete")
        if state["indexed_vectors_count"] == SIZE:
            break
        if time.monotonic() - start > 60:
            raise RuntimeError("Index did not finish")
        client.close()
        time.sleep(0.03)
    elapsed = time.monotonic() - start
    usage = subprocess.check_output(["ps", "-o", "%cpu,nlwp", "-p", str(process.pid)], text=True)
    # The field board interns schema types. Coordinates and point IDs never enter this pool.
    types = [field["data_type"] for field in state["payload_schema"].values()]
    blocks = len(set(types))
    ratio = f"{len(types) / blocks:.6f}" if blocks else "N/A"
    print(f"schema_dedup rows={len(types)} unique_types={blocks} ratio={ratio}")
    print("client_batch_encoding_ns", sum(encoding))
    print(f"rows={SIZE} upload={uploaded:.6f} upload_and_index={elapsed:.6f}", flush=True)
    print(usage, end="", flush=True)
    return elapsed, float(usage.splitlines()[-1].split()[0])


def search(client, queries, vectors):
    # Exact ranking can outlast the status socket's idle deadline. Charge the new
    # connection to the timed search and reuse it across the full query set.
    client.close()
    # This prefix has different nearest neighbors from the full dataset.
    points = normalize(vectors.astype(np.float64))
    unit = normalize(queries)
    truth = []
    for i in range(0, len(unit), 100):
        scores = unit[i:i + 100] @ points.T
        truth.extend(np.argsort(-scores, kind="stable")[:, :10])
    start = time.monotonic()
    matches = 0
    worst = 0.0
    for i, query in enumerate(queries):
        hits = request(client, "POST", "/points/search",
                       {"vector": query, "limit": 10, "params": PARAMS})
        ids = [row["id"] for row in hits]
        if len(ids) != 10 or len(set(ids)) != 10 or min(ids) < 0 or max(ids) >= SIZE:
            raise RuntimeError("Invalid top ten")
        scores = np.array([row["score"] for row in hits])
        if not np.isfinite(scores).all() or np.any(np.diff(scores) > 0):
            raise RuntimeError("Invalid ranking")
        worst = max(worst, float(np.max(np.abs(points[ids] @ unit[i] - scores))))
        matches += len(set(ids).intersection(truth[i]))
    rps = len(unit) / (time.monotonic() - start)
    recall = matches / (len(unit) * 10)
    print(f"queries={len(unit)} ef=64 serial_rps={rps:.3f} recall@10={recall:.6f} max_score_error={worst:.9g}")
    return recall, rps, worst


def vector_storage(rows, trace):
    # Counters are process-wide. The read-only query phase follows all writes.
    with trace.open("rb") as stream:
        samples = (orjson.loads(line) for line in stream)
        attrs = next(s["attributes"] for s in samples if s["name"] == "search.rerank")
    cow, intern, hits = (attrs[key] for key in ("cow_writes", "intern_writes", "intern_hits"))
    if cow < len(rows) or hits > intern:
        raise ValueError("Invalid storage counters")
    ratio = (cow + intern) / (cow + intern - hits)
    print(f"storage_writes cow={cow} intern={intern} intern_hits={hits} dedup_ratio={ratio:.6f}")
    # Compare raw f32 bytes outside the timed run. Each point owns its vector.
    # This measures duplicate inputs separately from actual handle sharing.
    blocks = rows.view(np.dtype((np.void, rows.dtype.itemsize * DIMENSIONS))).reshape(-1)
    distinct = np.unique(blocks).size
    print(f"vector_storage rows={len(rows)} distinct_inputs={distinct} "
          f"input_duplicate_ratio={len(rows) / distinct:.6f}")


@contextmanager
def serving(binary, env):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with subprocess.Popen([binary, "--port", str(port)], env=env) as process:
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
                else:
                    raise RuntimeError("Server failed to start")
                yield client, process
        finally:
            process.terminate()
            process.wait(timeout=10)


def qualify(binary, runner, trace):
    with binary.open("rb") as stream:
        print("SHA256", file_digest(stream, "sha256").hexdigest())
    env = os.environ.copy()
    trace.touch(exist_ok=False)
    node = uuid.uuid4().hex
    env.update(PRPL_OTEL_MODE="file", PRPL_OTEL_OUT=str(trace), PRPL_NODE_ID=node)
    vectors, queries = dataset(runner)
    with serving(binary, env) as (client, process):
        elapsed, cpu = index(client, process, vectors)
        recall, rps, error = search(client, queries, vectors)
    vector_storage(vectors, trace)
    active, overlap = summary(trace, node)
    if active >= 1_500_000_000 or overlap <= 0:
        raise SystemExit("10K qualification failed: indexing time or concurrency")
    if elapsed >= 4 or cpu < 350 or recall < 0.99 or rps < 360 or error > 1e-6:
        raise SystemExit("10K qualification failed")


if __name__ == "__main__":
    qualify(*(Path(arg).resolve() for arg in sys.argv[1:]))
